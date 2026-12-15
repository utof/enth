//! Tests of the `PADsynth` tables and voice (lane PAD). `cargo test -p enth-dsp --lib pad -- --nocapture` prints the
//! measurements `docs/dsp/pad.md` quotes.

use super::*;
use crate::alias::{FFT_LEN, Measure, Sweep, alias_db, power_spectrum};
use crate::spectral::morph::{OFF_DB, Phases};
use crate::util::rng::Rng;

const SR: f32 = 48_000.0;
const SEG: usize = 32;

fn desc(a: [f32; HARMONICS], b: [f32; HARMONICS]) -> Description {
    Description {
        a_db: a,
        b_db: b,
        tilt_db: 0.0,
        odd_even: 0.0,
        formant: 6.0,
        formant_gain_db: 0.0,
        phases: Phases::Sine,
    }
}

fn saw_db() -> [f32; HARMONICS] {
    core::array::from_fn(|i| (-20.0 * math::log10((i + 1) as f64)) as f32)
}

fn square_db() -> [f32; HARMONICS] {
    let saw = saw_db();
    core::array::from_fn(|i| if i % 2 == 0 { saw[i] } else { OFF_DB })
}

fn levels(on: &[(usize, f32)]) -> [f32; HARMONICS] {
    let mut l = [OFF_DB; HARMONICS];
    for &(k, db) in on {
        l[k - 1] = db;
    }
    l
}

/// The choir case: harmonic 3 in A, harmonic 4 in B; 1, 2 and 5 in both.
fn choir() -> ([f32; HARMONICS], [f32; HARMONICS]) {
    (
        levels(&[(1, 0.0), (2, -6.0), (3, 0.0), (5, -12.0)]),
        levels(&[(1, 0.0), (2, -6.0), (4, 0.0), (5, -12.0)]),
    )
}

fn settings(a: [f32; HARMONICS], b: [f32; HARMONICS], width: f64, scale: f64) -> Settings {
    Settings::new(&desc(a, b), width, scale, 0)
}

/// The forward DFT of a table's `L` (bins `0 ..= LEN/2`), by the module's FFT.
fn spectrum_of(x: &[f32]) -> (Vec<f64>, Vec<f64>) {
    let mut re: Vec<f64> = x.iter().map(|&v| f64::from(v)).collect();
    let mut im = vec![0.0; x.len()];
    fft().forward(&mut re, &mut im);
    re.truncate(LEN / 2 + 1);
    im.truncate(LEN / 2 + 1);
    (re, im)
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>() / x.len() as f64).sqrt()
}

fn db(x: f64) -> f64 {
    20.0 * math::log10(x)
}

/// Render `frames` of one voice at a fixed pitch, morph and spread, both channels.
fn play(
    bank: &Bank,
    hz: f32,
    morph: f32,
    spread: f32,
    start: u64,
    frames: usize,
) -> (Vec<f32>, Vec<f32>) {
    let mut v = Voice::new(start);
    let seg = Segment {
        bank,
        sample_rate: SR,
        ceiling: ceiling(SR),
        hz: [hz, hz],
        morph: [morph, morph],
        spread: [spread, spread],
    };
    let (mut l, mut r) = (Vec::with_capacity(frames), Vec::with_capacity(frames));
    let (mut bl, mut br) = ([0.0f32; SEG], [0.0f32; SEG]);
    for _ in 0..frames.div_ceil(SEG) {
        v.render(&seg, &mut bl, Some(&mut br));
        l.extend_from_slice(&bl);
        r.extend_from_slice(&br);
    }
    l.truncate(frames);
    r.truncate(frames);
    (l, r)
}

#[test]
fn the_layout_halves_the_harmonics_and_keeps_ten_samples_per_cycle() {
    let s = settings(saw_db(), square_db(), 25.0, 1.0);
    let zones = layout(&s);
    let h: Vec<usize> = zones.iter().map(|z| z.harmonics).collect();
    assert_eq!(h, [24, 12, 6, 3, 1]);
    for (i, z) in zones.iter().enumerate() {
        assert!(z.cycles.is_power_of_two(), "{z:?}");
        let per_cycle = LEN as f64 / (z.cycles as f64 * z.top);
        assert!(
            (MIN_CYCLE..2.0 * MIN_CYCLE).contains(&per_cycle),
            "{z:?}: {per_cycle}"
        );
        assert!(
            z.top > z.harmonics as f64 && z.top < z.harmonics as f64 * 1.03,
            "{z:?}"
        );
        if i > 0 {
            assert!(z.top < zones[i - 1].top && z.cycles > zones[i - 1].cycles);
        }
        println!(
            "zone {i}: harmonics {:2}, F {:5}, top {:7.3}, {:5.2} samples per top cycle, highest note {:7.1} Hz at 48 kHz, loop {:.2} s there",
            z.harmonics,
            z.cycles,
            z.top,
            per_cycle,
            f64::from(ceiling(SR)) / z.top,
            z.cycles as f64 * z.top / f64::from(ceiling(SR))
        );
    }
    // A silent pair has no zones; one harmonic has one zone.
    assert_eq!(
        layout(&settings(
            [OFF_DB; HARMONICS],
            [OFF_DB; HARMONICS],
            25.0,
            1.0
        ))
        .len(),
        0
    );
    assert_eq!(
        layout(&settings(
            levels(&[(1, 0.0)]),
            levels(&[(1, 0.0)]),
            0.0,
            1.0
        ))
        .len(),
        1
    );
    // The widest band law the catalogue allows still fits the table (and leaves the fundamental's bin above 1).
    let wide = layout(&settings(saw_db(), saw_db(), 200.0, 2.0));
    assert!(wide[0].cycles >= 64, "{:?}", wide[0]);
}

#[test]
fn one_harmonic_at_width_zero_is_a_quadrature_pair() {
    let s = settings(levels(&[(1, 0.0)]), levels(&[(1, 0.0)]), 0.0, 1.0);
    let bank = Bank::uncached(&s);
    assert_eq!(bank.zones().len(), 1);
    let z = &bank.zones()[0];
    assert!(z.same() && z.mid().is_none());
    let t = z.a().unwrap();
    let f = z.layout().cycles;
    let phi = phase(0, f, f);
    for n in (0..LEN).step_by(97) {
        let (l, h) = t.sample(n);
        let a = 2.0 * PI * ((f * n) % LEN) as f64 / LEN as f64 + phi;
        assert!((f64::from(l) - GAIN * math::cos(a)).abs() < 1e-6, "{n}");
        assert!((f64::from(h) - GAIN * math::sin(a)).abs() < 1e-6, "{n}");
    }
    // The guards repeat the loop.
    assert_eq!(t.sample(LEN), t.sample(0));
    assert_eq!(t.data[0..2], t.data[2 * LEN..2 * LEN + 2]);
    assert_eq!(
        t.data[2 * ROW - 2..],
        t.data[2 * (BEFORE + 2)..2 * (BEFORE + 3)]
    );
}

#[test]
fn each_harmonic_keeps_its_power_whatever_the_width() {
    let a = levels(&[(1, 0.0), (3, -6.0), (8, -12.0)]);
    for (width, scale) in [
        (0.0, 1.0),
        (5.0, 1.0),
        (25.0, 1.0),
        (60.0, 0.5),
        (200.0, 1.0),
    ] {
        let s = settings(a, a, width, scale);
        let bank = Bank::uncached(&s);
        let z = &bank.zones()[0];
        let left = z.a().unwrap().left();
        // The whole tone: RMS 0.5 for a unit-power profile.
        assert!(
            (rms(&left) - 0.5).abs() < 2e-5,
            "width {width}: {}",
            rms(&left)
        );
        // Each harmonic's band: (N·GAIN·a_k/2)² in the DFT, over the band's bins.
        let (re, im) = spectrum_of(&left);
        let f = z.layout().cycles as f64;
        for (k, amp) in [(1usize, s.a[0]), (3, s.a[2]), (8, s.a[7])] {
            let reach = (CUT * 0.5 * s.band_width(k) * f).ceil() as usize + 1;
            let centre = k * z.layout().cycles;
            let p: f64 = (centre - reach..=centre + reach)
                .map(|i| re[i] * re[i] + im[i] * im[i])
                .sum();
            let want = libm::pow(LEN as f64 * GAIN * amp / 2.0, 2.0);
            assert!(
                (p / want - 1.0).abs() < 1e-4,
                "width {width}, harmonic {k}: {}",
                p / want
            );
        }
    }
    // A saw's 24 overlapping bands keep the whole tone's level.
    for width in [0.0, 50.0, 200.0] {
        let bank = Bank::uncached(&settings(saw_db(), saw_db(), width, 1.0));
        let r = rms(&bank.zones()[0].a().unwrap().left());
        assert!((r - 0.5).abs() < 2e-5, "saw at width {width}: {r}");
    }
}

#[test]
fn a_band_is_gaussian_and_as_wide_as_asked() {
    // Harmonic 4 at 50 cents: the power falls to e^-2 at half the width from the centre.
    let s = settings(levels(&[(4, 0.0)]), levels(&[(4, 0.0)]), 50.0, 1.0);
    let bank = Bank::uncached(&s);
    let z = &bank.zones()[0];
    let (re, im) = spectrum_of(&z.a().unwrap().left());
    let f = z.layout().cycles as f64;
    let centre = 4.0 * f;
    let half = s.band_width(4) * f * 0.5; // bins
    let power = |i: usize| re[i] * re[i] + im[i] * im[i];
    let peak = power(centre as usize);
    for off in [0.25, 0.5, 1.0, 1.5] {
        let i = (centre + off * half).round() as usize;
        let x = (i as f64 - centre) / half;
        let want = math::exp(-2.0 * x * x);
        assert!((power(i) / peak / want - 1.0).abs() < 1e-3, "{off}");
    }
    // Nothing beyond the cut.
    let edge = (centre + CUT * half).floor() as usize;
    assert!(power(edge + 2) / peak < 1e-12, "{}", power(edge + 2) / peak);
    println!(
        "harmonic 4 at 50 cents: {:.1} bins between the 1/e points, F = {f}",
        2.0 * half
    );
}

#[test]
fn the_tables_of_a_zone_share_their_phases_and_the_half_way_table_is_equal_power() {
    let (a, b) = choir();
    let s = settings(a, b, 25.0, 1.0);
    let bank = Bank::uncached(&s);
    let z = &bank.zones()[0];
    assert!(!z.same());
    let (ar, ai) = spectrum_of(&z.a().unwrap().left());
    let (br, bi) = spectrum_of(&z.b().unwrap().left());
    let (mr, mi) = spectrum_of(&z.mid().unwrap().left());
    let mut checked = 0;
    for i in 1..LEN / 2 {
        let (pa, pb, pm) = (
            libm::hypot(ar[i], ai[i]),
            libm::hypot(br[i], bi[i]),
            libm::hypot(mr[i], mi[i]),
        );
        let peak = LEN as f64 * GAIN / 2.0;
        if pa > 1e-4 * peak && pb > 1e-4 * peak {
            let (fa, fb) = (libm::atan2(ai[i], ar[i]), libm::atan2(bi[i], br[i]));
            let d = (fa - fb).abs().min(2.0 * PI - (fa - fb).abs());
            assert!(d < 1e-3, "bin {i}: {fa} vs {fb}");
            checked += 1;
        }
        if pa > 1e-6 * peak || pb > 1e-6 * peak {
            let want = f64::midpoint(pa * pa, pb * pb).sqrt();
            assert!((pm - want).abs() < 1e-4 * peak, "bin {i}");
        }
    }
    assert!(checked > 50, "{checked}");
}

#[test]
fn the_quadrature_table_is_uncorrelated_and_as_loud() {
    let s = settings(saw_db(), saw_db(), 25.0, 1.0);
    let bank = Bank::uncached(&s);
    let t = bank.zones()[0].a().unwrap();
    let (l, h) = (t.left(), t.quadrature());
    let lh: f64 = l
        .iter()
        .zip(&h)
        .map(|(&x, &y)| f64::from(x) * f64::from(y))
        .sum();
    let corr = lh / (rms(&l) * rms(&h) * LEN as f64);
    assert!(corr.abs() < 1e-5, "{corr}");
    assert!((rms(&h) / rms(&l) - 1.0).abs() < 1e-5);
}

/// Pinned: the bank of the saw and square profiles at 25 cents, scale 1, seed 0. Every step is `f64` and the pinned
/// `libm` in a fixed order, so the bits are the same on every target; a change here changes every `pad` render.
const PINNED: u64 = 0x37f9_59c5_3283_94e6;

#[test]
fn the_bank_is_deterministic_and_the_cache_gives_the_same_bits() {
    let s = settings(saw_db(), square_db(), 25.0, 1.0);
    let a = Bank::uncached(&s);
    let b = Bank::new(&s);
    assert_eq!(a.fingerprint(), b.fingerprint());
    println!(
        "pinned bank fingerprint {:#018x}, {} tables, {} bytes",
        a.fingerprint(),
        a.tables().len(),
        a.bytes()
    );
    assert_eq!(a.fingerprint(), PINNED, "{:#018x}", a.fingerprint());
}

#[test]
fn the_cache_shares_tables_and_lets_them_go() {
    let (a, b) = choir();
    let s = settings(a, b, 25.0, 1.0);
    let one = Bank::new(&s);
    let two = Bank::new(&s);
    for (x, y) in one.zones().iter().zip(two.zones()) {
        assert!(Arc::ptr_eq(x.a.as_ref().unwrap(), y.a.as_ref().unwrap()));
        assert_eq!(x.mid.is_some(), y.mid.is_some());
    }
    // An edit of B keeps A's tables (and the zones' bins: the same texture).
    let (_, b2) = choir();
    let mut b2 = b2;
    b2[4] = -18.0;
    let three = Bank::new(&settings(a, b2, 25.0, 1.0));
    assert!(Arc::ptr_eq(
        one.zones()[0].a.as_ref().unwrap(),
        three.zones()[0].a.as_ref().unwrap()
    ));
    assert!(!Arc::ptr_eq(
        one.zones()[0].b.as_ref().unwrap(),
        three.zones()[0].b.as_ref().unwrap()
    ));
    assert_eq!(one.texture(), three.texture());
    // Another seed is another texture.
    let other = Bank::new(&Settings { seed: 1, ..s });
    assert_ne!(one.texture(), other.texture());
    // Dropping every bank lets the tables go.
    let weak = Arc::downgrade(one.zones()[0].a.as_ref().unwrap());
    drop((one, two, three));
    assert!(weak.upgrade().is_none());
}

#[test]
fn a_zone_holds_only_the_tables_it_needs() {
    // A = B: one table per zone.
    let bank = Bank::uncached(&settings(saw_db(), saw_db(), 25.0, 1.0));
    assert!(bank.zones().iter().all(|z| z.same() && z.mid().is_none()));
    assert_eq!(bank.tables().len(), 5);
    // B only above harmonic 12: zones 1 … 4 hold A alone, zone 0 all three.
    let b: [f32; HARMONICS] = core::array::from_fn(|i| if i >= 12 { 0.0 } else { OFF_DB });
    let bank = Bank::uncached(&settings(saw_db(), b, 25.0, 1.0));
    let z0 = &bank.zones()[0];
    assert!(z0.a().is_some() && z0.b().is_some() && z0.mid().is_some());
    for z in &bank.zones()[1..] {
        assert!(
            z.a().is_some() && z.b().is_none() && z.mid().is_none(),
            "{:?}",
            z.layout()
        );
        assert!(!z.same());
    }
    assert_eq!(bank.tables().len(), 3 + 4);
    // In such a zone the morph fades A at equal power, to silence at B.
    let hz = 1.2 * ceiling(SR) / bank.zones()[0].layout().top as f32;
    let (l, _) = play(&bank, hz, 0.0, 0.0, 0, 9_600);
    let (h, _) = play(&bank, hz, 0.5, 0.0, 0, 9_600);
    let (e, _) = play(&bank, hz, 1.0, 0.0, 0, 9_600);
    assert!(
        (db(rms(&h) / rms(&l)) + 3.01).abs() < 0.05,
        "{}",
        db(rms(&h) / rms(&l))
    );
    assert_eq!(rms(&e), 0.0);
}

#[test]
fn morph_weights_are_exact_at_the_ends_and_half_way() {
    assert_eq!(morph_weights(0.0), (1.0, 0.0, 0.0));
    assert_eq!(morph_weights(1.0), (0.0, 1.0, 0.0));
    let (p, q, s) = morph_weights(0.5);
    assert!(p.abs() < 1e-6 && q.abs() < 1e-6 && (s - 1.0).abs() < 1e-6);
    // The constraints: a bin only in A gets √(1 − m), only in B √m, equal in both 1.
    for i in 0..=20 {
        let m = i as f32 / 20.0;
        let (p, q, s) = morph_weights(m);
        let r = core::f32::consts::FRAC_1_SQRT_2;
        assert!((p + s * r - (1.0 - m).sqrt()).abs() < 1e-6, "{m}");
        assert!((q + s * r - m.sqrt()).abs() < 1e-6, "{m}");
        assert!((p + q + s - 1.0).abs() < 1e-6, "{m}");
    }
}

/// The power of the blended table `p·A + q·B + s·M` over the whole loop of zone 0, at `m` (Parseval: exact).
fn blend_power(bank: &Bank, m: f32) -> f64 {
    let z = &bank.zones()[0];
    let (p, q, s) = morph_weights(m);
    let (a, b, mid) = (z.a().unwrap(), z.b().unwrap(), z.mid().unwrap());
    let mut sum = 0.0;
    for n in 0..LEN {
        let x = f64::from(p) * f64::from(a.sample(n).0)
            + f64::from(q) * f64::from(b.sample(n).0)
            + f64::from(s) * f64::from(mid.sample(n).0);
        sum += x * x;
    }
    sum / LEN as f64
}

#[test]
fn the_morph_keeps_the_level() {
    let (ca, cb) = choir();
    let mut rng = Rng::new(3);
    let mut random = || -> [f32; HARMONICS] {
        core::array::from_fn(|_| {
            if rng.unit_f32() < 0.3 {
                OFF_DB
            } else {
                -40.0 * rng.unit_f32()
            }
        })
    };
    let cases = [
        ("choir", ca, cb),
        ("saw -> square", saw_db(), square_db()),
        ("random pair 1", random(), random()),
        ("random pair 2", random(), random()),
    ];
    for (name, a, b) in cases {
        let bank = Bank::uncached(&settings(a, b, 25.0, 1.0));
        let ends = blend_power(&bank, 0.0);
        let mut worst: f64 = 0.0;
        for i in 0..=20 {
            let m = i as f32 / 20.0;
            let d = 10.0 * math::log10(blend_power(&bank, m) / ends);
            if d.abs() > worst.abs() {
                worst = d;
            }
        }
        let end_b = 10.0 * math::log10(blend_power(&bank, 1.0) / ends);
        println!("morph level, {name}: worst {worst:+.3} dB against A (B itself {end_b:+.4} dB)");
        assert!(worst.abs() < 0.15, "{name}: {worst}");
        // The linear blend, for reference, dips on the choir.
        if name == "choir" {
            let z = &bank.zones()[0];
            let (a, b) = (z.a().unwrap(), z.b().unwrap());
            let lin: f64 = (0..LEN)
                .map(|n| {
                    let x = 0.5 * f64::from(a.sample(n).0) + 0.5 * f64::from(b.sample(n).0);
                    x * x
                })
                .sum::<f64>()
                / LEN as f64;
            let dip = 10.0 * math::log10(lin / ends);
            println!("  a linear blend of A and B half way: {dip:+.2} dB");
            assert!(dip < -1.0);
        }
    }
}

#[test]
fn a_morph_through_the_voice_keeps_the_level_and_does_not_click() {
    // Width 0: a periodic tone (random phases), so a window's RMS is steady and the morph's law shows alone.
    let (a, b) = choir();
    let bank = Bank::uncached(&settings(a, b, 0.0, 1.0));
    let hz = 220.0;
    let frames = 4 * 48_000;
    let mut v = Voice::new(0);
    let mut out = Vec::with_capacity(frames);
    let mut block = [0.0f32; SEG];
    let segs = frames / SEG;
    for i in 0..segs {
        // Hold A for 1 s, morph to B over 2 s, hold B.
        let m = |j: usize| ((j as f32 * SEG as f32 / SR - 1.0) / 2.0).clamp(0.0, 1.0);
        let seg = Segment {
            bank: &bank,
            sample_rate: SR,
            ceiling: ceiling(SR),
            hz: [hz, hz],
            morph: [m(i), m(i + 1)],
            spread: [0.0, 0.0],
        };
        v.render(&seg, &mut block, None);
        out.extend_from_slice(&block);
    }
    let win = 4800; // 22 periods of 220 Hz: whole periods, so the RMS is steady
    let w_rms = |at: usize| rms(&out[at..at + win]);
    let reference = w_rms(24_000);
    let mut worst: f64 = 0.0;
    for k in 0..(frames - win) / win {
        let d = db(w_rms(k * win) / reference);
        if d.abs() > worst.abs() {
            worst = d;
        }
    }
    let steady_step = out[..48_000]
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0f32, f32::max);
    let morph_step = out[48_000..3 * 48_000]
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0f32, f32::max);
    println!(
        "voice morph (choir, width 0): level within {worst:+.3} dB; largest step {morph_step:.4} vs {steady_step:.4} held"
    );
    assert!(worst.abs() < 0.15, "{worst}");
    assert!(morph_step < 1.5 * steady_step);
}

#[test]
fn the_voice_plays_the_note_and_the_spread_sets_the_correlation() {
    let s = settings(levels(&[(1, 0.0)]), levels(&[(1, 0.0)]), 0.0, 1.0);
    let bank = Bank::uncached(&s);
    let (l, r) = play(&bank, 440.0, 0.0, 0.0, 0, 40_000);
    // Spread 0: the right is the left, bit for bit.
    assert!(l.iter().zip(&r).all(|(a, b)| a.to_bits() == b.to_bits()));
    let p = power_spectrum(&l[l.len() - 32_768..]);
    let peak = (1..p.len()).max_by(|&a, &b| p[a].total_cmp(&p[b])).unwrap();
    let bin = f64::from(SR) / 32_768.0;
    assert!(
        (peak as f64 * bin - 440.0).abs() < bin,
        "{}",
        peak as f64 * bin
    );
    assert!((rms(&l[8000..]) - 0.5).abs() < 1e-3, "{}", rms(&l[8000..]));

    // A wide band: the correlation of the channels is cos θ.
    let s = settings(saw_db(), saw_db(), 25.0, 1.0);
    let bank = Bank::uncached(&s);
    for spread in [0.25f32, 0.5, 1.0] {
        let (l, r) = play(&bank, 220.0, 0.0, spread, 0, 1 << 18);
        let lr: f64 = l
            .iter()
            .zip(&r)
            .map(|(&a, &b)| f64::from(a) * f64::from(b))
            .sum();
        let corr = lr / (rms(&l) * rms(&r) * l.len() as f64);
        let want = f64::from(math::cosf(spread * core::f32::consts::FRAC_PI_2));
        println!(
            "spread {spread}: correlation {corr:.3} (cos θ {want:.3}), level R/L {:+.2} dB",
            db(rms(&r) / rms(&l))
        );
        assert!((corr - want).abs() < 0.05, "{spread}: {corr}");
        assert!(db(rms(&r) / rms(&l)).abs() < 0.2);
    }
}

#[test]
fn zones_follow_a_glide_without_clicks_and_a_vibrato_on_a_boundary_does_not_flicker() {
    let s = settings(saw_db(), saw_db(), 0.0, 1.0);
    let bank = Bank::uncached(&s);
    let ceil = ceiling(SR);
    // Glide 200 Hz → 6 kHz (exponential) over 3 s.
    let frames = 3 * 48_000;
    let segs = frames / SEG;
    let hz = |j: usize| 200.0 * math::powf(30.0, (j as f32 / segs as f32).min(1.0));
    let mut v = Voice::new(0);
    let mut out = Vec::with_capacity(frames);
    let mut zones = Vec::new();
    let mut changes = Vec::new();
    let mut block = [0.0f32; SEG];
    for i in 0..segs {
        let seg = Segment {
            bank: &bank,
            sample_rate: SR,
            ceiling: ceil,
            hz: [hz(i), hz(i + 1)],
            morph: [0.0, 0.0],
            spread: [0.0, 0.0],
        };
        v.render(&seg, &mut block, None);
        out.extend_from_slice(&block);
        if zones.last() != Some(&v.zone()) {
            if !zones.is_empty() {
                changes.push(i);
            }
            zones.push(v.zone());
        }
    }
    assert_eq!(zones, [0, 1, 2, 3], "the zones a glide to 6 kHz passes");
    // A zone change cross-fades over one segment: its largest step is no larger than the steps around it (a click
    // would be a jump well above the tone's own slope).
    let step = |seg: usize| {
        out[seg * SEG..=(seg + 1) * SEG]
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0f32, f32::max)
    };
    let mut worst: f32 = 0.0;
    for &seg in &changes {
        let around = (seg - 4..seg)
            .chain(seg + 1..seg + 5)
            .map(step)
            .fold(0.0f32, f32::max);
        worst = worst.max(step(seg) / around);
    }
    println!(
        "glide 200 Hz -> 6 kHz: zones {zones:?}, a change's largest step / its neighbours' {worst:.2}"
    );
    assert!(worst < 1.3, "{worst}");

    // A vibrato of ±30 cents around zone 0's limit: one move up, none back.
    let limit = ceil / bank.zones()[0].layout().top as f32;
    let mut v = Voice::new(0);
    let mut changes = 0;
    let mut last = NO_ZONE;
    for i in 0..2_000 {
        let c = 30.0 * math::sinf(i as f32 * 0.05);
        let f = limit * math::exp2f(c / 1200.0);
        let seg = Segment {
            bank: &bank,
            sample_rate: SR,
            ceiling: ceil,
            hz: [f, f],
            morph: [0.0, 0.0],
            spread: [0.0, 0.0],
        };
        v.render(&seg, &mut block, None);
        if last != NO_ZONE && v.zone() != last {
            changes += 1;
        }
        last = v.zone();
    }
    assert!(changes <= 1, "{changes} zone changes");
}

#[test]
fn the_read_is_a_sixth_order_lagrange_interpolation() {
    for i in 0..16 {
        let t = i as f32 / 16.0;
        let w = lagrange6(t);
        let sum: f32 = w.iter().sum();
        assert!((sum - 1.0).abs() < 1e-6, "{t}");
        // It reproduces a quintic exactly.
        let f = |x: f32| 0.1 * x * x * x * x * x - 0.3 * x * x * x + x - 2.0;
        let got: f32 = (0..TAPS).map(|j| w[j] * f(j as f32 - 2.0)).sum();
        assert!((got - f(t)).abs() < 1e-4, "{t}: {got} vs {}", f(t));
    }
    assert_eq!(
        lagrange6(0.0),
        [0.0, 0.0, 1.0, 0.0, 0.0, 0.0].map(|x: f32| x)
    );
}

#[test]
fn starts_are_positions_in_the_loop() {
    assert_eq!(position(0.0), 0);
    assert_eq!(position(0.5) >> FRAC_BITS, (LEN / 2) as u64);
    assert_eq!(position(1.0), 0, "1 wraps to the start");
    assert!(random_position(u64::MAX) <= POS_MASK);
}

#[test]
fn the_tables_are_band_limited_when_played() {
    // Width 0 (each harmonic one bin), so report 02's measure applies: everything off the harmonics is aliasing.
    let m = Measure::REPORT_02;
    let keys: Vec<u8> = (24..=108).step_by(3).collect();
    let flat: [f32; HARMONICS] = [0.0; HARMONICS];
    for (name, a, bound) in [("saw", saw_db(), -90.0), ("flat", flat, -80.0)] {
        let bank = Bank::uncached(&settings(a, a, 0.0, 1.0));
        let sweep = Sweep::run_keys(&keys, f64::from(SR), &m, |key| {
            let hz = crate::alias::midi_hz(f64::from(key)) as f32;
            play(&bank, hz, 0.0, 0.0, position(0.3), m.fft_len + 4_096).0
        });
        let (worst_hz, worst) = sweep.worst();
        println!(
            "alias, {name} profile, width 0, keys 24-108: worst {worst:.1} dB at {worst_hz:.0} Hz"
        );
        assert!(worst < bound, "{name}: {worst} dB at {worst_hz} Hz");
    }
    // A mid-range note's own measure is far below the worst.
    let bank = Bank::uncached(&settings(saw_db(), saw_db(), 0.0, 1.0));
    let x = play(&bank, 220.0, 0.0, 0.0, 0, m.fft_len + 4_096).0;
    let a = alias_db(&x, 220.0, f64::from(SR), &m);
    println!("alias at 220 Hz: {a:.1} dB");
}

#[test]
fn wide_bands_are_band_limited_too() {
    // Width 25 cents at scale 0: every band is the same number of hertz wide, so report 02's measure applies with
    // the guard widened to cover a band (its cut, `CUT` half-widths, plus the measure's own 8 bins).
    let bank = Bank::uncached(&settings(saw_db(), saw_db(), 25.0, 0.0));
    let w = bank.zones()[0].layout().top - 24.0; // the top band's reach above harmonic 24, in fundamentals
    let mut worst = (0.0, f64::NEG_INFINITY);
    for key in (24..=108).step_by(3) {
        let hz = crate::alias::midi_hz(f64::from(key));
        let bin = f64::from(SR) / FFT_LEN as f64;
        let m = Measure {
            guard_bins: (w * hz / bin).ceil() + 8.0,
            ..Measure::REPORT_02
        };
        let x = play(&bank, hz as f32, 0.0, 0.0, position(0.3), m.fft_len + 4_096).0;
        let a = alias_db(&x, hz, f64::from(SR), &m);
        if a > worst.1 {
            worst = (hz, a);
        }
    }
    println!(
        "alias, saw profile, 25 cents at scale 0, keys 24-108: worst {:.1} dB at {:.0} Hz",
        worst.1, worst.0
    );
    assert!(worst.1 < -80.0, "{worst:?}");
}
