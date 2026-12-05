//! **Owner: lane DS2.** From a drawn `ds2` sample to a labelled one, with the audibility flag (docs/r3.md, "The
//! `ds2` sampler").
//!
//! For one sample, in this order (the first step that refuses is the sample's skip, counted by code):
//!
//! | Step | Skip code | What |
//! | --- | --- | --- |
//! | draw | `v1_generate`, `v1_phrase_match`, `draw_ops` | the sampler ([`super::sampler`]) |
//! | lists | `excluded_seed`, `excluded_code`, `excluded_fingerprint` | the sample's seed; a `v2` sample's generator-v1 seed, code, spec and fingerprint, against **the four lists** (GR3's three and `exclude-s2b.txt`) |
//! | rule 3 | `near_gr3_generator` | a `v2` sample's generator-v1 draw within one minimum step of a listed generator target (GR3's and EVD's) at any phrase |
//! | canonicalise, render | `canonicalise`, `render`, `quiet` | layout 2's `canonicalise` under the sample's phrase (it folds half turns and cuts the MSEG at 2 s), the engine at the sample's rate, the -60 LUFS floor |
//! | intake, features, hearing, label | `intake_*`, `features_*`, `hearing_*`, `off_layout`, `rekey` | `ds1`'s product path, labelled under layout 2 |
//! | audibility | (none: a flag) | each of the six new switches that is on: the render with that module switched off, read two ways (the pooled log-mel, and the model's own input); when **both** stay under 0.125 nepers (one just-noticeable step) the module is inaudible, and every row it owns keeps its value and **loses its loss** ([`silence`]) |
//! | near | `near_target` | the label within one just-noticeable step (ds2's loss scale) of a reference: GR3's generator targets and test presets, EVD's generator targets, and every patch target of `content/s2b-eval/sets.toml` (the pairs with report 04's sketches, the bass set), each projected onto layout 2 and read by the same intake |
//! | hold-out | `near_holdout` | with `ds2 gen --holdout DIR`, the label within one step of a label of a finished run of another stream (a train run against the dev run: anchors' small perturbations otherwise land within a step of each other across streams) |
//!
//! Dedup by the masked label's hash runs within a shard (`ds2::ShardBuilder`), as in `ds1`.
#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tooling: clocks for the stage timings, files for the references"
)]

use std::fs;
use std::path::Path;
use std::time::Instant;

use enth_analysis::Describer;
use enth_analysis::descriptors::Want;
use enth_analysis::features::{FeatureCfg, FeatureExtractor};
use enth_analysis::intake::Intake;
use enth_challenge::model::{PhraseNote, SCORING_SEED};
use enth_patch::{ModSource, ModuleId, Op, ParamAddr, Patch, apply, file};
use enth_render::{Performance, RenderSpec, render};
use enth_solver::nearest::{Embedding, embed, reference_hz};
use enth_solver::propose::decode::{Hearing, OutputLayout};
use enth_solver::propose::features::ModelInput;
use rayon::prelude::*;

use super::anchors;
use super::jnd;
use super::sampler::{Draw, Register, Sampler, Source};
use crate::ds1::pipeline::{
    Audio, Clip, GenRef, Labelled, NEAR_RADIUS, REFERENCE_RATE, References, Skip, label_audio,
    near_duplicate, parse_targets, render_clip,
};
use crate::exclude::{Exclusions, NearIndex};

/// Under this distance (nepers) a module's switch is inaudible: one just-noticeable step, the bank's near-render
/// step (`ds1 audit`'s threshold). Both measures must stay under it ([`Heard::inaudible`]).
pub const INAUDIBLE_NEPERS: f64 = 0.125;

fn skip(code: &'static str, detail: impl std::fmt::Display) -> Skip {
    Skip {
        code,
        detail: detail.to_string(),
    }
}

/// Seconds spent in each stage (summed over samples).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Timing {
    /// Drawing the sample and screening it against the lists.
    pub draw: f64,
    /// The engine's render and the loudness.
    pub render: f64,
    /// The audibility renders and their embeddings.
    pub audibility: f64,
    /// The product's intake.
    pub intake: f64,
    /// Feature set 1.
    pub features: f64,
    /// Encoding the label and the near-duplicate test.
    pub label: f64,
}

impl Timing {
    /// Add `other`'s times to these.
    pub fn add(&mut self, other: &Timing) {
        self.draw += other.draw;
        self.render += other.render;
        self.audibility += other.audibility;
        self.intake += other.intake;
        self.features += other.features;
        self.label += other.label;
    }

    /// The sum of the stages.
    pub fn total(&self) -> f64 {
        self.draw + self.render + self.audibility + self.intake + self.features + self.label
    }
}

/// What the audibility test found for one switch that is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heard {
    /// The switch's index in `layout.enables()`.
    pub enable: usize,
    /// The pooled log-mel distance between the render and the render with the module off (nepers); `None` when the
    /// render without it is silent (the module is all there is: heard).
    pub nepers: Option<f64>,
    /// The model-input distance ([`model_distance`]) between the two, read only when the pooled one is under the
    /// threshold (else the module is heard already); `None` when not read, or when the render without it does not
    /// read (heard).
    pub model: Option<f64>,
}

impl Heard {
    /// Whether switching the module off moves the sound by less than one just-noticeable step **on both measures**:
    /// the pooled log-mel cannot see modulation (a deep 2 Hz chorus reads 0.039 there and 0.152 on the model's
    /// input; the F3m judge's M1), and a false "inaudible" deletes the module's labels.
    pub fn inaudible(&self) -> bool {
        self.nepers.is_some_and(|d| d < INAUDIBLE_NEPERS)
            && self.model.is_some_and(|d| d < INAUDIBLE_NEPERS)
    }
}

/// The rows of `layout` that `id` owns: its parameters (continuous, categorical), its switch, the route and audio
/// cells into it, and the reserved groups of its parameters.
pub fn owned_rows(layout: &OutputLayout, id: &ModuleId) -> Vec<usize> {
    let mine = |a: &ParamAddr| a.module_id() == Some(id);
    let mut rows = Vec::new();
    for e in layout.continuous().iter().chain(layout.categorical()) {
        if mine(&e.addr) {
            rows.extend(e.offset..e.offset + e.len());
        }
    }
    rows.extend(
        layout
            .enables()
            .iter()
            .filter(|e| &e.id == id)
            .map(|e| e.offset),
    );
    for c in layout
        .routes()
        .iter()
        .chain(layout.audio().iter().map(|a| &a.cell))
    {
        if mine(&c.dst) {
            rows.extend([c.presence, c.depth]);
        }
    }
    for g in layout.bins() {
        if mine(&g.twin.addr) {
            rows.extend(g.offset..g.offset + g.len());
        }
    }
    rows
}

/// The modules an inaudible switch silences in `canonical`: the module, and every generator at level 0 whose audio
/// routes all end on silenced modules (a silent FM or AM operator, such as `osc2` feeding an inaudible `wt1`).
pub fn silenced(canonical: &Patch, inaudible: &[ModuleId]) -> Vec<ModuleId> {
    let mut out: Vec<ModuleId> = inaudible.to_vec();
    for m in canonical.generators.iter().filter(|m| m.enabled) {
        let src = ModSource::Module(m.id.clone());
        let feeds: Vec<&enth_patch::Route> = canonical
            .routes
            .iter()
            .filter(|r| r.src == src && r.dst.module_id().is_some())
            .collect();
        let level = ParamAddr::module(m.id.clone(), "level").ok();
        let silent = m.get("level") == Some(0.0)
            && !canonical
                .routes
                .iter()
                .any(|r| Some(&r.dst) == level.as_ref());
        if silent
            && !feeds.is_empty()
            && feeds
                .iter()
                .all(|r| r.dst.module_id().is_some_and(|d| inaudible.contains(d)))
            && !out.contains(&m.id)
        {
            out.push(m.id.clone());
        }
    }
    out
}

/// **The audibility flag on the label** (the F3m judge's M1): a module judged inaudible keeps its label's values but
/// loses the loss of every row it owns ([`owned_rows`]), and so does every generator it silences ([`silenced`]).
/// Then whatever the patch reveals only through them loses its loss too: the label's mask is also cut by the mask of
/// the same patch with those modules switched off, under the same hearing (a modulator routed only into a silenced
/// module, the routes into it, an operator's own parameters).
pub fn silence(
    layout: &OutputLayout,
    canonical: &Patch,
    hearing: &Hearing,
    inaudible: &[ModuleId],
    mask: &mut [f32],
) {
    let gone = silenced(canonical, inaudible);
    if gone.is_empty() {
        return;
    }
    for id in &gone {
        for i in owned_rows(layout, id) {
            mask[i] = 0.0;
        }
    }
    let mut off = canonical.clone();
    for id in &gone {
        if apply(
            &mut off,
            Op::SetEnabled {
                id: id.clone(),
                enabled: false,
            },
        )
        .is_err()
        {
            return;
        }
    }
    if let Ok(labels) = layout.encode(&off, hearing) {
        for (m, o) in mask.iter_mut().zip(&labels.mask) {
            if *o == 0 {
                *m = 0.0;
            }
        }
    }
}

/// A sample that passed every step.
#[derive(Clone, Debug)]
pub struct Sample {
    /// The index in the stream.
    pub index: u64,
    /// The sample's seed.
    pub seed: u64,
    /// The generator-v1 seed of a `v2` sample, else 0.
    pub gen_seed: u64,
    /// The clip's sample rate (Hz).
    pub rate: u32,
    /// Where the patch came from.
    pub source: Source,
    /// The first note's register.
    pub register: Register,
    /// The render, read and labelled (the structure mask already carries the audibility flag).
    pub labelled: Labelled,
    /// The new switches that were on, and whether each was heard.
    pub heard: Vec<Heard>,
    /// The canonical patch (what was rendered and labelled).
    pub canonical: Patch,
}

impl Sample {
    /// The stratum's id.
    pub fn stratum(&self) -> u8 {
        super::sampler::stratum_id(self.source, self.register)
    }
}

/// What became of one candidate.
#[derive(Clone, Debug)]
pub struct Outcome {
    /// The draw, when it drew.
    pub draw: Option<Draw>,
    /// The sample, or the skip that ended it.
    pub result: Result<Sample, Skip>,
    /// Where the time went.
    pub timing: Timing,
}

/// The bank's pooled log-mel of a mono render playing `perf` at `rate` (what `ds1::anchors::embedding` computes
/// after its render), and the pitch reference its bands are placed by. `None` for a silent clip.
pub fn embed_mid(mid: &[f32], perf: &Performance, rate: u32) -> Option<(Embedding, f64)> {
    let desc = Describer::new(f64::from(rate))
        .describe_some(mid, enth_solver::note_timing(perf), Want::CORE)
        .ok();
    let reference = reference_hz(desc.as_ref());
    embed_at(mid, rate, reference).map(|e| (e, reference))
}

/// [`embed_mid`] with the bands placed by a given pitch reference: the audibility renders take the full render's,
/// so switching a module off is compared band for band at the same note (and the pitch is described once).
pub fn embed_at(mid: &[f32], rate: u32, reference: f64) -> Option<Embedding> {
    let cfg = FeatureCfg {
        sample_rate: f64::from(rate),
        ..FeatureCfg::default()
    };
    let features = FeatureExtractor::new(cfg).extract(mid);
    if features.silent {
        return None;
    }
    Some(embed(
        &features,
        &cfg,
        0.0,
        reference,
        f64::from(rate) / 2.0,
    ))
}

/// The mean absolute difference (nepers) between `full_mel`, a clip's feature set 1 log-mel, and the log-mel of
/// `mid` read by the product's intake, over the entries neither masks; `None` when `mid` does not read.
pub fn model_distance(full_mel: &[f32], mid: &[f32], rate: u32) -> Option<f64> {
    let intake = Intake::new(mid, 1, rate).ok()?;
    let other = ModelInput::from_intake(&intake).ok()?.mel;
    let floor = enth_solver::propose::features::masked() + 1e-3;
    let (mut sum, mut n) = (0.0f64, 0u64);
    for (a, b) in full_mel.iter().zip(&other) {
        if *a > floor && *b > floor {
            sum += f64::from((a - b).abs());
            n += 1;
        }
    }
    (n > 0).then(|| sum / n as f64)
}

// ---------------------------------------------------------------------------------------------------------------
// The references
// ---------------------------------------------------------------------------------------------------------------

/// What the references hold, for the manifest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RefSummary {
    /// Listed generator targets (GR3's and EVD's codes), regenerated.
    pub generator_targets: usize,
    /// GR3's test presets (and owner sounds) with a file.
    pub gr3_presets: usize,
    /// `sets.toml`'s patch targets (the pairs with the sketches, the bass set), the anchors among them left out.
    pub s2b_patches: usize,
    /// References in the label index.
    pub labelled: usize,
    /// References that could not be labelled, with why.
    pub unlabelled: Vec<String>,
    /// Targets whose file is not written yet.
    pub missing_files: Vec<String>,
}

/// The held-out targets `ds2` compares with: the generator targets for rule 3, and every target's layout-2 label.
#[derive(Debug)]
pub struct Refs {
    /// The listed generator targets, regenerated.
    pub generator: Vec<GenRef>,
    /// Their labels and the patch targets', under layout 2.
    pub near: NearIndex,
    /// Counts for the manifest.
    pub summary: RefSummary,
}

/// One reference to label.
struct Job {
    id: String,
    patch: Patch,
    notes: Vec<PhraseNote>,
    length_ms: u32,
}

/// A `perf` line's single note.
fn perf_notes(perf: (u8, u8, u32, u32)) -> (Vec<PhraseNote>, u32) {
    let (key, velocity, hold_ms, length_ms) = perf;
    (
        vec![PhraseNote {
            key,
            velocity,
            start_ms: 0,
            hold_ms,
        }],
        length_ms,
    )
}

impl Refs {
    /// No label references (the generator targets for the lists' screen only): for `show` on a training stream,
    /// `render`, and tests.
    ///
    /// # Errors
    /// A listed code that does not decode.
    pub fn generators(ex: &Exclusions, layout: &OutputLayout) -> Result<Refs, String> {
        let generator = References::generators(ex, &OutputLayout::v1())?.generator;
        Ok(Refs {
            summary: RefSummary {
                generator_targets: generator.len(),
                ..RefSummary::default()
            },
            generator,
            near: NearIndex::with_scale(layout, NEAR_RADIUS, jnd::build(layout).0),
        })
    }

    /// The references: every listed code at its generator phrase (carried onto template 1), GR3's non-anchor
    /// preset targets and `sets.toml`'s patch targets at their `perf` (projected onto layout 2), each rendered at 48
    /// kHz and labelled by the product's intake under layout 2.
    ///
    /// # Errors
    /// A listed code that does not decode, an unreadable `synth.toml` or `sets.toml`, or a target that does not
    /// load.
    pub fn build(
        gr3: &Path,
        s2b: &Path,
        ex: &Exclusions,
        layout: &OutputLayout,
        anchor_stems: &[&str],
    ) -> Result<Refs, String> {
        let mut refs = Refs::generators(ex, layout)?;
        let mut jobs: Vec<Job> = Vec::new();
        for g in &refs.generator {
            let phrase = g.generated.phrase();
            let patch = layout
                .carry(&g.generated.patch)
                .map_err(|e| format!("listed code {}: {e}", g.code))?;
            jobs.push(Job {
                id: g.code.clone(),
                patch,
                notes: phrase.notes.to_vec(),
                length_ms: phrase.length_ms,
            });
        }
        let root = gr3.join("../..");
        for (list, file_name, is_gr3) in [
            (gr3.join("synth.toml"), "synth.toml", true),
            (s2b.join("sets.toml"), "sets.toml", false),
        ] {
            let text = fs::read_to_string(&list)
                .map_err(|e| format!("cannot read {}: {e}", list.display()))?;
            for t in parse_targets(&text) {
                if t.anchor || !matches!(t.kind.as_str(), "preset" | "owner-g1") {
                    continue;
                }
                let (Some(f), Some(perf)) = (t.file, t.perf) else {
                    refs.summary.missing_files.push(t.id);
                    continue;
                };
                let stem = Path::new(&f)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map_or("", |n| n.trim_end_matches(".patch.json"));
                if anchor_stems.contains(&stem) {
                    continue; // a training anchor (EVD's pairs hold two): never a reference
                }
                let Ok(body) = fs::read_to_string(root.join(&f)) else {
                    refs.summary.missing_files.push(t.id);
                    continue;
                };
                let loaded = file::load(&body).map_err(|e| format!("{f} ({file_name}): {e}"))?;
                let (patch, _) = anchors::project(layout, &loaded.patch)
                    .map_err(|e| format!("{f} ({file_name}): {e}"))?;
                let (notes, length_ms) = perf_notes(perf);
                if is_gr3 {
                    refs.summary.gr3_presets += 1;
                } else {
                    refs.summary.s2b_patches += 1;
                }
                jobs.push(Job {
                    id: t.id,
                    patch,
                    notes,
                    length_ms,
                });
            }
        }
        let labelled: Vec<(String, Result<Labelled, Skip>)> = jobs
            .par_iter()
            .map(|j| {
                let clip = Clip {
                    patch: &j.patch,
                    notes: &j.notes,
                    length_ms: j.length_ms,
                    rate: REFERENCE_RATE,
                    render_seed: SCORING_SEED,
                };
                (
                    j.id.clone(),
                    crate::ds1::pipeline::label_clip(layout, &clip),
                )
            })
            .collect();
        for (id, result) in labelled {
            match result {
                Ok(l) => {
                    refs.near.add(id, &l.label, &l.mask);
                    refs.summary.labelled += 1;
                }
                Err(s) => refs.summary.unlabelled.push(format!("{id}: {s}")),
            }
        }
        Ok(refs)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The pipeline
// ---------------------------------------------------------------------------------------------------------------

/// The sampler, the lists and the references: everything a candidate is judged by.
#[derive(Debug)]
pub struct Pipeline {
    /// The sampler.
    pub sampler: Sampler,
    /// The four exclusion lists.
    pub ex: Exclusions,
    /// The references.
    pub refs: Refs,
    /// The stream key.
    pub stream: String,
    /// The run seed.
    pub run_seed: u64,
    /// The finished runs this one holds out (`ds2 gen --holdout`), if any.
    pub holdout: Option<Holdout>,
}

/// A finished run that another run holds out: a train run against the dev run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldRun {
    /// Its stream key.
    pub stream: String,
    /// Its run seed.
    pub run_seed: u64,
    /// Its kept samples.
    pub kept: u64,
    /// Its manifest's SHA-256.
    pub manifest_sha256: String,
}

/// The labels of the runs held out of this one: a candidate within one step of one is skipped (`near_holdout`).
#[derive(Clone, Debug)]
pub struct Holdout {
    /// Their labels, under ds2's loss scale and the near radius.
    pub near: NearIndex,
    /// The runs.
    pub runs: Vec<HeldRun>,
}

impl Pipeline {
    /// A pipeline for one stream and run seed.
    pub fn new(
        sampler: Sampler,
        ex: Exclusions,
        refs: Refs,
        stream: &str,
        run_seed: u64,
    ) -> Pipeline {
        Pipeline {
            sampler,
            ex,
            refs,
            stream: stream.to_owned(),
            run_seed,
            holdout: None,
        }
    }

    /// The lists and rule 3, on a drawn sample (before any rendering).
    ///
    /// # Errors
    /// The [`Skip`] of the first test it fails.
    pub fn screen(&self, d: &Draw) -> Result<(), Skip> {
        if let Some(hit) = self.ex.seed(d.seed) {
            return Err(skip("excluded_seed", hit));
        }
        let Some(g) = &d.generator else {
            return Ok(());
        };
        if let Some(hit) = self.ex.seed(g.spec.seed) {
            return Err(skip("excluded_seed", hit));
        }
        if let Some(hit) = g.code.as_deref().and_then(|c| self.ex.code(c)) {
            return Err(skip("excluded_code", hit));
        }
        if let Some(hit) = self.ex.fingerprint(&g.fingerprint) {
            return Err(skip("excluded_fingerprint", hit));
        }
        if let Some(r) = self.refs.generator.iter().find(|r| r.spec == g.spec) {
            return Err(skip(
                "excluded_code",
                format!("the spec of listed code {}", r.code),
            ));
        }
        if let Some(r) = self
            .refs
            .generator
            .iter()
            .find(|r| near_duplicate(&g.generated, &r.generated))
        {
            return Err(skip(
                "near_gr3_generator",
                format!("listed target {}", r.code),
            ));
        }
        Ok(())
    }

    /// The audibility of the switches at `which` (indices into `layout.enables()`) that are on in `canonical`: each
    /// module switched off, rendered with the sample's phrase, rate and render seed, embedded at the full render's
    /// pitch reference, against `full`; and where that pooled distance is under the threshold, the model-input
    /// distance against `full_mel` (the clip's feature set 1 log-mel), so a module is inaudible only when both are.
    pub fn audibility(
        &self,
        canonical: &Patch,
        d: &Draw,
        (full, reference): (&Embedding, f64),
        full_mel: &[f32],
        which: &[usize],
    ) -> Vec<Heard> {
        let layout = self.sampler.layout();
        let perf = d.phrase().performance();
        let spec = RenderSpec::new(d.rate, d.render_seed);
        which
            .iter()
            .filter_map(|&i| {
                let e = &layout.enables()[i];
                if !canonical.find(&e.id).is_some_and(|(_, m)| m.enabled) {
                    return None;
                }
                let mut off = canonical.clone();
                apply(
                    &mut off,
                    Op::SetEnabled {
                        id: e.id.clone(),
                        enabled: false,
                    },
                )
                .ok()?;
                let mid = render(&off, &perf, &spec).ok()?.mid();
                let nepers = embed_at(&mid, d.rate, reference).and_then(|b| full.distance(&b));
                let model = nepers
                    .filter(|n| *n < INAUDIBLE_NEPERS)
                    .and_then(|_| model_distance(full_mel, &mid, d.rate));
                Some(Heard {
                    enable: i,
                    nepers,
                    model,
                })
            })
            .collect()
    }

    /// For `ds2 audit`: each switch at `which` that is on in `canonical`, measured two ways against the full render
    /// (`full_mid`, whose model input is `full_mel`): the flag's pooled log-mel distance (nepers), and the mean
    /// absolute difference of the model's own input, feature set 1's log-mel (natural log, so also nepers), over the
    /// entries both renders carry. The second is what the model can tell apart; the audit reports both so the flag's
    /// measure can be judged.
    pub fn audit_switches(
        &self,
        canonical: &Patch,
        d: &Draw,
        full_mid: &[f32],
        full_mel: &[f32],
        which: &[usize],
    ) -> Vec<(usize, Option<f64>, Option<f64>)> {
        let layout = self.sampler.layout();
        let perf = d.phrase().performance();
        let spec = RenderSpec::new(d.rate, d.render_seed);
        let Some((full, reference)) = embed_mid(full_mid, &perf, d.rate) else {
            return Vec::new();
        };
        which
            .iter()
            .filter_map(|&i| {
                let e = &layout.enables()[i];
                if !canonical.find(&e.id).is_some_and(|(_, m)| m.enabled) {
                    return None;
                }
                let mut off = canonical.clone();
                apply(
                    &mut off,
                    Op::SetEnabled {
                        id: e.id.clone(),
                        enabled: false,
                    },
                )
                .ok()?;
                let mid = render(&off, &perf, &spec).ok()?.mid();
                let nepers = embed_at(&mid, d.rate, reference).and_then(|b| full.distance(&b));
                let mel = model_distance(full_mel, &mid, d.rate);
                Some((i, nepers, mel))
            })
            .collect()
    }

    /// The new switches' indices in `layout.enables()` (the six layout 2 appends).
    pub fn new_switches(&self) -> Vec<usize> {
        let l = self.sampler.layout();
        (0..l.enables().len())
            .filter(|i| l.enables()[*i].offset >= l.prefix())
            .collect()
    }

    /// The near-duplicate tests on a labelled sample: the references, then the held-out runs.
    ///
    /// # Errors
    /// `near_target` when a reference is within the radius, `near_holdout` when a held-out run's label is.
    pub fn near(&self, l: &Labelled) -> Result<(), Skip> {
        if let Some((id, d)) = self.refs.near.near(&l.label, &l.mask) {
            return Err(skip("near_target", format!("{id} within {d:.2} steps")));
        }
        match self
            .holdout
            .as_ref()
            .and_then(|h| h.near.near(&l.label, &l.mask))
        {
            Some((id, d)) => Err(skip("near_holdout", format!("{id} within {d:.2} steps"))),
            None => Ok(()),
        }
    }

    /// A drawn candidate: screened, canonicalised, rendered, heard, labelled, flagged, screened again.
    pub fn sample_of(&self, d: &Draw) -> (Result<Sample, Skip>, Timing) {
        let mut timing = Timing::default();
        let layout = self.sampler.layout();
        let clip = Clip {
            patch: &d.patch,
            notes: &d.notes,
            length_ms: d.length_ms,
            rate: d.rate,
            render_seed: d.render_seed,
        };
        let r = match render_clip(layout, &clip) {
            Ok(r) => r,
            Err(s) => return (Err(s), timing),
        };
        timing.render = r.seconds;
        let mid = r.out.mid();
        let audio = Audio {
            interleaved: &mid,
            channels: 1,
            rate: d.rate,
        };
        let mut labelled = match label_audio(
            layout,
            &r.patch,
            &d.notes,
            d.length_ms,
            &audio,
            r.lufs,
            r.seconds,
        ) {
            Ok(l) => l,
            Err(s) => return (Err(s), timing),
        };
        timing.intake = labelled.timing.intake;
        timing.features = labelled.timing.features;
        timing.label = labelled.timing.label;
        let t = Instant::now();
        let perf = d.phrase().performance();
        let heard = match embed_mid(&mid, &perf, d.rate) {
            Some((full, reference)) => self.audibility(
                &r.patch,
                d,
                (&full, reference),
                &labelled.mel,
                &self.new_switches(),
            ),
            None => Vec::new(),
        };
        let inaudible: Vec<ModuleId> = heard
            .iter()
            .filter(|h| h.inaudible())
            .map(|h| layout.enables()[h.enable].id.clone())
            .collect();
        if !inaudible.is_empty() {
            match Hearing::sample(&labelled.cue, &d.notes, d.length_ms) {
                Ok(hearing) => silence(layout, &r.patch, &hearing, &inaudible, &mut labelled.mask),
                Err(e) => return (Err(skip(e.code(), e)), timing),
            }
        }
        timing.audibility = t.elapsed().as_secs_f64();
        let t = Instant::now();
        let near = self.near(&labelled);
        timing.label += t.elapsed().as_secs_f64();
        if let Err(s) = near {
            return (Err(s), timing);
        }
        (
            Ok(Sample {
                index: d.index,
                seed: d.seed,
                gen_seed: d.generator.as_ref().map_or(0, |g| g.spec.seed),
                rate: d.rate,
                source: d.source,
                register: d.register,
                labelled,
                heard,
                canonical: r.patch,
            }),
            timing,
        )
    }

    /// Candidate `index` of the stream: drawn, screened, rendered, labelled, flagged, screened again.
    pub fn sample(&self, index: u64) -> Outcome {
        let t = Instant::now();
        let drawn = self
            .sampler
            .draw(&self.stream, self.run_seed, index)
            .map_err(|e| skip(e.code(), e));
        let draw_s = t.elapsed().as_secs_f64();
        let d = match drawn {
            Ok(d) => d,
            Err(s) => {
                return Outcome {
                    draw: None,
                    result: Err(s),
                    timing: Timing {
                        draw: draw_s,
                        ..Timing::default()
                    },
                };
            }
        };
        let t = Instant::now();
        let screened = self.screen(&d);
        let draw_s = draw_s + t.elapsed().as_secs_f64();
        if let Err(s) = screened {
            return Outcome {
                draw: Some(d),
                result: Err(s),
                timing: Timing {
                    draw: draw_s,
                    ..Timing::default()
                },
            };
        }
        let (result, mut timing) = self.sample_of(&d);
        timing.draw = draw_s;
        Outcome {
            draw: Some(d),
            result,
            timing,
        }
    }
}
