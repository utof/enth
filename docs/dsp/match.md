# Match (`enth-solver::search`, `heuristic`, `cmaes`)

- Date: 2026-10-20. R1/S1 lane MT. Crate: `crates/enth-solver` (L5; depends on `enth-params`, `enth-patch`, `enth-render`, `enth-analysis`, `enth-challenge`, `enth-dsp`, `libm`; no I/O, clocks, threads or global RNG; builds for wasm32).
- What it is: the engine of `enth match`, and the "CMA-ES floor" of the GR1 agent baseline. Given a target (audio, a patch, or descriptors), a start patch and the parameters that may move, it searches for a patch that sounds like the target within a render budget, and returns the best patch, its distance and a trace.
- Ported from our own Phase 0 spike (`spikes/spike-metric`, [metric.md](../spikes/metric.md)), no third-party source. Nothing needs a `THIRD_PARTY_NOTICES.md` entry.
- Not here: `enth match` itself (lane CL), the real scorer of a challenge (lane SS, which plugs in as an [`Objective`](#plugging-in-a-distance)), `nearest` (a documented stub, cut to R2). `closest`, the "How close am I?" search of R2's Learn, is a separate module on the same machinery: see [Closest](#closest-closestrs-r2-lane-cls) below.

## API (for the CLI, lane CL, and the scorer, lane SS)

```rust
use enth_solver::search::{FreeSet, MetricTarget, SearchCfg, search, search_metric, search_with};

// Free parameters: the addresses a match may move, with their bounds from ParamSpec.
let free = FreeSet::new(&start, &addrs)?;            // or FreeSet::from_mask(&start, &mask)

// 1. Metric v1 against a target on one thread: the default distance.
let target = MetricTarget::from_audio(&mid, &perf, &spec)?;   // or from_patch(&patch, &perf, &spec)
let found = search_metric(&start, &free, &target, &SearchCfg::default())?;

// 2. Any distance, any parallelism: an Objective scores a batch, results in input order.
let found = search(&start, &free, heuristic.as_ref(), &mut objective, &cfg)?;

// 3. A wall-clock cap, progress: the callback runs after every batch; false stops (StopCause::Cancelled).
let found = search_with(&start, &free, heuristic.as_ref(), &mut objective, &cfg, &mut |step| t0.elapsed() < cap)?;

// 4. Lane HOK: macros as axes, and bounds on an objective's per-part results (Objective::evaluate).
let free = FreeSet::new_with_macros(&start, &addrs, &[MacroIndex::new(0)?])?;
let found = search_constrained(&start, &free, None, &mut objective, &cfg, &[Constraint::at_most(2, 0.5)], &mut |_| true)?;
```

`SearchResult { best, distance, start_distance, heuristic_distance, suggestions, renders, runs, stop, trace, components, feasible }` (the last two lane HOK's: the best's components, and whether it keeps every constraint). `best` is the start patch with only the free parameters set, through `Op::SetParam` in one `apply_all` transaction (`AGENTS.md`). `stop` is one of `Budget`, `Goal` (`SearchCfg::stop_at` reached), `Cancelled` (the callback) or `Exhausted` (nothing left to try: no continuous axis and every categorical choice ranked). `trace` has one `TraceStep { renders, stage, batch_best, best }` per batch (`Stage::Probe`, or `Stage::Run(n)`), enough for a progress line or a convergence plot. `SearchError::code()` and `hint()` give the stable codes (`no_free_parameters`, `unknown_param`, `bad_search_cfg`, `objective_count`).

`Search` is the ask-tell machine behind `search`: `ask()` returns the next batch of candidate patches, `tell(&distances)` takes their distances, in the same order. Use it to interleave searches or to drive the batches yourself.

### Settings (`SearchCfg`, `Default` is what `enth match` uses)

| Field | Default | Meaning |
| --- | --- | --- |
| `seed` | 1 | the seed of every random choice; the stream is `derive(seed, "MATCHSEA")`, so a seed shared with other code does not reuse their stream |
| `budget` | 1500 | the most renders, probe included. **Hard**: the last batch is cut short, never overshoots |
| `lambda` | 0 | population of the first CMA-ES run; 0 is Hansen's default for the number of continuous axes. A setting, never derived from the worker count (that would change the algorithm). Pick a multiple of the pool size to keep the pool busy; it doubles each restart cycle (IPOP, at most 16×) |
| `sigma_start`, `sigma_random` | 0.15, 0.3 | first step in the normalised 0-1 units around a heuristic point, and of a random restart |
| `stop_at` | none | stop as soon as the best distance is at or below this |
| `runs_per_cycle` | 4 | how many categorical choices get a run after the probe (the best by probe distance); restart rounds run two |
| `use_heuristic` | true | apply the heuristic's suggestions (when a `Heuristic` is passed) |

### Plugging in a distance

```rust
pub trait Objective {
    /// The distance of every candidate, in input order. `out[i]` depends only on `candidates[i]`.
    fn distances(&mut self, candidates: &[Patch]) -> Vec<f64>;
}
```

A closure `FnMut(&Patch) -> f64` is one. A non-finite value counts as failed (`FAILED = 1e4`), as does a candidate that cannot be built. The default is metric v1 (`enth_analysis::distance::metric_v1`: multi-resolution log-mel L1 on clips normalised to -23 LUFS): `MetricTarget` holds the target's features, descriptors and performance (immutable, `Sync`); `MetricTarget::worker()` makes a `MetricWorker` (one per thread, `Send`, itself an `Objective`).

**A pool is the caller's business.** The solver spawns no threads. For `enth match`, one rayon pool of `MetricWorker`s over one shared `MetricTarget`, with `par_iter` over the batch and results collected by index; the rayon example is in the docs of `search::objective`, and a deterministic scoped-thread version (an atomic work queue, results written by index) is `crates/enth-solver/examples/support/pool.rs`, used by the integration test. For lane SS: build the challenge's real scorer as an `Objective` the same way (one scorer per worker, built from one immutable target) and pass it to `search`; nothing else changes.

## Algorithm

The searched space is the **free set**: a `Float` or a large `Int` (more than 8 values) is a *continuous axis*, searched on its normalised `[0, 1]` axis through `ParamSpec::to_norm` / `from_norm`; an `Enum`, a `Toggle` or a small `Int` (at most 8 values; a waveform, a filter mode, a sync switch) is a *categorical axis*, chosen per run. A *choice* is one assignment of every categorical axis.

1. **Probe.** One batch: the start patch, and for each choice a *heuristic point* (the start with that choice and the heuristic's suggestions applied). Every combination of the categorical values is a choice when there are at most 32 (`MAX_PROBED_CHOICES`), otherwise the start's choice and its one-flip neighbours. The choices are ranked by that distance. The spike guessed the waveform from the audio's even/odd harmonics; the descriptors do not carry the waveform or the filter mode, so the search asks the metric: with a wave (5 values) and a sync switch free that is 10 renders, and the best choice by probe distance gets the first run.
2. **Runs.** CMA-ES on the continuous axes, once per top-ranked choice (at most `runs_per_cycle`), warm-started at the choice's heuristic point. A run ends when it collapses (`TolX`), stalls (15 generations without improvement) or becomes ill-conditioned (`1e14`).
3. **Expand.** When the runs are done, the best choice's one-flip neighbours that were not probed are evaluated at its best continuous point, and the best two get a run: a coordinate descent over the categorical axes, for when there are too many combinations to probe at once (a level-5 patch with several waves and modes).
4. **Restart.** Then **IPOP** restarts of the two best choices, cycle after cycle: a random start for the continuous axes (the pinned ones excepted, see below), `sigma_random`, and double the population.
5. **Budget.** `budget` counts every render and is never exceeded: a batch that does not fit is truncated, and a truncated CMA-ES generation is not told to the optimiser.

### The pitch is a needle, so a precise pitch is pinned

The metric is a log-mel L1 distance: a pitch a tenth of a semitone off is as bad as a wrong waveform. On the randomizer's level-2 target `0x4D540000` the distance is 0.063-0.08 for every `osc1.semi` except `-12.00`, where it is exactly 0, while the cutoff, the resonance and the pulse width all have smooth valleys around the truth. CMA-ES cannot walk to a needle: the heuristic's pitch (`-12.000084`) was right to a hundredth of a cent, and the optimiser wandered off it (to `-11.46`) and never came back. Run 2 and 3 of the measurement left this target at 0.0686 after 1,500 renders.

So the heuristic's suggestions carry a `spread`, the width of the first step relative to the default (pitch 0.02, cutoff 0.3, envelope times 0.5, detune 0.5). A suggestion with a spread below `PRECISE = 0.1` (the pitch) is **pinned**: the warm runs and the first random-restart cycle hold it at the heuristic's value and run CMA-ES on the other axes only. From the second restart cycle (`PIN_CYCLES = 2`) the pin is released and the axis gets the full step again, so a wrong measurement (an octave error, a pitch that is not the oscillator's) costs renders and not the answer. The synthetic unit tests `a_pitch_measured_to_a_cent_is_kept_while_the_rest_is_searched` and `a_wrong_measurement_is_released_after_the_pinned_cycles` show both halves (they fail with `PIN_CYCLES` 0 and 1000 respectively), and `tests/match.rs` has the real-metric regression for `0x4D540000` (ignored in debug, 3 s in release).

The other suggestions narrow the first step instead (`v = u / scale` in the optimiser, box `[0, 1 / scale]`, scale at least `1e-3`): the default step of 0.15 on a +-48 semitone axis would be a 14-semitone jump.

## The heuristic (`heuristic.rs`)

`Heuristic::new(&Descriptors, &Performance)` and `suggest(&Patch, &FreeSet) -> Vec<Suggestion { addr, value, from, spread }>`. Pure, no renders. It reads the target's `Descriptors` (`enth describe`'s numbers), so it works for any target `describe` can measure. Each suggestion is made only when its parameter is free and its module is in the patch.

| Descriptor | Parameter | Rule (calibrated on the engine) | Measured on a rendered target |
| --- | --- | --- | --- |
| `envelope.attack_ms` | amp envelope `attack` | the descriptor is the time to within 1 dB of the peak: knob = descriptor / 0.77 (below 15 ms the descriptor reads the measurement floor and is taken as it is) | within 1.3x |
| `envelope.release_ms` | `release` | the -40 dB point: knob = descriptor / 0.5 | within 1.3x |
| `envelope.decay_ms`, `sustain_db` | `decay`, `sustain` | sustain: the descriptor is 1.15x the knob's level; decay: ratio table by sustain, 0.45 at 0 down to 0.01 at 1 | decay within 2x, sustain within 8 % |
| `pitch.f0_hz` | `semi` and `fine` of the first oscillator heard in the voice (`osc1` in a v1 patch) | the interval between the note played and the measured f0, whole semitones to `semi` and the cents to `fine` when both are free | semi exact |
| `spectrum.centroid_hz` | filter `cutoff` | a harmonic model of that oscillator's wave (saw, pulse, triangle, sine) through the filter's response (lp, hp, bp, with the patch's resonance), its centroid matched on a 1/12-octave grid from 20 Hz to 20 kHz; the model follows the engine's centroids within 1-13 % | within 1.6x |
| `detune.beating_hz` | `fine` of the second oscillator heard in the voice (`osc2`) | cents = 1200 log2(1 + beating / pitch) (the spike's rule) | - |

The cutoff depends on the waveform and the filter mode, so `suggest` takes the patch **with the categorical choice already applied**; the search calls it once per choice. It does not guess waveforms, resonance, drive, key tracking, filter envelopes, LFOs or effects.

**Heard in the voice** (lane HEU, S2b): an `osc` that is enabled with its level above 0, or with a route of non-zero depth on its level (the mask's test for a silent generator). An oscillator at level 0 that feeds an audio route (an FM operator into a `wt`'s PM input) is a modulator: its `semi` is a ratio, not the pitch, so the heuristic never tunes it, and a `wt` is never tuned. A patch whose enabled oscillators are all heard gets exactly the suggestions it got before ([r3.md](../r3.md#the-heuristic-tunes-what-is-heard-lane-heu)).

## Measured floor

Ten randomizer targets: `enth_challenge::random::target` for the level 1 and 2 presets (`PRESETS[level - 1].spec(1, 0x4D540000 + i)`, `i` = 0..4), rendered with the generated phrase at the scoring spec, metric v1, the free set the randomizer drew (the "drawn" set, 2-6 axes), search seed `1 + i`, `budget = 1500`, 4 workers, a release build. "Solved" is a distance at or below 0.005 in metric v1: a line I drew, about a tenth of the 0.06-0.08 that a pitch a few cents off costs on a level-2 target. What counts as solved in the game is SS's scorer's call. Reproduce with:

```
cargo build --release -p enth-solver --example match_floor
target/release/examples/match_floor --levels 1,2 --targets 5 --budget 1500 --workers 4 [--stop-at 0.005] [--no-heuristic] [--free observable]
```

| Setup | Median before | Median heuristic start | Median after | Solved | Median renders (max) |
| --- | --- | --- | --- | --- | --- |
| Drawn set, heuristic, full budget (no `stop_at`) | 1.5621 | 0.5049 | **0.0002** (worst 0.0026) | **10 of 10** | 1500 (used up) |
| Drawn set, heuristic, `stop_at` 0.005 | 1.5621 | 0.5049 | 0.0021 | **10 of 10** | **21** (574) |
| Drawn set, no heuristic, `stop_at` 0.005 | 1.5621 | - | 0.0064 | 5 of 10 | 800 |
| Observable set (11 axes), heuristic, `stop_at` 0.005 | 1.5621 | 0.4673 | 0.0051 | 5 of 10 (8 of 10 at 0.02) | 760 |
| Observable set (11 axes), no heuristic, `stop_at` 0.005 | 1.5621 | - | 0.1004 | 3 of 10 | 1500 |

By level (drawn set, heuristic, `stop_at` 0.005): level 1 median before 1.5085, after 0.0002, 6 renders; level 2 median before 1.5889, after 0.0035, 423 renders (574 at most). Six of the ten need 21 renders or fewer: the probe finds the right waveform and the heuristic's start is already inside the valley. "Before" is the start (init) patch's distance, 0.22-2.2 over the ten targets.

The heuristic is worth about 5 more solved targets of 10 on the drawn set and 2 more on the 11-axis set, and 40x fewer renders when it works. The observable set (the agent does not know which parameters were drawn) is the harder case and the one the GR1 CMA-ES floor should use alongside the drawn one: with 11 axes five of the ten targets end between 0.005 and 0.1 when the 1,500 renders are used up. A larger budget would close part of that; it was not measured.

**Cost.** A render at the scoring spec with the generated phrase takes roughly 15-30 ms of one worker (6-12 s for 1,500 renders on 4 workers, with other agents running on the machine); the search itself (CMA-ES on at most 11 axes, the heuristic) is negligible next to it. Results are bit-identical for 1, 2, 3 and 8 workers (`tests/match.rs`), and `match_floor` prints the same table (distances, renders, runs) for 1 and 8 workers over the ten targets.

**Golden challenges.** The golden challenge set (`tests/golden/challenges/`, lane GC) did not exist on this branch's base (GC had not started), so the solve rate above is on the randomizer's fixed-seed targets, the closest stand-in. Run the floor against the golden codes once they exist: the example takes its targets from `random::target`, and a `--code` flag is a few lines once CT's code type is wired. **Done through the CLI** (R1/S1 lane INT, 2026-10-20): `enth match --target <code> --free observable --budget 1500` on the golden challenges' 20 level codes, scored by `sound/1`, passes 11 of 20 (the untouched start 0 of 20), and on GR1's own 20 codes 12 of 20 (`content/gr1/floors.jsonl`; [r1s1-gates.md](../r1s1-gates.md), R11). On engine 0.3.0 (FU1 lane DRV, the filter drive's make-up gain) the golden codes still give 11 of 20 and GR1's give 13 of 20 (level 5 seed 1001 crosses the mark at 90.18 %).

## Determinism

A search is a pure function of its inputs and `SearchCfg::seed`. The maths is `libm` (no `mul_add`, no `powi`), the summation order is fixed, every ordering is `total_cmp` with an index tie-break, the random stream is `enth_dsp`'s `derive` and SplitMix64. The `Objective` contract (one distance per candidate, in input order, each a pure function of its candidate) makes the whole search identical for any worker count; `tests/match.rs` compares a serial `MetricWorker` with pools of 1, 2, 3 and 8 on a real target, and two different populations. `cmaes` has its own test: the same seed gives the same run, bit for bit.

## CMA-ES (`cmaes.rs`)

Ask-tell, Hansen 2016 defaults (population `4 + floor(3 ln n)`, the weights, `cs`, `damps`, `cc`, `c1`, `cmu`), the box by clamping the sample and adding a quadratic penalty to the fitness, the covariance's eigen-decomposition by cyclic Jacobi rotations, written in-crate (no linear-algebra dependency). `Cmaes::new(mean, sigma, lambda, lower, upper, seed)`, `ask()`, `tell(&fitness)`, `stop_reason()`. Ported from `spike-metric/src/cmaes.rs` with `powi` replaced by `libm::pow` and multiplications, and the random numbers from `enth_dsp::util::rng::Rng` with a Box-Muller `normal()` on `libm`. Non-finite fitness counts as `WORST_FITNESS = 1e300`. Tests: sphere, Rosenbrock, an ill-conditioned ellipsoid, the bounds, the restart signals, the same seed gives the same run, errors.

## Limits

- **Structure is not searched.** Only the parameters of the modules that are in the start patch move. Enable flags, routes, added or removed modules (the randomizer's level 5: second oscillator, filter, effect, LFO routes) are outside the search; the template decides them. `nearest` (cut to R2, a documented stub in `nearest.rs`) would choose a better start; until then a target whose structure the start lacks cannot be matched, and `match_floor` measures levels 1-2 only.
- **More than 32 categorical combinations** are walked one flip at a time (Expand), which finds a target several flips away only if each flip helps by itself. A target that needs two simultaneous flips from every neighbour is missed.
- **Automation and time-varying parameters** are not searched: the performance is fixed (`MetricTarget`'s), and a parameter is one number for the whole render.
- **Seeds** (`osc1.seed`, 65,536 values) are continuous axes in name only: the metric is flat or noise in them. Leave them out of the free set.
- **The heuristic assumes the first oscillator heard in the voice and the amplitude envelope** carry the pitch and the envelope descriptors, and the first filter the centroid. A patch that routes differently gets weaker suggestions, not wrong ones, because every suggestion is probed against the start before it is used. The probe is only as good as the distance, though: in create the objective preferred `fm_bass` with its FM operator tuned to a 1:1 ratio, which `sound/1` scores 78 % against the start's 87 % (S9), so the heuristic no longer tunes an operator at all. Open: the pitch is set on one oscillator as an absolute interval. In create the job's key is the clip's own pitch, so that oscillator's `semi` goes to 0 even in a stack where it is not the lowest (`reese`'s first saw at +12 over a sine sub drops an octave on a target whose pitch is the sub's); moving every oscillator of the stack together would keep its intervals.
- The distance is whatever the `Objective` returns. Metric v1 is provisional (ADR-0007: the listening test decides); SS's scorer replaces it without a change here.

## The phrase objective

Lane PHR's `enth phrase refine` (2026-12-15; [agent-cli.md](../agent-cli.md#judging-a-patch-in-a-phrase-enth-phrase)) plugs a second distance in through `Objective` from the CLI crate, with `search_with` and no heuristic; `search.rs`, `search/free.rs` and `heuristic.rs` are unchanged. Each candidate renders the whole phrase once (the performance cut at the last window's end) and is read on every window of the spec. The code is `crates/enth-cli/src/judge/`.

**Per window.** A short-time spectrum of the window's channel ($m = (L+R)/2$ or $s = (L-R)/2$; periodic Hann, the scalar FFT path, hop $N/4$; $N$ about 8 bins between the closest two partials, 2048 to 16384). A cell $c$ is one harmonic $k$ of one sounding voice in one frame: the bins within $\pm h$ of $k f_0(t)$ with

$$h = \min\Big(k f_0 \big(2^{w/2400} - 1\big),\ \tfrac14 \min(f_0, d)\Big)\ \text{held above two bins, plus } \tfrac{k}{2}\,\big|\Delta f_0\big|,$$

where $w$ is `width_cents`, $d$ the distance to the nearest other partial (more than a bin away) of any sounding voice, and $\Delta f_0$ the range of the fundamental over the middle half of the frame. With $E_c$ the cell's energy, $g_c$ the median energy per bin of the bins within $\pm f_0/2$ that lie outside every cell and its neighbouring bins (the level between the harmonics) and $W_c$ its width in bins, the partial's own energy is $e_c = \max(E_c - g_c W_c, 0)$. A **band** focus uses third-octave bands (at least two bins) as cells and $e_c = E_c$.

A target cell is scored when supported ($10 \log_{10}(E_c / W_c / g_c) \ge 6$ dB), or quiet ($E_c \le 10^{-5} \max E$), and not ambiguous (a partial of a second harmonic family found in that frame lies within its band plus $\max(0.01\,j f_1,\ 2$ bins$)$).

**A family that follows the notes** (lane JDG). A family at $f_1$ *follows* the notes sounding in a frame when every sounding fundamental $f_v$ (the focus's transpose added) is a whole multiple of it, $n_v = \operatorname{round}(f_v / f_1) \in 1..8$ with $|f_v / (n_v f_1) - 1| \le 2.5\,\%$, and some $n_v \ge 2$. Its partials then include every played partial, so as "another source" it would leave out nearly every cell. It is the instrument's **own** when one of these holds: the target is the instrument alone (`target_signal` `track` or `synth`); the reference's render has a family within 2.5 % of $f_1$ in that frame; the reference patch's audible pitched layers, each snapped to a ratio $p/q$ ($q \le 8$, within 20 cents) of the played note, have a common fundamental $g = \gcd$ of those ratios with $q / (n_v p)$ whole for every note (a sine at `semi -12` gives $g = 1/2$); or it follows a chord (two notes or more) and the spec names effects after the instrument (`target_fx_after`). An own family's cells are scored, the family search runs again without its partials for another source, and its share of the band is taken off the energy between the partials before "another source may dominate" is decided. When the reference's render lacks it in most of its frames, processing after the instrument may be present (`processing`). With $A = \sum_{c \in S} e^a_c$ and $C = \sum_{c \in S} e^x_c$ over the scored set $S$, and $\ell(v) = 10 \log_{10} \max(v, 10^{-6})$,

$$D = \frac{1}{|S|} \sum_{c \in S} \min\Big(\big|\ell(e^a_c / A) - \ell(e^x_c / C)\big|,\ 40\Big), \qquad \text{level} = 10 \log_{10}(C / A).$$

$D$ is 0 for an identical candidate and the same for any gain; a candidate with nothing in the scored cells scores 40. The target $a$ is the mix (reward) or the reference's render (protect).

**The objective** of a candidate is

$$J = \frac{\sum_{r} w_r D_r}{\sum_r w_r} + 4 \sum_{p} \Big( (D_p - b_p)^+ + \big(|\text{level}_p| - b^\ell_p\big)^+ \Big) + G,$$

over the reward windows $r$ (weights $w_r$) and the protect windows $p$ (bounds $b_p$, $b^\ell_p$), where the guards' penalty $G$ adds, per window, $\tfrac12 (\text{moved} - 20)^+$ for the notes (cents from the performance, or from the reference's), 10 for gaining or losing a sub-octave, $2o + 2$ when it drowns, and 40 for silence. With $B$ the band's energy and $I$ the energy on the partials' bands summed over the window's frames, a candidate's drowning is

$$\delta = 10 \log_{10} \frac{B^x - I^x}{B^a - I^a} - \text{level},$$

its energy between the partials against the comparison side's, its partials level-matched. In a reward window $o = \min(\delta - 3,\ \delta - \delta_{\text{ref}} - 3)$ with a reference (else $\delta - 3$): more than the target has there, and more than the reference does. In a protect window the comparison side is the reference's render, so $o = \delta - b^d_p$ with the window's `drown_bound_db` $b^d_p$ (default 3, lane JDG). It drowns when $o \ge 0$. `score` in the output is $J - G$. A non-finite $J$ is `FAILED`.

**The notes guard reads the patch first** (lane JDG). A candidate's own tuning is known exactly: per generator with `semi` and `fine`, those values and whether it is heard (enabled, a level above 0 or a route into it), the voice's glide, and every route into a generator's `semi` or `fine` (with its source's settings). When that is the reference's (or, with no reference, every heard layer sits within 20 cents of a whole octave of the played note, one of them at the note, and nothing moves the pitch), the candidate plays the performance's notes and neither the cents term nor the sub-octave term applies, whatever the spectrum suggests: a drive's intermodulation can put a layer under the focus between the played partials. Otherwise the estimate decides as above, and the output lists what differs (`tuning_differs`).

**Where the pitch comes from** (lane JDT, 2026-12-15; the table of pitch facts is in [agent-cli.md](../agent-cli.md#where-the-pitch-comes-from-lane-jdt)). The tuning is read per module kind from one table: a layer is a heard pitched generator or a voice effect that rings at its own pitch when something excites it (`string`, `comb`, `modal`; a `ladder` from 95.2 % resonance), so noise into a `string` is pitched. A resonator plays MIDI pitch $60 + \kappa (m - 60) + s$ for the note $m$, its key tracking $\kappa$ and `semi` $s$; the differences carry their size in cents ($100\,\Delta s$; $12\,\Delta\kappa_\%$ per octave from middle C; $-1200$ for a `comb`'s feedback crossing 0). A layer that does not follow the note fully ($\kappa < 1$) does not play the notes as written.

**Partials that are not harmonics** (lane JDT). With a reference whose partials are computable and not harmonic within a window (some component's partial up to `max_harmonic` lies more than $w/4$ cents from a whole harmonic of its own fundamental, or a component has $\kappa < 1$), a cell is a partial $j$ of a component $q$ of the reference instead of a harmonic: at $r_{q,j}\, f_q(t)$ with $f_q$ the component's fundamental for the sounding note (its `semi`, `fine` and $\kappa$, the focus's transpose added) and $r_{q,j}$ its ratio: $j$ for a harmonic component, $j \sqrt{(1 + B j^2)/(1 + B)}$ for a stiff `string` ($B = 0.004\,s^3$, $j \le 8$: the engine's four allpass sections follow the law to about the 8th partial and fall under it above), the engine's ratio list for `modal` (after `structure`; levels above −60 dB and a strike-position weight of at least 0.01) and `partials` (after `stretch` and `detune`), up to $0.45\,f_s$. A partial of a later component within a bin of one already placed for the same voice is the same cell. The half-width is the formula above with the component's fundamental $f_q$ for $f_0$ and the partial's travel $r_{q,j}\,|\Delta f_q|/2$; the gaps lie within $\pm \rho/2$ and the pitch search within $\min(150\text{ ct},\ 0.45\,\rho)$, $\rho = \min(f_q, d)$ instead of $f_0$; the floor's fallback span is $1.5\,\rho$; there are no half-way points, so no sub-octave term. Everything else (scoring, $D$, the guards, $J$) is as above. When every component is harmonic within the window, the cells are the harmonics and every number is as before (lane JDT compared the 79 lines `tests/phrase.rs` prints: the same numbers; one gains the size `(+45 cents)` in its words).

**Determinism.** Every reading is a pure function of its candidate: `f64` sums in a fixed order, `libm` through `enth_dsp::util::math`, medians by `total_cmp`. The CLI's `PhraseObjective` maps a batch with rayon's indexed `par_iter` and collects by index, so the search is the same for any `--workers` (`tests/phrase.rs` compares 1 and 3).

**Limits.** The search moves parameters only (one number each for the whole phrase); what changes over the phrase must come from the patch's own modulation or the performance, or (`--macro-base`) the base a macro sweeps from. A target cell another source masks is left out, so a window the other source fills has few scored cells and a distance that says little (the evidence words say so, and give the share of the window's cells left out as shared). The second-family search finds one family per frame besides the instrument's own; two sources whose partials coincide are not separated (lane JDG measured why a vibrato or onset split does not fit these frames: [agent-cli.md](../agent-cli.md#judging-a-patch-in-a-phrase-enth-phrase)). Not tried on a real mix.

### Per-window results and constraints (lane HOK, for refine)

Lane HOK added the two hooks refine needs and left refine as it is ([r3.md](../r3.md#two-search-hooks-for-phrases-lane-hok-2026-12-15)): `Objective::evaluate` returns each candidate's distance with a vector of components beside it, and `search_constrained` takes `Constraint`s on those components. A candidate outside a bound is infeasible: it ranks after every feasible one, infeasible ones by how far they break their bounds, and its distance is never traded against the bound. How refine would adopt them:

1. **Components.** `PhraseObjective` overrides `evaluate` with the readings it already makes, in a fixed order: per reward window $D_r$; per protect window $D_p$ and $|\text{level}_p|$; per window the guards' parts (cents moved, the sub-octave flag, the drowning excess $o$, silence). The order is the spec's window order, so a component's index is known before the search.
2. **The distance** becomes the reward term alone, $\sum_r w_r D_r / \sum_r w_r$; the $4\,(\cdot)^+$ penalties and $G$ leave $J$.
3. **The bounds** become constraints: `at_most(D_p, b_p)` and `at_most(|level_p|, b^ℓ_p)` per protect window; `at_most(moved, 20)` per window; the sub-octave flag and silence `at_most(…, 0)`; drowning `at_most(o, 0)`.
4. **The search** is `search_constrained(&start, &free, None, &mut objective, &cfg, &bounds, &mut cb)` in place of `search_with`; the CLI's `--workers` pool implements `evaluate` the way it implements `distances` (indexed `par_iter`, collected by index), so 1 and N workers stay identical.
5. **The output** reads `SearchResult::components` for the per-window scores of the best (no extra render) and `feasible`: when no candidate keeps every bound, the result is the one that breaks them least, and the command says which bound and by how much instead of returning it as a pass.

What to measure before switching (rule 14): the penalty lets a candidate buy a large reward gain with a small protect excess, a constraint does not. On the judge's material (lane JDG's saturated targets and drowning protects) compare the current $J$ against the constrained form for the reward reached, the protect windows kept and the renders to the first feasible candidate; a start that is itself infeasible spends its first batches on the violation alone. `INFEASIBLE` is 5,000, far above every $J$ term (each $D$ is at most 40), so the ranks never mix. Freeing macros (`FreeSet::new_with_macros`) is the other hook: refine could move a macro the performance does not move (a macro the performance moves is overwritten from its first move on, so only its value before that would count).

### Constraints in refine (lane GFT, 2026-12-15)

Lane GFT built the plan above behind a flag, `enth phrase refine --bounds constraints` ([agent-cli.md](../agent-cli.md#judging-a-patch-in-a-phrase-enth-phrase)), and kept the penalty as the default. Two departures from the plan: the components are not the readings themselves but each rejecting guard as a value against its limit, computed once in the judge (`judge::Bound`, `constraint_components`, `constraint_limits`; per window, in the order silence, protect distance, protect level, notes' cents, sub-octave, drowning excess, with the limit filled in where a guard does not apply), so a candidate is feasible exactly when the verdict does not reject it (a unit test walks readings on both sides of every threshold, with and without a reference); and each component is multiplied by its guard's slope (4, 4, 0.5, 10, 2, 40: a power of two or a 0/1 flag, so no verdict moves), so that infeasible candidates rank by what the penalty would charge. The distance is the reward term alone, $\sum_r w_r D_r / \sum_r w_r$ (0 when no reward window scores), which inside every bound equals $J$: the two forms rank feasible patches the same and differ only in how they treat the rest.

**The A/B** (rule 14; `crates/enth-cli/tests/phrase.rs`, `refine_bounds_ab`, ignored: `cargo test --release -p enth-cli --test phrase refine_bounds_ab -- --ignored --nocapture`). Paired runs, the same start, spec, seed and budget in both forms, the reward as `enth phrase refine` prints it (4 significant digits). Cases: lane PHR's kit with its refine spec (the scoop window with the 30 to 200 Hz protect window; from the kit's start with `--free filter1,env2 --protect env2.release`, and from its noisy patch with the noise free) and with its three partial windows against the start as reference (from the noisy patch with the noise free, and from the +45 cent patch with `osc1.fine` free); lane JDG's sub-bass kit with the round trip's spec (held-bend, g2-a2 and the 30 to 120 Hz low-end protect window, the dry bass as reference, the mix as target) from its `edge` candidate with `--free filter1,osc1.level,osc2.level`, and once with both saws' `fine` free too. GFT's runs started from the kit's `edge` as it then was (4 dB drive, master -7 dB), which breaks the low-end window's level bound itself (3.56 dB against 1), so they start infeasible; lane GFD found that this trim went the wrong way (the drive takes 2.56 dB off the low end, and the round trip's own `edge` makes its level up and keeps the window, 0.83 dB over in REAPER), kept those rows as "from a trimmed edge" and added the kit's corrected `edge` (master -3.5 dB, 0.06 dB under the dry bass, feasible) as "from edge". The trimmed rows are GFT's, reproduced to the digit. "Never" is a run whose trace did not reach the other form's final result; "n/a" a run whose other form ended rejected.

| case | budget | reward, penalty: median (seeds 1-5) | reward, constraints | rejected: penalty, constraints | renders constraints needed to reach penalty's result (per seed) | renders penalty needed to reach constraints' |
| --- | --- | --- | --- | --- | --- | --- |
| PHR scoop, from the start | 60 | 10.720 (11.080 10.720 10.700 10.920 10.720) | 10.840 (10.840 11.070 10.700 10.890 10.810) | 0/5, 0/5 | 13 never 58 58 never | never 31 58 never 13 |
| PHR scoop, from the start | 120 | 10.700 (10.890 10.720 10.700 10.700 10.670) | 10.810 (10.840 10.760 10.700 10.880 10.810) | 0/5, 0/5 | 67 never 58 never never | never 49 58 67 13 |
| PHR scoop, from the start | 200 | 10.690 (10.650 10.700 10.700 10.690 10.670) | 10.760 (10.790 10.760 10.700 10.680 10.810) | 0/5, 0/5 | never never 58 130 never | 148 49 58 never 13 |
| PHR scoop, from a patch that drowns | 60 | 11.790 (11.460 11.860 11.790 11.510 11.790) | 11.790 (11.460 11.860 11.790 11.510 11.790) | 0/5, 0/5 | 60 54 60 60 54 | 60 54 60 60 54 |
| PHR scoop, from a patch that drowns | 120 | 11.220 (11.120 10.850 11.660 11.400 11.220) | 11.220 (11.120 10.850 11.660 11.400 11.220) | 0/5, 0/5 | 114 120 114 120 114 | 114 120 114 120 114 |
| PHR scoop, from a patch that drowns | 200 | 10.980 (10.920 10.850 11.330 10.990 10.980) | 10.980 (10.920 10.850 11.330 10.990 10.980) | 0/5, 0/5 | 174 124 194 174 184 | 174 124 194 174 184 |
| walk spec, from edge | 60 | 1.154 (1.154 1.154 1.154 1.154 1.154) | 1.154 (1.154 1.154 1.154 1.154 1.154) | 0/5, 0/5 | 4 4 4 4 4 | 4 4 4 4 4 |
| walk spec, from edge | 120 | 1.144 (1.154 1.144 1.137 1.145 1.142) | 1.144 (1.154 1.144 1.137 1.145 1.142) | 0/5, 0/5 | 4 108 116 76 120 | 4 108 116 76 120 |
| walk spec, from edge | 200 | 1.140 (1.154 1.140 1.136 1.138 1.140) | 1.140 (1.154 1.140 1.136 1.138 1.140) | 0/5, 0/5 | 4 140 164 172 140 | 4 140 164 172 140 |
| walk spec, from edge, tuning free | 60 | 1.154 (1.154 1.154 1.154 1.154 1.154) | 1.154 (1.154 1.154 1.154 1.154 1.154) | 0/5, 0/5 | 4 4 4 4 4 | 4 4 4 4 4 |
| walk spec, from edge, tuning free | 120 | 1.154 (1.154 1.154 1.154 1.154 1.154) | 1.154 (1.154 1.154 1.154 1.154 1.154) | 0/5, 0/5 | 4 4 4 4 4 | 4 4 4 4 4 |
| walk spec, from edge, tuning free | 200 | 1.154 (1.154 1.154 1.154 1.154 1.154) | 1.154 (1.154 1.154 1.154 1.154 1.154) | 0/5, 0/5 | 4 4 4 4 4 | 4 4 4 4 4 |
| walk spec, from a trimmed edge | 60 | 1.227 (1.291 1.260 1.222 1.227 1.226) | 1.227 (1.291 1.260 1.222 1.227 1.227) | 0/5, 0/5 | 60 52 36 44 never | 60 52 36 44 28 |
| walk spec, from a trimmed edge | 120 | 1.222 (1.224 1.226 1.222 1.205 1.212) | 1.222 (1.224 1.226 1.222 1.205 1.217) | 0/5, 0/5 | 100 116 36 116 never | 100 116 36 116 100 |
| walk spec, from a trimmed edge | 200 | 1.205 (1.201 1.199 1.222 1.205 1.212) | 1.205 (1.201 1.199 1.222 1.205 1.216) | 0/5, 0/5 | 188 196 36 116 never | 188 196 36 116 100 |
| walk spec, from a trimmed edge, tuning free | 60 | 1.661 (1.584 1.360 2.034 1.661 2.421) | 1.991 (1.722 1.360 1.991 2.065 2.648) | 3/5, 4/5 | n/a 49 n/a never n/a | n/a 49 n/a n/a n/a |
| walk spec, from a trimmed edge, tuning free | 120 | 1.661 (1.584 1.360 2.336 1.661 1.944) | 2.065 (2.257 1.360 1.661 2.065 2.331) | 2/5, 3/5 | n/a 49 85 never n/a | n/a 49 never n/a n/a |
| walk spec, from a trimmed edge, tuning free | 200 | 1.598 (1.560 1.360 2.336 1.661 1.598) | 2.257 (2.257 1.360 1.499 2.304 2.331) | 2/5, 3/5 | n/a 49 85 never n/a | n/a 49 never n/a n/a |
| PHR partials, from a patch that drowns | 60 | 11.860 (12.010 12.190 11.440 11.860 11.460) | 11.860 (12.010 12.190 11.440 11.860 11.460) | 0/5, 0/5 | 44 52 60 60 60 | 44 52 60 60 60 |
| PHR partials, from a patch that drowns | 120 | 10.880 (11.340 11.930 10.820 10.880 10.690) | 10.880 (11.340 11.930 10.820 10.880 10.690) | 0/5, 0/5 | 120 120 120 116 116 | 120 120 120 116 116 |
| PHR partials, from a patch that drowns | 200 | 10.670 (10.690 10.910 10.670 10.670 10.670) | 10.670 (10.690 10.910 10.670 10.670 10.670) | 0/5, 0/5 | 188 200 188 140 196 | 188 200 188 140 196 |
| PHR partials, from a +45 cent patch, tuning free | 60 | 10.380 (10.380 10.370 10.260 10.390 10.460) | 10.310 (10.160 10.510 10.310 10.120 10.580) | 0/5, 0/5 | 36 never never 44 never | never 20 20 never 44 |
| PHR partials, from a +45 cent patch, tuning free | 120 | 10.240 (10.250 10.140 10.190 10.270 10.240) | 10.120 (10.160 10.160 10.100 9.906 10.120) | 0/5, 0/5 | 44 never 84 52 116 | never 76 never never never |
| PHR partials, from a +45 cent patch, tuning free | 200 | 10.120 (10.200 10.040 9.890 10.120 10.140) | 10.050 (10.050 10.160 10.010 9.906 10.120) | 0/5, 0/5 | 44 never never 52 116 | never 76 188 never never |

Constraints win one case (the +45 cent start with the tuning free: a lower median at every budget), lose two (the scoop from the start, by 0.07 to 0.12 dB; the round trip's spec from the trimmed edge with the tuning free, where neither form always finds the protect window's bound from that start and constraints end rejected in 3 of 5 runs against 2), and tie the other three, where every candidate the search tried that kept the start's bounds ranked the same in both. Lane GFD's two cases from the corrected edge tie too: run for run the same result, and with the tuning free neither form found anything better than the start in 200 renders. From a start that keeps its bounds neither form ended rejected in any run, and the constrained one cannot (the start ranks before every infeasible candidate); from the +45 cent start, which breaks the notes bound, both always got back inside it. A mixed result: the penalty stays the default and `--bounds constraints` is there for a caller that must never trade a bound for reward. Not measured: other budgets, other kits, a start that drowns its windows (the kit's noisy patch does not, against either spec).

## Closest (`closest.rs`, R2 lane CLS)

- Date: 2026-10-21. Crate: `crates/enth-solver` (same layer, same rules: no threads, clocks, I/O or global RNG; builds for wasm32).
- What it is: the **"How close am I?" button** of a lesson ([learn.md](../learn.md), "Knob feedback"; design §7, layer 3). After a failed Submit, it runs CMA-ES from **the player's own patch** over the step's editable parameters (usually 1 to 4) and answers the nearest patch that **passes the round**, with per-parameter deltas. It is a button with progress and cancel, never live (a scoring render costs 15 to 40 ms), and using it makes the redo a sibling challenge, as a Reveal does.
- Not `nearest`: that name is R3's (the nearest preset as a start, filled by R3a's k-NN retrieval). The two stay apart.

### API

```rust
use enth_solver::closest::{ClosestCfg, ClosestJob, RoundSerial, closest, closest_with};

// The job is solver-native, so enth-learn (same layer) never calls this crate and the shell's worker composes nothing.
let job = ClosestJob { round: &prepared_round, patch: &players_patch, free: &editable_set, budget: 300 };
let found = closest(&job, &mut RoundSerial::new(), &ClosestCfg::default())?;          // runs to the end
let found = closest_with(&job, &mut pool, &cfg, &mut |p| !user_pressed_cancel(p))?;   // progress and cancel
```

| Piece | Meaning |
| --- | --- |
| `ClosestJob { round, patch, free, budget }` | `round`: the `PreparedRound` whose scorer decides what passes; `patch`: the player's patch, where the search starts and what "closest" is measured from; `free`: the parameters that may move; `budget`: the most renders, the first (the player's own patch) included. **Hard**: no batch overshoots it. `DEFAULT_BUDGET` is 300 |
| `ClosestEval` | scores a batch against the round, results in input order. The caller owns parallelism: `RoundSerial` is one thread; a pool calls `closest::reading(round, patch)` per candidate (`examples/support/round_pool.rs` is a scoped-thread version) |
| `Closest` (the result) | `patch` (the player's patch with the free parameters set; if nothing passed, the candidate nearest to passing), `deltas`, **`passed`**, `percent`, `start_percent`, `distance`, **`renders`**, `first_pass_renders`, `stop` |
| `Delta` | per free parameter, in the order of `free`: `addr`, `from` and `to` (plain units), `norm` (the signed move on the knob's normalised 0-1 axis; for a categorical parameter 0 or 1), `categorical`; `moved()` |
| `Progress` | after every batch: `renders`, `budget`, `passing` (the nearest passing distance so far), `percent` |
| `ClosestStop` | `StartPasses` (the player's patch already passes: one render, answer is that patch), `Converged`, `Budget`, `Cancelled` (the callback returned `false`), `Exhausted` (only categorical parameters free and all scored) |
| `ClosestError` | `code()` and `hint()` like `SearchError`: the search codes (`no_free_parameters`, `unknown_param`, `bad_search_cfg`) plus `bad_closest_cfg`, `start_unscorable`, `evaluator_count` |

**Budget and cancel.** `budget` is a count of renders and is never exceeded (a batch that does not fit is cut short; a cut-short CMA-ES generation is not told to the optimiser). The solver reads no clock, so a wall-clock cap lives in the caller's callback; `false` from it ends the search at the next batch boundary with `Cancelled`, and the result is still the best candidate scored so far. Every returned patch was really scored (never the optimiser's mean), and the answer is never ranked below the player's own patch (which is one of the candidates).

**What "closest" means.** Knob travel: the Euclidean distance on the free parameters' normalised 0-1 axes (an octave of cutoff is the same step everywhere), plus `flip_cost` (1.0, a whole knob's travel) for each categorical parameter that changes. Candidates are ranked by **feasibility** (CMA-ES uses only ranks, so the scale of the terms never matters): a passing candidate costs its knob distance, a failing one costs more than any knob distance plus its sound distance in just-noticeable steps, a candidate that cannot be scored is last. While nothing passes the search descends the scorer's own distance (as `match` does); once something passes it slides along the pass boundary towards the player's patch. There is no target-driven start: the heuristic of `match` is off, so the answer never jumps to the target's descriptors.

**Stopping.** The player's patch is scored alone first (a pass ends the job there). Without a categorical parameter free the search settles when the nearest passing distance has improved by less than `tol` (3 % of itself, 0.002 absolute) over `patience` (3) generations, and the run that found a pass is the last (no random restart after it, which would only find a farther patch). With categorical parameters free the top `choices` (3) choices each get a run. A settled search ends with a **polish**: bisection on the segment from the player's patch to the nearest pass, 3 candidates a round for 3 rounds (9 renders), which finds the boundary to 1/64 of the way with one parameter free and removes slack along the path with more.

**What it promises.** *A* nearby passing patch, within about 10-30 % of the travel of a run several times as long (see [open ideas](#open-ideas-closest)); not the provably nearest. A `passed: false` answer means "not found within the budget" (the free set may not be able to pass the round at all), so a caller must not present its deltas as a solution.

### Determinism

The result is a pure function of the job and `ClosestCfg`. The evaluator contract is `search`'s: one reading per candidate, in input order, each a pure function of its candidate (call `reading` per candidate and nothing else). The population (`lambda`) is a setting, never derived from the worker count, so 1 and 8 workers give the same `Closest`, bit for bit. The tests:

- `tests/closest.rs` runs real generator v1 rounds (level 2 and 3 presets) through the real scorer (`score_round`): `the_result_is_identical_for_any_worker_count` compares `RoundSerial` with pools of 1, 2, 3 and 8 workers and a second run of the 8-pool (`assert_eq!` on the whole `Closest`), `the_population_is_a_setting_and_results_follow_it_not_the_pool` does it for `lambda` 8 and shows that another `lambda` is another search, and `a_waveform_among_the_free_parameters_is_searched_too` compares 1 and 8 workers with a categorical parameter free. The others check that the answer passes by the round's own verdict and is no farther than the target's own settings, that a passing start costs one render, that the budget is hard and a callback cancels, and that a round the free set cannot pass returns the nearest to passing.
- `closest.rs` has 10 unit tests on analytic landscapes (a ball around a target in the free axes: the nearest pass lies on the segment to it, a radius short of the target, for 1 to 4 axes; the same inputs give the same answer, the seed is an input; refusals carry a code and a hint; a candidate that cannot be scored ranks last).
- `examples/closest_cost.rs` runs every job on every worker count asked for (`--workers 1,8`) and **stops if the answers differ**, so the table below is also a determinism check over 66 jobs.

### Cost on lesson-like starts

A lesson's Recreate step is a generated round whose every other control is already set and whose editable set is 1 to 4 parameters. Each row is a generator v1 round (`PRESETS[level - 1].spec(1, 0x434C0000 + i)`) with the target patch's `k` randomized parameters taken back out of place: the first `k` of the order a course meets the controls in (cutoff, resonance, attack, release, pitch, ...) that the round moves, knobs only. Two kinds of start: **untouched** (the `k` parameters at the template's values: the step as it opens) and **partial** (each moved half-way to the target's value on its axis: a try that is not there yet). Ten rounds: level 2 seeds 0-4 and level 3 seeds 0, 1, 2, 4, 6 (3 and 5 repeat a target; `k = 4` exists on level 3 only, level 2 moves at most three of these). Default settings, `budget 300`, 1 and 8 workers. Seven jobs whose partial start passes anyway cost one render each (0.04 s) and are left out of the table.

```
cargo build --release -p enth-solver --example closest_cost
target/release/examples/closest_cost --levels 2,3 --rounds 5 --ks 1,2,3,4 --starts untouched,partial --workers 1,8 --budget 300 [--verbose]
```

| k | start | rounds | passed | renders, median (max) | first pass, median | knob distance, median | distance / the target's own | seconds, 1 worker, median (max) | seconds, 8 workers, median (max) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | untouched | 10 | 10/10 | 40 (54) | 7 | 0.091 | 0.66 | 1.86 (2.26) | 0.65 (1.44) |
| 1 | partial | 7 | 7/7 | 38 (50) | 7 | 0.047 | 0.50 | 1.54 (2.05) | 0.63 (1.20) |
| 2 | untouched | 10 | 10/10 | 61 (82) | 15 | 0.110 | 0.54 | 2.43 (3.42) | 0.85 (1.09) |
| 2 | partial | 8 | 8/8 | 52 (64) | 13 | 0.040 | 0.42 | 2.36 (3.46) | 0.66 (0.98) |
| 3 | untouched | 8 | 7/8 | 73 (300) | 24 | 0.154 | 0.77 | 3.02 (11.29) | 0.96 (3.15) |
| 3 | partial | 7 | 7/7 | 73 (206) | 20 | 0.071 | 0.42 | 3.08 (7.72) | 0.88 (2.34) |
| 4 | untouched | 5 | 4/5 | 74 (300) | 32 | 0.206 | 0.57 | 3.01 (12.75) | 1.00 (3.23) |
| 4 | partial | 4 | 4/4 | 66 (98) | 23 | 0.168 | 0.64 | 2.57 (4.10) | 0.68 (1.05) |

**57 of 59 passed**, 4,280 renders in all; 1 and 8 workers gave identical results on all 66 jobs. All 57 passes stopped by settling; the 2 failures used the whole budget of 300. For `k` of 1 or 2 every pass was found within 39 renders; for `k` of 3 or 4 the median first pass is at render 20 to 32. The typical job ends in 40 to 75 renders: 1.5 to 3 s on one worker and about 1 s on eight.

- **Distance.** The median answer is 42 to 77 % of the knob travel to the target's own settings (`tgtdist`): the nearest passing patch is usually next door to the player's, not at the target. In 1 of 57 (level 2 seed 4, `k = 3`, partial: 0.094 against 0.081) the answer is a pass farther away than the target's own settings.
- **Seconds.** The 8-worker speed-up is 3.3x over the table (180 s against 55 s of wall time in all), not 8x: a generation is `lambda` candidates (4, 6, 7 and 8 for `k` of 1 to 4), and the pool cannot be busier than that. A larger `lambda` fills a pool but costs renders (below).
- **Load.** Measured 2026-10-21 on a 12-thread VM under the exclusive build lock (`flock -x /tmp/enth-quiet.lock`, acquired at once), but the machine was not idle: the load average was 3.7 at the start and 5.6 at the end (other agents' sessions and the desktop do not take the lock). A render cost 42 ms serial and 13 ms effective on eight workers in this run, against 15 to 30 ms on a quiet machine, so **the seconds are upper bounds**; renders and distances do not depend on load.
- **With a categorical parameter free** (`--mixed --ks 2,3 --budget 400`: the waveform joins the free set when the round moves fewer than `k` of the course-order knobs, which happens in 2 of the 10 rounds, level 2 seeds 1 and 2, at `k = 3`; `osc1.wave` is then free beside the cutoff and the resonance): both passed, one at 332 renders (settled) and one at the budget of 400 (first pass at render 255), with distances of 1.13 and 1.41 that the flip cost (1.0) dominates. Give such a set a budget of 400 or more.

### The button (lane LFU)

The plugin's "How close am I?" runs this search on a lesson's Recreate step after a Submit that did not pass: `ClosestCfg::default()` within 300 renders, or "look harder", `patience` 15 and `tol` 0 within 1,000 (the long runs [below](#open-ideas-closest)), on the game worker's `RoundPool` (scoped threads, the serial answer for any count), with its renders reported after every batch and a cancel that ends it within one. The Learn view words each move by its share of the knob's travel (the session's `move_size`: under 2 % stays, under 8 % a touch, under 25 % a little, more a lot; a categorical change is a switch) and shows exact values only after a reveal; an answer with `passed: false` is shown as "no passing sound found", never as moves (docs/learn.md, "Learn follow-ups").

### Settings (`ClosestCfg`, `Default` is what the button uses)

| Field | Default | Meaning |
| --- | --- | --- |
| `seed` | 1 | the seed of every random choice (`search`'s stream, `derive(seed, "MATCHSEA")`) |
| `lambda` | 0 | population of the first CMA-ES run; 0 is Hansen's default for the number of continuous axes (4, 6, 7, 8 for 1 to 4). A setting, never derived from a worker count; pick a multiple of the pool size to keep it busy |
| `sigma` | 0.1 | first CMA-ES step in the normalised 0-1 units around the player's patch |
| `flip_cost` | 1.0 | what changing one categorical parameter costs, in knob-distance units |
| `choices` | 3 | how many categorical choices get a run (ranked by one score at the player's own continuous settings, a weak guide: raise it, and the budget, for a set that mixes a waveform with several knobs) |
| `tol`, `patience` | 0.03, 3 | settled: the nearest passing distance gained less than `tol` of itself (and 0.002) over `patience` generations |

The defaults came from sweeps over the same 59 jobs (budget 300; the tool is `closest_cost` with `--sigma`, `--lambda`, `--patience`, `--tol`). Around `patience` 4 and `tol` 0.02 (57 of 59 in 4,797 renders): `sigma` 0.05 passed 56 in 4,271 renders and 0.2 passed 55 in 4,987; `lambda` 8 passed 57 in 5,529; `patience` 8 with `tol` 0.01 passed 57 in 6,671. The defaults pass 57 in 4,280. No setting passed more than 57, and the defaults are among the cheapest that reach it.

### Known failure modes

Two of the 59 jobs did not pass in 300 renders (level 2 seed 0 `k = 3` untouched, level 3 seed 6 `k = 4` untouched). Both look like **multi-scale landscapes**: axes whose pass region is of very different scale in the same free set. A long run (below) finds the pass of the first, at render 602, and not of the second, at 1,000 renders.

- **Precision next to plateaus.** Level 2 seed 0 frees `filter1.cutoff`, `filter1.resonance` and `osc1.semi`. The pitch is a needle (see [the pitch is a needle](#the-pitch-is-a-needle-so-a-precise-pitch-is-pinned)): `osc1.semi` must be right to about 1e-4 semitone, and the search does find it (+12.000, the target's), but meanwhile the resonance has moved 3 % of its knob towards a target that is 31 % of the knob away (13.1 against 41.5), and the best sound score is 85.6 % against the pass mark of about 90 %. CMA-ES has one step size for all axes, and these want very different ones (the lane's diagnosis; not separately proven). In the lane's first baseline the same shape showed with an envelope `sustain` whose pass region was a 0.02-wide sliver at 0.04 of its linear 0-100 axis, and 1,200 renders did not fix those rows.
- **A corner.** Level 3 seed 6 frees `filter1.cutoff`, `filter1.resonance`, `env1.attack` and `env1.release`. The search ends with the attack at 0 ms (the target has 94.3 ms) and the release at 4.9 ms (the target has 358 ms), at the bottom of both axes, 0.72 of knob travel from the start, with 80.8 % at best. Why it goes there was not worked out.
- **A pass farther than the target's own settings** (1 of 57): the search settled on a pass region farther out, and the polish only slides along the segment towards the start, so it cannot find a nearer region elsewhere. The answer is a pass, but not a near one.
- **A categorical choice is ranked roughly** (one score at the player's own continuous settings), so a waveform that only works with different knobs can be missed unless `choices` is raised.

None of these returns a wrong answer: a pass is a pass by the round's own scorer. They return `passed: false` (with the candidate nearest to passing), which the Learn view must read as "I could not find one", not as "this step cannot be passed".

### Open ideas (Closest)

- **Per-axis scaling: tried, no gain, reverted.** Probe renders along each free axis to scale CMA-ES's first step per axis (an additive `Search::set_axis_scales` in `search.rs`). On the first baseline's 66 jobs it passed 54 against 55 and gave a larger median distance in 6 of 8 rows (for example `k = 4` untouched 0.39 to 0.78); the other two rows (`k = 1`) were equal. `search.rs` is untouched.
- **Long runs: smaller answers, and one more pass, for several times the renders.** `--patience 15 --tol 0 --budget 1000` on the 24 searched jobs of this table with `k` of 3 or 4 (8 workers) passed 23 of 24 (the defaults, 22): level 2 seed 0 now passes, at 717 renders (first pass at 602), and level 3 seed 6 still fails (0.91 away, 80.8 %). Of the 22 jobs that passed both ways the distance was the same or smaller on all (mean 13 % smaller, up to 39 %: for example level 3 seed 0 `k = 4` untouched 0.182 to 0.126), at 3.4x the renders in all (the lane's earlier measurement on the first baseline: 2 to 30 % smaller for 2.5x). The button's default is the cheap run; a "look harder" mode could be the long one.
- **Multi-scale failures** want something other than more renders: a per-axis step learned from a first few generations (the covariance adaptation does this, slowly), a separate bisection on the axes that are needles (pitch), or taking the pin idea from `match` (hold a precisely measured axis, search the rest). Not measured.
- **The pool.** The 3.3x speed-up on 8 workers is a `lambda` limit; speculative extra candidates would fill the pool but change the search (they would have to be a setting, not a worker count).
