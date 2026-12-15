//! The `grain` module (lane TEX, 2026-12-15; a hidden kind): a cloud of short grains read from a sound of the patch's
//! assets. The parameters and their meanings are `enth-patch/src/catalogue/grain.rs`; the reader is
//! `enth_dsp::sample`, as `attack`'s; `docs/dsp/grain.md` has the measurements.
//!
//! - **The asset** is prepared at plan compile ([`Grain::attach`], shared by id behind an `Arc`, as `attack`'s). No
//!   asset, or a missing one: silence.
//! - **The scheduler, per voice:** onsets every `sample_rate / density` samples from the note-on (an `f64` count, so
//!   the onsets fall on exact samples and the count never drifts by more than its rounding), at most
//!   [`MAX_GRAINS`] sounding; a grain due while that many sound is skipped. Grain `n` of a note draws its position
//!   offset, pitch offset and pan from `Rng::new(derive(seed, n))`, `seed` being
//!   `seeded_voice_seed(module seed, module key, note index)`, so every grain is the same bits whatever came before,
//!   whatever the render seed, and whatever was skipped.
//! - **A grain** takes, when it starts, its read position (`position` 100 % ends it at the sound's end at its starting
//!   pitch), its length, its window edges (raised cosines of at least [`MIN_EDGE_MS`], read from [`rise_table`]), its
//!   pitch ratio `2^(offset/12)` and its constant-power pan (`√2·cos`, `√2·sin` of `π/4·(1 + p)`: unity in the
//!   centre). Each segment every sounding grain reads at the voice's step (from the segment's mean pitch, as
//!   `attack`'s: bends and glide followed) times its own ratio. A grain that reaches the sound's end (a bend up, or a
//!   grain longer than the sound) fades out over the last [`MIN_EDGE_MS`] of source at its starting pitch, a raised
//!   cosine of the read position, and ends there: it never cuts, however fast it reads.
//! - **Out:** the grains' sum times `1/√overlap` (`density × length`, clamped to 1 … [`MAX_GRAINS`]), then `level`:
//!   left and right in a stereo plan, their mean in a mono one. Audio routes carry the mean before `level`.
//! - **State** is all by value (Rng position, sounding grains, their readers and windows), so a clone (an engine
//!   snapshot) resumes the same grains; the bank and the window table are shared, read-only.

use std::sync::Arc;

use enth_dsp::sample::{Bank, RISE_POINTS, Reader, rise, rise_table, shared, step};
use enth_dsp::util::math::{cos, exp2, sin};
use enth_dsp::util::rng::{Rng, derive};
use enth_patch::Asset;
use enth_patch::catalogue::{GrainParam, MAX_GRAINS};

use crate::module::{MAX_VOICES, PrepareCfg, RAMP, SEG, VoiceCx, VoiceProcessor, VoiceStart};
use crate::seed::seeded_voice_seed;

/// The shortest edge of a grain's window, ms (fades shorter than this would click).
pub const MIN_EDGE_MS: f32 = 1.0;

/// One sounding grain.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Grain1 {
    read: Reader,
    /// Its pitch ratio to the voice's step, `2^(offset/12)`.
    ratio: f64,
    /// Samples played.
    age: u32,
    /// Its length in samples.
    len: u32,
    /// Its window's edges in samples (at most half of `len`).
    edge: u32,
    /// The source frames (32.32) before the sound's end over which it fades out if it reaches there, `MIN_EDGE_MS`
    /// at its starting pitch: a grain that runs off the sound's end never cuts, however fast it reads.
    guard: u64,
    /// Its pan gains.
    left: f32,
    right: f32,
    /// Samples into the current segment before it starts (only in the segment it starts in).
    delay: u32,
}

impl Grain1 {
    /// The window at sample `a` of the grain: raised-cosine edges, 1 between, never 0 inside the grain.
    #[inline]
    fn window(&self, table: &[f32; RISE_POINTS + 1], a: u32) -> f32 {
        let span = (self.edge + 1) as f32;
        if a < self.edge {
            rise(table, (a + 1) as f32 / span)
        } else if a >= self.len - self.edge {
            rise(table, (self.len - a) as f32 / span)
        } else {
            1.0
        }
    }
}

/// One voice's cloud.
#[derive(Clone, Copy, Debug, PartialEq)]
struct VoiceState {
    /// `seeded_voice_seed(seed, module key, note index)`.
    seed: u64,
    /// Grains scheduled so far in this note (skipped ones included).
    serial: u64,
    /// Samples from the next segment's start to the next onset.
    next: f64,
    grains: [Option<Grain1>; MAX_GRAINS],
    /// The overlap gain at the end of the last segment (`None` before the first): ramped, so a jump of `density` or
    /// `length` never steps the level.
    gain: Option<f32>,
    /// Grains skipped because [`MAX_GRAINS`] sounded (saturating; for the tests and docs/dsp/grain.md).
    skipped: u32,
}

impl VoiceState {
    const fn silent() -> Self {
        Self {
            seed: 0,
            serial: 0,
            next: 0.0,
            grains: [None; MAX_GRAINS],
            gain: None,
            skipped: 0,
        }
    }
}

/// What a grain takes when it starts, per segment.
struct Spawn {
    /// The voice's step this segment, source frames per sample.
    voice_step: f64,
    /// [`MIN_EDGE_MS`] in samples.
    min_edge: u32,
    position: f64,
    position_spread: f64,
    len: u32,
    edge: u32,
    pitch_spread: f64,
    stereo_spread: f64,
}

/// The grain cloud.
#[derive(Clone)]
pub struct Grain {
    sample_rate: f32,
    /// [`MIN_EDGE_MS`] in samples (at least 1).
    min_edge: u32,
    table: &'static [f32; RISE_POINTS + 1],
    bank: Option<Arc<Bank>>,
    /// The asset's id, its first 8 bytes (0 without one): [`Grain::texture`].
    key: u64,
    /// One per voice slot, [`MAX_VOICES`] of them (17 KB), built at plan compile on the heap as `string`'s are, so
    /// the module stays small by value.
    voice: Vec<VoiceState>,
}

impl core::fmt::Debug for Grain {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Grain")
            .field("sample_rate", &self.sample_rate)
            .field("asset", &self.key)
            .field("frames", &self.bank.as_ref().map(|b| b.frames()))
            .finish_non_exhaustive()
    }
}

impl Grain {
    /// Prepare a `grain` without an asset (silent until [`attach`](Self::attach)); builds the window table on the
    /// first call.
    #[must_use]
    pub fn new(_values: &[f32], cfg: &PrepareCfg) -> Self {
        Self {
            sample_rate: cfg.sample_rate,
            min_edge: ((f64::from(MIN_EDGE_MS) * 0.001 * f64::from(cfg.sample_rate)).round()
                as u32)
                .max(1),
            table: rise_table(),
            bank: None,
            key: 0,
            voice: vec![VoiceState::silent(); MAX_VOICES],
        }
    }

    /// Give it the asset it reads (`None`, or an asset whose data is missing: silence). At plan compile only, as
    /// [`Attack::attach`](super::Attack::attach).
    pub fn attach(&mut self, asset: Option<&Asset>) {
        self.bank = None;
        self.key = 0;
        if let Some((a, pcm)) = asset.and_then(|a| a.pcm().map(|pcm| (a, pcm))) {
            let id = a.id();
            self.bank = Some(shared(id.0, a.rate(), pcm));
            let mut k = [0u8; 8];
            k.copy_from_slice(&id.0[..8]);
            self.key = u64::from_le_bytes(k) | 1;
        }
    }

    /// The asset it reads (0: none). A change between two plans is another sound, so the swap crossfades.
    #[must_use]
    pub fn texture(&self) -> u64 {
        self.key
    }

    /// Always stereo: an enabled `grain` turns the plan's stereo voice path on.
    #[must_use]
    pub fn is_stereo(&self) -> bool {
        true
    }
}

/// Start the grains due in the next segment (onsets `interval` samples apart, from `st.next`) and move `st.next` on
/// to the segment after it.
fn schedule(st: &mut VoiceState, bank: &Bank, s: &Spawn, interval: f64) {
    // Each onset on the first sample at or after the previous one plus the interval (`1/density` as it is in the
    // segment the previous one started in), from the note-on.
    while st.next.ceil() < SEG as f64 {
        spawn(st, bank, s, st.next.ceil().max(0.0) as u32);
        st.next += interval;
    }
    st.next -= SEG as f64;
}

/// Start grain `serial` of the voice in a free slot (`false`: none free, skipped).
fn spawn(st: &mut VoiceState, bank: &Bank, s: &Spawn, delay: u32) -> bool {
    let serial = st.serial;
    st.serial += 1;
    let Some(slot) = st.grains.iter_mut().find(|g| g.is_none()) else {
        st.skipped = st.skipped.saturating_add(1);
        return false;
    };
    let mut rng = Rng::new(derive(st.seed, serial));
    let (u_pos, u_pitch, u_pan) = (rng.unit_f64(), rng.unit_f64(), rng.unit_f64());
    let ratio = exp2(s.pitch_spread * (2.0 * u_pitch - 1.0) / 12.0);
    // The source the grain covers at today's pitch; `position` 100 % ends it at the sound's end.
    let span = f64::from(s.len) * s.voice_step * ratio;
    let room = (f64::from(bank.frames()) - span).max(0.0);
    let at = (s.position + s.position_spread * (2.0 * u_pos - 1.0)).clamp(0.0, 1.0);
    let angle = core::f64::consts::FRAC_PI_4 * (1.0 + s.stereo_spread * (2.0 * u_pan - 1.0));
    *slot = Some(Grain1 {
        read: Reader::new((at * room * 4_294_967_296.0) as u64),
        ratio,
        age: 0,
        len: s.len,
        edge: s.edge,
        guard: ((f64::from(s.min_edge) * s.voice_step * ratio * 4_294_967_296.0) as u64).max(1),
        left: (core::f64::consts::SQRT_2 * cos(angle)) as f32,
        right: (core::f64::consts::SQRT_2 * sin(angle)) as f32,
        delay,
    });
    true
}

impl VoiceProcessor for Grain {
    fn start_voice(&mut self, start: &VoiceStart<'_>) {
        let seed = start.params.base(GrainParam::Seed) as u32;
        self.voice[start.voice] = VoiceState {
            seed: seeded_voice_seed(seed, start.module_key, start.note_index),
            ..VoiceState::silent()
        };
    }

    #[allow(
        clippy::manual_midpoint,
        reason = "0.5·(L + R) in f32 is the mono fold's rounding; f32::midpoint widens to f64 and its code differs by target"
    )]
    fn process(&mut self, cx: &mut VoiceCx<'_>) {
        let p = cx.params;
        let Some(bank) = self.bank.as_deref() else {
            for &v in cx.voices {
                cx.io[v] = [0.0; SEG];
                if let Some(r) = cx.io_r.as_deref_mut() {
                    r[v] = [0.0; SEG];
                }
                if let Some(pre) = cx.pre_level.as_deref_mut() {
                    pre[v] = [0.0; SEG];
                }
            }
            return;
        };
        let sr = f64::from(self.sample_rate);
        let track = p.base(GrainParam::Track) >= 0.5;
        let root = p.base(GrainParam::Root);
        let speed = f64::from(bank.rate()) / sr;
        let stereo = cx.io_r.is_some();
        for &v in cx.voices {
            let density = f64::from(p.cur(GrainParam::Density, v)).max(1e-3);
            let length_s = f64::from(p.cur(GrainParam::Length, v)) * 0.001;
            let len = ((length_s * sr).round() as u32).max(2);
            let taper = 1.0 - 0.9 * f64::from(p.cur(GrainParam::Shape, v)) * 0.01;
            let edge = ((f64::from(len) * taper * 0.5).round() as u32)
                .max(self.min_edge)
                .min(len / 2);
            let semitones = |pitch: f32, semi: f32, fine: f32| {
                let key = if track { pitch - root } else { 0.0 };
                key + semi + fine * 0.01
            };
            let mean = f32::midpoint(
                semitones(
                    cx.notes.pitch_prev[v],
                    p.prev(GrainParam::Semi, v),
                    p.prev(GrainParam::Fine, v),
                ),
                semitones(
                    cx.notes.pitch_cur[v],
                    p.cur(GrainParam::Semi, v),
                    p.cur(GrainParam::Fine, v),
                ),
            );
            let voice_step = speed * exp2(f64::from(mean) / 12.0);
            let gain = (1.0 / (density * length_s).clamp(1.0, MAX_GRAINS as f64).sqrt()) as f32;
            let s = Spawn {
                voice_step,
                min_edge: self.min_edge,
                position: f64::from(p.cur(GrainParam::Position, v)) * 0.01,
                position_spread: f64::from(p.cur(GrainParam::PositionSpread, v)) * 0.01,
                len,
                edge,
                pitch_spread: f64::from(p.cur(GrainParam::PitchSpread, v)),
                stereo_spread: f64::from(p.cur(GrainParam::StereoSpread, v)) * 0.01,
            };

            let st = &mut self.voice[v];
            schedule(st, bank, &s, sr / density);

            let mut left = [0.0f32; SEG];
            let mut right = [0.0f32; SEG];
            let mut buf = [0.0f32; SEG];
            let end = u64::from(bank.frames()) << 32;
            for slot in &mut st.grains {
                let Some(g) = slot else { continue };
                let from = g.delay as usize;
                let n = (SEG - from).min((g.len - g.age) as usize);
                let out = &mut buf[..n];
                let (p0, inc) = (g.read.pos, step(voice_step * g.ratio));
                g.read.read(bank, inc, out);
                // Near the sound's end (rare): the guard's raised cosine, a function of the read position alone, so
                // a change of pitch never steps it.
                let near = end.saturating_sub(g.guard);
                let guarded = g.read.pos > near;
                for (i, &x) in out.iter().enumerate() {
                    let mut w = g.window(self.table, g.age + i as u32);
                    if guarded {
                        let pos = p0.saturating_add(inc * i as u64);
                        if pos >= end {
                            w = 0.0;
                        } else if pos > near {
                            w *= rise(self.table, (end - pos) as f32 / g.guard as f32);
                        }
                    }
                    let y = x * w;
                    left[from + i] += y * g.left;
                    right[from + i] += y * g.right;
                }
                g.age += n as u32;
                g.delay = 0;
                // Over at its length, or once it has read past the sound (silence from there on).
                if g.age >= g.len || g.read.pos >= end {
                    *slot = None;
                }
            }

            let g0 = st.gain.unwrap_or(gain);
            st.gain = Some(gain);
            let overlap = |i: usize| g0 + (gain - g0) * RAMP[i];
            if let Some(pre) = cx.pre_level.as_deref_mut() {
                pre[v] = core::array::from_fn(|i| (left[i] + right[i]) * 0.5 * overlap(i));
            }
            let (l0, l1) = (
                p.prev(GrainParam::Level, v) * 0.01,
                p.cur(GrainParam::Level, v) * 0.01,
            );
            let level = |i: usize| (l0 + (l1 - l0) * RAMP[i]) * overlap(i);
            if stereo {
                let io = &mut cx.io[v];
                for (i, o) in io.iter_mut().enumerate() {
                    *o = left[i] * level(i);
                }
                if let Some(r) = cx.io_r.as_deref_mut() {
                    for (i, o) in r[v].iter_mut().enumerate() {
                        *o = right[i] * level(i);
                    }
                }
            } else {
                for (i, o) in cx.io[v].iter_mut().enumerate() {
                    *o = (left[i] + right[i]) * 0.5 * level(i);
                }
            }
        }
    }

    fn copy_state_from(&mut self, other: &Self) {
        self.voice.copy_from_slice(&other.voice);
    }

    fn subnormals(&self) -> usize {
        self.voice
            .iter()
            .flat_map(|s| s.grains.iter().flatten())
            .filter(|g| g.left.is_subnormal() || g.right.is_subnormal())
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bank() -> Arc<Bank> {
        // A 1 s ramp at 48 kHz (synthesised).
        let pcm: Vec<i16> = (0..48_000).map(|i| (i % 20_000) as i16).collect();
        let a = Asset::from_pcm(48_000, pcm).unwrap();
        shared(a.id().0, a.rate(), a.pcm().unwrap())
    }

    fn settings(len: u32, edge: u32) -> Spawn {
        Spawn {
            voice_step: 1.0,
            min_edge: 48,
            position: 0.5,
            position_spread: 0.5,
            len,
            edge,
            pitch_spread: 12.0,
            stereo_spread: 1.0,
        }
    }

    fn voice(seed: u64) -> VoiceState {
        VoiceState {
            seed,
            ..VoiceState::silent()
        }
    }

    #[test]
    fn at_most_eight_grains_sound_and_the_rest_are_skipped() {
        let b = bank();
        let mut st = voice(7);
        // One onset per sample, each grain 10,000 samples long: 32 due in the segment, 8 start.
        schedule(&mut st, &b, &settings(10_000, 480), 1.0);
        assert_eq!(st.grains.iter().flatten().count(), MAX_GRAINS);
        assert_eq!((st.serial, st.skipped), (32, 24));
        let delays: Vec<u32> = st.grains.iter().flatten().map(|g| g.delay).collect();
        assert_eq!(delays, [0, 1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(st.next, 0.0);
        // 20 per second at 48 kHz: one every 2,400 samples, the first at the note-on.
        let mut st = voice(7);
        let mut started = Vec::new();
        for k in 0..300u32 {
            schedule(&mut st, &b, &settings(100, 10), 2_400.0);
            for g in st.grains.iter().flatten() {
                started.push(k * SEG as u32 + g.delay);
            }
            st.grains = [None; MAX_GRAINS];
        }
        assert_eq!(started, [0, 2_400, 4_800, 7_200]);
    }

    #[test]
    fn a_grain_is_the_same_whatever_came_before_it() {
        let b = bank();
        let s = settings(1_000, 100);
        // Grain 5 of a note, after five grains that started and after five that were skipped.
        let mut a = voice(99);
        let mut c = voice(99);
        for _ in 0..5 {
            assert!(spawn(&mut a, &b, &s, 0));
            a.grains = [None; MAX_GRAINS];
        }
        c.grains = [Some(dummy()); MAX_GRAINS];
        for _ in 0..5 {
            assert!(!spawn(&mut c, &b, &s, 0));
        }
        c.grains = [None; MAX_GRAINS];
        assert!(spawn(&mut a, &b, &s, 3));
        assert!(spawn(&mut c, &b, &s, 3));
        assert_eq!(a.grains[0], c.grains[0]);
        // Another seed (another note, another module, another `seed`), another grain.
        let mut d = voice(100);
        d.serial = 5;
        assert!(spawn(&mut d, &b, &s, 3));
        assert_ne!(d.grains[0], a.grains[0]);
    }

    fn dummy() -> Grain1 {
        Grain1 {
            read: Reader::new(0),
            ratio: 1.0,
            age: 0,
            len: 2,
            edge: 1,
            guard: 1 << 32,
            left: 1.0,
            right: 1.0,
            delay: 0,
        }
    }

    #[test]
    fn the_draws_stay_in_their_ranges() {
        let b = bank();
        let s = settings(4_800, 480);
        let mut st = voice(3);
        let (mut lo, mut hi) = (f64::MAX, 0.0f64);
        let mut pans = Vec::new();
        for _ in 0..2_000 {
            assert!(spawn(&mut st, &b, &s, 0));
            let g = st.grains[0].take().unwrap();
            lo = lo.min(g.ratio);
            hi = hi.max(g.ratio);
            // Constant power: left² + right² = 2 (1 + 1 in the centre).
            let power =
                f64::from(g.left) * f64::from(g.left) + f64::from(g.right) * f64::from(g.right);
            assert!((power - 2.0).abs() < 1e-5, "{power}");
            assert!(g.left >= 0.0 && g.right >= 0.0);
            pans.push(g.right - g.left);
            // The grain fits in the sound at its pitch.
            let start = g.read.pos as f64 / 4_294_967_296.0;
            assert!(start + 4_800.0 * g.ratio <= 48_000.0 + 1e-6 || start == 0.0);
        }
        // ±12 semitones: a ratio between ½ and 2, reaching near both.
        assert!(
            lo >= 0.5 && hi <= 2.0 && lo < 0.52 && hi > 1.95,
            "{lo} {hi}"
        );
        let (pl, pr) = pans
            .iter()
            .fold((0.0f32, 0.0f32), |(a, b), &p| (a.min(p), b.max(p)));
        assert!(pl < -1.35 && pr > 1.35, "{pl} {pr}");
        // In the centre with no spread: unity on both sides, bit for bit.
        let centre = Spawn {
            stereo_spread: 0.0,
            ..settings(4_800, 480)
        };
        assert!(spawn(&mut st, &b, &centre, 0));
        let g = st.grains[0].unwrap();
        assert_eq!((g.left, g.right), (1.0, 1.0));
    }

    #[test]
    fn the_window_rises_and_falls_smoothly_and_is_never_zero_inside() {
        let table = rise_table();
        for (len, edge) in [
            (240u32, 48u32),
            (4_800, 2_400),
            (4_800, 240),
            (2, 1),
            (101, 50),
        ] {
            let g = Grain1 {
                len,
                edge,
                ..dummy()
            };
            let w: Vec<f32> = (0..len).map(|a| g.window(table, a)).collect();
            assert!(w.iter().all(|&x| x > 0.0 && x <= 1.0), "{len} {edge}");
            // Symmetric, and no step larger than the raised cosine's own steepest, π/(2(edge + 1)).
            for a in 0..len as usize {
                assert!(
                    (w[a] - w[len as usize - 1 - a]).abs() < 1e-6,
                    "{len} {edge} {a}"
                );
            }
            let limit = core::f32::consts::PI / (2.0 * (edge + 1) as f32) * 1.001;
            let first = w[0];
            assert!(first <= limit, "{first}");
            for p in w.windows(2) {
                assert!((p[1] - p[0]).abs() <= limit, "{len} {edge}");
            }
        }
    }

    #[test]
    fn the_module_is_small_by_value_and_its_voices_live_on_the_heap() {
        // A plan's module enum is as large as its largest kind: 32 voice slots of 8 grain slots inline would make
        // every module of every plan 17 KB. `--nocapture` prints the sizes docs/dsp/grain.md quotes.
        let (module, voice) = (
            core::mem::size_of::<Grain>(),
            core::mem::size_of::<VoiceState>(),
        );
        eprintln!(
            "grain: {module} bytes by value; a voice's state {voice} bytes, {} for the {MAX_VOICES}",
            voice * MAX_VOICES
        );
        assert!(module <= 64, "{module}");
        assert!(voice <= 1_200, "{voice}");
    }

    #[test]
    fn the_rise_table_is_the_raised_cosine() {
        let t = rise_table();
        assert_eq!((t[0], t[RISE_POINTS]), (0.0, 1.0));
        for i in 0..=1_000 {
            let x = i as f32 / 1_000.0;
            let want = 0.5 - 0.5 * libm::cos(core::f64::consts::PI * f64::from(x));
            assert!((f64::from(rise(t, x)) - want).abs() < 1e-6, "{x}");
        }
    }
}
