# Snapshot and partials comparison kits (lane SNP, 2026-12-14)

**Nobody has listened to these yet.** The numbers below are measurements, not a verdict. The two kits let one listener (a person or an audio model) judge whether lane SNP's tools recreate a sound an agent has measured: **part 1**, a timbre gesture rebuilt from two `enth spectrum` snapshots in the hidden [`spectrum`](../../docs/dsp/spectrum.md) (the Sola lead's pass test, [sola-recreation-wishlist.md](../../docs/sola-recreation-wishlist.md) item 4); **part 2**, a wine glass and a small handbell read by `enth spectrum --partials` into the hidden [`partials`](../../docs/dsp/partials.md) bank.

Every sound here is synthesised by [`make_kit.py`](make_kit.py) (numpy and scipy; no recording, no third-party audio). The repository ignores WAV files, so `sounds/` is not committed: `python3 make_kit.py ENTH` writes it, then reads it with `enth spectrum` and writes `patches/` and the performances, byte for byte the files here (lane FIX moved the lane's scratch kits here on 2026-12-15 and checked that: the sounds are bit for bit the lane's, the patches byte for byte). Its first lines print each sound's SHA-256; with numpy 1.26.4 and scipy 1.11.4 they are:

| Sound | SHA-256 |
| --- | --- |
| `sounds/lead-C3.wav` | `18b73da910de6422cef2b2e02ebd626a248b6ad82ecb4e7c0c820f8f5c653e56` |
| `sounds/lead-G4.wav` | `6caa642dc36fde580b76d8304c2ff438a82f5e5274b8091ec25184285bad9aaa` |
| `sounds/glass.wav` | `4e7629dc00ecaac553a98f3b90cc0a4c360f46163cce0d9d6dc6d5c4adb34758` |
| `sounds/bell.wav` | `8a5563a5064d3bad8dcd468fb26798e44b18ce9b56b75df4cc005fd8de058d4b` |

A different numpy may draw other noise (the breath, the strike, the bell's phases); the snapshots then can move by a rounding step and a patch by a digit.

## What is compared

**Part 1, the lead gesture** (ORIGINAL `sounds/lead-C3.wav`, `sounds/lead-G4.wav`): a harmonic tone (H1 0 dB, H2 −6, then −4 dB per harmonic to H8) through a formant bump (+20 dB, a quarter octave wide) whose centre glides from harmonic 3 to harmonic 4 between 0.5 and 3.5 s, so the third harmonic fades while the fourth emerges; a breath (white noise band-passed 1.5 to 5 kHz) swelling from 0.8 s to a peak at 2.0 s and gone at 3.0 s, over a faint constant air; held 4 s of 4.5.

| Version | Patch | Performance | Lanes (points) |
| --- | --- | --- | --- |
| BEFORE | `lead-before`: lane SPC's hand-set `spectrum`, `0 -6 0` to `0 -6 off 0` | `lead-line-*` | 1 (2) on `morph` |
| AFTER | `lead-after`: two snapshots of the C3 ORIGINAL, at 0.15 s into `spectrum1.a` (`-2 -6.7 0 -17 -25.7 -30 -34 -38`) and at 3.6 s into `.b` (`0 -6 -13 0 -15.3 -26.7 -31.9 -36`) | `lead-line-*` | 1 (2) |
| AFTER2 | `lead-after` | `lead-curve-*`: the morph 0.072 at 1.5 s and 0.840 at 2.5 s, fitted to the ORIGINAL's H1-H8 under the morph's law | 1 (4) |
| AFTER3 | `lead-breath`: AFTER and a white `noise` whose level a second macro moves (routed at 3 %) | `lead-breath-*`: AFTER2's lane, and 0 at 0.8 s, 1 at 2.0 s, 0 at 3.0 s | 2 (4 + 3) |

The snapshots are taken at C3 and played at both pitches.

**Part 2, the glass and the bell** (ORIGINAL `sounds/glass.wav`, `sounds/bell.wav`): exponentially decaying sines from $t = 0$ with seeded random phases and a 4 ms strike (high-passed noise, 25 dB under the peak). The **glass** at C5 (523.25 Hz): the Csound manual's wine-glass ratios (Appendix E, "Modal Frequency Ratios", contributed by Scott Lindroth, compiled by John Bower) 1, 2.32, 4.25, 6.63, 9.38, with levels 0, −4, −9, −14, −20 dB and T60s 6, 3.5, 2, 1.2, 0.8 s chosen here. The **handbell** at E6 (1318.51 Hz): the manual's first 16 of its 22 modes, doublets included (1 and 1.0019 are 2.5 Hz apart), each doublet's second mode 3 dB under its first, the pairs 3 dB apart, T60 $\max(0.4, 4.5 / r)$ s.

- **BEFORE** `glass-before`, `bell-before`: the best `spectrum` approximation: a sub-fundamental so harmonics stand in for the partials (the glass on $f_0/3$, the bell on $f_0/4$ with a second `spectrum` 3 ct sharp for the doublets' beating), A at the onset, B as the modes stand 2 s later, a one-shot MSEG moving `morph` over 2 s, the amp envelope falling as the fundamental does.
- **AFTER** `glass-after`, `bell-after`: `enth spectrum ORIGINAL@0 --hz F0 --partials --decay-at 0.5` (the glass with 250 ms windows, the bell with 2 s) applied to one `partials` bank.
- **AFTER2** `bell-after2`: the bell read with 1 s windows, which merge its 2.5 Hz doublet into one partial.

## Listen

From this folder, with `ENTH` the `enth` binary, after `python3 make_kit.py $ENTH` (it writes `sounds/`). Each line is one level-matched audition; the ORIGINAL is the `reference`:

```sh
$ENTH audition sounds/lead-C3.wav patches/lead-before.patch.json patches/lead-after.patch.json --perf lead-line-C3.perf.json --labels "ORIGINAL,BEFORE hand-set spectrum,AFTER two snapshots" --signals reference,synth,synth --out clips/lead-C3
$ENTH audition sounds/lead-G4.wav patches/lead-before.patch.json patches/lead-after.patch.json --perf lead-line-G4.perf.json --labels "ORIGINAL,BEFORE hand-set spectrum,AFTER two snapshots" --signals reference,synth,synth --out clips/lead-G4
$ENTH render patches/lead-after.patch.json --perf lead-curve-C3.perf.json --out after2-C3.wav
$ENTH render patches/lead-breath.patch.json --perf lead-breath-C3.perf.json --out after3-C3.wav
$ENTH audition sounds/lead-C3.wav after2-C3.wav after3-C3.wav --labels "ORIGINAL,AFTER2 4-point lane,AFTER3 and the breath lane" --signals reference,synth,synth --out clips/lead-C3-lanes
$ENTH audition sounds/glass.wav patches/glass-before.patch.json patches/glass-after.patch.json --perf note=C5,hold=4.5s,dur=5s --labels "ORIGINAL,BEFORE spectrum,AFTER partials" --signals reference,synth,synth --out clips/glass
$ENTH audition sounds/bell.wav patches/bell-before.patch.json patches/bell-after.patch.json patches/bell-after2.patch.json --perf note=E6,hold=4.5s,dur=5s --labels "ORIGINAL,BEFORE spectrum,AFTER partials 2 s windows,AFTER2 partials 1 s windows" --signals reference,synth,synth,synth --out clips/bell
```

For a blind test, copy the files under neutral names first (the labels and names give the answer away). What to listen for: in part 1, whether the vowel-like move from the third to the fourth harmonic sounds like the ORIGINAL's (BEFORE never had harmonics 5 to 8), whether AFTER2's curve follows it better than the straight lane, and whether AFTER3's flat white breath passes for the ORIGINAL's band-passed one; in part 2, whether the glass and the bell ring as one struck object with their own decays (BEFORE's partials all fade together), whether the bell beats at 2.5 Hz (AFTER2 does not), and how much the missing strike matters.

## Measured

`python3 measure.py ENTH` (numpy, scipy; about 20 seconds with a release build) renders every version and reads it back with `enth spectrum`, the reading an agent would use. Re-measured on 2026-12-15 by lane FIX with the release build of `cff4a4d5`: **every number is the one lane SNP's report and `results.md` give.**

**Part 1** (150 ms windows every 0.25 s from 0.25 to 3.75 s, the pitch given; harmonics against H1; a harmonic the ORIGINAL holds under −50 dB counts only if a version plays it, one a version leaves off counts as −60 dB; the breath is the noise beside the harmonic nearest 2.6 kHz, where the ORIGINAL's stands above −60 dB):

| Version (C3; G4 where it differs) | Lanes (points) | RMS error H1-H4 | Worst H1-H4 | RMS error H1-H8 | Worst H1-H8 | Breath RMS error |
| --- | --- | --- | --- | --- | --- | --- |
| BEFORE | 1 (2) | 9.83 dB | 47.0 dB | 23.31 dB (G4 23.29) | 47.0 dB | 76.5 dB (75.6): missing |
| AFTER | 1 (2) | 2.03 dB | 5.8 dB | 1.80 dB (1.81) | 5.8 dB | 76.9 dB (75.1): missing |
| AFTER2 | 1 (4) | 1.12 dB | 3.0 dB | 1.19 dB (1.21) | 4.6 dB (4.7) | 76.8 dB (73.3): missing |
| AFTER3 | 2 (4 + 3) | 1.12 dB | 3.0 dB | 1.20 dB (1.21) | 4.6 dB (4.7) | 2.9 dB (3.2) |

H3 / H4 against H1 over time, C3 (G4 reads the same within 0.1 dB):

| t (s) | ORIGINAL | BEFORE | AFTER | AFTER2 |
| --- | --- | --- | --- | --- |
| 0.50 | 2.0 / −14.9 | 0.0 / −44.9 | 2.0 / −14.8 | 2.0 / −15.0 |
| 1.00 | 1.2 / −12.3 | −0.8 / −7.9 | 1.1 / −6.5 | 1.8 / −11.8 |
| 1.50 | −0.8 / −9.2 | −1.7 / −4.8 | 0.0 / −3.9 | 1.6 / −9.3 |
| 2.00 | −3.8 / −5.8 | −3.0 / −3.0 | −1.4 / −2.4 | −0.9 / −2.8 |
| 2.50 | −7.2 / −2.8 | −4.7 / −1.8 | −3.1 / −1.4 | −5.8 / −0.6 |
| 3.00 | −10.3 / −0.8 | −7.7 / −0.8 | −5.8 / −0.6 | −8.2 / −0.3 |
| 3.50 | −12.9 / 0.0 | −35.6 / 0.0 | −12.6 / 0.0 | −12.8 / 0.0 |

Two snapshots and one straight lane get within 2 dB RMS of the gesture; the straight lane puts H4 up to 5.8 dB early mid-way, and 4 points bring that to 3 dB. The flat white layer matches the breath's level within 3 dB but not its band (14 dB too loud at 0.8 and 9.4 kHz, lane SNP's reading). The hand-set BEFORE has no harmonics 5 to 8.

**Part 2** (each render read with `--partials`, the bell with 2 s windows; each true mode against the nearest read partial within 1.5 %; band error: RMS dB over sixth-octave bands from 200 Hz to 16 kHz, within 40 dB of the ORIGINAL's loudest, at 0.05 / 0.5 / 1 / 2 s):

| Version | Modes found | RMS ratio error | RMS level error | Median T60 error | Band error at 0.05 / 0.5 / 1 / 2 s |
| --- | --- | --- | --- | --- | --- |
| Glass, ORIGINAL read back | 5 of 5 | 0.00 ct | 0.00 dB | 0.0 % | (the reference) |
| `glass-before` | 3 of 5 | 7.94 ct | 0.03 dB | 37.1 % | 8.3 / 10.5 / 8.1 / 2.0 dB |
| `glass-after` | 5 of 5 | 0.00 ct | 0.00 dB | 0.0 % | 0.0 / 0.0 / 0.0 / 0.0 dB |
| Bell, ORIGINAL read back | 16 of 16 | 0.05 ct | 0.01 dB | 0.0 % | (the reference) |
| `bell-before` | 13 of 16 | 14.64 ct | 1.93 dB | 165.4 % | 5.6 / 15.5 / 13.8 / 2.2 dB |
| `bell-after` | 16 of 16 | 0.10 ct | 0.01 dB | 0.1 % | 1.3 / 2.8 / 2.0 / 0.4 dB |
| `bell-after2` | 16 of 16 (15 partials) | 0.82 ct | 0.95 dB | 0.1 % | 1.9 / 3.7 / 3.7 / 3.9 dB |

The bank replays the glass exactly and the bell within 0.1 ct, 0.01 dB and 0.1 %; the rest of the bell's band error is the start phases (the bank starts every partial at phase 0) and the strike, which no bank plays. The 1 s reading merges the doublet into one partial (ratio 1.0002, T60 4.18 s), so AFTER2 does not beat and drifts to 3.9 dB by 2 s.

## Files

- `make_kit.py`: the synthesiser, the readings and the patch writer (numpy, scipy, `ENTH`); `measure.py`: the tables above.
- `patches/`: the eight patches; `lead-line-*.perf.json`, `lead-curve-*.perf.json`, `lead-breath-*.perf.json`: part 1's performances at C3 and G4 (part 2 plays one note: `--note C5` or `E6`, `--hold 4.5 --dur 5`).
- `sounds/`: the four ORIGINALs (48 kHz mono float), written by `make_kit.py`, not committed.
