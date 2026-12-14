# CPU budget: instructions per module kind and per reference patch

- Lane: SAF (2026-12-14). Bench: `crates/enth-engine/benches/cost.rs` (gungraun 0.20, callgrind). Table: `cargo xtask cost` (`xtask/src/cost.rs`).
- Related: [benchmarks.md](../benchmarks.md) (the protocol, G1's and G2's budgets, the real-time measurements), [engine.md](engine.md).

## What it measures

One number per case: the instructions (callgrind's `Ir`) the engine executes to render **1 s at 48 kHz in 512-frame blocks, with 16 voices holding a chord** (16 notes from C2 upwards in fifths and fourths, all struck at frame 0 at velocity 0.8 and held to the end). Instruction counts are exact and do not depend on machine load, so the same build gives the same numbers on any x86_64 Linux machine; they track CPU time on one machine closely but not exactly (cache misses, the subnormal penalty and SIMD width are not in them; [benchmarks.md](../benchmarks.md) has the wall-clock and real-time measurements).

- **Reference patches** (the first table): the base patch, the Init preset, G1 and a heavy one, each at 16 voices. "Per frame" divides by 48,000 frames; the last column compares it with G1's budget of 12,000 instructions per stereo frame (16 voices, `benches/g1.rs`).
- **One case per module kind** (the second table): the base patch (`Patch::init()`: one saw and its envelope, with polyphony 16 and sustain 100 %) plus one module of the kind at its catalogue defaults, in its own section. A modulator is added unrouted (what it costs to run, not what it moves; `lfo` and `mseg` at their default per-voice scope). **Own cost** = the case minus the base, per frame; for a per-voice kind also per voice-sample (divided by 16 voices). The defaults are each kind's "gentle useful setting", not its worst case: `wt` at unison 1, `dist` at its default oversampling, `reverb` at its default size.
- `cargo xtask cost` refuses to run when a catalogue kind has no case, so a new kind cannot be forgotten; a new kind's lane adds one `#[bench::<key>(...)]` line.

## How to regenerate it

```sh
cargo xtask cost            # runs the bench (about 3.5 min on the dev laptop), prints the tables
cargo xtask cost --write    # the same, and replaces the tables below
cargo xtask cost --from saved.jsonl --write   # from saved JSON lines (`--save saved.jsonl`), without running anything
```

It needs valgrind and a `gungraun-runner` of the pinned version, like `cargo xtask bench` (`GUNGRAUN_RUNNER` names it when it is not on `PATH`). Every case has a hard limit of measured + 10 % in `cost.rs`: `cargo xtask cost` and `cargo xtask bench` fail when one is exceeded.

## The regression check: in CI, not in the gate

The cost cases are an ordinary gungraun bench with hard limits, so **CI's `budget` workflow runs them** (`cargo xtask bench`, on every push and pull request that touches `crates/**`), and a module that grows by more than 10 % fails it, named. They are **not** in `scripts/gate.sh`:

- the run takes about 3.5 minutes under callgrind (202 s for 24 cases on the dev laptop; 25 cases since `vocal`), against the one minute the lane gate may grow by;
- the gate machines need valgrind and the pinned runner, which the gate does not install;
- `scripts/gate.sh` already leaves every bench out for the same reasons, and CI catches the same regression on the pull request.

A deliberate change (a new feature that costs more) re-bases a case: run `cargo xtask cost --write`, set the case's limit to the new count + 10 %, and say why in the commit.

## The tables

<!-- cost-table:begin -->

(run `cargo xtask cost --write`)
<!-- cost-table:end -->

## Reading it

- **Heavy patches are over G1's budget.** `heavy_16v` (S2a's G2 growl with 16 voices instead of its 4) is about twice G1's cap: a 7-voice unison wavetable, a distortion with oversampling, a ladder and a formant filter per voice, times 16. That is expected and is why G2's budget is set at 4 voices ([benchmarks.md](../benchmarks.md#the-g2-row-s2a-lane-g2b-2026-10-27)); the table makes the per-voice price of each module visible when a patch is planned.
- **The expensive per-voice kinds** are `dist` (its oversampling), `wt` (band-limited table reads; unison multiplies it) and `osc`; the cheap ones are the modulators (`adsr`, `lfo`, `mseg`). Of the global effects, `reverb` costs most.
- **The safety stage.** In its `safety` row the stage acts all the time (16 saws at the master's 0 dB: 16 dB of reduction for 99.9 % of the second, checked with `enth render`), so that row is its cost while limiting, about 72 instructions per frame. On the heavy patch it adds what `heavy_safety_16v` minus `heavy_16v` shows (about 30 per frame). Its cost below the knee, where it only reads the two samples and compares, is not measured separately.
- **The engine's NaN guard** (lane SAF) costs about 2.4 instructions per frame on every patch (76 per 32-frame segment: `base_16v` went from 37,403,200 to 37,517,200). The tightest existing budget it met is `engine`'s `saw_1v` (a single saw, about 40 instructions per frame), re-based for it.
