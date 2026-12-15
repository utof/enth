//! **Lane PHR (2026-12-15).** The phrase judge behind `enth phrase judge|rank|refine`: a patch scored over several
//! windows of one played phrase against a target that may be a full mix, listening only where the instrument lives
//! (docs/recreation-wishlist.md, item 3; docs/agent-cli.md, "Judging a patch in a phrase"; docs/dsp/match.md,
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
//! **Partials that are not harmonics (lane JDT).** With a reference patch whose sound is not harmonic (a `modal`
//! bell's ratio list, a stiff `string`, a `partials` bank, a resonator that does not follow the note fully), a window
//! whose harmonics would miss its partials puts its bands on the reference's partials instead ([`model`]), with the
//! same widths, floors and readings; the cells' room (the gaps, the pitch search's span) is then the distance to the
//! nearest other partial instead of the fundamental, and there are no half-way points. A harmonic reference leaves
//! every window as it was, bit for bit.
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

pub mod facts;
pub mod model;
pub mod tuning;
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
/// An octave up counts when the notes' odd harmonics (the fundamental, 3, 5, ...) hold this many dB under their even
/// ones or less (lane FXJ, rv3 F1): a sound with only the even harmonics of a note plays the octave above it.
const OCTAVE_UP_DB: f64 = -20.0;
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
/// What the search adds once when a protect window is broken: the verdict rejects it, so the objective steps there,
/// by as much as for a sub-octave (lane JDG: without a step, refine traded 0.41 dB past a level bound for a better
/// reward window and returned a patch its own judge rejects; with a step of 2 it still did, 0.48 dB past, objective
/// 4.61 against the start's 10.56).
pub const PROTECT_STEP: f64 = 10.0;
/// A harmonic family follows the played notes when the fundamental the notes imply (each sounding note over its whole
/// multiple of the family) lies within this share of the family's, or within [`LOCK_BINS`] bins: the family's
/// fundamental is refined from peak bins, so at a bass's pitch it is off by up to half a bin (lane JDG measured 41.2 Hz
/// for a sub at 43.7 Hz with 5.9 Hz bins).
const LOCK_TOL: f64 = 0.025;
/// ... (see [`LOCK_TOL`]).
const LOCK_BINS: f64 = 0.75;
/// ... in at least this share of the frames it is found in.
const LOCK_FRAMES: f64 = 0.6;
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
    /// Protect: the most energy between the partials over the reference's, its partials level-matched (dB; lane
    /// JDG).
    pub drown_bound_db: f64,
    /// What it listens to.
    pub focus: Focus,
}

/// What the judge knows about the target's instrument besides the signals (lane JDG): from the reference patch and
/// the spec. It decides whether a harmonic family that follows the played notes is the instrument's own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Knowledge {
    /// The reference's tuning (its pitched layers), when there is a reference.
    pub reference: Option<tuning::Tuning>,
    /// The target is this instrument alone (`target_signal` `track` or `synth`): no other instrument plays in it.
    pub alone: bool,
    /// Effects the target went through after the instrument that no render of the patch has (the spec's
    /// `target_fx_after`, from the capture receipt).
    pub fx_after: Vec<String>,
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

/// One harmonic of one voice in one frame (or one partial of a component of the reference's model).
#[derive(Clone, Debug, PartialEq)]
struct Cell {
    /// The voice and the harmonic number (with a model: the partial's number in its component's set).
    voice: usize,
    k: u32,
    /// With a model, the component it belongs to, from 1 (0: a harmonic of the note).
    part: u16,
    /// With a model, the room around it: the distance to the nearest other partial, at most its component's
    /// fundamental (what a harmonic's fundamental is without one: its gaps, the pitch search's span).
    room: Option<f64>,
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
    /// The reference's partials, when the window follows them instead of the harmonics.
    model: Option<Arc<model::Model>>,
    /// The window keeps the harmonic focus though the reference is not harmonic there: why.
    warning: Option<String>,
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

    /// The reference's partials it follows instead of the harmonics, in words (`modal1 ratios 1, 2.756, 5.404`).
    pub fn model_words(&self) -> Option<String> {
        self.model.as_ref().map(|m| m.words())
    }

    /// Why it follows the harmonics though the reference is not harmonic there.
    pub fn focus_warning(&self) -> Option<&str> {
        self.warning.as_deref()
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
fn spacing_at(
    voices: &[Voice],
    p: &Partials,
    m: Option<&model::Model>,
    focus: &Focus,
    t: f64,
) -> Option<f64> {
    let mut f: Vec<f64> = Vec::new();
    let shift = math::exp2(p.transpose_st / 12.0);
    for v in voices.iter().filter(|v| v.sounds_at(t)) {
        if let Some(m) = m {
            let note = v.midi_at(t) + p.transpose_st;
            for c in &m.components {
                let f0 = c.f0(note);
                f.extend(
                    c.ratios(p.max_harmonic.min(24))
                        .iter()
                        .map(|(_, r)| f0 * r)
                        .filter(|hz| *hz <= focus.hi_hz && *hz < MODEL_TOP * RATE_F),
                );
                f.push(f0);
            }
            continue;
        }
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
fn partial_fft_len(
    spec: &WindowSpec,
    p: &Partials,
    m: Option<&model::Model>,
    voices: &[Voice],
) -> usize {
    let span = spec.end_s - spec.start_s;
    let spacing = [0.05, 0.25, 0.5, 0.75, 0.95]
        .iter()
        .filter_map(|q| spacing_at(voices, p, m, &spec.focus, spec.start_s + q * span))
        .min_by(f64::total_cmp)
        .unwrap_or(100.0);
    next_pow2(8.0 * RATE_F / spacing).clamp(2048, 16384)
}

/// A model's partials above this fraction of the rate are silent (`modal`'s and `partials`' alias fade ends there).
const MODEL_TOP: f64 = 0.45;

/// The partials of the voices sounding at `t` on `grid`: their harmonics, or with a model the partials of its
/// components.
fn frame_layout(
    voices: &[Voice],
    p: &Partials,
    m: Option<&model::Model>,
    grid: &Grid,
    t: f64,
) -> Frame {
    let (lo, hi) = (grid.lo_bin, grid.hi_bin);
    let bin = grid.bin_hz;
    let shift = math::exp2(p.transpose_st / 12.0);
    let ratio = math::exp2(p.width_cents / 2400.0) - 1.0;
    let mut cells = Vec::new();
    let mut f0s: Vec<(usize, f64)> = Vec::new();
    // Where the pitch goes while the frame looks (the middle half of its window, where the Hann holds most of its
    // weight): a bending partial is followed over the whole of its path.
    let reach = 0.25 * grid.n as f64 / RATE_F;
    // (voice, harmonic or partial number, component from 1 or 0, Hz, its fundamental, how far it moves)
    let mut wanted: Vec<(usize, u32, u16, f64, f64, f64)> = Vec::new();
    for (vi, v) in voices.iter().enumerate() {
        if !v.sounds_at(t) {
            continue;
        }
        let f0 = v.hz_at(t) * shift;
        let (a, b) = (v.hz_at(t - reach) * shift, v.hz_at(t + reach) * shift);
        let mv = 0.5 * (a.max(b).max(f0) - a.min(b).min(f0));
        f0s.push((vi, f0));
        if let Some(m) = m {
            let at = |dt: f64| v.midi_at(t + dt) + p.transpose_st;
            for (ci, c) in m.components.iter().enumerate() {
                let fc = c.f0(at(0.0));
                let (ca, cb) = (c.f0(at(-reach)), c.f0(at(reach)));
                let mvc = 0.5 * (ca.max(cb).max(fc) - ca.min(cb).min(fc));
                for (num, r) in c.ratios(p.max_harmonic) {
                    let hz = fc * r;
                    if hz > hi as f64 * bin + 0.5 * bin
                        || hz < lo as f64 * bin - 0.5 * bin
                        || hz >= MODEL_TOP * RATE_F
                    {
                        continue;
                    }
                    // The same partial from an earlier component of this voice is one cell.
                    if wanted.iter().any(|w| w.0 == vi && (w.3 - hz).abs() <= bin) {
                        continue;
                    }
                    let part = u16::try_from(ci + 1).unwrap_or(u16::MAX);
                    wanted.push((vi, num, part, hz, fc, mvc * r));
                }
            }
            continue;
        }
        for k in 1..=p.max_harmonic {
            let hz = f0 * f64::from(k);
            if hz > hi as f64 * bin + 0.5 * bin {
                break;
            }
            if hz < lo as f64 * bin - 0.5 * bin {
                continue;
            }
            wanted.push((vi, k, 0, hz, f0, mv * f64::from(k)));
        }
    }
    // Every partial of every sounding voice, in frequency order: a band is at most a quarter of the way to the
    // nearest other partial (one within a bin is the same partial), so the notes of a chord leave room between them.
    let mut all: Vec<f64> = wanted.iter().map(|w| w.3).collect();
    all.sort_by(f64::total_cmp);
    for (vi, k, part, hz, f0, moves) in wanted {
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
                part,
                room: m.map(|_| nearest.min(f0)),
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
        let f0 = c.room.unwrap_or_else(|| {
            f0s.iter()
                .find(|(vi, _)| *vi == c.voice)
                .map_or(c.hz, |(_, f)| *f)
        });
        let a = (((c.hz - 0.5 * f0) / bin).round().max(lo as f64)) as usize;
        let z = (((c.hz + 0.5 * f0) / bin).round().min(hi as f64)) as usize;
        c.gaps = (a..=z.max(a)).filter(|b| !guard[b - lo]).collect();
    }
    let mut halves: Vec<usize> = Vec::new();
    // A model has no half-way points: the sub-octave check reads harmonics.
    for (_, f0) in f0s.iter().filter(|_| m.is_none()) {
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
#[cfg(test)]
pub fn prepare(specs: &[WindowSpec], voices: &[Voice]) -> Vec<Window> {
    prepare_with(specs, voices, None)
}

/// Every window ready to judge against a reference whose partials are `reference` (lane JDT): a partial focus
/// follows them where the harmonics would miss them ([`model::Model::placement`]).
pub fn prepare_with(
    specs: &[WindowSpec],
    voices: &[Voice],
    reference: Option<&model::Model>,
) -> Vec<Window> {
    let mut planner = FftPlanner::new(FftPath::Scalar);
    let shared = reference.map(|m| Arc::new(m.clone()));
    specs
        .iter()
        .map(|spec| {
            let placement = match (&spec.focus.partials, reference) {
                (Some(p), Some(m)) => m.placement(p),
                _ => model::Placement::Harmonic,
            };
            let (model, warning) = match placement {
                model::Placement::Harmonic => (None, None),
                model::Placement::Model => (shared.clone(), None),
                model::Placement::HarmonicWarned(w) => (None, Some(w)),
            };
            let m = model.as_deref();
            let (n, hop) = match &spec.focus.partials {
                Some(p) => {
                    let n = partial_fft_len(spec, p, m, voices);
                    (n, n / 4)
                }
                None => (2048, 512),
            };
            let grid = Grid::new(spec, n, hop);
            let layout = match &spec.focus.partials {
                Some(p) => Layout::Partials(
                    (0..grid.frames)
                        .map(|f| frame_layout(voices, p, m, &grid, grid.centre_s(f)))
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
                model,
                warning,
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
    readings(w, spectrum(w, x), None)
}

/// Whether bin `b` lies on a partial of the harmonic family at `base` Hz: within a Hann window's main lobe (two bins)
/// and 2 cents of a whole multiple of it. Its fundamental is exact (it comes from the performance), so the margin is
/// narrow: at 7 cents a 41 Hz family covered every bin above 2 kHz in lane DOG's mix, and the floors fell back to
/// bins far from the cells.
fn on_family(b: usize, base: f64, bin: f64) -> bool {
    let hz = b as f64 * bin;
    let j = (hz / base).round().max(1.0);
    (hz - j * base).abs() <= 2.0 * bin + 0.001 * hz
}

/// The power spectrum of every frame of `x` on the window's band.
fn spectrum(w: &Window, x: &[f32]) -> Vec<Vec<f64>> {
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
    power
}

/// The readings of a spectrum on the window's layout. `own`: per frame, the fundamental of the instrument's own family
/// between the played partials (lane JDG), whose partials are then no part of the level between the harmonics: a
/// cell's floor is the median of its gap bins off that family's partials; when none is left, of the bins within one
/// and a half of its note's fundamental off the partials' guards and that family's partials; when none is left
/// there either, of its gap bins as they are.
fn readings(w: &Window, power: Vec<Vec<f64>>, own: Option<&[Option<f64>]>) -> Measured {
    let g = &w.grid;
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
                let base = own.and_then(|v| v.get(f).copied().flatten());
                let off_own = |b: &usize| base.is_none_or(|f0| !on_family(*b, f0, g.bin_hz));
                for c in &fr.cells {
                    let e: f64 = (c.b0..=c.b1).map(|b| p[b - lo]).sum();
                    let mut gaps: Vec<f64> = c
                        .gaps
                        .iter()
                        .filter(|b| off_own(b))
                        .map(|b| p[b - lo])
                        .collect();
                    let m = match median(&mut gaps) {
                        Some(m) => m,
                        None if base.is_some() => {
                            let span = c
                                .room
                                .map_or_else(|| 1.5 * c.hz / f64::from(c.k), |r| 1.5 * r);
                            let a = (((c.hz - span) / g.bin_hz).round().max(lo as f64)) as usize;
                            let z =
                                (((c.hz + span) / g.bin_hz).round().min(g.hi_bin as f64)) as usize;
                            let mut near: Vec<f64> = (a..=z.max(a))
                                .filter(|b| !fr.guard[b - lo] && off_own(b))
                                .map(|b| p[b - lo])
                                .collect();
                            let mut all: Vec<f64> = c.gaps.iter().map(|b| p[b - lo]).collect();
                            median(&mut near)
                                .or_else(|| median(&mut all))
                                .unwrap_or(f64::NAN)
                        }
                        None => f64::NAN,
                    };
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
// Families that follow the played notes (lane JDG)
// ---------------------------------------------------------------------------------------------------------------

/// The sounding voices' fundamentals at frame `f` (Hz, the focus's transpose added), lowest first.
fn sounding(w: &Window, f: usize) -> Vec<f64> {
    let t = w.grid.centre_s(f);
    let shift = w
        .spec
        .focus
        .partials
        .map_or(1.0, |p| math::exp2(p.transpose_st / 12.0));
    let mut hz: Vec<f64> = w
        .voices
        .iter()
        .filter(|v| v.sounds_at(t))
        .map(|v| v.hz_at(t) * shift)
        .collect();
    hz.sort_by(f64::total_cmp);
    hz
}

/// How a family between the played partials relates to the notes sounding in a frame.
#[derive(Clone, Debug, PartialEq)]
struct Lock {
    /// The fundamental its partials are whole multiples of, exact (it comes from the performance): the family's own
    /// fundamental, or the layers' when the family is a multiple of theirs.
    base: f64,
    /// The lowest note is this whole multiple of `base` (2: an octave under).
    under: u32,
    /// Two notes or more sound.
    chord: bool,
    /// The reference's layers make a family at `base` (their common fundamental is a whole fraction of each note's).
    by_layers: bool,
}

/// Whether a family at `f0` (an estimate, `bin` Hz bins) follows the notes sounding at `hz` (lowest first), its
/// partials then on a grid that holds every played partial; `layers`: the reference's layers' common fundamental as
/// `1/q` of the note, when it is one. Either each note is a whole multiple (1 to 8, one at least 2) of `f0`, or `f0`
/// is a whole multiple (1 to 8) of every note's `1/q` (in a focus above it, the layers' family shows from a multiple
/// of its fundamental). Each fundamental the notes imply lies within [`LOCK_TOL`] or [`LOCK_BINS`] of the estimate.
fn lock_of(f0: f64, hz: &[f64], bin: f64, layers: Option<u32>) -> Option<Lock> {
    if hz.is_empty() || f0 <= 0.0 {
        return None;
    }
    let tol = (LOCK_TOL * f0).max(LOCK_BINS * bin);
    let chord = hz.len() >= 2;
    // Under the notes.
    let ns: Option<Vec<u32>> = hz
        .iter()
        .map(|v| {
            let n = (v / f0).round();
            ((1.0..=8.0).contains(&n) && (v / n - f0).abs() <= tol).then_some(n as u32)
        })
        .collect();
    if let Some(ns) = ns
        && ns.iter().any(|n| *n >= 2)
    {
        return Some(Lock {
            base: hz[0] / f64::from(ns[0]),
            under: ns[0],
            chord,
            by_layers: layers.is_some_and(|q| ns.iter().all(|n| q % n == 0)),
        });
    }
    // A multiple of the layers' fundamental under every note.
    let q = layers.filter(|q| *q >= 2)?;
    let fits = hz.iter().all(|v| {
        let b = v / f64::from(q);
        let m = (f0 / b).round();
        (1.0..=8.0).contains(&m) && (f0 - m * b).abs() <= tol
    });
    fits.then(|| Lock {
        base: hz[0] / f64::from(q),
        under: q,
        chord,
        by_layers: true,
    })
}

/// The reasons a family that follows the notes is the instrument's own, in words; empty when nothing says so.
/// `ref_has`: the reference's own render has a family there.
fn own_reasons(k: &Knowledge, lock: &Lock, ref_has: bool) -> Vec<String> {
    let mut why = Vec::new();
    if k.alone {
        why.push("the target is this instrument alone (its track or synth)".to_owned());
    }
    if ref_has {
        why.push("the reference's own render has it too".to_owned());
    }
    if lock.by_layers
        && let Some(t) = &k.reference
    {
        let under = t.under();
        why.push(if under.is_empty() {
            "the reference's layers make it".to_owned()
        } else {
            format!(
                "the reference's {} plays under the notes",
                under.join(" and ")
            )
        });
    }
    if lock.chord && !k.fx_after.is_empty() {
        why.push("the chord's notes meet in the effects after the instrument".to_owned());
    }
    why
}

/// A whole fraction of the notes in words: `an octave under`.
fn under_words(n: u32) -> String {
    match n {
        2 => "an octave under".to_owned(),
        3 => "an octave and a fifth under".to_owned(),
        4 => "two octaves under".to_owned(),
        n => format!("at 1/{n} of"),
    }
}

/// A harmonic family that follows the played notes and is the instrument's own: a sub layer made harmonic by a
/// saturator after it, say. Its partials are the instrument's, so the cells it shares are scored (lane JDG).
#[derive(Clone, Debug, PartialEq)]
pub struct Own {
    /// The median fundamental over the frames it was found in (Hz): an estimate.
    pub f0_hz: f64,
    /// Its share of the band's energy over the window.
    pub share: f64,
    /// The share of frames it was found in.
    pub frames: f64,
    /// The lowest sounding note is this whole multiple of it (2: it plays an octave under).
    pub under: u32,
    /// What says it is the instrument's own.
    pub why: Vec<String>,
    /// The reference's own render does not make it, in most of its frames: something after the instrument did.
    pub made_after: bool,
}

/// The instrument's own family in one frame.
#[derive(Clone, Debug)]
struct OwnFrame {
    /// The family, its fundamental the one the notes imply.
    fam: FrameFamily,
    /// The lowest note is this whole multiple of it.
    under: u32,
    /// What says it is the instrument's own.
    why: Vec<String>,
    /// The reference's render has it in this frame.
    ref_has: bool,
}

/// Per frame of a window: the strongest family, split into the instrument's own and another source's.
struct Families {
    /// Another source's family per frame (what makes cells ambiguous).
    other: Vec<Option<FrameFamily>>,
    /// Per frame: the lowest note's multiple of the other family's fundamental, when it follows the notes and
    /// nothing says it is the instrument's.
    follows: Vec<Option<u32>>,
    /// The instrument's own family per frame.
    own: Vec<Option<OwnFrame>>,
}

/// Search every frame of `m` for harmonic families between the played partials: the strongest, and when that one
/// follows the notes and is the instrument's own, the next strongest without its partials.
fn families(w: &Window, m: &Measured, k: &Knowledge, reference: Option<&Measured>) -> Families {
    let g = &w.grid;
    let Layout::Partials(frames) = &w.layout else {
        let other = m.power.iter().map(|p| family_in(p, &|_| true, g)).collect();
        let n = m.power.len();
        return Families {
            other,
            follows: vec![None; n],
            own: vec![None; n],
        };
    };
    let (lo, bin) = (g.lo_bin, g.bin_hz);
    // The reference's layers' common fundamental, when it is a whole fraction 1/q of the note.
    let layers = k
        .reference
        .as_ref()
        .and_then(tuning::Tuning::common_fundamental)
        .and_then(|(p, q)| (p == 1 && q >= 2).then_some(q));
    let mut out = Families {
        other: Vec::with_capacity(frames.len()),
        follows: Vec::with_capacity(frames.len()),
        own: Vec::with_capacity(frames.len()),
    };
    for (f, (p, fr)) in m.power.iter().zip(frames).enumerate() {
        let usable = |b: usize| !fr.guard[b - lo];
        let first = family_in(p, &usable, g);
        let lock = first.and_then(|x| lock_of(x.f0, &sounding(w, f), bin, layers));
        let (Some(found), Some(lock)) = (first, lock) else {
            out.other.push(first);
            out.follows.push(None);
            out.own.push(None);
            continue;
        };
        let tol = (LOCK_TOL * found.f0).max(LOCK_BINS * bin);
        let ref_has = reference.is_some_and(|r| {
            family_in(&r.power[f], &usable, g).is_some_and(|y| (y.f0 - found.f0).abs() <= tol)
        });
        let why = own_reasons(k, &lock, ref_has);
        if why.is_empty() {
            out.other.push(first);
            out.follows.push(Some(lock.under));
            out.own.push(None);
            continue;
        }
        // The instrument's own, its fundamental the one the notes imply (exact, where the estimate is off by up to half
        // a bin): look again without its partials for another source.
        let base = lock.base;
        out.other
            .push(family_in(p, &|b| usable(b) && !on_family(b, base, bin), g));
        out.follows.push(None);
        out.own.push(Some(OwnFrame {
            fam: FrameFamily { f0: base, ..found },
            under: lock.under,
            why,
            ref_has,
        }));
    }
    out
}

/// The instrument's own family over a window, when it is there in at least [`FAMILY_MIN_FRAMES`] of the frames and
/// holds [`FAMILY_MIN_SHARE`] of the band (a stray frame is nothing).
fn own_of(own: &[Option<OwnFrame>], m: &Measured, read_ref: bool) -> Option<Own> {
    let found: Vec<Option<FrameFamily>> = own.iter().map(|o| o.as_ref().map(|x| x.fam)).collect();
    let fam = window_family(&found, m, 0)?;
    if fam.frames < FAMILY_MIN_FRAMES || fam.share < FAMILY_MIN_SHARE {
        return None;
    }
    let present: Vec<&OwnFrame> = own.iter().flatten().collect();
    let mut unders: Vec<u32> = present.iter().map(|x| x.under).collect();
    unders.sort_unstable();
    let under = unders[unders.len() / 2];
    // Every reason that holds in most of its frames, in a fixed order.
    let mut why: Vec<String> = Vec::new();
    for x in &present {
        for r in &x.why {
            if !why.contains(r)
                && 2 * present.iter().filter(|y| y.why.contains(r)).count() > present.len()
            {
                why.push(r.clone());
            }
        }
    }
    let lacks = present.iter().filter(|x| !x.ref_has).count();
    Some(Own {
        f0_hz: fam.f0_hz,
        share: fam.share,
        frames: fam.frames,
        under,
        why,
        made_after: read_ref && 2 * lacks > present.len(),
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
    /// It follows the played notes in most frames it is found in, the lowest this whole multiple of it (2: an
    /// octave under), and nothing says it is the instrument's own (lane JDG).
    pub follows: Option<u32>,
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
    /// The instrument's own family under the notes, when one is found (lane JDG).
    pub own: Option<Own>,
    /// Processing after the instrument may be present: its own family is not in the reference's render, or the
    /// spec lists effects after it (lane JDG).
    pub processing: bool,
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
    /// Cells left out because something else fills their band (neither supported nor quiet; lane JDG).
    pub masked: usize,
    /// The evidence (reward windows with partials).
    pub evidence: Option<Evidence>,
    /// Another source (reward windows).
    pub other: Option<Other>,
    /// Per frame, the fundamental of the instrument's own family between the played partials, when there is one: a
    /// candidate's floors leave its partials out too (lane JDG).
    own_base: Option<Vec<Option<f64>>>,
}

impl Against {
    /// Whether any candidate can be scored here: scored cells holding some of the target's energy. [`read`] gives no
    /// distance (`None`) otherwise, for every candidate alike (lane FXJ, rv3 F4).
    pub fn scorable(&self) -> bool {
        self.scored_cells > 0 && self.scored_energy() > 0.0
    }

    /// The target's energy over the scored cells, summed in [`read`]'s order.
    fn scored_energy(&self) -> f64 {
        let mut ea = 0.0;
        for (f, sc) in self.scored.iter().enumerate() {
            for (i, s) in sc.iter().enumerate() {
                if *s {
                    ea += self.m.excess[f][i];
                }
            }
        }
        ea
    }
}

fn pct(x: f64) -> String {
    format!("{} %", (x * 100.0).round())
}

/// How a window's comparison side is read: plain (the reference in a protect window: it is clean), or rich (the
/// target of a reward window: the evidence and the other-source reading, with what is known of the instrument and
/// the reference's own samples on the window, which tell its own families from another source's).
#[derive(Clone, Copy, Debug)]
pub enum Read<'a> {
    /// Cells only.
    Plain,
    /// Cells, evidence and other sources.
    Rich {
        /// What is known of the instrument.
        knowledge: &'a Knowledge,
        /// The reference's render on the window, through its channel.
        reference: Option<&'a [f32]>,
    },
}

/// Read the target (or the reference) on a window.
pub fn against(w: &Window, x: &[f32], how: Read<'_>) -> Against {
    let mut m = measure(w, x);
    let g = &w.grid;
    let rich = matches!(how, Read::Rich { .. });
    let fams = match how {
        Read::Plain => None,
        Read::Rich {
            knowledge,
            reference,
        } => {
            let r = reference.map(|r| measure(w, r));
            Some((
                families(w, &m, knowledge, r.as_ref()),
                knowledge,
                r.is_some(),
            ))
        }
    };
    match &w.layout {
        Layout::Band(bands) => {
            let n = bands.len();
            let scored: Vec<Vec<bool>> = m.excess.iter().map(|_| vec![true; n]).collect();
            let cells = n * m.excess.len();
            let other = fams.map(|(f, _, _)| band_other(&gate(f.other, &m), &m));
            Against {
                supported: scored.clone(),
                scored,
                cells,
                scored_cells: cells,
                ambiguous: 0,
                masked: 0,
                evidence: None,
                other,
                m,
                own_base: None,
            }
        }
        Layout::Partials(frames) => {
            let mut own_base: Option<Vec<Option<f64>>> = None;
            let (found, follows, own, knowledge) = match fams {
                Some((f, k, read_ref)) => {
                    let own = own_of(&f.own, &m, read_ref);
                    if own.is_some() {
                        // Its partials are the instrument's: no part of the level between the harmonics, on either
                        // side of the comparison.
                        let bases: Vec<Option<f64>> =
                            f.own.iter().map(|o| o.as_ref().map(|x| x.fam.f0)).collect();
                        m = readings(w, std::mem::take(&mut m.power), Some(&bases));
                        own_base = Some(bases);
                    }
                    let keep = gate_keeps(&f.other, &m);
                    let found = if keep {
                        f.other
                    } else {
                        vec![None; frames.len()]
                    };
                    let follows = if keep {
                        f.follows
                    } else {
                        vec![None; frames.len()]
                    };
                    (found, follows, own, Some(k))
                }
                None => (
                    vec![None; frames.len()],
                    vec![None; frames.len()],
                    None,
                    None,
                ),
            };
            let max_on =
                m.on.iter()
                    .flat_map(|v| v.iter().copied())
                    .fold(0.0f64, f64::max);
            let (mut scored, mut supported) = (Vec::new(), Vec::new());
            let (mut cells, mut n_scored, mut n_amb, mut n_sup) = (0usize, 0usize, 0usize, 0usize);
            let mut n_masked = 0usize;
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
                    n_masked += usize::from(!sup && !quiet);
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
                let counts = Counts {
                    cells,
                    shared: n_amb,
                    scored: n_scored,
                };
                let k = knowledge.unwrap_or_else(|| unreachable!("rich reads know"));
                let ot = partial_other(&found, &follows, own, &m, counts, on_share, k);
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
                masked: n_masked,
                evidence,
                other,
                own_base,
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

/// Whether the frames' families make a source: the window's family is there in at least [`FAMILY_MIN_FRAMES`] of
/// the frames and holds at least [`FAMILY_MIN_SHARE`] of the band's energy (a stray frame is no source).
fn gate_keeps(found: &[Option<FrameFamily>], m: &Measured) -> bool {
    window_family(found, m, 0)
        .is_some_and(|f| f.frames >= FAMILY_MIN_FRAMES && f.share >= FAMILY_MIN_SHARE)
}

/// The frames' families, kept only when they make a source ([`gate_keeps`]).
fn gate(found: Vec<Option<FrameFamily>>, m: &Measured) -> Vec<Option<FrameFamily>> {
    if gate_keeps(&found, m) {
        found
    } else {
        vec![None; found.len()]
    }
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
        follows: None,
    })
}

/// How a window's cells went: in all, left out as shared with another family, and scored.
#[derive(Clone, Copy, Debug)]
struct Counts {
    cells: usize,
    shared: usize,
    scored: usize,
}

fn partial_other(
    found: &[Option<FrameFamily>],
    follows: &[Option<u32>],
    own: Option<Own>,
    m: &Measured,
    counts: Counts,
    on_share: f64,
    k: &Knowledge,
) -> Other {
    let mut family = window_family(found, m, counts.shared);
    // It follows the notes when it does in most of the frames it is found in.
    if let Some(f) = family.as_mut() {
        let n_found = found.iter().flatten().count();
        let mut ns: Vec<u32> = follows.iter().flatten().copied().collect();
        if n_found > 0 && ns.len() as f64 >= LOCK_FRAMES * n_found as f64 {
            ns.sort_unstable();
            f.follows = Some(ns[ns.len() / 2]);
        }
    }
    let off_share = 1.0 - on_share;
    // The instrument's own family lies between the played partials too, and it is no other source.
    let off_other = (off_share - own.as_ref().map_or(0.0, |o| o.share)).max(0.0);
    // The played partials' share is an upper bound (it holds whatever else lands on them) and the family's a lower
    // bound (only what it has between them): within 3 dB of each other, the family may be the louder source.
    let by_family = family.as_ref().is_some_and(|f| f.share >= 0.5 * on_share);
    let dominates = by_family || off_other > 0.5;
    let processing = own.as_ref().is_some_and(|o| o.made_after) || !k.fx_after.is_empty();
    let mut parts: Vec<String> = Vec::new();
    if let Some(o) = &own {
        let mut t = format!(
            "the target has a harmonic family {} the played notes that follows them (near {} Hz, an estimate; found in {} of the frames, {} of the band's energy): it is the instrument's own, as {}, so the partials it shares are scored",
            under_words(o.under),
            o.f0_hz.round(),
            pct(o.frames),
            pct(o.share),
            o.why.join(" and ")
        );
        if o.made_after {
            t.push_str("; the reference's own render does not make it, so processing after the instrument may be present (a saturator or another effect after it turns the layer harmonic): a patch reaches that only with drive of its own");
        }
        parts.push(t);
    }
    if !k.fx_after.is_empty() {
        parts.push(format!(
            "the spec says the target went through {} after the instrument: what that adds is in the target and in no render of a patch, so compare candidates with each other rather than with 0",
            k.fx_after.join(", ")
        ));
    }
    let shared = (counts.shared > 0).then(|| {
        let share = counts.shared as f64 / counts.cells.max(1) as f64;
        let mut t = format!(
            "{} of the window's {} partial readings ({}) are left out as shared with it (either source may have made them)",
            counts.shared,
            counts.cells,
            pct(share)
        );
        if 2 * counts.shared >= counts.cells {
            if counts.scored == 0 {
                t.push_str("; that is most of this window, and no reading is left to give it a distance");
            } else {
                let _ = write!(
                    t,
                    "; that is most of this window, so its distance rests on the {} readings left",
                    counts.scored
                );
            }
        }
        t
    });
    let fam_text = family.as_ref().map(|f| match f.follows {
        Some(n) => {
            let st = -12.0 * math::log2(f64::from(n));
            format!(
                "a harmonic family {} the played notes follows them (near {} Hz, an estimate; found in {} of the frames, {} of the band's energy): another instrument doubling the line, or a layer of this one {}; its partials include the played ones",
                under_words(n),
                f.f0_hz.round(),
                pct(f.frames),
                pct(f.share),
                if k.reference.is_some() {
                    format!(
                        "that the reference does not have (a reference with that layer explains it; or follow the line there with focus.transpose_st {})",
                        crate::out::round4(st)
                    )
                } else {
                    format!(
                        "(no reference patch says which: give one with that layer, or follow the line there with focus.transpose_st {})",
                        crate::out::round4(st)
                    )
                }
            )
        }
        None => format!(
            "a harmonic family near {} Hz (an estimate, found in {} of the frames) holds {} of the band's energy",
            f.f0_hz.round(),
            pct(f.frames),
            pct(f.share)
        ),
    });
    if dominates {
        let mut s = format!(
            "another source may dominate here: {} of the band's energy lies between the played partials, {} on them",
            pct(off_share),
            pct(on_share)
        );
        if let Some(t) = &fam_text {
            s.push_str("; ");
            s.push_str(t);
        }
        if let Some(t) = &shared {
            s.push_str("; ");
            s.push_str(t);
        }
        parts.push(s);
    } else if let Some(t) = fam_text {
        let mut s = format!(
            "a second source is present: {t}; the played partials still hold more ({})",
            pct(on_share)
        );
        if let Some(t) = &shared {
            s.push_str("; ");
            s.push_str(t);
        }
        parts.push(s);
    }
    Other {
        dominates,
        off_share,
        family,
        own,
        processing,
        words: (!parts.is_empty()).then(|| parts.join(". ")),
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
        own: None,
        processing: false,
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
    /// The notes' odd harmonics [`OCTAVE_UP_DB`] under their even ones: it plays an octave over them (lane FXJ). Read
    /// on the harmonics of the notes only (not with a model), from odd ones no other note's partial sits near.
    pub octave_up: bool,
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
    // The strongest power near the notes' odd and even harmonics (the octave-up check).
    let (mut odd, mut odd_n, mut even, mut even_n) = (0.0, 0usize, 0.0, 0usize);
    for (f, fr) in frames.iter().enumerate() {
        let p = &m.power[f];
        let mut found: Vec<(f64, f64)> = Vec::new();
        for c in &fr.cells {
            let f0 = c.room.unwrap_or_else(|| c.hz / f64::from(c.k));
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
            if c.part == 0 && c.room.is_none() {
                if c.k % 2 == 0 {
                    even += bv.max(0.0);
                    even_n += 1;
                } else if !fr
                    .cells
                    .iter()
                    .any(|o| o.voice != c.voice && (o.hz - c.hz).abs() <= span + bin)
                {
                    odd += bv.max(0.0);
                    odd_n += 1;
                }
            }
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
    let (odd_avg, even_avg) = (odd / odd_n.max(1) as f64, even / even_n.max(1) as f64);
    let octave_up = odd_n >= 3
        && even_n >= 3
        && even_avg > 0.0
        && db10(odd_avg.max(1e-30) / even_avg) <= OCTAVE_UP_DB;
    Some(Pitch {
        offset_cents: offset,
        sub_octave,
        octave_up,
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
    /// How much energy the candidate puts between the partials against the target's there, with its partials at the
    /// target's level (dB: the two sums over the window's frames, less `level_db`). `None` with a band focus, or when
    /// either side is silent in the focus or has nothing between the partials. [`verdict_dropping`] flags
    /// [`Flag::Drowns`] from [`DROWN_DB`] up (with a reference, only when it is also that far over the reference's
    /// own), and in a protect window from its `drown_bound_db` up.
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
    let c = readings(w, spectrum(w, x), a.own_base.as_deref());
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
    let mut acc: BTreeMap<(usize, u16, u32), Sums> = BTreeMap::new();
    let mut names: BTreeMap<(usize, u16, u32), String> = BTreeMap::new();
    match &w.layout {
        Layout::Partials(frames) => {
            for (f, fr) in frames.iter().enumerate() {
                for (i, cell) in fr.cells.iter().enumerate() {
                    if !a.scored[f][i] {
                        continue;
                    }
                    let e = acc
                        .entry((cell.voice, cell.part, cell.k))
                        .or_insert((0.0, 0.0, 0.0, 0, 0));
                    e.0 += a.m.excess[f][i] / ea;
                    e.1 += c.excess[f][i] / ec;
                    e.2 += cell.hz;
                    e.3 += 1;
                    e.4 += usize::from(a.supported[f][i]);
                    names
                        .entry((cell.voice, cell.part, cell.k))
                        .or_insert_with(|| {
                            let voice = w.voices.get(cell.voice).map_or("?", |v| v.label.as_str());
                            let component = w
                                .model
                                .as_ref()
                                .zip(usize::from(cell.part).checked_sub(1))
                                .and_then(|(m, i)| m.components.get(i));
                            match component {
                                Some(c) => format!("{voice} {} p{}", c.id, cell.k),
                                None => format!("{voice} h{}", cell.k),
                            }
                        });
                }
            }
        }
        Layout::Band(bands) => {
            for f in 0..a.scored.len() {
                for (i, (_, _, lo, hi)) in bands.iter().enumerate() {
                    let e = acc.entry((0, 0, i as u32)).or_insert((0.0, 0.0, 0.0, 0, 0));
                    e.0 += a.m.excess[f][i] / ea;
                    e.1 += c.excess[f][i] / ec;
                    e.2 += math::pow(lo * hi, 0.5);
                    e.3 += 1;
                    e.4 += 1;
                    names
                        .entry((0, 0, i as u32))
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
    /// sub-octave or an octave up: by its own tuning's exact size ([`Notes::Exact`]), or else by the estimate. Or its
    /// voice drops notes the performance plays ([`verdict_dropping`]).
    NotesChanged,
    /// It puts [`DROWN_DB`] more energy between the partials than the target has there (and than the reference does,
    /// with one; a protect window: its `drown_bound_db` more than the reference).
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
    /// The rejecting guards that apply to this window, each a value against its limit (lane GFT): the window is
    /// rejected exactly when one of them is broken ([`Bound::broken`]).
    pub bounds: Vec<Bound>,
}

/// One of the judge's rejecting guards on one window as a bound (lane GFT): `value` must stay at or under `limit`.
/// The verdict rejects a candidate exactly when one of its bounds is broken, so a search can keep them as
/// constraints ([`constraint_components`]) instead of adding the guards' penalty.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bound {
    /// Which guard.
    pub kind: BoundKind,
    /// What the candidate reads, in the kind's unit.
    pub value: f64,
    /// The most it may read.
    pub limit: f64,
}

impl Bound {
    /// Whether the candidate breaks it (a value that is not a number breaks it too).
    #[must_use]
    pub fn broken(&self) -> bool {
        !matches!(
            self.value.partial_cmp(&self.limit),
            Some(std::cmp::Ordering::Less | std::cmp::Ordering::Equal)
        )
    }
}

/// The judge's rejecting guards, one per bound of a window (lane GFT).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BoundKind {
    /// A reward window with something to score and no level: 1 when silent, at most 0 (`silent`).
    Silent,
    /// A protect window's distance from the reference, dB, at most its `bound_db` (`protect_broken`).
    ProtectDistance,
    /// A protect window's level difference from the reference, dB, at most its `level_bound_db` (`protect_broken`).
    ProtectLevel,
    /// How far the notes moved from the reference's, cents, at most [`NOTES_CENTS`] (`notes_changed`).
    NotesCents,
    /// 1 when the sub-octave or the octave up differs from the reference's, at most 0 (`notes_changed`; with an
    /// exact size the octaves are in [`BoundKind::NotesCents`] and this is 0).
    NotesOctave,
    /// How far the focus drowns past its allowance, dB, below 0 (`drowns`: 0 or more rejects).
    Drowns,
    /// 1 when its voice drops a note the performance plays in the window (mono, legato or too little polyphony for
    /// the notes held at once) and the reference's does not drop the same, at most 0 (`notes_changed`; lane FXJ).
    NotesDropped,
}

impl BoundKind {
    /// Every kind, in the order [`constraint_components`] lays them out per window.
    pub const ALL: [BoundKind; 7] = [
        BoundKind::Silent,
        BoundKind::ProtectDistance,
        BoundKind::ProtectLevel,
        BoundKind::NotesCents,
        BoundKind::NotesOctave,
        BoundKind::Drowns,
        BoundKind::NotesDropped,
    ];

    /// Its name in the output.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            BoundKind::Silent => "silent",
            BoundKind::ProtectDistance => "protect_distance",
            BoundKind::ProtectLevel => "protect_level",
            BoundKind::NotesCents => "notes_cents",
            BoundKind::NotesOctave => "notes_octave",
            BoundKind::Drowns => "drowns",
            BoundKind::NotesDropped => "notes_dropped",
        }
    }

    /// Its unit in the output.
    #[must_use]
    pub const fn unit(self) -> &'static str {
        match self {
            BoundKind::Silent | BoundKind::NotesOctave | BoundKind::NotesDropped => "flag",
            BoundKind::ProtectDistance | BoundKind::ProtectLevel | BoundKind::Drowns => "dB",
            BoundKind::NotesCents => "cents",
        }
    }

    /// The weight of a unit past the bound when infeasible candidates are ranked by how far they break their
    /// bounds: the guards' own slopes ([`PROTECT_SLOPE`] per dB, 0.5 per cent, 10 for an octave, 2 per dB of
    /// drowning, [`CAP_DB`] for silence), so the constrained search's way back to feasibility follows what the
    /// penalty charges. A power of two or applied to a 0/1 flag, so weighting changes no bound's verdict.
    #[must_use]
    pub const fn weight(self) -> f64 {
        match self {
            BoundKind::Silent => CAP_DB,
            BoundKind::ProtectDistance | BoundKind::ProtectLevel => PROTECT_SLOPE,
            BoundKind::NotesCents => 0.5,
            BoundKind::NotesOctave | BoundKind::NotesDropped => 10.0,
            BoundKind::Drowns => 2.0,
        }
    }

    /// The limit of this kind on a window (fixed per spec): what [`constraint_components`] fills in where the
    /// guard does not apply.
    fn limit(self, w: &Window) -> f64 {
        match self {
            BoundKind::Silent | BoundKind::NotesOctave | BoundKind::NotesDropped => 0.0,
            BoundKind::ProtectDistance => w.spec.bound_db,
            BoundKind::ProtectLevel => w.spec.level_bound_db,
            BoundKind::NotesCents => NOTES_CENTS,
            // Drowning rejects at 0 and over: the largest value below 0 is the limit.
            BoundKind::Drowns => -f64::from_bits(1),
        }
    }
}

/// The judge's rejecting guards as a search's constraint components (lane GFT): per window, per [`BoundKind::ALL`],
/// the bound's value times the kind's weight, or its limit times the weight where the guard does not apply to that
/// window or this candidate. Feasible ([`constraint_limits`] all kept) exactly when the verdict is not rejected.
#[must_use]
pub fn constraint_components(windows: &[Window], j: &Judgement) -> Vec<f64> {
    let mut out = Vec::with_capacity(windows.len() * BoundKind::ALL.len());
    for (w, v) in windows.iter().zip(&j.windows) {
        for k in BoundKind::ALL {
            let value = v
                .bounds
                .iter()
                .find(|b| b.kind == k)
                .map_or_else(|| k.limit(w), |b| b.value);
            out.push(k.weight() * value);
        }
    }
    out
}

/// The upper limits that go with [`constraint_components`], in its layout.
#[must_use]
pub fn constraint_limits(windows: &[Window]) -> Vec<f64> {
    windows
        .iter()
        .flat_map(|w| BoundKind::ALL.map(|k| k.weight() * k.limit(w)))
        .collect()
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
    /// What its own patch says about its notes (lane JDG).
    pub notes: Notes,
}

/// What the candidate's own patch says about its notes, read before any estimate (lane JDG; [`tuning`]).
#[derive(Clone, Debug, PartialEq)]
pub enum Notes {
    /// Its tuning is the reference's (or, without a reference, it plays the notes as written): the performance's
    /// notes are its notes, so `notes_changed` never fires whatever the spectrum suggests.
    Kept,
    /// Its tuning differs, and its own parameters size the move exactly (lane FXJ, rv3 F1: every layer moved by one
    /// size, or their common fundamental; [`tuning::Tuning::exact_move`]): that size decides, not the estimate.
    Exact {
        /// What differs, in words (`osc1.semi 0 -> 12 (+1200 cents)`).
        differs: Vec<String>,
        /// How far every note moved (cents; an octave up is +1200).
        cents: f64,
    },
    /// Its tuning differs, or nothing says it plays the notes as written: the pitch estimate decides.
    Estimate {
        /// What differs, in words (`osc1.fine 0 -> 45`).
        differs: Vec<String>,
    },
}

/// [`verdict_dropping`] with no dropped notes (the unit tests' entry).
#[cfg(test)]
pub fn verdict(
    windows: &[Window],
    readings: Vec<Reading>,
    reference: Option<&[Reading]>,
    notes: Notes,
) -> Judgement {
    verdict_dropping(windows, readings, reference, notes, &[])
}

/// Judge a candidate's readings. `reference` holds the reference's own readings on the same windows (guards are
/// relative to it when given); `notes` is what the candidate's own patch says about its notes; `dropped` holds the
/// performance's notes (`(on, off)`, seconds) that the candidate's voice drops and the reference's does not (lane
/// FXJ, rv3 F5; [`tuning::dropped`]): a window with a pitch reading that one of them overlaps changes the notes
/// (bound [`BoundKind::NotesDropped`], `notes_changed`, 10 for the search).
pub fn verdict_dropping(
    windows: &[Window],
    readings: Vec<Reading>,
    reference: Option<&[Reading]>,
    notes: Notes,
    dropped: &[(f64, f64)],
) -> Judgement {
    let mut out = Vec::with_capacity(readings.len());
    let (mut wsum, mut dsum, mut penalty, mut guard) = (0.0, 0.0, 0.0, 0.0);
    for (i, (w, r)) in windows.iter().zip(readings).enumerate() {
        let rf = reference.and_then(|v| v.get(i));
        let mut flags = Vec::new();
        let mut bounds = Vec::new();
        let mut protect_ok = None;
        let mut pen = 0.0;
        match w.spec.role {
            Role::Reward => {
                if let Some(d) = r.distance {
                    wsum += w.spec.weight;
                    dsum += w.spec.weight * d;
                    bounds.push(Bound {
                        kind: BoundKind::Silent,
                        value: if r.level_db.is_none() { 1.0 } else { 0.0 },
                        limit: 0.0,
                    });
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
                    bounds.push(Bound {
                        kind: BoundKind::ProtectDistance,
                        value: d,
                        limit: w.spec.bound_db,
                    });
                    bounds.push(Bound {
                        kind: BoundKind::ProtectLevel,
                        value: l,
                        limit: w.spec.level_bound_db,
                    });
                    if !ok {
                        flags.push(Flag::ProtectBroken);
                        guard += PROTECT_STEP;
                    }
                    protect_ok = Some(ok);
                    penalty += pen;
                }
            }
        }
        if let Some(p) = r.pitch {
            // Its own tuning sizes the move exactly: that decides (an octave is 1200 cents, in the cents bound).
            // Otherwise the estimate: its offset, and the octaves it gained or lost against the reference's.
            let (moved, octaves) = match &notes {
                Notes::Kept => (None, false),
                Notes::Exact { cents, .. } => (Some(cents.abs()), false),
                Notes::Estimate { .. } => {
                    let (ro, rs, ru) = rf.and_then(|x| x.pitch).map_or((0.0, false, false), |x| {
                        (x.offset_cents, x.sub_octave, x.octave_up)
                    });
                    (
                        Some((p.offset_cents - ro).abs()),
                        p.sub_octave != rs || p.octave_up != ru,
                    )
                }
            };
            if let Some(moved) = moved {
                bounds.push(Bound {
                    kind: BoundKind::NotesCents,
                    value: moved,
                    limit: NOTES_CENTS,
                });
                bounds.push(Bound {
                    kind: BoundKind::NotesOctave,
                    value: if octaves { 1.0 } else { 0.0 },
                    limit: 0.0,
                });
                if moved > NOTES_CENTS || octaves {
                    flags.push(Flag::NotesChanged);
                }
                guard += 0.5 * (moved - NOTES_CENTS).max(0.0) + if octaves { 10.0 } else { 0.0 };
            }
        }
        if r.pitch.is_some() {
            let drops = dropped
                .iter()
                .any(|(on, off)| *on < w.spec.end_s && *off > w.spec.start_s);
            bounds.push(Bound {
                kind: BoundKind::NotesDropped,
                value: if drops { 1.0 } else { 0.0 },
                limit: 0.0,
            });
            if drops {
                if !flags.contains(&Flag::NotesChanged) {
                    flags.push(Flag::NotesChanged);
                }
                guard += 10.0;
            }
        }
        // Relative to the reference too when there is one: a patch is not drowning the mix by doing what the
        // current patch already does. A protect window compares with the reference's own render already, against
        // its own bound (lane JDG).
        if let Some(dr) = r.drown_db {
            let over = match w.spec.role {
                Role::Reward => rf
                    .and_then(|x| x.drown_db)
                    .map_or(dr - DROWN_DB, |rd| (dr - DROWN_DB).min(dr - rd - DROWN_DB)),
                Role::Protect => dr - w.spec.drown_bound_db,
            };
            bounds.push(Bound {
                kind: BoundKind::Drowns,
                value: over,
                limit: BoundKind::Drowns.limit(w),
            });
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
            bounds,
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
        notes,
    }
}

#[cfg(test)]
mod tests;

/// A patch from its file's JSON for the unit tests, with an amp envelope `env1` added when it has no `voice`.
#[cfg(test)]
fn test_patch(json: &str) -> enth_patch::Patch {
    use serde_json::json;
    let mut v: serde_json::Value =
        serde_json::from_str(json).unwrap_or_else(|e| panic!("{e}: {json}"));
    if v.get("voice").is_none() {
        v["voice"] = json!({"amp_env": "env1"});
        if v.get("modulators").is_none() {
            v["modulators"] = json!([]);
        }
        if let Some(m) = v["modulators"].as_array_mut() {
            m.push(json!({"id": "env1", "kind": "adsr"}));
        }
    }
    enth_patch::file::load(&v.to_string())
        .unwrap_or_else(|e| panic!("{e:?}: {json}"))
        .patch
}
