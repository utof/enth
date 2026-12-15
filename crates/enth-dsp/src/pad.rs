//! `PADsynth` long tables and the voice that plays them (lane PAD, 2026-12-15; the hidden `pad` generator,
//! `docs/dsp/pad.md`).
//!
//! A harmonic profile (24 levels, as `spectrum`'s) becomes one long, perfectly looping table in which every harmonic
//! is spread into a narrow band of frequencies with random phases. Played back at one voice per note, it sounds like
//! many slightly detuned voices (an ensemble, a choir, strings) for the cost of a table read. The algorithm is
//! Nasca Octavian Paul's `PADsynth`, written here from its public-domain description (the Wikibooks pages
//! `ZynAddSubFX/PADsynth/Algorithm` and its C++ implementation page, which release the algorithm and the reference
//! code into the public domain); no code of `ZynAddSubFX`, padthv1, Vital or Surge (all GPL) was read as a source.
//!
//! # The table
//!
//! - **One band per harmonic.** Harmonic `k` of amplitude `a_k` (a profile scaled to `Σ a_k² = 1`,
//!   [`Description::amplitudes`]) is a Gaussian band centred on `k` times the fundamental, `PADsynth`'s profile
//!   `exp(−x²)` with `x = (f − k·f0)/(b/2)`: its bandwidth `b` (the full width between the `1/e` points) is
//!   `b = (2^(width/1200) − 1)·f0·k^scale`, so `width` is the band in cents at the fundamental and `scale` says how
//!   the bands grow with the harmonic number (1: the same number of cents for every harmonic, `PADsynth`'s
//!   recommendation; 0: the same number of hertz). The band is cut where `|x| > `[`CUT`] (−100 dB).
//! - **Unit power per harmonic** (two deviations from the reference, which keeps each band's *area* and adds
//!   overlapping bands' amplitudes): each band's bins are scaled so that their squares sum to 1, and where bands
//!   overlap their powers add, so harmonic `k` keeps the power `a_k²` whatever its width and its neighbours, and a
//!   level means the same in `pad` as in `spectrum`. (The reference makes wider bands quieter, by `1/√width` in
//!   amplitude, and its overlaps louder.)
//! - **Random phases, seeded.** Every bin gets the phase `2π·u`, `u` a hash of the seed, the zone's bin layout and
//!   the bin number ([`crate::util::rng::derive`]): the same bin has the same phase in every table of a zone.
//! - **One inverse FFT** of the positive-frequency spectrum ([`crate::spectral::fft`], `f64`, the pinned `libm`'s
//!   twiddles) gives the analytic signal: its real part is the table `L` and its imaginary part `H`, the same signal
//!   with every component a quarter turn later. `L` and `H` are stored side by side as `f32`, scaled so a unit-power
//!   profile plays at an RMS of 0.5 ([`GAIN`]).
//! - **Length** [`LEN`] = 2^18 samples (1 MB per channel), a whole number of fundamental periods, so it loops
//!   perfectly.
//!
//! # Zones (the band limit)
//!
//! A table read faster plays every band higher, so one table cannot serve every note without aliasing. As with
//! `wt`'s mip levels, zone `z` holds the harmonics up to `h >> z` (`h` the highest harmonic that sounds; 24, 12, 6,
//! 3, 1 at most: [`MAX_ZONES`]). Its **top** `T` is the upper edge of its highest band in fundamentals, and its
//! fundamental sits on bin `F`, the largest power of two that leaves at least [`MIN_CYCLE`] samples per cycle of the
//! top: `F·T·10 ≤ 2^18`. A note at `f0` Hz plays the richest zone whose top stays under the ceiling,
//! `f0·T ≤ min(alias_limit·fs, 28 kHz)`, and goes back to a richer zone only a semitone below that zone's limit (so
//! a vibrato on a boundary does not flicker between two zones); the change cross-fades over one segment at equal
//! power (the zones' textures are unrelated noise). Each zone loops for `F/f0` seconds: at least
//! `2^18/(10·28 kHz)` = 0.94 s at the top note of a zone, twice that at its bottom; zone 0 serves every lower note
//! with longer loops (5 s at C4 for 24 harmonics). `F` being a power of two keeps the bins (and so the texture) the
//! same through most edits of the levels and the width.
//!
//! # The read
//!
//! A fixed-point position (32 fraction bits; the increment ramped per sample in integers, so no drift), a 6-point
//! Lagrange interpolation (its images are −82 dB under a full-level component at 10 samples per cycle; a 4-point
//! Hermite would leave −57 dB), and two products per table: `L` for the left channel and, when the right is
//! spread, `H`.
//!
//! # Morph
//!
//! Three tables per zone share the phases: `A`, `B` and the equal-power half-way table `M` (per bin
//! `√((α² + β²)/2)`). The voice plays `p·A + q·B + s·M` with
//! `s = (√(1 − m) + √m − 1)/(√2 − 1)`, `p = √(1 − m) − s/√2`, `q = √m − s/√2` ([`morph_weights`]). The same phase in
//! every table makes this an exact per-bin blend, and the weights make it the equal-power law of `spectrum`,
//! `√((1 − m)·α² + m·β²)`, for every bin that is only in A, only in B, or equal in both, and at `m` = ½ for every
//! bin; between those the level of the whole tone stays within about a tenth of a dB (the tests). Two tables and a
//! linear blend would dip 3 dB on harmonics that are in one profile only (1.1 dB for the choir case).
//!
//! # Stereo
//!
//! The right channel is `cos θ·L + sin θ·H` with `θ = spread·90°`: its correlation with the left is exactly
//! `cos θ` over the loop, every component keeps its level, and the mono sum never combs.
//!
//! # Cost and memory
//!
//! Building runs at plan-compile time (it allocates), never on the audio thread: one 2^18-point complex FFT per
//! table (about 6 ms in a release build) plus the bands. A zone has one table (A = B), two or three; a table is
//! 2 MB (`L` and `H`). At most [`MAX_ZONES`] × 3 tables, 30 MB, per bank. Tables are shared through a per-thread
//! cache of weak handles ([`Bank::new`]): the same settings in a later plan compile (or a second module) reuse the
//! tables while any plan holds them, and an edit of one profile rebuilds only the tables that depend on it.

use core::f64::consts::{FRAC_1_SQRT_2, PI};
use std::cell::RefCell;
use std::sync::{Arc, OnceLock, Weak};

use crate::spectral::fft::Fft;
use crate::spectral::morph::{Description, HARMONICS};
use crate::util::math;
use crate::util::rng::derive;
use crate::wavetable::fingerprint_of;

#[cfg(test)]
mod tests;

/// `log2` of the table length.
pub const LEN_LOG2: u32 = 18;
/// Samples per table: 2^18 (5.5 s at 48 kHz).
pub const LEN: usize = 1 << LEN_LOG2;
/// The fewest table samples per cycle of a zone's top band edge (the 6-point read's images are −82 dB there).
pub const MIN_CYCLE: f64 = 10.0;
/// Where a band is cut, in units of its half-width: `exp(−CUT²)` is −100 dB.
pub const CUT: f64 = 3.4;
/// The highest frequency a zone's top band edge may reach at any sample rate, Hz.
pub const CEILING_HZ: f32 = 28_000.0;
/// Zones at most: 24 harmonics, then 12, 6, 3 and 1.
pub const MAX_ZONES: usize = 5;
/// The gain that gives a unit-power profile an RMS of 0.5 (`L = Σ α·cos`, whose mean square is `Σ α²/2`).
pub const GAIN: f64 = FRAC_1_SQRT_2;

/// Interpolation taps.
const TAPS: usize = 6;
/// Taps before the read position.
const BEFORE: usize = 2;
/// Samples stored per table: 2 before the loop's start, the loop, 3 after.
const ROW: usize = LEN + TAPS - 1;
/// The position's fraction bits.
const FRAC_BITS: u32 = 32;
/// Position mask: `LEN` samples of `2^FRAC_BITS` steps.
const POS_MASK: u64 = (1u64 << (LEN_LOG2 + FRAC_BITS)) - 1;
/// `2^−32`, exact in `f32`.
const FRAC_SCALE: f32 = 1.0 / (1u64 << FRAC_BITS) as f32;
/// A semitone up, the hysteresis of a move back to a richer zone.
const SEMITONE: f32 = 1.059_463_1;
/// "No zone yet" (a voice that has not rendered).
pub const NO_ZONE: u8 = u8::MAX;
/// The stream the bin phases are drawn from, so they do not share a stream with anything seeded alike.
const PHASE_STREAM: u64 = 0x5041_4453_594e_5448; // "PADSYNTH"

/// The settings a bank is built from: the two profiles after the macros, the band law and the seed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// Profile A's harmonic amplitudes, harmonic 1 first, scaled to `Σ a² = 1` (or all 0: silent).
    pub a: [f64; HARMONICS],
    /// Profile B's.
    pub b: [f64; HARMONICS],
    /// The band's width at the fundamental, cents (≥ 0).
    pub width: f64,
    /// How the width grows with the harmonic number: `b_k = b_1·k^scale` in hertz (≥ 0).
    pub scale: f64,
    /// The phases' seed.
    pub seed: u32,
}

impl Settings {
    /// The settings of a description (its profiles after the macros, [`Description::amplitudes`]) and a band law.
    #[must_use]
    pub fn new(d: &Description, width: f64, scale: f64, seed: u32) -> Self {
        let (a, b) = d.amplitudes();
        Self {
            a,
            b,
            width: width.max(0.0),
            scale: scale.max(0.0),
            seed,
        }
    }

    /// Whether harmonic `k` (1-based) sounds in either profile.
    fn on(&self, k: usize) -> bool {
        self.a[k - 1] != 0.0 || self.b[k - 1] != 0.0
    }

    /// The highest harmonic that sounds in either profile (0: both silent).
    #[must_use]
    pub fn top_harmonic(&self) -> usize {
        (1..=HARMONICS).rev().find(|&k| self.on(k)).unwrap_or(0)
    }

    /// Harmonic `k`'s band width (between the `1/e` points) in fundamentals: `(2^(width/1200) − 1)·k^scale`.
    #[must_use]
    pub fn band_width(&self, k: usize) -> f64 {
        let w = math::exp2(self.width / 1200.0) - 1.0;
        if self.scale == 0.0 {
            w
        } else {
            w * math::pow(k as f64, self.scale)
        }
    }

    /// The upper edge of harmonic `k`'s band in fundamentals: `k + CUT·width/2`.
    #[must_use]
    pub fn band_top(&self, k: usize) -> f64 {
        k as f64 + CUT * 0.5 * self.band_width(k)
    }
}

/// Where a zone's tables sit: its harmonics, its fundamental's bin and its top band edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoneLayout {
    /// The highest harmonic the zone holds (`h >> z`).
    pub harmonics: usize,
    /// The fundamental's bin `F`: the table holds `F` periods.
    pub cycles: usize,
    /// The zone's top band edge in fundamentals (the highest edge among its harmonics that sound; the harmonic count
    /// for a silent zone).
    pub top: f64,
}

/// The zones of `s` (empty when both profiles are silent).
#[must_use]
pub fn layout(s: &Settings) -> Vec<ZoneLayout> {
    let h = s.top_harmonic();
    let mut zones = Vec::with_capacity(MAX_ZONES);
    let mut z = 0;
    while h >> z > 0 && zones.len() < MAX_ZONES {
        let harmonics = h >> z;
        let top = (1..=harmonics)
            .filter(|&k| s.on(k))
            .map(|k| s.band_top(k))
            .fold(0.0f64, f64::max);
        let top = if top > 0.0 { top } else { harmonics as f64 };
        // The largest power of two with F·top·MIN_CYCLE ≤ LEN.
        let mut cycles = LEN / 4;
        while cycles > 1 && cycles as f64 * top * MIN_CYCLE > LEN as f64 {
            cycles /= 2;
        }
        zones.push(ZoneLayout {
            harmonics,
            cycles,
            top,
        });
        z += 1;
    }
    zones
}

/// The phase of bin `i` of a zone whose fundamental sits on bin `cycles`, in radians.
fn phase(seed: u32, cycles: usize, i: usize) -> f64 {
    let u = derive(
        derive(PHASE_STREAM ^ u64::from(seed), cycles as u64),
        i as u64,
    );
    2.0 * PI * ((u >> 11) as f64 / 9_007_199_254_740_992.0)
}

/// One table: [`LEN`] samples of `L` and `H` side by side (`L0, H0, L1, H1, …`), with 2 samples of the loop's end
/// before its start and 3 of its start after its end.
pub struct Table {
    data: Box<[f32]>,
}

impl core::fmt::Debug for Table {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Table")
            .field("fingerprint", &self.fingerprint())
            .finish()
    }
}

impl Table {
    /// The table of a spectrum given per bin (`amp[i]` for bins `0 .. LEN/2`, with the bin phases `cos`/`sin`):
    /// the analytic signal `Σ GAIN·amp_i·e^(i(2π·i·n/LEN + φ_i))`, real part `L`, imaginary part `H`.
    fn build(fft: &Fft, amp: &[f64], cos: &[f64], sin: &[f64], lo: usize, hi: usize) -> Self {
        let mut re = vec![0.0f64; LEN];
        let mut im = vec![0.0f64; LEN];
        for i in lo..=hi {
            let a = amp[i];
            if a != 0.0 {
                re[i] = GAIN * a * cos[i];
                im[i] = GAIN * a * sin[i];
            }
        }
        fft.inverse(&mut re, &mut im);
        let mut data = vec![0.0f32; 2 * ROW];
        for (j, pair) in data.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let n = (j + LEN - BEFORE) % LEN;
            pair[0] = re[n] as f32;
            pair[1] = im[n] as f32;
        }
        Self {
            data: data.into_boxed_slice(),
        }
    }

    /// Sample `n` of the loop: `(L, H)`.
    #[must_use]
    pub fn sample(&self, n: usize) -> (f32, f32) {
        let j = 2 * ((n % LEN) + BEFORE);
        (self.data[j], self.data[j + 1])
    }

    /// The `L` samples of the loop, in order (a copy, for tests and measurements).
    #[must_use]
    pub fn left(&self) -> Vec<f32> {
        (0..LEN).map(|n| self.sample(n).0).collect()
    }

    /// The `H` samples of the loop.
    #[must_use]
    pub fn quadrature(&self) -> Vec<f32> {
        (0..LEN).map(|n| self.sample(n).1).collect()
    }

    /// Bytes of sample data.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.data.len() * core::mem::size_of::<f32>()
    }

    /// FNV-1a over every stored float.
    #[must_use]
    pub fn fingerprint(&self) -> u64 {
        fingerprint_of(&self.data)
    }
}

/// What a zone's table holds: one profile, or the equal-power half-way table of two.
#[derive(Clone, Debug, PartialEq)]
enum Content {
    One([u64; HARMONICS]),
    Mid([u64; HARMONICS], [u64; HARMONICS]),
}

/// Everything a table depends on (bit patterns, so equal keys build equal tables).
#[derive(Clone, Debug, PartialEq)]
struct Key {
    cycles: usize,
    width: u64,
    scale: u64,
    seed: u32,
    content: Content,
}

thread_local! {
    /// The tables built on this thread that some plan still holds: a memo of a pure function, so a hit gives the same
    /// bits as a build. Weak handles, so the cache never keeps a table alive; dead entries go at the next insert.
    /// Per thread because core crates take no lock; plans compile on one thread (the session's or the renderer's),
    /// and the audio thread never builds.
    static CACHE: RefCell<Vec<(Key, Weak<Table>)>> = const { RefCell::new(Vec::new()) };
}

fn cached(key: &Key) -> Option<Arc<Table>> {
    CACHE.with(|c| {
        c.borrow()
            .iter()
            .find(|(k, _)| k == key)
            .and_then(|(_, w)| w.upgrade())
    })
}

fn remember(key: Key, table: &Arc<Table>) {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        c.retain(|(_, w)| w.strong_count() > 0);
        c.push((key, Arc::downgrade(table)));
    });
}

/// The process-wide FFT of [`LEN`] points (its twiddles cost 4 ms to build, once).
fn fft() -> &'static Fft {
    static FFT: OnceLock<Fft> = OnceLock::new();
    FFT.get_or_init(|| Fft::new(LEN_LOG2))
}

/// One zone: its layout and its tables.
#[derive(Clone, Debug)]
pub struct Zone {
    layout: ZoneLayout,
    a: Option<Arc<Table>>,
    b: Option<Arc<Table>>,
    mid: Option<Arc<Table>>,
}

impl Zone {
    /// The zone's layout.
    #[must_use]
    pub fn layout(&self) -> &ZoneLayout {
        &self.layout
    }

    /// Profile A's table (`None` when A has no harmonic in this zone).
    #[must_use]
    pub fn a(&self) -> Option<&Table> {
        self.a.as_deref()
    }

    /// Profile B's table: the same table as A's when the two profiles agree in this zone.
    #[must_use]
    pub fn b(&self) -> Option<&Table> {
        self.b.as_deref()
    }

    /// The half-way table (`None` unless both profiles sound here and differ).
    #[must_use]
    pub fn mid(&self) -> Option<&Table> {
        self.mid.as_deref()
    }

    /// Whether A and B are one table here (the morph changes nothing in this zone).
    #[must_use]
    pub fn same(&self) -> bool {
        match (&self.a, &self.b) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

/// A module's tables: one [`Zone`] per band limit, richest first.
#[derive(Clone, Debug)]
pub struct Bank {
    zones: Vec<Zone>,
    texture: u64,
}

impl Bank {
    /// The bank of `s`, sharing every table this thread already built for the same settings and some plan still holds
    /// (see the [module docs](self)). Allocates; runs at plan compile.
    #[must_use]
    pub fn new(s: &Settings) -> Self {
        Self::build(s, true)
    }

    /// [`Bank::new`] without the cache: every table built afresh (tests and timings).
    #[must_use]
    pub fn uncached(s: &Settings) -> Self {
        Self::build(s, false)
    }

    fn build(s: &Settings, cache: bool) -> Self {
        let layouts = layout(s);
        let mut texture = derive(PHASE_STREAM, u64::from(s.seed));
        for l in &layouts {
            texture = derive(texture, l.cycles as u64);
        }
        let zones = layouts.iter().map(|l| zone(s, l, cache)).collect();
        Self { zones, texture }
    }

    /// The zones, richest first.
    #[must_use]
    pub fn zones(&self) -> &[Zone] {
        &self.zones
    }

    /// Whether nothing sounds.
    #[must_use]
    pub fn is_silent(&self) -> bool {
        self.zones.iter().all(|z| z.a.is_none() && z.b.is_none())
    }

    /// A key of the bins and phases: two banks with the same texture have the same bin layout and phases in every
    /// zone, so a voice moving from one to the other continues smoothly; a different texture is a different noise.
    #[must_use]
    pub fn texture(&self) -> u64 {
        self.texture
    }

    /// The distinct tables.
    #[must_use]
    pub fn tables(&self) -> Vec<&Table> {
        let mut out: Vec<&Arc<Table>> = Vec::new();
        for z in &self.zones {
            for t in [&z.a, &z.b, &z.mid].into_iter().flatten() {
                if !out.iter().any(|o| Arc::ptr_eq(o, t)) {
                    out.push(t);
                }
            }
        }
        out.into_iter().map(|t| &**t).collect()
    }

    /// Bytes of sample data in the distinct tables.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.tables().iter().map(|t| t.bytes()).sum()
    }

    /// FNV-1a over every zone's tables in order (A, B, half-way; a missing one counts as nothing).
    #[must_use]
    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for z in &self.zones {
            for t in [&z.a, &z.b, &z.mid] {
                h = derive(h, t.as_ref().map_or(0, |t| t.fingerprint()));
            }
        }
        h
    }

    /// The zone for a note whose highest frequency in this segment is `hz`, given the voice's current zone
    /// (`NO_ZONE` for a voice that has not rendered): the richest zone whose top stays at or under `ceiling`; a move
    /// back to a richer zone waits until it fits with a semitone to spare.
    #[must_use]
    pub fn choose(&self, hz: f32, ceiling: f32, current: u8) -> u8 {
        let n = self.zones.len();
        if n == 0 {
            return NO_ZONE;
        }
        let fits = |z: usize, margin: f32| hz * margin * self.zones[z].layout.top as f32 <= ceiling;
        let richest = |margin: f32| (0..n).find(|&z| fits(z, margin)).unwrap_or(n - 1);
        let c = usize::from(current);
        if current == NO_ZONE || c >= n || !fits(c, 1.0) {
            return richest(1.0) as u8;
        }
        let r = richest(SEMITONE);
        if r < c { r as u8 } else { current }
    }
}

/// Build (or find) one zone's tables.
fn zone(s: &Settings, l: &ZoneLayout, cache: bool) -> Zone {
    let h = l.harmonics;
    let bits = |p: &[f64; HARMONICS]| -> [u64; HARMONICS] {
        core::array::from_fn(|i| if i < h { p[i].to_bits() } else { 0 })
    };
    let (ab, bb) = (bits(&s.a), bits(&s.b));
    let a_on = s.a[..h].iter().any(|&x| x != 0.0);
    let b_on = s.b[..h].iter().any(|&x| x != 0.0);
    let same = ab == bb;
    let key = |content: Content| Key {
        cycles: l.cycles,
        width: s.width.to_bits(),
        scale: s.scale.to_bits(),
        seed: s.seed,
        content,
    };
    let want_a = a_on.then(|| key(Content::One(ab)));
    let want_b = (b_on && !same).then(|| key(Content::One(bb)));
    let want_mid = (a_on && b_on && !same).then(|| key(Content::Mid(ab, bb)));

    let found = |k: &Option<Key>| -> Option<Arc<Table>> {
        if cache {
            k.as_ref().and_then(cached)
        } else {
            None
        }
    };
    let (mut a, mut b, mut mid) = (found(&want_a), found(&want_b), found(&want_mid));
    let missing = (want_a.is_some() && a.is_none())
        || (want_b.is_some() && b.is_none())
        || (want_mid.is_some() && mid.is_none());
    if missing {
        let spec = Spectra::new(s, l);
        let make = |slot: &mut Option<Arc<Table>>, k: &Option<Key>, amp: &[f64]| {
            if let (None, Some(k)) = (&slot, k) {
                let t = Arc::new(Table::build(
                    fft(),
                    amp,
                    &spec.cos,
                    &spec.sin,
                    spec.lo,
                    spec.hi,
                ));
                if cache {
                    remember(k.clone(), &t);
                }
                *slot = Some(t);
            }
        };
        make(&mut a, &want_a, &spec.alpha);
        make(&mut b, &want_b, &spec.beta);
        if want_mid.is_some() && mid.is_none() {
            let m: Vec<f64> = spec
                .alpha
                .iter()
                .zip(&spec.beta)
                .map(|(&x, &y)| f64::midpoint(x * x, y * y).sqrt())
                .collect();
            make(&mut mid, &want_mid, &m);
        }
    }
    if same {
        b.clone_from(&a);
    }
    Zone {
        layout: *l,
        a,
        b,
        mid,
    }
}

/// One zone's spectra per bin (`0 .. LEN/2`): A's and B's amplitudes and the bins' phases, over `lo ..= hi`.
struct Spectra {
    alpha: Vec<f64>,
    beta: Vec<f64>,
    cos: Vec<f64>,
    sin: Vec<f64>,
    lo: usize,
    hi: usize,
}

impl Spectra {
    fn new(s: &Settings, l: &ZoneLayout) -> Self {
        let half = LEN / 2;
        let mut alpha = vec![0.0f64; half];
        let mut beta = vec![0.0f64; half];
        let (mut lo, mut hi) = (half, 0);
        let f = l.cycles as f64;
        let mut g = Vec::new();
        for k in 1..=l.harmonics {
            let (ak, bk) = (s.a[k - 1], s.b[k - 1]);
            if ak == 0.0 && bk == 0.0 {
                continue;
            }
            let (first, last) = band(k, f, s.band_width(k) * f * 0.5, &mut g);
            // Overlapping bands add their powers (as two independent noises would), so a harmonic's power never
            // depends on its neighbours or the width.
            for (i, &gi) in (first..=last).zip(&g) {
                alpha[i] += (ak * gi) * (ak * gi);
                beta[i] += (bk * gi) * (bk * gi);
            }
            lo = lo.min(first);
            hi = hi.max(last);
        }
        for v in alpha.iter_mut().chain(beta.iter_mut()) {
            *v = v.sqrt();
        }
        let mut cos = vec![0.0f64; half];
        let mut sin = vec![0.0f64; half];
        if lo <= hi {
            for i in lo..=hi {
                if alpha[i] != 0.0 || beta[i] != 0.0 {
                    let p = phase(s.seed, l.cycles, i);
                    cos[i] = math::cos(p);
                    sin[i] = math::sin(p);
                }
            }
        } else {
            (lo, hi) = (1, 0);
        }
        Self {
            alpha,
            beta,
            cos,
            sin,
            lo,
            hi,
        }
    }
}

/// Harmonic `k`'s band on a zone whose fundamental is bin `f`, half-width `hb` bins: the bins `first ..= last` and
/// their weights in `g` (Gaussian, `Σ g² = 1`). A band narrower than a millionth of a bin is its centre bin alone.
fn band(k: usize, f: f64, hb: f64, g: &mut Vec<f64>) -> (usize, usize) {
    let centre = k as f64 * f;
    g.clear();
    let top = (LEN / 2 - 1) as f64;
    if hb < 1e-6 {
        g.push(1.0);
        let c = centre.min(top) as usize;
        return (c, c);
    }
    let first = (centre - CUT * hb).ceil().max(1.0) as usize;
    let last = (centre + CUT * hb).floor().min(top) as usize;
    let mut power = 0.0;
    for i in first..=last {
        let x = (i as f64 - centre) / hb;
        let v = math::exp(-x * x);
        power += v * v;
        g.push(v);
    }
    let scale = 1.0 / power.sqrt();
    for v in g.iter_mut() {
        *v *= scale;
    }
    (first, last)
}

/// The morph's table weights `(p, q, s)` for A, B and the half-way table at `m` in `[0, 1]` (see the
/// [module docs](self)): `(1, 0, 0)` at 0, `(0, 1, 0)` at 1.
#[inline]
#[must_use]
pub fn morph_weights(m: f32) -> (f32, f32, f32) {
    const K: f32 = 2.414_213_6; // 1/(√2 − 1)
    const R: f32 = core::f32::consts::FRAC_1_SQRT_2;
    let m = m.clamp(0.0, 1.0);
    let sa = (1.0 - m).sqrt();
    let sb = m.sqrt();
    let s = (sa + sb - 1.0) * K;
    (sa - s * R, sb - s * R, s)
}

/// Linear ramp weights for a block of `N` frames: `(i + 1) / N` (the engine's `RAMP` for `N` = 32).
struct Ramp<const N: usize>;

impl<const N: usize> Ramp<N> {
    const W: [f32; N] = {
        let mut r = [0.0; N];
        let mut i = 0;
        while i < N {
            r[i] = (i + 1) as f32 / N as f32;
            i += 1;
        }
        r
    };
}

/// The 6-point Lagrange weights for the fraction `t` in `[0, 1)` between the taps at offsets 0 and 1 (taps at
/// −2 … 3): `w_j = Π_{m≠j} (t − m)/(j − m)`.
#[inline(always)]
fn lagrange6(t: f32) -> [f32; TAPS] {
    let (dm2, dm1, d0, d1, d2, d3) = (t + 2.0, t + 1.0, t, t - 1.0, t - 2.0, t - 3.0);
    let p1 = dm2 * dm1;
    let p2 = p1 * d0;
    let p3 = p2 * d1;
    let p4 = p3 * d2;
    let s4 = d2 * d3;
    let s3 = d1 * s4;
    let s2 = d0 * s3;
    let s1 = dm1 * s2;
    [
        s1 * (-1.0 / 120.0),
        dm2 * s2 * (1.0 / 24.0),
        p1 * s3 * (-1.0 / 12.0),
        p2 * s4 * (1.0 / 12.0),
        p3 * d3 * (-1.0 / 24.0),
        p4 * (1.0 / 120.0),
    ]
}

/// The position for a start at `fraction` of the loop (`0 ..= 1`).
#[must_use]
pub fn position(fraction: f64) -> u64 {
    let f = fraction.clamp(0.0, 1.0);
    ((f * (POS_MASK as f64 + 1.0)) as u64) & POS_MASK
}

/// A position anywhere in the loop from 64 random bits.
#[must_use]
pub fn random_position(bits: u64) -> u64 {
    bits & POS_MASK
}

/// What a segment renders with. Ramped values are `[start, end]`; the per-sample value is
/// `start + (end − start)·(i + 1)/N`.
#[derive(Clone, Copy, Debug)]
pub struct Segment<'a> {
    /// The tables.
    pub bank: &'a Bank,
    /// Frames per second.
    pub sample_rate: f32,
    /// The highest frequency a zone's top band may reach ([`ceiling`] of the sample rate), Hz.
    pub ceiling: f32,
    /// The note's frequency, Hz (already clamped by the caller).
    pub hz: [f32; 2],
    /// The morph, `0 ..= 1`.
    pub morph: [f32; 2],
    /// The stereo spread, `0 ..= 1` (90° at 1).
    pub spread: [f32; 2],
}

/// The ceiling of a sample rate: `min(alias_limit·fs, 28 kHz)` ([`crate::wavetable::alias_limit`]).
#[must_use]
pub fn ceiling(sample_rate: f32) -> f32 {
    (crate::wavetable::alias_limit(sample_rate) * sample_rate).min(CEILING_HZ)
}

/// One voice: its read position and its zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Voice {
    pos: u64,
    zone: u8,
}

impl Voice {
    /// A voice that starts at `pos` ([`position`], [`random_position`]); its zone is chosen on its first segment.
    #[must_use]
    pub fn new(pos: u64) -> Self {
        Self {
            pos: pos & POS_MASK,
            zone: NO_ZONE,
        }
    }

    /// The read position (fixed point, 32 fraction bits).
    #[must_use]
    pub fn pos(&self) -> u64 {
        self.pos
    }

    /// The zone the voice plays ([`NO_ZONE`] before its first segment).
    #[must_use]
    pub fn zone(&self) -> u8 {
        self.zone
    }

    /// Forget the zone (the bank changed): the next segment picks one without a cross-fade.
    pub fn forget_zone(&mut self) {
        self.zone = NO_ZONE;
    }

    /// Render one segment: the left channel into `left`, and, when `right` is given, the right channel
    /// (`cos θ·L + sin θ·H`; equal to the left, bit for bit, while the spread is 0).
    pub fn render<const N: usize>(
        &mut self,
        s: &Segment<'_>,
        left: &mut [f32; N],
        mut right: Option<&mut [f32; N]>,
    ) {
        let zones = s.bank.zones();
        if zones.is_empty() {
            left.fill(0.0);
            if let Some(r) = right.as_deref_mut() {
                r.fill(0.0);
            }
            return;
        }
        let hz_max = s.hz[0].max(s.hz[1]);
        let current = if usize::from(self.zone) < zones.len() {
            self.zone
        } else {
            NO_ZONE
        };
        let next = s.bank.choose(hz_max, s.ceiling, current);
        // A change of zone cross-fades over this segment: the old zone plays on from the same position.
        let fading = current != NO_ZONE && next != current;
        let start = self.pos;
        self.zone = next;

        // The morph per sample.
        let mut m = [s.morph[1]; N];
        if s.morph[0] != s.morph[1] {
            let (m0, dm) = (s.morph[0], s.morph[1] - s.morph[0]);
            for (mi, r) in m.iter_mut().zip(Ramp::<N>::W) {
                *mi = m0 + dm * r;
            }
        }
        let spread = right.is_some() && (s.spread[0] != 0.0 || s.spread[1] != 0.0);

        let mut l = [0.0f32; N];
        let mut h = [0.0f32; N];
        let z = &zones[usize::from(self.zone)];
        self.pos = read(s, z, start, &m, spread, &mut l, &mut h);
        if fading {
            let old = &zones[usize::from(current)];
            let mut lo = [0.0f32; N];
            let mut ho = [0.0f32; N];
            read(s, old, start, &m, spread, &mut lo, &mut ho);
            // Equal power: the two zones are unrelated noise.
            for i in 0..N {
                let r = Ramp::<N>::W[i];
                let (gi, go) = (r.sqrt(), (1.0 - r).sqrt());
                l[i] = lo[i] * go + l[i] * gi;
                h[i] = ho[i] * go + h[i] * gi;
            }
        }
        *left = l;
        if let Some(r) = right {
            if spread {
                let half_pi = core::f32::consts::FRAC_PI_2;
                let (t0, t1) = (s.spread[0] * half_pi, s.spread[1] * half_pi);
                let (c0, s0) = (math::cosf(t0), math::sinf(t0));
                let (c1, s1) = if t1.to_bits() == t0.to_bits() {
                    (c0, s0)
                } else {
                    (math::cosf(t1), math::sinf(t1))
                };
                let (dc, ds) = (c1 - c0, s1 - s0);
                for i in 0..N {
                    let w = Ramp::<N>::W[i];
                    r[i] = (c0 + dc * w) * l[i] + (s0 + ds * w) * h[i];
                }
            } else {
                *r = l;
            }
        }
    }
}

/// The fixed-point increment (table samples per output sample, 32 fraction bits) of `hz` on a zone with `cycles`.
#[inline]
fn increment(hz: f32, cycles: usize, sample_rate: f32) -> u64 {
    let per_cycle = (LEN / cycles) as f64;
    let inc = f64::from(hz.max(0.0)) * per_cycle / f64::from(sample_rate);
    (inc * 4_294_967_296.0) as u64
}

/// Read one zone for a segment from `pos` with the morph `m` per sample: the weighted tables' `L` into `l` and, with
/// `spread`, their `H` into `h`. Returns the position after the segment.
fn read<const N: usize>(
    s: &Segment<'_>,
    z: &Zone,
    mut pos: u64,
    m: &[f32; N],
    spread: bool,
    l: &mut [f32; N],
    h: &mut [f32; N],
) -> u64 {
    let cycles = z.layout.cycles;
    let inc0 = increment(s.hz[0], cycles, s.sample_rate);
    let inc1 = increment(s.hz[1], cycles, s.sample_rate);
    let d = inc1 as i64 - inc0 as i64;
    // The tables that play and their weights: one table at 1 where A and B agree; A, B and the half-way table at the
    // morph's weights; a profile alone (the other silent in this zone) at its equal-power weight, √(1 − m) or √m.
    let mut tables: [Option<&Table>; 3] = [None; 3];
    let mut weights = [[0.0f32; N]; 3];
    if z.same() {
        tables[0] = z.a.as_deref();
        weights[0] = [1.0; N];
    } else {
        match (z.a.as_deref(), z.b.as_deref(), z.mid.as_deref()) {
            (Some(a), Some(b), Some(mid)) => {
                tables = [Some(a), Some(b), Some(mid)];
                for i in 0..N {
                    let (p, q, r) = morph_weights(m[i]);
                    weights[0][i] = p;
                    weights[1][i] = q;
                    weights[2][i] = r;
                }
            }
            (Some(a), None, _) => {
                tables[0] = Some(a);
                for i in 0..N {
                    weights[0][i] = (1.0 - m[i].clamp(0.0, 1.0)).sqrt();
                }
            }
            (None, Some(b), _) => {
                tables[1] = Some(b);
                for i in 0..N {
                    weights[1][i] = m[i].clamp(0.0, 1.0).sqrt();
                }
            }
            _ => {}
        }
    }
    for i in 0..N {
        let idx = (pos >> FRAC_BITS) as usize;
        let t = (pos as u32) as f32 * FRAC_SCALE;
        let c = lagrange6(t);
        let base = 2 * idx;
        let (mut sl, mut sh) = (0.0f32, 0.0f32);
        for (table, w) in tables.iter().zip(&weights) {
            let (Some(table), g) = (table, w[i]) else {
                continue;
            };
            if g == 0.0 {
                continue;
            }
            let d6 = &table.data[base..base + 2 * TAPS];
            let tl = c[0] * d6[0]
                + c[1] * d6[2]
                + c[2] * d6[4]
                + c[3] * d6[6]
                + c[4] * d6[8]
                + c[5] * d6[10];
            sl += g * tl;
            if spread {
                let th = c[0] * d6[1]
                    + c[1] * d6[3]
                    + c[2] * d6[5]
                    + c[3] * d6[7]
                    + c[4] * d6[9]
                    + c[5] * d6[11];
                sh += g * th;
            }
        }
        l[i] = sl;
        h[i] = sh;
        let inc = (inc0 as i64 + d * (i as i64 + 1) / N as i64) as u64;
        pos = (pos + inc) & POS_MASK;
    }
    pos
}
