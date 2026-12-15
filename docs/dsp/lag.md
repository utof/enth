# Lag (slew) modulator (`lag`; `enth-engine::modules::lag`)

- Kind `lag`, discriminant 31 (appended after lane TEX's `grain`, 30), section `modulators`, id prefix `lag` (lag1, lag2…), rate voice or global by `scope`, 7 parameters. **Hidden**: patches, the engine and every CLI command accept it by key and address, and `enth modules`, the near-miss suggestions, the generator, the answer code, Recreate and the editor's regular Add menu leave it out; the editor offers it under "Experimental modules" (Modulators) until a listing lane gives it an answer-code row, a lesson and a guide page.
- Built by lane LAG (2026-12-15) from [ADR-0010](../adr/0010-lag-modulator.md). The module is `enth-engine/src/modules/lag.rs`, the parameters `enth-patch/src/catalogue/lag.rs`.
- **Nobody has listened to it yet.** Everything below is measured, not heard; the comparison kit is [`content/lag/`](../../content/lag/README.md).

## From the CLI

```sh
enth new --template init --out closure.patch.json
enth apply closure.patch.json --ops '[
  {"add": "lag", "id": "lag1", "params": {"rise": "25ms", "fall": "80ms"}},
  {"route": "macro1 -> lag1.input", "depth": "100%"},
  {"route": "lag1 -> osc1.level", "depth": "-90%"},
  {"add": "svf", "id": "filter1", "params": {"cutoff": "2400Hz"}},
  {"route": "lag1 -> filter1.cutoff", "depth": "-40%"}
]'
enth apply closure.patch.json --set lag1.shape=exponential
enth get closure.patch.json lag1.rise lag1.fall lag1.shape lag1.start lag1.scope
enth render closure.patch.json --perf content/lag/jump.perf.json --out closure.wav
enth audition closure.patch.json --perf content/lag/jump.perf.json --out clips
enth params lag                                               # the 7 parameters (`enth params slew` finds it too)
```

- **By key and address only.** `{"add": "lag"}` (or `"kind": "lag"` in a patch file) adds one to `modulators`; its parameters are `lag1.<key>`; `lag1` is a route source like `lfo1`. `enth modules` does not list it.
- **What it follows is its `input` parameter.** Route a macro, the mod wheel, pressure, velocity, another modulator or a host automation lane into `lag1.input` (a depth of 100 % carries the whole 0–1 of a unipolar source); several routes sum, and the base value is an offset. Then route `lag1` wherever the slewed value should go, as many times as needed: one lag moves several destinations with one timing.
- **A global lag** (`scope = global`) follows global sources only (macros, the mod wheel, a global LFO or MSEG, automation); a per-voice source into it is refused (`route_rate_mismatch`), as for a global LFO. It is the only kind that may move an effect in `fx`.

## What it does

Once per 32-frame segment (0.67 ms at 48 kHz) each follower reads this segment's `input` $x$ (its modulated value, 0–100 % as 0–1), `rise` and `fall` (their modulated values, per voice), and moves its state $y$ (`f64`, 0–1) one step toward $x$, with $\Delta t = 32 / f_s$ the segment:

| `shape` | rising ($x > y$; falling the same with `fall`) | what the time $T$ means |
| --- | --- | --- |
| `linear` | $y \leftarrow \min\left(x,\; y + \dfrac{\Delta t}{T}\right)$ | the time a full-range move (0 → 100 %) takes; a step of 30 % takes $0.3\,T$; it arrives exactly and stops |
| `exponential` | $y \leftarrow x + (y - x)\,a,\quad a = 1000^{-\Delta t / T}$ | the time any step, of any size, takes to come within 0.1 % (60 dB) of its target |

The exponential lag is a one-pole with time constant $\tau = T / \ln 1000 = 0.145\,T$; its 10–90 % time is $\tau \ln 9 = 0.318\,T$, its 63 % time $0.145\,T$. Within $10^{-6}$ of its input (−120 dB) it snaps to it, so a settled lag holds the input's exact value and leaves no subnormal tail; a linear step that ends within $10^{-12}$ of the input lands on it. For a full-range step both shapes are done at $T$: switching `shape` keeps a gesture's length.

The output is the state at the segment's end: $y$ (`unipolar`) or $2y - 1$ (`bipolar`, so 50 % of `input` is 0). The engine ramps every destination linearly inside the segment, so a linear lag's output is exactly piecewise linear at its destination. `a` is computed with libm's `exp` (through `enth_dsp::util::math`) only when a time changes, and cached per voice.

### Start, retrigger and legato

`start` is read at a follower's first segment:

- `input` (the default): the lag starts *at* its input. A note played while the macro rests does not glide; only the moves made while it sounds are slewed.
- `zero`: the lag starts at an output of 0 (0 % unipolar; the middle bipolar, i.e. the destination at its own value) and moves to the input by `rise` or `fall`: an attack on any destination (a glide in), the input then followed as usual.

Only a **fresh** voice restarts a voice lag: a mono or legato retrigger (a note-on on a voice that sounds) keeps it moving, because a lag follows a control, it is not an envelope. A **global** lag starts at the render start (and when it is added by a plan swap) and never restarts on notes.

### Modulated times

A route into `rise` or `fall` changes the speed from the next segment on, never the value: the output stays continuous whatever the times do. The times are read per voice for a voice lag.

### Order, and the macro's smoothing

- Patch order matters, as for every modulator: a lag after the modulator it follows reads it in the same segment; before it, a segment late (0.67 ms at 48 kHz). A modulator whose parameter a lag moves should come after the lag.
- The engine smooths macros and the mod wheel over 10 ms for every route, so a macro jump reaches `lag1.input` as a 10 ms ramp. A linear lag of 10 ms or more is unaffected (its rate is slower than the ramp); an exponential one arrives about 5 ms (half the ramp) later than its time; a lag shorter than 10 ms is bounded by the ramp. A stepped automation point on `lag1.input` itself is not smoothed (`input` has no smoothing): the lag's own time is the only time.

### Determinism

The state changes once per segment and reads only the segment's parameters and the sample rate, so a render does not depend on the host's block size. Across sample rates a time is the same in seconds to within one segment (0.73 ms at 44.1 kHz, 0.67 at 48, 0.33 at 96): an event takes effect at the first segment boundary at or after its frame, and the arrival lands on the segment grid. `f64` arithmetic, one libm `exp`, no FMA, no `std` transcendental; the state is `Clone`, copied whole by a snapshot and a plan swap.

## Measurements

From `crates/enth-engine/src/modules/lag/tests.rs` and `crates/enth-engine/tests/lag.rs` (through the engine, the value a destination sees in each segment):

- **Linear:** at 44.1, 48 and 96 kHz and for times of 1, 5, 25, 100, 333, 2,000 and 10,000 ms, a full-range rise is the straight line $k\,\Delta t / T$ of its closed form and arrives within one segment after $T$; a fall uses `fall`; a step of 30 % takes $0.3\,T$.
- **Exponential:** at the three rates and the seven times, every segment's value equals $1 - a^{k}$ to $10^{-6}$ of the range, and a full-range step is within 0.1 % at the first segment at or after $T$; a step of 10, 55 or 100 % is within 0.1 % of its size at the same segment (48 kHz), a fall takes `fall`, and a settled lag holds its input exactly and has no subnormal. Through the engine (a stepped `lag1.input`, rise 50 ms, fall 300 ms) the destination follows the same closed form at 44.1, 48 and 96 kHz.
- **A macro jump** (0 → 1 at 0.2 s, back at 0.6 s) on an oscillator's `level`: routed directly, the level is there within the macro's 10 ms smoothing (plus one segment); through a linear `lag` with `rise` 200 ms and `fall` 100 ms it climbs by $100\,\Delta t / 200$ % per segment, is half way at 100 ms and arrives within one segment of 200 ms, and falls in 100 ms, at 44.1, 48 and 96 kHz.
- **Block size:** a render with macro jumps and notes off the segment grid and a macro on `rise` gives the same bits for host blocks of 1, 32, 64, 100 and 4,096 frames, both shapes, every `process` call under `assert_no_alloc`.
- **Voices:** with `start = zero`, a mono retrigger keeps the voice's lag moving, and a fresh poly voice starts its own from 0.
- **Global:** a bipolar global lag from zero moves a `delay`'s `mix` from its own value to the target in half the rise and stays there through a note.

## Cost

A few floating-point operations per voice per segment, one `exp` only when a time changes; no audio-rate work. The `lag` case of `benches/cost.rs` (an unrouted lag at its defaults, 16 voices holding a chord, 1 s at 48 kHz in 512-frame blocks; callgrind via gungraun) is 39,836,042 instructions against the base's 37,808,152 on the lane's branch: about 42 instructions per frame, 2.6 per voice-sample, between `adsr` (38) and `lfo` (58) ([cost.md](cost.md); the bench's budget is that plus 10 %). A routed, moving lag does the same work per segment (one comparison and one add or multiply-add per voice).

## The comparison kit

[`content/lag/`](../../content/lag/README.md): one held vowel-like voice where macro 1 jumps 0 → 1 → 0, BEFORE moving the voice's level and a formant directly, AFTER through a `lag` with a different rise and fall, with `enth audition` commands and the rise and fall times measured from the renders. **Nobody has listened.**

## What it does not do

- No smooth (S-curve) shape: a linear lag has corners at its start and end; two lags in series round them. A third `shape` would be an enum item appended.
- No per-sample path: the lag changes once per segment (1.5 kHz at 48 kHz) and destinations ramp between; it is a control-rate smoother, not an audio-rate slew limiter.
- No "time to arrive" for any step in linear mode (a constant-time portamento): linear is a rate, as a slew limiter's.
- No bypass of the macro's own 10 ms smoothing in front of it.

## Tests and goldens

- `enth-engine`: the module's unit tests (`modules/lag/tests.rs`: the closed forms at three rates, both shapes, falls, modulated times, start, bipolar, the global law, a copy continues identically), `tests/lag.rs` (above), `tests/reserved_kinds.rs` (renders without allocating), the `lag` case of `benches/cost.rs`.
- `enth-patch`: `catalogue::lag::the_table_is_neutral_as_added`, the catalogue's kind tests and `lag_rate_follows_scope`, `modulation::a_lag_spans_its_polarity`, and the reserved-kinds snapshot.
- `enth-cli`: `tests/lag.rs` (by key: `params`, `apply` with `add`, `set` and `route`, `get`, `render`, `audition`; a macro jump as a ramp; a global lag refuses a per-voice source) and `tests/reserved_kinds.rs` (hidden).
- Goldens: `lag-closure` (a macro jump through a linear voice lag, rise 25 ms and fall 80 ms, into a saw's level and a filter's cutoff), `lag-glide-in` (an exponential voice lag from zero, legato, with velocity into its input: fresh voices glide in, a legato note goes on), `lag-global-random` (a global bipolar exponential lag after a sample-and-hold LFO into a chorus mix and a cutoff; `rise` automated and `fall` modulated by a macro). All three are in the CLI-equals-plugin list (`lag-global-random` skipped there for its engine-address automation).

## Provenance

The two laws are the textbook slew limiter (a rate) and one-pole lag (an RC approach); the "60 dB lag time" convention is SuperCollider's `Lag`/`LagUD` documentation. Written from those definitions; no code read or ported.

## Parameters

The table, generated from `crates/enth-patch/src/catalogue/lag.rs` by `cargo test -p enth-patch --test catalogue -- --ignored --nocapture print_reserved_markdown`:

### `lag` — Lag (modulators, ids `lag1`, `lag2`…; 7 parameters)

| Key | Unit | Range | Scale | Default | Flags | Tier | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `input` | percent | 0% … 100% | linear | 0% | mod, auto | basic | The value the lag follows: route a macro, the mod wheel or any source here (a depth of 100 % carries its whole range); the output moves toward it at the rise and fall times. |
| `rise` | ms | 1ms … 10s | log | 100ms | mod, auto | basic | How long the output takes to move up: linear, the time of a full-range rise; exponential, the time any rise takes to come within 0.1 %. |
| `fall` | ms | 1ms … 10s | log | 100ms | mod, auto | basic | How long the output takes to move down, read as rise is. |
| `shape` | none | `linear`, `exponential` | enum | linear | auto | intermediate | Linear moves at a constant rate and arrives exactly; exponential starts fast and slows as it nears its target. |
| `start` | none | `input`, `zero` | enum | input | auto | intermediate | Where each note's lag starts: at the input (nothing moves until the input does) or at 0, moving to the input like a glide in. A legato or mono retrigger keeps it moving. |
| `polarity` | none | `bipolar`, `unipolar` | enum | unipolar | auto | intermediate | Unipolar outputs 0 to 1 as the input reads (0 to 100 %); bipolar outputs -1 to +1 with 50 % as 0, so a bipolar source stays bipolar. |
| `scope` | none | `voice`, `global` | enum | voice | structural | intermediate | One lag per voice or one global lag; only a global lag can modulate effects, and it follows global sources only. Changing it rebuilds the plan. |
