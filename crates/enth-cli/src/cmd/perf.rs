//! **Owner: lane PRF** (2026-12-14). `enth perf from-midi`: a phrase out of a DAW into a performance
//! (`enth.perf/1`), so the CLI plays the same notes, bends and mod-wheel moves the plugin plays from the MIDI.
//!
//! ```text
//! enth perf from-midi PHRASE.mid [--start T] [--dur T] [--track N|NAME] [--bend-range 2]
//!                                [--held-notes drop|start] [--out perf.json]
//! ```
//!
//! What it reads (`crate::midi`): SMF formats 0 and 1, every track or the one `--track` names, times through the
//! file's whole tempo map. What it writes, as the plugin plays MIDI (`enth-plugin`'s `notes.rs`):
//!
//! - **Notes** with their velocity, on and off in seconds from `--start`. A note-off ends the oldest open note of
//!   its track, channel and key. A note that started before the window and still sounds at its start is left out
//!   (`--held-notes start` starts it at 0 instead); a note whose note-off is past the window's end keeps it (the
//!   clip ends with the note held); a note the file never releases is held to the end.
//! - **Pitch bend** read with `--bend-range` semitones (the plugin's range; default 2), on the 14-bit grid: when
//!   every note kept is on one channel, its bends become the performance's `bend`; when the notes are on several
//!   channels, each note gets its channel's bends as its own `pitch` curve (the CLI's notes all play on one
//!   channel). CC 121 centres its channel's bend, as in the plugin. The bend in effect at the window's start is
//!   carried (REAPER chases it).
//! - **CC 1** on any channel becomes a mod-wheel move (`cc / 127`), the value at the window's start included.
//! - **The tempo** at the window's start becomes the performance's `bpm`; later tempo changes move the notes'
//!   times but are not carried (a tempo-synced module follows the first tempo; `tempo_changes` counts them).
//!
//! Everything else in the window is listed in `dropped` with a count: other CCs, program changes, channel and key
//! pressure, system exclusive, meta events, bends on a channel no kept note uses. Printed exactly (no rounding), so
//! `perf` is ready for `--perf`; `--out` writes it as a file.
//!
//! **Errors:** exit 2 `bad_window`, `bad_track`, `bad_bend_range`, `too_long`; exit 3 `bad_midi`, `no_notes`; exit 4
//! `write_failed`; exit 5 `file_not_found`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;

use enth_render::{PitchPoint, bend_semitones};

use super::{Reply, Res};
use crate::error::{self, CliError};
use crate::midi::{self, Kind, Smf, TempoMap};
use crate::patchio;
use crate::perf::{
    ControlMove, DEFAULT_BEND_RANGE, DEFAULT_TAIL_S, MAX_DUR_S, MIN_DUR_S, Note, NotePitch, Perf,
    PerfPitch, Source, parse_time,
};
use crate::schema::{DroppedOut, MidiCountsOut, MidiTrackOut, MidiWindowOut, PerfFromMidiOut, ids};
use enth_render::Controller;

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
    /// Write the performance here (`enth.perf/1`) as well.
    #[arg(long, value_name = "PERF.json")]
    pub out: Option<PathBuf>,
}

/// Run `enth perf`.
pub fn run(args: &Args) -> Res {
    match &args.cmd {
        Sub::FromMidi(a) => from_midi(a),
    }
}

const WINDOW_HINT: &str = "--start and --dur take seconds (12.5, 12.5s, 800ms) or m:ss (1:02.5)";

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

/// A note as read, in ticks.
struct Span {
    channel: u8,
    key: u8,
    vel: u8,
    on: u64,
    /// `None`: never released.
    off: Option<u64>,
    /// File order (track, then position), for ties.
    order: (usize, usize),
}

/// The bend of one channel through the file: `(tick, 14-bit value)` changes in order, starting centred.
type BendTrack = Vec<(u64, u16)>;

fn semitones(value: u16, range: f64) -> f64 {
    f64::from(bend_semitones(value, range as f32))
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

    // One pass in file order per track: notes, bends per channel, CC 1, and what is dropped (with its tick).
    let mut spans: Vec<Span> = Vec::new();
    let mut bends: BTreeMap<u8, BendTrack> = BTreeMap::new();
    let mut wheel: Vec<(u64, (usize, usize), u8)> = Vec::new();
    let mut other: Vec<(u64, String)> = Vec::new();
    let mut last_tick = 0u64;
    for (ti, track) in smf.tracks.iter().enumerate() {
        if let Some(e) = track.events.last() {
            last_tick = last_tick.max(e.tick);
        }
        if !used[ti] {
            continue;
        }
        let mut open: BTreeMap<(u8, u8), VecDeque<usize>> = BTreeMap::new();
        for (ei, e) in track.events.iter().enumerate() {
            match e.kind {
                Kind::NoteOn { channel, key, vel } => {
                    open.entry((channel, key))
                        .or_default()
                        .push_back(spans.len());
                    spans.push(Span {
                        channel,
                        key,
                        vel,
                        on: e.tick,
                        off: None,
                        order: (ti, ei),
                    });
                }
                Kind::NoteOff { channel, key } => {
                    if let Some(i) = open.get_mut(&(channel, key)).and_then(VecDeque::pop_front) {
                        spans[i].off = Some(e.tick);
                    }
                }
                Kind::Bend { channel, value } => {
                    bends.entry(channel).or_default().push((e.tick, value));
                }
                Kind::Cc {
                    channel, cc: 121, ..
                } => bends.entry(channel).or_default().push((e.tick, 8192)),
                Kind::Cc { cc: 1, value, .. } => wheel.push((e.tick, (ti, ei), value)),
                Kind::Cc { cc, .. } => other.push((e.tick, format!("CC {cc}"))),
                Kind::Program { .. } => other.push((e.tick, "program change".to_owned())),
                Kind::ChannelPressure { .. } => other.push((e.tick, "channel pressure".to_owned())),
                Kind::KeyPressure { .. } => other.push((e.tick, "key pressure".to_owned())),
                Kind::Sysex => other.push((e.tick, "system exclusive".to_owned())),
                Kind::Meta(ty) => other.push((e.tick, meta_name(ty))),
                Kind::Tempo(_) => {}
            }
        }
    }
    // Bends of all tracks per channel, in tick order (a stable sort keeps file order at one tick).
    for b in bends.values_mut() {
        b.sort_by_key(|(t, _)| *t);
    }
    wheel.sort_by_key(|(t, order, _)| (*t, *order));
    let file_end_s = secs(last_tick);

    // The window and the notes in it.
    let in_window_on = |s: &Span| secs(s.on) >= start_s;
    let sounding_at_start =
        |s: &Span| secs(s.on) < start_s && s.off.is_none_or(|off| secs(off) > start_s);
    let mut held_at_start = 0;
    let mut kept: Vec<&Span> = Vec::new();
    for s in &spans {
        if sounding_at_start(s) {
            held_at_start += 1;
            if start_held {
                kept.push(s);
            }
        } else if in_window_on(s) {
            kept.push(s);
        }
    }
    let dur_s = if let Some(d) = dur_flag {
        d
    } else {
        let last = kept
            .iter()
            .map(|s| s.off.map_or(file_end_s, secs))
            .fold(start_s, f64::max);
        let d = (last - start_s + DEFAULT_TAIL_S).max(MIN_DUR_S);
        if d > MAX_DUR_S {
            return Err(error::usage(
                "too_long",
                format!(
                    "the phrase from {start_s} s runs {d:.1} s with its 1.5 s tail; a performance is at most {MAX_DUR_S} s"
                ),
                "give --dur (and --start) to take a window of the file",
            ));
        }
        d
    };
    let end_s = start_s + dur_s;
    kept.retain(|s| secs(s.on).max(start_s) < end_s);
    kept.sort_by(|x, y| {
        secs(x.on)
            .max(start_s)
            .total_cmp(&secs(y.on).max(start_s))
            .then(x.order.cmp(&y.order))
    });
    if kept.is_empty() {
        return Err(error::invalid(
            "no_notes",
            format!(
                "{name} has no note in the window {start_s} s to {end_s} s{}",
                if spans.is_empty() { " (it has no notes at all)" } else { "" }
            ),
            "move --start or --dur onto the phrase, pick another --track, or --held-notes start for a note held across --start",
        )
        .in_file(name.clone()));
    }
    let started_at_zero = kept.iter().filter(|s| secs(s.on) < start_s).count();
    let rel = |t: f64| (t - start_s).max(0.0);
    let notes: Vec<Note> = kept
        .iter()
        .map(|s| Note {
            key: Some(s.key),
            vel: Some(s.vel),
            on_s: rel(secs(s.on)),
            off_s: Some(s.off.map_or(dur_s, |off| rel(secs(off)))),
        })
        .collect();
    let held_past_end = kept
        .iter()
        .filter(|s| s.off.is_some_and(|off| secs(off) > end_s))
        .count();
    let never_released = kept.iter().filter(|s| s.off.is_none()).count();

    // Pitch bend: one channel's bends as the performance's `bend`, or each note's channel's as its `pitch`.
    let channels: BTreeSet<u8> = kept.iter().map(|s| s.channel).collect();
    // A channel's bend curve in cents from `from_s` (performance time) to the window's end: the value in effect at
    // `from_s` (a change at that very time included), then a step at every later change.
    let curve = |changes: &BendTrack, from_s: f64| -> Vec<PitchPoint> {
        let from_abs = from_s + start_s;
        let mut cur = changes
            .iter()
            .take_while(|(tick, _)| secs(*tick) <= from_abs)
            .last()
            .map_or(8192, |(_, v)| *v);
        let mut pts = vec![PitchPoint {
            time_s: from_s,
            cents: semitones(cur, bend_range) * 100.0,
        }];
        for &(tick, value) in changes {
            let t = secs(tick);
            if t <= from_abs || t >= end_s || value == cur {
                continue;
            }
            let at = rel(t);
            let after = semitones(value, bend_range) * 100.0;
            if pts.last().is_some_and(|p| p.time_s == at) {
                // Several changes at one time: the last one wins, as in the engine.
                if let Some(p) = pts.last_mut() {
                    p.cents = after;
                }
            } else {
                let before = semitones(cur, bend_range) * 100.0;
                pts.push(PitchPoint {
                    time_s: at,
                    cents: before,
                });
                pts.push(PitchPoint {
                    time_s: at,
                    cents: after,
                });
            }
            cur = value;
        }
        pts
    };
    let empty: BendTrack = Vec::new();
    let flat = |pts: &[PitchPoint]| pts.iter().all(|p| p.cents == 0.0);
    // Changes in a curve: its first point when it is not centred, then one per step (two points each).
    let changes_in = |pts: &[PitchPoint]| usize::from(pts[0].cents != 0.0) + (pts.len() - 1) / 2;
    let mut pitch = PerfPitch::default();
    let mut bend_kind = "none";
    let mut bend_changes = 0;
    if channels.len() == 1 {
        let ch = *channels.iter().next().unwrap_or(&0);
        let pts = curve(bends.get(&ch).unwrap_or(&empty), 0.0);
        if !flat(&pts) {
            bend_kind = "bend";
            bend_changes = changes_in(&pts);
            pitch.bend = pts;
            // The range matters to `bend` only (its 14-bit grid); 2 is the default and left out.
            pitch.bend_range =
                (bend_range.to_bits() != DEFAULT_BEND_RANGE.to_bits()).then_some(bend_range);
        }
    } else {
        for (i, s) in kept.iter().enumerate() {
            let on = rel(secs(s.on));
            let pts = curve(bends.get(&s.channel).unwrap_or(&empty), on);
            if !flat(&pts) {
                bend_kind = "pitch";
                bend_changes += changes_in(&pts);
                pitch.notes.resize_with(i + 1, NotePitch::default);
                pitch.notes[i].curve = pts;
            }
        }
    }

    // The mod wheel: the value at the window's start, then every move inside it.
    let mut controls: Vec<ControlMove> = Vec::new();
    let mut wheel_now = 0u8;
    for &(tick, _, value) in &wheel {
        let t = secs(tick);
        if t > start_s {
            break;
        }
        wheel_now = value;
    }
    if wheel_now != 0 {
        controls.push(ControlMove {
            control: Controller::ModWheel,
            time_s: 0.0,
            value: f64::from(wheel_now) / 127.0,
            ramp: false,
        });
    }
    for &(tick, _, value) in &wheel {
        let t = secs(tick);
        if t <= start_s || t >= end_s || value == wheel_now {
            continue;
        }
        wheel_now = value;
        controls.push(ControlMove {
            control: Controller::ModWheel,
            time_s: rel(t),
            value: f64::from(value) / 127.0,
            ramp: false,
        });
    }

    // What is dropped, inside the window.
    let mut dropped: BTreeMap<String, usize> = BTreeMap::new();
    for (tick, what) in &other {
        let t = secs(*tick);
        if t >= start_s && t < end_s {
            *dropped.entry(what.clone()).or_default() += 1;
        }
    }
    for (ch, changes) in &bends {
        if channels.contains(ch) {
            continue;
        }
        let n = changes
            .iter()
            .filter(|(t, _)| (start_s..end_s).contains(&secs(*t)))
            .count();
        if n > 0 {
            *dropped
                .entry("pitch bend on a channel with no note kept".to_owned())
                .or_default() += n;
        }
    }

    let bpm = map.bpm_at_seconds(start_s);
    let bpm_ok = enth_render::tempo_is_valid(bpm);
    let perf = Perf {
        notes,
        dur_s,
        source: Source::Flag,
        pitch,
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
    if bend_kind != "none" {
        notes_out.push(format!(
            "pitch bend read at +-{bend_range} semitones: set the plugin's bend range to the same"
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
            notes: kept.len(),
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

fn meta_name(ty: u8) -> String {
    match ty {
        0x01 => "text event".to_owned(),
        0x02 => "copyright".to_owned(),
        0x04 => "instrument name".to_owned(),
        0x05 => "lyric".to_owned(),
        0x06 => "marker".to_owned(),
        0x07 => "cue point".to_owned(),
        0x20 => "channel prefix".to_owned(),
        0x21 => "port".to_owned(),
        0x54 => "SMPTE offset".to_owned(),
        0x58 => "time signature".to_owned(),
        0x59 => "key signature".to_owned(),
        0x7f => "sequencer-specific".to_owned(),
        other => format!("meta event 0x{other:02x}"),
    }
}
