//! The spectral table compiler (lane SPC, 2026-12-14; `docs/dsp/spectral.md`): harmonic descriptions in, the
//! band-limited, mip-mapped frames the wavetable oscillators read out. One shared kernel: the built-in tables of `osc`
//! and `wt` ([`crate::wavetable`], [`crate::wt`]) are compiled by it, and so are the `spectrum` oscillator's frames;
//! a glottal-pulse table, an imported wavetable or a PADsynth-style table can be too.
//!
//! # What goes in
//!
//! A [`Spectrum`] per frame: for each harmonic `k = 1 ..= `[`MAX_HARMONIC`] the coefficients of `sin(k·x)` and
//! `cos(k·x)`, set directly ([`Spectrum::set_coefficients`]) or as an amplitude and a phase in turns
//! ([`Spectrum::set`]: `a·sin(k·x + 2π·phase)`, so phase 0 is sine phase and 0.25 cosine phase). A [`Normalise`]
//! says how the frames are scaled: each frame to its own peak (the built-in tables), all frames by one shared scale
//! so that the loudest frame peaks at 1 (a morph between frames then stays a per-harmonic interpolation), or by a
//! fixed gain.
//!
//! # What comes out
//!
//! [`Frames`]: `count` frames in [`crate::wavetable`]'s layout. Each frame holds [`LEVELS`] = 9 mip levels; level `l`
//! keeps the harmonics `1 ..= 256 >> l` at [`level_len`]`(l)` samples per cycle (32 times its top harmonic, at
//! least 1,024) plus 3 guard samples, so a note reads the level whose top harmonic stays under the alias limit
//! ([`crate::wavetable::level_for`]) with a 4-point Hermite read in phase, and the frame position cross-fades two
//! neighbouring frames ([`Frames::cursor`]). 13 frames are what `wt::Table` plays ([`crate::wt::Table::compiled`]).
//!
//! # Determinism
//!
//! Exact integer-indexed additive synthesis in `f64`, as the generator it replaces: harmonic `k` at sample `n` of a
//! level of `N` samples is `SINE[(k·n·8192/N) mod 8192]` from one table of `sin(2π·i/8192)` built with the pinned
//! `libm`, so there is no phase drift and no rounding that depends on the harmonic; the sums run in ascending `k`,
//! the sine term before the cosine term; the scale is applied in `f64`; each sample is rounded to `f32` once. Only
//! `+ − × ÷` and `libm` are involved (no FFT, so no platform twiddles), so the data is bit-identical on `x86_64`,
//! `AArch64` and `wasm32`.
//!
//! **One pass for all levels.** Level `l`'s sample `i` reads the sine table at `k·i·step` with `step = 8192/N`,
//! which is level 0's index at sample `i·step`. So level `l` is exactly level 0's running sum, taken at every
//! `step`-th sample just after harmonic `256 >> l` has been added: the compiler sums level 0 once and copies each
//! level out of it as the harmonic count passes the level's top. The additions are the same ones in the same order
//! as summing each level on its own (the generator before lane SPC did that), so the bits are the same (the tests
//! compare both on every built-in table) at about 0.75 of the work for a full 256-harmonic frame and half of it
//! for a frame of 32 harmonics or fewer. The loop stops at the highest harmonic that is not zero.
//!
//! # Cost
//!
//! Level 0 costs 8,192 multiply-adds per harmonic that is not zero (twice that with a cosine term too); the copies
//! are free by comparison. A frame of 24 sine-phase harmonics is about 0.2 M multiply-adds, a full 256-harmonic
//! frame about 2.1 M. A table of 13 frames holds 13 × 20,507 floats (1.07 MB); building one is measured in
//! `docs/dsp/spectral.md`. It allocates and runs at plan-compile time, never on the audio thread.

// Lane PAD (2026-12-15): the deterministic FFT behind the PADsynth tables (`crate::pad`).
pub mod fft;
pub mod morph;

use crate::util::math;
use crate::wavetable::{
    Cursor, FRAME_STRIDE, GUARD, LEN, LEVELS, MASTER_LEN, MAX_HARMONIC, OFFSET, cursor_rows,
    fingerprint_of, top_harmonic,
};

pub use crate::wavetable::{alias_limit, level_for, level_len};

/// A quarter turn of the master sine table: `cos(x) = sin(x + π/2)`.
const QUARTER: usize = MASTER_LEN / 4;
/// Index mask of the master sine table (its length is a power of two).
const MASK: usize = MASTER_LEN - 1;

/// The harmonic content of one frame: the coefficient of `sin(k·x)` and of `cos(k·x)` for `k = 1 ..= `[`MAX_HARMONIC`].
/// Starts silent.
#[derive(Clone, PartialEq)]
pub struct Spectrum {
    /// `sin[k]`, `k = 1 ..= MAX_HARMONIC` (index 0 unused).
    sin: [f64; MAX_HARMONIC + 1],
    /// `cos[k]`, likewise.
    cos: [f64; MAX_HARMONIC + 1],
}

impl core::fmt::Debug for Spectrum {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let top = self.top();
        f.debug_struct("Spectrum")
            .field("top", &top)
            .field("sin", &&self.sin[1..=top])
            .field("cos", &&self.cos[1..=top])
            .finish()
    }
}

impl Default for Spectrum {
    fn default() -> Self {
        Self::silent()
    }
}

impl Spectrum {
    /// No harmonics.
    #[must_use]
    pub const fn silent() -> Self {
        Self {
            sin: [0.0; MAX_HARMONIC + 1],
            cos: [0.0; MAX_HARMONIC + 1],
        }
    }

    /// Harmonic `k` (1 ..= [`MAX_HARMONIC`]) as `amplitude · sin(k·x + 2π·phase)`, `phase` in turns: 0 is sine phase
    /// (the coefficient of `sin(k·x)` is exactly `amplitude`), 0.25 cosine phase. Ignores a `k` out of range.
    pub fn set(&mut self, k: usize, amplitude: f64, phase: f64) -> &mut Self {
        if (1..=MAX_HARMONIC).contains(&k) {
            if phase == 0.0 {
                self.sin[k] = amplitude;
                self.cos[k] = 0.0;
            } else {
                let a = core::f64::consts::TAU * phase;
                self.sin[k] = amplitude * math::cos(a);
                self.cos[k] = amplitude * math::sin(a);
            }
        }
        self
    }

    /// Harmonic `k` as the coefficients of `sin(k·x)` and `cos(k·x)` (the form the built-in tables' formulas give).
    /// Ignores a `k` out of range.
    pub fn set_coefficients(&mut self, k: usize, sin: f64, cos: f64) -> &mut Self {
        if (1..=MAX_HARMONIC).contains(&k) {
            self.sin[k] = sin;
            self.cos[k] = cos;
        }
        self
    }

    /// The coefficients of `sin(k·x)` and `cos(k·x)`; `(0, 0)` for a `k` out of range.
    #[must_use]
    pub fn coefficients(&self, k: usize) -> (f64, f64) {
        if (1..=MAX_HARMONIC).contains(&k) {
            (self.sin[k], self.cos[k])
        } else {
            (0.0, 0.0)
        }
    }

    /// The amplitude of harmonic `k`: `√(sin² + cos²)`.
    #[must_use]
    pub fn amplitude(&self, k: usize) -> f64 {
        let (s, c) = self.coefficients(k);
        (s * s + c * c).sqrt()
    }

    /// The highest harmonic with a coefficient that is not zero; 0 when silent.
    #[must_use]
    pub fn top(&self) -> usize {
        (1..=MAX_HARMONIC)
            .rev()
            .find(|&k| self.sin[k] != 0.0 || self.cos[k] != 0.0)
            .unwrap_or(0)
    }

    /// The two coefficient arrays, indexed by harmonic (index 0 unused): the shape of the built-in tables' fillers.
    pub(crate) fn arrays_mut(&mut self) -> (&mut [f64], &mut [f64]) {
        (&mut self.sin, &mut self.cos)
    }
}

/// How the compiled frames are scaled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Normalise {
    /// Each frame by `1 / its own level-0 peak` (every level of a frame shares the frame's scale): every frame
    /// peaks at 1. The built-in tables. A cross-fade between two such frames is not a per-harmonic interpolation of
    /// the spectra as given, because each was scaled on its own.
    PerFrame,
    /// Every frame by `1 / the largest level-0 peak of all frames`: the loudest frame peaks at 1 and the others keep
    /// their levels relative to it, so a cross-fade between frames is a per-harmonic interpolation of the spectra as
    /// given (with equal phases, of their amplitudes).
    Shared,
    /// Every frame by this gain: the amplitudes as given.
    Gain(f64),
}

/// Compiled frames in [`crate::wavetable`]'s layout: `count` frames of [`LEVELS`] levels, each level
/// `level_len(l) + GUARD` floats (`x(−1), x(0), …, x(N−1), x(N), x(N+1)`), frame after frame.
pub struct Frames {
    count: usize,
    /// The scale each frame was multiplied by.
    scales: Box<[f64]>,
    data: Box<[f32]>,
}

impl core::fmt::Debug for Frames {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Frames")
            .field("count", &self.count)
            .field("levels", &LEVELS)
            .finish_non_exhaustive()
    }
}

impl Frames {
    /// How many frames.
    #[must_use]
    pub fn count(&self) -> usize {
        self.count
    }

    /// The scale frame `frame` was multiplied by (`1 / peak` for [`Normalise::PerFrame`] and [`Normalise::Shared`],
    /// the gain for [`Normalise::Gain`]; 1 for a silent frame under the first two).
    #[must_use]
    pub fn scale(&self, frame: usize) -> f64 {
        self.scales[frame]
    }

    /// One level of one frame: `x(−1), x(0), …, x(N−1), x(N), x(N+1)` with `N = level_len(level)`.
    #[must_use]
    pub fn row(&self, frame: usize, level: usize) -> &[f32] {
        let base = frame * FRAME_STRIDE + OFFSET[level];
        &self.data[base..base + LEN[level] + GUARD]
    }

    /// The raw data, frame after frame.
    #[must_use]
    pub fn data(&self) -> &[f32] {
        &self.data
    }

    /// The raw data, frame after frame (for a table type that owns it).
    #[must_use]
    pub fn into_data(self) -> Box<[f32]> {
        self.data
    }

    /// Bytes of sample data.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.data.len() * core::mem::size_of::<f32>()
    }

    /// The two frame rows of `level` around `frame_pos` (`0 ..= count − 1`, clamped; NaN reads frame 0) and their
    /// cross-fade weight: a 4-point Hermite read in phase, linear between the frames ([`Cursor::read`]). For 13 frames
    /// this is exactly `wt::Table::cursor`'s read.
    #[inline(always)]
    #[must_use]
    pub fn cursor(&self, level: usize, frame_pos: f32) -> Cursor<'_> {
        let last = self.count - 1;
        let fp = frame_pos.max(0.0).min(last as f32);
        let fi = (fp as usize).min(last);
        let lv = level.min(LEVELS - 1);
        cursor_rows(
            self.row(fi, lv),
            self.row((fi + 1).min(last), lv),
            fp - fi as f32,
            lv,
        )
    }

    /// FNV-1a (64 bit) over the little-endian bits of every float, in storage order (the fingerprint the built-in
    /// tables pin).
    #[must_use]
    pub fn fingerprint(&self) -> u64 {
        fingerprint_of(&self.data)
    }
}

/// Compile one frame per spectrum. See the [module docs](self). Panics if `spectra` is empty.
#[must_use]
pub fn compile(spectra: &[Spectrum], norm: Normalise) -> Frames {
    compile_fn(spectra.len(), norm, &mut |i, s| s.clone_from(&spectra[i]))
}

/// Compile `count` frames, asking `fill(i, spectrum)` for frame `i`'s harmonics (the spectrum starts silent for
/// every frame). See the [module docs](self). Panics if `count` is 0.
#[must_use]
pub fn compile_fn(
    count: usize,
    norm: Normalise,
    fill: &mut dyn FnMut(usize, &mut Spectrum),
) -> Frames {
    assert!(count > 0, "a table has at least one frame");
    let sine = sine_table();
    let mut acc = vec![0.0f64; MASTER_LEN];
    let mut data = vec![0.0f32; count * FRAME_STRIDE].into_boxed_slice();
    let mut scales = vec![1.0f64; count].into_boxed_slice();
    match norm {
        Normalise::PerFrame | Normalise::Gain(_) => {
            // One frame at a time: its levels in f64, then scaled and rounded.
            let mut rows = vec![0.0f64; FRAME_STRIDE];
            for frame in 0..count {
                let mut spectrum = Spectrum::silent();
                fill(frame, &mut spectrum);
                synthesise(&spectrum, &sine, &mut acc, &mut rows);
                let scale = match norm {
                    Normalise::Gain(g) => g,
                    _ => inverse_peak(peak(&rows)),
                };
                scales[frame] = scale;
                write_frame(
                    &rows,
                    scale,
                    &mut data[frame * FRAME_STRIDE..][..FRAME_STRIDE],
                );
            }
        }
        Normalise::Shared => {
            // Every frame's levels in f64 first: the scale depends on all of them.
            let mut rows = vec![0.0f64; count * FRAME_STRIDE];
            let mut loudest = 0.0f64;
            for frame in 0..count {
                let rows = &mut rows[frame * FRAME_STRIDE..][..FRAME_STRIDE];
                let mut spectrum = Spectrum::silent();
                fill(frame, &mut spectrum);
                synthesise(&spectrum, &sine, &mut acc, rows);
                loudest = loudest.max(peak(rows));
            }
            let scale = inverse_peak(loudest);
            scales.fill(scale);
            for frame in 0..count {
                let range = frame * FRAME_STRIDE..(frame + 1) * FRAME_STRIDE;
                write_frame(&rows[range.clone()], scale, &mut data[range]);
            }
        }
    }
    Frames {
        count,
        scales,
        data,
    }
}

/// `1 / peak`, or 1 for a silent frame.
fn inverse_peak(peak: f64) -> f64 {
    if peak > 0.0 { 1.0 / peak } else { 1.0 }
}

/// The level-0 peak of one frame's `f64` rows.
fn peak(rows: &[f64]) -> f64 {
    rows[OFFSET[0] + 1..=OFFSET[0] + LEN[0]]
        .iter()
        .fold(0.0f64, |m, x| m.max(x.abs()))
}

/// Sum `spectrum` into one frame's `f64` rows (`rows[OFFSET[l] + 1 + i]` is level `l`'s sample `i`; the guard slots
/// are left alone). Level 0 is summed once, in ascending harmonic order, sine term before cosine term; each level is
/// copied out of the running sum just after its top harmonic (see the module docs: the same additions in the same
/// order as summing the level on its own).
fn synthesise(spectrum: &Spectrum, sine: &[f64], acc: &mut [f64], rows: &mut [f64]) {
    let acc = &mut acc[..MASTER_LEN];
    acc.fill(0.0);
    let top = spectrum.top();
    // The level whose top harmonic comes next, from the last (one harmonic) to level 0 (all 256).
    let mut next = Some(LEVELS - 1);
    for k in 1..=top {
        let (s, c) = (spectrum.sin[k], spectrum.cos[k]);
        if s != 0.0 {
            let mut idx = 0;
            for a in acc.iter_mut() {
                *a += s * sine[idx];
                idx = (idx + k) & MASK;
            }
        }
        if c != 0.0 {
            let mut idx = QUARTER;
            for a in acc.iter_mut() {
                *a += c * sine[idx];
                idx = (idx + k) & MASK;
            }
        }
        if let Some(l) = next
            && k == top_harmonic(l)
        {
            copy_level(acc, l, rows);
            next = l.checked_sub(1);
        }
    }
    // The levels whose top harmonic is above the spectrum's: the whole sum.
    while let Some(l) = next {
        copy_level(acc, l, rows);
        next = l.checked_sub(1);
    }
}

/// Level `l`'s samples from level 0's running sum: every `step`-th sample.
fn copy_level(acc: &[f64], l: usize, rows: &mut [f64]) {
    let n = LEN[l];
    let step = MASTER_LEN / n;
    let row = &mut rows[OFFSET[l] + 1..=OFFSET[l] + n];
    for (i, r) in row.iter_mut().enumerate() {
        *r = acc[i * step];
    }
}

/// Scale one frame's `f64` rows, round to `f32` and fill the guards.
fn write_frame(rows: &[f64], scale: f64, out: &mut [f32]) {
    for level in 0..LEVELS {
        let n = LEN[level];
        let base = OFFSET[level];
        let row = &mut out[base..base + n + GUARD];
        for (dst, src) in row[1..=n].iter_mut().zip(&rows[base + 1..=base + n]) {
            *dst = (*src * scale) as f32;
        }
        row[0] = row[n];
        row[n + 1] = row[1];
        row[n + 2] = row[2];
    }
}

/// `sin(2π·i / 8192)` for one cycle, in `f64` through the pinned `libm`.
fn sine_table() -> Vec<f64> {
    (0..MASTER_LEN)
        .map(|i| math::sin(core::f64::consts::TAU * i as f64 / MASTER_LEN as f64))
        .collect()
}

#[cfg(test)]
mod tests {
    use core::f64::consts::PI;

    use super::*;
    use crate::alias::{FFT_LEN, Measure, alias_db, fft};
    use crate::wavetable::{FRAMES, TableKind, Wavetable, harmonics};
    use crate::wt::{Segment, Table, Voice, Warp, WtKind};

    /// The generator as it was before lane SPC (`wavetable::build`, 2026-10-26 to 2026-12-14): every level summed
    /// on its own, each frame scaled by its own level-0 peak. Kept to prove the compiler gives its bits.
    fn legacy_build(fill: &mut crate::wavetable::Filler<'_>) -> Box<[f32]> {
        let sine = sine_table();
        let mut data = vec![0.0f32; FRAMES * FRAME_STRIDE].into_boxed_slice();
        let mut sin_coef = [0.0f64; MAX_HARMONIC + 1];
        let mut cos_coef = [0.0f64; MAX_HARMONIC + 1];
        let mut acc = vec![0.0f64; MASTER_LEN];
        for frame in 0..FRAMES {
            let pos = frame as f64 / (FRAMES - 1) as f64;
            sin_coef.fill(0.0);
            cos_coef.fill(0.0);
            fill(pos, &mut sin_coef, &mut cos_coef);
            let mut scale = 1.0;
            for level in 0..LEVELS {
                let n = LEN[level];
                let step = MASTER_LEN / n;
                let acc = &mut acc[..n];
                acc.fill(0.0);
                for k in 1..=top_harmonic(level) {
                    let (s, c) = (sin_coef[k], cos_coef[k]);
                    if s != 0.0 {
                        for (i, a) in acc.iter_mut().enumerate() {
                            *a += s * sine[(k * i * step) & (MASTER_LEN - 1)];
                        }
                    }
                    if c != 0.0 {
                        for (i, a) in acc.iter_mut().enumerate() {
                            *a += c * sine[(k * i * step + MASTER_LEN / 4) & (MASTER_LEN - 1)];
                        }
                    }
                }
                if level == 0 {
                    let peak = acc.iter().fold(0.0f64, |m, x| m.max(x.abs()));
                    scale = if peak > 0.0 { 1.0 / peak } else { 1.0 };
                }
                let base = frame * FRAME_STRIDE + OFFSET[level];
                let row = &mut data[base..base + n + GUARD];
                for (dst, src) in row[1..=n].iter_mut().zip(acc.iter()) {
                    *dst = (*src * scale) as f32;
                }
                row[0] = row[n];
                row[n + 1] = row[1];
                row[n + 2] = row[2];
            }
        }
        data
    }

    /// The amplitude and phase (turns, `a·sin(kx + 2π·phase)`) of harmonic `k` of one row, by a DFT of the row.
    fn measured(row: &[f32], k: usize) -> (f64, f64) {
        let n = row.len() - GUARD;
        let x: Vec<f64> = row[1..=n].iter().map(|&v| f64::from(v)).collect();
        let (mut re, mut im) = (x, vec![0.0; n]);
        fft(&mut re, &mut im);
        // x = a·sin(kθ + φ) has X[k] = (n/2)·a·(sin φ − i cos φ).
        let (s, c) = (re[k] * 2.0 / n as f64, -im[k] * 2.0 / n as f64);
        let a = (s * s + c * c).sqrt();
        let phase = libm::atan2(s, c) / (2.0 * PI);
        (a, if phase < 0.0 { phase + 1.0 } else { phase })
    }

    #[test]
    fn every_built_in_table_compiles_to_the_bits_of_the_old_generator() {
        for kind in TableKind::ALL {
            let old = legacy_build(&mut |pos, s, c| harmonics(kind, pos, s, c));
            assert_eq!(
                fingerprint_of(&old),
                Wavetable::generate(kind).fingerprint(),
                "osc table {kind:?}"
            );
        }
        for kind in WtKind::ALL {
            let new = Table::generate(kind);
            let old = legacy_build(&mut |pos, s, c| crate::wt::fill(kind, pos, s, c));
            assert_eq!(fingerprint_of(&old), new.fingerprint(), "wt table {kind:?}");
        }
    }

    /// Arbitrary spectra (sparse, dense, sine and cosine terms, a few harmonics or all 256) under per-frame
    /// normalisation: the compiler and the old generator agree to the bit.
    #[test]
    fn arbitrary_spectra_compile_to_the_old_generators_bits() {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 11) as f64 / (1u64 << 53) as f64
        };
        for case in 0..6 {
            let top = [1, 7, 24, 33, 128, 256][case];
            let mut table = Vec::new();
            for _ in 0..FRAMES {
                let mut s = Spectrum::silent();
                for k in 1..=top {
                    if next() < 0.7 {
                        s.set_coefficients(
                            k,
                            next() - 0.5,
                            if case % 2 == 0 { 0.0 } else { next() - 0.5 },
                        );
                    }
                }
                table.push(s);
            }
            let new = compile(&table, Normalise::PerFrame);
            let old = legacy_build(&mut |pos, s, c| {
                let f = &table[(pos * (FRAMES - 1) as f64).round() as usize];
                s.copy_from_slice(&f.sin);
                c.copy_from_slice(&f.cos);
            });
            assert_eq!(
                new.fingerprint(),
                fingerprint_of(&old),
                "case {case} (top {top})"
            );
        }
    }

    #[test]
    fn a_single_harmonic_is_that_harmonic_at_every_level_that_holds_it() {
        for (k, phase) in [(1usize, 0.0f64), (7, 0.25), (24, 0.1), (200, 0.6)] {
            let mut s = Spectrum::silent();
            s.set(k, 0.5, phase);
            let t = compile(&[s], Normalise::Gain(1.0));
            for (level, &n) in LEN.iter().enumerate() {
                let row = t.row(0, level);
                if k > top_harmonic(level) {
                    assert!(row.iter().all(|&x| x == 0.0), "k {k} level {level}");
                    continue;
                }
                let (a, p) = measured(row, k);
                assert!((a - 0.5).abs() < 1e-7, "k {k} level {level}: amplitude {a}");
                let dp = (p - phase).abs().min(1.0 - (p - phase).abs());
                assert!(dp < 1e-7, "k {k} level {level}: phase {p} vs {phase}");
                // Sample by sample against the closed form.
                for i in (0..n).step_by(37) {
                    let x = core::f64::consts::TAU * (k * i) as f64 / n as f64;
                    let want = 0.5 * math::sin(x + core::f64::consts::TAU * phase);
                    assert!(
                        (f64::from(row[1 + i]) - want).abs() < 1e-7,
                        "k {k} level {level} i {i}"
                    );
                }
            }
        }
    }

    /// A saw (`−2/(πk)`, all harmonics) and a square (`4/(πk)`, odd ones) compiled at gain 1: every harmonic a level
    /// holds is within 1e-6 of the closed form (relative to the fundamental), and the level holds nothing above
    /// its top harmonic (below −150 dB).
    #[test]
    fn saw_and_square_match_their_analytic_spectra() {
        let saw = {
            let mut s = Spectrum::silent();
            for k in 1..=MAX_HARMONIC {
                s.set_coefficients(k, -2.0 / (PI * k as f64), 0.0);
            }
            s
        };
        let square = {
            let mut s = Spectrum::silent();
            for k in (1..=MAX_HARMONIC).step_by(2) {
                s.set_coefficients(k, 4.0 / (PI * k as f64), 0.0);
            }
            s
        };
        let t = compile(&[saw.clone(), square.clone()], Normalise::Gain(1.0));
        let mut worst = 0.0f64;
        for (frame, spec) in [&saw, &square].into_iter().enumerate() {
            for (level, &n) in LEN.iter().enumerate() {
                let row = t.row(frame, level);
                let (mut re, mut im) = (
                    row[1..=n].iter().map(|&v| f64::from(v)).collect::<Vec<_>>(),
                    vec![0.0; n],
                );
                fft(&mut re, &mut im);
                let fund = spec.amplitude(1);
                for k in 1..n / 2 {
                    let got = 2.0 * (re[k] * re[k] + im[k] * im[k]).sqrt() / n as f64;
                    if k <= top_harmonic(level) {
                        let err = (got - spec.amplitude(k)).abs() / fund;
                        worst = worst.max(err);
                        assert!(err < 1e-6, "frame {frame} level {level} k {k}: {got}");
                    } else {
                        assert!(
                            got / fund < 1e-7,
                            "frame {frame} level {level} k {k}: leak {got}"
                        );
                    }
                }
            }
        }
        eprintln!("worst harmonic error relative to the fundamental: {worst:.2e}");
    }

    #[test]
    fn shared_normalisation_keeps_the_frames_levels_relative_to_each_other() {
        let mut quiet = Spectrum::silent();
        quiet.set(1, 0.25, 0.0).set(3, 0.1, 0.0);
        let mut loud = Spectrum::silent();
        loud.set(1, 1.0, 0.0).set(2, 0.5, 0.0);
        let shared = compile(&[quiet.clone(), loud.clone()], Normalise::Shared);
        let per = compile(&[quiet, loud], Normalise::PerFrame);
        assert_eq!(shared.scale(0), shared.scale(1));
        // The loudest frame peaks at 1 either way; the quiet frame keeps its level only when shared.
        let peak = |t: &Frames, f: usize| t.row(f, 0).iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!((peak(&shared, 1) - 1.0).abs() < 1e-6);
        assert!((peak(&per, 0) - 1.0).abs() < 1e-6);
        let (a_q, _) = measured(shared.row(0, 0), 1);
        let (a_l, _) = measured(shared.row(1, 0), 1);
        assert!((a_q / a_l - 0.25).abs() < 1e-6, "{}", a_q / a_l);
        // A cross-fade half way between the two shared frames is the spectrum half way between them.
        let mid: Vec<f32> = shared
            .row(0, 0)
            .iter()
            .zip(shared.row(1, 0))
            .map(|(a, b)| a + (b - a) * 0.5)
            .collect();
        for (k, want) in [(1, 0.625), (2, 0.25), (3, 0.05)] {
            let (a, _) = measured(&mid, k);
            assert!(
                (a / shared.scale(0) - want).abs() < 1e-6,
                "k {k}: {}",
                a / shared.scale(0)
            );
        }
    }

    #[test]
    fn a_silent_frame_is_zero_and_the_cursor_clamps() {
        let mut one = Spectrum::silent();
        one.set(1, 1.0, 0.0);
        let t = compile(
            &[Spectrum::silent(), one, Spectrum::silent()],
            Normalise::PerFrame,
        );
        assert_eq!(t.count(), 3);
        assert!(t.row(0, 0).iter().all(|&x| x == 0.0));
        assert_eq!(t.scale(0), 1.0);
        assert_eq!(t.bytes(), 3 * FRAME_STRIDE * 4);
        // Halfway between frames 0 and 1 is half the sine; past the last frame is the last frame; NaN is frame 0.
        let phase = 0.25;
        assert!((t.cursor(3, 0.5).read(phase) - 0.5).abs() < 1e-6);
        assert_eq!(t.cursor(3, 9.0).read(phase), t.cursor(3, 2.0).read(phase));
        assert_eq!(t.cursor(3, f32::NAN).read(phase), 0.0);
        assert!(t.cursor(LEVELS + 4, 1.0).read(0.999_999_94).is_finite());
    }

    #[test]
    fn spectrum_setters_round_trip() {
        let mut s = Spectrum::silent();
        assert_eq!(s.top(), 0);
        s.set(5, 2.0, 0.25)
            .set(0, 1.0, 0.0)
            .set(MAX_HARMONIC + 1, 1.0, 0.0);
        assert_eq!(s.top(), 5);
        let (sn, cs) = s.coefficients(5);
        assert!(sn.abs() < 1e-15 && (cs - 2.0).abs() < 1e-15);
        assert!((s.amplitude(5) - 2.0).abs() < 1e-15);
        assert_eq!(s.coefficients(0), (0.0, 0.0));
        s.set(5, 3.0, 0.0);
        assert_eq!(s.coefficients(5), (3.0, 0.0), "sine phase is exact");
        s.set_coefficients(256, 0.0, -1.0);
        assert_eq!(s.top(), 256);
    }

    /// A compiled table read by the `wt` voice is as band-limited as the built-in ones (report 02's measure, keys 24
    /// to 105): a 256-harmonic saw stays under −90 dB (measured −93.8 dB at worst, 2026-12-14), like the built-in
    /// tables; a flat 256-harmonic spectrum, the worst case (the top harmonic of every level as loud as the
    /// fundamental, where the 4-point read of 32 samples per cycle is weakest), under −85 dB (measured −88.3 dB).
    #[test]
    fn compiled_tables_are_band_limited_when_played() {
        const SR: f32 = 48_000.0;
        const N: usize = 32;
        let saw = {
            let mut s = Spectrum::silent();
            for k in 1..=MAX_HARMONIC {
                s.set(k, 1.0 / k as f64, 0.0);
            }
            s
        };
        let flat = {
            let mut s = Spectrum::silent();
            for k in 1..=MAX_HARMONIC {
                // Newman phases: a flat spectrum with a low crest factor.
                s.set(
                    k,
                    1.0,
                    ((k - 1) * (k - 1)) as f64 / (2.0 * MAX_HARMONIC as f64),
                );
            }
            s
        };
        let mut worst = f64::NEG_INFINITY;
        for (spec, bound) in [(saw, -90.0), (flat, -85.0)] {
            let frames: Vec<Spectrum> = (0..FRAMES).map(|_| spec.clone()).collect();
            let t = Table::compiled(compile(&frames, Normalise::Shared)).expect("13 frames");
            for key in [24.0f32, 45.0, 57.0, 69.0, 81.0, 93.0, 105.0] {
                let hz = f64::from(440.0 * math::powf(2.0, (key - 69.0) / 12.0));
                let dt = (hz / f64::from(SR)) as f32;
                let seg: Segment<'_, N> = Segment {
                    table: &t,
                    limit: alias_limit(SR),
                    dt: [dt, dt],
                    frame_pos: [6.0, 6.0],
                    warp: Warp::Off,
                    warp_amount: [0.0, 0.0],
                    pm: None,
                    pm_gain: [0.0, 0.0],
                    feedback: [0.0, 0.0],
                };
                let mut v = Voice::new(0.0);
                let mut x = Vec::new();
                let mut out = [0.0; N];
                for _ in 0..(FFT_LEN + 4096) / N {
                    v.render(&seg, &mut out);
                    x.extend_from_slice(&out);
                }
                let a = alias_db(&x, hz, f64::from(SR), &Measure::REPORT_02);
                eprintln!("key {key}: {a:.1} dB");
                worst = worst.max(a);
                assert!(a < bound, "key {key}: {a:.1} dB");
            }
        }
        eprintln!("worst alias {worst:.1} dB");
    }
}
