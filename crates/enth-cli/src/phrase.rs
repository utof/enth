//! **Owner: lane CAP** (2026-12-14), extracted from lane PRF's `enth perf from-midi`. MIDI events already placed in
//! seconds, turned into a performance's notes, pitch and mod-wheel moves the way the plugin plays MIDI
//! (`enth-plugin`'s `notes.rs`). Both readers use it: `enth perf from-midi` (a Standard MIDI File, timed by its tempo
//! map) and `enth perf from-reaper` (a capture REAPER's own API timed), so the CLI cannot read MIDI two ways.
//!
//! - **Notes.** A note-off ends the oldest open note of its source (a file's track, a REAPER item), channel and key.
//!   A note that started before the window and still sounds at its start is held at the start: left out, or started
//!   at 0 ([`Window::start_held`]); a note-off past the window's end is kept (the clip ends with the note held); a
//!   note never released is held to the end.
//! - **Pitch bend** on the plugin's 14-bit mapping (`bend_semitones`): when every note kept is on one channel, its
//!   bends become the performance's `bend`; otherwise each note gets its own channel's bends as its `pitch` curve.
//!   CC 121 centres its channel. The bend in effect at the window's start is carried (a DAW chases it). A change
//!   may carry a shape towards the next change of its lane ([`Shape`], REAPER's CC shapes): a step (a Standard MIDI
//!   File has only steps), a straight line in 14-bit values, or a curve sampled every [`CURVE_STEP_S`].
//! - **The mod wheel**: CC 1 on any channel, `value / 127`, its value at the window's start included; shapes as
//!   for the bend (a straight line is a `ramp` move).
//! - Everything else in the window is counted by kind (`dropped`).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use enth_dsp::util::math;
use enth_render::{Controller, PitchPoint, bend_semitones};

use crate::midi::Kind;
use crate::perf::{ControlMove, DEFAULT_TAIL_S, MAX_DUR_S, MIN_DUR_S, Note, NotePitch, PerfPitch};

/// How a curve shape is sampled: a point every 5 ms.
pub const CURVE_STEP_S: f64 = 0.005;

/// The shape from a change to the next change of its lane (REAPER's MIDI CC shapes, `MIDI_GetAllEvts`'s flags).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// Hold the value until the next change (REAPER's "square", every Standard MIDI File event).
    Step,
    /// A straight line in the lane's values (14-bit bend, 7-bit CC).
    Linear,
    /// A curve REAPER draws but does not document; sampled with [`curve`] (an approximation the receipt names).
    Curve(CurveKind),
}

/// REAPER's curved CC shapes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CurveKind {
    /// "Slow start/end".
    SlowStartEnd,
    /// "Fast start".
    FastStart,
    /// "Fast end".
    FastEnd,
    /// "Bezier", with REAPER's tension (-1 to 1).
    Bezier(f64),
}

impl Shape {
    /// The shape in a `MIDI_GetAllEvts` flag byte (bits 4-7): 0 square, 1 linear, 2 slow start/end, 3 fast start,
    /// 4 fast end, 5 bezier (with `tension`); anything else is a step.
    pub fn from_reaper_flags(flags: u8, tension: f64) -> Shape {
        match (flags >> 4) & 0x0f {
            1 => Shape::Linear,
            2 => Shape::Curve(CurveKind::SlowStartEnd),
            3 => Shape::Curve(CurveKind::FastStart),
            4 => Shape::Curve(CurveKind::FastEnd),
            5 => Shape::Curve(CurveKind::Bezier(tension)),
            _ => Shape::Step,
        }
    }

    fn is_step(self) -> bool {
        self == Shape::Step
    }
}

/// The fraction (0 to 1) of the way from one value to the next at `x` (0 to 1) along a curve. REAPER does not
/// document its curves; these are smooth stand-ins with the named character (a cosine S, a quadratic ease out and
/// in, and a quadratic Bezier bent by the tension), and a capture that uses them says so.
pub fn curve(kind: CurveKind, x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    match kind {
        CurveKind::SlowStartEnd => 0.5 - 0.5 * math::cos(core::f64::consts::PI * x),
        CurveKind::FastStart => 1.0 - (1.0 - x) * (1.0 - x),
        CurveKind::FastEnd => x * x,
        CurveKind::Bezier(tension) => {
            // A quadratic Bezier from (0, 0) to (1, 1) whose control point moves along the other diagonal with the
            // tension; solved for the time parameter of x.
            let t = tension.clamp(-1.0, 1.0);
            let (cx, cy) = (0.5 - 0.5 * t, 0.5 + 0.5 * t);
            let a = 1.0 - 2.0 * cx;
            let u = if a.abs() < 1e-12 {
                x
            } else {
                (-cx + (cx * cx + a * x).max(0.0).sqrt()) / a
            };
            2.0 * (1.0 - u) * u * cy + u * u
        }
    }
}

/// One MIDI event in seconds, with where it came from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    /// Seconds on the source's time line.
    pub t: f64,
    /// What it is.
    pub kind: Kind,
    /// Its shape towards the next change of its lane (a step for a Standard MIDI File).
    pub shape: Shape,
}

/// A note as read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    /// The source it came from (a file's track, a capture's item), from 0.
    pub source: usize,
    pub channel: u8,
    pub key: u8,
    pub vel: u8,
    /// Note-on, seconds.
    pub on: f64,
    /// Note-off, seconds; `None`: never released.
    pub off: Option<f64>,
    /// Source order (source, then position), for ties.
    pub order: (usize, usize),
}

/// One change of a lane (a channel's bend, the mod wheel): its time, value and shape towards the next change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    pub t: f64,
    pub value: u16,
    pub shape: Shape,
}

/// Every note, bend, mod-wheel move and other event of the sources read, in seconds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Phrase {
    /// The notes, in source order.
    pub spans: Vec<Span>,
    /// Each channel's bend changes, in time order (sources in order at one time).
    pub bends: BTreeMap<u8, Vec<Change>>,
    /// CC 1 changes of every channel: `(change, order)`, in time order.
    pub wheel: Vec<(Change, (usize, usize))>,
    /// What the performance cannot carry: `(time, what)`.
    pub other: Vec<(f64, String)>,
    /// The last event's time (s).
    pub last_s: f64,
}

impl Phrase {
    /// Reads one source's events, in the source's order (`source` numbers it). Call [`Phrase::finish`] after the
    /// last source.
    pub fn read(&mut self, source: usize, events: impl IntoIterator<Item = Event>) {
        let mut open: BTreeMap<(u8, u8), VecDeque<usize>> = BTreeMap::new();
        for (ei, e) in events.into_iter().enumerate() {
            self.last_s = self.last_s.max(e.t);
            let order = (source, ei);
            match e.kind {
                Kind::NoteOn { channel, key, vel } => {
                    open.entry((channel, key))
                        .or_default()
                        .push_back(self.spans.len());
                    self.spans.push(Span {
                        source,
                        channel,
                        key,
                        vel,
                        on: e.t,
                        off: None,
                        order,
                    });
                }
                Kind::NoteOff { channel, key } => {
                    if let Some(i) = open.get_mut(&(channel, key)).and_then(VecDeque::pop_front) {
                        self.spans[i].off = Some(e.t);
                    }
                }
                Kind::Bend { channel, value } => {
                    self.bends.entry(channel).or_default().push(Change {
                        t: e.t,
                        value,
                        shape: e.shape,
                    });
                }
                Kind::Cc {
                    channel, cc: 121, ..
                } => self.bends.entry(channel).or_default().push(Change {
                    t: e.t,
                    value: 8192,
                    shape: Shape::Step,
                }),
                Kind::Cc { cc: 1, value, .. } => self.wheel.push((
                    Change {
                        t: e.t,
                        value: u16::from(value),
                        shape: e.shape,
                    },
                    order,
                )),
                Kind::Cc { cc, .. } => self.other.push((e.t, format!("CC {cc}"))),
                Kind::Program { .. } => self.other.push((e.t, "program change".to_owned())),
                Kind::ChannelPressure { .. } => {
                    self.other.push((e.t, "channel pressure".to_owned()));
                }
                Kind::KeyPressure { .. } => self.other.push((e.t, "key pressure".to_owned())),
                Kind::Sysex => self.other.push((e.t, "system exclusive".to_owned())),
                Kind::Meta(ty) => self.other.push((e.t, meta_name(ty))),
                Kind::Tempo(_) => {}
            }
        }
    }

    /// Puts the bends of every source per channel, and the mod wheel, in time order (a stable sort keeps source
    /// order at one time).
    pub fn finish(&mut self) {
        for b in self.bends.values_mut() {
            b.sort_by(|x, y| x.t.total_cmp(&y.t));
        }
        self.wheel
            .sort_by(|(x, ox), (y, oy)| x.t.total_cmp(&y.t).then(ox.cmp(oy)));
    }
}

/// The name of a meta event type.
pub fn meta_name(ty: u8) -> String {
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

/// The window a performance is cut from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    /// Where it starts (s on the sources' time line): the performance's time 0.
    pub start_s: f64,
    /// Its length (s); `None`: to the last note-off in it plus 1.5 s.
    pub dur_s: Option<f64>,
    /// Start a note held across the window's start at 0 (else leave it out).
    pub start_held: bool,
    /// The bend range, semitones.
    pub bend_range: f64,
}

/// Why a window makes no performance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BuildError {
    /// Without a length, the phrase with its tail runs `dur_s`, past [`MAX_DUR_S`].
    TooLong { dur_s: f64 },
    /// No note in the window, which ends at `end_s`.
    NoNotes { end_s: f64 },
}

/// A performance's parts, cut from a [`Phrase`].
#[derive(Clone, Debug, PartialEq)]
pub struct Built {
    /// The notes, in the order played (ties in source order).
    pub notes: Vec<Note>,
    /// The spans kept, in the order of `notes`.
    pub kept: Vec<Span>,
    /// The bend (`bend`) or each note's curve (`pitch`).
    pub pitch: PerfPitch,
    /// `none`, `bend` or `pitch`.
    pub bend_kind: &'static str,
    /// Bend changes carried (the value at the start included).
    pub bend_changes: usize,
    /// Mod-wheel moves (the value at the start included).
    pub wheel: Vec<ControlMove>,
    /// The length (s).
    pub dur_s: f64,
    /// The channels (0-15) of the notes kept.
    pub channels: BTreeSet<u8>,
    /// Notes held across the window's start.
    pub held_at_start: usize,
    /// Of those, the ones started at 0.
    pub started_at_zero: usize,
    /// Notes whose note-off is past the window's end.
    pub held_past_end: usize,
    /// Notes never released.
    pub never_released: usize,
    /// What the performance cannot carry, inside the window: what, count.
    pub dropped: BTreeMap<String, usize>,
    /// Curved shapes sampled (bends and the wheel), changes.
    pub curves: usize,
}

fn semitones(value: u16, range: f64) -> f64 {
    f64::from(bend_semitones(value, range as f32))
}

/// A lane's value at `t`: the last change at or before `t`, followed along its shape to the next change. Values
/// between two 14-bit (or 7-bit) values are rounded to a whole one, as a DAW sends them. `rest` is the value
/// before the first change.
pub fn value_at(changes: &[Change], t: f64, rest: u16) -> u16 {
    let Some(i) = changes.iter().rposition(|c| c.t <= t) else {
        return rest;
    };
    let c = changes[i];
    match (c.shape, changes.get(i + 1)) {
        (Shape::Step, _) | (_, None) => c.value,
        (shape, Some(next)) => along(c, *next, shape, t),
    }
}

/// The value at `t` on the way from `a` to `b` with `shape` (not a step), rounded to a whole value.
fn along(a: Change, b: Change, shape: Shape, t: f64) -> u16 {
    let span = b.t - a.t;
    if span <= 0.0 {
        return b.value;
    }
    let x = ((t - a.t) / span).clamp(0.0, 1.0);
    let f = match shape {
        Shape::Curve(kind) => curve(kind, x),
        _ => x,
    };
    let v = f64::from(a.value) + (f64::from(b.value) - f64::from(a.value)) * f;
    v.round().clamp(0.0, 16383.0) as u16
}

/// A lane's curve in performance time (`t - start_s`) from `from_s` to the window's end: the value in effect at
/// `from_s`, then each later change, as points joined by straight lines. A step is two points at one time (the value
/// before and after); a straight line is a point at each end; a curve is sampled every [`CURVE_STEP_S`]. A line or
/// curve that runs past the end keeps its far point, so it is followed to the end. `cents` maps a lane value to the
/// point's value. Returns the points and the number of curved segments sampled.
fn lane_points(
    changes: &[Change],
    from_s: f64,
    start_s: f64,
    end_s: f64,
    rest: u16,
    cents: &dyn Fn(u16) -> f64,
) -> (Vec<PitchPoint>, usize) {
    let from_abs = from_s + start_s;
    let rel = |t: f64| (t - start_s).max(0.0);
    let mut cur = value_at(changes, from_abs, rest);
    let mut pts = vec![PitchPoint {
        time_s: from_s,
        cents: cents(cur),
    }];
    let mut curves = 0;
    // The shape leading into the next change: that of the last change at or before `from_abs`.
    let mut lead = changes
        .iter()
        .rposition(|c| c.t <= from_abs)
        .map_or(Shape::Step, |i| changes[i].shape);
    let mut lead_from: Option<Change> = changes.iter().rev().find(|c| c.t <= from_abs).copied();
    let push = |pts: &mut Vec<PitchPoint>, time_s: f64, value: f64| {
        if let Some(p) = pts.last_mut()
            && p.time_s == time_s
        {
            // Several changes at one time: the last one wins, as in the engine.
            p.cents = value;
        } else {
            pts.push(PitchPoint {
                time_s,
                cents: value,
            });
        }
    };
    for c in changes {
        if c.t <= from_abs {
            continue;
        }
        let at = rel(c.t);
        match lead {
            Shape::Step => {
                if c.t >= end_s {
                    break;
                }
                if c.value != cur {
                    if pts.last().is_some_and(|p| p.time_s == at) {
                        push(&mut pts, at, cents(c.value));
                    } else {
                        pts.push(PitchPoint {
                            time_s: at,
                            cents: cents(cur),
                        });
                        pts.push(PitchPoint {
                            time_s: at,
                            cents: cents(c.value),
                        });
                    }
                } else if !c.shape.is_step() && c.t < end_s {
                    // A line or curve starts here from the value already held.
                    push(&mut pts, at, cents(c.value));
                }
            }
            Shape::Linear => {
                // A line through the centre has a kink there (the 14-bit mapping's two halves): a point at it.
                if let Some(a) = lead_from {
                    let (lo, hi) = (a.value.min(c.value), a.value.max(c.value));
                    if lo < 8192 && hi > 8192 && rest == 8192 {
                        let x = (8192.0 - f64::from(a.value))
                            / (f64::from(c.value) - f64::from(a.value));
                        let tc = a.t + x * (c.t - a.t);
                        if tc > from_abs && tc < end_s {
                            push(&mut pts, rel(tc), cents(8192));
                        }
                    }
                }
                push(&mut pts, at, cents(c.value));
            }
            Shape::Curve(_) => {
                if let Some(a) = lead_from {
                    curves += 1;
                    let mut t = a.t.max(from_abs);
                    loop {
                        t += CURVE_STEP_S;
                        if t >= c.t || t >= end_s {
                            break;
                        }
                        push(&mut pts, rel(t), cents(along(a, *c, lead, t)));
                    }
                }
                push(&mut pts, at, cents(c.value));
            }
        }
        cur = c.value;
        lead = c.shape;
        lead_from = Some(*c);
        if c.t >= end_s {
            break;
        }
    }
    (pts, curves)
}

/// One point of a control lane in seconds (a mod-wheel change, an automation envelope's point): its value (0 to 1)
/// and its shape towards the next point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub t: f64,
    pub v: f64,
    pub shape: Shape,
}

/// A control lane's value at `t` (`rest` before its first point), on `grid` steps (`Some(127.0)`: whole 7-bit
/// values) when given.
pub fn point_value_at(points: &[Point], t: f64, rest: f64, grid: Option<f64>) -> f64 {
    let snap = |v: f64| grid.map_or(v, |g| (v * g).round() / g);
    let Some(i) = points.iter().rposition(|p| p.t <= t) else {
        return rest;
    };
    let p = points[i];
    match (p.shape, points.get(i + 1)) {
        (Shape::Step, _) | (_, None) => p.v,
        (shape, Some(next)) => snap(point_along(p, *next, shape, t)),
    }
}

fn point_along(a: Point, b: Point, shape: Shape, t: f64) -> f64 {
    let span = b.t - a.t;
    if span <= 0.0 {
        return b.v;
    }
    let x = ((t - a.t) / span).clamp(0.0, 1.0);
    let f = match shape {
        Shape::Curve(kind) => curve(kind, x),
        _ => x,
    };
    a.v + (b.v - a.v) * f
}

/// The moves of `control` that play a lane from `start_s` to `end_s`, in performance time: its value at the start
/// (left out when it is `rest`, the control's own state at a start), then a jump at each step to a new value, a
/// `ramp` move at the end of each straight line (whose far end is kept when it lies past `end_s`, so the line is
/// followed to the end), and a curve sampled every [`CURVE_STEP_S`] as short ramps. A line or curve that starts from
/// the value already held gets a move at its start, so the ramp starts there. Returns the moves and the curves
/// sampled.
pub fn moves(
    points: &[Point],
    control: Controller,
    start_s: f64,
    end_s: f64,
    rest: Option<f64>,
    grid: Option<f64>,
) -> (Vec<ControlMove>, usize) {
    let snap = |v: f64| grid.map_or(v, |g| (v * g).round() / g);
    let rel = |t: f64| (t - start_s).max(0.0);
    let mut out: Vec<ControlMove> = Vec::new();
    let mut cur = point_value_at(points, start_s, rest.unwrap_or(0.0), grid);
    if rest != Some(cur) {
        out.push(ControlMove {
            control,
            time_s: 0.0,
            value: cur,
            ramp: false,
        });
    }
    let mut curves = 0;
    let lead_index = points.iter().rposition(|p| p.t <= start_s);
    let mut lead = lead_index.map_or(Shape::Step, |i| points[i].shape);
    let mut lead_from = lead_index.map(|i| points[i]);
    let v0 = cur;
    let push = |out: &mut Vec<ControlMove>, time_s: f64, value: f64, ramp: bool| {
        // A ramp glides from the control's previous move: with none yet, the control holds its start value from 0.
        if ramp && out.is_empty() {
            out.push(ControlMove {
                control,
                time_s: 0.0,
                value: v0,
                ramp: false,
            });
        }
        out.push(ControlMove {
            control,
            time_s,
            value,
            ramp,
        });
    };
    for p in points {
        if p.t <= start_s {
            continue;
        }
        let at = rel(p.t);
        match lead {
            Shape::Step => {
                if p.t >= end_s {
                    break;
                }
                if p.v != cur || !p.shape.is_step() {
                    // A step to a new value, or the start of a line or curve from the value held.
                    push(&mut out, at, p.v, false);
                }
            }
            Shape::Linear => push(&mut out, at, p.v, true),
            Shape::Curve(_) => {
                if let Some(a) = lead_from {
                    curves += 1;
                    let mut t = a.t.max(start_s);
                    loop {
                        t += CURVE_STEP_S;
                        if t >= p.t || t >= end_s {
                            break;
                        }
                        push(&mut out, rel(t), snap(point_along(a, *p, lead, t)), true);
                    }
                }
                push(&mut out, at, p.v, true);
            }
        }
        cur = p.v;
        lead = p.shape;
        lead_from = Some(*p);
        if p.t >= end_s {
            break;
        }
    }
    (out, curves)
}

/// Cuts the window's performance parts out of `phrase`.
#[expect(
    clippy::too_many_lines,
    reason = "one pass over the window: notes, bends, the mod wheel and what is dropped, in the order they are told"
)]
pub fn build(phrase: &Phrase, w: &Window) -> Result<Built, BuildError> {
    let start_s = w.start_s;
    let range = w.bend_range;
    let in_window_on = |s: &Span| s.on >= start_s;
    let sounding_at_start = |s: &Span| s.on < start_s && s.off.is_none_or(|off| off > start_s);
    let mut held_at_start = 0;
    let mut kept: Vec<Span> = Vec::new();
    for s in &phrase.spans {
        if sounding_at_start(s) {
            held_at_start += 1;
            if w.start_held {
                kept.push(*s);
            }
        } else if in_window_on(s) {
            kept.push(*s);
        }
    }
    let dur_s = if let Some(d) = w.dur_s {
        d
    } else {
        let last = kept
            .iter()
            .map(|s| s.off.unwrap_or(phrase.last_s))
            .fold(start_s, f64::max);
        let d = (last - start_s + DEFAULT_TAIL_S).max(MIN_DUR_S);
        if d > MAX_DUR_S {
            return Err(BuildError::TooLong { dur_s: d });
        }
        d
    };
    let end_s = start_s + dur_s;
    kept.retain(|s| s.on.max(start_s) < end_s);
    kept.sort_by(|x, y| {
        x.on.max(start_s)
            .total_cmp(&y.on.max(start_s))
            .then(x.order.cmp(&y.order))
    });
    if kept.is_empty() {
        return Err(BuildError::NoNotes { end_s });
    }
    let started_at_zero = kept.iter().filter(|s| s.on < start_s).count();
    let rel = |t: f64| (t - start_s).max(0.0);
    let notes: Vec<Note> = kept
        .iter()
        .map(|s| Note {
            key: Some(s.key),
            vel: Some(s.vel),
            on_s: rel(s.on),
            off_s: Some(s.off.map_or(dur_s, rel)),
        })
        .collect();
    let held_past_end = kept
        .iter()
        .filter(|s| s.off.is_some_and(|off| off > end_s))
        .count();
    let never_released = kept.iter().filter(|s| s.off.is_none()).count();

    // Pitch bend: one channel's bends as the performance's `bend`, or each note's channel's as its `pitch`.
    let channels: BTreeSet<u8> = kept.iter().map(|s| s.channel).collect();
    let bend_cents = |v: u16| semitones(v, range) * 100.0;
    let empty: Vec<Change> = Vec::new();
    let flat = |pts: &[PitchPoint]| pts.iter().all(|p| p.cents == 0.0);
    // Changes in a curve: its first point when it is not centred, then one per later point (a step is two).
    let changes_in = |pts: &[PitchPoint]| {
        let mut n = usize::from(pts[0].cents != 0.0);
        let mut i = 1;
        while i < pts.len() {
            if i + 1 < pts.len() && pts[i + 1].time_s == pts[i].time_s {
                i += 2;
            } else {
                i += 1;
            }
            n += 1;
        }
        n
    };
    let mut pitch = PerfPitch::default();
    let mut bend_kind = "none";
    let mut bend_changes = 0;
    let mut curves = 0;
    if channels.len() == 1 {
        let ch = *channels.iter().next().unwrap_or(&0);
        let (pts, c) = lane_points(
            phrase.bends.get(&ch).unwrap_or(&empty),
            0.0,
            start_s,
            end_s,
            8192,
            &bend_cents,
        );
        if !flat(&pts) {
            bend_kind = "bend";
            bend_changes = changes_in(&pts);
            curves += c;
            pitch.bend = pts;
            // The range matters to `bend` only (its 14-bit grid); 2 is the default and left out.
            pitch.bend_range =
                (range.to_bits() != crate::perf::DEFAULT_BEND_RANGE.to_bits()).then_some(range);
        }
    } else {
        for (i, s) in kept.iter().enumerate() {
            let on = rel(s.on);
            let (pts, c) = lane_points(
                phrase.bends.get(&s.channel).unwrap_or(&empty),
                on,
                start_s,
                end_s,
                8192,
                &bend_cents,
            );
            if !flat(&pts) {
                bend_kind = "pitch";
                bend_changes += changes_in(&pts);
                curves += c;
                pitch.notes.resize_with(i + 1, NotePitch::default);
                pitch.notes[i].curve = pts;
            }
        }
    }

    // The mod wheel: the value at the window's start, then every move inside it.
    let wheel_points: Vec<Point> = phrase
        .wheel
        .iter()
        .map(|(c, _)| Point {
            t: c.t,
            v: f64::from(c.value) / 127.0,
            shape: c.shape,
        })
        .collect();
    let (wheel, wc) = moves(
        &wheel_points,
        Controller::ModWheel,
        start_s,
        end_s,
        Some(0.0),
        Some(127.0),
    );
    curves += wc;

    // What is dropped, inside the window.
    let mut dropped: BTreeMap<String, usize> = BTreeMap::new();
    for (t, what) in &phrase.other {
        if *t >= start_s && *t < end_s {
            *dropped.entry(what.clone()).or_default() += 1;
        }
    }
    for (ch, changes) in &phrase.bends {
        if channels.contains(ch) {
            continue;
        }
        let n = changes
            .iter()
            .filter(|c| (start_s..end_s).contains(&c.t))
            .count();
        if n > 0 {
            *dropped
                .entry("pitch bend on a channel with no note kept".to_owned())
                .or_default() += n;
        }
    }
    Ok(Built {
        notes,
        kept,
        pitch,
        bend_kind,
        bend_changes,
        wheel,
        dur_s,
        channels,
        held_at_start,
        started_at_zero,
        held_past_end,
        never_released,
        dropped,
        curves,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(t: f64, value: u16) -> Change {
        Change {
            t,
            value,
            shape: Shape::Step,
        }
    }

    #[test]
    fn curves_run_from_0_to_1() {
        for kind in [
            CurveKind::SlowStartEnd,
            CurveKind::FastStart,
            CurveKind::FastEnd,
            CurveKind::Bezier(0.0),
            CurveKind::Bezier(0.7),
            CurveKind::Bezier(-0.7),
        ] {
            assert!(curve(kind, 0.0).abs() < 1e-12, "{kind:?}");
            assert!((curve(kind, 1.0) - 1.0).abs() < 1e-12, "{kind:?}");
            let mut last = 0.0;
            for i in 1..=100 {
                let v = curve(kind, f64::from(i) / 100.0);
                assert!(v >= last - 1e-12, "{kind:?} not monotone at {i}");
                last = v;
            }
        }
        // Bezier at tension 0 is the straight line; fast start is above it, fast end below.
        assert!((curve(CurveKind::Bezier(0.0), 0.3) - 0.3).abs() < 1e-12);
        assert!(curve(CurveKind::FastStart, 0.3) > 0.3 && curve(CurveKind::FastEnd, 0.3) < 0.3);
        assert!((curve(CurveKind::SlowStartEnd, 0.5) - 0.5).abs() < 1e-12);
    }

    #[test]
    fn shapes_come_from_reapers_flag_bits() {
        assert_eq!(Shape::from_reaper_flags(0x00, 0.0), Shape::Step);
        assert_eq!(Shape::from_reaper_flags(0x10, 0.0), Shape::Linear);
        assert_eq!(Shape::from_reaper_flags(0x11, 0.0), Shape::Linear);
        assert_eq!(
            Shape::from_reaper_flags(0x50, 0.5),
            Shape::Curve(CurveKind::Bezier(0.5))
        );
        assert_eq!(
            Shape::from_reaper_flags(0x20, 0.0),
            Shape::Curve(CurveKind::SlowStartEnd)
        );
    }

    #[test]
    fn a_line_is_two_points_and_a_value_inside_it_is_interpolated() {
        let lane = [
            Change {
                t: 1.0,
                value: 8192,
                shape: Shape::Linear,
            },
            step(2.0, 12288),
        ];
        assert_eq!(value_at(&lane, 1.5, 8192), 10240);
        assert_eq!(value_at(&lane, 0.5, 8192), 8192);
        assert_eq!(value_at(&lane, 3.0, 8192), 12288);
        let cents = |v: u16| semitones(v, 2.0) * 100.0;
        let (pts, curves) = lane_points(&lane, 0.0, 0.0, 4.0, 8192, &cents);
        assert_eq!(curves, 0);
        let got: Vec<(f64, f64)> = pts.iter().map(|p| (p.time_s, p.cents)).collect();
        assert_eq!(got, vec![(0.0, 0.0), (1.0, 0.0), (2.0, cents(12288))]);
        // From inside the line: its value there, then its end.
        let (pts, _) = lane_points(&lane, 0.0, 1.5, 4.0, 8192, &cents);
        assert_eq!(pts[0].cents, cents(10240));
        assert_eq!((pts[1].time_s, pts[1].cents), (0.5, cents(12288)));
    }

    #[test]
    fn steps_are_point_pairs_and_repeats_are_skipped() {
        let lane = [step(1.0, 12288), step(1.5, 12288), step(2.0, 0)];
        let cents = |v: u16| semitones(v, 2.0) * 100.0;
        let (pts, _) = lane_points(&lane, 0.0, 0.0, 3.0, 8192, &cents);
        let got: Vec<(f64, f64)> = pts.iter().map(|p| (p.time_s, p.cents)).collect();
        assert_eq!(
            got,
            vec![
                (0.0, 0.0),
                (1.0, 0.0),
                (1.0, cents(12288)),
                (2.0, cents(12288)),
                (2.0, -200.0)
            ]
        );
    }

    #[test]
    fn a_curve_is_sampled_and_ends_on_its_target() {
        let lane = [
            Change {
                t: 0.0,
                value: 0,
                shape: Shape::Curve(CurveKind::SlowStartEnd),
            },
            step(0.1, 100),
        ];
        let (pts, curves) = lane_points(&lane, 0.0, 0.0, 1.0, 0, &|v| f64::from(v));
        assert_eq!(curves, 1);
        assert_eq!(pts.len(), 1 + 19 + 1);
        assert_eq!(pts.last().map(|p| (p.time_s, p.cents)), Some((0.1, 100.0)));
        assert!(pts.windows(2).all(|w| w[1].cents >= w[0].cents));
    }
}
