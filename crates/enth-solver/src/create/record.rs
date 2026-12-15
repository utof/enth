//! **Owner: lane TP** (freeze point F1s). `enth.create/1`: the record of a create job, written by `enth create` (and
//! the GR3 kit's runs) and read back to replay one.
//!
//! The determinism contract (docs/r3.md, point 4) asks that **every result records its starts as patches**, the
//! input features' hash and the decoded audio's hash, so a run replays from its starts even where a lossy decoder
//! differs in its last bits across CPUs. A record holds:
//!
//! | Field | What |
//! | --- | --- |
//! | `schema` | `"enth.create/1"` ([`SCHEMA`]) |
//! | `input` | the scored clip's SHA-256, the input features' SHA-256, the rate, the frames, the render seed, the performance **played** (an override included), the bandwidth and the confirmed noise floor |
//! | `intake` | FE's [`IntakeReport`] whole (its settings, the performance it **inferred**, every degradation and warning), when the shell ran the intake; absent for a target built another way |
//! | `settings` | every [`CreateCfg`] field **the job ran under** (from the result, never the shell's copy), the objective's metric id (the caller's), the embedding id, the bank's SHA-256 and size when one was used, the templates' names; **`model`** when a model proposed starts (R3b, lane MS, additive): its id, the file's SHA-256, the model input's and outputs' hashes, Kₘ and the hypotheses dropped ([`ModelRecord`]); **`model_cap`** when a model's starts joined the job (lane EVM, additive: [`CreateCfg::model_cap`]) |
//! | `starts` | **every start as a patch** (patch file schema 1), with its provenance, its screening distance and the branch it became |
//! | `candidates` | the K branches: the refined patch, its distance, the proposal's distance, state, last rung, renders, runs, trace |
//! | `rounds` | per round: renders, rung, live branches, and `seconds` when the shell stamped its clock |
//! | `renders`, `stop`, `best`, `notes` | the total, why it ended, the best candidate's index, notices |
//! | `archive` | lane SEL, additive: every branch's incumbent at each mark the job reached ([`CheckpointRecord`]); a patch is written once per branch, `null` meaning "the same as at the branch's previous mark". Absent when no mark was reached |
//! | `pick` | lane SEL, additive: the held-out pick when the shell judged the result ([`PickRecord`]): the pool, every entry's four held-out scores and rank sum, the choice, the pick and step disagreements, the band they were counted above, and the judge's renders (beside the budget) |
//! | `returned` | lane SEL, additive, with `pick`: what create returned and by which rule |
//!
//! `settings` gains, each only when it differs from create's default so that a record of a default run reads as
//! before: `archive_from` (250), `tie_band` (the width; absent = off), `select` (`objective`), `pick` (the members'
//! ids and the pool; `sot/1`, `rms-env/1`, `modspec/1` over the trajectory), `joint` (lane JNT: the joint decode's
//! id, `keep-r2-e4`; absent = off).
//!
//! **Lane CRE (S2b), additive, the same way:** `settings.mode` (`quality`; absent = `flash`, which every record
//! before S2b ran), `settings.bank_s2a` when the S2a bank (`ENTHBANK` format 2) joined the job ([`S2aBankRecord`]:
//! its SHA-256, size, `ds2` version, template, layout and the neighbours asked of it; `settings.bank` stays the first
//! bank's), `settings.model.layout` and `settings.model.decode` for a model on a layout after 1 ([`ModelRecord`]),
//! and starts from the S2a bank with the provenance `knn_s2a`. A record of a flash run on v0-b and the first bank
//! alone is byte for byte what it was. Read by a build before CRE, a quality run replays (its budget is recorded),
//! and an S2a neighbour reads as an `unknown` start whose patch is recorded whole.
//!
//! **Lenient on input:** a record read back ignores fields it does not know, so a shell may add its own (the CLI's
//! `hint`), an enum value it does not know (a newer provenance, state or stop) reads as `unknown`, and an intake report
//! it cannot read reads as absent. Distances that can be non-finite (a start never evaluated) are `null`. Changing a
//! field's meaning needs `enth.create/2`.
//!
//! [`CreateRecord::starts`] rebuilds the starts and [`CreateRecord::replay_cfg`] the settings with the budget set to
//! the renders the run used, so `CreateJob::new(target, analysis, portfolio, cfg)` with the same target replays the
//! run, whatever stopped it (the budget, a wall-clock cap, a cancel): rungs never depend on the budget, so a run is
//! a prefix of any longer one. A replay needs the same clip bit for bit (the recorded `audio_sha256`); the recorded
//! starts make retrieval and inference unnecessary, not decoding.

use enth_analysis::intake::IntakeReport;
use enth_patch::file::PatchFile;
use enth_patch::{Invalid, Patch};
use serde::{Deserialize, Serialize};

use enth_analysis::heldout::Measure;

use super::archive::{Checkpoint, TieBand};
use super::candidate::{BranchStep, CandidateState, CreateResult, CreateStop, Provenance};
use super::pick::{PickCfg, PoolKind, Select};
use super::portfolio::{Portfolio, Start};
use super::reach::Reach;
use super::{Analysis, CreateCfg, CreateMode, JointCfg, Target};
use crate::nearest::{Bank, EMBEDDING_ID, v2};

/// The schema id of a create record.
pub const SCHEMA: &str = "enth.create/1";

/// Lowercase hex of a hash.
#[must_use]
pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(char::from(DIGITS[usize::from(b >> 4)]));
        out.push(char::from(DIGITS[usize::from(b & 0xf)]));
    }
    out
}

fn finite(v: f64) -> Option<f64> {
    v.is_finite().then_some(v)
}

/// The performance a job played, under FE's names (the inferred one, or the shell's override).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PerfRecord {
    /// MIDI note.
    pub key: u8,
    /// Velocity, 0–1.
    pub velocity: f32,
    /// Note-on, clip time.
    pub on_s: f64,
    /// Hold.
    pub hold_s: f64,
    /// The render's length.
    pub duration_s: f64,
    /// YIN's median pitch, when pitched.
    pub f0_hz: Option<f64>,
}

/// What the job was given.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InputRecord {
    /// SHA-256 of the scored mono clip (`f32` little-endian samples).
    pub audio_sha256: String,
    /// SHA-256 of the input features (the k-NN embedding, then the log-mel).
    pub features_sha256: String,
    /// The file's rate.
    pub sample_rate: u32,
    /// Frames in the scored clip.
    pub frames: usize,
    /// The render seed.
    pub render_seed: u64,
    /// The performance.
    pub perf: PerfRecord,
    /// The intake's detected bandwidth.
    pub bandwidth_hz: Option<f64>,
    /// The intake's noise floor, dBFS, when confirmed.
    pub noise_floor_dbfs: Option<f64>,
}

/// The bank a job retrieved from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BankRecord {
    /// SHA-256 of the bank file.
    pub sha256: String,
    /// Its entries.
    pub entries: usize,
    /// Its generator version.
    pub generator: u16,
}

/// The S2a bank a job retrieved from (`settings.bank_s2a`, lane CRE, S2b): `ENTHBANK` format 2 (lane BNK).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct S2aBankRecord {
    /// SHA-256 of the bank file (`v2::Bank::sha256`).
    pub sha256: String,
    /// Its entries.
    pub entries: usize,
    /// The `ds2` sampler's version its patches were drawn with.
    pub ds2: u16,
    /// The template its patches are differences from (1).
    pub template: u8,
    /// The output layout its label screen used (2).
    pub layout: u16,
    /// The neighbours the job asked of it ([`CreateCfg::s2a_neighbours`]).
    pub neighbours: usize,
}

impl S2aBankRecord {
    /// The record of `bank` asked for `neighbours` neighbours.
    #[must_use]
    pub fn new(bank: &v2::Bank, neighbours: usize) -> S2aBankRecord {
        let h = bank.header();
        S2aBankRecord {
            sha256: hex(&bank.sha256()),
            entries: bank.len(),
            ds2: h.ds2,
            template: h.template,
            layout: h.layout,
            neighbours,
        }
    }
}

/// The settings a job ran under.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettingsRecord {
    /// K.
    pub k: usize,
    /// The render budget (a hard cap).
    pub budget: usize,
    /// The seed.
    pub seed: u64,
    /// k-NN neighbours proposed.
    pub neighbours: usize,
    /// Their minimum spread, nepers.
    pub min_spread: f64,
    /// λ (0 = Hansen's default).
    pub lambda: usize,
    /// The goal distance, if any.
    pub stop_at: Option<f64>,
    /// The first milestone, in a branch's renders.
    pub first_rung: usize,
    /// The halving factor.
    pub eta: usize,
    /// The finalists.
    pub finalists: usize,
    /// The objective's metric id (the caller's: `logmel-l1/1`, or OBJ's robust id).
    pub objective: String,
    /// The k-NN embedding's id.
    pub embedding: String,
    /// The bank, when one was used.
    pub bank: Option<BankRecord>,
    /// The S2a bank, when the shell passed one (lane CRE, S2b; additive): absent from a job without it, which every
    /// record before S2b is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bank_s2a: Option<S2aBankRecord>,
    /// [`CreateCfg::mode`]'s id (lane CRE, S2b; additive): `quality`; absent for `flash`, the mode every record
    /// before S2b ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// The templates proposed, by name.
    pub templates: Vec<String>,
    /// The model whose hypotheses joined the starts (R3b, lane MS; additive within `/1`): absent from the JSON when
    /// no model was used, so a record of a run without one is byte-for-byte what it was, and an older record reads
    /// back as `None`. The shell sets it from [`ModelProposals::record`](super::ModelProposals::record).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelRecord>,
    /// [`CreateCfg::model_cap`] (R3b, lane EVM; additive within `/1`): written only when a model's starts joined the
    /// job, the one case where it changes anything, so a record without them is byte-for-byte what it was. Absent
    /// from a record with model starts (one written before the cap), it reads back as `false`: the job ran uncapped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_cap: Option<bool>,
    /// [`CreateCfg::archive_from`] (lane SEL, additive): written only when it is not 250, the default an older record
    /// reads back as (the archive renders nothing, so a replay is the same either way).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive_from: Option<usize>,
    /// [`CreateCfg::tie_band`]'s width in objective units (lane SEL, additive): absent when the band is off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tie_band: Option<f64>,
    /// [`CreateCfg::select`]'s id (lane SEL, additive): absent for `objective`, create's rule before S2b.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub select: Option<String>,
    /// [`CreateCfg::pick`] (lane SEL, additive): absent when it is the default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pick: Option<PickSettingsRecord>,
    /// [`CreateCfg::joint`]'s id (lane JNT, additive: `keep-r2-e4`): absent when the joint decode is off, the decode
    /// every record before it ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joint: Option<String>,
    /// [`CreateCfg::reach`] (lane RCH, additive): absent when every step is off, which is how a record from before
    /// them reads back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reach: Option<ReachSettingsRecord>,
}

/// The search-reach steps a job ran with (`settings.reach`, lane RCH): each `true` when on; a missing one is off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "the three switches of CreateCfg::reach, as recorded"
)]
pub struct ReachSettingsRecord {
    /// Step 1: interval axes.
    #[serde(default)]
    pub intervals: bool,
    /// Step 2: the mixed-variable optimiser.
    #[serde(default)]
    pub mixed: bool,
    /// Step 3: first steps from the starts' spread.
    #[serde(default)]
    pub spread: bool,
}

/// What the held-out pick ranks and by what (`settings.pick`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickSettingsRecord {
    /// The member measures' ids (`sot/1`, …); an id this build does not know is dropped on reading.
    pub members: Vec<String>,
    /// The pool's id (`trajectory` or `all`).
    pub pool: String,
}

/// One branch's incumbent at one mark (`archive[i]`, lane SEL).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CheckpointRecord {
    /// The mark (job renders).
    pub mark: usize,
    /// The job's renders in the state archived (at most the mark).
    pub renders: usize,
    /// The branch.
    pub branch: usize,
    /// Its start's index.
    pub start: usize,
    /// The incumbent, or `null` when it is the same patch as at this branch's previous mark.
    pub patch: Option<PatchFile>,
    /// Its objective distance.
    pub distance: Option<f64>,
    /// The branch's renders at the mark.
    pub branch_renders: usize,
    /// Whether successive halving had pruned it by the mark.
    pub pruned: bool,
}

/// One entry of the pick's pool (`pick.entries[i]`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PickEntryRecord {
    /// The branch it is an incumbent of.
    pub branch: usize,
    /// The marks it was archived at (its patch is the archive's at the branch and any of them).
    pub marks: Vec<usize>,
    /// Whether it is a final candidate (its patch is `candidates[branch]`'s).
    pub last: bool,
    /// Its objective distance.
    pub distance: Option<f64>,
    /// Its held-out scores: `mfcc-dtw/1`, `sot/1`, `rms-env/1`, `modspec/1` (`null` where it did not render).
    pub scores: [Option<f64>; 4],
    /// Its rank sum over the members.
    pub rank_sum: usize,
}

/// The held-out pick (`pick`, lane SEL).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PickRecord {
    /// The aggregate's rule (`rank-sum/1`).
    pub rule: String,
    /// The member measures' ids.
    pub members: Vec<String>,
    /// The pool's id.
    pub pool: String,
    /// The judge's window (s): the intake's whole clip in a shell.
    pub window_s: f64,
    /// The pool, entry 0 the objective's best.
    pub entries: Vec<PickEntryRecord>,
    /// The entries from the lowest rank sum up.
    pub order: Vec<usize>,
    /// The entry the pick chose.
    pub chosen: usize,
    /// The pick is not the objective's best.
    pub disagrees: bool,
    /// The pick is an earlier checkpoint.
    pub earlier: bool,
    /// Neighbouring marks where the objective's best fell by more than `band`.
    pub steps: usize,
    /// Those where the held-out rank got worse.
    pub steps_worse: usize,
    /// The band the steps were counted above (objective units).
    pub band: f64,
    /// The judge's renders, beside the budget.
    pub renders: usize,
}

/// What create returned (`returned`, lane SEL): written with `pick`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReturnedRecord {
    /// The rule that chose it: `objective` or `held-out`.
    pub by: String,
    /// The branch.
    pub branch: usize,
    /// For an earlier checkpoint, the latest mark it was archived at; `null` for a final candidate.
    pub mark: Option<usize>,
    /// Its objective distance.
    pub distance: Option<f64>,
}

/// The model a job drew starts from (`settings.model`, lane MS). The starts themselves are recorded as patches with
/// [`Provenance::Model`], so a replay needs neither the model file nor inference; these say which file and which
/// input made them, and let anyone check that inference gave the same bits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelRecord {
    /// The model's id (the header's; what each start's provenance names).
    pub id: String,
    /// The model file's SHA-256 as its header defines it (`ModelPack::sha256`: the whole file with the hash's own 32
    /// bytes read as zeros), so it differs from `sha256sum` of the file (the pilot's are `75bbf2fc…` and
    /// `703aa45f…`).
    pub sha256: String,
    /// `ModelInput::sha256`: the model input's hash (feature set 1, computed from the intake before any override);
    /// `null` when the input could not be computed (a silent window), and the model proposed nothing.
    pub input_sha256: Option<String>,
    /// `Outputs::sha256`: the hash of everything the net output (the golden a model file pins); `null` when it did
    /// not run.
    pub outputs_sha256: Option<String>,
    /// Kₘ: the hypotheses the model gives per inference.
    pub hypotheses: usize,
    /// The hypotheses dropped, in hypothesis order, with why (a non-finite value or confidence, a decode error).
    #[serde(default)]
    pub dropped: Vec<DroppedRecord>,
    /// The model's output layout (lane CRE, S2b; additive): `2` for an S2b model. Absent for layout 1, the only
    /// layout before S2b, so a v0-b record reads byte for byte as before; reads back as `None` (layout 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<u16>,
    /// The decode that made the hypotheses into starts (lane CRE, S2b; additive; `scalar`,
    /// [`DECODE_SCALAR`](super::schedule::DECODE_SCALAR)), written with `layout`; absent: `scalar`, layout 1's only
    /// decode. The joint decode is `settings.joint`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decode: Option<String>,
}

/// A hypothesis that did not become a start.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DroppedRecord {
    /// Which of the Kₘ.
    pub hypothesis: usize,
    /// Why: `confidence_non_finite`, or a decode error's code (`hypothesis_non_finite`, `hypothesis_rekey`, …).
    pub code: String,
}

/// One start.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StartRecord {
    /// Its index.
    pub index: usize,
    /// Where it came from.
    pub provenance: Provenance,
    /// The start patch.
    pub patch: PatchFile,
    /// Its screening distance, when screened.
    pub screen_distance: Option<f64>,
    /// The branch it became, or `null` if screened out.
    pub branch: Option<usize>,
}

/// One candidate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CandidateRecord {
    /// The branch.
    pub branch: usize,
    /// Its start's index.
    pub start: usize,
    /// Where the start came from.
    pub provenance: Provenance,
    /// The refined patch.
    pub patch: PatchFile,
    /// Its distance.
    pub distance: Option<f64>,
    /// The proposal's distance.
    pub proposal_distance: Option<f64>,
    /// Where it stands.
    pub state: CandidateState,
    /// The last rung it took part in.
    pub rung: usize,
    /// Renders its search used.
    pub renders: usize,
    /// CMA-ES runs begun.
    pub runs: usize,
    /// One step per round it took part in.
    pub trace: Vec<StepRecord>,
}

/// One branch step.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct StepRecord {
    /// The round.
    pub round: usize,
    /// The branch's renders.
    pub renders: usize,
    /// The job's renders.
    pub job_renders: usize,
    /// The branch's best distance.
    pub best: Option<f64>,
}

/// One round.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoundRecord {
    /// Its number.
    pub round: usize,
    /// The job's renders after it.
    pub renders: usize,
    /// Its rung (`null` for the screening round).
    pub rung: Option<usize>,
    /// The branches (or starts) that evaluated a batch in it.
    pub live: usize,
    /// Seconds since the job started when the round ended, stamped by the shell (the solver reads no clock).
    pub seconds: Option<f64>,
}

/// `enth.create/1` (see the [module docs](self)).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CreateRecord {
    /// `"enth.create/1"`.
    pub schema: String,
    /// What the job was given.
    pub input: InputRecord,
    /// FE's intake report, whole (absent when the target did not come from the intake). Read leniently: a report
    /// this build cannot read (a newer intake's) reads as absent rather than refusing the record.
    #[serde(default, deserialize_with = "lenient_intake")]
    pub intake: Option<IntakeReport>,
    /// How it ran.
    pub settings: SettingsRecord,
    /// Every start, as a patch.
    pub starts: Vec<StartRecord>,
    /// The K candidates, in branch order.
    pub candidates: Vec<CandidateRecord>,
    /// Every round.
    pub rounds: Vec<RoundRecord>,
    /// Renders used.
    pub renders: usize,
    /// Why it ended.
    pub stop: CreateStop,
    /// The best candidate's index in `candidates`.
    pub best: Option<usize>,
    /// Notices.
    pub notes: Vec<String>,
    /// The checkpoint archive (lane SEL, additive; absent when no mark was reached).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub archive: Vec<CheckpointRecord>,
    /// The held-out pick (lane SEL, additive; absent when the shell did not judge the result).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pick: Option<PickRecord>,
    /// What create returned (lane SEL, additive; written with `pick`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub returned: Option<ReturnedRecord>,
}

/// What a record needs besides the result: the job's inputs. The settings come from the result (what the job ran
/// under), never from here.
#[derive(Clone, Copy, Debug)]
pub struct RecordContext<'a> {
    /// The target.
    pub target: &'a Target,
    /// Its analysis.
    pub analysis: &'a Analysis,
    /// The intake's report, when the target came from the intake ([`Target::from_intake`]).
    pub intake: Option<&'a IntakeReport>,
    /// The objective's metric id.
    pub objective: &'a str,
    /// The bank, when one was used.
    pub bank: Option<&'a Bank>,
    /// The templates' names.
    pub templates: &'a [String],
}

impl CreateRecord {
    /// [`CreateRecord::new`] of a job the shell passed the S2a bank `s2a` (lane CRE, S2b: `Portfolio::build_with`):
    /// `settings.bank_s2a` names it, with the neighbours the job asked of it. `None` is [`CreateRecord::new`].
    #[must_use]
    pub fn new_with_s2a(
        result: &CreateResult,
        ctx: &RecordContext<'_>,
        s2a: Option<&v2::Bank>,
    ) -> CreateRecord {
        let mut record = CreateRecord::new(result, ctx);
        record.settings.bank_s2a = s2a.map(|b| S2aBankRecord::new(b, result.cfg.s2a_neighbours));
        record
    }

    /// The record of `result` (rounds unstamped: the shell fills `rounds[i].seconds`).
    #[must_use]
    pub fn new(result: &CreateResult, ctx: &RecordContext<'_>) -> CreateRecord {
        let t = ctx.target;
        let cfg = &result.cfg;
        CreateRecord {
            schema: SCHEMA.to_owned(),
            input: InputRecord {
                audio_sha256: hex(&ctx.analysis.audio_sha256),
                features_sha256: hex(&ctx.analysis.features_sha256),
                sample_rate: t.sample_rate,
                frames: t.audio.len(),
                render_seed: t.render_seed,
                perf: PerfRecord {
                    key: t.perf.key,
                    velocity: t.perf.velocity,
                    on_s: t.perf.on_s,
                    hold_s: t.perf.hold_s,
                    duration_s: t.perf.duration_s,
                    f0_hz: t.perf.f0_hz,
                },
                bandwidth_hz: t.bandwidth_hz,
                noise_floor_dbfs: t.noise_floor_dbfs,
            },
            intake: ctx.intake.cloned(),
            settings: SettingsRecord {
                k: cfg.k,
                budget: cfg.budget,
                seed: cfg.seed,
                neighbours: cfg.neighbours,
                min_spread: cfg.min_spread,
                lambda: cfg.lambda,
                stop_at: cfg.stop_at,
                first_rung: cfg.first_rung,
                eta: cfg.eta,
                finalists: cfg.finalists,
                objective: ctx.objective.to_owned(),
                embedding: EMBEDDING_ID.to_owned(),
                bank: ctx.bank.map(|b| BankRecord {
                    sha256: hex(&b.sha256()),
                    entries: b.len(),
                    generator: b.header().generator,
                }),
                bank_s2a: None,
                mode: (cfg.mode != CreateMode::Flash).then(|| cfg.mode.id().to_owned()),
                templates: ctx.templates.to_vec(),
                model: None,
                model_cap: result
                    .starts
                    .iter()
                    .any(|s| matches!(s.provenance, Provenance::Model { .. }))
                    .then_some(cfg.model_cap),
                archive_from: (cfg.archive_from != CreateCfg::default().archive_from)
                    .then_some(cfg.archive_from),
                tie_band: cfg.tie_band.is_on().then(|| cfg.tie_band.width()),
                select: (cfg.select != Select::Objective).then(|| cfg.select.id().to_owned()),
                pick: (cfg.pick != PickCfg::default()).then(|| PickSettingsRecord {
                    members: cfg.pick.members.iter().map(|m| m.id().to_owned()).collect(),
                    pool: cfg.pick.pool.id().to_owned(),
                }),
                joint: (!cfg.joint.is_off()).then(|| cfg.joint.id()),
                reach: (!cfg.reach.is_off()).then_some(ReachSettingsRecord {
                    intervals: cfg.reach.intervals,
                    mixed: cfg.reach.mixed,
                    spread: cfg.reach.spread,
                }),
            },
            starts: result
                .starts
                .iter()
                .enumerate()
                .map(|(index, s)| StartRecord {
                    index,
                    provenance: s.provenance.clone(),
                    patch: s.patch.to_file(),
                    screen_distance: s.screen_distance,
                    branch: s.branch,
                })
                .collect(),
            candidates: result
                .candidates
                .iter()
                .map(|c| CandidateRecord {
                    branch: c.branch,
                    start: c.start,
                    provenance: c.provenance.clone(),
                    patch: c.patch.to_file(),
                    distance: finite(c.distance),
                    proposal_distance: c.proposal_distance.and_then(finite),
                    state: c.state,
                    rung: c.rung,
                    renders: c.renders,
                    runs: c.runs,
                    trace: c.trace.iter().map(step_record).collect(),
                })
                .collect(),
            rounds: result
                .rounds
                .iter()
                .map(|r| RoundRecord {
                    round: r.round,
                    renders: r.renders,
                    rung: r.rung,
                    live: r.live,
                    seconds: None,
                })
                .collect(),
            renders: result.renders,
            stop: result.stop,
            best: result.best().map(|c| c.branch),
            notes: result.notes.clone(),
            archive: archive_records(&result.archive),
            pick: result.pick.as_ref().map(|p| PickRecord {
                rule: p.rule.to_owned(),
                members: p.members.iter().map(|m| m.id().to_owned()).collect(),
                pool: p.kind.id().to_owned(),
                window_s: p.window_s,
                entries: p
                    .pool
                    .iter()
                    .zip(&p.scores)
                    .zip(&p.rank_sum)
                    .map(|((e, sc), &rank_sum)| PickEntryRecord {
                        branch: e.branch,
                        marks: e.marks.clone(),
                        last: e.last,
                        distance: finite(e.distance),
                        scores: sc.map(finite),
                        rank_sum,
                    })
                    .collect(),
                order: p.order.clone(),
                chosen: p.chosen,
                disagrees: p.disagrees,
                earlier: p.earlier,
                steps: p.steps,
                steps_worse: p.steps_worse,
                band: p.band,
                renders: p.renders,
            }),
            returned: result.pick.as_ref().and(result.returned()).map(|r| {
                let mark = if r.earlier {
                    result
                        .pick
                        .as_ref()
                        .and_then(|p| p.chosen().marks.last().copied())
                } else {
                    None
                };
                ReturnedRecord {
                    by: r.by.id().to_owned(),
                    branch: r.branch,
                    mark,
                    distance: finite(r.distance),
                }
            }),
        }
    }

    /// The archive as checkpoints, each patch rebuilt (a `null` patch is the branch's previous one).
    ///
    /// # Errors
    /// The first patch file that does not load in this build.
    pub fn archive(&self) -> Result<Vec<Checkpoint>, Invalid> {
        let mut last: Vec<Option<Patch>> = Vec::new();
        let mut out = Vec::with_capacity(self.archive.len());
        for c in &self.archive {
            if last.len() <= c.branch {
                last.resize(c.branch + 1, None);
            }
            let patch = match &c.patch {
                Some(f) => f.to_patch()?,
                None => match &last[c.branch] {
                    Some(p) => p.clone(),
                    None => continue,
                },
            };
            last[c.branch] = Some(patch.clone());
            out.push(Checkpoint {
                mark: c.mark,
                renders: c.renders,
                branch: c.branch,
                start: c.start,
                patch,
                distance: c.distance.unwrap_or(f64::INFINITY),
                branch_renders: c.branch_renders,
                pruned: c.pruned,
            });
        }
        Ok(out)
    }

    /// The settings the job ran under, its budget (the cap) included.
    #[must_use]
    pub fn cfg(&self) -> CreateCfg {
        let s = &self.settings;
        CreateCfg {
            k: s.k,
            budget: s.budget,
            seed: s.seed,
            neighbours: s.neighbours,
            min_spread: s.min_spread,
            // Absent (lane CRE): no S2a bank joined, so the count changed nothing; create's default.
            s2a_neighbours: s
                .bank_s2a
                .as_ref()
                .map_or(CreateCfg::default().s2a_neighbours, |b| b.neighbours),
            // Absent (lane CRE): flash, as every record before S2b ran.
            mode: s
                .mode
                .as_deref()
                .and_then(CreateMode::from_id)
                .unwrap_or_default(),
            lambda: s.lambda,
            stop_at: s.stop_at,
            first_rung: s.first_rung,
            eta: s.eta,
            finalists: s.finalists,
            // Absent: no model starts (the cap changes nothing; the default) or a record from before the cap.
            model_cap: s.model_cap.unwrap_or_else(|| {
                !self
                    .starts
                    .iter()
                    .any(|st| matches!(st.provenance, Provenance::Model { .. }))
            }),
            // Absent (lane SEL): create's defaults, which is also how a record from before S2b ran.
            archive_from: s.archive_from.unwrap_or(CreateCfg::default().archive_from),
            tie_band: s.tie_band.map_or(TieBand::Off, TieBand::Width),
            select: s
                .select
                .as_deref()
                .and_then(Select::from_id)
                .unwrap_or_default(),
            pick: s.pick.as_ref().map_or_else(PickCfg::default, |p| {
                let members: Vec<Measure> = p
                    .members
                    .iter()
                    .filter_map(|m| Measure::from_id(m))
                    .collect();
                PickCfg {
                    members: if members.is_empty() {
                        PickCfg::default().members
                    } else {
                        members
                    },
                    pool: PoolKind::from_id(&p.pool).unwrap_or_default(),
                }
            }),
            // Absent (lane JNT): today's decode.
            joint: s
                .joint
                .as_deref()
                .and_then(JointCfg::from_id)
                .unwrap_or_default(),
            // Absent (lane RCH): every step off, as every record before them ran.
            reach: s.reach.map_or(Reach::OFF, |r| Reach {
                intervals: r.intervals,
                mixed: r.mixed,
                spread: r.spread,
            }),
        }
    }

    /// The settings that replay the run whatever stopped it: [`cfg`](Self::cfg) with the budget set to the renders it
    /// used (the render-equivalent twin). The renders, rounds and candidates' patches and distances come back the
    /// same; the stop reads `budget` for a run a cap or a cancel ended, and a branch an exhausted run pruned after its
    /// last round can read `done`.
    #[must_use]
    pub fn replay_cfg(&self) -> CreateCfg {
        CreateCfg {
            budget: self.renders.max(1),
            ..self.cfg()
        }
    }

    /// The recorded starts, as a portfolio to replay (in their recorded order, with their provenance).
    ///
    /// # Errors
    /// The first start whose patch file does not load in this build.
    pub fn starts(&self) -> Result<Portfolio, Invalid> {
        let mut starts = Vec::with_capacity(self.starts.len());
        for s in &self.starts {
            let patch: Patch = s.patch.to_patch()?;
            starts.push(Start {
                patch,
                provenance: s.provenance.clone(),
            });
        }
        Ok(Portfolio {
            starts,
            notes: Vec::new(),
        })
    }
}

/// An intake report, or nothing when it is absent, `null` or not one this build reads.
fn lenient_intake<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<IntakeReport>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Maybe {
        Report(Box<IntakeReport>),
        Other(serde::de::IgnoredAny),
    }
    Ok(match Maybe::deserialize(d)? {
        Maybe::Report(r) => Some(*r),
        Maybe::Other(_) => None,
    })
}

/// The archive's records: each branch's patch written at its first mark and again only when it changed.
fn archive_records(archive: &[Checkpoint]) -> Vec<CheckpointRecord> {
    let mut last: Vec<Option<&Patch>> = Vec::new();
    archive
        .iter()
        .map(|c| {
            if last.len() <= c.branch {
                last.resize(c.branch + 1, None);
            }
            let same = last[c.branch].is_some_and(|p| *p == c.patch);
            last[c.branch] = Some(&c.patch);
            CheckpointRecord {
                mark: c.mark,
                renders: c.renders,
                branch: c.branch,
                start: c.start,
                patch: (!same).then(|| c.patch.to_file()),
                distance: finite(c.distance),
                branch_renders: c.branch_renders,
                pruned: c.pruned,
            }
        })
        .collect()
}

fn step_record(s: &BranchStep) -> StepRecord {
    StepRecord {
        round: s.round,
        renders: s.renders,
        job_renders: s.job_renders,
        best: finite(s.best),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The wire names of `enth.create/1`'s enums and small records: a change here is a schema change.
    #[test]
    fn the_wire_names_are_pinned() {
        let provenance = vec![
            Provenance::Heuristic,
            Provenance::Template {
                name: "pluck_1osc".to_owned(),
            },
            Provenance::Knn {
                rank: 0,
                bank_index: 1234,
                seed: 987_654_321,
                difficulty: 100,
                musical: 50,
                embedding_distance: 0.75,
            },
            Provenance::Model {
                model: "propose-v0".to_owned(),
                hypothesis: 3,
                confidence: Some(0.5),
            },
            Provenance::Unknown,
        ];
        insta::assert_json_snapshot!("provenance", provenance);
        let states = (
            [
                CandidateState::Proposed,
                CandidateState::Searching,
                CandidateState::Done,
                CandidateState::Pruned,
                CandidateState::Unknown,
            ],
            [
                CreateStop::Budget,
                CreateStop::Cancelled,
                CreateStop::Exhausted,
                CreateStop::Goal,
                CreateStop::Unknown,
            ],
        );
        insta::assert_json_snapshot!("states", states);
        let round = RoundRecord {
            round: 2,
            renders: 300,
            rung: Some(0),
            live: 8,
            seconds: Some(4.5),
        };
        let step = StepRecord {
            round: 2,
            renders: 40,
            job_renders: 300,
            best: Some(0.4),
        };
        insta::assert_json_snapshot!("round_and_step", (round, step));
        assert_eq!(SCHEMA, "enth.create/1");
    }

    /// Lane SEL's additions to `enth.create/1`: a change here is a schema change.
    #[test]
    fn the_selection_wire_names_are_pinned() {
        let checkpoint = CheckpointRecord {
            mark: 500,
            renders: 498,
            branch: 1,
            start: 3,
            patch: None,
            distance: Some(0.25),
            branch_renders: 120,
            pruned: true,
        };
        let pick = PickRecord {
            rule: "rank-sum/1".to_owned(),
            members: vec!["sot/1".to_owned(), "rms-env/1".to_owned()],
            pool: "trajectory".to_owned(),
            window_s: 4.5,
            entries: vec![PickEntryRecord {
                branch: 1,
                marks: vec![250, 500],
                last: false,
                distance: Some(0.25),
                scores: [Some(1.5), Some(0.5), None, Some(2.0)],
                rank_sum: 3,
            }],
            order: vec![0],
            chosen: 0,
            disagrees: true,
            earlier: true,
            steps: 2,
            steps_worse: 1,
            band: 0.0,
            renders: 1,
        };
        let returned = ReturnedRecord {
            by: "held-out".to_owned(),
            branch: 1,
            mark: Some(500),
            distance: Some(0.25),
        };
        let settings = PickSettingsRecord {
            members: vec!["sot/1".to_owned()],
            pool: "all".to_owned(),
        };
        insta::assert_json_snapshot!("selection", (checkpoint, pick, returned, settings));
    }

    /// Lane CRE's additions to `enth.create/1` (S2b): a change here is a schema change.
    #[test]
    fn the_s2b_create_wire_names_are_pinned() {
        let start = Provenance::KnnS2a {
            rank: 2,
            bank_index: 4321,
            key: 98_765,
            stratum: 3,
            structure: "osc1+wt1+dist1 pm lfo".to_owned(),
            embedding_distance: 0.5,
        };
        assert_eq!(start.kind(), "knn_s2a");
        let bank = S2aBankRecord {
            sha256: "20".repeat(32),
            entries: 20_000,
            ds2: 1,
            template: 1,
            layout: 2,
            neighbours: 16,
        };
        let model = ModelRecord {
            id: "propose-v1".to_owned(),
            sha256: "ab".repeat(32),
            input_sha256: None,
            outputs_sha256: None,
            hypotheses: 8,
            dropped: Vec::new(),
            layout: Some(2),
            decode: Some(super::super::schedule::DECODE_SCALAR.to_owned()),
        };
        let modes: Vec<&str> = CreateMode::ALL.iter().map(|m| m.id()).collect();
        insta::assert_json_snapshot!("s2b_create", (start, bank, model, modes));
    }
}
