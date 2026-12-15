//! **Owner: lane MOM** (2026-12-15). `enth gesture`: a few moments of a target sound turned into editable automation
//! (docs/agent-cli.md, "Gestures from moments (`enth gesture`)").
//!
//! ```text
//! enth gesture PATCH --target FILE[@START]|PATCH [--target-perf PERF] [--perf …] [--controls LIST]
//!              [--at T[=LABEL],… | --auto N] [--pin CONTROL@T=V,…] [--tolerance PCT] [--max-points N]
//!              [--max-loss D] [--window MS] [--hop MS] [--budget N] [--frame-budget N] [--seed N] [--replace]
//!              [--fit causal|held] [--sweeps N] [--out DIR] [--full] [--workers N]
//! ```
//!
//! The fit is [`enth_solver::gesture`]: every frame (the moments, the pins, a grid between them) gets the controls'
//! best setting for the target's window there, warm-started from its neighbour: by default (`--fit causal`, lane GFT;
//! the default since lane GFD) in time order, each candidate the fitted curve so far continued with a ramp to it, as
//! the performance plays it ([`enth_solver::gesture::causal`]), or held from time 0 (`--fit held`, the default before
//! lane GFD, its output unchanged). This file loads the target,
//! resolves the controls, evaluates the solver's batches on a rayon pool (results by index: the output is the same for
//! any `--workers`), plays the dense and the simplified curves as performance moves, measures what the simplification
//! lost, and builds the two forms. The performance's notes, timing and tuning are never changed; other controls' moves
//! are kept as they were; existing routes and macro assignments are never changed (a parameter reaches the performance
//! through a new route from a macro nothing used).
//!
//! **Output:** `enth.gesture/2` ([`GestureOut`]; `/2`, lane GFT: `settings.fit` and `rendered_s`). Errors: exit 2 `bad_tolerance`, `bad_max_points`, `bad_max_loss`,
//! `bad_window`, `bad_hop`, `bad_budget`, `bad_auto`, `bad_at`, `bad_pin`, `bad_start`, `perf_required`,
//! `target_perf_for_file`, `control_has_moves`, `bad_workers`, a performance's own codes; exit 3 `no_controls`,
//! `unknown_control`, `not_continuous`, `duplicate_control`, `past_the_end`, `unknown_format`, `bad_file`, a patch's own
//! codes; exit 4 `render_failed`, `write_failed`, `gesture_failed`; exit 5 `file_not_found`.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use enth_params::ParamSpec;
use enth_patch::{MacroIndex, ModSource, Op, ParamAddr, Patch, apply_all, canon, wire};
use enth_render::{Controller, DEFAULT_SAMPLE_RATE, Performance, RenderOutput, RenderSpec, render};
use enth_solver::gesture::window::{
    DescMeter, Descriptor, FrameObjective, FrameTarget, FrameWorker, Paused, WINDOW_METRIC,
    WindowDesc,
};
use enth_solver::gesture::{
    self as gest, Control, FitMode, GestureCfg, GestureError, Job, MIN_WINDOW_S, Moment, Pin, auto,
    curve, forms, loss,
};
use rayon::prelude::*;

use super::audition::{from_decode, split_source};
use super::common::{as_array, show};
use super::create::decode;
use super::{Reply, Res, game};
use crate::error::{self, CliError};
use crate::listen::resample::resample;
use crate::patchio;
use crate::perf::{ControlMove, Perf, PerfArgs, Source, parse_time};
use crate::schema::{
    GestureControlOut, GestureDescriptorLossOut, GestureDeviationOut, GestureDistancesOut,
    GestureFormsOut, GestureFrameOut, GestureKeptOut, GestureLanesOut, GestureLossOut,
    GestureMomentOut, GestureMsegFormOut, GestureMsegShapeOut, GestureOut, GesturePerfFormOut,
    GesturePointOut, GestureSettingsOut, GestureTargetOut, GestureWindowLossOut, WavMeta, ids,
};
use crate::wav::{self, Bits};

/// The most moments.
const MAX_MOMENTS: usize = 32;
/// The defaults of the settings `rerun` repeats when they differ (lane FIX).
const DEFAULT_TOLERANCE: f64 = 3.0;
const DEFAULT_WINDOW_MS: f64 = 120.0;
const DEFAULT_HOP_MS: f64 = 50.0;
const DEFAULT_BUDGET: usize = 48;
const DEFAULT_FRAME_BUDGET: usize = 12;
const DEFAULT_SEED: u64 = 1;
const DEFAULT_SWEEPS: usize = 3;
/// The default number of automatic moments.
const DEFAULT_AUTO: usize = 4;
/// The longest window, ms.
const MAX_WINDOW_MS: f64 = 1000.0;
/// The most rounds of `--max-loss` refinement.
const MAX_REFINE: usize = 32;
/// The name of the line simplification.
const SIMPLIFY: &str =
    "greedy Ramer-Douglas-Peucker (vertical error, farthest point first; pins kept)";
/// A loss-report growth below this (dB or octaves) is not named.
const NAMED_GROWTH: f64 = 0.05;

/// How the fit plays the time before a frame's window (`--fit`; `causal` by default since lane GFD).
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Fit {
    /// Every candidate holds its setting from time 0; frames fitted anchors first (lane MOM; the default before lane
    /// GFD).
    Held,
    /// Frames in time order, each candidate the curve fitted so far with a ramp to it (lane GFT; the default).
    Causal,
}

impl From<Fit> for FitMode {
    fn from(f: Fit) -> FitMode {
        match f {
            Fit::Held => FitMode::Held,
            Fit::Causal => FitMode::Causal,
        }
    }
}

/// `enth gesture`'s arguments.
#[derive(Clone, Debug, PartialEq, clap::Args)]
pub struct Args {
    /// The patch whose controls move. It is never written.
    #[arg(value_name = "PATCH")]
    pub patch: PathBuf,
    /// What to imitate: a sound file (WAV, AIFF, FLAC, Ogg Vorbis, MP3), `FILE@START` for its window from START
    /// (`@2:42`, `@12.5`, `@800ms`), or a patch played with `--target-perf`.
    #[arg(long, value_name = "FILE[@START]|PATCH")]
    pub target: String,
    /// The performance a target patch plays (a file, inline JSON or `note=…`); default: the performance itself,
    /// its moves included.
    #[arg(long, value_name = "PERF")]
    pub target_perf: Option<String>,
    /// The controls that move, comma-separated: macros (`macro1`, `1`, or the macro's name) and parameter addresses
    /// (`filter1.cutoff`). Default: every macro that has a route.
    #[arg(long, value_name = "LIST", value_delimiter = ',')]
    pub controls: Vec<String>,
    /// The moments, comma-separated, each with an optional label: `0.4,1.2s=closing,1800ms=air`.
    #[arg(long, value_name = "T[=LABEL],...", conflicts_with = "auto")]
    pub at: Option<String>,
    /// Without `--at`: pick this many moments where the target's descriptors turn most (default 4).
    #[arg(long, value_name = "N")]
    pub auto: Option<usize>,
    /// Pinned points, comma-separated: `macro1@1.2=0.3` (a macro's 0-1), `filter1.cutoff@0.8=900` (a parameter in
    /// its units). The point is kept and the other controls fit around it.
    #[arg(long, value_name = "CONTROL@T=V,...")]
    pub pin: Option<String>,
    /// The simplification's bound: no dense point further than this from the simplified curve, in % of the
    /// control's range.
    #[arg(long, value_name = "PCT", default_value_t = DEFAULT_TOLERANCE)]
    pub tolerance: f64,
    /// The most points per control.
    #[arg(long, value_name = "N")]
    pub max_points: Option<usize>,
    /// Add points back until no window's judged distance grows by more than this over the dense fit's.
    #[arg(long, value_name = "D")]
    pub max_loss: Option<f64>,
    /// The window each frame judges, ms (50 to 1000).
    #[arg(long, value_name = "MS", default_value_t = DEFAULT_WINDOW_MS)]
    pub window: f64,
    /// The most time between frames of the dense grid, ms (0: the moments and pins only; else 5 or more).
    #[arg(long, value_name = "MS", default_value_t = DEFAULT_HOP_MS)]
    pub hop: f64,
    /// Renders per moment.
    #[arg(long, value_name = "N", default_value_t = DEFAULT_BUDGET)]
    pub budget: usize,
    /// Renders per grid frame.
    #[arg(long, value_name = "N", default_value_t = DEFAULT_FRAME_BUDGET)]
    pub frame_budget: usize,
    /// The search seed: the same one repeats the fit exactly.
    #[arg(long, value_name = "SEED", default_value_t = DEFAULT_SEED)]
    pub seed: u64,
    /// Replace the performance's own moves of a fitted macro (refused without it).
    #[arg(long)]
    pub replace: bool,
    /// How a candidate plays the time before its window: `causal` (the default: the frames in time order, each
    /// candidate the curve fitted so far with a ramp to it, as the performance plays it; its renders grow with the
    /// phrase, not its square) or `held` (its setting from time 0, the frames fitted anchors first: the default before
    /// 2026-12-15, to repeat an earlier fit exactly).
    #[arg(long, value_enum, default_value = "causal")]
    pub fit: Fit,
    /// The causal fit's passes over the phrase, 1 to 8: the first sees nothing after a frame (its candidates hold),
    /// each later one sees the pass before's settings there (a fast move is met, not chased). Each pass costs about
    /// one more pass of renders. Unused by `held`.
    #[arg(long, value_name = "N", default_value_t = DEFAULT_SWEEPS)]
    pub sweeps: usize,
    /// Write the merged performance, the renders (dense, simplified, a patch target's), the ops, and the audition
    /// command's clips' sources here.
    #[arg(long, value_name = "DIR")]
    pub out: Option<PathBuf>,
    /// Every frame, every window and every descriptor.
    #[arg(long)]
    pub full: bool,
    /// Worker threads (default: every core). The output is the same for any number.
    #[arg(long, value_name = "N")]
    pub workers: Option<usize>,
    #[command(flatten)]
    pub perf: PerfArgs,
}

// ---------------------------------------------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------------------------------------------

/// A word of a printed command, quoted for `sh` when it needs it.
fn quote(s: &str) -> String {
    if !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-@:,=+".contains(c))
    {
        s.to_owned()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

/// The flags that repeat this run after the same inputs (`PATCH`, `--target`, `--target-perf` and the performance:
/// `--perf`, `--note`, `--vel`, `--hold`, `--dur`): the moments as `--at` (picked ones too) and every setting given
/// other than its default, quoted for `sh` (lane FIX, 2026-12-15: it held only `--at` and `--pin`, so a held fit's
/// rerun ran the causal fit). Not repeated: `--out`, `--full` and `--workers`, which change no fitted value.
fn rerun_flags(args: &Args, at: &str) -> String {
    let mut flags: Vec<String> = Vec::new();
    let mut flag = |name: &str, value: String| flags.push(format!("--{name} {}", quote(&value)));
    if !args.controls.is_empty() {
        flag("controls", args.controls.join(","));
    }
    flag("at", at.to_owned());
    if let Some(p) = &args.pin {
        flag("pin", p.clone());
    }
    // A flag's value against its default, both parsed the same way: the same bits or not.
    let differs = |v: f64, d: f64| v.to_bits() != d.to_bits();
    if differs(args.tolerance, DEFAULT_TOLERANCE) {
        flag("tolerance", args.tolerance.to_string());
    }
    if let Some(n) = args.max_points {
        flag("max-points", n.to_string());
    }
    if let Some(d) = args.max_loss {
        flag("max-loss", d.to_string());
    }
    if differs(args.window, DEFAULT_WINDOW_MS) {
        flag("window", args.window.to_string());
    }
    if differs(args.hop, DEFAULT_HOP_MS) {
        flag("hop", args.hop.to_string());
    }
    if args.budget != DEFAULT_BUDGET {
        flag("budget", args.budget.to_string());
    }
    if args.frame_budget != DEFAULT_FRAME_BUDGET {
        flag("frame-budget", args.frame_budget.to_string());
    }
    if args.seed != DEFAULT_SEED {
        flag("seed", args.seed.to_string());
    }
    if args.fit == Fit::Held {
        flag("fit", "held".to_owned());
    } else if args.sweeps != DEFAULT_SWEEPS {
        flag("sweeps", args.sweeps.to_string());
    }
    if args.replace {
        flags.push("--replace".to_owned());
    }
    flags.join(" ")
}

fn check_settings(args: &Args) -> Result<(), CliError> {
    game::check_workers(args.workers)?;
    if !(args.tolerance.is_finite() && args.tolerance > 0.0 && args.tolerance <= 50.0) {
        return Err(error::usage(
            "bad_tolerance",
            format!(
                "--tolerance {}: the bound is a percentage above 0, at most 50",
                args.tolerance
            ),
            "the default 3 keeps every dense point within 3 % of the control's range",
        ));
    }
    if !(1..=8).contains(&args.sweeps) {
        return Err(error::usage(
            "bad_sweeps",
            format!(
                "--sweeps {}: the causal fit makes 1 to 8 passes",
                args.sweeps
            ),
            "the default 3: each pass after the first lets every frame see the pass before's settings after it",
        ));
    }
    if let Some(n) = args.max_points
        && n < 2
    {
        return Err(error::usage(
            "bad_max_points",
            format!("--max-points {n}: a curve keeps at least its two ends"),
            "give 2 or more, or leave it out",
        ));
    }
    if let Some(d) = args.max_loss
        && !(d.is_finite() && d >= 0.0)
    {
        return Err(error::usage(
            "bad_max_loss",
            format!("--max-loss {d}: a distance is zero or more"),
            "window-logmel-l1/1 is in natural-log units: 0.05 is about 0.4 dB on average over the mel bands",
        ));
    }
    if !(args.window.is_finite() && (MIN_WINDOW_S * 1000.0..=MAX_WINDOW_MS).contains(&args.window))
    {
        return Err(error::usage(
            "bad_window",
            format!("--window {}: the window is 50 to 1000 ms", args.window),
            "the default 120 ms holds a few periods of a low note and still follows a vowel",
        ));
    }
    if !(args.hop.is_finite() && (args.hop == 0.0 || args.hop >= 5.0)) {
        return Err(error::usage(
            "bad_hop",
            format!(
                "--hop {}: the grid step is 0 (moments only) or at least 5 ms",
                args.hop
            ),
            "the default 50 ms follows a gesture closely",
        ));
    }
    if args.budget == 0 || args.frame_budget == 0 {
        return Err(error::usage(
            "bad_budget",
            "--budget and --frame-budget are at least 1 render",
            "the defaults are 48 per moment and 12 per grid frame",
        ));
    }
    if let Some(n) = args.auto
        && !(1..=MAX_MOMENTS).contains(&n)
    {
        return Err(error::usage(
            "bad_auto",
            format!("--auto {n}: pick 1 to {MAX_MOMENTS} moments"),
            "or mark them yourself: --at 0.4,1.2s=closing",
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// The target and the performance
// ---------------------------------------------------------------------------------------------------------------

/// The target, loaded.
struct Target {
    kind: &'static str,
    source: String,
    start_s: f64,
    perf_from: String,
    /// The mid signal at 48 kHz, exactly as long as the performance.
    mono: Vec<f32>,
    /// A patch target's stereo render (for `--out`), its patch and performance.
    render: Option<(RenderOutput, Patch, Perf)>,
}

/// The performance and the target. The performance is `--perf`, else the file's own (`enth render`'s chunk), else
/// the default for a patch target.
fn load(args: &Args, stdin: &str) -> Result<(Perf, Target, Vec<String>), CliError> {
    let mut notes = Vec::new();
    let (path, start_s) = split_source(args.target.trim())?;
    let bytes = patchio::read_bytes(&path)?;
    let shown = patchio::show(&path);
    let is_patch = bytes
        .iter()
        .find(|b| !b.is_ascii_whitespace())
        .is_some_and(|b| *b == b'{');
    let flag = Perf::from_args(&args.perf, stdin)?;
    if is_patch {
        if start_s > 0.0 {
            return Err(error::usage(
                "bad_start",
                format!(
                    "{}: a patch target has no start; it plays from the performance's start",
                    args.target
                ),
                "give the patch without @START",
            ));
        }
        let (tpatch, tnotes) = patchio::parse(&bytes, &shown)?;
        notes.extend(tnotes);
        let (perf, from) = match flag {
            Some(p) => (p, "--perf"),
            None => (Perf::default_perf(), "default"),
        };
        let (tperf, tfrom) = match &args.target_perf {
            Some(text) => {
                let a = PerfArgs {
                    perf: Some(text.clone()),
                    ..PerfArgs::default()
                };
                (
                    Perf::from_args(&a, stdin)?.unwrap_or_else(|| perf.clone()),
                    "--target-perf",
                )
            }
            None => (perf.clone(), from),
        };
        let bpm = tperf.tempo(None)?;
        let seed = tperf.render_seed(None);
        let mut rp = tperf.to_render();
        rp.tempo_bpm = bpm;
        let r = render(&tpatch, &rp, &RenderSpec::new(DEFAULT_SAMPLE_RATE, seed))
            .map_err(|e| error::from_render(&e))?;
        let mut mono = r.mid();
        mono.resize(frames_of(perf.dur_s), 0.0);
        let played = tperf.played(bpm, seed);
        return Ok((
            perf,
            Target {
                kind: "patch",
                source: shown,
                start_s: 0.0,
                perf_from: tfrom.to_owned(),
                mono,
                render: Some((r, tpatch, played)),
            },
            notes,
        ));
    }
    if args.target_perf.is_some() {
        return Err(error::usage(
            "target_perf_for_file",
            "--target-perf is how a target patch plays; a sound file is already played",
            "give the notes the file plays with --perf, or drop --target-perf",
        ));
    }
    // The performance: the flag, else the WAV's own chunk.
    let (perf, from) = if let Some(p) = flag {
        (p, "--perf")
    } else {
        let meta = patchio::is_wav(&bytes)
            .then(|| wav::decode(&bytes).ok().and_then(|d| d.meta))
            .flatten();
        match meta {
            Some(m) if start_s == 0.0 => (Perf::from_file(&m.perf, Source::Wav)?, "the file's own"),
            _ => {
                return Err(error::usage(
                    "perf_required",
                    format!(
                        "{shown}: the notes it plays are unknown, and every candidate plays them"
                    ),
                    "pass the performance the window plays: --perf note=A3,vel=100,hold=1.5s,dur=3s (or a perf \
                     file); WAVs written by `enth render` carry theirs (from their start)",
                ));
            }
        }
    };
    let up_to = start_s + perf.dur_s + 0.05;
    let d =
        decode::decode_path_up_to(&path, &|| false, up_to).map_err(|e| from_decode(&path, &e))?;
    let ch = usize::from(d.channels.max(1));
    let mono64: Vec<f64> = d
        .interleaved
        .chunks(ch)
        .map(|f| f.iter().map(|v| f64::from(*v)).sum::<f64>() / ch as f64)
        .collect();
    let len_s = mono64.len() as f64 / f64::from(d.sample_rate);
    if start_s >= len_s {
        return Err(error::invalid(
            "past_the_end",
            format!("{shown} is {len_s:.2} s long; the window would start at {start_s} s"),
            "give a start inside the file: FILE@SECONDS or FILE@m:ss",
        )
        .in_file(&shown));
    }
    let first = (start_s * f64::from(d.sample_rate)).round() as usize;
    let rest = &mono64[first.min(mono64.len())..];
    if len_s - start_s < perf.dur_s {
        notes.push(format!(
            "{shown} has {:.2} s from {start_s} s; the performance is {} s long, so the rest is silence",
            len_s - start_s,
            perf.dur_s
        ));
    }
    let frames = frames_of(perf.dur_s);
    let in_frames = ((perf.dur_s * f64::from(d.sample_rate)).round() as usize).min(rest.len());
    let at48 = resample(
        &rest[..in_frames],
        d.sample_rate,
        DEFAULT_SAMPLE_RATE,
        frames,
    );
    let mono: Vec<f32> = at48.iter().map(|v| *v as f32).collect();
    Ok((
        perf,
        Target {
            kind: "file",
            source: shown,
            start_s,
            perf_from: from.to_owned(),
            mono,
            render: None,
        },
        notes,
    ))
}

fn frames_of(dur_s: f64) -> usize {
    (dur_s * f64::from(DEFAULT_SAMPLE_RATE)).round() as usize
}

// ---------------------------------------------------------------------------------------------------------------
// Controls, moments, pins
// ---------------------------------------------------------------------------------------------------------------

fn macro_names(patch: &Patch) -> Vec<String> {
    let mut out: Vec<String> = (1..=enth_patch::model::MACROS)
        .map(|i| format!("macro{i}"))
        .collect();
    out.extend(patch.macros.iter().filter_map(|m| m.name.clone()));
    out
}

fn parse_control(patch: &Patch, text: &str) -> Result<Control, CliError> {
    let t = text.trim();
    let lower = t.to_ascii_lowercase();
    let number = lower.strip_prefix("macro").unwrap_or(&lower);
    if let Ok(n) = number.parse::<usize>() {
        return MacroIndex::from_one_based(n)
            .map(Control::Macro)
            .ok_or_else(|| {
                error::invalid(
                    "unknown_control",
                    format!("'{t}': the macros are 1 to {}", enth_patch::model::MACROS),
                    "name a macro (macro1 to macro8, or its name) or a parameter (filter1.cutoff)",
                )
            });
    }
    if let Some(i) = patch
        .macros
        .iter()
        .position(|m| m.name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(t)))
        && let Some(index) = MacroIndex::new(i)
    {
        return Ok(Control::Macro(index));
    }
    if t.contains('.')
        && let Ok(addr) = t.parse::<ParamAddr>()
    {
        let c = Control::Param(addr);
        c.check(patch).map_err(|e| from_gesture(&e))?;
        return Ok(c);
    }
    Err(error::invalid(
        "unknown_control",
        format!("'{t}' is neither a macro nor a parameter of this patch"),
        "name a macro (macro1 to macro8, or its name) or a parameter (filter1.cutoff)",
    )
    .suggest(error::nearest(
        t,
        macro_names(patch).iter().map(String::as_str),
    )))
}

/// The controls: `--controls`, or every macro with a route (less those the performance moves, unless `--replace`).
fn controls(
    args: &Args,
    patch: &Patch,
    perf: &Perf,
    from_file: bool,
    notes: &mut Vec<String>,
) -> Result<Vec<Control>, CliError> {
    let mut out: Vec<Control> = Vec::new();
    if args.controls.is_empty() {
        for i in (0..enth_patch::model::MACROS).filter_map(MacroIndex::new) {
            if !patch.routes.iter().any(|r| r.src == ModSource::Macro(i)) {
                continue;
            }
            let moved = perf
                .controls
                .iter()
                .any(|m| m.control == Controller::Macro(i));
            if moved && !args.replace && !from_file {
                notes.push(format!(
                    "macro{} has moves in the performance, so it is not fitted; --replace fits it anyway",
                    i.one_based()
                ));
                continue;
            }
            out.push(Control::Macro(i));
        }
        if out.is_empty() {
            return Err(error::invalid(
                "no_controls",
                "no macro of this patch has a route, so nothing can move by default",
                "name the controls: --controls macro1,filter1.cutoff (a parameter needs no route)",
            ));
        }
        return Ok(out);
    }
    for text in &args.controls {
        let c = parse_control(patch, text)?;
        if out.contains(&c) {
            return Err(error::invalid(
                "duplicate_control",
                format!("{c} is named twice in --controls"),
                "name each control once",
            ));
        }
        out.push(c);
    }
    Ok(out)
}

/// `--at`: times and labels, in time order.
fn parse_at(text: &str, dur_s: f64) -> Result<Vec<Moment>, CliError> {
    let mut out: Vec<Moment> = Vec::new();
    for item in text.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let (t, label) = match item.split_once('=') {
            Some((t, l)) => (
                t.trim(),
                Some(l.trim().to_owned()).filter(|l| !l.is_empty()),
            ),
            None => (item, None),
        };
        let time_s = parse_time(t).map_err(|_| {
            error::usage(
                "bad_at",
                format!("--at: `{t}` is not a time"),
                "write T or T=LABEL, comma-separated: --at 0.4,1.2s=closing,1800ms=air",
            )
        })?;
        if !(0.0..=dur_s).contains(&time_s) {
            return Err(error::usage(
                "bad_at",
                format!("--at: {time_s} s is outside the performance (0 to {dur_s} s)"),
                "mark moments inside the performance",
            ));
        }
        out.push(Moment { time_s, label });
    }
    if out.is_empty() || out.len() > MAX_MOMENTS {
        return Err(error::usage(
            "bad_at",
            format!("--at names {} moments; give 1 to {MAX_MOMENTS}", out.len()),
            "--at 0.4,1.2s=closing",
        ));
    }
    out.sort_by(|a, b| a.time_s.total_cmp(&b.time_s));
    if out.windows(2).any(|w| w[1].time_s - w[0].time_s < 0.01) {
        return Err(error::usage(
            "bad_at",
            "--at: two moments are less than 10 ms apart",
            "mark each moment once",
        ));
    }
    Ok(out)
}

/// `--pin`: `CONTROL@T=V`, comma-separated.
fn parse_pins(
    text: &str,
    patch: &Patch,
    controls: &[Control],
    dur_s: f64,
) -> Result<Vec<Pin>, CliError> {
    let bad = |item: &str, why: String| {
        error::usage(
            "bad_pin",
            format!("--pin {item}: {why}"),
            "write CONTROL@T=V, comma-separated: --pin macro1@1.2=0.3,filter1.cutoff@0.8=900",
        )
    };
    let mut out = Vec::new();
    for item in text.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let Some((c, rest)) = item.split_once('@') else {
            return Err(bad(item, "no @".to_owned()));
        };
        let Some((t, v)) = rest.split_once('=') else {
            return Err(bad(item, "no =".to_owned()));
        };
        let control = parse_control(patch, c)?;
        let Some(index) = controls.iter().position(|x| *x == control) else {
            return Err(bad(item, format!("{control} is not one of the controls")));
        };
        let time_s = parse_time(t.trim()).map_err(|_| bad(item, format!("`{t}` is not a time")))?;
        if !(0.0..=dur_s).contains(&time_s) {
            return Err(bad(item, format!("{time_s} s is outside the performance")));
        }
        let value = match &control {
            Control::Macro(_) => v
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|x| (0.0..=1.0).contains(x))
                .ok_or_else(|| bad(item, "a macro's position is 0 to 1".to_owned()))?,
            Control::Param(a) => {
                let spec: &ParamSpec = patch
                    .spec(a)
                    .ok_or_else(|| bad(item, "unknown parameter".to_owned()))?;
                let plain = spec.parse(v).map_err(|e| bad(item, e.to_string()))?;
                f64::from(spec.to_norm(spec.clamp(plain)))
            }
        };
        out.push(Pin {
            control: index,
            time_s,
            value,
        });
    }
    Ok(out)
}

fn from_gesture(e: &GestureError) -> CliError {
    match e {
        GestureError::NoControls
        | GestureError::UnknownControl(_)
        | GestureError::NotContinuous(_) => error::invalid(
            e.code(),
            e.to_string(),
            "name macros (macro1, or a name) or continuous parameters (filter1.cutoff, spectrum1.morph)",
        ),
        GestureError::BadCfg(_) | GestureError::NoFrames => error::usage(
            e.code(),
            e.to_string(),
            "check --window, --hop, --at and the performance's length",
        ),
        _ => error::failed(
            "gesture_failed",
            e.to_string(),
            "please report the patch and the command",
        ),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The pool
// ---------------------------------------------------------------------------------------------------------------

/// The window metric of every candidate, on rayon: one [`FrameWorker`] per pool thread, results by index.
struct Pool {
    workers: Vec<Mutex<FrameWorker>>,
}

impl Pool {
    fn new() -> Self {
        Pool {
            workers: (0..rayon::current_num_threads().max(1))
                .map(|_| Mutex::new(FrameWorker::new(DEFAULT_SAMPLE_RATE)))
                .collect(),
        }
    }
}

impl FrameObjective for Pool {
    fn distances(&mut self, frame: &FrameTarget, candidates: &[Patch]) -> Vec<f64> {
        let workers = &self.workers;
        candidates
            .par_iter()
            .map(|patch| {
                let i = rayon::current_thread_index().unwrap_or(0) % workers.len();
                workers[i]
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .distance(frame, patch)
            })
            .collect()
    }

    /// Each candidate resumes its own earlier render when the fit kept one (lane HOK); the distances are the bits
    /// `distances` gives, in input order, whatever thread ran each.
    fn resumed(
        &mut self,
        frame: &FrameTarget,
        candidates: &[Patch],
        from: Vec<Option<Paused>>,
        keep: usize,
    ) -> Vec<(f64, Option<Paused>)> {
        let workers = &self.workers;
        candidates
            .par_iter()
            .zip(from)
            .map(|(patch, from)| {
                let i = rayon::current_thread_index().unwrap_or(0) % workers.len();
                workers[i]
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .distance_resumed(frame, patch, from, keep)
            })
            .collect()
    }

    /// Each candidate continues a copy of the fitted curve's paused render (lane GFT); the distances are what
    /// rendering each from frame 0 gives, in input order, whatever thread ran each.
    fn continued(
        &mut self,
        frame: &FrameTarget,
        patch: &Patch,
        from: &Paused,
        perfs: &[Performance],
    ) -> Vec<f64> {
        let workers = &self.workers;
        // A paused render is not `Sync`: one copy per candidate, made here, each rendered on by a worker.
        let copies: Vec<_> = perfs.iter().map(|_| from.renderer.clone()).collect();
        let tail = from.tail.as_slice();
        copies
            .into_par_iter()
            .zip(perfs.par_iter())
            .map(|(copy, perf)| {
                let i = rayon::current_thread_index().unwrap_or(0) % workers.len();
                workers[i]
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .distance_continued(frame, patch, copy, tail, perf)
            })
            .collect()
    }
}

impl Pool {
    /// Frames the pool's workers rendered.
    fn rendered_frames(&self) -> u64 {
        self.workers
            .iter()
            .map(|w| {
                w.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .rendered_frames()
            })
            .sum()
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Curves as moves
// ---------------------------------------------------------------------------------------------------------------

/// How a control plays in the performance: the macro whose moves carry it and the map from the control's position to
/// that macro's knob.
#[derive(Clone, Debug)]
enum Plays {
    /// A macro: its own knob.
    Macro(MacroIndex),
    /// A parameter through a carrier macro.
    Carrier(MacroIndex, f64, f64),
    /// Not at all: a flat parameter curve (set once in the patch) or no free macro.
    Not,
}

impl Plays {
    fn knob(&self, u: f64) -> Option<(MacroIndex, f64)> {
        match self {
            Plays::Macro(i) => Some((*i, u.clamp(0.0, 1.0))),
            Plays::Carrier(i, lo, hi) => Some((*i, ((u - lo) / (hi - lo)).clamp(0.0, 1.0))),
            Plays::Not => None,
        }
    }
}

/// The moves that play one control's points: a jump at 0 to the first point, then a ramp to each point.
fn moves(plays: &Plays, times: &[f64], values: &[f64], kept: &[usize]) -> Vec<ControlMove> {
    let mut out = Vec::new();
    for (n, &k) in kept.iter().enumerate() {
        let Some((i, v)) = plays.knob(values[k]) else {
            return Vec::new();
        };
        let control = Controller::Macro(i);
        if n == 0 {
            out.push(ControlMove {
                control,
                time_s: 0.0,
                value: v,
                ramp: false,
            });
            if times[k] <= 0.0 {
                continue;
            }
        }
        out.push(ControlMove {
            control,
            time_s: times[k],
            value: v,
            ramp: true,
        });
    }
    out
}

/// The performance with the curves' moves appended (each control's after the base's, in time order).
fn with_moves(
    base: &Perf,
    plays: &[Plays],
    times: &[f64],
    curves: &[Vec<f64>],
    kept: &[Vec<usize>],
) -> Perf {
    let mut p = base.clone();
    for (c, pl) in plays.iter().enumerate() {
        p.controls.extend(moves(pl, times, &curves[c], &kept[c]));
    }
    p
}

fn play(patch: &Patch, perf: &Perf, bpm: f64, seed: u64) -> Result<RenderOutput, CliError> {
    let mut rp = perf.to_render();
    rp.tempo_bpm = bpm;
    render(patch, &rp, &RenderSpec::new(DEFAULT_SAMPLE_RATE, seed))
        .map_err(|e| error::from_render(&e))
}

// ---------------------------------------------------------------------------------------------------------------
// Real units
// ---------------------------------------------------------------------------------------------------------------

/// What a control's position means at its destinations: a macro's routes (each destination from this macro alone,
/// on top of its base), or the parameter itself.
fn real(patch: &Patch, control: &Control, u: f64) -> Vec<String> {
    match control {
        Control::Param(a) => vec![format!(
            "{a} {}",
            show(patch.spec(a), control.plain(patch, u).unwrap_or(0.0))
        )],
        Control::Macro(i) => {
            let mut dsts: Vec<(ParamAddr, f64)> = Vec::new();
            for r in patch
                .routes
                .iter()
                .filter(|r| r.src == ModSource::Macro(*i))
            {
                match dsts.iter_mut().find(|d| d.0 == r.dst) {
                    Some(d) => d.1 += f64::from(r.depth),
                    None => dsts.push((r.dst.clone(), f64::from(r.depth))),
                }
            }
            dsts.iter()
                .filter_map(|(dst, depth)| {
                    let spec = patch.spec(dst)?;
                    let base = f64::from(spec.to_norm(patch.value(dst)?));
                    let n = (base + depth / 100.0 * u).clamp(0.0, 1.0);
                    Some(format!(
                        "{dst} {}",
                        show(Some(spec), spec.from_norm(n as f32))
                    ))
                })
                .collect()
        }
    }
}

fn drives(patch: &Patch, control: &Control) -> Vec<String> {
    match control {
        Control::Param(a) => vec![a.to_string()],
        Control::Macro(i) => {
            let mut out: Vec<String> = Vec::new();
            for r in patch
                .routes
                .iter()
                .filter(|r| r.src == ModSource::Macro(*i))
            {
                let s = r.dst.to_string();
                if !out.contains(&s) {
                    out.push(s);
                }
            }
            out
        }
    }
}

fn growth_text(g: &loss::Growth) -> String {
    let unit = g.descriptor.unit();
    let digits = if unit == "oct" { 2 } else { 1 };
    format!("{} {:+.*} {unit}", g.descriptor.name(), digits, g.growth())
}

fn why_text(why: &[(Descriptor, f64)]) -> String {
    why.iter()
        .take(2)
        .map(|(d, v)| {
            let digits = if d.unit() == "oct" { 2 } else { 1 };
            format!("{} {:+.*} {}", d.name(), digits, v, d.unit())
        })
        .collect::<Vec<_>>()
        .join(", ")
        + " off the line between its neighbours"
}

fn mean(xs: &[f64]) -> f64 {
    if xs.is_empty() {
        0.0
    } else {
        xs.iter().sum::<f64>() / xs.len() as f64
    }
}

fn ms_round(t: f64) -> f64 {
    (t * 1000.0).round() / 1000.0
}

// ---------------------------------------------------------------------------------------------------------------
// The command
// ---------------------------------------------------------------------------------------------------------------

/// Run `enth gesture`.
pub fn run(args: &Args, stdin: &str) -> Res {
    check_settings(args)?;
    let (patch, mut notes) = patchio::load(&args.patch)?;
    let (main_perf, target, tnotes) = load(args, stdin)?;
    notes.extend(tnotes);
    let from_file = target.perf_from == "the file's own";
    let controls = controls(args, &patch, &main_perf, from_file, &mut notes)?;
    for c in &controls {
        c.check(&patch).map_err(|e| from_gesture(&e))?;
    }
    // The performance every candidate plays: the fitted macros' own moves out (with --replace, or a file's own).
    let fitted_macros: Vec<MacroIndex> = controls
        .iter()
        .filter_map(|c| match c {
            Control::Macro(i) => Some(*i),
            Control::Param(_) => None,
        })
        .collect();
    let mut replaced: Vec<MacroIndex> = Vec::new();
    for i in &fitted_macros {
        if main_perf
            .controls
            .iter()
            .any(|m| m.control == Controller::Macro(*i))
        {
            if !(args.replace || from_file) {
                return Err(error::usage(
                    "control_has_moves",
                    format!("the performance already moves macro{}", i.one_based()),
                    "add --replace to fit it anyway (its moves are replaced), or leave it out of --controls",
                ));
            }
            replaced.push(*i);
        }
    }
    if from_file && !replaced.is_empty() {
        notes.push(format!(
            "the file's own performance moves {}: those moves are the gesture being fitted, so the fit leaves them out",
            replaced.iter().map(|i| format!("macro{}", i.one_based())).collect::<Vec<_>>().join(", ")
        ));
    }
    let mut base = main_perf.clone();
    base.controls
        .retain(|m| !matches!(m.control, Controller::Macro(i) if replaced.contains(&i)));
    let bpm = base.tempo(None)?;
    let seed = base.render_seed(None);
    let mut render_perf: Performance = base.to_render();
    render_perf.tempo_bpm = bpm;
    let spec = RenderSpec::new(DEFAULT_SAMPLE_RATE, seed);
    let window_s = args.window / 1000.0;
    let cfg = GestureCfg {
        window_s,
        hop_s: args.hop / 1000.0,
        moment_budget: args.budget,
        frame_budget: args.frame_budget,
        seed: args.seed,
        fit: args.fit.into(),
        sweeps: args.sweeps,
    };
    // The span the grid covers: the notes, a half window in from the start.
    let first_on = render_perf
        .notes
        .iter()
        .map(|n| n.on_s)
        .fold(f64::INFINITY, f64::min);
    let last_off = render_perf
        .notes
        .iter()
        .map(|n| n.off_s)
        .fold(0.0f64, f64::max);
    let lo = (first_on + window_s / 2.0).min(base.dur_s);
    let hi = last_off.min(base.dur_s - window_s / 2.0).max(lo);
    let span = (lo, hi);
    let f0_at = |t: f64| gest::note_f0(&render_perf, t);
    // The moments.
    let (moments, picked, whys): (Vec<Moment>, &str, Vec<Option<String>>) =
        if let Some(text) = &args.at {
            let m = parse_at(text, base.dur_s)?;
            let n = m.len();
            (m, "marked", vec![None; n])
        } else {
            {
                let n = args.auto.unwrap_or(DEFAULT_AUTO);
                let len = (window_s * f64::from(DEFAULT_SAMPLE_RATE)).round() as usize;
                let track = auto::track(&target.mono, DEFAULT_SAMPLE_RATE, span, len, &f0_at);
                let mut picked = auto::pick(&track, n);
                if picked.is_empty() {
                    notes.push(
                        "the target hardly changes, so the one moment is the middle of the notes"
                            .to_owned(),
                    );
                    picked.push(auto::AutoMoment {
                        time_s: f64::midpoint(span.0, span.1),
                        departure: 0.0,
                        why: Vec::new(),
                    });
                } else if picked.len() < n {
                    notes.push(format!(
                        "only {} frames turn at all; that many moments",
                        picked.len()
                    ));
                }
                let whys = picked
                    .iter()
                    .map(|m| (!m.why.is_empty()).then(|| why_text(&m.why)))
                    .collect();
                (
                    picked
                        .iter()
                        .map(|m| Moment {
                            time_s: ms_round(m.time_s),
                            label: None,
                        })
                        .collect(),
                    "auto",
                    whys,
                )
            }
        };
    let pins = match &args.pin {
        Some(text) => parse_pins(text, &patch, &controls, base.dur_s)?,
        None => Vec::new(),
    };
    let job = Job {
        patch: &patch,
        perf: &render_perf,
        spec,
        target: &target.mono,
        controls: &controls,
        moments: &moments,
        pins: &pins,
        span,
        cfg: &cfg,
    };
    let (fit, fit_frames) = game::with_workers(args.workers, || {
        let mut pool = Pool::new();
        gest::fit(&job, &mut pool).map(|f| {
            let frames = pool.rendered_frames() + f.path_frames;
            (f, frames)
        })
    })?
    .map_err(|e| from_gesture(&e))?;
    let times = fit.times();
    let curves: Vec<Vec<f64>> = (0..controls.len()).map(|c| fit.curve(c)).collect();
    let n_frames = times.len();

    // How each control plays: macros as they are, parameters through a carrier on a free macro.
    let mut busy: Vec<MacroIndex> = Vec::new();
    for m in &base.controls {
        if let Controller::Macro(i) = m.control
            && !busy.contains(&i)
        {
            busy.push(i);
        }
    }
    let param_forms = forms::param_forms(&patch, &controls, &curves, &busy);
    let mut carrier_ops: Vec<Op> = Vec::new();
    let plays: Vec<Plays> = controls
        .iter()
        .zip(&param_forms)
        .map(|(c, f)| match (c, f) {
            (Control::Macro(i), _) => Plays::Macro(*i),
            (_, Some(forms::ParamForm::Carrier { index, lo, hi, ops })) => {
                carrier_ops.extend(ops.iter().cloned());
                Plays::Carrier(*index, *lo, *hi)
            }
            (_, Some(forms::ParamForm::Flat { ops, .. })) => {
                carrier_ops.extend(ops.iter().cloned());
                notes.push(format!("{c} hardly moves: it is set once in the patch, with no moves"));
                Plays::Not
            }
            _ => {
                notes.push(format!(
                    "{c}: every macro is in use, so no macro can carry its curve into the performance; it is not played"
                ));
                Plays::Not
            }
        })
        .collect();
    let mut played_patch = patch.clone();
    apply_all(&mut played_patch, &carrier_ops).map_err(|e| {
        error::failed(
            "gesture_failed",
            format!("a carrier did not apply: {e}"),
            "please report the patch",
        )
    })?;

    // Simplify.
    let tolerance = args.tolerance / 100.0;
    let all: Vec<usize> = (0..n_frames).collect();
    let mut kept: Vec<Vec<usize>> = (0..controls.len())
        .map(|c| {
            let forced: Vec<usize> = (0..n_frames)
                .filter(|&k| fit.fits[k].pins.iter().any(|&p| pins[p].control == c))
                .collect();
            curve::simplify(&times, &curves[c], &forced, tolerance, args.max_points)
        })
        .collect();
    let dense_kept: Vec<Vec<usize>> = vec![all; controls.len()];

    // Play and measure: the patch unmoved, the dense curves, the simplified ones.
    let frames: Vec<FrameTarget> = fit.frames.iter().map(|f| f.target.clone()).collect();
    let f0s: Vec<Option<f64>> = times.iter().map(|t| f0_at(*t)).collect();
    let dense_perf = with_moves(&base, &plays, &times, &curves, &dense_kept);
    let measured = game::with_workers(args.workers, || -> Result<_, CliError> {
        let jobs: [(&Patch, &Perf); 2] = [(&patch, &base), (&played_patch, &dense_perf)];
        let renders: Vec<Result<RenderOutput, CliError>> = jobs
            .par_iter()
            .map(|(p, perf)| play(p, perf, bpm, seed))
            .collect();
        let mut out = Vec::new();
        for r in renders {
            out.push(r?);
        }
        Ok(out)
    })??;
    let mut worker = FrameWorker::new(DEFAULT_SAMPLE_RATE);
    let mut meter = DescMeter::new(DEFAULT_SAMPLE_RATE);
    let unmoved = loss::measure(&measured[0].mid(), &frames, &f0s, &mut worker, &mut meter);
    let dense = loss::measure(&measured[1].mid(), &frames, &f0s, &mut worker, &mut meter);
    let dense_render = measured.into_iter().nth(1);
    let target_descs: Vec<WindowDesc> = frames
        .iter()
        .zip(&f0s)
        .map(|(f, f0)| meter.measure(&target.mono[f.span.start..f.span.end], *f0))
        .collect();
    let mut renders = fit.renders + 2;
    // Seconds of audio rendered: the fit's, then every whole play of the phrase (the unmoved patch, the dense curves,
    // each simplified version judged).
    let phrase_frames = frames_of(base.dur_s) as u64;
    let mut last: Option<(RenderOutput, Vec<f64>)> = None;
    let mut render_error: Option<CliError> = None;
    let caps: Vec<Option<usize>> = vec![args.max_points; controls.len()];
    let mut judge = |k: &[Vec<usize>]| -> Vec<f64> {
        let perf = with_moves(&base, &plays, &times, &curves, k);
        renders += 1;
        match play(&played_patch, &perf, bpm, seed) {
            Ok(r) => {
                let m = loss::measure(&r.mid(), &frames, &f0s, &mut worker, &mut meter);
                last = Some((r, m.distances.clone()));
                m.distances
            }
            Err(e) => {
                render_error.get_or_insert(e);
                vec![0.0; frames.len()]
            }
        }
    };
    let refined = if let Some(bound) = args.max_loss {
        {
            let before: usize = kept.iter().map(Vec::len).sum();
            loss::refine(
                &times,
                &curves,
                &mut kept,
                &caps,
                &dense.distances,
                bound,
                window_s,
                MAX_REFINE,
                &mut judge,
            );
            kept.iter().map(Vec::len).sum::<usize>() - before
        }
    } else {
        judge(&kept);
        0
    };
    if let Some(e) = render_error {
        return Err(e);
    }
    let Some((simplified_render, _)) = last else {
        return Err(error::failed(
            "gesture_failed",
            "the simplified curves were not rendered",
            "please report",
        ));
    };
    let simplified = loss::measure(
        &simplified_render.mid(),
        &frames,
        &f0s,
        &mut worker,
        &mut meter,
    );
    let simp_perf = with_moves(&base, &plays, &times, &curves, &kept);
    // The merged performance must read back as a valid one.
    let perf_file = simp_perf.to_file();
    Perf::from_file(&perf_file, Source::Flag).map_err(|e| {
        error::failed(
            "gesture_failed",
            format!("the merged performance does not read back: {}", e.0.message),
            "please report",
        )
    })?;

    // The loss report.
    let growth: Vec<f64> = (0..n_frames)
        .map(|j| simplified.distances[j] - dense.distances[j])
        .collect();
    let worst = (0..n_frames)
        .max_by(|&a, &b| growth[a].total_cmp(&growth[b]).then(b.cmp(&a)))
        .unwrap_or(0);
    let mut order: Vec<usize> = (0..n_frames).collect();
    order.sort_by(|&a, &b| growth[b].total_cmp(&growth[a]).then(a.cmp(&b)));
    let windows: Vec<GestureWindowLossOut> = order
        .iter()
        .take(if args.full { n_frames } else { 3 })
        .map(|&j| GestureWindowLossOut {
            time_s: times[j],
            dense: dense.distances[j],
            simplified: simplified.distances[j],
            grew: loss::growths(&target_descs[j], &dense.descs[j], &simplified.descs[j])
                .iter()
                .filter(|g| g.growth() >= NAMED_GROWTH)
                .take(2)
                .map(growth_text)
                .collect(),
        })
        .collect();
    let by = loss::by_descriptor(&times, &target_descs, &dense.descs, &simplified.descs);
    let descriptors: Vec<GestureDescriptorLossOut> = by
        .iter()
        .take(if args.full { by.len() } else { 4 })
        .map(|d| GestureDescriptorLossOut {
            descriptor: d.descriptor.name(),
            unit: d.descriptor.unit().to_owned(),
            sounds_like: d.descriptor.sounds_like().to_owned(),
            max_growth: d.max_growth,
            at_s: d.at_s,
            mean_growth: d.mean_growth,
            dense_off: d.dense_off,
            simplified_off: d.simplified_off,
        })
        .collect();
    let within = args.max_loss.map(|b| growth.iter().all(|g| *g <= b));
    if within == Some(false) {
        notes.push(format!(
            "--max-loss {}: the worst window still grows by {:.4} (at {:.3} s); raise --max-points or --max-loss",
            args.max_loss.unwrap_or(0.0),
            growth[worst],
            times[worst]
        ));
    }

    // The controls' outputs.
    let label_at = |k: usize| -> Option<String> {
        fit.fits[k]
            .moment
            .and_then(|m| moments.get(m))
            .and_then(|m| m.label.clone())
    };
    let controls_out: Vec<GestureControlOut> = controls
        .iter()
        .enumerate()
        .map(|(c, control)| {
            let err = curve::errors(&times, &curves[c], &kept[c]);
            let mut idx: Vec<usize> = (0..n_frames).collect();
            idx.sort_by(|&a, &b| err[b].abs().total_cmp(&err[a].abs()).then(a.cmp(&b)));
            let mut devs: Vec<usize> = Vec::new();
            for j in idx {
                if devs.len() == 3 || err[j].abs() < 1e-6 {
                    break;
                }
                if devs
                    .iter()
                    .all(|&d| (times[d] - times[j]).abs() >= window_s)
                {
                    devs.push(j);
                }
            }
            let name = match control {
                Control::Macro(i) => patch.macros[i.get()].name.clone(),
                Control::Param(_) => None,
            };
            GestureControlOut {
                control: control.to_string(),
                name,
                drives: drives(&patch, control),
                carrier: match &plays[c] {
                    Plays::Carrier(i, ..) => Some(format!("macro{}", i.one_based())),
                    _ => None,
                },
                points: kept[c]
                    .iter()
                    .enumerate()
                    .map(|(n, &k)| GesturePointOut {
                        time_s: times[k],
                        macro_value: plays[c].knob(curves[c][k]).map(|(_, v)| v),
                        real: real(&patch, control, curves[c][k]),
                        shape: if n == 0 { "hold" } else { "linear" }.to_owned(),
                        label: label_at(k),
                        pinned: fit.fits[k].pins.iter().any(|&p| pins[p].control == c),
                    })
                    .collect(),
                dense_points: n_frames,
                deviations: devs
                    .iter()
                    .map(|&j| {
                        let s = curve::value_at(
                            &kept[c].iter().map(|&k| times[k]).collect::<Vec<_>>(),
                            &kept[c].iter().map(|&k| curves[c][k]).collect::<Vec<_>>(),
                            times[j],
                        );
                        GestureDeviationOut {
                            time_s: times[j],
                            off_pct: 100.0 * err[j],
                            dense: real(&patch, control, curves[c][j]),
                            simplified: real(&patch, control, s),
                        }
                    })
                    .collect(),
                replaced: matches!(control, Control::Macro(i) if replaced.contains(i)),
            }
        })
        .collect();
    let points: usize = kept.iter().map(Vec::len).sum();
    let lanes = GestureLanesOut {
        controls: controls.len(),
        points,
        dense_points: n_frames * controls.len(),
        text: format!(
            "{} lane{}, {points} points to keep (the dense fit had {})",
            controls.len(),
            if controls.len() == 1 { "" } else { "s" },
            n_frames * controls.len()
        ),
    };

    // The MSEG proposal.
    let proposal = forms::mseg(
        &patch,
        &controls,
        &times,
        &curves,
        &param_forms,
        &render_perf,
        tolerance,
    );
    let (fits, why) = match &proposal.repeats {
        forms::Repeats::OneNote => (
            "unknown",
            "one note: nothing says whether the curve repeats with each note; an MSEG plays it again on every note, \
             performance moves play it once"
                .to_owned(),
        ),
        forms::Repeats::Yes { notes: n, worst } => (
            "yes",
            format!(
                "the curve repeats with each of the {n} notes (within {:.1} % of its range): one MSEG replaces every lane",
                100.0 * worst
            ),
        ),
        forms::Repeats::No { notes: n, worst, note } => (
            "no",
            format!(
                "the curve differs from note to note (by {:.1} % of its range at note {}, of {n}): use the performance moves",
                100.0 * worst,
                note + 1
            ),
        ),
    };
    let mseg = GestureMsegFormOut {
        fits: fits.to_owned(),
        why,
        shapes: proposal
            .shapes
            .iter()
            .map(|s| GestureMsegShapeOut {
                control: controls[s.control].to_string(),
                id: s.id.to_string(),
                length_s: s.length_s,
                points: s.points.len(),
                worst_pct: 100.0 * s.worst,
            })
            .collect(),
        ops: as_array(wire::to_json(&patch, &proposal.ops)),
        skipped: proposal
            .skipped
            .iter()
            .map(|(c, why)| format!("{}: {why}", controls[*c]))
            .collect(),
    };
    let forms_out = GestureFormsOut {
        perf: GesturePerfFormOut {
            fits_when: "always: a DAW plays macro automation as these moves; they are tied to this performance's timing, \
                        so another phrase needs its own fit"
                .to_owned(),
            moves: simp_perf.controls.len().saturating_sub(base.controls.len()),
            perf_json: perf_file.clone(),
            ops: as_array(wire::to_json(&patch, &carrier_ops)),
        },
        mseg,
    };

    // Other controls' moves, kept.
    let mut kept_out: Vec<GestureKeptOut> = Vec::new();
    for m in &base.controls {
        let name = m.control.to_string();
        match kept_out.iter_mut().find(|k| k.control == name) {
            Some(k) => k.moves += 1,
            None => kept_out.push(GestureKeptOut {
                control: name,
                moves: 1,
            }),
        }
    }

    // Files.
    let mut wrote: Vec<String> = Vec::new();
    let audition = match &args.out {
        Some(dir) => {
            std::fs::create_dir_all(dir)
                .map_err(|e| error::write_failed(&patchio::show(dir), &e))?;
            let write =
                |name: &str, bytes: &[u8], wrote: &mut Vec<String>| -> Result<String, CliError> {
                    let p = dir.join(name);
                    std::fs::write(&p, bytes)
                        .map_err(|e| error::write_failed(&patchio::show(&p), &e))?;
                    let s = patchio::show(&p);
                    wrote.push(s.clone());
                    Ok(s)
                };
            let json = |v: &serde_json::Value| {
                let mut s = serde_json::to_string_pretty(v).unwrap_or_default();
                s.push('\n');
                s
            };
            write(
                "gesture.perf.json",
                json(&serde_json::to_value(&perf_file).unwrap_or_default()).as_bytes(),
                &mut wrote,
            )?;
            write(
                "dense.perf.json",
                json(&serde_json::to_value(dense_perf.to_file()).unwrap_or_default()).as_bytes(),
                &mut wrote,
            )?;
            if !carrier_ops.is_empty() {
                let p = dir.join("played.patch.json");
                patchio::write(&p, &played_patch)?;
                wrote.push(patchio::show(&p));
                write(
                    "carrier.ops.json",
                    json(&wire::to_json(&patch, &carrier_ops)).as_bytes(),
                    &mut wrote,
                )?;
            }
            if !proposal.ops.is_empty() {
                write(
                    "mseg.ops.json",
                    json(&wire::to_json(&patch, &proposal.ops)).as_bytes(),
                    &mut wrote,
                )?;
            }
            let meta = |p: &Patch, perf: &Perf| WavMeta {
                schema: ids::WAVMETA.to_owned(),
                engine: enth_patch::file::ENGINE_VERSION.to_owned(),
                sample_rate: DEFAULT_SAMPLE_RATE,
                seed,
                patch_hash: canon::exact_hash(p).to_hex(),
                perf: perf.played(bpm, seed).to_file(),
            };
            let wav_of = |r: &RenderOutput, m: &WavMeta| {
                wav::encode(&r.left, &r.right, r.sample_rate, Bits::F32, m)
            };
            let dense_wav = match &dense_render {
                Some(r) => write(
                    "dense.wav",
                    &wav_of(r, &meta(&played_patch, &dense_perf)),
                    &mut wrote,
                )?,
                None => String::new(),
            };
            let simp_wav = write(
                "simplified.wav",
                &wav_of(&simplified_render, &meta(&played_patch, &simp_perf)),
                &mut wrote,
            )?;
            let target_src = match &target.render {
                Some((r, tp, tperf)) => {
                    let m = WavMeta {
                        schema: ids::WAVMETA.to_owned(),
                        engine: enth_patch::file::ENGINE_VERSION.to_owned(),
                        sample_rate: DEFAULT_SAMPLE_RATE,
                        seed: tperf.render_seed(None),
                        patch_hash: canon::exact_hash(tp).to_hex(),
                        perf: tperf.to_file(),
                    };
                    write("target.wav", &wav_of(r, &m), &mut wrote)?
                }
                None if target.start_s > 0.0 => format!("{}@{}", target.source, target.start_s),
                None => target.source.clone(),
            };
            let clips = patchio::show(&dir.join("clips"));
            Some(format!(
                "enth audition {} {} {} --labels target,dense,simplified --signals reference,synth,synth --out {}",
                quote(&target_src),
                quote(&dense_wav),
                quote(&simp_wav),
                quote(&clips)
            ))
        }
        None => None,
    };

    let moments_out: Vec<GestureMomentOut> = moments
        .iter()
        .enumerate()
        .map(|(m, moment)| {
            let k = fit
                .fits
                .iter()
                .position(|f| f.moment == Some(m))
                .unwrap_or(0);
            GestureMomentOut {
                time_s: moment.time_s,
                label: moment.label.clone(),
                picked: picked.to_owned(),
                why: whys.get(m).cloned().flatten(),
                values: fit.fits[k].values.clone(),
                distance: fit.fits[k].distance,
            }
        })
        .collect();
    let rerun = rerun_flags(
        args,
        &moments
            .iter()
            .map(|m| match &m.label {
                Some(l) => format!("{}={l}", m.time_s),
                None => m.time_s.to_string(),
            })
            .collect::<Vec<_>>()
            .join(","),
    );
    let fit_d: Vec<f64> = fit.fits.iter().map(|f| f.distance).collect();
    let distances = GestureDistancesOut {
        unmoved: mean(&unmoved.distances),
        fit: mean(&fit_d),
        dense: mean(&dense.distances),
        simplified: mean(&simplified.distances),
        worst_growth: growth[worst],
        worst_growth_at_s: times[worst],
    };
    let hint = if args.out.is_none() {
        "add --out DIR for the merged performance, the renders and the audition command; --pin CONTROL@T=V or \
         --max-points N and run again to edit"
            .to_owned()
    } else {
        "listen with the audition command; edit with --pin CONTROL@T=V, --max-points N or a moment's time in --at, \
         and run again"
            .to_owned()
    };
    let out = GestureOut {
        schema: ids::GESTURE.to_owned(),
        patch: patchio::show(&args.patch),
        target: GestureTargetOut {
            kind: target.kind.to_owned(),
            source: target.source.clone(),
            start_s: target.start_s,
            perf_from: target.perf_from.clone(),
        },
        perf: main_perf.to_out(),
        settings: GestureSettingsOut {
            metric: WINDOW_METRIC.to_owned(),
            window_ms: args.window,
            hop_ms: args.hop,
            simplify: SIMPLIFY.to_owned(),
            tolerance_pct: args.tolerance,
            max_points: args.max_points,
            max_loss: args.max_loss,
            budget: args.budget,
            frame_budget: args.frame_budget,
            seed: args.seed,
            fit: FitMode::from(args.fit).name().to_owned(),
            sweeps: (args.fit == Fit::Causal).then_some(args.sweeps),
        },
        moments: moments_out,
        controls: controls_out,
        distances,
        loss: GestureLossOut {
            descriptors,
            windows,
            refined,
            within,
        },
        lanes,
        forms: forms_out,
        kept: kept_out,
        renders,
        rendered_s: (fit_frames + phrase_frames * (renders - fit.renders) as u64) as f64
            / f64::from(DEFAULT_SAMPLE_RATE),
        rerun,
        audition,
        wrote,
        frames: args.full.then(|| {
            (0..n_frames)
                .map(|j| GestureFrameOut {
                    time_s: times[j],
                    moment: fit.fits[j].moment,
                    values: fit.fits[j].values.clone(),
                    fit: fit.fits[j].distance,
                    dense: dense.distances[j],
                    simplified: simplified.distances[j],
                    renders: fit.fits[j].renders,
                })
                .collect()
        }),
        hint,
    };
    let mut reply = Reply::keeping(&out, &["perf_json"]).text(summary(&out));
    for n in &notes {
        reply = reply.note(n);
    }
    Ok(reply)
}

fn summary(o: &GestureOut) -> String {
    let mut s = String::new();
    let _ = writeln!(
        s,
        "gesture ({} fit): {} moments ({}), {} frames, {} renders ({:.0} s of audio)",
        o.settings.fit,
        o.moments.len(),
        o.moments.first().map_or("none", |m| m.picked.as_str()),
        o.controls.first().map_or(0, |c| c.dense_points),
        o.renders,
        o.rendered_s
    );
    for c in &o.controls {
        let worst = c.deviations.first().map_or_else(String::new, |d| {
            format!(", worst {:+.1} % at {:.2} s", d.off_pct, d.time_s)
        });
        let _ = writeln!(
            s,
            "  {}{}: {} points (dense {}){worst}",
            c.control,
            c.name
                .as_ref()
                .map_or_else(String::new, |n| format!(" ({n})")),
            c.points.len(),
            c.dense_points
        );
    }
    let d = &o.distances;
    let _ = writeln!(
        s,
        "distance ({}): unmoved {:.4}, fit {:.4}, dense {:.4}, simplified {:.4} (worst growth {:.4} at {:.2} s)",
        o.settings.metric,
        d.unmoved,
        d.fit,
        d.dense,
        d.simplified,
        d.worst_growth,
        d.worst_growth_at_s
    );
    if let Some(l) = o.loss.descriptors.first() {
        let _ = writeln!(
            s,
            "loss: {} grows most, by {:.2} {} at {:.2} s ({})",
            l.descriptor, l.max_growth, l.unit, l.at_s, l.sounds_like
        );
    }
    let _ = writeln!(s, "{}", o.lanes.text);
    let _ = writeln!(s, "mseg: {} ({})", o.forms.mseg.fits, o.forms.mseg.why);
    for k in &o.kept {
        let _ = writeln!(s, "kept: {} ({} moves, unchanged)", k.control, k.moves);
    }
    if let Some(a) = &o.audition {
        let _ = writeln!(s, "listen: {a}");
    }
    let _ = write!(s, "hint: {}", o.hint);
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::perf::control_moves;

    /// The causal fit's candidates play their curve through `enth_solver::gesture::causal::steps`; the command plays
    /// the dense and the simplified curves through `moves` and the performance's `control_moves`. They must be the same
    /// steps, bit for bit, or the fitted curve is not the one played (lane GFT).
    #[test]
    fn the_causal_fits_steps_are_the_performances_moves() {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        let i = MacroIndex::new(2).unwrap();
        for case in 0..40 {
            // Frame times as the fit makes them: on a 0.1 ms grid, an anchor anywhere, sometimes one at 0.
            let n = 2 + case % 9;
            let mut t = if case % 4 == 0 {
                0.0
            } else {
                0.06 + 0.3 * next()
            };
            let mut times = Vec::new();
            for _ in 0..n {
                times.push(t);
                t += if case % 3 == 0 {
                    0.005 + 0.2 * next()
                } else {
                    (0.01 + 0.07 * next() * 1e4).round() / 1e4
                };
            }
            let values: Vec<f64> = (0..n)
                .map(|k| match case % 5 {
                    0 => 0.4,
                    1 if k % 2 == 0 => 0.0,
                    _ => next(),
                })
                .collect();
            let dur = times[n - 1] + 0.2;
            let kepts: Vec<Vec<usize>> = vec![
                (0..n).collect(),
                vec![0, n - 1],
                (0..n).filter(|k| k % 2 == 0 || *k == n - 1).collect(),
            ];
            for kept in &kepts {
                for until in [dur, times[n / 2] + 0.013, times[0] + 1e-4] {
                    let cli = control_moves(
                        &moves(&Plays::Macro(i), &times, &values, kept),
                        until,
                        48_000,
                    );
                    let points: Vec<(f64, f64)> =
                        kept.iter().map(|&k| (times[k], values[k])).collect();
                    let solver = gest::causal::steps(&points, until, 48_000, &|v| v as f32);
                    assert_eq!(
                        cli.len(),
                        solver.len(),
                        "case {case} kept {kept:?} until {until}"
                    );
                    for (c, (st, sv)) in cli.iter().zip(&solver) {
                        assert_eq!(c.controller, Controller::Macro(i));
                        assert_eq!(c.time_s.to_bits(), st.to_bits(), "case {case}");
                        assert_eq!(c.value.to_bits(), sv.to_bits(), "case {case}");
                    }
                }
            }
        }
    }
}
