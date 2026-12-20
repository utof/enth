//! The vocal tract behind the `tract` module (lane V3F, 2026-12-20). Notes and the reasons: `docs/dsp/tract.md`.
//!
//! One voice's pitched sound, its breath and its consonant, **each through a filter of its own**, summed:
//!
//! ```text
//! n       = white noise in [−1, 1), one xorshift32 stream per note (`noise`'s generator and seeding)
//! c_i     = f_i · 2^(shift/12), i = 1…4, each at least CASCADE_SPACING above the one below; c_5 = F5_HZ · 2^(shift/12)
//! B_i     = bw_i · 2^(shift/12) (B_5 = B5_HZ · 2^(shift/12))
//! vowel   = voice · lp(c_5, B_5) ← … ← lp(c_1, B_1) ← G·x            Klatt's cascade, a width per formant
//! breath  = breath · Σ_{i=1..4} s_i · g_i · bp(c_i, B_i · breath_width)[n]   its own bank at the same centres
//! cons    = consonant · Σ_{j=1,2} h_j · bp(band_j)[n]                      two free bands beside the tract
//! out     = (1 − mix)·x + mix·(vowel + breath + cons)
//! ```
//!
//! - **The vowel** is `vocal`'s cascade (Klatt 1980, JASA 67(3): five two-pole resonators in series, each read at its
//!   low-pass output, unity at DC and `1/k` at its centre) with what `vocal` fixes made free: **F4 moves**, and **each
//!   formant has its own width in Hz**, pre-warped for the bilinear transform as `vocal`'s speech mode does
//!   (`k = 2π·B / (fs·sin(2π·c/fs))`). F5 stays at Klatt's typical 3750 Hz, 200 Hz wide, times the shift. The centres
//!   keep their order ([`vocal::CASCADE_SPACING`]). The input gain `G` is [`GAIN`] (−6 dB, `vocal`'s cascade at
//!   resonance 50 %), lowered when the cascade's peak estimate passes [`vocal::CASCADE_CEILING`] (+24 dB), so narrow,
//!   clustered formants cannot multiply without bound.
//! - **The breath** is the noise through a parallel bank of four unity-peak band-passes at the vowel's own (ordered,
//!   shifted) centres, as aspiration has the formants of the vowel it leads into, but with **its own widths**
//!   (`breath_width` times the vowel's: an open glottis damps the formants of breath) and **its own gain per
//!   formant** (`breath_level1`–`4`). The signs alternate (+, −, +, −, as `formant`'s and Klatt's parallel branch), so
//!   the sum does not dig a notch between two neighbouring peaks.
//! - **The consonant** is the noise through two unity-peak band-passes beside the tract (Klatt and Klatt 1990's
//!   KLSYN88 shapes frication with parallel resonators of its own gains and widths; here two free bands), each with a
//!   level. **Both −3 dB edges are pre-warped**, so a band is `width` octaves wide at every sample rate (`vocal`'s
//!   band warps only its centre and comes out narrower near Nyquist, by an amount that depends on the sample rate);
//!   the upper edge stops at [`svf::MAX_CUTOFF_FRACTION`]·fs.
//! - **Amounts at the outputs.** `voice`, `breath` and `consonant` scale their paths' outputs, so a path at 0 is
//!   exactly silent and a noise branch at 0 at both ends of a segment does not run (its state is zeroed: it starts
//!   cold when it rises again, under its amount's ramp from 0). The vowel's cascade always runs: its input is the
//!   voice.
//! - **The noise** is drawn every sample whatever the amounts, so the stream depends only on the seed and the samples
//!   since the note began, and a level never moves it.
//! - **Zipper-free, as `vocal`:** every coefficient, weight and amount ramps linearly across the segment from the
//!   previous segment's end; a moving cascade ramps each section's warped frequency `g` and damping `k` and rebuilds
//!   its coefficients per sample (one division per section), because a straight line between two low-pass coefficient
//!   sets can pass through a damping below both ends', which five sections in series multiply.
//!
//! Determinism: transcendentals (`exp2`, `tan`, `sin`) only in [`Tuning::new`], through `util::math`; the per-sample
//! code is `+ − × ÷`, no `mul_add`. States are flushed once per block. Written from the papers and from `vocal`'s,
//! `formant`'s and `svf`'s equations; no code is ported.

use crate::formant::MAX_SHIFT;
use crate::noise::White;
use crate::svf::{self, Coeffs};
use crate::util::flush::flush;
use crate::util::math;
use crate::vocal::{self, CASCADE_CEILING, CASCADE_SPACING, K_MAX, K_MIN, level_gain};

/// The formants the patch moves (the cascade's first four sections, and the breath bank's four).
pub const FORMANTS: usize = 4;
/// The cascade's sections: the four formants and a fixed fifth (`vocal`'s cascade length).
pub const SECTIONS: usize = vocal::CASCADE;
/// The consonant's bands.
pub const BANDS: usize = 2;
/// The fixed fifth formant before `shift`, Hz (Klatt 1980, Table I's typical F5; `vocal`'s).
pub const F5_HZ: f32 = vocal::UPPER_HZ[1];
/// The fifth formant's width before `shift`, Hz (Table I's typical B5; `vocal`'s in its speech mode).
pub const B5_HZ: f32 = vocal::UPPER_SPEECH_BANDWIDTH_HZ[1];
/// The cascade's input gain (−6 dB): `vocal`'s cascade gain at resonance 50 %, the widths this kind starts from.
pub const GAIN: f32 = vocal::CASCADE_GAIN;
/// The breath bank's signs, alternating as `formant`'s and Klatt's parallel branch.
pub const BREATH_SIGNS: [f32; FORMANTS] = [1.0, -1.0, 1.0, -1.0];
/// A consonant band is at least this many octaves wide, also when the top clamp squeezes it.
pub const MIN_BAND_OCTAVES: f32 = 0.1;
/// A consonant band is at most this many octaves wide (the catalogue's range is 0.5–6).
pub const MAX_BAND_OCTAVES: f32 = 8.0;

const _: () = assert!(SECTIONS == FORMANTS + 1);

/// One consonant band: its centre (Hz, the geometric mean of its edges), its width (octaves between the −3 dB
/// edges) and its level (dB; at or below [`vocal::LEVEL_OFF_DB`] the band is off).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    /// Centre, Hz.
    pub freq: f32,
    /// Width, octaves.
    pub width: f32,
    /// Level, dB.
    pub level_db: f32,
}

/// What shapes the three paths: the inputs of a [`Tuning`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    /// The four formants, Hz, before `shift`.
    pub formants: [f32; FORMANTS],
    /// Their widths, Hz, before `shift`.
    pub widths: [f32; FORMANTS],
    /// Semitones, every tract centre and width (clamped to ±[`MAX_SHIFT`]; NaN is 0). The bands do not move.
    pub shift: f32,
    /// The breath bank's widths against the vowel's (a factor; NaN or below 0 is 1).
    pub breath_width: f32,
    /// The breath's level at each formant, dB (0 dB is unity peak; at or below −60 dB off; NaN is 0 dB).
    pub breath_db: [f32; FORMANTS],
    /// The consonant's two bands.
    pub bands: [Band; BANDS],
}

/// The coefficients of one moment: the cascade, its gain, the breath bank and its weights, the bands and theirs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuning {
    /// The cascade's sections, F1 to F5, read at their low-pass outputs.
    pub tract: [Coeffs; SECTIONS],
    /// The cascade's input gain.
    pub gain: f32,
    /// The breath bank's sections (the same warped centres as `tract`'s first four, their own damping).
    pub breath: [Coeffs; FORMANTS],
    /// Each breath section's weight on its `v1` output: its sign times its level's gain times its `k` (unity peak).
    pub breath_out: [f32; FORMANTS],
    /// The consonant's sections.
    pub bands: [Coeffs; BANDS],
    /// Each band's weight on its `v1` output: its level's gain times its `k` (unity peak).
    pub band_out: [f32; BANDS],
}

/// The shift as a frequency ratio, as `vocal` and `formant` compute it.
fn shift_ratio(shift: f32) -> f32 {
    if shift == 0.0 || shift.is_nan() {
        1.0
    } else {
        math::exp2f(shift.clamp(-MAX_SHIFT, MAX_SHIFT) / 12.0)
    }
}

/// The centre a section really gets: [`Coeffs::new`]'s clamp to 20 Hz … 0.45·fs (NaN is 20 Hz).
fn clamped_centre(hz: f32, sample_rate: f32) -> f32 {
    let hi = svf::MAX_CUTOFF_FRACTION * sample_rate;
    if hz >= svf::MIN_CUTOFF_HZ {
        hz.min(hi)
    } else {
        svf::MIN_CUTOFF_HZ
    }
}

/// The damping that makes a section centred at `centre` Hz (already clamped) `bw` Hz wide at −3 dB after the
/// bilinear transform, to first order in the bandwidth (`vocal`'s speech-mode formula): `k = 2π·bw / (fs ·
/// sin(2π·centre/fs))`. Clamped to [`K_MIN`]`..=`[`K_MAX`]; NaN is [`K_MAX`] (the most damped).
#[must_use]
pub fn width_k(bw: f32, centre: f32, sample_rate: f32) -> f32 {
    let two_pi = 2.0 * core::f32::consts::PI;
    let s = math::sinf(two_pi * centre / sample_rate);
    let k = two_pi * bw / (sample_rate * s);
    if k <= K_MAX { k.max(K_MIN) } else { K_MAX }
}

/// A TPT section's coefficients from its warped frequency `g = tan(π·f/fs)` and damping `k` (`Coeffs::new`'s three
/// lines).
#[inline]
fn section(g: f32, k: f32) -> Coeffs {
    let a1 = 1.0 / (1.0 + g * (g + k));
    let a2 = g * a1;
    let a3 = g * a2;
    Coeffs { a1, a2, a3, k }
}

/// The cascade's centres for `formants` shifted by `shift` semitones, before the sample-rate clamp: the four formants
/// and [`F5_HZ`], all times the shift, each pushed to at least [`CASCADE_SPACING`] above the one below (a NaN centre
/// is lifted to that floor; a NaN first one is 20 Hz).
#[must_use]
pub fn centres(formants: &[f32; FORMANTS], shift: f32) -> [f32; SECTIONS] {
    let ratio = shift_ratio(shift);
    let mut c = [
        formants[0] * ratio,
        formants[1] * ratio,
        formants[2] * ratio,
        formants[3] * ratio,
        F5_HZ * ratio,
    ];
    if c[0].is_nan() {
        c[0] = svf::MIN_CUTOFF_HZ;
    }
    for i in 1..SECTIONS {
        let floor = c[i - 1] * CASCADE_SPACING;
        if c[i].is_nan() || c[i] < floor {
            c[i] = floor;
        }
    }
    c
}

/// A consonant band's −3 dB edges in Hz, as the filter gets them: `freq · 2^(∓width/2)`, the width clamped to
/// [`MIN_BAND_OCTAVES`]`..=`[`MAX_BAND_OCTAVES`] (NaN is the minimum), the centre at least 20 Hz (NaN is 20 Hz), the
/// upper edge at most [`svf::MAX_CUTOFF_FRACTION`]·fs, the lower one at least 20 Hz and at least
/// [`MIN_BAND_OCTAVES`] below the upper.
#[must_use]
pub fn band_edges(freq: f32, width: f32, sample_rate: f32) -> (f32, f32) {
    let w = if width >= MIN_BAND_OCTAVES {
        width.min(MAX_BAND_OCTAVES)
    } else {
        MIN_BAND_OCTAVES
    };
    let f = if freq >= svf::MIN_CUTOFF_HZ {
        freq
    } else {
        svf::MIN_CUTOFF_HZ
    };
    let half = math::exp2f(0.5 * w);
    let hi = (f * half).min(svf::MAX_CUTOFF_FRACTION * sample_rate);
    let lo_cap = hi / math::exp2f(MIN_BAND_OCTAVES);
    let lo = (f / half).max(svf::MIN_CUTOFF_HZ).min(lo_cap);
    (lo, hi)
}

/// A consonant band's section and its weight: with `t = tan(π·f/fs)` at the two edges of [`band_edges`], `g =
/// √(t_lo·t_hi)` and `k = (t_hi − t_lo)/g` put the digital band's −3 dB points exactly on both edges (the analogue
/// band-pass `k·s/(s² + k·s + 1)` is −3 dB where `|1 − Ω²| = k·Ω`, `Ω = t/g`). The weight is the level's gain times
/// `k`, so the band peaks at the level.
#[must_use]
pub fn band(b: &Band, sample_rate: f32) -> (Coeffs, f32) {
    let (lo, hi) = band_edges(b.freq, b.width, sample_rate);
    let pi = core::f32::consts::PI;
    let t_lo = math::tanf(pi * lo / sample_rate);
    let t_hi = math::tanf(pi * hi / sample_rate);
    let g = (t_lo * t_hi).sqrt();
    let k = (t_hi - t_lo) / g;
    (section(g, k), level_gain(b.level_db) * k)
}

impl Tuning {
    /// The tuning for `shape` at `sample_rate`. Transcendentals: one `exp2` for the shift, five `tan` and five `sin`
    /// for the tract (the breath reuses them), four `tan` and four `exp2` for the bands, and up to six `exp2` for the
    /// levels.
    #[must_use]
    pub fn new(shape: &Shape, sample_rate: f32) -> Self {
        let ratio = shift_ratio(shape.shift);
        let c = centres(&shape.formants, shape.shift);
        let widths = [
            shape.widths[0] * ratio,
            shape.widths[1] * ratio,
            shape.widths[2] * ratio,
            shape.widths[3] * ratio,
            B5_HZ * ratio,
        ];
        let pi = core::f32::consts::PI;
        let clamped: [f32; SECTIONS] = core::array::from_fn(|i| clamped_centre(c[i], sample_rate));
        let g: [f32; SECTIONS] =
            core::array::from_fn(|i| math::tanf(pi * clamped[i] / sample_rate));
        let tract: [Coeffs; SECTIONS] =
            core::array::from_fn(|i| section(g[i], width_k(widths[i], clamped[i], sample_rate)));
        let peak = GAIN * vocal::cascade_peak_estimate(&tract);
        let gain = if peak > CASCADE_CEILING {
            GAIN * (CASCADE_CEILING / peak)
        } else {
            GAIN
        };
        let spread = if shape.breath_width > 0.0 {
            shape.breath_width
        } else {
            1.0
        };
        let breath_k: [f32; FORMANTS] =
            core::array::from_fn(|i| width_k(widths[i] * spread, clamped[i], sample_rate));
        let breath = core::array::from_fn(|i| section(g[i], breath_k[i]));
        let breath_out = core::array::from_fn(|i| {
            BREATH_SIGNS[i] * level_gain(shape.breath_db[i]) * breath_k[i]
        });
        let (b0, w0) = band(&shape.bands[0], sample_rate);
        let (b1, w1) = band(&shape.bands[1], sample_rate);
        Self {
            tract,
            gain,
            breath,
            breath_out,
            bands: [b0, b1],
            band_out: [w0, w1],
        }
    }
}

/// `Ω = tan(π·f/fs) / g` for a section, in `f64` (`g = a2/a1`).
fn omega(c: &Coeffs, tw: f64) -> f64 {
    tw / (f64::from(c.a2) / f64::from(c.a1))
}

/// The magnitude of the vowel path's exact digital response at `freq_hz`, the input gain included (`voice` and `mix`
/// at 100 %): the product of its sections' low-pass responses (each the bilinear transform of `1/(s² + k·s + 1)` with
/// a pre-warped centre).
#[must_use]
pub fn tract_response(t: &Tuning, freq_hz: f64, sample_rate: f64) -> f64 {
    let tw = math::tan(core::f64::consts::PI * freq_hz / sample_rate);
    t.tract.iter().fold(f64::from(t.gain), |acc, c| {
        let om = omega(c, tw);
        let k = f64::from(c.k);
        let d = (1.0 - om * om) * (1.0 - om * om) + k * k * om * om;
        acc / d.sqrt()
    })
}

/// The magnitude of a sum of parallel sections read at `v1` with weights `out` (each `out·jΩ / (1 − Ω² + j·k·Ω)`).
fn parallel_response(sections: &[Coeffs], out: &[f32], freq_hz: f64, sample_rate: f64) -> f64 {
    let tw = math::tan(core::f64::consts::PI * freq_hz / sample_rate);
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (c, &o) in sections.iter().zip(out) {
        let om = omega(c, tw);
        let a = 1.0 - om * om;
        let b = f64::from(c.k) * om;
        let s = f64::from(o) * om / (a * a + b * b);
        re += s * b;
        im += s * a;
    }
    (re * re + im * im).sqrt()
}

/// The magnitude of the breath path's exact digital response at `freq_hz` (from the noise, `breath` at 100 %).
#[must_use]
pub fn breath_response(t: &Tuning, freq_hz: f64, sample_rate: f64) -> f64 {
    parallel_response(&t.breath, &t.breath_out, freq_hz, sample_rate)
}

/// The magnitude of the consonant path's exact digital response at `freq_hz` (from the noise, `consonant` at
/// 100 %).
#[must_use]
pub fn consonant_response(t: &Tuning, freq_hz: f64, sample_rate: f64) -> f64 {
    parallel_response(&t.bands, &t.band_out, freq_hz, sample_rate)
}

/// One voice's state: the cascade's, the breath bank's and the bands' integrators, and the noise stream.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    tract: [[f32; 2]; SECTIONS],
    breath: [[f32; 2]; FORMANTS],
    bands: [[f32; 2]; BANDS],
    white: White,
}

impl State {
    /// A silent tract whose noise stream starts from `seed` (`noise`'s [`White::from_seed`]).
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self {
            tract: [[0.0; 2]; SECTIONS],
            breath: [[0.0; 2]; FORMANTS],
            bands: [[0.0; 2]; BANDS],
            white: White::from_seed(seed),
        }
    }

    fn values(&self) -> impl Iterator<Item = &f32> {
        self.tract
            .iter()
            .chain(&self.breath)
            .chain(&self.bands)
            .flatten()
    }

    /// Whether any filter state is subnormal (test support).
    #[must_use]
    pub fn has_subnormal(&self) -> bool {
        self.values().any(|v| v.is_subnormal())
    }

    /// The largest integrator magnitude (test support).
    #[must_use]
    pub fn peak(&self) -> f32 {
        self.values().fold(0.0, |m, v| m.max(v.abs()))
    }

    /// Whether the breath bank's and the bands' states are exactly zero (test support: an idle branch is cleared).
    #[must_use]
    pub fn noise_branches_are_silent(&self) -> bool {
        self.breath == [[0.0; 2]; FORMANTS] && self.bands == [[0.0; 2]; BANDS]
    }

    /// The noise generator (test support: its position depends only on the samples run).
    #[must_use]
    pub fn white(&self) -> &White {
        &self.white
    }
}

/// What one segment needs: the tuning at its start and end, and the mix, voice, breath and consonant (fractions, 0–1)
/// at both.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    /// The tuning at the start of the block.
    pub from: Tuning,
    /// The tuning at the end of the block.
    pub to: Tuning,
    /// The mix at the start and the end (clamped to 0–1; NaN is 0).
    pub mix: [f32; 2],
    /// The voice at the start and the end (clamped to 0–1; NaN is 0).
    pub voice: [f32; 2],
    /// The breath at the start and the end (clamped to 0–1; NaN is 0).
    pub breath: [f32; 2],
    /// The consonant at the start and the end (clamped to 0–1; NaN is 0).
    pub consonant: [f32; 2],
}

#[inline(always)]
fn unit(m: f32) -> f32 {
    if m.is_nan() { 0.0 } else { m.clamp(0.0, 1.0) }
}

#[inline(always)]
fn units(m: [f32; 2]) -> [f32; 2] {
    [unit(m[0]), unit(m[1])]
}

/// Run the tract over `io` in place. At mix 0 at both ends `io` is not written (the input passes bit for bit) while
/// every state keeps running; the noise stream advances by `N` either way.
pub fn process_block<const N: usize>(state: &mut State, seg: &Segment, io: &mut [f32; N]) {
    let mut noise = [0.0f32; N];
    for n in &mut noise {
        *n = state.white.next_f32();
    }
    let (voice, breath, cons, mix) = (
        units(seg.voice),
        units(seg.breath),
        units(seg.consonant),
        units(seg.mix),
    );
    let (from, to) = (&seg.from, &seg.to);
    let mut wet = [0.0f32; N];
    if from.tract == to.tract && from.gain == to.gain {
        run_tract::<false, N>(&mut state.tract, from, to, voice, io, &mut wet);
    } else {
        run_tract::<true, N>(&mut state.tract, from, to, voice, io, &mut wet);
    }
    if breath == [0.0, 0.0] {
        // Silent: the bank starts cold whenever the breath rises from 0 again.
        state.breath = [[0.0; 2]; FORMANTS];
    } else {
        let a = (&from.breath, &from.breath_out);
        let b = (&to.breath, &to.breath_out);
        if a == b {
            run_parallel::<false, FORMANTS, N>(&mut state.breath, a, b, breath, &noise, &mut wet);
        } else {
            run_parallel::<true, FORMANTS, N>(&mut state.breath, a, b, breath, &noise, &mut wet);
        }
    }
    if cons == [0.0, 0.0] {
        state.bands = [[0.0; 2]; BANDS];
    } else {
        let a = (&from.bands, &from.band_out);
        let b = (&to.bands, &to.band_out);
        if a == b {
            run_parallel::<false, BANDS, N>(&mut state.bands, a, b, cons, &noise, &mut wet);
        } else {
            run_parallel::<true, BANDS, N>(&mut state.bands, a, b, cons, &noise, &mut wet);
        }
    }
    if mix == [1.0, 1.0] {
        *io = wet;
    } else if mix != [0.0, 0.0] {
        let mut m = mix[0];
        let dm = (mix[1] - m) / N as f32;
        for (x, &w) in io.iter_mut().zip(&wet) {
            m += dm;
            *x = (1.0 - m) * *x + m * w;
        }
    }
    for v in state
        .tract
        .iter_mut()
        .chain(&mut state.breath)
        .chain(&mut state.bands)
        .flatten()
    {
        *v = flush(*v);
    }
}

/// The cascade on `G·x`, scaled by the voice, into `wet` (which it overwrites): five sections in series read at their
/// low-pass outputs, ramped from `from` to `to` (each section's `g` and `k`, rebuilding its coefficients per sample).
#[inline(always)]
fn run_tract<const RAMP: bool, const N: usize>(
    st: &mut [[f32; 2]; SECTIONS],
    from: &Tuning,
    to: &Tuning,
    voice: [f32; 2],
    io: &[f32; N],
    wet: &mut [f32; N],
) {
    let n = N as f32;
    let at = if RAMP { from } else { to };
    let mut a1: [f32; SECTIONS] = core::array::from_fn(|i| at.tract[i].a1);
    let mut a2: [f32; SECTIONS] = core::array::from_fn(|i| at.tract[i].a2);
    let mut a3: [f32; SECTIONS] = core::array::from_fn(|i| at.tract[i].a3);
    let g_of = |c: &Coeffs| c.a2 / c.a1;
    let mut g: [f32; SECTIONS] = core::array::from_fn(|i| g_of(&at.tract[i]));
    let mut k: [f32; SECTIONS] = core::array::from_fn(|i| at.tract[i].k);
    let (dgs, dks): ([f32; SECTIONS], [f32; SECTIONS]) = if RAMP {
        (
            core::array::from_fn(|i| (g_of(&to.tract[i]) - g[i]) / n),
            core::array::from_fn(|i| (to.tract[i].k - k[i]) / n),
        )
    } else {
        ([0.0; SECTIONS], [0.0; SECTIONS])
    };
    let mut gain = at.gain;
    let dg = if RAMP { (to.gain - gain) / n } else { 0.0 };
    let mut v = voice[0];
    let dv = (voice[1] - v) / n;
    let mut s1: [f32; SECTIONS] = core::array::from_fn(|i| st[i][0]);
    let mut s2: [f32; SECTIONS] = core::array::from_fn(|i| st[i][1]);
    for (&x, w) in io.iter().zip(wet.iter_mut()) {
        if RAMP {
            for i in 0..SECTIONS {
                g[i] += dgs[i];
                k[i] += dks[i];
                a1[i] = 1.0 / (1.0 + g[i] * (g[i] + k[i]));
                a2[i] = g[i] * a1[i];
                a3[i] = g[i] * a2[i];
            }
            gain += dg;
        }
        v += dv;
        // The gain at the input, as `vocal`'s cascade: since the centres ascend, no partial cascade peaks above the
        // whole, so the states stay as bounded as the output.
        let mut y = gain * x;
        for i in 0..SECTIONS {
            let v3 = y - s2[i];
            let v1 = a1[i] * s1[i] + a2[i] * v3;
            let v2 = s2[i] + a2[i] * s1[i] + a3[i] * v3;
            s1[i] = 2.0 * v1 - s1[i];
            s2[i] = 2.0 * v2 - s2[i];
            y = v2;
        }
        *w = v * y;
    }
    for i in 0..SECTIONS {
        st[i] = [s1[i], s2[i]];
    }
}

/// `M` parallel sections on the noise, read at `v1` with their weights, scaled by `amount` and added to `wet`; the
/// coefficients and weights ramp linearly from `from` to `to` (`formant`'s way: the band output, weighted by `k`,
/// stays bounded along a straight line between two coefficient sets).
#[inline(always)]
fn run_parallel<const RAMP: bool, const M: usize, const N: usize>(
    st: &mut [[f32; 2]; M],
    (from, from_out): (&[Coeffs; M], &[f32; M]),
    (to, to_out): (&[Coeffs; M], &[f32; M]),
    amount: [f32; 2],
    noise: &[f32; N],
    wet: &mut [f32; N],
) {
    let n = N as f32;
    let (at, at_out) = if RAMP { (from, from_out) } else { (to, to_out) };
    let mut a1: [f32; M] = core::array::from_fn(|i| at[i].a1);
    let mut a2: [f32; M] = core::array::from_fn(|i| at[i].a2);
    let mut a3: [f32; M] = core::array::from_fn(|i| at[i].a3);
    let mut o: [f32; M] = *at_out;
    let (d1, d2, d3, dout): ([f32; M], [f32; M], [f32; M], [f32; M]) = if RAMP {
        (
            core::array::from_fn(|i| (to[i].a1 - a1[i]) / n),
            core::array::from_fn(|i| (to[i].a2 - a2[i]) / n),
            core::array::from_fn(|i| (to[i].a3 - a3[i]) / n),
            core::array::from_fn(|i| (to_out[i] - o[i]) / n),
        )
    } else {
        ([0.0; M], [0.0; M], [0.0; M], [0.0; M])
    };
    let mut b = amount[0];
    let db = (amount[1] - b) / n;
    let mut s1: [f32; M] = core::array::from_fn(|i| st[i][0]);
    let mut s2: [f32; M] = core::array::from_fn(|i| st[i][1]);
    for (&nz, w) in noise.iter().zip(wet.iter_mut()) {
        if RAMP {
            for i in 0..M {
                a1[i] += d1[i];
                a2[i] += d2[i];
                a3[i] += d3[i];
                o[i] += dout[i];
            }
        }
        b += db;
        let mut acc = 0.0f32;
        for i in 0..M {
            let v3 = nz - s2[i];
            let v1 = a1[i] * s1[i] + a2[i] * v3;
            let v2 = s2[i] + a2[i] * s1[i] + a3[i] * v3;
            s1[i] = 2.0 * v1 - s1[i];
            s2[i] = 2.0 * v2 - s2[i];
            acc += o[i] * v1;
        }
        *w += b * acc;
    }
    for i in 0..M {
        st[i] = [s1[i], s2[i]];
    }
}

#[cfg(test)]
mod tests;
