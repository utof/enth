//! Layout 2's "one sound, one label" folds, heard (lane F3J, after the F3m judge's M3, M4, S1 and S2). Each test
//! renders a pair of patches that sound the same and checks that layout 2 gives them one label (or, for the listed
//! negation, labels that the negation maps onto each other), and that canonicalising, which every `ds2` render goes
//! through, keeps the sound within float noise.

use enth_challenge::model::SCORING_SEED;
use enth_challenge::phrases::{self, HELD};
use enth_patch::{ModSource, ModuleId, Op, Patch, Route, apply};
use enth_render::{RenderSpec, render};
use enth_solver::propose::decode::{Hearing, Labels, OutputLayout};

const RATE: u32 = 48_000;

fn set(p: &mut Patch, addr: &str, value: f32) {
    apply(
        p,
        Op::SetParam {
            addr: addr.parse().unwrap(),
            value,
        },
    )
    .unwrap_or_else(|e| panic!("{addr} = {value}: {e}"));
}

fn on(p: &mut Patch, id: &str) {
    apply(
        p,
        Op::SetEnabled {
            id: ModuleId::new(id).unwrap(),
            enabled: true,
        },
    )
    .unwrap();
}

fn route(p: &mut Patch, src: &str, dst: &str, depth: f32) {
    let index = p.routes.len();
    apply(
        p,
        Op::InsertRoute {
            index,
            route: Route {
                src: ModSource::Module(ModuleId::new(src).unwrap()),
                dst: dst.parse().unwrap(),
                depth,
            },
        },
    )
    .unwrap_or_else(|e| panic!("{src}->{dst}: {e}"));
}

/// The held phrase's first 2 s (what the model hears), mono.
fn heard(p: &Patch) -> Vec<f32> {
    let phrase = phrases::phrase(HELD).unwrap();
    let out = render(
        p,
        &phrase.performance(),
        &RenderSpec::new(RATE, SCORING_SEED),
    )
    .unwrap();
    out.mid()[..(2 * RATE) as usize].to_vec()
}

/// Peak |a − b| over the peak of `a`.
fn apart(a: &[f32], b: &[f32]) -> f32 {
    let peak = a.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let diff = a
        .iter()
        .zip(b)
        .fold(0.0f32, |m, (u, v)| m.max((u - v).abs()));
    diff / peak.max(1e-9)
}

fn labels(l: &OutputLayout, p: &Patch) -> Labels {
    let hearing = Hearing::of_phrase(phrases::phrase(HELD).unwrap());
    l.encode(p, &hearing).unwrap()
}

fn canonical(l: &OutputLayout, p: &Patch) -> Patch {
    let mut c = p.clone();
    l.canonicalise(&mut c, phrases::phrase(HELD).unwrap().view())
        .unwrap();
    c
}

/// Two labels are one: the same mask, and values within the `f32` rounding of the normalised domain.
fn assert_one_label(a: &Labels, b: &Labels, what: &str) {
    assert_eq!(a.mask, b.mask, "{what}: masks");
    for (i, (x, y)) in a.values.iter().zip(&b.values).enumerate() {
        assert!(
            a.mask[i] == 0 || (x - y).abs() < 2e-6,
            "{what}: row {i}: {x} vs {y}"
        );
    }
}

fn base() -> Patch {
    let mut p = OutputLayout::v2().template().clone();
    set(&mut p, "osc1.wave", 2.0);
    set(&mut p, "filter1.cutoff", 1200.0);
    set(&mut p, "filter1.resonance", 30.0);
    p
}

fn mseg(p: &mut Patch, levels: &[f32], times: &[f32], curves: &[f32]) {
    set(p, "mseg1.points", levels.len() as f32);
    for (i, v) in levels.iter().enumerate() {
        set(p, &format!("mseg1.level{}", i + 1), *v);
    }
    for (i, v) in times.iter().enumerate() {
        set(p, &format!("mseg1.time{}", i + 2), *v);
    }
    for (i, v) in curves.iter().enumerate() {
        set(p, &format!("mseg1.curve{}", i + 1), *v);
    }
}

/// M3: a unipolar MSEG at depth −d from base b and the mirrored shape at +d from b − d are one sound and now one
/// label; canonicalising folds the negative one and the render stays within float noise. A route onto `osc1.fine`
/// (the context entry) or a base that would leave its range is not folded.
#[test]
fn an_inverted_mseg_folds_onto_its_mirror() {
    let l = OutputLayout::v2();
    let cutoff = l
        .continuous()
        .iter()
        .find(|e| e.addr.to_string() == "filter1.cutoff")
        .unwrap();
    for (mode, curve) in [(1.0, 0.0), (0.0, 0.0), (1.0, 60.0), (0.0, -40.0)] {
        let mut a = base();
        set(&mut a, "mseg1.mode", mode);
        set(&mut a, "mseg1.length", 900.0);
        mseg(
            &mut a,
            &[100.0, 20.0, 0.0],
            &[40.0, 100.0],
            &[curve, -curve],
        );
        route(&mut a, "mseg1", "filter1.cutoff", -30.0);
        // A second route, onto the drive of a heard distortion, after the first in cell order.
        on(&mut a, "dist1");
        set(&mut a, "dist1.drive", 20.0);
        route(&mut a, "mseg1", "dist1.drive", 25.0);
        let mut b = base();
        set(&mut b, "mseg1.mode", mode);
        set(&mut b, "mseg1.length", 900.0);
        mseg(
            &mut b,
            &[0.0, 80.0, 100.0],
            &[40.0, 100.0],
            &[curve, -curve],
        );
        let lowered = cutoff.spec.from_norm(cutoff.spec.to_norm(1200.0) - 0.30);
        set(&mut b, "filter1.cutoff", lowered);
        route(&mut b, "mseg1", "filter1.cutoff", 30.0);
        on(&mut b, "dist1");
        let drive = l
            .continuous()
            .iter()
            .find(|e| e.addr.to_string() == "dist1.drive")
            .unwrap();
        set(
            &mut b,
            "dist1.drive",
            drive.spec.from_norm(drive.spec.to_norm(20.0) + 0.25),
        );
        route(&mut b, "mseg1", "dist1.drive", -25.0);
        let what = format!("mode {mode}, curves {curve}");
        let (ha, hb) = (heard(&a), heard(&b));
        assert!(apart(&ha, &hb) < 1e-3, "{what}: the pair is one sound");
        assert_one_label(&labels(&l, &a), &labels(&l, &b), &what);
        let c = canonical(&l, &a);
        assert!(c.routes.iter().all(|r| match r.dst.to_string().as_str() {
            "filter1.cutoff" => r.depth == 30.0,
            "dist1.drive" => r.depth == -25.0,
            _ => true,
        }));
        assert!(
            apart(&ha, &heard(&c)) < 1e-3,
            "{what}: the fold keeps the sound"
        );
        // The positive one is already canonical.
        assert_eq!(canonical(&l, &b), b, "{what}");
    }
    // Not folded: a route onto the context entry, and a base that would leave its range.
    let mut fine = base();
    mseg(&mut fine, &[100.0, 0.0], &[100.0], &[0.0]);
    route(&mut fine, "mseg1", "osc1.fine", -20.0);
    route(&mut fine, "mseg1", "filter1.cutoff", 30.0);
    let c = canonical(&l, &fine);
    assert!(c.routes.iter().any(|r| r.depth == -20.0), "osc1.fine stays");
    let mut low = base();
    set(&mut low, "filter1.cutoff", 40.0);
    mseg(&mut low, &[100.0, 0.0], &[100.0], &[0.0]);
    route(&mut low, "mseg1", "filter1.cutoff", -60.0);
    assert_eq!(
        canonical(&l, &low).routes[0].depth,
        -60.0,
        "the base would clamp"
    );
}

/// M4: the judge's two probe pairs (AM, and ring mode) are bit-identical renders and now one label.
#[test]
fn am_scaling_has_one_label() {
    let l = OutputLayout::v2();
    for (la, aa, da, lb, ab, db) in [
        (80.0, 50.0, 40.0, 40.0, 100.0, 80.0),
        (80.0, 0.0, 40.0, 40.0, 0.0, 80.0),
        (60.0, 30.0, 60.0, 36.0, 50.0, 100.0),
    ] {
        let mut a = base();
        on(&mut a, "wt1");
        on(&mut a, "osc2");
        set(&mut a, "osc2.level", 0.0);
        set(&mut a, "osc2.semi", 7.0);
        set(&mut a, "osc2.wave", 0.0);
        let mut b = a.clone();
        set(&mut a, "wt1.level", la);
        set(&mut a, "wt1.am", aa);
        set(&mut b, "wt1.level", lb);
        set(&mut b, "wt1.am", ab);
        route(&mut a, "osc2", "wt1.am", da);
        route(&mut b, "osc2", "wt1.am", db);
        // A control route into the level scales with it.
        route(&mut a, "lfo1", "wt1.level", 20.0);
        route(&mut b, "lfo1", "wt1.level", 20.0 * lb / la);
        let what = format!("({la}, {aa}, {da}) against ({lb}, {ab}, {db})");
        let (ha, hb) = (heard(&a), heard(&b));
        assert!(apart(&ha, &hb) < 1e-4, "{what}: one sound");
        assert_one_label(&labels(&l, &a), &labels(&l, &b), &what);
        let c = canonical(&l, &a);
        let top = c
            .routes
            .iter()
            .filter(|r| r.dst.to_string() == "wt1.am")
            .map(|r| r.depth.abs())
            .fold(c.value(&"wt1.am".parse().unwrap()).unwrap(), f32::max);
        assert_eq!(top, 100.0, "{what}");
        assert!(
            apart(&ha, &heard(&c)) < 1e-4,
            "{what}: the fold keeps the sound"
        );
    }
}

/// S1: `saw_up` at +d and `saw_down` at −d are bit-identical; layout 2 lists the pair, and the negation it lists
/// maps one label onto the other.
#[test]
fn the_saw_pair_is_a_listed_negation() {
    let l = OutputLayout::v2();
    assert_eq!(l.negations().len(), 2);
    for n in l.negations() {
        let id = n.name.split(' ').next().unwrap();
        for phase in [0.0, 90.0] {
            let mut a = base();
            set(&mut a, &format!("{id}.shape"), 2.0);
            set(&mut a, &format!("{id}.rate"), 2.0);
            set(&mut a, &format!("{id}.phase"), phase);
            let mut b = a.clone();
            set(&mut b, &format!("{id}.shape"), 3.0);
            route(&mut a, id, "filter1.cutoff", 20.0);
            route(&mut b, id, "filter1.cutoff", -20.0);
            assert_eq!(heard(&a), heard(&b), "{id} at {phase}: bit for bit");
            let (la, lb) = (labels(&l, &a), labels(&l, &b));
            let mut negated = la.values.clone();
            negated.swap(n.items.0, n.items.1);
            for d in &n.depths {
                negated[*d] = 1.0 - negated[*d];
            }
            assert_eq!(la.mask, lb.mask);
            for (i, (x, y)) in negated.iter().zip(&lb.values).enumerate() {
                assert!(
                    la.mask[i] == 0 || (x - y).abs() < 1e-6,
                    "{id} at {phase}: row {i}"
                );
            }
        }
    }
}

/// S2: a one-shot MSEG whose restart falls at or after the window renders as the loop within it, and has the loop's
/// label; a shorter one keeps its own.
#[test]
fn a_one_shot_mseg_past_the_window_is_a_loop() {
    let l = OutputLayout::v2();
    for (length, folds) in [(2000.0, true), (1500.0, false)] {
        let mut shot = base();
        set(&mut shot, "mseg1.length", length);
        mseg(&mut shot, &[0.0, 100.0, 30.0], &[30.0, 100.0], &[0.0, 0.0]);
        route(&mut shot, "mseg1", "filter1.cutoff", 30.0);
        set(&mut shot, "mseg1.mode", 1.0);
        let mut looped = shot.clone();
        set(&mut looped, "mseg1.mode", 0.0);
        let (a, b) = (labels(&l, &shot), labels(&l, &looped));
        if folds {
            assert!(
                apart(&heard(&shot), &heard(&looped)) < 1e-6,
                "{length}: one sound"
            );
            assert_one_label(&a, &b, &format!("{length}"));
        } else {
            assert!(
                apart(&heard(&shot), &heard(&looped)) > 1e-3,
                "{length}: heard"
            );
            assert_ne!(a.values, b.values, "{length}");
        }
    }
}
