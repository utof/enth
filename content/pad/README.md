# Pad comparison kit (lane PAD, 2026-12-15)

**Nobody has listened to these yet.** The numbers below are measurements, not a verdict. The kit lets one listener (a person or an audio model) judge whether the hidden [`pad`](../../docs/dsp/pad.md) generator, one voice per note, sounds like an ensemble where `spectrum` alone sounds like one still tone, and how it compares with the unison voices it would replace.

## What is compared

Two pads on a four-note chord, each in four versions (`patches/`, written by `python3 make_kit.py ENTH`) that share the harmonic profile, the envelope (attack 250 ms, release 700 ms) and the level:

| Version | What plays each note | Voices per note |
| --- | --- | --- |
| `before1` | one `spectrum` (no unison): the profile as one still tone | 1 |
| `before2-x4` | four copies of that `spectrum`, detuned ±5 and ±15 cents (choir) or ±4 and ±12 cents (strings), half level each; mono | 4 |
| `before2-wt7` | a `wt` with 7 unison copies, spread across the stereo field (detune 30 cents for the choir, 20 for the strings): the classic supersaw ensemble, on the nearest table `wt` has (the formant sweep at an "ah" for the choir, the saw for the strings) | 7 |
| `after` | one `pad` (width 40 cents and spread 80 % for the choir, 14 cents and 100 % for the strings) | 1 |

- **Choir** (`choir-*`, C3 G3 C4 E4, `choir.perf.json`): profile A an "ah" (an F1 bump near harmonic 5, an F2 near 9 at C3), B an "oo" (a steep fall from the fundamental); an MSEG moves `morph` from A at 1 s to B at 4 s in `before1`, `before2-x4` and `after` (`wt` has no such morph: its version stays on the "ah").
- **Strings** (`strings-*`, D3 A3 D4 F#4, `strings.perf.json`): a saw's levels tilted −2 dB per octave, A = B (so the `pad` holds one table per zone).

## Listen

From this folder (`ENTH` is the `enth` binary). The first two calls are the sound (mid), level-matched to −20 LUFS; the `--side` ones hear only `(L − R)/2`, the width (the two `spectrum` versions are mono, so they are silent there and a note says so).

```sh
enth audition patches/choir-before1.patch.json patches/choir-before2-x4.patch.json patches/choir-before2-wt7.patch.json patches/choir-after.patch.json --labels "before1,before2-x4,before2-wt7,after" --perf choir.perf.json --concat --out clips/choir
enth audition patches/strings-before1.patch.json patches/strings-before2-x4.patch.json patches/strings-before2-wt7.patch.json patches/strings-after.patch.json --labels "before1,before2-x4,before2-wt7,after" --perf strings.perf.json --concat --out clips/strings
enth audition patches/choir-before2-wt7.patch.json patches/choir-after.patch.json --labels "before2-wt7,after" --perf choir.perf.json --side --out clips/choir-side
enth audition patches/strings-before2-wt7.patch.json patches/strings-after.patch.json --labels "before2-wt7,after" --perf strings.perf.json --side --out clips/strings-side
```

What to listen for: whether `after` sounds like many voices (a choir, a section) rather than one tone or one tone with a chorus on it; whether its motion is slow and even, or a fast regular wobble (`before2-x4` beats at a few hertz, at the detune's rates); whether it sounds wide and still mono-compatible; whether the choir's "ah" to "oo" keeps its level; and whether anything in `after` repeats audibly (the loop is 0.9 s at the low notes, a third of that up high).

## Measured

`python3 measure.py ENTH` (numpy, scipy; about 5 minutes) renders every patch with `enth render` (48 kHz, 32-bit float, stereo) with its routes dropped (so the choir stays on A): one note held 5 s (C3 for the choir, D3 for the strings) and the chord. On 1–5 s:

- **Spread**: per harmonic `k` = 1…8 of the note, the power-weighted RMS distance of the spectrum from `k·f0`, in cents, within ±50 cents (Hann, zero-padded to 2^19 points); median over `k`. The window alone reads about 0.4 cents (`before1`). For the `pad` a band's width over 4 is the prediction (the power of `exp(−x²)` has a standard deviation of a quarter of its `1/e` width): 10 cents at 40, 3.5 at 14.
- **Beating**: each harmonic band (`k·f0 ± f0/2`) of the note as an envelope (the analytic signal's magnitude): its rate (the centroid of the envelope's spectrum, 0.2–40 Hz; median over `k` = 1…8, with the 10th and 90th percentiles of the per-harmonic rates) and depth (standard deviation over mean). A narrow band of noise has a depth of 52 %.
- **Width**, on the chord: the channels' correlation; the mono sum's level against the channels' mean power (0 dB for equal channels, −3 dB for unrelated ones); and the mono sum's ripple, the spread of that level over third-octave bands from 100 Hz to 8 kHz (a comb would show here).
- **Morph** (the choir as auditioned, one note): the power in 250 ms windows over 1–4 s (the morph), averaged over 16 render seeds (each another texture) against its median: the worst deviation; beside it the same for the still renders (what the 16-seed average leaves of the texture's own fluctuation), and the level of B (4.3–4.9 s) against A (0.5–1.0 s). For the `pad` also at width 0: one render of a still, periodic tone, so the morph law alone.

| Set | Patch | Spread (ct) | Beating rate, median (10th–90th) | Envelope depth | Correlation L/R | Mono sum | Mono ripple | Morph: level dev / still dev / B vs A |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| choir | `before1` | 0.4 | 0.32 Hz (0.30–0.38) | 0 % | +1.000 | +0.00 dB | 0.00 dB | 0.02 / 0.01 / −0.00 dB |
| choir | `before2-x4` | 11.2 | 6.77 Hz (2.11–11.24) | 36 % | +1.000 | +0.00 dB | 0.00 dB | 1.31 / 0.77 / +0.57 dB |
| choir | `before2-wt7` | 20.0 | 7.04 Hz (3.00–12.06) | 44 % | +0.694 | −0.72 dB | 0.39 dB | (no morph) |
| choir | `after` | 10.0 | 3.88 Hz (1.81–6.75) | 49 % | +0.309 | −1.84 dB | 0.00 dB | 0.92 / 0.71 / +0.49 dB; width 0: 0.11 / −0.01 dB |
| strings | `before1` | 0.4 | 0.31 Hz (0.29–0.40) | 0 % | +1.000 | +0.00 dB | 0.00 dB | |
| strings | `before2-x4` | 9.0 | 6.09 Hz (1.89–10.20) | 37 % | +1.000 | +0.00 dB | 0.00 dB | |
| strings | `before2-wt7` | 13.3 | 5.16 Hz (2.06–8.39) | 44 % | +0.555 | −1.09 dB | 0.18 dB | |
| strings | `after` | 3.7 | 1.80 Hz (0.68–3.01) | 48 % | −0.000 | −3.01 dB | 0.00 dB | |

Read it as:

- **Spread.** The `pad`'s bands are as wide as asked (10.0 against 10, 3.7 against 3.5 plus the window), with one voice; `before2-x4` reaches 9–11 cents with four, `before2-wt7` 13–20 with seven.
- **Beating.** The `pad`'s envelopes move as deeply as the unisons' (48–49 %, about a narrow band of noise's 52 %) but two to three times slower and less regularly: the motion is the band's own and grows with its width (1.8 Hz at 14 cents, 3.9 Hz at 40). `before2-x4`'s rates come from the copies' pairwise detunes (harmonic `k` of two copies `d` cents apart beats at `k·f0·(2^(d/1200) − 1)`), so they rise with `k` and repeat.
- **Width.** The correlation is `cos(spread · 90°)` to three decimals (0.309 at 80 %, 0 at 100 %), and the mono sum is exactly `10·log10((1 + cos θ)/2)` with no ripple: no comb, unlike the unison `wt` (0.2–0.4 dB of ripple over the bands).
- **Morph.** At width 0 (no texture) the level through A → B stays within 0.11 dB and B sits 0.01 dB from A. With the bands, the 16-seed average still moves by 0.9 dB where the still renders move by 0.7 dB: what is left of the texture after 16 seeds, not the morph. `spectrum`'s own morph (`before1`) is flat; four detuned `spectrum` copies move by 1.3 dB.

### Cost per note (4-note chord)

Callgrind instruction counts per note and sample of a 4-note chord (`crates/enth-engine/benches/pad.rs`; the full table is in [pad.md](../../docs/dsp/pad.md#cost)). The kit's patches set other details (detunes, tables), but the costs per voice are these:

| Version | Voices per note | Instructions per note-sample |
| --- | --- | --- |
| `before1` (one `spectrum`) | 1 | 96.8 |
| `before2-x4` (four `spectrum` copies) | 4 | 392.7 |
| `before2-wt7` (`wt`, 7 unison copies, stereo) | 7 | 304.6 |
| `after` (one `pad`, morph at an end / between) | 1 | 173.4 / 230.4 |

## Files

- `make_kit.py ENTH`: writes `patches/` with `enth new` and `enth apply` (the ops are in the script).
- `measure.py ENTH [--json FILE]`: the table above.
- `choir.perf.json`, `strings.perf.json`: the chords, held 5 s in 6 s.
