//! **Owner: lane SK3.** The audio decoders of "create from sound" (docs/r3.md, "File input"), shared by the plugin
//! (its `create` feature and the editor's sound drops) and the CLI (`enth create`, `audition`, `asset add`,
//! `spectrum`, …), so every shell decodes a file to the same bits. Lane UIC (2026-12-15) moved the file here from
//! `enth-plugin/src/create/decode.rs`, which the CLI included by path; not a core crate: core crates do no I/O.
//!
//! | Format | Crate | Exact? |
//! | --- | --- | --- |
//! | WAV (8–32-bit integer, 32-bit float; `RIFF`/`WAVE`) | `hound` | yes: integers scaled by a power of two |
//! | AIFF and AIFF-C (`FORM`/`AIFF`, `AIFC`: big-endian PCM 1–32 bits, `NONE`, `twos`, `sowt`, `fl32`, `fl64`) | ours (`aiff`, lane `INTa`; no dependency) | yes: integers scaled by a power of two |
//! | FLAC | `claxon` | yes: integers scaled by a power of two |
//! | Ogg Vorbis | `lewton` | the same bits on one machine; across platforms unverified (its window and twiddle tables use std's `sin`/`cos`/`exp`) |
//! | MP3 (and MP2, MP1) | `nanomp3`, a port of the CC0 minimp3 | the same bits on one machine; across platforms unverified (a fixed evaluation order and tables, no std transcendentals) |
//!
//! `symphonia` (M4A/AAC, ALAC) is MPL-2.0 and waits for the owner's OK. A result records the decoded clip's hash
//! (`enth.create/1`'s `input.audio_sha256`), so a replay can check its clip either way.
//!
//! - **Bounded:** at most [`MAX_DECODE_S`] seconds are read (the intake looks at 30 s from a second before the first
//!   sound), and `stop` is polled between chunks **and at every read of the file** ([`Halting`]), so a cancel or an
//!   unload never waits on a long file, nor on what a decoder reads before it decodes a sample (nanomp3's search for
//!   a first frame, the frame index a seek builds, a file that never ends). [`decode_path_up_to`] reads another limit
//!   (lane AUD: `enth audition` reads up to the end of its window).
//! - **MP3 opens without a scan** (review 6, F2, lane FXD): nanomp3 would read every frame of a stream with no
//!   Xing/Info tag to learn its length; the decoders read from the start instead, and a window that starts in the
//!   first [`MP3_NO_SEEK_S`] seconds is decoded from the start rather than sought (a seek builds that same index).
//! - **192 kHz and above:** the analysis runs at 8,000 to 191,999 Hz (`enth_analysis::intake::SAMPLE_RATES`). A file
//!   at 192 kHz or more is **decimated exactly 2:1** (again while it is still 192 kHz or more): a fixed 63-tap
//!   half-band FIR (flat to 40 kHz at 192 kHz, −61 dB at 56 kHz, below −100 dB from 60 kHz), summed in `f64` in a
//!   fixed order, so the same file gives the same bits everywhere. Other rates outside the range, and any above
//!   [`MAX_FILE_RATE`], are refused with a hint that says so; WAV, AIFF, FLAC and Ogg Vorbis refuse them before reading
//!   (AIFF since lane IMP).
//! - **Bounded in bytes too** (lane IMP, FXD's open items): a read holds at most [`MAX_DECODE_BYTES`] of samples, or
//!   the cap its caller gives ([`decode_path_capped`], [`decode_window_capped`]; the editor's reads hold
//!   `crate::job::DROP_MAX_BYTES`), and is refused (`bad_file`) once it would hold more. Seconds alone bound nothing
//!   when a header says enough channels or a high enough rate: 60 s at 768 kHz on 8 channels is 1.47 GB, which a FLAC
//!   of constant subframes or a stream of tiny Ogg Vorbis packets holds in a few kilobytes, and a WAV's 65,535 channels
//!   were bounded only by the file's size. Buffers grow by doubling up to the cap and never past it, through
//!   `try_reserve_exact`, so a growth the allocator refuses is an error rather than an abort.
//! - **Ogg Vorbis headers are checked before lewton reads them** (lane IMP, [`crate::vorbis_headers`]): lewton sizes
//!   allocations from the comment header's counts and a codebook's entries and dimensions before it reads what they
//!   count, and a failed allocation aborts the process; a few dozen bytes of header asked for 206 GB or 4.4 TB.
//! - **The codec hint:** each decode reports a [`CodecHint`] (lossy or not, and the bitrate when the stream says),
//!   which the shell passes to the intake (`IntakeCfg::codec`): a lossy file's cut-off is found on sparser spectra.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use enth_analysis::intake::{Codec, CodecHint, SAMPLE_RATES};

/// The most seconds of a file that are decoded.
pub const MAX_DECODE_S: f64 = 60.0;
/// How many interleaved samples are decoded between two polls of `stop`.
const POLL: usize = 1 << 15;

/// A file's container and codec.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// RIFF WAVE.
    Wav,
    /// AIFF or AIFF-C (uncompressed: `NONE`, `twos`, `sowt`, `fl32`, `fl64`).
    Aiff,
    /// FLAC.
    Flac,
    /// Ogg Vorbis.
    Vorbis,
    /// MPEG audio.
    Mp3,
}

impl Format {
    /// Its name, for the view and the record.
    pub fn name(self) -> &'static str {
        match self {
            Format::Wav => "WAV",
            Format::Aiff => "AIFF",
            Format::Flac => "FLAC",
            Format::Vorbis => "Ogg Vorbis",
            Format::Mp3 => "MP3",
        }
    }
}

/// A decoded file: interleaved samples in −1..1 at `sample_rate` (after any decimation).
#[derive(Clone, Debug, PartialEq)]
pub struct Decoded {
    /// `channels` samples per frame.
    pub interleaved: Vec<f32>,
    /// Channels in the file.
    pub channels: u16,
    /// The rate of `interleaved` (the file's, halved once per 2:1 decimation).
    pub sample_rate: u32,
    /// The file's own rate.
    pub file_rate: u32,
    /// What it was.
    pub format: Format,
    /// Bits per sample, for PCM (WAV, AIFF) and FLAC.
    pub bits: Option<u16>,
    /// The hint for the intake.
    pub codec: CodecHint,
    /// Only the first [`limit_s`](Self::limit_s) seconds were read.
    pub truncated: bool,
    /// The decimation factor (1: none; 2 for 192 kHz; 4 for 384 kHz).
    pub decimation: u32,
    /// The most seconds read: [`MAX_DECODE_S`] unless [`decode_path_up_to`] said otherwise.
    pub limit_s: f64,
}

impl Decoded {
    /// How it decoded, in a line: "MP3, 128 kbps, 44100 Hz, 2 channels".
    pub fn describe(&self) -> String {
        let mut parts = vec![self.format.name().to_owned()];
        if let Some(bits) = self.bits {
            parts.push(format!("{bits}-bit"));
        }
        if let Some(kbps) = self.codec.bitrate_kbps {
            parts.push(format!("{kbps} kbps"));
        }
        parts.push(format!("{} Hz", self.file_rate));
        parts.push(match self.channels {
            1 => "mono".to_owned(),
            2 => "stereo".to_owned(),
            n => format!("{n} channels"),
        });
        parts.join(", ")
    }

    /// What the user should know about the decoding.
    pub fn notes(&self) -> Vec<String> {
        let mut notes = Vec::new();
        if self.decimation > 1 {
            notes.push(format!(
                "decimated {}:1 from {} Hz to {} Hz (the analysis runs at {} to {} Hz)",
                self.decimation,
                self.file_rate,
                self.sample_rate,
                SAMPLE_RATES.start,
                SAMPLE_RATES.end - 1
            ));
        }
        if self.truncated {
            notes.push(format!(
                "only the first {:.0} s of the file were read",
                self.limit_s
            ));
        }
        notes
    }

    /// Frames decoded.
    pub fn frames(&self) -> usize {
        self.interleaved.len() / usize::from(self.channels.max(1))
    }
}

/// Why a file could not be decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodeError {
    /// A stable snake-case code: `io`, `unknown_format`, `bad_file`, `sample_rate`, `no_audio`, `cancelled`.
    pub code: &'static str,
    /// What happened.
    pub message: String,
    /// What to do about it.
    pub hint: String,
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for DecodeError {}

const FORMATS_HINT: &str =
    "use a WAV, AIFF, FLAC, Ogg Vorbis or MP3 file (M4A/AAC is not read yet)";

fn bad(format: Format, e: impl std::fmt::Display) -> DecodeError {
    DecodeError {
        code: "bad_file",
        message: format!("the {} file does not decode: {e}", format.name()),
        hint: "check the file plays elsewhere, or export it again as WAV".to_owned(),
    }
}

fn cancelled() -> DecodeError {
    DecodeError {
        code: "cancelled",
        message: "decoding was cancelled".to_owned(),
        hint: "start the job again".to_owned(),
    }
}

/// The hint of a rate outside the analysis's range.
pub fn rate_hint() -> String {
    format!(
        "the analysis runs at {} to {} Hz; files at 192 to 768 kHz are decimated exactly 2:1 until they are under \
         192 kHz (192 kHz to 96 kHz, 352.8 kHz to 176.4 kHz), other rates are refused: resample the file to 44.1 or 48 kHz",
        SAMPLE_RATES.start,
        SAMPLE_RATES.end - 1
    )
}

/// Decode the file at `path`, polling `stop` between chunks (it returns [`DecodeError`] `cancelled` once `stop` says
/// so).
///
/// # Errors
/// A file that cannot be opened (`io`), is none of the formats (`unknown_format`), does not decode (`bad_file`),
/// holds no audio (`no_audio`), has a rate the analysis cannot take even after decimation (`sample_rate`), or a stop.
pub fn decode_path(path: &Path, stop: &dyn Fn() -> bool) -> Result<Decoded, DecodeError> {
    decode_path_up_to(path, stop, MAX_DECODE_S)
}

/// [`decode_path`] reading at most the first `max_s` seconds instead of [`MAX_DECODE_S`] (lane AUD: `enth audition`
/// reads a window that may start minutes into a file, and only up to its end). `truncated` and the note then speak of
/// `max_s`.
///
/// # Errors
/// As [`decode_path`].
pub fn decode_path_up_to(
    path: &Path,
    stop: &dyn Fn() -> bool,
    max_s: f64,
) -> Result<Decoded, DecodeError> {
    decode_path_capped(path, stop, max_s, MAX_DECODE_BYTES)
}

/// [`decode_path_up_to`] holding at most `max_bytes` of samples instead of [`MAX_DECODE_BYTES`] (lane IMP: the
/// editor's reads hold less, `crate::job::DROP_MAX_BYTES`).
///
/// # Errors
/// As [`decode_path`], and `bad_file` for a read that would hold more than `max_bytes` before its end or its
/// `max_s` (the message says how much, the channels and the rate), or whose buffer the allocator refuses.
pub fn decode_path_capped(
    path: &Path,
    stop: &dyn Fn() -> bool,
    max_s: f64,
    max_bytes: usize,
) -> Result<Decoded, DecodeError> {
    let decoded = (|| {
        let (reader, size, format, head) = open(path, stop)?;
        let raw = match format {
            Format::Wav => wav(reader, stop, max_s, max_bytes)?,
            Format::Aiff => aiff(reader, stop, max_s, max_bytes)?,
            Format::Flac => flac(reader, stop, max_s, max_bytes)?,
            Format::Vorbis => vorbis(reader, stop, max_s, max_bytes)?,
            Format::Mp3 => mp3(reader, size, &head, stop, max_s, max_bytes)?,
        };
        let mut d = finish(raw, format)?;
        d.limit_s = max_s;
        Ok(d)
    })();
    decoded.map_err(|e| halted(e, stop))
}

/// A read of the file that fails once `stop` says so (review 6, F2, lane FXD). The decoders poll `stop` between their
/// chunks; under them, every read of the file polls it too, so what no chunk loop covers ends at a stop as well:
/// nanomp3's search for a first frame (a file with none reads to its end, and `/dev/zero` has no end), the frame index
/// its first seek builds over the whole stream, the headers lewton and claxon read, the FLAC and Ogg seeks. The error
/// it makes reaches the caller as `cancelled` ([`halted`]).
struct Halting<'a, R> {
    inner: R,
    stop: &'a dyn Fn() -> bool,
}

impl<R: Read> Read for Halting<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if (self.stop)() {
            // Not `Interrupted`, which a reader retries.
            return Err(std::io::Error::other("decoding was cancelled"));
        }
        self.inner.read(buf)
    }
}

impl<R: Seek> Seek for Halting<'_, R> {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.inner.seek(pos)
    }
}

/// A decoder's error as the caller sees it: `cancelled` once `stop` says so, whatever a read the stop cut short made
/// the decoder say.
fn halted(e: DecodeError, stop: &dyn Fn() -> bool) -> DecodeError {
    if e.code != "cancelled" && stop() {
        cancelled()
    } else {
        e
    }
}

/// The file the decoders read: buffered, over a [`Halting`] read of the file.
type FileReader<'a> = BufReader<Halting<'a, File>>;

/// The file at `path` opened at its start: the reader (polling `stop` at every read), the file's size, its format and
/// its first 64 KiB.
fn open<'a>(
    path: &Path,
    stop: &'a dyn Fn() -> bool,
) -> Result<(FileReader<'a>, u64, Format, Vec<u8>), DecodeError> {
    if stop() {
        return Err(cancelled());
    }
    let file = File::open(path).map_err(|e| DecodeError {
        code: "io",
        message: format!("cannot open {}: {e}", path.display()),
        hint: "check the path and that the file can be read".to_owned(),
    })?;
    let size = file.metadata().map_or(0, |m| m.len());
    let mut reader = BufReader::new(Halting { inner: file, stop });
    let mut head = vec![0u8; 64 * 1024];
    let mut filled = 0usize;
    while filled < head.len() {
        match reader.read(&mut head[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) => {
                return Err(DecodeError {
                    code: "io",
                    message: format!("cannot read {}: {e}", path.display()),
                    hint: "check that the file can be read".to_owned(),
                });
            }
        }
    }
    head.truncate(filled);
    let format = sniff(&head, path).ok_or_else(|| DecodeError {
        code: "unknown_format",
        message: format!("{} is not a sound file this build reads", path.display()),
        hint: FORMATS_HINT.to_owned(),
    })?;
    reader.seek(SeekFrom::Start(0)).map_err(|e| DecodeError {
        code: "io",
        message: format!("cannot read {}: {e}", path.display()),
        hint: "check that the file can be read".to_owned(),
    })?;
    Ok((reader, size, format, head))
}

/// What [`decode_window`] read: the file's frames `first..first + decoded.frames()`, the same samples
/// [`decode_path_up_to`] gives at those frames for the same end, with the same facts (`describe`, rates, bits, codec).
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    /// The window's samples, and the file's facts as [`decode_path_up_to`] reports them.
    pub decoded: Decoded,
    /// The file frame the samples start at.
    pub first: usize,
}

/// The frame `seconds` into a file at `rate`, rounded: where a listening clip's window starts (lane AUD's
/// `listen::frames`, the same expression).
fn frame_at(seconds: f64, rate: u32) -> usize {
    (seconds * f64::from(rate)).round().max(0.0) as usize
}

/// The window read of lane CLQ (2026-12-14): `enth audition FILE@START` decodes only from the frame `start_s` rounds
/// to up to `end_s`, instead of the whole file up to `end_s` ([`decode_path_up_to`]), so a late window costs what an
/// early one does. Each format seeks where it can do so exactly:
///
/// - **WAV and AIFF:** a seek to the frame (PCM; a WAV only when its block align is whole bytes per sample, as hound's
///   seek assumes).
/// - **FLAC:** frames are independent. A bisection over the bytes finds the last frame that starts at or before the
///   frame, by its header (sync code, CRC-8, the stream's channels, bits, rate and block size, the frame or sample
///   number); claxon decodes from there, checking each block's position.
/// - **MP3:** nanomp3's own seek (`minimp3_ex`'s): it pre-decodes two frames and refills the bit reservoir (511 bytes
///   back) before the frame, so the overlap, the synthesis filter and the reservoir hold what a decode from the start
///   holds, and counts the samples of frames that cannot decode while it skips.
/// - **Ogg Vorbis:** an Ogg page seek a second or more before the frame; the first packet only primes the overlap,
///   as at the start of a stream, and the first page end gives the position (its granule position). Only for a stream
///   whose first page's granule position equals the samples decoded before it (so positions are sample counts from
///   the start), and only past that first page.
///
/// `Ok(None)` means "not here": a file at 192 kHz or more (decimated, so its edges would differ), a window that starts
/// at or past the end of what [`decode_path_up_to`] reads, a stream whose positions cannot be trusted, or an Ogg
/// window inside the first second. The caller then decodes with [`decode_path_up_to`], which also gives the errors and
/// the file length a past-the-end start reports. `stop` is polled as there.
///
/// # Errors
/// Only `cancelled`, once `stop` says so: anything else the window read meets (a file that does not open or decode)
/// is `Ok(None)`, so the caller's [`decode_path_up_to`] reports it exactly as before.
pub fn decode_window(
    path: &Path,
    stop: &dyn Fn() -> bool,
    start_s: f64,
    end_s: f64,
) -> Result<Option<Window>, DecodeError> {
    decode_window_capped(path, stop, start_s, end_s, MAX_DECODE_BYTES)
}

/// [`decode_window`] holding at most `max_bytes` of samples instead of [`MAX_DECODE_BYTES`] (lane IMP). A window
/// that would hold more is "not here" (`Ok(None)`), like any other error but a stop: the caller's
/// [`decode_path_capped`] with the same cap then reads from the start and refuses it with the message.
///
/// # Errors
/// As [`decode_window`].
pub fn decode_window_capped(
    path: &Path,
    stop: &dyn Fn() -> bool,
    start_s: f64,
    end_s: f64,
    max_bytes: usize,
) -> Result<Option<Window>, DecodeError> {
    if !(start_s.is_finite() && end_s.is_finite() && start_s >= 0.0 && end_s > start_s) {
        return Ok(None);
    }
    match window(path, stop, start_s, end_s, max_bytes).map_err(|e| halted(e, stop)) {
        Err(e) if e.code != "cancelled" => Ok(None),
        // A stop that cut a read short may have made the format's window read give up ("not here").
        Ok(None) if stop() => Err(cancelled()),
        got => got,
    }
}

/// [`decode_window`]'s read, before its errors become "not here".
fn window(
    path: &Path,
    stop: &dyn Fn() -> bool,
    start_s: f64,
    end_s: f64,
    max_bytes: usize,
) -> Result<Option<Window>, DecodeError> {
    let (reader, size, format, head) = open(path, stop)?;
    let got = match format {
        Format::Wav => wav_window(reader, &head, stop, start_s, end_s, max_bytes)?,
        Format::Aiff => Some(aiff_from(reader, stop, end_s, start_s, max_bytes)?),
        Format::Flac => flac_window(reader, size, stop, start_s, end_s, max_bytes)?,
        Format::Vorbis => vorbis_window(reader, stop, start_s, end_s, max_bytes)?,
        Format::Mp3 => mp3_window(reader, size, &head, stop, start_s, end_s, max_bytes)?,
    };
    let Some((raw, first)) = got else {
        return Ok(None);
    };
    if raw.interleaved.is_empty() || !SAMPLE_RATES.contains(&raw.rate) {
        return Ok(None);
    }
    let mut d = finish(raw, format)?;
    d.limit_s = end_s;
    Ok(Some(Window { decoded: d, first }))
}

/// The format from the first bytes, else from the extension.
fn sniff(head: &[u8], path: &Path) -> Option<Format> {
    if head.len() >= 12
        && matches!(&head[..4], b"RIFF" | b"RIFX" | b"RF64")
        && &head[8..12] == b"WAVE"
    {
        return Some(Format::Wav);
    }
    if head.len() >= 12 && &head[..4] == b"FORM" && matches!(&head[8..12], b"AIFF" | b"AIFC") {
        return Some(Format::Aiff);
    }
    if head.starts_with(b"fLaC") {
        return Some(Format::Flac);
    }
    if head.starts_with(b"OggS") {
        return Some(Format::Vorbis);
    }
    if nanomp3::detect(head) {
        return Some(Format::Mp3);
    }
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    match ext.as_deref() {
        Some("mp3" | "mp2" | "mp1") => Some(Format::Mp3),
        _ => None,
    }
}

/// What a decoder produced, before decimation.
#[derive(Debug)]
struct Raw {
    interleaved: Vec<f32>,
    channels: u16,
    rate: u32,
    bits: Option<u16>,
    codec: CodecHint,
    truncated: bool,
}

/// The most interleaved samples read for `channels` at `rate` in `max_s` seconds (saturating: a huge `max_s`, as
/// `enth phrase judge --offset` can ask for, means the whole file).
fn limit(channels: u16, rate: u32, max_s: f64) -> usize {
    ((max_s * f64::from(rate)) as usize).saturating_mul(usize::from(channels.max(1)))
}

/// The most samples a decoder reserves before it has read any. A buffer grows as samples are read, and is never
/// sized from what a header claims alone: a damaged or lying header (a stream-written WAV's placeholder data size, a
/// FLAC `STREAMINFO` that claims 655,350 Hz, 8 channels and $2^{36}-1$ samples) could ask for gigabytes, and a refused
/// reservation aborts the process (in the plugin, the host with it). Review of lane UIC's drop path, 2026-12-15.
const RESERVE: usize = 1 << 20;

/// An empty buffer for at most `max` samples, of which the header claims `claimed`: reserved for at most [`RESERVE`].
fn reserve(max: usize, claimed: usize) -> Vec<f32> {
    Vec::with_capacity(max.min(claimed).min(RESERVE))
}

/// The most bytes of decoded samples one read holds when its caller gives no cap of its own (lane IMP, FXD's open
/// items): 512 MiB, 134,217,728 samples. It holds 60 s ([`decode_path`]) of any file up to 192 kHz on 8 channels or up
/// to 768 kHz in stereo, and 23 minutes of a 48 kHz stereo song, 11 at 96 kHz (`enth phrase judge`, `enth audition`
/// when it reads a file from its start). Decimation holds half as much again while it runs. A read that would hold
/// more is refused (`bad_file`).
pub const MAX_DECODE_BYTES: usize = 512 << 20;

/// The bytes of one decoded sample.
const SAMPLE_BYTES: usize = size_of::<f32>();

/// `bytes` in a message: "64 MiB" for whole mebibytes, else the bytes.
fn size(bytes: usize) -> String {
    if bytes >= 1 << 20 && bytes.is_multiple_of(1 << 20) {
        format!("{} MiB", bytes >> 20)
    } else {
        format!("{bytes} bytes")
    }
}

/// What one read may hold (lane IMP): its time cap in samples (the read stops there, `truncated`) and its byte cap
/// in samples (the read is refused past it). A buffer grows by doubling up to the lower of the two and never past it,
/// through `try_reserve_exact`, so it never outgrows the cap and a growth the allocator refuses is an error, not an
/// abort.
#[derive(Clone, Copy, Debug)]
struct Budget {
    /// The samples of the read's seconds ([`limit`]), or of its window; `usize::MAX` for none.
    time: usize,
    /// The byte cap's samples.
    held: usize,
    /// The byte cap, and the stream's channels and rate, for the message.
    max_bytes: usize,
    channels: u16,
    rate: u32,
}

impl Budget {
    fn new(time: usize, max_bytes: usize, channels: u16, rate: u32) -> Self {
        Budget {
            time,
            held: max_bytes / SAMPLE_BYTES,
            max_bytes,
            channels,
            rate,
        }
    }

    /// The most samples a buffer of the read holds.
    fn hold(&self) -> usize {
        self.time.min(self.held)
    }

    /// The refusal of a read that would hold more than its cap.
    fn refused(&self) -> DecodeError {
        let per_s = f64::from(self.rate) * f64::from(self.channels.max(1)) * SAMPLE_BYTES as f64;
        DecodeError {
            code: "bad_file",
            message: format!(
                "the file decodes to more than {}, the most this read holds: {} channels at {} Hz fill that in {:.3} s",
                size(self.max_bytes),
                self.channels,
                self.rate,
                self.max_bytes as f64 / per_s.max(1.0)
            ),
            hint: "read a shorter part of it, or export it again in stereo at 48 kHz".to_owned(),
        }
    }

    /// Capacity in `out` for `want` samples: doubled, but never past [`hold`](Self::hold) (or `want`, when more).
    fn room(&self, out: &mut Vec<f32>, want: usize) -> Result<(), DecodeError> {
        if want > out.capacity() {
            let to = out
                .capacity()
                .saturating_mul(2)
                .clamp(want, self.hold().max(want));
            out.try_reserve_exact(to - out.len())
                .map_err(|_| DecodeError {
                    code: "bad_file",
                    message: format!(
                        "decoding the file needs {} at once, which this machine did not give",
                        size(to.saturating_mul(SAMPLE_BYTES))
                    ),
                    hint: "close other programs, or read a shorter part of it".to_owned(),
                })?;
        }
        Ok(())
    }

    /// Before sample `i` of a read that pushes one sample at a time into `out` (`i` is `out.len()`, under the time
    /// cap): refused at the byte cap; every [`POLL`] samples `stop` is polled and room made for the next ones.
    fn before(
        &self,
        i: usize,
        out: &mut Vec<f32>,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), DecodeError> {
        if i >= self.held {
            return Err(self.refused());
        }
        if i.is_multiple_of(POLL) {
            if stop() {
                return Err(cancelled());
            }
            self.room(out, i.saturating_add(POLL).min(self.hold()))?;
        }
        Ok(())
    }

    /// Room in `out` for `n` more samples: refused when it would then hold more than the byte cap.
    fn fit(&self, out: &mut Vec<f32>, n: usize) -> Result<(), DecodeError> {
        let want = out.len().saturating_add(n);
        if want > self.held {
            return Err(self.refused());
        }
        self.room(out, want)
    }

    /// Appends `samples` to `out` ([`fit`](Self::fit)).
    fn put(&self, out: &mut Vec<f32>, samples: &[f32]) -> Result<(), DecodeError> {
        self.fit(out, samples.len())?;
        out.extend_from_slice(samples);
        Ok(())
    }

    /// Appends what of `samples` the time cap leaves room for ([`put`](Self::put)); whether it reached the time cap.
    fn take(&self, out: &mut Vec<f32>, samples: &[f32]) -> Result<bool, DecodeError> {
        let room = self.time.saturating_sub(out.len());
        self.put(out, &samples[..samples.len().min(room)])?;
        Ok(out.len() >= self.time)
    }
}

/// The highest file rate read: 768 kHz, the highest PCM rate in use (decimated three times, to 96 kHz). Without a
/// bound, halving alone takes any rate of the form $r \times 2^k$ down into the analysis's range (8 kHz doubled 19
/// times is 4,194,304,000 Hz), and the decode's cap, [`MAX_DECODE_S`] times the claimed rate, would hold nothing back
/// (review 6, F3, lane FXD).
pub const MAX_FILE_RATE: u32 = 768_000;

/// The most channels an Ogg Vorbis stream may have here: the eight whose order the Vorbis I specification defines
/// (FLAC's own limit). Its header may claim up to 255, and a packet of a few bytes decodes to thousands of frames on
/// each, so a small file could decode past what the machine holds within the 60 s cap (review 6, F3).
pub const MAX_VORBIS_CHANNELS: u8 = 8;

/// Whether [`finish`] takes a file at `rate`: at most [`MAX_FILE_RATE`], and within the analysis's range once halved
/// while it is at or above the range's top and even. Checked before a decoder reads (as [`wav_window`] does), so a
/// header with a rate no file has reads nothing; for every rate it accepts, nothing changes.
fn rate_taken(rate: u32) -> bool {
    if rate > MAX_FILE_RATE {
        return false;
    }
    let mut r = rate;
    while r >= SAMPLE_RATES.end && r.is_multiple_of(2) {
        r /= 2;
    }
    SAMPLE_RATES.contains(&r)
}

/// [`finish`]'s error for a file at `rate` ([`rate_taken`] false).
fn rate_refused(rate: u32) -> DecodeError {
    DecodeError {
        code: "sample_rate",
        message: format!("the file is at {rate} Hz"),
        hint: rate_hint(),
    }
}

fn wav(
    reader: impl Read,
    stop: &dyn Fn() -> bool,
    max_s: f64,
    max_bytes: usize,
) -> Result<Raw, DecodeError> {
    let mut r = hound::WavReader::new(reader).map_err(|e| bad(Format::Wav, e))?;
    let spec = r.spec();
    if !rate_taken(spec.sample_rate) {
        return Err(rate_refused(spec.sample_rate));
    }
    let max = limit(spec.channels, spec.sample_rate, max_s);
    let budget = Budget::new(max, max_bytes, spec.channels, spec.sample_rate);
    let mut out = reserve(budget.hold(), r.len() as usize);
    let mut truncated = false;
    match spec.sample_format {
        hound::SampleFormat::Float => {
            for (i, s) in r.samples::<f32>().enumerate() {
                if i >= max {
                    truncated = true;
                    break;
                }
                budget.before(i, &mut out, stop)?;
                out.push(s.map_err(|e| bad(Format::Wav, e))?);
            }
        }
        hound::SampleFormat::Int => {
            let scale = 1.0 / f64::from(1u32 << (spec.bits_per_sample.clamp(1, 32) - 1));
            for (i, s) in r.samples::<i32>().enumerate() {
                if i >= max {
                    truncated = true;
                    break;
                }
                budget.before(i, &mut out, stop)?;
                let v = s.map_err(|e| bad(Format::Wav, e))?;
                out.push((f64::from(v) * scale) as f32);
            }
        }
    }
    Ok(Raw {
        interleaved: out,
        channels: spec.channels,
        rate: spec.sample_rate,
        bits: Some(spec.bits_per_sample),
        codec: CodecHint::lossless(Codec::Pcm),
        truncated,
    })
}

/// The channels and block align of a RIFF WAVE file's `fmt ` chunk, when `head` holds it.
fn wav_block_align(head: &[u8]) -> Option<(u16, u16)> {
    if head.len() < 12 || &head[..4] != b"RIFF" {
        return None;
    }
    let mut p = 12usize;
    while p + 8 <= head.len() {
        let size =
            u32::from_le_bytes([head[p + 4], head[p + 5], head[p + 6], head[p + 7]]) as usize;
        if &head[p..p + 4] == b"fmt " {
            let b = head.get(p + 8..p + 8 + 16)?;
            return Some((
                u16::from_le_bytes([b[2], b[3]]),
                u16::from_le_bytes([b[12], b[13]]),
            ));
        }
        p = p.checked_add(8 + size + (size & 1))?;
    }
    None
}

/// [`wav`]'s samples from the frame `start_s` rounds to, through `end_s` ([`decode_window`]): hound's seek, which
/// steps `bits / 8` bytes per sample, so only for a file whose block align says that is how it stores them.
fn wav_window(
    reader: impl Read + Seek,
    head: &[u8],
    stop: &dyn Fn() -> bool,
    start_s: f64,
    end_s: f64,
    max_bytes: usize,
) -> Result<Option<(Raw, usize)>, DecodeError> {
    let mut r = hound::WavReader::new(reader).map_err(|e| bad(Format::Wav, e))?;
    let spec = r.spec();
    let channels = usize::from(spec.channels);
    let whole_bytes = spec.bits_per_sample % 8 == 0
        && wav_block_align(head)
            == Some((
                spec.channels,
                spec.channels.saturating_mul(spec.bits_per_sample / 8),
            ));
    if channels == 0 || !whole_bytes || !SAMPLE_RATES.contains(&spec.sample_rate) {
        return Ok(None);
    }
    let total = r.duration() as usize;
    let cap = (end_s * f64::from(spec.sample_rate)) as usize;
    let end = total.min(cap);
    let first = frame_at(start_s, spec.sample_rate);
    let Ok(at) = u32::try_from(first) else {
        return Ok(None);
    };
    if first >= end {
        return Ok(None);
    }
    r.seek(at).map_err(|e| bad(Format::Wav, e))?;
    let want = (end - first).saturating_mul(channels);
    let budget = Budget::new(want, max_bytes, spec.channels, spec.sample_rate);
    let mut out = reserve(budget.hold(), want);
    match spec.sample_format {
        hound::SampleFormat::Float => {
            for (i, s) in r.samples::<f32>().take(want).enumerate() {
                budget.before(i, &mut out, stop)?;
                out.push(s.map_err(|e| bad(Format::Wav, e))?);
            }
        }
        hound::SampleFormat::Int => {
            let scale = 1.0 / f64::from(1u32 << (spec.bits_per_sample.clamp(1, 32) - 1));
            for (i, s) in r.samples::<i32>().take(want).enumerate() {
                budget.before(i, &mut out, stop)?;
                let v = s.map_err(|e| bad(Format::Wav, e))?;
                out.push((f64::from(v) * scale) as f32);
            }
        }
    }
    Ok(Some((
        Raw {
            interleaved: out,
            channels: spec.channels,
            rate: spec.sample_rate,
            bits: Some(spec.bits_per_sample),
            codec: CodecHint::lossless(Codec::Pcm),
            truncated: total > cap,
        },
        first,
    )))
}

/// How an AIFF file stores one sample (its `COMM` chunk's sample size and, in AIFF-C, compression type).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AiffEncoding {
    /// Two's-complement integers in `bytes` bytes, their bits left-justified as AIFF stores them: big-endian (AIFF,
    /// AIFF-C `NONE` and `twos`) or little-endian (AIFF-C `sowt`).
    Int { bytes: usize, little: bool },
    /// IEEE 754 binary32, big-endian (AIFF-C `fl32`, `FL32`).
    F32,
    /// IEEE 754 binary64, big-endian (AIFF-C `fl64`, `FL64`).
    F64,
}

impl AiffEncoding {
    /// Bytes per sample.
    fn bytes(self) -> usize {
        match self {
            AiffEncoding::Int { bytes, .. } => bytes,
            AiffEncoding::F32 => 4,
            AiffEncoding::F64 => 8,
        }
    }

    /// One sample in −1..1. An integer is scaled by a power of two of its container (exact, and the same bits as the
    /// same samples in a WAV of that depth: AIFF's left-justified bits make a 12-bit sample in two bytes read as the
    /// WAV reader's 12-bit value over 2¹¹); a float is taken as stored.
    fn sample(self, b: &[u8]) -> f32 {
        match self {
            AiffEncoding::Int { bytes, little } => {
                let push = |u: u32, byte: &u8| (u << 8) | u32::from(*byte);
                let u = if little {
                    b[..bytes].iter().rev().fold(0, push)
                } else {
                    b[..bytes].iter().fold(0, push)
                };
                let v = (u << (32 - 8 * bytes)) as i32;
                (f64::from(v) * (1.0 / 2_147_483_648.0)) as f32
            }
            AiffEncoding::F32 => f32::from_be_bytes([b[0], b[1], b[2], b[3]]),
            AiffEncoding::F64 => {
                f64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]) as f32
            }
        }
    }
}

/// What an AIFF file's `COMM` chunk says.
#[derive(Clone, Copy, Debug, PartialEq)]
struct AiffComm {
    channels: u16,
    frames: u32,
    bits: u16,
    rate: u32,
    encoding: AiffEncoding,
}

/// The IEEE 754 80-bit extended number of a `COMM` chunk's sample rate (sign, a 15-bit exponent biased by 16,383, a
/// 64-bit mantissa with its integer bit explicit), as an `f64`: `None` for zero, a negative number, an infinity or a
/// NaN. Scaled by exact powers of two, so the same bytes give the same rate everywhere.
fn extended(b: [u8; 10]) -> Option<f64> {
    let sign_exp = u16::from_be_bytes([b[0], b[1]]);
    let mantissa = u64::from_be_bytes([b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9]]);
    let exp = i32::from(sign_exp & 0x7fff);
    if sign_exp & 0x8000 != 0 || exp == 0x7fff || mantissa == 0 {
        return None;
    }
    // value = mantissa · 2^(exp − 16383 − 63); a power of two 2^s for 0 ≤ s ≤ 1000 is an exact normal f64.
    let pow2 = |s: i32| f64::from_bits(((1023 + s) as u64) << 52);
    let mut v = mantissa as f64;
    let mut e = exp - 16_383 - 63;
    while e > 0 {
        let s = e.min(1000);
        v *= pow2(s);
        e -= s;
    }
    while e < 0 {
        let s = (-e).min(1000);
        v /= pow2(s);
        e += s;
    }
    (v.is_finite() && v > 0.0).then_some(v)
}

/// Read a `COMM` chunk's body (`aifc`: the AIFF-C form, which adds the compression type).
fn aiff_comm(body: &[u8], aifc: bool) -> Result<AiffComm, DecodeError> {
    if body.len() < 18 || (aifc && body.len() < 22) {
        return Err(bad(Format::Aiff, "its COMM chunk is too short"));
    }
    let channels = i16::from_be_bytes([body[0], body[1]]);
    let frames = u32::from_be_bytes([body[2], body[3], body[4], body[5]]);
    let bits = i16::from_be_bytes([body[6], body[7]]);
    let mut rate = [0u8; 10];
    rate.copy_from_slice(&body[8..18]);
    let kind: [u8; 4] = if aifc {
        [body[18], body[19], body[20], body[21]]
    } else {
        *b"NONE"
    };
    let channels = u16::try_from(channels)
        .map_err(|_| bad(Format::Aiff, format!("it says it has {channels} channels")))?;
    let encoding = match &kind {
        b"NONE" | b"twos" | b"sowt" => {
            if !(1..=32).contains(&bits) {
                return Err(bad(
                    Format::Aiff,
                    format!("its samples are {bits} bits (1 to 32 are read)"),
                ));
            }
            AiffEncoding::Int {
                bytes: (bits as usize).div_ceil(8),
                little: &kind == b"sowt",
            }
        }
        b"fl32" | b"FL32" => AiffEncoding::F32,
        b"fl64" | b"FL64" => AiffEncoding::F64,
        other => {
            return Err(DecodeError {
                code: "unknown_format",
                message: format!(
                    "the AIFF-C file is compressed ('{}'), which this build does not read",
                    other.escape_ascii()
                ),
                hint: "export it as uncompressed AIFF (or AIFF-C 'NONE', 'sowt', 'fl32') or as WAV"
                    .to_owned(),
            });
        }
    };
    let bits = match encoding {
        AiffEncoding::Int { .. } => bits as u16,
        AiffEncoding::F32 => 32,
        AiffEncoding::F64 => 64,
    };
    let hz = extended(rate)
        .map(f64::round)
        .filter(|&r| (1.0..=f64::from(u32::MAX)).contains(&r))
        .ok_or_else(|| DecodeError {
            code: "sample_rate",
            message: "the AIFF file's sample rate is not a positive number".to_owned(),
            hint: rate_hint(),
        })?;
    Ok(AiffComm {
        channels,
        frames,
        bits,
        rate: hz as u32,
        encoding,
    })
}

/// Fill `buf` as far as the reader goes; the count read (short only at the end).
fn read_full(r: &mut impl Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match r.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(filled)
}

/// **AIFF and AIFF-C, by hand** (lane `INTa`; no dependency): a `FORM` of chunks, each an id, a big-endian size and a
/// body padded to an even length, in any order. `COMM` gives the channels, the frames, the sample size, the rate (an
/// 80-bit extended number, [`extended`], rounded to the nearest hertz: a 22,254.545 Hz file plays 0.04 cents sharp)
/// and, in AIFF-C, the compression type; `SSND` gives an offset, a block size and the samples, interleaved. Read:
/// big-endian integers of 1 to 32 bits (AIFF; AIFF-C `NONE` and `twos`), little-endian ones (`sowt`), and big-endian
/// floats (`fl32`, `fl64`); any other compression is refused as `unknown_format` with a hint. Other chunks (markers,
/// instruments, comments, `FVER`) are skipped. A file that ends inside its `SSND` keeps the whole frames it holds,
/// and an `SSND` size a writer never filled in reads to the end.
fn aiff(
    reader: impl Read + Seek,
    stop: &dyn Fn() -> bool,
    max_s: f64,
    max_bytes: usize,
) -> Result<Raw, DecodeError> {
    aiff_from(reader, stop, max_s, 0.0, max_bytes).map(|(raw, _)| raw)
}

/// [`aiff`] from the frame `start_s` rounds to (lane CLQ, [`decode_window`]; 0 is the whole file): the samples of
/// frames `first..` up to `max_s`, and `first`. A start past the end reads nothing.
fn aiff_from(
    mut reader: impl Read + Seek,
    stop: &dyn Fn() -> bool,
    max_s: f64,
    start_s: f64,
    max_bytes: usize,
) -> Result<(Raw, usize), DecodeError> {
    let io = |e: std::io::Error| bad(Format::Aiff, e);
    let mut form = [0u8; 12];
    reader.read_exact(&mut form).map_err(io)?;
    let aifc = &form[8..12] == b"AIFC";
    let mut comm = None;
    let mut ssnd: Option<(u64, u64)> = None;
    let mut pos = 12u64;
    while comm.is_none() || ssnd.is_none() {
        let mut head = [0u8; 8];
        if read_full(&mut reader, &mut head).map_err(io)? < head.len() {
            break;
        }
        let size = u64::from(u32::from_be_bytes([head[4], head[5], head[6], head[7]]));
        let body = pos + 8;
        match &head[..4] {
            b"COMM" => {
                let mut b = vec![0u8; size.min(256) as usize];
                let n = read_full(&mut reader, &mut b).map_err(io)?;
                comm = Some(aiff_comm(&b[..n], aifc)?);
            }
            b"SSND" => ssnd = Some((body, size)),
            _ => {}
        }
        pos = body + size + (size & 1);
        reader.seek(SeekFrom::Start(pos)).map_err(io)?;
    }
    let comm = comm.ok_or_else(|| bad(Format::Aiff, "it has no COMM chunk"))?;
    let Some((body, size)) = ssnd else {
        if comm.frames == 0 {
            // A file with no frames may leave its SSND out: `finish` says it holds no audio.
            let raw = Raw {
                interleaved: Vec::new(),
                channels: comm.channels,
                rate: comm.rate,
                bits: Some(comm.bits),
                codec: CodecHint::lossless(Codec::Pcm),
                truncated: false,
            };
            return Ok((raw, 0));
        }
        return Err(bad(Format::Aiff, "it has no SSND chunk"));
    };
    // The rate before the samples, as WAV, FLAC and Ogg Vorbis check theirs (lane IMP): the read's cap is seconds
    // times the rate, so a rate no file has read the whole `SSND` into memory, four bytes a byte, before `finish`
    // refused it.
    if !rate_taken(comm.rate) {
        return Err(rate_refused(comm.rate));
    }
    reader.seek(SeekFrom::Start(body)).map_err(io)?;
    let mut offset = [0u8; 8];
    reader.read_exact(&mut offset).map_err(io)?;
    let offset = u64::from(u32::from_be_bytes([
        offset[0], offset[1], offset[2], offset[3],
    ]));
    let bps = comm.encoding.bytes();
    let channels = usize::from(comm.channels);
    let mut frames = u64::from(comm.frames);
    if let Some(len) = size.checked_sub(8 + offset).filter(|&l| l > 0) {
        frames = frames.min(len / (bps * channels.max(1)) as u64);
    }
    let total = usize::try_from(frames)
        .unwrap_or(usize::MAX)
        .saturating_mul(channels);
    let max = limit(comm.channels, comm.rate, max_s);
    let first = frame_at(start_s, comm.rate);
    let skip = first.saturating_mul(channels).min(total.min(max));
    reader
        .seek(SeekFrom::Start(body + 8 + offset + (skip * bps) as u64))
        .map_err(io)?;
    let want = total.min(max) - skip;
    let budget = Budget::new(want, max_bytes, comm.channels, comm.rate);
    // Grown as read, never sized from the header alone: a damaged header cannot ask for gigabytes.
    let mut out = reserve(budget.hold(), want);
    let mut buf = vec![0u8; POLL * bps];
    while out.len() < want {
        if stop() {
            return Err(cancelled());
        }
        let n = (want - out.len()).min(POLL) * bps;
        let got = read_full(&mut reader, &mut buf[..n]).map_err(io)?;
        budget.fit(&mut out, got / bps)?;
        out.extend(
            buf[..got - got % bps]
                .chunks_exact(bps)
                .map(|b| comm.encoding.sample(b)),
        );
        if got < n {
            break;
        }
    }
    let raw = Raw {
        interleaved: out,
        channels: comm.channels,
        rate: comm.rate,
        bits: Some(comm.bits),
        codec: CodecHint::lossless(Codec::Pcm),
        truncated: total > max,
    };
    Ok((raw, first))
}

fn flac(
    reader: impl Read,
    stop: &dyn Fn() -> bool,
    max_s: f64,
    max_bytes: usize,
) -> Result<Raw, DecodeError> {
    let mut r = claxon::FlacReader::new(reader).map_err(|e| bad(Format::Flac, e))?;
    let info = r.streaminfo();
    let channels = u16::try_from(info.channels).unwrap_or(u16::MAX);
    if !rate_taken(info.sample_rate) {
        return Err(rate_refused(info.sample_rate));
    }
    let max = limit(channels, info.sample_rate, max_s);
    let scale = 1.0 / f64::from(1u32 << (info.bits_per_sample.clamp(1, 32) - 1));
    let claimed = info.samples.map_or(0, |s| {
        usize::try_from(s)
            .unwrap_or(usize::MAX)
            .saturating_mul(usize::from(channels))
    });
    let budget = Budget::new(max, max_bytes, channels, info.sample_rate);
    let mut out = reserve(budget.hold(), claimed);
    let mut truncated = false;
    for (i, s) in r.samples().enumerate() {
        if i >= max {
            truncated = true;
            break;
        }
        budget.before(i, &mut out, stop)?;
        let v = s.map_err(|e| bad(Format::Flac, e))?;
        out.push((f64::from(v) * scale) as f32);
    }
    Ok(Raw {
        interleaved: out,
        channels,
        rate: info.sample_rate,
        bits: u16::try_from(info.bits_per_sample).ok(),
        codec: CodecHint::lossless(Codec::Flac),
        truncated,
    })
}

/// FLAC's frame-header CRC-8 (polynomial x^8 + x^2 + x + 1, initial value 0).
fn crc8(bytes: &[u8]) -> u8 {
    let mut crc = 0u8;
    for &b in bytes {
        crc ^= b;
        for _ in 0..8 {
            crc = if crc & 0x80 == 0 {
                crc << 1
            } else {
                (crc << 1) ^ 0x07
            };
        }
    }
    crc
}

/// The first sample of the FLAC frame whose header starts `b`, when `b` starts a header this stream can have: the
/// sync code, zero reserved bits, the stream's channel count, bits per sample and rate, a block size within its
/// largest, a well-formed frame or sample number and a matching CRC-8. A fixed-blocksize frame `n` starts at
/// `n` times the stream's block size (every frame but the last has it).
fn flac_header(b: &[u8], info: &claxon::metadata::StreamInfo) -> Option<u64> {
    if b.len() < 6 || b[0] != 0xFF || b[1] & 0xFE != 0xF8 || b[3] & 1 != 0 {
        return None;
    }
    let variable = b[1] & 1 == 1;
    let (bs_code, sr_code) = (b[2] >> 4, b[2] & 0x0F);
    let channels = match b[3] >> 4 {
        c @ 0..=7 => u32::from(c) + 1,
        8..=10 => 2,
        _ => return None,
    };
    let bits = match (b[3] >> 1) & 7 {
        0 => info.bits_per_sample,
        1 => 8,
        2 => 12,
        4 => 16,
        5 => 20,
        6 => 24,
        7 => 32,
        _ => return None,
    };
    if bs_code == 0
        || channels != info.channels
        || bits != info.bits_per_sample
        || (!variable && info.min_block_size != info.max_block_size)
    {
        return None;
    }
    let lead = b[4];
    let extra = lead.leading_ones() as usize;
    let (mut number, extra) = match extra {
        0 => (u64::from(lead), 0),
        2..=7 => (u64::from(lead & (0x7F >> extra)), extra - 1),
        _ => return None,
    };
    if !variable && extra > 5 {
        return None;
    }
    let mut p = 5;
    for _ in 0..extra {
        let c = *b.get(p)?;
        if c & 0xC0 != 0x80 {
            return None;
        }
        number = (number << 6) | u64::from(c & 0x3F);
        p += 1;
    }
    let byte = |i: usize| b.get(i).copied().map(u32::from);
    let block = match bs_code {
        1 => 192,
        2..=5 => 576 << (bs_code - 2),
        6 => {
            p += 1;
            byte(p - 1)? + 1
        }
        7 => {
            p += 2;
            (byte(p - 2)? << 8 | byte(p - 1)?) + 1
        }
        _ => 256 << (bs_code - 8),
    };
    let rate = match sr_code {
        0 => info.sample_rate,
        1 => 88_200,
        2 => 176_400,
        3 => 192_000,
        4 => 8_000,
        5 => 16_000,
        6 => 22_050,
        7 => 24_000,
        8 => 32_000,
        9 => 44_100,
        10 => 48_000,
        11 => 96_000,
        12 => {
            p += 1;
            byte(p - 1)? * 1000
        }
        13 | 14 => {
            p += 2;
            let v = byte(p - 2)? << 8 | byte(p - 1)?;
            if sr_code == 13 { v } else { v * 10 }
        }
        _ => return None,
    };
    if rate != info.sample_rate
        || block > u32::from(info.max_block_size)
        || crc8(b.get(..p)?) != *b.get(p)?
    {
        return None;
    }
    Some(if variable {
        number
    } else {
        number * u64::from(info.max_block_size)
    })
}

/// The first FLAC frame header at or after byte `from` and before byte `to`: its offset and first sample.
fn flac_next_frame(
    file: &mut (impl Read + Seek),
    from: u64,
    to: u64,
    info: &claxon::metadata::StreamInfo,
) -> std::io::Result<Option<(u64, u64)>> {
    const HEADER_MAX: usize = 16;
    let mut buf = vec![0u8; 64 * 1024];
    let mut pos = from;
    while pos < to {
        file.seek(SeekFrom::Start(pos))?;
        let n = read_full(file, &mut buf)?;
        let eof = n < buf.len();
        let scan = if eof { n } else { n - HEADER_MAX };
        for i in 0..scan {
            if pos + i as u64 >= to {
                return Ok(None);
            }
            if buf[i] == 0xFF
                && let Some(first) = flac_header(&buf[i..n], info)
            {
                return Ok(Some((pos + i as u64, first)));
            }
        }
        if eof {
            return Ok(None);
        }
        pos += scan as u64;
    }
    Ok(None)
}

/// Where a FLAC file's first frame starts: after `fLaC` and its metadata blocks.
fn flac_audio_start(file: &mut (impl Read + Seek)) -> std::io::Result<Option<u64>> {
    file.seek(SeekFrom::Start(4))?;
    let mut pos = 4u64;
    loop {
        let mut h = [0u8; 4];
        if read_full(file, &mut h)? < 4 {
            return Ok(None);
        }
        pos += 4 + u64::from(u32::from_be_bytes([0, h[1], h[2], h[3]]));
        if h[0] & 0x80 != 0 {
            return Ok(Some(pos));
        }
        file.seek(SeekFrom::Start(pos))?;
    }
}

/// [`flac`]'s samples from the frame `start_s` rounds to, through `end_s` ([`decode_window`]). FLAC frames decode on
/// their own, so the window starts at the last frame that starts at or before the frame, found by bisecting the bytes
/// on frame headers ([`flac_header`]); claxon then checks each frame's CRC-16, and every block's position is checked
/// against claxon's own (a mismatch gives `None`).
fn flac_window(
    mut reader: impl Read + Seek,
    size: u64,
    stop: &dyn Fn() -> bool,
    start_s: f64,
    end_s: f64,
    max_bytes: usize,
) -> Result<Option<(Raw, usize)>, DecodeError> {
    let io = |e: std::io::Error| bad(Format::Flac, e);
    let info = claxon::FlacReader::new(&mut reader)
        .map_err(|e| bad(Format::Flac, e))?
        .streaminfo();
    let rate = info.sample_rate;
    if !SAMPLE_RATES.contains(&rate) || info.channels == 0 || info.max_block_size == 0 {
        return Ok(None);
    }
    let cap = (end_s * f64::from(rate)) as usize;
    let first = frame_at(start_s, rate);
    if first >= cap {
        return Ok(None);
    }
    let Some(audio) = flac_audio_start(&mut reader).map_err(io)? else {
        return Ok(None);
    };
    // The first frame starts where the metadata ends, at sample 0: positions count from there.
    if flac_next_frame(&mut reader, audio, audio + 1, &info).map_err(io)? != Some((audio, 0)) {
        return Ok(None);
    }
    let target = first as u64;
    let (mut lo, mut lo_first) = (audio, 0u64);
    let mut hi = size.max(audio + 1);
    // Down to 4 KiB: the last frame that starts at or before the window starts in `lo..hi`, so decoding from `lo`
    // passes at most 4 KiB of frames before it.
    while hi - lo > 4096 {
        if stop() {
            return Err(cancelled());
        }
        let mid = lo + (hi - lo) / 2;
        match flac_next_frame(&mut reader, mid, hi, &info).map_err(io)? {
            Some((off, at)) if at <= target => {
                if at < lo_first {
                    return Ok(None);
                }
                (lo, lo_first) = (off, at);
            }
            _ => hi = mid,
        }
    }
    reader.seek(SeekFrom::Start(lo)).map_err(io)?;
    let mut frames = claxon::frame::FrameReader::new(claxon::input::BufferedReader::new(reader));
    let scale = 1.0 / f64::from(1u32 << (info.bits_per_sample.clamp(1, 32) - 1));
    let nominal = u64::from(info.max_block_size);
    let end = cap as u64;
    let ch = info.channels as usize;
    let budget = Budget::new(
        (cap - first).saturating_mul(ch),
        max_bytes,
        u16::try_from(info.channels).unwrap_or(u16::MAX),
        rate,
    );
    let mut out = Vec::new();
    let mut at = lo_first;
    let mut buffer = Vec::new();
    // Until a block passes the window's end, or the stream ends: `flac` reports a cut once a sample lies past it.
    while at <= end {
        if stop() {
            return Err(cancelled());
        }
        let block = match frames.read_next_or_eof(buffer) {
            Ok(Some(b)) => b,
            Ok(None) => break,
            // A damaged frame: the whole-file read says what it says about it.
            Err(_) => return Ok(None),
        };
        let dur = u64::from(block.duration());
        // claxon's position: the sample number, or the frame number times this block's size, which is the frame's
        // start for every block but a short last one of a fixed-blocksize stream.
        let time = block.time();
        let placed = time == at
            || (dur > 0 && dur < nominal && time % dur == 0 && time / dur * nominal == at);
        if !placed || block.channels() != info.channels {
            return Ok(None);
        }
        let span = target.max(at)..(at + dur).min(end);
        budget.fit(
            &mut out,
            (span.end.saturating_sub(span.start) as usize).saturating_mul(ch),
        )?;
        for i in span {
            let j = (i - at) as u32;
            for c in 0..info.channels {
                out.push((f64::from(block.sample(c, j)) * scale) as f32);
            }
        }
        at += dur;
        buffer = block.into_buffer();
    }
    if at <= target {
        return Ok(None);
    }
    let raw = Raw {
        interleaved: out,
        channels: u16::try_from(info.channels).unwrap_or(u16::MAX),
        rate,
        bits: u16::try_from(info.bits_per_sample).ok(),
        codec: CodecHint::lossless(Codec::Flac),
        truncated: at > end,
    };
    Ok(Some((raw, first)))
}

/// The comment and setup headers of the Ogg Vorbis stream `reader` reads from its start, checked before lewton reads
/// them ([`crate::vorbis_headers`], lane IMP), and `reader` back at the start.
fn vorbis_headers(reader: &mut (impl Read + Seek)) -> Result<(), DecodeError> {
    use crate::vorbis_headers::{Refused, check};
    check(reader).map_err(|e| match e {
        Refused::Io(e) => bad(Format::Vorbis, e),
        Refused::Headers(why) => DecodeError {
            code: "bad_file",
            message: format!("the Ogg Vorbis file's headers are refused: {why}"),
            hint: "check the file plays elsewhere, or export it again as WAV".to_owned(),
        },
    })?;
    reader
        .seek(SeekFrom::Start(0))
        .map_err(|e| bad(Format::Vorbis, e))?;
    Ok(())
}

fn vorbis(
    mut reader: impl Read + Seek,
    stop: &dyn Fn() -> bool,
    max_s: f64,
    max_bytes: usize,
) -> Result<Raw, DecodeError> {
    use lewton::inside_ogg::OggStreamReader;
    use lewton::samples::InterleavedSamples;
    vorbis_headers(&mut reader)?;
    let mut r = OggStreamReader::new(reader).map_err(|e| DecodeError {
        hint: "only Ogg Vorbis is read (not Ogg Opus or FLAC in Ogg): export the file as WAV"
            .to_owned(),
        ..bad(Format::Vorbis, e)
    })?;
    let channels = u16::from(r.ident_hdr.audio_channels);
    let rate = r.ident_hdr.audio_sample_rate;
    let nominal = r.ident_hdr.bitrate_nominal;
    // The header's claims, checked before a packet decodes (review 6, F3): the rate sizes the cap, and lewton takes any
    // rate but 0 and up to 255 channels.
    if !rate_taken(rate) {
        return Err(rate_refused(rate));
    }
    if r.ident_hdr.audio_channels > MAX_VORBIS_CHANNELS {
        return Err(vorbis_channels(r.ident_hdr.audio_channels));
    }
    let budget = Budget::new(limit(channels, rate, max_s), max_bytes, channels, rate);
    let mut out = Vec::new();
    let mut truncated = false;
    loop {
        if stop() {
            return Err(cancelled());
        }
        let packet = r
            .read_dec_packet_generic::<InterleavedSamples<f32>>()
            .map_err(|e| bad(Format::Vorbis, e))?;
        let Some(p) = packet else { break };
        // A chained stream: lewton read its headers when it reached it and goes on at its rate and channel count, so
        // its samples would come out as the first stream's (lane IMP). One like the first reads on.
        let now = (
            u16::from(r.ident_hdr.audio_channels),
            r.ident_hdr.audio_sample_rate,
        );
        if now != (channels, rate) {
            let on = |c: u16| {
                if c == 1 {
                    "1 channel".to_owned()
                } else {
                    format!("{c} channels")
                }
            };
            return Err(DecodeError {
                code: "bad_file",
                message: format!(
                    "the Ogg Vorbis file chains a stream at {} Hz on {} to one at {rate} Hz on {}",
                    now.1,
                    on(now.0),
                    on(channels)
                ),
                hint: "export it again as one stream (WAV, or Ogg Vorbis)".to_owned(),
            });
        }
        if budget.take(&mut out, &p.samples)? {
            truncated = true;
            break;
        }
    }
    let kbps = u32::try_from(nominal)
        .ok()
        .filter(|&b| b > 0)
        .map(|b| (b + 500) / 1000);
    Ok(Raw {
        interleaved: out,
        channels,
        rate,
        bits: None,
        codec: CodecHint::lossy(Codec::Vorbis, kbps),
        truncated,
    })
}

/// The error of an Ogg Vorbis stream with more than [`MAX_VORBIS_CHANNELS`] channels.
fn vorbis_channels(channels: u8) -> DecodeError {
    DecodeError {
        code: "bad_file",
        message: format!(
            "the Ogg Vorbis file has {channels} channels; at most {MAX_VORBIS_CHANNELS} are read"
        ),
        hint: "export it again in stereo or mono".to_owned(),
    }
}

/// An MP3 stream opened for reading from its start, **without a scan** (review 6, F2, lane FXD): `Reader::new` reads
/// every frame of a stream with no Xing/Info tag to learn its length (and keeps 16 bytes a frame for its seek index)
/// before it decodes a sample, which for a large file took seconds and a drop did up to four times. A tag still gives
/// the length; without one, the first seek builds the index. The samples read from the start are the same.
fn mp3_open<R: Read + Seek>(reader: R) -> Result<nanomp3::Reader<R, f32>, nanomp3::Error> {
    nanomp3::Reader::with_options(reader, nanomp3::Options::default().skip_scan(true))
}

/// An MP3's bitrate hint (kbps). With a VBR tag (LAME and `FFmpeg` write one): the average over the stream from the
/// length the tag gives, the file's tags included, as before lane FXD. Without one, whose length only a scan of every
/// frame would give: the mean bitrate of the frames in the file's first 64 KiB (`head`), which is the bitrate of a
/// constant-bitrate stream.
fn mp3_kbps<R: Read + Seek>(r: &nanomp3::Reader<R, f32>, size: u64, head: &[u8]) -> Option<u32> {
    let rate = r.sample_rate();
    if let Some(n) = r.total_samples().filter(|&n| n > 0 && rate > 0) {
        let seconds = n as f64 / f64::from(rate);
        return Some((size as f64 * 8.0 / seconds / 1000.0).round() as u32);
    }
    let (sum, count) = nanomp3::frames(head)
        .map(|f| u64::from(f.bitrate_kbps))
        .filter(|&b| b > 0)
        .fold((0u64, 0u64), |(s, c), b| (s + b, c + 1));
    (count > 0).then(|| ((sum + count / 2) / count) as u32)
}

fn mp3(
    reader: impl Read + Seek,
    size: u64,
    head: &[u8],
    stop: &dyn Fn() -> bool,
    max_s: f64,
    max_bytes: usize,
) -> Result<Raw, DecodeError> {
    let mut r = mp3_open(reader).map_err(|e| bad(Format::Mp3, e))?;
    let rate = r.sample_rate();
    let Some(ch) = r.channels() else {
        return Err(DecodeError {
            code: "no_audio",
            message: "the MP3 file holds no audio frames".to_owned(),
            hint: "check the file plays elsewhere".to_owned(),
        });
    };
    let channels = u16::from(ch.num());
    let kbps = mp3_kbps(&r, size, head);
    let budget = Budget::new(limit(channels, rate, max_s), max_bytes, channels, rate);
    let mut out = Vec::new();
    let mut buf = vec![0f32; POLL];
    let mut truncated = false;
    loop {
        if stop() {
            return Err(cancelled());
        }
        let n = r.read(&mut buf).map_err(|e| bad(Format::Mp3, e))?;
        if n == 0 {
            break;
        }
        if budget.take(&mut out, &buf[..n])? {
            truncated = true;
            break;
        }
    }
    Ok(Raw {
        interleaved: out,
        channels,
        rate,
        bits: None,
        codec: CodecHint::lossy(Codec::Mp3, kbps),
        truncated,
    })
}

/// Append the frames of `chunk` (interleaved, `ch` per frame, its first frame at file frame `at`) that fall in
/// `first..end`, within `budget` ([`Budget::put`]).
fn take_frames(
    chunk: &[f32],
    ch: usize,
    (at, first, end): (u64, u64, u64),
    out: &mut Vec<f32>,
    budget: &Budget,
) -> Result<(), DecodeError> {
    let len = (chunk.len() / ch) as u64;
    let from = first.max(at).min(at + len);
    let to = end.min(at + len).max(from);
    budget.put(
        out,
        &chunk[((from - at) as usize) * ch..((to - at) as usize) * ch],
    )
}

/// Where one Ogg page seek of [`vorbis_window`] landed.
enum Landed {
    /// The window's samples, and whether the stream went on past its end.
    Got(Vec<f32>, bool),
    /// After the window's first frame: seek further back.
    Late,
    /// Positions that cannot be trusted, or a stream that does not decode here.
    Lost,
}

/// How lewton's sample count stands against an Ogg Vorbis stream's granule positions. lewton returns a packet's
/// samples up to where the next window's overlap starts; the granule position counts to the window's centre. The two
/// differ only after a long block whose next block is short, by a quarter of the difference of the block sizes
/// (448 samples for blocks of 256 and 2048), and catch up on the short block. So after a packet that ends a page,
/// lewton's count from the stream's start is the page's granule position plus [`lead`]: whether the packet was a long
/// block (lewton returns `short` samples for every short block, more for a long one; 0 for the first packet after a
/// start or a seek, which only primes the overlap) and the next packet is a short one.
struct Blocks {
    /// The samples lewton returns for a short block: half its size.
    short: u64,
    /// lewton's lead after a long block followed by a short one.
    lead: u64,
}

impl Blocks {
    fn of(ident: &lewton::header::IdentHeader) -> Self {
        let (b0, b1) = (1u64 << ident.blocksize_0, 1u64 << ident.blocksize_1);
        Self {
            short: b0 / 2,
            lead: b1.saturating_sub(b0) / 4,
        }
    }

    /// lewton's count past the granule position after a packet of `n` samples that ends a page, the next packet
    /// returning `next`; `None` for the priming packet, whose block size its 0 samples do not tell.
    fn lead(&self, n: u64, next: u64) -> Option<u64> {
        let lead = if n != self.short && next == self.short {
            self.lead
        } else {
            0
        };
        (n > 0).then_some(lead)
    }
}

/// What a window read of an Ogg Vorbis stream relies on staying the same: its channels, rate and block sizes. A
/// chained stream may change them (lane IMP).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Ident(u8, u32, u8, u8);

impl Ident {
    fn of(h: &lewton::header::IdentHeader) -> Self {
        Ident(
            h.audio_channels,
            h.audio_sample_rate,
            h.blocksize_0,
            h.blocksize_1,
        )
    }
}

/// [`vorbis`]'s samples from the frame `start_s` rounds to, through `end_s` ([`decode_window`]).
fn vorbis_window(
    mut reader: impl Read + Seek,
    stop: &dyn Fn() -> bool,
    start_s: f64,
    end_s: f64,
    max_bytes: usize,
) -> Result<Option<(Raw, usize)>, DecodeError> {
    use lewton::inside_ogg::OggStreamReader;
    use lewton::samples::InterleavedSamples;
    vorbis_headers(&mut reader)?;
    let Ok(mut r) = OggStreamReader::new(reader) else {
        return Ok(None);
    };
    let channels = u16::from(r.ident_hdr.audio_channels);
    let rate = r.ident_hdr.audio_sample_rate;
    let nominal = r.ident_hdr.bitrate_nominal;
    let blocks = Blocks::of(&r.ident_hdr);
    let ch = usize::from(channels);
    if ch == 0 || r.ident_hdr.audio_channels > MAX_VORBIS_CHANNELS || !SAMPLE_RATES.contains(&rate)
    {
        return Ok(None);
    }
    let end = (end_s * f64::from(rate)) as u64;
    let first = frame_at(start_s, rate) as u64;
    if first >= end {
        return Ok(None);
    }
    let budget = Budget::new(
        ((end - first) as usize).saturating_mul(ch),
        max_bytes,
        channels,
        rate,
    );
    // Granule positions count what decodes from the stream's start only when the first page that ends a packet says
    // so: a stream cut from a longer one starts past 0, and a decode from the start (which trims nothing) would not
    // line up with them.
    let ident = Ident::of(&r.ident_hdr);
    let packet = |r: &mut OggStreamReader<_>| -> Result<Option<u64>, DecodeError> {
        if stop() {
            return Err(cancelled());
        }
        Ok(
            match r.read_dec_packet_generic::<InterleavedSamples<f32>>() {
                Ok(Some(p)) if Ident::of(&r.ident_hdr) == ident => {
                    Some((p.samples.len() / ch) as u64)
                }
                _ => None,
            },
        )
    };
    let mut decoded = 0u64;
    let head = loop {
        let Some(n) = packet(&mut r)? else {
            return Ok(None);
        };
        decoded += n;
        if let Some(g) = r.get_last_absgp() {
            let Some(next) = packet(&mut r)? else {
                return Ok(None);
            };
            if blocks.lead(n, next).map(|l| g + l) != Some(decoded) {
                return Ok(None);
            }
            break g;
        }
    };
    let mut preroll = u64::from(rate);
    for _ in 0..4 {
        let goal = first.saturating_sub(preroll);
        if goal <= head {
            return Ok(None);
        }
        let (out, truncated) = match vorbis_from(
            &mut r,
            (&blocks, ident),
            ch,
            (goal, first, end),
            &budget,
            stop,
        )? {
            Landed::Got(out, truncated) => (out, truncated),
            Landed::Late => {
                preroll *= 4;
                continue;
            }
            Landed::Lost => return Ok(None),
        };
        let kbps = u32::try_from(nominal)
            .ok()
            .filter(|&b| b > 0)
            .map(|b| (b + 500) / 1000);
        let raw = Raw {
            interleaved: out,
            channels,
            rate,
            bits: None,
            codec: CodecHint::lossy(Codec::Vorbis, kbps),
            truncated,
        };
        return Ok(Some((raw, first as usize)));
    }
    Ok(None)
}

/// One try of [`vorbis_window`]: an Ogg page seek to `goal`, then decode. The first packet only primes the overlap, as
/// at the stream's start. The first page end gives the position ([`Blocks`]: its granule position, plus lewton's lead
/// once the next packet tells it), and the samples decoded before it are placed back from there. Every later page end
/// must agree; and the packet that placed them must not be the stream's last (lewton cuts the last packet to the
/// granule position, so its length says nothing of its block).
fn vorbis_from<R: Read + Seek>(
    r: &mut lewton::inside_ogg::OggStreamReader<R>,
    (blocks, ident): (&Blocks, Ident),
    ch: usize,
    (goal, first, end): (u64, u64, u64),
    budget: &Budget,
    stop: &dyn Fn() -> bool,
) -> Result<Landed, DecodeError> {
    use lewton::samples::InterleavedSamples;
    if r.seek_absgp_pg(goal).is_err() {
        return Ok(Landed::Lost);
    }
    // What decodes before the first page end places it: held within the byte cap too (lane IMP), since a stream
    // whose pages never end a packet would grow it to the stream's end.
    let pending_budget = Budget {
        time: usize::MAX,
        ..*budget
    };
    let mut pending = Vec::new();
    // The position after the last packet, in lewton's count from the stream's start, once placed.
    let mut at: Option<u64> = None;
    // The last packet ended a page: its granule position and its samples, for the next packet to settle.
    let mut page_end: Option<(u64, u64)> = None;
    let mut placed_by_last = false;
    let mut cur = None;
    let mut out = Vec::new();
    loop {
        if !placed_by_last && at.is_some_and(|a| a >= end) {
            return Ok(Landed::Got(out, true));
        }
        if stop() {
            return Err(cancelled());
        }
        let p = match r.read_dec_packet_generic::<InterleavedSamples<f32>>() {
            Ok(Some(p)) => p.samples,
            Ok(None) => {
                return Ok(match at {
                    Some(a) if !placed_by_last => Landed::Got(out, a >= end),
                    _ => Landed::Lost,
                });
            }
            Err(_) => return Ok(Landed::Lost),
        };
        // A chained stream at another rate, channel count or block size: its positions are not this one's.
        if Ident::of(&r.ident_hdr) != ident {
            return Ok(Landed::Lost);
        }
        placed_by_last = false;
        let n = (p.len() / ch) as u64;
        if let Some((g, before)) = page_end.take() {
            let Some(lead) = blocks.lead(before, n) else {
                return Ok(Landed::Lost);
            };
            match at {
                None => {
                    let Some(start) = (g + lead).checked_sub((pending.len() / ch) as u64) else {
                        return Ok(Landed::Lost);
                    };
                    if start > first {
                        return Ok(Landed::Late);
                    }
                    take_frames(&pending, ch, (start, first, end), &mut out, budget)?;
                    pending = Vec::new();
                    at = Some(g + lead);
                    placed_by_last = true;
                }
                Some(a) if a != g + lead => return Ok(Landed::Lost),
                Some(_) => {}
            }
        }
        match at {
            Some(a) => {
                take_frames(&p, ch, (a, first, end), &mut out, budget)?;
                at = Some(a + n);
            }
            None => pending_budget.put(&mut pending, &p)?,
        }
        // lewton adds each packet's samples to its count, and sets it to the granule position at a page end.
        let now = r.get_last_absgp();
        if let Some(g) = now
            && cur.map(|c: u64| c + n) != Some(g)
        {
            page_end = Some((g, n));
        }
        cur = now;
    }
}

/// The window reads of an MP3 that start in its first 2 s decode from the stream's start ([`mp3_window`]).
pub const MP3_NO_SEEK_S: f64 = 2.0;

/// [`mp3`]'s samples from the frame `start_s` rounds to, through `end_s` ([`decode_window`]), by nanomp3's exact seek.
/// Its positions count from the first frame (after the encoder delay a LAME tag gives), as a decode from the start
/// does unless that decode cannot place a frame there (a stream cut from a longer one, whose first frames lean on a bit
/// reservoir it lacks): so a seek a few frames in is first checked against the decode from the start.
///
/// A window that starts in the first [`MP3_NO_SEEK_S`] seconds is decoded from the start instead, and its frames
/// taken (the samples [`mp3`] gives, by construction): nanomp3's first seek reads every frame of the stream to build
/// its index, which for a long file costs far more than decoding two seconds; a drop on a card reads windows at 0 and
/// 0.5 s (review 6, F2, lane FXD).
fn mp3_window(
    reader: impl Read + Seek,
    size: u64,
    head: &[u8],
    stop: &dyn Fn() -> bool,
    start_s: f64,
    end_s: f64,
    max_bytes: usize,
) -> Result<Option<(Raw, usize)>, DecodeError> {
    const PROBE: usize = 3000;
    const PROBE_LEN: usize = 2000;
    let Ok(mut r) = mp3_open(reader) else {
        return Ok(None);
    };
    let rate = r.sample_rate();
    let Some(chs) = r.channels() else {
        return Ok(None);
    };
    let channels = u16::from(chs.num());
    let ch = usize::from(channels);
    if ch == 0 || !SAMPLE_RATES.contains(&rate) {
        return Ok(None);
    }
    let end = (end_s * f64::from(rate)) as usize;
    let first = frame_at(start_s, rate);
    if first >= end {
        return Ok(None);
    }
    let read_n = |r: &mut nanomp3::Reader<_, f32>, want: usize| -> Option<Vec<f32>> {
        let mut out = vec![0f32; want];
        let mut got = 0;
        while got < want {
            match r.read(&mut out[got..]) {
                Ok(0) | Err(_) => return None,
                Ok(n) => got += n,
            }
        }
        Some(out)
    };
    // As `mp3` reads it, before a seek builds the frame index.
    let kbps = mp3_kbps(&r, size, head);
    let seek = first as f64 >= MP3_NO_SEEK_S * f64::from(rate);
    if seek {
        let Some(from_start) = read_n(&mut r, (PROBE + PROBE_LEN) * ch) else {
            return Ok(None);
        };
        if r.seek(PROBE as u64).is_err()
            || read_n(&mut r, PROBE_LEN * ch).as_deref() != Some(&from_start[PROBE * ch..])
        {
            return Ok(None);
        }
        if r.seek(first as u64).is_err() {
            return Ok(None);
        }
    }
    // The file frame of the next sample read.
    let mut at = if seek { first } else { 0 };
    let budget = Budget::new((end - first).saturating_mul(ch), max_bytes, channels, rate);
    let mut out = Vec::new();
    let mut buf = vec![0f32; POLL];
    let mut truncated = false;
    loop {
        if stop() {
            return Err(cancelled());
        }
        let Ok(n) = r.read(&mut buf) else {
            return Ok(None);
        };
        if n == 0 {
            break;
        }
        take_frames(
            &buf[..n],
            ch,
            (at as u64, first as u64, end as u64),
            &mut out,
            &budget,
        )?;
        at += n / ch;
        if at >= end {
            truncated = true;
            break;
        }
    }
    let raw = Raw {
        interleaved: out,
        channels,
        rate,
        bits: None,
        codec: CodecHint::lossy(Codec::Mp3, kbps),
        truncated,
    };
    Ok(Some((raw, first)))
}

/// Check what a decoder gave and decimate to the analysis's range.
fn finish(raw: Raw, format: Format) -> Result<Decoded, DecodeError> {
    if raw.channels == 0 || raw.interleaved.is_empty() {
        return Err(DecodeError {
            code: "no_audio",
            message: format!("the {} file holds no audio", format.name()),
            hint: "check the file plays elsewhere".to_owned(),
        });
    }
    let channels = usize::from(raw.channels);
    let whole = raw.interleaved.len() / channels * channels;
    let mut interleaved = raw.interleaved;
    interleaved.truncate(whole);
    let mut rate = raw.rate;
    let mut decimation = 1u32;
    while rate >= SAMPLE_RATES.end && rate.is_multiple_of(2) {
        interleaved = decimate2(&interleaved, channels);
        rate /= 2;
        decimation *= 2;
    }
    if !rate_taken(raw.rate) {
        return Err(rate_refused(raw.rate));
    }
    Ok(Decoded {
        interleaved,
        channels: raw.channels,
        sample_rate: rate,
        file_rate: raw.rate,
        format,
        bits: raw.bits,
        codec: raw.codec,
        truncated: raw.truncated,
        decimation,
        limit_s: MAX_DECODE_S,
    })
}

/// The half-band low-pass's odd taps, ±1, ±3, … ±31 (the even ones are 0, the centre is [`HALF_BAND_CENTRE`]): a
/// Kaiser-windowed (β 9) sinc of 63 taps, normalised to unit gain at DC (`scripts/halfband.py` in lane SK3's notes).
const HALF_BAND: [f64; 16] = [
    0.316_906_897_985_930_7,
    -0.101_961_488_818_660_64,
    0.056_971_316_252_498_114,
    -0.036_531_174_570_313_05,
    0.024_554_242_336_781_777,
    -0.016_680_226_481_742_062,
    0.011_228_384_473_108_13,
    -0.007_390_471_621_495_213,
    0.004_703_943_371_279_738,
    -0.002_863_517_431_348_899_6,
    0.001_645_846_551_686_075_8,
    -0.000_877_870_920_956_918_4,
    0.000_423_228_669_016_464_6,
    -0.000_175_972_117_976_898_9,
    5.675_717_154_619_472e-5,
    -9.389_310_007_412_442e-6,
];
const HALF_BAND_CENTRE: f64 = 0.499_998_988_921_308;

/// Decimate interleaved `x` (`channels` per frame) exactly 2:1: output frame `j` is the half-band filter centred on
/// input frame `2j`, zeros outside the file, summed in `f64` in a fixed order.
pub fn decimate2(x: &[f32], channels: usize) -> Vec<f32> {
    let frames = x.len() / channels;
    let out_frames = frames.div_ceil(2);
    let mut out = Vec::with_capacity(out_frames * channels);
    let at = |f: isize, c: usize| -> f64 {
        if f < 0 || f as usize >= frames {
            0.0
        } else {
            f64::from(x[f as usize * channels + c])
        }
    };
    for j in 0..out_frames {
        let centre = (2 * j) as isize;
        for c in 0..channels {
            let mut acc = HALF_BAND_CENTRE * at(centre, c);
            for (i, h) in HALF_BAND.iter().enumerate() {
                let k = (2 * i + 1) as isize;
                acc += h * (at(centre - k, c) + at(centre + k, c));
            }
            out.push(acc as f32);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- Reservations (the review of lane UIC's drop path): a header's claims never size a buffer ----

    /// A FLAC stream whose `STREAMINFO` claims 655,350 Hz, 8 channels, 16 bits and $2^{36}-1$ samples, and holds no
    /// frame.
    fn lying_flac() -> Vec<u8> {
        let mut b = b"fLaC\x80\x00\x00\x22".to_vec();
        b.extend_from_slice(&[0x10, 0, 0x10, 0, 0, 0, 0, 0, 0, 0]);
        b.extend_from_slice(&[0x9F, 0xFF, 0x6E, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
        b.extend_from_slice(&[0u8; 16]);
        b
    }

    /// A 16-bit mono WAV at 48 kHz whose data chunk claims 0xFFFFFFFF bytes and holds 100 samples.
    fn lying_wav() -> Vec<u8> {
        let mut b = b"RIFF".to_vec();
        b.extend_from_slice(&u32::MAX.to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&48_000u32.to_le_bytes());
        b.extend_from_slice(&96_000u32.to_le_bytes());
        b.extend_from_slice(&2u16.to_le_bytes());
        b.extend_from_slice(&16u16.to_le_bytes());
        b.extend_from_slice(b"data");
        b.extend_from_slice(&u32::MAX.to_le_bytes());
        for i in 0..100i16 {
            b.extend_from_slice(&(i * 100).to_le_bytes());
        }
        b
    }

    #[test]
    fn a_header_that_claims_too_much_reserves_at_most_a_mebisample() {
        // What the two lying headers would have reserved, through the helper both decoders use now.
        let flac_max = limit(8, 655_350, MAX_DECODE_S);
        assert!(flac_max > 300_000_000, "{flac_max}: about 1.3 GB of f32");
        let flac_claimed = ((1u64 << 36) - 1) as usize * 8;
        assert!(reserve(flac_max, flac_claimed).capacity() <= RESERVE);
        let wav_claimed = (u32::MAX / 2) as usize;
        assert!(reserve(limit(1, 48_000, MAX_DECODE_S), wav_claimed).capacity() <= RESERVE);
        // A huge decode cap (`enth phrase judge --offset 1e300`) saturates instead of overflowing.
        assert_eq!(limit(2, 48_000, 1e300), usize::MAX);
        assert_eq!(limit(2, 48_000, f64::INFINITY), usize::MAX);
        // A cap under the claim still sizes the buffer as before (valid files decode as they did).
        assert_eq!(reserve(1000, 5000).capacity(), 1000);
        // The FLAC returns: refused for its rate, before any sample is read.
        let e = flac(
            std::io::Cursor::new(lying_flac()),
            &|| false,
            MAX_DECODE_S,
            MAX_DECODE_BYTES,
        )
        .unwrap_err();
        assert_eq!(e.code, "sample_rate");
        assert_eq!(e.message, "the file is at 655350 Hz");
        // The WAV returns: its 100 samples, then the end of the file where the header promised more (the decoder's
        // error, as for any file cut short), with nothing like the claim reserved on the way.
        let e = wav(
            std::io::Cursor::new(lying_wav()),
            &|| false,
            MAX_DECODE_S,
            MAX_DECODE_BYTES,
        )
        .unwrap_err();
        assert_eq!(e.code, "bad_file");
        // Through the public reads, as a drop on a card reaches them: errors, no abort.
        let dir = std::env::temp_dir().join(format!("enth-import-reserve-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, bytes) in [("lying.flac", lying_flac()), ("lying.wav", lying_wav())] {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            assert!(decode_path(&path, &|| false).is_err(), "{name}");
            assert!(
                decode_path_up_to(&path, &|| false, 1e300).is_err(),
                "{name}"
            );
            assert!(
                matches!(decode_window(&path, &|| false, 0.0, 0.25), Ok(None)),
                "{name}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- The byte cap (lane IMP, FXD's open items): a read holds at most its cap, and is refused past it ----

    /// enth-plugin's decoder fixture `name`.
    fn fixture(name: &str) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../enth-plugin/tests/fixtures/create")
            .join(name)
    }

    #[test]
    fn the_default_cap_holds_what_the_reads_were_made_for_and_says_why_it_refuses() {
        let bytes = |seconds: f64, rate: f64, channels: f64| seconds * rate * channels * 4.0;
        let cap = MAX_DECODE_BYTES as f64;
        // 60 s (`decode_path`) up to 192 kHz on 8 channels or 768 kHz in stereo; 23 minutes of a 48 kHz stereo song, 11
        // at 96 kHz.
        assert!(bytes(MAX_DECODE_S, 192_000.0, 8.0) <= cap);
        assert!(bytes(MAX_DECODE_S, 768_000.0, 2.0) <= cap);
        assert!(bytes(23.0 * 60.0, 48_000.0, 2.0) <= cap);
        assert!(bytes(11.0 * 60.0, 96_000.0, 2.0) <= cap);
        assert!(bytes(12.0 * 60.0, 96_000.0, 2.0) > cap);
        // FXD's case: 60 s at 768 kHz on 8 channels is refused.
        assert!(bytes(MAX_DECODE_S, 768_000.0, 8.0) > cap);
        assert_eq!(size(64 << 20), "64 MiB");
        assert_eq!(size(4000), "4000 bytes");
        let b = Budget::new(usize::MAX, 64 << 20, u16::MAX, 48_000);
        let e = b.refused();
        assert_eq!(e.code, "bad_file");
        assert_eq!(
            e.message,
            "the file decodes to more than 64 MiB, the most this read holds: 65535 channels at 48000 Hz fill that in \
             0.005 s"
        );
        // A buffer is refused past the cap, and grows within it.
        let b = Budget::new(10, 4 * 6, 1, 48_000);
        let mut out = Vec::new();
        assert!(!b.take(&mut out, &[0.5; 4]).unwrap());
        assert_eq!(b.put(&mut out, &[0.25; 3]).unwrap_err().code, "bad_file");
        assert_eq!(out, [0.5; 4]);
        b.put(&mut out, &[0.25; 2]).unwrap();
        assert_eq!(out.len(), 6);
        assert!(out.capacity() <= 6, "{}", out.capacity());
        // The time cap cuts before the byte cap refuses.
        let b = Budget::new(5, 4 * 6, 1, 48_000);
        let mut out = Vec::new();
        assert!(b.take(&mut out, &[1.0; 8]).unwrap());
        assert_eq!(out.len(), 5);
    }

    /// The samples `decode_path` gives, and the same read holding just enough (the same samples) or one sample less
    /// (refused).
    fn holds_exactly_what_it_reads(path: &std::path::Path) {
        let d = decode_path(path, &|| false).unwrap();
        let n = d.interleaved.len() * d.decimation as usize;
        let exact = decode_path_capped(path, &|| false, MAX_DECODE_S, n * SAMPLE_BYTES).unwrap();
        assert_eq!(exact, d, "{}", path.display());
        let e =
            decode_path_capped(path, &|| false, MAX_DECODE_S, (n - 1) * SAMPLE_BYTES).unwrap_err();
        assert_eq!(e.code, "bad_file", "{}: {e:?}", path.display());
        assert!(
            e.message.contains("the most this read holds"),
            "{}: {e:?}",
            path.display()
        );
    }

    #[test]
    fn every_format_reads_as_before_within_its_cap_and_is_refused_past_it() {
        for name in ["tone.wav", "tone.flac", "tone.ogg", "tone.mp3"] {
            holds_exactly_what_it_reads(&fixture(name));
        }
        // AIFF, built here: 1,000 frames of 16-bit stereo at 8 kHz.
        let data = encode(&values(16, 2_000), 16, false);
        let file = form(
            false,
            &[
                chunk(b"COMM", &comm(None, 2, 1_000, 16, ext(8_000))),
                chunk(b"SSND", &ssnd(0, &data)),
            ],
        );
        let all = aiff(
            std::io::Cursor::new(file.clone()),
            &|| false,
            MAX_DECODE_S,
            2_000 * SAMPLE_BYTES,
        )
        .unwrap();
        assert_eq!(all.interleaved.len(), 2_000);
        let e = aiff(
            std::io::Cursor::new(file),
            &|| false,
            MAX_DECODE_S,
            1_999 * SAMPLE_BYTES,
        )
        .unwrap_err();
        assert_eq!(e.code, "bad_file");
        assert!(e.message.contains("2 channels at 8000 Hz"), "{e:?}");
        // A window holds its own samples only: within the cap it reads as before, past it it is "not here" and the
        // read from the start (with the same cap) says why.
        for name in ["tone.wav", "tone.flac", "tone.mp3"] {
            let path = fixture(name);
            let w = decode_window(&path, &|| false, 0.1, 0.35).unwrap().unwrap();
            let n = w.decoded.interleaved.len();
            let capped = decode_window_capped(&path, &|| false, 0.1, 0.35, n * SAMPLE_BYTES)
                .unwrap()
                .unwrap();
            assert_eq!(capped, w, "{name}");
            assert_eq!(
                decode_window_capped(&path, &|| false, 0.1, 0.35, (n - 1) * SAMPLE_BYTES),
                Ok(None),
                "{name}"
            );
        }
    }

    /// FXD's open item: a WAV (65,535 channels at most) or an AIFF (32,767) with a huge channel count was bounded only by
    /// the file's size, since the time cap is seconds times the rate times the channels. The byte cap bounds it like
    /// any other read, and the message names the channels.
    #[test]
    fn a_huge_channel_count_is_held_to_the_byte_cap() {
        let frames = 4usize;
        let channels = u16::MAX;
        let data = vec![0x80u8; frames * usize::from(channels)];
        let mut w = b"RIFF".to_vec();
        w.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        w.extend_from_slice(b"WAVEfmt ");
        w.extend_from_slice(&16u32.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes());
        w.extend_from_slice(&channels.to_le_bytes());
        w.extend_from_slice(&8_000u32.to_le_bytes());
        w.extend_from_slice(&(8_000 * u32::from(channels)).to_le_bytes());
        w.extend_from_slice(&channels.to_le_bytes());
        w.extend_from_slice(&8u16.to_le_bytes());
        w.extend_from_slice(b"data");
        w.extend_from_slice(&(data.len() as u32).to_le_bytes());
        w.extend_from_slice(&data);
        let all = frames * usize::from(channels) * SAMPLE_BYTES;
        let read = |w: &[u8], cap: usize| {
            wav(
                std::io::Cursor::new(w.to_vec()),
                &|| false,
                MAX_DECODE_S,
                cap,
            )
        };
        assert_eq!(
            read(&w, all).unwrap().interleaved.len(),
            frames * usize::from(channels)
        );
        let e = read(&w, all - SAMPLE_BYTES).unwrap_err();
        assert_eq!(e.code, "bad_file");
        assert!(e.message.contains("65535 channels at 8000 Hz"), "{e:?}");
        // AIFF: 32,767 channels of 8 bits.
        let channels = i16::MAX;
        let data = vec![0u8; frames * channels as usize];
        let file = form(
            false,
            &[
                chunk(b"COMM", &comm(None, channels, frames as u32, 8, ext(8_000))),
                chunk(b"SSND", &ssnd(0, &data)),
            ],
        );
        let all = frames * channels as usize * SAMPLE_BYTES;
        let read = |cap: usize| {
            aiff(
                std::io::Cursor::new(file.clone()),
                &|| false,
                MAX_DECODE_S,
                cap,
            )
        };
        assert_eq!(
            read(all).unwrap().interleaved.len(),
            frames * channels as usize
        );
        let e = read(all / 2).unwrap_err();
        assert_eq!(e.code, "bad_file");
        assert!(e.message.contains("32767 channels at 8000 Hz"), "{e:?}");
    }

    #[test]
    fn every_rate_the_analysis_takes_is_still_taken_and_the_rest_are_refused_early() {
        for rate in [
            8_000, 11_025, 22_050, 44_100, 48_000, 96_000, 176_400, 191_999, 192_000, 352_800,
            384_000, 768_000,
        ] {
            assert!(rate_taken(rate), "{rate}");
        }
        // Above MAX_FILE_RATE: halving would take each into the range (lane FXD, review 6 F3).
        for rate in [
            0,
            7_999,
            192_001,
            655_350,
            1_000_001,
            1_536_000,
            4_194_304_000,
            u32::MAX,
        ] {
            assert!(!rate_taken(rate), "{rate}");
        }
    }

    // ---- AIFF (lane `INTa`): files built in the test, so no binary fixture is committed ----

    /// The 80-bit extended number of a whole rate, as an AIFF writer stores it.
    fn ext(rate: u32) -> [u8; 10] {
        let lz = u64::from(rate).leading_zeros();
        let exp = (16_383 + 63 - lz) as u16;
        let mut b = [0u8; 10];
        b[..2].copy_from_slice(&exp.to_be_bytes());
        b[2..].copy_from_slice(&(u64::from(rate) << lz).to_be_bytes());
        b
    }

    /// A chunk: its id, its big-endian size, its body and a pad byte when the size is odd.
    #[allow(
        clippy::trivially_copy_pass_by_ref,
        reason = "the ids are byte-string literals, b\"COMM\""
    )]
    fn chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut c = id.to_vec();
        c.extend_from_slice(&(body.len() as u32).to_be_bytes());
        c.extend_from_slice(body);
        if body.len() % 2 == 1 {
            c.push(0);
        }
        c
    }

    /// A `COMM` body: AIFF when `kind` is `None`, else AIFF-C with that compression type and a name.
    fn comm(
        kind: Option<&[u8; 4]>,
        channels: i16,
        frames: u32,
        bits: i16,
        rate: [u8; 10],
    ) -> Vec<u8> {
        let mut b = channels.to_be_bytes().to_vec();
        b.extend_from_slice(&frames.to_be_bytes());
        b.extend_from_slice(&bits.to_be_bytes());
        b.extend_from_slice(&rate);
        if let Some(k) = kind {
            b.extend_from_slice(k);
            b.extend_from_slice(b"\x0bnot named\x00"); // a pascal string, padded to an even length
        }
        b
    }

    /// An `SSND` body: `offset` junk bytes before the samples.
    fn ssnd(offset: u32, data: &[u8]) -> Vec<u8> {
        let mut b = offset.to_be_bytes().to_vec();
        b.extend_from_slice(&0u32.to_be_bytes());
        b.extend(std::iter::repeat_n(0xAA, offset as usize));
        b.extend_from_slice(data);
        b
    }

    /// A `FORM` of `chunks` (`AIFC` when `aifc`).
    fn form(aifc: bool, chunks: &[Vec<u8>]) -> Vec<u8> {
        let body: Vec<u8> = chunks.concat();
        let mut f = b"FORM".to_vec();
        f.extend_from_slice(&(body.len() as u32 + 4).to_be_bytes());
        f.extend_from_slice(if aifc { b"AIFC" } else { b"AIFF" });
        f.extend_from_slice(&body);
        f
    }

    /// Right-justified test values of `bits` bits (a fixed sweep over the whole range, extremes included).
    fn values(bits: u32, n: usize) -> Vec<i32> {
        let lo = -(1i64 << (bits - 1));
        let span = 1i64 << bits;
        (0..n)
            .map(|i| match i {
                0 => lo as i32,
                1 => (lo + span - 1) as i32,
                2 => 0,
                _ => (lo + (i as i64 * 7_919 + 13) % span) as i32,
            })
            .collect()
    }

    /// `values` stored as AIFF does: left-justified in whole bytes, big-endian (or little-endian for `sowt`).
    fn encode(v: &[i32], bits: u32, little: bool) -> Vec<u8> {
        let bytes = bits.div_ceil(8) as usize;
        let mut out = Vec::new();
        for &x in v {
            let left =
                ((x as u32) << (8 * bytes as u32 - bits)) & (u32::MAX >> (32 - 8 * bytes as u32));
            let be = left.to_be_bytes();
            let mut s = be[4 - bytes..].to_vec();
            if little {
                s.reverse();
            }
            out.extend_from_slice(&s);
        }
        out
    }

    fn read(bytes: &[u8]) -> Result<Raw, DecodeError> {
        aiff(
            std::io::Cursor::new(bytes.to_vec()),
            &|| false,
            MAX_DECODE_S,
            MAX_DECODE_BYTES,
        )
    }

    #[test]
    fn the_80_bit_rate_reads_exactly() {
        assert_eq!(ext(44_100), [0x40, 0x0E, 0xAC, 0x44, 0, 0, 0, 0, 0, 0]);
        assert_eq!(ext(48_000), [0x40, 0x0E, 0xBB, 0x80, 0, 0, 0, 0, 0, 0]);
        for r in [
            1,
            8_000,
            11_025,
            22_050,
            44_100,
            48_000,
            88_200,
            96_000,
            176_400,
            192_000,
            384_000,
            u32::MAX,
        ] {
            assert_eq!(extended(ext(r)), Some(f64::from(r)), "{r}");
        }
        // The classic Macintosh rate, 22,254.545… Hz: read as an f64, rounded to the nearest hertz by the reader.
        let mac = [0x40, 0x0D, 0xAD, 0xDD, 0x17, 0x45, 0xD1, 0x45, 0x82, 0x6B];
        let v = extended(mac).unwrap();
        assert!((v - 22_254.545_454_54).abs() < 1e-6, "{v}");
        let c = aiff_comm(&comm(None, 1, 0, 16, mac), false).unwrap();
        assert_eq!(c.rate, 22_255);
        // Zero, negative, infinite and NaN rates are refused.
        assert_eq!(extended([0; 10]), None);
        let mut neg = ext(44_100);
        neg[0] |= 0x80;
        assert_eq!(extended(neg), None);
        assert_eq!(extended([0x7F, 0xFF, 0x80, 0, 0, 0, 0, 0, 0, 0]), None);
        assert_eq!(extended([0x7F, 0xFF, 0xC0, 0, 0, 0, 0, 0, 0, 0]), None);
        for bad_rate in [[0u8; 10], neg] {
            let e = read(&form(
                false,
                &[
                    chunk(b"COMM", &comm(None, 1, 1, 16, bad_rate)),
                    chunk(b"SSND", &ssnd(0, &[0, 0])),
                ],
            ))
            .unwrap_err();
            assert_eq!(e.code, "sample_rate");
            assert!(e.hint.contains("decimated exactly 2:1"), "{}", e.hint);
        }
    }

    #[test]
    fn integer_aiff_and_aiff_c_read_like_the_wav_reader_at_every_depth() {
        for bits in [8u32, 12, 16, 20, 24, 32] {
            let v = values(bits, 300);
            // What the WAV reader gives for the same right-justified values.
            let scale = 1.0 / f64::from(1u32 << (bits - 1));
            let want: Vec<f32> = v.iter().map(|&x| (f64::from(x) * scale) as f32).collect();
            for (kind, aifc, little) in [
                (None, false, false),
                (Some(b"NONE"), true, false),
                (Some(b"twos"), true, false),
                (Some(b"sowt"), true, true),
            ] {
                let file = form(
                    aifc,
                    &[
                        chunk(b"COMM", &comm(kind, 2, 150, bits as i16, ext(48_000))),
                        chunk(b"SSND", &ssnd(0, &encode(&v, bits, little))),
                    ],
                );
                let raw = read(&file).unwrap();
                assert_eq!(raw.interleaved, want, "{bits} bits, {kind:?}");
                assert_eq!(
                    (raw.channels, raw.rate, raw.bits, raw.truncated),
                    (2, 48_000, Some(bits as u16), false)
                );
                assert_eq!(raw.codec, CodecHint::lossless(Codec::Pcm));
            }
        }
    }

    #[test]
    fn float_aiff_c_reads_as_stored() {
        let v: Vec<f64> = (0..64).map(|i| f64::from(i) / 64.0 - 0.5).collect();
        let f32s: Vec<u8> = v.iter().flat_map(|&x| (x as f32).to_be_bytes()).collect();
        let f64s: Vec<u8> = v.iter().flat_map(|&x| x.to_be_bytes()).collect();
        for (kind, data, bits) in [
            (b"fl32", &f32s, 32),
            (b"FL32", &f32s, 32),
            (b"fl64", &f64s, 64),
            (b"FL64", &f64s, 64),
        ] {
            let file = form(
                true,
                &[
                    chunk(b"COMM", &comm(Some(kind), 1, 64, bits, ext(44_100))),
                    chunk(b"SSND", &ssnd(0, data)),
                ],
            );
            let raw = read(&file).unwrap();
            let want: Vec<f32> = v.iter().map(|&x| x as f32).collect();
            assert_eq!(raw.interleaved, want, "{kind:?}");
            assert_eq!(raw.bits, Some(bits as u16));
        }
    }

    #[test]
    fn chunks_in_any_order_with_padding_offsets_and_extras_are_read() {
        let v = values(16, 40);
        let data = encode(&v, 16, false);
        let want: Vec<f32> = v
            .iter()
            .map(|&x| (f64::from(x) / 32_768.0) as f32)
            .collect();
        let file = form(
            true,
            &[
                chunk(b"FVER", &0xA280_5140u32.to_be_bytes()),
                chunk(b"ANNO", b"odd length"), // 10: no pad
                chunk(b"NAME", b"odd"),        // 3: padded
                chunk(b"SSND", &ssnd(6, &data)),
                chunk(b"MARK", &[0, 0]),
                chunk(b"COMM", &comm(Some(b"NONE"), 1, 40, 16, ext(96_000))),
            ],
        );
        let raw = read(&file).unwrap();
        assert_eq!(raw.interleaved, want);
        assert_eq!(raw.rate, 96_000);
        assert_eq!(sniff(&file, Path::new("no-extension")), Some(Format::Aiff));
        assert_eq!(
            sniff(&form(false, &[]), Path::new("x.wav")),
            Some(Format::Aiff)
        );
    }

    #[test]
    fn a_short_file_keeps_its_whole_frames_and_an_unfilled_size_reads_to_the_end() {
        let v = values(24, 2 * 100);
        let data = encode(&v, 24, false);
        let comm_c = chunk(b"COMM", &comm(None, 2, 100, 24, ext(48_000)));
        // Cut inside frame 61's second sample: 61 whole frames remain.
        let mut cut = form(false, &[comm_c.clone(), chunk(b"SSND", &ssnd(0, &data))]);
        cut.truncate(cut.len() - ((100 - 61) * 6 - 4));
        let raw = read(&cut).unwrap();
        let d = finish(raw, Format::Aiff).unwrap();
        assert_eq!(d.frames(), 61);
        // An SSND whose size was never filled in (0): the frames COMM names, read to the end.
        let mut unfilled = form(false, &[comm_c, chunk(b"SSND", &ssnd(0, &data))]);
        let at = unfilled.windows(4).position(|w| w == b"SSND").unwrap() + 4;
        unfilled[at..at + 4].copy_from_slice(&0u32.to_be_bytes());
        assert_eq!(read(&unfilled).unwrap().interleaved.len(), 200);
        // COMM's frame count bounds what is read.
        let fewer = form(
            false,
            &[
                chunk(b"COMM", &comm(None, 2, 10, 24, ext(48_000))),
                chunk(b"SSND", &ssnd(0, &data)),
            ],
        );
        assert_eq!(read(&fewer).unwrap().interleaved.len(), 20);
    }

    #[test]
    fn aiff_at_192_khz_is_decimated_and_long_files_stop_at_the_decode_limit() {
        let frames = 192_000 / 4;
        let data = vec![0u8; frames * 2];
        let file = form(
            false,
            &[
                chunk(b"COMM", &comm(None, 1, frames as u32, 16, ext(192_000))),
                chunk(b"SSND", &ssnd(0, &data)),
            ],
        );
        let d = finish(read(&file).unwrap(), Format::Aiff).unwrap();
        assert_eq!(
            (d.sample_rate, d.file_rate, d.decimation, d.frames()),
            (96_000, 192_000, 2, frames / 2)
        );
        assert_eq!(d.describe(), "AIFF, 16-bit, 192000 Hz, mono");
        // 8 kHz mono, 61 s: only MAX_DECODE_S are read.
        let frames = 8_000 * 61;
        let data = vec![0u8; frames];
        let file = form(
            false,
            &[
                chunk(b"COMM", &comm(None, 1, frames as u32, 8, ext(8_000))),
                chunk(b"SSND", &ssnd(0, &data)),
            ],
        );
        let raw = read(&file).unwrap();
        assert!(raw.truncated);
        assert_eq!(raw.interleaved.len(), 8_000 * 60);
        // Lane AUD: a caller may read further (`decode_path_up_to`), or less.
        let all = aiff(
            std::io::Cursor::new(file.clone()),
            &|| false,
            90.0,
            MAX_DECODE_BYTES,
        )
        .unwrap();
        assert!(!all.truncated);
        assert_eq!(all.interleaved.len(), 8_000 * 61);
        let less = aiff(std::io::Cursor::new(file), &|| false, 2.5, MAX_DECODE_BYTES).unwrap();
        assert!(less.truncated);
        assert_eq!(less.interleaved.len(), 20_000);
    }

    #[test]
    fn compressed_or_damaged_aiff_is_refused_with_a_hint_and_a_stop_cancels() {
        let data = encode(&values(16, 8), 16, false);
        let with = |c: Vec<u8>, aifc: bool| {
            form(aifc, &[chunk(b"COMM", &c), chunk(b"SSND", &ssnd(0, &data))])
        };
        let e = read(&with(comm(Some(b"ulaw"), 1, 8, 16, ext(8_000)), true)).unwrap_err();
        assert_eq!(e.code, "unknown_format");
        assert!(e.message.contains("'ulaw'"), "{}", e.message);
        assert!(e.hint.contains("uncompressed AIFF"), "{}", e.hint);
        for bits in [0, 33, -16] {
            assert_eq!(
                read(&with(comm(None, 1, 8, bits, ext(8_000)), false))
                    .unwrap_err()
                    .code,
                "bad_file",
                "{bits}"
            );
        }
        assert_eq!(
            read(&with(comm(None, -1, 8, 16, ext(8_000)), false))
                .unwrap_err()
                .code,
            "bad_file"
        );
        // An AIFF-C COMM without its compression type is too short.
        assert_eq!(
            read(&with(comm(None, 1, 8, 16, ext(8_000)), true))
                .unwrap_err()
                .code,
            "bad_file"
        );
        assert_eq!(
            read(&form(false, &[chunk(b"SSND", &ssnd(0, &data))]))
                .unwrap_err()
                .code,
            "bad_file"
        );
        assert_eq!(
            read(&form(
                false,
                &[chunk(b"COMM", &comm(None, 1, 8, 16, ext(8_000)))]
            ))
            .unwrap_err()
            .code,
            "bad_file"
        );
        // No frames and no SSND: no audio.
        let empty = read(&form(
            false,
            &[chunk(b"COMM", &comm(None, 1, 0, 16, ext(8_000)))],
        ))
        .unwrap();
        assert_eq!(finish(empty, Format::Aiff).unwrap_err().code, "no_audio");
        // Zero channels: no audio.
        let none = read(&with(comm(None, 0, 8, 16, ext(8_000)), false)).unwrap();
        assert_eq!(finish(none, Format::Aiff).unwrap_err().code, "no_audio");
        assert_eq!(read(b"FORM\0\0").unwrap_err().code, "bad_file");
        let e = aiff(
            std::io::Cursor::new(with(comm(None, 1, 8, 16, ext(8_000)), false)),
            &|| true,
            MAX_DECODE_S,
            MAX_DECODE_BYTES,
        )
        .unwrap_err();
        assert_eq!(e.code, "cancelled");
    }

    #[test]
    fn the_half_band_has_unit_gain_at_dc() {
        let sum = HALF_BAND_CENTRE + 2.0 * HALF_BAND.iter().sum::<f64>();
        assert!((sum - 1.0).abs() < 1e-12, "{sum}");
        let dc = vec![0.25f32; 2 * 400];
        let y = decimate2(&dc, 2);
        assert_eq!(y.len(), 400);
        // Away from the ends the gain is one.
        for v in &y[40..360] {
            assert!((v - 0.25).abs() < 1e-6, "{v}");
        }
    }

    #[test]
    #[allow(
        clippy::disallowed_methods,
        reason = "a test tone: its bits do not matter, only its level after the filter"
    )]
    fn decimation_keeps_the_audio_band_and_removes_what_would_alias() {
        let sr = 192_000.0;
        let tone = |f: f64| -> Vec<f32> {
            (0..19_200)
                .map(|i| (2.0 * std::f64::consts::PI * f * f64::from(i) / sr).sin() as f32 * 0.5)
                .collect()
        };
        let rms = |y: &[f32]| -> f64 {
            let mid = &y[200..y.len() - 200];
            (mid.iter()
                .map(|v| f64::from(*v) * f64::from(*v))
                .sum::<f64>()
                / mid.len() as f64)
                .sqrt()
        };
        let pass = rms(&decimate2(&tone(10_000.0), 1));
        assert!(
            (pass - 0.5 / 2f64.sqrt()).abs() < 1e-3,
            "10 kHz kept: {pass}"
        );
        let stop = rms(&decimate2(&tone(80_000.0), 1));
        assert!(
            stop < 1e-4,
            "80 kHz (it would alias to 16 kHz) removed: {stop}"
        );
    }

    // ---- Ogg Vorbis (review 6, F3): what the identification header claims is checked before a packet decodes ----

    /// The CRC of an Ogg page (polynomial 0x04C11DB7, no reflection, initial value 0), its CRC field read as zeros.
    fn ogg_crc(page: &[u8]) -> u32 {
        let mut crc = 0u32;
        for (i, &b) in page.iter().enumerate() {
            let b = if (22..26).contains(&i) { 0 } else { b };
            crc ^= u32::from(b) << 24;
            for _ in 0..8 {
                crc = if crc & 0x8000_0000 == 0 {
                    crc << 1
                } else {
                    (crc << 1) ^ 0x04C1_1DB7
                };
            }
        }
        crc
    }

    /// enth-plugin's fixture `tone.ogg` (mono, 48 kHz, three pages; `tests_create.rs` says how it was made) with its
    /// identification header claiming `rate` and `channels`, the first page's CRC made again.
    fn ogg_claiming(rate: u32, channels: u8) -> Vec<u8> {
        let mut b = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../enth-plugin/tests/fixtures/create/tone.ogg"
        ))
        .unwrap();
        // The first page: a 27-byte header, one lacing value, the 30-byte identification packet.
        assert_eq!((&b[..4], b[26], b[27]), (&b"OggS"[..], 1, 30));
        assert_eq!(&b[28..35], b"\x01vorbis");
        assert_eq!(
            ogg_crc(&b[..58]).to_le_bytes(),
            b[22..26],
            "the CRC is made as Ogg makes it"
        );
        b[28 + 11] = channels;
        b[28 + 12..28 + 16].copy_from_slice(&rate.to_le_bytes());
        let crc = ogg_crc(&b[..58]);
        b[22..26].copy_from_slice(&crc.to_le_bytes());
        b
    }

    #[test]
    fn f3_an_ogg_vorbis_rate_the_analysis_cannot_take_is_refused_before_a_packet_decodes() {
        // The honest file decodes, and polls `stop` once a packet.
        let calls = std::cell::Cell::new(0usize);
        let count = || {
            calls.set(calls.get() + 1);
            false
        };
        let raw = vorbis(
            std::io::Cursor::new(ogg_claiming(48_000, 1)),
            &count,
            MAX_DECODE_S,
            MAX_DECODE_BYTES,
        )
        .unwrap();
        assert_eq!((raw.rate, raw.channels), (48_000, 1));
        assert!(calls.get() > 10, "{} packets", calls.get());
        // A rate no file has (odd, or above every rate a file is made at: 8 kHz doubled 19 times halves down to one
        // the analysis takes, so halving alone is no bound) is refused as the WAV and FLAC readers refuse it, before
        // a packet is decoded: the claimed rate sizes the decode's cap, and a lie would lift it.
        for rate in [u32::MAX, 4_194_304_000, 1_536_000, 192_001, 7_999] {
            calls.set(0);
            let e = vorbis(
                std::io::Cursor::new(ogg_claiming(rate, 1)),
                &count,
                MAX_DECODE_S,
                MAX_DECODE_BYTES,
            )
            .unwrap_err();
            assert_eq!(e.code, "sample_rate", "{rate}");
            assert_eq!(e.message, format!("the file is at {rate} Hz"));
            assert_eq!(calls.get(), 0, "{rate}: no packet decoded");
        }
        // More channels than the Vorbis I specification orders: refused before a packet decodes too (the mono
        // fixture's setup header reads the same with any channel count, so only the identification header lies).
        calls.set(0);
        let e = vorbis(
            std::io::Cursor::new(ogg_claiming(48_000, 9)),
            &count,
            MAX_DECODE_S,
            MAX_DECODE_BYTES,
        )
        .unwrap_err();
        assert_eq!(e.code, "bad_file");
        assert_eq!(
            e.message,
            "the Ogg Vorbis file has 9 channels; at most 8 are read"
        );
        assert_eq!(calls.get(), 0, "no packet decoded");
        // The window read leaves both to it.
        let dir = std::env::temp_dir().join(format!("enth-import-f3-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, bytes) in [
            ("fast.ogg", ogg_claiming(4_194_304_000, 1)),
            ("wide.ogg", ogg_claiming(48_000, 9)),
        ] {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            assert!(
                matches!(decode_window(&path, &|| false, 0.1, 0.35), Ok(None)),
                "{name}"
            );
            assert!(decode_path(&path, &|| false).is_err(), "{name}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- MP3 (review 6, F2): no scan of the whole stream before `stop` is polled ----

    /// enth-plugin's fixture `tone.mp3` (MPEG-1 Layer III, 48 kHz, mono, 128 kbps: frames of 384 bytes) without its
    /// `ID3v2` tag and its first frame, the Info frame LAME writes: the audio frames of a stream with no VBR tag, whose
    /// length `nanomp3` finds by reading every frame when it opens the stream.
    fn tagless_mp3_frames() -> Vec<u8> {
        let b = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../enth-plugin/tests/fixtures/create/tone.mp3"
        ))
        .unwrap();
        assert_eq!(&b[..3], b"ID3");
        let tag = 10
            + b[6..10]
                .iter()
                .fold(0usize, |n, &x| (n << 7) | usize::from(x));
        assert_eq!(
            &b[tag..tag + 3],
            &[0xFF, 0xFB, 0x94],
            "MPEG-1 Layer III, 128 kbps, 48 kHz"
        );
        assert!(b[tag + 4..tag + 384].windows(4).any(|w| w == b"Info"));
        let frames = b[tag + 384..].to_vec();
        assert_eq!(frames.len() % 384, 0);
        frames
    }

    /// A stream of `len` bytes that repeats `unit`, counting the bytes read from it.
    struct Endless<'a> {
        unit: Vec<u8>,
        len: u64,
        at: u64,
        read: &'a std::cell::Cell<u64>,
    }

    impl Read for Endless<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let u = self.unit.len() as u64;
            let n = (buf.len() as u64)
                .min(self.len - self.at.min(self.len))
                .min(u - self.at % u);
            let from = (self.at % u) as usize;
            buf[..n as usize].copy_from_slice(&self.unit[from..from + n as usize]);
            self.at += n;
            self.read.set(self.read.get() + n);
            Ok(n as usize)
        }
    }

    impl Seek for Endless<'_> {
        fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
            self.at = match pos {
                SeekFrom::Start(n) => n,
                SeekFrom::End(d) => self.len.saturating_add_signed(d),
                SeekFrom::Current(d) => self.at.saturating_add_signed(d),
            };
            Ok(self.at)
        }
    }

    #[test]
    fn f2_an_mp3_without_a_vbr_tag_is_not_read_to_its_end_before_stop_is_polled() {
        let unit = tagless_mp3_frames();
        let read = std::cell::Cell::new(0u64);
        let endless = |len: u64| Endless {
            unit: unit.clone(),
            len,
            at: 0,
            read: &read,
        };
        // The stream decodes, to the samples a reader that scans it first gives; its bitrate comes from its frames.
        let short = unit.len() as u64 * 4;
        let raw = mp3(
            endless(short),
            short,
            &unit,
            &|| false,
            1.0,
            MAX_DECODE_BYTES,
        )
        .unwrap();
        assert_eq!(
            (raw.rate, raw.channels, raw.interleaved.len()),
            (48_000, 1, 48_000)
        );
        assert_eq!(raw.codec, CodecHint::lossy(Codec::Mp3, Some(128)));
        let mut scanned = nanomp3::Reader::<_, f32>::new(endless(short)).unwrap();
        assert!(!scanned.has_vbr_tag());
        let mut whole = vec![0f32; 48_000];
        let mut got = 0;
        while got < whole.len() {
            got += scanned.read(&mut whole[got..]).unwrap();
        }
        assert_eq!(raw.interleaved, whole);
        // 64 MiB of it, cancelled before it starts: a drop's read stops before more than a mebibyte is read.
        let len = 64 << 20;
        read.set(0);
        let e = mp3(
            endless(len),
            len,
            &[],
            &|| true,
            MAX_DECODE_S,
            MAX_DECODE_BYTES,
        )
        .unwrap_err();
        assert_eq!(e.code, "cancelled");
        assert!(
            read.get() <= 1 << 20,
            "{} bytes read before the stop was seen",
            read.get()
        );
        // The window reads of a drop (at 0 and 0.5 s) too.
        for start_s in [0.0, 0.5] {
            read.set(0);
            let got = mp3_window(
                endless(len),
                len,
                &[],
                &|| true,
                start_s,
                start_s + 0.25,
                MAX_DECODE_BYTES,
            );
            assert!(
                got.as_ref().is_err_and(|e| e.code == "cancelled"),
                "{got:?}"
            );
            assert!(
                read.get() <= 1 << 20,
                "@{start_s}: {} bytes read before the stop was seen",
                read.get()
            );
        }
        // Not cancelled, they read no more than they decode, and give the samples of the read from the start.
        let from_start = mp3(endless(len), len, &[], &|| false, 4.0, MAX_DECODE_BYTES).unwrap();
        for (start_s, seeks) in [(0.0, false), (0.5, false), (3.0, true)] {
            read.set(0);
            let (w, first) = mp3_window(
                endless(len),
                len,
                &[],
                &|| false,
                start_s,
                start_s + 0.25,
                MAX_DECODE_BYTES,
            )
            .unwrap()
            .expect("a window");
            assert_eq!(first, (start_s * 48_000.0) as usize);
            assert_eq!(
                w.interleaved,
                from_start.interleaved[first..first + 12_000],
                "@{start_s}"
            );
            // A seek reads every frame of the stream for its index first: the late window only.
            assert_eq!(
                read.get() > 8 << 20,
                seeks,
                "@{start_s}: {} bytes read",
                read.get()
            );
        }
        // That index's reading ends at a stop too (a file's reads poll it: `Halting`).
        read.set(0);
        let stop = || read.get() > 4 << 20;
        let halting = Halting {
            inner: endless(len),
            stop: &stop,
        };
        let got = mp3_window(halting, len, &[], &stop, 3.0, 3.25, MAX_DECODE_BYTES);
        assert!(matches!(got, Ok(None)), "{got:?}: the seek failed");
        assert!(read.get() <= 5 << 20, "{} bytes read", read.get());
    }

    /// A file that never ends and holds no frame (`/dev/zero` named `.mp3`): the reader looks for a first frame for as
    /// long as it reads. A stop that comes meanwhile ends the decode.
    #[cfg(unix)]
    #[test]
    fn f2_a_stop_ends_the_read_of_a_file_that_never_ends() {
        use std::time::{Duration, Instant};
        let dir = std::env::temp_dir().join(format!("enth-import-f2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let zero = dir.join("zero.mp3");
        std::os::unix::fs::symlink("/dev/zero", &zero).unwrap();
        let path = zero.clone();
        let reading = std::thread::spawn(move || {
            let start = Instant::now();
            decode_path(&path, &|| start.elapsed() > Duration::from_millis(50))
        });
        let start = Instant::now();
        while !reading.is_finished() && start.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            reading.is_finished(),
            "decode_path read /dev/zero for 20 s and never saw the stop that came after 50 ms"
        );
        assert_eq!(reading.join().unwrap().unwrap_err().code, "cancelled");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
