//! The `delay_send` module (lane WID, 2026-12-14): the delay as a ducked, pre-delayed return (`docs/dsp/send.md`). A
//! hidden kind.
//!
//! ```text
//! input ──┬──────────────────────────────────────────────── dry (unchanged) ──┐
//!         ├─ PreDelay ─▶ echo loop ─▶ mix · echo · duck ───────────────────────┴─▶ output
//!         └─ Ducker (keyed by the input) ─▶ duck (and, with duck_feedback, the loop's feedback)
//! ```
//!
//! The echo loop and its conversions are the `delay`'s ([`super::delay::block_params_at`]); the core's
//! [`process_send`](enth_dsp::delay::Delay::process_send) feeds the loop the pre-delayed input, keeps the input as the
//! dry path and multiplies the echoes by the ducker's gain per frame (and the feedback too with `duck_feedback`).
//! **Zero added latency.**
//!
//! | Catalogue | Piece | Conversion |
//! | --- | --- | --- |
//! | the `delay`'s eight (`mix` last) | the echo loop | as the `delay` |
//! | `pre_sync`, `pre_delay`, `pre_beats` and the tempo | [`PreDelay`] | as the `reverb_send` ([`super::reverb_send::pre_delay_samples`]) |
//! | `duck` (dB, `cur`), `duck_threshold`, `duck_attack`, `duck_release`, `duck_feedback` (`base`) | [`Ducker`] | as they are |
//!
//! **Bit for bit the `delay` at `duck` 0 dB and `pre_delay` 0 ms** (`x · 1 = x`).
//!
//! **Idle** ([`GlobalProcessor::is_silent`]): the echo loop is idle (its rings all zeros), the pre-delay has nothing
//! left to send and the ducker is at rest. When the loop and the line are quiet the line is cleared and the ducker
//! reset, so the idle path with silent input changes nothing, as the engine's skip requires.

use enth_dsp::delay::Delay as Core;
use enth_dsp::send::{DuckParams, Ducker, PreDelay};
use enth_patch::catalogue::{DelayParam, DelaySendParam};

use super::delay::{DelayIndices, block_params_at};
use super::reverb_send::pre_delay_samples;
use crate::module::{Block, GlobalCx, GlobalParams, GlobalProcessor, GlobalStart, PrepareCfg, SEG};

/// Where the `delay_send`'s table keeps the delay's parameters.
pub const INDICES: DelayIndices = DelayIndices {
    sync: DelaySendParam::Sync.index(),
    time: DelaySendParam::Time.index(),
    beats: DelaySendParam::Beats.index(),
    feedback: DelaySendParam::Feedback.index(),
    ping_pong: DelaySendParam::PingPong.index(),
    low_cut: DelaySendParam::LowCut.index(),
    high_cut: DelaySendParam::HighCut.index(),
    mix: DelaySendParam::Mix.index(),
};

// The first seven are the delay's, in its order (also tested in the catalogue).
const _: () = assert!(DelaySendParam::HighCut.index() == DelayParam::HighCut.index());

fn duck_params(p: GlobalParams<'_>) -> DuckParams {
    DuckParams {
        depth_db: p.cur(DelaySendParam::Duck),
        threshold_db: p.base(DelaySendParam::DuckThreshold),
        attack_ms: p.base(DelaySendParam::DuckAttack),
        release_ms: p.base(DelaySendParam::DuckRelease),
    }
}

/// The delay send.
#[derive(Clone, Debug)]
pub struct DelaySend {
    core: Core,
    pre: PreDelay,
    duck: Ducker,
    send_l: Block,
    send_r: Block,
    gains: Block,
}

impl DelaySend {
    /// Prepare a delay send: the echo loop's rings (as the `delay`) and the 500 ms pre-delay line. Starts idle.
    #[must_use]
    pub fn new(_values: &[f32], cfg: &PrepareCfg) -> Self {
        Self {
            core: Core::new(cfg.sample_rate),
            pre: PreDelay::new(cfg.sample_rate),
            duck: Ducker::new(cfg.sample_rate),
            send_l: [0.0; SEG],
            send_r: [0.0; SEG],
            gains: [1.0; SEG],
        }
    }

    /// The echo loop, for tests and tools.
    #[must_use]
    pub fn core(&self) -> &Core {
        &self.core
    }

    /// The pre-delay line, for tests and tools.
    #[must_use]
    pub fn pre_delay(&self) -> &PreDelay {
        &self.pre
    }

    /// The ducker, for tests and tools.
    #[must_use]
    pub fn ducker(&self) -> &Ducker {
        &self.duck
    }
}

impl GlobalProcessor for DelaySend {
    fn reset(&mut self, _start: &GlobalStart<'_>) {
        self.core.reset();
        self.pre.clear();
        self.duck.reset();
    }

    fn process(&mut self, cx: &mut GlobalCx<'_>) {
        let silent_in = cx.left.iter().all(|x| *x == 0.0) && cx.right.iter().all(|x| *x == 0.0);
        if silent_in && self.is_silent() {
            return;
        }
        let p = block_params_at(
            &INDICES,
            cx.params,
            cx.tempo_bpm,
            self.core.sample_rate(),
            self.core.max_delay(),
        );
        let target = pre_delay_samples(
            cx.params.base(DelaySendParam::PreSync) != 0.0,
            cx.params.base(DelaySendParam::PreDelay),
            cx.params.base(DelaySendParam::PreBeats),
            cx.tempo_bpm,
            self.pre.sample_rate(),
            self.pre.max_delay(),
        );
        self.pre.process(
            target,
            (&*cx.left, &*cx.right),
            (&mut self.send_l, &mut self.send_r),
        );
        self.duck.process(
            &duck_params(cx.params),
            (&*cx.left, &*cx.right),
            &mut self.gains,
        );
        self.core.process_send(
            &p,
            (&self.send_l, &self.send_r),
            &self.gains,
            cx.params.base(DelaySendParam::DuckFeedback) != 0.0,
            cx.left,
            cx.right,
        );
        // Nothing in the loop and nothing left in the line: forget the rest, so the idle path changes nothing.
        if self.core.is_idle() && self.pre.is_drained() {
            self.pre.clear();
            self.duck.reset();
        }
    }

    fn is_silent(&self) -> bool {
        self.core.is_idle() && self.pre.is_clear() && self.duck.is_settled()
    }

    fn copy_state_from(&mut self, other: &Self) {
        if self.core.copy_state_from(&other.core) && self.pre.copy_state_from(&other.pre) {
            self.duck = other.duck;
        }
    }

    fn take_state_from(&mut self, other: &mut Self) {
        if self.core.take_state_from(&mut other.core) && self.pre.take_state_from(&mut other.pre) {
            self.duck = other.duck;
        }
    }

    fn subnormals(&self) -> usize {
        self.core.count_subnormals() + self.pre.count_subnormals()
    }
}
