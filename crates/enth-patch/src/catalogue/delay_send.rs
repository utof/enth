//! `delay_send`: the delay as a ducked, pre-delayed return (lane WID, 2026-12-14; `docs/dsp/send.md`). **A hidden
//! kind** ([`ModuleSpec::hidden`](super::ModuleSpec::hidden)): accepted by key in patches, the engine and the CLI,
//! listed nowhere until a listener has heard it.
//!
//! **The first seven parameters are the `delay`'s, the same specs in the same order** ([`DELAY_PARAMS`]), and `mix`
//! is last, as in the `delay` (catalogue rule 4). Between them, the send's own:
//!
//! - `pre_delay` (or `pre_beats` with `pre_sync` on) delays what enters the echo loop, never the dry path: an offset
//!   added to the echo time, for a synced delay that lands a little late. A change crossfades over 20 ms.
//! - The **ducker** listens to the dry signal and turns the echoes down by up to `duck` dB while it is at
//!   `duck_threshold` or above (less below, in proportion to its level), letting go at `duck_release`: the echoes
//!   come up in the gaps of a phrase. With `duck_feedback` the returning repeats are ducked too (as Bitwig's Delay+
//!   does), so the echoes of a busy phrase pile up less.
//! - `duck` 0 dB with `pre_delay` 0 ms is the plain `delay` bit for bit.
//!
//! At its defaults it is **a gentle useful setting**: the delay's defaults, no pre-delay, and the echoes 9 dB down
//! while the dry sound plays.

use enth_params::{ParamSpec, Scale, Unit, params};

use super::reverb_send::PRE_BEATS;
use super::{Beats, DelayParam, SMOOTH};

params! {
    /// Parameters of the `delay_send` module, in spec order.
    pub enum DelaySendParam in DELAY_SEND_PARAMS {
        Sync = *DelayParam::Sync.spec(),
        Time = *DelayParam::Time.spec(),
        Beats = *DelayParam::Beats.spec(),
        Feedback = *DelayParam::Feedback.spec(),
        PingPong = *DelayParam::PingPong.spec(),
        LowCut = *DelayParam::LowCut.spec(),
        HighCut = *DelayParam::HighCut.spec(),
        PreDelay = ParamSpec::float("pre_delay", "Pre-delay", Unit::Ms, 0.0, 250.0, Scale::Linear, 0.0)
            .intermediate("Extra time before the first echo, when pre-sync is off: an offset on top of the delay time."),
        PreSync = ParamSpec::toggle("pre_sync", "Pre-delay sync", false)
            .intermediate("On: the pre-delay is a note division of the song's tempo. Off: it is milliseconds."),
        PreBeats = ParamSpec::enumeration("pre_beats", "Pre-delay beats", PRE_BEATS, Beats::ThirtySecond.index())
            .intermediate("The pre-delay when pre-sync is on, from 1/64 to an eighth note."),
        Duck = ParamSpec::float("duck", "Duck", Unit::Db, 0.0, 30.0, Scale::Linear, 9.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("How far the echoes are turned down while the dry sound plays, so they come up in the gaps: 0 dB never ducks."),
        DuckThreshold = ParamSpec::float("duck_threshold", "Duck threshold", Unit::Db, -60.0, 0.0, Scale::Linear, -30.0)
            .intermediate("The dry level at which the full duck applies; quieter dry sound ducks less, in proportion."),
        DuckAttack = ParamSpec::float("duck_attack", "Duck attack", Unit::Ms, 0.1, 100.0, Scale::Log, 5.0)
            .advanced("How fast the echoes go down when the dry sound starts."),
        DuckRelease = ParamSpec::float("duck_release", "Duck release", Unit::Ms, 10.0, 2_000.0, Scale::Log, 300.0)
            .intermediate("How fast the echoes come back when the dry sound stops: longer swells more slowly."),
        DuckFeedback = ParamSpec::toggle("duck_feedback", "Duck feedback", false)
            .advanced("Also ducks the repeats inside the loop, so the echoes of a busy phrase pile up less."),
        Mix = *DelayParam::Mix.spec(),
    }
}
