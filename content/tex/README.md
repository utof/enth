# Evolving textures: the attack and grain comparison kit (lane TEX, 2026-12-15)

**One listener heard `pluck-attack` and `pad-grain` on December 15, 2026; nobody has listened to `pluck-attack-low` (added by lane SNG the same day).** The listening review ([docs/agent-feedback-backlog.md](../../docs/agent-feedback-backlog.md), "TEX") said: "A slight grainy haze on the pad. The attack layer on a pluck made a much more obvious click. I'd keep the latter low in a sparse mix." The numbers below are measurements, not a verdict. The kit lets one listener (a person or an audio model) judge whether lane TEX's two hidden kinds that play an audio asset kept inside the patch, [`attack`](../../docs/dsp/attack.md) and [`grain`](../../docs/dsp/grain.md), add what the musician's agent asked for ("Evolving textures" in [docs/sola-recreation-wishlist.md](../../docs/sola-recreation-wishlist.md)): a small portable attack layer and a short grain source, with the sound travelling inside the patch ([docs/assets.md](../../docs/assets.md)).

Every sound here is synthesised by [`make_kit.py`](make_kit.py) (no recording, no third-party audio): `sounds/click.wav`, a 30 ms noise-and-click (a one-sample spike, a 3.2 kHz knock decaying in 1.5 ms, bright noise decaying in 6 ms), and `sounds/texture.wav`, 1 s at 24 kHz of band-swept filtered noise with three sine glints. `python3 make_kit.py` writes them, the patches (which embed them) and the two performances, byte for byte the files here. The repository ignores WAV files, so `sounds/` is not committed: run the script once before the recovery commands below (the patches play without it).

## What is compared

- **(a) An attack layer.** `pluck-before`: a soft synthesised pluck with no edge of its own (a triangle under a 400 ms decay, no filter). `pluck-attack`: the same with an `attack` playing the click at each note's start, at its own speed (`track` off), level 40 %, velocity 50 %. `pluck-attack-low`: the same layer at 10 % (a quarter of the level, −12 dB), the level [docs/dsp/attack.md](../../docs/dsp/attack.md#level-in-a-mix) suggests to start from in a sparse mix. The layer goes through the voice's effects as every generator does, so the pluck has no low-pass that would hide it. Performance `pluck.perf.json`: C3, E3, G3, C4 and G2 at velocities 100, 70, 40, 100, 100, then a C major chord.
- **(b) A grain layer.** `pad-before`: the `pad_2osc` template held still (two saws 16 cents apart through a low-pass at 1.8 kHz, a slow swell, some reverb; its LFO route removed). `pad-grain`: the same with a `grain` reading the texture: 30 grains a second of 90 ms, scattered over 40 % of the sound, 0.15 semitones of pitch spread, the full stereo spread, a 0.15 Hz LFO scanning `position` by 35 %, `track` on so the cloud follows the chord, seed 3. `pad-grain-solo`: the layer alone (both oscillators at 0 %). Performance `pad.perf.json`: C major (C3 E3 G3) for 3 s, then A minor (A2 C3 E3) for 3 s, each with its release.
- **(c) A missing asset.** `pad-grain-stripped`: `pad-grain` with the texture's samples taken out (what `enth asset strip` writes; the entry keeps its id, rate, frame count, name, source and licence). It loads, renders and saves; the grain layer is silent and every command says how to put it back.

## Listen

From this folder, with `ENTH` the `enth` binary; each line is one level-matched audition, BEFORE then AFTER:

```sh
$ENTH audition patches/pluck-before.patch.json patches/pluck-attack.patch.json --labels "before,attack" --perf pluck.perf.json --concat --out clips/pluck
$ENTH audition patches/pluck-before.patch.json patches/pluck-attack-low.patch.json patches/pluck-attack.patch.json --labels "before,attack low,attack" --perf pluck.perf.json --concat --out clips/pluck-low
$ENTH audition patches/pad-before.patch.json patches/pad-grain.patch.json --labels "before,grain" --perf pad.perf.json --concat --out clips/pad
$ENTH audition patches/pad-grain-solo.patch.json --perf pad.perf.json --out clips/pad-layer
```

The missing asset and its recovery (on a copy, since `enth asset add` writes the patch in place):

```sh
$ENTH render patches/pad-grain-stripped.patch.json --perf pad.perf.json --out stripped.wav   # plays; stderr names the missing asset and the command
cp patches/pad-grain-stripped.patch.json recovered.patch.json
$ENTH asset add recovered.patch.json sounds/texture.wav                                      # "recovered": the same samples, the same id
$ENTH render recovered.patch.json --perf pad.perf.json --out recovered.wav                   # the same samples as pad-grain's render
```

What to listen for: (a) whether the click reads as a pick or a hammer on the pluck (a defined start) or as a separate tick laid on top, and whether it is too loud at velocity 100 and still there at 40; (b) whether the pad moves (a slow shimmer, a breath of air between the saws, the scan of the texture) without sounding like noise laid over it, whether the stereo spread widens it, and whether the cloud follows the chord change; (c) that the stripped patch is the pad without its layer, no click, no gap.

## Measured

`python3 measure.py ENTH [SCRATCH_DIR]` renders every patch on its performance and reads the WAVs in pure Python. Measured on the lane's branch (x86_64, the debug `enth`):

**The attack** (per onset, the chord once): the first 10 ms (Hann, 2048-point FFT): level, spectral centroid, the share of its energy above 4 kHz; and the body 100 to 300 ms after the onset.

| Onset | Before: first 10 ms / centroid / above 4 kHz | After (layer 40 %) | After, layer low (10 %) | Body before / after / low |
| --- | --- | --- | --- | --- |
| C3, velocity 100 | −19.5 dB / 138 Hz / −52.9 dB | −19.4 dB / 417 Hz / −17.9 dB | −19.5 dB / 155 Hz / −29.8 dB | −47.32 / −47.32 / −47.32 dB |
| E3, 70 | −18.9 / 171 / −49.9 | −18.8 / 379 / −19.1 | −18.9 / 184 / −31.1 | −47.27 / −47.27 / −47.27 |
| G3, 40 | −18.9 / 203 / −47.5 | −18.8 / 353 / −20.6 | −18.9 / 212 / −32.5 | −47.11 / −47.11 / −47.11 |
| C4, 100 | −18.9 / 271 / −44.4 | −18.8 / 544 / −17.9 | −18.9 / 288 / −29.7 | −47.24 / −47.24 / −47.24 |
| G2, 100 | −18.6 / 106 / −57.1 | −18.5 / 403 / −17.6 | −18.6 / 125 / −29.6 | −47.10 / −47.10 / −47.10 |
| C major chord, 90 | −17.1 / 172 / −47.4 | −16.6 / 1299 / −11.8 | −17.1 / 247 / −23.6 | −42.72 / −42.72 / −42.72 |

The layer barely changes the onset's level (+0.1 to +0.5 dB) and leaves the body alone (the click is 30 ms long), while the share of the first 10 ms above 4 kHz rises by 26 to 40 dB: a bright edge on a soft note, quieter with the velocity (`velocity` 50 %). At 10 % the share is 11.8 to 12.0 dB lower than at 40 % (the layer's level is linear: a quarter is −12 dB), still 14.7 to 27.5 dB above the pluck alone, and the onset's centroid moves by 9 to 75 Hz instead of 150 to 1,127 Hz.

**The texture** (the held parts, 0.8 to 2.8 s and 4.0 to 6.0 s): the spectral flux of the mid signal (2048-point Hann frames, hop 1024; the mean of $\sum(|X_t| - |X_{t-1}|)^2 / \sum |X_t|^2$), the inter-channel correlation and the side-to-mid level, per chord.

| Patch | Spectral flux | Correlation | Side / mid |
| --- | --- | --- | --- |
| `pad-before` | 0.1769 | 0.951, 0.922 | −15.5, −13.9 dB |
| `pad-grain` | 0.1954 (+10 %) | 0.938, 0.907 | −14.6, −13.1 dB |
| `pad-grain-solo` (the layer alone) | 0.4715 | 0.557, 0.568 | −5.5, −5.6 dB |

The layer sits 15.8 and 14.6 dB under the pad (`pad-grain` minus `pad-before`). Alone it moves far more than the pad (a flux of 0.47 against 0.18) and is wide (correlation 0.56; each grain is one signal panned, so about 0.64 is what the pans give, less with the reverb); under the pad it adds a tenth to the flux and a little width. Whether that is heard as motion is what the listener decides.

**The missing asset**: `pad-grain-stripped` renders exactly the samples of `pad-before` (a silent `grain` adds nothing, and the stereo path is bit-equal to the mono one for these voices), and says `asset 6e6a4d42042a (texture) is missing: grain1 plays silence; put it back with enth asset add … SOUND`. `enth asset add` on a copy with `sounds/texture.wav` answers `recovered`, and its render is `pad-grain`'s, sample for sample.

**CPU per voice** (callgrind instruction counts, `benches/cost.rs`, 16 voices for 1 s at 48 kHz; docs/dsp/cost.md):

| Layer | Own instructions per voice-sample | Per voice, 1 s at 48 kHz | Wall time per voice (release build, this laptop) |
| --- | --- | --- | --- |
| `attack` at its defaults, reading for the whole second | 121 | 5.8 million | (not timed; a real attack ends after tens of milliseconds) |
| `grain` at its defaults (1.6 grains sounding on average) | 278 | 13.4 million | 0.33 % of one core |
| `grain` at its ceiling (eight grains sounding all the time) | 1,264 | 60.7 million | 0.60 % of one core |

A sounding grain costs about 154 instructions per sample; no setting gives a voice more than eight. The kit's `pad-grain` (30 grains a second of 90 ms: 2.7 sounding on average) sits between the two `grain` rows. Wall time is from the ignored test `state_size_and_time_per_voice` (crates/enth-engine/tests/grain.rs), the best of five while other lanes built, with position and pitch spread wide; the instruction counts are the budget.

## Files

- `make_kit.py`: the synthesiser and the patch writer (no dependencies); `measure.py`: the tables above.
- `sounds/click.wav`, `sounds/texture.wav`: the synthesised sounds (16-bit mono), CC0-1.0, as the patches' asset entries say; written by `make_kit.py`, not committed (the repository ignores WAV files).
- `patches/`: the seven patches; `pluck.perf.json`, `pad.perf.json`: the performances.
