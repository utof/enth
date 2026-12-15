//! **Owner: lane ENV** (2026-12-15). What a saved REAPER project plays an enth instance over a window, as one
//! fingerprint: its automation envelopes there, the MIDI that reaches it, the tempo. `enth rpp audition` records it
//! with its clips and `enth rpp check` computes it again from the project, so a moved envelope point or an edited
//! note makes the clips stale (`performance_changed`) without a new capture.
//!
//! **What counts** (a change to anything here changes the fingerprint; anything else does not):
//!
//! - every envelope of the instance (`<PARMENV`): its identifier, whether it is active, its range, how many automation
//!   items it holds, and the points that set its values in the window: the last one before it, those inside, the first
//!   one after (time, value, shape, tension; not whether a point is selected). An inactive envelope counts as such.
//! - the MIDI items that overlap the window on the instance's track and on every track that sends to it (`AUXRECV`):
//!   each item's position, length, loop, mute, take offset, play rate and take lines, and its MIDI sources' events
//!   (`E`/`X` lines and their `ENV` shapes, sysex blocks, the ticks per quarter note, the tempo lock); not selection,
//!   editor views, colours or GUIDs. The sends themselves count by source, mute and MIDI flags; a source track by its
//!   mute.
//! - the project tempo (`TEMPO`) and the tempo envelope's points.
//!
//! **What does not:** audio items, the instance's patch (its own fingerprint), the effects and envelopes of other
//! tracks, pooled automation items' contents, MIDI that reaches the instance by other routes (a folder, a hardware
//! loop). A take-FX, input-FX or master-FX instance has no track MIDI here: only its envelopes and the tempo count.

use std::fmt::Write as _;

use crate::rpp::{self, Instance};
use crate::rpp_env;

/// The fingerprint and what it covered.
#[derive(Clone, Debug, PartialEq)]
pub struct Played {
    /// `fnv1a64:` of the canonical text below.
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

/// What counts of one MIDI item, or None for an item with no MIDI source or outside `[from, to]`.
fn item(ls: &[&str], b: Block, from: f64, to: f64) -> Option<String> {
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
    let sources: Vec<Block> = children(ls, Some(b), "SOURCE")
        .into_iter()
        .filter(|s| trimmed(ls, s.open).split_whitespace().nth(1) == Some("MIDI"))
        .collect();
    if sources.is_empty() {
        return None;
    }
    for s in sources {
        out.push_str("<SOURCE MIDI\n");
        let mut depth = 0usize;
        for n in s.open + 1..s.close {
            let line = trimmed(ls, n);
            if line.starts_with('<') {
                depth += 1;
                out.push_str(line);
                out.push('\n');
            } else if line == ">" {
                depth = depth.saturating_sub(1);
                out.push_str(">\n");
            } else if depth > 0 {
                // Inside a sysex or text event block: its bytes.
                out.push_str(line);
                out.push('\n');
            } else if let Some(e) = event_line(line) {
                out.push_str(&e);
                out.push('\n');
            } else if matches!(
                line.split_whitespace().next(),
                Some("ENV" | "HASDATA" | "IGNTEMPO" | "CHASE_CC_TAKEOFFS")
            ) {
                out.push_str(line);
                out.push('\n');
            }
        }
        out.push_str(">\n");
    }
    Some(out)
}

/// The points of an envelope that set its values over `[from, to]`: the last before, those inside, the first after.
fn window_points(pts: &[rpp_env::Pt], from: f64, to: f64) -> Vec<rpp_env::Pt> {
    let first = pts.iter().rposition(|p| p.t < from).unwrap_or(0);
    let last = pts
        .iter()
        .position(|p| p.t > to)
        .unwrap_or(pts.len().saturating_sub(1));
    if pts.is_empty() {
        return Vec::new();
    }
    pts[first..=last.max(first)].to_vec()
}

/// What `text` (the project [`rpp::instances`] read `inst` from) plays `inst` over `[from, to]` (project seconds).
pub fn played(text: &str, inst: &Instance, from: f64, to: f64) -> Played {
    let ls = rpp::lines(text);
    let mut canon = String::new();
    let mut points = 0;

    // The instance's envelopes: the PT tokens (time, value, shape, tension) of the points that matter.
    let envs = rpp_env::envelopes(text, inst);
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
        for (n, p) in &e.points {
            if keep.contains(p) {
                let w: Vec<&str> = trimmed(&ls, *n)
                    .split_whitespace()
                    .skip(1)
                    .take(4)
                    .collect();
                let _ = writeln!(
                    canon,
                    "PT {} {} {} {}",
                    w[0],
                    w[1],
                    w.get(2).unwrap_or(&"0"),
                    w.get(3).unwrap_or(&"0")
                );
                points += 1;
            }
        }
    }

    // The tempo.
    let root = children(&ls, None, "REAPER_PROJECT").first().copied();
    if let Some(r) = root {
        for (_, line) in own_lines(&ls, r) {
            if line.starts_with("TEMPO ") {
                canon.push_str(line);
                canon.push('\n');
            }
        }
        for t in children(&ls, Some(r), "TEMPOENVEX") {
            for (_, line) in own_lines(&ls, t) {
                if line.starts_with("ACT ") || line.starts_with("PT ") {
                    let w: Vec<&str> = line.split_whitespace().take(5).collect();
                    canon.push_str(&w.join(" "));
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
                if let Some(text) = item(&ls, i, from, to) {
                    canon.push_str(&text);
                    items += 1;
                }
            }
        }
    }
    Played {
        fingerprint: rpp::fnv1a64(&canon),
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
        assert!(p.fingerprint.starts_with("fnv1a64:"));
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
}
