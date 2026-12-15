//! enth-render (L3): the offline, deterministic render, `render(patch, performance, spec) → stereo f32`.
//!
//! `render` is a pure function of (patch, performance, sample rate, render seed, engine version) (design.md §5): the
//! same inputs give the same bits on every platform (x86-64 Linux and Windows, wasm32; checked by the golden hashes
//! in CI), in debug and release, with or without FMA, and whatever the host's FTZ/DAZ setting. The host block size
//! is not an input: the renderer feeds the engine in [`DEFAULT_BLOCK`]-frame chunks, and [`render_with_block`] shows
//! that any other chunking gives the same bits.
//!
//! Times in a [`Performance`] are seconds; they become frames as `round(t · sample_rate)` in `f64`, and the engine
//! applies each event at the first 32-frame segment boundary at or after its frame. Events at the same frame apply
//! in this order: automation first, then controls (macros and the mod wheel) in performance order, then bends in
//! performance order, then channel pressure and then channel timbre moves in performance order, then notes in
//! performance order, each note's on before its off, then note pitch, note pressure and note timbre moves in
//! performance order. The tempo events (the performance's `tempo_bpm` at time 0, then its `tempo_changes`) come before
//! all of these at the same frame.
//!
//! **Pitch (lane PB).** [`Performance::bends`] is MIDI pitch bend on channel 0, where every performance note plays:
//! it moves every note, playing or started later. [`Performance::note_pitch`] moves one note (CLAP note expression
//! tuning), on top of the bend. Both are step values the engine ramps to (`enth_engine::pitch`: one segment behind a
//! stream one segment apart, at most 10 ms after a jump); [`curve_moves`] turns a curve (points, linear in cents) into
//! such steps, one per 32-frame segment boundary. Bend moves go after the controls and note pitch moves after the notes
//! on the same frame, so a bend at a note-on's frame starts the note bent, and a note's own move at its note-on's frame
//! reaches it. A performance without them renders the bits it always did.
//!
//! **Pressure and timbre (lane MPE).** [`Performance::pressure`] and [`Performance::timbre`] are channel 0's MIDI
//! channel pressure and CC 74, [`Performance::note_pressure`] and [`Performance::note_timbre`] one note's own (CLAP
//! note expressions, polyphonic key pressure, or an MPE member channel's): the `pressure` and `timbre` modulation
//! sources, ramped like the pitch (`enth_engine::expression`), ordered like the bends and the note pitch moves. An
//! MPE performance needs no zones here: the zone master's values are the channel's, and each note's member values,
//! frozen at its note-off, are its own, which sum exactly as the plugin's MPE zone does.
//!
//! **Tempo (S2a, lane TMP).** [`Performance::tempo_bpm`] is a render input like the notes: the renderer sends it to
//! the engine as a tempo event at frame 0 (and each of [`Performance::tempo_changes`] at its time), so it applies at
//! a 32-frame segment boundary and the host block size stays out of the render. A tempo outside
//! [`MIN_TEMPO_BPM`]`..=`[`MAX_TEMPO_BPM`] (20 to 999) is a [`RenderError::BadPerformance`], not clamped. A patch with
//! no tempo-synced module renders the same bits at every tempo.
//!
//! **Snapshot and resume (lane HOK).** A [`Renderer`] is a render that stops at a frame and goes on later; a copy of
//! it holds the whole engine there, so it can be resumed any number of times, each with another continuation (a
//! parameter or a macro moved from that frame on). Rendering in pieces gives exactly the bits of the whole render
//! ([`resume`]).
//!
//! The render seed ([`RenderSpec::seed`]) is the only source of randomness: free-running oscillator phases and every
//! other random stream derive from it, the module id and the note index, never from the patch. Re-rendering with
//! another seed is how the descriptors measure their noise floor.
//!
//! ```
//! use enth_patch::Patch;
//! use enth_render::{Performance, RenderSpec, render};
//!
//! let out = render(&Patch::init(), &Performance::note(60, 0.8, 0.25, 0.5), &RenderSpec::default()).unwrap();
//! assert_eq!(out.frames(), 24_000);
//! assert!(out.left.iter().any(|x| *x != 0.0));
//! ```

use core::fmt;

pub mod resume;

pub use resume::Renderer;

use enth_engine::tempo;
use enth_engine::{
    CompileError, Engine, Event, EventKind, NoteKey, PlanMap, PrepareCfg, compile_with,
};
use enth_patch::{MacroIndex, ModSource, ParamAddr, Patch};

/// The stereo voice path's switch, for [`render_with_stereo`] (re-exported so the golden harness needs no engine
/// dependency).
pub use enth_engine::StereoMode;
/// What a render's `safety` stage did ([`RenderStats::safety`]; lane SAF).
pub use enth_engine::{SafetyReading, SafetyStatus};

/// The render seed used when nothing else is given (the engine spike's, `0x0E17_5EED`). The CLI's `--seed` and a
/// challenge's seed replace it.
pub const DEFAULT_SEED: u64 = 0x0E17_5EED;

/// The canonical scoring rate.
pub const DEFAULT_SAMPLE_RATE: u32 = 48_000;

/// Frames per `Engine::process` call in [`render`]. Any other value gives the same output.
pub const DEFAULT_BLOCK: usize = 512;

/// The longest render, in seconds.
pub const MAX_SECONDS: f64 = 600.0;

/// How to render: the sample rate and the render seed. Build with [`RenderSpec::new`] or `..Default::default()`
/// (fields may be added, with defaults).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderSpec {
    /// Frames per second, 8,000–384,000.
    pub sample_rate: u32,
    /// The render seed: every random stream derives from it, the module id and the note index.
    pub seed: u64,
}

impl RenderSpec {
    /// A spec with this sample rate and seed.
    #[must_use]
    pub const fn new(sample_rate: u32, seed: u64) -> Self {
        Self { sample_rate, seed }
    }
}

impl Default for RenderSpec {
    /// 48 kHz with [`DEFAULT_SEED`].
    fn default() -> Self {
        Self::new(DEFAULT_SAMPLE_RATE, DEFAULT_SEED)
    }
}

/// One note of a performance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    /// MIDI key, 0–127 (A4 = 69 = 440 Hz).
    pub key: u8,
    /// Velocity, 0–1.
    pub velocity: f32,
    /// Note-on time in seconds, `>= 0`.
    pub on_s: f64,
    /// Note-off time in seconds, `>= on_s`. A note-off at or after the end never happens.
    pub off_s: f64,
}

impl Note {
    /// A note.
    #[must_use]
    pub const fn new(key: u8, velocity: f32, on_s: f64, off_s: f64) -> Self {
        Self {
            key,
            velocity,
            on_s,
            off_s,
        }
    }
}

/// A parameter change at a point in time: the parameter's base value is set to `value` (plain units, clamped to its
/// spec), like host automation. The engine then smooths it as the parameter's spec says (`Smoothing::Linear`
/// ramps of 10 ms for most parameters, 20 ms for `master.level`), so what the voices hear is a ramp, not a jump.
#[derive(Clone, Debug, PartialEq)]
pub struct Automation {
    /// Time in seconds, `>= 0`.
    pub time_s: f64,
    /// The parameter (`filter1.cutoff`, `master.level`).
    pub addr: ParamAddr,
    /// Plain value.
    pub value: f32,
}

/// A performance controller that is not a patch parameter (P1b lane E+): one of the eight macro knobs, or the mod
/// wheel. Text form as in routes: `macro1`…`macro8`, `modwheel`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Controller {
    /// A macro knob (its patch value is where it starts).
    Macro(MacroIndex),
    /// The mod wheel (it starts at 0).
    ModWheel,
}

impl Controller {
    /// The controller a route source names, if it is one (`macro3`, `modwheel`); `None` for velocity, key or a
    /// module.
    #[must_use]
    pub fn from_source(src: &ModSource) -> Option<Self> {
        match src {
            ModSource::Macro(i) => Some(Controller::Macro(*i)),
            ModSource::ModWheel => Some(Controller::ModWheel),
            ModSource::Velocity
            | ModSource::Key
            | ModSource::Pressure
            | ModSource::Timbre
            | ModSource::Module(_) => None,
        }
    }
}

impl fmt::Display for Controller {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Controller::Macro(i) => write!(f, "macro{}", i.one_based()),
            Controller::ModWheel => f.write_str("modwheel"),
        }
    }
}

impl core::str::FromStr for Controller {
    type Err = RenderError;

    /// `macro1`…`macro8` or `modwheel`.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        s.parse::<ModSource>()
            .ok()
            .as_ref()
            .and_then(Controller::from_source)
            .ok_or_else(|| {
                RenderError::BadPerformance(format!(
                    "'{s}' is not a controller: macro1..macro8 or modwheel"
                ))
            })
    }
}

/// A controller move at a point in time (P1b lane E+): the macro or the mod wheel is set to `value` (0–1), which the
/// engine smooths over 10 ms, as the plugin does with a host's macro automation or a MIDI mod wheel. This is what
/// lets a CLI render express a plugin performance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Control {
    /// Time in seconds, `>= 0`.
    pub time_s: f64,
    /// The macro or the mod wheel.
    pub controller: Controller,
    /// Position, 0–1.
    pub value: f32,
}

/// A tempo change during a render (S2a, lane TMP): from `time_s` on, the tempo is `bpm`. The engine applies it at
/// the first 32-frame segment boundary at or after the frame, like every event; a synced module's phase stays
/// continuous across it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TempoChange {
    /// Time in seconds, `>= 0`.
    pub time_s: f64,
    /// The new tempo in beats per minute, [`MIN_TEMPO_BPM`] to [`MAX_TEMPO_BPM`].
    pub bpm: f64,
}

/// A channel pitch-bend move (lane PB): from `time_s` on, MIDI channel 0, where every performance note plays, is
/// bent by `semitones`; it moves every note, playing or started later, and adds to each note's own
/// [`NotePitch`]. The engine ramps to the new value (`enth_engine::pitch`). What a plugin gets from a MIDI pitch bend
/// is `enth_engine::bend_semitones(value, range)`: a performance that means to match one uses that function (the CLI's
/// `bend` does).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bend {
    /// Time in seconds, `>= 0`.
    pub time_s: f64,
    /// The bend in semitones, within ±[`MAX_PITCH_OFFSET`].
    pub semitones: f32,
}

/// A per-note pitch move (lane PB; CLAP note expression tuning): from `time_s` on, note `note` (its index in
/// [`Performance::notes`]) is offset by `semitones`, on top of the bend. It must come at or after the note's note-on
/// frame (the engine moves playing notes only); after the note-off it still moves the note's release while it sounds.
/// The engine ramps to the new value (`enth_engine::pitch`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NotePitch {
    /// Time in seconds, `>= 0`, at or after the note's note-on.
    pub time_s: f64,
    /// The note, as its index in [`Performance::notes`].
    pub note: usize,
    /// The offset in semitones, within ±[`MAX_PITCH_OFFSET`].
    pub semitones: f32,
}

/// A channel expression move (lane MPE): from `time_s` on, MIDI channel 0, where every performance note plays, has
/// the pressure (0–1) or the timbre (−1..1, 0 at rest) `value`; it reaches every note, playing, released or started
/// later, and adds to each note's own [`NoteExpression`] (`enth_engine::expression`). What a plugin gets from MIDI
/// channel pressure is `enth_engine::midi::pressure_value(raw)`, from CC 74 `enth_engine::midi::timbre_value(raw)`:
/// a performance that means to match one uses those functions (the CLI's `perf` does). As an MPE performance it is
/// the zone master channel's value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChannelExpression {
    /// Time in seconds, `>= 0`.
    pub time_s: f64,
    /// Pressure 0–1, or timbre −1..1.
    pub value: f32,
}

/// A per-note expression move (lane MPE; CLAP note expression pressure or brightness, MIDI polyphonic key pressure, or
/// an MPE member channel's pressure or CC 74): from `time_s` on, note `note` (its index in [`Performance::notes`]) has
/// its own pressure (0–1) or timbre (−1..1) `value`, on top of the channel's [`ChannelExpression`]. It must come at
/// or after the note's note-on frame; after the note-off it still moves the note's release while it sounds (an MPE
/// member value is frozen at the note-off: the CLI's importers stop the curve there).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteExpression {
    /// Time in seconds, `>= 0`, at or after the note's note-on.
    pub time_s: f64,
    /// The note, as its index in [`Performance::notes`].
    pub note: usize,
    /// Pressure 0–1, or timbre −1..1.
    pub value: f32,
}

/// The largest pitch offset a [`Bend`] or a [`NotePitch`] may carry, in semitones (the engine's clamp).
pub const MAX_PITCH_OFFSET: f32 = enth_engine::pitch::MAX_OFFSET;

/// A point of a pitch curve (lane PB): `cents` at `time_s`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PitchPoint {
    /// Time in seconds.
    pub time_s: f64,
    /// The offset in cents.
    pub cents: f64,
}

/// A pitch curve's value at `t`: linear in cents between the points (in time order; two points at one time make a
/// step), the first point's value before it and the last one's after it, 0 for no points.
#[must_use]
pub fn curve_at(points: &[PitchPoint], t: f64) -> f64 {
    let Some(first) = points.first() else {
        return 0.0;
    };
    let i = points.partition_point(|p| p.time_s <= t);
    if i == 0 {
        return first.cents;
    }
    let a = points[i - 1];
    match points.get(i) {
        Some(b) => a.cents + (b.cents - a.cents) * (t - a.time_s) / (b.time_s - a.time_s),
        None => a.cents,
    }
}

/// The steps that play a pitch curve (lane PB): `offset_cents + curve(t)` ([`curve_at`]) sampled at `from_s`, then
/// at every 32-frame segment boundary after it (`k · 32 / sample_rate` seconds) up to the first boundary at or after
/// the last point and before `until_s`, each converted to semitones by `semitones` (the identity cast for a note's
/// curve, the 14-bit grid of a bend range for a bend). A sample equal to the previous one, starting from 0, gives no
/// step, so a curve that stays at 0 gives none. Returns `(time_s, semitones)` in time order.
#[must_use]
pub fn curve_moves(
    points: &[PitchPoint],
    offset_cents: f64,
    from_s: f64,
    until_s: f64,
    sample_rate: u32,
    semitones: impl Fn(f64) -> f32,
) -> Vec<(f64, f32)> {
    let end_s = points.last().map_or(from_s, |p| p.time_s);
    segment_moves(from_s, until_s, end_s, sample_rate, |t| {
        semitones((offset_cents + curve_at(points, t)) / 100.0)
    })
}

/// The steps that play any curve `value(t)` (lane MPE: pressure and timbre; [`curve_moves`] for pitch): sampled at
/// `from_s`, then at every 32-frame segment boundary after it up to the first boundary at or after `end_s` (the
/// curve's last point) and before `until_s`. A sample equal to the previous one, starting from 0, gives no step.
/// Returns `(time_s, value)` in time order.
#[must_use]
pub fn segment_moves(
    from_s: f64,
    until_s: f64,
    end_s: f64,
    sample_rate: u32,
    value: impl Fn(f64) -> f32,
) -> Vec<(f64, f32)> {
    let sr = f64::from(sample_rate);
    let seg = enth_engine::SEG as u64;
    let mut out = Vec::new();
    let mut last = 0.0f32;
    let mut push = |t: f64, out: &mut Vec<(f64, f32)>| {
        let v = value(t);
        if v.to_bits() != last.to_bits() {
            last = v;
            out.push((t, v));
        }
    };
    if !(from_s.is_finite() && from_s < until_s) {
        return out;
    }
    push(from_s, &mut out);
    let mut b = ((from_s * sr).round() as u64 / seg + 1) * seg;
    loop {
        let t = b as f64 / sr;
        if t >= until_s {
            break;
        }
        push(t, &mut out);
        if t >= end_s {
            break;
        }
        b += seg;
    }
    out
}

/// What is played: notes, automation, controller moves, the tempo and the length of the render. Build with
/// `..Default::default()` (fields may be added, with defaults), or [`Performance::note`].
#[derive(Clone, Debug, PartialEq)]
pub struct Performance {
    /// The notes, in any order (same-frame events follow this order).
    pub notes: Vec<Note>,
    /// Parameter changes, in any order.
    pub automation: Vec<Automation>,
    /// Macro and mod-wheel moves, in any order (P1b lane E+).
    pub controls: Vec<Control>,
    /// Length of the render in seconds (frames = `round(duration_s · sample_rate)`).
    pub duration_s: f64,
    /// The tempo in beats per minute from the start, a deterministic render input (S2a decision D5): what a
    /// tempo-synced module (an `lfo` with `sync`, later the `mseg` and the `delay`) reads. Default
    /// [`DEFAULT_TEMPO_BPM`] (140); [`MIN_TEMPO_BPM`] to [`MAX_TEMPO_BPM`] (20 to 999) or the render is refused. The
    /// renderer sends it as a tempo event at frame 0; a patch with no synced module renders the same bits at every
    /// tempo.
    pub tempo_bpm: f64,
    /// Tempo changes during the render, in any order (same-frame changes apply in this order), each applied at the
    /// first segment boundary at or after its time. Empty by default; `enth render --bpm` sets only `tempo_bpm`.
    pub tempo_changes: Vec<TempoChange>,
    /// Pitch-bend moves of channel 0 (lane PB), in any order (same-frame moves apply in this order). Empty by default.
    pub bends: Vec<Bend>,
    /// Per-note pitch moves (lane PB), in any order (same-frame moves apply in this order). Empty by default.
    pub note_pitch: Vec<NotePitch>,
    /// Pressure moves of channel 0 (lane MPE), 0–1, in any order. Empty by default.
    pub pressure: Vec<ChannelExpression>,
    /// Timbre moves of channel 0 (lane MPE), −1..1, in any order. Empty by default.
    pub timbre: Vec<ChannelExpression>,
    /// Per-note pressure moves (lane MPE), 0–1, in any order. Empty by default.
    pub note_pressure: Vec<NoteExpression>,
    /// Per-note timbre moves (lane MPE), −1..1, in any order. Empty by default.
    pub note_timbre: Vec<NoteExpression>,
}

pub use tempo::{DEFAULT_TEMPO_BPM, MAX_TEMPO_BPM, MIN_TEMPO_BPM, is_valid as tempo_is_valid};

/// The 14-bit MIDI pitch bend conversions the plugin uses (lane PB), for performances that mean to match a MIDI bend.
pub use enth_engine::pitch::{BEND_CENTRE, BEND_MAX, bend_semitones, bend_value};

/// The 7-bit MIDI pressure and CC 74 conversions the plugin uses (lane MPE), for performances that mean to match MIDI.
pub use enth_engine::midi::{pressure_raw, pressure_value, timbre_raw, timbre_value};

/// The MIDI expression state machine the plugin runs (lane MPE), for importers that read MIDI the same way, and the
/// MPE zone layout.
pub use enth_engine::{
    expression::{Role, Zones},
    midi,
};

impl Default for Performance {
    fn default() -> Self {
        Self {
            notes: Vec::new(),
            automation: Vec::new(),
            controls: Vec::new(),
            duration_s: 0.0,
            tempo_bpm: DEFAULT_TEMPO_BPM,
            tempo_changes: Vec::new(),
            bends: Vec::new(),
            note_pitch: Vec::new(),
            pressure: Vec::new(),
            timbre: Vec::new(),
            note_pressure: Vec::new(),
            note_timbre: Vec::new(),
        }
    }
}

impl Performance {
    /// One note at time 0, held for `hold_s`, in a render of `duration_s`.
    #[must_use]
    pub fn note(key: u8, velocity: f32, hold_s: f64, duration_s: f64) -> Self {
        Self {
            notes: vec![Note::new(key, velocity, 0.0, hold_s)],
            duration_s,
            ..Self::default()
        }
    }
}

/// Counters from a render.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RenderStats {
    /// Note-ons played.
    pub notes: u64,
    /// Note-ons dropped because no voice could be given. Always 0 in practice: when polyphony is full the engine
    /// steals a voice (the oldest released one, else the oldest held one), counted in the engine's `stolen_voices`.
    pub dropped_notes: u64,
    /// Events dropped because the engine's event queue was full (never, for sane performances).
    pub dropped_events: u64,
    /// Voices still sounding at the end.
    pub voices_at_end: usize,
    /// The plan ran the stereo voice path (its stereo flag; lane SVP). Set by the patch alone when an enabled `wt`
    /// has `unison` of 2 or more (lane UNI), or by forcing it ([`render_with_stereo`]); `false` for every other patch.
    pub stereo: bool,
    /// What the patch's `safety` stage did: its ceiling, the deepest gain reduction and how long it acted (lane SAF;
    /// `None` when the patch has none).
    pub safety: Option<SafetyStatus>,
    /// Non-finite samples the engine replaced by silence at its output (0 for every sound patch; lane SAF).
    pub non_finite_samples: u64,
}

/// A stereo render.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderOutput {
    /// Frames per second.
    pub sample_rate: u32,
    /// Left channel.
    pub left: Vec<f32>,
    /// Right channel (same length).
    pub right: Vec<f32>,
    /// Counters.
    pub stats: RenderStats,
}

impl RenderOutput {
    /// Frames per channel.
    #[must_use]
    pub fn frames(&self) -> usize {
        self.left.len()
    }

    /// Interleaved `L R L R …` (for WAV files and hashes).
    #[must_use]
    pub fn interleaved(&self) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.left.len() * 2);
        for (l, r) in self.left.iter().zip(&self.right) {
            out.push(*l);
            out.push(*r);
        }
        out
    }

    /// The mid signal `(L + R) / 2` (for mono analysis).
    #[must_use]
    pub fn mid(&self) -> Vec<f32> {
        self.left
            .iter()
            .zip(&self.right)
            .map(|(l, r)| 0.5 * (l + r))
            .collect()
    }

    /// The largest absolute sample on either channel.
    #[must_use]
    pub fn peak(&self) -> f32 {
        self.left
            .iter()
            .chain(&self.right)
            .fold(0.0f32, |m, x| m.max(x.abs()))
    }
}

/// Why a render could not run.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum RenderError {
    /// The patch does not compile.
    Compile(CompileError),
    /// The spec is out of range.
    BadSpec(String),
    /// The performance has a bad time, key or velocity.
    BadPerformance(String),
    /// An automation address names no parameter of the patch.
    UnknownParam(String),
}

impl RenderError {
    /// A stable snake-case code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            RenderError::Compile(e) => e.code(),
            RenderError::BadSpec(_) => "bad_spec",
            RenderError::BadPerformance(_) => "bad_performance",
            RenderError::UnknownParam(_) => "unknown_param",
        }
    }
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RenderError::Compile(e) => write!(f, "{e}"),
            RenderError::BadSpec(m) | RenderError::BadPerformance(m) => f.write_str(m),
            RenderError::UnknownParam(a) => write!(
                f,
                "automation names '{a}', which is not a parameter of this patch"
            ),
        }
    }
}

impl std::error::Error for RenderError {}

impl From<CompileError> for RenderError {
    fn from(e: CompileError) -> Self {
        RenderError::Compile(e)
    }
}

/// Render `perf` through `patch` (see the crate docs).
///
/// # Errors
/// A patch that does not compile, a sample rate outside 8–384 kHz, or a bad performance (non-finite or negative
/// times, an off before its on, a key above 127, a velocity outside 0–1, a length over [`MAX_SECONDS`], automation
/// of an unknown parameter or with a non-finite value, a control value outside 0–1, a tempo outside 20–999 BPM, a
/// bend or note pitch beyond ±96 semitones, a note pitch move for no note or before its note's note-on).
pub fn render(
    patch: &Patch,
    perf: &Performance,
    spec: &RenderSpec,
) -> Result<RenderOutput, RenderError> {
    render_with_block(patch, perf, spec, DEFAULT_BLOCK)
}

/// [`render`] with the engine fed `block` frames per call (at least 1). The output is the same for every block size;
/// this exists so tests can show it.
///
/// # Errors
/// As [`render`].
pub fn render_with_block(
    patch: &Patch,
    perf: &Performance,
    spec: &RenderSpec,
    block: usize,
) -> Result<RenderOutput, RenderError> {
    render_with_stereo(patch, perf, spec, block, StereoMode::Auto)
}

/// [`render_with_block`] with a say in the engine's stereo voice path (lane SVP): [`StereoMode::Forced`] runs the
/// patch through the stereo path with mono content, which must give the same bits as [`render`] (the golden harness
/// checks every case without a unison `wt`). [`StereoMode::Off`] runs the mono path whatever the patch has: a unison
/// `wt` then renders the mono mix of its copies (lane UNI). [`StereoMode::Auto`] is `render_with_block`.
///
/// # Errors
/// As [`render`].
pub fn render_with_stereo(
    patch: &Patch,
    perf: &Performance,
    spec: &RenderSpec,
    block: usize,
    stereo: StereoMode,
) -> Result<RenderOutput, RenderError> {
    let sr = f64::from(spec.sample_rate);
    let cfg = check_spec(spec)?;
    let frames = check_head(perf, sr)?;
    let (plan, map) = compile_with(patch, &cfg, stereo)?;
    let stereo_path = plan.is_stereo();
    let events = timed_events(patch, &map, perf, sr)?;

    let mut engine = Engine::new(plan, spec.seed);
    let mut left = vec![0.0f32; frames];
    let mut right = vec![0.0f32; frames];
    let mut next = 0;
    play_span(
        &mut engine,
        &events,
        &mut next,
        (0, frames),
        block,
        &mut left,
        &mut right,
    );
    Ok(RenderOutput {
        sample_rate: spec.sample_rate,
        left,
        right,
        stats: stats_of(&engine, stereo_path),
    })
}

/// The prepare configuration of `spec`, or [`RenderError::BadSpec`].
fn check_spec(spec: &RenderSpec) -> Result<PrepareCfg, RenderError> {
    let cfg = PrepareCfg::new(spec.sample_rate as f32);
    if cfg.is_supported() {
        Ok(cfg)
    } else {
        Err(RenderError::BadSpec(format!(
            "sample_rate {} is outside 8000..=384000",
            spec.sample_rate
        )))
    }
}

/// What is checked before the patch compiles: the length (returned in frames) and the tempos.
fn check_head(perf: &Performance, sr: f64) -> Result<usize, RenderError> {
    let d = perf.duration_s;
    if !(d.is_finite() && (0.0..=MAX_SECONDS).contains(&d)) {
        return Err(RenderError::BadPerformance(format!(
            "duration_s {d} is outside 0..={MAX_SECONDS}"
        )));
    }
    let frames = (d * sr).round() as usize;
    if !tempo::is_valid(perf.tempo_bpm) {
        return Err(RenderError::BadPerformance(format!(
            "tempo_bpm {} is outside {MIN_TEMPO_BPM}..={MAX_TEMPO_BPM}",
            perf.tempo_bpm
        )));
    }
    for t in &perf.tempo_changes {
        if !(t.time_s.is_finite() && t.time_s >= 0.0 && tempo::is_valid(t.bpm)) {
            return Err(RenderError::BadPerformance(format!(
                "tempo change to {} BPM at time {}: times are finite and >= 0, tempos {MIN_TEMPO_BPM}..={MAX_TEMPO_BPM}",
                t.bpm, t.time_s
            )));
        }
    }
    Ok(frames)
}

/// The performance as the engine's events, `(frame, event)` sorted by frame; a stable sort keeps the order of the
/// crate docs for same-frame events.
fn timed_events(
    patch: &Patch,
    map: &PlanMap,
    perf: &Performance,
    sr: f64,
) -> Result<Vec<(u64, EventKind)>, RenderError> {
    let to_frame = |t: f64| (t * sr).round() as u64;
    // (frame, event); a stable sort by frame keeps the order below for same-frame events.
    let mut events: Vec<(u64, EventKind)> = Vec::with_capacity(
        1 + perf.tempo_changes.len()
            + perf.automation.len()
            + perf.controls.len()
            + perf.bends.len()
            + perf.pressure.len()
            + perf.timbre.len()
            + 2 * perf.notes.len()
            + perf.note_pitch.len()
            + perf.note_pressure.len()
            + perf.note_timbre.len(),
    );
    events.push((
        0,
        EventKind::Tempo {
            bpm: perf.tempo_bpm,
        },
    ));
    for t in &perf.tempo_changes {
        events.push((to_frame(t.time_s), EventKind::Tempo { bpm: t.bpm }));
    }
    for a in &perf.automation {
        if !(a.time_s.is_finite() && a.time_s >= 0.0) {
            return Err(RenderError::BadPerformance(format!(
                "automation of {} at time {}: times are finite and >= 0",
                a.addr, a.time_s
            )));
        }
        if !a.value.is_finite() {
            return Err(RenderError::BadPerformance(format!(
                "automation of {} to {}: values are finite",
                a.addr, a.value
            )));
        }
        match map.get(&a.addr) {
            Some(id) => events.push((to_frame(a.time_s), EventKind::Param { id, value: a.value })),
            // A parameter of a disabled module: it exists, and changing it changes nothing.
            None if patch.spec(&a.addr).is_some() => {}
            None => return Err(RenderError::UnknownParam(a.addr.to_string())),
        }
    }
    for c in &perf.controls {
        let ok = c.time_s.is_finite() && c.time_s >= 0.0 && (0.0..=1.0).contains(&c.value);
        if !ok {
            return Err(RenderError::BadPerformance(format!(
                "control of {} to {} at time {}: times are finite and >= 0, values 0-1",
                c.controller, c.value, c.time_s
            )));
        }
        let kind = match c.controller {
            Controller::Macro(i) => EventKind::Macro {
                index: i.get() as u8,
                value: c.value,
            },
            Controller::ModWheel => EventKind::ModWheel { value: c.value },
        };
        events.push((to_frame(c.time_s), kind));
    }
    let pitch_ok = |s: f32| s.is_finite() && s.abs() <= MAX_PITCH_OFFSET;
    for b in &perf.bends {
        if !(b.time_s.is_finite() && b.time_s >= 0.0 && pitch_ok(b.semitones)) {
            return Err(RenderError::BadPerformance(format!(
                "bend to {} semitones at time {}: times are finite and >= 0, bends within +-{MAX_PITCH_OFFSET} semitones",
                b.semitones, b.time_s
            )));
        }
        events.push((
            to_frame(b.time_s),
            EventKind::Bend {
                channel: 0,
                semitones: b.semitones,
            },
        ));
    }
    for (lane, moves, lo) in [
        ("pressure", &perf.pressure, 0.0f32),
        ("timbre", &perf.timbre, -1.0),
    ] {
        for m in moves {
            if !(m.time_s.is_finite() && m.time_s >= 0.0 && (lo..=1.0).contains(&m.value)) {
                return Err(RenderError::BadPerformance(format!(
                    "{lane} move to {} at time {}: times are finite and >= 0, values {lo}-1",
                    m.value, m.time_s
                )));
            }
            let kind = if lane == "pressure" {
                EventKind::ChannelPressure {
                    channel: 0,
                    value: m.value,
                }
            } else {
                EventKind::ChannelTimbre {
                    channel: 0,
                    value: m.value,
                }
            };
            events.push((to_frame(m.time_s), kind));
        }
    }
    for (i, n) in perf.notes.iter().enumerate() {
        let times_ok =
            n.on_s.is_finite() && n.off_s.is_finite() && n.on_s >= 0.0 && n.off_s >= n.on_s;
        if !times_ok || n.key > 127 || !(0.0..=1.0).contains(&n.velocity) {
            return Err(RenderError::BadPerformance(format!(
                "note {i}: key {} velocity {} on {} s off {} s (keys 0-127, velocity 0-1, 0 <= on <= off)",
                n.key, n.velocity, n.on_s, n.off_s
            )));
        }
        let key = NoteKey::new(n.key, i32::try_from(i).unwrap_or(i32::MAX));
        events.push((
            to_frame(n.on_s),
            EventKind::NoteOn {
                key,
                velocity: n.velocity,
            },
        ));
        events.push((to_frame(n.off_s), EventKind::NoteOff { key, velocity: 0.0 }));
    }
    for p in &perf.note_pitch {
        let Some(n) = perf.notes.get(p.note) else {
            return Err(RenderError::BadPerformance(format!(
                "note pitch move for note {}: the performance has {} notes",
                p.note,
                perf.notes.len()
            )));
        };
        let ok = p.time_s.is_finite()
            && p.time_s >= 0.0
            && pitch_ok(p.semitones)
            && to_frame(p.time_s) >= to_frame(n.on_s);
        if !ok {
            return Err(RenderError::BadPerformance(format!(
                "note {} pitch move to {} semitones at time {}: times are finite and at or after the note-on ({} s), offsets within +-{MAX_PITCH_OFFSET} semitones",
                p.note, p.semitones, p.time_s, n.on_s
            )));
        }
        let key = NoteKey::new(n.key, i32::try_from(p.note).unwrap_or(i32::MAX));
        events.push((
            to_frame(p.time_s),
            EventKind::NotePitch {
                key,
                semitones: p.semitones,
            },
        ));
    }
    for (lane, moves, lo) in [
        ("pressure", &perf.note_pressure, 0.0f32),
        ("timbre", &perf.note_timbre, -1.0),
    ] {
        for m in moves {
            let Some(n) = perf.notes.get(m.note) else {
                return Err(RenderError::BadPerformance(format!(
                    "note {lane} move for note {}: the performance has {} notes",
                    m.note,
                    perf.notes.len()
                )));
            };
            let ok = m.time_s.is_finite()
                && m.time_s >= 0.0
                && (lo..=1.0).contains(&m.value)
                && to_frame(m.time_s) >= to_frame(n.on_s);
            if !ok {
                return Err(RenderError::BadPerformance(format!(
                    "note {} {lane} move to {} at time {}: times are finite and at or after the note-on ({} s), values {lo}-1",
                    m.note, m.value, m.time_s, n.on_s
                )));
            }
            let key = NoteKey::new(n.key, i32::try_from(m.note).unwrap_or(i32::MAX));
            let kind = if lane == "pressure" {
                EventKind::NotePressure {
                    key,
                    value: m.value,
                }
            } else {
                EventKind::NoteTimbre {
                    key,
                    value: m.value,
                }
            };
            events.push((to_frame(m.time_s), kind));
        }
    }
    events.sort_by_key(|(frame, _)| *frame);
    Ok(events)
}

/// Feed `engine` the frames `span.0..span.1` (`left` and `right` hold exactly those) in chunks that end on multiples
/// of `block` counted from frame 0, each with the events of `events[*next..]` whose frame falls inside it; `*next`
/// moves past them. The chunks are the ones a render from frame 0 uses, whatever frame the span starts at, so the
/// engine's event queue sees what it would have seen (lane HOK).
fn play_span(
    engine: &mut Engine,
    events: &[(u64, EventKind)],
    next: &mut usize,
    span: (usize, usize),
    block: usize,
    left: &mut [f32],
    right: &mut [f32],
) {
    let (from, to) = span;
    let block = block.max(1);
    let mut chunk: Vec<Event> = Vec::new();
    let mut start = from;
    while start < to {
        let end = ((start / block + 1) * block).min(to);
        chunk.clear();
        while let Some(&(frame, kind)) = events.get(*next) {
            if frame >= end as u64 {
                break;
            }
            chunk.push(Event {
                offset: (frame - start as u64) as u32,
                kind,
            });
            *next += 1;
        }
        engine.process(
            &mut left[start - from..end - from],
            &mut right[start - from..end - from],
            &chunk,
        );
        start = end;
    }
}

/// The counters of a render that ended with `engine`.
fn stats_of(engine: &Engine, stereo: bool) -> RenderStats {
    let s = engine.stats();
    RenderStats {
        notes: s.notes,
        dropped_notes: s.dropped_notes,
        dropped_events: s.dropped_events,
        voices_at_end: engine.active_voices().len(),
        stereo,
        safety: engine.safety(),
        non_finite_samples: s.non_finite_samples,
    }
}
