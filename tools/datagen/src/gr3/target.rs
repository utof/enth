//! A GR3 synth target: its patch, the performance it is heard and scored through, its upload, its scorers and its
//! oracle template (arm D).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;

use enth_analysis::distance::mfcc_mse;
use enth_analysis::features::{FeatureCfg, FeatureExtractor, Features};
use enth_analysis::heldout::{self, HeldOut, HeldOutCfg, Measure};
use enth_challenge::code::ChallengeCode;
use enth_challenge::model::{Phrase, PhraseNote, SCORING_SAMPLE_RATE, SCORING_SEED};
use enth_challenge::patch_round::moved_params;
use enth_challenge::random::{self, Visibility, observable};
use enth_challenge::score::sound::{GUARD_PITCH_CT, GUARD_WAVE, SoundPrepared, SoundV1};
use enth_challenge::score::structure::{self, StructureV1};
use enth_challenge::score::{Component, ComponentKind, Scorer, SoundScore};
use enth_challenge::v2::InlinePatch;
use enth_challenge::{
    Challenge, PhraseId, PreparedRound, ScoringSpec, Start, Target as ChallengeTarget,
    TargetContext, prepare_round, score_round,
};
use enth_patch::{ModuleKind, Op, ParamAddr, Patch, apply, apply_all};
use enth_render::{RenderSpec, render};
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::job::{Kind, TargetJob};

/// The strata clause 1 reports apart (docs/gr3.md): `create` plays one note in every arm, so the generator's
/// two-note phrases (octave and legato pairs) are their own stratum (the F1s judge).
pub fn stratum(kind: Kind, phrase: Option<u16>) -> &'static str {
    match (kind, phrase) {
        (Kind::Preset, _) => "preset",
        (Kind::Generator, Some(1) | None) => "gen-1note",
        (Kind::Generator, Some(_)) => "gen-2note",
    }
}

/// The SHA-256 of a patch's compact JSON (`Patch::to_json`): what a record keeps instead of the patch.
pub fn patch_sha256(p: &Patch) -> String {
    hex(&Sha256::digest(p.to_json().as_bytes()))
}

fn hex(bytes: &[u8]) -> String {
    enth_solver::create::record::hex(bytes)
}

/// A target, built and checked.
pub struct Gr3Target {
    /// Its id.
    pub id: String,
    /// The target patch.
    pub patch: Patch,
    /// The performance it is heard through and scored through: the code's phrase, or the preset's one note.
    pub phrase: &'static Phrase,
    /// The generator spec (generator targets): the game's own round scores them.
    spec: Option<enth_challenge::RandomSpec>,
    /// Its stratum.
    pub stratum: &'static str,
}

/// A preset's performance as a one-note phrase. Phrases hold `'static` notes; a run builds a few dozen, so leaking
/// them is the simple way.
fn one_note(key: u8, velocity: u8, hold_ms: u32, length_ms: u32) -> &'static Phrase {
    let notes: &'static [PhraseNote] = Box::leak(Box::new([PhraseNote {
        key,
        velocity,
        start_ms: 0,
        hold_ms,
    }]));
    Box::leak(Box::new(Phrase { notes, length_ms }))
}

impl Gr3Target {
    /// Build `t`: regenerate a code and check its fingerprint and phrase, or read a preset file and check its
    /// SHA-256.
    pub fn build(t: &TargetJob) -> Result<Gr3Target, String> {
        match t.kind {
            Kind::Generator => {
                let code = t
                    .code
                    .as_deref()
                    .ok_or("a generator target needs its code")?;
                let c = ChallengeCode::decode(code).map_err(|e| format!("code {code}: {e}"))?;
                let spec = *c.spec();
                let g = random::target(&spec).map_err(|e| format!("code {code}: {e}"))?;
                let fp = g.fingerprint.to_hex();
                if let Some(want) = &t.fingerprint
                    && !want.eq_ignore_ascii_case(&fp)
                {
                    return Err(format!(
                        "code {code} regenerates to fingerprint {fp}, but the manifest lists {want}: refusing a moved target"
                    ));
                }
                if let Some(want) = t.phrase
                    && want != g.phrase.0
                {
                    return Err(format!(
                        "code {code} plays phrase {}, but the manifest lists {want}",
                        g.phrase.0
                    ));
                }
                Ok(Gr3Target {
                    id: t.id.clone(),
                    phrase: g.phrase(),
                    stratum: stratum(t.kind, Some(g.phrase.0)),
                    patch: g.patch,
                    spec: Some(spec),
                })
            }
            Kind::Preset => {
                let path = t.file.as_ref().ok_or("a preset target needs its file")?;
                let bytes =
                    fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
                let sha = hex(&Sha256::digest(&bytes));
                if let Some(want) = &t.sha256
                    && !want.eq_ignore_ascii_case(&sha)
                {
                    return Err(format!(
                        "{} has SHA-256 {sha}, but the manifest lists {want}: refusing a moved target",
                        path.display()
                    ));
                }
                let text = String::from_utf8(bytes)
                    .map_err(|_| format!("{} is not UTF-8", path.display()))?;
                let patch = enth_patch::file::load(&text)
                    .map_err(|e| format!("{} does not load: {e}", path.display()))?
                    .patch;
                let p = t.perf.ok_or("a preset target needs its performance")?;
                Ok(Gr3Target {
                    id: t.id.clone(),
                    patch,
                    phrase: one_note(p.key, p.velocity, p.hold_ms, p.length_ms),
                    spec: None,
                    stratum: stratum(t.kind, None),
                })
            }
        }
    }

    /// The key the target's performance plays first: what the intake's key is compared with (FE's key is "the first
    /// of several notes").
    pub fn true_key(&self) -> u8 {
        self.phrase.notes.first().map_or(48, |n| n.key)
    }

    /// The upload: the target patch through its performance at 48 kHz with the default render seed (the scoring
    /// seed), mono.
    pub fn upload(&self) -> Result<Vec<f32>, String> {
        render_mid(&self.patch, self.phrase)
    }

    /// The scorers, prepared once (a couple of dozen renders; a generator target prepares `sound/1` a second time on
    /// the round's own context, for the families' split and render below).
    pub fn scorer(&self) -> Result<Gr3Scorer, String> {
        let upload = self.upload()?;
        let target_features = features(&upload);
        let (kind, sound) = if let Some(spec) = &self.spec {
            let round = prepare_round(spec).map_err(|e| format!("{}: the round: {e}", self.id))?;
            // The round's own context, as `prepare_round` builds it: the same `sound/1` preparation the round's
            // scorer holds (its matcher, nuisance floor, guard floors and JND scale), which the round keeps opaque.
            let ctx = TargetContext {
                challenge: round.challenge(),
                target: round.target(),
                start: round.start(),
                phrase: round.phrase(),
                randomized: round.params(),
            };
            let sound = SoundV1
                .prepare(&ctx)
                .map_err(|e| format!("{}: sound/1: {e}", self.id))?;
            (ScorerKind::Round(Box::new(round)), sound)
        } else {
            let start = random::start(0).map_err(|e| e.to_string())?;
            let randomized = moved_params(&self.patch, self.phrase);
            let challenge = Challenge::new(
                ChallengeTarget::Patch(InlinePatch::new(self.patch.clone())),
                Start::Template { template: 0 },
                PhraseId(1),
                ScoringSpec::recreate(0),
            );
            let ctx = TargetContext {
                challenge: &challenge,
                target: &self.patch,
                start: &start,
                phrase: self.phrase,
                randomized: &randomized,
            };
            let sound = SoundV1
                .prepare(&ctx)
                .map_err(|e| format!("{}: sound/1: {e}", self.id))?;
            let structure = StructureV1
                .prepare(&ctx)
                .map_err(|e| format!("{}: structure/1: {e}", self.id))?;
            (ScorerKind::Hand(Box::new(structure)), sound)
        };
        let mut held = HeldOut::new(HeldOutCfg {
            sample_rate: f64::from(SCORING_SAMPLE_RATE),
            ..HeldOutCfg::default()
        });
        let target_clip = held.prepare(&upload);
        Ok(Gr3Scorer {
            kind,
            phrase: self.phrase,
            target_features,
            nuisance: nuisance_of(&self.patch, self.phrase),
            sound,
            held: RefCell::new(held),
            target_clip,
        })
    }

    /// Arm D's oracle template: the target's own structure (its modules, their enable flags, its routes and their
    /// depths) with every parameter its performance reveals set to the catalogue default, so the search starts from
    /// the right topology and none of the right values.
    pub fn oracle_template(&self) -> Result<Patch, String> {
        let mask = observable(&self.patch, self.phrase);
        let ops: Vec<Op> = mask
            .observable_params()
            .filter_map(|addr| {
                let spec = self.patch.spec(addr)?;
                Some(Op::SetParam {
                    addr: addr.clone(),
                    value: spec.default,
                })
            })
            .collect();
        let mut p = self.patch.clone();
        apply_all(&mut p, &ops).map_err(|e| format!("{}: the oracle template: {e}", self.id))?;
        Ok(p)
    }
}

/// `patch` with every enabled oscillator's and wavetable oscillator's `semi` moved by `semis` (clamped, through ops):
/// the rule `enth_solver::nearest` transposes a neighbour by, plus `wt` (S2a lane TPL: a created patch with a `wt`
/// carrier was otherwise judged an octave or more off whenever the register shift was not 0; no target or bank entry
/// of the existing sets has a `wt`, so their scores do not move). The kit uses it to judge a candidate **as played at the note
/// create inferred**: a candidate searched at key `k_inferred` and scored through the target's performance (which
/// starts on `k_true`) is first moved by `k_inferred − k_true`, because one note cannot tell the key from the
/// oscillators' tuning (a target whose oscillators sit an octave down sounds like the key an octave lower, and the
/// intake rightly reports that). Every arm is judged the same way; the raw score is recorded beside it.
pub fn transpose(patch: &Patch, semis: i32) -> Patch {
    let mut p = patch.clone();
    if semis == 0 {
        return p;
    }
    let addrs: Vec<ParamAddr> = p
        .generators
        .iter()
        .filter(|m| m.enabled && matches!(m.kind, ModuleKind::Osc | ModuleKind::Wt))
        .filter_map(|m| ParamAddr::module(m.id.clone(), "semi").ok())
        .collect();
    for addr in addrs {
        let (Some(spec), Some(v)) = (p.spec(&addr), p.value(&addr)) else {
            continue;
        };
        let value = spec.clamp(v + semis as f32);
        let _ = apply(&mut p, Op::SetParam { addr, value });
    }
    p
}

fn render_mid(patch: &Patch, phrase: &Phrase) -> Result<Vec<f32>, String> {
    render(
        patch,
        &phrase.performance(),
        &RenderSpec::new(SCORING_SAMPLE_RATE, SCORING_SEED),
    )
    .map(|o| o.mid())
    .map_err(|e| format!("render: {e}"))
}

fn features(mid: &[f32]) -> Features {
    FeatureExtractor::new(FeatureCfg {
        sample_rate: f64::from(SCORING_SAMPLE_RATE),
        ..FeatureCfg::default()
    })
    .extract(mid)
}

/// The target's nuisance parameters (phase modes, start phases, seeds) and their values: what `sound/1` gives the
/// answer before it renders it (`enth_challenge::score::sound`'s private `nuisance_of`, the same rule).
fn nuisance_of(target: &Patch, phrase: &Phrase) -> Vec<(ParamAddr, f32)> {
    observable(target, phrase)
        .params()
        .filter(|(_, v)| *v == Visibility::Nuisance)
        .filter_map(|(a, _)| Some((a.clone(), target.value(a)?)))
        .collect()
}

/// `p` with the target's value at each nuisance address it has (`sound/1`'s private `with_nuisance`, the same rule).
fn with_nuisance(mut p: Patch, nuisance: &[(ParamAddr, f32)]) -> Patch {
    for (addr, value) in nuisance {
        if p.value(addr).is_some_and(|v| v != *value) {
            let _ = apply(
                &mut p,
                Op::SetParam {
                    addr: addr.clone(),
                    value: *value,
                },
            );
        }
    }
    p
}

enum ScorerKind {
    /// A generator target: the game's own round (`prepare_round`, `score_round`).
    Round(Box<PreparedRound>),
    /// A preset: `structure/1` prepared on a hand-made context through its one-note performance (the parameters it
    /// moved off their defaults, as `enth compare --target` compares); `sound/1` is [`Gr3Scorer::sound`].
    Hand(Box<structure::Prepared>),
}

/// The scorers of one target.
pub struct Gr3Scorer {
    kind: ScorerKind,
    phrase: &'static Phrase,
    target_features: Features,
    /// The target's nuisance parameters and values (`sound/1`'s rule).
    nuisance: Vec<(ParamAddr, f32)>,
    /// `sound/1` prepared on the target: a preset's scorer, and for a generator target the same preparation as its
    /// round's (the guard's floors and the module pairing the families read).
    sound: SoundPrepared,
    /// Lane HOM's extractor (one per scorer: scoring is sequential).
    held: RefCell<HeldOut>,
    /// The target's render, prepared for HOM's measures.
    target_clip: heldout::Clip,
}

/// What a patch scores against the target.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct ScoreOut {
    /// `sound/1` %.
    pub percent: f64,
    /// `sound/1`'s distance in JND units.
    pub jnd: f64,
    /// `sound/1`'s raw metric v1.1 distance.
    pub distance: f64,
    /// `sound/1` % at or above 90.
    pub passed: bool,
    /// `structure/1` %.
    pub structure: f64,
    /// The independent metric no arm optimises: MFCC mean squared error between the two scoring renders.
    pub mfcc: f64,
}

/// The pass mark (`sound/1` %).
pub const PASS_MARK: f64 = 90.0;

/// Family A's id: `sound/1`'s log-mel part alone (metric v1.1 net of the floor, in the target's JND), the objective's
/// kin (docs/s2b-eval.md, "The measures").
pub const LOGMEL_JND: &str = "logmel-jnd";
/// `sound/1`'s pitch term (JND): the pitch difference beyond the target's own floor, in units of 25 ct.
pub const PITCH_JND: &str = "pitch-jnd";
/// `sound/1`'s odd-share term (JND): the odd-harmonic share difference beyond the target's floor, in units of 0.25.
pub const ODD_JND: &str = "odd-jnd";

/// The families' ids in record order: `sound/1`'s split (A, the pitch term, the odd-share term; they add up to
/// `sound/1`'s JND), then lane HOM's four held-out measures (B `mfcc-dtw/1`, C `sot/1` and `rms-env/1`, the
/// experimental `modspec/1`).
pub fn family_ids() -> Vec<&'static str> {
    let mut v = vec![LOGMEL_JND, PITCH_JND, ODD_JND];
    v.extend(Measure::ALL.iter().map(|m| m.id()));
    v
}

/// A checkpoint's families, by id (`None`: not finite).
pub type Families = BTreeMap<&'static str, Option<f64>>;

/// One guard term of `sound/1` (its `guard`'s rule): `max(0, |answer − target| − floor) / unit` when both readings
/// exist, else 0.
fn guard_term(c: Option<&Component>, floor: f64, unit: f64) -> f64 {
    match c.map(|c| (c.target, c.answer)) {
        Some((Some(t), Some(a))) => ((a - t).abs() - floor).max(0.0) / unit,
        _ => 0.0,
    }
}

impl Gr3Scorer {
    /// Score `answer`.
    pub fn score(&self, answer: &Patch) -> Result<ScoreOut, String> {
        self.score_sound(answer).map(|(out, _)| out)
    }

    /// Score `answer` and keep `sound/1`'s own score (the families split it).
    fn score_sound(&self, answer: &Patch) -> Result<(ScoreOut, SoundScore), String> {
        let (sound, structure) = match &self.kind {
            ScorerKind::Round(round) => {
                let r = score_round(round, answer).map_err(|e| format!("score: {e}"))?;
                (r.sound, r.structure.percent)
            }
            ScorerKind::Hand(h) => {
                let s = SoundV1
                    .score(&self.sound, answer)
                    .map_err(|e| format!("sound/1: {e}"))?;
                let st = StructureV1
                    .score(h, answer)
                    .map_err(|e| format!("structure/1: {e}"))?;
                (s, st.percent)
            }
        };
        let mfcc = mfcc_mse(
            &self.target_features,
            &features(&render_mid(answer, self.phrase)?),
        );
        Ok((
            ScoreOut {
                percent: sound.percent,
                jnd: sound.jnd,
                distance: sound.distance,
                passed: sound.percent >= PASS_MARK,
                structure,
                mfcc,
            },
            sound,
        ))
    }

    /// Score `answer` and measure its families (docs/s2b-eval.md, "The measures"): `sound/1`'s JND split into its
    /// log-mel part (family A), its pitch term and its odd-share term, and lane HOM's four held-out measures, each
    /// **on the two renders `sound/1` hears**: the target through its performance, and the answer with its modules
    /// paired onto the target's ids and the target's nuisance values, through the same performance, both
    /// loudness-matched by `HeldOut::prepare`. None of them is a term of any search objective (rule 12).
    pub fn score_with_families(&self, answer: &Patch) -> Result<(ScoreOut, Families), String> {
        let (out, sound) = self.score_sound(answer)?;
        let comp = |k: ComponentKind| sound.components.iter().find(|c| c.kind == k);
        let (pitch_floor, wave_floor) = self.sound.guard_floors();
        let logmel = enth_challenge::calibrate::jnd(sound.distance, sound.floor, sound.scale);
        let pitch = guard_term(comp(ComponentKind::Pitch), pitch_floor, GUARD_PITCH_CT);
        let odd = guard_term(comp(ComponentKind::Harmonics), wave_floor, GUARD_WAVE);
        let heard = with_nuisance(self.sound.scoring_patch(answer), &self.nuisance);
        let clip = self
            .held
            .borrow_mut()
            .prepare(&render_mid(&heard, self.phrase)?);
        let finite = |x: f64| x.is_finite().then_some(x);
        let mut f: Families = BTreeMap::new();
        f.insert(LOGMEL_JND, finite(logmel));
        f.insert(PITCH_JND, finite(pitch));
        f.insert(ODD_JND, finite(odd));
        for m in Measure::ALL {
            f.insert(m.id(), finite(m.distance(&self.target_clip, &clip)));
        }
        Ok((out, f))
    }
}
