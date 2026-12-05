//! **Owner: lane DS2** (S2b, freeze F3m; docs/phase-s2b.md's DS2 row).
//!
//! `ds2`: the training sampler of the next sound-to-patch model, on template 1 and layout 2 (docs/r3.md, "The `ds2`
//! sampler"). It is `ds1`'s pipeline with the priors v2 table's draws (`enth_challenge::random::v2`), layout 2's
//! labels (`OutputLayout::v2`), the audibility flag on the six new structure labels, the strata of amendment A2, the
//! anchors of amendment A3, the four exclusion lists, and its own streams (`s2/...`). The files are in `ds2/`:
//!
//! | File | Does |
//! | --- | --- |
//! | `sampler.rs` | a sample as a pure function of `(ds2 version, stream, run seed, index, strata weights)`: the mixture, the register, the phrase, the 13 rules |
//! | `anchors.rs` | the 15 anchors, their projection onto layout 2, the random-subset perturbation |
//! | `pipeline.rs` | render, intake, features, label, the audibility flag, the screens and the references |
//! | `jnd.rs` | the loss scale of all 346 entries |
//! | `shard.rs` | shard format 2 (format 1 plus the stratum) and the `enth.ds2-shards/1` manifest |
//!
//! ```text
//! enth-datagen ds2 gen     --count N --seed S --out DIR [--stream K] [--workers W] [--shard-size M] [--sources A,B,C] [--bass P] [--holdout DIR]... [--force]
//! enth-datagen ds2 bench   --count N [--seed S] [--workers W] [--stream K] [--start I] [--sources ..] [--bass P]
//! enth-datagen ds2 show    --index I [--count N] [--seed S] [--stream K] [--json]  # samples in words; s2/eval/* allowed here only
//! enth-datagen ds2 near    --rows FILE                                          # the near pairs among `show --json` rows (select_ds2.py's rule 5)
//! enth-datagen ds2 anchors [--draws N]                                          # projection and perturbation, measured
//! enth-datagen ds2 audit   --count N [--seed S] [--workers W] [--stream K]      # inaudible structure labels
//! enth-datagen exclude check DIR [--against DIR]...                             # a ds2 run against the four lists
//! enth-datagen shards verify DIR                                                # a ds2 run's hashes and headers
//! ```
//!
//! Every command also takes `--gr3 DIR` and `--s2b DIR` (the lists and the targets; default `content/gr3` and
//! `content/s2b-eval`). As in `ds1`, a shard is a pure function of its window, so any worker count writes the same
//! bytes, and a rerun skips the shards whose file still has the recorded hash (`--force` redoes them).
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "a command-line tool: reports go to stdout and stderr; clocks and files are the tool's"
)]

pub(crate) mod anchors;
pub(crate) mod jnd;
pub(crate) mod pipeline;
pub(crate) mod sampler;
pub(crate) mod shard;

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use enth_challenge::random::v2;
use enth_solver::propose::decode::OutputLayout;
use enth_solver::propose::features;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use self::pipeline::{HeldRun, Holdout, INAUDIBLE_NEPERS, Outcome, Pipeline, Refs, Sample, Timing};
use self::sampler::{
    DS2_VERSION, MSEG_LENGTH_CAP_MS, Register, STREAM_DEV, STREAM_EVAL_DEV, STREAM_EVAL_TEST,
    STREAM_PREFIX, STREAM_TRAIN, Sampler, Source, Weights, stratum_name,
};
use self::shard::{Manifest, Meta, Rows, ShardStats};
use crate::ds1::Flags;
use crate::ds1::pipeline::{NEAR_RADIUS, QUIET_LUFS};
use crate::exclude::{Exclusions, NearIndex, default_s2b, label_hash};
use crate::shards;

const USAGE: &str = "usage: enth-datagen ds2 <command>
  gen --count N --seed S --out DIR [--stream K] [--workers W] [--shard-size M] [--sources A,B,C] [--bass P] [--force]
  bench --count N [--seed S] [--workers W] [--stream K] [--start I] [--sources A,B,C] [--bass P]
  show --index I [--count N] [--seed S] [--stream K] [--json] [--sources A,B,C] [--bass P]
  near --rows FILE
  anchors [--draws N]
  audit --count N [--seed S] [--workers W] [--stream K]
(every command also takes --gr3 DIR and --s2b DIR)";

/// `ds2`: see the module docs.
pub fn run(args: &[String]) -> Result<(), String> {
    let rest = args.get(1..).unwrap_or(&[]);
    match args.first().map(String::as_str) {
        Some("gen") => generate(rest),
        Some("bench") => bench(rest),
        Some("show") => show(rest),
        Some("near") => near_cmd(rest),
        Some("anchors") => anchors_cmd(rest),
        Some("audit") => audit(rest),
        _ => Err(USAGE.to_owned()),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Setup
// ---------------------------------------------------------------------------------------------------------------

/// `s2/train` is the training stream, `s2/dev` the validation stream; `s2/eval/*` are EVD's (targets only).
pub(crate) fn role_of(stream: &str) -> &'static str {
    match stream {
        STREAM_DEV => "dev",
        s if s.starts_with("s2/eval/") => "eval",
        _ => "train",
    }
}

/// `ds2` draws only `s2/...` streams, never a listed one, except `s2/eval/*` when `targets` (`show`, which makes
/// EVD's targets).
pub(crate) fn check_stream(ex: &Exclusions, stream: &str, targets: bool) -> Result<(), String> {
    if !stream.starts_with(STREAM_PREFIX) {
        return Err(format!(
            "ds2 draws only {STREAM_PREFIX}... streams (ds1's are r3/...): '{stream}'"
        ));
    }
    let eval = stream == STREAM_EVAL_DEV || stream == STREAM_EVAL_TEST;
    match ex.stream(stream) {
        Some(_) if targets && eval => Ok(()),
        Some(hit) => Err(format!("refusing to draw: {hit}")),
        None => Ok(()),
    }
}

fn pool(workers: usize) -> Result<rayon::ThreadPool, String> {
    rayon::ThreadPoolBuilder::new()
        .num_threads(workers.max(1))
        .thread_name(|i| format!("enth-ds2-{i}"))
        .build()
        .map_err(|e| format!("cannot start {workers} threads: {e}"))
}

fn dirs(f: &Flags) -> (PathBuf, PathBuf) {
    (
        f.gr3(),
        f.str("--s2b").map_or_else(default_s2b, PathBuf::from),
    )
}

fn weights(f: &Flags) -> Result<Weights, String> {
    Weights::parse(f.str("--sources"), f.str("--bass"))
}

fn stream(f: &Flags) -> String {
    f.str("--stream").unwrap_or(STREAM_TRAIN).to_owned()
}

/// The pipeline for a stream: the four lists, the sampler, and the references (all of them when `labels`).
pub(crate) fn pipeline_for(
    pool: &rayon::ThreadPool,
    stream: &str,
    seed: u64,
    (gr3, s2b): (&Path, &Path),
    w: Weights,
    labels: bool,
    targets: bool,
) -> Result<Pipeline, String> {
    let ex = Exclusions::load_s2b(gr3, s2b)?;
    check_stream(&ex, stream, targets)?;
    let sampler = Sampler::new(Some(&ex), w)?;
    let stems: Vec<&str> = sampler.anchors().iter().map(|a| a.stem).collect();
    let refs = if labels {
        pool.install(|| Refs::build(gr3, s2b, &ex, sampler.layout(), &stems))?
    } else {
        Refs::generators(&ex, sampler.layout())?
    };
    Ok(Pipeline::new(sampler, ex, refs, stream, seed))
}

/// The blocks of a manifest that describe the run's contract.
pub(crate) fn describe(p: &Pipeline) -> Value {
    let layout = p.sampler.layout();
    let (scale, steps) = jnd::build(layout);
    let spec = &features::SPEC_V1;
    let w = p.sampler.weights();
    let mut strata = Vec::new();
    for s in Source::ALL {
        for r in [Register::Bass, Register::Above] {
            strata.push(json!({
                "id": sampler::stratum_id(s, r),
                "name": stratum_name(s, r),
                "source": s.name(),
                "register": r.name(),
                "share_percent": w.share(s, r),
            }));
        }
    }
    let anchors: Vec<Value> = p
        .sampler
        .anchors()
        .iter()
        .map(|a| json!({"stem": a.stem, "origin": a.origin, "name": a.name, "sha256": a.sha256, "kinds": a.kinds()}))
        .collect();
    let s = &p.refs.summary;
    let mut exclusions = p.ex.summary();
    if let Some(o) = exclusions.as_object_mut() {
        o.insert(
            "asserted".to_owned(),
            json!([
                "seed-range: every sample's seed and a v2 sample's generator-v1 seed",
                "stream: the run draws s2/... only, never a listed stream (s2/eval/* only in ds2 show)",
                "code, fingerprint: every v2 sample's generator-v1 draw (its code, spec and fingerprint)",
                "rule 3: every v2 sample's generator-v1 draw against every listed generator target",
                "preset-stem, preset-name, file-sha256: every anchor, at construction",
                "near duplicates: every sample's layout-2 label against every reference, within one step of ds2's loss scale",
            ]),
        );
        o.insert(
            "lists".to_owned(),
            json!("content/gr3's three lists and content/s2b-eval/exclude-s2b.txt (ds1 reads GR3's three only)"),
        );
        o.insert(
            "references".to_owned(),
            json!({
                "generator_targets": s.generator_targets,
                "gr3_presets": s.gr3_presets,
                "s2b_patches": s.s2b_patches,
                "labelled": s.labelled,
                "unlabelled": s.unlabelled,
                "missing_files": s.missing_files,
                "near_radius_steps": NEAR_RADIUS,
            }),
        );
    }
    let layout_block: Value =
        serde_json::from_str(&layout.manifest_json()).expect("LAY's block is JSON (tested)");
    json!({
        "feature_set": {
            "id": spec.id,
            "name": spec.name,
            "inputs": spec.inputs.iter().map(|i| json!({"name": i.name, "dims": i.dims})).collect::<Vec<_>>(),
            "window_s": features::WINDOW_S,
            "target_lufs": features::TARGET_LUFS,
            "context": [
                "key - 60 (the key the intake reads)",
                "pitch offset (semitones), 0 when unpitched",
                "pitched (0 or 1)",
                "hold (s), capped at 4",
                "band limit (log2 of the detected low-pass over 20 kHz)",
            ],
        },
        "layout": layout_block,
        "jnd": {
            "scale": scale.scale,
            "table": scale.table.iter().map(|r| r.to_vec()).collect::<Vec<_>>(),
            "table_points": crate::ds1::jnd::POINTS,
            "steps": steps,
            "note": "scale[i] is one just-noticeable step of entry i in the normalised domain (categorical, structure, presence and reserved entries: 1; a route depth, control or audio: 0.025); table[j][q] is the step's width for continuous entry j at normalised value q/16; steps lists each continuous entry's step and why (docs/r3.md, \"The ds2 sampler\")",
        },
        "arrays": shard::arrays(layout.width()).iter().map(|(n, d, per)| json!({"name": n, "dtype": d, "per_sample_shape": per})).collect::<Vec<_>>(),
        "sampler": {
            "name": "ds2",
            "version": DS2_VERSION,
            "weights": {"sources": {"v2": w.sources[0], "preset": w.sources[1], "uniform": w.sources[2]}, "bass_percent": w.bass},
            "strata": strata,
            "registers": {"bass": "first key MIDI 24-48", "above": "first key MIDI 49-84"},
            "musical_percent": {"100": 60, "50": 25, "0": 15},
            "rates_sixteenths": sampler_rates(),
            "quiet_lufs": QUIET_LUFS,
            "audibility": {"switches": p.new_switches().iter().map(|i| layout.enables()[*i].id.to_string()).collect::<Vec<_>>(), "inaudible_below_nepers": INAUDIBLE_NEPERS, "effect": "the switch's label keeps its value and its loss mask is 0"},
            "mseg_length_cap_ms": MSEG_LENGTH_CAP_MS,
            "priors_v2_sha256": shards::sha256_hex(v2::table_text().as_bytes()),
            "anchors": anchors,
            "holdout": p.holdout.as_ref().map_or_else(Vec::new, |h| h.runs.iter().map(|r| json!({"stream": r.stream, "run_seed": r.run_seed, "kept": r.kept, "manifest_sha256": r.manifest_sha256})).collect::<Vec<_>>()),
        },
        "exclusions": exclusions,
    })
}

fn sampler_rates() -> BTreeMap<String, u32> {
    crate::ds1::sampler::RATES
        .iter()
        .map(|(r, w)| (r.to_string(), *w))
        .collect()
}

/// What identifies a run for resuming: anything that moves a shard's bytes.
fn run_key(p: &Pipeline, shard_size: u32) -> String {
    let d = describe(p);
    let text = format!(
        "ds2/{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        DS2_VERSION,
        p.stream,
        p.run_seed,
        shard_size,
        p.sampler.weights().key(),
        d["exclusions"]["sha256"],
        d["layout"]["sha256"],
        d["feature_set"]["id"],
        d["sampler"]["priors_v2_sha256"],
        enth_patch::file::ENGINE_VERSION,
        enth_analysis::intake::INTAKE_VERSION,
    );
    // The held-out runs move the bytes too; a run without one keeps the key it had.
    let text = match &p.holdout {
        Some(h) => format!(
            "{text}|holdout:{}",
            h.runs
                .iter()
                .map(|r| r.manifest_sha256.as_str())
                .collect::<Vec<_>>()
                .join(",")
        ),
        None => text,
    };
    shards::sha256_hex(text.as_bytes())
}

/// A run's labels: `stream:index`, the label and its mask.
type NamedLabels = Vec<(String, Vec<f32>, Vec<f32>)>;

/// Every label of a finished `ds2` run, named `stream:index`.
fn run_labels(dir: &Path) -> Result<(Manifest, NamedLabels), String> {
    if !is_ds2_run(dir) {
        return Err(format!(
            "{}: not a ds2 run (a ds1 run's labels are layout 1's)",
            dir.display()
        ));
    }
    let m = shard::verify(dir)?;
    let mut labels = Vec::new();
    for s in &m.shards {
        let (_, r) =
            shard::decode(&fs::read(dir.join(&s.file)).map_err(|e| format!("{}: {e}", s.file))?)?;
        for i in 0..r.len() {
            let (a, b) = r.row(i);
            labels.push((
                format!("{}:{}", m.stream, r.index[i]),
                a.to_vec(),
                b.to_vec(),
            ));
        }
    }
    Ok((m, labels))
}

/// The finished runs a run holds out (`ds2 gen --holdout DIR`, a train run against the dev run): verified, of
/// another stream and the same layout; their labels go into a near index under ds2's loss scale.
fn holdout(p: &Pipeline, dirs: &[PathBuf]) -> Result<Option<Holdout>, String> {
    if dirs.is_empty() {
        return Ok(None);
    }
    let layout = p.sampler.layout();
    let block: Value =
        serde_json::from_str(&layout.manifest_json()).expect("LAY's block is JSON (tested)");
    let mut near = NearIndex::with_scale(layout, NEAR_RADIUS, jnd::build(layout).0);
    let mut runs = Vec::new();
    for dir in dirs {
        let (m, labels) = run_labels(dir)?;
        if m.stream == p.stream {
            return Err(format!(
                "{}: --holdout takes a run of another stream ({} is this run's)",
                dir.display(),
                m.stream
            ));
        }
        if m.layout["sha256"] != block["sha256"] {
            return Err(format!(
                "{}: made on another layout ({})",
                dir.display(),
                m.layout["sha256"]
            ));
        }
        for (id, l, mk) in &labels {
            near.add(id.clone(), l, mk);
        }
        let bytes = fs::read(dir.join("manifest.json")).map_err(|e| e.to_string())?;
        runs.push(HeldRun {
            stream: m.stream.clone(),
            run_seed: m.run_seed,
            kept: m.kept,
            manifest_sha256: shards::sha256_hex(&bytes),
        });
    }
    Ok(Some(Holdout { near, runs }))
}

/// Every value of a repeated option.
fn repeated(args: &[String], name: &str) -> Vec<PathBuf> {
    args.windows(2)
        .filter(|w| w[0] == name)
        .map(|w| PathBuf::from(&w[1]))
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------
// Shards
// ---------------------------------------------------------------------------------------------------------------

#[derive(Serialize, Deserialize)]
struct Sidecar {
    run: String,
    stats: ShardStats,
}

/// Accumulates one shard's samples.
struct ShardBuilder {
    rows: Rows,
    skips: BTreeMap<String, u64>,
    sources: BTreeMap<String, u32>,
    strata: BTreeMap<String, u32>,
    seen: HashSet<[u8; 32]>,
}

impl ShardBuilder {
    fn new(width: usize) -> ShardBuilder {
        ShardBuilder {
            rows: Rows::new(width),
            skips: BTreeMap::new(),
            sources: BTreeMap::new(),
            strata: BTreeMap::new(),
            seen: HashSet::new(),
        }
    }

    fn skip(&mut self, code: &str) {
        *self.skips.entry(code.to_owned()).or_default() += 1;
    }

    /// Add a labelled sample, unless a sample with the same masked label is already here.
    fn push(&mut self, s: &Sample) {
        let l = &s.labelled;
        if !self.seen.insert(label_hash(&l.label, &l.mask)) {
            self.skip("duplicate_label");
            return;
        }
        let r = &mut self.rows;
        r.mel.extend_from_slice(&l.mel);
        r.context.extend_from_slice(&l.context);
        r.label.extend_from_slice(&l.label);
        r.mask.extend_from_slice(&l.mask);
        r.index.push(s.index);
        r.seed.push(s.seed);
        r.gen_seed.push(s.gen_seed);
        r.rate.push(s.rate);
        r.source.push(s.source as u8);
        r.stratum.push(s.stratum());
        *self.sources.entry(s.source.name().to_owned()).or_default() += 1;
        *self
            .strata
            .entry(stratum_name(s.source, s.register))
            .or_default() += 1;
    }

    fn finish(self, out: &Path, run: &str, meta: &Meta) -> Result<ShardStats, String> {
        let bytes = shard::encode(meta, &self.rows);
        let file = shards::shard_name(meta.shard);
        let stats = ShardStats {
            file: file.clone(),
            shard: meta.shard,
            first_index: meta.first_index,
            candidates: meta.candidates,
            kept: self.rows.len() as u32,
            bytes: bytes.len() as u64,
            sha256: shards::sha256_hex(&bytes),
            skips: self.skips,
            sources: self.sources,
            strata: self.strata,
        };
        shards::write_atomic(&out.join(&file), &bytes)?;
        let side = Sidecar {
            run: run.to_owned(),
            stats: stats.clone(),
        };
        let json = serde_json::to_vec(&side).map_err(|e| e.to_string())?;
        shards::write_atomic(&out.join(file.replace(".bin", ".json")), &json)?;
        Ok(stats)
    }
}

fn resumed(out: &Path, run: &str, meta: &Meta) -> Option<ShardStats> {
    let file = shards::shard_name(meta.shard);
    let side: Sidecar =
        serde_json::from_slice(&fs::read(out.join(file.replace(".bin", ".json"))).ok()?).ok()?;
    let s = &side.stats;
    let same = side.run == run
        && s.file == file
        && s.shard == meta.shard
        && s.first_index == meta.first_index
        && s.candidates == meta.candidates;
    let bytes = fs::read(out.join(&file)).ok()?;
    (same && bytes.len() as u64 == s.bytes && shards::sha256_hex(&bytes) == s.sha256)
        .then_some(side.stats)
}

/// Shard `k` of a run: candidates `k * size .. min((k + 1) * size, count)`.
fn compute_shard(
    p: &Pipeline,
    out: &Path,
    run: &str,
    k: u32,
    size: u32,
    count: u64,
) -> Result<(ShardStats, Timing, bool), String> {
    let first = u64::from(k) * u64::from(size);
    let end = (first + u64::from(size)).min(count);
    let meta = Meta {
        ds2: DS2_VERSION,
        stream: p.stream.clone(),
        run_seed: p.run_seed,
        shard: k,
        first_index: first,
        candidates: (end - first) as u32,
    };
    if let Some(stats) = resumed(out, run, &meta) {
        return Ok((stats, Timing::default(), true));
    }
    let mut b = ShardBuilder::new(p.sampler.layout().width());
    let mut timing = Timing::default();
    for index in first..end {
        let o = p.sample(index);
        timing.add(&o.timing);
        match o.result {
            Ok(s) => b.push(&s),
            Err(skip) => b.skip(skip.code),
        }
    }
    Ok((b.finish(out, run, &meta)?, timing, false))
}

fn write_manifest(
    p: &Pipeline,
    out: &Path,
    count: u64,
    shard_size: u32,
    shards_done: Vec<ShardStats>,
) -> Result<(Manifest, String), String> {
    let d = describe(p);
    let mut skips: BTreeMap<String, u64> = BTreeMap::new();
    let mut sources: BTreeMap<String, u64> = BTreeMap::new();
    let mut strata: BTreeMap<String, u64> = BTreeMap::new();
    let mut kept = 0u64;
    for s in &shards_done {
        kept += u64::from(s.kept);
        for (k, v) in &s.skips {
            *skips.entry(k.clone()).or_default() += v;
        }
        for (k, v) in &s.sources {
            *sources.entry(k.clone()).or_default() += u64::from(*v);
        }
        for (k, v) in &s.strata {
            *strata.entry(k.clone()).or_default() += u64::from(*v);
        }
    }
    let m = Manifest {
        schema: shard::MANIFEST_SCHEMA.to_owned(),
        kind: "clean".to_owned(),
        ds2: DS2_VERSION,
        stream: p.stream.clone(),
        role: role_of(&p.stream).to_owned(),
        run_seed: p.run_seed,
        count,
        shard_size,
        kept,
        skips,
        sources,
        strata,
        engine: enth_patch::file::ENGINE_VERSION.to_owned(),
        feature_set: d["feature_set"].clone(),
        layout: d["layout"].clone(),
        jnd: d["jnd"].clone(),
        arrays: d["arrays"].clone(),
        sampler: d["sampler"].clone(),
        exclusions: d["exclusions"].clone(),
        warnings: Vec::new(),
        shards: shards_done,
    };
    let mut bytes = serde_json::to_vec_pretty(&m).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    shards::write_atomic(&out.join("manifest.json"), &bytes)?;
    Ok((m, shards::sha256_hex(&bytes)))
}

fn generate(args: &[String]) -> Result<(), String> {
    let f = Flags::parse(
        args,
        &[
            "--count",
            "--seed",
            "--out",
            "--stream",
            "--workers",
            "--shard-size",
            "--gr3",
            "--s2b",
            "--sources",
            "--bass",
            "--holdout",
        ],
        &["--force"],
    )?;
    let count: u64 = f.need("--count")?;
    let seed: u64 = f.need("--seed")?;
    let out = PathBuf::from(f.str("--out").ok_or("--out is required")?);
    let workers: usize = f.num("--workers")?.unwrap_or(1);
    let size: u32 = f.num("--shard-size")?.unwrap_or(64);
    if count == 0 || size == 0 {
        return Err("--count and --shard-size must be at least 1".to_owned());
    }
    let stream = stream(&f);
    let (gr3, s2b) = dirs(&f);
    let started = Instant::now();
    let pool = pool(workers)?;
    let mut p = pipeline_for(
        &pool,
        &stream,
        seed,
        (&gr3, &s2b),
        weights(&f)?,
        true,
        false,
    )?;
    p.holdout = holdout(&p, &repeated(args, "--holdout"))?;
    fs::create_dir_all(&out).map_err(|e| format!("cannot create {}: {e}", out.display()))?;
    if f.has("--force") {
        for k in 0..count.div_ceil(u64::from(size)) {
            let _ =
                fs::remove_file(out.join(shards::shard_name(k as u32).replace(".bin", ".json")));
        }
    }
    let run = run_key(&p, size);
    let n = count.div_ceil(u64::from(size)) as u32;
    eprintln!(
        "ds2 v{DS2_VERSION}: {count} candidates of {stream} (run seed {seed}, weights {}) in {n} shards of {size}, {workers} workers; references ready in {:.1} s ({} labelled)",
        p.sampler.weights().key(),
        started.elapsed().as_secs_f64(),
        p.refs.near.len()
    );
    if let Some(h) = &p.holdout {
        for r in &h.runs {
            eprintln!(
                "holding out {} run seed {}: {} labels (manifest {})",
                r.stream,
                r.run_seed,
                r.kept,
                &r.manifest_sha256[..12]
            );
        }
    }
    let t0 = Instant::now();
    let done: Vec<Result<(ShardStats, Timing, bool), String>> = pool.install(|| {
        (0..n)
            .into_par_iter()
            .map(|k| compute_shard(&p, &out, &run, k, size, count))
            .collect()
    });
    let wall = t0.elapsed().as_secs_f64();
    let mut stats = Vec::new();
    let mut computed = 0u64;
    for r in done {
        let (s, _, resumed) = r?;
        if !resumed {
            computed += u64::from(s.candidates);
        }
        stats.push(s);
    }
    let (m, sha) = write_manifest(&p, &out, count, size, stats)?;
    println!(
        "wrote {} shards to {}: kept {} of {} candidates",
        m.shards.len(),
        out.display(),
        m.kept,
        m.count
    );
    println!(
        "skips by code: {}",
        serde_json::to_string(&m.skips).map_err(|e| e.to_string())?
    );
    println!(
        "kept by stratum: {}",
        serde_json::to_string(&m.strata).map_err(|e| e.to_string())?
    );
    println!("manifest sha256: {sha}");
    if computed > 0 {
        println!(
            "computed {computed} candidates in {wall:.1} s on {workers} workers: {:.2} candidates/s (load average {})",
            computed as f64 / wall,
            crate::ds1::load_average()
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// bench
// ---------------------------------------------------------------------------------------------------------------

/// Counts per kind: drawn on (in the drawn patch), kept on (in the label), kept on and heard.
#[derive(Clone, Default)]
struct KindCount {
    drawn: u64,
    kept: u64,
    heard: u64,
}

#[derive(Default)]
struct Agg {
    candidates: u64,
    kept: u64,
    drawn_by_source: BTreeMap<&'static str, u64>,
    kept_by_source: BTreeMap<&'static str, u64>,
    kept_by_stratum: BTreeMap<String, u64>,
    skips: BTreeMap<String, u64>,
    skips_by_source: BTreeMap<(&'static str, String), u64>,
    examples: BTreeMap<String, Vec<String>>,
    /// (source, kind) -> counts; source "all" too.
    kinds: BTreeMap<(&'static str, &'static str), KindCount>,
    /// Kept samples' loudness above -14, -10, -6 and -3 LUFS, and clipped (peak at or above 1).
    loud: [u64; 5],
    lufs: Vec<f64>,
    /// Anchors' perturbation: (k, n) of preset samples drawn.
    touched: Vec<(usize, usize)>,
    timing: Timing,
}

impl Agg {
    fn merge(mut self, o: Agg) -> Agg {
        self.candidates += o.candidates;
        self.kept += o.kept;
        for (k, v) in o.drawn_by_source {
            *self.drawn_by_source.entry(k).or_default() += v;
        }
        for (k, v) in o.kept_by_source {
            *self.kept_by_source.entry(k).or_default() += v;
        }
        for (k, v) in o.kept_by_stratum {
            *self.kept_by_stratum.entry(k).or_default() += v;
        }
        for (k, v) in o.skips {
            *self.skips.entry(k).or_default() += v;
        }
        for (k, v) in o.skips_by_source {
            *self.skips_by_source.entry(k).or_default() += v;
        }
        for (k, v) in o.examples {
            let mine = self.examples.entry(k).or_default();
            mine.extend(v);
            mine.truncate(3);
        }
        for (k, v) in o.kinds {
            let mine = self.kinds.entry(k).or_default();
            mine.drawn += v.drawn;
            mine.kept += v.kept;
            mine.heard += v.heard;
        }
        for i in 0..5 {
            self.loud[i] += o.loud[i];
        }
        self.lufs.extend(o.lufs);
        self.touched.extend(o.touched);
        self.timing.add(&o.timing);
        self
    }

    fn add(p: &Pipeline, i: u64, o: Outcome) -> Agg {
        let mut a = Agg {
            candidates: 1,
            timing: o.timing,
            ..Agg::default()
        };
        let source = o.draw.as_ref().map_or("none", |d| d.source.name());
        if let Some(d) = &o.draw {
            *a.drawn_by_source.entry(source).or_default() += 1;
            for k in anchors::kinds_on(&d.patch) {
                for s in [source, "all"] {
                    a.kinds.entry((s, k)).or_default().drawn += 1;
                }
            }
            if let Some(t) = d.perturbed {
                a.touched.push(t);
            }
        }
        match o.result {
            Ok(s) => {
                a.kept = 1;
                *a.kept_by_source.entry(source).or_default() += 1;
                *a.kept_by_stratum
                    .entry(stratum_name(s.source, s.register))
                    .or_default() += 1;
                let l = &s.labelled;
                for (j, b) in [-14.0, -10.0, -6.0, -3.0].iter().enumerate() {
                    if l.lufs > *b {
                        a.loud[j] += 1;
                    }
                }
                if l.peak >= 1.0 {
                    a.loud[4] += 1;
                }
                a.lufs.push(l.lufs);
                let layout = p.sampler.layout();
                let inaudible: Vec<&str> = s
                    .heard
                    .iter()
                    .filter(|h| h.inaudible())
                    .map(|h| layout.enables()[h.enable].id.as_str())
                    .collect();
                for k in anchors::kinds_on(&s.canonical) {
                    for src in [source, "all"] {
                        let c = a.kinds.entry((src, k)).or_default();
                        c.kept += 1;
                        if !inaudible.contains(&k) {
                            c.heard += 1;
                        }
                    }
                }
            }
            Err(skip) => {
                *a.skips.entry(skip.code.to_owned()).or_default() += 1;
                *a.skips_by_source
                    .entry((source, skip.code.to_owned()))
                    .or_default() += 1;
                a.examples
                    .entry(skip.code.to_owned())
                    .or_default()
                    .push(format!("sample {i} ({source}): {}", skip.detail));
            }
        }
        a
    }
}

fn pct(n: u64, of: u64) -> String {
    if of == 0 {
        "-".to_owned()
    } else {
        format!("{:.1} %", 100.0 * n as f64 / of as f64)
    }
}

fn bench(args: &[String]) -> Result<(), String> {
    let f = Flags::parse(
        args,
        &[
            "--count",
            "--seed",
            "--stream",
            "--workers",
            "--gr3",
            "--s2b",
            "--start",
            "--sources",
            "--bass",
        ],
        &[],
    )?;
    let count: u64 = f.need("--count")?;
    let seed: u64 = f.num("--seed")?.unwrap_or(1);
    let start: u64 = f.num("--start")?.unwrap_or(0);
    let workers: usize = f.num("--workers")?.unwrap_or(1);
    let (gr3, s2b) = dirs(&f);
    let pool = pool(workers)?;
    let t = Instant::now();
    let p = pipeline_for(
        &pool,
        &stream(&f),
        seed,
        (&gr3, &s2b),
        weights(&f)?,
        true,
        false,
    )?;
    let refs_s = t.elapsed().as_secs_f64();
    let t = Instant::now();
    let agg = pool.install(|| {
        (start..start + count)
            .into_par_iter()
            .map(|i| Agg::add(&p, i, p.sample(i)))
            .reduce(Agg::default, Agg::merge)
    });
    let wall = t.elapsed().as_secs_f64();
    let n = count as f64;
    let s = &p.refs.summary;
    println!(
        "## ds2 bench: {count} candidates of {} (run seed {seed}, from index {start}, weights {})\n",
        p.stream,
        p.sampler.weights().key()
    );
    println!(
        "references: {refs_s:.1} s ({} generator targets, {} GR3 presets, {} S2b patch targets; {} labelled, {} unlabelled)",
        s.generator_targets,
        s.gr3_presets,
        s.s2b_patches,
        s.labelled,
        s.unlabelled.len()
    );
    for u in &s.unlabelled {
        println!("- a reference that does not label (it stays out of the near index): {u}");
    }
    println!(
        "throughput: {:.2} candidates/s, {:.2} samples/s kept, on {workers} workers in {wall:.1} s (load average {}); kept {} of {count} ({})",
        n / wall,
        agg.kept as f64 / wall,
        crate::ds1::load_average(),
        agg.kept,
        pct(agg.kept, count)
    );
    let tm = &agg.timing;
    println!(
        "cpu per candidate by stage (ms): draw {:.1}, render {:.1}, audibility {:.1}, intake {:.1}, features {:.1}, label {:.1}; total {:.1}",
        1e3 * tm.draw / n,
        1e3 * tm.render / n,
        1e3 * tm.audibility / n,
        1e3 * tm.intake / n,
        1e3 * tm.features / n,
        1e3 * tm.label / n,
        1e3 * tm.total() / n
    );
    println!("\n### Kept by source and stratum\n");
    println!("| source | drawn | kept | kept share |");
    println!("| --- | --- | --- | --- |");
    for src in ["v2", "preset", "uniform"] {
        let d = agg.drawn_by_source.get(src).copied().unwrap_or(0);
        let k = agg.kept_by_source.get(src).copied().unwrap_or(0);
        println!("| {src} | {d} | {k} | {} |", pct(k, d));
    }
    println!("\n| stratum | kept | of all kept |");
    println!("| --- | --- | --- |");
    for (k, v) in &agg.kept_by_stratum {
        println!("| {k} | {v} | {} |", pct(*v, agg.kept));
    }
    println!("\n### Skips by code\n");
    println!("| code | count | share of candidates | v2 | preset | uniform |");
    println!("| --- | --- | --- | --- | --- | --- |");
    for (code, c) in &agg.skips {
        let by = |s: &'static str| {
            agg.skips_by_source
                .get(&(s, code.clone()))
                .copied()
                .unwrap_or(0)
        };
        println!(
            "| {code} | {c} | {} | {} | {} | {} |",
            pct(*c, count),
            by("v2"),
            by("preset"),
            by("uniform")
        );
    }
    for (code, ex) in &agg.examples {
        for e in ex {
            println!("- {code}: {e}");
        }
    }
    println!(
        "\n### Each kind's on-rate (amendment A1: in-ds2 rates, about twice the rate wanted over the pool)\n"
    );
    println!(
        "| kind | wanted in ds2 (2w) | v2 table rate | drawn on, all | kept on, all | kept on and heard, all | drawn on: v2 / preset / uniform |"
    );
    println!("| --- | --- | --- | --- | --- | --- | --- |");
    let drawn_all: u64 = agg.drawn_by_source.values().sum();
    for k in v2::KINDS {
        let c = |s: &'static str| agg.kinds.get(&(s, k.id)).cloned().unwrap_or_default();
        let all = c("all");
        let by =
            |s: &'static str| pct(c(s).drawn, agg.drawn_by_source.get(s).copied().unwrap_or(0));
        println!(
            "| {}{} | {} % | {} % | {} | {} | {} | {} / {} / {} |",
            k.id,
            if k.switch { "" } else { " (routed)" },
            2 * u32::from(k.wanted),
            k.percent,
            pct(all.drawn, drawn_all),
            pct(all.kept, agg.kept),
            pct(all.heard, agg.kept),
            by("v2"),
            by("preset"),
            by("uniform")
        );
    }
    println!(
        "\n### Loudness of the kept renders (the -60 LUFS floor stays; what an upper bound would drop)\n"
    );
    let mut l = agg.lufs.clone();
    l.sort_by(f64::total_cmp);
    if !l.is_empty() {
        println!(
            "integrated loudness: median {:.1} LUFS, 1 % {:.1}, 99 % {:.1}, max {:.1}",
            l[l.len() / 2],
            l[l.len() / 100],
            l[(l.len() * 99) / 100],
            l[l.len() - 1]
        );
    }
    println!(
        "above -14 LUFS: {} ({}); above -10: {} ({}); above -6: {} ({}); above -3: {} ({}); clipped (peak >= 1): {} ({})",
        agg.loud[0],
        pct(agg.loud[0], agg.kept),
        agg.loud[1],
        pct(agg.loud[1], agg.kept),
        agg.loud[2],
        pct(agg.loud[2], agg.kept),
        agg.loud[3],
        pct(agg.loud[3], agg.kept),
        agg.loud[4],
        pct(agg.loud[4], agg.kept)
    );
    if !agg.touched.is_empty() {
        let mean_k =
            agg.touched.iter().map(|(k, _)| *k as f64).sum::<f64>() / agg.touched.len() as f64;
        let mean_n =
            agg.touched.iter().map(|(_, n)| *n as f64).sum::<f64>() / agg.touched.len() as f64;
        let all = agg.touched.iter().filter(|(k, n)| k == n).count();
        println!(
            "\npreset source: {} draws perturbed {mean_k:.1} of {mean_n:.1} non-default entries on average; {} ({}) perturbed all of them",
            agg.touched.len(),
            all,
            pct(all as u64, agg.touched.len() as u64)
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// show
// ---------------------------------------------------------------------------------------------------------------

fn show(args: &[String]) -> Result<(), String> {
    let f = Flags::parse(
        args,
        &[
            "--index",
            "--count",
            "--seed",
            "--stream",
            "--gr3",
            "--s2b",
            "--sources",
            "--bass",
        ],
        &["--json"],
    )?;
    let index: u64 = f.need("--index")?;
    let count: u64 = f.num("--count")?.unwrap_or(1);
    let seed: u64 = f.num("--seed")?.unwrap_or(1);
    let stream = stream(&f);
    let (gr3, s2b) = dirs(&f);
    let pool = pool(rayon::current_num_threads())?;
    // EVD's targets are judged by every skip code, the near test included, so `show` builds the references (once,
    // for `--count` consecutive indices: one JSON object per line when there are several).
    let p = pipeline_for(&pool, &stream, seed, (&gr3, &s2b), weights(&f)?, true, true)?;
    let shown: Vec<Result<Value, String>> = pool.install(|| {
        (index..index + count.max(1))
            .into_par_iter()
            .map(|i| show_one(&p, i, f.has("--json")))
            .collect()
    });
    for v in shown {
        let v = v?;
        let text = if count > 1 {
            serde_json::to_string(&v)
        } else {
            serde_json::to_string_pretty(&v)
        };
        println!("{}", text.map_err(|e| e.to_string())?);
    }
    Ok(())
}

/// One candidate of `p`'s stream in words (`schema` `enth.ds2-show/1`): its draw, its stratum, its skip code or its
/// canonical patch with the kinds that are on and heard, and (with `json`) its label and loss mask.
fn show_one(p: &Pipeline, index: u64, json_rows: bool) -> Result<Value, String> {
    let o = p.sample(index);
    let layout = p.sampler.layout();
    let Some(d) = &o.draw else {
        let s = o.result.expect_err("no draw is a skip");
        return Ok(
            json!({"schema": "enth.ds2-show/1", "index": index, "skip": s.code, "detail": s.detail}),
        );
    };
    let mut v = json!({
        "schema": "enth.ds2-show/1",
        "ds2": DS2_VERSION,
        "stream": p.stream,
        "run_seed": p.run_seed,
        "weights": p.sampler.weights().key(),
        "index": d.index,
        "seed": d.seed,
        "source": d.source.name(),
        "register": d.register.name(),
        "stratum": stratum_name(d.source, d.register),
        "anchor": d.anchor.map(|i| p.sampler.anchors()[i].stem),
        "perturbed": d.perturbed.map(|(k, n)| json!({"k": k, "of": n})),
        "generator": d.generator.as_ref().map(|g| json!({"seed": g.spec.seed, "code": g.code, "fingerprint": g.fingerprint})),
        "rate": d.rate,
        "length_ms": d.length_ms,
        "notes": d.notes.iter().map(|n| json!({"key": n.key, "velocity": n.velocity, "start_ms": n.start_ms, "hold_ms": n.hold_ms})).collect::<Vec<_>>(),
        "kinds_drawn": anchors::kinds_on(&d.patch),
    });
    match &o.result {
        Err(s) => {
            v["skip"] = json!(s.code);
            v["detail"] = json!(s.detail);
        }
        Ok(s) => {
            let heard: Vec<Value> = s
                .heard
                .iter()
                .map(|h| json!({"module": layout.enables()[h.enable].id.to_string(), "nepers": h.nepers, "model": h.model, "audible": !h.inaudible()}))
                .collect();
            let kinds = anchors::kinds_on(&s.canonical);
            let inaudible: Vec<&str> = s
                .heard
                .iter()
                .filter(|h| h.inaudible())
                .map(|h| layout.enables()[h.enable].id.as_str())
                .collect();
            v["skip"] = Value::Null;
            v["kinds"] = json!(kinds);
            v["kinds_audible"] = json!(
                kinds
                    .iter()
                    .filter(|k| !inaudible.contains(k))
                    .collect::<Vec<_>>()
            );
            v["audibility"] = json!(heard);
            v["lufs"] = json!(s.labelled.lufs);
            v["told_key"] = json!(s.labelled.cue.key);
            v["patch"] =
                serde_json::from_str::<Value>(&s.canonical.to_json()).map_err(|e| e.to_string())?;
            if json_rows {
                v["label"] = json!(s.labelled.label);
                v["mask"] = json!(s.labelled.mask);
            } else {
                let names = layout.entry_names();
                let carried: Vec<String> = names
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| s.labelled.mask[*i] > 0.0 && s.labelled.label[*i] != 0.0)
                    .map(|(i, n)| format!("{n} = {}", s.labelled.label[i]))
                    .collect();
                v["label_carried"] = json!(carried);
            }
        }
    }
    Ok(v)
}

// ---------------------------------------------------------------------------------------------------------------
// near
// ---------------------------------------------------------------------------------------------------------------

/// The near pairs among labelled rows, by the near test itself (layout 2, ds2's loss scale, [`NEAR_RADIUS`]): for
/// each row in order, every earlier row within the radius, as `(later, earlier, steps)`.
///
/// # Errors
/// A label or mask that is not layout 2's width.
pub(crate) fn near_pairs(
    rows: &[(String, Vec<f32>, Vec<f32>)],
) -> Result<Vec<(String, String, f32)>, String> {
    let layout = OutputLayout::v2();
    let mut index = NearIndex::with_scale(&layout, NEAR_RADIUS, jnd::build(&layout).0);
    let mut pairs = Vec::new();
    for (id, label, mask) in rows {
        if label.len() != layout.width() || mask.len() != layout.width() {
            return Err(format!(
                "{id}: a label of {} and a mask of {} entries, not layout 2's {}",
                label.len(),
                mask.len(),
                layout.width()
            ));
        }
        for (other, steps) in index.all_near(label, mask) {
            pairs.push((id.clone(), other.to_owned(), steps));
        }
        index.add(id.clone(), label, mask);
    }
    Ok(pairs)
}

/// `ds2 near --rows FILE`: `FILE` holds one JSON object a line with `id` (a string), `label` and `mask` (as
/// `ds2 show --json` prints them). Prints `enth.ds2-near/1`: every pair of rows within one just-noticeable step.
/// `content/s2b-eval/select_ds2.py` reads it for the selection's rule 5 (a candidate near an accepted target).
fn near_cmd(args: &[String]) -> Result<(), String> {
    #[derive(Deserialize)]
    struct Row {
        id: String,
        label: Vec<f32>,
        mask: Vec<f32>,
    }
    let f = Flags::parse(args, &["--rows"], &[])?;
    let path: String = f.need("--rows")?;
    let text = fs::read_to_string(&path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let mut rows = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let r: Row = serde_json::from_str(line).map_err(|e| format!("{path}:{}: {e}", n + 1))?;
        rows.push((r.id, r.label, r.mask));
    }
    let pairs = near_pairs(&rows)?;
    let v = json!({
        "schema": "enth.ds2-near/1",
        "rows": rows.len(),
        "near_radius_steps": NEAR_RADIUS,
        "pairs": pairs.iter().map(|(a, b, d)| json!({"a": a, "b": b, "steps": d})).collect::<Vec<_>>(),
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?
    );
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// anchors
// ---------------------------------------------------------------------------------------------------------------

fn anchors_cmd(args: &[String]) -> Result<(), String> {
    let f = Flags::parse(args, &["--draws", "--gr3", "--s2b"], &[])?;
    let draws: u64 = f.num("--draws")?.unwrap_or(4_000);
    let (gr3, s2b) = dirs(&f);
    let ex = Exclusions::load_s2b(&gr3, &s2b)?;
    let sampler = Sampler::new(Some(&ex), Weights::default())?;
    let l = sampler.layout();
    let anchors = sampler.anchors();
    println!("## ds2 anchors: projection onto layout 2, and the random-subset perturbation\n");
    println!(
        "| anchor | origin | kinds on | non-default entries | resets outside the layout | converted or dropped | nepers moved |"
    );
    println!("| --- | --- | --- | --- | --- | --- | --- |");
    let moved: Vec<Option<f64>> = anchors
        .par_iter()
        .map(|a| anchors::nepers(&a.original, &a.projected))
        .collect();
    for (a, nep) in anchors.iter().zip(&moved) {
        println!(
            "| {} | {} | {} | {} | {} | {} | {} |",
            a.stem,
            a.origin,
            a.kinds().join(", "),
            anchors::non_default(l, &a.projected).len(),
            anchors::resets(l, a).len(),
            a.notes.len(),
            nep.map_or("silent".to_owned(), |n| format!("{n:.3}"))
        );
    }
    let mut n: Vec<f64> = moved.iter().flatten().copied().collect();
    n.sort_by(f64::total_cmp);
    if !n.is_empty() {
        println!(
            "\nmedian {:.3} nepers, max {:.3}; {} of {} within one step (0.125)",
            n[n.len() / 2],
            n[n.len() - 1],
            n.iter().filter(|x| **x <= INAUDIBLE_NEPERS).count(),
            n.len()
        );
    }
    println!(
        "\n### The real anchor counts per kind (priors-v2.txt's `anchors=n/15` were estimates)\n"
    );
    println!("| kind | anchors with it | the table's estimate |");
    println!("| --- | --- | --- |");
    for k in v2::KINDS {
        let have = anchors.iter().filter(|a| a.kinds().contains(&k.id)).count();
        println!("| {} | {have}/15 | {}/15 |", k.id, k.anchors);
    }
    // How many parameters a perturbation touches: the preset source's own draws, on s2/train, run seed 1.
    let mut per: BTreeMap<usize, Vec<(usize, usize, usize)>> = BTreeMap::new();
    let rows: Vec<(usize, usize, usize, usize)> = (0..draws)
        .into_par_iter()
        .filter_map(|i| {
            let d = sampler.draw(STREAM_TRAIN, 1, i).ok()?;
            let a = d.anchor?;
            let (k, of) = d.perturbed?;
            let changed = changed_entries(l, &anchors[a].projected, &d.patch);
            Some((a, k, of, changed))
        })
        .collect();
    for (a, k, of, changed) in rows {
        per.entry(a).or_default().push((k, of, changed));
    }
    println!(
        "\n### How many entries a perturbation touches ({draws} candidates of s2/train, run seed 1)\n"
    );
    println!(
        "| anchor | preset draws | non-default entries | k drawn: mean (min-max) | layout entries changed after the rules: mean (min-max) | all perturbed |"
    );
    println!("| --- | --- | --- | --- | --- | --- |");
    for (a, v) in &per {
        let mean = |f: &dyn Fn(&(usize, usize, usize)) -> usize| {
            v.iter().map(|x| f(x) as f64).sum::<f64>() / v.len() as f64
        };
        let range = |f: &dyn Fn(&(usize, usize, usize)) -> usize| {
            let lo = v.iter().map(f).min().unwrap_or(0);
            let hi = v.iter().map(f).max().unwrap_or(0);
            format!("{lo}-{hi}")
        };
        println!(
            "| {} | {} | {} | {:.1} ({}) | {:.1} ({}) | {} |",
            anchors[*a].stem,
            v.len(),
            v[0].1,
            mean(&|x| x.0),
            range(&|x| x.0),
            mean(&|x| x.2),
            range(&|x| x.2),
            pct(
                v.iter().filter(|x| x.0 == x.1).count() as u64,
                v.len() as u64
            )
        );
    }
    println!("\n### What projection did, per anchor\n");
    for a in anchors {
        println!("{} ({}):", a.stem, a.name);
        for note in &a.notes {
            println!("  - {note}");
        }
        for r in anchors::resets(l, a) {
            println!("  - reset {r}");
        }
    }
    Ok(())
}

/// The layout entries (values, choices, switches, route cells) that differ between two patches.
fn changed_entries(l: &OutputLayout, a: &enth_patch::Patch, b: &enth_patch::Patch) -> usize {
    let values = l
        .continuous()
        .iter()
        .chain(l.categorical())
        .filter(|e| a.value(&e.addr) != b.value(&e.addr))
        .count();
    let switches = l
        .enables()
        .iter()
        .filter(|e| a.find(&e.id).map(|(_, m)| m.enabled) != b.find(&e.id).map(|(_, m)| m.enabled))
        .count();
    let depth =
        |p: &enth_patch::Patch, src: &enth_patch::ModSource, dst: &enth_patch::ParamAddr| {
            p.routes
                .iter()
                .find(|r| &r.src == src && &r.dst == dst)
                .map(|r| r.depth)
        };
    let cells = l
        .routes()
        .iter()
        .chain(l.audio().iter().map(|x| &x.cell))
        .filter(|c| depth(a, &c.src, &c.dst) != depth(b, &c.src, &c.dst))
        .count();
    values + switches + cells
}

// ---------------------------------------------------------------------------------------------------------------
// audit
// ---------------------------------------------------------------------------------------------------------------

/// A kept sample's source and, for every switch that is on (old and new), both distances.
type AuditRow = (&'static str, Vec<(usize, Option<f64>, Option<f64>)>);

/// Per (source, switch): on, inaudible by the flag's measure, inaudible by the model-input measure, both distances.
#[derive(Default)]
struct Cell {
    on: u64,
    pooled_quiet: u64,
    mel_quiet: u64,
    both_quiet: u64,
    pooled: Vec<f64>,
    mel: Vec<f64>,
}

fn audit(args: &[String]) -> Result<(), String> {
    let f = Flags::parse(
        args,
        &[
            "--count",
            "--seed",
            "--stream",
            "--workers",
            "--gr3",
            "--s2b",
        ],
        &[],
    )?;
    let count: u64 = f.need("--count")?;
    let seed: u64 = f.num("--seed")?.unwrap_or(1);
    let workers: usize = f.num("--workers")?.unwrap_or(1);
    let (gr3, s2b) = dirs(&f);
    let pool = pool(workers)?;
    let p = pipeline_for(
        &pool,
        &stream(&f),
        seed,
        (&gr3, &s2b),
        Weights::default(),
        false,
        false,
    )?;
    let layout = p.sampler.layout();
    let all: Vec<usize> = (0..layout.enables().len()).collect();
    // Per kept sample: its source and, for every switch that is on (old and new), both distances.
    let rows: Vec<AuditRow> = pool.install(|| {
        (0..count)
            .into_par_iter()
            .filter_map(|i| {
                let o = p.sample(i);
                let d = o.draw?;
                let s = o.result.ok()?;
                let perf = d.phrase().performance();
                let rendered = enth_render::render(
                    &s.canonical,
                    &perf,
                    &enth_render::RenderSpec::new(d.rate, d.render_seed),
                )
                .ok()?;
                Some((
                    d.source.name(),
                    p.audit_switches(&s.canonical, &d, &rendered.mid(), &s.labelled.mel, &all),
                ))
            })
            .collect()
    });
    let mut table: BTreeMap<(&str, String), Cell> = BTreeMap::new();
    for (src, heard) in &rows {
        for (i, pooled, mel) in heard {
            let id = layout.enables()[*i].id.to_string();
            for s in [*src, "all"] {
                let c = table.entry((s, id.clone())).or_default();
                c.on += 1;
                if pooled.is_some_and(|x| x < INAUDIBLE_NEPERS) {
                    c.pooled_quiet += 1;
                }
                if mel.is_some_and(|x| x < INAUDIBLE_NEPERS) {
                    c.mel_quiet += 1;
                }
                if pooled.is_some_and(|x| x < INAUDIBLE_NEPERS)
                    && mel.is_some_and(|x| x < INAUDIBLE_NEPERS)
                {
                    c.both_quiet += 1;
                }
                c.pooled.extend(pooled);
                c.mel.extend(mel);
            }
        }
    }
    println!(
        "## ds2 audit: {} kept samples of {count} candidates ({}, run seed {seed})\n",
        rows.len(),
        p.stream
    );
    println!(
        "A structure label says 'on' when the module is switched on. Two measures of switching the module off: **pooled**, the bank's pooled log-mel, and **model input**, the mean absolute difference of feature set 1's log-mel (what the model hears). **The flag** (what `ds2` masks by, the F3m judge's M1): both under {INAUDIBLE_NEPERS} nepers; then every row the module owns loses its loss. `ds2` flags the six new switches; the four old switches keep `ds1`'s rule (always a loss), for consistency with the `ds1` half, which labels them the same way, and because flagging them would add about 40 % to the audibility stage's CPU.\n"
    );
    println!(
        "| source | switch | new | on | inaudible (pooled) | share | inaudible (model input) | share | inaudible (both: the flag) | share | median nepers: pooled / model input |"
    );
    println!("| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |");
    let new: Vec<String> = p
        .new_switches()
        .iter()
        .map(|i| layout.enables()[*i].id.to_string())
        .collect();
    let median = |v: &[f64]| {
        let mut v = v.to_vec();
        v.sort_by(f64::total_cmp);
        v.get(v.len() / 2)
            .map_or("-".to_owned(), |m| format!("{m:.3}"))
    };
    let mut totals: BTreeMap<(&str, bool), (u64, u64, u64, u64)> = BTreeMap::new();
    for ((src, id), c) in &table {
        let is_new = new.contains(id);
        println!(
            "| {src} | {id} | {} | {} | {} | {} | {} | {} | {} | {} | {} / {} |",
            if is_new { "yes" } else { "no" },
            c.on,
            c.pooled_quiet,
            pct(c.pooled_quiet, c.on),
            c.mel_quiet,
            pct(c.mel_quiet, c.on),
            c.both_quiet,
            pct(c.both_quiet, c.on),
            median(&c.pooled),
            median(&c.mel)
        );
        let t = totals.entry((src, is_new)).or_default();
        t.0 += c.on;
        t.1 += c.pooled_quiet;
        t.2 += c.mel_quiet;
        t.3 += c.both_quiet;
    }
    println!();
    for ((src, is_new), (on, quiet, mel, both)) in &totals {
        println!(
            "{src}, {} switches: {quiet} of {on} 'on' labels inaudible by the pooled measure ({}), {mel} by the model-input measure ({}), {both} by both, the flag ({})",
            if *is_new {
                "the six new"
            } else {
                "the four old"
            },
            pct(*quiet, *on),
            pct(*mel, *on),
            pct(*both, *on)
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// exclude check
// ---------------------------------------------------------------------------------------------------------------

/// Whether `dir` holds a `ds2` run (its manifest's schema).
pub(crate) fn is_ds2_run(dir: &Path) -> bool {
    fs::read_to_string(dir.join("manifest.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .is_some_and(|v| v["schema"] == shard::MANIFEST_SCHEMA)
}

fn weights_of(m: &Manifest) -> Result<Weights, String> {
    let w = &m.sampler["weights"];
    let n = |v: &Value| {
        v.as_u64()
            .map(|x| x as u32)
            .ok_or("the manifest's weights are not whole numbers")
    };
    Ok(Weights {
        sources: [
            n(&w["sources"]["v2"])?,
            n(&w["sources"]["preset"])?,
            n(&w["sources"]["uniform"])?,
        ],
        bass: n(&w["bass_percent"])?,
    })
}

/// `exclude check RUN_DIR` for a `ds2` run: re-read it and assert the four lists again, independently of the pass
/// that made it. Exit 0 means clean.
pub(crate) fn check_run(
    dir: &Path,
    gr3: &Path,
    s2b: &Path,
    against: &[PathBuf],
) -> Result<(), String> {
    let m = shard::verify(dir)?;
    let ex = Exclusions::load_s2b(gr3, s2b)?;
    let sha = crate::ds1::anchors::hex(&ex.sha256);
    if m.exclusions["sha256"] != json!(sha) {
        return Err(format!(
            "{} was made against other exclusion lists ({}; these are {sha}): rerun it",
            dir.display(),
            m.exclusions["sha256"]
        ));
    }
    if m.ds2 != DS2_VERSION {
        return Err(format!(
            "{} is ds2 v{}; this build checks v{DS2_VERSION}",
            dir.display(),
            m.ds2
        ));
    }
    check_stream(&ex, &m.stream, false)?;
    let pool = pool(rayon::current_num_threads())?;
    let p = pipeline_for(
        &pool,
        &m.stream,
        m.run_seed,
        (gr3, s2b),
        weights_of(&m)?,
        true,
        false,
    )?;
    let (checked, duplicates, rows) = check_rows(&p, &m, dir)?;
    for other in against {
        let (o, labels) =
            run_labels(other).map_err(|e| format!("--against takes another ds2 run: {e}"))?;
        if o.stream == m.stream && o.run_seed == m.run_seed {
            return Err(format!(
                "{} is the same stream and seed as {}",
                other.display(),
                dir.display()
            ));
        }
        let mut near = NearIndex::with_scale(
            p.sampler.layout(),
            NEAR_RADIUS,
            jnd::build(p.sampler.layout()).0,
        );
        for (id, l, mk) in &labels {
            near.add(id.clone(), l, mk);
        }
        let hits: Vec<String> = rows
            .par_iter()
            .filter_map(|(l, mk)| {
                near.near(l, mk)
                    .map(|(id, d)| format!("{id} ({d:.2} steps)"))
            })
            .take_any(5)
            .collect();
        if !hits.is_empty() {
            return Err(format!(
                "{} has labels within {NEAR_RADIUS} step of {}: {} (`ds2 gen --holdout {}` makes a run that holds it out)",
                dir.display(),
                other.display(),
                hits.join(", "),
                other.display()
            ));
        }
    }
    println!(
        "clean: {checked} samples of {} ({} stream {}, run seed {}): no listed seed, code or fingerprint on the four lists ({} entries; the sketches and EVD's targets among them), none within {NEAR_RADIUS} step of the {} labelled references ({} generator targets by rule 3){}; {duplicates} exact label duplicates across shards (dedup is within a shard)",
        dir.display(),
        m.role,
        m.stream,
        m.run_seed,
        p.ex.counts.values().sum::<usize>(),
        p.refs.summary.labelled,
        p.refs.summary.generator_targets,
        if against.is_empty() {
            String::new()
        } else {
            format!(
                ", none within {NEAR_RADIUS} step of {} other run(s)",
                against.len()
            )
        }
    );
    Ok(())
}

type Labels = Vec<(Vec<f32>, Vec<f32>)>;

/// The per-sample assertions of `exclude check` on a verified `ds2` run: the stored seeds, a re-draw from the key,
/// the lists and rule 3 again, the stratum, and the label-space test against the references.
fn check_rows(p: &Pipeline, m: &Manifest, dir: &Path) -> Result<(u64, u64, Labels), String> {
    let mut seen: HashSet<[u8; 32]> = HashSet::new();
    let mut duplicates = 0u64;
    let mut checked = 0u64;
    let mut out: Labels = Vec::new();
    for s in &m.shards {
        let bytes = fs::read(dir.join(&s.file)).map_err(|e| format!("{}: {e}", s.file))?;
        let (_, rows) = shard::decode(&bytes).map_err(|e| format!("{}: {e}", s.file))?;
        for i in 0..rows.len() {
            let (label, mask) = rows.row(i);
            let at = format!("{}: sample {}", s.file, rows.index[i]);
            if let Some(hit) = p.ex.seed(rows.seed[i]) {
                return Err(format!("{at}: {hit}"));
            }
            if rows.gen_seed[i] != 0
                && let Some(hit) = p.ex.seed(rows.gen_seed[i])
            {
                return Err(format!("{at}: {hit}"));
            }
            let d = p
                .sampler
                .draw(&m.stream, m.run_seed, rows.index[i])
                .map_err(|e| format!("{at} no longer draws: {e}"))?;
            let gen_seed = d.generator.as_ref().map_or(0, |g| g.spec.seed);
            if d.seed != rows.seed[i]
                || gen_seed != rows.gen_seed[i]
                || d.source as u8 != rows.source[i]
                || d.stratum() != rows.stratum[i]
                || d.rate != rows.rate[i]
            {
                return Err(format!(
                    "{at} is not what its key draws (the sampler moved?)"
                ));
            }
            p.screen(&d).map_err(|e| format!("{at}: {e}"))?;
            if let Some((id, dist)) = p.refs.near.near(label, mask) {
                return Err(format!("{at} is within {dist:.2} steps of reference {id}"));
            }
            if !seen.insert(label_hash(label, mask)) {
                duplicates += 1;
            }
            out.push((label.to_vec(), mask.to_vec()));
            checked += 1;
        }
    }
    Ok((checked, duplicates, out))
}

// ---------------------------------------------------------------------------------------------------------------
// The screen of ds1 runs against the S2b targets
// ---------------------------------------------------------------------------------------------------------------

/// A label row and its loss mask.
type LabelMask = (Vec<f32>, Vec<f32>);

/// A target to label for the screen: its id, its patch on layout 1, its notes and length (ms).
type ScreenJob = (
    String,
    enth_patch::Patch,
    Vec<enth_challenge::model::PhraseNote>,
    u32,
);

/// `exclude screen RUN_DIR`: a `ds1` run (made under GR3's three lists, which `ds1` keeps) screened against the S2b
/// list's targets, as EVD's hygiene asks before the sealed read: every EVD generator target and every `sets.toml`
/// patch target layout 1 can hold (projected onto it), labelled by the product's intake, against every sample's
/// label (one step of `ds1`'s scale), and rule 3 for the `v1` samples against EVD's generator targets. It reports
/// every hit and fails nothing: a dev target with a hit is flagged, a test target dropped (`content/s2b-eval/README.md`,
/// "The near-duplicate screen").
pub(crate) fn screen_ds1_run(dir: &Path, gr3: &Path, s2b: &Path) -> Result<(), String> {
    use crate::ds1::pipeline::{
        Clip, REFERENCE_RATE, References, label_clip, near_duplicate, parse_targets,
    };
    let m = shards::verify(dir)?;
    let l1 = OutputLayout::v1();
    let all = Exclusions::load_s2b(gr3, s2b)?;
    let gr3_only = Exclusions::load(gr3)?;
    let s2b_codes: Vec<String> = all
        .codes()
        .filter(|c| gr3_only.code(c).is_none())
        .cloned()
        .collect();
    let gens = References::generators(&all, &l1)?.generator;
    let gens: Vec<_> = gens
        .into_iter()
        .filter(|g| s2b_codes.contains(&g.code))
        .collect();
    let mut jobs: Vec<ScreenJob> = gens
        .iter()
        .map(|g| {
            let ph = g.generated.phrase();
            (
                g.code.clone(),
                g.generated.patch.clone(),
                ph.notes.to_vec(),
                ph.length_ms,
            )
        })
        .collect();
    let text = fs::read_to_string(s2b.join("sets.toml")).map_err(|e| format!("sets.toml: {e}"))?;
    let anchors = crate::ds1::anchors::load(&l1)?;
    for t in parse_targets(&text) {
        let (Some(f), Some((key, velocity, hold_ms, length_ms))) = (t.file, t.perf) else {
            continue;
        };
        if t.kind != "preset"
            || anchors
                .iter()
                .any(|a| f.ends_with(&format!("/{}.patch.json", a.stem)))
        {
            continue;
        }
        let body =
            fs::read_to_string(gr3.join("../..").join(&f)).map_err(|e| format!("{f}: {e}"))?;
        let loaded = enth_patch::file::load(&body).map_err(|e| format!("{f}: {e}"))?;
        let patch = crate::ds1::anchors::project(&l1, &loaded.patch)?;
        let note = enth_challenge::model::PhraseNote {
            key,
            velocity,
            start_ms: 0,
            hold_ms,
        };
        jobs.push((t.id, patch, vec![note], length_ms));
    }
    let labelled: Vec<(String, Option<LabelMask>)> = jobs
        .par_iter()
        .map(|(id, patch, notes, length_ms)| {
            let clip = Clip {
                patch,
                notes,
                length_ms: *length_ms,
                rate: REFERENCE_RATE,
                render_seed: enth_challenge::model::SCORING_SEED,
            };
            (
                id.clone(),
                label_clip(&l1, &clip).ok().map(|l| (l.label, l.mask)),
            )
        })
        .collect();
    let mut near = NearIndex::new(&l1, NEAR_RADIUS);
    let mut unlabelled = Vec::new();
    for (id, l) in &labelled {
        match l {
            Some((label, mask)) => near.add(id.clone(), label, mask),
            None => unlabelled.push(id.clone()),
        }
    }
    let sampler = crate::ds1::sampler::Sampler::new(None)?;
    let mut hits: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut checked = 0u64;
    for s in &m.shards {
        let bytes = fs::read(dir.join(&s.file)).map_err(|e| format!("{}: {e}", s.file))?;
        let (_, rows) = shards::decode(&bytes).map_err(|e| format!("{}: {e}", s.file))?;
        let found: Vec<(String, String)> = (0..rows.len())
            .into_par_iter()
            .flat_map_iter(|i| {
                let (label, mask) = rows.row(i);
                let at = format!("{}:{}", m.stream, rows.index[i]);
                let mut out = Vec::new();
                if let Some((id, d)) = near.near(label, mask) {
                    out.push((id.to_owned(), format!("{at} label within {d:.2} steps")));
                }
                if rows.gen_seed[i] != 0
                    && let Ok(d) = sampler.draw(&m.stream, m.run_seed, rows.index[i])
                    && let Some(g) = &d.generator
                {
                    for r in gens
                        .iter()
                        .filter(|r| near_duplicate(&g.generated, &r.generated))
                    {
                        out.push((r.code.clone(), format!("{at} rule 3")));
                    }
                }
                out
            })
            .collect();
        for (id, what) in found {
            hits.entry(id).or_default().push(what);
        }
        checked += rows.len() as u64;
    }
    println!(
        "screened {checked} samples of {} ({} stream {}, run seed {}) against {} S2b targets layout 1 can hold ({} labelled; {} generator targets for rule 3; unlabelled: {:?})",
        dir.display(),
        m.role,
        m.stream,
        m.run_seed,
        jobs.len(),
        near.len(),
        gens.len(),
        unlabelled
    );
    println!("targets with a near sample: {}", hits.len());
    for (id, v) in &hits {
        println!(
            "- {id}: {} ({})",
            v.len(),
            v.iter().take(3).cloned().collect::<Vec<_>>().join("; ")
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests;
