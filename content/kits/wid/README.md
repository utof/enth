# Width and send comparison kits (lane WID, 2026-12-14)

**Nobody has listened to these yet.** The numbers below are measurements, not a verdict. The two kits let one listener (a person or an audio model) judge lane WID's hidden effects for "a centred bass under a wide texture" ([sola-recreation-wishlist.md](../../../docs/sola-recreation-wishlist.md), the backlog's row): [`width`](../../../docs/dsp/width.md), which keeps the bass mono below a crossover and the highs as wide as they were, and [`reverb_send`](../../../docs/dsp/send.md), a reverb return pre-delayed and ducked by the dry sound.

Nothing here is audio: [`make_kit.py`](make_kit.py) (no dependencies) writes the five patches and two performances, byte for byte the files here (lane WID wrote them by hand; lane FIX put them in the script and added this README and `measure.py` on 2026-12-15).

## What is compared

**Width** (`pad.perf.json`: C1 and C2 at velocity 110, a C3 triad 50 ms later at 100, held 2 s of 3):

- `width-before`: a seven-copy unison wavetable saw at full spread (today's way to widen a pad), seeded phases, no width stage;
- `width-after`: the same through `width` at its defaults (crossover 120 Hz, low width 0 %, high width 100 %).

**Reverb** (`phrase.perf.json`: C3 E3 G3 C4, 0.2 s each a quarter second apart, twice, a second of silence after each):

- `reverb-before`: a reset-phase saw with a 30 ms release through the plain `reverb` at its defaults;
- `reverb-after`: the same saw through `reverb_send` at its defaults (the reverb's defaults, 30 ms pre-delay, the tail ducked 9 dB by the dry sound, 300 ms release);
- `reverb-after-bloom`: the send with the wet at −1 dB, a 12 dB duck and a 150 ms release, so the gaps keep the plain reverb's level while the notes stay clear.

## Listen

From the repository root, with `ENTH` the `enth` binary:

```sh
$ENTH audition content/kits/wid/width-before.patch.json content/kits/wid/width-after.patch.json --perf content/kits/wid/pad.perf.json --labels before,after --out kit-width
$ENTH audition content/kits/wid/width-before.patch.json content/kits/wid/width-after.patch.json --perf content/kits/wid/pad.perf.json --labels before,after --side --out kit-width-side
$ENTH audition content/kits/wid/width-before.patch.json content/kits/wid/width-after.patch.json --perf content/kits/wid/pad.perf.json --labels before,after --side --band 0-150 --no-match --out kit-width-side-low
$ENTH audition content/kits/wid/reverb-before.patch.json content/kits/wid/reverb-after.patch.json content/kits/wid/reverb-after-bloom.patch.json --perf content/kits/wid/phrase.perf.json --labels before,after,after-bloom --out kit-reverb
$ENTH audition content/kits/wid/reverb-before.patch.json content/kits/wid/reverb-after.patch.json content/kits/wid/reverb-after-bloom.patch.json --perf content/kits/wid/phrase.perf.json --labels before,after,after-bloom --side --no-match --out kit-reverb-side
```

What to listen for: in the width pair's mid (the default view, the mono fold-down) the two should sound the same; in its side the sub should be gone after and the highs as wide; the third call keeps the level difference (`--no-match`: matched, the near-silent AFTER would be boosted by up to 40 dB). In the reverb kit, whether the notes sound clearer with the send and whether the tail still fills the gaps (at the defaults the gaps lose about 5 dB of tail, because a 300 ms release is still recovering in a one-second gap; the bloom setting keeps them). `--side` hears only the reverb there, since the dry saw is mono.

## Measured

`python3 measure.py ENTH` (numpy, scipy; about two seconds) renders every patch on its performance with `enth render` and reads the renders (lane WID's analysis, as in the engine tests `the_comparison_kit_numbers` of `crates/enth-engine/tests/width.rs` and `send.rs`, which play the same material at other levels: their tables are in the two pages). Re-measured on 2026-12-15 by lane FIX with the release build of `cff4a4d5`: **the same numbers as lane WID's report and the two pages.**

**Width**, 0.5 to 2.0 s: the mono fold-down's loss ($10\log_{10}\frac{\sum (L+R)^2}{2\sum (L^2 + R^2)}$: 0 dB for a mono signal, −3 dB for unrelated channels), the channels' correlation below 60 Hz and above 480 Hz (Linkwitz-Riley 4th-order splits), the side against the mid below 60 Hz:

| Patch | Fold-down loss | Correlation below 60 Hz | Correlation above 480 Hz | Side vs mid below 60 Hz |
| --- | --- | --- | --- | --- |
| `width-before` | −1.09 dB | 0.643 | 0.539 | −6.5 dB |
| `width-after` | −0.57 dB | 0.999 | 0.540 | −32.5 dB |

`enth audition --side` reports the side at −22.2 LUFS before and −24.08 after, and below 150 Hz at −28.45 and −35.47 LUFS (the clips' `heard` levels, before matching; lane WID's report rounds the first to −28.5).

**Reverb**: the wet path is the output's mid minus a render of the same saw with no effect; its RMS during the notes (0.1–0.95 s and 2.1–2.95 s) and in the gaps (1.1–2.0 s and 3.1–4.0 s). The dry saw is −17.2 dBFS during the notes.

| Patch | Wet during the notes | Wet in the gaps | Gaps − notes |
| --- | --- | --- | --- |
| `reverb-before` | −25.4 dBFS | −36.9 dBFS | −11.5 dB |
| `reverb-after` | −34.5 dBFS | −41.8 dBFS | −7.3 dB |
| `reverb-after-bloom` | −32.5 dBFS | −36.2 dBFS | −3.7 dB |

In `enth audition`'s side view (`--no-match`) the tail measures −27.32 LUFS before, −36.68 after and −33.73 after-bloom.

## Files

- `make_kit.py`: writes the patches and performances; `measure.py`: the tables above (numpy, scipy).
- `width-before`, `width-after`, `reverb-before`, `reverb-after`, `reverb-after-bloom` (`.patch.json`); `pad.perf.json`, `phrase.perf.json`.
