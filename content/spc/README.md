# Spectrum comparison kit: a choir whose third harmonic falls as the fourth rises (lane SPC, 2026-12-14)

**Nobody has listened to these yet.** The numbers below are measurements, not a verdict. The kit lets one listener (a person or an audio model) judge whether the hidden [`spectrum`](../../docs/dsp/spectrum.md) oscillator does with one lane what the listed modules need two lanes for: hand one harmonic over to another at a steady loudness ([the backlog row](../../docs/agent-feedback-backlog.md); the Sola lead's gesture, [sola-recreation-wishlist.md](../../docs/sola-recreation-wishlist.md) item 4).

Nothing here is audio: `python3 make_kit.py ENTH` builds the three patches with the CLI's ops and writes the four performances, byte for byte the files here (lane FIX moved the lane's scratch kit here on 2026-12-15; today's `enth` writes the same bytes the lane's did).

## What is compared

Harmonics 1 and 2 held at 0 and −6 dB; harmonic 3 falls from 0 dB to off as harmonic 4 rises from off to 0 dB, from 0.25 s to 3.25 s of a note held 3.5 s (a 4 s clip), at C3 and at G4. The lanes are timed macro moves in `enth.perf/1` (`controls`), what a DAW's macro automation plays.

| Version | Patch | Modules | Lanes the player maintains | Routes | Performance |
| --- | --- | --- | --- | --- | --- |
| Before, linear | `before1` | four sine `osc`s, one per harmonic (+0, +12, +19 st +1.955 ct, +24 st; phases reset) | **1** (`macro1`, 2 points) on `osc3.level` (−50 %) and `osc4.level` (+50 %) | 2 | `line-*.perf.json` |
| Before, equal power by hand | `before2` | the same | **2** (`macro1` drawing 1 − cos, `macro2` drawing sin, 7 points each) | 2 | `ep-*.perf.json` |
| After | `after` | one `spectrum`: `a` = `0 -6 0`, `b` = `0 -6 off 0` | **1** (`macro1`, 2 points) on `morph` (100 %) | 1 | `line-*.perf.json` |

## Listen

The versions play different performances, so the clips are made from renders, level-matched together, one call per pitch. From this folder, with `ENTH` the `enth` binary:

```sh
$ENTH render patches/before1.patch.json --perf line-C3.perf.json --out before1-C3.wav
$ENTH render patches/before2.patch.json --perf ep-C3.perf.json --out before2-C3.wav
$ENTH render patches/after.patch.json --perf line-C3.perf.json --out after-C3.wav
$ENTH audition before1-C3.wav before2-C3.wav after-C3.wav --labels "BEFORE 4 sines + 1 macro lane (linear),BEFORE 4 sines + 2 macro lanes (equal power by hand),AFTER spectrum + 1 macro lane" --out clips/C3
```

and the same four lines with `G4` for `C3`. For a blind test, render under neutral names first. What to listen for: whether the linear BEFORE dips in loudness mid-way (it measures 1.1 dB), whether the two equal-power versions sound alike (they move differently on the way: the morph's law is $\sqrt{1 - m}$ and $\sqrt{m}$, the hand-drawn one cos and sin), and whether the handover sounds like one vowel turning into another.

## Measured

`python3 measure.py ENTH` (numpy; a few seconds) renders each version at both pitches and reads the left channel: harmonics 1 to 5 every 0.25 s (a 4,096-sample Blackman window, the power within ±3 bins, dB against harmonic 1) and the RMS of 0.1 s against the first window. Re-measured on 2026-12-15 by lane FIX with the release build of `cff4a4d5`: **the same numbers as lane SPC's report and [spectrum.md](../../docs/dsp/spectrum.md#the-comparison-kit-a-choir-whose-third-harmonic-falls-as-the-fourth-rises).**

| Version | Routes | RMS at the crossing, 1.75 s (C3 / G4) | Largest RMS deviation over the move (C3 / G4) | H3 / H4 at the crossing |
| --- | --- | --- | --- | --- |
| Before, linear | 2 | **−1.10 / −1.09 dB** | 1.10 / 1.09 dB | −6.0 / −6.1 dB |
| Before, equal power by hand | 2 | −0.02 / −0.02 dB | 0.04 / 0.04 dB | −3.0 / −3.1 dB |
| After | 1 | −0.01 / −0.01 dB | 0.07 / 0.01 dB (C3's is the window's noise) | −3.0 / −3.0 dB |

C3 over time (G4 reads harmonics 1 to 4 the same within 0.01 dB):

| t (s) | Before, linear: H3 | H4 | RMS | Before, by hand: H3 | H4 | RMS | After: H3 | H4 | RMS |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 0.50 | −0.7 | −21.9 | −0.21 | −0.1 | −18.1 | +0.04 | −0.4 | −11.2 | +0.07 |
| 1.00 | −2.5 | −12.2 | −0.78 | −0.7 | −8.5 | −0.04 | −1.2 | −6.1 | 0.00 |
| 1.75 | −6.0 | −6.1 | **−1.10** | −3.0 | −3.1 | −0.02 | −3.0 | −3.0 | −0.01 |
| 2.50 | −11.9 | −2.5 | −0.80 | −8.3 | −0.8 | −0.04 | −6.0 | −1.3 | −0.01 |
| 3.00 | −21.2 | −0.8 | −0.26 | −17.4 | −0.2 | +0.02 | −10.7 | −0.4 | +0.06 |
| 3.25 | −46.6 | 0.0 | −0.01 | −42.8 | 0.0 | 0.00 | −35.9 | 0.0 | 0.00 |

One straight lane on two linear levels hands harmonic 3 to harmonic 4 with a 6 dB hole in their sum and a 1.1 dB dip in the whole tone; two lanes of seven points hide it; the `spectrum` does it with one straight lane on one route, and its harmonics 5 to 24 are there for the asking, where the generator section stops at four oscillators. Harmonics 1 and 2 stay at 0 and −6 dB in every version.

**Cost** (not measured by this kit: callgrind, [spectrum.md](../../docs/dsp/spectrum.md) and [cost.md](../../docs/dsp/cost.md), with MSEGs in place of the macro lanes): 248.8 instructions per sample and voice before, 256.4 after (+3 %).

## Files

- `make_kit.py`: the patch and performance writer (`ENTH`); `measure.py`: the tables above (numpy).
- `patches/`: `before1`, `before2`, `after`; `line-C3`, `line-G4`, `ep-C3`, `ep-G4` (`.perf.json`): the performances.
