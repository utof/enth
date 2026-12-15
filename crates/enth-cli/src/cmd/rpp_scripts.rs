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
//! **Errors:** exit 2 `scripts_differ`, `usage`; exit 4 `write_failed`.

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

/// Run `enth rpp scripts`.
pub fn run(a: &Args) -> Res {
    let dir: &Path = &a.to;
    let shown = patchio::show(dir);
    // What each file is now: missing, identical or different. Nothing is written before every file is known.
    let now: Vec<Option<Vec<u8>>> = SCRIPTS
        .iter()
        .map(|s| std::fs::read(dir.join(s.name)).ok())
        .collect();
    let differ: Vec<&str> = SCRIPTS
        .iter()
        .zip(&now)
        .filter(|(s, n)| n.as_deref().is_some_and(|b| b != s.text.as_bytes()))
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
        let status = match n {
            Some(b) if b == s.text.as_bytes() => "kept",
            other => {
                let p = dir.join(s.name);
                std::fs::write(&p, s.text.as_bytes())
                    .map_err(|e| error::write_failed(&patchio::show(&p), &e))?;
                if other.is_some() {
                    "replaced"
                } else {
                    "written"
                }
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
