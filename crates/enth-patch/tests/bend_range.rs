//! The pitch-bend range a patch proposes (lane BND, ADR-0009 B). A patch without one writes exactly the text it always
//! did; with one, the file says `"bend_range": 12` (a whole number) after `slots`, and nothing else changes: neither
//! hash covers it (no render reads it), `identical` does, the canonical form clears it. It round-trips through the
//! file, the op and its inverse, the wire form and the diff; wrong values are typed errors at `bend_range`.

#![allow(
    clippy::disallowed_methods,
    reason = "a test reads its fixture files; the library does no I/O"
)]

mod common;

use common::base_patch;
use enth_patch::canon::{canonical_hash, canonicalise, exact_hash, identical};
use enth_patch::diff::ops_between;
use enth_patch::file::load;
use enth_patch::model::Patch;
use enth_patch::ops::{Effect, Op, apply, effect};
use enth_patch::validate::validate;
use enth_patch::wire;

fn proposing(r: Option<u8>) -> Patch {
    let mut p = base_patch();
    apply(&mut p, &Op::SetBendRange { semitones: r }).unwrap();
    p
}

/// The fixtures and the init patch: no `bend_range` member, the same bytes after a load and a write, no proposal.
#[test]
fn a_patch_without_a_proposal_writes_what_it_always_did() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/patch/v1");
    let mut seen = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let text = std::fs::read_to_string(&path).unwrap();
        let p = load(&text).unwrap().patch;
        assert_eq!(p.bend_range, None, "{}", path.display());
        let json = p.to_json();
        assert!(!json.contains("bend_range"), "{}", path.display());
        assert_eq!(load(&json).unwrap().patch.to_json(), json);
        seen += 1;
    }
    assert!(seen >= 4, "the v1 fixtures: {seen}");
    assert!(!Patch::init().to_json().contains("bend_range"));
}

#[test]
fn the_file_writes_a_whole_number_after_slots_and_reads_it_back() {
    let p = proposing(Some(12));
    let json = p.to_json();
    assert!(json.contains(r#","bend_range":12}"#), "{json}");
    let without = base_patch().to_json();
    assert_eq!(
        json.replace(r#","bend_range":12"#, ""),
        without,
        "nothing else in the text moves"
    );
    let back = load(&json).unwrap().patch;
    assert_eq!(back.bend_range, Some(12));
    assert!(identical(&back, &p));
    let pretty = p.to_json_pretty();
    assert!(pretty.contains(r#""bend_range": 12"#), "{pretty}");
    // The ends of the range.
    for r in [0, 2, 48, 96] {
        let q = proposing(Some(r));
        assert_eq!(load(&q.to_json()).unwrap().patch.bend_range, Some(r));
    }
}

/// Neither hash moves; `identical` sees the proposal; the canonical form clears it.
#[test]
fn no_hash_covers_it_and_identical_does() {
    let without = base_patch();
    for r in [0, 2, 12, 96] {
        let with = proposing(Some(r));
        assert_eq!(exact_hash(&with), exact_hash(&without), "{r}");
        assert_eq!(canonical_hash(&with), canonical_hash(&without), "{r}");
        assert!(!identical(&with, &without), "{r}");
        assert_eq!(canonicalise(&with).bend_range, None);
    }
    assert!(!identical(&proposing(Some(12)), &proposing(Some(24))));
    assert!(identical(&proposing(None), &without));
}

#[test]
fn file_values_are_read_against_the_spec() {
    let with = |v: &str| {
        let text = base_patch().to_json();
        format!("{},\"bend_range\":{v}}}", &text[..text.len() - 1])
    };
    let read = |v: &str| load(&with(v)).map(|l| l.patch.bend_range);
    assert_eq!(read("12").unwrap(), Some(12));
    assert_eq!(read("12.0").unwrap(), Some(12));
    assert_eq!(read("0").unwrap(), Some(0));
    assert_eq!(read("96").unwrap(), Some(96));
    assert_eq!(read(r#""12st""#).unwrap(), Some(12));
    assert_eq!(read(r#""1oct""#).unwrap(), Some(12));
    assert_eq!(read("null").unwrap(), None, "null is no proposal");
    for (v, code) in [
        ("97", "out_of_range"),
        ("-1", "out_of_range"),
        ("12.5", "not_integral"),
        ("true", "bad_value"),
        (r#""12Hz""#, "wrong_unit"),
        ("[12]", "bad_value"),
    ] {
        let e = read(v).unwrap_err();
        assert_eq!(e.0.len(), 1, "{v}: {e}");
        assert_eq!(e.0[0].path, "bend_range", "{v}: {e}");
        assert_eq!(e.0[0].error.code(), code, "{v}: {e}");
    }
    // A patch built in code with a range above 96 is invalid (`validate`).
    let mut p = base_patch();
    p.bend_range = Some(97);
    let e = validate(&p).unwrap_err();
    assert_eq!(e.codes(), ["out_of_range"]);
    assert_eq!(e.0[0].path, "bend_range");
}

#[test]
fn the_op_sets_and_clears_it_and_undoes_itself() {
    let mut p = base_patch();
    let before = p.clone();
    let op = Op::SetBendRange {
        semitones: Some(12),
    };
    assert_eq!(effect(&p, &op), Effect::NoAudio);
    assert_eq!(op.name(), "SetBendRange");
    let inverse = apply(&mut p, &op).unwrap();
    assert_eq!(p.bend_range, Some(12));
    assert_eq!(inverse, [Op::SetBendRange { semitones: None }]);
    validate(&p).unwrap();
    let back = apply(
        &mut p,
        &Op::SetBendRange {
            semitones: Some(48),
        },
    )
    .unwrap();
    assert_eq!(
        back,
        [Op::SetBendRange {
            semitones: Some(12)
        }]
    );
    for op in back.iter().chain(&inverse) {
        apply(&mut p, op).unwrap();
    }
    assert!(identical(&p, &before));
    // Above 96: refused, the patch unchanged.
    let e = apply(
        &mut p,
        &Op::SetBendRange {
            semitones: Some(97),
        },
    )
    .unwrap_err();
    assert_eq!(e.code(), "out_of_range");
    assert!(identical(&p, &before));
}

#[test]
fn the_wire_form_round_trips() {
    let p = base_patch();
    for (json, want) in [
        (r#"{"bend_range": 12}"#, Some(12)),
        (r#"{"bend_range": "2st"}"#, Some(2)),
        (r#"{"bend_range": 0}"#, Some(0)),
        (r#"{"bend_range": null}"#, None),
    ] {
        let ops = wire::resolve_str(&p, json).unwrap();
        assert_eq!(ops, [Op::SetBendRange { semitones: want }], "{json}");
        let resolved = wire::to_json(&p, &ops);
        assert_eq!(
            resolved,
            serde_json::json!([{ "bend_range": want }]),
            "{json}"
        );
        assert_eq!(wire::resolve(&p, &resolved).unwrap(), ops);
    }
    for (json, code) in [
        (r#"{"bend_range": 97}"#, "out_of_range"),
        (r#"{"bend_range": 1.5}"#, "not_integral"),
        (r#"{"bend_range": 12, "to": 3}"#, "bad_op"),
    ] {
        let e = wire::resolve_str(&p, json).unwrap_err();
        assert_eq!(e.codes(), [code], "{json}: {e}");
    }
    assert!(wire::VERBS.contains(&"bend_range"));
}

#[test]
fn the_diff_sets_it_last_and_a_load_step_undoes_it() {
    let a = base_patch();
    let b = proposing(Some(12));
    let ops = ops_between(&a, &b).unwrap();
    assert_eq!(
        ops,
        [Op::SetBendRange {
            semitones: Some(12)
        }]
    );
    assert_eq!(
        ops_between(&b, &a).unwrap(),
        [Op::SetBendRange { semitones: None }]
    );
    assert_eq!(ops_between(&b, &b).unwrap(), []);
    // With other changes, the range comes after the metadata.
    let mut c = b.clone();
    apply(
        &mut c,
        &Op::SetParam {
            addr: "osc1.semi".parse().unwrap(),
            value: 7.0,
        },
    )
    .unwrap();
    apply(
        &mut c,
        &Op::SetBendRange {
            semitones: Some(24),
        },
    )
    .unwrap();
    let ops = ops_between(&a, &c).unwrap();
    assert_eq!(
        ops.last(),
        Some(&Op::SetBendRange {
            semitones: Some(24)
        })
    );
    let mut x = a.clone();
    let mut undo = Vec::new();
    for op in &ops {
        undo.splice(0..0, apply(&mut x, op).unwrap());
    }
    assert!(identical(&x, &c));
    for op in &undo {
        apply(&mut x, op).unwrap();
    }
    assert!(identical(&x, &a));
}
