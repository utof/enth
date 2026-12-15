//! Curves: a control's values at the fitted frames, joined by straight lines, and their simplification to a few
//! points.
//!
//! **The simplification** is Ramer–Douglas–Peucker (U. Ramer, "An iterative procedure for the polygonal
//! approximation of plane curves", 1972; D. Douglas and T. Peucker, 1973) with two changes that suit automation: the
//! error is the **vertical** distance (the value the control would be off by at that time, not the distance in a
//! mixed time–value plane), and points are added **farthest first over the whole curve** (not segment by segment),
//! so stopping early at a point cap keeps the most important points. Points the caller forces (pins, the curve's
//! ends) are kept from the start. With no cap the result is the set the recursive form keeps for the same bound up to
//! ties: both stop when every dropped point is within the bound of the line through its kept neighbours.

/// A piecewise-linear curve's value at `t`: linear between the points (`times` ascending), the first value before
/// the first point and the last after the last.
#[must_use]
pub fn value_at(times: &[f64], values: &[f64], t: f64) -> f64 {
    let Some(&first) = values.first() else {
        return 0.0;
    };
    let i = times.partition_point(|x| *x <= t);
    if i == 0 {
        return first;
    }
    let (t0, v0) = (times[i - 1], values[i - 1]);
    match (times.get(i), values.get(i)) {
        (Some(&t1), Some(&v1)) if t1 > t0 => v0 + (v1 - v0) * (t - t0) / (t1 - t0),
        _ => v0,
    }
}

/// The value of the curve through the `kept` points of a dense curve at dense point `j`.
fn kept_value(times: &[f64], values: &[f64], kept: &[usize], j: usize) -> f64 {
    let i = kept.partition_point(|&k| k <= j);
    if i == 0 {
        return values[kept[0]];
    }
    let a = kept[i - 1];
    match kept.get(i) {
        Some(&b) if times[b] > times[a] => {
            values[a] + (values[b] - values[a]) * (times[j] - times[a]) / (times[b] - times[a])
        }
        _ => values[a],
    }
}

/// The simplified curve's error at every dense point: `simplified − dense`, in the curve's units.
#[must_use]
pub fn errors(times: &[f64], values: &[f64], kept: &[usize]) -> Vec<f64> {
    if kept.is_empty() {
        return vec![0.0; values.len()];
    }
    (0..values.len())
        .map(|j| kept_value(times, values, kept, j) - values[j])
        .collect()
}

/// Simplify a dense curve (`times` ascending, one value each) to the fewest points that keep every dense point
/// within `tolerance` of the simplified curve, keeping `forced` (indices) and the two ends, adding at most up to
/// `cap` points in all (the forced ones count; a cap below them keeps them all). Returns the kept indices,
/// ascending. See the [module docs](self) for the method.
#[must_use]
pub fn simplify(
    times: &[f64],
    values: &[f64],
    forced: &[usize],
    tolerance: f64,
    cap: Option<usize>,
) -> Vec<usize> {
    let n = values.len().min(times.len());
    if n == 0 {
        return Vec::new();
    }
    let mut kept: Vec<usize> = forced.iter().copied().filter(|&i| i < n).collect();
    kept.push(0);
    kept.push(n - 1);
    kept.sort_unstable();
    kept.dedup();
    loop {
        if cap.is_some_and(|c| kept.len() >= c) {
            break;
        }
        let mut worst: Option<(usize, f64)> = None;
        for j in 0..n {
            if kept.binary_search(&j).is_ok() {
                continue;
            }
            let e = (kept_value(times, values, &kept, j) - values[j]).abs();
            if worst.is_none_or(|(_, w)| e > w) {
                worst = Some((j, e));
            }
        }
        match worst {
            Some((j, e)) if e > tolerance => {
                let at = kept.partition_point(|&k| k < j);
                kept.insert(at, j);
            }
            _ => break,
        }
    }
    kept
}

/// Add dense point `j` to a kept set (ascending); false if it was there.
pub fn insert(kept: &mut Vec<usize>, j: usize) -> bool {
    match kept.binary_search(&j) {
        Ok(_) => false,
        Err(at) => {
            kept.insert(at, j);
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_keeps_its_ends_and_a_corner_is_found() {
        let times: Vec<f64> = (0..11).map(|i| f64::from(i) / 10.0).collect();
        let line: Vec<f64> = times.iter().map(|t| 0.2 + 0.5 * t).collect();
        assert_eq!(simplify(&times, &line, &[], 1e-9, None), vec![0, 10]);
        let corner: Vec<f64> = times
            .iter()
            .map(|t| if *t <= 0.3 { *t } else { 0.3 })
            .collect();
        assert_eq!(simplify(&times, &corner, &[], 1e-6, None), vec![0, 3, 10]);
        let e = errors(&times, &corner, &[0, 3, 10]);
        assert!(e.iter().all(|x| x.abs() < 1e-12), "{e:?}");
    }

    #[test]
    fn forced_points_stay_and_the_cap_keeps_the_farthest_first() {
        let times: Vec<f64> = (0..9).map(f64::from).collect();
        let v = [0.0, 1.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0];
        assert_eq!(
            simplify(&times, &v, &[], 0.01, None),
            vec![0, 1, 2, 4, 5, 6, 8]
        );
        assert_eq!(simplify(&times, &v, &[], 0.01, Some(3)), vec![0, 1, 8]);
        assert_eq!(simplify(&times, &v, &[7], 0.6, None), vec![0, 1, 2, 7, 8]);
        assert_eq!(simplify(&times, &v, &[], 0.6, None), vec![0, 1, 2, 8]);
    }

    #[test]
    fn values_hold_outside_the_points() {
        let t = [1.0, 2.0];
        let v = [3.0, 5.0];
        assert_eq!(value_at(&t, &v, 0.0), 3.0);
        assert_eq!(value_at(&t, &v, 1.5), 4.0);
        assert_eq!(value_at(&t, &v, 9.0), 5.0);
        assert_eq!(value_at(&[], &[], 1.0), 0.0);
    }
}
