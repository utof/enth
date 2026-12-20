//! The saved state, version 1: the patch (with its slot assignments and macros) plus the per-instance state outside
//! it (monitor bypass, editor preferences), each versioned, with fixtures and a migration hook (lane S1s for the
//! types and v1, lane S2s for later versions and the host-state-load history policy).
//!
//! # Layout
//!
//! The plugin persists two nice-plug fields, both permanent names (docs/naming.md, docs/architecture.md):
//!
//! | Field | Text | Versioned by |
//! | --- | --- | --- |
//! | [`PATCH_FIELD`] `patch` | exactly `Patch::to_json()`, carried as raw JSON (never re-parsed through `serde_json::Value`, which would widen `f32`s) | the patch file's own `schema` number and `enth_patch::migrate` |
//! | [`INSTANCE_FIELD`] `enth` | an [`InstanceState`]: `{"schema":"enth.plugin-state/1","monitor":{…},"ui":{…}}`, plus the optional `game` and `preset` objects R1/S1 reserves and the optional `learn` object R2 reserves (absent until used) | its `schema` string, [`STATE_SCHEMA`], and [`INSTANCE_STEPS`] |
//!
//! So a plugin state's `patch` and a `.patch.json` are interchangeable, and loading one goes through
//! `enth_patch::file::load` and its migrations, the same path as `enth render`. The 64 slot assignments and the 8
//! macros (value and name) live in the patch; the 72 host values are persisted by nice-plug's own `params` map and
//! are never needed to rebuild the sound (the patch wins at load: [`crate::bridge`]).
//!
//! # Rules
//!
//! - **Byte-deterministic.** Saving the same session twice gives the same bytes (no maps in persisted types; fields
//!   in declaration order), which clap-validator's `state-reproducibility-binary` test requires.
//! - **Never panics, bounded.** Each field is at most [`MAX_FIELD_BYTES`]; bad input is a typed [`StateError`] with
//!   a code and a hint (nice-plug #85 aborted a host on a bad state length).
//! - **The patch loads independently of the instance state.** A broken `enth` field gives the default instance
//!   state; a broken `patch` field gives the init patch. Either way the load reports what happened ([`LoadReport`]).
//! - **Versions.** Adding an optional field with a default keeps schema 1 (older readers ignore unknown fields,
//!   newer readers default missing ones). Anything else bumps the version, appends a step to [`INSTANCE_STEPS`]
//!   and adds a fixture under `tests/fixtures/state/v<N>/`. A newer schema than this build knows is refused
//!   (`schema_too_new`), never guessed.
//! - nice-plug sets fields in name order, so `enth` arrives before `patch`; the two loads are independent, so the
//!   order does not matter.

use enth_patch::error::Invalid;
use enth_patch::file::Loaded;
use enth_patch::migrate::MigrationNote;
use enth_patch::{Patch, apply_all};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::{Session, SessionError, ShellRequest};

/// The nice-plug field that holds the patch.
pub const PATCH_FIELD: &str = "patch";

/// The nice-plug field that holds the [`InstanceState`].
pub const INSTANCE_FIELD: &str = "enth";

/// The instance state's schema family.
pub const STATE_KIND: &str = "enth.plugin-state";

/// The instance state version this build writes.
pub const STATE_VERSION: u32 = 1;

/// The `schema` string this build writes: `enth.plugin-state/1`.
pub const STATE_SCHEMA: &str = "enth.plugin-state/1";

/// The most bytes either field may hold. A maximum patch (20 modules, 64 routes, 64 slots, names) is about 20 KB.
pub const MAX_FIELD_BYTES: usize = 1 << 20;

/// One instance-state migration step: version `i + 1` in, version `i + 2` out, as JSON. An `Err` is a plain message
/// (the input does not look like its version).
pub type InstanceStep = fn(Value) -> Result<Value, String>;

/// `INSTANCE_STEPS[i]` migrates version `i + 1` to `i + 2`. Its length is `STATE_VERSION - 1`, checked by the
/// compiler: bumping the version without a step does not build. Version 1 has none.
pub static INSTANCE_STEPS: [InstanceStep; (STATE_VERSION - 1) as usize] = [];

/// Per-instance state outside the patch: not hashed, never part of the sound, persisted in the `enth` field.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct InstanceState {
    /// Monitoring switches.
    pub monitor: MonitorState,
    /// Editor preferences (the editor is rebuilt on every open, so its view state lives here).
    pub ui: UiState,
    /// The Recreate round to resume (lane SG; reserved by lane S0r for R1/S1): the live round's saved record
    /// ([`crate::game::RoundRecord`]), which the session mutates in place and keeps `None` while no round is live.
    /// Optional and omitted when `None`, so a state without a round saves the same bytes as before the field existed
    /// (state version 1: an optional field with a default), and older builds ignore it. A host load reconciles it
    /// with the live round ([`Session::load_instance`]; docs/session.md, "The Recreate round"). Read leniently
    /// ([`GameState::lenient`](crate::game::GameState::lenient)): a `game` object this build cannot decode keeps its
    /// round's stash and never fails the rest of the field (F1r review M3).
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::game::lenient_game"
    )]
    pub game: Option<crate::game::GameState>,
    /// The instance's preset bookkeeping (lane PBC; reserved by lane S0r for R1/S1). Optional and omitted when
    /// `None`, like `game`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset: Option<crate::presets::PresetState>,
    /// The lesson in flight (lane SL; reserved by lane S0l for R2): its reference, its step and the stash of the
    /// player's own patch, so a reload resumes the lesson. Optional and omitted when `None`, like `game`, so a state
    /// without a lesson saves the same bytes as before the field existed (state version 1: an optional field with a
    /// default), and older builds ignore it. Read leniently ([`LearnState::lenient`](crate::learn::LearnState::lenient)): a
    /// `learn` object this build cannot decode keeps its stash and never fails the rest of the field.
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::learn::lenient_learn"
    )]
    pub learn: Option<crate::learn::LearnState>,
    /// MIDI input settings (lane PB: the pitch-bend range; lane MPE: the MPE mode). Optional and omitted when `None`,
    /// which means the defaults ([`MidiState::default`], a range of [`DEFAULT_BEND_RANGE`], MPE off); the session
    /// stores `None` for the defaults, so a state that never changed them saves the same bytes as before the field
    /// existed (state version 1). Read leniently: a `midi` object this build cannot decode gives the defaults and
    /// never fails the rest of the field.
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_midi"
    )]
    pub midi: Option<MidiState>,
}

/// The pitch-bend range of an instance that never set one, in semitones: a full MIDI bend (14-bit 0 or 16,383) is
/// ±2 semitones, the General MIDI default and `enth.perf/1`'s default `bend_range`.
pub const DEFAULT_BEND_RANGE: u8 = 2;

/// The widest pitch-bend range, in semitones (the engine clamps every pitch offset to ±96).
pub const MAX_BEND_RANGE: u8 = 96;

/// MIDI input settings (lane PB).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MidiState {
    /// What a full MIDI pitch bend means, in whole semitones, 0 to [`MAX_BEND_RANGE`] (a larger value reads as 96):
    /// 2 is the General MIDI default, 12 an octave, 48 MPE's per-note convention; 0 ignores pitch bend. A 14-bit
    /// value `v` bends by `(v − 8192) / 8192 × range` below the centre and `(v − 8192) / 8191 × range` above it
    /// (`enth_engine::bend_semitones`), exactly what `enth render` plays for a performance's `bend` with the same
    /// `bend_range`. An integer, so the saved bytes never depend on float formatting.
    pub bend_range: u8,
    /// MPE mode (lane MPE): the zone layout the instance starts with, omitted when off (so a state without it saves
    /// the bytes it did before lane MPE, and an older state loads as off). An MPE Configuration Message from the host
    /// changes the layout while playing but not this saved setting. Under MPE the bend range of a zone's channels is
    /// MPE's (48 on member channels, 2 on the master, until an RPN 0 sets another); `bend_range` stays the range of
    /// the channels outside the zones.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mpe: Option<MpeZones>,
}

impl Default for MidiState {
    fn default() -> Self {
        MidiState {
            bend_range: DEFAULT_BEND_RANGE,
            mpe: None,
        }
    }
}

impl MidiState {
    /// The `midi` object to store for `bend_range` and `mpe` (`None` for the defaults: no `midi` object).
    pub fn stored(bend_range: u8, mpe: Option<MpeZones>) -> Option<MidiState> {
        let mpe = mpe.map(MpeZones::normal).filter(|z| !z.is_off());
        (bend_range != DEFAULT_BEND_RANGE || mpe.is_some()).then_some(MidiState { bend_range, mpe })
    }
}

/// An MPE zone layout (lane MPE; MPE 1.0 section 2): the number of member channels of the lower zone (master
/// channel 1, members from channel 2 up) and of the upper zone (master channel 16, members from channel 15 down),
/// 0 for no such zone. `{lower: 15, upper: 0}` is the usual single-zone setup.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MpeZones {
    /// Member channels of the lower zone, 0 to 15.
    pub lower: u8,
    /// Member channels of the upper zone, 0 to 15.
    pub upper: u8,
}

impl MpeZones {
    /// MPE off.
    pub const OFF: MpeZones = MpeZones { lower: 0, upper: 0 };

    /// No zone.
    pub fn is_off(self) -> bool {
        self.lower == 0 && self.upper == 0
    }

    /// The layout as the MPE Configuration Messages would leave it: each count at most 15, and when the zones
    /// overlap the lower one shrinks (the upper one is taken as the newer, MPE section 2.1.1).
    #[must_use]
    pub fn normal(self) -> MpeZones {
        let upper = self.upper.min(15);
        let mut lower = self.lower.min(15);
        if lower + upper > 14 && upper > 0 {
            lower = 14u8.saturating_sub(upper);
        }
        MpeZones { lower, upper }
    }
}

/// `midi`, leniently: anything this build cannot decode is `None` (the defaults).
fn lenient_midi<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<MidiState>, D::Error> {
    let value = Option::<Value>::deserialize(d)?;
    Ok(value.and_then(|v| serde_json::from_value(v).ok()))
}

/// Monitoring switches (ADR-0006).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MonitorState {
    /// The global FX bypass: mutes the `time_based` effects (the reverb) with a 20 ms fade. Saved with the plugin's
    /// state, outside the patch; renders and scores never see it.
    pub fx_bypass: bool,
}

/// Editor preferences.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiState {
    /// The layout variant's name (`"lanes"`, layout 1). The editor falls back to its default for a name it does not
    /// know, so a state from a build with more layouts still opens.
    pub layout: String,
    /// The UI scale in percent (100 = 1.0). An integer, so the saved bytes never depend on float formatting; the
    /// editor clamps it to the range it supports.
    pub scale_percent: u16,
    /// Show advanced-tier parameters.
    pub advanced: bool,
    /// The Add menus also offer the hidden module kinds, in their own "Experimental" part (lane UIA): the Synth
    /// editor only, never in Recreate mode or a lesson, and never anything a generator, a challenge or the bank sees.
    /// Off by default and **omitted when off**, so a state that never turned it on saves the same bytes as before the
    /// field existed (state version 1: an optional field with a default), and older builds ignore it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub experimental: bool,
}

impl Default for UiState {
    fn default() -> Self {
        UiState {
            layout: "lanes".to_owned(),
            scale_percent: 100,
            advanced: false,
            experimental: false,
        }
    }
}

/// The on-disk shape: the schema first, then the state, then (only while the stored patch did not load) the flag
/// that says so.
#[derive(Serialize)]
struct InstanceFile<'a> {
    schema: &'static str,
    #[serde(flatten)]
    state: &'a InstanceState,
    #[serde(skip_serializing_if = "Option::is_none")]
    patch_unloaded: Option<&'a PatchUnloaded>,
}

/// The `enth` field's `patch_unloaded` object (lane FXA, review F2): written by a save while the stored patch did
/// not load, so a script reading the saved state (REAPER's "enth: apply patch") can tell that the instance plays its
/// init patch, not the stored one, and why. **Absent whenever the patch loaded**, so every other state keeps its
/// bytes; never read back (a load decides afresh), and older builds ignore it (an unknown field). It carries the
/// build's engine version and the number of module kinds it knows: the two say which build could not read it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PatchUnloaded {
    /// The decode error's code: the first patch error's (`unknown_kind`), or the state error's (`bad_json`).
    pub code: String,
    /// Why, in the decode error's words (its first error: the path and what is wrong there).
    pub error: String,
    /// What to do about it, in one line (the decode error's hint).
    pub hint: String,
    /// This build's engine version ([`enth_patch::file::ENGINE_VERSION`]).
    pub engine: &'static str,
    /// How many module kinds this build knows ([`enth_patch::ModuleKind::ALL`]: kinds are only ever appended, so a
    /// build with fewer cannot load a patch that uses a later one).
    pub kinds: usize,
    /// For a host load refused during a round or a lesson (`experimental_refused`, [`crate::frozen`]): which text was
    /// refused, as `fnv1a64:` and the 16 hex digits of FNV-1a 64 over its bytes (review 8, F1, 2026-12-20). Its
    /// presence also says the state's `patch` field holds the patch that played (the round's or the step's): a flag
    /// with the same code but no `refused`, written by a build from lane FXC to before review 8, sat beside the refused
    /// text instead. "enth: apply patch" compares it with the text it wrote. Absent for every other code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
}

/// `fnv1a64:` and the 16 lower-case hex digits of FNV-1a 64 over `text`'s bytes (the CLI's and the REAPER scripts'
/// `fnv1a64`).
fn fnv1a64(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in text.as_bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("fnv1a64:{h:016x}")
}

impl PatchUnloaded {
    /// The flag for a patch that failed to load with `why` (`None`: the reason was not kept).
    pub fn new(why: Option<&StateError>) -> PatchUnloaded {
        let (code, error, hint) = match why {
            Some(StateError::Patch(invalid)) => match invalid.0.first() {
                Some(v) => (v.error.code(), v.to_string(), v.error.hint()),
                None => (
                    "bad_patch",
                    "the patch is not valid".to_owned(),
                    String::new(),
                ),
            },
            Some(e) => (e.code(), e.to_string(), e.hint()),
            None => (
                "bad_patch",
                "this build could not read the stored patch".to_owned(),
                "a newer patch needs a newer enth".to_owned(),
            ),
        };
        PatchUnloaded {
            code: code.to_owned(),
            error,
            hint,
            engine: enth_patch::file::ENGINE_VERSION,
            kinds: enth_patch::ModuleKind::ALL.len(),
            refused: None,
        }
    }

    /// The flag for a host load refused during a round or a lesson ([`StateError::Experimental`]): `text` is the
    /// host's text, named by [`PatchUnloaded::refused`].
    pub fn refused(why: &StateError, text: &str) -> PatchUnloaded {
        PatchUnloaded {
            refused: Some(fnv1a64(text)),
            ..PatchUnloaded::new(Some(why))
        }
    }
}

impl InstanceState {
    /// The pitch-bend range in semitones: the `midi` object's (at most [`MAX_BEND_RANGE`]), or
    /// [`DEFAULT_BEND_RANGE`] without one.
    pub fn bend_range(&self) -> u8 {
        self.midi
            .as_ref()
            .map_or(DEFAULT_BEND_RANGE, |m| m.bend_range.min(MAX_BEND_RANGE))
    }

    /// The saved MPE layout (lane MPE; [`MpeZones::OFF`] without one), normalised ([`MpeZones::normal`]).
    pub fn mpe(&self) -> MpeZones {
        self.midi
            .as_ref()
            .and_then(|m| m.mpe)
            .map_or(MpeZones::OFF, MpeZones::normal)
    }

    /// The `enth` field's text: compact JSON, schema first, byte-deterministic.
    pub fn to_json(&self) -> String {
        self.to_json_with(None)
    }

    /// [`InstanceState::to_json`] with the `patch_unloaded` flag after the state when given (lane FXA).
    pub fn to_json_with(&self, unloaded: Option<&PatchUnloaded>) -> String {
        let file = InstanceFile {
            schema: STATE_SCHEMA,
            state: self,
            patch_unloaded: unloaded,
        };
        // Only strings, bools and integers: serialising cannot fail.
        serde_json::to_string(&file).unwrap_or_default()
    }

    /// Read an `enth` field: size check, parse, schema check, migrate to [`STATE_VERSION`], decode. Unknown fields
    /// are ignored and missing ones take their defaults. Returns the state and the version it had.
    pub fn from_json(text: &str) -> Result<(InstanceState, u32), StateError> {
        check_size(INSTANCE_FIELD, text)?;
        let value: Value = serde_json::from_str(text).map_err(|e| StateError::BadJson {
            field: INSTANCE_FIELD,
            message: e.to_string(),
        })?;
        let (value, from) = migrate_instance(value)?;
        let state = serde_json::from_value(value).map_err(|e| StateError::BadInstance {
            message: e.to_string(),
        })?;
        Ok((state, from))
    }
}

/// The version of an instance state: its `schema` must be `enth.plugin-state/<N>` with `N ≥ 1`.
pub fn instance_version(value: &Value) -> Result<u32, StateError> {
    let Some(obj) = value.as_object() else {
        return Err(StateError::BadInstance {
            message: "the top level must be an object".to_owned(),
        });
    };
    let Some(schema) = obj.get("schema") else {
        return Err(StateError::MissingSchema);
    };
    let bad = || StateError::BadSchema {
        found: schema.to_string(),
    };
    let text = schema.as_str().ok_or_else(bad)?;
    let (kind, version) = text.split_once('/').ok_or_else(bad)?;
    if kind != STATE_KIND || version.is_empty() || !version.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad());
    }
    match version.parse::<u32>() {
        Ok(v) if v >= 1 => Ok(v),
        _ => Err(bad()),
    }
}

/// Bring an instance state up to [`STATE_VERSION`] through [`INSTANCE_STEPS`]; the identity on a current one,
/// `schema_too_new` on a newer one. Returns the migrated value (its `schema` rewritten) and the version it had.
pub fn migrate_instance(value: Value) -> Result<(Value, u32), StateError> {
    migrate_instance_with(value, STATE_VERSION, &INSTANCE_STEPS)
}

/// [`migrate_instance`] with the table spelled out: `steps[i]` migrates version `i + 1` to `i + 2`, and `current`
/// is the newest version the caller reads. [`migrate_instance`] is this with this build's table; the tests (and the
/// day `STATE_VERSION` becomes 2) run the same walk through a table of their own. A table with a missing step is a
/// `migration_failed`, never a panic.
pub fn migrate_instance_with(
    value: Value,
    current: u32,
    steps: &[InstanceStep],
) -> Result<(Value, u32), StateError> {
    let from = instance_version(&value)?;
    if from > current {
        return Err(StateError::SchemaTooNew {
            found: from,
            supported: current,
        });
    }
    let mut value = value;
    for version in from..current {
        let step =
            steps
                .get((version - 1) as usize)
                .ok_or_else(|| StateError::MigrationFailed {
                    from: version,
                    message: "this build has no migration step for it".to_owned(),
                })?;
        value = step(value).map_err(|message| StateError::MigrationFailed {
            from: version,
            message,
        })?;
        if let Some(obj) = value.as_object_mut() {
            obj.insert(
                "schema".to_owned(),
                Value::from(format!("{STATE_KIND}/{}", version + 1)),
            );
        }
    }
    Ok((value, from))
}

/// The `patch` field's text: exactly [`Patch::to_json`].
pub fn encode_patch(patch: &Patch) -> String {
    patch.to_json()
}

/// Read a `patch` field: size check, then `enth_patch::file::load` (parse, migrate, resolve, validate).
pub fn decode_patch(text: &str) -> Result<Loaded, StateError> {
    check_size(PATCH_FIELD, text)?;
    enth_patch::file::load(text).map_err(StateError::Patch)
}

fn check_size(field: &'static str, text: &str) -> Result<(), StateError> {
    if text.len() > MAX_FIELD_BYTES {
        return Err(StateError::TooLarge {
            field,
            bytes: text.len(),
            max: MAX_FIELD_BYTES,
        });
    }
    Ok(())
}

/// Both fields of a saved state, as text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedState {
    /// The `patch` field.
    pub patch: String,
    /// The `enth` field.
    pub instance: String,
}

impl SavedState {
    /// Encode a patch and an instance state.
    pub fn encode(patch: &Patch, instance: &InstanceState) -> SavedState {
        SavedState {
            patch: encode_patch(patch),
            instance: instance.to_json(),
        }
    }

    /// Decode both fields, independently.
    pub fn decode(
        &self,
    ) -> (
        Result<Loaded, StateError>,
        Result<(InstanceState, u32), StateError>,
    ) {
        (
            decode_patch(&self.patch),
            InstanceState::from_json(&self.instance),
        )
    }
}

/// Why a saved state did not load. Codes are stable snake case.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum StateError {
    /// A field is larger than [`MAX_FIELD_BYTES`].
    TooLarge {
        /// The field.
        field: &'static str,
        /// Its size.
        bytes: usize,
        /// The limit.
        max: usize,
    },
    /// A field is not JSON.
    BadJson {
        /// The field.
        field: &'static str,
        /// The parser's message.
        message: String,
    },
    /// The instance state has no `schema`.
    MissingSchema,
    /// The instance state's `schema` is not `enth.plugin-state/<N>`.
    BadSchema {
        /// What it was, as JSON.
        found: String,
    },
    /// The instance state is newer than this build.
    SchemaTooNew {
        /// Its version.
        found: u32,
        /// The newest this build reads.
        supported: u32,
    },
    /// An instance-state migration step failed.
    MigrationFailed {
        /// The version it migrated from.
        from: u32,
        /// Why.
        message: String,
    },
    /// The instance state has the right schema but a field of the wrong type.
    BadInstance {
        /// The decoder's message.
        message: String,
    },
    /// The patch did not load (its own errors, each with a path, a code and a hint).
    Patch(Invalid),
    /// The patch reads, but holds hidden ("experimental") module kinds while a Recreate round or a lesson is live:
    /// the session kept its own and the text (lane FXC, [`crate::frozen`]).
    Experimental {
        /// The hidden kinds, in catalogue order, each once.
        kinds: Vec<enth_patch::ModuleKind>,
    },
}

impl StateError {
    /// A stable snake-case code.
    pub fn code(&self) -> &'static str {
        match self {
            StateError::TooLarge { .. } => "state_too_large",
            StateError::BadJson { .. } => "bad_json",
            StateError::MissingSchema => "missing_schema",
            StateError::BadSchema { .. } => "bad_schema",
            StateError::SchemaTooNew { .. } => "schema_too_new",
            StateError::MigrationFailed { .. } => "migration_failed",
            StateError::BadInstance { .. } => "bad_instance",
            StateError::Patch(_) => "bad_patch",
            StateError::Experimental { .. } => "experimental_refused",
        }
    }

    /// What to do about it, in one line.
    pub fn hint(&self) -> String {
        match self {
            StateError::TooLarge { .. } => {
                "this is not an enth state: it is far too large".to_owned()
            }
            StateError::BadJson { .. } | StateError::BadInstance { .. } => {
                "the saved state is damaged; the defaults were used".to_owned()
            }
            StateError::MissingSchema | StateError::BadSchema { .. } => {
                format!("an instance state starts with \"schema\": \"{STATE_SCHEMA}\"")
            }
            StateError::SchemaTooNew { .. } => {
                "saved by a newer enth: update enth to open it".to_owned()
            }
            StateError::MigrationFailed { .. } => {
                "report this with the saved state: a migration step failed".to_owned()
            }
            StateError::Patch(invalid) => invalid
                .0
                .first()
                .map_or_else(String::new, |v| v.error.hint()),
            StateError::Experimental { kinds } => crate::frozen::hint(kinds),
        }
    }
}

impl std::fmt::Display for StateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StateError::TooLarge { field, bytes, max } => {
                write!(f, "field '{field}' holds {bytes} bytes, more than {max}")
            }
            StateError::BadJson { field, message } => {
                write!(f, "field '{field}' is not JSON: {message}")
            }
            StateError::MissingSchema => f.write_str("the instance state has no schema"),
            StateError::BadSchema { found } => write!(f, "unknown instance state schema {found}"),
            StateError::SchemaTooNew { found, supported } => write!(
                f,
                "instance state version {found} is newer than this build's {supported}"
            ),
            StateError::MigrationFailed { from, message } => {
                write!(
                    f,
                    "migrating instance state version {from} failed: {message}"
                )
            }
            StateError::BadInstance { message } => write!(f, "bad instance state: {message}"),
            StateError::Patch(invalid) => write!(f, "bad patch: {invalid}"),
            StateError::Experimental { kinds } => f.write_str(&crate::frozen::message(kinds)),
        }
    }
}

impl std::error::Error for StateError {}

/// What a load did. Build one with `Default` (it is `non_exhaustive`).
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct LoadReport {
    /// The patch did not load, so the session now holds [`Patch::init`]. The stored text is kept and written back
    /// unchanged by every save until the first edit (unless it was over [`MAX_FIELD_BYTES`]).
    pub fell_back: bool,
    /// The schema the patch had (`None` if it did not load).
    pub patch_schema: Option<u32>,
    /// What patch migrations changed that the user should know.
    pub notes: Vec<MigrationNote>,
    /// The version the instance state had (`None` if it did not load).
    pub instance_version: Option<u32>,
    /// Everything that went wrong, in field order.
    pub errors: Vec<StateError>,
    /// What a patch load did to the undo history; `None` for a call that does not touch it
    /// ([`Session::load_instance`]).
    pub history: Option<HistoryFate>,
}

/// What a patch load did to the undo history (the host-state-load policy, lane S2s).
///
/// A host loads state whenever it restores the project: REAPER's own Undo, opening a project, a snapshot. The
/// session's history is a list of ops that only make sense on the patch they were recorded on, so it cannot simply
/// carry over to a different patch (an inverse op would write old values into the wrong sound). So a load keeps the
/// history **only when it can prove the loaded patch is a state the history already knows**: the patch the session
/// holds now, or one at most [`RECONCILE_STEPS`] undo or redo steps away (compared by the text they would be saved
/// as). Then the history is moved to that point, the engine still gets the loaded patch ([`Session::load_patch`]),
/// and REAPER's Undo and the editor's Undo walk the same line instead of one destroying the other. Any other load
/// starts a new line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum HistoryFate {
    /// A different patch (or one that did not load): both stacks are cleared and the loaded state counts as saved.
    #[default]
    Cleared,
    /// The loaded patch is the one the session holds: the history is untouched. The load counts as saved.
    Kept,
    /// The loaded patch is the state this many undo steps back: those steps were undone in the history (without
    /// being delivered: the load's own plan carries the patch), and redo can bring them back.
    Undone(usize),
    /// The loaded patch is the state this many redo steps ahead.
    Redone(usize),
}

/// How many undo (and redo) steps a load looks through for the loaded state. REAPER's Undo is one step away; the
/// bound keeps the host main thread's cost to a few milliseconds.
pub const RECONCILE_STEPS: usize = 64;

impl Session {
    /// The `patch` field for a save: folds `host` first when given (docs/design.md §4: the session folds host values
    /// before every save), then [`Patch::to_json`]. A host project save does not touch the undo history or the dirty
    /// flag (only an editor preset save would mark it saved).
    ///
    /// While the stored patch did not load (the session plays the fallback init patch and nothing was edited
    /// since), it returns the stored text unchanged instead, so a save never destroys a patch this build could not
    /// read (a newer schema, a damaged field). Also pumps (collects returned plans, sends a pending compile): a host
    /// save is one of the session's entries.
    ///
    /// A host load refused during a round or a lesson ([`crate::frozen`]) is not such a text: the patch that plays is
    /// the round's or the step's own, and it is what a save writes (review 8, F1). Writing the host's text there
    /// instead lost the player's patch: a reopen resumed the round, refused that text again and played the fresh
    /// instance's patch. The flag in the `enth` field ([`Session::save_instance`]) says what was refused.
    pub fn save_patch(&mut self, host: Option<&crate::bridge::HostValues>) -> String {
        self.pump();
        if let Some(h) = host {
            self.fold_host(h);
        }
        match &self.unloaded_patch {
            Some(text) if self.plays_stand_in() => text.clone(),
            _ => encode_patch(&self.patch),
        }
    }

    /// The `enth` field for a save. While the stored field was written by a newer build and nothing was changed
    /// since ([`SessionStatus::instance_unloaded`](crate::SessionStatus)), the stored text unchanged, like
    /// [`Session::save_patch`].
    ///
    /// While the stored patch did not load ([`SessionStatus::patch_unloaded`](crate::SessionStatus)), the field
    /// carries a [`PatchUnloaded`] object after the state (lane FXA, review F2), so the saved state says the
    /// instance plays its init patch and why; for a host load refused during a round or a lesson, the round's or the
    /// step's patch, with [`PatchUnloaded::refused`] naming the refused text (review 8, F1). The stored text of a
    /// newer build's field is not touched, so that one case goes without the flag.
    pub fn save_instance(&self) -> String {
        let flag = match (&self.unloaded_patch, &self.unloaded_why) {
            (Some(text), Some(why)) if self.holds_refused_load() => {
                Some(PatchUnloaded::refused(why, text))
            }
            (Some(_), why) => Some(PatchUnloaded::new(why.as_ref())),
            (None, _) => None,
        };
        match &self.unloaded_instance {
            Some(text) => text.clone(),
            None => self.instance.to_json_with(flag.as_ref()),
        }
    }

    /// Why the stored patch did not load, in the decode error's words (lane FXA): see
    /// [`SessionStatus::patch_unloaded_why`](crate::SessionStatus).
    pub(crate) fn unloaded_reason(&self) -> String {
        PatchUnloaded::new(self.unloaded_why.as_ref()).error
    }

    /// Both fields ([`Session::save_patch`], [`Session::save_instance`]).
    pub fn save(&mut self, host: Option<&crate::bridge::HostValues>) -> SavedState {
        SavedState {
            patch: self.save_patch(host),
            instance: self.save_instance(),
        }
    }

    /// Load an `enth` field: on error the defaults, reported. Pushes [`ShellRequest::MonitorBypass`],
    /// [`ShellRequest::BendRange`] and [`ShellRequest::Mpe`] with the loaded values. Never touches the patch or the history. **Host main thread** (nice-plug's field `set`), never
    /// the audio thread: the editor never calls `GuiContext::set_state`.
    ///
    /// A field written by a **newer** build (`schema_too_new`) is kept as text and written back unchanged by every
    /// save until the first change of the monitor bypass or the editor preferences, so opening a project in an older
    /// build and saving it does not destroy the newer preferences (the same rule as a `patch` field this build cannot
    /// read). A damaged field is not kept: it is not worth saving.
    pub fn load_instance(&mut self, text: &str) -> LoadReport {
        let mut report = LoadReport::default();
        self.unloaded_instance = None;
        let live_round = self.instance.game.take(); // lane SG: reconciled with the loaded round below
        let live_lesson = self.instance.learn.take(); // lane SL: reconciled with the loaded lesson below
        self.instance = match InstanceState::from_json(text) {
            Ok((state, version)) => {
                report.instance_version = Some(version);
                state
            }
            Err(e) => {
                if matches!(e, StateError::SchemaTooNew { .. }) {
                    self.unloaded_instance = Some(text.to_owned());
                    self.last_error = Some(SessionError::State(e.clone()));
                }
                report.errors.push(e);
                InstanceState::default()
            }
        };
        self.game_reconcile_load(live_round);
        self.learn_reconcile_load(live_lesson);
        self.requests
            .push(ShellRequest::MonitorBypass(self.instance.monitor.fx_bypass));
        self.requests
            .push(ShellRequest::BendRange(self.instance.bend_range()));
        self.requests.push(ShellRequest::Mpe(self.instance.mpe()));
        report
    }

    /// Load a `patch` field (invariant I7): **the patch wins.** On success the session holds the loaded patch; on
    /// error it holds [`Patch::init`] and the report says why (it never panics). Either way: the loaded state counts
    /// as saved, an open gesture leaves the history (the host gestures it opened stay open until the editor's next
    /// `end_gesture`, because host writes are only produced and forwarded on the GUI thread), the host baseline is
    /// reset (the next fold only records), audition notes are released, host parameter names are refreshed
    /// ([`ShellRequest::RenameParams`]), and, while active, a recompile is marked pending and the session pumps
    /// before returning: the plan goes out at once unless two are in flight (then the next entry, or the shell's
    /// background pump, sends it). That plan is marked to forget the host slot values the engine remembers
    /// ([`enth_engine::Plan::forget_host_slots`]), so the old patch's host values never carry into the new one.
    /// nice-plug 0.4.2 keeps the engine across a host state load (it does not re-run `initialize`), so this is the
    /// path for host loads as well as editor preset loads.
    ///
    /// **The history** follows the host-load policy ([`HistoryFate`]): kept, and moved, when the loaded patch is a
    /// state the history already holds (REAPER's Undo steps back through the states the editor made); cleared
    /// otherwise, and always on a patch that did not load. Nothing is delivered for the steps a load undoes or
    /// redoes: the load's own plan carries the loaded patch.
    ///
    /// A patch that does not load is reported, shown in the status line (`last_error`), and kept as text: until the
    /// first edit, [`Session::save_patch`] writes it back unchanged.
    ///
    /// **The bend range a patch proposes** ([`Patch::bend_range`], lane BND, ADR-0009 B) is never adopted here: a
    /// host state load (a project opening, the host's undo) keeps the instance's own range, which the `enth` field
    /// restores. Only a deliberate load does ([`Session::load_preset`], and `enth rpp apply` on a saved project).
    ///
    /// **Host main thread** for a host state load (nice-plug's field `set`), or the GUI thread for an editor preset
    /// load, under the session lock; never the audio thread.
    pub fn load_patch(&mut self, text: &str) -> LoadReport {
        // A hidden module kind during a Recreate round or a lesson: refused, the host's text kept (lane FXC).
        if let Some(refused) = self.frozen_refuse_load(text) {
            return refused;
        }
        let mut report = LoadReport::default();
        let loaded = match decode_patch(text) {
            Ok(loaded) => {
                report.patch_schema = Some(loaded.from_schema);
                report.notes = loaded.notes;
                self.unloaded_patch = None;
                self.unloaded_why = None;
                Some(loaded.patch)
            }
            Err(e) => {
                report.fell_back = true;
                // A field over the size cap is not an enth state: nothing worth keeping.
                self.unloaded_patch =
                    (!matches!(e, StateError::TooLarge { .. })).then(|| text.to_owned());
                self.unloaded_why = Some(e.clone());
                self.last_error = Some(SessionError::State(e.clone()));
                report.errors.push(e);
                None
            }
        };
        // A drag in flight ends here without host writes (see above); its history step is closed.
        self.gestures.open = None;
        self.history.end_gesture(&self.patch);
        let fate = loaded
            .as_ref()
            .map_or(HistoryFate::Cleared, |p| self.seat(p));
        self.patch = loaded.unwrap_or_else(Patch::init);
        match fate {
            HistoryFate::Cleared => self.history.clear(),
            _ => self.history.mark_saved(),
        }
        report.history = Some(fate);
        self.game_note_load(); // a live Recreate round logs it (lane SG, crate::game)
        self.reset_host_baseline();
        // Releasing audition notes needs an active engine; detached there is nothing to release.
        let _ = self.audition_all_off();
        if let Some(port) = &mut self.port {
            port.compile_pending = true;
            port.forget_slots = u64::MAX;
        }
        self.requests.push(ShellRequest::RenameParams);
        self.pump();
        self.learn_note_load(); // a live lesson's player sees the host's patch (lane SL, crate::learn)
        report
    }

    /// Where a loaded patch sits in the history, moving the history there: the host-load policy ([`HistoryFate`]).
    /// Compares by the text each state would be saved as, so the engine stamp and the like do not matter.
    fn seat(&mut self, loaded: &Patch) -> HistoryFate {
        let target = loaded.to_json();
        let here = self.patch.clone();
        if here.to_json() == target {
            return HistoryFate::Kept;
        }
        let mut back = here.clone();
        let mut ahead = here;
        let undo = self.history.undo_stack().iter().rev();
        let redo = self.history.redo_stack().iter().rev();
        let (mut undo, mut redo) = (undo.take(RECONCILE_STEPS), redo.take(RECONCILE_STEPS));
        let (mut back_open, mut ahead_open) = (true, true);
        // Nearest first; on a tie, back.
        for k in 1..=RECONCILE_STEPS {
            if back_open {
                match undo.next() {
                    Some(entry) if apply_all(&mut back, &entry.inverse).is_ok() => {
                        if back.to_json() == target {
                            return self.step_history(k, true);
                        }
                    }
                    _ => back_open = false,
                }
            }
            if ahead_open {
                match redo.next() {
                    Some(entry) if apply_all(&mut ahead, &entry.forward).is_ok() => {
                        if ahead.to_json() == target {
                            return self.step_history(k, false);
                        }
                    }
                    _ => ahead_open = false,
                }
            }
            if !back_open && !ahead_open {
                break;
            }
        }
        HistoryFate::Cleared
    }

    /// Undo or redo `k` steps in the history, without delivering them. The walk in [`Session::seat`] applied the same
    /// ops to a copy, so they apply; if one somehow did not, the history starts again.
    fn step_history(&mut self, k: usize, undo: bool) -> HistoryFate {
        for _ in 0..k {
            let moved = if undo {
                self.history.undo(&mut self.patch)
            } else {
                self.history.redo(&mut self.patch)
            };
            if !matches!(moved, Ok(true)) {
                return HistoryFate::Cleared;
            }
        }
        if undo {
            HistoryFate::Undone(k)
        } else {
            HistoryFate::Redone(k)
        }
    }

    /// Load both fields of a saved state ([`Session::load_instance`], then [`Session::load_patch`]); one report.
    pub fn load(&mut self, saved: &SavedState) -> LoadReport {
        let instance = self.load_instance(&saved.instance);
        let mut report = self.load_patch(&saved.patch);
        report.instance_version = instance.instance_version;
        let mut errors = instance.errors;
        errors.append(&mut report.errors);
        report.errors = errors;
        report
    }
}
