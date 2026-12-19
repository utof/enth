//! **Owner: lane TEX** (2026-12-15). `enth spectrum FILE --cycle`: a single-cycle wave, or one frame of a frame set,
//! read into the harmonic lists the hidden `spectrum`, `pad` and `partials` kinds take (docs/agent-cli.md, "A spectrum
//! from a sound"; docs/assets.md, "Imported cycles"). No asset: the levels are parameters.
//!
//! ```text
//! enth spectrum saw.wav --cycle [--into spectrum1.a | pad1.b] [--partials [ID]]
//! enth spectrum table.wav --cycle --frame-length 2048 --frame 1|N|last
//! ```
//!
//! **The reading.** The file (or frame `N` of `--frame-length` samples) is exactly one period: the mean of the channels
//! in `f64`, its DC left out, and harmonics 1 to 24 by an exact DFT of the period (twiddles from the pinned `libm`, one
//! fixed summation order): `A_k = 2 |X_k| / N`, the list in dB against the loudest, rounded to 0.1 dB, `off` from
//! −60 dB, as `enth spectrum` writes it. With `--partials [ID]` the first 16 harmonics also become a `partials` (or
//! `modal`) bank: ratios 1 to 16, the same levels, every decay `hold`.
//!
//! **What a list cannot hold** (`needs_sampled_cycle`, with the measured reason): power above harmonic 24 (1 % or more:
//! a bright digital wave, hard-sync shapes, steps), the wave's phases (the list keeps magnitudes; `spectrum` plays them
//! in sine phase or Newman's soft phases, so a wave whose crest factor differs by 3 dB or more from its sine-phase
//! twin has a shape the list loses, which a nonlinearity after it hears), and a scan through more than two frames
//! (`spectrum` and `pad` morph between two: A and B). Such a wave needs a true sampled cycle: a wavetable oscillator
//! that plays the frames as drawn, which enth does not have yet.
//!
//! **Output:** `enth.spectrum-cycle/1`. **Errors:** exit 2 `bad_start` (`--cycle` reads the whole file), `bad_frame`,
//! `bad_into`; exit 3 the decoder's `unknown_format`, `bad_file`, `sample_rate`, `no_audio`, and `bad_cycle` (fewer
//! than 4 samples, a frame past the file's end, or, without `--frame-length`, a file longer than
//! [`MAX_SINGLE_CYCLE`] samples: D1 of the fourth review); exit 4 `silent_window` (the cycle is DC or silence); exit 5
//! `file_not_found`.

use enth_dsp::util::math::{atan2, cos, log10, sin};

use super::audition::{from_decode, split_source};
use super::create::decode;
use super::spectrum::{Args, DEFAULT_PARTIALS, into, level_text, list_of};
use super::{Reply, Res};
use crate::error::{self, CliError};
use crate::patchio;
use crate::schema::{
    CycleBandOut, CycleHarmonicOut, CyclePartialsOut, CycleSourceOut, SnapshotOpOut,
    SpectrumCycleOut, ids,
};

/// Harmonics a list holds.
const HARMONICS: usize = 24;
/// Partials a `partials` bank holds.
const PARTIALS: usize = 16;
/// The share of the power above harmonic 24 from which a list is said to lose the wave (−20 dB).
pub const ABOVE_LIMIT: f64 = 0.01;
/// The crest-factor difference (dB) from which the phases are said to shape the wave.
pub const CREST_LIMIT_DB: f64 = 3.0;
/// The shortest period read, in samples.
const MIN_PERIOD: usize = 4;
/// The longest file read as one period without `--frame-length`, in samples (after any decimation): 4096 is an
/// 11.7 Hz period at 48 kHz, below every pitch a cycle is made for; a longer file is a frame set or a recording (D1
/// of the fourth review).
pub const MAX_SINGLE_CYCLE: usize = 4096;

/// One period, mono, and where it came from.
struct Period {
    file: String,
    x: Vec<f64>,
    rate: u32,
    decoded: String,
    samples: usize,
    frame_length: usize,
    frame: usize,
    frames: usize,
    notes: Vec<String>,
}

/// `--frame`: 1-based, or `last`.
fn frame_index(text: Option<&str>, frames: usize) -> Result<usize, CliError> {
    let Some(t) = text else { return Ok(1) };
    let n = if t.trim().eq_ignore_ascii_case("last") {
        frames
    } else {
        t.trim().parse::<usize>().unwrap_or(0)
    };
    if (1..=frames).contains(&n) {
        Ok(n)
    } else {
        Err(error::usage(
            "bad_frame",
            format!("--frame {t}: the file holds frames 1 to {frames}"),
            "give a frame number from 1, or `last`",
        ))
    }
}

fn read_period(args: &Args) -> Result<Period, CliError> {
    let (path, start) = split_source(&args.source)?;
    if start != 0.0 {
        return Err(error::usage(
            "bad_start",
            format!(
                "{}: --cycle reads the whole file as one period (or one frame of it)",
                args.source
            ),
            "leave out @START; for a frame set give --frame-length and --frame",
        ));
    }
    let shown = patchio::show(&path);
    let d = decode::decode_path(&path, &|| false).map_err(|e| from_decode(&path, &e))?;
    let ch = usize::from(d.channels.max(1));
    let samples = d.frames();
    let mut notes: Vec<String> = d.notes();
    let dec = d.decimation.max(1) as usize;
    let frame_length = match args.frame_length {
        // D1: a wavetable of 256 frames read as one 12 s "period" gave a confident list and the wrong reason.
        None if samples > MAX_SINGLE_CYCLE => {
            let whole = samples * dec;
            return Err(error::invalid(
                "bad_cycle",
                format!(
                    "{shown} holds {whole} samples: longer than one cycle of any pitch ({MAX_SINGLE_CYCLE} samples is {:.1} Hz at {} Hz), so it is not read as one period without --frame-length",
                    f64::from(d.sample_rate) / MAX_SINGLE_CYCLE as f64,
                    d.sample_rate
                ),
                format!(
                    "a frame set (a wavetable) needs --frame-length (--frame-length 2048 for most wavetable files) and --frame N; to read the whole file as one period anyway, give --frame-length {whole}"
                ),
            )
            .in_file(&shown));
        }
        None => samples,
        Some(n) if dec > 1 && n % dec != 0 => {
            return Err(error::invalid(
                "bad_cycle",
                format!("{shown} was decimated {dec}:1; a frame of {n} samples does not divide by {dec}"),
                "resample the file to 48 kHz or 96 kHz first, or give a frame length that divides by the decimation",
            )
            .in_file(&shown));
        }
        Some(n) => n / dec,
    };
    if frame_length < MIN_PERIOD || frame_length > samples {
        return Err(error::invalid(
            "bad_cycle",
            format!(
                "{shown} holds {samples} samples; a period of {frame_length} {}",
                if frame_length < MIN_PERIOD { "is too short (4 or more)" } else { "does not fit" }
            ),
            "a single-cycle file is one period; a frame set needs --frame-length (2048 for most wavetable files)",
        )
        .in_file(&shown));
    }
    let frames = samples / frame_length;
    if samples % frame_length != 0 {
        notes.push(format!(
            "{} samples after the last whole frame were left out ({samples} is not a multiple of {frame_length})",
            samples % frame_length
        ));
    }
    let frame = frame_index(args.frame.as_deref(), frames)?;
    if ch > 1 {
        notes.push(format!("{ch} channels: the cycle is their mean"));
    }
    let first = (frame - 1) * frame_length;
    let scale = 1.0 / ch as f64;
    let x = (first..first + frame_length)
        .map(|i| {
            d.interleaved[i * ch..(i + 1) * ch]
                .iter()
                .map(|&s| f64::from(s))
                .sum::<f64>()
                * scale
        })
        .collect();
    Ok(Period {
        file: shown,
        x,
        rate: d.sample_rate,
        decoded: d.describe(),
        samples,
        frame_length,
        frame,
        frames,
        notes,
    })
}

/// The DFT of one period at harmonics `1..=count` (those under N/2): amplitude `2|X_k|/N` and phase.
fn harmonics(x: &[f64], count: usize) -> Vec<(f64, f64)> {
    let n = x.len();
    let (cos, sin): (Vec<f64>, Vec<f64>) = (0..n)
        .map(|m| {
            let t = core::f64::consts::TAU * m as f64 / n as f64;
            (cos(t), sin(t))
        })
        .unzip();
    (1..=count)
        .map(|k| {
            if 2 * k >= n {
                return (0.0, 0.0);
            }
            let (mut re, mut im) = (0.0, 0.0);
            for (j, &v) in x.iter().enumerate() {
                let m = (k * j) % n;
                re += v * cos[m];
                im -= v * sin[m];
            }
            (2.0 * (re * re + im * im).sqrt() / n as f64, atan2(im, re))
        })
        .collect()
}

/// Peak over RMS of a wave, dB, on a grid of `points` per period.
fn crest_db(wave: impl Fn(f64) -> f64, points: usize) -> f64 {
    let (mut peak, mut power) = (0.0f64, 0.0);
    for i in 0..points {
        let v = wave(i as f64 / points as f64);
        peak = peak.max(v.abs());
        power += v * v;
    }
    let rms = (power / points as f64).sqrt();
    if rms > 0.0 {
        20.0 * log10(peak / rms)
    } else {
        0.0
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Run `enth spectrum --cycle`.
pub fn run(args: &Args) -> Res {
    let (id, which) = into(&args.into)?;
    let p = read_period(args)?;
    let n = p.x.len();
    let mean = p.x.iter().sum::<f64>() / n as f64;
    let x: Vec<f64> = p.x.iter().map(|v| v - mean).collect();
    let power = x.iter().map(|v| v * v).sum::<f64>() / n as f64;
    if power <= 1e-18 {
        return Err(error::failed(
            "silent_window",
            "the cycle is silent (or only DC)",
            "give a file that holds one period of a wave",
        ));
    }
    let h = harmonics(&x, HARMONICS);
    let loudest = h.iter().map(|a| a.0).fold(0.0f64, f64::max);
    let mut notes = p.notes.clone();
    if mean.abs() > 1e-3 {
        notes.push(format!("a DC offset of {mean:.4} was left out"));
    }
    let entries: Vec<String> = h
        .iter()
        .map(|&(a, _)| {
            if a > 0.0 {
                level_text(20.0 * log10(a / loudest))
            } else {
                "off".to_owned()
            }
        })
        .collect();
    let list = list_of(&entries);
    let harmonic_out: Vec<CycleHarmonicOut> = h
        .iter()
        .zip(&entries)
        .enumerate()
        .map(|(i, (&(a, _), listed))| CycleHarmonicOut {
            k: i as u32 + 1,
            level_db: (a > 0.0).then(|| round2(20.0 * log10(a / loudest))),
            listed: listed.clone(),
        })
        .collect();
    // The band: the power in harmonics 1 to 24 against the whole period's (Parseval), and three crest factors.
    let within: f64 = h.iter().map(|&(a, _)| a * a / 2.0).sum();
    let above = (1.0 - within / power).max(0.0);
    let points = n.max(2048);
    let at = |t: f64| -> f64 {
        // The period itself, sample and hold on the grid (the grid is at least the period's samples).
        x[((t * n as f64) as usize).min(n - 1)]
    };
    let own = |t: f64| {
        h.iter()
            .enumerate()
            .map(|(i, &(a, ph))| a * cos(core::f64::consts::TAU * (i + 1) as f64 * t + ph))
            .sum::<f64>()
    };
    let sine = |t: f64| {
        h.iter()
            .enumerate()
            .map(|(i, &(a, _))| a * sin(core::f64::consts::TAU * (i + 1) as f64 * t))
            .sum::<f64>()
    };
    let band = CycleBandOut {
        above_24_share: (above * 1e6).round() / 1e6,
        above_24_db: if above > 0.0 {
            Some(round2(10.0 * log10(above)))
        } else {
            None
        },
        dc: (mean * 1e6).round() / 1e6,
        crest_db: round2(crest_db(at, n)),
        crest_24_db: round2(crest_db(own, points)),
        crest_sine_db: round2(crest_db(sine, points)),
    };
    let mut reasons = Vec::new();
    if above >= ABOVE_LIMIT {
        reasons.push(format!(
            "{:.1} % of the power lies above harmonic 24, which a list cannot hold (a bright digital wave, a hard-sync shape or a step): a sampled cycle keeps it",
            above * 100.0
        ));
    }
    if (band.crest_24_db - band.crest_sine_db).abs() >= CREST_LIMIT_DB {
        reasons.push(format!(
            "the wave's shape comes from its phases (crest factor {} dB as drawn, {} dB in spectrum's sine phases): the same spectrum, another shape, which a nonlinearity after it (dist, ott, a filter's drive) hears; a sampled cycle keeps the phases",
            band.crest_24_db, band.crest_sine_db
        ));
    }
    if p.frames > 2 {
        reasons.push(format!(
            "the file is a scan of {} frames; spectrum and pad morph between two (A and B): this reads frame {}, and a scan through all of them needs a wavetable",
            p.frames, p.frame
        ));
    }
    let addr = format!("{id}.{which}");
    let set = format!("{addr}={list}");
    let partials = args.partials.as_deref().map(|pid| {
        let pid = if pid.is_empty() {
            DEFAULT_PARTIALS
        } else {
            pid
        };
        let ratios = (1..=PARTIALS)
            .map(|k| k.to_string())
            .collect::<Vec<_>>()
            .join(" ");
        let levels = list_of(&entries[..PARTIALS]);
        let decays = "hold".to_owned();
        let ops: Vec<SnapshotOpOut> = [
            ("ratios", &ratios),
            ("levels", &levels),
            ("decays", &decays),
        ]
        .into_iter()
        .map(|(k, v)| SnapshotOpOut {
            set: format!("{pid}.{k}"),
            to: v.clone(),
        })
        .collect();
        let set = ops.iter().map(|o| format!("{}={}", o.set, o.to)).collect();
        CyclePartialsOut {
            into: pid.to_owned(),
            ratios,
            levels,
            decays,
            ops,
            set,
        }
    });
    let kind = if id.trim_end_matches(|c: char| c.is_ascii_digit()) == "pad" {
        "pad"
    } else {
        "spectrum"
    };
    let hint = format!(
        "enth apply PATCH --set '{set}' (add the module first if the patch has none: {{\"add\": \"{kind}\", \"id\": \"{id}\"}})"
    );
    let out = SpectrumCycleOut {
        schema: ids::SPECTRUM_CYCLE.to_owned(),
        source: CycleSourceOut {
            file: p.file,
            decoded: p.decoded,
            sample_rate: p.rate,
            samples: p.samples as u64,
            frame_length: p.frame_length as u64,
            frame: p.frame as u32,
            frames: p.frames as u32,
            f0_hz: f64::from(p.rate) / p.frame_length as f64,
        },
        harmonics: harmonic_out,
        list: list.clone(),
        into: addr.clone(),
        op: SnapshotOpOut {
            set: addr,
            to: list,
        },
        set,
        band,
        fits: reasons.is_empty(),
        needs_sampled_cycle: reasons,
        partials,
        notes,
        hint,
    };
    Ok(Reply::new(&out))
}
