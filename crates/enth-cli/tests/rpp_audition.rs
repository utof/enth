//! `enth rpp audition` (lane CAP, 2026-12-14) without REAPER: a stand-in renderer given as `--reaper-command` copies
//! the copy it is handed and a WAV into the copy's render folder, so the whole path runs (the copies beside the
//! project, their render settings, solo and bypasses, the clips, the project's bytes after). REAPER's own renders are
//! in the `rpp-audition` scenario (`cargo xtask reaper-test`). Unix only: the stand-in is a `sh` command.
#![cfg(unix)]
#![allow(
    clippy::disallowed_methods,
    reason = "tests read and write scratch projects"
)]

mod common;

use common::{Scratch, json, run};
use enth_cli::rpp;
use enth_cli::schema::RppAuditionOut;

fn fixture(name: &str) -> String {
    format!(
        "{}/../../xtask/src/preset/{name}",
        env!("CARGO_MANIFEST_DIR")
    )
}

/// The four-track starter (CRLF, as REAPER 7.82 saved it) in its own folder.
fn project(s: &Scratch) -> String {
    let to = s.path("song/starter.rpp");
    std::fs::create_dir_all(s.path("song")).unwrap();
    std::fs::copy(fixture("starter-clap-saved.rpp"), &to).unwrap();
    to
}

/// A stand-in for REAPER: the copy and `wav` go into the folder the copy's `RENDER_FILE` names.
fn stand_in(wav: &str) -> String {
    format!(
        r#"d=$(sed -n 's/^ *RENDER_FILE "\(.*\)"\r*$/\1/p' {{project}}) && cp {{project}} "$d/copy.rpp" && cp '{wav}' "$d/render.wav""#
    )
}

/// A 6 s WAV of the init patch, as `enth render` writes it.
fn wav(s: &Scratch) -> String {
    let p = s.new_patch("init", "init.patch.json");
    let w = s.path("fake.wav");
    let o = run(&[
        "render",
        &p,
        "--perf",
        "note=A3,hold=4s,dur=6s",
        "--out",
        &w,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    w
}

fn candidate(s: &Scratch) -> String {
    let p = s.new_patch("init", "bright.patch.json");
    let o = run(&["apply", &p, "--set", "osc1.semi=7"]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    p
}

fn fails(args: &[&str], exit: i32, code: &str) -> serde_json::Value {
    let o = run(args);
    let v = json(&o);
    assert_eq!(
        (o.code, v["error"].as_str()),
        (exit, Some(code)),
        "{args:?}: {}",
        o.stdout
    );
    assert_ne!(v["hint"].as_str().unwrap_or(""), "");
    v
}

fn left_beside(s: &Scratch) -> Vec<String> {
    std::fs::read_dir(s.path("song"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".enth-audition-"))
        .collect()
}

#[test]
fn renders_copies_and_leaves_the_project_alone() {
    let s = Scratch::new("rpp-audition-path");
    let song = project(&s);
    let before = std::fs::read(&song).unwrap();
    let cand = candidate(&s);
    let template = stand_in(&wav(&s));
    let out = s.path("clips");
    let o = run(&[
        "rpp",
        "audition",
        &song,
        &cand,
        "--fx",
        "3",
        "--labels",
        "bright",
        "--start",
        "1.5",
        "--end",
        "4",
        "--reaper-command",
        &template,
        "--out",
        &out,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let r: RppAuditionOut = serde_json::from_value(json(&o)).unwrap();
    assert_eq!(r.schema, "enth.rpp-audition/2");
    assert!(r.project_unchanged);
    assert_eq!(std::fs::read(&song).unwrap(), before);
    assert_eq!(left_beside(&s), Vec::<String>::new());
    // No FX follows the instance: synth is the track, rendered once.
    let labels: Vec<&str> = r.clips.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "baseline track",
            "bright track",
            "baseline mix",
            "bright mix"
        ]
    );
    assert!(
        r.notes
            .iter()
            .any(|n| n.contains("no FX follows the instance"))
    );
    assert_eq!((r.window.start_s, r.window.end_s), (1.0, 5.5));
    assert_eq!(r.patches.len(), 2);
    assert!(r.patches[1].changes.iter().any(|c| c.target == "osc1.semi"));
    assert_eq!(
        r.patches[0].fingerprint,
        rpp::instances(&String::from_utf8(before.clone()).unwrap()).unwrap()[2].fingerprint()
    );
    assert_eq!(r.renders.count, 4);
    assert!(r.hint.contains("enth rpp apply") && r.hint.contains(&r.patches[0].fingerprint));
    for c in &r.clips {
        assert!(std::path::Path::new(&c.file).exists(), "{}", c.file);
        assert!(std::path::Path::new(&c.render).exists(), "{}", c.render);
        assert!(c.copy.is_none());
        assert!(c.original.lufs.is_some());
        // The copy REAPER was handed: the window, the master mix, the patch, and for a track the solo.
        let dir = std::path::Path::new(&c.render).parent().unwrap();
        let copy = std::fs::read_to_string(dir.join("copy.rpp")).unwrap();
        assert!(
            copy.contains("  RENDER_RANGE 0 1 5.5 0 1000\r\n"),
            "{}",
            c.label
        );
        assert!(copy.contains("  RENDER_STEMS 0\r\n"));
        assert!(copy.contains(&format!("  RENDER_FILE \"{}\"\r\n", dir.display())));
        let inst = &rpp::instances(&copy).unwrap()[2];
        let want = &r
            .patches
            .iter()
            .find(|p| p.label == c.patch)
            .unwrap()
            .fingerprint;
        assert_eq!(&inst.fingerprint(), want, "{}", c.label);
        let solos = copy
            .lines()
            .filter(|l| l.starts_with("    MUTESOLO 0 1 "))
            .count();
        assert_eq!(solos, usize::from(c.source == "track"), "{}", c.label);
        assert_eq!(
            copy.contains("  MASTER_FX 0\r\n"),
            c.source == "track",
            "{}",
            c.label
        );
    }
    // The manifest is enth audition's, with the signals.
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&r.manifest).unwrap()).unwrap();
    let signals: Vec<&str> = manifest["clips"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["source"]["signal"].as_str().unwrap())
        .collect();
    assert_eq!(signals, ["track", "track", "mix", "mix"]);
}

#[test]
fn keeps_copies_when_asked_and_refuses_to_overwrite_them() {
    let s = Scratch::new("rpp-audition-keep");
    let song = project(&s);
    let template = stand_in(&wav(&s));
    let out = s.path("a");
    let o = run(&[
        "rpp",
        "audition",
        &song,
        "--fx",
        "1",
        "--sources",
        "mix",
        "--start",
        "1",
        "--end",
        "2",
        "--reaper-command",
        &template,
        "--out",
        &out,
        "--keep-copies",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let r: RppAuditionOut = serde_json::from_value(json(&o)).unwrap();
    assert_eq!(r.clips.len(), 1);
    assert!(r.clips[0].copy.is_some());
    assert_eq!(left_beside(&s), ["starter.enth-audition-1.rpp"]);
    fails(
        &[
            "rpp",
            "audition",
            &song,
            "--fx",
            "1",
            "--sources",
            "mix",
            "--start",
            "1",
            "--end",
            "2",
            "--reaper-command",
            &template,
            "--out",
            &s.path("b"),
        ],
        2,
        "out_exists",
    );
    // The clips' folder must be empty too.
    fails(
        &[
            "rpp",
            "audition",
            &song,
            "--fx",
            "1",
            "--sources",
            "mix",
            "--start",
            "1",
            "--end",
            "2",
            "--reaper-command",
            &template,
            "--out",
            &out,
        ],
        2,
        "out_exists",
    );
}

#[test]
fn a_renderer_that_writes_nothing_or_hangs_is_reported() {
    let s = Scratch::new("rpp-audition-fail");
    let song = project(&s);
    let base = [
        "rpp",
        "audition",
        &song,
        "--fx",
        "1",
        "--sources",
        "mix",
        "--start",
        "1",
        "--end",
        "2",
    ];
    let with = |extra: &[&str]| -> Vec<String> {
        base.iter().chain(extra).map(|x| (*x).to_owned()).collect()
    };
    let args = with(&["--reaper-command", "true {project}", "--out", &s.path("a")]);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let v = fails(&refs, 4, "render_failed");
    assert!(v["message"].as_str().unwrap().contains("0 WAV files"));
    let args = with(&[
        "--reaper-command",
        "sleep 30; : {project}",
        "--timeout",
        "1",
        "--out",
        &s.path("b"),
    ]);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let began = std::time::Instant::now();
    fails(&refs, 4, "render_timeout");
    assert!(
        began.elapsed().as_secs() < 10,
        "the renderer's group was ended"
    );
    // Neither left a copy, and the project is as it was.
    assert_eq!(left_beside(&s), Vec::<String>::new());
    assert_eq!(
        std::fs::read(&song).unwrap(),
        std::fs::read(fixture("starter-clap-saved.rpp")).unwrap()
    );
}

#[test]
fn flags_are_checked_before_anything_runs() {
    let s = Scratch::new("rpp-audition-flags");
    let song = project(&s);
    let cand = candidate(&s);
    let out = s.path("x");
    let t = "true {project}";
    fails(
        &[
            "rpp", "audition", &song, "--fx", "1", "--start", "1", "--end", "2", "--out", &out,
        ],
        2,
        "no_reaper",
    );
    fails(
        &[
            "rpp",
            "audition",
            &song,
            "--fx",
            "1",
            "--start",
            "1",
            "--end",
            "2",
            "--reaper-command",
            "reaper -renderproject",
            "--out",
            &out,
        ],
        2,
        "bad_template",
    );
    fails(
        &[
            "rpp",
            "audition",
            &song,
            "--fx",
            "1",
            "--start",
            "2",
            "--end",
            "2",
            "--reaper-command",
            t,
            "--out",
            &out,
        ],
        2,
        "bad_span",
    );
    fails(
        &[
            "rpp",
            "audition",
            &song,
            "--fx",
            "1",
            "--start",
            "0",
            "--end",
            "59",
            "--reaper-command",
            t,
            "--out",
            &out,
        ],
        2,
        "bad_span",
    );
    fails(
        &[
            "rpp",
            "audition",
            &song,
            &cand,
            "--labels",
            "baseline",
            "--fx",
            "1",
            "--start",
            "1",
            "--end",
            "2",
            "--reaper-command",
            t,
            "--out",
            &out,
        ],
        2,
        "bad_labels",
    );
    fails(
        &[
            "rpp",
            "audition",
            &song,
            &cand,
            &cand,
            &cand,
            &cand,
            "--fx",
            "1",
            "--start",
            "1",
            "--end",
            "2",
            "--reaper-command",
            t,
            "--out",
            &out,
        ],
        2,
        "too_many_candidates",
    );
    fails(
        &[
            "rpp",
            "audition",
            &song,
            "--fx",
            "1",
            "--sources",
            "drums",
            "--start",
            "1",
            "--end",
            "2",
            "--reaper-command",
            t,
            "--out",
            &out,
        ],
        2,
        "bad_sources",
    );
    fails(
        &[
            "rpp",
            "audition",
            &song,
            "--start",
            "1",
            "--end",
            "2",
            "--reaper-command",
            t,
            "--out",
            &out,
        ],
        2,
        "which_fx",
    );
    assert!(!std::path::Path::new(&out).exists());
    assert_eq!(left_beside(&s), Vec::<String>::new());
}
