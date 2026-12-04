//! Held-out measures (lane HOM, S2b): four distances between two clips that **no search objective and no scorer
//! uses**, and a rank aggregate over them (`docs/dsp/analysis.md`, "Held-out measures"; `docs/phase-s2b.md`,
//! rule 12: the judge is never the thing optimised).
//!
//! | Id | Function | Sees |
//! | --- | --- | --- |
//! | [`MFCC_DTW`] | [`mfcc_dtw`] | Timbre over time, forgiving small timing errors |
//! | [`SOT`] | [`sot`] | Where the spectrum's mass sits: pitch, ratio, detune, cutoff |
//! | [`RMS_ENV`] | [`rms_env`] | The level curve at a 5 ms hop: attack shape, tremolo, gating |
//! | [`MODSPEC`] | [`modspec`] | How fast each band group wobbles, whatever the wobble's phase |
//!
//! The first three follow Hayes, Saitis and Fazekas, "Audio synthesizer inversion in symmetric parameter spaces
//! with approximately equivariant flow matching" (ISMIR 2025, arXiv 2506.07199, §4.2.2 and appendix C.2): "wMFCC",
//! "SOT" and "RMS". The paper leaves several settings open (the FFT behind SOT, the envelope's frame, whether the
//! DTW cost is normalised); the choices made here are listed in the doc. The fourth is this project's own reduced
//! form of a per-band modulation spectrum and has **no published validation**: it is a hypothesis.
//!
//! Use: one [`HeldOut`] per worker; [`HeldOut::prepare`] turns a mono clip into a [`Clip`] (loudness-matched to
//! −23 LUFS as metric v1 does, then analysed once); every measure is then a pure function of two [`Clip`]s.
//! [`rank_aggregate`] ranks several candidates against one target by the measures named in its member list.
//!
//! Every measure is 0 for identical clips, symmetric, and gives the same bits whatever was computed before it: the
//! extractor keeps plans and tables only, never results. Transcendentals go through `libm`, sums run in index
//! order in `f64`, and the FFTs are on [`FftPath::Scalar`]. A clip of any length is measured: frames are
//! zero-padded at the end, so a clip shorter than one window still gives one frame and reads the floor wherever it
//! has no content. Written from the paper's text, not from any implementation.

use crate::distance::SILENT;
use crate::features::rate_scaled_fft_size;
use crate::fft::{FftPath, FftPlanner, RealFft, hann};
use crate::loudness::LoudnessMeter;
use realfft::num_complex::Complex32;
use std::f64::consts::PI;
use std::sync::Arc;

/// Id of [`mfcc_dtw`]. A change to a measure's definition gets a new id.
pub const MFCC_DTW: &str = "mfcc-dtw/1";
/// Id of [`sot`].
pub const SOT: &str = "sot/1";
/// Id of [`rms_env`].
pub const RMS_ENV: &str = "rms-env/1";
/// Id of [`modspec`] (experimental: no published validation).
pub const MODSPEC: &str = "modspec/1";
/// Id of the rank aggregate's rule (rank per measure, summed; ties to the lower index).
pub const RANK_AGGREGATE: &str = "rank-sum/1";

/// MFCC coefficients per frame, c0 to c19 (Hayes et al.: "the first 20 MFCCs").
pub const N_MFCC: usize = 20;
/// Mel bands behind the MFCCs and the modulation spectrum.
pub const BANDS: usize = 64;
/// Band groups of the modulation spectrum: the mel bands in four runs of sixteen.
pub const GROUPS: usize = 4;
/// Frames per modulation-spectrum segment (2.56 s at the 10 ms hop), so one bin is about 0.39 Hz.
pub const MOD_SEGMENT: usize = 256;
/// Modulation rates read (Hz).
pub const MOD_RANGE_HZ: (f64, f64) = (0.5, 30.0);
/// Lowest frequency on [`sot`]'s axis (Hz); bins below it are left out.
pub const SOT_MIN_HZ: f64 = 20.0;

/// Mel band edges (Hz); the upper one is lowered to the Nyquist rate when the sample rate needs it.
const MEL_RANGE_HZ: (f64, f64) = (30.0, 16_000.0);
/// A frame whose energy is below this share of the clip's loudest frame is empty for [`sot`] (−100 dB).
const EMPTY_FRAME: f64 = 1e-10;

/// Settings of a [`HeldOut`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeldOutCfg {
    pub sample_rate: f64,
    /// [`HeldOut::prepare`] scales every clip to this integrated loudness first, as metric v1 does.
    pub target_lufs: f64,
}

impl Default for HeldOutCfg {
    fn default() -> Self {
        Self {
            sample_rate: 48_000.0,
            target_lufs: -23.0,
        }
    }
}

/// One clip, analysed once for all four measures. Compare only clips from extractors with the same
/// [`HeldOutCfg::sample_rate`]; a mismatch reads NaN.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    sample_rate: f64,
    /// No signal (below −70 LUFS, all zero, or empty): nothing else is filled.
    silent: bool,
    /// Integrated loudness before matching (LUFS); NaN on the unnormalised path.
    lufs: f64,
    /// `frames × N_MFCC`, 10 ms hop.
    mfcc: Vec<f32>,
    /// Bins per [`sot`] frame, from the first bin at or above [`SOT_MIN_HZ`].
    sot_bins: usize,
    /// FFT size behind `sot_pmf`.
    sot_n_fft: usize,
    /// `frames × sot_bins`: each frame's magnitudes divided by their sum (zeros for an empty frame).
    sot_pmf: Vec<f32>,
    /// Each [`sot`] frame's share of the clip's energy.
    sot_share: Vec<f64>,
    /// Whether each [`sot`] frame is empty.
    sot_empty: Vec<bool>,
    /// RMS per 5 ms hop (linear).
    env: Vec<f64>,
    /// `GROUPS × mod bins`: the modulation spectrum, relative to the clip's mean level.
    modspec: Vec<f64>,
}

impl Clip {
    /// No signal: every measure reads 0 against another silent clip and [`SILENT`] against a sounding one.
    #[must_use]
    pub fn silent(&self) -> bool {
        self.silent
    }

    /// Integrated loudness before matching (LUFS); NaN when silent or on the unnormalised path.
    #[must_use]
    pub fn lufs(&self) -> f64 {
        self.lufs
    }

    /// The 5 ms RMS envelope behind [`rms_env`] (linear, after loudness matching).
    #[must_use]
    pub fn envelope(&self) -> &[f64] {
        &self.env
    }

    /// MFCC frames (10 ms hop) behind [`mfcc_dtw`].
    #[must_use]
    pub fn mfcc_frames(&self) -> usize {
        self.mfcc.len() / N_MFCC
    }
}

/// Analyses clips for the held-out measures; holds FFT plans, the mel bank, the loudness meter and nothing that
/// depends on an earlier clip.
pub struct HeldOut {
    cfg: HeldOutCfg,
    meter: LoudnessMeter,
    /// The 10 ms-hop transform behind the MFCCs and the modulation spectrum.
    fine: Stft,
    /// The long transform behind [`sot`].
    wide: Stft,
    mel: Vec<(usize, Vec<f32>)>,
    dct: Vec<f32>,
    mod_fft: Arc<RealFft>,
    mod_bins: (usize, usize),
    env_win: Vec<f64>,
    env_win_sum: f64,
    env_hop: usize,
    sot_first: usize,
}

struct Stft {
    n_fft: usize,
    hop: usize,
    fft: Arc<RealFft>,
    window: Vec<f32>,
    window_sum: f32,
}

impl Stft {
    fn new(planner: &mut FftPlanner, n_fft: usize, hop: usize) -> Self {
        let window = hann(n_fft);
        Self {
            n_fft,
            hop: hop.max(1),
            fft: planner.forward(n_fft),
            window_sum: window.iter().sum(),
            window,
        }
    }

    /// Frames of a clip of `len` samples: every sample falls in one, and the last are zero-padded.
    fn frames(&self, len: usize) -> usize {
        len.div_ceil(self.hop)
    }

    /// Magnitudes of frame `t` (divided by the window's sum) into `mag`.
    fn magnitudes(&self, x: &[f32], t: usize, buf: &mut StftBuf, mag: &mut [f32]) {
        let pos = t * self.hop;
        for (i, (o, w)) in buf.input.iter_mut().zip(&self.window).enumerate() {
            *o = x.get(pos + i).copied().unwrap_or(0.0) * w;
        }
        self.fft
            .forward(&mut buf.input, &mut buf.spec, &mut buf.scratch);
        for (m, s) in mag.iter_mut().zip(&buf.spec) {
            *m = s.norm_sqr().sqrt() / self.window_sum;
        }
    }

    fn buf(&self) -> StftBuf {
        StftBuf {
            input: vec![0.0; self.n_fft],
            spec: vec![Complex32::new(0.0, 0.0); self.fft.bins()],
            scratch: self.fft.make_scratch(),
        }
    }
}

struct StftBuf {
    input: Vec<f32>,
    spec: Vec<Complex32>,
    scratch: Vec<Complex32>,
}

impl std::fmt::Debug for HeldOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HeldOut")
            .field("cfg", &self.cfg)
            .finish_non_exhaustive()
    }
}

fn hz_to_mel(f: f64) -> f64 {
    2595.0 * libm::log10(1.0 + f / 700.0)
}

fn mel_to_hz(m: f64) -> f64 {
    700.0 * (libm::pow(10.0, m / 2595.0) - 1.0)
}

/// Triangular mel filters on the bins of an `n_fft` transform, `(first bin, weights)` per band (O'Shaughnessy's
/// mel formula, as `features` uses); a band narrower than one bin takes its nearest bin.
fn mel_bank(sample_rate: f64, n_fft: usize) -> Vec<(usize, Vec<f32>)> {
    let top = MEL_RANGE_HZ.1.min(sample_rate / 2.0);
    let (lo, hi) = (hz_to_mel(MEL_RANGE_HZ.0.min(top)), hz_to_mel(top));
    let pts: Vec<f64> = (0..BANDS + 2)
        .map(|i| mel_to_hz(lo + (hi - lo) * i as f64 / (BANDS + 1) as f64))
        .collect();
    let bin_hz = sample_rate / n_fft as f64;
    let nb = n_fft / 2 + 1;
    (0..BANDS)
        .map(|b| {
            let (l, c, r) = (pts[b], pts[b + 1], pts[b + 2]);
            let mut start = None;
            let mut w = Vec::new();
            for k in 0..nb {
                let f = k as f64 * bin_hz;
                let v = if f > l && f < c {
                    (f - l) / (c - l)
                } else if f >= c && f < r {
                    (r - f) / (r - c)
                } else {
                    0.0
                };
                if v > 0.0 {
                    start.get_or_insert(k);
                    w.push(v as f32);
                } else if start.is_some() {
                    break;
                }
            }
            match start {
                Some(s) => (s, w),
                None => ((libm::round(c / bin_hz) as usize).min(nb - 1), vec![1.0]),
            }
        })
        .collect()
}

impl HeldOut {
    /// # Panics
    /// If the sample rate is not a positive integer number of Hz that `ebur128` accepts.
    #[must_use]
    pub fn new(cfg: HeldOutCfg) -> Self {
        let sr = cfg.sample_rate;
        let mut planner = FftPlanner::new(FftPath::Scalar);
        // 43 ms window (two periods of a 47 Hz bass note) at a 10 ms hop; 85 ms window at half overlap (11.7 Hz bins, for bass pitch).
        let fine_n = rate_scaled_fft_size(2048, sr);
        let fine = Stft::new(&mut planner, fine_n, libm::round(sr * 0.01) as usize);
        let wide_n = rate_scaled_fft_size(4096, sr);
        let wide = Stft::new(&mut planner, wide_n, wide_n / 2);
        let mut dct = vec![0f32; N_MFCC * BANDS];
        for k in 0..N_MFCC {
            for b in 0..BANDS {
                dct[k * BANDS + b] = (libm::cos(PI * k as f64 * (b as f64 + 0.5) / BANDS as f64)
                    * libm::sqrt(2.0 / BANDS as f64)) as f32;
            }
        }
        // Modulation bins inside MOD_RANGE_HZ, on the frame rate the hop really gives.
        let bin_hz = sr / fine.hop as f64 / MOD_SEGMENT as f64;
        let first = (libm::ceil(MOD_RANGE_HZ.0 / bin_hz) as usize).max(1);
        let last = (libm::floor(MOD_RANGE_HZ.1 / bin_hz) as usize).min(MOD_SEGMENT / 2);
        // 40 ms Hann-weighted power window at a 5 ms hop: long enough that a bass note's own cycle does not ripple it.
        let env_hop = (libm::round(sr * 0.005) as usize).max(1);
        let env_win: Vec<f64> = hann(8 * env_hop).iter().map(|w| f64::from(*w)).collect();
        let sot_first = (libm::ceil(SOT_MIN_HZ * wide_n as f64 / sr) as usize).clamp(1, wide_n / 2);
        Self {
            meter: LoudnessMeter::new(sr as u32),
            mel: mel_bank(sr, fine_n),
            dct,
            mod_fft: planner.forward(MOD_SEGMENT),
            mod_bins: (first, last.max(first)),
            env_win_sum: env_win.iter().sum(),
            env_win,
            env_hop,
            sot_first,
            fine,
            wide,
            cfg,
        }
    }

    #[must_use]
    pub fn cfg(&self) -> &HeldOutCfg {
        &self.cfg
    }

    fn empty(&self, lufs: f64) -> Clip {
        Clip {
            sample_rate: self.cfg.sample_rate,
            silent: true,
            lufs,
            mfcc: Vec::new(),
            sot_bins: self.wide.n_fft / 2 + 1 - self.sot_first,
            sot_n_fft: self.wide.n_fft,
            sot_pmf: Vec::new(),
            sot_share: Vec::new(),
            sot_empty: Vec::new(),
            env: Vec::new(),
            modspec: Vec::new(),
        }
    }

    /// Scale `audio` (mono) to the target loudness, then analyse it. Loudness comes from `ebur128`, whose `std`
    /// maths can differ in the last bits between platforms; on one machine the result is the same bits every time.
    pub fn prepare(&mut self, audio: &[f32]) -> Clip {
        let Some(lufs) = self.meter.integrated(audio) else {
            return self.empty(f64::NAN);
        };
        let gain = libm::pow(10.0, (self.cfg.target_lufs - lufs) / 20.0) as f32;
        let x: Vec<f32> = audio.iter().map(|v| v * gain).collect();
        self.analyse(&x, lufs)
    }

    /// Analyse `audio` as it is, without loudness matching: depends only on this crate's code and the scalar FFT,
    /// so the bits are the same on every platform.
    pub fn prepare_unnormalised(&mut self, audio: &[f32]) -> Clip {
        if audio.iter().all(|v| *v == 0.0) {
            return self.empty(f64::NAN);
        }
        self.analyse(audio, f64::NAN)
    }

    fn analyse(&self, x: &[f32], lufs: f64) -> Clip {
        let mut clip = self.empty(lufs);
        clip.silent = false;
        let groups = self.mfcc_and_groups(x, &mut clip.mfcc);
        clip.modspec = self.modulation(&groups);
        self.transport(x, &mut clip);
        clip.env = self.envelope(x);
        clip
    }

    /// MFCC frames into `mfcc`; returns the band-group levels, `frames × GROUPS` (linear mel magnitude sums).
    fn mfcc_and_groups(&self, x: &[f32], mfcc: &mut Vec<f32>) -> Vec<f64> {
        let frames = self.fine.frames(x.len());
        let mut buf = self.fine.buf();
        let mut mag = vec![0f32; self.fine.fft.bins()];
        let mut logmel = [0f32; BANDS];
        let mut groups = Vec::with_capacity(frames * GROUPS);
        let per_group = BANDS / GROUPS;
        mfcc.reserve(frames * N_MFCC);
        for t in 0..frames {
            self.fine.magnitudes(x, t, &mut buf, &mut mag);
            let mut level = [0f64; GROUPS];
            for (b, (s0, w)) in self.mel.iter().enumerate() {
                let mut acc = 0f32;
                for (j, wj) in w.iter().enumerate() {
                    acc += mag[s0 + j] * wj;
                }
                logmel[b] = libm::logf(acc + 1e-5);
                level[b / per_group] += f64::from(acc);
            }
            groups.extend_from_slice(&level);
            for k in 0..N_MFCC {
                let row = &self.dct[k * BANDS..(k + 1) * BANDS];
                let mut acc = 0f32;
                for (v, c) in logmel.iter().zip(row) {
                    acc += v * c;
                }
                mfcc.push(acc);
            }
        }
        groups
    }

    /// The modulation spectrum of `frames × GROUPS` levels: per group, the magnitude FFT along time of the level
    /// minus its mean under a Hann window, averaged over half-overlapping [`MOD_SEGMENT`]-frame segments, divided
    /// by the window's sum and by the clip's mean total level, and scaled by segment length over [`MOD_SEGMENT`]
    /// so a short clip's wider peaks do not count for more.
    fn modulation(&self, groups: &[f64]) -> Vec<f64> {
        let frames = groups.len() / GROUPS;
        let (first, last) = self.mod_bins;
        let nb = last - first + 1;
        let mut out = vec![0f64; GROUPS * nb];
        let mut total = 0f64;
        for v in groups {
            total += v;
        }
        let mean_level = total / frames.max(1) as f64;
        if frames < 4 || mean_level <= 0.0 {
            return out;
        }
        let seg = frames.min(MOD_SEGMENT);
        let window = hann(seg);
        let mut wsum = 0f64;
        for w in &window {
            wsum += f64::from(*w);
        }
        // Segment starts: every half segment, and one flush with the end when the clip is longer than a segment.
        let mut starts = Vec::new();
        let mut s = 0;
        while s + seg <= frames {
            starts.push(s);
            s += MOD_SEGMENT / 2;
        }
        if let Some(l) = starts.last()
            && l + seg < frames
        {
            starts.push(frames - seg);
        }
        let mut input = vec![0f32; MOD_SEGMENT];
        let mut spec = vec![Complex32::new(0.0, 0.0); self.mod_fft.bins()];
        let mut scratch = self.mod_fft.make_scratch();
        let scale = seg as f64 / MOD_SEGMENT as f64 / (wsum * mean_level) / starts.len() as f64;
        for g in 0..GROUPS {
            for &s0 in &starts {
                let mut mean = 0f64;
                for t in 0..seg {
                    mean += groups[(s0 + t) * GROUPS + g];
                }
                mean /= seg as f64;
                input.fill(0.0);
                for t in 0..seg {
                    input[t] =
                        ((groups[(s0 + t) * GROUPS + g] - mean) * f64::from(window[t])) as f32;
                }
                self.mod_fft.forward(&mut input, &mut spec, &mut scratch);
                for k in 0..nb {
                    out[g * nb + k] += libm::sqrt(f64::from(spec[first + k].norm_sqr())) * scale;
                }
            }
        }
        out
    }

    /// The per-frame spectra behind [`sot`].
    fn transport(&self, x: &[f32], clip: &mut Clip) {
        let frames = self.wide.frames(x.len());
        let bins = clip.sot_bins;
        let mut buf = self.wide.buf();
        let mut mag = vec![0f32; self.wide.fft.bins()];
        clip.sot_pmf = vec![0f32; frames * bins];
        let mut energy = Vec::with_capacity(frames);
        let mut sums = Vec::with_capacity(frames);
        for t in 0..frames {
            self.wide.magnitudes(x, t, &mut buf, &mut mag);
            let (mut sum, mut e) = (0f64, 0f64);
            for m in &mag[self.sot_first..] {
                sum += f64::from(*m);
                e += f64::from(*m) * f64::from(*m);
            }
            clip.sot_pmf[t * bins..(t + 1) * bins].copy_from_slice(&mag[self.sot_first..]);
            sums.push(sum);
            energy.push(e);
        }
        let mut total = 0f64;
        let mut loudest = 0f64;
        for e in &energy {
            total += e;
            loudest = loudest.max(*e);
        }
        for t in 0..frames {
            let empty = energy[t] <= loudest * EMPTY_FRAME || sums[t] <= 0.0;
            let row = &mut clip.sot_pmf[t * bins..(t + 1) * bins];
            if empty {
                row.fill(0.0);
            } else {
                for p in row {
                    *p = (f64::from(*p) / sums[t]) as f32;
                }
            }
            clip.sot_empty.push(empty);
            clip.sot_share
                .push(if total > 0.0 { energy[t] / total } else { 0.0 });
        }
    }

    /// RMS under a 40 ms Hann power window every 5 ms; frame `i` is centred on sample `(i + ½) · hop`.
    fn envelope(&self, x: &[f32]) -> Vec<f64> {
        let hop = self.env_hop;
        let win = self.env_win.len();
        let lead = (win - hop) / 2;
        let power: Vec<f64> = x.iter().map(|v| f64::from(*v) * f64::from(*v)).collect();
        (0..x.len().div_ceil(hop))
            .map(|i| {
                // The window covers samples `i · hop − lead ..` ; the part outside the clip is silence.
                let start = i * hop;
                let skip = lead.saturating_sub(start);
                let from = (start + skip - lead).min(power.len());
                let to = (start + win - lead).min(power.len());
                let mut acc = 0f64;
                for (w, p) in self.env_win[skip..].iter().zip(&power[from..to]) {
                    acc += w * p;
                }
                libm::sqrt(acc / self.env_win_sum)
            })
            .collect()
    }
}

/// What a pair reads before any measure looks at it: 0 for two silent clips, [`SILENT`] when one is silent, NaN
/// for clips at different sample rates.
fn guard(a: &Clip, b: &Clip) -> Option<f64> {
    if a.sample_rate.to_bits() != b.sample_rate.to_bits() || a.sot_n_fft != b.sot_n_fft {
        Some(f64::NAN)
    } else if a.silent && b.silent {
        Some(0.0)
    } else if a.silent || b.silent {
        Some(SILENT)
    } else {
        None
    }
}

/// **`mfcc-dtw/1`** (Hayes et al.'s "wMFCC"): the cost of the best dynamic-time-warping path between the two
/// clips' MFCC series (20 coefficients of a 64-band natural-log mel spectrum, 43 ms Hann window, 10 ms hop), with
/// the L1 distance between frames and the steps (1,0), (0,1), (1,1), divided by the two frame counts' sum so a
/// longer clip does not read further. Unbounded warping, as in the paper.
#[must_use]
pub fn mfcc_dtw(a: &Clip, b: &Clip) -> f64 {
    if let Some(v) = guard(a, b) {
        return v;
    }
    let (n, m) = (a.mfcc_frames(), b.mfcc_frames());
    if n == 0 || m == 0 {
        return if n == m { 0.0 } else { SILENT };
    }
    let cost = |i: usize, j: usize| {
        let (p, q) = (
            &a.mfcc[i * N_MFCC..(i + 1) * N_MFCC],
            &b.mfcc[j * N_MFCC..(j + 1) * N_MFCC],
        );
        let mut s = 0f64;
        for (x, y) in p.iter().zip(q) {
            s += f64::from((x - y).abs());
        }
        s
    };
    // Two rows of the accumulated-cost table.
    let mut prev = vec![0f64; m];
    let mut row = vec![0f64; m];
    for i in 0..n {
        for j in 0..m {
            let best = match (i, j) {
                (0, 0) => 0.0,
                (0, _) => row[j - 1],
                (_, 0) => prev[0],
                _ => prev[j].min(row[j - 1]).min(prev[j - 1]),
            };
            row[j] = cost(i, j) + best;
        }
        std::mem::swap(&mut prev, &mut row);
    }
    prev[m - 1] / (n + m) as f64
}

/// **`sot/1`** (Hayes et al.'s "SOT"): per 85 ms frame (half overlap), the Wasserstein-1 distance between the two
/// magnitude spectra, each divided by its sum, on a log2-frequency axis from 20 Hz to the Nyquist rate, in
/// octaves (the closed form in one dimension: the area between the two cumulative distributions). Frames are
/// averaged with the mean of the two clips' energy shares as weight; a frame that is empty (or past the end) in
/// one clip only reads the whole axis. Blind to level by construction. An octave shift reads 1 for a pure tone and
/// about 0.5 for a bright saw, whose top harmonics stay at the Nyquist rate.
#[must_use]
#[allow(
    clippy::manual_midpoint,
    reason = "0.5·(a + b) is the textbook mean; f64::midpoint's code differs by target"
)]
pub fn sot(a: &Clip, b: &Clip) -> f64 {
    if let Some(v) = guard(a, b) {
        return v;
    }
    let bins = a.sot_bins;
    if bins < 2 {
        return 0.0;
    }
    let first = a.sot_n_fft / 2 + 1 - bins;
    // Octaves from each bin to the next.
    let step: Vec<f64> = (0..bins - 1)
        .map(|k| libm::log2((first + k + 1) as f64 / (first + k) as f64))
        .collect();
    let mut span = 0f64;
    for s in &step {
        span += s;
    }
    let frames = a.sot_share.len().max(b.sot_share.len());
    let mut total = 0f64;
    for t in 0..frames {
        let ea = a.sot_empty.get(t).copied().unwrap_or(true);
        let eb = b.sot_empty.get(t).copied().unwrap_or(true);
        let d = match (ea, eb) {
            (true, true) => 0.0,
            (true, false) | (false, true) => span,
            (false, false) => {
                let (p, q) = (
                    &a.sot_pmf[t * bins..(t + 1) * bins],
                    &b.sot_pmf[t * bins..(t + 1) * bins],
                );
                let (mut cdf, mut area) = (0f64, 0f64);
                for k in 0..bins - 1 {
                    cdf += f64::from(p[k]) - f64::from(q[k]);
                    area += cdf.abs() * step[k];
                }
                area
            }
        };
        let w = 0.5
            * (a.sot_share.get(t).copied().unwrap_or(0.0)
                + b.sot_share.get(t).copied().unwrap_or(0.0));
        total += w * d;
    }
    total
}

/// **`rms-env/1`** (Hayes et al.'s "RMS", as a distance): 1 minus the cosine similarity of the two clips' linear
/// RMS envelopes (40 ms Hann power window, 5 ms hop, not pooled), the shorter one continued with zeros. 0 to 1;
/// blind to level by construction.
#[must_use]
pub fn rms_env(a: &Clip, b: &Clip) -> f64 {
    if let Some(v) = guard(a, b) {
        return v;
    }
    let (mut dot, mut aa, mut bb) = (0f64, 0f64, 0f64);
    for t in 0..a.env.len().max(b.env.len()) {
        let x = a.env.get(t).copied().unwrap_or(0.0);
        let y = b.env.get(t).copied().unwrap_or(0.0);
        dot += x * y;
        aa += x * x;
        bb += y * y;
    }
    let norm = libm::sqrt(aa * bb);
    if norm > 0.0 {
        (1.0 - dot / norm).clamp(0.0, 1.0)
    } else if aa == bb {
        0.0
    } else {
        1.0
    }
}

/// **`modspec/1`** (experimental, this project's own; no published validation): the L1 distance between the two
/// clips' modulation spectra. A modulation spectrum is, for each of four groups of sixteen mel bands, the
/// magnitude FFT along time (10 ms frames, Hann, up to 2.56 s segments at half overlap) of the group's level
/// minus its mean, read from 0.5 to 30 Hz and divided by the clip's mean total level; magnitudes only, so a
/// wobble's phase does not count. A full-depth sinusoidal tremolo reads about 1 against a steady tone. Blind to
/// level by construction.
#[must_use]
pub fn modspec(a: &Clip, b: &Clip) -> f64 {
    if let Some(v) = guard(a, b) {
        return v;
    }
    let mut s = 0f64;
    for (x, y) in a.modspec.iter().zip(&b.modspec) {
        s += (x - y).abs();
    }
    s
}

/// One held-out measure, for member lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Measure {
    MfccDtw,
    Sot,
    RmsEnv,
    ModSpec,
}

impl Measure {
    /// Every measure, in id order of the evaluation's families (`docs/s2b-eval.md`).
    pub const ALL: [Measure; 4] = [
        Measure::MfccDtw,
        Measure::Sot,
        Measure::RmsEnv,
        Measure::ModSpec,
    ];

    /// The stable id a record or a report carries.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Measure::MfccDtw => MFCC_DTW,
            Measure::Sot => SOT,
            Measure::RmsEnv => RMS_ENV,
            Measure::ModSpec => MODSPEC,
        }
    }

    /// The measure with this id, if it is one of ours.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.id() == id)
    }

    /// The distance between two clips; lower is closer, 0 for identical clips.
    #[must_use]
    pub fn distance(self, a: &Clip, b: &Clip) -> f64 {
        match self {
            Measure::MfccDtw => mfcc_dtw(a, b),
            Measure::Sot => sot(a, b),
            Measure::RmsEnv => rms_env(a, b),
            Measure::ModSpec => modspec(a, b),
        }
    }
}

/// Several candidates ranked against one target ([`RANK_AGGREGATE`]).
#[derive(Clone, Debug, PartialEq)]
pub struct RankAggregate {
    /// The measures that voted, in the order given.
    pub members: Vec<Measure>,
    /// `scores[member][candidate]`: the member's distance from the target.
    pub scores: Vec<Vec<f64>>,
    /// `ranks[member][candidate]`: 0 is the closest; equal scores rank in index order.
    pub ranks: Vec<Vec<usize>>,
    /// Each candidate's ranks summed over the members.
    pub rank_sum: Vec<usize>,
    /// Candidate indices from the lowest rank sum up; equal sums in index order.
    pub order: Vec<usize>,
}

impl RankAggregate {
    /// The candidate with the lowest rank sum (the lower index on a tie); `None` without candidates.
    #[must_use]
    pub fn best(&self) -> Option<usize> {
        self.order.first().copied()
    }
}

/// Ranks of `scores`, 0 for the lowest; equal scores rank in index order, and NaN ranks last.
#[must_use]
pub fn ranks(scores: &[f64]) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..scores.len()).collect();
    // A stable sort on (is NaN, value): ties keep index order.
    idx.sort_by(|&i, &j| {
        (scores[i].is_nan(), scores[i])
            .partial_cmp(&(scores[j].is_nan(), scores[j]))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut out = vec![0; scores.len()];
    for (rank, i) in idx.into_iter().enumerate() {
        out[i] = rank;
    }
    out
}

/// The rank aggregate of scores already computed: `scores[member][candidate]`, one row per member. Rows shorter
/// than the longest are continued with NaN (ranked last).
#[must_use]
pub fn aggregate_scores(members: &[Measure], mut scores: Vec<Vec<f64>>) -> RankAggregate {
    let n = scores.iter().map(Vec::len).max().unwrap_or(0);
    scores.resize(members.len(), Vec::new());
    for row in &mut scores {
        row.resize(n, f64::NAN);
    }
    let ranks: Vec<Vec<usize>> = scores.iter().map(|s| ranks(s)).collect();
    let rank_sum: Vec<usize> = (0..n).map(|c| ranks.iter().map(|r| r[c]).sum()).collect();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&c| rank_sum[c]);
    RankAggregate {
        members: members.to_vec(),
        scores,
        ranks,
        rank_sum,
        order,
    }
}

/// Rank `candidates` against `target` by each measure in `members` and sum the ranks. The member list is the
/// caller's: the measure kept out of the pick (`docs/s2b-eval.md`, decision E5) is simply not in it.
#[must_use]
pub fn rank_aggregate(members: &[Measure], target: &Clip, candidates: &[Clip]) -> RankAggregate {
    let scores = members
        .iter()
        .map(|m| candidates.iter().map(|c| m.distance(target, c)).collect())
        .collect();
    aggregate_scores(members, scores)
}

#[cfg(test)]
mod tests;
