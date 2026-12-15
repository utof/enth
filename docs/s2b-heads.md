# S2b: the model-head prototype (lane MHP)

> **Written by lane MHP on 2026-11-30, on layout-1 data.** The plan is [phase-s2b.md](phase-s2b.md) (the MHP row, amendment A6, "The reserved bins", "The training arms", decision 12). The code is `ml/enth_ml/proto/`, a prototype that never ships and that nothing else imports. **The decode is designed and measured; the T1 arms are built and tested on the CPU, and have not run:** the 2080 Ti was never idle and the T1 calibration (freeze F0b) has not run. Every T1 verdict below is therefore "pending", with the exact command.

**The question:** propose v0-b's eight heads agree on discrete choices. Can a deterministic decode, with no new kernel and no layout change, give create structurally different starts; and do binned heads or a field-averaged loss help the next model?

**The answers, in short**

| Question | Answer | Status |
| --- | --- | --- |
| Which decode does lane JNT build? | **`decode_keep`: today's eight starts, with the lowest-ranked repeats replaced by the most probable joint choices that no head chose** ([the specification](#the-decode-lane-jnt-builds)). Not "the K most probable distinct choices with re-paired rows", which the plan named: it finds the right structure more often and gives it a worse row ([why](#what-it-says)) | Measured on v0-b's dev outputs. Create at 250 and 500 renders decides `replace` (lane JNT's A/B) |
| Are the reserved bins used? | **Not as planned.** Sixteen equal bins cannot replace a semi's scalar: a bin is 6 semitones and a just-noticeable step is a quarter of one. What v0-b gets wrong is exactness on integer intervals, so the group worth its columns is an **interval class** beside the scalar ([the semis](#what-v0-b-gets-wrong-on-the-semis)) | **Measured at T1 (2026-12-05): the interval classes win.** `snap` beats `base` on best-of-8 (+0.015, beyond 3 paired SE) and lifts the top head's share within one JND step on both semis in both seeds (`osc1.semi` 41 → 47 %, `osc2.semi` 23–24 → 34 %); `bins` and `bins-wide` lose by 0.49 and 0.53 ([the results](#t1-results-2026-12-05)) |
| Is the loss field-averaged? | **No.** v0-b's rare fields are its worst (a route depth kept in 2 % of samples: 7.5 against a mean of 2.3), which is what the arm was for, but `field` lost on both measures at T1: best-of-8 by 0.134 and the field-averaged measure by 0.209 | Measured at T1, 2026-12-05 ([the results](#t1-results-2026-12-05)) |
| The two logged numbers | Head similarity on discrete choices and the oracle gap, in every evaluation's record under `proto` ([definitions](#the-two-logged-numbers)). v0-b: 0.918 and 0.587 | Built, tested |

## The joint decode

### The probability model

The network gives K = 8 head rows and 8 confidence logits. Each head is read as one component of a mixture over **joint choices** of the discrete variables.

- **The variables** are the layout's structure flags, route-presence cells and categorical groups, in that order: **structure first.** Layout 1 has 27: 4 flags, 16 cells, 7 groups (`proto/units.py`).
- **Gates.** A variable no decoded patch can show is *dead*, and a choice holds no value for it. Layout 1's gates are the layout's own module tree: `osc2.wave` is live when `osc2` is on, `noise1.color` when `noise1` is on, `lfo1.shape` when some `lfo1` cell is present, `lfo2.shape` likewise. On the dev labels these gates are exactly the mask's (a group is kept if and only if its gate is open, except `noise1.color`, kept in 95.5 % of the samples with `noise1` on). A gate always reads earlier variables.
- **Hidden variables.** A variable the hearing hides whatever the patch (`voice.mode` under one note: kept in 6.9 % of the dev samples) is closed for the whole decode.
- **Per head,** `p[h][v]` is a sigmoid of the logit for a flag or a cell (on: `q`, off: `1 − q`) and a softmax of the logits for a group.
- **The weights** are `π = softmax(confidence)`.

A choice `c` has the probability

    P(c) = Σ_h π[h] · Π_{v live in c} p[h][v][c[v]]

A dead variable contributes the factor 1: its alternatives are summed out, because nothing can tell them apart. So the canonical choices carry all of the probability (tested: they sum to 1).

**Why a mixture, and why the confidence.** It is the law of total probability under the winner-takes-all training. A head's cross-entropy terms are trained on the samples it wins, so `p[h]` estimates the choice given that `h` wins, and the confidence head is trained on which head wins. Measured, the mixture beats the simpler model that pools the heads into one product (below), and neither a temperature on the logits (0.7, 1.4) nor on the confidence (0.5, 2) improves it.

### The K most probable distinct choices (`top_k`)

Best-first branch and bound over the variables in order, never enumerating the space (`proto/joint.py`):

- A node is a prefix of decided variables with its weights `w[h] = π[h] · Π p[h][v][c[v]]`.
- Its priority is `Σ_h w[h] · ub[h]`, where `ub[h]` is the product, over the undecided variables, of the largest probability head `h` gives one of the variable's options, and 1 for a gated variable whose gate is not yet certainly open. The bound is never below the best completion, and a complete choice's priority is its probability, so complete choices leave the queue in descending probability.
- Ties leave in ascending order of the choice (lexicographic, dead = −1 first).
- A dead or hidden variable adds one child with the same weights; a live one adds a child per option.

**Distinct, and the swap (amendment A4).** A complete choice is kept unless its *signature* was kept before. The reference signature is the smaller of the choice and its image under each listed swap (layout 1: the LFO pair with its shape group and its row of cells), so two choices that differ only by a swap count as one, and the orientation kept is the more probable one. Lane JNT's signature is the decoded patch's (below), which also merges whatever else a phrase or a patch hides.

**Cost.** On v0-b's dev outputs the search takes 138 nodes at the median for 8 choices, 256 at the 99th percentile and 505 at most; 32 choices take 402 on average. A cap of 20,000 nodes is never near.

### The decode lane JNT builds

`decode_keep(replace, extra)` (`joint.decode_keep`):

1. **The heads' own starts stay.** Each head's own choice (the arg-max of each group, a flag or cell on above 0, as `decode` reads them today) with its own row, in the confidence head's order.
2. **Repeats.** Walking in that order, a head whose signature an earlier head already has is a repeat. The `replace` lowest-ranked repeats are dropped (fewer if there are fewer).
3. **New choices.** That many, plus `extra`, new starts are appended: the most probable joint choices (`top_k`) whose signature no head's own choice has, in descending probability.
4. **The row of a new choice** is the row of the head with the largest `w[h]` at it (the head most responsible for it; ties to the lower head), with the discrete entries overwritten so that today's `OutputLayout::decode` reads the choice: the chosen item's logit positive and the others negative, a flag or cell positive when on. A dead group keeps the head's logits; decoding resets it.

So `replace = 0, extra = 0` **is today's decode, bit for bit**; the starts number `K + extra`; and no head's own choice is ever lost. `replace` costs no render; `extra` costs one screening render each, so it belongs to the quality mode (rule 15).

**For the Rust port** (`propose/joint.rs`):

| Item | Rule |
| --- | --- |
| Inputs | The rows and confidences that passed today's checks (a non-finite row or confidence drops that head from the mixture too), and the job's `Hearing` |
| The table | Built from the layout: flags from `enables()`, cells from `routes()`, groups from `categorical()`. A group is gated by its module's enable entry when it has one, or by "any cell of this source" when its module is a route source. For layout 2: a cell whose destination module has an enable entry is gated by that flag, and a group gated twice needs both. Lane LAY's list of interchangeable slots gives the swaps |
| Arithmetic | `sigmoid` and `softmax` are `ops.rs`'s `f32` kernels (no new kernel). The results are widened to `f64`; `w` is multiplied in variable order; sums over heads ascend; `1 − q` is taken in `f64`. No other transcendental |
| The signature | The discrete content of the patch `decode` returns under the job's hearing (enabled modules, enum values, the set of routes), made the smaller of itself and its swapped images. A hidden variable is one the hearing hides for every patch; it is closed before the search |
| Order of the starts | The kept heads as today (descending confidence, ties to the lower head), then the new choices by descending probability. A new start records its probability and the head whose row it took |
| The cap | 20,000 nodes; if it ends the search, the starts found so far stand and the job gets a note |

**Tests to port** (`ml/tests/test_proto_joint.py`): on a small table, `top_k` equals brute-force enumeration in order and probability, for the mixture and for one component; the canonical choices sum to 1; a swap counts once and the kept orientation is the more probable; a hidden variable equals summing it out; the overwritten row decodes to its choice; `decode_keep` keeps every head's own choice, drops the lowest-ranked repeats first and appends exactly the most probable choices no head has. **Cross-check vectors:** `python -m enth_ml.proto fixture --outputs v0b-dev.npz --out F.json` writes 20 dev samples with their rows, confidences and the reference results for `top_k` and three `(replace, extra)` settings (one is at `~/code/enth-scratch/s2/mhp/joint-v0b-20.json`, 447 KB, not committed). The reference computes `exp` in `f64` with numpy, so a port through `libm::expf` agrees to about 10⁻⁶ relative, and two choices closer than that may swap places: compare probabilities with a tolerance and pin the port's own bits in its golden.

**What changes in JNT's acceptance row.** "The K starts are distinct joint choices, in probability order" becomes "the new starts are distinct joint choices no head chose, in probability order, and the kept starts are today's". The rest stands: two choices that differ only by a listed swap count as one; the same bits on every run; with `replace = 0` and `extra = 0` the 20-input golden of today's decode is unchanged.

## Measured on v0-b

`b-best.pt` (step 62,000) with the weights the model file holds, on the 9,324 samples of `r3/dev` seed 1. The dev set was rendered again on the laptop with today's `enth-datagen` (engine 0.4.0): all 157 shards match the SHA-256s of the October render, and the outputs reproduce the model card (best of 8 1.3717, top-ranked 1.9589, distinct choices 4.98).

**How a start is scored.** Against the label on the entries the mask keeps (24.3 of the 27 discrete variables per sample), the LFO swap allowed either way, as the loss allows it.

- **Right:** every kept discrete entry matches. **The discrete oracle:** some start is right.
- **Fit:** the row's Huber terms in JND units on the kept continuous values and depths, per kept entry (21.9 per sample).
- **Best start:** the lowest, over the starts, of the Huber terms plus a fixed price per wrong discrete decision, over the loss's own count of kept terms. The middle price, 8.25, is what v0-b's loss charges its own heads for a wrong decision on this dev set, on average (a right one costs 0.17).

### Today's heads are fewer choices than the model card says

| | |
| --- | ---: |
| Distinct joint choices among the 8, as the metric counts them (all 27 decisions) | 4.98 |
| Distinct after dead groups, a hidden `voice.mode` and the LFO swap are merged | **3.14** |
| Samples where all 8 heads make one choice, of those where some head is right (a 4,000-sample subset) | 55 % |
| Heads that share the right choice, when one has it (mean; the same subset) | 6.0 |

The 4.98 counted differences nothing can hear: the wave of an oscillator that is off, the shape of an LFO with no route.

### The table

| Decode | Starts | Distinct | Discrete oracle | Fewest misses (mean) | Fit of a right start¹ | Best start at 4 / **8.25** / 16 / 64 a miss |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| **Today: 8 heads, confidence order** | 8 | 3.14 | **34.6 %** | 1.454 | 1.753 | 1.261 / **1.426** / 1.705 / 3.264 |
| `decode_keep`, `replace` 1 | 8 | 4.11 | 39.6 % | 1.329 | 1.794 | 1.275 / 1.434 / 1.700 / 3.143 |
| **`decode_keep`, `replace` 2** | 8 | 5.03 | **43.0 %** | 1.249 | 1.841 | 1.291 / 1.446 / 1.703 / 3.066 |
| `decode_keep`, `replace` 3 | 8 | 5.88 | 45.6 % | 1.193 | 1.912 | 1.308 / 1.461 / 1.710 / 3.018 |
| `decode_keep`, `replace` 4 | 8 | 6.63 | 47.4 % | 1.155 | 2.066 | 1.335 / 1.487 / 1.732 / 3.004 |
| `decode_keep`, every repeat replaced | 8 | 8.00 | 50.0 % | 1.105 | 2.560 | 1.359 / 1.519 / 1.768 / 3.006 |
| `decode_keep`, `extra` 2 | 10 | 5.14 | 43.1 % | 1.243 | 1.753 | 1.254 / 1.408 / 1.663 / 3.022 |
| **`decode_keep`, `extra` 4** | 12 | 7.14 | **47.9 %** | 1.130 | 1.753 | 1.248 / 1.396 / 1.637 / 2.886 |
| `decode_keep`, `extra` 8 | 16 | 11.14 | 54.2 % | 0.987 | 1.753 | 1.241 / 1.380 / 1.601 / 2.711 |
| The plan's decode: the 8 most probable distinct choices, every head's row used once (`decode`, J = 8) | 8 | 8.00 | **50.7 %** | 1.143 | 2.547 | 1.302 / 1.487 / 1.771 / 3.120 |
| The same over the 4 most probable (J = 4) | 8 | 4.00 | 42.3 % | 1.416 | 1.911 | 1.289 / 1.468 / 1.757 / 3.288 |
| The same over the 2 most probable (J = 2) | 8 | 2.00 | 34.7 % | 1.734 | 1.698 | 1.287 / 1.471 / 1.785 / 3.589 |
| All 8 rows on the single most probable choice (J = 1) | 8 | 1.00 | 27.9 % | 2.083 | 1.557 | 1.290 / 1.483 / 1.827 / — |

¹ On the 3,227 samples where one of today's heads is right, the fit of the best right start (where the decode has one).

**The rank of the right choice**

| Order | First is right | Right within 2 | Within 4 | Within 8 | Within 16 | Within 32 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Today's heads by confidence, repeats skipped | 26.5 % | 31.3 % | 34.1 % | 34.6 % | — | — |
| Today's heads by the mixture's probability of their own choice | 28.0 % | 32.5 % | 34.4 % | 34.6 % | — | — |
| The mixture's choices by probability (`top_k`) | 27.9 % | 34.7 % | 42.3 % | 50.7 % | 58.4 % | 65.7 % |
| The pooled product's choices (no mixture) | 22.3 % | 29.5 % | 36.9 % | 44.9 % | 53.0 % | 60.4 % |
| The mixture with uniform weights instead of the confidence | 27.8 % | 34.7 % | 42.3 % | 50.4 % | 58.1 % | 65.6 % |

Paired on the oracle, `top_k`'s 8 against today's 8: both right 3,182, only `top_k` 1,541, only the heads 45, neither 4,556.

### What it says

1. **The joint choice is a real ranking signal.** Its two most probable choices cover what all eight heads cover (34.7 % against 34.6 %), and eight cover 50.7 %. Almost all of that is the mixture, not the confidence: uniform weights give 50.4 %. Pooling the heads into independent marginals loses 6 points: the heads carry correlations between decisions.
2. **But a head's row belongs to its own choice.** With every head's row kept and only the choices changed, the best start gets worse at every setting of the plan's decode, at every price up to 16 a miss (1.466–1.487 against today's 1.426 at the loss's own price). When a head is right, six heads usually share its choice, and the best of those six rows fits at 1.78; any single row picked for that choice fits at about 2.5 (the most responsible head 2.51, the most confident 2.69, the median row 2.49; on a 4,000-sample subset). Today's "repeats" are continuous alternatives, not waste.
3. **So keep the pairs and spend only the weakest repeats.** `decode_keep` with `replace` 2 lifts the oracle from 34.6 % to 43.0 % for 1.4 % on the best start at the loss's price, is level at 16 a miss and ahead beyond. At equal oracle it beats the plan's decode everywhere (43.0 % at 1.446 against 42.3 % at 1.468).
4. **Extra starts only gain.** `extra` 4 gives 47.9 % and a better best start at every price, for 4 more screening renders.
5. **Which price is create's is not known here.** The search refines continuous values and never changes a discrete one, and it can undo a module or a route that is wrongly on (level, wet or depth to zero) but not one that is wrongly off, nor a wrong enum. So a miss should cost create more than the loss charges, and more as the budget grows. Against that, R3b's arm A bought discrete diversity in training and lost early create gain (12 against 16 passes at 250 renders, [r3.md](r3.md#the-full-runs-model-a-against-b-and-the-model-card-lane-evm-2026-10-22)). Hence a decode that is today's at its zero setting, and an A/B.
6. **Half of the samples have no right start within 8, and a third none within 32.** The first start's misses are spread (shares of all samples): `lfo1.shape` 29 %, `lfo2.shape` 26 %, `osc2.wave` 21 %, `osc1.wave` 19 %, `comp1` on or off 15 %, an LFO into `osc1.level` 11 %. No decode over these heads fixes that; it is the model's.

**The A/B lane JNT should run** (rule 14; dev targets, paired seeds, read at 250 and 500 renders, and at 4,000 once F-obj holds):

| Arm | Setting | Renders against today |
| --- | --- | --- |
| Today | `replace` 0, `extra` 0 | 0 |
| Flash candidate | `replace` 2 | 0 |
| A stronger swap | `replace` 4 | 0 |
| Quality candidate | `replace` 2, `extra` 4 | +4 |

The plan's decode (J = 8) is 30 lines on `top_k` (`joint.decode`) if a fifth arm is wanted as the "all distinct" reference; this page does not recommend shipping it.

Two smaller findings. Dropping the repeat whose row is nearest another's, instead of the least confident, is slightly better at `replace` 4 (1.471 against 1.487) and no different at 2; not worth a second rule. And the GS2b check "the hypotheses differ" should count distinct **decoded** choices: v0-b's 4.98 is 3.14.

## What v0-b gets wrong on the semis

Errors against the label, in semitones (a JND step is 0.25):

| | `osc1.semi` | `osc2.semi` |
| --- | ---: | ---: |
| Top-ranked head within one JND step / within 1 st | 45.7 % / 78.2 % | 26.5 % / 54.8 % |
| The closest of the 8 heads within one step / within 1 st | 67.0 % / 91.8 % | 53.3 % / 81.4 % |
| Top-ranked head off by 9–15 st (an octave) / by more | 2.7 % / 3.3 % | 7.2 % / 9.2 % |
| The heads' spread over 11 st | 20 % of samples | 53 % |
| Label exactly 0: top-ranked within one step | 89.7 % | 71.3 % |
| Label exactly +12: top-ranked within one step / within 1 st | 33.7 % / 78.2 % | 19.4 % / 55.7 % |
| Labels that are exact integers | 45.7 % | 51.7 % |
| Share of labels on the 15 commonest integers | 41 % | 44 % |

- **The heads already split on octaves.** Winner-takes-all on an error in JND units makes them: an octave is 48 steps. So "the regression lands between the modes" is rare for the best head, and the top-ranked head is an octave or more off in 6–16 % of samples: a ranking problem more than a head problem.
- **The loss is exactness.** An exact +12 is predicted as "about 12" (within a semitone 56–78 % of the time, within a step 19–34 %). Search can close a quarter-tone, but it starts from a detuned interval.
- **Sixteen equal bins do not address either.** Over ±48 st a bin is 6 st and an octave is two bins. Read by an expectation over the neighbouring bins (`heads.bin_readout`), labels smoothed at 0.75 of a bin read a value back within 0.4 of a JND step in the middle half of the range, but two modes an octave apart then overlap and the read-out lands between them; labels smoothed at 0.02 of the range (0.32 of a bin, the brief's figure) keep octaves apart and read back more than a step off. Near an end of the range either is pulled inwards. (All four are unit tests.) A recipe that reads the bins *instead of* the scalar loses the fine value.

**The proposal for a pitch-like entry's 16 columns: an interval class.** One class per exact offset the priors put weight on, and a last class "other"; a hard label (the listed value within half a JND step, else "other"); read as "the class's value, or the scalar when the class is other", with the scalar trained on every sample as today. It is an ordinary categorical group: no smoothing rule, and it joins the joint decode as one more variable. The coordinator was told on 2026-11-30 for lane LAY, before F2b; if the width allows both encodings per entry, T1 arm 10 can choose.

## The arms

Five configs in `ml/enth_ml/proto/`, each `proxy-v0.toml` (T1: full-v0-b's network and recipe, 12,500 steps) plus the seam's keys. **Every arm is evaluated by the reference loss:** `ProtoLoss.forward` is the arm's training objective, the dev metrics read `ProposeLoss`'s terms, and a binned model writes its read-out into the entry's own column, so the first 102 columns are a layout-1 row in every arm and `train compare` tests the same measure.

| Arm | Config | What differs | Maps to |
| --- | --- | --- | --- |
| `base` | `t1-base.toml` | Nothing but the dev metrics class, which reads outputs only (tested: the trained weights equal a run without it) | — |
| `field` | `t1-field.toml` | The total is the mean over the 76 fields of each field's mean over the samples that keep it (a count under 8 of 256 is raised to 8). Which head wins a sample is unchanged | Arm 7 |
| `snap` | `t1-snap.toml` | An interval-class group beside each semi: 15 offsets and "other", weight 3 as a categorical; the scalar is trained as before | Arm 10, proposed encoding |
| `bins` | `t1-bins.toml` | Each semi as 16 equal bins, labels smoothed at 0.02 of the range, *instead of* its regression term; read-out over the arg-max bin ± 1 | Arm 10, the plan's encoding |
| `bins-wide` | `t1-bins-wide.toml` | The same at 0.75 of a bin (0.047 of the range), read-out ± 2 | Arm 10 |

- **The prototype-only exception, stated plainly.** `heads.bin_targets` and `heads.interval_targets` compute a label in Python: the bin weights, or the interval class, of a scalar that Rust wrote. That breaks "Python never computes a feature or a label" ([ml/README.md](../ml/README.md#the-ml-rules), rule 6 of the plan) for these three arms only, on layout-1 data, because layout 2's `encode` does not exist yet. Nothing here is a precedent: layout 2's bins and classes are written by Rust, and lane MLW's port reads them from the label.
- **The bin layer** is a second per-hypothesis matrix drawn after everything propose v0 draws, so with one seed the shared weights of every arm start identical (tested). It adds 33,024 parameters.
- **Not exportable, on purpose:** a binned model's read-out is not written to `ENTHMODL`. The decode side of an adopted encoding is `decode.rs`'s.

**Status: not run.** The 2080 Ti ran another project's jobs all night, and the T1 calibration, which goes first, has not run (lane TRE's handoff). The arms were trained on the CPU through the seam on synthetic shards (`tests/test_proto_heads.py`) and nothing more.

**The exact commands** (after `exp-fast/runs/CALIBRATION-DONE` exists on the 2080 Ti machine, the pause switch is off and the GPU has been idle for 10 minutes, which the wrapper checks):

```bash
# from the laptop: ship the lane's code beside the calibration's, and the job script into lane TRE's bin
git -C ~/code/enth-worktrees/mhp archive HEAD ml crates/enth-solver/src/propose/layout-v1.txt | ssh <train-host> 'mkdir -p ~/utof/enth-train/exp-mhp && tar -x -C ~/utof/enth-train/exp-mhp'
git -C ~/code/enth-worktrees/mhp rev-parse --short HEAD | ssh <train-host> 'cat > ~/utof/enth-train/exp-mhp/COMMIT'
scp ~/code/enth-scratch/s2/mhp/remote-files/et-mhp <train-host>:utof/enth-train/bin/et-mhp
# start: 10 runs of about 11 minutes, one at a time, then the comparisons
ssh <train-host> '~/utof/enth-train/bin/et paused && ~/utof/enth-train/bin/et-job --gpu mhp -- et-mhp'
# done-file: ~/utof/enth-train/logs/mhp.exit (0 done; 75, 76: start again later; 78: paused by the owner)
# results: ~/utof/enth-train/exp-mhp/runs/mhp-compare/{compare-<arm>.md, compare-<arm>-fieldavg.md, arms.md, two-numbers.md, verdicts.json}
```

`et-mhp` runs `python -m enth_ml.train run --config enth_ml/proto/t1-<arm>.toml` for seeds 1 and 2 on parts 101–107 and then `python -m enth_ml.proto arms RUNS`, which writes, per arm, `train compare base-s1,base-s2 <arm>-s1,<arm>-s2` (so "B better" means the arm wins) and the same test on the field-averaged measure. It is rerun-safe and resumable. About 1.9 GPU-hours.

**How each arm is read**

| Arm | Wins if | Also read |
| --- | --- | --- |
| `field` | `compare` on the field-averaged measure says "B better" and on best-of-8 does not say "A better" | The rare fields' means (`proto.field_mean`): the route depths and `voice.glide` |
| `snap` | `compare` on best-of-8 does not say "A better", and the top-ranked head's share within one JND step rises on both semis in both seeds | The same share when the label is an exact interval; octave-off shares |
| `bins`, `bins-wide` | The same two conditions | Expected to lose on the within-one-step share; if one does not, the read-out argument above is wrong |

The calibration's seed SD exists since 2026-12-05 (0.0012 for A against B; each arm's own replicates give theirs below).

### T1 results (2026-12-05)

Ten runs on the 2080 Ti machine (seeds 1 and 2, parts 101–107, 12,500 steps, about 11–17 minutes each), code at `4792f6a` (main, with lane FUP's fix to `proto/heads.py`'s dev metrics). A = `base`.

| Arm | Best-of-8, Delta (A − B) | Threshold | Seed SD | Verdict | `osc1.semi` / `osc2.semi` within one JND, top head (seeds 1, 2) | Reading |
| --- | ---: | ---: | ---: | --- | --- | --- |
| `base` | — | — | — | — | 41.0, 41.1 % / 23.0, 24.1 % | — |
| `snap` | **+0.0149** | 0.0067 (3 paired SE) | 0.0020 | **B better** | **46.8, 46.8 % / 34.2, 34.0 %** | **Wins** by its rule: best-of-8 not worse, the share rises on both semis in both seeds. Field-averaged: no decision |
| `field` | −0.1340 | 0.0085 (2 seed SD) | 0.0042 | A better | 38.2, 37.8 % / 22.6, 22.4 % | Loses; its own measure also says A better (−0.209) |
| `bins` | −0.4918 | 0.0244 | 0.0024 | A better | 18.8, 19.2 % / 1.6, 1.6 % | Loses, as expected: the read-out cannot land on a semitone |
| `bins-wide` | −0.5296 | 0.0241 | 0.0031 | A better | 8.8, 8.7 % / 1.4, 1.3 % | Loses, as expected |

**For TRN and layout 2:** train the interval-class groups beside the scalars (lane LAY's "classes" reading). After the F3m judge's M2 (lane F3J, 2026-12-05) layout 2 reserves classes only, one group per semi, the two this arm measured among them: `osc1.semi` 282–297, `osc2.semi` 298–313, `wt1.semi` 314–329, `comb1.semi` 330–345; the equal-bin groups are gone. The pad gives the two `osc` groups no loss (a `ds1` label cannot hold their class, rule 6), so they train on the `ds2` half only. T2 confirms on layout 2 (the arm ran on layout 1's `osc` semis). **For JNT:** decode reads the class unless it is "other", else the scalar. The tables per arm are `compare-<arm>.md` and `arms.md` in `~/code/enth-scratch/s2/mhp/t1/mhp-compare/` (and `exp-mhp/runs/mhp-compare/` on the machine).

## The two logged numbers

`heads.ProtoMetrics` adds a `proto` block to every evaluation's record in `metrics.jsonl` (name it with `metrics_class`; it changes no weight).

| Number | Definition | v0-b on dev |
| --- | --- | ---: |
| **Head similarity** | Over the 28 pairs of heads, the mean share of the 27 discrete decisions two heads agree on. 1 means the heads never differ | 0.918 (0.927 on kept entries) |
| Pairs identical | The share of pairs with one joint choice | 23.6 % |
| **Oracle gap** | Top-ranked minus best-of-8: what a perfect ranking would save | 0.587 |
| Oracle gap, relative | Mean-of-8 minus best-of-8, over mean-of-8. 0 means the heads are interchangeable | 34.0 % |
| Discrete oracle; top-ranked right | Some head, or the top-ranked head, has every kept discrete entry right | 34.6 %; 26.5 % |
| Per semi | The best and top-ranked heads' error in JND steps: median, within 1 and 4 steps, an octave off; some head within a step | [above](#what-v0-b-gets-wrong-on-the-semis) |
| Field-averaged best | The best head's loss with every field weighted equally; per segment and per field; `fa_best` per sample | 2.127 (best-of-8: 1.372) |

By segment, the field means of v0-b's best head: continuous 2.30, depth 4.26, categorical 0.54, structure 0.18, presence 0.15. The worst fields are rare ones: the depths of `env2` into `osc1.level` and `osc1.fine` (kept in 2.4 % of samples: 7.5), `env2` into `osc1.pw` (0.5 %: 7.9), `voice.glide` (6.9 %: 4.7).

## What the other lanes need

**Lane JNT**

- Build `top_k` and `decode_keep` as [specified](#the-decode-lane-jnt-builds), with `replace` and `extra` as settings whose zero is today's decode.
- The acceptance row's "K distinct choices" changes as stated there; the create A/B has four arms.
- The reference, its tests and the cross-check vectors are in `ml/enth_ml/proto/` (`units.py`, `joint.py`, `measure.fixture`).

**Lane LAY**

- No layout change is needed for the decode: the gate table is built from the layout's own entries.
- The bins: [the interval-class proposal](#what-v0-b-gets-wrong-on-the-semis). Equal smoothed bins should not be the only encoding reserved for a pitch-like entry.
- If equal bins are written anyway, let the bins reach about two deviations past each end of the entry's range, or the labels near an end are one-sided. (Layout 2 now has none: lane F3J replaced them with interval classes for all four semis, [r3.md](r3.md#the-reserved-groups-amendment-a6).)

**Lane MLW** (what moves into `train/` for layout 2)

| From `proto/heads.py` | Into | Note |
| --- | --- | --- |
| `ProtoMetrics`' block: head similarity, pairs identical, the oracle gaps, the discrete oracle | `metrics.py`, per segment (old and appended) and over every listed swap | The plan asks for the first two at every tier. Count distinct choices on gated, swap-merged decisions as well as raw |
| `ProtoLoss.fields` and `arm_losses`: per-field terms and masks `[B, K, fields]` under the better labelling | `loss.py` | It is what a field-averaged total, a per-segment weight (arm 6) and a per-entry loss scale (arm 8) all need |
| The field-averaged total, behind a key | `loss.py` | Only if the `field` arm wins. Layout 2's fields differ far more in how often they are kept |
| The bin or interval terms | `loss.py`, reading the targets from the label's own columns | Only if an arm wins. `bin_targets` and `interval_targets` do not move: Rust writes those |
| `fa_best` in the per-sample file; `arms.py`'s second verdict | `metrics.py`; a `--metric` option for `compare` | `arms.py` tests another measure by rewriting the file's `best` |

The prototype reads layout 1's constants (`model/layout.py`) and the seam as committed at `441479a`. If the layout becomes an object read from the manifest, `proto/` needs the same constants kept or a small edit; run `tests/test_proto_*.py` after the merge.

**Lane TRN**

- Arm 7 is `t1-field.toml`, arm 10 `t1-snap.toml` and `t1-bins*.toml`, arm 9 lane JNT's A/B. The T1 runs above are layout-1 runs on `ds1`; the layout-2 arms are TRN's.
- Log the two numbers at every tier with `metrics_class = "enth_ml.proto.heads:ProtoMetrics"` until lane MLW's port lands.
- **A training lever this page points at:** the top-ranked head is right 26.5 % of the time and the mixture's first choice 27.9 %, while some head is right 34.6 %. A better confidence would buy up to 8 points of first-start accuracy at no decode cost.

## Learned about what is out of scope

- **A token decoder (decision 16).** The mixture of eight products beats one product by 6 points of oracle, so correlations between discrete decisions matter, and a third of the samples have no right choice among the 32 most probable. Both are what a joint model over tokens is for. Nothing here says two layers would do.
- **Render-reward fine-tuning (S2c).** It needs a stochastic policy. The mixture is one over joint discrete choices, as built: sampling from `P(c)` needs no new head.
- **A larger proposer (decision 27).** Nothing measured.

## Reproduce

```bash
cd ml && uv sync --group train
# the dev set (about 5 minutes on 4 workers on an idle laptop; 9,324 samples kept, 0.92 GB)
enth-datagen ds1 gen --count 10000 --seed 1 --stream r3/dev --out DEV --workers 4 --gr3 ../content/gr3
uv run --group train python -m enth_ml.proto outputs --ckpt b-best.pt --dev DEV --out v0b-dev.npz
uv run --group train python -m enth_ml.proto measure --outputs v0b-dev.npz --out OUT \
  --variants mix,mix-uniform,pool,decode-J1,decode-J2,decode-J4,decode-J8,keep-swap1,keep-swap2,keep-swap3,keep-swap4,keep-swap8,keep-add2,keep-add4,keep-add8
uv run --group train python -m unittest discover -s tests -p 'test_proto_*.py'
```

`measure` writes `measure.json` (every number of the tables above), `measure.md` and a per-sample file. Set `OMP_NUM_THREADS=2` on a loaded machine: torch's threads otherwise make the tests several times slower.
