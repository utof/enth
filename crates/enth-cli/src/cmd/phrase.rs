//! **Owner: lane PHR** (2026-12-15). `enth phrase judge|rank|refine`: a patch judged over several windows of a played
//! phrase against a target that may be a full mix, listening only where the instrument lives (`crate::judge`); then
//! several patches ranked by it, and a patch refined with it as the search's objective (docs/agent-cli.md, "Judging
//! a patch in a phrase"; wishlist item 3).
//!
//! ```text
//! enth phrase judge v7.patch.json --spec phrase.json [--full] [--listen DIR]
//! enth phrase rank a.patch.json b.patch.json c.patch.json --spec phrase.json
//! enth phrase refine v7.patch.json --spec phrase.json --free filter1,osc2.level --protect filter1.resonance --out v8.patch.json
//! ```
//!
//! - **The spec** (`enth.phrase-spec/1`, `enth schema phrase-spec`) names the target, the performance, the reference
//!   (the current patch) and the windows with their roles and focus; `--target`, `--offset`, `--perf` and
//!   `--reference` win over it.
//! - **Renders.** Every patch is rendered once over the performance up to the last window's end, at 48 kHz with the
//!   performance's tempo and seed, and cut into the windows, so a held note and a release tail are what the phrase
//!   really plays there. The target is read once and resampled to 48 kHz when it is at another rate.
//! - **Deterministic.** Each judgement is a pure function of its patch; the renders and readings run on one rayon pool
//!   and come back by index, so `--workers` changes the speed only. The refine is `enth_solver::search::search_with`
//!   (the solver's public API; its files are untouched) with this judge as the `Objective`; with
//!   `--bounds constraints` (lane GFT) `search_constrained`, the judge's rejecting guards kept as bounds
//!   (`judge::constraint_components`) and the reward distance the ranking value. `--macro` adds macro positions to
//!   the free set (`FreeSet::new_with_macros`); their routes never move.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

use enth_challenge::random;
use enth_patch::{MacroIndex, ModSource, Op, ParamAddr, Patch, canon, wire};
use enth_render::PitchPoint;
use enth_solver::search::{
    Constraint, Evaluation, FAILED, FreeSet, Objective, SearchCfg, StopCause, search_constrained,
    search_with,
};
use rayon::prelude::*;

use super::audition::{Prepared, deliver, empty_source};
use super::common::{as_array, changes, show};
use super::create::decode;
use super::{Reply, Res, game, matching};
use crate::error::{self, CliError};
use crate::eval::Evaluator;
use crate::judge::facts::{self, How};
use crate::judge::model::Model;
use crate::judge::tuning::{self, Tuning};
use crate::judge::{
    self, Against, Channel, Flag, Focus, Judgement, Knowledge, Notes, Partials, Read, Reading,
    Role, Stereo, Verdict, Voice, Window, WindowSpec, zoom,
};
use crate::listen::{self, Settings, View};
use crate::patchio;
use crate::perf::{MAX_DUR_S, Perf, PerfArgs, note_name};
use crate::schema::{
    BrokenBoundOut, CollisionOut, EvidenceOut, FamilyOut, FocusFile, FreeOut, GuardsOut,
    MacroBaseOut, MacroSweepOut, OtherOut, OwnOut, PerfRefFile, PhraseAsJudgedOut, PhraseFocusOut,
    PhraseFreeOut, PhraseJudgeOut, PhrasePerfOut, PhraseRankOut, PhraseRankedOut, PhraseRefineOut,
    PhraseRefineSettingsOut, PhraseScoreOut, PhraseSpecFile, PhraseTargetOut, PhraseWindowHeadOut,
    PhraseWindowOut, PinnedOut, ProtectOut, RefineMacroOut, RefineWindowOut, RenderSettingsOut,
    WindowBestOut, WindowDetailOut, WindowListenOut, ids,
};

/// Windows a spec may hold.
const MAX_WINDOWS: usize = 16;
/// Candidates `rank` takes.
const MAX_CANDIDATES: usize = 32;
/// The default refine budget: each render plays the whole phrase.
const DEFAULT_BUDGET: usize = 200;
/// Defaults of a focus.
const DEFAULT_BAND: [f64; 2] = [30.0, 16_000.0];
const DEFAULT_WIDTH_CENTS: f64 = 60.0;
const DEFAULT_MAX_HARMONIC: u32 = 40;
const DEFAULT_TAIL_S: f64 = 0.3;
/// Defaults of a window.
const DEFAULT_BOUND_DB: f64 = 1.5;
const DEFAULT_LEVEL_BOUND_DB: f64 = 1.0;
/// A protect window's drowning bound (lane JDG): what the reward windows allow over the target's (3 dB).
const DEFAULT_DROWN_BOUND_DB: f64 = judge::DROWN_DB;
/// A distance counts as worse in a ranking's reasons beyond this (dB).
const WORSE_DB: f64 = 0.05;

/// `enth phrase`'s arguments.
#[derive(Debug, clap::Args)]
pub struct Args {
    #[command(subcommand)]
    pub cmd: Sub,
}

/// The subcommands.
#[derive(Debug, clap::Subcommand)]
pub enum Sub {
    /// Judge one patch over the spec's windows: focused distances, the target's evidence, other sources, collisions
    /// and guards (level, notes, drowning).
    Judge(JudgeArgs),
    /// Rank patches by the judge, best first, with why each loses and each window's best.
    Rank(RankArgs),
    /// Refine a patch with the judge as the search's objective; the performance, protected parameters, what macros
    /// drive and the tuning never move, and protect windows act as a penalty.
    Refine(RefineArgs),
}

/// What every subcommand reads.
#[derive(Clone, Debug, PartialEq, clap::Args)]
pub struct Common {
    /// The spec: an `enth.phrase-spec/1` file, inline JSON, or `-` for stdin (`enth schema phrase-spec`).
    #[arg(long, value_name = "SPEC")]
    pub spec: String,
    /// The target sound file (wins over the spec's `target`).
    #[arg(long, value_name = "FILE")]
    pub target: Option<PathBuf>,
    /// Where performance time 0 sits in the target, in seconds (wins over the spec's `target_offset_s`).
    #[arg(long, value_name = "SECONDS")]
    pub offset: Option<f64>,
    /// The performance: an `enth.perf/1` file, inline JSON or `-` (wins over the spec's `perf`).
    #[arg(long, value_name = "PERF")]
    pub perf: Option<String>,
    /// The current patch: what protect windows keep and the guards compare with (wins over the spec's).
    #[arg(long, value_name = "PATCH")]
    pub reference: Option<PathBuf>,
    /// Worker threads (default: every core). The output is the same for any number.
    #[arg(long, value_name = "N")]
    pub workers: Option<usize>,
    /// Every number behind the summary, per window.
    #[arg(long)]
    pub full: bool,
}

/// `enth phrase judge`.
#[derive(Debug, clap::Args)]
pub struct JudgeArgs {
    /// The patch to judge.
    pub patch: PathBuf,
    #[command(flatten)]
    pub common: Common,
    /// Write clips per window into this folder: the target as it is, through the focus, and the patch through the
    /// focus, level-matched (the ear zoom).
    #[arg(long, value_name = "DIR")]
    pub listen: Option<PathBuf>,
}

/// `enth phrase rank`.
#[derive(Debug, clap::Args)]
pub struct RankArgs {
    /// The candidate patches (2 to 32; one works too).
    #[arg(required = true)]
    pub patches: Vec<PathBuf>,
    #[command(flatten)]
    pub common: Common,
}

/// `enth phrase refine`.
#[derive(Debug, clap::Args)]
pub struct RefineArgs {
    /// The patch to refine.
    pub start: PathBuf,
    #[command(flatten)]
    pub common: Common,
    /// What may move, comma-separated: addresses (`filter1.cutoff`), module ids (`filter1`) or `observable` (the
    /// default). Tuning (`semi`, `fine`) moves only when named by address.
    #[arg(long, value_name = "LIST", value_delimiter = ',')]
    pub free: Vec<String>,
    /// Parameters that never move, comma-separated: addresses or module ids.
    #[arg(long, value_name = "LIST", value_delimiter = ',')]
    pub protect: Vec<String>,
    /// Macro-driven parameters whose base value may move, comma-separated addresses (`filter1.cutoff`): the route,
    /// its depth and the macro stay, so the macro sweeps from the new base (`free.macro_base` says what that does to
    /// the musician's automation). Off by default: a macro-driven parameter is pinned.
    #[arg(long, value_name = "LIST", value_delimiter = ',')]
    pub macro_base: Vec<String>,
    /// The most renders, each playing the phrase once.
    #[arg(long, value_name = "N", default_value_t = DEFAULT_BUDGET)]
    pub budget: usize,
    /// The search's random seed.
    #[arg(long, value_name = "SEED", default_value_t = 1)]
    pub seed: u64,
    /// Stop as soon as the objective is at or under this.
    #[arg(long, value_name = "D")]
    pub stop_at: Option<f64>,
    /// A wall-clock cap in seconds (off by default: with it the result depends on the machine).
    #[arg(long, value_name = "SECONDS")]
    pub max_seconds: Option<f64>,
    /// Write the best patch here.
    #[arg(long, value_name = "PATCH")]
    pub out: Option<PathBuf>,
    /// How the judge's rejecting guards (notes changed, drowning, a protect window broken, silence) shape the
    /// search: `penalty` adds them to the score (lane PHR), `constraints` keeps them as bounds (lane GFT): every
    /// candidate that keeps them ranks before every one that breaks one, and the reward distance alone ranks those
    /// that keep them.
    #[arg(long, value_enum, default_value = "penalty")]
    pub bounds: Bounds,
    /// Macros whose position (0 to 1) may move, comma-separated: a number (`2`, `macro2`) or a name (`Edge`). Only
    /// the knob moves, never its routes; refused for a macro the performance moves before the last window ends
    /// (there its position is the performance's, not the patch's).
    #[arg(long = "macro", value_name = "NAME|N", value_delimiter = ',')]
    pub macros: Vec<String>,
}

/// How a refine treats the judge's rejecting guards (`--bounds`, lane GFT).
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Bounds {
    /// Added to the score: the guards' penalty (lane PHR).
    Penalty,
    /// Kept as bounds of a constrained search.
    Constraints,
}

impl Bounds {
    const fn name(self) -> &'static str {
        match self {
            Bounds::Penalty => "penalty",
            Bounds::Constraints => "constraints",
        }
    }
}

/// Run `enth phrase`.
pub fn run(args: &Args, stdin: &str) -> Res {
    match &args.cmd {
        Sub::Judge(a) => judge_cmd(a, stdin),
        Sub::Rank(a) => rank_cmd(a, stdin),
        Sub::Refine(a) => refine_cmd(a, stdin),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Reading the spec
// ---------------------------------------------------------------------------------------------------------------

fn bad_spec(message: impl Into<String>) -> CliError {
    error::usage(
        "bad_spec",
        message,
        "`enth schema phrase-spec` gives the shape: {\"target\":\"mix.wav\",\"perf\":\"phrase.perf.json\",\"windows\":[{\"start_s\":0,\"end_s\":2}]}",
    )
}

/// The spec and the folder its paths are relative to.
fn read_spec(text: &str, stdin: &str) -> Result<(PhraseSpecFile, PathBuf, String), CliError> {
    let t = text.trim();
    let (json, base, shown) = if t == "-" {
        (stdin.to_owned(), PathBuf::new(), "stdin".to_owned())
    } else if t.starts_with('{') {
        (t.to_owned(), PathBuf::new(), "inline".to_owned())
    } else {
        let path = Path::new(t);
        let bytes = patchio::read_bytes(path)?;
        (
            String::from_utf8_lossy(&bytes).into_owned(),
            path.parent().map(Path::to_path_buf).unwrap_or_default(),
            patchio::show(path),
        )
    };
    let spec: PhraseSpecFile = serde_json::from_str(json.trim()).map_err(|e| {
        bad_spec(format!(
            "{shown} is not an {} object: {e}",
            ids::PHRASE_SPEC
        ))
    })?;
    if let Some(s) = &spec.schema
        && s != ids::PHRASE_SPEC
    {
        return Err(bad_spec(format!(
            "schema '{s}' is not {}",
            ids::PHRASE_SPEC
        )));
    }
    Ok((spec, base, shown))
}

fn resolve(base: &Path, p: &str) -> PathBuf {
    let path = Path::new(p);
    if path.is_absolute() || base.as_os_str().is_empty() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

/// An explicit contour: `(time_s, hz)` points.
type Contour = Vec<(f64, f64)>;

/// A focus: the window's own fields over the spec's, then the defaults.
fn focus_of(
    global: Option<&FocusFile>,
    own: Option<&FocusFile>,
    has_notes: bool,
    window: &str,
) -> Result<(Focus, Option<Contour>), CliError> {
    let pick = |f: fn(&FocusFile) -> Option<String>| own.and_then(f).or_else(|| global.and_then(f));
    let kind = pick(|f| f.kind.clone());
    let band = own
        .and_then(|f| f.band)
        .or_else(|| global.and_then(|f| f.band))
        .unwrap_or(DEFAULT_BAND);
    let channel = match pick(|f| f.channel.clone()).as_deref() {
        None | Some("mid") => Channel::Mid,
        Some("side") => Channel::Side,
        Some(other) => {
            return Err(bad_spec(format!(
                "window {window}: channel '{other}' is not mid or side"
            )));
        }
    };
    let num = |f: fn(&FocusFile) -> Option<f64>| own.and_then(f).or_else(|| global.and_then(f));
    let contour = own
        .and_then(|f| f.contour.clone())
        .or_else(|| global.and_then(|f| f.contour.clone()));
    let partials = match kind.as_deref() {
        None => has_notes || contour.is_some(),
        Some("partials") => true,
        Some("band") => false,
        Some(other) => {
            return Err(bad_spec(format!(
                "window {window}: focus kind '{other}' is not partials or band"
            )));
        }
    };
    let [lo, hi] = band;
    if !(lo.is_finite() && hi.is_finite() && lo >= 20.0 && hi <= 24_000.0 && hi > lo * 1.05) {
        return Err(bad_spec(format!(
            "window {window}: band [{lo}, {hi}] Hz: the edges are 20 to 24000 Hz, the high one above the low one"
        )));
    }
    let partials = if partials {
        if !has_notes && contour.is_none() {
            return Err(bad_spec(format!(
                "window {window}: a partial focus follows the performance's notes or a contour, and there are neither"
            )));
        }
        let width = num(|f| f.width_cents).unwrap_or(DEFAULT_WIDTH_CENTS);
        let max_h = own
            .and_then(|f| f.max_harmonic)
            .or_else(|| global.and_then(|f| f.max_harmonic))
            .unwrap_or(DEFAULT_MAX_HARMONIC);
        let transpose = num(|f| f.transpose_st).unwrap_or(0.0);
        let tail = num(|f| f.tail_s).unwrap_or(DEFAULT_TAIL_S);
        if !(5.0..=600.0).contains(&width)
            || !(1..=128).contains(&max_h)
            || !(-48.0..=48.0).contains(&transpose)
            || !(0.0..=5.0).contains(&tail)
        {
            return Err(bad_spec(format!(
                "window {window}: width_cents is 5 to 600, max_harmonic 1 to 128, transpose_st -48 to 48, tail_s 0 to 5"
            )));
        }
        Some(Partials {
            width_cents: width,
            max_harmonic: max_h,
            transpose_st: transpose,
            tail_s: tail,
        })
    } else {
        None
    };
    let contour = match contour {
        Some(points) if partials.is_some() => {
            if points.is_empty()
                || points.iter().any(|p| {
                    !(p.time_s.is_finite() && p.time_s >= 0.0 && p.hz.is_finite() && p.hz >= 8.0)
                })
                || points.windows(2).any(|w| w[1].time_s < w[0].time_s)
            {
                return Err(bad_spec(format!(
                    "window {window}: a contour is points {{\"time_s\", \"hz\"}} in time order, times from 0, at least 8 Hz"
                )));
            }
            Some(points.iter().map(|p| (p.time_s, p.hz)).collect())
        }
        _ => None,
    };
    Ok((
        Focus {
            lo_hz: lo,
            hi_hz: hi,
            channel,
            partials,
        },
        contour,
    ))
}

/// The performance's notes as voices: key, cents, the note's own curve and the bend, from note-on to the note-off
/// plus the tail.
fn perf_voices(perf: &Perf, tail_s: f64) -> Vec<Voice> {
    let bend = &perf.pitch.bend;
    perf.notes
        .iter()
        .enumerate()
        .filter_map(|(i, n)| {
            let key = n.key?;
            let own = perf.pitch.note(i);
            let cents = own.and_then(|p| p.cents).unwrap_or(0.0);
            let curve: &[PitchPoint] = own.map_or(&[], |p| p.curve.as_slice());
            let from = n.on_s;
            let until = n.off_s.unwrap_or(perf.dur_s) + tail_s;
            let at = |t: f64| {
                f64::from(key)
                    + (cents + enth_render::curve_at(curve, t) + enth_render::curve_at(bend, t))
                        / 100.0
            };
            let mut times: Vec<f64> = vec![from, until];
            times.extend(
                curve
                    .iter()
                    .chain(bend)
                    .map(|p| p.time_s)
                    .filter(|t| *t > from && *t < until),
            );
            times.sort_by(f64::total_cmp);
            times.dedup();
            let mut points = Vec::with_capacity(2 * times.len());
            for t in times {
                // A step (two points at one time) keeps both sides.
                let before = at(t - 1e-9);
                let after = at(t);
                if t > from && (before - after).abs() > 1e-9 {
                    points.push((t, before));
                }
                points.push((t, after));
            }
            let label = if cents.abs() >= 0.5 {
                format!("{}{:+}ct", note_name(key), cents.round())
            } else {
                note_name(key)
            };
            Some(Voice {
                label,
                from_s: from,
                until_s: until,
                points,
            })
        })
        .collect()
}

fn contour_voice(points: &[(f64, f64)]) -> Voice {
    Voice {
        label: "contour".to_owned(),
        from_s: points.first().map_or(0.0, |p| p.0),
        until_s: points.last().map_or(0.0, |p| p.0),
        points: points
            .iter()
            .map(|(t, hz)| (*t, 69.0 + 12.0 * enth_dsp::util::math::log2(hz / 440.0)))
            .collect(),
    }
}

/// Everything a subcommand needs, read once.
struct Loaded {
    target_out: PhraseTargetOut,
    target: Stereo,
    perf: Perf,
    perf_out: PhrasePerfOut,
    /// The performance as a file the audition command can take (a path, or the inline JSON).
    perf_arg: String,
    bpm: f64,
    seed: u64,
    reference: Option<(String, Patch)>,
    windows: Vec<Window>,
    /// Each window's spec and the voices it follows, to lay it out again on another reference's partials.
    plan: Vec<(WindowSpec, Vec<Voice>)>,
    /// What is known of the target's instrument (the reference's tuning, the target's kind, effects after it).
    knowledge: Knowledge,
    notes: Vec<String>,
}

fn load(c: &Common, stdin: &str) -> Result<Loaded, CliError> {
    game::check_workers(c.workers)?;
    let (spec, base, _shown) = read_spec(&c.spec, stdin)?;
    let mut notes = Vec::new();
    // The performance.
    let (perf, perf_source, perf_arg) = if let Some(text) = &c.perf {
        let args = PerfArgs {
            perf: Some(text.clone()),
            ..PerfArgs::default()
        };
        let p = Perf::from_args(&args, stdin)?.unwrap_or_else(|| unreachable!("--perf was given"));
        let shown = if text.trim_start().starts_with('{') || text.trim() == "-" {
            "inline".to_owned()
        } else {
            text.clone()
        };
        (p, shown, text.clone())
    } else {
        match &spec.perf {
            Some(PerfRefFile::Path(p)) => {
                let path = resolve(&base, p);
                let shown = patchio::show(&path);
                let args = PerfArgs {
                    perf: Some(shown.clone()),
                    ..PerfArgs::default()
                };
                let perf = Perf::from_args(&args, stdin)?
                    .unwrap_or_else(|| unreachable!("a path was given"));
                (perf, shown.clone(), shown)
            }
            Some(PerfRefFile::Inline(f)) => {
                let perf = Perf::from_file(f, crate::perf::Source::Flag)?;
                let json = serde_json::to_string(f.as_ref())
                    .unwrap_or_else(|e| unreachable!("a perf always serialises: {e}"));
                (perf, "inline".to_owned(), json)
            }
            None => {
                return Err(error::usage(
                    "perf_required",
                    "a phrase needs its performance: every patch is played with it",
                    "give \"perf\" in the spec (a path or an enth.perf/1 object) or --perf; `enth perf from-midi` and `enth perf from-reaper` make one",
                ));
            }
        }
    };
    let bpm = perf.tempo(None)?;
    let seed = perf.render_seed(None);
    let has_notes = perf.notes.iter().any(|n| n.key.is_some());
    // The windows.
    if spec.windows.is_empty() || spec.windows.len() > MAX_WINDOWS {
        return Err(bad_spec(format!(
            "{} windows: a spec has 1 to {MAX_WINDOWS}",
            spec.windows.len()
        )));
    }
    let mut specs = Vec::with_capacity(spec.windows.len());
    let mut contours = Vec::with_capacity(spec.windows.len());
    for (i, w) in spec.windows.iter().enumerate() {
        let name = w.name.clone().unwrap_or_else(|| format!("w{}", i + 1));
        if specs.iter().any(|s: &WindowSpec| s.name == name) {
            return Err(bad_spec(format!("two windows are named {name}")));
        }
        if !(w.start_s.is_finite()
            && w.end_s.is_finite()
            && w.start_s >= 0.0
            && w.end_s >= w.start_s + 0.01
            && w.end_s <= MAX_DUR_S)
        {
            return Err(bad_spec(format!(
                "window {name}: {}..{} s: windows start at 0 or later, last at least 10 ms and end by {MAX_DUR_S} s",
                w.start_s, w.end_s
            )));
        }
        if w.end_s > perf.dur_s + 1e-9 {
            return Err(bad_spec(format!(
                "window {name} ends at {} s, after the performance ({} s)",
                w.end_s, perf.dur_s
            )));
        }
        let role = match w.role.as_deref() {
            None | Some("reward") => Role::Reward,
            Some("protect") => Role::Protect,
            Some(other) => {
                return Err(bad_spec(format!(
                    "window {name}: role '{other}' is not reward or protect"
                )));
            }
        };
        let weight = w.weight.unwrap_or(1.0);
        let bound = w.bound_db.unwrap_or(DEFAULT_BOUND_DB);
        let lbound = w.level_bound_db.unwrap_or(DEFAULT_LEVEL_BOUND_DB);
        let dbound = w.drown_bound_db.unwrap_or(DEFAULT_DROWN_BOUND_DB);
        if !(weight.is_finite()
            && weight > 0.0
            && bound >= 0.0
            && lbound >= 0.0
            && dbound.is_finite()
            && dbound >= 0.0)
        {
            return Err(bad_spec(format!(
                "window {name}: weight is above 0, bound_db, level_bound_db and drown_bound_db 0 or more"
            )));
        }
        let (focus, contour) = focus_of(spec.focus.as_ref(), w.focus.as_ref(), has_notes, &name)?;
        specs.push(WindowSpec {
            name,
            start_s: w.start_s,
            end_s: w.end_s,
            role,
            weight,
            bound_db: bound,
            level_bound_db: lbound,
            drown_bound_db: dbound,
            focus,
        });
        contours.push(contour);
    }
    let plan: Vec<(WindowSpec, Vec<Voice>)> = specs
        .iter()
        .zip(&contours)
        .map(|(s, c)| {
            let tail = s.focus.partials.map_or(DEFAULT_TAIL_S, |p| p.tail_s);
            let voices = match c {
                Some(points) => vec![contour_voice(points)],
                None => perf_voices(&perf, tail),
            };
            (s.clone(), voices)
        })
        .collect();
    let pitch_from = if contours.iter().any(Option::is_some) {
        "contour"
    } else {
        "performance"
    };
    // The reference.
    let reference = match (&c.reference, &spec.reference) {
        (Some(p), _) => Some(p.clone()),
        (None, Some(p)) => Some(resolve(&base, p)),
        (None, None) => None,
    };
    let reference = match reference {
        Some(p) => {
            let (patch, n) = patchio::load(&p)?;
            notes.extend(n);
            Some((patchio::show(&p), patch))
        }
        None => None,
    };
    // The windows, on the reference's partials where they are not harmonics (lane JDT).
    let (windows, placed) = place(&plan, reference.as_ref().map(|(_, p)| p));
    notes.extend(placed);
    for w in &windows {
        if w.follows_partials() && !w.has_cells() {
            notes.push(format!(
                "window {}: no played note sounds in it, so it has no partials to follow; give it a band focus",
                w.spec.name
            ));
        }
    }
    // The target.
    let target_path = match (&c.target, &spec.target) {
        (Some(p), _) => p.clone(),
        (None, Some(p)) => resolve(&base, p),
        (None, None) => {
            return Err(error::usage(
                "target_required",
                "a phrase is judged against a target sound",
                "give \"target\" in the spec or --target (WAV, AIFF, FLAC, Ogg Vorbis or MP3)",
            ));
        }
    };
    let offset = c.offset.or(spec.target_offset_s).unwrap_or(0.0);
    if !(offset.is_finite() && offset >= 0.0) {
        return Err(bad_spec(format!(
            "target offset {offset}: performance time 0 sits at 0 s or later in the target"
        )));
    }
    let signal = spec
        .target_signal
        .clone()
        .unwrap_or_else(|| "mix".to_owned());
    if !["mix", "track", "synth", "reference"].contains(&signal.as_str()) {
        return Err(bad_spec(format!(
            "target_signal '{signal}' is not mix, track, synth or reference"
        )));
    }
    let end_s = specs.iter().map(|s| s.end_s).fold(0.0, f64::max);
    let (target, decoded) = read_target(&target_path, offset, end_s)?;
    let fx_after: Vec<String> = spec
        .target_fx_after
        .iter()
        .flatten()
        .map(|x| x.trim().to_owned())
        .filter(|x| !x.is_empty())
        .collect();
    if !fx_after.is_empty() {
        notes.push(format!(
            "the target went through {} after the instrument (the spec says so): no patch render has it, so a distance includes what it adds; compare candidates with each other",
            fx_after.join(", ")
        ));
    }
    // The reference's tuning joins it where the reference is known (`sides`: refine's start when the spec has none).
    let knowledge = Knowledge {
        reference: None,
        alone: signal == "track" || signal == "synth",
        fx_after: fx_after.clone(),
    };
    let target_out = PhraseTargetOut {
        file: patchio::show(&target_path),
        offset_s: offset,
        signal,
        decoded,
        fx_after,
    };
    let perf_out = PhrasePerfOut {
        source: perf_source,
        notes: perf.notes.len(),
        dur_s: perf.dur_s,
        pitch_from: pitch_from.to_owned(),
    };
    Ok(Loaded {
        target_out,
        target,
        perf,
        perf_out,
        perf_arg,
        bpm,
        seed,
        reference,
        windows,
        plan,
        knowledge,
        notes,
    })
}

/// The windows laid out against `reference`'s partials (lane JDT): a partial focus follows them where the harmonics
/// would miss them; and a note per window that follows them, or keeps the harmonics though the reference is not
/// harmonic there.
fn place(
    plan: &[(WindowSpec, Vec<Voice>)],
    reference: Option<&Patch>,
) -> (Vec<Window>, Vec<String>) {
    let model = reference.map(|p| Model::of(p, &Tuning::of(p)));
    let windows: Vec<Window> = plan
        .iter()
        .flat_map(|(s, voices)| {
            judge::prepare_with(std::slice::from_ref(s), voices, model.as_ref())
        })
        .collect();
    let mut notes = Vec::new();
    for w in &windows {
        if let Some(m) = w.model_words() {
            notes.push(format!(
                "window {}: the reference is not harmonic there, so the partial focus follows its partials: {m}",
                w.spec.name
            ));
        } else if let Some(why) = w.focus_warning() {
            notes.push(format!(
                "window {}: the partial focus follows the harmonics while the reference is not harmonic there ({why}): its partials off the harmonics are not scored",
                w.spec.name
            ));
        }
    }
    (windows, notes)
}

/// A note when `patch`'s pitch comes from voice effects alone (noise into a `string`): it is pitched, and the notes
/// guard reads their tuning.
fn pitch_source_note(shown: &str, patch: &Patch) -> Option<String> {
    let t = Tuning::of(patch);
    let by = t.pitched_by_effects();
    if by.is_empty() {
        return None;
    }
    let from = if t.unpitched().is_empty() {
        String::new()
    } else {
        format!(" ({} has none of its own)", t.unpitched().join(" and "))
    };
    let rows: Vec<String> = by
        .iter()
        .map(|id| {
            let row = patch
                .modules()
                .find(|(_, m)| m.id.as_str() == id)
                .and_then(|(_, m)| facts::of(m.kind).map(|f| (m.kind, f)));
            match row {
                Some((kind, f)) => {
                    format!("{id} (`{}`, a {}: {})", kind.key(), f.role.name(), f.words)
                }
                None => id.clone(),
            }
        })
        .collect();
    Some(format!(
        "{shown} is pitched by its voice effects: {}{from}; the notes guard reads their semi and keytrack",
        rows.join("; ")
    ))
}

/// With a reference whose partials a window follows (a model), a note when `patch` changes its partial set (a
/// ratio, a level, `structure`, `stiffness`): the bands stay on the reference's partials, so what it moved reads as
/// missing and extra there.
fn moved_partials_note(l: &Loaded, patch: &Patch, shown: &str) -> Option<String> {
    let (_, r) = l.reference.as_ref()?;
    if !l.windows.iter().any(|w| w.model_words().is_some()) {
        return None;
    }
    let d = facts::set_differences(patch, r);
    (!d.is_empty()).then(|| {
        let more = if d.len() > 6 {
            format!(" and {} more", d.len() - 6)
        } else {
            String::new()
        };
        format!(
            "{shown} moves partials the focus follows on the reference ({}{more}): the bands stay on the reference's, so what moved reads as missing and extra there",
            d[..d.len().min(6)].join(", ")
        )
    })
}

/// Without a reference, a note when `patch` is not harmonic in a partial-focus window: the focus follows the
/// harmonics, and a reference would place it on the patch's partials.
fn unplaced_note(l: &Loaded, patch: &Patch, shown: &str) -> Option<String> {
    if l.reference.is_some() {
        return None;
    }
    let m = Model::of(patch, &Tuning::of(patch));
    let off: Vec<&str> = l
        .windows
        .iter()
        .filter(|w| {
            w.spec
                .focus
                .partials
                .is_some_and(|p| m.placement(&p) != judge::model::Placement::Harmonic)
        })
        .map(|w| w.spec.name.as_str())
        .collect();
    (!off.is_empty()).then(|| {
        format!(
            "{shown} is not harmonic in window {} ({}), and with no reference the partial focus follows the harmonics; give it as --reference to place the bands on its partials",
            off.join(", "),
            m.words()
        )
    })
}

/// The target at 48 kHz from performance time 0 to `end_s`, and how it was read.
fn read_target(path: &Path, offset: f64, end_s: f64) -> Result<(Stereo, String), CliError> {
    let shown = patchio::show(path);
    let d = decode::decode_path_up_to(path, &|| false, offset + end_s + 1.0)
        .map_err(|e| super::audition::from_decode(path, &e))?;
    let rate = d.sample_rate;
    let len_s = d.frames() as f64 / f64::from(rate);
    if len_s + 1e-6 < offset + end_s {
        return Err(error::invalid(
            "past_the_end",
            format!(
                "{shown} is {len_s:.2} s long; the last window ends at {:.2} s into it",
                offset + end_s
            ),
            "check target_offset_s and the windows' times (performance seconds from the offset)",
        )
        .in_file(&shown));
    }
    let ch = usize::from(d.channels).max(1);
    let chans: Vec<Vec<f64>> = (0..ch.min(2))
        .map(|c| {
            d.interleaved
                .iter()
                .skip(c)
                .step_by(ch)
                .map(|v| f64::from(*v))
                .collect()
        })
        .collect();
    let frames = judge::frame_of(end_s) + 1;
    let at48 = |x: &[f64]| -> Vec<f32> {
        if rate == judge::RATE {
            let s0 = judge::frame_of(offset);
            (0..frames)
                .map(|m| x.get(s0 + m).copied().unwrap_or(0.0) as f32)
                .collect()
        } else {
            // From the sample at or before the offset; the sub-sample rest is taken in whole samples at 48 kHz.
            let s0 = (offset * f64::from(rate)).floor() as usize;
            let rest = offset - s0 as f64 / f64::from(rate);
            let skip = judge::frame_of(rest);
            let tail = x.get(s0..).unwrap_or(&[]);
            listen::resample::resample(tail, rate, judge::RATE, frames + skip)
                .into_iter()
                .skip(skip)
                .map(|v| v as f32)
                .collect()
        }
    };
    let left = at48(&chans[0]);
    let right = if chans.len() > 1 {
        at48(&chans[1])
    } else {
        left.clone()
    };
    Ok((Stereo { left, right }, d.describe()))
}

// ---------------------------------------------------------------------------------------------------------------
// Rendering and judging
// ---------------------------------------------------------------------------------------------------------------

/// The performance cut at the last window's end (a render is causal: the same samples up to there).
fn cut_perf(l: &Loaded) -> Perf {
    let end = l.windows.iter().map(|w| w.spec.end_s).fold(0.0, f64::max);
    let mut p = l.perf.clone();
    p.dur_s = end.min(p.dur_s);
    p
}

fn render(l: &Loaded, ev: &Evaluator, patch: &Patch) -> Result<Stereo, CliError> {
    let r = ev.render(patch, l.seed)?;
    Ok(Stereo {
        left: r.left,
        right: r.right,
    })
}

/// What every candidate is compared with: per window, the target (reward) or the reference's render (protect), and
/// the reference's own readings for the guards.
struct Sides {
    against: Vec<Against>,
    reference: Option<(Stereo, Vec<Reading>)>,
    /// The reference's tuning: what a candidate's notes are compared with before any estimate.
    ref_tuning: Option<Tuning>,
    /// The performance's notes, `(on, off)` in seconds (an unknown note-off: the performance's end): what a voice
    /// that plays too few notes at once drops (lane FXJ).
    held: Vec<(f64, f64)>,
}

fn sides(l: &Loaded, ev: &Evaluator, reference: Option<&Patch>) -> Result<Sides, CliError> {
    let ref_audio = reference.map(|p| render(l, ev, p)).transpose()?;
    let protect = l.windows.iter().any(|w| w.spec.role == Role::Protect);
    if protect && ref_audio.is_none() {
        return Err(error::usage(
            "reference_required",
            "a protect window keeps the current patch's sound, and no reference patch was given",
            "give \"reference\" in the spec or --reference (refine uses its start patch)",
        ));
    }
    let ref_tuning = reference.map(Tuning::of);
    let knowledge = Knowledge {
        reference: ref_tuning.clone(),
        ..l.knowledge.clone()
    };
    let against: Vec<Against> = l
        .windows
        .par_iter()
        .map(|w| match w.spec.role {
            Role::Reward => {
                let r = ref_audio.as_ref().map(|a| w.samples(a));
                judge::against(
                    w,
                    &w.samples(&l.target),
                    Read::Rich {
                        knowledge: &knowledge,
                        reference: r.as_deref(),
                    },
                )
            }
            Role::Protect => {
                let r = ref_audio
                    .as_ref()
                    .unwrap_or_else(|| unreachable!("checked above"));
                judge::against(w, &w.samples(r), Read::Plain)
            }
        })
        .collect();
    nothing_to_score(l, &against)?;
    let reference = ref_audio.map(|audio| {
        let readings = readings(l, &against, &audio);
        (audio, readings)
    });
    let held = l
        .perf
        .notes
        .iter()
        .map(|n| (n.on_s, n.off_s.unwrap_or(l.perf.dur_s).max(n.on_s)))
        .collect();
    Ok(Sides {
        against,
        reference,
        ref_tuning,
        held,
    })
}

/// Lane FXJ (rv3 F4): when no reward window has anything to score in the target, every candidate, a silent one too,
/// would score 0 and be `ok`: an error instead, naming each window and what its focus read.
fn nothing_to_score(l: &Loaded, against: &[Against]) -> Result<(), CliError> {
    let rewards: Vec<(&Window, &Against)> = l
        .windows
        .iter()
        .zip(against)
        .filter(|(w, _)| w.spec.role == Role::Reward)
        .collect();
    if rewards.is_empty() || rewards.iter().any(|(_, a)| a.scorable()) {
        return Ok(());
    }
    let what: Vec<String> = rewards
        .iter()
        .map(|(w, a)| {
            format!(
                "{} ({}): {}",
                w.spec.name,
                focus_line(w),
                if a.scored_cells == 0 {
                    format!(
                        "none of its {} cells could be scored ({} masked, {} shared with another family)",
                        a.cells, a.masked, a.ambiguous
                    )
                } else {
                    "the target is silent there".to_owned()
                }
            )
        })
        .collect();
    Err(error::invalid(
        "nothing_to_score",
        format!(
            "no reward window has anything of the target to score, so every patch would score 0 and pass: {}",
            what.join("; ")
        ),
        "check target_offset_s (performance time 0 sits that far into the target), that the target plays in the windows, the focus band, and the channel (a mono target, or one with L = R, has no side)",
    ))
}

/// What a candidate's own patch says about its notes against the reference's (lane JDG): kept when its tuning is
/// the reference's (or, without one, it plays the notes as written), else the estimate decides, with what differs.
fn notes_of(s: &Sides, patch: &Patch) -> (Notes, Vec<(f64, f64)>) {
    let t = Tuning::of(patch);
    // Lane FXJ (rv3 F5): a voice that plays too few notes at once drops some of the performance's notes, unless the
    // reference drops the same ones.
    let (cap, voice) = t.voices();
    let dropped = tuning::dropped(cap, &s.held);
    let theirs = s
        .ref_tuning
        .as_ref()
        .map(|r| (r.voices(), tuning::dropped(r.voices().0, &s.held)));
    let drops = if dropped.is_empty() || theirs.as_ref().is_some_and(|(_, d)| *d == dropped) {
        Vec::new()
    } else {
        dropped
    };
    let voice_words = (!drops.is_empty()).then(|| {
        let first = drops.iter().map(|d| d.0).fold(f64::INFINITY, f64::min);
        let what = format!(
            "{} of the performance's notes cut by a later one within their first half, the first at {} s",
            drops.len(),
            crate::out::round4(first)
        );
        match &theirs {
            Some(((_, rv), rd)) if rd.is_empty() => format!("{rv} -> {voice}: it drops {what}"),
            Some(((_, rv), rd)) => format!(
                "{rv} -> {voice}: it drops {what} (the reference drops {})",
                rd.len()
            ),
            None => format!("{voice} drops {what}"),
        }
    });
    // Lane FXJ (rv3 F1): when its own parameters size the move exactly, that size decides (the estimate cannot see an
    // octave up); otherwise the estimate.
    let pitch = match &s.ref_tuning {
        Some(r) => {
            let differs = t.differences(r);
            (!differs.is_empty()).then(|| {
                let exact = t.exact_move(r);
                (differs, exact)
            })
        }
        None if t.plays_the_notes() => None,
        None => Some((
            vec![format!(
                "no reference, and its own tuning does not play the notes as written: {}",
                t.why_not_as_written().join("; ")
            )],
            t.exact_from_the_notes(),
        )),
    };
    let notes = match (pitch, voice_words) {
        (None, None) => Notes::Kept,
        (None, Some(v)) => Notes::Estimate {
            differs: vec![if s.ref_tuning.is_some() {
                v
            } else {
                format!("no reference, and its voice does not play the notes as written: {v}")
            }],
        },
        (Some((mut differs, exact)), v) => {
            if let Some(v) = v {
                differs.insert(0, v);
            }
            match exact {
                Some(cents) => Notes::Exact { differs, cents },
                None => Notes::Estimate { differs },
            }
        }
    };
    (notes, drops)
}

/// Render `patch` over the phrase and judge it.
fn judge_patch(
    l: &Loaded,
    s: &Sides,
    ev: &Evaluator,
    patch: &Patch,
) -> Result<Judgement, CliError> {
    let audio = render(l, ev, patch)?;
    let (notes, dropped) = notes_of(s, patch);
    Ok(judgement(l, s, &audio, notes, &dropped))
}

fn readings(l: &Loaded, against: &[Against], audio: &Stereo) -> Vec<Reading> {
    l.windows
        .iter()
        .zip(against)
        .map(|(w, a)| judge::read(w, a, &w.samples(audio)))
        .collect()
}

fn judgement(
    l: &Loaded,
    s: &Sides,
    audio: &Stereo,
    notes: Notes,
    dropped: &[(f64, f64)],
) -> Judgement {
    let r = readings(l, &s.against, audio);
    judge::verdict_dropping(
        &l.windows,
        r,
        s.reference.as_ref().map(|(_, r)| r.as_slice()),
        notes,
        dropped,
    )
}

// ---------------------------------------------------------------------------------------------------------------
// Output pieces
// ---------------------------------------------------------------------------------------------------------------

fn flag_names(flags: &[Flag]) -> Vec<String> {
    flags.iter().map(|f| f.name().to_owned()).collect()
}

fn score_out(j: &Judgement) -> PhraseScoreOut {
    let (notes, notes_cents, tuning_differs) = match &j.notes {
        Notes::Kept => ("kept", None, Vec::new()),
        Notes::Exact { differs, cents } => ("exact", Some(*cents), differs.clone()),
        Notes::Estimate { differs } => ("estimate", None, differs.clone()),
    };
    PhraseScoreOut {
        score: j.score,
        reward: j.reward,
        penalty: j.penalty,
        guard_penalty: j.guard_penalty,
        objective: objective_of(j),
        verdict: j.verdict.name().to_owned(),
        flags: flag_names(&j.flags),
        notes: notes.to_owned(),
        notes_cents,
        tuning_differs,
    }
}

fn focus_out(w: &Window) -> PhraseFocusOut {
    let f = &w.spec.focus;
    PhraseFocusOut {
        kind: if f.partials.is_some() {
            "partials"
        } else {
            "band"
        }
        .to_owned(),
        band: [f.lo_hz, f.hi_hz],
        channel: f.channel.name().to_owned(),
        width_cents: f.partials.map(|p| p.width_cents),
        max_harmonic: f.partials.map(|p| p.max_harmonic),
        transpose_st: f.partials.map(|p| p.transpose_st),
        tail_s: f.partials.map(|p| p.tail_s),
        model: w.model_words(),
        fft: w.fft_len(),
        metric: w.metric().to_owned(),
    }
}

fn focus_line(w: &Window) -> String {
    let f = &w.spec.focus;
    let mut line = format!(
        "{} {}-{} Hz {}",
        if f.partials.is_some() {
            "partials"
        } else {
            "band"
        },
        crate::out::round4(f.lo_hz),
        crate::out::round4(f.hi_hz),
        f.channel.name()
    );
    if let Some(m) = w.model_words() {
        let _ = write!(line, " on the reference's partials ({m})");
    }
    line
}

/// Quote an argument for a POSIX shell when it needs it.
fn sh(arg: &str) -> String {
    if !arg.is_empty()
        && arg
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:@=,+".contains(c))
    {
        arg.to_owned()
    } else {
        format!("'{}'", arg.replace('\'', r"'\''"))
    }
}

/// The `enth audition` command for a window's target (or reference) beside the patch, in the focus's band and channel.
fn audition_cmd(l: &Loaded, w: &Window, patch: &str, protect_ref: Option<&str>) -> String {
    let s = &w.spec;
    let dur = s.end_s - s.start_s;
    let first = match protect_ref {
        Some(r) => format!("{r}@{}", crate::out::round4(s.start_s)),
        None => format!(
            "{}@{}",
            l.target_out.file,
            crate::out::round4(l.target_out.offset_s + s.start_s)
        ),
    };
    let mut cmd = format!(
        "enth audition {} {} --perf {} --dur {} --labels {}",
        sh(&first),
        sh(&format!("{patch}@{}", crate::out::round4(s.start_s))),
        sh(&l.perf_arg),
        crate::out::round4(dur),
        if protect_ref.is_some() {
            "reference,patch"
        } else {
            "target,patch"
        }
    );
    if protect_ref.is_none() {
        let _ = write!(cmd, " --signals {},-", l.target_out.signal);
    }
    let _ = write!(
        cmd,
        " --band {}-{}",
        crate::out::round4(s.focus.lo_hz),
        crate::out::round4(s.focus.hi_hz)
    );
    if s.focus.channel == Channel::Side {
        cmd.push_str(" --side");
    }
    cmd.push_str(" --out clips");
    cmd
}

fn window_out(
    l: &Loaded,
    w: &Window,
    a: &Against,
    v: &judge::WindowVerdict,
    rf: Option<&Reading>,
    patch: &str,
    full: bool,
) -> PhraseWindowOut {
    let r = &v.reading;
    let reward = w.spec.role == Role::Reward;
    let protect_ref = l.reference.as_ref().map(|(n, _)| n.as_str());
    let detail = full.then(|| WindowDetailOut {
        focus: focus_out(w),
        frames: w.frames(),
        cells: a.cells,
        scored: a.scored_cells,
        ambiguous: a.ambiguous,
        masked: a.masked,
        evidence: a.evidence.as_ref().map(|e| EvidenceOut {
            grade: e.grade.name().to_owned(),
            on_share: e.on_share,
            coverage: e.coverage,
            supported: e.supported,
            contrast_db: e.contrast_db,
            offset_cents: e.offset_cents,
        }),
        other: a.other.as_ref().map(|o| OtherOut {
            dominates: o.dominates,
            off_share: o.off_share,
            family: o.family.as_ref().map(|f| FamilyOut {
                f0_hz: f.f0_hz,
                share: f.share,
                frames: f.frames,
                shared_partials: f.shared_cells,
                follows_under: f.follows,
            }),
            own: o.own.as_ref().map(|x| OwnOut {
                f0_hz: x.f0_hz,
                share: x.share,
                frames: x.frames,
                under: x.under,
                why: x.why.clone(),
                made_after: x.made_after,
            }),
            processing: o.processing,
        }),
        guards: GuardsOut {
            level_db: r.level_db,
            reference_level_db: if reward {
                rf.and_then(|x| x.level_db)
            } else {
                None
            },
            drown_db: r.drown_db,
            pitch_offset_cents: r.pitch.map(|p| p.offset_cents),
            sub_octave: r.pitch.map(|p| p.sub_octave),
            octave_up: r.pitch.map(|p| p.octave_up),
            reference_pitch_offset_cents: rf.and_then(|x| x.pitch).map(|p| p.offset_cents),
        },
        missing: r.missing.iter().map(collision_out).collect(),
        extra: r.extra.iter().map(collision_out).collect(),
        audition: audition_cmd(l, w, patch, if reward { None } else { protect_ref }),
    });
    PhraseWindowOut {
        name: w.spec.name.clone(),
        role: w.spec.role.name().to_owned(),
        start_s: w.spec.start_s,
        end_s: w.spec.end_s,
        distance: r.distance,
        reference_distance: if reward {
            rf.and_then(|x| x.distance)
        } else {
            None
        },
        level_db: r.level_db,
        evidence: a.evidence.as_ref().map(|e| e.words.clone()),
        another_source: a.other.as_ref().map(|o| o.dominates),
        other_source: a.other.as_ref().and_then(|o| o.words.clone()),
        shared: (reward && w.follows_partials())
            .then(|| a.ambiguous as f64 / a.cells.max(1) as f64),
        processing: (reward && w.follows_partials())
            .then(|| a.other.as_ref().is_some_and(|o| o.processing)),
        flags: flag_names(&v.flags),
        protect: (w.spec.role == Role::Protect).then(|| protect_out(w, v)),
        listen: None,
        detail,
    }
}

fn protect_out(w: &Window, v: &judge::WindowVerdict) -> ProtectOut {
    ProtectOut {
        bound_db: w.spec.bound_db,
        level_bound_db: w.spec.level_bound_db,
        drown_bound_db: w.spec.drown_bound_db,
        ok: v.protect_ok,
        penalty: v.penalty,
    }
}

fn collision_out(c: &judge::Collision) -> CollisionOut {
    CollisionOut {
        what: c.what.clone(),
        hz: c.hz,
        target_db: c.target_db,
        patch_db: c.patch_db,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// judge
// ---------------------------------------------------------------------------------------------------------------

fn judge_cmd(a: &JudgeArgs, stdin: &str) -> Res {
    let l = load(&a.common, stdin)?;
    let (patch, pnotes) = patchio::load(&a.patch)?;
    let shown = patchio::show(&a.patch);
    let ev = Evaluator::new(
        &cut_perf(&l),
        l.seed,
        enth_analysis::descriptors::Want::CORE,
    )
    .with_tempo(l.bpm);
    let (s, audio, j) = game::with_workers(a.common.workers, || -> Result<_, CliError> {
        let s = sides(&l, &ev, l.reference.as_ref().map(|(_, p)| p))?;
        let audio = render(&l, &ev, &patch)?;
        let (notes, dropped) = notes_of(&s, &patch);
        let j = judgement(&l, &s, &audio, notes, &dropped);
        Ok((s, audio, j))
    })??;
    let mut notes = l.notes.clone();
    notes.extend(pnotes);
    notes.extend(pitch_source_note(&shown, &patch));
    notes.extend(unplaced_note(&l, &patch, &shown));
    notes.extend(moved_partials_note(&l, &patch, &shown));
    let ref_score = s
        .reference
        .as_ref()
        .map(|(ra, _)| score_out(&judgement(&l, &s, ra, Notes::Kept, &[])));
    let mut windows: Vec<PhraseWindowOut> = l
        .windows
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let rf = s.reference.as_ref().map(|(_, r)| &r[i]);
            window_out(
                &l,
                w,
                &s.against[i],
                &j.windows[i],
                rf,
                &shown,
                a.common.full,
            )
        })
        .collect();
    let listen_dir = match &a.listen {
        Some(dir) => {
            write_clips(&l, &s, &audio, &patch, &shown, dir, &mut windows)?;
            Some(patchio::show(dir))
        }
        None => None,
    };
    let out = PhraseJudgeOut {
        schema: ids::PHRASE_JUDGE.to_owned(),
        patch: shown,
        target: l.target_out.clone(),
        perf: l.perf_out.clone(),
        reference: l.reference.as_ref().map(|(n, _)| n.clone()),
        windows,
        overall: score_out(&j),
        reference_score: ref_score,
        listen: listen_dir,
        notes,
        hint: judge_hint(&j, a.listen.is_some(), a.common.full),
    };
    let mut reply = Reply::new(&out).text(judge_table(&out));
    for n in &out.notes {
        reply = reply.note(&format!("note: {n}"));
    }
    Ok(reply)
}

fn judge_hint(j: &Judgement, listened: bool, full: bool) -> String {
    let mut s = match j.verdict {
        Verdict::Rejected => "a guard rejects this patch (`flags` per window says which): fix that first".to_owned(),
        Verdict::Flagged => "a guard flags this patch: read `flags` before trusting its distance".to_owned(),
        Verdict::Ok => "lower distances are closer in the focus; compare patches with `enth phrase rank`, or let `enth phrase refine` search".to_owned(),
    };
    if !full {
        s.push_str("; `--full` adds the numbers (evidence, families, collisions, guards) and the audition command per window");
    }
    if !listened {
        s.push_str("; `--listen DIR` writes clips of each window's focus to hear");
    }
    s
}

fn judge_table(o: &PhraseJudgeOut) -> String {
    let mut s = format!(
        "phrase judge {} against {} ({})\n",
        o.patch, o.target.file, o.target.signal
    );
    for w in &o.windows {
        let _ = writeln!(
            s,
            "  {} [{}] {}-{} s: distance {}{}{}",
            w.name,
            w.role,
            crate::out::round4(w.start_s),
            crate::out::round4(w.end_s),
            w.distance.map_or_else(
                || "-".to_owned(),
                |d| format!("{} dB", crate::out::round4(d))
            ),
            w.reference_distance.map_or_else(String::new, |d| format!(
                " (reference {} dB)",
                crate::out::round4(d)
            )),
            if w.flags.is_empty() {
                String::new()
            } else {
                format!(", flags: {}", w.flags.join(", "))
            }
        );
        if let Some(e) = &w.evidence {
            let _ = writeln!(s, "    {e}");
        }
        if let Some(t) = &w.other_source {
            let _ = writeln!(s, "    {t}");
        }
    }
    let _ = writeln!(
        s,
        "  score {} ({}{}){}",
        crate::out::round4(o.overall.score),
        o.overall.verdict,
        if o.overall.flags.is_empty() {
            String::new()
        } else {
            format!(": {}", o.overall.flags.join(", "))
        },
        if o.overall.guard_penalty > 0.0 {
            format!(
                "; refine's objective {} (the guards add {})",
                crate::out::round4(o.overall.objective),
                crate::out::round4(o.overall.guard_penalty)
            )
        } else {
            String::new()
        }
    );
    let _ = writeln!(s, "{}", o.hint);
    s
}

/// The ear zoom: per window, the target (or reference) as it is, through the focus, and the patch through the focus.
fn write_clips(
    l: &Loaded,
    s: &Sides,
    audio: &Stereo,
    patch: &Patch,
    shown: &str,
    dir: &Path,
    windows: &mut [PhraseWindowOut],
) -> Result<(), CliError> {
    std::fs::create_dir_all(dir).map_err(|e| error::write_failed(&patchio::show(dir), &e))?;
    let played = cut_perf(l).played(l.bpm, l.seed).to_file();
    let render_out = RenderSettingsOut {
        sample_rate: judge::RATE,
        seed: l.seed,
        bpm: l.bpm,
        engine: enth_patch::file::ENGINE_VERSION.to_owned(),
    };
    for (i, (w, out)) in l.windows.iter().zip(windows.iter_mut()).enumerate() {
        let protect = w.spec.role == Role::Protect;
        let base: &Stereo = if protect {
            &s.reference
                .as_ref()
                .unwrap_or_else(|| unreachable!("a protect window has a reference"))
                .0
        } else {
            &l.target
        };
        let x_base = w.samples(base);
        let x_patch = w.samples(audio);
        let focus_base = zoom::focused(w, &x_base);
        let focus_patch = zoom::focused(w, &x_patch);
        let base_source = if protect {
            let (name, rp) = l
                .reference
                .as_ref()
                .unwrap_or_else(|| unreachable!("a protect window has a reference"));
            crate::schema::ClipSourceOut {
                kind: "patch".to_owned(),
                signal: "synth".to_owned(),
                file: Some(name.clone()),
                patch_hash: Some(canon::exact_hash(rp).to_hex()),
                perf: Some(played.clone()),
                render: Some(render_out.clone()),
                ..empty_source()
            }
        } else {
            crate::schema::ClipSourceOut {
                kind: "audio".to_owned(),
                signal: l.target_out.signal.clone(),
                file: Some(l.target_out.file.clone()),
                decoded: Some(l.target_out.decoded.clone()),
                ..empty_source()
            }
        };
        let patch_source = crate::schema::ClipSourceOut {
            kind: "patch".to_owned(),
            signal: "synth".to_owned(),
            file: Some(shown.to_owned()),
            patch_hash: Some(canon::exact_hash(patch).to_hex()),
            perf: Some(played.clone()),
            render: Some(render_out.clone()),
            ..empty_source()
        };
        let who = if protect { "reference" } else { "target" };
        let one = |label: String, source: crate::schema::ClipSourceOut, x: Vec<f32>| Prepared {
            label: label.clone(),
            source,
            audio: listen::Source {
                label,
                channels: vec![x],
                rate: judge::RATE,
                start: 0,
                cut_in: w.spec.start_s > 0.0,
            },
            start_s: w.spec.start_s,
        };
        let prepared = vec![
            one(who.to_owned(), base_source.clone(), x_base),
            one(format!("{who} focus"), base_source, focus_base),
            one("patch focus".to_owned(), patch_source, focus_patch),
        ];
        let sub = dir.join(format!("{:02}-{}", i + 1, slug(&w.spec.name)));
        let settings = Settings {
            rate: listen::DEFAULT_RATE,
            window_s: w.spec.end_s - w.spec.start_s,
            view: View::Mid,
            band: None,
            matched: true,
            extra_db: 0.0,
            gap_s: None,
        };
        let what = if w.follows_partials() {
            "the partials of the played notes (a short-time mask)"
        } else {
            "the band (2 cascaded 2-pole Butterworth sections per edge)"
        };
        let made = deliver(
            prepared,
            &settings,
            Some(&sub),
            false,
            vec![format!(
                "window {} ({} {}-{} s, {} channel): clips 2 and 3 are heard through {what}, {}-{} Hz",
                w.spec.name,
                w.spec.role.name(),
                crate::out::round4(w.spec.start_s),
                crate::out::round4(w.spec.end_s),
                w.spec.focus.channel.name(),
                crate::out::round4(w.spec.focus.lo_hz),
                crate::out::round4(w.spec.focus.hi_hz)
            )],
            false,
        )?;
        out.listen = Some(WindowListenOut {
            dir: patchio::show(&sub),
            files: made.clips.iter().filter_map(|c| c.file.clone()).collect(),
        });
    }
    Ok(())
}

fn slug(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let s = s.trim_matches('-').to_owned();
    if s.is_empty() { "window".to_owned() } else { s }
}

// ---------------------------------------------------------------------------------------------------------------
// rank
// ---------------------------------------------------------------------------------------------------------------

fn rank_cmd(a: &RankArgs, stdin: &str) -> Res {
    if a.patches.len() > MAX_CANDIDATES {
        return Err(error::usage(
            "too_many_candidates",
            format!(
                "{} candidates: rank takes at most {MAX_CANDIDATES}",
                a.patches.len()
            ),
            "rank the most promising, or rank in groups",
        ));
    }
    let l = load(&a.common, stdin)?;
    let mut notes = l.notes.clone();
    let mut patches = Vec::with_capacity(a.patches.len());
    for p in &a.patches {
        let (patch, n) = patchio::load(p)?;
        notes.extend(n);
        let shown = patchio::show(p);
        notes.extend(pitch_source_note(&shown, &patch));
        notes.extend(unplaced_note(&l, &patch, &shown));
        notes.extend(moved_partials_note(&l, &patch, &shown));
        patches.push((shown, patch));
    }
    let ev = Evaluator::new(
        &cut_perf(&l),
        l.seed,
        enth_analysis::descriptors::Want::CORE,
    )
    .with_tempo(l.bpm);
    let (s, judged) = game::with_workers(a.common.workers, || -> Result<_, CliError> {
        let s = sides(&l, &ev, l.reference.as_ref().map(|(_, p)| p))?;
        let judged = patches
            .par_iter()
            .map(|(_, p)| judge_patch(&l, &s, &ev, p))
            .collect::<Vec<_>>();
        Ok((s, judged))
    })??;
    let judged: Vec<Judgement> = judged.into_iter().collect::<Result<_, _>>()?;
    let ref_score = s.reference.as_ref().map(|(ra, _)| {
        let j = judgement(&l, &s, ra, Notes::Kept, &[]);
        (score_out(&j), j)
    });
    // Not rejected before rejected, then by score to 0.01 dB, a flagged one after an unflagged one of that score,
    // then by the exact score, then in the order given.
    let mut order: Vec<usize> = (0..patches.len()).collect();
    let centi = |j: &Judgement| (j.score * 100.0).round() as i64;
    order.sort_by(|x, y| {
        let (a, b) = (&judged[*x], &judged[*y]);
        (a.verdict == Verdict::Rejected)
            .cmp(&(b.verdict == Verdict::Rejected))
            .then(centi(a).cmp(&centi(b)))
            .then(a.verdict.cmp(&b.verdict))
            .then(a.score.total_cmp(&b.score))
            .then(x.cmp(y))
    });
    let winner = order.first().map(|i| &judged[*i]);
    let ranking: Vec<PhraseRankedOut> = order
        .iter()
        .enumerate()
        .map(|(r, i)| {
            let j = &judged[*i];
            PhraseRankedOut {
                rank: r + 1,
                patch: patches[*i].0.clone(),
                overall: score_out(j),
                distances: j.windows.iter().map(|v| v.reading.distance).collect(),
                loses: if r == 0 {
                    Vec::new()
                } else {
                    reasons(
                        &l,
                        j,
                        winner.unwrap_or(j),
                        &patches[order[0]].0,
                        ref_score.as_ref().map(|x| &x.1),
                    )
                },
                windows: a.common.full.then(|| {
                    l.windows
                        .iter()
                        .enumerate()
                        .map(|(wi, w)| {
                            let rf = s.reference.as_ref().map(|(_, r)| &r[wi]);
                            window_out(
                                &l,
                                w,
                                &s.against[wi],
                                &j.windows[wi],
                                rf,
                                &patches[*i].0,
                                true,
                            )
                        })
                        .collect()
                }),
            }
        })
        .collect();
    let best_per_window = l
        .windows
        .iter()
        .enumerate()
        .map(|(wi, w)| {
            let best = (0..patches.len())
                .filter(|i| !judged[*i].windows[wi].flags.iter().any(|f| f.rejects()))
                .filter_map(|i| judged[i].windows[wi].reading.distance.map(|d| (i, d)))
                .min_by(|x, y| x.1.total_cmp(&y.1).then(x.0.cmp(&y.0)));
            WindowBestOut {
                window: w.spec.name.clone(),
                patch: best.map(|(i, _)| patches[i].0.clone()),
                distance: best.map(|(_, d)| d),
            }
        })
        .collect();
    let heads = l
        .windows
        .iter()
        .zip(&s.against)
        .map(|(w, a)| PhraseWindowHeadOut {
            name: w.spec.name.clone(),
            role: w.spec.role.name().to_owned(),
            start_s: w.spec.start_s,
            end_s: w.spec.end_s,
            focus: focus_line(w),
            evidence: a.evidence.as_ref().map(|e| e.words.clone()),
            other_source: a.other.as_ref().and_then(|o| o.words.clone()),
        })
        .collect();
    if patches.len() == 1 {
        notes.push("one candidate: `enth phrase judge` gives it in more detail".to_owned());
    }
    let out = PhraseRankOut {
        schema: ids::PHRASE_RANK.to_owned(),
        target: l.target_out.clone(),
        perf: l.perf_out.clone(),
        reference: l.reference.as_ref().map(|(n, _)| n.clone()),
        windows: heads,
        reference_score: ref_score.map(|x| x.0),
        ranking,
        best_per_window,
        notes,
        hint: "the first is the best by the judge; `loses` says why each other ranks lower; `enth phrase judge <patch> --listen DIR` writes clips of the focus to hear".to_owned(),
    };
    let mut reply = Reply::new(&out).text(rank_table(&out));
    for n in &out.notes {
        reply = reply.note(&format!("note: {n}"));
    }
    Ok(reply)
}

/// Why `j` ranks under `best` (named `best_name`), in words.
fn reasons(
    l: &Loaded,
    j: &Judgement,
    best: &Judgement,
    best_name: &str,
    reference: Option<&Judgement>,
) -> Vec<String> {
    let r1 = crate::out::round4;
    let mut out = Vec::new();
    for (w, v) in l.windows.iter().zip(&j.windows) {
        let name = &w.spec.name;
        let rd = &v.reading;
        for f in &v.flags {
            let text = match f {
                Flag::NotesChanged
                    if !v.bounds.iter().any(|b| {
                        matches!(
                            b.kind,
                            judge::BoundKind::NotesCents | judge::BoundKind::NotesOctave
                        ) && b.broken()
                    }) =>
                {
                    // Lane FXJ (rv3 F5): only its voice dropped notes here.
                    format!(
                        "rejected: it drops notes the performance plays in {name} ({})",
                        match &j.notes {
                            judge::Notes::Exact { differs, .. }
                            | judge::Notes::Estimate { differs } => {
                                differs.first().cloned().unwrap_or_default()
                            }
                            judge::Notes::Kept => String::new(),
                        }
                    )
                }
                Flag::NotesChanged => match &j.notes {
                    judge::Notes::Exact { differs, cents } => format!(
                        "rejected: its notes moved in {name} (its own tuning moves every note {:+} cents{}{})",
                        r1(*cents),
                        if (cents.abs() / 1200.0).fract() < 1e-6 {
                            format!(
                                ", {} octave{} {}",
                                (cents.abs() / 1200.0).round(),
                                if (cents.abs() / 1200.0).round() == 1.0 {
                                    ""
                                } else {
                                    "s"
                                },
                                if *cents > 0.0 { "up" } else { "down" }
                            )
                        } else {
                            String::new()
                        },
                        if differs.is_empty() {
                            String::new()
                        } else {
                            format!(": {}", differs.join(", "))
                        }
                    ),
                    _ => format!(
                        "rejected: its notes moved in {name} (the partials sit {} cents from the performance{}{}{})",
                        rd.pitch.map_or(0.0, |p| r1(p.offset_cents)),
                        if rd.pitch.is_some_and(|p| p.sub_octave) {
                            ", with a sub-octave"
                        } else {
                            ""
                        },
                        if rd.pitch.is_some_and(|p| p.octave_up) {
                            ", an octave up (the notes' odd harmonics gone)"
                        } else {
                            ""
                        },
                        match &j.notes {
                            judge::Notes::Estimate { differs } if !differs.is_empty() => {
                                format!("; its tuning: {}", differs.join(", "))
                            }
                            _ => String::new(),
                        }
                    ),
                },
                Flag::Drowns if w.spec.role == Role::Protect => format!(
                    "rejected: it drowns what plays with it in protect window {name} ({} dB more between the partials than the reference, its partials level-matched; bound {} dB)",
                    rd.drown_db.map_or(0.0, r1),
                    r1(w.spec.drown_bound_db)
                ),
                Flag::Drowns => format!(
                    "rejected: it drowns what else plays in {name} (between the partials, {} dB against the target's other sources there, its partials level-matched)",
                    rd.drown_db.map_or(0.0, r1)
                ),
                Flag::ProtectBroken => format!(
                    "rejected: it leaves protect window {name} (distance {} dB, bound {} dB; level {} dB, bound {} dB)",
                    rd.distance.map_or(0.0, r1),
                    r1(w.spec.bound_db),
                    rd.level_db.map_or(0.0, r1),
                    r1(w.spec.level_bound_db)
                ),
                Flag::Silent => format!("rejected: it is silent in {name}'s focus"),
                Flag::Louder => format!(
                    "flagged: {} dB louder than the target's partials in {name}",
                    rd.level_db.map_or(0.0, r1)
                ),
                Flag::GainOnly => format!(
                    "flagged: the reference's sound in {name}, only at another level ({} dB)",
                    rd.level_db.map_or(0.0, r1)
                ),
            };
            out.push(text);
        }
    }
    out.dedup();
    let worse: Vec<String> = l
        .windows
        .iter()
        .zip(j.windows.iter().zip(&best.windows))
        .filter(|(w, _)| w.spec.role == Role::Reward)
        .filter_map(
            |(w, (a, b))| match (a.reading.distance, b.reading.distance) {
                (Some(x), Some(y)) if x > y + WORSE_DB => Some(format!(
                    "{} ({} dB against {} dB)",
                    w.spec.name,
                    r1(x),
                    r1(y)
                )),
                _ => None,
            },
        )
        .collect();
    if !worse.is_empty() {
        out.push(format!(
            "farther from the target than {best_name} in {}",
            worse.join(", ")
        ));
    }
    if j.penalty > best.penalty + 1e-9 {
        out.push(format!(
            "protect penalty {} against {}",
            r1(j.penalty),
            r1(best.penalty)
        ));
    }
    if let Some(rf) = reference
        && j.score >= rf.score - WORSE_DB
        && j.verdict != Verdict::Rejected
    {
        out.push(format!(
            "no better than the reference (score {} against {})",
            r1(j.score),
            r1(rf.score)
        ));
    }
    if out.is_empty() {
        out.push(format!(
            "score {} against {} for {best_name}",
            r1(j.score),
            r1(best.score)
        ));
    }
    out
}

fn rank_table(o: &PhraseRankOut) -> String {
    let mut s = format!(
        "phrase rank against {} ({})\n",
        o.target.file, o.target.signal
    );
    for r in &o.ranking {
        let _ = writeln!(
            s,
            "  {}. {} score {} ({})",
            r.rank,
            r.patch,
            crate::out::round4(r.overall.score),
            r.overall.verdict
        );
        for why in &r.loses {
            let _ = writeln!(s, "     {why}");
        }
    }
    for b in &o.best_per_window {
        let _ = writeln!(
            s,
            "  best in {}: {}",
            b.window,
            b.patch.as_deref().unwrap_or("-")
        );
    }
    let _ = writeln!(s, "{}", o.hint);
    s
}

// ---------------------------------------------------------------------------------------------------------------
// refine
// ---------------------------------------------------------------------------------------------------------------

/// The judge as the search's objective: one render of the phrase per candidate, on the pool, by index.
struct PhraseObjective<'a> {
    l: &'a Loaded,
    s: &'a Sides,
    ev: &'a Evaluator,
    /// How the guards count (lane GFT): `penalty` ranks by [`objective_of`]; `constraints` by [`reward_of`], with
    /// the guards as [`Evaluation::components`].
    bounds: Bounds,
}

impl PhraseObjective<'_> {
    fn one(&self, patch: &Patch) -> f64 {
        match judge_patch(self.l, self.s, self.ev, patch) {
            Ok(j) => match self.bounds {
                Bounds::Penalty => objective_of(&j),
                Bounds::Constraints => reward_of(&j),
            },
            Err(_) => FAILED,
        }
    }

    fn evaluation(&self, patch: &Patch) -> Evaluation {
        match judge_patch(self.l, self.s, self.ev, patch) {
            Ok(j) => Evaluation {
                distance: reward_of(&j),
                components: judge::constraint_components(&self.l.windows, &j),
            },
            Err(_) => Evaluation {
                distance: FAILED,
                components: Vec::new(),
            },
        }
    }
}

fn objective_of(j: &Judgement) -> f64 {
    let v = j.score + j.guard_penalty;
    if v.is_finite() { v } else { FAILED }
}

/// The reward distance alone (lane GFT, `--bounds constraints`): the weighted mean of the reward windows, 0 when
/// none could be scored. Within every bound it is [`objective_of`] (the protect penalty and the guards are 0 there).
fn reward_of(j: &Judgement) -> f64 {
    let v = j.reward.unwrap_or(0.0);
    if v.is_finite() { v } else { FAILED }
}

/// The judge's rejecting guards as the search's constraints, in [`judge::constraint_components`]' layout.
fn constraints_of(windows: &[Window]) -> Vec<Constraint> {
    judge::constraint_limits(windows)
        .into_iter()
        .enumerate()
        .map(|(i, upper)| Constraint::at_most(i, upper))
        .collect()
}

impl Objective for PhraseObjective<'_> {
    fn distances(&mut self, candidates: &[Patch]) -> Vec<f64> {
        candidates.par_iter().map(|p| self.one(p)).collect()
    }

    fn evaluate(&mut self, candidates: &[Patch]) -> Vec<Evaluation> {
        candidates.par_iter().map(|p| self.evaluation(p)).collect()
    }
}

/// `--macro`'s macros (lane GFT): a number (`2`, `macro2`) or a name; refused when the performance moves one before
/// the last window ends.
fn refine_macros(a: &RefineArgs, l: &Loaded, start: &Patch) -> Result<Vec<MacroIndex>, CliError> {
    let end = l.windows.iter().map(|w| w.spec.end_s).fold(0.0, f64::max);
    let mut out: Vec<MacroIndex> = Vec::new();
    for t in a.macros.iter().map(|t| t.trim()).filter(|t| !t.is_empty()) {
        let lower = t.to_ascii_lowercase();
        let number = lower.strip_prefix("macro").unwrap_or(&lower);
        let index = match number.parse::<usize>() {
            Ok(n) => MacroIndex::from_one_based(n),
            Err(_) => start
                .macros
                .iter()
                .position(|m| m.name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(t)))
                .and_then(MacroIndex::new),
        };
        let Some(index) = index else {
            let names: Vec<String> = start
                .macros
                .iter()
                .enumerate()
                .filter_map(|(i, m)| m.name.as_ref().map(|n| format!("macro{} {n}", i + 1)))
                .collect();
            return Err(error::usage(
                "bad_macro",
                format!(
                    "--macro {t}: not a macro of the start patch (1 to {}{})",
                    enth_patch::model::MACROS,
                    if names.is_empty() {
                        String::new()
                    } else {
                        format!("; named: {}", names.join(", "))
                    }
                ),
                "name a macro by number (2, macro2) or by its name",
            ));
        };
        if let Some(m) = l
            .perf
            .controls
            .iter()
            .find(|m| m.control == enth_render::Controller::Macro(index) && m.time_s < end)
        {
            return Err(error::usage(
                "macro_has_moves",
                format!(
                    "--macro {t}: the performance moves macro{} at {} s, before the last window ends at {} s; there its position is the performance's, not the patch's",
                    index.one_based(),
                    crate::out::round4(m.time_s),
                    crate::out::round4(end)
                ),
                "refine its position against a performance without its moves, or fit its curve with `enth gesture`",
            ));
        }
        if !out.contains(&index) {
            out.push(index);
        }
    }
    Ok(out)
}

/// The free set: `--free` minus `--protect`, what macros drive and the tuning (unless named by address).
/// A parameter that moves a pitched component's fundamental by its value or by key tracking (`semi`, `fine`, a
/// resonator's `keytrack`, an asset layer's `track` and `root`; the judge's table of pitch facts): pinned in a refine
/// unless named. Lane FXJ (rv3 F7) added `track` and `root`: free, the search moved an attack layer three octaves
/// (`root` 60 -> 24) and called it feasible.
fn is_tuning(p: &Patch, addr: &ParamAddr) -> bool {
    addr.module_id()
        .and_then(|id| p.find(id))
        .and_then(|(_, m)| facts::of(m.kind))
        .and_then(|f| f.pitch.iter().find(|k| k.key == addr.param()))
        .is_some_and(|k| matches!(k.how, How::Offset | How::Keytrack | How::FromRoot))
}

fn refine_free(
    a: &RefineArgs,
    start: &Patch,
    macros: &[MacroIndex],
) -> Result<(FreeSet, FreeOut, Vec<PinnedOut>, Vec<ParamAddr>), CliError> {
    let mask = random::observable(start, game::held());
    let tokens: Vec<&str> = a
        .free
        .iter()
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
        .collect();
    let tokens = if tokens.is_empty() {
        vec!["observable"]
    } else {
        tokens
    };
    let mut addrs: Vec<ParamAddr> = Vec::new();
    let mut named: Vec<ParamAddr> = Vec::new();
    for t in &tokens {
        if *t == "drawn" {
            return Err(error::usage(
                "bad_free",
                "--free drawn needs a challenge; a phrase has none",
                "use observable, module ids (filter1) or addresses (filter1.cutoff)",
            ));
        }
        let got = matching::expand(t, start, &mask, None)?;
        if t.contains('.') {
            named.extend(got.iter().cloned());
        }
        addrs.extend(got);
    }
    let mut protected: Vec<ParamAddr> = Vec::new();
    for t in a.protect.iter().map(|t| t.trim()).filter(|t| !t.is_empty()) {
        if t.contains('.') {
            protected.extend(matching::expand(t, start, &mask, None)?);
        } else {
            let id = enth_patch::ModuleId::new(t)
                .ok()
                .filter(|id| start.find(id).is_some());
            match (t, id) {
                ("voice" | "master", _) => protected.extend(
                    addrs
                        .iter()
                        .filter(|x| x.module_id().is_none() && x.target().to_string() == t)
                        .cloned(),
                ),
                (_, Some(id)) => {
                    protected.extend(addrs.iter().filter(|x| x.module_id() == Some(&id)).cloned());
                }
                _ => {
                    return Err(error::usage(
                        "bad_protect",
                        format!("--protect {t}: not a module of the start patch or an address"),
                        "name addresses (filter1.cutoff) or module ids (filter1) the start patch has",
                    ));
                }
            }
        }
    }
    let macro_driven: Vec<(ParamAddr, String)> = start
        .routes
        .iter()
        .filter_map(|r| match &r.src {
            ModSource::Macro(_) => Some((r.dst.clone(), r.src.to_string())),
            _ => None,
        })
        .collect();
    // --macro-base: addresses only, each driven by a macro and not protected; they join the free set.
    let mut bases: Vec<ParamAddr> = Vec::new();
    for t in a
        .macro_base
        .iter()
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
    {
        if !t.contains('.') {
            return Err(error::usage(
                "bad_macro_base",
                format!("--macro-base {t}: name a parameter's address"),
                "name the macro-driven parameter by address (filter1.cutoff); its base moves, the route stays",
            ));
        }
        for addr in matching::expand(t, start, &mask, None)? {
            if !macro_driven.iter().any(|(d, _)| *d == addr) {
                return Err(error::usage(
                    "bad_macro_base",
                    format!("--macro-base {addr}: no macro drives it"),
                    "it is free without --macro-base when --free names it; --macro-base is for a parameter a macro route drives",
                ));
            }
            if protected.contains(&addr) {
                return Err(error::usage(
                    "bad_macro_base",
                    format!("--macro-base {addr}: --protect names it too"),
                    "a parameter either stays (--protect) or its base moves (--macro-base); name it in one",
                ));
            }
            named.push(addr.clone());
            addrs.push(addr.clone());
            bases.push(addr);
        }
    }
    addrs.sort();
    addrs.dedup();
    bases.sort();
    bases.dedup();
    let mut pinned = Vec::new();
    let mut keep = Vec::new();
    // A protected address stays listed even when it was not free anyway (an inaudible one, or one outside --free).
    protected.sort();
    protected.dedup();
    for addr in protected.iter().filter(|a| !addrs.contains(a)) {
        pinned.push(PinnedOut {
            addr: addr.to_string(),
            why: "protected".to_owned(),
        });
    }
    for addr in addrs {
        let why = if protected.contains(&addr) {
            Some("protected".to_owned())
        } else if let Some((_, m)) = macro_driven
            .iter()
            .find(|(d, _)| *d == addr && !bases.contains(d))
        {
            Some(format!("macro ({m} drives it)"))
        } else if is_tuning(start, &addr) && !named.contains(&addr) {
            Some("tuning".to_owned())
        } else {
            None
        };
        match why {
            Some(why) => pinned.push(PinnedOut {
                addr: addr.to_string(),
                why,
            }),
            None => keep.push(addr),
        }
    }
    pinned.sort_by(|a, b| a.addr.cmp(&b.addr));
    let free = FreeSet::new_with_macros(start, &keep, macros).map_err(|e| {
        let mut err = game::from_search(&e);
        if matches!(e, enth_solver::search::SearchError::NoFreeParameters) {
            "everything that can move is pinned (protected, macro-driven or tuning) or inaudible; name parameters with --free (--macro-base frees a macro-driven base, --macro a macro's position)".clone_into(&mut err.0.hint);
        }
        err
    })?;
    let how = match tokens.as_slice() {
        ["observable"] => "observable",
        _ => "listed",
    };
    let out = FreeOut {
        how: how.to_owned(),
        count: free.len(),
        continuous: free.continuous().len(),
        categorical: free.categorical().len(),
        addrs: free.addrs().map(ToString::to_string).collect(),
    };
    // Only the bases the search can move (an inaudible one is not in the free set).
    bases.retain(|b| free.addrs().any(|x| x == b));
    Ok((free, out, pinned, bases))
}

/// The lowest and highest value macro `i` takes in the phrase: its patch value, then its moves before the end.
fn played_range(l: &Loaded, p: &Patch, i: enth_patch::MacroIndex) -> [f64; 2] {
    let end = l.windows.iter().map(|w| w.spec.end_s).fold(0.0, f64::max);
    let start = f64::from(p.macros[i.get()].value);
    l.perf
        .controls
        .iter()
        .filter(|m| m.control == enth_render::Controller::Macro(i) && m.time_s < end)
        .fold([start, start], |[lo, hi], m| {
            [lo.min(m.value), hi.max(m.value)]
        })
}

/// What moving a macro-driven base did (`--macro-base`): per macro route into it, the sweep at the macro's 0 and 1
/// and over the range the phrase plays it, before and after.
fn macro_base_out(
    l: &Loaded,
    start: &Patch,
    best: &Patch,
    addr: &ParamAddr,
) -> Option<MacroBaseOut> {
    let spec = start.spec(addr)?;
    let (b0, b1) = (start.value(addr)?, best.value(addr)?);
    // The engine's formula (enth_patch::modulation): the normalised base plus depth times the macro, clamped.
    let at = |base: f32, extra: f64| {
        let n = f64::from(spec.to_norm(base)) + extra;
        show(Some(spec), spec.from_norm(n.clamp(0.0, 1.0) as f32))
    };
    let sweeps = start
        .routes
        .iter()
        .filter(|r| &r.dst == addr)
        .filter_map(|r| {
            let ModSource::Macro(i) = r.src else {
                return None;
            };
            let d = f64::from(r.depth) / 100.0;
            let played = played_range(l, start, i);
            let name = start.macros[i.get()]
                .name
                .as_ref()
                .map_or(String::new(), |n| format!(" ({n})"));
            let pair = |base: f32, x: f64, y: f64| [at(base, d * x), at(base, d * y)];
            let before = pair(b0, 0.0, 1.0);
            let after = pair(b1, 0.0, 1.0);
            let played_before = pair(b0, played[0], played[1]);
            let played_after = pair(b1, played[0], played[1]);
            let words = if b0.to_bits() == b1.to_bits() {
                format!(
                    "{}{name} still sweeps {addr} {} -> {}; the search left its base",
                    r.src, before[0], before[1]
                )
            } else {
                format!(
                    "{}{name} now sweeps {addr} {} -> {} (was {} -> {}): the musician's automation keeps its moves, and each lands on another {addr}; over what this phrase plays ({} to {}) it gives {} -> {} (was {} -> {})",
                    r.src,
                    after[0],
                    after[1],
                    before[0],
                    before[1],
                    crate::out::round4(played[0]),
                    crate::out::round4(played[1]),
                    played_after[0],
                    played_after[1],
                    played_before[0],
                    played_before[1]
                )
            };
            Some(MacroSweepOut {
                source: format!("{}{name}", r.src),
                depth: f64::from(r.depth),
                before,
                after,
                played,
                played_before,
                played_after,
                words,
            })
        })
        .collect();
    Some(MacroBaseOut {
        addr: addr.to_string(),
        from: show(Some(spec), b0),
        to: show(Some(spec), b1),
        moved: b0.to_bits() != b1.to_bits(),
        sweeps,
    })
}

fn refine_cmd(a: &RefineArgs, stdin: &str) -> Res {
    if a.budget == 0 {
        return Err(error::usage(
            "bad_budget",
            "--budget 0: a search needs at least one render",
            "the default is 200; each render plays the whole phrase",
        ));
    }
    if let Some(d) = a.stop_at
        && !(d.is_finite() && d >= 0.0)
    {
        return Err(error::usage(
            "bad_stop_at",
            format!("--stop-at {d}: the objective is zero or more"),
            "the objective is the judge's score (dB) plus the guards' penalty",
        ));
    }
    if let Some(sec) = a.max_seconds
        && !(sec.is_finite() && sec > 0.0)
    {
        return Err(error::usage(
            "bad_seconds",
            format!("--max-seconds {sec}: the cap is a positive number of seconds"),
            "leave it out for no cap; without one the result is the same on any machine",
        ));
    }
    let mut l = load(&a.common, stdin)?;
    let (start, snotes) = patchio::load(&a.start)?;
    let start_name = patchio::show(&a.start);
    let macros = refine_macros(a, &l, &start)?;
    let (free, free_out, pinned, bases) = refine_free(a, &start, &macros)?;
    // The windows as `enth phrase judge` places them without a reference (lane FXJ, rv3 F3: `as_judged`).
    let mut bare_windows = None;
    let (ref_name, ref_patch) = if let Some((n, p)) = &l.reference {
        (n.clone(), p.clone())
    } else {
        // The start is the reference: the windows follow its partials.
        let (windows, placed) = place(&l.plan, Some(&start));
        bare_windows = Some(std::mem::replace(&mut l.windows, windows));
        l.notes.extend(placed);
        (start_name.clone(), start.clone())
    };
    let reference_from = if bare_windows.is_some() {
        "start"
    } else {
        "spec"
    };
    let ev = Evaluator::new(
        &cut_perf(&l),
        l.seed,
        enth_analysis::descriptors::Want::CORE,
    )
    .with_tempo(l.bpm);
    let cfg = SearchCfg {
        seed: a.seed,
        budget: a.budget,
        stop_at: a.stop_at,
        ..SearchCfg::default()
    };
    let t0 = Instant::now();
    let cap = a.max_seconds;
    let (found, start_j, best_j) =
        game::with_workers(a.common.workers, || -> Result<_, CliError> {
            let s = sides(&l, &ev, Some(&ref_patch))?;
            let mut objective = PhraseObjective {
                l: &l,
                s: &s,
                ev: &ev,
                bounds: a.bounds,
            };
            let mut go_on = |_: &_| cap.is_none_or(|c| t0.elapsed().as_secs_f64() < c);
            let found = match a.bounds {
                Bounds::Penalty => {
                    search_with(&start, &free, None, &mut objective, &cfg, &mut go_on)
                }
                Bounds::Constraints => search_constrained(
                    &start,
                    &free,
                    None,
                    &mut objective,
                    &cfg,
                    &constraints_of(&l.windows),
                    &mut go_on,
                ),
            }
            .map_err(|e| game::from_search(&e))?;
            let start_j = judge_patch(&l, &s, &ev, &start)?;
            let best_j = judge_patch(&l, &s, &ev, &found.best)?;
            Ok((found, start_j, best_j))
        })??;
    // Without a reference in the spec, refine judged against its start; what `enth phrase judge` says of the start
    // and of the best patch with the spec as it is (it needs a reference with a protect window, so then nothing).
    let as_judged = match bare_windows {
        Some(bare) if !bare.iter().any(|w| w.spec.role == Role::Protect) => {
            let placed = std::mem::replace(&mut l.windows, bare);
            let judged = game::with_workers(a.common.workers, || -> Result<_, CliError> {
                let s = sides(&l, &ev, None)?;
                Ok((
                    judge_patch(&l, &s, &ev, &start)?,
                    judge_patch(&l, &s, &ev, &found.best)?,
                ))
            });
            l.windows = placed;
            let (sj, bj) = judged??;
            Some(PhraseAsJudgedOut {
                start_score: score_out(&sj),
                score: score_out(&bj),
            })
        }
        _ => None,
    };
    let mut notes = l.notes.clone();
    notes.extend(snotes);
    notes.extend(pitch_source_note(&start_name, &start));
    if let Some(aj) = &as_judged
        && (aj.start_score.verdict != score_out(&start_j).verdict
            || aj.score.verdict != score_out(&best_j).verdict)
    {
        notes.push(format!(
            "the spec has no reference, so refine judged against the start ({start_name}): `enth phrase judge` without one says the start is {} ({}) and the best patch {} ({}), see as_judged; give the spec a reference (or --reference) to judge against it",
            aj.start_score.verdict,
            if aj.start_score.flags.is_empty() { "no flags".to_owned() } else { aj.start_score.flags.join(", ") },
            aj.score.verdict,
            if aj.score.flags.is_empty() { "no flags".to_owned() } else { aj.score.flags.join(", ") },
        ));
    }
    if found.stop == StopCause::Cancelled {
        notes.push(format!(
            "stopped at the --max-seconds cap after {} renders; the result depends on this machine's speed: --budget {} in place of --max-seconds repeats it on any machine",
            found.renders, found.renders
        ));
    }
    let mut ops: Vec<Op> = free
        .addrs()
        .filter_map(|addr| {
            let (from, to) = (start.value(addr)?, found.best.value(addr)?);
            (from != to).then(|| Op::SetParam {
                addr: addr.clone(),
                value: to,
            })
        })
        .collect();
    let mut macros_out = Vec::new();
    for &i in &macros {
        let (from, to) = (
            start.macros[i.get()].value,
            found.best.macros[i.get()].value,
        );
        if from != to {
            ops.push(Op::SetMacro {
                index: i,
                value: to,
            });
        }
        macros_out.push(RefineMacroOut {
            macro_: format!("macro{}", i.one_based()),
            name: start.macros[i.get()].name.clone(),
            from: f64::from(from),
            to: f64::from(to),
            moved: from != to,
        });
    }
    let broken: Vec<BrokenBoundOut> = l
        .windows
        .iter()
        .zip(&best_j.windows)
        .flat_map(|(w, v)| {
            v.bounds
                .iter()
                .filter(|b| b.broken())
                .map(|b| BrokenBoundOut {
                    window: w.spec.name.clone(),
                    bound: b.kind.name().to_owned(),
                    value: crate::out::round4(b.value),
                    // Drowning's limit is the largest value below 0: shown as 0 (`drowns` rejects 0 and over).
                    limit: if b.kind == judge::BoundKind::Drowns {
                        0.0
                    } else {
                        crate::out::round4(b.limit)
                    },
                    unit: b.kind.unit().to_owned(),
                })
        })
        .collect();
    let macro_base: Vec<MacroBaseOut> = bases
        .iter()
        .filter_map(|b| macro_base_out(&l, &start, &found.best, b))
        .collect();
    for m in macro_base.iter().filter(|m| m.moved) {
        for w in &m.sweeps {
            notes.push(format!(
                "--macro-base moved {} {} -> {}: {}",
                m.addr, m.from, m.to, w.words
            ));
        }
    }
    let wrote = match &a.out {
        Some(path) => {
            patchio::write(path, &found.best)?;
            Some(patchio::show(path))
        }
        None => None,
    };
    let windows = l
        .windows
        .iter()
        .zip(start_j.windows.iter().zip(&best_j.windows))
        .map(|(w, (b, f))| RefineWindowOut {
            name: w.spec.name.clone(),
            role: w.spec.role.name().to_owned(),
            before: b.reading.distance,
            after: f.reading.distance,
            protect: (w.spec.role == Role::Protect).then(|| protect_out(w, f)),
            flags: flag_names(&f.flags),
        })
        .collect();
    let hint = if a.out.is_some() {
        "the best patch is written to --out; `enth phrase judge` it with --listen to hear the focus"
            .to_owned()
    } else if found.stop == StopCause::Cancelled {
        // Lane FIX: a run the clock stopped repeats with the renders it made as the budget.
        format!(
            "rerun with --out <patch> and --budget {} in place of --max-seconds (the same patch on any machine), or `enth apply <start> --ops '<ops>'`, to write the best patch",
            found.renders
        )
    } else {
        "rerun with --out <patch>, or `enth apply <start> --ops '<ops>'`, to write the best patch"
            .to_owned()
    };
    let out = PhraseRefineOut {
        schema: ids::PHRASE_REFINE.to_owned(),
        start: start_name,
        target: l.target_out.clone(),
        perf: l.perf_out.clone(),
        reference: ref_name,
        reference_from: reference_from.to_owned(),
        free: PhraseFreeOut {
            free: free_out,
            pinned,
            macro_base,
        },
        settings: PhraseRefineSettingsOut {
            budget: a.budget,
            seed: a.seed,
            stop_at: a.stop_at,
            max_seconds: a.max_seconds,
            bounds: a.bounds.name().to_owned(),
            macros: macros
                .iter()
                .map(|i| match &start.macros[i.get()].name {
                    Some(n) => format!("macro{} ({n})", i.one_based()),
                    None => format!("macro{}", i.one_based()),
                })
                .collect(),
        },
        stop: matching::stop_name(found.stop).to_owned(),
        renders: found.renders,
        runs: found.runs,
        objective: objective_of(&best_j),
        start_objective: objective_of(&start_j),
        feasible: best_j.verdict != Verdict::Rejected,
        broken,
        macros: macros_out,
        start_score: score_out(&start_j),
        score: score_out(&best_j),
        as_judged,
        windows,
        changes: changes(&start, &ops),
        ops: as_array(wire::to_json(&start, &ops)),
        wrote,
        trace: matching::trace_out(&found.trace, a.common.full),
        notes,
        hint,
    };
    let mut reply = Reply::new(&out).text(refine_table(&out));
    for n in &out.notes {
        reply = reply.note(&format!("note: {n}"));
    }
    Ok(reply)
}

fn refine_table(o: &PhraseRefineOut) -> String {
    let r = crate::out::round4;
    let mut s = format!(
        "phrase refine {} against {}: objective {} -> {} ({} renders, stopped on {})\n",
        o.start,
        o.target.file,
        r(o.start_objective),
        r(o.objective),
        o.renders,
        o.stop
    );
    for w in &o.windows {
        let _ = writeln!(
            s,
            "  {} [{}]: {} -> {}{}",
            w.name,
            w.role,
            w.before
                .map_or_else(|| "-".to_owned(), |d| r(d).to_string()),
            w.after.map_or_else(|| "-".to_owned(), |d| r(d).to_string()),
            w.protect.as_ref().map_or_else(String::new, |p| format!(
                " (bound {} dB: {})",
                r(p.bound_db),
                match p.ok {
                    Some(true) => "kept",
                    Some(false) => "broken",
                    None => "nothing to keep",
                }
            ))
        );
    }
    for c in &o.changes {
        let _ = writeln!(
            s,
            "  {} {} -> {}",
            c.target,
            c.from.as_deref().unwrap_or("-"),
            c.to.as_deref().unwrap_or("-")
        );
    }
    for b in &o.broken {
        let _ = writeln!(
            s,
            "  breaks {} in {}: {} {} (limit {})",
            b.bound, b.window, b.value, b.unit, b.limit
        );
    }
    let _ = writeln!(s, "{}", o.hint);
    s
}
