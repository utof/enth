# Extended Karplus-Strong string (`string`; `enth-engine::modules::string`)

- Kind `string`, discriminant 28 (appended after lane PAD's `pad`, 27), section `voice_fx`, id prefix `string` (string1, string2…), rate voice, 10 parameters. **Hidden**: patches, the engine and every CLI command accept it by key and address, and `enth modules`, the near-miss suggestions, the generator, the answer code and the editor's Add menu leave it out until a listing lane gives it an answer-code row, a lesson and a guide page.
- Built by lane STR (2026-12-15) from the design lane RES wrote on this page the same day (kept below as "The design as proposed", with what changed and why). The kernel is `enth-dsp/src/string.rs`, the module `enth-engine/src/modules/string.rs`, the parameters `enth-patch/src/catalogue/string.rs`.
- **Nobody has listened to it yet.** Everything below is measured, not heard; the comparison kit is [`content/str/`](../../content/str/README.md).

## From the CLI

```sh
enth new --template init --out pluck.patch.json
enth apply pluck.patch.json --ops '[
  {"set": "osc1.level", "to": "0%"},
  {"add": "noise", "id": "noise1"},
  {"set": "noise1.level", "to": 0},
  {"add": "adsr", "id": "env2", "params": {"attack": 0, "decay": 8, "sustain": 0, "release": 0}},
  {"route": "env2 -> noise1.level", "depth": "100%"},
  {"add": "string", "id": "string1", "params": {"strike": "10ms", "decay": "3s", "damping": "35%", "position": "13%", "excite": "6kHz"}},
  {"set": "env1.attack", "to": 0}, {"set": "env1.sustain", "to": 100}, {"set": "env1.release", "to": 3000}
]'
enth apply pluck.patch.json --set string1.stiffness=40%
enth get pluck.patch.json string1.decay string1.damping string1.stiffness
enth apply pluck.patch.json --ops '[{"add": "lfo", "id": "lfo1"}, {"route": "lfo1 -> string1.semi", "depth": "1%"}]'
enth render pluck.patch.json --note A2 --hold 2.5s --dur 3s --out pluck.wav
enth audition pluck.patch.json --perf content/str/phrase.perf.json --out clips   # the kit's performance
enth params string                                            # the 10 parameters
```

- **By key and address only.** `{"add": "string"}` (or `"kind": "string"` in a patch file) adds one; every parameter is `string1.<key>`; the eight controls except `keytrack` and `strike` take routes from any voice source. `enth modules` does not list it.
- **The exciter is the voice's own sound.** A short `noise` burst is a pick (above: an 8 ms burst, `env2` taking the noise from full to nothing); any generator works (an oscillator's first millisecond is a hammer), and `strike` decides how long the string takes it. With the default `strike` (1 ms) and the `init` saw, every note is a pluck of the saw's first cycle.

## What it does

Per voice, with $x$ the voice's signal after the strike window (as `modal`'s: `strike` ms from each note-on, then a 1 ms fall; 10 s takes everything):

$$e = E(x), \qquad u[n] = \frac{e[n] - c\,e[n - \beta P]}{\sqrt{1 + c^2}}, \qquad v[n] = u[n] + g\, L\Big(S^4\big(A_\eta(v[n - N])\big)\Big)$$

and the output $y = \text{dry} + \text{mix}\cdot(\text{ceiling}(G \cdot v) - \text{dry})$ with $G$ = `gain`.

- $E$, **`excite`**: a one-pole low-pass on the input, $k = 1 - e^{-2\pi f_c/f_s}$; at 20 kHz (the top, the default) or above $0.45 f_s$ it is exactly the identity.
- **The pick comb**, **`position`** $\beta$ (0 … 50 % of the string), $P = f_s/f_0$: notches at the partials $k$ with $k\beta$ an integer. The depth $c = \min(1, \beta / 5\,\%)$ fades the comb in over the first 5 %, so `position` 0 is the identity and nothing jumps; $1/\sqrt{1+c^2}$ keeps a broadband input's power. Read with `comb`'s 4-point Lagrange weights from a history of half the longest period.
- $A_\eta(z) = (\eta + z^{-1})/(1 + \eta z^{-1})$: the first-order Thiran allpass for the delay's fraction $\Delta \in [0.5, 1.5)$, magnitude exactly 1.
- $S(z) = (a + z^{-1})/(1 + a z^{-1})$, four equal sections, $a \in [-0.98, 0]$ (**`stiffness`**).
- $L(z) = (1 - p)/(1 - p z^{-1})$, unity at DC (**`damping`**).
- $g$, the loop gain (**`decay`**).

### The design, per note

All of it in `f64` through the pinned `libm`, once per voice when the pitch, `decay`, `damping` or `stiffness` changes (cached on their bits; a held note computes nothing).

- **Decay.** The fundamental's pole must sit at radius $r = e^{-\alpha}$, $\alpha = \ln 1000/(T_{60} f_s)$: it falls 60 dB in exactly `decay`.
- **Damping law.** The loss filter takes the share $d/2$ ($d$ = `damping`) of the fundamental's loss per period: $|L(\omega_0)|^2 = e^{-\alpha P d}$, solved for $p$ in closed form (at most 20 dB a period, $p \le 0.9999$, and a budget so its delay fits the period). Then the upper partials ring for $T_{60,k}/T_{60,1} \approx 1/(1 + \tfrac d2 (k^2 - 1))$ of the fundamental at every note and decay: at 100 % the 8th a 33rd as long, at 30 % a tenth. A one-pole filter cannot follow that law exactly where the fundamental loses much per period (low notes, short decays): there the upper partials ring longer than the law, never shorter (measured below).
- **Stiffness law.** `stiffness` $s$ asks for the inharmonicity $B = 0.004\,s^3$ (Fletcher's stiff string, $f_k = k f_0\sqrt{(1 + Bk^2)/(1 + B)}$). The section coefficient $a$ is solved per note so the loop's 7th partial (the highest below $0.45 f_s$ if the 7th is above it) sits on the law: six safeguarded Newton steps on the loop's phase from a closed-form start, the loss filter's own dispersion subtracted ($a = 0$ where the damping already sharpens more than the law asks). The sections' delay at the note must fit inside the period beside the loss filter's and one whole sample of line; a closed-form bound on $a$ guards it (the per-note limit, below).
- **Tuning at the pole.** The delay $D = P + (\arg L + 4 \arg S)/\omega_0$ is read at the fundamental's pole $z_p = r e^{i\omega_0}$, not on the unit circle (with damping, the loss filter's magnitude slope moves the pole: 0.47 ct at C1 with a 2 s decay and full damping). $N = \lfloor D - 0.5\rfloor$, $\Delta = D - N$, and the Thiran coefficient is solved for a phase delay of exactly $\Delta$ at the note: $\eta = \sin(\omega_0(1-\Delta)/2)/\sin(\omega_0(1+\Delta)/2)$. The gain closes the loop: $g = e^{-\alpha N}/(|L|\,|S|^4\,|A_\eta|)$ at $z_p$.
- **The range.** The string is held to 20 Hz … $f_s/8$ (6 kHz at 48 kHz: a period of 8 samples leaves room for the sections, the loss filter and one whole sample of line).

### Bends, glide and modulation

The design runs for the end of each 32-frame segment; the kernel ramps the delay, $\eta$'s correction to the low-frequency Thiran formula, $g$, $p$ and $a$ linearly per sample from the previous segment's end. When $N$ changes, $\Delta$ jumps by one and the Thiran's state would no longer match: the kernel re-reads the allpass's input state from the line at the new tap and keeps its output state (both paths delay the signal by the same total, so the kept output is the right one). Chosen by measurement over the warm-up switch the page proposed (below): as click-free, cheaper, no second allpass.

## Level

S2 rule 3, the same documented exception as `modal`'s: the input enters the loop unscaled, so a click of height 1 rings at height about 1 at `gain` 0 dB, and a held input on a partial builds up by up to $1/(1-g)$. `gain` (default −10 dB, measured so the init saw plucked at A6 peaks under −2 dBFS) sets the level, and `modal`'s soft ceiling (`enth_dsp::modal::ceiling`: the identity to full scale, at most +6 dBFS) bounds the wet signal.

At the defaults (measured, `crates/enth-engine/tests/string.rs`): the init saw plucked at A1 … A6 peaks at −16.3, −15.3, −14.9, −14.8, −9.6, −2.9 dBFS; a white-noise voice at −22.7 … −5.8 dBFS; with `strike` open on a held saw at most +3.0 dBFS (the ceiling).

## Measurements

From `crates/enth-dsp/src/string/tests.rs` (the kernel and its `f64` design) and `crates/enth-engine/tests/string.rs` (through the engine, as a patch plays), 48 kHz unless said. Partials are read by the phase advance between Blackman-Harris windows (16 periods long), decays from the level fall between them.

**The fundamental and the decay.** The design puts the fundamental within 0.012 ct of the note and its T60 within 0.0004 % of `decay`, C1 to C8, `decay` 10 ms to 60 s, `damping` and `stiffness` 0 to 100 %. Through the engine, C1 to C7 at `damping` 0, 50 and 100 % and `stiffness` 0 and 50 %: worst 0.0002 ct and 0.003 % (at 384 kHz: −0.0002 ct at C1, −0.0001 ct at C7). The kernel rings at the design's poles to within 0.0001 ct and 0.004 %. The low-frequency Thiran formula $(1-\Delta)/(1+\Delta)$ the exact $\eta$ replaces would be off by 0.002 ct at C4, 0.11 ct at C6, 0.87 ct at C7 and 6.6 ct at C8.

**Harmonics 1 to 8** (cents from $k f_0$, the worst of partials 2 to 8; `stiffness` 0, `decay` 2 s):

| `damping` | C1 | C2 | C3 | C4 | C5 | C6 | C7 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 % | 0.00 | 0.00 | 0.00 | +0.10 | −0.16 | −0.79 | −3.02 |
| 30 % (default) | +15.84 | +7.35 | +3.15 | +1.29 | +1.21 | −0.62 | −2.99 |
| 100 % | +48.30 | +26.14 | +13.03 | +5.94 | +2.61 | +0.12 | −2.92 |

Two causes, both of the loop rather than of the tuning: the loss filter's phase (a one-pole low-pass that damps the upper partials also shortens their loop delay, so they come out sharp; the more loss per period, the more: low notes, short decays, high `damping`; with `decay` 5 s, 30 % gives +5.64, +2.34, +0.93, +0.35, +0.01 ct at C1 … C5), and above C5 the Thiran allpass's phase, exact at the fundamental but not at its multiples (flat at 0 %, the −0.8 to −3 ct at C6 and C7). Whether these amounts are audible, and how they compare with a recorded string's, is for a listener.

**Stiffness** (the worst of partials 2 to 8 against the stiff-string law, `damping` 0, C1 to C5; the 7th is on the law by construction, and the fit does not depend on the note there):

| `stiffness` | 30 % | 50 % | 63 % | 80 % | 100 % |
| --- | --- | --- | --- | --- | --- |
| $B$ | 1.1e-4 | 5e-4 | 1e-3 | 2e-3 | 4e-3 |
| Worst (ct) | 0.22 | 1.23 | 3.07 | 7.98 | 17.72 |

Four equal first-order sections cannot follow the law's curve exactly; their error grows with $B$ (eight sections would only halve it). At `damping` 30 % the fit is about the same (0.38 ct at 30 %). Above C5 the Thiran's phase adds to it, and the solve does not take that into account (tried twice, as a second pass and as a joint solve; both made it worse at C7 and moved $a$ in steps with the pitch): at C6 −0.8, +1.5, −2.7 and −17.5 ct at `stiffness` 0, 30, 50 and 100 %; at F#6 +11.0, +3.0, +7.7 and −23.7; at C7 −3.0, −8.1, +24.2 and +27.2.

**The per-note limits.** The page expected `stiffness` to be clamped per note near C7. As built it never is: the solve matches the highest partial below $0.45 f_s$ (the 7th up to about G7, a lower one above), so high notes ask the sections for little ($a = -0.061$ at C8 and `stiffness` 100 %), and the sections' and the loss filter's budget clamps never act anywhere in the range at 44.1, 48 or 96 kHz, at any `decay`, `damping` or `stiffness`; both stay as guards (`Design::stiff_clamped`, `Design::loss_clamped`). The limit that acts is at the bottom: there the law asks the sections for more stretch than four of them can make, and $a$ stays at its stiffest, −0.98, so partial 7 falls short of the law. At 48 kHz that happens up to A#0 at `stiffness` 100 % and F#0 at 80 %, never at 63 % (at 44.1 kHz up to A0 and E0; at 96 kHz, where the period is twice as many samples, up to A#1, F#1 and C#1). The loss filter's 20 dB a period also acts: with a very short `decay` at a low note the law would ask for more, and the upper partials then ring longer than the law. (`the_budget_clamps_never_act_in_range` prints the table.)

**Decay per partial** (`decay` 2 s; the worst ratio of an upper partial's T60 to the damping law's, over partials 2 to 8): at `damping` 0 % every partial rings 2 s to within 0.5 %. At 30 %: +65 % over the law at C1 down to +8 % at C5; at 100 %: +191 % at C1, +112, +63, +35, +21, +20 and +56 % at C7 (C1 … C7). Never faster than the law, monotone in `damping`, and every partial's T60 matches the loop's own gain at its frequency (its group delay) within 1 %: the gap is the one-pole filter's shape, not an error.

**Bends.** A slow bend through 90 integer hops of $N$ (C5 down an octave over 2 s, the kernel alone): the largest sample-to-sample step 0.999 times a held note's, the largest third difference 1.156 times (a Thiran $\Delta$ 1.5 / 0.5 mismatch near −100 dB, in the first window only; bound 1.25). Through the engine, a mono legato glide C5 → C4 over 2 s: step 0.999 times, third difference 0.998 times, and it lands at C4 within 0.0002 ct. The page's warm-up switch (Välimäki, Laakso and Mackenzie) and the state-compensated hop were both prototyped (`f64`, the scratch prototype): on the bend, naive 96–156 times, compensated 1.00, warm-up 1.00; on a 6 Hz ± 0.5 st vibrato, naive 20–32 times, compensated 0.10–0.33, warm-up 0.31–16; on 20 Hz ± 12 st, the compensated loop stays within −73 dB of an ideal 24-point fractional-delay loop.

**Pick comb.** At `position` 20 % (C3) partials 5 and 10 fall 52 dB; every other partial is within 0.02 dB of the comb's formula $|1 - c e^{-i 2\pi k\beta}|/\sqrt{1+c^2}$.

**Bounded under modulation.** A 20 Hz LFO over ±12 st on `semi` with a 37 Hz one on `damping` and `stiffness`, the input white noise at `strike` open: peak +2.0 dB over the same patch unmodulated, no NaN, no subnormals. In the kernel alone, with every coefficient jumping each segment at random, the loop stays under 2.84.

**The module contract.** `mix` 0 gives the dry signal bit for bit; host blocks of 1, 37 and 4096 frames give the same bits; a short `decay` reaches exact zero (no subnormals); nothing allocates after `new` (`tests/reserved_kinds.rs`).

## Cost

Callgrind instruction counts (gungraun, `benches/string.rs`; 16 voices holding a chord, 1 s at 48 kHz in 512-frame blocks, x86_64, measured on the lane's branch after main `95e310c9`), each over the engine skeleton with the init saw (`skeleton_16v`, 37,688,205), per voice and sample. The budgets in the bench are these plus 10 %.

| Case | Instructions (1 s) | Per voice-sample |
| --- | --- | --- |
| `comb_16v`: the default `comb`, for comparison | 79,199,710 | 54.1 |
| `plain_16v`: the default `string` (a held note: the loop alone; also the `string` case of `benches/cost.rs`) | 105,773,916 | 88.7 |
| `modal_16v`: the default `modal`, for comparison | 128,678,238 | 118.5 |
| `picked_16v`: `position` 20 % and `excite` 3 kHz (the pick comb's 4-point read, the input filter) | 133,687,132 | 125.0 |
| `damping_16v`: a 5 Hz LFO on `damping` (a redesign every segment) | 206,560,919 | 219.9 |
| `vibrato_16v`: a 5 Hz LFO on `semi` (a redesign every segment) | 206,780,187 | 220.2 |
| `stiff_vibrato_16v`: the same with `stiffness` 50 % (the Newton solve runs) | 267,219,434 | 298.9 |

A held string costs about 1.6 times a `comb` and three quarters of a `modal`. Modulating its pitch, `decay`, `damping` or `stiffness` redesigns each voice's loop every 32 frames, about 4,100 instructions (6,600 with the stiffness solve), which dominates: 16 voices under vibrato with `stiffness` take about 4,800 instructions per frame, 40 % of G1's cap of 12,000. Coarser updates (every second segment) or a table for the Thiran and loss coefficients would cut it; neither is built, because the cap holds and the ramps rely on exact segment ends.

## The comparison kit

[`content/str/`](../../content/str/README.md): a guitar-like noise pluck, a piano-like struck string and a harp-like pluck near the bridge, each BEFORE as the same noise burst into a key-tracked `comb` (the visible kinds' Karplus-Strong) and AFTER into `string`, on one performance (single notes over four octaves, then a short bent phrase), with `enth audition` commands and measured tuning, decays and pick notches. **Nobody has listened.**

## The design as proposed, and what changed

Lane RES proposed this page's design on 2026-12-15 ("designed, not built"). Built as proposed: the kind and its place (a hidden `voice_fx` of its own, not a mode of `modal`), the loop (delay, first-order Thiran solved exactly at the note, four equal stiffness allpasses, a one-pole loss filter, a gain from the fundamental's T60), the pick-position comb with `comb`'s Lagrange read, `modal`'s strike window and soft ceiling, the 10 parameters by name and order, the transcendentals at segment ends only, the lines allocated in `new`. Changed, each for a measured reason:

| Proposed | Built | Why |
| --- | --- | --- |
| `damping` a fixed loss pole $p \in [0, 0.9]$ | $p$ solved per note so the filter takes $d/2$ of the fundamental's loss per period | A fixed $p$ = 0.9 at C7 leaves at most a 3.2 ms T60: it could not honour `decay`. The law makes the upper partials' decay a fixed fraction of the fundamental's at every note. |
| `stiffness` the section coefficient $a \in (-0.9, 0]$ directly | $B = 0.004\,s^3$, $a$ solved per note to put partial 7 on the law | A fixed $a$ gives an inharmonicity growing as $f_0^3$; asking for $B$ makes `stiffness` mean the same string at every note. The cube spreads the useful small $B$ over the control. |
| Tuning on the unit circle | Tuning at the fundamental's pole | With damping, 0.47 ct at C1 (2 s, 100 %); at the pole the fundamental is exact (0.0002 ct). |
| Warm-up switch for the Thiran (a second allpass) | State-compensated hop (one allpass, its input state re-read on a hop) | Measured as click-free as the warm-up on a slow bend and better on vibrato (above), cheaper. |
| `position` 0 skips the comb | The comb fades in over 0 … 5 % and is normalised by $1/\sqrt{1+c^2}$ | A skip would make a step when `position` is modulated across 0; the normalisation keeps the level. |
| `excite` "if a listener asks" | Built: a one-pole low-pass, 100 Hz … 20 kHz, the top exactly the identity | The piano-like and harp-like kit sounds need the pluck's colour; it is the 10th parameter the page counted. |
| Discriminant "after `modal`'s 26" | 28 | Lane PAD's `pad` took 27 first. |
| `gain` default (unstated) | −10 dB | −6 dB put the init saw plucked at A6 at +0.6 dBFS. |
| No frequency range (lines of $f_s/20$ samples) | 20 Hz … $f_s/8$ | Room in the period for the sections, the loss filter and one whole sample of line. |

The page's tests were built as listed (the first partial through the engine from C1 to C7 and in the design to C8; the decay held to 0.5 %, asked 1 %), except that the upper partials are measured and stated against the laws above rather than bounded at 0.1 ct, which the loop cannot hold with damping or above C5.

## What it does not do

- No sympathetic strings, no bowing (a held noise at `strike` open is a crude one), no body model, no samples; no coupled polarisations, no tension modulation, no nonlinear (buzzing) termination.
- The upper partials' tuning has the loss filter's and the Thiran's stretch on top of the law (tables above); the decay per partial follows the one-pole filter, which falls short of the law at low notes.
- `excite` is a one-pole; a hammer's felt is not modelled beyond it.

## Tests and goldens

- `enth-dsp`: `string/tests.rs` (the design on the note and the decay; the per-note limits; the low-frequency Thiran's error; the kernel at the design's poles; partials against the stiff-string law and the table of partials 1 to 8; the Thiran above C5; a slow bend through many hops; the pick comb's notches; `mix` 0 bit for bit; true silence; wild modulation).
- `enth-engine`: `tests/string.rs` (the measurements above through the engine), the module's unit test (the strike window is `modal`'s), `tests/reserved_kinds.rs` (renders without allocating), `benches/string.rs` and the `string` case of `benches/cost.rs`.
- `enth-patch`: the catalogue's `ten_parameters_in_the_design_pages_order` and `string_runs_per_voice`, and the reserved-kinds snapshot.
- `enth-cli`: `tests/string.rs` (by key: `params`, `apply` with `add`, `set` and `route`, `get`, `render`, `audition`; no near-miss suggestion) and `tests/reserved_kinds.rs` (hidden).
- Goldens: `string-pluck` (a noise pluck at A2 and E3 picked at 18 %, `excite` 6 kHz), `string-stiff` (a saw struck at C2 and C5, `stiffness` 70 %, `damping` 50 %), `string-glide` (mono legato glide A3 → E4 with a 5.5 Hz vibrato on `semi` and an LFO on `damping`, `stiffness` 30 %).

## Provenance

Written from the equations of these sources; no code ported.

- D. Jaffe and J. O. Smith, "Extensions of the Karplus-Strong plucked-string algorithm", *Computer Music Journal* 7(2), 1983: the loss filter, the pick-position comb, tuning by phase delay.
- J. O. Smith, *Physical Audio Signal Processing* (online book, CCRMA): "Thiran Allpass Interpolators", "Feedback Comb Filters".
- S. Van Duyne and J. O. Smith, "A simplified approach to modeling dispersion caused by stiffness in strings and plates", ICMC 1994: a cascade of equal first-order allpasses for the stiffness.
- H. Fletcher, "Normal vibration frequencies of a stiff piano string", *JASA* 36(1), 1964: the law $f_k = k f_0 \sqrt{(1+Bk^2)/(1+B)}$.
- V. Välimäki, T. I. Laakso and J. Mackenzie, "Elimination of transients in time-varying allpass fractional delay filters with application to digital waveguide modeling", ICMC 1995: the warm-up switch, prototyped and measured against the hop that was built.
- Mutable Instruments Rings (`string.cc`, MIT): read by lane RES as a reference for a dispersion allpass and a damping filter in one loop; nothing taken from it here.

## Parameters

The table, generated from `crates/enth-patch/src/catalogue/string.rs` by `cargo test -p enth-patch --test catalogue -- --ignored --nocapture print_reserved_markdown`:

### `string` — String (voice_fx, ids `string1`, `string2`…; 10 parameters)

| Key | Unit | Range | Scale | Default | Flags | Tier | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `semi` | semitones | -48st … +48st | linear | 0st | mod, auto | basic | The string's pitch in semitones from the played note (from middle C when keytrack is 0 %). |
| `keytrack` | percent | 0% … 100% | linear | 100% | auto | intermediate | How much the string follows the played note: 100 % rings each note at its pitch, 0 % holds one pitch, a fixed string every note plucks. |
| `strike` | ms | 1ms … 10s | log | 1ms | auto | intermediate | How long the string takes the voice's sound after each note starts (then a 1 ms fade): the default 1 ms turns any sound into a pluck; the top (10 s) takes all of it, much louder on a held tone. |
| `decay` | ms | 10ms … 60s | log | 3s | mod, auto | basic | How long the string rings: the time its fundamental takes to fall 60 dB, the same at every pitch. |
| `damping` | percent | 0% … 100% | linear | 30% | mod, auto | basic | How much faster the high partials die than the fundamental: 0 % rings bright as a wire, 100 % dull as nylon or a muted string. |
| `stiffness` | percent | 0% … 100% | linear | 0% | mod, auto | intermediate | Sharpens the high partials as a stiff piano string's: 0 % is a harmonic string, 50 % a piano's middle, 100 % a short bass string's clang. |
| `position` | percent | 0% … 50% | linear | 0% | mod, auto | intermediate | Where the string is plucked, from the end (0 %, every partial) toward the middle (50 %, the even-numbered partials silent, hollow); a fifth silences every fifth partial. |
| `mix` | percent | 0% … 100% | linear | 100% | mod, auto | intermediate | How much of the string is heard: at 0 % the input passes unchanged; lower values blend the dry pluck back in. |
| `gain` | db | -80dB … 24dB | linear | -10dB | mod, auto | basic | The string's level in dB: at 0 dB a one-sample click of full scale rings at about full scale; longer plucks ring louder. |
| `excite` | hz | 100Hz … 20kHz | log | 20kHz | mod, auto | intermediate | A low-pass on what plucks the string: low is a soft finger or felt hammer, high a hard pick; 20 kHz leaves the pluck as it is. |
