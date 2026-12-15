//! Harmonic snapshots (lane SNP, 2026-12-14): what a short window of a sound holds, in the terms the hidden `spectrum`
//! oscillator takes. `enth spectrum FILE@START` prints it (docs/agent-cli.md, "A spectrum from a sound").
//!
//! - **The pitch** is the caller's, or YIN's median over the window ([`crate::pitch::Yin`]), or, when YIN hears no
//!   period, the series that best explains the spectral peaks ([`crate::pitch::tonal_pitch`]); then it is refined by
//!   a least-squares fit through the harmonics that track it (never by more than the tolerance). When YIN and the
//!   peaks disagree, the reading whose harmonics explain more of the peaks' power wins; when YIN's harmonics are a
//!   sparse series without its fundamental (what inharmonic partials give against a low enough pitch), the sound is
//!   read against its lowest strong peak instead ([`PitchFrom::LowestPeak`]).
//! - **The harmonics** `k = 1 … 24`: each is the strongest local peak of a Blackman-Harris spectrum (4-term, side
//!   lobes at −92 dB; the window zero-padded 4×) within the tolerance of `k · f0`, its frequency refined by a
//!   golden-section search on the window's own DFT evaluated in f64 at any frequency, its amplitude `2·|X(f)| / Σw`.
//!   A harmonic whose nearest peak sits outside the tolerance but within three times it (and clear of the
//!   neighbours) is reported as **off pitch**: it does not belong to this source's harmonic series (an inharmonic
//!   partial, another instrument, a detuned layer). A harmonic whose peak does not stand [`DETECT_DB`] above the
//!   noise per bin, or lies more than [`RANGE_DB`] below the loudest harmonic, is **below the noise**.
//! - **The noise** beside harmonic `k`: the bins within one and a half harmonic spacings of `k · f0`, away from every
//!   harmonic's and every peak's main lobe, read as a mean (median / ln 2: bins of a noise spectrum are exponential)
//!   and turned into the power the noise has in a band one harmonic spacing wide, so it compares directly with the
//!   harmonics' powers (`A² / 2`). Its sum over the harmonics' bands against theirs is the harmonics-to-noise ratio.
//! - **The peaks**: every local maximum standing [`PEAK_DB`] above the local floor (a 20th-percentile curve over
//!   sixth-octave bands) and within [`PEAK_RANGE_DB`] of the strongest, each placed on the grid of `f0` (within the
//!   tolerance of a harmonic up to [`HARMONICS`], or of a higher one) or off it. The off-grid peaks are searched for
//!   a second harmonic series: the strongest apparent match could come from a different instrument. Strong off-grid
//!   peaks that form no such series are inharmonic partials ([`Concern::Inharmonic`]).
//!
//! Pure: f64 arithmetic, `libm`, and the scalar FFT path, so the same numbers on every platform. Sources: the window
//! is Harris's ("On the use of windows for harmonic analysis with the discrete Fourier transform", Proc. IEEE 66(1),
//! 1978); none ported.

use std::f64::consts::{LN_2, PI};

use realfft::num_complex::Complex32;

use crate::fft::{FftPath, FftPlanner};
use crate::pitch::{self, Pitch, Tonal, Yin};
use crate::units::cents;

/// The harmonics a snapshot reads: `spectrum`'s 24.
pub const HARMONICS: usize = 24;
/// The default tolerance: a harmonic further than this from `k · f0` does not track the pitch (cents).
pub const DEFAULT_TOLERANCE_CT: f64 = 20.0;
/// The widest tolerance a caller may give (cents).
pub const MAX_TOLERANCE_CT: f64 = 100.0;
/// The fewest samples a window may hold.
pub const MIN_WINDOW: usize = 1024;
/// The window must hold this many periods of `f0` for the harmonics' main lobes to stay apart.
pub const MIN_PERIODS: f64 = 8.0;
/// A harmonic counts when its peak stands this far above the noise per bin (dB).
pub const DETECT_DB: f64 = 10.0;
/// …and lies no further than this below the loudest harmonic (dB; the window's side lobes are at −92 dB).
pub const RANGE_DB: f64 = 80.0;
/// A free peak counts when it stands this far above the local floor (dB).
pub const PEAK_DB: f64 = 20.0;
/// …and lies no further than this below the strongest peak (dB).
pub const PEAK_RANGE_DB: f64 = 80.0;
/// The most free peaks kept (the strongest).
pub const MAX_PEAKS: usize = 64;
/// The lowest frequency read (Hz).
pub const LOW_HZ: f64 = 20.0;
/// The highest frequency read: `min(0.45 · rate, 20 kHz)`.
#[must_use]
pub fn band_top(sample_rate: f64) -> f64 {
    (0.45 * sample_rate).min(20_000.0)
}

/// A strong peak lies within 30 dB of the strongest (amplitude ratio).
const STRONG: f64 = 0.031_622_776_601_683_79;
/// Blackman-Harris, 4 terms, −92 dB side lobes.
const BH: [f64; 4] = [0.35875, 0.48829, 0.14128, 0.01168];
/// The main lobe's half width, in bins of the unpadded window.
const LOBE: f64 = 4.0;
/// Zero padding.
const PAD: usize = 4;
/// The largest FFT.
const MAX_FFT: usize = 1 << 19;
/// The floor curve's quantile, and what it is of an exponential's mean.
const FLOOR_Q: f64 = 0.2;
/// YIN's search range (Hz).
const YIN_RANGE: (f64, f64) = (40.0, 2000.0);

/// What a snapshot is asked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cfg {
    /// The fundamental, when the caller knows it (Hz); `None` to detect it.
    pub f0_hz: Option<f64>,
    /// A harmonic further than this from `k · f0` does not track the pitch (cents, 1 to 100).
    pub tolerance_ct: f64,
}

impl Default for Cfg {
    fn default() -> Self {
        Self {
            f0_hz: None,
            tolerance_ct: DEFAULT_TOLERANCE_CT,
        }
    }
}

/// Where the fundamental came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PitchFrom {
    /// The caller gave it.
    Given,
    /// YIN's median over the window.
    Yin,
    /// The series that best explains the spectral peaks (YIN heard no period, or its reading explains less).
    Peaks,
    /// The lowest strong peak: a detected pitch whose harmonics were a sparse series without its fundamental.
    LowestPeak,
}

/// What became of one harmonic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// A peak within the tolerance of `k · f0`: it belongs to this source's series.
    Tracks,
    /// The nearest peak is outside the tolerance: not this source's harmonic.
    OffPitch,
    /// No peak stands out of the noise there.
    BelowNoise,
    /// `k · f0` is above the band read.
    AboveBand,
}

/// One harmonic.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Harmonic {
    /// Its number, 1 … 24.
    pub k: usize,
    /// `k · f0` (Hz).
    pub expected_hz: f64,
    /// The peak's frequency (Hz), when one was found (tracking or off pitch).
    pub hz: Option<f64>,
    /// The peak's amplitude (a sinusoid's peak value; 0 when none was found).
    pub amp: f64,
    /// The peak's distance from `k · f0` (cents), when one was found.
    pub cents_off: Option<f64>,
    /// The noise's power in a band one harmonic spacing wide around `k · f0` (the units of `amp² / 2`).
    pub noise_power: f64,
    /// What became of it.
    pub status: Status,
}

/// Where a free peak sits against the grid of `f0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Within the tolerance of harmonic `k ≤ 24`.
    Harmonic(usize),
    /// Within the tolerance of a harmonic above 24.
    Beyond(usize),
    /// Off the grid.
    Off,
}

/// One spectral peak.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Peak {
    /// Its frequency (Hz).
    pub hz: f64,
    /// Its amplitude.
    pub amp: f64,
    /// Where it sits against the grid of `f0`.
    pub place: Place,
}

/// A second harmonic series among the off-grid peaks.
#[derive(Clone, Debug, PartialEq)]
pub struct OtherSeries {
    /// What the peaks' series reads ([`pitch::tonal_pitch`] on the off-grid peaks).
    pub tonal: Tonal,
    /// Its share of every peak's power.
    pub share: f64,
    /// How many off-grid peaks it explains.
    pub peaks: usize,
    /// Their frequencies (Hz).
    pub hz: Vec<f64>,
}

/// A snapshot of one window.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    /// The fundamental the harmonics are read against (refined; Hz).
    pub f0_hz: f64,
    /// The fundamental before refinement (given or detected; Hz).
    pub f0_start_hz: f64,
    /// Where it came from.
    pub from: PitchFrom,
    /// The detected pitch that was read again against the lowest strong peak ([`PitchFrom::LowestPeak`]; Hz).
    pub reread_from_hz: Option<f64>,
    /// YIN's reading of the window, when it heard a period.
    pub yin: Option<Pitch>,
    /// The series the peaks read, when one explains half their power.
    pub tonal: Option<Tonal>,
    /// Harmonics 1 … 24.
    pub harmonics: Vec<Harmonic>,
    /// The free peaks, strongest first.
    pub peaks: Vec<Peak>,
    /// Share of the peaks' power on harmonics 1 … 24 of `f0`.
    pub grid_share: f64,
    /// Share of the peaks' power on harmonics above 24 of `f0`.
    pub beyond_share: f64,
    /// A second series among the off-grid peaks.
    pub other: Option<OtherSeries>,
    /// The tracking harmonics' power (`Σ A² / 2`).
    pub harmonic_power: f64,
    /// The noise's power in the bands of harmonics 1 … 24 below the top of the band.
    pub noise_power: f64,
    /// The window's length in periods of `f0`.
    pub periods: f64,
    /// Samples at full scale (|x| ≥ 0.999).
    pub clipped: usize,
    /// The highest frequency read (Hz).
    pub band_top_hz: f64,
    /// The window's length (samples).
    pub len: usize,
}

impl Snapshot {
    /// The loudest tracking harmonic's amplitude (0 when none tracks).
    #[must_use]
    pub fn loudest(&self) -> f64 {
        self.harmonics
            .iter()
            .filter(|h| h.status == Status::Tracks)
            .map(|h| h.amp)
            .fold(0.0, f64::max)
    }

    /// The harmonics-to-noise ratio (dB) over the harmonics' bands; `None` with no tracking harmonic.
    #[must_use]
    pub fn hnr_db(&self) -> Option<f64> {
        (self.harmonic_power > 0.0).then(|| power_db(self.harmonic_power, self.noise_power))
    }
}

/// Something that makes a snapshot less certain. [`Concern::severe`] ones make it a weak reading.
#[derive(Clone, Debug, PartialEq)]
pub enum Concern {
    /// No harmonic of `f0` stands out of the noise.
    NoHarmonics,
    /// Two or more strong peaks (within 30 dB of the strongest) off the grid of `f0` and outside any second series
    /// hold this share of the peaks' power (0.25 or more): inharmonic partials a spectrum cannot hold (severe).
    Inharmonic { share: f64, partials: usize },
    /// Peaks off the grid of `f0` and outside any second series hold this share of the peaks' power (from 0.1;
    /// severe from 0.5): inharmonic partials or another sound.
    OffGrid { share: f64 },
    /// A second harmonic series among the off-grid peaks holds this share of the peaks' power: severe from 0.25, a
    /// concern from 0.05. The strongest apparent match could come from a different instrument.
    OtherSource {
        f0_hz: f64,
        share: f64,
        peaks: usize,
    },
    /// Harmonics above 24 hold this share of the peaks' power (from 0.05): `spectrum` plays 24.
    Beyond { share: f64 },
    /// The detected pitch was a sparse series without its fundamental; read against the lowest strong peak.
    Reread { from_hz: f64, to_hz: f64 },
    /// YIN and the peaks disagree by more than the tolerance; the one that explains more was used.
    Disagree { yin_hz: f64, peaks_hz: f64 },
    /// YIN heard no period; the pitch came from the peaks.
    NoPeriod,
    /// YIN's pitch moves inside the window (stability below 0.8: a glide or vibrato smears the harmonics).
    Unsteady { stability: f64 },
    /// The harmonics-to-noise ratio (dB): severe below 3, a concern below 15.
    Noisy { hnr_db: f64 },
    /// The window holds fewer than [`MIN_PERIODS`] periods: neighbouring harmonics' lobes overlap (severe).
    FewPeriods { periods: f64, need_s: f64 },
    /// Samples at full scale: clipping adds harmonics of its own.
    Clipped { samples: usize },
}

impl Concern {
    /// Whether it makes the reading weak.
    #[must_use]
    pub fn severe(&self) -> bool {
        match self {
            Concern::NoHarmonics | Concern::FewPeriods { .. } | Concern::Inharmonic { .. } => true,
            Concern::OffGrid { share } => *share >= 0.5,
            Concern::OtherSource { share, .. } => *share >= 0.25,
            Concern::Noisy { hnr_db } => *hnr_db < 3.0,
            _ => false,
        }
    }
}

impl Snapshot {
    /// What makes this snapshot less certain, in a fixed order.
    #[must_use]
    pub fn concerns(&self) -> Vec<Concern> {
        let mut out = Vec::new();
        if self.harmonic_power <= 0.0 {
            out.push(Concern::NoHarmonics);
        }
        // The off-grid power that no second series explains, and its strong peaks.
        let other_hz: &[f64] = self.other.as_ref().map_or(&[], |o| o.hz.as_slice());
        let total: f64 = self.peaks.iter().map(|p| p.amp * p.amp).sum();
        let strongest = self.peaks.iter().map(|p| p.amp).fold(0.0, f64::max);
        let lone: Vec<&Peak> = self
            .peaks
            .iter()
            .filter(|p| p.place == Place::Off && !other_hz.contains(&p.hz))
            .collect();
        let residual = if total > 0.0 {
            lone.iter().map(|p| p.amp * p.amp).sum::<f64>() / total
        } else {
            0.0
        };
        let strong = lone.iter().filter(|p| p.amp >= strongest * STRONG).count();
        if residual >= 0.25 && strong >= 2 {
            out.push(Concern::Inharmonic {
                share: residual,
                partials: strong,
            });
        } else if residual >= 0.1 {
            out.push(Concern::OffGrid { share: residual });
        }
        if let Some(o) = &self.other
            && o.share >= 0.05
        {
            out.push(Concern::OtherSource {
                f0_hz: o.tonal.f0_hz,
                share: o.share,
                peaks: o.peaks,
            });
        }
        if self.beyond_share >= 0.05 {
            out.push(Concern::Beyond {
                share: self.beyond_share,
            });
        }
        if let Some(from_hz) = self.reread_from_hz {
            out.push(Concern::Reread {
                from_hz,
                to_hz: self.f0_hz,
            });
        }
        if let (Some(y), Some(t)) = (&self.yin, &self.tonal)
            && self.from != PitchFrom::Given
            && cents(y.f0_hz, t.f0_hz).abs() > DEFAULT_TOLERANCE_CT
        {
            out.push(Concern::Disagree {
                yin_hz: y.f0_hz,
                peaks_hz: t.f0_hz,
            });
        }
        if self.yin.is_none() && self.from == PitchFrom::Peaks {
            out.push(Concern::NoPeriod);
        }
        if let Some(y) = &self.yin
            && y.stability < 0.8
        {
            out.push(Concern::Unsteady {
                stability: y.stability,
            });
        }
        if let Some(hnr) = self.hnr_db()
            && hnr < 15.0
        {
            out.push(Concern::Noisy { hnr_db: hnr });
        }
        if self.periods < MIN_PERIODS {
            out.push(Concern::FewPeriods {
                periods: self.periods,
                need_s: MIN_PERIODS / self.f0_hz,
            });
        }
        if self.clipped > 0 {
            out.push(Concern::Clipped {
                samples: self.clipped,
            });
        }
        out
    }
}

/// Why a window cannot be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Fewer than [`MIN_WINDOW`] samples.
    TooShort(usize),
    /// Nothing above −120 dBFS.
    Silent,
    /// No fundamental: YIN hears no period and no series explains the peaks.
    NoPitch,
    /// The given fundamental is not a frequency in the band.
    BadPitch,
}

/// `10·log10(a / b)`, with silence at −200 dB.
#[must_use]
pub fn power_db(a: f64, b: f64) -> f64 {
    if a <= 0.0 {
        return -200.0;
    }
    if b <= 0.0 {
        return 200.0;
    }
    10.0 * libm::log10(a / b)
}

/// `20·log10(a / b)` for amplitudes, with silence at −200 dB.
#[must_use]
pub fn amp_db(a: f64, b: f64) -> f64 {
    if a <= 0.0 {
        return -200.0;
    }
    if b <= 0.0 {
        return 200.0;
    }
    20.0 * libm::log10(a / b)
}

/// The window, its spectrum and the measurements made on them.
pub struct Spectrum {
    rate: f64,
    /// The windowed samples, in f64.
    xw: Vec<f64>,
    /// `Σ w`.
    sum_w: f64,
    /// `Σ w²`.
    sum_w2: f64,
    /// `|X|²` of the zero-padded spectrum.
    power: Vec<f64>,
    /// Hz per padded bin.
    bin_hz: f64,
    /// Hz per window bin (`rate / len`).
    win_hz: f64,
    /// The floor curve: the noise's mean `|X|²` per bin, from a low quantile over sixth-octave bands.
    floor: Vec<f64>,
}

impl std::fmt::Debug for Spectrum {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Spectrum")
            .field("len", &self.xw.len())
            .field("fft", &((self.power.len() - 1) * 2))
            .finish_non_exhaustive()
    }
}

impl Spectrum {
    /// The Blackman-Harris spectrum of `x` (the whole slice is the window).
    ///
    /// # Panics
    /// If `x` is shorter than [`MIN_WINDOW`].
    #[must_use]
    pub fn new(planner: &mut FftPlanner, x: &[f32], sample_rate: f64) -> Self {
        let len = x.len();
        assert!(
            len >= MIN_WINDOW,
            "a window holds at least {MIN_WINDOW} samples"
        );
        let w: Vec<f64> = (0..len)
            .map(|n| {
                let t = 2.0 * PI * n as f64 / len as f64;
                BH[0] - BH[1] * libm::cos(t) + BH[2] * libm::cos(2.0 * t)
                    - BH[3] * libm::cos(3.0 * t)
            })
            .collect();
        let xw: Vec<f64> = x.iter().zip(&w).map(|(s, w)| f64::from(*s) * w).collect();
        let sum_w: f64 = w.iter().sum();
        let sum_w2: f64 = w.iter().map(|v| v * v).sum();
        let n = (len * PAD)
            .next_power_of_two()
            .min(MAX_FFT)
            .max(len.next_power_of_two());
        let fft = planner.forward(n);
        let mut input = vec![0f32; n];
        for (o, v) in input.iter_mut().zip(&xw) {
            *o = *v as f32;
        }
        let mut out = vec![Complex32::new(0.0, 0.0); fft.bins()];
        let mut scratch = fft.make_scratch();
        fft.forward(&mut input, &mut out, &mut scratch);
        let power: Vec<f64> = out.iter().map(|c| f64::from(c.norm_sqr())).collect();
        let bin_hz = sample_rate / n as f64;
        let win_hz = sample_rate / len as f64;
        let floor = floor_curve(&power, bin_hz, win_hz);
        Self {
            rate: sample_rate,
            xw,
            sum_w,
            sum_w2,
            power,
            bin_hz,
            win_hz,
            floor,
        }
    }

    /// The window's length (samples).
    #[must_use]
    pub fn len(&self) -> usize {
        self.xw.len()
    }

    /// Always false: a window holds at least [`MIN_WINDOW`] samples.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.xw.is_empty()
    }

    /// `|X(f)|²` of the window at any frequency, in f64 (a phasor recurrence; `libm` for its step).
    #[must_use]
    pub fn power_at(&self, hz: f64) -> f64 {
        let theta = 2.0 * PI * hz / self.rate;
        let (c, s) = (libm::cos(theta), libm::sin(theta));
        let (mut zr, mut zi) = (1.0f64, 0.0f64);
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (n, &v) in self.xw.iter().enumerate() {
            re += v * zr;
            im += v * zi;
            let nr = zr * c + zi * s;
            let ni = zi * c - zr * s;
            zr = nr;
            zi = ni;
            // Hold the phasor on the unit circle (the rounding would otherwise grow it by about n·ε).
            if n % 4096 == 4095 {
                let g = 1.5 - f64::midpoint(zr * zr, zi * zi);
                zr *= g;
                zi *= g;
            }
        }
        re * re + im * im
    }

    /// The amplitude of a sinusoid whose peak `|X|²` is `power`.
    #[must_use]
    pub fn amp_of(&self, power: f64) -> f64 {
        2.0 * power.max(0.0).sqrt() / self.sum_w
    }

    /// The frequency and `|X|²` of the peak near `hz`, refined within one padded bin by a golden-section search.
    #[must_use]
    pub fn refine(&self, hz: f64) -> (f64, f64) {
        let gr = 0.5 * (5f64.sqrt() - 1.0);
        let (mut a, mut b) = (hz - self.bin_hz, hz + self.bin_hz);
        let mut c = b - gr * (b - a);
        let mut d = a + gr * (b - a);
        let (mut fc, mut fd) = (self.power_at(c), self.power_at(d));
        for _ in 0..28 {
            if fc > fd {
                b = d;
                d = c;
                fd = fc;
                c = b - gr * (b - a);
                fc = self.power_at(c);
            } else {
                a = c;
                c = d;
                fc = fd;
                d = a + gr * (b - a);
                fd = self.power_at(d);
            }
        }
        let f = f64::midpoint(a, b);
        (f, self.power_at(f))
    }

    fn bin(&self, hz: f64) -> usize {
        (libm::round(hz / self.bin_hz).max(0.0) as usize).min(self.power.len() - 1)
    }

    fn hz(&self, bin: usize) -> f64 {
        bin as f64 * self.bin_hz
    }

    /// The highest local maximum of the padded spectrum in `[lo, hi]` Hz, as a bin.
    fn local_max(&self, lo: f64, hi: f64) -> Option<usize> {
        let (a, b) = (self.bin(lo).max(1), self.bin(hi).min(self.power.len() - 2));
        let mut best: Option<usize> = None;
        for i in a..=b {
            let p = self.power[i];
            if p >= self.power[i - 1]
                && p >= self.power[i + 1]
                && best.is_none_or(|j| p > self.power[j])
            {
                best = Some(i);
            }
        }
        best
    }

    /// The noise's mean `|X|²` per bin near `centre` (Hz): the bins within one and a half harmonic spacings `f0`
    /// (three bands pooled, for a steadier reading) and away from the lobes of every multiple of `f0` and every
    /// frequency in `avoid`, as median / ln 2; the floor curve when too few bins are left.
    fn noise_near(&self, centre: f64, f0: f64, avoid: &[f64]) -> f64 {
        let keep = (LOBE + 1.0) * self.win_hz;
        let (a, b) = (
            self.bin((centre - 1.5 * f0).max(LOW_HZ)),
            self.bin(centre + 1.5 * f0),
        );
        let mut vals: Vec<f64> = (a..=b)
            .filter(|&i| {
                let f = self.hz(i);
                let h = libm::round(f / f0);
                (f - h * f0).abs() > keep && avoid.iter().all(|p| (f - p).abs() > keep)
            })
            .map(|i| self.power[i])
            .collect();
        if vals.len() < 8 {
            return self.floor[self.bin(centre)];
        }
        vals.sort_by(f64::total_cmp);
        vals[vals.len() / 2] / LN_2
    }

    /// Noise power (the units of `A² / 2`) in a band `width` Hz wide whose mean `|X|²` per bin is `per_bin`.
    fn band_power(&self, per_bin: f64, width: f64) -> f64 {
        2.0 * per_bin * width / (self.rate * self.sum_w2)
    }

    /// Every free peak: local maxima over ±2 window bins standing [`PEAK_DB`] above the floor curve and within
    /// [`PEAK_RANGE_DB`] of the strongest, between [`LOW_HZ`] and the top of the band; the strongest
    /// [`MAX_PEAKS`], refined. Each is `(hz, |X|²)`.
    #[must_use]
    pub fn peaks(&self) -> Vec<(f64, f64)> {
        let reach = (2.0 * self.win_hz / self.bin_hz).ceil().max(1.0) as usize;
        let (a, b) = (
            self.bin(LOW_HZ).max(reach),
            self.bin(band_top(self.rate))
                .min(self.power.len() - 1 - reach),
        );
        let over = libm::pow(10.0, PEAK_DB / 10.0);
        let mut found: Vec<usize> = Vec::new();
        for i in a..=b {
            let p = self.power[i];
            if p < self.floor[i] * over || p <= 0.0 {
                continue;
            }
            let lo = i - reach;
            let hi = i + reach;
            // The highest bin of its neighbourhood (the lower index wins a tie).
            if (lo..i).all(|j| self.power[j] < p) && (i + 1..=hi).all(|j| self.power[j] <= p) {
                found.push(i);
            }
        }
        let top = found.iter().map(|&i| self.power[i]).fold(0.0, f64::max);
        let range = libm::pow(10.0, -PEAK_RANGE_DB / 10.0);
        found.retain(|&i| self.power[i] >= top * range);
        found.sort_by(|&x, &y| self.power[y].total_cmp(&self.power[x]).then(x.cmp(&y)));
        found.truncate(MAX_PEAKS);
        found.into_iter().map(|i| self.refine(self.hz(i))).collect()
    }
}

/// The noise's mean `|X|²` per bin across the spectrum: a [`FLOOR_Q`] quantile over bands a sixth of an octave wide
/// (at least 24 window bins), divided by what that quantile is of an exponential's mean.
fn floor_curve(power: &[f64], bin_hz: f64, win_hz: f64) -> Vec<f64> {
    let mut floor = vec![0.0; power.len()];
    let scale = -libm::log(1.0 - FLOOR_Q);
    let mut lo = 0usize;
    while lo < power.len() {
        let f = lo as f64 * bin_hz;
        let width = (0.23 * f).max(24.0 * win_hz);
        let hi = (lo + (width / bin_hz).ceil().max(1.0) as usize).min(power.len());
        let mut v: Vec<f64> = power[lo..hi].to_vec();
        v.sort_by(f64::total_cmp);
        let q = v[((v.len() - 1) as f64 * FLOOR_Q) as usize] / scale;
        floor[lo..hi].fill(q.max(f64::MIN_POSITIVE));
        lo = hi;
    }
    floor
}

/// YIN's reading of `x`: the median of the voiced frames (`None` when the window is too short or unvoiced).
fn yin_pitch(planner: &mut FftPlanner, x: &[f32], sample_rate: f64) -> Option<Pitch> {
    let want = (2.0 * sample_rate / YIN_RANGE.0).ceil() as usize;
    let mut frame = want.next_power_of_two();
    while frame > x.len() && frame > MIN_WINDOW {
        frame /= 2;
    }
    if frame > x.len() {
        return None;
    }
    let f_min = (2.0 * sample_rate / frame as f64).max(YIN_RANGE.0);
    let mut yin = Yin::new(planner, sample_rate, frame, f_min, YIN_RANGE.1);
    let track = yin.track(x, (frame / 4).max(1));
    let loud = vec![true; track.len()];
    pitch::summarise(&track, &loud)
}

/// Read one harmonic of `f0`. A peak counts when it stands [`DETECT_DB`] above the noise per bin and above `least`
/// (`|X|²`); the nearest counting peak within the tolerance tracks, else the strongest within three times it (clear
/// of the neighbours' lobes) is off pitch.
fn harmonic(
    spec: &Spectrum,
    k: usize,
    f0: f64,
    tol_ct: f64,
    avoid: &[f64],
    least: f64,
) -> Harmonic {
    let expected = k as f64 * f0;
    let top = band_top(spec.rate);
    let noise_bin = spec.noise_near(expected, f0, avoid);
    let noise_power = spec.band_power(noise_bin, f0);
    let none = |status| Harmonic {
        k,
        expected_hz: expected,
        hz: None,
        amp: 0.0,
        cents_off: None,
        noise_power,
        status,
    };
    if expected > top {
        return none(Status::AboveBand);
    }
    let ratio = |ct: f64| libm::exp2(ct / 1200.0);
    // Clear of the neighbours' main lobes.
    let clear = (0.5 * f0 - LOBE * spec.win_hz).max(spec.bin_hz);
    let near = (expected * (ratio(tol_ct) - 1.0))
        .max(spec.bin_hz)
        .min(clear);
    let wide = (expected * (ratio(3.0 * tol_ct) - 1.0))
        .min(clear)
        .max(near);
    let detect = libm::pow(10.0, DETECT_DB / 10.0);
    let counts = |reach: f64| -> Option<(f64, f64)> {
        let bin = spec.local_max(expected - reach, expected + reach)?;
        let (hz, power) = spec.refine(spec.hz(bin));
        (power >= noise_bin * detect && power >= least).then_some((hz, power))
    };
    let Some((hz, power)) = counts(near).or_else(|| counts(wide)) else {
        return none(Status::BelowNoise);
    };
    let off = cents(hz, expected);
    Harmonic {
        k,
        expected_hz: expected,
        hz: Some(hz),
        amp: spec.amp_of(power),
        cents_off: Some(off),
        noise_power,
        status: if off.abs() <= tol_ct {
            Status::Tracks
        } else {
            Status::OffPitch
        },
    }
}

/// Read harmonics 1 … 24 of `f0` (`least` as in [`harmonic`]).
fn harmonics(spec: &Spectrum, f0: f64, tol_ct: f64, avoid: &[f64], least: f64) -> Vec<Harmonic> {
    (1..=HARMONICS)
        .map(|k| harmonic(spec, k, f0, tol_ct, avoid, least))
        .collect()
}

/// The least-squares fundamental through the tracking harmonics (weights `A²`): `Σ w·k·f_k / Σ w·k²`.
fn fit_f0(hs: &[Harmonic]) -> Option<f64> {
    let (mut num, mut den) = (0.0, 0.0);
    for h in hs.iter().filter(|h| h.status == Status::Tracks) {
        let (Some(f), k) = (h.hz, h.k as f64) else {
            continue;
        };
        let w = h.amp * h.amp;
        num += w * k * f;
        den += w * k * k;
    }
    (den > 0.0).then(|| num / den)
}

/// Read the harmonics against `f0_start`, refined twice by [`fit_f0`] (never by more than the tolerance).
fn read(
    spec: &Spectrum,
    f0_start: f64,
    tol: f64,
    avoid: &[f64],
    least: f64,
) -> (f64, Vec<Harmonic>) {
    let mut f0 = f0_start;
    for _ in 0..2 {
        let hs = harmonics(spec, f0, tol, avoid, least);
        match fit_f0(&hs) {
            Some(f) if cents(f, f0_start).abs() <= tol => f0 = f,
            _ => break,
        }
    }
    (f0, harmonics(spec, f0, tol, avoid, least))
}

/// The tracking harmonics' share of the peaks' power `total` (`Σ A²`).
fn explained(hs: &[Harmonic], total: f64) -> f64 {
    if total <= 0.0 {
        return 0.0;
    }
    hs.iter()
        .filter(|h| h.status == Status::Tracks)
        .map(|h| h.amp * h.amp)
        .sum::<f64>()
        / total
}

/// Whether the tracking harmonics are a sparse series without its fundamental: the lowest is above 1 and fewer than
/// half of the harmonics from the lowest to the highest track. What YIN reads on an inharmonic sound, whose
/// partials a low enough fundamental always approximates.
#[must_use]
pub fn sparse_without_fundamental(hs: &[Harmonic]) -> bool {
    let ks: Vec<usize> = hs
        .iter()
        .filter(|h| h.status == Status::Tracks)
        .map(|h| h.k)
        .collect();
    let (Some(&lo), Some(&hi)) = (ks.first(), ks.last()) else {
        return false;
    };
    lo >= 2 && ks.len() >= 2 && (ks.len() as f64) < 0.5 * (hi - lo + 1) as f64
}

/// Where a peak at `hz` sits against the grid of `f0`.
#[must_use]
pub fn place(hz: f64, f0: f64, tol_ct: f64) -> Place {
    let h = libm::round(hz / f0);
    if h < 1.0 || cents(hz, h * f0).abs() > tol_ct {
        return Place::Off;
    }
    let k = h as usize;
    if k <= HARMONICS {
        Place::Harmonic(k)
    } else {
        Place::Beyond(k)
    }
}

/// Take a snapshot of `x` (one window, mono) at `sample_rate`.
///
/// The pitch: the caller's; else YIN's and the peaks' when they agree within the tolerance; else whichever of the
/// two explains more of the peaks' power through its tracking harmonics (YIN on a tie). A detected pitch whose
/// tracking harmonics are [`sparse_without_fundamental`] is read again against the lowest peak within 30 dB of the
/// strongest ([`PitchFrom::LowestPeak`]).
///
/// # Errors
/// [`Error::TooShort`], [`Error::Silent`], [`Error::NoPitch`], [`Error::BadPitch`].
pub fn snapshot(x: &[f32], sample_rate: f64, cfg: &Cfg) -> Result<Snapshot, Error> {
    if x.len() < MIN_WINDOW {
        return Err(Error::TooShort(x.len()));
    }
    let energy: f64 = x.iter().map(|v| f64::from(*v) * f64::from(*v)).sum::<f64>() / x.len() as f64;
    if energy < 1e-12 {
        return Err(Error::Silent);
    }
    let tol = cfg.tolerance_ct.clamp(1.0, MAX_TOLERANCE_CT);
    let top = band_top(sample_rate);
    let mut planner = FftPlanner::new(FftPath::Scalar);
    let spec = Spectrum::new(&mut planner, x, sample_rate);
    let raw = spec.peaks();
    let band: f64 = {
        let (a, b) = (spec.bin(LOW_HZ), spec.bin(top));
        spec.power[a..=b].iter().sum()
    };
    let peak_power: f64 = raw.iter().map(|p| p.1).sum();
    let strongest = raw.iter().map(|p| p.1).fold(0.0, f64::max);
    let least = strongest * libm::pow(10.0, -RANGE_DB / 10.0);
    let tonal_peaks: Vec<pitch::Peak> = raw
        .iter()
        .map(|&(hz, power)| pitch::Peak { hz, power })
        .collect();
    // The peaks' share of the band: a sinusoid's bins sum to its peak |X|² times n·Σw² / (Σw)² (Parseval).
    let lobe = (spec.rate / spec.bin_hz) * spec.sum_w2 / (spec.sum_w * spec.sum_w);
    let share = if band > 0.0 {
        (peak_power * lobe / band).min(1.0)
    } else {
        0.0
    };
    let tonal = pitch::tonal_pitch(&tonal_peaks, share, spec.win_hz);
    let yin = yin_pitch(&mut planner, x, sample_rate);
    let avoid: Vec<f64> = raw.iter().map(|p| p.0).collect();
    let total: f64 = raw
        .iter()
        .map(|p| {
            let a = spec.amp_of(p.1);
            a * a
        })
        .sum();
    let (f0_start, from) = match (cfg.f0_hz, &yin, &tonal) {
        (Some(f), _, _) => {
            if !(f.is_finite() && (LOW_HZ..=top).contains(&f)) {
                return Err(Error::BadPitch);
            }
            (f, PitchFrom::Given)
        }
        (None, Some(y), Some(t)) if cents(y.f0_hz, t.f0_hz).abs() > tol => {
            let by_yin = explained(&read(&spec, y.f0_hz, tol, &avoid, least).1, total);
            let by_peaks = explained(&read(&spec, t.f0_hz, tol, &avoid, least).1, total);
            if by_peaks > by_yin + 0.02 {
                (t.f0_hz, PitchFrom::Peaks)
            } else {
                (y.f0_hz, PitchFrom::Yin)
            }
        }
        (None, Some(y), _) => (y.f0_hz, PitchFrom::Yin),
        (None, None, Some(t)) => (t.f0_hz, PitchFrom::Peaks),
        (None, None, None) => return Err(Error::NoPitch),
    };
    let (mut f0_start, mut from) = (f0_start, from);
    let (mut f0, mut hs) = read(&spec, f0_start, tol, &avoid, least);
    let mut reread = None;
    if from != PitchFrom::Given && sparse_without_fundamental(&hs) {
        let floor30 = strongest * STRONG * STRONG;
        let lowest = raw
            .iter()
            .filter(|p| p.1 >= floor30)
            .map(|p| p.0)
            .fold(f64::INFINITY, f64::min);
        if lowest.is_finite() && cents(lowest, f0).abs() > tol {
            reread = Some(f0);
            f0_start = lowest;
            from = PitchFrom::LowestPeak;
            (f0, hs) = read(&spec, lowest, tol, &avoid, least);
        }
    }
    let harmonic_power: f64 = hs
        .iter()
        .filter(|h| h.status == Status::Tracks)
        .map(|h| 0.5 * h.amp * h.amp)
        .sum();
    let noise_power: f64 = hs
        .iter()
        .filter(|h| h.status != Status::AboveBand)
        .map(|h| h.noise_power)
        .sum();
    let peaks: Vec<Peak> = raw
        .iter()
        .map(|&(hz, power)| Peak {
            hz,
            amp: spec.amp_of(power),
            place: place(hz, f0, tol),
        })
        .collect();
    let sum_of = |pred: &dyn Fn(&Place) -> bool| -> f64 {
        peaks
            .iter()
            .filter(|p| pred(&p.place))
            .map(|p| p.amp * p.amp)
            .sum::<f64>()
    };
    let (grid_share, beyond_share) = if total > 0.0 {
        (
            sum_of(&|p| matches!(p, Place::Harmonic(_))) / total,
            sum_of(&|p| matches!(p, Place::Beyond(_))) / total,
        )
    } else {
        (0.0, 0.0)
    };
    let other = other_series(&peaks, total, share, spec.win_hz, tol);
    let clipped = x.iter().filter(|v| v.abs() >= 0.999).count();
    Ok(Snapshot {
        f0_hz: f0,
        f0_start_hz: f0_start,
        from,
        reread_from_hz: reread,
        yin,
        tonal,
        harmonics: hs,
        peaks,
        grid_share,
        beyond_share,
        other,
        harmonic_power,
        noise_power,
        periods: x.len() as f64 * f0 / sample_rate,
        clipped,
        band_top_hz: top,
        len: x.len(),
    })
}

/// A harmonic series among the off-grid peaks, when one explains half their power.
fn other_series(
    peaks: &[Peak],
    total: f64,
    share: f64,
    bin_hz: f64,
    tol_ct: f64,
) -> Option<OtherSeries> {
    let off: Vec<pitch::Peak> = peaks
        .iter()
        .filter(|p| p.place == Place::Off)
        .map(|p| pitch::Peak {
            hz: p.hz,
            power: p.amp * p.amp,
        })
        .collect();
    let off_power: f64 = off.iter().map(|p| p.power).sum();
    if off.is_empty() || total <= 0.0 {
        return None;
    }
    let tonal = pitch::tonal_pitch(&off, share * off_power / total, bin_hz)?;
    let tol = tol_ct.max(DEFAULT_TOLERANCE_CT);
    let explained: Vec<&pitch::Peak> = off
        .iter()
        .filter(|p| place(p.hz, tonal.f0_hz, tol) != Place::Off)
        .collect();
    // A sparse series without its fundamental is what any set of inharmonic partials gives against a low enough
    // fundamental: not a second instrument.
    let mut ks: Vec<usize> = explained
        .iter()
        .map(|p| libm::round(p.hz / tonal.f0_hz) as usize)
        .collect();
    ks.sort_unstable();
    ks.dedup();
    if let (Some(&lo), Some(&hi)) = (ks.first(), ks.last())
        && lo >= 2
        && ks.len() >= 2
        && (ks.len() as f64) < 0.5 * (hi - lo + 1) as f64
    {
        return None;
    }
    let power: f64 = explained.iter().map(|p| p.power).sum();
    Some(OtherSeries {
        share: power / total,
        peaks: explained.len(),
        hz: explained.iter().map(|p| p.hz).collect(),
        tonal,
    })
}

pub mod bank;

#[cfg(test)]
mod tests;
