//! **Lane PHR (2026-12-15).** The phrase judge behind `enth phrase judge|rank|refine`: a patch scored over several
//! windows of one played phrase against a target that may be a full mix, listening only where the instrument lives
//! (docs/sola-recreation-wishlist.md, item 3; docs/agent-cli.md, "Judging a patch in a phrase"; docs/dsp/match.md,
//! "The phrase objective"). Pure functions, no I/O: the command reads, renders and writes; this turns signals into
//! readings.
//!
//! **What is compared.** Each window is a span of the performance with a focus and a role:
//!
//! - the **focus** is a channel (mid or side), a band, and optionally the **partials** of the played pitch: narrow
//!   bands that follow every harmonic of every sounding note (its key, cents, own curve and the bend, from the
//!   performance, or an explicit contour), `width_cents` wide but never wider than half the way to the nearest other
//!   partial of any sounding note (so a chord leaves room between its notes' partials), nor narrower than four FFT
//!   bins. Energy between the partials (another instrument, a singer's hiss) is not scored;
//! - the **role** is `reward` (closer to the target is better) or `protect` (the candidate must stay close to a
//!   rendering of the current patch, the reference, there).
//!
//! **The reading.** A short-time spectrum (periodic Hann, the scalar FFT path) of each signal over the window. With
//! partials, each cell is one harmonic of one voice in one frame: its energy `on` (the bins of its band), the median
//! energy per bin of the gaps on either side (`floor`, the local level between harmonics), and the **partial's own
//! energy** `excess = max(on − floor · width, 0)`: what stands above the energy between the harmonics. A target cell
//! is **supported** when its partial stands [`SUPPORT_DB`] above that floor, **quiet** when nothing at all is there
//! (50 dB under the window's strongest partial: the instrument does not make this harmonic, and nothing hides it),
//! and otherwise **masked** (something else fills the band there: we cannot tell what the instrument does). Cells
//! where a second harmonic family's partial lands are **ambiguous**. Only supported and quiet cells are scored.
//! Without partials, a cell is a third-octave band (merged to at least two bins) in one frame.
//!
//! **The distance** of a window is the mean absolute difference, in dB, between the two sides' scored cells after
//! each side is scaled so that its scored energy sums to one (so gain alone changes nothing), each cell held above
//! −60 dB of that total and each difference capped at [`CAP_DB`]: "on average the candidate's partials are 4.2 dB
//! off the target's". Its id is [`METRIC_PARTIALS`] or [`METRIC_BAND`].
//!
//! **What else is read**, to make cheating visible and keep the uncertainty: the absolute level difference on the
//! scored cells (`level_db`), the candidate's pitch against the performance (the median over partials and frames of
//! each partial's peak within ±150 cents, refined by a parabola, against where the performance puts it; and energy
//! at the half-way points, a sub-octave),
//! how much energy the candidate puts between the partials against what the target has there (`drown_db`), the
//! target's evidence (the share of the band's energy on the partials against the share they cover), another harmonic
//! family in what is left between the partials (a per-frame harmonic-contrast search; its fundamental is an
//! estimate), and collisions (partials the target has and the candidate lacks, and the reverse).
//!
//! Deterministic: `f64` sums in a fixed order, `libm` through `enth_dsp::util::math`, the scalar FFT path, medians by
//! `total_cmp`; a judgement is a pure function of its inputs, so a pool of any size gives the same numbers.

pub mod zoom;

use std::fmt::Write as _;
use std::sync::Arc;

use enth_analysis::fft::{FftPath, FftPlanner, RealFft, hann};
use enth_dsp::util::math;

/// The rate everything is judged at: enth renders at 48 kHz, and a target at another rate is resampled first.
pub const RATE: u32 = 48_000;
const RATE_F: f64 = 48_000.0;

/// The distance's id with a partial focus.
pub const METRIC_PARTIALS: &str = "phrase-partials-db/1";
/// The distance's id with a band focus.
pub const METRIC_BAND: &str = "phrase-band-db/1";
/// The largest difference one cell can add (dB).
pub const CAP_DB: f64 = 40.0;
/// Each side's cells are held above this share of its scored energy (−60 dB).
const FLOOR_REL: f64 = 1e-6;
/// A target partial is supported when it stands this far above the energy between the harmonics (dB per bin).
pub const SUPPORT_DB: f64 = 6.0;
/// A target cell is quiet when its band holds less than this share of the window's strongest partial (−50 dB).
const QUIET_REL: f64 = 1e-5;
/// A second harmonic family is reported when its partials stand this far above its gaps on average (dB).
pub const FAMILY_MIN_DB: f64 = 8.0;
/// ... in at least this share of the window's frames ...
pub const FAMILY_MIN_FRAMES: f64 = 0.2;
/// ... holding at least this share of the band's energy.
pub const FAMILY_MIN_SHARE: f64 = 0.01;
/// The candidate's notes count as changed beyond this many cents.
pub const NOTES_CENTS: f64 = 20.0;
/// A sub-octave counts when the half-way points hold energy within this many dB of the partials.
const SUB_OCTAVE_DB: f64 = -15.0;
/// `louder` beyond this many dB over the target's partials.
pub const LOUDER_DB: f64 = 3.0;
/// ... and this many dB over the reference, when there is one.
pub const REF_LOUDER_DB: f64 = 1.5;
/// `gain_only`: every reward distance within this many dB of the reference's, and the level off by more than
/// [`REF_LOUDER_DB`].
pub const GAIN_ONLY_DB: f64 = 0.05;
/// `drowns`: with its partials at the target's level, the candidate puts this much more energy between the partials
/// than the whole target has there over the window (dB), and as much more than the reference does when there is
/// one. A faithful copy of the instrument stays at or under 0 dB (the target's energy there is the instrument's
/// own plus everything else). A band focus has no "between": its `louder` flag is the guard there.
pub const DROWN_DB: f64 = 3.0;
/// A protect window's penalty per dB over its bounds.
pub const PROTECT_SLOPE: f64 = 4.0;
/// How far the pitch reading looks from each expected partial (cents).
const PITCH_SPAN: i32 = 150;

/// Which signal of a stereo pair a window listens to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    /// `(L + R) / 2`.
    Mid,
    /// `(L − R) / 2`: what is only in the sides.
    Side,
}

impl Channel {
    /// Its name in the output.
    pub const fn name(self) -> &'static str {
        match self {
            Channel::Mid => "mid",
            Channel::Side => "side",
        }
    }
}

/// A partial focus: narrow bands that follow the harmonics of the played pitch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Partials {
    /// Each partial's band, in cents (full width).
    pub width_cents: f64,
    /// The highest harmonic followed.
    pub max_harmonic: u32,
    /// Semitones added to the contour (an instrument that sounds an octave under its notes: −12).
    pub transpose_st: f64,
    /// How long a released note's partials are still followed (s).
    pub tail_s: f64,
}

/// What a window listens to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Focus {
    /// The band's low edge (Hz).
    pub lo_hz: f64,
    /// The band's high edge (Hz).
    pub hi_hz: f64,
    /// Mid or side.
    pub channel: Channel,
    /// The partials, or `None` for the whole band.
    pub partials: Option<Partials>,
}

/// A window's role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Closer to the target is better.
    Reward,
    /// Stay close to the reference (the current patch).
    Protect,
}

impl Role {
    /// Its name in the output.
    pub const fn name(self) -> &'static str {
        match self {
            Role::Reward => "reward",
            Role::Protect => "protect",
        }
    }
}

/// One window as the spec gives it, every default applied.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowSpec {
    /// Its name.
    pub name: String,
    /// Start in performance seconds.
    pub start_s: f64,
    /// End in performance seconds.
    pub end_s: f64,
    /// Reward or protect.
    pub role: Role,
    /// Its weight among the reward windows.
    pub weight: f64,
    /// Protect: the largest distance to the reference (dB).
    pub bound_db: f64,
    /// Protect: the largest level difference to the reference (dB).
    pub level_bound_db: f64,
    /// What it listens to.
    pub focus: Focus,
}

/// One pitch line of the contour: a note of the performance, or the explicit contour.
#[derive(Clone, Debug, PartialEq)]
pub struct Voice {
    /// How the output names it (`D#2+5ct`, `contour`).
    pub label: String,
    /// It sounds from here (s).
    pub from_s: f64,
    /// ... until here (s), its release tail included.
    pub until_s: f64,
    /// `(time_s, MIDI note as a real number)` in time order: linear in between, held outside, two points at one time
    /// make a step.
    pub points: Vec<(f64, f64)>,
}

impl Voice {
    /// The pitch at `t`, as a MIDI note.
    pub fn midi_at(&self, t: f64) -> f64 {
        let p = &self.points;
        let Some(first) = p.first() else {
            return 0.0;
        };
        let i = p.partition_point(|q| q.0 <= t);
        if i == 0 {
            return first.1;
        }
        let a = p[i - 1];
        match p.get(i) {
            Some(b) if b.0 > a.0 => a.1 + (b.1 - a.1) * (t - a.0) / (b.0 - a.0),
            _ => a.1,
        }
    }

    /// The fundamental at `t` (Hz).
    pub fn hz_at(&self, t: f64) -> f64 {
        midi_hz(self.midi_at(t))
    }

    fn sounds_at(&self, t: f64) -> bool {
        t >= self.from_s && t < self.until_s
    }
}

/// A MIDI note as a real number, in Hz.
pub fn midi_hz(m: f64) -> f64 {
    440.0 * math::exp2((m - 69.0) / 12.0)
}

/// A stereo signal at [`RATE`], sample 0 at performance time 0 (zeros where it has none).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stereo {
    /// The left channel.
    pub left: Vec<f32>,
    /// The right channel.
    pub right: Vec<f32>,
}

impl Stereo {
    /// The channel view over `[start, start + len)`, zeros past the end.
    pub fn view(&self, ch: Channel, start: usize, len: usize) -> Vec<f32> {
        (start..start + len)
            .map(|i| {
                let l = f64::from(self.left.get(i).copied().unwrap_or(0.0));
                let r = f64::from(self.right.get(i).copied().unwrap_or(0.0));
                match ch {
                    Channel::Mid => f64::midpoint(l, r) as f32,
                    Channel::Side => (0.5 * (l - r)) as f32,
                }
            })
            .collect()
    }
}

/// The frame at `seconds`, rounded.
pub fn frame_of(seconds: f64) -> usize {
    (seconds * RATE_F).round().max(0.0) as usize
}

// ---------------------------------------------------------------------------------------------------------------
// The grid and the layout of a window (from the spec and the contour alone, the same for every signal)
// ---------------------------------------------------------------------------------------------------------------

/// A window's short-time grid.
#[derive(Clone, Debug, PartialEq)]
struct Grid {
    /// FFT length.
    n: usize,
    /// Hop.
    hop: usize,
    /// The window's first sample.
    start: usize,
    /// The window's length in samples.
    len: usize,
    /// Frames.
    frames: usize,
    /// The band's first and last bin.
    lo_bin: usize,
    hi_bin: usize,
    /// Hz per bin.
    bin_hz: f64,
}

impl Grid {
    fn new(spec: &WindowSpec, n: usize, hop: usize) -> Self {
        let start = frame_of(spec.start_s);
        let len = frame_of(spec.end_s).saturating_sub(start).max(1);
        let frames = if len > n {
            (len - n).div_ceil(hop) + 1
        } else {
            1
        };
        let bin_hz = RATE_F / n as f64;
        let nyq = n / 2;
        let lo_bin = ((spec.focus.lo_hz / bin_hz).floor() as usize).clamp(1, nyq);
        let hi_bin = ((spec.focus.hi_hz / bin_hz).ceil() as usize).clamp(lo_bin, nyq);
        Grid {
            n,
            hop,
            start,
            len,
            frames,
            lo_bin,
            hi_bin,
            bin_hz,
        }
    }

    /// Bins in the band.
    fn width(&self) -> usize {
        self.hi_bin - self.lo_bin + 1
    }

    /// Frame `f`'s centre in performance seconds.
    fn centre_s(&self, f: usize) -> f64 {
        let first = f * self.hop;
        let mid = if self.len >= self.n {
            first + self.n / 2
        } else {
            self.len / 2
        };
        (self.start + mid) as f64 / RATE_F
    }
}

/// One harmonic of one voice in one frame.
#[derive(Clone, Debug, PartialEq)]
struct Cell {
    /// The voice and the harmonic number.
    voice: usize,
    k: u32,
    /// Its frequency (Hz).
    hz: f64,
    /// Its band (absolute bins, inclusive).
    b0: usize,
    b1: usize,
    /// The gap bins on either side (absolute), none in any partial's band or next to one.
    gaps: Vec<usize>,
}

/// The partials of one frame.
#[derive(Clone, Debug, PartialEq)]
struct Frame {
    cells: Vec<Cell>,
    /// Per bin of the band: inside some partial's band.
    mask: Vec<bool>,
    /// Per bin of the band: inside some partial's band or next to one.
    guard: Vec<bool>,
    /// Bins half-way between harmonics, none near a partial (the sub-octave check).
    halves: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq)]
enum Layout {
    Partials(Vec<Frame>),
    /// Bands as inclusive absolute bin ranges, with their edges in Hz.
    Band(Vec<(usize, usize, f64, f64)>),
}

/// A window ready to judge: its spec, grid, FFT plan and layout.
#[derive(Debug)]
pub struct Window {
    /// The spec it came from.
    pub spec: WindowSpec,
    grid: Grid,
    fft: Arc<RealFft>,
    win: Vec<f32>,
    /// `(Σ w)²`: the power normalisation.
    norm: f64,
    layout: Layout,
    /// The contour the partials follow.
    voices: Vec<Voice>,
}

impl Window {
    /// The FFT length the window is read with.
    pub fn fft_len(&self) -> usize {
        self.grid.n
    }

    /// Frames in the window.
    pub fn frames(&self) -> usize {
        self.grid.frames
    }

    /// Whether it follows partials.
    pub fn follows_partials(&self) -> bool {
        matches!(self.layout, Layout::Partials(_))
    }

    /// The metric id of its distance.
    pub fn metric(&self) -> &'static str {
        if self.follows_partials() {
            METRIC_PARTIALS
        } else {
            METRIC_BAND
        }
    }

    /// Whether any partial is followed in any frame (a partial focus with no note sounding has none).
    pub fn has_cells(&self) -> bool {
        match &self.layout {
            Layout::Partials(frames) => frames.iter().any(|f| !f.cells.is_empty()),
            Layout::Band(b) => !b.is_empty(),
        }
    }

    /// The window's samples of `s` through its channel.
    pub fn samples(&self, s: &Stereo) -> Vec<f32> {
        s.view(self.spec.focus.channel, self.grid.start, self.grid.len)
    }
}

fn next_pow2(x: f64) -> usize {
    let mut n = 1usize;
    while (n as f64) < x {
        n *= 2;
    }
    n
}

/// The smallest distance between two distinct partials of the voices sounding at `t` (Hz), within the band.
fn spacing_at(voices: &[Voice], p: &Partials, focus: &Focus, t: f64) -> Option<f64> {
    let mut f: Vec<f64> = Vec::new();
    let shift = math::exp2(p.transpose_st / 12.0);
    for v in voices.iter().filter(|v| v.sounds_at(t)) {
        let f0 = v.hz_at(t) * shift;
        for k in 1..=p.max_harmonic.min(24) {
            let hz = f0 * f64::from(k);
            if hz > focus.hi_hz {
                break;
            }
            f.push(hz);
        }
        // The fundamental bounds the spacing even below the band.
        f.push(f0);
    }
    f.sort_by(f64::total_cmp);
    f.windows(2)
        .map(|w| w[1] - w[0])
        .filter(|d| *d > 0.5)
        .min_by(f64::total_cmp)
}

/// The FFT length for a partial focus: about 8 bins between the closest two partials, 2048 to 16384.
fn partial_fft_len(spec: &WindowSpec, p: &Partials, voices: &[Voice]) -> usize {
    let span = spec.end_s - spec.start_s;
    let spacing = [0.05, 0.25, 0.5, 0.75, 0.95]
        .iter()
        .filter_map(|q| spacing_at(voices, p, &spec.focus, spec.start_s + q * span))
        .min_by(f64::total_cmp)
        .unwrap_or(100.0);
    next_pow2(8.0 * RATE_F / spacing).clamp(2048, 16384)
}

/// The partials of the voices sounding at `t` on `grid`.
fn frame_layout(voices: &[Voice], p: &Partials, grid: &Grid, t: f64) -> Frame {
    let (lo, hi) = (grid.lo_bin, grid.hi_bin);
    let bin = grid.bin_hz;
    let shift = math::exp2(p.transpose_st / 12.0);
    let ratio = math::exp2(p.width_cents / 2400.0) - 1.0;
    let mut cells = Vec::new();
    let mut f0s: Vec<(usize, f64)> = Vec::new();
    // Where the pitch goes while the frame looks (the middle half of its window, where the Hann holds most of its
    // weight): a bending partial is followed over the whole of its path.
    let reach = 0.25 * grid.n as f64 / RATE_F;
    let mut wanted: Vec<(usize, u32, f64, f64, f64)> = Vec::new();
    for (vi, v) in voices.iter().enumerate() {
        if !v.sounds_at(t) {
            continue;
        }
        let f0 = v.hz_at(t) * shift;
        let (a, b) = (v.hz_at(t - reach) * shift, v.hz_at(t + reach) * shift);
        let mv = 0.5 * (a.max(b).max(f0) - a.min(b).min(f0));
        f0s.push((vi, f0));
        for k in 1..=p.max_harmonic {
            let hz = f0 * f64::from(k);
            if hz > hi as f64 * bin + 0.5 * bin {
                break;
            }
            if hz < lo as f64 * bin - 0.5 * bin {
                continue;
            }
            wanted.push((vi, k, hz, f0, mv * f64::from(k)));
        }
    }
    // Every partial of every sounding voice, in frequency order: a band is at most a quarter of the way to the
    // nearest other partial (one within a bin is the same partial), so the notes of a chord leave room between them.
    let mut all: Vec<f64> = wanted.iter().map(|w| w.2).collect();
    all.sort_by(f64::total_cmp);
    for (vi, k, hz, f0, moves) in wanted {
        let i = all.partition_point(|x| *x < hz);
        let below = all[..i]
            .iter()
            .rev()
            .find(|x| hz - **x > bin)
            .map(|x| hz - x);
        let above = all[i..].iter().find(|x| **x - hz > bin).map(|x| x - hz);
        let nearest = match (below, above) {
            (Some(a), Some(b)) => a.min(b),
            (Some(a), None) | (None, Some(a)) => a,
            (None, None) => f0,
        };
        {
            let hw = (hz * ratio).min(0.25 * nearest.min(f0)).max(2.0 * bin) + moves;
            let c = hz / bin;
            let mut b0 = ((hz - hw) / bin).ceil().max(lo as f64) as usize;
            let mut b1 = ((hz + hw) / bin).floor().min(hi as f64) as usize;
            if b0 > b1 {
                let b = (c.round() as usize).clamp(lo, hi);
                (b0, b1) = (b, b);
            }
            cells.push(Cell {
                voice: vi,
                k,
                hz,
                b0,
                b1,
                gaps: Vec::new(),
            });
        }
    }
    let w = grid.width();
    let mut mask = vec![false; w];
    for c in &cells {
        for b in c.b0..=c.b1 {
            mask[b - lo] = true;
        }
    }
    let mut guard = mask.clone();
    for (i, m) in mask.iter().enumerate() {
        if *m {
            if i > 0 {
                guard[i - 1] = true;
            }
            if i + 1 < w {
                guard[i + 1] = true;
            }
        }
    }
    for c in &mut cells {
        let f0 = f0s
            .iter()
            .find(|(vi, _)| *vi == c.voice)
            .map_or(c.hz, |(_, f)| *f);
        let a = (((c.hz - 0.5 * f0) / bin).round().max(lo as f64)) as usize;
        let z = (((c.hz + 0.5 * f0) / bin).round().min(hi as f64)) as usize;
        c.gaps = (a..=z.max(a)).filter(|b| !guard[b - lo]).collect();
    }
    let mut halves: Vec<usize> = Vec::new();
    for (_, f0) in &f0s {
        for k in 0..p.max_harmonic {
            let hz = (f64::from(k) + 0.5) * f0;
            let b = (hz / bin).round();
            if b < lo as f64 {
                continue;
            }
            if b > hi as f64 {
                break;
            }
            let b = b as usize;
            if !guard[b - lo] {
                halves.push(b);
            }
        }
    }
    halves.sort_unstable();
    halves.dedup();
    Frame {
        cells,
        mask,
        guard,
        halves,
    }
}

/// Third-octave bands from the band's low edge, each at least two bins wide; a last band of one or two bins joins
/// the one before it.
fn band_layout(grid: &Grid) -> Vec<(usize, usize, f64, f64)> {
    let bin = grid.bin_hz;
    let step = math::exp2(1.0 / 3.0);
    let mut out = Vec::new();
    let mut b0 = grid.lo_bin;
    while b0 <= grid.hi_bin {
        let lo_hz = (b0 as f64 - 0.5) * bin;
        let mut b1 = ((lo_hz * step / bin).floor() as usize)
            .max(b0 + 1)
            .min(grid.hi_bin);
        if grid.hi_bin - b1 < 2 {
            b1 = grid.hi_bin;
        }
        out.push((b0, b1, lo_hz, (b1 as f64 + 0.5) * bin));
        b0 = b1 + 1;
    }
    out
}

/// Every window ready to judge, with one FFT plan per length.
pub fn prepare(specs: &[WindowSpec], voices: &[Voice]) -> Vec<Window> {
    let mut planner = FftPlanner::new(FftPath::Scalar);
    specs
        .iter()
        .map(|spec| {
            let (n, hop) = match &spec.focus.partials {
                Some(p) => {
                    let n = partial_fft_len(spec, p, voices);
                    (n, n / 4)
                }
                None => (2048, 512),
            };
            let grid = Grid::new(spec, n, hop);
            let layout = match &spec.focus.partials {
                Some(p) => Layout::Partials(
                    (0..grid.frames)
                        .map(|f| frame_layout(voices, p, &grid, grid.centre_s(f)))
                        .collect(),
                ),
                None => Layout::Band(band_layout(&grid)),
            };
            let win = hann(n);
            let sum: f64 = win.iter().map(|w| f64::from(*w)).sum();
            Window {
                spec: spec.clone(),
                fft: planner.forward(n),
                win,
                norm: sum * sum,
                grid,
                layout,
                voices: voices.to_vec(),
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------
// Measuring a signal on a window
// ---------------------------------------------------------------------------------------------------------------

/// A signal's readings on one window's layout.
#[derive(Clone, Debug, PartialEq)]
pub struct Measured {
    /// Power per frame per band bin (`lo_bin..=hi_bin`).
    power: Vec<Vec<f64>>,
    /// Per frame per cell: the cell's energy.
    on: Vec<Vec<f64>>,
    /// Per frame per cell: the median energy per gap bin (`NaN`: no gap).
    floor: Vec<Vec<f64>>,
    /// Per frame per cell: the partial's own energy (or the band's energy).
    excess: Vec<Vec<f64>>,
    /// Per frame: the band's energy.
    band: Vec<f64>,
    /// Per frame: the energy inside the partials' bands (the band's, without partials).
    inmask: Vec<f64>,
}

fn median(v: &mut [f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    Some(if n % 2 == 1 {
        v[n / 2]
    } else {
        f64::midpoint(v[n / 2 - 1], v[n / 2])
    })
}

fn db10(x: f64) -> f64 {
    10.0 * math::log10(x)
}

/// Read `x` (the window's samples through its channel) on the window.
pub fn measure(w: &Window, x: &[f32]) -> Measured {
    let g = &w.grid;
    let mut scratch = w.fft.make_scratch();
    let zero = scratch[0];
    let mut spec = vec![zero; w.fft.bins()];
    let mut buf = vec![0.0f32; g.n];
    let mut power = Vec::with_capacity(g.frames);
    for f in 0..g.frames {
        let first = f * g.hop;
        for (i, b) in buf.iter_mut().enumerate() {
            let s = x.get(first + i).copied().unwrap_or(0.0);
            *b = s * w.win[i];
        }
        w.fft.forward(&mut buf, &mut spec, &mut scratch);
        power.push(
            (g.lo_bin..=g.hi_bin)
                .map(|b| {
                    let c = spec[b];
                    (f64::from(c.re) * f64::from(c.re) + f64::from(c.im) * f64::from(c.im)) / w.norm
                })
                .collect::<Vec<f64>>(),
        );
    }
    let lo = g.lo_bin;
    let (mut on, mut floor, mut excess, mut band, mut inmask) = (
        Vec::with_capacity(g.frames),
        Vec::with_capacity(g.frames),
        Vec::with_capacity(g.frames),
        Vec::with_capacity(g.frames),
        Vec::with_capacity(g.frames),
    );
    for (f, p) in power.iter().enumerate() {
        let total: f64 = p.iter().sum();
        band.push(total);
        match &w.layout {
            Layout::Partials(frames) => {
                let fr = &frames[f];
                let mut o = Vec::with_capacity(fr.cells.len());
                let mut fl = Vec::with_capacity(fr.cells.len());
                let mut ex = Vec::with_capacity(fr.cells.len());
                for c in &fr.cells {
                    let e: f64 = (c.b0..=c.b1).map(|b| p[b - lo]).sum();
                    let mut gaps: Vec<f64> = c.gaps.iter().map(|b| p[b - lo]).collect();
                    let m = median(&mut gaps).unwrap_or(f64::NAN);
                    let width = (c.b1 - c.b0 + 1) as f64;
                    let own = if m.is_nan() { e } else { e - m * width };
                    o.push(e);
                    fl.push(m);
                    ex.push(own.max(0.0));
                }
                let im: f64 = p
                    .iter()
                    .zip(&fr.mask)
                    .filter(|(_, m)| **m)
                    .map(|(v, _)| *v)
                    .sum();
                on.push(o);
                floor.push(fl);
                excess.push(ex);
                inmask.push(im);
            }
            Layout::Band(bands) => {
                let e: Vec<f64> = bands
                    .iter()
                    .map(|(b0, b1, _, _)| (*b0..=*b1).map(|b| p[b - lo]).sum())
                    .collect();
                on.push(e.clone());
                floor.push(vec![f64::NAN; e.len()]);
                excess.push(e);
                inmask.push(total);
            }
        }
    }
    Measured {
        power,
        on,
        floor,
        excess,
        band,
        inmask,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Another harmonic family in what the partials leave
// ---------------------------------------------------------------------------------------------------------------

/// A harmonic family found in one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
struct FrameFamily {
    /// Its fundamental (Hz), refined from its partials' peaks.
    f0: f64,
    /// Mean contrast of its partials over its gaps (dB).
    contrast_db: f64,
    /// Its partials' energy (in the residual).
    energy: f64,
}

/// The strongest harmonic family in frame `p` among the bins `usable` allows (`None` when nothing stands
/// [`FAMILY_MIN_DB`] above its gaps on at least three partials).
fn family_in(p: &[f64], usable: &dyn Fn(usize) -> bool, g: &Grid) -> Option<FrameFamily> {
    let (lo, hi, bin) = (g.lo_bin, g.hi_bin, g.bin_hz);
    let lo_hz = (lo as f64 * bin).max(40.0);
    let hi_hz = hi as f64 * bin;
    let top = (hi_hz / 2.0).min(1200.0);
    let at = |hz: f64, tol: f64| -> Option<(f64, usize)> {
        let a = ((hz - tol) / bin).floor().max(lo as f64) as usize;
        let z = ((hz + tol) / bin).ceil().min(hi as f64) as usize;
        let mut best: Option<(f64, usize)> = None;
        for b in a..=z.max(a) {
            if b > hi || !usable(b) {
                continue;
            }
            let v = p[b - lo];
            if best.is_none_or(|(m, _)| v > m) {
                best = Some((v, b));
            }
        }
        best
    };
    let mean_at = |hz: f64, tol: f64| -> Option<f64> {
        let a = ((hz - tol) / bin).floor().max(lo as f64) as usize;
        let z = ((hz + tol) / bin).ceil().min(hi as f64) as usize;
        let (mut s, mut n) = (0.0, 0usize);
        for b in a..=z.max(a) {
            if b <= hi && usable(b) {
                s += p[b - lo];
                n += 1;
            }
        }
        (n > 0).then(|| s / n as f64)
    };
    let tiny = 1e-30;
    // A peak counts only within 40 dB of the frame's strongest bin (the played partials' included, so their
    // window leakage is never taken for a source): a harmonic position with nothing there contributes 0 dB, so a
    // sub-harmonic (half its positions empty) scores under the true fundamental.
    let strongest = p.iter().copied().fold(0.0, f64::max);
    if strongest <= 0.0 {
        return None;
    }
    let significant = 1e-4 * strongest;
    let mut best: Option<(f64, f64)> = None;
    let mut gi = 0u32;
    loop {
        let g0 = lo_hz * math::exp2(f64::from(gi) / 48.0);
        gi += 1;
        if g0 > top {
            break;
        }
        let (mut sum, mut n, mut strong) = (0.0, 0usize, 0usize);
        for k in 1..=12u32 {
            let hz = g0 * f64::from(k);
            if hz > hi_hz {
                break;
            }
            let tol = (0.015 * hz).max(bin);
            let Some((peak, _)) = at(hz, tol) else {
                continue;
            };
            n += 1;
            if peak < significant {
                continue;
            }
            let t1 = mean_at(hz - 0.5 * g0, tol);
            let t2 = mean_at(hz + 0.5 * g0, tol);
            let trough = match (t1, t2) {
                (Some(a), Some(b)) => f64::midpoint(a, b),
                (Some(a), None) | (None, Some(a)) => a,
                (None, None) => continue,
            };
            sum += (db10(peak + tiny) - db10(trough + tiny)).clamp(-10.0, 40.0);
            strong += 1;
        }
        if strong >= 3 {
            let score = sum / n as f64;
            if best.is_none_or(|(s, _)| score > s) {
                best = Some((score, g0));
            }
        }
    }
    let (score, g0) = best?;
    if score < FAMILY_MIN_DB {
        return None;
    }
    // Refine the fundamental from the peaks, weighted by their energy, and sum the family's energy.
    let (mut wsum, mut fsum, mut energy) = (0.0, 0.0, 0.0);
    for k in 1..=40u32 {
        let hz = g0 * f64::from(k);
        if hz > hi_hz {
            break;
        }
        let tol = (0.015 * hz).max(bin);
        if let Some((peak, b)) = at(hz, tol) {
            if k <= 12 {
                wsum += peak;
                fsum += peak * (b as f64 * bin) / f64::from(k);
            }
            let hw = (0.125 * g0).max(2.0 * bin);
            let a = ((b as f64 * bin - hw) / bin).ceil().max(lo as f64) as usize;
            let z = ((b as f64 * bin + hw) / bin).floor().min(hi as f64) as usize;
            energy += (a..=z.max(a))
                .filter(|x| *x <= hi && usable(*x))
                .map(|x| p[x - lo])
                .sum::<f64>();
        }
    }
    let f0 = if wsum > 0.0 { fsum / wsum } else { g0 };
    Some(FrameFamily {
        f0,
        contrast_db: score,
        energy,
    })
}

// ---------------------------------------------------------------------------------------------------------------
// The side a candidate is compared with (the target, or the reference in a protect window)
// ---------------------------------------------------------------------------------------------------------------

/// How strong the evidence for the played partials is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grade {
    /// Most of the band's energy sits on the partials, which stand out.
    Strong,
    /// In between.
    Fair,
    /// About what noise would put on them.
    Weak,
}

impl Grade {
    /// Its name in the output.
    pub const fn name(self) -> &'static str {
        match self {
            Grade::Strong => "strong",
            Grade::Fair => "fair",
            Grade::Weak => "weak",
        }
    }
}

/// The target's evidence for the played partials in a window.
#[derive(Clone, Debug, PartialEq)]
pub struct Evidence {
    /// The band's energy on the partials' bands, as a share.
    pub on_share: f64,
    /// The share of the band the partials' bands cover.
    pub coverage: f64,
    /// Partials (cells) that stand [`SUPPORT_DB`] above the energy between the harmonics, as a share.
    pub supported: f64,
    /// Their median standing over that energy (dB per bin).
    pub contrast_db: f64,
    /// Where the target's partials sit against the performance's (cents; `None` when nothing is pitched).
    pub offset_cents: Option<f64>,
    /// The grade.
    pub grade: Grade,
    /// In words.
    pub words: String,
}

/// A second harmonic family over a window (an estimate).
#[derive(Clone, Debug, PartialEq)]
pub struct Family {
    /// The median fundamental over the frames it was found in (Hz).
    pub f0_hz: f64,
    /// Its share of the band's energy over the window.
    pub share: f64,
    /// The share of frames it was found in.
    pub frames: f64,
    /// Played partials left out because one of its partials lands on them.
    pub shared_cells: usize,
}

/// Whether another source may dominate the window.
#[derive(Clone, Debug, PartialEq)]
pub struct Other {
    /// The warning holds.
    pub dominates: bool,
    /// The band's energy off the partials' bands, as a share (the whole band without partials).
    pub off_share: f64,
    /// A second harmonic family, when one is found.
    pub family: Option<Family>,
    /// In words (`None` when there is nothing to say).
    pub words: Option<String>,
}

/// What a window compares against: the target (reward) or the reference's render (protect), read once.
#[derive(Clone, Debug, PartialEq)]
pub struct Against {
    m: Measured,
    scored: Vec<Vec<bool>>,
    supported: Vec<Vec<bool>>,
    /// Cells in all, scored, and left out as shared with another family.
    pub cells: usize,
    /// Scored cells.
    pub scored_cells: usize,
    /// Cells left out because another family's partial lands on them.
    pub ambiguous: usize,
    /// The evidence (reward windows with partials).
    pub evidence: Option<Evidence>,
    /// Another source (reward windows).
    pub other: Option<Other>,
}

fn pct(x: f64) -> String {
    format!("{} %", (x * 100.0).round())
}

/// Read the target (or the reference) on a window. `rich` adds the evidence and the other-source reading (the
/// target of a reward window); a reference is clean, so it needs neither.
pub fn against(w: &Window, x: &[f32], rich: bool) -> Against {
    let m = measure(w, x);
    let g = &w.grid;
    match &w.layout {
        Layout::Band(bands) => {
            let n = bands.len();
            let scored: Vec<Vec<bool>> = m.excess.iter().map(|_| vec![true; n]).collect();
            let cells = n * m.excess.len();
            let other = rich.then(|| {
                let found: Vec<Option<FrameFamily>> =
                    m.power.iter().map(|p| family_in(p, &|_| true, g)).collect();
                band_other(&gate(found, &m), &m)
            });
            Against {
                supported: scored.clone(),
                scored,
                cells,
                scored_cells: cells,
                ambiguous: 0,
                evidence: None,
                other,
                m,
            }
        }
        Layout::Partials(frames) => {
            let found: Vec<Option<FrameFamily>> = if rich {
                let found = m
                    .power
                    .iter()
                    .zip(frames)
                    .map(|(p, fr)| family_in(p, &|b| !fr.guard[b - g.lo_bin], g))
                    .collect();
                gate(found, &m)
            } else {
                vec![None; frames.len()]
            };
            let max_on =
                m.on.iter()
                    .flat_map(|v| v.iter().copied())
                    .fold(0.0f64, f64::max);
            let (mut scored, mut supported) = (Vec::new(), Vec::new());
            let (mut cells, mut n_scored, mut n_amb, mut n_sup) = (0usize, 0usize, 0usize, 0usize);
            let mut contrasts = Vec::new();
            for (f, fr) in frames.iter().enumerate() {
                let mut sc = Vec::with_capacity(fr.cells.len());
                let mut su = Vec::with_capacity(fr.cells.len());
                for (i, c) in fr.cells.iter().enumerate() {
                    let on = m.on[f][i];
                    let fl = m.floor[f][i];
                    let width = (c.b1 - c.b0 + 1) as f64;
                    let contrast = if fl.is_nan() || fl <= 0.0 {
                        if on > 0.0 { 60.0 } else { -60.0 }
                    } else {
                        db10(on / width / fl).clamp(-60.0, 60.0)
                    };
                    contrasts.push(contrast);
                    let sup = contrast >= SUPPORT_DB;
                    let quiet = !sup && on <= max_on * QUIET_REL;
                    let amb = found[f].is_some_and(|fam| {
                        let j = (c.hz / fam.f0).round().max(1.0);
                        let ours = 0.5 * (c.b1 - c.b0 + 1) as f64 * g.bin_hz;
                        let theirs = (0.01 * j * fam.f0).max(2.0 * g.bin_hz);
                        (c.hz - j * fam.f0).abs() <= ours + theirs
                    });
                    cells += 1;
                    n_sup += usize::from(sup);
                    n_amb += usize::from(amb && (sup || quiet));
                    let s = (sup || quiet) && !amb;
                    n_scored += usize::from(s);
                    sc.push(s);
                    su.push(sup);
                }
                scored.push(sc);
                supported.push(su);
            }
            let (evidence, other) = if rich {
                let band: f64 = m.band.iter().sum();
                let inmask: f64 = m.inmask.iter().sum();
                let covered: usize = frames
                    .iter()
                    .map(|fr| fr.mask.iter().filter(|x| **x).count())
                    .sum();
                let coverage = covered as f64 / (g.width() * frames.len()).max(1) as f64;
                let on_share = if band > 0.0 { inmask / band } else { 0.0 };
                let sup = if cells > 0 {
                    n_sup as f64 / cells as f64
                } else {
                    0.0
                };
                let contrast = median(&mut contrasts).unwrap_or(0.0);
                let offset = pitch_of(w, &m).map(|p| p.offset_cents);
                let ev = evidence_of(on_share, coverage, sup, contrast, offset, cells);
                let ot = partial_other(&found, &m, n_amb, on_share);
                (Some(ev), Some(ot))
            } else {
                (None, None)
            };
            Against {
                m,
                scored,
                supported,
                cells,
                scored_cells: n_scored,
                ambiguous: n_amb,
                evidence,
                other,
            }
        }
    }
}

fn evidence_of(
    on_share: f64,
    coverage: f64,
    supported: f64,
    contrast_db: f64,
    offset_cents: Option<f64>,
    cells: usize,
) -> Evidence {
    let grade = if cells == 0 {
        Grade::Weak
    } else if supported >= 0.5 && on_share >= 0.5_f64.max(1.5 * coverage) {
        Grade::Strong
    } else if supported < 0.2 || on_share < 1.2 * coverage {
        Grade::Weak
    } else {
        Grade::Fair
    };
    let words = if cells == 0 {
        "no evidence: no played note sounds in this window, so no partial is followed".to_owned()
    } else {
        let base = format!(
            "{} of the band's energy lies on the played partials (their bands cover {} of it), and {} of the partials stand {SUPPORT_DB} dB over the energy between them",
            pct(on_share),
            pct(coverage),
            pct(supported)
        );
        match grade {
            Grade::Strong => format!("strong evidence: {base}"),
            Grade::Fair => format!("fair evidence: {base}"),
            Grade::Weak => format!(
                "weak evidence: {base}; about what noise would put there, so this window's distance says little about the instrument"
            ),
        }
    };
    let words = match offset_cents {
        Some(c) if c.abs() > NOTES_CENTS => format!(
            "{words}; the target's partials sit {} cents from the performance's: check the contour (transpose_st, the notes)",
            c.round()
        ),
        _ => words,
    };
    Evidence {
        on_share,
        coverage,
        supported,
        contrast_db,
        offset_cents,
        grade,
        words,
    }
}

/// The frames' families, kept only when the window's family is there in at least [`FAMILY_MIN_FRAMES`] of the
/// frames and holds at least [`FAMILY_MIN_SHARE`] of the band's energy (a stray frame is no source).
fn gate(found: Vec<Option<FrameFamily>>, m: &Measured) -> Vec<Option<FrameFamily>> {
    let keep = window_family(&found, m, 0)
        .is_some_and(|f| f.frames >= FAMILY_MIN_FRAMES && f.share >= FAMILY_MIN_SHARE);
    if keep { found } else { vec![None; found.len()] }
}

/// The family over a window from its frames: the median fundamental of the frames it was found in.
fn window_family(found: &[Option<FrameFamily>], m: &Measured, shared: usize) -> Option<Family> {
    let mut f0s: Vec<f64> = found.iter().flatten().map(|f| f.f0).collect();
    let n = f0s.len();
    let f0 = median(&mut f0s)?;
    let band: f64 = m.band.iter().sum();
    let energy: f64 = found.iter().flatten().map(|f| f.energy).sum();
    Some(Family {
        f0_hz: f0,
        share: if band > 0.0 { energy / band } else { 0.0 },
        frames: n as f64 / found.len().max(1) as f64,
        shared_cells: shared,
    })
}

fn partial_other(
    found: &[Option<FrameFamily>],
    m: &Measured,
    shared: usize,
    on_share: f64,
) -> Other {
    let family = window_family(found, m, shared);
    let off_share = 1.0 - on_share;
    // The played partials' share is an upper bound (it holds whatever else lands on them) and the family's a lower
    // bound (only what it has between them): within 3 dB of each other, the family may be the louder source.
    let by_family = family.as_ref().is_some_and(|f| f.share >= 0.5 * on_share);
    let dominates = by_family || off_share > 0.5;
    let fam_text = family.as_ref().map(|f| {
        format!(
            "a harmonic family near {} Hz (an estimate, found in {} of the frames) holds {} of the band's energy",
            f.f0_hz.round(),
            pct(f.frames),
            pct(f.share)
        )
    });
    let words = if dominates {
        let mut s = format!(
            "another source may dominate here: {} of the band's energy lies between the played partials, {} on them",
            pct(off_share),
            pct(on_share)
        );
        if let Some(t) = &fam_text {
            s.push_str("; ");
            s.push_str(t);
        }
        if family.as_ref().is_some_and(|f| f.shared_cells > 0) {
            let _ = write!(
                s,
                "; {} partials it shares with the played notes are left out of the distance (either source may have made them)",
                family.as_ref().map_or(0, |f| f.shared_cells)
            );
        }
        Some(s)
    } else {
        fam_text.map(|t| {
            format!(
                "a second source is present: {t}; the played partials still hold more ({})",
                pct(on_share)
            )
        })
    };
    Other {
        dominates,
        off_share,
        family,
        words,
    }
}

fn band_other(found: &[Option<FrameFamily>], m: &Measured) -> Other {
    let family = window_family(found, m, 0);
    let words = family.as_ref().filter(|f| f.share >= 0.3).map(|f| {
        format!(
            "a harmonic source near {} Hz (an estimate) holds {} of this band; the patch is compared with all of it",
            f.f0_hz.round(),
            pct(f.share)
        )
    });
    Other {
        dominates: family.as_ref().is_some_and(|f| f.share >= 0.5),
        off_share: 0.0,
        family,
        words,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The pitch of a signal against the performance's partials
// ---------------------------------------------------------------------------------------------------------------

/// Where a signal's harmonic energy sits against the performance's partials.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pitch {
    /// The median offset of its partials from where the performance puts them (cents).
    pub offset_cents: f64,
    /// Energy at the half-way points between harmonics: it plays an octave under the notes too.
    pub sub_octave: bool,
}

fn pitch_of(w: &Window, m: &Measured) -> Option<Pitch> {
    let Layout::Partials(frames) = &w.layout else {
        return None;
    };
    let g = &w.grid;
    let (lo, hi, bin) = (g.lo_bin, g.hi_bin, g.bin_hz);
    let span_ratio = math::exp2(f64::from(PITCH_SPAN) / 1200.0) - 1.0;
    // Per partial: the strongest bin within ±150 cents (and within 0.45 of the harmonic spacing, so a neighbouring
    // harmonic is never taken for it), its frequency refined by a parabola through the log powers.
    let mut devs: Vec<f64> = Vec::new();
    let (mut on_mean, mut on_n, mut half_mean, mut half_n) = (0.0, 0usize, 0.0, 0usize);
    for (f, fr) in frames.iter().enumerate() {
        let p = &m.power[f];
        let mut found: Vec<(f64, f64)> = Vec::new();
        for c in &fr.cells {
            let f0 = c.hz / f64::from(c.k);
            let span = (c.hz * span_ratio).min(0.45 * f0).max(bin);
            let a = ((c.hz - span) / bin).floor().max(lo as f64) as usize;
            let z = ((c.hz + span) / bin).ceil().min(hi as f64) as usize;
            if z <= a + 1 {
                continue;
            }
            let (mut bb, mut bv) = (a, f64::NEG_INFINITY);
            for b in a..=z {
                if p[b - lo] > bv {
                    (bb, bv) = (b, p[b - lo]);
                }
            }
            on_mean += bv.max(0.0);
            on_n += 1;
            // A maximum on the edge of the range lies outside it.
            if bb == a || bb == z || bv <= 0.0 {
                continue;
            }
            let l = |b: usize| math::log2(p[b - lo].max(1e-300));
            let (y0, y1, y2) = (l(bb - 1), l(bb), l(bb + 1));
            let den = y0 - 2.0 * y1 + y2;
            let delta = if den < 0.0 {
                (0.5 * (y0 - y2) / den).clamp(-0.5, 0.5)
            } else {
                0.0
            };
            let hz = (bb as f64 + delta) * bin;
            found.push((1200.0 * math::log2(hz / c.hz), bv));
        }
        // Only partials within 30 dB of the frame's strongest count.
        let top = found.iter().map(|x| x.1).fold(0.0, f64::max);
        devs.extend(found.iter().filter(|x| x.1 >= 1e-3 * top).map(|x| x.0));
        for b in &fr.halves {
            half_mean += p[b - lo];
            half_n += 1;
        }
    }
    if devs.len() < 3 {
        return None;
    }
    let offset = median(&mut devs)?;
    let on_avg = on_mean / on_n.max(1) as f64;
    let half_avg = half_mean / half_n.max(1) as f64;
    let sub_octave = half_n > 0 && on_avg > 0.0 && db10(half_avg / on_avg) >= SUB_OCTAVE_DB;
    Some(Pitch {
        offset_cents: offset,
        sub_octave,
    })
}

// ---------------------------------------------------------------------------------------------------------------
// A candidate against a window
// ---------------------------------------------------------------------------------------------------------------

/// A partial (or a band) one side has and the other lacks, level-matched.
#[derive(Clone, Debug, PartialEq)]
pub struct Collision {
    /// Which: `D#2+5ct h3`, or `1.6-2 kHz`.
    pub what: String,
    /// Its frequency over the window (Hz; a band's centre).
    pub hz: f64,
    /// The target's (or reference's) energy there, dB of its scored total.
    pub target_db: f64,
    /// The candidate's, dB of its scored total.
    pub patch_db: f64,
}

/// One candidate's readings on one window.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    /// The focused distance (dB); `None` when nothing in the window can be scored.
    pub distance: Option<f64>,
    /// The candidate's scored energy over the target's (dB); `None` when either is silent there.
    pub level_db: Option<f64>,
    /// How much energy the candidate puts between the partials against the target's there (dB, 90th percentile of
    /// frames where the target has more than its own leakage between them); with a band focus, the band against the
    /// whole target's.
    pub drown_db: Option<f64>,
    /// The candidate's pitch against the performance (a partial focus, a pitched candidate).
    pub pitch: Option<Pitch>,
    /// Partials the target has and the candidate lacks (at most five, largest first).
    pub missing: Vec<Collision>,
    /// Partials the candidate has and the target lacks.
    pub extra: Vec<Collision>,
    /// Cells scored.
    pub scored: usize,
    /// Cells in all.
    pub cells: usize,
}

/// The candidate `x` (the window's samples through its channel) against `a`.
pub fn read(w: &Window, a: &Against, x: &[f32]) -> Reading {
    let c = measure(w, x);
    let (mut ea, mut ec) = (0.0, 0.0);
    for (f, sc) in a.scored.iter().enumerate() {
        for (i, s) in sc.iter().enumerate() {
            if *s {
                ea += a.m.excess[f][i];
                ec += c.excess[f][i];
            }
        }
    }
    let lv = |e: f64, total: f64| db10((e / total).max(FLOOR_REL));
    let (distance, level_db) = if a.scored_cells == 0 || ea <= 0.0 {
        (None, None)
    } else if ec <= 0.0 {
        (Some(CAP_DB), None)
    } else {
        let mut sum = 0.0;
        for (f, sc) in a.scored.iter().enumerate() {
            for (i, s) in sc.iter().enumerate() {
                if *s {
                    sum += (lv(a.m.excess[f][i], ea) - lv(c.excess[f][i], ec))
                        .abs()
                        .min(CAP_DB);
                }
            }
        }
        (Some(sum / a.scored_cells as f64), Some(db10(ec / ea)))
    };
    // Drowning (partials only): with its partials at the target's level, the candidate's energy between them against
    // what the target's other sources have there.
    let mut drown_db = None;
    if let (Layout::Partials(_), Some(level)) = (&w.layout, level_db) {
        let (mut sa, mut sc) = (0.0, 0.0);
        for f in 0..c.band.len() {
            sa += (a.m.band[f] - a.m.inmask[f]).max(0.0);
            sc += (c.band[f] - c.inmask[f]).max(0.0);
        }
        if sa > 0.0 && sc > 0.0 {
            drown_db = Some(db10(sc / sa) - level);
        }
    }
    let pitch = pitch_of(w, &c);
    let (missing, extra) = if ea > 0.0 && ec > 0.0 {
        collisions(w, a, &c, ea, ec)
    } else {
        (Vec::new(), Vec::new())
    };
    Reading {
        distance,
        level_db,
        drown_db,
        pitch,
        missing,
        extra,
        scored: a.scored_cells,
        cells: a.cells,
    }
}

fn band_name(lo: f64, hi: f64) -> String {
    let f = |x: f64| {
        if x >= 1000.0 {
            format!("{}k", (x / 100.0).round() / 10.0)
        } else {
            format!("{}", x.round())
        }
    };
    format!("{}-{} Hz", f(lo), f(hi))
}

/// Per partial (voice and harmonic) or band over the window: the level-matched means where scored.
fn collisions(
    w: &Window,
    a: &Against,
    c: &Measured,
    ea: f64,
    ec: f64,
) -> (Vec<Collision>, Vec<Collision>) {
    use std::collections::BTreeMap;
    // key -> (Σ xa, Σ xc, Σ hz, frames, frames supported)
    type Sums = (f64, f64, f64, usize, usize);
    let mut acc: BTreeMap<(usize, u32), Sums> = BTreeMap::new();
    let mut names: BTreeMap<(usize, u32), String> = BTreeMap::new();
    match &w.layout {
        Layout::Partials(frames) => {
            for (f, fr) in frames.iter().enumerate() {
                for (i, cell) in fr.cells.iter().enumerate() {
                    if !a.scored[f][i] {
                        continue;
                    }
                    let e = acc
                        .entry((cell.voice, cell.k))
                        .or_insert((0.0, 0.0, 0.0, 0, 0));
                    e.0 += a.m.excess[f][i] / ea;
                    e.1 += c.excess[f][i] / ec;
                    e.2 += cell.hz;
                    e.3 += 1;
                    e.4 += usize::from(a.supported[f][i]);
                    names.entry((cell.voice, cell.k)).or_insert_with(|| {
                        format!(
                            "{} h{}",
                            w.voices.get(cell.voice).map_or("?", |v| v.label.as_str()),
                            cell.k
                        )
                    });
                }
            }
        }
        Layout::Band(bands) => {
            for f in 0..a.scored.len() {
                for (i, (_, _, lo, hi)) in bands.iter().enumerate() {
                    let e = acc.entry((0, i as u32)).or_insert((0.0, 0.0, 0.0, 0, 0));
                    e.0 += a.m.excess[f][i] / ea;
                    e.1 += c.excess[f][i] / ec;
                    e.2 += math::pow(lo * hi, 0.5);
                    e.3 += 1;
                    e.4 += 1;
                    names
                        .entry((0, i as u32))
                        .or_insert_with(|| band_name(*lo, *hi));
                }
            }
        }
    }
    let frames = a.scored.len().max(1) as f64;
    let (mut missing, mut extra) = (Vec::new(), Vec::new());
    for (key, (sa, sc, shz, n, sup)) in &acc {
        // Averaged over the window's frames (a partial scored in few frames weighs less).
        let (ta, tc) = (
            db10((sa / frames).max(FLOOR_REL)),
            db10((sc / frames).max(FLOOR_REL)),
        );
        let col = Collision {
            what: names.get(key).cloned().unwrap_or_default(),
            hz: shz / (*n).max(1) as f64,
            target_db: ta,
            patch_db: tc,
        };
        if ta - tc >= 10.0 && ta >= -40.0 && *sup as f64 >= 0.3 * *n as f64 {
            missing.push(col);
        } else if tc - ta >= 10.0 && tc >= -40.0 {
            extra.push(col);
        }
    }
    let by_gap = |x: &Collision, y: &Collision, s: f64| {
        let (gx, gy) = (
            s * (x.target_db - x.patch_db),
            s * (y.target_db - y.patch_db),
        );
        gy.total_cmp(&gx).then(x.hz.total_cmp(&y.hz))
    };
    missing.sort_by(|x, y| by_gap(x, y, 1.0));
    extra.sort_by(|x, y| by_gap(x, y, -1.0));
    missing.truncate(5);
    extra.truncate(5);
    (missing, extra)
}

// ---------------------------------------------------------------------------------------------------------------
// Guards, a window's verdict and the score
// ---------------------------------------------------------------------------------------------------------------

/// What a guard or a bound says about a candidate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Flag {
    /// Its partials are more than [`LOUDER_DB`] over the target's (and [`REF_LOUDER_DB`] over the reference's).
    Louder,
    /// The same sound as the reference in every reward window, only at another level.
    GainOnly,
    /// Its pitch moved more than [`NOTES_CENTS`] from the performance (or the reference), or it gained or lost a
    /// sub-octave.
    NotesChanged,
    /// It puts as much energy between the partials as the target's other sources have there.
    Drowns,
    /// It leaves a protect window's bound.
    ProtectBroken,
    /// It is silent in a reward window's focus.
    Silent,
}

impl Flag {
    /// Its name in the output.
    pub const fn name(self) -> &'static str {
        match self {
            Flag::Louder => "louder",
            Flag::GainOnly => "gain_only",
            Flag::NotesChanged => "notes_changed",
            Flag::Drowns => "drowns",
            Flag::ProtectBroken => "protect_broken",
            Flag::Silent => "silent",
        }
    }

    /// Whether it rejects the candidate (the rest only flag it).
    pub const fn rejects(self) -> bool {
        matches!(
            self,
            Flag::NotesChanged | Flag::Drowns | Flag::ProtectBroken | Flag::Silent
        )
    }
}

/// The overall verdict.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    /// No guard fired.
    Ok,
    /// A guard flags it (louder, gain only).
    Flagged,
    /// A guard rejects it (notes changed, drowning, a protect bound, silence).
    Rejected,
}

impl Verdict {
    /// Its name in the output.
    pub const fn name(self) -> &'static str {
        match self {
            Verdict::Ok => "ok",
            Verdict::Flagged => "flagged",
            Verdict::Rejected => "rejected",
        }
    }
}

/// One window's judgement of a candidate.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowVerdict {
    /// The readings.
    pub reading: Reading,
    /// What its guards say.
    pub flags: Vec<Flag>,
    /// A protect window: whether it stays within its bounds.
    pub protect_ok: Option<bool>,
    /// A protect window's penalty (0 inside its bounds).
    pub penalty: f64,
}

/// A candidate's judgement over every window.
#[derive(Clone, Debug, PartialEq)]
pub struct Judgement {
    /// Per window, in the spec's order.
    pub windows: Vec<WindowVerdict>,
    /// The weighted mean of the reward windows' distances (`None`: none could be scored).
    pub reward: Option<f64>,
    /// The protect windows' penalty.
    pub penalty: f64,
    /// `reward + penalty`: lower is better.
    pub score: f64,
    /// Every flag, once, sorted.
    pub flags: Vec<Flag>,
    /// Ok, flagged or rejected.
    pub verdict: Verdict,
    /// What the search adds to `score` for the guards (continuous where it can be): notes, drowning, silence.
    pub guard_penalty: f64,
}

/// Judge a candidate's readings. `reference` holds the reference's own readings on the same windows (guards are
/// relative to it when given).
pub fn verdict(
    windows: &[Window],
    readings: Vec<Reading>,
    reference: Option<&[Reading]>,
) -> Judgement {
    let mut out = Vec::with_capacity(readings.len());
    let (mut wsum, mut dsum, mut penalty, mut guard) = (0.0, 0.0, 0.0, 0.0);
    for (i, (w, r)) in windows.iter().zip(readings).enumerate() {
        let rf = reference.and_then(|v| v.get(i));
        let mut flags = Vec::new();
        let mut protect_ok = None;
        let mut pen = 0.0;
        match w.spec.role {
            Role::Reward => {
                if let Some(d) = r.distance {
                    wsum += w.spec.weight;
                    dsum += w.spec.weight * d;
                    if r.level_db.is_none() {
                        flags.push(Flag::Silent);
                        guard += CAP_DB;
                    }
                }
                if let Some(l) = r.level_db {
                    let over_ref = rf
                        .and_then(|x| x.level_db)
                        .is_none_or(|rl| l - rl > REF_LOUDER_DB);
                    if l > LOUDER_DB && over_ref {
                        flags.push(Flag::Louder);
                    }
                }
            }
            Role::Protect => {
                // Nothing to protect when the reference has nothing in the focus; a silent candidate breaks it.
                if let Some(d) = r.distance {
                    let l = r.level_db.map_or(CAP_DB, f64::abs);
                    pen = PROTECT_SLOPE
                        * ((d - w.spec.bound_db).max(0.0) + (l - w.spec.level_bound_db).max(0.0));
                    let ok = d <= w.spec.bound_db && l <= w.spec.level_bound_db;
                    if !ok {
                        flags.push(Flag::ProtectBroken);
                    }
                    protect_ok = Some(ok);
                    penalty += pen;
                }
            }
        }
        if let Some(p) = r.pitch {
            let (ro, rs) = rf
                .and_then(|x| x.pitch)
                .map_or((0.0, false), |x| (x.offset_cents, x.sub_octave));
            let moved = (p.offset_cents - ro).abs();
            if moved > NOTES_CENTS || p.sub_octave != rs {
                flags.push(Flag::NotesChanged);
            }
            guard +=
                0.5 * (moved - NOTES_CENTS).max(0.0) + if p.sub_octave == rs { 0.0 } else { 10.0 };
        }
        // Relative to the reference too when there is one: a patch is not drowning the mix by doing what the
        // current patch already does.
        if let Some(dr) = r.drown_db
            && w.spec.role == Role::Reward
        {
            let over = rf
                .and_then(|x| x.drown_db)
                .map_or(dr - DROWN_DB, |rd| (dr - DROWN_DB).min(dr - rd - DROWN_DB));
            if over >= 0.0 {
                flags.push(Flag::Drowns);
                guard += 2.0 * over + 2.0;
            }
        }
        out.push(WindowVerdict {
            reading: r,
            flags,
            protect_ok,
            penalty: pen,
        });
    }
    let reward = (wsum > 0.0).then(|| dsum / wsum);
    // Gain only: the reference's sound in every reward window, at another level.
    if let Some(rf) = reference {
        let mut same = true;
        let mut louder = false;
        let mut any = false;
        for (w, (v, r)) in windows.iter().zip(out.iter().zip(rf)) {
            if w.spec.role != Role::Reward {
                continue;
            }
            match (
                v.reading.distance,
                r.distance,
                v.reading.level_db,
                r.level_db,
            ) {
                (Some(a), Some(b), Some(la), Some(lb)) => {
                    any = true;
                    same &= (a - b).abs() <= GAIN_ONLY_DB;
                    louder |= (la - lb).abs() > REF_LOUDER_DB;
                }
                _ => same = false,
            }
        }
        if any && same && louder {
            for (w, v) in windows.iter().zip(out.iter_mut()) {
                if w.spec.role == Role::Reward {
                    v.flags.push(Flag::GainOnly);
                }
            }
        }
    }
    let mut flags: Vec<Flag> = out.iter().flat_map(|v| v.flags.iter().copied()).collect();
    flags.sort();
    flags.dedup();
    let verdict = if flags.iter().any(|f| f.rejects()) {
        Verdict::Rejected
    } else if flags.is_empty() {
        Verdict::Ok
    } else {
        Verdict::Flagged
    };
    Judgement {
        windows: out,
        reward,
        penalty,
        score: reward.unwrap_or(0.0) + penalty,
        flags,
        verdict,
        guard_penalty: guard,
    }
}

#[cfg(test)]
mod tests;
