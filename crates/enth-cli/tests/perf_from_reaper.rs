//! `enth perf from-reaper` (lane CAP, 2026-12-14): the passage an enth instance played over a REAPER time selection,
//! from the capture the "enth: export patch" action writes. One capture is REAPER 7.82's own (`data/`, the harness's
//! `capture` scenario: a held note and a bend fed by a MIDI send, two macro envelopes); the rest are built here to
//! pin one rule each: routes through sends with channel filters and remaps, items that clip notes and chase CCs, the
//! fingerprints, renamed and remapped macros, and what cannot be carried.
#![allow(clippy::disallowed_methods, reason = "tests do file I/O")]

mod common;

use common::{Scratch, json, run};
use enth_cli::perf::{Perf, Source};
use enth_cli::rpp::{fingerprint, fnv1a64};
use enth_cli::schema::{PerfFile, PerfFromReaperOut};
use serde_json::{Value, json};

const REAL: &str = include_str!("data/reaper-7.82-capture.json");
const PATCH: &str = include_str!("../../../xtask/reaper/enth-capture.patch.json");

/// Run `enth perf from-reaper` on `capture`, check its object against its type exactly, and return both.
fn capture(s: &Scratch, name: &str, capture: &Value, extra: &[&str]) -> (PerfFromReaperOut, Value) {
    let path = s.write(name, &capture.to_string());
    let mut args = vec!["perf", "from-reaper", path.as_str()];
    args.extend_from_slice(extra);
    let o = run(&args);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let v = json(&o);
    let t: PerfFromReaperOut = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(enth_cli::out::to_exact_value(&t), v, "printed exactly");
    assert_eq!(t.schema, "enth.perf-from-reaper/1");
    (t, v)
}

fn fails(s: &Scratch, name: &str, capture: &Value, exit: i32, code: &str) -> Value {
    let path = s.write(name, &capture.to_string());
    let o = run(&["perf", "from-reaper", &path]);
    let v = json(&o);
    assert_eq!(
        (o.code, v["error"].as_str()),
        (exit, Some(code)),
        "{}",
        o.stdout
    );
    assert_ne!(v["hint"].as_str().unwrap_or(""), "");
    v
}

fn note(t: f64, on: bool, channel: u8, key: u8, vel: u8) -> Value {
    json!({ "t": t, "m": [if on { 0x90 } else { 0x80 } | channel, key, vel] })
}

fn item(index: usize, start: f64, end: f64, events: &[Value]) -> Value {
    json!({ "index": index, "take": "t", "start_s": start, "end_s": end, "muted": false, "midi": true,
            "looped": false, "playrate": 1.0, "chase": true, "ignores_tempo": false, "take_fx": [], "events": events })
}

fn track(index: usize, name: &str, fx: &[Value], items: &[Value]) -> Value {
    json!({ "index": index, "name": name, "muted": false, "fx": fx, "items": items })
}

fn fx(index: usize, name: &str) -> Value {
    json!({ "index": index, "name": name, "enabled": true, "offline": false })
}

fn send(from: usize, to: usize, midi_flags: i64) -> Value {
    json!({ "from": from, "to": to, "midi_flags": midi_flags, "mode": 0, "muted": false, "audio": false,
            "src_bus": 0, "dst_bus": 0 })
}

fn envelope(param: usize, name: &str, points: &[(f64, f64, i64)]) -> Value {
    let points: Vec<Value> = points
        .iter()
        .map(|(t, v, shape)| json!({ "t": t, "v": v, "shape": shape }))
        .collect();
    json!({ "param_index": param, "ident": format!("{param}:0"), "param_name": name,
            "lane_name": format!("{name} / enth"), "active": true, "min": 0.0, "max": 1.0, "automation_items": 0,
            "points": points, "samples": [], "at_span_start": 0.0 })
}

/// The host parameters the envelopes drive (active, 0-71): what the patch fingerprint leaves out.
fn driven(envelopes: &[Value]) -> Vec<usize> {
    let mut d: Vec<usize> = envelopes
        .iter()
        .filter(|e| e["active"] != false)
        .filter_map(|e| e["param_index"].as_u64())
        .map(|p| p as usize)
        .filter(|&p| p < 72)
        .collect();
    d.sort_unstable();
    d
}

/// A capture of the instance on track 1 (FX 0), span 1-3 s, with `tracks`, `sends` and `envelopes`.
fn base(tracks: &[Value], sends: &[Value], envelopes: &[Value]) -> Value {
    let fp = fingerprint(PATCH, &driven(envelopes));
    json!({
        "schema": "enth.reaper-capture/1", "reaper": "7.82/linux-x86_64", "project": "song.rpp", "sample_rate": 48000,
        "span": { "start_s": 1.0, "end_s": 3.0 }, "lookback_s": 0.0,
        "instance": { "track_index": 1, "fx_index": 0, "fx_guid": "{0}", "fx_name": "CLAPi: enth (enth)",
                      "format": "CLAP", "enabled": true, "offline": false, "wet": 1.0 },
        "state": { "patch": PATCH, "fingerprint": fp, "enth": "" },
        "tracks": tracks, "sends": sends, "envelopes": envelopes, "driven": [],
        "tempo": { "project_bpm": 120.0, "bpm_at_span_start": 120.0, "markers": [] }
    })
}

fn codes(t: &PerfFromReaperOut) -> Vec<&str> {
    t.unrepresented.iter().map(|u| u.what.as_str()).collect()
}

#[test]
fn reapers_own_capture_gives_the_sent_notes_the_lead_in_the_bend_and_both_macros() {
    let s = Scratch::new("from_reaper_real");
    let cap: Value = serde_json::from_str(REAL).unwrap();
    let (out, perf_path, receipt_path) = (
        s.path("p.perf.json"),
        s.path("p.perf.json"),
        s.path("r.json"),
    );
    let (t, _) = capture(
        &s,
        "c.json",
        &cap,
        &["--out", &out, "--receipt", &receipt_path],
    );
    // The note held at the span's start (1.5 s) is replayed from its note-on at 0.5 s.
    assert_eq!(
        (t.lead_in_s, t.window.start_s, t.window.dur_s),
        (1.0, 0.5, 3.0)
    );
    assert_eq!(t.counts.held_at_span_start, 1);
    let file: PerfFile =
        serde_json::from_str(&std::fs::read_to_string(&perf_path).unwrap()).unwrap();
    Perf::from_file(&file, Source::Flag).unwrap();
    assert_eq!(Some(file.clone()), t.perf);
    let notes: Vec<(f64, f64)> = file.notes.iter().map(|n| (n.on_s, n.off_s)).collect();
    assert_eq!(notes, [(0.0, 2.1), (2.3, 2.9)]);
    // The instance's track has no items: the notes came by the send from track 1.
    assert_eq!(t.sources.len(), 2);
    assert_eq!(t.sources[0].items, []);
    assert_eq!(
        (t.sources[1].route.as_str(), t.sources[1].items[0].notes),
        ("send 1 -> 2", 2)
    );
    // The bend began before the span: a line from centre at 0.5 s to +1 semitone at 1.3 s, 5/8 of it at the span.
    let bend: Vec<(f64, f64)> = file.bend.iter().map(|p| (p.time_s, p.cents)).collect();
    assert_eq!(bend[1], (0.5, 0.0));
    assert!(
        (bend[2].0 - 1.3).abs() < 1e-9 && (bend[2].1 - 100.0).abs() < 0.02,
        "{bend:?}"
    );
    assert!((t.at_span_start.bend[0].cents - 62.5).abs() < 0.02);
    // Macro 1 in straight lines, exactly; macro 2's step, and its curve through REAPER's samples.
    let m1: Vec<_> = file
        .controls
        .iter()
        .filter(|c| c.control == "macro1")
        .collect();
    assert_eq!(m1.len(), 3);
    assert_eq!((m1[2].time_s, m1[2].value, m1[2].ramp), (2.5, 0.7, true));
    assert!((t.at_span_start.macros[0].value - 0.325).abs() < 1e-9);
    let m2: Vec<_> = file
        .controls
        .iter()
        .filter(|c| c.control == "macro2")
        .collect();
    assert_eq!((m2[1].time_s, m2[1].value, m2[1].ramp), (1.7, 0.5, false));
    assert!(m2.len() > 100 && m2.last().unwrap().value == 1.0);
    assert_eq!(
        (t.envelopes[0].how.as_str(), t.envelopes[1].how.as_str()),
        ("exact", "sampled")
    );
    assert!(t.unrepresented.is_empty(), "{:?}", t.unrepresented);
    // The receipt is the output without the performance.
    let receipt: Value =
        serde_json::from_str(&std::fs::read_to_string(&receipt_path).unwrap()).unwrap();
    assert!(receipt.get("perf").is_none());
    assert_eq!(receipt["fingerprints"], json!(t.fingerprints));
    assert_eq!(
        t.fingerprints.perf,
        enth_cli::capture::perf_fingerprint(&file)
    );
}

#[test]
fn sends_are_followed_with_their_channel_filters_and_remaps() {
    let s = Scratch::new("from_reaper_routes");
    // Track 3 sends channel 2 only, remapped to channel 5, to track 2, which sends everything to the instance on
    // track 1; track 4's send is muted, track 5's carries no MIDI.
    let events = &[
        note(0.5, true, 0, 60, 100),
        note(0.6, true, 1, 64, 100),
        json!({ "t": 0.7, "m": [0xE1, 0, 96] }),
        note(2.5, false, 0, 60, 0),
        note(2.5, false, 1, 64, 0),
    ];
    let mut muted = send(4, 1, 0);
    muted["muted"] = json!(true);
    let cap = base(
        &[
            track(1, "synth", &[fx(0, "CLAPi: enth (enth)")], &[]),
            track(2, "bus", &[], &[]),
            track(3, "keys", &[], &[item(1, 0.0, 4.0, events)]),
            track(4, "muted", &[], &[item(1, 0.0, 4.0, events)]),
            track(5, "audio only", &[], &[item(1, 0.0, 4.0, events)]),
        ],
        &[
            send(3, 2, 2 | (5 << 5)),
            send(2, 1, 0),
            muted,
            send(5, 1, 31),
        ],
        &[],
    );
    let (t, _) = capture(&s, "c.json", &cap, &[]);
    let perf = t.perf.clone().unwrap();
    assert_eq!(perf.notes.len(), 1, "only channel 2's note passes");
    assert_eq!(
        perf.notes[0].note,
        enth_cli::schema::NoteRef::Name("E4".to_owned())
    );
    // Its bend arrived on channel 5, the only channel: one channel's bend.
    assert_eq!(t.channels, [5]);
    assert_eq!(t.bend, "bend");
    let routes: Vec<(&str, &str)> = t
        .sources
        .iter()
        .map(|s| (s.route.as_str(), s.channels.as_str()))
        .collect();
    assert_eq!(
        routes,
        [
            ("own", "all"),
            ("send 2 -> 1", "all"),
            ("send 3 -> 2 -> 1", "2 -> 5, then all")
        ]
    );
    assert!(codes(&t).contains(&"muted_send"), "{:?}", t.unrepresented);
}

#[test]
fn items_clip_their_notes_and_chase_bends_to_their_start() {
    let s = Scratch::new("from_reaper_items");
    // The item starts at 0.5 s (a take offset left a note-on and a bend before it) and ends at 2.0 s, while its
    // second note is still held.
    let events = &[
        note(0.2, true, 0, 48, 100),
        json!({ "t": 0.3, "m": [0xE0, 0, 96] }),
        note(0.4, false, 0, 48, 0),
        note(1.2, true, 0, 60, 100),
        note(2.5, false, 0, 60, 0),
    ];
    let cap = base(
        &[track(
            1,
            "synth",
            &[fx(0, "CLAPi: enth (enth)")],
            &[item(1, 0.5, 2.0, events)],
        )],
        &[],
        &[],
    );
    let (t, _) = capture(&s, "c.json", &cap, &[]);
    let perf = t.perf.clone().unwrap();
    assert_eq!(perf.notes.len(), 1);
    // The note sounding at the span's start (1.0 s)? None: C4 starts at 1.2 s, so there is no lead-in.
    assert_eq!(
        (t.lead_in_s, perf.notes[0].on_s, perf.notes[0].off_s),
        (0.0, 0.2, 1.0)
    );
    // The bend before the item's start is chased to it: +1 semitone from the window's start.
    assert!(
        (t.at_span_start.bend[0].cents - 100.0).abs() < 0.02,
        "{:?}",
        t.at_span_start
    );
    assert!(codes(&t).contains(&"before_item"));
}

/// C2 (fourth review, 2026-12-15): a bend left by an item that ended before the window is not carried into it.
/// REAPER chases controllers at a playback or render start only from the items playing there (the in-item chase above),
/// and the plugin centres every channel when the transport starts, so the clips start at rest; the receipt says what
/// was left behind (`not_chased`). An item still playing at the window's start is chased as before.
#[test]
fn a_bend_left_by_an_item_that_ended_before_the_window_is_not_carried() {
    let s = Scratch::new("from_reaper_ended_item");
    let first = |end: f64| {
        item(
            1,
            0.0,
            end,
            &[
                note(0.1, true, 0, 48, 100),
                json!({ "t": 0.4, "m": [0xE0, 0, 96] }),
                note(0.6, false, 0, 48, 0),
            ],
        )
    };
    let second = item(
        2,
        1.5,
        3.0,
        &[note(1.6, true, 0, 60, 100), note(2.5, false, 0, 60, 0)],
    );
    // Item 1 (0-0.8 s) bends up a semitone and ends there, never centred; item 2 plays in the span (1-3 s).
    let cap = base(
        &[track(
            1,
            "synth",
            &[fx(0, "CLAPi: enth (enth)")],
            &[first(0.8), second.clone()],
        )],
        &[],
        &[],
    );
    let (t, _) = capture(&s, "ended.json", &cap, &[]);
    assert_eq!(t.window.start_s, 1.0);
    assert_eq!(t.at_span_start.bend[0].cents, 0.0, "{:?}", t.at_span_start);
    let left = t
        .unrepresented
        .iter()
        .find(|u| u.what == "not_chased")
        .unwrap_or_else(|| panic!("{:?}", t.unrepresented));
    assert!(left.detail.contains("item 1"), "{}", left.detail);
    // Item 1 still playing at the window's start (to 1.2 s): its bend is chased into the window.
    let cap = base(
        &[track(
            1,
            "synth",
            &[fx(0, "CLAPi: enth (enth)")],
            &[first(1.2), second],
        )],
        &[],
        &[],
    );
    let (t, _) = capture(&s, "playing.json", &cap, &[]);
    assert!(
        (t.at_span_start.bend[0].cents - 100.0).abs() < 0.02,
        "{:?}",
        t.at_span_start
    );
    assert!(!codes(&t).contains(&"not_chased"));
}

/// Review 8 (the FXE sub-review's note on C2): an item that ended before the window keeps the messages that end
/// notes. Under MPE a zone master's CC 123 stops the zone's notes; dropped with the item's other controllers, it left
/// a note it had ended held at the span's start, so the window grew back to that note (0.2 s) and took in the ended
/// item, whose controllers were then left out of a window that held it.
#[test]
fn an_all_notes_off_in_an_item_that_ended_before_the_window_still_ends_its_notes() {
    let s = Scratch::new("from_reaper_ended_notes_off");
    // MPE's lower zone (master channel 1, members 2-16) saved in the instance.
    let long = item(
        1,
        0.0,
        3.0,
        &[
            note(0.2, true, 1, 60, 100),
            note(1.5, true, 1, 62, 100),
            note(2.0, false, 1, 62, 0),
            note(2.8, false, 1, 60, 0),
        ],
    );
    // Item 2 (0.3-0.8 s): a bend on the master, then all notes off on it at 0.5 s, ending item 1's held note.
    let ended = item(
        2,
        0.3,
        0.8,
        &[
            json!({ "t": 0.4, "m": [0xE0, 0, 72] }),
            json!({ "t": 0.5, "m": [0xB0, 123, 0] }),
        ],
    );
    let mut cap = base(
        &[track(
            1,
            "synth",
            &[fx(0, "CLAPi: enth (enth)")],
            &[long, ended],
        )],
        &[],
        &[],
    );
    cap["state"]["enth"] = json!(
        r#"{"schema":"enth.plugin-state/1","midi":{"bend_range":2,"mpe":{"lower":15,"upper":0}}}"#
    );
    let (t, _) = capture(&s, "notes-off.json", &cap, &[]);
    assert_eq!(
        t.window.start_s, 1.0,
        "no note was held at the span's start"
    );
    assert_eq!((t.lead_in_s, t.counts.held_at_span_start), (0.0, 0));
    // The ended item's bend is still not chased into the window.
    assert!(codes(&t).contains(&"not_chased"), "{:?}", codes(&t));
}

#[test]
fn an_envelope_point_moves_the_performances_fingerprint_and_not_the_patchs() {
    let s = Scratch::new("from_reaper_fingerprints");
    let notes = &[note(0.5, true, 0, 57, 100), note(2.5, false, 0, 57, 0)];
    let make = |v: f64| {
        base(
            &[track(
                1,
                "synth",
                &[fx(0, "CLAPi: enth (enth)")],
                &[item(1, 0.0, 3.0, notes)],
            )],
            &[],
            &[envelope(1, "Detune", &[(0.0, 0.0, 1), (2.0, v, 1)])],
        )
    };
    let (a, _) = capture(&s, "a.json", &make(0.5), &[]);
    let (a2, _) = capture(&s, "a2.json", &make(0.5), &[]);
    let (b, _) = capture(&s, "b.json", &make(0.4), &[]);
    assert_eq!(
        a.fingerprints, a2.fingerprints,
        "the same passage, the same fingerprints"
    );
    assert_ne!(a.fingerprints.perf, b.fingerprints.perf);
    assert_eq!(a.fingerprints.patch, b.fingerprints.patch);
    // Scheme 2, with macro 2 (index 1, automated) left out.
    assert_eq!(a.fingerprints.patch, fingerprint(PATCH, &[1]));
    assert!(
        a.fingerprints.patch.starts_with("fp2:") && a.fingerprints.perf.starts_with("fnv1a64:")
    );
    // REAPER put the envelope's value at another edit cursor into macro 2: the patch text differs, its fingerprint
    // does not (lane EXC); scheme 1 differed.
    let moved = PATCH.replacen(
        r#"{"value":0.0,"name":"Detune"}"#,
        r#"{"value":0.4,"name":"Detune"}"#,
        1,
    );
    assert_ne!(moved, PATCH, "the fixture names macro 2 Detune");
    let mut c = make(0.5);
    c["state"] = json!({ "patch": moved, "fingerprint": fingerprint(&moved, &[1]), "enth": "" });
    let (m, _) = capture(&s, "m.json", &c, &[]);
    assert_eq!(m.fingerprints.patch, a.fingerprints.patch);
    assert_ne!(fnv1a64(&moved), fnv1a64(PATCH));
    // An older action's capture (scheme 1, `fnv1a64:` of the whole text) still reads; the receipt says scheme 2.
    let mut old = make(0.5);
    old["state"]["fingerprint"] = json!(fnv1a64(PATCH));
    let (o, _) = capture(&s, "o.json", &old, &[]);
    assert_eq!(o.fingerprints.patch, a.fingerprints.patch);
}

#[test]
fn a_renamed_or_remapped_macro_is_flagged() {
    let s = Scratch::new("from_reaper_renamed");
    let notes = &[note(0.5, true, 0, 57, 100), note(2.5, false, 0, 57, 0)];
    let mut env = envelope(1, "Detune", &[(0.0, 0.0, 0), (2.0, 1.0, 0)]);
    let mut cap = base(
        &[track(
            1,
            "synth",
            &[fx(0, "CLAPi: enth (enth)")],
            &[item(1, 0.0, 3.0, notes)],
        )],
        &[],
        &[env.clone()],
    );
    let receipt = s.path("r.json");
    let (t, _) = capture(
        &s,
        "a.json",
        &cap,
        &["--receipt", &receipt, "--previous", &receipt],
    );
    assert!(
        !t.envelopes[0].renamed && t.unrepresented.is_empty(),
        "{:?}",
        t.unrepresented
    );
    assert_eq!(t.envelopes[0].routes, ["osc1.fine +25%"]);
    // The lane still says "Old name": REAPER kept the label from when it was drawn.
    env["lane_name"] = json!("Old name / enth");
    cap["envelopes"] = json!([env]);
    let (t, _) = capture(&s, "b.json", &cap, &[]);
    assert!(t.envelopes[0].renamed);
    assert_eq!(codes(&t), ["macro_renamed"]);
    // Macro 2 now detunes osc1 by 50 %: the previous receipt saw 25 %.
    let patch = PATCH.replace(r#""depth":25.0"#, r#""depth":50.0"#);
    cap["envelopes"][0]["lane_name"] = json!("Detune / enth");
    cap["state"] = json!({ "patch": patch, "fingerprint": fingerprint(&patch, &[1]), "enth": "" });
    let (t, _) = capture(&s, "c.json", &cap, &["--previous", &receipt]);
    assert_eq!(codes(&t), ["macro_changed"]);
    assert!(
        t.unrepresented[0].detail.contains("osc1.fine +25%")
            && t.unrepresented[0].detail.contains("osc1.fine +50%")
    );
}

#[test]
fn what_the_performance_cannot_carry_is_listed() {
    let s = Scratch::new("from_reaper_unrepresented");
    let events = &[
        note(0.5, true, 0, 57, 100),
        json!({ "t": 1.5, "m": [0xB0, 7, 90] }),
        json!({ "t": 1.6, "m": [0xD0, 50] }),
        note(2.5, false, 0, 57, 0),
    ];
    let mut audio = send(1, 2, 31);
    audio["audio"] = json!(true);
    let mut inactive = envelope(2, "Macro 3", &[(0.0, 0.5, 0)]);
    inactive["active"] = json!(false);
    let mut cap = base(
        &[track(
            1,
            "synth",
            &[
                fx(0, "JS: MIDI Transpose Notes"),
                fx(1, "CLAPi: enth (enth)"),
                fx(2, "JS: Volume Adjustment"),
            ],
            &[item(1, 0.0, 3.0, events)],
        )],
        &[audio],
        &[
            envelope(8, "Slot 1", &[(0.0, 0.5, 0), (2.0, 0.7, 0)]),
            inactive,
        ],
    );
    cap["instance"]["fx_index"] = json!(1);
    cap["tempo"]["markers"] = json!([{ "t": 0.0, "bpm": 120.0, "ramp": false }, { "t": 2.0, "bpm": 90.0, "ramp": false }]);
    cap["state"]["enth"] = json!(r#"{"midi":{"bend_range":12}}"#);
    let (t, _) = capture(&s, "c.json", &cap, &[]);
    let mut got = codes(&t);
    got.sort_unstable();
    assert_eq!(
        got,
        [
            "audio_send",
            "dropped_events",
            "fx_after",
            "fx_before",
            "inactive_envelope",
            "slot_automation",
            "tempo_change"
        ],
        "{:#?}",
        t.unrepresented
    );
    assert_eq!((t.bend_range, t.bend_range_from.as_str()), (12.0, "state"));
    assert_eq!(t.tempo.bpm, 120.0);
    let perf = t.perf.unwrap();
    assert!(
        perf.controls.is_empty(),
        "a slot and an inactive envelope are not carried"
    );
    // Channel pressure is carried (lane MPE): the performance's pressure, from 1.6 s (1.1 s after the first note).
    let p: Vec<(f64, f64)> = perf.pressure.iter().map(|p| (p.time_s, p.value)).collect();
    assert_eq!(
        p.last().map(|x| x.1),
        Some(f64::from(50.0f32 / 127.0)),
        "{p:?}"
    );
}

#[test]
fn a_capture_that_makes_no_performance_is_refused() {
    let s = Scratch::new("from_reaper_refused");
    let notes = &[note(0.2, true, 0, 57, 100), note(0.4, false, 0, 57, 0)];
    let good = base(
        &[track(
            1,
            "synth",
            &[fx(0, "CLAPi: enth (enth)")],
            &[item(1, 0.0, 3.0, notes)],
        )],
        &[],
        &[],
    );
    // Nothing plays in the span.
    fails(&s, "a.json", &good, 3, "no_notes");
    let mut stale = good.clone();
    stale["state"]["fingerprint"] = json!("fnv1a64:0000000000000000");
    fails(&s, "b.json", &stale, 3, "bad_capture");
    stale["state"]["fingerprint"] = json!("fp2:0000000000000000");
    fails(&s, "b2.json", &stale, 3, "bad_capture");
    let mut other = good.clone();
    other["schema"] = json!("enth.reaper-capture/9");
    fails(&s, "c.json", &other, 3, "bad_capture");
    let mut long = good;
    long["span"] = json!({ "start_s": 0.0, "end_s": 500.0 });
    fails(&s, "d.json", &long, 2, "too_long");
    let o = run(&["perf", "from-reaper", &s.write("e.json", "{}")]);
    assert_eq!(
        (o.code, json(&o)["error"].as_str()),
        (3, Some("bad_capture"))
    );
}

/// Lane BND (ADR-0009 B): a capture of an instance whose patch proposes another pitch-bend range than the instance
/// plays at keeps the range the instance played (its saved state's, else 2), and a note says so; at the same range,
/// no note.
#[test]
fn the_performance_keeps_the_captured_range_when_the_patch_proposes_another() {
    let s = Scratch::new("from_reaper_bend_range");
    let mut patch = enth_patch::file::load(PATCH).unwrap().patch;
    enth_patch::apply(
        &mut patch,
        enth_patch::Op::SetBendRange {
            semitones: Some(12),
        },
    )
    .unwrap();
    let text = patch.to_json();
    let events = &[
        note(1.1, true, 0, 48, 100),
        json!({ "t": 1.5, "m": [0xE0, 0, 96] }),
        note(2.5, false, 0, 48, 0),
    ];
    let with = |enth: &str| {
        let mut cap = base(
            &[track(
                1,
                "synth",
                &[fx(0, "CLAPi: enth (enth)")],
                &[item(1, 0.0, 3.0, events)],
            )],
            &[],
            &[],
        );
        cap["state"]["patch"] = text.clone().into();
        cap["state"]["fingerprint"] = fingerprint(&text, &[]).into();
        cap["state"]["enth"] = enth.into();
        cap
    };
    // No saved range: the default, 2; the bend (+1 semitone at 2: 14-bit 12288) reads as +100 cents.
    let (t, _) = capture(&s, "default.json", &with(""), &[]);
    assert_eq!((t.bend_range, t.bend_range_from.as_str()), (2.0, "default"));
    let perf = t.perf.clone().unwrap();
    assert_eq!(perf.bend_range, None, "the default range is not written");
    assert!(
        perf.bend.iter().any(|p| (p.cents - 100.0).abs() < 0.02),
        "{:?}",
        perf.bend
    );
    assert!(
        t.notes
            .iter()
            .any(|n| n.contains("proposes a pitch-bend range of +-12") && n.contains("+-2")),
        "{:?}",
        t.notes
    );
    // Saved at 12 (a preset load or `rpp apply` adopted it): read at 12, no note.
    let (t, _) = capture(
        &s,
        "twelve.json",
        &with(r#"{"schema":"enth.plugin-state/1","midi":{"bend_range":12}}"#),
        &[],
    );
    assert_eq!((t.bend_range, t.bend_range_from.as_str()), (12.0, "state"));
    assert_eq!(t.perf.unwrap().bend_range, Some(12.0));
    assert!(
        !t.notes.iter().any(|n| n.contains("proposes")),
        "{:?}",
        t.notes
    );
}

/// C1 of the fourth review (lane HRN): REAPER 7.82 sends no note ids (`reaper-test`'s `overlap` scenario), so a
/// note-off reaching the instance ends every held note of its channel and key, from any item. Two items on two tracks
/// sent to the instance play A3 over each other: the second item's note-off at 2.0 s ends the first item's A3 too, and
/// the first item's own note-off at 2.5 s finds nothing left to end.
#[test]
fn a_note_off_ends_every_held_note_of_its_key_from_any_item() {
    let s = Scratch::new("from_reaper_overlap");
    let keys = &[note(1.0, true, 0, 57, 127), note(2.5, false, 0, 57, 0)];
    let pad = &[note(1.5, true, 0, 57, 40), note(2.0, false, 0, 57, 0)];
    let cap = base(
        &[
            track(
                1,
                "synth",
                &[fx(0, "CLAPi: enth (enth)")],
                &[item(1, 0.0, 4.0, keys)],
            ),
            track(2, "pad", &[], &[item(1, 0.0, 4.0, pad)]),
        ],
        &[send(2, 1, 0)],
        &[],
    );
    let (t, _) = capture(&s, "c.json", &cap, &[]);
    let perf = t.perf.clone().unwrap();
    let got: Vec<(f64, f64, u8)> = perf
        .notes
        .iter()
        .map(|n| (n.on_s, n.off_s, n.vel))
        .collect();
    assert_eq!(got, [(0.0, 1.0, 127), (0.5, 1.0, 40)], "{:#?}", perf.notes);
    let said = t.notes.join(" | ");
    assert!(
        said.contains(
            "1 note-off(s) ended more than one held note of their key and channel at once"
        ),
        "{said}"
    );
}
