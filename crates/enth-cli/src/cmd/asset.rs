//! **Owner: lane TEX** (2026-12-15). `enth asset`: the audio assets a patch carries (docs/assets.md, ADR-0008;
//! docs/agent-cli.md, "Audio assets in a patch (`enth asset`)").
//!
//! ```text
//! enth asset list    PATCH
//! enth asset add     PATCH SOUND[@START] [--length TIME] [--name TEXT] [--source TEXT] [--licence TEXT] [--to MODULE]
//!                    [--out PATCH] [--dry-run]
//! enth asset verify  PATCH
//! enth asset extract PATCH ID [--out WAV]
//! enth asset strip   PATCH [ID]... [--out PATCH] [--dry-run]
//! ```
//!
//! **`add`** decodes a sound file (WAV, AIFF, FLAC, Ogg Vorbis, MP3: the decoder `enth create` uses, so no new
//! dependency), takes the channels' mean in `f64`, and quantises each sample to 16 bits as `round_half_even(x ×
//! 32768)` clamped to −32768..32767 (no dither: the same file gives the same samples everywhere, and a 16-bit file's
//! own samples come back exactly). The id is the hash of those samples at the file's rate (a file at 192 kHz or above
//! is first decimated 2:1 by the decoder). When the patch already lists that id without its data (a missing asset),
//! `add` puts the data back: **recovery**. `--to` gives a module of an asset kind the entry to play. A sound longer
//! than an asset holds (131,072 frames) is refused, never cut silently: `--length` (and `SOUND@START`) choose the part.
//! Without `--source` and `--licence` the entry is written with a `provenance_missing` warning.
//!
//! **`strip`** removes the data and keeps each entry as a reference (id, rate, frames, provenance), so a patch can be
//! shared without the sound; the modules that play it are silent until `add` puts the same samples back. **`extract`**
//! writes the samples as a mono 16-bit WAV, exactly: adding that WAV back gives the same id.
//!
//! **Outputs:** `enth.asset-list/1`, `enth.asset-add/1`, `enth.asset-verify/1` (exit 1 when an entry is missing or
//! damaged), `enth.asset-extract/1`, `enth.asset-strip/1`. **Errors:** exit 2 `bad_start`, `bad_length`, `bad_text`;
//! exit 3 `asset_too_long`, `asset_missing`, `bad_asset`, `unknown_asset`, `too_many`, `no_asset_input`, the sound
//! file's `unknown_format`, `bad_file`, `sample_rate`, `no_audio`, plus a patch's own codes; exit 4 `write_failed`;
//! exit 5 `file_not_found`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use enth_patch::asset::{Asset, AssetId, MAX_ASSETS, MAX_EMBEDDED_FRAMES, MAX_FRAMES};
use enth_patch::{ModuleId, Op, Patch, apply_all};

use super::audition::{from_decode, split_source};
use super::create::decode;
use super::{Reply, Res};
use crate::error::{self, CliError, Ctx, EXIT_CHECK_FAILED};
use crate::listen;
use crate::patchio;
use crate::perf::parse_time;
use crate::schema::{
    AssetAddOut, AssetCheckOut, AssetExtractOut, AssetListOut, AssetOut, AssetStripOut,
    AssetVerifyOut, ids,
};

/// `enth asset`'s arguments.
#[derive(Clone, Debug, PartialEq, clap::Args)]
pub struct Args {
    #[command(subcommand)]
    pub cmd: Sub,
}

/// `enth asset`'s subcommands.
#[derive(Clone, Debug, PartialEq, clap::Subcommand)]
pub enum Sub {
    /// The patch's assets: id, rate, length, present or missing, provenance, and the modules that play each.
    List {
        /// The patch file.
        patch: PathBuf,
    },
    /// Put a sound file into the patch as an asset (mono 16-bit), or put a missing asset's data back.
    Add(AddArgs),
    /// Check that every asset's data is there and hashes to its id (exit 1 if not), and how to recover the rest.
    Verify {
        /// The patch file.
        patch: PathBuf,
    },
    /// Write an asset as a mono 16-bit WAV, exactly (adding it back gives the same id).
    Extract {
        /// The patch file.
        patch: PathBuf,
        /// The asset's id: 64 hex digits, or 8 or more that start exactly one.
        id: String,
        /// The WAV to write (default: beside the patch, `<patch name>-<id>.wav`).
        #[arg(long, value_name = "WAV")]
        out: Option<PathBuf>,
    },
    /// Remove assets' data, keeping each as a reference (the modules that play it go silent until `add` puts it back).
    Strip {
        /// The patch file.
        patch: PathBuf,
        /// The assets to strip (ids or 8+ digit prefixes); none: all.
        ids: Vec<String>,
        /// Write the result here instead of over the input.
        #[arg(long, value_name = "PATCH")]
        out: Option<PathBuf>,
        /// Show what would change; write nothing.
        #[arg(long)]
        dry_run: bool,
    },
}

/// `enth asset add`'s arguments.
#[derive(Clone, Debug, PartialEq, clap::Args)]
pub struct AddArgs {
    /// The patch file.
    pub patch: PathBuf,
    /// A sound file (WAV, AIFF, FLAC, Ogg Vorbis, MP3). `SOUND@START` starts there (`@0.5`, `@120ms`).
    #[arg(value_name = "SOUND[@START]")]
    pub sound: String,
    /// How much to take from the start (`300ms`, `1.5`); default: to the end of the file, which must then fit an asset
    /// (131,072 frames: 2.73 s at 48 kHz).
    #[arg(long, value_name = "TIME")]
    pub length: Option<String>,
    /// A display name (default: the file's name), at most 64 bytes.
    #[arg(long, value_name = "TEXT")]
    pub name: Option<String>,
    /// Where the sound comes from ("synthesised by …", "recorded by …"), at most 256 bytes; it travels with the patch.
    #[arg(long, value_name = "TEXT")]
    pub source: Option<String>,
    /// Its licence (`CC0-1.0`, `CC-BY-4.0`, "own recording"), at most 256 bytes; it travels with the patch.
    #[arg(long, value_name = "TEXT", alias = "license")]
    pub licence: Option<String>,
    /// Give this module (of an asset kind) the asset to play.
    #[arg(long, value_name = "MODULE")]
    pub to: Option<String>,
    /// Write the result here instead of over the input.
    #[arg(long, value_name = "PATCH")]
    pub out: Option<PathBuf>,
    /// Show what would change; write nothing.
    #[arg(long)]
    pub dry_run: bool,
}

/// Run `enth asset`.
pub fn run(args: &Args) -> Res {
    match &args.cmd {
        Sub::List { patch } => list(patch),
        Sub::Add(a) => add(a),
        Sub::Verify { patch } => verify(patch),
        Sub::Extract { patch, id, out } => extract(patch, id, out.as_deref()),
        Sub::Strip {
            patch,
            ids,
            out,
            dry_run,
        } => strip(patch, ids, out.as_deref(), *dry_run),
    }
}

/// An entry as the outputs show it.
pub(crate) fn asset_out(p: &Patch, a: &Asset) -> AssetOut {
    let status = if a.is_present() {
        "present"
    } else if a.is_damaged() {
        "damaged"
    } else {
        "missing"
    };
    let peak_db = a.pcm().and_then(|s| {
        let peak = s.iter().map(|x| i32::from(*x).abs()).max().unwrap_or(0);
        (peak > 0).then(|| round2(20.0 * (f64::from(peak) / 32768.0).log10()))
    });
    AssetOut {
        id: a.id().to_hex(),
        short: a.id().short(),
        rate: a.rate(),
        frames: a.frames(),
        seconds: a.seconds(),
        status: status.to_owned(),
        name: a.name.clone(),
        source: a.source.clone(),
        licence: a.licence.clone(),
        used_by: p
            .assets
            .users(&a.id())
            .iter()
            .map(ToString::to_string)
            .collect(),
        peak_db,
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// The id a text names in the patch (full or a unique prefix of 8+ digits), or exit 3 `unknown_asset`.
fn resolve(p: &Patch, text: &str, file: &str) -> Result<AssetId, CliError> {
    p.assets
        .resolve(text)
        .ok()
        .filter(|id| p.assets.get(id).is_some())
        .ok_or_else(|| {
            let known: Vec<String> = p.assets.entries.keys().map(AssetId::short).collect();
            let hint = if known.is_empty() {
                "the patch has no assets".to_owned()
            } else {
                format!(
                    "its assets are {} (`enth asset list {file}`)",
                    known.join(", ")
                )
            };
            error::invalid(
                "unknown_asset",
                format!("{file} has no asset '{text}'"),
                hint,
            )
            .in_file(file)
        })
}

fn list(path: &Path) -> Res {
    let (p, notes) = patchio::load(path)?;
    let assets: Vec<AssetOut> = p
        .assets
        .entries
        .values()
        .map(|a| asset_out(&p, a))
        .collect();
    let missing = assets.iter().filter(|a| a.status != "present").count() as u32;
    let out = AssetListOut {
        schema: ids::ASSET_LIST.to_owned(),
        patch: patchio::show(path),
        assets,
        embedded_frames: p.assets.embedded_frames(),
        max_embedded_frames: MAX_EMBEDDED_FRAMES,
        max_assets: MAX_ASSETS as u32,
        missing,
    };
    let mut r = Reply::new(&out).columns(&["short", "status", "rate", "frames", "used_by"]);
    for n in notes {
        r = r.note(&n);
    }
    Ok(r)
}

/// The command that puts a missing entry's data back.
fn recover_cmd(patch: &str, a: &Asset) -> String {
    let sound = a.name.as_deref().map_or_else(
        || "SOUND".to_owned(),
        |n| {
            if Path::new(n).extension().is_some() {
                n.to_owned()
            } else {
                format!("{n}.wav")
            }
        },
    );
    format!("enth asset add {patch} {sound}")
}

fn verify(path: &Path) -> Res {
    let (p, _) = patchio::load(path)?;
    let shown = patchio::show(path);
    let assets: Vec<AssetCheckOut> = p
        .assets
        .entries
        .values()
        .map(|a| AssetCheckOut {
            asset: asset_out(&p, a),
            recover: (!a.is_present()).then(|| recover_cmd(&shown, a)),
        })
        .collect();
    let ok = assets.iter().all(|a| a.recover.is_none());
    let mut notes = Vec::new();
    for c in assets.iter().filter(|c| c.recover.is_some()) {
        let who = if c.asset.used_by.is_empty() {
            "no module plays it".to_owned()
        } else {
            format!("{} plays silence", c.asset.used_by.join(", "))
        };
        notes.push(format!(
            "asset {} ({}) is {}: {who}; its data is any sound whose 16-bit mono samples at {} Hz hash to the id, \
             e.g. the file it came from",
            c.asset.short,
            c.asset.name.as_deref().unwrap_or("no name"),
            c.asset.status,
            c.asset.rate
        ));
    }
    let out = AssetVerifyOut {
        schema: ids::ASSET_VERIFY.to_owned(),
        patch: shown,
        ok,
        assets,
        notes,
    };
    let r = Reply::new(&out);
    Ok(if ok { r } else { r.code(EXIT_CHECK_FAILED) })
}

fn extract(path: &Path, text: &str, out: Option<&Path>) -> Res {
    let (p, _) = patchio::load(path)?;
    let shown = patchio::show(path);
    let id = resolve(&p, text, &shown)?;
    let a = p.assets.get(&id).expect("resolved");
    let Some(pcm) = a.pcm() else {
        return Err(error::invalid(
            "asset_missing",
            format!("asset {} has no data in {shown}", id.short()),
            format!("put it back first: {}", recover_cmd(&shown, a)),
        )
        .in_file(&shown));
    };
    let wav = out.map_or_else(
        || {
            let w = patchio::with_wav_extension(path);
            let stem = w
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            w.with_file_name(format!("{stem}-{}.wav", id.short()))
        },
        Path::to_path_buf,
    );
    let wav_shown = patchio::show(&wav);
    std::fs::write(&wav, listen::wav_bytes(pcm, a.rate()))
        .map_err(|e| error::write_failed(&wav_shown, &e))?;
    Ok(Reply::new(&AssetExtractOut {
        schema: ids::ASSET_EXTRACT.to_owned(),
        asset: asset_out(&p, a),
        wav: wav_shown,
    }))
}

fn strip(path: &Path, texts: &[String], out: Option<&Path>, dry_run: bool) -> Res {
    let (mut p, _) = patchio::load(path)?;
    let shown = patchio::show(path);
    let chosen: Vec<AssetId> = if texts.is_empty() {
        p.assets.entries.keys().copied().collect()
    } else {
        texts
            .iter()
            .map(|t| resolve(&p, t, &shown))
            .collect::<Result<_, _>>()?
    };
    let before = file_bytes(&p);
    let ops: Vec<Op> = chosen
        .iter()
        .filter_map(|id| p.assets.get(id))
        .filter(|a| a.is_present())
        .map(|a| Op::SetAsset {
            id: a.id(),
            asset: Some(Arc::new(a.stripped())),
        })
        .collect();
    let stripped: Vec<String> = ops
        .iter()
        .filter_map(|op| match op {
            Op::SetAsset { id, .. } => Some(id.to_hex()),
            _ => None,
        })
        .collect();
    apply_all(&mut p, &ops).map_err(|e| {
        error::from_patch_error(
            &format!("ops[{}]", e.index),
            &e.error,
            Ctx {
                patch: Some(&p),
                file: Some(&shown),
                ..Ctx::default()
            },
        )
    })?;
    let after = file_bytes(&p);
    let target = out.unwrap_or(path);
    let mut notes = Vec::new();
    for id in &chosen {
        let Some(a) = p.assets.get(id) else { continue };
        let users = p.assets.users(id);
        if !users.is_empty() {
            notes.push(format!(
                "{} now plays silence; `{}` puts asset {} back",
                users
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
                recover_cmd(&patchio::show(target), a),
                id.short()
            ));
        }
    }
    let written = if dry_run || (ops.is_empty() && out.is_none()) {
        None
    } else {
        patchio::write(target, &p)?;
        Some(patchio::show(target))
    };
    Ok(Reply::new(&AssetStripOut {
        schema: ids::ASSET_STRIP.to_owned(),
        patch: written,
        stripped,
        bytes_before: before,
        bytes_after: after,
        notes,
    }))
}

/// The size of the file `patchio::write` writes for a patch.
fn file_bytes(p: &Patch) -> u64 {
    p.to_json_pretty().len() as u64 + 1
}

/// `--length`, checked (s).
fn length_s(text: Option<&str>) -> Result<Option<f64>, CliError> {
    let Some(t) = text else { return Ok(None) };
    parse_time(t)
        .ok()
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(Some)
        .ok_or_else(|| {
            error::usage(
                "bad_length",
                format!("--length {t}: not a length"),
                "give seconds (1.5, 1.5s) or milliseconds (300ms)",
            )
        })
}

/// A provenance text, checked against its cap.
fn text_arg(flag: &str, text: Option<&String>, max: usize) -> Result<Option<String>, CliError> {
    match text.map(|t| t.trim()) {
        None | Some("") => Ok(None),
        Some(t) if t.len() > max || t.chars().any(char::is_control) => Err(error::usage(
            "bad_text",
            format!(
                "{flag}: at most {max} bytes on one line ({} given)",
                t.len()
            ),
            "shorten it; the full story belongs in the patch's description",
        )),
        Some(t) => Ok(Some(t.to_owned())),
    }
}

/// The first `max` bytes of `s` on a character boundary.
fn clip(s: &str, max: usize) -> String {
    let mut end = s.len().min(max);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_owned()
}

/// One sample of the mean of the channels, quantised to 16 bits: `round_half_even(x × 32768)`, clamped.
pub(crate) fn quantise(x: f64) -> i16 {
    (x * 32768.0).round_ties_even().clamp(-32768.0, 32767.0) as i16
}

/// The decoded sound, mono 16-bit: its rate, samples, the decoder's line and warnings.
struct Sound {
    rate: u32,
    pcm: Vec<i16>,
    decoded: String,
    warnings: Vec<String>,
}

fn read_sound(path: &Path, start_s: f64, length: Option<f64>) -> Result<Sound, CliError> {
    let shown = patchio::show(path);
    // Read a frame's worth past what an asset holds at 8 kHz, so "too long" is seen rather than cut.
    let limit = match length {
        Some(l) => start_s + l,
        None => start_s + f64::from(MAX_FRAMES + 1) / 8_000.0,
    };
    let d = decode::decode_path_up_to(path, &|| false, limit.min(decode::MAX_DECODE_S))
        .map_err(|e| from_decode(path, &e))?;
    let rate = d.sample_rate;
    let ch = usize::from(d.channels.max(1));
    let frames = d.frames();
    let first = listen::frames(start_s, rate);
    if first >= frames {
        return Err(error::invalid(
            "past_the_end",
            format!(
                "{shown} is {:.3} s long; the asset would start at {start_s} s",
                frames as f64 / f64::from(rate)
            ),
            "give a start inside the file: SOUND@SECONDS",
        )
        .in_file(&shown));
    }
    let want = length.map_or(frames - first, |l| listen::frames(l, rate).max(1));
    let n = want.min(frames - first);
    if n > MAX_FRAMES as usize || (length.is_none() && d.truncated) {
        return Err(error::invalid(
            "asset_too_long",
            format!(
                "{shown} gives {}{} frames from {start_s} s at {rate} Hz; an asset holds at most {MAX_FRAMES} ({:.2} s at this rate)",
                if d.truncated { "more than " } else { "" },
                n,
                f64::from(MAX_FRAMES) / f64::from(rate)
            ),
            "take a part of it with --length (and SOUND@START): an attack or a grain source needs a second or two",
        )
        .in_file(&shown));
    }
    let mut warnings: Vec<String> = d
        .notes()
        .into_iter()
        .filter(|n| n.starts_with("decimated"))
        .collect();
    if length.is_some_and(|_| n < want) {
        warnings.push(format!(
            "the file ends {:.3} s after the start: the asset is that long",
            n as f64 / f64::from(rate)
        ));
    }
    if ch > 1 {
        warnings.push(format!(
            "{ch} channels: the asset is their mean (an asset is mono)"
        ));
    }
    let scale = 1.0 / ch as f64;
    let mut clipped = 0usize;
    let pcm: Vec<i16> = (first..first + n)
        .map(|i| {
            let x = d.interleaved[i * ch..(i + 1) * ch]
                .iter()
                .map(|&s| f64::from(s))
                .sum::<f64>()
                * scale;
            if x >= 32767.0 / 32768.0 + 0.5 / 32768.0 {
                clipped += 1;
            }
            quantise(x)
        })
        .collect();
    if clipped > 0 {
        warnings.push(format!(
            "{clipped} samples at +1.0 or above were clamped to 32767"
        ));
    }
    if d.bits.is_none_or(|b| b > 16) {
        warnings.push(
            "quantised to 16 bits (round half to even, no dither): the sound loses what lies below -96 dBFS"
                .to_owned(),
        );
    }
    Ok(Sound {
        rate,
        pcm,
        decoded: d.describe(),
        warnings,
    })
}

fn add(args: &AddArgs) -> Res {
    let (mut p, _) = patchio::load(&args.patch)?;
    let patch_shown = patchio::show(&args.patch);
    let (path, start_s) = split_source(&args.sound)?;
    let length = length_s(args.length.as_deref())?;
    let name = text_arg(
        "--name",
        args.name.as_ref(),
        enth_patch::asset::MAX_NAME_BYTES,
    )?;
    let source = text_arg(
        "--source",
        args.source.as_ref(),
        enth_patch::asset::MAX_NOTE_BYTES,
    )?;
    let licence = text_arg(
        "--licence",
        args.licence.as_ref(),
        enth_patch::asset::MAX_NOTE_BYTES,
    )?;
    let to = match &args.to {
        Some(t) => Some(ModuleId::new(t).map_err(|e| {
            error::from_patch_error(
                "--to",
                &enth_patch::PatchError::from(e),
                Ctx {
                    patch: Some(&p),
                    ..Ctx::default()
                },
            )
        })?),
        None => None,
    };
    let sound = read_sound(&path, start_s, length)?;
    let mut warnings = sound.warnings;
    let bare = Asset::from_pcm(sound.rate, sound.pcm).map_err(|e| {
        error::invalid(
            "bad_asset",
            e.0,
            "an asset is 8 to 192 kHz and 1 to 131072 frames",
        )
        .in_file(patchio::show(&path))
    })?;
    let id = bare.id();
    let old = p.assets.get(&id).cloned();
    let file_name = path
        .file_name()
        .map(|n| clip(&n.to_string_lossy(), enth_patch::asset::MAX_NAME_BYTES));
    // Given provenance wins; otherwise what the entry had (a recovered reference keeps its notes), else the file name.
    let keep = |given: Option<String>, had: Option<&String>| given.or_else(|| had.cloned());
    let asset = bare
        .with_provenance(
            keep(name, old.as_ref().and_then(|o| o.name.as_ref())).or(file_name),
            keep(source, old.as_ref().and_then(|o| o.source.as_ref())),
            keep(licence, old.as_ref().and_then(|o| o.licence.as_ref())),
        )
        .map_err(|e| error::usage("bad_text", e.0, "shorten it"))?;
    let outcome = match &old {
        None => "added",
        Some(o) if !o.is_present() => "recovered",
        Some(_) => "unchanged",
    };
    let missing: Vec<&str> = [("source", &asset.source), ("licence", &asset.licence)]
        .into_iter()
        .filter(|(_, v)| v.is_none())
        .map(|(k, _)| k)
        .collect();
    if !missing.is_empty() {
        warnings.push(format!(
            "provenance_missing: the asset has no {}; say where the sound comes from and under which licence with \
             --source and --licence (they travel with the patch)",
            missing.join(" and no ")
        ));
    }
    let mut ops = vec![Op::SetAsset {
        id,
        asset: Some(Arc::new(asset)),
    }];
    if let Some(m) = &to {
        ops.push(Op::UseAsset {
            module: m.clone(),
            asset: Some(id),
        });
    }
    let before = p.clone();
    apply_all(&mut p, &ops).map_err(|e| {
        let at = if e.index == 0 { "assets" } else { "--to" };
        error::from_patch_error(
            at,
            &e.error,
            Ctx {
                patch: Some(&before),
                file: Some(&patch_shown),
                ..Ctx::default()
            },
        )
    })?;
    let written = if args.dry_run {
        None
    } else {
        let target = args.out.as_deref().unwrap_or(&args.patch);
        patchio::write(target, &p)?;
        Some(patchio::show(target))
    };
    let entry = p.assets.get(&id).expect("just put");
    let out = AssetAddOut {
        schema: ids::ASSET_ADD.to_owned(),
        patch: written,
        sound: patchio::show(&path),
        decoded: sound.decoded,
        asset: asset_out(&p, entry),
        outcome: outcome.to_owned(),
        to: to.map(|m| m.to_string()),
        ops: ops.len(),
        warnings: warnings.clone(),
    };
    let mut r = Reply::new(&out);
    for w in warnings
        .iter()
        .filter(|w| w.starts_with("provenance_missing"))
    {
        r = r.note(&format!("warning: {w}"));
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::quantise;

    #[test]
    fn quantising_rounds_half_to_even_and_clamps() {
        assert_eq!(quantise(0.0), 0);
        assert_eq!(quantise(1.0), 32767);
        assert_eq!(quantise(-1.0), -32768);
        assert_eq!(quantise(-2.0), -32768);
        assert_eq!(quantise(0.5 / 32768.0), 0);
        assert_eq!(quantise(1.5 / 32768.0), 2);
        assert_eq!(quantise(-0.5 / 32768.0), 0);
        // A 16-bit sample read as x / 32768 comes back exactly.
        for s in [-32768i32, -12345, -1, 1, 4096, 32767] {
            assert_eq!(i32::from(quantise(f64::from(s) / 32768.0)), s);
        }
    }
}
