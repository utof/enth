//! A window's strongest peaks as the bank of a `partials` or `modal` module: what `enth spectrum FILE --partials ID`
//! prints, and what the editor sets when a file is dropped on a partial table (lane SNP wrote it in the CLI; lane UIC
//! moved it here). The measurement is `enth_analysis::snapshot::bank`: the peaks' ratios to the pitch, their levels
//! at the window's start, and their decays from a second window of the same length (by default 0.5 s later).

use std::path::Path;

use enth_analysis::snapshot::amp_db;
use enth_analysis::snapshot::bank::{self, Bank, Decay};
use enth_patch::catalogue::{
    PARTIALS_HOLD_MS, PARTIALS_RATIO_RANGE, PartialField, PartialsParam, partial_param,
};
use enth_patch::partial_lists;

use crate::error::ImportError;
use crate::harmonics::OFF_DB;
use crate::window::{self, Window};

/// The second window's default start after the first's (s).
pub const DEFAULT_DECAY_GAP_S: f64 = 0.5;

/// The second window, as long as `first`, at `at` seconds into the file at `path` (shown as `shown`), and the notes
/// on it. Without one (the file ends first) the bank has no decays: a note says so when the start was the default
/// (`given` false), an error when it was given. The decode holds at most [`crate::decode::MAX_DECODE_BYTES`]
/// ([`second_capped`] names another cap).
///
/// # Errors
/// `past_the_end` for a given start whose window the file does not hold; the decoder's.
pub fn second(
    path: &Path,
    shown: &str,
    first: &Window,
    at: f64,
    given: bool,
    stop: &dyn Fn() -> bool,
) -> Result<(Option<Window>, Vec<String>), ImportError> {
    second_capped(
        path,
        shown,
        first,
        at,
        given,
        crate::decode::MAX_DECODE_BYTES,
        stop,
    )
}

/// [`second`] whose decode holds at most `max_bytes` of samples (lane IMP: [`crate::job::DROP_MAX_BYTES`] for a
/// drop).
///
/// # Errors
/// As [`second`].
pub fn second_capped(
    path: &Path,
    shown: &str,
    first: &Window,
    at: f64,
    given: bool,
    max_bytes: usize,
    stop: &dyn Fn() -> bool,
) -> Result<(Option<Window>, Vec<String>), ImportError> {
    let mut notes = Vec::new();
    let second = match window::read_capped(path, shown, at, first.window_s, max_bytes, stop) {
        Ok(r) if r.mono.len() == first.mono.len() => Some(r),
        Ok(_) | Err(_) if !given => {
            notes.push(format!(
                "the file ends before a second {:.3} s window at {at} s: no decays (give --decay-at earlier)",
                first.window_s
            ));
            None
        }
        Ok(_) => {
            return Err(ImportError::invalid(
                "past_the_end",
                format!(
                    "--decay-at {at} s: the file ends inside a second {:.3} s window there",
                    first.window_s
                ),
                "give --decay-at earlier, so a window as long as the first fits in the file",
            )
            .in_file(shown));
        }
        Err(e) => return Err(e),
    };
    Ok((second, notes))
}

/// The bank of `first` (and the decays from `second`) against the pitch `f0_hz`.
///
/// # Errors
/// `no_pitch` when no spectral peak stands out of the window.
pub fn measure(first: &Window, second: Option<&Window>, f0_hz: f64) -> Result<Bank, ImportError> {
    let gap = second.map_or(0.0, |r| r.start_s - first.start_s);
    bank::read(
        &first.mono,
        second.map(|r| r.mono.as_slice()),
        gap,
        f64::from(first.rate),
        f0_hz,
    )
    .ok_or_else(|| {
        ImportError::failed(
            "no_pitch",
            "no spectral peak stands out of the window",
            "start the window where the sound plays: FILE@SECONDS",
        )
    })
}

/// A partial the bank keeps, as the output shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    pub hz: f64,
    pub ratio: f64,
    /// Its level in the window, against the loudest kept one.
    pub window_db: f64,
    /// Its level at the window's start, against the loudest kept one: the list's level.
    pub onset_db: f64,
    /// `unread`, `t60`, `holds` or `gone`.
    pub decay: &'static str,
    pub t60_s: Option<f64>,
}

/// The bank as a module's values and lists.
#[derive(Clone, Debug, PartialEq)]
pub struct Values {
    /// The partials kept, in order (the 16 strongest whose ratio is within the module's range).
    pub kept: Vec<Kept>,
    /// The peaks left out (weaker than the 16th, or a ratio outside the range).
    pub dropped: u32,
    /// A `partials` module's values (every parameter; the bank's 48 set, the rest 0): rest values after the kept ones.
    pub values: Vec<f32>,
    /// The lists (`partial_lists::text`): ratios, levels, and the decays when a second window was read.
    pub ratios: String,
    pub levels: String,
    pub decays: Option<String>,
}

/// A ratio as a list value: rounded to 1/10000, within the module's range.
fn ratio_value(r: f64) -> f32 {
    let (lo, hi) = PARTIALS_RATIO_RANGE;
    (((r * 10_000.0).round() / 10_000.0) as f32).clamp(lo, hi)
}

/// A level as a list value: rounded to 0.1 dB, −60 (off) at the bottom.
fn level_value(db: f64) -> f32 {
    (((db * 10.0).round() / 10.0) as f32).clamp(OFF_DB as f32, 0.0)
}

/// A T60 as a list value (ms): 3 significant figures, 10 ms to 60 s; `hold` without one.
fn decay_value(t60: Option<f64>) -> f32 {
    let Some(t) = t60 else {
        return PARTIALS_HOLD_MS;
    };
    let ms = t * 1000.0;
    let step = if ms >= 10_000.0 {
        100.0
    } else if ms >= 1_000.0 {
        10.0
    } else {
        1.0
    };
    (((ms / step).round() * step) as f32).clamp(10.0, PARTIALS_HOLD_MS)
}

/// The bank as lists and values; partials with a ratio outside the module's range are left out (with a note in
/// `notes`). `decay_at`: where the second window started, when one was read.
pub fn values(b: &Bank, decay_at: Option<f64>, notes: &mut Vec<String>) -> Values {
    let (lo, hi) = PARTIALS_RATIO_RANGE;
    let (kept, out): (Vec<&bank::Partial>, Vec<&bank::Partial>) = b
        .partials
        .iter()
        .partition(|p| (f64::from(lo)..=f64::from(hi)).contains(&p.ratio));
    if !out.is_empty() {
        notes.push(format!(
            "partial{} at {} Hz: a ratio outside {lo} to {hi}, left out (a --note or --hz nearer the sound's lowest partial keeps them)",
            if out.len() == 1 { "" } else { "s" },
            out.iter().map(|p| format!("{:.1}", p.hz)).collect::<Vec<_>>().join(", ")
        ));
    }
    if b.dropped > 0 {
        notes.push(format!(
            "{} weaker peak{} left out: a bank holds the 16 strongest",
            b.dropped,
            if b.dropped == 1 { "" } else { "s" }
        ));
    }
    let loud = kept.iter().map(|p| p.onset_amp).fold(0.0, f64::max);
    let loud_window = kept.iter().map(|p| p.amp).fold(0.0, f64::max);
    // A bank at rest (default ratios, every level off, every decay holding), then the partials read.
    let mut values = vec![0.0f32; PartialsParam::ALL.len()];
    for field in PartialField::ALL {
        for n in 1..=bank::MAX_PARTIALS {
            values[partial_param(field, n).expect("a partial").index()] =
                partial_lists::rest(field, n);
        }
    }
    let kept: Vec<Kept> = kept
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let n = i + 1;
            let onset = amp_db(p.onset_amp, loud);
            let (decay, t60) = match p.decay {
                None => ("unread", None),
                Some(Decay::T60(t)) => ("t60", Some(t)),
                Some(Decay::Holds) => ("holds", None),
                Some(Decay::Gone(t)) => ("gone", Some(t)),
            };
            let mut set = |field: PartialField, v: f32| {
                values[partial_param(field, n).expect("a partial").index()] = v;
            };
            set(PartialField::Ratio, ratio_value(p.ratio));
            set(PartialField::Level, level_value(onset));
            set(PartialField::Decay, decay_value(t60));
            Kept {
                hz: p.hz,
                ratio: p.ratio,
                window_db: amp_db(p.amp, loud_window),
                onset_db: onset,
                decay,
                t60_s: t60,
            }
        })
        .collect();
    let ratios = partial_lists::text(&values, PartialField::Ratio);
    let levels = partial_lists::text(&values, PartialField::Level);
    let decays = decay_at.map(|_| partial_lists::text(&values, PartialField::Decay));
    Values {
        kept,
        dropped: (b.dropped + out.len()) as u32,
        values,
        ratios,
        levels,
        decays,
    }
}
