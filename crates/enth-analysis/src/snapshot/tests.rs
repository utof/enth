use super::*;
use crate::test_signals::{SR, white_noise};

/// Partials `(ratio to f0, level dB, phase in turns)` on `f0`, `seconds` long, at amplitude `amp` for 0 dB.
fn partials(f0: f64, list: &[(f64, f64)], amp: f64, seconds: f64) -> Vec<f32> {
    let n = (seconds * SR) as usize;
    (0..n)
        .map(|i| {
            let t = i as f64 / SR;
            list.iter()
                .enumerate()
                .map(|(j, &(r, db))| {
                    amp * libm::pow(10.0, db / 20.0)
                        * libm::sin(2.0 * PI * (f0 * r * t + 0.137 * j as f64))
                })
                .sum::<f64>() as f32
        })
        .collect()
}

/// Harmonics `1 … levels.len()` at `levels` dB (`None`: off).
fn series(f0: f64, levels: &[Option<f64>], seconds: f64) -> Vec<f32> {
    let list: Vec<(f64, f64)> = levels
        .iter()
        .enumerate()
        .filter_map(|(i, l)| l.map(|db| ((i + 1) as f64, db)))
        .collect();
    partials(f0, &list, 0.2, seconds)
}

fn rel_db(s: &Snapshot, k: usize) -> f64 {
    amp_db(s.harmonics[k - 1].amp, s.loudest())
}

const CHOIR: [Option<f64>; 8] = [
    Some(0.0),
    Some(-6.0),
    Some(-9.5),
    None,
    Some(-12.0),
    Some(-20.0),
    Some(-40.0),
    Some(-55.0),
];

#[test]
fn a_harmonic_series_reads_back_its_levels_at_two_pitches() {
    for f0 in [130.8128, 391.9954] {
        let x = series(f0, &CHOIR, 0.25);
        let s = snapshot(&x, SR, &Cfg::default()).unwrap();
        assert_eq!(s.from, PitchFrom::Yin);
        assert!(cents(s.f0_hz, f0).abs() < 0.05, "{f0}: {}", s.f0_hz);
        let mut worst = 0.0f64;
        for (i, l) in CHOIR.iter().enumerate() {
            let h = &s.harmonics[i];
            match l {
                Some(db) => {
                    assert_eq!(h.status, Status::Tracks, "{f0} h{}: {h:?}", i + 1);
                    let err = (rel_db(&s, i + 1) - db).abs();
                    worst = worst.max(err);
                    assert!(
                        err < if *db > -45.0 { 0.02 } else { 0.2 },
                        "{f0} h{}: {err}",
                        i + 1
                    );
                    assert!(h.cents_off.unwrap().abs() < 0.5, "{h:?}");
                }
                None => assert_eq!(h.status, Status::BelowNoise, "{f0} h{}: {h:?}", i + 1),
            }
        }
        for h in &s.harmonics[CHOIR.len()..] {
            assert!(
                matches!(h.status, Status::BelowNoise | Status::AboveBand),
                "{h:?}"
            );
        }
        assert!(s.grid_share > 0.999, "{}", s.grid_share);
        assert!(s.other.is_none());
        assert!(s.hnr_db().unwrap() > 60.0, "{:?}", s.hnr_db());
        println!(
            "{f0} Hz: worst level error {worst:.4} dB, f0 {:.3} ct",
            cents(s.f0_hz, f0)
        );
    }
}

#[test]
fn harmonics_under_noise_and_a_sensible_noise_estimate() {
    let f0 = 220.0;
    let levels: Vec<Option<f64>> = (1..=12)
        .map(|k| Some(-20.0 * libm::log10(f64::from(k))))
        .collect();
    let mut x = series(f0, &levels, 0.3);
    let sigma = 0.01;
    // white_noise draws uniformly in ±amp: variance amp² / 3.
    let amp = sigma * 3f64.sqrt();
    for (v, n) in x.iter_mut().zip(white_noise(SR, amp, 0.3, 7)) {
        *v += n;
    }
    let s = snapshot(&x, SR, &Cfg::default()).unwrap();
    assert!(cents(s.f0_hz, f0).abs() < 0.5, "{}", s.f0_hz);
    // The noise's power in a band one harmonic wide: σ² · f0 / (rate / 2).
    let want = sigma * sigma * f0 / (SR / 2.0);
    let loud = 0.2;
    let mut noise_sum = 0.0;
    for (i, l) in levels.iter().enumerate() {
        let h = &s.harmonics[i];
        let db = l.unwrap();
        let a = loud * libm::pow(10.0, db / 20.0);
        let snr = power_db(0.5 * a * a, want);
        assert_eq!(h.status, Status::Tracks, "h{}: {h:?}", i + 1);
        let err = (rel_db(&s, i + 1) - db).abs();
        // The bound follows the harmonic's own signal-to-noise ratio in its band.
        let bound = if snr > 30.0 { 0.1 } else { 0.5 };
        assert!(
            err < bound,
            "h{} ({snr:.1} dB over the noise): {err}",
            i + 1
        );
        let noise_err = power_db(h.noise_power, want);
        noise_sum += noise_err;
        assert!(
            noise_err.abs() < 2.0,
            "h{}: noise {noise_err:+.2} dB",
            i + 1
        );
    }
    let mean = noise_sum / levels.len() as f64;
    println!("noise: mean error {mean:+.3} dB over 12 bands");
    assert!(mean.abs() < 0.5, "{mean}");
    // Above harmonic 12 there is only the noise.
    for h in &s.harmonics[12..] {
        assert!(
            matches!(h.status, Status::BelowNoise | Status::AboveBand),
            "{h:?}"
        );
    }
    let hnr = s.hnr_db().unwrap();
    let harmonic: f64 = levels
        .iter()
        .map(|l| {
            let a = loud * libm::pow(10.0, l.unwrap() / 20.0);
            0.5 * a * a
        })
        .sum();
    let in_bands = want
        * s.harmonics
            .iter()
            .filter(|h| h.status != Status::AboveBand)
            .count() as f64;
    assert!((hnr - power_db(harmonic, in_bands)).abs() < 1.0, "{hnr}");
}

#[test]
fn an_inharmonic_glass_is_not_forced_onto_a_grid() {
    // The wine-glass ratios (Csound's modal table): 1, 2.32, 4.25, 6.63, 9.38.
    let glass = [
        (1.0, 0.0),
        (2.32, -4.0),
        (4.25, -8.0),
        (6.63, -14.0),
        (9.38, -20.0),
    ];
    let x = partials(523.25, &glass, 0.2, 0.25);
    let s = snapshot(&x, SR, &Cfg::default()).unwrap();
    // Read against the lowest partial (YIN's reading, if any, approximates the partials by a sparse series of a low
    // fundamental): only the first partial tracks.
    assert!(cents(s.f0_hz, 523.25).abs() < 1.0, "{s:#?}");
    let tracking = s
        .harmonics
        .iter()
        .filter(|h| h.status == Status::Tracks)
        .count();
    assert_eq!(tracking, 1, "{s:#?}");
    assert!(s.grid_share < 0.75, "{}", s.grid_share);
    println!(
        "glass: from {:?}, re-read from {:?}, grid share {:.3}",
        s.from, s.reread_from_hz, s.grid_share
    );
    // Given the right fundamental, only the first partial tracks and the rest are off the grid.
    let s = snapshot(
        &x,
        SR,
        &Cfg {
            f0_hz: Some(523.25),
            ..Cfg::default()
        },
    )
    .unwrap();
    let tracking: Vec<usize> = s
        .harmonics
        .iter()
        .filter(|h| h.status == Status::Tracks)
        .map(|h| h.k)
        .collect();
    assert_eq!(tracking, vec![1], "{s:#?}");
    assert!(s.grid_share < 0.75, "{}", s.grid_share);
    let off: Vec<f64> = s
        .peaks
        .iter()
        .filter(|p| p.place == Place::Off)
        .map(|p| p.hz / 523.25)
        .collect();
    for (r, _) in &glass[1..] {
        assert!(off.iter().any(|o| (o - r).abs() < 0.001), "{r}: {off:?}");
    }
}

#[test]
fn a_detuned_harmonic_is_flagged_off_pitch() {
    let f0 = 196.0;
    let mut list: Vec<(f64, f64)> = (1..=6)
        .map(|k| (f64::from(k), -3.0 * f64::from(k)))
        .collect();
    list[3].0 *= libm::exp2(40.0 / 1200.0);
    let x = partials(f0, &list, 0.2, 0.3);
    let s = snapshot(&x, SR, &Cfg::default()).unwrap();
    assert_eq!(
        s.harmonics[3].status,
        Status::OffPitch,
        "{:?}",
        s.harmonics[3]
    );
    assert!((s.harmonics[3].cents_off.unwrap() - 40.0).abs() < 1.0);
    // A tolerance of 50 ct keeps it.
    let s = snapshot(
        &x,
        SR,
        &Cfg {
            tolerance_ct: 50.0,
            ..Cfg::default()
        },
    )
    .unwrap();
    assert_eq!(s.harmonics[3].status, Status::Tracks);
}

#[test]
fn a_second_instrument_is_named() {
    let a = series(
        130.8128,
        &[Some(0.0), Some(-6.0), Some(-10.0), Some(-14.0)],
        0.3,
    );
    // A weaker tone a tritone and two octaves up (not on the first's grid).
    let b = partials(369.99, &[(1.0, -6.0), (2.0, -12.0), (3.0, -16.0)], 0.2, 0.3);
    let x: Vec<f32> = a.iter().zip(&b).map(|(p, q)| p + q).collect();
    let s = snapshot(&x, SR, &Cfg::default()).unwrap();
    assert!(cents(s.f0_hz, 130.8128).abs() < 1.0, "{}", s.f0_hz);
    let o = s.other.as_ref().expect("a second series");
    assert!(cents(o.tonal.f0_hz, 369.99).abs() < 5.0, "{o:?}");
    assert!(o.share > 0.15 && o.share < 0.5, "{o:?}");
    assert!(s.grid_share < 0.85, "{}", s.grid_share);
}

#[test]
fn errors_and_a_given_pitch() {
    assert_eq!(
        snapshot(&[0.1; 100], SR, &Cfg::default()),
        Err(Error::TooShort(100))
    );
    assert_eq!(
        snapshot(&[0.0; 4096], SR, &Cfg::default()),
        Err(Error::Silent)
    );
    let x = series(261.63, &CHOIR, 0.2);
    let bad = Cfg {
        f0_hz: Some(5.0),
        ..Cfg::default()
    };
    assert_eq!(snapshot(&x, SR, &bad), Err(Error::BadPitch));
    // A given pitch a few cents off is refined onto the harmonics.
    let given = Cfg {
        f0_hz: Some(261.63 * libm::exp2(8.0 / 1200.0)),
        ..Cfg::default()
    };
    let s = snapshot(&x, SR, &given).unwrap();
    assert_eq!(s.from, PitchFrom::Given);
    assert!(cents(s.f0_hz, 261.63).abs() < 0.05, "{}", s.f0_hz);
    // The same input gives the same snapshot.
    assert_eq!(snapshot(&x, SR, &given).unwrap(), s);
}
