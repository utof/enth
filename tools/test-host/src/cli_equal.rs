//! `cli-equal`: render the engine's golden cases through a plugin and compare with the engine's hashes.
//!
//! The cheapest strong test of "the plugin renders exactly like the CLI" (P1b report 04): `tests/golden/cases/*.toml`
//! already say what to play (a patch, notes, automation, a sample rate and a length) and `tests/golden/expected/*.toml`
//! say what the engine gives (one SHA-256). This command plays each case through the plugin and asserts that
//! hash, so a DSP change never churns plugin-level hashes: there are none.
//!
//! What it does for one case:
//!
//! 1. The `[source.patch]` table becomes JSON and goes into the plugin's persisted `patch` field through the
//!    state extension ([`crate::state`]), before activation, as a host loading a project would.
//! 2. The notes become CLAP note events and the automation host parameter events, at `round(t * sample_rate)`
//!    frames, in the engine's own order for events on the same frame (automation first, then the controls in
//!    performance order, then each note's on and off in performance order; `enth_render::render`), with the
//!    note's index as its note id. Velocities go over as the exact `f64` of the case's `f32`. A case's `controls`
//!    (lane PL) go over as a host would play them: `macroN` as the host parameter named `Macro N` (the value is
//!    already the normalised 0–1 position), `modwheel` as MIDI CC 1 on channel 0 with `round(value * 127)`. A mod
//!    wheel value that is not exactly `k / 127` in `f32` (the plugin receives `cc / 127`) skips the case. A case's
//!    `bends` (lane PB: 14-bit values) go over as MIDI pitch bend on channel 0, after the controls, and its
//!    `note_pitch` as CLAP note expression tuning (the exact `f64` of the case's `f32` semitones) for the note's id,
//!    after the notes: the engine's order. The plugin reads bends with its instance's range, 2 semitones in a
//!    state without a `midi` object, so a case with another `bend_range` is skipped. A case's `pressure` and
//!    `timbre` (lane MPE) go over as MIDI channel pressure and CC 74 on channel 0 after the bends, and its
//!    `note_pressure` and `note_timbre` as CLAP note expression pressure and brightness (`(timbre + 1) / 2`) after
//!    the note pitch; a value MIDI or the plugin's brightness mapping cannot carry exactly skips the case. A case
//!    with `mpe = true` is played as MPE instead: an MPE Configuration Message on channel 1 first (the lower zone,
//!    15 member channels), note `i` on member channel `i + 1`, and each note's own pitch, pressure and timbre as its
//!    member channel's pitch bend (at MPE's 48 semitones), channel pressure and CC 74 (the engine's own values for
//!    the case are its offline form: the same bits, `enth_engine::expression`).
//! 3. It renders `round(seconds * sample_rate)` frames at each host block size (default 1, 64, 100 and 4096: a
//!    block of 1 and one that does not divide the length are where block-quantised event handling shows), dropping
//!    the part of the last block past the end.
//! 4. It hashes the way the engine does (`hash_samples` in `tests/golden/src/summary.rs`): SHA-256 over the sample
//!    rate (u32), the channel count (u16) and the sample count (u64), all little-endian, then every sample's `f32`
//!    bits, channels interleaved.
//!
//! A case is **equal** when every block size gives the same hash and it is the engine's. It is **block-dependent**
//! when two block sizes disagree (a bug in the plugin whatever the engine says), and **differs** when the
//! block sizes agree on a hash that is not the engine's.
//!
//! What cannot go through a plugin is skipped with its reason, never silently: a source that is not a patch (the
//! harness's `sine`), a render seed other than the default (the plugin has no seed input), and automation of an
//! engine address (the plugin's host parameters are macros and slots; a profile gives the automation for a case
//! as host parameter events, `[automation]` in the profile file). At least `--min-compared` cases must be
//! compared, so a run in which everything was skipped cannot pass.
//!
//! A profile says which cases are left out, and why (lane TST, 2026-12-15: the profile used to be a hand-kept list of
//! the cases to run, and every other case was dropped without a word, so no module kind added after the list was
//! written was ever compared). `[exclude]` names a case and the reason it is not rendered (reported as `excluded`);
//! `[differs]` names a case that is known to differ from the engine and is under investigation, with the measured
//! difference: it is still rendered and reported as `known-differs`, which does not fail the run, and once it is equal
//! again the run fails until the entry is removed. A name in either table that is no case is an error. With
//! `--every-case` a case that is neither compared nor excluded fails the run (a skip of the host's own rules must be
//! listed under `[exclude]` with its reason), and the floor is every case that is not excluded. `--engine-samples DIR`
//! (the engine's renders as raw little-endian `f32`, written by `enth-golden --dump DIR`) adds to each case that is not
//! equal how its samples differ: how many, the largest difference and where the difference starts.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::CStr;
use std::path::{Path, PathBuf};

use clack_host::prelude::PluginEntry;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::notes::{self, Kind, Schedule, Scheduled, seconds_to_frame};
use crate::query;
use crate::render::{ProcessThread, RenderConfig, Session, hex, run_job_ext, stats};
use crate::state;
use crate::toml_lite;

/// The render seed the plugin uses (`enth_render::DEFAULT_SEED`, `0x0E17_5EED`). A case with another seed
/// cannot be reproduced through a plugin.
pub const DEFAULT_SEED: u64 = 0x0E17_5EED;

/// The host block sizes cases are rendered at unless told otherwise.
pub const DEFAULT_BLOCKS: [u32; 4] = [1, 64, 100, 4096];

#[derive(Clone, Debug, PartialEq)]
pub struct CaseNote {
    pub key: u8,
    pub velocity: f32,
    pub on_s: f64,
    pub off_s: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CaseAutomation {
    pub time_s: f64,
    pub addr: String,
    pub value: f32,
}

/// A MIDI pitch bend of channel 0 (lane PB): the 14-bit `value`, 8192 the centre.
#[derive(Clone, Debug, PartialEq)]
pub struct CaseBend {
    pub time_s: f64,
    pub value: u16,
}

/// A move of one note's own pitch (lane PB): note `note` (its index) to `semitones`.
#[derive(Clone, Debug, PartialEq)]
pub struct CaseNotePitch {
    pub time_s: f64,
    pub note: usize,
    pub semitones: f32,
}

/// A channel pressure (0–1) or timbre (−1..1) of channel 0 (lane MPE).
#[derive(Clone, Debug, PartialEq)]
pub struct CaseValue {
    pub time_s: f64,
    pub value: f32,
}

/// A note's own pressure or timbre (lane MPE): note `note` (its index) to `value`.
#[derive(Clone, Debug, PartialEq)]
pub struct CaseNoteValue {
    pub time_s: f64,
    pub note: usize,
    pub value: f32,
}

/// A macro or mod-wheel move (`source` is `macro1`…`macro8` or `modwheel`; value 0–1).
#[derive(Clone, Debug, PartialEq)]
pub struct CaseControl {
    pub time_s: f64,
    pub source: String,
    pub value: f32,
}

#[derive(Clone, Debug, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "one per case file, read once; the patch's expression lists make it the larger"
)]
pub enum Source {
    Patch {
        seed: Option<u64>,
        notes: Vec<CaseNote>,
        automation: Vec<CaseAutomation>,
        controls: Vec<CaseControl>,
        /// Pitch bends (lane PB), read with `bend_range` semitones (default 2).
        bends: Vec<CaseBend>,
        bend_range: f64,
        /// Note pitch moves (lane PB).
        note_pitch: Vec<CaseNotePitch>,
        /// Channel pressure and timbre of channel 0 (lane MPE).
        pressure: Vec<CaseValue>,
        timbre: Vec<CaseValue>,
        /// Each note's own pressure and timbre (lane MPE).
        note_pressure: Vec<CaseNoteValue>,
        note_timbre: Vec<CaseNoteValue>,
        /// Play the case as MPE (lane MPE).
        mpe: bool,
        /// The `[source.patch]` table as JSON.
        patch: Value,
    },
    /// Anything the plugin cannot play (the harness's `sine`), by kind.
    Other(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Case {
    pub name: String,
    pub description: String,
    pub sample_rate: u32,
    pub seconds: f64,
    pub source: Source,
}

impl Case {
    /// Frames in the render: `round(seconds * sample_rate)` in `f64`, as the engine and the harness compute it.
    pub fn frames(&self) -> usize {
        (self.seconds * f64::from(self.sample_rate)).round() as usize
    }
}

fn number(v: &Value, what: &str) -> Result<f64, String> {
    v.as_f64().ok_or_else(|| format!("{what} is not a number"))
}

/// Reads a case file (`tests/golden/cases/<name>.toml`).
pub fn parse_case(name: &str, text: &str) -> Result<Case, String> {
    let doc = toml_lite::parse(text)?;
    let sample_rate = doc["sample_rate"]
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .ok_or("`sample_rate` is missing or not a whole number")?;
    let seconds = number(&doc["seconds"], "`seconds`")?;
    let source = &doc["source"];
    let kind = source["kind"].as_str().ok_or("`source.kind` is missing")?;
    let source = if kind == "patch" {
        let notes = source["notes"]
            .as_array()
            .ok_or("`source.notes` is missing")?
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let key = n["key"]
                    .as_u64()
                    .and_then(|k| u8::try_from(k).ok())
                    .ok_or_else(|| format!("note {i}: `key` is not 0..=255"))?;
                Ok(CaseNote {
                    key,
                    velocity: if n["velocity"].is_null() {
                        0.8
                    } else {
                        number(&n["velocity"], &format!("note {i}: `velocity`"))? as f32
                    },
                    on_s: number(&n["on_s"], &format!("note {i}: `on_s`"))?,
                    off_s: number(&n["off_s"], &format!("note {i}: `off_s`"))?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let automation = source["automation"]
            .as_array()
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .enumerate()
            .map(|(i, a)| {
                Ok(CaseAutomation {
                    time_s: number(&a["time_s"], &format!("automation {i}: `time_s`"))?,
                    addr: a["addr"]
                        .as_str()
                        .ok_or_else(|| format!("automation {i}: `addr` is missing"))?
                        .to_owned(),
                    value: number(&a["value"], &format!("automation {i}: `value`"))? as f32,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let controls = source["controls"]
            .as_array()
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .enumerate()
            .map(|(i, c)| {
                Ok(CaseControl {
                    time_s: number(&c["time_s"], &format!("control {i}: `time_s`"))?,
                    source: c["source"]
                        .as_str()
                        .ok_or_else(|| format!("control {i}: `source` is missing"))?
                        .to_owned(),
                    value: number(&c["value"], &format!("control {i}: `value`"))? as f32,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let bends = source["bends"]
            .as_array()
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .enumerate()
            .map(|(i, b)| {
                Ok(CaseBend {
                    time_s: number(&b["time_s"], &format!("bend {i}: `time_s`"))?,
                    value: b["value"]
                        .as_u64()
                        .and_then(|v| u16::try_from(v).ok())
                        .filter(|v| *v <= 16_383)
                        .ok_or_else(|| format!("bend {i}: `value` is not 0..=16383"))?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let note_pitch = source["note_pitch"]
            .as_array()
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .enumerate()
            .map(|(i, p)| {
                Ok(CaseNotePitch {
                    time_s: number(&p["time_s"], &format!("note_pitch {i}: `time_s`"))?,
                    note: p["note"]
                        .as_u64()
                        .and_then(|n| usize::try_from(n).ok())
                        .filter(|n| *n < notes.len())
                        .ok_or_else(|| format!("note_pitch {i}: `note` is not a note index"))?,
                    semitones: number(&p["semitones"], &format!("note_pitch {i}: `semitones`"))?
                        as f32,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let values = |what: &str| -> Result<Vec<CaseValue>, String> {
            source[what]
                .as_array()
                .map_or(&[][..], Vec::as_slice)
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    Ok(CaseValue {
                        time_s: number(&v["time_s"], &format!("{what} {i}: `time_s`"))?,
                        value: number(&v["value"], &format!("{what} {i}: `value`"))? as f32,
                    })
                })
                .collect()
        };
        let note_values = |what: &str| -> Result<Vec<CaseNoteValue>, String> {
            source[what]
                .as_array()
                .map_or(&[][..], Vec::as_slice)
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    Ok(CaseNoteValue {
                        time_s: number(&v["time_s"], &format!("{what} {i}: `time_s`"))?,
                        note: v["note"]
                            .as_u64()
                            .and_then(|n| usize::try_from(n).ok())
                            .filter(|n| *n < notes.len())
                            .ok_or_else(|| format!("{what} {i}: `note` is not a note index"))?,
                        value: number(&v["value"], &format!("{what} {i}: `value`"))? as f32,
                    })
                })
                .collect()
        };
        let (pressure, timbre) = (values("pressure")?, values("timbre")?);
        let (note_pressure, note_timbre) =
            (note_values("note_pressure")?, note_values("note_timbre")?);
        Source::Patch {
            seed: source["seed"].as_u64(),
            notes,
            automation,
            controls,
            bends,
            bend_range: if source["bend_range"].is_null() {
                2.0
            } else {
                number(&source["bend_range"], "`source.bend_range`")?
            },
            note_pitch,
            pressure,
            timbre,
            note_pressure,
            note_timbre,
            mpe: source["mpe"].as_bool().unwrap_or(false),
            patch: source["patch"].clone(),
        }
    } else {
        Source::Other(kind.to_owned())
    };
    Ok(Case {
        name: name.to_owned(),
        description: doc["description"].as_str().unwrap_or("").to_owned(),
        sample_rate,
        seconds,
        source,
    })
}

/// An expected file (`tests/golden/expected/<name>.toml`): the part this command needs.
#[derive(Clone, Debug, PartialEq)]
pub struct Expected {
    pub sample_rate: u32,
    pub frames: usize,
    pub hash: String,
    /// Platforms known to differ, by `{arch}-{os}`: their own hash, or `summary-only`.
    pub platform_hash: BTreeMap<String, String>,
}

pub fn parse_expected(text: &str) -> Result<Expected, String> {
    let doc = toml_lite::parse(text)?;
    Ok(Expected {
        sample_rate: doc["sample_rate"]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or("`sample_rate` is missing")?,
        frames: doc["frames"].as_u64().ok_or("`frames` is missing")? as usize,
        hash: doc["hash"].as_str().ok_or("`hash` is missing")?.to_owned(),
        platform_hash: doc["platform_hash"]
            .as_object()
            .map(|o| {
                o.iter()
                    .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned())))
                    .collect()
            })
            .unwrap_or_default(),
    })
}

/// `x86_64-linux`, as `enth_golden::platform_key` names it.
pub fn platform_key() -> String {
    format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS)
}

/// The engine's golden hash (`tests/golden/src/summary.rs`, `hash_samples`): SHA-256 over the sample rate, the
/// channel count and the number of samples (little-endian `u32`, `u16`, `u64`), then each sample's `f32` bits.
pub fn engine_hash(sample_rate: u32, channels: u16, samples: &[f32]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(sample_rate.to_le_bytes());
    hasher.update(channels.to_le_bytes());
    hasher.update((samples.len() as u64).to_le_bytes());
    for s in samples {
        hasher.update(s.to_bits().to_le_bytes());
    }
    hex(&hasher.finalize())
}

/// What `--profile FILE` can say about a plugin (a TOML file; every key is optional).
///
/// ```toml
/// state_field = "patch"                 # the persisted field the patch goes in
/// blocks = [1, 64, 100, 4096]           # host block sizes to render at
/// cases = ["osc-saw-440", "adsr-pad"]   # only these cases (the others are reported as skipped)
/// [exclude]                             # never rendered, each with its reason (not with `cases`)
/// voice-mono = "render seed 11: the plugin always renders with the default seed"
/// [differs]                             # known to differ, under investigation: rendered, reported, not failing
/// pad-choir = "differs from frame 0: 96000 of 192000 samples, largest 0.03"
/// [automation]                          # host parameter events standing in for a case's automation
/// svf-cutoff-jump-slot = "Slot 1=0.8257070779800415@0.2503"   # its patch binds slot 1 to the automated address
/// ```
#[derive(Clone, Debug, Default)]
pub struct Profile {
    pub state_field: Option<String>,
    pub blocks: Option<Vec<u32>>,
    pub cases: Option<Vec<String>>,
    /// Cases left out, each with the reason (lane TST).
    pub exclude: BTreeMap<String, String>,
    /// Cases known to differ from the engine and under investigation, each with what was measured (lane TST).
    pub differs: BTreeMap<String, String>,
    pub automation: BTreeMap<String, String>,
}

/// A profile table of case names and reasons: every value a string that says something.
fn reasons(doc: &Value, table: &str) -> Result<BTreeMap<String, String>, String> {
    let Some(object) = doc.get(table) else {
        return Ok(BTreeMap::new());
    };
    object
        .as_object()
        .ok_or_else(|| format!("`{table}` is not a table of case names and reasons"))?
        .iter()
        .map(|(name, reason)| match reason.as_str() {
            Some(r) if !r.trim().is_empty() => Ok((name.clone(), r.to_owned())),
            _ => Err(format!(
                "[{table}] {name}: the reason must be a string that says why"
            )),
        })
        .collect()
}

pub fn parse_profile(text: &str) -> Result<Profile, String> {
    let doc = toml_lite::parse(text)?;
    let blocks = match doc.get("blocks") {
        None => None,
        Some(v) => Some(
            v.as_array()
                .ok_or("`blocks` is not an array")?
                .iter()
                .map(|b| {
                    b.as_u64()
                        .and_then(|b| u32::try_from(b).ok())
                        .filter(|b| *b > 0)
                        .ok_or_else(|| "`blocks` holds a value that is not a block size".to_owned())
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
    };
    let cases = match doc.get("cases") {
        None => None,
        Some(v) => Some(
            v.as_array()
                .ok_or("`cases` is not an array")?
                .iter()
                .map(|c| {
                    c.as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| "`cases` holds a value that is not a name".to_owned())
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
    };
    let automation = doc["automation"]
        .as_object()
        .map(|o| {
            o.iter()
                .map(|(k, v)| {
                    v.as_str()
                        .map(|s| (k.clone(), s.to_owned()))
                        .ok_or_else(|| format!("[automation] {k}: not a string"))
                })
                .collect::<Result<BTreeMap<_, _>, _>>()
        })
        .transpose()?
        .unwrap_or_default();
    let exclude = reasons(&doc, "exclude")?;
    let differs = reasons(&doc, "differs")?;
    if let Some(both) = exclude.keys().find(|name| differs.contains_key(*name)) {
        return Err(format!("{both} is under both [exclude] and [differs]"));
    }
    if cases.is_some() && !(exclude.is_empty() && differs.is_empty()) {
        return Err(
            "a profile names the cases to run (`cases`) or the ones it leaves out ([exclude], [differs]), not both"
                .to_owned(),
        );
    }
    Ok(Profile {
        state_field: doc["state_field"].as_str().map(str::to_owned),
        blocks,
        cases,
        exclude,
        differs,
        automation,
    })
}

/// The events of a case in the order the engine applies them: automation first, then the controls, then each
/// note's on and off, stably sorted by frame. Events at or after `frames` are dropped.
///
/// `automation` is already resolved to host parameter events (`frame`, parameter id, value), and `controls` to host
/// events ([`controls_as_host_events`]).
pub fn schedule(
    notes: &[CaseNote],
    automation: &[(u64, u32, f64)],
    controls: &[Scheduled],
    sample_rate: u32,
    frames: u64,
) -> Schedule {
    let sr = f64::from(sample_rate);
    let mut events: Vec<Scheduled> =
        Vec::with_capacity(automation.len() + controls.len() + 2 * notes.len());
    for &(frame, id, value) in automation {
        events.push(Scheduled {
            frame,
            kind: Kind::Param { id, value },
        });
    }
    events.extend_from_slice(controls);
    for (i, n) in notes.iter().enumerate() {
        let note_id = u32::try_from(i).unwrap_or(u32::MAX);
        let key = u16::from(n.key);
        events.push(Scheduled {
            frame: seconds_to_frame(n.on_s, sr).unwrap_or(0),
            kind: Kind::NoteOn {
                key,
                note_id,
                velocity: f64::from(n.velocity),
            },
        });
        events.push(Scheduled {
            frame: seconds_to_frame(n.off_s, sr).unwrap_or(0),
            kind: Kind::NoteOff { key, note_id },
        });
    }
    events.retain(|e| e.frame < frames);
    // Stable, and by frame only: the engine's order for events on one frame is the push order above.
    events.sort_by_key(|e| e.frame);
    Schedule { events }
}

/// A case's controls as the host events a host would send (see the module docs): `macroN` → the parameter named
/// `Macro N`, `modwheel` → MIDI CC 1. `Err` names why the case cannot go through the plugin (a skip, not a failure).
pub fn controls_as_host_events(
    controls: &[CaseControl],
    sample_rate: u32,
    resolve: &dyn Fn(&str) -> Option<u32>,
) -> Result<Vec<Scheduled>, String> {
    let sr = f64::from(sample_rate);
    controls
        .iter()
        .map(|c| {
            let frame = seconds_to_frame(c.time_s, sr)?;
            let kind = if c.source == "modwheel" {
                let k = (f64::from(c.value) * 127.0).round();
                if !(0.0..=127.0).contains(&k) || (k as f32 / 127.0) != c.value {
                    return Err(format!(
                        "mod wheel value {} is not k/127: MIDI CC 1 cannot carry it exactly",
                        c.value
                    ));
                }
                Kind::MidiCc {
                    channel: 0,
                    cc: 1,
                    value: k as u8,
                }
            } else {
                let n = c
                    .source
                    .strip_prefix("macro")
                    .and_then(|n| n.parse::<u8>().ok())
                    .filter(|n| (1..=8).contains(n))
                    .ok_or_else(|| {
                        format!("control source {:?}: macro1..macro8 or modwheel", c.source)
                    })?;
                let id = resolve(&format!("Macro {n}"))
                    .ok_or_else(|| format!("the plugin has no parameter named \"Macro {n}\""))?;
                Kind::Param {
                    id,
                    value: f64::from(c.value),
                }
            };
            Ok(Scheduled { frame, kind })
        })
        .collect()
}

/// A case's pitch as the host events a host would send (see the module docs): the bends as MIDI pitch bend on
/// channel 0, the note pitch moves as note expression tuning of the note's id. `Err` names why the case cannot go
/// through the plugin (a skip): a bend range other than the plugin's default of 2 semitones.
pub fn pitch_as_host_events(
    bends: &[CaseBend],
    bend_range: f64,
    note_pitch: &[CaseNotePitch],
    notes: &[CaseNote],
    sample_rate: u32,
) -> Result<(Vec<Scheduled>, Vec<Scheduled>), String> {
    if !bends.is_empty() && bend_range != 2.0 {
        return Err(format!(
            "bend_range {bend_range}: the plugin reads pitch bend with its instance's range, 2 semitones by default"
        ));
    }
    let sr = f64::from(sample_rate);
    let bends = bends
        .iter()
        .map(|b| {
            Ok(Scheduled {
                frame: seconds_to_frame(b.time_s, sr)?,
                kind: Kind::MidiBend {
                    channel: 0,
                    value: b.value,
                },
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let tuning = note_pitch
        .iter()
        .map(|p| {
            Ok(Scheduled {
                frame: seconds_to_frame(p.time_s, sr)?,
                kind: Kind::NoteTuning {
                    key: u16::from(notes[p.note].key),
                    note_id: u32::try_from(p.note).unwrap_or(u32::MAX),
                    semitones: f64::from(p.semitones),
                },
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok((bends, tuning))
}

/// `enth_engine::bend_semitones` (the plugin's 14-bit mapping), for the test host's own exactness checks.
pub fn bend_semitones(value: u16, range: f32) -> f32 {
    let v = value.min(16_383);
    let d = f32::from(v) - 8192.0;
    if v < 8192 {
        d / 8192.0 * range
    } else {
        d / 8191.0 * range
    }
}

/// `enth_engine::midi::pressure_value`: a 7-bit pressure as the engine's 0–1.
pub fn pressure_value(raw: u8) -> f32 {
    f32::from(raw.min(127)) / 127.0
}

/// `enth_engine::midi::timbre_value`: a 7-bit CC 74 as the engine's −1..1.
pub fn timbre_value(raw: u8) -> f32 {
    let r = raw.min(127);
    if r >= 64 {
        f32::from(r - 64) / 63.0
    } else {
        (f32::from(r) - 64.0) / 64.0
    }
}

/// The 7-bit value `map` takes exactly to `value`, if there is one.
fn exact_7bit(value: f32, map: fn(u8) -> f32) -> Option<u8> {
    (0..=127u8).find(|&k| map(k).to_bits() == value.to_bits())
}

/// A case's MPE dimensions as host events (see the module docs): `(channel, per_note)`, the channel pressure and
/// CC 74 of channel 0 (sent after the bends) and each note's own values (after the note pitch). As MPE, each note's
/// own pitch, pressure and timbre are its member channel's (`note + 1`); otherwise CLAP note expressions, the pitch
/// staying with [`pitch_as_host_events`]. `Err` names why the case cannot go through the plugin (a skip).
pub fn expression_as_host_events(
    source: (&[CaseValue], &[CaseValue]),
    own: (&[CaseNotePitch], &[CaseNoteValue], &[CaseNoteValue]),
    notes: &[CaseNote],
    mpe: bool,
    sample_rate: u32,
) -> Result<(Vec<Scheduled>, Vec<Scheduled>), String> {
    let sr = f64::from(sample_rate);
    let (pressure, timbre) = source;
    let (note_pitch, note_pressure, note_timbre) = own;
    let raw = |v: f32, map: fn(u8) -> f32, what: &str| {
        exact_7bit(v, map).ok_or_else(|| format!("{what} {v} is no 7-bit MIDI value exactly"))
    };
    let mut channel = Vec::new();
    for p in pressure {
        channel.push(Scheduled {
            frame: seconds_to_frame(p.time_s, sr)?,
            kind: Kind::MidiPressure {
                channel: 0,
                value: raw(p.value, pressure_value, "pressure")?,
            },
        });
    }
    for t in timbre {
        channel.push(Scheduled {
            frame: seconds_to_frame(t.time_s, sr)?,
            kind: Kind::MidiCc {
                channel: 0,
                cc: 74,
                value: raw(t.value, timbre_value, "timbre")?,
            },
        });
    }
    let mut per_note = Vec::new();
    let id = |note: usize| u32::try_from(note).unwrap_or(u32::MAX);
    let member = |note: usize| -> Result<u8, String> {
        u8::try_from(note + 1)
            .ok()
            .filter(|c| *c <= 15)
            .ok_or_else(|| format!("note {note}: MPE has 15 member channels"))
    };
    if mpe {
        for p in note_pitch {
            let value = (0..=16_383u16)
                .find(|&v| bend_semitones(v, 48.0).to_bits() == p.semitones.to_bits())
                .ok_or_else(|| {
                    format!(
                        "note pitch {}: no 14-bit bend at 48 semitones gives it exactly",
                        p.semitones
                    )
                })?;
            per_note.push(Scheduled {
                frame: seconds_to_frame(p.time_s, sr)?,
                kind: Kind::MidiBend {
                    channel: member(p.note)?,
                    value,
                },
            });
        }
    }
    for p in note_pressure {
        let frame = seconds_to_frame(p.time_s, sr)?;
        per_note.push(Scheduled {
            frame,
            kind: if mpe {
                Kind::MidiPressure {
                    channel: member(p.note)?,
                    value: raw(p.value, pressure_value, "note pressure")?,
                }
            } else {
                Kind::NotePressure {
                    key: u16::from(notes[p.note].key),
                    note_id: id(p.note),
                    value: f64::from(p.value),
                }
            },
        });
    }
    for t in note_timbre {
        let frame = seconds_to_frame(t.time_s, sr)?;
        per_note.push(Scheduled {
            frame,
            kind: if mpe {
                Kind::MidiCc {
                    channel: member(t.note)?,
                    cc: 74,
                    value: raw(t.value, timbre_value, "note timbre")?,
                }
            } else {
                // The plugin reads brightness `b` (an f32) as `2 b − 1`.
                let b = f64::midpoint(f64::from(t.value), 1.0);
                if 2.0 * (b as f32) - 1.0 != t.value {
                    return Err(format!(
                        "note timbre {}: brightness cannot carry it exactly",
                        t.value
                    ));
                }
                Kind::NoteBrightness {
                    key: u16::from(notes[t.note].key),
                    note_id: id(t.note),
                    value: b,
                }
            },
        });
    }
    Ok((channel, per_note))
}

/// The MPE Configuration Message for the lower zone with 15 member channels (RPN 6 on channel 1), at frame 0.
pub fn mpe_configuration() -> Vec<Scheduled> {
    [(101, 0), (100, 6), (6, 15)]
        .into_iter()
        .map(|(cc, value)| Scheduled {
            frame: 0,
            kind: Kind::MidiCc {
                channel: 0,
                cc,
                value,
            },
        })
        .collect()
}

/// A fault the host makes on purpose, so a run can show that the check is able to fail.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Inject {
    #[default]
    None,
    /// Flip the lowest bit of the first sample before hashing.
    FlipBit,
}

impl Inject {
    pub fn parse(text: &str) -> Result<Self, String> {
        match text {
            "none" => Ok(Self::None),
            "flip-bit" => Ok(Self::FlipBit),
            other => Err(format!(
                "--inject {other:?}: cli-equal knows `flip-bit` (the hash of the first sample's lowest bit is flipped)"
            )),
        }
    }
}

/// One render of one case at one block size.
#[derive(Clone, Debug)]
pub struct Rendered {
    pub block: u32,
    pub sha256: String,
    pub peak: f32,
    pub non_finite: usize,
}

/// Renders `case` through a new instance at `block` and hashes it the engine's way.
pub fn render_case(
    entry: &PluginEntry,
    id: &CStr,
    case: &Case,
    events: &Schedule,
    state_bytes: &[u8],
    block: u32,
    inject: Inject,
) -> Result<Rendered, String> {
    render_case_samples(entry, id, case, events, state_bytes, block, inject).map(|(r, ..)| r)
}

/// [`render_case`], keeping the samples (channels interleaved) and the channel count.
pub fn render_case_samples(
    entry: &PluginEntry,
    id: &CStr,
    case: &Case,
    events: &Schedule,
    state_bytes: &[u8],
    block: u32,
    inject: Inject,
) -> Result<(Rendered, Vec<f32>, usize), String> {
    let frames = case.frames();
    let blocks = frames.div_ceil(block as usize);
    let config = RenderConfig {
        sample_rate: f64::from(case.sample_rate),
        block,
        frames: (blocks * block as usize) as u64,
    };
    let mut session = Session::open_bare(entry, id, Some(state_bytes), config)?;
    session.schedule = events.clone();
    let processor = session.activate()?;
    let out = run_job_ext(session.setup(processor), ProcessThread::Dedicated)?;
    session.close(out.processor);
    let channels = out.channels;
    let mut samples = out.samples;
    samples.truncate(frames * channels);
    if inject == Inject::FlipBit
        && let Some(first) = samples.first_mut()
    {
        *first = f32::from_bits(first.to_bits() ^ 1);
    }
    let s = stats(&samples, channels);
    let rendered = Rendered {
        block,
        sha256: engine_hash(case.sample_rate, channels as u16, &samples),
        peak: s.peak,
        non_finite: s.non_finite,
    };
    Ok((rendered, samples, channels))
}

/// How a plugin's render differs from the engine's, sample by sample (lane TST): what stands behind a `differs`.
#[derive(Clone, Debug, PartialEq)]
pub struct Difference {
    pub engine_channels: usize,
    pub plugin_channels: usize,
    /// Frames compared: the shorter of the two.
    pub frames: usize,
    /// Samples whose bits differ, over the channels both have.
    pub differing: usize,
    pub first_frame: Option<usize>,
    pub last_frame: Option<usize>,
    /// The largest absolute difference (infinite where one side is not finite) and its frame.
    pub largest: f32,
    pub largest_frame: usize,
    pub engine_peak: f32,
    pub plugin_peak: f32,
}

/// Compares two interleaved renders sample by sample.
pub fn difference(
    engine: &[f32],
    engine_channels: usize,
    plugin: &[f32],
    plugin_channels: usize,
) -> Difference {
    let (ec, pc) = (engine_channels.max(1), plugin_channels.max(1));
    let frames = (engine.len() / ec).min(plugin.len() / pc);
    let channels = ec.min(pc);
    let peak = |v: &[f32]| v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    let mut d = Difference {
        engine_channels: ec,
        plugin_channels: pc,
        frames,
        differing: 0,
        first_frame: None,
        last_frame: None,
        largest: 0.0,
        largest_frame: 0,
        engine_peak: peak(engine),
        plugin_peak: peak(plugin),
    };
    for f in 0..frames {
        for c in 0..channels {
            let (e, p) = (engine[f * ec + c], plugin[f * pc + c]);
            if e.to_bits() == p.to_bits() {
                continue;
            }
            d.differing += 1;
            d.first_frame.get_or_insert(f);
            d.last_frame = Some(f);
            let gap = if e.is_finite() && p.is_finite() {
                (e - p).abs()
            } else {
                f32::INFINITY
            };
            if gap > d.largest {
                d.largest = gap;
                d.largest_frame = f;
            }
        }
    }
    d
}

impl Difference {
    /// One line for a report and a profile entry.
    pub fn describe(&self, sample_rate: u32) -> String {
        use std::fmt::Write as _;
        let sr = f64::from(sample_rate);
        let mut text = String::new();
        if self.engine_channels != self.plugin_channels {
            let _ = write!(
                text,
                "engine {} channels, plugin {}; ",
                self.engine_channels, self.plugin_channels
            );
        }
        match (self.first_frame, self.last_frame) {
            (Some(first), Some(last)) => {
                let db = if self.engine_peak > 0.0 && self.largest > 0.0 {
                    format!(
                        " ({:.1} dB re the engine's peak {:.4})",
                        20.0 * f64::from(self.largest / self.engine_peak).log10(),
                        self.engine_peak
                    )
                } else {
                    String::new()
                };
                let _ = write!(
                    text,
                    "{} of {} samples differ, from frame {first} ({:.4} s) to frame {last} ({:.4} s); largest {:e} at frame {} ({:.4} s){db}",
                    self.differing,
                    self.frames * self.engine_channels.min(self.plugin_channels),
                    first as f64 / sr,
                    last as f64 / sr,
                    self.largest,
                    self.largest_frame,
                    self.largest_frame as f64 / sr,
                );
            }
            _ => {
                let _ = write!(
                    text,
                    "every one of the {} shared frames is equal",
                    self.frames
                );
            }
        }
        text
    }

    fn to_json(&self, sample_rate: u32) -> Value {
        json!({
            "engine_channels": self.engine_channels,
            "plugin_channels": self.plugin_channels,
            "frames": self.frames,
            "differing_samples": self.differing,
            "first_frame": self.first_frame,
            "last_frame": self.last_frame,
            "largest": self.largest,
            "largest_frame": self.largest_frame,
            "engine_peak": self.engine_peak,
            "plugin_peak": self.plugin_peak,
            "text": self.describe(sample_rate),
        })
    }
}

/// The engine's render of `name` as `enth-golden --dump DIR` writes it: raw little-endian `f32`, channels interleaved.
pub fn read_engine_samples(dir: &Path, name: &str) -> Result<Vec<f32>, String> {
    let path = dir.join(format!("{name}.f32"));
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.len() % 4 != 0 {
        return Err(format!("{}: not a whole number of f32", path.display()));
    }
    Ok(bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Every block size gives the engine's hash (or, with no expected file, one hash).
    Equal,
    /// The block sizes agree, on a hash that is not the engine's.
    Differs,
    /// Two block sizes disagree.
    BlockDependent,
    Skipped,
    /// The case could not be run (the plugin refused the state, `process()` failed, a bad file).
    Error,
    /// Left out by the profile's `[exclude]`, with its reason; not rendered.
    Excluded,
    /// Listed under the profile's `[differs]` and still not equal: rendered and reported, not failing the run.
    KnownDiffers,
}

impl Status {
    pub fn name(&self) -> &'static str {
        match self {
            Status::Equal => "equal",
            Status::Differs => "differs",
            Status::BlockDependent => "block-dependent",
            Status::Skipped => "skipped",
            Status::Error => "error",
            Status::Excluded => "excluded",
            Status::KnownDiffers => "known-differs",
        }
    }
}

#[derive(Clone, Debug)]
pub struct CaseReport {
    pub name: String,
    pub status: Status,
    pub reason: Option<String>,
    pub renders: Vec<Rendered>,
    pub expected: Option<String>,
    pub frames: usize,
    /// With `--engine-samples`, for a case that is not equal: how the samples differ (the JSON of [`Difference`]).
    pub difference: Option<Value>,
}

impl CaseReport {
    fn skipped(name: &str, reason: impl Into<String>) -> Self {
        Self::not_rendered(name, Status::Skipped, reason)
    }

    fn not_rendered(name: &str, status: Status, reason: impl Into<String>) -> Self {
        Self {
            name: name.to_owned(),
            status,
            reason: Some(reason.into()),
            renders: Vec::new(),
            expected: None,
            frames: 0,
            difference: None,
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "status": self.status.name(),
            "reason": self.reason,
            "frames": self.frames,
            "expected": self.expected,
            "difference": self.difference,
            "renders": self.renders.iter().map(|r| json!({
                "block": r.block, "sha256": r.sha256, "peak": r.peak, "non_finite_samples": r.non_finite,
            })).collect::<Vec<_>>(),
        })
    }
}

#[derive(Clone, Debug)]
pub struct Options {
    /// Case files, or directories of them.
    pub cases: Vec<PathBuf>,
    /// Where `<name>.toml` expected files live; `None` compares block sizes with each other only.
    pub expected_dir: Option<PathBuf>,
    pub only: Vec<String>,
    pub blocks: Vec<u32>,
    pub profile: Profile,
    pub state_field: String,
    pub min_compared: usize,
    /// Write `<name>.toml` expected files from this plugin's own render (the first block size).
    pub write_expected: Option<PathBuf>,
    pub inject: Inject,
    /// Every case is compared or excluded by the profile with a reason; anything else fails the run, and the floor
    /// is every case that is not excluded (lane TST).
    pub every_case: bool,
    /// The engine's renders (`enth-golden --dump`): a case that is not equal gets its measured difference.
    pub engine_samples: Option<PathBuf>,
}

pub struct Report {
    pub cases: Vec<CaseReport>,
    pub min_compared: usize,
}

impl Report {
    pub fn count(&self, status: &Status) -> usize {
        self.cases.iter().filter(|c| &c.status == status).count()
    }

    /// Cases that were rendered and judged.
    pub fn compared(&self) -> usize {
        self.cases
            .iter()
            .filter(|c| !matches!(c.status, Status::Skipped | Status::Error | Status::Excluded))
            .count()
    }

    pub fn ok(&self) -> bool {
        self.count(&Status::Differs) == 0
            && self.count(&Status::BlockDependent) == 0
            && self.count(&Status::Error) == 0
            && self.compared() >= self.min_compared
    }

    pub fn to_json(&self) -> Value {
        json!({
            "equal": self.count(&Status::Equal),
            "differs": self.count(&Status::Differs),
            "block_dependent": self.count(&Status::BlockDependent),
            "skipped": self.count(&Status::Skipped),
            "excluded": self.count(&Status::Excluded),
            "known_differs": self.count(&Status::KnownDiffers),
            "errors": self.count(&Status::Error),
            "compared": self.compared(),
            "min_compared": self.min_compared,
            "ok": self.ok(),
            "cases": self.cases.iter().map(CaseReport::to_json).collect::<Vec<_>>(),
        })
    }
}

/// The case files in `paths` (a directory contributes its `*.toml`), sorted by name.
pub fn collect_cases(paths: &[PathBuf]) -> Result<Vec<(String, PathBuf)>, String> {
    let mut found = Vec::new();
    for path in paths {
        if path.is_dir() {
            for entry in std::fs::read_dir(path).map_err(|e| format!("{}: {e}", path.display()))? {
                let p = entry.map_err(|e| e.to_string())?.path();
                if p.extension().is_some_and(|e| e == "toml") {
                    found.push(p);
                }
            }
        } else if path.is_file() {
            found.push(path.clone());
        } else {
            return Err(format!(
                "{}: no such case file or directory",
                path.display()
            ));
        }
    }
    let mut named: Vec<(String, PathBuf)> = found
        .into_iter()
        .map(|p| {
            let name = p
                .file_stem()
                .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
            (name, p)
        })
        .collect();
    named.sort();
    named.dedup_by(|a, b| a.0 == b.0);
    Ok(named)
}

fn write_expected_file(dir: &Path, name: &str, case: &Case, hash: &str) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let text = format!(
        "# Written by `enth-test-host cli-equal --write-expected`: this plugin's own render, not the engine's.\nsample_rate = {}\nframes = {}\nhash = \"{hash}\"\n",
        case.sample_rate,
        case.frames()
    );
    std::fs::write(dir.join(format!("{name}.toml")), text)
        .map_err(|e| format!("{}: {e}", dir.display()))
}

/// Runs every case against `entry`.
pub fn run(entry: &PluginEntry, id: &CStr, opts: &Options) -> Result<Report, String> {
    let version = crate::host::plugin_version(entry, id);
    let files = collect_cases(&opts.cases)?;
    // Parameter names for the profile's automation, read from a throwaway instance.
    let params = {
        let config = RenderConfig::new(48_000.0, 64, 0.1)?;
        Session::open_bare(entry, id, None, config)?.params
    };
    let resolve = |name: &str| query::resolve_param(&params, name);
    // A name the profile leaves out or knows to differ must be a case: a stale entry would hide nothing and say
    // something false.
    let found: BTreeSet<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
    for (table, names) in [
        ("exclude", &opts.profile.exclude),
        ("differs", &opts.profile.differs),
    ] {
        if let Some(stale) = names.keys().find(|name| !found.contains(name.as_str())) {
            return Err(format!(
                "the profile's [{table}] names {stale:?}, which is no case here: remove it"
            ));
        }
    }
    let mut reports = Vec::new();
    for (name, path) in files {
        if !opts.only.is_empty() && !opts.only.contains(&name) {
            continue;
        }
        if let Some(allowed) = &opts.profile.cases
            && !allowed.contains(&name)
        {
            // Reported, never dropped silently (lane TST).
            reports.push(CaseReport::skipped(&name, "not in the profile's `cases`"));
            continue;
        }
        if let Some(reason) = opts.profile.exclude.get(&name) {
            reports.push(CaseReport::not_rendered(
                &name,
                Status::Excluded,
                format!("excluded by the profile: {reason}"),
            ));
            continue;
        }
        let mut report = run_one(entry, id, opts, &version, &resolve, &name, &path);
        if opts.every_case && report.status == Status::Skipped {
            report.status = Status::Error;
            report.reason = Some(format!(
                "skipped ({}) without being excluded: with --every-case a case is compared, or listed under the \
                 profile's [exclude] with this reason",
                report.reason.as_deref().unwrap_or("no reason")
            ));
        }
        if let Some(known) = opts.profile.differs.get(&name) {
            match report.status {
                Status::Differs | Status::BlockDependent => {
                    report.reason = Some(format!(
                        "{}: {}; under investigation (the profile's [differs]: {known})",
                        report.status.name(),
                        report.reason.as_deref().unwrap_or("")
                    ));
                    report.status = Status::KnownDiffers;
                }
                Status::Equal => {
                    report.status = Status::Error;
                    report.reason = Some(
                        "listed under the profile's [differs], but the plugin now gives the engine's hash at every \
                         block size: remove it from [differs]"
                            .to_owned(),
                    );
                }
                _ => {}
            }
        }
        reports.push(report);
    }
    if reports.is_empty() {
        return Err("no case matched; check --cases, --only and the profile's `cases`".to_owned());
    }
    // With --every-case the floor is every case that is not excluded: nothing may be skipped quietly.
    let floor = if opts.every_case {
        reports
            .iter()
            .filter(|r| r.status != Status::Excluded)
            .count()
            .max(opts.min_compared)
    } else {
        opts.min_compared
    };
    Ok(Report {
        cases: reports,
        min_compared: floor,
    })
}

fn run_one(
    entry: &PluginEntry,
    id: &CStr,
    opts: &Options,
    version: &str,
    resolve: &dyn Fn(&str) -> Option<u32>,
    name: &str,
    path: &Path,
) -> CaseReport {
    let error = |reason: String| CaseReport::not_rendered(name, Status::Error, reason);
    let case = match std::fs::read_to_string(path)
        .map_err(|e| format!("{}: {e}", path.display()))
        .and_then(|text| parse_case(name, &text))
    {
        Ok(case) => case,
        Err(e) => return error(e),
    };
    let Source::Patch {
        seed,
        notes,
        automation,
        controls,
        bends,
        bend_range,
        note_pitch,
        pressure,
        timbre,
        note_pressure,
        note_timbre,
        mpe,
        patch,
    } = &case.source
    else {
        let Source::Other(kind) = &case.source else {
            unreachable!("a source is a patch or another kind");
        };
        return CaseReport::skipped(name, format!("source kind {kind:?} is not a patch"));
    };
    if let Some(seed) = seed
        && *seed != DEFAULT_SEED
    {
        return CaseReport::skipped(
            name,
            format!("render seed {seed}: the plugin always renders with seed {DEFAULT_SEED}"),
        );
    }
    let frames = case.frames();

    // Automation: the profile's host parameter events, or the case has none.
    let mut host_automation = Vec::new();
    if let Some(script) = opts.profile.automation.get(name) {
        match notes::parse(script, f64::from(case.sample_rate), frames as u64, resolve) {
            Ok(parsed) => {
                for e in parsed.events {
                    match e.kind {
                        Kind::Param { id, value } => host_automation.push((e.frame, id, value)),
                        _ => {
                            return error(format!(
                                "profile automation for {name}: only `parameter=value@seconds` entries belong there"
                            ));
                        }
                    }
                }
            }
            Err(e) => return error(format!("profile automation for {name}: {e}")),
        }
    } else if !automation.is_empty() {
        return CaseReport::skipped(
            name,
            format!(
                "{} automation point(s) of engine addresses ({}…) need host parameter events: add `[automation] {name} = \"Slot 1=…@seconds\"` to a --profile",
                automation.len(),
                automation[0].addr
            ),
        );
    }

    let mut controls = match controls_as_host_events(controls, case.sample_rate, resolve) {
        Ok(c) => c,
        Err(reason) => return CaseReport::skipped(name, reason),
    };
    // Lane PB: the bends follow the controls, the tuning follows the notes (the engine's order on one frame).
    let (bends, mut tuning) =
        match pitch_as_host_events(bends, *bend_range, note_pitch, notes, case.sample_rate) {
            Ok(p) => p,
            Err(reason) => return CaseReport::skipped(name, reason),
        };
    let (channel_values, own_values) = match expression_as_host_events(
        (pressure, timbre),
        (note_pitch, note_pressure, note_timbre),
        notes,
        *mpe,
        case.sample_rate,
    ) {
        Ok(p) => p,
        Err(reason) => return CaseReport::skipped(name, reason),
    };
    if *mpe {
        // The MCM before everything; each note's own pitch goes as its member channel's bend instead.
        controls.splice(0..0, mpe_configuration());
        tuning.clear();
    }
    controls.extend(bends);
    controls.extend(channel_values);
    let mut events = schedule(
        notes,
        &host_automation,
        &controls,
        case.sample_rate,
        frames as u64,
    );
    if *mpe {
        // Note `i` on member channel `i + 1`.
        for e in &mut events.events {
            e.kind = match e.kind {
                Kind::NoteOn {
                    key,
                    note_id,
                    velocity,
                } => Kind::ChannelNoteOn {
                    channel: (note_id + 1) as u8,
                    key,
                    note_id,
                    velocity,
                },
                Kind::NoteOff { key, note_id } => Kind::ChannelNoteOff {
                    channel: (note_id + 1) as u8,
                    key,
                    note_id,
                },
                ref other => other.clone(),
            };
        }
    }
    events.events.extend(
        tuning
            .into_iter()
            .chain(own_values)
            .filter(|e| e.frame < frames as u64),
    );
    events.events.sort_by_key(|e| e.frame);
    let patch_text = patch.to_string();
    let state_bytes = match state::wrap_patch(&patch_text, &opts.state_field, version) {
        Ok(b) => b,
        Err(e) => return error(e),
    };

    // The expected file, if there is one for this case.
    let mut expected_hash = None;
    if let Some(dir) = &opts.expected_dir {
        let file = dir.join(format!("{name}.toml"));
        let expected = match std::fs::read_to_string(&file)
            .map_err(|e| format!("{}: {e}", file.display()))
            .and_then(|t| parse_expected(&t))
        {
            Ok(e) => e,
            Err(e) => return error(e),
        };
        if expected.sample_rate != case.sample_rate || expected.frames != frames {
            return error(format!(
                "{}: the expected file says {} frames at {} Hz, the case {} at {}",
                file.display(),
                expected.frames,
                expected.sample_rate,
                frames,
                case.sample_rate
            ));
        }
        match expected
            .platform_hash
            .get(&platform_key())
            .map(String::as_str)
        {
            Some("summary-only") => {
                return CaseReport::skipped(
                    name,
                    format!("{} is compared on its summary only", platform_key()),
                );
            }
            Some(own) => expected_hash = Some(own.to_owned()),
            None => expected_hash = Some(expected.hash),
        }
    }

    let mut renders = Vec::new();
    // The first block size's samples, kept for the measured difference.
    let mut first_samples = None;
    for &block in &opts.blocks {
        match render_case_samples(entry, id, &case, &events, &state_bytes, block, opts.inject) {
            Ok((r, samples, channels)) => {
                if first_samples.is_none() && opts.engine_samples.is_some() {
                    first_samples = Some((samples, channels));
                }
                renders.push(r);
            }
            Err(e) => return error(format!("block {block}: {e}")),
        }
    }
    let first = renders[0].sha256.clone();
    let consistent = renders.iter().all(|r| r.sha256 == first);
    let (status, reason) = if !consistent {
        (
            Status::BlockDependent,
            Some("the plugin's output depends on the host block size".to_owned()),
        )
    } else if let Some(want) = &expected_hash {
        if *want == first {
            (Status::Equal, None)
        } else {
            (
                Status::Differs,
                Some(format!("engine {want}, plugin {first}")),
            )
        }
    } else {
        (Status::Equal, None)
    };
    if consistent
        && let Some(dir) = &opts.write_expected
        && let Err(e) = write_expected_file(dir, name, &case, &first)
    {
        return error(e);
    }
    let mut reason = reason;
    let mut difference = None;
    if status != Status::Equal
        && let (Some(dir), Some((samples, channels))) = (&opts.engine_samples, &first_samples)
    {
        match read_engine_samples(dir, name) {
            Ok(engine) => {
                let d = self::difference(&engine, engine.len() / frames.max(1), samples, *channels);
                reason = Some(format!(
                    "{}; block {}: {}",
                    reason.unwrap_or_default(),
                    opts.blocks[0],
                    d.describe(case.sample_rate)
                ));
                difference = Some(d.to_json(case.sample_rate));
            }
            Err(e) => {
                reason = Some(format!(
                    "{}; no measured difference: {e}",
                    reason.unwrap_or_default()
                ));
            }
        }
    }
    CaseReport {
        name: name.to_owned(),
        status,
        reason,
        renders,
        expected: expected_hash,
        frames,
        difference,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CASE: &str = r#"
description = "two notes"
sample_rate = 48000
seconds = 1.0

[source]
kind = "patch"
seed = 7
notes = [
    { key = 60, velocity = 0.5, on_s = 0.0, off_s = 0.5 },
    { key = 64, on_s = 0.25, off_s = 0.25 },
]
automation = [{ time_s = 0.1, addr = "osc1.level", value = 20.0 }]
controls = [{ time_s = 0.3, source = "modwheel", value = 1.0 }]

[source.patch]
schema = 1
voice = { amp_env = "env1" }
"#;

    #[test]
    fn a_case_file_is_read() {
        let case = parse_case("c", CASE).unwrap();
        assert_eq!(case.frames(), 48_000);
        let Source::Patch {
            seed,
            notes,
            automation,
            controls,
            patch,
            ..
        } = &case.source
        else {
            panic!("a patch source");
        };
        assert_eq!(
            controls,
            &[CaseControl {
                time_s: 0.3,
                source: "modwheel".to_owned(),
                value: 1.0
            }]
        );
        assert_eq!(*seed, Some(7));
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[1].velocity, 0.8, "the default velocity");
        assert_eq!(automation[0].addr, "osc1.level");
        assert_eq!(patch["voice"]["amp_env"], "env1");
        let sine = parse_case(
            "s",
            "sample_rate = 48000\nseconds = 1\n[source]\nkind = \"sine\"\nfrequency_hz = 440.0\namplitude = 0.5\n",
        )
        .unwrap();
        assert_eq!(sine.source, Source::Other("sine".to_owned()));
    }

    #[test]
    fn mpe_dimensions_go_over_as_member_channel_midi_or_note_expressions() {
        let case = parse_case(
            "m",
            r#"
sample_rate = 48000
seconds = 1
[source]
kind = "patch"
mpe = true
notes = [ { key = 48, on_s = 0.0, off_s = 0.5 }, { key = 55, on_s = 0.0, off_s = 0.5 } ]
pressure = [ { time_s = 0.25, value = 1.0 } ]
timbre = [ { time_s = 0.25, value = -1.0 } ]
note_pitch = [ { time_s = 0.1, note = 1, semitones = -0.375 } ]
note_pressure = [ { time_s = 0.1, note = 0, value = 0.0 } ]
note_timbre = [ { time_s = 0.1, note = 1, value = 0.0 } ]
[source.patch]
voice = { amp_env = "env1" }
"#,
        )
        .unwrap();
        let Source::Patch {
            notes,
            note_pitch,
            pressure,
            timbre,
            note_pressure,
            note_timbre,
            mpe,
            ..
        } = &case.source
        else {
            panic!("a patch source");
        };
        assert!(*mpe);
        let (channel, own) = expression_as_host_events(
            (pressure, timbre),
            (note_pitch, note_pressure, note_timbre),
            notes,
            true,
            48_000,
        )
        .unwrap();
        let kinds = |v: &[Scheduled]| v.iter().map(|e| e.kind.clone()).collect::<Vec<_>>();
        assert_eq!(
            kinds(&channel),
            [
                Kind::MidiPressure {
                    channel: 0,
                    value: 127
                },
                Kind::MidiCc {
                    channel: 0,
                    cc: 74,
                    value: 0
                }
            ]
        );
        // -0.375 semitones is 14-bit 8128 at MPE's 48; note 0 on channel 2, note 1 on channel 3.
        assert_eq!(
            kinds(&own),
            [
                Kind::MidiBend {
                    channel: 2,
                    value: 8128
                },
                Kind::MidiPressure {
                    channel: 1,
                    value: 0
                },
                Kind::MidiCc {
                    channel: 2,
                    cc: 74,
                    value: 64
                }
            ]
        );
        // Without MPE: CLAP note expressions (brightness (t + 1) / 2); a value MIDI cannot carry skips.
        let (_, own) = expression_as_host_events(
            (pressure, timbre),
            (note_pitch, note_pressure, note_timbre),
            notes,
            false,
            48_000,
        )
        .unwrap();
        assert!(
            matches!(own[1].kind, Kind::NoteBrightness { key: 55, note_id: 1, value } if value == 0.5)
        );
        let odd = [CaseValue {
            time_s: 0.0,
            value: 0.3,
        }];
        assert!(
            expression_as_host_events((&odd, &[]), (&[], &[], &[]), notes, false, 48_000).is_err()
        );
        assert_eq!(mpe_configuration().len(), 3);
        // The mappings mirror the engine's.
        assert_eq!(
            (timbre_value(0), timbre_value(64), timbre_value(127)),
            (-1.0, 0.0, 1.0)
        );
        assert_eq!(bend_semitones(7680, 48.0), -3.0);
    }

    #[test]
    fn pitch_goes_over_as_midi_bend_and_note_tuning_in_the_engines_order() {
        let case = parse_case(
            "p",
            r#"
sample_rate = 48000
seconds = 1
[source]
kind = "patch"
notes = [ { key = 60, on_s = 0.0, off_s = 0.5 }, { key = 67, on_s = 0.25, off_s = 0.5 } ]
bends = [ { time_s = 0.25, value = 16383 }, { time_s = 0.0, value = 8192 } ]
note_pitch = [ { time_s = 0.25, note = 1, semitones = 0.3870968 } ]
[source.patch]
voice = { amp_env = "env1" }
"#,
        )
        .unwrap();
        let Source::Patch {
            notes,
            bends,
            bend_range,
            note_pitch,
            ..
        } = &case.source
        else {
            panic!("a patch source");
        };
        assert_eq!(*bend_range, 2.0);
        let (b, t) = pitch_as_host_events(bends, *bend_range, note_pitch, notes, 48_000).unwrap();
        assert!(
            matches!(t[0].kind, Kind::NoteTuning { key: 67, note_id: 1, semitones } if semitones as f32 == 0.3870968f32)
        );
        let mut s = schedule(notes, &[], &b, 48_000, 48_000);
        s.events.extend(t);
        s.events.sort_by_key(|e| e.frame);
        // At 12,000: the bend, then note 1's on, then its tuning.
        let at: Vec<&Kind> = s
            .events
            .iter()
            .filter(|e| e.frame == 12_000)
            .map(|e| &e.kind)
            .collect();
        assert!(
            matches!(
                at[0],
                Kind::MidiBend {
                    channel: 0,
                    value: 16_383
                }
            ),
            "{at:?}"
        );
        assert!(matches!(at[1], Kind::NoteOn { note_id: 1, .. }));
        assert!(matches!(at[2], Kind::NoteTuning { .. }));
        // Another range cannot be played by a plugin in its default state.
        assert!(pitch_as_host_events(bends, 12.0, note_pitch, notes, 48_000).is_err());
    }

    #[test]
    fn events_follow_the_engine_order_and_drop_what_is_past_the_end() {
        let notes = [
            CaseNote {
                key: 60,
                velocity: 0.5,
                on_s: 0.0,
                off_s: 0.5,
            },
            // Zero length: on, then off, on the same frame.
            CaseNote {
                key: 64,
                velocity: 1.0,
                on_s: 0.25,
                off_s: 0.25,
            },
            // The off falls after the end of a 0.6 s render.
            CaseNote {
                key: 67,
                velocity: 0.25,
                on_s: 0.5,
                off_s: 2.0,
            },
        ];
        let auto = [(12_000u64, 7u32, 0.5f64)];
        let s = schedule(&notes, &auto, &[], 48_000, 28_800);
        let frames: Vec<u64> = s.events.iter().map(|e| e.frame).collect();
        assert_eq!(
            frames,
            [0, 12_000, 12_000, 12_000, 24_000, 24_000],
            "{:?}",
            s.events
        );
        // On the frame 12,000 the automation comes first, then note 1's on, then its off.
        assert!(matches!(s.events[1].kind, Kind::Param { id: 7, .. }));
        assert!(matches!(s.events[2].kind, Kind::NoteOn { note_id: 1, .. }));
        assert!(matches!(s.events[3].kind, Kind::NoteOff { note_id: 1, .. }));
        // At 24,000 note 0's off precedes note 2's on: performance order, not "offs first".
        assert!(matches!(s.events[4].kind, Kind::NoteOff { note_id: 0, .. }));
        assert!(matches!(s.events[5].kind, Kind::NoteOn { note_id: 2, .. }));
        // Velocities are the exact f64 of the f32.
        assert!(matches!(s.events[0].kind, Kind::NoteOn { velocity, .. } if velocity == 0.5));
        let tenth = schedule(
            &[CaseNote {
                key: 60,
                velocity: 0.9,
                on_s: 0.0,
                off_s: 1.0,
            }],
            &[],
            &[],
            48_000,
            48_000,
        );
        assert!(
            matches!(tenth.events[0].kind, Kind::NoteOn { velocity, .. } if velocity as f32 == 0.9f32)
        );
    }

    #[test]
    fn controls_go_over_as_a_host_plays_them_after_automation_and_before_notes() {
        let names = |n: &str| match n {
            "Macro 1" => Some(101),
            "Macro 3" => Some(103),
            _ => None,
        };
        let control = |time_s, source: &str, value| CaseControl {
            time_s,
            source: source.to_owned(),
            value,
        };
        let controls = controls_as_host_events(
            &[
                control(0.1, "macro3", 0.5),
                control(0.25, "modwheel", 1.0),
                control(0.25, "macro1", 0.3),
                control(0.5, "modwheel", 0.0),
            ],
            48_000,
            &names,
        )
        .unwrap();
        assert_eq!(controls[0].frame, 4_800);
        assert_eq!(
            controls[0].kind,
            Kind::Param {
                id: 103,
                value: 0.5
            }
        );
        assert_eq!(
            controls[1].kind,
            Kind::MidiCc {
                channel: 0,
                cc: 1,
                value: 127
            }
        );
        assert!(matches!(controls[3].kind, Kind::MidiCc { value: 0, .. }));
        let notes = [CaseNote {
            key: 60,
            velocity: 1.0,
            on_s: 0.25,
            off_s: 0.5,
        }];
        let s = schedule(&notes, &[(12_000, 7, 0.5)], &controls, 48_000, 48_000);
        let at_12000: Vec<&Kind> = s
            .events
            .iter()
            .filter(|e| e.frame == 12_000)
            .map(|e| &e.kind)
            .collect();
        assert!(
            matches!(at_12000[0], Kind::Param { id: 7, .. }),
            "automation"
        );
        assert!(
            matches!(at_12000[1], Kind::MidiCc { .. }),
            "controls, in order"
        );
        assert!(matches!(at_12000[2], Kind::Param { id: 101, .. }));
        assert!(matches!(at_12000[3], Kind::NoteOn { .. }), "then notes");
        // A wheel value MIDI cannot carry exactly, and an unknown source, skip the case.
        let err = controls_as_host_events(&[control(0.0, "modwheel", 0.5)], 48_000, &names);
        assert!(err.unwrap_err().contains("k/127"));
        assert!(controls_as_host_events(&[control(0.0, "macro9", 0.5)], 48_000, &names).is_err());
        assert!(
            controls_as_host_events(&[control(0.0, "macro2", 0.5)], 48_000, &names).is_err(),
            "no such parameter"
        );
        let exact = 64.0f32 / 127.0;
        assert!(
            controls_as_host_events(&[control(0.0, "modwheel", exact)], 48_000, &names).is_ok()
        );
    }

    #[test]
    fn the_hash_has_the_engine_s_framing() {
        // Independent of this crate: sha256 of 48000u32le ++ 2u16le ++ 4u64le ++ [1.0, -2.0, 0.5, 0.0] as f32 le bits,
        // computed with Python's hashlib.
        let samples = [1.0f32, -2.0, 0.5, 0.0];
        assert_eq!(
            engine_hash(48_000, 2, &samples),
            "3e12e01b72db298465928ea263069ff93427b1ccfe57f95057d24245c7e7aa94"
        );
    }

    #[test]
    fn an_expected_file_and_a_profile_are_read() {
        let e = parse_expected(
            "sample_rate = 48000\nframes = 96000\nhash = \"abc\"\n[platform_hash]\nx86_64-linux = \"summary-only\"\n[tolerance]\nrms_db = 0.01\n[summary]\nrms_db = [-1.0,\n -2.0]\n",
        )
        .unwrap();
        assert_eq!(
            (e.sample_rate, e.frames, e.hash.as_str()),
            (48_000, 96_000, "abc")
        );
        assert_eq!(e.platform_hash["x86_64-linux"], "summary-only");
        let p = parse_profile(
            "state_field = \"patch\"\nblocks = [64, 100]\ncases = [\"a\"]\n[automation]\na = \"Slot 1=0.5@0.1\"\n",
        )
        .unwrap();
        assert_eq!(p.blocks, Some(vec![64, 100]));
        assert_eq!(p.automation["a"], "Slot 1=0.5@0.1");
        assert!(parse_profile("blocks = [0]").is_err());
    }
}
