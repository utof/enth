# Harmonic morph comparison kit: the choir handover with detunes (lane MRF, 2026-12-20)

**Nobody has listened to these, and nothing here has been rendered or measured yet**: the lane that built the hidden [`harmonics`](../../docs/dsp/harmonics.md) kind had no build to run (the patches are written by `make_kit.py` from the CLI's ops, and `measure.py` fills the table below). The kit lets one listener (a person or an audio model) judge two things on [the backlog's](../../docs/agent-feedback-backlog.md) choir case: whether the new kind's morph matches the `spectrum` oscillator's with one lane, and whether a few cents of detune per harmonic, which no listed or hidden kind offers on a morph, are worth having.

## Make it

From this folder, with `ENTH` the `enth` binary of a build that has the kind:

```sh
python3 make_kit.py $ENTH        # writes patches/before1, before2, after1, after2 (.patch.json); the performances are here
python3 measure.py $ENTH         # numpy; renders each at C3 and G4 and prints the tables for "Measured" below
```

`line-C3.perf.json` and `line-G4.perf.json` are lane SPC's performances byte for byte (`content/spc/`): a note held 3.5 s in a 4 s clip, `macro1` from 0 at 0.25 s to 1 at 3.25 s on one straight lane.

## What is compared

Harmonics 1 and 2 held at 0 and −6 dB; harmonic 3 falls from 0 dB to off as harmonic 4 rises from off to 0 dB over the lane, at C3 and at G4.

| Version | Patch | Modules | Lanes | Routes | What it stands for |
| --- | --- | --- | --- | --- | --- |
| Before, spectrum | `before1` | one hidden `spectrum`: `a` = `0 -6 0`, `b` = `0 -6 off 0`, phases reset | 1 (`macro1`, 2 points) on `morph` (100 %) | 1 | lane SPC's AFTER: the table morph (measured there within 0.07 dB of steady, H3 and H4 at −3 dB each at the crossing) |
| Before, two partial banks | `before2` | two hidden `partials`: A's levels in the first, B's in the second, harmonic ratios, phases reset, the second at level 0 % | 1 on `partials1.level` (−100 %) and `partials2.level` (+100 %) | 2 | the closest the partial bank comes to a morph today: a linear cross-fade of two banks |
| After, harmonics | `after1` | one hidden `harmonics` with the same A and B, phases reset | 1 on `morph` (100 %) | 1 | the new kind, no detune, no decay |
| After, harmonics with detunes | `after2` | the same, `detunes` = `0 3 -4 5` (cents) | 1 on `morph` (100 %) | 1 | what neither `spectrum` (whole harmonics only) nor one `partials` bank (no second spectrum) does with one lane |

What the arithmetic predicts (to be checked by `measure.py`, not a measurement): `before2`'s cross-fade is linear in amplitude, so at the crossing harmonics 3 and 4 sit 6 dB under their ends and the whole tone about 1.1 dB under its start (the same law as lane SPC's linear BEFORE); `after1` holds the RMS (its law keeps the power at 1 at every morph, with no frames to interpolate) and crosses at −3 dB each, as `spectrum` does; `after2` reads like `after1` in level, with harmonics 2 to 4 a few cents off their multiples.

## Listen

The four versions play the same performance, so one call per pitch level-matches them. From this folder:

```sh
$ENTH audition patches/before1.patch.json patches/before2.patch.json patches/after1.patch.json patches/after2.patch.json \
  --perf line-C3.perf.json \
  --labels "BEFORE spectrum + 1 lane,BEFORE two partial banks + 1 lane (linear),AFTER harmonics + 1 lane,AFTER harmonics + detunes + 1 lane" \
  --out clips/C3
```

and the same with `G4` for `C3`. To keep the renders, `$ENTH render patches/after1.patch.json --perf line-C3.perf.json --out after1-C3.wav` (and so on) and audition the WAV files with the same labels. For a blind test, render under neutral names first.

What to listen for: whether `before2` dips in loudness mid-way; whether `after1` and `before1` sound alike (they should: the same law, one evaluated exactly, one in 13 frames); whether `after2`'s detunes read as life in a held tone or as a mistuned one, and whether the handover still sounds like one vowel turning into another. Decays are not in this kit: they are `partials`' kernel, which its own kit (`content/snp/`, the glass and the bell) compares; here a decay would change the gesture under test.

## Measured

Not yet: `python3 measure.py $ENTH` prints the C3 table over time (harmonics 3 and 4 and the RMS every 0.25 s) and, per version, the routes, the RMS at the crossing (1.75 s), the largest RMS deviation over the move and H3 / H4 at the crossing. Paste its output here.

**Cost** (not measured by this kit): `cargo xtask cost` has two `harmonics` cases (still, and with an LFO on `morph`; `crates/enth-engine/benches/cost.rs`); the lane's estimate is about 62-66 instructions per voice-sample still and about 72-76 with the morph moving, against `spectrum`'s measured 96.1 still and 149.5 with a 1 Hz LFO on `morph` ([harmonics.md](../../docs/dsp/harmonics.md#cost), [spectrum.md](../../docs/dsp/spectrum.md)).

## Files

- `make_kit.py`: the patch and performance writer (`ENTH`, or `--perfs-only`); `measure.py`: the tables (numpy).
- `line-C3.perf.json`, `line-G4.perf.json`: the performances; `patches/` once `make_kit.py` has run.
