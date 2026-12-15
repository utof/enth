//! `enth rpp scripts`: the REAPER scripts written where a REAPER can open them (docs/agent-cli.md, "REAPER scripts
//! in a folder REAPER can open"; docs/reaper-round-trip.md, "REAPER in a sandbox").
//!
//! ```text
//! enth rpp scripts --to DIR [--force]
//! ```
//!
//! The five Lua files are embedded in the binary (`crate::rpp_scripts`). DIR is made if missing; a file that is
//! already byte-identical is kept; one that differs is refused (`scripts_differ`, exit 2, naming them, nothing
//! written) unless `--force` replaces it.
//!
//! Every entry is known before anything is written (F15 of the second review, 2026-12-15: any error reading an entry
//! counted as "missing", so a dangling symlink was written through, creating a file wherever it pointed, and an
//! entry that could not be read failed only after the files before it were written). Only a name that is not there
//! is missing. A symlink is refused (`script_symlink`, exit 2) unless `--force`, which replaces the link itself: the
//! file it points at is never written. An entry that is not a file or cannot be read (a folder, a permission error)
//! is `write_failed` (exit 4) before anything is written, with or without `--force`.
//!
//! **Errors:** exit 2 `scripts_differ`, `script_symlink`, `usage`; exit 4 `write_failed`.

use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::{Reply, Res};
use crate::error;
use crate::patchio;
use crate::rpp_scripts::SCRIPTS;
use crate::schema::{RppScriptsOut, ScriptFileOut, ids};

/// `enth rpp scripts`'s arguments.
#[derive(Clone, Debug, PartialEq, Eq, clap::Args)]
pub struct Args {
    /// The folder to write the five scripts into (made if missing). Pick one the REAPER that will run them can open.
    #[arg(long, value_name = "DIR")]
    pub to: PathBuf,
    /// Replace a file that differs from the embedded one.
    #[arg(long)]
    pub force: bool,
}

fn sha256(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

/// What a script's name holds in the folder now.
enum Now {
    /// Nothing (`NotFound`).
    Missing,
    /// A file, and its bytes.
    File(Vec<u8>),
    /// A symlink, dangling or not: a write would follow it to another file.
    Link,
    /// Something that is not a file or cannot be read, and why.
    Unreadable(String),
}

fn now(path: &Path) -> Now {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Now::Missing,
        Err(e) => Now::Unreadable(e.to_string()),
        Ok(m) if m.file_type().is_symlink() => Now::Link,
        Ok(m) if !m.is_file() => Now::Unreadable(if m.is_dir() {
            "a folder".to_owned()
        } else {
            "not a file".to_owned()
        }),
        Ok(_) => std::fs::read(path).map_or_else(|e| Now::Unreadable(e.to_string()), Now::File),
    }
}

/// `text` written to `path` where nothing is (`create_new`: a link or file that appeared meanwhile is not followed).
fn write_new(path: &Path, text: &[u8]) -> std::io::Result<()> {
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    f.write_all(text)?;
    f.flush()
}

/// Run `enth rpp scripts`.
#[expect(
    clippy::too_many_lines,
    reason = "look at every file, refuse, then write and say what happened, in order"
)]
pub fn run(a: &Args) -> Res {
    let dir: &Path = &a.to;
    let shown = patchio::show(dir);
    // What each file is now. Nothing is written before every file is known (F15).
    let now: Vec<Now> = SCRIPTS.iter().map(|s| now(&dir.join(s.name))).collect();
    let unreadable: Vec<String> = SCRIPTS
        .iter()
        .zip(&now)
        .filter_map(|(s, n)| match n {
            Now::Unreadable(why) => Some(format!("{} ({why})", s.name)),
            _ => None,
        })
        .collect();
    if !unreadable.is_empty() {
        let first = SCRIPTS
            .iter()
            .zip(&now)
            .find(|(_, n)| matches!(n, Now::Unreadable(_)))
            .map(|(s, _)| patchio::show(&dir.join(s.name)))
            .unwrap_or_default();
        return Err(error::failed(
            "write_failed",
            format!(
                "{shown} holds something enth cannot read as a file where a script goes: {}",
                unreadable.join(", ")
            ),
            "nothing was written; move it out of the way (--force does not replace a folder or a file it cannot read), or give another --to",
        )
        .in_file(first));
    }
    let links: Vec<&str> = SCRIPTS
        .iter()
        .zip(&now)
        .filter(|(_, n)| matches!(n, Now::Link))
        .map(|(s, _)| s.name)
        .collect();
    if !links.is_empty() && !a.force {
        return Err(error::usage(
            "script_symlink",
            format!(
                "{shown} holds {} where scripts go, and writing would follow them to other files: {}",
                if links.len() == 1 {
                    "a symlink"
                } else {
                    "symlinks"
                },
                links.join(", ")
            ),
            "nothing was written; --force replaces each link itself with the script (the file it points at is left alone), or give another --to",
        ));
    }
    let differ: Vec<&str> = SCRIPTS
        .iter()
        .zip(&now)
        .filter(|(s, n)| matches!(n, Now::File(b) if b != s.text.as_bytes()))
        .map(|(s, _)| s.name)
        .collect();
    if !differ.is_empty() && !a.force {
        return Err(error::usage(
            "scripts_differ",
            format!(
                "{shown} already holds {} that differ from this enth's: {}",
                if differ.len() == 1 {
                    "a script"
                } else {
                    "scripts"
                },
                differ.join(", ")
            ),
            "nothing was written; --force replaces them (keep a copy if you edited one), or give another --to",
        ));
    }
    std::fs::create_dir_all(dir).map_err(|e| error::write_failed(&shown, &e))?;
    let mut files = Vec::new();
    for (s, n) in SCRIPTS.iter().zip(&now) {
        let p = dir.join(s.name);
        let failed = |e: std::io::Error| error::write_failed(&patchio::show(&p), &e);
        let status = match n {
            Now::File(b) if b == s.text.as_bytes() => "kept",
            Now::File(_) => {
                std::fs::write(&p, s.text.as_bytes()).map_err(failed)?;
                "replaced"
            }
            Now::Link => {
                // The link itself goes (never what it points at), then the script takes its name.
                std::fs::remove_file(&p).map_err(failed)?;
                write_new(&p, s.text.as_bytes()).map_err(failed)?;
                "replaced"
            }
            Now::Missing | Now::Unreadable(_) => {
                write_new(&p, s.text.as_bytes()).map_err(failed)?;
                "written"
            }
        };
        files.push(ScriptFileOut {
            name: s.name.to_owned(),
            role: if s.action { "action" } else { "helper" }.to_owned(),
            sha256: sha256(s.text.as_bytes()),
            status: status.to_owned(),
        });
    }
    let actions: Vec<String> = SCRIPTS
        .iter()
        .filter(|s| s.action)
        .map(|s| s.name.to_owned())
        .collect();
    let mut steps = vec![
        "In REAPER: Actions > Show action list > New action > Load ReaScript, and pick each of the three actions in the folder (REAPER 6.71 or later)".to_owned(),
    ];
    steps.extend(
        SCRIPTS
            .iter()
            .filter(|s| s.action)
            .map(|s| format!("{} is \"{}\"", s.name, s.title)),
    );
    steps.push(
        "keep all five files together in that folder: the actions load enth_exchange.lua and enth_capture.lua from their own folder".to_owned(),
    );
    Ok(Reply::exact(&RppScriptsOut {
        schema: ids::RPP_SCRIPTS.to_owned(),
        dir: shown.clone(),
        files,
        actions,
        steps,
        hint: format!(
            "load the three actions from {shown} in REAPER; a REAPER in a sandbox (Wine, Flatpak) must be able to open that folder: docs/reaper-round-trip.md"
        ),
    }))
}
