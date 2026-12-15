//! What a simplification costs: the curves played (dense and simplified) measured window by window against the
//! target, the descriptors whose distance to the target grew most, and the refinement that adds points back until
//! the judged distance is within a bound.

use super::curve;
use super::window::{DescMeter, Descriptor, FrameTarget, FrameWorker, WindowDesc};

/// A render measured at every frame's window.
#[derive(Clone, Debug, PartialEq)]
pub struct Measured {
    /// The window metric against the target, per frame.
    pub distances: Vec<f64>,
    /// The descriptors, per frame.
    pub descs: Vec<WindowDesc>,
}

/// Measure a render (`mid`, sample 0 at the performance's time 0) at every frame's window: the window metric
/// against the frame's target, and the descriptors with the harmonics of `f0s[i]`.
#[must_use]
pub fn measure(
    mid: &[f32],
    frames: &[FrameTarget],
    f0s: &[Option<f64>],
    worker: &mut FrameWorker,
    meter: &mut DescMeter,
) -> Measured {
    let mut distances = Vec::with_capacity(frames.len());
    let mut descs = Vec::with_capacity(frames.len());
    for (i, f) in frames.iter().enumerate() {
        let (s, e) = (f.span.start.min(mid.len()), f.span.end.min(mid.len()));
        let x = &mid[s..e];
        distances.push(worker.distance_of(&f.features, x));
        descs.push(meter.measure(x, f0s.get(i).copied().flatten()));
    }
    Measured { distances, descs }
}

/// How far one descriptor of a window is from the target in the dense and the simplified version.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Growth {
    /// The descriptor.
    pub descriptor: Descriptor,
    /// `|dense − target|` in its unit.
    pub dense_off: f64,
    /// `|simplified − target|`.
    pub simplified_off: f64,
}

impl Growth {
    /// How much further the simplified version is: `simplified_off − dense_off` (negative: closer).
    #[must_use]
    pub fn growth(&self) -> f64 {
        self.simplified_off - self.dense_off
    }
}

/// Every descriptor heard in the target's window ([`WindowDesc::heard`]) that the other two have, with its distance
/// to the target in each version, the largest growth first (ties in descriptor order).
#[must_use]
pub fn growths(target: &WindowDesc, dense: &WindowDesc, simplified: &WindowDesc) -> Vec<Growth> {
    let mut out: Vec<Growth> = target
        .heard()
        .into_iter()
        .filter_map(|(d, t)| {
            let (a, b) = (dense.get(d)?, simplified.get(d)?);
            Some(Growth {
                descriptor: d,
                dense_off: (a - t).abs(),
                simplified_off: (b - t).abs(),
            })
        })
        .collect();
    out.sort_by(|a, b| {
        b.growth()
            .total_cmp(&a.growth())
            .then(a.descriptor.cmp(&b.descriptor))
    });
    out
}

/// One descriptor's loss over the whole phrase.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DescriptorLoss {
    /// The descriptor.
    pub descriptor: Descriptor,
    /// The largest growth over the windows, in its unit.
    pub max_growth: f64,
    /// Where (the frame's time), seconds.
    pub at_s: f64,
    /// The mean growth over the windows that have it.
    pub mean_growth: f64,
    /// The mean `|dense − target|`.
    pub dense_off: f64,
    /// The mean `|simplified − target|`.
    pub simplified_off: f64,
}

/// Each descriptor's loss over the phrase, the largest growth first.
#[must_use]
pub fn by_descriptor(
    times: &[f64],
    target: &[WindowDesc],
    dense: &[WindowDesc],
    simplified: &[WindowDesc],
) -> Vec<DescriptorLoss> {
    let mut acc: Vec<(Descriptor, f64, f64, f64, f64, f64, usize)> = Vec::new();
    for (i, t) in target.iter().enumerate() {
        let (Some(d), Some(s)) = (dense.get(i), simplified.get(i)) else {
            continue;
        };
        for g in growths(t, d, s) {
            let at = times.get(i).copied().unwrap_or(0.0);
            match acc.iter_mut().find(|a| a.0 == g.descriptor) {
                Some(a) => {
                    if g.growth() > a.1 {
                        a.1 = g.growth();
                        a.2 = at;
                    }
                    a.3 += g.growth();
                    a.4 += g.dense_off;
                    a.5 += g.simplified_off;
                    a.6 += 1;
                }
                None => acc.push((
                    g.descriptor,
                    g.growth(),
                    at,
                    g.growth(),
                    g.dense_off,
                    g.simplified_off,
                    1,
                )),
            }
        }
    }
    let mut out: Vec<DescriptorLoss> = acc
        .into_iter()
        .map(|(d, max, at, sum, doff, soff, n)| DescriptorLoss {
            descriptor: d,
            max_growth: max,
            at_s: at,
            mean_growth: sum / n as f64,
            dense_off: doff / n as f64,
            simplified_off: soff / n as f64,
        })
        .collect();
    out.sort_by(|a, b| {
        b.max_growth
            .total_cmp(&a.max_growth)
            .then(a.descriptor.cmp(&b.descriptor))
    });
    out
}

/// Add points back until no window's judged distance grows by more than `max_loss` over the dense curve's, or no
/// point can be added (every control at its cap, or nothing left to add near the worst window), or `max_rounds`
/// rounds. `kept[c]` are control `c`'s kept frame indices (ascending), `curves[c]` its dense curve over `times`;
/// `dense_d` the dense version's distance per frame; `simplified_d(kept)` renders the simplified curves and returns
/// their distance per frame. Returns the last distances and the rounds run.
///
/// Each round takes the frame whose distance grew most and, among the frames within `reach_s` of it and the controls
/// not at their cap, adds the point where a simplified curve is farthest from its dense curve.
#[allow(
    clippy::too_many_arguments,
    reason = "a plain function of the curves, the caps and the bound; a struct would only rename them"
)]
pub fn refine(
    times: &[f64],
    curves: &[Vec<f64>],
    kept: &mut [Vec<usize>],
    caps: &[Option<usize>],
    dense_d: &[f64],
    max_loss: f64,
    reach_s: f64,
    max_rounds: usize,
    simplified_d: &mut dyn FnMut(&[Vec<usize>]) -> Vec<f64>,
) -> (Vec<f64>, usize) {
    let mut d = simplified_d(kept);
    let mut rounds = 0;
    while rounds < max_rounds {
        let worst = (0..d.len().min(dense_d.len()))
            .map(|j| (j, d[j] - dense_d[j]))
            .filter(|(_, g)| *g > max_loss)
            .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)));
        let Some((j, _)) = worst else { break };
        let mut pick: Option<(usize, usize, f64)> = None;
        for (c, curve) in curves.iter().enumerate() {
            if caps
                .get(c)
                .copied()
                .flatten()
                .is_some_and(|cap| kept[c].len() >= cap)
            {
                continue;
            }
            let err = curve::errors(times, curve, &kept[c]);
            for (k, e) in err.iter().enumerate() {
                if (times[k] - times[j]).abs() > reach_s || kept[c].binary_search(&k).is_ok() {
                    continue;
                }
                if e.abs() > 1e-9 && pick.is_none_or(|(_, _, b)| e.abs() > b) {
                    pick = Some((c, k, e.abs()));
                }
            }
        }
        let Some((c, k, _)) = pick else { break };
        curve::insert(&mut kept[c], k);
        d = simplified_d(kept);
        rounds += 1;
    }
    (d, rounds)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(level: f64, h: &[f64]) -> WindowDesc {
        WindowDesc {
            level_db: level,
            centroid_hz: 400.0,
            harmonics_db: h.to_vec(),
            between_db: Some(-80.0),
            beside_db: Vec::new(),
        }
    }

    #[test]
    fn growth_names_the_descriptor_that_moved_away() {
        let t = w(-20.0, &[-10.0, -30.0]);
        let d = w(-20.5, &[-10.0, -31.0]);
        let s = w(-20.5, &[-10.0, -36.0]);
        let g = growths(&t, &d, &s);
        assert_eq!(g[0].descriptor, Descriptor::Harmonic(2));
        assert!((g[0].growth() - 5.0).abs() < 1e-12);
        let by = by_descriptor(&[0.5], &[t], &[d], &[s]);
        assert_eq!(by[0].descriptor, Descriptor::Harmonic(2));
        assert!((by[0].at_s - 0.5).abs() < 1e-12);
    }

    #[test]
    fn refinement_adds_the_point_the_worst_window_needs() {
        let times: Vec<f64> = (0..5).map(f64::from).collect();
        let curve = vec![0.0, 0.5, 1.0, 1.0, 1.0];
        let mut kept = vec![vec![0, 4]];
        let dense = vec![0.0; 5];
        // A fake judge: the distance at a frame is the simplified curve's error there.
        let mut judge = |k: &[Vec<usize>]| -> Vec<f64> {
            curve::errors(&times, &curve, &k[0])
                .iter()
                .map(|e| e.abs())
                .collect()
        };
        let (d, rounds) = refine(
            &times,
            core::slice::from_ref(&curve),
            &mut kept,
            &[None],
            &dense,
            0.1,
            0.5,
            8,
            &mut judge,
        );
        assert_eq!(kept[0], vec![0, 2, 4]);
        assert_eq!(rounds, 1);
        assert!(d.iter().all(|v| *v <= 0.1));
        // At its cap nothing is added.
        let mut capped = vec![vec![0, 4]];
        let (_, rounds) = refine(
            &times,
            core::slice::from_ref(&curve),
            &mut capped,
            &[Some(2)],
            &dense,
            0.1,
            0.5,
            8,
            &mut judge,
        );
        assert_eq!((capped[0].clone(), rounds), (vec![0, 4], 0));
    }
}
