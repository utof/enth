//! **Owner: lane JRN** (2026-12-15). `enth journal`: an optional, local, append-only record of listening decisions
//! (docs/agent-cli.md, "A record of listening decisions (`enth journal`)"). An audition ends with a choice ("the second
//! one, more edge in the gap, less under the singer") whose reason is lost when the session ends; this keeps it.
//!
//! ```text
//! enth journal add  --reason TEXT (--from MANIFEST --prefer LABEL [--reject LABEL]... | --prefer FILE[,FILE]... [--reject FILE[,FILE]]...)
//!                   [--tag T]... [--project P.rpp | --file F] [--start T] [--len T] [--performance RECEIPT|PERF] [--at TIME]
//! enth journal list [--tag T]... [--patch fp2:…|FILE] [--project P] [--file F] [--text WORD] [--limit N] [--full] [--withdrawn]
//! enth journal find [--patch fp2:…|FILE] [--project P | --file F [--start T] [--len T]] [--performance RECEIPT|PERF]
//! enth journal show ID
//! enth journal forget ID [--reason TEXT] [--at TIME]
//! ```
//!
//! **The file** is JSON Lines, `enth-journal.jsonl` in the current folder (beside the project for `add --project`, and
//! for a read with `--project` when the current folder has none), or `--journal FILE`. Each line is a decision
//! (`enth.journal-entry/1`) or the withdrawal of one (`enth.journal-withdraw/1`). A line is appended once, under an
//! exclusive file lock and in one write, so two writers do not interleave; nothing is rewritten, and `forget` only
//! appends a withdrawal. A line that cannot be read (damaged, or a newer schema) is reported and skipped; a file an
//! entry names that is gone is shown as `missing`, not as an error. Nothing else in the CLI reads the file.
//!
//! **What an entry stores** (it lives beside the song, which a musician may zip, share or commit): its id and time
//! (UTC); the reason and tags, in the listener's own words; each take's label, its patch's file path, `fp2:`
//! fingerprint and `host_params`, and each clip's file path and FNV-1a hash; the passage's project or sound file path,
//! its start and length; the performance's fingerprint, where it came from and its file path; the manifest's path and
//! schema. No name, address or machine is recorded, but a path names folders, so **paths are stored relative to the
//! journal's folder**, with `..` for a file outside it (`../work/v2.wav`): no folder above the journal's (a home
//! folder) is written (F10 of the second review, 2026-12-15). Only when no relative path exists (another drive or
//! root, on Windows) is the path stored as typed (made absolute when it was relative). Entries written before
//! 2026-12-15 hold absolute paths for files outside the journal's folder; they are still read, and `list`, `find` and
//! `show` compare paths by where they lead, so old and new entries are found alike. The fields' shape is unchanged
//! (`enth.journal-entry/2`).
//!
//! **Fingerprints** are taken here, never typed: a patch's is `rpp::fingerprint` (`fp2:`) over its text; a performance's
//! is `capture::perf_fingerprint` of its `enth.perf/1` (the receipt's own `fingerprints.perf` for a receipt); a clip's
//! is FNV-1a 64 of its bytes. An `enth.audition/2` or `enth.rpp-audition/2` (to /4) manifest fills the takes, clips,
//! performance and excerpt.
//!
//! **One fingerprint per patch** (lane FIX, 2026-12-15). `enth rpp`'s fingerprint leaves out the values of the host
//! parameters automation drives in the instance (REAPER puts the envelope's value at the edit cursor there), so a
//! patch heard in such an instance has the fingerprint `rpp list`, `rpp export`, the receipt, `rpp audition`'s record,
//! `rpp check` and the live actions' exchange record all give it, and a patch file on its own (nothing driven) has its
//! own. An entry from an `enth rpp audition` manifest keeps the record's fingerprints and the parameters they leave
//! out (`host_params`, `enth.journal-entry/2`), and a lookup by patch FILE takes the file's fingerprint in each take's
//! context, as `rpp check` does. Before, the lookup took the file's own and missed the take (lane DOC's finding). An
//! entry of version 1 from such a manifest has no `host_params`: they come from its manifest's instance, else from
//! the instances of its project, so it is still found.
//!
//! **Errors:** exit 2 `usage`, `no_choice`, `empty_reason`, `bad_tag`, `bad_at`, `bad_excerpt`, `bad_time`, `same_take`,
//! `nothing_to_find`, `bad_limit`, `duplicate_entry`, `already_withdrawn`; exit 3 `unknown_label`, `unknown_entry`,
//! `bad_manifest`, plus a patch's own codes; exit 4 `write_failed`; exit 5 `file_not_found`.

use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::audition::parse_clock;
use super::rpp_audition::read_performance;
use super::{Reply, Res};
use crate::capture::perf_fingerprint;
use crate::error::{self, CliError};
use crate::out::round4;
use crate::patchio;
use crate::rpp;
use crate::schema::{
    AuditionOut, JournalAddOut, JournalClip, JournalDamage, JournalEntry, JournalExcerpt,
    JournalFileOut, JournalForgetOut, JournalListOut, JournalPatch, JournalPerformance, JournalRow,
    JournalShowOut, JournalSource, JournalTake, JournalWithdraw, RppAuditionOut, ids,
};

/// The journal's default file name.
pub const DEFAULT_FILE: &str = "enth-journal.jsonl";
/// Entries listed unless `--limit` says otherwise.
const DEFAULT_LIMIT: usize = 20;
/// The longest tag.
const MAX_TAG: usize = 32;

/// `enth journal`'s arguments.
#[derive(Clone, Debug, PartialEq, clap::Args)]
pub struct Args {
    /// The journal file (default: `enth-journal.jsonl` in the current folder, beside the project for `add --project`).
    #[arg(long, global = true, value_name = "FILE")]
    pub journal: Option<PathBuf>,
    #[command(subcommand)]
    pub cmd: Sub,
}

/// `enth journal`'s subcommands.
#[derive(Clone, Debug, PartialEq, clap::Subcommand)]
pub enum Sub {
    /// Record a decision: the take chosen, those it was chosen over, why, the passage and the fingerprints.
    Add(AddArgs),
    /// Entries newest first, filtered by tag, patch fingerprint, project or file, or a word of the reason.
    List(ListArgs),
    /// What was decided before about this patch, performance or passage: matches by fingerprint or by excerpt overlap,
    /// each with why it matches.
    Find(FindArgs),
    /// One entry in full, and whether the files it names are still there.
    Show {
        /// The entry's id (`j-…`), or a unique start of it.
        #[arg(value_name = "ID")]
        id: String,
    },
    /// Withdraw an entry: a line saying so is appended (the entry stays in the file, and out of `list`).
    Forget {
        /// The entry's id (`j-…`), or a unique start of it.
        #[arg(value_name = "ID")]
        id: String,
        /// Why.
        #[arg(long, value_name = "TEXT")]
        reason: Option<String>,
        /// The time to record (UTC, `2026-12-15T09:30:00Z`; default now): for scripts and tests.
        #[arg(long, value_name = "TIME")]
        at: Option<String>,
    },
}

/// `enth journal add`.
#[derive(Clone, Debug, PartialEq, clap::Args)]
pub struct AddArgs {
    /// An `enth audition --out` manifest (`audition.json`), an `enth rpp audition --out` one (`rpp-audition.json`), or
    /// the folder holding it: the takes, clips, performance and passage come from it.
    #[arg(long, value_name = "MANIFEST")]
    pub from: Option<PathBuf>,
    /// The take chosen: with `--from` a label (a clip's, or a patch's for `rpp audition`); without, patch and sound
    /// files joined by commas (`.json` is a patch, anything else a clip).
    #[arg(long, value_name = "LABEL|FILE[,FILE]")]
    pub prefer: Option<String>,
    /// A take it was chosen over (repeat). With `--from` and none given: every other take except a reference.
    #[arg(long, value_name = "LABEL|FILE[,FILE]")]
    pub reject: Vec<String>,
    /// Why it won, in your own words.
    #[arg(long, value_name = "TEXT")]
    pub reason: String,
    /// A tag (repeat, or comma-separated): lower case, digits, `-` and `_`.
    #[arg(long, value_name = "TAG")]
    pub tag: Vec<String>,
    /// The REAPER project the passage is in (overrides the manifest's); the journal goes beside it unless `--journal`.
    #[arg(long, value_name = "PROJECT.rpp")]
    pub project: Option<PathBuf>,
    /// The sound file the passage is in.
    #[arg(long, value_name = "FILE", conflicts_with = "project")]
    pub file: Option<PathBuf>,
    /// Where the passage starts (`12.5`, `800ms`, `2:42`).
    #[arg(long, value_name = "TIME")]
    pub start: Option<String>,
    /// How long it is.
    #[arg(long, value_name = "TIME")]
    pub len: Option<String>,
    /// The performance the takes were made against: a receipt (`enth perf from-reaper`'s) or an `enth.perf/1` file.
    #[arg(long, value_name = "RECEIPT.json|PERF.json")]
    pub performance: Option<PathBuf>,
    /// The time to record (UTC, `2026-12-15T09:30:00Z`; default now): for scripts and tests.
    #[arg(long, value_name = "TIME")]
    pub at: Option<String>,
}

/// `enth journal list`.
#[derive(Clone, Debug, PartialEq, Eq, clap::Args)]
pub struct ListArgs {
    /// Only entries with this tag (repeat: all of them).
    #[arg(long, value_name = "TAG")]
    pub tag: Vec<String>,
    /// Only entries whose preferred or rejected patch is this one: a fingerprint (`fp2:…`, or its first 8 or more
    /// digits) or a patch file.
    #[arg(long, value_name = "fp2:…|FILE")]
    pub patch: Option<String>,
    /// Only entries about this project.
    #[arg(long, value_name = "PROJECT.rpp")]
    pub project: Option<PathBuf>,
    /// Only entries naming this file (a passage, a patch or a clip).
    #[arg(long, value_name = "FILE")]
    pub file: Option<PathBuf>,
    /// Only entries whose reason holds this text (any case).
    #[arg(long, value_name = "TEXT")]
    pub text: Option<String>,
    /// At most this many (default 20).
    #[arg(long, value_name = "N")]
    pub limit: Option<usize>,
    /// Print each whole entry, not the compact row.
    #[arg(long)]
    pub full: bool,
    /// Include withdrawn entries.
    #[arg(long)]
    pub withdrawn: bool,
}

/// `enth journal find`.
#[derive(Clone, Debug, PartialEq, Eq, clap::Args)]
pub struct FindArgs {
    /// A patch: its fingerprint (`fp2:…`) or the file (fingerprinted here).
    #[arg(long, value_name = "fp2:…|FILE")]
    pub patch: Option<String>,
    /// A performance: a receipt or an `enth.perf/1` file (fingerprinted here).
    #[arg(long, value_name = "RECEIPT.json|PERF.json")]
    pub performance: Option<PathBuf>,
    /// A project: entries about it whose passage overlaps `--start`/`--len` (any passage without them).
    #[arg(long, value_name = "PROJECT.rpp")]
    pub project: Option<PathBuf>,
    /// A sound file, likewise.
    #[arg(long, value_name = "FILE", conflicts_with = "project")]
    pub file: Option<PathBuf>,
    /// The passage's start.
    #[arg(long, value_name = "TIME")]
    pub start: Option<String>,
    /// The passage's length.
    #[arg(long, value_name = "TIME")]
    pub len: Option<String>,
    /// At most this many (default 20).
    #[arg(long, value_name = "N")]
    pub limit: Option<usize>,
    /// Print each whole entry, not the compact row.
    #[arg(long)]
    pub full: bool,
}

/// Run `enth journal`.
pub fn run(args: &Args) -> Res {
    match &args.cmd {
        Sub::Add(a) => add(args.journal.as_deref(), a),
        Sub::List(a) => list(args.journal.as_deref(), a),
        Sub::Find(a) => find(args.journal.as_deref(), a),
        Sub::Show { id } => show(args.journal.as_deref(), id),
        Sub::Forget { id, reason, at } => forget(
            args.journal.as_deref(),
            id,
            reason.as_deref(),
            at.as_deref(),
        ),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Time, paths, hashes

/// UTC `YYYY-MM-DDTHH:MM:SSZ` of a count of seconds since 1970 (days to civil date: H. Hinnant's algorithm).
fn format_utc(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// Now, UTC, to the second (`2026-12-15T09:30:00Z`).
pub(crate) fn now_utc() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    format_utc(i64::try_from(secs).unwrap_or(0))
}

/// `--at`, or now. The shape is checked (digits, separators and ranges), not the calendar.
fn when(at: Option<&str>) -> Result<String, CliError> {
    let Some(text) = at else {
        return Ok(now_utc());
    };
    let b = text.as_bytes();
    let digits = |from: usize, to: usize| -> Option<u32> {
        let s = text.get(from..to)?;
        s.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| s.parse().ok())
            .flatten()
    };
    let ok = b.len() == 20
        && [
            (4, b'-'),
            (7, b'-'),
            (10, b'T'),
            (13, b':'),
            (16, b':'),
            (19, b'Z'),
        ]
        .iter()
        .all(|&(i, c)| b[i] == c)
        && digits(0, 4).is_some()
        && digits(5, 7).is_some_and(|m| (1..=12).contains(&m))
        && digits(8, 10).is_some_and(|d| (1..=31).contains(&d))
        && digits(11, 13).is_some_and(|h| h < 24)
        && digits(14, 16).is_some_and(|m| m < 60)
        && digits(17, 19).is_some_and(|s| s < 60);
    if ok {
        Ok(text.to_owned())
    } else {
        Err(error::usage(
            "bad_at",
            format!("--at {text:?} is not a UTC time"),
            "write it as 2026-12-15T09:30:00Z, or leave --at out for now",
        ))
    }
}

fn cwd() -> PathBuf {
    std::env::current_dir().unwrap_or_default()
}

/// `p` made absolute against the current folder, with `.` and `..` folded away (no symlinks resolved, no disk access).
fn lexical(p: &Path) -> PathBuf {
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        cwd().join(p)
    };
    let mut out = PathBuf::new();
    for c in abs.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// A path as the journal records it (F10): relative to the journal's folder `dir`, with `..` for a file outside it;
/// when no relative path exists (another drive or root), as typed, made absolute when it was relative.
fn stored(dir: &Path, p: &Path) -> String {
    let abs = lexical(p);
    match relative(&lexical(dir), &abs) {
        Some(r) => r.display().to_string(),
        None if p.is_absolute() => p.display().to_string(),
        None => abs.display().to_string(),
    }
}

/// `to` relative to the folder `from` (both absolute, `.` and `..` folded): `..` for each of `from`'s folders past
/// the part they share, then the rest of `to` (`.` for `from` itself). `None` when they do not share a root (a drive
/// or a share on Windows).
fn relative(from: &Path, to: &Path) -> Option<PathBuf> {
    fn root(p: &Path) -> Vec<Component<'_>> {
        p.components()
            .take_while(|c| matches!(c, Component::Prefix(_) | Component::RootDir))
            .collect()
    }
    if root(from).is_empty() || root(from) != root(to) {
        return None;
    }
    let (f, t): (Vec<Component<'_>>, Vec<Component<'_>>) =
        (from.components().collect(), to.components().collect());
    let shared = f.iter().zip(&t).take_while(|(a, b)| a == b).count();
    let mut out = PathBuf::new();
    for _ in shared..f.len() {
        out.push("..");
    }
    for c in &t[shared..] {
        out.push(c.as_os_str());
    }
    if out.as_os_str().is_empty() {
        out.push(".");
    }
    Some(out)
}

/// Whether a recorded path leads where `query` (made absolute and folded, [`lexical`]) does: a relative one from the
/// journal's folder `dir`, an absolute one (an entry from before 2026-12-15, F10) as it is.
fn same_place(dir: &Path, recorded: &str, query: &Path) -> bool {
    lexical(&resolved(dir, recorded)).as_path() == query
}

/// A recorded path on disk now.
fn resolved(dir: &Path, text: &str) -> PathBuf {
    let p = Path::new(text);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        dir.join(p)
    }
}

/// The journal's own folder.
fn journal_dir(journal: &Path) -> PathBuf {
    journal
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(cwd, Path::to_path_buf)
}

fn file_hash(bytes: &[u8]) -> String {
    format!("{}{:016x}", rpp::FNV1A64, rpp::fnv1a64_of(bytes))
}

/// The same, quietly: none when the file is missing or not a patch.
fn soft_fingerprint(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let (patch, _) = patchio::parse(&bytes, &patchio::show(path)).ok()?;
    Some(rpp::fingerprint(&patch.to_json(), &[]))
}

// ---------------------------------------------------------------------------------------------------------------
// The file

/// What the journal holds.
struct Journal {
    /// Entries in file order.
    entries: Vec<JournalEntry>,
    /// Withdrawals by the entry's id (the first one counts).
    withdrawn: BTreeMap<String, JournalWithdraw>,
    damaged: Vec<JournalDamage>,
}

fn read_journal(path: &Path) -> Result<Journal, CliError> {
    let bytes = std::fs::read(path).map_err(|e| {
        let shown = patchio::show(path);
        if e.kind() == std::io::ErrorKind::NotFound {
            CliError::new(
                error::EXIT_NOT_FOUND,
                "file_not_found",
                format!("no journal at {shown}"),
                "`enth journal add --prefer v2.patch.json --reason \"…\"` starts one; --journal FILE names another",
            )
            .in_file(shown)
        } else {
            error::not_found(&shown, &e)
        }
    })?;
    let mut damaged: Vec<JournalDamage> = Vec::new();
    let mut bad = |line: usize, why: String| damaged.push(JournalDamage { line, why });
    let mut entries: Vec<JournalEntry> = Vec::new();
    let mut withdrawn = BTreeMap::new();
    for (i, raw) in bytes.split(|b| *b == b'\n').enumerate() {
        let n = i + 1;
        let Ok(text) = std::str::from_utf8(raw) else {
            bad(n, "not UTF-8 text".to_owned());
            continue;
        };
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let v: serde_json::Value = match serde_json::from_str(text) {
            Ok(v) => v,
            Err(e) => {
                bad(n, format!("not JSON: {e}"));
                continue;
            }
        };
        match v.get("schema").and_then(serde_json::Value::as_str) {
            Some(ids::JOURNAL_ENTRY | ids::JOURNAL_ENTRY_1) => {
                match serde_json::from_value::<JournalEntry>(v) {
                    Ok(e) if entries.iter().any(|x| x.id == e.id) => {
                        bad(n, format!("a second entry with the id {}", e.id));
                    }
                    Ok(e) => entries.push(e),
                    Err(e) => bad(n, format!("not a journal entry: {e}")),
                }
            }
            Some(ids::JOURNAL_WITHDRAW) => match serde_json::from_value::<JournalWithdraw>(v) {
                Ok(w) => {
                    withdrawn.entry(w.id.clone()).or_insert(w);
                }
                Err(e) => bad(n, format!("not a withdrawal: {e}")),
            },
            Some(other) => bad(
                n,
                format!("schema {other} is not one this enth reads (a newer enth wrote it?)"),
            ),
            None => bad(n, "no schema".to_owned()),
        }
    }
    Ok(Journal {
        entries,
        withdrawn,
        damaged,
    })
}

/// Append one line: an exclusive lock, a new line first when the file does not end in one (a torn write), one write.
///
/// One handle does all of it (F11 of the second review, 2026-12-15). On Windows `lock` is `LockFileEx`, exclusive over
/// the whole file, and Windows refuses a read through any other handle of a locked region, even one of this process:
/// the last byte used to be read through a second handle, so every `add` and `forget` on a journal that was not empty
/// failed there with `write_failed`. The handle is opened to read and to append: the read seeks to the last byte, and
/// a write in append mode still goes to the end of the file wherever the read left the cursor (`O_APPEND` on Unix,
/// `FILE_APPEND_DATA` without `FILE_WRITE_DATA` on Windows). The bytes written are the same as before; the journal
/// tests check them on Linux. Built for Windows by construction, not run there.
fn append(path: &Path, line: &str) -> Result<(), CliError> {
    let shown = patchio::show(path);
    let io = |e: std::io::Error| error::write_failed(&shown, &e);
    let mut f = OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(path)
        .map_err(io)?;
    f.lock().map_err(io)?;
    let result = (|| {
        let len = f.metadata()?.len();
        let mut text = String::new();
        if len > 0 {
            f.seek(SeekFrom::End(-1))?;
            let mut last = [0u8];
            f.read_exact(&mut last)?;
            if last[0] != b'\n' {
                text.push('\n');
            }
        }
        text.push_str(line);
        text.push('\n');
        f.write_all(text.as_bytes())?;
        f.flush()
    })();
    let _ = f.unlock();
    result.map_err(io)
}

/// The journal to read: `--journal`, else the current folder's, else (given a project) the one beside it.
fn read_path(journal: Option<&Path>, project: Option<&Path>) -> PathBuf {
    if let Some(j) = journal {
        return j.to_path_buf();
    }
    let here = PathBuf::from(DEFAULT_FILE);
    if !here.exists()
        && let Some(p) = project
        && let Some(dir) = p.parent()
    {
        let beside = dir.join(DEFAULT_FILE);
        if beside.exists() {
            return beside;
        }
    }
    here
}

// ---------------------------------------------------------------------------------------------------------------
// add

/// A take of a manifest: what it is called, what it is, and the clip labels it answers to.
struct ManifestTake {
    label: String,
    patch: Option<JournalPatch>,
    clips: Vec<(String, JournalClip)>,
    reference: bool,
}

impl ManifestTake {
    fn take(&self) -> JournalTake {
        JournalTake {
            label: self.label.clone(),
            patch: self.patch.clone(),
            clips: self.clips.iter().map(|(_, c)| c.clone()).collect(),
        }
    }
}

struct Manifest {
    takes: Vec<ManifestTake>,
    performance: Option<JournalPerformance>,
    excerpt: Option<JournalExcerpt>,
    source: JournalSource,
}

/// A clip's recording: its path where the journal keeps paths, and its hash when the file is there.
fn clip_of(dir: &Path, base: &Path, file: &str, notes: &mut Vec<String>) -> JournalClip {
    let given = Path::new(file);
    let on_disk = if given.exists() {
        given.to_path_buf()
    } else {
        base.join(file)
    };
    let hash = std::fs::read(&on_disk).ok().map(|b| file_hash(&b));
    if hash.is_none() {
        notes.push(format!(
            "{} is not there: its hash is not recorded",
            on_disk.display()
        ));
    }
    JournalClip {
        file: stored(dir, &on_disk),
        hash,
    }
}

fn read_manifest(path: &Path, dir: &Path, notes: &mut Vec<String>) -> Result<Manifest, CliError> {
    let file = if path.is_dir() {
        let rpp = path.join(super::rpp_audition::RECORD);
        if rpp.exists() {
            rpp
        } else {
            path.join("audition.json")
        }
    } else {
        path.to_path_buf()
    };
    let bytes = patchio::read_bytes(&file)?;
    let shown = patchio::show(&file);
    let bad = |why: String| {
        error::invalid(
            "bad_manifest",
            format!("{shown}: {why}"),
            "give an enth audition --out manifest (audition.json), an enth rpp audition one (rpp-audition.json), or their folder",
        )
        .in_file(shown.clone())
    };
    let v: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| bad(format!("not JSON: {e}")))?;
    let schema = v
        .get("schema")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_owned();
    let base = file
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(cwd, Path::to_path_buf);
    let source = JournalSource {
        manifest: stored(dir, &file),
        schema: schema.clone(),
    };
    match schema.as_str() {
        ids::AUDITION => {
            let a: AuditionOut = serde_json::from_value(v).map_err(|e| bad(e.to_string()))?;
            let mut takes = Vec::new();
            let mut performance = None;
            let mut excerpt = None;
            for c in &a.clips {
                let patch = (c.source.kind == "patch").then(|| {
                    let on_disk = c.source.file.as_deref().map(|f| {
                        if Path::new(f).exists() {
                            PathBuf::from(f)
                        } else {
                            base.join(f)
                        }
                    });
                    let fingerprint = on_disk.as_deref().and_then(soft_fingerprint);
                    if fingerprint.is_none() {
                        notes.push(format!(
                            "{}: no patch fingerprint (the patch file is not there or is not a patch)",
                            c.label
                        ));
                    }
                    JournalPatch {
                        file: on_disk.as_deref().map(|p| stored(dir, p)),
                        fingerprint,
                        host_params: Vec::new(),
                    }
                });
                if performance.is_none()
                    && let Some(p) = &c.source.perf
                {
                    performance = Some(JournalPerformance {
                        fingerprint: perf_fingerprint(p),
                        from: "manifest".to_owned(),
                        file: None,
                    });
                }
                if excerpt.is_none() && c.source.kind == "audio" {
                    excerpt = c.source.file.as_deref().map(|f| JournalExcerpt {
                        project: None,
                        file: Some(stored(dir, &resolved_in(&base, f))),
                        start_s: c.start_s,
                        length_s: Some(a.window_s),
                    });
                }
                let clips = c
                    .file
                    .as_deref()
                    .map(|f| vec![(c.label.clone(), clip_of(dir, &base, f, notes))])
                    .unwrap_or_default();
                takes.push(ManifestTake {
                    label: c.label.clone(),
                    patch,
                    clips,
                    reference: c.source.signal == "reference",
                });
            }
            Ok(Manifest {
                takes,
                performance,
                excerpt,
                source,
            })
        }
        ids::RPP_AUDITION | ids::RPP_AUDITION_3 | ids::RPP_AUDITION_2 => {
            let a: RppAuditionOut = serde_json::from_value(v).map_err(|e| bad(e.to_string()))?;
            // The record's fingerprints are the instance's: they leave out what its automation drives.
            let host_params = rpp::driven_from_names(&a.instance.host_driven);
            let takes = a
                .patches
                .iter()
                .map(|p| ManifestTake {
                    label: p.label.clone(),
                    patch: Some(JournalPatch {
                        file: p
                            .file
                            .as_deref()
                            .map(|f| stored(dir, &resolved_in(&base, f))),
                        fingerprint: Some(p.fingerprint.clone()),
                        host_params: host_params.clone(),
                    }),
                    clips: a
                        .clips
                        .iter()
                        .filter(|c| c.patch == p.label)
                        .map(|c| (c.label.clone(), clip_of(dir, &base, &c.file, notes)))
                        .collect(),
                    reference: false,
                })
                .collect();
            let project = PathBuf::from(&a.project);
            Ok(Manifest {
                takes,
                performance: a.performance.as_ref().map(|p| JournalPerformance {
                    fingerprint: p.fingerprint.clone(),
                    from: p.from.clone(),
                    file: Some(stored(dir, &resolved_in(&base, &p.file))),
                }),
                excerpt: Some(JournalExcerpt {
                    project: Some(stored(dir, &project)),
                    file: None,
                    start_s: a.span.start_s,
                    length_s: Some(a.span.end_s - a.span.start_s),
                }),
                source,
            })
        }
        "" => Err(bad("no schema".to_owned())),
        other => Err(bad(format!(
            "its schema is {other}: not enth.audition/2 or enth.rpp-audition/2 to /4"
        ))),
    }
}

/// A path a manifest wrote: as given when it exists from here, else beside the manifest.
fn resolved_in(base: &Path, f: &str) -> PathBuf {
    let p = Path::new(f);
    if p.is_absolute() || p.exists() {
        p.to_path_buf()
    } else {
        base.join(f)
    }
}

/// The take a label names: a take's own label, else one clip of a take (a take then holding just that clip).
fn pick(m: &Manifest, label: &str) -> Result<JournalTake, CliError> {
    if let Some(t) = m.takes.iter().find(|t| t.label == label) {
        return Ok(t.take());
    }
    for t in &m.takes {
        if let Some((_, c)) = t.clips.iter().find(|(l, _)| l == label) {
            return Ok(JournalTake {
                label: label.to_owned(),
                patch: t.patch.clone(),
                clips: vec![c.clone()],
            });
        }
    }
    let known: Vec<String> = m
        .takes
        .iter()
        .flat_map(|t| {
            std::iter::once(t.label.clone()).chain(t.clips.iter().map(|(l, _)| l.clone()))
        })
        .collect();
    let mut known_unique = known.clone();
    known_unique.dedup();
    Err(error::invalid(
        "unknown_label",
        format!("the manifest has no take or clip labelled {label:?}"),
        "name one of the manifest's labels (`known`)",
    )
    .suggest(error::nearest(label, known.iter().map(String::as_str)))
    .known(known_unique))
}

/// A take from files given by hand: `.json` is a patch, anything else a clip.
fn hand_take(dir: &Path, spec: &str) -> Result<JournalTake, CliError> {
    let mut patch = None;
    let mut clips = Vec::new();
    let mut label = None;
    for f in spec.split(',').map(str::trim).filter(|f| !f.is_empty()) {
        let p = Path::new(f);
        let bytes = patchio::read_bytes(p)?;
        let name = p
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let stem = name
            .strip_suffix(".patch.json")
            .or_else(|| name.rsplit_once('.').map(|(s, _)| s))
            .unwrap_or(&name)
            .to_owned();
        label.get_or_insert(stem);
        if p.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        {
            let (parsed, _) = patchio::parse(&bytes, f)?;
            patch = Some(JournalPatch {
                file: Some(stored(dir, p)),
                fingerprint: Some(rpp::fingerprint(&parsed.to_json(), &[])),
                host_params: Vec::new(),
            });
        } else {
            clips.push(JournalClip {
                file: stored(dir, p),
                hash: Some(file_hash(&bytes)),
            });
        }
    }
    let label = label.ok_or_else(|| {
        error::usage(
            "usage",
            "an empty take",
            "give files: --prefer v2.patch.json,v2.wav",
        )
    })?;
    Ok(JournalTake {
        label,
        patch,
        clips,
    })
}

fn tags_of(raw: &[String]) -> Result<Vec<String>, CliError> {
    let mut out: Vec<String> = Vec::new();
    for t in raw.iter().flat_map(|r| r.split(',')) {
        let t = t.trim().to_ascii_lowercase();
        if t.is_empty() {
            continue;
        }
        let ok = t.len() <= MAX_TAG
            && t.starts_with(|c: char| c.is_ascii_alphanumeric())
            && t.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
        if !ok {
            return Err(error::usage(
                "bad_tag",
                format!("tag {t:?} is not lower case letters, digits, - or _ (at most {MAX_TAG})"),
                "use short tags like edge, gap, vocal-bus",
            ));
        }
        out.push(t);
    }
    out.sort();
    out.dedup();
    Ok(out)
}

fn time_flag(name: &str, text: &str) -> Result<f64, CliError> {
    parse_clock(text).ok_or_else(|| {
        error::usage(
            "bad_time",
            format!("{name} {text:?} is not a time"),
            "write seconds (12.5), milliseconds (800ms) or minutes and seconds (2:42)",
        )
    })
}

/// The passage: the manifest's, changed by what the flags say.
fn excerpt_of(
    dir: &Path,
    a: &AddArgs,
    from_manifest: Option<JournalExcerpt>,
) -> Result<Option<JournalExcerpt>, CliError> {
    let start = a
        .start
        .as_deref()
        .map(|t| time_flag("--start", t))
        .transpose()?;
    let len = a
        .len
        .as_deref()
        .map(|t| time_flag("--len", t))
        .transpose()?;
    if len.is_some_and(|l| l <= 0.0) {
        return Err(error::usage(
            "bad_excerpt",
            "--len must be longer than 0",
            "give the passage's length: --len 4",
        ));
    }
    let place = a.project.is_some() || a.file.is_some();
    match (place, from_manifest) {
        (true, _) => Ok(Some(JournalExcerpt {
            project: a.project.as_deref().map(|p| stored(dir, p)),
            file: a.file.as_deref().map(|p| stored(dir, p)),
            start_s: start.unwrap_or(0.0),
            length_s: len,
        })),
        (false, Some(mut e)) => {
            if let Some(s) = start {
                e.start_s = s;
            }
            if len.is_some() {
                e.length_s = len;
            }
            Ok(Some(e))
        }
        (false, None) if start.is_some() || len.is_some() => Err(error::usage(
            "bad_excerpt",
            "--start and --len need the passage's --project or --file",
            "add --project PROJECT.rpp or --file SOUND.wav",
        )),
        (false, None) => Ok(None),
    }
}

fn add(journal: Option<&Path>, a: &AddArgs) -> Res {
    if a.reason.trim().is_empty() {
        return Err(error::usage(
            "empty_reason",
            "the reason is empty",
            "say what made the difference: --reason \"more edge in the gap, less under the singer\"",
        ));
    }
    let at = when(a.at.as_deref())?;
    let tags = tags_of(&a.tag)?;
    // Where the journal is decides how paths are recorded, so it is settled first (the manifest's project counts).
    let preview_project = match (&a.project, &a.from) {
        (Some(p), _) => Some(p.clone()),
        (None, Some(m)) => peek_project(m),
        (None, None) => None,
    };
    let path = journal.map_or_else(
        || {
            preview_project
                .as_deref()
                .and_then(Path::parent)
                .filter(|p| !p.as_os_str().is_empty())
                .map_or_else(|| PathBuf::from(DEFAULT_FILE), |p| p.join(DEFAULT_FILE))
        },
        Path::to_path_buf,
    );
    let dir = journal_dir(&path);
    let mut notes = Vec::new();
    let Some(prefer) = a.prefer.as_deref() else {
        return Err(error::usage(
            "no_choice",
            "no take chosen",
            "name the take you chose: --prefer LABEL (with --from MANIFEST) or --prefer v2.patch.json,v2.wav",
        ));
    };
    let (preferred, rejected, manifest) = if let Some(from) = &a.from {
        let m = read_manifest(from, &dir, &mut notes)?;
        let preferred = pick(&m, prefer)?;
        let rejected = if a.reject.is_empty() {
            let others: Vec<JournalTake> = m
                .takes
                .iter()
                .filter(|t| !t.reference && t.label != preferred.label)
                .filter(|t| !t.clips.iter().any(|(l, _)| *l == preferred.label))
                .map(ManifestTake::take)
                .collect();
            if m.takes.iter().any(|t| t.reference) {
                notes.push(
                    "a reference clip is the target, not an alternative: it is not recorded as rejected"
                        .to_owned(),
                );
            }
            others
        } else {
            a.reject
                .iter()
                .map(|l| pick(&m, l))
                .collect::<Result<Vec<_>, _>>()?
        };
        (preferred, rejected, Some(m))
    } else {
        let preferred = hand_take(&dir, prefer)?;
        let rejected = a
            .reject
            .iter()
            .map(|s| hand_take(&dir, s))
            .collect::<Result<Vec<_>, _>>()?;
        (preferred, rejected, None)
    };
    if rejected.contains(&preferred) {
        return Err(error::usage(
            "same_take",
            format!(
                "{:?} is both the take chosen and one rejected",
                preferred.label
            ),
            "reject only the alternatives",
        ));
    }
    let performance = match &a.performance {
        Some(p) => {
            let p = read_performance(p, None)?;
            Some(JournalPerformance {
                fingerprint: p.fingerprint,
                from: p.from,
                file: Some(stored(&dir, Path::new(&p.file))),
            })
        }
        None => manifest.as_ref().and_then(|m| m.performance.clone()),
    };
    let excerpt = excerpt_of(&dir, a, manifest.as_ref().and_then(|m| m.excerpt.clone()))?;
    let source = manifest.map(|m| m.source);
    let mut entry = JournalEntry {
        schema: ids::JOURNAL_ENTRY.to_owned(),
        id: String::new(),
        at,
        reason: a.reason.trim().to_owned(),
        tags,
        preferred,
        rejected,
        excerpt,
        performance,
        source,
    };
    let body = serde_json::to_string(&entry).unwrap_or_else(|e| unreachable!("{e}"));
    entry.id = format!(
        "j-{:010x}",
        rpp::fnv1a64_of(body.as_bytes()) & 0xff_ffff_ffff
    );
    if path.exists()
        && read_journal(&path)?
            .entries
            .iter()
            .any(|e| e.id == entry.id)
    {
        return Err(error::usage(
            "duplicate_entry",
            format!(
                "{} is already in the journal (the same decision at the same second)",
                entry.id
            ),
            "nothing was written",
        ));
    }
    let line = serde_json::to_string(&entry).unwrap_or_else(|e| unreachable!("{e}"));
    append(&path, &line)?;
    let hint = format!(
        "recorded {}; `enth journal list` shows it, `enth journal find --patch {}` finds it later",
        entry.id,
        entry
            .preferred
            .patch
            .as_ref()
            .and_then(|p| p.fingerprint.as_deref())
            .unwrap_or("fp2:…")
    );
    let out = JournalAddOut {
        schema: ids::JOURNAL_ADD.to_owned(),
        journal: patchio::show(&path),
        entry,
        notes,
        hint,
    };
    Ok(Reply::exact(&out))
}

/// The project a manifest names, read quietly (only to find where the journal goes).
fn peek_project(manifest: &Path) -> Option<PathBuf> {
    let file = if manifest.is_dir() {
        manifest.join(super::rpp_audition::RECORD)
    } else {
        manifest.to_path_buf()
    };
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    matches!(
        v.get("schema")?.as_str()?,
        ids::RPP_AUDITION | ids::RPP_AUDITION_3 | ids::RPP_AUDITION_2
    )
    .then(|| v.get("project")?.as_str().map(PathBuf::from))
    .flatten()
}

// ---------------------------------------------------------------------------------------------------------------
// list, find, show, forget

fn excerpt_text(e: &JournalExcerpt) -> String {
    let place = e.project.as_deref().or(e.file.as_deref()).unwrap_or("?");
    match e.length_s {
        Some(l) => format!("{place} @{}s +{}s", round4(e.start_s), round4(l)),
        None => format!("{place} @{}s", round4(e.start_s)),
    }
}

fn row(e: &JournalEntry, withdrawn: bool, why: Vec<String>, full: bool) -> JournalRow {
    JournalRow {
        id: e.id.clone(),
        at: e.at.clone(),
        tags: e.tags.clone(),
        reason: e.reason.clone(),
        preferred: e.preferred.label.clone(),
        patch: e
            .preferred
            .patch
            .as_ref()
            .and_then(|p| p.fingerprint.clone()),
        rejected: e.rejected.iter().map(|t| t.label.clone()).collect(),
        excerpt: e.excerpt.as_ref().map(excerpt_text),
        withdrawn,
        why,
        entry: full.then(|| e.clone()),
    }
}

/// Entries newest first: by their time, later lines first among equal times.
fn newest_first(j: &Journal) -> Vec<&JournalEntry> {
    let mut v: Vec<&JournalEntry> = j.entries.iter().rev().collect();
    v.sort_by(|a, b| b.at.cmp(&a.at));
    v
}

fn all_takes(e: &JournalEntry) -> impl Iterator<Item = (bool, &JournalTake)> {
    std::iter::once((true, &e.preferred)).chain(e.rejected.iter().map(|t| (false, t)))
}

/// A `--patch` argument: a fingerprint (or the start of one), or a patch file, whose fingerprint is taken in each
/// take's own context (the host parameters its fingerprint left out).
struct PatchQuery {
    /// The fingerprint given, or the file's own (nothing driven).
    fp: String,
    /// The file's patch text (`Patch::to_json`), when a file was given.
    text: Option<String>,
}

/// A `--patch` argument as a fingerprint (or the start of one: 8 digits or more), or a patch file.
fn patch_query(arg: &str) -> Result<PatchQuery, CliError> {
    if arg.starts_with(rpp::FP2) || rpp::fingerprint_scheme(arg).is_some() {
        if rpp::fingerprint_scheme(arg).is_none() && arg.len() < rpp::FP2.len() + 8 {
            return Err(error::usage(
                "usage",
                format!("{arg:?} is too short for a fingerprint"),
                "give the whole fingerprint, or its first 8 digits or more: fp2:85944171",
            ));
        }
        Ok(PatchQuery {
            fp: arg.to_owned(),
            text: None,
        })
    } else {
        let (patch, _) = patchio::load(Path::new(arg))?;
        let text = patch.to_json();
        Ok(PatchQuery {
            fp: rpp::fingerprint(&text, &[]),
            text: Some(text),
        })
    }
}

/// The host-parameter sets a take's fingerprint may leave out: its own `host_params`; for one without, nothing, and
/// for a version 1 entry, also `legacy`'s.
fn contexts(p: &JournalPatch, legacy: &[Vec<usize>]) -> Vec<Vec<usize>> {
    if p.host_params.is_empty() {
        std::iter::once(Vec::new())
            .chain(legacy.iter().cloned())
            .collect()
    } else {
        vec![p.host_params.clone()]
    }
}

/// For an entry of version 1 filled from an `enth rpp audition` manifest (which recorded the instance's fingerprints but
/// not what they leave out): the host parameters its manifest's instance had driven, else, with the manifest gone,
/// those of each instance of its project now. Nothing for any other entry.
fn legacy_contexts(e: &JournalEntry, dir: &Path) -> Vec<Vec<usize>> {
    let Some(src) = e.source.as_ref().filter(|s| {
        e.schema == ids::JOURNAL_ENTRY_1
            && matches!(
                s.schema.as_str(),
                ids::RPP_AUDITION | ids::RPP_AUDITION_3 | ids::RPP_AUDITION_2
            )
    }) else {
        return Vec::new();
    };
    if let Ok(bytes) = std::fs::read(resolved(dir, &src.manifest))
        && let Ok(a) = serde_json::from_slice::<RppAuditionOut>(&bytes)
    {
        return vec![rpp::driven_from_names(&a.instance.host_driven)];
    }
    let mut sets: Vec<Vec<usize>> = e
        .excerpt
        .as_ref()
        .and_then(|x| x.project.as_deref())
        .and_then(|p| super::rpp::read(&resolved(dir, p)).ok())
        .map(|p| p.instances.into_iter().map(|i| i.driven).collect())
        .unwrap_or_default();
    sets.sort();
    sets.dedup();
    sets
}

/// Whether a take's patch is the one asked for: its fingerprint starts with the one given, or it is the file's
/// fingerprint in one of the take's contexts.
fn patch_matches(q: &PatchQuery, p: &JournalPatch, legacy: &[Vec<usize>]) -> bool {
    let Some(have) = p.fingerprint.as_deref() else {
        return false;
    };
    have.starts_with(&q.fp)
        || q.text.as_deref().is_some_and(|t| {
            contexts(p, legacy)
                .iter()
                .any(|d| !d.is_empty() && rpp::fingerprint(t, d) == have)
        })
}

/// [`legacy_contexts`] when a patch FILE is looked up (a fingerprint given needs none).
fn legacy_for(q: Option<&PatchQuery>, e: &JournalEntry, dir: &Path) -> Vec<Vec<usize>> {
    if q.is_some_and(|q| q.text.is_some()) {
        legacy_contexts(e, dir)
    } else {
        Vec::new()
    }
}

fn limit_of(n: Option<usize>) -> Result<usize, CliError> {
    match n {
        Some(0) => Err(error::usage(
            "bad_limit",
            "--limit 0 lists nothing",
            "give at least 1",
        )),
        Some(n) => Ok(n),
        None => Ok(DEFAULT_LIMIT),
    }
}

fn list_out(
    path: &Path,
    j: &Journal,
    mode: &str,
    rows: Vec<JournalRow>,
    limit: usize,
    hint: String,
) -> Reply {
    let matched = rows.len();
    let out = JournalListOut {
        schema: ids::JOURNAL_LIST.to_owned(),
        journal: patchio::show(path),
        mode: mode.to_owned(),
        total: j
            .entries
            .iter()
            .filter(|e| !j.withdrawn.contains_key(&e.id))
            .count(),
        withdrawn: j
            .withdrawn
            .keys()
            .filter(|id| j.entries.iter().any(|e| &e.id == *id))
            .count(),
        matched,
        entries: rows.into_iter().take(limit).collect(),
        damaged: j.damaged.clone(),
        hint,
    };
    let mut r = Reply::exact(&out).columns(&["id", "at", "preferred", "reason"]);
    for d in &j.damaged {
        r = r.note(&format!("line {} skipped: {}", d.line, d.why));
    }
    r
}

fn list(journal: Option<&Path>, a: &ListArgs) -> Res {
    let limit = limit_of(a.limit)?;
    let path = read_path(journal, a.project.as_deref());
    let j = read_journal(&path)?;
    let dir = journal_dir(&path);
    let tags = tags_of(&a.tag)?;
    let patch = a.patch.as_deref().map(patch_query).transpose()?;
    let project = a.project.as_deref().map(lexical);
    let file = a.file.as_deref().map(lexical);
    let text = a.text.as_deref().map(str::to_lowercase);
    let rows: Vec<JournalRow> = newest_first(&j)
        .into_iter()
        .filter_map(|e| {
            let withdrawn = j.withdrawn.contains_key(&e.id);
            let keep = (a.withdrawn || !withdrawn)
                && tags.iter().all(|t| e.tags.contains(t))
                && patch.as_ref().is_none_or(|q| {
                    let legacy = legacy_for(Some(q), e, &dir);
                    all_takes(e).any(|(_, t)| {
                        t.patch
                            .as_ref()
                            .is_some_and(|x| patch_matches(q, x, &legacy))
                    })
                })
                && project.as_deref().is_none_or(|p| {
                    e.excerpt.as_ref().is_some_and(|x| {
                        x.project.as_deref().is_some_and(|r| same_place(&dir, r, p))
                    })
                })
                && file.as_deref().is_none_or(|f| names_file(e, &dir, f))
                && text
                    .as_deref()
                    .is_none_or(|t| e.reason.to_lowercase().contains(t));
            keep.then(|| row(e, withdrawn, Vec::new(), a.full))
        })
        .collect();
    let hint = if rows.is_empty() {
        "nothing matched; `enth journal list` without filters shows everything".to_owned()
    } else {
        "`enth journal show ID` gives one entry whole and whether its files are still there"
            .to_owned()
    };
    Ok(list_out(&path, &j, "list", rows, limit, hint))
}

/// An entry names the file `f` ([`lexical`]) in its passage or in any take ([`same_place`]).
fn names_file(e: &JournalEntry, dir: &Path, f: &Path) -> bool {
    let at = |r: Option<&str>| r.is_some_and(|r| same_place(dir, r, f));
    e.excerpt
        .as_ref()
        .is_some_and(|x| at(x.file.as_deref()) || at(x.project.as_deref()))
        || all_takes(e).any(|(_, t)| {
            at(t.patch.as_ref().and_then(|p| p.file.as_deref()))
                || t.clips.iter().any(|c| at(Some(c.file.as_str())))
        })
}

fn find(journal: Option<&Path>, a: &FindArgs) -> Res {
    let limit = limit_of(a.limit)?;
    let place = a.project.is_some() || a.file.is_some();
    if a.patch.is_none() && a.performance.is_none() && !place {
        return Err(error::usage(
            "nothing_to_find",
            "nothing to look up",
            "give --patch fp2:… (or a patch file), --performance FILE, or --project/--file with --start and --len",
        ));
    }
    if !place && (a.start.is_some() || a.len.is_some()) {
        return Err(error::usage(
            "bad_excerpt",
            "--start and --len need --project or --file",
            "add --project PROJECT.rpp or --file SOUND.wav",
        ));
    }
    let start = a
        .start
        .as_deref()
        .map(|t| time_flag("--start", t))
        .transpose()?;
    let len = a
        .len
        .as_deref()
        .map(|t| time_flag("--len", t))
        .transpose()?;
    let path = read_path(journal, a.project.as_deref());
    let j = read_journal(&path)?;
    let dir = journal_dir(&path);
    let patch = a.patch.as_deref().map(patch_query).transpose()?;
    let perf = a
        .performance
        .as_deref()
        .map(|p| read_performance(p, None))
        .transpose()?
        .map(|p| p.fingerprint);
    let project = a.project.as_deref().map(lexical);
    let file = a.file.as_deref().map(lexical);
    let rows: Vec<JournalRow> = newest_first(&j)
        .into_iter()
        .filter_map(|e| {
            let mut why = Vec::new();
            if let Some(q) = &patch {
                let legacy = legacy_for(Some(q), e, &dir);
                for (preferred, t) in all_takes(e) {
                    if t.patch
                        .as_ref()
                        .is_some_and(|x| patch_matches(q, x, &legacy))
                    {
                        why.push(if preferred {
                            format!("patch preferred: {}", t.label)
                        } else {
                            format!("patch rejected: {}", t.label)
                        });
                    }
                }
            }
            if let (Some(p), Some(x)) = (&perf, &e.performance)
                && x.fingerprint == *p
            {
                why.push("same performance".to_owned());
            }
            if let Some(x) = &e.excerpt {
                let at = |r: Option<&str>, q: Option<&Path>| {
                    r.zip(q).is_some_and(|(r, q)| same_place(&dir, r, q))
                };
                let same = at(x.project.as_deref(), project.as_deref())
                    || at(x.file.as_deref(), file.as_deref());
                if same {
                    let (q0, q1) = match (start, len) {
                        (Some(s), l) => (s, s + l.unwrap_or(0.0)),
                        (None, _) => (f64::NEG_INFINITY, f64::INFINITY),
                    };
                    let (e0, e1) = (x.start_s, x.start_s + x.length_s.unwrap_or(0.0));
                    let overlap = e1.min(q1) - e0.max(q0);
                    if overlap >= 0.0 {
                        why.push(if start.is_some() {
                            format!("excerpt overlaps {} s", round4(overlap))
                        } else {
                            "same project or file".to_owned()
                        });
                    }
                }
            }
            (!why.is_empty() && !j.withdrawn.contains_key(&e.id))
                .then(|| row(e, false, why, a.full))
        })
        .collect();
    let hint = if rows.is_empty() {
        "no earlier decision about this".to_owned()
    } else {
        "`enth journal show ID` gives an entry whole; its reason says what was heard".to_owned()
    };
    Ok(list_out(&path, &j, "find", rows, limit, hint))
}

/// The one live or withdrawn entry an id (or its start) names.
fn entry_by_id<'a>(j: &'a Journal, id: &str) -> Result<&'a JournalEntry, CliError> {
    let hits: Vec<&JournalEntry> = j
        .entries
        .iter()
        .filter(|e| e.id == id)
        .chain(
            j.entries
                .iter()
                .filter(|e| e.id != id && e.id.starts_with(id)),
        )
        .collect();
    match hits.as_slice() {
        [one] => Ok(one),
        [first, ..] if first.id == id => Ok(first),
        [] => Err(error::invalid(
            "unknown_entry",
            format!("no entry {id:?} in the journal"),
            "`enth journal list --withdrawn` lists every id",
        )
        .suggest(error::nearest(id, j.entries.iter().map(|e| e.id.as_str())))),
        _ => Err(error::usage(
            "usage",
            format!("{id:?} starts more than one entry"),
            "give more of the id",
        )
        .known(hits.iter().map(|e| e.id.clone()).collect())),
    }
}

/// A file's state now. `patch` holds the host-parameter sets a patch's fingerprint may leave out ([`contexts`]); `None`
/// for a clip or another file (its content hash).
fn file_state(
    dir: &Path,
    role: &str,
    file: &str,
    recorded: Option<&str>,
    patch: Option<&[Vec<usize>]>,
) -> JournalFileOut {
    let on_disk = resolved(dir, file);
    let state = match std::fs::read(&on_disk) {
        Err(_) => "missing",
        Ok(bytes) => match recorded {
            None => "unchecked",
            Some(want) => {
                let same = match patch {
                    Some(sets) => patchio::parse(&bytes, file).is_ok_and(|(p, _)| {
                        let text = p.to_json();
                        sets.iter().any(|d| rpp::fingerprint(&text, d) == want)
                    }),
                    None => file_hash(&bytes) == want,
                };
                if same { "ok" } else { "changed" }
            }
        },
    };
    JournalFileOut {
        role: role.to_owned(),
        file: file.to_owned(),
        state: state.to_owned(),
    }
}

fn show(journal: Option<&Path>, id: &str) -> Res {
    let path = read_path(journal, None);
    let j = read_journal(&path)?;
    let dir = journal_dir(&path);
    let e = entry_by_id(&j, id)?;
    let legacy = legacy_contexts(e, &dir);
    let mut files = Vec::new();
    for (preferred, t) in all_takes(e) {
        let who = if preferred {
            "preferred".to_owned()
        } else {
            format!("rejected: {}", t.label)
        };
        if let Some(p) = &t.patch
            && let Some(f) = &p.file
        {
            files.push(file_state(
                &dir,
                &format!("{who} patch"),
                f,
                p.fingerprint.as_deref(),
                Some(&contexts(p, &legacy)),
            ));
        }
        for c in &t.clips {
            files.push(file_state(
                &dir,
                &format!("{who} clip"),
                &c.file,
                c.hash.as_deref(),
                None,
            ));
        }
    }
    if let Some(x) = &e.excerpt {
        for (role, f) in [("project", &x.project), ("file", &x.file)] {
            if let Some(f) = f {
                files.push(file_state(&dir, role, f, None, None));
            }
        }
    }
    for f in &mut files {
        if f.state == "unchecked" && !f.role.ends_with("patch") && !f.role.ends_with("clip") {
            "ok".clone_into(&mut f.state);
        }
    }
    let out = JournalShowOut {
        schema: ids::JOURNAL_SHOW.to_owned(),
        journal: patchio::show(&path),
        entry: e.clone(),
        withdrawn: j.withdrawn.get(&e.id).cloned(),
        files,
        damaged: j.damaged.clone(),
    };
    Ok(Reply::exact(&out))
}

fn forget(journal: Option<&Path>, id: &str, reason: Option<&str>, at: Option<&str>) -> Res {
    let at = when(at)?;
    let path = read_path(journal, None);
    let j = read_journal(&path)?;
    let e = entry_by_id(&j, id)?;
    if j.withdrawn.contains_key(&e.id) {
        return Err(error::usage(
            "already_withdrawn",
            format!("{} is already withdrawn", e.id),
            "nothing was written",
        ));
    }
    let withdraw = JournalWithdraw {
        schema: ids::JOURNAL_WITHDRAW.to_owned(),
        id: e.id.clone(),
        at,
        reason: reason
            .map(str::trim)
            .filter(|r| !r.is_empty())
            .map(str::to_owned),
    };
    append(
        &path,
        &serde_json::to_string(&withdraw).unwrap_or_else(|e| unreachable!("{e}")),
    )?;
    let out = JournalForgetOut {
        schema: ids::JOURNAL_FORGET.to_owned(),
        journal: patchio::show(&path),
        hint: format!(
            "{} is out of `enth journal list` (`--withdrawn` shows it); its line is still in the file",
            withdraw.id
        ),
        withdraw,
    };
    Ok(Reply::exact(&out))
}

#[cfg(test)]
mod tests {
    use super::format_utc;

    #[test]
    fn utc_times() {
        assert_eq!(format_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_utc(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(format_utc(1_797_325_800), "2026-12-15T09:10:00Z");
    }
}
