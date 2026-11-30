# The differentiable polish (lane DPL, an experiment)

- **Status: built and measured on what exists today (S2b wave 1, 2026-11-30). Verdict: [do not ship it yet](#the-verdict).** The twin passes its fidelity checks. The measurement the plan asks for (on lane EVD's targets with `base0`'s finalists, under lane CRO's guarded objective, read by lane HOM's measures) cannot run yet: EVD's sets merged during this lane, the other pieces have not. What ran instead is the same protocol on the 30 GR3 dev targets, and it is **provisional**. [What is pending](#what-is-pending-and-the-commands) has the commands.
- **In one line:** the twin reproduces the engine (all 144 comparisons under 1 % of a just-noticeable step), and its polish beats CMA-ES in 43 of 51 pairs at equal CPU time and create's own continued search in 42 of 50. But the margin is 1 to 4 % of a just-noticeable step, 15 % of create's finalists carry a global effect the twin cannot handle, and a finite-difference gradient inside the Rust search would reach about 96 % of the gain with no twin at all.
- Code: `ml/enth_ml/polish/` (Python, never shipped, in no cargo or CI build), tests `ml/tests/test_polish_*.py`. No Rust file is edited. The real engine is reached only through the `enth` CLI.
- Why it exists: your ruling of 2026-11-30 ([phase-s2b.md](phase-s2b.md#decided-on-2026-11-30), decision 25). A full differentiable copy of the engine is on the research report's out-of-reach list; this is a copy of the smooth end only, used to take gradient steps on create's finalists, and it ships only if it beats CMA-ES polishing.

## The idea, and the rule it lives under

Create's search is CMA-ES over a patch's parameter values. The research says 90 % of such a search's gain comes in the first tenth of its budget; the polish is aimed at the other nine tenths. From a finalist it moves a few smooth parameters down the gradient of the objective, computed through a differentiable twin.

**The twin proposes; the engine renders and decides** (rule 16). The twin's loss never selects anything. Every candidate the polish keeps was written into a patch, rendered by the real engine and scored by the real objective, and if no candidate beats the finalist the finalist comes back unchanged.

## The scope

The twin covers the end of the voice path. Everything before it is audio that the real engine renders once.

```text
generators ──levels──▶ sum ──▶ [dist, comb, formant, ladder] ──▶ svf … svf ──▶ amp envelope ──▶ pan ──▶ effects ──▶ master
└──────── stems from the engine ────────┘                          └──── the twin ────┘            └─ out of scope ─┘
```

| What the twin moves | Catalogue scale | Why its effect is smooth | Source |
| --- | --- | --- | --- |
| A generator's `level` (`osc`, `noise`, `wt`) | linear % | A per-sample linear gain: the output is linear in it | [engine.md](dsp/engine.md) |
| `svf` `cutoff` and `resonance` | log Hz; linear % | The coefficients are smooth in both (`tan`, `2·50^(−r)`), and the engine interpolates them per sample | [svf.md](dsp/svf.md) |
| `adsr` `attack`, `decay`, `sustain`, `release`, for the amp envelope and for an envelope routed into anything above | power 4 ms; linear % | "Levels vary continuously with the set time"; the curve is an RC curve in closed form. The 32-frame ticks make it a staircase in the small, which the gradient steps over ([below](#the-envelope)) | [envelope.md](dsp/envelope.md) |
| A route's `depth` into any of the above | % of the destination's range | Linear in the normalised domain until the sum clamps | [engine.md](dsp/engine.md#modulation) |

**Evaluated by the twin but never moved:** the filter's `mode` (all four), `keytrack` and `drive` (the saturator in front of the filter is in the twin's forward path, as a fixed part), `voice.pan`, `master.level`, an envelope's `velocity`.

**Never in the twin, by design:** pitch (`semi`, `fine`, ratios), waveform and wavetable choices, pulse width and position, distortion, unison, LFO and MSEG shapes and rates, anything discrete. Their effect is inside the stems and probes.

**Not moved although smooth:**

- **`master.level`, and one generator's `level` through a linear chain.** The objective scales every clip to −23 LUFS first, so overall gain is a gauge.
- **An envelope that also feeds a stem** (a route from it into pitch or pulse width, say). Moving it would change the stem. It is evaluated, not moved.
- **An envelope whose own parameters are modulated.** It is read back from the engine (a probe), not moved.

**Out of scope as whole patches**, and what each costs:

| What | Why | Share |
| --- | --- | --- |
| **Any enabled global effect** (reverb, compressor, OTT, chorus, phaser, EQ, delay), and so **effect `mix`** | Their output depends on everything upstream through an operator the twin has no copy of, so a moved cutoff cannot be carried through them. `mix` could be moved alone for the last effect only (its wet and dry are two engine renders), which is not worth a twin | **9 of create's 60 finalists (15 %)**: reverb 5, phaser 2, OTT 1, compressor with EQ and reverb 1. All 6 level-5 patches of the 30 drawn from the generator |
| A route into `voice.pan` | Not built; rare | none in the 60 finalists or the 30 generator patches |
| A stereo (unison) voice with the pan off centre, or through a filter's `drive` | The twin works on the mid signal, which is exact only while everything after the stem is linear and equal on both channels | none met |
| A performance of more than one note | The twin plays the one note create plays | none (create plays one note) |

The plan's row named effect `mix` among the twin's parameters. **It fell out**, for the reason in the table. This is the lane's largest gap: see [what a wider scope would take](#what-a-wider-scope-would-take).

## Where the source signals come from, without an engine change

This was the lane's first open check ([phase-s2b.md](phase-s2b.md#open-checks)). **It works through `enth render` alone**, with two kinds of render per patch.

**Stems.** The patch is rendered with the twin's part neutralised: the twin's filters switched off (`"enabled": false`), the pan centred, the master at 0 dB, and the amp envelope replaced by a flat one (an added `adsr` with attack 0, decay 0, sustain 100 %, release 20 s, named as `voice.amp_env`). The twin divides the render by that envelope's gain, which it knows exactly, and has the voice signal as it enters the twin's part, for the whole clip, note-off included.

- With only state-variable filters in the voice chain there is **one stem per generator** at level 100 % (the others at level 0 but still enabled, so hard sync and audio routes between generators run as in the patch), and the levels are the twin's.
- With a `dist`, `comb`, `formant` or `ladder` in the chain there is **one stem of the chain up to the last such module**. Only the filters behind it and the amp stage are the twin's, and the levels stay in the stem.

**Probes.** A modulator the twin has no copy of (an LFO, an MSEG, a modulated envelope) but which feeds the twin's part is read back from the engine: the patch's modulators and the routes between them are kept, everything that makes or shapes audio is replaced by white noise, and the modulator is routed to `voice.pan` at 50 %. With the constant-power pan law, `4/π · atan2(|R|, |L|) − 1` at the last sample of each 32-frame segment is the modulator's value in that segment. So LFO shapes, phase modes, seeds and tempo sync have no Python copy.

A patch costs 1 to 4 stems and 0 to 2 probes, once; no further engine render is needed until a candidate is checked.

## The twin

All of it is `float64` PyTorch on a CPU; the engine is `f32`.

### The envelope

`adsr.py`, from [envelope.md](dsp/envelope.md). Each segment moves towards an overshoot target with one multiply per tick, so the level `j` ticks into a segment is `target + (start − target)·c^j` in closed form, for all ticks at once. The value is the engine's: whole ticks, ends snapped, the 1 ms minimum ramp, the flattened curve of short segments, a release from the middle of an attack.

**The gradient is not the value's.** A time changes the curve smoothly until `ceil(N)` steps, and then everything after it moves by a whole tick. The backward pass goes through a continuous-time copy of the same curve, in which the decay starts a fractional `N` ticks after the note-on (`exact.detach() + smooth − smooth.detach()`). The derivative therefore includes the shift of what follows. The objective stays jagged in a short attack at the scale of one tick ([Fidelity](#fidelity) counts the cases).

### The filter

`svf.py`, from [svf.md](dsp/svf.md). The state update is affine, `x' = A x + b u`, with `a1, a2, a3, k` computed once per segment and ramped linearly per sample, as the engine does. A per-sample loop would be 144,000 autograd steps for a 3 s clip, so the recursion is restructured without changing its arithmetic: a prefix scan composes the 32 samples inside every segment at once, a second scan composes the segments, and the outputs are read off. That is a few hundred tensor operations. The drive's saturator `x / sqrt(b + c·x²)` runs per sample before it.

### The rest

Levels and the amp stage are per-sample linear ramps between segment values, from 0 for a fresh voice's amp and from its own value for a fresh voice's parameters. A modulated destination is `from_norm(clamp(to_norm(base) + Σ depth · source))` per segment.

Two details cost a wrong answer each before they were found:

- **A moved value is rounded to `f32` in the forward pass**, because the engine reads `f32` from the patch file: `from_norm(to_norm(2 ms))` is 2.0000000000000004 ms in `float64`, which is 3.0000000000000004 control steps, which is 4 ticks where the engine takes 3.
- **`torch.clamp` gives a value exactly at its bound a zero gradient**, so a level or a sustain of exactly 100 % could never move back inside. `clamp_pass` keeps the gradient on the closed interval.

### The losses

`loss.py` holds two differentiable copies of what the engine's scorers compute, so that the twin has something to differentiate. Neither decides anything on its own.

- **`MetricV1`**: `logmel-l1/1`, what `enth compare` and `enth match` use. BS.1770 loudness with its gates, then three log-mel resolutions.
- **`CreateObjective`**: `logmel-pool85-robust/1`, what `enth create` minimises, **for an upload with no damage found**: metric v1.1's pooling, plus the robust distance's one rule that applies to a clean clip, the silence compared after a sound that ended in its floor. The band mask and the noise floor are not copied.

## Fidelity

`python -m enth_ml.polish fidelity`, the two checks of the acceptance row, on 30 patches drawn from the Recreate generator (levels 1 to 5, seeds of this lane's own block, a one-note performance each with a varied key, velocity and hold). Level 5 patches all carry a global effect, so each is also checked with its effects switched off, which exercises the modules on structures the scope would otherwise reject.

**1. The render, by the objective itself.** The twin's audio is written to a WAV and `enth compare` scores the engine's render of the same patch against it (`logmel-l1/1`). One just-noticeable step of that metric is a distance of 0.2832 (the median scale, [challenge.md](challenge.md)). "Moved" means the group's parameters were shifted by up to ±15 % of their range and the twin rendered again **without new stems**.

| Moved | Comparisons | Median distance | Largest distance | Under 1 % of a just-noticeable step | Median error | Worst error |
| --- | --- | --- | --- | --- | --- | --- |
| nothing (the patch itself) | 30 | 0.000029 | 0.00087 | 30 of 30 | −119.9 dB | −98.3 dB |
| levels | 6 | 0.000017 | 0.00015 | 6 of 6 | −119.5 dB | −98.4 dB |
| filter (cutoff, resonance) | 30 | 0.000029 | 0.00083 | 30 of 30 | −119.9 dB | −99.8 dB |
| envelopes | 30 | 0.000023 | 0.00032 | 30 of 30 | −123.8 dB | −95.1 dB |
| route depths | 18 | 0.000043 | 0.00094 | 18 of 18 | −114.0 dB | −97.3 dB |
| everything at once | 30 | 0.000016 | 0.00056 | 30 of 30 | −120.8 dB | −90.7 dB |

**All 144 comparisons are under 1 % of one just-noticeable step** (the largest is 0.33 %), on 30 in-scope patches: 24 of the 30 as drawn (every level 1 to 4 patch) and the six level-5 patches with their effects off. "Error" is the twin's sample-by-sample difference from the engine's render, relative to the render's energy; the engine's own 32-bit arithmetic sits near −140 dB. The distance is larger than that error suggests because the metric takes a log with a 1e-5 floor, which magnifies differences in near-silent frames.

**2. The gradient, against a finite difference on the engine.** The target is the engine's render of the patch with every moved parameter shifted by up to ±10 %; the twin's gradient at the patch is compared, parameter by parameter, with a central difference of the objective over two engine renders, at two half-widths. A parameter is live when the objective moves by more than 1e-4 between the two renders. "Twin difference" is the same finite difference taken on the twin's own renders: it separates "the twin is not the engine" from "a derivative is not a finite difference".

| Module | Parameters | Live at ±2 % | Gradient's sign agrees | Twin difference agrees | Live at ±0.5 % | Gradient's sign agrees | Twin difference agrees |
| --- | --- | --- | --- | --- | --- | --- | --- |
| levels | 13 | 13 | 13 (100 %) | 13 | 13 | 13 (100 %) | 13 |
| filter | 60 | 60 | 59 (98.3 %) | 60 | 59 | 59 (100 %) | 59 |
| envelopes | 192 | 175 | 169 (96.6 %) | 175 | 156 | 153 (98.1 %) | 156 |
| route depths | 32 | 30 | 27 (90.0 %) | 30 | 30 | 30 (100 %) | 30 |
| **all** | **297** | **278** | **268 (96.4 %)** | **278 (100 %)** | **258** | **255 (98.8 %)** | **258 (100 %)** |

Per patch, the cosine between the twin's gradient and the engine's finite-difference gradient is a median of 1.0000 at ±0.5 % (the worst tenth above 0.995, the worst patch 0.91) and a median of 0.9988 at ±2 % (the worst patch 0.76).

**How to read the disagreements.** The twin's *function* is the engine's: its own finite differences agree with the engine's in sign for every live parameter at both widths, and in size to a median of 0.01 %. What disagrees is a derivative against a finite step, and the ten cases at ±2 % are of three kinds:

- **A cutoff, or a depth into it, where the objective is not monotone within ±2 % of the range** (four). All four agree at ±0.5 %.
- **An attack time** (four). The objective is jagged in a short attack at the scale of one 32-frame tick, because the tick on which the level reaches 1 moves; a derivative reads one tooth of that saw and a finite step spans one or more. Two of these still disagree at ±0.5 % (attacks of 5 ms, 7.5 ticks). Along such a parameter the loss falls with a clear trend while its derivative changes sign from tooth to tooth; Adam's momentum averages over them.
- **An attack under the 1 ms minimum ramp** (two). The gradient is exactly 0, correctly, and a ±2 % step crosses the 1 ms threshold.

The three cases left at ±0.5 % are all envelope times. None is a twin that disagrees with the engine, which is what risk 19 warns of; they are the engine's own staircase. **Both checks of the acceptance row pass**, with the envelopes' sign agreement stated as 96.6 % and 98.1 %, not 100 %.

**The copies of the objectives.**

- `MetricV1` against `enth compare` on the same engine renders: within 0.0012 on distances of 0.05 to 1 (60 renders: two per patch). The difference is this copy's loudness gating, and it is why `enth compare` and not the copy judges Reading 1.
- `CreateObjective` against the exact distances `enth create` recorded for its own candidates: within 0.00016 on 48 candidates of 6 targets, and within 0.00007 on the 50 finalists of Reading 2 (distances of 0.005 to 0.99). One just-noticeable step of that measure is 0.1629.

**Per-module checks in the test suite** (`ml/tests/test_polish_engine.py`, with `ENTH_BIN` set): the engine's own envelope, read back through a probe, equals the closed form within 2e-5 at every tick; the twin's render is within −90 dB of the engine's for each filter mode, with drive, key tracking, an LFO, a velocity route and noise, at the patch and after moves; the same behind a distortion.

## The polish step

`polish.py`. From a finalist: build the twin (stems and probes), score the finalist with the engine, then Adam on the moved parameters in the normalised domain (learning rate 0.02, 40 gradient steps, clamped to the range), on the twin's copy of the objective. After 5, 10, 20 and 40 steps the best point so far by the twin's loss is written into a patch, **rendered by the engine and judged by the real objective**; the best patch by that judgement is returned.

- **Cost in renders:** stems and probes (1 to 6), the finalist's own score (1), the checkpoints (4). On the 51 in-scope finalists the mean is **6.45 renders** (1.45 of them stems and probes).
- **Cost in time:** a gradient step (the twin's render, the loss and the backward pass) took 0.32 s of one CPU thread on the loaded laptop, and 0.20 s when it was quieter. 40 steps were 12.8 s, a whole polish 14 to 16 s. `enth match` spent 0.0196 s of CPU per render on the same targets, so **one gradient step costs what 16 renders cost, and one polish what about 670 renders cost** (870 if every start of an `enth` process is charged too). The twin is cheap in renders and dear in time.
- **The settings were chosen once, on 12 finalists of GR3 dev targets, on the twin alone.** Mean gain after 10, 20 and 40 loss evaluations: Adam at 0.02, 3.3, 4.9 and 6.0 %; Adam at 0.01, 2.9, 5.0 and 6.6 %; Adam at 0.005, 2.1, 5.5 and 7.1 %; L-BFGS (also in the code), 2.0, 3.9 and 6.6 %; plain descent with a line search, 1.7, 2.0 and 2.2 %. They end alike; 0.02 is the fastest start and was kept.
- **No GPU was used.** A gradient step is a few hundred small tensor operations, and its cost on a CPU is per-operation overhead, not arithmetic; a GPU would not make it faster.

## The measurement

### What could be run, and what could not

| The plan asks for | What exists today | What ran |
| --- | --- | --- |
| EVD's dev targets, with `base0`'s finalists | Lane EVD merged while this lane's runs were under way (main `35b992e`); `base0`'s records and the budget table do not exist yet | **The 30 GR3 dev targets** (`content/gr3/synth.toml`, `split = "dev"`: 20 generator codes, 10 renders of 5 anchor presets), which EVD's design counts as a tuning set. Nothing touches a test half, and nothing was run on EVD's dev targets |
| The guarded objective (lane CRO) | CRO has not merged | Today's objectives, each named beside its numbers (rule 11) |
| HOM's measures | Lane HOM has not started | **Missing.** The GR3 kit's independent reading (MFCC mean squared error) stands in, computed from this package's copy of the features |
| Finalists from create records, the same for every arm | — | `enth create --budget 4000 --seed 1` on each upload, **without a k-NN bank** (the bank file is gone from scratch and `cargo xtask bank` is a heavy build): the heuristic start and the seven templates. The two closest candidates that finished the schedule are the finalists |
| Equal wall-clock | The laptop ran at a load of 35 to 55 throughout | **Equal CPU time**, which a loaded machine does not stretch: the twin's gradient steps (one thread) converted into CMA-ES renders at the CPU seconds per render `enth match --workers 1` measured on the same target, plus the polish's own renders one for one |

**Two objectives, so two readings.** `enth` can score one patch by `logmel-l1/1` (`enth compare`) and can run CMA-ES from a given start under `logmel-l1/1` (`enth match`), but create minimises `logmel-pool85-robust/1`, and no command scores one patch by that or continues create from a given patch. So:

- **Reading 1, gradient against CMA-ES, like for like:** both polish under `logmel-l1/1`, both judged by `enth compare`. Every decision is the engine's and the Rust scorer's. Its weakness: create's finalists are optimal for another measure, so part of what both arms gain is the change of measure, and `sound/1` does not follow it.
- **Reading 2, the polish under create's own objective:** the twin descends the copy of `logmel-pool85-robust/1`, and each checkpoint is rendered by the engine and judged by that copy **on the engine's audio**. The comparison is create's own search continued. Its weakness: the judging number is computed in Python, because the CLI cannot.

### Reading 1: gradient polish against CMA-ES polish (`logmel-l1/1`)

`python -m enth_ml.polish measure`. Per in-scope finalist, on the parameters `enth match` can free (levels, cutoff, resonance, envelope times and sustain; a route's depth has no address there, so both arms move **the same parameters**):

- **CMA-ES:** `enth match --start <finalist> --free <those addresses> --budget 2000 --seed 1 --workers 1`. Its trace gives the best distance after any number of renders; a 1,000-render run was a prefix of it in 47 of the 51 cases (the equal-time result is also given on those 47 alone).
- **From the finalist:** the polish from the finalist against CMA-ES from the finalist.
- **In the tail:** where CMA-ES stands after 1,000 renders, the polish from that patch against CMA-ES simply continuing. This is the case the polish is aimed at.

**The sample.** 60 finalists of 30 targets; 9 are out of the twin's scope (a global effect), which leaves **51 finalists, at least one for every target**; for 24 of the 30 targets the closest finalist is in scope. A finalist has 8.8 moved parameters on average. Distances are `logmel-l1/1` as `enth compare` prints them; one just-noticeable step is 0.2832. Every interval is a 95 % bootstrap over targets (two finalists of one target are not independent); p-values are the exact sign test; a tie is the same printed distance.

**From the finalist** (51 finalists):

| Arm | Budget | Gain over the finalist, mean [95 %] | Relative gain, mean / median | Improved |
| --- | --- | --- | --- | --- |
| **Gradient polish** | 6.45 renders, 16.2 s of CPU | **0.0362** [0.0218, 0.0549] | 6.7 % / 4.3 % | 51 of 51 |
| CMA-ES, equal renders | 6 or 7 renders | 0.0000 [0.0000, 0.0001] | 0.1 % / 0 % | 1 of 51 |
| CMA-ES, equal CPU time | 668 renders | 0.0462 [0.0151, 0.0857] | 5.1 % / 0.9 % | 32 of 51 |

| Paired, CMA-ES minus polish (positive: the polish is closer) | Mean [95 %] | Polish wins / ties / loses | p |
| --- | --- | --- | --- |
| Equal renders | +0.0362 [+0.0218, +0.0549] | 51 / 0 / 0 | < 1e-15 |
| **Equal CPU time** | **−0.0100 [−0.0371, +0.0102]** | **43 / 0 / 8** | 7e-7 |
| Equal CPU time, process starts charged (867 renders) | −0.0107 [−0.0381, +0.0095] | 42 / 0 / 9 | 3e-6 |

**In the tail** (the same 51, from where CMA-ES stands after 1,000 renders):

| Arm | Budget | Gain over the start, mean [95 %] | Relative gain, mean / median | Improved |
| --- | --- | --- | --- | --- |
| **Gradient polish** | 6.45 renders, 14.3 s of CPU | **0.0160** [0.0069, 0.0308] | 3.2 % / 1.1 % | 46 of 51 |
| CMA-ES continuing, equal renders | 6 or 7 renders | 0.0000 | 0 % / 0 % | 0 of 51 |
| CMA-ES continuing, equal CPU time | 653 renders | 0.0055 [0.0015, 0.0109] | 1.3 % / 0 % | 16 of 51 |

| Paired, CMA-ES minus polish | Mean [95 %] | Polish wins / ties / loses | p |
| --- | --- | --- | --- |
| Equal renders | +0.0160 [+0.0069, +0.0308] | 46 / 5 / 0 | 3e-14 |
| **Equal CPU time** | **+0.0105 [+0.0011, +0.0258]** | **43 / 4 / 4** | 3e-9 |
| Equal CPU time, process starts charged (745 renders) | +0.0099 [+0.0004, +0.0253] | 41 / 4 / 6 | 2e-7 |
| Equal CPU time, only the 47 cases where the prefix property holds | +0.0116 [+0.0010, +0.0280] | 43 / 3 / 1 | 5e-12 |

**How many renders CMA-ES needs to catch the polish** (from the finalist; the polish's 6.45 renders gain a mean of 0.0362 and a median of 0.0148):

| CMA-ES after | 50 renders | 100 | 250 | 500 | 1,000 | 2,000 |
| --- | --- | --- | --- | --- | --- | --- |
| Finalists where the polish is still closer, of 51 | 49 | 48 | 46 | 43 | 43 | 38 |
| CMA-ES gain, mean | 0.0181 | 0.0357 | 0.0418 | 0.0456 | 0.0469 | 0.0544 |
| CMA-ES gain, median | 0.0000 | 0.0000 | 0.0004 | 0.0038 | 0.0040 | 0.0093 |

**The other readings.** `sound/1` is the judge's 0 to 100 score against the target patch through its phrase, read for the 33 finalists on generator targets. The CMA-ES patch here is the one at 1,000 renders (from the finalist) or 2,000 (in the tail), 1.6 times the polish's time, because `enth match` writes a patch only at the end of a run. The MFCC error is the GR3 kit's independent reading (lower is better), standing in for HOM's measures.

| Reading | From the finalist | In the tail |
| --- | --- | --- |
| `sound/1`, polish minus start | +0.45 [−0.09, +1.15]; 18 up, 11 down (p = 0.26) | +0.23 [−0.23, +0.61]; 24 up, 3 down (p = 5e-5) |
| `sound/1`, CMA-ES patch minus start | −0.29 [−0.80, +0.33]; 7 up, 13 down (p = 0.26) | −0.01 [−0.31, +0.31]; 6 up, 4 down |
| `sound/1`, **polish minus CMA-ES patch** | **+0.74 [+0.23, +1.53]; 24 up, 3 down (p = 5e-5)** | +0.24 [−0.20, +0.58]; 22 up, 4 down (p = 0.0005) |
| MFCC error, start minus polish | +1.93 [+0.39, +3.84]; 38 better, 13 worse | +0.30 [+0.06, +0.72]; 35 better, 11 worse |
| MFCC error, CMA-ES patch minus polish | −1.58 [−3.91, +0.05]; 34 better, 17 worse | +0.14 [−0.13, +0.60]; 32 better, 18 worse |

**What it says.**

- **At equal renders the polish wins every pair**, and this says little: 6 or 7 renders are less than one CMA-ES generation, so CMA-ES has not yet moved.
- **At equal CPU time the polish wins most pairs by a little and loses a few by a lot.** From the finalist it is closer in 43 of 51, by a median of 0.004 (1.4 % of a just-noticeable step), yet the mean favours CMA-ES, with an interval that spans zero. Five losses carry that mean: both noise risers (−0.45 and −0.44), a kick (−0.043) and two generator targets (−0.030, −0.017). Their finalists sat far from the target (distances of 0.45 to 4.1), where CMA-ES finds another basin and a gradient step cannot. **The polish is local.**
- **In the tail, the case it is aimed at, it wins on both the count and the mean**: 43 wins, 4 ties, 4 losses, and +0.0105 [+0.0011, +0.0258], which is 3.7 % of a just-noticeable step. CMA-ES continuing for the same CPU time improved 16 of 51 starts; the polish improved 46.
- **CMA-ES does not catch the polish's median gain within 2,000 renders** (0.0093 against 0.0148), and after 2,000 it is still behind in 38 of 51. Its mean gain passes the polish's after about 100 renders, on the far-off finalists.
- **The judge agrees in direction and is not moved much**: against the CMA-ES patch the polished patch scores +0.74 and +0.24 points of 100, although that patch had 1.6 times the time. Polishing under `logmel-l1/1` does not reliably raise `sound/1` over the finalist (18 up, 11 down): the finalist was optimal for create's own measure, and both arms trade some of that away. Reading 2 removes this effect.
- **By kind of target** (equal CPU time, from the finalist): generator targets 29 wins and 5 losses of 34, mean +0.0061; hand-made presets 14 wins and 3 losses of 17, mean −0.0421 (the risers and the kick).
- **Most of the gain comes early**: 83 % of the 40-step gain is there after 20 steps from the finalist, 72 % in the tail.
- **Route depths**, which `enth match` cannot address and create never searches, add a little when the polish may move them too: on the 23 finalists that have such routes, 12 end closer and 6 further, mean +0.0030 [+0.0007, +0.0059].
- **The engine's decision mattered twice.** At 408 checkpoints the twin's loss and `enth compare` differ by a median of 0.00003. At two (both noise risers, step 40) the twin said 1.83 and the engine said the candidate was silent; the engine's judgement kept the earlier point. That is rule 16 doing its job, and it shows a hole in this package's copy of the metric (it has no silence rule).

### Reading 2: the polish under create's objective, against create continued

`python -m enth_ml.polish measure-create`, on the same finalists. "Create continued" is the real thing: `enth create --budget 5000` on the same upload, whose first 4,000 renders are the 4,000-render run (a capped run is a prefix of a longer one), so the same branch's distance 1,000 renders later is read from its record, by the real objective.

**The sample.** The same 60 finalists; 9 out of scope, and one more left out because its upload was found damaged, which the copy of the objective does not cover. That leaves **50 finalists of 29 targets**. Distances are `logmel-pool85-robust/1`; one just-noticeable step is 0.1629. All 30 longer runs ended on their budget, and all 50 branches pass the prefix check (the longer run's record at 4,000 renders equals the shorter run's).

| Arm | Budget | Gain over the finalist, mean [95 %] | Improved |
| --- | --- | --- | --- |
| **Gradient polish**, the parameters of Reading 1 | 6.44 renders, 15.6 s of CPU (about 650 renders' worth by Reading 1's conversion) | **0.0085** [0.0057, 0.0120]; relative 4.3 % mean, 1.5 % median | 46 of 50 |
| Create, the 1,000 job renders before the finalist | 1,000 renders for the job | 0.0032 [0.0012, 0.0062] | — |
| **Create continued**, 1,000 more job renders | 1,000 renders for the job, 523 of them on this branch (210 to 1,012) | 0.0106 [0.0010, 0.0237]; median 0 | 13 of 50 |

| Paired (positive: the polish gained more) | Mean [95 %] | Polish wins / ties / loses | p |
| --- | --- | --- | --- |
| Polish minus create's last 1,000 renders | +0.0053 [+0.0027, +0.0085] | 40 / 3 / 7 | 1e-6 |
| **Polish minus create continued** | **−0.0021 [−0.0153, +0.0080]**; median +0.0027 | **42 / 4 / 4** | 5e-9 |

| `sound/1` (32 finalists on generator targets) | Mean [95 %] | Up / down | p |
| --- | --- | --- | --- |
| Polish minus finalist | +0.49 [+0.04, +1.04]; median +0.12; from −2.67 to +6.31 | 20 / 7 | 0.019 |
| Create continued minus finalist | +0.15 [−0.22, +0.69] | — | — |
| **Polish minus create continued** | **+0.34 [+0.00, +0.65]** | 18 / 8 | 0.076 |

Finalists over the judge's pass mark: 16 before the polish, 18 after.

**With route depths moved too** (the 23 finalists that have such routes; create's search never moves a depth):

| | Mean [95 %] | Count | p |
| --- | --- | --- | --- |
| Polish gain | 0.0132 [0.0056, 0.0237]; relative 5.6 % mean, 2.3 % median | 23 of 23 improved | — |
| Create continued gain | 0.0209 [0.0002, 0.0487] | 6 of 23 improved | — |
| Polish minus create continued | −0.0078 [−0.0340, +0.0115] | 21 wins, 2 losses | 7e-5 |
| `sound/1`, polish minus create continued (15) | +0.31 [+0.04, +0.60] | 10 up, 2 down | 0.039 |

**What it says.**

- **The same shape as Reading 1, under create's own objective and against create's own search.** The polish wins 42 of 50 pairs, and the mean is a tie whose interval spans zero. Create's extra 1,000 renders changed nothing for 37 of the 50 branches, and for four they found something the polish could not: both noise risers (0.939 to 0.725, a gain of 0.21, against the polish's 0.005), a pad and one generator target.
- **The size.** The polish's mean gain is 0.0085, which is **5 % of one just-noticeable step**; its median relative gain is 1.5 %. Against create continued the median pair differs by 0.0027, under 2 % of a step.
- **`sound/1` moves by a third to a half of a point of 100**, with intervals that touch zero, and two more finalists of 32 pass.
- **The budgets are close but not equal.** A polish costs about what 650 renders cost; the job got 1,000 more renders, and the finalist's own branch 523 of them on average. An exact equal-time arm needs `enth create --start` ([What the CLI lacks](#what-the-cli-lacks)).

**Two side experiments** (create's objective, the twin only, dev finalists; scratch scripts, not in the package):

- **Does the polish saturate?** 20 finalists of 11 targets, 160 steps instead of 40. Of the 160-step gain, 59 % is there after 20 steps, 89 % after 40 and 96 % after 80. **40 steps is near the knee**; four times the time buys a tenth more.
- **Does the gain need the twin?** The same Adam steps on a **finite-difference gradient** (one-sided, 0.5 % of each parameter's range, so P + 1 renders a step, 396 renders for 40 steps), simulated on the twin and with both end points verified on the engine (within 0.00003). On 20 finalists it reaches **96.5 % of the exact gradient's total gain** (mean relative gain 5.4 % against 7.2 %; the exact gradient ends closer in 14, the finite difference in 3). So a search that spends about 400 renders on finite-difference gradient steps gets nearly the polish's result **with no twin**, at a cost under the 650 renders' worth the twin's own arithmetic takes in PyTorch. It needs only renders, so it would apply to any patch (effects included), any parameter and any objective; that was not tested here, where the patches were the twin's.

## The verdict

**Do not ship it now. Keep the package as an experiment, and try the cheaper thing it points to.** This is provisional until the adoption run on lane EVD's sets ([below](#what-is-pending-and-the-commands)); the ship decision is yours.

**What holds:**

- **The twin is the engine**, to under 1 % of a just-noticeable step in all 144 comparisons, and its gradient has the sign of the engine's finite difference for 96 to 99 % of live parameters. Risk 19 (a twin that disagrees with the engine) did not happen within the scope.
- **The polish wins the pair count everywhere it was tried**, at equal renders and at equal CPU time: 43 of 51 and 43 of 47 against CMA-ES, 42 of 46 against create continued (ties left out), each with p under 1e-6. It costs 6 or 7 renders.

**Why that is not a win worth shipping:**

1. **The gain is small.** At equal time the polish is ahead by 1 to 4 % of a just-noticeable step in the typical pair, and by a quarter to three quarters of a `sound/1` point of 100. Nobody would hear it, and four of the six `sound/1` intervals reach zero.
2. **It does not win on the mean.** From a finalist, CMA-ES and create continued gain as much on average, because a few far-off finalists gain a lot from a search and little from a local step. The polish is a last step for a finalist that is already close, not a replacement for anything.
3. **The scope excludes the patches S2b is about.** 15 % of today's finalists carry a global effect, among them every finalist from the pad, FM-bass, wobble and reese templates and every level-5 generator target; for 6 of 30 targets the closest finalist is out of scope. Effect `mix`, which the plan named, cannot be in the twin. S2b adds effects and structure to what create proposes, so this share should grow (an expectation, not a measurement).
4. **Shipping it means a second implementation in Rust.** Decision 25 keeps Python out of the product, so a shipped polish is a Rust port: the envelope, the filter and the objective again, each with a hand-written derivative, and a fidelity gate in CI to keep them in step with the engine. The stems and probes would become direct taps inside the engine, which is the easy part.
5. **A finite-difference gradient gets about 96 % of the gain with none of that** ([the side experiment](#reading-2-the-polish-under-creates-objective-against-create-continued)): P + 1 real renders a step inside the existing search, for any patch, parameter and objective, lane CRO's guard included.

**If it were shipped, what it would need:**

- **A Rust port** as in point 4. Its one advantage over finite differences is speed: a reverse-mode step should cost a few renders' worth instead of P + 1 (about 10), where PyTorch's per-operation overhead makes it 16 today. That is an estimate; nothing here measured a Rust twin.
- **No GPU.** Everything ran on one CPU thread; a step is a few hundred small tensor operations, which a GPU does not speed up. GPU minutes used by this lane: 0.
- **Determinism.** Within the twin's `float64` arithmetic on one thread nothing is random, and every kept candidate is a patch file the engine renders bit-exactly, so a result is always reproducible **from its patch**. Whether the polish *path* is bit-equal across machines and BLAS builds was not measured; in PyTorch it should not be assumed. A Rust port with a fixed summation order would be as reproducible as the engine.

**What the data suggests instead** (each needs its own A/B on EVD's sets, by the search lanes):

- **A few Adam steps on a finite-difference gradient at the end of a surviving branch**, in Rust, inside create. In the simulation about 400 renders bought 96 % of what the twin bought.
- **Let the search move route depths.** Create never does. When the polish moved them as well, it ended closer for 12 of the 23 finalists that have such routes and further for 6 (Reading 1).
- **Twenty steps instead of forty** if a twin is ever used: 72 to 83 % of the 40-step gain came in the first 20 steps (Reading 1).

**What would change the verdict:** the adoption run showing a lift in `sound/1` or in HOM's measures beyond their noise, on sets where enough finalists are in scope to matter. On the bass dev set a finalist with an `ott` is out of scope today; one with a `dist` in the voice chain is not.

## What the CLI lacks

Nothing was added; these are the flags a real run of this lane's measurement needs.

| Flag | Why |
| --- | --- |
| **A way to score one patch by create's objective** against an upload (`enth compare --objective create`, or the distance in `enth create`'s units) | The polish's judge under create's objective is a Python copy today. With lane CRO's guarded objective the copy would also have to follow the guard |
| **`enth create --start PATCH`** (or `enth match --objective create`) | "Create's own search continued from the same finalists" exists only as a longer run of the whole job; CMA-ES from a given patch exists only under `logmel-l1/1` |
| **Full-precision distances** from `enth compare` | It prints four significant digits; a polish in the tail moves the fifth |
| A render of a modulator's output, or of a patch up to a named module | Would replace the probe and the flat-envelope stem, which work but are indirect |

## What a wider scope would take

Not built. Each would be a new module with its own fidelity check, dropped if it fails.

- **Linear effects (reverb, EQ, a static delay).** A noise burst rendered through the patch's own effect chain, with and without the effects, identifies the chain's impulse response; the twin would convolve with it. Exact only for a time-invariant chain: the reverb's `detune`, a chorus or a phaser move, and an impulse response does not describe them.
- **Compressor and OTT.** Level-dependent gain with memory: a real second implementation, which is what the research report advises against.
- **A route into `voice.pan`.** Small; nobody asked.

## What is pending, and the commands

**What the plan's step 6 still waits for** (state on 2026-11-30, 04:20 MSK):

| Needed | State | What this lane's code needs when it lands |
| --- | --- | --- |
| Lane EVD's sets | **Merged while this lane ran** (main `35b992e`; this branch is from `df8673b`). [s2b-eval.md](s2b-eval.md) asks this lane to "measure on bass dev and the interim Q24 at the 10-minute budget, with `base0`'s finalists" | Nothing: `prepare --manifest content/s2b-eval/sets.toml --set bass --ids quality.q24_interim` reads them (44 targets today: 30 bass dev, 8 generator, 6 pairs). Checked on a scratch copy of the folder with two tuning targets; the test split is refused |
| `base0`'s finalists and each target's 10-minute budget | Lane EVB's kit has not run; `content/s2b-eval/quality-budgets.toml` does not exist | `targets.prepare` runs `enth create` itself with one `--budget` for all. With the kit's records it should read each record instead of running create (the `engine.run("create", …)` call, about ten lines) |
| The guarded objective (lane CRO) | Branch `s2/cro`, not merged | Reading 1 needs nothing. Reading 2 needs the guard either in `loss.CreateObjective` or, better, [a CLI flag that scores one patch by create's objective](#what-the-cli-lacks), which would retire the Python copy as the judge |
| HOM's measures (`mfcc-dtw/1`, `sot/1`, `rms-env/1`, `modspec/1`) | Lane HOM has not merged | `measure.mfcc_mse` is the stand-in; replace it by the command HOM ships and add one column per measure in `measure.summarise` |

**The commands, once those exist** (from `ml/`, after the coordinator has merged main into the branch and built `enth`; `uv sync --group train --frozen` first):

```sh
export ENTH_BIN=<a release build of enth>
uv run --group train python -m enth_ml.polish --workers 4 prepare --manifest content/s2b-eval/sets.toml --set bass --ids quality.q24_interim --budget 4000 --out <scratch>/cases
uv run --group train python -m enth_ml.polish --workers 4 prepare --manifest content/s2b-eval/sets.toml --set bass --ids quality.q24_interim --budget 5000 --out <scratch>/cases
uv run --group train python -m enth_ml.polish measure --cases <scratch>/cases --out <scratch>/m1.jsonl          # add --shard i/n to split it
uv run --group train python -m enth_ml.polish measure-create --cases <scratch>/cases --out <scratch>/m2.jsonl
uv run --group train python -m enth_ml.polish report --rows <scratch>/m1.jsonl
uv run --group train python -m enth_ml.polish report --kind measure-create --rows <scratch>/m2.jsonl --continued <scratch>/cases --longer 5000
```

- **The settings are fixed** (Adam, learning rate 0.02, 40 steps, checkpoints at 5, 10, 20 and 40). They were chosen on GR3's dev targets, which EVD's design counts as a tuning set, so the run above is one A/B on dev and not a sweep.
- **Expect a small in-scope share on the bass set.** Count it first: the reports print `in_scope`, `out_of_scope` and the reasons. If the share is under a half, the answer on bass is "out of scope", and the measurement is the generator targets'.
- **No GPU and no quiet machine are needed.** The comparison is in CPU time. The provisional run took about two hours on a loaded 12-thread laptop for 30 targets; allow about four for 44.
- **Not run by this lane:** anything on EVD's dev targets. The smoke test used two targets of the tuning split at 300 renders.

## Reproduce

From `ml/`, with `uv sync --group train --frozen` done and `ENTH_BIN` naming a release build of `enth` (this run: a build of `df8673b`, on the laptop's CPU). Nothing is downloaded, and no audio leaves the scratch folder.

```sh
uv run --group train python -m unittest discover -s tests -p 'test_polish_*.py'       # 14 pure tests, 7 against the engine
uv run --group train python -m enth_ml.polish fidelity --count 30 --seed 1 --moves 1 --out <scratch>/fid30.jsonl
uv run --group train python -m enth_ml.polish --workers 4 prepare --budget 4000 --out <scratch>/cases   # GR3's 30 dev targets
uv run --group train python -m enth_ml.polish --workers 8 prepare --budget 5000 --out <scratch>/cases
uv run --group train python -m enth_ml.polish measure --cases <scratch>/cases --out <scratch>/m1.jsonl
uv run --group train python -m enth_ml.polish measure-create --cases <scratch>/cases --out <scratch>/m2.jsonl
uv run --group train python -m enth_ml.polish report --rows <scratch>/m1.jsonl
uv run --group train python -m enth_ml.polish report --kind measure-create --rows <scratch>/m2.jsonl --continued <scratch>/cases --longer 5000
```

- **What is exact and what is not.** Every distance is deterministic: the engine's renders are bit-exact and `enth match` and `enth create` are seeded. The CPU seconds are not, so the equal-time budgets (668 and 653 renders here) move between runs and machines.
- **Two create runs of the 4,000-render set stopped on the 300-second cap** under load (`gen-d-l2-04` at 3,265 renders, `hand-d-solar-lead-a` at 3,401). A capped run is a prefix of the full one; their finalists were used as they were, and for these two targets "create continued" is about 1,600 and 1,700 more job renders, not 1,000.
- **The rows of this run** are in the lane's scratch folder (`~/code/enth-scratch/s2/dpl/`: `fid30.jsonl`, `m1-rows-{0,1,2}.jsonl`, `m2-rows.jsonl`, `m2-rows-continued-b5000.jsonl`, `fdsim.jsonl`, `satur.jsonl`), not in the repository.
