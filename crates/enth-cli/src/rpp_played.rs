//! **Owner: lane ENV** (2026-12-15). What a saved REAPER project plays an enth instance over a window, as one
//! fingerprint: its automation envelopes there, the MIDI that reaches it, the tempo. `enth rpp audition` records it
//! with its clips and `enth rpp check` computes it again from the project, so a moved envelope point or an edited
//! note makes the clips stale (`performance_changed`) without a new capture.
//!
//! **What counts** (a change to anything here changes the fingerprint; anything else does not):
//!
//! - every envelope of the instance (`<PARMENV`): its identifier, whether it is active, its range, how many automation
//!   items it holds, and the points that set its values in the window: the last one before it, those inside, the first
//!   one after (time, value, shape and the bezier tension, token 7 of REAPER's `PT` line, A2 of the fourth review; not
//!   whether a point is selected). An inactive envelope counts as such.
//! - the MIDI items that overlap the window on the instance's track and on every track that sends to it (`AUXRECV`):
//!   each item's position, length, loop, mute, take offset, play rate and take lines, and its MIDI sources' events
//!   (`E`/`X` lines and their `ENV` shapes, sysex blocks, the ticks per quarter note, the tempo lock); not selection,
//!   editor views, colours or GUIDs. A pooled source (`<SOURCE MIDIPOOL`, REAPER's ghost copies; A1 of the fourth
//!   review, lane FXE) counts with its pool's events, which REAPER writes into the pool's first source in the file
//!   only, wherever that lies. The sends themselves count by source, mute and MIDI flags; a source track by its
//!   mute.
//! - the project tempo (`TEMPO`) and the tempo envelope's points (time, tempo, shape, a time signature, the marker's
//!   flags and its tension; not its selection).
//! - (A4 of the fourth review, lane FXE) each automation item on the instance's envelopes: where it sits, its length,
//!   offset, rate, baseline, amplitude, loop and mute (not whether it is selected), and its pool's points; REAPER's
//!   parameter modulation (`<PROGRAMENV`) and MIDI learn (`PARMLEARN`) on the instance's parameters; and everything
//!   before the instance in its chain (a MIDI effect: its plugin, state, bypass, envelopes and modulation), not the
//!   lines that only place or show a window. A project with none of these hashes the text scheme 1 hashed.
//!
//! **What does not:** audio items, the instance's patch (its own fingerprint), the instance's own bypass and MIDI
//! settings (`enth rpp check` compares those itself), the effects and envelopes of other tracks (the FX of a track that
//! sends MIDI to the instance included), MIDI that reaches the instance by other routes (a folder, a hardware loop). A take-FX, input-FX or master-FX instance has no track MIDI here: only its envelopes and the tempo count.
//!
//! **Schemes** (review 8, F3, 2026-12-20). What counts has changed, and a record is checked against what it
//! fingerprinted, never against more ([`Scheme`]): scheme 1 is lane ENV's (`enth.rpp-audition/3` records), scheme 2
//! adds lane FXE's inputs (`/4` records), each written `fnv1a64:` and 16 hex digits, the record's version telling them
//! apart. From review 8 on the fingerprint names its scheme (scheme 3, `played3:` and the 16 hex digits: scheme 2
//! without the FX before's view lines), so the next change of what counts is a new scheme and a new name, and a build that does not know a record's scheme says so instead of
//! calling its clips stale (`enth rpp check`: `played` unchecked). Before, FXE's inputs (and its tempo point text,
//! `PT 2 100 1 0 1` read `PT 2 100 1` where ENV read `PT 2 100 1 0`) were compared with `/3` records that never had
//! them, so every clip of a project with a tempo change or a MIDI effect before the instance read stale.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::rpp::{self, Instance};
use crate::rpp_env;

/// What a `played` fingerprint hashes (review 8, F3; the [module docs](self)): one per change of what counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Scheme {
    /// Lane ENV's (2026-12-15; `enth.rpp-audition/3` records, `fnv1a64:`): the instance's envelopes (each point's
    /// time, value, shape and fourth token), the MIDI items of an unpooled source, the sends and mutes, the tempo
    /// (`TEMPO`, and the first five tokens of the tempo envelope's `ACT` and `PT` lines).
    Env,
    /// Lane FXE's (2026-12-19): scheme 1 and a point's bezier tension, pooled MIDI with its pool's events, the tempo
    /// points' flags and tension (their selection left out), automation items, parameter modulation, MIDI learn and
    /// the FX before the instance. `enth.rpp-audition/4` records before review 8 wrote it `fnv1a64:`.
    Fxe,
    /// Lane FX8's (review 8, 2026-12-20; `played3:`): scheme 2 without the lines of the FX before the instance that
    /// only show it, arm it or name it (`FX_VIEW_LINES`, a point's and an automation item's selection): selecting a
    /// point on a MIDI effect's envelope made every clip stale.
    Fx8,
}

impl Scheme {
    /// What `enth rpp audition` records now.
    pub const CURRENT: Scheme = Scheme::Fx8;

    /// The prefix that names it in a fingerprint (scheme 1 has none of its own: `fnv1a64:`).
    pub fn prefix(self) -> &'static str {
        match self {
            Scheme::Env => "fnv1a64:",
            Scheme::Fxe => "played2:",
            Scheme::Fx8 => "played3:",
        }
    }

    /// The scheme of a recorded fingerprint: by its name (`played2:`, `played3:`), else, for `fnv1a64:`, by the record's version
    /// (`schema`: `enth.rpp-audition/3` scheme 1, `/4` scheme 2). `None`: a name this build does not know (a newer
    /// enth's), or no fingerprint it can read.
    pub fn of_record(schema: &str, fingerprint: &str) -> Option<Scheme> {
        let hex = |rest: &str| rest.len() == 16 && rest.bytes().all(|b| b.is_ascii_hexdigit());
        if let Some(rest) = fingerprint.strip_prefix("fnv1a64:") {
            return match schema {
                _ if !hex(rest) => None,
                "enth.rpp-audition/3" => Some(Scheme::Env),
                "enth.rpp-audition/4" => Some(Scheme::Fxe),
                _ => None,
            };
        }
        // The named schemes (scheme 1 never had a name of its own).
        [Scheme::Fxe, Scheme::Fx8]
            .into_iter()
            .find(|s| fingerprint.strip_prefix(s.prefix()).is_some_and(hex))
    }
}

/// The fingerprint and what it covered.
#[derive(Clone, Debug, PartialEq)]
pub struct Played {
    /// The scheme's prefix ([`Scheme::prefix`]) and FNV-1a 64 of the canonical text below, 16 hex digits.
    pub fingerprint: String,
    /// The instance's envelopes counted, and their points.
    pub envelopes: usize,
    pub points: usize,
    /// The MIDI items counted, and the tracks they are on (from 1).
    pub items: usize,
    pub tracks: Vec<usize>,
}

/// A block's lines (from 0): its opening line and the `>` closing it.
#[derive(Clone, Copy, Debug)]
struct Block {
    open: usize,
    close: usize,
}

fn trimmed<'a>(ls: &[&'a str], n: usize) -> &'a str {
    rpp::content(ls[n]).trim()
}

/// The direct child blocks of `parent` (or of the whole text) whose opening line starts with `<TAG`.
fn children(ls: &[&str], parent: Option<Block>, tag: &str) -> Vec<Block> {
    let (start, end) = parent.map_or((0, ls.len()), |b| (b.open + 1, b.close));
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut open: Option<usize> = None;
    for n in start..end {
        let line = trimmed(ls, n);
        if line.starts_with('<') {
            if depth == 0
                && open.is_none()
                && line
                    .strip_prefix('<')
                    .and_then(|l| l.split_whitespace().next())
                    == Some(tag)
            {
                open = Some(n);
            }
            depth += 1;
        } else if line == ">" {
            depth = depth.saturating_sub(1);
            if depth == 0
                && let Some(o) = open.take()
            {
                out.push(Block { open: o, close: n });
            }
        }
    }
    out
}

/// The lines directly inside a block (not in its child blocks), with their numbers.
fn own_lines<'a>(ls: &[&'a str], b: Block) -> Vec<(usize, &'a str)> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    for n in b.open + 1..b.close {
        let line = trimmed(ls, n);
        if line.starts_with('<') {
            depth += 1;
        } else if line == ">" {
            depth = depth.saturating_sub(1);
        } else if depth == 0 {
            out.push((n, line));
        }
    }
    out
}

fn first_number(line: &str) -> Option<f64> {
    line.split_whitespace().nth(1).and_then(|x| x.parse().ok())
}

/// A MIDI event line with the selection mark taken off: `e`/`x` (selected) as `E`/`X`, a mute mark kept.
fn event_line(line: &str) -> Option<String> {
    let mut w = line.split_whitespace();
    let head = w.next()?;
    let mut chars = head.chars();
    let kind = chars.next()?.to_ascii_uppercase();
    if !matches!(kind, 'E' | 'X') || !chars.as_str().chars().all(|c| c == 'm') {
        return None;
    }
    let rest: Vec<&str> = w.collect();
    Some(format!("{kind}{} {}", chars.as_str(), rest.join(" ")))
}

/// A MIDI source's lines as they count: its events (`E`/`X` lines with their `ENV` shapes, and the bytes of sysex and
/// text event blocks), and its own settings (`HASDATA`: ticks per quarter note, `IGNTEMPO`, `CHASE_CC_TAKEOFFS`), each
/// part in file order, with the pool it reads (`POOLEDEVTS {GUID}`). `all` is both parts interleaved as the file has
/// them (an unpooled source's text, as every enth before lane FXE counted it).
struct SourceText {
    all: String,
    own: String,
    events: String,
    pool: Option<String>,
}

fn source_text(ls: &[&str], s: Block) -> SourceText {
    let mut t = SourceText {
        all: String::new(),
        own: String::new(),
        events: String::new(),
        pool: None,
    };
    let mut depth = 0usize;
    for n in s.open + 1..s.close {
        let line = trimmed(ls, n);
        let event = |t: &mut SourceText, text: &str| {
            for part in [&mut t.all, &mut t.events] {
                part.push_str(text);
                part.push('\n');
            }
        };
        if line.starts_with('<') {
            depth += 1;
            event(&mut t, line);
        } else if line == ">" {
            depth = depth.saturating_sub(1);
            event(&mut t, ">");
        } else if depth > 0 {
            // Inside a sysex or text event block: its bytes.
            event(&mut t, line);
        } else if let Some(e) = event_line(line) {
            event(&mut t, &e);
        } else {
            match line.split_whitespace().next() {
                Some("ENV") => event(&mut t, line),
                Some("HASDATA" | "IGNTEMPO" | "CHASE_CC_TAKEOFFS") => {
                    for part in [&mut t.all, &mut t.own] {
                        part.push_str(line);
                        part.push('\n');
                    }
                }
                Some("POOLEDEVTS") => {
                    t.pool = line.split_whitespace().nth(1).map(str::to_owned);
                }
                _ => {}
            }
        }
    }
    t
}

/// A source's type: `MIDI`, or `MIDIPOOL` (a pooled source: REAPER's ghost copies).
fn source_kind<'a>(ls: &[&'a str], s: Block) -> Option<&'a str> {
    trimmed(ls, s.open)
        .split_whitespace()
        .nth(1)
        .filter(|k| matches!(*k, "MIDI" | "MIDIPOOL"))
}

/// The events of every MIDI pool in the project, by its `POOLEDEVTS` GUID (A1 of the fourth review). REAPER writes a
/// pool's events into its first source in the file only; a later copy holds `POOLEDEVTS` and no event (two public
/// projects REAPER 6.36 and 7.30 saved, 2026-12-19), so a copy in the window reads its events from wherever the first
/// one lies, another track or outside the window included.
fn pools(ls: &[&str]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut n = 0;
    while n < ls.len() {
        let line = trimmed(ls, n);
        let pooled = line.strip_prefix('<').is_some_and(|l| {
            let mut w = l.split_whitespace();
            w.next() == Some("SOURCE") && w.next() == Some("MIDIPOOL")
        });
        if !pooled {
            n += 1;
            continue;
        }
        let close = block_close(ls, n);
        let t = source_text(ls, Block { open: n, close });
        if let Some(pool) = t.pool
            && !t.events.is_empty()
        {
            out.entry(pool).or_insert(t.events);
        }
        n = close + 1;
    }
    out
}

/// The `>` that closes the block opened at line `open` (the last line when none does).
fn block_close(ls: &[&str], open: usize) -> usize {
    let mut depth = 0usize;
    for n in open..ls.len() {
        let line = trimmed(ls, n);
        if line.starts_with('<') {
            depth += 1;
        } else if line == ">" {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return n;
            }
        }
    }
    ls.len().saturating_sub(1)
}

/// What counts of one MIDI item, or None for an item with no MIDI source or outside `[from, to]`. A pooled source
/// (`<SOURCE MIDIPOOL`) counts its own settings and its pool's events (`pools`).
fn item(
    ls: &[&str],
    b: Block,
    from: f64,
    to: f64,
    pools: &BTreeMap<String, String>,
    scheme: Scheme,
) -> Option<String> {
    let mut out = String::new();
    let (mut pos, mut len) = (0.0, 0.0);
    for (_, line) in own_lines(ls, b) {
        let key = line.split_whitespace().next().unwrap_or("");
        match key {
            "POSITION" => pos = first_number(line).unwrap_or(0.0),
            "LENGTH" => len = first_number(line).unwrap_or(0.0),
            _ => {}
        }
        if matches!(
            key,
            "POSITION" | "LENGTH" | "LOOP" | "MUTE" | "SOFFS" | "PLAYRATE" | "TAKE"
        ) {
            out.push_str(line);
            out.push('\n');
        }
    }
    if pos >= to || pos + len <= from {
        return None;
    }
    // Scheme 1 read unpooled sources only.
    let sources: Vec<(Block, &str)> = children(ls, Some(b), "SOURCE")
        .into_iter()
        .filter_map(|s| source_kind(ls, s).map(|k| (s, k)))
        .filter(|(_, k)| scheme >= Scheme::Fxe || *k == "MIDI")
        .collect();
    if sources.is_empty() {
        return None;
    }
    for (s, kind) in sources {
        let t = source_text(ls, s);
        if kind == "MIDI" {
            out.push_str("<SOURCE MIDI\n");
            out.push_str(&t.all);
        } else {
            out.push_str("<SOURCE MIDIPOOL\n");
            out.push_str(&t.own);
            let pool = t.pool.as_deref().unwrap_or("");
            let _ = writeln!(out, "pool {pool}");
            match t.pool.as_ref().and_then(|g| pools.get(g)) {
                Some(events) => out.push_str(events),
                // No source of the pool holds its events (a damaged file): this copy's own, if any.
                None => out.push_str(&t.events),
            }
        }
        out.push_str(">\n");
    }
    Some(out)
}

/// The points of an envelope that set its values over `[from, to]`, by their indices in `pts`: the last before, those
/// inside, the first after.
fn window_points(pts: &[rpp_env::Pt], from: f64, to: f64) -> std::ops::Range<usize> {
    let first = pts.iter().rposition(|p| p.t < from).unwrap_or(0);
    let last = pts
        .iter()
        .position(|p| p.t > to)
        .unwrap_or(pts.len().saturating_sub(1));
    if pts.is_empty() {
        return 0..0;
    }
    first..last.max(first) + 1
}

/// The automation item pools of the project (`<POOLEDENV` blocks), by their `ID`: what counts of each (its source
/// length, LFO and points; not its name).
fn automation_pools(ls: &[&str], root: Option<Block>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for b in children(ls, root, "POOLEDENV") {
        let mut id = None;
        let mut text = String::new();
        for (_, line) in own_lines(ls, b) {
            match line.split_whitespace().next() {
                Some("ID") => id = line.split_whitespace().nth(1).map(str::to_owned),
                Some("NAME") => {}
                _ => {
                    text.push_str(line);
                    text.push('\n');
                }
            }
        }
        if let Some(id) = id {
            out.entry(id).or_insert(text);
        }
    }
    out
}

/// An envelope's automation items (`POOLEDENVINST pool position length offset rate selected baseline amplitude loop
/// …`, the `ReaTeam/Doc` state chunk notes): every field but `selected`, then the pool's points.
fn automation_items(
    canon: &mut String,
    ls: &[&str],
    e: &rpp_env::Envelope,
    pools: &BTreeMap<String, String>,
) {
    for (_, line) in own_lines(
        ls,
        Block {
            open: e.open,
            close: e.close,
        },
    ) {
        let w: Vec<&str> = line.split_whitespace().collect();
        if w.first() != Some(&"POOLEDENVINST") {
            continue;
        }
        let kept: Vec<&str> = w
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != 6)
            .map(|(_, x)| *x)
            .collect();
        let _ = writeln!(canon, "{}", kept.join(" "));
        let pool = w.get(1).copied().unwrap_or("");
        let _ = writeln!(canon, "pool {pool}");
        if let Some(text) = pools.get(pool) {
            canon.push_str(text);
        }
    }
}

/// Lines of a plugin's chain that only place or show it: never part of what plays.
const VIEW_LINES: &[&str] = &[
    "WNDRECT", "SHOW", "LASTSEL", "DOCKED", "FLOAT", "FLOATPOS", "FXID", "WAK", "PARM_TCP",
    "MODWND",
];

fn view_line(line: &str) -> bool {
    line.split_whitespace()
        .next()
        .is_some_and(|k| VIEW_LINES.contains(&k))
}

/// The lines of `[from, to)` that count, blocks included, view lines (`VIEW_LINES`) left out; `None` when none do.
fn counted(ls: &[&str], from: usize, to: usize) -> Option<String> {
    let mut out = String::new();
    for n in from..to {
        let line = trimmed(ls, n);
        if !line.is_empty() && !view_line(line) {
            out.push_str(line);
            out.push('\n');
        }
    }
    (!out.is_empty()).then_some(out)
}

/// The lines of an FX before the instance and of its envelopes that only show it, arm it, identify it or name it
/// (review 8's sub-review; left out from scheme 3 on): the preset's name, an envelope's identifier, visibility, lane
/// height, arming and default shape for new points.
const FX_VIEW_LINES: &[&str] = &[
    "PRESETNAME",
    "EGUID",
    "VIS",
    "LANEHEIGHT",
    "ARM",
    "DEFSHAPE",
];

/// [`counted`] for the FX before the instance in scheme 3: [`FX_VIEW_LINES`] left out too, an envelope point as the
/// instance's own count (time, value, shape, the fourth token, a bezier tension; not its selection), an automation
/// item without its selection (as [`automation_items`]).
fn counted_before(ls: &[&str], from: usize, to: usize) -> Option<String> {
    let mut out = String::new();
    for n in from..to {
        let line = trimmed(ls, n);
        let w: Vec<&str> = line.split_whitespace().collect();
        let Some(&key) = w.first() else { continue };
        if VIEW_LINES.contains(&key) || FX_VIEW_LINES.contains(&key) {
            continue;
        }
        match key {
            "PT" if w.len() >= 3 => {
                let _ = write!(
                    out,
                    "PT {} {} {} {}",
                    w[1],
                    w[2],
                    w.get(3).unwrap_or(&"0"),
                    w.get(4).unwrap_or(&"0")
                );
                if let Some(tension) = nonzero(w.get(7)) {
                    let _ = write!(out, " {tension}");
                }
            }
            "POOLEDENVINST" => {
                let kept: Vec<&str> = w
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != 6)
                    .map(|(_, x)| *x)
                    .collect();
                out.push_str(&kept.join(" "));
            }
            _ => out.push_str(line),
        }
        out.push('\n');
    }
    (!out.is_empty()).then_some(out)
}

/// REAPER's parameter modulation (`<PROGRAMENV` blocks: baseline, LFO, audio control, links) and MIDI learn
/// (`PARMLEARN`) on the instance's parameters: they sit in its chain after its block, up to the next plugin.
fn modulation(canon: &mut String, ls: &[&str], inst: &Instance) {
    let mut depth = 0usize;
    let mut open: Option<usize> = None;
    let mut out = String::new();
    for n in inst.block_close() + 1..ls.len() {
        let line = trimmed(ls, n);
        if let Some(rest) = line.strip_prefix('<') {
            let tag = rest.split_whitespace().next().unwrap_or("");
            if depth == 0 && rpp::PLUGIN_TAGS.contains(&tag) {
                break;
            }
            if depth == 0 && tag == "PROGRAMENV" {
                open = Some(n);
            }
            depth += 1;
        } else if line == ">" {
            if depth == 0 {
                // The chain closes.
                break;
            }
            depth -= 1;
            if depth == 0
                && let Some(o) = open.take()
            {
                out.push_str(&counted(ls, o, n + 1).unwrap_or_default());
            }
        } else if depth == 0 {
            match line.split_whitespace().next() {
                Some("BYPASS") => break,
                Some("PARMLEARN") => {
                    out.push_str(line);
                    out.push('\n');
                }
                _ => {}
            }
        }
    }
    if !out.is_empty() {
        canon.push_str("modulation\n");
        canon.push_str(&out);
    }
}

/// Everything before the instance in its chain (A4 of the fourth review): a MIDI effect there (an arpeggiator, a
/// transposer, a filter) changes what reaches it. Each plugin's line, state, `BYPASS`, envelopes and modulation count;
/// view lines (`VIEW_LINES`) and the instance's own `BYPASS` (`instance_changed` compares it) do not.
fn fx_before(canon: &mut String, ls: &[&str], inst: &Instance, scheme: Scheme) {
    let open = inst.block_open();
    // The chain's opening line: the innermost block around the instance's.
    let mut depth = 0usize;
    let mut chain = None;
    for n in (0..open).rev() {
        let line = trimmed(ls, n);
        if line == ">" {
            depth += 1;
        } else if line.starts_with('<') {
            if depth == 0 {
                chain = Some(n);
                break;
            }
            depth -= 1;
        }
    }
    let Some(chain) = chain else { return };
    // The instance's own `BYPASS`, the last line at the chain's depth before its block.
    let mut end = open;
    if open > 0 && trimmed(ls, open - 1).starts_with("BYPASS") {
        end = open - 1;
    }
    let text = if scheme >= Scheme::Fx8 {
        counted_before(ls, chain + 1, end)
    } else {
        counted(ls, chain + 1, end)
    };
    if let Some(text) = text {
        canon.push_str("fx before\n");
        canon.push_str(&text);
    }
}

/// A point token that is a number other than 0 (`None`: absent, 0, or not a number).
fn nonzero<'a>(token: Option<&&'a str>) -> Option<&'a str> {
    token
        .copied()
        .filter(|x| x.parse::<f64>().is_ok_and(|v| v != 0.0))
}

/// A tempo envelope point as it counts (A2 of the fourth review). REAPER's line is `PT time bpm shape [sig selected
/// flags tension …]` (SWS's `BR_EnvelopePoint::ReadLine`; the `ReaTeam/Doc` state chunk notes): the time signature counts when
/// one is set, the flags (set tempo, partial measure, metronome) and the bezier tension when not 0; whether the point
/// is selected does not (REAPER writes a selected point's `0 1` after its shape). A point with none of them counts as
/// its first four tokens. (Scheme 2's text: scheme 1 kept the first five tokens verbatim, [`Scheme::Env`].)
fn tempo_point(line: &str) -> String {
    let w: Vec<&str> = line.split_whitespace().collect();
    let mut out = w[..w.len().min(4)].join(" ");
    if let Some(sig) = w.get(4).filter(|s| **s != "0") {
        let _ = write!(out, " {sig}");
    }
    if let Some(flags) = w.get(6).filter(|s| **s != "0") {
        let _ = write!(out, " flags {flags}");
    }
    if let Some(tension) = nonzero(w.get(7)) {
        let _ = write!(out, " tension {tension}");
    }
    out
}

/// What `text` (the project [`rpp::instances`] read `inst` from) plays `inst` over `[from, to]` (project seconds), as
/// `enth rpp audition` records it now ([`Scheme::CURRENT`]).
pub fn played(text: &str, inst: &Instance, from: f64, to: f64) -> Played {
    played_in(text, inst, from, to, Scheme::CURRENT)
}

/// [`played`] again for a record that holds `recorded` (its `played.fingerprint`) and has the version `schema`: in
/// the record's own scheme, spelled as the record spells it, so the two compare. `None` when this build does not know
/// the record's scheme ([`Scheme::of_record`]).
pub fn played_as_recorded(
    text: &str,
    inst: &Instance,
    from: f64,
    to: f64,
    schema: &str,
    recorded: &str,
) -> Option<Played> {
    let scheme = Scheme::of_record(schema, recorded)?;
    let mut p = played_in(text, inst, from, to, scheme);
    if let (Some(hex), true) = (
        p.fingerprint.strip_prefix(scheme.prefix()),
        recorded.starts_with("fnv1a64:"),
    ) {
        p.fingerprint = format!("fnv1a64:{hex}");
    }
    Some(p)
}

/// [`played`] in `scheme`.
pub fn played_in(text: &str, inst: &Instance, from: f64, to: f64, scheme: Scheme) -> Played {
    let new = scheme >= Scheme::Fxe;
    let ls = rpp::lines(text);
    let mut canon = String::new();
    let mut points = 0;

    // The instance's envelopes: the PT tokens (time, value, shape, sig; tension) of the points that matter.
    let envs = rpp_env::envelopes(text, inst);
    let root = children(&ls, None, "REAPER_PROJECT").first().copied();
    let ai_pools = if new {
        automation_pools(&ls, root)
    } else {
        BTreeMap::new()
    };
    for e in &envs {
        if !e.active {
            let _ = writeln!(canon, "env {} inactive", e.ident);
            continue;
        }
        let _ = writeln!(
            canon,
            "env {} {} {} items {}",
            e.ident, e.min, e.max, e.automation_items
        );
        let keep = window_points(&e.pts(), from, to);
        for (i, (n, _)) in e.points.iter().enumerate() {
            if keep.contains(&i) {
                let w: Vec<&str> = trimmed(&ls, *n).split_whitespace().skip(1).collect();
                let _ = write!(
                    canon,
                    "PT {} {} {} {}",
                    w[0],
                    w[1],
                    w.get(2).unwrap_or(&"0"),
                    w.get(3).unwrap_or(&"0")
                );
                // A2 (fourth review): the bezier tension, when there is one.
                if let Some(tension) = nonzero(w.get(6)).filter(|_| new) {
                    let _ = write!(canon, " {tension}");
                }
                canon.push('\n');
                points += 1;
            }
        }
        // A4 (fourth review): where each automation item sits and plays, and what its pool holds.
        if new && e.automation_items > 0 {
            automation_items(&mut canon, &ls, e, &ai_pools);
        }
    }
    // A4: REAPER's parameter modulation and MIDI learn on the instance's parameters, and the FX before it.
    if new {
        modulation(&mut canon, &ls, inst);
        fx_before(&mut canon, &ls, inst, scheme);
    }

    // The tempo.
    if let Some(r) = root {
        for (_, line) in own_lines(&ls, r) {
            if line.starts_with("TEMPO ") {
                canon.push_str(line);
                canon.push('\n');
            }
        }
        for t in children(&ls, Some(r), "TEMPOENVEX") {
            for (_, line) in own_lines(&ls, t) {
                // Scheme 1 kept the first five tokens of a point too (its selection among them when it has no time
                // signature: `PT 2 100 1 0 1` read `PT 2 100 1 0`).
                if line.starts_with("ACT ") || (!new && line.starts_with("PT ")) {
                    let w: Vec<&str> = line.split_whitespace().take(5).collect();
                    canon.push_str(&w.join(" "));
                    canon.push('\n');
                } else if line.starts_with("PT ") {
                    canon.push_str(&tempo_point(line));
                    canon.push('\n');
                }
            }
        }
    }

    // The MIDI: the instance's track and the tracks that send to it.
    let mut items = 0;
    let mut tracks = Vec::new();
    let all = root
        .map(|r| children(&ls, Some(r), "TRACK"))
        .unwrap_or_default();
    if inst.chain == "track"
        && let Some(own) = inst.track_index.checked_sub(1).and_then(|i| all.get(i))
    {
        let pools = if new { pools(&ls) } else { BTreeMap::new() };
        let mut feed = vec![inst.track_index];
        for (_, line) in own_lines(&ls, *own) {
            if line.starts_with("AUXRECV ") {
                let w: Vec<&str> = line.split_whitespace().collect();
                let _ = writeln!(
                    canon,
                    "send {} mute {} midi {}",
                    w.get(1).unwrap_or(&""),
                    w.get(5).unwrap_or(&""),
                    w.get(11).unwrap_or(&"")
                );
                if let Some(src) = w.get(1).and_then(|x| x.parse::<usize>().ok()) {
                    feed.push(src + 1);
                }
            }
        }
        feed.sort_unstable();
        feed.dedup();
        for t in feed {
            let Some(b) = all.get(t - 1) else { continue };
            tracks.push(t);
            let _ = writeln!(canon, "track {t}");
            for (_, line) in own_lines(&ls, *b) {
                if line.starts_with("MUTESOLO ") {
                    let _ = writeln!(
                        canon,
                        "mute {}",
                        line.split_whitespace().nth(1).unwrap_or("")
                    );
                }
            }
            for i in children(&ls, Some(*b), "ITEM") {
                if let Some(text) = item(&ls, i, from, to, &pools, scheme) {
                    canon.push_str(&text);
                    items += 1;
                }
            }
        }
    }
    Played {
        fingerprint: format!(
            "{}{:016x}",
            scheme.prefix(),
            rpp::fnv1a64_of(canon.as_bytes())
        ),
        envelopes: envs.len(),
        points,
        items,
        tracks,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SONG: &str = include_str!("../tests/data/reaper-7.82-song.rpp");
    const BASS: &str = "{2C06EA1E-404B-C1D3-54A6-B8951EEEE1AE}";
    /// The bass's `played` over 0.5-7.5 s in the saved fixture, before lane FXE.
    const PINNED: &str = "fnv1a64:3e393484875960c5";

    fn bass_played(text: &str) -> Played {
        let insts = rpp::instances(text).unwrap();
        let bass = insts
            .iter()
            .find(|i| i.fx_guid.as_deref() == Some(BASS))
            .unwrap();
        played(text, bass, 0.5, 7.5)
    }

    #[test]
    fn it_counts_the_envelopes_the_midi_and_the_tempo_of_the_window() {
        let p = bass_played(SONG);
        assert!(p.fingerprint.starts_with("played3:"));
        assert_eq!(
            (p.envelopes, p.points, p.items, p.tracks.clone()),
            (2, 7, 1, vec![1, 2])
        );
        // Saved again unchanged: the same.
        assert_eq!(bass_played(SONG), p);
    }

    #[test]
    fn a_change_to_what_plays_changes_it_and_nothing_else_does() {
        let p = bass_played(SONG);
        let changed = |from: &str, to: &str| {
            assert_eq!(SONG.matches(from).count(), 1, "{from}");
            bass_played(&SONG.replace(from, to)).fingerprint != p.fingerprint
        };
        // Edge's point at 4 s, a note, a bend, the send's MIDI, Tide switched off, the tempo.
        assert!(changed("PT 4 0.7 0", "PT 4 0.55 0"));
        assert!(changed("E 384 90 2b 60", "E 384 90 2c 60"));
        assert!(changed("ENV 1 0 0", "ENV 2 0 0"));
        assert!(changed(
            "AUXRECV 0 0 1 0 0 0 0 -1 0 -1:U 0 -1 ''",
            "AUXRECV 0 0 1 0 1 0 0 -1 0 -1:U 0 -1 ''"
        ));
        assert!(changed("TEMPO 120 4 4 0", "TEMPO 100 4 4 0"));
        let tide = "<PARMENV 1:825615487 0 1 0.5 \"Tide / enth\"\r\n        EGUID {A981969D-4229-9EF2-EAB5-94E09A50EDE0}\r\n        ACT 1 -1";
        assert!(changed(tide, &tide.replace("ACT 1 -1", "ACT 0 -1")));
        // Selecting things, the lead's curve, the MIDI editor's view: not.
        let sel = "      SEL 0\r\n      IGUID {F115749C";
        assert!(!changed(sel, &sel.replace("SEL 0", "SEL 1")));
        assert!(!changed("E 960 90 28 64", "e 960 90 28 64"));
        assert!(!changed("PT 5 1 0", "PT 5 0.5 0"));
        assert!(!changed(
            "EVTFILTER 0 -1 -1 -1 -1 0 0 0 0 -1 -1 -1 -1 0 -1 0 -1 -1\r\n      >\r\n    >\r\n  >\r\n  <TRACK {599CD069",
            "EVTFILTER 1 -1 -1 -1 -1 0 0 0 0 -1 -1 -1 -1 0 -1 0 -1 -1\r\n      >\r\n    >\r\n  >\r\n  <TRACK {599CD069"
        ));
    }

    /// The saved fixture's fingerprint, as every enth before lane FXE computed it (scheme 1), and schemes 2 and 3 of
    /// it: the fixture has none of what lane FXE added (pooled MIDI, bezier tension, tempo points, automation items,
    /// parameter modulation, FX before the instance), so the three hash one text.
    #[test]
    fn a_project_without_the_new_inputs_hashes_one_text_in_every_scheme() {
        assert_eq!(
            bass_played_in(SONG, 0.5, 7.5, Scheme::Env).fingerprint,
            PINNED
        );
        assert_eq!(
            bass_played_in(SONG, 0.5, 7.5, Scheme::Fxe).fingerprint,
            PINNED.replace("fnv1a64:", "played2:")
        );
        assert_eq!(
            bass_played(SONG).fingerprint,
            PINNED.replace("fnv1a64:", "played3:")
        );
    }

    /// A1 (fourth review, 2026-12-15): a pooled MIDI item (`<SOURCE MIDIPOOL`, REAPER's ghost copies) counts like any
    /// other, with the pool's events. REAPER writes those only into the pool's first source in the file; a later
    /// copy holds `POOLEDEVTS {GUID}` and no event (two public projects, REAPER 6.36 and 7.30).
    #[test]
    fn a_pooled_midi_item_counts_with_the_pools_events() {
        let pooled = SONG.replacen("<SOURCE MIDI\r\n", "<SOURCE MIDIPOOL\r\n", 1);
        let p = bass_played(&pooled);
        assert_eq!(p.items, 1, "the pooled item is counted");
        assert_ne!(
            bass_played(&pooled.replace("E 384 90 2b 60", "E 384 90 2c 60")).fingerprint,
            p.fingerprint,
            "an edited note in a pooled item"
        );
        // The pool's events in an earlier copy (50 s, outside the window, first in the file), the copy in the
        // window holding none, as REAPER writes a later copy.
        let start = pooled.find("    <ITEM\r\n      POSITION 0\r\n").unwrap();
        let end = start
            + pooled[start..]
                .find("    >\r\n  >\r\n  <TRACK {599CD069")
                .unwrap()
            + "    >\r\n".len();
        let item = &pooled[start..end];
        let first = item.replacen("POSITION 0\r\n", "POSITION 50\r\n", 1);
        let later: String = item
            .split_inclusive('\n')
            .filter(|l| !l.trim_start().starts_with("E ") && !l.trim_start().starts_with("ENV "))
            .collect();
        assert!(!later.contains("E 384") && later.contains("POOLEDEVTS"));
        let ghost = format!("{}{first}{later}{}", &pooled[..start], &pooled[end..]);
        let g = bass_played(&ghost);
        assert_eq!(
            (g.items, g.fingerprint.as_str()),
            (1, p.fingerprint.as_str())
        );
        // An edit in the pool's first copy is an edit of the one in the window.
        assert_ne!(
            bass_played(&ghost.replacen("E 384 90 2b 60", "E 384 90 2c 60", 1)).fingerprint,
            g.fingerprint
        );
        // Moving or muting the copy in the window counts; the far copy's own position does not.
        let window_copy = start + first.len() + later.find("POSITION 0\r\n").unwrap();
        let moved = format!(
            "{}POSITION 0.25\r\n{}",
            &ghost[..window_copy],
            &ghost[window_copy + "POSITION 0\r\n".len()..]
        );
        assert_ne!(bass_played(&moved).fingerprint, g.fingerprint);
        assert_eq!(
            bass_played(&ghost.replacen("POSITION 50\r\n", "POSITION 60\r\n", 1)).fingerprint,
            g.fingerprint
        );
    }

    /// A2 (fourth review): a point's bezier tension (token 7 of `PT time value shape sig selected flags tension`, as
    /// SWS reads it) counts, its selection does not; the tempo envelope's too.
    #[test]
    fn a_points_tension_counts_and_its_selection_does_not() {
        let bez = SONG.replace("PT 4 0.7 0\r\n", "PT 4 0.7 5 0 0 0 0.3\r\n");
        let p = bass_played(&bez);
        let with = |line: &str| bass_played(&bez.replace("PT 4 0.7 5 0 0 0 0.3\r\n", line));
        assert_ne!(with("PT 4 0.7 5 0 0 0 -0.6\r\n").fingerprint, p.fingerprint);
        assert_eq!(with("PT 4 0.7 5 0 1 0 0.3\r\n").fingerprint, p.fingerprint);
        // No tension and a tension of 0 are one curve.
        assert_eq!(
            with("PT 4 0.7 5 0 0 0 0\r\n").fingerprint,
            with("PT 4 0.7 5\r\n").fingerprint
        );
        // The tempo envelope: a marker's tension counts, its selection does not (REAPER writes `0 1` after a
        // selected point's shape: no time signature, selected).
        let tempo = SONG.replace(
            "    DEFSHAPE 1 -1 -1\r\n  >\r\n  RULERHEIGHT",
            "    DEFSHAPE 1 -1 -1\r\n    PT 0 120 1\r\n    PT 2 100 5 0 0 0 0.4\r\n  >\r\n  RULERHEIGHT",
        );
        assert_ne!(tempo, SONG);
        let t = bass_played(&tempo);
        let tempo_with = |from: &str, to: &str| bass_played(&tempo.replace(from, to)).fingerprint;
        assert_ne!(
            tempo_with("PT 2 100 5 0 0 0 0.4", "PT 2 100 5 0 0 0 -0.4"),
            t.fingerprint
        );
        assert_eq!(
            tempo_with("PT 2 100 5 0 0 0 0.4", "PT 2 100 5 0 1 0 0.4"),
            t.fingerprint
        );
        assert_eq!(
            tempo_with("PT 0 120 1\r\n", "PT 0 120 1 0 1\r\n"),
            t.fingerprint
        );
    }

    /// A4 (fourth review): what else plays the instance counts: where its envelopes' automation items sit (and what
    /// their pools hold), REAPER's parameter modulation and MIDI learn on its parameters, and the FX before it in its
    /// chain (a MIDI arpeggiator, a transposer).
    #[test]
    fn automation_items_modulation_learn_and_fx_before_count() {
        // An automation item on Edge, from pool 1.
        let ai = SONG.replace(
            "        PT 6.5 0.3 0\r\n",
            "        PT 6.5 0.3 0\r\n        POOLEDENVINST 1 2 1 0 1 0 0.5 1 1 0 0 1 0 0 0.012 0\r\n",
        );
        let ai = ai.replace(
            "  <TRACK {C3A6D3ED",
            "  <POOLEDENV\r\n    ID 1\r\n    NAME \"1\"\r\n    SRCLEN 2\r\n    PPT 0 0.5 0 0\r\n    PPT 1 1 0 0\r\n  >\r\n  <TRACK {C3A6D3ED",
        );
        let p = bass_played(&ai);
        let item = "POOLEDENVINST 1 2 1 0 1 0 0.5 1 1 0 0 1 0 0 0.012 0";
        let changed = |text: &str| bass_played(text).fingerprint != p.fingerprint;
        assert!(
            changed(&ai.replace(item, "POOLEDENVINST 1 3 1 0 1 0 0.5 1 1 0 0 1 0 0 0.012 0")),
            "moved"
        );
        assert!(
            changed(&ai.replace(
                item,
                "POOLEDENVINST 1 2 1.5 0 1 0 0.5 1 1 0 0 1 0 0 0.012 0"
            )),
            "longer"
        );
        assert!(
            changed(&ai.replace(item, "POOLEDENVINST 1 2 1 0 2 0 0.5 1 1 0 0 1 0 0 0.012 0")),
            "faster"
        );
        assert!(
            changed(&ai.replace(item, "POOLEDENVINST 1 2 1 0 1 0 0.5 1 1 0 0 1 1 0 0.012 0")),
            "muted"
        );
        assert!(
            changed(&ai.replace("    PPT 1 1 0 0\r\n", "    PPT 1 0.25 0 0\r\n")),
            "its pool's point"
        );
        assert!(
            !changed(&ai.replace(item, "POOLEDENVINST 1 2 1 0 1 1 0.5 1 1 0 0 1 0 0 0.012 0")),
            "selected"
        );
        assert!(
            !changed(&ai.replace("NAME \"1\"", "NAME \"swell\"")),
            "the pool's name"
        );

        // Parameter modulation and MIDI learn on the instance's parameters (after its FXID).
        let fxid = "      FXID {2C06EA1E-404B-C1D3-54A6-B8951EEEE1AE}\r\n";
        assert_eq!(SONG.matches(fxid).count(), 1);
        let mod_ = SONG.replace(
            fxid,
            &format!("{fxid}      <PROGRAMENV 2:825615488 0 \"Macro 3 / enth\"\r\n        PARAMBASE 0.5\r\n        LFO 1\r\n        LFOWT 1 0\r\n        LFOSPEED 0.124573 0\r\n        MODWND 0 204 147 552 506\r\n      >\r\n      PARMLEARN 3 432 0\r\n"),
        );
        let m = bass_played(&mod_);
        assert_ne!(
            m.fingerprint,
            bass_played(SONG).fingerprint,
            "modulation added"
        );
        let changed = |text: &str| bass_played(text).fingerprint != m.fingerprint;
        assert!(changed(&mod_.replace("PARAMBASE 0.5", "PARAMBASE 0.7")));
        assert!(changed(
            &mod_.replace("PARMLEARN 3 432 0", "PARMLEARN 3 688 0")
        ));
        assert!(
            !changed(&mod_.replace("MODWND 0 204", "MODWND 1 204")),
            "the dialog's place"
        );

        // A MIDI FX before the instance on its track.
        let at = "      BYPASS 0 0 0\r\n      <CLAP \"CLAPi: enth (enth)\" dev.enth.synth \"\"\r\n";
        let first = SONG.find(at).unwrap();
        let before = format!(
            "{}      BYPASS 0 0 0\r\n      <JS \"midi/midi_transpose\" \"\"\r\n        12 0 - - - - - - - - - - - - - - - -\r\n      >\r\n      FLOATPOS 0 0 0 0\r\n      FXID {{33333333-3333-3333-3333-333333333333}}\r\n      WAK 0 0\r\n{}",
            &SONG[..first],
            &SONG[first..]
        );
        let insts = rpp::instances(&before).unwrap();
        let bass = insts
            .iter()
            .find(|i| i.fx_guid.as_deref() == Some(BASS))
            .unwrap();
        assert_eq!(bass.fx_index, 1);
        let b = played(&before, bass, 0.5, 7.5);
        assert_ne!(b.fingerprint, bass_played(SONG).fingerprint, "an FX before");
        let changed = |text: &str| bass_played(text).fingerprint != b.fingerprint;
        assert!(
            changed(&before.replace("        12 0 -", "        7 0 -")),
            "its setting"
        );
        assert!(
            changed(&before.replacen(
                "      BYPASS 0 0 0\r\n      <JS \"midi",
                "      BYPASS 1 0 0\r\n      <JS \"midi",
                1
            )),
            "bypassed"
        );
        assert!(
            !changed(&before.replace("FLOATPOS 0 0 0 0", "FLOATPOS 10 10 300 200")),
            "its window"
        );
    }

    #[test]
    fn only_the_points_around_the_window_count() {
        // A window inside Edge's 2-4 s line: its points at 2 and 4 count, 0 and 6.5 do not.
        let insts = rpp::instances(SONG).unwrap();
        let bass = insts
            .iter()
            .find(|i| i.fx_guid.as_deref() == Some(BASS))
            .unwrap();
        let p = played(SONG, bass, 2.5, 3.0);
        let moved = SONG.replace("PT 6.5 0.3 0", "PT 6.5 0.9 0");
        let insts2 = rpp::instances(&moved).unwrap();
        let bass2 = insts2
            .iter()
            .find(|i| i.fx_guid.as_deref() == Some(BASS))
            .unwrap();
        assert_eq!(played(&moved, bass2, 2.5, 3.0).fingerprint, p.fingerprint);
        assert_ne!(
            played(&moved, bass2, 2.5, 7.0).fingerprint,
            played(SONG, bass, 2.5, 7.0).fingerprint
        );
    }

    /// The project with two tempo points of the kinds the review named: a selected change (`PT 2 100 1 0 1`) and a
    /// time-signature marker with its flags (`PT 0 120 1 262148 0 1`).
    fn with_tempo_points() -> String {
        let t = SONG.replace(
            "    DEFSHAPE 1 -1 -1\r\n  >\r\n  RULERHEIGHT",
            "    DEFSHAPE 1 -1 -1\r\n    PT 0 120 1 262148 0 1\r\n    PT 2 100 1 0 1\r\n  >\r\n  RULERHEIGHT",
        );
        assert_ne!(t, SONG);
        t
    }

    fn bass_played_in(text: &str, from: f64, to: f64, scheme: Scheme) -> Played {
        let insts = rpp::instances(text).unwrap();
        let bass = insts
            .iter()
            .find(|i| i.fx_guid.as_deref() == Some(BASS))
            .unwrap();
        played_in(text, bass, from, to, scheme)
    }

    /// Review 8, F3: scheme 1 hashes what lane ENV's code hashed, tempo points included. The pinned value is what
    /// that code (`rpp_played.rs` at 6c2525ce^) gave for the fixture with two tempo points; while fixing F3, scheme 1
    /// gave that code's fingerprint, counts and tracks for eight projects (these points, a selected one, a bezier
    /// tension, a pooled item, an FX before the instance, an automation item, parameter modulation) over four windows
    /// each. Scheme 2's is lane FXE's value (review 8 recorded it as `fnv1a64:43ee3e76c7e37826`).
    #[test]
    fn scheme_1_hashes_tempo_points_as_lane_env_did() {
        let tempo = with_tempo_points();
        assert_eq!(
            bass_played_in(&tempo, 0.5, 7.5, Scheme::Env).fingerprint,
            "fnv1a64:3bb55ff53020053e"
        );
        assert_eq!(
            bass_played_in(&tempo, 0.5, 7.5, Scheme::Fxe).fingerprint,
            "played2:43ee3e76c7e37826"
        );
        assert_eq!(
            bass_played(&tempo).fingerprint,
            "played3:43ee3e76c7e37826",
            "no FX before: scheme 2's text"
        );
        // What lane FXE added does not count in scheme 1: an FX before the instance, a point's tension.
        let at = "      BYPASS 0 0 0\r\n      <CLAP \"CLAPi: enth (enth)\" dev.enth.synth \"\"\r\n";
        let first = SONG.find(at).unwrap();
        let before = format!(
            "{}      BYPASS 0 0 0\r\n      <JS \"midi/midi_transpose\" \"\"\r\n        12 0 - - - - - - - - - - - - - - - -\r\n      >\r\n{}",
            &SONG[..first],
            &SONG[first..]
        );
        let tension = SONG.replace("PT 4 0.7 0\r\n", "PT 4 0.7 0 0 0 0 0.3\r\n");
        for text in [before, tension] {
            assert_eq!(
                bass_played_in(&text, 0.5, 7.5, Scheme::Env).fingerprint,
                PINNED
            );
            assert_ne!(
                bass_played_in(&text, 0.5, 7.5, Scheme::Fxe).fingerprint,
                bass_played_in(SONG, 0.5, 7.5, Scheme::Fxe).fingerprint
            );
        }
    }

    /// A record is checked in its own scheme, spelled as it spells it.
    #[test]
    fn a_record_is_played_again_in_its_own_scheme() {
        let tempo = with_tempo_points();
        let insts = rpp::instances(&tempo).unwrap();
        let bass = insts
            .iter()
            .find(|i| i.fx_guid.as_deref() == Some(BASS))
            .unwrap();
        let again = |schema: &str, recorded: &str| {
            played_as_recorded(&tempo, bass, 0.5, 7.5, schema, recorded).map(|p| p.fingerprint)
        };
        let any = "fnv1a64:0000000000000000";
        assert_eq!(
            again("enth.rpp-audition/3", any).as_deref(),
            Some("fnv1a64:3bb55ff53020053e")
        );
        assert_eq!(
            again("enth.rpp-audition/4", any).as_deref(),
            Some("fnv1a64:43ee3e76c7e37826"),
            "a /4 record before review 8: scheme 2, unnamed"
        );
        assert_eq!(
            again("enth.rpp-audition/4", "played2:0000000000000000").as_deref(),
            Some("played2:43ee3e76c7e37826")
        );
        assert_eq!(
            again("enth.rpp-audition/4", "played3:0000000000000000").as_deref(),
            Some("played3:43ee3e76c7e37826")
        );
        assert_eq!(
            again("enth.rpp-audition/4", "played9:0000000000000000"),
            None
        );
    }

    /// Review 8's sub-review note on lane FXE's A4: lines of an FX before the instance that only show it or say what
    /// it is called (its envelope's visibility, lane height, arming, identifier and default shape, a point's or an
    /// automation item's selection, the preset's name) are not what plays; its envelope's points, whether it is on,
    /// and the FX's own parameters are.
    #[test]
    fn view_lines_of_an_fx_before_do_not_count() {
        let at = "      BYPASS 0 0 0\r\n      <CLAP \"CLAPi: enth (enth)\" dev.enth.synth \"\"\r\n";
        let first = SONG.find(at).unwrap();
        let before = format!(
            "{}      BYPASS 0 0 0\r\n      <JS \"midi/midi_transpose\" \"\"\r\n        12 0 - - - - - - - - - - - - - - - -\r\n      >\r\n      PRESETNAME \"Up an octave\"\r\n      FLOATPOS 0 0 0 0\r\n      FXID {{33333333-3333-3333-3333-333333333333}}\r\n      <PARMENV 0 -24 24 0 \"Transpose\"\r\n        EGUID {{44444444-4444-4444-4444-444444444444}}\r\n        ACT 1 -1\r\n        VIS 1 1 1\r\n        LANEHEIGHT 0 0\r\n        ARM 0\r\n        DEFSHAPE 0 -1 -1\r\n        PT 1 12 0\r\n        PT 5 0 1\r\n        POOLEDENVINST 1 2 1 0 1 0 0.5 1 1 0 0 1 0 0 0.012 0\r\n      >\r\n      WAK 0 0\r\n{}",
            &SONG[..first],
            &SONG[first..]
        );
        let p = bass_played(&before);
        // Each change in the FX before: the first match from its block on.
        let js = before.find("<JS \"midi/midi_transpose\"").unwrap();
        let changed = |from: &str, to: &str| {
            let (head, tail) = before.split_at(js);
            assert!(tail[..tail.find("<CLAP").unwrap()].contains(from), "{from}");
            let text = format!("{head}{}", tail.replacen(from, to, 1));
            bass_played(&text).fingerprint != p.fingerprint
        };
        let shown: Vec<&str> = [
            ("VIS 1 1 1", "VIS 0 1 1", "hidden"),
            ("LANEHEIGHT 0 0", "LANEHEIGHT 120 0", "taller"),
            ("ARM 0", "ARM 1", "armed"),
            ("EGUID {44444444", "EGUID {55555555", "another identifier"),
            (
                "DEFSHAPE 0 -1 -1",
                "DEFSHAPE 2 -1 -1",
                "another default shape",
            ),
            ("PT 1 12 0\r\n", "PT 1 12 0 0 1\r\n", "a point selected"),
            (
                "POOLEDENVINST 1 2 1 0 1 0 0.5",
                "POOLEDENVINST 1 2 1 0 1 1 0.5",
                "an automation item selected",
            ),
            (
                "PRESETNAME \"Up an octave\"",
                "PRESETNAME \"Octave\"",
                "the preset's name",
            ),
        ]
        .into_iter()
        .filter(|(from, to, _)| changed(from, to))
        .map(|(_, _, what)| what)
        .collect();
        assert_eq!(
            shown,
            Vec::<&str>::new(),
            "counted though they only show the FX"
        );
        assert!(changed("PT 1 12 0\r\n", "PT 1 7 0\r\n"), "a point's value");
        assert!(
            changed("PT 1 12 0\r\n", "PT 1 12 0 0 0 0 0.4\r\n"),
            "its tension"
        );
        assert!(
            changed("ACT 1 -1\r\n        VIS", "ACT 0 -1\r\n        VIS"),
            "switched off"
        );
        assert!(
            changed("        12 0 - -", "        7 0 - -"),
            "the FX's parameter"
        );
        assert!(
            changed("POOLEDENVINST 1 2 1 0", "POOLEDENVINST 1 3 1 0"),
            "the item moved"
        );
        // Scheme 2 is kept as lane FXE wrote it: a `/4` record of its time compares with that text.
        let scheme_2 = |text: &str| bass_played_in(text, 0.5, 7.5, Scheme::Fxe).fingerprint;
        let hidden = format!(
            "{}{}",
            &before[..js],
            before[js..].replacen("VIS 1 1 1", "VIS 0 1 1", 1)
        );
        assert_ne!(scheme_2(&hidden), scheme_2(&before));
    }

    /// Review 8, F3: the scheme of a recorded fingerprint, by its name or, for `fnv1a64:`, by the record's version.
    #[test]
    fn a_records_scheme_is_its_name_or_its_version() {
        let hex = "3e393484875960c5";
        let of = Scheme::of_record;
        assert_eq!(
            of("enth.rpp-audition/3", &format!("fnv1a64:{hex}")),
            Some(Scheme::Env)
        );
        assert_eq!(
            of("enth.rpp-audition/4", &format!("fnv1a64:{hex}")),
            Some(Scheme::Fxe)
        );
        assert_eq!(
            of("enth.rpp-audition/4", &format!("played2:{hex}")),
            Some(Scheme::Fxe)
        );
        assert_eq!(
            of("enth.rpp-audition/4", &format!("played3:{hex}")),
            Some(Scheme::Fx8)
        );
        assert_eq!(
            of("enth.rpp-audition/4", &format!("played9:{hex}")),
            None,
            "a newer enth's"
        );
        assert_eq!(of("enth.rpp-audition/4", "played2:xyz"), None);
        assert_eq!(of("enth.rpp-audition/5", &format!("fnv1a64:{hex}")), None);
        assert!(
            played(SONG, &rpp::instances(SONG).unwrap()[0], 0.0, 1.0)
                .fingerprint
                .starts_with("played3:")
        );
    }
}
