# Modal comparison kit (lane RES, 2026-12-15)

**Nobody has listened to these yet.** The numbers below are measurements, not a verdict. The kit lets one listener (a person or an audio model) judge whether the hidden [`modal`](../../docs/dsp/modal.md) resonator makes struck sounds that the visible kinds cannot.

## What is compared

Four struck instruments, each as three patches (`patches/`, written by `python3 make_kit.py`) on the same performance (one note held 2.5 s in a 3 s clip, a flat amplitude envelope with a 3 s release) and, where there is a strike, the same one: white noise whose level a second envelope takes from full to nothing in 8 ms.

- **BEFORE, `<set>-comb`**: the strike into a key-tracked `comb` (lane FLT's Karplus-Strong recipe, golden case `comb-pluck`), the best the visible kinds do: harmonic partials only (feedback and damping per set below).
- **BEFORE, `<set>-partials`**: lane SNP's hidden `partials` bank playing the same lists as sines, every partial from phase 0, no strike.
- **AFTER, `<set>-modal`**: the strike into lane RES's hidden `modal` resonator holding the same lists (`strike` 10 ms, so it takes the whole burst; `gain` −20 dB; Rings' shapers at rest).

| Set | Note | Ratios (published) | Levels (dB, chosen here) | Decays (chosen here) | `comb` |
| --- | --- | --- | --- | --- | --- |
| `marimba` | C4 | 1, 4, 10: a marimba bar's first three modes as tuned (US patent 5,686,679) | 0, −12, −20 | 1.2 s, 400, 150 ms | feedback 98 %, damping 3 kHz |
| `bar` | C5 | 1, 2.756, 5.404, 8.933, 13.344: a free-free uniform bar (Rochester PHY103 "Bars and Bells" for the first three; the Euler-Bernoulli beam's root ratios beyond) | 0, −6, −10, −14, −18 | 3, 1.5 s, 800, 400, 250 ms | feedback 99 %, damping 8 kHz |
| `bell` | C5 (the prime) | 0.5, 1, 1.2, 1.5, 2: a tuned bell's hum, prime, tierce, quint and nominal (Rochester PHY103) | −6, −3, 0, −10, −2 | 4, 2.5, 2, 1.2, 1 s | feedback 99 %, damping 8 kHz |
| `membrane` | C3 | 1, 1.593, 2.136, 2.295, 2.918, 3.5, 3.598: an ideal circular membrane's modes (0,1) (1,1) (2,1) (0,2) (1,2) (2,2) (0,3), from the Bessel roots (Wikipedia, "Vibrations of a circular membrane") | 0, −3 … −18 in 3 dB steps | 1.2 s down to 500 ms | feedback 90 %, damping 2 kHz |

## Listen

Each set is one level-matched audition (the BEFORE comb, the BEFORE partials bank, the AFTER resonator), from this folder, with `ENTH` the `enth` binary:

```sh
$ENTH audition patches/marimba-comb.patch.json patches/marimba-partials.patch.json patches/marimba-modal.patch.json --labels "comb,partials,modal" --note C4 --hold 2.5s --dur 3s --concat --out clips/marimba
$ENTH audition patches/bar-comb.patch.json patches/bar-partials.patch.json patches/bar-modal.patch.json --labels "comb,partials,modal" --note C5 --hold 2.5s --dur 3s --concat --out clips/bar
$ENTH audition patches/bell-comb.patch.json patches/bell-partials.patch.json patches/bell-modal.patch.json --labels "comb,partials,modal" --note C5 --hold 2.5s --dur 3s --concat --out clips/bell
$ENTH audition patches/membrane-comb.patch.json patches/membrane-partials.patch.json patches/membrane-modal.patch.json --labels "comb,partials,modal" --note C3 --hold 2.5s --dur 3s --concat --out clips/membrane
```

For a blind test, copy the patches under neutral names first (the labels and file names give the answer away). What to listen for: whether the `modal` strikes sound like the instrument struck (a mallet on a bar, a bell, a drum head) where the `comb` sounds like a plucked string and the `partials` bank like a sine chord switched on; whether the attack sounds like one event with the ring; whether the decays sound natural. The `bar-comb` and `bell-comb` patches are the same comb at the same note (a comb cannot hold either set's ratios), so their clips are identical.

## Measured

`python3 measure.py ENTH` renders every patch at its note and reads each render back with `enth spectrum --partials` (the same reading an agent would use; windows of 250 ms, 100 ms for the marimba, 500 ms for the membrane, the second window right after the first), then prints this table. "Modes held": how many of the published ratios the render has a peak for within 30 cents; "Worst": the largest of those offsets; "Worst T60": the largest error of a matched mode's T60 against the lists (the comb has no lists); "Levels read": each matched mode's onset level as read, the lists' in brackets; "Attack over sustain": the peak over the first 30 ms against the RMS over 0.3–0.6 s; "Peak": before any level matching. Measured 2026-12-15 on the lane's branch:

| Set | Patch | Modes held | Worst (ct) | Worst T60 (%) | Levels read (lists) | Attack over sustain (dB) | Peak (dBFS) |
| --- | --- | --- | --- | --- | --- | --- | --- |
| marimba | `marimba-comb` | 3/3 | 3.46 | n/a | 0 -10 -19 (0 -12 -20) | +40.5 | -37.9 |
| marimba | `marimba-partials` | 3/3 | 0.00 | 0.00 | 0 -14 -27 (0 -12 -20) | +25.2 | -1.6 |
| marimba | `marimba-modal` | 3/3 | 0.00 | 0.00 | 0 -22 -34 (0 -12 -20) | +24.0 | -3.7 |
| bar | `bar-comb` | 2/5 | 13.71 | n/a | 0 - - -34 - (0 -6 -10 -14 -18) | +35.4 | -43.9 |
| bar | `bar-partials` | 5/5 | 0.78 | 0.04 | 0 -6 -11 -17 -22 (0 -6 -10 -14 -18) | +17.8 | +1.9 |
| bar | `bar-modal` | 5/5 | 0.78 | 0.00 | 0 -10 -14 -18 -26 (0 -6 -10 -14 -18) | +15.7 | -4.4 |
| bell | `bell-comb` | 2/5 | 0.00 | n/a | - 0 - - -5 (-6 -3 0 -10 -2) | +35.4 | -43.9 |
| bell | `bell-partials` | 5/5 | 0.00 | 0.00 | -6 -3 0 -10 -3 (-6 -3 0 -10 -2) | +19.3 | +1.4 |
| bell | `bell-modal` | 5/5 | 0.00 | 0.00 | -1 -2 0 -10 -6 (-6 -3 0 -10 -2) | +18.7 | -2.3 |
| membrane | `membrane-comb` | 1/7 | 0.17 | n/a | 0 - - - - - - (0 -3 -6 -9 -12 -15 -18) | +69.8 | -23.9 |
| membrane | `membrane-partials` | 7/7 | 0.00 | 0.02 | 0 -3 -6 -10 -13 -16 -19 (0 -3 -6 -9 -12 -15 -18) | +29.6 | +1.0 |
| membrane | `membrane-modal` | 7/7 | 0.00 | 0.08 | 0 -4 -7 -11 -15 -19 -23 (0 -3 -6 -9 -12 -15 -18) | +29.2 | +0.6 |

- **Modes:** `modal` and `partials` hold every published ratio, exactly (the 0.78 ct on the bar's fifth mode is the reading's, the same for both). The comb holds a set's ratios only where they are harmonics: all three of the marimba's (1 : 4 : 10 is harmonic), 2 of 5 of the bar's and the bell's (the prime and the nominal of the bell, which the comb's pitch makes the octave), 1 of 7 of the membrane's.
- **Decays:** `modal` rings every mode at its listed T60 (within 0.08 %), as `partials` does.
- **Levels:** `partials` plays the lists (read back within 4 dB, except the marimba's third mode, 7 dB: a 150 ms decay read through a 100 ms window); `modal` plays them coloured by the noise strike's spectrum, up to 8 dB from the `partials` reading per mode (a different strike moves them differently). That is the strike's character, not an error of the bank; a flat strike (a click) would give the lists.
- **Attack:** the strike adds 15.7 to 29.2 dB of attack over the sustain to `modal`, about what the `partials` bank's instant start gives (17.8 to 29.6 dB); the comb's attack is the noise burst itself passing through (35 to 70 dB over its quiet ring).
- **Cost per voice** (callgrind, 16 voices, [modal.md](../../docs/dsp/modal.md#measurements)): `modal` 118.5 instructions per sample and voice, `partials` 81.2, `comb` 54.0 (plus the strike's `noise`, 22.0, for `comb` and `modal`).

Not compared: a REAPER sampler (the wishlist's first comparison), recordings of real instruments (none is in the repo), and the shapers (`structure`, `brightness`, `position`, `damping`), which the kit leaves at rest so the published ratios ring as written.
