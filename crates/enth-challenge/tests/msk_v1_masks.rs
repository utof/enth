//! **Every v1 mask is unchanged** (lane MSK's acceptance, docs/phase-s2b.md). The mask rules for the S2a kinds must
//! not move the mask of any patch without one: generator v1's targets, and whatever a player makes of them in a
//! round (the structure score reads the mask of the answer too).
//!
//! The oracle is `tests/msk_frozen/mask_v1.rs`, the mask's source at main `1d80593`, verbatim. Today's mask and the
//! frozen one must give every parameter, every route and every enable flag the same name, under every table phrase:
//!
//! - for generator-v1 targets drawn by proptest over the whole spec space (fixed seed and 256 cases in the gate,
//!   10,000 nightly, as `rg_properties.rs`), and for a fixed sweep of 1,500 specs;
//! - for those targets **edited** inside the v1 kinds: modules switched, levels and waves set, routes added from
//!   every modulator and from velocity and the key, which reaches what v1 never draws (a silent first generator, a
//!   modulator that drives a modulator, a route on a level).
//!
//! The generator's own golden (`tests/golden/tests/rg_generator.rs`, 1,000 fingerprints) is the other half and is
//! run by the gate; it does not read this file.

#[path = "msk_frozen/mask_v1.rs"]
mod mask_v1;

use enth_challenge::phrases::TABLE;
use enth_challenge::random::{self, observable};
use enth_challenge::{Category, RandomSpec};
use enth_patch::{ModuleId, ModuleKind, Op, ParamAddr, Patch, Route, apply};
use proptest::prelude::*;

/// The kinds generator v1 knows (template 0's).
const V1_KINDS: [ModuleKind; 7] = [
    ModuleKind::Osc,
    ModuleKind::Noise,
    ModuleKind::Svf,
    ModuleKind::Comp,
    ModuleKind::Reverb,
    ModuleKind::Adsr,
    ModuleKind::Lfo,
];

/// Today's mask of `patch` names everything as the frozen one does, under every table phrase. Returns how many
/// names were compared.
fn same_as_v1(patch: &Patch) -> Result<usize, String> {
    let mut compared = 0;
    for e in &TABLE {
        let now = observable(patch, &e.phrase);
        let then = mask_v1::observable(patch, &e.phrase);
        let (a, b): (Vec<_>, Vec<_>) = (now.params().collect(), then.params().collect());
        if a.len() != b.len() {
            return Err(format!(
                "{}: {} parameters, were {}",
                e.name,
                a.len(),
                b.len()
            ));
        }
        for ((addr, v), (addr_then, v_then)) in a.iter().zip(&b) {
            if addr != addr_then || v.name() != v_then.name() {
                return Err(format!(
                    "{}: {addr} is {}, was {addr_then} {}",
                    e.name,
                    v.name(),
                    v_then.name()
                ));
            }
        }
        let (r, s): (Vec<_>, Vec<_>) = (now.routes().collect(), then.routes().collect());
        if r.len() != s.len() {
            return Err(format!("{}: {} routes, were {}", e.name, r.len(), s.len()));
        }
        for ((route, v), (route_then, v_then)) in r.iter().zip(&s) {
            if route != route_then || v.name() != v_then.name() {
                return Err(format!(
                    "{}: route {} -> {} is {}, was {}",
                    e.name,
                    route.src,
                    route.dst,
                    v.name(),
                    v_then.name()
                ));
            }
        }
        let (m, n): (Vec<_>, Vec<_>) = (now.modules().collect(), then.modules().collect());
        if m.len() != n.len() {
            return Err(format!("{}: {} modules, were {}", e.name, m.len(), n.len()));
        }
        for ((id, v), (id_then, v_then)) in m.iter().zip(&n) {
            if id != id_then || v.name() != v_then.name() {
                return Err(format!(
                    "{}: module {id} is {}, was {}",
                    e.name,
                    v.name(),
                    v_then.name()
                ));
            }
        }
        compared += a.len() + r.len() + m.len();
    }
    Ok(compared)
}

fn only_v1_kinds(patch: &Patch) -> bool {
    patch.modules().all(|(_, m)| V1_KINDS.contains(&m.kind))
}

fn target(spec: &RandomSpec) -> Patch {
    random::target(spec).unwrap().patch
}

fn amounts() -> impl Strategy<Value = [Option<u8>; Category::COUNT]> {
    proptest::array::uniform6(prop_oneof![6 => Just(None), 1 => (0u8..=100).prop_map(Some)])
}

fn specs() -> impl Strategy<Value = RandomSpec> {
    (
        0..=enth_challenge::spec::MAX_SEED,
        0u8..=100,
        0u8..=100,
        amounts(),
    )
        .prop_map(|(seed, difficulty, musical, amounts)| RandomSpec {
            generator: random::GENERATOR_V1,
            seed,
            difficulty,
            amounts,
            musical,
            template: random::TEMPLATE_STARTER,
        })
}

/// One edit a player (or a search) can make inside the v1 kinds. Picks are indices, reduced modulo what the patch
/// has, so every case is some edit.
#[derive(Clone, Debug)]
enum Edit {
    /// Switch module `module` on or off.
    Enable { module: usize, on: bool },
    /// Set parameter `param` of module `module` to `at` of its range (0 = lowest, 1 = highest, 2 = the middle).
    Set { module: usize, param: usize, at: u8 },
    /// Add a route from `src` (the modulators, then velocity, key, the mod wheel) to parameter `param` of `module`.
    Route {
        src: usize,
        module: usize,
        param: usize,
        depth: i8,
    },
}

fn edits() -> impl Strategy<Value = Vec<Edit>> {
    let edit = prop_oneof![
        (0usize..32, any::<bool>()).prop_map(|(module, on)| Edit::Enable { module, on }),
        (0usize..32, 0usize..32, 0u8..3).prop_map(|(module, param, at)| Edit::Set {
            module,
            param,
            at
        }),
        (0usize..32, 0usize..32, 0usize..32, -4i8..=4).prop_map(|(src, module, param, depth)| {
            Edit::Route {
                src,
                module,
                param,
                depth,
            }
        }),
    ];
    proptest::collection::vec(edit, 0..12)
}

/// Apply the edits the patch accepts; one it refuses (an amplitude envelope switched off, a route validation
/// forbids) is skipped.
fn edited(mut patch: Patch, edits: &[Edit]) -> Patch {
    for e in edits {
        let ids: Vec<(ModuleId, ModuleKind)> = patch
            .modules()
            .map(|(_, m)| (m.id.clone(), m.kind))
            .collect();
        let pick = |i: usize| ids[i % ids.len()].clone();
        let addr = |module: usize, param: usize| {
            let (id, kind) = pick(module);
            let specs = kind.params();
            ParamAddr::module(id, specs[param % specs.len()].key).unwrap()
        };
        let op = match *e {
            Edit::Enable { module, on } => Op::SetEnabled {
                id: pick(module).0,
                enabled: on,
            },
            Edit::Set { module, param, at } => {
                let addr = addr(module, param);
                let spec = patch.spec(&addr).unwrap();
                let value = match at {
                    0 => spec.min(),
                    1 => spec.max(),
                    _ => spec.from_norm(0.5),
                };
                Op::SetParam { addr, value }
            }
            Edit::Route {
                src,
                module,
                param,
                depth,
            } => {
                let modulators: Vec<String> = patch
                    .modulators
                    .iter()
                    .map(|m| m.id.to_string())
                    .chain(["velocity", "key", "modwheel"].map(String::from))
                    .collect();
                let Ok(src) = modulators[src % modulators.len()].parse() else {
                    continue;
                };
                Op::InsertRoute {
                    index: patch.routes.len(),
                    route: Route {
                        src,
                        dst: addr(module, param),
                        depth: f32::from(depth) * 25.0,
                    },
                }
            }
        };
        let _ = apply(&mut patch, op);
    }
    patch
}

#[test]
fn a_fixed_sweep_of_v1_targets_keeps_its_masks() {
    let mut compared = 0;
    for seed in 0..300u64 {
        for difficulty in [0u8, 30, 50, 70, 100] {
            let spec = RandomSpec {
                generator: random::GENERATOR_V1,
                seed: 9_100_000 + seed,
                difficulty,
                amounts: [None; Category::COUNT],
                musical: [100, 50, 0][seed as usize % 3],
                template: random::TEMPLATE_STARTER,
            };
            let patch = target(&spec);
            assert!(only_v1_kinds(&patch), "{spec:?}");
            compared += same_as_v1(&patch).unwrap_or_else(|e| panic!("{spec:?}: {e}"));
        }
    }
    // 1,500 targets under 3 phrases, about 60 names each.
    assert!(compared > 200_000, "{compared}");
}

/// The frozen copy is a live oracle: on a patch with an S2a kind the two masks do differ.
#[test]
fn the_oracle_tells_the_new_rules_from_the_old() {
    let mut patch = random::start(random::TEMPLATE_STARTER).unwrap();
    let wt = enth_patch::ModuleInstance::new(ModuleId::new("wt1").unwrap(), ModuleKind::Wt);
    let at = enth_patch::Position {
        section: ModuleKind::Wt.section(),
        index: patch.generators.len(),
    };
    apply(&mut patch, Op::AddModule { at, module: wt }).unwrap();
    assert!(!only_v1_kinds(&patch));
    let e = same_as_v1(&patch).unwrap_err();
    assert!(e.contains("wt1."), "{e}");
}

proptest! {
    /// Every generator-v1 target has only v1 kinds and no audio route, and its mask is the frozen one's.
    #[test]
    fn v1_targets_keep_their_masks(spec in specs()) {
        let patch = target(&spec);
        prop_assert!(only_v1_kinds(&patch));
        if let Err(e) = same_as_v1(&patch) {
            prop_assert!(false, "{}", e);
        }
    }

    /// The same for a target edited inside the v1 kinds, valid or not.
    #[test]
    fn edited_v1_targets_keep_their_masks(spec in specs(), edits in edits()) {
        let patch = edited(target(&spec), &edits);
        prop_assert!(only_v1_kinds(&patch));
        if let Err(e) = same_as_v1(&patch) {
            prop_assert!(false, "{}", e);
        }
    }
}
