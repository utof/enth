# Lag comparison kit (lane LAG, 2026-12-15)

**Nobody has listened to these yet.** The numbers below are measurements, not a verdict. The kit lets one listener (a person or an audio model) judge whether the hidden [`lag`](../../docs/dsp/lag.md) modulator ([ADR-0010](../../docs/adr/0010-lag-modulator.md)) turns one macro's jump into a timed gesture: a closure between two vowels, the voice's level dipping and its first formant falling together, made by one control.

Nothing here is audio: `python3 make_kit.py ENTH` builds both patches from the `init` template and writes the performance, byte for byte the files here.

## What is compared

One performance, `jump.perf.json`: a held G3 (1.3 s of 1.6), macro 1 jumping from 0 to 1 at 0.6 s and back to 0 at 0.75 s (no ramp: a jump, as a hand or a stepped automation point makes it). One base patch: the `init` template with its saw removed, the hidden `glottis` (the voice's pulse source) into a `formant` set to an open vowel (F1 850 Hz, F2 1200 Hz), the envelope's attack 30 ms, sustain 100 %, release 120 ms.

| Version | Patch | Macro 1 moves |
| --- | --- | --- |
| BEFORE | `patches/closure-before.patch.json` | `glottis1.level` (−85 %) and `formant1.f1` (−45 %: 850 Hz down to about 300 Hz) directly, at the macro's speed (the engine smooths every macro over 10 ms) |
| AFTER | `patches/closure-after.patch.json` | `lag1.input` (100 %); `lag1` moves the same two destinations at the same depths. `lag1` is linear, **rise 25 ms** (the closure: the level down, F1 down) and **fall 80 ms** (the opening) |

## Listen

From this folder, with `ENTH` the `enth` binary; mono 16-bit 24 kHz clips level-matched to −20 LUFS (`audition.json` lists each clip's gain):

```sh
$ENTH audition patches/closure-before.patch.json patches/closure-after.patch.json --labels before,after --perf jump.perf.json --out clips/closure
$ENTH render patches/closure-after.patch.json --perf jump.perf.json --out closure-after.wav
```

What to listen for: whether BEFORE's closure and opening read as jumps and AFTER's as movements; whether AFTER's 25 ms closure is fast enough to read as a consonant-like closure and its 80 ms opening as voicing coming back; whether the level and the formant move as one gesture. For a blind test, copy the patches under neutral names first.

## Measured

`python3 measure.py ENTH` (no dependencies; a few seconds) renders both versions and, separately, two probes that time the control alone. Measured on 2026-12-15 with the lane's build (`enth` from lane LAG's branch).

**The kit as rendered** (left channel, RMS in windows of two periods of G3, 10.2 ms, placed by their centre, so a move is smeared by about 5 ms either side): the level (dBFS) at ms after each move of macro 1, and the time from the move until the level stays within 1 dB of where it goes:

| Version | Move | Open, closed | +0 | +5 | +10 | +15 | +20 | +25 | +30 | +40 | +60 | +80 | +100 | Within 1 dB |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| BEFORE | closure | −17.2, −31.0 | −16.8 | −16.9 | −18.2 | −20.7 | −24.9 | −27.0 | −29.7 | −30.9 | −31.4 | −31.4 | −31.4 | 32 |
| | opening | −17.2, −31.0 | −26.3 | −20.9 | −17.0 | −16.2 | −17.0 | −17.2 | −17.2 | −17.2 | −17.2 | −17.2 | −17.2 | 9 |
| AFTER | closure | −17.2, −31.4 | −16.6 | −15.8 | −16.5 | −17.5 | −16.9 | −17.8 | −22.2 | −27.7 | −31.1 | −31.4 | −31.4 | 51 |
| | opening | −17.2, −31.4 | −30.8 | −28.0 | −24.7 | −21.4 | −18.2 | −16.1 | −16.0 | −19.9 | −15.5 | −16.1 | −17.1 | 85 |

**The control alone** (two probes built by `measure.py`: a sine at full sustain whose `level` macro 1 moves at 100 %, directly or through a lag with the AFTER's own `lag1` settings, on the same performance; the sine's amplitude in every sample): ms from the macro's move to 10, 50, 90 and 99.9 % of the way:

| Probe | Up: 10 / 50 / 90 / 99.9 % | Down: 10 / 50 / 90 / 99.9 % |
| --- | --- | --- |
| direct (BEFORE's path) | 0.6 / 5.0 / 9.0 / 10.0 | 1.0 / 5.0 / 9.3 / 10.0 |
| through `lag1` (AFTER's path) | 2.5 / 12.5 / 22.5 / 24.7 | 8.0 / 40.0 / 72.0 / 80.0 |

- **The control is the lag's to the millisecond:** a straight line that arrives at 25 ms going up and 80 ms coming down (99.9 % at 24.7 and 80.0 ms); without the lag the same jump lands in the macro's 10 ms smoothing both ways.
- **The sound's level does not trace the control**, because the formant moves with it: as F1 falls from 850 Hz toward 300 Hz it passes the voice's 4th, 3rd and 2nd harmonics (784, 588, 392 Hz) and lifts the level on the way. Measured with the same windows on one route at a time (not in the kit), the level route alone takes the BEFORE voice down in about 15 ms, and the F1 route alone raises its settled level by about 2 dB and by up to 6 dB on the way. So AFTER's level holds near the open level for the first 25 ms of the closure and falls over the next 35 (within 1 dB of closed at 51 ms; BEFORE at 32 ms), and its opening comes back with a bump at +30 to +60 ms (F1 crossing the harmonics on the way up), within 1 dB of open at 85 ms (BEFORE at 9 ms).
- Moving F1 alone at another depth, or the level alone, would give a cleaner level curve; the kit keeps the closure the request described (the level and a formant on one control).

## Files

- `make_kit.py`: the patch and performance writer (`ENTH`); `measure.py`: the tables above.
- `patches/closure-before.patch.json`, `patches/closure-after.patch.json`; `jump.perf.json`: the performance.
