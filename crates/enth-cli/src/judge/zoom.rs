//! The ear zoom: a window's signal through its focus, so a listener hears what the judge scores (`enth phrase judge
//! --listen DIR`). A band focus runs through the listening clips' own band filter (`listen::band`, what `enth
//! audition --band LO-HI` applies). A partial focus has no filter that follows a moving pitch, so it is a short-time
//! mask: the window's FFT length, a quarter of it as the hop, a periodic Hann window for analysis and synthesis (the
//! squared windows sum to 1.5 at that hop, divided out), and every bin outside the partials' bands of the notes
//! sounding at each frame's centre set to zero (with a reference that is not harmonic, the bands of its partials:
//! the window's model, lane JDT). Energy between the harmonics (another instrument, a singer's hiss)
//! is what the mask removes, as the judge leaves it unscored.

use enth_analysis::fft::{FftPath, FftPlanner, hann};

use super::model::Model;
use super::{Grid, Partials, RATE, Voice, Window, frame_layout};
use crate::listen::band::{self, Band};

/// `x` (the window's samples through its channel) through the window's focus.
pub fn focused(w: &Window, x: &[f32]) -> Vec<f32> {
    if let Some(p) = &w.spec.focus.partials {
        return partial_mask(&w.grid, &w.voices, p, w.model.as_deref(), x);
    }
    let mut y = x.to_vec();
    band::apply(
        &mut y,
        Band {
            lo_hz: Some(w.spec.focus.lo_hz),
            hi_hz: Some(w.spec.focus.hi_hz),
        },
        RATE,
    );
    y
}

fn partial_mask(
    grid: &Grid,
    voices: &[Voice],
    p: &Partials,
    model: Option<&Model>,
    x: &[f32],
) -> Vec<f32> {
    let n = grid.n;
    let hop = n / 4;
    let len = x.len();
    let mut planner = FftPlanner::new(FftPath::Scalar);
    let (fwd, inv) = (planner.forward(n), planner.inverse(n));
    let win = hann(n);
    let mut padded = vec![0.0f32; len + 2 * n];
    padded[n..n + len].copy_from_slice(x);
    let mut y = vec![0.0f64; padded.len()];
    let mut scratch_f = fwd.make_scratch();
    let mut scratch_i = inv.make_scratch();
    let zero = scratch_f[0];
    let mut spec = vec![zero; fwd.bins()];
    let mut buf = vec![0.0f32; n];
    let mut out = vec![0.0f32; n];
    let mut start = 0usize;
    while start + n <= padded.len() {
        for i in 0..n {
            buf[i] = padded[start + i] * win[i];
        }
        fwd.forward(&mut buf, &mut spec, &mut scratch_f);
        // The frame's centre in performance seconds (the padding is `n` samples before the window).
        let centre = (grid.start + start + n / 2) as f64 - n as f64;
        let fr = frame_layout(voices, p, model, grid, centre / f64::from(RATE));
        for (b, c) in spec.iter_mut().enumerate() {
            let keep = b >= grid.lo_bin && b <= grid.hi_bin && fr.mask[b - grid.lo_bin];
            if !keep {
                *c = zero;
            }
        }
        inv.inverse(&mut spec, &mut out, &mut scratch_i);
        for i in 0..n {
            y[start + i] += f64::from(out[i]) / n as f64 * f64::from(win[i]);
        }
        start += hop;
    }
    y[n..n + len].iter().map(|v| (v / 1.5) as f32).collect()
}
