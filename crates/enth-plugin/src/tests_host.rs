//! In-process host tests (lane PL): the real [`Enth`] driven through fake nice-plug contexts, the way nice-plug's
//! CLAP wrapper drives it, so the shell's audio block is tested without building a bundle.
//!
//! [`Host`] activates the plugin, loads state through the persistent fields, and renders a schedule of host events
//! in host blocks of any size. Like nice-plug with `SAMPLE_ACCURATE_AUTOMATION = true`, it splits a block at every
//! parameter change and sets the parameter before the slice; notes go in with timings relative to the slice; a
//! reset is called before the block it falls in. It records what the plugin sent back (`NOTE_END`s with absolute
//! frames, voice-capacity reports, background tasks) and, like the wrapper, hands the plugin a `HostRequests` at
//! construction that counts the rescan and dirty-marking requests (lane FK2's fork patches 6 and 8).
//!
//! The renders are compared with `enth_render` (what `enth render` runs) for the same patch and an equivalent
//! performance, bit for bit: slot automation (the CLI automates the slot's target with `from_norm` of the host
//! value), macros and the mod wheel (`controls`), the monitor bypass (the CLI renders the patch with the
//! `time_based` effects disabled), a zero-length note, a CLAP reset, and event floods past the event list.

use std::cell::Cell;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use enth_engine::{EventKind, NoteKey};
use enth_patch::{MacroIndex, ParamAddr, Patch, SlotIndex};
use enth_render::{
    Automation, Bend, Control, Controller, Note, NotePitch, Performance, RenderSpec, bend_semitones,
};
use enth_session::HostParam;
use nice_plug::context::process::SendEventError;
use nice_plug::midi::{Channel, Key, NoteEvent, VoiceID};
use nice_plug::params::InternalParamMut;
use nice_plug::prelude::*;

use crate::{Enth, Task};

type Ev = NoteEvent<()>;

const SR: u32 = 48_000;
/// The plugin-level golden patch: two oscillators into a filter with an LFO, a reverb, macro 1 on osc1's level,
/// slot 1 on filter1.cutoff, slot 2 on filter1.resonance.
const GOLDEN: &str = include_str!("../../../tools/test-host/golden/enth-plugin.patch.json");

/// The fake `ProcessContext`: one slice's input events, and everything the plugin sends back.
#[derive(Default)]
struct Ctx {
    input: VecDeque<Ev>,
    /// (slice start in absolute frames, event) of every `try_send_event`.
    sent: Vec<(u64, Ev)>,
    slice_start: u64,
    transport: Option<Transport>,
    capacities: std::cell::RefCell<Vec<u32>>,
    /// Background tasks scheduled (`execute_background`: the pump).
    background: Cell<u32>,
}

impl ProcessContext<Enth> for Ctx {
    fn plugin_api(&self) -> PluginApi {
        PluginApi::Clap
    }

    fn execute_background(&self, task: Task) {
        assert_eq!(task, Task::Pump);
        self.background.set(self.background.get() + 1);
    }

    fn execute_gui(&self, _task: Task) {
        panic!("process() must never schedule GUI work");
    }

    fn transport(&self) -> &Transport {
        self.transport.as_ref().expect("set by the host")
    }

    fn next_event(&mut self) -> Option<Ev> {
        self.input.pop_front()
    }

    fn try_send_event(&mut self, event: Ev) -> Result<(), (Ev, SendEventError)> {
        self.sent.push((self.slice_start, event));
        Ok(())
    }

    fn set_latency_samples(&self, _samples: u32) {}

    fn request_restart(&self) {}

    fn request_param_info_rescan(&self) {
        panic!(
            "process() must never request a rescan (design.md §4): the shell asks through HostRequests"
        );
    }

    fn set_current_voice_capacity(&self, capacity: u32) {
        self.capacities.borrow_mut().push(capacity);
    }
}

/// The fork's `HostRequests` (patches 6 and 8), counting what the plugin asks for. The wrapper would perform each
/// on the host's main thread.
#[derive(Default)]
struct Requests {
    rescans: AtomicU32,
    dirty: AtomicU32,
}

impl nice_plug::context::host::HostRequestsInner for Requests {
    fn mark_dirty(&self) {
        self.dirty.fetch_add(1, Ordering::SeqCst);
    }

    fn request_param_info_rescan(&self) {
        self.rescans.fetch_add(1, Ordering::SeqCst);
    }
}

/// The fake `ActivateContext`.
#[derive(Default)]
struct ActCtx {
    capacities: std::cell::RefCell<Vec<u32>>,
}

impl ActivateContext<Enth> for ActCtx {
    fn plugin_api(&self) -> PluginApi {
        PluginApi::Clap
    }

    fn execute(&self, _task: Task) {}

    fn set_latency_samples(&self, _samples: u32) {}

    fn set_current_voice_capacity(&self, capacity: u32) {
        self.capacities.borrow_mut().push(capacity);
    }
}

/// One host event at an absolute frame.
#[derive(Clone, Debug)]
enum HostEvent {
    Note(Ev),
    Param(HostParam, f32),
    Reset,
    /// The host's transport reports this tempo from the block that starts at this frame on (lane TMP): like a
    /// parameter change it splits the block, because the host gives one tempo per block.
    Tempo(f64),
    /// The host's transport is playing (or stopped) from the block that starts at this frame on (lane PB); it splits
    /// the block like a tempo.
    Playing(bool),
}

#[derive(Clone, Debug)]
struct At {
    frame: u64,
    event: HostEvent,
}

fn at(frame: u64, event: HostEvent) -> At {
    At { frame, event }
}

fn on(frame: u64, key: u8, id: i32, velocity: f32) -> At {
    at(
        frame,
        HostEvent::Note(NoteEvent::NoteOn {
            timing: 0,
            voice_id: VoiceID::ID(id),
            channel: Channel::Number(0),
            key: Key::Number(key),
            velocity,
        }),
    )
}

fn off(frame: u64, key: u8, id: i32) -> At {
    at(
        frame,
        HostEvent::Note(NoteEvent::NoteOff {
            timing: 0,
            voice_id: VoiceID::ID(id),
            channel: Channel::Number(0),
            key: Key::Number(key),
            velocity: 0.0,
        }),
    )
}

fn with_timing(e: &Ev, timing: u32) -> Ev {
    let mut e = *e;
    match &mut e {
        NoteEvent::NoteOn { timing: t, .. }
        | NoteEvent::NoteOff { timing: t, .. }
        | NoteEvent::Choke { timing: t, .. }
        | NoteEvent::PolyModulation { timing: t, .. }
        | NoteEvent::PolyTuning { timing: t, .. }
        | NoteEvent::MidiPitchBend { timing: t, .. }
        | NoteEvent::MidiCC { timing: t, .. } => *t = timing,
        other => panic!("not used here: {other:?}"),
    }
    e
}

struct Host {
    plugin: Enth,
    ctx: Ctx,
    act: ActCtx,
    requests: Arc<Requests>,
    /// The next absolute frame.
    frame: u64,
}

impl Host {
    /// A plugin with `patch` (and `enth`, if given) loaded as state before activation at 48 kHz.
    fn new(patch: Option<&str>, enth: Option<&str>) -> Self {
        let mut plugin = Enth::default();
        // As the wrapper does, right after construction and before any state load.
        let requests = Arc::new(Requests::default());
        plugin.host_requests(HostRequests::new(requests.clone()));
        let mut fields = BTreeMap::new();
        if let Some(p) = patch {
            fields.insert("patch".to_owned(), p.to_owned());
        }
        if let Some(e) = enth {
            fields.insert("enth".to_owned(), e.to_owned());
        }
        if !fields.is_empty() {
            plugin.host_params().deserialize_fields(&fields);
        }
        let mut host = Host {
            plugin,
            ctx: Ctx {
                transport: Some(Transport::new(SR as f32)),
                ..Ctx::default()
            },
            act: ActCtx::default(),
            requests,
            frame: 0,
        };
        host.activate();
        host
    }

    /// Parameter-info rescans the plugin asked for.
    fn rescans(&self) -> u32 {
        self.requests.rescans.load(Ordering::SeqCst)
    }

    fn activate(&mut self) {
        let layout = <Enth as Plugin>::AUDIO_IO_LAYOUTS[0];
        let config = BufferConfig {
            sample_rate: SR as f32,
            min_buffer_size: None,
            max_buffer_size: 4096,
            process_mode: ProcessMode::Realtime,
        };
        assert!(self.plugin.activate(&layout, &config, &mut self.act));
        self.frame = 0;
    }

    fn set_param(&self, p: HostParam, norm: f32) {
        // SAFETY: the pointer points into the plugin's params, which outlive the call.
        unsafe {
            self.plugin
                .host_params()
                .param(p)
                .as_ptr()
                ._internal_set_normalized_value(norm);
        }
    }

    /// One slice of `left.len()` frames at absolute frame `start`, with `events` (timings relative to the slice).
    fn slice(&mut self, left: &mut [f32], right: &mut [f32], start: u64, events: Vec<Ev>) {
        let n = left.len();
        self.ctx.input = events.into();
        self.ctx.slice_start = start;
        let mut buffer = Buffer::default();
        // SAFETY: both slices live until the end of this function and have `n` frames.
        unsafe {
            buffer.set_slices(n, |s| {
                *s = vec![left, right];
            });
        }
        let mut aux = AuxiliaryBuffers {
            inputs: &mut [],
            outputs: &mut [],
        };
        let _ = self.plugin.process(&mut buffer, &mut aux, &mut self.ctx);
    }

    /// Render `frames` frames in host blocks of `block`, playing `schedule` (absolute frames from now, sorted).
    fn render(&mut self, frames: usize, block: usize, schedule: &[At]) -> (Vec<f32>, Vec<f32>) {
        let mut left = vec![0.0f32; frames];
        let mut right = vec![0.0f32; frames];
        let base = self.frame;
        let mut next = 0;
        let mut b0 = 0;
        while b0 < frames {
            let b1 = (b0 + block).min(frames);
            let mut todo: Vec<&At> = Vec::new();
            while next < schedule.len() && (schedule[next].frame as usize) < b1 {
                todo.push(&schedule[next]);
                next += 1;
            }
            if todo
                .iter()
                .any(|a| matches!(a.event, HostEvent::Reset) && a.frame as usize == b0)
            {
                self.plugin.reset();
            }
            // Split at parameter changes, as nice-plug does with sample-accurate automation.
            let mut cuts: Vec<usize> = todo
                .iter()
                .filter(|a| {
                    matches!(
                        a.event,
                        HostEvent::Param(..) | HostEvent::Tempo(_) | HostEvent::Playing(_)
                    )
                })
                .map(|a| a.frame as usize)
                .filter(|&f| f > b0)
                .collect();
            cuts.dedup();
            let mut s0 = b0;
            for s1 in cuts.into_iter().chain([b1]) {
                for a in &todo {
                    if a.frame as usize != s0 {
                        continue;
                    }
                    match a.event {
                        HostEvent::Param(p, v) => self.set_param(p, v),
                        HostEvent::Tempo(bpm) => {
                            self.ctx.transport.as_mut().expect("a transport").tempo = Some(bpm);
                        }
                        HostEvent::Playing(playing) => {
                            self.ctx.transport.as_mut().expect("a transport").playing = playing;
                        }
                        _ => {}
                    }
                }
                let events: Vec<Ev> = todo
                    .iter()
                    .filter(|a| (s0..s1).contains(&(a.frame as usize)))
                    .filter_map(|a| match &a.event {
                        HostEvent::Note(e) => Some(with_timing(e, (a.frame as usize - s0) as u32)),
                        _ => None,
                    })
                    .collect();
                let (l, r) = (&mut left[s0..s1], &mut right[s0..s1]);
                self.slice(l, r, base + s0 as u64, events);
                s0 = s1;
            }
            b0 = b1;
        }
        self.frame = base + frames as u64;
        (left, right)
    }

    /// The `NOTE_END`s sent so far, as (absolute frame, note id).
    fn note_ends(&self) -> Vec<(u64, i32)> {
        self.ctx
            .sent
            .iter()
            .filter_map(|(start, e)| match e {
                NoteEvent::VoiceTerminated {
                    timing, voice_id, ..
                } => Some((start + u64::from(*timing), voice_id.id().unwrap_or(-1))),
                _ => None,
            })
            .collect()
    }
}

fn golden() -> Patch {
    enth_patch::file::load(GOLDEN).unwrap().patch
}

fn cli(patch: &Patch, perf: &Performance) -> (Vec<f32>, Vec<f32>) {
    let out =
        enth_render::render(patch, perf, &RenderSpec::new(SR, enth_render::DEFAULT_SEED)).unwrap();
    (out.left, out.right)
}

fn same(a: &(Vec<f32>, Vec<f32>), b: &(Vec<f32>, Vec<f32>)) -> bool {
    let bits = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
    a.0.len() == b.0.len() && bits(&a.0) == bits(&b.0) && bits(&a.1) == bits(&b.1)
}

fn loud(a: &(Vec<f32>, Vec<f32>)) -> bool {
    a.0.iter().chain(&a.1).any(|x| x.abs() > 1e-3)
}

fn audible(a: &(Vec<f32>, Vec<f32>)) -> bool {
    a.0.iter().chain(&a.1).any(|x| *x != 0.0)
}

const BLOCKS: [usize; 4] = [1, 64, 100, 4096];

fn slot(n: usize) -> HostParam {
    HostParam::Slot(SlotIndex::from_one_based(n).unwrap())
}

fn macro_(n: usize) -> HostParam {
    HostParam::Macro(MacroIndex::new(n - 1).unwrap())
}

#[test]
fn slot_and_macro_automation_and_the_mod_wheel_render_like_the_cli_at_every_block_size() {
    let mut patch = golden();
    // The mod wheel moves voice pan (the golden patch has no mod-wheel route).
    let index = patch.routes.len();
    enth_patch::apply(
        &mut patch,
        enth_patch::Op::InsertRoute {
            index,
            route: enth_patch::Route {
                src: enth_patch::ModSource::ModWheel,
                dst: "voice.pan".parse().unwrap(),
                depth: 50.0,
            },
        },
    )
    .unwrap();
    let text = patch.to_json();
    let cutoff: ParamAddr = "filter1.cutoff".parse().unwrap();
    let spec = patch.spec(&cutoff).unwrap();
    let frames = 14_400; // 0.3 s
    let sr = f64::from(SR);
    let perf = Performance {
        notes: vec![Note::new(48, 1.0, 0.0, 0.25), Note::new(55, 0.5, 0.02, 0.2)],
        automation: vec![
            Automation {
                time_s: 3_000.0 / sr,
                addr: cutoff.clone(),
                value: spec.from_norm(0.2),
            },
            Automation {
                time_s: 9_100.0 / sr,
                addr: cutoff.clone(),
                value: spec.from_norm(0.85),
            },
        ],
        controls: vec![
            Control {
                time_s: 4_000.0 / sr,
                controller: Controller::Macro(MacroIndex::new(0).unwrap()),
                value: 0.75,
            },
            Control {
                time_s: 6_001.0 / sr,
                controller: Controller::ModWheel,
                value: 1.0,
            },
            Control {
                time_s: 8_000.0 / sr,
                controller: Controller::ModWheel,
                value: 64.0 / 127.0,
            },
        ],
        duration_s: f64::from(frames as u32) / sr,
        ..Performance::default()
    };
    let expected = cli(&patch, &perf);
    assert!(loud(&expected));
    let cc = |frame, value| {
        at(
            frame,
            HostEvent::Note(NoteEvent::MidiCC {
                timing: 0,
                channel: 3,
                cc: 1,
                value,
            }),
        )
    };
    let schedule = vec![
        on(0, 48, 0, 1.0),
        on(960, 55, 1, 0.5),
        at(3_000, HostEvent::Param(slot(1), 0.2)),
        at(4_000, HostEvent::Param(macro_(1), 0.75)),
        cc(6_001, 1.0),
        cc(8_000, 64.0 / 127.0),
        at(9_100, HostEvent::Param(slot(1), 0.85)),
        off(9_600, 55, 1),
        off(12_000, 48, 0),
    ];
    for block in BLOCKS {
        let mut host = Host::new(Some(&text), None);
        let got = host.render(frames, block, &schedule);
        assert!(same(&got, &expected), "block {block}");
    }
}

#[test]
fn the_monitor_bypass_renders_like_the_patch_without_its_time_based_effects() {
    // Bypassed from the saved state: on a fresh engine the switch is immediate, so the whole render is dry.
    let enth = r#"{"schema":"enth.plugin-state/1","monitor":{"fx_bypass":true}}"#;
    let mut dry = golden();
    for m in &mut dry.fx {
        if m.kind.spec().time_based {
            m.enabled = false;
        }
    }
    let frames = 24_000;
    let perf = Performance {
        notes: vec![Note::new(60, 0.8, 0.0, 0.3), Note::new(64, 0.8, 0.0, 0.3)],
        duration_s: 0.5,
        ..Performance::default()
    };
    let schedule = [
        on(0, 60, 0, 0.8),
        on(0, 64, 1, 0.8),
        off(14_400, 60, 0),
        off(14_400, 64, 1),
    ];
    let expected = cli(&dry, &perf);
    let wet = cli(&golden(), &perf);
    assert!(!same(&expected, &wet), "the reverb is audible");
    for block in [64, 100] {
        let mut host = Host::new(Some(GOLDEN), Some(enth));
        assert!(host.plugin.engine.as_ref().unwrap().monitor_bypass());
        let got = host.render(frames, block, &schedule);
        assert!(same(&got, &expected), "block {block}");
    }

    // Switched on mid-render through the session (the editor's switch): the engine fades the reverb out over 20 ms
    // and the setting is saved with the instance, outside the patch.
    let mut host = Host::new(Some(GOLDEN), None);
    let first = host.render(4_800, 64, &schedule[..2]);
    let ((), _) = host
        .plugin
        .shared()
        .with_session(|s| s.set_monitor_bypass(true));
    let _ = host.render(64, 64, &[]);
    let engine = host.plugin.engine.as_ref().unwrap();
    assert!(engine.monitor_bypass() && engine.is_bypass_fading());
    let _ = host.render(1_920, 64, &[]);
    assert!(
        !host.plugin.engine.as_ref().unwrap().is_bypass_fading(),
        "20 ms later"
    );
    assert!(loud(&first));
    let saved = host.plugin.host_params().serialize_fields();
    assert!(saved["enth"].contains(r#""fx_bypass":true"#));
    assert_eq!(saved["patch"], GOLDEN, "the patch does not carry it");
}

#[test]
fn the_host_render_bypass_files_are_the_golden_patch_with_the_bypass_and_without_the_reverb() {
    // tools/test-host/golden/enth-plugin.toml's `monitor-bypass` and `reverb-off` cases must hash alike; these are
    // their inputs.
    let envelope: serde_json::Value = serde_json::from_str(include_str!(
        "../../../tools/test-host/golden/enth-plugin.bypass.state.json"
    ))
    .unwrap();
    assert_eq!(envelope["fields"]["patch"], GOLDEN);
    let enth = envelope["fields"]["enth"].as_str().unwrap();
    let (instance, _) = enth_session::InstanceState::from_json(enth).unwrap();
    assert!(instance.monitor.fx_bypass);
    let mut off = golden();
    for m in &mut off.fx {
        if m.kind.spec().time_based {
            m.enabled = false;
        }
    }
    assert_eq!(
        include_str!("../../../tools/test-host/golden/enth-plugin.reverb-off.patch.json"),
        off.to_json()
    );
}

#[test]
fn a_zero_length_note_whose_off_comes_first_still_starts_and_ends() {
    // The test host orders a note-off before a note-on on one frame; for the same note id that is a zero-length
    // note, which `enth render` plays as on, then off.
    let frames = 24_000;
    let perf = Performance {
        notes: vec![Note::new(62, 0.8, 0.25, 0.25)],
        duration_s: 0.5,
        ..Performance::default()
    };
    let expected = cli(&golden(), &perf);
    // (It is silent: released before its attack starts. Hanging after its own note-off, it would sound.)
    let held = cli(
        &golden(),
        &Performance {
            notes: vec![Note::new(62, 0.8, 0.25, 0.5)],
            ..perf.clone()
        },
    );
    assert!(audible(&held) && !audible(&expected));
    for block in [1, 64, 100] {
        let mut host = Host::new(Some(GOLDEN), None);
        let got = host.render(
            frames,
            block,
            &[off(12_000, 62, 10), on(12_000, 62, 10, 0.8)],
        );
        assert!(same(&got, &expected), "block {block}");
        let ends = host.note_ends();
        assert_eq!(ends.len(), 1, "{ends:?}");
        assert_eq!(ends[0].1, 10);
    }
    // A note-off for another note on that frame (a retrigger) is not moved.
    let mut host = Host::new(Some(GOLDEN), None);
    let _ = host.render(
        24_000,
        64,
        &[
            on(0, 62, 1, 0.8),
            off(12_000, 62, 1),
            on(12_000, 62, 2, 0.8),
        ],
    );
    assert_eq!(
        host.note_ends().iter().map(|e| e.1).collect::<Vec<_>>(),
        [1]
    );
}

#[test]
fn an_event_flood_past_the_event_list_is_rendered_in_chunks_and_nothing_is_dropped() {
    // 3,000 events in one 64-frame block (the list holds 1,096): 1,500 notes of 32 frames, all inside the block.
    let mut flood = Vec::new();
    for i in 0..1_500u64 {
        let frame = 1_024 + i % 32;
        let key = (24 + (i % 80)) as u8;
        let id = i as i32;
        flood.push(on(frame, key, id, 0.5));
        flood.push(off(frame + 32, key, id));
    }
    flood.sort_by_key(|a| a.frame);
    let frames = 48_000;
    let mut burst = Host::new(Some(GOLDEN), None);
    let got = burst.render(frames, 64, &flood);
    assert!(burst.plugin.audio.chunks() >= 2, "the list filled up");
    // The same events, one host block per frame: no list can fill up.
    let mut spread = Host::new(Some(GOLDEN), None);
    let reference = spread.render(frames, 1, &flood);
    assert_eq!(spread.plugin.audio.chunks(), 0);
    assert!(same(&got, &reference));
    assert!(audible(&got));
    // Every note ended, exactly once.
    let mut ended: Vec<i32> = burst.note_ends().iter().map(|e| e.1).collect();
    ended.sort_unstable();
    assert_eq!(ended, (0..1_500).collect::<Vec<_>>());
    let engine = burst.plugin.engine.as_ref().unwrap();
    assert_eq!(engine.stats().dropped_events, 0);
}

#[test]
fn a_reset_ends_every_voice_at_the_next_block_and_then_plays_like_a_fresh_engine() {
    let mut host = Host::new(Some(GOLDEN), None);
    let schedule = [
        on(0, 60, 0, 0.8),
        on(0, 67, 1, 0.8),
        at(4_800, HostEvent::Reset),
        on(4_800, 64, 2, 0.8),
        off(14_400, 64, 2),
    ];
    let (l, r) = host.render(24_000, 64, &schedule);
    let mut ends = host.note_ends();
    ends.sort_unstable();
    assert_eq!(ends[..2], [(4_800, 0), (4_800, 1)], "{ends:?}");
    assert_eq!(ends.len(), 3);
    // After the reset the engine counts from 0 again: the rest equals a fresh render of the later note.
    let perf = Performance {
        notes: vec![Note::new(64, 0.8, 0.0, 0.2)],
        duration_s: 0.4,
        ..Performance::default()
    };
    let expected = cli(&golden(), &perf);
    assert!(same(&(l[4_800..].to_vec(), r[4_800..].to_vec()), &expected));
}

#[test]
fn a_reactivation_starts_from_the_patch_with_no_stale_voice_ends_and_no_echo() {
    let mut host = Host::new(Some(GOLDEN), None);
    let _ = host.render(
        4_800,
        64,
        &[on(0, 60, 0, 0.8), at(100, HostEvent::Param(slot(1), 0.9))],
    );
    host.plugin.reset();
    host.plugin.deactivate();
    host.ctx.sent.clear();
    host.activate();
    let perf = Performance {
        notes: vec![Note::new(64, 0.8, 0.0, 0.2)],
        duration_s: 0.3,
        ..Performance::default()
    };
    // The host's slot 1 value is still 0.9, and it is not sent again (no echo): the patch's own cutoff plays. A
    // fold at activate wrote it into the patch, so the CLI comparison uses the patch the session now holds.
    let patch = host.plugin.shared().session.lock().patch().clone();
    let got = host.render(14_400, 64, &[on(0, 64, 0, 0.8), off(9_600, 64, 0)]);
    assert!(same(&got, &cli(&patch, &perf)));
    assert!(
        host.note_ends().iter().all(|e| e.0 > 0),
        "the reset's ends were for the old engine: {:?}",
        host.note_ends()
    );
}

#[test]
fn values_restored_with_a_load_are_adopted_not_sent() {
    let mut host = Host::new(None, None);
    let _ = host.render(640, 64, &[]);
    // A host load while processing: parameters first, then the fields.
    host.set_param(slot(1), 0.9);
    let mut fields = BTreeMap::new();
    fields.insert("patch".to_owned(), GOLDEN.to_owned());
    host.plugin.host_params().deserialize_fields(&fields);
    let _ = host.render(64, 64, &[]);
    let engine = host.plugin.engine.as_ref().unwrap();
    assert_eq!(
        engine.host_slot(0),
        None,
        "the loaded patch wins in the engine"
    );
    // A later host change is sent.
    let _ = host.render(64, 64, &[at(0, HostEvent::Param(slot(1), 0.3))]);
    let engine = host.plugin.engine.as_ref().unwrap();
    assert_eq!(engine.host_slot(0), Some(0.3));
}

/// Lane PLG's starter for the host-value tests: `bent-bass` (macros 0.3, 0.5, 0.3, 0.4, none at the host's default;
/// macro 1, Edge, drives the distortion).
const STARTER: &str = include_str!("../../../content/starters/bent-bass.patch.json");
/// A second starter with other macro values (0.5, 0.2, 0.4, 0.3).
const STARTER_2: &str = include_str!("../../../content/starters/sung-lead.patch.json");

fn starter(text: &str) -> Patch {
    enth_patch::file::load(text).unwrap().patch
}

fn macros_of(patch: &Patch) -> [f32; 8] {
    std::array::from_fn(|i| patch.macros[i].value)
}

/// The 8 macros as the host reads them: nice-plug's own parameter values.
fn shown(host: &Host) -> [f32; 8] {
    host.plugin.host_params().host_values().macros
}

/// The 8 macros of the patch the plugin would save now (a save folds what the host changed).
fn saved(host: &Host) -> [f32; 8] {
    let fields = host.plugin.host_params().serialize_fields();
    macros_of(&starter(&fields["patch"]))
}

/// A host state load while the plugin is active: the patch field alone, as REAPER's apply and undo send it.
fn load_state(host: &Host, text: &str) {
    let mut fields = BTreeMap::new();
    fields.insert("patch".to_owned(), text.to_owned());
    host.plugin.host_params().deserialize_fields(&fields);
}

#[test]
fn a_patch_loaded_as_state_shows_its_macros_and_a_small_move_continues_from_them() {
    // The test host's and the harness's way: the state goes in before activation, the parameters at their defaults
    // (macros 0). After the load the host must show the patch's macros; a move of +0.02 from what it shows must play
    // the patch's value + 0.02 (no jump), bit for bit what `enth render` plays for that move.
    let patch = starter(STARTER);
    let own = macros_of(&patch);
    let mut host = Host::new(Some(STARTER), None);
    let after_load = shown(&host);
    let sr = f64::from(SR);
    let (frames, move_at) = (19_200usize, 9_600u64);
    let to = after_load[0] + 0.02;
    let schedule = vec![
        on(0, 48, 0, 1.0),
        at(move_at, HostEvent::Param(macro_(1), to)),
        off(16_800, 48, 0),
    ];
    let got = host.render(frames, 64, &schedule);
    let perf = |value: f32| Performance {
        notes: vec![Note::new(48, 1.0, 0.0, 16_800.0 / sr)],
        controls: vec![Control {
            time_s: move_at as f64 / sr,
            controller: Controller::Macro(MacroIndex::new(0).unwrap()),
            value,
        }],
        duration_s: frames as f64 / sr,
        ..Performance::default()
    };
    let (continues, jumps) = (cli(&patch, &perf(own[0] + 0.02)), cli(&patch, &perf(0.02)));
    let head = |r: &(Vec<f32>, Vec<f32>)| {
        let n = move_at as usize;
        (r.0[..n].to_vec(), r.1[..n].to_vec())
    };
    let after_move = (shown(&host), saved(&host));
    eprintln!(
        "PLG facts, state before activation: host shows {after_load:?}, patch {own:?}; the load plays the patch: {}; \
         after a move to {to}: host {:?}, saved patch {:?}; plays the patch's + 0.02: {}, plays 0.02: {}",
        same(&head(&got), &head(&continues)),
        after_move.0,
        after_move.1,
        same(&got, &continues),
        same(&got, &jumps)
    );
    assert!(loud(&got));
    assert!(
        same(&head(&got), &head(&continues)),
        "the load plays the patch"
    );
    assert_eq!(after_load, own, "the host shows the patch's macros");
    assert!(
        same(&got, &continues),
        "the move continues from the patch's value"
    );
    assert_eq!(after_move.1[0], own[0] + 0.02);
}

#[test]
fn a_state_load_while_active_shows_the_patchs_macros_and_a_move_continues_from_them() {
    // REAPER's apply, its undo and an offline render's load: the patch field arrives while the plugin plays, the
    // parameters left as they were (here the previous patch's).
    let mut host = Host::new(Some(STARTER_2), None);
    let _ = host.render(640, 64, &[]);
    let before = shown(&host);
    load_state(&host, STARTER);
    let _ = host.render(640, 64, &[]);
    let own = macros_of(&starter(STARTER));
    let after_load = shown(&host);
    let to = after_load[0] + 0.02;
    let _ = host.render(640, 64, &[at(0, HostEvent::Param(macro_(1), to))]);
    let after_move = saved(&host);
    eprintln!(
        "PLG facts, state load while active: host before {before:?}, after the load {after_load:?}, patch {own:?}; \
         after a move to {to}: saved patch {after_move:?}"
    );
    assert_eq!(after_load, own, "the host shows the patch's macros");
    assert_eq!(
        after_move[0],
        own[0] + 0.02,
        "the move continues from the patch's value"
    );
    assert_eq!(&after_move[1..], &own[1..]);
}

#[test]
fn a_preset_load_and_its_undo_show_the_patchs_macros_and_a_move_continues_from_them() {
    // The editor's preset load (and its undo and redo) while the plugin plays.
    let mut host = Host::new(Some(STARTER_2), None);
    let _ = host.render(640, 64, &[]);
    let first = macros_of(&starter(STARTER_2));
    let before = shown(&host);
    let preset = starter(STARTER);
    let own = macros_of(&preset);
    let shared = Arc::clone(host.plugin.shared());
    let (loaded, _) =
        shared.with_session(|s| enth_session::SessionEdit::load_preset(s, &preset, None));
    assert!(loaded.unwrap().changed);
    let _ = host.render(640, 64, &[]);
    let after_load = shown(&host);
    let (undone, _) = shared.with_session(enth_session::SessionEdit::undo);
    assert_eq!(undone, Ok(true));
    let _ = host.render(640, 64, &[]);
    let after_undo = shown(&host);
    let (redone, _) = shared.with_session(enth_session::SessionEdit::redo);
    assert_eq!(redone, Ok(true));
    let _ = host.render(640, 64, &[]);
    let after_redo = shown(&host);
    let to = after_redo[0] + 0.02;
    let _ = host.render(640, 64, &[at(0, HostEvent::Param(macro_(1), to))]);
    let after_move = saved(&host);
    eprintln!(
        "PLG facts, preset load: host before {before:?} (patch {first:?}); after the load {after_load:?} (patch \
         {own:?}); after undo {after_undo:?}; after redo {after_redo:?}; after a move to {to}: saved patch \
         {after_move:?}"
    );
    assert_eq!(after_load, own, "the host shows the preset's macros");
    assert_eq!(
        after_undo, first,
        "the undo shows the previous patch's macros"
    );
    assert_eq!(after_redo, own);
    assert_eq!(
        after_move[0],
        own[0] + 0.02,
        "the move continues from the patch's value"
    );
}

/// A state as nice-plug saves it: every parameter's unmodulated value by id (plain = normalised: the 72 are linear
/// 0–1), read before the fields, then the fields.
type SavedState = (BTreeMap<String, f32>, BTreeMap<String, String>);

fn save_state(plugin: &Enth) -> SavedState {
    let params = plugin.host_params();
    let values = HostParam::all()
        .map(|p| (p.id().to_owned(), params.param(p).unmodulated_plain_value()))
        .collect();
    (values, params.serialize_fields())
}

/// nice-plug's state load (`wrapper::state::deserialize_object`): the parameters, then the fields.
fn load_full_state(plugin: &Enth, (values, fields): &SavedState) {
    let params = plugin.host_params();
    for (id, value) in values {
        let p = HostParam::from_id(id).unwrap();
        // SAFETY: as nice-plug's state restore: a `FloatParam`'s atomics, on this (the "main") thread.
        unsafe { params.param(p)._internal_set_plain_value(*value) };
    }
    params.deserialize_fields(fields);
}

/// clap-validator's `state-reproducibility-basic`, `-buffered` and `-binary` (lane VAL; CI failed all three from
/// 7d652618 on, when every load began to show the patch's values): a fresh instance whose 72 host values a host sets
/// before activation (the validator's `flush`) is saved; a new instance loads that state as nice-plug does and must
/// show every saved value bit for bit, and save the same state again. From Init (no slot), from the plugin golden
/// (slots on continuous targets) and from a patch that adds a slot on an enumeration (a value the patch rounds) and one
/// on a periodic parameter, and from a patch with audio assets (lane TEX). Before the fix every macro read the patch's
/// own value (the first save had not folded the host's) and every empty slot 0.5.
#[test]
fn a_saved_state_reloads_with_every_host_value_and_saves_the_same_state() {
    let mut quantised = enth_patch::file::load(GOLDEN).unwrap().patch;
    for (slot, addr) in [(3, "osc1.wave"), (4, "osc1.phase")] {
        enth_patch::apply(
            &mut quantised,
            enth_patch::Op::SetSlot {
                slot: SlotIndex::from_one_based(slot).unwrap(),
                addr: Some(addr.parse::<ParamAddr>().unwrap()),
            },
        )
        .unwrap();
    }
    // Lane TEX's audio assets travel inside the patch text: one with its data, one reference without.
    let mut assets = golden();
    let pcm =
        |len: usize| -> Vec<i16> { (0..len).map(|i| ((i * 37) % 2000) as i16 - 1000).collect() };
    for asset in [
        enth_patch::asset::Asset::from_pcm(48_000, pcm(4_800)).unwrap(),
        enth_patch::asset::Asset::from_pcm(44_100, pcm(900))
            .unwrap()
            .stripped(),
    ] {
        enth_patch::apply(
            &mut assets,
            enth_patch::Op::SetAsset {
                id: asset.id(),
                asset: Some(Arc::new(asset)),
            },
        )
        .unwrap();
    }
    let starts = [
        ("init", None),
        ("golden", Some(GOLDEN.to_owned())),
        ("quantised", Some(quantised.to_json())),
        ("assets", Some(assets.to_json())),
    ];
    for (seed, (name, start)) in (1u64..).zip(starts) {
        let first = Enth::default();
        if let Some(text) = &start {
            let mut fields = BTreeMap::new();
            fields.insert("patch".to_owned(), text.clone());
            first.host_params().deserialize_fields(&fields);
        }
        // A spread of values in 0..1 from a fixed LCG (the validator draws its own; any spread will do).
        let mut x = seed;
        for p in HostParam::all() {
            x = x
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let value = (x >> 40) as f32 / (1u64 << 24) as f32;
            // SAFETY: as above; nice-plug's `flush` sets a parameter the same way outside `process()`.
            unsafe {
                first
                    .host_params()
                    .param(p)
                    ._internal_set_plain_value(value)
            };
        }
        let saved = save_state(&first);
        let second = Enth::default();
        load_full_state(&second, &saved);
        let shown = second.host_params().host_values();
        let differ: Vec<String> = HostParam::all()
            .filter(|p| shown.get(*p).to_bits() != saved.0[p.id()].to_bits())
            .map(|p| format!("{} {} (saved {})", p.id(), shown.get(p), saved.0[p.id()]))
            .collect();
        assert!(
            differ.is_empty(),
            "{name}: {} of 72 differ after the load: {}",
            differ.len(),
            differ.join(", ")
        );
        assert_eq!(save_state(&second), saved, "{name}: a second save");
    }
}

#[test]
fn a_host_change_in_the_first_block_after_a_load_still_reaches_the_engine() {
    // REAPER's offline render: it loads the project's state while the plugin is active, then sends an automation
    // lane's value (a lane that never moves: once) in the very first block. Only the values the load restored are
    // adopted; the lane's value plays.
    let mut host = Host::new(None, None);
    let _ = host.render(640, 64, &[]);
    host.set_param(slot(64), 0.5); // restored with the state: the slot default
    let mut patch = golden();
    enth_patch::apply(
        &mut patch,
        enth_patch::Op::SetSlot {
            slot: SlotIndex::from_one_based(64).unwrap(),
            addr: Some("osc1.level".parse().unwrap()),
        },
    )
    .unwrap();
    let mut fields = BTreeMap::new();
    fields.insert("patch".to_owned(), patch.to_json());
    host.plugin.host_params().deserialize_fields(&fields);
    let _ = host.render(
        640,
        64,
        &[at(0, HostEvent::Param(slot(64), 0.25)), on(0, 60, 0, 0.8)],
    );
    let engine = host.plugin.engine.as_ref().unwrap();
    assert_eq!(engine.host_slot(63), Some(0.25), "the lane's value");
    assert_eq!(engine.host_slot(0), None, "slot 1 was only restored");
    // Through the whole render path: once the engine's 10 ms level smoothing has landed, the note sounds exactly like
    // the same load of a patch whose osc1 level is the lane's 25 %.
    let render = |patch: &Patch, lane: bool| {
        let mut host = Host::new(None, None);
        let _ = host.render(640, 64, &[]);
        host.set_param(slot(64), 0.5);
        let mut fields = BTreeMap::new();
        fields.insert("patch".to_owned(), patch.to_json());
        host.plugin.host_params().deserialize_fields(&fields);
        let mut schedule = vec![on(0, 60, 0, 0.8), off(9_600, 60, 0)];
        if lane {
            schedule.insert(0, at(0, HostEvent::Param(slot(64), 0.25)));
        }
        host.render(14_400, 64, &schedule)
    };
    let mut quiet = patch.clone();
    enth_patch::apply(
        &mut quiet,
        enth_patch::Op::SetParam {
            addr: "osc1.level".parse().unwrap(),
            value: 25.0,
        },
    )
    .unwrap();
    let (lane, patched) = (render(&patch, true), render(&quiet, false));
    let tail = |r: &(Vec<f32>, Vec<f32>)| (r.0[2_400..].to_vec(), r.1[2_400..].to_vec());
    assert!(same(&tail(&lane), &tail(&patched)));
    assert!(
        !same(&tail(&lane), &tail(&render(&patch, false))),
        "without the lane, 100 % plays"
    );
}

#[test]
fn poly_modulation_reaches_only_the_voice_with_the_hosts_voice_id_and_its_end_carries_that_id() {
    let mut host = Host::new(Some(GOLDEN), None);
    let poly = |frame, voice_id, offset| {
        at(
            frame,
            HostEvent::Note(NoteEvent::PolyModulation {
                timing: 0,
                voice_id,
                poly_modulation_id: 0,
                normalized_offset: offset,
            }),
        )
    };
    let _ = host.render(
        3_200,
        64,
        &[
            on(0, 60, 7, 0.8),
            on(0, 64, 9, 0.8),
            poly(640, 9, 0.5),
            poly(640, 1234, 1.0),
        ],
    );
    let engine = host.plugin.engine.as_ref().unwrap();
    let voice_of = |id: i32| {
        engine
            .active_voices()
            .iter()
            .copied()
            .find(|&v| engine.voices().key(v).note_id == id)
            .unwrap()
    };
    assert_eq!(engine.macro_offset(0, voice_of(9)), Some(0.5));
    assert_eq!(engine.macro_offset(0, voice_of(7)), Some(0.0));
    let _ = host.render(24_000, 64, &[off(0, 60, 7), off(0, 64, 9)]);
    let mut ids: Vec<i32> = host.note_ends().iter().map(|e| e.1).collect();
    ids.sort_unstable();
    assert_eq!(ids, [7, 9]);
}

#[test]
fn a_load_renames_the_slots_and_asks_for_one_rescan_on_the_loading_thread() {
    let mut host = Host::new(None, None);
    let name = |host: &Host, p: HostParam| host.plugin.host_params().param(p).display_name();
    assert_eq!(name(&host, slot(1)), "Slot 1");
    let _ = host.render(640, 64, &[]);
    assert_eq!(host.rescans(), 0, "nothing changed");

    let mut patch = golden();
    enth_patch::apply(
        &mut patch,
        enth_patch::Op::SetMacroName {
            index: MacroIndex::new(1).unwrap(),
            name: Some("Bright".to_owned()),
        },
    )
    .unwrap();
    let mut fields = BTreeMap::new();
    fields.insert("patch".to_owned(), patch.to_json());
    host.plugin.host_params().deserialize_fields(&fields);
    // Set on the loading thread, before any block.
    assert_eq!(name(&host, slot(1)), "Filter 1 · Cutoff");
    assert_eq!(name(&host, slot(2)), "Filter 1 · Resonance");
    assert_eq!(name(&host, slot(3)), "Slot 3");
    assert_eq!(name(&host, macro_(2)), "Bright");
    assert_eq!(name(&host, macro_(1)), "Macro 1");
    // Asked for during the load (the fork performs it on the host's main thread there and then), not by a later
    // `process()`: the fake process context panics on a rescan request.
    assert_eq!(host.rescans(), 1, "one rescan per change, before any block");
    let _ = host.render(4_800, 64, &[]);
    assert_eq!(host.rescans(), 1);

    // Back to the init patch: the names go back to the ones fixed at construction, with one more rescan.
    fields.insert("patch".to_owned(), Patch::init().to_json());
    host.plugin.host_params().deserialize_fields(&fields);
    assert_eq!(name(&host, slot(1)), "Slot 1");
    assert_eq!(name(&host, macro_(2)), "Macro 2");
    assert_eq!(host.rescans(), 2);
    let _ = host.render(4_800, 64, &[]);
    assert_eq!(host.rescans(), 2);
    assert_eq!(
        host.requests.dirty.load(Ordering::SeqCst),
        0,
        "a host load marks nothing dirty"
    );
}

#[test]
fn voice_info_reports_the_plans_voice_count_at_activation_and_after_a_swap() {
    let host = Host::new(Some(GOLDEN), None);
    assert_eq!(
        *host.act.capacities.borrow(),
        [8],
        "the golden patch's polyphony"
    );
    let mut mono = golden();
    enth_patch::apply(
        &mut mono,
        enth_patch::Op::SetParam {
            addr: "voice.mode".parse().unwrap(),
            value: 1.0,
        },
    )
    .unwrap();
    let mut host = host;
    let mut fields = BTreeMap::new();
    fields.insert("patch".to_owned(), mono.to_json());
    host.plugin.host_params().deserialize_fields(&fields);
    let _ = host.render(640, 64, &[]);
    assert_eq!(*host.ctx.capacities.borrow(), [1], "mono");
    let _ = host.render(640, 64, &[]);
    assert_eq!(host.ctx.capacities.borrow().len(), 1, "reported once");
    let _ = NoteKey::new(0, 0);
    let _ = EventKind::ModWheel { value: 0.0 };
}

/// The golden patch with its LFO synced to the tempo (1/8T) and deep enough on the cutoff to hear.
fn synced_golden() -> Patch {
    use enth_patch::catalogue::{Beats, LfoParam};
    let mut patch = golden();
    let lfo = patch
        .modulators
        .iter_mut()
        .find(|m| m.id.as_str() == "lfo1")
        .expect("the golden patch has lfo1");
    lfo.values[LfoParam::Sync.index()] = 1.0;
    lfo.values[LfoParam::Beats.index()] = Beats::EighthTriplet.index() as f32;
    let route = patch
        .routes
        .iter_mut()
        .find(|r| r.dst.to_string() == "filter1.cutoff")
        .expect("lfo1 drives the cutoff");
    route.depth = 70.0;
    patch
}

#[test]
fn the_hosts_tempo_drives_a_synced_lfo_like_the_renders_tempo_at_every_block_size() {
    let patch = synced_golden();
    let text = patch.to_json();
    let frames = 14_400; // 0.3 s
    let sr = f64::from(SR);
    let notes = vec![Note::new(48, 1.0, 0.0, 0.25), Note::new(55, 0.5, 0.02, 0.2)];
    let schedule = |tempo: &[(u64, f64)]| {
        let mut s = vec![
            on(0, 48, 0, 1.0),
            on(960, 55, 1, 0.5),
            off(9_600, 55, 1),
            off(12_000, 48, 0),
        ];
        s.extend(tempo.iter().map(|&(f, bpm)| at(f, HostEvent::Tempo(bpm))));
        s.sort_by_key(|a| a.frame);
        s
    };

    // No tempo from the host: 140, which is the render's default.
    let default = cli(
        &patch,
        &Performance {
            notes: notes.clone(),
            duration_s: 0.3,
            ..Performance::default()
        },
    );
    assert!(loud(&default));
    for block in BLOCKS {
        let mut host = Host::new(Some(&text), None);
        assert!(
            same(&host.render(frames, block, &schedule(&[])), &default),
            "no tempo, block {block}"
        );
    }

    // The host starts at 100 BPM and changes it twice, at frames the grid does not hit (3,001 and 9,100).
    let perf = Performance {
        notes,
        duration_s: 0.3,
        tempo_bpm: 100.0,
        tempo_changes: vec![
            enth_render::TempoChange {
                time_s: 3_001.0 / sr,
                bpm: 174.0,
            },
            enth_render::TempoChange {
                time_s: 9_100.0 / sr,
                bpm: 63.5,
            },
        ],
        ..Performance::default()
    };
    let expected = cli(&patch, &perf);
    assert!(
        !same(&expected, &default),
        "the tempo is audible in a synced patch"
    );
    let host_tempo = [(0, 100.0), (3_001, 174.0), (9_100, 63.5)];
    for block in BLOCKS {
        let mut host = Host::new(Some(&text), None);
        let got = host.render(frames, block, &schedule(&host_tempo));
        assert!(same(&got, &expected), "block {block}");
    }
}

#[test]
fn a_reset_sends_the_hosts_tempo_to_the_fresh_engine_again() {
    let patch = synced_golden();
    let text = patch.to_json();
    let mut host = Host::new(Some(&text), None);
    let schedule = [
        at(0, HostEvent::Tempo(174.0)),
        on(0, 60, 0, 0.8),
        at(4_800, HostEvent::Reset),
        on(4_800, 64, 2, 0.8),
        off(14_400, 64, 2),
    ];
    let (l, r) = host.render(24_000, 64, &schedule);
    // After the reset the engine counts from 0 at its default tempo and the host's 174 BPM is told again.
    let perf = Performance {
        notes: vec![Note::new(64, 0.8, 0.0, 0.2)],
        duration_s: 0.4,
        tempo_bpm: 174.0,
        ..Performance::default()
    };
    let expected = cli(&patch, &perf);
    assert!(loud(&expected));
    assert!(same(&(l[4_800..].to_vec(), r[4_800..].to_vec()), &expected));
}

// ---------------------------------------------------------------------------------------------------------------
// S2a: a `wt` fed by an audio route (lane SKS, freeze F2m)
// ---------------------------------------------------------------------------------------------------------------

/// The plugin-level `wt` golden patch: a sine `osc1` an octave up at level 0 (an operator, heard only through its
/// route) into `wt1`'s `pm` at 60 %, `wt1` on the formant table with `pm_index` 3, macro 1 on `wt1.feedback` (+40 %),
/// slot 1 on `wt1.pm_index` and slot 2 on `wt1.position`.
const WT_GOLDEN: &str = include_str!("../../../tools/test-host/golden/enth-plugin.wt.patch.json");

fn wt_golden() -> Patch {
    enth_patch::file::load(WT_GOLDEN).unwrap().patch
}

fn addr(text: &str) -> ParamAddr {
    text.parse().unwrap()
}

fn route_addr(src: &str, dst: &str) -> enth_patch::RouteAddr {
    enth_patch::RouteAddr {
        src: src.parse().unwrap(),
        dst: addr(dst),
    }
}

/// The performance the `wt` renders play (a note's last number is its end, in seconds): two notes, no automation.
fn wt_notes(frames: u32) -> Performance {
    Performance {
        notes: vec![Note::new(57, 0.9, 0.0, 0.4), Note::new(64, 0.7, 0.05, 0.35)],
        duration_s: f64::from(frames) / f64::from(SR),
        ..Performance::default()
    }
}

/// The host's notes of [`wt_notes`], from the start of a render call.
fn wt_schedule() -> Vec<At> {
    vec![
        on(0, 57, 0, 0.9),
        on(2_400, 64, 1, 0.7),
        off(16_800, 64, 1),
        off(19_200, 57, 0),
    ]
}

/// The edit through the session the way the editor makes it (the GUI thread's lock), returning what it did.
fn edit(host: &Host, ops: Vec<enth_patch::Op>) -> enth_session::Applied {
    let shared = Arc::clone(host.plugin.shared());
    let (applied, _) = shared.with_session(|s| enth_session::SessionEdit::edit(s, ops, None));
    applied.unwrap_or_else(|e| panic!("the edit was refused: {e:?}"))
}

/// The session's latest plan epoch.
fn epoch(host: &Host) -> u64 {
    host.plugin.shared().session.lock().status().epoch
}

/// Pumps the session until the plan an edit needed has been sent (the background worker's job, which the fake host
/// does not run).
fn settle(host: &Host) {
    for _ in 0..2_000 {
        let ((), _) = host.plugin.shared().with_session(|s| {
            s.pump();
        });
        if !host.plugin.shared().session.lock().status().compile_pending {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("the plan was never sent");
}

fn tail(a: &(Vec<f32>, Vec<f32>), from: usize) -> (Vec<f32>, Vec<f32>) {
    (a.0[from..].to_vec(), a.1[from..].to_vec())
}

fn param_ids(plugin: &Enth) -> Vec<String> {
    plugin
        .host_params()
        .param_map()
        .into_iter()
        .map(|(id, _, _)| id)
        .collect()
}

#[test]
fn the_wt_golden_file_is_exactly_the_patch_json_of_a_wt_fed_by_an_audio_route() {
    let patch = wt_golden();
    assert_eq!(patch.to_json(), WT_GOLDEN, "exactly `Patch::to_json()`");
    let kinds: Vec<_> = patch.generators.iter().map(|m| m.kind.key()).collect();
    assert_eq!(kinds, ["osc", "wt"]);
    let audio = &patch.routes[0];
    assert_eq!(
        (audio.src.to_string(), audio.dst.to_string(), audio.depth),
        ("osc1".to_owned(), "wt1.pm".to_owned(), 60.0)
    );
    assert!(patch.spec(&audio.dst).unwrap().flags.audio);
    assert_eq!(
        patch.slots[0].as_ref().map(ToString::to_string).as_deref(),
        Some("wt1.pm_index")
    );
    assert_eq!(
        patch.slots[1].as_ref().map(ToString::to_string).as_deref(),
        Some("wt1.position")
    );
}

#[test]
fn a_wt_patch_with_an_audio_route_is_saved_back_byte_for_byte_and_adds_no_host_parameter() {
    let fresh = Enth::default();
    let ids = param_ids(&fresh);
    assert_eq!(ids.len(), 72);
    let host = Host::new(Some(WT_GOLDEN), None);
    let saved = host.plugin.host_params().serialize_fields();
    assert_eq!(
        saved["patch"], WT_GOLDEN,
        "the patch comes back byte for byte"
    );
    assert_eq!(
        param_ids(&host.plugin),
        ids,
        "no module is a host parameter"
    );
    let name = |p: HostParam| host.plugin.host_params().param(p).display_name();
    assert_eq!(name(slot(1)), "Wavetable 1 · PM index");
    assert_eq!(name(slot(2)), "Wavetable 1 · Position");
    assert_eq!(name(slot(3)), "Slot 3");

    // A second instance loading the saved state saves the same bytes, holds the same patch and plays the same samples.
    let mut again = Host::new(Some(&saved["patch"]), None);
    assert_eq!(again.plugin.host_params().serialize_fields(), saved);
    let (a, b) = (
        host.plugin.shared().session.lock().patch().clone(),
        again.plugin.shared().session.lock().patch().clone(),
    );
    assert!(enth_patch::canon::identical(&a, &b));
    assert_eq!(a.routes, b.routes);
    let mut first = host;
    let (x, y) = (
        first.render(4_800, 64, &wt_schedule()),
        again.render(4_800, 64, &wt_schedule()),
    );
    assert!(loud(&x) && same(&x, &y));
}

#[test]
fn a_wt_with_an_audio_route_renders_like_the_cli_with_slot_and_macro_automation_at_every_block_size()
 {
    let patch = wt_golden();
    let frames = 24_000;
    let sr = f64::from(SR);
    let at_frame = |f: u32| f64::from(f) / sr;
    let pm_index = addr("wt1.pm_index");
    let position = addr("wt1.position");
    let spec = |a: &ParamAddr| patch.spec(a).unwrap();
    let mut perf = wt_notes(frames);
    perf.automation = vec![
        Automation {
            time_s: at_frame(4_000),
            addr: pm_index.clone(),
            value: spec(&pm_index).from_norm(0.6),
        },
        Automation {
            time_s: at_frame(9_100),
            addr: position.clone(),
            value: spec(&position).from_norm(0.9),
        },
        Automation {
            time_s: at_frame(14_000),
            addr: pm_index.clone(),
            value: spec(&pm_index).from_norm(0.1),
        },
    ];
    perf.controls = vec![Control {
        time_s: at_frame(6_000),
        controller: Controller::Macro(MacroIndex::new(0).unwrap()),
        value: 0.8,
    }];
    let expected = cli(&patch, &perf);
    assert!(loud(&expected));
    let still = cli(&patch, &wt_notes(frames));
    assert!(!same(&expected, &still), "the automation is audible");
    let mut schedule = wt_schedule();
    schedule.extend([
        at(4_000, HostEvent::Param(slot(1), 0.6)),
        at(6_000, HostEvent::Param(macro_(1), 0.8)),
        at(9_100, HostEvent::Param(slot(2), 0.9)),
        at(14_000, HostEvent::Param(slot(1), 0.1)),
    ]);
    schedule.sort_by_key(|a| a.frame);
    for block in BLOCKS {
        let mut host = Host::new(Some(WT_GOLDEN), None);
        let got = host.render(frames as usize, block, &schedule);
        assert!(same(&got, &expected), "block {block}");
    }
}

#[test]
fn an_editor_edit_of_wt_parameters_reaches_the_engine_as_value_events_like_the_clis_automation() {
    // `semi` is an unslotted modulatable parameter; `pm` and `am` are the audio inputs' base values. All three move
    // at the block boundary where the edit is made, as a value event, with no new plan.
    let patch = wt_golden();
    let (first, frames) = (4_800_usize, 14_400_usize);
    let sr = f64::from(SR);
    let mut perf = wt_notes(frames as u32);
    for (key, value) in [("wt1.semi", -5.0), ("wt1.pm", 50.0), ("wt1.am", 80.0)] {
        perf.automation.push(Automation {
            time_s: first as f64 / sr,
            addr: addr(key),
            value,
        });
    }
    let expected = cli(&patch, &perf);
    let ops: Vec<enth_patch::Op> = [("wt1.semi", -5.0), ("wt1.pm", 50.0), ("wt1.am", 80.0)]
        .into_iter()
        .map(|(key, value)| enth_patch::Op::SetParam {
            addr: addr(key),
            value,
        })
        .collect();
    for block in BLOCKS {
        let mut host = Host::new(Some(WT_GOLDEN), None);
        let (mut left, mut right) = host.render(first, block, &wt_schedule());
        let epoch_before = epoch(&host);
        let applied = edit(&host, ops.clone());
        assert!(!applied.recompile && applied.events == 3, "{applied:?}");
        assert_eq!(epoch(&host), epoch_before, "no new plan");
        let rest: Vec<At> = wt_schedule()
            .into_iter()
            .filter(|a| a.frame as usize >= first)
            .map(|a| At {
                frame: a.frame - first as u64,
                ..a
            })
            .collect();
        let (l, r) = host.render(frames - first, block, &rest);
        left.extend(l);
        right.extend(r);
        assert!(same(&(left, right), &expected), "block {block}");
    }
}

/// One host render call's schedule from absolute frame `from` of [`wt_schedule`], its frames relative to `from`.
fn wt_schedule_from(from: usize) -> Vec<At> {
    wt_schedule()
        .into_iter()
        .filter(|a| a.frame as usize >= from)
        .map(|a| At {
            frame: a.frame - from as u64,
            ..a
        })
        .collect()
}

/// A plugin that played `wt_schedule` for `first` frames with `loaded` as its patch, then had `change` happen (an
/// editor edit or a host load), the plan it needed sent, and played on to `frames`.
fn wt_with_change(
    loaded: &str,
    block: usize,
    (first, frames): (usize, usize),
    change: impl FnOnce(&Host),
) -> (Vec<f32>, Vec<f32>) {
    let mut host = Host::new(Some(loaded), None);
    let (mut left, mut right) = host.render(first, block, &wt_schedule());
    change(&host);
    settle(&host);
    let (l, r) = host.render(frames - first, block, &wt_schedule_from(first));
    left.extend(l);
    right.extend(r);
    (left, right)
}

#[test]
fn raising_an_audio_routes_depth_is_a_depth_event_that_settles_on_the_bits_of_a_patch_with_it() {
    // Raised, not lowered: a `wt` reads its table at a mip level that follows a tracked, slowly decaying estimate of
    // its phase increment (docs/dsp/wt.md), so after a lowered depth the old, brighter estimate lingers for tens of
    // milliseconds; a raised one takes over at once, and the render holds the patch's bits as soon as the 10 ms ramp
    // has landed.
    let route = route_addr("osc1", "wt1.pm");
    let (first, frames) = (4_800_usize, 14_400_usize);
    let mut quieter = wt_golden();
    enth_patch::apply(
        &mut quieter,
        enth_patch::Op::SetDepth {
            route: route.clone(),
            depth: 30.0,
        },
    )
    .unwrap();
    let quiet = cli(&quieter, &wt_notes(frames as u32));
    let loud_one = cli(&wt_golden(), &wt_notes(frames as u32));
    assert!(!same(&quiet, &loud_one), "the depth is audible");
    for block in BLOCKS {
        let mut host = Host::new(Some(&quieter.to_json()), None);
        let (mut left, mut right) = host.render(first, block, &wt_schedule());
        assert!(same(
            &(left.clone(), right.clone()),
            &(quiet.0[..first].to_vec(), quiet.1[..first].to_vec())
        ));
        let before = epoch(&host);
        let applied = edit(
            &host,
            vec![enth_patch::Op::SetDepth {
                route: route.clone(),
                depth: 60.0,
            }],
        );
        assert!(!applied.recompile && applied.events == 1, "{applied:?}");
        assert_eq!(epoch(&host), before, "a depth event, no new plan");
        let (l, r) = host.render(frames - first, block, &wt_schedule_from(first));
        left.extend(l);
        right.extend(r);
        let got = (left, right);
        assert!(!same(&tail(&got, first), &tail(&quiet, first)), "it moved");
        // The ramp lands 480 frames after the edit; by 6 000 the plugin holds the bits of the patch loaded with it.
        assert!(
            same(&tail(&got, 6_000), &tail(&loud_one, 6_000)),
            "block {block}"
        );
    }
}

#[test]
fn removing_and_adding_an_audio_route_in_the_editor_sound_like_the_host_loading_the_patch_without_and_with_it()
 {
    // Both are plan swaps. The editor's edit and the host's load of the same patch must give the same samples at
    // every host block size: a removed audible route crossfades (256 frames), an added one ramps in from 0 over 10 ms.
    let route = route_addr("osc1", "wt1.pm");
    let (first, frames) = (4_800_usize, 14_400_usize);
    let mut bare = wt_golden();
    enth_patch::apply(
        &mut bare,
        enth_patch::Op::RemoveRoute {
            route: route.clone(),
        },
    )
    .unwrap();
    let load = |host: &Host, patch: &Patch| {
        let mut fields = BTreeMap::new();
        fields.insert("patch".to_owned(), patch.to_json());
        host.plugin.host_params().deserialize_fields(&fields);
    };
    let kept = wt_with_change(WT_GOLDEN, 64, (first, frames), |_| {});
    let without = cli(&bare, &wt_notes(frames as u32));
    for block in [1, 64, 100, 4096] {
        // Removal.
        let edited = wt_with_change(WT_GOLDEN, block, (first, frames), |host| {
            let before = epoch(host);
            let applied = edit(
                host,
                vec![enth_patch::Op::RemoveRoute {
                    route: route.clone(),
                }],
            );
            assert!(applied.recompile, "{applied:?}");
            assert!(epoch(host) >= before);
        });
        let loaded = wt_with_change(WT_GOLDEN, block, (first, frames), |host| load(host, &bare));
        assert!(same(&edited, &loaded), "removal, block {block}");
        assert!(!same(&edited, &kept), "the route is gone");
        assert!(loud(&edited));
        // Addition, back from the patch without it.
        let bare_text = bare.to_json();
        let edited = wt_with_change(&bare_text, block, (first, frames), |host| {
            let applied = edit(
                host,
                vec![enth_patch::Op::InsertRoute {
                    index: 0,
                    route: enth_patch::Route {
                        src: route.src.clone(),
                        dst: route.dst.clone(),
                        depth: 60.0,
                    },
                }],
            );
            assert!(applied.recompile, "{applied:?}");
        });
        let loaded = wt_with_change(&bare_text, block, (first, frames), |host| {
            load(host, &wt_golden());
        });
        assert!(same(&edited, &loaded), "addition, block {block}");
        assert!(!same(&edited, &without), "it was added");
    }
}

// Lane PB: pitch bend, note expression tuning, the bend range and the resets.

fn bend(frame: u64, channel: u8, raw: u16) -> At {
    at(
        frame,
        HostEvent::Note(NoteEvent::MidiPitchBend {
            timing: 0,
            channel,
            value: f32::from(raw) / 16_383.0,
        }),
    )
}

fn tuning(frame: u64, id: i32, key: u8, semitones: f32) -> At {
    at(
        frame,
        HostEvent::Note(NoteEvent::PolyTuning {
            timing: 0,
            voice_id: VoiceID::ID(id),
            channel: Channel::Number(0),
            key: Key::Number(key),
            tuning: semitones,
        }),
    )
}

fn cc(frame: u64, channel: u8, cc: u8) -> At {
    at(
        frame,
        HostEvent::Note(NoteEvent::MidiCC {
            timing: 0,
            channel,
            cc,
            value: 0.0,
        }),
    )
}

/// The CLI's bend for a 14-bit MIDI bend at `frame`, read with `range`.
fn cli_bend(frame: u64, raw: u16, range: f32) -> Bend {
    Bend {
        time_s: frame as f64 / f64::from(SR),
        semitones: bend_semitones(raw, range),
    }
}

#[test]
fn pitch_bend_and_note_tuning_render_like_the_cli_at_every_block_size() {
    let patch = golden();
    let text = patch.to_json();
    let sr = f64::from(SR);
    let frames = 14_400;
    // A wheel moved every 5 ms (240 frames) from the centre to the top, then two jumps; two notes, each tuned on its
    // own by note id (CLAP note expression), the second one through its release.
    let mut schedule = vec![on(0, 48, 0, 1.0), on(960, 55, 1, 0.5)];
    let mut bends = Vec::new();
    for k in 0..21u16 {
        let frame = 2_000 + u64::from(k) * 240;
        let raw = (8_192 + k * 410).min(16_383);
        schedule.push(bend(frame, 0, raw));
        bends.push(cli_bend(frame, raw, 2.0));
    }
    schedule.extend([
        tuning(3_001, 1, 55, 0.387_096_8),
        tuning(7_000, 0, 48, -1.0),
        bend(8_000, 0, 2_000),
        off(9_600, 55, 1),
        tuning(10_000, 1, 55, -0.5),
        bend(11_000, 0, 8_192),
        off(12_000, 48, 0),
    ]);
    schedule.sort_by_key(|a| a.frame);
    bends.extend([cli_bend(8_000, 2_000, 2.0), cli_bend(11_000, 8_192, 2.0)]);
    let pitch = |frame: u64, note, semitones| NotePitch {
        time_s: frame as f64 / sr,
        note,
        semitones,
    };
    let perf = Performance {
        notes: vec![
            Note::new(48, 1.0, 0.0, 12_000.0 / sr),
            Note::new(55, 0.5, 960.0 / sr, 9_600.0 / sr),
        ],
        bends,
        note_pitch: vec![
            pitch(3_001, 1, 0.387_096_8),
            pitch(7_000, 0, -1.0),
            pitch(10_000, 1, -0.5),
        ],
        duration_s: f64::from(frames as u32) / sr,
        ..Performance::default()
    };
    let expected = cli(&patch, &perf);
    assert!(loud(&expected));
    let unbent = cli(
        &patch,
        &Performance {
            bends: Vec::new(),
            note_pitch: Vec::new(),
            ..perf.clone()
        },
    );
    assert!(!same(&expected, &unbent), "the pitch is really played");
    for block in BLOCKS {
        let mut host = Host::new(Some(&text), None);
        let got = host.render(frames, block, &schedule);
        assert!(same(&got, &expected), "block {block}");
    }
}

#[test]
fn the_bend_range_comes_from_the_instance_state_and_the_session() {
    let patch = golden();
    let text = patch.to_json();
    let sr = f64::from(SR);
    let frames = 9_600;
    let schedule = [
        on(0, 57, 0, 1.0),
        bend(2_400, 0, 16_383),
        bend(4_800, 0, 0),
        off(7_200, 57, 0),
    ];
    let perf = |range: f32| Performance {
        notes: vec![Note::new(57, 1.0, 0.0, 0.15)],
        bends: vec![cli_bend(2_400, 16_383, range), cli_bend(4_800, 0, range)],
        duration_s: f64::from(frames as u32) / sr,
        ..Performance::default()
    };
    // No `midi` object (every state saved before lane PB): +-2 semitones.
    let mut host = Host::new(Some(&text), None);
    assert!(same(
        &host.render(frames, 64, &schedule),
        &cli(&patch, &perf(2.0))
    ));
    // Saved at 12.
    let enth = r#"{"schema":"enth.plugin-state/1","midi":{"bend_range":12}}"#;
    let mut host = Host::new(Some(&text), Some(enth));
    assert!(same(
        &host.render(frames, 64, &schedule),
        &cli(&patch, &perf(12.0))
    ));
    // Set through the session (an editor or an agent's state edit): read from the next block on, saved with the
    // state.
    let mut host = Host::new(Some(&text), None);
    let _ = host.plugin.shared().with_session(|s| s.set_bend_range(48));
    assert!(same(
        &host.render(frames, 100, &schedule),
        &cli(&patch, &perf(48.0))
    ));
    let saved = host.plugin.shared().with_session(|s| s.save_instance()).0;
    assert!(saved.contains(r#""midi":{"bend_range":48}"#), "{saved}");
    // 0 ignores the bend.
    let _ = host.plugin.shared().with_session(|s| s.set_bend_range(0));
    host.activate();
    let plain = Performance {
        bends: Vec::new(),
        ..perf(2.0)
    };
    assert!(same(
        &host.render(frames, 100, &schedule),
        &cli(&patch, &plain)
    ));
}

/// Lane BND (ADR-0009 B): the bend range a patch proposes reaches `process()` only through a deliberate load, the
/// editor's preset load; a host state load (a project opening) keeps the instance's own range, and undoing the preset
/// load restores the patch but keeps the adopted range.
#[test]
fn a_preset_load_adopts_the_patchs_bend_range_and_a_state_load_does_not() {
    let mut patch = golden();
    enth_patch::apply(
        &mut patch,
        enth_patch::Op::SetBendRange {
            semitones: Some(12),
        },
    )
    .unwrap();
    let text = patch.to_json();
    let sr = f64::from(SR);
    let frames = 9_600;
    let schedule = [
        on(0, 57, 0, 1.0),
        bend(2_400, 0, 16_383),
        bend(4_800, 0, 0),
        off(7_200, 57, 0),
    ];
    let perf = |range: f32| Performance {
        notes: vec![Note::new(57, 1.0, 0.0, 0.15)],
        bends: vec![cli_bend(2_400, 16_383, range), cli_bend(4_800, 0, range)],
        duration_s: f64::from(frames as u32) / sr,
        ..Performance::default()
    };
    assert!(!same(&cli(&patch, &perf(2.0)), &cli(&patch, &perf(12.0))));
    // A host state load of the proposing patch: the instance's range stays (2 without a `midi` object, 5 saved).
    let mut host = Host::new(Some(&text), None);
    assert!(same(
        &host.render(frames, 64, &schedule),
        &cli(&patch, &perf(2.0))
    ));
    let enth = r#"{"schema":"enth.plugin-state/1","midi":{"bend_range":5}}"#;
    let mut host = Host::new(Some(&text), Some(enth));
    assert!(same(
        &host.render(frames, 64, &schedule),
        &cli(&patch, &perf(5.0))
    ));
    // The editor's preset load: played at 12, and saved with the instance.
    let mut host = Host::new(Some(&golden().to_json()), None);
    let shared = Arc::clone(host.plugin.shared());
    let (loaded, _) =
        shared.with_session(|s| enth_session::SessionEdit::load_preset(s, &patch, None));
    assert!(loaded.unwrap().changed);
    host.activate();
    assert!(same(
        &host.render(frames, 64, &schedule),
        &cli(&patch, &perf(12.0))
    ));
    let saved = shared.with_session(|s| s.save_instance()).0;
    assert!(saved.contains(r#""midi":{"bend_range":12}"#), "{saved}");
    // Its undo: the patch without the proposal, the range still 12.
    let (undone, _) = shared.with_session(enth_session::SessionEdit::undo);
    assert_eq!(undone, Ok(true));
    host.activate();
    assert!(same(
        &host.render(frames, 64, &schedule),
        &cli(&golden(), &perf(12.0))
    ));
}

#[test]
fn a_transport_start_and_cc_121_centre_the_bend_and_cc_123_does_not() {
    let patch = golden();
    let text = patch.to_json();
    let sr = f64::from(SR);
    let frames = 19_200;
    // Bent while stopped; the transport starts at 4,800: centred. Bent again at 7,200; CC 121 on another channel
    // leaves it, on its own channel at 9,600 centres it. Bent at 12,000; CC 123 (all notes off) at 14,400 ends the
    // note and leaves the bend, which the next note (16,800) starts with.
    let schedule = [
        on(0, 60, 0, 1.0),
        bend(0, 0, 16_383),
        at(4_800, HostEvent::Playing(true)),
        bend(7_200, 0, 4_096),
        cc(8_400, 3, 121),
        cc(9_600, 0, 121),
        bend(12_000, 0, 12_288),
        cc(14_400, 0, 123),
        off(14_400, 60, 0),
        on(16_800, 64, 1, 1.0),
    ];
    let perf = Performance {
        notes: vec![
            Note::new(60, 1.0, 0.0, 14_400.0 / sr),
            Note::new(64, 1.0, 16_800.0 / sr, 1.0),
        ],
        bends: vec![
            cli_bend(0, 16_383, 2.0),
            cli_bend(4_800, 8_192, 2.0),
            cli_bend(7_200, 4_096, 2.0),
            cli_bend(9_600, 8_192, 2.0),
            cli_bend(12_000, 12_288, 2.0),
        ],
        duration_s: f64::from(frames as u32) / sr,
        ..Performance::default()
    };
    let expected = cli(&patch, &perf);
    for block in BLOCKS {
        let mut host = Host::new(Some(&text), None);
        assert!(
            same(&host.render(frames, block, &schedule), &expected),
            "block {block}"
        );
    }
    // Transport starts and stops alone change no bits.
    let plain = [
        at(0, HostEvent::Playing(true)),
        on(0, 60, 0, 1.0),
        at(4_800, HostEvent::Playing(false)),
        at(9_600, HostEvent::Playing(true)),
        cc(9_600, 0, 121),
        off(14_400, 60, 0),
    ];
    let unbent = Performance {
        notes: vec![Note::new(60, 1.0, 0.0, 14_400.0 / sr)],
        duration_s: f64::from(frames as u32) / sr,
        ..Performance::default()
    };
    let mut host = Host::new(Some(&text), None);
    assert!(same(
        &host.render(frames, 64, &plain),
        &cli(&patch, &unbent)
    ));
}

#[test]
fn a_reset_centres_every_bend() {
    let mut host = Host::new(Some(GOLDEN), None);
    let schedule = [
        bend(0, 0, 0),
        bend(0, 5, 16_383),
        on(0, 60, 0, 0.8),
        at(4_800, HostEvent::Reset),
        on(4_800, 64, 2, 0.8),
        off(14_400, 64, 2),
    ];
    let (l, r) = host.render(24_000, 64, &schedule);
    // After the reset the later note plays unbent, like a fresh render.
    let perf = Performance {
        notes: vec![Note::new(64, 0.8, 0.0, 0.2)],
        duration_s: 0.4,
        ..Performance::default()
    };
    assert!(same(
        &(l[4_800..].to_vec(), r[4_800..].to_vec()),
        &cli(&golden(), &perf)
    ));
}

/// Lane TEX (docs/assets.md): a patch that carries audio assets, one with its data and one missing, loads through the
/// state's `patch` field, saves back byte for byte, plays like the CLI renders it, and a patch at the asset caps fits
/// the field with room to spare.
#[test]
fn a_patch_with_assets_round_trips_through_the_state_and_plays_like_the_cli() {
    use enth_patch::asset::{Asset, MAX_EMBEDDED_FRAMES};
    // Synthesised here: a decaying burst of a fixed sequence (no outside audio).
    let burst = |len: usize, seed: u32| -> Vec<i16> {
        let mut x = seed;
        (0..len)
            .map(|i| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let decay = 1.0 - i as f32 / len as f32;
                (f32::from((x >> 16) as u16 as i16) * decay * 0.7) as i16
            })
            .collect()
    };
    let put = |p: &mut Patch, a: Asset| {
        enth_patch::apply(
            p,
            enth_patch::Op::SetAsset {
                id: a.id(),
                asset: Some(Arc::new(a)),
            },
        )
        .unwrap();
    };
    let mut patch = golden();
    put(
        &mut patch,
        Asset::from_pcm(48_000, burst(4_800, 7))
            .unwrap()
            .with_provenance(
                Some("burst".to_owned()),
                Some("synthesised by the plugin tests".to_owned()),
                Some("CC0-1.0".to_owned()),
            )
            .unwrap(),
    );
    put(
        &mut patch,
        Asset::from_pcm(44_100, burst(2_000, 9)).unwrap().stripped(),
    );
    let text = patch.to_json();
    let mut host = Host::new(Some(&text), None);
    let saved = host.plugin.host_params().serialize_fields();
    assert_eq!(saved["patch"], text, "the patch comes back byte for byte");
    let loaded = host.plugin.shared().session.lock().patch().clone();
    assert_eq!(loaded, patch);
    assert!(!host.plugin.shared().session.lock().status().patch_unloaded);
    let perf = Performance {
        notes: vec![Note::new(60, 0.8, 0.0, 0.2)],
        duration_s: 0.4,
        ..Performance::default()
    };
    let got = host.render(19_200, 64, &[on(0, 60, 0, 0.8), off(9_600, 60, 0)]);
    assert!(loud(&got));
    assert!(same(&got, &cli(&patch, &perf)));

    // At the caps: one entry with all the data a patch embeds, seven references.
    let mut full = golden();
    put(
        &mut full,
        Asset::from_pcm(192_000, burst(MAX_EMBEDDED_FRAMES as usize, 3)).unwrap(),
    );
    for seed in 0..7 {
        put(
            &mut full,
            Asset::from_pcm(48_000, burst(100, 20 + seed))
                .unwrap()
                .stripped(),
        );
    }
    let text = full.to_json();
    assert!(
        text.len() < (1 << 20) * 2 / 5,
        "{} bytes in a 1 MiB field",
        text.len()
    );
    let host = Host::new(Some(&text), None);
    assert_eq!(host.plugin.host_params().serialize_fields()["patch"], text);
}
