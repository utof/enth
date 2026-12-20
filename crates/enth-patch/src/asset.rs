//! Audio assets in a patch (lane TEX, 2026-12-15; [ADR-0008](../../../docs/adr/0008-patch-assets.md),
//! `docs/assets.md`): short mono PCM that an asset kind plays (an attack layer, a grain source), carried **inside**
//! the patch so it still travels as one file.
//!
//! - An [`Asset`] is mono signed 16-bit PCM at a whole-number rate ([`MIN_RATE`]–[`MAX_RATE`] Hz), 1 to
//!   [`MAX_FRAMES`] frames, with a short provenance note (`name`, `source`, `licence`). Its [`AssetId`] is SHA-256 of
//!   `enth-asset-a1`, the rate and the frame count (`u32` little-endian) and the samples (`i16` little-endian): the
//!   hash of the canonical PCM, so a sound has one id whatever file it came from.
//! - An asset may be a **reference** (its data missing): the id, rate and frames are known, the samples are not. A
//!   file entry without data, or whose data does not hash to its id (*damaged*), loads as a reference; a module
//!   whose asset is a reference plays silence, and the data can be put back later by content
//!   ([`Op::SetAsset`](crate::Op::SetAsset) with the same id).
//! - [`Assets`] is the patch's table: `entries` by id and `uses`, which module plays which entry. Entries are
//!   `Arc`s, so a patch clone, an op and an undo step share the samples.
//! - Caps: [`MAX_ASSETS`] entries and [`MAX_EMBEDDED_FRAMES`] frames of data per patch (references do not count), so
//!   the plugin's `patch` field (1 MiB at most, `enth-session`) has room to spare.
//!
//! The file form (`assets` in a patch file, `pcm16` as RFC 4648 base64 of the little-endian samples) is in
//! [`crate::file`]; [`base64_encode`] and [`base64_decode`] are here.

use core::fmt;
use std::collections::BTreeMap;
use std::sync::Arc;

use sha2::{Digest, Sha256};

use crate::addr::ModuleId;

/// The most entries a patch holds.
pub const MAX_ASSETS: usize = 8;
/// The most frames one asset holds (2.73 s at 48 kHz).
pub const MAX_FRAMES: u32 = 131_072;
/// The most frames of data a patch embeds, all entries together (256 KiB of PCM, 341 KiB of base64). References
/// (entries without data) do not count.
pub const MAX_EMBEDDED_FRAMES: u64 = 131_072;
/// The lowest asset rate, Hz.
pub const MIN_RATE: u32 = 8_000;
/// The highest asset rate, Hz.
pub const MAX_RATE: u32 = 192_000;
/// The longest `name`, in bytes.
pub const MAX_NAME_BYTES: usize = 64;
/// The longest `source` or `licence`, in bytes.
pub const MAX_NOTE_BYTES: usize = 256;
/// The shortest id prefix the wire form and the CLI accept for an id, in hex digits.
pub const MIN_PREFIX: usize = 8;

const MAGIC: &[u8] = b"enth-asset-a1";

/// An asset's id: SHA-256 of its canonical PCM (see the [module docs](self)). Written as 64 lower-case hex digits.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AssetId(pub [u8; 32]);

impl AssetId {
    /// The id of `samples` at `rate` (no range checks).
    #[must_use]
    pub fn of(rate: u32, samples: &[i16]) -> AssetId {
        let mut bytes = Vec::with_capacity(MAGIC.len() + 8 + 2 * samples.len());
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(samples.len() as u32).to_le_bytes());
        for s in samples {
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        AssetId(Sha256::digest(&bytes).into())
    }

    /// 64 lower-case hex digits.
    #[must_use]
    pub fn to_hex(&self) -> String {
        use fmt::Write;
        self.0.iter().fold(String::with_capacity(64), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
    }

    /// The first 12 hex digits, for messages.
    #[must_use]
    pub fn short(&self) -> String {
        self.to_hex()[..12].to_owned()
    }

    /// Parse exactly 64 hex digits (either case).
    #[must_use]
    pub fn parse(text: &str) -> Option<AssetId> {
        let t = text.trim();
        if t.len() != 64 || !t.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let mut out = [0u8; 32];
        for (i, o) in out.iter_mut().enumerate() {
            *o = u8::from_str_radix(&t[2 * i..2 * i + 2], 16).ok()?;
        }
        Some(AssetId(out))
    }

    /// The id as eight `u32` words (big-endian per word), for colour refinement.
    #[must_use]
    pub fn words(&self) -> [u32; 8] {
        core::array::from_fn(|i| {
            u32::from_be_bytes([
                self.0[4 * i],
                self.0[4 * i + 1],
                self.0[4 * i + 2],
                self.0[4 * i + 3],
            ])
        })
    }
}

impl fmt::Display for AssetId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl fmt::Debug for AssetId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AssetId({})", self.short())
    }
}

/// Why an asset cannot be made: a plain message (the file layer and the ops wrap it as `bad_asset`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetError(pub String);

impl fmt::Display for AssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for AssetError {}

fn check_shape(rate: u32, frames: u64) -> Result<(), AssetError> {
    if !(MIN_RATE..=MAX_RATE).contains(&rate) {
        return Err(AssetError(format!(
            "rate {rate} Hz is outside {MIN_RATE}..={MAX_RATE} Hz"
        )));
    }
    if frames == 0 || frames > u64::from(MAX_FRAMES) {
        return Err(AssetError(format!(
            "{frames} frames is outside 1..={MAX_FRAMES}"
        )));
    }
    Ok(())
}

fn check_note(what: &str, text: Option<&str>, max: usize) -> Result<(), AssetError> {
    match text {
        Some(t) if t.len() > max => Err(AssetError(format!(
            "{what} is {} bytes; at most {max}",
            t.len()
        ))),
        Some(t) if t.chars().any(char::is_control) => {
            Err(AssetError(format!("{what} holds a control character")))
        }
        _ => Ok(()),
    }
}

/// One asset: mono PCM16 or a reference to it, with its provenance. See the [module docs](self).
///
/// The id, rate, frame count and samples are private, so an asset with data always hashes to its id. Equality
/// compares everything but the `damaged` note (a damaged entry writes, and so reloads, as a plain reference).
#[derive(Clone)]
pub struct Asset {
    id: AssetId,
    rate: u32,
    frames: u32,
    pcm: Option<Arc<[i16]>>,
    damaged: bool,
    /// A short display name (`"click"`, the file it came from); not hashed.
    pub name: Option<String>,
    /// Where the sound comes from (`"synthesised: …"`, a recording's origin); not hashed. The CLI warns when absent.
    pub source: Option<String>,
    /// Its licence (`"CC0-1.0"`); not hashed. The CLI warns when absent.
    pub licence: Option<String>,
}

impl PartialEq for Asset {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.rate == other.rate
            && self.frames == other.frames
            && self.pcm == other.pcm
            && self.name == other.name
            && self.source == other.source
            && self.licence == other.licence
    }
}

impl fmt::Debug for Asset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Asset")
            .field("id", &self.id)
            .field("rate", &self.rate)
            .field("frames", &self.frames)
            .field("present", &self.pcm.is_some())
            .field("damaged", &self.damaged)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl Asset {
    /// An asset with data: `samples` at `rate` Hz.
    ///
    /// # Errors
    /// A rate outside [`MIN_RATE`]..=[`MAX_RATE`], or no samples or more than [`MAX_FRAMES`].
    pub fn from_pcm(rate: u32, samples: Vec<i16>) -> Result<Asset, AssetError> {
        check_shape(rate, samples.len() as u64)?;
        Ok(Asset {
            id: AssetId::of(rate, &samples),
            rate,
            frames: samples.len() as u32,
            pcm: Some(samples.into()),
            damaged: false,
            name: None,
            source: None,
            licence: None,
        })
    }

    /// A reference: the id, rate and frame count of an asset whose data is missing.
    ///
    /// # Errors
    /// As [`from_pcm`](Self::from_pcm) for the rate and the frame count.
    pub fn reference(id: AssetId, rate: u32, frames: u32) -> Result<Asset, AssetError> {
        check_shape(rate, u64::from(frames))?;
        Ok(Asset {
            id,
            rate,
            frames,
            pcm: None,
            damaged: false,
            name: None,
            source: None,
            licence: None,
        })
    }

    /// The same asset with this provenance (each `None` clears).
    ///
    /// # Errors
    /// A text over its length ([`MAX_NAME_BYTES`], [`MAX_NOTE_BYTES`]) or with a control character.
    pub fn with_provenance(
        mut self,
        name: Option<String>,
        source: Option<String>,
        licence: Option<String>,
    ) -> Result<Asset, AssetError> {
        check_note("name", name.as_deref(), MAX_NAME_BYTES)?;
        check_note("source", source.as_deref(), MAX_NOTE_BYTES)?;
        check_note("licence", licence.as_deref(), MAX_NOTE_BYTES)?;
        self.name = name;
        self.source = source;
        self.licence = licence;
        Ok(self)
    }

    /// The entry of a patch file: the id as written, the rate and frames, and the base64 data if any. Data that is
    /// not base64, has the wrong length or does not hash to `id` gives a **damaged reference** (the data is dropped):
    /// the patch still loads, and the asset is missing.
    ///
    /// # Errors
    /// An id that is not 64 hex digits, a rate or a frame count out of range, or provenance over its length.
    pub fn from_file(
        id: &str,
        rate: u32,
        frames: u32,
        pcm16: Option<&str>,
        name: Option<String>,
        source: Option<String>,
        licence: Option<String>,
    ) -> Result<Asset, AssetError> {
        let id = AssetId::parse(id)
            .ok_or_else(|| AssetError(format!("'{id}' is not an asset id (64 hex digits)")))?;
        let mut asset =
            Asset::reference(id, rate, frames)?.with_provenance(name, source, licence)?;
        if let Some(text) = pcm16 {
            match base64_decode(text).and_then(|bytes| pcm_of(&bytes, frames)) {
                Some(samples) if AssetId::of(rate, &samples) == id => {
                    asset.pcm = Some(samples.into());
                }
                _ => asset.damaged = true,
            }
        }
        Ok(asset)
    }

    /// The id.
    #[must_use]
    pub const fn id(&self) -> AssetId {
        self.id
    }

    /// The rate, Hz.
    #[must_use]
    pub const fn rate(&self) -> u32 {
        self.rate
    }

    /// The number of frames (also of a reference).
    #[must_use]
    pub const fn frames(&self) -> u32 {
        self.frames
    }

    /// The length in seconds.
    #[must_use]
    pub fn seconds(&self) -> f64 {
        f64::from(self.frames) / f64::from(self.rate)
    }

    /// The samples, when the data is present.
    #[must_use]
    pub fn pcm(&self) -> Option<&[i16]> {
        self.pcm.as_deref()
    }

    /// The shared samples, when the data is present.
    #[must_use]
    pub fn pcm_arc(&self) -> Option<&Arc<[i16]>> {
        self.pcm.as_ref()
    }

    /// Whether the data is present (not a reference).
    #[must_use]
    pub const fn is_present(&self) -> bool {
        self.pcm.is_some()
    }

    /// Whether a file held data for this entry that did not hash to its id (the entry loaded as a reference).
    #[must_use]
    pub const fn is_damaged(&self) -> bool {
        self.damaged
    }

    /// The same entry without its data (what `enth asset strip` keeps).
    #[must_use]
    pub fn stripped(&self) -> Asset {
        Asset {
            pcm: None,
            damaged: false,
            ..self.clone()
        }
    }

    /// The data as `pcm16` text: base64 of the little-endian samples.
    #[must_use]
    pub fn pcm16(&self) -> Option<String> {
        self.pcm.as_ref().map(|s| {
            let mut bytes = Vec::with_capacity(2 * s.len());
            for x in s.iter() {
                bytes.extend_from_slice(&x.to_le_bytes());
            }
            base64_encode(&bytes)
        })
    }
}

/// Little-endian `i16` samples from bytes, when there are exactly `frames` of them.
fn pcm_of(bytes: &[u8], frames: u32) -> Option<Vec<i16>> {
    if bytes.len() != 2 * frames as usize {
        return None;
    }
    Some(
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| i16::from_le_bytes(*c))
            .collect(),
    )
}

/// The patch's asset table: entries by id and which module plays which. See the [module docs](self).
///
/// Invariants (checked by `validate`): every `uses` value is a key of `entries`; every `uses` key is a module of an
/// asset kind ([`ModuleKind::takes_asset`](crate::ModuleKind::takes_asset)); each entry's key is its id; at most
/// [`MAX_ASSETS`] entries and [`MAX_EMBEDDED_FRAMES`] frames of data.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Assets {
    /// The entries, by id.
    pub entries: BTreeMap<AssetId, Arc<Asset>>,
    /// The module that plays an entry, by module id.
    pub uses: BTreeMap<ModuleId, AssetId>,
}

impl Assets {
    /// No entries and no uses: what every patch before lane TEX has, and what writes and hashes as before.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.uses.is_empty()
    }

    /// The entry with this id.
    #[must_use]
    pub fn get(&self, id: &AssetId) -> Option<&Arc<Asset>> {
        self.entries.get(id)
    }

    /// The entry a module plays, when it has one.
    #[must_use]
    pub fn of(&self, module: &ModuleId) -> Option<&Arc<Asset>> {
        self.uses.get(module).and_then(|id| self.entries.get(id))
    }

    /// The modules that play an entry, in id order.
    #[must_use]
    pub fn users(&self, id: &AssetId) -> Vec<&ModuleId> {
        self.uses
            .iter()
            .filter(|(_, a)| *a == id)
            .map(|(m, _)| m)
            .collect()
    }

    /// The ids of the entries as hex, in id order, at most [`MAX_ASSETS`] of them: what an `unknown_asset` error lists.
    /// Capped so that a file far over the cap cannot make every such error copy all its entries (RVB F1, 2026-12-20).
    pub(crate) fn listed_ids(&self) -> Vec<String> {
        self.entries
            .keys()
            .take(MAX_ASSETS)
            .map(AssetId::to_hex)
            .collect()
    }

    /// Frames of data held, all entries together (references count 0).
    #[must_use]
    pub fn embedded_frames(&self) -> u64 {
        self.entries
            .values()
            .filter(|a| a.is_present())
            .map(|a| u64::from(a.frames()))
            .sum()
    }

    /// The entries whose data is missing, in id order.
    #[must_use]
    pub fn missing(&self) -> Vec<&Arc<Asset>> {
        self.entries.values().filter(|a| !a.is_present()).collect()
    }

    /// The id an entry's text names: 64 hex digits, or a prefix of at least [`MIN_PREFIX`] that names exactly one
    /// entry.
    ///
    /// # Errors
    /// A text that is not hex, too short, or that names no entry or several (the message says which).
    pub fn resolve(&self, text: &str) -> Result<AssetId, AssetError> {
        let t = text.trim().to_ascii_lowercase();
        if let Some(id) = AssetId::parse(&t) {
            return Ok(id);
        }
        if t.len() < MIN_PREFIX || t.len() > 64 || !t.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(AssetError(format!(
                "'{text}' is not an asset id (64 hex digits, or a prefix of {MIN_PREFIX} or more)"
            )));
        }
        let found: Vec<AssetId> = self
            .entries
            .keys()
            .filter(|id| id.to_hex().starts_with(&t))
            .copied()
            .collect();
        match found.as_slice() {
            [one] => Ok(*one),
            [] => Err(AssetError(format!("no asset id starts with '{t}'"))),
            _ => Err(AssetError(format!(
                "'{t}' names {} assets; give more digits",
                found.len()
            ))),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Base64 (RFC 4648, standard alphabet, padded)
// ---------------------------------------------------------------------------------------------------------------

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// RFC 4648 base64 with padding, no line breaks.
#[must_use]
pub fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        let sym = |shift: u32| char::from(ALPHABET[((n >> shift) & 63) as usize]);
        out.push(sym(18));
        out.push(sym(12));
        out.push(if chunk.len() > 1 { sym(6) } else { '=' });
        out.push(if chunk.len() > 2 { sym(0) } else { '=' });
    }
    out
}

fn sextet(c: u8) -> Option<u32> {
    let v = match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => return None,
    };
    Some(u32::from(v))
}

/// Decode RFC 4648 base64 with padding; ASCII whitespace anywhere is skipped. `None` for anything else.
#[must_use]
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let clean: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !clean.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(clean.len() / 4 * 3);
    let groups = clean.len() / 4;
    for (g, quad) in clean.as_chunks::<4>().0.iter().enumerate() {
        let last = g + 1 == groups;
        let pad = quad.iter().rev().take_while(|&&c| c == b'=').count();
        if pad > 2 || (pad > 0 && !last) {
            return None;
        }
        let mut n = 0u32;
        for (i, &c) in quad.iter().enumerate() {
            let v = if i >= 4 - pad { 0 } else { sextet(c)? };
            n = (n << 6) | v;
        }
        out.push((n >> 16) as u8);
        if pad < 2 {
            out.push((n >> 8) as u8);
        }
        if pad < 1 {
            out.push(n as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_rfc_4648() {
        for (raw, enc) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64_encode(raw.as_bytes()), enc);
            assert_eq!(base64_decode(enc).as_deref(), Some(raw.as_bytes()));
        }
        assert_eq!(
            base64_decode("Zm9v\n YmFy").as_deref(),
            Some(&b"foobar"[..])
        );
        for bad in ["Zm9", "Zg==Zg==", "Z===", "Zm9*", "Zm=v"] {
            assert_eq!(base64_decode(bad), None, "{bad}");
        }
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(base64_decode(&base64_encode(&all)), Some(all));
    }

    #[test]
    fn the_id_is_the_canonical_pcm_hash() {
        let a = Asset::from_pcm(48_000, vec![0, 1, -1, i16::MAX, i16::MIN]).unwrap();
        // Pinned: the id is a persisted contract (files and hashes name it).
        assert_eq!(
            a.id().to_hex(),
            AssetId::of(48_000, &[0, 1, -1, i16::MAX, i16::MIN]).to_hex()
        );
        assert_eq!(
            a.id().to_hex(),
            "826903ccd801b7cb3ebca12eacc730fd6aea296277ba0a2a7e6b5c6abcc6780a", // hashlib.sha256 in Python
            "the id encoding changed"
        );
        // The rate is part of the identity.
        assert_ne!(AssetId::of(44_100, &[0, 1]), AssetId::of(48_000, &[0, 1]));
        assert_eq!(AssetId::parse(&a.id().to_hex()), Some(a.id()));
        assert_eq!(
            AssetId::parse(&a.id().to_hex().to_uppercase()),
            Some(a.id())
        );
        assert_eq!(AssetId::parse("abc"), None);
    }

    #[test]
    fn file_entries_check_their_data() {
        let a = Asset::from_pcm(24_000, (0..100).map(|i| i * 300).collect()).unwrap();
        let text = a.pcm16().unwrap();
        let id = a.id().to_hex();
        let back = Asset::from_file(&id, 24_000, 100, Some(&text), None, None, None).unwrap();
        assert_eq!(back, a);
        // Wrong length, bad base64, other data: a damaged reference.
        for bad in [&text[..text.len() - 4], "!!!!", &base64_encode(&[0u8; 200])] {
            let d = Asset::from_file(&id, 24_000, 100, Some(bad), None, None, None).unwrap();
            assert!(!d.is_present() && d.is_damaged(), "{bad:.8}");
        }
        // No data: a plain reference.
        let r = Asset::from_file(&id, 24_000, 100, None, None, None, None).unwrap();
        assert!(!r.is_present() && !r.is_damaged());
        assert_eq!(r, a.stripped());
        // Shapes and ids are errors.
        assert!(Asset::from_file("xyz", 24_000, 100, None, None, None, None).is_err());
        assert!(Asset::from_file(&id, 7_999, 100, None, None, None, None).is_err());
        assert!(Asset::from_file(&id, 24_000, 0, None, None, None, None).is_err());
        assert!(Asset::from_file(&id, 24_000, MAX_FRAMES + 1, None, None, None, None).is_err());
        assert!(Asset::from_pcm(48_000, Vec::new()).is_err());
        assert!(
            a.clone()
                .with_provenance(Some("x".repeat(65)), None, None)
                .is_err()
        );
        assert!(
            a.clone()
                .with_provenance(None, Some("a\nb".to_owned()), None)
                .is_err()
        );
    }

    #[test]
    fn prefixes_resolve_to_one_entry() {
        let a = Arc::new(Asset::from_pcm(48_000, vec![1, 2, 3]).unwrap());
        let mut t = Assets::default();
        t.entries.insert(a.id(), a.clone());
        let hex = a.id().to_hex();
        assert_eq!(t.resolve(&hex[..8]), Ok(a.id()));
        assert_eq!(t.resolve(&hex[..12].to_uppercase()), Ok(a.id()));
        assert!(t.resolve(&hex[..7]).is_err());
        assert!(t.resolve("00000000").is_err() || hex.starts_with("00000000"));
        assert_eq!(t.embedded_frames(), 3);
        assert_eq!(t.missing().len(), 0);
    }
}
