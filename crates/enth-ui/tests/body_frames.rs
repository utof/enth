//! Frame time while painting the harmonic bars (lane UIB), through a real session and engine: the editor in a raw
//! egui context the way the plugin's window runs it (pump, frame, drain), the engine's blocks rendered between frames
//! by hand. A `pad`'s levels are structural, and lane PAD measured its table build at 30 to 90 ms; a stroke that sent
//! one edit a frame would build a table a frame on the editor's thread (docs/editor.md, "Card bodies").
//!
//! The assertions are deterministic (which frames send a plan, what the history holds); the wall-clock times are
//! printed for the report (`cargo test -p enth-ui --test body_frames -- --nocapture`), never asserted: the debug
//! build draws the editor unoptimised (the engine and the DSP are built with optimisations in every profile).
#![allow(
    clippy::disallowed_methods,
    reason = "a test: it reads the starters from content/starters and times frames with the wall clock for the report"
)]

use std::path::Path;
use std::time::{Duration, Instant};

use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, ViewportId};
use enth_patch::{ParamAddr, Patch};
use enth_session::{Activation, Session};
use enth_ui::Theme;
use enth_ui::editor::Editor;
use enth_ui::editor::cards::ids;

fn starter(name: &str) -> Patch {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../content/starters")
        .join(format!("{name}.patch.json"));
    let text = std::fs::read_to_string(&path).unwrap();
    enth_patch::file::load(&text).unwrap().patch
}

/// The editor over an active session; the engine lives in `render`.
struct Rig {
    ctx: egui::Context,
    theme: Theme,
    editor: Editor,
    session: Session,
    render: Box<dyn FnMut(usize)>,
    time: f64,
}

impl Rig {
    fn new(patch: Patch) -> Rig {
        let theme = Theme::dark();
        let ctx = egui::Context::default();
        theme.apply(&ctx);
        let mut session = Session::new(patch);
        let mut engine = session
            .activate(Activation {
                sample_rate: 48_000.0,
                offline: false,
            })
            .expect("activates");
        let render = Box::new(move |n: usize| {
            let (mut l, mut r) = ([0.0f32; 64], [0.0f32; 64]);
            for _ in 0..n {
                engine.process(&mut l, &mut r, &[]);
            }
        });
        let mut editor = Editor::new(&theme);
        editor.open(&session, &theme);
        Rig {
            ctx,
            theme,
            editor,
            session,
            render,
            time: 0.0,
        }
    }

    /// One editor frame with `events`; returns how long the frame took (draw, apply, and any plan built on the way).
    fn frame(&mut self, events: Vec<Event>) -> Duration {
        self.time += 1.0 / 60.0;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                self.theme.size.window.default,
            )),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let Rig {
            editor,
            session,
            theme,
            ..
        } = self;
        let start = Instant::now();
        let mut output = self.ctx.run_ui(input, |ui| {
            let down = ui.input(|i| i.pointer.any_down());
            session.pump();
            editor.frame(ui, theme, session, down);
        });
        let took = start.elapsed();
        output.textures_delta.clear();
        let _ = &output.viewport_output[&ViewportId::ROOT];
        self.session.drain_requests().for_each(drop);
        took
    }

    /// A block of audio (about 5 ms at 48 kHz): the audio thread takes the plans the editor sent.
    fn audio(&mut self) {
        (self.render)(4);
    }

    fn bar(&self, a: &str) -> Rect {
        let addr: ParamAddr = a.parse().unwrap();
        self.ctx
            .read_response(ids::param(&addr))
            .unwrap_or_else(|| panic!("{a} is drawn"))
            .rect
    }
}

fn moved(at: Pos2) -> Event {
    Event::PointerMoved(at)
}

fn button(at: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn millis(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn summary(label: &str, times: &[Duration]) -> String {
    let mut ms: Vec<f64> = times.iter().copied().map(millis).collect();
    ms.sort_by(f64::total_cmp);
    let median = ms[ms.len() / 2];
    format!(
        "{label}: {} frames, median {median:.1} ms, max {:.1} ms",
        ms.len(),
        ms[ms.len() - 1]
    )
}

/// One stroke over `module`'s profile A, from harmonic 1 to 24, one bar a frame, with a block of audio between
/// frames; returns the frame times of the stroke (press to release) and the epochs (plans sent) before and after.
fn paint(rig: &mut Rig, module: &str) -> (Vec<Duration>, u64, u64) {
    let first = rig.bar(&format!("{module}.a1"));
    let last = rig.bar(&format!("{module}.a24"));
    let y = |i: usize| first.bottom() - first.height() * (0.2 + 0.6 * (i % 2) as f32);
    let x = |i: usize| first.center().x + (last.center().x - first.center().x) * i as f32 / 23.0;
    let start = Pos2::new(x(0), y(0));
    rig.frame(vec![moved(start)]);
    rig.audio();
    let epoch = rig.session.status().epoch;
    let mut times = vec![rig.frame(vec![button(start, true)])];
    for i in 1..24 {
        rig.audio();
        times.push(rig.frame(vec![moved(Pos2::new(x(i), y(i)))]));
    }
    rig.audio();
    let end = Pos2::new(x(23), y(23));
    times.push(rig.frame(vec![button(end, false)]));
    rig.audio();
    rig.frame(Vec::new());
    (times, epoch, rig.session.status().epoch)
}

fn idle(rig: &mut Rig, n: usize) -> Vec<Duration> {
    (0..n)
        .map(|_| {
            rig.audio();
            rig.frame(Vec::new())
        })
        .collect()
}

#[test]
fn painting_the_bars_of_a_pad_and_a_spectrum() {
    // The starters are read from disk (another lane may change them): the first module of the kind in each.
    for (name, kind) in [
        ("choir-pad", enth_patch::ModuleKind::Pad),
        ("morph-lead", enth_patch::ModuleKind::Spectrum),
    ] {
        let patch = starter(name);
        let Some((_, m)) = patch.modules().find(|(_, m)| m.kind == kind) else {
            panic!("{name} holds no {kind:?}: pick another starter for this measure");
        };
        let module = &m.id.as_str().to_owned();
        let mut rig = Rig::new(patch.clone());
        for _ in 0..6 {
            rig.audio();
            rig.frame(Vec::new());
        }
        let quiet = idle(&mut rig, 24);
        let (times, before, after) = paint(&mut rig, module);
        println!("{module}: {}", summary("idle", &quiet));
        println!("{module}: {}", summary("painting", &times));
        println!("{module}: plans sent by the stroke: {}", after - before);
        // The stroke is one undo step, whatever the plans: a SetParam per bar it changed (a bar already at the
        // painted level is left alone).
        let changed = (1..=24)
            .filter(|k| {
                let a: ParamAddr = format!("{module}.a{k}").parse().unwrap();
                patch.value(&a) != rig.session.patch().value(&a)
            })
            .count();
        let step = rig.session.history().next_undo().expect("the stroke");
        assert!(changed > 0, "{module}: the stroke painted");
        assert_eq!(
            step.forward.len(),
            changed,
            "{module}: a SetParam per bar it changed: {step:?}"
        );
        assert!(rig.session.undo().unwrap());
        assert!(enth_patch::canon::identical(&patch, rig.session.patch()));
    }
}
