//! Lane V3F's acceptance through the engine for the hidden `tract` kind (docs/dsp/tract.md): every control is wired
//! and the noise branches' shapes do nothing while their amounts are 0, `mix` 0 is an exact pass-through with every
//! path on, the three amounts at 0 are silence, two instances keep separate state, the noise is seeded per note and
//! never by a parameter, the voice and the noise add linearly (what the comparison kit's measurements rely on),
//! stability under audio-rate modulation of every control and under speech-rate vowel moves, a 40 s tail with zero
//! subnormals, the same bits under every FTZ mode, and no allocation in `process`.
//!
//! The closed forms and the white-box checks are in `enth-dsp`'s `tract/tests.rs`.
#![allow(
    unsafe_code,
    reason = "the FTZ test emulates a host that sets FTZ/DAZ by writing MXCSR/FPCR directly"
)]

mod common;

use common::{Note, SEED, SR, bits, drive, engine, events, id, note, render};
use enth_engine::module::count_subnormals;
use enth_patch::catalogue::{AdsrParam, LfoParam, OscParam, TractParam};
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

fn tract(name: &str, set: &[(TractParam, f32)]) -> ModuleInstance {
    let mut m = ModuleInstance::new(id(name), ModuleKind::Tract);
    for &(p, v) in set {
        m.values[p.index()] = v;
    }
    m
}

/// Overlapping notes with releases.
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

/// The comparison kit's "you" in short: a saw at C3 whose formants an envelope moves, the breath and the consonant
/// at fixed amounts, the breath bank wider and without its first formant.
fn breathy_patch(breath: f32, consonant: f32, osc_level: f32) -> Patch {
    let mut p = Patch::init();
    p.generators[0].values[OscParam::Level.index()] = osc_level;
    p = with(
        p,
        tract(
            "tract1",
            &[
                (TractParam::F1, 260.0),
                (TractParam::F2, 2_070.0),
                (TractParam::F3, 3_020.0),
                (TractParam::Bw1, 60.0),
                (TractParam::Breath, breath),
                (TractParam::BreathWidth, 3.0),
                (TractParam::BreathLevel1, -12.0),
                (TractParam::Consonant, consonant),
                (TractParam::Cons2Level, -6.0),
            ],
        ),
    );
    let mut env2 = ModuleInstance::new(id("env2"), ModuleKind::Adsr);
    env2.values[AdsrParam::Attack.index()] = 300.0;
    env2.values[AdsrParam::Sustain.index()] = 100.0;
    p.modulators.push(env2);
    p.routes = vec![
        route("env2", "tract1.f2", -36.0),
        route("env2", "tract1.f3", -22.0),
    ];
    p
}

/// A mid-bass and a high note, held 1 s, then a long tail.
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

/// Two noisy tracts in series: a narrow, low one shifted down with every noise path on, and a speech 'ee' with a
/// narrow consonant pair.
fn noisy_pair() -> Vec<ModuleInstance> {
    let narrow = tract(
        "tract1",
        &[
            (TractParam::F1, 100.0),
            (TractParam::Bw1, 20.0),
            (TractParam::Bw2, 20.0),
            (TractParam::Shift, -24.0),
            (TractParam::Breath, 40.0),
            (TractParam::BreathLevel4, 12.0),
            (TractParam::Consonant, 20.0),
        ],
    );
    let speech = tract(
        "tract2",
        &[
            (TractParam::F1, 240.0),
            (TractParam::F2, 2_400.0),
            (TractParam::F3, 3_000.0),
            (TractParam::F4, 3_600.0),
            (TractParam::Breath, 30.0),
            (TractParam::BreathWidth, 8.0),
            (TractParam::Consonant, 50.0),
            (TractParam::Cons1Width, 0.5),
            (TractParam::Cons2Level, 0.0),
            (TractParam::Cons2Width, 0.5),
        ],
    );
    vec![narrow, speech]
}

// ---------------------------------------------------------------------------------------------------------------
// Wiring
// ---------------------------------------------------------------------------------------------------------------

/// Every control, moved off its default alone, renders other bits (with the breath and the consonant on, so their
/// shapes are heard); and the breath's and the consonant's shapes change nothing while their amounts are 0.
#[test]
fn every_control_changes_the_render_and_idle_branches_change_nothing() {
    let on = [(TractParam::Breath, 20.0), (TractParam::Consonant, 20.0)];
    let base = phrase_bits(&with(Patch::init(), tract("tract1", &on)));
    for (p, v) in [
        (TractParam::F1, 500.0),
        (TractParam::F2, 1_000.0),
        (TractParam::F3, 2_000.0),
        (TractParam::F4, 4_000.0),
        (TractParam::Bw1, 200.0),
        (TractParam::Bw2, 200.0),
        (TractParam::Bw3, 300.0),
        (TractParam::Bw4, 500.0),
        (TractParam::Shift, 5.0),
        (TractParam::Voice, 50.0),
        (TractParam::BreathWidth, 4.0),
        (TractParam::BreathLevel1, -12.0),
        (TractParam::BreathLevel2, 6.0),
        (TractParam::BreathLevel3, -60.0),
        (TractParam::BreathLevel4, 6.0),
        (TractParam::Cons1Freq, 3_000.0),
        (TractParam::Cons1Width, 1.0),
        (TractParam::Cons1Level, -6.0),
        (TractParam::Cons2Level, 0.0),
        (TractParam::Mix, 60.0),
    ] {
        let mut set = on.to_vec();
        set.push((p, v));
        let got = phrase_bits(&with(Patch::init(), tract("tract1", &set)));
        assert!(got != base, "{p:?} = {v} changes nothing");
    }
    // The second band is heard once its level is up.
    let up = [(TractParam::Consonant, 20.0), (TractParam::Cons2Level, 0.0)];
    let a = phrase_bits(&with(Patch::init(), tract("tract1", &up)));
    let mut moved = up.to_vec();
    moved.push((TractParam::Cons2Freq, 5_000.0));
    moved.push((TractParam::Cons2Width, 3.0));
    assert!(
        phrase_bits(&with(Patch::init(), tract("tract1", &moved))) != a,
        "the second band's centre and width change nothing"
    );
    // Without breath and consonant their shapes do nothing.
    let quiet = phrase_bits(&with(Patch::init(), tract("tract1", &[])));
    for (p, v) in [
        (TractParam::BreathWidth, 6.0),
        (TractParam::BreathLevel2, 12.0),
        (TractParam::Cons1Freq, 2_000.0),
        (TractParam::Cons2Level, 0.0),
    ] {
        let got = phrase_bits(&with(Patch::init(), tract("tract1", &[(p, v)])));
        assert!(got == quiet, "{p:?} changed a render without noise");
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Pass-through, silence, state, seeds, linearity
// ---------------------------------------------------------------------------------------------------------------

/// `mix` 0 is the identity, bit for bit, with every path at full: the noise is never heard dry.
#[test]
fn tract_mix_zero_renders_the_same_bits_as_no_tract() {
    let bare = phrase_bits(&Patch::init());
    let m = tract(
        "tract1",
        &[
            (TractParam::Mix, 0.0),
            (TractParam::Breath, 100.0),
            (TractParam::Consonant, 100.0),
            (TractParam::Bw1, 20.0),
            (TractParam::BreathLevel2, 12.0),
            (TractParam::Cons2Level, 12.0),
        ],
    );
    assert!(
        phrase_bits(&with(Patch::init(), m)) == bare,
        "mix 0 is not the bare patch"
    );
}

/// The voice, the breath and the consonant at 0 with the mix at 100 %: silence.
#[test]
fn every_path_at_zero_is_silence() {
    let m = tract("tract1", &[(TractParam::Voice, 0.0)]);
    let (l, r, _) = render(&with(Patch::init(), m), &phrase(), 48_000, 100, SEED);
    assert!(l.iter().chain(&r).all(|&x| x == 0.0));
}

/// Two tracts in a chain keep separate state: a second at `mix` 0 changes nothing, and swapping them changes the
/// output.
#[test]
fn two_tracts_keep_separate_state() {
    let a = [
        (TractParam::Breath, 20.0),
        (TractParam::F1, 300.0),
        (TractParam::Bw2, 60.0),
    ];
    let b = [(TractParam::Consonant, 30.0), (TractParam::F3, 2_000.0)];
    let one = phrase_bits(&with(Patch::init(), tract("tract1", &a)));
    let silent_second = with(
        with(Patch::init(), tract("tract1", &a)),
        tract(
            "tract2",
            &[(TractParam::Mix, 0.0), (TractParam::Breath, 50.0)],
        ),
    );
    assert!(
        phrase_bits(&silent_second) == one,
        "the second tract touched the first's state"
    );
    let ab = with(
        with(Patch::init(), tract("tract1", &a)),
        tract("tract2", &b),
    );
    let ba = with(
        with(Patch::init(), tract("tract1", &b)),
        tract("tract2", &a),
    );
    let (xab, xba) = (phrase_bits(&ab), phrase_bits(&ba));
    assert!(xab != one && xab != xba);
    assert!(phrase_bits(&ab) == xab, "the two tracts share state");
}

/// The noise comes from the render seed, the module id and the note: reproducible, another render seed or another
/// module id gives another stream, two notes get different streams, and an amount never moves the stream (breath alone
/// at 60 % is twice breath alone at 30 %, to rounding).
#[test]
fn the_noise_is_seeded_per_note_and_never_by_a_parameter() {
    let breath_only = |breath: f32, name: &str| {
        let mut p = Patch::init();
        p.generators[0].values[OscParam::Level.index()] = 0.0;
        with(p, tract(name, &[(TractParam::Breath, breath)]))
    };
    let notes = [note(48, 0, 20_000), note(60, 0, 20_000)];
    let run = |p: &Patch, seed: u64| render(p, &notes, 24_000, 256, seed).0;
    let a = run(&breath_only(30.0, "tract1"), SEED);
    assert!(a.iter().any(|&x| x != 0.0));
    assert_eq!(bits(&a), bits(&run(&breath_only(30.0, "tract1"), SEED)));
    assert_ne!(bits(&a), bits(&run(&breath_only(30.0, "tract1"), SEED + 1)));
    assert_ne!(bits(&a), bits(&run(&breath_only(30.0, "tract7"), SEED)));
    let b = run(&breath_only(60.0, "tract1"), SEED);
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
    let single = render(&breath_only(30.0, "tract1"), &notes[..1], 24_000, 256, SEED).0;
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
/// of the noise alone (the oscillator silent), to rounding.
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
// Stability, tail, FTZ, allocation
// ---------------------------------------------------------------------------------------------------------------

/// LFOs between 23 and 50 Hz at full depth on every continuous control, with narrow widths at the base: finite and
/// bounded for 10 s of overlapping notes. A cascade swept several octaves at audio rates rings far above its static
/// gain (docs/dsp/vocal.md, "Fast sweeps"; docs/dsp/tract.md), so the bound is loose on purpose: finite, and no worse.
#[test]
fn a_tract_survives_audio_rate_modulation_of_everything() {
    let mut p = with(
        Patch::init(),
        tract(
            "tract1",
            &[
                (TractParam::Bw1, 40.0),
                (TractParam::Bw2, 40.0),
                (TractParam::Bw3, 40.0),
                (TractParam::Breath, 30.0),
                (TractParam::Consonant, 30.0),
                (TractParam::Cons2Level, 0.0),
            ],
        ),
    );
    let dsts: Vec<&str> = ModuleKind::Tract.params().iter().map(|s| s.key).collect();
    // Eight modulators at most: seven LFOs drive the 24 controls in turn.
    for i in 0..7 {
        let mut lfo = ModuleInstance::new(id(&format!("lfo{}", i + 1)), ModuleKind::Lfo);
        lfo.values[LfoParam::Rate.index()] = [50.0f32, 37.0, 43.0, 29.0, 23.0, 47.0, 31.0][i];
        p.modulators.push(lfo);
    }
    p.routes = dsts
        .iter()
        .enumerate()
        .map(|(i, d)| route(&format!("lfo{}", i % 7 + 1), &format!("tract1.{d}"), 100.0))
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
    eprintln!("tract under audio-rate modulation of everything: peak {peak}");
    assert_eq!(bad, 0);
    assert!(peak < 10_000.0, "peak {peak}");
}

/// Speech-rate motion: an LFO at 5 Hz sweeping `f2` over its whole range and one at 3 Hz on `f1`, with breath, for 5 s:
/// within 3 times the tract's peak at rest (`vocal`'s cascade's bound for the same motion).
#[test]
fn a_tract_follows_speech_rate_vowel_moves_without_ringing_up() {
    let base = || {
        with(
            Patch::init(),
            tract("tract1", &[(TractParam::Breath, 10.0)]),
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
        route("lfo1", "tract1.f2", 100.0),
        route("lfo2", "tract1.f1", 100.0),
    ];
    let peak = peak_of(&moving);
    eprintln!("tract at rest {rest}, under speech-rate vowel moves {peak}");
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

#[test]
fn a_40_s_tail_through_tracts_holds_no_subnormals() {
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
fn a_tract_never_allocates_in_process() {
    use enth_engine::Event;
    let mut p = tail_patch(400.0, noisy_pair());
    let mut lfo = ModuleInstance::new(id("lfo1"), ModuleKind::Lfo);
    lfo.values[LfoParam::Rate.index()] = 30.0;
    p.modulators.push(lfo);
    p.routes = vec![
        route("lfo1", "tract1.f2", 80.0),
        route("lfo1", "tract2.breath", 80.0),
        route("lfo1", "tract2.cons1_freq", 80.0),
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
fn a_tract_renders_the_same_bits_under_every_ftz_mode() {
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
