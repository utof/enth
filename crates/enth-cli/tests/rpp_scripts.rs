//! `enth rpp scripts`: the REAPER scripts embedded in the binary, written into a folder, kept, refused or replaced.
#![allow(
    clippy::disallowed_methods,
    reason = "tests run the binary and read scratch files"
)]

mod common;

use std::path::{Path, PathBuf};

use common::{Scratch, json, run};
use enth_cli::rpp_scripts::SCRIPTS;

fn repo_scripts() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/reaper")
}

fn statuses(v: &serde_json::Value) -> Vec<String> {
    v["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["status"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn embedded_scripts_are_the_repository_files() {
    assert_eq!(SCRIPTS.len(), 5);
    for s in SCRIPTS {
        let on_disk = std::fs::read(repo_scripts().join(s.name)).unwrap();
        assert_eq!(on_disk, s.text.as_bytes(), "{} is stale", s.name);
    }
    let mut on_disk: Vec<String> = std::fs::read_dir(repo_scripts())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| Path::new(n).extension().is_some_and(|e| e == "lua"))
        .collect();
    on_disk.sort();
    let mut embedded: Vec<String> = SCRIPTS.iter().map(|s| s.name.to_owned()).collect();
    embedded.sort();
    assert_eq!(on_disk, embedded, "a script is not embedded");
}

#[test]
fn fresh_folder_gets_five_files_then_keeps_them() {
    let s = Scratch::new("rpp_scripts_fresh");
    let dir = s.path("out/scripts");
    let o = run(&["rpp", "scripts", "--to", &dir]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let v = json(&o);
    assert_eq!(v["schema"], "enth.rpp-scripts/1");
    assert_eq!(statuses(&v), vec!["written"; 5]);
    assert_eq!(v["actions"].as_array().unwrap().len(), 3);
    assert!(v["steps"].as_array().unwrap().len() >= 3);
    for f in v["files"].as_array().unwrap() {
        let name = f["name"].as_str().unwrap();
        assert_eq!(f["sha256"].as_str().unwrap().len(), 64);
        assert_eq!(
            std::fs::read(Path::new(&dir).join(name)).unwrap(),
            std::fs::read(repo_scripts().join(name)).unwrap()
        );
    }
    let again = json(&run(&["rpp", "scripts", "--to", &dir]));
    assert_eq!(statuses(&again), vec!["kept"; 5]);
    let hashes = |v: &serde_json::Value| -> Vec<String> {
        v["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["sha256"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(hashes(&v), hashes(&again));
}

#[test]
fn an_edited_file_is_refused_without_force_and_replaced_with_it() {
    let s = Scratch::new("rpp_scripts_edit");
    let dir = s.path("scripts");
    assert_eq!(run(&["rpp", "scripts", "--to", &dir]).code, 0);
    let edited = Path::new(&dir).join("enth_capture.lua");
    std::fs::write(&edited, "-- mine\n").unwrap();
    let o = run(&["rpp", "scripts", "--to", &dir]);
    assert_eq!(o.code, 2, "{}", o.stdout);
    let v = json(&o);
    assert_eq!(v["error"], "scripts_differ");
    assert!(v["message"].as_str().unwrap().contains("enth_capture.lua"));
    assert_eq!(std::fs::read_to_string(&edited).unwrap(), "-- mine\n");
    let v = json(&run(&["rpp", "scripts", "--to", &dir, "--force"]));
    let by_name: Vec<(String, String)> = v["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["name"].as_str().unwrap().to_owned(),
                f["status"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    for (n, st) in by_name {
        assert_eq!(
            st,
            if n == "enth_capture.lua" {
                "replaced"
            } else {
                "kept"
            }
        );
    }
    assert_eq!(
        std::fs::read(&edited).unwrap(),
        std::fs::read(repo_scripts().join("enth_capture.lua")).unwrap()
    );
}

#[test]
fn every_dofile_loads_from_the_scripts_own_folder() {
    let mut found = 0;
    for s in SCRIPTS.iter().filter(|s| s.action) {
        for line in s.text.lines().filter(|l| l.contains("dofile")) {
            found += 1;
            assert!(
                line.contains("dofile(here .. \"/enth_"),
                "{}: {line}",
                s.name
            );
        }
        assert!(
            s.text.contains(
                "local here = ({ reaper.get_action_context() })[2]:match(\"^(.*)[/\\\\]\")"
            ),
            "{} does not take its own folder",
            s.name
        );
        let names: Vec<&str> = s
            .text
            .lines()
            .filter(|l| l.contains("dofile"))
            .filter_map(|l| l.split("\"/").nth(1))
            .filter_map(|r| r.split('"').next())
            .collect();
        for n in names {
            assert!(SCRIPTS.iter().any(|h| h.name == n && !h.action), "{n}");
        }
    }
    assert_eq!(found, 4);
}

/// The names in a folder, sorted.
fn names(dir: &str) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// F15 (review 2, 2026-12-15): a dangling symlink with a script's name was taken as missing and written through
/// without `--force`, creating a file wherever it pointed. A symlink is refused without `--force`, and with it the
/// link itself is replaced by the script: the file it points at is never written.
#[cfg(unix)]
#[test]
fn a_symlink_is_refused_without_force_and_never_written_through() {
    let s = Scratch::new("rpp_scripts_symlink");
    let dir = s.path("scripts");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(s.path("elsewhere")).unwrap();
    // A dangling link alone: the review's case.
    let dangling = s.path("elsewhere/gone.lua");
    let (a, b) = (SCRIPTS[0].name, SCRIPTS[3].name);
    std::os::unix::fs::symlink(&dangling, Path::new(&dir).join(a)).unwrap();
    let o = run(&["rpp", "scripts", "--to", &dir]);
    assert!(
        !Path::new(&dangling).exists(),
        "written through the link: {}",
        o.stdout
    );
    assert_eq!(names(&dir), [a], "nothing written: {}", o.stdout);
    let v = json(&o);
    assert_eq!(
        (o.code, v["error"].as_str()),
        (2, Some("script_symlink")),
        "{v}"
    );
    // And a link to a file elsewhere.
    let kept = s.write("elsewhere/kept.lua", "mine");
    std::os::unix::fs::symlink(&kept, Path::new(&dir).join(b)).unwrap();
    let o = run(&["rpp", "scripts", "--to", &dir]);
    let v = json(&o);
    assert_eq!(
        (o.code, v["error"].as_str()),
        (2, Some("script_symlink")),
        "{v}"
    );
    let message = v["message"].as_str().unwrap();
    assert!(message.contains(a) && message.contains(b), "{message}");
    assert!(!Path::new(&dangling).exists());
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), "mine");
    let mut want = vec![a.to_owned(), b.to_owned()];
    want.sort();
    assert_eq!(names(&dir), want, "nothing written");
    // --force: the links become the scripts; what they pointed at is untouched.
    let o = run(&["rpp", "scripts", "--to", &dir, "--force"]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    for name in [a, b] {
        let p = Path::new(&dir).join(name);
        assert!(std::fs::symlink_metadata(&p).unwrap().is_file(), "{name}");
    }
    assert!(!Path::new(&dangling).exists());
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), "mine");
    let st = statuses(&json(&o));
    assert_eq!(st.iter().filter(|s| *s == "replaced").count(), 2, "{st:?}");
    assert_eq!(names(&dir).len(), 5);
}

/// F15: an entry that cannot be read as a file (here a folder with a script's name, the portable case of a
/// permission error) is reported before anything is written, with or without `--force`.
#[test]
fn an_entry_that_cannot_be_read_is_reported_before_anything_is_written() {
    let s = Scratch::new("rpp_scripts_unreadable");
    let dir = s.path("scripts");
    let blocked = SCRIPTS[2].name;
    std::fs::create_dir_all(Path::new(&dir).join(blocked)).unwrap();
    for force in [false, true] {
        let mut args = vec!["rpp", "scripts", "--to", &dir];
        if force {
            args.push("--force");
        }
        let o = run(&args);
        assert_eq!(names(&dir), [blocked], "nothing written: {}", o.stdout);
        let v = json(&o);
        assert_eq!(
            (o.code, v["error"].as_str()),
            (4, Some("write_failed")),
            "{v}"
        );
        assert!(v["message"].as_str().unwrap().contains(blocked), "{v}");
        assert!(
            v["hint"].as_str().unwrap().contains("nothing was written"),
            "{v}"
        );
    }
}
