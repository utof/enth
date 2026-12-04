//! Cost of the held-out measures per 2 s clip (`docs/dsp/analysis.md`, "Held-out measures").
//!
//! ```text
//! cargo build --release -p enth-analysis --example heldout_cost
//! valgrind --tool=callgrind target/release/examples/heldout_cost sot 4     # and 8; the difference / 4 = per call
//! ```
//!
//! Workloads: `prepare` (one clip analysed for all four measures, loudness matching included), `mfcc-dtw`, `sot`,
//! `rms-env`, `modspec` (one comparison of two prepared clips) and `rank` (the aggregate of all four over five
//! candidates, clips prepared). It runs one workload `reps` times and prints nothing, so two callgrind runs with
//! different `reps` give the instructions per call. Instruction counts only; wall-clock is not measured here.

#![allow(
    clippy::disallowed_methods,
    reason = "a benchmark example: reads its arguments"
)]

use enth_analysis::heldout::{HeldOut, HeldOutCfg, Measure, rank_aggregate};
use enth_analysis::test_signals::{SR, ToyPatch, ToyPerf, render_toy};
use std::hint::black_box;

fn clip(note_hz: f64, cutoff_hz: f64) -> Vec<f32> {
    let p = ToyPatch {
        detune_ct: 20.0,
        cutoff_hz,
        ..ToyPatch::default()
    };
    let perf = ToyPerf {
        note_hz,
        dur_s: 2.0,
        hold_s: 1.5,
    };
    render_toy(SR, &p, &perf, (0.0, 0.37), 0.0)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (Some(workload), Some(reps)) = (args.get(1), args.get(2).and_then(|r| r.parse().ok()))
    else {
        panic!("usage: heldout_cost <prepare|mfcc-dtw|sot|rms-env|modspec|rank> <reps>");
    };
    let reps: usize = reps;
    let mut h = HeldOut::new(HeldOutCfg::default());
    let (x, y) = (clip(220.0, 4000.0), clip(110.0, 1500.0));
    let (a, b) = (h.prepare(&x), h.prepare(&y));
    match workload.as_str() {
        "prepare" => {
            for _ in 0..reps {
                black_box(h.prepare(black_box(&x)));
            }
        }
        "rank" => {
            let candidates = vec![b.clone(); 5];
            for _ in 0..reps {
                black_box(rank_aggregate(
                    &Measure::ALL,
                    black_box(&a),
                    black_box(&candidates),
                ));
            }
        }
        id => {
            let m =
                Measure::from_id(&format!("{id}/1")).expect("a measure's id without its version");
            for _ in 0..reps {
                black_box(m.distance(black_box(&a), black_box(&b)));
            }
        }
    }
}
