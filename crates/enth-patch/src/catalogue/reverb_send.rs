//! `reverb_send`: the reverb as a ducked, pre-delayed return (lane WID, 2026-12-14; `docs/dsp/send.md`). **A hidden
//! kind** ([`ModuleSpec::hidden`](super::ModuleSpec::hidden)): accepted by key in patches, the engine and the CLI,
//! listed nowhere until a listener has heard it.
//!
//! **The first ten parameters are the `reverb`'s, the same specs in the same order** ([`REVERB_PARAMS`]): the same
//! network, the same conversions (`reverb.rs`), so a `reverb` becomes a `reverb_send` by changing its kind and
//! appending the send's parameters. Then the send's own:
//!
//! - `pre_delay` (or `pre_beats` with `pre_sync` on) delays what enters the network, **never the dry path**: the
//!   tail starts that much later, so the attack of the dry sound stays clear. A change crossfades over 20 ms; the line
//!   holds 500 ms, so a synced length past it (1/8 below 60 BPM) plays at 500 ms.
//! - The **ducker** listens to the dry signal (the input, before anything of this module) and turns the wet path
//!   down by up to `duck` dB while the dry signal is at `duck_threshold` or above, less below it in proportion to its
//!   level; it lets go at `duck_release` once the dry signal stops, so the tail blooms in the gaps. No look-ahead: the
//!   wet path is late by the pre-delay and the network, so a few milliseconds of `duck_attack` catch it.
//! - `duck` 0 dB with `pre_delay` 0 ms is the plain `reverb` bit for bit.
//!
//! No `mix`, like the `reverb` (its `dry` and `wet` are the mix). At its defaults it is **a gentle useful setting**:
//! the reverb's defaults, 30 ms of pre-delay, and the tail 9 dB down while the dry sound plays.

use enth_params::{EnumItem, ParamSpec, Scale, Unit, params};

use super::{BEATS, Beats, ReverbParam, SMOOTH};

/// The synced pre-delays: the shared [`BEATS`] list from its first item to an eighth note, so every item fits the
/// 500 ms line at 60 BPM. Its indices are `Beats`' (decode a value with [`Beats::from_value`]).
pub const PRE_BEATS: &[EnumItem] = BEATS.as_slice().split_at(Beats::Eighth.index() + 1).0;

params! {
    /// Parameters of the `reverb_send` module, in spec order.
    pub enum ReverbSendParam in REVERB_SEND_PARAMS {
        Dry = *ReverbParam::Dry.spec(),
        Wet = *ReverbParam::Wet.spec(),
        Room = *ReverbParam::Room.spec(),
        Decay = *ReverbParam::Decay.spec(),
        Early = *ReverbParam::Early.spec(),
        Detune = *ReverbParam::Detune.spec(),
        LowCut = *ReverbParam::LowCut.spec(),
        HighCut = *ReverbParam::HighCut.spec(),
        LowDamp = *ReverbParam::LowDamp.spec(),
        HighDamp = *ReverbParam::HighDamp.spec(),
        PreDelay = ParamSpec::float("pre_delay", "Pre-delay", Unit::Ms, 0.0, 250.0, Scale::Linear, 30.0)
            .basic("A gap before the reverb starts, when pre-sync is off: the dry attack stays clear and the room sounds larger."),
        PreSync = ParamSpec::toggle("pre_sync", "Pre-delay sync", false)
            .intermediate("On: the pre-delay is a note division of the song's tempo. Off: it is milliseconds."),
        PreBeats = ParamSpec::enumeration("pre_beats", "Pre-delay beats", PRE_BEATS, Beats::ThirtySecond.index())
            .intermediate("The pre-delay when pre-sync is on, from 1/64 to an eighth note."),
        Duck = ParamSpec::float("duck", "Duck", Unit::Db, 0.0, 30.0, Scale::Linear, 9.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("How far the reverb is turned down while the dry sound plays, so it blooms in the gaps: 0 dB never ducks."),
        DuckThreshold = ParamSpec::float("duck_threshold", "Duck threshold", Unit::Db, -60.0, 0.0, Scale::Linear, -30.0)
            .intermediate("The dry level at which the full duck applies; quieter dry sound ducks less, in proportion."),
        DuckAttack = ParamSpec::float("duck_attack", "Duck attack", Unit::Ms, 0.1, 100.0, Scale::Log, 5.0)
            .advanced("How fast the reverb goes down when the dry sound starts."),
        DuckRelease = ParamSpec::float("duck_release", "Duck release", Unit::Ms, 10.0, 2_000.0, Scale::Log, 300.0)
            .intermediate("How fast the reverb comes back when the dry sound stops: longer blooms more slowly."),
    }
}
