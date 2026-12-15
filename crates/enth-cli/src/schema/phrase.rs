//! **Owner: lane PHR** (2026-12-15). The spec `enth phrase` reads (`enth.phrase-spec/1`) and the objects its three
//! subcommands print: `enth.phrase-judge/4` (one patch over the windows), `enth.phrase-rank/4` (several, in order,
//! with why each loses) and `enth.phrase-refine/5` (a search with the judge as its objective). The judge itself is
//! `crate::judge` (its docs give the readings and their thresholds). Numbers are rounded to 4 significant digits as
//! everywhere except `ops`, which replays exactly.
//!
//! **Lane JDG** (2026-12-15) made the outputs `/2`: the notes guard says what decided it (`notes`, `tuning_differs`),
//! a window says how much of it was left out as shared with another family (`shared`) and whether processing after
//! the instrument may be present (`processing`), the target's own family under the notes is reported apart from
//! another source's (`other.own`), protect windows have a drowning bound (`drown_bound_db`), and refine lists the
//! bases it moved under a macro (`free.macro_base`). The spec stays `/1`: `target_fx_after` and a window's
//! `drown_bound_db` are optional, so every `/1` spec reads as before.
//!
//! **Lane FXJ** (2026-12-15, the judging review's findings) made judge and rank `/4` and refine `/5`: the notes guard
//! can be decided by the patch's own tuning (`notes` `exact`, `notes_cents`), and a window's guards say whether the
//! patch sounds an octave over the notes (`octave_up`).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::game::{FreeOut, TraceOut};
use super::types::{ChangeOut, PerfFile};

// ---------------------------------------------------------------------------------------------------------------
// The spec (input)
// ---------------------------------------------------------------------------------------------------------------

/// `enth.phrase-spec/1`: what `enth phrase judge|rank|refine` listens to. Paths are relative to the spec file's
/// folder (to the working folder for an inline spec); the command's flags win over the file's fields.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PhraseSpecFile {
    /// `enth.phrase-spec/1`; optional.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    /// The sound to compare with: a full mix, a track or the synth alone (WAV, AIFF, FLAC, Ogg Vorbis or MP3, any
    /// rate; read at 48 kHz). `--target` wins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Where performance time 0 sits in the target, in seconds (default 0): a window `start_s..end_s` is read from
    /// the target at `target_offset_s + start_s`. `--offset` wins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_offset_s: Option<f64>,
    /// What the target is, as `enth audition --signals` names it: `mix` (the default), `track`, `synth` or
    /// `reference`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_signal: Option<String>,
    /// The performance every patch is played with (the phrase): a path to an `enth.perf/1` file, or the object.
    /// `--perf` wins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub perf: Option<PerfRefFile>,
    /// The current patch (a path): protect windows keep its sound, and the guards compare with it. `--reference`
    /// wins; `refine` uses its start patch when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    /// Effects the target went through after the instrument that no render of a patch has, by name (a capture
    /// receipt's `unrepresented` entries of kind `fx_after`: `["JS: Saturation"]`). The judge says so, and counts a
    /// harmonic family that follows a chord's notes as made by them (lane JDG; optional).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_fx_after: Option<Vec<String>>,
    /// The focus of every window, field by field where a window gives none of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<FocusFile>,
    /// The windows, 1 to 16.
    pub windows: Vec<WindowFile>,
}

/// A performance: a path, or the `enth.perf/1` object itself.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum PerfRefFile {
    /// A path to an `enth.perf/1` file.
    Path(String),
    /// The performance itself.
    Inline(Box<PerfFile>),
}

/// What a window listens to. Every field is optional: a window's own fields win over the spec's `focus`, and the
/// defaults fill the rest.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FocusFile {
    /// `partials` (narrow bands that follow every harmonic of the played pitch; the default when the performance has
    /// notes or a contour is given) or `band` (the whole band).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The band `[lo, hi]` in Hz (default `[30, 16000]`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub band: Option<[f64; 2]>,
    /// `mid` (the default, `(L + R) / 2`) or `side` (`(L - R) / 2`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    /// Partials: each partial's band in cents, full width (default 60, 5 to 600); never wider than half the way to
    /// the nearest other partial of any sounding note, never narrower than 4 FFT bins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_cents: Option<f64>,
    /// Partials: the highest harmonic followed (default 40, 1 to 128).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_harmonic: Option<u32>,
    /// Partials: semitones added to the played pitch (default 0; -12 for an instrument that sounds an octave under
    /// its notes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transpose_st: Option<f64>,
    /// Partials: how long a released note's partials are still followed, in seconds (default 0.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tail_s: Option<f64>,
    /// Partials: an explicit pitch contour instead of the performance's notes and bends: points in performance
    /// seconds, linear in pitch between them, held before the first and after the last; it sounds from the first
    /// point's time to the last one's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contour: Option<Vec<ContourPointFile>>,
}

/// A point of an explicit pitch contour.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ContourPointFile {
    /// Performance seconds.
    pub time_s: f64,
    /// The fundamental (Hz).
    pub hz: f64,
}

/// One window: a span of the performance with a role and a focus.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WindowFile {
    /// Its name (default `w1`, `w2`, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Start, performance seconds.
    pub start_s: f64,
    /// End, performance seconds (after the start, at most 120 s).
    pub end_s: f64,
    /// `reward` (the default: closer to the target is better) or `protect` (stay close to the reference here).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Its weight among the reward windows (default 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<f64>,
    /// Protect: the largest focused distance to the reference, dB (default 1.5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bound_db: Option<f64>,
    /// Protect: the largest level difference to the reference, dB (default 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level_bound_db: Option<f64>,
    /// Protect, a partial focus: the most energy the patch may put between the partials over what the reference puts
    /// there, its partials level-matched, dB (default 3; lane JDG). Past it the patch `drowns`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drown_bound_db: Option<f64>,
    /// Its own focus, field by field over the spec's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<FocusFile>,
}

// ---------------------------------------------------------------------------------------------------------------
// Shared pieces of the outputs
// ---------------------------------------------------------------------------------------------------------------

/// The target as read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PhraseTargetOut {
    /// The path given.
    pub file: String,
    /// Where performance time 0 sits in it (s).
    pub offset_s: f64,
    /// What it is: `mix`, `track`, `synth` or `reference`.
    pub signal: String,
    /// How it was read: `FLAC, 16-bit, 44100 Hz, stereo`.
    pub decoded: String,
    /// The effects after the instrument the spec names (`target_fx_after`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fx_after: Vec<String>,
}

/// The performance as played.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PhrasePerfOut {
    /// The path, or `inline` (the spec holds it).
    pub source: String,
    /// Notes in it.
    pub notes: usize,
    /// Its length (s).
    pub dur_s: f64,
    /// What the partials follow: `performance` (its notes, cents, curves and bend) or `contour` (the spec's).
    pub pitch_from: String,
}

/// A window's focus as used.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PhraseFocusOut {
    /// `partials` or `band`.
    pub kind: String,
    /// `[lo, hi]` in Hz.
    pub band: [f64; 2],
    /// `mid` or `side`.
    pub channel: String,
    /// Partials: each partial's band in cents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_cents: Option<f64>,
    /// Partials: the highest harmonic followed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_harmonic: Option<u32>,
    /// Partials: semitones added to the played pitch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transpose_st: Option<f64>,
    /// Partials: how long released notes are followed (s).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tail_s: Option<f64>,
    /// Partials (lane JDT, additive within `/2`): the reference's partials the bands follow instead of the
    /// harmonics, when the reference is not harmonic in this window (`modal1 ratios 1, 2.756, 5.404, 8.933`;
    /// `string1 stiff string, B 0.002048, partials 1 to 8 by the law`). Absent when the window follows the
    /// harmonics, so a harmonic reference's output is as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The FFT length the window is read with (48 kHz samples; the hop is a quarter of it).
    pub fft: usize,
    /// The distance's id: `phrase-partials-db/1` or `phrase-band-db/1`.
    pub metric: String,
}

/// A protect window's bounds and whether the patch stays inside them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProtectOut {
    /// The largest focused distance to the reference (dB).
    pub bound_db: f64,
    /// The largest level difference to the reference (dB).
    pub level_bound_db: f64,
    /// The most energy between the partials over the reference's, its partials level-matched (dB): past it the patch
    /// `drowns` (a partial focus).
    pub drown_bound_db: f64,
    /// Inside the distance and level bounds; null when the reference has nothing in the focus (nothing to protect).
    pub ok: Option<bool>,
    /// What the window adds to the score: 4 per dB beyond a bound.
    pub penalty: f64,
}

/// The target's evidence for the played partials, in numbers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EvidenceOut {
    /// `strong`, `fair` or `weak`.
    pub grade: String,
    /// The band's energy on the partials' bands, as a share.
    pub on_share: f64,
    /// The share of the band those bands cover (what noise would put on them).
    pub coverage: f64,
    /// The share of partials (per frame) standing 6 dB over the energy between the harmonics.
    pub supported: f64,
    /// Their median standing over it (dB per bin).
    pub contrast_db: f64,
    /// Where the target's partials sit against the performance's (cents); null when nothing is pitched.
    pub offset_cents: Option<f64>,
}

/// A second harmonic family (an estimate).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FamilyOut {
    /// Its fundamental, the median over the frames it was found in (Hz): an estimate.
    pub f0_hz: f64,
    /// Its share of the band's energy over the window.
    pub share: f64,
    /// The share of frames it was found in.
    pub frames: f64,
    /// Played partials left out of the distance because one of its partials lands on them.
    pub shared_partials: usize,
    /// It follows the played notes, the lowest of them this whole multiple of it (2: it plays an octave under), and
    /// nothing says it is the instrument's own: another instrument doubling the line, or a layer the reference lacks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follows_under: Option<u32>,
}

/// A harmonic family that follows the played notes and is the instrument's own (a sub layer a saturator after it
/// made harmonic, say): its partials are scored as the instrument's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OwnOut {
    /// Its fundamental, the median over the frames it was found in (Hz): an estimate.
    pub f0_hz: f64,
    /// Its share of the band's energy over the window.
    pub share: f64,
    /// The share of frames it was found in.
    pub frames: f64,
    /// The lowest sounding note is this whole multiple of it (2: an octave under).
    pub under: u32,
    /// What says it is the instrument's own.
    pub why: Vec<String>,
    /// The reference's own render does not make it: processing after the instrument may have.
    pub made_after: bool,
}

/// What else is in the window, in numbers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OtherOut {
    /// The warning holds.
    pub dominates: bool,
    /// The band's energy off the partials' bands, as a share (0 with a band focus).
    pub off_share: f64,
    /// A second harmonic family, when one is found.
    pub family: Option<FamilyOut>,
    /// The instrument's own family under the notes, when one is found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own: Option<OwnOut>,
    /// Processing after the instrument may be present: its own family is not in the reference's render, or the spec
    /// lists effects after it.
    pub processing: bool,
}

/// A partial (or band) one side has and the other lacks, each side level-matched (dB of its own scored total).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CollisionOut {
    /// `D#2+5ct h3` (a voice's harmonic) or `1.6k-2k Hz` (a band).
    pub what: String,
    /// Its mean frequency over the window (Hz).
    pub hz: f64,
    /// The target's (protect: the reference's) level there.
    pub target_db: f64,
    /// The patch's level there.
    pub patch_db: f64,
}

/// The guards' readings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GuardsOut {
    /// The patch's scored energy over the target's (protect: the reference's), dB.
    pub level_db: Option<f64>,
    /// The reference's own (reward windows, with a reference).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_level_db: Option<f64>,
    /// With its partials at the target's level, the patch's energy between the partials against the target's there,
    /// each summed over the window's frames (dB; a faithful copy stays at or under 0). `drowns` fires at 3 dB or more,
    /// and with a reference only when it is also 3 dB or more over the reference's own `drown_db`; in a protect window
    /// (where the reference's render is the target) at its `drown_bound_db` or more. Null with a band focus (its
    /// `louder` is the guard there), or when either side is silent in the focus or has nothing between the partials.
    pub drown_db: Option<f64>,
    /// The patch's partials against the performance's (cents); null when it is not pitched or the focus is a band.
    pub pitch_offset_cents: Option<f64>,
    /// The patch has energy half-way between the harmonics: it sounds an octave under the notes too.
    pub sub_octave: Option<bool>,
    /// The notes' odd harmonics (the fundamental, 3, 5, ...) sit 20 dB or more under their even ones in the patch: it
    /// sounds an octave over the notes (`/4`, lane FXJ). Read on the notes' harmonics, not with a model (false there).
    pub octave_up: Option<bool>,
    /// The reference's pitch offset (cents).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_pitch_offset_cents: Option<f64>,
}

/// Clips that let a listener hear the focus (`--listen DIR`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WindowListenOut {
    /// The window's folder: its clips and their `audition.json` (`enth.audition/2`).
    pub dir: String,
    /// The clips in order: the target (or reference) as it is, then through the focus, then the patch through the
    /// focus; mono 16-bit at 24 kHz, level-matched.
    pub files: Vec<String>,
}

/// A window's numbers behind the summary (`--full`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WindowDetailOut {
    /// The focus as used.
    pub focus: PhraseFocusOut,
    /// Frames read (FFT frames, a quarter of the FFT length apart).
    pub frames: usize,
    /// Cells (a harmonic of a voice, or a band, in one frame) in all.
    pub cells: usize,
    /// Cells scored (the target's partial stands out, or nothing at all is there).
    pub scored: usize,
    /// Cells left out because another family's partial lands on them.
    pub ambiguous: usize,
    /// Cells left out because something else fills their band (neither standing out nor quiet).
    pub masked: usize,
    /// The target's evidence (reward windows with partials).
    pub evidence: Option<EvidenceOut>,
    /// What else is in the window (reward windows).
    pub other: Option<OtherOut>,
    /// The guards' readings.
    pub guards: GuardsOut,
    /// Partials (or bands) the target has and the patch lacks, at most five.
    pub missing: Vec<CollisionOut>,
    /// Partials the patch has and the target lacks, at most five.
    pub extra: Vec<CollisionOut>,
    /// The `enth audition` command for this window's target and patch side by side (the band and channel of the
    /// focus; a partial focus has no audition flag: `--listen` makes those clips).
    pub audition: String,
}

/// One window's judgement.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PhraseWindowOut {
    /// Its name.
    pub name: String,
    /// `reward` or `protect`.
    pub role: String,
    /// Start, performance seconds.
    pub start_s: f64,
    /// End, performance seconds.
    pub end_s: f64,
    /// The focused distance (dB; 0 is identical): to the target (reward) or to the reference (protect); null when
    /// nothing in the window can be scored.
    pub distance: Option<f64>,
    /// The reference's own distance (reward windows, with a reference): what the patch should beat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_distance: Option<f64>,
    /// The patch's level against the target's partials (protect: the reference's), dB.
    pub level_db: Option<f64>,
    /// The target's evidence in words (reward windows with partials).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
    /// Another source may dominate the window (reward windows).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub another_source: Option<bool>,
    /// What else is there, in words, when there is something to say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other_source: Option<String>,
    /// The share of the window's partial readings left out as shared with another harmonic family (reward windows
    /// with partials; the words in `other_source` say which, and warn when it is most of the window).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared: Option<f64>,
    /// Processing after the instrument may be present (reward windows with partials; `other_source` says why).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub processing: Option<bool>,
    /// What the guards say here: `louder`, `gain_only`, `notes_changed`, `drowns`, `protect_broken`, `silent`.
    pub flags: Vec<String>,
    /// A protect window's bounds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protect: Option<ProtectOut>,
    /// The clips (`--listen DIR`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listen: Option<WindowListenOut>,
    /// The numbers (`--full`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<WindowDetailOut>,
}

/// A patch's overall judgement.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PhraseScoreOut {
    /// `reward + penalty` (dB): lower is better. What `rank` orders by (after the verdict).
    pub score: f64,
    /// The weighted mean of the reward windows' distances; null when none could be scored.
    pub reward: Option<f64>,
    /// The protect windows' penalty, part of `score`: 4 per dB a protect window passes its distance or level bound.
    /// The other guards are not in it: they reject (`verdict`) and are counted in `guard_penalty`.
    pub penalty: f64,
    /// What `enth phrase refine` adds to `score` for the rejecting guards (lane GFD: judge and rank `/3`, refine
    /// `/4`): half a point per cent the notes move past 20, 10 for a sub-octave or an octave up, 10 for notes its
    /// voice drops (lane FXJ), 2 per dB of drowning plus 2, 40 for silence, 10 for a broken protect window (beside its
    /// share of `penalty`); per window. 0 exactly when the verdict is not `rejected`.
    pub guard_penalty: f64,
    /// `score + guard_penalty` (lane GFD, with `guard_penalty`): refine's objective, the value it minimises with
    /// `--bounds penalty` (its `objective` and `start_objective` are this field of `score` and `start_score`).
    pub objective: f64,
    /// `ok`, `flagged` (louder, gain only) or `rejected` (notes changed, drowning, a protect bound, silence).
    pub verdict: String,
    /// Every flag, once.
    pub flags: Vec<String>,
    /// What decided the notes guard: `kept` (its own tuning is the reference's, or without one it plays the notes as
    /// written, so `notes_changed` never fires), `exact` (`/4`, lane FXJ: its own tuning sizes how far every note
    /// moved, `notes_cents`, whatever the estimate reads) or `estimate` (the pitch read from its sound). A voice that
    /// drops notes the performance plays (mono, legato or too little polyphony for the notes held at once, and not
    /// as the reference does) is never `kept`: `tuning_differs` says so first and `notes_changed` fires in the windows
    /// those notes sound in (lane FXJ).
    pub notes: String,
    /// With `notes` `exact`: how far its own tuning moves every note, cents (from the reference's, or without one
    /// from the performance's; an octave up is +1200). `notes_changed` fires past 20; the guard adds half a point per
    /// cent past 20.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes_cents: Option<f64>,
    /// What its tuning changes against the reference's (`osc1.fine 0 -> 45`), when it does; first, the notes its
    /// voice drops (`polyphony 8 -> voice mode mono: it drops 3 of the performance's notes …`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tuning_differs: Vec<String>,
}

// ---------------------------------------------------------------------------------------------------------------
// The three objects
// ---------------------------------------------------------------------------------------------------------------

/// `enth.phrase-judge/4`: one patch over the windows of a phrase.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PhraseJudgeOut {
    /// `enth.phrase-judge/4` (`/3`, lane GFD: `guard_penalty` and `objective` in `overall` and `reference_score`;
    /// `/4`, lane FXJ: `notes` `exact` with `notes_cents`, `guards.octave_up`).
    pub schema: String,
    /// The patch judged.
    pub patch: String,
    /// The target.
    pub target: PhraseTargetOut,
    /// The performance.
    pub perf: PhrasePerfOut,
    /// The reference patch, when there is one.
    pub reference: Option<String>,
    /// Per window, in the spec's order.
    pub windows: Vec<PhraseWindowOut>,
    /// Over every window.
    pub overall: PhraseScoreOut,
    /// The reference's own overall judgement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_score: Option<PhraseScoreOut>,
    /// The clips' folder (`--listen DIR`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listen: Option<String>,
    /// What to know.
    pub notes: Vec<String>,
    /// The next step.
    pub hint: String,
}

/// A window's heading in a ranking.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PhraseWindowHeadOut {
    /// Its name.
    pub name: String,
    /// `reward` or `protect`.
    pub role: String,
    /// Start, performance seconds.
    pub start_s: f64,
    /// End, performance seconds.
    pub end_s: f64,
    /// `partials` or `band`, its band and channel: `partials 30-16000 Hz mid`.
    pub focus: String,
    /// The target's evidence in words (reward windows with partials).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
    /// What else is there, in words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other_source: Option<String>,
}

/// One candidate in a ranking.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PhraseRankedOut {
    /// 1 is the best.
    pub rank: usize,
    /// The patch.
    pub patch: String,
    /// Its judgement.
    pub overall: PhraseScoreOut,
    /// Its distance per window, in the spec's order (null where nothing could be scored).
    pub distances: Vec<Option<f64>>,
    /// Why it ranks under the one above it (empty for the first).
    pub loses: Vec<String>,
    /// Per window (`--full`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub windows: Option<Vec<PhraseWindowOut>>,
}

/// The best candidate of one window, judged alone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WindowBestOut {
    /// The window.
    pub window: String,
    /// The candidate with the smallest distance there that no guard rejects there (null: none).
    pub patch: Option<String>,
    /// Its distance.
    pub distance: Option<f64>,
}

/// `enth.phrase-rank/4`: several patches over the windows, best first, with why each loses.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PhraseRankOut {
    /// `enth.phrase-rank/4` (`/3`, lane GFD: `guard_penalty` and `objective` in every `overall`; `/4`, lane FXJ, as
    /// the judge's).
    pub schema: String,
    /// The target.
    pub target: PhraseTargetOut,
    /// The performance.
    pub perf: PhrasePerfOut,
    /// The reference patch, when there is one.
    pub reference: Option<String>,
    /// The windows.
    pub windows: Vec<PhraseWindowHeadOut>,
    /// The reference's own judgement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_score: Option<PhraseScoreOut>,
    /// The candidates: not rejected before rejected, then by score (to 0.01 dB; a flagged one after an unflagged one
    /// of the same score).
    pub ranking: Vec<PhraseRankedOut>,
    /// Each window's best candidate alone (an attack and a ring-out can disagree).
    pub best_per_window: Vec<WindowBestOut>,
    /// What to know.
    pub notes: Vec<String>,
    /// The next step.
    pub hint: String,
}

/// A parameter the search was not allowed to move, and why.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PinnedOut {
    /// The address.
    pub addr: String,
    /// `protected` (`--protect`), `macro` (a macro drives it: moving it changes what the macro means; `--macro-base`
    /// frees its base) or `tuning` (it moves the notes; name it in `--free` to search it anyway).
    pub why: String,
}

/// What a refine could move.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PhraseFreeOut {
    /// What moved, as `enth match` says it.
    pub free: FreeOut,
    /// What was left out of it.
    pub pinned: Vec<PinnedOut>,
    /// Parameters a macro drives whose base value the search could move (`--macro-base`), and what that did to the
    /// range each macro sweeps.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub macro_base: Vec<MacroBaseOut>,
}

/// A macro-driven parameter whose base value refine was allowed to move (`--macro-base`). The route, its depth and
/// the macro's value stay; the macro now sweeps from the new base, so every point of the musician's automation of it
/// lands on another value of the parameter.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MacroBaseOut {
    /// The address.
    pub addr: String,
    /// The base before, in its unit.
    pub from: String,
    /// The base after, in its unit.
    pub to: String,
    /// Whether the search moved it.
    pub moved: bool,
    /// Per macro route into it: what the macro sweeps before and after.
    pub sweeps: Vec<MacroSweepOut>,
}

/// What one macro sweeps a parameter over, before and after its base moved.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MacroSweepOut {
    /// The macro (`macro1`) and its name when it has one.
    pub source: String,
    /// The route's depth (% of the parameter's range).
    pub depth: f64,
    /// The parameter at the macro's 0 and 1 before: `[from, to]` in its unit.
    pub before: [String; 2],
    /// The parameter at the macro's 0 and 1 after its base moved.
    pub after: [String; 2],
    /// The macro's range in the performance (its moves, or its patch value): `[lowest, highest]`.
    pub played: [f64; 2],
    /// The parameter over that played range before: `[from, to]` in its unit.
    pub played_before: [String; 2],
    /// The parameter over that played range after its base moved.
    pub played_after: [String; 2],
    /// In words.
    pub words: String,
}

/// A refine's settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PhraseRefineSettingsOut {
    /// The most renders (each renders the phrase once).
    pub budget: usize,
    /// The search's seed.
    pub seed: u64,
    /// Stop at or under this objective.
    pub stop_at: Option<f64>,
    /// The wall-clock cap, when given.
    pub max_seconds: Option<f64>,
    /// How the judge's rejecting guards shaped the search (`--bounds`, lane GFT): `penalty` (added to the score, the
    /// objective below) or `constraints` (kept as bounds: every candidate that keeps them ranks before every one
    /// that breaks one, and among those that keep them the reward distance alone ranks).
    pub bounds: String,
    /// The macros whose position the search could move (`--macro`, lane GFT): `macro1 (Edge)`.
    pub macros: Vec<String>,
}

/// A rejecting guard the best patch breaks (lane GFT).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BrokenBoundOut {
    /// The window.
    pub window: String,
    /// Which bound: `silent`, `protect_distance`, `protect_level`, `notes_cents`, `notes_octave`, `drowns` or
    /// `notes_dropped` (lane FXJ).
    pub bound: String,
    /// What the patch reads.
    pub value: f64,
    /// The most it may read (`drowns`: below 0).
    pub limit: f64,
    /// `dB`, `cents` or `flag`.
    pub unit: String,
}

/// A macro the search could move (`--macro`, lane GFT): its position before and after. Its routes never move.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RefineMacroOut {
    /// `macro1`.
    #[serde(rename = "macro")]
    pub macro_: String,
    /// Its name, if it has one.
    pub name: Option<String>,
    /// Its position in the start patch, 0 to 1.
    pub from: f64,
    /// In the best patch.
    pub to: f64,
    /// Whether it moved.
    pub moved: bool,
}

/// A window before and after a refine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RefineWindowOut {
    /// Its name.
    pub name: String,
    /// `reward` or `protect`.
    pub role: String,
    /// The start patch's distance.
    pub before: Option<f64>,
    /// The best patch's distance.
    pub after: Option<f64>,
    /// A protect window's bounds after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protect: Option<ProtectOut>,
    /// What the guards say about the best patch here.
    pub flags: Vec<String>,
}

/// The start and the best patch as `enth phrase judge` judges them without a reference (refine's `as_judged`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PhraseAsJudgedOut {
    /// The start's `overall`, as `enth phrase judge START --spec SPEC` prints it.
    pub start_score: PhraseScoreOut,
    /// The best patch's.
    pub score: PhraseScoreOut,
}

/// `enth.phrase-refine/5`: a patch refined with the phrase judge as the objective.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PhraseRefineOut {
    /// `enth.phrase-refine/5` (`/3`, lane GFT: `settings.bounds`, `settings.macros`, `feasible`, `broken`,
    /// `macros`; `/4`, lane GFD: `guard_penalty` and `objective` in `start_score` and `score`; `/5`, lane FXJ: the
    /// judge's `/4` scores, `reference_from`, `as_judged`).
    pub schema: String,
    /// The start patch.
    pub start: String,
    /// The target.
    pub target: PhraseTargetOut,
    /// The performance (never changed by the search).
    pub perf: PhrasePerfOut,
    /// What the search judged against (protect windows keep it, the notes guard and drowning compare with it): the
    /// spec's reference, or without one the start patch (`reference_from`).
    pub reference: String,
    /// `spec` (the spec's or `--reference`'s patch) or `start` (the spec has none: refine judged against its start, so
    /// its scores are `enth phrase judge --reference START`'s, not `enth phrase judge`'s without one; `as_judged`
    /// gives those). `/5`, lane FXJ.
    pub reference_from: String,
    /// What could move and what was pinned.
    pub free: PhraseFreeOut,
    /// The settings that shaped the result.
    pub settings: PhraseRefineSettingsOut,
    /// Why it ended: `goal`, `budget`, `time` or `exhausted`.
    pub stop: String,
    /// Renders used.
    pub renders: usize,
    /// CMA-ES runs begun.
    pub runs: usize,
    /// The objective: `score.score` plus the guards' penalty (`score.guard_penalty`: notes moved, drowning, silence,
    /// a broken protect window), so the same number as `score.objective`; what the search minimised with `--bounds
    /// penalty`. With `--bounds constraints` the search ranked by the reward distance (`score.reward`) with the bounds
    /// kept; this is still the penalised value, to compare the two.
    pub objective: f64,
    /// The start's objective (`start_score.objective`): the same number as `enth phrase judge START --reference R`'s
    /// `overall.objective`, R being `reference` (with `reference_from` `start`, the start itself; `as_judged` has the
    /// judge's without a reference).
    pub start_objective: f64,
    /// Whether the best patch keeps every rejecting guard (its verdict is not `rejected`; lane GFT).
    pub feasible: bool,
    /// The rejecting guards the best patch breaks, each with its value and limit (lane GFT).
    pub broken: Vec<BrokenBoundOut>,
    /// The macros the search could move (`--macro`), before and after (lane GFT).
    pub macros: Vec<RefineMacroOut>,
    /// The start patch's judgement.
    pub start_score: PhraseScoreOut,
    /// The best patch's judgement.
    pub score: PhraseScoreOut,
    /// With `reference_from` `start` and no protect window (lane FXJ, `/5`): the start and the best patch as `enth
    /// phrase judge` judges them with the spec as it is (no reference: the notes as written, drowning and loudness
    /// against the target alone). Absent otherwise (with a reference refine's scores are the judge's already; a
    /// protect window needs one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_judged: Option<PhraseAsJudgedOut>,
    /// Per window, before and after.
    pub windows: Vec<RefineWindowOut>,
    /// What the best patch changes, in real units.
    pub changes: Vec<ChangeOut>,
    /// The same as exact ops: `enth apply <start> --ops '<ops>'` writes the best patch.
    pub ops: Vec<serde_json::Value>,
    /// The file the best patch was written to (`--out`).
    pub wrote: Option<String>,
    /// How the search went.
    pub trace: TraceOut,
    /// What to know.
    pub notes: Vec<String>,
    /// The next step.
    pub hint: String,
}
