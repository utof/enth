# PADsynth pad (`pad`; `enth-dsp::pad`, `enth-engine::modules::pad`)

- **Status: implemented and hidden (lane PAD, 2026-12-15).** Nobody has listened to it yet: every claim below is a measurement.
- Kind `pad`, discriminant 27 (appended after lane RES's `modal`, 26), section `generators`, id prefix `pad` (pad1, pad2…), rate voice, 62 parameters. **Hidden**: patches, the engine and every CLI command accept it by key and address, and `enth modules`, the near-miss suggestions, the generator, the answer code and the editor's Add menu leave it out until a listing lane gives it an answer-code row, a lesson and a guide page.
- **The editor** (lane UIB): its card draws A's and B's 24 levels as bars to paint with the pointer, the morphed result beside them, and the morph, width, width scale, spread and macros as knobs; a stroke's levels reach the session at its release, one table build and one undo step (docs/editor.md, "Card bodies").
- **What it is.** A PADsynth generator. Each harmonic of a profile is spread into a narrow band of frequencies with random phases and baked into one long, perfectly looping table, so one voice per note sounds like many slightly detuned voices (a choir, a string section, a slow shimmering pad) for the cost of a table read. Two profiles, A and B, with one level-flat `morph`; the profiles are `spectrum`'s 48 levels and three macros, at the same indices, so `spectrum`'s lists and `enth spectrum --into` fill them.
- **Sources and provenance.** The algorithm is Nasca Octavian Paul's PADsynth, written here from its public-domain description: the Wikibooks pages "ZynAddSubFX/PADsynth/Algorithm" and its reference implementation page, which the author released into the public domain ("PadSynth algorithm by Nasca Octavian PAUL"). The formulas used are the ones in the lane's research note (`_local/research/2026-12-14-18-additive-spectral-and-wavetable.md`, section 4; local, not in the repo). No code of ZynAddSubFX, padthv1, Vital or Surge (all GPL) was read. The FFT is a textbook radix-2 Cooley–Tukey (1965) written here; the 6-point Lagrange interpolator is the textbook polynomial. Nothing is ported, so `THIRD_PARTY_NOTICES` is unchanged.
- **In the editor** (lane UIC): a sound file dropped on profile A's or B's bars sets its 24 levels as `enth spectrum FILE --into pad1.a` (or `.b`) does, one undo step and one table build ([editor.md](../editor.md#sound-files-lane-uic)).

## From the CLI

```sh
enth new --template init --out choir.patch.json
enth apply choir.patch.json --ops '[
  {"remove": "osc1"},
  {"add": "pad", "id": "pad1", "params": {"width": "30ct", "spread": "80%"}},
  {"set": "pad1.a", "to": "0 -6 0 off -12"},
  {"set": "pad1.b", "to": "0 -6 off 0 -12"},
  {"add": "lfo", "id": "lfo1", "params": {"rate": "0.2Hz"}},
  {"route": "lfo1 -> pad1.morph", "depth": "50%"}
]'
enth apply choir.patch.json --set 'pad1.a=0 -3 -6.5' --set pad1.width_scale=0.5   # --set: spaces inside a list
enth get choir.patch.json pad1.a pad1.b pad1.width                                 # "0 -3 -6.5", ...
enth explain pad1 --patch choir.patch.json                                         # the profiles in words
enth render choir.patch.json --note C3 --hold 4s --dur 5s --out choir.wav
enth audition choir.patch.json --note C3 --hold 4s --dur 5s --side --out clips/     # --side: the width
enth spectrum voice.wav@1.2 --into pad1.a                                          # a sound's harmonics into A
```

- **Profiles as lists.** `pad1.a` and `pad1.b` stand for `a1` … `a24` and `b1` … `b24` exactly as `spectrum1.a` does ([spectrum.md](spectrum.md), [agent-cli.md](../agent-cli.md#files)): levels in dB from harmonic 1, `off` for −60 dB, the harmonics after the list off. Each level is also its own parameter (`pad1.b4`).
- **From a sound:** `enth spectrum FILE@START --into pad1.a` prints the list and the op (`{"set": "pad1.a", "to": "…"}`); its hint adds a `pad` (not a `spectrum`) when the id reads as one.
- **Routes** reach `morph`, `spread`, `semi`, `fine` and `level` (the modulatable ones). A route out of a `pad` carries its left channel before `level` (what a plan without the stereo path renders).

## What it plays

1. **The profiles.** A and B, 24 harmonic levels each, after the macros (`tilt`, `odd_even`, `formant`/`formant_gain`, `spectrum`'s code: `Description::amplitudes`), each scaled to unit power. Defaults: a saw's spectrum (A) and a square's (B), `spectrum`'s.
2. **The bands.** Harmonic `k` becomes a Gaussian band `exp(−x²)`, `x = (f − k·f0)/(b_k/2)`, of width `b_k = (2^(width/1200) − 1)·f0·k^width_scale` between its `1/e` points: `width` is the band in cents at the fundamental (0–200, default 25), `width_scale` how it grows with `k` (1, the default: the same cents for every harmonic; 0: the same hertz). The band is cut at `|x| > 3.4` (−100 dB).
3. **Random phases.** Every bin of the spectrum gets a phase from a hash of `seed`, the zone's bin layout and the bin number: the same bin has the same phase in A, B and the half-way table, and in every edit that keeps the layout.
4. **One inverse FFT** of the positive-frequency spectrum (2^18 points, complex `f64`) gives the analytic signal: the table `L` (real part) and its quadrature `H` (imaginary part: every component a quarter turn later), stored side by side as `f32`. A whole number of fundamental periods fits the table, so it loops without a seam.
5. **Zones** (the band limit, as `wt`'s mip levels): zone `z` holds harmonics up to `h >> z` (`h` the highest that sounds; at most 5 zones: 24, 12, 6, 3, 1). A note plays the richest zone whose top band edge stays under `min(alias_limit · fs, 28 kHz)` (`wavetable::alias_limit`), moving back to a richer zone only a semitone below its limit; a change cross-fades over one 32-sample segment at equal power.
6. **The read.** A fixed-point position (32 fraction bits, the increment ramped per sample in integers: no drift, glide and bends per sample), a 6-point Lagrange interpolation, the frequency clamped to 0.45 of the sample rate.
7. **Morph.** `p·A + q·B + s·M` (below), the weights per sample.
8. **Stereo.** The right channel is `cos θ·L + sin θ·H`, `θ = spread · 90°`: the channels' correlation is `cos θ`, every component keeps its level in both, and the mono sum `L + R` never combs (a delay or a second read position would). An enabled `pad` makes the plan's voice path stereo (`stereo::patch_needs_stereo`), like a unison `wt`; at `spread` 0 the channels are equal bit for bit.
9. **The start.** Each note reads from a position chosen by `phase_mode`: `free` (the default: random per note from the render seed, so the notes of a chord are unrelated noise), `reset` (`start`, a share of the loop) or `seeded` (`seed`, the module key and the note index).
10. `semi`, `fine`, `level` are `spectrum`'s.

**Deviations from the reference description,** both so a level means the same as in `spectrum`: (1) each band is scaled to unit **power** (its bins' squares sum to the harmonic's power), where the reference keeps its area, which makes wider bands quieter by `1/√width`; (2) where bands overlap their powers add (`√Σ (a_k g_k)²` per bin), where the reference adds amplitudes. So the level of a tone does not depend on `width`, `width_scale` or the neighbours (tested at widths 0, 50 and 200 cents).

## Morph: three tables, not two

A and B share their phases, so a per-bin blend is exact. Two tables and a linear blend `(1 − m)·A + m·B` would dip a harmonic that is only in A or only in B by 3 dB at `m` = ½ (the whole choir case below: −1.06 dB). The equal-power law `spectrum` uses, `√((1 − m)·α² + m·β²)` per bin, is not linear in the tables, so a third table helps: `M = √((α² + β²)/2)` per bin, the law's own value at `m` = ½. With

`s = (√(1 − m) + √m − 1)/(√2 − 1)`, `p = √(1 − m) − s/√2`, `q = √m − s/√2`,

`p·A + q·B + s·M` is exactly the equal-power law at `m` = 0, ½ and 1 for every bin, and at every `m` for every bin that is only in A, only in B, or equal in both. Between those the per-bin error is small and the tone's level stays within a tenth of a dB (below). A zone where A and B agree stores one table and reads it once; a zone where one profile is silent reads the other at `√(1 − m)` or `√m`; at `m` = 0, ½ and 1 only one table is read. (Alternatives tried in the lane's scratch: a geometric-mean third table, exact for the choir but −0.66 dB on random pairs; the midpoint wins everywhere.)

## What is structural, rebuilds and memory

| Parameter | Kind | Rebuilds the tables |
| --- | --- | --- |
| `a1` … `a24`, `b1` … `b24`, `tilt`, `odd_even`, `formant`, `formant_gain` | structural | the tables of the profile that changed and the half-way ones (an edit of B keeps A's) |
| `width`, `width_scale`, `seed` | structural | all of them |
| `morph`, `spread`, `semi`, `fine`, `level` | modulatable, smoothed | nothing |
| `phase_mode`, `start` | plain | nothing (the next note's start) |

- **Off the audio thread.** The tables are built when the plan compiles (`Pad::new`), on the thread that compiles it (the session's, the renderer's), never in `process`. A retired plan is dropped on the main thread with its tables.
- **Cached.** A per-thread list of weak handles keyed by everything a table depends on (bit patterns): a recompile with the same settings, a second module with them, or the unchanged half of an edit reuses the tables while some plan still holds them. No lock (core crates take none) and no `unsafe`.
- **Build time** (release, this laptop; `cargo run --release` in the lane's scratch `timing/`):

| What | Tables | Memory | Time |
| --- | --- | --- | --- |
| One 2^18-point complex inverse FFT (twiddles 4 ms, once per process) | | | 5.3–5.8 ms median |
| A = B (the saw at 25 cents): 5 zones, one table each | 5 | 10 MB | 33.7 ms |
| A ≠ B (saw → square): 5 zones × A, B, half-way | 15 | 30 MB | 83.9 ms (5.6 ms per table) |
| An edit of B, A's tables found in the cache | 10 rebuilt | | 61.7 ms |
| The same settings again | 0 | | 0.004 ms |
| An edit of `width` (everything rebuilt) | 15 | | 89.3 ms |

- **Live editing.** A level drag recompiles the plan at each step, 30 to 90 ms each on this laptop: the sound keeps playing the old plan meanwhile and swaps at the next segment, so an edit is heard up to about 0.1 s late, never as a dropout. A swap that keeps the seed and the zone layout plays the new tables from the same read position (no crossfade, no jump: tested); a new seed or layout is a new noise, so the swap crossfades (`VoiceProcessorImpl::texture`, beside `wt`'s copy count in `plan::copies_changed`).
- **Memory: chosen by the values, within a bound.** A table is 2 MB (2^18 samples × `L` and `H` × 4 bytes, plus 5 guard samples). A module holds 5 tables when A = B and at most 15 (5 zones × 3): **≤ 30 MB per `pad`, ≤ 120 MB per patch** (at most 4 generators). During a plan swap the old plan's tables live until it is dropped, and the cache shares every table the two have in common. This departs from `module.rs`'s rule that `new` sizes its memory from the `PrepareCfg` alone: the values choose how many tables (5 to 15), within the fixed bound. Flagged to the coordinator (below).
- **Determinism.** Every step is `f64` and the pinned `libm` (`cos`, `sin`, `exp`, `exp2`, `pow`) in a fixed order, no FMA (Rust never contracts `a * b + c`), the FFT's twiddles computed by `libm` and its butterflies in a fixed order; the tables are rounded to `f32` once. So a bank has the same bits on every target; a test pins the default bank's fingerprint (`0x37f959c5328394e6`). The goldens below run under wasm32 too (the gate's `golden --wasm`); AArch64 was not run here.

## Measurements

`cargo test -p enth-dsp --lib --release pad:: -- --nocapture` and `cargo test -p enth-engine --test pad -- --nocapture` print them; the bounds are the tests' asserts.

| What | Measured | Bound |
| --- | --- | --- |
| Zones for the saw at 25 cents: fundamental bins `F` | 1024, 2048, 4096, 8192, 16384 | powers of two, 10–20 samples per cycle of the top band edge |
| Highest note of each zone at 48 kHz / loop length there | 1138, 2277, 4554, 9108, 27324 Hz / 0.90 s (0.60 s for the one-harmonic zone) | |
| Each harmonic's power, widths 0 to 200 cents, against `a_k²` | within 0.01 % | 0.01 % |
| A saw's RMS (24 overlapping bands) at widths 0, 50, 200 cents | 0.5000 | ±2e-5 |
| A band's shape: power at ¼, ½, 1, 1.5 half-widths against `e^(−2x²)` | within 0.1 % | 0.1 % |
| Aliasing (report 02's measure: everything 20 Hz–20 kHz off the harmonics, ±8 bins; keys 24–108, width 0): saw / flat profile | −93.2 / −88.7 dB (worst at 4186 Hz) | −90 / −80 dB |
| The same, 25 cents at `width_scale` 0 (the guard widened by the band's reach) | −97.5 dB | −80 dB |
| Morph level over the whole loop, 21 steps: choir / saw → square / two random pairs | 0.000 / −0.088 / +0.027 / +0.027 dB | ±0.15 dB |
| A linear two-table blend half way, choir | −1.06 dB | (reference) |
| Morph through the voice (width 0, 220 Hz, a 2-s morph): level / largest step against the held tone's | within +0.009 dB / 0.079 vs 0.060 | ±0.15 dB / 1.5× |
| Stereo: correlation at spread 25 / 50 / 100 % (cos θ: 0.924 / 0.707 / 0) | 0.924 / 0.707 / −0.000; R/L level 0.00 dB | ±0.05 |
| `L` against `H`: correlation over the loop / level | < 1e-5 / equal | |
| A glide 200 Hz → 6 kHz (zones 0, 1, 2, 3): a zone change's largest step against its neighbours' | 0.98 | < 1.3 |
| A vibrato of ±30 ct on a zone limit | one zone change, no flicker | ≤ 1 |

Through the engine (`enth-engine/tests/pad.rs`; a sine profile at width 0 where a pitch is read from zero crossings):

| What | Measured | Bound |
| --- | --- | --- |
| A bend of +2 semitones mid-note: the pitch after it | −0.0001 ct off | ±0.05 ct |
| A legato glide A3 → A4 over 100 ms (through the zones): the pitch after it / the largest sample step during it against the steady A4's | 440.0000 Hz / 0.02879 against 0.02879 | ±0.05 ct / ≤ 1.01× |
| A three-note chord at spread 0 / 50 / 100 %: the channels' correlation | equal bits / within 0.05 of 0.707 / −0.001 | ±0.05 |
| The left channel against the mono plan's render (spread 80 %, voice pan −30 %) | equal bits | equal |
| An edit of a level and `width` mid-note: the largest step at the swap against the tone's own | 0.2994 against 0.2842 (no crossfade) | < 1.5× |
| A new `seed` mid-note / an equal plan | one crossfade / no bit changed | |

## Cost

Callgrind instruction counts (gungraun), 1 s at 48 kHz in 512-frame blocks, x86_64 Linux, lane PAD's branch at `2d55ee2d`.

- **The catalogue's case** (`benches/cost.rs`, 16 voices, the default `pad`): 172,512,545 instructions, **2,808.8 per frame of its own, 175.6 per voice-sample** ([cost.md](cost.md)), the stereo voice path it turns on included. The budget is that plus 10 %.
- **Against the unison it replaces** (`benches/pad.rs`): a 4-note chord (C2, F2, A#2, D#3) held for the second; a case's own cost is its count minus the skeleton's (the same patch without a generator: 3,461,200), per note and sample:

| Case | Voices per note | Instructions (1 s) | Own cost per note-sample |
| --- | --- | --- | --- |
| `pad_4v`: the default `pad` (one table read, `L` and `H`) | 1 | 36,746,607 | **173.4** |
| `pad_mono_4v`: spread 0 | 1 | 35,204,607 | 165.3 |
| `pad_morph_4v`: morph 30 % (A, B and the half-way table read) | 1 | 47,690,607 | 230.4 |
| `pad_lfo_4v`: the same with a voice LFO on `morph` (the weights per sample) | 1 | 49,977,648 | 242.3 |
| `spectrum_4v`: one `spectrum` ("before 1") | 1 | 22,052,059 | 96.8 |
| `spectrum_x4_4v`: four detuned `spectrum` copies ("before 2") | 4 | 78,859,746 | **392.7** |
| `wt_4v`: one `wt` | 1 | 22,474,888 | 99.0 |
| `wt_unison7_4v`: `wt` with 7 unison copies, spread 100 % ("before 2") | 7 | 61,940,096 | **304.6** |

So a `pad` note costs about 1.8 `spectrum` notes, and less than half of four `spectrum` copies or 57 % of a 7-copy unison `wt`; a 4-note `pad` chord is about 690 instructions per frame, 6 % of G1's cap (12,000). The read is most of it: a 6-point Lagrange interpolation of `L` and `H` (interleaved, so `H` adds about 8 instructions per sample), times the tables the morph needs. The table build is not counted here: it happens when the plan compiles (above).

## The comparison kit (`content/pad/`)

[`content/pad/`](../../content/pad/README.md) puts a **choir** (C3 G3 C4 E4, an "ah" profile morphing to an "oo") and a **string pad** (D3 A3 D4 F#4, a saw tilted −2 dB per octave) in four versions each: `before1` one `spectrum` per note (no unison), `before2-x4` four detuned `spectrum` copies per note, `before2-wt7` a `wt` with 7 unison copies spread in stereo, and `after` one `pad`. Its README has the `enth audition` commands (with `--side` for the width) and `measure.py`'s table; in short, on a held note:

| | `before1` | `before2-x4` (4 voices) | `before2-wt7` (7 voices) | `after` (1 voice) |
| --- | --- | --- | --- | --- |
| Spread around each harmonic (choir / strings) | 0.4 / 0.4 ct (the window) | 11.2 / 9.0 ct | 20.0 / 13.3 ct | 10.0 / 3.7 ct (width/4: 10 / 3.5) |
| Beating rate, median over harmonics 1–8 (choir / strings) | none | 6.8 / 6.1 Hz | 7.0 / 5.2 Hz | 3.9 / 1.8 Hz |
| Envelope depth (std/mean) | 0 % | 36–37 % | 44 % | 48–49 % (a narrow noise band: 52 %) |
| Channels' correlation on the chord / mono sum's ripple over third octaves | 1 / 0 dB | 1 / 0 dB | 0.56–0.69 / 0.2–0.4 dB | `cos θ`: 0.309 (spread 80 %), 0.000 (100 %) / 0.00 dB |
| Choir morph A → B: level deviation (16-seed average) / B against A | 0.02 / −0.00 dB | 1.31 / +0.57 dB | (no morph) | 0.92 / +0.49 dB, the still renders' own 0.71 dB; at width 0: 0.11 / −0.01 dB |

**Nobody has listened to the kit.** What it shows is that `pad` spreads each harmonic as wide as asked with one voice, moves about as deeply as the unisons but two to three times slower and without their regular beat rates, is as wide as `spread` says with a mono sum free of combing, and keeps its level through the morph.

## Tests and goldens

- `enth-dsp/src/spectral/fft.rs`: the FFT against the O(N²) DFT both ways, a round trip at 2^14, a single bin.
- `enth-dsp/src/pad/tests.rs`: the layout, the quadrature pair, power per harmonic, the band's shape, shared phases and the half-way table, the cache (sharing, an edit of B keeping A, letting go), one table where the profiles agree, the morph weights and level, the voice's spread, glide and zones, the Lagrange read, the aliasing sweeps, the pinned fingerprint.
- `enth-engine/tests/pad.rs`: the stereo flag and correlation, the left channel equal to the mono plan's, bends and glide, the same bits for any host block, the start modes, the swap (instant for a profile edit, a crossfade for a new seed).
- `enth-cli/tests/pad.rs`: lists through `apply`/`get`, `render`, `audition --side`, `explain`, and `enth spectrum --into pad1.a`.
- Goldens: `pad-choir` (two modules on a three-note chord: the half-way table alone at morph 50 %, all three tables at morph 30 % with `width_scale` 0.5, `seed`, reset starts, spread 70 % and 0), `pad-glide` (a legato glide A2 → A6 through every zone with an MSEG on `morph`, `width_scale` 1.5, seeded starts, spread 100 %), `pad-strings` (one profile, A = B, on a four-note chord with the macros, an LFO on `morph` that changes nothing, and a release tail). Every earlier golden, built-in table and patch renders the same bits (`tests/golden/tests/stereo_path.rs` counts the pad cases among the stereo ones).

## Next

- Listen to the kit (nobody has).
- If a listener wants more motion than the loop gives, a slow per-voice drift of the read rate (a few cents) is one multiply; not built.
- Per-harmonic widths (a list), a band profile other than the Gaussian, and stereo from two seeds are each one more parameter; the answer code leaves one free (62 of 63).

## Parameters

### `pad` — PADsynth pad (generators, ids `pad1`, `pad2`…; 62 parameters)

| Key | Unit | Range | Scale | Default | Flags | Tier | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `morph` | percent | 0% … 100% | linear | 0% | mod, auto | basic | Where between the two profiles to play: 0 % is A, 100 % is B; every harmonic fades between its two levels at a steady loudness. |
| `semi` | semitones | -48st … +48st | linear | 0st | mod, auto | basic | Transposition in semitones from the played note. |
| `fine` | cents | -100ct … +100ct | linear | 0ct | mod, auto | basic | Fine tuning in cents. |
| `level` | percent | 0% … 100% | linear | 100% | mod, auto | basic | Output level into the voice, as a linear percentage. |
| `tilt` | db | -12dB … 12dB | linear | 0dB | structural | intermediate | Tilts both profiles by this many dB per octave above the fundamental: negative is darker, positive brighter. |
| `odd_even` | percent | -100% … 100% | linear | 0% | structural | intermediate | Thins out one family of harmonics in both profiles: toward -100 % the even ones fade (hollow), toward +100 % the odd ones above the fundamental (an octave up). |
| `formant` | none | 1 … 24 | log | 6 | structural | intermediate | The harmonic the formant bump is centred on (it moves with the note); formant gain sets how strong it is. |
| `formant_gain` | db | -24dB … 24dB | linear | 0dB | structural | intermediate | Boosts (or cuts) the harmonics around formant by up to this many dB in both profiles, half an octave wide: a vocal or nasal resonance. |
| `width` | cents | 0ct … +200ct | power 2 | +25ct | structural | basic | How far each harmonic spreads, in cents at the fundamental: a few cents is a slow, gentle shimmer, 20 to 50 a choir or a string section, more a breathy, noisy wash. 0 is one plain tone. |
| `phase_mode` | none | `free`, `reset`, `seeded` | enum | free | auto | advanced | Where in the loop each note starts: free (random per note, from the render seed), reset (the start knob, the same every note) or seeded (from seed, the same every render). |
| `start` | percent | 0% … 100% | linear | 0% | auto, periodic | advanced | Where in the loop a note starts in reset mode, as a share of the loop. |
| `seed` | none | 0 … 65535 | int | 0 | structural | advanced | The random seed of the table's phases (another seed is another ensemble with the same spectrum) and of each note's start in seeded mode. |
| `a1` | db | -60dB … 0dB | linear | 0dB | structural | advanced | Profile A's fundamental, in dB; -60 dB is off. Levels are relative: each profile is played at the same loudness. |
| `a2` | db | -60dB … 0dB | linear | -6dB | structural | advanced | Profile A's harmonic 2 (2× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a3` | db | -60dB … 0dB | linear | -9.5dB | structural | advanced | Profile A's harmonic 3 (3× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a4` | db | -60dB … 0dB | linear | -12dB | structural | advanced | Profile A's harmonic 4 (4× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a5` | db | -60dB … 0dB | linear | -14dB | structural | advanced | Profile A's harmonic 5 (5× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a6` | db | -60dB … 0dB | linear | -15.6dB | structural | advanced | Profile A's harmonic 6 (6× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a7` | db | -60dB … 0dB | linear | -16.9dB | structural | advanced | Profile A's harmonic 7 (7× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a8` | db | -60dB … 0dB | linear | -18.1dB | structural | advanced | Profile A's harmonic 8 (8× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a9` | db | -60dB … 0dB | linear | -19.1dB | structural | advanced | Profile A's harmonic 9 (9× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a10` | db | -60dB … 0dB | linear | -20dB | structural | advanced | Profile A's harmonic 10 (10× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a11` | db | -60dB … 0dB | linear | -20.8dB | structural | advanced | Profile A's harmonic 11 (11× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a12` | db | -60dB … 0dB | linear | -21.6dB | structural | advanced | Profile A's harmonic 12 (12× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a13` | db | -60dB … 0dB | linear | -22.3dB | structural | advanced | Profile A's harmonic 13 (13× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a14` | db | -60dB … 0dB | linear | -22.9dB | structural | advanced | Profile A's harmonic 14 (14× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a15` | db | -60dB … 0dB | linear | -23.5dB | structural | advanced | Profile A's harmonic 15 (15× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a16` | db | -60dB … 0dB | linear | -24.1dB | structural | advanced | Profile A's harmonic 16 (16× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a17` | db | -60dB … 0dB | linear | -24.6dB | structural | advanced | Profile A's harmonic 17 (17× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a18` | db | -60dB … 0dB | linear | -25.1dB | structural | advanced | Profile A's harmonic 18 (18× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a19` | db | -60dB … 0dB | linear | -25.6dB | structural | advanced | Profile A's harmonic 19 (19× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a20` | db | -60dB … 0dB | linear | -26dB | structural | advanced | Profile A's harmonic 20 (20× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a21` | db | -60dB … 0dB | linear | -26.4dB | structural | advanced | Profile A's harmonic 21 (21× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a22` | db | -60dB … 0dB | linear | -26.8dB | structural | advanced | Profile A's harmonic 22 (22× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a23` | db | -60dB … 0dB | linear | -27.2dB | structural | advanced | Profile A's harmonic 23 (23× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a24` | db | -60dB … 0dB | linear | -27.6dB | structural | advanced | Profile A's harmonic 24 (24× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b1` | db | -60dB … 0dB | linear | 0dB | structural | advanced | Profile B's fundamental, in dB; -60 dB is off. Levels are relative: each profile is played at the same loudness. |
| `b2` | db | -60dB … 0dB | linear | -60dB | structural | advanced | Profile B's harmonic 2 (2× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b3` | db | -60dB … 0dB | linear | -9.5dB | structural | advanced | Profile B's harmonic 3 (3× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b4` | db | -60dB … 0dB | linear | -60dB | structural | advanced | Profile B's harmonic 4 (4× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b5` | db | -60dB … 0dB | linear | -14dB | structural | advanced | Profile B's harmonic 5 (5× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b6` | db | -60dB … 0dB | linear | -60dB | structural | advanced | Profile B's harmonic 6 (6× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b7` | db | -60dB … 0dB | linear | -16.9dB | structural | advanced | Profile B's harmonic 7 (7× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b8` | db | -60dB … 0dB | linear | -60dB | structural | advanced | Profile B's harmonic 8 (8× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b9` | db | -60dB … 0dB | linear | -19.1dB | structural | advanced | Profile B's harmonic 9 (9× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b10` | db | -60dB … 0dB | linear | -60dB | structural | advanced | Profile B's harmonic 10 (10× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b11` | db | -60dB … 0dB | linear | -20.8dB | structural | advanced | Profile B's harmonic 11 (11× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b12` | db | -60dB … 0dB | linear | -60dB | structural | advanced | Profile B's harmonic 12 (12× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b13` | db | -60dB … 0dB | linear | -22.3dB | structural | advanced | Profile B's harmonic 13 (13× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b14` | db | -60dB … 0dB | linear | -60dB | structural | advanced | Profile B's harmonic 14 (14× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b15` | db | -60dB … 0dB | linear | -23.5dB | structural | advanced | Profile B's harmonic 15 (15× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b16` | db | -60dB … 0dB | linear | -60dB | structural | advanced | Profile B's harmonic 16 (16× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b17` | db | -60dB … 0dB | linear | -24.6dB | structural | advanced | Profile B's harmonic 17 (17× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b18` | db | -60dB … 0dB | linear | -60dB | structural | advanced | Profile B's harmonic 18 (18× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b19` | db | -60dB … 0dB | linear | -25.6dB | structural | advanced | Profile B's harmonic 19 (19× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b20` | db | -60dB … 0dB | linear | -60dB | structural | advanced | Profile B's harmonic 20 (20× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b21` | db | -60dB … 0dB | linear | -26.4dB | structural | advanced | Profile B's harmonic 21 (21× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b22` | db | -60dB … 0dB | linear | -60dB | structural | advanced | Profile B's harmonic 22 (22× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b23` | db | -60dB … 0dB | linear | -27.2dB | structural | advanced | Profile B's harmonic 23 (23× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b24` | db | -60dB … 0dB | linear | -60dB | structural | advanced | Profile B's harmonic 24 (24× the note's frequency), in dB relative to the others; -60 dB is off. |
| `width_scale` | none | 0 … 2 | linear | 1 | structural | advanced | How the spread grows with the harmonic number: 1 gives every harmonic the same width in cents (an ensemble's natural spread), 0 the same width in hertz (the upper harmonics stay purer), 2 much wider upper harmonics (airy). |
| `spread` | percent | 0% … 100% | linear | 50% | mod, auto | basic | How different the left and right channels are: 0 % is mono, 100 % two unrelated ensembles; every harmonic keeps its level in both, and the mono sum never combs. |
