# Glottis comparison kit (lane GLO, 2026-12-15)

**Nobody has listened to these yet.** The numbers below are measurements, not a verdict. The kit lets one listener (a person or an audio model) judge, blind, whether the hidden [`glottis`](../../docs/dsp/glottis.md) source makes the hidden [`vocal`](../../docs/dsp/vocal.md) filter sound like a voice where lane VOX's saw sounds like a reed.

## What is compared

Every word comes as four patches (`patches/`, written by `python3 make_kit.py`) that differ only in the source and the filter's structure: **before** is lane VOX's saw into `vocal` (`saw-par`, `saw-cas`; the "you" pair is VOX's `content/vox/you-after` and `you-cascade`, the same bits), **after** is the `glottis` into the same `vocal` (`glo-par`, `glo-cas`): the same voicing envelope, vibrato (5.5 Hz, ±12 cents), formant tracks, consonant and aspiration, plus what only the glottis takes: `rd` 1, breath 2 % pulsed 50 %, flutter 25 %, jitter 0.5 %, shimmer 0.3 dB, and an onset recipe on `rd` and `breath`.

| Word | Timing | Onset recipe (glottis only) |
| --- | --- | --- |
| "you" | VOX's: aspiration from 20 ms (`vocal1.breath`), voicing in at 110–190 ms, [y] 260/2070/3020 Hz → [u] 320/900/2200 Hz at 180–480 ms | breathy voicing (`rd` 2.2, breath +10 %) turning modal by 300 ms |
| "there" | a voice bar at 30 % from 30 ms under the frication (`vocal1.consonant` 15 %, to 140 ms), full voicing from 120 ms, [ð] 300/1650/2600 → [ɛ] 530/1840/2480 at 60–140 ms → [ɚ] 490/1350/1690 at 250–500 ms | a slightly pressed voice bar (`rd` 0.7) turning modal as the vowel opens |
| "I know" | voicing up in 40 ms, [a] 730/1090/2440 → [ɪ] 390/1990/2550 at 80–300 ms, [n] 320–400 ms (voicing −9 dB, F1 270 Hz), [o] 570/840/2410 at 400–500 ms → [ʊ] 440/1020/2240 at 550–850 ms | a soft onset: breathy (`rd` 1.8, breath +10 %) to modal over 80 ms |

Formants are Klatt 1980's and Peterson and Barney's male means. Variants: `*-glo-cas-keyf1` adds a `key` → `vocal1.f1` route at 100 % (F1 a third of an octave higher per octave of pitch, 0 at C4: at G4, [u]'s F1 goes 320 → 366 Hz, still below the 392 Hz fundamental; the route cannot go further, see the doc). `iknow-glo-cas-nasal` and `iknow-glo-par-nasal` add an svf notch parked at 20 kHz that the [n]'s MSEG brings to 1.6 kHz. `onset-breathy`, `onset-soft` and `onset-hard` are three onset recipes on a held [a] (parallel `vocal`).

## Listen, blind

```sh
python3 blind.py --seed 1            # blind-1/: neutral copies A.patch.json, B.patch.json... per set, audition.sh, KEY.md
ENTH=/path/to/enth sh blind-1/audition.sh
```

Another `--seed` shuffles every set again. `blind-<seed>/KEY.md` holds the answers; keep it away from the listener. The copies carry neutral names and descriptions, so the labels, the clip names and `audition.json` give nothing away. Each set is one level-matched audition (−20 LUFS, `--concat`), 24 kHz mono 16-bit. These are the eight commands `blind.py --seed 1` writes (from `blind-1/`):

```sh
enth audition you-C3/A.patch.json you-C3/B.patch.json you-C3/C.patch.json you-C3/D.patch.json --labels "A,B,C,D" --note C3 --hold 1.5s --dur 3s --concat --out clips/you-C3
enth audition you-G4/A.patch.json you-G4/B.patch.json you-G4/C.patch.json you-G4/D.patch.json you-G4/E.patch.json --labels "A,B,C,D,E" --note G4 --hold 1.5s --dur 3s --concat --out clips/you-G4
enth audition there-C3/A.patch.json there-C3/B.patch.json there-C3/C.patch.json there-C3/D.patch.json --labels "A,B,C,D" --note C3 --hold 1.5s --dur 3s --concat --out clips/there-C3
enth audition there-G4/A.patch.json there-G4/B.patch.json there-G4/C.patch.json there-G4/D.patch.json there-G4/E.patch.json --labels "A,B,C,D,E" --note G4 --hold 1.5s --dur 3s --concat --out clips/there-G4
enth audition iknow-C3/A.patch.json iknow-C3/B.patch.json iknow-C3/C.patch.json iknow-C3/D.patch.json iknow-C3/E.patch.json --labels "A,B,C,D,E" --note C3 --hold 1.5s --dur 3s --concat --out clips/iknow-C3
enth audition iknow-G4/A.patch.json iknow-G4/B.patch.json iknow-G4/C.patch.json iknow-G4/D.patch.json iknow-G4/E.patch.json iknow-G4/F.patch.json --labels "A,B,C,D,E,F" --note G4 --hold 1.5s --dur 3s --concat --out clips/iknow-G4
enth audition you-phrase/A.patch.json you-phrase/B.patch.json you-phrase/C.patch.json you-phrase/D.patch.json --labels "A,B,C,D" --perf ../phrase.perf.json --concat --out clips/you-phrase
enth audition onsets-C3/A.patch.json onsets-C3/B.patch.json onsets-C3/C.patch.json --labels "A,B,C" --note C3 --hold 1.5s --dur 3s --concat --out clips/onsets-C3
```

The phrase (`phrase.perf.json`): "you" on G3, scooped up from a whole tone below in 0.3 s, held, bent up a fourth at 1.2–1.7 s, falling back a tone at 2.4–2.8 s, released at 3 s.

What to listen for: whether the "after" sustains sound like a voice rather than a buzzing reed (the source's steeper slope, the slight irregularity), whether the onsets sound like air and voice starting together, whether the [n] sounds like a hum with the mouth closed (the nasal variants), and at G4 whether the vowels keep their body.

## Measured

`python3 measure.py ENTH` renders each set's patches at its note (C3, G4 or the phrase) three times: as auditioned, with every noise key at 0 (the harmonic twin; noise = full − twin, sample for sample), and without the voice effects (the bare source, where each glottal closure is found as the per-cycle minimum). The sustain is 0.7–1.5 s (0.95–1.5 s for "I know", 0.4–1.2 s on the phrase's held G3); dB before the audition's level match.

Columns: peak (dBFS) · output H1−H2 · output H1−A3 (A3: the strongest harmonic within 15 % of the final F3) · the source's slope (dB/oct, harmonics 2–32 below 5 kHz) · the sustain's noise against the voice, and its depth over the glottal cycle (8 bins, max − min) at the output · the same depth in the bare source · pitch: cents RMS about the mean / after removing the 5.5 Hz vibrato · local jitter (%) · local shimmer (dB) · H1…H4 against the strongest harmonic · onset: rise from −20 to −3 dB of the sustain (ms) / noise against voice in its first 150 ms (dB) / H1−H2 there, and for "I know" the [n] (330–390 ms) against the [ɪ] (200–290 ms): level / 1.3–2.0 kHz band.

| Set | Patch | Peak | H1−H2 | H1−A3 | Src slope | NHR / cycle depth | Src depth | Cents / resid. | Jitter | Shimmer | H1 H2 H3 H4 | Onset (and [n]) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| you-C3 | `you-saw-par` | 5.7 | -7.8 | +16.6 | -5.7 | -32.7 / 0.7 | 0.0 | 8.6 / 1.5 | 0.16 | 0.43 | -7.8 0.0 -2.2 -9.5 | 30 / -16.5 / -11.4 |
| you-C3 | `you-saw-cas` | -1.3 | -1.7 | +42.4 | -5.7 | -37.0 / 1.3 | 0.0 | 8.6 / 1.5 | 0.16 | 0.43 | -1.7 0.0 -5.8 -15.7 | 45 / -19.3 / -5.5 |
| you-C3 | `you-glo-par` | -0.1 | -9.9 | +28.0 | -10.5 | -27.6 / 0.7 | 5.8 | 16.0 / 13.1 | 0.54 | 0.28 | -9.9 0.0 -4.4 -13.6 | 55 / -9.8 / -6.3 |
| you-C3 | `you-glo-cas` | -5.6 | -3.8 | +53.7 | -10.5 | -32.8 / 0.9 | 5.8 | 16.0 / 13.1 | 0.54 | 0.28 | -3.8 0.0 -8.0 -19.9 | 60 / -14.0 / -0.4 |
| you-G4 | `you-saw-par` | 3.5 | +7.1 | +29.0 | -6.1 | -36.9 / 0.4 | 0.0 | 9.4 / 4.0 | 0.28 | 0.46 | 0.0 -7.1 -20.4 -29.4 | 150 / -13.3 / +14.4 |
| you-G4 | `you-saw-cas` | -3.7 | +13.6 | +44.5 | -6.1 | -37.9 / 0.5 | 0.0 | 9.4 / 4.0 | 0.28 | 0.46 | 0.0 -13.6 -31.1 -43.0 | 280 / -12.5 / +19.4 |
| you-G4 | `you-glo-par` | -0.1 | +4.9 | +31.5 | -10.2 | -32.0 / 0.4 | 6.0 | 15.9 / 13.3 | 0.49 | 0.33 | 0.0 -4.9 -20.4 -31.4 | 165 / -9.1 / +19.4 |
| you-G4 | `you-glo-cas` | -7.9 | +11.4 | +47.0 | -10.2 | -32.7 / 0.3 | 6.0 | 15.9 / 13.3 | 0.49 | 0.33 | 0.0 -11.4 -31.1 -45.0 | 290 / -8.3 / +24.0 |
| you-G4 | `you-glo-cas-keyf1` | -1.7 | +15.5 | +51.6 | -10.2 | -37.9 / 0.4 | 6.0 | 15.9 / 13.3 | 0.49 | 0.33 | 0.0 -15.5 -35.6 -49.6 | 295 / -12.5 / +25.2 |
| there-C3 | `there-saw-par` | 2.9 | -2.5 | -2.6 | -5.7 | none | 0.0 | 8.6 / 1.5 | 0.16 | 0.43 | -14.1 -11.7 -5.7 0.0 | 85 / -17.3 / -8.6 |
| there-C3 | `there-saw-cas` | 2.3 | +3.3 | +9.3 | -5.7 | none | 0.0 | 8.6 / 1.5 | 0.16 | 0.43 | -3.5 -6.8 -3.9 0.0 | 90 / -16.8 / -1.4 |
| there-C3 | `there-glo-par` | -5.5 | -4.6 | +5.2 | -10.5 | -31.9 / 3.7 | 5.8 | 16.0 / 13.1 | 0.54 | 0.28 | -12.2 -7.6 -3.9 0.0 | 85 / -11.8 / -13.7 |
| there-C3 | `there-glo-cas` | -5.3 | +1.1 | +17.0 | -10.5 | -34.8 / 3.7 | 5.8 | 16.0 / 13.1 | 0.54 | 0.28 | -1.6 -2.7 -2.1 0.0 | 90 / -11.5 / -6.0 |
| there-G4 | `there-saw-par` | 4.9 | +9.9 | +9.3 | -6.1 | none | 0.0 | 9.4 / 4.0 | 0.28 | 0.46 | 0.0 -9.9 -10.1 -9.3 | 75 / -22.1 / +18.2 |
| there-G4 | `there-saw-cas` | 1.9 | +13.4 | +12.8 | -6.1 | none | 0.0 | 9.4 / 4.0 | 0.28 | 0.46 | 0.0 -13.4 -13.4 -12.8 | 70 / -21.0 / +21.1 |
| there-G4 | `there-glo-par` | -2.7 | +7.7 | +11.3 | -10.2 | -36.3 / 1.9 | 6.0 | 15.9 / 13.3 | 0.49 | 0.33 | 0.0 -7.7 -10.1 -11.3 | 80 / -15.6 / +13.6 |
| there-G4 | `there-glo-cas` | -3.6 | +11.2 | +14.8 | -10.2 | -38.3 / 2.4 | 6.0 | 15.9 / 13.3 | 0.49 | 0.33 | 0.0 -11.2 -13.4 -14.8 | 30 / -20.0 / +11.4 |
| there-G4 | `there-glo-cas-keyf1` | -2.9 | +4.2 | +9.5 | -10.2 | -34.4 / 3.0 | 6.0 | 15.9 / 13.3 | 0.49 | 0.33 | 0.0 -4.2 -7.7 -9.5 | 95 / -12.8 / +12.2 |
| iknow-C3 | `iknow-saw-par` | 4.4 | -3.5 | +3.1 | -5.7 | none | 0.0 | 8.6 / 1.5 | 0.16 | 0.51 | -12.9 -9.4 0.0 -3.7 | 45 / none / -3.7 [n] -3.5 / -9.7 |
| iknow-C3 | `iknow-saw-cas` | 4.7 | +2.5 | +32.7 | -5.7 | none | 0.0 | 8.6 / 1.5 | 0.16 | 0.51 | -3.4 -5.9 0.0 -6.1 | 15 / none / +2.2 [n] -9.3 / -19.5 |
| iknow-C3 | `iknow-glo-par` | -2.4 | -5.6 | +14.6 | -10.5 | -33.2 / 3.8 | 5.8 | 16.0 / 13.1 | 0.54 | 0.39 | -12.7 -7.1 0.0 -5.5 | 100 / -21.3 / -5.9 [n] -0.6 / -9.6 |
| iknow-C3 | `iknow-glo-cas` | -4.2 | +0.3 | +44.2 | -10.5 | -38.9 / 2.8 | 5.8 | 16.0 / 13.1 | 0.54 | 0.39 | -3.3 -3.6 0.0 -8.0 | 30 / -22.5 / +0.8 [n] -7.5 / -19.3 |
| iknow-C3 | `iknow-glo-cas-nasal` | -4.2 | +0.3 | +44.2 | -10.5 | -38.9 / 2.8 | 5.8 | 16.0 / 13.1 | 0.54 | 0.39 | -3.3 -3.6 0.0 -8.0 | 30 / -22.5 / +0.8 [n] -7.6 / -31.6 |
| iknow-G4 | `iknow-saw-par` | 8.7 | +11.2 | +22.1 | -6.1 | none | 0.0 | 9.4 / 4.0 | 0.28 | 0.47 | 0.0 -11.2 -15.1 -26.3 | 215 / none / -16.1 [n] -13.3 / -12.5 |
| iknow-G4 | `iknow-saw-cas` | 6.6 | +17.2 | +42.9 | -6.1 | none | 0.0 | 9.4 / 4.0 | 0.28 | 0.47 | 0.0 -17.2 -25.3 -40.7 | 20 / none / -10.9 [n] -22.8 / -22.4 |
| iknow-G4 | `iknow-glo-par` | 3.8 | +9.0 | +25.7 | -10.2 | -41.0 / 2.5 | 6.0 | 15.9 / 13.3 | 0.49 | 0.36 | 0.0 -9.0 -15.2 -28.3 | 60 / -29.4 / -17.4 [n] -13.2 / -13.2 |
| iknow-G4 | `iknow-glo-cas` | 3.5 | +15.0 | +46.1 | -10.2 | -45.3 / 2.5 | 6.0 | 15.9 / 13.3 | 0.49 | 0.36 | 0.0 -15.0 -25.4 -42.7 | 25 / -30.1 / -12.2 [n] -22.6 / -23.0 |
| iknow-G4 | `iknow-glo-cas-keyf1` | 7.7 | +7.1 | +39.4 | -10.2 | -39.8 / 3.3 | 6.0 | 15.9 / 13.3 | 0.49 | 0.36 | 0.0 -7.1 -18.3 -35.9 | 15 / -31.0 / -16.5 [n] -14.7 / -23.2 |
| iknow-G4 | `iknow-glo-cas-nasal` | 3.5 | +15.0 | +46.1 | -10.2 | -45.3 / 2.5 | 6.0 | 15.9 / 13.3 | 0.49 | 0.36 | 0.0 -15.0 -25.4 -42.7 | 25 / -30.1 / -12.2 [n] -22.8 / -34.8 |
| you-phrase | `you-saw-par` | 3.5 | -3.0 | +19.3 | -6.1 | -32.8 / 1.0 | 0.0 | 8.8 / 2.4 | 0.20 | 0.48 | -3.0 0.0 -8.8 -7.1 | 40 / -14.3 / +11.2 |
| you-phrase | `you-saw-cas` | -1.6 | +3.2 | +41.4 | -6.1 | -36.7 / 0.9 | 0.0 | 8.8 / 2.4 | 0.20 | 0.48 | 0.0 -3.2 -15.7 -16.8 | 50 / -17.9 / +16.9 |
| you-phrase | `you-glo-par` | -0.8 | -5.2 | +27.2 | -10.7 | -28.5 / 0.6 | 5.9 | 15.3 / 12.6 | 0.52 | 0.31 | -5.2 0.0 -11.0 -11.3 | 45 / -9.8 / +14.7 |
| you-phrase | `you-glo-cas` | -5.4 | +1.0 | +49.3 | -10.7 | -32.3 / 1.1 | 5.9 | 15.3 / 12.6 | 0.52 | 0.31 | 0.0 -1.0 -15.7 -18.8 | 50 / -14.1 / +20.4 |
| onsets-C3 | `onset-breathy` | -10.2 | -3.7 | +3.8 | -10.5 | -26.9 / 3.6 | 5.9 | 16.0 / 13.1 | 0.54 | 0.28 | -18.9 -15.3 -14.9 -12.1 | 130 / 2.5 / +1.7 |
| onsets-C3 | `onset-soft` | -10.2 | -3.7 | +3.8 | -10.5 | -26.9 / 3.6 | 5.9 | 16.0 / 13.1 | 0.54 | 0.28 | -18.9 -15.3 -14.9 -12.1 | 45 / -18.9 / -4.8 |
| onsets-C3 | `onset-hard` | -6.2 | -3.7 | +3.8 | -10.5 | -26.9 / 3.6 | 5.9 | 16.0 / 13.1 | 0.54 | 0.28 | -18.9 -15.3 -14.9 -12.1 | 0 / -29.4 / -9.6 |

Saw rows' jitter (0.16–0.28 %) and shimmer (0.43–0.51 dB) are the measurement's floor (closures found on a band-limited saw); the glottis rows sit 0.3 % and −0.1 dB above it, as set (0.5 %, 0.3 dB; `enth-dsp`'s tests measure 1.04 % for 1 % and 0.39 dB for 0.4 dB on the bare pulse).

- **A steeper source.** The glottis at `rd` 1 falls 10.2–10.7 dB per octave over harmonics 2–32 against the saw's 5.7–6.1, so every "after" has more H1−A3 (the highs lower against the fundamental): +11.4 dB ("you" C3, parallel), +7.8 ("there"), +11.5 ("I know").
- **The low harmonics.** At C3 the glottis's H1−H2 is 1–2 dB lower than the saw's (its own H1−H2 is 3.8 dB against the saw's 6): the vowel keeps its F1 region. At G4 the cascade keeps the fundamental strongest in every word (H2 11–15 dB down), as with the saw.
- **Irregularity.** Flutter 25 %, jitter 0.5 % and the vibrato together measure 16 cents RMS (8.6 for the saw's vibrato alone), 13 cents with the vibrato removed.
- **The breath pulses at the source, barely at the output.** In the bare source the breath's power swings 5.8–6.0 dB over the cycle (50 % pulse); after the formants 0.3–3.8 dB: the resonators ring across the cycle (a 70 Hz bandwidth rings about 5 ms, a third of a period at C3), and in "you" the filter's own steady breath dominates the sustain's noise.
- **Onsets.** The three recipes separate cleanly on the held [a]: noise against voice in the first 150 ms +2.5 / −18.9 / −29.4 dB and H1−H2 +1.7 / −4.8 / −9.6 dB for breathy, soft and hard; rise 130 / 45 / 0 ms.
- **The nasal notch.** In the [n] the 1.3–2.0 kHz band is 31.6 dB below the [ɪ] before it with the notch, 19.3 dB without (cascade, C3; G4: 34.8 against 23.0), at the same overall level: the notch adds a 12 dB anti-resonance where Fujimura's alveolar zero sits. Whether it is heard as nasal is the listener's call.
- **key → f1** at G4 moves H1−H2 by +4.1 dB ("you": F1 nearer the fundamental) and −7.0 / −7.9 dB ("there", "I know": F1 moved past it, toward H2). A third of an octave per octave is too little to tune F1 to f0 (Joliveau et al. 2004); see `docs/dsp/glottis.md`, "With `vocal`".
- **Peaks.** The glottis patches peak 2–9 dB lower than the saw's at the same `level` (a peak-normalised pulse with less power); the audition matches loudness.
