# Harmonic morph (`harmonics`; `enth-engine::modules::harmonics`)

- **Status: implemented and hidden (lane MRF, 2026-12-20).** Its tests pass; the measurements below are from them, from its kit and from callgrind. Nobody has listened to it.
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
- **Bit-exact by construction:** no FMA, `sinf`/`cosf`/`exp`/`exp2` from the pinned `libm` (`enth_dsp::util::math`), the bank and the morph law in `f64` rounded to `f32` once; the same bits for any host block size (tested).
- **Real-time safe:** no allocation after `new`, no locks. The bank (ratios, the two spectra's squared amplitudes, the falls) is recomputed only when one of its 48 inputs changes (bits compared); each voice recomputes its rotations only when its pitch or the bank changes and its 12 morphed amplitudes only when its morph value or the bank changes.

## Measurements

`cargo test -p enth-engine --test harmonics -- --nocapture` prints them (lane MRF, 2026-12-20, debug build on x86_64 Linux); the bounds are the tests' asserts. "Frequency" is read from the phase advance between two Blackman-Harris windows, "T60" from the level fall between them.

| What | Measured | Bound |
| --- | --- | --- |
| Six harmonics with detunes of 0, +3, −4, +5, −2 and +1 ct at A4, at morph 0, 30 and 100 %: each harmonic's frequency against `k · 2^(t_k/1200)` / its level against the law (`the_harmonics_are_the_description`) | within 0.00012 ct / 0.0000 dB (morph 30 %: harmonic 2 at −1.037 dB, 5 at −13.530 dB, as the law says) | 0.01 ct / 0.02 dB |
| T60s of 6, 2, 1 and 0.5 s on harmonics 1 to 4 at A3, at morph 0 and 60 % (`every_harmonic_decays_on_its_own_whatever_the_morph`) | 6.0000, 2.0000, 1.0000, 0.5000 s at both | 0.5 % |
| The choir case on one straight MSEG ramp over 3 s, C3 and G4: the RMS over windows of whole periods against the first / harmonics 3 and 4 at the crossing (1.5 s) against harmonic 3 in the first window (0.05–0.15 s, when the ramp has already lowered it about 0.2 dB) (`the_morph_keeps_the_level_while_harmonic_3_hands_over_to_4`) | within 0.0015 dB (C3) and 0.0032 dB (G4) / −2.81 and −2.81 dB at both keys | 0.1 dB / −3.01 ± 0.5 dB |
| The whole morph in 20 ms (an MSEG ramp) at A3: the largest sample-to-sample step while it moves, against the larger of the held ends' (`a_fast_morph_does_not_click`) | 0.0949 against 0.0814 (1.17 ×) | at most 1.5 × |
| Host blocks 1, 37 and 4,096 against 512 with an LFO on `morph` / the phase modes (`the_same_bits_for_any_host_block_and_phases_per_mode`) | the same bits / `reset` and `seeded` ignore the render seed, `free` follows it, `seed` moves `seeded` | exact |
| The only harmonic set to a 10 ms decay: the output from 1 s on / subnormals (`a_fast_decay_ends_in_true_silence`) | exactly 0.0 / none | true silence |

### Cost

Callgrind (`cargo bench -p enth-engine --bench cost -- cost::cost::module_kind::harmonics`, lane SAF's cost bench: 16 voices holding a chord, 1 s at 48 kHz in 512-frame blocks, the base patch's 37,808,184 instructions subtracted; lane MRF, 2026-12-20, on its merge of main `840c6b59`):

| Case | Instructions (1 s, 16 voices) | Per frame | Per sample and voice |
| --- | --- | --- | --- |
| `harmonics` at its defaults, morph still (`harmonics`) | 94,699,741 | 1185.2 | 74.1 |
| `harmonics` with a voice LFO (2 Hz, its default) on `morph` from 50 %, depth 100 % (`harmonics_morph`) | 100,866,009 | 1313.7 | 82.1 (the LFO and its route included) |
| `partials` at its defaults, the same build (`partials`) | 100,218,456 | 1300.2 | 81.3 (cost.md's row reads 81.2) |

So 12 harmonics still cost about 9 % less than `partials`' 16 partials, and moving the morph every segment (the 12 square roots per voice, plus the LFO and the route) adds about 8 per sample and voice. Against `spectrum`'s measured 96.1 still and 149.5 with a 1 Hz LFO on `morph` (its own bench, [spectrum.md](spectrum.md)), `harmonics` is about a quarter cheaper still and 45 % cheaper with the morph moving. The lane's estimate before measuring was 62–66 and 72–76: the per-voice, per-segment work (the bank key, the gain ramps) does not scale down with the number of partials. A moving pitch (vibrato, glide) recomputes the 12 rotations every segment, as in `partials` (+45.6 there for 16); not measured here. No table and no plan-compile time; about 0.4 KB of state per voice slot (eight arrays of 12 floats).

## The comparison kit

`content/mrf/` (lane MRF): lane SPC's choir case (harmonics 1 and 2 at 0 and −6 dB, harmonic 3 falling from 0 dB to off as harmonic 4 rises, one straight macro lane over 3 s of a 3.5 s note, at C3 and G4) as BEFORE `spectrum` and BEFORE two `partials` banks cross-faded, AFTER `harmonics` and AFTER `harmonics` with detunes of +3, −4 and +5 cents on harmonics 2 to 4. `make_kit.py` writes the patches with the CLI, `measure.py` the tables; the README has the `enth audition` call. Measured (2026-12-20, `measure.py`), not heard:

| Version | Routes | RMS at the crossing, 1.75 s (C3 / G4) | Largest RMS deviation over the move (C3 / G4) | H3 / H4 at the crossing (C3) |
| --- | --- | --- | --- | --- |
| Before, `spectrum` | 1 | −0.01 / −0.01 dB | 0.07 / 0.01 dB | −3.0 / −3.0 dB |
| Before, two `partials` banks | 2 | **−1.09 / −1.09 dB** | 1.09 / 1.09 dB | −6.0 / −6.1 dB |
| After, `harmonics` | 1 | −0.02 / −0.01 dB | 0.07 / 0.01 dB | −3.0 / −3.0 dB |
| After, `harmonics` with detunes | 1 | −0.06 / −0.01 dB | 0.07 / 0.03 dB | −3.0 / −3.0 dB |

`harmonics` and `spectrum` read the same within 0.2 dB at every time of the table but the last: at 3.25 s, where the ramp ends, harmonic 3 reads −24.4 dB under harmonic 1 against `spectrum`'s −35.9 (arithmetic, not a separate measurement: the window there covers morphs of about 0.985 to 1, where the law $\sqrt{1 - m}$ is steep; `spectrum` interpolates linearly between its frames at $m = 11/12$ and $1$, which falls faster than the law there, while `harmonics` evaluates the law itself at every segment). The cross-faded banks dip the whole tone 1.09 dB at the crossing, as four sines on one linear lane did in lane SPC's kit.

## Tests and goldens

All pass (lane MRF, 2026-12-20; the commands are in its VERIFY.md):

- `enth-engine`: `tests/harmonics.rs` (the table above) and the module's unit tests (the default spectra at unit power, the morph's power and −3 dB crossing, an empty spectrum, detunes and decays in the bank, the public readings, the fixed summing order).
- `enth-patch`: `harmonic_lists` (a group names a `harmonics` module only; the defaults read as a saw and a square; lists read back to the same values; the 12 ops; bad lists say what is wrong), the catalogue's tests (55 parameters, the layout, only `morph`, `semi`, `fine` and `level` modulatable, the A defaults bit-equal to `spectrum`'s) and the reserved kinds snapshot.
- `enth-cli`: `tests/harmonics.rs` (the four lists through `apply`, `get` and `--set`; a render read back with `enth spectrum` as spectrum A, then B) and `tests/reserved_kinds.rs` (hidden and not listed).
- Goldens (created by `cargo xtask golden --update`; the other 259 cases rendered the same bits): `harmonics-morph` (the choir case on a one-shot MSEG ramp at C3 and G4), `harmonics-detune-decay` (the default spectra at morph 40 % with every detune and decay, seeded phases), `harmonics-lfo-glide` (an LFO on `morph`, small detunes, a legato glide in mono, free phases).

## Parameters

The table, generated from `crates/enth-patch/src/catalogue/harmonics.rs` by `cargo test -p enth-patch --test catalogue -- --ignored --nocapture print_reserved_markdown` (written from the reserved kinds snapshot in the same format; the snapshot test passes):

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
