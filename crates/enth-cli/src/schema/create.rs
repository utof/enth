//! **Owner: lane CLC.** The object `enth create` prints, `enth.create/1` (R3, "Sound to patch"): `enth_solver`'s
//! `CreateRecord` (lane TP: what a job was given, how it ran, every start and candidate as a patch) plus the fields
//! the shell adds (`decoded`, `elapsed_s`, `cap_s`, `score_s`, `played`, `wrote`, `hint`).
//!
//! The types here only **describe** that object: `enth create` builds it from the solver's record and prints it
//! **exactly** (no 4-digit rounding: the patches and seeds replay the run), and the tests deserialize the output into
//! [`CreateOut`] (`deny_unknown_fields`) so the code and `enth schema create` cannot drift. The solver's record reads
//! leniently (a newer build's extra field or enum value is ignored there); this one is exact for the build.
//!
//! The intake's report is FE's `IntakeReport` (its own `version`, 1) and is left open here: it is described in
//! docs/r3.md. Changing a field's meaning needs `enth.create/2`; adding a field to the object is allowed within
//! `/1` (readers ignore what they do not know), and this type gains it in the same change.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::audition::AuditionOut;
use super::types::{PatchDoc, PerfFile};

/// `enth.create/1`: a sound file in, K candidate patches out, and everything needed to replay the run.
///
/// Numbers are printed exactly. Distances are the objective's (`settings.objective`, lane OBJ's
/// `logmel-pool85-robust-guard/1`: 0 is identical, smaller is closer) and are **not** on `enth compare`'s or
/// `enth match`'s scale (`logmel-l1/1`). The run is a pure function of the decoded clip (`input.audio_sha256`), the
/// settings and the renders: the same for any `--workers`, and `rounds[].seconds`, `elapsed_s` and `cap_s` are the
/// only clock. A run stopped by `--seconds` repeats on any machine as the same job with its `renders` as the budget.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateOut {
    /// `enth.create/1`.
    pub schema: String,
    /// What the job was given: the scored clip, the performance **played**, the intake's bandwidth and floor.
    pub input: CreateInputOut,
    /// FE's intake report, whole: its settings, the performance it **inferred** (before any `--perf`, `--note`,
    /// `--vel` or `--hold`), the span kept, the degradation it found (bandwidth, floor, clipping, hum, SNR, tail) and
    /// its warnings. Open here: see docs/r3.md.
    pub intake: Option<Value>,
    /// Every setting the job ran under, as the job reports them.
    pub settings: CreateSettingsOut,
    /// Every start, as a patch: the heuristic start, the templates, the k-NN neighbours, the model's hypotheses.
    pub starts: Vec<CreateStartOut>,
    /// The K candidates (fewer when the portfolio held fewer starts, or the budget ended the screening), in branch
    /// order.
    pub candidates: Vec<CreateCandidateOut>,
    /// Every round, in order.
    pub rounds: Vec<CreateRoundOut>,
    /// The renders the job used (at most `settings.budget`).
    pub renders: usize,
    /// Why it ended. Exit 0 for every cause: a run the cap stopped is a result.
    pub stop: CreateStopOut,
    /// The closest candidate: its index in `candidates` (null when no candidate has a distance).
    pub best: Option<usize>,
    /// Notices, in the order they arose: what the file's decoding found, the `--model` loaded or refused, a performance
    /// override, a missing bank, a model hypothesis dropped, a window that cut the clip, fewer candidates than K, a stop
    /// at the cap. The same lines go to stderr as `note:`.
    pub notes: Vec<String>,
    /// How the file was read: `WAV, 16-bit, 48000 Hz, mono`.
    pub decoded: String,
    /// Wall-clock seconds from the start to the end of the command.
    pub elapsed_s: f64,
    /// The `--seconds` cap.
    pub cap_s: f64,
    /// The `--score-seconds` window asked for (the scored clip is `input.frames` long: shorter when the file is).
    pub score_s: f64,
    /// The performance every candidate was played with, as `enth.perf/1`: pass it as `--perf` to `enth render`,
    /// `enth describe`, `enth compare --target FILE` or `enth match`.
    pub played: PerfFile,
    /// The files written (`--out`, `--record`), in that order.
    pub wrote: Vec<String>,
    /// What to do next.
    pub hint: String,
    /// The checkpoint archive (S2b lane SEL, additive within `/1`): every branch's incumbent at 250, 500, 1,000 …
    /// renders of the job (each the state a run capped there ends in). Absent when the job reached no mark.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub archive: Vec<CreateCheckpointOut>,
    /// The held-out pick (lane SEL, additive within `/1`): the candidates and checkpoints scored through the whole
    /// clip by measures the search never optimised, ranked, and how far the ranking disagrees with the objective.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pick: Option<CreatePickOut>,
    /// What create returned (`--out`) and by which rule (lane SEL, additive within `/1`; written with `pick`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub returned: Option<CreateReturnedOut>,
    /// `--listen DIR` (lane AUD, additive within `/1`): the target's scored window and the candidates worth hearing
    /// (`best`, the held-out `pick` when it differs, the next two by distance), rendered with `played`, aligned,
    /// level-matched and written to `DIR` as mono 16-bit 24 kHz WAVs; the `enth.audition/2` object of `DIR/audition.json`.
    /// Rendered after the job: not in `renders` and not under `--seconds`. Absent without `--listen`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listen: Option<AuditionOut>,
}

/// One branch's incumbent at one mark of the archive.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateCheckpointOut {
    /// The mark, in the job's renders (250, 500, 1,000, …).
    pub mark: usize,
    /// The job's renders in the state archived (at most the mark).
    pub renders: usize,
    /// The branch.
    pub branch: usize,
    /// The index in `starts` of its start.
    pub start: usize,
    /// The incumbent as a patch file; null when it is the same patch as at this branch's previous mark.
    pub patch: Option<PatchDoc>,
    /// Its distance to the upload (the objective's); null when it never rendered.
    pub distance: Option<f64>,
    /// The branch's renders at the mark.
    pub branch_renders: usize,
    /// Whether successive halving had pruned the branch by the mark.
    pub pruned: bool,
}

/// One candidate of the held-out pick's pool.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreatePickEntryOut {
    /// The branch it is an incumbent of.
    pub branch: usize,
    /// The marks it was archived at (its patch is the archive's at the branch and any of them).
    pub marks: Vec<usize>,
    /// Whether it is a final candidate (its patch is `candidates[branch]`'s).
    pub last: bool,
    /// Its distance to the upload (the objective's).
    pub distance: Option<f64>,
    /// Its held-out scores: `mfcc-dtw/1`, `sot/1`, `rms-env/1`, `modspec/1` (null where it did not render).
    pub scores: [Option<f64>; 4],
    /// Its rank sum over the pick's members.
    pub rank_sum: usize,
}

/// The held-out pick.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreatePickOut {
    /// The aggregate's rule: `rank-sum/1`.
    pub rule: String,
    /// The member measures' ids.
    pub members: Vec<String>,
    /// The pool: `trajectory` (the objective's best at each mark and at the end) or `all`.
    pub pool: String,
    /// The window the candidates were heard through (s): the whole clip.
    pub window_s: f64,
    /// The pool, entry 0 the objective's best.
    pub entries: Vec<CreatePickEntryOut>,
    /// The entries from the lowest rank sum up.
    pub order: Vec<usize>,
    /// The entry the pick chose.
    pub chosen: usize,
    /// The pick is not the objective's best.
    pub disagrees: bool,
    /// The pick is an earlier checkpoint, none of the final candidates.
    pub earlier: bool,
    /// Neighbouring marks where the objective's best fell by more than `band`.
    pub steps: usize,
    /// Those where the held-out rank got worse.
    pub steps_worse: usize,
    /// The tie band the steps were counted above.
    pub band: f64,
    /// Renders the pick spent, beside the budget.
    pub renders: usize,
}

/// What create returned.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateReturnedOut {
    /// The rule that chose it: `objective` or `held-out`.
    pub by: String,
    /// The branch.
    pub branch: usize,
    /// For an earlier checkpoint, the latest mark it was archived at; null for a final candidate.
    pub mark: Option<usize>,
    /// Its distance to the upload.
    pub distance: Option<f64>,
}

/// What the held-out pick ranks and by what (`settings.pick`, when not the default).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreatePickSettingsOut {
    /// The member measures' ids.
    pub members: Vec<String>,
    /// The pool's id.
    pub pool: String,
}

/// What the job was given.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateInputOut {
    /// SHA-256 of the scored mono clip (`f32` little-endian samples): a lossy decoder may differ in its last bits
    /// across CPUs, so a replay checks this.
    pub audio_sha256: String,
    /// SHA-256 of the input features (the k-NN embedding, then the log-mel).
    pub features_sha256: String,
    /// The file's own rate (Hz): the clip's, and every candidate's render rate (no resampling).
    pub sample_rate: u32,
    /// Frames in the scored clip.
    pub frames: usize,
    /// The render seed of every candidate.
    pub render_seed: u64,
    /// The performance played: the intake's inference, or the override.
    pub perf: CreatePerfOut,
    /// The highest frequency the upload still carries, when the intake found a steep low-pass.
    pub bandwidth_hz: Option<f64>,
    /// The noise floor in dBFS, when the intake measured one and its lead-in confirms it.
    pub noise_floor_dbfs: Option<f64>,
}

/// The performance a job played, under the intake's names. All times are clip time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreatePerfOut {
    /// The MIDI key (the note nearest the measured pitch; 48 when unpitched).
    pub key: u8,
    /// Velocity, 0 to 1 (the intake fixes it at 100/127).
    pub velocity: f32,
    /// The note-on, on the engine's 32-frame grid (a pre-roll of about 5 ms precedes the sound).
    pub on_s: f64,
    /// How long the note is held; the note-off may fall after the clip's end (the note is then held throughout).
    pub hold_s: f64,
    /// The scored clip's length, which is the render's.
    pub duration_s: f64,
    /// The measured fundamental, when the clip is pitched.
    pub f0_hz: Option<f64>,
}

/// The settings a job ran under.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateSettingsOut {
    /// K: the branches refined at once (`--candidates`).
    pub k: usize,
    /// The render cap (`--budget`; default 4000): only a cap, the schedule never depends on it.
    pub budget: usize,
    /// The search's seed (`--seed`).
    pub seed: u64,
    /// How many k-NN neighbours were proposed (16).
    pub neighbours: usize,
    /// Neighbours closer than this to one already proposed are skipped (nepers).
    pub min_spread: f64,
    /// The population of each branch's first CMA-ES run (0 is Hansen's default).
    pub lambda: usize,
    /// The goal distance (`--stop-at`), when one was given.
    pub stop_at: Option<f64>,
    /// The first rung, in a branch's own renders (50): rung `r` ends at `first_rung * eta^r`.
    pub first_rung: usize,
    /// The halving factor (2).
    pub eta: usize,
    /// How many branches pruning keeps at least (2).
    pub finalists: usize,
    /// The objective's metric id: `logmel-pool85-robust-guard/1`.
    pub objective: String,
    /// The k-NN embedding's id: `knn-logmel-rel/1`.
    pub embedding: String,
    /// The first bank, when `--bank` gave one (`ENTHBANK` format 1, `enth-bank-v1.bin`).
    pub bank: Option<CreateBankOut>,
    /// The S2a bank, when a `--bank` gave one (`ENTHBANK` format 2, `enth-bank-v2.bin`; lane CRE, S2b, additive within
    /// `/1`): absent otherwise, so earlier outputs are unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bank_s2a: Option<CreateS2aBankOut>,
    /// The mode (`--mode`; lane CRE, S2b, additive within `/1`): `quality`; absent for `flash`, the mode every output
    /// before S2b ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// The templates proposed as starts, by name.
    pub templates: Vec<String>,
    /// The model whose hypotheses joined the starts (`--model`; R3b, additive within `/1`): absent when no
    /// model was used (no `--model`, or the file was refused and the job ran search alone, which `notes` says).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<CreateModelOut>,
    /// The model's share cap (R3b, lane EVM, additive within `/1`): `true` when a model's hypotheses held at most half
    /// of the branches at screening and at every rung, the default. Present only when a model's starts joined the
    /// job (absent otherwise, so earlier outputs are unchanged); a record with model starts and no key ran uncapped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_cap: Option<bool>,
    /// The archive's first mark (lane SEL, additive within `/1`): present only when it is not 250.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive_from: Option<usize>,
    /// The tie band's width in the objective's units (lane SEL, additive within `/1`): absent when the band is off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tie_band: Option<f64>,
    /// Which candidate create returns (lane SEL, additive within `/1`): `held-out`; absent for `objective`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub select: Option<String>,
    /// What the held-out pick ranks (lane SEL, additive within `/1`): absent when it is the default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pick: Option<CreatePickSettingsOut>,
}

/// The model a job drew starts from (`settings.model`). Its starts are recorded as patches with `provenance.kind`
/// `model`, so a replay needs neither the model file nor inference; these say which file and which input made them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateModelOut {
    /// The model's id (its header's; what each model start's provenance names).
    pub id: String,
    /// The model file's SHA-256 as its header defines it: the whole file with the hash's own 32 bytes read as zeros,
    /// so it differs from `sha256sum` of the file.
    pub sha256: String,
    /// The model input's hash (feature set 1, computed from the intake before any `--perf`); null when it could not
    /// be computed (a silent window), and the model proposed nothing.
    pub input_sha256: Option<String>,
    /// The hash of everything the net output (the golden a model file pins); null when it did not run.
    pub outputs_sha256: Option<String>,
    /// Kₘ: the hypotheses the model gives per inference.
    pub hypotheses: usize,
    /// The hypotheses dropped, in hypothesis order, with why (a non-finite value or confidence, a decode error).
    #[serde(default)]
    pub dropped: Vec<CreateDroppedOut>,
    /// The model's output layout (lane CRE, S2b, additive within `/1`): `2` for an S2b model (its hypotheses are
    /// template-1 patches); absent for layout 1 (propose v0-b), so earlier outputs are unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<u16>,
    /// How its hypotheses were decoded (lane CRE, additive within `/1`): `scalar`, written with `layout`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decode: Option<String>,
}

/// The S2a bank a job retrieved from (`settings.bank_s2a`, lane CRE).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateS2aBankOut {
    /// SHA-256 of the bank file.
    pub sha256: String,
    /// Its entries.
    pub entries: usize,
    /// The `ds2` sampler's version its patches were drawn with.
    pub ds2: u16,
    /// The template its patches are differences from (1).
    pub template: u8,
    /// The output layout its label screen used (2).
    pub layout: u16,
    /// The neighbours the job asked of it (16).
    pub neighbours: usize,
}

/// A model hypothesis that did not become a start.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateDroppedOut {
    /// Which of the Kₘ.
    pub hypothesis: usize,
    /// Why: `confidence_non_finite`, or a decode error's code (`hypothesis_non_finite`, `hypothesis_rekey`, …).
    pub code: String,
}

/// The k-NN bank a job retrieved from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateBankOut {
    /// SHA-256 of the bank file.
    pub sha256: String,
    /// Its entries.
    pub entries: usize,
    /// Its generator version.
    pub generator: u16,
}

/// Where a start came from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CreateProvenanceOut {
    /// The init template with the upload's descriptors applied (pitch to tuning, envelope to ADSR, centroid to
    /// cutoff). Always kept.
    Heuristic,
    /// A template, its structure kept and its parameters searched.
    Template {
        /// The template's name (`pluck_1osc`).
        name: String,
    },
    /// A neighbour from the k-NN bank, regenerated from its generator spec and transposed to the upload's note.
    Knn {
        /// Its rank among the neighbours proposed (0 is the nearest).
        rank: usize,
        /// Its index in the bank.
        bank_index: usize,
        /// Its generator spec: the seed...
        seed: u64,
        /// ...the difficulty...
        difficulty: u8,
        /// ...and `musical`.
        musical: u8,
        /// Its embedding distance to the upload, in nepers.
        embedding_distance: f64,
    },
    /// A neighbour from the S2a bank (a second `--bank`, `ENTHBANK` format 2; lane CRE, S2b): a `ds2` patch on template
    /// 1 transposed to the upload's note, picked to cover several structures; after the first bank's neighbours.
    KnnS2a {
        /// Its rank among the S2a bank's neighbours proposed (0 is the nearest).
        rank: usize,
        /// Its index in the bank.
        bank_index: usize,
        /// Its `ds2` key (the index in the bank's stream).
        key: u64,
        /// Its `ds2` stratum.
        stratum: u8,
        /// Its structure as the bank reads it (`osc1+wt1+dist1 pm lfo`).
        structure: String,
        /// Its embedding distance to the upload, in nepers.
        embedding_distance: f64,
    },
    /// One of a model's hypotheses (R3b, `--model`): decoded under the job's performance, after the k-NN neighbours in
    /// descending confidence.
    Model {
        /// The model file's id.
        model: String,
        /// Which of its hypotheses.
        hypothesis: usize,
        /// The model's confidence in it, when it has one.
        confidence: Option<f64>,
    },
}

/// One start.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateStartOut {
    /// Its index in `starts`.
    pub index: usize,
    /// Where it came from.
    pub provenance: CreateProvenanceOut,
    /// The start, as a patch file (`enth schema patch`).
    pub patch: PatchDoc,
    /// Its screening distance, when it was screened (the budget may end the screening round first).
    pub screen_distance: Option<f64>,
    /// The branch it became, or null if screening dropped it.
    pub branch: Option<usize>,
}

/// Where a branch stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CreateStateOut {
    /// Kept as a branch, not evaluated yet.
    Proposed,
    /// Its search is running.
    Searching,
    /// Its search ended (the job's end, its own exhaustion, or the budget's final cut).
    Done,
    /// Successive halving dropped it after `rung`.
    Pruned,
}

/// Why a job ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CreateStopOut {
    /// The render budget was reached (the normal end of a render-capped run).
    Budget,
    /// The `--seconds` cap stopped it (a result: the rounds that finished).
    Cancelled,
    /// Every branch's search ended on its own before the budget.
    Exhausted,
    /// A candidate reached `--stop-at`.
    Goal,
}

/// One candidate: a start, refined.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateCandidateOut {
    /// Its branch (equal to its index in `candidates`).
    pub branch: usize,
    /// The index in `starts` of the start it began from.
    pub start: usize,
    /// Where that start came from.
    pub provenance: CreateProvenanceOut,
    /// The refined patch, as a patch file.
    pub patch: PatchDoc,
    /// Its distance to the upload (smaller is closer); null when it never rendered.
    pub distance: Option<f64>,
    /// The start's own distance (what the proposal gave before the search).
    pub proposal_distance: Option<f64>,
    /// Where it stands.
    pub state: CreateStateOut,
    /// The last rung it took part in.
    pub rung: usize,
    /// Renders its search used.
    pub renders: usize,
    /// CMA-ES runs begun.
    pub runs: usize,
    /// One step per round it took part in.
    pub trace: Vec<CreateStepOut>,
}

/// One round a branch took part in.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateStepOut {
    /// The job's round (0 is the screening round).
    pub round: usize,
    /// The branch's renders so far.
    pub renders: usize,
    /// The job's renders so far.
    pub job_renders: usize,
    /// The branch's best distance so far.
    pub best: Option<f64>,
}

/// One round of the job.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateRoundOut {
    /// Its number (0 is the screening round).
    pub round: usize,
    /// The job's renders after it.
    pub renders: usize,
    /// Its rung (null for the screening round).
    pub rung: Option<usize>,
    /// The branches (or starts) that evaluated a batch in it.
    pub live: usize,
    /// Seconds since the job started when the round ended.
    pub seconds: Option<f64>,
}
