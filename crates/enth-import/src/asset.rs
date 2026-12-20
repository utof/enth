//! A sound file as an asset of a patch: what `enth asset add` does, and what the editor does with a file dropped on an
//! `attack` or a `grain` card (lane TEX wrote it in the CLI; lane UIC moved it here so both run this code).
//!
//! [`read`] decodes a file (the decoder `enth create` uses), takes the part asked for, the channels' mean in `f64`,
//! and quantises each sample to 16 bits as `round_half_even(x × 32768)` clamped to −32768..32767 (no dither: the same
//! file gives the same samples everywhere, and a 16-bit file's own samples come back exactly); the id is the hash of
//! those samples at the file's rate (a file at 192 kHz or above is first decimated 2:1 by the decoder). A sound longer
//! than an asset holds (131,072 frames) is refused, never cut silently. [`store`] gives the entry its provenance
//! (given, else what a reference with that id had, else the file's name) and makes the ops: the entry, then the
//! binding. Without a source and a licence the entry is written with a `provenance_missing` warning.

use std::path::Path;
use std::sync::Arc;

use enth_patch::asset::{Asset, AssetId, MAX_FRAMES, MAX_NAME_BYTES};
use enth_patch::{ModuleId, Op, Patch};

use crate::decode;
use crate::error::ImportError;

/// The frames of `seconds` at `rate`, rounded (the CLI's `listen::frames`).
pub fn frames(seconds: f64, rate: u32) -> usize {
    (seconds * f64::from(rate)).round().max(0.0) as usize
}

/// One sample of the mean of the channels, quantised to 16 bits: `round_half_even(x × 32768)`, clamped.
pub fn quantise(x: f64) -> i16 {
    (x * 32768.0).round_ties_even().clamp(-32768.0, 32767.0) as i16
}

/// The first `max` bytes of `s` on a character boundary.
pub fn clip(s: &str, max: usize) -> String {
    let mut end = s.len().min(max);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_owned()
}

/// A file's name as an entry's default name: its last component, at most [`MAX_NAME_BYTES`].
pub fn file_name(path: &Path) -> Option<String> {
    path.file_name()
        .map(|n| clip(&n.to_string_lossy(), MAX_NAME_BYTES))
}

/// A sound file read as an asset: the entry without provenance (its id computed), the file's name, the decoder's line
/// and the warnings.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    /// The canonical PCM and its id; no provenance yet ([`store`] gives it).
    pub asset: Asset,
    /// The file's name ([`file_name`]), the entry's default name.
    pub name: Option<String>,
    /// How it decoded, in a line ("WAV, 16-bit, 48000 Hz, mono").
    pub decoded: String,
    /// What the user should know (decimated, cut short by the file's end, channels averaged, clamped, quantised).
    pub warnings: Vec<String>,
}

/// Reads the file at `path` (shown as `shown` in messages) as an asset: from `start_s` seconds, `length` seconds of it
/// or to its end, which must then fit an asset. `stop` is polled between the decoder's chunks. The decode holds at
/// most [`decode::MAX_DECODE_BYTES`] of samples ([`read_capped`] names another cap).
///
/// # Errors
/// The decoder's (`file_not_found`, `unknown_format`, `bad_file`, `sample_rate`, `no_audio`, `cancelled`),
/// `past_the_end`, `asset_too_long`, `bad_asset`.
pub fn read(
    path: &Path,
    shown: &str,
    start_s: f64,
    length: Option<f64>,
    stop: &dyn Fn() -> bool,
) -> Result<Sound, ImportError> {
    read_capped(path, shown, start_s, length, decode::MAX_DECODE_BYTES, stop)
}

/// [`read`] whose decode holds at most `max_bytes` of samples (lane IMP: a drop on a card reads with
/// [`crate::job::DROP_MAX_BYTES`]); a file that would need more is refused (`bad_file`,
/// [`decode::decode_path_capped`]).
///
/// # Errors
/// As [`read`].
pub fn read_capped(
    path: &Path,
    shown: &str,
    start_s: f64,
    length: Option<f64>,
    max_bytes: usize,
    stop: &dyn Fn() -> bool,
) -> Result<Sound, ImportError> {
    // Read a frame's worth past what an asset holds at 8 kHz, so "too long" is seen rather than cut.
    let limit = match length {
        Some(l) => start_s + l,
        None => start_s + f64::from(MAX_FRAMES + 1) / 8_000.0,
    };
    let d = decode::decode_path_capped(path, stop, limit.min(decode::MAX_DECODE_S), max_bytes)
        .map_err(|e| ImportError::from_decode(shown, &e))?;
    let rate = d.sample_rate;
    let ch = usize::from(d.channels.max(1));
    let total = d.frames();
    let first = frames(start_s, rate);
    if first >= total {
        return Err(ImportError::invalid(
            "past_the_end",
            format!(
                "{shown} is {:.3} s long; the asset would start at {start_s} s",
                total as f64 / f64::from(rate)
            ),
            "give a start inside the file: SOUND@SECONDS",
        )
        .in_file(shown));
    }
    let want = length.map_or(total - first, |l| frames(l, rate).max(1));
    let n = want.min(total - first);
    if n > MAX_FRAMES as usize || (length.is_none() && d.truncated) {
        return Err(ImportError::invalid(
            "asset_too_long",
            format!(
                "{shown} gives {}{} frames from {start_s} s at {rate} Hz; an asset holds at most {MAX_FRAMES} ({:.2} s at this rate)",
                if d.truncated { "more than " } else { "" },
                n,
                f64::from(MAX_FRAMES) / f64::from(rate)
            ),
            "take a part of it with --length (and SOUND@START): an attack or a grain source needs a second or two",
        )
        .in_file(shown));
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
    let decoded = d.describe();
    drop(d);
    let asset = Asset::from_pcm(rate, pcm).map_err(|e| {
        ImportError::invalid(
            "bad_asset",
            e.0,
            "an asset is 8 to 192 kHz and 1 to 131072 frames",
        )
        .in_file(shown)
    })?;
    Ok(Sound {
        asset,
        name: file_name(path),
        decoded,
        warnings,
    })
}

/// Provenance given for an entry (the CLI's `--name`, `--source`, `--licence`; none from the editor).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Provenance {
    pub name: Option<String>,
    pub source: Option<String>,
    pub licence: Option<String>,
}

/// What [`store`] makes of a sound for a patch.
#[derive(Clone, Debug, PartialEq)]
pub struct Stored {
    /// The entry's id.
    pub id: AssetId,
    /// `added` (a new entry), `recovered` (a reference with this id gets its data back) or `unchanged` (the patch
    /// holds it already).
    pub outcome: &'static str,
    /// The ops: `SetAsset` with the entry, then `UseAsset` when a module was given.
    pub ops: Vec<Op>,
    /// The `provenance_missing` warning, when the entry has no source or no licence.
    pub warnings: Vec<String>,
}

/// The ops that put `sound` into `patch` (and give it to `to`): the entry with its provenance (`given` wins, else what
/// the patch's entry of that id had, so a recovered reference keeps its notes, else the file's name).
///
/// # Errors
/// `bad_text` when a provenance text is over its cap.
pub fn store(
    patch: &Patch,
    sound: Sound,
    given: Provenance,
    to: Option<&ModuleId>,
) -> Result<Stored, ImportError> {
    let bare = sound.asset;
    let id = bare.id();
    let old = patch.assets.get(&id).cloned();
    let keep = |given: Option<String>, had: Option<&String>| given.or_else(|| had.cloned());
    let asset = bare
        .with_provenance(
            keep(given.name, old.as_ref().and_then(|o| o.name.as_ref())).or(sound.name),
            keep(given.source, old.as_ref().and_then(|o| o.source.as_ref())),
            keep(given.licence, old.as_ref().and_then(|o| o.licence.as_ref())),
        )
        .map_err(|e| ImportError::usage("bad_text", e.0, "shorten it"))?;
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
    let mut warnings = Vec::new();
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
    if let Some(m) = to {
        ops.push(Op::UseAsset {
            module: m.clone(),
            asset: Some(id),
        });
    }
    Ok(Stored {
        id,
        outcome,
        ops,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn a_name_is_clipped_on_a_character_boundary() {
        assert_eq!(clip("abc", 2), "ab");
        assert_eq!(clip("aé", 2), "a");
        assert_eq!(
            file_name(Path::new("/tmp/x/kick.wav")).as_deref(),
            Some("kick.wav")
        );
    }
}
