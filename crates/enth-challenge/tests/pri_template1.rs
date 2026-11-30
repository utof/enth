//! Lane PRI (S2b, freeze F1b; docs/phase-s2b.md, rule 2 and the F1b gate): **template 1 with its new modules off
//! renders template 0's bits.**
//!
//! Template 1 (`random::v2::template`) is template 0 plus seven S2a modules: six switched off, and `mseg1` on and
//! unrouted. This renders both under every phrase of the generator's table and the lesson table, at two sample
//! rates, and compares every sample of both channels bit for bit. It then does the same for generator v1 targets:
//! each target on template 0 against the same target carried onto template 1 (the old modules' values, switches
//! and routes copied over), which is what a padded `ds1` sample is under layout 2.
//!
//! It also settles the plan's open check ("whether an unrouted `mseg1` that is on keeps template 1 bit-identical,
//! or it must start off"): it does, so `mseg1` needs no structure entry.

use enth_challenge::model::SCORING_SEED;
use enth_challenge::random::{self, v2};
use enth_challenge::spec::{Category, RandomSpec};
use enth_challenge::{lesson_phrases, phrases};
use enth_patch::{ModuleId, Op, Patch, apply};
use enth_render::{Performance, RenderSpec, render};

fn bits(x: &[f32]) -> Vec<u32> {
    x.iter().map(|v| v.to_bits()).collect()
}

/// Whether two patches render the same bits under `perf` at `rate`.
fn same_bits(a: &Patch, b: &Patch, perf: &Performance, rate: u32) -> bool {
    let spec = RenderSpec::new(rate, SCORING_SEED);
    let (x, y) = (
        render(a, perf, &spec).unwrap(),
        render(b, perf, &spec).unwrap(),
    );
    assert!(x.left.iter().any(|v| *v != 0.0), "the render is not silent");
    bits(&x.left) == bits(&y.left) && bits(&x.right) == bits(&y.right)
}

/// `target` (a patch on template 0) carried onto template 1: every old module's values and switch, the voice and
/// master settings and the routes copied; the seven new modules as template 1 has them.
fn on_template_1(target: &Patch) -> Patch {
    let mut p = v2::template();
    for (_, m) in target.modules() {
        let (pos, _) = p
            .find(&m.id)
            .expect("template 1 has every template-0 module");
        let slot = &mut p.section_mut(pos.section)[pos.index];
        assert_eq!(slot.kind, m.kind);
        slot.values.clone_from(&m.values);
        slot.enabled = m.enabled;
    }
    p.voice = target.voice.clone();
    p.master = target.master;
    p.routes.clone_from(&target.routes);
    enth_patch::validate::validate(&p).unwrap();
    p
}

#[test]
fn template_1_renders_template_0s_bits_on_every_phrase() {
    let t0 = random::start(random::TEMPLATE_STARTER).unwrap();
    let t1 = v2::template();
    let ids = phrases::TABLE
        .iter()
        .map(|e| e.id)
        .chain(lesson_phrases::TABLE.iter().map(|e| e.id));
    let mut checked = 0;
    for id in ids {
        let perf = phrases::phrase(id).unwrap().performance();
        for rate in [48_000, 44_100] {
            assert!(same_bits(&t0, &t1, &perf, rate), "phrase {id:?} at {rate}");
            checked += 1;
        }
    }
    assert_eq!(checked, 14, "seven phrases at two rates");
}

/// The check bites: with one new module switched on, or the MSEG routed, the bits differ.
#[test]
fn a_new_module_that_is_on_is_heard() {
    let t0 = random::start(random::TEMPLATE_STARTER).unwrap();
    let perf = phrases::phrase(phrases::HELD).unwrap().performance();
    for id in ["wt1", "comb1", "formant1", "dist1", "ott1", "chorus1"] {
        let mut p = v2::template();
        apply(
            &mut p,
            Op::SetEnabled {
                id: ModuleId::new(id).unwrap(),
                enabled: true,
            },
        )
        .unwrap();
        assert!(!same_bits(&t0, &p, &perf, 48_000), "{id} on");
    }
    let mut p = v2::template();
    apply(
        &mut p,
        Op::InsertRoute {
            index: 0,
            route: enth_patch::Route {
                src: "mseg1".parse().unwrap(),
                dst: "filter1.cutoff".parse().unwrap(),
                depth: 30.0,
            },
        },
    )
    .unwrap();
    assert!(!same_bits(&t0, &p, &perf, 48_000), "mseg1 routed");
}

/// Generator v1 targets (level 5, so structure, routes and effects are drawn), under their own phrases: the target
/// on template 0 and the same target on template 1 render the same bits.
#[test]
fn a_v1_target_carried_onto_template_1_renders_the_same_bits() {
    for seed in 0..8u64 {
        let spec = RandomSpec {
            generator: random::GENERATOR_V1,
            seed: 0x51B0 + seed,
            difficulty: 100,
            amounts: [None; Category::COUNT],
            musical: [100, 50, 0][seed as usize % 3],
            template: random::TEMPLATE_STARTER,
        };
        let g = random::target(&spec).unwrap();
        let perf = g.phrase().performance();
        assert!(
            same_bits(&g.patch, &on_template_1(&g.patch), &perf, 48_000),
            "seed {seed}"
        );
    }
}
