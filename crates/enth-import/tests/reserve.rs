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
    reason = "the test writes the files it decodes, as a drop on a card hands the decoder a path"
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
}

fn note(size: usize) {
    // `try_with`: a thread being torn down has no locals any more, and nothing to measure.
    let measuring = MEASURING.try_with(Cell::get).unwrap_or(false);
    if measuring {
        let _ = LARGEST.try_with(|l| l.set(l.get().max(size)));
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
