//! `enth journal` (lane JRN, 2026-12-15): an optional, local, append-only record of listening decisions. Checked: an
//! entry added by hand and from both kinds of manifest (the fingerprints are the ones `enth rpp` and the receipt
//! define), `list` and its filters, `find` by fingerprint and by overlapping passage, a damaged or torn line, `forget`
//! (appends, never rewrites), files that went missing or changed, two writers at once, the errors, and the output
//! shapes. The time is always given (`--at`), so the output is the same every run.
#![allow(
    clippy::disallowed_methods,
    reason = "tests read and write the journal and scratch files"
)]

mod common;

use common::{Scratch, json, record, run};
use enth_cli::Output;
use enth_cli::schema::{
    JournalAddOut, JournalEntry, JournalForgetOut, JournalListOut, JournalShowOut, RppAuditionOut,
};
use insta::assert_snapshot;
use serde_json::Value;

const T1: &str = "2026-12-15T09:00:00Z";
const T2: &str = "2026-12-15T10:00:00Z";
const T3: &str = "2026-12-15T11:00:00Z";

/// A patch file (the init template with one edit), and a fake clip of fixed bytes.
fn patch(s: &Scratch, name: &str, semi: i32) -> String {
    let p = s.new_patch("init", name);
    let o = run(&["apply", &p, "--set", &format!("osc1.semi={semi}")]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    p
}

fn clip(s: &Scratch, name: &str, text: &str) -> String {
    s.write(name, text)
}

fn fingerprint_of(p: &str) -> String {
    let loaded = enth_patch::file::load(&std::fs::read_to_string(p).unwrap()).unwrap();
    enth_cli::rpp::fingerprint(&loaded.patch.to_json(), &[])
}

/// Snapshot settings with the scratch folder, the patch fingerprints and the ids masked: the first two follow the
/// engine version stamped into a template, the ids are hashes of the fingerprints.
fn masked(s: &Scratch) -> insta::Settings {
    let mut set = s.settings();
    set.add_filter(r"fp2:[0-9a-f]{16}", "fp2:<fp>");
    set.add_filter(r"j-[0-9a-f]{10}", "j-<id>");
    set
}

fn ok(o: &Output) -> Value {
    assert_eq!(o.code, 0, "{}\n{}", o.stdout, o.stderr);
    json(o)
}

/// A typed round trip for an output that prints exactly.
fn typed<T: serde::de::DeserializeOwned + serde::Serialize>(o: &Output) -> T {
    let v = ok(o);
    let t: T = serde_json::from_value(v.clone())
        .unwrap_or_else(|e| panic!("does not match its type: {e}\n{}", o.stdout));
    assert_eq!(
        enth_cli::out::to_exact_value(&t),
        v,
        "round trip changed it"
    );
    t
}

fn add(s: &Scratch, extra: &[&str]) -> Output {
    let j = s.path("enth-journal.jsonl");
    let mut a = vec!["journal", "--journal", &j, "add"];
    a.extend_from_slice(extra);
    run(&a)
}

fn list(s: &Scratch, extra: &[&str]) -> JournalListOut {
    let j = s.path("enth-journal.jsonl");
    let mut a = vec!["journal", "--journal", &j, "list"];
    a.extend_from_slice(extra);
    typed(&run(&a))
}

fn lines(s: &Scratch) -> Vec<String> {
    std::fs::read_to_string(s.path("enth-journal.jsonl"))
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn an_entry_by_hand_takes_its_fingerprints_from_the_files() {
    let s = Scratch::new("journal_hand");
    let v2 = patch(&s, "v2.patch.json", 7);
    let v1 = patch(&s, "v1.patch.json", 0);
    let w2 = clip(&s, "v2.wav", "second take");
    let w1 = clip(&s, "v1.wav", "first take");
    let perf = s.write(
        "perf.json",
        r#"{"schema":"enth.perf/1","notes":[{"note":"A3","off_s":1}],"dur_s":2}"#,
    );
    let o = add(
        &s,
        &[
            "--prefer",
            &format!("{v2},{w2}"),
            "--reject",
            &format!("{v1},{w1}"),
            "--reason",
            "more edge in the gap, less under the singer",
            "--tag",
            "gap,Edge",
            "--tag",
            "vocal",
            "--file",
            &s.path("take.wav"),
            "--start",
            "2:42",
            "--len",
            "4s",
            "--performance",
            &perf,
            "--at",
            T1,
        ],
    );
    // The excerpt file does not exist: a passage is only named, never read.
    let a: JournalAddOut = typed(&o);
    let e = &a.entry;
    assert_eq!(e.schema, "enth.journal-entry/2");
    assert_eq!(e.tags, ["edge", "gap", "vocal"]);
    assert_eq!(e.preferred.label, "v2");
    assert_eq!(
        e.preferred.patch.as_ref().unwrap().fingerprint.as_deref(),
        Some(fingerprint_of(&v2).as_str()),
        "the patch fingerprint is enth rpp's definition over the patch text"
    );
    assert!(
        e.preferred
            .patch
            .as_ref()
            .unwrap()
            .fingerprint
            .as_ref()
            .unwrap()
            .starts_with("fp2:")
    );
    assert_eq!(
        e.preferred.patch.as_ref().unwrap().file.as_deref(),
        Some("v2.patch.json")
    );
    assert_eq!(e.preferred.clips[0].file, "v2.wav");
    assert_eq!(
        e.preferred.clips[0].hash.as_deref(),
        Some(format!("fnv1a64:{}", fnv_hex(b"second take")).as_str())
    );
    assert_eq!(e.rejected.len(), 1);
    let x = e.excerpt.as_ref().unwrap();
    assert_eq!((x.start_s, x.length_s), (162.0, Some(4.0)));
    let p = e.performance.as_ref().unwrap();
    assert_eq!(p.from, "perf");
    assert!(p.fingerprint.starts_with("fnv1a64:"));
    // One line was written, and it is the entry.
    let l = lines(&s);
    assert_eq!(l.len(), 1);
    let on_disk: JournalEntry = serde_json::from_str(&l[0]).unwrap();
    assert_eq!(&on_disk, e);
    assert!(e.id.starts_with("j-") && e.id.len() == 12, "{}", e.id);
    masked(&s).bind(|| {
        assert_snapshot!("journal_add_by_hand", record(&s, &o, false));
    });
}

/// FNV-1a 64 of bytes, as 16 hex digits (the test's own copy of the definition).
fn fnv_hex(b: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &x in b {
        h ^= u64::from(x);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

#[test]
fn an_entry_is_filled_from_an_audition_manifest() {
    let s = Scratch::new("journal_audition");
    let pluck = s.new_patch("pluck_1osc", "pluck.patch.json");
    let pad = s.new_patch("pad_2osc", "pad.patch.json");
    let reference = {
        let p = s.new_patch("init", "ref.patch.json");
        let w = s.path("ref.wav");
        let o = run(&[
            "render", &p, "--note", "A3", "--hold", "0.3s", "--dur", "1s", "--out", &w,
        ]);
        assert_eq!(o.code, 0, "{}", o.stdout);
        w
    };
    let dir = s.path("clips");
    let o = run(&[
        "audition",
        &pluck,
        &pad,
        &reference,
        "--note",
        "A2",
        "--dur",
        "1s",
        "--signals",
        "synth,synth,reference",
        "--out",
        &dir,
    ]);
    assert_eq!(o.code, 0, "{}\n{}", o.stdout, o.stderr);
    let o = add(
        &s,
        &[
            "--from",
            &dir,
            "--prefer",
            "B: pad.patch.json",
            "--reason",
            "the pad is warmer",
            "--at",
            T1,
        ],
    );
    let a: JournalAddOut = typed(&o);
    let e = &a.entry;
    assert_eq!(e.source.as_ref().unwrap().schema, "enth.audition/2");
    assert_eq!(e.preferred.label, "B: pad.patch.json");
    assert_eq!(
        e.preferred.patch.as_ref().unwrap().fingerprint.as_deref(),
        Some(fingerprint_of(&pad).as_str())
    );
    // The reference is the target, not an alternative: only the pluck is rejected.
    let rejected: Vec<&str> = e.rejected.iter().map(|t| t.label.as_str()).collect();
    assert_eq!(rejected, ["A: pluck.patch.json"]);
    assert!(
        a.notes.iter().any(|n| n.contains("reference")),
        "{:?}",
        a.notes
    );
    // The clip's hash is of the file the audition wrote.
    let clip_file = e.preferred.clips[0].file.clone();
    assert!(clip_file.starts_with("clips"), "{clip_file}");
    let bytes = std::fs::read(s.path(&clip_file)).unwrap();
    assert_eq!(
        e.preferred.clips[0].hash.as_deref(),
        Some(format!("fnv1a64:{}", fnv_hex(&bytes)).as_str())
    );
    // The performance fingerprint comes from the clip's performance; the passage from the reference clip.
    assert_eq!(e.performance.as_ref().unwrap().from, "manifest");
    let x = e.excerpt.as_ref().unwrap();
    assert_eq!(x.file.as_deref(), Some("ref.wav"));
    assert_eq!(x.length_s, Some(1.0));
    // Asking by a label the manifest does not have says which it has.
    let bad = add(
        &s,
        &[
            "--from", &dir, "--prefer", "pad", "--reason", "x", "--at", T1,
        ],
    );
    assert_eq!(bad.code, 3);
    let v = json(&bad);
    assert_eq!(v["error"], "unknown_label");
    assert!(v["known"].as_array().unwrap().len() >= 3, "{v}");
    // A rejected label named by hand replaces the default.
    let o = add(
        &s,
        &[
            "--from",
            &dir,
            "--prefer",
            "A: pluck.patch.json",
            "--reject",
            "B: pad.patch.json",
            "--reason",
            "the pluck is tighter",
            "--at",
            T2,
        ],
    );
    let a2: JournalAddOut = typed(&o);
    assert_eq!(a2.entry.rejected.len(), 1);
    assert_eq!(a2.entry.rejected[0].label, "B: pad.patch.json");
}

// ---- a REAPER passage ---------------------------------------------------------------------------------------------

#[cfg(unix)]
fn project(s: &Scratch) -> String {
    let to = s.path("song/starter.rpp");
    std::fs::create_dir_all(s.path("song")).unwrap();
    std::fs::copy(
        format!(
            "{}/../../xtask/src/preset/starter-clap-saved.rpp",
            env!("CARGO_MANIFEST_DIR")
        ),
        &to,
    )
    .unwrap();
    to
}

fn stand_in(wav: &str) -> String {
    format!(
        r#"d=$(sed -n 's/^ *RENDER_FILE "\(.*\)"\r*$/\1/p' {{project}}) && cp {{project}} "$d/copy.rpp" && cp '{wav}' "$d/render.wav""#
    )
}

#[cfg(unix)]
#[test]
fn an_entry_is_filled_from_an_rpp_audition_manifest() {
    let s = Scratch::new("journal_rpp");
    let song = project(&s);
    let init = s.new_patch("init", "init.patch.json");
    let fake = s.path("fake.wav");
    let o = run(&[
        "render",
        &init,
        "--perf",
        "note=A3,hold=4s,dur=6s",
        "--out",
        &fake,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let cand = patch(&s, "bright.patch.json", 7);
    let out = s.path("song/clips");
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
        &stand_in(&fake),
        "--out",
        &out,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let r: RppAuditionOut = serde_json::from_value(json(&o)).unwrap();
    // No --journal: it goes beside the project the manifest names.
    let o = run(&[
        "journal",
        "add",
        "--from",
        &out,
        "--prefer",
        "bright",
        "--reason",
        "brighter, the fifth rings",
        "--tag",
        "reaper",
        "--at",
        T1,
    ]);
    let a: JournalAddOut = typed(&o);
    assert!(
        a.journal.ends_with("song/enth-journal.jsonl"),
        "{}",
        a.journal
    );
    let e = &a.entry;
    assert_eq!(e.source.as_ref().unwrap().schema, "enth.rpp-audition/4");
    // Lane ENV: a record from before (`enth.rpp-audition/2`: no `played`, no `time0_s`) still fills an entry.
    let mut old: serde_json::Value = serde_json::from_slice(
        &std::fs::read(std::path::Path::new(&out).join("rpp-audition.json")).unwrap(),
    )
    .unwrap();
    old["schema"] = "enth.rpp-audition/2".into();
    old.as_object_mut().unwrap().remove("played");
    old.as_object_mut().unwrap().remove("time0_s");
    let old_record = s.write("old-rpp-audition.json", &old.to_string());
    let o = run(&[
        "journal",
        "add",
        "--from",
        &old_record,
        "--prefer",
        "bright",
        "--reason",
        "the same, from an older record",
        "--journal",
        &s.path("old.jsonl"),
        "--at",
        T1,
    ]);
    let old_add: JournalAddOut = typed(&o);
    assert_eq!(
        old_add.entry.source.as_ref().unwrap().schema,
        "enth.rpp-audition/2"
    );
    let bright = r.patches.iter().find(|p| p.label == "bright").unwrap();
    assert_eq!(
        e.preferred.patch.as_ref().unwrap().fingerprint.as_deref(),
        Some(bright.fingerprint.as_str()),
        "the manifest's own fingerprint"
    );
    assert_eq!(e.rejected.len(), 1);
    assert_eq!(e.rejected[0].label, "baseline");
    assert_eq!(
        e.rejected[0].patch.as_ref().unwrap().file,
        None,
        "the project's own patch has no file"
    );
    assert_ne!(e.preferred.clips.len(), 0);
    assert!(e.preferred.clips.iter().all(|c| c.hash.is_some()));
    let x = e.excerpt.as_ref().unwrap();
    assert_eq!(
        x.project.as_deref(),
        Some("starter.rpp"),
        "recorded relative to the journal's folder"
    );
    assert_eq!(x.start_s, 1.5);
    assert_eq!(x.length_s, Some(2.5));
    assert!(e.performance.is_none(), "the audition had no performance");
    // Lookup by passage: the same project, an overlapping window.
    let jr = s.path("song/enth-journal.jsonl");
    let found: JournalListOut = typed(&run(&[
        "journal",
        "--journal",
        &jr,
        "find",
        "--project",
        &song,
        "--start",
        "3",
        "--len",
        "5",
    ]));
    assert_eq!(found.matched, 1, "{found:?}");
    assert_eq!(found.entries[0].why, ["excerpt overlaps 1 s"]);
    let none: JournalListOut = typed(&run(&[
        "journal",
        "--journal",
        &jr,
        "find",
        "--project",
        &song,
        "--start",
        "10",
        "--len",
        "2",
    ]));
    assert_eq!(none.matched, 0);
}

// ---- list and find --------------------------------------------------------------------------------------------------

/// Three entries: v1 over v0, v2 over v1 (the same passage, an hour later), and something else.
fn three(s: &Scratch) -> (String, String, String) {
    let v0 = patch(s, "v0.patch.json", 0);
    let v1 = patch(s, "v1.patch.json", 5);
    let v2 = patch(s, "v2.patch.json", 7);
    let song = s.path("song.wav");
    let common = ["--file", song.as_str(), "--start", "10", "--len", "4"];
    for (args, at) in [
        (
            vec![
                "--prefer",
                &v1[..],
                "--reject",
                &v0[..],
                "--reason",
                "Warmer low end",
                "--tag",
                "warm",
            ],
            T1,
        ),
        (
            vec![
                "--prefer",
                &v2[..],
                "--reject",
                &v1[..],
                "--reason",
                "more edge in the gap",
                "--tag",
                "edge,warm",
            ],
            T2,
        ),
    ] {
        let mut a = args;
        a.extend(common);
        a.extend(["--at", at]);
        assert_eq!(add(s, &a).code, 0);
    }
    let other = patch(s, "other.patch.json", -12);
    let o = add(
        s,
        &[
            "--prefer",
            &other,
            "--reason",
            "a sub for the intro",
            "--tag",
            "intro",
            "--file",
            &s.path("intro.wav"),
            "--start",
            "0",
            "--len",
            "8",
            "--at",
            T3,
        ],
    );
    assert_eq!(o.code, 0, "{}", o.stdout);
    (v0, v1, v2)
}

#[test]
fn list_is_newest_first_with_filters() {
    let s = Scratch::new("journal_list");
    let (_v0, v1, v2) = three(&s);
    let all = list(&s, &[]);
    assert_eq!((all.total, all.matched, all.withdrawn), (3, 3, 0));
    let at: Vec<&str> = all.entries.iter().map(|r| r.at.as_str()).collect();
    assert_eq!(at, [T3, T2, T1]);
    assert!(
        all.entries.iter().all(|r| r.entry.is_none()),
        "compact by default"
    );
    assert_eq!(all.entries[1].preferred, "v2");
    assert_eq!(all.entries[1].rejected, ["v1"]);
    assert_eq!(all.entries[1].excerpt.as_deref(), Some("song.wav @10s +4s"));
    // Tags: all of those given.
    assert_eq!(list(&s, &["--tag", "warm"]).matched, 2);
    assert_eq!(list(&s, &["--tag", "warm", "--tag", "edge"]).matched, 1);
    // The reason: any case.
    assert_eq!(list(&s, &["--text", "WARMER"]).entries[0].preferred, "v1");
    // A patch, whole or by its first digits, whichever role it had.
    let fp1 = fingerprint_of(&v1);
    let by_fp = list(&s, &["--patch", &fp1]);
    assert_eq!(by_fp.matched, 2, "v1 was preferred once and rejected once");
    assert_eq!(list(&s, &["--patch", &fp1[..12]]).matched, 2);
    assert_eq!(list(&s, &["--patch", &v2]).matched, 1, "a file works too");
    // A file: the passage's.
    assert_eq!(list(&s, &["--file", &s.path("song.wav")]).matched, 2);
    // The limit, and the whole entry.
    let one = list(&s, &["--limit", "1", "--full"]);
    assert_eq!((one.matched, one.entries.len()), (3, 1));
    assert_eq!(one.entries[0].entry.as_ref().unwrap().id, one.entries[0].id);
    masked(&s).bind(|| {
        let j = s.path("enth-journal.jsonl");
        let o = run(&["journal", "--journal", &j, "list", "--tag", "edge"]);
        assert_snapshot!("journal_list", record(&s, &o, false));
    });
    // A terminal gets a table.
    let j = s.path("enth-journal.jsonl");
    let t = run(&["journal", "--journal", &j, "list", "--format", "table"]);
    assert_eq!(t.code, 0, "{}", t.stdout);
    assert!(t.stdout.contains("more edge in the gap"), "{}", t.stdout);
}

#[test]
fn find_answers_what_was_decided_about_this_before() {
    let s = Scratch::new("journal_find");
    let (v0, v1, v2) = three(&s);
    let j = s.path("enth-journal.jsonl");
    let find = |extra: &[&str]| -> JournalListOut {
        let mut a = vec!["journal", "--journal", &j, "find"];
        a.extend_from_slice(extra);
        typed(&run(&a))
    };
    // By fingerprint: v1 won once and lost once, newest first, each with its role.
    let f = find(&["--patch", &fingerprint_of(&v1)]);
    let why: Vec<(&str, &Vec<String>)> =
        f.entries.iter().map(|r| (r.at.as_str(), &r.why)).collect();
    assert_eq!(why.len(), 2);
    assert_eq!(why[0], (T2, &vec!["patch rejected: v1".to_owned()]));
    assert_eq!(why[1], (T1, &vec!["patch preferred: v1".to_owned()]));
    assert_eq!(find(&["--patch", &v0]).matched, 1);
    assert_eq!(
        find(&["--patch", &fingerprint_of(&v2)]).entries[0].why,
        ["patch preferred: v2"]
    );
    // By passage: overlap, in seconds; the edges touch; a gap does not.
    let song = s.path("song.wav");
    let f = find(&["--file", &song, "--start", "12", "--len", "10"]);
    assert_eq!(f.matched, 2);
    assert_eq!(f.entries[0].why, ["excerpt overlaps 2 s"]);
    assert_eq!(
        find(&["--file", &song, "--start", "14"]).matched,
        2,
        "a point at the passage's edge"
    );
    assert_eq!(find(&["--file", &song, "--start", "14.5"]).matched, 0);
    assert_eq!(
        find(&["--file", &song]).matched,
        2,
        "no window: the whole file"
    );
    // Withdrawn entries are not found.
    let id = &f.entries[0].id;
    assert_eq!(
        run(&["journal", "--journal", &j, "forget", id, "--at", T3]).code,
        0
    );
    assert_eq!(find(&["--file", &song]).matched, 1);
    // Asking for nothing is an error, and so is a window without a place.
    let o = run(&["journal", "--journal", &j, "find"]);
    assert_eq!(
        (o.code, json(&o)["error"].as_str().unwrap().to_owned()),
        (2, "nothing_to_find".to_owned())
    );
    let o = run(&[
        "journal",
        "--journal",
        &j,
        "find",
        "--patch",
        &v0,
        "--start",
        "3",
    ]);
    assert_eq!(json(&o)["error"], "bad_excerpt");
}

// ---- a damaged line, forget, missing files, two writers ----------------------------------------------------------------

#[test]
fn a_damaged_or_torn_line_is_reported_and_skipped() {
    let s = Scratch::new("journal_damaged");
    three(&s);
    let path = s.path("enth-journal.jsonl");
    let good = std::fs::read_to_string(&path).unwrap();
    let mut text = good.clone();
    text.push_str("this is not json\n");
    text.push_str("{\"schema\":\"enth.journal-entry/3\",\"id\":\"j-0\"}\n");
    text.push('\n');
    text.push_str("{\"schema\":\"enth.journal-entry/1\",\"id\":\"j-torn"); // no newline: a writer died here
    std::fs::write(&path, text).unwrap();
    let l = list(&s, &[]);
    assert_eq!(l.total, 3, "the good entries are still there");
    let at: Vec<(usize, &str)> = l.damaged.iter().map(|d| (d.line, d.why.as_str())).collect();
    assert_eq!(at.len(), 3, "{at:?}");
    assert_eq!(at[0].0, 4);
    assert!(at[0].1.starts_with("not JSON"), "{at:?}");
    assert_eq!(at[1].0, 5);
    assert!(at[1].1.contains("enth.journal-entry/3"), "{at:?}");
    assert_eq!(at[2].0, 7);
    let o = run(&["journal", "--journal", &path, "list"]);
    assert!(o.stderr.contains("line 4 skipped"), "{}", o.stderr);
    // The next entry starts a line of its own, after the torn one.
    let v = patch(&s, "later.patch.json", 3);
    assert_eq!(
        add(
            &s,
            &["--prefer", &v, "--reason", "after the tear", "--at", T3]
        )
        .code,
        0
    );
    let l = list(&s, &[]);
    assert_eq!(l.total, 4);
    assert_eq!(
        l.damaged.len(),
        3,
        "the torn line stays reported, apart from the new entry"
    );
    // Show reports them too.
    let id = &l.entries[0].id;
    let sh: JournalShowOut = typed(&run(&["journal", "--journal", &path, "show", id]));
    assert_eq!(sh.damaged.len(), 3);
}

#[test]
fn forget_appends_a_withdrawal_and_rewrites_nothing() {
    let s = Scratch::new("journal_forget");
    three(&s);
    let before = std::fs::read(s.path("enth-journal.jsonl")).unwrap();
    let all = list(&s, &[]);
    let id = all.entries[1].id.clone();
    let j = s.path("enth-journal.jsonl");
    // A unique start of an id is enough.
    let o = run(&[
        "journal",
        "--journal",
        &j,
        "forget",
        &id[..6],
        "--reason",
        "I was tired",
        "--at",
        "2026-12-16T08:00:00Z",
    ]);
    let f: JournalForgetOut = typed(&o);
    assert_eq!(f.withdraw.id, id);
    assert_eq!(f.withdraw.reason.as_deref(), Some("I was tired"));
    masked(&s).bind(|| assert_snapshot!("journal_forget", record(&s, &o, false)));
    let after = std::fs::read(&j).unwrap();
    assert!(
        after.starts_with(&before),
        "the old lines are byte for byte as they were"
    );
    assert_eq!(lines(&s).len(), 4);
    let l = list(&s, &[]);
    assert_eq!((l.total, l.withdrawn, l.matched), (2, 1, 2));
    assert!(l.entries.iter().all(|r| r.id != id));
    let l = list(&s, &["--withdrawn"]);
    assert_eq!(l.matched, 3);
    assert!(l.entries.iter().any(|r| r.id == id && r.withdrawn));
    // Show says so.
    let sh: JournalShowOut = typed(&run(&["journal", "--journal", &j, "show", &id]));
    assert_eq!(sh.withdrawn.unwrap().at, "2026-12-16T08:00:00Z");
    // Twice is an error and writes nothing.
    let o = run(&["journal", "--journal", &j, "forget", &id]);
    assert_eq!(
        (o.code, json(&o)["error"].as_str().unwrap().to_owned()),
        (2, "already_withdrawn".to_owned())
    );
    assert_eq!(lines(&s).len(), 4);
}

#[test]
fn files_that_went_missing_or_changed_are_shown_not_failed() {
    let s = Scratch::new("journal_missing");
    let v2 = patch(&s, "v2.patch.json", 7);
    let v1 = patch(&s, "v1.patch.json", 0);
    let w2 = clip(&s, "v2.wav", "second take");
    let w1 = clip(&s, "v1.wav", "first take");
    let o = add(
        &s,
        &[
            "--prefer",
            &format!("{v2},{w2}"),
            "--reject",
            &format!("{v1},{w1}"),
            "--reason",
            "r",
            "--at",
            T1,
        ],
    );
    let id = typed::<JournalAddOut>(&o).entry.id;
    let j = s.path("enth-journal.jsonl");
    let show = |s: &Scratch| -> JournalShowOut {
        typed(&run(&[
            "journal",
            "--journal",
            &s.path("enth-journal.jsonl"),
            "show",
            &id,
        ]))
    };
    let states = |sh: &JournalShowOut| -> Vec<(String, String)> {
        sh.files
            .iter()
            .map(|f| (f.role.clone(), f.state.clone()))
            .collect()
    };
    let sh = show(&s);
    assert!(sh.files.iter().all(|f| f.state == "ok"), "{:?}", sh.files);
    assert_eq!(sh.files.len(), 4);
    std::fs::remove_file(&w1).unwrap();
    std::fs::write(&w2, "another take").unwrap();
    std::fs::remove_file(&v1).unwrap();
    let sh = show(&s);
    let st = states(&sh);
    assert!(
        st.contains(&("preferred clip".to_owned(), "changed".to_owned())),
        "{st:?}"
    );
    assert!(
        st.contains(&("rejected: v1 clip".to_owned(), "missing".to_owned())),
        "{st:?}"
    );
    assert!(
        st.contains(&("rejected: v1 patch".to_owned(), "missing".to_owned())),
        "{st:?}"
    );
    assert!(
        st.contains(&("preferred patch".to_owned(), "ok".to_owned())),
        "{st:?}"
    );
    // The patch changed: another fingerprint.
    let o = run(&["apply", &v2, "--set", "osc1.semi=-7"]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let st = states(&show(&s));
    assert!(
        st.contains(&("preferred patch".to_owned(), "changed".to_owned())),
        "{st:?}"
    );
    // The listing does not touch the disk.
    assert_eq!(list(&s, &[]).total, 1);
    let _ = j;
}

#[test]
fn two_writers_do_not_interleave() {
    let s = Scratch::new("journal_writers");
    let v = patch(&s, "v.patch.json", 3);
    let j = s.path("enth-journal.jsonl");
    let threads: Vec<_> = (0..4)
        .map(|t| {
            let (v, j) = (v.clone(), j.clone());
            std::thread::spawn(move || {
                for i in 0..8 {
                    let reason = format!("writer {t} entry {i}: {}", "x".repeat(200 * (i + 1)));
                    let o = run(&[
                        "journal",
                        "--journal",
                        &j,
                        "add",
                        "--prefer",
                        &v,
                        "--reason",
                        &reason,
                        "--at",
                        T1,
                    ]);
                    assert_eq!(o.code, 0, "{}", o.stdout);
                }
            })
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
    let text = std::fs::read_to_string(&j).unwrap();
    assert_eq!(text.lines().count(), 32);
    for l in text.lines() {
        serde_json::from_str::<JournalEntry>(l).unwrap_or_else(|e| panic!("{e}: {l}"));
    }
    let l = list(&s, &["--limit", "100"]);
    assert_eq!((l.total, l.damaged.len()), (32, 0));
}

// ---- errors, shapes -------------------------------------------------------------------------------------------------

fn err(s: &Scratch, args: &[&str], exit: i32, code: &str) -> String {
    let o = run(args);
    assert_eq!(
        (o.code, json(&o)["error"].as_str().map(str::to_owned)),
        (exit, Some(code.to_owned())),
        "{}",
        o.stdout
    );
    record(s, &o, false)
}

#[test]
fn errors_say_what_to_do() {
    let s = Scratch::new("journal_errors");
    let v = patch(&s, "v.patch.json", 3);
    let j = s.path("enth-journal.jsonl");
    let jr = |rest: &[&str]| -> Vec<String> {
        let mut a = vec!["journal".to_owned(), "--journal".to_owned(), j.clone()];
        a.extend(rest.iter().map(|x| (*x).to_owned()));
        a
    };
    let go = |rest: &[&str], exit: i32, code: &str| {
        let a = jr(rest);
        let a: Vec<&str> = a.iter().map(String::as_str).collect();
        err(&s, &a, exit, code)
    };
    masked(&s).bind(|| {
        assert_snapshot!(
            "err_journal_no_choice",
            go(&["add", "--reason", "x"], 2, "no_choice")
        );
        assert_snapshot!(
            "err_journal_empty_reason",
            go(
                &["add", "--prefer", &v, "--reason", "  "],
                2,
                "empty_reason"
            )
        );
        assert_snapshot!(
            "err_journal_bad_tag",
            go(
                &["add", "--prefer", &v, "--reason", "x", "--tag", "Not Ok!"],
                2,
                "bad_tag"
            )
        );
        assert_snapshot!(
            "err_journal_bad_at",
            go(
                &["add", "--prefer", &v, "--reason", "x", "--at", "yesterday"],
                2,
                "bad_at"
            )
        );
        assert_snapshot!(
            "err_journal_same_take",
            go(
                &["add", "--prefer", &v, "--reject", &v, "--reason", "x"],
                2,
                "same_take"
            )
        );
        assert_snapshot!(
            "err_journal_bad_excerpt",
            go(
                &["add", "--prefer", &v, "--reason", "x", "--start", "3"],
                2,
                "bad_excerpt"
            )
        );
        assert_snapshot!(
            "err_journal_missing_journal",
            go(&["list"], 5, "file_not_found")
        );
        assert_snapshot!(
            "err_journal_missing_patch",
            go(
                &[
                    "add",
                    "--prefer",
                    &s.path("none.patch.json"),
                    "--reason",
                    "x"
                ],
                5,
                "file_not_found"
            )
        );
    });
    let o = add(&s, &["--prefer", &v, "--reason", "x", "--at", T1]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    masked(&s).bind(|| {
        assert_snapshot!(
            "err_journal_unknown_entry",
            go(&["show", "j-000000000"], 3, "unknown_entry")
        );
        assert_snapshot!(
            "err_journal_duplicate_entry",
            go(
                &["add", "--prefer", &v, "--reason", "x", "--at", T1],
                2,
                "duplicate_entry"
            )
        );
    });
}

// ---- one fingerprint per patch, in a project with automated macros (lane FIX) ----------------------------------------

/// Lane FIX (2026-12-15, lane DOC's finding 2): a patch has one fingerprint in an instance whose macros automation
/// drives, wherever it is taken: `rpp list` and `rpp export`, the capture's receipt, `rpp audition`'s record (the
/// baseline, and a candidate as `rpp apply` writes it), `rpp check`, the exchange record the live actions keep, and the
/// journal (`add` from that record, and `find`, `list` and `show` given the patch FILE). `enth rpp`'s definition leaves
/// the driven values out (REAPER puts the envelope's value at the edit cursor there); the journal recorded the
/// record's value and then looked the file up without its instance, so `find --patch FILE` missed. A patch file on
/// its own keeps its own `fp2:` (nothing driven), and an entry written before the fix (`enth.journal-entry/1`, no
/// `host_params`) is still found, through its manifest or, when that is gone, its project.
#[test]
fn one_fingerprint_for_a_patch_in_a_project_with_automated_macros() {
    let s = Scratch::new("journal_one_fingerprint");
    let data = format!("{}/tests/data", env!("CARGO_MANIFEST_DIR"));
    std::fs::create_dir_all(s.path("song")).unwrap();
    let song = s.path("song/song.rpp");
    std::fs::copy(format!("{data}/reaper-7.82-song.rpp"), &song).unwrap();
    let bass = "{2C06EA1E-404B-C1D3-54A6-B8951EEEE1AE}";
    let fp_plain = |p: &str| fingerprint_of(p);
    let fp_in = |p: &str, driven: &[usize]| {
        let loaded = enth_patch::file::load(&std::fs::read_to_string(p).unwrap()).unwrap();
        enth_cli::rpp::fingerprint(&loaded.patch.to_json(), driven)
    };

    // The instance: macros 1 and 2 driven by active envelopes.
    let l = ok(&run(&["rpp", "list", &song]));
    let inst = l["instances"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["fx_guid"] == bass)
        .unwrap()
        .clone();
    assert_eq!(inst["host_driven"], serde_json::json!(["macro1", "macro2"]));
    let fp_inst = inst["fingerprint"].as_str().unwrap().to_owned();
    // `rpp export`: the instance's fingerprint; the file it writes holds REAPER's values at the cursor, so the file
    // on its own has another.
    let exported = s.path("bass.patch.json");
    let x = ok(&run(&[
        "rpp", "export", &song, "--fx", bass, "--out", &exported,
    ]));
    assert_eq!(x["fingerprint"], fp_inst.as_str());
    assert_eq!(fp_in(&exported, &[0, 1]), fp_inst);
    assert_ne!(fp_plain(&exported), fp_inst);
    // The capture's receipt.
    let receipt = s.path("b.receipt.json");
    ok(&run(&[
        "perf",
        "from-reaper",
        &format!("{data}/reaper-7.82-song-bass.capture.json"),
        "--out",
        &s.path("b.perf.json"),
        "--receipt",
        &receipt,
    ]));
    let r: Value = serde_json::from_slice(&std::fs::read(&receipt).unwrap()).unwrap();
    assert_eq!(r["fingerprints"]["patch"], fp_inst.as_str());

    // A candidate, and the audition's record.
    let edge = s.path("edge.patch.json");
    ok(&run(&[
        "apply",
        &exported,
        "--set",
        "filter1.drive=2dB",
        "--out",
        &edge,
    ]));
    let fp_edge = fp_in(&edge, &[0, 1]);
    let fake = s.path("fake.wav");
    ok(&run(&[
        "render",
        &edge,
        "--perf",
        "note=A3,hold=4s,dur=6s",
        "--out",
        &fake,
    ]));
    let clips = s.path("song/clips");
    let o = run(&[
        "rpp",
        "audition",
        &song,
        &edge,
        "--labels",
        "edge",
        "--sources",
        "mix",
        "--performance",
        &receipt,
        "--reaper-command",
        &stand_in(&fake),
        "--out",
        &clips,
    ]);
    let a: RppAuditionOut = serde_json::from_value(ok(&o)).unwrap();
    let fp_of = |label: &str| {
        a.patches
            .iter()
            .find(|p| p.label == label)
            .unwrap()
            .fingerprint
            .clone()
    };
    assert_eq!(fp_of("baseline"), fp_inst);
    assert_eq!(fp_of("edge"), fp_edge);
    assert_eq!(
        a.performance.as_ref().unwrap().patch_fingerprint.as_deref(),
        Some(fp_inst.as_str())
    );
    // `rpp check`: the instance now.
    let c = ok(&run(&["rpp", "check", &clips]));
    assert_eq!(c["patch_now"]["fingerprint"], fp_inst.as_str());
    // `rpp apply` writes the candidate: the instance then has the fingerprint the record gave it, in the copy and in
    // the record the live apply action keeps.
    let applied = s.path("song/applied.rpp");
    let w = ok(&run(&[
        "rpp",
        "apply",
        &song,
        &edge,
        "--fx",
        bass,
        "--fingerprint",
        &fp_inst,
        "--out",
        &applied,
    ]));
    assert_eq!(w["fingerprint"], fp_edge.as_str());
    let c = ok(&run(&["rpp", "check", &clips, "--project", &applied]));
    assert_eq!(c["patch_now"]["fingerprint"], fp_edge.as_str());
    let xr = s.write(
        "x.exchange.json",
        &format!(
            r#"{{"schema":"enth.exchange/3","fingerprint":"{fp_edge}","fx_guid":"{bass}","format":"CLAP","track":"bass","fx_index":0,"host_params":[0,1],"event":"apply","at":"2026-12-15T00:00:00Z","applied":{{"wrote":"{fp_edge}","before":"{fp_inst}","exact":true,"forced":false}}}}"#
        ),
    );
    let c = ok(&run(&["rpp", "check", &clips, "--exchange", &xr]));
    assert_eq!(c["patch_now"]["applied"], "edge");

    // The journal: the record's fingerprints, and the parameters they leave out.
    let j = s.path("song/enth-journal.jsonl");
    let e = typed::<JournalAddOut>(&run(&[
        "journal",
        "--journal",
        &j,
        "add",
        "--from",
        &clips,
        "--prefer",
        "edge",
        "--reason",
        "more edge",
        "--at",
        T1,
    ]))
    .entry;
    let p = e.preferred.patch.as_ref().unwrap();
    assert_eq!(
        (p.fingerprint.as_deref(), p.host_params.as_slice()),
        (Some(fp_edge.as_str()), [0_usize, 1].as_slice())
    );
    let b = e.rejected[0].patch.as_ref().unwrap();
    assert_eq!(b.fingerprint.as_deref(), Some(fp_inst.as_str()));
    let find = |journal: &str, what: &str| -> Vec<Vec<String>> {
        typed::<JournalListOut>(&run(&[
            "journal",
            "--journal",
            journal,
            "find",
            "--patch",
            what,
        ]))
        .entries
        .into_iter()
        .map(|r| r.why)
        .collect()
    };
    assert_eq!(find(&j, &edge), [["patch preferred: edge"]]);
    assert_eq!(find(&j, &exported), [["patch rejected: baseline"]]);
    assert_eq!(find(&j, &fp_inst), [["patch rejected: baseline"]]);
    assert_eq!(find(&j, &fp_edge), [["patch preferred: edge"]]);
    let listed = typed::<JournalListOut>(&run(&[
        "journal",
        "--journal",
        &j,
        "list",
        "--patch",
        &edge,
    ]));
    assert_eq!(listed.matched, 1);
    let sh = typed::<JournalShowOut>(&run(&["journal", "--journal", &j, "show", &e.id]));
    let edge_state = sh
        .files
        .iter()
        .find(|f| f.role == "preferred patch")
        .map(|f| f.state.as_str());
    assert_eq!(edge_state, Some("ok"), "{:?}", sh.files);

    // The same file added by hand, outside any project: its own fingerprint, as before; `find` gives both entries.
    let by_hand = typed::<JournalAddOut>(&run(&[
        "journal",
        "--journal",
        &j,
        "add",
        "--prefer",
        &edge,
        "--reason",
        "alone",
        "--at",
        T2,
    ]))
    .entry;
    let p = by_hand.preferred.patch.as_ref().unwrap();
    assert_eq!(p.fingerprint.as_deref(), Some(fp_plain(&edge).as_str()));
    assert_eq!(p.host_params, Vec::<usize>::new());
    assert_eq!(find(&j, &edge).len(), 2);

    // An entry written before the fix: found through its manifest, then, with the manifest gone, its project.
    let mut old: Value = serde_json::to_value(&e).unwrap();
    old["schema"] = "enth.journal-entry/1".into();
    let m = old.as_object_mut().unwrap();
    m.get_mut("preferred").unwrap()["patch"]
        .as_object_mut()
        .unwrap()
        .remove("host_params");
    for t in m.get_mut("rejected").unwrap().as_array_mut().unwrap() {
        t["patch"].as_object_mut().unwrap().remove("host_params");
    }
    let oj = s.write("song/old.jsonl", &format!("{old}\n"));
    assert_eq!(find(&oj, &edge), [["patch preferred: edge"]]);
    std::fs::rename(
        std::path::Path::new(&clips).join("rpp-audition.json"),
        s.path("moved-rpp-audition.json"),
    )
    .unwrap();
    assert_eq!(find(&oj, &edge), [["patch preferred: edge"]]);
    assert_eq!(find(&oj, &exported), [["patch rejected: baseline"]]);
}

/// F10 (review 2, 2026-12-15): the journal (kept beside the song, which a musician zips or shares) stored absolute
/// paths, home folder included, for every file outside its own folder, while its doc said no field was personal.
/// Such paths are stored relative to the journal's folder now (`../work/v2.wav`); entries written before, with
/// absolute paths, are still found by `list`, `find` and `show`, and so are the new ones.
#[test]
fn paths_outside_the_journal_folder_are_stored_relative_and_old_absolute_ones_still_match() {
    let s = Scratch::new("journal_relative");
    let song = s.dir.join("song");
    let work = s.dir.join("work");
    std::fs::create_dir_all(&song).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let at = |d: &std::path::Path, f: &str| d.join(f).to_string_lossy().into_owned();
    let j = at(&song, "enth-journal.jsonl");
    let v2 = patch(&s, "v2.patch.json", 7);
    let v1 = patch(&s, "v1.patch.json", 0);
    std::fs::rename(&v2, work.join("v2.patch.json")).unwrap();
    std::fs::rename(&v1, work.join("v1.patch.json")).unwrap();
    let (v2, v1) = (at(&work, "v2.patch.json"), at(&work, "v1.patch.json"));
    let w2 = at(&work, "v2.wav");
    std::fs::write(&w2, "second take").unwrap();
    let take = at(&work, "take.wav");
    std::fs::write(&take, "the take").unwrap();
    let proj = at(&work, "other.rpp");
    std::fs::write(&proj, "a project").unwrap();
    let o = run(&[
        "journal",
        "--journal",
        &j,
        "add",
        "--prefer",
        &format!("{v2},{w2}"),
        "--reject",
        &v1,
        "--reason",
        "new",
        "--file",
        &take,
        "--start",
        "1",
        "--len",
        "2",
        "--at",
        T1,
    ]);
    let new: JournalAddOut = typed(&o);
    let o = run(&[
        "journal",
        "--journal",
        &j,
        "add",
        "--prefer",
        &v2,
        "--reason",
        "by project",
        "--project",
        &proj,
        "--at",
        T2,
    ]);
    let by_project: JournalAddOut = typed(&o);
    let text = std::fs::read_to_string(&j).unwrap();
    let root = s.dir.to_string_lossy().into_owned();
    assert!(
        !text.contains(&root),
        "an absolute path in the journal: {text}"
    );
    let e = &new.entry;
    assert_eq!(
        e.preferred.patch.as_ref().unwrap().file.as_deref(),
        Some("../work/v2.patch.json")
    );
    assert_eq!(e.preferred.clips[0].file, "../work/v2.wav");
    assert_eq!(
        e.excerpt.as_ref().unwrap().file.as_deref(),
        Some("../work/take.wav")
    );
    assert_eq!(
        by_project
            .entry
            .excerpt
            .as_ref()
            .unwrap()
            .project
            .as_deref(),
        Some("../work/other.rpp")
    );
    // An entry written before the fix: the same decision with the absolute paths it stored then.
    let mut old: Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
    let old_text = serde_json::to_string(&old)
        .unwrap()
        .replace("../work/", &format!("{}/", work.display()));
    old = serde_json::from_str(&old_text).unwrap();
    old["id"] = "j-00000000aa".into();
    old["reason"] = "old".into();
    old["at"] = T3.into();
    let mut old_project: Value = serde_json::from_str(text.lines().nth(1).unwrap()).unwrap();
    old_project["id"] = "j-00000000bb".into();
    old_project["reason"] = "old by project".into();
    old_project["excerpt"]["project"] = proj.clone().into();
    std::fs::write(
        &j,
        format!(
            "{text}{}\n{}\n",
            serde_json::to_string(&old).unwrap(),
            serde_json::to_string(&old_project).unwrap()
        ),
    )
    .unwrap();
    let reasons = |l: &JournalListOut| -> Vec<String> {
        let mut r: Vec<String> = l.entries.iter().map(|e| e.reason.clone()).collect();
        r.sort();
        r
    };
    let listed = |extra: &[&str]| -> JournalListOut {
        let mut a = vec!["journal", "--journal", &j, "list"];
        a.extend_from_slice(extra);
        typed(&run(&a))
    };
    let found = |extra: &[&str]| -> JournalListOut {
        let mut a = vec!["journal", "--journal", &j, "find"];
        a.extend_from_slice(extra);
        typed(&run(&a))
    };
    assert_eq!(reasons(&listed(&["--file", &take])), ["new", "old"]);
    assert_eq!(reasons(&listed(&["--file", &w2])), ["new", "old"]);
    assert_eq!(reasons(&listed(&["--file", &v1])), ["new", "old"]);
    assert_eq!(
        reasons(&listed(&["--project", &proj])),
        ["by project", "old by project"]
    );
    assert_eq!(
        reasons(&found(&["--project", &proj])),
        ["by project", "old by project"]
    );
    assert_eq!(
        reasons(&found(&["--file", &take, "--start", "1.5", "--len", "1"])),
        ["new", "old"]
    );
    assert_eq!(
        reasons(&listed(&["--patch", &v2])),
        ["by project", "new", "old", "old by project"]
    );
    // A path typed with `..` in it names the same file.
    let roundabout = format!("{}/../work/take.wav", song.display());
    assert_eq!(reasons(&listed(&["--file", &roundabout])), ["new", "old"]);
    // `show` finds every file of both, old and new.
    for id in [new.entry.id.as_str(), "j-00000000aa", "j-00000000bb"] {
        let sh: JournalShowOut = typed(&run(&["journal", "--journal", &j, "show", id]));
        assert_ne!(sh.files.len(), 0, "{id}: no files");
        assert!(
            sh.files.iter().all(|f| f.state == "ok"),
            "{id}: {:?}",
            sh.files
        );
    }
}
