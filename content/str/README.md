# String comparison kit (lane STR, 2026-12-15)

**Nobody has listened to these yet.** The numbers below are measurements, not a verdict. The kit lets one listener (a person or an audio model) judge whether the hidden [`string`](../../docs/dsp/string.md) makes plucked and struck strings that the visible kinds cannot.

## What is compared

Three sounds, each as two patches (`patches/`, written by `python3 make_kit.py`) with the same exciter: white noise whose level a second envelope takes from full to nothing in a few milliseconds (the burst), under a flat amplitude envelope with a 3 s release, so the rings are the loops' own.

- **BEFORE, `<set>-comb`**: the burst into a key-tracked `comb` (lane FLT's Karplus-Strong recipe, golden case `comb-pluck`), the best the visible kinds do: its feedback (at most 99 %) and damping chosen per sound.
- **AFTER, `<set>-string`**: the same burst into lane STR's hidden `string` (`strike` 2 ms longer than the burst, so it takes all of it).

| Set | Meant to be like | Burst | `comb` | `string` |
| --- | --- | --- | --- | --- |
| `guitar` | a guitar-like pluck | 8 ms | feedback 98.5 %, damping 5 kHz | `decay` 3 s, `damping` 35 %, `position` 13 %, `excite` 6 kHz, `gain` −6 dB |
| `piano` | a piano-like struck string | 3 ms | feedback 99 %, damping 2.5 kHz | `decay` 6 s, `damping` 55 %, `stiffness` 55 %, `position` 12 %, `excite` 2 kHz, `gain` 0 dB |
| `harp` | a harp-like pluck near the bridge | 4 ms | feedback 99 %, damping 9 kHz | `decay` 4 s, `damping` 15 %, `position` 3 %, `excite` 9 kHz, `gain` −6 dB |

**The performance** (`phrase.perf.json`, 12 s): C2, C3, C4 and C5 alone (1 s each, 0.2 s apart), then a short bent phrase: G3 bent up a whole tone and back, D4 with a 5 Hz vibrato of ±30 cents, A3 sliding down a whole tone (bend range 2 semitones). The bend is a MIDI pitch bend, so it moves every note still ringing, as a wheel does. The comb's decay is a feedback per period, so its notes ring longer the lower they are; the string's `decay` is a time, the same at every pitch.

## Listen

Each set is one level-matched audition (BEFORE, then AFTER) from this folder, with `ENTH` the `enth` binary:

```sh
$ENTH audition patches/guitar-comb.patch.json patches/guitar-string.patch.json --labels "comb,string" --perf phrase.perf.json --concat --out clips/guitar
$ENTH audition patches/piano-comb.patch.json patches/piano-string.patch.json --labels "comb,string" --perf phrase.perf.json --concat --out clips/piano
$ENTH audition patches/harp-comb.patch.json patches/harp-string.patch.json --labels "comb,string" --perf phrase.perf.json --concat --out clips/harp
```

For a blind test, copy the patches under neutral names first (the labels and file names give the answer away). What to listen for: whether the `string` notes sound like one plucked or struck string across four octaves where the `comb`'s change character with the pitch (its decay and brightness follow the period); whether the piano-like sound's stiffness reads as a piano's (a slightly bell-like, sharp upper ring) or as out of tune; whether the harp-like pluck near the bridge sounds thin and bright; whether the bends and the vibrato sound like a string bent, with no click or zipper.

## Measured

`python3 measure.py ENTH` renders every patch on single notes (C2, C3, C4, C5, each held 2.5 s in a 3 s clip) and reads each render in pure Python: partials 1 to 8 from two Blackman-Harris windows 16 periods long, 0.1 s apart (the first at 50 ms), the frequency from the phase advance, the T60 from the level fall. Measured on the lane's branch:

**Tuning**: the fundamental against the note / the worst of partials 2 to 8 against `k·f0` (comb) or the stiff-string law for the patch's `stiffness` (string), cents.

| Patch | C2 | C3 | C4 | C5 |
| --- | --- | --- | --- | --- |
| `guitar-comb` | +0.029 / +0.04 (k8) | +0.029 / +0.11 (k8) | +0.028 / +0.62 (k8) | +0.020 / +4.43 (k8) |
| `guitar-string` | +0.000 / +5.45 (k8) | -0.000 / +2.27 (k8) | -0.000 / +0.96 (k8) | -0.000 / +1.18 (k8) |
| `piano-comb` | +0.029 / +0.12 (k8) | +0.028 / +0.73 (k8) | +0.022 / +4.40 (k8) | -0.027 / +30.88 (k7) |
| `piano-string` | -0.000 / -1.65 (k8) | -0.000 / -1.63 (k8) | -0.000 / -1.56 (k8) | -0.000 / -1.89 (k8) |
| `harp-comb` | +0.029 / +0.03 (k8) | +0.029 / +0.04 (k8) | +0.029 / +0.08 (k8) | +0.028 / +0.42 (k8) |
| `harp-string` | -0.000 / +1.25 (k8) | -0.000 / +0.48 (k8) | -0.000 / +0.19 (k8) | -0.000 / -0.07 (k8) |

**Decay**: the fundamental's T60; partials 2, 4 and 8's T60 over it.

| Patch | C2 | C3 | C4 | C5 |
| --- | --- | --- | --- | --- |
| `guitar-comb` | 6.95 s; 0.98 0.93 0.75 | 3.42 s; 0.94 0.76 0.44 | 1.61 s; 0.81 0.47 0.18 | 0.65 s; 0.57 0.22 0.15 |
| `guitar-string` | 3.00 s; 0.66 0.29 0.11 | 3.00 s; 0.66 0.29 0.10 | 3.00 s; 0.66 0.28 0.09 | 3.00 s; 0.66 0.28 0.09 |
| `piano-comb` | 10.17 s; 0.91 0.67 0.33 | 4.63 s; 0.74 0.37 0.13 | 1.71 s; 0.49 0.17 0.05 | 0.42 s; 0.35 0.33 9.85 |
| `piano-string` | 6.00 s; 0.55 0.20 0.06 | 6.00 s; 0.55 0.20 0.06 | 6.00 s; 0.55 0.19 0.05 | 6.00 s; 0.55 0.19 0.05 |
| `harp-comb` | 10.49 s; 0.99 0.97 0.89 | 5.21 s; 0.98 0.89 0.66 | 2.54 s; 0.91 0.68 0.33 | 1.16 s; 0.74 0.37 0.12 |
| `harp-string` | 4.00 s; 0.82 0.48 0.19 | 4.00 s; 0.82 0.47 0.18 | 4.00 s; 0.82 0.47 0.18 | 4.00 s; 0.82 0.47 0.18 |

**Pick comb** at C3: each partial's level against the same patch with `position` 0, dB (the comb's formula in brackets).

| Patch | Position | k1 | k2 | k3 | k4 | k5 | k6 | k7 | k8 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `guitar-string` | 13 % | -5.0 (-5.0) | +0.3 (+0.3) | +2.5 (+2.5) | +3.0 (+3.0) | +2.1 (+2.0) | -0.9 (-0.9) | -8.1 (-8.1) | -14.6 (-15.0) |
| `piano-string` | 12 % | -5.7 (-5.7) | -0.3 (-0.3) | +2.2 (+2.2) | +3.0 (+3.0) | +2.6 (+2.5) | +0.6 (+0.6) | -4.0 (-4.0) | -20.4 (-21.0) |
| `harp-string` | 3 % | -8.8 (-8.8) | -7.5 (-7.5) | -5.9 (-5.9) | -4.5 (-4.5) | -3.2 (-3.2) | -2.0 (-2.0) | -1.1 (-1.1) | -0.2 (-0.2) |

- **Tuning:** the string's fundamental is on the note at every pitch (the comb's constant +0.029 ct is its middle C rounded to 261.63 Hz). Its upper partials carry the loss filter's stretch, largest at low notes and high `damping` (the guitar-like sound's 8th partial +5.45 ct at C2, +1.0 ct at C4); the piano-like sound's sit within 1.9 ct of the stiff-string law for its `stiffness` (55 %: $B$ = 6.7e-4, the 8th partial 35.5 ct sharp of $8 f_0$ at every note). The comb's upper partials drift sharp as its damping closes and the note rises (+4.4 ct at C5 with 5 kHz; the piano-like comb's 7th and 8th at C5 have fallen below the reading's floor within the first window, so its +30.88 ct and 9.85 are not readings of a partial).
- **Decay:** the string's fundamental rings for exactly its `decay` at every note (3.00, 6.00 and 4.00 s), and its upper partials for the same fraction of it at every note, as the `damping` law asks (for the 2nd, 4th and 8th: 0.66, 0.28 and 0.08 at 35 %; 0.55, 0.19 and 0.05 at 55 %; 0.82, 0.47 and 0.17 at 15 %), read within 0.03 of it, a little longer at C2 where the one-pole filter falls short of the law. The comb's decay is a feedback per period, so it about halves with every octave (the guitar-like comb 6.95 s at C2, 0.65 s at C5) and its upper partials die relatively faster the higher the note.
- **Pick comb:** every partial's level follows the comb's formula to within 0.6 dB (the largest gaps next to a notch, where the level falls steeply). Near the bridge (3 %) the comb is partly faded in (depth 0.6) and lowers the low partials by up to 8.8 dB, the thin sound of a pluck there.
- **Cost per voice** (callgrind, 16 voices, [string.md](../../docs/dsp/string.md#cost)): a held `string` 88.7 instructions per sample and voice (220 when an LFO moves its pitch every segment, 299 with `stiffness` on), `comb` 54.1, `modal` 118.5, plus the burst's `noise` (about 22) for both kit patches.

Not compared: a REAPER sampler (the wishlist's first comparison), recordings of real instruments (none is in the repo), and `modal` (it rings fixed ratios with no bend; the string's stretch follows the pitch).
