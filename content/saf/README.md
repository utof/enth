# Safety stage comparison kit (lane SAF, 2026-12-14)

**Nobody has listened to these yet.** The numbers below are measurements, not a verdict. The kit lets one listener (a person or an audio model) judge what the hidden master [`safety`](../../docs/dsp/safety.md) stage (a sample-peak limiter with a ceiling, no delay, transparent below its knee) does to patches that overshoot, and that it leaves a quiet one alone.

Nothing here is audio: `python3 make_kit.py ENTH` builds the patches from the CLI's templates and writes the two performances, byte for byte the files here (lane FIX moved the lane's scratch kit here on 2026-12-15; today's `enth` writes the same bytes the lane's did).

## What is compared

Five BEFORE/AFTER pairs (`patches/<pair>-before`, `<pair>-after`); each AFTER is its BEFORE plus `{"add": "safety"}` at the defaults (ceiling −1 dBFS, knee 3 dB, hold 20 ms, release 200 ms):

| Pair | BEFORE | Performance |
| --- | --- | --- |
| hot | the `pad_2osc` template, master +12 dB | `chord.perf.json`: C3 E3 G3 B3 at velocity 110, held 2.5 s of 4 |
| warm | the `bass_sub` template, master +6 dB | `bass.perf.json`: C2, C2, G1, A#1 at velocity 120 over 3 s of 4 |
| ring | the `init` template and a `ladder` at resonance 100 % and 700 Hz (it self-oscillates), master +12 dB | `chord.perf.json` |
| init | the `init` template as it comes | the default note |
| quiet | `init`, master −12 dB (under the knee) | the default note |

## Listen

From this folder, with `ENTH` the `enth` binary; mono 16-bit 24 kHz clips level-matched to −20 LUFS (`audition.json` lists each clip's gain):

```sh
$ENTH audition patches/hot-before.patch.json patches/hot-after.patch.json --labels before,after --perf chord.perf.json --out clips/hot
$ENTH render patches/hot-before.patch.json --perf chord.perf.json --bits 24 --out hot-before-pcm24.wav
$ENTH audition hot-before-pcm24.wav patches/hot-after.patch.json --labels clipped,limited --perf chord.perf.json --out clips/hot-clipped
$ENTH audition patches/warm-before.patch.json patches/warm-after.patch.json --labels before,after --perf bass.perf.json --out clips/warm
$ENTH audition patches/ring-before.patch.json patches/ring-after.patch.json --labels before,after --perf chord.perf.json --out clips/ring
```

The first is the honest comparison for the stage's sound: `audition` level-matches from the float render, so its BEFORE clip is the unclipped signal turned down (−29.5 dB), not what a converter would play. The second (`hot-clipped`) puts beside it the BEFORE written as 24-bit PCM, clipped at full scale, which is what an interface plays without the stage. What to listen for: pumping after the chord's attack (the 20 ms hold and 200 ms release), distortion on the bass's first cycles (the instant attack soft-clips the first peak), and how the ringing filter's tone changes when 10 dB comes off it. For a blind test, copy the patches under neutral names first.

## Measured

`python3 measure.py ENTH` (no dependencies; a few seconds) renders every patch with `enth render` (both channels; the true peak is its 4× reading; the stage's reading is `enth.render/1`'s `safety`) and reads the loudness with `enth describe`. Re-measured on 2026-12-15 by lane FIX with the release build of `cff4a4d5`: **the same numbers as lane SAF's report and [safety.md](../../docs/dsp/safety.md#comparison-kit-measured-nobody-has-listened).**

| Pair | | Sample peak (dBFS) | True peak (dBTP) | Clipped (%) | LUFS-I | Max reduction (dB) | Acting (s / % of the clip) |
| --- | --- | --- | --- | --- | --- | --- | --- |
| hot | before | +22.67 | +22.68 | 50.4 | +9.4 | | |
| | after | −1.00 | −0.95 | 0 | −11.3 | 23.67 | 3.02 / 75.6 |
| warm | before | +6.41 | +6.42 | 19.2 | −7.5 | | |
| | after | −1.00 | −0.98 | 0 | −13.3 | 7.41 | 3.07 / 76.8 |
| ring | before | +8.55 | +8.56 | 13.7 | −2.9 | | |
| | after | −1.00 | −0.96 | 0 | −10.3 | 9.55 | 2.61 / 65.3 |
| init | before | −3.215 | −2.39 | 0 | −12.1 | | |
| | after | −3.26 | −2.44 | 0 | −12.1 | 0.04 | 0.04 / 1.4 |
| quiet | before | −15.21 | −14.39 | 0 | −24.1 | | |
| | after | −15.21 | −14.39 | 0 | −24.1 | 0 | 0 / 0: the sample data identical, byte for byte |

- No sample of an AFTER passes the ceiling; the true peak stays under 0 dBTP (−0.95 to −0.98 dBTP here: the stage limits sample peaks only, so an inter-sample peak can rise a little above −1).
- `init` as it comes peaks at −3.2 dBFS, above the default knee's start (−4 dBFS), so the stage takes 0.04 dB off its loudest moments: **the threshold is `ceiling − knee`, not the ceiling.**
- The hot pad is extreme on purpose (23.7 dB of reduction); the bass and the ringing filter are the realistic overshoots (7 to 10 dB).

## Files

- `make_kit.py`: the patch and performance writer (`ENTH`); `measure.py`: the table above.
- `patches/`: the ten patches; `chord.perf.json`, `bass.perf.json`: the performances.
