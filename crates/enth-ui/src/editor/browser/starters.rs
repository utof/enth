//! **Owner: lane UIA** (2026-12-15). The starting patches in the browser (`content/starters`, lane PST; the preset
//! source `Source::Starter`): one plain line each, saying what the patch is built from.
//!
//! The lines name modules and voice settings only, never how anything sounds (nobody has listened to the starters).
//! The patches' own descriptions (lane PST) describe their sound, so the browser shows these instead; a starter added
//! later without a line here shows its own description until one is written.

use enth_session::{PresetEntry, Source};

/// The plain line of each starting patch, by its key's path (the file name without `.patch.json`).
const LINES: [(&str, &str); 7] = [
    (
        "bell-glass",
        "Sine partials that each decay on their own, over a struck modal resonator; polyphonic",
    ),
    (
        "bent-bass",
        "A saw and a sine an octave down, into a low-pass filter and drive; one voice, legato",
    ),
    (
        "choir-pad",
        "One PADsynth voice per note, into a low-pass filter, with a slow attack; polyphonic",
    ),
    (
        "mallet",
        "A short noise strike into a bank of bar modes and a tuned comb; polyphonic",
    ),
    (
        "morph-lead",
        "Two harmonic spectra and a morph between them, into a low-pass filter; one voice, with glide",
    ),
    (
        "plucked-string",
        "A saw and noise pick into a string model and a bank of fixed body modes; polyphonic",
    ),
    (
        "sung-lead",
        "A glottal pulse source into a three-formant vowel filter; one voice, with glide",
    ),
];

/// The line a starter's row shows: the plain one written here, else the patch's own description. `None` for an
/// entry that is not a starter.
pub fn line(entry: &PresetEntry) -> Option<&str> {
    if entry.key.source != Source::Starter {
        return None;
    }
    LINES
        .iter()
        .find(|(path, _)| *path == entry.key.path)
        .map(|(_, line)| *line)
        .or(Some(entry.meta.description.trim()))
}

/// Whether a plain line is written for the starter at `path`.
pub fn has_line(path: &str) -> bool {
    LINES.iter().any(|(p, _)| *p == path)
}

/// The macros as a starter's row shows them: "Vowel, Breath, Effort, Vibrato".
pub fn macros(entry: &PresetEntry) -> String {
    entry.macros.join(", ")
}
