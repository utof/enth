//! Pitch curves in `enth.perf/1` (lane PB): the backlog's December 14 request 1, measured with the repo's own YIN
//! (`enth_analysis::pitch`), and every command that renders a performance taking one.
//!
//! The chords are split into their notes by a zero-phase Butterworth low- or high-pass (test scaffolding, notes
//! 1.5 octaves or more apart), then each is tracked by YIN.
#![allow(clippy::disallowed_methods, reason = "tests do file I/O")]

mod common;

use common::{Scratch, json, run};
use enth_analysis::fft::{FftPath, FftPlanner};
use enth_analysis::pitch::Yin;
use enth_cli::perf::{Perf, Source};
use enth_cli::schema::PerfFile;
use enth_patch::Patch;
use enth_patch::catalogue::{AdsrParam, OscParam, PhaseMode, VoiceMode, VoiceParam, Wave};
use enth_render::{RenderSpec, render};

const SR: f64 = 48_000.0;

/// A sine with a reset phase, a full sustain and a `release_ms` release.
fn sine(release_ms: f32) -> Patch {
    let mut p = Patch::init();
    p.generators[0].values[OscParam::Wave.index()] = Wave::Sine.index() as f32;
    p.generators[0].values[OscParam::PhaseMode.index()] = PhaseMode::Reset.index() as f32;
    let env = &mut p.modulators[0].values;
    env[AdsrParam::Attack.index()] = 2.0;
    env[AdsrParam::Sustain.index()] = 100.0;
    env[AdsrParam::Release.index()] = release_ms;
    p
}

fn perf(text: &str) -> Perf {
    let f: PerfFile = serde_json::from_str(text).expect("the test's perf parses");
    Perf::from_file(&f, Source::Flag).expect("the test's perf is valid")
}

fn render_mid(patch: &Patch, p: &Perf) -> Vec<f32> {
    render(patch, &p.to_render(), &RenderSpec::default())
        .expect("renders")
        .mid()
}

/// A second-order Butterworth section (RBJ cookbook), run forward then backward: zero phase.
fn biquad_zero_phase(x: &[f32], cutoff_hz: f64, high: bool) -> Vec<f32> {
    let w = std::f64::consts::TAU * cutoff_hz / SR;
    let (s, c) = (w.sin(), w.cos());
    let alpha = s / (2.0 * std::f64::consts::FRAC_1_SQRT_2);
    let (b0, b1, b2) = if high {
        (f64::midpoint(1.0, c), -(1.0 + c), f64::midpoint(1.0, c))
    } else {
        ((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0)
    };
    let (a0, a1, a2) = (1.0 + alpha, -2.0 * c, 1.0 - alpha);
    let run = |input: &[f64]| -> Vec<f64> {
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
        y = run(&y);
        y.reverse();
        y = run(&y);
        y.reverse();
    }
    y.into_iter().map(|v| v as f32).collect()
}

/// YIN every 5 ms over a 2048-frame block: (time, cents relative to `ref_hz`). The time is the centre of what YIN
/// compared: its integration window (2048 − 800 frames) plus one period.
fn track(x: &[f32], ref_hz: f64) -> Vec<(f64, Option<f64>)> {
    const FRAME: usize = 2048;
    const F_MIN: f64 = 60.0;
    let mut planner = FftPlanner::new(FftPath::Scalar);
    let mut yin = Yin::new(&mut planner, SR, FRAME, F_MIN, 2000.0);
    let window = (FRAME - (SR / F_MIN) as usize) as f64;
    let hop = 240;
    yin.track(x, hop)
        .into_iter()
        .enumerate()
        .map(|(i, f)| {
            let centre = f.map_or(window / 2.0, |hz| f64::midpoint(window, SR / hz));
            let t = ((i * hop) as f64 + centre) / SR;
            (t, f.map(|hz| 1200.0 * (hz / ref_hz).log2()))
        })
        .collect()
}

/// The median of the voiced readings between `from` and `to` seconds, and their spread (max − min).
fn median_in(track: &[(f64, Option<f64>)], from: f64, to: f64) -> (f64, f64) {
    let mut v: Vec<f64> = track
        .iter()
        .filter(|(t, _)| *t >= from && *t <= to)
        .filter_map(|(_, c)| *c)
        .collect();
    assert!(v.len() > 5, "voiced frames between {from} and {to} s");
    v.sort_by(f64::total_cmp);
    (v[v.len() / 2], v[v.len() - 1] - v[0])
}

fn hz(key: f64) -> f64 {
    440.0 * 2f64.powf((key - 69.0) / 12.0)
}

#[test]
fn one_note_holds_while_another_moves_by_one_step_of_31_tet() {
    // C3 held; G4 rises by 1200/31 cents between 0.3 and 0.6 s and stays there.
    let step = 1200.0 / 31.0;
    let p = perf(&format!(
        r#"{{"notes":[{{"note":"C3","on_s":0,"off_s":1.2}},
                    {{"note":"G4","on_s":0,"off_s":1.2,
                      "pitch":[{{"time_s":0.3,"cents":0}},{{"time_s":0.6,"cents":{step}}}]}}],
            "dur_s":1.4}}"#
    ));
    let x = render_mid(&sine(50.0), &p);
    let low = track(&biquad_zero_phase(&x, 226.0, false), hz(48.0));
    let high = track(&biquad_zero_phase(&x, 226.0, true), hz(67.0));
    let (held, held_spread) = median_in(&low, 0.1, 1.1);
    let (before, _) = median_in(&high, 0.1, 0.27);
    let (after, after_spread) = median_in(&high, 0.65, 1.1);
    println!(
        "31-TET: held C3 {held:+.3} ct (spread {held_spread:.3}), G4 before {before:+.3} ct, after {after:+.3} ct \
         (target {step:.3}, spread {after_spread:.3})"
    );
    assert!(held.abs() < 0.5, "the held note does not move: {held}");
    assert!(
        held_spread < 1.0,
        "the held note stays put while the other moves: {held_spread}"
    );
    assert!(before.abs() < 0.5, "{before}");
    assert!((after - step).abs() < 0.5, "{after} against {step}");
    assert!(after_spread < 1.0, "{after_spread}");
}

/// How far a clip is from a sinusoid with the phase path `phase` (radians per frame, summed): in 10 ms windows from
/// `from` to `to` seconds, the share of each window's energy that `a·sin φ + b·cos φ` (least squares) leaves
/// unexplained, in dB. A zipper (a stepped pitch) shows as energy off the ideal path. (worst, median).
fn off_chirp_db(x: &[f32], phase: &[f64], from: f64, to: f64) -> (f64, f64) {
    let win = 480;
    let mut out = Vec::new();
    let mut i = (from * SR) as usize;
    while i + win <= ((to * SR) as usize).min(x.len()) {
        let (mut ss, mut cc, mut sc, mut xs, mut xc, mut xx) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for k in i..i + win {
            let (s, c, v) = (phase[k].sin(), phase[k].cos(), f64::from(x[k]));
            (ss, cc, sc, xs, xc, xx) = (
                ss + s * s,
                cc + c * c,
                sc + s * c,
                xs + v * s,
                xc + v * c,
                xx + v * v,
            );
        }
        let det = ss * cc - sc * sc;
        let a = (xs * cc - xc * sc) / det;
        let b = (xc * ss - xs * sc) / det;
        let explained = a * xs + b * xc;
        out.push(10.0 * ((xx - explained).max(1e-30) / xx).log10());
        i += win;
    }
    out.sort_by(f64::total_cmp);
    (out[out.len() - 1], out[out.len() / 2])
}

/// The phase path of a sine at `base_hz` moved by `cents(t)`, sampled at the frame starts.
fn chirp_phase(frames: usize, base_hz: f64, cents: impl Fn(f64) -> f64) -> Vec<f64> {
    let mut phase = Vec::with_capacity(frames);
    let mut acc = 0.0;
    for n in 0..frames {
        phase.push(acc);
        let f = base_hz * 2f64.powf(cents(n as f64 / SR) / 1200.0);
        acc += std::f64::consts::TAU * f / SR;
    }
    phase
}

#[test]
fn a_bent_sine_follows_the_ideal_chirp_without_zipper() {
    // One A3 whose own curve goes up 4 semitones, down to -4 and back, all linear (1333 cents a second).
    let p = perf(
        r#"{"notes":[{"note":"A3","on_s":0,"off_s":1.3,
             "pitch":[{"time_s":0.2,"cents":0},{"time_s":0.5,"cents":400},
                      {"time_s":0.8,"cents":-400},{"time_s":1.1,"cents":0}]}],
            "dur_s":1.4}"#,
    );
    let curve = |t: f64| enth_render::curve_at(&p.pitch.notes[0].curve, t);
    let x = render_mid(&sine(30.0), &p);
    // The engine plays the curve one 32-frame segment late (each segment ramps to the curve's value at its start).
    let lag = 32.0 / SR;
    let ideal = chirp_phase(x.len(), 220.0, |t| curve(t - lag));
    let (worst, median) = off_chirp_db(&x, &ideal, 0.05, 1.25);
    let on_time = chirp_phase(x.len(), 220.0, curve);
    let (worst_on_time, _) = off_chirp_db(&x, &on_time, 0.05, 1.25);
    // For scale: the same curve played as a zipper, one step every 10 ms.
    let stepped = chirp_phase(x.len(), 220.0, |t| curve((t * 100.0).floor() / 100.0));
    let (zipper, _) = off_chirp_db(&x, &stepped, 0.05, 1.25);
    println!(
        "bent sine against the ideal chirp: worst {worst:.1} dB, median {median:.1} dB off the path \
         (against the curve with no lag: worst {worst_on_time:.1} dB; against a 10 ms zipper: {zipper:.1} dB)"
    );
    assert!(worst < -60.0, "{worst}");
    assert!(
        zipper > worst + 20.0,
        "the measure tells a zipper apart: {zipper} against {worst}"
    );
}

#[test]
fn a_legato_phrase_follows_a_bend_of_plus_and_minus_four_semitones() {
    // Legato: A3, then C4 tied to it at 0.6 s, under one bend curve that goes up 4 semitones, down to -4 and back
    // (bend_range 12, the 14-bit grid of 0.15 cents).
    let mut patch = sine(30.0);
    patch.voice.values[VoiceParam::Mode.index()] = VoiceMode::Legato.index() as f32;
    let p = perf(
        r#"{"notes":[{"note":"A3","on_s":0,"off_s":0.65},{"note":"C4","on_s":0.6,"off_s":1.3}],
            "bend":[{"time_s":0.2,"cents":0},{"time_s":0.5,"cents":400},
                    {"time_s":0.8,"cents":-400},{"time_s":1.1,"cents":0}],
            "bend_range":12,"dur_s":1.4}"#,
    );
    let want = |t: f64| enth_render::curve_at(&p.pitch.bend, t) + if t < 0.6 { 0.0 } else { 300.0 };
    let x = render_mid(&patch, &p);
    let t = track(&x, 220.0);
    let mut worst: f64 = 0.0;
    let mut n = 0;
    for &(time, cents) in &t {
        // Away from the corners and the tie (YIN compares about 30 ms) and the ends.
        let near_corner = [0.2, 0.5, 0.6, 0.8, 1.1]
            .iter()
            .any(|c| (time - c).abs() < 0.035);
        if !(0.05..1.25).contains(&time) || near_corner {
            continue;
        }
        worst = worst.max((cents.expect("voiced") - want(time)).abs());
        n += 1;
    }
    println!(
        "legato phrase under a +-4 st bend: YIN within {worst:.3} cents of the curve over {n} frames"
    );
    assert!(n > 150);
    assert!(worst < 5.0, "{worst}");
}

#[test]
fn a_released_note_keeps_its_offset_while_a_new_note_is_unbent_and_a_following_note_is_too() {
    // C3 up 100 cents, released at 0.5 s with a 600 ms release; C6 from 0.55 s plays unbent while C3's release still
    // sounds bent. Then A3 bent by +200 cents ends, and a following A3 plays unbent.
    let p = perf(
        r#"{"notes":[{"note":"C3","on_s":0,"off_s":0.5,"cents":100},
                     {"note":"C6","on_s":0.55,"off_s":0.9},
                     {"note":"A3","on_s":1.0,"off_s":1.3,"pitch":[{"time_s":1.05,"cents":0},{"time_s":1.15,"cents":200}]},
                     {"note":"A3","on_s":2.0,"off_s":2.4}],
            "dur_s":2.6}"#,
    );
    let x = render_mid(&sine(600.0), &p);
    // C6 is 35 semitones above C#3: no shared low period for YIN to land on.
    let low = track(&biquad_zero_phase(&x, 400.0, false), hz(49.0));
    let high = track(&biquad_zero_phase(&x, 400.0, true), hz(84.0));
    let (released, _) = median_in(&low, 0.6, 0.85);
    let (fresh, _) = median_in(&high, 0.6, 0.85);
    let all = track(&x, 220.0);
    let (bent, _) = median_in(&all, 1.2, 1.28);
    let (following, _) = median_in(&all, 2.05, 2.35);
    println!(
        "release: C3 +100 ct reads {released:+.3} ct from C#3; new C6 {fresh:+.3} ct; A3 bent {bent:+.3} ct \
         (target +200); the following A3 {following:+.3} ct"
    );
    assert!(
        released.abs() < 1.0,
        "the release keeps its own offset: {released}"
    );
    assert!(fresh.abs() < 1.0, "the new note is unbent: {fresh}");
    assert!((bent - 200.0).abs() < 1.0, "{bent}");
    assert!(
        following.abs() < 0.5,
        "the following note is unbent: {following}"
    );
}

#[test]
fn a_bend_moves_every_note_on_the_14_bit_grid_of_its_range() {
    // C3 and G4 together; the bend goes to +100 cents at 0.5 s (a step: two points at one time).
    let p = perf(
        r#"{"notes":[{"note":"C3","on_s":0,"off_s":1.1},{"note":"G4","on_s":0,"off_s":1.1}],
            "bend":[{"time_s":0.5,"cents":0},{"time_s":0.5,"cents":100}],
            "dur_s":1.2}"#,
    );
    let moves = p.to_render().bends;
    assert_eq!(moves.len(), 1);
    // 100 cents at +-2 semitones is 14-bit value 8192 + 4096; the plugin reads it as 4096 / 8191 * 2.
    assert_eq!(moves[0].semitones, 4096.0 / 8191.0 * 2.0);
    let x = render_mid(&sine(50.0), &p);
    let low = track(&biquad_zero_phase(&x, 226.0, false), hz(48.0));
    let high = track(&biquad_zero_phase(&x, 226.0, true), hz(67.0));
    let (l, _) = median_in(&low, 0.6, 1.0);
    let (h, _) = median_in(&high, 0.6, 1.0);
    println!("bend +100 ct: C3 {l:+.3} ct, G4 {h:+.3} ct");
    assert!(
        (l - 100.0).abs() < 0.5 && (h - 100.0).abs() < 0.5,
        "{l} {h}"
    );
    // Beyond the range is a usage error that names the fix.
    let f: PerfFile = serde_json::from_str(
        r#"{"notes":[{"note":"C3","off_s":1}],"bend":[{"time_s":0,"cents":300}],"dur_s":1}"#,
    )
    .unwrap();
    let e = Perf::from_file(&f, Source::Flag).unwrap_err();
    assert_eq!(e.code(), "bad_perf");
    assert!(e.0.message.contains("bend_range"), "{}", e.0.message);
}

#[test]
fn every_command_that_plays_a_performance_takes_pitch_and_a_wav_keeps_it() {
    let s = Scratch::new("pitch_commands");
    let p = s.new_patch("init", "p.patch.json");
    let q = s.new_patch("init", "q.patch.json");
    let file = s.write(
        "bent.perf.json",
        r#"{"notes":[{"note":"A3","on_s":0,"off_s":0.6,"cents":38.71,
                      "pitch":[{"time_s":0.2,"cents":0},{"time_s":0.4,"cents":-120}]}],
            "bend":[{"time_s":0.1,"cents":0},{"time_s":0.3,"cents":150}],
            "bend_range":12,"dur_s":1}"#,
    );
    let wav = s.path("bent.wav");
    let o = run(&["render", &p, "--perf", &file, "--out", &wav]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let d = enth_cli::wav::decode(&std::fs::read(&wav).unwrap()).unwrap();
    let meta = d.meta.expect("the enth chunk");
    let given: PerfFile = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(meta.perf.notes[0].cents, Some(38.71));
    assert_eq!(meta.perf.notes[0].pitch, given.notes[0].pitch);
    assert_eq!(meta.perf.bend, given.bend);
    assert_eq!(meta.perf.bend_range, Some(12.0));
    // The chunk's performance re-renders the same clip.
    let again = s.path("again.wav");
    let chunk = serde_json::to_string(&meta.perf).unwrap();
    let o = run(&["render", &p, "--perf", &chunk, "--out", &again]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let d2 = enth_cli::wav::decode(&std::fs::read(&again).unwrap()).unwrap();
    assert_eq!(d.mono, d2.mono);
    // Without the pitch the clip differs (the pitch really is played).
    let plain = s.path("plain.wav");
    let o = run(&[
        "render",
        &p,
        "--perf",
        "note=A3,hold=0.6s,dur=1s",
        "--out",
        &plain,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let d3 = enth_cli::wav::decode(&std::fs::read(&plain).unwrap()).unwrap();
    assert_ne!(d.mono, d3.mono);
    assert!(
        !std::fs::read(&plain)
            .unwrap()
            .windows(5)
            .any(|w| w == b"cents"),
        "a performance without pitch writes no pitch fields"
    );
    // Reading the WAV back describes it with its own performance.
    let o = run(&["describe", &wav]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    assert_eq!(json(&o)["perf"]["source"], "wav");
    let step_out = s.path("step.patch.json");
    let listen = s.path("listen");
    for args in [
        vec!["describe", &p, "--perf", &file],
        vec![
            "check",
            &p,
            "--expect",
            "loudness.lufs_i < 0",
            "--perf",
            &file,
        ],
        vec!["compare", "--target", &wav, &p],
        vec!["audition", &p, &wav, "--perf", &file, "--out", &listen],
        vec![
            "render",
            &p,
            "--perf",
            "note=A3,cents=+38.7,hold=0.3s,dur=0.5s",
        ],
        vec![
            "step",
            &p,
            "--set",
            "osc1.level=80",
            "--perf",
            &file,
            "--out",
            &step_out,
        ],
        vec!["diff", &p, &q, "--describe", "--perf", &file],
        vec!["explain", "osc1.level", "--patch", &p, "--perf", &file],
        vec!["match", "--target", &wav, "--start", &p, "--budget", "4"],
    ] {
        let o = run(&args);
        assert_eq!(o.code, 0, "{args:?}: {}", o.stdout);
    }
    // `create` plays one steady note: it takes the performance and says the pitch is not used.
    let o = run(&[
        "create",
        "--target",
        &wav,
        "--candidates",
        "2",
        "--budget",
        "8",
        "--perf",
        &file,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    assert!(
        o.stdout
            .contains("pitch (cents, pitch curves, bend) is not used"),
        "{}",
        o.stdout
    );
}

#[test]
fn bad_pitch_data_is_a_usage_error() {
    let s = Scratch::new("pitch_bad");
    let p = s.new_patch("init", "p.patch.json");
    for bad in [
        r#"{"notes":[{"note":"A3","off_s":1,"cents":"x"}],"dur_s":1}"#,
        r#"{"notes":[{"note":"A3","off_s":1,"cents":12000}],"dur_s":1}"#,
        r#"{"notes":[{"note":"A3","off_s":1,"pitch":[{"time_s":0.5,"cents":0},{"time_s":0.2,"cents":1}]}],"dur_s":1}"#,
        r#"{"notes":[{"note":"A3","off_s":1,"pitch":[{"time_s":0.5}]}],"dur_s":1}"#,
        r#"{"notes":[{"note":"A3","off_s":1}],"bend_range":0,"dur_s":1}"#,
        r#"{"notes":[{"note":"A3","off_s":1}],"bend_range":97,"dur_s":1}"#,
    ] {
        let o = run(&["render", &p, "--perf", bad]);
        assert_eq!(o.code, 2, "{bad}: {}", o.stdout);
        assert_eq!(json(&o)["error"], "bad_perf", "{bad}");
    }
    let o = run(&["render", &p, "--perf", "note=A3,cents=lots"]);
    assert_eq!(json(&o)["error"], "bad_perf");
}
