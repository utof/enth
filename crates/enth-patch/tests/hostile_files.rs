//! Hostile patch files (review RVB, 2026-12-20): a file small enough for the plugin's 1 MiB state field must not make
//! the reader allocate or work in proportion to the product of its parts. A host reads such a file on its main thread
//! at project load and preset scan, so each check here is about cost: the file is refused (or read) at once, with
//! the same codes a smaller file gets.

#![allow(
    clippy::disallowed_methods,
    reason = "the tests time the reader to bound its cost; the library reads no clock"
)]

use std::time::{Duration, Instant};

use enth_patch::addr::ModuleId;
use enth_patch::asset::MAX_ASSETS;
use enth_patch::catalogue::ModuleKind;
use enth_patch::error::PatchError;
use enth_patch::file::SHAPE_LIMIT;
use enth_patch::model::{MAX_GENERATORS, ModuleInstance, Patch, Route};
use enth_patch::validate::violations;

/// What a test may take, unoptimised: the files below cost seconds to minutes before the fixes and milliseconds
/// after, so a slow machine has room and a regression still fails.
const QUICK: Duration = Duration::from_secs(5);

// ---------------------------------------------------------------------------------------------------------------
// F2: work that grew with the cube of the routes, or the square of a parameter object
// ---------------------------------------------------------------------------------------------------------------

/// `n` `wt` generators chained by audio routes, each into the one before (`g1 -> g0.pm`, `g2 -> g1.pm`, …): every
/// route valid, and each new one walked back through the whole chain by the loop check.
fn chain_file(n: usize) -> String {
    let gens: Vec<String> = (0..n)
        .map(|i| format!(r#"{{"id":"g{i}","kind":"wt"}}"#))
        .collect();
    let routes: Vec<String> = (1..n)
        .map(|i| format!(r#"{{"src":"g{i}","dst":"g{}.pm","depth":1}}"#, i - 1))
        .collect();
    format!(
        r#"{{"schema":1,"generators":[{}],"modulators":[{{"id":"env1","kind":"adsr"}}],"routes":[{}]}}"#,
        gens.join(","),
        routes.join(",")
    )
}

/// RVB F2: about 2n³/3 steps of the audio-loop walk before the fix (a few seconds in release, minutes unoptimised).
#[test]
fn an_oversized_chain_of_audio_routes_is_refused_quickly() {
    let text = chain_file(1500);
    let t = Instant::now();
    let err = enth_patch::file::load(&text).unwrap_err();
    assert!(err.codes().contains(&"too_many"), "{:?}", err.codes());
    assert!(t.elapsed() < QUICK, "{:?}", t.elapsed());
}

/// RVB F2, through `validate` alone: a patch built in memory with the same chain (no file, so no early refusal) is
/// checked without walking its route graph once the routes are over their cap; `too_many` says why.
#[test]
fn a_patch_far_over_the_route_cap_is_validated_quickly() {
    let n = 1500;
    let mut p = Patch::init();
    p.generators = (0..n)
        .map(|i| ModuleInstance::new(ModuleId::new(&format!("g{i}")).unwrap(), ModuleKind::Wt))
        .collect();
    p.routes = (1..n)
        .map(|i| Route {
            src: format!("g{i}").parse().unwrap(),
            dst: format!("g{}.pm", i - 1).parse().unwrap(),
            depth: 1.0,
        })
        .collect();
    let t = Instant::now();
    let found = violations(&p);
    assert!(t.elapsed() < QUICK, "{:?}", t.elapsed());
    let at = |path: &str| {
        found
            .iter()
            .filter(|v| v.path == path)
            .map(|v| v.error.code())
            .collect::<Vec<_>>()
    };
    assert_eq!(at("routes"), ["too_many"]);
    assert_eq!(at("generators"), ["too_many"]);
}

/// RVB F2, the second vector: the parameter reader looked for a repeated key with a scan per key, so one object of
/// 60,000 keys cost about 1.8e9 comparisons. No table has more than a few dozen parameters, so an
/// object with hundreds of keys is refused as it is read.
#[test]
fn a_params_object_with_many_keys_is_read_quickly() {
    let keys: Vec<String> = (0..60_000).map(|i| format!(r#""k{i}":0"#)).collect();
    let text = format!(r#"{{"schema":1,"master":{{{}}}}}"#, keys.join(","));
    let t = Instant::now();
    let err = enth_patch::file::load(&text).unwrap_err();
    assert!(t.elapsed() < QUICK, "{:?}", t.elapsed());
    assert_eq!(err.codes(), ["bad_file"]);
}

// ---------------------------------------------------------------------------------------------------------------
// F1: every unknown asset binding copied the whole asset list
// ---------------------------------------------------------------------------------------------------------------

/// `modules` `osc` generators that each name asset `x` (no entry has that id) and `entries` asset references.
fn bindings_file(modules: usize, entries: usize) -> String {
    let entries: Vec<String> = (0..entries)
        .map(|i| format!(r#"{{"id":"{i:064x}","rate":8000,"frames":1}}"#))
        .collect();
    let modules = vec![r#"{"id":"a","kind":"osc","asset":"x"}"#; modules].join(",");
    format!(
        r#"{{"schema":1,"generators":[{modules}],"modulators":[{{"id":"env1","kind":"adsr"}}],"assets":[{}]}}"#,
        entries.join(",")
    )
}

/// RVB F1 (the review's test): about 14,000 bindings and 5,400 entries fit in 1 MiB and made 7.9 GB of id strings.
/// A file this far over the caps is refused on its shape, before any binding is resolved.
#[test]
fn unknown_asset_bindings_never_list_more_than_the_cap() {
    let err = enth_patch::file::load(&bindings_file(64, 64)).unwrap_err();
    assert!(err.codes().contains(&"too_many"), "{:?}", err.codes());
    for v in &err.0 {
        if let PatchError::UnknownAsset { existing, .. } = &v.error {
            assert!(
                existing.len() <= MAX_ASSETS,
                "{} ids listed at {}",
                existing.len(),
                v.path
            );
        }
    }
}

/// RVB F1: a file just inside the shape limit (`SHAPE_LIMIT` times each cap) is still read in full, and each unknown
/// binding lists at most `MAX_ASSETS` of the entries.
#[test]
fn a_file_inside_the_shape_limit_lists_at_most_the_cap_of_entries() {
    let modules = SHAPE_LIMIT * MAX_GENERATORS;
    let err =
        enth_patch::file::load(&bindings_file(modules, SHAPE_LIMIT * MAX_ASSETS)).unwrap_err();
    let unknown: Vec<usize> = err
        .0
        .iter()
        .filter_map(|v| match &v.error {
            PatchError::UnknownAsset { existing, .. } => Some(existing.len()),
            _ => None,
        })
        .collect();
    assert_eq!(unknown, vec![MAX_ASSETS; modules], "{:?}", err.codes());
}

/// A file a little over its caps still gets every problem: the sections' `too_many` and the route checks, a loop
/// between generators included (the shape limit is four times each cap; only past it is a file refused at once).
#[test]
fn a_file_slightly_over_the_caps_reports_every_problem() {
    let gens: Vec<String> = (0..5)
        .map(|i| format!(r#"{{"id":"g{i}","kind":"wt"}}"#))
        .collect();
    let text = format!(
        r#"{{"schema":1,"generators":[{}],"modulators":[{{"id":"env1","kind":"adsr"}}],"routes":[{{"src":"g1","dst":"g0.pm","depth":1}},{{"src":"g0","dst":"g1.pm","depth":1}}]}}"#,
        gens.join(",")
    );
    let err = enth_patch::file::load(&text).unwrap_err();
    let found: Vec<(&str, &str)> = err
        .0
        .iter()
        .map(|v| (v.path.as_str(), v.error.code()))
        .collect();
    assert_eq!(
        found,
        [("generators", "too_many"), ("routes[1]", "audio_cycle")]
    );
}
