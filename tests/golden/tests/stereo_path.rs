//! Lane SVP (S2a): the stereo voice path against the goldens; lane UNI added the cases that run it.
//!
//! Every patch case in `cases/` (the harness's own sine aside) renders through `enth_render` as `cargo xtask golden`
//! does, and with the engine's stereo flag forced on.
//!
//! - **A case without a stereo generator** (every case but `wt-unison-*`, lane G2B's `g2-*` and lane PAD's `pad-*`)
//!   runs the mono path under `Auto` (the flag is clear), and **both channels of the forced render must equal it bit for bit**: stereo with zero spread is mono.
//!   The hashes in `expected/` are the mono path's, so this also ties the stereo path to them on all six targets,
//!   without a second set of files.
//! - **A case with a unison `wt`** (flag set by the patch alone) runs the stereo path under `Auto`: forcing the flag
//!   changes nothing, and `StereoMode::Off` (the mono reference: the copies' mono mix) must give two equal channels
//!   (when the voice pan is centred). `wt-unison-reese` has spread 0 throughout, so its stereo render equals the mono
//!   reference on both channels bit for bit; the cases with a spread differ between the channels. A case with a `pad`
//!   (lane PAD, 2026-12-15) is the same: a `pad` is a stereo generator, and its left channel equals the mono reference
//!   bit for bit. A case with a `grain` (lane TEX, 2026-12-15) is one too: `grain-scan` centres every grain
//!   (`stereo_spread` 0), so its two channels equal the mono reference bit for bit; `grain-cloud` spreads them.
//! - **A case whose voice effect makes its own noise** (lane VOX's `vocal` with `breath` or `consonant`; lane V3F's
//!   `tract` likewise): the right
//!   instance's seed is the right channel's (docs/dsp/engine.md, "Stereo voice path"), so its noise is another
//!   stream and only the left channel of the forced render equals the mono path; the right one must differ.

use enth_golden::patch::patch_from_file;
use enth_golden::{Case, Source, root};
use enth_patch::catalogue::VoiceParam;
use enth_render::{DEFAULT_BLOCK, RenderSpec, StereoMode, render_with_stereo};

fn bits(x: &[f32]) -> Vec<u32> {
    x.iter().map(|v| v.to_bits()).collect()
}

/// The cases that hold a stereo generator: lane UNI's `wt-unison-*`, the G2 reference patch (lane G2B, `g2-*`), lane
/// PAD's `pad-*` and lane TEX's `grain-*`.
fn has_unison_wt(name: &str) -> bool {
    name.starts_with("wt-unison-")
        || name.starts_with("g2-")
        || name.starts_with("pad-")
        || name.starts_with("grain-")
}

/// Whether a voice effect of the patch draws on its seed in its audio path: an enabled `vocal` or `tract` (lane V3F)
/// whose `breath` or `consonant` is above 0 or is a route's destination.
fn has_seeded_voice_fx(patch: &enth_patch::Patch) -> bool {
    use enth_patch::catalogue::{TractParam, VocalParam};
    patch.voice_fx.iter().any(|m| {
        let noise = match m.kind {
            enth_patch::ModuleKind::Vocal => {
                [VocalParam::Breath.index(), VocalParam::Consonant.index()]
            }
            enth_patch::ModuleKind::Tract => {
                [TractParam::Breath.index(), TractParam::Consonant.index()]
            }
            _ => return false,
        };
        m.enabled
            && (noise.iter().any(|&i| m.values[i] > 0.0)
                || patch.routes.iter().any(|r| {
                    r.dst.module_id() == Some(&m.id)
                        && matches!(r.dst.param(), "breath" | "consonant")
                }))
    })
}

#[test]
fn every_golden_patch_runs_mono_or_the_unison_stereo_path_and_forcing_the_flag_changes_no_bit() {
    let dir = root().join("cases");
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .expect("cases/")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "toml"))
        .collect();
    names.sort();
    let (mut patches, mut cases, mut flagged, mut seeded) = (0, 0, 0, 0);
    for path in names {
        cases += 1;
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let case: Case = toml::from_str(&std::fs::read_to_string(&path).unwrap())
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let Source::Patch { seed, patch, .. } = &case.source else {
            continue; // the harness's own sine: no engine
        };
        patches += 1;
        let patch = patch_from_file(patch).unwrap_or_else(|e| panic!("{name}: {e}"));
        let perf = case
            .source
            .performance(case.sample_rate, case.frames())
            .unwrap_or_else(|e| panic!("{name}: {e}"))
            .unwrap();
        let spec = RenderSpec::new(case.sample_rate, seed.unwrap_or(enth_render::DEFAULT_SEED));
        let auto = render_with_stereo(&patch, &perf, &spec, DEFAULT_BLOCK, StereoMode::Auto)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let forced = render_with_stereo(&patch, &perf, &spec, DEFAULT_BLOCK, StereoMode::Forced)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(forced.stats.stereo, "{name}: the flag was forced on");
        assert_eq!(auto.frames(), case.frames(), "{name}");
        assert_eq!(
            auto.stats.stereo,
            has_unison_wt(&name),
            "{name}: the flag comes from the patch (a unison wt or a pad) and from nothing else"
        );
        if auto.stats.stereo {
            flagged += 1;
            // The flag was already set: forcing it changes nothing.
            assert_eq!(bits(&forced.left), bits(&auto.left), "{name}: left");
            assert_eq!(bits(&forced.right), bits(&auto.right), "{name}: right");
            // The mono reference: the same patch on the mono path. Its channels are one signal.
            let off = render_with_stereo(&patch, &perf, &spec, DEFAULT_BLOCK, StereoMode::Off)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(!off.stats.stereo, "{name}: Off runs the mono path");
            // (A stereo effect in `fx`, the chorus of lane G2B's `g2-growl`, makes two channels from one by itself.)
            if patch.voice.values[VoiceParam::Pan.index()] == 0.0 && patch.fx.is_empty() {
                assert_eq!(bits(&off.left), bits(&off.right), "{name}: mono reference");
            }
            if name.starts_with("pad-") {
                // A `pad`'s left channel is what the mono plan plays (lane PAD).
                assert_eq!(bits(&auto.left), bits(&off.left), "{name}: left = mono");
            }
            if matches!(
                name.as_str(),
                "wt-unison-reese" | "wt-unison-reese-slot" | "grain-scan"
            ) {
                // Spread 0 throughout (`grain-scan`: stereo_spread 0, every grain centred at unity on both sides;
                // `wt-unison-reese-slot` is lane AUT's slot twin of `wt-unison-reese`): stereo equals mono on both
                // channels.
                assert_eq!(bits(&auto.left), bits(&off.left), "{name}: left = mono");
                assert_eq!(bits(&auto.right), bits(&off.left), "{name}: right = mono");
            } else {
                assert_ne!(
                    bits(&auto.left),
                    bits(&auto.right),
                    "{name}: a spread widens"
                );
            }
        } else if has_seeded_voice_fx(&patch) {
            seeded += 1;
            assert_eq!(bits(&forced.left), bits(&auto.left), "{name}: left");
            assert_ne!(
                bits(&forced.right),
                bits(&auto.right),
                "{name}: the right instance's noise is its own stream"
            );
        } else {
            assert_eq!(bits(&forced.left), bits(&auto.left), "{name}: left");
            assert_eq!(bits(&forced.right), bits(&auto.right), "{name}: right");
        }
    }
    assert_eq!(
        seeded, 6,
        "vocal-you, -th, -levels and -cascade; tract-you and tract-bands (lane V3F)"
    );
    assert!(cases >= 73, "{cases} case files");
    assert!(patches >= 70, "{patches} patch cases");
    assert_eq!(
        flagged, 17,
        "the eight wt-unison-* cases (lane WID's wt-unison-width-pad among them), lane AUT's slot twins of three of \
         them (wt-unison-full-slot, wt-unison-reese-slot, wt-unison-reese-wide-slot), g2-growl, lane PAD's three pad-* \
         and lane TEX's two grain-*"
    );
}
