//! `grain`: a cloud of short grains read from the patch's own assets (lane TEX, 2026-12-15), **hidden**
//! ([`ModuleSpec::hidden`](super::ModuleSpec::hidden)): patches, the engine and the CLI accept it by key and address,
//! and no list shows it until a listing lane gives it a lesson, an answer-code row and a guide page. It plays an asset
//! ([`super::ASSET_KINDS`], docs/assets.md): the module's `asset` names the entry, `enth asset add PATCH SOUND --to
//! grain1` puts it there. The reader is `enth_dsp::sample`, as `attack`'s; `docs/dsp/grain.md` has the measurements.
//!
//! # The description, as the meanings assume it
//!
//! - **Grains.** Each note starts a stream of grains, `density` per second at regular onsets from the note-on, each
//!   `length` long, read from the asset at `position` (0 % starts at the sound's start, 100 % ends at its end) plus a
//!   random offset of up to `position_spread` of the sound either way, under a window whose edges are raised cosines
//!   (`shape` 0 %: all edge, a Hann bell; 100 %: 5 % edges, flat between; never under 1 ms), panned at random up to
//!   `stereo_spread`. At most 8 grains sound at once per voice: a grain due while 8 sound is skipped, so a dense, long
//!   setting thins itself.
//! - **Pitch.** With `track` on (the default) the grains play at the note's pitch, at the sound's own speed on `root`,
//!   following bends and glide; with it off at the sound's own speed on every key. `semi` and `fine` transpose them
//!   either way, and each grain draws its own offset of up to `pitch_spread` semitones either way.
//! - **Seeded.** Every draw (offset, pitch, pan) comes from the module's `seed`, its id and the note's index, never
//!   from the render seed: the same patch and notes give the same grains everywhere, and another `seed` another cloud.
//! - **Level.** The overlapping grains are summed and scaled by `1/√overlap` (the mean number sounding, `density ×
//!   length`, at least 1 and at most 8), so the level stays about the same at any density; then `level`.
//! - **No asset, or a missing one:** silence (the patch still loads, renders and lists the asset to recover).
//!
//! Nothing is structural. `level`, `position`, `position_spread`, `length`, `density`, `semi`, `fine`,
//! `pitch_spread`, `shape` and `stereo_spread` are modulatable: a grain takes its position, length, window, pitch
//! offset and pan when it starts, and every sounding grain follows the voice's pitch (`semi`, `fine`, the note) each
//! segment. It plays in stereo, so an enabled `grain` turns the plan's stereo voice path on.

use enth_params::{ParamSpec, Scale, Unit, params};

use super::SMOOTH;

/// The most grains that sound at once in one voice.
pub const MAX_GRAINS: usize = 8;

params! {
    /// Parameters of the `grain` module, in spec order.
    pub enum GrainParam in GRAIN_PARAMS {
        Level = ParamSpec::float("level", "Level", Unit::Percent, 0.0, 100.0, Scale::Linear, 100.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("Output level of the grain cloud into the voice, as a linear percentage.")
            .moves("loudness.lufs_i"),
        Position = ParamSpec::float("position", "Position", Unit::Percent, 0.0, 100.0, Scale::Linear, 50.0)
            .modulatable()
            .basic("Where in the sound the grains are read, from its start (0 %) to its end (100 %); route an envelope or a slow LFO here to scan through it.")
            .moves("spectrum.flux"),
        PositionSpread = ParamSpec::float("position_spread", "Position spread", Unit::Percent, 0.0, 100.0, Scale::Linear, 10.0)
            .modulatable()
            .intermediate("How far each grain's start strays from the position, either way, as a percentage of the sound: 0 % reads one place, more scatters the grains for a smeared texture.")
            .moves("spectrum.flux"),
        Length = ParamSpec::float("length", "Grain length", Unit::Ms, 5.0, 500.0, Scale::Log, 80.0)
            .modulatable()
            .basic("How long each grain lasts, in ms: short grains buzz and blur, long ones keep the sound's own shape.")
            .moves("spectrum.flux"),
        Density = ParamSpec::float("density", "Density", Unit::Hz, 1.0, 100.0, Scale::Log, 20.0)
            .modulatable()
            .basic("How many grains start per second: few leave gaps, many overlap into a continuous cloud (at most 8 sound at once).")
            .moves("envelope.am_depth"),
        Track = ParamSpec::toggle("track", "Key track", true)
            .intermediate("On plays the grains at the note's pitch, at the sound's own speed on the root key, following bends; off plays them at the sound's own speed on every note."),
        Root = ParamSpec::int("root", "Root key", Unit::None, 0, 127, 60)
            .advanced("With key tracking on, the MIDI key on which the grains play at the sound's own speed (60 is middle C)."),
        Semi = ParamSpec::float("semi", "Semitones", Unit::Semitones, -48.0, 48.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("Transposition of every grain in semitones, with key tracking on or off.")
            .moves("pitch.f0_hz"),
        Fine = ParamSpec::float("fine", "Fine", Unit::Cents, -100.0, 100.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("Fine transposition of every grain in cents.")
            .moves("pitch.f0_hz"),
        PitchSpread = ParamSpec::float("pitch_spread", "Pitch spread", Unit::Semitones, 0.0, 24.0, Scale::Power(2.0), 0.0)
            .modulatable()
            .intermediate("How far each grain's pitch strays from the note, either way, in semitones: a little thickens the cloud like a chorus, a lot scatters it into a shimmer.")
            .moves("spectrum.flatness"),
        Shape = ParamSpec::float("shape", "Window shape", Unit::Percent, 0.0, 100.0, Scale::Linear, 50.0)
            .modulatable()
            .intermediate("The grain's window: 0 % is all fade (a smooth Hann bell), 100 % fades only its first and last 5 % (a firmer, clearer grain); the fades never go under 1 ms, so no setting clicks.")
            .moves("spectrum.flux"),
        StereoSpread = ParamSpec::float("stereo_spread", "Stereo spread", Unit::Percent, 0.0, 100.0, Scale::Linear, 50.0)
            .modulatable()
            .intermediate("How far each grain is panned at random, either way: 0 % keeps the cloud in the centre, 100 % scatters grains from hard left to hard right.")
            .moves("stereo.width"),
        Seed = ParamSpec::int("seed", "Seed", Unit::None, 0, 65_535, 0)
            .not_automatable()
            .advanced("The seed of the grains' random positions, pitches and pans; part of the patch, unlike the render seed, so the cloud is the same in every render."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thirteen_parameters_in_the_design_pages_order() {
        let keys: Vec<&str> = GRAIN_PARAMS.iter().map(|s| s.key).collect();
        assert_eq!(
            keys,
            [
                "level",
                "position",
                "position_spread",
                "length",
                "density",
                "track",
                "root",
                "semi",
                "fine",
                "pitch_spread",
                "shape",
                "stereo_spread",
                "seed"
            ]
        );
        assert_eq!(GrainParam::Seed.index(), 12);
        for p in [GrainParam::Track, GrainParam::Root, GrainParam::Seed] {
            assert!(!GRAIN_PARAMS[p.index()].flags.modulatable, "{p:?}");
        }
        let modulatable = GRAIN_PARAMS.iter().filter(|s| s.flags.modulatable).count();
        assert_eq!(modulatable, 10);
    }
}
