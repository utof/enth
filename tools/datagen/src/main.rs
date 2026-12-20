//! **Owner: lane TP** (`bank`, wave 2) and **DG** (`ds1`, `shards`, `exclude`; R3b, after F3s). Pre-declared by lane S0s
//! (R3, freeze point F0s).
//!
//! `enth-datagen`: R3's data tooling, as a tooling package so that `cargo xtask` stays light (no engine crate in xtask,
//! S0r's rule) and so that the engine-bound work has a home. Like `enth-lesson-tool` it is exempt from the layer rules
//! (xtask/layers.toml), and it does I/O, spawns threads (rayon) and reads clocks, which the core crates must not. One
//! file per command, so the lanes never edit each other's:
//!
//! | Command | File | Does | Lane |
//! | --- | --- | --- | --- |
//! | `bank` | `bank.rs` | renders generator patches at a standard note, pools their log-mel and writes the k-NN bank (seeds plus f16 vectors, a versioned file beside the plugin; `cargo xtask bank` drives it) | TP |
//! | `ds1` | `ds1.rs`, `ds1/` | the versioned sampler `ds1`: the mixture, the phrase sampler, the labels, the filters and the splits by stream key; `gen` writes the shards (docs/r3.md, "`ds1`") | DG |
//! | `ds2` | `ds2.rs`, `ds2/` | the versioned sampler `ds2` on template 1 and layout 2 (S2b): the priors v2 table's draws, the strata, the anchors, the audibility flag, shard format 2 (docs/r3.md, "The `ds2` sampler") | DS2 |
//! | `shards` | `shards.rs` | the shard file and the run manifest, for `ml/` to read as files; `verify`, `info`, and `features` (degraded clips to shards) | DG |
//! | `exclude` | `exclude.rs` | the exclusion lists, and `check`: asserts that no training item is on `content/gr3/`'s lists or near its targets | DG |
//! | `gr3` | `gr3.rs`, `gr3/` | GR3 clause 1's arms over a job `cargo xtask gr3-run` writes; appends the runs (docs/gr3.md); `gr3 proposals`, a model's proposals file for a job (`gr3/propose.rs`) | EVK; `EVb`; FTL |
//!
//! Renders are bit-exact, so a dataset is a manifest (a sampler version, seeds, a phrase sampler, an augmentation config)
//! and clean audio never needs shipping or backing up. Features are computed by `enth-analysis`, never re-implemented in
//! Python (the ML rules, docs/phase-3.md). `ml/` is in no cargo or CI build, and this package never imports it.
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a command-line tool: reports go to stdout and stderr"
)]

mod bank;
mod ds1;
mod ds2;
mod exclude;
mod gr3;
mod shards;
#[cfg(test)]
mod test_counts;

use std::process::ExitCode;

const USAGE: &str = "usage: enth-datagen <command> [args...]
  bank [--entries N] [--out PATH] [--threads T]   the k-NN retrieval bank (R3 lane TP)
  bank check PATH     re-read a bank, regenerate every entry, re-assert the GR3 exclusions
  bank cost           the per-evaluation cost table (render + features, 1 worker and 8)
  ds1 gen --count N --seed S --out DIR [--workers W]   deterministic shards of clean renders and labels (R3 lane DG)
  ds1 bench|show|anchors|audit|render ...               throughput, one sample, projection, label noise, clean clips
  ds2 gen --count N --seed S --out DIR [--workers W]   the S2b sampler on layout 2 (lane DS2): shards of format 2
  ds2 bench|show|anchors|audit ...                      throughput and rates, one sample, the anchors, label noise
  shards verify DIR | info DIR                          re-hash and re-read a run (ds1 or ds2)
  shards features --samples F --clips DIR --out DIR     degraded clips to shards (also `features ...`)
  exclude lists | check DIR [--against DIR]...          the GR3 exclusion lists; assert a run against them
  exclude screen DS1_DIR                                a ds1 run against the S2b targets (lane DS2; reports hits)
  gr3 run --job FILE  GR3 clause 1's arms over a job (R3 lane EVK; run it through `cargo xtask gr3-run`)
  gr3 proposals --job FILE --model M --out F [--side S]   a model's proposals for a job's targets (lane FTL)
Run `bank` through `cargo xtask bank`.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("bank") => bank::run(&args[1..]),
        Some("ds1") => ds1::run(&args[1..]),
        Some("ds2") => ds2::run(&args[1..]),
        Some("shards") => shards::run(&args[1..]),
        Some("features") => shards::run(&[&["features".to_owned()][..], &args[1..]].concat()),
        Some("exclude") => exclude::run(&args[1..]),
        Some("gr3") => gr3::run(&args[1..]),
        _ => Err(USAGE.to_owned()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("enth-datagen: {msg}");
            ExitCode::FAILURE
        }
    }
}
