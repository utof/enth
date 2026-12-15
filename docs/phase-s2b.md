# Phase S2b — the data freeze for the next model (draft)

> **Draft for the owner. Written by lane S2B on 2026-11-30 and revised the same day by lane S2B-REV with the six-lane research report and your rulings of that day. Not yet agreed.** Two documents stand behind it, and their numbers win where this page rounds them: the S2b research note, [`_local/research/2026-11-30-00-s2b-research-note.md`](../_local/research/2026-11-30-00-s2b-research-note.md), and the report on the next model, [`_local/research/2026-11-30-01-sound-to-patch-next-model.md`](../_local/research/2026-11-30-01-sound-to-patch-next-model.md). Work may proceed on the defaults in [Your part](#your-part) until you steer.

**Goal: a model that proposes S2a sounds, trained on data frozen once, inside a create loop that can show what the model is worth.** S2a's eleven modules shipped on 2026-11-29 ([s2a-gates.md](s2a-gates.md)), and the shipped model, propose v0-b, knows only the P1 modules. S2b freezes what the next model learns from: **template 1**, the **`ds2` sampler** with its draw table ("generator 2"), the **mask and label rules** for the new modules, and **layout 2**, which is layout 1's 102 entries followed by about 185 appended ones. The old `ds1` samples are padded instead of re-rendered, new structure is rendered in one night, and v0-b warm-starts the wider head. Then the tiered loop runs: T1 proxies, a T2 confirmation, a T3 ship ([ml/README.md](../ml/README.md#fast-loop-minutes-to-an-hour-not-hours-lane-ftl)).

The revision adds the loop around the model, because the report found that the model is not what holds create back today. **The create objective and the scorer that judges it are two different measures,** so search past about 500 renders destroys good starts. **Structure is never searched,** and the k-NN bank that supplies it holds no S2a structure. **The model's eight hypotheses agree on discrete choices.** So the objective is fixed first, a bank drawn from `ds2` and a structure-first decode come with the model, and the search learns to change discrete things.

**Quality comes first, speed later** ([your ruling](#decided-on-2026-11-30)). Create gets two modes: **flash**, today's budget of under 5 minutes, and **quality**, up to 10–15 minutes. Lanes are ordered so that quality gains land first, every change is measured in both modes, and flash keeps working. The gate GS2b is [below](#the-gs2b-checks).

Size: **about 42–73 agent-hours** and **about 16–20 GPU-hours** over several idle windows, plus one render night (this plan's estimates). The path to a shipped model is still the spine: PRI + MSK → LAY → DS2 → the F3m judge → the render night → T1 → T2 → T3, about 10.5–17 agent-hours. The objective fix, the evaluation and the bank run beside it and must land before T2 reads create. Only CRE and INT-S2b are heavy builds.

**Status (2026-12-05, evening): most lanes are merged; the search's reach and the training tiers are running.** Every commit below is a merge on `main` of 2026-12-05.

- **The loop's ground.** `c6cfba1` the T1 calibration: seed SD 0.0012, and T1 reproduces the full runs' ordering ([ml/README.md](../ml/README.md#running-it-on-the-training-machines)). `4792f6a` FUP: GR3's freeze restored. `a6e719a` MIX: the mixed-variable optimiser (`crates/enth-solver/src/mixed.rs`), standing alone. `cb437ea` LAY: layout 2, width 346 (F2b; [r3.md](r3.md#layout-2-lane-lay-s2b)). `1d2c4b9` HOM: the held-out measures ([dsp/analysis.md](dsp/analysis.md#held-out-measures-lane-hom-2026-12-05)). `79092f3` the fix for MSK's nightly. `0847e95` MHP's T1 results: interval classes win; bins and the field-averaged loss lose ([s2b-heads.md](s2b-heads.md#t1-results-2026-12-05)).
- **The objective and the judge.** `7207f44` SEL: the archive, the held-out pick, the tie band, and flash and quality as `CreateCfg` settings, with quality capped at 128,000 renders ([r3.md](r3.md#selection-the-archive-the-tie-band-and-the-two-modes-lane-sel)). `13464a4` EVB: the GR3 kit's S2b evaluation ([s2b-eval.md](s2b-eval.md#as-built-lane-evb-2026-12-05)). `1ab58aa` HEU: the heuristic fix; F-obj holds in P1N, and S9 in P1P still fails ([r3.md](r3.md#the-heuristic-tunes-what-is-heard-lane-heu)). `e3d3b0d` DS2 + F3J: the `ds2` sampler and the F3m judge's fixes; F3m is signed off and layout 2 is pinned `fd05885e…` ([r3.md](r3.md#the-ds2-sampler-lane-ds2-s2b)). `6aef955` BAS: the `base0` baseline's scripts (`scripts/s2b-base0/`).
- **The model's path.** `330e413` MLW step 2: layout-2 training; the warm start reproduces v0-b's first 102 outputs bit for bit ([ml/README.md](../ml/README.md#mlw-step-2-training-on-layout-2-s2b)). `0c8c97e` JNT: the joint decode, built and off in both modes (two arms lose in flash, one is level; [r3.md](r3.md#the-joint-decode-lane-jnt-s2b)). `5d63d5b` BNK: `ENTHBANK` format 2, 20,000 entries, 2 per signature; on the probe a median of 2.47 JND and 24 passes, against the v1 bank's 3.26 and 17 and the templates' 4.91 and 2 ([r3.md](r3.md#the-s2a-bank-lane-bnk-s2b)). `7ee1f4d` CRE: create reads layout 2; the S2a bank's neighbours are on in both modes (level in flash on 143 targets); flash and quality are in the plugin and the CLI ([r3.md](r3.md#create-reads-layout-2-lane-cre-s2b), [plugin.md](plugin.md#the-two-modes-and-the-s2a-bank-lane-cre-s2b)). `1675c84` RND: the render night; `ds2` dev 9,242 samples and 17 train parts with 1,016,912 kept, `ds1` parts 108–117 with 609,956 kept, all verified ([ml/README.md](../ml/README.md#rnd-the-s2b-render-night-2026-12-05)). `d4c93d0` UIP: four Create-view fixes from a live check ([editor.md](editor.md#the-create-view-lane-pui)).
- **Running:** TRN (T0 is trained and create reads it; the T1 pairs wait for an idle GPU); EVS (the `ds2` half of EVD's sets); UIL (cards clipped beside a right-hand column).
- **Measured and closed (2026-12-15):** RCH part 1. None of intervals, mixed or spread wins in flash or in quality, so all three switches stay off and `create` is unchanged (`docs/r3.md`, "Search reach on the axes"; `docs/s2b-eval.md`, "Measured and not adopted").
- **Next:** RCH part 2, TRN's T2 and T3, INT-S2b.
- **Open and yours:** CRO's odd-share term, which decides F-obj's S9 ([r3.md](r3.md#the-pitch-guard-lane-cro)); decision 21's real one-shots ([Your part](#your-part)).

The [lane tables](#lanes) carry each row's state. FUP, HEU, BAS, UIP, EVS and UIL are follow-up lanes with no row.

**Earlier status (2026-11-30): a draft.** S2a is merged and the engine is 0.4.0. Running now: CRO (the objective's guard), TRE (the training environment), PRI and MSK (toward F1b). No engine change is on this plan's path.

New in S2b: `enth-challenge` gains a second draw table and template and mask rules for S2a's kinds; `enth-solver` gains layout 2 beside layout 1, a guarded objective under a new metric id, a checkpoint archive, a second bank format, a joint decode and a mixed-variable search; `enth-analysis` gains held-out measures; `tools/datagen` gains `ds2`; `ml/` learns to read a layout from its data and to warm-start, and holds two experiments that never ship as Python (the head prototype and the differentiable polish). No new crate, so no layer change. **Nothing that exists changes:** the generator-v1 golden, `layout-v1.txt`, every fixture, `sound/1`, `structure/1` and v0-b's loading stay as they are. Create's own goldens move on purpose, and each move is listed.

## Decided on 2026-11-30

Your words, as the coordinator passed them on. Each changes the plan below, and each leaves a decision in [Your part](#your-part).

1. **"Yes lets do that":** S2b and retraining are the top priority.
2. **Quality first.** "Our priority is making patches sound like sounds even if its relatively slow… we could do a flash version and a slow one that takes up to 10-15 minutes. but later we will 100% need to go under 5." So create has two modes, quality gains are ordered first, and flash must later come well under 5 minutes.
3. **A GPU may be used** ("im fine with running things on the gpu"). That brings five rows of the report's out-of-reach table into reach for the quality mode ([the table](#what-a-gpu-and-a-15-minute-budget-bring-into-reach)), at a cost to determinism that decision 24 settles.
4. **A differentiable-polish experiment** is a lane (DPL): a partial differentiable twin of the smooth parts only, shipped only if it beats CMA-ES polishing.

**The two modes**

| | Flash | Quality |
| --- | --- | --- |
| Time | Today's budget: a result in under 5 minutes, the first candidate within 15 s. Later well under 5 | Up to 10–15 minutes |
| Renders | A 4,000-render cap by default; the 5-minute limit allows about 56,000 | About 110,000–170,000 at 186 renders a second; fewer on S2a patches, which render 1.2–1.7 times dearer |
| Hardware | CPU only | CPU; a GPU step where one is present and you allow it |
| Determinism | Bit-identical for any worker count, as today | The same on CPU. With a GPU step, the path may vary and the record replays it (rule 16) |
| What it is | Today's create | Flash continued. A capped run is an exact prefix of a longer one ([r3.md](r3.md#k-branches-and-successive-halving)), so the first minutes of a quality run are a flash run, and the rest is spent on what only a long budget can pay for: other structures, more interval branches, a polish |

**What quality first changes.** The report's own record says a model buys speed, not the endpoint: with v0-b, 16 of 30 dev targets pass at 250 renders against search alone's 8, and every arm is level at 4,000. So the lanes that move the endpoint (the objective, the bank, search reach, the polish) are the quality lanes, and they go first whenever lanes compete for a slot. The model is mostly a flash gain, plus the only learned source of S2a structure. The data freeze still starts now, because it is cheap, perishable and waits on a GPU, not on those lanes.

## What the research changed

Lanes should read these before the tables. The note and the report have the evidence.

**The layout**

- **One template cannot hold all eleven kinds.** The caps are 4 generators, 4 voice effects, 4 effects and 8 modulators, and template 0 uses 3, 1, 2 and 4 of them. Layout 2 covers **seven kinds**: `wt`, `dist`, `comb`, `formant`, `ott`, `chorus` and `mseg`. `ladder`, `phaser`, `eq` and `delay` wait for layout 3.
- **Layout 2 is 346 wide as built** (102 + 180 + 64 reserved interval-class columns; the plan said about 287, or 335 with bins: [below](#what-layout-2-holds-proposal-lay-fixes-it-at-f2b)). That fits the model file's cap of 2²² parameters ([r3.md](r3.md#budgets)) with room for about 150 more columns.
- **The model hears a mono clip of 2 s and is not told the tempo.** So stereo-only parameters stay out, and every `sync` and `beats` key stays out: the sampler renders unsynced, at speeds that often sit on a tempo grid, and the model predicts Hz and milliseconds.
- **The MSEG is labelled with 8 of its 16 points,** and `points` says how many are live.

**The data**

- **Only 1.10 M `ds1` samples still exist.** The 2080 Ti machine's old system drive held the 2.07 M that trained v0-b. Parts 101–107 (0.43 M) survive on its `E:` drive; the 1660 Ti machine holds parts 201–222 (0.67 M). Any lost part can be rendered again from its seed in about 5 minutes on the 2080 Ti machine.
- **Relabelling is a pad.** A `ds1` sample's layout-2 row is its layout-1 row plus a constant. Rust writes that constant and tests it; the loader applies it as it reads. No shard is rewritten.
- **S2b needs a sampler, not a playable generator.** `ds2` and its draw table are enough to train. Recreate challenges with S2a modules need tempo in the phrase, the challenge view and fingerprints ([dsp/lfo.md](dsp/lfo.md#proposal-for-s2b-where-tempo-enters-a-challenges-render-spec)), and are deferred.
- **Nothing argues against `ds2`'s mixture** (60 % priors, 25 % anchors, 15 % uniform). A preset encoder trained on uniform presets alone lost 85.8 % of its retrieval score on hand-made ones, and no paper ran an all-preset arm against a mixed one.

**The training side**

- **Python pins layout 1.** `ml/enth_ml/model/layout.py` holds `WIDTH = 102` and the offsets as constants, and there is no `--init-from`.
- **The 2080 Ti machine's training environment is gone** (lane TRE is rebuilding it), and v0-b's training checkpoint now exists in two places.
- **The T1 calibration ran on 2026-12-05** (48 GPU-minutes): seed SD 0.0012, and T1 reproduces the full runs' A-against-B ordering, discrete and best-of-K ([ml/README.md](../ml/README.md)).
- **A warm start should cost nothing here.** The published warm-start penalty comes from small fixed data memorised to 99.9 %. v0-b saw 2.07 M fresh augmented samples for a few passes, so expect warm ≈ scratch in quality with a compute saving. v0-b's loss on its training parts against dev tests that reading for free.

**The loop around the model (the report, 2026-11-30)**

- **The overshoot is a specification gap, not the optimiser.** `sound/1` is the v1.1 distance plus a pitch and odd-share guard over the whole performance. The create objective `logmel-pool85-robust/1` is a pooled log-mel distance on a 3 s one-note window with no guard. On sketch S9 the `fm_bass` template's start scores 94.9 % at 500 renders, then 2.1 % and 4.8 % at 4,000 in two of three seeds, after the search moved `wt.semi` by +36.9 and +5.9 semitones for an objective gain of about 0.01 ([s2a-templates.md](s2a-templates.md#findings), finding 1). Lane CRO's first measurement tonight, not yet reported, puts 98 % of the JND rise in `sound/1`'s pitch term.
- **Until the objective is fixed, a 4,000-render result measures the overshoot, not the model.** In October a better proposer was invisible at 4,000 renders ([r3.md](r3.md#the-dev-measurement-2026-10-22-an-early-gain-a-wash-at-the-endpoint)). Training first would repeat that.
- **Retrieval is the only source of structure, and the bank has none for S2a.** 39 of 40 best candidates on the arm-A baseline grew from a k-NN neighbour, and the bank holds generator-v1 patches on template 0 ([r3.md](r3.md#the-start-portfolio-and-k-nn-retrieval-lane-tp)). For an S2a sound the only structure-bearing starts today are the four hand-made templates.
- **v0-b's eight heads give 4.98 distinct joint discrete choices,** and the confidence head picks the winner 18 % of the time. Three papers agree on the remedy's direction: decide discrete structure first, then fit continuous values to it.
- **Adding free parameters can make a fixed-budget search worse.** One 2026 study saw a match get 17 % worse after adding 2-op FM, and diverge after three more effect parameters. Layout 2 nearly triples the free set.
- **The 30-target dev test is too small** for subtle effects (under 50 % power by the report's estimate), and no bass-music benchmark exists anywhere.
- **The published leaders do not fit a 1 s CPU budget:** 25–57 M parameters and 20–2,048 passes against v0-b's 3.8 M and one. What transfers is their shape, propose then search then score, which create already has. With a GPU allowed and a 15-minute mode, five rows of the report's out-of-reach table move ([the table](#what-a-gpu-and-a-15-minute-budget-bring-into-reach)); the rest stand.
- **One table row the lanes read differently, re-read on 2026-11-30.** Synth-JEPA's table (arXiv 2609.31024v1, 2026-09-25) gives, for render-in-the-loop search at 2,048 renders in domain: log-mel MSS 15.86 and wMFCC 12.17; an off-the-shelf `mn20` embedding 12.90 and 16.43; the paper's own learned encoder 9.48 and 13.15. The table prints 17.9 M parameters on both embedding rows. The conclusion both lanes drew holds: a distance learned on the synth's own pairs beats a generic one in domain, and plain log-mel stays best on wMFCC.

## The order, and why

Whatever makes the judge and the search agree comes before whatever makes the proposer larger. Whatever gives the search new structures to try comes before whatever teaches the model to guess them. And since your ruling, whatever moves the endpoint comes before whatever moves the first minute.

| Order | Change | Lanes | Expected to gain in | Needs a GPU or your ruling? |
| --- | --- | --- | --- | --- |
| 1 | **The objective fix:** the guard in the objective, one window for objective and scorer, a tie band, a checkpoint archive with held-out selection, and the two modes as named settings | CRO (running), HOM, SEL → [F-obj](#freezes) | Both modes; quality most, because the overshoot grows with renders | No; decision 14 names the metric id |
| 2 | **Evaluation:** a bass held-out set, more create targets, three metric families with confidence intervals, every reading in both modes | EVD, EVB | Neither; it is what says which mode a gain is in | Decision 21 (real one-shots) |
| 3 | **A `ds2`-drawn, structure-stratified k-NN bank** | BNK | Both: structure-bearing starts | Decision 13 |
| 4 | **Search reach:** mixed-variable CMA-ES, ratio and octave branches, add-module and prune arms, restarts that differ in structure | MIX, RCH | Quality most: it is what a long budget is spent on | No |
| 5 | **The differentiable polish,** an experiment | DPL | Quality only, if it wins | A GPU; decision 25 |
| 6 | **The freeze amendments,** which after F3m cost a layout or a render night | PRI, LAY, DS2 ([the table](#freeze-amendments-before-f3m)) | The model | Decision 12 (bins) |
| 7 | **S2b training as drafted,** plus a top-K joint discrete decode and four more T1 arms | MHP, MLW, JNT, RND, TRN | Flash most (early renders); quality through S2a structure in the starts | A GPU; decision 9 (the ship rule) |
| 8–11 | Motion terms, render-reward fine-tuning (S2c), product behaviours, research bets and the GPU rows | [Outlined, not planned](#after-s2b-outlines-not-plans) | — | Yes, each |

- **The order ranks lanes that compete for a slot; it is not a queue.** Rows 6 and 7 are the spine, and the spine starts now beside rows 1–5: its files are its own, it is cheap, and its end date is set by GPU windows. When two lanes want the same slot, the higher row wins.
- **The "gains in" column is a forecast.** EVB replaces it with measured numbers per mode, and the gain table in `docs/s2b-eval.md` (lane EVD starts that page) is the record of what carried over to flash.

## The S2b rules

1. **Layout 1 is a prefix.** Layout 2's first 102 entries are layout 1's, byte for byte in the canonical text. Nothing may change a field layout 1 reads ([r3.md](r3.md#the-layout-hash-the-catalogue-hash)).
2. **Template 1 is template 0 plus modules that are off.** With them off it renders template 0's bits. Every value of a module template 0 has is unchanged.
3. **The label space is what the sampler draws.** A parameter the sampler never draws stays at the template's value and has no entry.
4. **One sound, one label.** A gauge is fixed, not labelled: `wt.pm` at 100, a PM route's depth at 100, `formant.shift` at 0, `comb.keytrack` at 100, `ott.input` and `output` at 0 dB.
5. **Render what you label,** as `ds1` does: the patch is canonicalised under its phrase before it is rendered.
6. **Python never computes a feature or a label** ([ml/README.md](../ml/README.md#the-ml-rules)). The pad for old shards is a table Rust writes.
7. **Renders run before training, never beside it,** and only at night (phase-s2's D8).
8. **Both arms of a comparison** run on one machine with paired seeds, data order and dev samples, on an idle GPU.
9. **Held-out hygiene.** Report 04's ten sketches and lane EVD's new targets join the exclusion lists before any `ds2` or bank run. Tuning happens on dev only.
10. **After F3m, the seven kinds' catalogue rows that layout 2 reads are frozen,** as F1 froze P1's: a range, scale, unit, item list or template value changes only with layout 3.
11. **A create number names its objective.** Every create result records the metric id it searched with. Until [F-obj](#freezes), no reading past 500 renders is quoted as a model's gain or loss.
12. **The judge is never the thing optimised.** A measure that selects the returned candidate, or that an evaluation reports, is not a term of the search objective. If a held-out measure joins the objective later, another takes its place, and one measure always stays out of both the objective and the scorer.
13. **A structure move never makes a start worse.** An added module starts at neutral settings, and its branch keeps its start as the incumbent.
14. **One change, one A/B, read in both modes.** A change to the objective, the selection or the search is adopted on paired runs over dev targets only, with the same seeds and budgets in both arms, read at 250, 500 and 4,000 renders (flash) and at the quality marks EVD sets. It is adopted for quality if it wins there, and switched on in flash only if it does not lose there. The record of which gains carried over is EVB's gain table.
15. **Flash never gets worse.** With every new switch at its flash setting, a flash run costs no more renders or time than today's, and its results on the dev sets are no worse. A quality-only step lives behind the quality mode.
16. **A GPU step proposes or ranks; the CPU engine renders and decides.** Whatever a GPU step produced (starts, scores, polished parameters) is written into the create record, so the run replays on any machine without the GPU. The patch that is kept is always rendered by the engine and scored by the deterministic measures. Recreate, duels, challenge codes and every golden stay bit-deterministic and never touch a GPU.

## Freezes

| Freeze | What is merged | Gate before the fan-out |
| --- | --- | --- |
| **F0b** | TRE: the inventory, the backup, the environment on the 2080 Ti machine, the T1 calibration | v0-b's checkpoints exist in two places; `train smoke` passes there; one `ds1` shard re-rendered from its seed matches its stored SHA-256, or the report says which build must render `ds1`; the seed SD is written down |
| **F1b** | PRI and MSK: template 1, the priors v2 table and its pin, the mask rules | Template 1 with its new modules off renders template 0's bits on every golden phrase; the generator-v1 golden and every v1 mask unchanged; the Done-means gate green ([AGENTS.md](../AGENTS.md#done-means)) |
| **F-obj** | CRO, then SEL: the guarded objective under its new metric id, the archive and the held-out rule | On the S2a dev pairs of [s2a-templates.md](s2a-templates.md#findings), mean `sound/1` no longer falls between 500 and 4,000 renders, and S9's seeds 2 and 3 stay above 90 %; a capped run is still a prefix of a longer one, so a flash run is the start of a quality run; every moved create golden is listed. **T2 and T3 read create only after this** |
| **F2b** | LAY: layout 2, `layout-v2.txt`, encode and decode, the pad, the reserved bins, the list of interchangeable slots | The first 102 entry lines of `layout-v2.txt` equal `layout-v1.txt`'s; the pad equals `encode` on regenerated `ds1` samples; `layout-v1.txt` unchanged and v0-b still loads |
| **F3m** | DS2: the `ds2` sampler, pinned, with `ds2 bench`'s numbers | **A judge agent** reviews F1b, F2b and DS2 together **before any overnight render**, because a wrong label rule costs a night and a layout. Named checks: the three of [phase-s2.md](phase-s2.md#freezes)'s F3m row; one sound, one label (rule 4) for every appended entry; the skip rates by code; the exclusion lists hold the ten sketches and EVD's targets; **each row of the [amendments table](#freeze-amendments-before-f3m)**. Then F3J closes the must-fix items |

After **F3m** a change to a draw is `ds2` version 2, and a change to a label rule is layout 3. A change to strata weights is neither: they are a recorded input.

## Freeze amendments (before F3m)

The report found nothing against the draft's data design and five things worth changing while they are cheap. A sixth has a deadline at F2b. PRI's and MSK's rows do not change: PRI's brief already carries the first and third.

| # | Amendment | Why | Who carries it | Checked at |
| --- | --- | --- | --- | --- |
| A1 | **On-rates are in-`ds2` rates, set at about twice the rate wanted over the whole pool.** The note's figures (`dist1` 45 %, `wt1` 40 %, and so on) are confirmed or changed with that in mind | About half the pool is `ds1`, which has every new module off | PRI decides the rates; DS2 measures them in `ds2 bench` | F3m |
| A2 | **The manifest records each sample's mixture source and strata, and strata weights are a recorded sampler input** | A source re-weighting arm at T1 and a second render night then need no `ds2` version bump | DS2 | F3m |
| A3 | **An anchor is perturbed on a random subset of its non-default parameters,** not on all of them | The published preset sets do this, and a perturbation of everything leaves no anchor | DS2, on PRI's note | F3m |
| A4 | **Every pair of interchangeable slots is listed, and the swap covers each; canonical order everywhere else.** In layout 2 that is `lfo1` and `lfo2` with their `phase` and `one_shot` groups and six new route cells each; LAY states why no other pair qualifies | Without swap handling a small structure model fell from 52.2 % to 13.5 % retrieval, the strongest single ablation in the survey | LAY lists the pairs; MLW's loss takes the minimum over them; JNT counts swapped joint choices as one | F2b, F3m |
| A5 | **`ds2` renders first; `ds1` re-renders fill what is left of the night** ([The data](#the-data)) | The 185 new outputs see only the `ds2` half, thinned again by masks | RND, on `ds2 bench`'s numbers | Before the render night |
| A6 | **Bins are reserved at F2b for pitch-like entries** ([What layout 2 holds](#what-layout-2-holds-proposal-lay-fixes-it-at-f2b)) | Bins widen the head, the head's width is the layout, and the layout freezes at F2b. Both 2026 token systems prefer smoothed classes to regression on ordered controls | LAY; MHP says whether they are used | F2b; decision 12 |

Two smaller points ride along. DS2 keeps the −60 LUFS reject, logs skips by code, and reports how many renders an upper loudness bound would drop. And DS2 writes the loss scale for the 185 appended entries, as `ds1`'s `jnd.rs` does for layout 1; nobody owned it in the first draft.

## Lanes

Sizes are agent-hours and this plan's estimates. H = heavy local build, L = light. Model is the Fable effort the lane runs at: low for mechanical work, medium for most, high where the design is the work.

**The objective and the judge**

| Lane | Owns | Depends on | Size | H/L | Model |
| --- | --- | --- | --- | --- | --- |
| **CRO** The guard (merged; → F-obj) | `create/guard.rs`: `sound/1`'s pitch and odd-share terms as a capped penalty in the objective, read from audio only, off when either reading is absent; a new metric id; its findings in [s2a-templates.md](s2a-templates.md#findings) and the create docs. Its brief is its own; this row only records it | Nothing | — | L | medium |
| **HOM** Held-out measures (merged 2026-12-05) | `enth-analysis/src/heldout.rs`, a new file: MFCC with DTW, per-frame spectral optimal transport, an unpooled RMS-envelope cosine at a 5–10 ms hop, a per-band modulation spectrum, and a rank aggregate over them. Pure, scalar, deterministic; none is a term of any objective | Nothing | 1.5–2.5 | L | medium |
| **SEL** Selection (merged 2026-12-05; → F-obj) | `create/`: a checkpoint archive at 250, 500, 1,000, 2,000 and 4,000 renders; the returned candidate chosen by HOM's rank aggregate; finalists and checkpoints scored on the scorer's window and performance; a tie band below the incumbent's render-to-render floor, broken toward the branch's start; the objective–held-out disagreement rate in the record; **the two modes as named settings of `CreateCfg`**, flash being today's values and quality a longer cap with the archive's marks continued in doublings | CRO merged; HOM | 2.5–4 | L | medium |
| **EVD** Evaluation design (merged) | `docs/s2b-eval.md` and `content/s2b-eval/`: the sets (a bass held-out set, 100–200 synthetic create targets, the S2a dev pairs), their strata and sizes with a power estimate, the three metric families and their intervals, **the render marks of each mode and which targets a 15-minute run can afford**, the gain table per mode, the dev and test split and its freeze, the `ds2` data curve, and the entries the exclusion lists must gain | Nothing | 2–3 | L | **high** |
| **EVB** Evaluation build (merged 2026-12-05) | The GR3 kit (`tools/datagen/src/gr3/`, `xtask/src/gr3/`): EVD's sets as selections, HOM's families at every render mark of both modes with bootstrap intervals, the checkpoint curve and the disagreement rate per arm, and the gain table (each adopted change, its gain in quality, its gain in flash) | CRO merged; HOM; EVD | 2.5–4 | L | medium |

**The spine**

| Lane | Owns | Depends on | Size | H/L | Model |
| --- | --- | --- | --- | --- | --- |
| **DOCS-S2b** (merged) | This page after it merges; the S2b rows of [roadmap.md](roadmap.md) and [README.md](README.md) | This revision | 0.5–1 | L | low |
| **TRE** Training environment (merged; the calibration done 2026-12-05; → F0b) | The backup of v0-b's checkpoints; `~/utof/enth-train` on the 2080 Ti machine (venv, tools, wrappers that obey the pause switch and write the heartbeat); parts 101–107 copied from `E:` to the WSL disk; the `ds1` reproduction check; the T1 calibration; the runbook rows in [ml/README.md](../ml/README.md#running-it-on-the-training-machines) | Nothing | 1–2, plus 0.75 GPU-hours | L | medium |
| **PRI** Priors and template (merged; → F1b) | `random/starter-v2.patch.json` (template 1), the priors v2 table, `random/catalogue-v2.txt` and its pin test. **Decides** the final list of drawn parameters, their ranges and the per-kind rates | Nothing | 1.5–2.5 | L | medium |
| **MSK** Mask rules (merged; → F1b) | `random/mask.rs`: the rules for the seven kinds (a module that is off, a silent `wt` that feeds an audio route, mode-dependent parameters, MSEG points beyond `points`, an unrouted modulator) | Nothing | 1–1.5 | L | medium |
| **LAY** Layout 2 (merged 2026-12-05; → F2b) | `propose/decode.rs` (`build(2, 2, 1)`, encode, decode, canonicalise, the audio-route segment), `layout-v2.txt`, the pad table, the reserved bin groups (A6), the list of interchangeable slots (A4), [r3.md](r3.md#the-model-contract-f3s)'s layout-2 section | F1b | 2.5–4 | L | medium |
| **DS2** The sampler (merged 2026-12-05; → F3m) | `tools/datagen/src/ds2/`: the mixture, grid speeds, anchors with subset perturbation (A3), the audibility flag, `ds2 gen`, `bench`, `show`, `anchors`, `audit`; the manifest with source, strata and strata weights (A2); the loss scale for the appended entries; the exclusion entries for the sketches and EVD's targets | F2b; EVD's lists | 2.5–4 | L | medium |
| **F3m judge** (done: F3m signed off 2026-12-05) | The review of F1b, F2b and DS2 against the F3m row | PRI, MSK, LAY, DS2 | 0.5–1 | L | **high** |
| **F3J** The judge's findings (merged 2026-12-05) | Its must-fix items, in the files they name | The judge | 0.5–1.5 | L | medium |

**Structure and search**

| Lane | Owns | Depends on | Size | H/L | Model |
| --- | --- | --- | --- | --- | --- |
| **BNK** The S2a bank (merged 2026-12-05) | `nearest.rs` and `tools/datagen/src/bank.rs`: `ENTHBANK` format 2 beside format 1, with a structure signature per entry and the patch in the entry; neighbours chosen so the 16 cover several signatures; a bank drawn from the `ds2` sampler, with the GR3, sketch and EVD exclusions asserted; `cargo xtask bank` for both | F2b to start; DS2's report for the draw; F3J before the build | 2–3.5 | L | medium |
| **MIX** A mixed-variable optimiser (merged 2026-12-05) | `enth-solver/src/mixed.rs`, a new file: CMA-ES over continuous, integer and categorical variables with a margin (CatCMAwM, written from the paper), ask and tell as `cmaes.rs` has, seeded, not wired into anything | Nothing | 2–3.5 | L | medium |
| **RCH** Search reach, in two parts (part 1 measured and closed 2026-12-15, every switch off; part 2 not started) | **Part 1, axes:** pitch-class axes (`semi`, octave, coarse ratio) out of the continuous vector and into interval branches; MIX under the categorical axes; a branch's step size from the spread of the hypotheses and neighbours. **Part 2, structure:** effect set then order enumeration; add-module arms at neutral settings with only the new module free; prune arms; **what the quality mode does after flash's plateau:** restarts that differ in structure or in objective weighting, since identical restarts are measured as wasted; modulation-rate seeding from the intake. One A/B each, in both modes (rule 14) | F-obj; MIX; EVB. Part 2 also BNK | 6–12 | L | **high** |
| **DPL** Differentiable polish (an experiment) (merged; verdict: do not ship now) | `ml/enth_ml/polish/` and `docs/s2b-polish.md`: a differentiable twin of the smooth parts only (envelopes, filter cutoff and resonance, amp, levels, mix), in Python under `ml/`, on a GPU where one is idle. After the search's finalists it takes gradient steps on those parameters alone, renders each step's result with the real engine, and keeps the best by the real objective. Measured against CMA-ES polishing at equal wall-clock and at equal renders on EVD's targets. **Ships only if it wins;** the twin's fidelity against the Rust engine is part of its acceptance | Nothing to start the twin; EVD's sets and CRO merged for the measurement | 3–5, plus about 2 GPU-hours | L | **high** |

**Training**

| Lane | Owns | Depends on | Size | H/L | Model |
| --- | --- | --- | --- | --- | --- |
| **MHP** Model-head prototype (merged; T1 verdicts 2026-12-05) | `ml/enth_ml/proto/` and `docs/s2b-heads.md`, on layout-1 data: the top-K joint discrete decode designed and measured on v0-b's dev outputs; binned heads with smoothed labels on `osc1.semi` and `osc2.semi` against regression; a field-averaged loss; head similarity and oracle gap as logged numbers. **Decides** which decode JNT builds and whether the reserved bins are used | Nothing to start; F0b and MLW's seam for its T1 arms | 2–3.5, plus about 2.5 GPU-hours | L | **high** |
| **MLW** Warm start (both steps merged) | `ml/`. **Step 1:** a seam that lets a config name the model and loss classes, then the layout read from the shard manifest (no behaviour change for layout 1) and `--init-from` with a name-based mapper. **Step 2:** the pad at load, a loader that mixes `ds1` and `ds2` parts by a recorded share, the loss and metrics per appended segment, the swap over every listed pair (A4), old-dev and new-dev read apart, the weight norms of old against new head columns, export for layout 2 | Step 1: nothing. Step 2: F2b (the manifest's layout block) | 2–3.5 | L | medium |
| **JNT** The joint decode (merged 2026-12-05; off in both modes) | `propose/joint.rs`, a new file: the K starts as the K most probable distinct joint choices of the uncertain discrete groups, each paired with the continuous row of the head that best agrees with it; deterministic; no new kernel, no layout change | F2b; MHP's verdict | 1–2 | L | medium |
| **RND** The render night (merged 2026-12-05) | `produce` for `ds2`, then for `ds1` parts from 108 upward, on the 2080 Ti machine | F3m and F3J | 0.5, plus one night | L | low |
| **TRN** The tiers (running: T0 done, the T1 pairs waiting for an idle GPU) | T0, the T1 pairs ([the arms](#the-training-arms)), T2, T3; the decision log; the model card | MLW, RND, F0b; F-obj before T2's create readings | 2.5–3.5, plus 11–14 GPU-hours | L | medium |

**Integration**

| Lane | Owns | Depends on | Size | H/L | Model |
| --- | --- | --- | --- | --- | --- |
| **CRE** Create reads layout 2 (merged 2026-12-05) | A layout-2 model's proposals in create, the plugin and the CLI; the second bank file loaded beside the first; **the mode switch in the Create view and `enth create`**, with the quality run's clock in the shell; "model layout 2", the decode's name and the mode in `enth.create/1`; the GR3 kit's arms; `enth-model-check` | F2b; JNT; BNK; SEL; a T0 export to test with | 2–3 | **H** | medium |
| **INT-S2b** S2b ships (not started) | The full gate, the GS2b table, the owner sheet, the model file beside v0-b | F-obj, BNK, EVB, T3 | 1–2 | **H** | medium |
| **ENG2** (optional, not on the data path) | Owner decisions 2, 3 and 6 of [owner sheet 8](s2a-owner.md#4-eight-open-decisions-15-min-of-reading): the global one-shot LFO's restart, chain depth, a tempo field in golden cases | Your answers | 1.5–3 | L | medium |

**Totals:** about 42–73 agent-hours without ENG2: the objective and the judge 8.5–13.5, the spine 10–17.5, structure and search 13–24, training 8–13, integration 3–5. RCH is the widest estimate. Neither RCH nor DPL is on the path to the model's ship: S2b ships with whichever of their steps have passed their A/B.

## What layout 2 holds (proposal; LAY fixes it at F2b)

> [!NOTE]
> **As built (F3m signed off, 2026-12-05; layout pinned `fd05885e…`):** width **346** = layout 1's 102 + **180** appended (59 continuous, 51 logits in 11 groups, 6 structure, 28 + 28 route, 4 + 4 audio) + **64 reserved columns as four interval-class groups** (`osc1.semi`, `osc2.semi`, `wt1.semi`, `comb1.semi`: MHP's 15 offsets and "other", each beside its scalar). **No equal bins:** MHP's T1 arms showed them losing badly and the classes winning ([s2b-heads.md](s2b-heads.md#t1-results-2026-12-05)); the F3m judge asked for classes on the `osc` semis too (F3J). The `osc` class groups carry mask 0 in padded `ds1` rows. The section below is the proposal as written before F2b; [r3.md](r3.md) has the layout-2 and `ds2` sections as built.

| Section | Template 0 | Template 1 adds |
| --- | --- | --- |
| Generators | `osc1`, `osc2` (off), `noise1` (off) | `wt1` (off) |
| Voice effects | `filter1` | `comb1`, `formant1`, `dist1` (off), in that order after `filter1` |
| Effects | `comp1` (off), `reverb1` (off) | `ott1`, `chorus1` (off), before `comp1` |
| Modulators | `env1`, `env2`, `lfo1`, `lfo2` | `mseg1` (on, unrouted) |

| Segment | Layout 1 | Appended |
| --- | --- | --- |
| Continuous | 33 | 62: `wt1` 10, `dist1` 7, `comb1` 4, `formant1` 4, `ott1` 7, `chorus1` 5, `mseg1` 25 |
| Categorical logits | 33 | 53: `wt1` 19, `dist1` 7, `chorus1` 3, `mseg1` 12, the LFOs' `phase` and `one_shot` 12 |
| Structure | 4 | 6 |
| Route presence and depth | 16 + 16 | 28 + 28: `mseg1` into the four old destinations; `env2`, `lfo1`, `lfo2` and `mseg1` into `wt1.position`, `wt1.pm_index`, `wt1.level`, `dist1.drive`, `formant1.f1`, `formant1.f2` |
| Audio routes | — | 4 + 4: `osc1` and `osc2` into `wt1.pm` and `wt1.am` |
| Reserved bins (A6) | — | up to 48: three groups of 16 |
| **Width** | **102** | **185, so 287; with the bins up to 233, so 335** |

The note lists every entry, what stays at the template's value, and the mask rules ([§3 and §4](../_local/research/2026-11-30-00-s2b-research-note.md)).

**The reserved bins** (proposal; decision 12):

- **Which entries:** the pitch-like ones, where the value is multi-modal and a regression head lands between the modes. The default is `wt1.semi` and `comb1.semi`, with a third group left to LAY and the F3m judge.
- **Both encodings are in the layout.** The scalar entry stays where the table above puts it, and the bin group is appended after everything else. `encode` writes both, with Rust computing the bin and its neighbours' smoothed weights (rule 6). A recipe trains one of the two under a mask, and the model card says which one the decode reads. That keeps rule 4: one sound still has one label per recipe.
- **The cost** is 1,032 parameters a column: 48 columns are about 50 k, and the model stays under the cap at about 4.04 M of 4.19 M.
- **If you say no,** binning waits for layout 3, and LAY appends nothing.

## The data

| What | Samples kept | The 2080 Ti machine, 16 threads | Disk |
| --- | --- | --- | --- |
| `ds1` parts 101–107, on that machine's `E:` | 0.43 M | none | 20 GB, there |
| `ds2` train, rendered first | 1.0 M | 1.7 h, or 4.3 h with the audibility renders (estimates until `ds2 bench`) | about 52 GB |
| `ds2` dev | 9 k | minutes | 0.5 GB |
| `ds1` parts from 108 upward, rendered again from their seeds until the window ends; at least four, at most ten | 0.24–0.61 M | 0.35–0.9 h | 12–29 GB |
| **One night** | **1.7–2.0 M** | **2.1–5.2 h** | **about 85–102 GB** |

- The 2080 Ti machine's WSL disk has 639 GB free. The 1660 Ti machine's `D:` has 25 GB free, so it takes no new data; its 22 parts stay as a T1 fallback. The laptop renders nothing.
- `ds2`'s mixture: 60 % priors v2, 25 % perturbed anchors (the 11 of `ds1` plus the four S2a create templates), 15 % uniform over safe ranges. 40 % of its keys are in the bass register (MIDI 24–48).
- **What A5 buys is small in one night.** Six `ds1` parts cost 0.55 h, which is 0.13 M `ds2` samples with the audibility renders and 0.32 M without. The larger lever is A2: with source and strata in the manifest, a second night adds `ds2` parts to the same version.
- **Whether to spend that second night is measured, not guessed.** T1 reads new-dev at 250 k, 500 k and 1.0 M `ds2` samples (EVD designs the curve). Nobody has published a data-size sweep for this task. If the curve is still falling at 1.0 M, a second `ds2` night is worth more than any recipe arm.
- **Expect new-dev loss well above old-dev loss.** At equal data and model, going from 92 to 165 parameters roughly doubled error in the one published comparison. So the ship is judged on create and the sketches, not on new-dev loss.

## The training arms

The note's six T1 knobs stand ([§7](../_local/research/2026-11-30-00-s2b-research-note.md)). The report adds four arms and three readings. Each arm is one paired comparison of about 11 minutes a run on an idle GPU.

| # | Arm | From |
| --- | --- | --- |
| 1 | Warm against scratch | The note |
| 2 | Head first, then everything | The note |
| 3 | Shrink and perturb the copied weights | The note |
| 4 | The `ds1` share of samples seen: 50 % against 30 % | The note; the report's two 2026 analogues bracket it |
| 5 | The WTA temperature: a low restart against a full anneal | The note |
| 6 | The weight on the new structure and presence entries, and a positive weight for "on" | The note |
| 7 | A field-averaged loss, so frequent fields do not dominate | The report; MHP prototypes it on layout 1 |
| 8 | The loss scale of the 185 new entries: DS2's JND table against sensitivity-derived weights | The report |
| 9 | The joint decode against today's eight heads, read on create at 250 and 500 renders | The report; MHP, then JNT |
| 10 | The reserved bins against the scalar entries, if MHP's layout-1 result favours bins | The report; decision 12 |

- **Read at every tier:** old-dev and new-dev best-of-8 apart; the discrete metrics per segment; the weight norms of old against new head columns; the mean pairwise similarity of the heads on discrete choices; the oracle gap.
- **The seed-noise calibration is done** (seed SD 0.0012 at T1, 2026-12-05); T1 verdicts use it.
- **Create readings at T2 and T3 wait for F-obj** (rule 11), and read the candidate the held-out rule returns at 250, 500 and 4,000 renders.

## Waves

**Slots.** At most about **six lanes run at once**, counting the running R4 and R5 lanes' share of the laptop. Of those, at most four build with cargo, CRE and INT-S2b take the one heavy slot, and the 2080 Ti machine runs one gate at a time, so lanes queue for it. Docs and Python lanes cost no cargo build. Training takes no local slot.

| Wave | Lanes, with model | Starts when |
| --- | --- | --- |
| 0 | CRO, TRE, PRI, MSK (all medium) | Running |
| 1 | EVD (high), HOM (medium), MIX (medium), DPL (high), MLW step 1 (medium), MHP (high), DOCS-S2b (low) | This page is merged. None waits on a running lane; they fill slots in this order as wave 0's lanes report |
| 2 | SEL (medium, → F-obj); EVB (medium); LAY (medium, → F2b) | SEL: CRO merged and HOM. EVB: CRO merged, HOM and EVD. LAY: F1b |
| 3 | RCH part 1 (high); BNK (medium); DS2 (medium, → F3m); MLW step 2 (medium); JNT (medium) | RCH: F-obj, MIX and EVB. BNK, DS2 and MLW: F2b, and for DS2 also EVD's lists. JNT: F2b and MHP's verdict |
| 4 | RCH part 2 (high); BNK's build; the F3m judge (high), then F3J (medium) | RCH part 2: part 1 and BNK. The judge: DS2 reports. BNK's build: F3J |
| 5 | CRE (medium, heavy); RND (low, one night); TRN's T0 and T1 pairs (medium) | F3J; F0b; an idle GPU. CRE: JNT, BNK, SEL and a T0 export |
| 6 | INT-S2b (medium, heavy); TRN's T2, then T3 | T1's winner; F-obj |

- **Wave 1's order is quality first, then what others wait on.** EVD leads because every A/B, DS2's exclusion lists and DPL's measurement need it. HOM is next because SEL and EVB need it. MIX and DPL are quality lanes. MLW's seam goes before MHP's T1 arms. DOCS-S2b fills whatever is free.
- **Within a wave the quality lanes are listed first,** and take the slot when two lanes are ready at once.
- **The GPU is used in this order:** TRE's calibration, then DPL's and MHP's arms as each is ready, then TRN. One job at a time, only when it is idle. DPL's twin may also run on the laptop's own GPU, silently and never beside a heavy build.
- **Serial files.** `enth-solver/src/create/` is edited by CRO, then SEL, then RCH, then CRE, one after another. `ml/`'s existing files are edited by MLW; MHP and DPL write new folders beside them. The [hotspot table](#rules-for-every-lane) has the rest.
- **Critical path to the model's ship:** PRI + MSK (1.5–2.5) → LAY (2.5–4) → DS2 (2.5–4) → the judge and F3J (1–2.5) → RND (0.5) → TRN (2.5–3.5), about 10.5–17 agent-hours, plus the render night and the GPU windows. Beside it and due before T2: CRO → SEL, and EVD → EVB. TRE must finish before any T1 arm.
- **Critical path to the first quality gain:** CRO → SEL (2.5–4) with HOM (1.5–2.5) and EVD → EVB (4.5–7) beside it, about 5–7 agent-hours after CRO merges. No GPU, no layout and no render night is on it.
- **The GPU sets the model's end date.** The 2080 Ti machine is borrowed and shared with your other projects' jobs, so the T1 pairs spread over whatever idle windows appear.

## Acceptance per lane

Each lane stops at its own criteria and reports against them.

| Lane | Acceptance |
| --- | --- |
| **DOCS-S2b** | Every relative link and anchor it wrote resolves |
| **TRE** | The F0b row. Nothing of ours outside `~/utof/` and `E:\utof\` on the 2080 Ti machine; the pause switch checked before every use; the calibration's `compare` output saved with the runs |
| **PRI** | Template 1 loads and validates inside today's caps; with its new modules off it renders template 0's bits; `catalogue-v2.txt` pinned; generator v1's golden unchanged; each drawn parameter has a range, a prior and a reason |
| **MSK** | Every v1 mask unchanged (the generator-v1 golden and a proptest over v1 codes); each new rule has a test that renders the patch with the masked parameter moved and hears no difference; the growl template's free axes are counted before and after |
| **HOM** | Each measure is zero on identical clips, symmetric, and the same bits for any call order; an octave shift, a tremolo-rate change and an attack change each move the measure built for it by more than the others; the instruction count of each per 2 s clip is reported; no objective or scorer calls it; the crate still builds for wasm32 |
| **SEL** | The F-obj row; the same result for 1 and 8 workers; a run capped at any budget returns what a longer run would return there; the archive, the held-out scores and the disagreement rate are in the create record, which older readers still load; the extra renders are counted against the budget or reported beside it; **the flash setting is today's `CreateCfg`, and a quality run's first renders are the flash run's**; every moved create golden is listed with its reason |
| **EVD** | The design names each set, its strata, its size and what difference it can detect; each mode has its render marks, and the quality mode's evaluation fits a stated number of machine-hours; no set overlaps GR3's test half; the lists that can be written today are written with their hashes, and the rest name the tool that will fill them; the exclusion entries are in one file DS2 and BNK can read; every decision that is yours is listed with a default |
| **EVB** | A dev run over EVD's sets prints, per arm and render mark of each mode, the three families with 95 % intervals; the checkpoint curve, the disagreement rate and the gain table per mode are in the report; GR3's own sets, hashes and decision rule are unchanged; a test run is still refused without a clean tree |
| **LAY** | The F2b row; `decode(encode(p))` gives `p` back under the sample's phrase for 1,000 `ds2`-style patches; a non-finite row is dropped; every interchangeable pair listed with its indices, and a reason for each same-kind pair left out; each bin group's edges, smoothing and scalar twin listed; `the_v2_layout_is_pinned` |
| **DS2** | Any worker count writes the same bytes; `r3/` and `s2/` streams are disjoint; `ds2 bench` reports candidates per second, CPU by stage, kept by source and stratum, skips by code and each kind's measured on-rate; the manifest holds source, strata and the strata weights; `ds2 anchors` reports how far projection moves each anchor and how many parameters a perturbation touches; `ds2 audit` reports the share of inaudible structure labels; the loss scale covers every appended entry; `exclude check` passes with the sketches and EVD's targets listed |
| **F3m judge** | A written verdict on every named check of the F3m row, each must-fix item with its file |
| **F3J** | Every must-fix closed, with the judge's sign-off |
| **BNK** | Format 1 still parses and the v1 bank's bytes are unchanged; the same bytes for any thread count; no entry within the exclusion rule of a GR3, sketch or EVD target; on held-aside `ds2` targets, the best of 16 stratified neighbours against the best of 16 by distance alone and against the four S2a templates, before any search; the neighbours of each probe target cover at least three signatures where the bank has them; size and build time reported |
| **MIX** | On mixed test functions with fixed seeds it reaches the optimum in fewer evaluations than `cmaes.rs` with rounding, and the report gives the counts; a categorical variable never stalls on one item (the margin's test); ask and tell give the same result for any batch split; no clock, thread or I/O; nothing calls it yet |
| **RCH** | Each step has its A/B on EVB's dev sets at the marks of both modes with paired seeds; it is on in quality if it wins there and on in flash only if it does not lose there (rules 14 and 15); with every step off, create is bit-identical to F-obj's; an add-module arm's start scores exactly what its parent did; the prefix property and worker-count independence hold; the free-set size per branch is reported before and after |
| **DPL** | **Fidelity first:** on patches inside the twin's scope, the twin's render against the engine's is under one just-noticeable step on the objective for a stated share of N patches, and the sign of its gradient agrees with a finite difference on the real engine per parameter, both reported per module. **Then the measurement:** on EVD's dev targets, from the same finalists and seeds, gradient polish against CMA-ES polish at equal wall-clock and at equal renders, read by the objective, by `sound/1` where a target patch exists, and by HOM's measures, with intervals. Every kept step was rendered by the engine. The verdict says ship or not; if ship, what a Rust port would need and what the GPU path costs in determinism. No engine or solver file is edited, and `ml/`'s existing tests pass |
| **MHP** | The joint decode's design is written down with its probability model; on v0-b's dev outputs it gives K distinct joint choices, and the report compares the discrete oracle and the rank of the right choice against today's heads; each T1 arm has `compare`'s verdict with two seeds; the note says which decode JNT builds, whether bins are used and on which entries, and what MLW must port; `ml/`'s existing tests pass and layout 1 trains bit for bit as before |
| **MLW** | Layout 1 trains bit for bit as before (the existing tests); a warm-started model's first 102 outputs equal v0-b's on the dev inputs before its first step; `run.json` records what was copied and the `ds1` share; a padded `ds1` batch equals what `encode` under layout 2 gives (through Rust's test file); the swap covers every pair LAY lists; `train smoke` passes on layout 2 |
| **JNT** | The K starts are distinct joint choices, in probability order, and two that differ only by a listed swap count as one; the same bits on every run; on layout 1 with v0-b, create at 250 and 500 renders on the dev targets against today's decode; the 20-input golden of today's decode is unchanged |
| **RND** | Every part's manifest verified (`shards verify`); the render ran alone on the machine; the heartbeat was written and the pause switch obeyed; `ds2` rendered before `ds1` |
| **TRN** | The decision log has one row per pair (tier, knob, delta, CI, verdict); T2 includes warm against scratch; the `ds2` data curve is in the log; the model card states the data, the recipe, both dev sets, the decode and which encoding of each binned entry it reads |
| **CRE** | A layout-2 model's proposals decode and compete in create; the second bank's neighbours join the starts; the plugin and the CLI offer flash and quality, and a quality run can be stopped at any time with its best so far; v0-b still loads and flash create with it is bit-identical to F-obj's; the create result records the layout, the decode, the mode and both banks |
| **INT-S2b** | The full gate; the GS2b table filled; the owner sheet written |

## The GS2b checks

Proposed; you set the criteria. The report asked for two changes to the ship rule, and both are in: a create reading names its selection rule, and the ship is judged on create and the sketches. Your ruling adds two more: quality is judged first, and flash must not get worse.

| Check | How | Who | When |
| --- | --- | --- | --- |
| Nothing moved | The generator-v1 golden, `layout-v1.txt`, `sound/1`, `structure/1`, every fixture and challenge golden unchanged; v0-b loads. Create's goldens moved only where CRO, SEL, MSK and RCH list them | PRI, MSK, LAY, INT-S2b | Each merge |
| The prefix | Layout 2's first 102 entries equal layout 1's; template 1 with the new modules off renders template 0's bits | LAY, PRI | F1b, F2b |
| The objective and the judge agree | The F-obj row, and the disagreement rate per arm in every later create report | SEL, EVB | F-obj; T2, T3 |
| Quality is worth its minutes | On EVD's dev sets, a quality run's returned candidate against the same run stopped at flash's cap: the share of targets that improve, with intervals, by `sound/1` and by HOM's families | SEL, RCH, EVB | F-obj; each RCH step; T3 |
| Flash still works | Rule 15: with every switch at its flash setting, flash's renders, time and dev results are no worse than before S2b; the gain table says which quality gains it also got | EVB, CRE | Each merge into `create/`; T3 |
| The old space is kept | Old-dev best-of-8 no worse than v0-b's by more than `compare`'s threshold | TRN | T2, T3 |
| Create does not get worse | The 30 GR3 dev targets and EVD's dev sets at 250, 500 and 4,000 renders and at the quality marks, against v0-b in the same build, **each reading the candidate the held-out rule returns**, with the three metric families and their intervals | TRN, CRE, EVB | T2, T3 |
| S2a sounds are reached | On the S2a sketch targets, at least as many passes as the templates alone (5 of 10 today, [s2a-templates.md](s2a-templates.md#the-ten-sketch-coverage-count)), reported with and without the S2a bank | TRN, BNK | T3 |
| The hypotheses differ | Distinct joint discrete choices among the eight starts (v0-b: 4.98), the oracle gap and the head similarity | TRN, JNT | T2, T3 |
| The file | The model loads, its 20-input golden is pinned, parity with PyTorch on the dev set | TRN, CRE | T3 |

New-dev loss is reported at every tier and gates nothing.

## Your part

You accepted the defaults of decisions 1–11 on 2026-11-30 by asking for S2b first. Two of them are amended here (7 and 9). Decisions 12–23 come from the report, and 24–27 from [your rulings](#decided-on-2026-11-30).

| # | Decision | Default if you don't answer | When |
| --- | --- | --- | --- |
| 1 | How wide layout 2 is: seven kinds inside today's caps, or all eleven with the caps raised | Seven kinds; the other four with layout 3 | Before F1b |
| 2 | Which effect takes the last slot: `chorus`, `phaser`, `eq` or `delay` | `chorus` | Before F1b |
| 3 | The voice-effect order in template 1 | `filter1` → `comb1` → `formant1` → `dist1` | Before F1b |
| 4 | Tempo: render unsynced on a tempo grid and predict Hz, or put the tempo into the model's input (a new feature set) | Unsynced, predict Hz; snapping to the host's tempo is a later editor action. This makes the intake's rate detection (RCH part 2) the only route to synced motion | Before F1b |
| 5 | A playable generator v2 inside S2b | No: the sampler and its draw table only | Before F1b |
| 6 | The three S2b candidates of [phase-s2.md](phase-s2.md#s2b-outline) and owner decisions 2, 3 and 6 | Not on the data path; lane ENG2 after your S2a sitting; they reach the model with layout 3 | Any time |
| 7 | The night's split (amended): the lost 1.64 M `ds1` samples against more `ds2` | `ds2` first, then `ds1` parts until the window ends: at least four, at most ten. A second `ds2` night only if the data curve says so | Before the render night |
| 8 | The audibility check on new structure labels, at about 2.5 times the render time | Yes, for `ds2` only | Before F3m |
| 9 | The ship rule (amended): the GS2b table | As proposed there: create is read through the held-out rule, and new-dev loss gates nothing | Before T3 |
| 10 | The 2080 Ti machine: the environment under `~/utof/enth-train`, about 110 GB of data on its WSL disk, training on an idle GPU only, v0-b's checkpoints backed up to `E:\utof\` | Yes | Before TRE |
| 11 | Freeze before or after your S2a sitting ([owner sheet 8](s2a-owner.md)). After F3m, a range or default you want changed on one of the seven kinds means layout 3 | Before: S2b does not wait | Before F3m |
| 12 | **Bins in layout 2** for pitch-like entries, at about 50 k parameters | Yes: up to three 16-bin groups, beside their scalar entries; MHP and T1 decide whether a model uses them | Before F2b |
| 13 | **The S2a bank inside S2b,** which the first draft deferred: a second bank file beside the first | Yes (lane BNK) | Before F2b |
| 14 | **The guarded objective's metric id** | The name lane CRO gives it | Before CRO merges |
| 15 | **A learned audio encoder as a distance,** with every candidate still rendered. The lanes disagree on whether your "no neural proxy" default covers it. With a GPU allowed it is within reach as a re-ranker of the quality mode's finalists | Not built in S2b. If you say yes: an `ml/` experiment after EVB, as a re-ranker only, shipped only if it wins on EVD's sets | Any time |
| 16 | **Op set 2 and a new model-file format** (attention, layer norm, embedding and top-k kernels) for a token decoder | No; a layout-3 question | With layout 3 |
| 17 | **S2c:** renders inside the training loop on the 2080 Ti machine, and how many GPU nights | Not planned; S2c is costed first and nothing runs | After T3 |
| 18 | **A stem-separation helper outside the plugin,** on a GPU or not, and who reads the checkpoint licences | Not in S2b; the docs say "bring a stem". Within reach afterwards, once someone has read a checkpoint's licence | Any time |
| 19 | **MPL-2.0 `mod_discovery` read in `ml/`** | No, as the ML rules' default says | Any time |
| 20 | **An opt-in text-LLM layer** that sees descriptors and patch text, never audio | Out of scope | Any time |
| 21 | **Licensed real bass one-shots from you** for the held-out set, and a by-ear comparison against Synplant 2 and Massive XL on the same twenty sounds | The bass set is our own patches and the ten sketches; no real one-shots and no product comparison | Before EVB's test half freezes |
| 22 | **Motion terms in the objective and a `sound/2` refit** | Later: the terms live in HOM as held-out measures only; `sound/2` waits for GR1's ratings | After F-obj |
| 23 | **The product behaviours** of [the outline](#after-s2b-outlines-not-plans): a reach report, closeness and diversity controls, "more like this" | Outlined, not planned | After S2b |
| 24 | **Determinism of a GPU step in create.** Recreate, duels and challenges stay bit-deterministic whatever you choose. A GPU's arithmetic differs by device and driver, so a create run with a GPU step may not repeat bit for bit on another machine | Rule 16: the patch and its record are the content. A GPU step only proposes or ranks, the CPU engine renders and decides, and the record holds what the GPU step produced, so the run replays anywhere. Flash never uses a GPU. The record says which steps ran on one | Before any GPU step ships |
| 25 | **The differentiable polish** (you asked for it). It is a partial differentiable copy of the engine, which the ML rules' default excludes ("no learned neural proxy… close to the banned differentiable copy") | An exception for `ml/enth_ml/polish/` only, as an experiment. Shipping it is a second ruling, after DPL's verdict, because a shipped polish needs a Rust port or a GPU runtime in the plugin | Before DPL starts; again after its verdict |
| 26 | **Does the quality mode need a GPU?** | No. It runs on a CPU alone; a GPU step is an optional extra where one is present and switched on | Before CRE |
| 27 | **Which of the GPU rows to pursue** after S2b ([the table](#what-a-gpu-and-a-15-minute-budget-bring-into-reach)): a larger proposer, re-ranking by CLAP or our own encoder, pretrained encoders as teachers, a separation helper | None is started. DPL is the only GPU work in S2b beside training | After F-obj and EVB |

Sittings, this plan's estimate: reading this page and the report's first section, 20 minutes; the owner sheet after T3 (the new model in the plugin's Create view on your own sounds), about 30 minutes. Decision 21 is the only one that needs your hands: files, and licences for them. Decisions 24 and 25 are the two to read first: one sets what a GPU may touch, and the other lifts a standing rule for one folder.

Until you say otherwise: **seven kinds inside today's caps, `chorus` in the last slot, distortion last in the voice chain, no tempo in the data, a sampler and no playable generator, `ds2` rendered first, the audibility check on, the freeze does not wait for your S2a sitting, bins reserved, the S2a bank built, quality judged first with flash kept bit-identical on the CPU, a GPU step only ever proposing or ranking with its output recorded, the polish as an experiment in one folder, no learned distance, no new kernels, and nothing after S2b started.**

## Rules for every lane

- Branch from the latest freeze, and write only the files your lane owns. Report against your acceptance criteria when you stop.
- **Privacy.** Never put your email, name or other personal details in any request, header, URL or payload; use `enth-research/0.1`. **Web etiquette:** read `robots.txt` and the site's terms before a scripted fetch.
- **Borrowed machines.** Check the pause switch before every use and stop within about 10 s if it appears; never lift a pause. On the 2080 Ti machine, everything of ours lives under `~/utof/` and `E:\utof\`. Never use a machine that is more than 80 % busy, never a GPU that is not idle, and never a machine the runbook does not name.
- **The ML rules** of [ml/README.md](../ml/README.md#the-ml-rules) bind every lane that writes in `ml/`: no shipped Python, MIT or Apache code only, features and labels from Rust, logs local. DPL has one exception by your ruling (decision 25): its twin re-implements the smooth parts of the engine and a differentiable loss, inside its own folder, and nothing else may import them.
- **GPU steps** follow rule 16, and a GPU on a borrowed machine is used only when idle.
- **Code from papers.** MIX, HOM and RCH write from the cited papers. An MIT or Apache reference implementation may be read; GPL, AGPL and unlicensed repositories may not ([AGENTS.md](../AGENTS.md#licensing)).
- **A two-tier gate, judged by exit status only:** `scripts/gate.sh lane <worktree>` before a lane reports, `gate.sh full` before a merge. A Python-only lane runs `ml/`'s own tests instead. A docs-only lane checks its links and anchors.
- **Never play audio,** and no windows on the real display.
- **Merge hotspots are defused up front.**

  | Hotspot | Who edits it |
  | --- | --- |
  | `random/` (generator v1), `catalogue-v1.txt`, `starter-v1.patch.json`, `layout-v1.txt` | Nobody; frozen |
  | `random/mask.rs` | MSK only. New arms for S2a kinds; no v1 rule moves |
  | `random/starter-v2.patch.json`, `catalogue-v2.txt`, the priors v2 table | PRI until F1b, then through the coordinator |
  | `propose/decode.rs`, `layout-v2.txt` | LAY. `pack.rs`, `ops.rs` and `net.rs` are not touched: format 1 and op set 1 hold layout 2 as they are |
  | `propose/joint.rs` (new) | JNT. Its one call in `Model::propose` is an additive crossing into `create/schedule.rs` |
  | `enth-solver/src/create/`, `robust.rs`, `search/objective.rs` | **One lane at a time:** CRO, then SEL, then RCH, then CRE. BNK and JNT cross only with additive lines, listed |
  | `enth-solver/src/search.rs`, `search/free.rs`, `cmaes.rs` | RCH. SEL may add one configuration field that defaults to off |
  | `enth-solver/src/mixed.rs` (new) | MIX; one `pub mod` line in `lib.rs` |
  | `enth-solver/src/nearest.rs`, `tools/datagen/src/bank.rs`, `xtask/src/bank.rs` | BNK |
  | `enth-analysis/src/heldout.rs` (new) | HOM; one `pub mod` line in `lib.rs`. `enth-analysis/src/intake/` gains RCH's rate detection as a new file, late |
  | `tools/datagen/src/gr3/`, `xtask/src/gr3/` | CRO's kit switches first, then EVB. CRE adds its arms after EVB |
  | `tools/datagen/src/ds1/`, `ds1.rs` | Nobody; `ds1` v1 is frozen. DS2 writes `ds2/` beside it |
  | `content/gr3/` sets and hashes | Nobody; frozen. Its exclusion lists: DS2 adds the sketches' and EVD's entries; the lists' hash moves on purpose, once |
  | `content/s2b-eval/` (new), `docs/s2b-eval.md` (new) | EVD, then EVB's "as built" section |
  | `ml/enth_ml/model/`, `train/`, `export/` | MLW |
  | `ml/enth_ml/proto/` (new), `docs/s2b-heads.md` (new) | MHP. It edits nothing of MLW's; what must move into `train/` it lists for MLW |
  | `ml/enth_ml/polish/` (new), `docs/s2b-polish.md` (new) | DPL. It reaches the engine only through the `enth` CLI and the GR3 kit's files, and edits no Rust |
  | `enth-plugin`, `enth-cli` | CRE |
  | Create goldens | The lane that moves them lists each one: CRO and SEL (the objective and the selection), MSK through the coordinator (the free sets shrink), RCH (each adopted step) |
  | `Cargo.lock`, root manifests, `ml/uv.lock` | The coordinator only |
  | [r3.md](r3.md), [ml/README.md](../ml/README.md) | Each lane adds its own section; nobody edits another's |

- **Ownership crossings** are additive only and listed in the report.
- **Risks** (the note's §9 has the first 14, each with its mitigation):
  1. one sound with several labels (distortion against filter drive against OTT);
  2. the new structure heads learn "off" from the `ds1` half of the data;
  3. a warm start that generalises worse than scratch;
  4. forgetting layout 1's space;
  5. T1 unable to rank because seed noise is large;
  6. the intake's key on bass sounds, and the `rekey` skips it causes; the guard switches off on the same sounds, so the overshoot can survive on unpitched targets;
  7. a render dearer than estimated;
  8. a catalogue change on a frozen kind after F3m;
  9. single copies of the surviving parts;
  10. the 2080 Ti machine's availability;
  11. the held-out measures become the next thing tuned against. Rule 12 and a set of dev targets nobody tunes on are the guard;
  12. a larger free set makes the search worse. Rule 13, block-coordinate free sets and one A/B a step are the guard;
  13. the bank's embedding is time-pooled and rendered at one pitch, so it ranks moving basses poorly until a modulation feature joins it. Known, and not a reason to wait;
  14. two encodings of one parameter (the bins) drift apart. `encode` writes both from one value, and a test compares them;
  15. this plan is three times the first draft's size. The spine does not wait for RCH, and everything after S2b is outlined only;
  16. four lanes in a row edit `create/`. Each rebases on the one before, and create's bit-identity with every new switch off is in each acceptance row;
  17. the quality mode's evaluation is dear: a 15-minute run on 40 targets with three seeds and two arms is 60 machine-hours. EVD sizes a subset and uses render-count twins, and the gain table says how many targets stand behind each number;
  18. a GPU step makes results differ between machines. Rule 16 keeps the kept patch and its scores on the CPU, and the record replays the run;
  19. the partial twin is close enough to look right and too far to help: a gradient from the twin can point the wrong way on the real engine. DPL's fidelity checks come before its measurement, and every kept step is an engine render;
  20. quality gains do not carry over to flash, and flash later has to come well under 5 minutes. The gain table tracks it from the first A/B, and a speed phase follows S2b ([the outline](#after-s2b-outlines-not-plans)).

## After S2b: outlines, not plans

Nothing below is planned, sized or started. Each needs a ruling from [Your part](#your-part) first.

- **Motion terms (the report's row 7).** A wobble or growl is defined by periodic modulation, and an 85 ms pooled log-mel hides modulation above roughly 6 Hz. HOM builds the two candidate terms, an unpooled RMS-envelope cosine and a per-band modulation spectrum, as held-out measures. They enter the objective under a second new metric id only after F-obj and EVB show on wobble, growl and riddim targets that they help by `sound/1` and by ear. The evidence is mixed: listeners prefer spectrogram losses when timbre and envelope compete, and one study got 17 % worse with an envelope term. A `sound/2` refit rides with GR1's ratings (decision 22).
- **S2c, render-reward fine-tuning (row 8).** The only technique with two independent positive results on out-of-domain audio and no differentiable twin. It is a stage on the T3 model, not an S2b item, for three reasons: it needs a stochastic policy, which categorical heads give and regression heads do not; it renders inside the training loop, which breaks rule 7 on purpose and has to be costed on borrowed machines; and its reward must be the fixed objective, or it trains the overshoot into the weights. The rule to copy is a 5:3 mix of out-of-domain to in-domain targets: the one paper that tuned on real targets alone got worse in domain (decision 17).
- **Product behaviours (row 9).** A reach report per candidate, split into spectrum, envelope, movement and noisiness, with a "close, approximate, out of reach" verdict calibrated on our own renders; closeness and diversity controls among the candidates; "more like this" as a re-centred short search; refinement words as measured descriptor targets, where a step that changes nothing is never reported as success; a deterministic wavetable-extraction fallback into `wt`, written from general DSP knowledge; targets of two or three notes. No shipped product reports reach. These are UI and solver lanes after F-obj and RCH (decision 23).
- **Research bets (row 10).** An audio encoder trained on our own parameter and audio pairs as a re-rank or search distance (decision 15); a joint audio and patch embedding for retrieval; a two-layer token decoder (decision 16); an optional text-LLM proposer (decision 20).
- **Flash under 5 minutes, well under.** You said this will be needed later. Nothing in S2b works on speed; the gain table records what flash got for free. The known levers are unpublished or unmeasured here: stopping a render early once its partial distance already exceeds the branch's cut, low-rate screening, stage caching, and the model itself, whose measured value is the early renders.

### What a GPU and a 15-minute budget bring into reach

The report's out-of-reach table assumed a 1 s deterministic CPU budget. Under the quality mode with a GPU allowed, five rows move. "In reach" means an experiment could be run, not that one is planned (decision 27). Every row's cost to determinism is handled by rule 16.

| The report's row | Under quality mode with a GPU | What it would take | Cost to determinism |
| --- | --- | --- | --- |
| A larger proposer at inference: a flow, or an AutoSynth-sized decoder (25–57 M parameters, about 200 GFLOP) | **In reach** as an outside proposer whose starts compete in the same search. Seconds on a GPU | Training one: 40 M parameters at batch 128 is plausible in 11 GB but unmeasured, and the published ones saw 20–64 M distinct renders. Apache-2.0 reference code exists for the two reward-tuned systems; the flow papers publish none. A GPU runtime that is not in the plugin today | Its proposals vary by device; recorded as starts |
| Re-ranking finalists by CLAP or by our own learned embedding | **In reach,** and the cheapest: tens of clips, not thousands. About 0.6 s a clip on a CPU, so it does not strictly need a GPU | CLAP: a licence check of code and weights, and it gains about 3 points of agreement with listeners over MFCC. Our own encoder: an `ml/` experiment (decision 15); in domain it beat log-mel as a distance (MSS 9.48 against 15.86) and lost to it on wMFCC out of domain | Scores vary by device; recorded. The kept patch is still judged on the CPU |
| Far more renders | **In reach by time alone:** 10–15 minutes is about 110,000–170,000 renders, against the plateau near 1,000. No GPU involved; the engine renders on the CPU | RCH part 2 decides what they are spent on. Identical restarts are measured as wasted | None |
| Pretrained encoders | **In reach as teachers at training time,** not as the shipped encoder | The evidence is weak: frozen encoders were no better in two 2026 papers, and distillation helps most where data is scarce, which ours is not. Weights carry their training data's provenance | None at inference: the shipped model stays ours |
| Stem separation | **In reach as a helper outside the plugin** (decision 18) | MIT code exists; each checkpoint's licence has to be read. Separated stems are a new kind of damage, so they join the degraded test set first | Its output is the target clip; the clip's hash is in the record already |
| A differentiable twin of the engine | **Partly, as lane DPL's experiment:** the smooth parts only | The full twin stays out: a second engine to keep bit-compatible, and gradient refinement lost to CMA-ES on a realistic synth in the one published test | Rule 16 |
| An embedding distance inside the search loop, on every candidate | Possible by cost on a GPU, **but not before it has earned its place as a re-ranker.** It would then be the thing optimised, and rule 12 needs another judge | — | The search path would vary by device |

**Still out of reach,** and a GPU does not change why: renderer-free latent search as published (53 M parameters, no code, and little to gain when a render costs milliseconds); discrete diffusion at inference; an audio-LLM as comparator (near chance at comparing timbres) or a hosted model that hears the user's audio (privacy); any port from a GPL or AGPL synth or tool; faithful patches for arbitrary recordings, chords and free modular graphs, which nobody has solved.

## Deferred

Beyond S2b: `ladder`, `phaser`, `eq` and `delay` in the model (layout 3, with the caps question); a playable generator v2 with tempo in the phrase; tempo as a model input (feature set 2), which is also the point where an encoder swap is a fair experiment; stereo features; a window longer than 2 s; a modulation feature in the bank's embedding; the three candidates of phase-s2's outline (a variable-length kind, an envelope follower, a global distortion twin); MSEG points 9–16 and its loop points.

## Open checks

Not settled by the note or the report; each is owned by a lane or by you.

| Check | Owner | When |
| --- | --- | --- |
| Does today's `enth-datagen` reproduce a stored `ds1` shard's bytes at engine 0.4.0? If not, the frozen `3a573e1` binary renders `ds1` | TRE | F0b |
| The seed SD at T1, and whether T1 agrees with T2 | **T1's seed SD: 0.0012** (TRE's calibration, 2026-12-05); T1 against T2 stays TRN's | F0b; T2 |
| v0-b's loss on its training parts against dev: had it memorised? | TRE if it is still running, else TRN at T0 | F0b or T0 |
| What CRO ships of the report's five objective changes, and so what SEL and RCH part 1 still owe (CRO is also trying pinned pitch axes and a held-out checkpoint) | SEL, from CRO's report | CRO merged |
| The tie band's width: the render-to-render floor, or half the jitter scale | SEL, on dev pairs only | F-obj |
| Whether the held-out scoring's extra renders count against the budget | SEL | F-obj |
| The v1 bank file is gone from scratch. It rebuilds bit for bit in about 8 minutes, but only while the exclusion lists are unchanged | The coordinator, before DS2 moves the lists | Before F3m |
| What a format-2 bank entry holds: a quantised layout-2 row, or a spec a core crate can regenerate | BNK | Wave 3 |
| `ds2`'s real cost per candidate, plain and with the audibility renders | DS2 (`ds2 bench`) | Before F3m |
| The `rekey` and `quiet` skip rates on S2a sounds | DS2 | Before F3m |
| Whether an unrouted `mseg1` that is on keeps template 1 bit-identical, or it must start off | PRI | F1b |
| `lfo.phase` as a four-way choice or as a sine and cosine pair | LAY | F2b |
| The third bin group: `wt1.pm_index`, an old oscillator's `semi`, or none | LAY, the judge | F2b, F3m |
| The mask of a route cell that ends on a module that is off: a loss on "absent", or none | LAY, the judge | F3m |
| How long a shape may be before the 2 s window hides it | MSK | F1b |
| The pad's four copied masks against `encode` | LAY's test | F2b |
| Whether two decoder layers would be enough for about 60 discrete tokens (no published decoder has fewer than 12) | Nobody in S2b; decision 16 | Layout 3 |
| How the 1660 Ti machine's 22 parts would reach the 2080 Ti machine, if ever wanted (the transfer speed is unmeasured; rendering again is 56 minutes) | TRE | Only if asked |
| The quality mode's evaluation budget: how many targets and seeds a 15-minute run can afford, and on which machine | EVD | Wave 1 |
| Where the twin's source signals come from without an engine change: a render of the patch with its filter and envelopes neutralised, or something else | DPL | Wave 1 |
| Which GPU DPL and a later GPU step may assume on a friend's machine, if any | DPL's verdict; decision 26 | After DPL |
| The twenty-seven defaults above; silence means the defaults | You | Any time |
