//! The editor's jobs (lane UIC): what a file dropped on a card asks the shell to read, run on the shell's own thread
//! (never the editor's, never the audio thread), each the same code as the CLI command it stands for, with the
//! CLI's defaults. Messages name the file by its name alone (the card has one line for them).

use std::path::{Path, PathBuf};

use enth_analysis::snapshot::DEFAULT_TOLERANCE_CT;
use enth_analysis::units::nearest_note;

use crate::asset::{self, Sound};
use crate::bank::{self, DEFAULT_DECAY_GAP_S};
use crate::error::ImportError;
use crate::harmonics;
use crate::window::{self, DEFAULT_WINDOW_S, Window};

/// What to read from a file.
#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    /// A file dropped on an `attack` or a `grain` card: read as `enth asset add PATCH FILE --to <module>` reads it
    /// (the whole file, which must fit an asset).
    Asset { path: PathBuf },
    /// A file dropped on a profile's bars: measured as `enth spectrum FILE@START --into <id>.a` measures it (a 250 ms
    /// window, the pitch detected, a 20 ct tolerance).
    Harmonics { path: PathBuf, start_s: f64 },
    /// A file dropped on a partial table: measured as `enth spectrum FILE@START --partials <id>` measures it (the
    /// same window, then a second one 0.5 s later for the decays).
    Bank { path: PathBuf, start_s: f64 },
}

impl Job {
    /// The file it reads.
    pub fn path(&self) -> &Path {
        match self {
            Job::Asset { path } | Job::Harmonics { path, .. } | Job::Bank { path, .. } => path,
        }
    }
}

/// Which moment of a file was measured, for the status line.
#[derive(Clone, Debug, PartialEq)]
pub struct Moment {
    /// The file's name.
    pub file: String,
    /// The window's start and length (s), on the file's frames.
    pub start_s: f64,
    pub window_s: f64,
    /// The fundamental found (Hz) and its nearest note ("A3").
    pub f0_hz: f64,
    pub note: String,
    /// The window's notes (decimated, channels averaged, the file ends inside it) and the bank's.
    pub notes: Vec<String>,
}

impl Moment {
    fn of(file: &str, w: &Window, f0_hz: f64, notes: Vec<String>) -> Self {
        Moment {
            file: file.to_owned(),
            start_s: w.start_s,
            window_s: w.window_s,
            f0_hz,
            note: nearest_note(f0_hz).0,
            notes,
        }
    }

    /// "piano.wav at 0.00 s (250 ms): 220.0 Hz, A3".
    pub fn line(&self) -> String {
        format!(
            "{} at {:.2} s ({:.0} ms): {:.1} Hz, {}",
            self.file,
            self.start_s,
            self.window_s * 1000.0,
            self.f0_hz,
            self.note
        )
    }
}

/// What a job read.
#[derive(Clone, Debug, PartialEq)]
pub enum Read {
    /// The sound as an asset, for [`asset::store`].
    Asset(Sound),
    /// The list a profile takes (`spectra::parse` reads it), and what was measured.
    Harmonics { list: String, moment: Moment },
    /// The bank's lists (`partial_lists::parse` reads them; no decays without a second window), and what was measured.
    Bank {
        ratios: String,
        levels: String,
        decays: Option<String>,
        moment: Moment,
    },
}

/// Runs `job`, polling `stop` between the decoder's chunks.
///
/// # Errors
/// The command's own: the decoder's, `asset_too_long`, `past_the_end`, `silent_window`, `no_pitch`, … (the CLI's
/// codes and messages, the file named by its name).
pub fn run(job: &Job, stop: &dyn Fn() -> bool) -> Result<Read, ImportError> {
    let path = job.path();
    let shown = asset::file_name(path).unwrap_or_else(|| path.display().to_string());
    match job {
        Job::Asset { .. } => asset::read(path, &shown, 0.0, None, stop).map(Read::Asset),
        Job::Harmonics { start_s, .. } => {
            let w = window::read(path, &shown, *start_s, DEFAULT_WINDOW_S, stop)?;
            let snap = harmonics::measure(&w, &shown, None, DEFAULT_TOLERANCE_CT)?;
            let list = harmonics::list(&snap);
            Ok(Read::Harmonics {
                list,
                moment: Moment::of(&shown, &w, snap.f0_hz, w.notes.clone()),
            })
        }
        Job::Bank { start_s, .. } => {
            let w = window::read(path, &shown, *start_s, DEFAULT_WINDOW_S, stop)?;
            let snap = harmonics::measure(&w, &shown, None, DEFAULT_TOLERANCE_CT)?;
            let mut notes = w.notes.clone();
            let at = w.start_s + DEFAULT_DECAY_GAP_S;
            let (second, more) = bank::second(path, &shown, &w, at, false, stop)?;
            notes.extend(more);
            let b = bank::measure(&w, second.as_ref(), snap.f0_hz)?;
            let v = bank::values(&b, second.as_ref().map(|r| r.start_s), &mut notes);
            Ok(Read::Bank {
                ratios: v.ratios,
                levels: v.levels,
                decays: v.decays,
                moment: Moment::of(&shown, &w, snap.f0_hz, notes),
            })
        }
    }
}
