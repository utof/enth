//! `enth perf from-midi` (lane PRF): a phrase out of a DAW into `enth.perf/1`. The test writes a Standard MIDI File
//! (two notes on two channels with different bends, a CC 1 move with no macro in the patch, a tempo change, and a few
//! events the performance cannot carry), converts it, and measures the render with the repo's YIN
//! (`enth_analysis::pitch`): each note's pitch before and after its own bend while the other holds, the mod wheel's
//! level change, and the note-off where the tempo change puts it.
#![allow(clippy::disallowed_methods, reason = "tests do file I/O")]

mod common;

use common::{Scratch, json, run};
use enth_analysis::fft::{FftPath, FftPlanner};
use enth_analysis::pitch::Yin;
use enth_cli::perf::{Perf, Source};
use enth_cli::schema::{NoteRef, PerfFile, PerfFromMidiOut};
use enth_patch::Patch;
use enth_patch::Route;
use enth_patch::catalogue::{AdsrParam, OscParam, PhaseMode, Wave};
use enth_render::{RenderSpec, render};

const SR: f64 = 48_000.0;
/// 90 beats per minute as a tempo event stores it (whole microseconds per quarter note).
const US_90: u32 = 666_667;
/// Beat 5 of the phrase: four beats at 120, then one at 90.
const BEAT_5: f64 = 2.0 + US_90 as f64 / 1e6;

fn vlq(mut v: u32) -> Vec<u8> {
    let mut out = vec![(v & 0x7f) as u8];
    v >>= 7;
    while v > 0 {
        out.insert(0, (v & 0x7f) as u8 | 0x80);
        v >>= 7;
    }
    out
}

/// A track from `(tick, bytes)` events in tick order.
fn track(events: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut last = 0;
    for (tick, bytes) in events {
        out.extend(vlq(tick - last));
        out.extend(bytes);
        last = *tick;
    }
    out.extend(vlq(0));
    out.extend([0xff, 0x2f, 0x00]);
    out
}

fn smf(tracks: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"MThd".to_vec();
    out.extend(6u32.to_be_bytes());
    out.extend(1u16.to_be_bytes());
    out.extend((tracks.len() as u16).to_be_bytes());
    out.extend(480u16.to_be_bytes());
    for t in tracks {
        out.extend(b"MTrk");
        out.extend((t.len() as u32).to_be_bytes());
        out.extend(t);
    }
    out
}

fn name(text: &str) -> Vec<u8> {
    let mut v = vec![0xff, 0x03, text.len() as u8];
    v.extend(text.as_bytes());
    v
}

fn tempo(us: u32) -> Vec<u8> {
    vec![0xff, 0x51, 3, (us >> 16) as u8, (us >> 8) as u8, us as u8]
}

fn bend(channel: u8, value: u16) -> Vec<u8> {
    vec![0xe0 | channel, (value & 0x7f) as u8, (value >> 7) as u8]
}

/// The phrase: a conductor track (120 bpm, 90 from beat 4) and a lead track. C3 on channel 1 from beat 0 and G4 on
/// channel 2 from beat 0.5, both to beat 5; channel 1 bends +1 semitone at beat 1, channel 2 bends -1 at beat 2
/// (14-bit values at the default range of 2); CC 1 to 127 at beat 2.5; and a CC 7, a program change and a time
/// signature, which the performance cannot carry.
fn phrase() -> Vec<u8> {
    let conductor = track(&[
        (0, name("tempo")),
        (0, tempo(500_000)),
        (0, vec![0xff, 0x58, 4, 4, 2, 24, 8]),
        (1920, tempo(US_90)),
    ]);
    let lead = track(&[
        (0, name("lead")),
        (0, vec![0x90, 48, 100]),
        (240, vec![0x91, 67, 80]),
        (480, bend(0, 12_288)),
        (960, bend(1, 4096)),
        (1200, vec![0xb0, 1, 127]),
        (1200, vec![0xb0, 7, 90]),
        (1200, vec![0xc0, 5]),
        (2400, vec![0x80, 48, 0]),
        (2400, vec![0x91, 67, 0]),
    ]);
    smf(&[conductor, lead])
}

/// A sine with a reset phase, a full sustain and a 50 ms release; the mod wheel takes osc1's level down by 60 %.
fn sine() -> Patch {
    let mut p = Patch::init();
    p.generators[0].values[OscParam::Wave.index()] = Wave::Sine.index() as f32;
    p.generators[0].values[OscParam::PhaseMode.index()] = PhaseMode::Reset.index() as f32;
    let env = &mut p.modulators[0].values;
    env[AdsrParam::Attack.index()] = 2.0;
    env[AdsrParam::Sustain.index()] = 100.0;
    env[AdsrParam::Release.index()] = 50.0;
    p.routes.push(Route {
        src: "modwheel".parse().unwrap(),
        dst: "osc1.level".parse().unwrap(),
        depth: -60.0,
    });
    p
}

/// Run `enth perf from-midi` and check its object against its type, exactly (no rounding).
fn from_midi(args: &[&str]) -> (PerfFromMidiOut, serde_json::Value) {
    let mut all = vec!["perf", "from-midi"];
    all.extend_from_slice(args);
    let o = run(&all);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let v = json(&o);
    let t: PerfFromMidiOut = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(enth_cli::out::to_exact_value(&t), v, "printed exactly");
    assert_eq!(t.schema, "enth.perf-from-midi/1");
    (t, v)
}

/// A second-order Butterworth section (RBJ cookbook), run forward then backward twice: zero phase (`pitch.rs`'s).
fn split(x: &[f32], cutoff_hz: f64, high: bool) -> Vec<f32> {
    let w = std::f64::consts::TAU * cutoff_hz / SR;
    let (s, c) = (w.sin(), w.cos());
    let alpha = s / (2.0 * std::f64::consts::FRAC_1_SQRT_2);
    let (b0, b1, b2) = if high {
        (f64::midpoint(1.0, c), -(1.0 + c), f64::midpoint(1.0, c))
    } else {
        ((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0)
    };
    let (a0, a1, a2) = (1.0 + alpha, -2.0 * c, 1.0 - alpha);
    let pass = |input: &[f64]| -> Vec<f64> {
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        input
            .iter()
            .map(|&x0| {
                let y0 = (b0 * x0 + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2) / a0;
                (x2, x1, y2, y1) = (x1, x0, y1, y0);
                y0
            })
            .collect()
    };
    let mut y: Vec<f64> = x.iter().map(|&v| f64::from(v)).collect();
    for _ in 0..2 {
        y = pass(&y);
        y.reverse();
        y = pass(&y);
        y.reverse();
    }
    y.into_iter().map(|v| v as f32).collect()
}

/// The median pitch (cents against `ref_hz`) YIN reads between `from` and `to` seconds.
fn cents(x: &[f32], ref_hz: f64, from: f64, to: f64) -> f64 {
    const FRAME: usize = 2048;
    let mut planner = FftPlanner::new(FftPath::Scalar);
    let mut yin = Yin::new(&mut planner, SR, FRAME, 60.0, 2000.0);
    let window = (FRAME - (SR / 60.0) as usize) as f64;
    let hop = 240;
    let mut v: Vec<f64> = yin
        .track(x, hop)
        .into_iter()
        .enumerate()
        .filter_map(|(i, f)| {
            let hz = f?;
            let t = ((i * hop) as f64 + f64::midpoint(window, SR / hz)) / SR;
            (t >= from && t <= to).then(|| 1200.0 * (hz / ref_hz).log2())
        })
        .collect();
    assert!(v.len() > 5, "voiced frames between {from} and {to} s");
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

fn rms(x: &[f32], from: f64, to: f64) -> f64 {
    let w = &x[(from * SR) as usize..(to * SR) as usize];
    (w.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / w.len() as f64).sqrt()
}

/// A 14-bit bend at the default range of 2, in cents, as the plugin plays it.
fn cents_of(value: u16) -> f64 {
    f64::from(enth_render::bend_semitones(value, 2.0)) * 100.0
}

fn hz(key: f64) -> f64 {
    440.0 * 2f64.powf((key - 69.0) / 12.0)
}

#[test]
fn a_phrase_with_bends_on_two_channels_a_mod_wheel_move_and_a_tempo_change_plays_as_written() {
    let s = Scratch::new("perf_from_midi_phrase");
    let mid = s.path("phrase.mid");
    std::fs::write(&mid, phrase()).unwrap();
    let out = s.path("phrase.perf.json");
    let (o, v) = from_midi(&[&mid, "--out", &out]);
    // Exact times through the tempo map: the note-offs at beat 5, after the change to 90 bpm.
    let f = &o.perf;
    assert_eq!(f.notes.len(), 2);
    assert_eq!(
        (f.notes[0].on_s, f.notes[0].off_s, f.notes[0].vel),
        (0.0, BEAT_5, 100)
    );
    assert_eq!(
        (f.notes[1].on_s, f.notes[1].off_s, f.notes[1].vel),
        (0.25, BEAT_5, 80)
    );
    assert_eq!(f.dur_s.to_bits(), (BEAT_5 + 1.5).to_bits());
    assert_eq!((o.bpm, o.tempo_changes, f.bpm), (120.0, 1, Some(120.0)));
    // Two channels: each note carries its own channel's bend as its `pitch` curve, and no `bend`.
    assert_eq!((o.bend.as_str(), o.channels.clone()), ("pitch", vec![1, 2]));
    let pts = |i: usize| -> Vec<(f64, f64)> {
        f.notes[i]
            .pitch
            .iter()
            .map(|p| (p.time_s, p.cents))
            .collect()
    };
    // The plugin's 14-bit mapping: 12288 is 4096/8191 of the upper half (+1.0001 semitones), 4096 is -1 exactly.
    let (up, down) = (cents_of(12_288), cents_of(4096));
    assert_eq!(down, -100.0);
    assert_eq!(pts(0), vec![(0.0, 0.0), (0.5, 0.0), (0.5, up)]);
    assert_eq!(pts(1), vec![(0.25, 0.0), (1.0, 0.0), (1.0, down)]);
    assert_eq!(f.bend, Vec::new());
    // CC 1 is a mod-wheel move; the rest is dropped and said.
    assert_eq!(f.controls.len(), 1);
    assert_eq!(
        (
            f.controls[0].control.as_str(),
            f.controls[0].time_s,
            f.controls[0].value
        ),
        ("modwheel", 1.25, 1.0)
    );
    let dropped: Vec<(String, usize)> = o
        .dropped
        .iter()
        .map(|d| (d.what.clone(), d.count))
        .collect();
    assert_eq!(
        dropped,
        vec![
            ("CC 7".to_owned(), 1),
            ("program change".to_owned(), 1),
            ("time signature".to_owned(), 1)
        ]
    );
    assert_eq!(
        (o.counts.notes, o.counts.bends, o.counts.mod_wheel_moves),
        (2, 2, 1)
    );
    // The file written is the printed performance, and it reads back as `--perf` does.
    let written: PerfFile = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(written, o.perf);
    assert_eq!(v["perf"]["notes"][0]["off_s"].as_f64(), Some(BEAT_5));
    let perf = Perf::from_file(&written, Source::Flag).unwrap();

    // The render plays it: each note's pitch before and after its own bend, the other unmoved.
    let x = render(&sine(), &perf.to_render(), &RenderSpec::default())
        .unwrap()
        .mid();
    let low = split(&x, 226.0, false);
    let high = split(&x, 226.0, true);
    let c3 = |a, b| cents(&low, hz(48.0), a, b);
    let g4 = |a, b| cents(&high, hz(67.0), a, b);
    let readings = [
        ("C3 before its bend", c3(0.08, 0.45), 0.0),
        ("C3 after", c3(0.6, 2.5), up),
        ("G4 while C3 bends", g4(0.4, 0.95), 0.0),
        ("G4 after its bend", g4(1.1, 2.5), -100.0),
        ("C3 while G4 bends", c3(0.6, 1.4), up),
    ];
    for (what, got, want) in readings {
        println!("{what}: {got:+.2} cents (want {want:+})");
        assert!((got - want).abs() < 2.0, "{what}: {got} cents, want {want}");
    }
    // The mod wheel at 1.25 s takes the level down; the notes sound until beat 5 (2.667 s, not 2.5 s at 120 bpm),
    // then release.
    let (before, after) = (rms(&x, 1.1, 1.24), rms(&x, 1.3, 1.6));
    let (late, gone) = (rms(&x, 2.55, 2.66), rms(&x, 2.78, 2.9));
    println!(
        "level: {before:.4} -> {after:.4} at the CC 1 move; {late:.4} before beat 5, {gone:.6} after"
    );
    assert!(after < 0.6 * before, "the mod wheel lowers the level");
    assert!(
        late > 0.8 * after,
        "still held after 2.5 s: the tempo change moved the note-off"
    );
    assert!(gone < 0.01 * late, "released at beat 5");
    // `enth render` with the file plays the same samples.
    let s_patch = s.write("sine.patch.json", &sine().to_json());
    let wav = s.path("phrase.wav");
    let r = run(&["render", &s_patch, "--perf", &out, "--out", &wav]);
    assert_eq!(r.code, 0, "{}", r.stdout);
    let d = enth_cli::wav::decode(&std::fs::read(&wav).unwrap()).unwrap();
    assert_eq!(d.mono, x);
    assert_eq!(d.meta.unwrap().perf.bpm, Some(120.0));
}

#[test]
fn a_window_drops_or_starts_held_notes_and_chases_bends_and_the_wheel() {
    let s = Scratch::new("perf_from_midi_window");
    let mid = s.path("phrase.mid");
    std::fs::write(&mid, phrase()).unwrap();
    // From 1.0 s both notes are already sounding: left out by default, so no note is left.
    let o = run(&["perf", "from-midi", &mid, "--start", "1.0"]);
    assert_eq!(
        (o.code, json(&o)["error"].as_str()),
        (3, Some("no_notes")),
        "{}",
        o.stdout
    );
    // Started at 0, they carry the bends in effect there (G4's change at exactly 1.0 s included), and the wheel's
    // move at 1.25 s lands at 0.25 s.
    let (o, _) = from_midi(&[&mid, "--start", "1s", "--held-notes", "start"]);
    let f = &o.perf;
    assert_eq!((o.counts.held_at_start, o.counts.started_at_zero), (2, 2));
    assert_eq!(f.notes[0].on_s, 0.0);
    assert_eq!(f.notes[0].off_s.to_bits(), (BEAT_5 - 1.0).to_bits());
    assert_eq!(f.notes[0].pitch[0].cents, cents_of(12_288));
    assert_eq!(f.notes[1].pitch[0].cents, -100.0);
    assert!(
        f.notes.iter().all(|n| n.pitch.len() == 1),
        "no later change: {:?}",
        f.notes
    );
    assert_eq!((f.controls[0].time_s, f.controls[0].value), (0.25, 1.0));
    // A short window: notes held past its end keep their note-off; the tempo change after it is not counted.
    let (o, _) = from_midi(&[&mid, "--dur", "1.5"]);
    assert_eq!(
        (o.perf.dur_s, o.counts.held_past_end, o.tempo_changes),
        (1.5, 2, 0)
    );
    assert_eq!(o.perf.notes[0].off_s.to_bits(), BEAT_5.to_bits());
    // From 1.3 s the wheel is chased: a move at 0 to its value then.
    let (o, _) = from_midi(&[&mid, "--start", "1.3", "--held-notes", "start"]);
    assert_eq!(
        (o.perf.controls[0].time_s, o.perf.controls[0].value),
        (0.0, 1.0)
    );
    // Tracks by number or name; the conductor track holds no note.
    let (o, _) = from_midi(&[&mid, "--track", "LEAD"]);
    assert_eq!(
        o.tracks.iter().map(|t| t.used).collect::<Vec<_>>(),
        vec![false, true]
    );
    assert_eq!(
        o.perf.bpm,
        Some(120.0),
        "the tempo map is read from every track"
    );
    let o = run(&["perf", "from-midi", &mid, "--track", "1"]);
    assert_eq!(json(&o)["error"], "no_notes");
    let o = run(&["perf", "from-midi", &mid, "--track", "bass"]);
    assert_eq!((o.code, json(&o)["error"].as_str()), (2, Some("bad_track")));
}

#[test]
fn notes_on_one_channel_share_the_performances_bend() {
    let s = Scratch::new("perf_from_midi_one_channel");
    // Two notes on channel 3 under one bend; channel 4 bends with no note (dropped); CC 121 recentres.
    let t = track(&[
        (0, vec![0x92, 60, 100]),
        (0, vec![0x92, 64, 100]),
        (240, bend(2, 16_383)),
        (240, bend(3, 0)),
        (480, vec![0xb2, 121, 0]),
        (960, vec![0x82, 60, 0]),
        (960, vec![0x82, 64, 0]),
    ]);
    let mid = s.path("chord.mid");
    std::fs::write(&mid, smf(&[t])).unwrap();
    let (o, _) = from_midi(&[&mid, "--bend-range", "12"]);
    assert_eq!((o.bend.as_str(), o.channels.clone()), ("bend", vec![3]));
    let top = f64::from(enth_render::bend_semitones(16_383, 12.0)) * 100.0;
    let b: Vec<(f64, f64)> = o.perf.bend.iter().map(|p| (p.time_s, p.cents)).collect();
    assert_eq!(
        b,
        vec![(0.0, 0.0), (0.25, 0.0), (0.25, top), (0.5, top), (0.5, 0.0)]
    );
    assert_eq!(o.perf.bend_range, Some(12.0));
    assert!(o.perf.notes.iter().all(|n| n.pitch.is_empty()));
    assert_eq!(
        o.dropped[0].what,
        "pitch bend on a channel with no note kept"
    );
    // The performance plays through the 14-bit grid of +-12 semitones: the top of the range, exactly.
    let p = Perf::from_file(&o.perf, Source::Flag).unwrap();
    let r = p.to_render();
    assert_eq!(
        r.bends[0].semitones,
        enth_render::bend_semitones(16_383, 12.0)
    );
    assert_eq!(r.bends.last().unwrap().semitones, 0.0);
}

/// An MPE phrase (lane MPE): the lower zone, two notes on member channels 2 and 3, each with its own bend (the
/// members' range of 48), pressure and CC 74, and the master channel 1 bending and pressing for both.
fn mpe_phrase(mcm: bool) -> Vec<u8> {
    let mut events = Vec::new();
    if mcm {
        // The MPE Configuration Message: RPN 6 on channel 1, 15 member channels.
        events.extend([
            (0, vec![0xb0, 100, 6]),
            (0, vec![0xb0, 101, 0]),
            (0, vec![0xb0, 6, 15]),
        ]);
    }
    events.extend([
        (0, vec![0x91, 60, 100]),
        (0, vec![0x92, 67, 90]),
        (240, bend(1, 8128)),
        (480, bend(2, 7680)),
        (480, vec![0xd1, 64]),
        (720, vec![0xb2, 74, 127]),
        (960, bend(0, 12_288)),
        (960, vec![0xd0, 127]),
        (1440, vec![0x81, 60, 0]),
        // After its note-off: the first note keeps the values it had (MPE section 3.3).
        (1680, bend(1, 8192)),
        (1680, vec![0xd1, 0]),
        (1920, vec![0x82, 67, 0]),
    ]);
    smf(&[track(&events)])
}

#[test]
fn an_mpe_phrase_gives_each_note_its_own_channel_and_every_note_the_masters() {
    let s = Scratch::new("perf_from_midi_mpe");
    let with_mcm = s.path("mcm.mid");
    std::fs::write(&with_mcm, mpe_phrase(true)).unwrap();
    let saved = s.path("saved.mid");
    std::fs::write(&saved, mpe_phrase(false)).unwrap();
    let (o, _) = from_midi(&[&with_mcm]);
    // The saved mode (--mpe) and the file's own MCM give the same performance.
    let (o2, _) = from_midi(&[&saved, "--mpe", "lower"]);
    assert_eq!(o.perf, o2.perf);
    let f = &o.perf;
    assert_eq!(
        (o.bend.as_str(), o.channels.clone()),
        ("bend+pitch", vec![2, 3])
    );
    let xy = |v: &[enth_cli::schema::PitchPointFile]| -> Vec<(f64, f64)> {
        v.iter().map(|p| (p.time_s, p.cents)).collect()
    };
    let tv = |v: &[enth_cli::schema::ValuePointFile]| -> Vec<(f64, f64)> {
        v.iter().map(|p| (p.time_s, p.value)).collect()
    };
    // The master's bend (+-2) is the performance's; each member's (+-48: 8128 is -0.375, 7680 is -3 semitones,
    // exactly) is its note's own.
    let up = cents_of(12_288);
    assert_eq!(xy(&f.bend), vec![(0.0, 0.0), (1.0, 0.0), (1.0, up)]);
    assert_eq!(f.bend_range, None);
    assert_eq!(
        xy(&f.notes[0].pitch),
        vec![(0.0, 0.0), (0.25, 0.0), (0.25, -37.5)],
        "frozen at its note-off: the bend back at 1.75 s is not its"
    );
    assert_eq!(
        xy(&f.notes[1].pitch),
        vec![(0.0, 0.0), (0.5, 0.0), (0.5, -300.0)]
    );
    // Pressure and CC 74 the same way; a note's own values are exact (no 7-bit grid), the performance's on it.
    assert_eq!(tv(&f.pressure), vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)]);
    assert_eq!(tv(&f.timbre), []);
    let p64 = f64::from(64.0f32 / 127.0);
    assert_eq!(
        tv(&f.notes[0].pressure),
        vec![(0.0, 0.0), (0.5, 0.0), (0.5, p64)]
    );
    assert!(f.notes[0].timbre.is_empty() && f.notes[1].pressure.is_empty());
    assert_eq!(
        tv(&f.notes[1].timbre),
        vec![(0.0, 0.0), (0.75, 0.0), (0.75, 1.0)]
    );
    assert!(o.dropped.is_empty(), "{:?}", o.dropped);
    assert!(
        o.notes.iter().any(|n| n.starts_with("MPE:")),
        "{:?}",
        o.notes
    );
    // The performance renders through the same sums the plugin makes: per note, the master's value plus its own.
    let r = Perf::from_file(f, Source::Flag).unwrap().to_render();
    assert_eq!(r.note_pressure.last().unwrap().value, 64.0 / 127.0);
    assert_eq!(r.pressure.last().unwrap().value, 1.0);
    // Without MPE, the same events are plain channels: each note hears its channel's bend at the default range,
    // after its note-off too (as the plugin plays it outside MPE).
    let (plain, _) = from_midi(&[&saved]);
    assert_eq!(plain.bend.as_str(), "pitch");
    let d = cents_of(8128);
    assert_eq!(
        xy(&plain.perf.notes[0].pitch),
        vec![(0.0, 0.0), (0.25, 0.0), (0.25, d), (1.75, d), (1.75, 0.0)]
    );
    assert!(
        plain
            .dropped
            .iter()
            .any(|d| d.what.starts_with("channel pressure"))
    );
}

#[test]
fn bad_files_and_flags_are_clear_errors() {
    let s = Scratch::new("perf_from_midi_bad");
    let not_midi = s.write("x.mid", "RIFF but not MIDI");
    let o = run(&["perf", "from-midi", &not_midi]);
    assert_eq!((o.code, json(&o)["error"].as_str()), (3, Some("bad_midi")));
    let o = run(&["perf", "from-midi", &s.path("missing.mid")]);
    assert_eq!(o.code, 5);
    let mid = s.path("phrase.mid");
    std::fs::write(&mid, phrase()).unwrap();
    for (flags, code) in [
        (vec!["--start", "soon"], "bad_window"),
        (vec!["--dur", "500"], "bad_window"),
        (vec!["--bend-range", "0"], "bad_bend_range"),
        (vec!["--bend-range", "200"], "bad_bend_range"),
        (vec!["--bend-range", "2.5"], "bad_bend_range"),
        (vec!["--held-notes", "keep"], "usage"),
    ] {
        let mut args = vec!["perf", "from-midi", &mid];
        args.extend(flags.iter().copied());
        let o = run(&args);
        assert_eq!(
            (o.code, json(&o)["error"].as_str()),
            (2, Some(code)),
            "{flags:?}: {}",
            o.stdout
        );
        assert_ne!(json(&o)["hint"].as_str().unwrap(), "");
    }
    // A long file without --dur: the clip would pass 120 s.
    let long = track(&[(0, vec![0x90, 60, 100]), (400_000, vec![0x80, 60, 0])]);
    let long_mid = s.path("long.mid");
    std::fs::write(&long_mid, smf(&[long])).unwrap();
    let o = run(&["perf", "from-midi", &long_mid]);
    assert_eq!(json(&o)["error"], "too_long");
    let (o, _) = from_midi(&[&long_mid, "--dur", "10"]);
    assert_eq!(o.counts.held_past_end, 1);
}

/// C1 of the fourth review (lane HRN): two notes of one key and channel at once. REAPER 7.82 sends no note ids, so the
/// plugin's engine takes a note-off as a wildcard and ends every held voice of the key; REAPER's own notes
/// (`MIDI_GetNote`) pair the same way. Measured by `reaper-test`'s `overlap` scenario (CLAP and VST3: after the first
/// note-off both notes are silent, in an overlapping pair and in a nested one). The performance must end them there
/// too: here at 120 bpm and 480 ticks a beat, A3 at velocity 127 from 0.5 s and at velocity 40 from 1.0 s, note-offs
/// at 1.5 s and 2.5 s; then a nested pair (127 from 3.5 s, 40 from 4.0 to 4.5 s, the 127's note-off at 6.0 s). A
/// second track's note-off of C4 ends the first track's C4 too: the plugin cannot tell the tracks apart.
#[test]
fn overlapping_notes_of_one_key_end_together_at_the_first_note_off() {
    let s = Scratch::new("perf_from_midi_overlap");
    let on = |key: u8, vel: u8| vec![0x90, key, vel];
    let off = |key: u8| vec![0x80, key, 0];
    let conductor = track(&[(0, tempo(500_000))]);
    let lead = track(&[
        (480, on(57, 127)),
        (960, on(57, 40)),
        (1440, off(57)),
        (2400, off(57)),
        (3360, on(57, 127)),
        (3840, on(57, 40)),
        (4320, off(57)),
        (5760, off(57)),
        (6240, on(60, 100)),
        (7680, off(60)),
    ]);
    let other = track(&[(6720, on(60, 90)), (6912, off(60))]);
    let mid = s.path("overlap.mid");
    std::fs::write(&mid, smf(&[conductor, lead, other])).unwrap();
    let (out, _) = from_midi(&[&mid]);
    let notes: Vec<(NoteRef, f64, f64, u8)> = out
        .perf
        .notes
        .iter()
        .map(|n| (n.note.clone(), n.on_s, n.off_s, n.vel))
        .collect();
    let a3 = |on: f64, off: f64, vel: u8| (NoteRef::Name("A3".to_owned()), on, off, vel);
    let c4 = |on: f64, off: f64, vel: u8| (NoteRef::Name("C4".to_owned()), on, off, vel);
    assert_eq!(
        notes,
        [
            a3(0.5, 1.5, 127),
            a3(1.0, 1.5, 40),
            a3(3.5, 4.5, 127),
            a3(4.0, 4.5, 40),
            c4(6.5, 7.2, 100),
            c4(7.0, 7.2, 90),
        ],
        "{:#?}",
        out.perf.notes
    );
    let said = out.notes.join(" | ");
    assert!(
        said.contains(
            "3 note-off(s) ended more than one held note of their key and channel at once"
        ) && said.contains("as REAPER and the plugin play it"),
        "{said}"
    );
}
