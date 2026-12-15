//! The `reverb_send` module (lane WID, 2026-12-14): the reverb as a ducked, pre-delayed return (`docs/dsp/send.md`).
//! A hidden kind.
//!
//! ```text
//! input ──┬──────────────────────────────────────────────── dry · dry_gain ──┐
//!         ├─ PreDelay ─▶ reverb network ─▶ wet · wet_gain · duck ─────────────┴─▶ output
//!         └─ Ducker (keyed by the input) ─▶ duck
//! ```
//!
//! The network, its parameter conversions ([`super::reverb::core_params`]), its input sanitising and its idle logic
//! are the `reverb`'s; the first ten parameters are the `reverb`'s too, spec for spec. The core's
//! [`process_send`](enth_dsp::reverb::Reverb::process_send) feeds the network the pre-delayed signal while the dry
//! path stays the undelayed input, and multiplies the wet path by the ducker's gain per frame. **Zero added latency**:
//! the dry path is never delayed, and the ducker has no look-ahead.
//!
//! | Catalogue | Piece | Conversion |
//! | --- | --- | --- |
//! | the `reverb`'s ten | the network | as the `reverb` (`cur`) |
//! | `pre_sync`, `pre_delay`, `pre_beats` and the tempo | [`PreDelay`] | synced: `round(num·60·sr / (den·bpm))`; else `round(ms·sr/1000)`; clamped to 500 ms (`base`: not modulatable) |
//! | `duck` (dB, `cur`), `duck_threshold`, `duck_attack`, `duck_release` (`base`) | [`Ducker`] | as they are |
//!
//! **Bit for bit the `reverb` at `duck` 0 dB and `pre_delay` 0 ms**: a pre-delay of 0 passes its input through
//! unchanged, a ducker at depth 0 writes gains of exactly 1, and `x · 1 = x`.
//!
//! **Idle**: as the `reverb`'s wrapper, once the input and the output have been exact zeros for a while and a scan
//! finds the network empty; the pre-delay must also have nothing left to send. Going idle clears the pre-delay line
//! and resets the ducker, so the idle path (silent input: return at once) is what the engine's skip gives.

use enth_dsp::delay;
use enth_dsp::reverb::Reverb as Core;
use enth_dsp::send::{DuckParams, Ducker, PreDelay, pre_delay_for_ms};
use enth_patch::catalogue::{Beats, ReverbParam, ReverbSendParam};

use super::reverb::{SCAN_FIRST, SCAN_MAX, core_params, is_zero, sanitize};
use crate::module::{Block, GlobalCx, GlobalParams, GlobalProcessor, GlobalStart, PrepareCfg, SEG};

/// The pre-delay in samples: `beats` of the tempo when `sync`, else `ms`; clamped into `0..=max` (a synced length is
/// at least one sample). Shared with the `delay_send`.
#[must_use]
pub fn pre_delay_samples(
    sync: bool,
    ms: f32,
    beats: f32,
    tempo_bpm: f64,
    sample_rate: f32,
    max: usize,
) -> usize {
    if sync {
        let item = Beats::from_value(beats).unwrap_or(Beats::ThirtySecond);
        let (num, den) = item.length();
        delay::delay_for_beats(num, den, tempo_bpm, sample_rate, max)
    } else {
        pre_delay_for_ms(ms, sample_rate, max)
    }
}

/// The ducker's settings for one segment.
fn duck_params(p: GlobalParams<'_>) -> DuckParams {
    DuckParams {
        depth_db: p.cur(ReverbSendParam::Duck),
        threshold_db: p.base(ReverbSendParam::DuckThreshold),
        attack_ms: p.base(ReverbSendParam::DuckAttack),
        release_ms: p.base(ReverbSendParam::DuckRelease),
    }
}

/// The pre-delay for one segment.
fn pre_target(p: GlobalParams<'_>, tempo_bpm: f64, pre: &PreDelay) -> usize {
    pre_delay_samples(
        p.base(ReverbSendParam::PreSync) != 0.0,
        p.base(ReverbSendParam::PreDelay),
        p.base(ReverbSendParam::PreBeats),
        tempo_bpm,
        pre.sample_rate(),
        pre.max_delay(),
    )
}

/// One of the patch `values`, or the catalogue default if the slice is too short.
fn value(values: &[f32], p: ReverbParam) -> f32 {
    values.get(p.index()).copied().unwrap_or(p.spec().default)
}

/// The reverb send.
#[derive(Clone, Debug)]
pub struct ReverbSend {
    core: Core,
    pre: PreDelay,
    duck: Ducker,
    /// See the `reverb` wrapper's fields of the same names.
    idle: bool,
    quiet: u32,
    scan_at: u32,
    /// The pre-delayed input of the current segment, and the ducker's gains (scratch, no allocation).
    send_l: Block,
    send_r: Block,
    gains: Block,
}

impl ReverbSend {
    /// Prepare a reverb send: the network (as the `reverb`) and the 500 ms pre-delay line. Starts idle.
    #[must_use]
    pub fn new(values: &[f32], cfg: &PrepareCfg) -> Self {
        let mut core = Core::prepare(cfg.sample_rate);
        core.set_params(&core_params(|p| value(values, p)));
        Self {
            core,
            pre: PreDelay::new(cfg.sample_rate),
            duck: Ducker::new(cfg.sample_rate),
            idle: true,
            quiet: 0,
            scan_at: SCAN_FIRST,
            send_l: [0.0; SEG],
            send_r: [0.0; SEG],
            gains: [1.0; SEG],
        }
    }

    /// The network, for tests and tools.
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

    fn go_idle(&mut self) {
        self.idle = true;
        self.pre.clear();
        self.duck.reset();
    }
}

impl GlobalProcessor for ReverbSend {
    fn reset(&mut self, start: &GlobalStart<'_>) {
        self.core.reset();
        // The first ten parameters are the reverb's, in its order.
        self.core
            .set_params(&core_params(|p| start.params.base(p.index())));
        self.go_idle();
        self.quiet = 0;
        self.scan_at = SCAN_FIRST;
    }

    fn process(&mut self, cx: &mut GlobalCx<'_>) {
        sanitize(cx.left);
        sanitize(cx.right);
        let input_silent = is_zero(cx.left) && is_zero(cx.right);
        if self.idle {
            if input_silent {
                return;
            }
            self.core.restart_from_silence();
            self.idle = false;
        }
        self.core
            .set_params(&core_params(|p| cx.params.cur(p.index())));
        let target = pre_target(cx.params, cx.tempo_bpm, &self.pre);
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
        self.core
            .process_send(&self.send_l, &self.send_r, &self.gains, cx.left, cx.right);

        if input_silent && is_zero(cx.left) && is_zero(cx.right) {
            self.quiet = self.quiet.saturating_add(SEG as u32);
            if self.quiet >= self.scan_at {
                if self.pre.is_drained() && self.core.is_state_zero() {
                    self.go_idle();
                } else {
                    self.scan_at = self.scan_at.saturating_mul(2).min(SCAN_MAX);
                }
            }
        } else {
            self.quiet = 0;
            self.scan_at = SCAN_FIRST;
        }
    }

    fn is_silent(&self) -> bool {
        self.idle
    }

    fn copy_state_from(&mut self, other: &Self) {
        if self.core.copy_state_from(&other.core) && self.pre.copy_state_from(&other.pre) {
            self.duck = other.duck;
            self.idle = other.idle;
            self.quiet = other.quiet;
            self.scan_at = other.scan_at;
        }
    }

    fn take_state_from(&mut self, other: &mut Self) {
        if self.core.sample_rate().to_bits() == other.core.sample_rate().to_bits()
            && self.pre.take_state_from(&mut other.pre)
        {
            core::mem::swap(&mut self.core, &mut other.core);
            self.duck = other.duck;
            self.idle = other.idle;
            self.quiet = other.quiet;
            self.scan_at = other.scan_at;
        }
    }

    fn subnormals(&self) -> usize {
        self.core.count_subnormals() + self.pre.count_subnormals()
    }
}

// The send's first ten parameters are the reverb's, in its order (also tested in the catalogue).
const _: () = {
    assert!(ReverbSendParam::HighDamp.index() == ReverbParam::HighDamp.index());
    assert!(ReverbSendParam::Dry.index() == ReverbParam::Dry.index());
};
