//! **Owner: lane SNP** (2026-12-14). `enth spectrum`: a harmonic snapshot of a window of a sound, printed as the list
//! of levels the hidden `spectrum` oscillator takes (docs/agent-cli.md, "A spectrum from a sound (`enth spectrum`)").
//!
//! ```text
//! enth spectrum FILE[@START] [--window 250ms] [--note C3 | --hz 130.8] [--tolerance 20ct] [--into spectrum1.a]
//!                [--partials [ID]] [--decay-at TIME]
//! ```
//!
//! The measurement is `enth_analysis::snapshot` (the pitch, harmonics 1 to 24 and whether each tracks it, the noise
//! beside them, the peaks off their grid, the concerns); this file decodes the window, words the concerns and builds
//! the list, the op and the `--set` text. Two calls (`--into spectrum1.a`, then `--into spectrum1.b` at a later
//! start) and one route to `spectrum1.morph` recreate a moving timbre.
//!
//! **`--partials [ID]`** (lane SNP, 2026-12-15) adds the window's strongest peaks as the bank of a `partials` module
//! (`enth_analysis::snapshot::bank`): their ratios to the pitch, their levels at the window's start, and their decays
//! from a second window of the same length at `--decay-at` (default 0.5 s after the start), with the three lists'
//! ops. An inharmonic sound (a glass, a bell) belongs there rather than in `spectrum`. An id of lane RES's hidden
//! `modal` resonator (`--partials modal1`, 2026-12-15) fills its lists instead: they are `partials`' own, index for
//! index, and a struck `modal` rings as the `partials` bank with the same lists plays; only the add op's kind differs.
//!
//! **`--cycle`** (lane TEX, 2026-12-15) reads a single-cycle file, or one frame of a frame set (`--frame-length`,
//! `--frame`), as one period: `super::cycle`, `enth.spectrum-cycle/1`.
//!
//! **Output:** `enth.spectrum/1` ([`SpectrumSnapshotOut`]). Deterministic (the scalar FFT path, f64, `libm`). Errors: exit 2
//! `bad_start`, `bad_window`, `bad_note`, `bad_tolerance`, `bad_into`, `bad_decay_at`; exit 3 `unknown_format`, `bad_file`,
//! `past_the_end`; exit 4 `silent_window`, `no_pitch`; exit 5 `file_not_found`.

use std::path::Path;

use enth_analysis::snapshot::bank::Bank;
use enth_analysis::snapshot::{
    self, Concern, DEFAULT_TOLERANCE_CT, HARMONICS, MAX_TOLERANCE_CT, PitchFrom, Snapshot, Status,
    amp_db, power_db,
};
use enth_analysis::units::{nearest_note, note_or_hz};
use enth_patch::{ModuleId, ModuleKind};

use super::audition::split_source;
use super::{Reply, Res};
use crate::error::{self, CliError};
use crate::patchio;
use crate::perf::parse_time;
use crate::schema::{
    ConfidenceOut, HarmonicOut, OffGridPeakOut, OtherSeriesOut, PartialBankOut, PartialOut,
    SnapshotNoiseOut, SnapshotOpOut, SnapshotPeaksOut, SnapshotPitchOut, SnapshotSourceOut,
    SpectrumSnapshotOut, ids,
};

/// The default window (s).
pub const DEFAULT_WINDOW_S: f64 = enth_import::window::DEFAULT_WINDOW_S;
/// The window's range (s).
pub const WINDOW_RANGE_S: (f64, f64) = (0.02, 4.0);
/// The default destination.
pub const DEFAULT_INTO: &str = "spectrum1.a";
/// The most off-grid peaks printed.
const MAX_OFF_GRID: usize = 12;
/// `--partials` without an id.
pub const DEFAULT_PARTIALS: &str = "partials1";
/// The second window's default start after the first's (s).
pub const DEFAULT_DECAY_GAP_S: f64 = enth_import::bank::DEFAULT_DECAY_GAP_S;

/// `enth spectrum`'s arguments.
#[derive(Clone, Debug, PartialEq, clap::Args)]
pub struct Args {
    /// A sound file (WAV, AIFF, FLAC, Ogg Vorbis, MP3). `FILE@START` starts the window there (`@1.5`, `@800ms`,
    /// `@2:42`); without it the window starts at 0.
    #[arg(value_name = "FILE[@START]")]
    pub source: String,
    /// The window's length, 20ms to 4s (default 250ms). It must hold 8 periods of the pitch (about 250 ms at C1); a
    /// shorter one follows a moving sound more closely.
    #[arg(long, value_name = "TIME")]
    pub window: Option<String>,
    /// The note (`C3`) or frequency (`130.8Hz`) the harmonics are read against, instead of detecting it; refined by at
    /// most the tolerance.
    #[arg(long, value_name = "NOTE", conflicts_with = "hz")]
    pub note: Option<String>,
    /// The fundamental in Hz (`130.8`), instead of detecting it; refined by at most the tolerance.
    #[arg(long, value_name = "HZ")]
    pub hz: Option<String>,
    /// A harmonic further than this from `k × f0` does not track the pitch and is left off the list (1ct to 100ct,
    /// default 20ct).
    #[arg(long, value_name = "CENTS")]
    pub tolerance: Option<String>,
    /// Where the list goes: a `spectrum` module's spectrum A or B (`spectrum1.a`, `spectrum1.b`; default
    /// `spectrum1.a`). Only the printed op and `--set` text name it; no patch is read or written.
    #[arg(long, value_name = "ID.a|ID.b", default_value = DEFAULT_INTO)]
    pub into: String,
    /// Also read the window's strongest peaks (up to 16) as the bank of a `partials` module with this id (default
    /// `partials1`): their ratios to the pitch, levels and decays, and the ops that set them. For an inharmonic sound
    /// (a glass, a bell). A `modal` id (`modal1`) fills that resonator's lists the same way.
    #[arg(long, value_name = "ID", num_args = 0..=1, default_missing_value = DEFAULT_PARTIALS)]
    pub partials: Option<String>,
    /// With `--partials`: where a second window of the same length starts, for the decays (`2.5`, `1800ms`; default
    /// 0.5 s after the start). Later reads a slower decay more exactly; a partial gone by then reads as at most
    /// a T60.
    #[arg(long, value_name = "TIME", requires = "partials")]
    pub decay_at: Option<String>,
    /// Read the whole file as one period of a wave (a single-cycle file, at most 4096 samples), or with
    /// `--frame-length` one frame of a frame set (a wavetable file): harmonics 1 to 24 by an exact DFT of the period, no
    /// pitch to detect, no window (lane TEX). The output is `enth.spectrum-cycle/1`, which also says what a list cannot
    /// hold. A longer file without `--frame-length` is refused (`bad_cycle`).
    #[arg(long, conflicts_with_all = ["window", "note", "hz", "tolerance", "decay_at"])]
    pub cycle: bool,
    /// With `--cycle`: the file is frames of this many samples each (2048 for most wavetable files).
    #[arg(long, value_name = "SAMPLES", requires = "cycle")]
    pub frame_length: Option<usize>,
    /// With `--cycle`: which frame to read, from 1, or `last` (default 1).
    #[arg(long, value_name = "N|last", requires = "cycle")]
    pub frame: Option<String>,
}

/// `--window`, checked (s).
fn window_s(text: Option<&str>) -> Result<f64, CliError> {
    let Some(t) = text else {
        return Ok(DEFAULT_WINDOW_S);
    };
    let bad = || {
        error::usage(
            "bad_window",
            format!(
                "--window {t}: a window is {} ms to {} s",
                WINDOW_RANGE_S.0 * 1000.0,
                WINDOW_RANGE_S.1
            ),
            "leave it out for 250ms; it must hold 8 periods of the pitch (about 60 ms at C3, 250 ms at C1)",
        )
    };
    let v = parse_time(t).map_err(|_| bad())?;
    if (WINDOW_RANGE_S.0..=WINDOW_RANGE_S.1).contains(&v) {
        Ok(v)
    } else {
        Err(bad())
    }
}

/// `--note` or `--hz`, checked (Hz).
fn given_f0(args: &Args) -> Result<Option<f64>, CliError> {
    let (flag, text) = match (&args.note, &args.hz) {
        (Some(n), _) => ("--note", n),
        (None, Some(h)) => ("--hz", h),
        (None, None) => return Ok(None),
    };
    note_or_hz(text)
        .filter(|f| f.is_finite() && *f >= snapshot::LOW_HZ && *f <= 4000.0)
        .map(Some)
        .ok_or_else(|| {
            error::usage(
                "bad_note",
                format!("{flag} {text}: not a note (C3, F#4) or a frequency from 20 Hz to 4 kHz"),
                "give a note name (C3) or Hz (130.8, 130.8Hz); leave both out to detect the pitch",
            )
        })
}

/// `--tolerance`, checked (cents).
fn tolerance(text: Option<&str>) -> Result<f64, CliError> {
    let Some(t) = text else {
        return Ok(DEFAULT_TOLERANCE_CT);
    };
    let lower = t.trim().to_ascii_lowercase();
    let num = lower
        .strip_suffix("cents")
        .or_else(|| lower.strip_suffix("ct"))
        .unwrap_or(&lower);
    num.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| (1.0..=MAX_TOLERANCE_CT).contains(v))
        .ok_or_else(|| {
            error::usage(
                "bad_tolerance",
                format!("--tolerance {t}: a tolerance is 1ct to {MAX_TOLERANCE_CT}ct"),
                "leave it out for 20ct; a wider one keeps detuned or slightly stretched harmonics on the list",
            )
        })
}

/// `--into`, checked: `<id>.a` or `<id>.b` → `(id, which)`.
pub(crate) fn into(text: &str) -> Result<(String, char), CliError> {
    let bad = || {
        error::usage(
            "bad_into",
            format!("--into {text}: not a spectrum's A or B"),
            "name a spectrum module's spectrum: spectrum1.a or spectrum1.b (the module id, a dot, a or b; a pad's profiles alike: pad1.a)",
        )
    };
    let (id, key) = text.trim().rsplit_once('.').ok_or_else(bad)?;
    let which = match key {
        "a" => 'a',
        "b" => 'b',
        _ => return Err(bad()),
    };
    ModuleId::new(id).map_err(|_| bad())?;
    Ok((id.to_owned(), which))
}

/// The list syntax's text of a level and of a list (lane UIC moved them into `enth-import`, which the editor shares).
pub(crate) use enth_import::harmonics::{level_text, list_of};

fn status_name(s: Status) -> &'static str {
    match s {
        Status::Tracks => "tracks",
        Status::OffPitch => "off_pitch",
        Status::BelowNoise => "below_noise",
        Status::AboveBand => "above_band",
    }
}

fn hz_text(hz: f64) -> String {
    format!("{} Hz ({})", round1(hz), nearest_note(hz).0)
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn pct(share: f64) -> f64 {
    (share * 100.0).round()
}

/// A concern in words.
fn reason(c: &Concern, f0: f64) -> String {
    match c {
        Concern::NoHarmonics => format!(
            "no harmonic of {} stands out of the noise: the list is empty",
            hz_text(f0)
        ),
        Concern::Inharmonic { share, partials } => format!(
            "inharmonic: {partials} strong partials holding {} % of the peak power sit off the harmonics of {} and form no harmonic series of their own; a spectrum cannot hold them (peaks.off_grid lists their ratios)",
            pct(*share),
            hz_text(f0)
        ),
        Concern::OffGrid { share } => format!(
            "{} % of the peak power sits off the harmonic grid (peaks.off_grid): inharmonic partials or another sound",
            pct(*share)
        ),
        Concern::OtherSource {
            f0_hz,
            share,
            peaks,
        } => format!(
            "the strongest apparent match could come from a different instrument: a second harmonic series at {} holds {} % of the peak power ({peaks} peaks)",
            hz_text(*f0_hz),
            pct(*share)
        ),
        Concern::Beyond { share } => format!(
            "harmonics above 24 hold {} % of the peak power; a spectrum plays 24",
            pct(*share)
        ),
        Concern::Reread { from_hz, to_hz } => format!(
            "YIN read {}, but the harmonics that track it were a sparse series without its fundamental (what an inharmonic sound gives): read against the lowest strong peak, {}, instead; --note or --hz chooses",
            hz_text(*from_hz),
            hz_text(*to_hz)
        ),
        Concern::Disagree { yin_hz, peaks_hz } => format!(
            "YIN reads {} and the spectral peaks {}; the reading whose harmonics explain more of the peaks was used; --note or --hz chooses",
            hz_text(*yin_hz),
            hz_text(*peaks_hz)
        ),
        Concern::NoPeriod => {
            "YIN heard no steady period in the window: the pitch comes from the spectral peaks"
                .to_owned()
        }
        Concern::Unsteady { stability } => format!(
            "the pitch moves inside the window (steadiness {stability:.2}): a glide or vibrato smears the harmonics; a shorter --window follows it"
        ),
        Concern::Noisy { hnr_db } => format!(
            "noisy: the harmonics stand {hnr_db:.1} dB above the noise in their bands; harmonics in the noise are left off"
        ),
        Concern::FewPeriods { periods, need_s } => format!(
            "the window holds {:.1} periods of {}; neighbouring harmonics overlap: give --window {}ms or longer",
            periods,
            hz_text(f0),
            (need_s * 1000.0).ceil()
        ),
        Concern::Clipped { samples } => {
            format!("{samples} samples are at full scale: clipping adds harmonics of its own")
        }
    }
}

/// The confidence from the concerns: `low` with a severe one, `medium` with any, else `high`.
fn confidence(s: &Snapshot) -> ConfidenceOut {
    let cs = s.concerns();
    let level = if cs.iter().any(Concern::severe) {
        "low"
    } else if cs.is_empty() {
        "high"
    } else {
        "medium"
    };
    // Severe ones first, each group in the analysis's order.
    let mut reasons: Vec<String> = cs
        .iter()
        .filter(|c| c.severe())
        .map(|c| reason(c, s.f0_hz))
        .collect();
    reasons.extend(
        cs.iter()
            .filter(|c| !c.severe())
            .map(|c| reason(c, s.f0_hz)),
    );
    ConfidenceOut {
        level: level.to_owned(),
        reasons,
    }
}

/// The window's samples, mono (the mean of the channels), its rate, the decoder's line, and notes.
type Read = enth_import::window::Window;

/// `enth_import::window::read` (lane UIC moved it there, so the editor measures a dropped file the same way).
fn read_window(path: &Path, start_s: f64, window_s: f64) -> Result<Read, CliError> {
    enth_import::window::read(path, &patchio::show(path), start_s, window_s, &|| false)
        .map_err(error::from_import)
}

/// Run `enth spectrum`.
pub fn run(args: &Args) -> Res {
    if args.cycle {
        return super::cycle::run(args);
    }
    let (path, start_s) = split_source(&args.source)?;
    let window = window_s(args.window.as_deref())?;
    let f0 = given_f0(args)?;
    let tol = tolerance(args.tolerance.as_deref())?;
    let (id, which) = into(&args.into)?;
    let read = read_window(&path, start_s, window)?;
    let snap = enth_import::harmonics::measure(&read, &patchio::show(&path), f0, tol)
        .map_err(error::from_import)?;
    let mut out = output(args, &read, &snap, tol, &id, which, &path);
    if let Some(pid) = &args.partials {
        let (bank_out, notes) = partials(args, pid, &path, &read, &snap)?;
        out.notes.extend(notes);
        let sets: Vec<String> = bank_out
            .set
            .iter()
            .map(|s| format!("--set '{s}'"))
            .collect();
        out.hint = format!(
            "{}; the partials: enth apply PATCH {} (add the module first if the patch has none: {{\"add\": \"{}\", \"id\": \"{pid}\"}})",
            out.hint,
            sets.join(" "),
            bank_kind(pid).spec().key
        );
        out.partials = Some(bank_out);
    }
    Ok(Reply::new(&out))
}

/// The kind whose lists `--partials ID` fills: `modal` for an id with its prefix (`modal1`), else `partials`. The lists
/// are the same, index for index (`catalogue::modal`), so only the printed add op depends on it.
fn bank_kind(id: &str) -> ModuleKind {
    let stem = id.trim_end_matches(|c: char| c.is_ascii_digit());
    if stem == ModuleKind::Modal.spec().id_prefix {
        ModuleKind::Modal
    } else {
        ModuleKind::Partials
    }
}

/// `--partials`: the bank, and notes on what was left out.
fn partials(
    args: &Args,
    id: &str,
    path: &Path,
    read: &Read,
    snap: &Snapshot,
) -> Result<(PartialBankOut, Vec<String>), CliError> {
    ModuleId::new(id).map_err(|_| {
        error::usage(
            "bad_into",
            format!("--partials {id}: not a module id"),
            "name a partials or modal module (partials1, modal1), or give --partials alone for partials1",
        )
    })?;
    let mut notes = Vec::new();
    let given = args.decay_at.as_deref();
    let at = match given {
        None => read.start_s + DEFAULT_DECAY_GAP_S,
        Some(t) => parse_time(t)
            .ok()
            .filter(|v| *v > read.start_s)
            .ok_or_else(|| {
                error::usage(
                    "bad_decay_at",
                    format!(
                        "--decay-at {t}: the second window starts after the first ({} s)",
                        read.start_s
                    ),
                    "give a time in the file after the start (2.5, 1800ms), or leave it out for 0.5 s after the start",
                )
            })?,
    };
    // The second window, the bank and its values: `enth-import`'s, the code the editor runs too (lane UIC).
    let shown = patchio::show(path);
    let (second, more) =
        enth_import::bank::second(path, &shown, read, at, given.is_some(), &|| false)
            .map_err(error::from_import)?;
    notes.extend(more);
    let b = enth_import::bank::measure(read, second.as_ref(), snap.f0_hz)
        .map_err(error::from_import)?;
    Ok((
        bank_out(id, &b, second.map(|r| r.start_s), &mut notes),
        notes,
    ))
}

/// The bank as lists and ops; partials with a ratio outside the module's range are left out (with a note).
fn bank_out(id: &str, b: &Bank, decay_at: Option<f64>, notes: &mut Vec<String>) -> PartialBankOut {
    let v = enth_import::bank::values(b, decay_at, notes);
    let partials: Vec<PartialOut> = v
        .kept
        .iter()
        .map(|p| PartialOut {
            hz: p.hz,
            ratio: p.ratio,
            window_db: p.window_db,
            onset_db: p.onset_db,
            decay: p.decay.to_owned(),
            t60_s: p.t60_s,
        })
        .collect();
    let (ratios, levels, decays) = (v.ratios, v.levels, v.decays);
    let mut lists = vec![("ratios", ratios.clone()), ("levels", levels.clone())];
    if let Some(d) = &decays {
        lists.push(("decays", d.clone()));
    }
    PartialBankOut {
        into: id.to_owned(),
        f0_hz: b.f0_hz,
        decay_at_s: decay_at,
        partials,
        dropped: v.dropped,
        ratios,
        levels,
        decays,
        ops: lists
            .iter()
            .map(|(k, v)| SnapshotOpOut {
                set: format!("{id}.{k}"),
                to: v.clone(),
            })
            .collect(),
        set: lists.iter().map(|(k, v)| format!("{id}.{k}={v}")).collect(),
        method: "the window's spectral peaks (20 dB over the local floor, within 80 dB of the strongest; Blackman-Harris, refined on the window's DTFT), the 16 strongest; each one read again at its frequency in a second window as long, its fall over the gap giving T60; the onset level divides the window's weighting of that fall back out".to_owned(),
    }
}

fn output(
    args: &Args,
    read: &Read,
    s: &Snapshot,
    tol: f64,
    id: &str,
    which: char,
    path: &Path,
) -> SpectrumSnapshotOut {
    // With nothing tracking, the levels are read against the strongest peak (`enth-import`'s, which the editor shares).
    let reference = enth_import::harmonics::reference(s);
    let ref_power = 0.5 * reference * reference;
    let mut entries = Vec::with_capacity(HARMONICS);
    let harmonics: Vec<HarmonicOut> = s
        .harmonics
        .iter()
        .zip(enth_import::harmonics::entries(s, reference))
        .map(|(h, (level, listed))| {
            entries.push(listed.clone());
            HarmonicOut {
                k: h.k as u32,
                expected_hz: h.expected_hz,
                hz: h.hz,
                cents_off: h.cents_off,
                status: status_name(h.status).to_owned(),
                level_db: level,
                noise_db: power_db(h.noise_power, ref_power),
                listed,
            }
        })
        .collect();
    let list = list_of(&entries);
    let into = format!("{id}.{which}");
    let total: f64 = s.peaks.iter().map(|p| p.amp * p.amp).sum();
    let off: Vec<&snapshot::Peak> = s
        .peaks
        .iter()
        .filter(|p| p.place == snapshot::Place::Off)
        .collect();
    let off_share = if total > 0.0 {
        off.iter().map(|p| p.amp * p.amp).sum::<f64>() / total
    } else {
        0.0
    };
    let mut notes = read.notes.clone();
    let off_pitch: Vec<String> = s
        .harmonics
        .iter()
        .filter(|h| h.status == Status::OffPitch)
        .map(|h| format!("{} ({:+.0} ct)", h.k, h.cents_off.unwrap_or(0.0)))
        .collect();
    if !off_pitch.is_empty() {
        let widest = s
            .harmonics
            .iter()
            .filter_map(|h| (h.status == Status::OffPitch).then_some(h.cents_off?.abs()))
            .fold(0.0, f64::max);
        let keep = if widest.ceil() <= MAX_TOLERANCE_CT {
            format!("; --tolerance {}ct would keep them", widest.ceil())
        } else {
            String::new()
        };
        notes.push(format!(
            "harmonic{} {} sit{} off {} place: left off the list{keep}",
            if off_pitch.len() == 1 { "" } else { "s" },
            off_pitch.join(", "),
            if off_pitch.len() == 1 { "s" } else { "" },
            if off_pitch.len() == 1 { "its" } else { "their" },
        ));
    }
    let from = match (s.from, &args.note, &args.hz) {
        (PitchFrom::Given, Some(_), _) => "note",
        (PitchFrom::Given, _, _) => "hz",
        (PitchFrom::Yin, _, _) => "yin",
        (PitchFrom::Peaks, _, _) => "peaks",
        (PitchFrom::LowestPeak, _, _) => "lowest_peak",
    };
    let (note, cents_dev) = nearest_note(s.f0_hz);
    let other_side = if which == 'a' { 'b' } else { 'a' };
    // Lane PAD: a `pad` takes the same lists; an id that reads as one (`pad1`) is added as one.
    let kind = if id.trim_end_matches(|c: char| c.is_ascii_digit()) == "pad" {
        "pad"
    } else {
        "spectrum"
    };
    let hint = format!(
        "set it: enth apply PATCH --set '{into}={list}' (a patch without the module adds it first: {{\"add\": \"{kind}\", \"id\": \"{id}\"}}); a second snapshot later in the sound with --into {id}.{other_side} fills the other spectrum, and one lane moves between them: {{\"route\": \"macro1 -> {id}.morph\", \"depth\": \"100%\"}}"
    );
    SpectrumSnapshotOut {
        schema: ids::SPECTRUM.to_owned(),
        source: SnapshotSourceOut {
            file: patchio::show(path),
            decoded: read.decoded.clone(),
            sample_rate: read.rate,
            start_s: read.start_s,
            window_s: read.window_s,
            view: "mid".to_owned(),
        },
        pitch: SnapshotPitchOut {
            f0_hz: s.f0_hz,
            note,
            cents_dev,
            from: from.to_owned(),
            yin_hz: s.yin.as_ref().map(|y| y.f0_hz),
            peaks_hz: s.tonal.as_ref().map(|t| t.f0_hz),
            stability: s.yin.as_ref().map(|y| y.stability),
            periods: s.periods,
        },
        tolerance_ct: tol,
        harmonics,
        op: SnapshotOpOut {
            set: into.clone(),
            to: list.clone(),
        },
        set: format!("{into}={list}"),
        list,
        into,
        noise: SnapshotNoiseOut {
            level_db: power_db(s.noise_power, ref_power),
            hnr_db: s.hnr_db(),
            method: "the bins within 1.5 harmonic spacings of each harmonic, away from every harmonic's and peak's main lobe (median / ln 2), as the power in a band one spacing wide; a Blackman-Harris window".to_owned(),
        },
        peaks: SnapshotPeaksOut {
            count: s.peaks.len() as u32,
            grid_share: s.grid_share,
            beyond_share: s.beyond_share,
            off_grid_share: off_share,
            off_grid: off
                .iter()
                .take(MAX_OFF_GRID)
                .map(|p| OffGridPeakOut {
                    hz: p.hz,
                    ratio: p.hz / s.f0_hz,
                    level_db: amp_db(p.amp, reference),
                })
                .collect(),
            other_series: s.other.as_ref().map(|o| OtherSeriesOut {
                f0_hz: o.tonal.f0_hz,
                note: o.tonal.note.clone(),
                share: o.share,
                peaks: o.peaks as u32,
            }),
        },
        confidence: confidence(s),
        partials: None,
        notes,
        hint,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn into_names_a_spectrum() {
        assert_eq!(into("spectrum1.a").unwrap(), ("spectrum1".to_owned(), 'a'));
        assert_eq!(into("lead.b").unwrap(), ("lead".to_owned(), 'b'));
        for bad in ["spectrum1", "spectrum1.c", ".a", "a b.a"] {
            assert_eq!(into(bad).unwrap_err().code(), "bad_into", "{bad}");
        }
    }
}
