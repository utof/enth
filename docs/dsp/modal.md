# Modal resonator (`modal`; `enth-engine::modules::modal`)

- **Status: implemented and hidden (lane RES, 2026-12-15).** Nobody has listened to it yet: every claim below is a measurement.
- Kind `modal`, discriminant 26 (appended after lane SNP's `partials`, 25), section `voice_fx`, id prefix `modal` (modal1, modal2…), rate voice, 57 parameters. **Hidden**: patches, the engine and every CLI command accept it by key and address, and `enth modules`, the near-miss suggestions, the generator, the answer code and the editor's Add menu leave it out until a listing lane gives it an answer-code row, a lesson and a guide page.
- **The editor** (lane UIB): its card draws the bank as a table of ratio, level and decay per mode (drag a cell, or double-click it to type a value), a plot of the modes after `structure` and `position`, and the shapers as knobs (docs/editor.md, "Card bodies").
- A bank of 16 ringing modes per voice that **the voice's own sound strikes**: whatever the generators make (a `noise` burst, an oscillator's first millisecond) enters the bank, and each mode rings at its own **ratio** to the note (0.25 to 32), **level** and **decay** (the time to fall 60 dB). Four of Rings' laws shape the bank (`structure`, `brightness`, `damping`, `position`), each at rest by default so the lists ring as written. For mallets, bars, bells, membranes and struck strings: sounds whose modes are not harmonics and die each at its own rate, excited by something other than a click.
- **Its lists are `partials`' own**, index for index ([partials.md](partials.md)): the same parameters `r1` … `d16` at the same places, set and read as `modal1.ratios`, `.levels`, `.decays`, and filled from a recording by `enth spectrum FILE@START --partials modal1`. A click into the bank rings exactly as a `partials` bank with the same lists plays (measured below), so a reading fills either.
- Sources: the kernel is Mathews and Smith's phasor filter (textbook; no code ported). Four shaping laws are **ported from Mutable Instruments' Rings** (MIT; [provenance](#provenance)). The published mode ratios in the kit are data with their sources. The research behind the work is `_local/research/2026-12-14-18-samples-grains-and-resonators.md`, sections 3, 4 and 8 (local, not in the repo).
- **In the editor** (lane UIC): a sound file dropped on the table sets its ratios, levels and decays as `enth spectrum FILE --partials modal1` does, one undo step ([editor.md](../editor.md#sound-files-lane-uic)).

## From the CLI

```sh
enth new --template init --out bar.patch.json
enth apply bar.patch.json --ops '[
  {"set": "osc1.level", "to": "0%"},
  {"add": "noise", "id": "noise1"},
  {"add": "modal", "id": "modal1", "params": {"strike": "2ms", "gain": "-24dB"}},
  {"set": "env1.attack", "to": 0}, {"set": "env1.sustain", "to": 100}, {"set": "env1.release", "to": "3s"},
  {"set": "modal1.ratios", "to": "1 2.756 5.404 8.933 13.344"},
  {"set": "modal1.levels", "to": "0 -6 -10 -14 -18"},
  {"set": "modal1.decays", "to": "3s 1.5s 800ms 400ms 250ms"}
]'
enth apply bar.patch.json --set modal1.structure=20% --set 'modal1.levels=0 -3'   # --set: spaces inside a list
enth get bar.patch.json modal1.ratios modal1.decays modal1.strike
enth apply bar.patch.json --ops '[{"add": "lfo", "id": "lfo1"}, {"route": "lfo1 -> modal1.damping", "depth": "10%"}]'
enth render bar.patch.json --note C5 --hold 2.5s --dur 3s --out bar.wav
enth audition bar.patch.json --note C5 --hold 2.5s --dur 3s --out clips
enth spectrum bell.wav@0 --partials modal1 --decay-at 0.5    # a recording's modes as this bank's lists
enth params modal                                             # the 57 parameters
```

- **By key and address only.** `{"add": "modal"}` (or `"kind": "modal"` in a patch file) adds one; every parameter is `modal1.<key>`; the nine controls except `keytrack` and `strike` take routes from any voice source. `enth modules` does not list it.
- **The lists** behave as `partials`' do: up to 16 entries, the modes after a list at their rest value (ratio `k`, level off, decay 60 s), `enth get` prints them back with the trailing rest values left out, and each value is a parameter of its own (`modal1.r3`).
- **From a recording:** `enth spectrum FILE@START --partials modal1` prints the three lists, their ops and `--set` strings, and a hint whose add op is `{"add": "modal", "id": "modal1"}` (an id with the `modal` prefix names this kind; any other id names `partials`, as before). The ratios and decays it reads ring back exactly (the CLI test below); the levels ring back coloured by the strike (see "What it does not do").

## What it does

Per voice and 32-sample segment (`crates/enth-engine/src/modules/modal.rs`):

1. **The bank** (shared by all voices, recomputed only when one of the 48 list values changes, in `f64`): mode $k$'s base ratio $\rho_k$, its amplitude $a_k$ (the levels in dB to amplitudes, −60 dB exactly 0, then scaled so $\sum a_k^2 = 1$: the levels are relative, as in `partials`) and its T60 $\tau_k$.
2. **The shape** (per voice, since the four shapers are modulatable; recomputed only when one of them or the bank changed): the ratio $\rho_k s_k$ after Rings' stretch, the radius $r_k = 10^{-3/(\tau_k\, D\, q_k\, f_s)}$ after the damping factor $D$ and Rings' Q loss $q_k$, and the weight $a_k w_k$ after Rings' strike position.
3. **The poles** from the segment's mean pitch $p = \mathrm{midpoint}(p_{\text{prev}}, p_{\text{cur}})$ after `keytrack` ($60 + \kappa (p - 60)$, $\kappa$ = keytrack) and `semi`: $\omega_k = 2\pi f_0 \rho_k s_k / f_s$, stored as $d_k = r_k e^{i\omega_k} - 1$, and the alias fade $\phi_k$ (1 up to $0.40 f_s$, 0 from $0.45 f_s$, linear between). Recomputed only when the pitch or the shape changed, so bends, glide and vibrato move every mode once per segment.
4. **The gains** $g_k = a_k w_k \phi_k G$ ($G$ = `gain` in dB), ramped linearly from the previous segment's end (a fresh voice starts at its value); `mix` likewise.
5. **The strike window** on the bank's input (never on the dry signal): 1 for `strike` ms after each note-on (a new voice or a mono retrigger; a legato note does not strike again), then a linear fall to 0 over 1 ms; at the top of the range (10 s) the window is always open.
6. **The kernel** (`crates/enth-dsp/src/modal.rs`), per sample $n$, for each mode:

$$z_k[n] = z_k[n-1] + d_k\, z_k[n-1] + x[n], \qquad y[n] = (1 - m)\,x_{\text{dry}}[n] + m\, C\!\Big(\sum_k g_k \operatorname{Im} z_k[n]\Big)$$

with $x$ the windowed input, $m$ the mix and $C$ the soft ceiling: the identity for $|u| \le 1$, $1 + t - t^2/4$ for $t = |u| - 1 \in (0, 2)$, and $\pm 2$ beyond ($C^1$, odd; `delay`'s soft clip scaled up). A click $x = \delta$ rings each mode as $g_k r_k^n \sin(n \omega_k)$: a sine from phase 0, at the mode's gain, falling 60 dB in its T60.

**The parameters.** `semi` (±48 st, mod), `keytrack` (0–100 %, default 100: 0 % holds the bank at middle C plus `semi`, a fixed body every note strikes), `strike` (1 ms – 10 s, log, default 1 ms; 10 s means open), `structure` (−100 … +100 %, default 0, mod), `brightness` (0–100 %, default 100, mod), `damping` (0–100 %, default 0, mod), `position` (0–50 %, default 0, mod), `mix` (0–100 %, default 100, mod), `gain` (−80 … +24 dB, default −36, mod), then `r1` … `r16` (default $k$), `l1` … `l16` (default a saw's $-20\log_{10} k$ dB) and `d1` … `d16` (10 ms – 60 s, default $2\,\mathrm{s}/k$, so the default is a struck harmonic bank whose upper modes die sooner). 9 + 48 = 57 of the answer code's 63. None is structural.

### Rings' laws

Ported from `rings/dsp/resonator.cc` and `rings/resources/lookup_tables.py` ([provenance](#provenance)), applied to the lists instead of Rings' harmonic series:

- **Structure → stiffness.** `structure` maps to Rings' STRUCTURE knob $g$: −100 … 0 % to 0 … 0.25, 0 … +100 % to 0.3 … 1 (0 % is exactly no stretch). The stiffness is Rings' table formula: $-(0.25 - g)/4$ below 0.25; 0 up to 0.3; $0.01 \cdot 10^{2.005 (g - 0.3)/0.6} - 0.01$ up to 0.9; $1.5 - \cos(\pi ((g - 0.9)/0.1)^2)/2$ above.
- **Stretch.** $s_1 = 1$, $s_{k+1} = s_k + \sigma_k$ with $\sigma_1$ the stiffness and $\sigma_{k+1} = 0.93\,\sigma_k$ when negative, $0.98\,\sigma_k$ when positive: positive spreads the modes apart (a stiff string, then a bar), negative squeezes them together (bell-like) without ever folding them below the first.
- **Brightness → Q loss.** $q_1 = 1$, $q_{k+1} = q_k \lambda_k$ with $\lambda_1 = b(2 - b) \cdot 0.85 + 0.15$ ($b$ the brightness, 0 … 1) relaxing towards 1 by $\lambda_{k+1} = \lambda_k + g(2 - g) \cdot 0.1\,(1 - \lambda_k)$. Rings scales each mode's Q by it; here it multiplies each mode's decay. At 100 % every $q_k$ is exactly 1.
- **Position → strike weights.** $w_k = (1 + \cos(2\pi x (k-1)))/2$, $x$ = position (0 … 0.5): every weight 1 at 0 %; at 50 % the even-numbered modes are silent, as a string struck in the middle.
- **Damping** (not Rings'): every decay times $10^{-2d}$, so 100 % rings a hundredth as long.

Deviations from Rings: the stiffness formula is evaluated instead of read from its 257-point table; the knob's dead band (0.25 … 0.3) is moved to the single value 0 %; the Q loss multiplies list decays instead of a fixed base Q; Rings' clipping guard (a narrower brightness at very low structure) is left out (no fixed-point headroom to guard); the position weights are computed once per change instead of by a cosine recurrence per sample. Not ported: Rings' SVF band-pass modes (the kernel below is another filter), its odd/even stereo split (voice effects here are mono per channel), its sympathetic strings and its exciters.

### Why a phasor (the kernel benchmark)

The brief asked for a choice between a complex one-pole and a TPT state-variable band-pass, by cost per mode-sample and behaviour under fast pitch modulation. Measured with `cargo test --release -p enth-dsp --lib --no-run` and `MODAL_KERNEL={phasor,ramp,plain,svf} valgrind --tool=callgrind --toggle-collect='*cost_<k>*' <the test binary> modal::tests::cost_probe --ignored --exact` (one second at 48 kHz of a full 16-mode bank, white input, x86_64; 768,000 mode-samples; the probe predates the strike input and the ceiling, which add a few instructions a sample, not a mode):

| Kernel | Instructions | Per mode-sample | T60 error of an `f32` pole: 30 Hz, 60 s / 110 Hz, 30 s / 440 Hz, 10 s |
| --- | --- | --- | --- |
| Complex one-pole, increment form $z + d z + x$, still gains | 4,152,036 | 5.41 | +0.000011 % / −0.000026 % / −0.00063 % |
| The same with every gain and the mix ramping | 5,235,049 | 6.82 | |
| Complex one-pole, plain form $p z + x$ | 3,543,040 | 4.61 | −0.977 % / −0.427 % / −0.107 % |
| TPT state-variable band-pass (Simper) | 4,564,558 | 5.94 | −0.176 % / +0.110 % / +0.066 % |

Under pitch modulation (the pole recomputed every 32 samples, a ring's level read by window peaks against its exponential fall): 5 Hz ±1 st, the phasor 0.032 dB off, the SVF 0.031 dB; 20 Hz ±12 st, 0.011 against 0.044 dB; 200 Hz ±12 st, 0.012 against 0.048 dB. Both keep their level (a TPT SVF's states rotate too); the phasor is exactly invariant (changing $\omega$ changes only how far $z$ turns next, never $|z|$).

**Chosen: the increment-form phasor.** It costs 9 % less than the SVF, its decays are exact to f32's relative precision where the plain form is 1 % off on a 60 s ring (its radius rounds to f32's *absolute* step near 1), its impulse response is the `partials` bank's (so lists read from a sound fill both), and its level cannot move under modulation.

## Level

A resonator cannot both ring at the levels given after a strike and keep S2 rule 3 (a feedback path normalised to 0 dB peak gain): driven at its own frequency a mode gains up to $1/(2(1 - r))$, +71 dB for a 1 s ring, and normalised to 0 dB it would strike 77 dB down. So, as `delay` is, `modal` is a documented exception: `gain` sets the ringing's level (at 0 dB a one-sample click of full scale rings each mode at its level), the `strike` window bounds how much of a held sound enters, and the soft ceiling holds the wet sum at +6 dBFS at most (+3 dBFS on a channel after the centre pan).

The defaults were chosen by measurement (`cargo test -p enth-engine --test modal the_level -- --nocapture`; a channel after the centre pan, one note held 1 s):

| Exciter, at the defaults (strike 1 ms, gain −36 dB) | A2 | A3 | A4 | A5 |
| --- | --- | --- | --- | --- |
| `Patch::init()`'s saw (the worst case: every harmonic sits on a mode of the default bank), peak | −5.1 dBFS | −8.4 | −12.6 | −10.3 |
| The same, RMS over the first 0.5 s | −17.4 dBFS | −20.9 | −24.5 | −24.2 |
| White noise at full level, peak | −21.0 dBFS | −21.3 | −22.8 | −19.5 |
| The saw with `strike` at the top (held into the bank), peak / RMS | +2.4 / −0.2 dBFS | +2.5 / −0.2 | +2.6 / −0.2 | +2.6 / −0.2 |

At gain 0 dB the struck saw would peak at +23 to +31 dBFS and the held one beyond +63: a held exciter wants `gain` near −80 dB (the range's bottom), a 20 ms strike about 10 dB less than the default.

## Measurements

`cargo test -p enth-engine --test modal -- --nocapture` and `cargo test -p enth-dsp --lib modal -- --nocapture` print them; the bounds are the tests' asserts. Frequencies from the phase advance between two Blackman-Harris windows, T60s from the level fall between them.

| What | Measured | Bound |
| --- | --- | --- |
| The kernel, a click into one mode from 30 Hz / 60 s to 15 kHz / 0.2 s: T60 / level / pitch | within 0.0034 % / 0.0033 dB / 0.00007 ct | 0.05 % / 0.01 dB / 0.01 ct |
| A click into the bar's lists at gain −12 dB against a `partials` bank with the same lists (sine phase) × the gain, 1 s | largest difference 1.7e-4 of a 1.61 peak (−79.6 dB) | −60 dB |
| A free-free bar struck by noise at A3 (ratios 1 … 8.933, T60s 3 … 0.4 s): each mode's frequency / T60 | within 0.0001 ct / 0.006 % | 0.01 ct / 0.5 % |
| The same at `structure` 30 %, `brightness` 60 %, `damping` 20 % (ratios 1, 2.867, 5.835, 9.992; T60s 1.19 … 0.106 s, the module's own numbers) | within 0.0011 ct / 0.008 % | the same |
| The same at `structure` −60 %, `brightness` 80 % (ratios 1, 2.653, 5.013, 7.997) | within 0.0001 ct / 0.002 % | the same |
| A bend of +2 semitones, every mode | within 0.00006 ct | 0.01 ct |
| After a 100 ms legato glide A3 → A4: mode 1 | 440.0000 Hz | 0.01 ct |
| Clicks while gliding: the largest sample-to-sample step, against the 100 ms after the glide at A4 | 0.0647 vs 0.0700 | at most 1.02 × |
| The alias fade, a mode at 0.38 / 0.425 / 0.46 of the sample rate (a click) | full level / 6.0205 dB under it / silent | 0.01 dB / under 1e-6 |
| A ring gliding up through the fade over 2 s: the largest rise / fall of the RMS per 512 samples | 0.0007 / 0.0242 | 0.01 / 0.05 |
| `position` 50 % on the harmonic bank: odd modes / even modes against `position` 0 | 0.0000 dB / at most −110.3 dB | 0.01 dB / −100 dB |
| Struck for 20 ms, then free: the fundamental's fall over 1.5 s (T60 3 s) | 30.000 dB | 30 ± 0.2 dB |
| A held noise with `strike` at the top: the fundamental after 1.5 s | +10.11 dB (it keeps ringing) | above −12 dB |
| A sweep under held noise, three voices: an LFO at 50 Hz over ±24 st on `semi` and one at 37 Hz over the whole of `damping`, against the still bank | peak +1.0 dB, RMS −2.3 dB; finite; no subnormals | under 4 × the still peak and under the ceiling |
| `mix` 0: the voice against the same patch without `modal` | bit for bit | |
| Host blocks of 1, 37, 512 and 4096 samples (with an LFO on `damping`) | the same bits | |
| The shortest decays at full damping, 3 s note: the output from 1 s on / subnormals | exactly 0.0 / none | true silence |

**Cost** (callgrind, `cargo bench -p enth-engine --bench modal`, 1 s at 48 kHz, 16 held voices, the engine skeleton subtracted, per sample and voice):

| Case | Instructions (1 s, 16 voices) | Per sample and voice |
| --- | --- | --- |
| The engine skeleton (`skeleton_16v`: the init patch's saw and envelope) | 37,518,843 | 0 (the reference) |
| `modal`, the default bank struck for 1 ms (`plain_16v`) | 128,505,870 | 118.5 over the skeleton (7.4 per mode) |
| `modal`, the same with `strike` at the top (`open_16v`) | 128,531,390 | 118.5: the window costs nothing either way |
| `modal`, a 5 Hz voice LFO on `damping` (`damping_16v`) | 178,983,291 | 184.2: each segment recomputes the 16 radii (`exp`) and poles |
| `modal`, the same LFO on `semi` (`vibrato_16v`, ±48 st) | 192,644,078 | 202.0: each segment recomputes the 16 poles (`sin`, `cos` in `f64`; wide arguments cost more) |
| `comb`, the default, the same run (`comb_16v`) | 79,027,349 | 54.0 |
| `partials`, the default bank, the same run (`partials_16v`) | 99,905,083 | 81.2 |

The `modal` case of lane SAF's table ([cost.md](cost.md), `benches/cost.rs`) reads 128,505,871. So a struck bank of 16 modes costs about 2.2 `comb`s or 1.5 `partials` banks per voice while its pitch and shapers hold, and about 1.6 times that while a route moves its pitch or damping every segment. One voice alone: `plain_1v` 11,306,942. No table and no plan-compile time; about 1 KB of state per voice (16 complex states, poles, gains and the cached shape).

## The comparison kit

[`content/res/`](../../content/res/README.md): a marimba-like bar (1 : 4 : 10), a free-free bar, a small tuned bell and a struck membrane, each BEFORE as a key-tracked `comb` and as a `partials` bank, AFTER as `modal`, on the same performance and the same noise strike, with `enth audition` commands and measured modes, decays, attack against sustain and peaks. **Nobody has listened.**

## What it does not do

- **Its levels follow the exciter.** The lists give each mode's level after a *click*; any other strike multiplies them by the strike's spectrum at that mode. A noise burst does so randomly per mode (in the CLI test, a 2 ms burst moves the glass's modes by up to 16 dB; in the kit, the 8 ms burst by up to 8 dB against the same lists read off a `partials` render): ratios and decays ring as listed, levels only roughly. For the levels exactly, play the same lists on `partials`; for a struck sound with the lists' balance, a spectrally flat exciter (a click) is the missing piece (a decision for the coordinator).
- **Not a plucked string.** Lane RES's brief had an extended Karplus-Strong string as a second part; it is designed, not built: [string.md](string.md).
- No sympathetic strings, no bowing (a held noise through an open strike is a crude one), no modal reverb (out of scope), no attack layer or sample exciter, no odd/even stereo; 16 modes, all running whatever their levels.

## Tests and goldens

- `enth-dsp`: `modal/tests.rs` (the click measurements; the increment form against the plain one and the SVF; `mix` 0 bit for bit; the ceiling; the fixed summing order; Rings' laws at rest and at their ends; level under fast pitch sweeps against the SVF; an ignored cost probe for callgrind).
- `enth-engine`: `tests/modal.rs` (the measurements above), the module's unit tests (the default bank; the strike window), `tests/reserved_kinds.rs` (renders without allocating), `benches/modal.rs` and the `modal` case of `benches/cost.rs`.
- `enth-patch`: the catalogue's `the_modes_sit_where_the_partials_do` (every list parameter at `partials`' index, with its key, unit, kind and flags), `partial_lists` (`a_modal_bank_takes_the_same_lists`) and the reserved-kinds snapshot.
- `enth-cli`: `tests/modal.rs` (by key: `params`, `apply` with `add`, `set` and `route`, `get`, a mode by address, `render`, `audition`; `enth spectrum --partials modal1` on a rendered glass fills a `modal` bank whose struck render reads back with the same ratios at C4 and G5 and decays within 1 %) and `tests/reserved_kinds.rs` (hidden).
- Goldens: `modal-bar` (a free-free bar struck by noise at C5 and A3, keytrack 75 %), `modal-shapers` (the shapers on the default bank, an LFO on `damping`, mix 70 %, a chord struck by the init saw), `modal-glide` (strike open, the init saw held into the default bank past the ceiling, an LFO on `gain`, a legato glide in mono). Every older golden renders the same bits.

## Provenance

- **Mutable Instruments Rings** (Emilie Gillet, 2015, MIT): `rings/dsp/resonator.cc` (`Resonator::ComputeFilters`: the stretch accumulation, the Q loss and its damping rate; `Resonator::Process`: the cosine strike weights) and `rings/resources/lookup_tables.py` (the stiffness formula), <https://github.com/pichenettes/eurorack> at commit `f4cfa7697095a28d292bff758beb51deb49b5a86`; `stmlib/dsp/cosine_oscillator.h` (read for the weights' phase origin), <https://github.com/pichenettes/stmlib> at `d18def816c51d1da0c108236928b2bbd25c17481`. Each file header carries the MIT text; the repository's README says "Code (STM32F projects): MIT license". The notice is in [THIRD_PARTY_NOTICES.md](../../THIRD_PARTY_NOTICES.md). Elements' `dsp/resonator.cc` (MIT, the same author) was read for comparison; nothing of it is ported.
- **The phasor filter:** M. Mathews and J. O. Smith III, *Methods for synthesizing very high Q parametrically well behaved two pole filters*, SMAC 2003; the increment form is a standard rewriting (the Faust library's `modeFilter` notes the same effect for its Chamberlin form; read, not ported: Faust's libraries are LGPL with an exception).
- **Mode ratios (kit and goldens, as data):** free-free uniform bar 1, 2.756, 5.404 (Rochester PHY103, "Bars and Bells"), continued to 8.933 and 13.344 as the squared ratios of the Euler-Bernoulli beam's free-free roots $\beta_n L$ = 4.7300, 7.8532, 10.9956, 14.1372, 17.2788; marimba bars tuned 1 : 4 : 10 (US patent 5,686,679, via the research note); a tuned bell's hum, prime, tierce, quint and nominal at 0.5, 1, 1.2, 1.5 and 2 (Rochester PHY103); the ideal circular membrane's Bessel-root ratios 1, 1.593, 2.136, 2.295, 2.918, 3.500, 3.598 (Wikipedia, "Vibrations of a circular membrane").

## Parameters

The table, generated from `crates/enth-patch/src/catalogue/modal.rs` by `cargo test -p enth-patch --test catalogue -- --ignored --nocapture print_reserved_markdown`:

### `modal` — Modal resonator (voice_fx, ids `modal1`, `modal2`…; 57 parameters)

| Key | Unit | Range | Scale | Default | Flags | Tier | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `semi` | semitones | -48st … +48st | linear | 0st | mod, auto | basic | The bank's pitch in semitones from the played note (from middle C when keytrack is 0 %); every mode moves with it. |
| `keytrack` | percent | 0% … 100% | linear | 100% | auto | intermediate | How much the modes follow the played note: 100 % rings each note at its pitch, 0 % holds one pitch, a fixed body every note strikes. |
| `strike` | ms | 1ms … 10s | log | 1ms | auto | intermediate | How long the bank takes the voice's sound after each note starts (then a 1 ms fade): the default 1 ms turns any sound into a strike; the top (10 s) takes all of it, about 40 dB louder on a held tone. |
| `structure` | percent | -100% … 100% | linear | 0% | mod, auto | intermediate | Moves the modes apart (positive: a stiff string, then a bar) or together (negative: bell-like) from the ratios given; 0 plays them as written. |
| `brightness` | percent | 0% … 100% | linear | 100% | mod, auto | intermediate | Below 100 % each higher mode dies sooner than the one before: wood and nylon toward the bottom, glass and steel at the top. |
| `damping` | percent | 0% … 100% | linear | 0% | mod, auto | basic | Shortens every mode's ring: 50 % rings a tenth as long, 100 % a hundredth, a muted thud. |
| `position` | percent | 0% … 50% | linear | 0% | mod, auto | intermediate | Where the bank is struck, from the end (0 %, every mode) toward the middle (50 %, the even-numbered modes silent, hollow). |
| `mix` | percent | 0% … 100% | linear | 100% | mod, auto | intermediate | How much of the ringing is heard: at 0 % the input passes unchanged; lower values blend the dry strike back in. |
| `gain` | db | -80dB … 24dB | linear | -36dB | mod, auto | basic | The ringing's level in dB: at 0 dB a one-sample click of full scale rings each mode at its level; longer strikes ring louder. |
| `r1` | none | 0.25 … 32 | log | 1 | auto | advanced | Mode 1's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404). |
| `r2` | none | 0.25 … 32 | log | 2 | auto | advanced | Mode 2's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404). |
| `r3` | none | 0.25 … 32 | log | 3 | auto | advanced | Mode 3's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404). |
| `r4` | none | 0.25 … 32 | log | 4 | auto | advanced | Mode 4's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404). |
| `r5` | none | 0.25 … 32 | log | 5 | auto | advanced | Mode 5's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404). |
| `r6` | none | 0.25 … 32 | log | 6 | auto | advanced | Mode 6's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404). |
| `r7` | none | 0.25 … 32 | log | 7 | auto | advanced | Mode 7's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404). |
| `r8` | none | 0.25 … 32 | log | 8 | auto | advanced | Mode 8's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404). |
| `r9` | none | 0.25 … 32 | log | 9 | auto | advanced | Mode 9's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404). |
| `r10` | none | 0.25 … 32 | log | 10 | auto | advanced | Mode 10's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404). |
| `r11` | none | 0.25 … 32 | log | 11 | auto | advanced | Mode 11's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404). |
| `r12` | none | 0.25 … 32 | log | 12 | auto | advanced | Mode 12's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404). |
| `r13` | none | 0.25 … 32 | log | 13 | auto | advanced | Mode 13's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404). |
| `r14` | none | 0.25 … 32 | log | 14 | auto | advanced | Mode 14's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404). |
| `r15` | none | 0.25 … 32 | log | 15 | auto | advanced | Mode 15's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404). |
| `r16` | none | 0.25 … 32 | log | 16 | auto | advanced | Mode 16's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404). |
| `l1` | db | -60dB … 0dB | linear | 0dB | auto | advanced | Mode 1's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels. |
| `l2` | db | -60dB … 0dB | linear | -6dB | auto | advanced | Mode 2's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels. |
| `l3` | db | -60dB … 0dB | linear | -9.5dB | auto | advanced | Mode 3's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels. |
| `l4` | db | -60dB … 0dB | linear | -12dB | auto | advanced | Mode 4's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels. |
| `l5` | db | -60dB … 0dB | linear | -14dB | auto | advanced | Mode 5's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels. |
| `l6` | db | -60dB … 0dB | linear | -15.6dB | auto | advanced | Mode 6's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels. |
| `l7` | db | -60dB … 0dB | linear | -16.9dB | auto | advanced | Mode 7's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels. |
| `l8` | db | -60dB … 0dB | linear | -18.1dB | auto | advanced | Mode 8's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels. |
| `l9` | db | -60dB … 0dB | linear | -19.1dB | auto | advanced | Mode 9's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels. |
| `l10` | db | -60dB … 0dB | linear | -20dB | auto | advanced | Mode 10's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels. |
| `l11` | db | -60dB … 0dB | linear | -20.8dB | auto | advanced | Mode 11's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels. |
| `l12` | db | -60dB … 0dB | linear | -21.6dB | auto | advanced | Mode 12's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels. |
| `l13` | db | -60dB … 0dB | linear | -22.3dB | auto | advanced | Mode 13's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels. |
| `l14` | db | -60dB … 0dB | linear | -22.9dB | auto | advanced | Mode 14's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels. |
| `l15` | db | -60dB … 0dB | linear | -23.5dB | auto | advanced | Mode 15's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels. |
| `l16` | db | -60dB … 0dB | linear | -24.1dB | auto | advanced | Mode 16's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels. |
| `d1` | ms | 10ms … 60s | log | 2s | auto | advanced | How long mode 1's ring takes to fall by 60 dB (10 ms to 60 s). |
| `d2` | ms | 10ms … 60s | log | 1s | auto | advanced | How long mode 2's ring takes to fall by 60 dB (10 ms to 60 s). |
| `d3` | ms | 10ms … 60s | log | 667ms | auto | advanced | How long mode 3's ring takes to fall by 60 dB (10 ms to 60 s). |
| `d4` | ms | 10ms … 60s | log | 500ms | auto | advanced | How long mode 4's ring takes to fall by 60 dB (10 ms to 60 s). |
| `d5` | ms | 10ms … 60s | log | 400ms | auto | advanced | How long mode 5's ring takes to fall by 60 dB (10 ms to 60 s). |
| `d6` | ms | 10ms … 60s | log | 333ms | auto | advanced | How long mode 6's ring takes to fall by 60 dB (10 ms to 60 s). |
| `d7` | ms | 10ms … 60s | log | 286ms | auto | advanced | How long mode 7's ring takes to fall by 60 dB (10 ms to 60 s). |
| `d8` | ms | 10ms … 60s | log | 250ms | auto | advanced | How long mode 8's ring takes to fall by 60 dB (10 ms to 60 s). |
| `d9` | ms | 10ms … 60s | log | 222ms | auto | advanced | How long mode 9's ring takes to fall by 60 dB (10 ms to 60 s). |
| `d10` | ms | 10ms … 60s | log | 200ms | auto | advanced | How long mode 10's ring takes to fall by 60 dB (10 ms to 60 s). |
| `d11` | ms | 10ms … 60s | log | 182ms | auto | advanced | How long mode 11's ring takes to fall by 60 dB (10 ms to 60 s). |
| `d12` | ms | 10ms … 60s | log | 167ms | auto | advanced | How long mode 12's ring takes to fall by 60 dB (10 ms to 60 s). |
| `d13` | ms | 10ms … 60s | log | 154ms | auto | advanced | How long mode 13's ring takes to fall by 60 dB (10 ms to 60 s). |
| `d14` | ms | 10ms … 60s | log | 143ms | auto | advanced | How long mode 14's ring takes to fall by 60 dB (10 ms to 60 s). |
| `d15` | ms | 10ms … 60s | log | 133ms | auto | advanced | How long mode 15's ring takes to fall by 60 dB (10 ms to 60 s). |
| `d16` | ms | 10ms … 60s | log | 125ms | auto | advanced | How long mode 16's ring takes to fall by 60 dB (10 ms to 60 s). |
