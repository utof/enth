//! The `attack` module (lane TEX, 2026-12-15; a hidden kind): a short sound from the patch's assets, played once at
//! each note's start. The parameters and their meanings are `enth-patch/src/catalogue/attack.rs`; the reader is
//! `enth_dsp::sample`; `docs/dsp/attack.md` has the measurements.
//!
//! - **The asset.** The plan gives the module its asset when it compiles ([`Attack::attach`], from the patch's
//!   bindings): the samples are prepared there (`enth_dsp::sample::shared`, off the audio thread, kept per thread by
//!   the asset's id so a recompile that keeps the asset prepares nothing). No asset, or a missing one: silence. The
//!   audio thread never decodes, allocates or blocks; a retired plan drops its `Arc` on the main thread.
//! - **Per segment, per voice:** the step from the segment's mean pitch (`pitch_prev`/`pitch_cur`: bends and glide)
//!   with key tracking on, or none with it off, plus the mean of `semi` and `fine`; the rate `asset_rate /
//!   sample_rate` times `2^(semitones / 12)` in `f64`, rounded once to a 32.32 step. The envelope (1 until `length`,
//!   then a raised cosine down over `fade`) is taken at the segment's two ends and ramped between them, as is the
//!   level.
//! - **Declicks, per sample:** a note that starts inside the sound (`start` above 0) fades in with a raised cosine
//!   over [`FADE_IN_MS`]; a retrigger (a mono note-on on a voice that sounds) restarts the sound while the old read
//!   fades out with a raised cosine over [`RETRIGGER_MS`], from the level it had reached (the fade-in's too, when it
//!   was still fading in). Every read still fading keeps fading through later retriggers: a voice holds up to
//!   [`TAILS`] of them, as many as the fade spans segments at the highest supported rate, so none is ever cut short
//!   (RV5 A1, 2026-12-15: one slot cut the older read to 0 when two retriggers came less than 2.5 ms apart).
//! - **Done:** a voice whose envelope reached 0 or whose read passed the sound's end writes zeros and reads nothing.
//! - **Audio routes out:** what travels is the output before the `level` ramp (with the envelope and velocity).

use std::sync::Arc;

use enth_dsp::sample::{Bank, Reader, shared, step};
use enth_dsp::util::math::{cos, exp2};
use enth_patch::Asset;
use enth_patch::catalogue::{ATTACK_WHOLE_MS, AttackParam};

use crate::module::{
    MAX_SAMPLE_RATE, MAX_VOICES, PrepareCfg, RAMP, SEG, VoiceCx, VoiceProcessor, VoiceStart,
};

/// The fade-in of a note that starts inside the sound, ms.
pub const FADE_IN_MS: f32 = 1.0;

/// The fade-out of the old read when a mono note-on restarts the sound, ms.
pub const RETRIGGER_MS: f32 = 2.5;

/// The most reads one voice has fading out at once. A retrigger lands at most once per segment and its tail lives
/// for [`RETRIGGER_MS`] rounded up to whole segments: 30 at the highest supported rate (960 samples at 384 kHz), so a
/// new tail never finds the slots full (checked below).
pub const TAILS: usize = 30;

const _: () =
    assert!(TAILS * SEG >= (RETRIGGER_MS as f64 * 0.001 * MAX_SAMPLE_RATE as f64 + 0.5) as usize);

/// A raised cosine rising from 0 to 1 over `n` samples, at sample `i` (0-based; 1 from `n − 1` on).
fn rise(i: u32, n: u32) -> f32 {
    let x = (f64::from(i + 1) / f64::from(n)).min(1.0);
    (0.5 - 0.5 * cos(core::f64::consts::PI * x)) as f32
}

/// A read fading out after a retrigger.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tail {
    read: Reader,
    /// Its gain when the fade began.
    gain: f32,
    /// Samples of the fade done.
    at: u32,
}

impl Tail {
    const NONE: Tail = Tail {
        read: Reader::new(0),
        gain: 0.0,
        at: 0,
    };
}

/// The reads fading out on one voice, oldest first (the order they are summed in).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tails {
    slot: [Tail; TAILS],
    len: usize,
}

impl Tails {
    const NONE: Tails = Tails {
        slot: [Tail::NONE; TAILS],
        len: 0,
    };

    /// Add the newest. With every slot taken (never, by [`TAILS`]'s choice) the oldest, the nearest its end, goes.
    fn push(&mut self, tail: Tail) {
        if self.len == TAILS {
            self.slot.copy_within(1.., 0);
            self.len -= 1;
        }
        self.slot[self.len] = tail;
        self.len += 1;
    }
}

/// One voice's read.
#[derive(Clone, Copy, Debug, PartialEq)]
struct VoiceState {
    read: Reader,
    /// Output samples since the note started (saturating).
    age: u32,
    /// The velocity's gain for this note.
    gain: f32,
    /// The envelope at the end of the last segment.
    env: f32,
    /// Nothing more to play.
    done: bool,
    /// Samples of the fade-in done, while a note that started inside the sound fades in.
    fading_in: Option<u32>,
    /// Reads fading out (retriggers).
    tails: Tails,
}

impl VoiceState {
    const fn silent() -> Self {
        Self {
            read: Reader::new(0),
            age: 0,
            gain: 0.0,
            env: 0.0,
            done: true,
            fading_in: None,
            tails: Tails::NONE,
        }
    }

    /// A note's start: `start_ms` into the sound, at `gain`.
    fn start(bank: &Bank, start_ms: f32, gain: f32) -> Self {
        let frames = f64::from(start_ms) * 0.001 * f64::from(bank.rate());
        Self {
            read: Reader::new((frames * 4_294_967_296.0).round() as u64),
            age: 0,
            gain,
            env: 1.0,
            done: false,
            fading_in: (start_ms > 0.0).then_some(0),
            tails: Tails::NONE,
        }
    }
}

/// The attack layer.
#[derive(Clone)]
pub struct Attack {
    sample_rate: f32,
    /// [`FADE_IN_MS`] and [`RETRIGGER_MS`] in samples (at least 1).
    fade_in: u32,
    retrigger: u32,
    bank: Option<Arc<Bank>>,
    /// The asset's id, its first 8 bytes (0 without one): [`Attack::texture`].
    key: u64,
    /// One state per voice slot ([`MAX_VOICES`]), on the heap: with [`TAILS`] fading reads each it is about 32 KB,
    /// allocated when the plan is prepared, never on the audio thread.
    voice: Vec<VoiceState>,
}

impl core::fmt::Debug for Attack {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Attack")
            .field("sample_rate", &self.sample_rate)
            .field("asset", &self.key)
            .field("frames", &self.bank.as_ref().map(|b| b.frames()))
            .finish_non_exhaustive()
    }
}

/// `ms` in samples at `sample_rate`, at least 1.
fn samples(ms: f32, sample_rate: f32) -> u32 {
    ((f64::from(ms) * 0.001 * f64::from(sample_rate)).round() as u32).max(1)
}

/// The envelope `age` samples into the note at `sample_rate`: 1 until `length`, then a raised cosine down over `fade`,
/// then 0; always 1 at the top of `length` (the whole sound).
fn envelope(sample_rate: f32, age: u32, length_ms: f32, fade_ms: f32) -> f32 {
    if length_ms >= ATTACK_WHOLE_MS {
        return 1.0;
    }
    let t_ms = f64::from(age) * 1000.0 / f64::from(sample_rate);
    let past = t_ms - f64::from(length_ms);
    if past <= 0.0 {
        1.0
    } else if past >= f64::from(fade_ms) {
        0.0
    } else {
        (0.5 + 0.5 * cos(core::f64::consts::PI * past / f64::from(fade_ms))) as f32
    }
}

impl Attack {
    /// Prepare an `attack` without an asset (silent until [`attach`](Self::attach)).
    #[must_use]
    pub fn new(_values: &[f32], cfg: &PrepareCfg) -> Self {
        Self {
            sample_rate: cfg.sample_rate,
            fade_in: samples(FADE_IN_MS, cfg.sample_rate),
            retrigger: samples(RETRIGGER_MS, cfg.sample_rate),
            bank: None,
            key: 0,
            voice: vec![VoiceState::silent(); MAX_VOICES],
        }
    }

    /// Give it the asset it plays (`None`, or an asset whose data is missing: silence). At plan compile only: the
    /// first plan on this thread to play an asset prepares it (about 50 ms per second of sound, and 8 times the PCM16
    /// data in memory; docs/dsp/attack.md), and later plans share that preparation while one holds it.
    pub fn attach(&mut self, asset: Option<&Asset>) {
        self.bank = None;
        self.key = 0;
        if let Some((a, pcm)) = asset.and_then(|a| a.pcm().map(|pcm| (a, pcm))) {
            let id = a.id();
            self.bank = Some(shared(id.0, a.rate(), pcm));
            let mut k = [0u8; 8];
            k.copy_from_slice(&id.0[..8]);
            // Never 0, which means no asset.
            self.key = u64::from_le_bytes(k) | 1;
        }
    }

    /// The asset it plays (0: none). A change between two plans is another sound, so the swap crossfades.
    #[must_use]
    pub fn texture(&self) -> u64 {
        self.key
    }
}

impl VoiceProcessor for Attack {
    fn start_voice(&mut self, start: &VoiceStart<'_>) {
        let p = &start.params;
        let v = start.voice;
        self.voice[v] = match &self.bank {
            Some(bank) => {
                let s = p.base(AttackParam::Velocity) * 0.01;
                let gain = 1.0 - s + s * start.notes.velocity[v];
                VoiceState::start(bank, p.base(AttackParam::Start), gain)
            }
            None => VoiceState::silent(),
        };
    }

    fn process(&mut self, cx: &mut VoiceCx<'_>) {
        let p = cx.params;
        let Some(bank) = self.bank.as_deref() else {
            for &v in cx.voices {
                cx.io[v] = [0.0; SEG];
                if let Some(pre) = cx.pre_level.as_deref_mut() {
                    pre[v] = [0.0; SEG];
                }
            }
            return;
        };
        let track = p.base(AttackParam::Track) >= 0.5;
        let root = p.base(AttackParam::Root);
        let length_ms = p.base(AttackParam::Length);
        let fade_ms = p.base(AttackParam::Fade);
        let start_ms = p.base(AttackParam::Start);
        let sensitivity = p.base(AttackParam::Velocity) * 0.01;
        let speed = f64::from(bank.rate()) / f64::from(self.sample_rate);
        for &v in cx.voices {
            let st = &mut self.voice[v];
            // A mono retrigger: the sounding read fades out while the sound starts again, and the reads already
            // fading keep fading.
            if cx.notes.trigger[v] && !cx.notes.fresh[v] {
                let old = *st;
                *st = VoiceState::start(
                    bank,
                    start_ms,
                    1.0 - sensitivity + sensitivity * cx.notes.velocity[v],
                );
                st.tails = old.tails;
                if !old.done {
                    // From the level its last sample had: the envelope's, and the fade-in's while it was fading in.
                    let gain = old.gain * old.env;
                    let gain = old.fading_in.map_or(gain, |at| {
                        gain * at.checked_sub(1).map_or(0.0, |i| rise(i, self.fade_in))
                    });
                    st.tails.push(Tail {
                        read: old.read,
                        gain,
                        at: 0,
                    });
                }
            }
            let semitones = |pitch: f32, semi: f32, fine: f32| {
                let key = if track { pitch - root } else { 0.0 };
                key + semi + fine * 0.01
            };
            let mean = f32::midpoint(
                semitones(
                    cx.notes.pitch_prev[v],
                    p.prev(AttackParam::Semi, v),
                    p.prev(AttackParam::Fine, v),
                ),
                semitones(
                    cx.notes.pitch_cur[v],
                    p.cur(AttackParam::Semi, v),
                    p.cur(AttackParam::Fine, v),
                ),
            );
            let inc = step(speed * exp2(f64::from(mean) / 12.0));
            // The tails, oldest first: the first is read straight into the sum (one tail gives the bits it always
            // gave), each later one into its own block and added.
            let mut tail_out = [0.0f32; SEG];
            let mut kept = 0;
            for n in 0..st.tails.len {
                let mut tail = st.tails.slot[n];
                let mut own = [0.0f32; SEG];
                let block = if n == 0 { &mut tail_out } else { &mut own };
                tail.read.read(bank, inc, block);
                for (i, t) in (tail.at..).zip(block.iter_mut()) {
                    *t *= tail.gain * (1.0 - rise(i, self.retrigger));
                }
                if n > 0 {
                    for (t, o) in tail_out.iter_mut().zip(&own) {
                        *t += o;
                    }
                }
                tail.at += SEG as u32;
                if tail.at < self.retrigger {
                    st.tails.slot[kept] = tail;
                    kept += 1;
                }
            }
            st.tails.len = kept;
            let out = &mut cx.io[v];
            if st.done {
                *out = tail_out;
            } else {
                st.read.read(bank, inc, out);
                st.age = st.age.saturating_add(SEG as u32);
                let env1 = envelope(self.sample_rate, st.age, length_ms, fade_ms);
                let (g0, g1) = (st.gain * st.env, st.gain * env1);
                for (o, ramp) in out.iter_mut().zip(RAMP) {
                    *o *= g0 + (g1 - g0) * ramp;
                }
                if let Some(at) = st.fading_in {
                    for (i, o) in (at..).zip(out.iter_mut()) {
                        *o *= rise(i, self.fade_in);
                    }
                    let at = at + SEG as u32;
                    st.fading_in = (at < self.fade_in).then_some(at);
                }
                for (o, t) in out.iter_mut().zip(&tail_out) {
                    *o += t;
                }
                st.env = env1;
                if env1 == 0.0 || st.read.pos >= bank.end() {
                    st.done = true;
                }
            }
            if let Some(pre) = cx.pre_level.as_deref_mut() {
                pre[v] = *out;
            }
            let (l0, l1) = (
                p.prev(AttackParam::Level, v) * 0.01,
                p.cur(AttackParam::Level, v) * 0.01,
            );
            if l0 != 1.0 || l1 != 1.0 {
                for (o, ramp) in out.iter_mut().zip(RAMP) {
                    *o *= l0 + (l1 - l0) * ramp;
                }
            }
        }
    }

    fn copy_state_from(&mut self, other: &Self) {
        self.voice.copy_from_slice(&other.voice);
    }

    fn subnormals(&self) -> usize {
        self.voice
            .iter()
            .filter(|s| s.env.is_subnormal() || s.gain.is_subnormal())
            .count()
    }
}
