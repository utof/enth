//! The windows a gesture fit judges: where each sits, the window metric, and the few descriptors the loss report
//! speaks in.
//!
//! - **The window metric** ([`WINDOW_METRIC`], `window-logmel-l1/1`): the mean absolute difference of natural-log mel
//!   spectra at FFT 2048, 1024 and 512 (hop n/2, 64 bands, 30 Hz to 16 kHz), averaged over the three resolutions:
//!   metric v1's spectra ([`enth_analysis::distance::logmel_l1`]) **without** its loudness normalisation, on the
//!   window's samples only, and with every cell floored [`RANGE_DB`] below the target window's loudest cell at that
//!   resolution. A window is short (0.12 s by default), too short for an integrated loudness, and a level change
//!   inside a phrase (a breath that grows) is part of what is fitted, so both sides keep their level. The floor is
//!   what keeps the log honest: without it a breath fading to nothing (−90 dB against −140 dB in the empty bands)
//!   outweighed every audible difference. Two silent windows are 0 apart; one silent window is [`SILENT`] from
//!   anything else.
//! - **Descriptors** ([`WindowDesc`]): the level, the spectral centroid, the levels of the first [`HARMONICS`]
//!   harmonics of the note that sounds there and the level between them (noise, breath). They are what the loss
//!   report names ("harmonic 4 is 1.8 dB further from the target"); the fit itself uses the metric only.

use std::sync::Arc;

use enth_analysis::distance::SILENT;
use enth_analysis::features::{FeatureCfg, FeatureExtractor, Features};
use enth_analysis::fft::{FftPath, FftPlanner, RealFft, hann};
use enth_render::{Performance, RenderSpec, Renderer, render};

/// Stable id of the window metric. A change to its definition gets a new id.
pub const WINDOW_METRIC: &str = "window-logmel-l1/1";

/// The range the window metric hears below the target window's loudest mel cell, dB.
pub const RANGE_DB: f64 = 60.0;

/// How far a harmonic must stand above the level between the harmonics to count as heard, dB (a noise's largest
/// bin near a harmonic reads a few dB above the noise's mean).
pub const HEARD_DB: f64 = 10.0;

/// The harmonics [`WindowDesc`] measures.
pub const HARMONICS: usize = 8;

/// The floor of every level in dB (a silent window reads this).
pub const FLOOR_DB: f64 = -120.0;

/// The distance of a candidate that could not be rendered (above every real distance and [`SILENT`]).
pub const FAILED: f64 = 1.0e4;

/// Where a window sits in the phrase, in frames: `start..end` of the render (and of the target).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    /// The first frame.
    pub start: usize,
    /// One past the last frame.
    pub end: usize,
}

impl Span {
    /// The window of `len` frames centred on `time_s`, moved inside `0..total` (a moment near an edge gets a window
    /// that starts or ends there). `len` is at least 1 and at most `total`.
    #[must_use]
    pub fn around(time_s: f64, len: usize, total: usize, sample_rate: u32) -> Span {
        let len = len.clamp(1, total.max(1));
        let centre = (time_s * f64::from(sample_rate)).round().max(0.0) as usize;
        let start = centre
            .saturating_sub(len / 2)
            .min(total.saturating_sub(len));
        Span {
            start,
            end: start + len,
        }
    }

    /// Its length in frames.
    #[must_use]
    pub fn len(&self) -> usize {
        self.end - self.start
    }

    /// Whether it holds no frame.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.end <= self.start
    }
}

/// The metric's spectra of a window, without loudness normalisation.
#[must_use]
pub fn window_features(fx: &mut FeatureExtractor, x: &[f32]) -> Features {
    fx.extract_unnormalised(x)
}

/// The window metric between two windows' features: 0 for two silent windows, [`SILENT`] when only one is.
#[must_use]
pub fn window_distance(target: &Features, candidate: &Features) -> f64 {
    match (target.silent, candidate.silent) {
        (true, true) => 0.0,
        (true, false) | (false, true) => SILENT,
        (false, false) => {
            let d = floored_l1(target, candidate);
            if d.is_finite() { d } else { FAILED }
        }
    }
}

/// The log-mel L1 of [`window_distance`]: per resolution, the mean of `|max(p, floor) − max(q, floor)|` with the
/// floor [`RANGE_DB`] below the target's loudest cell (natural log of magnitude: 20·log10(e) dB per unit), averaged
/// over the resolutions; frames beyond the shorter side are ignored.
fn floored_l1(target: &Features, candidate: &Features) -> f64 {
    let range = (RANGE_DB / (20.0 * core::f64::consts::LOG10_E)) as f32;
    let mut s = 0.0;
    for (x, y) in target.logmel.iter().zip(&candidate.logmel) {
        let floor = x.iter().copied().fold(f32::NEG_INFINITY, f32::max) - range;
        let n = x.len().min(y.len()).max(1);
        s += x
            .iter()
            .zip(y)
            .map(|(p, q)| f64::from((p.max(floor) - q.max(floor)).abs()))
            .sum::<f64>()
            / n as f64;
    }
    s / target.logmel.len().max(1) as f64
}

/// The feature settings of the window metric at `sample_rate`: metric v1's resolutions, no f0 track.
#[must_use]
pub fn feature_cfg(sample_rate: u32) -> FeatureCfg {
    FeatureCfg {
        sample_rate: f64::from(sample_rate),
        ..FeatureCfg::default()
    }
}

/// What one window sounds like, in the terms the loss report uses.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowDesc {
    /// RMS level in dBFS ([`FLOOR_DB`] when silent).
    pub level_db: f64,
    /// Power-weighted spectral centroid in Hz (0 when silent).
    pub centroid_hz: f64,
    /// The level of harmonics 1 to [`HARMONICS`] of `f0_hz` in dBFS (peak amplitude, Hann-corrected); empty when no
    /// single note sounds there.
    pub harmonics_db: Vec<f64>,
    /// The mean level between those harmonics (the middle 40 % of each gap, up to 16 kHz), dB per bin: noise and
    /// breath; `None` without a note.
    pub between_db: Option<f64>,
    /// The noise beside each harmonic (the middle 40 % of the gaps on either side of it), dB per bin, in
    /// `harmonics_db` order: what a harmonic must stand above to be heard ([`WindowDesc::heard`]).
    pub beside_db: Vec<f64>,
}

/// Measures [`WindowDesc`]s: one per thread (its FFT plans and buffers).
pub struct DescMeter {
    sample_rate: f64,
    planner: FftPlanner,
    plans: Vec<(usize, Arc<RealFft>)>,
}

impl core::fmt::Debug for DescMeter {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("DescMeter")
            .field("sample_rate", &self.sample_rate)
            .finish_non_exhaustive()
    }
}

fn db_of_power(p: f64) -> f64 {
    if p > 0.0 {
        (10.0 * libm::log10(p)).max(FLOOR_DB)
    } else {
        FLOOR_DB
    }
}

impl DescMeter {
    /// A meter at `sample_rate`, on the scalar FFT path (the same numbers on every platform).
    #[must_use]
    pub fn new(sample_rate: u32) -> DescMeter {
        DescMeter {
            sample_rate: f64::from(sample_rate),
            planner: FftPlanner::new(FftPath::Scalar),
            plans: Vec::new(),
        }
    }

    fn plan(&mut self, n: usize) -> Arc<RealFft> {
        if let Some((_, p)) = self.plans.iter().find(|(m, _)| *m == n) {
            return Arc::clone(p);
        }
        let p = self.planner.forward(n);
        self.plans.push((n, Arc::clone(&p)));
        p
    }

    /// The descriptors of `x`, with harmonics of `f0_hz` when given.
    pub fn measure(&mut self, x: &[f32], f0_hz: Option<f64>) -> WindowDesc {
        let len = x.len();
        let power = if len == 0 {
            0.0
        } else {
            x.iter().map(|v| f64::from(*v) * f64::from(*v)).sum::<f64>() / len as f64
        };
        let level_db = db_of_power(power);
        if len < 64 || power <= 0.0 {
            return WindowDesc {
                level_db,
                centroid_hz: 0.0,
                harmonics_db: Vec::new(),
                between_db: None,
                beside_db: Vec::new(),
            };
        }
        // A Hann window over the samples, zero-padded to twice the next power of two: bins a quarter of the
        // window's own resolution apart, so a harmonic's peak is read within 0.1 dB of its top.
        let n = 2 * len.next_power_of_two();
        let fft = self.plan(n);
        let w = hann(len);
        let wsum: f64 = w.iter().map(|v| f64::from(*v)).sum();
        let mut input = vec![0.0f32; n];
        for i in 0..len {
            input[i] = x[i] * w[i];
        }
        // The spectrum's buffer is a scratch vector resized (its element type is the FFT's complex type).
        let mut spec = fft.make_scratch();
        spec.clear();
        spec.resize_with(fft.bins(), Default::default);
        let mut scratch = fft.make_scratch();
        fft.forward(&mut input, &mut spec, &mut scratch);
        // Amplitude per bin: a sine of amplitude A peaks at A.
        let amp: Vec<f64> = spec
            .iter()
            .map(|c| 2.0 * f64::from(c.norm_sqr()).sqrt() / wsum)
            .collect();
        let bin_hz = self.sample_rate / n as f64;
        let (mut num, mut den) = (0.0f64, 0.0f64);
        for (k, a) in amp.iter().enumerate().skip(1) {
            let p = a * a;
            num += p * k as f64;
            den += p;
        }
        let centroid_hz = if den > 0.0 { num / den * bin_hz } else { 0.0 };
        let nyquist = self.sample_rate / 2.0;
        let (harmonics_db, between_db, beside_db) = match f0_hz {
            Some(f0) if f0.is_finite() && f0 > 0.0 => {
                let peak = |lo_hz: f64, hi_hz: f64| -> f64 {
                    let lo = ((lo_hz / bin_hz).floor().max(1.0)) as usize;
                    let hi = ((hi_hz / bin_hz).ceil() as usize).min(amp.len() - 1);
                    (lo..=hi).map(|k| amp[k]).fold(0.0f64, f64::max)
                };
                let gap = |lo_h: f64, hi_h: f64| -> (f64, usize) {
                    let lo = ((lo_h * f0) / bin_hz).ceil().max(1.0) as usize;
                    let hi = (((hi_h * f0) / bin_hz).floor() as usize).min(amp.len() - 1);
                    if hi < lo {
                        return (0.0, 0);
                    }
                    ((lo..=hi).map(|k| amp[k] * amp[k]).sum(), hi + 1 - lo)
                };
                let mut beside = Vec::with_capacity(HARMONICS);
                for h in 1..=HARMONICS {
                    let hf = h as f64;
                    let (a, na) = gap(hf - 0.7, hf - 0.3);
                    let (b, nb) = gap(hf + 0.3, hf + 0.7);
                    beside.push(if na + nb > 0 {
                        db_of_power((a + b) / (na + nb) as f64)
                    } else {
                        FLOOR_DB
                    });
                }
                let mut hs = Vec::with_capacity(HARMONICS);
                for h in 1..=HARMONICS {
                    let f = f0 * h as f64;
                    if f >= 0.95 * nyquist {
                        hs.push(FLOOR_DB);
                        continue;
                    }
                    let reach = (0.03 * f).min(0.3 * f0).max(2.0 * bin_hz);
                    let a = peak(f - reach, f + reach);
                    hs.push(if a > 0.0 {
                        (20.0 * libm::log10(a)).max(FLOOR_DB)
                    } else {
                        FLOOR_DB
                    });
                }
                // Between the harmonics: the middle 40 % of each gap from the first, up to 16 kHz.
                let top = (16_000.0f64).min(0.45 * self.sample_rate);
                let (mut sum, mut count) = (0.0f64, 0usize);
                let mut h = 1.0f64;
                while (h + 0.7) * f0 < top {
                    let lo = (((h + 0.3) * f0) / bin_hz).ceil() as usize;
                    let hi = (((h + 0.7) * f0) / bin_hz).floor() as usize;
                    for a in amp.iter().take(hi.min(amp.len() - 1) + 1).skip(lo) {
                        sum += a * a;
                        count += 1;
                    }
                    h += 1.0;
                }
                let between = (count > 0).then(|| db_of_power(sum / count as f64));
                // Nothing is read more than RANGE_DB below the loudest harmonic (as the metric hears it): a silent
                // harmonic or an empty gap reads that floor, not −120 dB.
                let floor = hs.iter().copied().fold(FLOOR_DB, f64::max) - RANGE_DB;
                let hs = hs.into_iter().map(|h| h.max(floor)).collect();
                let beside = beside.into_iter().map(|b| b.max(floor)).collect();
                (hs, between.map(|b| b.max(floor)), beside)
            }
            _ => (Vec::new(), None, Vec::new()),
        };
        WindowDesc {
            level_db,
            centroid_hz,
            harmonics_db,
            between_db,
            beside_db,
        }
    }
}

/// One descriptor of a [`WindowDesc`], as the loss report names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Descriptor {
    /// The RMS level, dB.
    Level,
    /// The spectral centroid, octaves.
    Centroid,
    /// Harmonic `n` (1-based), dB.
    Harmonic(u8),
    /// The level between the harmonics, dB.
    Between,
}

impl Descriptor {
    /// Its name in the output: `level`, `centroid`, `harmonic 3`, `between harmonics`.
    #[must_use]
    pub fn name(self) -> String {
        match self {
            Descriptor::Level => "level".to_owned(),
            Descriptor::Centroid => "centroid".to_owned(),
            Descriptor::Harmonic(n) => format!("harmonic {n}"),
            Descriptor::Between => "between harmonics".to_owned(),
        }
    }

    /// The unit of its differences: `dB` or `oct`.
    #[must_use]
    pub fn unit(self) -> &'static str {
        match self {
            Descriptor::Centroid => "oct",
            _ => "dB",
        }
    }

    /// What a difference in it sounds like, in a few words.
    #[must_use]
    pub fn sounds_like(self) -> &'static str {
        match self {
            Descriptor::Level => "loudness",
            Descriptor::Centroid => "brightness",
            Descriptor::Harmonic(1) => "the fundamental's weight",
            Descriptor::Harmonic(_) => "the vowel colour (one harmonic's level)",
            Descriptor::Between => "breath and noise",
        }
    }
}

impl WindowDesc {
    /// The descriptors it has, in a fixed order: level, centroid, the harmonics, between.
    #[must_use]
    pub fn values(&self) -> Vec<(Descriptor, f64)> {
        let mut out = vec![(Descriptor::Level, self.level_db)];
        if self.centroid_hz > 0.0 {
            out.push((Descriptor::Centroid, libm::log2(self.centroid_hz)));
        }
        for (i, h) in self.harmonics_db.iter().enumerate() {
            out.push((Descriptor::Harmonic(i as u8 + 1), *h));
        }
        if let Some(b) = self.between_db {
            out.push((Descriptor::Between, b));
        }
        out
    }

    /// The descriptors a listener can tell apart in it: [`WindowDesc::values`] without the harmonics that do not stand
    /// [`HEARD_DB`] above the noise beside them (a harmonic the spectrum leaves out reads the breath there, which
    /// `between harmonics` already says).
    #[must_use]
    pub fn heard(&self) -> Vec<(Descriptor, f64)> {
        self.values()
            .into_iter()
            .filter(|(d, v)| match d {
                Descriptor::Harmonic(h) => self
                    .beside_db
                    .get(usize::from(*h) - 1)
                    .or(self.between_db.as_ref())
                    .is_none_or(|b| *v >= b + HEARD_DB),
                _ => true,
            })
            .collect()
    }

    /// The value of one descriptor, if this window has it.
    #[must_use]
    pub fn get(&self, d: Descriptor) -> Option<f64> {
        self.values()
            .into_iter()
            .find(|(k, _)| *k == d)
            .map(|x| x.1)
    }
}

/// One window to fit: where it sits, the performance it is rendered with, and the target's side of the metric.
#[derive(Clone, Debug)]
pub struct FrameTarget {
    /// The moment it stands for, seconds.
    pub time_s: f64,
    /// Its frames.
    pub span: Span,
    /// The performance cut at the window's end (the render stops there: what comes later cannot change it).
    pub perf: Performance,
    /// How it is rendered.
    pub spec: RenderSpec,
    /// The target window's spectra.
    pub features: Features,
}

/// Scores candidate patches against [`FrameTarget`]s, one after the other: its own feature extractor (FFT plans),
/// so one per thread. A distance depends only on the candidate and the frame, never on the worker.
pub struct FrameWorker {
    fx: FeatureExtractor,
    /// Frames this worker has rendered (lane GFT: what a fit costs in audio).
    rendered: u64,
}

impl core::fmt::Debug for FrameWorker {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FrameWorker").finish_non_exhaustive()
    }
}

impl FrameWorker {
    /// A worker for renders at `sample_rate`.
    #[must_use]
    pub fn new(sample_rate: u32) -> FrameWorker {
        FrameWorker {
            fx: FeatureExtractor::new(feature_cfg(sample_rate)),
            rendered: 0,
        }
    }

    /// Frames this worker has rendered so far, every candidate's render counted from where it started (frame 0, a
    /// kept render's pause or a continued render's pause) to where it stopped (lane GFT).
    #[must_use]
    pub fn rendered_frames(&self) -> u64 {
        self.rendered
    }

    /// The window metric between the frame's target and `patch` rendered with the frame's performance; [`FAILED`]
    /// if it does not render.
    pub fn distance(&mut self, frame: &FrameTarget, patch: &enth_patch::Patch) -> f64 {
        let Ok(out) = render(patch, &frame.perf, &frame.spec) else {
            return FAILED;
        };
        self.rendered += out.left.len() as u64;
        let mid = out.mid();
        if mid.len() < frame.span.end {
            return FAILED;
        }
        let f = window_features(&mut self.fx, &mid[frame.span.start..frame.span.end]);
        window_distance(&frame.features, &f)
    }

    /// [`FrameWorker::distance`] from a render of the same patch and performance paused earlier (lane HOK), and that
    /// render paused at the window's end with the last `keep` frames of its mid signal: what a later window of the
    /// same candidate resumes from. The distance is exactly [`FrameWorker::distance`]'s
    /// ([`enth_render::resume`]): a pause at or before the window's end renders on from there, one after it reads
    /// the window from its kept signal, and a pause that cannot serve (its kept signal starts after the window does)
    /// or none renders from frame 0. `None` beside a render that failed.
    pub fn distance_resumed(
        &mut self,
        frame: &FrameTarget,
        patch: &enth_patch::Patch,
        from: Option<Paused>,
        keep: usize,
    ) -> (f64, Option<Paused>) {
        let Span { start, end } = frame.span;
        if let Some(p) = from {
            let at = p.renderer.frame();
            let first = at - p.tail.len();
            if first <= start && end <= at {
                // The window is in the kept signal: nothing to render.
                let x = &p.tail[start - first..end - first];
                let d = self.distance_of(&frame.features, x);
                return (d, Some(p));
            }
            if first <= start && at <= end {
                let Paused { mut renderer, tail } = p;
                if let Ok(out) = renderer.play_until(&frame.perf, end)
                    && renderer.frame() == end
                {
                    self.rendered += out.left.len() as u64;
                    let mut mid = tail;
                    mid.extend(out.mid());
                    let d = self.distance_of(&frame.features, &mid[start - first..end - first]);
                    let cut = mid.len().saturating_sub(keep);
                    mid.drain(..cut);
                    return (
                        d,
                        Some(Paused {
                            renderer,
                            tail: mid,
                        }),
                    );
                }
            }
        }
        let Ok(mut renderer) = Renderer::new(patch, &frame.spec) else {
            return (FAILED, None);
        };
        let Ok(out) = renderer.play_until(&frame.perf, end) else {
            return (FAILED, None);
        };
        self.rendered += out.left.len() as u64;
        let mut mid = out.mid();
        if mid.len() < end {
            return (FAILED, None);
        }
        let d = self.distance_of(&frame.features, &mid[start..end]);
        let cut = mid.len().saturating_sub(keep);
        mid.drain(..cut);
        (
            d,
            Some(Paused {
                renderer,
                tail: mid,
            }),
        )
    }

    /// The window metric of `patch` played with `perf` (lane GFT, the causal fit): `perf` continues the render
    /// `copy` is paused in (a copy of the fitted curve's render, of the same patch, that played the same events as
    /// `perf` before its pause, [`enth_render::Renderer::play_until`]; `tail` its mid signal before the pause), so the
    /// copy renders on from its pause to the window's end and the window is read from `tail` and what follows. The
    /// distance is exactly what rendering `patch` with `perf` from frame 0 gives ([`enth_render::resume`]), which is
    /// what happens when `tail` starts after the window does or the copy refuses `perf`; [`FAILED`] when it does not
    /// render. (The copy is the caller's: a paused render is `Send`, not `Sync`, so a pool copies it on one thread
    /// and renders the copies on many.)
    pub fn distance_continued(
        &mut self,
        frame: &FrameTarget,
        patch: &enth_patch::Patch,
        copy: Renderer,
        tail: &[f32],
        perf: &Performance,
    ) -> f64 {
        let Span { start, end } = frame.span;
        let at = copy.frame();
        let first = at.saturating_sub(tail.len());
        if first <= start {
            let mut renderer = copy;
            if let Ok(out) = renderer.play_until(perf, end)
                && renderer.frame() == end.max(at)
            {
                self.rendered += out.left.len() as u64;
                // The window: what the kept signal holds of it, then the new frames from where it starts.
                let mut x: Vec<f32> = tail[(start - first).min(tail.len())..].to_vec();
                x.extend(out.mid().into_iter().skip(start.saturating_sub(at)));
                x.truncate(end - start);
                if x.len() == end - start {
                    return self.distance_of(&frame.features, &x);
                }
            }
        }
        let Ok(mut renderer) = Renderer::new(patch, &frame.spec) else {
            return FAILED;
        };
        let Ok(out) = renderer.play_until(perf, end) else {
            return FAILED;
        };
        self.rendered += out.left.len() as u64;
        let mid = out.mid();
        if mid.len() < end {
            return FAILED;
        }
        self.distance_of(&frame.features, &mid[start..end])
    }

    /// The window metric of `x` (a window of a render) against `target`.
    pub fn distance_of(&mut self, target: &Features, x: &[f32]) -> f64 {
        let f = window_features(&mut self.fx, x);
        window_distance(target, &f)
    }

    /// The metric's spectra of a window.
    pub fn features(&mut self, x: &[f32]) -> Features {
        window_features(&mut self.fx, x)
    }
}

/// A candidate's render paused at the end of the last window it was judged on (lane HOK), with the mid signal
/// `(L + R) / 2` of the `tail.len()` frames before the pause: what a later window of the same candidate (the same
/// patch and performance) resumes from instead of rendering from frame 0 ([`FrameWorker::distance_resumed`]).
#[derive(Clone, Debug)]
pub struct Paused {
    /// The render, paused.
    pub renderer: Renderer,
    /// The mid signal of the frames just before the pause, the last one last.
    pub tail: Vec<f32>,
}

/// Distances of candidate patches at one frame; lower is better. The seam a caller with a pool implements
/// ([`crate::search::Objective`]'s contract, per frame).
///
/// Contract: `distances(frame, c)` returns exactly `c.len()` values, `out[i]` for `c[i]`, each depending only on
/// `frame` and `c[i]`.
pub trait FrameObjective {
    /// The distance of every candidate at `frame`, in input order.
    fn distances(&mut self, frame: &FrameTarget, candidates: &[enth_patch::Patch]) -> Vec<f64>;

    /// [`distances`](Self::distances) with renders to resume from (lane HOK): `from[i]`, when given, is a render of
    /// `candidates[i]` with this fit's performance, paused at the end of an earlier window. Returns, in input order,
    /// each distance (exactly what `distances` gives) and the candidate's render paused at this window's end, keeping
    /// the last `keep` frames of its mid signal, when one was kept. The default renders from frame 0 through
    /// `distances` and keeps nothing; [`FrameWorker`] resumes ([`FrameWorker::distance_resumed`]).
    fn resumed(
        &mut self,
        frame: &FrameTarget,
        candidates: &[enth_patch::Patch],
        from: Vec<Option<Paused>>,
        keep: usize,
    ) -> Vec<(f64, Option<Paused>)> {
        let _ = (from, keep);
        self.distances(frame, candidates)
            .into_iter()
            .map(|d| (d, None))
            .collect()
    }

    /// The distances of candidates that are performances, not patches (lane GFT, the causal fit): candidate `i` is
    /// `patch` played with `perfs[i]` up to the window's end, and every `perfs[i]` plays, before `from`'s pause,
    /// exactly the events `from` played (they differ only from the pause on). Returns, in input order, what rendering
    /// each from frame 0 gives, which is also what continuing a copy of `from` gives ([`enth_render::resume`]). The
    /// default renders each from frame 0 through [`distances`](Self::distances); [`FrameWorker`] continues
    /// ([`FrameWorker::distance_continued`]).
    fn continued(
        &mut self,
        frame: &FrameTarget,
        patch: &enth_patch::Patch,
        from: &Paused,
        perfs: &[Performance],
    ) -> Vec<f64> {
        let _ = from;
        perfs
            .iter()
            .map(|perf| {
                let mut f = frame.clone();
                f.perf = perf.clone();
                self.distances(&f, core::slice::from_ref(patch))
                    .first()
                    .copied()
                    .unwrap_or(FAILED)
            })
            .collect()
    }
}

impl FrameObjective for FrameWorker {
    fn distances(&mut self, frame: &FrameTarget, candidates: &[enth_patch::Patch]) -> Vec<f64> {
        candidates.iter().map(|p| self.distance(frame, p)).collect()
    }

    fn resumed(
        &mut self,
        frame: &FrameTarget,
        candidates: &[enth_patch::Patch],
        from: Vec<Option<Paused>>,
        keep: usize,
    ) -> Vec<(f64, Option<Paused>)> {
        candidates
            .iter()
            .zip(from)
            .map(|(p, f)| self.distance_resumed(frame, p, f, keep))
            .collect()
    }

    fn continued(
        &mut self,
        frame: &FrameTarget,
        patch: &enth_patch::Patch,
        from: &Paused,
        perfs: &[Performance],
    ) -> Vec<f64> {
        perfs
            .iter()
            .map(|perf| {
                self.distance_continued(frame, patch, from.renderer.clone(), &from.tail, perf)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(f: f64, amp: f64, n: usize, sr: f64) -> Vec<f32> {
        (0..n)
            .map(|i| (amp * libm::sin(2.0 * core::f64::consts::PI * f * i as f64 / sr)) as f32)
            .collect()
    }

    #[test]
    fn spans_stay_inside_the_render() {
        let s = Span::around(0.0, 100, 1000, 1000);
        assert_eq!((s.start, s.end), (0, 100));
        let s = Span::around(1.0, 100, 1000, 1000);
        assert_eq!((s.start, s.end), (900, 1000));
        let s = Span::around(0.5, 100, 1000, 1000);
        assert_eq!((s.start, s.end), (450, 550));
        let s = Span::around(0.5, 5000, 1000, 1000);
        assert_eq!((s.start, s.end), (0, 1000));
    }

    #[test]
    fn harmonic_levels_read_a_known_mix() {
        let sr = 48_000.0;
        let n = 5760;
        let f0 = 130.8;
        let a: Vec<f32> = sine(f0, 0.5, n, sr)
            .iter()
            .zip(sine(3.0 * f0, 0.1, n, sr))
            .map(|(x, y)| x + y)
            .collect();
        let mut m = DescMeter::new(48_000);
        let d = m.measure(&a, Some(f0));
        assert!(
            (d.harmonics_db[0] - 20.0 * libm::log10(0.5)).abs() < 0.2,
            "{d:?}"
        );
        assert!(
            (d.harmonics_db[2] - 20.0 * libm::log10(0.1)).abs() < 0.2,
            "{d:?}"
        );
        assert!(d.harmonics_db[1] < -60.0, "{d:?}");
        assert!(d.between_db.unwrap() < -60.0, "{d:?}");
        // Harmonic 2 is not there: it is left out of what is heard.
        let heard: Vec<Descriptor> = d.heard().into_iter().map(|x| x.0).collect();
        assert!(
            heard.contains(&Descriptor::Harmonic(1)) && heard.contains(&Descriptor::Harmonic(3))
        );
        assert!(!heard.contains(&Descriptor::Harmonic(2)), "{heard:?}");
        let silent = m.measure(&vec![0.0; n], Some(f0));
        assert!(silent.level_db <= FLOOR_DB);
        assert_eq!(silent.harmonics_db.len(), 0);
    }

    #[test]
    fn the_window_metric_is_zero_for_the_same_window_and_sees_level() {
        let sr = 48_000;
        let mut w = FrameWorker::new(sr);
        let x = sine(220.0, 0.3, 5760, 48_000.0);
        let y: Vec<f32> = x.iter().map(|v| v * 0.5).collect();
        let fx = w.features(&x);
        assert_eq!(w.distance_of(&fx, &x), 0.0);
        let d = w.distance_of(&fx, &y);
        // Half the amplitude is ln 2 in every band that holds the sine; the metric averages over 64 bands.
        assert!(d > 0.01, "{d}");
        let silent = w.features(&vec![0.0; 5760]);
        assert_eq!(window_distance(&silent, &silent), 0.0);
        assert!((window_distance(&silent, &fx) - SILENT).abs() < 1e-9);
    }
}
