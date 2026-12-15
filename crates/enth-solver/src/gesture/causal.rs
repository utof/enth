//! **The causal fit** (lane GFT, 2026-12-15; [`super::FitMode::Causal`], the default since lane GFD): the frames in
//! time order, every candidate the performance as it will be played up to its window's end.
//!
//! # What a candidate plays
//!
//! The curve already fitted, frames `0..k`, then a ramp from frame `k − 1`'s setting to the candidate's at frame
//! `k`'s time, then what comes after: in the first pass nothing (the candidate's setting holds), in each later pass
//! ([`super::GestureCfg::sweeps`], 3 by default) ramps on to the settings the pass before gave the frames after `k`.
//! A window is centred on its frame, so half of it lies after the frame: the first pass guesses that half (a hold,
//! which a fast move breaks), the later ones see it as the dense curve will play it, and the passes settle like a
//! Gauss-Seidel sweep. The interpolation is the performance's own ([`steps`]): a jump at time 0 to the first frame's
//! setting, then a straight line from each frame's setting to the next one's, stepped at every 32-frame segment
//! boundary strictly between them and landing on each frame's setting at its time. That is how `enth gesture` plays
//! its dense curve (`dense.perf.json`) and its simplified one (the same rule between the kept points), so the fitted
//! curve and the played one agree: a macro's chosen curve plays the same steps, bit for bit, as the dense performance
//! up to each frame (a test in `enth-cli` checks). A parameter control moves by automation during the fit (its plain
//! value at each step) and plays through a carrier macro afterwards: the same positions, up to the carrier's rounding
//! and smoothing.
//!
//! # Why it is linear
//!
//! Every candidate of frame `k` plays the same events up to frame `k − 1`'s time, so all of them continue one paused
//! render ([`enth_render::Renderer`], lane HOK): the chosen curve's render, paused just after frame `k − 1`'s move,
//! with the mid signal before the pause (a window reaches back that far). A candidate renders from that pause to its
//! window's end (a hop and half a window), and after the frame is chosen the paused render is carried forward to
//! just after frame `k`'s move (one hop). The renders grow with the phrase times the passes, not with its square.
//! What still grows with the phrase is the renderer's check of the past: each continuation hands it the whole
//! performance so far, and it compares a digest of every earlier event.
//!
//! # The search
//!
//! Each frame is searched as [`super`]'s frames are ([`super::search_frame`]). In the first pass the first frame and
//! the marked moments are anchors (a coarse grid and CMA-ES within the moment budget: the first frame has nothing
//! before it to start from), the others get the frame budget from the frame before, with the line through the two
//! frames before carried on as a second start. In a later pass every frame gets the frame budget from the pass
//! before's setting, with the frame before (this pass's) as a second start. Pins fix a control at their frame as in
//! the held fit. There is no propagation: a later frame cannot change an earlier one without changing every render
//! after it (the next pass is how a later frame's news reaches an earlier one).
//!
//! # Determinism
//!
//! The frames in a fixed order, CMA-ES streams from `derive(seed, pass · frames + frame + 1)`, every batch scored
//! by the caller's objective by index, the chosen render carried forward on one thread: the same fit for any pool
//! size.

use enth_dsp::util::rng::derive;
use enth_render::{Automation, Control as Move, Controller, Performance, Renderer};

use super::window::{FrameObjective, Paused};
use super::{
    Control, Fit, FrameFit, FrameSearch, GestureError, Job, STEP_ANCHOR, STEP_FRAME, frames,
    search_frame,
};

/// The engine's segment in frames: a ramp steps at its boundaries (as `enth gesture`'s performance moves do).
pub const SEG_FRAMES: u64 = 32;

/// The steps that play one control's points `(seconds, position)` (ascending times) as `enth gesture`'s performance
/// moves do: a jump at time 0 to the first point's position, then a straight ramp from each point to the next,
/// sampled at every [`SEG_FRAMES`] boundary strictly after the earlier point's frame and before the later point's
/// time, then the later point's own position at its time. `grid` is what the engine receives for a position (a
/// macro's `f32`, a parameter's plain value); a step equal to the one before it is left out, as is a point that its
/// ramp's last step already reached. Nothing at or after `until_s`. The rule is `enth-cli`'s `perf::control_moves`
/// applied to `gesture`'s moves (a jump, then ramps), step for step.
#[must_use]
pub fn steps(
    points: &[(f64, f64)],
    until_s: f64,
    sample_rate: u32,
    grid: &dyn Fn(f64) -> f32,
) -> Vec<(f64, f32)> {
    let sr = f64::from(sample_rate);
    let mut out = Vec::new();
    let Some(&(_, first)) = points.first() else {
        return out;
    };
    // The jump at 0.
    let mut played = grid(first);
    if 0.0 < until_s {
        out.push((0.0, played));
    }
    let (mut t0, mut v0) = (0.0f64, first);
    for (i, &(t, v)) in points.iter().enumerate() {
        if i == 0 && t <= 0.0 {
            continue;
        }
        let span = t - t0;
        if span > 0.0 {
            let mut b = ((t0 * sr).round() as u64 / SEG_FRAMES + 1) * SEG_FRAMES;
            loop {
                let at = b as f64 / sr;
                if at >= t || at >= until_s {
                    break;
                }
                let g = grid(v0 + (v - v0) * (at - t0) / span);
                if g.to_bits() != played.to_bits() {
                    played = g;
                    out.push((at, g));
                }
                b += SEG_FRAMES;
            }
        }
        let g = grid(v);
        if t < until_s && played.to_bits() != g.to_bits() {
            out.push((t, g));
        }
        played = g;
        (t0, v0) = (t, v);
    }
    out
}

/// `job`'s performance cut at `until_s`, with every control playing its points: the settings `values[j]` at
/// `times[j]` for the frames fitted so far, then `x` at `times[values.len()]`, then `ahead` (the previous sweep's
/// settings of the frames after it) at the times after ([`steps`]). A macro moves by [`Move`]s, a parameter by
/// [`Automation`] of its plain value; each control's steps follow `job.perf`'s own, in control order.
fn performance(
    job: &Job<'_>,
    times: &[f64],
    values: &[Vec<f64>],
    x: &[f64],
    ahead: &[Vec<f64>],
    until_s: f64,
) -> Performance {
    let mut perf = job.perf.clone();
    perf.duration_s = until_s;
    let sr = job.spec.sample_rate;
    for (c, control) in job.controls.iter().enumerate() {
        let points: Vec<(f64, f64)> = values
            .iter()
            .map(|v| v[c])
            .chain(core::iter::once(x[c]))
            .chain(ahead.iter().map(|v| v[c]))
            .zip(times)
            .map(|(v, t)| (*t, v.clamp(0.0, 1.0)))
            .collect();
        match control {
            Control::Macro(i) => {
                for (time_s, value) in steps(&points, until_s, sr, &|v| v as f32) {
                    perf.controls.push(Move {
                        time_s,
                        controller: Controller::Macro(*i),
                        value,
                    });
                }
            }
            Control::Param(addr) => {
                let grid = |u: f64| control.plain(job.patch, u).unwrap_or(0.0);
                for (time_s, value) in steps(&points, until_s, sr, &grid) {
                    perf.automation.push(Automation {
                        time_s,
                        addr: addr.clone(),
                        value,
                    });
                }
            }
        }
    }
    perf
}

/// The causal fit (see the [module docs](self)).
pub(super) fn fit(job: &Job<'_>, objective: &mut dyn FrameObjective) -> Result<Fit, GestureError> {
    let frames = frames(job)?;
    let n = job.controls.len();
    let sr = f64::from(job.spec.sample_rate);
    let times: Vec<f64> = frames.iter().map(|f| f.time_s).collect();
    // The render is paused just after each frame's own move (its frame, plus one): every step of the next ramp lies
    // after it.
    let pause = |k: usize| (times[k] * sr).round() as usize + 1;
    // The mid signal kept before the pause: as far back as the next frame's window starts.
    let keep = (1..frames.len())
        .map(|k| pause(k - 1).saturating_sub(frames[k].target.span.start))
        .max()
        .unwrap_or(0);
    let start: Vec<f64> = job
        .controls
        .iter()
        .map(|c| c.position(job.patch).unwrap_or(0.5))
        .collect();
    let sweeps = job.cfg.sweeps.max(1);
    let mut before: Option<Vec<Vec<f64>>> = None;
    let mut fits: Vec<FrameFit> = Vec::new();
    let mut frame_renders = vec![0usize; frames.len()];
    let (mut renders, mut path_frames) = (0usize, 0u64);
    for sweep in 0..sweeps {
        let renderer =
            Renderer::new(job.patch, &job.spec).map_err(|e| GestureError::Render(e.to_string()))?;
        let mut path = Paused {
            renderer,
            tail: Vec::new(),
        };
        let mut values: Vec<Vec<f64>> = Vec::with_capacity(frames.len());
        fits = Vec::with_capacity(frames.len());
        for (k, f) in frames.iter().enumerate() {
            let mut fixed = vec![None; n];
            for &p in &f.pins {
                let pin = &job.pins[p];
                fixed[pin.control] = Some(pin.value);
            }
            // The first sweep searches the first frame and the moments as anchors; a later sweep starts every
            // frame from the sweep before.
            let anchor = before.is_none() && (k == 0 || f.moment.is_some());
            let warm = match &before {
                Some(b) => b[k].clone(),
                None => values.last().cloned().unwrap_or_else(|| start.clone()),
            };
            let mut extra: Vec<Vec<f64>> = Vec::new();
            if before.is_some() {
                // The frame before, as this sweep set it.
                extra.extend(values.last().cloned());
            } else if !anchor && k >= 2 {
                // The line through the two frames before, carried on to this one.
                let (a, b) = (&values[k - 2], &values[k - 1]);
                let r = (times[k] - times[k - 1]) / (times[k - 1] - times[k - 2]);
                extra.push(
                    a.iter()
                        .zip(b)
                        .map(|(p, q)| (q + (q - p) * r).clamp(0.0, 1.0))
                        .collect(),
                );
            }
            let s = FrameSearch {
                warm: &warm,
                fixed: &fixed,
                extra: &extra,
                anchor,
                budget: if anchor {
                    job.cfg.moment_budget
                } else {
                    job.cfg.frame_budget
                },
                step: if anchor { STEP_ANCHOR } else { STEP_FRAME },
                seed: derive(job.cfg.seed, (sweep * frames.len() + k) as u64 + 1),
            };
            // The frames after this one as the sweep before set them: what the window sees after the frame.
            let ahead: &[Vec<f64>] = before.as_ref().map_or(&[], |b| &b[k + 1..]);
            // Every candidate lasts to its window's end (and at least to where the render is paused).
            let until_s = f.target.span.end.max(path.renderer.frame()) as f64 / sr;
            let (x, d, d0, r) = {
                let mut eval = |xs: &[Vec<f64>]| -> Result<Vec<f64>, GestureError> {
                    let perfs: Vec<Performance> = xs
                        .iter()
                        .map(|x| performance(job, &times, &values, x, ahead, until_s))
                        .collect();
                    Ok(objective.continued(&f.target, job.patch, &path, &perfs))
                };
                search_frame(n, &s, &mut eval)?
            };
            renders += r;
            frame_renders[k] += r;
            // Carry the chosen curve's render forward to just after this frame's move.
            let perf = performance(job, &times, &values, &x, ahead, until_s);
            let Paused {
                mut renderer,
                mut tail,
            } = path;
            let out = renderer
                .play_until(&perf, pause(k))
                .map_err(|e| GestureError::Render(e.to_string()))?;
            path_frames += out.left.len() as u64;
            tail.extend(out.mid());
            let cut = tail.len().saturating_sub(keep);
            tail.drain(..cut);
            path = Paused { renderer, tail };
            fits.push(FrameFit {
                time_s: f.time_s,
                moment: f.moment,
                pins: f.pins.clone(),
                values: x.clone(),
                distance: d,
                start_distance: d0,
                renders: frame_renders[k],
            });
            values.push(x);
        }
        before = Some(values);
    }
    Ok(Fit {
        frames,
        fits,
        renders,
        path_frames,
    })
}
