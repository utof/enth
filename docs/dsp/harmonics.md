# Harmonic morph (`harmonics`; `enth-engine::modules::harmonics`)

- **Status: implemented and hidden (lane MRF, 2026-12-20). Not yet built into a test run, rendered or measured:** the lane worked without running tests or renders, so its tests are written and listed in its VERIFY.md, and every number on this page is either arithmetic (said so) or another lane's measurement (cited). Nobody has listened to it.
- Kind `harmonics`, discriminant **32 on its branch, 33 when merged after lane V3F's kind** (the catalogue's rule: a discriminant is taken when a lane merges), section `generators`, id prefix `harmonics` (harmonics1, harmonics2…), rate voice, 55 parameters. **Hidden**: patches, the engine and every CLI command accept it by key and address, and `enth modules`, the near-miss suggestions, the generator, the answer code and the editor's Add menu leave it out until a listing lane gives it an answer-code row, a lesson and a guide page. The editor's "Experimental modules" switch offers it under Sources; its card has knobs and no picture.
- **What it is for** ([the backlog's](../agent-feedback-backlog.md) second High row: "morph between two editable harmonic spectra, with per-partial levels, small detuning and decay"): 12 harmonics per voice, each with a level in spectrum A, a level in spectrum B, a detune of up to ±50 cents and a decay, and one routable `morph` between A and B at a steady power. One route on `morph` (a macro, an MSEG, an envelope, an LFO, a host lane) is the whole "third harmonic falls as the fourth rises" gesture, as with `spectrum`; unlike `spectrum`, each harmonic can also be detuned, set to die away, and its levels automated.
- **What the other kinds already give** (the lane's design note): `spectrum` (lane SPC) morphs two harmonic spectra equal-power, but its levels are structural (a table rebuilt per change, not automatable) and a table holds whole harmonics with one envelope; `pad` (lane PAD) the same with a statistical spread instead of a detune; `partials` (lane SNP) detunes and decays each of 16 partials but has one set of levels and nothing to morph; two `partials` banks cross-faded by their `level`s hand a harmonic over on a linear law (−6 dB each at the crossing; lane SPC measured that law at −1.1 dB on the whole tone), start shared harmonics at unrelated phases in `free` mode, and cost two banks. This kind is `partials`' kernel with a second spectrum and `spectrum`'s law.
- Sources: none ported. The kernel is lane SNP's (`partials`: textbook complex rotators), the morph law lane SPC's (`spectrum`).

## From the CLI

```sh
enth new --template init --out choir.patch.json
enth apply choir.patch.json --ops '[
  {"remove": "osc1"},
  {"add": "harmonics", "id": "harmonics1", "params": {"phase_mode": "reset"}},
  {"set": "harmonics1.a", "to": "0 -6 0"},
  {"set": "harmonics1.b", "to": "0 -6 off 0"},
  {"set": "harmonics1.detunes", "to": "0 3 -4 5"},
  {"route": "macro1 -> harmonics1.morph", "depth": "100%"}
]'
enth apply choir.patch.json --set 'harmonics1.decays=hold 2s 1.5s 1s'    # --set: spaces inside a list
enth get choir.patch.json harmonics1.a harmonics1.b harmonics1.detunes harmonics1.decays
```

- **Four lists.** `harmonics1.a` and `harmonics1.b` stand for `a1` … `a12` and `b1` … `b12` (dB, `off` or `-inf` for −60), `harmonics1.detunes` for `t1` … `t12` (cents, ±50), `harmonics1.decays` for `d1` … `d12` (`800ms`, `3.5s`, a number in ms; `hold` or `inf` for none), harmonic 1 first, separated by spaces or commas (a string) or as a JSON array. The harmonics after a list take their rest value (level off, detune 0, decay hold), so a list says the whole spectrum. A list becomes 12 plain `set` ops; more than 12 entries or none is `bad_op`; an entry that is not a value is the parameter's own error with the entry's path (`to[2]`). `enth get` prints each list back with the trailing rest values left out (`off` when a spectrum is all off). Each value is also a parameter of its own (`harmonics1.t3`).
- **Routes** reach `morph`, `semi`, `fine` and `level` (the modulatable ones) from any voice source. The 48 per-harmonic values are plain automatable values (not structural, not modulatable): automation and value events change them, and the bank is recomputed at the next 32-sample segment with a gain ramp across it, no recompile and no table.
- **The judge** reads its pitch from `semi` and `fine` and its partial structure from the detuned ratios of the harmonics on in A or B (`agent-cli.md`'s table of pitch facts): a detune moves the partials, not the notes.

## What it plays

1. **Ratios.** Harmonic `k` sounds at `note · k · 2^(t_k/1200)`: a harmonic series, each harmonic moved by its own detune in both spectra.
2. **Levels.** dB, −60 … 0; −60 is off (amplitude exactly 0). Each spectrum is scaled to unit power on its own ($\sum_k A_k^2 = \sum_k B_k^2 = 1$), so the levels are relative and a spectrum of one harmonic plays as a full-scale sine. Defaults: A a saw's levels ($-20\log_{10}k$, rounded to 0.1 dB, `spectrum`'s), B a square's (the odd harmonics at the saw's levels, the even ones off).
3. **The morph.** At morph $m$ (0 … 1) harmonic $k$ plays
   $$\mathrm{amp}_k = \sqrt{(1 - m)\,A_k^2 + m\,B_k^2},$$
   so the power is $(1 - m) + m = 1$ at every position: the law of `spectrum`'s morph, evaluated exactly (one `f64` square root per harmonic) where `spectrum` interpolates 13 compiled frames. A harmonic handed from A to B crosses at $\sqrt{1/2}$, −3.01 dB each, and a harmonic at the same level in both stays put. When one spectrum is all off, the morph is a fade of the other (power $1 - m$ or $m$); both off is silence. The morph moves amplitudes only: every harmonic's phase runs on through it.
4. **Decays.** Each harmonic falls 60 dB in `d_k` from the note's start, whatever the morph (the decay multiplies the morphed amplitude); 60 s means hold. One multiply per harmonic per 32-sample segment, the gain ramped linearly across the segment. An envelope below −400 dB is flushed to 0.
5. **Pitch, the alias guard, phases, level and audio routes** are `partials`' ([partials.md](partials.md#what-it-plays)): the rotation per sample from the segment's mean pitch, recomputed when the pitch or the bank changes; a harmonic above 0.40 of the sample rate fades linearly to silence at 0.45; phases `free` (from the render seed), `seeded` (from `seed`), `reset` (every harmonic at `phase`); `semi`, `fine`, `level` as `osc`'s; a route out carries the output before `level`.

**Why these parameters.** Four values per harmonic (A, B, detune, decay); 16 harmonics would be 64 values, over the answer code's 63 per kind on their own. Twelve give 48, plus 7 others, 55: 8 left for a later knob (the design note's candidates: a per-harmonic morph curve, `stretch`, `decay_tilt`). Twelve harmonics reach 1.57 kHz at C3 and 4.7 kHz at G4: the choir gesture and the eight harmonics lane SNP's snapshot kit reads, short of a low voice's 2.5–3 kHz region, which a `spectrum` (24 harmonics) layer or a filtered `noise` covers. The detune and decay are shared by A and B: per-spectrum ones would need 72 values, and a morph that moved a harmonic's frequency would be a glide per harmonic, a different gesture. Inharmonic ratios (a glass, a bell) stay `partials`' and ensemble width `pad`'s.

## The kernel

- `partials`' ([partials.md](partials.md#the-kernel)) at 12 harmonics: complex rotators in fixed arrays, one Newton renormalisation per segment, the 12 outputs summed in one fixed order (`(y[j] + y[j+4]) + y[j+8]` per lane `j` of 4, then the lanes pairwise).
- **Bit-exact by construction:** no FMA, `sinf`/`cosf`/`exp`/`exp2` from the pinned `libm` (`enth_dsp::util::math`), the bank and the morph law in `f64` rounded to `f32` once; the same bits for any host block size (a test, not yet run).
- **Real-time safe:** no allocation after `new`, no locks. The bank (ratios, the two spectra's squared amplitudes, the falls) is recomputed only when one of its 48 inputs changes (bits compared); each voice recomputes its rotations only when its pitch or the bank changes and its 12 morphed amplitudes only when its morph value or the bank changes.

## Measurements

None yet. `cargo test -p enth-engine --test harmonics -- --nocapture` runs the tests below, whose bounds are their asserts; this table is to be filled from its output.

| What | Bound (the test's assert) |
| --- | --- |
| Each harmonic's frequency and level against the description at morph 0, 30 and 100 %, detuned (`the_harmonics_are_the_description`) | 0.01 ct / 0.02 dB |
| Each harmonic's T60, A and B, at morph 0 and 60 % (`every_harmonic_decays_on_its_own_whatever_the_morph`) | 0.5 % |
| The choir case on one straight MSEG ramp over 3 s at C3 and G4: the RMS over whole periods against the start / H3 and H4 at the crossing (`the_morph_keeps_the_level_while_harmonic_3_hands_over_to_4`) | within 0.1 dB / −3.01 ± 0.5 dB each |
| A fast morph (an MSEG ramp from 0 to 100 % in 20 ms): the largest sample-to-sample step against the held ends' (`a_fast_morph_does_not_click`) | at most 1.5 × |
| Host blocks 1, 37 and 4,096 against 512, with an LFO on `morph` / the three phase modes (`the_same_bits_for_any_host_block_and_phases_per_mode`) | the same bits / `reset` and `seeded` ignore the render seed, `free` follows it, `seed` moves `seeded` |
| The only harmonic set to a 10 ms decay: the output from 1 s on (`a_fast_decay_ends_in_true_silence`) | exactly 0.0, no subnormals |

### Cost

Not measured. `crates/enth-engine/benches/cost.rs` has two cases, `harmonics` (the defaults, still) and `harmonics_morph` (a voice LFO on `morph` from 50 %, depth 100 %), with provisional budgets until `cargo xtask cost` is run. The estimate, from `partials`' measured costs ([partials.md](partials.md#measurements): 81.2 instructions per voice-sample for 16 still partials, +45.6 with a moving pitch) scaled to 12 harmonics, plus the morph law: **about 62–66 per voice-sample still**, about 72–76 with the morph moving (12 `f64` square roots per voice per segment), about 34 more with the pitch moving. Against `spectrum`'s measured 96.1 still and 149.5 with a 1 Hz LFO on `morph` ([spectrum.md](spectrum.md)). No table and no plan-compile time; about 0.4 KB of state per voice slot (eight arrays of 12 floats).

## The comparison kit

`content/mrf/` (lane MRF): lane SPC's choir case (harmonics 1 and 2 at 0 and −6 dB, harmonic 3 falling from 0 dB to off as harmonic 4 rises, one straight macro lane over 3 s of a 3.5 s note, at C3 and G4) as BEFORE `spectrum` and BEFORE two `partials` banks cross-faded, AFTER `harmonics` and AFTER `harmonics` with detunes of +3, −4 and +5 cents on harmonics 2 to 4. `make_kit.py` writes the patches with the CLI, `measure.py` the tables; the README has the `enth audition` call. Not rendered, not measured, not heard.

## Tests and goldens

All written, none run by lane MRF (its VERIFY.md lists the commands):

- `enth-engine`: `tests/harmonics.rs` (the table above) and the module's unit tests (the default spectra at unit power, the morph's power and −3 dB crossing, an empty spectrum, detunes and decays in the bank, the public readings, the fixed summing order).
- `enth-patch`: `harmonic_lists` (a group names a `harmonics` module only; the defaults read as a saw and a square; lists read back to the same values; the 12 ops; bad lists say what is wrong), the catalogue's tests (55 parameters, the layout, only `morph`, `semi`, `fine` and `level` modulatable, the A defaults bit-equal to `spectrum`'s) and the reserved kinds snapshot.
- `enth-cli`: `tests/harmonics.rs` (the four lists through `apply`, `get` and `--set`; a render read back with `enth spectrum` as spectrum A, then B) and `tests/reserved_kinds.rs` (hidden and not listed).
- Goldens (expected files not yet written: `cargo xtask golden --update` creates them): `harmonics-morph` (the choir case on a one-shot MSEG ramp at C3 and G4), `harmonics-detune-decay` (the default spectra at morph 40 % with every detune and decay, seeded phases), `harmonics-lfo-glide` (an LFO on `morph`, small detunes, a legato glide in mono, free phases). Every older golden should render the same bits: nothing an older patch uses changed.

## Parameters

The table, generated from `crates/enth-patch/src/catalogue/harmonics.rs` by `cargo test -p enth-patch --test catalogue -- --ignored --nocapture print_reserved_markdown` (here written from the reserved kinds snapshot in the same format, since the lane ran no tests):

### `harmonics` — Harmonic morph (generators, ids `harmonics1`, `harmonics2`…; 55 parameters)

| Key | Unit | Range | Scale | Default | Flags | Tier | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `morph` | percent | 0% … 100% | linear | 0% | mod, auto | basic | Where between the two spectra to play: 0 % is A, 100 % is B; every harmonic fades between its two levels at a steady loudness. |
| `semi` | semitones | -48st … +48st | linear | 0st | mod, auto | basic | Transposition in semitones from the played note; every harmonic moves with it. |
| `fine` | cents | -100ct … +100ct | linear | 0ct | mod, auto | basic | Fine tuning in cents; against another oscillator a few cents make it beat. |
| `level` | percent | 0% … 100% | linear | 100% | mod, auto | basic | Output level into the voice, as a linear percentage. |
| `phase_mode` | none | `free`, `reset`, `seeded` | enum | free | auto | advanced | How each note's start phases are chosen: free (random per render seed), reset (every harmonic at the phase knob, the same every note) or seeded (from seed). |
| `phase` | degrees | 0deg … 360deg | linear | 0deg | auto, periodic | advanced | Every harmonic's start phase in reset mode (0: sine phase, so a note starts from silence). |
| `seed` | none | 0 … 65535 | int | 0 |  | advanced | The random seed of the seeded phase mode; part of the patch, unlike the render seed. |
| `a1` | db | -60dB … 0dB | linear | 0dB | auto | advanced | Spectrum A's fundamental, in dB; -60 dB is off. Levels are relative: each spectrum plays at the same loudness. |
| `a2` | db | -60dB … 0dB | linear | -6dB | auto | advanced | Spectrum A's harmonic 2 (2× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a3` | db | -60dB … 0dB | linear | -9.5dB | auto | advanced | Spectrum A's harmonic 3 (3× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a4` | db | -60dB … 0dB | linear | -12dB | auto | advanced | Spectrum A's harmonic 4 (4× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a5` | db | -60dB … 0dB | linear | -14dB | auto | advanced | Spectrum A's harmonic 5 (5× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a6` | db | -60dB … 0dB | linear | -15.6dB | auto | advanced | Spectrum A's harmonic 6 (6× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a7` | db | -60dB … 0dB | linear | -16.9dB | auto | advanced | Spectrum A's harmonic 7 (7× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a8` | db | -60dB … 0dB | linear | -18.1dB | auto | advanced | Spectrum A's harmonic 8 (8× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a9` | db | -60dB … 0dB | linear | -19.1dB | auto | advanced | Spectrum A's harmonic 9 (9× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a10` | db | -60dB … 0dB | linear | -20dB | auto | advanced | Spectrum A's harmonic 10 (10× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a11` | db | -60dB … 0dB | linear | -20.8dB | auto | advanced | Spectrum A's harmonic 11 (11× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a12` | db | -60dB … 0dB | linear | -21.6dB | auto | advanced | Spectrum A's harmonic 12 (12× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b1` | db | -60dB … 0dB | linear | 0dB | auto | advanced | Spectrum B's fundamental, in dB; -60 dB is off. Levels are relative: each spectrum plays at the same loudness. |
| `b2` | db | -60dB … 0dB | linear | -60dB | auto | advanced | Spectrum B's harmonic 2 (2× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b3` | db | -60dB … 0dB | linear | -9.5dB | auto | advanced | Spectrum B's harmonic 3 (3× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b4` | db | -60dB … 0dB | linear | -60dB | auto | advanced | Spectrum B's harmonic 4 (4× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b5` | db | -60dB … 0dB | linear | -14dB | auto | advanced | Spectrum B's harmonic 5 (5× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b6` | db | -60dB … 0dB | linear | -60dB | auto | advanced | Spectrum B's harmonic 6 (6× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b7` | db | -60dB … 0dB | linear | -16.9dB | auto | advanced | Spectrum B's harmonic 7 (7× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b8` | db | -60dB … 0dB | linear | -60dB | auto | advanced | Spectrum B's harmonic 8 (8× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b9` | db | -60dB … 0dB | linear | -19.1dB | auto | advanced | Spectrum B's harmonic 9 (9× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b10` | db | -60dB … 0dB | linear | -60dB | auto | advanced | Spectrum B's harmonic 10 (10× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b11` | db | -60dB … 0dB | linear | -20.8dB | auto | advanced | Spectrum B's harmonic 11 (11× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b12` | db | -60dB … 0dB | linear | -60dB | auto | advanced | Spectrum B's harmonic 12 (12× the note's frequency), in dB relative to the others; -60 dB is off. |
| `t1` | cents | -50ct … +50ct | linear | 0ct | auto | advanced | Moves harmonic 1 off its exact multiple of the note by this many cents, in both spectra: a few cents make it drift against the others. |
| `t2` | cents | -50ct … +50ct | linear | 0ct | auto | advanced | Moves harmonic 2 off its exact multiple of the note by this many cents, in both spectra: a few cents make it drift against the others. |
| `t3` | cents | -50ct … +50ct | linear | 0ct | auto | advanced | Moves harmonic 3 off its exact multiple of the note by this many cents, in both spectra: a few cents make it drift against the others. |
| `t4` | cents | -50ct … +50ct | linear | 0ct | auto | advanced | Moves harmonic 4 off its exact multiple of the note by this many cents, in both spectra: a few cents make it drift against the others. |
| `t5` | cents | -50ct … +50ct | linear | 0ct | auto | advanced | Moves harmonic 5 off its exact multiple of the note by this many cents, in both spectra: a few cents make it drift against the others. |
| `t6` | cents | -50ct … +50ct | linear | 0ct | auto | advanced | Moves harmonic 6 off its exact multiple of the note by this many cents, in both spectra: a few cents make it drift against the others. |
| `t7` | cents | -50ct … +50ct | linear | 0ct | auto | advanced | Moves harmonic 7 off its exact multiple of the note by this many cents, in both spectra: a few cents make it drift against the others. |
| `t8` | cents | -50ct … +50ct | linear | 0ct | auto | advanced | Moves harmonic 8 off its exact multiple of the note by this many cents, in both spectra: a few cents make it drift against the others. |
| `t9` | cents | -50ct … +50ct | linear | 0ct | auto | advanced | Moves harmonic 9 off its exact multiple of the note by this many cents, in both spectra: a few cents make it drift against the others. |
| `t10` | cents | -50ct … +50ct | linear | 0ct | auto | advanced | Moves harmonic 10 off its exact multiple of the note by this many cents, in both spectra: a few cents make it drift against the others. |
| `t11` | cents | -50ct … +50ct | linear | 0ct | auto | advanced | Moves harmonic 11 off its exact multiple of the note by this many cents, in both spectra: a few cents make it drift against the others. |
| `t12` | cents | -50ct … +50ct | linear | 0ct | auto | advanced | Moves harmonic 12 off its exact multiple of the note by this many cents, in both spectra: a few cents make it drift against the others. |
| `d1` | ms | 10ms … 60s | log | 60s | auto | advanced | How long harmonic 1 takes to fall by 60 dB after the note starts, whatever the morph; 60 s (the top) holds it. |
| `d2` | ms | 10ms … 60s | log | 60s | auto | advanced | How long harmonic 2 takes to fall by 60 dB after the note starts, whatever the morph; 60 s (the top) holds it. |
| `d3` | ms | 10ms … 60s | log | 60s | auto | advanced | How long harmonic 3 takes to fall by 60 dB after the note starts, whatever the morph; 60 s (the top) holds it. |
| `d4` | ms | 10ms … 60s | log | 60s | auto | advanced | How long harmonic 4 takes to fall by 60 dB after the note starts, whatever the morph; 60 s (the top) holds it. |
| `d5` | ms | 10ms … 60s | log | 60s | auto | advanced | How long harmonic 5 takes to fall by 60 dB after the note starts, whatever the morph; 60 s (the top) holds it. |
| `d6` | ms | 10ms … 60s | log | 60s | auto | advanced | How long harmonic 6 takes to fall by 60 dB after the note starts, whatever the morph; 60 s (the top) holds it. |
| `d7` | ms | 10ms … 60s | log | 60s | auto | advanced | How long harmonic 7 takes to fall by 60 dB after the note starts, whatever the morph; 60 s (the top) holds it. |
| `d8` | ms | 10ms … 60s | log | 60s | auto | advanced | How long harmonic 8 takes to fall by 60 dB after the note starts, whatever the morph; 60 s (the top) holds it. |
| `d9` | ms | 10ms … 60s | log | 60s | auto | advanced | How long harmonic 9 takes to fall by 60 dB after the note starts, whatever the morph; 60 s (the top) holds it. |
| `d10` | ms | 10ms … 60s | log | 60s | auto | advanced | How long harmonic 10 takes to fall by 60 dB after the note starts, whatever the morph; 60 s (the top) holds it. |
| `d11` | ms | 10ms … 60s | log | 60s | auto | advanced | How long harmonic 11 takes to fall by 60 dB after the note starts, whatever the morph; 60 s (the top) holds it. |
| `d12` | ms | 10ms … 60s | log | 60s | auto | advanced | How long harmonic 12 takes to fall by 60 dB after the note starts, whatever the morph; 60 s (the top) holds it. |
