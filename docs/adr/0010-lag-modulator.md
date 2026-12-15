# ADR-0010: A lag (slew) modulator, so one control can carry a timed gesture

- Status: **Proposed** (lane LAG, 2026-12-15) — built as recorded under "As built"; accept when a listener has heard
  its comparison kit (`content/lag/`)
- Date: 2026-12-15

## Context

The project's first listener asked for a sung line where "a brief tongue closure" happens between two vowels and
"voicing restarts under the breath". Lane SNG built it from the existing modules as one macro and reported what they
could not do: **no source can turn a jump into a movement with its own timing.** A macro, the mod wheel, pressure or
a stepped automation point jumps (the engine smooths macros and the wheel over 10 ms, pressure and timbre over at
most 10 ms; nothing else); an `adsr`, `mseg` or one-shot `lfo` has its own timing but starts only at a note-on (or a
global phrase start), so a closure inside a slurred note is timed by the hand. Every modular synthesiser has a lag
(slew limiter, lag processor) for this. This ADR adds one, as a new kind: no existing kind gains a parameter
(catalogue rule 2; the sound-to-patch bank decodes by slot).

What the engine already fixes, read for this ADR (`crates/enth-engine/src/{module,modulation,engine,plan}.rs`):

- **Sources reach destinations only through parameters.** A route adds `(depth / 100) · source` to a destination's
  normalised position, `n = clamp(smoothed_norm + Σ, 0, 1)`, once per 32-frame segment. There is no "input port" for
  a modulator; a modulator reads its own parameters, routed or not, through `VoiceParams` / `GlobalParams`.
- **Modulators tick once per segment** and write the value at the segment's *end*; the engine keeps the previous one
  and every destination ramps linearly from it inside the segment (`RAMP`). A global modulator ticks in step 4, a
  voice modulator in step 5, each just after its own routed parameters are evaluated, in patch order. A route from a
  modulator that ticks later reads its previous segment's value (a deterministic one-segment delay; cycles are
  harmless).
- **Scope is a structural parameter** (`lfo.scope`, `mseg.scope`): a voice modulator restarts with each fresh voice
  (`start_voice`; a mono retrigger is a `trigger` without `fresh`), a global one at the render start. A per-voice
  source never reaches a global destination (`route_rate_mismatch`).
- **Block size is not an input.** The engine renders on a free-running 32-frame grid; a module whose state changes
  only once per segment renders the same bits for any host block.
- **A modulator's output can be a via** (ADR-0009): any modulator id is a valid `via`.

## Decision

A hidden modulator kind **`lag`**, discriminant **31** (after `grain`, 30), section `modulators`, id prefix `lag`,
display name "Lag", per voice or global by `scope`. Hidden (`ModuleSpec::hidden`) like every kind after S2a, until a
listener has judged its kit and a listing lane gives it a lesson, an answer-code row and a guide page.

### Parameters (7, in spec order)

| Key | Name | Unit, range, scale | Default | Flags |
| --- | --- | --- | --- | --- |
| `input` | Input | %, 0–100, linear | 0 | modulatable, no smoothing |
| `rise` | Rise | ms, 1–10,000, log | 100 | modulatable |
| `fall` | Fall | ms, 1–10,000, log | 100 | modulatable |
| `shape` | Shape | `linear`, `exponential` | `linear` | |
| `start` | Start | `input`, `zero` | `input` | |
| `polarity` | Polarity | `bipolar`, `unipolar` (the shared `Polarity`) | `unipolar` | |
| `scope` | Scope | `voice`, `global` | `voice` | structural |

1. **The signal it follows is a parameter, `input`.** The engine routes sources into parameters, so the natural
   shape is a parameter any route may target; the lag's output is that parameter's value, slewed. A route from a
   macro at depth 100 % carries the macro's whole range (0 to 1 lands 0 to 100 %); several routes sum, and the base
   value is an offset, as for any parameter. **No smoothing** on `input`: the lag is the smoother, and a stepped
   automation point on `input` itself must step, so the lag's own time is the only time. Named `input`, not `in`:
   `in` is an operator word in the expectation grammar (`feature in [a, b]`) and in lesson predicates
   (`knob in [a, b]`), and `lag1.in in [0, 50]` would read badly.
2. **Separate `rise` and `fall`**, 1 ms to 10 s on a log taper: the knob's middle is 100 ms, and 5 to 500 ms (the
   gestures of a voice: a consonant closure, a breath, a portamento-like glide) take the middle half of the travel
   (a decade either side of 100 ms is a quarter of the knob). Rise applies while the output moves up, fall while it
   moves down. Below 1 ms a lag is shorter than the engine's own 32-frame step at 44.1 kHz (0.73 ms), so it would
   be a jump.
3. **`shape`, and what "time" means for each.**
   - `linear` (a slew limiter): the output moves toward the input at a constant rate. **`rise` is the time a
     full-range rise takes** (0 → 100 % of `input`); a smaller step takes proportionally less (a step of 30 % takes
     0.3 × `rise`). The output arrives exactly and stops.
   - `exponential` (a lag processor, a one-pole RC): the output approaches the input with time constant
     τ = `rise` / ln 1000, so **`rise` is the time any step, of any size, takes to come within 0.1 % (60 dB) of its
     target**: SuperCollider's `Lag` and `LagUD` "60 dB lag time" convention, and the RT60 idea of the reverb. Its
     10–90 % time is 0.318 × `rise`, its 63 % time 0.145 × `rise`. Within 10⁻⁶ of the target (−120 dB) it snaps to
     it, so a settled lag holds the input's exact value and leaves no subnormal tail.
   - So for a full-range step both shapes are "done" at `rise`; switching `shape` keeps a gesture's overall length.
4. **Note-on (`start`), per voice.** `input` (the default): a fresh voice's lag starts *at* its input, so a note
   played while the macro rests does not glide, and the lag shapes only the moves made while the note sounds: what
   the closure gesture needs. `zero`: a fresh voice's lag starts at an output of 0 (0 % unipolar; the middle,
   50 %, bipolar: the destination at its own value) and moves to the input by `rise` or `fall`: an attack on any
   destination, the same patch's input then followed as usual. Only a **fresh** voice restarts it: a mono or legato
   retrigger (a note-on on a voice that sounds) keeps it moving, because it follows a control, it is not an
   envelope; so in a slurred line the gesture runs on across the notes. A **global** lag starts by the same rule at
   the render start (and when it is added in a plan swap), and never restarts on notes.
5. **`polarity`**: `unipolar` outputs 0..1 (as `input` reads, 0 to 100 %); `bipolar` outputs −1..1 (50 % is 0), so a
   bipolar source can be slewed and stay bipolar: a sample-and-hold LFO into `input` at 50 % base and 50 % depth,
   `bipolar`, is the classic smoothed random. Polarity belongs to the source (design.md §2): the editor's depth arcs
   and the CLI's route ranges read it as they read an LFO's (`source_span`, `ranges::bipolar`).
6. **`scope`**: `voice` (one lag per voice, started per note; it may follow per-voice sources: velocity, pressure,
   an envelope) or `global` (one for the engine, the only kind that may move effects in `fx`; its `input` takes only
   global sources). Structural, like `lfo.scope`.
7. **Per segment.** Once per 32-frame segment the lag reads this segment's `input`, `rise` and `fall` (their
   modulated `cur` values, per voice) and moves its state `y` (f64, 0..1) one step:
   - linear: `y ← y + min(x − y, Δ↑)` rising, `y ← y − min(y − x, Δ↓)` falling, `Δ = 32 · 1000 / (time_ms · fs)`;
   - exponential: `y ← x + (y − x) · a`, `a = 1000^(−32 · 1000 / (time_ms · fs))` (libm `exp` through `enth_dsp::util::math`, f64; cached per voice
     while the time does not change).
   The output is the value at the segment's end, as every modulator's; destinations ramp linearly inside it. A
   linear lag's output is therefore exactly piecewise linear at the destination.
8. **Modulated times.** A route into `rise` or `fall` changes the speed from the next segment on, never the value:
   the output stays continuous whatever the times do (no jump, no restart). A time modulated per voice is read per
   voice.
9. **Exactness.** The state changes once per segment and reads nothing but the segment's parameters and the sample
   rate, so a render does not depend on the host's block size (the engine's segment grid). Across sample rates a time
   is the same in seconds to within one segment (0.73 ms at 44.1 kHz, 0.67 at 48, 0.33 at 96): an event takes effect
   at the first segment boundary at or after its frame, and the arrival lands on the segment grid. Arithmetic is
   f64 with one libm `exp`; no FMA, no `std` transcendental.

## Consequences

- One control can now carry a timed gesture: macro → `lag1.input`, `lag1` → the level and a formant, rise ≠ fall.
  The same works from the mod wheel, pressure (a pressure swell with its own attack), velocity (a per-note glide-in
  with `start = zero`), a stepped LFO (smoothed random), or a host automation lane on `lag1.input`.
- A lag adds no latency and no audio-rate cost: a few floating-point operations per voice per segment, one `exp`
  only when a time changes.
- **Order matters, as for every modulator**: put the lag after the modulator it follows (else it reads that source a
  segment late, 0.67 ms at 48 kHz), and a modulator whose parameter the lag moves after the lag.
- **The macro's own 10 ms smoothing stays** in front of a lag (the engine smooths macros and the wheel for every
  route). A linear lag of 10 ms or more is unaffected (its rate is slower than the macro's ramp); an exponential one
  arrives about 5 ms (half the ramp) later than its stated time from the macro's move; a lag shorter than 10 ms is
  bounded by the macro's ramp. Measured below and in the kit.
- Not listed: the Add menu shows it only under "Experimental modules" (Modulators); Recreate, lessons, the
  generators, answer codes and `enth create` never use it.

## Alternatives considered

- **A `lag` time on routes** (a per-route slew): every route would gain a field, every hash encoding a suffix; a
  lag shared by two destinations (the closure's level and formant) would be two lags with two states. A module is
  one state, routed anywhere, visible on a card. Lost.
- **Smoothing time as a parameter of the macro or of `adsr`/`mseg`**: rule 2 (no parameter on an existing kind; the
  bank decodes by slot), and a macro's smoothing is engine-wide.
- **Only one shape**: linear alone cannot give the RC approach most hardware lags have; exponential alone has no
  exact arrival, which a timed closure wants. Both, one enum.
- **"Time to arrive" for any step size in linear mode** (a constant-time portamento): ill-defined for an input that
  keeps moving (each segment a new target, a new rate), and it would make a small wobble as slow as a full move.
  Rate-based is the slew limiter's definition (e.g. SuperCollider's `Slew`, in units per second).
- **Exponential time as the time constant τ**: then a "100 ms" lag is still 0.5 % away from its target after 530
  ms, and linear and exponential at one setting would last very different times. The 60 dB time keeps the two
  comparable; the docs give τ and the 10–90 % time beside it.
- **`input` and `zero` plus a "hold the slot's last value" start**: a voice slot's previous note is an accident of
  voice allocation, not a musical state. Left out.
- **Global only** (a lag is often a single smoother): per-voice following of velocity, pressure or an envelope, and
  the per-note `start = zero` attack, need a voice lag. Both, by `scope`, as `lfo` and `mseg`.

## How we'd know we're wrong

- A listener hears the kit's AFTER and the closure still reads as a jump at 25 ms (then the range or the defaults
  move, or the macro's 10 ms smoothing in front of a lag needs a bypass).
- Users route a lag into its own input or chain several to get S-curves: then a third `shape` (smooth, a two-pole
  or raised-cosine slew) is wanted; a new enum item, appended.
- A per-segment rate (1.5 kHz at 48 kHz) proves too coarse for a lag feeding an audio-rate destination; then the
  lag would need a per-sample path, which no modulator has today.

## As built

Lane LAG, 2026-12-15, as decided above; nothing in the decision changed while building it.

- **Code:** `crates/enth-patch/src/catalogue/lag.rs` (the table, `LagShape`, `LagStart`, `LagScope`), `crates/enth-engine/src/modules/lag.rs` (one type for both roles; `ModuleImpl::new` picks the role from `scope`, as for `lfo` and `mseg`). A follower is `{y: f64, fresh, rise and fall coefficient caches}`; `MAX_VOICES` of them and one global, all `Copy`, so the module is `Clone` and a snapshot or plan swap copies it whole (`copy_state_from`). Two snaps keep a settled lag exact: an exponential step within $10^{-6}$ of the input lands on it, and a linear step within $10^{-12}$ (so a time that is a whole number of segments arrives on that segment whatever the summed rounding).
- **Where it touches the rest:** the polarity is read by `source_span` (the editor's depth arcs) and the CLI's route ranges, as an LFO's; the judge's pitch-fact table has a `modulator` row; the challenge crate counts it a modulation kind (`v2::category`, the family matcher's modulators) and masks it as `Observable` (the frozen v1 mask lists it, as every kind after S2a); the coach and the deconstruction name it "lag"; the CLI accepts `lag` and `slew` as its names. No answer-code row, no lesson, no generator use.
- **Editor:** "Experimental modules" lists it under Modulators (the first hidden modulator: the counts are now 6 sources, 3 voice effects, 4 effects, 1 modulator); its card has no picture, like the other hidden kinds.
- **Measured:** the unit tests hold the closed forms at 44.1, 48 and 96 kHz for times from 1 ms to 10 s (linear arrives within one segment of its time; exponential is within 0.1 % at the first segment at or after it, to $10^{-6}$ of the range against $1 - a^k$); through the engine a macro jump into an oscillator's level through a linear lag (rise 200 ms, fall 100 ms) is the straight line of its rate, half way at 100 ms, arriving within one segment of 200 ms going up and 100 ms going down, where the same patch without the lag lands within the macro's 10 ms; the render is the same bits for host blocks of 1, 32, 64, 100 and 4,096 frames with every `process` call free of allocation. The kit's probe (`content/lag/measure.py`): a 25 ms rise reaches 10 / 50 / 90 / 99.9 % at 2.5 / 12.5 / 22.5 / 24.7 ms, an 80 ms fall at 8.0 / 40.0 / 72.0 / 80.0 ms.
- **Not done:** nobody has listened to the kit, so the ADR stays Proposed; the "smooth" third shape and a bypass of the macro's 10 ms smoothing are left to a listener's verdict.
