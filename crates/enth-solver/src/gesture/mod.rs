//! **Lane MOM** (2026-12-15): gestures from a few moments. A target sound, a patch and a performance whose notes are
//! fixed; a few controls allowed to move (macros or parameters); a few marked moments. The fit finds where the
//! controls sit at each moment and along a dense grid between them, so the controls' curves can be simplified to a
//! handful of editable points ([`curve`]) and offered as performance moves or an MSEG ([`forms`]), with what the
//! simplification costs ([`loss`]). `enth gesture` is the command (`docs/agent-cli.md`).
//!
//! # The fit
//!
//! The steps below are the held fit ([`FitMode::Held`], lane MOM). The default since lane GFD (2026-12-15) is the
//! causal fit ([`FitMode::Causal`], lane GFT, [`causal`]): the same frames, fitted in time order, each candidate the
//! curve already fitted played up to its window.
//!
//! 1. **Frames.** The marked moments (or the automatic ones, [`auto`]) are the *anchors*; a grid at most
//!    [`GestureCfg::hop_s`] apart fills the span between and around them; pins add frames of their own
//!    ([`frames`]). Each frame judges one window of [`GestureCfg::window_s`] around its time with the window metric
//!    ([`window::WINDOW_METRIC`]), against the target's window there.
//! 2. **One static setting per frame.** A candidate is the patch with every control set to one position and the
//!    performance played up to the window's end with the controls held there: the moment's sound depends on where
//!    the controls are, and for most destinations not on how they got there. (A reverb's tail or a delay's echoes
//!    hear the held value too; a patch whose sound at a moment depends on the path is fitted less well.)
//! 3. **Anchors first**, in time order, each warm-started from the one before (the first from the patch's own
//!    positions): a coarse grid over the free controls plus the warm point, CMA-ES ([`crate::cmaes`]) from the best
//!    inside three quarters of [`GestureCfg::moment_budget`], then a compass search.
//! 4. **Then the grid frames**, each warm-started from its neighbour on the anchor's side (so the curves stay
//!    continuous), with the straight line between the two anchors around it and the nearer anchor's setting as more
//!    starts, then a compass search inside [`GestureCfg::frame_budget`]: each free control a step up and down in one
//!    batch, the step widened on a gain and halved on none, and a parabolic step per control at the end. A control
//!    the window hardly hears (a vowel's morph under a breath) is where a population method in a dozen renders goes
//!    astray; the compass follows it. Frames before the first anchor are fitted backwards from it.
//! 5. **Propagation**: each grid frame tries its neighbours' settings, forwards then backwards, until nothing changes
//!    (three rounds at most), so a frame that fell into another basin takes its neighbours' when theirs is closer.
//! 6. **Pins** fix a control's position at a time; the other controls are fitted around it.
//!
//! # Why not [`crate::search::Search`]
//!
//! The match search moves *parameters* ([`crate::search::FreeSet`] takes `ParamAddr`s); a macro is not one (it is a
//! knob that routes reach, `Op::SetMacro`), and every frame here judges another window. So this module drives the
//! same CMA-ES over the controls' 0–1 positions itself, and evaluates batches through [`window::FrameObjective`], the
//! per-frame form of the match objective's seam. The hook the search would need to take macros is a macro axis in
//! `FreeSet` (`search/free.rs`).
//!
//! # Determinism
//!
//! A fit is a pure function of its inputs and [`GestureCfg::seed`]: frames in a fixed order, CMA-ES streams from
//! `derive(seed, frame)`, batches evaluated by the caller's objective and returned by index, ties to the earlier
//! candidate. The caller's pool size changes the speed only.

pub mod auto;
pub mod causal;
pub mod curve;
pub mod forms;
pub mod loss;
pub mod window;

use core::fmt;

use enth_dsp::util::rng::derive;
use enth_params::Kind;
use enth_patch::{MacroIndex, Op, ParamAddr, Patch, apply_all};
use enth_render::{Performance, RenderSpec};

use crate::cmaes::{Cmaes, default_lambda};
use window::{FAILED, FrameObjective, FrameTarget, FrameWorker, Paused, Span};

/// A control a gesture moves: a macro knob or a parameter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Control {
    /// A macro knob (0–1): every route from it moves.
    Macro(MacroIndex),
    /// A parameter, moved on its normalised axis (an octave of cutoff is the same step everywhere).
    Param(ParamAddr),
}

impl fmt::Display for Control {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Control::Macro(i) => write!(f, "macro{}", i.one_based()),
            Control::Param(a) => write!(f, "{a}"),
        }
    }
}

impl Control {
    /// Its position in `patch`, 0–1 (a parameter's normalised value).
    #[must_use]
    pub fn position(&self, patch: &Patch) -> Option<f64> {
        match self {
            Control::Macro(i) => patch.macros.get(i.get()).map(|m| f64::from(m.value)),
            Control::Param(a) => {
                let spec = patch.spec(a)?;
                Some(f64::from(spec.to_norm(patch.value(a)?)))
            }
        }
    }

    /// A parameter's plain value at position `u`; `None` for a macro.
    #[must_use]
    pub fn plain(&self, patch: &Patch, u: f64) -> Option<f32> {
        match self {
            Control::Macro(_) => None,
            Control::Param(a) => patch
                .spec(a)
                .map(|s| s.clamp(s.from_norm(u.clamp(0.0, 1.0) as f32))),
        }
    }

    /// The op that puts it at position `u` (clamped to 0–1).
    #[must_use]
    pub fn op(&self, patch: &Patch, u: f64) -> Option<Op> {
        let u = u.clamp(0.0, 1.0);
        match self {
            Control::Macro(i) => Some(Op::SetMacro {
                index: *i,
                value: u as f32,
            }),
            Control::Param(a) => Some(Op::SetParam {
                addr: a.clone(),
                value: self.plain(patch, u)?,
            }),
        }
    }

    /// Whether `patch` has it and it can move smoothly: a macro always; a parameter when it is a `Float` of a module
    /// the patch has.
    ///
    /// # Errors
    /// [`GestureError::UnknownControl`] or [`GestureError::NotContinuous`].
    pub fn check(&self, patch: &Patch) -> Result<(), GestureError> {
        match self {
            Control::Macro(_) => Ok(()),
            Control::Param(a) => match patch.spec(a) {
                None => Err(GestureError::UnknownControl(a.to_string())),
                Some(s) if !matches!(s.kind, Kind::Float { .. }) => {
                    Err(GestureError::NotContinuous(a.to_string()))
                }
                Some(_) => Ok(()),
            },
        }
    }
}

/// A moment the musician marked (or the fit picked): a time and an optional label ("open vowel").
#[derive(Clone, Debug, PartialEq)]
pub struct Moment {
    /// Seconds from the start of the performance.
    pub time_s: f64,
    /// What it is.
    pub label: Option<String>,
}

/// A pinned point: control `control` (an index into the controls) is at `value` (0–1) at `time_s`, whatever the
/// target says; the fit moves the other controls around it and the simplified curve keeps the point.
#[derive(Clone, Debug, PartialEq)]
pub struct Pin {
    /// Index into the controls.
    pub control: usize,
    /// Seconds.
    pub time_s: f64,
    /// Position, 0–1.
    pub value: f64,
}

/// Settings of a fit. [`Default`] is what `enth gesture` uses.
#[derive(Clone, Debug, PartialEq)]
pub struct GestureCfg {
    /// The window each frame judges, seconds (at least 0.05: the metric's longest FFT is 2048 frames).
    pub window_s: f64,
    /// The most time between two frames of the dense grid, seconds; 0 fits the anchors and pins only.
    pub hop_s: f64,
    /// Renders per anchor (a coarse grid, then CMA-ES).
    pub moment_budget: usize,
    /// Renders per grid frame (the warm start, the line between the anchors, a short CMA-ES run).
    pub frame_budget: usize,
    /// The seed of every CMA-ES stream.
    pub seed: u64,
    /// How a candidate plays the time before its window ([`FitMode`]).
    pub fit: FitMode,
    /// The causal fit's passes over the phrase ([`causal`]): the first sees nothing after a frame (the candidate
    /// holds), each later one sees the pass before's settings there. Unused by the held fit.
    pub sweeps: usize,
}

impl Default for GestureCfg {
    fn default() -> Self {
        GestureCfg {
            window_s: 0.12,
            hop_s: 0.05,
            moment_budget: 48,
            frame_budget: 12,
            seed: 1,
            fit: FitMode::Causal,
            sweeps: 3,
        }
    }
}

/// How a fit's candidate plays the time before its window (lane GFT). [`FitMode::Causal`] is the default since lane
/// GFD (2026-12-15): it was closer on 12 of the 14 cases measured, far closer where the sound remembers the control,
/// and its renders grow with the phrase (`docs/agent-cli.md`, "Held or causal").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FitMode {
    /// Every candidate holds its setting from time 0 (lane MOM): each frame is fitted on its own, the anchors first,
    /// then the grid outwards from them, then propagation. Its renders grow with the square of the phrase. The default
    /// before lane GFD; its results are unchanged.
    Held,
    /// Frames in time order, each candidate the render of the curve already fitted up to the frame before, resumed
    /// with a ramp from there to the candidate's setting and held after it ([`causal`]): what the performance plays
    /// up to the window. Its renders grow with the phrase.
    #[default]
    Causal,
}

impl FitMode {
    /// Its name in the CLI and the output: `held` or `causal`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            FitMode::Held => "held",
            FitMode::Causal => "causal",
        }
    }
}

impl fmt::Display for FitMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The shortest window, seconds.
pub const MIN_WINDOW_S: f64 = 0.05;
/// The first step of an anchor's CMA-ES run, in 0–1 units.
const SIGMA_ANCHOR: f64 = 0.15;
/// The first step of an anchor's compass search (after CMA-ES), in 0–1 units.
const STEP_ANCHOR: f64 = 0.04;
/// The first step of a grid frame's compass search.
const STEP_FRAME: f64 = 0.05;
/// The compass search's widest step.
const MAX_STEP: f64 = 0.2;
/// The compass search stops below this step.
const MIN_STEP: f64 = 0.004;
/// Rounds of neighbour propagation after the sweeps.
const PROPAGATE: usize = 3;
/// Frames closer than this to an anchor or a pin merge into it, seconds.
const MERGE_S: f64 = 0.004;

/// Why a fit could not run.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum GestureError {
    /// No control to move.
    NoControls,
    /// A control the patch does not have.
    UnknownControl(String),
    /// A parameter that cannot move smoothly (an enum, a toggle, an integer).
    NotContinuous(String),
    /// A setting out of range.
    BadCfg(&'static str),
    /// The performance is too short for one window, or there is nothing to fit.
    NoFrames,
    /// The objective returned another number of distances than candidates.
    ObjectiveCount {
        /// Candidates asked.
        expected: usize,
        /// Distances returned.
        got: usize,
    },
    /// A candidate's ops did not apply (a bug: positions are clamped and controls checked).
    Patch(String),
    /// The causal fit's chosen curve did not render (the patch does not compile, or the renderer refused the
    /// performance).
    Render(String),
}

impl GestureError {
    /// A stable snake-case code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            GestureError::NoControls => "no_controls",
            GestureError::UnknownControl(_) => "unknown_control",
            GestureError::NotContinuous(_) => "not_continuous",
            GestureError::BadCfg(_) => "bad_gesture_cfg",
            GestureError::NoFrames => "no_frames",
            GestureError::ObjectiveCount { .. } => "objective_count",
            GestureError::Patch(_) => "patch_failed",
            GestureError::Render(_) => "render_failed",
        }
    }
}

impl fmt::Display for GestureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GestureError::NoControls => f.write_str("no control is free to move"),
            GestureError::UnknownControl(c) => write!(f, "'{c}' is not a control of this patch"),
            GestureError::NotContinuous(c) => write!(
                f,
                "'{c}' is not a continuous parameter, so it cannot follow a curve"
            ),
            GestureError::BadCfg(what) => write!(f, "bad gesture setting: {what}"),
            GestureError::NoFrames => f.write_str("the performance holds no window to fit"),
            GestureError::ObjectiveCount { expected, got } => write!(
                f,
                "the objective returned {got} distances for {expected} candidates"
            ),
            GestureError::Patch(m) => write!(f, "a candidate did not apply: {m}"),
            GestureError::Render(m) => write!(f, "the fitted curve did not render: {m}"),
        }
    }
}

impl std::error::Error for GestureError {}

/// What a fit needs.
#[derive(Clone, Copy, Debug)]
pub struct Job<'a> {
    /// The patch; the controls start where it leaves them.
    pub patch: &'a Patch,
    /// What every candidate plays: the notes, and any moves of other controls (never moves of a fitted control).
    pub perf: &'a Performance,
    /// How it is rendered.
    pub spec: RenderSpec,
    /// The target as the metric hears it (`(L + R) / 2`), at `spec.sample_rate`, sample 0 at the performance's time
    /// 0, at least as long as the performance (pad it with silence).
    pub target: &'a [f32],
    /// The controls that move.
    pub controls: &'a [Control],
    /// The anchors, in time order.
    pub moments: &'a [Moment],
    /// Pinned points.
    pub pins: &'a [Pin],
    /// The span the dense grid covers, seconds (the anchors and pins widen it).
    pub span: (f64, f64),
    /// The settings.
    pub cfg: &'a GestureCfg,
}

/// One frame of a fit: where it is and what it stands for.
#[derive(Clone, Debug)]
pub struct Frame {
    /// Seconds.
    pub time_s: f64,
    /// The anchor it is, if any (an index into [`Job::moments`]).
    pub moment: Option<usize>,
    /// The pins at it (indices into [`Job::pins`]).
    pub pins: Vec<usize>,
    /// The window and the target's side of the metric.
    pub target: FrameTarget,
}

/// A frame's fit.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameFit {
    /// Seconds.
    pub time_s: f64,
    /// The anchor it is, if any.
    pub moment: Option<usize>,
    /// The pins at it.
    pub pins: Vec<usize>,
    /// Each control's position, 0–1, in [`Job::controls`] order.
    pub values: Vec<f64>,
    /// The window metric of the best setting.
    pub distance: f64,
    /// The window metric of the frame's warm start.
    pub start_distance: f64,
    /// Renders used.
    pub renders: usize,
}

/// What a fit found.
#[derive(Clone, Debug)]
pub struct Fit {
    /// Every frame, in time order.
    pub frames: Vec<Frame>,
    /// Their fits, in the same order.
    pub fits: Vec<FrameFit>,
    /// Renders used in all (candidates judged).
    pub renders: usize,
    /// Frames the fit rendered itself, besides its candidates: the causal fit carries the chosen curve forward from
    /// frame to frame (one pass over the fitted span in all); 0 for the held fit.
    pub path_frames: u64,
}

impl Fit {
    /// The frames' times.
    #[must_use]
    pub fn times(&self) -> Vec<f64> {
        self.fits.iter().map(|f| f.time_s).collect()
    }

    /// Control `c`'s dense curve: its position at every frame.
    #[must_use]
    pub fn curve(&self, c: usize) -> Vec<f64> {
        self.fits.iter().map(|f| f.values[c]).collect()
    }
}

fn validate(job: &Job<'_>) -> Result<(), GestureError> {
    let cfg = job.cfg;
    if job.controls.is_empty() {
        return Err(GestureError::NoControls);
    }
    for c in job.controls {
        c.check(job.patch)?;
    }
    if !(cfg.window_s.is_finite() && cfg.window_s >= MIN_WINDOW_S) {
        return Err(GestureError::BadCfg("window_s must be at least 0.05 s"));
    }
    if !(cfg.hop_s.is_finite() && cfg.hop_s >= 0.0) {
        return Err(GestureError::BadCfg("hop_s must be 0 or more"));
    }
    if cfg.hop_s > 0.0 && cfg.hop_s < 0.005 {
        return Err(GestureError::BadCfg("hop_s must be 0 or at least 5 ms"));
    }
    if cfg.moment_budget == 0 || cfg.frame_budget == 0 {
        return Err(GestureError::BadCfg("budgets must be at least 1 render"));
    }
    for p in job.pins {
        if p.control >= job.controls.len() || !(0.0..=1.0).contains(&p.value) {
            return Err(GestureError::BadCfg(
                "a pin names a control index in range and a position 0-1",
            ));
        }
    }
    Ok(())
}

/// The frame times: the anchors, the pins, and a grid at most `hop_s` apart over the span widened to them; a grid
/// time within a few ms of an anchor or a pin merges into it. Each with its anchor and pins.
fn frame_times(job: &Job<'_>, dur_s: f64) -> Vec<(f64, Option<usize>, Vec<usize>)> {
    let clamp = |t: f64| t.clamp(0.0, dur_s);
    let mut keys: Vec<(f64, Option<usize>, Vec<usize>)> = Vec::new();
    let add = |t: f64,
               m: Option<usize>,
               p: Option<usize>,
               keys: &mut Vec<(f64, Option<usize>, Vec<usize>)>| {
        let t = clamp(t);
        if let Some(k) = keys.iter_mut().find(|k| (k.0 - t).abs() < MERGE_S) {
            if k.1.is_none() {
                k.1 = m;
            }
            k.2.extend(p);
        } else {
            keys.push((t, m, p.into_iter().collect()));
        }
    };
    for (i, m) in job.moments.iter().enumerate() {
        add(m.time_s, Some(i), None, &mut keys);
    }
    for (i, p) in job.pins.iter().enumerate() {
        add(p.time_s, None, Some(i), &mut keys);
    }
    keys.sort_by(|a, b| a.0.total_cmp(&b.0));
    if job.cfg.hop_s <= 0.0 {
        return keys;
    }
    let mut lo = clamp(job.span.0.min(job.span.1));
    let mut hi = clamp(job.span.1.max(job.span.0));
    if let (Some(first), Some(last)) = (keys.first(), keys.last()) {
        lo = lo.min(first.0);
        hi = hi.max(last.0);
    }
    // The knots: the span's ends and every key; the grid fills each gap evenly.
    let mut knots: Vec<f64> = keys.iter().map(|k| k.0).collect();
    knots.push(lo);
    knots.push(hi);
    knots.sort_by(f64::total_cmp);
    knots.dedup_by(|a, b| (*a - *b).abs() < MERGE_S);
    let mut grid: Vec<f64> = Vec::new();
    for w in knots.windows(2) {
        let (a, b) = (w[0], w[1]);
        let steps = ((b - a) / job.cfg.hop_s - 1e-9).ceil().max(1.0) as usize;
        for s in 1..steps {
            // Grid times sit on a 0.1 ms grid, so they print short; a key keeps its own time.
            grid.push(libm::round((a + (b - a) * s as f64 / steps as f64) * 1e4) / 1e4);
        }
    }
    grid.extend(knots);
    for t in grid {
        add(t, None, None, &mut keys);
    }
    keys.sort_by(|a, b| a.0.total_cmp(&b.0));
    keys
}

/// The frames of a fit: their times ([`Job`]'s anchors, pins and grid), windows and the target's spectra there.
///
/// # Errors
/// [`GestureError::NoFrames`] when the performance is shorter than a window or no frame results.
pub fn frames(job: &Job<'_>) -> Result<Vec<Frame>, GestureError> {
    let sr = job.spec.sample_rate;
    let total = (job.perf.duration_s * f64::from(sr)).round() as usize;
    let len = (job.cfg.window_s * f64::from(sr)).round() as usize;
    if total < len || job.target.len() < total {
        return Err(GestureError::NoFrames);
    }
    let times = frame_times(job, job.perf.duration_s);
    if times.is_empty() {
        return Err(GestureError::NoFrames);
    }
    let mut worker = FrameWorker::new(sr);
    Ok(times
        .into_iter()
        .map(|(t, moment, pins)| {
            let span = Span::around(t, len, total, sr);
            let mut perf = job.perf.clone();
            perf.duration_s = span.end as f64 / f64::from(sr);
            let features = worker.features(&job.target[span.start..span.end]);
            Frame {
                time_s: t,
                moment,
                pins,
                target: FrameTarget {
                    time_s: t,
                    span,
                    perf,
                    spec: job.spec,
                    features,
                },
            }
        })
        .collect())
}

/// The patch with every control at its position in `x`.
fn candidate(job: &Job<'_>, x: &[f64]) -> Result<Patch, GestureError> {
    with_positions(job.patch, job.controls, x)
}

/// The patch with the controls at positions `x` (0–1, one per control): what a fit renders for one candidate.
///
/// # Errors
/// [`GestureError::Patch`] if an op does not apply.
pub fn with_positions(
    patch: &Patch,
    controls: &[Control],
    x: &[f64],
) -> Result<Patch, GestureError> {
    let mut p = patch.clone();
    let ops: Vec<Op> = controls
        .iter()
        .zip(x)
        .filter_map(|(c, u)| c.op(patch, *u))
        .collect();
    apply_all(&mut p, &ops).map_err(|e| GestureError::Patch(e.to_string()))?;
    Ok(p)
}

/// How one frame is searched.
struct FrameSearch<'s> {
    /// Where it starts.
    warm: &'s [f64],
    /// Fixed positions (pins), per control.
    fixed: &'s [Option<f64>],
    /// More starting points to try in the first batch.
    extra: &'s [Vec<f64>],
    /// An anchor (a finer coarse grid, a wider first step).
    anchor: bool,
    budget: usize,
    /// The compass search's first step.
    step: f64,
    seed: u64,
}

/// The coarse grid a frame tries: for an anchor, 6, 4 or 3 levels per free control by how many there are; for a grid
/// frame, 3 levels for one or two free controls; one-control sweeps (3 levels each) beyond. Each point is `warm` with
/// the free controls moved.
fn coarse_grid(warm: &[f64], free: &[usize], anchor: bool) -> Vec<Vec<f64>> {
    let levels = match (free.len(), anchor) {
        (0, _) => return Vec::new(),
        (1, true) => 6,
        (2, true) => 4,
        (3, true) | (1 | 2, false) => 3,
        _ => 0,
    };
    let mut out = Vec::new();
    if levels == 0 {
        for &a in free {
            for v in [1.0 / 6.0, 0.5, 5.0 / 6.0] {
                let mut x = warm.to_vec();
                x[a] = v;
                out.push(x);
            }
        }
        return out;
    }
    let total = (0..free.len()).fold(1usize, |n, _| n * levels);
    for k in 0..total {
        let mut rest = k;
        let mut x = warm.to_vec();
        for &a in free {
            x[a] = ((rest % levels) as f64 + 0.5) / levels as f64;
            rest /= levels;
        }
        out.push(x);
    }
    out
}

/// Candidate renders kept for reuse (lane HOK): per setting (the bits of its positions), its render paused at the end
/// of the last window it was judged on, with the mid signal just before the pause ([`Paused`]). A candidate is the
/// same patch with the same performance at every frame, so judging it at a later window resumes its own render, and
/// at an earlier one inside the kept signal reads it, instead of rendering from frame 0; the distances are the same
/// bits either way ([`enth_render::resume`]), so what is kept changes the speed only. The least recently used goes
/// first beyond [`KEPT_RENDERS`].
struct Kept {
    entries: Vec<(Vec<u64>, Paused, u64)>,
    tick: u64,
    /// Frames of mid signal kept before each pause: a window and the widest gap between frames, three times.
    keep: usize,
}

/// The most candidate renders [`Kept`] holds.
const KEPT_RENDERS: usize = 96;

impl Kept {
    fn new(keep: usize) -> Kept {
        Kept {
            entries: Vec::new(),
            tick: 0,
            keep,
        }
    }

    fn key(x: &[f64]) -> Vec<u64> {
        x.iter().map(|v| v.to_bits()).collect()
    }

    /// The kept render of setting `x`, taken out.
    fn take(&mut self, x: &[f64]) -> Option<Paused> {
        let key = Kept::key(x);
        let i = self.entries.iter().position(|e| e.0 == key)?;
        Some(self.entries.swap_remove(i).1)
    }

    /// Keep `p` as setting `x`'s render.
    fn put(&mut self, x: &[f64], p: Paused) {
        self.tick += 1;
        let key = Kept::key(x);
        if let Some(e) = self.entries.iter_mut().find(|e| e.0 == key) {
            e.1 = p;
            e.2 = self.tick;
            return;
        }
        if self.entries.len() >= KEPT_RENDERS
            && let Some(old) = (0..self.entries.len()).min_by_key(|&i| self.entries[i].2)
        {
            self.entries.swap_remove(old);
        }
        self.entries.push((key, p, self.tick));
    }

    /// The distances of settings `xs` (whose patches are `patches`) at `frame`, through the objective's resumable
    /// form with what is kept; keeps what comes back.
    fn distances(
        &mut self,
        objective: &mut dyn FrameObjective,
        frame: &FrameTarget,
        xs: &[Vec<f64>],
        patches: &[Patch],
    ) -> Vec<f64> {
        let from: Vec<Option<Paused>> = xs.iter().map(|x| self.take(x)).collect();
        let out = objective.resumed(frame, patches, from, self.keep);
        let mut d = Vec::with_capacity(out.len());
        for (x, (v, p)) in xs.iter().zip(out) {
            if let Some(p) = p {
                self.put(x, p);
            }
            d.push(v);
        }
        d
    }
}

/// The distances of a batch of settings at one frame, in input order (the fit's way to its objective: the held fit
/// through [`Kept`], the causal fit through [`causal`]'s continued renders).
type Eval<'e> = dyn FnMut(&[Vec<f64>]) -> Result<Vec<f64>, GestureError> + 'e;

/// One frame's search (see the [module docs](self)): the warm start and the extra starts (and, for an anchor, a coarse
/// grid) in one batch, an anchor's CMA-ES, then the compass search and its parabolic finish. `n` controls; `eval`
/// scores a batch. Returns the best setting, its distance, the warm start's distance and the renders used.
fn search_frame(
    n: usize,
    s: &FrameSearch<'_>,
    eval_raw: &mut Eval<'_>,
) -> Result<(Vec<f64>, f64, f64, usize), GestureError> {
    let fix = |mut x: Vec<f64>| -> Vec<f64> {
        for (v, f) in x.iter_mut().zip(s.fixed) {
            *v = match f {
                Some(pinned) => *pinned,
                None => v.clamp(0.0, 1.0),
            };
        }
        x
    };
    let free: Vec<usize> = (0..n).filter(|&i| s.fixed[i].is_none()).collect();
    let warm = fix(s.warm.to_vec());
    let mut first: Vec<Vec<f64>> = vec![warm.clone()];
    for e in s.extra {
        let e = fix(e.clone());
        if !first.contains(&e) {
            first.push(e);
        }
    }
    if s.anchor {
        let room = (s.budget / 2).max(first.len());
        for g in coarse_grid(&warm, &free, s.anchor) {
            if first.len() >= room {
                break;
            }
            let g = fix(g);
            if !first.contains(&g) {
                first.push(g);
            }
        }
    }
    first.truncate(s.budget.max(1));
    let mut eval = |xs: &[Vec<f64>]| -> Result<Vec<f64>, GestureError> {
        let d = eval_raw(xs)?;
        if d.len() != xs.len() {
            return Err(GestureError::ObjectiveCount {
                expected: xs.len(),
                got: d.len(),
            });
        }
        Ok(d.into_iter()
            .map(|v| if v.is_finite() { v } else { FAILED })
            .collect())
    };
    let d0 = eval(&first)?;
    let mut renders = first.len();
    let start_distance = d0[0];
    let (mut best_x, mut best_d) = (first[0].clone(), d0[0]);
    for (x, d) in first.iter().zip(&d0) {
        if *d < best_d {
            best_d = *d;
            best_x.clone_from(x);
        }
    }
    // An anchor: CMA-ES from the best start, inside three quarters of the budget.
    if s.anchor && !free.is_empty() {
        let lambda = default_lambda(free.len()).max(4);
        let mean: Vec<f64> = free.iter().map(|&i| best_x[i]).collect();
        let mut es = Cmaes::new(
            mean,
            SIGMA_ANCHOR,
            lambda,
            vec![0.0; free.len()],
            vec![1.0; free.len()],
            s.seed,
        )
        .map_err(|_| GestureError::BadCfg("the optimiser refused its setup"))?;
        let cma_budget = s.budget * 3 / 4;
        while cma_budget.saturating_sub(renders) >= lambda {
            let asked = es.ask();
            let xs: Vec<Vec<f64>> = asked
                .iter()
                .map(|u| {
                    let mut x = best_x.clone();
                    for (k, &i) in free.iter().enumerate() {
                        x[i] = u[k];
                    }
                    fix(x)
                })
                .collect();
            let d = eval(&xs)?;
            renders += xs.len();
            for (x, v) in xs.iter().zip(&d) {
                if *v < best_d {
                    best_d = *v;
                    best_x.clone_from(x);
                }
            }
            if es.tell(&d).is_err() || es.stop_reason().is_some() {
                break;
            }
        }
    }
    // Then a compass search from the best: each free control a step up and down, all in one batch; move to the best
    // of them and widen the step by half when it improves, else halve it. It follows a weak control (one the window
    // hardly hears) that a population method in a few renders leaves where it was. Each round that fails leaves a
    // bracket around the best on every axis; the last brackets give one parabolic step per axis at the end, so the
    // values do not sit on the step's lattice.
    let mut step = s.step;
    let mut brackets: Vec<Option<(f64, f64, f64)>> = vec![None; n];
    while !free.is_empty() && step >= MIN_STEP && s.budget.saturating_sub(renders) > 2 {
        let mut xs: Vec<Vec<f64>> = Vec::new();
        let mut at: Vec<(usize, f64)> = Vec::new();
        for &a in &free {
            for dir in [1.0, -1.0] {
                let mut x = best_x.clone();
                x[a] = (x[a] + dir * step).clamp(0.0, 1.0);
                if x != best_x && !xs.contains(&x) {
                    xs.push(x);
                    at.push((a, dir));
                }
            }
        }
        xs.truncate(s.budget - renders - 1);
        at.truncate(xs.len());
        if xs.is_empty() {
            break;
        }
        let d = eval(&xs)?;
        renders += xs.len();
        let mut moved: Option<usize> = None;
        let mut best_round = best_d;
        for (k, v) in d.iter().enumerate() {
            if *v < best_round {
                best_round = *v;
                moved = Some(k);
            }
        }
        if let Some(k) = moved {
            best_d = best_round;
            best_x.clone_from(&xs[k]);
            brackets = vec![None; n];
            step = (step * 1.5).min(MAX_STEP);
        } else {
            for &a in &free {
                let up = at
                    .iter()
                    .position(|&(b, dir)| b == a && dir > 0.0)
                    .map(|k| d[k]);
                let down = at
                    .iter()
                    .position(|&(b, dir)| b == a && dir < 0.0)
                    .map(|k| d[k]);
                if let (Some(u), Some(dn)) = (up, down) {
                    brackets[a] = Some((dn, u, step));
                }
            }
            step *= 0.5;
        }
    }
    // The parabolic finish (one render).
    if s.budget > renders {
        let mut x = best_x.clone();
        for (a, b) in brackets.iter().enumerate() {
            if let Some((dn, up, h)) = *b {
                let curv = dn + up - 2.0 * best_d;
                if curv > 0.0 {
                    let off = (0.5 * h * (dn - up) / curv).clamp(-h, h);
                    x[a] = (x[a] + off).clamp(0.0, 1.0);
                }
            }
        }
        let x = fix(x);
        if x != best_x {
            let d = eval(std::slice::from_ref(&x))?;
            renders += 1;
            if d[0] < best_d {
                best_d = d[0];
                best_x = x;
            }
        }
    }
    Ok((best_x, best_d, start_distance, renders))
}

/// The mid signal [`Kept`] keeps before each pause: the longest window plus three times the widest gap between two
/// frames' window ends, so a neighbour's or the neighbour but one's render still holds a frame's window.
fn kept_frames(frames: &[Frame]) -> usize {
    let window = frames
        .iter()
        .map(|f| f.target.span.len())
        .max()
        .unwrap_or(0);
    let gap = frames
        .windows(2)
        .map(|w| w[1].target.span.end.abs_diff(w[0].target.span.end))
        .max()
        .unwrap_or(0);
    window + 3 * gap
}

/// Fit the controls at every frame (see the [module docs](self)), the way [`GestureCfg::fit`] says: held (anchors
/// first, then the grid outwards from them) or causal (in time order, [`causal`]).
///
/// # Errors
/// A bad setting or control ([`GestureError`]), no frame to fit, or an objective that breaks its contract.
pub fn fit(job: &Job<'_>, objective: &mut dyn FrameObjective) -> Result<Fit, GestureError> {
    validate(job)?;
    match job.cfg.fit {
        FitMode::Held => fit_held(job, objective),
        FitMode::Causal => causal::fit(job, objective),
    }
}

/// The held fit (lane MOM): anchors first, then the grid outwards from them, then propagation.
fn fit_held(job: &Job<'_>, objective: &mut dyn FrameObjective) -> Result<Fit, GestureError> {
    let frames = frames(job)?;
    let n = job.controls.len();
    let start: Vec<f64> = job
        .controls
        .iter()
        .map(|c| c.position(job.patch).unwrap_or(0.5))
        .collect();
    let fixed_at = |f: &Frame| -> Vec<Option<f64>> {
        let mut fx = vec![None; n];
        for &p in &f.pins {
            let pin = &job.pins[p];
            fx[pin.control] = Some(pin.value);
        }
        fx
    };
    let mut fits: Vec<Option<FrameFit>> = vec![None; frames.len()];
    let mut renders = 0usize;
    let mut kept = Kept::new(kept_frames(&frames));
    let mut anchors: Vec<usize> = (0..frames.len())
        .filter(|&i| frames[i].moment.is_some())
        .collect();
    if anchors.is_empty() {
        // No anchor: the frame nearest the middle of the span starts the chain.
        let mid = f64::midpoint(job.span.0, job.span.1);
        let i = (0..frames.len())
            .min_by(|&a, &b| {
                (frames[a].time_s - mid)
                    .abs()
                    .total_cmp(&(frames[b].time_s - mid).abs())
                    .then(a.cmp(&b))
            })
            .unwrap_or(0);
        anchors.push(i);
    }
    let mut run = |i: usize,
                   warm: &[f64],
                   extra: &[Vec<f64>],
                   anchor: bool,
                   fits: &mut Vec<Option<FrameFit>>,
                   objective: &mut dyn FrameObjective|
     -> Result<Vec<f64>, GestureError> {
        let f = &frames[i];
        let fixed = fixed_at(f);
        let s = FrameSearch {
            warm,
            fixed: &fixed,
            extra,
            anchor,
            budget: if anchor {
                job.cfg.moment_budget
            } else {
                job.cfg.frame_budget
            },
            step: if anchor { STEP_ANCHOR } else { STEP_FRAME },
            seed: derive(job.cfg.seed, i as u64 + 1),
        };
        let frame = &f.target;
        let mut eval = |xs: &[Vec<f64>]| -> Result<Vec<f64>, GestureError> {
            let patches = xs
                .iter()
                .map(|x| candidate(job, x))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(kept.distances(objective, frame, xs, &patches))
        };
        let (x, d, d0, r) = search_frame(n, &s, &mut eval)?;
        renders += r;
        fits[i] = Some(FrameFit {
            time_s: f.time_s,
            moment: f.moment,
            pins: f.pins.clone(),
            values: x.clone(),
            distance: d,
            start_distance: d0,
            renders: r,
        });
        Ok(x)
    };
    // The anchors, in time order, each from the one before.
    let mut warm = start;
    for &a in &anchors {
        warm = run(a, &warm, &[], true, &mut fits, objective)?;
    }
    let values_of = |fits: &[Option<FrameFit>], i: usize| -> Vec<f64> {
        fits[i]
            .as_ref()
            .map(|f| f.values.clone())
            .unwrap_or_default()
    };
    // Before the first anchor: backwards from it (the anchor's own setting as a second start).
    let first = anchors[0];
    let mut prev = values_of(&fits, first);
    let anchor_x = prev.clone();
    for i in (0..first).rev() {
        prev = run(
            i,
            &prev,
            core::slice::from_ref(&anchor_x),
            false,
            &mut fits,
            objective,
        )?;
    }
    // Between and after the anchors: forwards, with the line between the two anchors around a frame and the nearer
    // anchor's setting as more starts.
    for w in 0..anchors.len() {
        let a = anchors[w];
        let b = anchors.get(w + 1).copied();
        let xa = values_of(&fits, a);
        let mut prev = xa.clone();
        let end = b.unwrap_or(frames.len());
        for i in a + 1..end {
            let mut extra: Vec<Vec<f64>> = Vec::new();
            if let Some(b) = b {
                let (ta, tb) = (frames[a].time_s, frames[b].time_s);
                let xb = values_of(&fits, b);
                let r = if tb > ta {
                    (frames[i].time_s - ta) / (tb - ta)
                } else {
                    0.0
                };
                extra.push(xa.iter().zip(&xb).map(|(p, q)| p + (q - p) * r).collect());
                extra.push(if r > 0.5 { xb } else { xa.clone() });
            } else {
                extra.push(xa.clone());
            }
            prev = run(i, &prev, &extra, false, &mut fits, objective)?;
        }
    }
    // Propagation: each grid frame tries its neighbours' settings, forwards then backwards, until a round changes
    // nothing (at most PROPAGATE rounds). A frame whose own search fell into another basin than its neighbours'
    // takes theirs when theirs is closer to its target.
    for _ in 0..PROPAGATE {
        let mut changed = false;
        let order: Vec<usize> = (0..frames.len()).chain((0..frames.len()).rev()).collect();
        for i in order {
            if frames[i].moment.is_some() {
                continue;
            }
            let Some(own) = fits[i].clone() else { continue };
            let fixed = fixed_at(&frames[i]);
            let mut tries: Vec<Vec<f64>> = Vec::new();
            for j in [i.checked_sub(1), Some(i + 1)].into_iter().flatten() {
                if j >= frames.len() {
                    continue;
                }
                let mut x = values_of(&fits, j);
                for (k, f) in fixed.iter().enumerate() {
                    if let Some(v) = f {
                        x[k] = *v;
                    }
                }
                if x != own.values && !tries.contains(&x) {
                    tries.push(x);
                }
            }
            if tries.is_empty() {
                continue;
            }
            let patches = tries
                .iter()
                .map(|x| candidate(job, x))
                .collect::<Result<Vec<_>, _>>()?;
            let d = kept.distances(objective, &frames[i].target, &tries, &patches);
            if d.len() != patches.len() {
                return Err(GestureError::ObjectiveCount {
                    expected: patches.len(),
                    got: d.len(),
                });
            }
            renders += patches.len();
            let mut best = (own.distance, None);
            for (k, v) in d.iter().enumerate() {
                let v = if v.is_finite() { *v } else { FAILED };
                if v < best.0 {
                    best = (v, Some(k));
                }
            }
            if let Some(f) = fits[i].as_mut() {
                f.renders += patches.len();
                if let Some(k) = best.1 {
                    f.values.clone_from(&tries[k]);
                    f.distance = best.0;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    let fits: Vec<FrameFit> = fits.into_iter().flatten().collect();
    if fits.len() != frames.len() {
        return Err(GestureError::NoFrames);
    }
    Ok(Fit {
        frames,
        fits,
        renders,
        path_frames: 0,
    })
}

/// The pitch of the note that sounds at `t`, in Hz: the one note held there (bent by the performance's bend and its
/// own pitch moves), else the latest note started before `t` (a release); `None` before any note or while several
/// are held (a chord has no one set of harmonics).
#[must_use]
pub fn note_f0(perf: &Performance, t: f64) -> Option<f64> {
    let held: Vec<usize> = (0..perf.notes.len())
        .filter(|&i| perf.notes[i].on_s <= t && t < perf.notes[i].off_s)
        .collect();
    let i = match held.as_slice() {
        [one] => *one,
        [] => (0..perf.notes.len())
            .filter(|&i| perf.notes[i].on_s <= t)
            .max_by(|&a, &b| {
                perf.notes[a]
                    .on_s
                    .total_cmp(&perf.notes[b].on_s)
                    .then(a.cmp(&b))
            })?,
        _ => return None,
    };
    let note = perf.notes[i];
    let last = |moves: &mut dyn Iterator<Item = (f64, f32)>| -> f32 {
        let mut best: Option<(f64, f32)> = None;
        for (time, v) in moves {
            if time <= t && best.is_none_or(|(bt, _)| time >= bt) {
                best = Some((time, v));
            }
        }
        best.map_or(0.0, |b| b.1)
    };
    let bend = last(&mut perf.bends.iter().map(|b| (b.time_s, b.semitones)));
    let own = last(
        &mut perf
            .note_pitch
            .iter()
            .filter(|p| p.note == i)
            .map(|p| (p.time_s, p.semitones)),
    );
    let semis = f64::from(note.key) - 69.0 + f64::from(bend) + f64::from(own);
    Some(440.0 * libm::pow(2.0, semis / 12.0))
}

#[cfg(test)]
mod tests;
