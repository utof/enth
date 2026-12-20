//! Performances: what is played when a patch is rendered or judged.
//!
//! Patch files (schema 1) carry no performance, so every command that renders takes one from its flags, or uses
//! the default ([`Perf::default_perf`]: C3 at velocity 100, held 1.5 s, in a 3 s clip). A WAV that `enth render`
//! wrote carries its performance in the `enth` chunk.
//!
//! `--perf` takes, in this order: `-` (stdin), inline JSON (`enth.perf/1`, `schema` optional), a file holding that
//! JSON, or the short form `note=A3,vel=100,hold=1.5s,dur=2.5s,cents=38.7`. `--note`, `--vel`, `--hold` and `--dur`
//! change one field of a single-note performance (the default, or the one `--perf` gave).
//!
//! **Pitch (lane PB).** A note may carry a fixed `cents` offset and its own `pitch` curve, and the performance a
//! `bend` curve with its `bend_range` ([`PerfPitch`]). [`Perf::to_render`] plays them through `enth_render`'s
//! [`curve_moves`]: every curve is sampled at each 32-frame segment boundary (at 48 kHz) and the engine joins the
//! samples by straight lines, so the pitch follows the curve one segment (0.67 ms) behind; the bend is rounded to the
//! 14-bit MIDI grid of its range, so a plugin given the same MIDI bend plays the same bits.
//!
//! **Controls, tempo and seed (lane PRF).** A performance may carry timed moves of the eight macros and the mod wheel
//! ([`ControlMove`], what `enth_render`'s `Performance::controls` holds), each a jump or a straight ramp from the
//! control's previous move (one step per 32-frame segment, like a pitch curve), the mod wheel on the 7-bit MIDI grid
//! the plugin's CC 1 gives. It may also carry its tempo and render seed: `--bpm` and `--seed` win over them
//! ([`Perf::tempo`], [`Perf::render_seed`]), and a WAV's chunk records the tempo and seed it was played at
//! ([`Perf::played`]) whenever they are not the defaults.
//!
//! **Pressure and timbre (lane MPE).** A note may carry its own `pressure` (0 to 1) and `timbre` (-1 to 1) curves and
//! the performance curves for every note ([`PerfExpr`]): what MIDI channel pressure, polyphonic key pressure and CC 74
//! give the plugin's `pressure` and `timbre` modulation sources. [`Perf::to_render`] samples them like pitch curves and
//! rounds every sample to the 7-bit MIDI grid (`enth_render::pressure_value`, `timbre_value`), so a plugin given the
//! same MIDI plays the same bits. An MPE phrase is a performance like any other: its zone master's values are the
//! performance's curves and each note's member channel values, frozen at its note-off, are the note's own.

use std::path::Path;

use enth_analysis::NoteTiming;
use enth_render::{
    Bend, ChannelExpression, Control, Controller, DEFAULT_SAMPLE_RATE, DEFAULT_SEED,
    DEFAULT_TEMPO_BPM, MAX_PITCH_OFFSET, Note as RenderNote, NoteExpression,
    NotePitch as RenderNotePitch, Performance, PitchPoint, bend_semitones, bend_value, curve_at,
    curve_moves, pressure_raw, pressure_value, segment_moves, timbre_raw, timbre_value,
};

use crate::error::{self, CliError};
use crate::schema::{
    ControlMoveFile, NoteOut, NoteRef, PerfFile, PerfNote, PerfOut, PitchPointFile, ValuePointFile,
    ids,
};

/// The default note, C3 (MIDI 48).
pub const DEFAULT_NOTE: u8 = 48;
/// The default MIDI velocity.
pub const DEFAULT_VEL: u8 = 100;
/// The default hold, in seconds.
pub const DEFAULT_HOLD_S: f64 = 1.5;
/// The default clip length, in seconds.
pub const DEFAULT_DUR_S: f64 = 3.0;
/// Tail added after the hold when only the hold is given, in seconds.
pub const DEFAULT_TAIL_S: f64 = 1.5;
/// The longest clip a command renders, in seconds.
pub const MAX_DUR_S: f64 = 120.0;
/// The shortest clip, in seconds (the analysis needs 20 ms).
pub const MIN_DUR_S: f64 = 0.05;

const NOTE_NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

const PERF_HINT: &str = "--perf takes a file, inline JSON like {\"notes\":[{\"note\":\"A3\",\"vel\":100,\"on_s\":0,\"off_s\":1.5}],\"dur_s\":2.5}, or note=A3,vel=100,hold=1.5s,dur=2.5s; see `enth schema perf`";

/// The hint of a control error (lane PRF).
const CONTROL_HINT: &str = "\"controls\":[{\"control\":\"macro1\",\"time_s\":0.5,\"value\":0.2},{\"control\":\"macro1\",\"time_s\":2,\"value\":0.9,\"ramp\":true},{\"control\":\"modwheel\",\"time_s\":1,\"value\":0.5}]: macro1..macro8 or modwheel, values 0-1, each control's moves in time order; see `enth schema perf`";

/// The hint of a pitch error (lane PB).
const PITCH_HINT: &str = "a note takes \"cents\":38.7 (or cents=38.7 in the short form) and a curve \"pitch\":[{\"time_s\":0.2,\"cents\":0},{\"time_s\":0.5,\"cents\":400}]; \"bend\" is such a curve for every note, within \"bend_range\" semitones (default 2); see `enth schema perf`";

/// The hint of a pressure or timbre error (lane MPE).
const EXPR_HINT: &str = "a note takes \"pressure\":[{\"time_s\":0.2,\"value\":0},{\"time_s\":0.5,\"value\":0.8}] and \"timbre\" the same from -1 to 1; the performance's own \"pressure\" and \"timbre\" reach every note; see `enth schema perf`";

/// The bend range a performance's `bend` is read with when it gives none, in semitones: the plugin's default.
pub const DEFAULT_BEND_RANGE: f64 = 2.0;

/// The largest pitch offset in cents (the engine's ±96 semitones).
const MAX_CENTS: f64 = MAX_PITCH_OFFSET as f64 * 100.0;

/// Where a performance came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// `--perf` or the single-field flags.
    Flag,
    /// The CLI's default.
    Default,
    /// The `enth` chunk of a WAV.
    Wav,
    /// A note-off inferred from the audio.
    Inferred,
    /// Unknown.
    None,
}

impl Source {
    /// The name printed in `perf.source`.
    pub const fn name(self) -> &'static str {
        match self {
            Source::Flag => "flag",
            Source::Default => "default",
            Source::Wav => "wav",
            Source::Inferred => "inferred",
            Source::None => "none",
        }
    }
}

/// One note. Key and velocity are unknown for an inferred performance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    /// MIDI key.
    pub key: Option<u8>,
    /// MIDI velocity, 1-127.
    pub vel: Option<u8>,
    /// Note-on, seconds.
    pub on_s: f64,
    /// Note-off, seconds; unknown for a WAV without its performance.
    pub off_s: Option<f64>,
}

/// A performance and where it came from.
#[derive(Clone, Debug, PartialEq)]
pub struct Perf {
    /// The notes.
    pub notes: Vec<Note>,
    /// Clip length, seconds.
    pub dur_s: f64,
    /// Where it came from.
    pub source: Source,
    /// Pitch offsets and curves (lane PB); empty for most performances.
    pub pitch: PerfPitch,
    /// Pressure and timbre curves (lane MPE); empty for most performances.
    pub expr: PerfExpr,
    /// Macro and mod-wheel moves (lane PRF), in the file's order; empty for most performances.
    pub controls: Vec<ControlMove>,
    /// The performance's own tempo (lane PRF); `--bpm` wins over it ([`Perf::tempo`]).
    pub bpm: Option<f64>,
    /// The performance's own render seed (lane PRF); `--seed` wins over it ([`Perf::render_seed`]).
    pub seed: Option<u64>,
}

/// A move of a macro or the mod wheel (lane PRF): to `value` at `time_s`, jumping, or with `ramp` gliding in a straight
/// line from the control's previous move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlMove {
    /// The macro or the mod wheel.
    pub control: Controller,
    /// Seconds from the start of the clip.
    pub time_s: f64,
    /// The position, 0-1.
    pub value: f64,
    /// Glide from the previous move of this control.
    pub ramp: bool,
}

/// The mod wheel's value as the plugin plays MIDI CC 1: `cc / 127` for the nearest 7-bit `cc`.
pub fn mod_wheel_grid(value: f64) -> f32 {
    let cc = (value.clamp(0.0, 1.0) * 127.0).round();
    cc as f32 / 127.0
}

/// The steps that play `moves` (lane PRF): a jump at its time; a ramp sampled at every 32-frame segment boundary
/// (at `sample_rate`) strictly between the previous move of its control and its own time, then its own value at its
/// time. Values are rounded as the plugin receives them (the mod wheel to `k / 127`); a ramp's sample equal to the
/// value before it gives no step, nor does a ramp's end that its last sample already reached. Moves at or after
/// `until_s` are left out (the render never reaches them).
pub fn control_moves(moves: &[ControlMove], until_s: f64, sample_rate: u32) -> Vec<Control> {
    let sr = f64::from(sample_rate);
    let seg = SEG_FRAMES;
    let grid = |c: Controller, v: f64| match c {
        Controller::ModWheel => mod_wheel_grid(v),
        Controller::Macro(_) => v as f32,
    };
    let mut out = Vec::new();
    // The last move of each control: (time, value as given, value as played).
    let mut last: Vec<(Controller, f64, f64, f32)> = Vec::new();
    for m in moves {
        let prev = last.iter().position(|(c, ..)| *c == m.control);
        // The value the control is at before this move, when a ramp leads into it.
        let mut ramped_to = None;
        if m.ramp
            && let Some(i) = prev
        {
            let (_, t0, v0, mut played) = last[i];
            let span = m.time_s - t0;
            // A ramp that starts at or after `until_s` plays nothing (RVB F6: from about 3.85e14 s at 48 kHz its first
            // boundary overflowed `u64`, which panicked in a debug build and wrapped to 0 in a release one), and a
            // boundary past `u64` ends any ramp.
            if span > 0.0 && t0 < until_s {
                let mut next = ((t0 * sr).round() as u64 / seg + 1).checked_mul(seg);
                while let Some(b) = next {
                    let t = b as f64 / sr;
                    if t >= m.time_s || t >= until_s {
                        break;
                    }
                    let v = grid(m.control, v0 + (m.value - v0) * (t - t0) / span);
                    if v.to_bits() != played.to_bits() {
                        played = v;
                        out.push(Control {
                            time_s: t,
                            controller: m.control,
                            value: v,
                        });
                    }
                    next = b.checked_add(seg);
                }
            }
            ramped_to = Some(played);
        }
        let v = grid(m.control, m.value);
        // A ramp whose last step already reached its value needs no step at its end.
        let repeat = ramped_to.is_some_and(|p| p.to_bits() == v.to_bits());
        if m.time_s < until_s && !repeat {
            out.push(Control {
                time_s: m.time_s,
                controller: m.control,
                value: v,
            });
        }
        let entry = (m.control, m.time_s, m.value, v);
        match prev {
            Some(i) => last[i] = entry,
            None => last.push(entry),
        }
    }
    out
}

/// The engine's segment, in frames (`enth_engine::SEG`, 32; a test checks): ramps step at its boundaries, like
/// pitch curves.
const SEG_FRAMES: u64 = 32;

/// One note's pitch (lane PB): a fixed offset and a curve, in cents.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NotePitch {
    /// The fixed offset, cents.
    pub cents: Option<f64>,
    /// The note's own curve (times from the start of the clip).
    pub curve: Vec<PitchPoint>,
}

impl NotePitch {
    fn is_empty(&self) -> bool {
        self.cents.is_none() && self.curve.is_empty()
    }
}

/// A performance's pitch (lane PB): each note's own pitch and the bend of every note.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PerfPitch {
    /// Per note, in the order of [`Perf::notes`]; a note past the end has none.
    pub notes: Vec<NotePitch>,
    /// The bend curve, cents.
    pub bend: Vec<PitchPoint>,
    /// The bend range, semitones ([`DEFAULT_BEND_RANGE`] when `None`).
    pub bend_range: Option<f64>,
}

impl PerfPitch {
    /// No pitch data at all.
    pub fn is_empty(&self) -> bool {
        self.notes.iter().all(NotePitch::is_empty)
            && self.bend.is_empty()
            && self.bend_range.is_none()
    }

    /// Note `i`'s pitch (none past the end).
    pub fn note(&self, i: usize) -> Option<&NotePitch> {
        self.notes.get(i).filter(|n| !n.is_empty())
    }

    fn note_mut(&mut self, i: usize) -> &mut NotePitch {
        if self.notes.len() <= i {
            self.notes.resize_with(i + 1, NotePitch::default);
        }
        &mut self.notes[i]
    }

    /// The bend range in semitones.
    pub fn bend_range(&self) -> f64 {
        self.bend_range.unwrap_or(DEFAULT_BEND_RANGE)
    }
}

/// A point of a pressure or timbre curve (lane MPE): `value` at `time_s`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExprPoint {
    /// Seconds from the start of the clip.
    pub time_s: f64,
    /// Pressure 0-1, or timbre -1..1.
    pub value: f64,
}

/// One note's own pressure and timbre curves (lane MPE).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NoteExpr {
    /// Pressure, 0-1.
    pub pressure: Vec<ExprPoint>,
    /// Timbre, -1..1.
    pub timbre: Vec<ExprPoint>,
}

impl NoteExpr {
    fn is_empty(&self) -> bool {
        self.pressure.is_empty() && self.timbre.is_empty()
    }
}

/// A performance's pressure and timbre (lane MPE): each note's own curves and the curves of every note.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PerfExpr {
    /// Per note, in the order of [`Perf::notes`]; a note past the end has none.
    pub notes: Vec<NoteExpr>,
    /// The pressure of every note (channel 0, or an MPE zone's master).
    pub pressure: Vec<ExprPoint>,
    /// The timbre of every note.
    pub timbre: Vec<ExprPoint>,
}

impl PerfExpr {
    /// No pressure or timbre at all.
    pub fn is_empty(&self) -> bool {
        self.notes.iter().all(NoteExpr::is_empty)
            && self.pressure.is_empty()
            && self.timbre.is_empty()
    }

    /// Note `i`'s curves (none past the end).
    pub fn note(&self, i: usize) -> Option<&NoteExpr> {
        self.notes.get(i).filter(|n| !n.is_empty())
    }
}

/// A pressure value as the plugin plays MIDI pressure: `k / 127` for the nearest 7-bit `k`.
pub fn pressure_grid(value: f64) -> f32 {
    pressure_value(pressure_raw(value))
}

/// A timbre value as the plugin plays CC 74: the nearest 7-bit value's timbre.
pub fn timbre_grid(value: f64) -> f32 {
    timbre_value(timbre_raw(value))
}

fn expr_from_file(points: &[ValuePointFile]) -> Vec<ExprPoint> {
    points
        .iter()
        .map(|p| ExprPoint {
            time_s: p.time_s,
            value: p.value,
        })
        .collect()
}

fn expr_to_file(points: &[ExprPoint]) -> Vec<ValuePointFile> {
    points
        .iter()
        .map(|p| ValuePointFile {
            time_s: p.time_s,
            value: p.value,
        })
        .collect()
}

/// The steps that play a pressure or timbre curve from `from_s`: [`curve_moves`]'s sampling (every 32-frame segment
/// boundary, straight lines between points), each sample through `play` (the 7-bit grid for the performance's, the
/// value as it is for a note's own). A curve that stays at rest gives none.
fn expr_moves(
    points: &[ExprPoint],
    from_s: f64,
    until_s: f64,
    sample_rate: u32,
    play: fn(f64) -> f32,
) -> Vec<(f64, f32)> {
    // `curve_at` interpolates any unit: the values ride in its `cents` field as they are.
    let pts: Vec<PitchPoint> = points
        .iter()
        .map(|p| PitchPoint {
            time_s: p.time_s,
            cents: p.value,
        })
        .collect();
    let end_s = pts.last().map_or(from_s, |p| p.time_s);
    segment_moves(from_s, until_s, end_s, sample_rate, |t| {
        play(curve_at(&pts, t))
    })
}

/// A note's own pressure or timbre as it is (the plugin's CLAP note expressions carry any value; the importers' sums
/// of 7-bit values are exact in `f32`).
fn as_is(value: f64) -> f32 {
    value as f32
}

fn points_from_file(points: &[PitchPointFile]) -> Vec<PitchPoint> {
    points
        .iter()
        .map(|p| PitchPoint {
            time_s: p.time_s,
            cents: p.cents,
        })
        .collect()
}

fn points_to_file(points: &[PitchPoint]) -> Vec<PitchPointFile> {
    points
        .iter()
        .map(|p| PitchPointFile {
            time_s: p.time_s,
            cents: p.cents,
        })
        .collect()
}

/// Cents from `38.7`, `+38.7` or `38.7c`/`38.7ct`/`38.7cents`.
fn parse_cents(text: &str) -> Result<f64, CliError> {
    let t = text.trim();
    let lower = t.to_ascii_lowercase();
    let num = lower
        .strip_suffix("cents")
        .or_else(|| lower.strip_suffix("ct"))
        .or_else(|| lower.strip_suffix('c'))
        .unwrap_or(&lower);
    num.trim()
        .trim_start_matches('+')
        .parse::<f64>()
        .ok()
        .filter(|x| x.is_finite() && x.abs() <= MAX_CENTS)
        .ok_or_else(|| {
            bad_pitch(format!(
                "'{t}' is not a pitch offset in cents within +-{MAX_CENTS} (38.7, -50, +1200)"
            ))
        })
}

/// The performance flags of `render`, `describe`, `check`, `step` and `diff --describe`.
#[derive(Clone, Debug, Default, PartialEq, Eq, clap::Args)]
pub struct PerfArgs {
    /// The performance: a file, inline JSON (`enth schema perf`), `-` for stdin, or `note=A3,vel=100,hold=1.5s,dur=2.5s`.
    #[arg(long, value_name = "PERF")]
    pub perf: Option<String>,
    /// The note played (`C3`, `A#4`, or a MIDI number). Default C3.
    #[arg(long, value_name = "NOTE")]
    pub note: Option<String>,
    /// MIDI velocity 1-127. Default 100.
    #[arg(long, value_name = "VEL")]
    pub vel: Option<String>,
    /// How long the note is held (`1.5s`, `800ms`, or seconds). Default 1.5 s.
    #[arg(long, value_name = "TIME")]
    pub hold: Option<String>,
    /// Length of the clip (`3s`, or seconds); it must cover the release. Default 3 s, or hold + 1.5 s.
    #[arg(long, value_name = "TIME")]
    pub dur: Option<String>,
}

impl PerfArgs {
    /// No performance flag was given.
    pub fn is_empty(&self) -> bool {
        self.perf.is_none()
            && self.note.is_none()
            && self.vel.is_none()
            && self.hold.is_none()
            && self.dur.is_none()
    }
}

const BPM_HINT: &str = "--bpm takes beats per minute from 20 to 999 (default 140), like --bpm 174; a beat is a quarter note";

/// The tempo of `--bpm`: a number of beats per minute (an optional `bpm` suffix is allowed), 20 to 999.
pub fn parse_bpm(text: &str) -> Result<f64, CliError> {
    let t = text.trim();
    let number = t
        .strip_suffix("bpm")
        .or_else(|| t.strip_suffix("BPM"))
        .unwrap_or(t)
        .trim();
    let bpm: f64 = number.parse().map_err(|_| {
        error::usage(
            "bad_bpm",
            format!("'{t}' is not a tempo in beats per minute"),
            BPM_HINT,
        )
    })?;
    if !enth_render::tempo_is_valid(bpm) {
        return Err(error::usage(
            "bad_bpm",
            format!(
                "--bpm {t} is outside {}..={} beats per minute",
                enth_render::MIN_TEMPO_BPM,
                enth_render::MAX_TEMPO_BPM
            ),
            BPM_HINT,
        ));
    }
    Ok(bpm)
}

/// The name of a MIDI key (`48` is `C3`).
pub fn note_name(key: u8) -> String {
    let k = usize::from(key);
    format!("{}{}", NOTE_NAMES[k % 12], k as i32 / 12 - 1)
}

fn bad(message: impl Into<String>) -> CliError {
    error::usage("bad_perf", message, PERF_HINT)
}

fn bad_pitch(message: impl Into<String>) -> CliError {
    error::usage("bad_perf", message, PITCH_HINT)
}

fn bad_expr(message: impl Into<String>) -> CliError {
    error::usage("bad_perf", message, EXPR_HINT)
}

fn bad_control(message: impl Into<String>) -> CliError {
    error::usage("bad_perf", message, CONTROL_HINT)
}

fn parse_key(text: &str) -> Result<u8, CliError> {
    let t = text.trim();
    if let Ok(n) = t.parse::<u8>() {
        return if n <= 127 {
            Ok(n)
        } else {
            Err(bad(format!("note {n} is not a MIDI key (0-127)")))
        };
    }
    enth_params::units::note_number(t)
        .and_then(|m| u8::try_from(m).ok())
        .filter(|m| *m <= 127)
        .ok_or_else(|| {
            bad(format!(
                "'{t}' is not a note name (C3, A#4, Db2) or a MIDI key"
            ))
        })
}

fn parse_vel(text: &str) -> Result<u8, CliError> {
    let t = text.trim();
    t.parse::<u8>()
        .ok()
        .filter(|v| (1..=127).contains(v))
        .ok_or_else(|| {
            bad(format!(
                "velocity '{t}' is not a whole number from 1 to 127"
            ))
        })
}

/// Seconds from `1.5s`, `800ms` or a bare number of seconds.
pub(crate) fn parse_time(text: &str) -> Result<f64, CliError> {
    let t = text.trim();
    let lower = t.to_ascii_lowercase();
    let (num, scale) = if let Some(n) = lower.strip_suffix("ms") {
        (n, 0.001)
    } else if let Some(n) = lower.strip_suffix('s') {
        (n, 1.0)
    } else {
        (lower.as_str(), 1.0)
    };
    num.trim()
        .parse::<f64>()
        .ok()
        .filter(|x| x.is_finite() && *x >= 0.0)
        .map(|x| x * scale)
        .ok_or_else(|| bad(format!("'{t}' is not a time (1.5s, 800ms, or seconds)")))
}

impl Perf {
    /// The default performance: C3, velocity 100, held 1.5 s, in a 3 s clip.
    pub fn default_perf() -> Self {
        Perf {
            notes: vec![Note {
                key: Some(DEFAULT_NOTE),
                vel: Some(DEFAULT_VEL),
                on_s: 0.0,
                off_s: Some(DEFAULT_HOLD_S),
            }],
            dur_s: DEFAULT_DUR_S,
            source: Source::Default,
            pitch: PerfPitch::default(),
            expr: PerfExpr::default(),
            controls: Vec::new(),
            bpm: None,
            seed: None,
        }
    }

    /// An unknown performance for a clip of `dur_s` (decay, sustain and release cannot be read).
    pub fn unknown(dur_s: f64) -> Self {
        Perf {
            notes: Vec::new(),
            dur_s,
            source: Source::None,
            pitch: PerfPitch::default(),
            expr: PerfExpr::default(),
            controls: Vec::new(),
            bpm: None,
            seed: None,
        }
    }

    /// A performance inferred from audio: one note from 0, released at `off_s`.
    pub fn inferred(off_s: f64, dur_s: f64) -> Self {
        Perf {
            notes: vec![Note {
                key: None,
                vel: None,
                on_s: 0.0,
                off_s: Some(off_s),
            }],
            dur_s,
            source: Source::Inferred,
            pitch: PerfPitch::default(),
            expr: PerfExpr::default(),
            controls: Vec::new(),
            bpm: None,
            seed: None,
        }
    }

    /// The performance the flags describe, or `None` when no flag was given. `stdin` serves `--perf -`.
    pub fn from_args(args: &PerfArgs, stdin: &str) -> Result<Option<Perf>, CliError> {
        if args.is_empty() {
            return Ok(None);
        }
        let mut perf = match &args.perf {
            Some(text) => {
                let mut p = parse_perf_arg(text, stdin)?;
                p.source = Source::Flag;
                p
            }
            None => Perf::default_perf(),
        };
        let from_default = args.perf.is_none();
        let single = args.note.is_some() || args.vel.is_some() || args.hold.is_some();
        if single && perf.notes.len() != 1 {
            return Err(bad(
                "--note, --vel and --hold change a single-note performance; this one has several notes",
            ));
        }
        if let Some(n) = &args.note {
            perf.notes[0].key = Some(parse_key(n)?);
        }
        if let Some(v) = &args.vel {
            perf.notes[0].vel = Some(parse_vel(v)?);
        }
        if let Some(h) = &args.hold {
            let hold = parse_time(h)?;
            let on = perf.notes[0].on_s;
            perf.notes[0].off_s = Some(on + hold);
            if from_default && args.dur.is_none() {
                perf.dur_s = on + hold + DEFAULT_TAIL_S;
            }
        }
        if let Some(d) = &args.dur {
            perf.dur_s = parse_time(d)?;
        }
        perf.source = Source::Flag;
        perf.validate()?;
        Ok(Some(perf))
    }

    /// A performance from its JSON form.
    pub fn from_file(f: &PerfFile, source: Source) -> Result<Perf, CliError> {
        if let Some(s) = &f.schema
            && s != ids::PERF
        {
            return Err(bad(format!("schema '{s}' is not {}", ids::PERF)));
        }
        let notes = f
            .notes
            .iter()
            .map(|n| {
                let key = match &n.note {
                    NoteRef::Key(k) => parse_key(&k.to_string())?,
                    NoteRef::Name(s) => parse_key(s)?,
                };
                Ok(Note {
                    key: Some(key),
                    vel: Some(parse_vel(&n.vel.to_string())?),
                    on_s: n.on_s,
                    off_s: Some(n.off_s),
                })
            })
            .collect::<Result<Vec<_>, CliError>>()?;
        let mut pitch = PerfPitch {
            notes: f
                .notes
                .iter()
                .map(|n| NotePitch {
                    cents: n.cents,
                    curve: points_from_file(&n.pitch),
                })
                .collect(),
            bend: points_from_file(&f.bend),
            bend_range: f.bend_range,
        };
        if pitch.notes.iter().all(NotePitch::is_empty) {
            pitch.notes.clear();
        }
        let mut expr = PerfExpr {
            notes: f
                .notes
                .iter()
                .map(|n| NoteExpr {
                    pressure: expr_from_file(&n.pressure),
                    timbre: expr_from_file(&n.timbre),
                })
                .collect(),
            pressure: expr_from_file(&f.pressure),
            timbre: expr_from_file(&f.timbre),
        };
        if expr.notes.iter().all(NoteExpr::is_empty) {
            expr.notes.clear();
        }
        let controls = f
            .controls
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let control = c.control.trim().parse::<Controller>().map_err(|_| {
                    bad_control(format!(
                        "controls[{i}]: '{}' is not a control: macro1..macro8 or modwheel",
                        c.control
                    ))
                })?;
                Ok(ControlMove {
                    control,
                    time_s: c.time_s,
                    value: c.value,
                    ramp: c.ramp,
                })
            })
            .collect::<Result<Vec<_>, CliError>>()?;
        let p = Perf {
            notes,
            dur_s: f.dur_s,
            source,
            pitch,
            expr,
            controls,
            bpm: f.bpm,
            seed: f.seed,
        };
        p.validate()?;
        Ok(p)
    }

    fn validate(&self) -> Result<(), CliError> {
        if self.notes.is_empty() {
            return Err(bad("a performance needs at least one note"));
        }
        if !(self.dur_s.is_finite() && (MIN_DUR_S..=MAX_DUR_S).contains(&self.dur_s)) {
            return Err(bad(format!(
                "dur {} s is outside {MIN_DUR_S}..={MAX_DUR_S} s",
                self.dur_s
            )));
        }
        for (i, n) in self.notes.iter().enumerate() {
            let off = n.off_s.unwrap_or(n.on_s);
            if !(n.on_s.is_finite() && off.is_finite() && n.on_s >= 0.0 && off >= n.on_s) {
                return Err(bad(format!(
                    "note {i}: on {} s, off {off} s; times are finite and 0 <= on <= off",
                    n.on_s
                )));
            }
        }
        self.validate_pitch()?;
        self.validate_expr()?;
        self.validate_controls()?;
        if let Some(bpm) = self.bpm
            && !enth_render::tempo_is_valid(bpm)
        {
            return Err(bad(format!(
                "bpm {bpm} is outside {}..={} beats per minute",
                enth_render::MIN_TEMPO_BPM,
                enth_render::MAX_TEMPO_BPM
            )));
        }
        Ok(())
    }

    /// The control moves (lane PRF): finite times `>= 0`, values 0-1, each control's moves in time order, and a ramp
    /// only after an earlier move of its control.
    fn validate_controls(&self) -> Result<(), CliError> {
        let mut last: Vec<(Controller, f64)> = Vec::new();
        for (i, m) in self.controls.iter().enumerate() {
            if !(m.time_s.is_finite() && m.time_s >= 0.0) {
                return Err(bad_control(format!(
                    "controls[{i}] ({}): time {} s; times are finite and >= 0",
                    m.control, m.time_s
                )));
            }
            if !(m.value.is_finite() && (0.0..=1.0).contains(&m.value)) {
                return Err(bad_control(format!(
                    "controls[{i}] ({}): value {}; a control's position is 0 to 1",
                    m.control, m.value
                )));
            }
            if let Some((_, t)) = last.iter_mut().find(|(c, _)| *c == m.control) {
                if m.time_s < *t {
                    return Err(bad_control(format!(
                        "controls[{i}] ({}): time {} s comes before its previous move at {} s; give each control's moves in time order",
                        m.control, m.time_s, t
                    )));
                }
                *t = m.time_s;
            } else {
                if m.ramp {
                    return Err(bad_control(format!(
                        "controls[{i}] ({}): a ramp starts from the control's previous move, and this is its first",
                        m.control
                    )));
                }
                last.push((m.control, m.time_s));
            }
        }
        Ok(())
    }

    /// The tempo a render plays this performance at: `--bpm` when given (checked), else the performance's own, else
    /// 140.
    pub fn tempo(&self, flag: Option<&str>) -> Result<f64, CliError> {
        match flag {
            Some(text) => parse_bpm(text),
            None => Ok(self.bpm.unwrap_or(DEFAULT_TEMPO_BPM)),
        }
    }

    /// The render seed: `--seed` when given, else the performance's own, else the fixed default.
    pub fn render_seed(&self, flag: Option<u64>) -> u64 {
        flag.or(self.seed).unwrap_or(DEFAULT_SEED)
    }

    /// A note for a render of a patch that proposes the pitch-bend range `proposed` (lane BND, ADR-0009 B), when this
    /// performance bends (a `bend` curve) at another range. A render never reads the patch's range: it plays the
    /// performance's `bend_range` (2 unless given), what a capture recorded; but a plugin that adopted the patch's
    /// (a preset load, `enth rpp apply`) plays the same MIDI bend over its own range.
    pub fn bend_range_note(&self, proposed: Option<u8>) -> Option<String> {
        let r = proposed?;
        let played = self.pitch.bend_range();
        if self.pitch.bend.is_empty() || played == f64::from(r) {
            return None;
        }
        let there = if r == 0 {
            "ignores pitch bend; to render that, leave the bend out".to_owned()
        } else {
            format!(
                "plays the same MIDI bend over +-{r} semitones; to render that, give the performance \"bend_range\": {r} \
                 (`enth perf from-midi --bend-range {r}` for a phrase from MIDI)"
            )
        };
        Some(format!(
            "the patch proposes a pitch-bend range of +-{r} semitones, and this performance reads its bend at +-{played}: \
             the render plays the performance's range, but a plugin that adopted the patch's (a preset load, `enth rpp \
             apply`) {there}"
        ))
    }

    /// This performance as it was played at `bpm` and `seed` (lane PRF): what a WAV's chunk and a clip's manifest
    /// record. A tempo or seed that is the default is left out, so a default render's chunk is what it always was.
    #[must_use]
    pub fn played(&self, bpm: f64, seed: u64) -> Perf {
        let mut p = self.clone();
        p.bpm = (bpm.to_bits() != DEFAULT_TEMPO_BPM.to_bits()).then_some(bpm);
        p.seed = (seed != DEFAULT_SEED).then_some(seed);
        p
    }

    /// The pressure and timbre curves (lane MPE): finite times `>= 0` in order, pressure 0 to 1, timbre -1 to 1.
    fn validate_expr(&self) -> Result<(), CliError> {
        let e = &self.expr;
        if e.notes.len() > self.notes.len() {
            return Err(bad_expr(format!(
                "pressure or timbre for {} notes, but the performance has {}",
                e.notes.len(),
                self.notes.len()
            )));
        }
        let curve_ok = |what: &str, points: &[ExprPoint], lo: f64| {
            let mut last = 0.0f64;
            for (k, pt) in points.iter().enumerate() {
                if !(pt.time_s.is_finite() && pt.time_s >= 0.0 && pt.time_s >= last) {
                    return Err(bad_expr(format!(
                        "{what} point {k}: time {} s; times are finite, >= 0 and in order",
                        pt.time_s
                    )));
                }
                last = pt.time_s;
                if !(pt.value.is_finite() && (lo..=1.0).contains(&pt.value)) {
                    return Err(bad_expr(format!(
                        "{what} point {k}: {}; the values run {lo} to 1",
                        pt.value
                    )));
                }
            }
            Ok(())
        };
        curve_ok("pressure", &e.pressure, 0.0)?;
        curve_ok("timbre", &e.timbre, -1.0)?;
        for (i, n) in e.notes.iter().enumerate() {
            curve_ok(&format!("note {i} pressure"), &n.pressure, 0.0)?;
            curve_ok(&format!("note {i} timbre"), &n.timbre, -1.0)?;
        }
        Ok(())
    }

    /// The pitch data: finite numbers, curves in time order, offsets within +-9600 cents, the bend within its range.
    fn validate_pitch(&self) -> Result<(), CliError> {
        let p = &self.pitch;
        if p.notes.len() > self.notes.len() {
            return Err(bad_pitch(format!(
                "pitch data for {} notes, but the performance has {}",
                p.notes.len(),
                self.notes.len()
            )));
        }
        let curve_ok = |what: &str, points: &[PitchPoint], limit: f64, base: f64| {
            let mut last = 0.0f64;
            for (k, pt) in points.iter().enumerate() {
                if !(pt.time_s.is_finite() && pt.time_s >= 0.0 && pt.time_s >= last) {
                    return Err(bad_pitch(format!(
                        "{what} point {k}: time {} s; times are finite, >= 0 and in order",
                        pt.time_s
                    )));
                }
                last = pt.time_s;
                if !(pt.cents.is_finite() && (base + pt.cents).abs() <= limit) {
                    return Err(bad_pitch(format!(
                        "{what} point {k}: {} cents{}; the limit is +-{limit} cents",
                        pt.cents,
                        if base == 0.0 {
                            String::new()
                        } else {
                            format!(" on top of {base} cents")
                        }
                    )));
                }
            }
            Ok(())
        };
        for (i, n) in p.notes.iter().enumerate() {
            let cents = n.cents.unwrap_or(0.0);
            if !(cents.is_finite() && cents.abs() <= MAX_CENTS) {
                return Err(bad_pitch(format!(
                    "note {i}: cents {cents} is outside +-{MAX_CENTS}"
                )));
            }
            curve_ok(&format!("note {i} pitch"), &n.curve, MAX_CENTS, cents)?;
        }
        let range = p.bend_range();
        if !(range.is_finite() && range > 0.0 && range <= f64::from(MAX_PITCH_OFFSET)) {
            return Err(bad_pitch(format!(
                "bend_range {range} is outside 0 < range <= {MAX_PITCH_OFFSET} semitones"
            )));
        }
        curve_ok("bend", &p.bend, range * 100.0, 0.0).map_err(|e| {
            if p.bend.iter().any(|pt| pt.cents.abs() > range * 100.0) {
                bad_pitch(format!(
                    "the bend goes beyond its range of +-{range} semitones: raise bend_range (and the plugin's) or bend less"
                ))
            } else {
                e
            }
        })
    }

    /// The JSON form (`enth.perf/1`). Only for complete performances (flag, default, wav).
    pub fn to_file(&self) -> PerfFile {
        PerfFile {
            schema: Some(ids::PERF.to_owned()),
            notes: self
                .notes
                .iter()
                .enumerate()
                .map(|(i, n)| {
                    let pitch = self.pitch.note(i);
                    let expr = self.expr.note(i);
                    PerfNote {
                        note: NoteRef::Name(note_name(n.key.unwrap_or(DEFAULT_NOTE))),
                        vel: n.vel.unwrap_or(DEFAULT_VEL),
                        on_s: n.on_s,
                        off_s: n.off_s.unwrap_or(self.dur_s),
                        cents: pitch.and_then(|p| p.cents),
                        pitch: pitch.map_or_else(Vec::new, |p| points_to_file(&p.curve)),
                        pressure: expr.map_or_else(Vec::new, |e| expr_to_file(&e.pressure)),
                        timbre: expr.map_or_else(Vec::new, |e| expr_to_file(&e.timbre)),
                    }
                })
                .collect(),
            dur_s: self.dur_s,
            bend: points_to_file(&self.pitch.bend),
            bend_range: self.pitch.bend_range,
            pressure: expr_to_file(&self.expr.pressure),
            timbre: expr_to_file(&self.expr.timbre),
            controls: self
                .controls
                .iter()
                .map(|m| ControlMoveFile {
                    control: m.control.to_string(),
                    time_s: m.time_s,
                    value: m.value,
                    ramp: m.ramp,
                })
                .collect(),
            bpm: self.bpm,
            seed: self.seed,
        }
    }

    /// What commands print.
    pub fn to_out(&self) -> PerfOut {
        PerfOut {
            source: self.source.name().to_owned(),
            dur_s: self.dur_s,
            notes: self
                .notes
                .iter()
                .map(|n| NoteOut {
                    note: n.key.map(note_name),
                    vel: n.vel,
                    on_s: n.on_s,
                    off_s: n.off_s,
                })
                .collect(),
            why_missing: (self.source == Source::None).then(|| {
                "the WAV has no enth chunk and no note-off was found in the audio: pass --perf (or render with enth)"
                    .to_owned()
            }),
        }
    }

    /// The render performance. Only for complete performances. Pitch curves become step moves at every segment
    /// boundary at 48 kHz ([`curve_moves`]); the bend is rounded to the 14-bit grid of its range.
    pub fn to_render(&self) -> Performance {
        let sr = DEFAULT_SAMPLE_RATE;
        let range = self.pitch.bend_range();
        let bends = curve_moves(&self.pitch.bend, 0.0, 0.0, self.dur_s, sr, |st| {
            bend_semitones(bend_value(st, range), range as f32)
        })
        .into_iter()
        .map(|(time_s, semitones)| Bend { time_s, semitones })
        .collect();
        let mut note_pitch = Vec::new();
        for (i, n) in self.notes.iter().enumerate() {
            let Some(p) = self.pitch.note(i) else {
                continue;
            };
            let moves = curve_moves(
                &p.curve,
                p.cents.unwrap_or(0.0),
                n.on_s,
                self.dur_s,
                sr,
                |st| st as f32,
            );
            note_pitch.extend(
                moves
                    .into_iter()
                    .map(|(time_s, semitones)| RenderNotePitch {
                        time_s,
                        note: i,
                        semitones,
                    }),
            );
        }
        let channel = |points: &[ExprPoint], grid: fn(f64) -> f32| -> Vec<ChannelExpression> {
            expr_moves(points, 0.0, self.dur_s, sr, grid)
                .into_iter()
                .map(|(time_s, value)| ChannelExpression { time_s, value })
                .collect()
        };
        let mut note_pressure = Vec::new();
        let mut note_timbre = Vec::new();
        for (i, n) in self.notes.iter().enumerate() {
            let Some(e) = self.expr.note(i) else {
                continue;
            };
            for (points, out) in [
                (&e.pressure, &mut note_pressure),
                (&e.timbre, &mut note_timbre),
            ] {
                out.extend(
                    expr_moves(points, n.on_s, self.dur_s, sr, as_is)
                        .into_iter()
                        .map(|(time_s, value)| NoteExpression {
                            time_s,
                            note: i,
                            value,
                        }),
                );
            }
        }
        Performance {
            pressure: channel(&self.expr.pressure, pressure_grid),
            timbre: channel(&self.expr.timbre, timbre_grid),
            note_pressure,
            note_timbre,
            notes: self
                .notes
                .iter()
                .map(|n| {
                    RenderNote::new(
                        n.key.unwrap_or(DEFAULT_NOTE),
                        f32::from(n.vel.unwrap_or(DEFAULT_VEL)) / 127.0,
                        n.on_s,
                        n.off_s.unwrap_or(self.dur_s),
                    )
                })
                .collect(),
            duration_s: self.dur_s,
            bends,
            note_pitch,
            controls: control_moves(&self.controls, self.dur_s, sr),
            tempo_bpm: self.bpm.unwrap_or(DEFAULT_TEMPO_BPM),
            ..Performance::default()
        }
    }

    /// The note timing the analysis reads the envelope against: the first note (the earliest note-on, ties in
    /// order) and its note-off, `None` when that is unknown. It is the rule of [`enth_solver::note_timing`], which
    /// `measure` applies to a patch, so a WAV that `render` wrote is analysed like the patch it came from.
    pub fn timing(&self) -> NoteTiming {
        let first = self
            .notes
            .iter()
            .enumerate()
            .min_by(|(i, a), (j, b)| a.on_s.total_cmp(&b.on_s).then(i.cmp(j)))
            .map(|(_, n)| n);
        match first {
            Some(n) => NoteTiming {
                on_s: n.on_s,
                off_s: n.off_s,
            },
            None => NoteTiming::unknown_off(),
        }
    }
}

/// Parse the value of `--perf`.
fn parse_perf_arg(text: &str, stdin: &str) -> Result<Perf, CliError> {
    let t = text.trim();
    if t == "-" {
        return parse_json(stdin, "stdin");
    }
    if t.starts_with('{') {
        return parse_json(t, "--perf");
    }
    let path = Path::new(t);
    if t.contains('=') && !path.exists() {
        return parse_short(t);
    }
    let bytes = crate::patchio::read_bytes(path)?;
    parse_json(&String::from_utf8_lossy(&bytes), t)
}

fn parse_json(text: &str, from: &str) -> Result<Perf, CliError> {
    let f: PerfFile = serde_json::from_str(text.trim())
        .map_err(|e| bad(format!("{from} is not an enth.perf/1 object: {e}")))?;
    Perf::from_file(&f, Source::Flag)
}

/// `note=A3,vel=100,hold=1.5s,dur=2.5s` (any subset; the rest from the default).
fn parse_short(text: &str) -> Result<Perf, CliError> {
    let mut p = Perf::default_perf();
    let mut dur_given = false;
    let mut hold = None;
    for pair in text.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let (k, v) = pair
            .split_once('=')
            .ok_or_else(|| bad(format!("'{pair}' is not key=value")))?;
        match k.trim().to_ascii_lowercase().as_str() {
            "note" => p.notes[0].key = Some(parse_key(v)?),
            "vel" | "velocity" => p.notes[0].vel = Some(parse_vel(v)?),
            "hold" => hold = Some(parse_time(v)?),
            "dur" | "duration" => {
                p.dur_s = parse_time(v)?;
                dur_given = true;
            }
            "cents" => p.pitch.note_mut(0).cents = Some(parse_cents(v)?),
            other => {
                return Err(bad(format!(
                    "unknown performance key '{other}'; the keys are note, vel, hold, dur, cents"
                )));
            }
        }
    }
    if let Some(h) = hold {
        p.notes[0].off_s = Some(h);
        if !dur_given {
            p.dur_s = h + DEFAULT_TAIL_S;
        }
    }
    p.source = Source::Flag;
    p.validate()?;
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(perf: Option<&str>, note: Option<&str>, hold: Option<&str>) -> PerfArgs {
        PerfArgs {
            perf: perf.map(str::to_owned),
            note: note.map(str::to_owned),
            hold: hold.map(str::to_owned),
            ..PerfArgs::default()
        }
    }

    #[test]
    fn names_and_keys() {
        assert_eq!(note_name(48), "C3");
        assert_eq!(note_name(69), "A4");
        assert_eq!(note_name(0), "C-1");
        assert_eq!(parse_key("A#4").unwrap(), 70);
        assert_eq!(parse_key("60").unwrap(), 60);
        assert_eq!(parse_key("H2").unwrap_err().code(), "bad_perf");
    }

    /// RVB F6 (2026-12-20): a ramp that starts far past the clip overflowed its first segment boundary (a panic in a
    /// debug build; in a release one the boundary wrapped to 0 and drove macro 1 to -1 from the clip's start). Past the
    /// clip it plays nothing; with no end to the clip, a boundary past `u64` ends the ramp and its end still plays.
    #[test]
    fn a_ramp_far_past_the_clip_plays_nothing() {
        let macro1 = Controller::Macro(enth_patch::MacroIndex::new(0).unwrap());
        let m = |time_s: f64, value: f64, ramp: bool| ControlMove {
            control: macro1,
            time_s,
            value,
            ramp,
        };
        let far = [m(1e15, 0.0, false), m(2e15, 1.0, true)];
        assert_eq!(control_moves(&far, 3.0, 48_000), Vec::<Control>::new());
        let step = |time_s: f64, value: f32| Control {
            time_s,
            controller: macro1,
            value,
        };
        assert_eq!(
            control_moves(&far, f64::INFINITY, 48_000),
            [step(1e15, 0.0), step(2e15, 1.0)]
        );
    }

    #[test]
    fn the_three_forms_agree() {
        let short = Perf::from_args(
            &args(Some("note=A3,vel=90,hold=1.5s,dur=2s"), None, None),
            "",
        )
        .unwrap()
        .unwrap();
        let json = r#"{"notes":[{"note":"A3","vel":90,"on_s":0,"off_s":1.5}],"dur_s":2}"#;
        let inline = Perf::from_args(&args(Some(json), None, None), "")
            .unwrap()
            .unwrap();
        let piped = Perf::from_args(&args(Some("-"), None, None), json)
            .unwrap()
            .unwrap();
        assert_eq!(short, inline);
        assert_eq!(inline, piped);
        assert_eq!(short.notes[0].key, Some(57));
        assert_eq!(short.source, Source::Flag);
    }

    #[test]
    fn hold_alone_extends_the_default_clip() {
        let p = Perf::from_args(&args(None, Some("E2"), Some("3s")), "")
            .unwrap()
            .unwrap();
        assert_eq!(p.notes[0].off_s, Some(3.0));
        assert_eq!(p.dur_s, 4.5);
        assert_eq!(p.timing(), NoteTiming::held(3.0));
    }

    #[test]
    fn timing_is_the_solvers_rule_for_the_first_note() {
        let note = |key, on_s, off_s| Note {
            key: Some(key),
            vel: Some(100),
            on_s,
            off_s,
        };
        let p = Perf {
            notes: vec![
                note(60, 0.5, Some(1.0)),
                note(62, 0.25, Some(2.0)),
                note(64, 0.25, Some(3.0)),
            ],
            dur_s: 3.0,
            source: Source::Flag,
            pitch: PerfPitch::default(),
            expr: PerfExpr::default(),
            controls: Vec::new(),
            bpm: None,
            seed: None,
        };
        // The earliest note-on (ties in order) and its own note-off, not the last one.
        assert_eq!(
            p.timing(),
            NoteTiming {
                on_s: 0.25,
                off_s: Some(2.0)
            }
        );
        assert_eq!(p.timing(), enth_solver::note_timing(&p.to_render()));
        assert_eq!(Perf::unknown(2.0).timing(), NoteTiming::unknown_off());
    }

    #[test]
    fn bad_values_are_usage_errors() {
        for bad in [
            "note=Z9",
            "hold=-1s",
            "dur=1000s",
            "colour=red",
            "{\"notes\":[]}",
        ] {
            let e = Perf::from_args(&args(Some(bad), None, None), "").unwrap_err();
            assert_eq!((e.code(), e.exit()), ("bad_perf", 2), "{bad}");
        }
    }

    #[test]
    fn round_trips_through_its_json() {
        let p = Perf::default_perf();
        let back = Perf::from_file(&p.to_file(), Source::Default).unwrap();
        assert_eq!(back, p);
        assert_eq!(p.to_render().notes[0].key, DEFAULT_NOTE);
    }

    #[test]
    fn pitch_round_trips_and_plays_as_moves() {
        let text = r#"{"notes":[{"note":"A3","on_s":0.1,"off_s":1,"cents":38.71},
                                {"note":"E4","on_s":0,"off_s":1,"pitch":[{"time_s":0.2,"cents":0},{"time_s":0.3,"cents":-50}]}],
                       "bend":[{"time_s":0.5,"cents":0},{"time_s":0.5,"cents":120}],"bend_range":12,"dur_s":1.5}"#;
        let p = Perf::from_args(&args(Some(text), None, None), "")
            .unwrap()
            .unwrap();
        assert_eq!(
            Perf::from_file(&p.to_file(), Source::Flag).unwrap().pitch,
            p.pitch
        );
        let r = p.to_render();
        // Note 0: one fixed move at its note-on.
        let n0: Vec<_> = r.note_pitch.iter().filter(|m| m.note == 0).collect();
        assert_eq!(n0.len(), 1);
        assert_eq!((n0[0].time_s, n0[0].semitones), (0.1, 0.3871));
        // Note 1: a ramp of 100 ms at one move per 32 frames, ending at -0.5.
        let n1: Vec<_> = r.note_pitch.iter().filter(|m| m.note == 1).collect();
        assert_eq!(n1.len(), 150);
        assert_eq!(n1.last().unwrap().semitones, -0.5);
        // The bend: one step, on the 14-bit grid of +-12 semitones.
        assert_eq!(r.bends.len(), 1);
        assert_eq!(
            r.bends[0].semitones,
            bend_semitones(bend_value(1.2, 12.0), 12.0)
        );
        // Without pitch, nothing is added: the old file shape and the old render.
        let plain = Perf::default_perf();
        let f = serde_json::to_string(&plain.to_file()).unwrap();
        assert!(!f.contains("cents") && !f.contains("bend"), "{f}");
        assert!(plain.to_render().bends.is_empty() && plain.to_render().note_pitch.is_empty());
    }

    #[test]
    fn pressure_and_timbre_round_trip_and_play_as_moves() {
        let text = r#"{"notes":[{"note":"A3","on_s":0,"off_s":1,"pressure":[{"time_s":0.25,"value":0.3}]},
                                {"note":"E4","on_s":0.5,"off_s":1,"timbre":[{"time_s":0.5,"value":0},{"time_s":0.6,"value":-1}]}],
                       "pressure":[{"time_s":0.5,"value":0},{"time_s":0.5,"value":0.5}],
                       "timbre":[{"time_s":0,"value":0.5}],"dur_s":1.5}"#;
        let p = Perf::from_args(&args(Some(text), None, None), "")
            .unwrap()
            .unwrap();
        assert_eq!(
            Perf::from_file(&p.to_file(), Source::Flag).unwrap().expr,
            p.expr
        );
        let r = p.to_render();
        // The performance's values sit on the 7-bit grid the plugin hears: 0.5 is 64/127, timbre 0.5 is 96 (32/63).
        assert_eq!(
            r.pressure
                .iter()
                .map(|m| (m.time_s, m.value))
                .collect::<Vec<_>>(),
            [(0.5, 64.0 / 127.0)]
        );
        assert_eq!(r.timbre.len(), 1);
        assert_eq!((r.timbre[0].time_s, r.timbre[0].value), (0.0, 32.0 / 63.0));
        // A note's own values as they are: 0.3 from 0.25 s (sampled at the first segment boundary at or after it).
        assert_eq!(r.note_pressure.len(), 1);
        assert_eq!(r.note_pressure[0].note, 0);
        assert_eq!(r.note_pressure[0].value, 0.3);
        // Note 1's timbre: a 100 ms line to -1 at one move per 32 frames, from its note-on.
        let n1: Vec<_> = r.note_timbre.iter().filter(|m| m.note == 1).collect();
        assert_eq!(n1.len(), 150);
        assert_eq!(n1.last().unwrap().value, -1.0);
        assert!(n1[0].time_s > 0.5);
        // Without them nothing is added: the old file shape and the old render.
        let plain = Perf::default_perf();
        let f = serde_json::to_string(&plain.to_file()).unwrap();
        assert!(!f.contains("pressure") && !f.contains("timbre"), "{f}");
        let r = plain.to_render();
        assert!(r.pressure.is_empty() && r.timbre.is_empty());
        assert!(r.note_pressure.is_empty() && r.note_timbre.is_empty());
        // Bad values and times are usage errors.
        for bad in [
            r#"{"notes":[{"note":"A3","on_s":0,"off_s":1}],"pressure":[{"time_s":0,"value":1.5}],"dur_s":2}"#,
            r#"{"notes":[{"note":"A3","on_s":0,"off_s":1}],"timbre":[{"time_s":0,"value":-1.01}],"dur_s":2}"#,
            r#"{"notes":[{"note":"A3","on_s":0,"off_s":1,"timbre":[{"time_s":0.5,"value":0},{"time_s":0.4,"value":0}]}],"dur_s":2}"#,
            r#"{"notes":[{"note":"A3","on_s":0,"off_s":1,"pressure":[{"time_s":0,"value":0,"shape":"x"}]}],"dur_s":2}"#,
        ] {
            let e = Perf::from_args(&args(Some(bad), None, None), "").unwrap_err();
            assert_eq!(e.code(), "bad_perf", "{bad}");
        }
    }

    #[test]
    fn the_short_form_takes_cents() {
        let p = Perf::from_args(&args(Some("note=A3,cents=+38.7"), None, None), "")
            .unwrap()
            .unwrap();
        assert_eq!(p.pitch.note(0).and_then(|n| n.cents), Some(38.7));
        for (text, cents) in [("-50c", -50.0), ("12ct", 12.0), ("1200cents", 1200.0)] {
            assert_eq!(parse_cents(text).unwrap(), cents, "{text}");
        }
        for bad in ["cents=lots", "cents=9601", "cents=nan"] {
            let e = Perf::from_args(&args(Some(bad), None, None), "").unwrap_err();
            assert_eq!(e.code(), "bad_perf", "{bad}");
        }
    }
}
