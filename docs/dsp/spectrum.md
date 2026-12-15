# Spectrum oscillator (`spectrum`; `enth-dsp::spectral::morph`, `enth-engine::modules::spectrum`)

- **Status: implemented and hidden (lane SPC, 2026-12-14).** Nobody has listened to it yet: every claim below is a measurement.
- Kind `spectrum`, discriminant 22 (appended after S2a's kinds, lane VOX's `vocal` (18) and lane WID's three (19-21)), section `generators`, id prefix `spectrum` (spectrum1, spectrum2…), rate voice, 60 parameters. **Hidden**: patches, the engine and every CLI command accept it by key and address, and `enth modules`, the near-miss suggestions, the generator, the answer code and the editor's Add menu leave it out until a listing lane gives it an answer-code row, a lesson and a guide page.
- **The editor** (lane UIB): its card draws A's and B's 24 levels as bars to paint with the pointer (one stroke is one undo step), the morphed result beside them, and the morph and the macros as knobs (docs/editor.md, "Card bodies").
- An oscillator that plays one of two editable harmonic spectra, A and B (24 harmonics each, levels in dB), or any point between them, chosen by one smooth, modulatable `morph`. The morph keeps the loudness: every harmonic fades along an equal-power law, so a harmonic handing over to another does not dip the level.
- The table is built by the spectral compiler ([spectral.md](spectral.md)) when the plan compiles; the voice that plays it is `wt`'s ([wt.md](wt.md)): mip level by pitch, 4-point Hermite read, linear cross-fade between neighbouring frames.
- Sources: none ported. The equal-power law is the usual constant-power cross-fade applied per harmonic; the soft phases are Newman's low-crest phases (M. R. Schroeder, "Synthesis of low-peak-factor signals and binary sequences with low autocorrelation", IEEE Trans. Inf. Theory 16(1), 1970, discusses Newman's `π (k − 1)² / N`). The research behind the work is `_local/research/2026-12-14-18-additive-spectral-and-wavetable.md` (local, not in the repo).
- **In the editor** (lane UIC): a sound file dropped on profile A's or B's bars sets its 24 levels as `enth spectrum FILE --into spectrum1.a` (or `.b`) does, one undo step ([editor.md](../editor.md#sound-files-lane-uic)).

## From the CLI

```sh
enth new --template init --out p.patch.json
enth apply p.patch.json --ops '[
  {"remove": "osc1"},
  {"add": "spectrum", "id": "spectrum1"},
  {"set": "spectrum1.a", "to": "0 -6 0"},
  {"set": "spectrum1.b", "to": [0, -6, "off", 0]},
  {"add": "mseg", "id": "mseg1", "params": {"mode": "one_shot", "sync": false, "length": "3000ms", "points": 2, "time1": 0, "level1": 0, "time2": 100, "level2": 100}},
  {"route": "mseg1 -> spectrum1.morph", "depth": "100%"}
]'
enth apply p.patch.json --set 'spectrum1.a=0 -6 0 off -12,spectrum1.tilt=-2dB'   # --set: spaces inside a list
enth get p.patch.json spectrum1.a spectrum1.b spectrum1.morph                        # "0 -6 0 off -12", "0 -6 off 0", "0%"
enth explain spectrum1 --patch p.patch.json                                          # both spectra in words, then the measurements
enth render p.patch.json --note A3 --hold 3.5s --dur 4s --out p.wav
enth audition p.patch.json --note A3 --hold 3.5s --dur 4s --out clips
```

- **A spectrum as one list.** `spectrum1.a` and `spectrum1.b` stand for the 24 levels `a1` … `a24` and `b1` … `b24`: dB values, harmonic 1 first, `off` (or `-inf`) for a silent harmonic, separated by spaces or commas (a string) or as a JSON array. The harmonics after the list are off, so a list says the whole spectrum. A list becomes 24 plain `set` ops (undo, the inverse ops and the patch file are those of 24 single sets). More than 24 entries or none is `bad_op`; an entry that is not a level is the parameter's own error with the entry's path (`to[2]`). `enth get` prints the list back with the trailing offs left out (`off` when every harmonic is off), and reading it back gives the same values. The levels are also single parameters (`spectrum1.a3`).
- **`describe`** measures the audio, as for every patch (with A `0 -6 0 off -12` and B `0 -6 off 0 -12` at C3 the centroid is 296.8 Hz at morph 0 and 344.1 Hz at 100 %, and the loudness −14.47 and −14.44 LUFS). **`explain spectrum1 --patch`** adds a paragraph: each spectrum as its list and in words (how many harmonics sound, the loudest three, the slope in dB per octave, the odd harmonics' share of the energy above the fundamental), the macros and where `morph` sits.
- **Routes** reach `morph` (the only modulatable parameter besides `semi`, `fine` and `level`) from any voice source; the harmonic levels and macros are structural, so a route or automation slot cannot move them.

## What it plays

1. **Levels.** `a1` … `a24` and `b1` … `b24`, dB, −60 … 0; −60 is off (amplitude exactly 0, whatever the macros add). The levels are relative: each spectrum is scaled to unit power (`Σ amp² = 1`) before the morph, so A and B play at the same loudness and only the balance of the harmonics matters. Defaults: A is a saw's spectrum (`−20·log10 k`, rounded to 0.1 dB), B a square's (the odd harmonics of the same levels).
2. **Macros**, applied to both spectra alike before the scaling: `tilt` adds `tilt · log2 k` dB (−12 … 12 dB per octave); `odd_even` scales the even harmonics (negative) or the odd ones above the fundamental (positive) by `1 − |odd_even| / 100` in amplitude, so ±100 % removes that family; `formant_gain` adds `formant_gain · exp(−½·(log2(k / formant) / 0.5)²)` dB, a bump half an octave wide centred on harmonic `formant` (1 … 24, so it moves with the note).
3. **Morph.** Frame `j` of 13 holds `a_k = √((1 − m)·A_k² + m·B_k²)` at `m = j / 12`; `morph` 0 … 100 % is the frame position 0 … 12, ramped per sample, cross-faded linearly between neighbouring frames.
4. **Phases** are fixed per harmonic in every frame (`sine`: all in sine phase, so a saw's spectrum is a saw's shape; `soft`: Newman's `(k − 1)² / 48` of a turn), so a cross-fade between frames interpolates each harmonic's amplitude and never cancels.
5. **Scale.** The 13 frames share one gain: the loudest frame peaks at 1 (`Normalise::Shared`). Within a patch the morph keeps the loudness; across patches, a description whose wave is spikier (a high tilt, many strong harmonics in sine phase) plays quieter (below).
6. `semi`, `fine`, `level`, `phase_mode` (default `free`, as `osc`), `phase` and `seed` are `wt`'s. A route out of a `spectrum` carries its output before `level`, as `wt`'s does.

**Why these parameters.** 24 harmonics per spectrum, because the answer code holds 63 parameters per kind: 48 levels and 12 others is 60, with 3 spare (a candidate is one `tail` level for harmonics 25 … 256). Each macro moves what the analysis reports over a wide range in one knob, for both spectra at once, so a morph keeps the shaping (measured with `enth describe`, A3, defaults otherwise):

| Setting | Centroid | LUFS | Reading |
| --- | --- | --- | --- |
| defaults (A: the saw) | 1,393 Hz | −13.1 | |
| `tilt` −6 dB/oct | 516 Hz | −10.4 | darker by 1.4 octaves |
| `tilt` +6 dB/oct | 2,746 Hz | −18.5 | brighter by an octave; spikier, so quieter at the same peak |
| `odd_even` −100 % | 1,180 Hz | −8.8 | the even harmonics gone: hollow, the square (B) |
| `odd_even` +100 % | 1,117 Hz | −10.3 | the odd ones above the fundamental gone: an octave-up organ tone |
| `formant` 3, `formant_gain` +12 dB | 1,144 Hz | −14.0 | a low resonance |
| `formant` 12, `formant_gain` +12 dB | 1,862 Hz | −16.5 | a high, nasal resonance |
| `phases` soft | 1,393 Hz | −14.9 | the same spectrum, another shape |
| `morph` 100 % (B: the square) | 1,180 Hz | −13.3 | the morph keeps the loudness: 0.2 LU from A |

**No stretch.** A stretched (inharmonic) partial is not a harmonic, so a single-cycle table cannot hold it; the glass tone needs real partials (the [`partials`](partials.md) bank, below). `enth spectrum` reports such a sound as inharmonic (low confidence, the partials' ratios in `peaks.off_grid`) instead of forcing it onto the harmonics.

## Measurements

`cargo test -p enth-engine --test spectrum -- --nocapture` and `cargo test -p enth-dsp --lib spectral::morph -- --nocapture` print them; the bounds are the tests' asserts.

| What | Measured | Bound |
| --- | --- | --- |
| Each harmonic's level vs the description (macros on, A and B, through the engine) | within 0.0001 dB | 0.05 dB |
| The morph's level, A → B (RMS per 1,024 samples against the held ends, the table read directly): the choir case / saw → square / the choir case with soft phases | −0.037 / −0.021 / −0.045 dB | > −0.1 dB |
| The same with a linear (not equal-power) law, for reference | −1.06 / −0.29 / −1.06 dB | |
| Through the engine: `morph` jumping 0 → 100 % by one value event (the 10 ms smoothing makes it a ramp) / a 1 Hz LFO over the whole range | −0.040 / −0.085 dB | > −0.15 dB |
| Clicks: the largest sample-to-sample step during the jump / the LFO, against the held waves' own | 0.0594 / 0.0595 vs 0.0523 | < 1.5 × the held waves' |
| Aliasing (report 02's measure, 48 kHz): the saw, a flat spectrum with soft phases and the choir case at morph 50 %, keys 33 … 117 | worst −93.2 dB (key 93, the saw) | < −90 dB |

**Cost.** The table: about 4 ms per `spectrum` module per plan compile with sine phases and 7 ms with soft phases (release build; [spectral.md](spectral.md#cost)), off the audio thread, every time the plan compiles, since no cache can be shared without a lock. Memory: one table per module, 13 frames × 20,507 floats, 1.07 MB; the voices share it. Playing (callgrind, `cargo bench -p enth-engine --bench spectrum`, 1 s at 48 kHz, 16 held voices; the engine skeleton's own 37.4 M instructions subtracted, per sample and voice):

| Case | Instructions (1 s, 16 voices) | Per sample and voice |
| --- | --- | --- |
| `spectrum`, morph still at 0 (`plain_16v`) | 111,195,074 | 96.1 over the skeleton |
| `wt`, the same day (`wt` bench `plain_16v`) | 112,566,468 | 97.9 over the skeleton |
| `spectrum`, a 1 Hz LFO on `morph` from 50 % (`morph_16v`) | 152,249,443 | 149.5 over the skeleton |
| `wt`, the same LFO on `position` (`wt_position_16v`) | 153,620,827 | 151.3 over the skeleton |
| The choir case before: four sine `osc`s and two MSEG lanes (`choir_before_16v`) | 191,110,342 | 248.8, the whole voice |
| The choir case after: one `spectrum` and one MSEG lane (`choir_after_16v`) | 196,902,503 | 256.4, the whole voice |

So a `spectrum` costs what a `wt` costs: about 96 instructions per sample and voice with the morph on a frame, about twice that while the morph sits between two frames (the voice reads both; the LFO case above pins the morph at an end for two thirds of each cycle, the choir's ramp never does). The choir case costs the same either way (+3 % after), but the spectrum's cost does not grow with the harmonics: 24 harmonics cost what 3 do, where the stack pays about 60 instructions per sine and stops at four. One voice alone: 99.8 (`spectrum`) and 103.7 (`wt`) over the skeleton's single voice.

## The comparison kit: a choir whose third harmonic falls as the fourth rises

The case ([the backlog row](../agent-feedback-backlog.md), and the Sola lead's gesture in [sola-recreation-wishlist.md](../sola-recreation-wishlist.md), item 4): harmonics 1 and 2 held at 0 and −6 dB, harmonic 3 falling from 0 dB to off as harmonic 4 rises from off to 0 dB, from 0.25 s to 3.25 s of a note held 3.5 s, at C3 and at G4. The lanes are timed macro moves in `enth.perf/1` (`controls`), what a DAW's macro automation plays:

| Version | Modules | Lanes the player maintains | Routes | RMS at the crossing | H3 / H4 at the crossing |
| --- | --- | --- | --- | --- | --- |
| Before, linear | four sine `osc`s, one per harmonic (+0, +12, +19 st +1.955 ct, +24 st; phases reset) | **1** (`macro1`, 2 points) on `osc3.level` (−50 %) and `osc4.level` (+50 %) | 2 | **−1.1 dB** (C3 and G4) | −6 / −6 dB |
| Before, equal power by hand | the same | **2** (`macro1` drawing `1 − cos`, `macro2` drawing `sin`, 7 points each) | 2 | within 0.04 dB | −3 / −3 dB |
| After | one `spectrum`: `a` = `0 -6 0`, `b` = `0 -6 off 0` | **1** (`macro1`, 2 points) on `morph` (100 %) | 1 | within 0.01 dB (G4), 0.07 dB (C3, the window's noise) | −3 / −3 dB |

The harmonics of the renders (a 4,096-sample Blackman window every 0.25 s, dB against harmonic 1; RMS of 0.1 s against the first window), C3 (G4 reads the same within 0.1 dB):

| t (s) | Before, linear: H3 | H4 | RMS | Before, by hand: H3 | H4 | RMS | After: H3 | H4 | RMS |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 0.50 | −0.7 | −21.9 | −0.21 | −0.1 | −18.1 | +0.04 | −0.4 | −11.2 | +0.07 |
| 1.00 | −2.5 | −12.2 | −0.78 | −0.7 | −8.5 | −0.04 | −1.2 | −6.1 | 0.00 |
| 1.75 | −6.0 | −6.1 | **−1.10** | −3.0 | −3.1 | −0.02 | −3.0 | −3.0 | −0.01 |
| 2.50 | −11.9 | −2.5 | −0.80 | −8.3 | −0.8 | −0.04 | −6.0 | −1.3 | −0.01 |
| 3.00 | −21.2 | −0.8 | −0.26 | −17.4 | −0.2 | +0.02 | −10.7 | −0.4 | +0.06 |
| 3.25 | −46.6 | 0.0 | −0.01 | −42.8 | 0.0 | 0.00 | −35.9 | 0.0 | 0.00 |

One straight lane on two linear levels hands harmonic 3 to harmonic 4 with a 6 dB hole in their sum and a 1.1 dB dip in the whole tone. Today's modules can hide the dip, but it takes two lanes of seven points each, drawn as a cosine and a sine; the spectrum does it with one straight lane on one route, and its harmonics 5 … 24 are there for the asking, where the generator section stops the stack at four oscillators. The two equal-power versions move differently on the way (the morph's law is `√(1 − m)` and `√m`, the hand-drawn one `cos` and `sin`), and both cross at −3 dB each. Harmonics 1 and 2 stay at 0 and −6 dB in every version. CPU is the same either way (the callgrind table above, with MSEGs in place of the macro lanes: +3 % for the spectrum).

The kit is [`content/spc/`](../../content/spc/README.md) (lane SPC's, moved into the repository by lane FIX on 2026-12-15): `make_kit.py ENTH` builds the three patches with the ops of the CLI section above and writes the performances; `measure.py ENTH` renders each at both pitches and prints the tables above (re-measured with the build of 2026-12-15: the same numbers). The versions play different performances, so the listening clips are level-matched from renders, one call per pitch (`enth.audition/2`):

```sh
enth render patches/after.patch.json --perf line-C3.perf.json --out after-C3.wav     # likewise before1 (line), before2 (ep)
enth audition before1-C3.wav before2-C3.wav after-C3.wav \
  --labels "BEFORE 4 sines + 1 macro lane (linear),BEFORE 4 sines + 2 macro lanes (equal power by hand),AFTER spectrum + 1 macro lane" \
  --out clips/C3
```

`line-C3.perf.json` is `{"notes": [{"note": "C3", "on_s": 0, "off_s": 3.5}], "dur_s": 4, "controls": [{"control": "macro1", "time_s": 0.25, "value": 0}, {"control": "macro1", "time_s": 3.25, "value": 1, "ramp": true}]}`. Nobody has listened to the clips.

## Tests and goldens

- `enth-dsp`: `spectral::morph` (each frame's equal-power mix, off stays off, the macros, a silent spectrum fading in, the morph's level and steps, the linear law's dip, band limits, the soft phases).
- `enth-engine`: `tests/spectrum.rs` (the measurements above, structural levels recompiling, two modules apart, host-block independence) and `tests/reserved_kinds.rs` (compiles and renders without allocating).
- `enth-patch`: `spectra` (the list form: groups, parse, text, errors); `enth-cli`: `tests/spectrum.rs` (`apply`, `get`, `render`, `audition`, `explain` on a hidden kind) and `tests/reserved_kinds.rs` (hidden and not listed).
- Goldens: `spectrum-morph` (the choir case at morph 0, 50 and 100 %), `spectrum-macros` (every macro on; the default saw), `spectrum-lfo` (an LFO on `morph`). Every older golden renders the same bits.

## Spectra from a measured snapshot (`enth spectrum`; built 2026-12-14, lane SNP)

The Sola lead ([sola-recreation-wishlist.md](../sola-recreation-wishlist.md), item 4) wants spectra connected to measured harmonic snapshots. `enth spectrum FILE@START` reads one ([agent-cli.md](../agent-cli.md#a-spectrum-from-a-sound-enth-spectrum)): the pitch (YIN's, the peaks', or `--note`/`--hz`), the levels of harmonics 1 to 24 against the loudest, whether each tracks the pitch within `--tolerance` (an off-pitch partial is reported and left off the list, not forced onto it), the noise beside each harmonic (so a breath is not mistaken for partials), the peaks off the grid, a confidence with its reasons, and the list, op and `--set` text for `spectrum1.a` or (`--into`) `.b`. Two snapshots and one route are the whole recipe:

```sh
enth spectrum lead.wav@0.15 --into spectrum1.a        # prints set: spectrum1.a=-2 -6.7 0 -17 -25.7 -30 -34 -38
enth spectrum lead.wav@3.6 --into spectrum1.b         # prints set: spectrum1.b=0 -6 -13 0 -15.3 -26.7 -31.9 -36
enth apply p.patch.json --set 'spectrum1.a=-2 -6.7 0 -17 -25.7 -30 -34 -38' --set 'spectrum1.b=0 -6 -13 0 -15.3 -26.7 -31.9 -36' \
  --ops '{"route": "macro1 -> spectrum1.morph", "depth": "100%"}'
```

**A rendered spectrum comes back.** A `spectrum` with 20 harmonics set between 0 and $-55$ dB, rendered at C3 and at G4 and snapshotted, gives the same list (the levels within 0.001 dB before the 0.1 dB rounding).

**The pass test** (the wishlist's: a third harmonic fading while the fourth emerges, a breath on its own timing, at two pitches; the kit is part 1 of [`content/snp/`](../../content/snp/README.md), with its `make_kit.py` and `measure.py`; re-measured on 2026-12-15 by lane FIX: the same numbers). The ORIGINAL is synthetic: 8 harmonics through a formant bump (+20 dB, a quarter octave wide) gliding from harmonic 3 to harmonic 4 between 0.5 and 3.5 s, and a breath (white noise band-passed 1.5 to 5 kHz) swelling from 0.8 s to a peak at 2.0 s and gone at 3.0 s, at C3 and G4. Compared over time with `enth spectrum` itself (150 ms windows every 0.25 s, H1 to H8 against H1):

| Version | Lanes (points) | RMS error H1-H4 | Worst H1-H4 | RMS error H1-H8 | Breath band |
| --- | --- | --- | --- | --- | --- |
| BEFORE: SPC's hand-set `0 -6 0` to `0 -6 off 0` | 1 (2) | 9.83 dB | 47.0 dB | 23.3 dB | missing |
| AFTER: two snapshots (start, end), a straight lane | 1 (2) | 2.03 dB | 5.8 dB | 1.80 dB | missing |
| AFTER2: the same lane with 4 points (morph 0.072 at 1.5 s, 0.840 at 2.5 s, fitted to the original) | 1 (4) | 1.12 dB | 3.0 dB | 1.19 dB | missing |
| AFTER3: AFTER2 and a white `noise` layer on a second lane (0 at 0.8 s, 1 at 2.0 s, 0 at 3.0 s) | 2 (4 + 3) | 1.12 dB | 3.0 dB | 1.20 dB | 2.9 dB RMS |

Both pitches give the same errors within 0.02 dB (the snapshots taken at C3 played at G4). What is lost: the formant's own shape between the snapshots (a straight lane puts H4 up to 5.8 dB early mid-gesture; 4 points bring it to 3 dB); the breath's band (the white layer is flat, 14 dB too loud at 0.8 kHz and at 9.4 kHz where the original's band falls); the swell's curve (a squared rise drawn with straight segments); and the faint constant air under the note (about $-75$ dB). The hand-set BEFORE never had harmonics 5 to 8 and drops the third harmonic to `off` where the original keeps it at $-13$ dB. Nobody has listened: the kit writes `enth audition` clips (ORIGINAL, BEFORE, AFTER; ORIGINAL, AFTER, AFTER2; ORIGINAL, AFTER2, AFTER3) at both pitches.

## Inharmonic tones: the partial bank (built 2026-12-15, lane SNP)

The glass tone of the backlog needs partials that are not harmonics, each with its own decay; a single-cycle table cannot hold them. The hidden [`partials`](partials.md) module is that bank: 16 sine partials per voice with a free ratio, level and decay each, plus `stretch`, `decay_tilt` and `detune`, set as lists like the spectra here (`partials1.ratios`, `.levels`, `.decays`). `enth spectrum FILE@START --partials` reads a sound's strongest peaks into it. Its comparison kit (a wine glass and a small handbell against the best `spectrum` approximations) is in [partials.md](partials.md#the-comparison-kit-a-wine-glass-and-a-small-handbell).

## Ensembles: the PADsynth pad (built 2026-12-15, lane PAD)

A `spectrum` note is one still tone: every harmonic a single line. A choir or a string section is many voices a few cents apart, which unison copies imitate with a regular beating. The hidden [`pad`](pad.md) module takes the same profiles (its A and B are `spectrum`'s 48 levels and three macros at the same indices, set as the same lists: `pad1.a`, `pad1.b`; `enth spectrum FILE@START --into pad1.a` fills one) and spreads each harmonic into a narrow band of random-phase noise (`width` in cents), baked into long looping tables at plan-compile time: one voice per note that sounds like an ensemble, in stereo, with a level-flat `morph` like this one's. So the three relate as: `spectrum` for a still harmonic tone (and its fast, cheap morph), `pad` for the same profile as an ensemble, [`partials`](partials.md) for partials off the harmonics. A `spectrum` patch moves to a `pad` by copying the levels (`enth get … spectrum1.a`, then `set pad1.a`); the two kits compare them in [pad.md](pad.md#the-comparison-kit-contentpad).

## Parameters

The table, generated from `crates/enth-patch/src/catalogue/spectrum.rs` by `cargo test -p enth-patch --test catalogue -- --ignored --nocapture print_reserved_markdown`:

### `spectrum` — Spectrum oscillator (generators, ids `spectrum1`, `spectrum2`…; 60 parameters)

| Key | Unit | Range | Scale | Default | Flags | Tier | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `morph` | percent | 0% … 100% | linear | 0% | mod, auto | basic | Where between the two spectra to play: 0 % is A, 100 % is B; every harmonic fades between its two levels at a steady loudness. |
| `semi` | semitones | -48st … +48st | linear | 0st | mod, auto | basic | Transposition in semitones from the played note. |
| `fine` | cents | -100ct … +100ct | linear | 0ct | mod, auto | basic | Fine tuning in cents; against another oscillator a few cents make it beat. |
| `level` | percent | 0% … 100% | linear | 100% | mod, auto | basic | Output level into the voice, as a linear percentage. |
| `tilt` | db | -12dB … 12dB | linear | 0dB | structural | intermediate | Tilts both spectra by this many dB per octave above the fundamental: negative is darker, positive brighter. |
| `odd_even` | percent | -100% … 100% | linear | 0% | structural | intermediate | Thins out one family of harmonics in both spectra: toward -100 % the even ones fade (hollow, clarinet-like), toward +100 % the odd ones above the fundamental (an octave-up, organ-like sound). |
| `formant` | none | 1 … 24 | log | 6 | structural | intermediate | The harmonic the formant bump is centred on (it moves with the note); formant gain sets how strong it is. |
| `formant_gain` | db | -24dB … 24dB | linear | 0dB | structural | intermediate | Boosts (or cuts) the harmonics around formant by up to this many dB in both spectra, half an octave wide: a vocal or nasal resonance. |
| `phases` | none | `sine`, `soft` | enum | sine | structural | advanced | The fixed phase of every harmonic: sine (a saw's spectrum gives a saw) or soft (no sharp peak, louder when many harmonics are strong). |
| `phase_mode` | none | `free`, `reset`, `seeded` | enum | free | auto | advanced | How each note's start phase is chosen: free (random per render seed), reset (the phase knob, the same every note) or seeded (from seed). |
| `phase` | degrees | 0deg … 360deg | linear | 0deg | auto, periodic | advanced | The start phase in reset mode. |
| `seed` | none | 0 … 65535 | int | 0 |  | advanced | The random seed used in seeded phase mode; part of the patch, unlike the render seed. |
| `a1` | db | -60dB … 0dB | linear | 0dB | structural | advanced | Spectrum A's fundamental, in dB; -60 dB is off. Levels are relative: each spectrum is played at the same loudness. |
| `a2` | db | -60dB … 0dB | linear | -6dB | structural | advanced | Spectrum A's harmonic 2 (2× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a3` | db | -60dB … 0dB | linear | -9.5dB | structural | advanced | Spectrum A's harmonic 3 (3× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a4` | db | -60dB … 0dB | linear | -12dB | structural | advanced | Spectrum A's harmonic 4 (4× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a5` | db | -60dB … 0dB | linear | -14dB | structural | advanced | Spectrum A's harmonic 5 (5× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a6` | db | -60dB … 0dB | linear | -15.6dB | structural | advanced | Spectrum A's harmonic 6 (6× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a7` | db | -60dB … 0dB | linear | -16.9dB | structural | advanced | Spectrum A's harmonic 7 (7× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a8` | db | -60dB … 0dB | linear | -18.1dB | structural | advanced | Spectrum A's harmonic 8 (8× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a9` | db | -60dB … 0dB | linear | -19.1dB | structural | advanced | Spectrum A's harmonic 9 (9× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a10` | db | -60dB … 0dB | linear | -20dB | structural | advanced | Spectrum A's harmonic 10 (10× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a11` | db | -60dB … 0dB | linear | -20.8dB | structural | advanced | Spectrum A's harmonic 11 (11× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a12` | db | -60dB … 0dB | linear | -21.6dB | structural | advanced | Spectrum A's harmonic 12 (12× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a13` | db | -60dB … 0dB | linear | -22.3dB | structural | advanced | Spectrum A's harmonic 13 (13× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a14` | db | -60dB … 0dB | linear | -22.9dB | structural | advanced | Spectrum A's harmonic 14 (14× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a15` | db | -60dB … 0dB | linear | -23.5dB | structural | advanced | Spectrum A's harmonic 15 (15× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a16` | db | -60dB … 0dB | linear | -24.1dB | structural | advanced | Spectrum A's harmonic 16 (16× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a17` | db | -60dB … 0dB | linear | -24.6dB | structural | advanced | Spectrum A's harmonic 17 (17× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a18` | db | -60dB … 0dB | linear | -25.1dB | structural | advanced | Spectrum A's harmonic 18 (18× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a19` | db | -60dB … 0dB | linear | -25.6dB | structural | advanced | Spectrum A's harmonic 19 (19× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a20` | db | -60dB … 0dB | linear | -26dB | structural | advanced | Spectrum A's harmonic 20 (20× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a21` | db | -60dB … 0dB | linear | -26.4dB | structural | advanced | Spectrum A's harmonic 21 (21× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a22` | db | -60dB … 0dB | linear | -26.8dB | structural | advanced | Spectrum A's harmonic 22 (22× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a23` | db | -60dB … 0dB | linear | -27.2dB | structural | advanced | Spectrum A's harmonic 23 (23× the note's frequency), in dB relative to the others; -60 dB is off. |
| `a24` | db | -60dB … 0dB | linear | -27.6dB | structural | advanced | Spectrum A's harmonic 24 (24× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b1` | db | -60dB … 0dB | linear | 0dB | structural | advanced | Spectrum B's fundamental, in dB; -60 dB is off. Levels are relative: each spectrum is played at the same loudness. |
| `b2` | db | -60dB … 0dB | linear | -60dB | structural | advanced | Spectrum B's harmonic 2 (2× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b3` | db | -60dB … 0dB | linear | -9.5dB | structural | advanced | Spectrum B's harmonic 3 (3× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b4` | db | -60dB … 0dB | linear | -60dB | structural | advanced | Spectrum B's harmonic 4 (4× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b5` | db | -60dB … 0dB | linear | -14dB | structural | advanced | Spectrum B's harmonic 5 (5× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b6` | db | -60dB … 0dB | linear | -60dB | structural | advanced | Spectrum B's harmonic 6 (6× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b7` | db | -60dB … 0dB | linear | -16.9dB | structural | advanced | Spectrum B's harmonic 7 (7× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b8` | db | -60dB … 0dB | linear | -60dB | structural | advanced | Spectrum B's harmonic 8 (8× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b9` | db | -60dB … 0dB | linear | -19.1dB | structural | advanced | Spectrum B's harmonic 9 (9× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b10` | db | -60dB … 0dB | linear | -60dB | structural | advanced | Spectrum B's harmonic 10 (10× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b11` | db | -60dB … 0dB | linear | -20.8dB | structural | advanced | Spectrum B's harmonic 11 (11× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b12` | db | -60dB … 0dB | linear | -60dB | structural | advanced | Spectrum B's harmonic 12 (12× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b13` | db | -60dB … 0dB | linear | -22.3dB | structural | advanced | Spectrum B's harmonic 13 (13× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b14` | db | -60dB … 0dB | linear | -60dB | structural | advanced | Spectrum B's harmonic 14 (14× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b15` | db | -60dB … 0dB | linear | -23.5dB | structural | advanced | Spectrum B's harmonic 15 (15× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b16` | db | -60dB … 0dB | linear | -60dB | structural | advanced | Spectrum B's harmonic 16 (16× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b17` | db | -60dB … 0dB | linear | -24.6dB | structural | advanced | Spectrum B's harmonic 17 (17× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b18` | db | -60dB … 0dB | linear | -60dB | structural | advanced | Spectrum B's harmonic 18 (18× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b19` | db | -60dB … 0dB | linear | -25.6dB | structural | advanced | Spectrum B's harmonic 19 (19× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b20` | db | -60dB … 0dB | linear | -60dB | structural | advanced | Spectrum B's harmonic 20 (20× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b21` | db | -60dB … 0dB | linear | -26.4dB | structural | advanced | Spectrum B's harmonic 21 (21× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b22` | db | -60dB … 0dB | linear | -60dB | structural | advanced | Spectrum B's harmonic 22 (22× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b23` | db | -60dB … 0dB | linear | -27.2dB | structural | advanced | Spectrum B's harmonic 23 (23× the note's frequency), in dB relative to the others; -60 dB is off. |
| `b24` | db | -60dB … 0dB | linear | -60dB | structural | advanced | Spectrum B's harmonic 24 (24× the note's frequency), in dB relative to the others; -60 dB is off. |
