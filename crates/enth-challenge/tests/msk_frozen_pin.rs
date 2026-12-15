//! The frozen v1 mask is frozen by something outside itself (lane TST, F5 of the 2026-12-15 test review).
//!
//! `tests/msk_frozen/mask_v1.rs` is the oracle of `msk_v1_masks.rs`: the mask's source at main `1d80593`. It must be
//! edited when a module kind or a modulation source is appended (its matches are exhaustive), and eleven lanes did so;
//! nothing checked that an edit stayed an append, so a rule changed in `src/random/mask.rs` and in the copy at once
//! would have passed both mask tests. This test pins the SHA-256 of the copy's logic: the file without its comments
//! (the header is where each lane records its append) and without whitespace, rustfmt's two forms of an arm that
//! returns (`=> return x,` and `=> { return x; }`) made one, and the appended alternatives taken out of the two lists
//! that may grow. Its value was checked once against `1d80593`'s `src/random/mask.rs` (up to its test module, with
//! `use crate::` read as `use enth_challenge::` and the copy's `#![allow(dead_code)]` set aside): the same, so no
//! edit between the freeze and lane TST changed the logic.

use std::fmt::Write as _;

use sha2::{Digest, Sha256};

const FROZEN: &str = include_str!("msk_frozen/mask_v1.rs");

/// SHA-256 of [`logic`] of the copy (lane TST, 2026-12-15, at main `04d64e07`).
const LOGIC_SHA256: &str = "81a914f23e84834cab5ecbbb4d4f38e5aad05888d976ee9746a9f1e9e861a872";

/// The ONE kind of edit allowed, said where it fails.
const RULE: &str = "tests/msk_frozen/mask_v1.rs is frozen: it is the v1 mask at main 1d80593, the oracle that \
    proves today's mask gives every v1 patch the v1 names. The one edit allowed is an APPEND that keeps the exhaustive \
    matches compiling: a new module kind as `| ModuleKind::<Kind>` at the end of the `=> Visibility::Observable` arm \
    of `module_visibility` (after `ModuleKind::Ladder` and the kinds appended since), or a new modulation source as \
    `| ModSource::<Source>` at the end of the `=> return Visibility::Dead(Dead::NoControls)` arm of \
    `route_visibility`, plus a line in the header naming the lane. Anything else (a rule, a guard, an arm, a \
    reason) changes the oracle: undo it, and change `src/random/mask.rs` alone if today's mask must move (its v1 \
    test then says whether a v1 patch moved too).";

/// Drops `prefix` and every run of `| <path>::<Ident>` alternatives that follows it up to `end`, keeping both ends.
fn without_appended(text: &str, prefix: &str, alternative: &str, end: &str) -> String {
    let Some(start) = text.find(prefix).map(|i| i + prefix.len()) else {
        return text.to_owned();
    };
    let mut at = start;
    while let Some(rest) = text[at..].strip_prefix(alternative) {
        let ident = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(rest.len());
        if ident == 0 {
            break;
        }
        at += alternative.len() + ident;
    }
    if text[at..].starts_with(end) {
        format!("{}{}", &text[..start], &text[at..])
    } else {
        text.to_owned()
    }
}

/// The copy's logic: no comment lines, no whitespace, one form of a returning arm, no appended alternatives.
fn logic(source: &str) -> String {
    let joined: String = source
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("//"))
        .collect::<Vec<_>>()
        .concat();
    let mut text: String = joined.chars().filter(|c| !c.is_whitespace()).collect();
    // rustfmt writes `=> return x,` as `=> { return x; }` once the pattern no longer fits on one line.
    let mut from = 0;
    while let Some(i) = text[from..].find("=>{return").map(|i| i + from) {
        let body = &text[i + "=>{return".len()..];
        match body.find(";}") {
            Some(end) if !body[..end].contains(['{', '}', ';']) => {
                text = format!(
                    "{}=>return{},{}",
                    &text[..i],
                    &body[..end],
                    &body[end + 2..]
                );
            }
            _ => {}
        }
        from = i + 1;
    }
    let text = without_appended(
        &text,
        "|ModuleKind::Ladder",
        "|ModuleKind::",
        "=>Visibility::Observable,",
    );
    without_appended(
        &text,
        "ModSource::Macro(_)",
        "|ModSource::",
        "=>returnVisibility::Dead(Dead::NoControls),",
    )
}

fn sha256(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .fold(String::new(), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

#[test]
fn the_frozen_v1_mask_s_logic_is_the_pinned_one() {
    assert_eq!(sha256(&logic(FROZEN)), LOGIC_SHA256, "{RULE}");
}

/// The normalisation lets exactly the allowed appends through and nothing else.
#[test]
fn appending_a_kind_or_a_source_keeps_the_pin_and_any_other_edit_moves_it() {
    let pinned = logic(FROZEN);
    let edit = |from: &str, to: &str| {
        assert_eq!(FROZEN.matches(from).count(), 1, "{from}");
        logic(&FROZEN.replacen(from, to, 1))
    };
    // The appends a lane makes: a kind after the arm's last one (whichever lane appended last), a source after the
    // last one, a header line.
    let end = " => Visibility::Observable,";
    let ladder = FROZEN
        .find("| ModuleKind::Ladder")
        .expect("the freeze's last kind");
    let close = ladder + FROZEN[ladder..].find(end).expect("the arm's end");
    let last = ladder
        + FROZEN[ladder..close]
            .rfind("| ModuleKind::")
            .expect("the arm's last kind");
    let last_kind = &FROZEN[last..close];
    assert_eq!(
        edit(
            &format!("{last_kind}{end}"),
            &format!("{last_kind}\n        | ModuleKind::Appended{end}")
        ),
        pinned
    );
    assert_eq!(
        edit(
            "| ModSource::Pressure | ModSource::Timbre => {",
            "| ModSource::Pressure | ModSource::Timbre | ModSource::Breath => {"
        ),
        pinned
    );
    assert_eq!(
        edit(
            "//! `tests/msk_v1_masks.rs` uses it as the oracle",
            "//! and lane LAG's `Lag` (2026-12-16).\n//! `tests/msk_v1_masks.rs` uses it as the oracle"
        ),
        pinned
    );
    // Anything else moves it: a rule, a guard, an arm's result, a kind put before the freeze's last one.
    let arm_last = format!("{last_kind}{end}");
    let arm_changed = format!("{last_kind} => Visibility::Gauge,");
    for (from, to) in [
        (
            "OscParam::Level if is_first_generator => Visibility::Gauge,",
            "OscParam::Level if is_first_generator => Visibility::Observable,",
        ),
        (
            "\"keytrack\" if !phrase.has_octave_pair()",
            "\"keytrack\" if !phrase.has_pitch_change()",
        ),
        (arm_last.as_str(), arm_changed.as_str()),
        (
            "LfoParam::Scope if phrase.notes.len() < 2",
            "LfoParam::Scope if phrase.notes.len() < 3",
        ),
        (
            "ModSource::Velocity | ModSource::Key => {}",
            "ModSource::Velocity | ModSource::Key | ModSource::Macro(_) => {}",
        ),
        (
            "ModSource::Key if !phrase.has_pitch_change() => return Visibility::Dead(Dead::OneKey),",
            "ModSource::Key if !phrase.has_pitch_change() => return Visibility::Dead(Dead::OneVelocity),",
        ),
    ] {
        assert_ne!(edit(from, to), pinned, "{from} -> {to}");
    }
}
