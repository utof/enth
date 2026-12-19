//! The vocal filter behind the `vocal` module (lane VOX, 2026-12-14). Notes and measurements: `docs/dsp/vocal.md`.
//!
//! `formant`'s parallel bank of three band-passes, with what Klatt's cascade/parallel synthesiser (*Software for a
//! cascade/parallel formant synthesizer*, JASA 67(3), 1980, Fig. 6 and Tables I–III) controls separately and `formant`
//! fixes: the third formant's frequency, a level per formant, formant bandwidths in Hz, the cascade of all-pole
//! resonators Klatt uses for voicing, and a noise source of its own that reaches the output two ways, as aspiration
//! through the formants and as frication beside them. Written from the paper and from `formant`'s and `svf`'s
//! equations; no code is ported.
//!
//! ```text
//! n      = white noise in [−1, 1), one xorshift32 stream per note (`noise`'s generator and seeding)
//! in     = x + breath · n                                        aspiration: through the vocal tract (Klatt's AH)
//! tract  = M(Q) · ( g1·bp(f1') − g2·bp(f2') + ½·g3·bp(f3') )      Parallel: formant's bank, f_i' = f_i · 2^(shift/12)
//!        | ½ · lp(f1') · lp(f2') · lp(f3') · lp(F4') · lp(F5')      Cascade: Klatt's, F4/F5 3300/3750 Hz (Table I)
//! cons   = consonant · bp_c(n)                                   frication beside it, never through F1 (AF, AB)
//! out    = (1 − mix)·x + mix·(tract + cons)
//! ```
//!
//! - **Cascade** ([`Structure::Cascade`]): five TPT state-variable sections in series, each read at its low-pass
//!   output, which is Klatt's resonator (two poles, unity gain at DC, peak `1/k` at the centre): `f1`, `f2`, `f3` and
//!   a fixed F4 and F5 at Klatt's Table I values times the shift, with bandwidths 250 and 200 Hz in speech mode (Table
//!   I's B4, B5) or `f/Q` in relative mode. In series the formants' relative levels come out of their frequencies and
//!   widths as in speech (Klatt's rules), so the levels do nothing here; the fundamental passes at full level where
//!   the band-pass bank cuts it 12–20 dB below the F1 peak. **The formants keep their order**, each centre at least
//!   [`CASCADE_SPACING`] (2 semitones) above the one below (Klatt: two formants cannot come closer than about 200 Hz),
//!   so no two peaks coincide and multiply. The output gain is `½·√(10/Q)`: −6 dB at resonance 50 %, which puts a saw
//!   at about the bank's loudness, and a peak rises with resonance as the bank's does (`√Q`), not as `Q`.
//!
//! - **The bank is `formant`'s** ([`crate::formant::process_block`] and its loop): one [`formant::Tuning`] whose
//!   sections now differ in damping and weight. `g_i = 10^(level_i/20)`, 0 at −60 dB (off). **With `f3` 2.7 kHz,
//!   `bandwidth` relative and every level 0 dB the tuning is `formant::Tuning::new`'s, bit for bit, and with no breath
//!   and no consonant the block is `formant::process_block`'s**: a patch can swap the two kinds.
//! - **Bandwidth.** `Relative`: one Q for all three sections, as `formant` (`Q = 2·25^(resonance/100)`, bandwidth
//!   `f/Q`). `Speech`: each section `B_i = (70, 100, 140 Hz) · (10/Q) · 2^(shift/12)` wide (its damping pre-warped
//!   for the bilinear transform, [`speech_k`]), constant in Hz as the
//!   formants of speech are (Klatt's Table II: its medians), so resonance 50 % (Q 10) gives the table's widths and the
//!   resonance knob widens or narrows all three by the factor it gives `formant`'s; `shift` scales them with the
//!   centres, so a shift keeps the vowel's shape in both modes. The make-up is the same `M = 1.5·√Q` in both, so the
//!   peaks are as high in either mode and only their widths differ.
//! - **The noise** is drawn every sample whatever the levels, so the stream depends only on the seed and the samples
//!   since the note began (moving `breath` or `consonant` never shifts it, as `noise`'s rule asks). The consonant's
//!   band is a TPT state-variable band-pass ([`crate::svf`]) of unity peak with the damping of an analogue band
//!   `consonant_width` octaves wide (`k = 2^(w/2) − 2^(−w/2)`) and only its centre pre-warped, so it comes out
//!   narrower near Nyquist, by an amount that depends on the sample rate (RV5 V1: 3.24 octaves for the default 4 at
//!   44.1 kHz; kept as built, the widths pinned by a test and tabled in docs/dsp/vocal.md); it runs only while
//!   `consonant` is above 0, and starts cold each time it rises from 0.
//! - **Zipper-free, as `formant`:** every coefficient and weight ramps linearly across the segment from the previous
//!   segment's end, and `mix`, `breath` and `consonant` ramp the same way (Klatt interpolates AF and AH over each 5 ms
//!   update for the same reason).
//!
//! Determinism: transcendentals (`exp2`, `tan`, `sin`) only in [`Tuning::new`], through `util::math`; the per-sample code is
//! `+ − ×`, no `mul_add`. States are flushed once per block.

use crate::formant::{self, MAX_SHIFT, SECTION_GAINS, SECTIONS};
use crate::noise::White;
use crate::svf::{self, Coeffs};
use crate::util::flush::flush;
use crate::util::math;

/// The speech mode's bandwidths of the three formants at resonance 50 % (Q 10), in Hz: the medians of the formant
/// bandwidths in Klatt 1980's Tables II (vowels) and III (sonorants).
pub const SPEECH_BANDWIDTH_HZ: [f32; SECTIONS] = [70.0, 100.0, 140.0];
/// The Q of resonance 50 %, where the speech mode's bandwidths are [`SPEECH_BANDWIDTH_HZ`].
pub const SPEECH_REF_Q: f32 = 10.0;
/// A level at or below this turns its formant off (its weight is exactly 0).
pub const LEVEL_OFF_DB: f32 = -60.0;
/// The narrowest a speech-mode section may be (`k = 1/Q`): a guard, never reached inside the catalogue's ranges.
pub const K_MIN: f32 = 1.0 / 400.0;
/// The widest a speech-mode section may be: a guard, never reached inside the catalogue's ranges (3.5 at most).
pub const K_MAX: f32 = 8.0;
/// The consonant band's width is clamped to this many octaves (the catalogue's range is 0.5–6).
pub const CONSONANT_WIDTH_RANGE: (f32, f32) = (0.1, 8.0);
/// The cascade's fixed fourth and fifth formants before `shift`, Hz (Klatt 1980, Table I's typical F4, F5).
pub const UPPER_HZ: [f32; UPPER] = [3_300.0, 3_750.0];
/// Their bandwidths in speech mode at resonance 50 %, Hz (Table I's typical B4, B5).
pub const UPPER_SPEECH_BANDWIDTH_HZ: [f32; UPPER] = [250.0, 200.0];
/// The cascade's fixed formants.
pub const UPPER: usize = 2;
/// The cascade's sections: the bank's three and the two fixed ones.
pub const CASCADE: usize = SECTIONS + UPPER;
/// The cascade's output gain at resonance 50 % (−6 dB): a saw through it is about as loud as through the bank (lane
/// VOX measured +4 to +12 dB above the dry saw at unity, the bank −5 to +7, over four vowels at C3). It scales with
/// `√(10/Q)` ([`cascade_gain`]).
pub const CASCADE_GAIN: f32 = 0.5;
/// In the cascade each centre is at least this ratio above the one below (2 semitones).
pub const CASCADE_SPACING: f32 = 1.122_462;
/// The most the cascade amplifies anywhere (+24 dB), estimated at its five centres: above it the output gain is
/// lowered to fit, so clustered narrow formants cannot multiply their peaks without bound. Natural vowels stay well
/// under it (+5 to +20 dB at resonance 50 %).
pub const CASCADE_CEILING: f32 = 16.0;

/// The cascade's output gain at Q `q`: [`CASCADE_GAIN`] at Q 10, times `√(10/q)`.
#[must_use]
pub fn cascade_gain(q: f32) -> f32 {
    CASCADE_GAIN * (SPEECH_REF_Q / q).sqrt()
}

/// How the formant sections are joined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Structure {
    /// Three band-passes in parallel with their own weights: `formant`'s bank.
    Parallel,
    /// Five all-pole resonators in series (Klatt's cascade): the levels do nothing.
    Cascade,
}

/// How wide the three formant sections are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bandwidth {
    /// One Q for all from `resonance`, as `formant`.
    Relative,
    /// Constant in Hz: [`SPEECH_BANDWIDTH_HZ`] at resonance 50 %.
    Speech,
}

/// What shapes the vowel: the inputs of the bank's tuning.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    /// First formant, Hz (before `shift`).
    pub f1: f32,
    /// Second formant, Hz.
    pub f2: f32,
    /// Third formant, Hz (`formant` fixes it at [`formant::F3_HZ`]).
    pub f3: f32,
    /// Semitones, all three formants (clamped to ±[`MAX_SHIFT`]; NaN is 0).
    pub shift: f32,
    /// Percent, 0–100.
    pub resonance: f32,
    /// How the sections are joined.
    pub structure: Structure,
    /// How the sections' widths are set.
    pub bandwidth: Bandwidth,
    /// Each formant's level in dB (0 is `formant`'s balance; at or below [`LEVEL_OFF_DB`] the formant is off; NaN is
    /// 0 dB).
    pub levels_db: [f32; SECTIONS],
}

/// A formant's linear gain: `10^(dB/20)`, exactly 1 at 0 dB and exactly 0 at or below [`LEVEL_OFF_DB`].
#[must_use]
pub fn level_gain(db: f32) -> f32 {
    if db.is_nan() || db == 0.0 {
        1.0
    } else if db <= LEVEL_OFF_DB {
        0.0
    } else {
        math::db_to_gain(db)
    }
}

/// The damping `k = 1/Q` of a band `width` octaves wide between its −3 dB points (the analogue 2-pole band-pass:
/// `k = 2^(w/2) − 2^(−w/2)`): 4 octaves is `k` 3.75 (Q 0.27), 1 octave 0.71 (Q 1.41). Clamped to
/// [`CONSONANT_WIDTH_RANGE`]; NaN is the lower end.
#[must_use]
pub fn width_k(width_octaves: f32) -> f32 {
    let (lo, hi) = CONSONANT_WIDTH_RANGE;
    let w = if width_octaves >= lo {
        width_octaves.min(hi)
    } else {
        lo
    };
    let h = math::exp2f(0.5 * w);
    h - 1.0 / h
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

/// The damping that makes a section centred at `centre` Hz `bw` Hz wide at −3 dB after the bilinear transform, to
/// first order in the bandwidth: the analogue width `k·Ω₀` maps to `bw` through the slope of `Ω = tan(π f / fs)` at the
/// centre, so `k = 2π·bw / (fs · sin(2π·centre / fs))` (`bw/centre` well below Nyquist; without it a 3 kHz section
/// came out 2.5 % narrow). Clamped to [`K_MIN`]`..=`[`K_MAX`].
fn speech_k(bw: f32, centre: f32, sample_rate: f32) -> f32 {
    let two_pi = 2.0 * core::f32::consts::PI;
    let s = math::sinf(two_pi * centre / sample_rate);
    (two_pi * bw / (sample_rate * s)).clamp(K_MIN, K_MAX)
}

/// The tuning of one moment: the bank (a [`formant::Tuning`]), the cascade's sections and the consonant's band.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuning {
    /// The three formant sections and their weights (the parallel structure).
    pub bank: formant::Tuning,
    /// The cascade's five sections, `f1` to F5 (all zero in the parallel structure, which never runs them).
    pub sections: [Coeffs; CASCADE],
    /// The cascade's output gain (0 in the parallel structure).
    pub gain: f32,
    /// Whether the sections run in series.
    pub cascade: bool,
    /// The consonant's band-pass (its band output, `k·v1`, has unity gain at the centre).
    pub consonant: Coeffs,
}

/// The cascade's placeholder in the parallel structure.
const NO_SECTION: Coeffs = Coeffs {
    a1: 0.0,
    a2: 0.0,
    a3: 0.0,
    k: 0.0,
};

impl Tuning {
    /// The tuning for `shape` and a consonant band at `consonant_hz`, `consonant_width` octaves wide.
    #[must_use]
    pub fn new(shape: &Shape, consonant_hz: f32, consonant_width: f32, sample_rate: f32) -> Self {
        let cascade = shape.structure == Structure::Cascade;
        let (sections, gain) = if cascade {
            let sections = cascade_sections(shape, sample_rate);
            let base = cascade_gain(formant::q_from_resonance(shape.resonance));
            let peak = base * cascade_peak_estimate(&sections);
            let gain = if peak > CASCADE_CEILING {
                base * (CASCADE_CEILING / peak)
            } else {
                base
            };
            (sections, gain)
        } else {
            ([NO_SECTION; CASCADE], 0.0)
        };
        Self {
            bank: bank(shape, sample_rate),
            sections,
            gain,
            cascade,
            consonant: Coeffs::new(consonant_hz, width_k(consonant_width), sample_rate),
        }
    }
}

/// The shift as a frequency ratio, exactly as `formant` computes it.
fn shift_ratio(shift: f32) -> f32 {
    if shift == 0.0 || shift.is_nan() {
        1.0
    } else {
        math::exp2f(shift.clamp(-MAX_SHIFT, MAX_SHIFT) / 12.0)
    }
}

/// The cascade's centres for `shape` before the sample-rate clamp: `f1`, `f2`, `f3` and Table I's F4, F5, all times
/// the shift, each pushed to at least [`CASCADE_SPACING`] above the one below.
#[must_use]
pub fn cascade_centres(shape: &Shape) -> [f32; CASCADE] {
    let ratio = shift_ratio(shape.shift);
    let mut c = [
        shape.f1 * ratio,
        shape.f2 * ratio,
        shape.f3 * ratio,
        UPPER_HZ[0] * ratio,
        UPPER_HZ[1] * ratio,
    ];
    if c[0].is_nan() {
        c[0] = svf::MIN_CUTOFF_HZ;
    }
    for i in 1..CASCADE {
        let floor = c[i - 1] * CASCADE_SPACING;
        // A NaN centre is lifted to the floor too.
        if c[i].is_nan() || c[i] < floor {
            c[i] = floor;
        }
    }
    c
}

/// The cascade's gain (without its output gain) at the largest of its five centres: each section's exact digital
/// low-pass magnitude at another's centre needs only their warped frequencies' ratio `g_j/g_i` (`g = a2/a1`), so this
/// is `+ − × ÷ sqrt` alone.
#[must_use]
pub fn cascade_peak_estimate(sections: &[Coeffs; CASCADE]) -> f32 {
    let g: [f32; CASCADE] = core::array::from_fn(|i| sections[i].a2 / sections[i].a1);
    let mut peak = 0.0f32;
    for j in 0..CASCADE {
        let mut h = 1.0f32;
        for (i, c) in sections.iter().enumerate() {
            let om = g[j] / g[i];
            let d = (1.0 - om * om) * (1.0 - om * om) + c.k * c.k * om * om;
            h /= d.sqrt();
        }
        if h > peak {
            peak = h;
        }
    }
    peak
}

/// The cascade's five sections for `shape`: [`cascade_centres`], as wide as `bandwidth` says (F4 and F5 250 and 200 Hz
/// in speech mode).
#[must_use]
pub fn cascade_sections(shape: &Shape, sample_rate: f32) -> [Coeffs; CASCADE] {
    let ratio = shift_ratio(shape.shift);
    let q = formant::q_from_resonance(shape.resonance);
    let centres = cascade_centres(shape);
    let widths = [
        SPEECH_BANDWIDTH_HZ[0],
        SPEECH_BANDWIDTH_HZ[1],
        SPEECH_BANDWIDTH_HZ[2],
        UPPER_SPEECH_BANDWIDTH_HZ[0],
        UPPER_SPEECH_BANDWIDTH_HZ[1],
    ];
    core::array::from_fn(|i| {
        let k = match shape.bandwidth {
            Bandwidth::Relative => 1.0 / q,
            Bandwidth::Speech => speech_k(
                widths[i] * ratio * (SPEECH_REF_Q / q),
                clamped_centre(centres[i], sample_rate),
                sample_rate,
            ),
        };
        Coeffs::new(centres[i], k, sample_rate)
    })
}

/// The bank's tuning for `shape`. In relative mode with `f3` at [`formant::F3_HZ`] and every level at 0 dB it is
/// `formant::Tuning::new(f1, f2, shift, resonance)`, bit for bit (the same operations in the same order, times an
/// exact 1).
#[must_use]
pub fn bank(shape: &Shape, sample_rate: f32) -> formant::Tuning {
    let ratio = shift_ratio(shape.shift);
    let q = formant::q_from_resonance(shape.resonance);
    let k = 1.0 / q;
    let makeup = formant::makeup(q);
    let centres = [shape.f1 * ratio, shape.f2 * ratio, shape.f3 * ratio];
    let ks: [f32; SECTIONS] = match shape.bandwidth {
        Bandwidth::Relative => [k; SECTIONS],
        Bandwidth::Speech => core::array::from_fn(|i| {
            let bw = SPEECH_BANDWIDTH_HZ[i] * ratio * (SPEECH_REF_Q / q);
            speech_k(bw, clamped_centre(centres[i], sample_rate), sample_rate)
        }),
    };
    formant::Tuning {
        coeffs: core::array::from_fn(|i| Coeffs::new(centres[i], ks[i], sample_rate)),
        out: core::array::from_fn(|i| {
            SECTION_GAINS[i] * (makeup * ks[i]) * level_gain(shape.levels_db[i])
        }),
    }
}

/// The magnitude of the consonant band's exact digital response at `freq_hz` (unity at its centre), as
/// [`formant::response`] computes a section's.
#[must_use]
pub fn consonant_response(c: &Coeffs, freq_hz: f64, sample_rate: f64) -> f64 {
    let t = math::tan(core::f64::consts::PI * freq_hz / sample_rate);
    let g = f64::from(c.a2) / f64::from(c.a1);
    let k = f64::from(c.k);
    let om = t / g;
    let d = (1.0 - om * om) * (1.0 - om * om) + k * k * om * om;
    (k * k * om * om / d).sqrt()
}

/// The magnitude of the cascade's exact digital response at `freq_hz`, the output gain included: the product of
/// its sections' low-pass responses (each the bilinear transform of `1/(s² + k·s + 1)` with a pre-warped centre).
#[must_use]
pub fn cascade_response(t: &Tuning, freq_hz: f64, sample_rate: f64) -> f64 {
    let tw = math::tan(core::f64::consts::PI * freq_hz / sample_rate);
    t.sections.iter().fold(f64::from(t.gain), |acc, c| {
        let g = f64::from(c.a2) / f64::from(c.a1);
        let k = f64::from(c.k);
        let om = tw / g;
        let d = (1.0 - om * om) * (1.0 - om * om) + k * k * om * om;
        acc / d.sqrt()
    })
}

/// One voice's state: the bank's integrators (the cascade's first three sections), the cascade's F4 and F5, the
/// consonant band's and the noise stream.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    bank: formant::State,
    upper: [[f32; 2]; UPPER],
    cons: [f32; 2],
    white: White,
}

impl State {
    /// A silent filter whose noise stream starts from `seed` (`noise`'s [`White::from_seed`]).
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self {
            bank: formant::State::ZERO,
            upper: [[0.0; 2]; UPPER],
            cons: [0.0; 2],
            white: White::from_seed(seed),
        }
    }

    /// The bank's state (test support: it is `formant`'s).
    #[must_use]
    pub fn bank(&self) -> &formant::State {
        &self.bank
    }

    /// Whether any filter state is subnormal (test support).
    #[must_use]
    pub fn has_subnormal(&self) -> bool {
        self.bank.has_subnormal()
            || self.cons.iter().any(|v| v.is_subnormal())
            || self.upper.iter().flatten().any(|v| v.is_subnormal())
    }

    /// The largest integrator magnitude (test support).
    #[must_use]
    pub fn peak(&self) -> f32 {
        self.cons
            .iter()
            .chain(self.upper.iter().flatten())
            .fold(self.bank.peak(), |m, v| m.max(v.abs()))
    }

    /// Whether every filter state is exactly zero (test support).
    #[must_use]
    pub fn is_silent(&self) -> bool {
        self.bank == formant::State::ZERO
            && self.cons == [0.0; 2]
            && self.upper == [[0.0; 2]; UPPER]
    }
}

/// What one segment needs: the tuning at its start and end, and the mix, breath and consonant (fractions, 0–1) at
/// both.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    /// The tuning at the start of the block.
    pub from: Tuning,
    /// The tuning at the end of the block.
    pub to: Tuning,
    /// The mix at the start and the end (clamped to 0–1; NaN is 0).
    pub mix: [f32; 2],
    /// The breath at the start and the end (clamped to 0–1; NaN is 0).
    pub breath: [f32; 2],
    /// The consonant at the start and the end (clamped to 0–1; NaN is 0).
    pub consonant: [f32; 2],
}

#[inline(always)]
fn unit(m: f32) -> f32 {
    if m.is_nan() { 0.0 } else { m.clamp(0.0, 1.0) }
}

const OFF: u8 = 0;
const FULL: u8 = 1;
const BLEND: u8 = 2;

/// Run the filter over `io` in place. In the parallel structure without breath and consonant at both ends this is
/// [`formant::process_block`] on the bank, bit for bit; the noise stream advances either way. At mix 0 at both ends
/// `io` is not written (the input passes bit for bit) while every state keeps running. A change of structure jumps
/// to the new one's coefficients (no ramp between the two) and restarts the sections from silence.
pub fn process_block<const N: usize>(state: &mut State, seg: &Segment, io: &mut [f32; N]) {
    let breath = [unit(seg.breath[0]), unit(seg.breath[1])];
    let cons = [unit(seg.consonant[0]), unit(seg.consonant[1])];
    let mut noise = [0.0f32; N];
    for n in &mut noise {
        *n = state.white.next_f32();
    }
    let from = if seg.from.cascade == seg.to.cascade {
        &seg.from
    } else {
        // The two structures' states mean different things (each bank section is driven by the input, each cascade
        // section by the one before), so a change restarts the sections from silence.
        state.bank = formant::State::ZERO;
        state.upper = [[0.0; 2]; UPPER];
        &seg.to
    };
    let bank_seg = formant::Segment {
        from: from.bank,
        to: seg.to.bank,
        mix: seg.mix,
    };
    if !seg.to.cascade {
        state.upper = [[0.0; 2]; UPPER];
        if breath == [0.0, 0.0] && cons == [0.0, 0.0] {
            state.cons = [0.0; 2];
            formant::process_block(&mut state.bank, &bank_seg, io);
            return;
        }
    }
    let mut band = [0.0f32; N];
    if cons == [0.0, 0.0] {
        // Silent: the band starts cold whenever the consonant rises from 0 again, so its sound never depends on
        // how long ago the last one was.
        state.cons = [0.0; 2];
    } else {
        consonant_band(
            &mut state.cons,
            &from.consonant,
            &seg.to.consonant,
            &noise,
            &mut band,
        );
    }
    let mix = [unit(seg.mix[0]), unit(seg.mix[1])];
    let wet = if mix == [0.0, 0.0] {
        OFF
    } else if mix == [1.0, 1.0] {
        FULL
    } else {
        BLEND
    };
    let levels = Levels { mix, breath, cons };
    if seg.to.cascade {
        let ramp = from.sections != seg.to.sections || from.gain != seg.to.gain;
        let (a, b) = ((&from.sections, from.gain), (&seg.to.sections, seg.to.gain));
        match (ramp, wet) {
            (true, OFF) => run_cascade::<true, OFF, N>(state, a, b, &levels, &noise, &band, io),
            (true, FULL) => run_cascade::<true, FULL, N>(state, a, b, &levels, &noise, &band, io),
            (true, _) => run_cascade::<true, BLEND, N>(state, a, b, &levels, &noise, &band, io),
            (false, OFF) => run_cascade::<false, OFF, N>(state, a, b, &levels, &noise, &band, io),
            (false, FULL) => run_cascade::<false, FULL, N>(state, a, b, &levels, &noise, &band, io),
            (false, _) => run_cascade::<false, BLEND, N>(state, a, b, &levels, &noise, &band, io),
        }
        state.bank.flush();
        for v in state.upper.iter_mut().flatten().chain(&mut state.cons) {
            *v = flush(*v);
        }
        return;
    }
    let ramp = bank_seg.from != bank_seg.to;
    match (ramp, wet) {
        (true, OFF) => run_noisy::<true, OFF, N>(state, &bank_seg, &levels, &noise, &band, io),
        (true, FULL) => run_noisy::<true, FULL, N>(state, &bank_seg, &levels, &noise, &band, io),
        (true, _) => run_noisy::<true, BLEND, N>(state, &bank_seg, &levels, &noise, &band, io),
        (false, OFF) => run_noisy::<false, OFF, N>(state, &bank_seg, &levels, &noise, &band, io),
        (false, FULL) => run_noisy::<false, FULL, N>(state, &bank_seg, &levels, &noise, &band, io),
        (false, _) => run_noisy::<false, BLEND, N>(state, &bank_seg, &levels, &noise, &band, io),
    }
    state.bank.flush();
    for v in &mut state.cons {
        *v = flush(*v);
    }
}

/// The three ramped amounts of a noisy block, sanitised.
struct Levels {
    mix: [f32; 2],
    breath: [f32; 2],
    cons: [f32; 2],
}

/// The consonant's band: `noise` through the band-pass, its coefficients and band weight `k` ramped from `from` to
/// `to`, into `out` (`k·v1`, unity at the centre).
#[inline(always)]
fn consonant_band<const N: usize>(
    st: &mut [f32; 2],
    from: &Coeffs,
    to: &Coeffs,
    noise: &[f32; N],
    out: &mut [f32; N],
) {
    let n = N as f32;
    let (mut a1, mut a2, mut a3, mut k) = (from.a1, from.a2, from.a3, from.k);
    let (d1, d2, d3, dk) = (
        (to.a1 - a1) / n,
        (to.a2 - a2) / n,
        (to.a3 - a3) / n,
        (to.k - k) / n,
    );
    let [mut ic1, mut ic2] = *st;
    for (x, o) in noise.iter().zip(out.iter_mut()) {
        a1 += d1;
        a2 += d2;
        a3 += d3;
        k += dk;
        let v3 = *x - ic2;
        let v1 = a1 * ic1 + a2 * v3;
        let v2 = ic2 + a2 * ic1 + a3 * v3;
        ic1 = 2.0 * v1 - ic1;
        ic2 = 2.0 * v2 - ic2;
        *o = k * v1;
    }
    *st = [ic1, ic2];
}

/// The bank on `x + breath·noise`, plus `consonant·band`, blended with the dry `x`: `formant`'s loop with a separate
/// dry input and two more ramps.
#[inline(always)]
fn run_noisy<const RAMP: bool, const WET: u8, const N: usize>(
    state: &mut State,
    seg: &formant::Segment,
    lv: &Levels,
    noise: &[f32; N],
    band: &[f32; N],
    io: &mut [f32; N],
) {
    let n = N as f32;
    let at = if RAMP { &seg.from } else { &seg.to };
    let mut a1: [f32; SECTIONS] = core::array::from_fn(|i| at.coeffs[i].a1);
    let mut a2: [f32; SECTIONS] = core::array::from_fn(|i| at.coeffs[i].a2);
    let mut a3: [f32; SECTIONS] = core::array::from_fn(|i| at.coeffs[i].a3);
    let mut o = at.out;
    let (d1, d2, d3, dout) = if RAMP {
        (
            core::array::from_fn(|i| (seg.to.coeffs[i].a1 - a1[i]) / n),
            core::array::from_fn(|i| (seg.to.coeffs[i].a2 - a2[i]) / n),
            core::array::from_fn(|i| (seg.to.coeffs[i].a3 - a3[i]) / n),
            core::array::from_fn(|i| (seg.to.out[i] - o[i]) / n),
        )
    } else {
        (
            [0.0; SECTIONS],
            [0.0; SECTIONS],
            [0.0; SECTIONS],
            [0.0; SECTIONS],
        )
    };
    let (mut m, mut b, mut c) = (lv.mix[0], lv.breath[0], lv.cons[0]);
    let (dm, db, dc) = (
        (lv.mix[1] - m) / n,
        (lv.breath[1] - b) / n,
        (lv.cons[1] - c) / n,
    );
    let (ic1, ic2) = state.bank.integrators_mut();
    let (mut s1, mut s2) = (*ic1, *ic2);
    for ((x, &nz), &bd) in io.iter_mut().zip(noise).zip(band) {
        let v0 = *x;
        if RAMP {
            for i in 0..SECTIONS {
                a1[i] += d1[i];
                a2[i] += d2[i];
                a3[i] += d3[i];
                o[i] += dout[i];
            }
        }
        b += db;
        c += dc;
        let input = v0 + b * nz;
        let mut acc = 0.0f32;
        for i in 0..SECTIONS {
            let v3 = input - s2[i];
            let v1 = a1[i] * s1[i] + a2[i] * v3;
            let v2 = s2[i] + a2[i] * s1[i] + a3[i] * v3;
            s1[i] = 2.0 * v1 - s1[i];
            s2[i] = 2.0 * v2 - s2[i];
            acc += o[i] * v1;
        }
        let wet = acc + c * bd;
        match WET {
            OFF => {}
            FULL => *x = wet,
            _ => {
                m += dm;
                *x = (1.0 - m) * v0 + m * wet;
            }
        }
    }
    *ic1 = s1;
    *ic2 = s2;
}

/// The cascade on `x + breath·noise`, plus `consonant·band`, blended with the dry `x`: five sections in series read
/// at their low-pass outputs, ramped from `from` to `to`.
#[inline(always)]
fn run_cascade<const RAMP: bool, const WET: u8, const N: usize>(
    state: &mut State,
    (from, gain_from): (&[Coeffs; CASCADE], f32),
    (to, gain_to): (&[Coeffs; CASCADE], f32),
    lv: &Levels,
    noise: &[f32; N],
    band: &[f32; N],
    io: &mut [f32; N],
) {
    let n = N as f32;
    let at = if RAMP { from } else { to };
    let mut a1: [f32; CASCADE] = core::array::from_fn(|i| at[i].a1);
    let mut a2: [f32; CASCADE] = core::array::from_fn(|i| at[i].a2);
    let mut a3: [f32; CASCADE] = core::array::from_fn(|i| at[i].a3);
    // A moving cascade ramps each section's warped frequency `g` and damping `k`, not its three coefficients: a
    // straight line between two coefficient sets can pass through a damping far below both ends' (a near-marginal
    // ring), which a band output weighted by `k` hides and a low-pass output read in series multiplies. On this path
    // `k` never drops below the smaller end's.
    let g_at = |c: &Coeffs| c.a2 / c.a1;
    let mut g: [f32; CASCADE] = core::array::from_fn(|i| g_at(&at[i]));
    let mut k: [f32; CASCADE] = core::array::from_fn(|i| at[i].k);
    let (dgs, dks): ([f32; CASCADE], [f32; CASCADE]) = if RAMP {
        (
            core::array::from_fn(|i| (g_at(&to[i]) - g[i]) / n),
            core::array::from_fn(|i| (to[i].k - k[i]) / n),
        )
    } else {
        ([0.0; CASCADE], [0.0; CASCADE])
    };
    let mut gain = if RAMP { gain_from } else { gain_to };
    let dg = if RAMP { (gain_to - gain) / n } else { 0.0 };
    let (mut m, mut b, mut c) = (lv.mix[0], lv.breath[0], lv.cons[0]);
    let (dm, db, dc) = (
        (lv.mix[1] - m) / n,
        (lv.breath[1] - b) / n,
        (lv.cons[1] - c) / n,
    );
    let up = state.upper;
    let (ic1, ic2) = state.bank.integrators_mut();
    let mut s1 = [ic1[0], ic1[1], ic1[2], up[0][0], up[1][0]];
    let mut s2 = [ic2[0], ic2[1], ic2[2], up[0][1], up[1][1]];
    for ((x, &nz), &bd) in io.iter_mut().zip(noise).zip(band) {
        let v0 = *x;
        if RAMP {
            for i in 0..CASCADE {
                g[i] += dgs[i];
                k[i] += dks[i];
                // `svf::Coeffs::new`'s three lines.
                a1[i] = 1.0 / (1.0 + g[i] * (g[i] + k[i]));
                a2[i] = g[i] * a1[i];
                a3[i] = g[i] * a2[i];
            }
            gain += dg;
        }
        b += db;
        c += dc;
        // The gain at the input, not the output: the same response, and since the centres ascend no partial cascade
        // peaks above the whole, so the states stay as bounded as the output when a tuning jumps.
        let mut v = gain * (v0 + b * nz);
        for i in 0..CASCADE {
            let v3 = v - s2[i];
            let v1 = a1[i] * s1[i] + a2[i] * v3;
            let v2 = s2[i] + a2[i] * s1[i] + a3[i] * v3;
            s1[i] = 2.0 * v1 - s1[i];
            s2[i] = 2.0 * v2 - s2[i];
            v = v2;
        }
        let wet = v + c * bd;
        match WET {
            OFF => {}
            FULL => *x = wet,
            _ => {
                m += dm;
                *x = (1.0 - m) * v0 + m * wet;
            }
        }
    }
    ic1.copy_from_slice(&s1[..SECTIONS]);
    ic2.copy_from_slice(&s2[..SECTIONS]);
    state.upper = [[s1[3], s2[3]], [s1[4], s2[4]]];
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alias::fft;
    use crate::formant::F3_HZ;
    use crate::util::rng::Rng;

    const SR: f32 = 48_000.0;

    fn shape(f1: f32, f2: f32, shift: f32, resonance: f32) -> Shape {
        Shape {
            f1,
            f2,
            f3: F3_HZ,
            shift,
            resonance,
            structure: Structure::Parallel,
            bandwidth: Bandwidth::Relative,
            levels_db: [0.0; 3],
        }
    }

    fn bits(t: &formant::Tuning) -> Vec<u32> {
        t.coeffs
            .iter()
            .flat_map(|c| [c.a1, c.a2, c.a3, c.k])
            .chain(t.out)
            .map(f32::to_bits)
            .collect()
    }

    fn tuning(s: &Shape) -> Tuning {
        Tuning::new(s, 6_000.0, 4.0, SR)
    }

    fn static_seg(t: Tuning, mix: f32, breath: f32, consonant: f32) -> Segment {
        Segment {
            from: t,
            to: t,
            mix: [mix; 2],
            breath: [breath; 2],
            consonant: [consonant; 2],
        }
    }

    #[test]
    fn at_formants_settings_the_bank_is_formants_tuning_bit_for_bit() {
        let mut rng = Rng::new(7);
        let mut cases = vec![
            (850.0, 1_610.0, 0.0, 50.0),
            (240.0, 2_400.0, f32::NAN, 70.0),
        ];
        for _ in 0..2_000 {
            cases.push((
                rng.range_f32(100.0, 1_000.0),
                rng.range_f32(400.0, 4_000.0),
                rng.range_f32(-60.0, 60.0),
                rng.range_f32(-10.0, 110.0),
            ));
        }
        for (f1, f2, shift, res) in cases {
            let want = formant::Tuning::new(f1, f2, shift, res, SR);
            let got = bank(&shape(f1, f2, shift, res), SR);
            assert_eq!(bits(&want), bits(&got), "{f1} {f2} {shift} {res}");
        }
    }

    /// A random bank segment of either class and mix, the same for both kinds.
    fn random_pair(rng: &mut Rng) -> (formant::Segment, Segment) {
        let s = |rng: &mut Rng| {
            shape(
                rng.range_f32(150.0, 950.0),
                rng.range_f32(500.0, 3_500.0),
                rng.range_f32(-12.0, 12.0),
                rng.range_f32(0.0, 100.0),
            )
        };
        let a = s(rng);
        let b = if rng.unit_f32() < 0.5 { a } else { s(rng) };
        let mix = match rng.next_u32() % 3 {
            0 => [0.0, 0.0],
            1 => [1.0, 1.0],
            _ => [rng.unit_f32(), rng.unit_f32()],
        };
        let (ta, tb) = (tuning(&a), tuning(&b));
        (
            formant::Segment {
                from: ta.bank,
                to: tb.bank,
                mix,
            },
            Segment {
                from: ta,
                to: tb,
                mix,
                breath: [0.0; 2],
                consonant: [0.0; 2],
            },
        )
    }

    #[test]
    fn without_breath_or_consonant_a_block_is_formants_bit_for_bit() {
        let mut rng = Rng::new(11);
        let mut f = formant::State::ZERO;
        let mut v = State::new(99);
        for block in 0..400 {
            let (fs, vs) = random_pair(&mut rng);
            let mut want: [f32; 32] =
                core::array::from_fn(|i| 0.8 * math::sinf(0.03 * (block * 32 + i) as f32));
            let mut got = want;
            formant::process_block(&mut f, &fs, &mut want);
            process_block(&mut v, &vs, &mut got);
            assert_eq!(
                want.map(f32::to_bits),
                got.map(f32::to_bits),
                "block {block}"
            );
            assert_eq!(&f, v.bank());
        }
    }

    #[test]
    fn breath_alone_is_the_noise_through_formants_bank() {
        // With no input and breath 1 at both ends, the bank's input is the noise itself (0 + 1·n = n exactly), so
        // the output is `formant::process_block` on the stream.
        let t = tuning(&shape(360.0, 640.0, 0.0, 80.0));
        let mut v = State::new(5);
        let mut f = formant::State::ZERO;
        let mut white = White::from_seed(5);
        for _ in 0..50 {
            let mut got = [0.0f32; 32];
            process_block(&mut v, &static_seg(t, 1.0, 1.0, 0.0), &mut got);
            let mut want: [f32; 32] = core::array::from_fn(|_| white.next_f32());
            formant::process_block(
                &mut f,
                &formant::Segment {
                    from: t.bank,
                    to: t.bank,
                    mix: [1.0; 2],
                },
                &mut want,
            );
            assert_eq!(want.map(f32::to_bits), got.map(f32::to_bits));
        }
    }

    #[test]
    fn the_noise_stream_never_depends_on_the_levels() {
        // Two voices with the same seed, one silent and one with breath and consonant moving: after any number of
        // blocks their streams are at the same place, so the next block of noise is the same.
        let t = tuning(&shape(850.0, 1_610.0, 0.0, 50.0));
        let mut a = State::new(42);
        let mut b = State::new(42);
        let mut rng = Rng::new(3);
        for _ in 0..37 {
            let mut x = [0.0f32; 32];
            let mut y = [0.0f32; 32];
            process_block(&mut a, &static_seg(t, 1.0, 0.0, 0.0), &mut x);
            let lv = [rng.unit_f32(), rng.unit_f32()];
            let seg = Segment {
                breath: lv,
                consonant: [lv[1], lv[0]],
                ..static_seg(t, rng.unit_f32(), 0.0, 0.0)
            };
            process_block(&mut b, &seg, &mut y);
        }
        assert_eq!(a.white, b.white);
        assert_ne!(State::new(42).white, State::new(43).white);
    }

    #[test]
    fn mix_zero_leaves_the_input_untouched_with_noise_on() {
        let t = tuning(&shape(850.0, 1_610.0, 0.0, 50.0));
        let mut v = State::new(1);
        let input: [f32; 32] = core::array::from_fn(|i| math::sinf(0.1 * i as f32));
        let mut io = input;
        process_block(&mut v, &static_seg(t, 0.0, 0.7, 0.4), &mut io);
        assert_eq!(io.map(f32::to_bits), input.map(f32::to_bits));
        assert!(!v.is_silent(), "the filters kept running");
    }

    #[test]
    fn the_consonant_bypasses_the_formants() {
        // With no input and no breath, the output is the consonant's band alone: the same bits whatever the vowel.
        let render = |s: &Shape| {
            let t = tuning(s);
            let mut v = State::new(9);
            let mut out = Vec::new();
            for _ in 0..40 {
                let mut io = [0.0f32; 32];
                process_block(&mut v, &static_seg(t, 1.0, 0.0, 0.5), &mut io);
                out.extend(io.map(f32::to_bits));
            }
            out
        };
        let a = render(&shape(240.0, 2_400.0, 0.0, 70.0));
        let mut s = shape(850.0, 1_610.0, 7.0, 10.0);
        s.f3 = 1_500.0;
        s.bandwidth = Bandwidth::Speech;
        s.levels_db = [6.0, -12.0, -60.0];
        assert_eq!(a, render(&s));
        s.structure = Structure::Cascade;
        assert_eq!(a, render(&s), "and in the cascade");
    }

    /// An impulse through a static cascade: its spectrum is `cascade_response` within 0.1 dB from 50 Hz to 10 kHz
    /// (down to -90 dB), for both bandwidth modes, a shift, and a third formant above the fixed fourth.
    #[test]
    fn the_cascade_is_its_closed_form() {
        let n = 1 << 15;
        let mut worst = 0.0f64;
        for (f1, f2, f3, shift, res, bw) in [
            (
                850.0f32,
                1_610.0f32,
                2_700.0f32,
                0.0f32,
                50.0f32,
                Bandwidth::Relative,
            ),
            (260.0, 2_070.0, 3_020.0, 0.0, 50.0, Bandwidth::Speech),
            (350.0, 900.0, 2_200.0, -5.0, 80.0, Bandwidth::Speech),
            (500.0, 1_500.0, 3_900.0, 3.0, 20.0, Bandwidth::Relative),
        ] {
            let mut s = shape(f1, f2, shift, res);
            s.f3 = f3;
            s.bandwidth = bw;
            s.structure = Structure::Cascade;
            let t = tuning(&s);
            let mut st = State::new(1);
            let mut re = Vec::with_capacity(n);
            let mut first = true;
            while re.len() < n {
                let mut io = [0.0f32; 32];
                if first {
                    io[0] = 1.0;
                    first = false;
                }
                process_block(&mut st, &static_seg(t, 1.0, 0.0, 0.0), &mut io);
                re.extend(io.iter().map(|&x| f64::from(x)));
            }
            let mut im = vec![0.0f64; n];
            fft(&mut re, &mut im);
            for j in 1..n / 2 {
                let f = j as f64 * f64::from(SR) / n as f64;
                let want = 20.0 * math::log10(cascade_response(&t, f, f64::from(SR)));
                // Down to -90 dB the f32 impulse response is exact within 0.1 dB; below it, its rounding floor (about
                // -140 dB) shows.
                if !(50.0..=10_000.0).contains(&f) || want < -90.0 {
                    continue;
                }
                let got = 10.0 * math::log10(re[j] * re[j] + im[j] * im[j]);
                worst = worst.max((got - want).abs());
            }
        }
        eprintln!("cascade against its closed form: worst {worst:.4} dB");
        assert!(worst < 0.1, "{worst}");
    }

    /// The cascade passes the fundamental: its gain at 20 Hz is the output gain (unity at DC times ½) within 0.1 dB,
    /// where the parallel bank's is 37 dB lower; and the levels, which are the bank's weights, change nothing.
    #[test]
    fn the_cascade_keeps_the_low_harmonics_and_ignores_the_levels() {
        let mut s = shape(850.0, 1_610.0, 0.0, 50.0);
        s.structure = Structure::Cascade;
        let t = tuning(&s);
        let dc = 20.0 * math::log10(cascade_response(&t, 20.0, f64::from(SR)));
        assert!(
            (dc - 20.0 * math::log10(f64::from(CASCADE_GAIN))).abs() < 0.1,
            "{dc}"
        );
        let bank_db = 20.0 * math::log10(formant::response(&t.bank, 20.0, f64::from(SR)));
        assert!(
            bank_db < dc - 30.0,
            "bank {bank_db} dB at 20 Hz, cascade {dc}"
        );
        let render = |s: &Shape| {
            let t = tuning(s);
            let mut v = State::new(4);
            let mut out = Vec::new();
            for block in 0..60 {
                let mut io: [f32; 32] =
                    core::array::from_fn(|i| math::sinf(0.02 * (block * 32 + i) as f32));
                process_block(&mut v, &static_seg(t, 1.0, 0.3, 0.0), &mut io);
                out.extend(io.map(f32::to_bits));
            }
            out
        };
        let mut quiet = s;
        quiet.levels_db = [-60.0, 12.0, -6.0];
        assert_eq!(render(&s), render(&quiet));
    }

    /// Switching structure mid-note jumps to the new structure's coefficients, restarts the sections, and stays finite
    /// and bounded.
    /// The cascade's centres keep their order 2 semitones apart, whatever the knobs say, and a NaN is lifted; its peak
    /// gain over random shapes stays within the bank's worst (+12 dB levels on `M` at Q 50, 32.5 dB); and at the
    /// default vowel the ceiling does not act.
    #[test]
    fn the_cascade_keeps_its_formants_apart_and_its_peak_bounded() {
        let mut s = shape(1_000.0, 400.0, 0.0, 50.0);
        s.f3 = 1_000.0;
        s.structure = Structure::Cascade;
        let c = cascade_centres(&s);
        for i in 1..CASCADE {
            assert!(c[i] >= c[i - 1] * CASCADE_SPACING * 0.9999, "{c:?}");
        }
        assert_eq!(c[0], 1_000.0);
        s.f2 = f32::NAN;
        assert!(cascade_centres(&s).iter().all(|v| v.is_finite()));
        // The defaults move nothing: "a" with Table I's F4 and F5.
        let d = cascade_centres(&Shape {
            structure: Structure::Cascade,
            ..shape(850.0, 1_610.0, 0.0, 50.0)
        });
        assert_eq!(d, [850.0, 1_610.0, 2_700.0, 3_300.0, 3_750.0]);
        for bw in [Bandwidth::Relative, Bandwidth::Speech] {
            let t = tuning(&Shape {
                structure: Structure::Cascade,
                bandwidth: bw,
                ..shape(850.0, 1_610.0, 0.0, 50.0)
            });
            assert_eq!(t.gain.to_bits(), CASCADE_GAIN.to_bits(), "{bw:?}");
        }
        let mut rng = Rng::new(31);
        let mut worst = 0.0f64;
        for _ in 0..300 {
            let mut s = shape(
                rng.range_f32(100.0, 1_000.0),
                rng.range_f32(400.0, 4_000.0),
                rng.range_f32(-24.0, 24.0),
                rng.range_f32(0.0, 100.0),
            );
            s.f3 = rng.range_f32(1_000.0, 4_000.0);
            s.structure = Structure::Cascade;
            s.bandwidth = if rng.unit_f32() < 0.5 {
                Bandwidth::Relative
            } else {
                Bandwidth::Speech
            };
            let t = tuning(&s);
            for j in 0..2_000 {
                let f = 20.0 * math::exp2(f64::from(j) / 2_000.0 * 10.0);
                worst = worst.max(20.0 * math::log10(cascade_response(&t, f, f64::from(SR))));
            }
        }
        eprintln!("cascade peak gain over 300 random shapes: {worst:.1} dB");
        assert!(worst < 32.5, "{worst}");
    }

    #[test]
    fn a_change_of_structure_is_a_jump_not_a_ramp() {
        let mut a = shape(300.0, 2_200.0, 0.0, 80.0);
        a.bandwidth = Bandwidth::Speech;
        let mut b = a;
        b.structure = Structure::Cascade;
        let (ta, tb) = (tuning(&a), tuning(&b));
        let mut st = State::new(8);
        let mut peak = 0.0f32;
        for block in 0..400 {
            let (from, to) = match (block / 20) % 2 {
                0 => (ta, ta),
                _ => (tb, tb),
            };
            let from = if block % 20 == 0 && block > 0 {
                if to == ta { tb } else { ta }
            } else {
                from
            };
            let seg = Segment {
                from,
                to,
                mix: [1.0; 2],
                breath: [0.2; 2],
                consonant: [0.0; 2],
            };
            let mut io: [f32; 32] =
                core::array::from_fn(|i| 0.5 * math::sinf(0.05 * (block * 32 + i) as f32));
            process_block(&mut st, &seg, &mut io);
            for y in io {
                assert!(y.is_finite());
                peak = peak.max(y.abs());
            }
        }
        assert!(peak < 20.0, "{peak}");
    }

    #[test]
    fn the_consonant_band_is_its_closed_form() {
        // White noise through the band, averaged over many blocks: the spectrum's shape follows `consonant_response`
        // within 1 dB from 500 Hz to 16 kHz, for a flat 'th' (6 kHz, 4 octaves) and a focused 's' (7 kHz, 1 octave).
        for (hz, width) in [(6_000.0f32, 4.0f32), (7_000.0, 1.0), (3_000.0, 1.5)] {
            let c = Coeffs::new(hz, width_k(width), SR);
            let t = Tuning {
                consonant: c,
                ..tuning(&shape(850.0, 1_610.0, 0.0, 50.0))
            };
            let mut v = State::new(17);
            let n = 4096;
            let mut acc = vec![0.0f64; n / 2 + 1];
            let mut buf = Vec::with_capacity(n);
            let frames = 300;
            // Warm up, then average periodograms.
            for _ in 0..64 {
                let mut io = [0.0f32; 32];
                process_block(&mut v, &static_seg(t, 1.0, 0.0, 1.0), &mut io);
            }
            for _ in 0..frames {
                buf.clear();
                while buf.len() < n {
                    let mut io = [0.0f32; 32];
                    process_block(&mut v, &static_seg(t, 1.0, 0.0, 1.0), &mut io);
                    buf.extend(io.iter().map(|&x| f64::from(x)));
                }
                let mut re: Vec<f64> = buf
                    .iter()
                    .enumerate()
                    .map(|(i, x)| {
                        x * (0.5
                            - 0.5 * math::cos(2.0 * core::f64::consts::PI * i as f64 / n as f64))
                    })
                    .collect();
                let mut im = vec![0.0f64; n];
                fft(&mut re, &mut im);
                for (j, a) in acc.iter_mut().enumerate() {
                    *a += re[j] * re[j] + im[j] * im[j];
                }
            }
            // White noise of variance 1/3 through the band: power per bin ∝ |H|²; normalise at the centre bin.
            let bin = |f: f64| (f * n as f64 / f64::from(SR)).round() as usize;
            let smooth = |b: usize| acc[b - 8..=b + 8].iter().sum::<f64>() / 17.0;
            let centre = smooth(bin(f64::from(hz)));
            let mut worst = 0.0f64;
            for f in [
                500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0, 12_000.0, 16_000.0,
            ] {
                let got = 10.0 * math::log10(smooth(bin(f)) / centre);
                let want = 20.0 * math::log10(consonant_response(&c, f, f64::from(SR)));
                worst = worst.max((got - want).abs());
            }
            eprintln!(
                "consonant {hz} Hz, {width} oct: worst |measured - closed form| {worst:.2} dB"
            );
            assert!(worst < 1.0, "{hz} {width}: {worst}");
        }
    }

    #[test]
    fn the_consonant_width_is_its_octaves() {
        // The −3 dB points of the closed form, an octave and four octaves wide at 1 kHz (well below Nyquist): the
        // band spans `width` octaves within 2 %.
        for width in [0.5f32, 1.0, 2.0, 4.0] {
            let c = Coeffs::new(1_000.0, width_k(width), SR);
            let mut edges = Vec::new();
            let mut prev = None;
            for i in 0..20_000 {
                let f = 20.0 * math::exp2(f64::from(i) / 20_000.0 * 9.9);
                let above =
                    consonant_response(&c, f, f64::from(SR)) >= core::f64::consts::FRAC_1_SQRT_2;
                if let Some(p) = prev
                    && p != above
                {
                    edges.push(f);
                }
                prev = Some(above);
            }
            assert_eq!(edges.len(), 2, "{width}");
            let got = math::log2(edges[1] / edges[0]);
            assert!(
                (got / f64::from(width) - 1.0).abs() < 0.02,
                "{width} octaves: {got}"
            );
        }
        assert!((width_k(4.0) - 3.75).abs() < 1e-6);
    }

    /// RV5 V1 (the December 15 review): only the band's centre is pre-warped, so after the bilinear transform the
    /// band is narrower than `consonant_width` asks, the more the nearer its upper edge comes to Nyquist, and its width
    /// depends on the sample rate. The DSP stays as it is (the coordinator's default: keep the sound, fix the page);
    /// this pins the widths, measured on the band's own impulse response as the block runs it, so a later change to
    /// them is deliberate. docs/dsp/vocal.md's table is these numbers (`-- --nocapture` prints them).
    #[test]
    fn the_consonant_width_per_sample_rate_is_pinned() {
        use core::fmt::Write as _;
        const RATES: [f32; 4] = [44_100.0, 48_000.0, 96_000.0, 192_000.0];
        // Centre (Hz), asked width (octaves), the width measured at each rate (octaves).
        const PINNED: [(f32, f32, [f64; 4]); 7] = [
            (6_000.0, 4.0, [3.2367, 3.3162, 3.7577, 3.9302]),
            (7_000.0, 1.0, [0.8363, 0.8600, 0.9629, 0.9906]),
            (3_000.0, 1.5, [1.4473, 1.4553, 1.4886, 1.4971]),
            (1_000.0, 6.0, [5.8618, 5.8813, 5.9680, 5.9918]),
            (1_000.0, 0.5, [0.4983, 0.4985, 0.4996, 0.4999]),
            (16_000.0, 0.5, [0.1671, 0.2072, 0.4127, 0.4771]),
            (16_000.0, 6.0, [2.5114, 2.8134, 4.2360, 5.0823]),
        ];
        const LEN: usize = 1 << 13;
        for (hz, width, want) in PINNED {
            let mut row = String::new();
            for (sr, want) in RATES.into_iter().zip(want) {
                let c = Coeffs::new(hz, width_k(width), sr);
                // The band's impulse response, as `consonant_band` runs it (fixed coefficients).
                let mut ir = vec![0.0f64; LEN];
                let mut st = [0.0f32; 2];
                for (b, chunk) in ir.chunks_mut(32).enumerate() {
                    let mut x = [0.0f32; 32];
                    if b == 0 {
                        x[0] = 1.0;
                    }
                    let mut y = [0.0f32; 32];
                    consonant_band(&mut st, &c, &c, &x, &mut y);
                    for (o, v) in chunk.iter_mut().zip(y) {
                        *o = f64::from(v);
                    }
                }
                // Its magnitude at `f` Hz (the DTFT, by a rotating phasor).
                let mag = |f: f64| {
                    let w = 2.0 * core::f64::consts::PI * f / f64::from(sr);
                    let (c1, s1) = (math::cos(w), math::sin(w));
                    let (mut cr, mut ci) = (1.0f64, 0.0f64);
                    let (mut re, mut im) = (0.0f64, 0.0f64);
                    for &h in &ir {
                        re += h * cr;
                        im -= h * ci;
                        (cr, ci) = (cr * c1 - ci * s1, ci * c1 + cr * s1);
                    }
                    (re * re + im * im).sqrt()
                };
                let half = mag(f64::from(hz)) * core::f64::consts::FRAC_1_SQRT_2;
                // The −3 dB point between `inside` (above it) and `outside` (below it), by bisection.
                let edge = |mut inside: f64, mut outside: f64| {
                    for _ in 0..40 {
                        let mid = f64::midpoint(inside, outside);
                        if mag(mid) >= half {
                            inside = mid;
                        } else {
                            outside = mid;
                        }
                    }
                    f64::midpoint(inside, outside)
                };
                let lo = edge(f64::from(hz), 1.0);
                let hi = edge(f64::from(hz), 0.5 * f64::from(sr) - 1.0);
                let got = math::log2(hi / lo);
                // The closed form gives the same edges (it is the same filter, in exact arithmetic).
                for f in [lo, hi] {
                    let db = 20.0 * math::log10(consonant_response(&c, f, f64::from(sr)));
                    assert!(
                        (db + 3.0103).abs() < 0.01,
                        "{hz} Hz {width} oct at {sr}: {db} dB at {f}"
                    );
                }
                let _ = write!(row, " | {got:.4} ({lo:.0}-{hi:.0} Hz)");
                assert!(
                    (got - want).abs() < 0.002,
                    "{hz} Hz, {width} oct at {sr} Hz: {got:.4} octaves, pinned {want}"
                );
            }
            eprintln!("consonant {hz} Hz, {width} oct{row}");
        }
    }

    /// The −3 dB bandwidth of section `i` alone (the others off), from the closed form, in Hz.
    fn section_bandwidth(s: &Shape, i: usize) -> f64 {
        let mut s = *s;
        for j in 0..SECTIONS {
            if j != i {
                s.levels_db[j] = LEVEL_OFF_DB;
            }
        }
        let t = bank(&s, SR);
        // An isolated section peaks at exactly its weight over its damping (the band output `k·v1` is unity there).
        let peak = f64::from(t.out[i].abs()) / f64::from(t.coeffs[i].k);
        let mut edges = Vec::new();
        let mut prev = None;
        for j in 0..200_000 {
            let f = 20.0 * math::exp2(f64::from(j) / 200_000.0 * 10.0);
            let above =
                formant::response(&t, f, f64::from(SR)) >= peak * core::f64::consts::FRAC_1_SQRT_2;
            if let Some(p) = prev
                && p != above
            {
                edges.push(f);
            }
            prev = Some(above);
        }
        edges[1] - edges[0]
    }

    #[test]
    fn speech_bandwidths_are_constant_in_hz() {
        // At resonance 50 % every section is 70, 100 or 140 Hz wide wherever it sits; resonance scales all three by
        // the factor it gives `formant`'s Q; shift scales them with the centres.
        let mut worst = 0.0f64;
        for (f1, f2, f3) in [
            (240.0, 2_400.0, 3_000.0),
            (850.0, 1_610.0, 2_700.0),
            (320.0, 900.0, 2_200.0),
        ] {
            for (res, factor) in [(50.0f32, 1.0f64), (0.0, 5.0), (100.0, 0.2)] {
                for (shift, ratio) in [(0.0f32, 1.0f64), (12.0, 2.0)] {
                    let mut s = shape(f1, f2, shift, res);
                    s.f3 = f3;
                    s.bandwidth = Bandwidth::Speech;
                    for (i, &base) in SPEECH_BANDWIDTH_HZ.iter().enumerate() {
                        let want = f64::from(base) * factor * ratio;
                        let got = section_bandwidth(&s, i);
                        let err = (got / want - 1.0).abs();
                        worst = worst.max(err);
                        assert!(
                            err < 0.02,
                            "{f1}/{f2}/{f3} res {res} shift {shift} section {i}: {got} Hz, want {want}"
                        );
                    }
                }
            }
        }
        eprintln!("speech bandwidths: worst error {:.2} %", worst * 100.0);
    }

    #[test]
    fn f3_and_the_levels_place_and_scale_the_third_peak() {
        // The third section alone peaks at f3 (times the shift) with height M·g3/2, for f3 from 1.4 to 4 kHz.
        for f3 in [1_400.0f32, 2_200.0, 3_000.0, 4_000.0] {
            for level in [0.0f32, -6.0, 6.0] {
                let mut s = shape(850.0, 1_610.0, 0.0, 50.0);
                s.f3 = f3;
                s.levels_db = [LEVEL_OFF_DB, LEVEL_OFF_DB, level];
                let t = bank(&s, SR);
                let (mut best_f, mut best) = (0.0, 0.0);
                for j in 0..40_000 {
                    let f = 1_000.0 * math::exp2(f64::from(j) / 40_000.0 * 3.0);
                    let r = formant::response(&t, f, f64::from(SR));
                    if r > best {
                        (best_f, best) = (f, r);
                    }
                }
                assert!(
                    (best_f / f64::from(f3) - 1.0).abs() < 0.002,
                    "{f3}: peak at {best_f}"
                );
                let want = f64::from(formant::makeup(formant::q_from_resonance(50.0)))
                    * 0.5
                    * f64::from(level_gain(level));
                assert!(
                    (best / want - 1.0).abs() < 1e-3,
                    "{f3} {level}: {best} vs {want}"
                );
            }
        }
        // −60 dB is off: the weight is exactly zero.
        let mut s = shape(850.0, 1_610.0, 0.0, 50.0);
        s.levels_db = [LEVEL_OFF_DB, -70.0, 0.0];
        let t = bank(&s, SR);
        assert_eq!(t.out[0].to_bits(), 0.0f32.to_bits());
        assert_eq!(t.out[1], -0.0);
        assert_eq!(level_gain(0.0), 1.0);
        assert_eq!(level_gain(f32::NAN), 1.0);
    }

    #[test]
    fn the_coefficients_stay_stable_along_every_interpolation_path() {
        // formant's check (the eigenvalues of each section's update stay inside the unit circle along the straight
        // line between two coefficient sets), now over the damping the speech mode and the consonant reach: k from
        // the guard K_MIN to K_MAX, the extreme centres, and paths that change k and the centre together.
        let freqs = [20.0f32, 100.0, 1_000.0, 4_000.0, 10_000.0, 21_600.0];
        let ks = [K_MIN, 0.005, 0.05, 0.5, 2.0, 3.75, K_MAX];
        let mut worst = 0.0f64;
        for &fa in &freqs {
            for &ka in &ks {
                let ca = Coeffs::new(fa, ka, SR);
                for &fb in &freqs {
                    for &kb in &ks {
                        let cb = Coeffs::new(fb, kb, SR);
                        for s in 0..=50 {
                            let u = f64::from(s) / 50.0;
                            let mix = |a: f32, b: f32| f64::from(a) * (1.0 - u) + f64::from(b) * u;
                            let (a1, a2, a3) =
                                (mix(ca.a1, cb.a1), mix(ca.a2, cb.a2), mix(ca.a3, cb.a3));
                            let (m11, m12, m21, m22) =
                                (2.0 * a1 - 1.0, -2.0 * a2, 2.0 * a2, 1.0 - 2.0 * a3);
                            let tr = m11 + m22;
                            let det = m11 * m22 - m12 * m21;
                            let disc = tr * tr - 4.0 * det;
                            let radius = if disc < 0.0 {
                                det.sqrt()
                            } else {
                                let r = disc.sqrt();
                                f64::midpoint(tr, r).abs().max(f64::midpoint(tr, -r).abs())
                            };
                            worst = worst.max(radius);
                            assert!(radius < 1.0, "{fa}/{ka} -> {fb}/{kb} at {u}: {radius}");
                        }
                    }
                }
            }
        }
        eprintln!("largest eigenvalue magnitude along every path: {worst:.6}");
    }

    #[test]
    fn random_jumps_of_every_control_stay_bounded_and_the_tail_dies() {
        // Every control jumps every segment for 20 s (both bandwidth modes, the levels, breath, consonant and its
        // band, the mix), with ±0.5 noise in: every sample finite, the output bounded; then it parks and rings out
        // to exact zero with no subnormal on the way.
        let mut rng = Rng::new(23);
        let mut st = State::new(77);
        let mut prev = tuning(&shape(850.0, 1_610.0, 0.0, 50.0));
        let mut peak = 0.0f32;
        let log_uniform = |rng: &mut Rng, lo: f32, hi: f32| {
            lo * math::exp2f(rng.unit_f32() * math::log2f(hi / lo))
        };
        for _ in 0..30_000 {
            let s = Shape {
                f1: log_uniform(&mut rng, 100.0, 1_000.0),
                f2: log_uniform(&mut rng, 400.0, 4_000.0),
                f3: log_uniform(&mut rng, 1_000.0, 4_000.0),
                shift: rng.range_f32(-24.0, 24.0),
                resonance: rng.range_f32(0.0, 100.0),
                structure: if rng.unit_f32() < 0.5 {
                    Structure::Parallel
                } else {
                    Structure::Cascade
                },
                bandwidth: if rng.unit_f32() < 0.5 {
                    Bandwidth::Relative
                } else {
                    Bandwidth::Speech
                },
                levels_db: core::array::from_fn(|_| rng.range_f32(-60.0, 12.0)),
            };
            let t = Tuning::new(
                &s,
                log_uniform(&mut rng, 1_000.0, 16_000.0),
                rng.range_f32(0.5, 6.0),
                SR,
            );
            let seg = Segment {
                from: prev,
                to: t,
                mix: [rng.unit_f32(), rng.unit_f32()],
                breath: [rng.unit_f32(), rng.unit_f32()],
                consonant: [rng.unit_f32(), rng.unit_f32()],
            };
            let mut block: [f32; 32] = core::array::from_fn(|_| rng.bipolar_f32() * 0.5);
            process_block(&mut st, &seg, &mut block);
            for y in block {
                assert!(y.is_finite());
                peak = peak.max(y.abs());
            }
            prev = t;
        }
        eprintln!(
            "random-jump stress: output peak {peak}, state peak {}",
            st.peak()
        );
        // The levels reach +12 dB (×4) and the makeup ×10.6 at Q 50: a bound with room, not a level claim.
        assert!(peak < 64.0, "peak {peak}");
        let park = static_seg(tuning(&shape(850.0, 1_610.0, 0.0, 100.0)), 1.0, 0.0, 0.0);
        for _ in 0..(48_000 * 30 / 32) {
            let mut block = [0.0f32; 32];
            process_block(&mut st, &park, &mut block);
            assert!(!st.has_subnormal());
        }
        let mut block = [0.0f32; 32];
        process_block(&mut st, &park, &mut block);
        assert!(block.iter().all(|&v| v == 0.0));
        assert!(st.is_silent());
    }
}
