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
use enth_cli::schema::{RppAuditionOut, RppCheckOut};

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

/// A stand-in for a Windows REAPER under Wine: it takes only paths under `win` (a Windows path, `Z:` for Wine's default
/// drive), records each `{project}` it is handed in `given`, reads the copy through `win` = `posix`, checks that its
/// `RENDER_FILE` is under `win` too, and writes the copy and `wav` (as `render.WAV`) there.
fn wine_stand_in(wav: &str, win: &str, posix: &str, given: &str) -> String {
    let win_re = win.replace('\\', r"\\");
    format!(
        r#"w={{project}}; printf '%s\n' "$w" >> '{given}'; back() {{ printf '%s' "$1" | sed -e 's|^{win_re}|{posix}|' -e 's|\\|/|g'; }}; case "$w" in '{win}'*) ;; *) echo "not a Windows path: $w"; exit 3;; esac; p=$(back "$w") && d=$(sed -n 's/^ *RENDER_FILE "\(.*\)"\r*$/\1/p' "$p") && case "$d" in '{win}'*) ;; *) echo "RENDER_FILE is not a Windows path: $d"; exit 3;; esac; q=$(back "$d") && cp "$p" "$q/copy.rpp" && cp '{wav}' "$q/render.WAV""#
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
    assert_eq!(r.schema, "enth.rpp-audition/4");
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

/// Lane BND's follow-up 1 (2026-12-19): a candidate that proposes a bend range (ADR-0009 B) is heard as `enth rpp
/// apply` would leave the instance: its copies give the instance that range, the baseline's keep the project's, the
/// project is untouched, and a note says so. Before, every copy kept the project's range.
#[test]
fn a_candidate_is_heard_at_the_bend_range_it_proposes() {
    let s = Scratch::new("rpp-audition-bend-range");
    let song = project(&s);
    let before = std::fs::read(&song).unwrap();
    let cand = candidate(&s);
    let o = run(&["apply", &cand, "--ops", r#"{"bend_range": 12}"#]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let template = stand_in(&wav(&s));
    let o = run(&[
        "rpp",
        "audition",
        &song,
        &cand,
        "--fx",
        "3",
        "--labels",
        "bent",
        "--sources",
        "mix",
        "--start",
        "1.5",
        "--end",
        "4",
        "--reaper-command",
        &template,
        "--out",
        &s.path("clips"),
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let r: RppAuditionOut = serde_json::from_value(json(&o)).unwrap();
    assert!(r.project_unchanged);
    assert_eq!(std::fs::read(&song).unwrap(), before);
    let project = rpp::instances(&String::from_utf8(before).unwrap()).unwrap()[2].midi;
    assert_eq!(project.bend_range, 2, "the fixture plays at +-2");
    assert_eq!(r.clips.len(), 2);
    for c in &r.clips {
        let dir = std::path::Path::new(&c.render).parent().unwrap();
        let copy = std::fs::read_to_string(dir.join("copy.rpp")).unwrap();
        let inst = &rpp::instances(&copy).unwrap()[2];
        let want = if c.patch == "bent" { 12 } else { 2 };
        assert_eq!(inst.midi.bend_range, want, "{}", c.label);
        assert_eq!(
            (inst.midi.mpe_lower, inst.midi.mpe_upper),
            (project.mpe_lower, project.mpe_upper),
            "{}: the MPE layout is the instance's",
            c.label
        );
    }
    assert!(
        r.notes
            .iter()
            .any(|n| n.contains("bent proposes a pitch-bend range of +-12")
                && n.contains("the baseline keeps the instance's +-2")),
        "{:?}",
        r.notes
    );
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

/// `path` as Wine's default drive shows it.
fn on_z(path: &str) -> String {
    format!("Z:{}", path.replace('/', "\\"))
}

#[test]
fn a_windows_reaper_under_wine_is_given_windows_paths() {
    let s = Scratch::new("rpp-audition-wine");
    let song = project(&s);
    let fake = wav(&s);
    let given = s.path("given.txt");
    let out = s.path("clips");
    let args = |template: &str, out: &str, extra: &[&str]| -> RppAuditionOut {
        let mut a = vec![
            "rpp",
            "audition",
            &song,
            "--fx",
            "3",
            "--sources",
            "track,mix",
            "--start",
            "1.5",
            "--end",
            "4",
            "--reaper-command",
            template,
            "--out",
            out,
        ];
        a.extend_from_slice(extra);
        let o = run(&a);
        assert_eq!(o.code, 0, "{}", o.stdout);
        serde_json::from_value(json(&o)).unwrap()
    };
    // The default: everything through Z:.
    let r = args(&wine_stand_in(&fake, "Z:", "", &given), &out, &["--wine"]);
    assert_eq!(
        (r.renders.paths.as_str(), r.renders.path_map.clone()),
        ("windows", vec!["/=Z:\\".to_owned()])
    );
    assert_eq!(r.clips.len(), 2);
    let handed: Vec<String> = std::fs::read_to_string(&given)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        handed,
        [1, 2].map(|n| on_z(&s.path(&format!("song/starter.enth-audition-{n}.rpp"))))
    );
    for c in &r.clips {
        // Read back from this side: the WAV the renderer wrote (upper case, as Windows may name it).
        assert!(
            c.render.ends_with("render.WAV") && std::path::Path::new(&c.file).exists(),
            "{}",
            c.render
        );
        let dir = std::path::Path::new(&c.render).parent().unwrap();
        let copy = std::fs::read_to_string(dir.join("copy.rpp")).unwrap();
        assert!(
            copy.contains(&format!(
                "  RENDER_FILE \"{}\"\r\n",
                on_z(&dir.display().to_string())
            )),
            "{}",
            c.label
        );
        assert_eq!(copy.matches('\n').count(), copy.matches("\r\n").count());
    }
    assert_eq!(left_beside(&s), Vec::<String>::new());

    // Another drive for the scratch folder (--path-map implies --wine); / stays Z:.
    let root = s.dir.display().to_string();
    let out2 = s.path("clips2");
    std::fs::remove_file(&given).unwrap();
    // With a throwaway configuration (`-cfgfile {config}`), mapped like the rest; it need not exist yet.
    let config = s.path("cfg/reaper.ini");
    let configs = s.path("configs.txt");
    let r = args(
        &format!(
            "printf '%s\\n' {{config}} >> '{configs}'; {}",
            wine_stand_in(&fake, r"D:\work", &root, &given)
        ),
        &out2,
        &[
            "--path-map",
            &format!("{root}=D:/work/"),
            "--reaper-config",
            &config,
        ],
    );
    assert_eq!(r.renders.config.as_deref(), Some(r"D:\work\cfg\reaper.ini"));
    assert_eq!(
        std::fs::read_to_string(&configs).unwrap(),
        "D:\\work\\cfg\\reaper.ini\n".repeat(2)
    );
    assert!(r.notes.iter().any(|n| n.contains("did not exist")));
    assert_eq!(
        r.renders.path_map,
        [format!("{root}=D:\\work"), "/=Z:\\".to_owned()]
    );
    let handed = std::fs::read_to_string(&given).unwrap();
    assert!(
        handed
            .lines()
            .all(|l| l.starts_with(r"D:\work\song\starter.enth-audition-")),
        "{handed}"
    );
    for c in &r.clips {
        let dir = std::path::Path::new(&c.render).parent().unwrap();
        let rel = dir.strip_prefix(&s.dir).unwrap().display().to_string();
        let copy = std::fs::read_to_string(dir.join("copy.rpp")).unwrap();
        assert!(copy.contains(&format!(
            "  RENDER_FILE \"D:\\work\\{}\"\r\n",
            rel.replace('/', "\\")
        )));
    }

    // A native template that runs a Windows REAPER without --wine: the failure says what to add.
    let v = fails(
        &[
            "rpp",
            "audition",
            &song,
            "--fx",
            "3",
            "--sources",
            "mix",
            "--start",
            "1.5",
            "--end",
            "4",
            "--reaper-command",
            "true wine reaper.exe {project}",
            "--out",
            &s.path("clips3"),
        ],
        4,
        "render_failed",
    );
    assert!(v["hint"].as_str().unwrap().contains("add --wine"), "{v}");

    // A folder Windows cannot name is refused before anything is written.
    let odd = s.path("a:b");
    std::fs::create_dir_all(&odd).unwrap();
    let odd_song = format!("{odd}/song.rpp");
    std::fs::copy(&song, &odd_song).unwrap();
    let v = fails(
        &[
            "rpp",
            "audition",
            &odd_song,
            "--fx",
            "3",
            "--start",
            "1.5",
            "--end",
            "4",
            "--wine",
            "--reaper-command",
            "true {project}",
            "--out",
            &s.path("clips4"),
        ],
        2,
        "unmapped_path",
    );
    assert!(v["message"].as_str().unwrap().contains("'a:b'"), "{v}");
    assert!(!std::path::Path::new(&s.path("clips4")).exists());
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
    // --reaper-config and {config} go together.
    let cfg = s.path("cfg.ini");
    for (template, extra) in [
        ("true {project}", vec!["--reaper-config", cfg.as_str()]),
        ("true -cfgfile {config} {project}", vec![]),
    ] {
        let mut a = vec![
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
            template,
            "--out",
            &out,
        ];
        a.extend(extra);
        fails(&a, 2, "bad_template");
    }
    for bad in [
        "songs=D:\\songs",
        "/songs",
        "/songs=songs",
        "/songs=D:\\a|b",
    ] {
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
                "--path-map",
                bad,
                "--reaper-command",
                t,
                "--out",
                &out,
            ],
            2,
            "bad_path_map",
        );
    }
    assert!(!std::path::Path::new(&out).exists());
    assert_eq!(left_beside(&s), Vec::<String>::new());
}

/// Lane EXC: `enth rpp check` on an audition, against the project, a performance and the live exchange record.
#[test]
fn check_says_which_clips_are_stale_and_why() {
    let s = Scratch::new("rpp-audition-check");
    let song = project(&s);
    let cand = candidate(&s);
    let template = stand_in(&wav(&s));
    let perf = |name: &str, note: &str| {
        s.write(
            name,
            &format!(
                r#"{{"schema":"enth.perf/1","notes":[{{"note":"{note}","on_s":0.0,"off_s":1.0}}],"dur_s":2.0}}"#
            ),
        )
    };
    let (p1, p2) = (perf("p1.json", "A3"), perf("p2.json", "C4"));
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
        "--sources",
        "mix",
        "--start",
        "1.5",
        "--end",
        "4",
        "--performance",
        &p1,
        "--reaper-command",
        &template,
        "--out",
        &out,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let r: RppAuditionOut = serde_json::from_value(json(&o)).unwrap();
    let perf_rec = r.performance.clone().unwrap();
    assert_eq!(
        (
            perf_rec.from.as_str(),
            perf_rec.span,
            perf_rec.patch_fingerprint
        ),
        ("perf", None, None)
    );
    assert!(perf_rec.fingerprint.starts_with("fnv1a64:"));
    // The record is the printed output (its numbers unrounded).
    let saved: RppAuditionOut = serde_json::from_slice(&std::fs::read(&r.record).unwrap()).unwrap();
    assert_eq!(
        (
            &saved.patches,
            &saved.performance,
            saved.span,
            saved.clips.len(),
            &saved.instance
        ),
        (
            &r.patches,
            &r.performance,
            r.span,
            r.clips.len(),
            &r.instance
        )
    );
    assert_eq!(r.project, song);
    let (base_fp, cand_fp) = (
        r.patches[0].fingerprint.clone(),
        r.patches[1].fingerprint.clone(),
    );

    let check = |extra: &[&str]| -> RppCheckOut {
        let mut a = vec!["rpp", "check", out.as_str()];
        a.extend_from_slice(extra);
        let o = run(&a);
        assert_eq!(o.code, 0, "{}", o.stdout);
        let c: RppCheckOut = serde_json::from_value(json(&o)).unwrap();
        assert_eq!(c.schema, "enth.rpp-check/3");
        c
    };
    let whys = |c: &RppCheckOut| -> Vec<(String, Vec<String>, bool)> {
        c.clips
            .iter()
            .map(|x| (x.label.clone(), x.why.clone(), x.is_patch_now))
            .collect()
    };
    let w = |v: &[&str]| -> Vec<String> { v.iter().map(|x| (*x).to_owned()).collect() };

    // Nothing changed: fresh; a performance file has no span to compare.
    let c = check(&["--performance", &p1]);
    assert!(c.all_fresh && c.fresh == 2 && c.stale == 0);
    assert_eq!(c.patch_now.from, "project");
    assert_eq!(c.patch_now.fingerprint.as_deref(), Some(base_fp.as_str()));
    assert_eq!(
        whys(&c),
        [
            ("baseline mix".to_owned(), w(&[]), true),
            ("bright mix".to_owned(), w(&[]), false)
        ]
    );
    assert!(c.clips.iter().all(|x| x.unchecked == ["span"]));
    // No performance now: not checked, and said so.
    let c = check(&[]);
    assert!(c.all_fresh && c.clips.iter().all(|x| x.unchecked == ["performance"]));
    // Another performance: every clip is stale for it alone.
    let c = check(&["--performance", &p2]);
    assert_eq!(
        whys(&c),
        [
            ("baseline mix".to_owned(), w(&["performance_changed"]), true),
            ("bright mix".to_owned(), w(&["performance_changed"]), false)
        ]
    );
    assert!(c.hint.contains("enth rpp audition"));

    // The candidate written into the project (a saved copy): the baseline clip is stale, the candidate's is now
    // the instance's patch.
    let applied = s.path("song/applied.rpp");
    let o = run(&[
        "rpp",
        "apply",
        &song,
        &cand,
        "--fx",
        "3",
        "--fingerprint",
        &base_fp,
        "--out",
        &applied,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let c = check(&["--project", &applied, "--performance", &p1]);
    assert_eq!(
        whys(&c),
        [
            ("baseline mix".to_owned(), w(&["patch_changed"]), false),
            ("bright mix".to_owned(), w(&[]), true)
        ]
    );

    // The live record after the action applied the candidate: the same verdict, and which patch was applied.
    let guid = rpp::instances(&std::fs::read_to_string(&song).unwrap()).unwrap()[2]
        .fx_guid
        .clone()
        .unwrap();
    let record = |schema: &str, guid: &str| {
        s.write(
            "x.exchange.json",
            &format!(
                r#"{{"schema":"{schema}","fingerprint":"{cand_fp}","fx_guid":"{guid}","format":"clap","track":"","fx_index":0,"host_params":[],"event":"apply","at":"2026-12-15T00:00:00Z","applied":{{"wrote":"{cand_fp}","before":"{base_fp}","exact":true,"forced":false}}}}"#
            ),
        )
    };
    let x = record("enth.exchange/2", &guid);
    let c = check(&["--exchange", &x]);
    assert_eq!(c.patch_now.from, "exchange");
    assert_eq!(c.patch_now.applied.as_deref(), Some("bright"));
    assert_eq!(
        (c.patch_now.event.as_deref(), c.patch_now.at.as_deref()),
        (Some("apply"), Some("2026-12-15T00:00:00Z"))
    );
    assert_eq!(
        whys(&c),
        [
            ("baseline mix".to_owned(), w(&["patch_changed"]), false),
            ("bright mix".to_owned(), w(&[]), true)
        ]
    );
    let x1 = record("enth.exchange/1", &guid);
    fails(
        &["rpp", "check", &out, "--exchange", &x1],
        2,
        "fingerprint_scheme",
    );
    let other = record("enth.exchange/2", "{00000000-0000-0000-0000-000000000000}");
    fails(
        &["rpp", "check", &out, "--exchange", &other],
        2,
        "other_instance",
    );
    fails(
        &["rpp", "check", &out, "--exchange", &x, "--project", &song],
        2,
        "usage",
    );

    // The candidate file edited since: its clip is stale.
    let o = run(&["apply", &cand, "--set", "osc1.semi=5"]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let c = check(&["--performance", &p1]);
    assert_eq!(
        whys(&c),
        [
            ("baseline mix".to_owned(), w(&[]), true),
            ("bright mix".to_owned(), w(&["patch_changed"]), false)
        ]
    );
    // A project without the instance.
    let gone = s.write(
        "song/gone.rpp",
        &std::fs::read_to_string(&song)
            .unwrap()
            .replace(&guid, "{00000000-0000-0000-0000-000000000000}"),
    );
    let c = check(&["--project", &gone]);
    assert!(c.patch_now.fingerprint.is_none());
    assert!(c.clips.iter().all(|x| x.why == ["instance_missing"]));

    // A receipt: REAPER's own capture of another instance is refused; for this instance its span and patch are
    // recorded, and the differences noted.
    let receipt = s.path("r.json");
    let o = run(&[
        "perf",
        "from-reaper",
        &format!(
            "{}/tests/data/reaper-7.82-capture.json",
            env!("CARGO_MANIFEST_DIR")
        ),
        "--out",
        &s.path("r.perf.json"),
        "--receipt",
        &receipt,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let out2 = s.path("clips2");
    let audition = |perf: &str| {
        run(&[
            "rpp",
            "audition",
            &song,
            "--fx",
            "3",
            "--sources",
            "mix",
            "--start",
            "1.5",
            "--end",
            "4",
            "--performance",
            perf,
            "--reaper-command",
            &template,
            "--out",
            &out2,
        ])
    };
    let v = json(&audition(&receipt));
    assert_eq!(v["error"], "other_instance", "{v}");
    let mut mine: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&receipt).unwrap()).unwrap();
    mine["instance"]["fx_guid"] = serde_json::Value::String(guid.clone());
    let mine_path = s.write("mine.json", &mine.to_string());
    let o = audition(&mine_path);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let r2: RppAuditionOut = serde_json::from_value(json(&o)).unwrap();
    let p = r2.performance.unwrap();
    assert_eq!(p.from, "receipt");
    assert_eq!(
        Some(p.fingerprint.as_str()),
        mine["fingerprints"]["perf"].as_str()
    );
    assert!(p.span.is_some() && p.patch_fingerprint.is_some());
    assert!(r2.notes.iter().any(|n| n.contains("was captured over")));
    assert!(
        r2.notes
            .iter()
            .any(|n| n.contains("was captured with patch"))
    );
    // The same receipt now: fresh except that its span is not the clips'.
    let c: RppCheckOut = serde_json::from_value(json(&run(&[
        "rpp",
        "check",
        &out2,
        "--performance",
        &mine_path,
    ])))
    .unwrap();
    assert!(
        c.clips
            .iter()
            .all(|x| x.why == ["span_changed"] && x.unchecked.is_empty())
    );

    // Not an audition record.
    fails(&["rpp", "check", &s.path("nowhere")], 5, "file_not_found");
    std::fs::create_dir_all(s.path("junk")).unwrap();
    let junk = s.write(
        "junk/rpp-audition.json",
        r#"{"schema":"enth.rpp-audition/1"}"#,
    );
    fails(&["rpp", "check", &junk], 3, "bad_audition");
}

/// Lane DOG: a receipt gives the passage, the lead-in and the instance, so a musician's capture feeds the audition
/// without retyping them, and the window starts where the performance does (a note held into the span sounds from its
/// own note-on, as in the capture).
#[test]
fn a_receipt_gives_the_span_the_lead_in_and_the_instance() {
    let s = Scratch::new("rpp-audition-receipt");
    let song = project(&s);
    let template = stand_in(&wav(&s));
    let o = run(&[
        "perf",
        "from-reaper",
        &format!(
            "{}/tests/data/reaper-7.82-capture.json",
            env!("CARGO_MANIFEST_DIR")
        ),
        "--out",
        &s.path("r.perf.json"),
        "--receipt",
        &s.path("r.json"),
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    // REAPER's capture (span 1.5-3.5 s, lead-in 1 s), made this project's third instance's.
    let guid = rpp::instances(&std::fs::read_to_string(&song).unwrap()).unwrap()[2]
        .fx_guid
        .clone()
        .unwrap();
    let mut r: serde_json::Value =
        serde_json::from_slice(&std::fs::read(s.path("r.json")).unwrap()).unwrap();
    assert_eq!(
        (
            r["span"]["start_s"].as_f64(),
            r["span"]["end_s"].as_f64(),
            r["lead_in_s"].as_f64()
        ),
        (Some(1.5), Some(3.5), Some(1.0))
    );
    r["instance"]["fx_guid"] = serde_json::Value::String(guid.clone());
    let receipt = s.write("mine.json", &r.to_string());
    let audition = |extra: &[&str], out: &str| {
        let mut args = vec![
            "rpp",
            "audition",
            &song,
            "--sources",
            "mix",
            "--performance",
            &receipt,
            "--reaper-command",
            &template,
            "--out",
            out,
        ];
        args.extend_from_slice(extra);
        run(&args)
    };

    // No --start, --end, --fx or --pre: the receipt's span and instance, and its lead-in before the span.
    let o = audition(&[], &s.path("a"));
    assert_eq!(o.code, 0, "{}", o.stdout);
    let a: RppAuditionOut = serde_json::from_value(json(&o)).unwrap();
    assert_eq!(a.instance.fx_guid.as_deref(), Some(guid.as_str()));
    assert_eq!((a.span.start_s, a.span.end_s), (1.5, 3.5));
    assert_eq!((a.window.start_s, a.window.pre_s), (0.5, 1.0));
    // Lane ENV: the performance's time 0 in the renders is a field too.
    assert_eq!(a.time0_s, Some(0.0));
    assert!(
        a.notes.iter().any(|n| n.contains("time 0")
            && n.contains("is 0 s into every render")
            && n.contains("--target RENDER.wav@0")),
        "{:?}",
        a.notes
    );
    assert!(!a.notes.iter().any(|n| n.contains("was captured over")));

    // A longer --pre puts the performance's start later into the renders; a shorter one starts inside the held note.
    let a: RppAuditionOut =
        serde_json::from_value(json(&audition(&["--pre", "1.25"], &s.path("b")))).unwrap();
    assert_eq!((a.window.start_s, a.time0_s), (0.25, Some(0.25)));
    assert!(
        a.notes
            .iter()
            .any(|n| n.contains("is 0.25 s into every render")),
        "{:?}",
        a.notes
    );
    let a: RppAuditionOut =
        serde_json::from_value(json(&audition(&["--pre", "0.5"], &s.path("c")))).unwrap();
    assert_eq!(a.time0_s, Some(-0.5));
    assert!(
        a.notes.iter().any(|n| n.contains("give --pre 1 or more")),
        "{:?}",
        a.notes
    );

    // One end given: the other is the receipt's; another span than the receipt's has no lead-in from it.
    let a: RppAuditionOut =
        serde_json::from_value(json(&audition(&["--end", "3"], &s.path("d")))).unwrap();
    assert_eq!(
        (a.span.start_s, a.span.end_s, a.window.pre_s),
        (1.5, 3.0, 0.5)
    );
    assert!(a.notes.iter().any(|n| n.contains("was captured over")));
    assert!(!a.notes.iter().any(|n| n.contains("time 0")));
    assert_eq!(a.time0_s, None);

    // --fx still wins, so another instance than the receipt's is refused as before.
    let v = json(&audition(&["--fx", "1"], &s.path("e")));
    assert_eq!(v["error"], "other_instance", "{v}");

    // Without a receipt the passage must be given.
    let v = fails(
        &[
            "rpp",
            "audition",
            &song,
            "--fx",
            "3",
            "--sources",
            "mix",
            "--performance",
            &s.path("r.perf.json"),
            "--reaper-command",
            &template,
            "--out",
            &s.path("f"),
        ],
        2,
        "bad_span",
    );
    assert!(v["hint"].as_str().unwrap().contains("receipt"), "{v}");
}

/// Lane ENV (2026-12-15): the record keeps what the project plays the instance over the window (`played`), so
/// `rpp check` sees a moved envelope point or an edited note without a new capture; an `enth.rpp-audition/2` record
/// still reads (with `played` unchecked); an exchange record whose apply was undone in REAPER names the baseline.
#[test]
fn check_sees_what_the_project_plays_without_a_capture() {
    let s = Scratch::new("rpp-audition-played");
    std::fs::create_dir_all(s.path("song")).unwrap();
    let song = s.path("song/song.rpp");
    let text = std::fs::read_to_string(format!(
        "{}/tests/data/reaper-7.82-song.rpp",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    std::fs::write(&song, &text).unwrap();
    let bass = "{2C06EA1E-404B-C1D3-54A6-B8951EEEE1AE}";
    let template = stand_in(&wav(&s));
    let out = s.path("clips");
    let o = run(&[
        "rpp",
        "audition",
        &song,
        "--fx",
        bass,
        "--sources",
        "mix",
        "--start",
        "1.5",
        "--end",
        "6",
        "--reaper-command",
        &template,
        "--out",
        &out,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let r: RppAuditionOut = serde_json::from_value(json(&o)).unwrap();
    let played = r.played.clone().unwrap();
    // The window 1.0-7.5 s: Edge's and Tide's points there, the "bass notes" item reaching the bass by its send.
    assert_eq!((played.from_s, played.to_s), (1.0, 7.5));
    assert_eq!(
        (played.envelopes, played.items, played.tracks.clone()),
        (2, 1, vec![1, 2])
    );
    assert_eq!(r.time0_s, None, "no receipt");
    let check = |extra: &[&str]| -> RppCheckOut {
        let mut a = vec!["rpp", "check", out.as_str()];
        a.extend_from_slice(extra);
        let o = run(&a);
        assert_eq!(o.code, 0, "{}", o.stdout);
        serde_json::from_value(json(&o)).unwrap()
    };
    let c = check(&[]);
    assert!(c.all_fresh, "{c:?}");
    assert_eq!(
        c.played_now.as_ref().map(|p| &p.fingerprint),
        Some(&played.fingerprint)
    );
    assert!(c.clips.iter().all(|x| x.unchecked == ["performance"]));

    // Edge's point at 4 s moved, a note changed, a point selected: the first two are the performance, the third not.
    for (from, to, stale) in [
        ("PT 4 0.7 0", "PT 4 0.55 0", true),
        ("E 384 90 2b 60", "E 384 90 2c 60", true),
        (
            "      SEL 0\r\n      IGUID {F115749C",
            "      SEL 1\r\n      IGUID {F115749C",
            false,
        ),
    ] {
        assert_eq!(text.matches(from).count(), 1, "{from}");
        let moved = s.write("song/moved.rpp", &text.replace(from, to));
        let c = check(&["--project", &moved]);
        assert_eq!(c.stale, usize::from(stale), "{from}: {c:?}");
        if stale {
            assert!(c.clips.iter().all(|x| x.why == ["performance_changed"]));
            assert_ne!(c.played_now.unwrap().fingerprint, played.fingerprint);
            assert!(
                c.notes
                    .iter()
                    .any(|n| n.contains("plays the instance something else"))
            );
        }
    }

    // A record from before lane ENV (`enth.rpp-audition/2`, no `played`, no `time0_s`): read, `played` unchecked.
    let record = std::path::Path::new(&out).join("rpp-audition.json");
    let mut v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&record).unwrap()).unwrap();
    v["schema"] = "enth.rpp-audition/2".into();
    let m = v.as_object_mut().unwrap();
    m.remove("played");
    m.remove("time0_s");
    std::fs::write(&record, v.to_string()).unwrap();
    let c = check(&[]);
    assert!(c.played_now.is_none() && c.all_fresh);
    assert!(
        c.clips
            .iter()
            .all(|x| x.unchecked == ["performance", "played", "midi"])
    );
    assert!(c.notes.iter().any(|n| n.contains("enth.rpp-audition/2")));

    // The live record after an apply that was undone in REAPER (`enth.exchange/3`, the apply action's watch): the
    // baseline is the instance's sound, nothing is named applied.
    let base = r.patches[0].fingerprint.clone();
    let x = s.write(
        "x.exchange.json",
        &format!(
            r#"{{"schema":"enth.exchange/3","fingerprint":"{base}","fx_guid":"{bass}","format":"CLAP","track":"bass","fx_index":0,"host_params":[0,1],"event":"undone","at":"2026-12-15T00:00:00Z","applied":{{"wrote":"fp2:0000000000000000","before":"{base}","exact":true,"forced":false}}}}"#
        ),
    );
    let c = check(&["--exchange", &x]);
    assert_eq!(c.patch_now.event.as_deref(), Some("undone"));
    assert_eq!(c.patch_now.applied, None);
    assert!(c.clips.iter().all(|x| x.is_patch_now && x.why.is_empty()));
    assert!(
        c.clips
            .iter()
            .all(|x| x.unchecked.contains(&"played".to_owned()))
    );
    assert!(!c.notes.iter().any(|n| n.contains("may be behind")));
    // A project saved after the record with another patch than the record's: the record may be behind (REAPER was
    // closed since the apply, so no watch followed it).
    let behind = s.write(
        "y.exchange.json",
        &format!(
            r#"{{"schema":"enth.exchange/3","fingerprint":"fp2:0000000000000000","fx_guid":"{bass}","format":"CLAP","track":"bass","fx_index":0,"host_params":[0,1],"event":"apply","at":"2026-12-15T00:00:00Z","applied":{{"wrote":"fp2:0000000000000000","before":"{base}","exact":true,"forced":false}}}}"#
        ),
    );
    std::fs::File::options()
        .write(true)
        .open(&song)
        .unwrap()
        .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(5))
        .unwrap();
    let c = check(&["--exchange", &behind]);
    assert!(
        c.notes
            .iter()
            .any(|n| n.contains("may be behind") && n.contains(&base)),
        "{:?}",
        c.notes
    );
}

/// Lane FIX (2026-12-15, lane DOC's finding 1): `rpp check`'s notes say one true thing about the playing in each case.
/// With a `played` record and the saved project the playing IS checked (with or without `--performance`, with or
/// without a performance recorded at the audition); with an `enth.rpp-audition/2` record or `--exchange` it is
/// checked only through `--performance`, and not at all without one.
#[test]
fn check_notes_say_whether_the_playing_was_checked() {
    let s = Scratch::new("rpp-audition-check-notes");
    std::fs::create_dir_all(s.path("song")).unwrap();
    let song = s.path("song/song.rpp");
    let data = format!("{}/tests/data", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(format!("{data}/reaper-7.82-song.rpp")).unwrap();
    std::fs::write(&song, &text).unwrap();
    let receipt = s.path("b.receipt.json");
    let o = run(&[
        "perf",
        "from-reaper",
        &format!("{data}/reaper-7.82-song-bass.capture.json"),
        "--out",
        &s.path("b.perf.json"),
        "--receipt",
        &receipt,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let template = stand_in(&wav(&s));
    let audition = |out: &str, extra: &[&str]| {
        let mut a = vec![
            "rpp",
            "audition",
            song.as_str(),
            "--sources",
            "mix",
            "--reaper-command",
            template.as_str(),
            "--out",
            out,
        ];
        a.extend_from_slice(extra);
        let o = run(&a);
        assert_eq!(o.code, 0, "{}", o.stdout);
    };
    let with = s.path("with");
    audition(&with, &["--performance", &receipt]);
    let without = s.path("without");
    audition(
        &without,
        &[
            "--fx",
            "{2C06EA1E-404B-C1D3-54A6-B8951EEEE1AE}",
            "--start",
            "1.5",
            "--end",
            "6",
        ],
    );
    let check = |clips: &str, extra: &[&str]| -> RppCheckOut {
        let mut a = vec!["rpp", "check", clips];
        a.extend_from_slice(extra);
        let o = run(&a);
        assert_eq!(o.code, 0, "{}", o.stdout);
        serde_json::from_value(json(&o)).unwrap()
    };
    let says = |c: &RppCheckOut, what: &str| c.notes.iter().any(|n| n.contains(what));
    let not_checked = "whether the playing changed is not checked";
    let moved = s.write(
        "song/moved.rpp",
        &text.replacen("PT 4 0.7 0", "PT 4 0.55 0", 1),
    );

    // A /3 record, the saved project: the playing is checked from it, whatever else is given or recorded.
    for (clips, extra) in [
        (&with, vec![]),
        (&with, vec!["--performance", receipt.as_str()]),
        (&without, vec![]),
    ] {
        let c = check(clips, &extra);
        assert!(c.all_fresh, "{c:?}");
        assert!(!says(&c, "not checked"), "{extra:?}: {:?}", c.notes);
        assert!(
            says(&c, "is what it played at the audition"),
            "{:?}",
            c.notes
        );
        let mut on_moved = extra.clone();
        on_moved.extend(["--project", moved.as_str()]);
        let c = check(clips, &on_moved);
        assert!(c.clips.iter().all(|x| x.why == ["performance_changed"]));
        assert!(!says(&c, "not checked"), "{on_moved:?}: {:?}", c.notes);
        assert!(
            says(&c, "plays the instance something else"),
            "{:?}",
            c.notes
        );
    }
    // The capture recorded and none given now: said, and the playing still checked.
    let c = check(&with, &[]);
    assert!(says(&c, "no --performance given now"), "{:?}", c.notes);

    // A /2 record (no `played`): checked through --performance only, else not at all.
    let record = std::path::Path::new(&with).join("rpp-audition.json");
    let mut v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&record).unwrap()).unwrap();
    v["schema"] = "enth.rpp-audition/2".into();
    let m = v.as_object_mut().unwrap();
    m.remove("played");
    m.remove("time0_s");
    std::fs::write(&record, v.to_string()).unwrap();
    let c = check(&with, &[]);
    assert!(
        says(&c, not_checked) && says(&c, "enth.rpp-audition/2"),
        "{:?}",
        c.notes
    );
    assert!(!says(&c, "is what it played"), "{:?}", c.notes);
    let c = check(&with, &["--performance", &receipt]);
    assert!(!says(&c, "not checked"), "{:?}", c.notes);
    assert!(says(&c, "through --performance alone"), "{:?}", c.notes);

    // --exchange: the project's playing is not compared, so only --performance checks it.
    let r: RppAuditionOut = serde_json::from_slice(
        &std::fs::read(std::path::Path::new(&without).join("rpp-audition.json")).unwrap(),
    )
    .unwrap();
    let x = s.write(
        "x.exchange.json",
        &format!(
            r#"{{"schema":"enth.exchange/3","fingerprint":"{}","fx_guid":"{{2C06EA1E-404B-C1D3-54A6-B8951EEEE1AE}}","format":"CLAP","track":"bass","fx_index":0,"host_params":[0,1],"event":"export","at":"2026-12-15T00:00:00Z"}}"#,
            r.patches[0].fingerprint
        ),
    );
    let c = check(&without, &["--exchange", &x]);
    assert!(
        says(&c, not_checked) && says(&c, "--exchange"),
        "{:?}",
        c.notes
    );
    // Stale against the live record: the hint names the project to audition again, never the record.
    let y = s.write(
        "y.exchange.json",
        r#"{"schema":"enth.exchange/3","fingerprint":"fp2:0000000000000000","fx_guid":"{2C06EA1E-404B-C1D3-54A6-B8951EEEE1AE}","format":"CLAP","track":"bass","fx_index":0,"host_params":[0,1],"event":"export","at":"2026-12-15T00:00:00Z"}"#,
    );
    let c = check(&without, &["--exchange", &y]);
    assert_eq!(c.stale, 1, "{c:?}");
    assert!(
        !c.hint.contains("exchange.json") && c.hint.contains("song.rpp"),
        "{}",
        c.hint
    );
}

/// `text` with the `enth` field (the instance state outside the patch) of instance `guid`'s CLAP state set to `enth`:
/// the state's JSON written again with it (the patch text kept), in 128-character lines.
fn with_enth(text: &str, guid: &str, enth: &str) -> String {
    let insts = rpp::instances(text).unwrap();
    let inst = insts
        .iter()
        .find(|i| i.fx_guid.as_deref() == Some(guid))
        .unwrap();
    let (first, end) = inst.state_lines();
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut bytes = Vec::new();
    for l in &lines[first..end] {
        bytes.extend(rpp::base64_decode(l.trim()).unwrap());
    }
    let len = usize::try_from(u64::from_le_bytes(bytes[..8].try_into().unwrap())).unwrap();
    let mut v: serde_json::Value = serde_json::from_slice(&bytes[8..8 + len]).unwrap();
    v["fields"]["enth"] = enth.into();
    let json = serde_json::to_vec(&v).unwrap();
    let mut stream = (json.len() as u64).to_le_bytes().to_vec();
    stream.extend(&json);
    stream.extend(&bytes[8 + len..]);
    let indent = &lines[first][..lines[first].len() - lines[first].trim_start().len()];
    let mut new = String::new();
    for c in stream.chunks(96) {
        new.push_str(indent);
        new.push_str(&rpp::base64_encode(c));
        new.push_str("\r\n");
    }
    format!("{}{new}{}", lines[..first].concat(), lines[end..].concat())
}

/// The `enth` field the plugin saves with the defaults, and with a `midi` object.
const ENTH_DEFAULT: &str = r#"{"schema":"enth.plugin-state/1","monitor":{"fx_bypass":false},"ui":{"layout":"lanes","scale_percent":100,"advanced":false}}"#;

fn enth_midi(midi: &str) -> String {
    format!(
        r#"{{"schema":"enth.plugin-state/1","monitor":{{"fx_bypass":false}},"ui":{{"layout":"lanes","scale_percent":100,"advanced":false}},"midi":{midi}}}"#
    )
}

/// A3 (fourth review, 2026-12-15): the instance's bend range, MPE mode and bypass are part of what the clips played,
/// so `rpp check` from the saved project calls the clips stale (`instance_changed`) when one of them changed since
/// the audition, and says which.
#[test]
fn check_sees_the_instances_bend_range_mpe_and_bypass() {
    let s = Scratch::new("rpp-audition-instance");
    std::fs::create_dir_all(s.path("song")).unwrap();
    let song = s.path("song/song.rpp");
    let bass = "{2C06EA1E-404B-C1D3-54A6-B8951EEEE1AE}";
    let text = std::fs::read_to_string(format!(
        "{}/tests/data/reaper-7.82-song.rpp",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let text = with_enth(&text, bass, ENTH_DEFAULT);
    std::fs::write(&song, &text).unwrap();
    let template = stand_in(&wav(&s));
    let out = s.path("clips");
    let o = run(&[
        "rpp",
        "audition",
        &song,
        "--fx",
        bass,
        "--sources",
        "mix",
        "--start",
        "1.5",
        "--end",
        "6",
        "--reaper-command",
        &template,
        "--out",
        &out,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let check = |project: &str| -> RppCheckOut {
        let o = run(&["rpp", "check", &out, "--project", project]);
        assert_eq!(o.code, 0, "{}", o.stdout);
        serde_json::from_value(json(&o)).unwrap()
    };
    assert!(check(&song).all_fresh);
    let bypass = "      BYPASS 0 0 0\r\n      <CLAP \"CLAPi: enth (enth)\" dev.enth.synth \"\"\r\n";
    // The first enth on a track is the bass (FX 0 of track 2).
    assert!(text.find(bypass).unwrap() < text.find(bass).unwrap());
    for (what, changed) in [
        (
            "a bend range of 12",
            with_enth(&text, bass, &enth_midi(r#"{"bend_range":12}"#)),
        ),
        (
            "MPE on",
            with_enth(
                &text,
                bass,
                &enth_midi(r#"{"bend_range":2,"mpe":{"lower":15,"upper":0}}"#),
            ),
        ),
        (
            "bypassed",
            text.replacen(
                bypass,
                &bypass.replacen("BYPASS 0 0 0", "BYPASS 1 0 0", 1),
                1,
            ),
        ),
    ] {
        let moved = s.write("song/moved.rpp", &changed);
        let c = check(&moved);
        assert_eq!(c.stale, c.clips.len(), "{what}: {c:?}");
        assert!(
            c.clips.iter().all(|x| x.why == ["instance_changed"]),
            "{what}: {:?}",
            c.clips
        );
        assert!(
            c.notes
                .iter()
                .any(|n| n.contains("changed outside its patch")),
            "{what}: {:?}",
            c.notes
        );
        let now = c.patch_now.instance.unwrap();
        match what {
            "bypassed" => assert!(now.bypassed && now.midi.is_none()),
            "MPE on" => assert_eq!(now.midi.unwrap().mpe.unwrap().lower, 15),
            _ => assert_eq!(now.midi.unwrap().bend_range, 12),
        }
    }
    // The list shows the settings, and leaves them out at the defaults.
    let o = run(&["rpp", "list", &s.path("song/moved.rpp")]);
    let listed = json(&o);
    let range_12 = s.write(
        "song/range.rpp",
        &with_enth(&text, bass, &enth_midi(r#"{"bend_range":12}"#)),
    );
    let o12 = run(&["rpp", "list", &range_12]);
    let bass_of = |v: &serde_json::Value| -> serde_json::Value {
        v["instances"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["fx_guid"] == bass)
            .unwrap()
            .clone()
    };
    assert!(bass_of(&listed).get("midi").is_none());
    assert_eq!(
        bass_of(&json(&o12))["midi"],
        serde_json::json!({"bend_range": 12})
    );
    // A version 3 record recorded no MIDI settings: they are not compared (unchecked `midi`), the bypass still is.
    let record = std::path::Path::new(&out).join("rpp-audition.json");
    let mut v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&record).unwrap()).unwrap();
    v["schema"] = "enth.rpp-audition/3".into();
    std::fs::write(&record, v.to_string()).unwrap();
    let c = check(&range_12);
    assert!(c.all_fresh, "{c:?}");
    assert!(
        c.clips
            .iter()
            .all(|x| x.unchecked.contains(&"midi".to_owned()))
    );
    assert!(
        c.notes
            .iter()
            .any(|n| n.contains("did not record the instance's MIDI settings"))
    );
}

/// The `enth` field the plugin saves while the stored patch did not load (lane FXA), with `code`.
fn enth_unloaded(code: &str) -> String {
    format!(
        r#"{{"schema":"enth.plugin-state/1","monitor":{{"fx_bypass":false}},"ui":{{"layout":"lanes","scale_percent":100,"advanced":false}},"patch_unloaded":{{"code":"{code}","error":"modules[3].kind: unknown kind","hint":"a newer patch needs a newer enth","engine":"0.9.0","kinds":31}}}}"#
    )
}

/// The `enth` string of instance `guid` in `text`.
fn enth_of(text: &str, guid: &str) -> String {
    let insts = rpp::instances(text).unwrap();
    let inst = insts
        .iter()
        .find(|i| i.fx_guid.as_deref() == Some(guid))
        .unwrap();
    let (first, end) = inst.state_lines();
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut bytes = Vec::new();
    for l in &lines[first..end] {
        bytes.extend(rpp::base64_decode(l.trim()).unwrap());
    }
    let len = usize::try_from(u64::from_le_bytes(bytes[..8].try_into().unwrap())).unwrap();
    let v: serde_json::Value = serde_json::from_slice(&bytes[8..8 + len]).unwrap();
    v["fields"]["enth"].as_str().unwrap().to_owned()
}

/// Review 8, F1: a round's or a lesson's refusal saved by a plugin built since keeps the round's or the lesson's patch
/// in the state and names the refused text (`refused`). That patch is what played, so `rpp list` and `rpp export` say
/// so, and `rpp check` compares the clips with it as usual, from the saved project and from an exchange record alike.
#[test]
fn a_refusal_that_kept_the_rounds_patch_is_checked_as_usual() {
    let s = Scratch::new("rpp-audition-refused-kept");
    std::fs::create_dir_all(s.path("song")).unwrap();
    let song = s.path("song/song.rpp");
    let bass = "{2C06EA1E-404B-C1D3-54A6-B8951EEEE1AE}";
    let text = std::fs::read_to_string(format!(
        "{}/tests/data/reaper-7.82-song.rpp",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let text = with_enth(&text, bass, ENTH_DEFAULT);
    std::fs::write(&song, &text).unwrap();
    let out = s.path("clips");
    let o = run(&[
        "rpp",
        "audition",
        &song,
        "--fx",
        bass,
        "--sources",
        "mix",
        "--start",
        "1.5",
        "--end",
        "6",
        "--reaper-command",
        &stand_in(&wav(&s)),
        "--out",
        &out,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let refused = "fnv1a64:0123456789abcdef";
    let enth = enth_unloaded("experimental_refused").replace(
        r#""kinds":31}"#,
        &format!(r#""kinds":31,"refused":"{refused}"}}"#),
    );
    let flagged = s.write("song/flagged.rpp", &with_enth(&text, bass, &enth));
    let o = run(&["rpp", "list", &flagged]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let v = json(&o);
    let inst = v["instances"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["fx_guid"] == bass)
        .unwrap();
    assert_eq!(inst["patch_unloaded"]["refused"], refused);
    assert!(
        o.stderr
            .contains("the patch it holds is the round's or the lesson's own, which it played"),
        "{}",
        o.stderr
    );
    // Checked from the saved project: the baseline's clip is what the instance played.
    let o = run(&["rpp", "check", &out, "--project", &flagged]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let c: RppCheckOut = serde_json::from_value(json(&o)).unwrap();
    assert!(
        c.clips.iter().all(|x| x.why.is_empty() && x.is_patch_now),
        "{:?}",
        c.clips
    );
    assert!(
        c.notes
            .iter()
            .any(|n| n.contains("the clips compare with that patch as usual")),
        "{:?}",
        c.notes
    );
    // Exported: no "not what it played".
    let o = run(&["rpp", "export", &flagged, "--fx", bass]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    assert!(!o.stderr.contains("not what it played"), "{}", o.stderr);
    assert!(o.stderr.contains("which it played"), "{}", o.stderr);
    // From the exchange record the apply action wrote after such a refusal: the same.
    let fp = json(&o)["fingerprint"].as_str().unwrap().to_owned();
    let x = s.write(
        "x.exchange.json",
        &format!(
            r#"{{"schema":"enth.exchange/3","fingerprint":"{fp}","base":"{fp}","fx_guid":"{bass}","format":"CLAP","track":"","fx_index":0,"host_params":[],"event":"not_loaded","at":"2026-12-20T00:00:00Z","applied":{{"wrote":"fp2:0000000000000001","before":"{fp}","exact":false,"forced":false}},"not_loaded":{{"code":"experimental_refused","error":"experimental modules (pad) are refused while a Recreate round or a lesson is live","hint":"end the round or the lesson first","engine":"0.4.0","kinds":31,"refused":"{refused}"}}}}"#
        ),
    );
    let o = run(&["rpp", "check", &out, "--exchange", &x]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let c: RppCheckOut = serde_json::from_value(json(&o)).unwrap();
    assert!(
        c.clips
            .iter()
            .all(|x| !x.why.iter().any(|w| w == "patch_changed") && x.is_patch_now),
        "{:?}",
        c.clips
    );
    assert!(
        c.notes.iter().any(|n| n.contains("kept its own")),
        "{:?}",
        c.notes
    );
}

/// The plugin's flag that the stored patch did not load (lane FXA; lane FXC's `experimental_refused`): `rpp list`
/// shows it, `rpp check` makes every clip `patch_changed` and says what played, and `rpp apply` drops it from the copy
/// it writes, the rest of the `enth` field kept byte for byte (lane FXE).
#[test]
fn the_unloaded_flag_is_shown_checked_and_dropped_by_apply() {
    let s = Scratch::new("rpp-audition-unloaded");
    std::fs::create_dir_all(s.path("song")).unwrap();
    let song = s.path("song/song.rpp");
    let bass = "{2C06EA1E-404B-C1D3-54A6-B8951EEEE1AE}";
    let text = std::fs::read_to_string(format!(
        "{}/tests/data/reaper-7.82-song.rpp",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let text = with_enth(&text, bass, ENTH_DEFAULT);
    std::fs::write(&song, &text).unwrap();
    let out = s.path("clips");
    let o = run(&[
        "rpp",
        "audition",
        &song,
        "--fx",
        bass,
        "--sources",
        "mix",
        "--start",
        "1.5",
        "--end",
        "6",
        "--reaper-command",
        &stand_in(&wav(&s)),
        "--out",
        &out,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let bass_of = |v: &serde_json::Value| -> serde_json::Value {
        v["instances"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["fx_guid"] == bass)
            .unwrap()
            .clone()
    };
    let o = run(&["rpp", "list", &song]);
    assert!(bass_of(&json(&o)).get("patch_unloaded").is_none());

    for code in ["unknown_kind", "experimental_refused"] {
        let flagged_text = with_enth(&text, bass, &enth_unloaded(code));
        let flagged = s.write("song/flagged.rpp", &flagged_text);
        // Listed, with a note in words.
        let o = run(&["rpp", "list", &flagged]);
        assert_eq!(o.code, 0, "{}", o.stdout);
        let flag = &bass_of(&json(&o))["patch_unloaded"];
        assert_eq!(flag["code"], code);
        assert_eq!(flag["kinds"], 31);
        let played = if code == "experimental_refused" {
            "the round's or the lesson's own patch"
        } else {
            "played its init patch"
        };
        assert!(o.stderr.contains(played), "{code}: {}", o.stderr);
        // Checked: no clip is what the instance played.
        let o = run(&["rpp", "check", &out, "--project", &flagged]);
        assert_eq!(o.code, 0, "{}", o.stdout);
        let c: RppCheckOut = serde_json::from_value(json(&o)).unwrap();
        assert!(
            c.clips
                .iter()
                .all(|x| x.why == ["patch_changed"] && !x.is_patch_now),
            "{code}: {:?}",
            c.clips
        );
        let now = c.patch_now.instance.unwrap();
        assert_eq!(now.patch_unloaded.unwrap().code, code);
        assert!(
            c.notes.iter().any(|n| n.contains(played)),
            "{code}: {:?}",
            c.notes
        );
        // Applied: the copy holds the patch and no flag; the rest of the `enth` field is as it was.
        let patch = s.path("bass.patch.json");
        let o = run(&[
            "rpp",
            "export",
            &flagged,
            "--fx",
            bass,
            "--out",
            &patch,
            "--overwrite",
        ]);
        assert_eq!(o.code, 0, "{}", o.stdout);
        let fp = json(&o)["fingerprint"].as_str().unwrap().to_owned();
        let copy = s.path("song/applied.rpp");
        let o = run(&[
            "rpp",
            "apply",
            &flagged,
            &patch,
            "--fx",
            bass,
            "--fingerprint",
            &fp,
            "--out",
            &copy,
            "--overwrite",
        ]);
        assert_eq!(o.code, 0, "{}", o.stdout);
        let applied = json(&o);
        assert!(applied["instance"].get("patch_unloaded").is_none());
        assert!(
            applied["notes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|n| n.as_str().unwrap().contains("drops that flag")),
            "{applied}"
        );
        let written = std::fs::read_to_string(&copy).unwrap();
        assert_eq!(enth_of(&written, bass), ENTH_DEFAULT);
        let o = run(&["rpp", "list", &copy]);
        assert!(bass_of(&json(&o)).get("patch_unloaded").is_none());
    }
}

/// Review 8, F3: a record is checked in the scheme it was made with, never against inputs it did not fingerprint.
/// A `/3` record (lane ENV's scheme 1, `fnv1a64:`) of a project with a MIDI effect before the instance stays fresh
/// (scheme 1 never counted one; before, the check compared lane FXE's scheme and said `performance_changed`); a `/4`
/// record from before review 8 (scheme 2 written `fnv1a64:`) of a project with tempo points stays fresh too; a
/// scheme this build does not know is `unchecked`, not stale; and a new record names its scheme (`played2:`).
#[test]
fn a_record_is_checked_in_the_scheme_it_was_made_with() {
    let s = Scratch::new("rpp-audition-played-schemes");
    std::fs::create_dir_all(s.path("song")).unwrap();
    let bass = "{2C06EA1E-404B-C1D3-54A6-B8951EEEE1AE}";
    let text = std::fs::read_to_string(format!(
        "{}/tests/data/reaper-7.82-song.rpp",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let text = with_enth(&text, bass, ENTH_DEFAULT);
    let audition = |name: &str, text: &str| {
        std::fs::create_dir_all(s.path(name)).unwrap();
        let song = s.write(&format!("{name}/song.rpp"), text);
        let out = s.path(&format!("{name}/clips"));
        let o = run(&[
            "rpp",
            "audition",
            &song,
            "--fx",
            bass,
            "--sources",
            "mix",
            "--start",
            "1.5",
            "--end",
            "6",
            "--reaper-command",
            &stand_in(&wav(&s)),
            "--out",
            &out,
        ]);
        assert_eq!(o.code, 0, "{}", o.stdout);
        let record = std::path::Path::new(&out).join("rpp-audition.json");
        let v: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&record).unwrap()).unwrap();
        (out, record, v)
    };
    // Rewritten as an older enth wrote it: `schema` and the fingerprint's spelling.
    let older = |record: &std::path::Path, v: &serde_json::Value, schema: &str, prefix: &str| {
        let mut v = v.clone();
        let fp = v["played"]["fingerprint"].as_str().unwrap().to_owned();
        let hex = fp
            .strip_prefix("played2:")
            .expect("a new record names its scheme");
        v["schema"] = schema.into();
        v["played"]["fingerprint"] = format!("{prefix}{hex}").into();
        std::fs::write(record, v.to_string()).unwrap();
    };
    let check = |out: &str, project: &str| {
        let o = run(&["rpp", "check", out, "--project", project]);
        assert_eq!(o.code, 0, "{}", o.stdout);
        serde_json::from_value::<RppCheckOut>(json(&o)).unwrap()
    };
    let stale_for_playing = |c: &RppCheckOut| {
        c.clips
            .iter()
            .any(|x| x.why.iter().any(|w| w == "performance_changed"))
    };

    // A /3 record (scheme 1) of the fixture, which has none of lane FXE's inputs (so its text is scheme 2's too).
    let (out, record, v) = audition("v3", &text);
    older(&record, &v, "enth.rpp-audition/3", "fnv1a64:");
    let song = s.path("v3/song.rpp");
    assert!(!stale_for_playing(&check(&out, &song)), "control");
    // A MIDI effect before the instance: scheme 1 never counted one.
    let at = "      BYPASS 0 0 0\r\n      <CLAP \"CLAPi: enth (enth)\" dev.enth.synth \"\"\r\n";
    let i = text.find(at).unwrap();
    let fx = s.write(
        "v3/fx.rpp",
        &format!(
            "{}      BYPASS 0 0 0\r\n      <JS \"midi/midi_transpose\" \"\"\r\n        12 0 - - - - - - - - - - - - - - - -\r\n      >\r\n      FLOATPOS 0 0 0 0\r\n      FXID {{33333333-3333-3333-3333-333333333333}}\r\n      WAK 0 0\r\n{}",
            &text[..i],
            &text[i..]
        ),
    );
    let c = check(&out, &fx);
    assert!(!stale_for_playing(&c), "{:?}", c.clips);
    assert!(
        c.played_now
            .as_ref()
            .unwrap()
            .fingerprint
            .starts_with("fnv1a64:")
    );
    // A note it did fingerprint still counts.
    let edited = s.write(
        "v3/edited.rpp",
        &text.replace("E 384 90 2b 60", "E 384 90 2c 60"),
    );
    assert!(stale_for_playing(&check(&out, &edited)));

    // A /4 record from before review 8 (scheme 2, `fnv1a64:`) of a project with tempo points: fresh, as it was made.
    let tempo = text.replace(
        "    DEFSHAPE 1 -1 -1\r\n  >\r\n  RULERHEIGHT",
        "    DEFSHAPE 1 -1 -1\r\n    PT 0 120 1 262148 0 1\r\n    PT 2 100 1 0 1\r\n  >\r\n  RULERHEIGHT",
    );
    assert_ne!(tempo, text);
    let (out, record, v) = audition("v4", &tempo);
    let new = check(&out, &s.path("v4/song.rpp"));
    assert!(!stale_for_playing(&new), "a new record: {:?}", new.clips);
    older(&record, &v, "enth.rpp-audition/4", "fnv1a64:");
    let c = check(&out, &s.path("v4/song.rpp"));
    assert!(!stale_for_playing(&c), "{:?}", c.clips);

    // A scheme a newer enth named: not compared, and said so.
    older(&record, &v, "enth.rpp-audition/4", "played9:");
    let c = check(&out, &s.path("v4/song.rpp"));
    assert!(!stale_for_playing(&c), "{:?}", c.clips);
    assert!(c.played_now.is_none());
    assert!(
        c.clips
            .iter()
            .all(|x| x.unchecked.iter().any(|u| u == "played"))
    );
    assert!(
        c.notes
            .iter()
            .any(|n| n.contains("of a scheme this enth does not know")),
        "{:?}",
        c.notes
    );
}
