//! **Owner: lane CAP** (2026-12-14). The passage an enth instance played in REAPER, from what REAPER's capture
//! action wrote (`enth.reaper-capture/1`, [`ReaperCapture`]) to a performance (`enth.perf/1`) and its receipt
//! (`enth.perf-from-reaper/1`). Pure: `cmd/perf.rs` reads and writes the files.
//!
//! The split (lane CAP's decision): the Lua side (`scripts/reaper/enth_capture.lua`) writes only what REAPER
//! answers, in project seconds: each MIDI event of every item that can reach the instance timed by
//! `MIDI_GetProjTimeFromPPQPos` (tempo map, item position, take offset, play rate; loops unrolled by the source's
//! length), the sends' raw settings, the envelopes' points with REAPER's own samples of its curves, the chains, the
//! tempo markers and the saved state. Every interpretation is here, in one place with `enth perf from-midi`
//! (`crate::phrase`): which channels a send lets through, note pairing and item ends, the lead-in, the chase, the
//! bend (one channel or per note), the mod wheel, macro moves, the fingerprints and what cannot be carried.
//!
//! **The window.** A note sounding at the span's start is replayed from its own note-on: the performance starts at
//! the earliest such note-on (`lead_in_s` before the span) and ends at the span's end. A note that started before
//! that and sounded into it, but not at the span's start, is left out and counted.
//!
//! **What reaches the instance.** The items of its own track, and of every track with a MIDI send to it (followed
//! through other tracks, a send's channel filter and remap applied in order); muted items, muted events, muted sends
//! and sends with MIDI off give nothing. An item plays its notes from its start to its end (a note still held at the
//! end is released there); a CC or bend before its start (its take offset) is chased to its start when the item
//! chases. Items read by two routes give their notes twice, as REAPER does, and are reported. The controllers of an
//! item that ended at or before the window's start do not carry into it (`not_chased`, C2 of the fourth review).
//!
//! **Automation.** Each macro envelope becomes `macroN` moves: straight segments as ramps and square ones as jumps
//! (exact), curved segments through REAPER's own samples every 5 ms (`Envelope_Evaluate`), and the value at the
//! window's start first. Slot and other parameter envelopes are reported, not carried (a performance has no slots).

use std::collections::{BTreeMap, BTreeSet};

use enth_patch::{MacroIndex, ModSource, Patch};
use enth_render::{Controller, DEFAULT_SEED};

use crate::midi::{self, Kind};
use crate::perf::{ControlMove, MAX_DUR_S, Perf, Source};
use crate::phrase::{self, BuildError, Phrase, Point, Shape, Window};
use crate::rpp::{self, fingerprint, fnv1a64};
use crate::schema::{
    CaptureEnvelope, CaptureItem, CaptureSend, PerfFile, PerfFromReaperOut, ReaperCapture,
    ReaperChannelBendOut, ReaperControlValueOut, ReaperCountsOut, ReaperEnvelopeOut,
    ReaperFingerprintsOut, ReaperInstanceOut, ReaperItemOut, ReaperSourceOut, ReaperStartOut,
    ReaperTempoOut, ReaperWindowOut, UnrepresentedOut, ids,
};

/// The bend range when the instance's state saves none.
const DEFAULT_RANGE: f64 = 2.0;
/// A send's source-channel field that means "no MIDI".
const MIDI_OFF: i64 = 31;
/// How long before the window a released note is reported as possibly still sounding (s).
const TAIL_WATCH_S: f64 = 2.0;

/// Why a capture makes no performance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureError {
    /// Not a capture this reads (the message says why).
    Bad(String),
    /// No note reaches the instance in the window (the message says where).
    NoNotes(String),
    /// The window is longer than a performance can be.
    TooLong(String),
}

/// A capture read: the performance and the receipt's parts.
#[derive(Clone, Debug, PartialEq)]
pub struct Captured {
    pub perf: Perf,
    pub file: PerfFile,
    pub instance: ReaperInstanceOut,
    pub lead_in_s: f64,
    pub window: ReaperWindowOut,
    pub sources: Vec<ReaperSourceOut>,
    pub bend: String,
    pub bend_range: f64,
    pub bend_range_from: String,
    pub channels: Vec<u8>,
    pub counts: ReaperCountsOut,
    pub at_span_start: ReaperStartOut,
    pub envelopes: Vec<ReaperEnvelopeOut>,
    pub tempo: ReaperTempoOut,
    pub fingerprints: ReaperFingerprintsOut,
    pub unrepresented: Vec<UnrepresentedOut>,
    pub notes: Vec<String>,
}

fn un(what: &str, detail: impl Into<String>) -> UnrepresentedOut {
    UnrepresentedOut {
        what: what.to_owned(),
        detail: detail.into(),
    }
}

/// A time to the nanosecond: REAPER's times less the window's start carry float noise (`1.7000000000000002`) that
/// would only make the file harder to read. The engine places events on 32-frame segments, so nothing audible moves.
fn ns(t: f64) -> f64 {
    (t * 1e9).round() / 1e9
}

/// Every time of a performance to the nanosecond (order is kept: rounding never swaps two times).
fn tidy(file: &mut PerfFile) {
    file.dur_s = ns(file.dur_s);
    for n in &mut file.notes {
        n.on_s = ns(n.on_s);
        n.off_s = ns(n.off_s);
        for p in &mut n.pitch {
            p.time_s = ns(p.time_s);
        }
    }
    for p in &mut file.bend {
        p.time_s = ns(p.time_s);
    }
    for c in &mut file.controls {
        c.time_s = ns(c.time_s);
    }
}

/// FNV-1a 64 of a performance's compact JSON: the performance fingerprint.
pub fn perf_fingerprint(file: &PerfFile) -> String {
    fnv1a64(&serde_json::to_string(file).unwrap_or_else(|e| unreachable!("{e}")))
}

/// The host parameters (0-71) an active envelope drives: what the patch fingerprint leaves out (`crate::rpp`).
pub fn host_driven(cap: &ReaperCapture) -> Vec<usize> {
    let mut driven: Vec<usize> = cap
        .envelopes
        .iter()
        .filter(|e| e.active && e.param_index < rpp::HOST_PARAMS)
        .map(|e| e.param_index)
        .collect();
    driven.sort_unstable();
    driven.dedup();
    driven
}

/// The bend range saved in the instance's `enth` field (`midi.bend_range`, whole semitones), or `None`.
fn saved_range(enth: &str) -> Option<f64> {
    let v: serde_json::Value = serde_json::from_str(enth).ok()?;
    v.get("midi")?.get("bend_range")?.as_f64()
}

/// The instance's saved MPE mode (lane MPE; `midi.mpe` in its state: `{"lower": N, "upper": M}`), off when absent.
fn saved_mpe(enth: &str) -> enth_render::Zones {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(enth) else {
        return enth_render::Zones::OFF;
    };
    let Some(m) = v.get("midi").and_then(|m| m.get("mpe")) else {
        return enth_render::Zones::OFF;
    };
    let n = |k: &str| {
        m.get(k)
            .and_then(serde_json::Value::as_u64)
            .map_or(0, |n| n.min(15) as u8)
    };
    enth_render::Zones {
        lower: n("lower"),
        upper: n("upper"),
    }
}

/// One route from a track to the instance: the sends in order (from the source), and what it does to channels.
#[derive(Clone, Debug)]
struct Route {
    track: usize,
    sends: Vec<CaptureSend>,
}

impl Route {
    /// The channel (0-15) an event on `channel` arrives on, or `None` when a send filters it out.
    fn channel(&self, channel: u8) -> Option<u8> {
        let mut c = channel;
        for s in &self.sends {
            let src = s.midi_flags & 0x1f;
            let dst = (s.midi_flags >> 5) & 0x1f;
            if src != 0 && src != i64::from(c) + 1 {
                return None;
            }
            if (1..=16).contains(&dst) {
                c = (dst - 1) as u8;
            }
        }
        Some(c)
    }

    fn describe(&self) -> (String, String) {
        if self.sends.is_empty() {
            return ("own".to_owned(), "all".to_owned());
        }
        let mut path = vec![self.track.to_string()];
        let mut chans = Vec::new();
        for s in &self.sends {
            path.push(s.to.to_string());
            let src = s.midi_flags & 0x1f;
            let dst = (s.midi_flags >> 5) & 0x1f;
            let from = if src == 0 {
                "all".to_owned()
            } else {
                src.to_string()
            };
            chans.push(if dst == 0 {
                from
            } else {
                format!("{from} -> {dst}")
            });
        }
        (format!("send {}", path.join(" -> ")), chans.join(", then "))
    }
}

/// A send that carries MIDI and is not muted.
fn carries_midi(s: &CaptureSend) -> bool {
    !s.muted && (s.midi_flags & 0x1f) != MIDI_OFF
}

/// The routes on from track `at`: each MIDI send into it from a track not on the path yet, and on from there.
/// `path` holds the sends from `at` to the instance; depth first, so a route's own branches follow it.
fn walk(
    sends: &[CaptureSend],
    at: usize,
    path: &mut Vec<CaptureSend>,
    seen: &mut Vec<usize>,
    out: &mut Vec<Route>,
) {
    for s in sends.iter().filter(|s| s.to == at && carries_midi(s)) {
        if seen.contains(&s.from) {
            continue;
        }
        path.insert(0, s.clone());
        seen.push(s.from);
        out.push(Route {
            track: s.from,
            sends: path.clone(),
        });
        walk(sends, s.from, path, seen, out);
        seen.pop();
        path.remove(0);
    }
}

/// Every route MIDI takes to `to` (the instance's track), through sends, without cycles: its own items first.
fn routes(sends: &[CaptureSend], to: usize) -> Vec<Route> {
    let mut out = vec![Route {
        track: to,
        sends: Vec::new(),
    }];
    walk(sends, to, &mut Vec::new(), &mut vec![to], &mut out);
    out
}

/// An item's events as the instance receives them through `route`: muted events and filtered channels left out,
/// notes only inside the item, a CC or bend before its start moved to its start (when the item chases) or left out.
/// Returns the events and the number of note-ons before the item's start.
fn item_events(item: &CaptureItem, route: &Route) -> (Vec<phrase::Event>, usize) {
    let mut out = Vec::new();
    let mut before = 0;
    for e in &item.events {
        if e.f & 2 != 0 {
            continue;
        }
        let Some(kind) = midi::decode(&e.m) else {
            continue;
        };
        let Some(kind) = rechannel(kind, route) else {
            continue;
        };
        let mut t = e.t;
        if t >= item.end_s {
            continue;
        }
        if t < item.start_s {
            match kind {
                Kind::NoteOn { .. } => {
                    before += 1;
                    continue;
                }
                Kind::Cc { .. } | Kind::Bend { .. } if item.chase => t = item.start_s,
                _ => continue,
            }
        }
        out.push(phrase::Event {
            t,
            kind,
            shape: Shape::from_reaper_flags(e.f, e.z),
        });
    }
    (out, before)
}

/// One item's events read as source `source`, its notes still held at its end released there.
fn read_item(phrase: &mut Phrase, source: usize, events: Vec<phrase::Event>, end_s: f64) {
    // The item's notes are the ones this read adds (review 8, F6: every item's read looked through every note).
    let first = phrase.spans.len();
    phrase.read(source, events);
    for s in &mut phrase.spans[first..] {
        if s.off.is_none_or(|off| off > end_s) {
            s.off = Some(end_s);
        }
    }
}

/// A controller event: a CC, a bend, channel or key pressure (what a window's start chases).
fn is_controller(e: &phrase::Event) -> bool {
    matches!(
        e.kind,
        Kind::Cc { .. }
            | Kind::Bend { .. }
            | Kind::ChannelPressure { .. }
            | Kind::KeyPressure { .. }
    )
}

/// The lanes of `a` and `b` (each channel's, or each key's) whose values at `t` differ, a missing lane at `rest`, in
/// words (`name`).
fn differ<K: Ord + Copy>(
    a: &BTreeMap<K, Vec<phrase::Change>>,
    b: &BTreeMap<K, Vec<phrase::Change>>,
    t: f64,
    rest: (u16, f32),
    name: impl Fn(K) -> String,
    out: &mut Vec<String>,
) {
    let keys: BTreeSet<K> = a.keys().chain(b.keys()).copied().collect();
    for k in keys {
        let at = |m: &BTreeMap<K, Vec<phrase::Change>>| {
            m.get(&k).map_or((rest.0, rest.1.to_bits()), |lane| {
                let range = lane
                    .iter()
                    .rev()
                    .find(|c| c.t <= t)
                    .map_or(rest.1, |c| c.range);
                (phrase::value_at(lane, t, rest.0), range.to_bits())
            })
        };
        if at(a) != at(b) {
            out.push(name(k));
        }
    }
}

/// The controller lanes whose values at `t` differ between two readings (`was`, `now`), in words: `the bend on
/// channel 1` (its value or its range), `pressure on channel 2`, `CC 74 on channel 1`, `key 60's pressure on channel
/// 1`, `the mod wheel`. `range` is the instance's bend range.
fn left_behind(was: &Phrase, now: &Phrase, t: f64, range: f32) -> Vec<String> {
    let mut out = Vec::new();
    differ(
        &was.bends,
        &now.bends,
        t,
        (8192, range),
        |c| format!("the bend on channel {}", c + 1),
        &mut out,
    );
    differ(
        &was.pressure,
        &now.pressure,
        t,
        (0, 0.0),
        |c| format!("pressure on channel {}", c + 1),
        &mut out,
    );
    differ(
        &was.timbre,
        &now.timbre,
        t,
        (64, 0.0),
        |c| format!("CC 74 on channel {}", c + 1),
        &mut out,
    );
    differ(
        &was.key_pressure,
        &now.key_pressure,
        t,
        (0, 0.0),
        |(c, k)| format!("key {k}'s pressure on channel {}", c + 1),
        &mut out,
    );
    let wheel = |p: &Phrase| {
        let lane: Vec<phrase::Change> = p.wheel.iter().map(|(c, _)| *c).collect();
        phrase::value_at(&lane, t, 0)
    };
    if wheel(was) != wheel(now) {
        out.push("the mod wheel".to_owned());
    }
    out
}

/// `kind` on the channel the route delivers it to, or `None` when a send filters it out (non-channel events pass).
fn rechannel(kind: Kind, route: &Route) -> Option<Kind> {
    let ch = |c: u8| route.channel(c);
    Some(match kind {
        Kind::NoteOn { channel, key, vel } => Kind::NoteOn {
            channel: ch(channel)?,
            key,
            vel,
        },
        Kind::NoteOff { channel, key } => Kind::NoteOff {
            channel: ch(channel)?,
            key,
        },
        Kind::Cc { channel, cc, value } => Kind::Cc {
            channel: ch(channel)?,
            cc,
            value,
        },
        Kind::Bend { channel, value } => Kind::Bend {
            channel: ch(channel)?,
            value,
        },
        Kind::Program { channel } => Kind::Program {
            channel: ch(channel)?,
        },
        Kind::ChannelPressure { channel, value } => Kind::ChannelPressure {
            channel: ch(channel)?,
            value,
        },
        Kind::KeyPressure {
            channel,
            key,
            value,
        } => Kind::KeyPressure {
            channel: ch(channel)?,
            key,
            value,
        },
        other => other,
    })
}

/// What an envelope's parameter is: a macro (0-7), a slot (1-64), or something else.
enum Target {
    Macro(u8),
    Slot(usize),
    Other,
}

/// The instance's host parameters are numbered macros first (0-7), then slots (8-71), in every format
/// (`enth_session::bridge::HOST_PARAM_IDS`); a VST3 adds hidden MIDI parameters after them. REAPER's own identifier
/// (`TrackFX_GetParamIdent`) is `index:hashed-id` for a CLAP, so the index is what tells them apart.
fn target(e: &CaptureEnvelope) -> Target {
    match e.param_index {
        i @ 0..=7 => Target::Macro(i as u8),
        i @ 8..=71 => Target::Slot(i - 7),
        _ => Target::Other,
    }
}

/// An envelope's lane as control points, values mapped to 0-1 by the parameter's range: straight and square
/// segments as they are, curved ones through REAPER's samples (or, with none, the stand-in curves, counted).
/// With automation items, REAPER's samples over the whole range are the lane.
fn envelope_points(e: &CaptureEnvelope) -> (Vec<Point>, &'static str) {
    let span = if e.max > e.min { e.max - e.min } else { 1.0 };
    let norm = |v: f64| ((v - e.min) / span).clamp(0.0, 1.0);
    if e.automation_items > 0 || (e.points.is_empty() && !e.samples.is_empty()) {
        let pts = e
            .samples
            .iter()
            .map(|[t, v]| Point {
                t: *t,
                v: norm(*v),
                shape: Shape::Linear,
            })
            .collect();
        return (pts, "sampled");
    }
    let mut pts: Vec<Point> = Vec::new();
    let mut how = "exact";
    for (i, p) in e.points.iter().enumerate() {
        let next_t = e.points.get(i + 1).map(|q| q.t);
        let shape = match p.shape {
            0 => Shape::Linear,
            1 => Shape::Step,
            _ => {
                // A curve: REAPER's samples strictly inside it, as straight lines.
                let inside: Vec<&[f64; 2]> = e
                    .samples
                    .iter()
                    .filter(|[t, _]| *t > p.t && next_t.is_some_and(|n| *t < n))
                    .collect();
                if inside.is_empty() && next_t.is_some() {
                    how = "approximated";
                    let kind = match p.shape {
                        2 => phrase::CurveKind::SlowStartEnd,
                        3 => phrase::CurveKind::FastStart,
                        4 => phrase::CurveKind::FastEnd,
                        _ => phrase::CurveKind::Bezier(p.tension),
                    };
                    Shape::Curve(kind)
                } else {
                    if how == "exact" {
                        how = "sampled";
                    }
                    pts.push(Point {
                        t: p.t,
                        v: norm(p.v),
                        shape: Shape::Linear,
                    });
                    for [t, v] in inside {
                        pts.push(Point {
                            t: *t,
                            v: norm(*v),
                            shape: Shape::Linear,
                        });
                    }
                    continue;
                }
            }
        };
        pts.push(Point {
            t: p.t,
            v: norm(p.v),
            shape,
        });
    }
    (pts, how)
}

/// The tempo at `t` from the markers: the last marker at or before `t`, followed in a straight line in time to the
/// next when it ramps (`approx` is set then: REAPER's own ramp is in beats).
fn bpm_at(cap: &ReaperCapture, t: f64, approx: &mut bool) -> f64 {
    let m = &cap.tempo.markers;
    let Some(i) = m.iter().rposition(|k| k.t <= t) else {
        return m.first().map_or(cap.tempo.project_bpm, |k| k.bpm);
    };
    match (m[i].ramp, m.get(i + 1)) {
        (true, Some(n)) if n.t > m[i].t => {
            *approx = true;
            m[i].bpm + (n.bpm - m[i].bpm) * (t - m[i].t) / (n.t - m[i].t)
        }
        _ => m[i].bpm,
    }
}

/// Reads a capture into a performance and its receipt.
#[expect(
    clippy::too_many_lines,
    reason = "one pass over the capture, in the receipt's order: routes, notes, window, bends, envelopes, what is left out"
)]
///
/// `previous` is this instance's receipt from an earlier capture, if there is one: a macro whose name or routes
/// changed since is flagged (`macro_changed`).
pub fn read(
    cap: &ReaperCapture,
    previous: Option<&PerfFromReaperOut>,
) -> Result<Captured, CaptureError> {
    if cap.schema != ids::REAPER_CAPTURE {
        return Err(CaptureError::Bad(format!(
            "schema '{}' is not {}",
            cap.schema,
            ids::REAPER_CAPTURE
        )));
    }
    let span = cap.span;
    if !(span.start_s.is_finite() && span.end_s.is_finite() && span.end_s > span.start_s) {
        return Err(CaptureError::Bad(format!(
            "the span {} s to {} s is not a time selection",
            span.start_s, span.end_s
        )));
    }
    let previous = previous.filter(|r| r.instance.fx_guid == cap.instance.fx_guid);
    let patch_fp = fingerprint(&cap.state.patch, &host_driven(cap));
    // The action computed the fingerprint it saved: scheme 2 as here, or scheme 1 (an older action's).
    let saved = if rpp::fingerprint_scheme(&cap.state.fingerprint) == Some(1) {
        fnv1a64(&cap.state.patch)
    } else {
        patch_fp.clone()
    };
    if saved != cap.state.fingerprint {
        return Err(CaptureError::Bad(format!(
            "the patch in the capture has the fingerprint {patch_fp}, not the {} it was saved with",
            cap.state.fingerprint
        )));
    }
    let patch: Option<Patch> =
        crate::patchio::parse(cap.state.patch.as_bytes(), "the capture's patch")
            .ok()
            .map(|(p, _)| p);
    let inst_track = cap.instance.track_index;
    let track_of = |i: usize| cap.tracks.iter().find(|t| t.index == i);
    let track_name = |i: usize| track_of(i).map_or_else(String::new, |t| t.name.clone());
    let mut unrep: Vec<UnrepresentedOut> = Vec::new();
    let mut notes_out: Vec<String> = Vec::new();

    // The bend range: the instance's own.
    let (bend_range, bend_range_from) = match saved_range(&cap.state.enth) {
        Some(r) => (r, "state"),
        None => (DEFAULT_RANGE, "default"),
    };
    if bend_range <= 0.0 {
        unrep.push(un(
            "bend_ignored",
            "the instance's bend range is 0: it ignores pitch bend, and so does the performance",
        ));
    }

    // The routes MIDI takes to the instance, and the items they read.
    let all_routes = routes(&cap.sends, inst_track);
    let mut phrase = Phrase::default();
    let mut sources: Vec<(usize, usize)> = Vec::new(); // (route, item index in its track's list)
    // Each source's events and its item's end, to read again without what the window does not chase (C2).
    let mut read: Vec<(Vec<phrase::Event>, f64)> = Vec::new();
    let mut before_item = 0;
    let mut reads: BTreeMap<usize, usize> = BTreeMap::new();
    for (ri, route) in all_routes.iter().enumerate() {
        let Some(track) = track_of(route.track) else {
            continue;
        };
        *reads.entry(route.track).or_default() += 1;
        for (ii, item) in track.items.iter().enumerate() {
            if item.muted || !item.midi {
                continue;
            }
            let (events, before) = item_events(item, route);
            before_item += before;
            let source = sources.len();
            sources.push((ri, ii));
            read_item(&mut phrase, source, events.clone(), item.end_s);
            read.push((events, item.end_s));
            if item.ignores_tempo {
                unrep.push(un(
                    "ignores_tempo",
                    format!(
                        "track {} item {} plays at its own tempo: REAPER timed its events, so they are right, but a tempo-synced module follows the project's tempo",
                        track.index, item.index
                    ),
                ));
            }
            for fx in &item.take_fx {
                unrep.push(un(
                    "take_fx",
                    format!(
                        "track {} item {} has take FX '{fx}': the MIDI passes through it before the track (it may transform it)",
                        track.index, item.index
                    ),
                ));
            }
        }
    }
    // Every controller through the plugin's MIDI state machine, from the instance's saved range and MPE mode.
    phrase.finish(bend_range.max(0.0), saved_mpe(&cap.state.enth));
    for (track, n) in &reads {
        if *n > 1 {
            unrep.push(un(
                "duplicate_route",
                format!(
                    "track {track} reaches the instance by {n} routes: REAPER delivers its notes {n} times, and so does the performance"
                ),
            ));
        }
    }
    if before_item > 0 {
        unrep.push(un(
            "before_item",
            format!(
                "{before_item} note-on(s) lie before their item's start (its take offset): REAPER does not play them, nor does the performance"
            ),
        ));
    }

    // The window: from the earliest note-on still sounding at the span's start, to the span's end.
    let sounding =
        |s: &phrase::Span| s.on < span.start_s && s.off.is_none_or(|off| off > span.start_s);
    let window_start = phrase
        .spans
        .iter()
        .filter(|s| sounding(s))
        .map(|s| s.on)
        .fold(span.start_s, f64::min);
    // C2 (fourth review): the controllers of an item that ended at or before the window's start are not chased into
    // it. REAPER chases a controller at a playback or render start only from the items playing there (as each item's
    // own chase, `item_events`; the review's reading of REAPER, not measured in the harness), a render loads the
    // plugin fresh, and the plugin centres every channel's bend, pressure and CC 74 when the transport starts
    // (`enth-plugin`'s `process.rs`), so the window starts those lanes at rest. Read again without them, and say
    // what was left behind. Only the controller lanes: the notes stay the first reading's (review 8's sub-review: the
    // reading again dropped an ended item's all-notes-off, CC 120 or 123, and an MPE layout change, which end notes of
    // other items in the project's timeline, so a note they had ended sounded on into the window and moved its start).
    // The notes unchanged, the window starts where it did, and the items judged ended stay before it.
    let ended: Vec<usize> = read
        .iter()
        .enumerate()
        .filter(|(_, (events, end))| *end <= window_start && events.iter().any(is_controller))
        .map(|(source, _)| source)
        .collect();
    if !ended.is_empty() {
        let mut again = Phrase::default();
        for (source, (events, end)) in read.iter().enumerate() {
            read_item(&mut again, source, events.clone(), *end);
        }
        again.forget_controls_of(&ended);
        again.finish(bend_range.max(0.0), saved_mpe(&cap.state.enth));
        again.spans.clone_from(&phrase.spans);
        let left = left_behind(&phrase, &again, window_start, bend_range as f32);
        if !left.is_empty() {
            let items: Vec<String> = ended
                .iter()
                .map(|&s| {
                    let (ri, ii) = sources[s];
                    let track = all_routes[ri].track;
                    let item = track_of(track).map(|t| &t.items[ii]);
                    format!(
                        "track {track} item {} (ended at {} s)",
                        item.map_or(0, |i| i.index),
                        item.map_or(0.0, |i| i.end_s)
                    )
                })
                .collect();
            unrep.push(un(
                "not_chased",
                format!(
                    "{} left {} away from where the window starts it ({window_start} s): REAPER chases controllers at a playback or render start only from the items playing there, so the performance starts {} at the instance's rest, as a render from the window's start does; played through from before, the plugin would keep the old value until the transport stops (a start centres the bend, pressure and CC 74)",
                    items.join(", "),
                    left.join(", "),
                    if left.len() == 1 { "it" } else { "them" }
                ),
            ));
        }
        phrase = again;
    }
    let held: Vec<&phrase::Span> = phrase.spans.iter().filter(|s| sounding(s)).collect();
    let lead_in_s = span.start_s - window_start;
    let dur_s = span.end_s - window_start;
    if dur_s > MAX_DUR_S {
        return Err(CaptureError::TooLong(format!(
            "the span with its lead-in runs {dur_s:.2} s (from {window_start} s); a performance is at most {MAX_DUR_S} s"
        )));
    }
    let released_before = phrase
        .spans
        .iter()
        .filter(|s| {
            s.off
                .is_some_and(|off| off <= window_start && off > window_start - TAIL_WATCH_S)
        })
        .count();
    let built = phrase::build(
        &phrase,
        &Window {
            start_s: window_start,
            dur_s: Some(dur_s),
            start_held: false,
            bend_range: if bend_range > 0.0 { bend_range } else { DEFAULT_RANGE },
        },
    )
    .map_err(|e| match e {
        BuildError::NoNotes { end_s } => CaptureError::NoNotes(format!(
            "no note reaches the instance between {window_start} s and {end_s} s ({} route(s), {} item(s) read)",
            all_routes.len(),
            sources.len()
        )),
        BuildError::TooLong { dur_s } => CaptureError::TooLong(format!("{dur_s:.2} s")),
    })?;
    if released_before > 0 {
        unrep.push(un(
            "released_before",
            format!(
                "{released_before} note(s) ended less than {TAIL_WATCH_S} s before the window: their release may still sound in REAPER, not in the performance"
            ),
        ));
    }
    // A range of 0 plays every bend as 0 through the state machine, as in the plugin (an RPN 0 in the items still
    // sets its channel's range there, and here).
    let pitch = built.pitch.clone();
    let bend_kind = built.bend_kind;
    if built.curves > 0 {
        unrep.push(un(
            "curve_approximated",
            format!(
                "{} curved CC or bend shape(s) (REAPER's slow, fast or bezier) were drawn with enth's stand-in curves every 5 ms: REAPER does not document its own",
                built.curves
            ),
        ));
    }

    // The sources, with the notes each item gave.
    let mut per_source: BTreeMap<usize, usize> = BTreeMap::new();
    for s in &built.kept {
        *per_source.entry(s.source).or_default() += 1;
    }
    let mut sources_out: Vec<ReaperSourceOut> = Vec::new();
    for (ri, route) in all_routes.iter().enumerate() {
        let Some(track) = track_of(route.track) else {
            continue;
        };
        let items: Vec<ReaperItemOut> = sources
            .iter()
            .enumerate()
            .filter(|(_, (r, _))| *r == ri)
            .map(|(si, (_, ii))| {
                let it = &track.items[*ii];
                ReaperItemOut {
                    index: it.index,
                    take: it.take.clone(),
                    start_s: it.start_s,
                    end_s: it.end_s,
                    notes: per_source.get(&si).copied().unwrap_or(0),
                }
            })
            .collect();
        let (route_text, channels) = route.describe();
        sources_out.push(ReaperSourceOut {
            track_index: track.index,
            track: track.name.clone(),
            route: route_text,
            channels,
            items,
        });
    }

    // Envelopes: macros as moves, the rest reported.
    let window_end = window_start + dur_s;
    let mut macro_moves: Vec<ControlMove> = Vec::new();
    let mut envelopes_out = Vec::new();
    let mut macro_starts = Vec::new();
    let mut envs: Vec<&CaptureEnvelope> = cap.envelopes.iter().collect();
    envs.sort_by_key(|e| e.param_index);
    for e in envs {
        let points_in_window = e
            .points
            .iter()
            .filter(|p| p.t >= window_start && p.t < window_end)
            .count();
        let mut out = ReaperEnvelopeOut {
            param_index: e.param_index,
            target: String::new(),
            param_name: e.param_name.clone(),
            lane_name: e.lane_name.clone(),
            macro_name: None,
            routes: Vec::new(),
            renamed: false,
            carried: false,
            how: String::new(),
            points_in_window,
        };
        match target(e) {
            Target::Macro(m) => {
                let Some(index) = MacroIndex::new(usize::from(m)) else {
                    continue;
                };
                let control = Controller::Macro(index);
                out.target = control.to_string();
                if let Some(p) = &patch {
                    out.macro_name = p.macros.get(usize::from(m)).and_then(|k| k.name.clone());
                    let src = ModSource::Macro(index);
                    out.routes = p
                        .routes
                        .iter()
                        .filter(|r| r.src == src)
                        .map(|r| format!("{} {:+}%", r.dst, r.depth))
                        .collect();
                }
                // Renamed: the lane's label, the parameter's name and the patch's name disagree.
                let lane = e.lane_name.trim();
                let param = e.param_name.trim();
                let lane_base = lane.split(" / ").next().unwrap_or(lane).trim();
                out.renamed = (!lane_base.is_empty() && !param.is_empty() && lane_base != param)
                    || out
                        .macro_name
                        .as_deref()
                        .is_some_and(|n| !param.is_empty() && n.trim() != param);
                // Remapped: the previous capture of this instance saw another name or other routes on this macro.
                if let Some(before) = previous.and_then(|r| {
                    r.envelopes
                        .iter()
                        .find(|b| b.target == out.target && b.param_index == out.param_index)
                }) && (before.macro_name != out.macro_name || before.routes != out.routes)
                {
                    let says = |name: &Option<String>, routes: &[String]| {
                        format!(
                            "'{}' ({})",
                            name.as_deref().unwrap_or("unnamed"),
                            if routes.is_empty() {
                                "no routes".to_owned()
                            } else {
                                routes.join(", ")
                            }
                        )
                    };
                    out.renamed = true;
                    unrep.push(un(
                        "macro_changed",
                        format!(
                            "{} was {} at the previous capture and is {} now: its automation was drawn for the other meaning",
                            out.target,
                            says(&before.macro_name, &before.routes),
                            says(&out.macro_name, &out.routes)
                        ),
                    ));
                } else if out.renamed {
                    unrep.push(un(
                        "macro_renamed",
                        format!(
                            "the envelope on {} is labelled '{lane}' but the parameter is now '{param}'{}: check it still means what was automated before trusting the comparison",
                            out.target,
                            out.macro_name
                                .as_deref()
                                .map_or_else(String::new, |n| format!(" (the patch calls it '{n}')"))
                        ),
                    ));
                }
                if !e.active {
                    "inactive in REAPER: not played, not carried".clone_into(&mut out.how);
                    unrep.push(un(
                        "inactive_envelope",
                        format!(
                            "the envelope on {} is inactive: REAPER does not play it",
                            out.target
                        ),
                    ));
                } else if e.points.is_empty() && e.samples.is_empty() {
                    "no points".clone_into(&mut out.how);
                } else {
                    let (pts, how) = envelope_points(e);
                    let (moves, curves) =
                        phrase::moves(&pts, control, window_start, window_end, None, None);
                    if curves > 0 {
                        unrep.push(un(
                            "curve_approximated",
                            format!(
                                "{curves} curved segment(s) of the envelope on {} came with no REAPER samples: drawn with enth's stand-in curves",
                                out.target
                            ),
                        ));
                    }
                    out.carried = true;
                    how.clone_into(&mut out.how);
                    macro_moves.extend(moves);
                    let span_span = if e.max > e.min { e.max - e.min } else { 1.0 };
                    macro_starts.push(ReaperControlValueOut {
                        control: out.target.clone(),
                        value: ((e.at_span_start - e.min) / span_span).clamp(0.0, 1.0),
                    });
                }
            }
            Target::Slot(n) => {
                out.target = format!("slot {n}");
                "not carried: a performance has no slots".clone_into(&mut out.how);
                unrep.push(un(
                    "slot_automation",
                    format!(
                        "the envelope on slot {n} ('{}') has {points_in_window} point(s) in the window: a performance carries macros and the mod wheel, not slots",
                        e.param_name
                    ),
                ));
            }
            Target::Other => {
                out.target.clone_from(&e.param_name);
                "not carried".clone_into(&mut out.how);
                unrep.push(un(
                    "param_automation",
                    format!(
                        "the envelope on '{}' (parameter {}) is not a macro: not carried",
                        e.param_name, e.param_index
                    ),
                ));
            }
        }
        envelopes_out.push(out);
    }
    for d in &cap.driven {
        unrep.push(un(
            "driven_param",
            format!(
                "parameter {} ('{}') is driven by REAPER's parameter {}: not carried",
                d.param_index, d.param_name, d.by
            ),
        ));
    }

    // The instance's chain, its track, the sends that are not MIDI, the source tracks' FX.
    if let Some(t) = track_of(inst_track) {
        for fx in &t.fx {
            let state = if fx.offline {
                " (offline)"
            } else if fx.enabled {
                ""
            } else {
                " (bypassed)"
            };
            if fx.index < cap.instance.fx_index {
                unrep.push(un(
                    "fx_before",
                    format!(
                        "FX {} '{}'{state} comes before the instance on track {}: MIDI passes through it first, and it may transform the notes",
                        fx.index + 1,
                        fx.name,
                        t.index
                    ),
                ));
            } else if fx.index > cap.instance.fx_index {
                unrep.push(un(
                    "fx_after",
                    format!(
                        "FX {} '{}'{state} comes after the instance on track {}: the synth's sound passes through it in REAPER, not in a render of the patch",
                        fx.index + 1,
                        fx.name,
                        t.index
                    ),
                ));
            }
        }
        if t.muted {
            unrep.push(un(
                "track_muted",
                format!("the instance's track {} is muted", t.index),
            ));
        }
    }
    for route in all_routes.iter().filter(|r| !r.sends.is_empty()) {
        // FX on a source track before its send (post-FX modes) see the MIDI first.
        let first = &route.sends[0];
        if first.mode != 1
            && let Some(t) = track_of(route.track)
        {
            for fx in t.fx.iter().filter(|f| f.enabled && !f.offline) {
                unrep.push(un(
                    "source_fx",
                    format!(
                        "FX {} '{}' on track {} comes before its MIDI send: it may transform or hold back the notes",
                        fx.index + 1,
                        fx.name,
                        t.index
                    ),
                ));
            }
        }
        if let Some(t) = track_of(route.track)
            && t.muted
        {
            unrep.push(un(
                "track_muted",
                format!(
                    "track {} '{}' that sends MIDI to the instance is muted: REAPER may not send its notes",
                    t.index, t.name
                ),
            ));
        }
        for s in &route.sends {
            if s.src_bus != 0 || s.dst_bus != 0 {
                unrep.push(un(
                    "midi_bus",
                    format!(
                        "the send {} -> {} uses MIDI bus {} -> {}: the instance listens on the first bus",
                        s.from,
                        s.to,
                        s.src_bus + 1,
                        s.dst_bus + 1
                    ),
                ));
            }
        }
    }
    for s in &cap.sends {
        if s.to == inst_track && s.muted && (s.midi_flags & 0x1f) != MIDI_OFF {
            unrep.push(un(
                "muted_send",
                format!(
                    "the MIDI send from track {} '{}' is muted: its notes are not in the performance",
                    s.from,
                    track_name(s.from)
                ),
            ));
        }
        if s.to == inst_track && s.audio && !s.muted {
            unrep.push(un(
                "audio_receive",
                format!(
                    "track {} '{}' sends audio to the instance's track: it is heard on the track, not in the patch",
                    s.from,
                    track_name(s.from)
                ),
            ));
        }
        if s.from == inst_track && s.audio && !s.muted {
            unrep.push(un(
                "audio_send",
                format!(
                    "the instance's track sends audio to track {} '{}' (a bus or effect return): the mix hears it, the patch does not",
                    s.to,
                    track_name(s.to)
                ),
            ));
        }
    }
    if !cap.instance.enabled {
        unrep.push(un(
            "instance_bypassed",
            "the instance is bypassed in REAPER",
        ));
    }
    if cap.instance.offline {
        unrep.push(un("instance_offline", "the instance is offline in REAPER"));
    }
    if let Some(w) = cap.instance.wet
        && (w - 1.0).abs() > 1e-9
    {
        unrep.push(un(
            "instance_wet",
            format!("REAPER mixes the instance {:.0} % wet", w * 100.0),
        ));
    }

    // What the window drops: other CCs, pressure, program changes, ...
    for (what, count) in &built.dropped {
        unrep.push(un(
            "dropped_events",
            format!("{count} {what} event(s) in the window"),
        ));
    }

    // The tempo.
    let mut approx = false;
    let bpm = bpm_at(cap, window_start, &mut approx);
    let changes_inside = cap
        .tempo
        .markers
        .iter()
        .filter(|m| m.t > window_start && m.t < window_end)
        .count()
        + usize::from(approx);
    if changes_inside > 0 {
        unrep.push(un(
            "tempo_change",
            format!(
                "{changes_inside} tempo change(s) inside the window: REAPER timed the notes through them, and the performance carries {bpm} bpm, the tempo at its start (what a tempo-synced module follows)"
            ),
        ));
    }
    let bpm_ok = enth_render::tempo_is_valid(bpm);
    if !bpm_ok {
        notes_out.push(format!(
            "the tempo at the window's start, {bpm} bpm, is outside {}..={} bpm: the performance carries none",
            enth_render::MIN_TEMPO_BPM,
            enth_render::MAX_TEMPO_BPM
        ));
    }

    // The performance.
    let mut controls = built.wheel.clone();
    controls.extend(macro_moves.iter().copied());
    let perf = Perf {
        notes: built.notes.clone(),
        dur_s,
        source: Source::Flag,
        pitch,
        expr: built.expr.clone(),
        controls,
        bpm: bpm_ok.then_some(bpm),
        seed: None,
    };
    let mut file = perf.to_file();
    tidy(&mut file);
    let perf = Perf::from_file(&file, Source::Flag).map_err(|e| {
        CaptureError::Bad(format!(
            "the passage does not make a valid performance: {}",
            e.0.message
        ))
    })?;

    // The values at the span's start.
    let start_bend = built
        .channels
        .iter()
        .map(|&c| {
            let lane = phrase.bends.get(&c);
            let v = lane.map_or(8192, |b| phrase::value_at(b, span.start_s, 8192));
            // The channel's range when that value came (RPN 0 and MPE set their own).
            let r = lane
                .and_then(|b| b.iter().rev().find(|x| x.t <= span.start_s))
                .map_or(bend_range as f32, |x| x.range);
            ReaperChannelBendOut {
                channel: c + 1,
                cents: if r > 0.0 {
                    f64::from(enth_render::bend_semitones(v, r)) * 100.0
                } else {
                    0.0
                },
            }
        })
        .collect();
    let wheel_points: Vec<Point> = phrase
        .wheel
        .iter()
        .map(|(c, _)| Point {
            t: c.t,
            v: f64::from(c.value) / 127.0,
            shape: c.shape,
        })
        .collect();
    let mod_wheel = phrase::point_value_at(&wheel_points, span.start_s, 0.0, Some(127.0));

    if lead_in_s > 0.0 {
        notes_out.push(format!(
            "{} note(s) sounding at the span's start are replayed from their own note-on: the performance starts {lead_in_s:.3} s before the span (at {window_start} s), so its time {lead_in_s:.3} s is the span's start",
            held.len()
        ));
    }
    if built.held_past_end > 0 {
        notes_out.push(format!(
            "{} note(s) end after the span: the clip ends with them held",
            built.held_past_end
        ));
    }
    let shared = phrase.shared_note_offs(window_start, window_end);
    if shared > 0 {
        notes_out.push(phrase::shared_note_offs_note(shared));
    }
    if bend_kind != "none" {
        notes_out.push(format!(
            "pitch bend read at +-{bend_range} semitones, the instance's range ({bend_range_from})"
        ));
    }
    // Lane BND (ADR-0009 B): the patch may propose another range; the performance keeps the one the instance played.
    if let Some(r) = patch
        .as_ref()
        .and_then(|p| p.bend_range)
        .filter(|r| f64::from(*r) != bend_range)
    {
        notes_out.push(format!(
            "the instance's patch proposes a pitch-bend range of +-{r} semitones, but the instance plays at +-{bend_range} ({bend_range_from}), and so does the performance: the patch's range takes over only when it is loaded as a preset or written by `enth rpp apply`"
        ));
    }
    let perf_fp = perf_fingerprint(&file);
    let inst_name = track_name(inst_track);
    Ok(Captured {
        perf,
        instance: ReaperInstanceOut {
            track_index: inst_track,
            track: inst_name,
            fx_index: cap.instance.fx_index,
            fx_guid: cap.instance.fx_guid.clone(),
            fx_name: cap.instance.fx_name.clone(),
            format: cap.instance.format.clone(),
        },
        lead_in_s,
        window: ReaperWindowOut {
            start_s: window_start,
            dur_s,
        },
        sources: sources_out,
        bend: bend_kind.to_owned(),
        bend_range,
        bend_range_from: bend_range_from.to_owned(),
        channels: built.channels.iter().map(|c| c + 1).collect(),
        counts: ReaperCountsOut {
            notes: built.notes.len(),
            held_at_span_start: held.len(),
            held_past_end: built.held_past_end,
            cut_at_window_start: built.held_at_start,
            mod_wheel_moves: built.wheel.len(),
            bends: built.bend_changes,
            macro_moves: macro_moves.len(),
        },
        at_span_start: ReaperStartOut {
            bend: start_bend,
            mod_wheel,
            macros: macro_starts,
        },
        envelopes: envelopes_out,
        tempo: ReaperTempoOut {
            bpm,
            at_span_start: cap.tempo.bpm_at_span_start,
            changes_inside,
        },
        fingerprints: ReaperFingerprintsOut {
            patch: patch_fp,
            perf: perf_fp,
        },
        unrepresented: unrep,
        notes: notes_out,
        file,
    })
}

/// The plugin's render seed: the performance leaves `seed` out, so a render uses the same.
pub const SEED: u64 = DEFAULT_SEED;
