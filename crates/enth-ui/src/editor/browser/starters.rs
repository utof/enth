//! **Owner: lane UIA** (2026-12-15). The starting patches in the browser (`content/starters`, lane PST; the preset
//! source `Source::Starter`): the one-line description each row shows, and its macros.
//!
//! The descriptions are the starters' README's own (`content/starters/README.md`, the "For" column of its table,
//! read when the crate is built), so the browser says what the people who made and measured the patches wrote, and a
//! change there shows here with no edit. A starter the README's table does not list shows the patch's own
//! description.

use std::sync::OnceLock;

use enth_session::{PresetEntry, Source};

/// The starters' README, as the build found it.
const README: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../content/starters/README.md"
));

/// The README's table of patches, parsed once: (file name without `.patch.json`, the "For" text).
fn table() -> &'static [(String, String)] {
    static TABLE: OnceLock<Vec<(String, String)>> = OnceLock::new();
    TABLE.get_or_init(|| readme_lines(README))
}

/// The rows of the first table in `readme` whose header starts `| Patch | For |`: each row's patch (its backticks
/// dropped) and its "For" text, backticks dropped and the first letter made upper case ("A sung line: glottis into a
/// vocal formant filter").
pub fn readme_lines(readme: &str) -> Vec<(String, String)> {
    let mut lines = readme
        .lines()
        .skip_while(|l| !l.starts_with("| Patch | For |"));
    let _header = lines.next();
    let _rule = lines.next();
    lines
        .take_while(|l| l.starts_with('|'))
        .filter_map(|row| {
            let mut cells = row.split('|').skip(1).map(str::trim);
            let patch = cells.next()?.replace('`', "");
            let what = cells.next()?.replace('`', "");
            let mut chars = what.chars();
            let first = chars.next()?;
            Some((patch, first.to_uppercase().chain(chars).collect::<String>()))
        })
        .filter(|(patch, what)| !patch.is_empty() && !what.is_empty())
        .collect()
}

/// The line a starter's row shows: the README's "For" text for it, else the patch's own description (`None` when
/// that is empty too). `None` for an entry that is not a starter.
pub fn line(entry: &PresetEntry) -> Option<String> {
    if entry.key.source != Source::Starter {
        return None;
    }
    table()
        .iter()
        .find(|(path, _)| *path == entry.key.path)
        .map(|(_, line)| line.clone())
        .or_else(|| {
            let own = entry.meta.description.trim();
            (!own.is_empty()).then(|| own.to_owned())
        })
}

/// The macros as a starter's row shows them: "Vowel, Breath, Effort, Vibrato".
pub fn macros(entry: &PresetEntry) -> String {
    entry.macros.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_readme_table_is_read_row_by_row() {
        let readme = "intro\n\n| Patch | For | Voices |\n| --- | --- | --- |\n| `a-b` | a sung line: `glottis` in | 1 |\n\
                      | `c` | chords | 8 |\n\nafter\n| `d` | not this table | 1 |\n";
        assert_eq!(
            readme_lines(readme),
            [
                ("a-b".to_owned(), "A sung line: glottis in".to_owned()),
                ("c".to_owned(), "Chords".to_owned()),
            ]
        );
        assert_eq!(readme_lines("no table"), []);
    }
}
