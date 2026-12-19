//! The pitch-bend range a patch proposes (lane BND, ADR-0009 B) on the command line: `apply` sets and clears it with
//! `{"bend_range": 12}` and says what it means, `get` and `explain` print it, `diff` shows it, and `render` plays the
//! performance's range, never the patch's, with a warning when the two differ while the performance bends.
#![allow(
    clippy::disallowed_methods,
    reason = "tests read and write scratch files"
)]

mod common;

use common::{Scratch, json, round_trip, run};
use enth_cli::schema::{ApplyOut, DiffOut, ExplainOut, GetOut, RenderOut};

/// A patch (Init) that proposes `range`, through `enth apply`.
fn proposing(s: &Scratch, file: &str, range: &str) -> (String, ApplyOut) {
    let p = s.new_patch("init", file);
    let o = run(&[
        "apply",
        &p,
        "--ops",
        &format!(r#"{{"bend_range": {range}}}"#),
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    (p, round_trip::<ApplyOut>(&o))
}

#[test]
fn apply_sets_and_clears_it_and_says_what_it_means() {
    let s = Scratch::new("bend_range_apply");
    let (p, a) = proposing(&s, "p.patch.json", "12");
    assert_eq!(a.applied.len(), 1);
    let c = &a.applied[0];
    assert_eq!(
        (
            c.op.as_str(),
            c.target.as_str(),
            c.from.as_deref(),
            c.to.as_deref()
        ),
        ("bend_range", "bend_range", None, Some("12st"))
    );
    let means = c.means.as_deref().unwrap();
    assert!(
        means.contains("+-12 semitones") && means.contains("rpp apply"),
        "{means}"
    );
    let text = std::fs::read_to_string(&p).unwrap();
    assert!(
        text.contains(r#""bend_range": 12"#) || text.contains(r#""bend_range":12"#),
        "{text}"
    );
    // Text with a unit, and null.
    let o = run(&["apply", &p, "--ops", r#"[{"bend_range": "2oct"}]"#]);
    let a: ApplyOut = round_trip(&o);
    assert_eq!(a.applied[0].from.as_deref(), Some("12st"));
    assert_eq!(a.applied[0].to.as_deref(), Some("24st"));
    let o = run(&["apply", &p, "--ops", r#"{"bend_range": null}"#]);
    let a: ApplyOut = round_trip(&o);
    assert_eq!(a.applied[0].to, None);
    assert!(!std::fs::read_to_string(&p).unwrap().contains("bend_range"));
    // Out of range: a patch error with its path.
    let o = run(&["apply", &p, "--ops", r#"{"bend_range": 97}"#]);
    let v = json(&o);
    assert_eq!(
        (o.code, v["error"].as_str()),
        (3, Some("out_of_range")),
        "{}",
        o.stdout
    );
}

#[test]
fn get_and_explain_print_it() {
    let s = Scratch::new("bend_range_get");
    let (p, _) = proposing(&s, "p.patch.json", "12");
    let plain = s.new_patch("init", "plain.patch.json");
    let get = |args: &[&str]| {
        let mut a = vec!["get"];
        a.extend_from_slice(args);
        let o = run(&a);
        assert_eq!(o.code, 0, "{}", o.stdout);
        (round_trip::<GetOut>(&o), o.stderr)
    };
    assert_eq!(get(&[&p]).0.bend_range, Some(12), "the summary");
    assert_eq!(get(&[&p, "bend_range"]).0.bend_range, Some(12), "asked");
    assert_eq!(get(&[&p, "osc1.semi"]).0.bend_range, None, "not asked");
    assert_eq!(get(&[&plain]).0.bend_range, None);
    let (none, note) = get(&[&plain, "bend_range"]);
    assert_eq!(none.bend_range, None);
    assert!(note.contains("proposes no pitch-bend range"), "{note}");
    // explain: the voice, whole or a parameter, with the patch.
    for what in ["voice", "voice.glide"] {
        let o = run(&["explain", what, "--patch", &p]);
        assert_eq!(o.code, 0, "{}", o.stdout);
        let e: ExplainOut = round_trip(&o);
        assert_eq!(e.bend_range, Some(12), "{what}");
        assert!(
            e.text.contains("+-12 semitones (bend_range)"),
            "{what}: {}",
            e.text
        );
        let o = run(&["explain", what, "--patch", &plain]);
        let e: ExplainOut = round_trip(&o);
        assert_eq!(e.bend_range, None, "{what}");
        assert!(!e.text.contains("Pitch bend"), "{what}");
    }
    let o = run(&["explain", "osc1", "--patch", &p]);
    let e: ExplainOut = round_trip(&o);
    assert_eq!(e.bend_range, None, "only the voice");
}

#[test]
fn diff_shows_it_and_neither_hash_moves() {
    let s = Scratch::new("bend_range_diff");
    let (p, _) = proposing(&s, "p.patch.json", "12");
    let plain = s.new_patch("init", "plain.patch.json");
    let o = run(&["diff", &plain, &p]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let d: DiffOut = round_trip(&o);
    assert!(!d.same);
    assert_eq!(d.changes.len(), 1);
    assert_eq!(d.changes[0].op, "bend_range");
    assert_eq!(
        d.ops.as_ref().map(|o| serde_json::to_value(o).unwrap()),
        Some(serde_json::json!([{ "bend_range": 12 }]))
    );
    // A render of either has the same patch hash and the same samples.
    let render = |patch: &str, wav: &str| {
        let o = run(&["render", patch, "--out", &s.path(wav)]);
        assert_eq!(o.code, 0, "{}", o.stdout);
        let r: RenderOut = round_trip(&o);
        assert!(
            r.warnings.is_empty(),
            "no bend, no warning: {:?}",
            r.warnings
        );
        (r.patch_hash, std::fs::read(s.path(wav)).unwrap())
    };
    let (ha, wa) = render(&plain, "a.wav");
    let (hb, wb) = render(&p, "b.wav");
    assert_eq!(ha, hb);
    assert_eq!(wa, wb, "the same WAV, chunk and all");
}

#[test]
fn render_plays_the_performances_range_and_warns_when_the_patch_proposes_another() {
    let s = Scratch::new("bend_range_render");
    let (p, _) = proposing(&s, "p.patch.json", "12");
    let plain = s.new_patch("init", "plain.patch.json");
    let bent = |range: Option<u32>| {
        let mut perf = serde_json::json!({
            "notes": [{ "note": "A3", "vel": 100, "on_s": 0.0, "off_s": 0.8 }],
            "dur_s": 1.0,
            "bend": [{ "time_s": 0.2, "cents": 0 }, { "time_s": 0.5, "cents": 150 }]
        });
        if let Some(r) = range {
            perf["bend_range"] = r.into();
        }
        perf.to_string()
    };
    let render = |patch: &str, perf: &str, wav: &str| {
        let o = run(&["render", patch, "--perf", perf, "--out", &s.path(wav)]);
        assert_eq!(o.code, 0, "{}", o.stdout);
        let r: RenderOut = round_trip(&o);
        (r, o.stderr, std::fs::read(s.path(wav)).unwrap())
    };
    // The default range (2) against a proposal of 12: warned, and the samples are the plain patch's.
    let (r, stderr, with) = render(&p, &bent(None), "a.wav");
    assert_eq!(r.warnings.len(), 1, "{:?}", r.warnings);
    let w = &r.warnings[0];
    assert!(
        w.contains("+-12 semitones") && w.contains("+-2") && w.contains(r#""bend_range": 12"#),
        "{w}"
    );
    assert!(stderr.contains(w.as_str()), "{stderr}");
    let (r, _, without) = render(&plain, &bent(None), "b.wav");
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    assert_eq!(with, without, "the render never reads the patch's range");
    // The performance at the proposed range: no warning.
    let (r, _, _) = render(&p, &bent(Some(12)), "c.wav");
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    // A proposal of 0 (ignore bends): the warning says to leave the bend out.
    let (zero, _) = proposing(&s, "z.patch.json", "0");
    let (r, _, _) = render(&zero, &bent(None), "d.wav");
    assert!(
        r.warnings[0].contains("leave the bend out"),
        "{:?}",
        r.warnings
    );
}
