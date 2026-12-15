//! The 24 levels of a window, as the list a `spectrum` or `pad` profile takes: what `enth spectrum FILE --into
//! spectrum1.a` prints, and what the editor sets when a file is dropped on a profile's bars (lane SNP wrote it in the
//! CLI; lane UIC moved it here). The measurement is `enth_analysis::snapshot`; this file words its errors and builds
//! the list: each harmonic that tracks the pitch at its level against the loudest (rounded to 0.1 dB, `off` at or
//! below −60 dB), every other one `off`, the trailing offs left out.

use enth_analysis::snapshot::{self, Cfg, MIN_WINDOW, Snapshot, Status, amp_db};

use crate::error::ImportError;
use crate::window::Window;

/// The lowest level a list holds: `spectrum`'s off.
pub const OFF_DB: f64 = -60.0;

/// The snapshot of `window` (of the file shown as `shown`), against `f0_hz` when given, else the detected pitch.
///
/// # Errors
/// `silent_window`, `no_pitch` (exit 4 in the CLI), `bad_note` (a given pitch outside the band), `bad_window`.
pub fn measure(
    window: &Window,
    shown: &str,
    f0_hz: Option<f64>,
    tolerance_ct: f64,
) -> Result<Snapshot, ImportError> {
    snapshot::snapshot(
        &window.mono,
        f64::from(window.rate),
        &Cfg {
            f0_hz,
            tolerance_ct,
        },
    )
    .map_err(|e| match e {
        snapshot::Error::Silent => ImportError::failed(
            "silent_window",
            format!(
                "{shown}: nothing sounds from {} s for {} s",
                window.start_s, window.window_s
            ),
            "start the window where the sound plays: FILE@SECONDS",
        ),
        snapshot::Error::NoPitch => ImportError::failed(
            "no_pitch",
            "no pitch: YIN hears no period and no harmonic series explains the spectral peaks",
            "give the pitch with --note C3 or --hz 130.8 (an inharmonic sound has no harmonic series)",
        ),
        snapshot::Error::BadPitch => ImportError::usage(
            "bad_note",
            "the given pitch is outside the band read",
            "give a pitch between 20 Hz and 0.45 of the file's rate",
        ),
        snapshot::Error::TooShort(n) => ImportError::usage(
            "bad_window",
            format!("the window holds {n} samples; a snapshot needs {MIN_WINDOW}"),
            "give a longer --window",
        ),
    })
}

/// The amplitude the levels are read against: the loudest harmonic that tracks, else (nothing tracks) the strongest
/// peak.
pub fn reference(s: &Snapshot) -> f64 {
    let loud = s.loudest();
    if loud > 0.0 {
        loud
    } else {
        s.peaks.first().map_or(1.0, |p| p.amp)
    }
}

/// One level as list text, rounded to 0.1 dB: `off` at or below −60 dB, `0`, `-9.5`.
pub fn level_text(db: f64) -> String {
    let r = ((db * 10.0).round() / 10.0) as f32;
    if f64::from(r) <= OFF_DB {
        "off".to_owned()
    } else if r == 0.0 {
        "0".to_owned()
    } else {
        format!("{r}")
    }
}

/// The list: each harmonic's entry, then joined with the trailing offs left out (`off` when all are).
pub fn list_of(entries: &[String]) -> String {
    match entries.iter().rposition(|e| e != "off") {
        None => "off".to_owned(),
        Some(last) => entries[..=last].join(" "),
    }
}

/// Each harmonic of `s` against `reference`: its level (dB, when it was found) and its list entry (its level when it
/// tracks the pitch, else `off`).
pub fn entries(s: &Snapshot, reference: f64) -> Vec<(Option<f64>, String)> {
    s.harmonics
        .iter()
        .map(|h| {
            let level = h.hz.map(|_| amp_db(h.amp, reference));
            let listed = match (h.status, level) {
                (Status::Tracks, Some(db)) => level_text(db),
                _ => "off".to_owned(),
            };
            (level, listed)
        })
        .collect()
}

/// The list of `s`: [`list_of`] its [`entries`] against its [`reference`].
pub fn list(s: &Snapshot) -> String {
    let listed: Vec<String> = entries(s, reference(s))
        .into_iter()
        .map(|(_, e)| e)
        .collect();
    list_of(&listed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_print_as_a_spectrum_list() {
        assert_eq!(level_text(0.0), "0");
        assert_eq!(level_text(-0.04), "0");
        assert_eq!(level_text(-6.02), "-6");
        assert_eq!(level_text(-9.54), "-9.5");
        assert_eq!(level_text(-59.96), "off");
        assert_eq!(level_text(-72.0), "off");
        let e = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            list_of(&e(&["0", "-6", "off", "-12", "off"])),
            "0 -6 off -12"
        );
        assert_eq!(list_of(&e(&["off", "off"])), "off");
    }
}
