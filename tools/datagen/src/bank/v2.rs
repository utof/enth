//! **Owner: lane BNK** (S2b). `bank --format 2`: the S2a bank (`enth_solver::nearest::v2`, `ENTHBANK` format 2), drawn
//! from the `ds2` sampler (docs/r3.md, "The S2a bank").
//!
//! ```text
//! cargo xtask bank --format 2 [--entries 20000] [--out PATH] [--threads 3] [--stream s2/bank] [--seed 1]
//!                  [--holdout STREAM:SEED:COUNT]... [--sources A,B,C] [--bass P] [--gr3 DIR] [--s2b DIR]
//! cargo xtask bank check PATH [--remake]     # a format-2 file is re-asserted here (the format is read from the file)
//! cargo xtask bank probe PATH [--targets N] [--v1-bank PATH] [--stratify 1:all,2:modules,...] [--json PATH]
//! ```
//!
//! # What a build does
//!
//! 1. **Reads the four lists** (GR3's three and `exclude-s2b.txt`, as `ds2` does) and the two target files
//!    (`content/gr3/synth.toml`, `content/s2b-eval/sets.toml`); their SHA-256, in that order, goes into the header.
//! 2. **The references:** `ds2`'s (every listed generator code, GR3's test presets and `sets.toml`'s patch targets,
//!    labelled under layout 2), and each held-out run's kept samples (`--holdout`, by default `s2/dev:1:160`, the
//!    probe's targets, and `s2/eval/dev:1:1024` and `s2/eval/test:1:1024`, EVD's streams, whose targets are drawn
//!    from their first candidates), labelled by the `ds2` pipeline. Every target with a patch (the codes, every patch
//!    file of the two target files, the anchors included, and the held-out samples) is also rendered at its own first
//!    key for the embedding-space rule.
//! 3. **Draws** candidate `i` of the bank's own stream (`s2/bank`, run seed 1, the default strata weights) with the
//!    `ds2` sampler, and screens it as `ds2` does before rendering (the four lists, rule 3 on a `v2` draw).
//! 4. **Renders** it at **its own first key** (velocity 100, held 1 s, a 2 s render at 48 kHz), canonicalised under
//!    that note, and drops a silent one.
//! 5. **Keeps what is heard:** each of the ten switchable modules that is on is switched off in turn (layout 2's
//!    order) and stays off when both the pooled embedding and the model's own input move by under one
//!    just-noticeable step (0.125 nepers) against the full render: `ds2`'s audibility rule, at the entry's note.
//! 6. **The entry:** the patch as its difference from template 1, its signature, the embedding and pitch offset of
//!    its render.
//! 7. **Screens the entry:** within 0.125 nepers of a reference render (the near render); its layout-2 label (by the
//!    product's intake, under its own note) within one step of a reference's (`near_target`) or a held-out sample's
//!    (`near_holdout`); the same patch at the same note as an earlier entry (`duplicate`).
//! 8. **Asserts** the finished bank in a second pass (`assert_bank`): each entry's key draws and screens again, its
//!    patch rebuilds with its signature, its render gives its stored embedding and pitch byte for byte, and it is
//!    clear of every reference by both rules; no two entries alike; the stream is not listed.
//!
//! Candidates are taken in order and results in candidate order, so the bank is the same bytes for any thread count.
#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tooling: reads and writes files, times itself, runs a rayon pool"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Display;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use enth_analysis::Describer;
use enth_analysis::descriptors::Want;
use enth_analysis::features::{FeatureCfg, FeatureExtractor};
use enth_analysis::intake::Intake;
use enth_challenge::loudness;
use enth_challenge::model::{
    Phrase, PhraseId, PhraseNote, PhraseView, SCORING_SAMPLE_RATE, SCORING_SEED,
};
use enth_challenge::patch_round::moved_params;
use enth_challenge::random;
use enth_challenge::score::Scorer;
use enth_challenge::score::sound::{SoundPrepared, SoundV1};
use enth_challenge::v2::InlinePatch;
use enth_challenge::{Challenge, ScoringSpec, Start, Target as ChallengeTarget, TargetContext};
use enth_dsp::util::rng::derive;
use enth_patch::{ModuleId, Op, Patch, apply, file};
use enth_render::{Performance, RenderSpec, render};
use enth_solver::nearest::v2::{
    self as nv2, Bank, Entry, Header, HeldOut, SWITCHES, Signature, Stratify, Template,
};
use enth_solver::nearest::{
    self, EMBEDDING_ID, EMBEDDING_VERSION, Embedding, embed, pitch_cents, reference_hz,
};
use enth_solver::propose::features::ModelInput;
use enth_solver::search::MetricTarget;
use rayon::prelude::*;
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};

use super::{CHUNK, Gr3Render, NEAR_RENDER_NEPERS, hex, near_render, num, opt, pool, workspace};
use crate::ds1::pipeline::{Audio, NEAR_RADIUS, Skip, label_audio, parse_targets};
use crate::ds2::pipeline::{INAUDIBLE_NEPERS, Pipeline, embed_at, model_distance};
use crate::ds2::sampler::{DS2_VERSION, STREAM_PREFIX, Source, Weights};
use crate::ds2::{jnd, pipeline_for};
use crate::exclude::{LISTS, NearIndex, S2B_LIST, default_s2b};

/// The bank's own stream (no `ds2` training, dev or evaluation stream: the builder asserts it).
pub const STREAM: &str = "s2/bank";
/// The default size.
const DEFAULT_ENTRIES: usize = 20_000;
/// Every entry's note: velocity (MIDI), hold and render length.
const VELOCITY: u8 = 100;
const HOLD_MS: u32 = 1_000;
const LENGTH_MS: u32 = 2_000;
/// The render rate and seed (format 1's).
const SAMPLE_RATE: u32 = super::SAMPLE_RATE;
const RENDER_SEED: u64 = super::RENDER_SEED;
/// The held-out runs by default: the probe's targets, and EVD's two evaluation streams (their targets are drawn from
/// the first candidates in order, `sets.toml`'s `[ds2] selection`).
const DEFAULT_HOLDOUT: [(&str, u64, u32); 3] = [
    ("s2/dev", 1, 160),
    ("s2/eval/dev", 1, 1_024),
    ("s2/eval/test", 1, 1_024),
];
/// The target files whose bytes join the lists' in the header's hash.
const TARGET_FILES: [&str; 2] = ["synth.toml", "sets.toml"];

fn skip(code: &'static str, detail: impl Display) -> Skip {
    Skip {
        code,
        detail: detail.to_string(),
    }
}

fn dirs(args: &[String]) -> (PathBuf, PathBuf) {
    (
        opt(args, "--gr3").map_or_else(|| workspace().join("content/gr3"), PathBuf::from),
        opt(args, "--s2b").map_or_else(default_s2b, PathBuf::from),
    )
}

/// Each file screened against, with its SHA-256.
type FileHashes = Vec<(String, String)>;

/// The SHA-256 of the four lists, then the two target files (the header's `exclusions_sha256`), and each file's.
fn screened_sha256(gr3: &Path, s2b: &Path) -> Result<([u8; 32], FileHashes), String> {
    let mut all = Sha256::new();
    let mut each = Vec::new();
    let files: Vec<(&Path, &str)> = LISTS
        .iter()
        .map(|n| (gr3, *n))
        .chain([
            (s2b, S2B_LIST),
            (gr3, TARGET_FILES[0]),
            (s2b, TARGET_FILES[1]),
        ])
        .collect();
    for (dir, name) in files {
        let f = dir.join(name);
        let bytes = fs::read(&f).map_err(|e| format!("cannot read {}: {e}", f.display()))?;
        all.update(&bytes);
        // The folder's own name and the file's (`gr3/synth.toml`), never the full path: the manifest travels with
        // the bank.
        let shown = Path::new(dir.file_name().unwrap_or_default()).join(name);
        each.push((shown.display().to_string(), hex(&Sha256::digest(&bytes))));
    }
    Ok((all.finalize().into(), each))
}

// ---------------------------------------------------------------------------------------------------------------
// Rendering at one note
// ---------------------------------------------------------------------------------------------------------------

/// One note at `key`: velocity 100, held 1 s, a 2 s render.
fn one_note(key: u8) -> [PhraseNote; 1] {
    [PhraseNote {
        key,
        velocity: VELOCITY,
        start_ms: 0,
        hold_ms: HOLD_MS,
    }]
}

/// A render at one note, read as the bank reads it.
struct Heard {
    mid: Vec<f32>,
    embedding: Embedding,
    reference: f64,
    pitch_cents: i16,
}

fn feature_cfg() -> FeatureCfg {
    FeatureCfg {
        sample_rate: f64::from(SAMPLE_RATE),
        ..FeatureCfg::default()
    }
}

fn render_mid(patch: &Patch, perf: &Performance) -> Result<Vec<f32>, Skip> {
    render(patch, perf, &RenderSpec::new(SAMPLE_RATE, RENDER_SEED))
        .map(|o| o.mid())
        .map_err(|e| skip("render", e))
}

/// `patch` played as `perf` (one note at `key`), embedded at its measured pitch (format 1's reading); `None` when
/// it is silent.
fn heard(patch: &Patch, perf: &Performance, key: u8) -> Result<Option<Heard>, Skip> {
    let mid = render_mid(patch, perf)?;
    let cfg = feature_cfg();
    let features = FeatureExtractor::new(cfg).extract(&mid);
    if features.silent {
        return Ok(None);
    }
    let desc = Describer::new(f64::from(SAMPLE_RATE))
        .describe_some(&mid, enth_solver::note_timing(perf), Want::CORE)
        .ok();
    let reference = reference_hz(desc.as_ref());
    let embedding = embed(
        &features,
        &cfg,
        0.0,
        reference,
        f64::from(SAMPLE_RATE) / 2.0,
    );
    Ok(Some(Heard {
        mid,
        embedding,
        reference,
        pitch_cents: pitch_cents(desc.as_ref(), key),
    }))
}

/// The model's own input (feature set 1's log-mel) of a render, for the audibility rule's second reading.
fn model_mel(mid: &[f32]) -> Option<Vec<f32>> {
    let intake = Intake::new(mid, 1, SAMPLE_RATE).ok()?;
    ModelInput::from_intake(&intake).ok().map(|m| m.mel)
}

// ---------------------------------------------------------------------------------------------------------------
// The context: the sampler, the lists, the references, the held-out runs
// ---------------------------------------------------------------------------------------------------------------

/// A held-out run as asked for, and what it held.
#[derive(Clone, Debug, Serialize)]
struct HeldRun {
    stream: String,
    run_seed: u64,
    count: u32,
    kept: usize,
}

/// A held-out run's kept sample: its index, label and mask, its render at its first key, its patch and that key.
struct HeldSample {
    i: u64,
    label: Vec<f32>,
    mask: Vec<f32>,
    render: Option<Gr3Render>,
    patch: Patch,
    key: u8,
}

/// Everything a candidate is judged by.
struct Ctx {
    /// The bank stream's pipeline: the sampler, the four lists, `ds2`'s label references.
    p: Pipeline,
    template: Template,
    /// The embedding-space references: every target with a patch, and the held-out samples.
    renders: Vec<Gr3Render>,
    /// The held-out samples' labels.
    held: NearIndex,
    /// The held-out samples' canonical patches and first keys, by name (the tests build entries on them).
    #[cfg_attr(not(test), expect(dead_code, reason = "read by the tests only"))]
    held_patches: Vec<(String, Patch, u8)>,
    held_runs: Vec<HeldRun>,
    /// Target files named but not written.
    missing: Vec<String>,
}

fn parse_holdout(s: &str) -> Result<HeldOut, String> {
    let mut it = s.split(':');
    let (Some(stream), Some(seed), Some(count), None) =
        (it.next(), it.next(), it.next(), it.next())
    else {
        return Err(format!("--holdout: '{s}' is not STREAM:SEED:COUNT"));
    };
    Ok(HeldOut {
        stream: stream.to_owned(),
        run_seed: seed
            .parse()
            .map_err(|_| format!("--holdout: bad seed in '{s}'"))?,
        count: count
            .parse()
            .map_err(|_| format!("--holdout: bad count in '{s}'"))?,
    })
}

fn holdouts(args: &[String]) -> Result<Vec<HeldOut>, String> {
    let given: Vec<&String> = args
        .iter()
        .enumerate()
        .filter(|(_, a)| *a == "--holdout")
        .filter_map(|(i, _)| args.get(i + 1))
        .collect();
    if given.is_empty() {
        return Ok(DEFAULT_HOLDOUT
            .iter()
            .map(|&(stream, run_seed, count)| HeldOut {
                stream: stream.to_owned(),
                run_seed,
                count,
            })
            .collect());
    }
    given
        .iter()
        .filter(|s| s.as_str() != "none")
        .map(|s| parse_holdout(s))
        .collect()
}

/// The embedding-space references with a patch: every listed generator code at its phrase's first key, every patch
/// file of the two target files at its performance's key (the anchors included: a bank entry stays away from every
/// evaluation target).
fn target_renders(
    p: &Pipeline,
    gr3: &Path,
    s2b: &Path,
    pool: &rayon::ThreadPool,
) -> Result<(Vec<Gr3Render>, Vec<String>), String> {
    let mut jobs: Vec<(String, Patch, u8)> = p
        .refs
        .generator
        .iter()
        .map(|g| {
            let key = g.generated.phrase().notes.first().map_or(48, |n| n.key);
            (g.code.clone(), g.generated.patch.clone(), key)
        })
        .collect();
    let mut missing = Vec::new();
    for list in [gr3.join("synth.toml"), s2b.join("sets.toml")] {
        let text = fs::read_to_string(&list)
            .map_err(|e| format!("cannot read {}: {e}", list.display()))?;
        for t in parse_targets(&text) {
            let (Some(f), Some(perf)) = (t.file, t.perf) else {
                if matches!(t.kind.as_str(), "preset" | "owner-g1") {
                    missing.push(t.id);
                }
                continue;
            };
            match fs::read_to_string(gr3.join("../..").join(&f)) {
                Ok(body) => {
                    let patch = file::load(&body)
                        .map_err(|e| format!("{f} does not load: {e}"))?
                        .patch;
                    jobs.push((format!("{}:{f}", t.id), patch, perf.0));
                }
                Err(_) => missing.push(t.id),
            }
        }
    }
    let renders = pool.install(|| {
        jobs.par_iter()
            .map(|(name, patch, key)| {
                let notes = one_note(*key);
                let perf = PhraseView {
                    notes: &notes,
                    length_ms: LENGTH_MS,
                }
                .performance();
                Ok(heard(patch, &perf, *key)
                    .map_err(|s| format!("{name}: {s}"))?
                    .map(|h| Gr3Render {
                        name: name.clone(),
                        embedding: h.embedding,
                    }))
            })
            .collect::<Result<Vec<Option<Gr3Render>>, String>>()
    })?;
    Ok((renders.into_iter().flatten().collect(), missing))
}

impl Ctx {
    /// The context of a bank on `stream` at `seed`, held away from `holdout`.
    fn new(
        args: &[String],
        stream: &str,
        seed: u64,
        weights: Weights,
        holdout: &[HeldOut],
        pool: &rayon::ThreadPool,
    ) -> Result<Ctx, String> {
        let (gr3, s2b) = dirs(args);
        if !stream.starts_with(STREAM_PREFIX) || stream.starts_with("s2/eval/") {
            return Err(format!(
                "a bank draws its own {STREAM_PREFIX}... stream, never an evaluation stream: '{stream}'"
            ));
        }
        if holdout.iter().any(|h| h.stream == stream) {
            return Err(format!("the bank cannot hold out its own stream {stream}"));
        }
        let p = pipeline_for(pool, stream, seed, (&gr3, &s2b), weights, true, false)?;
        let layout = p.sampler.layout().clone();
        let (mut renders, missing) = target_renders(&p, &gr3, &s2b, pool)?;
        let mut held = NearIndex::with_scale(&layout, NEAR_RADIUS, jnd::build(&layout).0);
        let mut held_runs = Vec::new();
        let mut held_patches = Vec::new();
        for h in holdout {
            let hp = pipeline_for(
                pool,
                &h.stream,
                h.run_seed,
                (&gr3, &s2b),
                weights,
                true,
                h.stream.starts_with("s2/eval/"),
            )?;
            let kept: Vec<HeldSample> = pool.install(|| {
                (0..u64::from(h.count))
                    .into_par_iter()
                    .filter_map(|i| {
                        let o = hp.sample(i);
                        let key = o.draw.as_ref()?.notes.first()?.key;
                        let s = o.result.ok()?;
                        let notes = one_note(key);
                        let perf = PhraseView {
                            notes: &notes,
                            length_ms: LENGTH_MS,
                        }
                        .performance();
                        let render =
                            heard(&s.canonical, &perf, key)
                                .ok()
                                .flatten()
                                .map(|x| Gr3Render {
                                    name: format!("{}:{}#{i}", h.stream, h.run_seed),
                                    embedding: x.embedding,
                                });
                        Some(HeldSample {
                            i,
                            label: s.labelled.label,
                            mask: s.labelled.mask,
                            render,
                            patch: s.canonical,
                            key,
                        })
                    })
                    .collect()
            });
            for HeldSample {
                i,
                label,
                mask,
                render,
                patch,
                key,
            } in &kept
            {
                let name = format!("{}:{}#{i}", h.stream, h.run_seed);
                held.add(name.clone(), label, mask);
                held_patches.push((name, patch.clone(), *key));
                renders.extend(render.iter().map(|r| Gr3Render {
                    name: r.name.clone(),
                    embedding: r.embedding,
                }));
            }
            held_runs.push(HeldRun {
                stream: h.stream.clone(),
                run_seed: h.run_seed,
                count: h.count,
                kept: kept.len(),
            });
        }
        Ok(Ctx {
            p,
            template: Template::v2(),
            renders,
            held,
            held_patches,
            held_runs,
            missing,
        })
    }
}

// ---------------------------------------------------------------------------------------------------------------
// One entry
// ---------------------------------------------------------------------------------------------------------------

/// A candidate that became an entry, with the modules the audibility rule switched off.
struct Made {
    entry: Entry,
    pruned: Vec<&'static str>,
    source: Source,
}

/// The entry candidate `i` of `stream` at `seed` makes (see the module docs, steps 3–7), or why it makes none.
fn make(ctx: &Ctx, stream: &str, seed: u64, i: u64) -> Result<Made, Skip> {
    let d = ctx
        .p
        .sampler
        .draw(stream, seed, i)
        .map_err(|e| skip(e.code(), e))?;
    ctx.p.screen(&d)?;
    let note = d.notes.first().map_or(nearest::REF_NOTE, |n| n.key);
    let b = entry_of(ctx, &d.patch, note, i, d.stratum())?;
    screen_entry(ctx, &b.patch, &b.entry, &b.mid)?;
    Ok(Made {
        entry: b.entry,
        pruned: b.pruned,
        source: d.source,
    })
}

/// An entry, the modules the audibility rule switched off, its patch and its render.
struct Built {
    entry: Entry,
    pruned: Vec<&'static str>,
    patch: Patch,
    mid: Vec<f32>,
}

/// The entry `patch` makes at `note` under key `index` (steps 4–6): canonicalised under the note, rendered, what is
/// not heard switched off, its difference from template 1, its signature, embedding and pitch offset. No screen.
fn entry_of(ctx: &Ctx, drawn: &Patch, note: u8, index: u64, stratum: u8) -> Result<Built, Skip> {
    let layout = ctx.p.sampler.layout();
    let notes = one_note(note);
    let view = PhraseView {
        notes: &notes,
        length_ms: LENGTH_MS,
    };
    let perf = view.performance();
    let mut patch = drawn.clone();
    layout
        .canonicalise(&mut patch, view)
        .map_err(|e| skip("canonicalise", e))?;
    let full = heard(&patch, &perf, note)?.ok_or_else(|| skip("silent", "below the gate"))?;

    // Keep what is heard: each switch that is on, off in turn against the full render.
    let mut pruned = Vec::new();
    let mut full_mel: Option<Option<Vec<f32>>> = None;
    for id in SWITCHES {
        let mid = ModuleId::new(id).map_err(|e| skip("prune", e))?;
        if !patch.find(&mid).is_some_and(|(_, m)| m.enabled) {
            continue;
        }
        let mut off = patch.clone();
        apply(
            &mut off,
            Op::SetEnabled {
                id: mid,
                enabled: false,
            },
        )
        .map_err(|e| skip("prune", e))?;
        let off_mid = render_mid(&off, &perf)?;
        let pooled = embed_at(&off_mid, SAMPLE_RATE, full.reference)
            .and_then(|e| full.embedding.distance(&e));
        if !pooled.is_some_and(|x| x < INAUDIBLE_NEPERS) {
            continue;
        }
        let mel = full_mel.get_or_insert_with(|| model_mel(&full.mid));
        let model = mel
            .as_deref()
            .and_then(|m| model_distance(m, &off_mid, SAMPLE_RATE));
        if model.is_some_and(|x| x < INAUDIBLE_NEPERS) {
            patch = off;
            pruned.push(id);
        }
    }
    if !pruned.is_empty() {
        layout
            .canonicalise(&mut patch, view)
            .map_err(|e| skip("canonicalise", e))?;
    }
    let delta = ctx.template.delta(&patch).map_err(|e| skip("delta", e))?;
    let rebuilt = ctx.template.rebuild(&delta).map_err(|e| skip("delta", e))?;
    let h = if pruned.is_empty() {
        full
    } else {
        heard(&rebuilt, &perf, note)?.ok_or_else(|| skip("silent", "once pruned"))?
    };
    let entry = Entry {
        index,
        stratum,
        note,
        pitch_cents: h.pitch_cents,
        signature: Signature::of(&rebuilt),
        embedding: h.embedding,
        delta,
    };
    Ok(Built {
        entry,
        pruned,
        patch: rebuilt,
        mid: h.mid,
    })
}

/// The screens an entry must pass (step 7, and the assertion's): the near render, then its label against the
/// references and the held-out samples.
fn screen_entry(ctx: &Ctx, patch: &Patch, e: &Entry, mid: &[f32]) -> Result<(), Skip> {
    if let Some((name, d)) = near_render(&e.embedding, &ctx.renders) {
        return Err(skip("near_render", format!("{name} within {d:.3} nepers")));
    }
    let notes = one_note(e.note);
    let audio = Audio {
        interleaved: mid,
        channels: 1,
        rate: SAMPLE_RATE,
    };
    let lufs = loudness::integrated_lufs(mid, SAMPLE_RATE).unwrap_or(f64::NEG_INFINITY);
    let l = label_audio(
        ctx.p.sampler.layout(),
        patch,
        &notes,
        LENGTH_MS,
        &audio,
        lufs,
        0.0,
    )?;
    if let Some((id, d)) = ctx.p.refs.near.near(&l.label, &l.mask) {
        return Err(skip("near_target", format!("{id} within {d:.2} steps")));
    }
    if let Some((id, d)) = ctx.held.near(&l.label, &l.mask) {
        return Err(skip("near_holdout", format!("{id} within {d:.2} steps")));
    }
    Ok(())
}

/// The bytes that make two entries the same patch at the same note.
fn identity(e: &Entry) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update([e.note]);
    h.update(e.delta.enabled.to_le_bytes());
    for (s, v) in &e.delta.values {
        h.update(s.to_le_bytes());
        h.update(v.to_bits().to_le_bytes());
    }
    for r in &e.delta.routes {
        h.update([r.src]);
        h.update(r.dst.to_le_bytes());
        h.update(r.depth.to_bits().to_le_bytes());
    }
    h.finalize().into()
}

// ---------------------------------------------------------------------------------------------------------------
// Build
// ---------------------------------------------------------------------------------------------------------------

#[derive(Serialize)]
struct Manifest {
    schema: &'static str,
    file: String,
    sha256: String,
    bytes: usize,
    entries: usize,
    mean_entry_bytes: f64,
    format: u16,
    embedding: &'static str,
    ds2: u16,
    stream: String,
    run_seed: u64,
    weights: String,
    template_sha256: String,
    layout_sha256: String,
    reference: serde_json::Value,
    holdout: Vec<HeldRun>,
    candidates_tried: u64,
    skipped: BTreeMap<&'static str, usize>,
    pruned: BTreeMap<&'static str, usize>,
    entries_by_source: BTreeMap<&'static str, usize>,
    entries_by_register: BTreeMap<&'static str, usize>,
    switches_on: BTreeMap<&'static str, usize>,
    route_bits: BTreeMap<&'static str, usize>,
    signatures: usize,
    signatures_top: Vec<(String, usize)>,
    references: serde_json::Value,
    near_render_nepers: f64,
    near_radius_steps: f32,
    screened: serde_json::Value,
    asserted: Vec<&'static str>,
    threads: usize,
    build_seconds: f64,
    assert_seconds: f64,
}

/// What [`assert_bank`] checks, for the manifest.
const ASSERTED: [&str; 8] = [
    "every entry's key (stream, run seed, index) draws again and passes ds2's screen: the four lists and rule 3",
    "every entry's patch rebuilds on template 1 (whose SHA-256 the header pins) and has its stored signature",
    "every entry renders at its note to its stored embedding and pitch offset, byte for byte",
    "no entry's embedding is within near_render_nepers of a target's render (GR3's and S2b's codes and patch files, anchors included) or a held-out sample's",
    "no entry's layout-2 label is within one step of a reference's (ds2's: listed codes, GR3's test presets, sets.toml's patch targets) or a held-out sample's",
    "no two entries are the same patch at the same note",
    "the stream is the bank's own: an s2/ stream, not listed, not an evaluation stream, not held out",
    "the header's list-and-target hash, template hash and layout hash are this build's",
];

fn signature_counts(bank: &Bank) -> BTreeMap<u32, usize> {
    let mut m = BTreeMap::new();
    for e in bank.entries() {
        *m.entry(e.signature.0).or_default() += 1;
    }
    m
}

/// The first `entries` entries of a stream, and what was skipped.
struct Filled {
    kept: Vec<Entry>,
    skipped: BTreeMap<&'static str, usize>,
    pruned: BTreeMap<&'static str, usize>,
    by_source: BTreeMap<&'static str, usize>,
    /// Candidates tried.
    next: u64,
}

/// Candidates `0, 1, 2, ...` of `stream` at `seed`, in batches on `pool`, results taken in candidate order until
/// `entries` are kept: the same entries for any thread count. `progress(kept, tried)` after each batch.
fn fill(
    ctx: &Ctx,
    stream: &str,
    seed: u64,
    entries: usize,
    pool: &rayon::ThreadPool,
    progress: impl Fn(usize, u64),
) -> Filled {
    let mut f = Filled {
        kept: Vec::with_capacity(entries),
        skipped: BTreeMap::new(),
        pruned: BTreeMap::new(),
        by_source: BTreeMap::new(),
        next: 0,
    };
    let mut seen: BTreeSet<[u8; 32]> = BTreeSet::new();
    while f.kept.len() < entries {
        // The batch size changes only how many extra candidates the last batch makes.
        let need = entries - f.kept.len();
        let chunk = CHUNK.min(need + need / 4 + 8) as u64;
        let ids: Vec<u64> = (f.next..f.next + chunk).collect();
        f.next += chunk;
        let made: Vec<Result<Made, Skip>> = pool.install(|| {
            ids.par_iter()
                .map(|&i| make(ctx, stream, seed, i))
                .collect()
        });
        for m in made {
            match m {
                Ok(m) if f.kept.len() < entries => {
                    if seen.insert(identity(&m.entry)) {
                        for id in &m.pruned {
                            *f.pruned.entry(id).or_default() += 1;
                        }
                        *f.by_source.entry(m.source.name()).or_default() += 1;
                        f.kept.push(m.entry);
                    } else {
                        *f.skipped.entry("duplicate").or_default() += 1;
                    }
                }
                Ok(_) => {}
                Err(s) => *f.skipped.entry(s.code).or_default() += 1,
            }
        }
        progress(f.kept.len(), f.next);
    }
    f
}

/// The header of a bank drawn from `stream` at `seed` with `weights`, held away from `holdout`, screened against
/// lists and targets hashing to `screened`.
fn header_of(
    ctx: &Ctx,
    stream: &str,
    seed: u64,
    weights: Weights,
    holdout: &[HeldOut],
    screened: [u8; 32],
) -> Header {
    let layout = ctx.p.sampler.layout();
    let notes = one_note(nearest::REF_NOTE);
    let reference = PhraseView {
        notes: &notes,
        length_ms: LENGTH_MS,
    }
    .performance();
    Header {
        ds2: DS2_VERSION,
        template: 1,
        layout: layout.id(),
        embedding: EMBEDDING_VERSION,
        velocity: reference.notes.first().map_or(0.0, |n| n.velocity),
        hold_s: HOLD_MS as f32 / 1000.0,
        duration_s: LENGTH_MS as f32 / 1000.0,
        sample_rate: SAMPLE_RATE,
        render_seed: RENDER_SEED,
        stream: stream.to_owned(),
        run_seed: seed,
        weights: [
            weights.sources[0] as u16,
            weights.sources[1] as u16,
            weights.sources[2] as u16,
            weights.bass as u16,
        ],
        holdout: holdout.to_vec(),
        template_sha256: ctx.template.sha256(),
        layout_sha256: layout.sha256(),
        exclusions_sha256: screened,
    }
}

/// `bank --format 2`.
pub fn build(args: &[String]) -> Result<(), String> {
    let entries: usize = num(args, "--entries", DEFAULT_ENTRIES)?;
    let threads: usize = num(args, "--threads", 3)?;
    let seed: u64 = num(args, "--seed", 1)?;
    let stream = opt(args, "--stream").unwrap_or(STREAM).to_owned();
    let weights = Weights::parse(opt(args, "--sources"), opt(args, "--bass"))?;
    let holdout = holdouts(args)?;
    let out = opt(args, "--out").map_or_else(
        || {
            std::env::var_os("CARGO_TARGET_DIR")
                .map_or_else(|| workspace().join("target"), PathBuf::from)
                .join("bank/enth-bank-v2.bin")
        },
        PathBuf::from,
    );
    if entries == 0 || entries > u32::MAX as usize {
        return Err("--entries must be 1 to 4294967295".to_owned());
    }
    if stream.len() > nv2::STREAM_BYTES
        || holdout.iter().any(|h| h.stream.len() > nv2::STREAM_BYTES)
    {
        return Err(format!(
            "stream keys are at most {} bytes",
            nv2::STREAM_BYTES
        ));
    }
    let t0 = Instant::now();
    let (gr3, s2b) = dirs(args);
    let (screened, files) = screened_sha256(&gr3, &s2b)?;
    let pool = pool(threads)?;
    let ctx = Ctx::new(args, &stream, seed, weights, &holdout, &pool)?;
    eprintln!(
        "bank v2: {entries} entries, {threads} threads, {} label references, {} held-out samples, {} renders to stay away from ({:.0} s)",
        ctx.p.refs.summary.labelled,
        ctx.held.len(),
        ctx.renders.len(),
        t0.elapsed().as_secs_f64()
    );

    let Filled {
        kept,
        skipped,
        pruned,
        by_source,
        next,
    } = fill(&ctx, &stream, seed, entries, &pool, |n, next| {
        eprintln!(
            "bank v2: {n} / {entries} after {next} candidates ({:.0} s)",
            t0.elapsed().as_secs_f64()
        );
    });
    let layout = ctx.p.sampler.layout();
    let bank = Bank::new(
        header_of(&ctx, &stream, seed, weights, &holdout, screened),
        kept,
    );
    let build_seconds = t0.elapsed().as_secs_f64();
    let t1 = Instant::now();
    assert_bank(&bank, &ctx, screened, &pool)?;
    let assert_seconds = t1.elapsed().as_secs_f64();
    let bytes = bank.to_bytes();
    if let Some(dir) = out.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    fs::write(&out, &bytes).map_err(|e| format!("cannot write {}: {e}", out.display()))?;

    let counts = signature_counts(&bank);
    let mut top: Vec<(String, usize)> = counts
        .iter()
        .map(|(s, n)| (Signature(*s).to_string(), *n))
        .collect();
    top.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    top.truncate(30);
    let mut switches_on = BTreeMap::new();
    let mut route_bits = BTreeMap::new();
    let mut by_register = BTreeMap::new();
    for e in bank.entries() {
        for m in e.signature.modules() {
            *switches_on.entry(m).or_default() += 1;
        }
        for (bit, name) in [
            (Signature::PM, "pm"),
            (Signature::AM, "am"),
            (Signature::LFO, "lfo"),
            (Signature::MSEG, "mseg"),
            (Signature::ENV, "env"),
        ] {
            if e.signature.0 & bit != 0 {
                *route_bits.entry(name).or_default() += 1;
            }
        }
        *by_register
            .entry(if e.stratum % 2 == 0 { "bass" } else { "above" })
            .or_default() += 1;
    }
    let manifest = Manifest {
        schema: "enth.bank-manifest/2",
        file: out
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
        sha256: hex(&Sha256::digest(&bytes)),
        bytes: bytes.len(),
        entries: bank.len(),
        mean_entry_bytes: (bytes.len() - nv2::HEADER_LEN - holdout.len() * nv2::HELD_OUT_LEN)
            as f64
            / bank.len().max(1) as f64,
        format: nv2::FORMAT,
        embedding: EMBEDDING_ID,
        ds2: DS2_VERSION,
        stream: stream.clone(),
        run_seed: seed,
        weights: weights.key(),
        template_sha256: hex(&ctx.template.sha256()),
        layout_sha256: hex(&layout.sha256()),
        reference: json!({
            "note": "each entry's draw's first key",
            "velocity_midi": VELOCITY,
            "hold_ms": HOLD_MS,
            "length_ms": LENGTH_MS,
            "sample_rate": SAMPLE_RATE,
            "render_seed": RENDER_SEED,
        }),
        holdout: ctx.held_runs.clone(),
        candidates_tried: next,
        skipped,
        pruned,
        entries_by_source: by_source,
        entries_by_register: by_register,
        switches_on,
        route_bits,
        signatures: counts.len(),
        signatures_top: top,
        references: json!({
            "label_references": ctx.p.refs.summary.labelled,
            "generator_targets": ctx.p.refs.summary.generator_targets,
            "renders": ctx.renders.len(),
            "held_out_labels": ctx.held.len(),
            "files_not_written": ctx.missing,
        }),
        near_render_nepers: NEAR_RENDER_NEPERS,
        near_radius_steps: NEAR_RADIUS,
        screened: json!({
            "sha256": hex(&screened),
            "files": files.iter().map(|(f, h)| json!({"file": f, "sha256": h})).collect::<Vec<_>>(),
            "list_entries": ctx.p.ex.counts,
        }),
        asserted: ASSERTED.to_vec(),
        threads,
        build_seconds,
        assert_seconds,
    };
    let text = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())? + "\n";
    let mpath = out.with_extension("json");
    fs::write(&mpath, text).map_err(|e| format!("cannot write {}: {e}", mpath.display()))?;
    println!(
        "{} ({} entries, {} signatures, {} bytes, sha256 {}) and {} in {:.1} s (+{:.1} s asserting)",
        out.display(),
        bank.len(),
        counts.len(),
        bytes.len(),
        manifest.sha256,
        mpath.display(),
        build_seconds,
        assert_seconds
    );
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// Assert and check
// ---------------------------------------------------------------------------------------------------------------

/// The independent pass over a finished bank (see [`ASSERTED`]). Fails on the first violation, naming the entry.
fn assert_bank(
    bank: &Bank,
    ctx: &Ctx,
    screened: [u8; 32],
    pool: &rayon::ThreadPool,
) -> Result<(), String> {
    let h = bank.header();
    let layout = ctx.p.sampler.layout();
    if h.exclusions_sha256 != screened {
        return Err(format!(
            "the bank was screened against other lists or targets ({}; these are {}): rebuild it",
            hex(&h.exclusions_sha256),
            hex(&screened)
        ));
    }
    if h.template_sha256 != ctx.template.sha256() || h.layout_sha256 != layout.sha256() {
        return Err("the bank's template or layout is not this build's: rebuild it".to_owned());
    }
    if let Some(hit) = ctx.p.ex.stream(&h.stream) {
        return Err(format!("the bank's stream is listed: {hit}"));
    }
    if !h.stream.starts_with(STREAM_PREFIX)
        || h.stream.starts_with("s2/eval/")
        || h.holdout.iter().any(|x| x.stream == h.stream)
    {
        return Err(format!("{} is not a bank stream", h.stream));
    }
    let entries = bank.entries();
    if entries.windows(2).any(|w| w[0].index >= w[1].index) {
        return Err("entries are not in candidate order".to_owned());
    }
    let results: Vec<Result<[u8; 32], String>> = pool.install(|| {
        (0..bank.len())
            .into_par_iter()
            .map(|i| {
                let e = &entries[i];
                let at = |why: String| format!("entry {i} (candidate {}): {why}", e.index);
                let d = ctx
                    .p
                    .sampler
                    .draw(&h.stream, h.run_seed, e.index)
                    .map_err(|err| at(err.to_string()))?;
                ctx.p.screen(&d).map_err(|s| at(s.to_string()))?;
                if d.notes.first().map(|n| n.key) != Some(e.note) || d.stratum() != e.stratum {
                    return Err(at("its draw has another note or stratum".to_owned()));
                }
                let patch = bank.entry_patch(i).map_err(|err| at(err.to_string()))?;
                if Signature::of(&patch) != e.signature {
                    return Err(at(format!(
                        "signature {} stored, {} rebuilt",
                        e.signature,
                        Signature::of(&patch)
                    )));
                }
                let notes = one_note(e.note);
                let perf = PhraseView {
                    notes: &notes,
                    length_ms: LENGTH_MS,
                }
                .performance();
                let x = heard(&patch, &perf, e.note)
                    .map_err(|s| at(s.to_string()))?
                    .ok_or_else(|| at("silent".to_owned()))?;
                if x.embedding != e.embedding || x.pitch_cents != e.pitch_cents {
                    return Err(at("its render gives another embedding or pitch".to_owned()));
                }
                screen_entry(ctx, &patch, e, &x.mid).map_err(|s| at(s.to_string()))?;
                Ok(identity(e))
            })
            .collect()
    });
    let mut seen = BTreeSet::new();
    for (i, r) in results.into_iter().enumerate() {
        if !seen.insert(r?) {
            return Err(format!(
                "entry {i}: the same patch at the same note as an earlier entry"
            ));
        }
    }
    Ok(())
}

/// `bank check PATH` for a format-2 file: the assertions again, on today's lists and targets; with `--remake`,
/// every entry made again from its key, compared field for field.
pub fn check(path: &str, bytes: &[u8], args: &[String]) -> Result<(), String> {
    let bank = Bank::parse(bytes).map_err(|e| format!("{path}: {e}"))?;
    let threads: usize = num(args, "--threads", 3)?;
    let (gr3, s2b) = dirs(args);
    let (screened, _) = screened_sha256(&gr3, &s2b)?;
    if bank.header().exclusions_sha256 != screened {
        return Err(format!(
            "{path} was screened against other lists or targets ({}; these are {}): rebuild it",
            hex(&bank.header().exclusions_sha256),
            hex(&screened)
        ));
    }
    let h = bank.header();
    let weights = Weights {
        sources: [
            u32::from(h.weights[0]),
            u32::from(h.weights[1]),
            u32::from(h.weights[2]),
        ],
        bass: u32::from(h.weights[3]),
    };
    let pool = pool(threads)?;
    let ctx = Ctx::new(args, &h.stream, h.run_seed, weights, &h.holdout, &pool)?;
    assert_bank(&bank, &ctx, screened, &pool)?;
    if args.iter().any(|a| a == "--remake") {
        let bad: Vec<String> = pool.install(|| {
            bank.entries()
                .par_iter()
                .enumerate()
                .filter_map(|(i, e)| match make(&ctx, &h.stream, h.run_seed, e.index) {
                    Ok(m) if m.entry == *e => None,
                    Ok(_) => Some(format!("entry {i}: made again, it differs")),
                    Err(s) => Some(format!("entry {i}: made again, it is skipped: {s}")),
                })
                .collect()
        });
        if let Some(first) = bad.first() {
            return Err(format!(
                "{} entries do not remake; the first: {first}",
                bad.len()
            ));
        }
    }
    println!(
        "{path}: format 2, {} entries, {} signatures, sha256 {}, every assertion holds{}",
        bank.len(),
        signature_counts(&bank).len(),
        hex(&Sha256::digest(bytes)),
        if args.iter().any(|a| a == "--remake") {
            ", every entry remakes"
        } else {
            ""
        }
    );
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// Probe
// ---------------------------------------------------------------------------------------------------------------

/// `sound/1` and metric v1 prepared on one target, played as one note.
struct Judge {
    sound: SoundPrepared,
    metric: MetricTarget,
}

impl Judge {
    fn new(target: &Patch, phrase: &'static Phrase, upload: &[f32]) -> Result<Judge, String> {
        let start = random::start(0).map_err(|e| e.to_string())?;
        let randomized = moved_params(target, phrase);
        let challenge = Challenge::new(
            ChallengeTarget::Patch(InlinePatch::new(target.clone())),
            Start::Template { template: 0 },
            PhraseId(1),
            ScoringSpec::recreate(0),
        );
        let ctx = TargetContext {
            challenge: &challenge,
            target,
            start: &start,
            phrase,
            randomized: &randomized,
        };
        let sound = SoundV1.prepare(&ctx).map_err(|e| format!("sound/1: {e}"))?;
        let metric = MetricTarget::from_audio(
            upload,
            &phrase.performance(),
            &RenderSpec::new(SCORING_SAMPLE_RATE, SCORING_SEED),
        );
        Ok(Judge { sound, metric })
    }
}

/// What one start scored: `sound/1`'s JND and percent, and metric v1's distance.
#[derive(Clone, Copy, Debug, Serialize)]
struct Scored {
    jnd: f64,
    percent: f64,
    metric: f64,
}

/// A start of the probe.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Template(usize),
    V2(usize),
    V1(usize),
}

fn templates() -> Result<Vec<(&'static str, Patch)>, String> {
    let load = |name: &'static str, text: &str| {
        file::load(text)
            .map(|l| (name, l.patch))
            .map_err(|e| format!("template {name}: {e}"))
    };
    Ok(vec![
        load(
            "fm_bass",
            include_str!("../../../../content/templates/s2a/fm_bass.patch.json"),
        )?,
        load(
            "growl",
            include_str!("../../../../content/templates/s2a/growl.patch.json"),
        )?,
        load(
            "reese",
            include_str!("../../../../content/templates/s2a/reese.patch.json"),
        )?,
        load(
            "wobble",
            include_str!("../../../../content/templates/s2a/wobble.patch.json"),
        )?,
        load(
            "init",
            include_str!("../../../../content/templates/init.patch.json"),
        )?,
        load(
            "pluck_1osc",
            include_str!("../../../../content/templates/pluck_1osc.patch.json"),
        )?,
        load(
            "pad_2osc",
            include_str!("../../../../content/templates/pad_2osc.patch.json"),
        )?,
        load(
            "bass_sub",
            include_str!("../../../../content/templates/bass_sub.patch.json"),
        )?,
    ])
}

/// A stratified arm: `per:mask`, the mask `all` or `modules`.
fn parse_stratify(s: &str) -> Result<Vec<(String, Stratify)>, String> {
    s.split(',')
        .map(|item| {
            let (per, mask) = item.split_once(':').unwrap_or((item, "all"));
            let per_signature: usize = per
                .parse()
                .map_err(|_| format!("--stratify: bad count in '{item}'"))?;
            let mask = match mask {
                "all" => Signature::ALL,
                "modules" => Signature::MODULES,
                "pm" => Signature::MODULES | Signature::PM | Signature::AM,
                _ => return Err(format!("--stratify: mask '{mask}' is all, modules or pm")),
            };
            Ok((
                format!("stratified 16, {per_signature} per signature ({item})"),
                Stratify {
                    per_signature,
                    mask,
                },
            ))
        })
        .collect()
}

/// One probe target's rows.
#[derive(Serialize)]
struct Row {
    index: u64,
    source: &'static str,
    register: &'static str,
    key: u8,
    signature: String,
    arms: Vec<ArmRow>,
    /// Signatures, and module sets, among every entry that shares enough bands with the query.
    available: usize,
    available_modules: usize,
}

/// One arm's reading on one target.
#[derive(Serialize)]
struct ArmRow {
    name: String,
    /// Its starts' best `sound/1` JND, best percent and best metric v1 (each the best by its own measure).
    best: Scored,
    /// Distinct signatures, and module sets (the switch bits), among its bank starts.
    signatures: usize,
    module_sets: usize,
    /// Whether one of its starts has the target's heard signature, or its module set.
    hit: bool,
    hit_modules: bool,
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    if v.is_empty() {
        f64::NAN
    } else if v.len() % 2 == 1 {
        v[v.len() / 2]
    } else {
        f64::midpoint(v[v.len() / 2 - 1], v[v.len() / 2])
    }
}

/// The exact two-sided sign test's p for `a` wins against `b`.
fn sign_p(a: usize, b: usize) -> f64 {
    let n = a + b;
    if n == 0 {
        return 1.0;
    }
    let k = a.min(b);
    let mut c = 1.0f64;
    let mut tail = 0.0f64;
    for i in 0..=k {
        if i > 0 {
            c = c * (n - i + 1) as f64 / i as f64;
        }
        tail += c;
    }
    (2.0 * tail / 2f64.powi(n as i32)).min(1.0)
}

/// `bank probe PATH` for a format-2 file (see docs/r3.md, "The S2a bank": the comparison of record).
pub fn probe(path: &str, bytes: &[u8], args: &[String]) -> Result<(), String> {
    let bank = Bank::parse(bytes).map_err(|e| format!("{path}: {e}"))?;
    let threads: usize = num(args, "--threads", 3)?;
    let k: usize = num(args, "--neighbours", 16)?;
    let spread: f64 = num(args, "--spread", 0.25)?;
    let stream = opt(args, "--stream").unwrap_or("s2/dev").to_owned();
    if stream.starts_with("s2/eval/") {
        return Err(
            "the probe never reads an evaluation stream (tuning happens on s2/dev)".to_owned(),
        );
    }
    let held = bank
        .header()
        .holdout
        .iter()
        .find(|h| h.stream == stream)
        .cloned()
        .ok_or_else(|| {
            format!("{path} does not hold out {stream}: its targets would not be held aside")
        })?;
    let want: usize = num(args, "--targets", usize::MAX)?;
    let arms_s = parse_stratify(
        opt(args, "--stratify").unwrap_or("1:all,2:all,4:all,1:modules,2:modules,4:modules,2:pm"),
    )?;
    let v1 = match opt(args, "--v1-bank") {
        Some(p) => Some(
            nearest::Bank::parse(&fs::read(p).map_err(|e| format!("cannot read {p}: {e}"))?)
                .map_err(|e| format!("{p}: {e}"))?,
        ),
        None => None,
    };
    let tpls = templates()?;
    let (gr3, s2b) = dirs(args);
    let pool = pool(threads)?;
    let h = bank.header();
    let weights = Weights {
        sources: [
            u32::from(h.weights[0]),
            u32::from(h.weights[1]),
            u32::from(h.weights[2]),
        ],
        bass: u32::from(h.weights[3]),
    };
    let p = pipeline_for(
        &pool,
        &held.stream,
        held.run_seed,
        (&gr3, &s2b),
        weights,
        true,
        false,
    )?;
    let t0 = Instant::now();
    let samples: Vec<(u64, crate::ds2::pipeline::Sample, u8)> = pool.install(|| {
        (0..u64::from(held.count))
            .into_par_iter()
            .filter_map(|i| {
                let o = p.sample(i);
                let key = o.draw.as_ref()?.notes.first()?.key;
                Some((i, o.result.ok()?, key))
            })
            .collect()
    });
    let samples: Vec<_> = samples.into_iter().take(want).collect();
    eprintln!(
        "probe: {} held-aside targets from {}:{} ({:.0} s)",
        samples.len(),
        held.stream,
        held.run_seed,
        t0.elapsed().as_secs_f64()
    );
    let rows: Vec<Result<Row, String>> = pool.install(|| {
        samples
            .par_iter()
            .map(|(index, s, key)| {
                probe_one(
                    &bank,
                    v1.as_ref(),
                    &tpls,
                    &arms_s,
                    (k, spread),
                    *index,
                    s,
                    *key,
                )
            })
            .collect()
    });
    let rows: Vec<Row> = rows.into_iter().collect::<Result<_, _>>()?;
    if let Some(j) = opt(args, "--json") {
        let text: String = rows
            .iter()
            .map(|r| serde_json::to_string(r).map(|l| l + "\n"))
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())?;
        fs::write(j, text).map_err(|e| format!("cannot write {j}: {e}"))?;
    }
    report(&rows, k);
    eprintln!("probe: done in {:.0} s", t0.elapsed().as_secs_f64());
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "one target's probe: the banks, the templates and the arms"
)]
fn probe_one(
    bank: &Bank,
    v1: Option<&nearest::Bank>,
    tpls: &[(&'static str, Patch)],
    arms_s: &[(String, Stratify)],
    (k, spread): (usize, f64),
    index: u64,
    s: &crate::ds2::pipeline::Sample,
    key: u8,
) -> Result<Row, String> {
    let at = |e: String| format!("target {index}: {e}");
    // The target: its canonical patch, one note at its first key, velocity 100 (the intake's), held 1.5 s of 3 s.
    let notes: &'static [PhraseNote] = Box::leak(Box::new([PhraseNote {
        key,
        velocity: 100,
        start_ms: 0,
        hold_ms: 1_500,
    }]));
    let phrase: &'static Phrase = Box::leak(Box::new(Phrase {
        notes,
        length_ms: 3_000,
    }));
    let perf = phrase.performance();
    let upload = render(
        &s.canonical,
        &perf,
        &RenderSpec::new(SCORING_SAMPLE_RATE, SCORING_SEED),
    )
    .map_err(|e| at(e.to_string()))?
    .mid();
    let target = enth_solver::create::Target {
        audio: upload.clone(),
        sample_rate: SCORING_SAMPLE_RATE,
        render_seed: SCORING_SEED,
        perf: enth_solver::create::TargetPerf {
            key,
            velocity: 100.0 / 127.0,
            on_s: 0.0,
            hold_s: 1.5,
            duration_s: 3.0,
            f0_hz: None,
        },
        bandwidth_hz: None,
        noise_floor_dbfs: None,
    };
    let analysis = target.analyse().map_err(|e| at(e.to_string()))?;
    let q = &analysis.embedding;
    let judge = Judge::new(&s.canonical, phrase, &upload).map_err(at)?;
    let mut worker = judge.metric.worker();

    // The target's heard structure, by the bank's own rule at its key.
    let heard_sig = {
        let n = one_note(key);
        let v = PhraseView {
            notes: &n,
            length_ms: LENGTH_MS,
        };
        let p = v.performance();
        let full = heard(&s.canonical, &p, key).map_err(|x| at(x.to_string()))?;
        let mut patch = s.canonical.clone();
        if let Some(full) = full {
            let mel = model_mel(&full.mid);
            for id in SWITCHES {
                let mid = ModuleId::new(id).map_err(|e| at(e.to_string()))?;
                if !patch.find(&mid).is_some_and(|(_, m)| m.enabled) {
                    continue;
                }
                let mut off = patch.clone();
                if apply(
                    &mut off,
                    Op::SetEnabled {
                        id: mid,
                        enabled: false,
                    },
                )
                .is_err()
                {
                    continue;
                }
                let Ok(off_mid) = render_mid(&off, &p) else {
                    continue;
                };
                let pooled = embed_at(&off_mid, SAMPLE_RATE, full.reference)
                    .and_then(|e| full.embedding.distance(&e));
                let model = mel
                    .as_deref()
                    .and_then(|m| model_distance(m, &off_mid, SAMPLE_RATE));
                if pooled.is_some_and(|x| x < INAUDIBLE_NEPERS)
                    && model.is_some_and(|x| x < INAUDIBLE_NEPERS)
                {
                    patch = off;
                }
            }
        }
        Signature::of(&patch)
    };

    // The arms, as lists of starts.
    let distance = bank.nearest(q, k, spread);
    let mut arms: Vec<(String, Vec<Key>)> = vec![
        (
            "the four S2a templates".to_owned(),
            (0..4).map(Key::Template).collect(),
        ),
        (
            "the four v1 templates".to_owned(),
            (4..8).map(Key::Template).collect(),
        ),
        (
            "all eight templates".to_owned(),
            (0..8).map(Key::Template).collect(),
        ),
        (
            "nearest neighbour".to_owned(),
            distance.iter().take(1).map(|n| Key::V2(n.index)).collect(),
        ),
        (
            format!("best of {k} by distance alone"),
            distance.iter().map(|n| Key::V2(n.index)).collect(),
        ),
    ];
    for (name, st) in arms_s {
        arms.push((
            name.replace("16", &k.to_string()),
            bank.stratified(q, k, spread, *st)
                .iter()
                .map(|n| Key::V2(n.index))
                .collect(),
        ));
    }
    arms.push((
        format!("{k} random entries"),
        (0..k as u64)
            .map(|j| Key::V2((derive(derive(0x5052_4F42, index), j) % bank.len() as u64) as usize))
            .collect(),
    ));
    if let Some(v1) = v1 {
        arms.push((
            format!("the v1 bank's {k} nearest"),
            v1.nearest(q, k, spread)
                .iter()
                .map(|n| Key::V1(n.index))
                .collect(),
        ));
    }
    let distinct = |mask: u32| {
        bank.entries()
            .iter()
            .filter(|e| q.distance(&e.embedding).is_some())
            .map(|e| e.signature.0 & mask)
            .collect::<BTreeSet<u32>>()
            .len()
    };
    let (available, available_modules) = (distinct(Signature::ALL), distinct(Signature::MODULES));

    // Score every start once.
    let mut scored: BTreeMap<Key, Option<(Scored, Option<Signature>)>> = BTreeMap::new();
    for (_, keys) in &arms {
        for key in keys {
            if scored.contains_key(key) {
                continue;
            }
            let (patch, sig) = match *key {
                Key::Template(i) => (Some(tpls[i].1.clone()), None),
                Key::V2(i) => (bank.patch(i).ok(), Some(bank.entries()[i].signature)),
                Key::V1(i) => (v1.and_then(|b| b.patch(i).ok()), None),
            };
            let value = patch.and_then(|patch| {
                let s1 = SoundV1.score(&judge.sound, &patch).ok()?;
                Some((
                    Scored {
                        jnd: s1.jnd,
                        percent: s1.percent,
                        metric: worker.distance(&patch),
                    },
                    sig,
                ))
            });
            scored.insert(*key, value);
        }
    }
    let row_arms = arms
        .iter()
        .map(|(name, keys)| {
            let got: Vec<&(Scored, Option<Signature>)> =
                keys.iter().filter_map(|k| scored[k].as_ref()).collect();
            let best = Scored {
                jnd: got.iter().map(|g| g.0.jnd).fold(f64::INFINITY, f64::min),
                percent: got.iter().map(|g| g.0.percent).fold(0.0, f64::max),
                metric: got.iter().map(|g| g.0.metric).fold(f64::INFINITY, f64::min),
            };
            let sigs: BTreeSet<u32> = got.iter().filter_map(|g| g.1.map(|s| s.0)).collect();
            let sets: BTreeSet<u32> = sigs.iter().map(|s| s & Signature::MODULES).collect();
            ArmRow {
                name: name.clone(),
                best,
                signatures: sigs.len(),
                module_sets: sets.len(),
                hit: sigs.contains(&heard_sig.0),
                hit_modules: sets.contains(&(heard_sig.0 & Signature::MODULES)),
            }
        })
        .collect();
    Ok(Row {
        index,
        source: s.source.name(),
        register: if s.register as u8 == 0 {
            "bass"
        } else {
            "above"
        },
        key,
        signature: heard_sig.to_string(),
        arms: row_arms,
        available,
        available_modules,
    })
}

fn report(rows: &[Row], k: usize) {
    let Some(first) = rows.first() else {
        println!("no targets");
        return;
    };
    let names: Vec<&String> = first.arms.iter().map(|a| &a.name).collect();
    let col = |a: usize| -> Vec<&ArmRow> { rows.iter().map(|r| &r.arms[a]).collect() };
    let mean_min = |v: Vec<usize>| {
        let mean = v.iter().sum::<usize>() as f64 / v.len().max(1) as f64;
        (mean, v.iter().copied().min().unwrap_or(0))
    };
    println!(
        "{} held-aside ds2 targets (one note at the target's own first key, velocity 100, held 1.5 s of 3 s), each start before any search:\n",
        rows.len()
    );
    println!(
        "| Start | Median best `sound/1` JND | Passes (best ≥ 90 %) | Median best metric v1 | Signatures (mean, min) | Module sets (mean, min) | Has the target's signature | Has its module set |"
    );
    println!("| --- | --- | --- | --- | --- | --- | --- | --- |");
    for (a, name) in names.iter().enumerate() {
        let c = col(a);
        let jnd = median(c.iter().map(|x| x.best.jnd).collect());
        let passes = c.iter().filter(|x| x.best.percent >= 90.0).count();
        let metric = median(c.iter().map(|x| x.best.metric).collect());
        let (sm, sn) = mean_min(c.iter().map(|x| x.signatures).collect());
        let (mm, mn) = mean_min(c.iter().map(|x| x.module_sets).collect());
        let hits = c.iter().filter(|x| x.hit).count();
        let hits_m = c.iter().filter(|x| x.hit_modules).count();
        println!(
            "| {name} | {jnd:.2} | {passes} | {metric:.3} | {sm:.1}, {sn} | {mm:.1}, {mn} | {hits} | {hits_m} |"
        );
    }
    for base_name in [
        format!("best of {k} by distance alone"),
        "the four S2a templates".to_owned(),
    ] {
        let Some(base) = names.iter().position(|n| **n == base_name) else {
            continue;
        };
        println!(
            "\nPaired against {base_name} (best `sound/1` JND per target; lower is better):\n"
        );
        println!("| Start | Better | Worse | Equal | Sign test p | Median difference (JND) |");
        println!("| --- | --- | --- | --- | --- | --- |");
        for (a, name) in names.iter().enumerate() {
            if a == base {
                continue;
            }
            let (mut better, mut worse, mut equal) = (0, 0, 0);
            let mut diffs = Vec::new();
            for r in rows {
                let (x, y) = (r.arms[a].best.jnd, r.arms[base].best.jnd);
                diffs.push(x - y);
                if (x - y).abs() < 1e-9 {
                    equal += 1;
                } else if x < y {
                    better += 1;
                } else {
                    worse += 1;
                }
            }
            println!(
                "| {name} | {better} | {worse} | {equal} | {:.3} | {:+.2} |",
                sign_p(better, worse),
                median(diffs)
            );
        }
    }
    println!(
        "\nCoverage: targets whose bank starts cover fewer than min(3, what the bank has near the query) signatures, and module sets:\n"
    );
    for (a, name) in names.iter().enumerate() {
        if !name.contains("stratified") && !name.contains("distance") {
            continue;
        }
        let short = rows
            .iter()
            .filter(|r| r.arms[a].signatures < r.available.min(3))
            .count();
        let short_m = rows
            .iter()
            .filter(|r| r.arms[a].module_sets < r.available_modules.min(3))
            .count();
        println!(
            "- {name}: signatures {short} of {}, module sets {short_m} of {}",
            rows.len(),
            rows.len()
        );
    }
    let (am, an) = mean_min(rows.iter().map(|r| r.available_modules).collect());
    println!("- module sets the bank has near a query: mean {am:.1}, min {an}");
    for (label, pick) in [
        ("source", (|r: &Row| r.source) as fn(&Row) -> &'static str),
        ("register", |r: &Row| r.register),
    ] {
        let mut groups: Vec<&'static str> = rows.iter().map(pick).collect();
        groups.sort_unstable();
        groups.dedup();
        println!("\nMedian best `sound/1` JND by {label}:\n");
        println!(
            "| Start | {} |",
            groups
                .iter()
                .map(|g| format!("{g} ({})", rows.iter().filter(|r| pick(r) == *g).count()))
                .collect::<Vec<_>>()
                .join(" | ")
        );
        println!("| --- |{}", " --- |".repeat(groups.len()));
        for (a, name) in names.iter().enumerate() {
            let cells: Vec<String> = groups
                .iter()
                .map(|g| {
                    format!(
                        "{:.2}",
                        median(
                            rows.iter()
                                .filter(|r| pick(r) == *g)
                                .map(|r| r.arms[a].best.jnd)
                                .collect()
                        )
                    )
                })
                .collect();
            println!("| {name} | {} |", cells.join(" | "));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One context (the references take the longest) for every check: the same entries for any thread count, the
    /// assertion passing on them, and refusing an entry that does not render its embedding, one that sits on a
    /// held-out sample or a listed target, and a bank screened against other lists.
    #[test]
    fn the_entries_do_not_depend_on_threads_and_the_assertion_refuses_what_it_must() {
        let pool3 = pool(3).unwrap();
        let held = [HeldOut {
            stream: "s2/dev".to_owned(),
            run_seed: 1,
            count: 6,
        }];
        let ctx = Ctx::new(&[], STREAM, 1, Weights::default(), &held, &pool3).unwrap();
        assert!(!ctx.held_patches.is_empty(), "a held-out sample");
        let one = fill(&ctx, STREAM, 1, 3, &pool(1).unwrap(), |_, _| {});
        let three = fill(&ctx, STREAM, 1, 3, &pool3, |_, _| {});
        assert_eq!(one.kept, three.kept, "the thread count changed the entries");
        assert_eq!(one.next, three.next);

        let (gr3, s2b) = dirs(&[]);
        let (screened, _) = screened_sha256(&gr3, &s2b).unwrap();
        let header = header_of(&ctx, STREAM, 1, Weights::default(), &held, screened);
        let bank = |entries: Vec<Entry>| Bank::new(header.clone(), entries);
        let good = bank(one.kept.clone());
        assert_eq!(
            Bank::parse(&good.to_bytes()).unwrap().entries(),
            good.entries()
        );
        assert_eq!(assert_bank(&good, &ctx, screened, &pool3), Ok(()));

        // A stored embedding its render does not give.
        let mut changed = one.kept.clone();
        changed[0].embedding.codes[7] ^= 1;
        let err = assert_bank(&bank(changed), &ctx, screened, &pool3).unwrap_err();
        assert!(err.contains("another embedding"), "{err}");

        // The key of a bank candidate that draws `key` and passes the lists.
        let at_key = |key: u8| {
            (0..4_000)
                .filter_map(|i| ctx.p.sampler.draw(STREAM, 1, i).ok())
                .find(|d| d.notes[0].key == key && ctx.p.screen(d).is_ok())
                .expect("a candidate at that key")
        };
        let e0 = &one.kept[0];

        // A held-out sample's patch at its own key.
        let (name, patch, key) = &ctx.held_patches[0];
        let d = at_key(*key);
        let on_held = entry_of(&ctx, patch, *key, d.index, d.stratum())
            .unwrap()
            .entry;
        let err = assert_bank(&bank(vec![on_held]), &ctx, screened, &pool3).unwrap_err();
        assert!(err.contains("near_"), "{name}: {err}");

        // A listed generator target, carried onto template 1 (bit-exact), at its own key, under the key of a bank
        // candidate that draws that note.
        let g = &ctx.p.refs.generator[0];
        let carried = ctx.p.sampler.layout().carry(&g.generated.patch).unwrap();
        let key = g.generated.phrase().notes[0].key;
        let d = at_key(key);
        let on_target = entry_of(&ctx, &carried, key, d.index, d.stratum())
            .unwrap()
            .entry;
        let err = assert_bank(&bank(vec![on_target]), &ctx, screened, &pool3).unwrap_err();
        assert!(err.contains("near_render"), "{}: {err}", g.code);

        // Other lists or targets.
        let err = assert_bank(&good, &ctx, [9; 32], &pool3).unwrap_err();
        assert!(err.contains("other lists or targets"), "{err}");

        // Two entries alike.
        assert_eq!(identity(e0), identity(&e0.clone()));
        assert_ne!(identity(e0), identity(&one.kept[1]));
    }
}
