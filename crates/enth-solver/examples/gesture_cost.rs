//! Lane HOK's measurement: what a gesture fit costs as the phrase grows, rendering every candidate from frame 0 (as
//! before lane HOK) and resuming kept renders (`enth_render::Renderer`, the fit's `Kept`).
//!
//! The setting is lane MOM's pass test (`crates/enth-cli/tests/gesture.rs`): a `spectrum` oscillator whose harmonic 3
//! hands over to harmonic 4 as macro 1 turns, a noise whose level macro 2 turns, a low-pass; one note; the target is
//! the same patch with the two macros following drawn curves (ten and eight points), and the fit has four marked
//! moments, `enth gesture`'s default settings (120 ms windows, a 50 ms grid, 48 renders per moment, 12 per frame) with
//! the held fit (`--fit held`, the default before lane GFD) and both macros free. For a longer phrase the curves, the
//! moments and the note stretch with it.
//!
//! Each length runs the fit twice on one thread: through an objective that renders every candidate from frame 0, and
//! through `FrameWorker`, which resumes. The two fits must be identical (the run stops if not); the table gives wall
//! time, renders and frames, and the audio seconds each rendered.
//!
//! With `--anchors`, the question of lane HOK's part 2 instead: the 3 s phrase at C3 and G4, and each marked moment
//! fitted again by the match search (`search_with` over two macro axes, `FreeSet::new_with_macros`, the moment's
//! window metric as its objective, the same 48 renders, from the patch's own macro positions) beside the fit's own
//! anchor search: the window distance each reached and how far each landed from the drawn curves.
//!
//! ```text
//! cargo run --release -p enth-solver --example gesture_cost -- [3 6 12] [--anchors]
//! ```
//!
//! Run it under `flock -x /tmp/enth-quiet.lock` when timing matters. Plays no audio and writes no files.
#![allow(
    clippy::disallowed_methods,
    clippy::print_stdout,
    reason = "a measurement tool: it reads the clock for wall time and prints its table"
)]

use std::time::Instant;

use enth_patch::{MacroIndex, Patch, apply_all, wire};
use enth_render::{Control, Controller, Note, Performance, RenderSpec, render};
use enth_solver::gesture::window::{FrameObjective, FrameTarget, FrameWorker, Paused};
use enth_solver::gesture::{Control as Knob, Fit, FitMode, GestureCfg, Job, Moment, fit};
use enth_solver::search::{FreeSet, SearchCfg, search_with};

const MORPH: &[(f64, f64)] = &[
    (0.0, 0.05),
    (0.3, 0.08),
    (0.6, 0.3),
    (0.8, 0.35),
    (1.1, 0.6),
    (1.3, 0.62),
    (1.6, 0.85),
    (1.9, 0.9),
    (2.2, 0.7),
    (2.5, 0.75),
];
const BREATH: &[(f64, f64)] = &[
    (0.0, 0.0),
    (0.25, 0.6),
    (0.5, 0.2),
    (0.9, 0.1),
    (1.4, 0.15),
    (1.8, 0.8),
    (2.1, 0.3),
    (2.5, 0.0),
];
const MOMENTS: &[f64] = &[0.45, 1.0, 1.7, 2.3];

fn patch() -> Patch {
    let mut p = Patch::init();
    let ops = wire::resolve_str(
        &p,
        r#"[{"remove": "osc1"},
            {"add": "spectrum", "id": "spectrum1"},
            {"set": "spectrum1.a", "to": "0 -6 0 off -12 -14"},
            {"set": "spectrum1.b", "to": "0 -6 off 0 -12 -14"},
            {"add": "noise", "id": "noise1", "params": {"level": 0}},
            {"add": "svf", "id": "filter1", "params": {"cutoff": 6000}},
            {"set": "env1.sustain", "to": 100},
            {"route": "macro1 -> spectrum1.morph", "depth": "100%"},
            {"route": "macro2 -> noise1.level", "depth": "30%"}]"#,
    )
    .expect("ops");
    apply_all(&mut p, &ops).expect("apply");
    p
}

fn at(curve: &[(f64, f64)], t: f64) -> f64 {
    if t <= curve[0].0 {
        return curve[0].1;
    }
    for w in curve.windows(2) {
        let ((a, va), (b, vb)) = (w[0], w[1]);
        if t <= b {
            return va + (vb - va) * (t - a) / (b - a);
        }
    }
    curve[curve.len() - 1].1
}

/// The phrase stretched `k` times: the note and the length (3 s at `k` = 1), key `key`.
fn phrase_at(k: f64, key: u8) -> Performance {
    Performance {
        notes: vec![Note::new(key, 0.8, 0.0, 2.6 * k)],
        duration_s: 3.0 * k,
        ..Performance::default()
    }
}

/// The phrase at C3.
fn phrase(k: f64) -> Performance {
    phrase_at(k, 48)
}

/// The target's performance: the macros on the stretched curves, one move per 32-frame segment.
fn target_perf(k: f64) -> Performance {
    target_perf_at(k, 48)
}

fn target_perf_at(k: f64, key: u8) -> Performance {
    let mut p = phrase_at(k, key);
    let seg = 32.0 / 48_000.0;
    let mut t = 0.0;
    while t < p.duration_s {
        for (i, curve) in [MORPH, BREATH].into_iter().enumerate() {
            p.controls.push(Control {
                time_s: t,
                controller: Controller::Macro(MacroIndex::new(i).unwrap()),
                value: at(curve, t / k) as f32,
            });
        }
        t += seg;
    }
    p
}

/// `FrameWorker` without its resumable form: every candidate renders from frame 0.
struct FromZero(FrameWorker);

impl FrameObjective for FromZero {
    fn distances(&mut self, frame: &FrameTarget, candidates: &[Patch]) -> Vec<f64> {
        self.0.distances(frame, candidates)
    }
}

/// `FrameWorker` counting the frames it renders.
struct Counting {
    worker: FrameWorker,
    frames: u64,
    zero: bool,
}

impl FrameObjective for Counting {
    fn distances(&mut self, frame: &FrameTarget, candidates: &[Patch]) -> Vec<f64> {
        self.frames += (frame.span.end * candidates.len()) as u64;
        self.worker.distances(frame, candidates)
    }

    fn resumed(
        &mut self,
        frame: &FrameTarget,
        candidates: &[Patch],
        from: Vec<Option<Paused>>,
        keep: usize,
    ) -> Vec<(f64, Option<Paused>)> {
        if self.zero {
            return self
                .distances(frame, candidates)
                .into_iter()
                .map(|d| (d, None))
                .collect();
        }
        for f in &from {
            let at = f.as_ref().map_or(0, |p| p.renderer.frame());
            let first = f.as_ref().map_or(0, |p| at - p.tail.len());
            let resumes = f.is_some() && first <= frame.span.start;
            self.frames += if resumes {
                frame.span.end.saturating_sub(at) as u64
            } else {
                frame.span.end as u64
            };
        }
        self.worker.resumed(frame, candidates, from, keep)
    }
}

/// Lane HOK's part 2 question: each moment of the 3 s phrase fitted by the fit's own anchor search and by
/// `search_with` over macro axes, with the same renders.
fn anchors() {
    let p = patch();
    let spec = RenderSpec::default();
    // The held fit's own anchor search (its default before lane GFD): what lane HOK measured.
    let cfg = GestureCfg {
        fit: FitMode::Held,
        ..GestureCfg::default()
    };
    let m = |i| MacroIndex::new(i).unwrap();
    let controls = [Knob::Macro(m(0)), Knob::Macro(m(1))];
    let free = FreeSet::new_with_macros(&p, &[], &[m(0), m(1)]).expect("macro axes");
    println!(
        "| key | moment (s) | own: distance | search_with: distance | own: morph, breath off the curve | search_with: morph, breath off the curve |"
    );
    println!("| --- | --- | --- | --- | --- | --- |");
    let (mut own_sum, mut sw_sum, mut n) = (0.0, 0.0, 0.0);
    for key in [48u8, 67] {
        let perf = phrase_at(1.0, key);
        let mut target = render(&p, &target_perf_at(1.0, key), &spec)
            .expect("target")
            .mid();
        target.resize(144_000, 0.0);
        let moments: Vec<Moment> = MOMENTS
            .iter()
            .map(|t| Moment {
                time_s: *t,
                label: None,
            })
            .collect();
        let job = Job {
            patch: &p,
            perf: &perf,
            spec,
            target: &target,
            controls: &controls,
            moments: &moments,
            pins: &[],
            span: (0.0, perf.duration_s),
            cfg: &cfg,
        };
        let own = fit(&job, &mut FrameWorker::new(48_000)).expect("fit");
        for (frame, ff) in own.frames.iter().zip(&own.fits) {
            if frame.moment.is_none() {
                continue;
            }
            let t = frame.time_s;
            let mut worker = FrameWorker::new(48_000);
            let target = &frame.target;
            let mut objective = |c: &Patch| worker.distance(target, c);
            let found = search_with(
                &p,
                &free,
                None,
                &mut objective,
                &SearchCfg {
                    budget: cfg.moment_budget,
                    seed: cfg.seed,
                    ..SearchCfg::default()
                },
                &mut |_| true,
            )
            .expect("search");
            let sw = [
                f64::from(found.best.macros[0].value),
                f64::from(found.best.macros[1].value),
            ];
            let (dm, db) = (at(MORPH, t), at(BREATH, t));
            println!(
                "| {} | {t:.2} | {:.4} | {:.4} | {:.1} %, {:.1} % | {:.1} %, {:.1} % |",
                if key == 48 { "C3" } else { "G4" },
                ff.distance,
                found.distance,
                100.0 * (ff.values[0] - dm).abs(),
                100.0 * (ff.values[1] - db).abs(),
                100.0 * (sw[0] - dm).abs(),
                100.0 * (sw[1] - db).abs(),
            );
            own_sum += ff.distance;
            sw_sum += found.distance;
            n += 1.0;
        }
    }
    println!(
        "mean distance over the moments: own {:.4}, search_with {:.4}",
        own_sum / n,
        sw_sum / n
    );
}

fn main() {
    if std::env::args().any(|a| a == "--anchors") {
        anchors();
        return;
    }
    let lengths: Vec<f64> = std::env::args()
        .skip(1)
        .map(|a| a.parse().expect("phrase lengths in seconds"))
        .collect();
    let lengths = if lengths.is_empty() {
        vec![3.0, 6.0, 12.0]
    } else {
        lengths
    };
    let p = patch();
    let spec = RenderSpec::default();
    // The held fit (the default before lane GFD): its candidates render from frame 0 or resume their own render,
    // which is what this measures; the causal fit continues the fitted curve instead.
    let cfg = GestureCfg {
        fit: FitMode::Held,
        ..GestureCfg::default()
    };
    let controls = [
        Knob::Macro(MacroIndex::new(0).unwrap()),
        Knob::Macro(MacroIndex::new(1).unwrap()),
    ];
    println!(
        "| phrase | frames | renders | from 0: s | resumed: s | speed-up | audio rendered, from 0 / resumed (s) |"
    );
    println!("| --- | --- | --- | --- | --- | --- | --- |");
    for len in lengths {
        let k = len / 3.0;
        let mut target = render(&p, &target_perf(k), &spec).expect("target").mid();
        let perf = phrase(k);
        target.resize((perf.duration_s * 48_000.0).round() as usize, 0.0);
        let moments: Vec<Moment> = MOMENTS
            .iter()
            .map(|t| Moment {
                time_s: t * k,
                label: None,
            })
            .collect();
        let job = Job {
            patch: &p,
            perf: &perf,
            spec,
            target: &target,
            controls: &controls,
            moments: &moments,
            pins: &[],
            span: (0.0, perf.duration_s),
            cfg: &cfg,
        };
        let run = |zero: bool| -> (Fit, f64, u64) {
            let mut o = Counting {
                worker: FrameWorker::new(48_000),
                frames: 0,
                zero,
            };
            let t0 = Instant::now();
            let f = fit(&job, &mut o).expect("fit");
            (f, t0.elapsed().as_secs_f64(), o.frames)
        };
        let (a, ta, fa) = run(true);
        let (b, tb, fb) = run(false);
        assert_eq!(a.fits, b.fits, "{len} s: the fits differ");
        assert_eq!(a.renders, b.renders);
        // The plain objective too (no counting wrapper), for the record.
        let plain = fit(&job, &mut FromZero(FrameWorker::new(48_000))).expect("fit");
        assert_eq!(plain.fits, a.fits, "{len} s: the plain objective differs");
        println!(
            "| {len} s | {} | {} | {ta:.1} | {tb:.1} | {:.2}x | {:.0} / {:.0} |",
            a.fits.len(),
            a.renders,
            ta / tb,
            fa as f64 / 48_000.0,
            fb as f64 / 48_000.0
        );
    }
}
