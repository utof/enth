//! **Owner: lane PRF** (2026-12-14). `enth perf from-midi`: a phrase out of a DAW into a performance
//! (`enth.perf/1`), so the CLI plays the same notes, bends and mod-wheel moves the plugin plays from the MIDI.
//!
//! ```text
//! enth perf from-midi PHRASE.mid [--start T] [--dur T] [--track N|NAME] [--bend-range 2]
//!                                [--held-notes drop|start] [--mpe off|lower|upper|lower=N,upper=M]
//!                                [--out perf.json]
//! ```
//!
//! What it reads (`crate::midi`): SMF formats 0 and 1, every track or the one `--track` names, times through the
//! file's whole tempo map. What it writes, as the plugin plays MIDI (`enth-plugin`'s `notes.rs`):
//!
//! - **Notes** with their velocity, on and off in seconds from `--start`. A note-off ends every held note of its
//!   channel and key, from any track, as REAPER and the plugin play it (no note ids; `crate::phrase`). A note that
//!   started before the window and still sounds at its start is left out (`--held-notes start` starts it at 0
//!   instead); a note whose note-off is past the window's end keeps it (the clip ends with the note held); a note the
//!   file never releases is held to the end.
//! - **Pitch bend** read with `--bend-range` semitones (the plugin's range; default 2), on the 14-bit grid: when
//!   every note kept is on one channel, its bends become the performance's `bend`; when the notes are on several
//!   channels, each note gets its channel's bends as its own `pitch` curve (the CLI's notes all play on one
//!   channel). CC 121 centres its channel's bend, as in the plugin. The bend in effect at the window's start is
//!   carried (REAPER chases it).
//! - **CC 1** on any channel becomes a mod-wheel move (`cc / 127`), the value at the window's start included.
//! - **Pressure and CC 74** (lane MPE): channel pressure and CC 74 are carried like the bend, as the performance's
//!   `pressure` and `timbre` or each note's own; polyphonic key pressure joins its note's own `pressure`.
//! - **RPN 0 and MPE** (lane MPE): every controller goes through the plugin's own MIDI state machine
//!   (`enth_engine::midi`), so an RPN 0 sets its channel's bend range, and an MPE Configuration Message (or `--mpe`,
//!   the instance's saved mode) sets zones: a member channel's bend, pressure and CC 74 become its notes' own curves,
//!   frozen at their note-off, and the master's are every note's.
//! - **The tempo** at the window's start becomes the performance's `bpm`; later tempo changes move the notes'
//!   times but are not carried (a tempo-synced module follows the first tempo; `tempo_changes` counts them).
//!
//! Everything else in the window is listed in `dropped` with a count: other CCs, program changes, system exclusive,
//! meta events, bends, pressure and CC 74 on a channel no kept note hears. Printed exactly (no rounding), so
//! `perf` is ready for `--perf`; `--out` writes it as a file.
//!
//! **Errors:** exit 2 `bad_window`, `bad_track`, `bad_bend_range`, `too_long`; exit 3 `bad_midi`, `no_notes`; exit 4
//! `write_failed`; exit 5 `file_not_found`.

use std::path::PathBuf;

use super::{Reply, Res};
use crate::capture::{self, CaptureError};
use crate::error::{self, CliError};
use crate::midi::{self, Kind, Smf, TempoMap};
use crate::patchio;
use crate::perf::{DEFAULT_BEND_RANGE, MAX_DUR_S, MIN_DUR_S, Perf, Source, parse_time};
use crate::phrase::{self, BuildError, Phrase, Shape, Window};
use crate::schema::{
    DroppedOut, MidiCountsOut, MidiTrackOut, MidiWindowOut, PerfFromMidiOut, PerfFromReaperOut,
    ReaperCapture, ids,
};
use enth_render::Zones;

/// `enth perf`'s arguments.
#[derive(Clone, Debug, PartialEq, Eq, clap::Args)]
pub struct Args {
    #[command(subcommand)]
    pub cmd: Sub,
}

/// `enth perf`'s subcommands.
#[derive(Clone, Debug, PartialEq, Eq, clap::Subcommand)]
pub enum Sub {
    /// A performance from a Standard MIDI File: notes, velocities and times through its tempo map, pitch bend, the
    /// mod wheel (CC 1) and the tempo at the window's start; what it cannot carry is listed.
    FromMidi(FromMidi),
    /// The performance an enth instance played over a REAPER time selection, from the capture the "enth: export
    /// patch" action writes (`<fx-guid>.capture.json`): notes from its track and the tracks that send MIDI to it, a
    /// lead-in for held notes, bends, the mod wheel, macro automation, and a receipt of what it cannot carry.
    FromReaper(FromReaper),
}

/// `enth perf from-reaper`'s arguments.
#[derive(Clone, Debug, PartialEq, Eq, clap::Args)]
pub struct FromReaper {
    /// The capture (`enth.reaper-capture/1`, written by `scripts/reaper/enth_export_patch.lua` with a time
    /// selection).
    #[arg(value_name = "CAPTURE.json")]
    pub file: PathBuf,
    /// Write the performance here (`enth.perf/1`).
    #[arg(long, value_name = "PERF.json")]
    pub out: Option<PathBuf>,
    /// Write the receipt here: this command's output without `perf`.
    #[arg(long, value_name = "RECEIPT.json")]
    pub receipt: Option<PathBuf>,
    /// The receipt of an earlier capture of the same instance (often the file `--receipt` replaces): a macro whose
    /// name or routes changed since is flagged. A missing file is skipped.
    #[arg(long, value_name = "RECEIPT.json")]
    pub previous: Option<PathBuf>,
}

/// `enth perf from-midi`'s arguments.
#[derive(Clone, Debug, PartialEq, Eq, clap::Args)]
pub struct FromMidi {
    /// The MIDI file (`.mid`, SMF format 0 or 1; REAPER: File > Export project MIDI, or a MIDI item's "Export to new
    /// MIDI file").
    #[arg(value_name = "FILE.mid")]
    pub file: PathBuf,
    /// Where the performance starts in the file (`12.5`, `12.5s`, `800ms`, `1:02.5`). Default 0.
    #[arg(long, value_name = "TIME")]
    pub start: Option<String>,
    /// The clip's length. Default: to the last note-off in the window plus 1.5 s (at most 120 s).
    #[arg(long, value_name = "TIME")]
    pub dur: Option<String>,
    /// Read only this track: its number from 1, or its name. Default: every track.
    #[arg(long, value_name = "N|NAME")]
    pub track: Option<String>,
    /// The pitch-bend range in whole semitones, 1 to 96 (the plugin instance's; default 2).
    #[arg(long, value_name = "SEMITONES")]
    pub bend_range: Option<String>,
    /// A note held across the window's start: `drop` it (default) or `start` it at 0.
    #[arg(long, value_name = "drop|start")]
    pub held_notes: Option<String>,
    /// The instance's saved MPE mode (lane MPE): `off` (default), `lower` (the lower zone, 15 member channels),
    /// `upper`, or `lower=N,upper=M` (member channels per zone). An MPE Configuration Message in the file changes it,
    /// as in the plugin.
    #[arg(long, value_name = "off|lower|upper|lower=N,upper=M")]
    pub mpe: Option<String>,
    /// Write the performance here (`enth.perf/1`) as well.
    #[arg(long, value_name = "PERF.json")]
    pub out: Option<PathBuf>,
}

/// Run `enth perf`.
pub fn run(args: &Args) -> Res {
    match &args.cmd {
        Sub::FromMidi(a) => from_midi(a),
        Sub::FromReaper(a) => from_reaper(a),
    }
}

const WINDOW_HINT: &str = "--start and --dur take seconds (12.5, 12.5s, 800ms) or m:ss (1:02.5)";

/// `--mpe`'s zone layout: `off`, `lower`, `upper` or `lower=N,upper=M` (either part alone too), as an MPE
/// Configuration Message would set it (the newer zone wins an overlap: here the upper one).
pub fn parse_mpe(text: &str) -> Result<Zones, CliError> {
    let bad = || {
        error::usage(
            "bad_mpe",
            format!("--mpe {text}: it takes off, lower, upper or lower=N,upper=M"),
            "lower is the lower zone with 15 member channels (channels 2-16, master 1), upper the upper zone (channels 1-15, master 16); lower=7,upper=7 splits them; N and M run 0 to 15",
        )
    };
    let t = text.trim().to_ascii_lowercase();
    let mut z = Zones::OFF;
    match t.as_str() {
        "off" => return Ok(Zones::OFF),
        "lower" => return Ok(Zones::LOWER_15),
        "upper" => {
            return Ok(Zones {
                lower: 0,
                upper: 15,
            });
        }
        _ => {}
    }
    for part in t.split(',') {
        let (zone, n) = part.split_once('=').ok_or_else(bad)?;
        let n = n
            .trim()
            .parse::<u8>()
            .ok()
            .filter(|n| *n <= 15)
            .ok_or_else(bad)?;
        match zone.trim() {
            "lower" => z.lower = n,
            "upper" => z.upper = n,
            _ => return Err(bad()),
        }
    }
    if z.lower + z.upper > 14 {
        z.lower = 14u8.saturating_sub(z.upper);
    }
    Ok(z)
}

/// Seconds from `parse_time`'s forms or `m:ss[.f]`.
fn parse_clock(text: &str) -> Result<f64, CliError> {
    let t = text.trim();
    if let Some((m, s)) = t.split_once(':')
        && let (Ok(m), Ok(s)) = (m.trim().parse::<u32>(), s.trim().parse::<f64>())
        && s.is_finite()
        && (0.0..60.0).contains(&s)
    {
        return Ok(f64::from(m) * 60.0 + s);
    }
    parse_time(t)
        .map_err(|_| error::usage("bad_window", format!("'{t}' is not a time"), WINDOW_HINT))
}

/// Which tracks to read.
fn pick_tracks(smf: &Smf, track: Option<&str>) -> Result<Vec<bool>, CliError> {
    let Some(sel) = track else {
        return Ok(vec![true; smf.tracks.len()]);
    };
    let sel = sel.trim();
    let names: Vec<String> = smf
        .tracks
        .iter()
        .enumerate()
        .map(|(i, t)| t.name.clone().unwrap_or_else(|| format!("{}", i + 1)))
        .collect();
    let index = match sel.parse::<usize>() {
        Ok(n) if (1..=smf.tracks.len()).contains(&n) => Some(n - 1),
        Ok(_) => None,
        Err(_) => smf.tracks.iter().position(|t| {
            t.name
                .as_deref()
                .is_some_and(|n| n.eq_ignore_ascii_case(sel))
        }),
    };
    let Some(i) = index else {
        return Err(error::usage(
            "bad_track",
            format!(
                "--track {sel}: the file has {} tracks ({})",
                smf.tracks.len(),
                names.join(", ")
            ),
            "give a track's number from 1 or its name; leave --track out to read every track",
        )
        .suggest(error::nearest(sel, names.iter().map(String::as_str))));
    };
    Ok((0..smf.tracks.len()).map(|k| k == i).collect())
}

#[expect(
    clippy::too_many_lines,
    reason = "one pass over the file: notes, bends, the mod wheel and what is dropped, in the order they are told"
)]
fn from_midi(a: &FromMidi) -> Res {
    let name = patchio::show(&a.file);
    let start_s = a
        .start
        .as_deref()
        .map(parse_clock)
        .transpose()?
        .unwrap_or(0.0);
    let dur_flag = a.dur.as_deref().map(parse_clock).transpose()?;
    if let Some(d) = dur_flag
        && !(MIN_DUR_S..=MAX_DUR_S).contains(&d)
    {
        return Err(error::usage(
            "bad_window",
            format!("--dur {d} s is outside {MIN_DUR_S}..={MAX_DUR_S} s"),
            WINDOW_HINT,
        ));
    }
    let bend_range = match a.bend_range.as_deref() {
        None => DEFAULT_BEND_RANGE,
        Some(t) => t
            .trim()
            .parse::<u8>()
            .ok()
            .filter(|r| (1..=96).contains(r))
            .map(f64::from)
            .ok_or_else(|| {
                error::usage(
                    "bad_bend_range",
                    format!("--bend-range {t} is not a whole number of semitones from 1 to 96"),
                    "give the plugin instance's bend range (whole semitones; its default is 2, MPE's per-note range 48)",
                )
            })?,
    };
    let mpe = match a.mpe.as_deref() {
        None => Zones::OFF,
        Some(t) => parse_mpe(t)?,
    };
    let start_held = match a.held_notes.as_deref().map(str::trim) {
        None | Some("drop") => false,
        Some("start") => true,
        Some(other) => {
            return Err(error::usage(
                "usage",
                format!("--held-notes {other}: it takes drop or start"),
                "drop leaves out a note held across --start (the default); start starts it at 0",
            ));
        }
    };
    let bytes = patchio::read_bytes(&a.file)?;
    let smf = midi::parse(&bytes).map_err(|why| {
        error::invalid(
            "bad_midi",
            format!("{name} is not a MIDI file this reads: {why}"),
            "export a Standard MIDI File, format 0 or 1 (REAPER: File > Export project MIDI)",
        )
        .in_file(name.clone())
    })?;
    let used = pick_tracks(&smf, a.track.as_deref())?;
    let map = TempoMap::new(&smf);
    let secs = |tick: u64| map.seconds(tick);

    // Every track read, in file order, timed by the tempo map: the shared reader (`crate::phrase`), which `enth perf
    // from-reaper` uses too.
    let mut phrase = Phrase::default();
    let mut last_tick = 0u64;
    for (ti, track) in smf.tracks.iter().enumerate() {
        if let Some(e) = track.events.last() {
            last_tick = last_tick.max(e.tick);
        }
        if !used[ti] {
            continue;
        }
        phrase.read(
            ti,
            track.events.iter().map(|e| phrase::Event {
                t: secs(e.tick),
                kind: e.kind,
                shape: Shape::Step,
            }),
        );
    }
    phrase.finish(bend_range, mpe);
    phrase.last_s = secs(last_tick);
    let built = phrase::build(
        &phrase,
        &Window {
            start_s,
            dur_s: dur_flag,
            start_held,
            bend_range,
        },
    )
    .map_err(|e| match e {
        BuildError::TooLong { dur_s: d } => error::usage(
            "too_long",
            format!(
                "the phrase from {start_s} s runs {d:.1} s with its 1.5 s tail; a performance is at most {MAX_DUR_S} s"
            ),
            "give --dur (and --start) to take a window of the file",
        ),
        BuildError::NoNotes { end_s } => error::invalid(
            "no_notes",
            format!(
                "{name} has no note in the window {start_s} s to {end_s} s{}",
                if phrase.spans.is_empty() { " (it has no notes at all)" } else { "" }
            ),
            "move --start or --dur onto the phrase, pick another --track, or --held-notes start for a note held across --start",
        )
        .in_file(name.clone()),
    })?;
    let dur_s = built.dur_s;
    let end_s = start_s + dur_s;
    let held_at_start = built.held_at_start;
    let started_at_zero = built.started_at_zero;
    let held_past_end = built.held_past_end;
    let never_released = built.never_released;
    let bend_kind = built.bend_kind;
    let bend_changes = built.bend_changes;
    let channels = built.channels.clone();
    let dropped = built.dropped.clone();
    let kept_len = built.kept.len();
    let notes = built.notes;
    let pitch = built.pitch;
    let expr = built.expr;
    let expr_changes = built.expr_changes;
    let mpe_notes = built.mpe;
    let controls = built.wheel;

    let bpm = map.bpm_at_seconds(start_s);
    let bpm_ok = enth_render::tempo_is_valid(bpm);
    let perf = Perf {
        notes,
        dur_s,
        source: Source::Flag,
        pitch,
        expr,
        controls,
        bpm: bpm_ok.then_some(bpm),
        seed: None,
    };
    let file = perf.to_file();
    // The performance must read back as it is (the same checks as --perf).
    Perf::from_file(&file, Source::Flag).map_err(|e| {
        error::invalid(
            "bad_midi",
            format!(
                "{name}'s phrase does not make a valid performance: {}",
                e.0.message
            ),
            e.0.hint.clone(),
        )
        .in_file(name.clone())
    })?;
    let tempo_changes = map.changes_inside(start_s, end_s);
    let mut notes_out = Vec::new();
    if tempo_changes > 0 {
        notes_out.push(format!(
            "{tempo_changes} tempo change(s) inside the window: the note times follow them, and bpm is the tempo at the start (what a tempo-synced module follows)"
        ));
    }
    if !bpm_ok {
        notes_out.push(format!(
            "the tempo at the start, {bpm} bpm, is outside {}..={} bpm: the performance carries none (140 bpm, or --bpm)",
            enth_render::MIN_TEMPO_BPM,
            enth_render::MAX_TEMPO_BPM
        ));
    }
    if held_at_start > 0 {
        notes_out.push(if start_held {
            format!("{held_at_start} note(s) held across --start were started at 0 with their velocity")
        } else {
            format!("{held_at_start} note(s) held across --start were left out (--held-notes start starts them at 0)")
        });
    }
    if held_past_end > 0 {
        notes_out.push(format!(
            "{held_past_end} note(s) end after the window: the clip ends with them held"
        ));
    }
    let shared = phrase.shared_note_offs(start_s, end_s);
    if shared > 0 {
        notes_out.push(phrase::shared_note_offs_note(shared));
    }
    if bend_kind != "none" {
        notes_out.push(format!(
            "pitch bend read at +-{bend_range} semitones: set the plugin's bend range to the same"
        ));
    }
    if mpe_notes {
        notes_out.push(
            "MPE: notes on a zone's member channels carry their own channel's bend, pressure and CC 74 as their own curves, frozen at their note-off; the zone master's are the performance's (the plugin needs the same MPE mode: --mpe here, its instance state there)"
                .to_owned(),
        );
    }
    if expr_changes > 0 {
        notes_out.push(format!(
            "{expr_changes} pressure and CC 74 change(s) carried: a patch hears them through the pressure and timbre sources"
        ));
    }
    let written = match &a.out {
        Some(path) => {
            let text = serde_json::to_string_pretty(&file).unwrap_or_else(|e| unreachable!("{e}"));
            std::fs::write(path, text + "\n")
                .map_err(|e| error::write_failed(&patchio::show(path), &e))?;
            Some(patchio::show(path))
        }
        None => None,
    };
    let hint = match &written {
        Some(p) => format!(
            "play it: enth render PATCH --perf {p} (or describe, check, step, audition); --bpm and --seed still win"
        ),
        None => "add --out perf.json to write it, or pass `perf` as --perf to render, describe, check, step or audition".to_owned(),
    };
    let tracks = smf
        .tracks
        .iter()
        .enumerate()
        .map(|(i, t)| MidiTrackOut {
            index: i + 1,
            name: t.name.clone(),
            notes: t
                .events
                .iter()
                .filter(|e| matches!(e.kind, Kind::NoteOn { .. }))
                .count(),
            used: used[i],
        })
        .collect();
    let out = PerfFromMidiOut {
        schema: ids::PERF_FROM_MIDI.to_owned(),
        source: name,
        format: smf.format,
        division: smf.division.to_string(),
        tracks,
        window: MidiWindowOut { start_s, dur_s },
        bpm,
        tempo_changes,
        bend: bend_kind.to_owned(),
        bend_range,
        channels: channels.iter().map(|c| c + 1).collect(),
        counts: MidiCountsOut {
            notes: kept_len,
            held_at_start,
            started_at_zero,
            held_past_end,
            never_released,
            mod_wheel_moves: file.controls.len(),
            bends: bend_changes,
        },
        dropped: dropped
            .into_iter()
            .map(|(what, count)| DroppedOut { what, count })
            .collect(),
        perf: file,
        out: written,
        notes: notes_out,
        hint,
    };
    Ok(Reply::exact(&out))
}

/// `enth perf from-reaper`: the capture read (`crate::capture`), the performance and the receipt written.
fn from_reaper(a: &FromReaper) -> Res {
    let name = patchio::show(&a.file);
    let bytes = patchio::read_bytes(&a.file)?;
    let cap: ReaperCapture = serde_json::from_slice(&bytes).map_err(|e| {
        error::invalid(
            "bad_capture",
            format!("{name} is not a capture this reads: {e}"),
            "run the \"enth: export patch\" action in REAPER with a time selection; it writes <fx-guid>.capture.json (`enth schema reaper-capture`)",
        )
        .in_file(name.clone())
    })?;
    let previous: Option<PerfFromReaperOut> = a
        .previous
        .as_ref()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok());
    let c = capture::read(&cap, previous.as_ref()).map_err(|e| match e {
        CaptureError::Bad(why) => error::invalid(
            "bad_capture",
            format!("{name}: {why}"),
            "capture again with the \"enth: export patch\" action (`enth schema reaper-capture`)",
        )
        .in_file(name.clone()),
        CaptureError::NoNotes(why) => error::invalid(
            "no_notes",
            format!("{name}: {why}"),
            "select a passage where the instance plays: its own MIDI items, or a track with a MIDI send to it",
        )
        .in_file(name.clone()),
        CaptureError::TooLong(why) => error::usage(
            "too_long",
            format!("{name}: {why}"),
            "select a shorter passage (the lead-in of a long held note counts too)",
        ),
    })?;
    let write = |path: &PathBuf, text: String| -> Result<String, CliError> {
        std::fs::write(path, text + "\n")
            .map_err(|e| error::write_failed(&patchio::show(path), &e))?;
        Ok(patchio::show(path))
    };
    let out = match &a.out {
        Some(path) => Some(write(
            path,
            serde_json::to_string_pretty(&c.file).unwrap_or_else(|e| unreachable!("{e}")),
        )?),
        None => None,
    };
    let hint = match &out {
        Some(p) => format!(
            "play it: enth render PATCH --perf {p} (or describe, check, step, audition); its time {:.3} s is the span's start",
            c.lead_in_s
        ),
        None => {
            "add --out perf.json (and --receipt receipt.json) to write it, or pass `perf` as --perf"
                .to_owned()
        }
    };
    let mut reply = PerfFromReaperOut {
        schema: ids::PERF_FROM_REAPER.to_owned(),
        capture: name,
        reaper: cap.reaper.clone(),
        project: cap.project.clone(),
        instance: c.instance,
        span: cap.span,
        lead_in_s: c.lead_in_s,
        window: c.window,
        sources: c.sources,
        bend: c.bend,
        bend_range: c.bend_range,
        bend_range_from: c.bend_range_from,
        channels: c.channels,
        counts: c.counts,
        at_span_start: c.at_span_start,
        envelopes: c.envelopes,
        tempo: c.tempo,
        seed: capture::SEED,
        fingerprints: c.fingerprints,
        unrepresented: c.unrepresented,
        perf: None,
        out,
        receipt: a.receipt.as_ref().map(|p| patchio::show(p)),
        notes: c.notes,
        hint,
    };
    if let Some(path) = &a.receipt {
        let text = serde_json::to_string_pretty(&crate::out::to_exact_value(&reply))
            .unwrap_or_else(|e| unreachable!("{e}"));
        write(path, text)?;
    }
    reply.perf = Some(c.file);
    Ok(Reply::exact(&reply))
}
