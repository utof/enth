//! **Owner: lane DS2.** The `ds2` shard file (**format 2**) and the run manifest (`enth.ds2-shards/1`).
//!
//! Format 2 is format 1 (`shards.rs`) with two differences, both for amendment A2 and layout 2:
//!
//! - `label` and `mask` are as wide as the run's layout (346 for layout 2; the header and the manifest say so);
//! - a tenth array, **`stratum`** (`|u1 [n]`), the sample's stratum: `2 · source + register` (source 0 `v2`,
//!   1 `preset`, 2 `uniform`; register 0 bass, MIDI 24–48, 1 above). The manifest's `sampler.strata` names each one
//!   and its weight, so a loader re-weights by stratum (a T1 arm) and a second render night adds parts at other
//!   weights without a `ds2` version bump (the weights are a recorded input, docs/phase-s2b.md A2).
//!
//! Everything else is format 1's: the magic, the header block padded to byte 1024, the arrays in header order at
//! multiples of 64, little-endian. The header's schema is `enth.ds2-shard/1` and its sampler version key is `ds2`.
//! `source` keeps format 1's codes by position (0 is the priors source, `v2` here and `v1` in `ds1`).
#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tooling: reads and writes the shard files"
)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::shards::{ALIGN, ArrayInfo, CONTEXT_LEN, DATA_START, MAGIC, MEL_LEN, sha256_hex};

/// The shard format `ds2` writes.
pub const FORMAT: u32 = 2;
/// The shard header's schema.
pub const HEADER_SCHEMA: &str = "enth.ds2-shard/1";
/// The run manifest's schema.
pub const MANIFEST_SCHEMA: &str = "enth.ds2-shards/1";

/// The samples of a shard, array by array (the label and mask `width` wide).
#[derive(Clone, Debug, PartialEq)]
pub struct Rows {
    /// The layout's width.
    pub width: usize,
    /// `[n, 3, 128, 64]`.
    pub mel: Vec<f32>,
    /// `[n, 5]`.
    pub context: Vec<f32>,
    /// `[n, width]`.
    pub label: Vec<f32>,
    /// `[n, width]`, 0.0 or 1.0.
    pub mask: Vec<f32>,
    /// `[n]`.
    pub index: Vec<u64>,
    /// `[n]`.
    pub seed: Vec<u64>,
    /// `[n]`: the generator-v1 seed of a `v2` sample (its old draws), else 0.
    pub gen_seed: Vec<u64>,
    /// `[n]`.
    pub rate: Vec<u32>,
    /// `[n]`: 0 `v2`, 1 `preset`, 2 `uniform`.
    pub source: Vec<u8>,
    /// `[n]`: `2 · source + register`.
    pub stratum: Vec<u8>,
}

impl Rows {
    /// No samples, `width` wide.
    pub fn new(width: usize) -> Rows {
        Rows {
            width,
            mel: Vec::new(),
            context: Vec::new(),
            label: Vec::new(),
            mask: Vec::new(),
            index: Vec::new(),
            seed: Vec::new(),
            gen_seed: Vec::new(),
            rate: Vec::new(),
            source: Vec::new(),
            stratum: Vec::new(),
        }
    }

    /// The number of samples.
    pub fn len(&self) -> usize {
        self.index.len()
    }

    /// One sample's label row and mask.
    pub fn row(&self, i: usize) -> (&[f32], &[f32]) {
        let w = self.width;
        (
            &self.label[i * w..(i + 1) * w],
            &self.mask[i * w..(i + 1) * w],
        )
    }
}

/// What the header says of the shard besides its arrays.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Meta {
    /// The sampler's version.
    pub ds2: u16,
    /// The stream key (`s2/train`).
    pub stream: String,
    /// The run seed.
    pub run_seed: u64,
    /// The shard's number.
    pub shard: u32,
    /// The first candidate index it covers.
    pub first_index: u64,
    /// How many candidate indices it covers (some are skipped).
    pub candidates: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Header {
    schema: String,
    format: u32,
    #[serde(flatten)]
    meta: Meta,
    n: u64,
    arrays: Vec<ArrayInfo>,
}

/// The arrays' names, dtypes and per-sample shapes, in file order, for a layout `width` wide.
pub fn arrays(width: usize) -> Vec<(&'static str, &'static str, Vec<u64>)> {
    vec![
        ("mel", "<f4", vec![3, 128, 64]),
        ("context", "<f4", vec![CONTEXT_LEN as u64]),
        ("label", "<f4", vec![width as u64]),
        ("mask", "<f4", vec![width as u64]),
        ("index", "<u8", vec![]),
        ("seed", "<u8", vec![]),
        ("gen_seed", "<u8", vec![]),
        ("rate", "<u4", vec![]),
        ("source", "|u1", vec![]),
        ("stratum", "|u1", vec![]),
    ]
}

fn dtype_width(dtype: &str) -> usize {
    match dtype {
        "<f4" | "<u4" => 4,
        "<u8" => 8,
        _ => 1,
    }
}

fn infos(n: usize, width: usize) -> Vec<ArrayInfo> {
    let mut at = DATA_START;
    arrays(width)
        .into_iter()
        .map(|(name, dtype, per)| {
            let mut shape = vec![n as u64];
            shape.extend_from_slice(&per);
            let bytes = shape.iter().product::<u64>() as usize * dtype_width(dtype);
            let info = ArrayInfo {
                name: name.to_owned(),
                dtype: dtype.to_owned(),
                shape,
                offset: at as u64,
                bytes: bytes as u64,
            };
            at = (at + bytes).div_ceil(ALIGN) * ALIGN;
            info
        })
        .collect()
}

/// The shard file's bytes: deterministic, a pure function of `meta` and `rows`.
///
/// # Panics
/// If `rows` is not consistent (array lengths that do not match the sample count).
pub fn encode(meta: &Meta, rows: &Rows) -> Vec<u8> {
    let n = rows.len();
    let w = rows.width;
    assert_eq!(rows.mel.len(), n * MEL_LEN, "mel");
    assert_eq!(rows.context.len(), n * CONTEXT_LEN, "context");
    assert_eq!(rows.label.len(), n * w, "label");
    assert_eq!(rows.mask.len(), n * w, "mask");
    assert!(
        [
            rows.seed.len(),
            rows.gen_seed.len(),
            rows.rate.len(),
            rows.source.len(),
            rows.stratum.len()
        ]
        .iter()
        .all(|l| *l == n)
    );
    let arrays = infos(n, w);
    let header = Header {
        schema: HEADER_SCHEMA.to_owned(),
        format: FORMAT,
        meta: meta.clone(),
        n: n as u64,
        arrays: arrays.clone(),
    };
    let json = serde_json::to_vec(&header).expect("the header serialises");
    assert!(
        16 + json.len() <= DATA_START,
        "the header outgrew its block"
    );
    let end = arrays
        .last()
        .map_or(DATA_START, |a| (a.offset + a.bytes) as usize);
    let mut out = vec![b' '; DATA_START];
    out[0..8].copy_from_slice(&MAGIC);
    out[8..12].copy_from_slice(&FORMAT.to_le_bytes());
    out[12..16].copy_from_slice(&(json.len() as u32).to_le_bytes());
    out[16..16 + json.len()].copy_from_slice(&json);
    out.resize(end, 0);
    let mut put = |name: &str, bytes: Vec<u8>| {
        let a = arrays.iter().find(|a| a.name == name).expect("listed");
        out[a.offset as usize..a.offset as usize + bytes.len()].copy_from_slice(&bytes);
    };
    let f32s = |v: &[f32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let u64s = |v: &[u64]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    put("mel", f32s(&rows.mel));
    put("context", f32s(&rows.context));
    put("label", f32s(&rows.label));
    put("mask", f32s(&rows.mask));
    put("index", u64s(&rows.index));
    put("seed", u64s(&rows.seed));
    put("gen_seed", u64s(&rows.gen_seed));
    put(
        "rate",
        rows.rate.iter().flat_map(|x| x.to_le_bytes()).collect(),
    );
    put("source", rows.source.clone());
    put("stratum", rows.stratum.clone());
    out
}

/// Whether `bytes` start like a format-2 shard.
#[cfg(test)]
pub fn is_format_2(bytes: &[u8]) -> bool {
    bytes.len() >= 12
        && bytes[0..8] == MAGIC
        && u32::from_le_bytes(bytes[8..12].try_into().expect("4 bytes")) == FORMAT
}

/// Read a format-2 shard file.
///
/// # Errors
/// A file that is not format 2 or whose header and arrays disagree.
pub fn decode(bytes: &[u8]) -> Result<(Meta, Rows), String> {
    if bytes.len() < DATA_START || bytes[0..8] != MAGIC {
        return Err("not a shard file".to_owned());
    }
    let format = u32::from_le_bytes(bytes[8..12].try_into().expect("4 bytes"));
    if format != FORMAT {
        return Err(format!("shard format {format}; this reader reads {FORMAT}"));
    }
    let hlen = u32::from_le_bytes(bytes[12..16].try_into().expect("4 bytes")) as usize;
    if 16 + hlen > DATA_START {
        return Err("the header is longer than its block".to_owned());
    }
    let header: Header =
        serde_json::from_slice(&bytes[16..16 + hlen]).map_err(|e| e.to_string())?;
    if header.schema != HEADER_SCHEMA || header.format != FORMAT {
        return Err(format!("unknown shard header {}", header.schema));
    }
    let n = header.n as usize;
    let width = header
        .arrays
        .iter()
        .find(|a| a.name == "label")
        .and_then(|a| a.shape.get(1))
        .map_or(0, |w| *w as usize);
    if width == 0 || header.arrays != infos(n, width) {
        return Err("the header's arrays are not format 2's".to_owned());
    }
    let end = header
        .arrays
        .last()
        .map_or(DATA_START, |a| (a.offset + a.bytes) as usize);
    if bytes.len() != end {
        return Err(format!(
            "the file is {} bytes; the header says {end}",
            bytes.len()
        ));
    }
    let slice = |name: &str| -> &[u8] {
        let a = header
            .arrays
            .iter()
            .find(|a| a.name == name)
            .expect("listed");
        &bytes[a.offset as usize..(a.offset + a.bytes) as usize]
    };
    let f32s = |name: &str| -> Vec<f32> {
        slice(name)
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c))
            .collect()
    };
    let u64s = |name: &str| -> Vec<u64> {
        slice(name)
            .as_chunks::<8>()
            .0
            .iter()
            .map(|c| u64::from_le_bytes(*c))
            .collect()
    };
    let rows = Rows {
        width,
        mel: f32s("mel"),
        context: f32s("context"),
        label: f32s("label"),
        mask: f32s("mask"),
        index: u64s("index"),
        seed: u64s("seed"),
        gen_seed: u64s("gen_seed"),
        rate: slice("rate")
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| u32::from_le_bytes(*c))
            .collect(),
        source: slice("source").to_vec(),
        stratum: slice("stratum").to_vec(),
    };
    Ok((header.meta, rows))
}

/// What a run records of one shard (also its `.json` sidecar).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShardStats {
    /// The file's name.
    pub file: String,
    /// The shard's number.
    pub shard: u32,
    /// The first candidate index.
    pub first_index: u64,
    /// The candidate indices covered.
    pub candidates: u32,
    /// The samples kept.
    pub kept: u32,
    /// The file's size.
    pub bytes: u64,
    /// The file's SHA-256 (lowercase hex).
    pub sha256: String,
    /// The candidates skipped, by code.
    pub skips: BTreeMap<String, u64>,
    /// The samples kept, by source (`v2`, `preset`, `uniform`).
    pub sources: BTreeMap<String, u32>,
    /// The samples kept, by stratum (`v2/bass`, ...).
    pub strata: BTreeMap<String, u32>,
}

/// The run manifest (`manifest.json`, `enth.ds2-shards/1`). Its descriptive blocks have `ds1`'s shapes (the layout
/// block is LAY's `OutputLayout::manifest_json`, the JND block a scale per entry and a 17-point row per continuous
/// entry), so a reader of `ds1` manifests reads them as they are.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    /// [`MANIFEST_SCHEMA`].
    pub schema: String,
    /// `clean`: shards of the sampler's own renders.
    pub kind: String,
    /// The sampler's version.
    pub ds2: u16,
    /// The stream key.
    pub stream: String,
    /// `train` or `dev`.
    pub role: String,
    /// The run seed.
    pub run_seed: u64,
    /// The candidates the run covers (`--count`).
    pub count: u64,
    /// Candidates per shard.
    pub shard_size: u32,
    /// Samples kept in all.
    pub kept: u64,
    /// Candidates skipped in all, by code.
    pub skips: BTreeMap<String, u64>,
    /// Samples kept in all, by source.
    pub sources: BTreeMap<String, u64>,
    /// Samples kept in all, by stratum.
    pub strata: BTreeMap<String, u64>,
    /// The engine that rendered the clips.
    pub engine: String,
    /// Feature set 1.
    pub feature_set: Value,
    /// Layout 2's block (`OutputLayout::manifest_json`).
    pub layout: Value,
    /// The loss scale: `scale` [346], `table` [59 + 33][17], `steps` (each continuous entry's step and reason).
    pub jnd: Value,
    /// The arrays of a shard.
    pub arrays: Value,
    /// The sampler: version, strata and their weights, mixture, phrase, rates, anchors, the table's pin, the caps.
    pub sampler: Value,
    /// The exclusion lists' hashes, what is asserted, and the references.
    pub exclusions: Value,
    /// Things a reader should know that are not errors.
    pub warnings: Vec<String>,
    /// The shards.
    pub shards: Vec<ShardStats>,
}

/// Read `dir/manifest.json` as a `ds2` manifest.
pub fn read_manifest(dir: &Path) -> Result<Manifest, String> {
    let path = dir.join("manifest.json");
    let text =
        fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let m: Manifest =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    if m.schema != MANIFEST_SCHEMA {
        return Err(format!(
            "{}: schema {}, not {MANIFEST_SCHEMA}",
            path.display(),
            m.schema
        ));
    }
    Ok(m)
}

/// Re-hash and re-read every shard of a `ds2` run.
///
/// # Errors
/// The first shard whose hash, header, arrays or counts are wrong.
pub fn verify(dir: &Path) -> Result<Manifest, String> {
    let m = read_manifest(dir)?;
    let width = m.layout["width"].as_u64().unwrap_or(0) as usize;
    let mut kept = 0u64;
    let mut skips: BTreeMap<String, u64> = BTreeMap::new();
    let mut sources: BTreeMap<String, u64> = BTreeMap::new();
    let mut strata: BTreeMap<String, u64> = BTreeMap::new();
    for s in &m.shards {
        let path = dir.join(&s.file);
        let bytes = fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        if sha256_hex(&bytes) != s.sha256 || bytes.len() as u64 != s.bytes {
            return Err(format!("{}: the bytes are not the manifest's", s.file));
        }
        let (meta, rows) = decode(&bytes).map_err(|e| format!("{}: {e}", s.file))?;
        if meta.ds2 != m.ds2
            || meta.stream != m.stream
            || meta.run_seed != m.run_seed
            || meta.shard != s.shard
        {
            return Err(format!("{}: its header is not the run's", s.file));
        }
        if rows.width != width {
            return Err(format!(
                "{}: its rows are {} wide; the layout is {width}",
                s.file, rows.width
            ));
        }
        if rows.len() != s.kept as usize
            || meta.first_index != s.first_index
            || meta.candidates != s.candidates
        {
            return Err(format!("{}: its counts are not the manifest's", s.file));
        }
        let skipped: u64 = s.skips.values().sum();
        if skipped + u64::from(s.kept) != u64::from(s.candidates) {
            return Err(format!("{}: kept + skipped is not the candidates", s.file));
        }
        for (i, idx) in rows.index.iter().enumerate() {
            if !(s.first_index..s.first_index + u64::from(s.candidates)).contains(idx) {
                return Err(format!(
                    "{}: sample {i} has index {idx} outside the shard",
                    s.file
                ));
            }
        }
        if rows.index.windows(2).any(|w| w[0] >= w[1]) {
            return Err(format!("{}: indices are not increasing", s.file));
        }
        if s.sources.values().sum::<u32>() != s.kept || s.strata.values().sum::<u32>() != s.kept {
            return Err(format!(
                "{}: the sources or strata do not add up to the samples kept",
                s.file
            ));
        }
        if rows
            .stratum
            .iter()
            .zip(&rows.source)
            .any(|(st, so)| st / 2 != *so || *st > 5)
        {
            return Err(format!("{}: a stratum that is not its source's", s.file));
        }
        if rows
            .mel
            .iter()
            .chain(&rows.context)
            .chain(&rows.label)
            .any(|v| !v.is_finite())
        {
            return Err(format!("{}: a non-finite feature or label", s.file));
        }
        if rows.mask.iter().any(|m| *m != 0.0 && *m != 1.0) {
            return Err(format!("{}: a mask value that is not 0 or 1", s.file));
        }
        kept += u64::from(s.kept);
        for (k, v) in &s.skips {
            *skips.entry(k.clone()).or_default() += v;
        }
        for (k, v) in &s.sources {
            *sources.entry(k.clone()).or_default() += u64::from(*v);
        }
        for (k, v) in &s.strata {
            *strata.entry(k.clone()).or_default() += u64::from(*v);
        }
    }
    if kept != m.kept || skips != m.skips || sources != m.sources || strata != m.strata {
        return Err("the manifest's totals are not its shards' sums".to_owned());
    }
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(n: usize, width: usize) -> Rows {
        let mut r = Rows::new(width);
        for i in 0..n {
            r.mel
                .extend((0..MEL_LEN).map(|j| (i * 7 + j) as f32 * 0.001 - 3.0));
            r.context.extend([i as f32, -0.25, 1.0, 1.5, -0.5]);
            r.label.extend((0..width).map(|j| (j % 3) as f32 * 0.5));
            r.mask.extend((0..width).map(|j| f32::from(j % 2 == 0)));
            r.index.push(100 + i as u64);
            r.seed.push(u64::MAX - i as u64);
            r.gen_seed.push(if i % 2 == 0 { 0 } else { 1 << 39 });
            r.rate.push([48_000, 44_100, 22_050, 16_000][i % 4]);
            r.source.push((i % 3) as u8);
            r.stratum.push(2 * (i % 3) as u8 + (i % 2) as u8);
        }
        r
    }

    fn meta() -> Meta {
        Meta {
            ds2: 1,
            stream: "s2/train".to_owned(),
            run_seed: 7,
            shard: 3,
            first_index: 96,
            candidates: 32,
        }
    }

    #[test]
    fn a_format_2_shard_round_trips_and_is_aligned() {
        for n in [0, 1, 5] {
            let r = rows(n, 346);
            let bytes = encode(&meta(), &r);
            assert!(is_format_2(&bytes));
            assert_eq!(bytes, encode(&meta(), &r), "deterministic");
            let (m, back) = decode(&bytes).unwrap();
            assert_eq!(m, meta());
            assert_eq!(back, r);
            for a in infos(n, 346) {
                assert_eq!(a.offset % ALIGN as u64, 0, "{}", a.name);
            }
        }
    }

    #[test]
    fn format_2_is_format_1_plus_the_stratum() {
        // The first nine arrays are format 1's in order and dtype, the label and mask as wide as the layout; then
        // the stratum. A format-1 reader that takes the width from the header reads the first nine as they are.
        let one = crate::shards::ARRAYS;
        let two = arrays(346);
        assert_eq!(two.len(), one.len() + 1);
        for ((n1, d1, s1), (n2, d2, s2)) in one.iter().zip(&two) {
            assert_eq!((n1, d1), (n2, d2));
            if *n1 == "label" || *n1 == "mask" {
                assert_eq!(s2, &vec![346]);
            } else {
                assert_eq!(s1.to_vec(), *s2);
            }
        }
        assert_eq!(two[9], ("stratum", "|u1", vec![]));
        let bytes = encode(&meta(), &rows(2, 346));
        let h = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let v: Value = serde_json::from_slice(&bytes[16..16 + h]).unwrap();
        assert_eq!(v["schema"], HEADER_SCHEMA);
        assert_eq!(v["format"], 2);
        assert_eq!(v["ds2"], 1);
        assert_eq!(v["arrays"][2]["shape"], serde_json::json!([2, 346]));
    }

    #[test]
    fn a_damaged_or_format_1_file_is_refused() {
        let bytes = encode(&meta(), &rows(2, 346));
        assert!(decode(&bytes[..500]).is_err());
        assert!(decode(&bytes[..bytes.len() - 1]).is_err());
        let mut one = bytes.clone();
        one[8] = 1;
        assert!(decode(&one).unwrap_err().contains("format 1"));
        assert!(!is_format_2(&one));
    }
}
