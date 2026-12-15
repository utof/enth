# Partial bank (`partials`; `enth-engine::modules::partials`)

- **Status: implemented and hidden (lane SNP, 2026-12-15).** Nobody has listened to it yet: every claim below is a measurement.
- Kind `partials`, discriminant 25 (appended after lane GLO's `glottis`, 24), section `generators`, id prefix `partials` (partials1, partials2…), rate voice, 57 parameters. **Hidden**: patches, the engine and every CLI command accept it by key and address, and `enth modules`, the near-miss suggestions, the generator, the answer code and the editor's Add menu leave it out until a listing lane gives it an answer-code row, a lesson and a guide page.
- **The editor** (lane UIB): its card draws the bank as a table of ratio, level and decay per partial (drag a cell, or double-click it to type a value), a plot of the partials at their stretched ratios, and the global controls as knobs (docs/editor.md, "Card bodies").
- A bank of 16 real sine partials per voice, each with its own **ratio** to the note (0.25 to 32, any value: a glass's 2.32, a bell's doublet 1.0019), **level** (dB) and **decay** (the time to fall 60 dB, or hold), and three global controls: `stretch` (inharmonicity, cents per octave of ratio), `decay_tilt` (higher partials die sooner) and `detune` (a seeded spread per partial). It plays what a single-cycle table cannot: partials that are not harmonics, each dying at its own rate. `spectrum` ([spectrum.md](spectrum.md)) stays the tool for harmonic spectra and morphs between them.
- Sources: none ported. The complex-rotator recurrence and its renormalisation are textbook; the glass and bell ratios in the kit are from the Csound manual's "Modal Frequency Ratios" (Appendix E, contributed by Scott Lindroth, compiled by John Bower), used as data. The research behind the work is `_local/research/2026-12-14-18-additive-spectral-and-wavetable.md` (local, not in the repo).
- **In the editor** (lane UIC): a sound file dropped on the table sets its ratios, levels and decays as `enth spectrum FILE --partials partials1` does, one undo step ([editor.md](../editor.md#sound-files-lane-uic)).

## From the CLI

```sh
enth new --template init --out glass.patch.json
enth apply glass.patch.json --ops '[
  {"remove": "osc1"},
  {"add": "partials", "id": "partials1", "params": {"phase_mode": "reset"}},
  {"set": "env1.attack", "to": "0ms"}, {"set": "env1.sustain", "to": "100%"},
  {"set": "partials1.ratios", "to": "1 2.32 4.25 6.63 9.38"},
  {"set": "partials1.levels", "to": "0 -4 -9 -14 -20"},
  {"set": "partials1.decays", "to": "6s 3.5s 2s 1.2s 800ms"}
]'
enth apply glass.patch.json --set 'partials1.levels=0 -3 -9' --set partials1.stretch=5ct   # --set: spaces inside a list
enth get glass.patch.json partials1.ratios partials1.levels partials1.decays             # "1 2.32 4.25 6.63 9.38", ...
enth render glass.patch.json --note C5 --hold 4.5s --dur 5s --out glass.wav
enth spectrum glass.wav@0 --partials --decay-at 0.5                                     # reads the bank back
```

- **The bank as three lists.** `partials1.ratios`, `partials1.levels` and `partials1.decays` stand for `r1` … `r16`, `l1` … `l16` and `d1` … `d16`, partial 1 first, separated by spaces or commas (a string) or as a JSON array: ratios as numbers; levels in dB with `off` (or `-inf`) for silence; decays in ms or with `s` (`800ms`, `3.5s`), `hold` (or `inf`) for none. The partials after a list take their rest value (the ratio `k` for partial `k`, level off, decay hold), so a list says the whole bank. A list becomes 16 plain `set` ops (undo, the inverse ops and the patch file are those of 16 single sets); more than 16 entries or none is `bad_op`; an entry that is not a value is the parameter's own error with the entry's path (`to[2]`). `enth get` prints each list back with the trailing rest values left out, and reading it back gives the same values. Each value is also a parameter of its own (`partials1.r3`).
- **From a sound:** `enth spectrum FILE@START --partials [ID]` reads the window's strongest peaks as such a bank, with the decays from a second window (`--decay-at`), and prints the three lists and their ops ([agent-cli.md](../agent-cli.md#a-spectrum-from-a-sound-enth-spectrum)).
- **Routes** reach `semi`, `fine` and `level` (the modulatable ones) from any voice source. The ratios, levels and decays are plain (not structural, not modulatable): automation and value events change them, and the bank is recomputed at the next segment (below).

## What it plays

1. **Ratios.** Partial `k` sounds at `note · ratio_k`, then `stretch` multiplies its log ratio by `1 + stretch / 1200` (so +10 ct stretches a ratio of 2 by 10 ct, 4 by 20 ct: piano-like inharmonicity on a harmonic bank), and `detune` adds a seeded offset drawn once per bank, uniform in ±`detune` cents per partial (`seed` chooses the draw). Defaults: ratio `k` for partial `k` (a harmonic series).
2. **Levels.** dB, −60 … 0; −60 is off (amplitude exactly 0). The levels are relative: the bank is scaled to unit power (`Σ amp² = 1`), so a single partial at any level plays as a full-scale sine and only the balance matters. Defaults: a saw's levels (`−20·log10 k`, rounded to 0.1 dB).
3. **Decays.** Each partial falls 60 dB in `decay_k · ratio_k^(−decay_tilt/100)` (with `decay_tilt` 100 %, a partial at ratio 4 dies four times sooner than the fundamental); 60 s means hold. The fall is exponential from the note's start, one multiply per partial per 32-sample segment, the gain ramped linearly across the segment. Defaults: every partial holds, so a default `partials` is a 16-partial saw.
4. **Pitch.** Each partial's rotation per sample comes from the segment's mean pitch (`(pitch_prev + pitch_cur) / 2`, plus `semi` and `fine`): bends, glide, vibrato and `fine` routes move every partial once per segment, the phase continuous.
5. **The alias guard.** A partial at or below 0.40 of the sample rate plays at its level; from 0.40 to 0.45 its gain falls linearly to 0, and above it is silent. The gain follows the pitch per segment, so a glide or bend through the band fades a partial in or out without a click.
6. **Phases** per note: `free` (default, as `osc`) from the render seed, `seeded` from `seed`, `reset` every partial at `phase`.
7. `semi`, `fine`, `level` are `osc`'s; a route out of a `partials` carries its output before `level`, as `spectrum`'s does.

**Why these parameters.** 16 partials × 3 values = 48, plus 9 others, is 57 of the answer code's 63 per kind. Decay per partial (not a slope alone), because a bell's or a glass's modes do not decay by any one law; `decay_tilt` is the one-knob version when they do. 16 partials because the reading (`--partials`) and the glass and bell kits need at most 16, and the cost is per partial (below): the bank runs all 16 whatever their levels.

## The kernel

- **Complex rotators.** Each partial is a unit phasor `z = cos φ + i·sin φ` turned by `w = e^{iω}` once per sample (four multiplies and two adds); the output is `im z`. The 16 partials of a voice sit in fixed arrays (struct of arrays), one loop over them per sample, summed in one fixed order (`(y[j] + y[j+4]) + (y[j+8] + y[j+12])` per lane `j` of 4, then the four lanes pairwise), so the result does not depend on how the compiler vectorises the loop.
- **Renormalised** once per segment by one Newton step, `z · (1.5 − ½|z|²)`: the level does not drift (20 s held: +0.000000 dB, +0.000000 ct).
- **Bit-exact by construction:** no FMA (Rust never contracts `a * b + c`), `sinf`/`cosf`/`exp`/`exp2`/`log2` from the pinned `libm` (`enth_dsp::util::math`), the bank computed in `f64` and rounded to `f32` once; the same bits for any host block size (tested); the goldens below run under wasm32 as well (`cargo xtask golden --wasm`). AArch64 was not run here.
- **Real-time safe:** no allocation after `new`, no locks; the bank is recomputed only when one of its 52 inputs changes (bits compared), off the per-sample path; an envelope below −400 dB is flushed to 0, so nothing goes subnormal.

## Measurements

`cargo test -p enth-engine --test partials -- --nocapture` prints them; the bounds are the tests' asserts. "Frequency" is read from the phase advance between two Blackman-Harris windows, "T60" from the level fall between them.

| What | Measured | Bound |
| --- | --- | --- |
| The glass bank (ratios 1 … 9.38, levels 0 … −20 dB, decays 6 … 0.8 s) at A4: each partial's frequency / level against the loudest / T60 | within 0.0001 ct / 0.0000 dB / 0.002 % | 0.01 ct / 0.02 dB / 0.5 % |
| The same with `stretch` 10 ct, `decay_tilt` 100 %, `detune` 15 ct (T60s down to 0.084 s) | within 0.003 ct of the stretched, detuned ratio / 0.0000 dB / 0.04 % | the same |
| A bend of +2 semitones, every partial | within 0.0001 ct | 0.01 ct |
| After a 100 ms glide A3 → A4: partial 1 | 440.0000 Hz | |
| Clicks while gliding: the largest sample-to-sample step, against a held note's at A4 | 0.1847 vs 0.1996 | at most 1.01 × the held note's |
| The alias guard, a single partial at 0.38 / 0.425 / 0.46 of the sample rate | −3.0103 dBFS (full level) / 6.0206 dB under that / silent | 0.01 dB / 0.01 dB / under 1e-6 |
| A 2 s glide up through the fade: the largest rise / fall of the RMS per 512 samples (from 0.5) | 0.0015 / 0.0205 | 0.01 / 0.05 |
| A held partial over 20 s: level / frequency drift | +0.000000 dB / +0.000000 ct | 0.001 dB / 0.001 ct |
| A partial set to a 10 ms decay: the output from 1 s on / subnormals | exactly 0.0 / none | true silence |

A single partial at level 0 dB reads −3.0103 dBFS on each channel: the voice's constant-power pan at the centre.

**Cost** (callgrind, `cargo bench -p enth-engine --bench partials`, 1 s at 48 kHz, 16 held voices, the engine skeleton's 37.4 M instructions subtracted, per sample and voice):

| Case | Instructions (1 s, 16 voices) | Per sample and voice |
| --- | --- | --- |
| The engine skeleton (`skeleton_16v`: the init patch's saw and envelope) | 37,403,344 | 0 (the reference) |
| `partials`, the default bank, still (`plain_16v`) | 99,789,581 | 81.2 over the skeleton |
| `partials`, the glass (5 partials on, 11 off; `glass_16v`) | 99,789,484 | 81.2: the bank runs all 16 whatever their levels |
| `partials`, a 5 Hz LFO on `level` (`tremolo_16v`) | 106,044,059 | 89.4 (the LFO and the level route) |
| `partials`, the same LFO on `fine` (`vibrato_16v`) | 141,019,361 | 134.9: a pitch moving every segment recomputes the 16 rotations (`sinf`, `cosf`), +45.6 over the tremolo |
| `spectrum`, still, the same run (`spectrum_16v`) | 111,195,080 | 96.1 |
| `wt`, still, the same run (`wt_16v`) | 112,566,469 | 97.9 |

In lane SAF's table of one case per kind ([cost.md](cost.md), `cargo xtask cost`) the `partials` case reads 99,905,081 instructions, 81.2 per voice-sample, the same. So a bank of 16 partials costs less than a `spectrum` or `wt` voice when its pitch holds (81 against 96 to 98 instructions per sample and voice, about 5 per partial) and about 40 % more under vibrato or glide. One voice alone: `plain_1v` 9,461,133. No table and no plan-compile time; 1.4 KB of state per module (16 phasors, rotations, gains and envelopes per voice).

## The comparison kit: a wine glass and a small handbell

The backlog's glass tone and a small bell, two inharmonic sounds that `spectrum` can only approximate. The kit is part 2 of [`content/snp/`](../../content/snp/README.md) (lane SNP's, moved into the repository by lane FIX on 2026-12-15): `make_kit.py ENTH` synthesises the ORIGINALs, reads them and writes the patches, `measure.py ENTH` prints the table below (re-measured on 2026-12-15: the same numbers); nothing in it is a recording.

- **ORIGINAL** (synthetic): exponentially decaying sines from $t = 0$ with fixed random phases, plus a 4 ms strike (high-passed noise, 25 dB under the peak). The **glass** at C5 (523.25 Hz): the Csound manual's wine-glass ratios 1, 2.32, 4.25, 6.63, 9.38, with levels 0, −4, −9, −14, −20 dB and T60s 6, 3.5, 2, 1.2, 0.8 s chosen here (the manual gives ratios only). The **small handbell** at E6 (1318.51 Hz; the manual measured its bell at 1312 Hz): the manual's first 16 of its 22 modes, doublets included (1 and 1.0019 are 2.5 Hz apart), each doublet's second mode 3 dB under its first, the pairs 3 dB apart, T60 $\max(0.4, 4.5 / r)$ s.
- **BEFORE**, the best `spectrum` approximation found: a sub-fundamental, so harmonics stand in for the partials. The glass on $f_0/3$ (`semi` −19, `fine` −2): harmonics 3, 7, 13, 20 for ratios 1, 2.33, 4.33, 6.67 (+10, +34, +10 ct off), the fifth partial (9.38, harmonic 28) out of reach. The bell on $f_0/4$ (`semi` −24): harmonics 4, 7, 10, 12, 15, 18, 20, 24 for its eight pairs (each pair one harmonic, up to 50 ct off), with a second `spectrum` 3 ct sharp at 70 % for the doublets' beating. Each: spectrum A at the onset, B as the modes stand 2 s later, a one-shot MSEG moving `morph` over 2 s, and the amp envelope's RC decay set to the fundamental's T60 (80 dB in 8 s for the glass, 6 s for the bell): one lane, one envelope.
- **AFTER**: `enth spectrum ORIGINAL@0 --hz F0 --partials --decay-at 0.5` (the glass with 250 ms windows, the bell with 2 s windows) and its three `--set` lists applied to a `partials` bank. **AFTER2** (bell): the same with 1 s windows.

Every render is read back the same way, and compared with the true modes (each mode against the nearest read partial within 1.5 %) and over time (band energies in overlapping sixth-octave bands, 200 Hz to 16 kHz, at 0.05, 0.5, 1 and 2 s, RMS over the bands within 40 dB of the original's loudest):

| Version | Modes found | RMS ratio error | RMS level error | Median T60 error | Band error at 0.05 / 0.5 / 1 / 2 s |
| --- | --- | --- | --- | --- | --- |
| Glass, ORIGINAL read back | 5 of 5 | 0.00 ct | 0.00 dB | 0.0 % | (the reference) |
| Glass, BEFORE (`spectrum` on $f_0/3$ + a morph lane) | 3 of 5 | 7.9 ct | 0.03 dB | 37 % | 8.3 / 10.5 / 8.1 / 2.0 dB |
| Glass, AFTER (`partials` from the reading) | 5 of 5 | 0.00 ct | 0.00 dB | 0.0 % | 0.0 / 0.0 / 0.0 / 0.0 dB |
| Bell, ORIGINAL read back | 16 of 16 | 0.05 ct | 0.01 dB | 0.0 % | (the reference) |
| Bell, BEFORE (two `spectrum`s on $f_0/4$ + a morph lane) | 13 of 16 | 14.6 ct | 1.9 dB | 165 % | 5.6 / 15.5 / 13.8 / 2.2 dB |
| Bell, AFTER (`partials` from 2 s windows) | 16 of 16 | 0.10 ct | 0.01 dB | 0.1 % | 1.3 / 2.8 / 2.0 / 0.4 dB |
| Bell, AFTER2 (`partials` from 1 s windows) | 16 of 16 (15 partials) | 0.82 ct | 0.95 dB | 0.1 % | 1.9 / 3.7 / 3.7 / 3.9 dB |

**The glass as read** from the ORIGINAL, and from the AFTER render (identical): partials at 523.25, 1213.94, 2223.81, 3469.15 and 4908.09 Hz (ratios `1 2.32 4.25 6.63 9.38`), levels `0 -4 -9 -14 -20`, T60s 6.000, 3.500, 2.000, 1.200 and 0.800 s (`6s 3.5s 2s 1.2s 800ms`). The BEFORE reads as ratios `1 2.3333 4.3333 6.6667` with T60s of 6.7 and 4.7 to 4.8 s: one envelope and a morph cannot give each partial its own decay (the morph keeps the power, so the fundamental's share rises as the others fall).

**The bell as read** from the ORIGINAL with 2 s windows, and from the AFTER render: all 16 modes within 0.1 ct (ratios `1 1.0019 1.7938 1.8011 2.5204 2.5226 2.9909 2.9942 3.7857 3.8064 4.5691 4.5757 5.0299 5.0458 5.9098 6.0764`), levels within 0.01 dB (`0 -3 -3 -6 -6 -9 -9 -12 -12 -15 -15 -18 -18 -21 -24 -21`), T60s within 0.1 % (4.5 s for the fundamental down to 0.741 s). With 1 s windows the doublet 2.5 Hz apart reads as one partial at ratio 1.0002 (its level the pair's sum, its T60 4.18 s instead of 4.5: the beat between the windows), the others as before; that bank does not beat at 2.5 Hz, and its band error grows to 3.9 dB at 2 s where the 2 s reading's is 0.4 dB. The rest of the AFTER's band error (1.3 to 2.8 dB) is the start phases (the bank starts every partial at phase 0, the ORIGINAL at random ones, so each doublet beats with another phase) and the strike, which no bank plays.

What the bank does not do: the strike (a `noise` layer with a short envelope would), beating whose rate drifts, partials above the 16th, and a reading of doublets closer than its window resolves. **Nobody has listened.** The kit's README gives the `enth audition` calls, matched in level: `enth audition sounds/glass.wav patches/glass-before.patch.json patches/glass-after.patch.json --perf note=C5,hold=4.5s,dur=5s --signals reference,synth,synth --out clips/glass` (ORIGINAL, BEFORE, AFTER) and the same for the bell at E6 with `bell-after2` as a fourth (ORIGINAL, BEFORE, AFTER, AFTER2), each with `--labels`.

## Tests and goldens

- `enth-engine`: `tests/partials.rs` (the measurements above; host-block independence and the three phase modes; a fast decay ending in true silence), the module's unit tests (the default bank a held saw at unit power; `stretch`, `decay_tilt` and `detune`; off partials and an empty bank silent; the fixed summing order) and `benches/partials.rs` (the cost above).
- `enth-patch`: `partial_lists` (a group names a `partials` module only; the defaults read as a held saw; lists read back to the same values; bad lists say what is wrong) and the catalogue's tests (57 parameters, per voice).
- `enth-analysis`: `snapshot::bank` (a glass read back with its ratios, onset levels and T60s; held and gone partials; more than 16 peaks).
- `enth-cli`: `tests/partials.rs` (the lists through `apply` and `get`, a partial by address, errors; a rendered glass read back with `enth spectrum --partials` at C4 and G5 to the same lists; the JSON shape) and `tests/reserved_kinds.rs` (hidden and not listed).
- Goldens: `partials-glass` (the glass at C5 and A3 with its decays), `partials-stretch` (the global controls on the default bank, and C8, whose upper partials fade before Nyquist), `partials-glide` (an LFO on `fine` and a legato glide in mono). Every older golden renders the same bits.

## Parameters

The table, generated from `crates/enth-patch/src/catalogue/partials.rs` by `cargo test -p enth-patch --test catalogue -- --ignored --nocapture print_reserved_markdown`:

### `partials` — Partial bank (generators, ids `partials1`, `partials2`…; 57 parameters)

| Key | Unit | Range | Scale | Default | Flags | Tier | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `semi` | semitones | -48st … +48st | linear | 0st | mod, auto | basic | Transposition in semitones from the played note; every partial moves with it. |
| `fine` | cents | -100ct … +100ct | linear | 0ct | mod, auto | basic | Fine tuning in cents; against another oscillator a few cents make it beat. |
| `level` | percent | 0% … 100% | linear | 100% | mod, auto | basic | Output level into the voice, as a linear percentage. |
| `stretch` | cents | -100ct … +100ct | linear | 0ct | auto | intermediate | Spreads the partials apart (positive) or squeezes them together (negative) by this many cents per octave above the note, as a stiff string or a bar does. |
| `decay_tilt` | percent | 0% … 200% | linear | 0% | auto | intermediate | Makes the upper partials die away sooner: at 100 % a partial twice as high rings half as long (every partial falls over the same number of cycles). |
| `detune` | cents | 0ct … +50ct | linear | 0ct | auto | intermediate | Moves each partial by its own fixed random amount within this many cents, drawn from seed: a little makes the bank shimmer and beat against itself. |
| `phase_mode` | none | `free`, `reset`, `seeded` | enum | free | auto | advanced | How each note's start phases are chosen: free (random per render seed), reset (every partial at the phase knob, the same every note) or seeded (from seed). |
| `phase` | degrees | 0deg … 360deg | linear | 0deg | auto, periodic | advanced | Every partial's start phase in reset mode (0: sine phase, so a note starts from silence). |
| `seed` | none | 0 … 65535 | int | 0 |  | advanced | The random seed of detune and of the seeded phase mode; part of the patch, unlike the render seed. |
| `r1` | none | 0.25 … 32 | log | 1 | auto | advanced | Partial 1's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode). |
| `r2` | none | 0.25 … 32 | log | 2 | auto | advanced | Partial 2's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode). |
| `r3` | none | 0.25 … 32 | log | 3 | auto | advanced | Partial 3's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode). |
| `r4` | none | 0.25 … 32 | log | 4 | auto | advanced | Partial 4's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode). |
| `r5` | none | 0.25 … 32 | log | 5 | auto | advanced | Partial 5's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode). |
| `r6` | none | 0.25 … 32 | log | 6 | auto | advanced | Partial 6's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode). |
| `r7` | none | 0.25 … 32 | log | 7 | auto | advanced | Partial 7's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode). |
| `r8` | none | 0.25 … 32 | log | 8 | auto | advanced | Partial 8's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode). |
| `r9` | none | 0.25 … 32 | log | 9 | auto | advanced | Partial 9's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode). |
| `r10` | none | 0.25 … 32 | log | 10 | auto | advanced | Partial 10's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode). |
| `r11` | none | 0.25 … 32 | log | 11 | auto | advanced | Partial 11's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode). |
| `r12` | none | 0.25 … 32 | log | 12 | auto | advanced | Partial 12's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode). |
| `r13` | none | 0.25 … 32 | log | 13 | auto | advanced | Partial 13's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode). |
| `r14` | none | 0.25 … 32 | log | 14 | auto | advanced | Partial 14's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode). |
| `r15` | none | 0.25 … 32 | log | 15 | auto | advanced | Partial 15's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode). |
| `r16` | none | 0.25 … 32 | log | 16 | auto | advanced | Partial 16's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode). |
| `l1` | db | -60dB … 0dB | linear | 0dB | auto | advanced | Partial 1's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels. |
| `l2` | db | -60dB … 0dB | linear | -6dB | auto | advanced | Partial 2's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels. |
| `l3` | db | -60dB … 0dB | linear | -9.5dB | auto | advanced | Partial 3's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels. |
| `l4` | db | -60dB … 0dB | linear | -12dB | auto | advanced | Partial 4's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels. |
| `l5` | db | -60dB … 0dB | linear | -14dB | auto | advanced | Partial 5's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels. |
| `l6` | db | -60dB … 0dB | linear | -15.6dB | auto | advanced | Partial 6's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels. |
| `l7` | db | -60dB … 0dB | linear | -16.9dB | auto | advanced | Partial 7's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels. |
| `l8` | db | -60dB … 0dB | linear | -18.1dB | auto | advanced | Partial 8's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels. |
| `l9` | db | -60dB … 0dB | linear | -19.1dB | auto | advanced | Partial 9's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels. |
| `l10` | db | -60dB … 0dB | linear | -20dB | auto | advanced | Partial 10's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels. |
| `l11` | db | -60dB … 0dB | linear | -20.8dB | auto | advanced | Partial 11's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels. |
| `l12` | db | -60dB … 0dB | linear | -21.6dB | auto | advanced | Partial 12's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels. |
| `l13` | db | -60dB … 0dB | linear | -22.3dB | auto | advanced | Partial 13's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels. |
| `l14` | db | -60dB … 0dB | linear | -22.9dB | auto | advanced | Partial 14's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels. |
| `l15` | db | -60dB … 0dB | linear | -23.5dB | auto | advanced | Partial 15's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels. |
| `l16` | db | -60dB … 0dB | linear | -24.1dB | auto | advanced | Partial 16's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels. |
| `d1` | ms | 10ms … 60s | log | 60s | auto | advanced | How long partial 1 takes to fall by 60 dB after the note starts; 60 s (the top) holds it. |
| `d2` | ms | 10ms … 60s | log | 60s | auto | advanced | How long partial 2 takes to fall by 60 dB after the note starts; 60 s (the top) holds it. |
| `d3` | ms | 10ms … 60s | log | 60s | auto | advanced | How long partial 3 takes to fall by 60 dB after the note starts; 60 s (the top) holds it. |
| `d4` | ms | 10ms … 60s | log | 60s | auto | advanced | How long partial 4 takes to fall by 60 dB after the note starts; 60 s (the top) holds it. |
| `d5` | ms | 10ms … 60s | log | 60s | auto | advanced | How long partial 5 takes to fall by 60 dB after the note starts; 60 s (the top) holds it. |
| `d6` | ms | 10ms … 60s | log | 60s | auto | advanced | How long partial 6 takes to fall by 60 dB after the note starts; 60 s (the top) holds it. |
| `d7` | ms | 10ms … 60s | log | 60s | auto | advanced | How long partial 7 takes to fall by 60 dB after the note starts; 60 s (the top) holds it. |
| `d8` | ms | 10ms … 60s | log | 60s | auto | advanced | How long partial 8 takes to fall by 60 dB after the note starts; 60 s (the top) holds it. |
| `d9` | ms | 10ms … 60s | log | 60s | auto | advanced | How long partial 9 takes to fall by 60 dB after the note starts; 60 s (the top) holds it. |
| `d10` | ms | 10ms … 60s | log | 60s | auto | advanced | How long partial 10 takes to fall by 60 dB after the note starts; 60 s (the top) holds it. |
| `d11` | ms | 10ms … 60s | log | 60s | auto | advanced | How long partial 11 takes to fall by 60 dB after the note starts; 60 s (the top) holds it. |
| `d12` | ms | 10ms … 60s | log | 60s | auto | advanced | How long partial 12 takes to fall by 60 dB after the note starts; 60 s (the top) holds it. |
| `d13` | ms | 10ms … 60s | log | 60s | auto | advanced | How long partial 13 takes to fall by 60 dB after the note starts; 60 s (the top) holds it. |
| `d14` | ms | 10ms … 60s | log | 60s | auto | advanced | How long partial 14 takes to fall by 60 dB after the note starts; 60 s (the top) holds it. |
| `d15` | ms | 10ms … 60s | log | 60s | auto | advanced | How long partial 15 takes to fall by 60 dB after the note starts; 60 s (the top) holds it. |
| `d16` | ms | 10ms … 60s | log | 60s | auto | advanced | How long partial 16 takes to fall by 60 dB after the note starts; 60 s (the top) holds it. |
