//! `attack`: a short sound from the patch's own assets, played once at each note's start (lane TEX, 2026-12-15),
//! **hidden** ([`ModuleSpec::hidden`](super::ModuleSpec::hidden)): patches, the engine and the CLI accept it by key and
//! address, and no list shows it until a listing lane gives it a lesson, an answer-code row and a guide page. It is the
//! first kind that plays an asset ([`super::ASSET_KINDS`], docs/assets.md): the module's `asset` names the entry, `enth
//! asset add PATCH SOUND --to attack1` puts it there. The reader is `enth_dsp::sample`; `docs/dsp/attack.md` has the
//! measurements.
//!
//! # The description, as the meanings assume it
//!
//! - **Once per note.** A note starts the sound at `start` into it; it plays to its end (or to `length`, then fades
//!   out over `fade`) and is silent after, whatever the gate does: an attack layer over a synthesised sustain. A
//!   start inside the sound fades in over 1 ms (a raised cosine), so it never clicks; at 0 the sound starts as it was
//!   recorded. A mono retrigger restarts it while the old sound fades out over 2.5 ms.
//! - **Pitch.** With `track` off the sound plays at its own speed on every note (a fixed transient: a click, a
//!   breath, a hammer); with `track` on it plays at the note's pitch, at its own speed on `root`, an octave up 12 keys
//!   higher, and follows bends and glide. `semi` and `fine` transpose it either way. The resampler is a 2× oversampled
//!   mip-map read by a 6-point polynomial (`enth_dsp::sample`): flat within 0.05 dB up to 0.45 of the asset's rate,
//!   every transposition keeping only what lands below 0.45 of the output rate; a transposed band-limited saw shows
//!   no aliasing above PCM16's own floor (about −88 dB).
//! - **Level.** `level` as every generator's; `velocity` is how much the note's velocity sets the level: the gain is
//!   `1 − velocity + velocity · v` for a note of velocity `v` (0 % plays every note at full level).
//! - **No asset, or a missing one:** silence (the patch still loads, renders and lists the asset to recover).
//!
//! Nothing is structural: the asset is the module's binding, not a parameter, and a change of it recompiles the plan
//! (the swap crossfades). `level`, `semi` and `fine` are modulatable.

use enth_params::{ParamSpec, Scale, Unit, params};

use super::SMOOTH;

/// The `length` that means the whole sound (the top of its range), ms.
pub const ATTACK_WHOLE_MS: f32 = 20_000.0;

params! {
    /// Parameters of the `attack` module, in spec order.
    pub enum AttackParam in ATTACK_PARAMS {
        Level = ParamSpec::float("level", "Level", Unit::Percent, 0.0, 100.0, Scale::Linear, 100.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("Output level of the attack layer into the voice, as a linear percentage.")
            .moves("loudness.lufs_i"),
        Start = ParamSpec::float("start", "Start", Unit::Ms, 0.0, 2_000.0, Scale::Power(2.0), 0.0)
            .intermediate("Where in the sound each note starts, in ms: 0 plays it from its beginning; later skips its first part (with a 1 ms fade-in).")
            .moves("envelope.attack_ms"),
        Track = ParamSpec::toggle("track", "Key track", false)
            .intermediate("Off plays the sound at its own speed on every note (a fixed click or breath); on plays it at the note's pitch, at its own speed on the root key, following bends."),
        Root = ParamSpec::int("root", "Root key", Unit::None, 0, 127, 60)
            .advanced("With key tracking on, the MIDI key on which the sound plays at its own speed (60 is middle C)."),
        Semi = ParamSpec::float("semi", "Semitones", Unit::Semitones, -48.0, 48.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("Transposition in semitones, with key tracking on or off: +12 plays the sound twice as fast, an octave up.")
            .moves("pitch.f0_hz"),
        Fine = ParamSpec::float("fine", "Fine", Unit::Cents, -100.0, 100.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("Fine transposition in cents.")
            .moves("pitch.f0_hz"),
        Length = ParamSpec::float("length", "Length", Unit::Ms, 1.0, ATTACK_WHOLE_MS, Scale::Log, ATTACK_WHOLE_MS)
            .intermediate("How long the sound plays before it fades out, in ms of what you hear; the top plays the whole sound.")
            .moves("envelope.decay_ms"),
        Fade = ParamSpec::float("fade", "Fade", Unit::Ms, 1.0, 5_000.0, Scale::Log, 10.0)
            .intermediate("How long the fade-out after the length takes, in ms (a raised cosine).")
            .moves("envelope.decay_ms"),
        Velocity = ParamSpec::float("velocity", "Velocity", Unit::Percent, 0.0, 100.0, Scale::Linear, 50.0)
            .intermediate("How much the note's velocity sets the layer's level: 0 % plays every note at full level, 100 % scales it by the velocity.")
            .moves("loudness.lufs_i"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nine_parameters_in_the_design_pages_order() {
        let keys: Vec<&str> = ATTACK_PARAMS.iter().map(|s| s.key).collect();
        assert_eq!(
            keys,
            [
                "level", "start", "track", "root", "semi", "fine", "length", "fade", "velocity"
            ]
        );
        assert_eq!(AttackParam::Velocity.index(), 8);
        assert_eq!(
            ATTACK_PARAMS[AttackParam::Length.index()].max().to_bits(),
            ATTACK_WHOLE_MS.to_bits()
        );
        for p in [AttackParam::Level, AttackParam::Semi, AttackParam::Fine] {
            assert!(ATTACK_PARAMS[p.index()].flags.modulatable, "{p:?}");
        }
        for p in [
            AttackParam::Start,
            AttackParam::Track,
            AttackParam::Root,
            AttackParam::Length,
            AttackParam::Fade,
            AttackParam::Velocity,
        ] {
            assert!(!ATTACK_PARAMS[p.index()].flags.modulatable, "{p:?}");
        }
    }
}
