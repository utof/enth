//! Moments picked automatically, when the musician marks none: the frames where the target's descriptors turn most.
//!
//! The target is measured every [`STEP_S`] over the span ([`super::window::WindowDesc`]: level, centroid, the
//! harmonics of the note, the level between them). Each descriptor is scaled by its own range over the span (at
//! least [`FLOOR_DB`] dB or [`FLOOR_OCT`] octaves, so a descriptor that hardly moves is not blown up), and the frames
//! are picked the way [`super::curve::simplify`] picks points: from the span's two ends, the frame farthest from the
//! straight line between its kept neighbours first, in all descriptors at once (the Euclidean norm of the scaled
//! departures). Those are the frames where the sound departs most from a straight glide: the turning points a
//! musician would mark. Each comes with the descriptors that depart most there, in their own units, as the reason.

use super::window::{DescMeter, Descriptor, Span, WindowDesc};

/// The step of the descriptor track, seconds.
pub const STEP_S: f64 = 0.02;
/// The smallest range a dB descriptor is scaled by.
pub const FLOOR_DB: f64 = 3.0;
/// The smallest range the centroid is scaled by, octaves.
pub const FLOOR_OCT: f64 = 0.15;

/// A moment picked automatically.
#[derive(Clone, Debug, PartialEq)]
pub struct AutoMoment {
    /// Seconds.
    pub time_s: f64,
    /// How far the target departs there from the line between its neighbours, in scaled units (larger first).
    pub departure: f64,
    /// The descriptors that depart most there: `(descriptor, departure in its unit)`, the largest first (at most 3).
    pub why: Vec<(Descriptor, f64)>,
}

/// The target's descriptors every [`STEP_S`] over `span` (seconds), each over a window of `window` frames.
#[must_use]
pub fn track(
    target: &[f32],
    sample_rate: u32,
    span: (f64, f64),
    window: usize,
    f0_at: &dyn Fn(f64) -> Option<f64>,
) -> Vec<(f64, WindowDesc)> {
    let mut meter = DescMeter::new(sample_rate);
    let (lo, hi) = (span.0.min(span.1), span.0.max(span.1));
    let steps = ((hi - lo) / STEP_S).floor() as usize;
    (0..=steps)
        .map(|k| {
            let t = lo + k as f64 * STEP_S;
            let s = Span::around(t, window, target.len(), sample_rate);
            (t, meter.measure(&target[s.start..s.end], f0_at(t)))
        })
        .collect()
}

/// Pick up to `count` moments from a descriptor track (see the [module docs](self)), in time order. Fewer when the
/// track has fewer interior frames, or when no frame departs from the line at all.
#[must_use]
pub fn pick(track: &[(f64, WindowDesc)], count: usize) -> Vec<AutoMoment> {
    let n = track.len();
    if n < 3 || count == 0 {
        return Vec::new();
    }
    // The descriptors every frame has, and each one's scale.
    let keys: Vec<Descriptor> = track[0]
        .1
        .values()
        .into_iter()
        .map(|(d, _)| d)
        .filter(|d| track.iter().all(|(_, w)| w.get(*d).is_some()))
        .collect();
    let rows: Vec<Vec<f64>> = track
        .iter()
        .map(|(_, w)| keys.iter().map(|d| w.get(*d).unwrap_or(0.0)).collect())
        .collect();
    let scales: Vec<f64> = keys
        .iter()
        .enumerate()
        .map(|(k, d)| {
            let (lo, hi) = rows
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), r| {
                    (a.min(r[k]), b.max(r[k]))
                });
            let floor = if *d == Descriptor::Centroid {
                FLOOR_OCT
            } else {
                FLOOR_DB
            };
            (hi - lo).max(floor)
        })
        .collect();
    let times: Vec<f64> = track.iter().map(|(t, _)| *t).collect();
    let mut kept: Vec<usize> = vec![0, n - 1];
    let mut out = Vec::new();
    while out.len() < count {
        let mut best: Option<(usize, f64, Vec<f64>)> = None;
        for j in 0..n {
            if kept.binary_search(&j).is_ok() {
                continue;
            }
            let i = kept.partition_point(|&k| k < j);
            let (a, b) = (kept[i - 1], kept[i]);
            let r = (times[j] - times[a]) / (times[b] - times[a]);
            let dep: Vec<f64> = (0..keys.len())
                .map(|k| rows[j][k] - (rows[a][k] + (rows[b][k] - rows[a][k]) * r))
                .collect();
            let norm = dep
                .iter()
                .zip(&scales)
                .map(|(d, s)| (d / s) * (d / s))
                .sum::<f64>()
                .sqrt();
            if best.as_ref().is_none_or(|(_, b, _)| norm > *b) {
                best = Some((j, norm, dep));
            }
        }
        let Some((j, norm, dep)) = best else { break };
        if norm <= 1e-9 {
            break;
        }
        let mut why: Vec<(Descriptor, f64, f64)> = keys
            .iter()
            .zip(&dep)
            .zip(&scales)
            .map(|((d, v), s)| (*d, *v, (v / s).abs()))
            .collect();
        why.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)));
        out.push(AutoMoment {
            time_s: times[j],
            departure: norm,
            why: why.into_iter().take(3).map(|(d, v, _)| (d, v)).collect(),
        });
        let at = kept.partition_point(|&k| k < j);
        kept.insert(at, j);
    }
    out.sort_by(|a, b| a.time_s.total_cmp(&b.time_s));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desc(level: f64, h3: f64) -> WindowDesc {
        WindowDesc {
            level_db: level,
            centroid_hz: 500.0,
            harmonics_db: vec![-10.0, -20.0, h3],
            between_db: Some(-90.0),
            beside_db: Vec::new(),
        }
    }

    #[test]
    fn the_turning_point_is_picked_with_its_reason() {
        // Harmonic 3 rises until 0.5 s, then holds: the turn is at 0.5 s.
        let track: Vec<(f64, WindowDesc)> = (0..=10)
            .map(|k| {
                let t = f64::from(k) / 10.0;
                (t, desc(-20.0, -40.0 + 20.0 * t.min(0.5) * 2.0))
            })
            .collect();
        let picked = pick(&track, 1);
        assert_eq!(picked.len(), 1);
        assert!((picked[0].time_s - 0.5).abs() < 1e-9, "{picked:?}");
        assert_eq!(picked[0].why[0].0, Descriptor::Harmonic(3));
        assert!(picked[0].why[0].1 > 0.0);
        // A flat track has no turning point.
        let flat: Vec<(f64, WindowDesc)> =
            (0..5).map(|k| (f64::from(k), desc(-20.0, -30.0))).collect();
        assert_eq!(pick(&flat, 3), Vec::new());
    }
}
