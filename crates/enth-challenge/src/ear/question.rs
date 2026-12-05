//! **Owner: lane CV3** (Challenge v3, freeze point F1e). Pre-declared by lane S0e (R4/R5, freeze point F0e). The
//! reference is docs/ear.md, "Rendering and playback", and docs/challenge.md, "Challenge v3".
//!
//! An ear target becomes questions ([`prepare`]): each says what to play ([`Clip`]s), what to offer
//! ([`EarOption`]s), its answer key ([`EarKey`]) and the Review skill it trains. The keys come from the generators in
//! parameter space and integers, never from a render, so a set is judged ([`EarSet::judge`]) with no render.
//!
//! **What a clip is.** A parameter game's clip is a patch heard through the held phrase (the base, or the base with one
//! control moved: [`super::params`]). A music game's clip is a [`Stimulus`]: a timbre from the frozen pool, the
//! question's own notes and length, and an optional [`EqBand`]. Every clip renders offline at the scoring rate and
//! seed ([`Clip::render`]), about 15 to 30 ms each, and plays through the Target slot. **No engine change.**
//!
//! **The timbre pool `timbres-v1/`** is our own patches, frozen and append-only: an id is an index into
//! [`TIMBRES_V1`], and a file's bytes never change (a test pins each file's SHA-256), so a new timbre is a new id at
//! the end. Each is the starter (template 0) with a few values changed, polyphony 8, filter 1 in place (the band-pass
//! band sets it):
//!
//! | Id | Name | What |
//! | --- | --- | --- |
//! | 0 | sine | one harmonic through an open filter |
//! | 1 | saw low-pass | a saw through a 1.5 kHz low-pass |
//! | 2 | pluck | a saw whose low-pass closes fast after the attack, a decaying amp |
//! | 3 | organ table | the organ wavetable at mid position |
//! | 4 | pad | two detuned saws, soft low-pass, slow attack and release |
//! | 5 | noise click | a 30 ms burst of band-passed white noise (rhythms) |
//! | 6 | pink noise | sustained pink noise through an open filter (the band games' source; lane MUS's Frequency finder) |
//!
//! **The band.** [`EqBand`] is integers (a kind, Hz, centi-dB and thousandths of Q), so a question stays exact. A
//! band-pass band is the synth's own filter, Frequency finder's svf form: it sets the timbre's filter 1 to band-pass at
//! the band's frequency, with the resonance whose Q it names (`Q = 0.5 · 50^(resonance/100)`, docs/dsp/svf.md),
//! and the engine renders it. A peaking or shelf band is applied after the engine by `enth-dsp`'s offline RBJ biquad
//! (lane BQ, `enth-dsp/src/biquad.rs`, docs/dsp/biquad.md): [`Clip::render`] runs one section per channel over the
//! rendered clip, release tail included, with the band's integers turned to `f64` by one IEEE division each.
//!
//! **Level matching** (within 0.5 LU unless level is the cue, docs/ear.md) is playback's: [`crate::loudness`] measures
//! a rendered clip, and the shell sets the gains.

use core::fmt;

use enth_patch::{Op, ParamAddr, Patch};
use enth_render::{Performance, RenderOutput, RenderSpec};

use super::params::{self, DIAL_IT_IN, EAR_CHECK, EAR_CHECK_INTERVALS, SPOT_THE_CHANGE};
use super::scorers::{self, EarAnswer, EarKey, EarScore, EarScoreError};
use crate::model::{
    AnswerKind, Challenge, ChallengeError, PhraseId, PhraseNote, PhraseView, SCORING_SAMPLE_RATE,
    SCORING_SEED, ScoringSpec, Target,
};
use crate::v3::EarSpec;

/// A timbre id: an index into [`TIMBRES_V1`].
pub type TimbreId = u8;

/// Timbre 0: a sine.
pub const SINE: TimbreId = 0;
/// Timbre 1: a saw through a low-pass.
pub const SAW_LOW_PASS: TimbreId = 1;
/// Timbre 2: a pluck.
pub const PLUCK: TimbreId = 2;
/// Timbre 3: the organ wavetable.
pub const ORGAN: TimbreId = 3;
/// Timbre 4: a pad.
pub const PAD: TimbreId = 4;
/// Timbre 5: a noise-burst click.
pub const CLICK: TimbreId = 5;
/// Timbre 6: sustained pink noise.
pub const PINK_NOISE: TimbreId = 6;

/// The frozen, append-only timbre pool: (name, patch file), in id order.
pub const TIMBRES_V1: [(&str, &str); 7] = [
    ("sine", include_str!("timbres-v1/0-sine.patch.json")),
    (
        "saw low-pass",
        include_str!("timbres-v1/1-saw-lp.patch.json"),
    ),
    ("pluck", include_str!("timbres-v1/2-pluck.patch.json")),
    ("organ table", include_str!("timbres-v1/3-organ.patch.json")),
    ("pad", include_str!("timbres-v1/4-pad.patch.json")),
    ("noise click", include_str!("timbres-v1/5-click.patch.json")),
    ("pink noise", include_str!("timbres-v1/6-pink.patch.json")),
];

/// The lowest key a stimulus plays: C1 (MIDI 24).
pub const LOWEST_KEY: u8 = 24;
/// The highest key a stimulus plays: C7 (MIDI 96).
pub const HIGHEST_KEY: u8 = 96;
/// The most notes sounding at once.
pub const MAX_AT_ONCE: usize = 8;
/// The longest stimulus, in ms (the release tail included).
pub const MAX_LENGTH_MS: u32 = 10_000;
/// The most notes one stimulus holds.
pub const MAX_NOTES: usize = 64;

/// The timbre `id` as a patch, or `None` for an id this build's pool lacks (a newer build's).
pub fn timbre(id: TimbreId) -> Option<Patch> {
    let (_, text) = TIMBRES_V1.get(usize::from(id))?;
    // The pool's files load (tested); a failure here is a broken build, reported as a missing timbre.
    enth_patch::file::load(text).ok().map(|f| f.patch)
}

/// One EQ band of a question, in integers: **`enth-music`'s type** (the F1e review's M3: one `EqBand`, the one with
/// serde, which a question carries). The kind ([`EqKind`]), the centre (peak, band-pass) or corner (shelf) frequency,
/// 20 to 20,000 Hz; the gain in hundredths of a dB, ±2,400 (±24 dB), never 0 for a peak or a shelf (a flat band is no
/// band) and 0 for a band-pass; the quality factor in thousandths (1,414 is an octave-wide peak), 500 to 25,000 for a
/// band-pass (the svf's Q range), 100 to 25,000 otherwise. What this crate needs of it is [`BandExt`].
pub use enth_music::ear::{EqBand, EqKind};

/// What rendering needs of an [`EqBand`]: its values in real units, where it is applied, and the ranges above.
pub trait BandExt {
    /// The frequency in Hz.
    fn freq(&self) -> f32;
    /// The gain in dB (`gain_cdb / 100`, one IEEE division: the same bits everywhere).
    fn gain_db(&self) -> f32;
    /// The quality factor (`q_milli / 1000`).
    fn q(&self) -> f32;
    /// Whether the band is applied after the engine (a peak or a shelf: the biquad) rather than in the timbre.
    fn is_post(&self) -> bool;
    /// The svf resonance (%) whose Q is this band's: `100 · ln(2Q) / ln 50`, quantized as generator v1 quantizes
    /// (three significant digits), in 0 to 100.
    fn resonance(&self) -> f32;
    /// Check the ranges in [`EqBand`]'s docs.
    ///
    /// # Errors
    /// [`StimulusError::Band`] naming what is out of range.
    fn check(&self) -> Result<(), StimulusError>;
}

impl BandExt for EqBand {
    fn freq(&self) -> f32 {
        f32::from(self.freq_hz)
    }

    fn gain_db(&self) -> f32 {
        f32::from(self.gain_cdb) / 100.0
    }

    fn q(&self) -> f32 {
        f32::from(self.q_milli) / 1000.0
    }

    fn is_post(&self) -> bool {
        self.kind != EqKind::BandPass
    }

    fn resonance(&self) -> f32 {
        let q = f64::from(self.q_milli) / 1000.0;
        let r = 100.0 * libm::log(2.0 * q) / libm::log(50.0);
        crate::random::sig3(r.clamp(0.0, 100.0) as f32)
    }

    fn check(&self) -> Result<(), StimulusError> {
        let bad = |reason: String| Err(StimulusError::Band { reason });
        if !(20..=20_000).contains(&self.freq_hz) {
            return bad(format!("{} Hz is outside 20 Hz to 20 kHz", self.freq_hz));
        }
        if self.kind == EqKind::BandPass {
            if self.gain_cdb != 0 {
                return bad("a band-pass band has no gain".to_owned());
            }
            if !(500..=25_000).contains(&self.q_milli) {
                return bad(format!(
                    "a band-pass Q of {} is outside the svf's 0.5 to 25",
                    self.q()
                ));
            }
        } else {
            if self.gain_cdb == 0 || !(-2400..=2400).contains(&self.gain_cdb) {
                return bad(format!(
                    "a gain of {} dB (a peak or shelf boosts or cuts, at most 24 dB)",
                    self.gain_db()
                ));
            }
            if !(100..=25_000).contains(&self.q_milli) {
                return bad(format!("a Q of {} is outside 0.1 to 25", self.q()));
            }
        }
        Ok(())
    }
}

/// A music question's sound: a timbre, notes and a length, all integers, and an optional band.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Stimulus {
    /// The timbre ([`TIMBRES_V1`]).
    pub timbre: TimbreId,
    /// The notes, in start order (key C1 to C7, velocity 1 to 127, start and hold in ms).
    pub notes: Vec<PhraseNote>,
    /// The render's length in ms, the release tail included (at most 10 s).
    pub length_ms: u32,
    /// The band, if any.
    pub band: Option<EqBand>,
}

impl Stimulus {
    /// Check what docs/ear.md promises of every generated question: a timbre this build has (`code_too_new`
    /// otherwise), 1 to 64 notes within C1 to C7 with velocities 1 to 127, each held at least 1 ms and ending within
    /// the length, in start order, never two at once on one key, at most 8 at once, at most 10 s; a valid band.
    pub fn validate(&self) -> Result<(), StimulusError> {
        if usize::from(self.timbre) >= TIMBRES_V1.len() {
            return Err(StimulusError::TimbreTooNew {
                timbre: self.timbre,
            });
        }
        let bad = |reason: String| Err(StimulusError::Notes { reason });
        if self.length_ms == 0 || self.length_ms > MAX_LENGTH_MS {
            return bad(format!(
                "a length of {} ms (1 to {MAX_LENGTH_MS})",
                self.length_ms
            ));
        }
        if self.notes.is_empty() || self.notes.len() > MAX_NOTES {
            return bad(format!("{} notes (1 to {MAX_NOTES})", self.notes.len()));
        }
        for (i, n) in self.notes.iter().enumerate() {
            if !(LOWEST_KEY..=HIGHEST_KEY).contains(&n.key) {
                return bad(format!("note {i}: key {} is outside C1 to C7", n.key));
            }
            if n.velocity == 0 || n.velocity > 127 {
                return bad(format!("note {i}: velocity {}", n.velocity));
            }
            let end = n.start_ms.checked_add(n.hold_ms);
            if n.hold_ms == 0 || end.is_none_or(|e| e > self.length_ms) {
                return bad(format!("note {i} does not end within the clip"));
            }
            if i > 0 && self.notes[i - 1].start_ms > n.start_ms {
                return bad(format!("note {i} starts before note {}", i - 1));
            }
        }
        // At most 8 at once, and never two at once on one key: a sweep over the note-ons.
        for (i, n) in self.notes.iter().enumerate() {
            let sounding: Vec<&PhraseNote> = self.notes[..=i]
                .iter()
                .filter(|m| m.start_ms + m.hold_ms > n.start_ms)
                .collect();
            if sounding.len() > MAX_AT_ONCE {
                return bad(format!(
                    "{} notes at once at {} ms",
                    sounding.len(),
                    n.start_ms
                ));
            }
            if sounding.iter().filter(|m| m.key == n.key).count() > 1 {
                return bad(format!("two notes at once on key {}", n.key));
            }
        }
        if let Some(band) = &self.band {
            band.check()?;
        }
        Ok(())
    }

    /// The patch it plays: the timbre, with a band-pass band set in its filter 1 (band-pass mode, the band's
    /// frequency, the resonance of its Q, no key tracking, no drive).
    pub fn patch(&self) -> Result<Patch, StimulusError> {
        self.validate()?;
        let mut patch = timbre(self.timbre).ok_or(StimulusError::TimbreTooNew {
            timbre: self.timbre,
        })?;
        if let Some(band) = self.band.filter(|b| b.kind == EqKind::BandPass) {
            let bp = enth_patch::catalogue::FilterMode::Bp.index();
            for (key, value) in [
                ("mode", f32::from(bp as u8)),
                ("cutoff", band.freq()),
                ("resonance", band.resonance()),
                ("keytrack", 0.0),
                ("drive", 0.0),
            ] {
                let addr: ParamAddr =
                    format!("filter1.{key}")
                        .parse()
                        .map_err(|e| StimulusError::Notes {
                            reason: format!("filter1.{key}: {e}"),
                        })?;
                enth_patch::apply(&mut patch, Op::SetParam { addr, value }).map_err(|e| {
                    StimulusError::Band {
                        reason: e.to_string(),
                    }
                })?;
            }
        }
        Ok(patch)
    }

    /// The render performance of its notes (as a phrase's: `velocity / 127`, times in seconds).
    pub fn performance(&self) -> Performance {
        PhraseView {
            notes: &self.notes,
            length_ms: self.length_ms,
        }
        .performance()
    }

    /// The band applied after the engine (a peak or a shelf), if any.
    pub fn post(&self) -> Option<EqBand> {
        self.band.filter(BandExt::is_post)
    }
}

/// Why a stimulus cannot be played.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum StimulusError {
    /// A timbre id this build's pool lacks (`code_too_new`: the pool is append-only, so a newer build's).
    TimbreTooNew {
        /// The id.
        timbre: TimbreId,
    },
    /// Notes or a length outside the promises (`bad_question`).
    Notes {
        /// What is wrong.
        reason: String,
    },
    /// A band outside its ranges (`bad_question`).
    Band {
        /// What is wrong.
        reason: String,
    },
    /// A peak or shelf band before lane BQ's offline biquad existed (`needs_biquad`). **This build never returns
    /// it:** [`Clip::render`] applies the biquad. The variant stays so the stable code, and any `match` on it, do not
    /// move.
    NeedsBiquad,
    /// The render failed (`render_failed`).
    Render {
        /// The renderer's message.
        message: String,
    },
}

impl StimulusError {
    /// A stable snake-case code.
    pub fn code(&self) -> &'static str {
        match self {
            StimulusError::TimbreTooNew { .. } => "code_too_new",
            StimulusError::Notes { .. } | StimulusError::Band { .. } => "bad_question",
            StimulusError::NeedsBiquad => "needs_biquad",
            StimulusError::Render { .. } => "render_failed",
        }
    }
}

impl fmt::Display for StimulusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StimulusError::TimbreTooNew { timbre } => {
                write!(f, "timbre {timbre} is not in this build's pool")
            }
            StimulusError::Notes { reason } | StimulusError::Band { reason } => f.write_str(reason),
            StimulusError::NeedsBiquad => f.write_str(
                "a peak or shelf band needs the offline biquad (lane BQ), which this build lacks",
            ),
            StimulusError::Render { message } => write!(f, "the render failed: {message}"),
        }
    }
}

impl std::error::Error for StimulusError {}

/// What a question plays: one clip of a set of clips.
#[derive(Clone, Debug, PartialEq)]
pub enum Clip {
    /// A patch heard through a table phrase (a parameter game's A, B or interval).
    Patch {
        /// The patch.
        patch: Box<Patch>,
        /// The phrase.
        phrase: PhraseId,
    },
    /// A music game's stimulus.
    Stimulus(Stimulus),
}

impl Clip {
    /// Render the clip offline at [`SCORING_SAMPLE_RATE`] with [`SCORING_SEED`], as the Target slot plays it. A
    /// stimulus with a peak or shelf band is rendered by the engine without it and then filtered by `enth-dsp`'s
    /// offline biquad, one section per channel (a band-pass band is already in the timbre's filter).
    pub fn render(&self) -> Result<RenderOutput, StimulusError> {
        self.render_at(SCORING_SAMPLE_RATE)
    }

    /// The same render at `sample_rate` (lane SKE, additive): what a shell plays through the Target slot when the
    /// host runs at another rate than the scored one. The seed is [`SCORING_SEED`]; a peak or shelf band is designed
    /// at `sample_rate`. At [`SCORING_SAMPLE_RATE`] it is [`Clip::render`] bit for bit.
    pub fn render_at(&self, sample_rate: u32) -> Result<RenderOutput, StimulusError> {
        let (patch, perf) = match self {
            Clip::Patch { patch, phrase } => {
                let p = crate::phrases::phrase(*phrase).ok_or_else(|| StimulusError::Notes {
                    reason: format!("phrase {} is not in this build's tables", phrase.0),
                })?;
                ((**patch).clone(), p.performance())
            }
            Clip::Stimulus(s) => (s.patch()?, s.performance()),
        };
        let mut out =
            enth_render::render(&patch, &perf, &RenderSpec::new(sample_rate, SCORING_SEED))
                .map_err(|e| StimulusError::Render {
                    message: e.to_string(),
                })?;
        if let Clip::Stimulus(s) = self
            && let Some(band) = s.post()
        {
            apply_post_band(&mut out, band);
        }
        Ok(out)
    }
}

/// **Playback's level match** (docs/ear.md, "Rendering and playback"; lane SKE, additive): bring a rendered clip to the
/// level the sound scorer compares clips at ([`crate::loudness::SCORING_LUFS`], on the mid channel, through the
/// scorer's own gain function), with the gain capped so no sample passes full scale. Silence stays silence. Every
/// shell that plays or exports a clip calls it, so two clips of a question never differ by their level; no game makes
/// level the cue today (one that does skips this).
pub fn level_match(out: &mut RenderOutput) {
    let Some(gain) = crate::loudness::scoring_gain(&out.mid(), out.sample_rate) else {
        return;
    };
    let peak = out
        .left
        .iter()
        .chain(&out.right)
        .fold(0.0f32, |m, x| m.max(x.abs()));
    let gain = if peak > 0.0 {
        (gain as f32).min(1.0 / peak)
    } else {
        gain as f32
    };
    for x in out.left.iter_mut().chain(&mut out.right) {
        *x *= gain;
    }
}

/// The biquad section of a peak or shelf band at a sample rate; `None` for a band-pass band (the timbre's own filter
/// renders that one). The band's integers become `f64` the way the biquad's golden does it: hundredths of a dB and
/// thousandths of Q by one IEEE division each.
fn post_coeffs(band: EqBand, sample_rate: u32) -> Option<enth_dsp::biquad::Coeffs> {
    let kind = match band.kind {
        EqKind::Peak => enth_dsp::biquad::Kind::Peak,
        EqKind::LowShelf => enth_dsp::biquad::Kind::LowShelf,
        EqKind::HighShelf => enth_dsp::biquad::Kind::HighShelf,
        EqKind::BandPass => return None,
    };
    Some(enth_dsp::biquad::Coeffs::design(
        kind,
        f64::from(band.freq_hz),
        f64::from(band.gain_cdb) / 100.0,
        f64::from(band.q_milli) / 1000.0,
        f64::from(sample_rate),
    ))
}

/// Filter both channels of a render with a peak or shelf band (each channel starts from a cleared state).
fn apply_post_band(out: &mut RenderOutput, band: EqBand) {
    if let Some(coeffs) = post_coeffs(band, out.sample_rate) {
        for channel in [&mut out.left, &mut out.right] {
            enth_dsp::biquad::Biquad::new(coeffs).process(channel);
        }
    }
}

/// One option of a question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EarOption {
    /// What the button says: the editor's own knob name for a control ("Cutoff"; with the module's id when two
    /// options share a name), "1", "2", "3" for Ear check's intervals, the music generator's label otherwise.
    pub label: String,
    /// The control the option names, for a parameter game (the editor highlights its knob).
    pub control: Option<ParamAddr>,
}

/// One question of an ear set.
#[derive(Clone, Debug, PartialEq)]
pub struct EarQuestion {
    /// The question's index in its set.
    pub index: u8,
    /// What to play, in order (Spot the change: A then B; Ear check: three intervals; a music game: one stimulus).
    pub clips: Vec<Clip>,
    /// What to offer, in order: a choice answer is an index into them.
    pub options: Vec<EarOption>,
    /// The right answer.
    pub key: EarKey,
    /// The Review skill it trains (`svf.cutoff`, `ear.interval.m3`), if any.
    pub skill: Option<String>,
    /// For a parameter game, how far the moved control moved, in its parameter steps.
    pub steps: Option<f64>,
    /// The slider of a value question (lane EUF): what it places, its unit and its ends. `None` for a choice or taps.
    pub slider: Option<EarSlider>,
    /// Words about the sound of the right answer, for the replay (lane EUF; docs/ear.md, "Workouts": feedback talks
    /// about the sound): "Cutoff went down 16 semitones, from 2kHz to 794Hz", "A major third: 4 semitones, C4 and E4
    /// together". Empty when there are none. It gives the answer away: show it only once the question is answered.
    pub about: String,
}

/// The slider a value question is answered on.
#[derive(Clone, Debug, PartialEq)]
pub struct EarSlider {
    /// What it places ("the band").
    pub name: String,
    /// The unit of its ends and of the key ("Hz").
    pub unit: String,
    /// The low end.
    pub min: f32,
    /// The high end.
    pub max: f32,
    /// Whether it is logarithmic (a frequency, a time).
    pub log: bool,
}

/// A prepared ear target: its questions, and how they are judged.
#[derive(Clone, Debug, PartialEq)]
pub struct EarSet {
    spec: EarSpec,
    answer: AnswerKind,
    scoring: ScoringSpec,
    questions: Vec<EarQuestion>,
}

impl EarSet {
    /// The spec.
    pub fn spec(&self) -> &EarSpec {
        &self.spec
    }

    /// The answer kind every question takes.
    pub fn answer(&self) -> AnswerKind {
        self.answer
    }

    /// The scoring (the challenge's).
    pub fn scoring(&self) -> &ScoringSpec {
        &self.scoring
    }

    /// The questions, in order.
    pub fn questions(&self) -> &[EarQuestion] {
        &self.questions
    }

    /// The answer keys, in question order.
    pub fn keys(&self) -> Vec<EarKey> {
        self.questions.iter().map(|q| q.key.clone()).collect()
    }

    /// Judge the answers (one per question, `None` for none given) with the challenge's scorer and pass mark: no
    /// render ([`scorers::judge_set`]).
    pub fn judge(&self, answers: &[Option<EarAnswer>]) -> Result<EarScore, EarScoreError> {
        scorers::judge_set(&self.scoring, &self.keys(), answers)
    }
}

/// Prepare an ear challenge's questions: validate it, then generate each question from its game's family (games 1 to
/// 3 here, 4 and up `enth-music`'s ear generator v1). Not an ear target: `bad_answer`. No render: clips are rendered
/// when played.
pub fn prepare(challenge: &Challenge) -> Result<EarSet, ChallengeError> {
    challenge.validate()?;
    let Target::Ear(spec) = &challenge.target else {
        return Err(ChallengeError::Answer {
            reason: "only an ear target has ear questions".to_owned(),
        });
    };
    Ok(EarSet {
        spec: *spec,
        answer: challenge.answer,
        scoring: challenge.scoring.clone(),
        questions: questions(spec)?,
    })
}

/// The questions of `spec`, in order (its answer keys need no render).
pub fn questions(spec: &EarSpec) -> Result<Vec<EarQuestion>, ChallengeError> {
    questions_at(spec, 0)
}

/// `spec.count` questions of `spec` from item `first` on: what a session run asks when its plan starts at a burst's
/// item ([`super::find_item`], should-fix S3). Question `k` is item `first + k` of the keyed streams; its `index` is
/// `k`. A parameter game's items are numbered by a byte, so `first + count` is at most 256 there (`bad_answer`).
pub fn questions_at(spec: &EarSpec, first: u32) -> Result<Vec<EarQuestion>, ChallengeError> {
    super::validate(spec).map_err(ChallengeError::Ear)?;
    let item = |k: u8| -> Result<u8, ChallengeError> {
        u8::try_from(first + u32::from(k)).map_err(|_| ChallengeError::Answer {
            reason: format!(
                "a parameter game's items are numbered 0 to 255, not {}",
                first + u32::from(k)
            ),
        })
    };
    let reindexed = |q: Result<EarQuestion, ChallengeError>, k: u8| {
        q.map(|mut q| {
            q.index = k;
            q
        })
    };
    match spec.game {
        SPOT_THE_CHANGE => (0..spec.count)
            .map(|k| reindexed(spot_question(spec, item(k)?), k))
            .collect(),
        EAR_CHECK => (0..spec.count)
            .map(|k| reindexed(check_question(spec, item(k)?), k))
            .collect(),
        DIAL_IT_IN => Err(ChallengeError::Answer {
            reason: "Dial it in's rounds are v2 draw challenges (ear::params::dial_it_in)"
                .to_owned(),
        }),
        // The music games: `enth-music`'s ear generator v1 (`super::validate` has checked the game and level).
        game => {
            let game = enth_music::ear::Game::from_id(game).ok_or(ChallengeError::Ear(
                crate::v3::EarError::GameTooNew { game },
            ))?;
            (0..spec.count)
                .map(|k| {
                    let q = enth_music::ear::question(
                        game,
                        spec.level,
                        spec.seed,
                        first + u32::from(k),
                    )
                    .map_err(|e| ChallengeError::Ear(super::music::refusal(spec, e)))?;
                    music_question(k, &q)
                })
                .collect()
        }
    }
}

/// A music question as an ear question (the F1e review's M5): its [`Stimulus`] (the timbre, the notes as a phrase's,
/// the length and the band), its options' labels (`Options::labels`), its key (a choice index of the option count, or
/// the onsets and window of a tap answer) and its skill (`Question::skill`). The stimulus is checked here
/// ([`Stimulus::validate`]), so a question this crate would not play is refused before it is asked.
pub fn music_question(
    index: u8,
    q: &enth_music::ear::Question,
) -> Result<EarQuestion, ChallengeError> {
    let stimulus = Stimulus {
        timbre: q.timbre,
        notes: q
            .notes
            .iter()
            .map(|n| PhraseNote {
                key: n.key,
                velocity: n.velocity,
                start_ms: n.start_ms,
                hold_ms: n.hold_ms,
            })
            .collect(),
        length_ms: q.length_ms,
        band: q.post,
    };
    let bad = |reason: String| ChallengeError::Answer { reason };
    stimulus
        .validate()
        .map_err(|e| bad(format!("music question {index}: {e}")))?;
    let options: Vec<EarOption> = q
        .options
        .labels()
        .into_iter()
        .map(|label| EarOption {
            label,
            control: None,
        })
        .collect();
    let mut slider = None;
    let key = match &q.answer {
        enth_music::ear::Answer::Value {
            value,
            tolerance_milli,
            min,
            max,
        } => {
            // A placed band: Hz on a logarithmic slider, the error in octaves (`ear-value/1`).
            slider = Some(EarSlider {
                name: "the band".to_owned(),
                unit: "Hz".to_owned(),
                min: *min as f32,
                max: *max as f32,
                log: true,
            });
            EarKey::Value(scorers::ValueKey::new(
                scorers::ValueScale::Octaves,
                *value as f32,
                u32::from(*tolerance_milli),
            ))
        }
        enth_music::ear::Answer::Choice(i) => EarKey::Choice {
            index: *i,
            options: u8::try_from(q.options.ids.len())
                .map_err(|_| bad(format!("music question {index}: too many options")))?,
        },
        enth_music::ear::Answer::Taps {
            onsets_ms,
            window_ms,
        } => EarKey::Taps(scorers::TapsKey {
            onsets_ms: onsets_ms.clone(),
            window_ms: *window_ms,
        }),
    };
    Ok(EarQuestion {
        index,
        clips: vec![Clip::Stimulus(stimulus)],
        options,
        key,
        skill: q.skill(),
        steps: None,
        slider,
        about: enth_music::ladder::facts::about(q).unwrap_or_default(),
    })
}

/// A Spot the change question: A, then B; the options' knob names; the moved option's index.
fn spot_question(spec: &EarSpec, index: u8) -> Result<EarQuestion, ChallengeError> {
    let item = params::spot_the_change(spec, index).map_err(params::as_challenge_error)?;
    let base = params::base();
    let b = item
        .draw
        .draw(&base, params::phrase())
        .map_err(ChallengeError::Draw)?
        .patch;
    let moved = &item.options[usize::from(item.key)];
    let about = move_words(&base, &b, moved).map_or_else(String::new, |w| w.sentence());
    Ok(EarQuestion {
        index,
        clips: vec![
            Clip::Patch {
                patch: Box::new(base.clone()),
                phrase: params::PARAMS_PHRASE,
            },
            Clip::Patch {
                patch: Box::new(b),
                phrase: params::PARAMS_PHRASE,
            },
        ],
        options: knob_options(&base, &item.options),
        key: EarKey::Choice {
            index: item.key,
            options: item.options.len() as u8,
        },
        skill: skill_of(&base, moved),
        steps: Some(item.steps),
        slider: None,
        about,
    })
}

/// An Ear check question: three intervals, one moved; the options are the positions.
fn check_question(spec: &EarSpec, index: u8) -> Result<EarQuestion, ChallengeError> {
    let trial = params::ear_check(spec, index).map_err(params::as_challenge_error)?;
    trial_question(index, &trial)
}

/// An Ear check trial as a question.
fn trial_question(index: u8, trial: &params::OddOneOut) -> Result<EarQuestion, ChallengeError> {
    let base = params::base();
    let odd = trial
        .draw
        .draw(&base, params::phrase())
        .map_err(ChallengeError::Draw)?
        .patch;
    // "Clip 2 had Cutoff lower by 16 semitones: 794Hz against 2kHz".
    let about = move_words(&base, &odd, &trial.control).map_or_else(String::new, |w| {
        let how = match w.up {
            None => "different".to_owned(),
            Some(up) => format!(
                "{}{}",
                if up { "higher" } else { "lower" },
                if w.size.is_empty() {
                    String::new()
                } else {
                    format!(" by {}", w.size)
                }
            ),
        };
        format!(
            "Clip {} had {} {how}: {} against {}",
            trial.position + 1,
            w.name,
            w.to,
            w.from
        )
    });
    let clips = (0..EAR_CHECK_INTERVALS)
        .map(|p| Clip::Patch {
            patch: Box::new(if p == trial.position {
                odd.clone()
            } else {
                base.clone()
            }),
            phrase: params::PARAMS_PHRASE,
        })
        .collect();
    Ok(EarQuestion {
        index,
        clips,
        options: (1..=EAR_CHECK_INTERVALS)
            .map(|n| EarOption {
                label: n.to_string(),
                control: None,
            })
            .collect(),
        key: EarKey::Choice {
            index: trial.position,
            options: EAR_CHECK_INTERVALS,
        },
        skill: skill_of(&base, &trial.control),
        steps: Some(trial.steps),
        slider: None,
        about,
    })
}

/// **What a drill asks** (lane EUF): [`questions_at`], except that **an Ear check drill is a staircase**: its level
/// is a rung of the measured ladder of the set's control ([`super::ladder::check_staircase`]; rung 1 is the set's own
/// level, question for question), so the drill's threshold is a size in the control's unit. A rung past the ladder is
/// `code_too_new`, as a level past a game's top is. [`super::drill_levels`] says how many levels a drill has.
pub fn drill_questions_at(spec: &EarSpec, first: u32) -> Result<Vec<EarQuestion>, ChallengeError> {
    if spec.game != EAR_CHECK {
        return questions_at(spec, first);
    }
    let stair = super::ladder::check_staircase();
    super::validate(&EarSpec { level: 1, ..*spec }).map_err(ChallengeError::Ear)?;
    if spec.level == 0 || spec.level > stair.rungs() {
        return Err(ChallengeError::Ear(crate::v3::EarError::LevelTooNew {
            game: spec.game,
            level: spec.level,
            top: stair.rungs(),
        }));
    }
    let control: ParamAddr = stair
        .control
        .parse()
        .map_err(|_| ChallengeError::BadChallenge {
            message: format!("{} is not an address", stair.control),
        })?;
    (0..spec.count)
        .map(|k| {
            let item = u8::try_from(first + u32::from(k)).map_err(|_| ChallengeError::Answer {
                reason: format!(
                    "a parameter game's items are numbered 0 to 255, not {}",
                    first + u32::from(k)
                ),
            })?;
            let trial = params::ear_check_rung(&control, spec.level, spec, item)
                .map_err(params::as_challenge_error)?;
            let mut q = trial_question(item, &trial)?;
            q.index = k;
            Ok(q)
        })
        .collect()
}

/// A Dial it in round (game 2) as a shell starts it ([`dial_round`]; lane EUF): the challenge, and what to say.
#[derive(Clone, Debug, PartialEq)]
pub struct DialRound {
    /// The constrained Recreate round (`params::dial_it_in`).
    pub challenge: Challenge,
    /// The one knob the round leaves editable, in the editor's name ("Cutoff").
    pub control: String,
    /// The Review skill the round trains (`svf.cutoff`).
    pub skill: Option<String>,
    /// Where the target's knob was, for after the submit ("The target's Cutoff was 2.52kHz, 4 semitones above the
    /// start's 2kHz").
    pub about: String,
}

/// Round `index` of a Dial it in set of `spec`, with its words. The knob and its skill are read off the challenge's
/// own constraint and the words off its own draw, so nothing here can disagree with the round the scorer judges.
pub fn dial_round(spec: &EarSpec, index: u8) -> Result<DialRound, ChallengeError> {
    let challenge = params::dial_it_in(spec, index).map_err(params::as_challenge_error)?;
    let base = params::base();
    let control = challenge.constraints.editable.iter().find_map(|s| match s {
        crate::v2::Selector::Param(addr) => Some(addr.clone()),
        _ => None,
    });
    let target = challenge
        .draw()
        .and_then(|d| d.draw(&base, params::phrase()).ok())
        .map(|drawn| drawn.patch);
    let words = control
        .as_ref()
        .zip(target.as_ref())
        .and_then(|(c, t)| move_words(&base, t, c));
    Ok(DialRound {
        control: control
            .as_ref()
            .map(|c| knob_options(&base, std::slice::from_ref(c)).remove(0).label)
            .unwrap_or_default(),
        skill: control.as_ref().and_then(|c| skill_of(&base, c)),
        about: words.map(|w| w.target_sentence()).unwrap_or_default(),
        challenge,
    })
}

/// How a control moved between two patches, in words.
struct MoveWords {
    name: &'static str,
    /// Up, down, or neither (a discrete control).
    up: Option<bool>,
    /// How far, in a unit a listener thinks in ("16 semitones", "× 3.4"); empty when the two values say it.
    size: String,
    from: String,
    to: String,
}

impl MoveWords {
    /// "Cutoff went down 16 semitones, from 2kHz to 794Hz"; "Wave changed from saw to sine".
    fn sentence(&self) -> String {
        match self.up {
            None => format!("{} changed from {} to {}", self.name, self.from, self.to),
            Some(up) => format!(
                "{} went {}{}, from {} to {}",
                self.name,
                if up { "up" } else { "down" },
                if self.size.is_empty() {
                    String::new()
                } else {
                    format!(" {}", self.size)
                },
                self.from,
                self.to
            ),
        }
    }
}

impl MoveWords {
    /// Where a Dial it in target's knob was, against the start: "The target's Cutoff was 2.52kHz, 4 semitones above
    /// the start's 2kHz"; "The target's Mode was bp; the start's is lp".
    fn target_sentence(&self) -> String {
        match (self.up, self.size.is_empty()) {
            (Some(up), false) => format!(
                "The target's {} was {}, {} {} the start's {}",
                self.name,
                self.to,
                self.size,
                if up { "above" } else { "below" },
                self.from
            ),
            _ => format!(
                "The target's {} was {}; the start's is {}",
                self.name, self.to, self.from
            ),
        }
    }
}

/// A number for a sentence: whole when it is, else one decimal.
fn short_number(v: f64) -> String {
    let tenths = libm::round(v * 10.0) / 10.0;
    if tenths == libm::round(tenths) {
        format!("{tenths:.0}")
    } else {
        format!("{tenths:.1}")
    }
}

/// How `control` differs between `from` and `to`, with the move's size from the control's own step
/// ([`crate::priors::jnd`]: semitones for a frequency, a ratio for a time), values as the editor prints them.
fn move_words(from: &Patch, to: &Patch, control: &ParamAddr) -> Option<MoveWords> {
    use crate::priors::{Jnd, jnd};
    let spec = from.spec(control)?;
    let (a, b) = (from.value(control)?, to.value(control)?);
    let shown = |v: f32| spec.display_rounded(v, 3).to_string();
    let (lo, hi) = (f64::from(a.min(b)), f64::from(a.max(b)));
    let plural = |n: &str, unit: &str| {
        if n == "1" {
            format!("{n} {unit}")
        } else {
            format!("{n} {unit}s")
        }
    };
    let (up, size) = match jnd(spec) {
        Jnd::Any => (None, String::new()),
        Jnd::Semitones(_) if lo > 0.0 => (
            Some(b > a),
            plural(&short_number(12.0 * libm::log2(hi / lo)), "semitone"),
        ),
        Jnd::Ratio { floor, .. } if lo + f64::from(floor) > 0.0 => {
            let f = f64::from(floor);
            (
                Some(b > a),
                format!("× {}", short_number((hi + f) / (lo + f))),
            )
        }
        Jnd::Abs(_) if spec.unit == enth_params::Unit::Semitones => {
            (Some(b > a), plural(&short_number(hi - lo), "semitone"))
        }
        Jnd::Abs(_) if spec.unit == enth_params::Unit::Cents => {
            (Some(b > a), plural(&short_number(hi - lo), "cent"))
        }
        _ => (Some(b > a), String::new()),
    };
    Some(MoveWords {
        name: spec.name,
        up,
        size,
        from: shown(a),
        to: shown(b),
    })
}

/// The editor's knob names for `controls`, with the module's id in front where two share a name.
fn knob_options(base: &Patch, controls: &[ParamAddr]) -> Vec<EarOption> {
    let name = |a: &ParamAddr| base.spec(a).map_or(a.param(), |s| s.name);
    controls
        .iter()
        .map(|a| {
            let shared = controls.iter().filter(|b| name(b) == name(a)).count() > 1;
            let label = match (shared, a.target()) {
                (true, enth_patch::Target::Module(id)) => format!("{id} {}", name(a)),
                _ => name(a).to_owned(),
            };
            EarOption {
                label,
                control: Some(a.clone()),
            }
        })
        .collect()
}

/// The Review skill of a control on `patch`: its module's kind (or the built-in) and its key (`svf.cutoff`), as
/// `enth-learn`'s `Skill::of`. What a parameter game's question trains, and what [`super::find_item`] matches.
pub fn control_skill(patch: &Patch, addr: &ParamAddr) -> Option<String> {
    skill_of(patch, addr)
}

/// The Review skill of a control: its module's kind (or the built-in) and its key (`svf.cutoff`), as `enth-learn`'s
/// `Skill::of`.
fn skill_of(patch: &Patch, addr: &ParamAddr) -> Option<String> {
    let kind = match addr.target() {
        enth_patch::Target::Module(id) => patch.find(id)?.1.kind.key(),
        enth_patch::Target::Voice => enth_patch::Builtin::Voice.key(),
        enth_patch::Target::Master => enth_patch::Builtin::Master.key(),
    };
    Some(format!("{kind}.{}", addr.param()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v3::EarSpec;
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;

    fn note(key: u8, start_ms: u32, hold_ms: u32) -> PhraseNote {
        PhraseNote {
            key,
            velocity: 100,
            start_ms,
            hold_ms,
        }
    }

    fn stim(notes: Vec<PhraseNote>) -> Stimulus {
        Stimulus {
            timbre: SINE,
            notes,
            length_ms: 3000,
            band: None,
        }
    }

    /// The pool's bytes, frozen: a change to a released timbre moves every question that plays it. A new timbre is a
    /// new file at the end, with its hash added here.
    #[test]
    fn the_timbre_pool_is_frozen() {
        const SHA256: [&str; 7] = [
            "21c5fe5862bb5edc9ebf32450ed47746bca03adfab64584de2356cd748793f36",
            "6b0e561b0446295be61bd4b3d5b6dbed603f51af833db1f97248b15f7fa348b2",
            "db52edc0a5f3e38a5d70c379e5d279f580fc2cd3e7dae67a394bdfda23ca0f6d",
            "38412298700b578f4b1ecaf2318d7ff8a6bce985509f6d88c412c5cb74898464",
            "63ddeb5afc49ea9740b9e607a492e7e70c42a6d7dcc6d60d704a7190eb856d0c",
            "9e8bf2303cf9d1acaf3dec2a8574f98d724ff717f9782079e2763c23607cf1da",
            "ff778bd6ff314cc667bb4fda59feb991071c6b8d56b5d62adc84a1cd5c87c48e",
        ];
        for (i, (name, text)) in TIMBRES_V1.iter().enumerate() {
            let hex = Sha256::digest(text.as_bytes())
                .iter()
                .fold(String::new(), |mut s, b| {
                    let _ = write!(s, "{b:02x}");
                    s
                });
            assert_eq!(hex, SHA256[i], "timbre {i} ({name}) is frozen");
        }
    }

    #[test]
    fn every_timbre_loads_is_polyphonic_and_sounds() {
        for (i, (name, _)) in TIMBRES_V1.iter().enumerate() {
            let p = timbre(i as u8).unwrap_or_else(|| panic!("{name}"));
            assert!(
                p.voice.get(enth_patch::catalogue::VoiceParam::Polyphony) >= 8.0,
                "{name}"
            );
            assert!(
                p.find(&"filter1".parse().unwrap()).is_some(),
                "{name} has filter 1"
            );
            let s = Stimulus {
                timbre: i as u8,
                ..stim(vec![note(60, 0, 1000)])
            };
            let out = Clip::Stimulus(s).render().unwrap();
            let lufs = crate::loudness::integrated_lufs(&out.mid(), SCORING_SAMPLE_RATE);
            assert!(lufs.is_some_and(|l| l > -50.0), "{name}: {lufs:?}");
        }
        assert_eq!(timbre(TIMBRES_V1.len() as u8), None);
    }

    #[test]
    fn a_stimulus_keeps_its_promises() {
        assert_eq!(stim(vec![note(60, 0, 1000)]).validate(), Ok(()));
        // A chord of 8 is fine, 9 is not; a unison is one note.
        let chord: Vec<PhraseNote> = (0..8).map(|i| note(48 + i * 3, 0, 1000)).collect();
        assert_eq!(stim(chord.clone()).validate(), Ok(()));
        let mut nine = chord;
        nine.push(note(80, 0, 1000));
        assert_eq!(stim(nine).validate().unwrap_err().code(), "bad_question");
        assert_eq!(
            stim(vec![note(60, 0, 1000), note(60, 500, 1000)])
                .validate()
                .unwrap_err()
                .code(),
            "bad_question"
        );
        // The same key again after it ended is fine.
        assert_eq!(
            stim(vec![note(60, 0, 500), note(60, 500, 500)]).validate(),
            Ok(())
        );
        for bad in [
            stim(vec![note(23, 0, 100)]),
            stim(vec![note(97, 0, 100)]),
            stim(vec![note(60, 0, 0)]),
            stim(vec![note(60, 2500, 600)]),
            stim(vec![note(60, 500, 100), note(62, 0, 100)]),
            stim(vec![]),
            Stimulus {
                length_ms: 10_001,
                ..stim(vec![note(60, 0, 100)])
            },
            Stimulus {
                notes: vec![PhraseNote {
                    velocity: 0,
                    ..note(60, 0, 100)
                }],
                ..stim(vec![])
            },
        ] {
            assert_eq!(
                bad.validate().unwrap_err().code(),
                "bad_question",
                "{bad:?}"
            );
        }
        let newer = Stimulus {
            timbre: 7,
            ..stim(vec![note(60, 0, 100)])
        };
        assert_eq!(newer.validate().unwrap_err().code(), "code_too_new");
    }

    #[test]
    fn a_band_pass_band_sets_the_timbres_filter() {
        let band = EqBand {
            kind: EqKind::BandPass,
            freq_hz: 500,
            gain_cdb: 0,
            q_milli: 8000,
        };
        assert_eq!(band.resonance(), 70.9);
        let s = Stimulus {
            timbre: PINK_NOISE,
            band: Some(band),
            ..stim(vec![note(60, 0, 2000)])
        };
        let p = s.patch().unwrap();
        let at = |k: &str| p.value(&format!("filter1.{k}").parse().unwrap()).unwrap();
        assert_eq!(at("cutoff"), 500.0);
        assert_eq!(at("resonance"), 70.9);
        assert_eq!(at("mode"), 1.0);
        assert_eq!(s.post(), None);
        assert!(Clip::Stimulus(s).render().is_ok());
        // A peak or shelf band is the offline biquad's, applied to both channels after the engine (lane BQ).
        let plain = Clip::Stimulus(stim(vec![note(60, 0, 2000)]))
            .render()
            .unwrap();
        for kind in [EqKind::Peak, EqKind::LowShelf, EqKind::HighShelf] {
            let post = EqBand {
                kind,
                freq_hz: 1000,
                gain_cdb: 600,
                q_milli: 1414,
            };
            let peak = Stimulus {
                band: Some(post),
                ..stim(vec![note(60, 0, 2000)])
            };
            assert_eq!(peak.post().map(|b| b.gain_db()), Some(6.0));
            let banded = Clip::Stimulus(peak).render().unwrap();
            assert_eq!(banded.frames(), plain.frames());
            let coeffs = post_coeffs(post, plain.sample_rate).unwrap();
            for (got, source) in [(&banded.left, &plain.left), (&banded.right, &plain.right)] {
                let mut want = source.clone();
                enth_dsp::biquad::Biquad::new(coeffs).process(&mut want);
                assert!(
                    got.iter()
                        .zip(&want)
                        .all(|(a, b)| a.to_bits() == b.to_bits()),
                    "{kind:?} is the plain render through the biquad"
                );
                assert!(
                    got.iter().zip(source).any(|(a, b)| a != b),
                    "{kind:?} changes the clip"
                );
            }
        }
        // A band-pass band is never run through the biquad.
        assert_eq!(post_coeffs(band, 48_000), None);
        for bad in [
            EqBand {
                gain_cdb: 100,
                ..band
            },
            EqBand {
                q_milli: 400,
                ..band
            },
            EqBand {
                freq_hz: 19,
                ..band
            },
            EqBand {
                kind: EqKind::Peak,
                gain_cdb: 0,
                ..band
            },
            EqBand {
                kind: EqKind::HighShelf,
                gain_cdb: 2401,
                ..band
            },
        ] {
            assert_eq!(bad.check().unwrap_err().code(), "bad_question", "{bad:?}");
        }
    }

    /// The magnitude of the DFT of `x` at `hz` (a direct sum through the pinned `libm`).
    fn dft_magnitude(x: &[f32], hz: f64) -> f64 {
        let w = core::f64::consts::TAU * hz / f64::from(SCORING_SAMPLE_RATE);
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (n, v) in x.iter().enumerate() {
            let phase = w * n as f64;
            re += f64::from(*v) * libm::cos(phase);
            im -= f64::from(*v) * libm::sin(phase);
        }
        libm::sqrt(re * re + im * im)
    }

    /// The point of the band: sustained pink noise through a +12 dB peak at 1 kHz is 12 dB louder there (the clip is
    /// long and its tail silent, so the DFT of the output is the filter's response times the input's), and a low
    /// shelf and a high shelf move their own ends and leave the other alone.
    #[test]
    fn a_post_band_moves_the_level_where_it_says() {
        let render = |band: Option<EqBand>| {
            Clip::Stimulus(Stimulus {
                timbre: PINK_NOISE,
                notes: vec![note(60, 0, 1000)],
                length_ms: 2000,
                band,
            })
            .render()
            .unwrap()
            .left
        };
        let plain = render(None);
        let db_at = |band: EqBand, hz: f64| {
            let banded = render(Some(band));
            20.0 * libm::log10(dft_magnitude(&banded, hz) / dft_magnitude(&plain, hz))
        };
        let band = |kind, freq_hz, gain_cdb| EqBand {
            kind,
            freq_hz,
            gain_cdb,
            q_milli: 1000,
        };
        let peak = band(EqKind::Peak, 1000, 1200);
        assert!(
            (db_at(peak, 1000.0) - 12.0).abs() < 0.05,
            "{}",
            db_at(peak, 1000.0)
        );
        assert!(db_at(peak, 100.0).abs() < 0.5);
        assert!(db_at(peak, 10_000.0).abs() < 0.5);
        let low = band(EqKind::LowShelf, 500, -1200);
        assert!(
            (db_at(low, 60.0) + 12.0).abs() < 0.5,
            "{}",
            db_at(low, 60.0)
        );
        assert!((db_at(low, 500.0) + 6.0).abs() < 0.05);
        assert!(db_at(low, 10_000.0).abs() < 0.2);
        let high = band(EqKind::HighShelf, 4000, 900);
        assert!(
            (db_at(high, 15_000.0) - 9.0).abs() < 1.5,
            "{}",
            db_at(high, 15_000.0)
        );
        assert!((db_at(high, 4000.0) - 4.5).abs() < 0.05);
        assert!(db_at(high, 200.0).abs() < 0.1);
    }

    fn spot(seed: u64) -> Challenge {
        Challenge::ear(EarSpec {
            game: SPOT_THE_CHANGE,
            generator: 1,
            level: 1,
            seed,
            count: 16,
        })
        .unwrap()
    }

    #[test]
    fn a_spot_the_change_set_prepares_and_its_oracle_scores_100() {
        let set = prepare(&spot(42)).unwrap();
        assert_eq!(set.questions().len(), 16);
        for q in set.questions() {
            assert_eq!(q.clips.len(), 2);
            assert_eq!(q.options.len(), 2);
            assert!(
                q.options
                    .iter()
                    .all(|o| o.control.is_some() && !o.label.is_empty())
            );
            assert!(q.skill.is_some());
        }
        let oracle: Vec<Option<EarAnswer>> =
            set.keys().iter().map(|k| Some(k.right_answer())).collect();
        let score = set.judge(&oracle).unwrap();
        assert_eq!(
            (score.right, score.percent, score.passed),
            (16, 100.0, true)
        );
        let none: Vec<Option<EarAnswer>> = vec![None; 16];
        assert!(!set.judge(&none).unwrap().passed);
        // Renders A and B: they differ.
        let q = &set.questions()[0];
        let a = q.clips[0].render().unwrap().mid();
        let b = q.clips[1].render().unwrap().mid();
        assert_ne!(a, b);
    }

    #[test]
    fn an_ear_check_set_prepares() {
        let c = Challenge::ear(EarSpec {
            game: EAR_CHECK,
            generator: 1,
            level: 1,
            seed: 5,
            count: 10,
        })
        .unwrap();
        let set = prepare(&c).unwrap();
        let skills: Vec<&Option<String>> = set.questions().iter().map(|q| &q.skill).collect();
        assert!(
            skills.windows(2).all(|w| w[0] == w[1]),
            "one control per set"
        );
        for q in set.questions() {
            let EarKey::Choice { index, options } = q.key else {
                panic!()
            };
            assert_eq!(options, 3);
            assert_eq!(q.clips.len(), 3);
            for (p, clip) in q.clips.iter().enumerate() {
                let Clip::Patch { patch, .. } = clip else {
                    panic!()
                };
                assert_eq!(**patch != params::base(), p == usize::from(index));
            }
        }
    }

    #[test]
    fn only_an_ear_target_prepares() {
        let level1 = Challenge::recreate(
            crate::spec::SpecPreset::by_id(1).unwrap().spec(1, 42),
            PhraseId(1),
        );
        assert_eq!(prepare(&level1).unwrap_err().code(), "bad_answer");
    }

    /// Keys need no render: 1,000 Spot the change keys come from parameter space alone (this test renders nothing).
    #[test]
    fn keys_need_no_render() {
        let spec = EarSpec {
            game: SPOT_THE_CHANGE,
            generator: 1,
            level: 1,
            seed: 77,
            count: 50,
        };
        let mut n = 0;
        for seed in 0..20 {
            let qs = questions(&EarSpec { seed, ..spec }).unwrap();
            n += qs.len();
        }
        assert_eq!(n, 1000);
    }

    /// The F1e review's M5: level 1 of every music game prepares through this crate (`enth-music`'s questions as
    /// stimuli and keys, no render), every stimulus is one this crate plays, the labels and skill come through, and an
    /// oracle that answers each key's right answer scores 100 % with the challenge's own scorer.
    #[test]
    fn every_music_game_prepares_at_level_1_and_its_oracle_scores_100() {
        for game in enth_music::ear::Game::ALL {
            for seed in [0u64, 1, 42, 9_007_199_254_740_991] {
                let spec = EarSpec::new(game, 1, seed, 20);
                let challenge = Challenge::ear(spec).unwrap_or_else(|e| panic!("{game:?}: {e}"));
                let set = prepare(&challenge).unwrap_or_else(|e| panic!("{game:?} {seed}: {e}"));
                assert_eq!(set.questions().len(), 20);
                for (i, q) in set.questions().iter().enumerate() {
                    let music = enth_music::ear::question(game, 1, seed, i as u32).unwrap();
                    assert_eq!(q.index as usize, i);
                    assert_eq!(q.skill, music.skill(), "{game:?}");
                    let [Clip::Stimulus(stimulus)] = q.clips.as_slice() else {
                        panic!("{game:?}: one stimulus");
                    };
                    assert_eq!(stimulus.validate(), Ok(()));
                    assert_eq!(stimulus.timbre, music.timbre);
                    assert_eq!(stimulus.length_ms, music.length_ms);
                    assert_eq!(stimulus.notes.len(), music.notes.len());
                    assert_eq!(
                        q.options
                            .iter()
                            .map(|o| o.label.clone())
                            .collect::<Vec<_>>(),
                        music.options.labels()
                    );
                    match (&q.key, game.answer_kind(1)) {
                        (EarKey::Choice { options, .. }, enth_music::ear::AnswerKind::Choice) => {
                            assert_eq!(usize::from(*options), q.options.len());
                        }
                        (EarKey::Taps(_), enth_music::ear::AnswerKind::Taps) => {}
                        (key, kind) => panic!("{game:?}: {key:?} for {kind:?}"),
                    }
                }
                let oracle: Vec<Option<EarAnswer>> =
                    set.keys().iter().map(|k| Some(k.right_answer())).collect();
                let score = set.judge(&oracle).unwrap();
                assert_eq!(
                    (score.right, score.percent, score.passed),
                    (20, 100.0, true),
                    "{game:?}"
                );
                // A wrong first answer costs a question (a choice) or its share (taps).
                let mut one_off = oracle.clone();
                one_off[0] = None;
                assert!(set.judge(&one_off).unwrap().percent < 100.0);
            }
        }
    }
}
