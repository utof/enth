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
//! - nice-plug's JSON is `{"version":…,"params":{…},"fields":{"enth":"…","patch":"…"}}`; `patch` is exactly
//!   `Patch::to_json()`, and the patch wins when the plugin loads (docs/session.md), so the host values in `params`
//!   can stay as they are.
//!
//! **The fingerprint** of an instance is FNV-1a 64 (offset basis `0xcbf29ce484222325`, prime `0x100000001b3`) of the
//! UTF-8 bytes of its `patch` field, written `fnv1a64:` and 16 lower-case hex digits: cheap to compute in REAPER's Lua
//! (`scripts/reaper/enth_exchange.lua` computes the same) and changed by any change to the patch the plugin saves,
//! host-parameter moves included (the plugin folds them into the patch when it saves).
//!
//! **Writing** ([`write_patch`]) replaces only the instance's state lines: inside the state JSON only the `patch`
//! string (the rest of the JSON byte for byte), the length before it, and for VST3 the size in REAPER's header; the
//! controller's state, the indentation and the line endings stay. The new lines are 128 characters, as REAPER writes.

use std::fmt;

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
    /// Its place in its chain, from 0 (REAPER's FX index for a track chain).
    pub fx_index: usize,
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
    /// The `patch` field: the plugin's `Patch::to_json()`.
    pub patch: String,
    /// Where its state is in the file.
    span: Span,
}

impl Instance {
    /// FNV-1a 64 of the `patch` field ([`fingerprint`]).
    pub fn fingerprint(&self) -> String {
        fingerprint(&self.patch)
    }

    /// The lines (from 0) its state's base64 takes in the file, `[first, end)`.
    pub fn state_lines(&self) -> (usize, usize) {
        (self.span.first, self.span.end)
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

/// FNV-1a 64 of `text`'s UTF-8 bytes: `fnv1a64:` and 16 lower-case hex digits.
pub fn fingerprint(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("fnv1a64:{h:016x}")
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
fn tokens(line: &str) -> Vec<String> {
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
fn lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

fn content(line: &str) -> &str {
    line.trim_end_matches(['\n', '\r'])
}

/// A chain of FX: which kind, and the instances and plugins in it so far.
struct Chain {
    kind: &'static str,
    /// Plugins opened in it so far (any kind).
    plugins: usize,
    /// A `BYPASS` line waiting for the next plugin.
    bypass: (bool, bool),
    /// The instance (index into `found`) of the last plugin, when it is enth.
    last: Option<usize>,
}

enum Block {
    Track,
    Chain(Chain),
    /// An enth instance being read: the index it will take in `found`, and its base64 lines.
    Enth(usize, Vec<usize>),
    /// A CLAP instance's `<STATE`.
    State,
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
    fx_name: String,
    bypass: (bool, bool),
    /// For a CLAP instance: its `<STATE` lines.
    state_lines: Vec<usize>,
}

const PLUGIN_TAGS: &[&str] = &[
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
    let mut extra: Vec<(Option<String>, Vec<String>)> = Vec::new();
    // An FX chain file has no `<FXCHAIN`: its lines are the chain.
    let chain_file = !text.trim_start().starts_with('<');
    let mut file_chain = Chain {
        kind: "chain",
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
                                    fx_name: words
                                        .get(if format == Format::Clap { 3 } else { 4 })
                                        .cloned()
                                        .unwrap_or_default(),
                                    bypass,
                                    state_lines: Vec::new(),
                                });
                                extra.push((None, Vec::new()));
                                Block::Enth(index, Vec::new())
                            }
                            None => Block::Other,
                        }
                    }
                    None => Block::Other,
                }
            } else if head == "PARMENV" {
                if let Some(i) =
                    innermost_chain(&stack, chain_file.then_some(&file_chain)).and_then(|c| c.last)
                {
                    extra[i].1.push(words.get(1).cloned().unwrap_or_default());
                }
                Block::Other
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
                                extra[i].0 = w.get(1).cloned();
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
    for (inst, (guid, envs)) in found.iter_mut().zip(extra) {
        inst.fx_guid = guid;
        inst.envelopes = envs;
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
    Ok(Instance {
        format: p.format,
        chain: p.chain,
        track_index: p.track_index,
        track: p.track.clone(),
        fx_index: p.fx_index,
        fx_name: p.fx_name.clone(),
        fx_guid: None,
        bypassed: p.bypass.0,
        offline: p.bypass.1,
        envelopes: Vec::new(),
        patch,
        span,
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

impl Scan<'_> {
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
    let ls = lines(text);
    let span = &inst.span;
    let at = |m: &str| err(span.first, m.to_owned());
    let stream = decode_lines(&ls, span)?;
    let (json, prefix) = locate_json(inst.format, &stream).map_err(|m| at(&m))?;
    let (s, e) = patch_span(json).map_err(|m| at(&m))?;
    let literal = serde_json::to_string(patch).map_err(|e| at(&e.to_string()))?;
    let mut new_json = Vec::with_capacity(json.len() + literal.len());
    new_json.extend_from_slice(&json[..s]);
    new_json.extend_from_slice(literal.as_bytes());
    new_json.extend_from_slice(&json[e..]);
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
    Ok(out)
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

    #[test]
    fn the_fingerprint_is_fnv1a_64() {
        // The published test vectors.
        assert_eq!(fingerprint(""), "fnv1a64:cbf29ce484222325");
        assert_eq!(fingerprint("a"), "fnv1a64:af63dc4c8601ec8c");
        assert_eq!(fingerprint("foobar"), "fnv1a64:85944171f73967e8");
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
}
