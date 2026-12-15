//! **Owner: lane AUD** (2026-12-14). `enth audition`: patches and sound files in, labelled listening clips out, for an
//! audio-capable model (or a person) to hear side by side (docs/agent-cli.md, "Listening clips (`enth audition`)").
//!
//! ```text
//! enth audition SOURCE[@START]... [--labels A,B,...] [--perf …|--note --vel --hold] [--dur T] [--bpm 140] [--seed N]
//!               [--rate 24000] [--no-match] [--gain DB] [--band LO-HI] [--side] [--concat [--gap 0.6]]
//!               [--out DIR] [--embed] [--workers N]
//! ```
//!
//! A source is a patch (`*.patch.json`: anything that opens with `{`), rendered here at 48 kHz with the shared
//! performance, or a sound file the plugin's decoder reads (WAV, AIFF, FLAC, Ogg Vorbis, MP3). `@START` (seconds,
//! `1.5s`, `800ms`, `m:ss` or `h:mm:ss`) starts its window there; a patch's render then covers `START + window`.
//! Every clip has the window's length: `--dur`, else the performance's length when a patch is given (3 s by default),
//! else the shortest file's rest from its start (at most [`FILES_ONLY_MAX_S`]). The clips are made by
//! [`crate::listen`] (mono 16-bit PCM WAV at 24 kHz, level-matched to −20 LUFS by default); `--out DIR` writes them
//! and `DIR/audition.json`, `--embed` puts them in the JSON as `data:audio/wav;base64,…` URIs.
//!
//! **What a source is** (lane PRF): `--signals` states it per source (`synth`, `track`, `mix`, `reference`, `-`) and
//! each clip's `source.signal` says it; a patch is always `synth`, a WAV `enth render` wrote is `synth` unless stated,
//! any other file `unstated` (a note says so). A patch clip's `perf` is the performance as played (its tempo and seed
//! in it), and `perf` and `render` print exactly: `--perf` with it alone renders the same samples.
//!
//! **Output:** `enth.audition/2` ([`AuditionOut`]). Deterministic: the same bytes on every run and for any
//! `--workers` (renders come back by index). Errors: exit 2 `bad_start`, `bad_dur`, `bad_rate`, `bad_gain`,
//! `bad_band`, `bad_labels`, `bad_signals`, `bad_gap`, `no_output`, `too_many_sources`, `bad_perf`, `bad_bpm`,
//! `bad_workers`;
//! exit 3 `unknown_format`, `bad_file`, `sample_rate`, `no_audio`, `past_the_end`, a patch's own codes; exit 4
//! `render_failed`, `write_failed`; exit 5 `file_not_found`.

use std::path::{Path, PathBuf};

use enth_patch::{Patch, canon};
use rayon::prelude::*;

use super::create::decode;
use super::{Reply, Res, game};
use crate::error::{self, CliError};
use crate::eval::Evaluator;
use crate::listen::{self, Band, Settings, View};
use crate::perf::{MAX_DUR_S, MIN_DUR_S, Perf, PerfArgs, parse_bpm, parse_time};
use crate::schema::{
    AUDITION_EXACT, AuditionOut, BandOut, ClipFormatOut, ClipOut, ClipSourceOut, ConcatOut,
    LevelOut, LevelSetOut, RenderSettingsOut, WavMeta, ids,
};
use crate::{patchio, wav};

/// The longest window (s).
pub const MAX_WINDOW_S: f64 = 60.0;
/// Clips longer than this are untested with audio models (one heard 4 to 27 s).
const LONG_WINDOW_S: f64 = 30.0;
/// The default window when only files are given: the shortest file's rest, at most this (s).
pub const FILES_ONLY_MAX_S: f64 = 30.0;
/// The most sources in one call.
pub const MAX_SOURCES: usize = 16;
/// The longest gap between joined clips (s).
const MAX_GAP_S: f64 = 5.0;
/// The largest `--gain` (dB either way).
const MAX_GAIN_DB: f64 = 60.0;
/// The highest band corner, as a fraction of the clip rate.
const MAX_CORNER: f64 = 0.45;
/// The manifest's file name in `--out DIR`.
pub const MANIFEST: &str = "audition.json";
/// What a caller can say a sound file is (`--signals`; lane PRF).
pub const SIGNALS: &[&str] = &["synth", "track", "mix", "reference"];

/// `enth audition`'s arguments.
#[derive(Clone, Debug, PartialEq, clap::Args)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent command-line switches (--no-match, --side, --concat, --embed)"
)]
pub struct Args {
    /// Patches (`*.patch.json`) and sound files (WAV, AIFF, FLAC, Ogg Vorbis, MP3), in the order to hear them.
    /// `FILE@START` starts the window there (`@2:42`, `@12.5`, `@800ms`).
    #[arg(value_name = "SOURCE[@START]", required = true)]
    pub sources: Vec<String>,
    /// Labels, comma-separated, one per source (default `A: <file name>`, `B: …`).
    #[arg(long, value_name = "A,B,...")]
    pub labels: Option<String>,
    /// What each source is, comma-separated, one per source: `synth` (the synth alone, no effects after it), `track`
    /// (a synth's track after its effects), `mix` (a full mix), `reference` (a sound to match), `-` (the default: a
    /// patch is `synth`, a WAV `enth render` wrote is `synth`, any other file `unstated`).
    #[arg(long, value_name = "KIND,...", allow_hyphen_values = true)]
    pub signals: Option<String>,
    #[command(flatten)]
    pub perf: PerfArgs,
    /// The tempo in beats per minute, 20 to 999, for a patch's tempo-synced modules (default: the performance's
    /// `bpm`, else 140).
    #[arg(long, value_name = "BPM")]
    pub bpm: Option<String>,
    /// The render seed of every patch (default: the performance's `seed`, else the fixed default seed).
    #[arg(long, value_name = "SEED")]
    pub seed: Option<u64>,
    /// The clips' sample rate, 8000 to 48000 (24000 and 32000 are what an audio model was heard to accept).
    #[arg(long, value_name = "HZ", default_value_t = listen::DEFAULT_RATE)]
    pub rate: u32,
    /// Keep the clips' own levels (when level is the question): no match, only `--gain` and a common cut.
    #[arg(long)]
    pub no_match: bool,
    /// Extra dB on every clip, after the match (`--gain 12` with `--no-match` to hear a quiet band).
    #[arg(long, value_name = "DB", allow_negative_numbers = true)]
    pub gain: Option<f64>,
    /// An ear zoom: `1.5k-` (high-pass at 1.5 kHz), `0-300` (low-pass at 300 Hz), `200-2k`; 24 dB/oct edges.
    #[arg(long, value_name = "LO-HI")]
    pub band: Option<String>,
    /// Hear only the side, (L - R) / 2: width, reverb, chorus (a mono source is silent there).
    #[arg(long)]
    pub side: bool,
    /// Join the clips into one, a gap of silence between them (`--gap`); the parts' offsets are in `at_s`.
    #[arg(long)]
    pub concat: bool,
    /// The silence between joined clips in seconds, 0 to 5 (default 0.6).
    #[arg(long, value_name = "SECONDS", requires = "concat")]
    pub gap: Option<String>,
    /// Write the clips here as WAVs (`01-<label>.wav`, …) with the manifest `audition.json`.
    #[arg(long, value_name = "DIR")]
    pub out: Option<PathBuf>,
    /// Put each clip in the JSON as a `data:audio/wav;base64,…` URI (`data_uri`), for an exec tool to hand on.
    #[arg(long)]
    pub embed: bool,
    /// Worker threads for the renders (default: every core). The output is the same for any number.
    #[arg(long, value_name = "N")]
    pub workers: Option<usize>,
}

/// One source ready for the clip core, with what the output says about it.
pub(crate) struct Prepared {
    /// Its label.
    pub label: String,
    /// Where it came from.
    pub source: ClipSourceOut,
    /// Its audio and window.
    pub audio: listen::Source,
    /// Where the window starts in the source (s), as the output says it.
    pub start_s: f64,
}

/// Seconds from `12.5`, `12.5s`, `800ms`, `2:42` or `1:02:03.5`.
pub(crate) fn parse_clock(text: &str) -> Option<f64> {
    let t = text.trim();
    if t.contains(':') {
        let parts: Vec<&str> = t.split(':').collect();
        if parts.len() > 3 {
            return None;
        }
        let mut s = 0.0;
        for p in parts {
            let v: f64 = p
                .trim()
                .parse()
                .ok()
                .filter(|v: &f64| v.is_finite() && *v >= 0.0)?;
            if !p.trim().chars().all(|c| c.is_ascii_digit() || c == '.') {
                return None;
            }
            s = s * 60.0 + v;
        }
        return Some(s);
    }
    parse_time(t).ok()
}

/// `path@2:42` → the path and its start. An `@` whose tail is not a time stays part of the path, and an existing
/// file wins over a split.
pub(crate) fn split_source(arg: &str) -> Result<(PathBuf, f64), CliError> {
    if Path::new(arg).exists() {
        return Ok((PathBuf::from(arg), 0.0));
    }
    if let Some((path, tail)) = arg.rsplit_once('@')
        && !path.is_empty()
    {
        return match parse_clock(tail) {
            Some(s) => Ok((PathBuf::from(path), s)),
            None if Path::new(path).exists() => Err(error::usage(
                "bad_start",
                format!("{arg}: `{tail}` is not a start time"),
                "write FILE@START with START in seconds (12.5, 12.5s, 800ms), m:ss (2:42) or h:mm:ss",
            )),
            None => Ok((PathBuf::from(arg), 0.0)),
        };
    }
    Ok((PathBuf::from(arg), 0.0))
}

/// A frequency from `300`, `1.5k`, `4200hz`, `2kHz`.
fn parse_hz(text: &str) -> Option<f64> {
    let t = text.trim().to_ascii_lowercase();
    let t = t.strip_suffix("hz").unwrap_or(&t);
    let (num, scale) = match t.strip_suffix('k') {
        Some(n) => (n, 1000.0),
        None => (t, 1.0),
    };
    num.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0)
        .map(|v| v * scale)
}

/// `--band LO-HI`: `1.5k-`, `0-300` (or `-300`), `200-2k`.
fn parse_band(text: &str, rate: u32) -> Result<Band, CliError> {
    let top = MAX_CORNER * f64::from(rate);
    let hint = format!(
        "LO-HI in Hz: `1.5k-` high-passes at 1.5 kHz (an ear zoom on the highs), `0-300` keeps the lows, `200-2k` a band; corners above 0 and up to {top:.0} Hz at --rate {rate}"
    );
    let bad = |why: String| error::usage("bad_band", format!("--band {text}: {why}"), &hint);
    let (lo, hi) = text
        .split_once('-')
        .ok_or_else(|| bad("no `-` between the edges".to_owned()))?;
    let edge = |s: &str| -> Result<Option<f64>, CliError> {
        if s.trim().is_empty() {
            return Ok(None);
        }
        let v = parse_hz(s).ok_or_else(|| bad(format!("`{s}` is not a frequency")))?;
        if v == 0.0 {
            return Ok(None);
        }
        if v > top {
            return Err(bad(format!("{v} Hz is above {top:.0} Hz")));
        }
        Ok(Some(v))
    };
    let band = Band {
        lo_hz: edge(lo)?,
        hi_hz: edge(hi)?,
    };
    match (band.lo_hz, band.hi_hz) {
        (None, None) => Err(bad("it names no edge".to_owned())),
        (Some(l), Some(h)) if l >= h => Err(bad(format!("{l} Hz is not below {h} Hz"))),
        _ => Ok(band),
    }
}

/// A label as a file name part: `A: ref.flac` → `a-ref-flac`.
fn slug(label: &str) -> String {
    let mut s = String::new();
    for c in label.chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c.to_ascii_lowercase());
        } else if !s.ends_with('-') && !s.is_empty() {
            s.push('-');
        }
        if s.len() >= 40 {
            break;
        }
    }
    let s = s.trim_end_matches('-').to_owned();
    if s.is_empty() { "clip".to_owned() } else { s }
}

/// The default label of source `i`: `A: name`, … `Z: name`, then `27: name`.
fn default_label(i: usize, path: &Path) -> String {
    let name = path
        .file_name()
        .map_or_else(|| patchio::show(path), |n| n.to_string_lossy().into_owned());
    let tag = if i < 26 {
        char::from(b'A' + i as u8).to_string()
    } else {
        (i + 1).to_string()
    };
    format!("{tag}: {name}")
}

/// Whether a file is a patch: its first non-blank byte is `{`.
fn is_patch(path: &Path) -> Result<bool, CliError> {
    use std::io::Read as _;
    let mut head = [0_u8; 64];
    let n = std::fs::File::open(path)
        .and_then(|mut f| f.read(&mut head))
        .map_err(|e| error::not_found(&patchio::show(path), &e))?;
    Ok(head[..n]
        .iter()
        .find(|b| !b.is_ascii_whitespace())
        .is_some_and(|b| *b == b'{'))
}

/// The `enth` chunk of a WAV `enth render` wrote (it comes before `data`, so the head holds it).
fn wav_meta(path: &Path) -> Option<WavMeta> {
    use std::io::Read as _;
    let mut head = vec![0_u8; 64 * 1024];
    let n = std::fs::File::open(path)
        .and_then(|mut f| f.read(&mut head))
        .ok()?;
    wav::meta_of(&head[..n])
}

pub(crate) fn from_decode(path: &Path, e: &decode::DecodeError) -> CliError {
    let shown = patchio::show(path);
    match e.code {
        "io" => CliError::new(
            error::EXIT_NOT_FOUND,
            "file_not_found",
            e.message.clone(),
            e.hint.clone(),
        )
        .in_file(&shown),
        "unknown_format" => error::invalid(
            e.code,
            format!("{shown} is neither a patch nor a sound file this build reads"),
            "give patches (*.patch.json) and sound files (WAV, AIFF, FLAC, Ogg Vorbis or MP3)",
        )
        .in_file(&shown),
        code => error::invalid(code, e.message.clone(), e.hint.clone()).in_file(&shown),
    }
}

/// One source as given: its path, start, label and whether it is a patch.
struct Given {
    path: PathBuf,
    start_s: f64,
    label: String,
    /// What `--signals` says it is (`None`: not said).
    signal: Option<String>,
    patch: Option<Patch>,
    notes: Vec<String>,
}

/// A decoded file and what the output says about it.
struct File {
    decoded: decode::Decoded,
    /// The file frame `decoded` starts at: the window's own start when the window read could seek (lane CLQ), else 0.
    first: usize,
    meta: Option<WavMeta>,
}

impl File {
    /// The seconds the read reached into the file: its length, or the read's end when the file goes on.
    fn len_s(&self) -> f64 {
        (self.first + self.decoded.frames()) as f64 / f64::from(self.decoded.sample_rate)
    }
}

fn check(args: &Args) -> Result<(), CliError> {
    if args.sources.len() > MAX_SOURCES {
        return Err(error::usage(
            "too_many_sources",
            format!(
                "{} sources: one call takes at most {MAX_SOURCES}",
                args.sources.len()
            ),
            "split them over several calls; a listener compares two or three at a time best",
        ));
    }
    if !(listen::MIN_RATE..=listen::MAX_RATE).contains(&args.rate) {
        return Err(error::usage(
            "bad_rate",
            format!(
                "--rate {}: a clip rate is {} to {} Hz",
                args.rate,
                listen::MIN_RATE,
                listen::MAX_RATE
            ),
            "leave it out for 24000 (what an audio model was heard to accept; 32000 too)",
        ));
    }
    if let Some(g) = args.gain
        && !(g.is_finite() && g.abs() <= MAX_GAIN_DB)
    {
        return Err(error::usage(
            "bad_gain",
            format!("--gain {g}: extra gain is -{MAX_GAIN_DB} to {MAX_GAIN_DB} dB"),
            "the match already brings every clip to -20 LUFS; --gain is for --no-match or a quiet band",
        ));
    }
    if args.out.is_none() && !args.embed {
        return Err(error::usage(
            "no_output",
            "no clip would be written: give --out DIR, --embed, or both",
            "--out DIR writes the WAVs and audition.json; --embed puts each clip in the JSON as a data:audio/wav;base64 URI",
        ));
    }
    game::check_workers(args.workers)?;
    Ok(())
}

fn gap(args: &Args) -> Result<Option<f64>, CliError> {
    if !args.concat {
        return Ok(None);
    }
    let Some(text) = &args.gap else {
        return Ok(Some(listen::DEFAULT_GAP_S));
    };
    parse_time(text)
        .ok()
        .filter(|g| *g <= MAX_GAP_S)
        .map(Some)
        .ok_or_else(|| {
            error::usage(
                "bad_gap",
                format!("--gap {text}: the silence between clips is 0 to {MAX_GAP_S} seconds"),
                "leave it out for 0.6 s",
            )
        })
}

fn labels(args: &Args, paths: &[PathBuf]) -> Result<Vec<String>, CliError> {
    let Some(text) = &args.labels else {
        return Ok(paths
            .iter()
            .enumerate()
            .map(|(i, p)| default_label(i, p))
            .collect());
    };
    let given: Vec<String> = text.split(',').map(|l| l.trim().to_owned()).collect();
    if given.len() != paths.len() || given.iter().any(String::is_empty) {
        let named = given.iter().filter(|l| !l.is_empty()).count();
        return Err(error::usage(
            "bad_labels",
            format!(
                "--labels names {named} of {} sources{}",
                paths.len(),
                if given.len() == paths.len() {
                    " (one is empty)"
                } else {
                    ""
                }
            ),
            "one label per source, comma-separated, none empty: --labels ref,v7",
        ));
    }
    Ok(given)
}

/// `--signals`, one per source (`None` where not said), checked: a patch can only be `synth`.
fn signals(
    args: &Args,
    paths: &[PathBuf],
    patches: &[bool],
) -> Result<Vec<Option<String>>, CliError> {
    let Some(text) = &args.signals else {
        return Ok(vec![None; paths.len()]);
    };
    let hint = "one per source, comma-separated: synth (the synth alone), track (its track after effects), mix (a full mix), reference (a sound to match) or - (the default)";
    let given: Vec<&str> = text.split(',').map(str::trim).collect();
    if given.len() != paths.len() {
        return Err(error::usage(
            "bad_signals",
            format!("--signals names {} of {} sources", given.len(), paths.len()),
            hint,
        ));
    }
    let mut out = Vec::with_capacity(given.len());
    for ((g, path), is_patch) in given.into_iter().zip(paths).zip(patches) {
        let said = match g {
            "-" | "" => None,
            k if SIGNALS.contains(&k) => Some(k.to_owned()),
            k => {
                return Err(error::usage(
                    "bad_signals",
                    format!("--signals: '{k}' is not a kind of sound"),
                    hint,
                )
                .suggest(error::nearest(k, SIGNALS.iter().copied())));
            }
        };
        if *is_patch && said.as_deref().is_some_and(|k| k != "synth") {
            return Err(error::usage(
                "bad_signals",
                format!(
                    "--signals: {} is a patch, rendered here as the synth alone, not '{}'",
                    patchio::show(path),
                    said.unwrap_or_default()
                ),
                "give a patch synth or -; render it, run it through its effects in the DAW and audition that file to hear a track",
            ));
        }
        out.push(said);
    }
    Ok(out)
}

/// The window from `--dur` (checked), when given.
fn dur_flag(args: &Args) -> Result<Option<f64>, CliError> {
    let Some(text) = &args.perf.dur else {
        return Ok(None);
    };
    let bad = || {
        error::usage(
            "bad_dur",
            format!("--dur {text}: the window is {MIN_DUR_S} to {MAX_WINDOW_S} seconds"),
            "--dur sets every clip's length (and a patch's render); 3 to 12 s suits a listener",
        )
    };
    let d = parse_time(text).map_err(|_| bad())?;
    if !(MIN_DUR_S..=MAX_WINDOW_S).contains(&d) {
        return Err(bad());
    }
    Ok(Some(d))
}

/// Run `enth audition`.
pub fn run(args: &Args, stdin: &str) -> Res {
    check(args)?;
    let gap_s = gap(args)?;
    let band = args
        .band
        .as_deref()
        .map(|b| parse_band(b, args.rate))
        .transpose()?;
    args.bpm.as_deref().map(parse_bpm).transpose()?;
    let dur = dur_flag(args)?;
    // The sources as given: paths, starts, labels, and every patch read (a bad one costs no render).
    let mut split = Vec::with_capacity(args.sources.len());
    for s in &args.sources {
        split.push(split_source(s)?);
    }
    let paths: Vec<PathBuf> = split.iter().map(|(p, _)| p.clone()).collect();
    let names = labels(args, &paths)?;
    let patches = paths
        .iter()
        .map(|p| is_patch(p))
        .collect::<Result<Vec<bool>, CliError>>()?;
    let said = signals(args, &paths, &patches)?;
    let mut given = Vec::with_capacity(split.len());
    for ((((path, start_s), label), signal), patch) in
        split.into_iter().zip(names).zip(said).zip(patches)
    {
        let (patch, notes) = if patch {
            let (p, n) = patchio::load(&path)?;
            (Some(p), n)
        } else {
            (None, Vec::new())
        };
        given.push(Given {
            path,
            start_s,
            label,
            signal,
            patch,
            notes,
        });
    }
    let has_patch = given.iter().any(|g| g.patch.is_some());
    let flag_perf = Perf::from_args(&args.perf, stdin)?;
    let mut notes: Vec<String> = given.iter().flat_map(|g| g.notes.clone()).collect();
    let plays = args.perf.perf.is_some()
        || args.perf.note.is_some()
        || args.perf.vel.is_some()
        || args.perf.hold.is_some();
    if !has_patch && plays {
        notes.push("the performance flags play patches; no patch was given".to_owned());
    }
    let perf = flag_perf.unwrap_or_else(Perf::default_perf);
    let bpm = perf.tempo(args.bpm.as_deref())?;
    let seed = perf.render_seed(args.seed);
    // The window, then the files decoded up to its end.
    let fixed = dur.or_else(|| has_patch.then_some(perf.dur_s));
    if let Some(w) = fixed
        && w > MAX_WINDOW_S
    {
        return Err(error::usage(
            "bad_dur",
            format!("the window would be the performance's {w} s; it is at most {MAX_WINDOW_S} s"),
            "give --dur (every clip's length), 3 to 12 s suits a listener",
        ));
    }
    let mut files: Vec<Option<File>> = Vec::with_capacity(given.len());
    for g in &given {
        if g.patch.is_some() {
            files.push(None);
            continue;
        }
        let up_to = g.start_s + fixed.unwrap_or(FILES_ONLY_MAX_S);
        // The window alone where the format seeks exactly (the same samples), else the file up to the window's end,
        // which also says what a file that cannot be read, or a start past the end, gets.
        let window = decode::decode_window(&g.path, &|| false, g.start_s, up_to)
            .map_err(|e| from_decode(&g.path, &e))?;
        let (decoded, first) = if let Some(w) = window {
            (w.decoded, w.first)
        } else {
            let d = decode::decode_path_up_to(&g.path, &|| false, up_to)
                .map_err(|e| from_decode(&g.path, &e))?;
            (d, 0)
        };
        let meta = (decoded.format == decode::Format::Wav)
            .then(|| wav_meta(&g.path))
            .flatten();
        let file = File {
            decoded,
            first,
            meta,
        };
        let len_s = file.len_s();
        if g.start_s >= len_s {
            return Err(error::invalid(
                "past_the_end",
                format!(
                    "{} is {len_s:.2} s long; its window would start at {} s",
                    patchio::show(&g.path),
                    g.start_s
                ),
                "give a start inside the file: FILE@SECONDS or FILE@m:ss",
            )
            .in_file(patchio::show(&g.path)));
        }
        files.push(Some(file));
    }
    let window_s = fixed.unwrap_or_else(|| {
        given
            .iter()
            .zip(&files)
            .filter_map(|(g, f)| f.as_ref().map(|f| f.len_s() - g.start_s))
            .fold(FILES_ONLY_MAX_S, f64::min)
            .max(MIN_DUR_S)
    });
    // The patches, rendered on the pool by index (the same bytes for any --workers).
    let jobs: Vec<(usize, &Patch, Perf)> = given
        .iter()
        .enumerate()
        .filter_map(|(i, g)| {
            g.patch.as_ref().map(|p| {
                let mut pf = perf.clone();
                pf.dur_s = g.start_s + window_s;
                (i, p, pf)
            })
        })
        .collect();
    for (i, _, pf) in &jobs {
        if pf.dur_s > MAX_DUR_S {
            return Err(error::usage(
                "bad_start",
                format!(
                    "{}: a render of {} s (its start plus the window) is longer than {MAX_DUR_S} s",
                    args.sources[*i], pf.dur_s
                ),
                "start a patch earlier, or give a shorter --dur",
            ));
        }
    }
    let renders = game::with_workers(args.workers, || {
        jobs.par_iter()
            .map(|(_, p, pf)| {
                Evaluator::new(pf, seed, enth_analysis::descriptors::Want::CORE)
                    .with_tempo(bpm)
                    .render(p, seed)
            })
            .collect::<Vec<_>>()
    })?;
    let mut rendered: Vec<Option<enth_render::RenderOutput>> = given.iter().map(|_| None).collect();
    for ((i, _, _), r) in jobs.iter().zip(renders) {
        rendered[*i] = Some(r?);
    }
    // The sources for the core.
    let mut prepared = Vec::with_capacity(given.len());
    for ((g, file), r) in given.into_iter().zip(files).zip(rendered) {
        let shown = patchio::show(&g.path);
        let p = match (g.patch, file, r) {
            (Some(patch), _, Some(r)) => {
                let mut pf = perf.clone();
                pf.dur_s = g.start_s + window_s;
                Prepared {
                    source: ClipSourceOut {
                        kind: "patch".to_owned(),
                        signal: "synth".to_owned(),
                        file: Some(shown),
                        patch_hash: Some(canon::exact_hash(&patch).to_hex()),
                        perf: Some(pf.played(bpm, seed).to_file()),
                        render: Some(RenderSettingsOut {
                            sample_rate: r.sample_rate,
                            seed,
                            bpm,
                            engine: enth_patch::file::ENGINE_VERSION.to_owned(),
                        }),
                        ..empty_source()
                    },
                    start_s: listen::frames(g.start_s, r.sample_rate) as f64
                        / f64::from(r.sample_rate),
                    audio: listen::Source {
                        start: listen::frames(g.start_s, r.sample_rate),
                        cut_in: g.start_s > 0.0,
                        rate: r.sample_rate,
                        channels: vec![r.left, r.right],
                        label: g.label.clone(),
                    },
                    label: g.label,
                }
            }
            (None, Some(f), _) => {
                let rate = f.decoded.sample_rate;
                Prepared {
                    source: ClipSourceOut {
                        kind: "audio".to_owned(),
                        signal: g.signal.clone().unwrap_or_else(|| {
                            if f.meta.is_some() {
                                "synth"
                            } else {
                                "unstated"
                            }
                            .to_owned()
                        }),
                        file: Some(shown),
                        decoded: Some(f.decoded.describe()),
                        sample_rate: Some(rate),
                        wavmeta: f.meta,
                        ..empty_source()
                    },
                    start_s: listen::frames(g.start_s, rate) as f64 / f64::from(rate),
                    audio: listen::Source {
                        start: listen::frames(g.start_s, rate).saturating_sub(f.first),
                        cut_in: g.start_s > 0.0,
                        rate,
                        channels: deinterleave(
                            &f.decoded.interleaved,
                            usize::from(f.decoded.channels),
                        ),
                        label: g.label.clone(),
                    },
                    label: g.label,
                }
            }
            _ => unreachable!("every source is a rendered patch or a decoded file"),
        };
        prepared.push(p);
    }
    notes.extend(signal_notes(&prepared));
    if !listen::PROVEN_RATES.contains(&args.rate) {
        notes.push(format!(
            "{} Hz is untested with audio models: 24000 and 32000 worked",
            args.rate
        ));
    }
    if window_s > LONG_WINDOW_S {
        notes.push(format!(
            "{window_s} s clips are longer than an audio model was heard to take (4 to 27 s)"
        ));
    }
    let settings = Settings {
        rate: args.rate,
        window_s,
        view: if args.side { View::Side } else { View::Mid },
        band,
        matched: !args.no_match,
        extra_db: args.gain.unwrap_or(0.0),
        gap_s,
    };
    let out = deliver(
        prepared,
        &settings,
        args.out.as_deref(),
        args.embed,
        notes,
        false,
    )?;
    let mut reply = Reply::keeping(&out, AUDITION_EXACT);
    for n in &out.notes {
        reply = reply.note(&format!("note: {n}"));
    }
    Ok(reply.text(table(&out)))
}

fn deinterleave(x: &[f32], channels: usize) -> Vec<Vec<f32>> {
    let n = channels.max(1);
    (0..n)
        .map(|c| x.iter().skip(c).step_by(n).copied().collect())
        .collect()
}

/// What a listener should know about the kinds of sound side by side (lane PRF): files nobody said, and a track or a
/// mix beside the synth alone.
fn signal_notes(prepared: &[Prepared]) -> Vec<String> {
    let of = |kinds: &[&str]| -> Vec<&str> {
        prepared
            .iter()
            .filter(|p| kinds.contains(&p.source.signal.as_str()))
            .map(|p| p.label.as_str())
            .collect()
    };
    let mut notes = Vec::new();
    let unstated = of(&["unstated"]);
    if !unstated.is_empty() {
        notes.push(format!(
            "not said what {} is (the synth alone, a track after its effects, a full mix, a reference): --signals says it, so a listener does not judge a mix's reverb as the patch's",
            unstated.join(", ")
        ));
    }
    let more = of(&["track", "mix"]);
    if !more.is_empty() && !of(&["synth"]).is_empty() {
        notes.push(format!(
            "{} carry more than the synth (effects, or a whole mix): judge the synth's part in them, not what surrounds it",
            more.join(", ")
        ));
    }
    notes
}

/// A source with every optional field empty.
pub(crate) fn empty_source() -> ClipSourceOut {
    ClipSourceOut {
        kind: String::new(),
        signal: String::new(),
        file: None,
        patch_hash: None,
        perf: None,
        render: None,
        decoded: None,
        sample_rate: None,
        wavmeta: None,
        candidate: None,
        scored: None,
    }
}

fn level_out(l: listen::Level) -> LevelOut {
    LevelOut {
        lufs: l.lufs,
        peak_dbfs: l.peak_dbfs,
    }
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), CliError> {
    std::fs::write(path, bytes).map_err(|e| error::write_failed(&patchio::show(path), &e))
}

/// Make the clips of `prepared` with `settings` ([`crate::listen::make`]), write them to `out` (with the manifest)
/// and embed them when asked: the `enth.audition/1` object. `notes` come first in its `notes`. The manifest's numbers
/// are rounded as `enth audition` prints them, or `exact` as `enth create` prints its record.
pub(crate) fn deliver(
    prepared: Vec<Prepared>,
    settings: &Settings,
    out: Option<&Path>,
    embed: bool,
    mut notes: Vec<String>,
    exact: bool,
) -> Result<AuditionOut, CliError> {
    if let Some(dir) = out {
        std::fs::create_dir_all(dir).map_err(|e| error::write_failed(&patchio::show(dir), &e))?;
    }
    let sources: Vec<listen::Source> = prepared.iter().map(|p| p.audio.clone()).collect();
    let made = listen::make(&sources, settings);
    notes.extend(made.notes.iter().cloned());
    let rate = settings.rate;
    let mut clips = Vec::with_capacity(prepared.len());
    for (i, (p, c)) in prepared.into_iter().zip(&made.clips).enumerate() {
        let (mut file, mut data_uri) = (None, None);
        if made.joined.is_none() {
            let bytes = listen::wav_bytes(&c.pcm, rate);
            if let Some(dir) = out {
                let path = dir.join(format!("{:02}-{}.wav", i + 1, slug(&p.label)));
                write(&path, &bytes)?;
                file = Some(patchio::show(&path));
            }
            if embed {
                data_uri = Some(listen::data_uri(&bytes));
            }
        }
        clips.push(ClipOut {
            label: p.label,
            source: p.source,
            start_s: p.start_s,
            source_s: c.source_s,
            fade_in: c.fade_in,
            fade_out: c.fade_out,
            original: level_out(c.original),
            heard: level_out(c.heard),
            gain_db: c.gain_db,
            out: level_out(c.out),
            file,
            data_uri,
            at_s: None,
        });
    }
    let concat = match &made.joined {
        Some(j) => {
            for (c, at) in clips.iter_mut().zip(&j.at_s) {
                c.at_s = Some(*at);
            }
            let bytes = listen::wav_bytes(&j.pcm, rate);
            let file = match out {
                Some(dir) => {
                    let path = dir.join("concat.wav");
                    write(&path, &bytes)?;
                    Some(patchio::show(&path))
                }
                None => None,
            };
            Some(ConcatOut {
                gap_s: j.gap_s,
                dur_s: j.pcm.len() as f64 / f64::from(rate),
                label: clips
                    .iter()
                    .map(|c| {
                        format!(
                            "{} at {} s",
                            c.label,
                            crate::out::round4(c.at_s.unwrap_or(0.0))
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" | "),
                file,
                data_uri: embed.then(|| listen::data_uri(&bytes)),
            })
        }
        None => None,
    };
    let manifest = out.map(|d| patchio::show(&d.join(MANIFEST)));
    let mut result = AuditionOut {
        schema: ids::AUDITION.to_owned(),
        format: ClipFormatOut {
            container: "WAV".to_owned(),
            encoding: "PCM".to_owned(),
            bits: 16,
            channels: 1,
            sample_rate: rate,
            mime: "audio/wav".to_owned(),
        },
        window_s: settings.window_s,
        view: settings.view.name().to_owned(),
        band: settings.band.map(|b| BandOut {
            lo_hz: b.lo_hz,
            hi_hz: b.hi_hz,
            filter: listen::band::FILTER.to_owned(),
        }),
        level: LevelSetOut {
            matched: settings.matched,
            measure: listen::MEASURE.to_owned(),
            target_lufs: settings.matched.then_some(listen::TARGET_LUFS),
            max_boost_db: listen::MAX_BOOST_DB,
            extra_db: settings.extra_db,
            ceiling_dbfs: listen::CEILING_DBFS,
            cut_db: made.cut_db,
        },
        fade_ms: listen::FADE_MS,
        clips,
        concat,
        manifest,
        notes,
        hint: String::new(),
    };
    result.hint = hint(&result, embed, out.is_some());
    if let Some(dir) = out {
        let mut bare = result.clone();
        for c in &mut bare.clips {
            c.data_uri = None;
        }
        if let Some(c) = &mut bare.concat {
            c.data_uri = None;
        }
        let value = if exact {
            serde_json::to_value(&bare)
                .unwrap_or_else(|e| unreachable!("an audition always serialises: {e}"))
        } else {
            crate::out::to_value_keeping(&bare, AUDITION_EXACT)
        };
        let mut text = serde_json::to_string_pretty(&value)
            .unwrap_or_else(|e| unreachable!("a JSON value always prints: {e}"));
        text.push('\n');
        write(&dir.join(MANIFEST), text.as_bytes())?;
    }
    Ok(result)
}

fn hint(o: &AuditionOut, embed: bool, files: bool) -> String {
    let how = match (embed, files) {
        (true, _) => {
            "hand each clip to the listener as audio (`data_uri` is ready for an audio attachment)"
        }
        (false, _) => {
            "hand each `file` to the listener as audio (an exec tool sends `data:audio/wav;base64,` + the file's base64)"
        }
    };
    let what = if o.concat.is_some() {
        "one joined clip, its parts at `at_s`"
    } else {
        "one clip per source"
    };
    let level = if o.level.matched {
        "the clips are level-matched (`gain_db`; `original` is each source's own level), so judge timbre, not loudness; --no-match keeps the level differences"
    } else {
        "the clips keep their level differences (--no-match)"
    };
    format!(
        "{how}, its `label` as text beside it ({what}); {level}; --band 1.5k- zooms into the highs, --side hears the width"
    )
}

/// What a terminal shows: one line per clip.
fn table(o: &AuditionOut) -> String {
    use std::fmt::Write as _;
    let mut s = String::new();
    let _ = writeln!(
        s,
        "{} clips, {} s each, mono 16-bit {} Hz, view {}{}{}",
        o.clips.len(),
        crate::out::round4(o.window_s),
        o.format.sample_rate,
        o.view,
        o.band
            .as_ref()
            .map(|b| format!(
                ", band {}-{} Hz",
                b.lo_hz.map_or(String::new(), |v| format!("{v}")),
                b.hi_hz.map_or(String::new(), |v| format!("{v}"))
            ))
            .unwrap_or_default(),
        if o.level.matched {
            ", matched to -20 LUFS"
        } else {
            ", not matched"
        }
    );
    let fmt = |v: Option<f64>| v.map_or_else(|| "-".to_owned(), |v| format!("{v:.1}"));
    let _ = writeln!(
        s,
        "label                     original LUFS  gain dB  out LUFS  file"
    );
    for c in &o.clips {
        let _ = writeln!(
            s,
            "{:<25} {:>13}  {:>7.1}  {:>8}  {}",
            c.label,
            fmt(c.original.lufs),
            c.gain_db,
            fmt(c.out.lufs),
            c.file.as_deref().unwrap_or("-")
        );
    }
    if let Some(c) = &o.concat {
        let _ = writeln!(
            s,
            "joined: {} ({})",
            c.file.as_deref().unwrap_or("-"),
            c.label
        );
    }
    let _ = writeln!(s, "hint: {}", o.hint);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_parse_in_every_form() {
        for (t, want) in [
            ("12.5", 12.5),
            ("12.5s", 12.5),
            ("800ms", 0.8),
            ("2:42", 162.0),
            ("1:02:03.5", 3723.5),
            ("0:00", 0.0),
        ] {
            assert_eq!(parse_clock(t), Some(want), "{t}");
        }
        for t in ["", "x", "1:2:3:4", "-3", "1:-2", "2:4x"] {
            assert_eq!(parse_clock(t), None, "{t}");
        }
        let (p, s) = split_source("missing-ref.flac@2:42").unwrap();
        assert_eq!((p, s), (PathBuf::from("missing-ref.flac"), 162.0));
        let (p, s) = split_source("take@2.wav").unwrap();
        assert_eq!((p, s), (PathBuf::from("take@2.wav"), 0.0));
    }

    #[test]
    fn bands_parse_and_refuse() {
        let b = parse_band("1.5k-", 24_000).unwrap();
        assert_eq!((b.lo_hz, b.hi_hz), (Some(1500.0), None));
        let b = parse_band("0-300", 24_000).unwrap();
        assert_eq!((b.lo_hz, b.hi_hz), (None, Some(300.0)));
        let b = parse_band("-300hz", 24_000).unwrap();
        assert_eq!((b.lo_hz, b.hi_hz), (None, Some(300.0)));
        let b = parse_band("200-2kHz", 24_000).unwrap();
        assert_eq!((b.lo_hz, b.hi_hz), (Some(200.0), Some(2000.0)));
        for bad in ["", "-", "300", "2k-200", "1x-", "0-11k"] {
            assert_eq!(
                parse_band(bad, 24_000).unwrap_err().code(),
                "bad_band",
                "{bad}"
            );
        }
    }

    #[test]
    fn labels_become_file_names() {
        assert_eq!(slug("A: ref.flac"), "a-ref-flac");
        assert_eq!(slug("rank 2"), "rank-2");
        assert_eq!(slug("::"), "clip");
        assert_eq!(default_label(0, Path::new("/x/kick.wav")), "A: kick.wav");
        assert_eq!(default_label(26, Path::new("k.wav")), "27: k.wav");
    }
}
