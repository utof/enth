//! **Owner: lane PRF** (2026-12-14). The enth instances in a REAPER project (`.rpp`) or FX chain (`.RfxChain`), and
//! a patch written into one of them with every other byte of the file left alone. Pure functions (the I/O is in
//! `cmd/rpp.rs`); the format notes are the ones the REAPER harness measured (`xtask/src/reaper/chunk.rs`,
//! `xtask/src/preset.rs`, docs/plugin.md "State").
//!
//! - A project is lines of blocks: `<TAG …` opens one, a line `>` closes it. An enth CLAP instance is
//!   `<CLAP "CLAPi: enth (enth)" dev.enth.synth "own name"` with its state as base64 lines in a `<STATE` block: the
//!   plugin's stream, a `u64` length then nice-plug's JSON. An enth VST3 instance is `<VST "VST3i: enth (enth)" …
//!   {55555EAD…} …` with base64 lines directly in its block: REAPER's header (magic `0xFEED5EEE`, the pin masks, then
//!   the component state's size, `1`, `0xFFFF`), the component state (a `u32` length, a `u32` 1, the JSON, 8 zero
//!   bytes), then the controller's state. REAPER starts each part on a new line and fills lines with 96 bytes (128
//!   characters), so every line decodes on its own.
//! - After an instance's block, in its chain: `<PARMENV …` blocks (automation envelopes on its parameters), `FXID
//!   {GUID}`, `WAK`. A `BYPASS bypassed offline …` line comes before it.
//! - A REAPER 7 FX container (`<CONTAINER …`) is one plugin of its chain and a chain of its own (F3 of the second
//!   review, 2026-12-15): the plugins inside it, with their `BYPASS`, `FXID` and `<PARMENV` lines, belong to it, and
//!   the lines after its closing `>` (its own `FXID` and envelopes) belong to the container, never to an instance. An
//!   instance inside one has [`Instance::container`]. This layout was not measured: no project REAPER saved with enth
//!   in a container is in the repository (`tests/data/hand-built-container-clap.md` says what is assumed), so the
//!   commands that write refuse such an instance.
//! - nice-plug's JSON is `{"version":…,"params":{…},"fields":{"enth":"…","patch":"…"}}`; `patch` is exactly
//!   `Patch::to_json()`, and the patch wins when the plugin loads (docs/session.md), so the host values in `params`
//!   can stay as they are. `enth` is the plugin's own state (`enth.plugin-state/1`, `enth-session`'s `state.rs`):
//!   [`Instance::midi`] is read from its `midi` object as the plugin reads it (A3 of the fourth review, lane FXE),
//!   and [`Instance::patch_unloaded`] from the flag a save writes while the stored patch did not load (lane FXA).
//!
//! **The fingerprint** of an instance (scheme 2, lane EXC, 2026-12-15) is `fp2:` and 16 lower-case hex digits: FNV-1a 64
//! (offset basis `0xcbf29ce484222325`, prime `0x100000001b3`) of the UTF-8 bytes of its `patch` field with the value of
//! every **host-driven** parameter replaced by `null` ([`host_normalised`]). A host parameter (0-7 the macros, 8-71
//! the slots) is host-driven when an active automation envelope drives it: REAPER puts the envelope's value at the
//! edit cursor into the instance, the plugin folds it into the patch when it saves, so that value says where the
//! cursor stood, not what the owner edited. For a macro the value is `macros[N].value`; for a slot, the value of the
//! parameter the slot points at (`slots["S"]`'s address: `voice.*`, `master.*`, or a module's `params`). The edit is
//! textual (each value's bytes, found by a small JSON scan, become `null`), so REAPER's Lua computes the same without
//! re-serialising a number (`scripts/reaper/enth_exchange.lua`). Every other byte counts: a knob with no envelope, a
//! route, a slot's assignment, a macro's name, a module added, a preset loaded. Scheme 1 (lane PRF) was `fnv1a64:` of
//! the whole text; its fingerprints are refused as another scheme ([`fingerprint_scheme`]), never compared.
//!
//! **Writing** ([`write_patch`]) replaces only the instance's state lines: inside the state JSON only the `patch`
//! string (the rest of the JSON byte for byte, but for a `patch_unloaded` flag in the `enth` string, which goes: lane
//! FXE), the length before it, and for VST3 the size in REAPER's header; the
//! controller's state, the indentation and the line endings stay. The new lines are 128 characters, as REAPER writes.
//! [`write_patch_with_range`] (lane BND, `enth rpp apply`) also sets the `enth` string's `midi.bend_range` to the
//! range the patch proposes (ADR-0009 B), the rest of that string byte for byte.

use std::fmt;

use enth_patch::model::{MACROS, SLOTS};

/// enth's permanent CLAP id (docs/naming.md).
pub const CLAP_ID: &str = "dev.enth.synth";
/// enth's permanent VST3 class id, as REAPER writes it in a `<VST` line (hex, no dashes).
pub const VST3_CLASS_HEX: &str = "55555EADAA77C9FAF878DDDDB0B9D9BD";
/// REAPER's magic in a VST3 state header (`u32` little-endian at byte 4).
const VST3_MAGIC: u32 = 0xFEED_5EEE;
/// Bytes per base64 line (128 characters), as REAPER writes them.
const LINE_BYTES: usize = 96;

/// A plugin format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Clap,
    Vst3,
}

impl Format {
    /// `CLAP` or `VST3`.
    pub fn name(self) -> &'static str {
        match self {
            Format::Clap => "CLAP",
            Format::Vst3 => "VST3",
        }
    }
}

/// One enth instance in a project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instance {
    /// Its format.
    pub format: Format,
    /// Which chain holds it: `track`, `take` (an item's take FX), `input` (record input FX), `master` or `chain` (an
    /// FX chain file).
    pub chain: &'static str,
    /// Its track's number from 1 (0: none, the master or an FX chain file).
    pub track_index: usize,
    /// Its track's name (empty when the track has none).
    pub track: String,
    /// Its place in its chain, from 0 (REAPER's FX index for a track chain); inside an FX container, its place in the
    /// innermost container.
    pub fx_index: usize,
    /// When it is inside REAPER 7 FX containers: the FX index of each container around it, outermost first (`[1]`:
    /// inside the container that is FX 1 of its chain). Empty when it is in none.
    pub container: Vec<usize>,
    /// Its own name, when the owner renamed it in REAPER (else empty).
    pub fx_name: String,
    /// Its `FXID` (`{…}`), when the file has one.
    pub fx_guid: Option<String>,
    /// Bypassed (`BYPASS 1 …`).
    pub bypassed: bool,
    /// Offline (`BYPASS 0 1 …`).
    pub offline: bool,
    /// The parameters its automation envelopes (`<PARMENV`) drive, as the file names them (`0:macro_1`, …).
    pub envelopes: Vec<String>,
    /// The host parameters (0-71) an active envelope drives, sorted: their values are left out of the fingerprint.
    pub driven: Vec<usize>,
    /// The `patch` field: the plugin's `Patch::to_json()`.
    pub patch: String,
    /// Its MIDI input settings (the `enth` field's `midi`): what a bend means and its MPE layout.
    pub midi: Midi,
    /// The `enth` field's `patch_unloaded` flag (lane FXA, review F2): the plugin that saved this state could not
    /// load the stored patch and played its init patch. `None` when the patch loaded (the flag is absent then).
    pub patch_unloaded: Option<Unloaded>,
    /// Where its state is in the file.
    span: Span,
    /// Where its block, `FXID` line and envelopes are in the file (lane ENV).
    tail: Tail,
}

/// An instance's MIDI input settings, from the `enth` field of its state (lane PB's `midi.bend_range`, lane MPE's
/// `midi.mpe`), read as the plugin reads them (`enth-session`'s `MidiState`): leniently (a `midi` object this cannot
/// read is the defaults), the range at most 96, the MPE layout normalised as MPE's configuration messages leave it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Midi {
    /// What a full MIDI bend means, in semitones (0 to 96; 2 when never set).
    pub bend_range: u8,
    /// MPE: the lower zone's member channels (0 to 15; 0 and `mpe_upper` 0: off).
    pub mpe_lower: u8,
    /// MPE: the upper zone's member channels (0 to 15).
    pub mpe_upper: u8,
}

impl Midi {
    /// The settings of an instance that never set any: ±2 semitones, MPE off.
    pub const DEFAULT: Midi = Midi {
        bend_range: 2,
        mpe_lower: 0,
        mpe_upper: 0,
    };

    /// The defaults (the plugin saves no `midi` object then).
    pub fn is_default(self) -> bool {
        self == Midi::DEFAULT
    }

    /// MPE is on (a zone has member channels).
    pub fn mpe(self) -> bool {
        self.mpe_lower > 0 || self.mpe_upper > 0
    }

    /// The `midi` object the plugin saves for these settings (`enth-session`'s `MidiState::stored`), compact, or
    /// `None` at the defaults (the plugin saves none then). Lane BND: what `enth rpp apply` writes when it adopts a
    /// patch's proposed bend range.
    pub fn state_json(self) -> Option<String> {
        if self.is_default() {
            return None;
        }
        let mpe = if self.mpe() {
            format!(
                r#","mpe":{{"lower":{},"upper":{}}}"#,
                self.mpe_lower, self.mpe_upper
            )
        } else {
            String::new()
        };
        Some(format!(r#"{{"bend_range":{}{mpe}}}"#, self.bend_range))
    }

    /// The settings the `enth` field's text holds.
    pub fn of_state(enth: &str) -> Midi {
        #[derive(serde::Deserialize)]
        #[serde(default)]
        struct Stored {
            bend_range: u8,
            mpe: Option<Zones>,
        }
        impl Default for Stored {
            fn default() -> Self {
                Stored {
                    bend_range: Midi::DEFAULT.bend_range,
                    mpe: None,
                }
            }
        }
        #[derive(Default, serde::Deserialize)]
        #[serde(default)]
        struct Zones {
            lower: u8,
            upper: u8,
        }
        let stored = serde_json::from_str::<serde_json::Value>(enth)
            .ok()
            .and_then(|v| v.get("midi").cloned())
            .filter(|m| !m.is_null())
            .and_then(|m| serde_json::from_value::<Stored>(m).ok())
            .unwrap_or_default();
        let zones = stored.mpe.unwrap_or_default();
        let upper = zones.upper.min(15);
        let mut lower = zones.lower.min(15);
        if lower + upper > 14 && upper > 0 {
            lower = 14u8.saturating_sub(upper);
        }
        Midi {
            bend_range: stored.bend_range.min(96),
            mpe_lower: lower,
            mpe_upper: upper,
        }
    }
}

/// The plugin's flag that the stored patch did not load (`enth-session`'s `PatchUnloaded`), as saved: why, and
/// which build could not read it. Mostly the init patch played instead; with the code `experimental_refused` (lane
/// FXC) a Recreate round or a lesson refused a patch and its own patch played: a plugin built since review 8 (F1,
/// 2026-12-20) saves that patch and names the refused text (`refused`), an older one saved the refused text instead
/// ([`Unloaded::played_this`]). Read leniently: a field this cannot read is empty (`kinds`: `None`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unloaded {
    /// The decode error's code (`unknown_kind`, `bad_json`, …).
    pub code: String,
    /// Why, in the plugin's words.
    pub error: String,
    /// What to do about it, in the plugin's words.
    pub hint: String,
    /// The engine version of the build that saved it.
    pub engine: String,
    /// How many module kinds that build knows.
    pub kinds: Option<usize>,
    /// With `experimental_refused`, from a plugin built since review 8: `fnv1a64:` of the text the round or the lesson
    /// refused.
    pub refused: Option<String>,
}

impl Unloaded {
    /// A host load refused while a Recreate round or a lesson was open in the instance (lane FXC's
    /// `experimental_refused`: the patch holds a hidden module kind): the round's or the lesson's own patch played,
    /// not the init patch.
    pub fn refused_in_round(&self) -> bool {
        self.code == "experimental_refused"
    }

    /// Whether the patch the state holds is the one that played (review 8, F1): a round's or a lesson's refusal saved
    /// by a plugin built since, which keeps the round's or the lesson's patch and names the refused text. Every other
    /// flag sits beside a patch that did not play (the init patch, or the round's own, played instead).
    pub fn played_this(&self) -> bool {
        self.refused_in_round() && self.refused.is_some()
    }

    /// The flag in the `enth` field's text, when it is there.
    pub fn of_state(enth: &str) -> Option<Unloaded> {
        let v: serde_json::Value = serde_json::from_str(enth).ok()?;
        let flag = v.get("patch_unloaded").filter(|f| !f.is_null())?;
        let text = |k: &str| {
            flag.get(k)
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned()
        };
        Some(Unloaded {
            code: text("code"),
            error: text("error"),
            hint: text("hint"),
            engine: text("engine"),
            kinds: flag
                .get("kinds")
                .and_then(serde_json::Value::as_u64)
                .and_then(|k| usize::try_from(k).ok()),
            refused: flag
                .get("refused")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
        })
    }
}

/// `text` (a JSON object) without its member `key`, the rest byte for byte; `None` when it has no such member.
fn without_member(text: &str, key: &str) -> Option<String> {
    let b = text.as_bytes();
    let (vs, ve) = Scan::new(b, 0).member(&[key]).ok()??;
    let ws = |c: u8| c.is_ascii_whitespace();
    // Back from the value: `:`, the key in quotes, then the `,` or `{` before it.
    let mut i = vs;
    while i > 0 && ws(b[i - 1]) {
        i -= 1;
    }
    i = i.checked_sub(1).filter(|&i| b[i] == b':')?;
    while i > 0 && ws(b[i - 1]) {
        i -= 1;
    }
    let quoted = format!("\"{key}\"");
    let key_start = i.checked_sub(quoted.len())?;
    if b[key_start..i] != *quoted.as_bytes() {
        return None;
    }
    let mut j = key_start;
    while j > 0 && ws(b[j - 1]) {
        j -= 1;
    }
    match b.get(j.checked_sub(1)?)? {
        // Not the first member: from its comma to the value's end.
        b',' => Some(format!("{}{}", &text[..j - 1], &text[ve..])),
        // The first: the member and the comma after it.
        b'{' => {
            let mut k = ve;
            while k < b.len() && ws(b[k]) {
                k += 1;
            }
            if b.get(k) == Some(&b',') {
                k += 1;
            }
            Some(format!("{}{}", &text[..key_start], &text[k..]))
        }
        _ => None,
    }
}

/// The lines (from 0) of an instance's block close, its `FXID` and its `<PARMENV` blocks (lane ENV, 2026-12-15:
/// `enth rpp automate` writes envelopes there).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Tail {
    /// The instance's own block's opening line (`<CLAP` / `<VST`).
    open: usize,
    /// The `>` that closes the instance's own block (`<CLAP` / `<VST`).
    close: usize,
    /// The `FXID {…}` line after it.
    fxid: Option<usize>,
    /// Each `<PARMENV` block's opening line and its closing `>`, in the order of [`Instance::envelopes`].
    envelopes: Vec<(usize, usize)>,
}

impl Instance {
    /// The fingerprint of its patch ([`fingerprint`] with its host-driven parameters).
    pub fn fingerprint(&self) -> String {
        fingerprint(&self.patch, &self.driven)
    }

    /// The fingerprint `patch` would have in this instance (its envelopes stay when a patch is written).
    pub fn fingerprint_of(&self, patch: &str) -> String {
        fingerprint(patch, &self.driven)
    }

    /// The lines (from 0) its state's base64 takes in the file, `[first, end)`.
    pub fn state_lines(&self) -> (usize, usize) {
        (self.span.first, self.span.end)
    }

    /// The line (from 0) that opens its block (`<CLAP …` or `<VST …`).
    pub fn block_open(&self) -> usize {
        self.tail.open
    }

    /// The line (from 0) of the `>` that closes its block (`<CLAP …` or `<VST …`).
    pub fn block_close(&self) -> usize {
        self.tail.close
    }

    /// The line (from 0) of its `FXID {…}`, when the file has one.
    pub fn fxid_line(&self) -> Option<usize> {
        self.tail.fxid
    }

    /// Each automation envelope's block: its `<PARMENV` line and its closing `>` (from 0), in the order of
    /// [`Instance::envelopes`].
    pub fn envelope_lines(&self) -> &[(usize, usize)] {
        &self.tail.envelopes
    }
}

/// Where an instance's state is: lines `[first, end)` are rewritten; for VST3 the first `header` of them are REAPER's
/// header and the lines from `end` to the block's close (the controller's state) are kept.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Span {
    first: usize,
    end: usize,
    /// VST3: the header's lines at the start of `[first, end)`, and its length in bytes.
    header: Option<(usize, usize)>,
}

/// The patch fingerprint's prefix, scheme 2.
pub const FP2: &str = "fp2:";
/// Scheme 1's prefix (lane PRF): FNV-1a 64 of the whole patch text. Still the performance fingerprint's.
pub const FNV1A64: &str = "fnv1a64:";
/// The host parameters: 8 macros, then 64 slots (`macro_1..8`, `slot_1..64`, REAPER's indices 0-71).
pub const HOST_PARAMS: usize = MACROS + SLOTS;

pub(crate) fn fnv1a64_of(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// FNV-1a 64 of `text`'s UTF-8 bytes: `fnv1a64:` and 16 lower-case hex digits (scheme 1's patch fingerprint, and
/// the performance fingerprint).
pub fn fnv1a64(text: &str) -> String {
    format!("{FNV1A64}{:016x}", fnv1a64_of(text.as_bytes()))
}

/// The patch fingerprint, scheme 2: `fp2:` and FNV-1a 64 of [`host_normalised`]`(patch, driven)`, 16 hex digits.
pub fn fingerprint(patch: &str, driven: &[usize]) -> String {
    format!(
        "{FP2}{:016x}",
        fnv1a64_of(host_normalised(patch, driven).as_bytes())
    )
}

/// The scheme a fingerprint is written in: 2 (`fp2:` and 16 hex digits), 1 (`fnv1a64:` and 16), or `None`.
pub fn fingerprint_scheme(text: &str) -> Option<u8> {
    let hex16 = |h: &str| h.len() == 16 && h.bytes().all(|b| b.is_ascii_hexdigit());
    if text.strip_prefix(FP2).is_some_and(hex16) {
        Some(2)
    } else if text.strip_prefix(FNV1A64).is_some_and(hex16) {
        Some(1)
    } else {
        None
    }
}

/// `patch` with the value of each host parameter in `driven` (0-71) replaced by `null`: the text the fingerprint is
/// taken over. A parameter whose value the text does not hold (an empty slot, an address no module has, text that is
/// not a patch) changes nothing.
pub fn host_normalised(patch: &str, driven: &[usize]) -> String {
    let b = patch.as_bytes();
    let mut spans: Vec<(usize, usize)> = driven
        .iter()
        .filter_map(|&p| host_value_span(b, p))
        .collect();
    spans.sort_unstable();
    spans.dedup();
    let mut out = String::with_capacity(patch.len());
    let mut at = 0;
    for (s, e) in spans {
        if s < at {
            continue;
        }
        out.push_str(&patch[at..s]);
        out.push_str("null");
        at = e;
    }
    out.push_str(&patch[at..]);
    out
}

/// What each host-driven parameter is in `patch`: `macro1`, `slot3 filter1.cutoff`, `slot5 (empty)`.
pub fn describe_driven(patch: &str, driven: &[usize]) -> Vec<String> {
    driven
        .iter()
        .filter(|&&p| p < HOST_PARAMS)
        .map(|&p| {
            if p < MACROS {
                format!("macro{}", p + 1)
            } else {
                let slot = p - MACROS + 1;
                match slot_address(patch.as_bytes(), slot) {
                    Some(a) => format!("slot{slot} {a}"),
                    None => format!("slot{slot} (empty)"),
                }
            }
        })
        .collect()
}

/// The host parameters (0-71) that [`describe_driven`]'s names stand for (`macro1` is 0, `slot3 filter1.cutoff` is
/// 10), sorted; a name of no host parameter is left out. For records that keep the names only (an audition's
/// `instance.host_driven`).
pub fn driven_from_names(names: &[String]) -> Vec<usize> {
    let mut out: Vec<usize> = names
        .iter()
        .filter_map(|n| {
            let head = n.split(' ').next().unwrap_or("");
            let num = |prefix: &str| {
                head.strip_prefix(prefix)
                    .filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
                    .and_then(|d| d.parse::<usize>().ok())
            };
            match (num("macro"), num("slot")) {
                (Some(m), _) if (1..=MACROS).contains(&m) => Some(m - 1),
                (_, Some(sl)) if (1..=SLOTS).contains(&sl) => Some(MACROS + sl - 1),
                _ => None,
            }
        })
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Slot `slot`'s address (from 1) in the patch text.
fn slot_address(b: &[u8], slot: usize) -> Option<String> {
    let (s, _) = Scan::new(b, 0).member(&["slots"]).ok()??;
    let key = slot.to_string();
    let (vs, ve) = Scan::new(b, s).member(&[key.as_str()]).ok()??;
    serde_json::from_slice(&b[vs..ve]).ok()
}

/// The byte range of host parameter `p`'s value in the patch text.
fn host_value_span(b: &[u8], p: usize) -> Option<(usize, usize)> {
    if p < MACROS {
        let (ms, _) = Scan::new(b, 0).member(&["macros"]).ok()??;
        let (es, _) = Scan::new(b, ms).element(p).ok()??;
        return Scan::new(b, es).member(&["value"]).ok()?;
    }
    if p >= HOST_PARAMS {
        return None;
    }
    let addr = slot_address(b, p - MACROS + 1)?;
    let (target, param) = addr.split_once('.')?;
    if matches!(target, "voice" | "master") {
        let (ts, _) = Scan::new(b, 0).member(&[target]).ok()??;
        return Scan::new(b, ts).member(&[param]).ok()?;
    }
    for section in ["generators", "voice_fx", "fx", "modulators"] {
        let Some((ss, _)) = Scan::new(b, 0).member(&[section]).ok().flatten() else {
            continue;
        };
        let mut modules = Scan::new(b, ss);
        if modules.enter_array().is_err() {
            continue;
        }
        // One pass over the array (RVB F4: reading element `k` from the array's start each time made the search
        // quadratic in its length). Each element read moves the cursor on, and a value that is not one ends the
        // search, so it ends whatever the text is (F14).
        while let Some((es, _)) = modules.next_element().ok().flatten() {
            let id = Scan::new(b, es)
                .member(&["id"])
                .ok()
                .flatten()
                .and_then(|(is, ie)| serde_json::from_slice::<String>(&b[is..ie]).ok());
            if id.as_deref() == Some(target) {
                let (ps, _) = Scan::new(b, es).member(&["params"]).ok()??;
                return Scan::new(b, ps).member(&[param]).ok()?;
            }
        }
    }
    None
}

/// The leading parameter index of a `<PARMENV` name (`0:macro_1` gives 0, `12` gives 12).
pub fn envelope_param(name: &str) -> Option<usize> {
    name.split(':').next()?.parse().ok()
}

/// Why a project cannot be read or written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RppError {
    /// The line (from 1), when there is one.
    pub line: Option<usize>,
    pub message: String,
}

impl fmt::Display for RppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(l) => write!(f, "line {l}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

fn err(line: usize, message: impl Into<String>) -> RppError {
    RppError {
        line: Some(line + 1),
        message: message.into(),
    }
}

/// REAPER's tokens on a project line: words, or strings in `"`, `'` or `` ` ``.
pub(crate) fn tokens(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = line.trim().chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        let mut token = String::new();
        if matches!(c, '"' | '\'' | '`') {
            chars.next();
            for d in chars.by_ref() {
                if d == c {
                    break;
                }
                token.push(d);
            }
        } else {
            while let Some(&d) = chars.peek() {
                if d.is_whitespace() {
                    break;
                }
                token.push(d);
                chars.next();
            }
        }
        out.push(token);
    }
    out
}

/// The file's lines with their endings.
pub(crate) fn lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

pub(crate) fn content(line: &str) -> &str {
    line.trim_end_matches(['\n', '\r'])
}

/// A chain of FX: which kind, and the instances and plugins in it so far.
struct Chain {
    /// The kind of the chain that holds it all: an FX container's chain takes its outer chain's.
    kind: &'static str,
    /// For an FX container's chain: the FX index of each container, outermost first (empty for a top-level chain).
    container: Vec<usize>,
    /// Plugins opened in it so far (any kind).
    plugins: usize,
    /// A `BYPASS` line waiting for the next plugin.
    bypass: (bool, bool),
    /// The instance (index into `found`) of the last plugin, when it is enth.
    last: Option<usize>,
}

/// An instance's automation envelopes: the `<PARMENV` line's name, whether it is active (`ACT` not 0), and the lines
/// of its block (opening, closing).
type Envelopes = Vec<(String, bool, (usize, usize))>;

/// What follows an instance's block in its chain: its `FXID` (the GUID and the line) and its envelopes.
#[derive(Default)]
struct Extra {
    guid: Option<String>,
    fxid_line: Option<usize>,
    envelopes: Envelopes,
}

enum Block {
    Track,
    Chain(Chain),
    /// An enth instance being read: the index it will take in `found`, and its base64 lines.
    Enth(usize, Vec<usize>),
    /// A CLAP instance's `<STATE`.
    State,
    /// An automation envelope (`<PARMENV`) of an instance: the instance (index into `extra`) and the envelope's.
    Env(usize, usize),
    /// Any other plugin, or any other block.
    Other,
}

/// A partly read instance.
struct Pending {
    format: Format,
    chain: &'static str,
    track_index: usize,
    track: String,
    fx_index: usize,
    container: Vec<usize>,
    fx_name: String,
    bypass: (bool, bool),
    /// For a CLAP instance: its `<STATE` lines.
    state_lines: Vec<usize>,
    /// Its block's opening line.
    open: usize,
}

pub(crate) const PLUGIN_TAGS: &[&str] = &[
    "VST",
    "CLAP",
    "JS",
    "AU",
    "DX",
    "LV2",
    "VIDEO_EFFECT",
    "CONTAINER",
];

/// Every enth instance in a project or FX chain, in file order.
pub fn instances(text: &str) -> Result<Vec<Instance>, RppError> {
    let ls = lines(text);
    let mut stack: Vec<Block> = Vec::new();
    // Tracks seen, and the name of the open one.
    let mut tracks = 0usize;
    let mut track_name = String::new();
    let mut in_track = false;
    let mut pending: Vec<Pending> = Vec::new();
    let mut found: Vec<Instance> = Vec::new();
    // Per instance: its FXID, and its envelopes (name, active, lines).
    let mut extra: Vec<Extra> = Vec::new();
    // An FX chain file has no `<FXCHAIN`: its lines are the chain.
    let chain_file = !text.trim_start().starts_with('<');
    let mut file_chain = Chain {
        kind: "chain",
        container: Vec::new(),
        plugins: 0,
        bypass: (false, false),
        last: None,
    };
    for (n, raw) in ls.iter().enumerate() {
        let line = content(raw).trim();
        if let Some(rest) = line.strip_prefix('<') {
            let words = tokens(rest);
            let head = words.first().map_or("", String::as_str);
            let chain_kind = match head {
                "FXCHAIN" => Some("track"),
                "TAKEFX" => Some("take"),
                "FXCHAIN_REC" => Some("input"),
                "MASTERFXLIST" => Some("master"),
                _ => None,
            };
            let block = if head == "TRACK" {
                tracks += 1;
                in_track = true;
                track_name.clear();
                Block::Track
            } else if let Some(kind) = chain_kind {
                Block::Chain(Chain {
                    kind,
                    container: Vec::new(),
                    plugins: 0,
                    bypass: (false, false),
                    last: None,
                })
            } else if head == "STATE" && matches!(stack.last(), Some(Block::Enth(..))) {
                Block::State
            } else if PLUGIN_TAGS.contains(&head) {
                // A plugin opens in the innermost chain.
                let chain = stack
                    .iter_mut()
                    .rev()
                    .find_map(|b| match b {
                        Block::Chain(c) => Some(c),
                        _ => None,
                    })
                    .or(if chain_file {
                        Some(&mut file_chain)
                    } else {
                        None
                    });
                let format = match head {
                    "CLAP" if words.get(2).is_some_and(|id| id == CLAP_ID) => Some(Format::Clap),
                    "VST"
                        if words
                            .iter()
                            .any(|w| w.to_ascii_uppercase().contains(VST3_CLASS_HEX)) =>
                    {
                        Some(Format::Vst3)
                    }
                    _ => None,
                };
                match chain {
                    // F3: a container is one plugin of its chain (its index, its `BYPASS`; its own `FXID` and
                    // envelopes after its `>` are nobody's, as `last` is none) and a chain of its own.
                    Some(chain) if head == "CONTAINER" => {
                        let fx_index = chain.plugins;
                        chain.plugins += 1;
                        chain.bypass = (false, false);
                        chain.last = None;
                        let mut container = chain.container.clone();
                        container.push(fx_index);
                        Block::Chain(Chain {
                            kind: chain.kind,
                            container,
                            plugins: 0,
                            bypass: (false, false),
                            last: None,
                        })
                    }
                    Some(chain) => {
                        let fx_index = chain.plugins;
                        chain.plugins += 1;
                        let bypass = std::mem::take(&mut chain.bypass);
                        chain.last = None;
                        match format {
                            Some(format) => {
                                let index = pending.len();
                                chain.last = Some(index);
                                pending.push(Pending {
                                    format,
                                    chain: chain.kind,
                                    track_index: if in_track { tracks } else { 0 },
                                    track: if in_track {
                                        track_name.clone()
                                    } else {
                                        String::new()
                                    },
                                    fx_index,
                                    container: chain.container.clone(),
                                    fx_name: words
                                        .get(if format == Format::Clap { 3 } else { 4 })
                                        .cloned()
                                        .unwrap_or_default(),
                                    bypass,
                                    state_lines: Vec::new(),
                                    open: n,
                                });
                                extra.push(Extra::default());
                                Block::Enth(index, Vec::new())
                            }
                            None => Block::Other,
                        }
                    }
                    None => Block::Other,
                }
            } else if head == "PARMENV" {
                match innermost_chain(&stack, chain_file.then_some(&file_chain))
                    .and_then(|c| c.last)
                {
                    Some(i) => {
                        extra[i].envelopes.push((
                            words.get(1).cloned().unwrap_or_default(),
                            true,
                            (n, n),
                        ));
                        Block::Env(i, extra[i].envelopes.len() - 1)
                    }
                    None => Block::Other,
                }
            } else {
                Block::Other
            };
            stack.push(block);
            continue;
        }
        if line == ">" {
            match stack.pop() {
                Some(Block::Track) => in_track = false,
                Some(Block::Enth(index, vst_lines)) => {
                    let p = &mut pending[index];
                    let state = if p.format == Format::Clap {
                        std::mem::take(&mut p.state_lines)
                    } else {
                        vst_lines
                    };
                    found.push(read_instance(&ls, p, &state, n)?);
                }
                Some(Block::Env(i, j)) => extra[i].envelopes[j].2.1 = n,
                Some(_) => {}
                None => return Err(err(n, "a `>` closes no block")),
            }
            continue;
        }
        let words = || tokens(line);
        match stack.last_mut() {
            Some(Block::Track) => {
                let w = words();
                if w.first().is_some_and(|w| w == "NAME") {
                    track_name = w.get(1).cloned().unwrap_or_default();
                }
            }
            Some(Block::Enth(_, vst_lines)) => {
                if !line.is_empty() {
                    vst_lines.push(n);
                }
            }
            Some(Block::Env(i, j)) => {
                // `ACT 0 …`: the envelope is off (REAPER does not play it).
                let w = words();
                if w.first().is_some_and(|w| w == "ACT") {
                    let (i, j) = (*i, *j);
                    extra[i].envelopes[j].1 = w.get(1).is_none_or(|v| v != "0");
                }
            }
            Some(Block::State) => {
                let len = stack.len();
                if let Some(Block::Enth(index, _)) = stack.get(len - 2)
                    && !line.is_empty()
                {
                    pending[*index].state_lines.push(n);
                }
            }
            _ => {
                let chain = match stack.last_mut() {
                    Some(Block::Chain(c)) => Some(c),
                    None if chain_file => Some(&mut file_chain),
                    _ => None,
                };
                if let Some(chain) = chain {
                    let w = words();
                    match w.first().map(String::as_str) {
                        Some("BYPASS") => {
                            chain.bypass = (
                                w.get(1).is_some_and(|v| v == "1"),
                                w.get(2).is_some_and(|v| v == "1"),
                            );
                        }
                        Some("FXID") => {
                            if let Some(i) = chain.last {
                                extra[i].guid = w.get(1).cloned();
                                extra[i].fxid_line = Some(n);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    if !stack.is_empty() {
        return Err(RppError {
            line: None,
            message: format!("the file ends with {} blocks still open", stack.len()),
        });
    }
    for (inst, x) in found.iter_mut().zip(extra) {
        inst.fx_guid = x.guid;
        let mut driven: Vec<usize> = x
            .envelopes
            .iter()
            .filter(|(_, active, _)| *active)
            .filter_map(|(name, _, _)| envelope_param(name))
            .filter(|&p| p < HOST_PARAMS)
            .collect();
        driven.sort_unstable();
        driven.dedup();
        inst.driven = driven;
        inst.tail.fxid = x.fxid_line;
        inst.tail.envelopes = x.envelopes.iter().map(|(_, _, l)| *l).collect();
        inst.envelopes = x.envelopes.into_iter().map(|(name, _, _)| name).collect();
    }
    Ok(found)
}

fn innermost_chain<'a>(stack: &'a [Block], file: Option<&'a Chain>) -> Option<&'a Chain> {
    stack
        .iter()
        .rev()
        .find_map(|b| match b {
            Block::Chain(c) => Some(c),
            _ => None,
        })
        .or(file)
}

/// Decodes one base64 line (REAPER's lines are whole groups).
fn b64_line(line: &str, n: usize) -> Result<Vec<u8>, RppError> {
    let t = content(line).trim();
    if !t.len().is_multiple_of(4) {
        return Err(err(n, "a state line that is not whole base64 groups"));
    }
    base64_decode(t).ok_or_else(|| err(n, "a state line that is not base64"))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// The instance's state: its stream decoded and where it is in the file.
fn read_instance(
    ls: &[&str],
    p: &Pending,
    state: &[usize],
    close: usize,
) -> Result<Instance, RppError> {
    let what = format!("an enth {} instance", p.format.name());
    let first = *state
        .first()
        .ok_or_else(|| err(close, format!("{what} with no state")))?;
    // The lines must be one run (nothing between them but the state).
    if state.windows(2).any(|w| w[1] != w[0] + 1) {
        return Err(err(
            first,
            format!("{what} whose state lines are not together"),
        ));
    }
    let (end, header) = match p.format {
        Format::Clap => (state[state.len() - 1] + 1, None),
        Format::Vst3 => {
            // The header, then the component state of the size it gives; the rest is the controller's.
            let mut bytes = Vec::new();
            let mut i = 0;
            let mut need = 16;
            while bytes.len() < need {
                let n = *state
                    .get(i)
                    .ok_or_else(|| err(first, format!("{what} whose state header is cut short")))?;
                bytes.extend(b64_line(ls[n], n)?);
                i += 1;
                if bytes.len() >= 16 && need == 16 {
                    if u32_at(&bytes, 4) != Some(VST3_MAGIC) {
                        return Err(err(first, format!("{what} with an unknown state header")));
                    }
                    let pins = u32_at(&bytes, 8).unwrap_or(0) as usize
                        + u32_at(&bytes, 12).unwrap_or(0) as usize;
                    need = 16 + 8 * pins + 12;
                }
            }
            if bytes.len() != need {
                return Err(err(
                    first,
                    format!("{what} with an unknown state header layout"),
                ));
            }
            let size = u32_at(&bytes, need - 12).unwrap_or(0) as usize;
            let header_lines = i;
            let mut got = 0;
            while got < size {
                let n = *state.get(i).ok_or_else(|| {
                    err(
                        first,
                        format!("{what} whose state is shorter than its header says"),
                    )
                })?;
                got += b64_line(ls[n], n)?.len();
                i += 1;
            }
            if got != size {
                return Err(err(
                    first,
                    format!("{what} whose state does not end on a line"),
                ));
            }
            (state[i - 1] + 1, Some((header_lines, need)))
        }
    };
    let span = Span { first, end, header };
    let stream = decode_lines(ls, &span)?;
    let (json, _) =
        locate_json(p.format, &stream).map_err(|m| err(first, format!("{what}: {m}")))?;
    let (s, e) = patch_span(json).map_err(|m| err(first, format!("{what}: {m}")))?;
    let patch: String = serde_json::from_slice(&json[s..e])
        .map_err(|e| err(first, format!("{what}: its patch field does not read: {e}")))?;
    // The plugin's own state (A3): absent or unreadable, it is the defaults, as the plugin takes it.
    let enth = enth_span(json)
        .ok()
        .flatten()
        .and_then(|(s, e)| serde_json::from_slice::<String>(&json[s..e]).ok())
        .unwrap_or_default();
    Ok(Instance {
        format: p.format,
        chain: p.chain,
        track_index: p.track_index,
        track: p.track.clone(),
        fx_index: p.fx_index,
        container: p.container.clone(),
        fx_name: p.fx_name.clone(),
        fx_guid: None,
        bypassed: p.bypass.0,
        offline: p.bypass.1,
        envelopes: Vec::new(),
        driven: Vec::new(),
        patch,
        midi: Midi::of_state(&enth),
        patch_unloaded: Unloaded::of_state(&enth),
        span,
        tail: Tail {
            open: p.open,
            close,
            ..Tail::default()
        },
    })
}

/// The plugin's stream of an instance (for VST3: the component state, without REAPER's header).
fn decode_lines(ls: &[&str], span: &Span) -> Result<Vec<u8>, RppError> {
    let skip = span.header.map_or(0, |(lines, _)| lines);
    let mut out = Vec::new();
    for (n, line) in ls.iter().enumerate().take(span.end).skip(span.first + skip) {
        out.extend(b64_line(line, n)?);
    }
    Ok(out)
}

/// Where nice-plug's JSON is in a plugin stream: `(json, prefix length)`. CLAP: a `u64` length, then the JSON; VST3:
/// a `u32` length and a `u32` 1, then the JSON. Whatever follows the JSON is kept as it is.
fn locate_json(format: Format, stream: &[u8]) -> Result<(&[u8], usize), String> {
    let (len, prefix): (usize, usize) = match format {
        Format::Clap => {
            let b: [u8; 8] = stream
                .get(..8)
                .and_then(|b| b.try_into().ok())
                .ok_or("its state is shorter than its length")?;
            (
                usize::try_from(u64::from_le_bytes(b)).unwrap_or(usize::MAX),
                8,
            )
        }
        Format::Vst3 => (
            u32_at(stream, 0).ok_or("its state is shorter than its length")? as usize,
            8,
        ),
    };
    let json = stream
        .get(prefix..prefix.saturating_add(len))
        .ok_or("its state is shorter than its length says")?;
    if !json.starts_with(b"{") {
        return Err("its state is not nice-plug's JSON".to_owned());
    }
    Ok((json, prefix))
}

/// The byte range of the `fields.enth` string (quotes included) in nice-plug's JSON, or `None` when it has none.
fn enth_span(json: &[u8]) -> Result<Option<(usize, usize)>, String> {
    let mut s = Scan { b: json, i: 0 };
    let (fs, _) = s.member(&["fields"])?.ok_or("its state has no `fields`")?;
    let mut inner = Scan { b: json, i: fs };
    Ok(inner
        .member(&["enth"])?
        .filter(|(es, _)| json.get(*es) == Some(&b'"')))
}

/// The byte range of the `fields.patch` string (quotes included) in nice-plug's JSON.
fn patch_span(json: &[u8]) -> Result<(usize, usize), String> {
    let mut s = Scan { b: json, i: 0 };
    let (fs, _) = s.member(&["fields"])?.ok_or("its state has no `fields`")?;
    let mut inner = Scan { b: json, i: fs };
    let (ps, pe) = inner
        .member(&["patch"])?
        .ok_or("its state has no `patch` field")?;
    if json.get(ps) != Some(&b'"') {
        return Err("its `patch` field is not a string".to_owned());
    }
    Ok((ps, pe))
}

/// A small JSON scanner: enough to find an object's member and skip values.
struct Scan<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Scan<'a> {
    fn new(b: &'a [u8], i: usize) -> Self {
        Scan { b, i }
    }

    /// In the array at the cursor, element `k` (from 0): its byte range.
    fn element(&mut self, k: usize) -> Result<Option<(usize, usize)>, String> {
        self.enter_array()?;
        for _ in 0..k {
            if self.next_element()?.is_none() {
                return Ok(None);
            }
        }
        self.next_element()
    }

    /// Steps into the array at the cursor, so that [`next_element`](Self::next_element) reads its elements in order.
    fn enter_array(&mut self) -> Result<(), String> {
        self.ws();
        if self.b.get(self.i) != Some(&b'[') {
            return Err("bad JSON: an array expected".to_owned());
        }
        self.i += 1;
        Ok(())
    }

    /// In an array entered with [`enter_array`](Self::enter_array), the next element's byte range (`None` at the
    /// array's end). The cursor stays after it, so reading a whole array is one pass (RVB F4).
    fn next_element(&mut self) -> Result<Option<(usize, usize)>, String> {
        loop {
            self.ws();
            match self.b.get(self.i) {
                Some(b']') | None => return Ok(None),
                Some(b',') => {
                    self.i += 1;
                    continue;
                }
                _ => {}
            }
            let span = self.value()?;
            // A stray `}` (a damaged patch) gives an empty value: an error, never an element (F14: the module
            // search took one at every `k` and never ended).
            if span.0 == span.1 {
                return Err("bad JSON: a value expected".to_owned());
            }
            return Ok(Some(span));
        }
    }

    fn ws(&mut self) {
        while self.b.get(self.i).is_some_and(u8::is_ascii_whitespace) {
            self.i += 1;
        }
    }

    fn string(&mut self) -> Result<(usize, usize), String> {
        let start = self.i;
        if self.b.get(self.i) != Some(&b'"') {
            return Err("bad JSON: a string expected".to_owned());
        }
        self.i += 1;
        loop {
            match self.b.get(self.i) {
                Some(b'\\') => self.i += 2,
                Some(b'"') => {
                    self.i += 1;
                    return Ok((start, self.i));
                }
                Some(_) => self.i += 1,
                None => return Err("bad JSON: an open string".to_owned()),
            }
        }
    }

    fn value(&mut self) -> Result<(usize, usize), String> {
        self.ws();
        let start = self.i;
        match self.b.get(self.i) {
            Some(b'"') => self.string(),
            Some(b'{' | b'[') => {
                let mut depth = 0usize;
                loop {
                    match self.b.get(self.i) {
                        Some(b'"') => {
                            self.string()?;
                            continue;
                        }
                        Some(b'{' | b'[') => depth += 1,
                        Some(b'}' | b']') => {
                            depth -= 1;
                            if depth == 0 {
                                self.i += 1;
                                return Ok((start, self.i));
                            }
                        }
                        Some(_) => {}
                        None => return Err("bad JSON: an open object".to_owned()),
                    }
                    self.i += 1;
                }
            }
            Some(_) => {
                while self
                    .b
                    .get(self.i)
                    .is_some_and(|c| !matches!(c, b',' | b'}' | b']') && !c.is_ascii_whitespace())
                {
                    self.i += 1;
                }
                Ok((start, self.i))
            }
            None => Err("bad JSON: a value expected".to_owned()),
        }
    }

    /// In the object at the cursor, the value of the member named `keys[0]`: its byte range.
    fn member(&mut self, keys: &[&str]) -> Result<Option<(usize, usize)>, String> {
        self.ws();
        if self.b.get(self.i) != Some(&b'{') {
            return Err("bad JSON: an object expected".to_owned());
        }
        self.i += 1;
        loop {
            self.ws();
            match self.b.get(self.i) {
                Some(b'}') => return Ok(None),
                Some(b',') => {
                    self.i += 1;
                    continue;
                }
                _ => {}
            }
            let (ks, ke) = self.string()?;
            let key: String =
                serde_json::from_slice(&self.b[ks..ke]).map_err(|e| format!("bad JSON: {e}"))?;
            self.ws();
            if self.b.get(self.i) != Some(&b':') {
                return Err("bad JSON: `:` expected".to_owned());
            }
            self.i += 1;
            let (vs, ve) = self.value()?;
            if keys.contains(&key.as_str()) {
                return Ok(Some((vs, ve)));
            }
        }
    }
}

/// `text` with `inst`'s patch replaced by `patch`, and nothing else changed (see the module docs). `inst` must come
/// from [`instances`] of this `text`.
pub fn write_patch(text: &str, inst: &Instance, patch: &str) -> Result<String, RppError> {
    write_state(text, inst, patch, None).map(|(out, _)| out)
}

/// [`write_patch`], and the instance's pitch-bend range set to `bend_range` when one is given (lane BND, ADR-0009 B:
/// `enth rpp apply` adopts the range the patch proposes, as the editor's preset load does): the `enth` string's
/// `midi` object becomes what the plugin saves for that range and the instance's MPE layout ([`with_bend_range`]).
/// Returns the text, and why the range was not written when it could not be (a state from a newer enth, or none).
pub fn write_patch_with_range(
    text: &str,
    inst: &Instance,
    patch: &str,
    bend_range: Option<u8>,
) -> Result<(String, Option<String>), RppError> {
    write_state(text, inst, patch, bend_range)
}

fn write_state(
    text: &str,
    inst: &Instance,
    patch: &str,
    bend_range: Option<u8>,
) -> Result<(String, Option<String>), RppError> {
    let ls = lines(text);
    let span = &inst.span;
    let at = |m: &str| err(span.first, m.to_owned());
    let stream = decode_lines(&ls, span)?;
    let (json, prefix) = locate_json(inst.format, &stream).map_err(|m| at(&m))?;
    let (s, e) = patch_span(json).map_err(|m| at(&m))?;
    let literal = serde_json::to_string(patch).map_err(|e| at(&e.to_string()))?;
    let mut edits = vec![(s, e, literal)];
    let mut refused = bend_range.map(|_| "its state has no `enth` field to hold it".to_owned());
    // The plugin's flag that the stored patch did not load (lane FXA) goes: the copy holds a patch the plugin loads
    // afresh, and a stale flag would tell a script reading the state that the new one failed too. The bend range
    // (lane BND) is set in the same string.
    if let Some((es, ee)) = enth_span(json).map_err(|m| at(&m))?
        && let Ok(enth) = serde_json::from_slice::<String>(&json[es..ee])
    {
        let mut new = without_member(&enth, "patch_unloaded");
        if let Some(range) = bend_range {
            refused = None;
            match with_bend_range(new.as_deref().unwrap_or(&enth), range) {
                Ok(Some(with)) => new = Some(with),
                Ok(None) => {}
                Err(why) => refused = Some(why),
            }
        }
        if let Some(new) = new {
            let literal = serde_json::to_string(&new).map_err(|e| at(&e.to_string()))?;
            edits.push((es, ee, literal));
        }
    }
    edits.sort_by_key(|(from, _, _)| *from);
    let mut new_json = Vec::with_capacity(json.len() + edits[0].2.len());
    let mut done = 0;
    for (from, to, literal) in &edits {
        new_json.extend_from_slice(&json[done..*from]);
        new_json.extend_from_slice(literal.as_bytes());
        done = *to;
    }
    new_json.extend_from_slice(&json[done..]);
    let rest = &stream[prefix + json.len()..];
    let mut new_stream = Vec::with_capacity(new_json.len() + rest.len() + 8);
    match inst.format {
        Format::Clap => new_stream.extend_from_slice(&(new_json.len() as u64).to_le_bytes()),
        Format::Vst3 => {
            let len =
                u32::try_from(new_json.len()).map_err(|_| at("the new state is too large"))?;
            new_stream.extend_from_slice(&len.to_le_bytes());
            new_stream.extend_from_slice(&stream[4..8]);
        }
    }
    new_stream.extend_from_slice(&new_json);
    new_stream.extend_from_slice(rest);
    // The new lines: REAPER's header (VST3, with the new size), then the stream; indentation and line ending as the
    // first state line has them.
    let first = ls[span.first];
    let indent = &first[..first.len() - first.trim_start().len()];
    let ending = &first[content(first).len()..];
    let mut out_lines: Vec<String> = Vec::new();
    if let Some((header_lines, header_len)) = span.header {
        let mut header = Vec::new();
        for (n, line) in ls
            .iter()
            .enumerate()
            .take(span.first + header_lines)
            .skip(span.first)
        {
            header.extend(b64_line(line, n)?);
        }
        let size = u32::try_from(new_stream.len()).map_err(|_| at("the new state is too large"))?;
        header[header_len - 12..header_len - 8].copy_from_slice(&size.to_le_bytes());
        out_lines.extend(encode_lines(&header, indent, ending));
    }
    out_lines.extend(encode_lines(&new_stream, indent, ending));
    let mut out = String::with_capacity(text.len() + new_stream.len() / 2);
    for l in &ls[..span.first] {
        out.push_str(l);
    }
    for l in &out_lines {
        out.push_str(l);
    }
    for l in &ls[span.end..] {
        out.push_str(l);
    }
    Ok((out, refused))
}

/// The `enth` string `enth` (the plugin's `enth.plugin-state/1`) with its pitch-bend range set to `range` (lane BND):
/// its `midi` object replaced by the one the plugin saves for that range and the MPE layout it holds
/// ([`Midi::state_json`]; none at the defaults), added at its end when it has none; every other byte kept. `Ok(None)`
/// when it already holds that range; an error, saying why, for a state this build does not write (not one, or a
/// newer version: the plugin would keep its text whole).
fn with_bend_range(enth: &str, range: u8) -> Result<Option<String>, String> {
    let v: serde_json::Value = serde_json::from_str(enth)
        .map_err(|e| format!("its `enth` state does not read as JSON ({e})"))?;
    match v.get("schema").and_then(serde_json::Value::as_str) {
        Some("enth.plugin-state/1") => {}
        Some(other) => {
            return Err(format!(
                "its `enth` state is {other}, which this build does not write (a newer enth saved it)"
            ));
        }
        None => return Err("its `enth` state has no schema".to_owned()),
    }
    let midi = Midi::of_state(enth);
    if midi.bend_range == range {
        return Ok(None);
    }
    let want = Midi {
        bend_range: range,
        ..midi
    };
    let b = enth.as_bytes();
    let found = Scan::new(b, 0).member(&["midi"])?;
    Ok(Some(match (found, want.state_json()) {
        (Some((vs, ve)), Some(obj)) => format!("{}{obj}{}", &enth[..vs], &enth[ve..]),
        (Some(_), None) => without_member(enth, "midi").ok_or("its `midi` member does not read")?,
        (None, Some(obj)) => {
            let close = enth.trim_end().len() - 1;
            if b.get(close) != Some(&b'}') {
                return Err("its `enth` state is not an object".to_owned());
            }
            let empty = enth[..close].trim_end().ends_with('{');
            format!(
                "{}{}\"midi\":{obj}{}",
                &enth[..close],
                if empty { "" } else { "," },
                &enth[close..]
            )
        }
        (None, None) => return Ok(None),
    }))
}

fn encode_lines(bytes: &[u8], indent: &str, ending: &str) -> Vec<String> {
    bytes
        .chunks(LINE_BYTES)
        .map(|c| format!("{indent}{}{ending}", base64_encode(c)))
        .collect()
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding.
pub fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for k in 0..4 {
            if k <= c.len() {
                out.push(B64[((n >> (18 - 6 * k)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Standard base64 with padding; `None` for anything else.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let t = text.as_bytes();
    if !t.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(t.len() / 4 * 3);
    for (gi, g) in t.chunks(4).enumerate() {
        let last = gi + 1 == t.len() / 4;
        let mut n = 0u32;
        let mut pad = 0;
        for (k, &c) in g.iter().enumerate() {
            let v = match c {
                b'A'..=b'Z' => c - b'A',
                b'a'..=b'z' => c - b'a' + 26,
                b'0'..=b'9' => c - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                b'=' if last && k >= 2 => {
                    pad += 1;
                    0
                }
                _ => return None,
            };
            if pad > 0 && c != b'=' {
                return None;
            }
            n = (n << 6) | u32::from(v);
        }
        let bytes = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        out.extend_from_slice(&bytes[..3 - pad]);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const STARTER: &str = include_str!("../../../xtask/src/preset/starter-clap-saved.rpp");

    #[test]
    fn the_hash_is_fnv1a_64() {
        // The published test vectors.
        assert_eq!(fnv1a64(""), "fnv1a64:cbf29ce484222325");
        assert_eq!(fnv1a64("a"), "fnv1a64:af63dc4c8601ec8c");
        assert_eq!(fnv1a64("foobar"), "fnv1a64:85944171f73967e8");
        // Scheme 2 with nothing driven is the same hash under its own prefix.
        assert_eq!(fingerprint("foobar", &[]), "fp2:85944171f73967e8");
        assert_eq!(fingerprint_scheme("fp2:85944171f73967e8"), Some(2));
        assert_eq!(fingerprint_scheme("fnv1a64:85944171f73967e8"), Some(1));
        assert_eq!(fingerprint_scheme("fp2:85944171f73967e"), None);
        assert_eq!(fingerprint_scheme("sha1:85944171f73967e8"), None);
    }

    /// A patch as the plugin saves it: two modules, a slot on a module, one on `voice`, one on nothing.
    const PATCH: &str = r#"{"schema":1,"engine":"0.4.0","meta":{"name":"x \"value\":1"},"voice":{"mode":"poly","glide":0.0,"amp_env":"env1"},"master":{"level":-3.5},"generators":[{"id":"osc1","kind":"osc","params":{"wave":"saw","level":100.0}}],"voice_fx":[{"id":"filter1","kind":"svf","params":{"cutoff":1000.0,"resonance":20.0}}],"fx":[],"modulators":[{"id":"env1","kind":"adsr","params":{"attack":2.0}}],"routes":[{"src":"macro1","dst":"filter1.cutoff","depth":50.0}],"macros":[{"value":0.25,"name":"Edge"},{"value":0.0},{"value":1.0},{"value":0.0},{"value":0.0},{"value":0.0},{"value":0.0},{"value":0.0}],"slots":{"1":"filter1.cutoff","2":"voice.glide","7":"master.level","9":"osc1.wave"}}"#;

    #[test]
    fn host_driven_values_become_null_and_nothing_else_moves() {
        // Macro 1 (index 0) and slot 1 (index 8, the cutoff).
        let n = host_normalised(PATCH, &[0, 8]);
        assert_eq!(
            n,
            PATCH
                .replacen(
                    r#"{"value":0.25,"name":"Edge"}"#,
                    r#"{"value":null,"name":"Edge"}"#,
                    1
                )
                .replacen(r#""cutoff":1000.0"#, r#""cutoff":null"#, 1)
        );
        // Macro 3; slot 2 (voice.glide), slot 7 (master.level), slot 9 (an enum, written as text).
        let n = host_normalised(PATCH, &[2, 9, 14, 16]);
        assert!(n.contains(r#"{"value":0.25,"name":"Edge"},{"value":0.0},{"value":null}"#));
        assert!(n.contains(r#""glide":null,"#) && n.contains(r#""master":{"level":null}"#));
        assert!(n.contains(r#""wave":null,"#));
        // An empty slot (3), a parameter past the 72 (REAPER's own wet, bypass, the VST3 CC parameters), and a
        // repeat change nothing more.
        assert_eq!(host_normalised(PATCH, &[10, 72, 90]), PATCH);
        assert_eq!(
            host_normalised(PATCH, &[0, 0]),
            host_normalised(PATCH, &[0])
        );
        // Not a patch: unchanged, never a panic.
        assert_eq!(host_normalised("not json", &[0, 8]), "not json");
        assert_eq!(
            host_normalised(r#"{"macros":[1,2"#, &[0, 1, 8]),
            r#"{"macros":[1,2"#
        );
    }

    #[test]
    fn the_fingerprint_follows_edits_and_not_the_cursor() {
        let fp = |p: &str| fingerprint(p, &[0, 8]);
        let base = fp(PATCH);
        // REAPER putting another value into the automated macro 1 and slot 1: the same fingerprint.
        let cursor = PATCH
            .replacen(r#""value":0.25"#, r#""value":0.875"#, 1)
            .replacen(r#""cutoff":1000.0"#, r#""cutoff":4321.5"#, 1);
        assert_eq!(fp(&cursor), base);
        assert_ne!(fnv1a64(&cursor), fnv1a64(PATCH), "scheme 1 saw the cursor");
        // Real edits: a knob with no envelope, a macro's name, a route, a slot's assignment.
        for edited in [
            PATCH.replacen(r#""resonance":20.0"#, r#""resonance":21.0"#, 1),
            PATCH.replacen(r#""name":"Edge""#, r#""name":"Bite""#, 1),
            PATCH.replacen(r#""depth":50.0"#, r#""depth":25.0"#, 1),
            PATCH.replacen(r#""1":"filter1.cutoff""#, r#""1":"filter1.resonance""#, 1),
            PATCH.replacen(
                r#"{"value":0.0},{"value":1.0}"#,
                r#"{"value":0.5},{"value":1.0}"#,
                1,
            ),
        ] {
            assert_ne!(fp(&edited), base, "{edited}");
        }
        // Adding or removing an envelope is an edit too (the value counts again).
        assert_ne!(fingerprint(PATCH, &[0]), base);
        assert_eq!(
            describe_driven(PATCH, &[0, 8, 10, 15]),
            [
                "macro1",
                "slot1 filter1.cutoff",
                "slot3 (empty)",
                "slot8 (empty)"
            ]
        );
    }

    #[test]
    fn driven_names_read_back() {
        let names = describe_driven(PATCH, &[0, 8, 10, 15, 71]);
        assert_eq!(driven_from_names(&names), [0, 8, 10, 15, 71]);
        let odd: Vec<String> = ["macro0", "macro9", "slot65", "slot", "cutoff", "macro2"]
            .map(str::to_owned)
            .to_vec();
        assert_eq!(driven_from_names(&odd), [1]);
    }

    /// The cases the Lua library must give too (the `patch-exchange` REAPER scenario checks it on them), written by
    /// an independent oracle.
    #[test]
    fn the_shared_vectors_hold() {
        let doc: serde_json::Value = serde_json::from_str(include_str!(
            "../../../xtask/reaper/fingerprint-vectors.json"
        ))
        .unwrap();
        let cases = doc["cases"].as_array().unwrap();
        assert_eq!(cases.len(), 6);
        for c in cases {
            let patch = c["patch"].as_str().unwrap();
            let driven: Vec<usize> = c["driven"]
                .as_array()
                .unwrap()
                .iter()
                .map(|d| usize::try_from(d.as_u64().unwrap()).unwrap())
                .collect();
            assert_eq!(
                host_normalised(patch, &driven),
                c["normalised"].as_str().unwrap(),
                "{}",
                c["what"]
            );
            assert_eq!(
                fingerprint(patch, &driven),
                c["fingerprint"].as_str().unwrap(),
                "{}",
                c["what"]
            );
        }
    }

    #[test]
    fn active_envelopes_name_the_driven_parameters() {
        let insts = instances(STARTER).unwrap();
        assert!(insts.iter().all(|i| i.driven.is_empty()));
        // Envelopes on macro 1 (active), slot 1 (index 8, inactive) and REAPER's wet (index 73): only macro 1 drives.
        let env = |name: &str, act: &str| {
            format!(
                "      <PARMENV {name} 0 1 0\r\n        EGUID {{11111111-2222-3333-4444-555555555555}}\r\n        ACT {act} -1\r\n        PT 0 0 0\r\n      >\r\n"
            )
        };
        let at = STARTER.find("      FXID ").unwrap();
        let text = format!(
            "{}{}{}{}{}",
            &STARTER[..at],
            env("0:macro_1", "1"),
            env("8:slot_1", "0"),
            env("73:wet", "1"),
            &STARTER[at..]
        );
        let insts = instances(&text).unwrap();
        assert_eq!(insts[0].envelopes, ["0:macro_1", "8:slot_1", "73:wet"]);
        assert_eq!(insts[0].driven, [0]);
        assert!(insts[1..].iter().all(|i| i.driven.is_empty()));
        assert_eq!(insts[0].fingerprint(), fingerprint(&insts[0].patch, &[0]));
    }

    /// F14 (review 2, 2026-12-15): a damaged patch whose module section holds a stray `}` made the module search
    /// loop for ever (`rpp list`, `export`, `apply` hung). Each call runs on a thread and fails after 5 s, so a
    /// regression fails here instead of hanging the suite.
    #[test]
    fn a_damaged_module_section_never_hangs() {
        let cases: [(&str, &[usize]); 4] = [
            (r#"{"slots":{"1":"osc1.level"},"generators":[}"#, &[8]),
            (
                r#"{"slots":{"1":"osc1.level"},"generators":[{"id":"x"},}"#,
                &[8],
            ),
            (r#"{"slots":{"1":"osc1.level"},"fx":[ } ]"#, &[8, 0]),
            (r#"{"macros":[}"#, &[3]),
        ];
        for (patch, driven) in cases {
            let handle = std::thread::spawn(move || host_normalised(patch, driven));
            let began = std::time::Instant::now();
            while !handle.is_finished() {
                assert!(
                    began.elapsed() < std::time::Duration::from_secs(5),
                    "host_normalised({patch}) did not return in 5 s"
                );
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            // Nothing found to leave out: the text as it is.
            assert_eq!(handle.join().unwrap(), patch);
        }
    }

    /// RVB F4 (2026-12-20): the module search read element `k` from the start of its array for each `k`, so a project
    /// whose patch held four arrays of 20,000 modules cost about 9e9 steps per driven slot before anything validated
    /// the patch (`rpp list`, `export`, `check`, `audition`). One pass now, and a module at the very end is still
    /// found. Run on a thread that fails after 5 s, as above, so a regression fails instead of stalling the suite.
    #[test]
    fn a_long_module_array_is_scanned_once() {
        let m = vec![r#"{"id":"a"}"#; 20_000].join(",");
        let found = format!(
            r#"{{"slots":{{"1":"zz.level"}},"generators":[{m}],"voice_fx":[{m}],"fx":[{m}],"modulators":[{m},{{"id":"zz","params":{{"level":3.0}}}}]}}"#
        );
        let missing = found.replacen(r#""1":"zz.level""#, r#""1":"zy.level""#, 1);
        let (f, g) = (found.clone(), missing.clone());
        let handle =
            std::thread::spawn(move || (host_normalised(&f, &[8]), host_normalised(&g, &[8])));
        let began = std::time::Instant::now();
        while !handle.is_finished() {
            assert!(
                began.elapsed() < std::time::Duration::from_secs(5),
                "host_normalised did not return in 5 s"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let (at_end, nowhere) = handle.join().unwrap();
        assert_eq!(
            at_end,
            found.replacen(r#""level":3.0"#, r#""level":null"#, 1)
        );
        assert_eq!(nowhere, missing);
    }

    #[test]
    fn base64_round_trips_and_refuses_junk() {
        for len in 0..40usize {
            let bytes: Vec<u8> = (0..len).map(|i| (i * 37 + 11) as u8).collect();
            assert_eq!(base64_decode(&base64_encode(&bytes)).unwrap(), bytes);
        }
        assert_eq!(base64_decode("AAAAAAAA").unwrap(), vec![0; 6]);
        assert!(base64_decode("A=AA").is_none());
        assert!(base64_decode("AAA").is_none());
        assert!(base64_decode("AA*A").is_none());
    }

    #[test]
    fn the_patch_member_is_found_past_strings_that_look_like_it() {
        let json = br#"{"version":"0.0.0","params":{"x":{"f32":0.5}},"fields":{"enth":"{\"patch\":\"no\"}","patch":"{\"a\":1}"}}"#;
        let (s, e) = patch_span(json).unwrap();
        let p: String = serde_json::from_slice(&json[s..e]).unwrap();
        assert_eq!(p, r#"{"a":1}"#);
        assert!(patch_span(br#"{"fields":{"enth":"x"}}"#).is_err());
        assert!(patch_span(br#"{"patch":"top level is not it"}"#).is_err());
    }

    /// The plugin's flag that the stored patch did not load is read, and a member is cut out with the rest kept.
    #[test]
    fn the_unloaded_flag_is_read_and_a_member_cut_out() {
        let flagged = r#"{"schema":"enth.plugin-state/1","ui":{"layout":"lanes"},"patch_unloaded":{"code":"unknown_kind","error":"modules[2].kind: unknown","hint":"a newer patch needs a newer enth","engine":"0.9.0","kinds":31}}"#;
        let u = Unloaded::of_state(flagged).unwrap();
        assert_eq!(
            (u.code.as_str(), u.engine.as_str(), u.kinds),
            ("unknown_kind", "0.9.0", Some(31))
        );
        assert_eq!(
            Unloaded::of_state(r#"{"schema":"enth.plugin-state/1"}"#),
            None
        );
        assert_eq!(Unloaded::of_state(r#"{"patch_unloaded":null}"#), None);
        assert_eq!(
            without_member(flagged, "patch_unloaded").as_deref(),
            Some(r#"{"schema":"enth.plugin-state/1","ui":{"layout":"lanes"}}"#)
        );
        assert_eq!(without_member(r#"{"a":1}"#, "patch_unloaded"), None);
        assert_eq!(
            without_member(r#"{ "x" : [1] , "y":2}"#, "x").as_deref(),
            Some(r#"{  "y":2}"#)
        );
        assert_eq!(
            without_member(r#"{"y":2, "x" : {"z":"}"}}"#, "x").as_deref(),
            Some(r#"{"y":2}"#)
        );
    }

    /// A3 (fourth review): the MIDI settings are read as the plugin reads them (`enth-session`'s `MidiState`).
    #[test]
    fn midi_settings_read_as_the_plugin_reads_them() {
        let m = |enth: &str| {
            let m = Midi::of_state(enth);
            (m.bend_range, m.mpe_lower, m.mpe_upper)
        };
        // No `midi` object, no state, or one this cannot read: the defaults.
        assert_eq!(m(r#"{"schema":"enth.plugin-state/1"}"#), (2, 0, 0));
        assert_eq!(m(""), (2, 0, 0));
        assert_eq!(m(r#"{"midi":{"bend_range":"twelve"}}"#), (2, 0, 0));
        assert_eq!(m(r#"{"midi":{"bend_range":300}}"#), (2, 0, 0));
        assert!(Midi::of_state(r#"{"midi":null}"#).is_default());
        // A range, at most 96; a missing range is 2.
        assert_eq!(m(r#"{"midi":{"bend_range":12}}"#), (12, 0, 0));
        assert_eq!(m(r#"{"midi":{"bend_range":200}}"#), (96, 0, 0));
        assert_eq!(m(r#"{"midi":{"mpe":{"lower":15}}}"#), (2, 15, 0));
        // Zones that overlap: the lower one shrinks, as MPE's configuration messages leave it.
        assert_eq!(m(r#"{"midi":{"mpe":{"lower":15,"upper":2}}}"#), (2, 12, 2));
        assert_eq!(m(r#"{"midi":{"mpe":{"lower":20,"upper":20}}}"#), (2, 0, 15));
        let on = Midi::of_state(r#"{"midi":{"mpe":{"lower":15,"upper":0}}}"#);
        assert!(on.mpe() && !on.is_default());
    }

    /// Lane BND (ADR-0009 B): `rpp apply` sets the range a patch proposes in the `enth` string as the plugin saves it
    /// (`enth-session`'s `MidiState::stored`; the strings are those its tests pin), the MPE layout and every other
    /// byte kept; a state this build does not write is left alone, with the reason.
    #[test]
    fn the_bend_range_is_written_as_the_plugin_saves_it() {
        const STATE: &str = r#"{"schema":"enth.plugin-state/1","monitor":{"fx_bypass":false},"ui":{"layout":"lanes","scale_percent":100,"advanced":false}}"#;
        let with = |midi: &str| format!("{},\"midi\":{midi}}}", &STATE[..STATE.len() - 1]);
        // No `midi` object (the defaults): one is added at the end.
        assert_eq!(
            with_bend_range(STATE, 48).unwrap().as_deref(),
            Some(with(r#"{"bend_range":48}"#).as_str())
        );
        // One there: replaced in place, MPE kept, what follows it kept.
        let mpe = with(r#"{"bend_range":2,"mpe":{"lower":15,"upper":0}}"#);
        assert_eq!(
            with_bend_range(&mpe, 12).unwrap().as_deref(),
            Some(with(r#"{"bend_range":12,"mpe":{"lower":15,"upper":0}}"#).as_str())
        );
        let followed = format!(
            "{},\"midi\":{{\"bend_range\":24}},\"preset\":{{\"last\":\"x\"}}}}",
            &STATE[..STATE.len() - 1]
        );
        assert_eq!(
            with_bend_range(&followed, 7).unwrap().unwrap(),
            followed.replace(r#"{"bend_range":24}"#, r#"{"bend_range":7}"#)
        );
        // Back to the defaults: the object goes, and the bytes are the plugin's default state.
        assert_eq!(
            with_bend_range(&with(r#"{"bend_range":12}"#), 2)
                .unwrap()
                .as_deref(),
            Some(STATE)
        );
        // The same range: nothing to write. A wider stored range reads as 96, as in the plugin.
        assert_eq!(with_bend_range(&with(r#"{"bend_range":12}"#), 12), Ok(None));
        assert_eq!(with_bend_range(STATE, 2), Ok(None));
        assert_eq!(
            with_bend_range(&with(r#"{"bend_range":120}"#), 96),
            Ok(None)
        );
        // `null`, or a `midi` this cannot read (the defaults to the plugin): replaced.
        assert_eq!(
            with_bend_range(&with("null"), 12).unwrap().as_deref(),
            Some(with(r#"{"bend_range":12}"#).as_str())
        );
        assert_eq!(
            Midi::of_state(
                &with_bend_range(&with(r#"{"bend_range":"x"}"#), 12)
                    .unwrap()
                    .unwrap()
            )
            .bend_range,
            12
        );
        // A state with only its schema takes one too.
        assert_eq!(
            with_bend_range(r#"{"schema":"enth.plugin-state/1"}"#, 5)
                .unwrap()
                .as_deref(),
            Some(r#"{"schema":"enth.plugin-state/1","midi":{"bend_range":5}}"#)
        );
        // A newer state, or none this reads: left alone, with the reason.
        assert!(
            with_bend_range(r#"{"schema":"enth.plugin-state/2"}"#, 12)
                .unwrap_err()
                .contains("enth.plugin-state/2")
        );
        assert!(with_bend_range(r#"{"monitor":{}}"#, 12).is_err());
        assert!(with_bend_range("not json", 12).is_err());
    }
}
