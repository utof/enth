//! **Owner: lane LAY** (S2b, freeze F2b; docs/phase-s2b.md). A test only: `ds1` itself is frozen and nothing here
//! is built outside `cfg(test)`.
//!
//! **The pad equals `encode` on regenerated `ds1` samples** (the F2b row). A `ds1` sample is a template-0 patch
//! labelled under layout 1. The same patch on template 1 (every new module off), labelled under layout 2, must be
//! that label on entries 0 to 101 and the layout's pad on the rest, the four copied masks included
//! (`enth_solver::propose::decode::Pad`), bar the pad's `unlabelled` columns (the interval classes of `osc1.semi`
//! and `osc2.semi`, which the pad gives no loss: the F3m judge's M2). Here the patches and phrases are the `ds1` sampler's own draws, from all
//! three sources (generator v1, perturbed anchors, uniform); `decode.rs`'s tests run the same check on generator
//! targets.

use enth_solver::propose::decode::{Hearing, OutputLayout};
use enth_solver::propose::features::Cue;

use super::sampler::{STREAM_DEV, STREAM_TRAIN, Sampler, Source};

#[test]
fn the_pad_equals_encode_on_regenerated_ds1_samples() {
    let sampler = Sampler::new(None).unwrap();
    let (l1, l2) = (sampler.layout(), OutputLayout::v2());
    let pad = l2.pad().unwrap();
    let mut kept = [0usize; 3];
    let (mut refused, mut live, mut rekeyed) = (0, 0, 0);
    for (stream, run_seed, count) in [(STREAM_TRAIN, 101, 1200u64), (STREAM_DEV, 1, 300)] {
        for index in 0..count {
            let Ok(d) = sampler.draw(stream, run_seed, index) else {
                refused += 1;
                continue;
            };
            // The cue an intake would give: the played key, or an octave off as it sometimes reads; the onset a
            // few ms in. (The real cue comes from the rendered clip; the pad must hold for any.)
            let key = d.notes[0].key;
            let told = match index % 7 {
                0 => key.saturating_add(12).min(127),
                1 => key.saturating_sub(12),
                _ => key,
            };
            let cue = Cue {
                key: told,
                f0_hz: None,
                on_s: 0.005 + 0.001 * (index % 5) as f64,
                hold_s: f64::from(d.notes[0].hold_ms) / 1000.0,
                bandwidth_hz: None,
            };
            let hearing = Hearing::sample(&cue, &d.notes, d.length_ms).unwrap();
            // What `ds1` renders and labels: the patch canonicalised under its phrase.
            let mut canonical = d.patch.clone();
            l1.canonicalise(&mut canonical, d.phrase()).unwrap();
            for patch in [&d.patch, &canonical] {
                let carried = l2.carry(patch).unwrap();
                match (l1.encode(patch, &hearing), l2.encode(&carried, &hearing)) {
                    (Ok(a), Ok(b)) => {
                        assert_eq!(b.values[..102], a.values[..], "{stream} {index}");
                        assert_eq!(b.mask[..102], a.mask[..], "{stream} {index}");
                        // Everywhere the pad can know it; the classes of a layout-1 semi carry no loss in the pad.
                        assert!(pad.agrees(&pad.apply(&a).unwrap(), &b), "{stream} {index}");
                        live += usize::from(b.mask[190] == 1 || b.mask[196] == 1);
                    }
                    (Err(a), Err(b)) => {
                        assert_eq!(a, b, "{stream} {index}");
                        refused += 1;
                        continue;
                    }
                    (a, b) => panic!("{stream} {index}: {a:?} against {b:?}"),
                }
                // Render what you label: canonicalising under layout 2 leaves the same patch.
                let mut again = carried.clone();
                l2.canonicalise(&mut again, d.phrase()).unwrap();
                assert_eq!(again, l2.carry(&canonical).unwrap(), "{stream} {index}");
            }
            rekeyed += usize::from(hearing.shift() != 0);
            kept[match d.source {
                Source::V1 => 0,
                Source::Preset => 1,
                Source::Uniform => 2,
            }] += 1;
        }
    }
    assert!(
        kept[0] > 600 && kept[1] > 200 && kept[2] > 100,
        "kept by source {kept:?}, {refused} refused"
    );
    assert!(
        live > 500 && rekeyed > 150,
        "{live} with a live LFO, {rekeyed} re-keyed"
    );
}
