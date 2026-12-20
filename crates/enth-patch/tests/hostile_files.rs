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
use enth_patch::catalogue::ModuleKind;
use enth_patch::model::{ModuleInstance, Patch, Route};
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
