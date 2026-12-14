//! The mask rules for the seven S2a kinds of layout 2 (lane MSK, S2b; docs/phase-s2b.md): `wt`, `dist`, `comb`,
//! `formant`, `ott`, `chorus`, `mseg`. **Every rule is checked by ear, that is by a render**: the patch is rendered,
//! the masked parameter is moved, and the render is compared.
//!
//! - **Bit for bit** for everything the mask calls `Disabled` or `Dead` with one of the exact reasons ([`EXACT`]):
//!   [`sweep`] moves every such parameter of an S2a module to both ends of its range (and every hidden route that
//!   touches one to another depth) and asserts the stereo render keeps all its bits.
//! - **Within a stated tolerance** for a gauge or a degenerate pair, where the claim is "another parameter gives this
//!   move back" (`wt.am` against `level`, `wt.pm` against `pm_index`, `comb.keytrack` against `semi`, an MSEG's
//!   `velocity` against its route depths): [`TOLERANCE`] of the render's peak, the room float rounding of a product
//!   computed two ways needs (`50 · 0.01` is not `0.5` in `f32`); the moves themselves change the render by far more,
//!   which each test asserts as its control.
//! - A **nuisance** (a lone `wt`'s start phase) changes the samples and not the sound: the level stays within
//!   0.1 dB, the claim v1 makes for `osc.phase`.
//!
//! Every scenario also has a **control**: an unmasked parameter (or the same parameter with the rule's condition
//! lifted) is moved and the render does change, so a rule that masked too much, or a module that never reached the
//! output, cannot pass.

use enth_challenge::model::{PhraseNote, PhraseView};
use enth_challenge::random::{self, Dead, Mask, Visibility, observable_view};
use enth_patch::{
    ModSource, ModuleId, ModuleInstance, ModuleKind, Op, ParamAddr, Patch, Position, Route,
    RouteAddr, apply,
};
use enth_render::{RenderSpec, render};
use proptest::prelude::*;

/// The share of the peak two renders may differ by where a rule says "the same sound from another parameter".
const TOLERANCE: f32 = 1e-4;

/// The reasons whose claim is exact: moving the parameter leaves every bit of the render alone.
const EXACT: [Dead; 10] = [
    Dead::Silent,
    Dead::Unrouted,
    Dead::NoAudioIn,
    Dead::NotWarped,
    Dead::OneCopy,
    Dead::NotMode,
    Dead::Synced,
    Dead::Unsynced,
    Dead::Dry,
    Dead::BeyondPoints,
];

const S2A: [ModuleKind; 7] = [
    ModuleKind::Wt,
    ModuleKind::Dist,
    ModuleKind::Comb,
    ModuleKind::Formant,
    ModuleKind::Ott,
    ModuleKind::Chorus,
    ModuleKind::Mseg,
];

/// One note, C3 at velocity 100, held 400 ms of 700: short, so a sweep of a few hundred renders stays quick.
const NOTE: [PhraseNote; 1] = [PhraseNote {
    key: 48,
    velocity: 100,
    start_ms: 0,
    hold_ms: 400,
}];
const SHORT: PhraseView<'static> = PhraseView {
    notes: &NOTE,
    length_ms: 700,
};

fn id(s: &str) -> ModuleId {
    ModuleId::new(s).unwrap()
}

fn a(s: &str) -> ParamAddr {
    s.parse().unwrap()
}

fn ra(src: &str, dst: &str) -> RouteAddr {
    RouteAddr {
        src: src.parse::<ModSource>().unwrap(),
        dst: a(dst),
    }
}

/// Template 0 (a saw `osc1` through `filter1`, `env1` on the amp; `env2`, `lfo1`, `lfo2` unrouted).
fn starter() -> Patch {
    random::start(random::TEMPLATE_STARTER).unwrap()
}

fn add(p: &mut Patch, name: &str, kind: ModuleKind) {
    let at = Position {
        section: kind.section(),
        index: p.section(kind.section()).len(),
    };
    let module = ModuleInstance::new(id(name), kind);
    apply(p, Op::AddModule { at, module }).unwrap_or_else(|e| panic!("add {name}: {e:?}"));
}

fn set(p: &mut Patch, addr: &str, value: f32) {
    apply(
        p,
        Op::SetParam {
            addr: a(addr),
            value,
        },
    )
    .unwrap_or_else(|e| panic!("set {addr} = {value}: {e:?}"));
}

/// Set an enum parameter by its item key.
fn pick(p: &mut Patch, addr: &str, item: &str) {
    let value = self::item(p, addr, item);
    set(p, addr, value);
}

/// The value of an enum parameter's item.
fn item(p: &Patch, addr: &str, key: &str) -> f32 {
    p.spec(&a(addr))
        .and_then(|s| s.enum_index(key))
        .unwrap_or_else(|| panic!("{addr} has no item {key}")) as f32
}

/// How many parameters a kind has.
fn count(kind: ModuleKind) -> usize {
    kind.params().len()
}

fn enable(p: &mut Patch, name: &str, on: bool) {
    apply(
        p,
        Op::SetEnabled {
            id: id(name),
            enabled: on,
        },
    )
    .unwrap_or_else(|e| panic!("enable {name}: {e:?}"));
}

fn route(p: &mut Patch, src: &str, dst: &str, depth: f32) {
    let index = p.routes.len();
    let route = Route {
        src: src.parse().unwrap(),
        dst: a(dst),
        depth,
    };
    apply(p, Op::InsertRoute { index, route })
        .unwrap_or_else(|e| panic!("route {src} -> {dst}: {e:?}"));
}

fn with(p: &Patch, addr: &str, value: f32) -> Patch {
    let mut q = p.clone();
    set(&mut q, addr, value);
    q
}

fn with_depth(p: &Patch, src: &str, dst: &str, depth: f32) -> Patch {
    let mut q = p.clone();
    apply(
        &mut q,
        Op::SetDepth {
            route: ra(src, dst),
            depth,
        },
    )
    .unwrap();
    q
}

/// The stereo render of `p` under `phrase`, interleaved.
fn sound(p: &Patch, phrase: PhraseView<'_>) -> Vec<f32> {
    render(p, &phrase.performance(), &RenderSpec::default())
        .unwrap_or_else(|e| panic!("render: {e:?}"))
        .interleaved()
}

fn bits(x: &[f32]) -> Vec<u32> {
    x.iter().map(|v| v.to_bits()).collect()
}

/// Whether two patches render the same bits under `phrase` (a `bool`, so a failure prints the claim and not two
/// renders).
fn same(p: &Patch, q: &Patch, phrase: PhraseView<'_>) -> bool {
    bits(&sound(p, phrase)) == bits(&sound(q, phrase))
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |m, v| m.max(v.abs()))
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| f64::from(*v) * f64::from(*v)).sum::<f64>() / x.len() as f64).sqrt()
}

/// The largest sample difference of two renders, as a share of the first one's peak.
fn distance(x: &[f32], y: &[f32]) -> f32 {
    assert_eq!(x.len(), y.len());
    let d = x
        .iter()
        .zip(y)
        .fold(0.0f32, |m, (p, q)| m.max((p - q).abs()));
    d / peak(x)
}

fn vis(m: &Mask, addr: &str) -> Visibility {
    m.param(&a(addr))
        .unwrap_or_else(|| panic!("{addr} missing"))
}

fn expect(p: &Patch, phrase: PhraseView<'_>, cases: &[(&str, Visibility)]) {
    let m = observable_view(p, phrase);
    for (addr, want) in cases {
        assert_eq!(vis(&m, addr), *want, "{addr}");
    }
}

fn is_exact(v: Visibility) -> bool {
    match v {
        Visibility::Disabled => true,
        Visibility::Dead(d) => EXACT.contains(&d) || d == Dead::BeyondPhrase,
        _ => false,
    }
}

/// The two ends of a parameter's range, without its current value.
fn moves(p: &Patch, addr: &ParamAddr) -> Vec<f32> {
    let spec = p.spec(addr).unwrap();
    let now = p.value(addr).unwrap();
    [spec.min(), spec.max()]
        .into_iter()
        .filter(|v| *v != now)
        .collect()
}

/// **The ear.** Every parameter of an S2a module that the mask calls disabled or dead for an exact reason is moved
/// to each end of its range, and every hidden route into or out of an S2a module to another depth; each time the
/// render must keep every bit. Returns how many parameters and routes were moved, so a scenario can assert the sweep
/// was not empty.
fn sweep(p: &Patch, phrase: PhraseView<'_>) -> usize {
    sweep_if_heard(p, phrase, None).expect("the scenario is silent")
}

/// [`sweep`], or `None` for a patch that makes no sound under the phrase (nothing to hear a difference in).
///
/// With `one_end`, each parameter moves to one end of its range, drawn from it, and each route to one depth: half
/// the renders, for the random patches.
fn sweep_if_heard(
    p: &Patch,
    phrase: PhraseView<'_>,
    mut one_end: Option<&mut Draw>,
) -> Option<usize> {
    let base = render(p, &phrase.performance(), &RenderSpec::default())
        .ok()?
        .interleaved();
    if peak(&base) <= 1e-3 {
        return None;
    }
    let base = bits(&base);
    let mask = observable_view(p, phrase);
    let s2a = |id: &ModuleId| p.find(id).is_some_and(|(_, m)| S2A.contains(&m.kind));
    let mut moved = 0;
    for (addr, v) in mask.params() {
        if !is_exact(v) || !addr.module_id().is_some_and(s2a) {
            continue;
        }
        let mut any = false;
        let mut ends = moves(p, addr);
        if let Some(d) = one_end.as_deref_mut()
            && ends.len() == 2
        {
            ends.swap_remove(d.below(2));
        }
        for value in ends {
            let mut q = p.clone();
            // A move the patch refuses (a scope the routes forbid) cannot be heard either.
            if apply(
                &mut q,
                Op::SetParam {
                    addr: addr.clone(),
                    value,
                },
            )
            .is_err()
            {
                continue;
            }
            let Ok(out) = render(&q, &phrase.performance(), &RenderSpec::default()) else {
                continue;
            };
            assert!(
                bits(&out.interleaved()) == base,
                "{addr} is {} but moving it to {value} changed the render",
                v.name()
            );
            any = true;
        }
        moved += usize::from(any);
    }
    for (r, v) in mask.routes() {
        let touches =
            r.dst.module_id().is_some_and(s2a) || matches!(&r.src, ModSource::Module(s) if s2a(s));
        let hidden = matches!(v, Visibility::Disabled | Visibility::Dead(Dead::HiddenEnd));
        if !touches || !hidden {
            continue;
        }
        let now = p
            .routes
            .iter()
            .find(|x| x.src == r.src && x.dst == r.dst)
            .unwrap()
            .depth;
        let mut depths = vec![-now, now * 0.5];
        if let Some(d) = one_end.as_deref_mut() {
            depths.swap_remove(d.below(2));
        }
        for depth in depths {
            let mut q = p.clone();
            apply(
                &mut q,
                Op::SetDepth {
                    route: r.clone(),
                    depth,
                },
            )
            .unwrap();
            assert!(
                bits(&sound(&q, phrase)) == base,
                "route {} -> {} is {} but depth {depth} changed the render",
                r.src,
                r.dst,
                v.name()
            );
        }
        moved += 1;
    }
    Some(moved)
}

/// The control: moving `addr` to `value` is heard, and the mask says so.
fn heard(p: &Patch, phrase: PhraseView<'_>, addr: &str, value: f32) {
    let m = observable_view(p, phrase);
    assert_eq!(vis(&m, addr), Visibility::Observable, "{addr}");
    assert!(
        !same(p, &with(p, addr, value), phrase),
        "{addr} is observable but moving it to {value} changed nothing"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// A module that is off
// ---------------------------------------------------------------------------------------------------------------

/// Template 0 plus one module of each of the seven kinds, with routes onto and out of them.
fn all_seven() -> Patch {
    let mut p = starter();
    add(&mut p, "wt1", ModuleKind::Wt);
    add(&mut p, "comb1", ModuleKind::Comb);
    add(&mut p, "formant1", ModuleKind::Formant);
    add(&mut p, "dist1", ModuleKind::Dist);
    add(&mut p, "ott1", ModuleKind::Ott);
    add(&mut p, "chorus1", ModuleKind::Chorus);
    add(&mut p, "mseg1", ModuleKind::Mseg);
    route(&mut p, "osc1", "wt1.pm", 100.0);
    route(&mut p, "lfo1", "wt1.position", 40.0);
    route(&mut p, "lfo1", "dist1.drive", 30.0);
    route(&mut p, "lfo1", "formant1.f1", 30.0);
    route(&mut p, "lfo1", "comb1.semi", 10.0);
    route(&mut p, "mseg1", "filter1.cutoff", 40.0);
    route(&mut p, "mseg1", "wt1.pm_index", 40.0);
    p
}

#[test]
fn a_module_that_is_off_hides_everything_it_has_and_every_route_that_ends_on_it() {
    let on = all_seven();
    let mut off = on.clone();
    for name in [
        "wt1", "comb1", "formant1", "dist1", "ott1", "chorus1", "mseg1",
    ] {
        enable(&mut off, name, false);
    }
    let m = observable_view(&off, SHORT);
    for (_, module) in off.modules() {
        if !S2A.contains(&module.kind) {
            continue;
        }
        for spec in module.kind.params() {
            let addr = ParamAddr::module(module.id.clone(), spec.key).unwrap();
            assert_eq!(m.param(&addr), Some(Visibility::Disabled), "{addr}");
        }
    }
    for (src, dst) in [
        ("osc1", "wt1.pm"),
        ("lfo1", "wt1.position"),
        ("lfo1", "dist1.drive"),
        ("lfo1", "formant1.f1"),
        ("lfo1", "comb1.semi"),
        ("mseg1", "filter1.cutoff"),
        ("mseg1", "wt1.pm_index"),
    ] {
        assert_eq!(
            m.route(&ra(src, dst)),
            Some(Visibility::Disabled),
            "{src} -> {dst}"
        );
    }
    // Its only routes end on modules that are off, so the LFO drives nothing.
    assert_eq!(vis(&m, "lfo1.rate"), Visibility::Dead(Dead::Unrouted));
    // Every parameter of the seven modules, and the 7 routes.
    assert_eq!(S2A.iter().map(|k| count(*k)).sum::<usize>(), 117);
    assert_eq!(sweep(&off, SHORT), 117 + 7);
    // With the seven off, the patch is template 0 again, bit for bit.
    assert!(same(&off, &starter(), SHORT));

    // The control: switched on, each is heard.
    for (addr, value) in [
        ("wt1.position", 60.0),
        ("comb1.feedback", 90.0),
        ("formant1.f2", 800.0),
        ("dist1.drive", 30.0),
        ("ott1.depth", 100.0),
        ("chorus1.depth", 100.0),
        ("mseg1.level2", 20.0),
    ] {
        heard(&on, SHORT, addr, value);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// A silent generator, and one that feeds an audio route
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn a_silent_wt_with_no_audio_route_leaving_it_hides_all_but_its_level() {
    let mut p = starter();
    add(&mut p, "wt1", ModuleKind::Wt);
    set(&mut p, "wt1.level", 0.0);
    route(&mut p, "lfo1", "wt1.position", 50.0);
    route(&mut p, "osc1", "wt1.am", 50.0);
    let m = observable_view(&p, SHORT);
    for spec in ModuleKind::Wt.params() {
        let want = if spec.key == "level" {
            Visibility::Observable
        } else {
            Visibility::Dead(Dead::Silent)
        };
        assert_eq!(vis(&m, &format!("wt1.{}", spec.key)), want, "{}", spec.key);
    }
    // Routes that end on its hidden parameters are hidden with them, the audio route too.
    assert_eq!(
        m.route(&ra("lfo1", "wt1.position")),
        Some(Visibility::Dead(Dead::HiddenEnd))
    );
    assert_eq!(
        m.route(&ra("osc1", "wt1.am")),
        Some(Visibility::Dead(Dead::HiddenEnd))
    );
    assert_eq!(vis(&m, "lfo1.rate"), Visibility::Dead(Dead::Unrouted));
    assert_eq!(sweep(&p, SHORT), count(ModuleKind::Wt) - 1 + 2);
    heard(&p, SHORT, "wt1.level", 60.0);
}

/// `osc2` (a sine at level 0) phase-modulates `wt1`; `osc1` is off, so `wt1` is all that sounds.
fn fm_pair() -> Patch {
    let mut p = starter();
    enable(&mut p, "osc1", false);
    enable(&mut p, "osc2", true);
    set(&mut p, "osc2.level", 0.0);
    pick(&mut p, "osc2.wave", "sine");
    add(&mut p, "wt1", ModuleKind::Wt);
    set(&mut p, "wt1.pm_index", 3.0);
    route(&mut p, "osc2", "wt1.pm", 100.0);
    p
}

#[test]
fn a_silent_generator_that_feeds_an_audio_route_stays_heard() {
    let p = fm_pair();
    expect(
        &p,
        SHORT,
        &[
            // The modulator: silent in the voice, heard through the carrier. It is not the level gauge; the carrier is.
            ("osc2.semi", Visibility::Observable),
            ("osc2.fine", Visibility::Observable),
            ("osc2.wave", Visibility::Observable),
            ("osc2.level", Visibility::Observable),
            ("wt1.level", Visibility::Gauge),
            ("wt1.pm_index", Visibility::Observable),
            ("wt1.pm", Visibility::Gauge),
            // Against its modulator the carrier's start phase is the timbre.
            ("wt1.phase", Visibility::Observable),
            ("wt1.phase_mode", Visibility::Observable),
            ("wt1.seed", Visibility::Nuisance),
        ],
    );
    let m = observable_view(&p, SHORT);
    assert_eq!(m.route(&ra("osc2", "wt1.pm")), Some(Visibility::Observable));
    heard(&p, SHORT, "osc2.semi", 12.0);
    heard(&p, SHORT, "osc2.wave", item(&p, "osc2.wave", "saw"));
    heard(&p, SHORT, "osc2.level", 50.0);
    heard(&p, SHORT, "wt1.pm_index", 6.0);
    heard(&p, SHORT, "wt1.phase", 90.0);
    assert!(
        !same(&p, &with_depth(&p, "osc2", "wt1.pm", 40.0), SHORT),
        "the audio route's depth is heard"
    );

    // A wt as the silent feeder, through a chain: wt2 (level 0) -> wt1.pm, and osc2 -> wt2.pm.
    let mut chain = p.clone();
    // Four generators at most: the noise (off) makes room.
    apply(&mut chain, Op::RemoveModule { id: id("noise1") }).unwrap();
    add(&mut chain, "wt2", ModuleKind::Wt);
    set(&mut chain, "wt2.level", 0.0);
    set(&mut chain, "wt2.semi", 7.0);
    set(&mut chain, "wt2.pm_index", 2.0);
    apply(
        &mut chain,
        Op::RemoveRoute {
            route: ra("osc2", "wt1.pm"),
        },
    )
    .unwrap();
    route(&mut chain, "wt2", "wt1.pm", 100.0);
    route(&mut chain, "osc2", "wt2.pm", 100.0);
    expect(
        &chain,
        SHORT,
        &[
            ("wt2.position", Visibility::Observable),
            ("wt2.semi", Visibility::Observable),
            ("wt2.pm_index", Visibility::Observable),
            // The AM gain comes before the pre-level tap: on a feeder it is the amount it feeds.
            ("wt2.am", Visibility::Observable),
            ("osc2.semi", Visibility::Observable),
            ("wt1.level", Visibility::Gauge),
        ],
    );
    heard(&chain, SHORT, "wt2.position", 70.0);
    heard(&chain, SHORT, "wt2.am", 40.0);
    heard(&chain, SHORT, "osc2.semi", 12.0);
    // On each of the two wts: warp_amount, detune, blend and spread.
    assert_eq!(sweep(&chain, SHORT), 8);

    // The route's depth at 0, the source of the route off, or the carrier silent: nothing is fed, and the old rule
    // holds.
    let unfed = with_depth(&p, "osc2", "wt1.pm", 0.0);
    expect(
        &unfed,
        SHORT,
        &[
            ("osc2.semi", Visibility::Dead(Dead::Silent)),
            ("osc2.level", Visibility::Gauge),
            ("wt1.pm_index", Visibility::Dead(Dead::NoAudioIn)),
            ("wt1.pm", Visibility::Dead(Dead::NoAudioIn)),
            ("wt1.phase", Visibility::Nuisance),
        ],
    );
    // warp_amount, pm, pm_index, detune, blend, spread.
    assert_eq!(sweep(&unfed, SHORT), 6);
    let mut silent_carrier = chain.clone();
    set(&mut silent_carrier, "wt1.level", 0.0);
    enable(&mut silent_carrier, "osc1", true);
    expect(
        &silent_carrier,
        SHORT,
        &[
            ("wt1.position", Visibility::Dead(Dead::Silent)),
            ("wt2.position", Visibility::Dead(Dead::Silent)),
            ("wt2.am", Visibility::Dead(Dead::Silent)),
            ("osc2.semi", Visibility::Dead(Dead::Silent)),
        ],
    );
    // Both wts' parameters but their levels, and the two audio routes.
    assert_eq!(
        sweep(&silent_carrier, SHORT),
        2 * (count(ModuleKind::Wt) - 1) + 2
    );
    let saw = item(&silent_carrier, "osc2.wave", "saw");
    for (addr, value) in [("osc2.semi", 12.0), ("osc2.wave", saw), ("osc2.fine", 50.0)] {
        assert!(
            same(&silent_carrier, &with(&silent_carrier, addr, value), SHORT),
            "{addr}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// wt: mode-dependent parameters, the gauges, the nuisances
// ---------------------------------------------------------------------------------------------------------------

/// Template 0 plus a `wt` beside `osc1`, at a table position with some harmonics.
fn osc_and_wt() -> Patch {
    let mut p = starter();
    add(&mut p, "wt1", ModuleKind::Wt);
    set(&mut p, "wt1.position", 60.0);
    set(&mut p, "wt1.semi", 7.0);
    p
}

#[test]
fn wt_parameters_that_need_a_warp_an_input_or_unison_copies() {
    let p = osc_and_wt();
    expect(
        &p,
        SHORT,
        &[
            ("wt1.warp_amount", Visibility::Dead(Dead::NotWarped)),
            ("wt1.pm_index", Visibility::Dead(Dead::NoAudioIn)),
            ("wt1.pm", Visibility::Dead(Dead::NoAudioIn)),
            ("wt1.detune", Visibility::Dead(Dead::OneCopy)),
            ("wt1.blend", Visibility::Dead(Dead::OneCopy)),
            ("wt1.spread", Visibility::Dead(Dead::OneCopy)),
            ("wt1.am", Visibility::Gauge),
            ("wt1.level", Visibility::Observable),
            ("wt1.warp", Visibility::Observable),
            ("wt1.unison", Visibility::Observable),
            ("wt1.table", Visibility::Observable),
            ("wt1.feedback", Visibility::Observable),
            ("wt1.phase", Visibility::Nuisance),
            ("wt1.phase_mode", Visibility::Nuisance),
            ("wt1.seed", Visibility::Nuisance),
        ],
    );
    assert_eq!(sweep(&p, SHORT), 6);

    // A control route onto a dead parameter does not make its modulator live.
    let mut q = p.clone();
    route(&mut q, "lfo1", "wt1.pm_index", 50.0);
    route(&mut q, "lfo2", "wt1.warp_amount", 50.0);
    let m = observable_view(&q, SHORT);
    assert_eq!(
        m.route(&ra("lfo1", "wt1.pm_index")),
        Some(Visibility::Dead(Dead::HiddenEnd))
    );
    assert_eq!(vis(&m, "lfo1.rate"), Visibility::Dead(Dead::Unrouted));
    assert_eq!(vis(&m, "lfo2.rate"), Visibility::Dead(Dead::Unrouted));
    assert_eq!(sweep(&q, SHORT), 6 + 2);
    assert!(same(&q, &p, SHORT));

    // The controls: with a warp, with an input, with copies.
    let mut warped = p.clone();
    pick(&mut warped, "wt1.warp", "bend");
    heard(&warped, SHORT, "wt1.warp_amount", 60.0);
    let mut fed = p.clone();
    route(&mut fed, "osc1", "wt1.pm", 100.0);
    heard(&fed, SHORT, "wt1.pm_index", 5.0);
    let mut three = p.clone();
    set(&mut three, "wt1.unison", 3.0);
    heard(&three, SHORT, "wt1.detune", 60.0);
    heard(&three, SHORT, "wt1.blend", 30.0);
    heard(&three, SHORT, "wt1.spread", 100.0);

    // Two copies are both side copies: the blend weighs nothing.
    let mut two = p.clone();
    set(&mut two, "wt1.unison", 2.0);
    expect(
        &two,
        SHORT,
        &[
            ("wt1.blend", Visibility::Dead(Dead::OneCopy)),
            ("wt1.detune", Visibility::Observable),
            ("wt1.spread", Visibility::Observable),
        ],
    );
    // warp_amount, pm, pm_index and the blend.
    assert_eq!(sweep(&two, SHORT), 4);
    heard(&two, SHORT, "wt1.detune", 60.0);
}

#[test]
fn wt_am_without_an_input_is_a_second_level_and_pm_is_a_trim_on_pm_index() {
    // am: no audio route into it and none leaving the wt, so the gain `am/100` and the level multiply.
    let p = osc_and_wt();
    let base = sound(&p, SHORT);
    let by_am = sound(&with(&p, "wt1.am", 50.0), SHORT);
    let by_level = sound(&with(&p, "wt1.level", 50.0), SHORT);
    assert!(distance(&base, &by_am) > 0.05, "the control: am is heard");
    assert!(
        distance(&by_am, &by_level) <= TOLERANCE,
        "am 50 % is not level 50 %: {}",
        distance(&by_am, &by_level)
    );
    // With an audio route into am it is the gain the input swings around: heard, and no longer a level.
    let mut ring = p.clone();
    route(&mut ring, "osc1", "wt1.am", 60.0);
    heard(&ring, SHORT, "wt1.am", 0.0);
    let ring_am = sound(&with(&ring, "wt1.am", 50.0), SHORT);
    let ring_level = sound(&with(&ring, "wt1.level", 50.0), SHORT);
    assert!(distance(&ring_am, &ring_level) > 0.05);

    // pm: the phase moves by `pm_index · pm/100 · input`.
    let fm = fm_pair();
    assert_eq!(
        observable_view(&fm, SHORT).param(&a("wt1.pm")),
        Some(Visibility::Gauge)
    );
    let base = sound(&fm, SHORT);
    let by_trim = sound(&with(&fm, "wt1.pm", 50.0), SHORT);
    let by_index = sound(&with(&fm, "wt1.pm_index", 1.5), SHORT);
    assert!(distance(&base, &by_trim) > 0.05, "the control: pm is heard");
    assert!(
        distance(&by_trim, &by_index) <= TOLERANCE,
        "pm 50 % is not half the index: {}",
        distance(&by_trim, &by_index)
    );
}

#[test]
fn a_lone_wts_start_phase_changes_the_samples_and_not_the_sound() {
    let mut p = starter();
    enable(&mut p, "osc1", false);
    add(&mut p, "wt1", ModuleKind::Wt);
    set(&mut p, "wt1.position", 60.0);
    expect(
        &p,
        SHORT,
        &[
            ("wt1.phase", Visibility::Nuisance),
            ("wt1.phase_mode", Visibility::Nuisance),
            ("wt1.seed", Visibility::Nuisance),
            ("wt1.level", Visibility::Gauge),
        ],
    );
    let base = sound(&p, SHORT);
    for phase in [90.0, 180.0, 270.0] {
        let moved = sound(&with(&p, "wt1.phase", phase), SHORT);
        let differs = moved
            .iter()
            .zip(&base)
            .any(|(x, y)| x.to_bits() != y.to_bits());
        assert!(differs, "phase {phase} moved nothing");
        // 0.1 dB is a factor of 1.0116.
        let ratio = rms(&moved) / rms(&base);
        assert!(
            (ratio - 1.0).abs() < 0.0116,
            "phase {phase}: the level moved by a factor of {ratio}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// dist, comb, formant, ott, chorus
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn dist_bits_rate_and_oversampling_belong_to_their_modes() {
    use Visibility::Observable;
    let not_mode = Visibility::Dead(Dead::NotMode);
    let mut p = starter();
    add(&mut p, "dist1", ModuleKind::Dist);
    set(&mut p, "dist1.drive", 24.0);
    for mode in [
        "soft",
        "hard",
        "asymmetric",
        "sine_fold",
        "triangle_fold",
        "bitcrush",
        "downsample",
    ] {
        let mut q = p.clone();
        pick(&mut q, "dist1.mode", mode);
        let digital = mode == "bitcrush" || mode == "downsample";
        let bits_want = if mode == "bitcrush" {
            Observable
        } else {
            not_mode
        };
        let rate_want = if mode == "downsample" {
            Observable
        } else {
            not_mode
        };
        let over_want = if digital { not_mode } else { Observable };
        expect(
            &q,
            SHORT,
            &[
                ("dist1.bits", bits_want),
                ("dist1.rate", rate_want),
                ("dist1.oversample", over_want),
                ("dist1.drive", Observable),
                ("dist1.mode", Observable),
            ],
        );
        assert_eq!(sweep(&q, SHORT), 2, "{mode}");
        // The controls.
        if mode == "bitcrush" {
            heard(&q, SHORT, "dist1.bits", 3.0);
        } else if mode == "downsample" {
            heard(&q, SHORT, "dist1.rate", 1_000.0);
        } else {
            heard(&q, SHORT, "dist1.oversample", 0.0);
        }
    }
}

/// Lane VOX's hidden `vocal` (outside `sweep`'s S2a kinds, so checked here by hand): its levels weight the parallel
/// bank, so the cascade never reads them; by ear, each level at either end of its range keeps every bit there, and is
/// heard in the parallel structure.
#[test]
fn the_vocal_levels_belong_to_its_parallel_structure() {
    use Visibility::Observable;
    let not_mode = Visibility::Dead(Dead::NotMode);
    let mut p = starter();
    add(&mut p, "vocal1", ModuleKind::Vocal);
    for structure in ["parallel", "cascade"] {
        let mut q = p.clone();
        pick(&mut q, "vocal1.structure", structure);
        let cascade = structure == "cascade";
        let want = if cascade { not_mode } else { Observable };
        expect(
            &q,
            SHORT,
            &[
                ("vocal1.level1", want),
                ("vocal1.level2", want),
                ("vocal1.level3", want),
                ("vocal1.f3", Observable),
                ("vocal1.structure", Observable),
            ],
        );
        let base = sound(&q, SHORT);
        for addr in ["vocal1.level1", "vocal1.level2", "vocal1.level3"] {
            for v in moves(&q, &a(addr)) {
                let moved = sound(&with(&q, addr, v), SHORT);
                assert_eq!(
                    bits(&moved) == bits(&base),
                    cascade,
                    "{structure}: {addr} = {v}"
                );
            }
        }
    }
}

#[test]
fn an_effect_at_mix_zero_hides_all_but_its_mix() {
    let dry = Visibility::Dead(Dead::Dry);
    for (name, kind, wet_addr, wet_value) in [
        ("dist1", ModuleKind::Dist, "dist1.drive", 30.0),
        ("comb1", ModuleKind::Comb, "comb1.feedback", 90.0),
        ("formant1", ModuleKind::Formant, "formant1.f2", 800.0),
        ("ott1", ModuleKind::Ott, "ott1.depth", 100.0),
        ("chorus1", ModuleKind::Chorus, "chorus1.depth", 100.0),
    ] {
        let mut p = starter();
        add(&mut p, name, kind);
        let wet = p.clone();
        set(&mut p, &format!("{name}.mix"), 0.0);
        let m = observable_view(&p, SHORT);
        for spec in kind.params() {
            let want = if spec.key == "mix" {
                Visibility::Observable
            } else {
                dry
            };
            assert_eq!(
                vis(&m, &format!("{name}.{}", spec.key)),
                want,
                "{name}.{}",
                spec.key
            );
        }
        assert_eq!(sweep(&p, SHORT), kind.params().len() - 1, "{name}");
        // At mix 0 the effect returns its input: the patch is template 0, bit for bit.
        assert!(same(&p, &starter(), SHORT), "{name}");
        // The controls: the mix itself, and the same parameter with the effect wet.
        heard(&p, SHORT, &format!("{name}.mix"), 100.0);
        heard(&wet, SHORT, wet_addr, wet_value);
    }

    // A route on the mix opens it: nothing is dry.
    let mut p = starter();
    add(&mut p, "dist1", ModuleKind::Dist);
    set(&mut p, "dist1.mix", 0.0);
    route(&mut p, "lfo1", "dist1.mix", 80.0);
    heard(&p, SHORT, "dist1.drive", 30.0);
}

#[test]
fn chorus_rate_and_beats_follow_sync() {
    let mut p = starter();
    add(&mut p, "chorus1", ModuleKind::Chorus);
    set(&mut p, "chorus1.rate", 4.0);
    expect(
        &p,
        SHORT,
        &[
            ("chorus1.rate", Visibility::Observable),
            ("chorus1.beats", Visibility::Dead(Dead::Unsynced)),
            ("chorus1.sync", Visibility::Observable),
        ],
    );
    assert_eq!(sweep(&p, SHORT), 1);
    heard(&p, SHORT, "chorus1.rate", 9.0);

    let mut synced = p.clone();
    set(&mut synced, "chorus1.sync", 1.0);
    pick(&mut synced, "chorus1.beats", "eighth");
    expect(
        &synced,
        SHORT,
        &[
            ("chorus1.rate", Visibility::Dead(Dead::Synced)),
            ("chorus1.beats", Visibility::Observable),
        ],
    );
    assert_eq!(sweep(&synced, SHORT), 1);
    let sixteenth = item(&synced, "chorus1.beats", "sixteenth");
    heard(&synced, SHORT, "chorus1.beats", sixteenth);
}

#[test]
fn comb_keytrack_under_one_key_is_a_semi_move() {
    let mut p = starter();
    add(&mut p, "comb1", ModuleKind::Comb);
    set(&mut p, "comb1.feedback", 85.0);
    expect(
        &p,
        SHORT,
        &[
            ("comb1.keytrack", Visibility::Dead(Dead::NeedsOctave)),
            ("comb1.semi", Visibility::Observable),
        ],
    );
    // f = 261.63 Hz · 2^((semi + keytrack · (key − 60)) / 12): at C3 (key 48), 12 below the reference, keytrack
    // 100 → 50 % raises the comb by 6 semitones, which is semi 0 → +6.
    let base = sound(&p, SHORT);
    let by_keytrack = sound(&with(&p, "comb1.keytrack", 50.0), SHORT);
    let by_semi = sound(&with(&p, "comb1.semi", 6.0), SHORT);
    assert!(
        distance(&base, &by_keytrack) > 0.05,
        "the control: keytrack moves the comb"
    );
    assert!(
        distance(&by_keytrack, &by_semi) <= TOLERANCE,
        "keytrack 50 % at C3 is not semi +6: {}",
        distance(&by_keytrack, &by_semi)
    );
    // Two notes an octave apart tell them apart.
    let octave = enth_challenge::phrases::phrase(enth_challenge::phrases::OCTAVE_PAIR).unwrap();
    assert_eq!(
        random::observable(&p, octave).param(&a("comb1.keytrack")),
        Some(Visibility::Observable)
    );
}

// ---------------------------------------------------------------------------------------------------------------
// mseg
// ---------------------------------------------------------------------------------------------------------------

/// Template 0 plus an MSEG on the filter's cutoff: unsynced, 300 ms, four points at 0, 30, 60 and 100 %.
fn with_mseg() -> Patch {
    let mut p = starter();
    add(&mut p, "mseg1", ModuleKind::Mseg);
    set(&mut p, "mseg1.sync", 0.0);
    set(&mut p, "mseg1.length", 300.0);
    set(&mut p, "mseg1.points", 4.0);
    for (n, time, level, curve) in [
        (1, 0.0, 10.0, 40.0),
        (2, 30.0, 100.0, 0.0),
        (3, 60.0, 30.0, -30.0),
        (4, 100.0, 70.0, 20.0),
    ] {
        set(&mut p, &format!("mseg1.time{n}"), time);
        set(&mut p, &format!("mseg1.level{n}"), level);
        set(&mut p, &format!("mseg1.curve{n}"), curve);
    }
    set(&mut p, "filter1.cutoff", 400.0);
    route(&mut p, "mseg1", "filter1.cutoff", 60.0);
    p
}

#[test]
fn mseg_points_beyond_points_are_dead() {
    let p = with_mseg();
    let m = observable_view(&p, SHORT);
    for n in 1..=16 {
        for field in ["time", "level", "curve"] {
            let addr = format!("mseg1.{field}{n}");
            let want = if n > 4 {
                Visibility::Dead(Dead::BeyondPoints)
            } else if n == 4 && field == "curve" {
                // The last point is at 100 %: the loop has no room to head back.
                Visibility::Dead(Dead::NotMode)
            } else {
                Visibility::Observable
            };
            assert_eq!(vis(&m, &addr), want, "{addr}");
        }
    }
    // 12 points of 3, the last curve, `beats` (unsynced) and the two loop points (not a sustain loop).
    assert_eq!(sweep(&p, SHORT), 36 + 1 + 1 + 2);
    for (addr, value) in [
        ("mseg1.level2", 20.0),
        ("mseg1.time3", 90.0),
        ("mseg1.curve3", 100.0),
        ("mseg1.level4", 0.0),
        // The first point's time is heard: the output holds point 1's level until it.
        ("mseg1.time1", 25.0),
        ("mseg1.points", 3.0),
    ] {
        heard(&p, SHORT, addr, value);
    }
    // One more point in use: point 5 is heard.
    let five = with(&with(&p, "mseg1.time4", 80.0), "mseg1.points", 5.0);
    heard(&five, SHORT, "mseg1.level5", 90.0);
}

#[test]
fn mseg_parameters_that_belong_to_a_mode_or_to_sync() {
    use Visibility::Observable;
    let not_mode = Visibility::Dead(Dead::NotMode);
    let p = with_mseg();
    // Unsynced loop, the last point at 100 %.
    expect(
        &p,
        SHORT,
        &[
            ("mseg1.length", Observable),
            ("mseg1.beats", Visibility::Dead(Dead::Unsynced)),
            ("mseg1.loop_start", not_mode),
            ("mseg1.loop_end", not_mode),
            ("mseg1.curve4", not_mode),
            ("mseg1.velocity", Visibility::Dead(Dead::OneVelocity)),
            ("mseg1.mode", Observable),
            ("mseg1.polarity", Visibility::Gauge),
            ("mseg1.phase", Observable),
            ("mseg1.points", Observable),
        ],
    );
    heard(&p, SHORT, "mseg1.length", 150.0);

    // A loop whose last point sits before the end heads back to point 1 on that point's curve.
    let early = with(&p, "mseg1.time4", 80.0);
    heard(&early, SHORT, "mseg1.curve4", -90.0);

    // Synced: the length is the beats'.
    let mut synced = p.clone();
    set(&mut synced, "mseg1.sync", 1.0);
    pick(&mut synced, "mseg1.beats", "eighth");
    expect(
        &synced,
        SHORT,
        &[
            ("mseg1.length", Visibility::Dead(Dead::Synced)),
            ("mseg1.beats", Observable),
        ],
    );
    assert_eq!(sweep(&synced, SHORT), 36 + 1 + 1 + 2);
    let quarter = item(&synced, "mseg1.beats", "quarter");
    heard(&synced, SHORT, "mseg1.beats", quarter);

    // A one-shot holds its last level: the last curve is dead wherever the last point sits.
    let mut one_shot = early.clone();
    pick(&mut one_shot, "mseg1.mode", "one_shot");
    expect(
        &one_shot,
        SHORT,
        &[
            ("mseg1.curve4", not_mode),
            ("mseg1.loop_start", not_mode),
            ("mseg1.curve3", Observable),
        ],
    );
    assert_eq!(sweep(&one_shot, SHORT), 36 + 1 + 1 + 2);

    // A sustain loop reads its loop points.
    let mut sustain = early.clone();
    pick(&mut sustain, "mseg1.mode", "sustain_loop");
    set(&mut sustain, "mseg1.loop_start", 2.0);
    set(&mut sustain, "mseg1.loop_end", 3.0);
    expect(
        &sustain,
        SHORT,
        &[
            ("mseg1.loop_start", Observable),
            ("mseg1.loop_end", Observable),
            ("mseg1.curve4", not_mode),
        ],
    );
    assert_eq!(sweep(&sustain, SHORT), 36 + 1 + 1);
    heard(&sustain, SHORT, "mseg1.loop_start", 1.0);

    // A global MSEG ignores velocity.
    let mut global = p.clone();
    pick(&mut global, "mseg1.scope", "global");
    set(&mut global, "mseg1.velocity", 50.0);
    expect(&global, SHORT, &[("mseg1.velocity", not_mode)]);
    assert_eq!(sweep(&global, SHORT), 36 + 1 + 1 + 2 + 1);
}

#[test]
fn mseg_velocity_under_one_velocity_is_a_depth_move() {
    // The output is scaled by `1 − velocity/100 · (1 − note velocity)`: at velocity 100 of 127 and an amount of
    // 100 %, by 100/127, which the route's depth gives back.
    let p = with_mseg();
    expect(
        &p,
        SHORT,
        &[("mseg1.velocity", Visibility::Dead(Dead::OneVelocity))],
    );
    let base = sound(&p, SHORT);
    let by_velocity = sound(&with(&p, "mseg1.velocity", 100.0), SHORT);
    let by_depth = sound(
        &with_depth(&p, "mseg1", "filter1.cutoff", 60.0 * 100.0 / 127.0),
        SHORT,
    );
    assert!(
        distance(&base, &by_velocity) > 0.01,
        "the control: the velocity amount is heard"
    );
    assert!(
        distance(&by_velocity, &by_depth) <= TOLERANCE,
        "velocity 100 % is not depth x 100/127: {}",
        distance(&by_velocity, &by_depth)
    );
    let octave = enth_challenge::phrases::phrase(enth_challenge::phrases::OCTAVE_PAIR).unwrap();
    assert_eq!(
        random::observable(&p, octave).param(&a("mseg1.velocity")),
        Some(Visibility::Observable)
    );
}

#[test]
fn mseg_points_the_phrase_ends_before_reaching_are_dead() {
    // A 5 s shape under a 700 ms phrase: 14.2 % of it is played (with the 10 ms margin). Points at 0, 5, 10, 30, 60
    // and 90 %: the segment towards point 4 is playing when the render ends.
    let beyond = Visibility::Dead(Dead::BeyondPhrase);
    for mode in ["one_shot", "loop"] {
        let mut p = with_mseg();
        pick(&mut p, "mseg1.mode", mode);
        set(&mut p, "mseg1.length", 5_000.0);
        set(&mut p, "mseg1.points", 6.0);
        for (n, time, level) in [
            (1, 0.0, 10.0),
            (2, 5.0, 100.0),
            (3, 10.0, 30.0),
            (4, 30.0, 90.0),
            (5, 60.0, 20.0),
            (6, 90.0, 70.0),
        ] {
            set(&mut p, &format!("mseg1.time{n}"), time);
            set(&mut p, &format!("mseg1.level{n}"), level);
        }
        expect(
            &p,
            SHORT,
            &[
                ("mseg1.level3", Visibility::Observable),
                ("mseg1.curve3", Visibility::Observable),
                ("mseg1.time4", Visibility::Observable),
                ("mseg1.level4", Visibility::Observable),
                ("mseg1.curve4", beyond),
                ("mseg1.time5", beyond),
                ("mseg1.level5", beyond),
                ("mseg1.curve5", beyond),
                ("mseg1.time6", beyond),
                ("mseg1.level6", beyond),
                ("mseg1.curve6", beyond),
                ("mseg1.time7", Visibility::Dead(Dead::BeyondPoints)),
            ],
        );
        // 7 beyond the phrase, 30 beyond `points`, `beats` and the two loop points.
        assert_eq!(sweep(&p, SHORT), 7 + 30 + 1 + 2, "{mode}");
        heard(&p, SHORT, "mseg1.level4", 40.0);
        heard(&p, SHORT, "mseg1.time4", 20.0);
        heard(&p, SHORT, "mseg1.level3", 60.0);

        // The controls: a shape the phrase plays through, a start phase, a route on the length. None hides a point.
        let short = with(&p, "mseg1.length", 600.0);
        heard(&short, SHORT, "mseg1.level5", 80.0);
        let phased = with(&p, "mseg1.phase", 180.0);
        heard(&phased, SHORT, "mseg1.level5", 80.0);
        let mut routed = p.clone();
        route(&mut routed, "lfo1", "mseg1.length", -100.0);
        expect(&routed, SHORT, &[("mseg1.level5", Visibility::Observable)]);
    }
}

/// **A limit of the rule, for lanes LAY and DS2.** The first point past the reach stays observable, but with a
/// straight segment towards it only its direction is heard: two (time, level) pairs on one line from the point
/// before give one sound. The mask cannot name which of the two is the label; a sampler that wants one label per
/// sound keeps the shape inside the phrase (`length` at most the render's), or fixes such a point's time.
#[test]
fn a_point_past_the_reach_is_heard_only_as_a_slope() {
    let mut p = with_mseg();
    pick(&mut p, "mseg1.mode", "one_shot");
    set(&mut p, "mseg1.length", 5_000.0);
    // Point 3 at (10 %, 30) with a straight segment to point 4 at (30 %, 90): 3 per percent. 14.2 % is played.
    for (addr, value) in [
        ("mseg1.time2", 5.0),
        ("mseg1.time3", 10.0),
        ("mseg1.curve3", 0.0),
        ("mseg1.time4", 30.0),
        ("mseg1.level4", 90.0),
    ] {
        set(&mut p, addr, value);
    }
    expect(
        &p,
        SHORT,
        &[
            ("mseg1.time4", Visibility::Observable),
            ("mseg1.level4", Visibility::Observable),
        ],
    );
    // (20 %, 60) is on the same line.
    let twin = with(&with(&p, "mseg1.time4", 20.0), "mseg1.level4", 60.0);
    let (a, b) = (sound(&p, SHORT), sound(&twin, SHORT));
    assert!(
        distance(&a, &b) <= TOLERANCE,
        "two points on one line differ by {}",
        distance(&a, &b)
    );
    // Each alone is heard (the control).
    heard(&p, SHORT, "mseg1.time4", 20.0);
    heard(&p, SHORT, "mseg1.level4", 60.0);
}

/// A sustain loop only ever jumps back, so the same bound holds: held on point 2 (the one sustain shape the priors
/// v2 table draws, `loop_start` = `loop_end` = 2) or looping, it never reaches what a loop or a one-shot would not.
#[test]
fn a_sustain_loops_points_the_phrase_ends_before_reaching_are_dead() {
    let beyond = Visibility::Dead(Dead::BeyondPhrase);
    for (loop_start, loop_end) in [(2.0, 2.0), (1.0, 3.0), (5.0, 6.0)] {
        let mut p = with_mseg();
        pick(&mut p, "mseg1.mode", "sustain_loop");
        set(&mut p, "mseg1.length", 5_000.0);
        set(&mut p, "mseg1.points", 6.0);
        set(&mut p, "mseg1.loop_start", loop_start);
        set(&mut p, "mseg1.loop_end", loop_end);
        for (n, time, level) in [
            (1, 0.0, 10.0),
            (2, 3.0, 100.0),
            (3, 10.0, 30.0),
            (4, 30.0, 90.0),
            (5, 60.0, 20.0),
            (6, 90.0, 70.0),
        ] {
            set(&mut p, &format!("mseg1.time{n}"), time);
            set(&mut p, &format!("mseg1.level{n}"), level);
        }
        expect(
            &p,
            SHORT,
            &[
                ("mseg1.level2", Visibility::Observable),
                ("mseg1.level4", Visibility::Observable),
                ("mseg1.curve4", beyond),
                ("mseg1.level5", beyond),
                ("mseg1.time6", beyond),
                ("mseg1.loop_start", Visibility::Observable),
            ],
        );
        // 7 beyond the phrase, 30 beyond `points`, `beats`.
        assert_eq!(sweep(&p, SHORT), 7 + 30 + 1, "{loop_start} to {loop_end}");
        heard(&p, SHORT, "mseg1.level2", 60.0);
    }
}

#[test]
fn mseg_polarity_is_twice_the_depth_around_a_moved_base() {
    // The route law is n = to_norm(base) + depth/100 · source. Bipolar is 2·level − 1, so bipolar at depth 30 is
    // unipolar at depth 60 around a base 30 % of the range lower: from the unipolar patch, the base goes up by 0.30.
    let p = with_mseg();
    expect(&p, SHORT, &[("mseg1.polarity", Visibility::Gauge)]);
    let cutoff = a("filter1.cutoff");
    let spec = p.spec(&cutoff).unwrap();
    let base = spec.from_norm(spec.to_norm(p.value(&cutoff).unwrap()) + 0.30);
    let mut bipolar = with_depth(&p, "mseg1", "filter1.cutoff", 30.0);
    pick(&mut bipolar, "mseg1.polarity", "bipolar");
    set(&mut bipolar, "filter1.cutoff", base);
    let (uni, bi) = (sound(&p, SHORT), sound(&bipolar, SHORT));
    let alone = sound(
        &with(&p, "mseg1.polarity", item(&p, "mseg1.polarity", "bipolar")),
        SHORT,
    );
    assert!(
        distance(&uni, &alone) > 0.05,
        "the control: polarity alone is heard"
    );
    assert!(
        distance(&uni, &bi) <= TOLERANCE,
        "bipolar at half the depth around the moved base differs by {}",
        distance(&uni, &bi)
    );
}

#[test]
fn ott_output_and_mid_gain_are_gauges() {
    let mut p = starter();
    add(&mut p, "ott1", ModuleKind::Ott);
    set(&mut p, "ott1.depth", 70.0);
    expect(
        &p,
        SHORT,
        &[
            ("ott1.output", Visibility::Gauge),
            ("ott1.mid_gain", Visibility::Gauge),
            ("ott1.low_gain", Visibility::Observable),
            ("ott1.high_gain", Visibility::Observable),
            ("ott1.input", Visibility::Observable),
        ],
    );
    let base = sound(&p, SHORT);
    // output: every sample times one gain, 10^(6/20) = 1.995, and nothing else.
    let louder = sound(&with(&p, "ott1.output", 6.0), SHORT);
    let gain = (rms(&louder) / rms(&base)) as f32;
    assert!(
        (gain - 1.995).abs() < 0.001,
        "output +6 dB is a gain of {gain}"
    );
    let scaled: Vec<f32> = base.iter().map(|x| x * gain).collect();
    assert!(
        distance(&scaled, &louder) <= TOLERANCE,
        "output +6 dB is not one gain: {}",
        distance(&scaled, &louder)
    );
    // mid_gain: +6 dB on the mid band is −6 dB on the other two and +6 dB of output.
    let by_mid = sound(&with(&p, "ott1.mid_gain", 6.0), SHORT);
    let mut others = p.clone();
    set(&mut others, "ott1.low_gain", -6.0);
    set(&mut others, "ott1.high_gain", -6.0);
    set(&mut others, "ott1.output", 6.0);
    let by_others = sound(&others, SHORT);
    assert!(
        distance(&base, &by_mid) > 0.05,
        "the control: mid_gain is heard"
    );
    assert!(
        distance(&by_mid, &by_others) <= TOLERANCE,
        "mid +6 dB is not low and high −6 dB with output +6 dB: {}",
        distance(&by_mid, &by_others)
    );
    // input is not a gauge: it moves the signal against the thresholds, and no output gain gives it back.
    heard(&p, SHORT, "ott1.input", 12.0);
}

#[test]
fn an_unrouted_mseg_is_dead_and_the_enable_flag_says_so() {
    let mut p = with_mseg();
    apply(
        &mut p,
        Op::RemoveRoute {
            route: ra("mseg1", "filter1.cutoff"),
        },
    )
    .unwrap();
    let m = observable_view(&p, SHORT);
    for spec in ModuleKind::Mseg.params() {
        assert_eq!(
            vis(&m, &format!("mseg1.{}", spec.key)),
            Visibility::Dead(Dead::Unrouted),
            "{}",
            spec.key
        );
    }
    assert_eq!(
        m.module(&id("mseg1")),
        Some(Visibility::Dead(Dead::Unrouted))
    );
    assert_eq!(sweep(&p, SHORT), 59);
    // Unrouted and on, it leaves the patch template 0 with the cutoff this scenario set, bit for bit.
    let plain = with(&starter(), "filter1.cutoff", 400.0);
    assert!(same(&p, &plain, SHORT));

    // A route of depth 0, or one onto a dead parameter, is no route.
    let mut zero = p.clone();
    route(&mut zero, "mseg1", "filter1.cutoff", 0.0);
    assert_eq!(
        observable_view(&zero, SHORT).param(&a("mseg1.level2")),
        Some(Visibility::Dead(Dead::Unrouted))
    );
    let mut onto_dead = p.clone();
    add(&mut onto_dead, "wt1", ModuleKind::Wt);
    route(&mut onto_dead, "mseg1", "wt1.pm_index", 50.0);
    assert_eq!(
        observable_view(&onto_dead, SHORT).param(&a("mseg1.level2")),
        Some(Visibility::Dead(Dead::Unrouted))
    );
    assert_eq!(sweep(&onto_dead, SHORT), 59 + 6 + 1);
    // With an audio route into pm, the same route is heard and the MSEG is live.
    route(&mut onto_dead, "osc1", "wt1.pm", 100.0);
    heard(&onto_dead, SHORT, "mseg1.level2", 20.0);
}

// ---------------------------------------------------------------------------------------------------------------
// Random patches: whatever the rules meet, what they mask is not heard
// ---------------------------------------------------------------------------------------------------------------

/// Two notes an octave apart at two velocities, the second after the first is released.
const TWO_NOTES: [PhraseNote; 2] = [
    PhraseNote {
        key: 48,
        velocity: 100,
        start_ms: 0,
        hold_ms: 250,
    },
    PhraseNote {
        key: 60,
        velocity: 50,
        start_ms: 300,
        hold_ms: 250,
    },
];
const TWO: PhraseView<'static> = PhraseView {
    notes: &TWO_NOTES,
    length_ms: 800,
};

/// `SplitMix64`: the test's own stream, so a case is its seed.
struct Draw(u64);

impl Draw {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in `[0, 1)`.
    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }

    fn chance(&mut self, p: f32) -> bool {
        self.unit() < p
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// A patch with the seven kinds in a random state: modules on or off, about a third of their parameters anywhere in
/// range (the ends, a mix or a level of exactly 0 and short shapes among them), and up to eight routes, control and
/// audio. An edit the patch refuses is skipped.
fn random_patch(seed: u64) -> Patch {
    let mut d = Draw(seed);
    let mut p = starter();
    // Room for a second wt: osc2 and the noise go.
    for name in ["osc2", "noise1"] {
        apply(&mut p, Op::RemoveModule { id: id(name) }).unwrap();
    }
    for (name, kind) in [
        ("wt1", ModuleKind::Wt),
        ("wt2", ModuleKind::Wt),
        ("comb1", ModuleKind::Comb),
        ("formant1", ModuleKind::Formant),
        ("dist1", ModuleKind::Dist),
        ("ott1", ModuleKind::Ott),
        ("chorus1", ModuleKind::Chorus),
        ("mseg1", ModuleKind::Mseg),
        ("mseg2", ModuleKind::Mseg),
    ] {
        add(&mut p, name, kind);
    }
    let modules: Vec<(ModuleId, ModuleKind)> = p
        .modules()
        .filter(|(_, m)| S2A.contains(&m.kind) || m.kind == ModuleKind::Osc)
        .map(|(_, m)| (m.id.clone(), m.kind))
        .collect();
    for (module, kind) in &modules {
        if d.chance(0.2) {
            let _ = apply(
                &mut p,
                Op::SetEnabled {
                    id: module.clone(),
                    enabled: false,
                },
            );
        }
        for spec in kind.params() {
            let addr = ParamAddr::module(module.clone(), spec.key).unwrap();
            let value = match spec.key {
                "mix" | "level" | "am" if d.chance(0.2) => 0.0,
                "length" if d.chance(0.5) => 100.0 + 3_000.0 * d.unit(),
                "sync" | "warp" | "mode" | "unison" | "points" | "scope" if d.chance(0.6) => {
                    spec.from_norm(d.unit())
                }
                _ if d.chance(0.1) => spec.min(),
                _ if d.chance(0.1) => spec.max(),
                _ if d.chance(0.25) => spec.from_norm(d.unit()),
                _ => continue,
            };
            let _ = apply(&mut p, Op::SetParam { addr, value });
        }
    }
    let sources = [
        "env2", "lfo1", "lfo2", "mseg1", "mseg2", "osc1", "wt1", "wt2",
    ];
    for _ in 0..d.below(9) {
        let src = sources[d.below(sources.len())];
        let (module, kind) = &modules[d.below(modules.len())];
        let specs = kind.params();
        let dst = ParamAddr::module(module.clone(), specs[d.below(specs.len())].key).unwrap();
        let depth = [100.0, 50.0, -50.0, 25.0, 0.0][d.below(5)];
        let index = p.routes.len();
        let _ = apply(
            &mut p,
            Op::InsertRoute {
                index,
                route: Route {
                    src: src.parse().unwrap(),
                    dst,
                    depth,
                },
            },
        );
    }
    p
}

/// The gate's cases for the random sweep below: a case is a few hundred short renders.
const SWEEP_CASES: u32 = 8;
/// At most this many cases in an exploration run (`PROPTEST_CASES`, the nightly's 10,000). `proptest!` would apply that
/// count over any configured one, and 10,000 sweeps ran into the nightly's ten-minute limit three nights in a row
/// (nightly 46726001428, 47004363129, 47257695122). A case took about 1.6 s in the dev profile on the 12-thread desktop
/// (40 cases in 62 s), so 128 is about 3.5 minutes there and leaves a slower CI runner room under the limit.
const SWEEP_CASES_MAX: u32 = 128;

/// For random patches of the seven kinds, under one note or under two: every parameter the mask calls disabled or dead
/// for an exact reason, and every hidden route, can be moved without moving a bit of the render. The gate's share: 8
/// patches, one phrase and one end of each range per patch. Run as `proptest!` would (`PROPTEST_RNG_SEED`, failure
/// persistence next to this file), with `PROPTEST_CASES` capped at [`SWEEP_CASES_MAX`] (`ss_sound.rs`'s pattern).
#[test]
fn what_the_mask_hides_in_a_random_patch_is_not_heard() {
    let mut config =
        proptest::test_runner::contextualize_config(ProptestConfig::with_cases(SWEEP_CASES));
    config.cases = config.cases.min(SWEEP_CASES_MAX);
    config.source_file = Some(file!());
    config.test_name = Some("what_the_mask_hides_in_a_random_patch_is_not_heard");
    let mut runner = proptest::test_runner::TestRunner::new(config);
    let result = runner.run(&any::<u64>(), |seed| {
        let p = random_patch(seed);
        let mut d = Draw(seed ^ 0x5EED);
        let phrase = if d.chance(0.5) { SHORT } else { TWO };
        let _ = sweep_if_heard(&p, phrase, Some(&mut d));
        Ok(())
    });
    if let Err(e) = result {
        panic!("{e}\n{runner}");
    }
}

/// The long form of the test above: 150 fixed patches, both phrases, both ends of every range (about 100,000
/// renders, about 45 minutes of one core). Lane MSK ran it before F1b (exit 0); run it again after a change to a rule with
/// `cargo test -p enth-challenge --test msk_mask -- --ignored`.
#[test]
#[ignore = "about 45 minutes: the long form of the random sweep, for a change to a mask rule"]
fn what_the_mask_hides_in_150_random_patches_is_not_heard() {
    for seed in 0..150u64 {
        let p = random_patch(seed);
        for phrase in [SHORT, TWO] {
            let _ = sweep_if_heard(&p, phrase, None);
        }
    }
}

/// The random patches are worth sweeping: most make a sound, and together they meet every exact reason.
#[test]
fn the_random_patches_reach_every_rule() {
    let mut heard = 0;
    let mut seen: Vec<&'static str> = Vec::new();
    for seed in 0..200u64 {
        let p = random_patch(seed);
        let Ok(out) = render(&p, &SHORT.performance(), &RenderSpec::default()) else {
            continue;
        };
        heard += usize::from(peak(&out.interleaved()) > 1e-3);
        for (addr, v) in observable_view(&p, SHORT).params() {
            let s2a = addr
                .module_id()
                .and_then(|id| p.find(id))
                .is_some_and(|(_, m)| S2A.contains(&m.kind));
            if s2a && is_exact(v) && !seen.contains(&v.name()) {
                seen.push(v.name());
            }
        }
    }
    assert!(
        heard >= 100,
        "only {heard} of 200 random patches make a sound"
    );
    seen.sort_unstable();
    assert_eq!(
        seen,
        [
            "dead:beyond_phrase",
            "dead:beyond_points",
            "dead:dry",
            "dead:no_audio_in",
            "dead:not_mode",
            "dead:not_warped",
            "dead:one_copy",
            "dead:silent",
            "dead:synced",
            "dead:unrouted",
            "dead:unsynced",
            "disabled",
        ]
    );
}
