# Harmonic morph comparison kit: the choir handover with detunes (lane MRF, 2026-12-20)

**Nobody has listened to these yet.** The numbers below are measurements, not a verdict. The kit lets one listener (a person or an audio model) judge two things on [the backlog's](../../docs/agent-feedback-backlog.md) choir case: whether the new kind's morph matches the `spectrum` oscillator's with one lane, and whether a few cents of detune per harmonic, which no listed or hidden kind offers on a morph, are worth having.

## Make it

From this folder, with `ENTH` the `enth` binary of a build that has the kind:

```sh
python3 make_kit.py $ENTH        # writes patches/before1, before2, after1, after2 (.patch.json), the files here
python3 measure.py $ENTH         # numpy; renders each at C3 and G4 and prints the tables under "Measured" below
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

`before2`'s cross-fade is linear in amplitude, so at the crossing harmonics 3 and 4 sit 6 dB under their ends; `after1` keeps the power at 1 at every morph (the law, with no frames to interpolate) and crosses at −3 dB each, as `spectrum` does; `after2` is `after1` with harmonics 2 to 4 a few cents off their multiples. The table below measures all three statements.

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

`python3 measure.py ENTH` (numpy; a few seconds; lane SPC's script with this kit's versions) renders each version at both pitches and reads the left channel: harmonics 1 to 5 every 0.25 s (a 4,096-sample Blackman window, the power within ±3 bins, dB against harmonic 1) and the RMS of 0.1 s against the first window. Run by lane MRF on 2026-12-20 with a debug build of its branch.

| Version | Routes | RMS at the crossing, 1.75 s (C3 / G4) | Largest RMS deviation over the move (C3 / G4) | H3 / H4 at the crossing (C3) | C3 against G4, H1–H4 |
| --- | --- | --- | --- | --- | --- |
| Before, spectrum | 1 | −0.01 / −0.01 dB | 0.07 / 0.01 dB | −3.0 / −3.0 dB | within 0.01 dB |
| Before, two partials banks | 2 | **−1.09 / −1.09 dB** | 1.09 / 1.09 dB | −6.0 / −6.1 dB | within 0.01 dB |
| After, harmonics | 1 | −0.02 / −0.01 dB | 0.07 / 0.01 dB | −3.0 / −3.0 dB | within 0.01 dB |
| After, harmonics with detunes | 1 | −0.06 / −0.01 dB | 0.07 / 0.03 dB | −3.0 / −3.0 dB | within 0.03 dB |

C3 over time (H3 and H4 in dB against H1; RMS in dB against the first window):

| t (s) | Before, spectrum: H3 | H4 | RMS | Before, two banks: H3 | H4 | RMS | After, harmonics: H3 | H4 | RMS | After, with detunes: H3 | H4 | RMS |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 0.50 | −0.4 | −11.2 | +0.07 | −0.7 | −21.9 | −0.21 | −0.4 | −11.0 | +0.07 | −0.4 | −11.0 | −0.01 |
| 1.00 | −1.2 | −6.1 | −0.00 | −2.5 | −12.2 | −0.78 | −1.2 | −6.1 | −0.01 | −1.2 | −6.1 | −0.04 |
| 1.75 | −3.0 | −3.0 | −0.01 | −6.0 | −6.1 | −1.09 | −3.0 | −3.0 | −0.02 | −3.0 | −3.0 | −0.06 |
| 2.50 | −6.0 | −1.3 | −0.01 | −11.9 | −2.5 | −0.80 | −6.0 | −1.3 | −0.02 | −6.0 | −1.3 | −0.07 |
| 3.00 | −10.7 | −0.4 | +0.06 | −21.2 | −0.8 | −0.26 | −10.6 | −0.4 | +0.06 | −10.6 | −0.4 | −0.02 |
| 3.25 | −35.9 | −0.0 | −0.00 | −46.6 | −0.0 | −0.01 | −24.4 | −0.0 | +0.00 | −24.4 | −0.0 | +0.00 |

One straight lane on two cross-faded `partials` banks hands harmonic 3 to harmonic 4 with a 6 dB hole in their sum and a 1.09 dB dip in the whole tone (the figure lane SPC measured for four sines on one linear lane); `harmonics` holds the tone within 0.07 dB with one lane on one route, as `spectrum` does. The two kinds read alike at every time but the last, where the window covers morphs of about 0.985 to 1: there `spectrum` interpolates linearly between its frames at 11/12 and 1, which falls faster than the law, and `harmonics` evaluates the law itself (arithmetic, docs/dsp/harmonics.md). With the detunes the readings stay within 0.07 dB; the beating between the detuned harmonics is what a listener should judge.

**Cost** (callgrind, the cost bench's two `harmonics` cases, not this kit's patches): 74.1 instructions per sample and voice with the morph still, 82.1 with an LFO moving it every segment, against `spectrum`'s 96.1 and 149.5 and `partials`' 81.3 ([harmonics.md](../../docs/dsp/harmonics.md#cost)).

## Files

- `make_kit.py`: the patch and performance writer (`ENTH`, or `--perfs-only`); `measure.py`: the tables (numpy).
- `patches/`: `before1`, `before2`, `after1`, `after2`; `line-C3.perf.json`, `line-G4.perf.json`: the performances.
