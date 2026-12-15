//! The slew maths against its closed form, at 44.1, 48 and 96 kHz (lane LAG). The engine-level tests (host blocks,
//! a macro through a lag, no allocation) are in `tests/lag.rs`.

use super::*;
use crate::module::NoteState;
use enth_patch::ModuleKind;
use enth_patch::catalogue::LagScope;

const RATES: [f32; 3] = [44_100.0, 48_000.0, 96_000.0];
const TIMES: [f32; 7] = [1.0, 5.0, 25.0, 100.0, 333.0, 2_000.0, 10_000.0];

/// One segment in ms.
fn seg_ms(sr: f32) -> f64 {
    SEG as f64 * 1000.0 / f64::from(sr)
}

struct Rig {
    values: Vec<f32>,
    cur: Vec<[f32; MAX_VOICES]>,
    gcur: Vec<f32>,
    notes: NoteState,
    lag: Lag,
}

impl Rig {
    fn new(sr: f32, set: &[(LagParam, f32)]) -> Self {
        let mut values = ModuleKind::Lag.defaults();
        for &(p, v) in set {
            values[p.index()] = v;
        }
        Self {
            cur: values.iter().map(|&v| [v; MAX_VOICES]).collect(),
            gcur: values.clone(),
            lag: Lag::new(&values, &PrepareCfg::new(sr)),
            values,
            notes: NoteState::new(),
        }
    }

    /// Set a parameter's segment value (as a route or automation would), for every voice and the global table.
    fn set(&mut self, p: LagParam, v: f32) {
        self.cur[p.index()] = [v; MAX_VOICES];
        self.gcur[p.index()] = v;
    }

    fn start_voice(&mut self, voice: usize) {
        let params = VoiceParams::from_slices(&self.values, &self.cur, &self.cur);
        self.lag.start_voice(&VoiceStart {
            voice,
            seed: 1,
            module_key: 0xABCD,
            note_index: 0,
            notes: &self.notes,
            params,
        });
    }

    fn tick_voice(&mut self, voice: usize) -> f32 {
        let params = VoiceParams::from_slices(&self.values, &self.cur, &self.cur);
        let mut out = [0.0; MAX_VOICES];
        VoiceModulator::tick(
            &mut self.lag,
            &mut VoiceModCx {
                voices: &[voice],
                notes: &self.notes,
                params,
                tempo_bpm: 120.0,
                out: &mut out,
            },
        );
        out[voice]
    }

    fn reset_global(&mut self) {
        let params = GlobalParams::from_slices(&self.values, &self.gcur, &self.gcur);
        self.lag.reset(&GlobalStart {
            seed: 1,
            module_key: 0xABCD,
            params,
        });
    }

    fn tick_global(&mut self) -> f32 {
        let params = GlobalParams::from_slices(&self.values, &self.gcur, &self.gcur);
        GlobalModulator::tick(
            &mut self.lag,
            &mut GlobalModCx {
                params,
                tempo_bpm: 120.0,
            },
        )
    }
}

/// A voice lag at `input` 0 (started there), then the input set to `to`; the outputs of the next `n` segments.
fn step_response(sr: f32, set: &[(LagParam, f32)], to: f32, n: usize) -> Vec<f32> {
    let mut rig = Rig::new(sr, set);
    rig.start_voice(0);
    assert_eq!(rig.tick_voice(0), 0.0);
    rig.set(LagParam::Input, to);
    (0..n).map(|_| rig.tick_voice(0)).collect()
}

/// The segments a full-range move takes: `ceil(time / segment)` (a time of a whole number of segments, 100 ms at
/// 48 kHz, is that number, whatever the rounding of the division).
fn segments_to_arrive(time: f32, sr: f32) -> usize {
    (f64::from(time) / seg_ms(sr) - 1e-9).ceil() as usize
}

#[test]
fn a_linear_rise_is_the_straight_line_of_its_closed_form_and_arrives_within_one_segment() {
    for sr in RATES {
        for rise in TIMES {
            let n = segments_to_arrive(rise, sr);
            let out = step_response(sr, &[(LagParam::Rise, rise)], 100.0, n + 3);
            for (k, &y) in out.iter().enumerate() {
                // y_k = min(1, (k + 1) · segment / rise), the value at the end of segment k.
                let want = ((k + 1) as f64 * seg_ms(sr) / f64::from(rise)).min(1.0);
                assert!(
                    (f64::from(y) - want).abs() < 1e-6,
                    "{sr} Hz, rise {rise} ms, segment {k}: {y} against {want}"
                );
            }
            // It arrives exactly, at the end of segment n − 1: n segments after the step, within one of `rise`.
            let arrived = out.iter().position(|&y| y == 1.0).expect("it arrives") + 1;
            assert_eq!(arrived, n, "{sr} Hz, rise {rise} ms");
            let late = arrived as f64 * seg_ms(sr) - f64::from(rise);
            assert!(late > -1e-9 && late < seg_ms(sr), "{late} ms late");
            assert!(out[n..].iter().all(|&y| y == 1.0), "it stays");
        }
    }
}

#[test]
fn a_linear_fall_takes_fall_and_a_smaller_step_takes_less() {
    for sr in RATES {
        // Settled at 100 %, the input drops to 0: `fall` (40 ms), not `rise` (5 ms).
        let mut rig = Rig::new(
            sr,
            &[
                (LagParam::Input, 100.0),
                (LagParam::Rise, 5.0),
                (LagParam::Fall, 40.0),
            ],
        );
        rig.start_voice(0);
        assert_eq!(rig.tick_voice(0), 1.0, "starts at its input");
        rig.set(LagParam::Input, 0.0);
        let out: Vec<f32> = (0..200).map(|_| rig.tick_voice(0)).collect();
        let arrived = out.iter().position(|&y| y == 0.0).unwrap() + 1;
        assert_eq!(arrived, segments_to_arrive(40.0, sr), "{sr} Hz");
        // A step of 30 % takes 30 % of the rise time (within a segment).
        let out = step_response(sr, &[(LagParam::Rise, 200.0)], 30.0, 400);
        let arrived = out.iter().position(|&y| y == 0.3).unwrap() + 1;
        let t = arrived as f64 * seg_ms(sr);
        assert!(t > 60.0 - 1e-9 && t < 60.0 + seg_ms(sr), "{sr} Hz: {t} ms");
    }
}

#[test]
fn an_exponential_step_follows_its_closed_form_and_is_within_60_db_at_its_time() {
    for sr in RATES {
        for rise in TIMES {
            let set = [
                (LagParam::Rise, rise),
                (LagParam::Shape, LagShape::Exponential.index() as f32),
            ];
            let n = segments_to_arrive(rise, sr);
            let out = step_response(sr, &set, 100.0, n + 2);
            // y_k = 1 − a^(k+1), a = 1000^(−segment / rise): a one-pole with τ = rise / ln 1000.
            let a = libm::pow(1000.0, -seg_ms(sr) / f64::from(rise));
            for (k, &y) in out.iter().enumerate() {
                let want = 1.0 - libm::pow(a, (k + 1) as f64);
                if want > 1.0 - SNAP {
                    break;
                }
                assert!(
                    (f64::from(y) - want).abs() < 1e-6,
                    "{sr} Hz, rise {rise} ms, segment {k}: {y} against {want}"
                );
            }
            // The first segment end within 0.1 % of the target is n segments after the step: within one of `rise`.
            let within = out.iter().position(|&y| 1.0 - f64::from(y) <= 1e-3 + 1e-7);
            assert_eq!(within.map(|k| k + 1), Some(n), "{sr} Hz, rise {rise} ms");
        }
    }
}

#[test]
fn an_exponential_step_of_any_size_takes_the_same_time_and_settles_exactly() {
    let sr = 48_000.0;
    let set = [
        (LagParam::Rise, 50.0),
        (LagParam::Fall, 80.0),
        (LagParam::Shape, LagShape::Exponential.index() as f32),
    ];
    for to in [10.0f32, 55.0, 100.0] {
        let out = step_response(sr, &set, to, 2_000);
        let target = to / 100.0;
        let within = out
            .iter()
            .position(|&y| f64::from(target - y) <= 1e-3 * f64::from(target) + 1e-7)
            .unwrap();
        assert_eq!(within + 1, segments_to_arrive(50.0, sr), "a step to {to} %");
        // It snaps to the input's exact value and holds it: no subnormal tail.
        assert_eq!(*out.last().unwrap(), target);
    }
    // Falling back to 0 uses `fall` and lands on exactly 0.
    let mut rig = Rig::new(sr, &set);
    rig.start_voice(0);
    rig.set(LagParam::Input, 100.0);
    for _ in 0..5_000 {
        rig.tick_voice(0);
    }
    rig.set(LagParam::Input, 0.0);
    let out: Vec<f32> = (0..5_000).map(|_| rig.tick_voice(0)).collect();
    let within = out
        .iter()
        .position(|&y| f64::from(y) <= 1e-3 + 1e-7)
        .unwrap();
    assert_eq!(within + 1, segments_to_arrive(80.0, sr));
    assert_eq!(*out.last().unwrap(), 0.0);
    assert_eq!(VoiceModulator::subnormals(&rig.lag), 0);
}

#[test]
fn a_modulated_time_changes_the_speed_and_never_the_value() {
    let sr = 48_000.0;
    let mut rig = Rig::new(sr, &[(LagParam::Rise, 100.0)]);
    rig.start_voice(0);
    rig.tick_voice(0);
    rig.set(LagParam::Input, 100.0);
    let a: Vec<f32> = (0..20).map(|_| rig.tick_voice(0)).collect();
    // Halve the rise time mid-ramp: the next step is twice as large, from where it was.
    rig.set(LagParam::Rise, 50.0);
    let b = rig.tick_voice(0);
    let step = seg_ms(sr) / 100.0;
    assert!((f64::from(a[19] - a[18]) - step).abs() < 1e-6);
    assert!((f64::from(b - a[19]) - 2.0 * step).abs() < 1e-6);
}

#[test]
fn start_input_or_zero_and_the_bipolar_output() {
    let sr = 48_000.0;
    let zero = LagStart::Zero.index() as f32;
    let bipolar = Polarity::Bipolar.index() as f32;
    // `input`: the first segment is the input itself.
    let mut rig = Rig::new(sr, &[(LagParam::Input, 70.0)]);
    rig.start_voice(3);
    assert_eq!(rig.tick_voice(3), 0.7);
    // `zero`: from 0, one step of a full-range 100 ms rise per segment.
    let mut rig = Rig::new(sr, &[(LagParam::Input, 70.0), (LagParam::Start, zero)]);
    rig.start_voice(3);
    let first = rig.tick_voice(3);
    assert!(
        (f64::from(first) - seg_ms(sr) / 100.0).abs() < 1e-6,
        "{first}"
    );
    // A fresh voice restarts it; ticking again without a restart does not.
    let second = rig.tick_voice(3);
    assert!(second > first);
    rig.start_voice(3);
    assert_eq!(rig.tick_voice(3), first);
    // Bipolar: 50 % is 0; `zero` starts at an output of 0 (the middle) and the input's ends are -1 and +1.
    let mut rig = Rig::new(
        sr,
        &[
            (LagParam::Input, 100.0),
            (LagParam::Start, zero),
            (LagParam::Polarity, bipolar),
            (LagParam::Rise, 1.0),
        ],
    );
    rig.start_voice(0);
    assert_eq!(
        rig.tick_voice(0),
        1.0,
        "a 1 ms rise from the middle arrives in one segment"
    );
    rig.set(LagParam::Input, 50.0);
    rig.set(LagParam::Fall, 1.0);
    assert_eq!(rig.tick_voice(0), 0.0);
    rig.set(LagParam::Input, 0.0);
    assert_eq!(rig.tick_voice(0), -1.0);
}

#[test]
fn a_global_lag_follows_the_same_law_and_restarts_only_at_reset() {
    for sr in RATES {
        let global = LagScope::Global.index() as f32;
        let mut rig = Rig::new(sr, &[(LagParam::Scope, global), (LagParam::Rise, 25.0)]);
        rig.reset_global();
        assert_eq!(rig.tick_global(), 0.0);
        rig.set(LagParam::Input, 100.0);
        let n = segments_to_arrive(25.0, sr);
        let out: Vec<f32> = (0..n + 2).map(|_| rig.tick_global()).collect();
        assert_eq!(out.iter().position(|&y| y == 1.0).map(|k| k + 1), Some(n));
        // A reset starts it at its input again (start = input).
        rig.reset_global();
        assert_eq!(rig.tick_global(), 1.0);
    }
}

#[test]
fn a_copy_continues_where_the_original_was() {
    let sr = 48_000.0;
    let set = [
        (LagParam::Rise, 300.0),
        (LagParam::Shape, LagShape::Exponential.index() as f32),
    ];
    let mut rig = Rig::new(sr, &set);
    rig.start_voice(5);
    rig.tick_voice(5);
    rig.set(LagParam::Input, 100.0);
    for _ in 0..30 {
        rig.tick_voice(5);
    }
    let mut copy = Lag::new(&rig.values, &PrepareCfg::new(sr));
    VoiceModulator::copy_state_from(&mut copy, &rig.lag);
    let cloned = rig.lag.clone();
    let a: Vec<f32> = (0..50).map(|_| rig.tick_voice(5)).collect();
    rig.lag = copy;
    let b: Vec<f32> = (0..50).map(|_| rig.tick_voice(5)).collect();
    rig.lag = cloned;
    let c: Vec<f32> = (0..50).map(|_| rig.tick_voice(5)).collect();
    assert_eq!(a, b);
    assert_eq!(a, c);
}
