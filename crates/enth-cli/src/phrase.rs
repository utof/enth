//! **Owner: lane CAP** (2026-12-14), extracted from lane PRF's `enth perf from-midi`. MIDI events already placed in
//! seconds, turned into a performance's notes, pitch and mod-wheel moves the way the plugin plays MIDI
//! (`enth-plugin`'s `notes.rs`). Both readers use it: `enth perf from-midi` (a Standard MIDI File, timed by its tempo
//! map) and `enth perf from-reaper` (a capture REAPER's own API timed), so the CLI cannot read MIDI two ways.
//!
//! - **Notes.** A note-off ends every open note of its channel and key, from every source (a file's track, a REAPER
//!   item), as the plugin plays it (C1 of the fourth review, lane HRN): REAPER 7.82 sends its notes with no note id
//!   (CLAP and VST3; `reaper-test`'s `overlap` scenario), so the plugin's engine takes a note-off as a wildcard of its
//!   channel and key, and every source reaches the instance as one stream; REAPER's own `MIDI_GetNote` pairs a take's
//!   notes the same way. Of two notes of one key held at once, both end at the first note-off, and the second finds
//!   nothing to end. A note-off at the same time as another source's note-on does not end that note (not measured).
//!   A note that started before the window and still sounds at its start is held at the start: left out, or started
//!   at 0 ([`Window::start_held`]); a note-off past the window's end is kept (the clip ends with the note held); a
//!   note never released is held to the end.
//! - **Controllers through the plugin's own state machine** (lane MPE, `enth_engine::midi` via `enth_render::midi`):
//!   every source's bends, CCs and pressure, merged in time order, go through the same code the plugin runs, so RPN 0
//!   (the bend range), the MPE Configuration Message (zones), CC 121 and the zone rules mean here what they mean
//!   there. [`Phrase::finish`] runs it, starting from the instance's saved bend range and MPE layout; its notes-off
//!   end the notes they reach.
//! - **Pitch bend** on the plugin's 14-bit mapping (`bend_semitones`, each change with its channel's range): when
//!   every note kept is on one channel (or in one MPE zone), its bends (the zone master's) become the performance's
//!   `bend`; otherwise each note gets its own channel's bends as its `pitch` curve. Under MPE a note on a member
//!   channel gets its member channel's bends as its `pitch` curve, frozen at its note-off (MPE §3.3), plus the master's
//!   when the notes are in several groups. The bend in effect at the window's start is carried (a DAW chases it). A
//!   change may carry a shape towards the next change of its lane ([`Shape`], REAPER's CC shapes): a step (a Standard
//!   MIDI File has only steps), a straight line in 14-bit values, or a curve sampled every [`CURVE_STEP_S`].
//! - **Pressure and timbre** (lane MPE): channel pressure and CC 74 are carried exactly like the bend (the
//!   performance's `pressure` and `timbre`, or each note's own), and polyphonic key pressure is added to its note's
//!   own `pressure` from its note-on.
//! - **The mod wheel**: CC 1 on any channel (not on an MPE member channel), `value / 127`, its value at the window's
//!   start included; shapes as for the bend (a straight line is a `ramp` move).
//! - Everything else in the window is counted by kind (`dropped`).

use std::collections::{BTreeMap, BTreeSet};

use enth_dsp::util::math;
use enth_render::midi::{MidiState, Out, pressure_value, timbre_value, unit_raw};
use enth_render::{
    Controller, MAX_PITCH_OFFSET, PitchPoint, Role, Zones, bend_semitones, curve_at,
};

use crate::midi::Kind;
use crate::perf::{
    ControlMove, DEFAULT_TAIL_S, ExprPoint, MAX_DUR_S, MIN_DUR_S, Note, NoteExpr, NotePitch,
    PerfExpr, PerfPitch,
};

/// Order in the sources: (source, position in it).
type Order = (usize, usize);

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
    pub order: Order,
    /// The note-off's source order, when an event ended the note (`None`: an item's end, or never).
    pub off_order: Option<Order>,
}

/// One change of a lane (a channel's bend, pressure or CC 74, a key's pressure, the mod wheel): its time, value and
/// shape towards the next change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    pub t: f64,
    pub value: u16,
    pub shape: Shape,
    /// A bend's range in semitones (the channel's when it came; 0 for other lanes).
    pub range: f32,
    /// Source order, for ties with notes.
    pub order: Order,
}

/// Every note, bend, mod-wheel move and other event of the sources read, in seconds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Phrase {
    /// The notes, in source order.
    pub spans: Vec<Span>,
    /// Each channel's bend changes, in time order (sources in order at one time), after [`Phrase::finish`].
    pub bends: BTreeMap<u8, Vec<Change>>,
    /// Each channel's pressure changes (7-bit), after [`Phrase::finish`].
    pub pressure: BTreeMap<u8, Vec<Change>>,
    /// Each channel's CC 74 changes (7-bit, 64 at rest), after [`Phrase::finish`].
    pub timbre: BTreeMap<u8, Vec<Change>>,
    /// Each (channel, key)'s polyphonic key pressure changes (7-bit), after [`Phrase::finish`].
    pub key_pressure: BTreeMap<(u8, u8), Vec<Change>>,
    /// The MPE zone layout from each time on: `(time, order, layout)`, the first at minus infinity (the saved one).
    pub zones: Vec<(f64, Order, Zones)>,
    /// CC 1 changes of every channel: `(change, order)`, in time order.
    pub wheel: Vec<(Change, Order)>,
    /// The controller events of every source, for [`Phrase::finish`]: `(event, order)`.
    controls: Vec<(Event, Order)>,
    /// Every note-off of every source, for [`Phrase::finish`]: `(channel, key, time, order)`.
    note_offs: Vec<(u8, u8, f64, Order)>,
    /// What the performance cannot carry: `(time, what)`.
    pub other: Vec<(f64, String)>,
    /// The last event's time (s).
    pub last_s: f64,
}

/// What a listener should know when `n` note-offs ended two or more held notes of one key at once
/// ([`Phrase::shared_note_offs`]): `enth perf from-midi` and `enth perf from-reaper` say it the same way.
pub fn shared_note_offs_note(n: usize) -> String {
    format!(
        "{n} note-off(s) ended more than one held note of their key and channel at once: a note-off ends every held note of its key and channel, from any track or item, as REAPER and the plugin play it (REAPER sends no note ids), and a later note-off of that key finds nothing left to end"
    )
}

/// Whether `s` still sounds just before the event at `(t, order)`: never ended, or ended by a later event.
fn sounding_at(s: &Span, t: f64, order: Order) -> bool {
    s.off
        .is_none_or(|off| (off, s.off_order.unwrap_or((usize::MAX, 0))) > (t, order))
}

impl Phrase {
    /// Reads one source's events, in the source's order (`source` numbers it): a note-off ends every open note of its
    /// channel and key in the source. Call [`Phrase::finish`] after the last source: it ends the other sources' too.
    pub fn read(&mut self, source: usize, events: impl IntoIterator<Item = Event>) {
        let mut open: BTreeMap<(u8, u8), Vec<usize>> = BTreeMap::new();
        for (ei, e) in events.into_iter().enumerate() {
            self.last_s = self.last_s.max(e.t);
            let order = (source, ei);
            match e.kind {
                Kind::NoteOn { channel, key, vel } => {
                    open.entry((channel, key))
                        .or_default()
                        .push(self.spans.len());
                    self.spans.push(Span {
                        source,
                        channel,
                        key,
                        vel,
                        on: e.t,
                        off: None,
                        order,
                        off_order: None,
                    });
                }
                Kind::NoteOff { channel, key } => {
                    for i in open.remove(&(channel, key)).unwrap_or_default() {
                        self.spans[i].off = Some(e.t);
                        self.spans[i].off_order = Some(order);
                    }
                    self.note_offs.push((channel, key, e.t, order));
                }
                Kind::Bend { .. }
                | Kind::Cc { .. }
                | Kind::ChannelPressure { .. }
                | Kind::KeyPressure { .. } => self.controls.push((e, order)),
                Kind::Program { .. } => self.other.push((e.t, "program change".to_owned())),
                Kind::Sysex => self.other.push((e.t, "system exclusive".to_owned())),
                Kind::Meta(ty) => self.other.push((e.t, meta_name(ty))),
                Kind::Tempo(_) => {}
            }
        }
    }

    /// Forgets the controller events read from `sources` (before [`Phrase::finish`]): their notes and every other
    /// event keep their places and orders.
    pub fn forget_controls_of(&mut self, sources: &[usize]) {
        self.controls
            .retain(|(_, (source, _))| !sources.contains(source));
    }

    /// After the last source: every source's controller events, in time order (source order at one time), through
    /// the plugin's MIDI state machine, starting from the instance's saved bend range `bend_range` (semitones) and
    /// MPE layout `saved` ([`Zones::OFF`]: none). Fills the lanes ([`Phrase::bends`], [`Phrase::pressure`],
    /// [`Phrase::timbre`], [`Phrase::key_pressure`], [`Phrase::wheel`]) and the zones, ends the notes a notes-off
    /// reaches (MPE's layout changes and its all-notes-off), and counts the controllers it does not read as dropped.
    pub fn finish(&mut self, bend_range: f64, saved: Zones) {
        // Every source's note-offs end the other sources' held notes of their channel and key too: one stream reaches
        // the instance, and its note-offs carry no note id.
        self.end_by_note_offs();
        let mut controls = std::mem::take(&mut self.controls);
        controls.sort_by(|(x, ox), (y, oy)| x.t.total_cmp(&y.t).then(ox.cmp(oy)));
        let range = bend_range as f32;
        let mut state = MidiState::new(range, saved);
        self.zones = vec![(f64::NEG_INFINITY, (0, 0), Zones::OFF)];
        let mut outs: Vec<Out> = Vec::new();
        state.sync(range, saved, &mut |o| outs.push(o));
        for o in outs.drain(..) {
            self.take(o, f64::NEG_INFINITY, (0, 0), None);
        }
        for (e, order) in controls {
            match e.kind {
                Kind::Bend { channel, value } => {
                    state.pitch_bend(channel, value, &mut |o| outs.push(o));
                }
                Kind::Cc { channel, cc, value } => {
                    state.control(channel, cc, f32::from(value) / 127.0, &mut |o| outs.push(o));
                    if outs.is_empty() && !RPN_CCS.contains(&cc) {
                        self.other.push((e.t, format!("CC {cc}")));
                    }
                }
                Kind::ChannelPressure { channel, value } => {
                    state.channel_pressure(channel, value, &mut |o| outs.push(o));
                }
                Kind::KeyPressure {
                    channel,
                    key,
                    value,
                } => state.key_pressure(channel, key, value, &mut |o| outs.push(o)),
                _ => {}
            }
            for o in outs.drain(..) {
                self.take(o, e.t, order, Some(e));
            }
        }
        for lane in self
            .bends
            .values_mut()
            .chain(self.pressure.values_mut())
            .chain(self.timbre.values_mut())
            .chain(self.key_pressure.values_mut())
        {
            lane.sort_by(|x, y| x.t.total_cmp(&y.t).then(x.order.cmp(&y.order)));
        }
        self.wheel
            .sort_by(|(x, ox), (y, oy)| x.t.total_cmp(&y.t).then(ox.cmp(oy)));
    }

    /// One output of the state machine at `t`, caused by `from` (its shape carries over when the output is the
    /// event's own lane).
    fn take(&mut self, o: Out, t: f64, order: Order, from: Option<Event>) {
        let shape_if = |same: bool| match from {
            Some(e) if same => e.shape,
            _ => Shape::Step,
        };
        let change = |value: u16, shape: Shape, range: f32| Change {
            t,
            value,
            shape,
            range,
            order,
        };
        let kind = from.map(|e| e.kind);
        match o {
            Out::Bend {
                channel,
                raw,
                range,
            } => {
                let Ok(ch) = u8::try_from(channel) else {
                    return;
                };
                let own = matches!(kind, Some(Kind::Bend { channel: c, .. }) if c == ch);
                self.bends
                    .entry(ch)
                    .or_default()
                    .push(change(raw, shape_if(own), range));
            }
            Out::Pressure { channel, raw } => {
                let Ok(ch) = u8::try_from(channel) else {
                    return;
                };
                let own = matches!(kind, Some(Kind::ChannelPressure { channel: c, .. }) if c == ch);
                self.pressure.entry(ch).or_default().push(change(
                    u16::from(raw),
                    shape_if(own),
                    0.0,
                ));
            }
            Out::Timbre { channel, raw } => {
                let Ok(ch) = u8::try_from(channel) else {
                    return;
                };
                let own = matches!(kind, Some(Kind::Cc { channel: c, cc: 74, .. }) if c == ch);
                self.timbre
                    .entry(ch)
                    .or_default()
                    .push(change(u16::from(raw), shape_if(own), 0.0));
            }
            Out::KeyPressure { channel, key, raw } => {
                let (Ok(ch), Ok(key)) = (u8::try_from(channel), u8::try_from(key)) else {
                    return;
                };
                self.key_pressure.entry((ch, key)).or_default().push(change(
                    u16::from(raw),
                    shape_if(true),
                    0.0,
                ));
            }
            Out::ModWheel { value } => self.wheel.push((
                change(u16::from(unit_raw(value)), shape_if(true), 0.0),
                order,
            )),
            Out::NotesOff { channel } => {
                let Ok(ch) = u8::try_from(channel) else {
                    return;
                };
                for s in &mut self.spans {
                    if s.channel == ch && (s.on, s.order) < (t, order) && sounding_at(s, t, order) {
                        s.off = Some(t);
                        s.off_order = Some(order);
                    }
                }
            }
            Out::Zones(z) => self.zones.push((t, order, z)),
        }
    }

    /// The note-offs between `from` and `to` seconds that ended more than one note at once (two or more notes of
    /// their channel and key held), after [`Phrase::finish`]. One pass over the notes (review 8, F6: each note-off
    /// counted the notes it ended over every note).
    pub fn shared_note_offs(&self, from: f64, to: f64) -> usize {
        let mut ended: BTreeMap<Order, usize> = BTreeMap::new();
        for s in &self.spans {
            if let Some(order) = s.off_order {
                *ended.entry(order).or_default() += 1;
            }
        }
        self.note_offs
            .iter()
            .filter(|(_, _, t, order)| {
                (from..=to).contains(t) && ended.get(order).is_some_and(|&n| n > 1)
            })
            .count()
    }

    /// [`Phrase::finish`]'s first step: every source's note-offs end the held notes of their channel and key in every
    /// source. A note ends at the earliest note-off of its channel and key that comes after its note-on (later in
    /// time, or at the same time later in its own source; another source's note-off at the very time of the note-on
    /// does not end it), unless it ended earlier already (its own source's note-off, its item's end).
    ///
    /// The note-offs of each channel and key, sorted by time and source order, are searched once per note, so the
    /// pass takes O(n log n) (review 8, F6: it scanned every note for every note-off, 1.4 s for 20,000 notes at
    /// opt-level 3; C1 of the fourth review, lane HRN, gave it its meaning, which this keeps).
    fn end_by_note_offs(&mut self) {
        let mut offs: BTreeMap<(u8, u8), Vec<(f64, Order)>> = BTreeMap::new();
        for &(channel, key, t, order) in &self.note_offs {
            // A time that is not a number ends nothing (it compares false with every note-on).
            if !t.is_nan() {
                offs.entry((channel, key)).or_default().push((t, order));
            }
        }
        for list in offs.values_mut() {
            // By time as `<` and `==` compare it (-0 and 0 are one time), then by order: the searches below use those.
            list.sort_by(|(ta, oa), (tb, ob)| {
                ta.partial_cmp(tb)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(oa.cmp(ob))
            });
        }
        for s in &mut self.spans {
            let Some(list) = offs.get(&(s.channel, s.key)) else {
                continue;
            };
            if s.on.is_nan() {
                continue;
            }
            // The first note-off after the note-on in (time, order): at the note-on's time only its own source's later
            // ones count, and those come first there (orders sort by source); else the first one later in time.
            let at = list.partition_point(|&(t, o)| t < s.on || (t == s.on && o <= s.order));
            let first = match list.get(at) {
                Some(&(t, o)) if t == s.on && o.0 != s.source => {
                    list.get(list.partition_point(|&(t, _)| t <= s.on)).copied()
                }
                other => other.copied(),
            };
            if let Some((t, order)) = first
                && sounding_at(s, t, order)
            {
                s.off = Some(t);
                s.off_order = Some(order);
            }
        }
    }

    /// The MPE layout in force at `(t, order)`.
    pub fn zones_at(&self, t: f64, order: Order) -> Zones {
        self.zones
            .iter()
            .rev()
            .find(|(zt, zo, _)| (*zt, *zo) <= (t, order))
            .map_or(Zones::OFF, |(_, _, z)| *z)
    }
}

/// The controllers of RPN and NRPN selection and data entry: a step of a parameter message, never dropped (one the
/// plugin does not read changes nothing there either). Any other CC that makes the state machine say nothing (CC 123
/// outside MPE, a zone message on an MPE member channel, CC 7) is dropped.
const RPN_CCS: [u8; 6] = [6, 38, 98, 99, 100, 101];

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
    /// `none`, `bend`, `pitch` or (MPE: the master's bend and the members' own) `bend+pitch`.
    pub bend_kind: &'static str,
    /// Bend changes carried (the value at the start included).
    pub bend_changes: usize,
    /// Pressure and timbre (lane MPE): the performance's and each note's own.
    pub expr: PerfExpr,
    /// Pressure and timbre changes carried (the values at the start included).
    pub expr_changes: usize,
    /// Some note kept plays on an MPE zone's channel.
    pub mpe: bool,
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
/// curve that runs past the end keeps its far point, so it is followed to the end. `cents` maps a lane value, with the
/// range of the change it comes from, to the point's value. Returns the points and the number of curved segments
/// sampled.
fn lane_points(
    changes: &[Change],
    from_s: f64,
    start_s: f64,
    end_s: f64,
    rest: u16,
    cents: &dyn Fn(u16, f32) -> f64,
) -> (Vec<PitchPoint>, usize) {
    let from_abs = from_s + start_s;
    let rel = |t: f64| (t - start_s).max(0.0);
    let mut cur = value_at(changes, from_abs, rest);
    let mut cur_range = changes
        .iter()
        .rev()
        .find(|c| c.t <= from_abs)
        .map_or(0.0, |c| c.range);
    let mut pts = vec![PitchPoint {
        time_s: from_s,
        cents: cents(cur, cur_range),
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
                // Compared as heard: a new bend range moves a held value.
                if cents(c.value, c.range).to_bits() != cents(cur, cur_range).to_bits() {
                    if pts.last().is_some_and(|p| p.time_s == at) {
                        push(&mut pts, at, cents(c.value, c.range));
                    } else {
                        pts.push(PitchPoint {
                            time_s: at,
                            cents: cents(cur, cur_range),
                        });
                        pts.push(PitchPoint {
                            time_s: at,
                            cents: cents(c.value, c.range),
                        });
                    }
                } else if !c.shape.is_step() && c.t < end_s {
                    // A line or curve starts here from the value already held.
                    push(&mut pts, at, cents(c.value, c.range));
                }
            }
            Shape::Linear => {
                // A line through the rest value has a kink there (the bend's and CC 74's mappings have two halves): a
                // point at it.
                if let Some(a) = lead_from {
                    let (lo, hi) = (a.value.min(c.value), a.value.max(c.value));
                    if lo < rest && hi > rest {
                        let x = (f64::from(rest) - f64::from(a.value))
                            / (f64::from(c.value) - f64::from(a.value));
                        let tc = a.t + x * (c.t - a.t);
                        if tc > from_abs && tc < end_s {
                            push(&mut pts, rel(tc), cents(rest, a.range));
                        }
                    }
                }
                push(&mut pts, at, cents(c.value, c.range));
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
                        push(&mut pts, rel(t), cents(along(a, *c, lead, t), a.range));
                    }
                }
                push(&mut pts, at, cents(c.value, c.range));
            }
        }
        cur = c.value;
        cur_range = c.range;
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

/// The largest pitch offset, cents.
const MAX_CENTS: f64 = MAX_PITCH_OFFSET as f64 * 100.0;

/// Changes in a curve: its first point when it is not at rest, then one per later point (a step is two).
fn changes_in(pts: &[PitchPoint]) -> usize {
    let mut n = usize::from(pts.first().is_some_and(|p| p.cents != 0.0));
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
}

/// A curve that stays at rest (0).
fn flat(pts: &[PitchPoint]) -> bool {
    pts.iter().all(|p| p.cents == 0.0)
}

/// A curve's values just before and at `t` (they differ at a step).
fn around(pts: &[PitchPoint], t: f64) -> (f64, f64) {
    let i = pts.partition_point(|p| p.time_s < t);
    match pts.get(i) {
        Some(p) if p.time_s == t => {
            let j = pts[i..].iter().take_while(|q| q.time_s == t).count() + i - 1;
            (p.cents, pts[j].cents)
        }
        _ => {
            let v = curve_at(pts, t);
            (v, v)
        }
    }
}

/// The sum of two curves (both linear between their points, held at their ends), clamped to `lo..=hi`: a point at
/// every point of either, two at a step of either.
fn sum_points(a: &[PitchPoint], b: &[PitchPoint], lo: f64, hi: f64) -> Vec<PitchPoint> {
    let mut times: Vec<f64> = a.iter().chain(b).map(|p| p.time_s).collect();
    times.sort_by(f64::total_cmp);
    times.dedup();
    let mut out = Vec::with_capacity(times.len());
    for t in times {
        let ((la, ra), (lb, rb)) = (around(a, t), around(b, t));
        let (l, r) = ((la + lb).clamp(lo, hi), (ra + rb).clamp(lo, hi));
        out.push(PitchPoint {
            time_s: t,
            cents: l,
        });
        if r != l {
            out.push(PitchPoint {
                time_s: t,
                cents: r,
            });
        }
    }
    out
}

/// A member channel's lane as one note hears it (MPE §3.3): its changes before the note-off, then the value at the
/// note-off held (a line or curve leading through it is followed to it). A note never released hears all of it.
fn frozen(
    changes: &[Change],
    off: Option<f64>,
    off_order: Option<Order>,
    rest: u16,
) -> Vec<Change> {
    let Some(off) = off else {
        return changes.to_vec();
    };
    let order = off_order.unwrap_or((usize::MAX, usize::MAX));
    let k = changes
        .iter()
        .position(|c| (c.t, c.order) >= (off, order))
        .unwrap_or(changes.len());
    let mut cut = changes[..k].to_vec();
    let (value, range) = match cut.last() {
        None => (rest, 0.0),
        Some(c) => match (c.shape, changes.get(k)) {
            (Shape::Step, _) | (_, None) => (c.value, c.range),
            (shape, Some(next)) => (along(*c, *next, shape, off), c.range),
        },
    };
    cut.push(Change {
        t: off,
        value,
        shape: Shape::Step,
        range,
        order,
    });
    cut
}

/// The one range of a lane's moving changes (away from `rest`) from the one in effect at `start_s` to `end_s`:
/// `Ok(None)` when none moves, `Err(())` when they differ (a bend range changed inside the window).
fn one_range(changes: &[Change], start_s: f64, end_s: f64, rest: u16) -> Result<Option<f32>, ()> {
    let first = changes.iter().rposition(|c| c.t <= start_s).unwrap_or(0);
    let mut found: Option<f32> = None;
    for c in changes
        .iter()
        .skip(first)
        .filter(|c| c.t < end_s && c.value != rest)
    {
        match found {
            Some(r) if r.to_bits() != c.range.to_bits() => return Err(()),
            _ => found = Some(c.range),
        }
    }
    Ok(found)
}

/// Who a note's channel values reach together: a plain channel, or an MPE zone (by its master channel).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    Plain(u8),
    Zone(u8),
}

impl Group {
    fn of(channel: u8, role: Role) -> Group {
        match role {
            Role::Plain => Group::Plain(channel),
            Role::Master => Group::Zone(channel),
            Role::Member { master } => Group::Zone(master),
        }
    }

    /// The channel whose values every note of the group hears.
    fn channel(self) -> u8 {
        match self {
            Group::Plain(c) | Group::Zone(c) => c,
        }
    }
}

/// One expression's curves for a window: the performance's (with the one range its changes have) and each note's
/// own (`None`: none), and the curved shapes sampled.
#[derive(Default)]
struct Lanes {
    shared: Option<(Vec<PitchPoint>, Option<f32>)>,
    notes: Vec<Option<Vec<PitchPoint>>>,
    curves: usize,
}

/// What [`Cx::lanes`] reads.
struct Cx<'a> {
    kept: &'a [Span],
    roles: &'a [Role],
    /// The notes' one group, if they have one.
    single: Option<Group>,
    start_s: f64,
    end_s: f64,
}

impl Cx<'_> {
    /// One expression's curves (bend, pressure or timbre) from the channels' `lanes` at rest at `rest`, converted by
    /// `conv` and clamped to `lo..=hi`. With one group, its channel's lane is the performance's (when one range covers
    /// it); a note hears its group's channel when that is not shared, plus, on an MPE member channel, its own channel
    /// frozen at its note-off, plus its key's pressure from `keys`.
    fn lanes(
        &self,
        lanes: &BTreeMap<u8, Vec<Change>>,
        rest: u16,
        conv: &dyn Fn(u16, f32) -> f64,
        lo: f64,
        hi: f64,
        keys: Option<&BTreeMap<(u8, u8), Vec<Change>>>,
    ) -> Lanes {
        let empty: Vec<Change> = Vec::new();
        let lane = |ch: u8| lanes.get(&ch).unwrap_or(&empty);
        let (start_s, end_s) = (self.start_s, self.end_s);
        let mut out = Lanes {
            notes: vec![None; self.kept.len()],
            ..Lanes::default()
        };
        let mut shared_ch = None;
        if let Some(g) = self.single {
            let ch = g.channel();
            if let Ok(r) = one_range(lane(ch), start_s, end_s, rest) {
                shared_ch = Some(ch);
                let (pts, c) = lane_points(lane(ch), 0.0, start_s, end_s, rest, conv);
                if !flat(&pts) {
                    out.curves += c;
                    out.shared = Some((pts, r));
                }
            }
        }
        for (i, (s, role)) in self.kept.iter().zip(self.roles).enumerate() {
            let on = (s.on - start_s).max(0.0);
            let mut parts: Vec<Vec<PitchPoint>> = Vec::new();
            let group_ch = Group::of(s.channel, *role).channel();
            if shared_ch != Some(group_ch) {
                let (pts, c) = lane_points(lane(group_ch), on, start_s, end_s, rest, conv);
                out.curves += c;
                parts.push(pts);
            }
            if matches!(role, Role::Member { .. }) {
                let cut = frozen(lane(s.channel), s.off, s.off_order, rest);
                let (pts, c) = lane_points(&cut, on, start_s, end_s, rest, conv);
                out.curves += c;
                parts.push(pts);
            }
            if let Some(k) = keys.and_then(|k| k.get(&(s.channel, s.key))) {
                // A key's pressure reaches a note from its note-on (it starts at 0 there).
                let from: Vec<Change> = k
                    .iter()
                    .filter(|c| (c.t, c.order) > (s.on, s.order))
                    .copied()
                    .collect();
                let (pts, c) = lane_points(&from, on, start_s, end_s, rest, conv);
                out.curves += c;
                parts.push(pts);
            }
            let sum = parts.into_iter().reduce(|a, b| sum_points(&a, &b, lo, hi));
            out.notes[i] = sum.filter(|p| !flat(p));
        }
        out
    }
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

    // Who plays each note: its channel's role under the MPE layout at its note-on.
    let roles: Vec<Role> = kept
        .iter()
        .map(|s| phrase.zones_at(s.on, s.order).role(usize::from(s.channel)))
        .collect();
    let groups: BTreeSet<Group> = kept
        .iter()
        .zip(&roles)
        .map(|(s, r)| Group::of(s.channel, *r))
        .collect();
    let single = (groups.len() == 1).then(|| *groups.iter().next().unwrap_or(&Group::Plain(0)));
    let mpe = kept.iter().zip(&roles).any(|(_, r)| *r != Role::Plain);
    let channels: BTreeSet<u8> = kept.iter().map(|s| s.channel).collect();
    let cx = Cx {
        kept: &kept,
        roles: &roles,
        single,
        start_s,
        end_s,
    };

    // Pitch bend: the group's channel (an MPE zone's master) as the performance's `bend` when one range covers it,
    // and each note's own (its MPE member channel's, or, with several groups, its channel's and its master's) as its
    // `pitch`.
    let bend_cents = |v: u16, r: f32| f64::from(bend_semitones(v, r)) * 100.0;
    let bends = cx.lanes(
        &phrase.bends,
        8192,
        &bend_cents,
        -MAX_CENTS,
        MAX_CENTS,
        None,
    );
    let mut pitch = PerfPitch::default();
    let mut bend_changes = 0;
    let mut curves = bends.curves;
    let mut shared_bend = false;
    if let Some((pts, lane_range)) = bends.shared {
        bend_changes += changes_in(&pts);
        shared_bend = true;
        pitch.bend = pts;
        // The range matters to `bend` only (its 14-bit grid); 2 is the default and left out.
        let r = lane_range.map_or(range, f64::from);
        pitch.bend_range = (r.to_bits() != crate::perf::DEFAULT_BEND_RANGE.to_bits()).then_some(r);
    }
    let mut own_pitch = false;
    for (i, pts) in bends.notes.into_iter().enumerate() {
        if let Some(pts) = pts {
            own_pitch = true;
            bend_changes += changes_in(&pts);
            pitch.notes.resize_with(i + 1, NotePitch::default);
            pitch.notes[i].curve = pts;
        }
    }
    let bend_kind = match (shared_bend, own_pitch) {
        (true, false) => "bend",
        (false, true) => "pitch",
        (true, true) => "bend+pitch",
        (false, false) => "none",
    };

    // Pressure and timbre (lane MPE), the same way; polyphonic key pressure joins each note's own pressure.
    let to_pressure = |v: u16, _: f32| f64::from(pressure_value(u8::try_from(v).unwrap_or(127)));
    let to_timbre = |v: u16, _: f32| f64::from(timbre_value(u8::try_from(v).unwrap_or(127)));
    let pressures = cx.lanes(
        &phrase.pressure,
        0,
        &to_pressure,
        0.0,
        1.0,
        Some(&phrase.key_pressure),
    );
    let timbres = cx.lanes(&phrase.timbre, 64, &to_timbre, -1.0, 1.0, None);
    curves += pressures.curves + timbres.curves;
    let mut expr = PerfExpr::default();
    let mut expr_changes = 0;
    let as_expr = |pts: Vec<PitchPoint>| -> Vec<ExprPoint> {
        pts.into_iter()
            .map(|p| ExprPoint {
                time_s: p.time_s,
                value: p.cents,
            })
            .collect()
    };
    if let Some((pts, _)) = pressures.shared {
        expr_changes += changes_in(&pts);
        expr.pressure = as_expr(pts);
    }
    if let Some((pts, _)) = timbres.shared {
        expr_changes += changes_in(&pts);
        expr.timbre = as_expr(pts);
    }
    for (i, (p, t)) in pressures.notes.into_iter().zip(timbres.notes).enumerate() {
        if p.is_none() && t.is_none() {
            continue;
        }
        expr.notes.resize_with(i + 1, NoteExpr::default);
        if let Some(p) = p {
            expr_changes += changes_in(&p);
            expr.notes[i].pressure = as_expr(p);
        }
        if let Some(t) = t {
            expr_changes += changes_in(&t);
            expr.notes[i].timbre = as_expr(t);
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
    // A channel's values reach the notes on it and, as an MPE zone's master, every note of its zone.
    let heard: BTreeSet<u8> = kept
        .iter()
        .zip(&roles)
        .map(|(s, r)| Group::of(s.channel, *r).channel())
        .chain(channels.iter().copied())
        .collect();
    // Bends count every change (as before lane MPE); pressure and CC 74 their moves away from rest only (a reset at
    // rest is no loss).
    for (lanes, rest, what) in [
        (
            &phrase.bends,
            None,
            "pitch bend on a channel with no note kept",
        ),
        (
            &phrase.pressure,
            Some(0),
            "channel pressure on a channel with no note kept",
        ),
        (
            &phrase.timbre,
            Some(64),
            "CC 74 on a channel with no note kept",
        ),
    ] {
        for (ch, changes) in lanes {
            if heard.contains(ch) {
                continue;
            }
            let n = changes
                .iter()
                .filter(|c| (start_s..end_s).contains(&c.t) && Some(c.value) != rest)
                .count();
            if n > 0 {
                *dropped.entry(what.to_owned()).or_default() += n;
            }
        }
    }
    Ok(Built {
        notes,
        kept,
        pitch,
        bend_kind,
        bend_changes,
        expr,
        expr_changes,
        mpe,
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

    fn semitones(value: u16, range: f64) -> f64 {
        f64::from(bend_semitones(value, range as f32))
    }

    fn step(t: f64, value: u16) -> Change {
        Change {
            t,
            value,
            shape: Shape::Step,
            range: 2.0,
            order: (0, 0),
        }
    }

    /// Lane HRN's cross-source note-off pass as it was before review 8 (every note-off over every note), kept as the
    /// reference the indexed pass must match.
    fn ended_by_every_note_off(p: &Phrase) -> Vec<Span> {
        let mut spans = p.spans.clone();
        for &(channel, key, t, order) in &p.note_offs {
            for s in &mut spans {
                let before = s.on < t || (s.on == t && s.source == order.0 && s.order < order);
                if s.channel == channel && s.key == key && before && sounding_at(s, t, order) {
                    s.off = Some(t);
                    s.off_order = Some(order);
                }
            }
        }
        spans
    }

    /// Notes on two keys and two channels from `sources` sources, at times on a coarse grid so that note-ons and
    /// note-offs of different sources (and of one) fall at the same time; deterministic from `seed`.
    fn tied_events(seed: u64, sources: usize, per_source: usize) -> Vec<Vec<Event>> {
        let mut x = seed;
        let mut next = move || {
            x = x
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            x >> 33
        };
        (0..sources)
            .map(|_| {
                let mut t = 0.0;
                let mut out = Vec::new();
                for _ in 0..per_source {
                    t += 0.25 * (next() % 3) as f64;
                    let channel = (next() % 2) as u8;
                    let key = 60 + (next() % 2) as u8;
                    let kind = if next() % 2 == 0 {
                        Kind::NoteOn {
                            channel,
                            key,
                            vel: 100,
                        }
                    } else {
                        Kind::NoteOff { channel, key }
                    };
                    out.push(Event {
                        t,
                        kind,
                        shape: Shape::Step,
                    });
                }
                out
            })
            .collect()
    }

    /// Review 8, F6: the indexed pass ends every note where the pass over every note-off did (C1 of the fourth
    /// review's meaning: ties, same-time note-offs of another source, item ends), and counts the same shared
    /// note-offs.
    #[test]
    fn the_indexed_note_off_pass_ends_every_note_as_before() {
        for seed in 0..200 {
            let mut p = Phrase::default();
            for (source, events) in tied_events(seed, 1 + (seed % 4) as usize, 40)
                .into_iter()
                .enumerate()
            {
                p.read(source, events);
            }
            // Some notes ended by their item's end first (as the capture does), with no note-off order.
            for (i, s) in p.spans.iter_mut().enumerate() {
                if i % 7 == 3 && s.off.is_none_or(|off| off > s.on + 1.0) {
                    s.off = Some(s.on + 1.0);
                    s.off_order = None;
                }
            }
            let want = ended_by_every_note_off(&p);
            let mut got = p.clone();
            got.end_by_note_offs();
            assert_eq!(got.spans, want, "seed {seed}");
            // The shared note-offs, counted the old way over the same notes.
            let old = p
                .note_offs
                .iter()
                .filter(|(_, _, _, order)| {
                    want.iter().filter(|s| s.off_order == Some(*order)).count() > 1
                })
                .count();
            assert_eq!(
                got.shared_note_offs(f64::NEG_INFINITY, f64::INFINITY),
                old,
                "seed {seed}"
            );
        }
    }

    /// Review 8, F6: 20,000 notes of one key from two sources (every note-off of either ends the other's note) finish
    /// in well under a second; the pass over every note-off took 1.4 s at opt-level 3 and minutes in a debug build.
    #[test]
    fn twenty_thousand_notes_of_one_key_finish_fast() {
        let mut p = Phrase::default();
        for source in 0..2 {
            let events = (0..10_000).flat_map(|i| {
                let t = f64::from(i) * 0.1 + source as f64 * 0.01;
                [
                    Event {
                        t,
                        kind: Kind::NoteOn {
                            channel: 0,
                            key: 36,
                            vel: 100,
                        },
                        shape: Shape::Step,
                    },
                    Event {
                        t: t + 0.05,
                        kind: Kind::NoteOff {
                            channel: 0,
                            key: 36,
                        },
                        shape: Shape::Step,
                    },
                ]
            });
            p.read(source, events.collect::<Vec<_>>());
        }
        let started = std::time::Instant::now();
        p.finish(2.0, Zones::OFF);
        let shared = p.shared_note_offs(0.0, 1e9);
        let took = started.elapsed();
        // Each source's note-off at t + 0.05 ends both notes held then (source 1's started 0.01 s later).
        assert_eq!(shared, 10_000);
        assert!(
            p.spans
                .iter()
                .all(|s| s.off.is_some_and(|off| off - s.on <= 0.05 + 1e-9))
        );
        assert!(took.as_secs_f64() < 5.0, "{took:?}");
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
                range: 2.0,
                order: (0, 0),
            },
            step(2.0, 12288),
        ];
        assert_eq!(value_at(&lane, 1.5, 8192), 10240);
        assert_eq!(value_at(&lane, 0.5, 8192), 8192);
        assert_eq!(value_at(&lane, 3.0, 8192), 12288);
        let cents = |v: u16, _: f32| semitones(v, 2.0) * 100.0;
        let (pts, curves) = lane_points(&lane, 0.0, 0.0, 4.0, 8192, &cents);
        assert_eq!(curves, 0);
        let got: Vec<(f64, f64)> = pts.iter().map(|p| (p.time_s, p.cents)).collect();
        assert_eq!(got, vec![(0.0, 0.0), (1.0, 0.0), (2.0, cents(12288, 2.0))]);
        // From inside the line: its value there, then its end.
        let (pts, _) = lane_points(&lane, 0.0, 1.5, 4.0, 8192, &cents);
        assert_eq!(pts[0].cents, cents(10240, 2.0));
        assert_eq!((pts[1].time_s, pts[1].cents), (0.5, cents(12288, 2.0)));
    }

    #[test]
    fn steps_are_point_pairs_and_repeats_are_skipped() {
        let lane = [step(1.0, 12288), step(1.5, 12288), step(2.0, 0)];
        let cents = |v: u16, _: f32| semitones(v, 2.0) * 100.0;
        let (pts, _) = lane_points(&lane, 0.0, 0.0, 3.0, 8192, &cents);
        let got: Vec<(f64, f64)> = pts.iter().map(|p| (p.time_s, p.cents)).collect();
        assert_eq!(
            got,
            vec![
                (0.0, 0.0),
                (1.0, 0.0),
                (1.0, cents(12288, 2.0)),
                (2.0, cents(12288, 2.0)),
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
                range: 0.0,
                order: (0, 0),
            },
            step(0.1, 100),
        ];
        let (pts, curves) = lane_points(&lane, 0.0, 0.0, 1.0, 0, &|v, _| f64::from(v));
        assert_eq!(curves, 1);
        assert_eq!(pts.len(), 1 + 19 + 1);
        assert_eq!(pts.last().map(|p| (p.time_s, p.cents)), Some((0.1, 100.0)));
        assert!(pts.windows(2).all(|w| w[1].cents >= w[0].cents));
    }
}
