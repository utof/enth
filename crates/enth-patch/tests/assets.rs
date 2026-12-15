//! Audio assets in a patch (lane TEX, docs/assets.md, ADR-0008): a patch without assets writes and hashes exactly as
//! before; entries round-trip through the file, the ops, their inverses, the wire form and the diff; a missing or
//! damaged entry loads as a reference and is recovered by content; the caps keep the plugin's state field small.
//!
//! The bindings (which module plays an entry) are tested on the kind that plays one, `attack`, in `tests/attack.rs`.

mod common;

use std::sync::Arc;

use common::base_patch;
use enth_patch::asset::{Asset, AssetId, MAX_EMBEDDED_FRAMES, MAX_FRAMES};
use enth_patch::canon::{canonical_hash, canonicalise, exact_hash, identical};
use enth_patch::diff::ops_between;
use enth_patch::file::load;
use enth_patch::model::Patch;
use enth_patch::ops::{Effect, Op, apply, apply_all, effect};
use enth_patch::validate::validate;
use enth_patch::wire;

/// A short synthesised click: a decaying alternating burst (no outside audio anywhere in the tests).
fn click(len: usize, seed: i32) -> Vec<i16> {
    (0..len)
        .map(|i| {
            let decay = 1.0 - i as f64 / len as f64;
            let sign = if (i as i32 + seed) % 2 == 0 {
                1.0
            } else {
                -1.0
            };
            (sign * decay * decay * 20_000.0) as i16
        })
        .collect()
}

fn entry(len: usize, seed: i32) -> Arc<Asset> {
    Arc::new(
        Asset::from_pcm(48_000, click(len, seed))
            .unwrap()
            .with_provenance(
                Some(format!("click{seed}")),
                Some("synthesised by the enth-patch tests".to_owned()),
                Some("CC0-1.0".to_owned()),
            )
            .unwrap(),
    )
}

fn put(p: &mut Patch, a: &Arc<Asset>) {
    apply(
        p,
        Op::SetAsset {
            id: a.id(),
            asset: Some(Arc::clone(a)),
        },
    )
    .unwrap();
}

#[test]
fn a_patch_without_assets_writes_as_before() {
    let p = base_patch();
    assert!(p.assets.is_empty());
    let text = p.to_json();
    assert!(!text.contains("asset"), "{text}");
    // The pinned hashes of the fixtures (`migrate.rs`, `pre_f1m.rs`) and of template 1 (enth-solver's bank) are the
    // proof that nothing moved; this one only says the field stays out of the text.
    let back = load(&text).unwrap().patch;
    assert_eq!(back, p);
    assert_eq!(exact_hash(&back), exact_hash(&p));
}

#[test]
fn entries_round_trip_through_the_file() {
    let mut p = base_patch();
    let a = entry(480, 1);
    let b = entry(96, 2);
    put(&mut p, &a);
    put(&mut p, &Arc::new(b.stripped()));
    validate(&p).unwrap();
    let text = p.to_json();
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    // The last field, after `slots`, so the text of everything before it is what it always was.
    assert!(text.find("\"assets\":").unwrap() > text.find("\"slots\":").unwrap());
    let list = value["assets"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    let ids: Vec<&str> = list.iter().map(|e| e["id"].as_str().unwrap()).collect();
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(ids, sorted, "entries are written in id order");
    let back = load(&text).unwrap().patch;
    assert_eq!(back, p);
    assert!(identical(&back, &p));
    assert_eq!(exact_hash(&back), exact_hash(&p));
    assert_eq!(back.to_json(), text);
    assert_eq!(back.assets.missing().len(), 1);
    assert_eq!(back.assets.get(&a.id()).unwrap().pcm(), a.pcm());
}

#[test]
fn hashes_see_entries_and_presence_but_not_provenance() {
    let base = base_patch();
    let a = entry(480, 1);
    let mut with = base.clone();
    put(&mut with, &a);
    let mut stripped = base.clone();
    put(&mut stripped, &Arc::new(a.stripped()));
    let mut renamed = base.clone();
    let mut other = (*a).clone();
    other.licence = Some("MIT".to_owned());
    put(&mut renamed, &Arc::new(other));

    assert_ne!(exact_hash(&with), exact_hash(&base));
    assert_ne!(
        exact_hash(&with),
        exact_hash(&stripped),
        "a missing asset renders silence"
    );
    assert_eq!(
        exact_hash(&with),
        exact_hash(&renamed),
        "provenance never changes the sound"
    );
    assert!(!identical(&with, &renamed));
    // An entry no module plays is not part of the sound: the canonical form drops it.
    assert_eq!(canonical_hash(&with), canonical_hash(&base));
    assert!(canonicalise(&with).assets.is_empty());
}

#[test]
fn ops_invert_and_cross_the_wire() {
    let mut p = base_patch();
    let a = entry(480, 1);
    let before = p.clone();
    let ops = vec![
        Op::SetAsset {
            id: a.id(),
            asset: Some(Arc::clone(&a)),
        },
        Op::SetAsset {
            id: a.id(),
            asset: Some(Arc::new(a.stripped())),
        },
        Op::SetAsset {
            id: a.id(),
            asset: Some(Arc::clone(&a)),
        },
    ];
    let json = wire::to_json(&p, &ops);
    assert_eq!(wire::resolve(&p, &json).unwrap(), ops);
    let undo = apply_all(&mut p, &ops).unwrap();
    assert!(p.assets.get(&a.id()).unwrap().is_present());
    let undo_json = wire::to_json(&p, &undo);
    assert_eq!(wire::resolve(&p, &undo_json).unwrap(), undo);
    apply_all(&mut p, &undo).unwrap();
    assert_eq!(p, before);

    // Removal and its inverse.
    put(&mut p, &a);
    let with = p.clone();
    let remove = Op::SetAsset {
        id: a.id(),
        asset: None,
    };
    let json = wire::to_json(&p, std::slice::from_ref(&remove));
    assert_eq!(wire::resolve(&p, &json).unwrap(), vec![remove.clone()]);
    let undo = apply(&mut p, &remove).unwrap();
    assert!(p.assets.is_empty());
    apply_all(&mut p, &undo).unwrap();
    assert_eq!(p, with);

    // A prefix of eight or more hex digits names an entry the patch has.
    let short = &a.id().to_hex()[..8];
    let ops = wire::resolve_str(&p, &format!(r#"[{{"asset":"{short}","to":null}}]"#)).unwrap();
    assert_eq!(ops, vec![remove]);
}

#[test]
fn an_unplayed_entry_is_not_heard() {
    let p = base_patch();
    let a = entry(48, 3);
    let op = Op::SetAsset {
        id: a.id(),
        asset: Some(a),
    };
    assert_eq!(effect(&p, &op), Effect::NoAudio);
}

#[test]
fn the_diff_reaches_a_patch_with_assets_and_back() {
    let a = base_patch();
    let mut b = a.clone();
    put(&mut b, &entry(480, 1));
    put(&mut b, &Arc::new(entry(96, 2).stripped()));
    for (from, to) in [(&a, &b), (&b, &a)] {
        let ops = ops_between(from, to).expect("a verified diff");
        let mut q = from.clone();
        apply_all(&mut q, &ops).unwrap();
        assert_eq!(&q, to);
    }
    // Recovering a missing asset is one op: the same id, with its data.
    let mut c = b.clone();
    let missing = c.assets.missing()[0].id();
    let data = entry(96, 2);
    assert_eq!(data.id(), missing);
    let ops = ops_between(&b, &{
        put(&mut c, &data);
        c.clone()
    })
    .unwrap();
    assert_eq!(ops.len(), 1);
    assert!(
        matches!(&ops[0], Op::SetAsset { id, asset: Some(x) } if *id == missing && x.is_present())
    );
}

#[test]
fn a_damaged_entry_loads_as_a_missing_asset() {
    let mut p = base_patch();
    let a = entry(480, 1);
    put(&mut p, &a);
    let mut value: serde_json::Value = serde_json::from_str(&p.to_json()).unwrap();
    let good = value["assets"][0]["pcm16"].as_str().unwrap().to_owned();
    // One sample changed: same length, another hash.
    let mut bytes = enth_patch::asset::base64_decode(&good).unwrap();
    bytes[10] ^= 1;
    value["assets"][0]["pcm16"] = enth_patch::asset::base64_encode(&bytes).into();
    let loaded = load(&value.to_string()).unwrap().patch;
    let back = loaded.assets.get(&a.id()).unwrap();
    assert!(!back.is_present() && back.is_damaged());
    assert_eq!(back.frames(), a.frames());
    // Whitespace inside the data is fine (a wrapped file).
    let wrapped: String = good
        .as_bytes()
        .chunks(76)
        .map(|c| std::str::from_utf8(c).unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    value["assets"][0]["pcm16"] = wrapped.into();
    let loaded = load(&value.to_string()).unwrap().patch;
    assert!(loaded.assets.get(&a.id()).unwrap().is_present());
}

#[test]
fn a_full_patch_fits_the_plugin_state_field() {
    // enth-session's `MAX_FIELD_BYTES` (one field of the plugin's state).
    const FIELD: usize = 1 << 20;
    let mut p = base_patch();
    let a = Arc::new(Asset::from_pcm(192_000, click(MAX_EMBEDDED_FRAMES as usize, 5)).unwrap());
    assert_eq!(u64::from(MAX_FRAMES), MAX_EMBEDDED_FRAMES);
    put(&mut p, &a);
    // Seven more references, the most entries a patch holds.
    for seed in 0..7 {
        put(
            &mut p,
            &Arc::new(entry(MAX_FRAMES as usize, seed + 10).stripped()),
        );
    }
    validate(&p).unwrap();
    let text = p.to_json();
    assert!(
        text.len() < FIELD * 2 / 5,
        "a full patch is {} bytes; the state field holds {FIELD}",
        text.len()
    );
    assert_eq!(load(&text).unwrap().patch, p);
}

#[test]
fn ids_name_the_canonical_pcm() {
    let a = entry(480, 1);
    let same = Asset::from_pcm(48_000, click(480, 1)).unwrap();
    assert_eq!(a.id(), same.id(), "provenance is not in the id");
    let other_rate = Asset::from_pcm(44_100, click(480, 1)).unwrap();
    assert_ne!(a.id(), other_rate.id());
    assert_eq!(AssetId::parse(&a.id().to_hex()), Some(a.id()));
}
