//! **Snapshot and resume** (lane HOK, 2026-12-15): a render that stops at a frame and goes on later, any number of
//! times, from a copy of the whole engine.
//!
//! A [`Renderer`] is a render in progress: the compiled patch, the engine with all its state, and the frame it has
//! reached. [`Renderer::play_until`] renders a performance from that frame up to another and stops; [`Renderer::play`]
//! goes to the performance's end. A copy ([`Renderer::snapshot`], or `clone`) holds the engine as it stands
//! ([`enth_engine::Engine::snapshot`]: voices, every module's state, smoothers, modulation, random streams, the events
//! waiting for their segment boundary), so it can be resumed again and again, each time with another continuation.
//!
//! **The contract is bit-identity**: rendering a performance in pieces, from any chain of copies, gives exactly the
//! bits [`render_with_stereo`](crate::render_with_stereo) gives for the whole of it, for any split frames (a split need
//! not sit on the 32-frame segment grid, nor on a block boundary). So a continuation may differ from what the copy
//! played before only from the copy's frame on: a parameter set by [`Automation`](crate::Automation) or a macro moved by
//! a [`Control`](crate::Control) at the split time is the render of the whole performance with that move in it. The
//! events before the copy's frame must be the ones it played; [`Renderer::play_until`] checks that (a digest of the
//! timed events) and refuses a performance that differs there, instead of rendering bits that no whole render gives.
//!
//! The chunks fed to the engine stay on the grid a render from frame 0 uses (multiples of the block counted from
//! frame 0), so the engine's event queue sees what it would have seen. It is offline only: the real-time path does not
//! change, and copying allocates (the plan, the buses, the event queue), which is why the engine's `process` never
//! does it.
//!
//! ```
//! use enth_patch::Patch;
//! use enth_render::{Performance, RenderSpec, Renderer, render};
//!
//! let (patch, perf, spec) = (Patch::init(), Performance::note(60, 0.8, 0.25, 0.5), RenderSpec::default());
//! let whole = render(&patch, &perf, &spec).unwrap();
//! let mut run = Renderer::new(&patch, &spec).unwrap();
//! let head = run.play_until(&perf, 7_000).unwrap();
//! let paused = run.snapshot();
//! let tail = run.play(&perf).unwrap();
//! assert_eq!([head.left.as_slice(), tail.left.as_slice()].concat(), whole.left);
//! // The copy goes on exactly as the original did, as often as asked.
//! assert_eq!(paused.clone().play(&perf).unwrap().left, tail.left);
//! ```

use core::fmt;
use std::sync::Arc;

use enth_engine::{Engine, EventKind, NoteKey, ParamId, PlanMap, StereoMode, compile_with};
use enth_patch::Patch;

use super::{
    DEFAULT_BLOCK, Performance, RenderError, RenderOutput, RenderSpec, check_head, check_spec,
    play_span, stats_of, timed_events,
};

/// A render in progress, paused at a frame (see the [module docs](self)). Copy it to keep a snapshot.
pub struct Renderer {
    patch: Arc<Patch>,
    map: Arc<PlanMap>,
    spec: RenderSpec,
    block: usize,
    stereo: bool,
    engine: Engine,
    /// Frames rendered so far.
    frame: usize,
    /// The digest of the timed events delivered so far (those before `frame`).
    played: u64,
}

impl Clone for Renderer {
    /// A snapshot: the engine copied as it stands ([`Engine::snapshot`]); the patch and its map are shared.
    fn clone(&self) -> Self {
        Renderer {
            patch: Arc::clone(&self.patch),
            map: Arc::clone(&self.map),
            spec: self.spec,
            block: self.block,
            stereo: self.stereo,
            engine: self.engine.snapshot(),
            frame: self.frame,
            played: self.played,
        }
    }
}

impl fmt::Debug for Renderer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Renderer")
            .field("spec", &self.spec)
            .field("block", &self.block)
            .field("stereo", &self.stereo)
            .field("frame", &self.frame)
            .finish_non_exhaustive()
    }
}

impl Renderer {
    /// A render of `patch` at `spec` at frame 0, fed [`DEFAULT_BLOCK`] frames at a time with the stereo path as the
    /// patch asks: what [`render`](crate::render) runs.
    ///
    /// # Errors
    /// A patch that does not compile or a sample rate outside 8–384 kHz.
    pub fn new(patch: &Patch, spec: &RenderSpec) -> Result<Renderer, RenderError> {
        Renderer::with_stereo(patch, spec, DEFAULT_BLOCK, StereoMode::Auto)
    }

    /// As [`Renderer::new`], with the block size and the stereo switch of
    /// [`render_with_stereo`](crate::render_with_stereo).
    ///
    /// # Errors
    /// As [`Renderer::new`].
    pub fn with_stereo(
        patch: &Patch,
        spec: &RenderSpec,
        block: usize,
        stereo: StereoMode,
    ) -> Result<Renderer, RenderError> {
        let cfg = check_spec(spec)?;
        let (plan, map) = compile_with(patch, &cfg, stereo)?;
        let stereo = plan.is_stereo();
        Ok(Renderer {
            patch: Arc::new(patch.clone()),
            map: Arc::new(map),
            spec: *spec,
            block: block.max(1),
            stereo,
            engine: Engine::new(plan, spec.seed),
            frame: 0,
            played: digest(&[]),
        })
    }

    /// A copy to resume from later (the same as `clone`): see the [module docs](self). Allocates.
    #[must_use]
    pub fn snapshot(&self) -> Renderer {
        self.clone()
    }

    /// Frames rendered so far: where the next [`play`](Self::play) starts.
    #[must_use]
    pub fn frame(&self) -> usize {
        self.frame
    }

    /// [`frame`](Self::frame) in seconds.
    #[must_use]
    pub fn time_s(&self) -> f64 {
        self.frame as f64 / f64::from(self.spec.sample_rate)
    }

    /// The sample rate and the render seed.
    #[must_use]
    pub fn spec(&self) -> RenderSpec {
        self.spec
    }

    /// Whether the plan runs the stereo voice path ([`RenderStats::stereo`](crate::RenderStats::stereo)).
    #[must_use]
    pub fn is_stereo(&self) -> bool {
        self.stereo
    }

    /// Render `perf` from [`frame`](Self::frame) to its end; returns those frames. See
    /// [`play_until`](Self::play_until).
    ///
    /// # Errors
    /// As [`play_until`](Self::play_until).
    pub fn play(&mut self, perf: &Performance) -> Result<RenderOutput, RenderError> {
        self.play_until(perf, usize::MAX)
    }

    /// Render `perf` from [`frame`](Self::frame) up to frame `until` (or its end, if sooner), and pause there. The
    /// output holds those frames only (`until − frame` of them; none when `until` is not after the frame); its
    /// counters are the render's since frame 0, as a whole render's are at that frame. Nothing changes on an error.
    ///
    /// # Errors
    /// As [`render`](crate::render) for a bad performance; and [`RenderError::BadPerformance`] when `perf` ends before
    /// the frame already reached, or plays other events before it than this render played (a resumed render takes
    /// the same past and changes only its future).
    pub fn play_until(
        &mut self,
        perf: &Performance,
        until: usize,
    ) -> Result<RenderOutput, RenderError> {
        let sr = f64::from(self.spec.sample_rate);
        let frames = check_head(perf, sr)?;
        let events = timed_events(&self.patch, &self.map, perf, sr)?;
        if frames < self.frame {
            return Err(RenderError::BadPerformance(format!(
                "the performance lasts {frames} frames, and this render is already at frame {}",
                self.frame
            )));
        }
        let mut next = events.partition_point(|(f, _)| *f < self.frame as u64);
        if digest(&events[..next]) != self.played {
            return Err(RenderError::BadPerformance(format!(
                "the performance plays other events before frame {} than this render played: a resumed render keeps its \
                 past, so changes go at or after the frame it resumes from",
                self.frame
            )));
        }
        let end = until.clamp(self.frame, frames);
        let mut left = vec![0.0f32; end - self.frame];
        let mut right = vec![0.0f32; end - self.frame];
        play_span(
            &mut self.engine,
            &events,
            &mut next,
            (self.frame, end),
            self.block,
            &mut left,
            &mut right,
        );
        self.frame = end;
        self.played = digest(&events[..next]);
        Ok(RenderOutput {
            sample_rate: self.spec.sample_rate,
            left,
            right,
            stats: stats_of(&self.engine, self.stereo),
        })
    }
}

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// FNV-1a over the timed events' frames and exact bits (so `-0.0` and `0.0` differ, as they may in a render).
fn digest(events: &[(u64, EventKind)]) -> u64 {
    let mut h = FNV_OFFSET;
    let mut eat = |w: u64| {
        for b in w.to_le_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(FNV_PRIME);
        }
    };
    for (frame, kind) in events {
        eat(*frame);
        for w in words(kind) {
            eat(w);
        }
    }
    h
}

fn key_words(k: &NoteKey) -> (u64, u64) {
    (
        u64::from(k.port as u16)
            | u64::from(k.channel as u16) << 16
            | u64::from(k.key as u16) << 32,
        u64::from(k.note_id as u32),
    )
}

/// An event as four words: a tag and its fields' bits.
fn words(kind: &EventKind) -> [u64; 4] {
    let f = |v: f32| u64::from(v.to_bits());
    let ch = |c: i16| u64::from(c as u16);
    let note = |tag: u64, key: &NoteKey, v: f32| {
        let (a, b) = key_words(key);
        [tag, a, b, f(v)]
    };
    match kind {
        EventKind::Tempo { bpm } => [1, bpm.to_bits(), 0, 0],
        EventKind::Param { id, value } => {
            let id = match id {
                ParamId::Voice(i) => u64::from(*i),
                ParamId::Global(i) => 1 << 32 | u64::from(*i),
            };
            [2, id, f(*value), 0]
        }
        EventKind::Macro { index, value } => [3, u64::from(*index), f(*value), 0],
        EventKind::ModWheel { value } => [4, f(*value), 0, 0],
        EventKind::Bend { channel, semitones } => [5, ch(*channel), f(*semitones), 0],
        EventKind::ChannelPressure { channel, value } => [6, ch(*channel), f(*value), 0],
        EventKind::ChannelTimbre { channel, value } => [7, ch(*channel), f(*value), 0],
        EventKind::NoteOn { key, velocity } => note(8, key, *velocity),
        EventKind::NoteOff { key, velocity } => note(9, key, *velocity),
        EventKind::NotePitch { key, semitones } => note(10, key, *semitones),
        EventKind::NotePressure { key, value } => note(11, key, *value),
        EventKind::NoteTimbre { key, value } => note(12, key, *value),
        // The renderer makes none of the others; were it to, their debug text still tells them apart bit for bit.
        other => {
            let mut h = FNV_OFFSET;
            for b in format!("{other:?}").bytes() {
                h ^= u64::from(b);
                h = h.wrapping_mul(FNV_PRIME);
            }
            [u64::MAX, h, 0, 0]
        }
    }
}
