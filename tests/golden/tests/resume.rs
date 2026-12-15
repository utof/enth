//! Lane HOK (2026-12-15): snapshot and resume against every golden patch.
//!
//! Every patch case in `cases/` renders whole, as `cargo xtask golden` does, and again in pieces through
//! `enth_render::Renderer`: paused at three frames (off the segment grid, on it, on a block boundary), each pause kept as
//! a snapshot, and the pieces put back together. On the mono path the patch asks for and with the stereo flag forced on:
//!
//! - **the pieces are the whole render, bit for bit**, and so are its counters at the end;
//! - **a snapshot resumes again** after the original went on (twice, from the first pause): the same bits;
//! - **a change from a pause on** (`master.level` and the first generator's `level` automated, and
//!   macro 1 moved, at the pause's time) resumed from the snapshot equals the whole render of the performance with that
//!   change in it, whose frames before the pause equal the unchanged render's.
//!
//! Every module kind is checked, hidden ones included: the list comes from the catalogue (`ModuleKind::ALL`) at test
//! time, and a kind no golden case holds (today only `safety`, the hidden output limiter) is added to
//! `Patch::init()` in its section, with every continuous parameter at 30 % of its range (the limiter's ceiling then
//! sits at −16.8 dB, under the saw), and goes through the same checks on a chord with macro moves.

use std::collections::BTreeSet;

use enth_golden::patch::patch_from_file;
use enth_golden::{Case, Source, root};
use enth_patch::{MacroIndex, ModuleId, ModuleInstance, ModuleKind, ParamAddr, Patch};
use enth_render::{
    Automation, Control, Controller, DEFAULT_BLOCK, Note, Performance, RenderOutput, RenderSpec,
    Renderer, StereoMode, render_with_stereo,
};

fn bits(x: &[f32]) -> Vec<u32> {
    x.iter().map(|v| v.to_bits()).collect()
}

/// The three pauses of a render of `frames` frames: off the segment grid, on it, on a block boundary; ascending.
fn pauses(frames: usize) -> [usize; 3] {
    let a = (frames * 2 / 7 + 13).min(frames);
    let b = (frames / 2 / 32 * 32).max(a);
    let c = (frames * 5 / 6 / DEFAULT_BLOCK * DEFAULT_BLOCK).max(b);
    [a, b, c]
}

/// The performance with a change at frame `at`: `master.level` to −7 dB, the first generator's `level` to 30 % of its
/// range, macro 1 to 0.7.
fn changed(patch: &Patch, perf: &Performance, at: usize, sample_rate: u32) -> Performance {
    let t = at as f64 / f64::from(sample_rate);
    let mut p = perf.clone();
    p.automation.push(Automation {
        time_s: t,
        addr: "master.level".parse().unwrap(),
        value: -7.0,
    });
    if let Some(m) = patch.generators.first()
        && let Some(spec) = m.kind.spec().params.iter().find(|s| s.key == "level")
    {
        let addr: ParamAddr = format!("{}.{}", m.id, spec.key).parse().unwrap();
        p.automation.push(Automation {
            time_s: t,
            addr,
            value: spec.from_norm(0.3),
        });
    }
    p.controls.push(Control {
        time_s: t,
        controller: Controller::Macro(MacroIndex::new(0).unwrap()),
        value: 0.7,
    });
    p
}

fn join(parts: &[RenderOutput]) -> (Vec<u32>, Vec<u32>) {
    let mut l = Vec::new();
    let mut r = Vec::new();
    for p in parts {
        l.extend(bits(&p.left));
        r.extend(bits(&p.right));
    }
    (l, r)
}

/// Every check on one patch and performance, mono and forced stereo.
fn check(name: &str, patch: &Patch, perf: &Performance, spec: &RenderSpec, frames: usize) {
    let [a, b, c] = pauses(frames);
    for mode in [StereoMode::Auto, StereoMode::Forced] {
        let whole = render_with_stereo(patch, perf, spec, DEFAULT_BLOCK, mode)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(whole.frames(), frames, "{name}");
        let mut run = Renderer::with_stereo(patch, spec, DEFAULT_BLOCK, mode)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let mut parts = Vec::new();
        let mut snaps = Vec::new();
        for at in [a, b, c] {
            parts.push(run.play_until(perf, at).unwrap());
            assert_eq!(run.frame(), at, "{name} {mode:?}");
            snaps.push(run.snapshot());
        }
        parts.push(run.play(perf).unwrap());
        let (l, r) = join(&parts);
        assert_eq!(l, bits(&whole.left), "{name} {mode:?}: left in pieces");
        assert_eq!(r, bits(&whole.right), "{name} {mode:?}: right in pieces");
        assert_eq!(
            parts.last().unwrap().stats,
            whole.stats,
            "{name} {mode:?}: counters"
        );
        // The first snapshot, after the original went on, twice.
        for _ in 0..2 {
            let again = snaps[0].clone().play(perf).unwrap();
            assert_eq!(bits(&again.left), bits(&whole.left[a..]), "{name} {mode:?}");
            assert_eq!(
                bits(&again.right),
                bits(&whole.right[a..]),
                "{name} {mode:?}"
            );
        }
        // A change from the middle pause on: the whole render with that change in it.
        let moved = changed(patch, perf, b, spec.sample_rate);
        let whole_moved = render_with_stereo(patch, &moved, spec, DEFAULT_BLOCK, mode)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(
            bits(&whole_moved.left[..b]),
            bits(&whole.left[..b]),
            "{name} {mode:?}: a change at a frame leaves the frames before it"
        );
        let resumed = snaps[1].clone().play(&moved).unwrap();
        assert_eq!(
            bits(&resumed.left),
            bits(&whole_moved.left[b..]),
            "{name} {mode:?}: resumed with a change, left"
        );
        assert_eq!(
            bits(&resumed.right),
            bits(&whole_moved.right[b..]),
            "{name} {mode:?}: resumed with a change, right"
        );
        assert_eq!(resumed.stats, whole_moved.stats, "{name} {mode:?}");
    }
}

/// `Patch::init()` with a `kind` module added to its section, every continuous parameter at 30 % of its range.
fn with_kind(kind: ModuleKind) -> Patch {
    let spec = kind.spec();
    let mut p = Patch::init();
    let mut m = ModuleInstance::new(
        ModuleId::new(&format!("{}9", spec.id_prefix)).unwrap(),
        kind,
    );
    for (i, s) in spec.params.iter().enumerate() {
        if s.key != "enabled" && s.from_norm(0.3) != s.from_norm(0.31) {
            m.values[i] = s.from_norm(0.3);
        }
    }
    p.section_mut(spec.section).push(m);
    p
}

#[test]
fn every_golden_patch_and_every_kind_resumed_from_any_pause_is_the_whole_render() {
    let dir = root().join("cases");
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .expect("cases/")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "toml"))
        .collect();
    names.sort();
    let mut kinds: BTreeSet<ModuleKind> = BTreeSet::new();
    let mut patches = 0;
    for path in names {
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let case: Case = toml::from_str(&std::fs::read_to_string(&path).unwrap())
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let Source::Patch { seed, patch, .. } = &case.source else {
            continue; // the harness's own sine: no engine
        };
        patches += 1;
        let patch = patch_from_file(patch).unwrap_or_else(|e| panic!("{name}: {e}"));
        kinds.extend(patch.modules().map(|(_, m)| m.kind));
        let perf = case
            .source
            .performance(case.sample_rate, case.frames())
            .unwrap_or_else(|e| panic!("{name}: {e}"))
            .unwrap();
        let spec = RenderSpec::new(case.sample_rate, seed.unwrap_or(enth_render::DEFAULT_SEED));
        check(&name, &patch, &perf, &spec, case.frames());
    }
    assert!(patches >= 200, "{patches} patch cases");
    // The kinds no golden case holds, each in a patch of its own.
    let perf = Performance {
        notes: vec![
            Note::new(45, 1.0, 0.0, 0.6),
            Note::new(52, 0.9, 0.05, 0.7),
            Note::new(57, 0.8, 0.1, 0.5),
        ],
        controls: vec![Control {
            time_s: 0.2,
            controller: Controller::Macro(MacroIndex::new(1).unwrap()),
            value: 0.9,
        }],
        duration_s: 1.0,
        ..Performance::default()
    };
    let spec = RenderSpec::default();
    let mut added = Vec::new();
    for &kind in ModuleKind::ALL {
        if kinds.contains(&kind) {
            continue;
        }
        let patch = with_kind(kind);
        // Not vacuous: the module changes the sound.
        let plain = render_with_stereo(
            &Patch::init(),
            &perf,
            &spec,
            DEFAULT_BLOCK,
            StereoMode::Auto,
        )
        .unwrap();
        let with = render_with_stereo(&patch, &perf, &spec, DEFAULT_BLOCK, StereoMode::Auto)
            .unwrap_or_else(|e| panic!("{}: {e}", kind.key()));
        assert_ne!(
            bits(&with.left),
            bits(&plain.left),
            "{} changes nothing",
            kind.key()
        );
        check(kind.key(), &patch, &perf, &spec, 48_000);
        added.push(kind.key());
    }
    assert!(
        added.len() <= 1,
        "{added:?}: kinds no golden case holds; one is expected (`safety`), more means a golden case is missing"
    );
}
