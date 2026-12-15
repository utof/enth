//! The sample bank: the levels, the read, the level choice, sharing, and a pinned fingerprint.

use super::*;

fn sine(rate: u32, hz: f64, frames: usize, amp: f64) -> Vec<i16> {
    (0..frames)
        .map(|n| {
            let v = amp * libm::sin(2.0 * core::f64::consts::PI * hz * n as f64 / f64::from(rate));
            (v * 32768.0).round() as i16
        })
        .collect()
}

/// 32.32 fixed point.
fn fixed(pos: f64) -> u64 {
    (pos * 4_294_967_296.0) as u64
}

/// The worst error of reads at fractional positions in the middle of a sine, against the sine itself.
fn worst_error(bank: &Bank, k: usize, rate: u32, hz: f64, amp: f64) -> f64 {
    let frames = bank.frames() as usize;
    let mut worst = 0.0f64;
    for i in 0..400 {
        let pos = frames as f64 / 3.0 + f64::from(i) * core::f64::consts::GOLDEN_RATIO;
        let want = amp * libm::sin(2.0 * core::f64::consts::PI * hz * pos / f64::from(rate));
        let got = f64::from(bank.read(k, fixed(pos)));
        worst = worst.max((got - want).abs());
    }
    worst
}

/// 0.05 dB as a share of the amplitude, the read's flatness.
const FLAT: f64 = 0.0058;

#[test]
fn integer_positions_read_the_source() {
    let pcm = sine(48_000, 1_000.0, 4_800, 0.5);
    let b = Bank::build(48_000, &pcm);
    // Away from the onset (a sine that starts at full slope rings the filters for a few dozen samples) and the fade.
    for (n, &s) in pcm.iter().enumerate().take(pcm.len() - 64).skip(64) {
        let got = f64::from(b.read(0, (n as u64) << 32));
        let want = f64::from(s) / 32768.0;
        assert!((got - want).abs() < FLAT * 0.5 + 1e-4, "{n}: {got} {want}");
    }
    // The end fades to 0 over its last millisecond.
    assert_eq!(pcm.len(), b.frames() as usize);
    assert!(b.read(0, (pcm.len() as u64 - 1) << 32).abs() < 1e-3);
}

#[test]
fn a_read_follows_a_sine_between_the_samples() {
    // To within 0.05 dB of the amplitude, plus the source's 16-bit rounding, up to 0.4 of the rate.
    for hz in [480.0, 4_800.0, 12_000.0, 19_200.0] {
        let b = Bank::build(48_000, &sine(48_000, hz, 8_192, 0.5));
        let e = worst_error(&b, 0, 48_000, hz, 0.5);
        assert!(e < FLAT * 0.5 + 3e-5, "{hz} Hz: {e:e}");
    }
}

#[test]
fn the_emphasised_read_is_flat_in_the_band() {
    let e = emphasis_taps();
    assert_eq!(e.len(), EMPHASIS_HALF + 1);
    let gain = |f: f64| {
        e[0] + 2.0
            * (1..e.len())
                .map(|m| e[m] * libm::cos(core::f64::consts::TAU * f * m as f64))
                .sum::<f64>()
    };
    let mut worst = 0.0f64;
    for i in 0..=225 {
        let f = 0.225 * f64::from(i) / 225.0;
        let db = 20.0 * libm::log10((gain(f) * read_response(f)).abs());
        worst = worst.max(db.abs());
    }
    assert!(worst < 0.05, "{worst} dB");
    // The polynomial alone: −1.1 dB at 0.1, −5.8 dB at 0.225 (what the emphasis undoes).
    let db = |f: f64| 20.0 * libm::log10(read_response(f).abs());
    assert!((db(0.1) + 1.117).abs() < 0.01, "{}", db(0.1));
    assert!((db(0.225) + 5.762).abs() < 0.01, "{}", db(0.225));
    // Its images (from 0.775 of the rate) stay 110 dB down even with the emphasis's +7 dB.
    for i in 0..=45 {
        let f = 0.775 + 0.45 * f64::from(i) / 45.0;
        assert!(db(f) < -117.0, "{f}: {}", db(f));
    }
}

#[test]
fn every_level_keeps_its_band_and_stops_the_rest() {
    let rate = 48_000;
    let b = Bank::build(rate, &sine(rate, 1_000.0, 16_384, 0.5));
    assert_eq!(b.levels(), MAX_LEVELS);
    // 1 kHz is inside level k's band (0.45 · 48 kHz / 2^k) up to k = 4 (1.35 kHz).
    for k in 0..=4 {
        let e = worst_error(&b, k, rate, 1_000.0, 0.5);
        assert!(e < FLAT * 0.5 + 1e-4, "level {k}: {e:e}");
    }
    // 6 kHz is far above level 3's stopband (0.1375 · 12 kHz = 1.65 kHz from level 2): nothing comes through.
    let b = Bank::build(rate, &sine(rate, 6_000.0, 16_384, 0.5));
    for k in 3..MAX_LEVELS {
        let peak = (0..2_000)
            .map(|i| b.read(k, fixed(4_000.0 + f64::from(i) * 0.77)).abs())
            .fold(0.0f32, f32::max);
        // 80 dB under the sine.
        assert!(peak < 0.5e-4, "level {k}: {peak:e}");
    }
}

#[test]
fn the_level_rises_at_once_and_falls_a_semitone_late() {
    assert_eq!(level_at(0.5, 8), 0);
    assert_eq!(level_at(1.0, 8), 0);
    assert_eq!(level_at(1.0001, 8), 1);
    assert_eq!(level_at(2.0, 8), 1);
    assert_eq!(level_at(3.0, 8), 2);
    assert_eq!(level_at(1_000.0, 8), 7);
    assert_eq!(level_at(1_000.0, 3), 2);
    // From level 2, inc 1.9 still reads level 2 (within a semitone under 2), 1.8 goes to level 1.
    assert_eq!(level_for(1.9, 2, 8), 2);
    assert_eq!(level_for(1.8, 2, 8), 1);
    assert_eq!(level_for(0.5, 3, 8), 0);
    assert_eq!(level_for(5.0, 0, 8), 3);
}

#[test]
fn reads_past_the_end_are_silent_and_the_tails_die_away() {
    let b = Bank::build(44_100, &sine(44_100, 300.0, 100, 0.9));
    // 200 samples at level 0, then 100, 50, 25, 12, 6: under 4 frames of the sound stops it.
    assert_eq!(b.levels(), 6);
    for k in 0..b.levels() {
        assert_eq!(b.read(k, b.end()), 0.0, "level {k}");
        assert_eq!(b.read(k, b.end() + (1 << 40)), 0.0, "level {k}");
        assert_eq!(b.read(k, u64::MAX >> 8), 0.0);
        // A level ends on its filter's dying tail, not on a cut.
        let l = b.level(k);
        let tail = l[l.len() - 4..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(tail < 1e-4, "level {k}: {tail:e}");
    }
}

#[test]
fn a_single_frame_is_a_sound_too() {
    let b = Bank::build(8_000, &[16_384]);
    assert_eq!(b.frames(), 1);
    assert_eq!(b.levels(), 1);
    assert!(b.read(0, 0) > 0.25, "{}", b.read(0, 0));
}

#[test]
fn one_bank_per_asset_per_thread() {
    let pcm = sine(48_000, 440.0, 1_000, 0.5);
    let a = shared([1; 32], 48_000, &pcm);
    let b = shared([1; 32], 48_000, &pcm);
    assert!(Arc::ptr_eq(&a, &b));
    let c = shared([2; 32], 48_000, &pcm);
    assert!(!Arc::ptr_eq(&a, &c));
    assert_eq!(*a, *c, "the same samples build the same bank");
    drop((a, b));
    // Nothing keeps it alive: the next request builds again (and equal).
    let d = shared([1; 32], 48_000, &pcm);
    assert_eq!(*d, *c);
}

#[test]
fn the_filters_meet_their_design() {
    // The upsampler's odd phase, as a frequency response at the doubled rate: 1 in the pass band, under −88 dB in the
    // stop band (images of the source's band).
    let c = upsampler_taps();
    let gain = |f: f64| {
        // Response of the full half-band at frequency f (share of the doubled rate): 1/2 + Σ c_j cos(2π f (2j + 1)).
        0.5 + c
            .iter()
            .enumerate()
            .map(|(j, &cj)| cj * libm::cos(2.0 * core::f64::consts::PI * f * (2 * j + 1) as f64))
            .sum::<f64>()
    };
    for i in 0..=45 {
        let f = 0.225 * f64::from(i) / 45.0;
        assert!((gain(f) - 1.0).abs() < 1e-4, "pass {f}: {}", gain(f));
    }
    for i in 0..=45 {
        let f = 0.275 + 0.225 * f64::from(i) / 45.0;
        assert!(gain(f).abs() < 4e-5, "stop {f}: {:e}", gain(f));
    }
    let h = mip_taps();
    let half = (h.len() - 1) / 2;
    let resp = |f: f64| {
        h[half]
            + (1..=half)
                .map(|m| 2.0 * h[half + m] * libm::cos(2.0 * core::f64::consts::PI * f * m as f64))
                .sum::<f64>()
    };
    for i in 0..=45 {
        let f = 0.1125 * f64::from(i) / 45.0;
        assert!((resp(f) - 1.0).abs() < 1e-4, "mip pass {f}: {}", resp(f));
    }
    for i in 0..=90 {
        let f = 0.1375 + 0.3625 * f64::from(i) / 90.0;
        assert!(resp(f).abs() < 4e-5, "mip stop {f}: {:e}", resp(f));
    }
}

#[test]
fn the_bank_is_pinned() {
    // FNV-1a 64 of every level's bits for a fixed synthesised input: a change to the filters, the fade or the rounding
    // shows here first (and in the goldens that play an asset).
    let pcm: Vec<i16> = (0..3_000u32)
        .map(|n| {
            let x = n.wrapping_mul(2_654_435_761) >> 16;
            ((x as i32 - 32_768) / 2) as i16
        })
        .collect();
    let b = Bank::build(44_100, &pcm);
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for k in 0..b.levels() {
        for v in b.level(k) {
            for byte in v.to_bits().to_le_bytes() {
                h ^= u64::from(byte);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
        }
    }
    assert_eq!((b.levels(), h), (MAX_LEVELS, 969_418_327_411_177_082));
}
