//! The hidden `partials` module from the CLI (lane SNP, 2026-12-15): its lists (`partials1.ratios`, `.levels`,
//! `.decays`) through `apply` and `get`, a single partial by address, and the round trip through `enth spectrum
//! --partials` (render a known bank, read it back as ratios, levels and decays) at two pitches.
#![allow(
    clippy::disallowed_methods,
    reason = "tests read and write scratch files"
)]

mod common;

use common::{Scratch, json, round_trip, run};
use enth_cli::schema::{GetOut, Reading, SpectrumSnapshotOut};
use insta::assert_json_snapshot;

/// A wine glass (the Csound manual's modal ratios), with levels and decays chosen here.
const RATIOS: &str = "1 2.32 4.25 6.63 9.38";
const LEVELS: &str = "0 -4 -9 -14 -20";
const DECAYS: &str = "6s 3.5s 2s 1.2s 800ms";

/// `init` with its saw replaced by a `partials` bank holding the glass, phases reset, the amplitude envelope flat
/// (attack 0, sustain 100 %) so the partials' own decays are all there is.
fn glass_patch(s: &Scratch, name: &str) -> String {
    let p = s.new_patch("init", name);
    let ops = format!(
        r#"[{{"remove": "osc1"}}, {{"add": "partials", "id": "partials1", "params": {{"phase_mode": "reset"}}}},
            {{"set": "env1.attack", "to": 0}}, {{"set": "env1.sustain", "to": 100}},
            {{"set": "partials1.ratios", "to": "{RATIOS}"}}, {{"set": "partials1.levels", "to": "{LEVELS}"}},
            {{"set": "partials1.decays", "to": "{DECAYS}"}}]"#
    );
    let o = run(&["apply", &p, "--ops", &ops]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    p
}

fn get_text(p: &str, addr: &str) -> String {
    let out: GetOut = round_trip(&run(&["get", p, addr]));
    match out.values.get(addr) {
        Some(Reading::Text(t)) => t.clone(),
        other => panic!("{addr}: {other:?}"),
    }
}

fn numbers(list: &str) -> Vec<f64> {
    list.split_whitespace()
        .map(|e| match e.strip_suffix("ms") {
            Some(ms) => ms.parse::<f64>().unwrap() / 1000.0,
            None => match e.strip_suffix('s') {
                Some(s) => s.parse().unwrap(),
                None => e.parse().unwrap(),
            },
        })
        .collect()
}

#[test]
fn the_lists_set_get_and_edit() {
    let s = Scratch::new("partials_lists");
    let p = glass_patch(&s, "glass.patch.json");
    assert_eq!(get_text(&p, "partials1.ratios"), RATIOS);
    assert_eq!(get_text(&p, "partials1.levels"), LEVELS);
    assert_eq!(get_text(&p, "partials1.decays"), DECAYS);
    // A partial by its own address; the --set sugar for a list.
    let o = run(&[
        "apply",
        &p,
        "--set",
        "partials1.r3=4.3",
        "--set",
        "partials1.levels=0 -3",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    assert_eq!(get_text(&p, "partials1.ratios"), "1 2.32 4.3 6.63 9.38");
    assert_eq!(get_text(&p, "partials1.levels"), "0 -3");
    // Errors name the entry.
    for (set, code) in [
        ("partials1.ratios=1 2 40", "out_of_range"),
        ("partials1.levels=0 -3 loud", "bad_value"),
        (
            "partials1.decays=1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17",
            "bad_op",
        ),
    ] {
        let o = run(&["apply", &p, "--set", set]);
        assert_ne!(o.code, 0, "{set}: {}", o.stdout);
        assert!(o.stdout.contains(code), "{set}: {}", o.stdout);
    }
}

#[test]
fn a_rendered_bank_comes_back_through_spectrum_partials_at_two_pitches() {
    let s = Scratch::new("partials_round_trip");
    let p = glass_patch(&s, "glass.patch.json");
    let (want_r, want_l, want_d) = (numbers(RATIOS), numbers(LEVELS), numbers(DECAYS));
    for note in ["C4", "G5"] {
        let wav = s.path(&format!("glass-{note}.wav"));
        let o = run(&[
            "render", &p, "--note", note, "--hold", "2", "--dur", "2", "--out", &wav,
        ]);
        assert_eq!(o.code, 0, "{}", o.stdout);
        let out: SpectrumSnapshotOut = round_trip(&run(&[
            "spectrum",
            &format!("{wav}@0"),
            "--partials",
            "--decay-at",
            "0.5",
        ]));
        let b = out.partials.expect("a bank");
        assert_eq!(b.into, "partials1");
        assert_eq!(b.partials.len(), 5, "{note}: {b:?}");
        assert_eq!(b.dropped, 0);
        assert_eq!(b.decay_at_s, Some(0.5));
        // The lists carry the precision (the JSON's numbers print 4 significant digits).
        let ratios = numbers(&b.ratios);
        let (mut wr, mut wl, mut wd) = (0.0f64, 0.0f64, 0.0f64);
        for (i, q) in b.partials.iter().enumerate() {
            let t60 = q.t60_s.expect("a decay");
            assert_eq!(q.decay, "t60");
            wr = wr.max((ratios[i] / want_r[i] - 1.0).abs() * 1731.234);
            wl = wl.max((q.onset_db - want_l[i]).abs());
            wd = wd.max((t60 / want_d[i] - 1.0).abs());
            println!(
                "{note}: partial {} at {:.3} Hz (ratio {:.5}), onset {:+.3} dB, window {:+.3} dB, T60 {t60:.4} s",
                i + 1,
                q.hz,
                q.ratio,
                q.onset_db,
                q.window_db
            );
        }
        println!(
            "{note}: worst {wr:.4} ct, {wl:.4} dB, T60 {:.3} %",
            wd * 100.0
        );
        assert!(wr < 0.01, "{note}: {wr} ct");
        assert!(wl < 0.05, "{note}: {wl} dB");
        assert!(wd < 0.005, "{note}: T60 off by {wd}");
        // The lists read back as the bank was set (rounded as lists print): a window at the note's start reads its
        // levels there (a later one reads each partial as far down as it has decayed, which is what a bank started
        // there needs).
        assert_eq!(b.ratios, RATIOS, "{note}");
        assert_eq!(b.levels, LEVELS, "{note}");
        let d = numbers(b.decays.as_deref().unwrap());
        assert_eq!(d.len(), want_d.len(), "{note}: a decay per partial");
        for (got, want) in d.iter().zip(&want_d) {
            assert!((got / want - 1.0).abs() < 0.005, "{note}: {got} vs {want}");
        }
        assert_eq!(b.set[0], format!("partials1.ratios={RATIOS}"));
        assert!(
            out.hint.contains("--set 'partials1.levels="),
            "{}",
            out.hint
        );
    }
}

#[test]
fn the_partials_json_shape_and_errors() {
    let s = Scratch::new("partials_shape");
    let p = glass_patch(&s, "glass.patch.json");
    let wav = s.path("glass.wav");
    let o = run(&[
        "render", &p, "--note", "A4", "--hold", "1.2", "--dur", "1.2", "--out", &wav,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let o = run(&[
        "spectrum",
        &format!("{wav}@0.05"),
        "--window",
        "200ms",
        "--partials",
        "bell",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let v = json(&o);
    assert_eq!(v["partials"]["ops"][0]["set"], "bell.ratios");
    s.settings()
        .bind(|| assert_json_snapshot!("spectrum_partials_json", v["partials"]));
    // Without --partials the field is absent.
    let o = run(&["spectrum", &format!("{wav}@0.05")]);
    assert!(json(&o).get("partials").is_none());
    // The default second window would run past the end: no decays, a note.
    let o = run(&["spectrum", &format!("{wav}@0.6"), "--partials"]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let v = json(&o);
    assert!(v["partials"]["decays"].is_null(), "{v}");
    assert!(v["notes"].to_string().contains("no decays"), "{v}");
    let cases: &[(&[&str], i32, &str)] = &[
        (&["--partials", "--decay-at", "0.01"], 2, "bad_decay_at"),
        (&["--partials", "--decay-at", "1.1"], 3, "past_the_end"),
        (&["--partials", "a b"], 2, "bad_into"),
        (&["--decay-at", "0.5"], 2, ""),
    ];
    for (extra, code, err) in cases {
        let mut args = vec!["spectrum".to_owned(), format!("{wav}@0.05")];
        args.extend(extra.iter().map(|a| (*a).to_owned()));
        let a: Vec<&str> = args.iter().map(String::as_str).collect();
        let o = run(&a);
        assert_eq!(o.code, *code, "{extra:?}: {}{}", o.stdout, o.stderr);
        assert!(o.stdout.contains(err), "{extra:?}: {}", o.stdout);
    }
}
