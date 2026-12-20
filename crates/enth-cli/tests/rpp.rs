//! `enth rpp list|export|apply` (lane PRF, 2026-12-14) on projects REAPER 7.82 saved (the harness's fixtures, CRLF),
//! one instance in CLAP and in VST3 and four on four tracks: the instances are found with their tracks, FX GUIDs and
//! fingerprints; an export is the plugin's text byte for byte; an apply writes a copy whose only changed lines are the
//! instance's state, with MIDI and automation envelopes untouched; a stale fingerprint is refused.
#![allow(
    clippy::disallowed_methods,
    reason = "tests read and write scratch projects"
)]

mod common;

use common::{Scratch, json, run};
use enth_cli::rpp;
use enth_cli::schema::{RppApplyOut, RppExportOut, RppListOut};

fn fixture(name: &str) -> String {
    format!(
        "{}/../../xtask/src/preset/{name}",
        env!("CARGO_MANIFEST_DIR")
    )
}

/// A fixture copied into the scratch directory.
fn project(s: &Scratch, name: &str) -> String {
    let to = s.path(name);
    std::fs::copy(fixture(name), &to).unwrap();
    to
}

fn ok<T: serde::de::DeserializeOwned>(args: &[&str]) -> T {
    let o = run(args);
    assert_eq!(o.code, 0, "{args:?}: {}", o.stdout);
    let v = json(&o);
    serde_json::from_value(v).unwrap_or_else(|e| panic!("{e}: {}", o.stdout))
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

/// The candidate: Init a fifth up, as `enth apply` writes it.
fn candidate(s: &Scratch) -> String {
    let p = s.new_patch("init", "cand.patch.json");
    let o = run(&["apply", &p, "--set", "osc1.semi=7"]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    p
}

fn lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

#[test]
fn list_finds_every_instance_with_its_track_guid_and_fingerprint() {
    let s = Scratch::new("rpp_list");
    for (file, format, guid) in [
        (
            "roundtrip-clap.rpp",
            "CLAP",
            "{F58DA28D-7006-6EA4-EB77-35A3387EC5C7}",
        ),
        (
            "roundtrip-vst3.rpp",
            "VST3",
            "{A64FE5F7-2AC7-4D69-E4DA-F8612AFA0D99}",
        ),
    ] {
        let p = project(&s, file);
        let l: RppListOut = ok(&["rpp", "list", &p]);
        assert_eq!(l.schema, "enth.rpp-list/2");
        assert_eq!(l.instances.len(), 1);
        let i = &l.instances[0];
        assert_eq!(
            (
                i.format.as_str(),
                i.chain.as_str(),
                i.track_index,
                i.fx_index,
                i.fx_guid.as_deref()
            ),
            (format, "track", 1, 0, Some(guid))
        );
        assert_eq!(i.patch_name.as_deref(), Some("reaper-test roundtrip"));
        assert_eq!(
            (i.bypassed, i.offline, i.envelopes.len()),
            (false, false, 0)
        );
        // No envelope: the fingerprint is FNV-1a 64 of the patch the export gives, under scheme 2's prefix.
        assert_eq!(i.host_driven, Vec::<String>::new());
        let out = s.path(&format!("{format}.patch.json"));
        let e: RppExportOut = ok(&["rpp", "export", &p, "--out", &out]);
        let text = std::fs::read_to_string(&out).unwrap();
        assert_eq!(e.fingerprint, rpp::fingerprint(&text, &[]));
        assert_eq!(e.fingerprint[4..], rpp::fnv1a64(&text)[8..]);
        assert_eq!(e.fingerprint, i.fingerprint);
        assert_eq!(e.patch, None);
        // The text is the plugin's: the patch field of the state, byte for byte.
        let inst = &rpp::instances(&std::fs::read_to_string(&p).unwrap()).unwrap()[0];
        assert_eq!(text, inst.patch);
        // Without --out the patch is printed.
        let e: RppExportOut = ok(&["rpp", "export", &p]);
        assert_eq!(
            e.patch.unwrap(),
            serde_json::from_str::<serde_json::Value>(&text).unwrap()
        );
    }
    // Both formats of the same patch have the same fingerprint.
    let c: RppListOut = ok(&["rpp", "list", &fixture("roundtrip-clap.rpp")]);
    let v: RppListOut = ok(&["rpp", "list", &fixture("roundtrip-vst3.rpp")]);
    assert_eq!(c.instances[0].fingerprint, v.instances[0].fingerprint);
    // Four tracks: names, and an instance is picked by number or by GUID in any case, braces optional.
    let p = project(&s, "starter-clap-saved.rpp");
    let l: RppListOut = ok(&["rpp", "list", &p]);
    let names: Vec<(&str, usize)> = l
        .instances
        .iter()
        .map(|i| (i.track.as_str(), i.track_index))
        .collect();
    assert_eq!(names, [("bass", 1), ("pad", 2), ("pluck", 3), ("lead", 4)]);
    let v = fails(&["rpp", "export", &p], 2, "which_fx");
    assert_eq!(v["known"].as_array().unwrap().len(), 4);
    let guid = l.instances[2].fx_guid.clone().unwrap();
    let bare = guid.trim_matches(['{', '}']).to_ascii_lowercase();
    let e: RppExportOut = ok(&["rpp", "export", &p, "--fx", &bare]);
    assert_eq!(e.instance.track, "pluck");
    let e: RppExportOut = ok(&["rpp", "export", &p, "--fx", "4"]);
    assert_eq!(e.instance.track, "lead");
    fails(&["rpp", "export", &p, "--fx", "5"], 2, "unknown_fx");
    fails(
        &[
            "rpp",
            "export",
            &p,
            "--fx",
            "{00000000-0000-0000-0000-000000000000}",
        ],
        2,
        "unknown_fx",
    );
}

#[test]
fn apply_changes_only_the_state_lines_in_a_copy() {
    let s = Scratch::new("rpp_apply");
    let cand = candidate(&s);
    let want = enth_patch::file::load(&std::fs::read_to_string(&cand).unwrap())
        .unwrap()
        .patch
        .to_json();
    for file in ["roundtrip-clap.rpp", "roundtrip-vst3.rpp"] {
        let p = project(&s, file);
        let original = std::fs::read_to_string(&p).unwrap();
        let fp = rpp::instances(&original).unwrap()[0].fingerprint();
        let a: RppApplyOut = ok(&["rpp", "apply", &p, &cand, "--fingerprint", &fp]);
        assert_eq!(a.schema, "enth.rpp-apply/2");
        assert!(a.verified && a.changed && !a.forced);
        assert_eq!(a.fingerprint_before, fp);
        assert_eq!(a.fingerprint, rpp::fingerprint(&want, &[]));
        assert_eq!(a.instance.fingerprint, a.fingerprint);
        // The project itself is untouched; the copy is beside it.
        assert_eq!(std::fs::read_to_string(&p).unwrap(), original);
        assert!(
            a.out.ends_with(&file.replace(".rpp", ".enth.rpp")),
            "{}",
            a.out
        );
        let copy = std::fs::read_to_string(&a.out).unwrap();
        // The instance holds the candidate as the plugin writes it.
        let inst = &rpp::instances(&copy).unwrap()[0];
        assert_eq!(inst.patch, want);
        // Every line outside the state is the project's, CRLF kept, and the new lines are REAPER's width.
        let (old, new) = (lines(&original), lines(&copy));
        let first = a.lines.first - 1;
        assert_eq!(old[..first], new[..first]);
        assert_eq!(old[first + a.lines.before..], new[first + a.lines.after..]);
        assert!(new.iter().all(|l| l.ends_with("\r\n")));
        assert!(
            new[first..first + a.lines.after]
                .iter()
                .all(|l| l.trim().len() <= 128)
        );
        // A second apply on the copy checks the new fingerprint: the old one is stale now.
        fails(
            &[
                "rpp",
                "apply",
                &a.out,
                &cand,
                "--fingerprint",
                &fp,
                "--out",
                &s.path("x.rpp"),
            ],
            3,
            "stale_fingerprint",
        );
        let b: RppApplyOut = ok(&[
            "rpp",
            "apply",
            &a.out,
            &cand,
            "--fingerprint",
            &a.fingerprint,
            "--out",
            &s.path("y.rpp"),
        ]);
        assert!(!b.changed, "the same patch again");
        assert_eq!(
            std::fs::read_to_string(&b.out).unwrap(),
            copy,
            "and the same bytes"
        );
        std::fs::remove_file(s.path("y.rpp")).unwrap();
    }
}

#[test]
fn midi_envelopes_and_other_instances_stay_byte_for_byte() {
    let s = Scratch::new("rpp_envelopes");
    let cand = candidate(&s);
    // The CLAP fixture with a macro 1 envelope after the instance and a MIDI item on its track, as REAPER writes them.
    let text = std::fs::read_to_string(fixture("roundtrip-clap.rpp")).unwrap();
    let envelope = "      <PARMENV 0:macro_1 0 1 0\r\n        EGUID {11111111-2222-3333-4444-555555555555}\r\n        ACT 1 -1\r\n        PT 0 0 0\r\n        PT 2 1 0\r\n      >\r\n";
    let item = "    <ITEM\r\n      POSITION 0\r\n      LENGTH 4\r\n      <SOURCE MIDI\r\n        HASDATA 1 960 QN\r\n        E 0 90 3c 64\r\n        E 960 80 3c 00\r\n      >\r\n    >\r\n";
    let fxid = text.find("      FXID ").unwrap();
    let mut doc = format!("{}{envelope}{}", &text[..fxid], &text[fxid..]);
    let track_end = doc.rfind("  >\r\n>").unwrap();
    doc.insert_str(track_end, item);
    let p = s.write("env.rpp", &doc);
    let l: RppListOut = ok(&["rpp", "list", &p]);
    assert_eq!(l.instances[0].envelopes, ["0:macro_1"]);
    assert_eq!(l.instances[0].host_driven, ["macro1"]);
    // Lane EXC: REAPER saved the project again with the edit cursor elsewhere, so macro 1 holds the envelope's value
    // there. The patch text differs (scheme 1's fingerprint did); the fingerprint does not, and an apply with the
    // first export's fingerprint is accepted.
    let inst = &rpp::instances(&doc).unwrap()[0];
    let at = inst.patch.find(r#""macros":[{"value":"#).unwrap() + r#""macros":[{"value":"#.len();
    let end = at + inst.patch[at..].find([',', '}']).unwrap();
    let moved = format!("{}0.75{}", &inst.patch[..at], &inst.patch[end..]);
    assert_ne!(moved, inst.patch);
    let moved_doc = rpp::write_patch(&doc, inst, &moved).unwrap();
    let q = s.write("env-cursor.rpp", &moved_doc);
    let m: RppListOut = ok(&["rpp", "list", &q]);
    assert_eq!(m.instances[0].fingerprint, l.instances[0].fingerprint);
    assert_ne!(rpp::fnv1a64(&moved), rpp::fnv1a64(&inst.patch));
    let fp = l.instances[0].fingerprint.clone();
    let a: RppApplyOut = ok(&["rpp", "apply", &q, &cand, "--fingerprint", &fp]);
    assert!(!a.forced && a.fingerprint_before == fp);
    // The copy keeps the envelope, so its fingerprint leaves macro 1 out too.
    let after = rpp::instances(&std::fs::read_to_string(&a.out).unwrap()).unwrap();
    assert_eq!(after[0].driven, [0]);
    assert_eq!(a.fingerprint, after[0].fingerprint());
    // A knob with no envelope is an edit: refused.
    let edited = moved.replacen(r#"{"value":0.0}"#, r#"{"value":0.5}"#, 1);
    assert_ne!(edited, moved);
    let r = s.write(
        "env-edited.rpp",
        &rpp::write_patch(&doc, inst, &edited).unwrap(),
    );
    fails(
        &[
            "rpp",
            "apply",
            &r,
            &cand,
            "--fingerprint",
            &fp,
            "--out",
            &s.path("z.rpp"),
        ],
        3,
        "stale_fingerprint",
    );
    // An inactive envelope plays nothing: macro 1's value counts again.
    let off = doc.replacen("        ACT 1 -1\r\n", "        ACT 0 -1\r\n", 1);
    let o: RppListOut = ok(&["rpp", "list", &s.write("env-off.rpp", &off)]);
    assert_eq!(o.instances[0].envelopes, ["0:macro_1"]);
    assert_eq!(o.instances[0].host_driven, Vec::<String>::new());
    assert_eq!(
        o.instances[0].fingerprint,
        rpp::fingerprint(&inst.patch, &[])
    );
    let a: RppApplyOut = ok(&["rpp", "apply", &p, &cand, "--force"]);
    assert!(a.forced);
    assert!(
        a.notes
            .iter()
            .any(|n| n.contains("0:macro_1 keeps playing")),
        "{:?}",
        a.notes
    );
    let copy = std::fs::read_to_string(&a.out).unwrap();
    assert!(copy.contains(envelope) && copy.contains(item));
    // Four instances: writing the third leaves the other three's lines as they were.
    let p = project(&s, "starter-clap-saved.rpp");
    let original = std::fs::read_to_string(&p).unwrap();
    let before = rpp::instances(&original).unwrap();
    let a: RppApplyOut = ok(&[
        "rpp",
        "apply",
        &p,
        &cand,
        "--fx",
        "3",
        "--fingerprint",
        &before[2].fingerprint(),
    ]);
    let after = rpp::instances(&std::fs::read_to_string(&a.out).unwrap()).unwrap();
    for k in [0, 1, 3] {
        assert_eq!(after[k].patch, before[k].patch);
        assert_eq!(after[k].fx_guid, before[k].fx_guid);
    }
    assert_ne!(after[2].patch, before[2].patch);
}

#[test]
fn the_guards_refuse_before_anything_is_written() {
    let s = Scratch::new("rpp_guards");
    let cand = candidate(&s);
    let p = project(&s, "roundtrip-vst3.rpp");
    let original = std::fs::read_to_string(&p).unwrap();
    let copy = p.replace(".rpp", ".enth.rpp");
    fails(&["rpp", "apply", &p, &cand], 2, "fingerprint_required");
    let v = fails(
        &[
            "rpp",
            "apply",
            &p,
            &cand,
            "--fingerprint",
            "fp2:0000000000000000",
        ],
        3,
        "stale_fingerprint",
    );
    assert!(
        v["message"]
            .as_str()
            .unwrap()
            .contains("changed since that export")
    );
    // Scheme 1 (an export by an older enth), even when it still matches the text, and junk: another scheme.
    let old_fp = rpp::fnv1a64(&rpp::instances(&original).unwrap()[0].patch);
    for (given, says) in [
        (old_fp.as_str(), "scheme 1"),
        ("fnv1a64:0000000000000000", "scheme 1"),
        ("abc", "not a fingerprint"),
    ] {
        let v = fails(
            &["rpp", "apply", &p, &cand, "--fingerprint", given],
            2,
            "fingerprint_scheme",
        );
        assert!(v["message"].as_str().unwrap().contains(says), "{v}");
        assert!(v["hint"].as_str().unwrap().contains("enth rpp export"));
    }
    assert!(!std::path::Path::new(&copy).exists(), "nothing written");
    fails(
        &["rpp", "apply", &p, &cand, "--force", "--out", &p],
        2,
        "same_file",
    );
    let a: RppApplyOut = ok(&[
        "rpp",
        "apply",
        &p,
        &cand,
        "--fingerprint",
        "fnv1a64:0000000000000000",
        "--force",
    ]);
    assert!(a.forced);
    fails(&["rpp", "apply", &p, &cand, "--force"], 2, "out_exists");
    let b: RppApplyOut = ok(&["rpp", "apply", &p, &cand, "--force", "--overwrite"]);
    assert_eq!(b.out, a.out);
    // --in-place keeps the old bytes beside it.
    let fp = rpp::instances(&original).unwrap()[0].fingerprint();
    let c: RppApplyOut = ok(&[
        "rpp",
        "apply",
        &p,
        &cand,
        "--fingerprint",
        &fp,
        "--in-place",
    ]);
    assert_eq!(c.out, p);
    assert_eq!(
        std::fs::read_to_string(c.backup.unwrap()).unwrap(),
        original
    );
    assert_eq!(
        rpp::instances(&std::fs::read_to_string(&p).unwrap()).unwrap()[0].fingerprint(),
        c.fingerprint
    );
    // A bad candidate is the patch's own error; a damaged project is bad_rpp; none is no_instance.
    let bad = s.write("bad.patch.json", r#"{"schema":1,"nonsense":true}"#);
    let o = run(&[
        "rpp",
        "apply",
        &p,
        &bad,
        "--force",
        "--out",
        &s.path("z.rpp"),
    ]);
    assert_eq!(o.code, 3, "{}", o.stdout);
    // The candidate's error, not the project's: it names the candidate's file.
    let e = json(&o);
    assert!(
        e["file"]
            .as_str()
            .is_some_and(|f| f.ends_with("bad.patch.json")),
        "{e}"
    );
    let cut = s.write("cut.rpp", &original[..original.len() / 2]);
    fails(&["rpp", "list", &cut], 3, "bad_rpp");
    let none = s.write(
        "none.rpp",
        "<REAPER_PROJECT 0.1 \"7.82\" 0\n  TEMPO 120 4 4\n>\n",
    );
    let l: RppListOut = ok(&["rpp", "list", &none]);
    assert_eq!(l.instances.len(), 0, "{:?}", l.instances);
    fails(&["rpp", "export", &none], 3, "no_instance");
    fails(
        &["rpp", "list", &s.path("missing.rpp")],
        5,
        "file_not_found",
    );
}

#[test]
fn lf_projects_and_fx_chains_work_too() {
    let s = Scratch::new("rpp_lf");
    let cand = candidate(&s);
    // LF line endings stay LF.
    let text = std::fs::read_to_string(fixture("roundtrip-clap.rpp"))
        .unwrap()
        .replace("\r\n", "\n");
    let p = s.write("lf.rpp", &text);
    let a: RppApplyOut = ok(&["rpp", "apply", &p, &cand, "--force"]);
    assert!(!std::fs::read_to_string(&a.out).unwrap().contains('\r'));
    // An FX chain file (.RfxChain): the FXCHAIN block's lines without it.
    let start = text.find("      BYPASS").unwrap();
    let end = text.find("      WAK 0 0\n").unwrap() + "      WAK 0 0\n".len();
    let chain: String = text[start..end]
        .lines()
        .flat_map(|l| [l.strip_prefix("      ").unwrap_or(l), "\n"])
        .collect();
    let c = s.write("enth.RfxChain", &chain);
    let l: RppListOut = ok(&["rpp", "list", &c]);
    assert_eq!(
        (
            l.instances.len(),
            l.instances[0].chain.as_str(),
            l.instances[0].track_index
        ),
        (1, "chain", 0)
    );
    let a: RppApplyOut = ok(&["rpp", "apply", &c, &cand, "--force"]);
    assert!(a.out.ends_with("enth.enth.RfxChain"), "{}", a.out);
}

/// F5 (review 2, 2026-12-15): `export --out` wrote over any file, the project itself included (`--out song.rpp`, a
/// slip of the arguments, replaced the project with the patch). It refuses the project (`same_file`) and any file
/// that exists unless `--overwrite`, as `apply` does (`out_exists`).
#[test]
fn export_never_writes_over_the_project_or_another_file() {
    let s = Scratch::new("rpp_export_out");
    let p = project(&s, "roundtrip-clap.rpp");
    let original = std::fs::read(&p).unwrap();
    let patch = rpp::instances(std::str::from_utf8(&original).unwrap()).unwrap()[0]
        .patch
        .clone();
    fails(&["rpp", "export", &p, "--out", &p], 2, "same_file");
    assert_eq!(
        std::fs::read(&p).unwrap(),
        original,
        "the project is untouched"
    );
    // The same file by another name, and with --overwrite: still the project.
    let again = format!("{}/./roundtrip-clap.rpp", s.dir.display());
    fails(&["rpp", "export", &p, "--out", &again], 2, "same_file");
    fails(
        &["rpp", "export", &p, "--out", &p, "--overwrite"],
        2,
        "same_file",
    );
    assert_eq!(std::fs::read(&p).unwrap(), original);
    // Any other file that exists: refused unless --overwrite.
    let out = s.write("kept.patch.json", "mine");
    fails(&["rpp", "export", &p, "--out", &out], 2, "out_exists");
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "mine");
    let e: RppExportOut = ok(&["rpp", "export", &p, "--out", &out, "--overwrite"]);
    assert_eq!(e.out.as_deref(), Some(out.as_str()));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), patch);
    // A new file needs no flag.
    let fresh = s.path("fresh.patch.json");
    let e: RppExportOut = ok(&["rpp", "export", &p, "--out", &fresh]);
    assert_eq!(e.out.as_deref(), Some(fresh.as_str()));
    assert_eq!(std::fs::read(&p).unwrap(), original);
}

/// F4 (review 2, 2026-12-15): a second `--in-place` wrote over `PROJECT.rpp.enth-backup`, the only copy of the
/// project from before the first. A backup is never overwritten: the next one goes to the first free
/// `PROJECT.rpp.enth-backup-2`, `-3`, ….
#[test]
fn in_place_never_writes_over_a_backup() {
    let s = Scratch::new("rpp_backups");
    let cand = candidate(&s);
    let other = s.new_patch("init", "other.patch.json");
    let p = project(&s, "roundtrip-clap.rpp");
    let original = std::fs::read(&p).unwrap();
    let fp = rpp::instances(std::str::from_utf8(&original).unwrap()).unwrap()[0].fingerprint();
    let a: RppApplyOut = ok(&[
        "rpp",
        "apply",
        &p,
        &cand,
        "--fingerprint",
        &fp,
        "--in-place",
    ]);
    let first = format!("{p}.enth-backup");
    assert_eq!(a.backup.as_deref(), Some(first.as_str()));
    assert_eq!(std::fs::read(&first).unwrap(), original);
    let after_first = std::fs::read(&p).unwrap();
    let b: RppApplyOut = ok(&[
        "rpp",
        "apply",
        &p,
        &other,
        "--fingerprint",
        &a.fingerprint,
        "--in-place",
    ]);
    // The first backup is still the project as it was before enth touched it, byte for byte.
    assert_eq!(std::fs::read(&first).unwrap(), original);
    let second = format!("{p}.enth-backup-2");
    assert_eq!(b.backup.as_deref(), Some(second.as_str()));
    assert_eq!(std::fs::read(&second).unwrap(), after_first);
    let after_second = std::fs::read(&p).unwrap();
    let c: RppApplyOut = ok(&[
        "rpp",
        "apply",
        &p,
        &cand,
        "--fingerprint",
        &b.fingerprint,
        "--in-place",
    ]);
    let third = format!("{p}.enth-backup-3");
    assert_eq!(c.backup.as_deref(), Some(third.as_str()));
    assert_eq!(std::fs::read(&third).unwrap(), after_second);
    // `rpp automate --in-place` keeps them too.
    let after_third = std::fs::read(&p).unwrap();
    let perf = s.write(
        "m1.perf.json",
        r#"{"schema":"enth.perf/1","notes":[{"note":"A3","on_s":0,"off_s":1}],"dur_s":2,"controls":[{"control":"macro1","time_s":0.5,"value":0.9}]}"#,
    );
    let d = json(&run(&[
        "rpp",
        "automate",
        &p,
        &perf,
        "--at",
        "0",
        "--in-place",
    ]));
    let fourth = format!("{p}.enth-backup-4");
    assert_eq!(d["backup"].as_str(), Some(fourth.as_str()), "{d}");
    assert_eq!(std::fs::read(&fourth).unwrap(), after_third);
    assert_eq!(std::fs::read(&first).unwrap(), original);
    assert_eq!(std::fs::read(&second).unwrap(), after_first);
    assert_eq!(std::fs::read(&third).unwrap(), after_second);
}

/// The REAPER 7 FX container fixture (F3). HAND-BUILT, not saved by REAPER: see
/// `tests/data/hand-built-container-clap.md` for what in it is assumed.
fn container_fixture() -> String {
    std::fs::read_to_string(format!(
        "{}/tests/data/hand-built-container-clap.rpp",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

/// F3 (review 2, 2026-12-15): an enth inside a REAPER 7 FX container was read as a plugin of the outer chain: it took
/// the container's `FXID` and envelopes, and `rpp automate` wrote onto the container. A container is a chain of its
/// own now: the instance has its own FXID and only its own envelope, the container's envelope is nobody's, and
/// `apply`, `automate` and `audition` refuse such an instance (`in_container`) until the format is checked against
/// REAPER.
#[test]
fn an_instance_in_a_container_is_read_as_the_containers_own_and_never_written() {
    let s = Scratch::new("rpp_container");
    let text = container_fixture();
    let insts = rpp::instances(&text).unwrap();
    assert_eq!(insts.len(), 1);
    let i = &insts[0];
    assert_eq!(
        i.fx_guid.as_deref(),
        Some("{F58DA28D-7006-6EA4-EB77-35A3387EC5C7}"),
        "its own FXID, not the container's"
    );
    assert_eq!(i.envelopes, ["0:825615486"], "its own envelope only");
    assert_eq!(i.driven, [0]);
    assert_eq!((i.chain, i.track_index, i.fx_index), ("track", 1, 0));
    // Its FXID line is the one inside the container, and its envelope block is its own.
    let ls: Vec<&str> = text.split_inclusive('\n').collect();
    assert!(ls[i.fxid_line().unwrap()].contains("F58DA28D"));
    let (open, _) = i.envelope_lines()[0];
    assert!(ls[open].contains("\"Bright / enth\""), "{}", ls[open]);
    let p = s.write("container.rpp", &text);
    let l = json(&run(&["rpp", "list", &p]));
    let inst = &l["instances"][0];
    assert_eq!(inst["container"], serde_json::json!([1]), "{l}");
    assert_eq!(inst["fx_guid"], "{F58DA28D-7006-6EA4-EB77-35A3387EC5C7}");
    assert_eq!(inst["envelopes"], serde_json::json!(["0:825615486"]));
    // Reading is fine; writing is refused, before anything is written.
    let e: RppExportOut = ok(&["rpp", "export", &p]);
    assert_eq!(e.fingerprint, i.fingerprint());
    let cand = candidate(&s);
    let v = fails(
        &["rpp", "apply", &p, &cand, "--fingerprint", &e.fingerprint],
        3,
        "in_container",
    );
    assert!(v["message"].as_str().unwrap().contains("container"), "{v}");
    let perf = s.write(
        "m1.perf.json",
        r#"{"schema":"enth.perf/1","notes":[{"note":"A3","on_s":0,"off_s":1}],"dur_s":2,"controls":[{"control":"macro1","time_s":0.5,"value":0.9}]}"#,
    );
    fails(
        &["rpp", "automate", &p, &perf, "--at", "0", "--replace"],
        3,
        "in_container",
    );
    fails(
        &[
            "rpp",
            "audition",
            &p,
            "--start",
            "0",
            "--end",
            "1",
            "--sources",
            "mix",
            "--reaper-command",
            "false {project}",
            "--out",
            &s.path("aud"),
        ],
        3,
        "in_container",
    );
    assert_eq!(std::fs::read_to_string(&p).unwrap(), text);
    let names: Vec<String> = std::fs::read_dir(&s.dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains("container") && n != "container.rpp")
        .collect();
    assert_eq!(names, Vec::<String>::new(), "nothing written beside it");
}

/// F3: a container before an enth in the same chain counts as one plugin of that chain (its inner FX are its own),
/// and its `FXID` and envelopes are nobody's; an enth after it keeps its own.
#[test]
fn a_container_before_an_instance_is_one_plugin_of_its_chain() {
    let text = std::fs::read_to_string(fixture("roundtrip-clap.rpp")).unwrap();
    let container = "      BYPASS 0 0 0\r\n      <CONTAINER Container \"Container\" \"\"\r\n        CONTAINER_CFG 2 2 2 0\r\n        SHOW 0\r\n        LASTSEL 0\r\n        DOCKED 0\r\n        BYPASS 0 0 0\r\n        <JS utility/volume \"\"\r\n          3 0 - - - -\r\n        >\r\n        FLOATPOS 0 0 0 0\r\n        FXID {11111111-0000-0000-0000-000000000001}\r\n        WAK 0 0\r\n        BYPASS 0 0 0\r\n        <JS utility/volume \"\"\r\n          0 0 - - - -\r\n        >\r\n        FLOATPOS 0 0 0 0\r\n        FXID {11111111-0000-0000-0000-000000000002}\r\n        WAK 0 0\r\n      >\r\n      FLOATPOS 0 0 0 0\r\n      FXID {22222222-0000-0000-0000-000000000000}\r\n      <PARMENV 0 0 1 0 \"Volume / Container\"\r\n        EGUID {33333333-0000-0000-0000-000000000000}\r\n        ACT 1 -1\r\n        PT 0 1 0\r\n      >\r\n      WAK 0 0\r\n";
    let at = text.find("      BYPASS 0 0 0\r\n      <CLAP").unwrap();
    let doc = format!("{}{container}{}", &text[..at], &text[at..]);
    let insts = rpp::instances(&doc).unwrap();
    assert_eq!(insts.len(), 1);
    assert_eq!(insts[0].fx_index, 1, "the container is FX 0, enth FX 1");
    assert_eq!(
        insts[0].fx_guid.as_deref(),
        Some("{F58DA28D-7006-6EA4-EB77-35A3387EC5C7}")
    );
    assert_eq!(insts[0].envelopes, Vec::<String>::new());
    assert_eq!(insts[0].driven, Vec::<usize>::new());
    let s = Scratch::new("rpp_container_before");
    let l = json(&run(&["rpp", "list", &s.write("before.rpp", &doc)]));
    assert_eq!(l["instances"][0].get("container"), None, "{l}");
}

/// F2, the CLI half (review 2, 2026-12-15): a candidate with a module kind the plugin in the project does not know
/// loads in the CLI and falls back to the init patch in the plugin. `apply` lists the kinds the candidate uses that
/// the instance's patch does not (`new_kinds`, absent when none) and says the plugin must be a build that knows them.
#[test]
fn apply_names_the_kinds_the_instance_does_not_use_yet() {
    let s = Scratch::new("rpp_new_kinds");
    let p = project(&s, "roundtrip-clap.rpp");
    let fp = rpp::instances(&std::fs::read_to_string(&p).unwrap()).unwrap()[0].fingerprint();
    // The same kinds as the instance's patch (init's osc, svf and adsr): no note, no field.
    let same = candidate(&s);
    let o = run(&["rpp", "apply", &p, &same, "--fingerprint", &fp]);
    let v = json(&o);
    assert_eq!(o.code, 0, "{v}");
    assert_eq!(v.get("new_kinds"), None, "{v}");
    assert!(
        !v["notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n.as_str().unwrap().contains("knows")),
        "{v}"
    );
    // A wavetable oscillator and a chorus: the instance's patch has neither.
    let more = s.new_patch("init", "more.patch.json");
    let o = run(&[
        "apply",
        &more,
        "--ops",
        r#"[{"add":"wt","id":"wt1"},{"add":"chorus","id":"chorus1"}]"#,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let o = run(&[
        "rpp",
        "apply",
        &p,
        &more,
        "--fingerprint",
        &fp,
        "--out",
        &s.path("more.rpp"),
    ]);
    let v = json(&o);
    assert_eq!(o.code, 0, "{v}");
    assert_eq!(v["new_kinds"], serde_json::json!(["chorus", "wt"]), "{v}");
    assert!(
        v["notes"].as_array().unwrap().iter().any(|n| {
            let n = n.as_str().unwrap();
            n.contains("chorus, wt") && n.contains("build that knows them")
        }),
        "{v}"
    );
}

/// Lane FXA (F3 on the real format): REAPER 7.82's own saves of enth moved into an FX container
/// (`tests/data/reaper-7.82-container-{clap,vst3}.rpp`, made by the `patch-exchange` scenario's `container` phase: enth's
/// macro 2 mapped onto the container with an envelope there, then an envelope made on enth's macro 1 inside). The
/// reader gives the instance its own `FXID` and only its own envelopes, which here are none: REAPER keeps no envelope
/// inside a container. It maps the inner parameter to a container parameter, with a line
/// `CONTAINER_PARM <id> <child> <param>:<ident>` in the container's block, and puts the envelope on the container,
/// after the container's `FXID` in the outer chain, named `<container param>:<id>`. So both envelopes drive enth (its macro 2 and macro 1) while the
/// file gives it none, and its fingerprint here counts neither as driven (the live scripts do): `apply`, `automate` and
/// `audition` keep refusing it.
#[test]
fn reaper_keeps_the_envelopes_of_an_instance_in_a_container_on_the_container() {
    for (file, own, container) in [
        (
            "reaper-7.82-container-clap.rpp",
            "{D1045CA4-523B-FD50-91C9-1A665839E98F}",
            "{71143859-5D04-6897-F10B-4D0CB605CF25}",
        ),
        (
            "reaper-7.82-container-vst3.rpp",
            "{561AD46F-D88A-8264-BEF2-FF095B55E2CA}",
            "{7D9ACDE9-4093-B83B-D156-07943AEBA86F}",
        ),
    ] {
        let path = format!("{}/tests/data/{file}", env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(&path).unwrap();
        let insts = rpp::instances(&text).unwrap();
        assert_eq!(insts.len(), 1, "{file}");
        let i = &insts[0];
        assert_eq!(i.fx_guid.as_deref(), Some(own), "{file}: its own FXID");
        assert_eq!(
            i.container,
            [0],
            "{file}: inside the container that is FX 0"
        );
        assert_eq!(
            (i.chain, i.track_index, i.fx_index),
            ("track", 1, 0),
            "{file}"
        );
        assert_eq!(i.envelopes, Vec::<String>::new(), "{file}: none of its own");
        assert_eq!(i.driven, Vec::<usize>::new(), "{file}");
        let ls: Vec<&str> = text.split_inclusive('\n').collect();
        assert!(ls[i.fxid_line().unwrap()].contains(own), "{file}");
        // What REAPER wrote instead: the mappings inside the container's block (macro 2 = parameter 1, macro 1 =
        // parameter 0 of its child 0), and both envelopes on the container, after the container's FXID.
        let at = |needle: &str| {
            ls.iter()
                .position(|l| l.contains(needle))
                .unwrap_or_else(|| panic!("{file}: no {needle}"))
        };
        let (fxid, map1, map2) = (
            i.fxid_line().unwrap(),
            at("CONTAINER_PARM 1 0 1:825615487"),
            at("CONTAINER_PARM 2 0 0:825615486"),
        );
        let (outer, env_m2, env_m1) = (
            at(&format!("FXID {container}")),
            at("<PARMENV 0:1 0 1 0.5 \"enth: Macro 2 / Container\""),
            at("<PARMENV 1:2 0 1 0.5 \"enth: Macro 1 / Container\""),
        );
        assert!(
            fxid < map1 && map1 < map2 && map2 < outer && outer < env_m2 && env_m2 < env_m1,
            "{file}"
        );
        assert!(
            ls[map2 + 1].trim() == ">",
            "{file}: the mappings close the container's block"
        );
        // `rpp list` says so too, and writing stays refused.
        let l = json(&run(&["rpp", "list", &path]));
        assert_eq!(
            l["instances"][0]["container"],
            serde_json::json!([0]),
            "{file}: {l}"
        );
        let s = Scratch::new("rpp_container_real");
        let p = s.write("container.rpp", &text);
        let e: RppExportOut = ok(&["rpp", "export", &p]);
        let cand = candidate(&s);
        fails(
            &["rpp", "apply", &p, &cand, "--fingerprint", &e.fingerprint],
            3,
            "in_container",
        );
        assert_eq!(std::fs::read_to_string(&p).unwrap(), text, "{file}");
    }
}

/// Lane BND (ADR-0009 B): `apply` is a deliberate load, so the instance takes the pitch-bend range the candidate
/// proposes (the `midi` object of its own state, as the plugin saves it), with a note; a candidate that proposes none
/// leaves it; proposing the default takes the object away again; `audition`'s writer (`write_patch`) never moves it.
#[test]
fn apply_gives_the_instance_the_bend_range_the_patch_proposes() {
    let s = Scratch::new("rpp_apply_bend_range");
    let plain = candidate(&s);
    let proposing = |file: &str, ops: &str| {
        let p = s.path(file);
        std::fs::copy(&plain, &p).unwrap();
        let o = run(&["apply", &p, "--ops", ops]);
        assert_eq!(o.code, 0, "{}", o.stdout);
        p
    };
    let cand = proposing("twelve.patch.json", r#"{"bend_range": 12}"#);
    let two = proposing("two.patch.json", r#"{"bend_range": 2}"#);
    for file in ["roundtrip-clap.rpp", "roundtrip-vst3.rpp"] {
        let p = project(&s, file);
        let original = std::fs::read_to_string(&p).unwrap();
        let before = &rpp::instances(&original).unwrap()[0];
        assert!(before.midi.is_default(), "{file}: the fixture plays at +-2");
        let a: RppApplyOut = ok(&[
            "rpp",
            "apply",
            &p,
            &cand,
            "--fingerprint",
            &before.fingerprint(),
        ]);
        assert!(a.verified && a.changed, "{file}");
        let copy = std::fs::read_to_string(&a.out).unwrap();
        let inst = &rpp::instances(&copy).unwrap()[0];
        assert_eq!(inst.midi.bend_range, 12, "{file}: the instance took it");
        assert!(inst.patch.contains(r#""bend_range":12"#), "{file}");
        assert_eq!(
            a.instance.midi.as_ref().map(|m| m.bend_range),
            Some(12),
            "{file}"
        );
        assert!(
            a.notes
                .iter()
                .any(|n| n.contains("pitch-bend range is now +-12") && n.contains("it was +-2")),
            "{file}: {:?}",
            a.notes
        );
        // Only the state lines changed.
        let (old, new) = (lines(&original), lines(&copy));
        let first = a.lines.first - 1;
        assert_eq!(old[..first], new[..first]);
        assert_eq!(old[first + a.lines.before..], new[first + a.lines.after..]);
        // A candidate that proposes none leaves the range; one that proposes 2 takes the object away again.
        let b: RppApplyOut = ok(&[
            "rpp",
            "apply",
            &a.out,
            &plain,
            "--fingerprint",
            &a.fingerprint,
            "--out",
            &s.path("b.rpp"),
        ]);
        let kept = &rpp::instances(&std::fs::read_to_string(&b.out).unwrap()).unwrap()[0];
        assert_eq!(kept.midi.bend_range, 12, "{file}");
        assert!(
            !b.notes.iter().any(|n| n.contains("pitch-bend")),
            "{:?}",
            b.notes
        );
        let c: RppApplyOut = ok(&[
            "rpp",
            "apply",
            &b.out,
            &two,
            "--fingerprint",
            &b.fingerprint,
            "--out",
            &s.path("c.rpp"),
        ]);
        let back = &rpp::instances(&std::fs::read_to_string(&c.out).unwrap()).unwrap()[0];
        assert!(back.midi.is_default(), "{file}: {:?}", back.midi);
        assert!(c.instance.midi.is_none(), "{file}");
        // `write_patch` writes the patch alone (`enth rpp audition` gives a candidate its range through
        // `write_patch_with_range`, as apply does: `tests/rpp_audition.rs`).
        let auditioned = rpp::write_patch(&original, before, &inst.patch).unwrap();
        assert!(rpp::instances(&auditioned).unwrap()[0].midi.is_default());
        for f in ["b.rpp", "c.rpp"] {
            std::fs::remove_file(s.path(f)).unwrap();
        }
    }
}
