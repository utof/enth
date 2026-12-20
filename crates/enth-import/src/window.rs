//! A window of a sound file, mono: what `enth spectrum FILE@START --window T` measures, and what the editor measures
//! when a file is dropped on a `spectrum`'s or `pad`'s bars or on a `partials`' or `modal`'s table (lane SNP wrote it
//! in the CLI; lane UIC moved it here).

use std::path::Path;

use enth_analysis::snapshot::MIN_WINDOW;

use crate::asset::frames;
use crate::decode;
use crate::error::ImportError;

/// The default window (s): `enth spectrum`'s.
pub const DEFAULT_WINDOW_S: f64 = 0.25;

/// The window's samples, mono (the mean of the channels), its rate, the decoder's line, where it starts and how long
/// it is (both on the file's frames), and notes.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub mono: Vec<f32>,
    pub rate: u32,
    pub decoded: String,
    pub start_s: f64,
    pub window_s: f64,
    pub notes: Vec<String>,
}

/// Reads `window_s` seconds of the file at `path` (shown as `shown`) from `start_s`. The decode holds at most
/// [`decode::MAX_DECODE_BYTES`] of samples ([`read_capped`] names another cap).
///
/// # Errors
/// The decoder's, `past_the_end` (the window starts after the file's end, or less than a snapshot's samples are
/// left), `bad_window` (the window holds fewer samples than a snapshot needs).
pub fn read(
    path: &Path,
    shown: &str,
    start_s: f64,
    window_s: f64,
    stop: &dyn Fn() -> bool,
) -> Result<Window, ImportError> {
    read_capped(
        path,
        shown,
        start_s,
        window_s,
        decode::MAX_DECODE_BYTES,
        stop,
    )
}

/// [`read`] whose decode holds at most `max_bytes` of samples (lane IMP: a drop on a card reads with
/// [`crate::job::DROP_MAX_BYTES`]); a file that would need more is refused (`bad_file`).
///
/// # Errors
/// As [`read`].
pub fn read_capped(
    path: &Path,
    shown: &str,
    start_s: f64,
    window_s: f64,
    max_bytes: usize,
    stop: &dyn Fn() -> bool,
) -> Result<Window, ImportError> {
    let end = start_s + window_s;
    let window = decode::decode_window_capped(path, stop, start_s, end, max_bytes)
        .map_err(|e| ImportError::from_decode(shown, &e))?;
    let (decoded, first) = match window {
        Some(w) => (w.decoded, w.first),
        None => (
            decode::decode_path_capped(path, stop, end, max_bytes)
                .map_err(|e| ImportError::from_decode(shown, &e))?,
            0,
        ),
    };
    let rate = decoded.sample_rate;
    let ch = usize::from(decoded.channels.max(1));
    let total = decoded.frames();
    let len_s = (first + total) as f64 / f64::from(rate);
    let past = |why: String| {
        ImportError::invalid(
            "past_the_end",
            why,
            "give a start inside the file with room for the window: FILE@SECONDS, or a shorter --window",
        )
        .in_file(shown)
    };
    let s0 = frames(start_s, rate);
    if s0 >= first + total {
        return Err(past(format!(
            "{shown} is {len_s:.2} s long; the window would start at {start_s} s"
        )));
    }
    let at = s0 - first.min(s0);
    let want = frames(window_s, rate);
    let n = want.min(total - at);
    if want < MIN_WINDOW {
        return Err(ImportError::usage(
            "bad_window",
            format!(
                "--window {window_s} s holds {want} samples at {rate} Hz; a snapshot needs {MIN_WINDOW}"
            ),
            format!(
                "give --window {}ms or longer",
                (MIN_WINDOW as f64 / f64::from(rate) * 1000.0).ceil()
            ),
        ));
    }
    if n < MIN_WINDOW {
        return Err(past(format!(
            "{shown} ends {:.3} s after the start; a snapshot needs {MIN_WINDOW} samples",
            n as f64 / f64::from(rate)
        )));
    }
    // The decoder's own note on a decimated file; its "only the first N s were read" is the window's end here.
    let mut notes: Vec<String> = decoded
        .notes()
        .into_iter()
        .filter(|n| n.starts_with("decimated"))
        .collect();
    if n < want {
        notes.push(format!(
            "the file ends inside the window: {:.3} s of the {window_s} s were read",
            n as f64 / f64::from(rate)
        ));
    }
    if ch > 1 {
        notes.push(format!(
            "{ch} channels: the snapshot reads their mean (mid)"
        ));
    }
    let gain = 1.0 / ch as f32;
    let mono: Vec<f32> = (at..at + n)
        .map(|i| {
            decoded.interleaved[i * ch..(i + 1) * ch]
                .iter()
                .sum::<f32>()
                * gain
        })
        .collect();
    Ok(Window {
        mono,
        rate,
        decoded: decoded.describe(),
        start_s: s0 as f64 / f64::from(rate),
        window_s: n as f64 / f64::from(rate),
        notes,
    })
}
