//! Asset bindings on lane TEX's `attack` (the first kind that plays an asset; docs/assets.md; `grain` shares an entry
//! with it below): a module's `asset`
//! round-trips through the file, the ops and their inverses (removing the module and putting it back restores it),
//! the wire form and the diff; the hashes see it, the canonical form follows a relabel and drops a disabled module's
//! binding; an entry a module plays cannot be removed and its change is heard. Every sound is synthesised here.

mod common;

use std::sync::Arc;

use common::base_patch;
use enth_patch::addr::ModuleId;
use enth_patch::asset::Asset;
use enth_patch::canon::{canonical_hash, canonicalise, exact_hash, identical};
use enth_patch::catalogue::{ASSET_KINDS, AttackParam, ModuleKind};
use enth_patch::diff::ops_between;
use enth_patch::file::load;
use enth_patch::model::{ModuleInstance, Patch};
use enth_patch::ops::{Effect, Op, apply, apply_all, effect};
use enth_patch::validate::validate;
use enth_patch::wire;

/// A synthesised noise-and-click: a full-scale step then a decaying pseudo-random burst (a 32-bit LCG).
fn click(len: usize, seed: u32) -> Vec<i16> {
    let mut x = seed;
    (0..len)
        .map(|i| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = f64::from((x >> 16) as u16) / 32_768.0 - 1.0;
            let d = 1.0 - i as f64 / len as f64;
            let decay = d * d * d;
            let v = if i == 0 { 1.0 } else { noise * decay * 0.6 };
            (v * 32_767.0).round() as i16
        })
        .collect()
}

fn entry(len: usize, seed: u32) -> Arc<Asset> {
    Arc::new(Asset::from_pcm(48_000, click(len, seed)).unwrap())
}

fn m(id: &str) -> ModuleId {
    ModuleId::new(id).unwrap()
}

/// The base patch with `attack1` after its oscillator, playing `a`.
fn with_attack(a: &Arc<Asset>) -> Patch {
    let mut p = base_patch();
    p.generators
        .push(ModuleInstance::new(m("attack1"), ModuleKind::Attack));
    apply(
        &mut p,
        Op::SetAsset {
            id: a.id(),
            asset: Some(Arc::clone(a)),
        },
    )
    .unwrap();
    apply(
        &mut p,
        Op::UseAsset {
            module: m("attack1"),
            asset: Some(a.id()),
        },
    )
    .unwrap();
    p
}

#[test]
fn attack_and_grain_are_the_kinds_that_play_an_asset() {
    assert_eq!(ASSET_KINDS, &[ModuleKind::Attack, ModuleKind::Grain]);
    assert!(ModuleKind::Attack.takes_asset());
    assert!(ModuleKind::Grain.takes_asset());
    assert!(!ModuleKind::Osc.takes_asset());
}

#[test]
fn an_attack_and_a_grain_share_one_entry() {
    // Lane TEX part 4: one recorded sound as the attack layer and as the grain cloud's source.
    let a = entry(4_800, 7);
    let mut p = with_attack(&a);
    p.generators
        .push(ModuleInstance::new(m("grain1"), ModuleKind::Grain));
    apply(
        &mut p,
        Op::UseAsset {
            module: m("grain1"),
            asset: Some(a.id()),
        },
    )
    .unwrap();
    validate(&p).unwrap();
    assert_eq!(p.assets.users(&a.id()), vec![&m("attack1"), &m("grain1")]);
    let back = load(&p.to_json()).unwrap().patch;
    assert!(identical(&back, &p));
    // The entry is in use while either plays it.
    let remove = Op::SetAsset {
        id: a.id(),
        asset: None,
    };
    assert!(apply(&mut p.clone(), remove.clone()).is_err());
    apply(
        &mut p,
        Op::UseAsset {
            module: m("attack1"),
            asset: None,
        },
    )
    .unwrap();
    assert!(apply(&mut p.clone(), remove.clone()).is_err());
    apply(
        &mut p,
        Op::UseAsset {
            module: m("grain1"),
            asset: None,
        },
    )
    .unwrap();
    apply(&mut p, remove).unwrap();
    assert!(p.assets.is_empty());
}

#[test]
fn a_binding_round_trips_through_the_file() {
    let a = entry(480, 1);
    let p = with_attack(&a);
    validate(&p).unwrap();
    let text = p.to_json();
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["generators"][1]["asset"], a.id().to_hex());
    assert!(value["generators"][0].get("asset").is_none());
    let back = load(&text).unwrap().patch;
    assert!(identical(&back, &p));
    assert_eq!(back.to_json(), text);
    assert_eq!(back.assets.of(&m("attack1")).unwrap().id(), a.id());
    // A stripped entry keeps its binding: the patch loads, validates and lists the asset to recover.
    let mut stripped = p.clone();
    apply(
        &mut stripped,
        Op::SetAsset {
            id: a.id(),
            asset: Some(Arc::new(a.stripped())),
        },
    )
    .unwrap();
    let back = load(&stripped.to_json()).unwrap().patch;
    validate(&back).unwrap();
    assert_eq!(back.assets.missing().len(), 1);
    assert_eq!(back.assets.users(&a.id()), vec![&m("attack1")]);
    assert_ne!(
        exact_hash(&back),
        exact_hash(&p),
        "a missing asset is silence"
    );
}

#[test]
fn removing_the_module_and_undoing_restores_its_binding() {
    let a = entry(480, 1);
    let mut p = with_attack(&a);
    let before = p.clone();
    let undo = apply(&mut p, Op::RemoveModule { id: m("attack1") }).unwrap();
    assert!(p.assets.uses.is_empty());
    assert!(p.assets.get(&a.id()).is_some(), "the entry stays");
    assert!(
        undo.iter().any(|op| matches!(op, Op::UseAsset { .. })),
        "{undo:?}"
    );
    apply_all(&mut p, &undo).unwrap();
    assert!(identical(&p, &before));
    // Taking the asset away and giving it back are inverses too.
    let undo = apply(
        &mut p,
        Op::UseAsset {
            module: m("attack1"),
            asset: None,
        },
    )
    .unwrap();
    assert!(p.assets.uses.is_empty());
    apply_all(&mut p, &undo).unwrap();
    assert!(identical(&p, &before));
}

#[test]
fn an_entry_a_module_plays_is_heard_and_stays() {
    let a = entry(480, 1);
    let p = with_attack(&a);
    // Removing it is refused while `attack1` plays it.
    let err = apply(
        &mut p.clone(),
        Op::SetAsset {
            id: a.id(),
            asset: None,
        },
    )
    .unwrap_err();
    assert_eq!(err.code(), "asset_in_use");
    // Stripping or recovering it changes the sound (a structural edit); an entry nobody plays does not.
    let strip = Op::SetAsset {
        id: a.id(),
        asset: Some(Arc::new(a.stripped())),
    };
    assert_eq!(effect(&p, &strip), Effect::Structural);
    let b = entry(96, 2);
    let unplayed = Op::SetAsset {
        id: b.id(),
        asset: Some(b),
    };
    assert_eq!(effect(&p, &unplayed), Effect::NoAudio);
}

#[test]
fn bindings_cross_the_wire_by_prefix() {
    let a = entry(480, 1);
    let mut p = with_attack(&a);
    let b = entry(96, 2);
    apply(
        &mut p,
        Op::SetAsset {
            id: b.id(),
            asset: Some(Arc::clone(&b)),
        },
    )
    .unwrap();
    let text = format!(
        r#"[{{"use_asset":"attack1","to":"{}"}}]"#,
        &b.id().to_hex()[..10]
    );
    let ops = wire::resolve_str(&p, &text).unwrap();
    assert_eq!(
        ops,
        vec![Op::UseAsset {
            module: m("attack1"),
            asset: Some(b.id()),
        }]
    );
    let json = wire::to_json(&p, &ops);
    assert_eq!(wire::resolve(&p, &json).unwrap(), ops);
    let undo = apply_all(&mut p, &ops).unwrap();
    assert_eq!(p.assets.of(&m("attack1")).unwrap().id(), b.id());
    let undo_json = wire::to_json(&p, &undo);
    assert_eq!(wire::resolve(&p, &undo_json).unwrap(), undo);
    // `null` takes it away.
    let ops = wire::resolve_str(&p, r#"[{"use_asset":"attack1","to":null}]"#).unwrap();
    assert_eq!(
        ops,
        vec![Op::UseAsset {
            module: m("attack1"),
            asset: None,
        }]
    );
}

#[test]
fn the_diff_reaches_a_binding_and_back() {
    let a = entry(480, 1);
    let b = entry(96, 2);
    let from = base_patch();
    let to = with_attack(&a);
    let mut other = to.clone();
    apply(
        &mut other,
        Op::SetAsset {
            id: b.id(),
            asset: Some(Arc::clone(&b)),
        },
    )
    .unwrap();
    apply(
        &mut other,
        Op::UseAsset {
            module: m("attack1"),
            asset: Some(b.id()),
        },
    )
    .unwrap();
    other.generators[1].values[AttackParam::Track.index()] = 1.0;
    for (x, y) in [(&from, &to), (&to, &from), (&to, &other), (&other, &to)] {
        let ops = ops_between(x, y).expect("a verified diff");
        let mut q = x.clone();
        apply_all(&mut q, &ops).unwrap();
        assert!(identical(&q, y));
    }
}

#[test]
fn the_canonical_form_follows_the_binding() {
    let a = entry(480, 1);
    let p = with_attack(&a);
    // The same patch with the module under another id: one canonical form.
    let mut relabelled = base_patch();
    relabelled
        .generators
        .push(ModuleInstance::new(m("attack7"), ModuleKind::Attack));
    apply(
        &mut relabelled,
        Op::SetAsset {
            id: a.id(),
            asset: Some(Arc::clone(&a)),
        },
    )
    .unwrap();
    apply(
        &mut relabelled,
        Op::UseAsset {
            module: m("attack7"),
            asset: Some(a.id()),
        },
    )
    .unwrap();
    assert_ne!(exact_hash(&relabelled), exact_hash(&p));
    assert_eq!(canonical_hash(&relabelled), canonical_hash(&p));
    let c = canonicalise(&p);
    assert_eq!(c.assets.uses.len(), 1);
    // Another asset is another sound.
    let other = with_attack(&entry(480, 2));
    assert_ne!(canonical_hash(&other), canonical_hash(&p));
    // A disabled module plays nothing: its binding and the entry leave the canonical form.
    let mut off = p.clone();
    apply(
        &mut off,
        Op::SetEnabled {
            id: m("attack1"),
            enabled: false,
        },
    )
    .unwrap();
    assert!(canonicalise(&off).assets.is_empty());
    assert_eq!(canonical_hash(&off), canonical_hash(&base_patch()));
}
