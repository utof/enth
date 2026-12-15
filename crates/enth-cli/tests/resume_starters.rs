//! Snapshot and resume (lane HOK) on the starting patches (`content/starters`, lane PST): the first multi-module
//! patches with every new kind, glide, bends, macro moves and pressure and timbre in one render. Each is played with
//! its demo performance exactly as `enth render` plays it (`Evaluator`'s performance, tempo and seed), whole and in
//! pieces through `enth_render::Renderer`, mono and with the stereo flag forced on: paused at five frames (off the
//! segment grid, on it, on a block boundary, near the end), the pieces put back together equal the whole render bit
//! for bit with the same counters, and the first and middle pauses resumed twice from their snapshots after the
//! original went on give the same tail.

use enth_analysis::descriptors::Want;
use enth_cli::eval::Evaluator;
use enth_cli::perf::{Perf, Source};
use enth_cli::schema::PerfFile;
use enth_render::{
    DEFAULT_BLOCK, DEFAULT_SAMPLE_RATE, RenderSpec, Renderer, StereoMode, render_with_stereo,
};

macro_rules! starter {
    ($name:literal) => {
        (
            $name,
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../content/starters/",
                $name,
                ".patch.json"
            )),
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../content/starters/",
                $name,
                ".perf.json"
            )),
        )
    };
}

const STARTERS: [(&str, &str, &str); 7] = [
    starter!("sung-lead"),
    starter!("choir-pad"),
    starter!("morph-lead"),
    starter!("bent-bass"),
    starter!("bell-glass"),
    starter!("mallet"),
    starter!("plucked-string"),
];

fn bits(x: &[f32]) -> Vec<u32> {
    x.iter().map(|v| v.to_bits()).collect()
}

#[test]
fn every_starter_resumed_from_any_pause_is_the_whole_render() {
    for (name, patch, perf) in STARTERS {
        let patch = enth_patch::file::load(patch)
            .unwrap_or_else(|e| panic!("{name}: {e:?}"))
            .patch;
        let file: PerfFile = serde_json::from_str(perf).unwrap_or_else(|e| panic!("{name}: {e}"));
        let perf = Perf::from_file(&file, Source::Flag).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let seed = perf.render_seed(None);
        let bpm = perf.tempo(None).unwrap();
        let ev = Evaluator::new(&perf, seed, Want::CORE).with_tempo(bpm);
        let performance = ev.performance().clone();
        assert!(
            !performance.bends.is_empty() || !performance.controls.is_empty(),
            "{name}: the demo moves something"
        );
        let spec = RenderSpec::new(DEFAULT_SAMPLE_RATE, seed);
        for mode in [StereoMode::Auto, StereoMode::Forced] {
            let whole = render_with_stereo(&patch, &performance, &spec, DEFAULT_BLOCK, mode)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            let n = whole.frames();
            let pauses = [
                n / 7 + 13,
                n * 2 / 7 / 32 * 32,
                n / 2 / DEFAULT_BLOCK * DEFAULT_BLOCK,
                n * 3 / 4 + 1,
                n - 100,
            ];
            let mut run = Renderer::with_stereo(&patch, &spec, DEFAULT_BLOCK, mode)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            let (mut l, mut r) = (Vec::new(), Vec::new());
            let mut snaps = Vec::new();
            for at in pauses {
                let part = run.play_until(&performance, at).unwrap();
                l.extend(bits(&part.left));
                r.extend(bits(&part.right));
                snaps.push(run.snapshot());
            }
            let last = run.play(&performance).unwrap();
            l.extend(bits(&last.left));
            r.extend(bits(&last.right));
            assert_eq!(l, bits(&whole.left), "{name} {mode:?}: left in pieces");
            assert_eq!(r, bits(&whole.right), "{name} {mode:?}: right in pieces");
            assert_eq!(last.stats, whole.stats, "{name} {mode:?}: counters");
            for k in [0, 2] {
                let at = pauses[k];
                for _ in 0..2 {
                    let again = snaps[k].clone().play(&performance).unwrap();
                    assert_eq!(
                        bits(&again.left),
                        bits(&whole.left[at..]),
                        "{name} {mode:?}: from {at}"
                    );
                    assert_eq!(
                        bits(&again.right),
                        bits(&whole.right[at..]),
                        "{name} {mode:?}: from {at}"
                    );
                }
            }
        }
    }
}
