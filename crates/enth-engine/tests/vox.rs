//! Lane VOX's acceptance through the engine for the hidden `vocal` kind (docs/dsp/vocal.md): a `vocal` set as a
//! `formant` renders `formant`'s bits (so a patch can swap the two kinds), `mix` 0 is an exact pass-through even with
//! breath and consonant on, two instances keep separate state, the noise is seeded per note and never by a parameter,
//! the noise and the voice add linearly (what the comparison kit's noise-to-harmonic measurement relies on), stability
//! under audio-rate modulation of every control, a 40 s tail with zero subnormals, the same bits under every FTZ mode,
//! no allocation in `process`, and the same aliasing floor as `formant`.
//!
//! The closed forms and the white-box checks are in `enth-dsp`'s `vocal.rs`.
#![allow(
    unsafe_code,
    reason = "the FTZ test emulates a host that sets FTZ/DAZ by writing MXCSR/FPCR directly"
)]

mod common;

use common::{Note, SEED, SR, bits, drive, engine, events, id, note, render};
use enth_dsp::alias::{FFT_LEN, Measure, Sweep};
use enth_engine::module::count_subnormals;
use enth_patch::catalogue::{
    AdsrParam, FormantParam, LfoParam, OscParam, VocalBandwidth, VocalParam, VocalStructure, Wave,
};
use enth_patch::{ModuleInstance, ModuleKind, Patch, Route};

#[cfg(debug_assertions)]
use assert_no_alloc::{AllocDisabler, assert_no_alloc};

#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

// ---------------------------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------------------------

fn with(mut patch: Patch, m: ModuleInstance) -> Patch {
    let section = m.kind.section();
    patch.section_mut(section).push(m);
    patch
}

fn route(src: &str, dst: &str, depth: f32) -> Route {
    Route {
        src: src.parse().unwrap(),
        dst: dst.parse().unwrap(),
        depth,
    }
}

fn vocal(name: &str, set: &[(VocalParam, f32)]) -> ModuleInstance {
    let mut m = ModuleInstance::new(id(name), ModuleKind::Vocal);
    for &(p, v) in set {
        m.values[p.index()] = v;
    }
    m
}

fn formant(name: &str, set: &[(FormantParam, f32)]) -> ModuleInstance {
    let mut m = ModuleInstance::new(id(name), ModuleKind::Formant);
    for &(p, v) in set {
        m.values[p.index()] = v;
    }
    m
}

/// A `vocal` with a `formant`'s values in the keys they share (the rest at their defaults: f3 2.7 kHz, relative
/// bandwidth, every level 0 dB, no breath, no consonant).
fn as_vocal(f: &ModuleInstance, name: &str) -> ModuleInstance {
    let mut m = ModuleInstance::new(id(name), ModuleKind::Vocal);
    for (i, spec) in ModuleKind::Formant.params().iter().enumerate() {
        m.values[ModuleKind::Vocal.param_index(spec.key).unwrap()] = f.values[i];
    }
    m
}

/// Overlapping notes with releases, the notes the equivalence and pass-through tests play.
fn phrase() -> Vec<Note> {
    vec![
        note(48, 0, 30_000),
        note(55, 4_000, 30_000),
        note(64, 12_000, 40_000),
    ]
}

/// `patch` over `phrase()`: both channels as bits.
fn phrase_bits(patch: &Patch) -> (Vec<u32>, Vec<u32>) {
    let (l, r, _) = render(patch, &phrase(), 48_000, 100, SEED);
    (bits(&l), bits(&r))
}

/// The voice of the comparison kit's "you": a saw at C3 whose level an envelope brings in, breath and consonant from
/// a second envelope, the formants moving.
fn breathy_patch(breath: f32, consonant: f32, osc_level: f32) -> Patch {
    let mut p = Patch::init();
    p.generators[0].values[OscParam::Level.index()] = osc_level;
    p = with(
        p,
        vocal(
            "vocal1",
            &[
                (VocalParam::F1, 260.0),
                (VocalParam::F2, 2_070.0),
                (VocalParam::F3, 3_020.0),
                (VocalParam::Bandwidth, VocalBandwidth::Speech.index() as f32),
                (VocalParam::Breath, breath),
                (VocalParam::Consonant, consonant),
                (VocalParam::Level3, -4.0),
            ],
        ),
    );
    let mut env2 = ModuleInstance::new(id("env2"), ModuleKind::Adsr);
    env2.values[AdsrParam::Attack.index()] = 300.0;
    env2.values[AdsrParam::Sustain.index()] = 100.0;
    p.modulators.push(env2);
    p.routes = vec![
        route("env2", "vocal1.f2", -36.0),
        route("env2", "vocal1.f3", -22.0),
    ];
    p
}

/// A mid-bass and a high note, held 1 s, then a 39 s tail.
fn tail_notes() -> Vec<Note> {
    vec![
        note(36, 0, SR as u64),
        note(55, 0, SR as u64),
        note(72, 960, SR as u64),
        note(84, 1_920, SR as u64 + 4_800),
    ]
}

fn tail_patch(release_ms: f32, fx: Vec<ModuleInstance>) -> Patch {
    let mut p = Patch::init();
    p.modulators[0].values[AdsrParam::Release.index()] = release_ms;
    for m in fx {
        p = with(p, m);
    }
    p
}

// ---------------------------------------------------------------------------------------------------------------
// A `vocal` set as a `formant` is a `formant`
// ---------------------------------------------------------------------------------------------------------------

/// Swapping `formant1` for a `vocal` with the same shared values (and its routes onto the same keys) renders the same
/// bits on both channels: the static vowels of the goldens, a shifted one, a blend, and a sweep of both formants.
#[test]
fn a_vocal_set_as_a_formant_renders_formants_bits() {
    /// A name, the formant, and its routes (source, destination key).
    type Case = (&'static str, ModuleInstance, Vec<(&'static str, f32)>);
    let cases: Vec<Case> = vec![
        ("defaults", formant("formant1", &[]), vec![]),
        (
            "i at 70 %",
            formant(
                "formant1",
                &[
                    (FormantParam::F1, 240.0),
                    (FormantParam::F2, 2_400.0),
                    (FormantParam::Resonance, 70.0),
                ],
            ),
            vec![],
        ),
        (
            "a up 7 st at 80 %",
            formant(
                "formant1",
                &[(FormantParam::Shift, 7.0), (FormantParam::Resonance, 80.0)],
            ),
            vec![],
        ),
        (
            "o at mix 40 %",
            formant(
                "formant1",
                &[
                    (FormantParam::F1, 360.0),
                    (FormantParam::F2, 640.0),
                    (FormantParam::Mix, 40.0),
                ],
            ),
            vec![],
        ),
        (
            "the yoi sweep",
            formant(
                "formant1",
                &[(FormantParam::F1, 240.0), (FormantParam::F2, 2_400.0)],
            ),
            vec![("f2", -57.4), ("f1", 17.6), ("shift", 10.0), ("mix", -30.0)],
        ),
    ];
    for (name, f, sweeps) in cases {
        let build = |m: ModuleInstance, target: &str| {
            let mut p = with(Patch::init(), m);
            let mut env2 = ModuleInstance::new(id("env2"), ModuleKind::Adsr);
            env2.values[AdsrParam::Attack.index()] = 350.0;
            env2.values[AdsrParam::Decay.index()] = 350.0;
            env2.values[AdsrParam::Sustain.index()] = 0.0;
            p.modulators.push(env2);
            p.routes = sweeps
                .iter()
                .map(|&(key, depth)| route("env2", &format!("{target}.{key}"), depth))
                .collect();
            p
        };
        let want = phrase_bits(&build(f.clone(), "formant1"));
        assert!(want.0.iter().any(|&b| b != 0), "{name}: silent");
        let got = phrase_bits(&build(as_vocal(&f, "vocal1"), "vocal1"));
        assert!(
            want == got,
            "{name}: a vocal set as the formant renders other bits"
        );
    }
}

/// The new controls change the sound (they are wired): each one alone, moved off its default, renders other bits.
#[test]
fn every_new_control_changes_the_render() {
    let base = phrase_bits(&with(Patch::init(), vocal("vocal1", &[])));
    for (p, v) in [
        (VocalParam::F3, 3_200.0),
        (
            VocalParam::Structure,
            VocalStructure::Cascade.index() as f32,
        ),
        (VocalParam::Bandwidth, VocalBandwidth::Speech.index() as f32),
        (VocalParam::Level1, -6.0),
        (VocalParam::Level2, 3.0),
        (VocalParam::Level3, -60.0),
        (VocalParam::Breath, 10.0),
        (VocalParam::Consonant, 10.0),
    ] {
        let got = phrase_bits(&with(Patch::init(), vocal("vocal1", &[(p, v)])));
        assert!(got != base, "{p:?} = {v} changes nothing");
    }
    // The consonant's band only matters while there is a consonant.
    let quiet = phrase_bits(&with(
        Patch::init(),
        vocal("vocal1", &[(VocalParam::ConsonantFreq, 2_000.0)]),
    ));
    assert!(
        quiet == base,
        "consonant_freq changed a render without a consonant"
    );
    let a = phrase_bits(&with(
        Patch::init(),
        vocal("vocal1", &[(VocalParam::Consonant, 20.0)]),
    ));
    let b = phrase_bits(&with(
        Patch::init(),
        vocal(
            "vocal1",
            &[
                (VocalParam::Consonant, 20.0),
                (VocalParam::ConsonantWidth, 1.0),
            ],
        ),
    ));
    assert!(a != b, "two seeds gave the same noise");
}

// ---------------------------------------------------------------------------------------------------------------
// Pass-through, state, seeds, linearity
// ---------------------------------------------------------------------------------------------------------------

/// `mix` 0 is the identity, bit for bit, with breath and consonant at full: the noise is never heard dry.
#[test]
fn vocal_mix_zero_renders_the_same_bits_as_no_vocal() {
    let bare = phrase_bits(&Patch::init());
    let m = vocal(
        "vocal1",
        &[
            (VocalParam::Mix, 0.0),
            (VocalParam::Breath, 100.0),
            (VocalParam::Consonant, 100.0),
            (VocalParam::Resonance, 100.0),
            (VocalParam::Bandwidth, VocalBandwidth::Speech.index() as f32),
            (VocalParam::Level2, 12.0),
        ],
    );
    assert!(
        phrase_bits(&with(Patch::init(), m)) == bare,
        "mix 0 is not the bare patch"
    );
}

/// Two vocals in a chain keep separate state: a second at `mix` 0 changes nothing, and swapping them changes the
/// output.
#[test]
fn two_vocals_keep_separate_state() {
    let a = [
        (VocalParam::Breath, 20.0),
        (VocalParam::F1, 300.0),
        (VocalParam::Bandwidth, VocalBandwidth::Speech.index() as f32),
    ];
    let b = [(VocalParam::Consonant, 30.0), (VocalParam::F3, 2_000.0)];
    let one = phrase_bits(&with(Patch::init(), vocal("vocal1", &a)));
    let silent_second = with(
        with(Patch::init(), vocal("vocal1", &a)),
        vocal(
            "vocal2",
            &[(VocalParam::Mix, 0.0), (VocalParam::Breath, 50.0)],
        ),
    );
    assert!(
        phrase_bits(&silent_second) == one,
        "the second vocal touched the first's state"
    );
    let ab = with(
        with(Patch::init(), vocal("vocal1", &a)),
        vocal("vocal2", &b),
    );
    let ba = with(
        with(Patch::init(), vocal("vocal1", &b)),
        vocal("vocal2", &a),
    );
    let (xab, xba) = (phrase_bits(&ab), phrase_bits(&ba));
    assert!(xab != one && xab != xba);
    assert!(phrase_bits(&ab) == xab, "the two vocals share state");
}

/// The noise comes from the render seed, the module id and the note: reproducible, another render seed or another
/// module id gives another stream, two notes get different streams, and a level never moves the stream (breath alone
/// at 30 % and at 60 % differ by exactly a factor 2 in what the bank receives, so the outputs agree to rounding).
#[test]
fn the_noise_is_seeded_per_note_and_never_by_a_parameter() {
    let breath_only = |breath: f32, name: &str| {
        let mut p = Patch::init();
        p.generators[0].values[OscParam::Level.index()] = 0.0;
        with(p, vocal(name, &[(VocalParam::Breath, breath)]))
    };
    let notes = [note(48, 0, 20_000), note(60, 0, 20_000)];
    let run = |p: &Patch, seed: u64| render(p, &notes, 24_000, 256, seed).0;
    let a = run(&breath_only(30.0, "vocal1"), SEED);
    assert!(a.iter().any(|&x| x != 0.0));
    assert_eq!(bits(&a), bits(&run(&breath_only(30.0, "vocal1"), SEED)));
    assert_ne!(bits(&a), bits(&run(&breath_only(30.0, "vocal1"), SEED + 1)));
    assert_ne!(bits(&a), bits(&run(&breath_only(30.0, "vocal7"), SEED)));
    let b = run(&breath_only(60.0, "vocal1"), SEED);
    let (mut num, mut den) = (0.0f64, 0.0f64);
    for (&x, &y) in a.iter().zip(&b) {
        let d = f64::from(y) - 2.0 * f64::from(x);
        num += d * d;
        den += f64::from(y) * f64::from(y);
    }
    assert!(
        (num / den).sqrt() < 1e-5,
        "breath 60 % is not twice breath 30 %: {}",
        (num / den).sqrt()
    );
    // Two notes started together do not share a stream: one note alone is not half the pair.
    let single = render(&breath_only(30.0, "vocal1"), &notes[..1], 24_000, 256, SEED).0;
    let corr: f64 = single
        .iter()
        .zip(&a)
        .map(|(&s, &x)| f64::from(s) * (f64::from(x) - f64::from(s)))
        .sum::<f64>()
        / single
            .iter()
            .map(|&s| f64::from(s) * f64::from(s))
            .sum::<f64>();
    assert!(
        corr.abs() < 0.1,
        "the second note's noise follows the first's: {corr}"
    );
}

/// The voice and the noise add: the render with breath and consonant equals the render without them plus the render
/// of the noise alone (the oscillator silent), to rounding. The comparison kit measures its noise-to-harmonic ratio
/// as the difference of two renders on this basis.
#[test]
fn the_voice_and_the_noise_add_linearly() {
    let full = render(
        &breathy_patch(30.0, 10.0, 100.0),
        &phrase(),
        48_000,
        100,
        SEED,
    )
    .0;
    let voice = render(
        &breathy_patch(0.0, 0.0, 100.0),
        &phrase(),
        48_000,
        100,
        SEED,
    )
    .0;
    let noise = render(
        &breathy_patch(30.0, 10.0, 0.0),
        &phrase(),
        48_000,
        100,
        SEED,
    )
    .0;
    let (mut num, mut den) = (0.0f64, 0.0f64);
    for ((&f, &v), &n) in full.iter().zip(&voice).zip(&noise) {
        let d = f64::from(f) - f64::from(v) - f64::from(n);
        num += d * d;
        den += f64::from(f) * f64::from(f);
    }
    let rel = (num / den).sqrt();
    eprintln!("full - (voice + noise): {rel:.2e} of the full render's RMS");
    assert!(rel < 1e-5, "{rel}");
}

// ---------------------------------------------------------------------------------------------------------------
// Stability, tail, FTZ, allocation, aliasing
// ---------------------------------------------------------------------------------------------------------------

/// LFOs between 23 and 50 Hz at full depth on every continuous control (resonance 90 % base, speech bandwidth), in both
/// structures: finite and bounded for 10 s of overlapping notes. The cascade's bound is loose on purpose (below).
#[test]
fn a_vocal_survives_audio_rate_modulation_of_everything() {
    for structure in [VocalStructure::Parallel, VocalStructure::Cascade] {
        let (peak, bad) = audio_rate_modulation(structure);
        eprintln!("vocal ({structure:?}) under audio-rate modulation of everything: peak {peak}");
        assert_eq!(bad, 0);
        match structure {
            // Levels up to +12 dB on resonant peaks: a bound with room, not a level claim (measured 21.3).
            VocalStructure::Parallel => assert!(peak < 40.0, "peak {peak}"),
            // A five-pole cascade swept several octaves at 23-50 Hz rings far above its static gain (measured 350,
            // where the same patch at rest peaks near 3): docs/dsp/vocal.md, "Fast sweeps". Finite, and no worse.
            VocalStructure::Cascade => assert!(peak < 1_000.0, "peak {peak}"),
        }
    }
}

/// The output peak and the count of non-finite samples.
fn audio_rate_modulation(structure: VocalStructure) -> (f32, usize) {
    let mut p = with(
        Patch::init(),
        vocal(
            "vocal1",
            &[
                (VocalParam::Resonance, 90.0),
                (VocalParam::Structure, structure.index() as f32),
                (VocalParam::Bandwidth, VocalBandwidth::Speech.index() as f32),
                (VocalParam::Breath, 30.0),
                (VocalParam::Consonant, 30.0),
            ],
        ),
    );
    let dsts = [
        "f1",
        "f2",
        "f3",
        "shift",
        "resonance",
        "level1",
        "level2",
        "level3",
        "breath",
        "consonant",
        "consonant_freq",
        "consonant_width",
        "mix",
    ];
    // Eight modulators at most: some LFOs drive two controls.
    for i in 0..7 {
        let mut lfo = ModuleInstance::new(id(&format!("lfo{}", i + 1)), ModuleKind::Lfo);
        lfo.values[LfoParam::Rate.index()] = [50.0f32, 37.0, 43.0, 29.0, 23.0, 47.0, 31.0][i];
        p.modulators.push(lfo);
    }
    p.routes = dsts
        .iter()
        .enumerate()
        .map(|(i, d)| route(&format!("lfo{}", i % 7 + 1), &format!("vocal1.{d}"), 100.0))
        .collect();
    let mut e = engine(&p, SEED);
    let (mut peak, mut bad) = (0.0f32, 0usize);
    drive(
        &mut e,
        &events(&phrase()),
        10 * SR as usize,
        512,
        |_, l, r| {
            for &x in l.iter().chain(r) {
                if x.is_finite() {
                    peak = peak.max(x.abs());
                } else {
                    bad += 1;
                }
            }
        },
    );
    (peak, bad)
}

/// The cascade under speech-rate motion: an LFO at 5 Hz sweeping `f2` over its whole range and one at 3 Hz on `f1`,
/// with breath, for 5 s: within 3 times its peak at rest (measured: the same motion at 1-5 Hz peaks at 1.3-4.6
/// against 1.4-3.1 at rest).
#[test]
fn a_cascade_follows_speech_rate_vowel_moves_without_ringing_up() {
    let base = || {
        with(
            Patch::init(),
            vocal(
                "vocal1",
                &[
                    (
                        VocalParam::Structure,
                        VocalStructure::Cascade.index() as f32,
                    ),
                    (VocalParam::Bandwidth, VocalBandwidth::Speech.index() as f32),
                    (VocalParam::Breath, 10.0),
                ],
            ),
        )
    };
    let peak_of = |p: &Patch| {
        let mut e = engine(p, SEED);
        let mut peak = 0.0f32;
        drive(
            &mut e,
            &events(&phrase()),
            5 * SR as usize,
            512,
            |_, l, r| {
                for &x in l.iter().chain(r) {
                    assert!(x.is_finite());
                    peak = peak.max(x.abs());
                }
            },
        );
        peak
    };
    let rest = peak_of(&base());
    let mut moving = base();
    for (i, rate) in [5.0f32, 3.0].into_iter().enumerate() {
        let mut lfo = ModuleInstance::new(id(&format!("lfo{}", i + 1)), ModuleKind::Lfo);
        lfo.values[LfoParam::Rate.index()] = rate;
        moving.modulators.push(lfo);
    }
    moving.routes = vec![
        route("lfo1", "vocal1.f2", 100.0),
        route("lfo2", "vocal1.f1", 100.0),
    ];
    let peak = peak_of(&moving);
    eprintln!("cascade at rest {rest}, under speech-rate vowel moves {peak}");
    assert!(peak < 3.0 * rest, "{peak} against {rest} at rest");
}

struct Scan {
    output: usize,
    state_max: usize,
    non_finite: usize,
    active_at_end: usize,
}

fn scan(patch: &Patch, seconds: usize) -> Scan {
    let mut e = engine(patch, SEED);
    let mut s = Scan {
        output: 0,
        state_max: 0,
        non_finite: 0,
        active_at_end: 0,
    };
    let mut calls = 0usize;
    drive(
        &mut e,
        &events(&tail_notes()),
        seconds * SR as usize,
        512,
        |e, l, r| {
            s.output += count_subnormals(l) + count_subnormals(r);
            s.non_finite += l.iter().chain(r).filter(|x| !x.is_finite()).count();
            if calls.is_multiple_of(16) {
                s.state_max = s.state_max.max(e.subnormals());
            }
            calls += 1;
        },
    );
    s.state_max = s.state_max.max(e.subnormals());
    s.active_at_end = e.active_voices().len();
    s
}

fn noisy_pair() -> Vec<ModuleInstance> {
    let sharp = vocal(
        "vocal1",
        &[
            (VocalParam::Resonance, 100.0),
            (VocalParam::F1, 100.0),
            (VocalParam::Shift, -24.0),
            (VocalParam::Breath, 40.0),
            (VocalParam::Consonant, 20.0),
        ],
    );
    let speech = vocal(
        "vocal2",
        &[
            (VocalParam::F1, 240.0),
            (VocalParam::F2, 2_400.0),
            (VocalParam::F3, 3_000.0),
            (
                VocalParam::Structure,
                VocalStructure::Cascade.index() as f32,
            ),
            (VocalParam::Bandwidth, VocalBandwidth::Speech.index() as f32),
            (VocalParam::Resonance, 100.0),
            (VocalParam::Breath, 30.0),
            (VocalParam::Consonant, 50.0),
            (VocalParam::ConsonantWidth, 0.5),
        ],
    );
    vec![sharp, speech]
}

#[test]
fn a_40_s_tail_through_vocals_holds_no_subnormals() {
    for release in [3_000.0f32, 20_000.0] {
        let s = scan(&tail_patch(release, noisy_pair()), 40);
        assert_eq!(s.output, 0, "{release} ms: subnormal output samples");
        assert_eq!(
            s.state_max, 0,
            "{release} ms: subnormal values in engine state"
        );
        assert_eq!(s.non_finite, 0, "{release} ms: non-finite output samples");
        assert_eq!(
            s.active_at_end, 0,
            "{release} ms: voices must end below -100 dB"
        );
    }
}

#[cfg(debug_assertions)]
#[test]
fn a_vocal_never_allocates_in_process() {
    use enth_engine::Event;
    let mut p = tail_patch(400.0, noisy_pair());
    let mut lfo = ModuleInstance::new(id("lfo1"), ModuleKind::Lfo);
    lfo.values[LfoParam::Rate.index()] = 30.0;
    p.modulators.push(lfo);
    p.routes = vec![
        route("lfo1", "vocal1.f2", 80.0),
        route("lfo1", "vocal2.breath", 80.0),
    ];
    let mut e = engine(&p, SEED);
    let ev = events(&phrase());
    let frames = 48_000usize;
    let (mut left, mut right) = (vec![0.0f32; frames], vec![0.0f32; frames]);
    let mut chunk: Vec<Event> = Vec::with_capacity(ev.len() + 1);
    let (mut start, mut next) = (0usize, 0usize);
    while start < frames {
        let end = (start + 512).min(frames);
        chunk.clear();
        while let Some(&(f, kind)) = ev.get(next) {
            if f >= end as u64 {
                break;
            }
            chunk.push(Event {
                offset: (f - start as u64) as u32,
                kind,
            });
            next += 1;
        }
        let (l, r) = (&mut left[start..end], &mut right[start..end]);
        assert_no_alloc(|| e.process(l, r, &chunk));
        start = end;
    }
    assert!(left.iter().all(|x| x.is_finite()) && left.iter().any(|&x| x != 0.0));
}

#[cfg(target_arch = "x86_64")]
mod fp {
    use core::arch::asm;
    pub const FTZ: u64 = 1 << 15;
    pub const DAZ: u64 = 1 << 6;
    pub const MASK: u64 = FTZ | DAZ;
    pub fn get() -> u64 {
        let mut v: u32 = 0;
        // SAFETY: stmxcsr stores the 32-bit MXCSR to the address in the register; `v` is a valid u32.
        unsafe { asm!("stmxcsr [{}]", in(reg) &raw mut v, options(nostack, preserves_flags)) };
        u64::from(v)
    }
    pub fn set(v: u64) {
        let v = v as u32;
        // SAFETY: ldmxcsr loads MXCSR from a valid u32; only the FTZ/DAZ bits differ from the current value.
        unsafe { asm!("ldmxcsr [{}]", in(reg) &raw const v, options(nostack, preserves_flags)) };
    }
    pub const MODES: [(&str, u64); 3] = [
        ("IEEE (FTZ off)", 0),
        ("FTZ only (nice-plug)", FTZ),
        ("FTZ+DAZ", FTZ | DAZ),
    ];
}

#[cfg(target_arch = "aarch64")]
mod fp {
    use core::arch::asm;
    pub const FZ: u64 = 1 << 24;
    pub const MASK: u64 = FZ;
    pub fn get() -> u64 {
        let v: u64;
        // SAFETY: reads the FPCR system register.
        unsafe { asm!("mrs {}, fpcr", out(reg) v, options(nostack, preserves_flags)) };
        v
    }
    pub fn set(v: u64) {
        // SAFETY: writes the FPCR system register; only FZ differs from the current value.
        unsafe { asm!("msr fpcr, {}", in(reg) v, options(nostack)) };
    }
    pub const MODES: [(&str, u64); 2] = [("IEEE (FZ off)", 0), ("FZ on", FZ)];
}

/// Restores the previous FTZ/DAZ bits even if the closure panics.
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
struct Restore(u64);
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
impl Drop for Restore {
    fn drop(&mut self) {
        fp::set(self.0);
    }
}

#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
#[test]
fn a_vocal_renders_the_same_bits_under_every_ftz_mode() {
    let p = tail_patch(3_000.0, noisy_pair());
    let run = || {
        let mut e = engine(&p, SEED);
        let (l, r) = drive(
            &mut e,
            &events(&tail_notes()),
            20 * SR as usize,
            512,
            |_, _, _| {},
        );
        (bits(&l), bits(&r))
    };
    let with_mode = |mode: u64| {
        let old = fp::get();
        let _restore = Restore(old);
        fp::set((old & !fp::MASK) | mode);
        std::hint::black_box(run())
    };
    let reference = with_mode(0);
    assert!(reference.0.iter().any(|&b| b != 0));
    for (name, mode) in fp::MODES {
        assert!(with_mode(mode) == reference, "under {name}");
    }
}

/// The bank is `formant`'s, so its aliasing floor is the bare sine's, as `formant`'s is (docs/dsp/formant.md,
/// "Aliasing"): a sine on the first formant's peak in speech mode, keys 33-93, below -91 dB.
#[test]
fn a_vocal_adds_no_aliasing() {
    let keys = [33u8, 45, 57, 69, 81, 93];
    let mut sine = Patch::init();
    sine.generators[0].values[OscParam::Wave.index()] = Wave::Sine.index() as f32;
    let sweep = Sweep::run_keys(&keys, f64::from(SR), &Measure::REPORT_02, |key| {
        let hz = 440.0 * enth_dsp::util::math::exp2(f64::from(i32::from(key) - 69) / 12.0);
        let f1 = hz.clamp(100.0, 1_000.0) as f32;
        let shift = (12.0 * enth_dsp::util::math::log2(hz / f64::from(f1))) as f32;
        let p = with(
            sine.clone(),
            vocal(
                "vocal1",
                &[
                    (VocalParam::F1, f1),
                    (VocalParam::Shift, shift),
                    (VocalParam::Bandwidth, VocalBandwidth::Speech.index() as f32),
                ],
            ),
        );
        let frames = FFT_LEN + 24_000;
        render(&p, &[note(key, 0, frames as u64)], frames, 512, SEED).0
    });
    eprintln!("vocal, speech bandwidth:\n{}", sweep.table());
    sweep.assert_below(-91.0, "vocal");
}
