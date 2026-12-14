# Glottal source (`glottis`; `enth-dsp::glottis`, `enth-engine::modules::glottis`)

- **Status: implemented and hidden (lane GLO, 2026-12-15).** Nobody has listened to it yet: every claim below is a measurement.
- Kind `glottis`, discriminant 24 (appended after S2a's kinds, lane VOX's `vocal` (18), lane WID's three (19–21), lane SPC's `spectrum` (22) and lane SAF's `safety` (23)), section `generators`, id prefix `glottis` (glottis1, glottis2…), rate voice, 13 parameters. **Hidden**: patches, the engine and every CLI command accept it by key and address; `enth modules`, the near-miss suggestions, the generator, the answer code and the editor's Add menu leave it out until a listing lane gives it an answer-code row, a lesson and a guide page.
- A voiced source for the [`vocal`](vocal.md) filter: the glottal pulse of the LF model (Fant, Liljencrants and Lin 1985) shaped by one control, Fant's `Rd` (pressed to breathy), with a spectral tilt (Klatt's `TL`), noise that pulses with the glottal cycle, and slight seeded cycle irregularity (Klatt's flutter, jitter and shimmer).
- Sources: none ported; written from the papers' equations (References). The research behind it is `_local/research/2026-12-14-18-vocal-and-formant-synthesis.md` (local, not in the repo).

## From the CLI

```sh
enth params glottis                                   # the 13 parameters (the kind is hidden, not unknown)
enth apply voice.patch.json --ops '[
  {"set": "osc1.level", "to": "0%"},
  {"add": "glottis", "params": {"rd": 1.0, "breath": "2%", "flutter": "25%", "jitter": "0.5%", "shimmer": "0.3dB"}},
  {"add": "vocal", "params": {"f1": "730Hz", "f2": "1.09kHz", "f3": "2.44kHz", "bandwidth": "speech"}},
  {"add": "mseg", "id": "mseg1"},
  {"route": "mseg1 -> glottis1.rd", "depth": "30%"}
]'
enth render voice.patch.json --note G3 --out voice.wav
```

`get`, `set`, `route` and `audition` take `glottis1.<key>` like any kind's (`crates/enth-cli/tests/glottis.rs`). The comparison kit (`content/glo/`) has twenty patches to start from.

## What it plays

**The pulse.** The LF model's flow derivative over one period (`T0 = 1`, `Ee = 1`, the return phase ending at the period's end): an exponentially growing sinusoid `E0·e^(αt)·sin(πt/Tp)` up to the closure `Te`, then the return phase `−(e^(−ε(t−Te)) − e^(−ε(1−Te)))/(εTa)`. `Tp`, `Te` and `Ta` come from `Rd` through Fant's regressions (1995, p. 122, Eqs. 2–4, read from the paper): `Ra = (−1 + 4.8 Rd)/100`, `Rk = (22.4 + 11.8 Rd)/100`, and `Rg` from Eq. 4, `Rd = (0.5 + 1.2 Rk)(Rk/(4 Rg) + Ra)/0.11`, solved for it (Fant's advice, so the three agree with the model). `ε` is Newton's from `1/Ta`; `α` balances the flow (it returns to zero each period) by bisection, one sign change on `[−50, 100]` for every `Rd` in the range. At `Rd` 0.3 the open quotient is 0.35 and the return phase 0.4 % of the period; at 1.0, 0.65 and 3.8 %; at 2.7, 0.79 and 12 %. Pressed voices close sharply and stay closed; breathy ones never quite close (the model's `Tc = T0`).

**The table.** Each harmonic is the closed-form integral `C_k = ∫ E(t)e^(−2πikt) dt` (an exponential times a sinusoid on each phase; `f64`, the pinned `libm`), for `k` = 1…256, so the band-limited pulse is exact: no sampling, no FFT. 25 frames at `Rd = 0.3·9^(f/24)` (log-spaced over 0.3–2.7) go through the spectral compiler ([spectral.md](spectral.md)) into `wt`'s layout (9 mip levels, Hermite read).

- **Closure-aligned.** Each frame is shifted so its closure (the sharp negative peak, where the highs come from) sits at phase 0.75. The voice cross-fades linearly between neighbouring frames; unaligned, the closure moves with `Rd` and the cross-fade cancels the high harmonics (20–35 dB wrong half way between frames, measured in the prototype); aligned, half way between two of the 25 frames every one of the first 100 harmonics within 50 dB of the strongest is within 0.63 dB of the exact pulse at that `Rd`, and the level within 0.043 dB. Phase 0 then falls in the closed phase, so a note started at phase 0 starts quietly.
- **Level.** From `Rd` 1 up every frame has the power of the `Rd` 1 pulse with `Ee = 1` (−9.73 dBFS RMS); below it `Ee` stays 1, so the pressed end is up to 5.94 dB lower in power (at the same peak: a pressed pulse is a spike) and its brighter spectrum makes up part of that in loudness. The tables' largest sample is 0.997.
- **One table per process**, shared (`OnceLock`, as `wt`'s built-in tables): it depends on no parameter. 2,063,600 bytes (25 frames × 20,507 floats, plus 25 flow envelopes of 129); built in 99 ms (release, one thread, median of 9 on a loaded laptop; a scratch program outside the repo, since core crates read no clock) by the first `glottis` a process prepares, at plan compile, off the audio thread. Pinned: `Table::fingerprint()` = `0xd5ea4e39ff4a0e84` (`enth-dsp`'s test; every step is `f64` with the pinned `libm` in a fixed order, so the bits are the same on every target).

**The source's spectrum by `Rd`** (the `Ee = 1` pulse, from the coefficients; a saw for comparison):

| `Rd` | H1−H2, dB | H1−H4, dB | Slope over harmonics 2–32, dB/oct | Crest factor |
| --- | --- | --- | --- | --- |
| 0.3 | −4.0 | −2.4 | −6.2 | 6.0 |
| 0.5 | −2.0 | +3.9 | −8.8 | 4.5 |
| 0.7 | +0.3 | +8.2 | −10.1 | 3.8 |
| 1.0 | +3.8 | +14.1 | −11.0 | 3.1 |
| 1.3 | +7.3 | +17.7 | −11.5 | 2.6 |
| 2.0 | +13.5 | +23.0 | −11.9 | 2.0 |
| 2.7 | +19.3 | +27.7 | −12.3 | 1.7 |
| saw | +6.0 | +12.0 | −6.0 | 1.7 |

So `rd` 0.4–0.5 is about as bright as a saw, and from modal up the source falls 11–12 dB per octave: the classic −12 dB/oct glottal source (with the lips' +6 dB already in, as the flow derivative). Through the engine at the frames' own `Rd` (0.3, 0.9, 2.7) harmonics 2–12 match the closed form to 0.000 dB (`enth-engine`'s `tests/glottis.rs`). There is no open-quotient control: `rd` and `tilt` together move H1−H2 (the low end) and H1−A3 (the top) independently, which is what the open quotient and `TL` do in Klatt and Klatt (1990).

**Per sample** the voice reads the table at its phase (the frame position ramped from the previous segment's `rd` to this one's, the mip level from the pitch with the jitter's largest step allowed for, cross-faded over a segment when it changes, as in `wt`), times the shimmer gain, through the tilt, plus the breath. Only `+ − ×` and comparisons; `libm` runs per segment (the flutter's three `sinf`) and per cycle (the shimmer's `expf`).

- **Tilt** (`tilt`, Klatt and Klatt's `TL`): the one-pole low-pass `y = x + a·(y₁ − x)` whose gain at 3 kHz is `TL` dB below its gain at DC (`a` the smaller root of `(1 − G)a² − 2(1 − G cos ω)a + (1 − G) = 0`, `G = 10^(−TL/10)`); `TL` 0 is `a = 0`, the identity. Its corner sits near `3 kHz/√(10^(TL/10) − 1)`: up to 12 dB the fundamental moves less than 0.25 dB at 187.5 Hz, at 24 dB it loses 3 dB (measured through the engine, both to the closed form).
- **Breath** (`breath`, `breath_pulse`): white noise (`noise`'s xorshift32) times `(1 − d) + d·U(φ)/U_max`, where `U` is the glottal flow of the same frame (a 128-point table per frame, aligned like the pulse) and `d` the pulse depth: 0 % a steady hiss, 50 % Klatt's half-and-half (the noise's amplitude halves where the glottis is shut: 6.0 dB between the loudest and quietest sixteenth of the cycle), 100 % noise only while the glottis is open (76 dB). The envelope is divided by its RMS over the cycle, so `breath` alone sets the power: 10 % is a `noise` generator at 10 % (measured to 0.01 dB at every depth).
- **Flutter** (Klatt and Klatt 1990): the pitch times `1 + FL/5000·(sin 2π·12.7t + sin 2π·7.1t + sin 2π·4.7t)` with the three phases drawn per note, evaluated at each segment's end and ramped across it: 25 % is 10.6 cents RMS, 26 cents peak.
- **Jitter**: each cycle (closure to closure) gets its own period factor `1 + σx`, drawn at the closure that starts it; `x` is a sum of four uniforms scaled to unit variance (bounded at ±3.46 σ). `σ = jitter/c` with `c = E|x₁ − x₂|` = 1.13561 (the Irwin–Hall integral; a test draws it), so the parameter is the **local jitter** as Praat measures it (the mean change between consecutive periods over the mean period): 1 % measures 1.04 % on the rendered pulse.
- **Shimmer**: each closure gets a gain `e^(σx)`, `σ = shimmer_dB/(8.686·c)`, so the parameter is the **local shimmer in dB**; the gain moves linearly from one closure's to the next across the cycle, so it never steps: 0.4 dB measures 0.39 dB.
- **Seeds.** Four streams per note from the note's seed (`derive(seed, 1…4)`): the flutter phases, the periods, the gains and the breath. The breath is drawn every sample whatever its level and the periods and gains at every closure whatever their spreads, so no setting shifts another stream: the voice with breath is the voice without it plus the noise, sample for sample (the test compares the streams' states), which is what the kit's noise-to-harmonic measurement relies on. `phase_mode` picks the seed as it picks the phase: free and reset draw from the voice seed (the render seed), seeded from `seed` (the same in every render).

## Settings

Defaults play a plain modal pulse (`rd` 1; no tilt, breath or irregularity; rule 3). Voice-like starting values, the kit's: `rd` 1, `breath` 2 % at `breath_pulse` 50 %, `flutter` 25 %, `jitter` 0.5 %, `shimmer` 0.3 dB, and 5.5 Hz vibrato on `fine` from an LFO (depth 6 %). Healthy voices measure about 0.2–1 % local jitter and 0.1–0.35 dB local shimmer; more sounds rough. `rd` about 0.5 is a pressed or belted voice, 1 modal, 1.5–2.7 breathy (Fant's "normal range" ends at 2.7; above it the voice turns into an abducted offset, not modelled).

## With `vocal`

`glottis` is a generator and `vocal` a voice effect, so a patch plays one into the other: the glottis makes the voicing and its own air, the filter the vowel, its aspiration and the consonant.

- **Which breath.** `glottis.breath` is the air leaking through a voicing glottis: it pulses with the cycle and only sounds while the glottis plays (its `level` scales it). `vocal.breath` is unvoiced air through the formants: an [h] before a vowel, a whisper, the aspiration after a voiceless stop. The kit's "you" keeps VOX's `vocal.breath` onset and adds `glottis.breath` during the first 300 ms of voicing.
- **Onset recipes** (MSEGs; `content/glo/patches/onset-*`): breathy ([h] then voicing): `vocal.breath` up for 80 ms, the voicing in with `rd` 2.4 and `breath` +18 %, both easing to modal by 300 ms; soft: the level up over 60 ms while `rd` falls from 1.8 to 1 and `breath` from 12 to 2 %; hard (glottal): full level in 10 ms with `rd` 0.4 relaxing by 120 ms. Measured in the first 150 ms of voicing: noise against voice +2.5 / −18.9 / −29.4 dB, H1−H2 +1.7 / −4.8 / −9.6 dB.
- **Voiced consonants.** A voice bar at 30 % `level` with `rd` about 0.7 under `vocal.consonant` (the kit's "there").
- **Nasals ([n], [m])** with existing modules: lower F1 to about 270 Hz (the murmur's low resonance) and the voicing by about 9 dB, and add an `svf` in notch mode after the `vocal`, parked at 20 kHz, that the consonant's MSEG brings to the nasal zero (about 1.6 kHz for [n], 0.75–1.25 kHz for [m]; Fujimura 1962) with `resonance` about 30 %. In the kit's "I know" the notch takes the 1.3–2.0 kHz band in [n] 12 dB further down (31.6 against 19.3 dB below the [ɪ]) at the same level. A real nasal adds a pole-zero pair (Klatt's FNP/FNZ) in the cascade itself; if the notch is not heard as nasal, that is a `vocal` structure option for later, not a source parameter.
- **High notes.** At G4 the [u]'s F1 (320 Hz) is below the fundamental (392 Hz). A `key` → `vocal1.f1` route at 100 % raises F1 by a third of an octave per octave of pitch (`key` is `(note − 60)/120`, `f1`'s range 3.3 octaves), 0 at C4: 366 Hz at G4, still below f0. Sopranos tune F1 to f0 (Joliveau, Smith and Wolfe 2004); that needs a steeper map than one route gives (duplicate routes are refused), so for now set F1 at or above the sung note for high vowels, or a later `vocal` option could track f0 directly. Measured at G4 (kit, "keyf1"): H1−H2 moves +4.1 dB in "you" and −7.0 / −7.9 dB in "there" and "I know".
- **Levels.** The glottis peaks 2–9 dB lower than a saw at the same `level` through `vocal` (a peak-normalised pulse with less power); level-match when comparing.

## The comparison kit

`content/glo/` (its README has the commands and the full table): "you", "there" and "I know" at C3 and G4, and "you" on a bent phrase, each as lane VOX's saw into `vocal` (parallel and cascade; the "you" pair is VOX's own kit, bit for bit) against the glottis into the same `vocal` with the same envelopes, formant tracks and consonants. Variants: `key` → `f1` at G4, a nasal notch for "I know", three onset recipes. `blind.py --seed N` writes each set as neutral copies (A, B, …) in a shuffled order with one level-matched `enth audition` per set and a separate `KEY.md`; `measure.py` reports the tilt, the noise over the glottal cycle, the pitch statistics, the low harmonics, the onset and the [n].

**Nobody has listened yet.** Measured:

- **A steeper source**: −10.2 to −10.7 dB/oct over harmonics 2–32 against the saw's −5.7 to −6.1, so H1−A3 rises 7.8–11.5 dB at C3 through the same filter.
- **Irregularity**: 16 cents RMS with the vibrato (8.6 for the saw's vibrato alone), 13 cents without it; local jitter 0.54 % and shimmer 0.28 dB (the saw measures 0.16 % and 0.43 dB: the measurement's floor).
- **The breath pulses 5.8–6.0 dB over the cycle at the source, 0.3–3.8 dB after the formants**: the resonators ring across the cycle, and in "you" `vocal.breath` dominates the sustain's noise.
- **At G4** the cascade keeps the fundamental the strongest harmonic in every word (H2 11–15 dB down), as with the saw.

## Cost

The table: 2.06 MB, 99 ms once per process (above). Playing, in callgrind instructions per voice-sample over the base patch (lane SAF's cost table, [cost.md](cost.md): 16 voices holding a chord for 1 s at 48 kHz; the last two cases measured once with temporary cases, not kept in the bench):

| Case | Per voice-sample | Against `wt` |
| --- | --- | --- |
| `glottis` at its defaults (the cost case; limit 175,792,000 instructions) | 159.2 | `wt` at its defaults 97.9, `spectrum` 96.1 |
| the kit's setting: breath 2 %, flutter 25 %, jitter 0.5 %, shimmer 0.3 dB, tilt 6 dB | 237.9 | |
| the same with an LFO on `rd` (20 %) | 275.6 | `wt` with an LFO on `position` (20 %): 174.0 |

About 1.6 times `wt`'s: the default `rd` lies between two frames, so every sample reads two (`wt` at position 0 reads one), and the breath noise is drawn every sample even when silent (so that a setting never shifts a stream). The kit's setting adds 79 per voice-sample, most of it the breath's envelope read while `breath` is above 0 (the flutter is three `sinf` per segment, the jitter and shimmer draws one each per cycle; not measured apart). A moving `rd` looks its frame pair up once per segment while the position stays between two frames (without that, 424 per voice-sample; the same bits either way). Per frame at 16 voices the defaults cost 2,548 instructions, 21 % of G1's whole budget (12,000).

## Tests and goldens

- `enth-dsp` (`glottis/tests.rs`, 15): Fant's regressions and the model's constraints, the closed-form coefficients against a 2¹⁷-point numerical integral (to 1e-6 of H1), the frames' cross-fade error, the table's size, level, closure and pinned fingerprint, aliasing (worst −93.1 dB, keys 36–91 at `Rd` 0.3, 1, 2.7; `alias::Measure::REPORT_02`), determinism and the breath's independence, the breath's envelope and power, the jitter, shimmer and flutter statistics, the tilt's closed form and bypass, `rd` sweeps without a step larger than the still pulses' own.
- `enth-engine` (`tests/glottis.rs`, 8): harmonics against the closed form, the tilt at 3 kHz and at the fundamental, the phase modes' seeds, a routed `rd` (no step beyond the still pulses', 6.3 dB of level range over the whole sweep), two modules and host-block independence, a 40 s tail with no subnormals, the same bits under every FTZ mode, no allocation with every control routed. `tests/reserved_kinds.rs` renders it with the other hidden kinds.
- `enth-cli` (`tests/glottis.rs`): `params`, `apply`, `get`, `render`, `audition` by key; hidden from `modules` and suggestions.
- Goldens: `glottis-rd` (`rd` swept pressed → breathy → pressed by an MSEG, tilt 6 dB: the tables, the cross-fade, the mip levels, the tilt) and `glottis-alive` (every irregularity and the breath, seeded, into a cascade `vocal`, two overlapping notes: the four streams per note and the closure-time draws). No other golden moved.

## Behaviour other lanes must know

- **Hidden**: no answer-code row (the encoder refuses a patch with one), no layout slot, never drawn by the generator, never proposed by a model. The S2b scorer gives it its own pass among the generators and no family link yet (`osc` ~ `glottis` would share the tuning, level and phase keys: the listing lane's call). The coach names it for pitch, brightness, noisiness and beating, and a route into `rd`, `tilt`, `breath` or `breath_pulse` as a sweep or brightness change.
- **Mono**: a generator has no right-channel twin, so in a stereo plan both channels get the same voice and breath; `vocal`'s own noise still differs per channel (vocal.md).
- **A voice start** restarts the phase, the tilt's state and the four streams from the note's seed; a structural recompile (`copy_state_from`) carries them over.
- **The editor** shows the generic card (knobs from the catalogue, no picture) with short labels (`Semi`, `Pulse`, `Start`, `Phase`) in `present.rs`; not in the Add menu while hidden.

## What it leaves out

- **An abducted voice above `Rd` 2.7** (Fant's "abducted termination", 2.7–5): the regressions stop at 2.7.
- **Source-tract interaction** (the skewing of the flow by the tract's load, ripple from F1 during the open phase): the source is computed alone.
- **Voicing that follows the formants' pitch** (F1 tuning) and a **nasal pole-zero pair** inside `vocal`'s cascade: see "With `vocal`".
- **Diplophonia, vocal fry and subharmonics** (alternating periods or amplitudes): jitter and shimmer are independent per cycle. A later `fry` option could alternate them.
- **An open-quotient control**: `rd` with `tilt` covers its acoustic effects (above).

## Listing it

What a listing lane needs: a blind listening verdict on the kit (`content/glo/`), an answer-code row (13 parameters, so it fits; `rd` log-scaled 0.3–2.7), a lesson and a guide page. Its cost case is in `benches/cost.rs`. Its number (24) is the next free one at its merge; nothing persisted holds it.

## Files

- `crates/enth-dsp/src/glottis.rs` (the model, the table, the voice) and `glottis/tests.rs`.
- `crates/enth-patch/src/catalogue/glottis.rs` (the parameter table).
- `crates/enth-engine/src/modules/glottis.rs` (the module), `tests/glottis.rs`.
- `content/glo/` (the kit: `make_kit.py`, `patches/`, `phrase.perf.json`, `blind.py`, `measure.py`, README).

## References

- G. Fant, J. Liljencrants and Q. Lin, "A four-parameter model of glottal flow", STL-QPSR 26(4), 1985, 1–13.
- G. Fant, "The LF-model revisited. Transformations and frequency domain analysis", STL-QPSR 36(2–3), 1995, 119–156 (Eqs. 1–4 and Fig. 1, pp. 121–122).
- D. H. Klatt, "Software for a cascade/parallel formant synthesizer", JASA 67(3), 1980, 971–995.
- D. H. Klatt and L. C. Klatt, "Analysis, synthesis, and perception of voice quality variations among female and male talkers", JASA 87(2), 1990, 820–857 (flutter, `TL`, the aspiration's modulation by the voicing).
- O. Fujimura, "Analysis of nasal consonants", JASA 34(12), 1962, 1865–1875.
- E. Joliveau, J. Smith and J. Wolfe, "Tract resonances in soprano singing", Nature 427, 2004, 116.
- P. Boersma and D. Weenink, Praat's voice report (local jitter, local shimmer in dB): the definitions only.

## Parameters

### `glottis` — Glottal source (generators, ids `glottis1`, `glottis2`…; 13 parameters)

| Key | Unit | Range | Scale | Default | Flags | Tier | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `rd` | none | 0.3 … 2.7 | log | 1 | mod, auto | basic | The voice's shape, from pressed (0.3: bright, tense) through modal (about 1) to breathy (2.7: soft, dark, the fundamental strong). |
| `semi` | semitones | -48st … +48st | linear | 0st | mod, auto | basic | Transposition in semitones from the played note. |
| `fine` | cents | -100ct … +100ct | linear | 0ct | mod, auto | basic | Fine tuning in cents; against another oscillator a few cents make it beat. |
| `level` | percent | 0% … 100% | linear | 100% | mod, auto | basic | Output level into the voice, as a linear percentage. |
| `tilt` | db | 0dB … 40dB | linear | 0dB | mod, auto | intermediate | Darkens the voice by this many dB at 3 kHz with a gentle slope; up to about 12 dB the low harmonics stay as rd set them. |
| `breath` | percent | 0% … 100% | linear | 0% | mod, auto | basic | Air in the voice: noise that pulses with each cycle, as through a breathy glottis; 10 % is as loud as a noise generator at 10 %. |
| `breath_pulse` | percent | 0% … 100% | linear | 50% | mod, auto | intermediate | How much the breath follows the voice's cycles: 0 % a steady hiss, 100 % noise only while the glottis is open. |
| `flutter` | percent | 0% … 100% | linear | 0% | mod, auto | intermediate | A slow, irregular pitch wobble, as in a held human note (Klatt's flutter): 25 % is about 11 cents. |
| `jitter` | percent | 0% … 5% | linear | 0% | mod, auto | advanced | How much each cycle's length differs from the last, as a percentage of the period (local jitter): healthy voices measure about 0.2 to 1 %, rough ones more. |
| `shimmer` | db | 0dB … 3dB | linear | 0dB | mod, auto | advanced | How much each cycle's loudness differs from the last, in dB (local shimmer): healthy voices measure about 0.1 to 0.35 dB. |
| `phase_mode` | none | `free`, `reset`, `seeded` | enum | free | auto | advanced | How each note's start phase and irregularity are chosen: free (random per render seed), reset (the phase knob, the same start every note) or seeded (all of it from seed). |
| `phase` | degrees | 0deg … 360deg | linear | 0deg | auto, periodic | advanced | The start phase in reset mode; 0 is where the glottis is closed, so a note starts quietly. |
| `seed` | none | 0 … 65535 | int | 0 |  | advanced | The random seed used in seeded phase mode; part of the patch, unlike the render seed. |

