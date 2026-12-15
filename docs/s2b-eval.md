# S2b evaluation: the sets and the protocol

- **Status: a design, with the sets that can exist today written and hashed (lane EVD, 2026-11-30).** Lane EVB builds the kit from this page and adds an "as built" section at its end. Nothing here has been run through create.
- **The ds2 half is filled (lane EVS, 2026-12-05):** where this page says "pending", "143" or "interim", read [As amended](#as-amended-lane-evs-2026-12-05) at its end. The design's text is left as it was written.
- **What it is for:** every sound-to-patch change of S2b ([phase-s2b.md](phase-s2b.md)) takes one A/B on these sets, read in both create modes (rule 14). The sets, their hashes and the exclusion entries are in [`content/s2b-eval/`](../content/s2b-eval/README.md).
- **In one line:** 203 dev target runs read flash in 1.7 machine-hours an arm and resolve a 6–8 point pass-rate lift; a 24-target core reads quality in under 4 machine-hours; a sealed 110-target test half is read once, at T3. A step's whole A/B costs about 5.4 machine-hours, against the 60 that [risk 17](phase-s2b.md#rules-for-every-lane) feared.

Terms used below:

- **A run** is one create job on one target with one seed, in render mode.
- **A machine-hour** is 24,000 CPU-seconds of rendering: 6.67 cores busy for an hour. That is what the laptop's 8 workers deliver, and [r3.md](r3.md#the-dev-measurement-2026-10-22-an-early-gain-a-wash-at-the-endpoint)'s 186 renders a second is that rate at the dev targets' mean cost of 37 ms a render.
- **`base0`** is create as it stands before S2b's first change: the build lane CRO branches from, with v0-b and the v1 bank.

## What the records already say

These are measured, from run records that exist (lane TPL's grid of 2026-10-27 and the October dev runs). They set the design's sizes.

| Fact | Number | From |
| --- | --- | --- |
| The same build and settings with another seed flip a pass | On 6–12 % of (target, seed pair) on the S2a pairs, at 500 and at 4,000 renders | TPL's `P0P` and `P1P` runs, seeds 1–3 |
| Spread of a paired A-against-B difference in `sound/1` percent, S2a targets | 13 points between targets, **26 points between seeds of one target** | TPL, today's templates against + S2a, bank, 4,000 renders |
| The same on generator-v1 and anchor targets | 9.5 points; 16 of 30 targets do not move at all | GR3 dev, arm A against arm B, 4,000 renders |
| CPU per render | Generator levels 2–4: 17–19 ms. Level 5: 74 ms. Anchor presets: 42 ms. S2a pairs: median 54 ms, from 5 to 150 | The same records |
| A two-note phrase | Half of generator level 5's draws (41 of 81 seeds tried) | `select_gen.py`'s log |

Three consequences:

1. **Seed noise on S2a sounds is as large as the effect of most changes.** A set of 23 targets with three seeds resolves about 10 points of mean `sound/1`, as lane TPL found. More targets beat more seeds: at equal runs, the variance is `σ_target²/T + σ_seed²/(T·S)`, so one seed on three times the targets always wins.
2. **A render costs 30 times more on one target than on another,** so "15 minutes" is a different number of renders for each target. The quality budget is set per target ([below](#quality-marks-budgets-and-cost)).
3. **Create plays one note.** Two-note targets cannot move under any S2b change, so the new sets leave them to GR3's two-note stratum.

## The sets

| Set | Split | Targets | Seeds in an A/B | Strata | What it is for |
| --- | --- | --- | --- | --- | --- |
| **`pairs`** (the S2a dev pairs) | tune | 23 | 1 (1–3 at a gate) | 12 sketches, 3 anchor renders, 8 hold-out patches; the templates' four genres | The F-obj gate, and sweeping a knob |
| **GR3 dev** | tune | 30 | 1 | GR3's own: generator levels 1–5, anchor presets | The link to October's numbers; sweeping a knob |
| **`bass` dev** | dev | 30 (15 bases × wet, dry) | 1 (1–2 at a gate) | 10 families; dry, `dist`, `ott`, `dist`+`ott` | Adoption, on the sounds S2a was built for |
| **`synth-gen` dev** | dev | 60 | 1 | Generator level 2, 3, 4, 5: 6, 12, 18, 24 | Adoption, on the old parameter space |
| **`synth-ds2` dev** | dev | 60, **pending** | 1 | Register (30 bass, 30 above); mixture source; S2a kinds on | Adoption, on S2a structure |
| **`bass` test** | test | 30 (15 bases) | 1–2 | As dev | The sealed read |
| **`synth-gen` test** | test | 40 | 1 | Levels 2–5: 4, 8, 12, 16 | The sealed read |
| **`synth-ds2` test** | test | 40, **pending** | 1 | As dev | The sealed read |
| Slot: real one-shots | test | 0 of 20 | — | — | Decision 21; empty |
| Slot: other synths | test | 0 of 40 | — | — | Decision E3; empty |

- **Synthetic create targets: 200,** 120 dev and 80 test. **Dev runs in an A/B: 203** (23 + 30 + 30 + 60 + 60), or 143 until the ds2 half exists. Two of them are the same sound: `wobble-machine` a and b are in `pairs` and in GR3 dev, and count once.
- **No set overlaps GR3's test half.** `check.py` asserts it by id, seed, code, fingerprint, file hash, stem and preset name. `pairs` holds two renders of a preset that is also in GR3's **dev** split (`wobble-machine`), as lane TPL built it.
- **Every target has a target patch,** so `sound/1` is defined on all of them. Only the two empty slots would not have one.

### Three splits, not two

| Split | Rule | Why |
| --- | --- | --- |
| **tune** | A knob is swept here: a weight, a band's width, a template | These targets are spent. TPL adjusted the templates on them three times, CRO fits the guard on them, and SEL will fit the tie band on them |
| **dev** | One setting, fixed on tune, takes rule 14's A/B here. Nobody sweeps on dev | An A/B's verdict leaks one bit. A sweep leaks the set |
| **test** | Read once, at T3, for the GS2b table. Every read is appended to `content/s2b-eval/runs.jsonl` | [Risk 11](phase-s2b.md#rules-for-every-lane): the held-out measures become the next thing tuned against |

**Tuning on the ten sketches stays allowed** (decision E1). They were never held out: the four templates were built from them. What changes is how their numbers are read:

- **The coverage count is a floor, not a gain.** GS2b's "S2a sounds are reached" (5 of 10 today) says that nothing broke. It cannot say that S2a sounds are reached in general.
- **A gain is claimed on the dev sets and confirmed on the test half.** The bass set is the honest version of the sketches: the same ten families, other recipes, a test half nobody has run.

### The bass held-out set

No benchmark for growls, reeses or wobbles exists anywhere ([the report](../_local/research/2026-11-30-01-sound-to-patch-next-model.md), row 6), so this one is ours.

- **Content:** our own patches. Three base recipes for each of report 04's bass families 1–10: sub, wobble, reese, growl, metallic FM, riddim, vowel, screech and laser, foghorn, neuro. Each is written from that report's description of the family. None is one of the ten sketches, the four create templates or TPL's hold-out patches.
- **With and without distortion and OTT:** every base is a **wet** file and a **dry** twin. The dry file is the wet one with every `dist` and `ott` module removed. The wet treatments are `dist` alone 10, `ott` alone 9, both 11. The hash split put 7, 3 and 5 of them in dev and 3, 6 and 6 in test.
- **Register:** each base plays its own key, dealt by hash from E1 to G2 (MIDI 28–43), at velocity 100, held 1.5 s of 3 s. No `semi` offset stands in for the key, unlike the sketches.
- **Split:** by base, by hash, inside each family: 15 bases in dev and 15 in test, and every family is on both sides.
- **A wet and a dry render are not independent.** Intervals resample the 30 bases. The power table below counts renders, so read the bass rows as an upper bound.
- **How blind it is:** the recipes were written by an agent that had read TPL's results, before any S2b run. Each file was validated and rendered once to see that it is audible (−28.8 to −11.2 LUFS). None was run through create, scored or listened to. Nobody has heard them; the bass sitting ([Listening](#listening-design-only-nothing-is-run)) would be the first time.
- **The slot for real one-shots** is `real-01` … `real-20`, test only, empty. A clip there has no target patch, so it is judged by the held-out families and by ear.

### The synthetic targets

- **The generator half is written:** 100 generator-v1 codes of levels 2–5, one held note each, with the selection rule of GR3 (not silent, no fingerprint twice, nothing within one minimum step of another target here or in GR3). Their seeds sit in two unused parts of GR3's own seed block, so `ds1` and the v1 bank never drew them.
- **Weighted to the hard levels.** Levels 4 and 5 hold 70 %. Levels 2 and 3 pass early (levels 1–3: 11 of 11 by 1,000 renders, [gr3.md](gr3.md#dev-tuning-arm-a)); they are kept to catch harm.
- **The ds2 half is a rule and a tool.** 60 dev and 40 test targets from the streams `s2/eval/dev` and `s2/eval/test`, which lane DS2 reserves. A target is a `ds2` sample with at least one S2a kind on and audible, half of them in the bass register. The rule is in `sets.toml`; the amendment fills it after F3m.
- **A random preset flatters a system.** One published encoder lost 85.8 % of its retrieval score on hand-made presets. So the synthetic sets are read beside the bass set, never instead of it, and the report prints them apart.

### Hand-made presets from other synths

What was found, and what needs you:

| Source | Licence, as read at the source | Usable? |
| --- | --- | --- |
| **NSynth's test split** (4,096 notes of 4 s at 16 kHz, from commercial sample libraries; the test instruments do not overlap training's) | CC BY 4.0, read on its dataset page on 2026-11-30 | **Yes, as audio.** It is a published dataset with a clear licence, and the newest papers test on it. Its `synthetic` instruments are hand-made presets of other synths. It needs your OK to download, and an attribution line |
| GR3's own references (20 CC0 synth one-shots) | CC0 | No: they are GR3's test half |
| Freesound, more CC0 one-shots | Per clip | Only through the API with your account, picked blind as GR3's were |
| Preset files of Surge XT, Vital, Dexed | GPL-3.0 code; the presets' own terms were not read | No. A preset file is parameters of another engine. Mapping them onto ours would need that engine's code |

**Default (decision E3): the slot stays empty.** If you say yes, 40 NSynth test notes are picked by hash, 20 of `bass_synthetic` and 20 of the other synthetic families. They join the test split only, have no target patch, and are judged by the held-out families and by ear.

## What each set can detect

The tests are `gr3-report`'s ([gr3.md](gr3.md#the-statistics)): the exact one-sided McNemar test on passes and the exact Wilcoxon signed-rank test on per-target differences. `content/s2b-eval/power.py` computes the table; all figures are for 80 % power at one-sided p < 0.05.

| Set | Runs | Pass-rate lift detected, with 5 % and 10 % of targets flipping by noise | Win rate detected among targets that move, none tied and half tied | Mean `sound/1` shift resolved, S2a-like and generator-like noise |
| --- | --- | --- | --- | --- |
| `pairs`, three seeds | 23 × 3 | 32, 36 points | 75 %, 86 % | 10.3, 4.9 points |
| GR3 dev | 30 | 26, 29 | 72 %, 84 % | 13.1, 4.3 |
| `bass` dev | 30 | 26, 29 | 72 %, 84 % | 13.1, 4.3 |
| `synth-gen` dev | 60 | 15, 17 | 66 %, 72 % | 9.3, 3.0 |
| `synth-ds2` dev | 60 | 15, 17 | 66 %, 72 % | 9.3, 3.0 |
| **All dev: the flash tier** | **203** | **6, 8** | **59 %, 63 %** | **5.0, 1.7** |
| Quality core Q24 | 24 | 31, 35 | 76 %, 87 % | 14.7, 4.8 |
| Quality core Q48 | 48 | 18, 20 | 69 %, 76 % | 10.4, 3.4 |
| `bass` test, two seeds | 30 × 2 | 26, 29 | 72 %, 84 % | 10.2, 4.3 |
| **All test** | **110** | **9, 11** | **63 %, 68 %** | **6.8, 2.3** |

- **The report was right about 30 targets.** GR3 dev alone needs a 26–29 point lift, which is 8 or 9 targets changing sides. With no noise at all, the least that can reach p < 0.05 is five targets flipping one way and none the other.
- **The flash tier is seven times the targets and resolves about a quarter of the difference.**
- **The quality cores only see large effects:** an overshoot repaired, a structure reached. That is what a long budget is for. A small quality gain is adopted through the carry rule ([below](#the-decision-rule-fixed-in-advance)).
- The sign-test figures are a floor for the Wilcoxon test. `power.py` needs 76 untied targets for a 65 % win rate where [gr3.md](gr3.md#the-statistics) says 69: it asks that the power stay at 80 % from that size on, and the exact test's power is not monotone.

## The measures

Every report prints `sound/1` and three families, each with a 95 % interval, at every mark of both modes.

| Family | Id (lane HOM may rename; the report prints the id) | What | Units | Who else uses it |
| --- | --- | --- | --- | --- |
| **The endpoint** | `sound/1` | The game's scorer through the target's own performance, after the kit's register shift: percent, pass at 90, and its distance in JND | JND; percent | Nothing in create. It is in neither the objective nor the pick |
| **A. Pooled log-mel** | `logmel-jnd` | `sound/1`'s log-mel part alone: the v1.1 distance over the whole performance, in the target's own JND units. The record splits `sound/1`'s JND into this, the pitch term and the odd-share term | JND | **Kin to the search objective** (a pooled log-mel on a 3 s window). A gain here alone proves nothing |
| **B. MFCC with DTW** | `mfcc-dtw/1` | Lane HOM's "wMFCC", as the 2025–2026 papers report it | HOM's raw distance | The reserve on a clip with no target patch (decision E5) |
| **C. Spectral transport** | `sot/1` | HOM's per-frame 1-D Wasserstein distance between normalised spectra. It sees pitch, ratio and cutoff moves | Raw | Lane SEL's pick |
| C, beside it on moving sounds | `rms-env/1` | HOM's unpooled RMS-envelope cosine at a 5–10 ms hop | Raw | SEL's pick |
| Experimental | `modspec/1` | HOM's per-band modulation spectrum. No published validation; printed, never part of a verdict | Raw | SEL's pick, if SEL keeps it |
| Kept from October | `mfcc-mse` | The kit's MFCC mean squared error, GR3's Goodhart guard | Raw | Nothing |
| Information | `structure/1` | Printed, never gated | Percent | Nothing |

- **All of them are computed on the same two renders** `sound/1` hears: the target and the candidate through the target's whole performance, after the register shift. Not on the objective's 3 s window.
- **None is a term of the search objective** (rule 12). Family A is the objective's kin and is labelled so in every table.
- **B and C are the pick's own measures** once SEL lands. Both arms of an A/B are picked by them, so the bias cancels in a paired difference. It does not cancel when the pick rule itself is the change: **SEL's own A/Bs are judged by `sound/1` alone.**
- **One measure always stays out of both the objective and the pick.** On every set here that is `sound/1`. For a clip with no target patch the default reserve is `mfcc-dtw/1`, which means SEL's pick leaves it out (decision E5). SEL can test that for free: both pick rules read the same archive, with no new render.

### The intervals

| Number | Interval |
| --- | --- |
| A pass rate of one arm | Wilson, 95 % |
| The median of a measure, one arm | Percentile bootstrap over targets, 10,000 resamples, a fixed seed. A target with several seeds is averaged first. The bass set resamples its bases |
| The paired difference in `sound/1` JND | The Hodges–Lehmann estimate and its exact interval, as `gr3-report` has them, with the Wilcoxon p |
| The paired difference in a raw family (B, C) | Per target, `ln(d_B / d_A)`. The median as "percent closer", with a bootstrap interval, the Wilcoxon p, and the share of targets that got closer with its Wilson interval |
| A disagreement rate | Wilson |

Raw distances are not comparable between targets, which is why B and C are read as ratios. Only family A and `sound/1` have a per-target JND scale.

## The modes and their marks

| | Flash | Quality |
| --- | --- | --- |
| Marks, in renders | 250, 500, 1,000, 2,000, **4,000** | Flash's, then 8,000, 16,000, 32,000, 64,000, 128,000 and the target's own budget `Q_t` |
| Verdict mark | 4,000, with 250 as the early mark | `Q_t` |
| Render cap | 4,000 | 128,000: 11.5 minutes at 186 renders a second. The next doubling would be 23 minutes |
| What a run is | Today's create | The same run, continued. A capped run is an exact prefix of a longer one ([r3.md](r3.md#the-determinism-contract), point 3), so **one quality run holds the flash run and every mark between** |

Every run is in **render mode**. Its result does not depend on the machine, its load or its worker count, so runs can be spread over machines, stopped and resumed target by target. Nothing waits for 15 real minutes under a lock: a timed run's render-count twin is the same job ([gr3.md](gr3.md#modes-and-twins)).

### Quality: marks, budgets and cost

**A target's quality budget is a CPU budget, turned into renders once.**

`Q_t = min(128,000, floor(B / c_t))`

- `c_t` is the target's CPU seconds per render, measured in `base0`'s 4,000-render run with seed 1 on the reference machine.
- `B` is **4,000 CPU-seconds for an A/B** (the 10-minute reading) and **6,000 for a gate** (the 15-minute reading). Both are inside your "up to 10–15 minutes", and the 15-minute run contains the 10-minute one.
- The kit writes `c_t` and both budgets into `content/s2b-eval/quality-budgets.toml` once. After that the table is an input, the same for both arms of every A/B.

| A target that costs | Example | 10-minute budget | 15-minute budget |
| --- | --- | --- | --- |
| 5 ms a render | `s07b-laser` | 128,000 (the cap; 1.6 minutes) | 128,000 |
| 18 ms | Generator levels 2–4 | 128,000 (5.8 minutes) | 128,000 |
| 37 ms | The dev mean | 108,000 | 128,000 (11.8 minutes) |
| 54 ms | The S2a median | 74,000 | 111,000 |
| 74 ms | Generator level 5 | 54,000 | 81,000 |
| 150 ms | `s09-foghorn` | 26,700 | 40,000 |

That reproduces the plan's "about 110,000–170,000 renders, fewer on S2a patches" from measured costs, and it keeps every quality run under 10 or 15 minutes of the reference machine by construction.

**Which targets get a quality run** (the checks' open question, [phase-s2b.md](phase-s2b.md#open-checks)):

| Core | Targets | Seeds | Used for | Machine-hours, one arm |
| --- | --- | --- | --- | --- |
| **Q24** | 6 bass, 8 ds2, 6 generator (levels 4–5), 4 pairs with S9 | 1 | Every A/B, at the 10-minute budget | about 3.7, **at most 4.0** |
| **Q48** | Twice that; Q24 is inside it | 1 | A quality-only step at 10 minutes; a gate at 15 | about 7.4 (at most 8.0); about 11 (**at most 12.0**) |
| Test core | 10 bass, 8 ds2, 6 generator | 1 | The sealed read, at 15 minutes | at most 6.0 |

- **The cores are picked by strata named in advance and by hash,** never by a result. Picking the targets a baseline failed would hand any second arm a gain by regression to the mean.
- **Generator levels 2 and 3 are left out of the cores:** they pass early, and the flash tier watches them.
- **Until the ds2 half exists,** the interim cores hold 10 bass, 8 generator and 6 pairs (Q24) and twice that (Q48). The lists are in `sets.toml`.

### What an evaluation costs

Per arm, on the reference machine:

| Tier | Runs | Machine-hours |
| --- | --- | --- |
| The quick look: pairs, bass dev, 40 synthetic targets, flash | 93 | 0.8 |
| **The flash tier:** every tune and dev target, one seed | 203 | **1.7** (1.1 until the ds2 half exists) |
| The flash tier with the gate's seeds (pairs × 3, bass × 2) | 279 | 2.4 |
| Q24 at 10 minutes | 24 | 3.7 |
| Q48 at 10 minutes | 48 | 7.4 |
| Q48 at 15 minutes | 48 | 11 |

| What is measured | Tiers | Machine-hours |
| --- | --- | --- |
| **One A/B of a step** (rule 14) | Flash tier + Q24 at 10 minutes, the new arm only | **5.4** |
| A step that acts only past 4,000 renders | Flash tier + Q48 at 10 minutes | 9.1 |
| A gate arm (F-obj, T3) | Flash with the gate's seeds + Q48 at 15 minutes | 13.4 |
| The sealed read, one arm | The test half in flash + the test core at 15 minutes | 7.2 |

- **Only the new arm is run.** A step's baseline is the arm adopted before it, whose records exist. The first A/B also runs `base0`, once, at the gate's tier.
- **Against risk 17's 60 machine-hours:** that figure was 40 targets × 3 seeds × 2 arms × 15 minutes. One seed, one arm, a 24-target core and the 10-minute reading make it 5.4, flash included.
- **S2b as a whole is about 165 machine-hours** if every step takes its full A/B: `base0` 13, about twelve ordinary steps 65, about five quality-only steps 46, two gate arms 27, the sealed read of two arms 14. That is CPU, at any load, on any machine; it needs no GPU and no quiet lock.
- **Three levers, if that is too much** (the coordinator's call): run the quick look first and drop a clear loser for 0.8 hours; skip the quality tier for a change that is read at 250 and 500 only (the joint decode, a T1 arm); cut Q24 to its first 16 targets, which raises the lift it can detect from 31–35 points to 43–48.
- **Equal renders are not equal time.** Every report prints each arm's CPU per render against the baseline's. When the ratio leaves 0.95–1.05, the verdict is read again at equal CPU, at the mark at or below the baseline's CPU budget, as [gr3.md](gr3.md#dev-tuning-arm-a) did for the window variants.

## The protocol of an A/B

1. **Two arms, one build each, one change between them.** Both arms run create's product configuration: every enabled template, the bank, the model if the arm has one. The record names the objective's metric id (rule 11), the selection rule, the mode's settings, the bank's and the model's hashes, and `sets.toml`'s hash.
2. **Paired:** the same targets, seeds and budgets. Seed 1 everywhere; a gate adds seeds 2 and 3 on `pairs` and seed 2 on `bass`.
3. **Flash:** the flash tier, read at 250, 500 and 4,000 renders.
4. **Quality:** Q24 at each target's 10-minute budget, with the curve at every mark it reaches.
5. **What is read at a mark** is the candidate create would return there. Before SEL that is the best by the objective. After SEL it is the held-out pick, and the report prints both.
6. **A target with several seeds is one unit.** Its `sound/1` JND and its raw distances are averaged over the seeds, and it passes when more than half of its seeds pass.

### The decision rule (fixed in advance)

It may change only before the first A/B that lane EVB's kit reports.

- **Primary:** the paired difference in `sound/1` JND, by the exact Wilcoxon signed-rank test, one-sided, with the Hodges–Lehmann interval.
- **Secondary:** `sound/1` passes, by the exact McNemar test.
- **Guards:** families B and C, by the Wilcoxon test on their log-ratios.

| Verdict | Means |
| --- | --- |
| **Wins in a mode** | The primary favours the change at p < 0.05 at the mode's verdict mark, and neither the secondary nor a guard favours the baseline at p < 0.05 there |
| **Loses in a mode** | The primary or the secondary favours the baseline at p < 0.05 at the verdict mark; in flash, also at 250 renders |
| **Adopted for quality** (rule 14) | It wins in quality on Q24. Or, **the carry rule:** it wins in flash at 4,000 on the flash tier and does not lose in quality |
| **On in flash** (rules 14 and 15) | It does not lose in flash, a flash run uses no more renders than `base0`'s, and its CPU per render is within 5 % of `base0`'s |
| **Flash still works** (rule 15, GS2b) | At every merge into `create/`, the build with every switch at its flash setting does not lose to `base0` on the flash tier. `base0`'s records exist, so this costs nothing new |

- **Why a carry rule** (decision E6). Q24 detects a 31–35 point lift. A real 10-point gain would almost never "win there", and rule 14 read strictly would adopt nothing. A gain proved on 203 targets at 4,000 renders, and not undone by the next 100,000, is a quality gain: the quality run starts as the flash run.
- **About seventeen A/Bs at 5 % each** mean about one false adoption among changes that do nothing. The sealed read at T3 tests the sum of them, once, against `base0`.
- Everything else is printed and not gated: the other marks, family A, `rms-env`, `modspec`, `structure/1`, the strata.

### What every A/B prints

1. **The header:** builds, metric id, selection rule, mode settings, the sets' hash, seeds, the bank's and model's hashes, each arm's CPU per render.
2. **The checkpoint curve per arm:** at every mark of both modes, the passes with their Wilson interval and the medians of `sound/1` JND and of families A, B and C with their intervals. Per stratum below it: bass family, treatment, generator level, ds2 register, pairs group.
3. **The disagreement rates per arm,** three numbers, each with its interval:

   | Rate | Definition |
   | --- | --- |
   | **Pick** | The share of targets where the held-out pick returns an earlier checkpoint than the objective's latest best. The overshoot alarm; it needs no target patch |
   | **Step** | Over every target and every pair of neighbouring marks where the objective fell by more than the tie band: the share where the held-out rank got worse |
   | **Lapse** | The share of targets whose `sound/1` at the cap is 10 points or more below its best mark. Lane CRO's measure: 24 of 69 on the `P1N` runs before any fix |

4. **The paired table per mode and stratum:** passes, the discordant counts, both tests, the Hodges–Lehmann interval, B and C as percent closer.
5. **Quality against flash, inside one run** (GS2b, "quality is worth its minutes"): the share of targets whose returned candidate at `Q_t` is closer by `sound/1` than the same run's at 4,000 renders, the share that is farther, and the same by B and C. It costs no extra run. On Q48 the interval is about ±14 points.
6. **The verdict lines** of the rule above, and the gain table's row.

### The gain table

One row per adopted change. Lane EVB's kit prints the row; the lane that adopts the change appends it here. It is the record of which quality gains carried over to flash ([risk 20](phase-s2b.md#rules-for-every-lane)).

| # | Change, lane, build | Metric id | Quality at `Q_t`: Δ passes, Δ JND (95 % interval), targets | Flash at 250, 500, 4,000: Δ passes, Δ JND (interval), targets | B, C: percent closer (interval) | CPU ratio | On in flash? | Carried over? |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `base0` | `logmel-pool85-robust/1` | — | — | — | 1.00 | — | — |
| 1 | The S2a bank's neighbours (`CreateCfg::s2a_neighbours` 16, both modes), lane CRE, `b410de4`, against lane RCH's off arm (main `1ab58aa`; this build's off arm is bit-identical to it on the 23 `pairs`) | `logmel-pool85-robust-guard/1` | not measured | 250: −1 passes, 0.00 (0.00 to 0.00), 141; 500: +1, 0.00 (0.00 to 0.00), 141; 4,000: +1, 0.00 (−0.03 to 0.00), 141 | quality —; flash 4,000 `mfcc-dtw/1` 0.0 % (0.0–0.0), `sot/1` 0.0 % (0.0–0.0) | 0.95 on one machine (the 23 `pairs`, laptop); 1.46 across machines (not comparable) | yes | no |

"Carried over" is **yes** when the change is on in flash and wins there at 4,000; **partly** when it is on and its estimate favours it without winning; **no** when it is on and shows nothing; **off** when it loses in flash or costs more, and so lives behind the quality mode.

**Measured and not adopted.** The kit's rows for changes that won in neither mode, kept so their numbers are not lost. Each stays off in both modes, so none takes a number in the table above. The rows are the kit's, with the quality CPU ratio added and spread's flash ratio taken on one machine (the kit's pair ran on two).

| Change, lane, build | Metric id | Quality at `Q_t`: Δ passes, Δ JND (95 % interval), targets | Flash at 250, 500, 4,000: Δ passes, Δ JND (interval), targets | B, C: percent closer (interval) | CPU ratio, flash; quality | Why not adopted |
| --- | --- | --- | --- | --- | --- | --- |
| Interval axes (`CreateCfg::reach.intervals`), lane RCH, `18af859`, against every step off (main `1ab58aa`) | `logmel-pool85-robust-guard/1` | +1 passes, 0.00 (−0.32 to 0.24), 24 | 250: −1 passes, 0.00 (0.00 to 0.00), 141; 500: −2, 0.00 (0.00 to 0.00), 141; 4,000: +1, 0.00 (−0.02 to 0.01), 141 | quality `mfcc-dtw/1` 1.1 % (−0.3–20.3), `sot/1` 7.8 % (0.4–32.1); flash 4,000 `mfcc-dtw/1` 0.0 % (0.0–0.0), `sot/1` 0.0 % (0.0–0.0) | 0.92; 0.95 | Neither wins nor loses in either mode |
| The mixed-variable optimiser (`reach.mixed`), lane RCH, `18af859`, the same baseline | `logmel-pool85-robust-guard/1` | +1 passes, −0.11 (−0.35 to 0.02), 24 | 250: +0, 0.00 (0.00 to 0.00), 141; 500: +0, 0.00 (−0.02 to 0.00), 141; 4,000: −1, −0.02 (−0.07 to 0.01), 141 | quality `mfcc-dtw/1` 0.3 % (−0.5–10.7), `sot/1` 5.8 % (−0.1–11.6); flash 4,000 `mfcc-dtw/1` 0.0 % (−1.6–0.7), `sot/1` 0.0 % (−4.7–1.9) | 0.92; 0.97 | Neither wins nor loses; leans to the baseline in quality (Wilcoxon p 0.064) |
| First steps from the starts' spread (`reach.spread`), lane RCH, `18af859`, the same baseline | `logmel-pool85-robust-guard/1` | +2 passes, −0.01 (−0.06 to 0.04), 24 | 250: +0, 0.00 (0.00 to 0.00), 141; 500: +5, 0.00 (0.00 to 0.03), 141; 4,000: −1, 0.00 (−0.04 to 0.03), 141 | quality `mfcc-dtw/1` 0.0 % (−3.8–5.1), `sot/1` 0.0 % (−11.6–5.9); flash 4,000 `mfcc-dtw/1` 0.0 % (−1.2–1.2), `sot/1` 0.0 % (−4.6–2.4) | 0.93 (one machine, 53 units); 1.01 | Neither wins nor loses; ahead at 500 (Wilcoxon p 0.042), level at the verdict marks |

The readings and the decision are in [r3.md](r3.md#search-reach-on-the-axes-lane-rch-s2b-part-1).

## The gates on these sets

| Gate | Read on | Reading |
| --- | --- | --- |
| **F-obj** ([the row](phase-s2b.md#freezes)) | `pairs`, three seeds, lane TPL's `P1P` and `P1N` configurations | As the row says: mean `sound/1` does not fall from 500 to 4,000 renders, and S9's seeds 2 and 3 stay above 90 %. Beside it, not gating: the same on bass dev and Q48 at 15 minutes, so the fix is seen on targets it was not fitted to |
| GS2b: quality is worth its minutes | Q48 at 15 minutes | Item 5 above |
| GS2b: flash still works | The flash tier | The table's last row |
| GS2b: create does not get worse | GR3 dev and the dev sets at 250, 500, 4,000 and `Q_t`, against v0-b in the same build | "Does not lose" in both modes |
| GS2b: S2a sounds are reached | `pairs`' ten sketches, three seeds: the floor of 5 | A floor. **The claim is read on bass test,** inside the sealed read: passes with their interval, and in flash also without the S2a bank |
| **The sealed read** | The test half, at T3, the shipped build against `base0` | The decision rule in both modes, once |

**The seal.** The dev lists are frozen today. The test lists are written today too, and stay unread: no create run includes a test target before T3, the kit refuses a test run on a dirty tree, and every test run is appended to `runs.jsonl`. One amendment fills the ds2 half and any slot before that read ([the README](../content/s2b-eval/README.md#the-freeze)).

## The `ds2` data curve

**The question:** is a second `ds2` render night worth more than a recipe arm ([phase-s2b.md](phase-s2b.md#the-data))?

| | |
| --- | --- |
| Arms | Three T1 runs that differ only in how many distinct `ds2` samples the loader may draw: the first 250 k, 500 k and 1.0 M of `ds2` train in part order, so each set contains the one before |
| Held equal | The recipe (T1's winner, or the warm default), the steps (T1's 12,500), the `ds1` parts, and the `ds1` share of samples seen. So every arm takes the same number of `ds2` draws (1.6 M at a 50 % share), and only the repeats differ: 6.4, 3.2 and 1.6 passes over its `ds2` samples |
| Seeds | Two per arm, paired |
| Read | New-dev best-of-8 and the discrete metrics of the appended segments. Old-dev is the control: its data is the same in every arm |
| Cost | Six runs of about 11 minutes: 66 GPU-minutes |

With `τ` = `train compare`'s threshold ([ml/README.md](../ml/README.md#fast-loop-minutes-to-an-hour-not-hours-lane-ftl)), `Δ1 = L(250 k) − L(500 k)` and `Δ2 = L(500 k) − L(1.0 M)`:

| Result | Means |
| --- | --- |
| `Δ2 > τ` in both seeds and `Δ2 ≥ Δ1 / 2` | **Render a second night.** The last doubling still bought a gap that counts, and the curve has not bent |
| `Δ2 > τ` and `Δ2 < Δ1 / 2` | Bending. Confirm at T2 with 500 k against 1.0 M (two runs of 51 minutes) before spending a night |
| `Δ2 ≤ τ` | **No second night.** Data is not the limit at this size; spend the GPU on recipe arms |
| Old-dev differs by more than `τ` between arms | The arms may differ in more than `ds2`'s size. Check the loader's recorded share before reading the curve |

- **T1 is a screen here.** [ml/README.md](../ml/README.md#fast-loop-minutes-to-an-hour-not-hours-lane-ftl) sends data-size effects to T2, because a short run repeats samples less. A flat curve at T1 is therefore weak evidence, and the T2 pair settles a "bending" or a surprising "no".
- **New-dev loss gates nothing** ([phase-s2b.md](phase-s2b.md#the-data)). The curve decides a render night, never a ship.
- The verdict needs the seed SD, which is lane TRE's calibration.

## Listening (design only; nothing is run)

GR3's clause 2 stands as designed ([r3.md](r3.md#gr3-and-its-hygiene)). The report asks for two additions, because its panel is three listeners where papers have eighteen.

| Addition | Design |
| --- | --- |
| **Inter-rater agreement** | Give the two friends the same 30 references, which are among your 60, so 30 references have three listeners. Report Fleiss' κ over those 30 with a bootstrap interval over references, and the raw pairwise agreement beside it: κ falls when one answer dominates, which is what a clear preference looks like |
| **Test–retest** | Six trials come back with A and B swapped, for each listener. A listener below 5 of 6 is flagged; the catch trials still exclude |
| **Leave one listener out** | The gate's statistic is recomputed without each listener in turn. The verdict is the full panel's. If one omission flips it, the report says "fragile" |
| **Which clip was normalised how** | Each clip to −23 LUFS on its own, as GR3 does; the report states it, because the papers normalise a trial together |

**A bass sitting for S2b,** if you want one after T3: 20 references (10 wet bass-test targets, and 10 real one-shots if decision 21 fills the slot), three arms (`base0` flash, S2b flash, S2b quality), every pair against the reference: 60 trials, 6 catch, 6 repeats, about 25 minutes. One listener on 20 references needs 15 of 20 to prefer an arm.

## Hygiene, and who does what

| What | Who | When |
| --- | --- | --- |
| Read `content/s2b-eval/exclude-s2b.txt` with GR3's lists, or append it to `exclude-synth.txt`. The lists' hash moves once | DS2 | Before any `ds2` run |
| Reserve `s2/eval/dev` and `s2/eval/test`; refuse them for training, dev loss and banks; draw them only for the targets | DS2 | F3m |
| Put every target layout 2 can express into the near index; skip a sample within one step | DS2 | F3m |
| Assert the same entries on the S2a bank, and drop an entry whose render is near a target's | BNK | The bank's build |
| The near-duplicate screen of `ds1`'s surviving parts and of the v1 bank | DS2, BNK | Before the sealed read |
| Rebuild the v1 bank, and run `base0`, **before the lists move** | The coordinator | Before DS2's merge |

Three things to know:

- **The lists moving changes `ds1`'s re-renders.** `ds1`'s near index takes its generator references from the list's `code` lines. After the 100 new codes join, a re-rendered part skips any sample within one step of one, so a part from 108 upward may not reproduce its old bytes. That is the hygiene working. Lane TRE's reproduction check must use the lists as they were.
- **v0-b was trained before these targets existed.** Its exposure is bounded by the seed block and measured by the screen; it cannot be undone. A dev target with a near `ds1` sample is flagged, a test target is dropped.
- **GR3's own check fails on main today, and not because of this lane.** `python3 content/gr3/check.py` exits 1 with 33 failures at `df8673b`. Commit `e194910` (2026-10-26) regenerated every stored patch for the LFO's three new parameters, including the 11 frozen copies in `content/gr3/presets/`, and `hashes.txt` and the list's `file-sha256` lines still hold the old bytes. The sounds are the same. `gr3-run` refuses a preset target whose hash moved, so a GR3 test run on the preset half is blocked until the coordinator rules: restore the copies, or record a set version. `content/s2b-eval/` says in its README that such a tool must skip it.

## Decisions

**Yours.** Silence means the default.

| # | Decision | Default | Needed by |
| --- | --- | --- | --- |
| 21 | Licensed real bass one-shots for the slot `real-01` … `real-20`: files, and a line each on source and licence | Empty. The bass set is our own patches | Before the sealed read at T3 |
| E3 | Hand-made presets of other synths as audio: 40 notes of NSynth's test split (CC BY 4.0), which means a download and an attribution | Empty | Before the sealed read |
| E9 | How often the test half is read | Once, at T3. A repeated T3 is a second read and is logged | T3 |
| E13 | About 165 machine-hours of CPU across S2b for evaluation, part of it at night on the 2080 Ti machine when it is idle | Yes, with the three levers at the coordinator's hand | Before the first A/B |
| E14 | The bass sitting after T3, about 25 minutes | Not run | After T3 |

**Lane EVD's, for the coordinator to overrule.** Each is in force until then.

| # | Decision | Default taken | Why |
| --- | --- | --- | --- |
| E1 | Tuning on the ten sketches | Still allowed; they are a tuning set, and their coverage count is a floor | They were never held out |
| E2 | Sizes | 200 synthetic targets (120 dev, 80 test), 60 bass renders (30, 30), three splits | The power table |
| E4 | Two-note phrases | Left out of the new sets | Create plays one note; half of level 5 would be dead weight |
| E5 | The measure that stays out of both the objective and the pick | `sound/1` wherever a target patch exists. On a clip without one, `mfcc-dtw/1`, so SEL's pick leaves it out unless SEL shows on `pairs` that the pick is worse without it; then `rms-env/1` is the reserve | Rule 12 |
| E6 | What "wins there" means on a 24-target core | The carry rule | Otherwise rule 14 adopts nothing small |
| E7 | The quality reading | 10 minutes for an A/B, 15 for a gate; a cap of 128,000 renders | Both are your range; the long run contains the short one |
| E8 | Seeds | One in an A/B; three on `pairs` and two on `bass` at a gate | More targets beat more seeds |
| E10 | A test target with a near `ds1` sample or bank entry | Dropped, not replaced | No second draw after anything was seen |
| E11 | "No more time than today's" (rule 15) | CPU per render within 5 % of `base0`'s | The clock's own noise |
| E12 | The generator half's seeds | Inside GR3's block, in two parts GR3 does not use | No list had to change for `ds1` and the v1 bank to have held them out |

## For the other lanes

| Lane | What it needs from this page |
| --- | --- |
| **HOM** | The ids of [The measures](#the-measures): `mfcc-dtw/1`, `sot/1`, `rms-env/1`, `modspec/1`. Rename them if you must, and say so; the report prints whatever id the measure carries. EVB calls each on two whole-performance renders at 48 kHz. Say for each whether it loudness-matches first. The rank aggregate should take its member list as an argument (decision E5) |
| **SEL** | Quality's marks and the 128,000 cap. The budget of a quality run in evaluation is `Q_t`, a table, not a clock. Judge your own pieces by `sound/1`, since B and C become the pick's measures. Try the pick with and without `mfcc-dtw/1` on one archive. Put the tie band's width in the record: the Step rate uses it |
| **EVB** | Everything from [The modes](#the-modes-and-their-marks) to [The gates](#the-gates-on-these-sets). `sets.toml`'s targets are GR3's two kinds (a code, or a file with a performance), so no new target kind is needed. Runs must resume target by target. Write `quality-budgets.toml` from `base0`'s flash run, `select_ds2.py` beside `select_gen.py`, and the "as built" section below |
| **DS2, BNK** | [Hygiene](#hygiene-and-who-does-what), and the README's five points. BNK's retrieval probe may use the ds2 dev stream, never the test stream |
| **DPL** | Measure on bass dev and the interim Q24 at the 10-minute budget, with `base0`'s finalists. The test half is not yours |
| **RCH** | A step that acts only past 4,000 renders takes Q48. The free-set size goes in the header |
| **TRN** | [The data curve](#the-ds2-data-curve). T2 and T3 read create on the flash tier; T3 adds the gate tiers and the sealed read |
| **DOCS-S2b** | This page and `content/s2b-eval/` are not in [README.md](README.md)'s index yet |

## Open

- The ds2 half, the budget table, the near-duplicate screen and the two slots ([the README's table](../content/s2b-eval/README.md#what-is-not-filled-yet)).
- The render rate of create on the 2080 Ti machine. The kit prints it with the first run there; the machine-hours above are the laptop's.
- Whether `modspec/1` earns a place in a verdict. It needs wobble, growl and riddim targets that it separates and `sound/1` does not; the bass set has them.
- The bass set by ear. Nobody has listened to it.

## As built (lane EVB, 2026-12-05)

The kit is GR3's (`tools/datagen/src/gr3/`, `xtask/src/gr3/`): `xtask/src/gr3/s2b.rs` turns this page's tiers into runs, `xtask/src/gr3/eval.rs` is the report, and the tool measures the families at every checkpoint. GR3's own sets, hashes, decision rule and report are unchanged ([gr3.md](gr3.md#as-built-for-s2b-lane-evb-2026-12-05)).

### Commands

```sh
# A tier of one arm: render runs, one per set and seed, into --out-dir (default $CARGO_TARGET_DIR/gr3/s2b/NAME)
cargo xtask gr3-run --s2b flash --name NAME [--seeds ab|gate] [--model enth-model-propose-v0-b.bin] [--bank PATH|none] \
    [--objective ID] [--templates ...] [--sets bass,synth-gen] [--ids ...] [--workers 8] [--tool FROZEN_BINARY]
cargo xtask gr3-run --s2b q24 --name NAME [--reading ab|gate] ...     # each target's Q_t and grid from quality-budgets.toml
cargo xtask gr3-run --resume OUT_DIR                                   # finish a batch target by target, on its own build
cargo xtask gr3-run --s2b test --name NAME --sealed-read ...           # T3 only: clean tree, appends to runs.jsonl

# The budget table, once per set version, from the baseline's seed-1 flash records
cargo xtask gr3-run --s2b-budgets --from BASELINE_RUNS_DIR [--source TEXT]

# The families of a run recorded without them (lane BAS's base0), from its patches sidecar
enth-datagen gr3 rescore --job JOB.json --runs RUNS.jsonl --patches RUNS.patches.jsonl [--out FAMILIES.jsonl] [--workers N]

# The report: one arm, or an A/B (B is the change)
cargo xtask gr3-report --s2b --a base0=DIR[,FAMILIES.jsonl] [--b NAME=DIR] [--reading ab|gate] [--tie-band 0] \
    [--pick sot/1,rms-env/1,modspec/1] [--json]
```

### The tiers as built

| Tier | Runs | Seeds | Budget and marks |
| --- | --- | --- | --- |
| `flash` | `pairs` 23, GR3 dev 30, `bass` dev 30, `synth-gen` dev 60; `synth-ds2` dev once the amendment fills it | `[seeds]`: `ab` 143 runs, `gate` 219 | 4,000; 250, 500, 1,000, 2,000, 4,000 |
| `look` | `pairs`, `bass` dev, `look_interim`'s 40 generator ids (`look` once the ds2 half exists): 93 | as `flash` | as `flash` |
| `q24`, `q48` | `q24_interim`, `q48_interim` until the ds2 half exists | 1 | each target's `Q_t` at the reading (`ab`, 10 minutes, the default; `gate`, 15); flash's marks, 8,000 to 128,000 below it, and both `Q_t`, so a gate run also holds the A/B reading |
| `test`, `tq24` | the test half in flash; the test core at the gate reading | `gate`; 1 | as `flash`; as `q24` |

- **Every run is in render mode,** so a batch can be split over machines and resumed: `--resume` skips each target the run already recorded (a `run_resume` line marks the seam) and refuses another build.
- **Both arms run create's product configuration:** the default objective is `logmel-pool85-robust-guard/1` (what `enth create` minimises since lane CRO), create's templates and settings, the bank, and with `--model` arm B (create plus the model's proposals, written before the run: in render mode they do not depend on time, so a sealed read may use them too, unlike GR3's clause 1). Each run line names the objective, the selection rule, the sets' and the budgets' hashes and the model's.
- **GR3 dev's ten presets** read their frozen bytes from git ([gr3.md](gr3.md#as-built-for-s2b-lane-evb-2026-12-05)); the pairs that are also GR3 dev targets (`wobble-machine` a and b) run in both sets and count once in the pooled rows.
- **The sealed read** needs `--sealed-read` and a clean tree, appends to `content/s2b-eval/runs.jsonl`, and is refused while the ds2 half is pending: the test core names `sd-t-*` ids, and a test run never includes an unfilled item.

### What a checkpoint records

`sound/1` as before, and its **families**: `logmel-jnd` (A, the objective's kin), `pitch-jnd` and `odd-jnd` (the rest of `sound/1`'s JND; the three add up to it), `mfcc-dtw/1` (B), `sot/1` and `rms-env/1` (C), `modspec/1` (experimental), all on the two renders `sound/1` hears: the target, and the candidate after the register shift with its modules paired onto the target's ids and the target's nuisance values, both loudness-matched by lane HOM's `prepare`. `mfcc-mse` keeps October's render.

### The budget table

`content/s2b-eval/quality-budgets.toml` was written once from lane BAS's `base0` (seed-1 flash runs, kit build `fb2ce13`). **`c_t` was measured on the desktop** (Ryzen 5 5600X, 6 workers), where BAS ran `base0`, not on the laptop the design's cost tables assumed: its median is 10.8 ms (the design's dev mean was 37 ms), so 116 of 143 targets reach the 128,000-render cap at the 10-minute reading and 139 at the 15-minute one. A quality run therefore costs `128,000 × c_t` for most targets, about 23 CPU-minutes at the median on that machine. Every budget equals the one BAS's own script computed. `hashes.txt` does not pin the table (its list is EVD's); each run line records its SHA-256.

### The report

| Part | As built |
| --- | --- |
| Arm | Every record in the files given (a directory's `*.jsonl`, sidecars left out; `FILE#NAME` keeps one arm's runs of a shared file), with any rescored `families` lines merged in by run, target, mark and patch hash. A record capped at 4,000 is flash, a longer one quality; flash prefers the flash record and a quality record holds flash's marks |
| Unit | A target; its seeds averaged (JND and raw distances), passing when more than half pass. A paired reading uses only the seeds both arms ran |
| Checkpoint curve | Every mark of each mode, and `Q_t` at the reading: passes with Wilson's interval; medians of `sound/1` JND, A, B, C (`sot/1` and `rms-env/1`) with a 10,000-resample percentile bootstrap over targets (fixed seed; a bass base's wet and dry resampled together); medians of `modspec/1`, `mfcc-mse`, `structure/1`. Then every set and stratum (bass family, treatment, generator level, ds2 register, pairs group) at 250 and 4,000 and at `Q_t` |
| Pick rate | Before lane SEL, the kit emulates the held-out pick over its own checkpoints (they are the archive's marks): rank-sum (`rank-sum/1`, lane HOM's rule, ties to the earlier mark) over `--pick` (default `sot/1`, `rms-env/1`, `modspec/1`; `mfcc-dtw/1` is the reserve, decision E5) against the target's render; a run counts when the pick is another patch than the objective's latest best. The report also prints the passes and median JND read by that pick |
| Step rate | Neighbouring marks where the objective fell by more than `--tie-band` (0 until SEL's record carries its band), and the pick's members rank the later checkpoint worse |
| Lapse rate | `sound/1` at the verdict mark 10 points or more below the run's best mark |
| Rates | Counted over runs (a target and a seed), as lane CRO counted its lapses, with Wilson's interval |
| Paired table | Per mode at every mark and per stratum at the verdict mark: passes, discordant counts, McNemar both ways, Wilcoxon and Hodges–Lehmann on `JND_A − JND_B`, and for B and C the median `ln(d_B / d_A)` as percent closer with its bootstrap interval, the Wilcoxon p and the share closer (a zero distance reads as the limit) |
| Verdicts | The rule of [The decision rule](#the-decision-rule-fixed-in-advance): wins, loses (flash also at 250), adopted for quality (the carry rule included), on in flash (no more renders; CPU per render within 5 % when both arms ran on the same machines, otherwise "not compared"), and the gain table's row. When the CPU ratio leaves 0.95–1.05 on the same machines, the verdict mark is read again at equal CPU |
| Quality against flash | Per unit, the candidate at `Q_t` against the same run's at 4,000, by `sound/1`, B and C, with Wilson's intervals |

### Decisions taken building it

| # | Decision | Why |
| --- | --- | --- |
| B1 | Records stay `enth.gr3-run/1`, with additive fields and two new record kinds | Every reader is lenient (a test pins that), and lane CRO added `objective` the same way; GR3's file keeps one schema |
| B2 | The pick is emulated over the kit's checkpoints until SEL lands | The pick rate needs a pick, and the checkpoints are the archive's marks. SEL's record will carry its own; the report then prints both |
| B3 | Rates over runs, not units | A pick or a lapse happens in a run; CRO's "24 of 69" counted runs |
| B4 | `c_t` from the desktop | `base0` ran there (the laptop was loaded by four lanes); the table names the machine. The 10- and 15-minute readings are therefore the desktop's minutes |
| B5 | The S2b default objective is the product's guard | "Both arms run create's product configuration"; a run that wants another names it, and every line records it |
| B6 | A sealed read may use a model's proposals file | In render mode a proposal does not depend on time, so it is the same as proposing inside a clock; GR3's clause 1 keeps its refusal |
| B7 | `select_ds2.py` is not written | Lane DS2's `ds2 show` does not exist yet, so its output format is unknown; the driver comes with the amendment |
| B8 | **Every arm is read with one scorer:** a rescore writes the score its build gives each checkpoint, and the report uses it in place of the recorded one (which it keeps) | `sound/1` depends on the mask rules: its JND scale (the jitter set), the nuisance parameters and the module pairing all read `observable()`. Lane MSK's rules for the S2a kinds (F1b) moved it on targets with S2a modules between `base0`'s build and main; see below |

### `sound/1` moved on S2a targets between `base0` and main

Rescoring `base0`'s own patches with today's build (patch hashes equal) gave another `sound/1` on 23 of the 30 bass dev targets and 15–16 of the 23 pairs per seed, by up to 10 points (`bass-metal-ratio-clang-wet` 91.8 → 83.5 % at 250 renders, `bass-neuro-notch-phaser-dry` 73.8 → 80.2 %). The only scorer-side change between `fb2ce13` and `1d2c4b9` is `crates/enth-challenge/src/random/mask.rs` (lane MSK): `sound/1`'s jitter set, its nuisance list and the round's pairing read the mask, and the mask now has rules for `wt`, `dist`, `comb`, `formant`, `ott`, `chorus` and `mseg`. Generator-v1 targets have none of those modules. So **a target's `sound/1` is the build's, not the target's,** on S2a sounds: an A/B compares arms only through one scorer, and `base0`'s records are read through the rescore. GS2b's "nothing moved: `sound/1` unchanged" holds for generator v1 and not for the S2a targets.

### The dev run

Two arms, read on 2026-12-05 by `gr3-report --s2b --a base0=… --b evb-dev-guard=…` (the report, its JSON and the run records are in lane EVB's scratch folder, `~/code/enth-scratch/s2/evb/dev/`):

- **`base0`:** lane BAS's records (build `fb2ce13`, `logmel-pool85-robust/1`, arm B with v0-b, the desktop), read through `gr3 rescore` at this branch: the flash tier with the gate's seeds (219 runs) and the first five Q48 jobs at the 15-minute budget (20 targets; BAS's quality tier was still running). The rescore merged families into 1,311 checkpoints and replaced `sound/1` on 534 of them (the mask finding above; generator and GR3 dev targets did not move).
- **`evb-dev-guard`:** create's product configuration at this branch (main `1d2c4b9` plus the kit: the guard objective, v0-b, the v1 bank, create's templates), on the laptop: the flash tier with one seed (143 runs) and two Q24 targets at their 10-minute `Q_t` (128,000 renders). **It differs from `base0` in two changes,** lane CRO's guard and lane MSK's masks (which also shrink create's free sets), so it is a run of the kit, not an A/B of one change.

| | `base0` flash | `evb-dev-guard` flash | `base0` quality (20) |
| --- | --- | --- | --- |
| Passes at 250 | 57 of 141 (40.4 %, 32.7–48.7) | 59 of 141 (41.8 %, 34.0–50.1) | 5 of 20 |
| Passes at 4,000 | 67 of 141 (47.5 %, 39.5–55.7) | 78 of 141 (55.3 %, 47.1–63.3) | 7 of 20 |
| Passes at `Q_t` (10 / 15 minutes) | | | 5 / 6 of 20 |
| Median `sound/1` JND at 4,000 (95 % CI) | 1.15 (0.87–1.47) | 0.86 (0.64–1.17) | 1.47 (0.78–2.02); at `Q_t` 2.12 |
| Median A / B / C (`sot/1`) at 4,000 | 0.47 / 2.79 / 0.253 | 0.54 / 2.86 / 0.231 | 0.38 / 3.66 / 0.424 |
| Lapse rate (runs) | 45 of 219 (20.5 %) | 12 of 143 (8.4 %) | 10 of 20 (50 %) at `Q_t` |
| Pick rate (emulated pick ≠ objective's best) | 140 of 219 (64 %) | 91 of 143 (64 %) | 16 of 20 (80 %) |
| Read by the emulated pick at the verdict mark | 96 of 219 pass, median 1.21 JND (objective's best: 102, 1.22) | 70 of 143, 1.01 (78, 0.88) | 6 of 20, 1.44 (5, 2.12) |

- **Paired, flash at 4,000 (141 units, seed 1 shared):** passes 71 against 78 (7 and 14 discordant, McNemar p 0.095); Wilcoxon on JND p = 0.0001, Hodges–Lehmann 0.10 JND (0.02–0.26) in `evb-dev-guard`'s favour; on the bass set 1.37 JND (0.10–10.76), p = 0.003. B (`mfcc-dtw/1`) and C (`sot/1`): closer on 48 and 53 of 141, farther on 67 and 62 (Wilcoxon p toward the baseline 0.089 and 0.41), so no guard fires at 5 %, though B leans against the change. **Verdict in flash: wins.** In quality the two shared targets decide nothing (one passes in each arm).
- **Quality is not yet worth its minutes for `base0`:** from 4,000 renders to `Q_t` its passes fall from 7 to 5 of 20 and its median JND rises from 1.47 to 2.12; half its quality runs lapse. That is the overshoot F-obj is for, and lane SEL's archive is the remedy the emulated pick hints at (6 passes, median 1.44 JND).
- **CPU per render is not compared:** `base0` ran on the desktop and this arm on the laptop (the report says so instead of a ratio).
- **A full report of both arms takes about a minute** (xtask's debug build: the bootstrap is most of it).

### What the other lanes need

- **SEL:** put the archive's held-out pick, its member list and the tie band in the record; the report then reads them instead of its emulation, and prints where the two agree.
- **RCH, CRE:** an A/B is two `gr3-run --s2b` batches (yours, and `base0`'s records), read with `gr3-report --s2b --a base0=... --b NAME=...`. A step that acts only past 4,000 renders reads Q48. Append the printed gain-table row above when you adopt a change.
- **BAS, the coordinator:** `base0`'s quality records need the same `enth-datagen gr3 rescore` as its flash tier once they are complete (the patches sidecars are on the desktop). Any later change to the mask rules or to `sound/1` means rescoring every baseline the A/Bs read.

## As amended (lane EVS, 2026-12-05)

Amendment 1 filled the ds2 half ([the README's record](../content/s2b-eval/README.md#amendments)). Nothing was run through create, scored or listened to.

| What | Before | Now |
| --- | --- | --- |
| `synth-ds2` | pending | 60 dev targets (`sd-d-001` … `sd-d-060`) and 40 test targets (`sd-t-001` … `sd-t-040`), each a patch file under `content/s2b-eval/ds2/` with its performance |
| The flash tier, `ab` seeds | 143 runs | **203 runs** (pairs 23, GR3 dev 30, bass dev 30, `synth-gen` dev 60, `synth-ds2` dev 60) |
| The flash tier, `gate` seeds | 219 | 279 |
| The quick look | `look_interim`: 40 generator ids | `look`: 20 generator ids and 20 ds2 ids; still 93 runs |
| Q24, Q48 | `q24_interim`, `q48_interim` | `q24` (6 bass, 8 ds2, 6 generator, 4 pairs) and `q48` (12, 16, 12, 8) |
| The sealed read | refused: an unfilled item | plannable: 140 runs in flash (bass 30 × 2 seeds, `synth-gen` 40, `synth-ds2` 40). It still needs `--sealed-read` and a clean tree, and nothing has read it |
| `sets.toml` | SHA-256 `e76a35db…` | `3698b9b49a890a1725450d92d81b5dbfa3f07812e3bdaa66731f6040866728b9` |

The lists `q24`, `q48`, `tq24` and `look` already named their `sd-*` ids (the rank rule needs only the ids), so the amendment edited none of them; the kit switches lists when `[ds2] status` is no longer `pending`. The interim lists stay in the file as the record of what the first runs used.

### The tool and the rule as run

`content/s2b-eval/select_ds2.py` (commit `c23e517`; the amendment is commit `6608479`) applies `[ds2] selection` to the candidates of `s2/eval/dev` and then `s2/eval/test` in index order:

| Rule | How it is read | Dev: skipped | Test: skipped |
| --- | --- | --- | --- |
| 1. `ds2` skips the sample | `skip` of `enth-datagen ds2 show --json` (any code; `near_target` is the test against every other target of the file) | 8 (`rekey` 7, `quiet` 1) | 3 (`rekey` 2, `quiet` 1) |
| 2. Two notes | `notes` | 9 | 6 |
| 3. No S2a kind on and audible | `kinds_audible`: on in the canonical patch and not flagged inaudible. `mseg1` has no audibility flag: it counts when a route leaves it | 29 | 18 |
| 4. Its register class is full | The note's key: 24–48 is bass | 18 | 20 |
| 5. Within one step of an accepted target, in either split | `enth-datagen ds2 near` (new: the near test itself over the candidates' labels) | 0 | 0 |
| Accepted | | 60, up to index 123 | 40, up to index 86 |

- **What a target is:** the sample's canonical patch as `ds2 show` prints it, under a name of its own (`S2b eval ds2 <id>`), and its one note as the performance: the drawn key, velocity (30–127), hold and length (3.0–4.0 s). Five targets hold their note past the end of the clip, as `ds2` drew them.
- **The strata as drawn:** dev 35 `v2`, 20 `uniform`, 5 `preset` (anchors `fm_bass` 2, `reese` 2, `growl` 1); test 27, 10, 3 (`wobble`, `fm_bass`, `reese`). Kinds heard, dev: `dist1` 27, `wt1` 27, `mseg1` 23, `formant1` 20, `ott1` 14, `chorus1` 8, `comb1` 4; test: `dist1` 23, `ott1` 18, `mseg1` 15, `wt1` 12, `chorus1` 7, `comb1` 5, `formant1` 5. Each entry holds its source, its kinds, its stream index and its sample seed. Loudness runs from −59.3 to −7.8 LUFS: `ds2`'s own quiet threshold is the only loudness filter.
- **It reproduces.** `select_ds2.py --check` (or `check.py --datagen`) selects again and compares the entries and the 100 files byte for byte; the result does not depend on the batch size (96 and 37 candidates a call gave the same output). It judges the draws against `sets.toml` without its `synth-ds2` tail: with the targets in the file, each is its own near duplicate.
- **The files round-trip.** With the amended file, `ds2 show` skips 89 of the 100 chosen indices as `near_target` of their own id at 0.00 steps. The other 11 carry a told-key cue: their sample's label is written against the told key, while a reference is always labelled against the key it plays, so the two labels differ by the cue's interval. That is how every reference of the near test is labelled (the pairs and the bass set too), not a property of these files.

### What the amendment did not move

- **GR3:** `python3 content/gr3/check.py` exits 0 and nothing under `content/gr3/` changed.
- **The exclusion lists:** `exclude-s2b.txt` keeps its bytes (the README's point 5), so the hash of the four lists, which every `ds2` run's key holds, is what the render night used. `check.py` now asserts that the ds2 targets add no line to it; its older draft required their stems and file hashes there, against that point. The targets are held out by the stream entry, the path entry and the near test.
- **The seal:** no dev tier plans a test target (a test pins it for `flash`, `look`, `q24` and `q48`), the test tiers are refused without `--sealed-read`, and a sealed read is refused on a dirty tree. The 40 test files were written and never rendered through create.

### Open after the amendment

1. **The budgets of the ds2 core targets.** `quality-budgets.toml` has no row for the 16 `sd-d-*` ids of Q48 (8 of them in Q24), so `gr3-run --s2b q24` and `q48` are refused by name until a baseline's seed-1 flash run of `synth-ds2` dev exists and `--s2b-budgets` is run again over all of the baseline's records. `--ids` with the other core ids still runs. The same baseline run is what any A/B on the 203 needs as its `base0` arm for the 60 new targets.
2. **The near-duplicate screen of the training data.** The render night's `ds2` parts were made before these targets were in the file, so the near test did not hold them out of training. `enth-datagen exclude check` on each `ds2` part and `exclude screen` on each `ds1` part, with the amended folder, lists the hits; a dev target with a hit gets a `near` field and a test target `status = "dropped"` (decision E10). The eight `preset` draws are the likely hits: an anchor moved in a few entries has near twins in a million samples ([r3.md](r3.md), "Train against dev"). The kit does not yet skip a dropped target; that comes with the screen's result.
3. **The S2a bank's header pins `sets.toml`.** It was rebuilt for this amendment: SHA-256 `52982ecf0e5300a33ec5ee86f3c9a29c2bdd41e8040596cf1ae181e90737e53f`, the same 20,000 entries as before byte for byte, `bank check` exit 0 ([r3.md](r3.md), "The S2a bank", the row "Rebuilt for the ds2 half"). Any later change to the file (the screen's result, a filled slot) means another rebuild: about 100 minutes on three laptop threads.
