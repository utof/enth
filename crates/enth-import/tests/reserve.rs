//! The decoders never size a buffer from what a header claims (review of lane UIC's drop path, 2026-12-15; lane TST,
//! F3 of the 2026-12-15 test review). The unit test beside `reserve()` checks the helper on numbers, and its two lying
//! files never reached the decoders' reservation: its FLAC is refused for its rate first, and its WAV's old reservation
//! (11.5 MB) succeeds anyway. Here both lie at rates the decoders accept, go through `decode_path` (so through `wav()`
//! and `flac()` themselves), and a counting allocator records the largest single allocation the decode makes on this
//! thread. With `Vec::with_capacity(max.min(claimed))` back at either call site, the WAV asks for 11.5 MB and the FLAC
//! for 737 MB at the 60 s cap, and this test fails; at `enth phrase judge --offset 1e300`'s uncapped decode, the old
//! FLAC reservation (2.2 TB) aborts the process.
#![allow(
    unsafe_code,
    reason = "a counting global allocator: it only measures, and passes every call to the system allocator"
)]
#![allow(
    clippy::disallowed_methods,
    reason = "the test writes the files it decodes, as a drop on a card hands the decoder a path, and decodes some in a child process it starts"
)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::path::PathBuf;

use enth_import::decode::{MAX_DECODE_S, decode_path, decode_path_up_to};

/// Records the largest single allocation (or reallocation) made on a thread that asked to be measured.
struct Counting;

thread_local! {
    static MEASURING: Cell<bool> = const { Cell::new(false) };
    static LARGEST: Cell<usize> = const { Cell::new(0) };
    static TOTAL: Cell<usize> = const { Cell::new(0) };
}

fn note(size: usize) {
    // `try_with`: a thread being torn down has no locals any more, and nothing to measure.
    let measuring = MEASURING.try_with(Cell::get).unwrap_or(false);
    if measuring {
        let _ = LARGEST.try_with(|l| l.set(l.get().max(size)));
        let _ = TOTAL.try_with(|t| t.set(t.get().saturating_add(size)));
    }
}

// SAFETY: every call goes to `System` unchanged; the only addition is bookkeeping in const-initialised thread-locals,
// which neither allocates nor unwinds.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        // SAFETY: the caller's contract is passed on as it is.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        // SAFETY: as above.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: as above.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note(new_size);
        // SAFETY: as above.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The largest single allocation `f` makes on this thread.
fn largest_allocation(f: impl FnOnce()) -> usize {
    LARGEST.with(|l| l.set(0));
    MEASURING.with(|m| m.set(true));
    f();
    MEASURING.with(|m| m.set(false));
    LARGEST.with(Cell::get)
}

/// `RESERVE` in `src/decode.rs`: the most samples a decoder reserves before it has read any, as bytes of `f32`.
const RESERVE_BYTES: usize = (1 << 20) * 4;

fn file(name: &str, bytes: &[u8]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("enth-import-reserve-it-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// A FLAC whose `STREAMINFO` claims 384,000 Hz (a rate the decoder takes: halved twice, exactly, it is 96 kHz),
/// 8 channels, 16 bits and $2^{36}-1$ samples, and that holds no frame.
fn lying_flac_at_a_taken_rate() -> Vec<u8> {
    let mut b = b"fLaC\x80\x00\x00\x22".to_vec();
    // Block sizes 4096 and 4096, frame sizes unknown.
    b.extend_from_slice(&[0x10, 0, 0x10, 0, 0, 0, 0, 0, 0, 0]);
    // 384000 = 0x5DC00 in 20 bits, channels - 1 = 7, bits - 1 = 15, then 36 bits of ones.
    b.extend_from_slice(&[0x5D, 0xC0, 0x0E, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
    b.extend_from_slice(&[0u8; 16]);
    b
}

/// A 16-bit mono WAV at 48 kHz whose data chunk says it has `claimed_bytes` and holds `samples` samples.
fn wav(claimed_bytes: u32, samples: usize) -> Vec<u8> {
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
    b.extend_from_slice(&claimed_bytes.to_le_bytes());
    for i in 0..samples {
        b.extend_from_slice(&((i % 200) as i16 * 100).to_le_bytes());
    }
    b
}

#[test]
fn a_lying_wav_header_at_a_taken_rate_reserves_no_more_than_a_mebisample() {
    // 0xFFFFFFFE bytes (2^31 - 1 samples) claimed, 100 samples held: the read ends in an error at the short data,
    // after the reservation. (An odd length such as the unit test's 0xFFFFFFFF is refused by hound's header check, "data
    // chunk length is not a multiple of sample size", before any reservation, so it proves nothing about one.)
    let path = file("lying.wav", &wav(u32::MAX - 1, 100));
    let mut result = None;
    let largest = largest_allocation(|| result = Some(decode_path(&path, &|| false)));
    let error = result.unwrap().unwrap_err();
    assert_eq!(error.code, "bad_file");
    assert!(
        error.message.contains("Failed to read enough bytes"),
        "{error:?}: the header must pass and the samples run out, or the reservation is never reached"
    );
    assert!(
        largest <= RESERVE_BYTES,
        "the WAV decoder allocated {largest} bytes at once for a header that claims 2^31 samples and holds 100: \
         it sized its buffer from the header (wav(): reserve(max, r.len()), not Vec::with_capacity(max.min(claimed)))"
    );
}

#[test]
fn a_lying_flac_streaminfo_at_a_taken_rate_reserves_no_more_than_a_mebisample() {
    let path = file("lying.flac", &lying_flac_at_a_taken_rate());
    for (cap, what) in [
        (MAX_DECODE_S, "the 60 s cap"),
        (1e300, "no cap (phrase judge --offset 1e300)"),
    ] {
        let mut result = None;
        let largest =
            largest_allocation(|| result = Some(decode_path_up_to(&path, &|| false, cap)));
        // It holds no frame: no audio, whatever the header says.
        assert!(result.unwrap().is_err(), "{what}");
        assert!(
            largest <= RESERVE_BYTES,
            "with {what}, the FLAC decoder allocated {largest} bytes at once for a STREAMINFO that claims 8 x (2^36 - 1) \
             samples and holds none: it sized its buffer from the header (flac(): reserve(max, claimed), not \
             Vec::with_capacity(max.min(claimed)))"
        );
    }
}

/// The measurement sees the decoder's own buffer: an honest WAV of 1.5 M samples grows its buffer past the reservation
/// as it reads (so the two tests above cannot pass because nothing was counted).
#[test]
fn an_honest_long_file_grows_its_buffer_past_the_reservation() {
    let samples = 1_500_000;
    let path = file("honest.wav", &wav((samples * 2) as u32, samples));
    let mut result = None;
    let largest = largest_allocation(|| result = Some(decode_path(&path, &|| false)));
    let decoded = result.unwrap().unwrap();
    assert!(!decoded.truncated);
    assert!(
        largest >= samples * 4,
        "{largest} bytes: the decoder's buffer for 1.5 M samples was not seen"
    );
}

// ---- Review 6, F3: an Ogg Vorbis header's rate never lifts the decode's cap ----

/// The bytes `f` allocates on this thread, all its allocations and reallocations summed.
fn allocated(f: impl FnOnce()) -> usize {
    TOTAL.with(|t| t.set(0));
    let _ = largest_allocation(f);
    TOTAL.with(Cell::get)
}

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

/// enth-plugin's fixture `tone.ogg` (mono, 48 kHz, 0.6 s) with its identification header claiming `rate`, the first
/// page's CRC made again.
fn ogg_claiming(rate: u32) -> Vec<u8> {
    let mut b = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../enth-plugin/tests/fixtures/create/tone.ogg"
    ))
    .unwrap();
    // The first page: a 27-byte header, one lacing value, the 30-byte identification packet.
    assert_eq!((&b[..4], b[26], b[27]), (&b"OggS"[..], 1, 30));
    assert_eq!(ogg_crc(&b[..58]).to_le_bytes(), b[22..26]);
    b[28 + 12..28 + 16].copy_from_slice(&rate.to_le_bytes());
    let crc = ogg_crc(&b[..58]);
    b[22..26].copy_from_slice(&crc.to_le_bytes());
    b
}

#[test]
fn an_ogg_vorbis_header_that_claims_a_rate_no_file_has_does_not_lift_the_decode_cap() {
    // The file's real 48 kHz, read up to 0.05 s of its 0.6 s.
    const CAP_S: f64 = 0.05;
    let honest = file("honest.ogg", &ogg_claiming(48_000));
    let mut result = None;
    let capped = allocated(|| result = Some(decode_path_up_to(&honest, &|| false, CAP_S)));
    let d = result.unwrap().unwrap();
    assert!(d.truncated);
    assert_eq!(d.frames(), 2_400, "the cap: 0.05 s at 48 kHz");
    // A rate no file has: odd, or 8 kHz doubled 19 times (halving takes it down to a rate the analysis takes, so
    // halving alone bounds nothing). Refused before any packet decodes, so the decode allocates less than the honest
    // file's capped one. Before lane FXD it decoded the whole stream (the cap is the claimed rate times 0.05 s), and a
    // stream whose packets expand to more than the machine holds aborted the process (the host, in the plugin).
    for rate in [u32::MAX, 4_194_304_000] {
        let lying = file(&format!("lying-{rate}.ogg"), &ogg_claiming(rate));
        let mut result = None;
        let total = allocated(|| result = Some(decode_path_up_to(&lying, &|| false, CAP_S)));
        let e = result.unwrap().unwrap_err();
        assert_eq!(e.code, "sample_rate", "{rate}");
        assert!(
            total < capped,
            "a header claiming {rate} Hz made the decode allocate {total} bytes, more than the honest file's capped \
             decode ({capped}): the claimed rate lifted the cap"
        );
    }
}

// ---- Lane IMP (FXD's open items): what one decode may hold, in bytes, whatever its header claims ----

/// The most bytes of samples one of the editor's reads holds: 64 MiB.
const DROP_CAP: usize = enth_import::DROP_MAX_BYTES;

/// A stop that comes once this thread made an allocation over `cap`: a decode with no cap of its own is cut there
/// (as `cancelled`), so the test fails at once instead of filling the machine.
fn past(cap: usize) -> impl Fn() -> bool {
    move || LARGEST.with(Cell::get) > cap
}

/// FLAC's frame-header CRC-8 (polynomial x^8 + x^2 + x + 1).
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

/// FLAC's frame CRC-16 (polynomial x^16 + x^15 + x^2 + 1, initial value 0).
fn crc16(bytes: &[u8]) -> u16 {
    let mut crc = 0u16;
    for &b in bytes {
        crc ^= u16::from(b) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 == 0 {
                crc << 1
            } else {
                (crc << 1) ^ 0x8005
            };
        }
    }
    crc
}

/// A FLAC of `blocks` frames of 4096 samples on 8 channels at `rate` (from `STREAMINFO`), 16-bit, every subframe
/// CONSTANT: 33 bytes a frame, so a few dozen kilobytes decode to hundreds of megabytes of samples (FXD's open item:
/// 60 s at 768 kHz on 8 channels is about 1.47 GB).
fn constant_flac(rate: u32, blocks: u32) -> Vec<u8> {
    let mut b = b"fLaC\x80\x00\x00\x22".to_vec();
    b.extend_from_slice(&[0x10, 0x00, 0x10, 0x00, 0, 0, 0, 0, 0, 0]);
    let total = u64::from(blocks) * 4096;
    let packed = (u64::from(rate) << 44) | (7 << 41) | (15 << 36) | total;
    b.extend_from_slice(&packed.to_be_bytes());
    b.extend_from_slice(&[0u8; 16]);
    for n in 0..blocks {
        // Sync, fixed block size; 4096 samples, the rate from STREAMINFO; 8 independent channels, 16 bits.
        let mut f = vec![0xFF, 0xF8, 0xC0, 0x78];
        if n < 0x80 {
            f.push(n as u8);
        } else {
            assert!(n < 0x800);
            f.extend_from_slice(&[0xC0 | (n >> 6) as u8, 0x80 | (n & 0x3F) as u8]);
        }
        f.push(crc8(&f));
        for _ in 0..8 {
            f.extend_from_slice(&[0x00, 0x10, 0x00]); // CONSTANT, no wasted bits, the value 4096
        }
        let crc = crc16(&f);
        f.extend_from_slice(&crc.to_be_bytes());
        b.extend_from_slice(&f);
    }
    b
}

/// A drop on an `attack` card reads a file as an asset: at most 16.4 s of it at any rate (an asset's 131,072 frames at
/// 8 kHz, and one more), which for 8 channels at 384 kHz is 201 MB of samples. A FLAC of 53 KB holds that much. The
/// read is refused once it holds the drop cap, before it allocates more.
#[test]
fn a_tiny_flac_dropped_on_a_card_holds_no_more_than_the_drop_cap() {
    let path = file("constant-384k-8ch.flac", &constant_flac(384_000, 1600));
    assert!(std::fs::metadata(&path).unwrap().len() < 60_000);
    let job = enth_import::Job::Asset { path };
    let stop = past(DROP_CAP);
    let mut result = None;
    let largest = largest_allocation(|| result = Some(enth_import::run(&job, &stop)));
    let e = result.unwrap().unwrap_err();
    assert_eq!(
        e.code, "bad_file",
        "{e:?}: the read was not refused at the drop cap (it allocated {largest} bytes at once, and `cancelled` means \
         the test's own stop cut it past {DROP_CAP})"
    );
    assert!(e.message.contains("64 MiB"), "{e:?}");
    assert!(largest <= DROP_CAP, "{largest} bytes at once");
}
/// A 8-bit PCM WAV at 48 kHz with 65,535 channels (hound's most: a frame is the whole 16-bit block align) whose data
/// chunk holds `frames` frames, written sparse: nothing but the header is on the disk.
#[cfg(unix)]
fn wide_wav(name: &str, frames: u32) -> PathBuf {
    let channels = u16::MAX;
    let data = u32::from(channels) * frames;
    let mut b = b"RIFF".to_vec();
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&channels.to_le_bytes());
    b.extend_from_slice(&48_000u32.to_le_bytes());
    b.extend_from_slice(&(48_000 * u32::from(channels)).to_le_bytes());
    b.extend_from_slice(&channels.to_le_bytes());
    b.extend_from_slice(&8u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    let path = file(name, &b);
    let f = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    f.set_len(44 + u64::from(data)).unwrap();
    path
}

/// FXD's open item: a WAV with a huge channel count was bounded only by the file's size (the time cap is seconds
/// times the rate times the channels). 2,048 frames of 65,535 channels are 134 MB on the disk and 537 MB of samples;
/// both the asset read and the window read of a drop stop at the drop cap.
#[cfg(unix)]
#[test]
fn a_wav_with_65535_channels_dropped_on_a_card_holds_no_more_than_the_drop_cap() {
    let path = wide_wav("wide.wav", 2_048);
    for job in [
        enth_import::Job::Asset { path: path.clone() },
        enth_import::Job::Harmonics {
            path: path.clone(),
            start_s: 0.0,
        },
    ] {
        let stop = past(DROP_CAP);
        let mut result = None;
        let largest = largest_allocation(|| result = Some(enth_import::run(&job, &stop)));
        let e = result.unwrap().unwrap_err();
        assert_eq!(
            e.code, "bad_file",
            "{job:?}: {e:?} after an allocation of {largest} bytes (`cancelled`: the test's stop cut it past {DROP_CAP})"
        );
        assert!(e.message.contains("65535 channels"), "{e:?}");
        assert!(largest <= DROP_CAP, "{job:?}: {largest} bytes at once");
    }
}
/// The 80-bit extended number of a whole rate, as an AIFF writer stores it.
fn ext(rate: u32) -> [u8; 10] {
    let lz = u64::from(rate).leading_zeros();
    let exp = (16_383 + 63 - lz) as u16;
    let mut b = [0u8; 10];
    b[..2].copy_from_slice(&exp.to_be_bytes());
    b[2..].copy_from_slice(&(u64::from(rate) << lz).to_be_bytes());
    b
}

/// An 8-bit AIFF of `channels` and `rate` with `bytes` bytes of samples (each 0x40).
fn aiff(channels: u16, rate: u32, bytes: usize) -> Vec<u8> {
    let frames = (bytes / usize::from(channels)) as u32;
    let mut comm = channels.to_be_bytes().to_vec();
    comm.extend_from_slice(&frames.to_be_bytes());
    comm.extend_from_slice(&8u16.to_be_bytes());
    comm.extend_from_slice(&ext(rate));
    let mut body = b"AIFFCOMM".to_vec();
    body.extend_from_slice(&(comm.len() as u32).to_be_bytes());
    body.extend_from_slice(&comm);
    body.extend_from_slice(b"SSND");
    body.extend_from_slice(&(bytes as u32 + 8).to_be_bytes());
    body.extend_from_slice(&[0u8; 8]);
    body.extend(std::iter::repeat_n(0x40u8, bytes));
    if bytes % 2 == 1 {
        body.push(0);
    }
    let mut f = b"FORM".to_vec();
    f.extend_from_slice(&(body.len() as u32).to_be_bytes());
    f.extend_from_slice(&body);
    f
}

/// An AIFF's rate was checked only after its samples were read (WAV, FLAC and Ogg Vorbis check theirs first), so a
/// rate no file has lifted the read's cap (60 s times the rate) and the whole `SSND` was read into memory, four bytes
/// for each byte, before the refusal.
#[test]
fn an_aiff_rate_no_file_has_is_refused_before_its_samples_are_read() {
    let honest = file("honest.aiff", &aiff(1, 48_000, 2 << 20));
    let mut result = None;
    let read = allocated(|| result = Some(decode_path(&honest, &|| false)));
    assert_eq!(result.unwrap().unwrap().frames(), 2 << 20);
    assert!(
        read > 8 << 20,
        "{read}: the honest file's samples were not seen"
    );
    for rate in [4_194_304_000, 1_536_000, 7_999] {
        let lying = file(&format!("lying-{rate}.aiff"), &aiff(1, rate, 2 << 20));
        let mut result = None;
        let total = allocated(|| result = Some(decode_path(&lying, &|| false)));
        let e = result.unwrap().unwrap_err();
        assert_eq!(e.code, "sample_rate", "{rate}");
        assert!(
            total < 1 << 20,
            "a header claiming {rate} Hz made the decode allocate {total} bytes before refusing the rate"
        );
    }
}
// ---- Ogg Vorbis: lewton sizes allocations from header counts before it reads what they count ----

/// An Ogg page holding `packets`, each ending on it.
fn ogg_page(flags: u8, granule: u64, serial: u32, seq: u32, packets: &[&[u8]]) -> Vec<u8> {
    let mut lacing = Vec::new();
    for p in packets {
        lacing.extend(std::iter::repeat_n(255u8, p.len() / 255));
        lacing.push((p.len() % 255) as u8);
    }
    assert!(lacing.len() <= 255, "{} segments", lacing.len());
    let mut b = b"OggS\x00".to_vec();
    b.push(flags);
    b.extend_from_slice(&granule.to_le_bytes());
    b.extend_from_slice(&serial.to_le_bytes());
    b.extend_from_slice(&seq.to_le_bytes());
    b.extend_from_slice(&[0u8; 4]);
    b.push(lacing.len() as u8);
    b.extend_from_slice(&lacing);
    for p in packets {
        b.extend_from_slice(p);
    }
    let crc = ogg_crc(&b);
    b[22..26].copy_from_slice(&crc.to_le_bytes());
    b
}

/// enth-plugin's `tone.ogg` as its three pages' bytes: the identification header (58 bytes), the comment and setup
/// headers (64 and 3,189 bytes, on one page), and the audio (one page, the stream's last).
fn tone_ogg() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../enth-plugin/tests/fixtures/create/tone.ogg"
    ))
    .unwrap()
}

/// `tone.ogg` with its comment and setup headers replaced by `comment` and `setup` (on one page, as before).
fn ogg_with_headers(comment: &[u8], setup: &[u8]) -> Vec<u8> {
    let b = tone_ogg();
    assert_eq!(b.len(), 5_720);
    let serial = u32::from_le_bytes([b[14], b[15], b[16], b[17]]);
    let mut out = b[..58].to_vec();
    out.extend_from_slice(&ogg_page(0, 0, serial, 1, &[comment, setup]));
    out.extend_from_slice(&b[3_352..]);
    out
}

/// The original comment and setup headers of `tone.ogg`.
fn tone_headers() -> (Vec<u8>, Vec<u8>) {
    let b = tone_ogg();
    let body = 58 + 27 + 14;
    (
        b[body..body + 64].to_vec(),
        b[body + 64..body + 64 + 3_189].to_vec(),
    )
}

/// Bits written least significant first, as Vorbis packs them.
#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    at: usize,
}

impl Bits {
    fn put(&mut self, value: u64, n: u32) {
        for k in 0..n {
            if self.at.is_multiple_of(8) {
                self.bytes.push(0);
            }
            if (value >> k) & 1 == 1 {
                *self.bytes.last_mut().unwrap() |= 1 << (self.at % 8);
            }
            self.at += 1;
        }
    }
}

/// A setup header of one codebook: `dims`, `entries`, all of one codeword length `length` (an ordered list: a few
/// bits for any number of entries), then a lookup of `lookup` type (1: one multiplicand of one bit). Nothing follows
/// the codebook, so a decoder that gets past it fails at the time-domain count.
fn one_codebook_setup(dims: u16, entries: u32, length: u32, lookup: u64) -> Vec<u8> {
    let mut bits = Bits::default();
    bits.put(0, 8); // one codebook
    bits.put(0x56_4342, 24);
    bits.put(u64::from(dims), 16);
    bits.put(u64::from(entries), 24);
    bits.put(1, 1); // ordered
    bits.put(u64::from(length - 1), 5);
    bits.put(u64::from(entries), 32 - entries.leading_zeros()); // every entry at that length
    bits.put(lookup, 4);
    if lookup == 1 {
        bits.put(0, 32); // minimum
        bits.put(0, 32); // delta
        bits.put(0, 4); // one bit a value
        bits.put(0, 1); // no sequence
        bits.put(0, 1); // the one multiplicand
    }
    let mut p = b"\x05vorbis".to_vec();
    p.extend_from_slice(&bits.bytes);
    p
}

/// A comment header claiming `count` comments and holding none.
fn comment_claiming(count: u32) -> Vec<u8> {
    let mut p = b"\x03vorbis".to_vec();
    p.extend_from_slice(&0u32.to_le_bytes());
    p.extend_from_slice(&count.to_le_bytes());
    p.push(1);
    p
}

const CHILD: &str = "ENTH_IMPORT_DECODE_IN_A_CHILD";

/// Decodes the file the parent named in a child process (this test binary, this test alone) and prints its outcome:
/// lewton aborts the whole process when an allocation it sizes from a header count fails, which would end every
/// other test of the run with it.
fn decoded_in_a_child(test: &str, path: &std::path::Path) -> (bool, String, String) {
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([test, "--exact", "--nocapture", "--test-threads", "1"])
        .env(CHILD, path)
        .output()
        .unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// lewton (0.10.2) makes `Vec::with_capacity(count)` of a comment header's comment count (24 bytes each: 103 GB for
/// 2^32 - 1) and a vector of a codebook's entries times its dimensions (4 bytes each: 4.4 TB for 2^24 - 1 entries of
/// 65,535 dimensions) before it reads what they count, and a failed allocation aborts the process (in the plugin,
/// the host). A few dozen bytes in a file's headers did it. The headers are now checked first, as libvorbis checks
/// them, and refused as `bad_file`.
#[test]
fn ogg_vorbis_header_counts_never_size_an_allocation() {
    const NAME: &str = "ogg_vorbis_header_counts_never_size_an_allocation";
    if let Ok(path) = std::env::var(CHILD) {
        match decode_path(std::path::Path::new(&path), &|| false) {
            Ok(d) => println!("outcome: decoded {} frames", d.frames()),
            Err(e) => println!("outcome: {}: {}", e.code, e.message),
        }
        return;
    }
    let (comment, setup) = tone_headers();
    for (name, bytes) in [
        (
            "comments.ogg",
            ogg_with_headers(&comment_claiming(u32::MAX), &setup),
        ),
        (
            "codebook.ogg",
            ogg_with_headers(&comment, &one_codebook_setup(u16::MAX, (1 << 24) - 1, 1, 1)),
        ),
    ] {
        let path = file(name, &bytes);
        let (ok, stdout, stderr) = decoded_in_a_child(NAME, &path);
        assert!(
            ok,
            "{name}: the decode ended the process\n{stdout}\n{stderr}"
        );
        assert!(stdout.contains("outcome: bad_file"), "{name}: {stdout}");
    }
    // The honest headers, rebuilt the same way, still decode, to the fixture's samples.
    let path = file("rebuilt.ogg", &ogg_with_headers(&comment, &setup));
    let fixture = file("tone.ogg", &tone_ogg());
    assert_eq!(
        decode_path(&path, &|| false).unwrap().interleaved,
        decode_path(&fixture, &|| false).unwrap().interleaved
    );
}

/// A codebook that passes libvorbis's own size rule (the bits of its dimensions and of its entries sum to at most 24)
/// can still make lewton build a Huffman tree of 2^21 leaves (tens of bytes each); 255 more like it would hold
/// gigabytes. A setup header whose tables would take more than a budget is refused before lewton builds any.
#[test]
fn an_ogg_vorbis_setup_whose_tables_would_be_huge_is_refused_before_they_are_built() {
    let (comment, _) = tone_headers();
    let path = file(
        "huge-tree.ogg",
        &ogg_with_headers(&comment, &one_codebook_setup(1, 1 << 21, 21, 0)),
    );
    let mut result = None;
    let total = allocated(|| result = Some(decode_path(&path, &|| false)));
    let e = result.unwrap().unwrap_err();
    assert_eq!(e.code, "bad_file", "{e:?}");
    assert!(
        total < 8 << 20,
        "{total} bytes allocated: lewton built the codebook's tables before the setup was refused"
    );
}
/// `tone.ogg` again as a second, chained stream (another serial) whose identification header says `rate`.
fn chained(rate: u32) -> Vec<u8> {
    let first = tone_ogg();
    let mut second = first.clone();
    let serial = u32::from_le_bytes([first[14], first[15], first[16], first[17]]).wrapping_add(1);
    second[28 + 12..28 + 16].copy_from_slice(&rate.to_le_bytes());
    for (start, len) in [(0usize, 58usize), (58, 3_294), (3_352, 2_368)] {
        let page = &mut second[start..start + len];
        page[14..18].copy_from_slice(&serial.to_le_bytes());
        let crc = ogg_crc(page);
        page[22..26].copy_from_slice(&crc.to_le_bytes());
    }
    let mut b = first;
    b.extend_from_slice(&second);
    b
}

/// lewton reads a chained stream's own headers when it reaches it, and goes on at that stream's rate and channel
/// count: its samples came out as if they were the first stream's (rate, channels and the read's cap). A chained
/// stream at another rate or channel count is refused; one like the first still reads on.
#[test]
fn a_chained_ogg_vorbis_stream_at_another_rate_is_refused() {
    let one = decode_path(&file("one.ogg", &tone_ogg()), &|| false).unwrap();
    let same = file("chained-same.ogg", &chained(48_000));
    let d = decode_path(&same, &|| false).unwrap();
    assert_eq!((d.sample_rate, d.channels), (48_000, 1));
    assert!(
        d.frames() > one.frames() * 3 / 2,
        "{} of {}",
        d.frames(),
        one.frames()
    );
    let other = file("chained-44k.ogg", &chained(44_100));
    let e = decode_path(&other, &|| false).unwrap_err();
    assert_eq!(e.code, "bad_file", "{e:?}");
    assert!(e.message.contains("chain"), "{e:?}");
}
