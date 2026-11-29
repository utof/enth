# Phase S2b — the data freeze for the next model (draft)

> **Draft for the owner, written by lane S2B on 2026-11-30. Not yet agreed.** Nothing here is built. The research note behind it is [`_local/research/2026-11-30-00-s2b-research-note.md`](../_local/research/2026-11-30-00-s2b-research-note.md); its numbers win where this page rounds them. Work may proceed on the defaults in [Your part](#your-part) until you steer.

**Goal: a model that proposes S2a sounds, trained on data frozen once.** S2a's eleven modules shipped on 2026-11-29 ([s2a-gates.md](s2a-gates.md)), and the shipped model, propose v0-b, knows only the P1 modules. S2b freezes what the next model learns from: **template 1**, the **`ds2` sampler** with its draw table ("generator 2"), the **mask and label rules** for the new modules, and **layout 2**, which is layout 1's 102 entries followed by about 185 appended ones. The old `ds1` samples are padded instead of re-rendered, new structure is rendered in one night, and v0-b warm-starts the wider head. Then the tiered loop runs: T1 proxies, a T2 confirmation, a T3 ship ([ml/README.md](../ml/README.md#fast-loop-minutes-to-an-hour-not-hours-lane-ftl)). Its gate GS2b is [below](#the-gs2b-checks).

Size: **about 15–27 agent-hours** and **about 9–12 GPU-hours** over several idle windows, plus one render night. Critical path: PRI + MSK → LAY → DS2 → the F3m judge → the render night → T1 → T2 → T3, about 8.5–14.5 agent-hours. Only CRE and INT-S2b are heavy builds.

**Status (2026-11-30): a draft; nothing is built.** S2a is merged and the engine is 0.4.0. No engine change is on this plan's path.

New in S2b: `enth-challenge` gains a second draw table and template and mask rules for S2a's kinds; `enth-solver` gains layout 2 beside layout 1; `tools/datagen` gains `ds2`; `ml/` learns to read a layout from its data and to warm-start. No new crate, so no layer change. **Nothing that exists changes:** the generator-v1 golden, `layout-v1.txt`, every fixture and v0-b's loading stay as they are.

## What the research changed

Lanes should read these before the tables. The note has the evidence.

**The layout**

- **One template cannot hold all eleven kinds.** The caps are 4 generators, 4 voice effects, 4 effects and 8 modulators, and template 0 uses 3, 1, 2 and 4 of them. Layout 2 covers **seven kinds**: `wt`, `dist`, `comb`, `formant`, `ott`, `chorus` and `mseg`. `ladder`, `phaser`, `eq` and `delay` wait for layout 3.
- **Layout 2 is about 287 wide.** That fits the model file's cap of 2²² parameters ([r3.md](r3.md#budgets)) with room for about 200 more columns.
- **The model hears a mono clip of 2 s and is not told the tempo.** So stereo-only parameters stay out, and every `sync` and `beats` key stays out: the sampler renders unsynced, at speeds that often sit on a tempo grid, and the model predicts Hz and milliseconds.
- **The MSEG is labelled with 8 of its 16 points,** and `points` says how many are live.

**The data**

- **Only 1.10 M `ds1` samples still exist.** isaac's old system drive held the 2.07 M that trained v0-b. Parts 101–107 (0.43 M) survive on its `E:` drive; the desktop holds parts 201–222 (0.67 M). Any lost part can be rendered again from its seed in about 5 minutes on isaac.
- **Relabelling is a pad.** A `ds1` sample's layout-2 row is its layout-1 row plus a constant. Rust writes that constant and tests it; the loader applies it as it reads. No shard is rewritten.
- **S2b needs a sampler, not a playable generator.** `ds2` and its draw table are enough to train. Recreate challenges with S2a modules need tempo in the phrase, the challenge view and fingerprints ([dsp/lfo.md](dsp/lfo.md#proposal-for-s2b-where-tempo-enters-a-challenges-render-spec)), and are deferred.

**The training side**

- **Python pins layout 1.** `ml/enth_ml/model/layout.py` holds `WIDTH = 102` and the offsets as constants, and there is no `--init-from`.
- **isaac's training environment is gone,** and v0-b's training checkpoint exists in one scratch folder on the laptop.
- **The T1 calibration never ran,** so seed-to-seed noise is still unknown and every T1 verdict is provisional until it does.

## The S2b rules

1. **Layout 1 is a prefix.** Layout 2's first 102 entries are layout 1's, byte for byte in the canonical text. Nothing may change a field layout 1 reads ([r3.md](r3.md#the-layout-hash-the-catalogue-hash)).
2. **Template 1 is template 0 plus modules that are off.** With them off it renders template 0's bits. Every value of a module template 0 has is unchanged.
3. **The label space is what the sampler draws.** A parameter the sampler never draws stays at the template's value and has no entry.
4. **One sound, one label.** A gauge is fixed, not labelled: `wt.pm` at 100, a PM route's depth at 100, `formant.shift` at 0, `comb.keytrack` at 100, `ott.input` and `output` at 0 dB.
5. **Render what you label,** as `ds1` does: the patch is canonicalised under its phrase before it is rendered.
6. **Python never computes a feature or a label** ([ml/README.md](../ml/README.md#the-ml-rules)). The pad for old shards is a table Rust writes.
7. **Renders run before training, never beside it,** and only at night (phase-s2's D8).
8. **Both arms of a comparison** run on one machine with paired seeds, data order and dev samples, on an idle GPU.
9. **Held-out hygiene.** Report 04's ten sketches join the exclusion lists before any `ds2` run. Tuning happens on dev only.
10. **After F3m, the seven kinds' catalogue rows that layout 2 reads are frozen,** as F1 froze P1's: a range, scale, unit, item list or template value changes only with layout 3.

## Freezes

| Freeze | What is merged | Gate before the fan-out |
| --- | --- | --- |
| **F0b** | TRE: the inventory, the backup, the environment on isaac, the T1 calibration | v0-b's checkpoints exist in two places; `train smoke` passes on isaac; one `ds1` shard re-rendered from its seed matches its stored SHA-256, or the report says which build must render `ds1`; the seed SD is written down |
| **F1b** | PRI and MSK: template 1, the priors v2 table and its pin, the mask rules | Template 1 with its new modules off renders template 0's bits on every golden phrase; the generator-v1 golden and every v1 mask unchanged; the Done-means gate green ([AGENTS.md](../AGENTS.md#done-means)) |
| **F2b** | LAY: layout 2, `layout-v2.txt`, encode and decode, the pad | The first 102 entry lines of `layout-v2.txt` equal `layout-v1.txt`'s; the pad equals `encode` on regenerated `ds1` samples; `layout-v1.txt` unchanged and v0-b still loads |
| **F3m** | DS2: the `ds2` sampler, pinned, with `ds2 bench`'s numbers | **A judge agent** reviews F1b, F2b and DS2 together **before any overnight render**, because a wrong label rule costs a night and a layout. Named checks: the three of [phase-s2.md](phase-s2.md#freezes)'s F3m row; one sound, one label (rule 4) for every appended entry; the skip rates by code; the exclusion lists hold the ten sketches. Then F3J closes the must-fix items |

After **F3m** a change to a draw is `ds2` version 2, and a change to a label rule is layout 3.

## Lanes

Sizes are agent-hours and this plan's estimates. H = heavy local build, L = light.

**The spine**

| Lane | Owns | Depends on | Size | H/L |
| --- | --- | --- | --- | --- |
| **DOCS-S2b** | This page; the S2b rows of [roadmap.md](roadmap.md) and [README.md](README.md) | The note | 0.5–1 | L |
| **TRE** Training environment (→ F0b) | The backup of v0-b's checkpoints; `~/utof/enth-train` on isaac (venv, tools, wrappers that obey the pause switch and write the heartbeat); parts 101–107 copied from `E:` to the WSL disk; the `ds1` reproduction check; the T1 calibration; the runbook rows in [ml/README.md](../ml/README.md#running-it-on-the-training-machines) | Nothing | 1–2, plus 0.75 GPU-hours | L |
| **PRI** Priors and template (→ F1b) | `random/starter-v2.patch.json` (template 1), the priors v2 table, `random/catalogue-v2.txt` and its pin test. **Decides** the final list of drawn parameters, their ranges and the per-kind rates | Nothing | 1.5–2.5 | L |
| **MSK** Mask rules (→ F1b) | `random/mask.rs`: the rules for the seven kinds (a module that is off, a silent `wt` that feeds an audio route, mode-dependent parameters, MSEG points beyond `points`, an unrouted modulator) | Nothing | 1–1.5 | L |
| **LAY** Layout 2 (→ F2b) | `propose/decode.rs` (`build(2, 2, 1)`, encode, decode, canonicalise, the audio-route segment), `layout-v2.txt`, the pad table, [r3.md](r3.md#the-model-contract-f3s)'s layout-2 section | F1b | 2–3.5 | L |
| **DS2** The sampler (→ F3m) | `tools/datagen/src/ds2/`: the mixture, grid speeds, anchors, the audibility flag, `ds2 gen`, `bench`, `show`, `anchors`, `audit`; the manifest; the exclusion entries for the sketches | F2b | 2–3.5 | L |
| **F3J** The judge's findings | Its must-fix items, in the files they name | PRI, MSK, LAY, DS2 | 0.5–1.5 | L, judge model |

**Training**

| Lane | Owns | Depends on | Size | H/L |
| --- | --- | --- | --- | --- |
| **MLW** Warm start | `ml/`: the layout read from the shard manifest (no behaviour change for layout 1), `--init-from` with a name-based mapper, the pad at load, a loader that mixes `ds1` and `ds2` parts, the loss and metrics per appended segment, the wider LFO swap, export for layout 2 | F2b (the manifest's layout block) | 2–3.5 | L |
| **RND** The render night | `produce` for `ds1` parts 108–117 and for `ds2`, on isaac | F3m and F3J | 0.5, plus one night | L |
| **TRN** The tiers | T0, the T1 pairs, T2, T3; the decision log; the model card | MLW, RND, F0b | 2–3, plus 8–11 GPU-hours | L |

**Integration**

| Lane | Owns | Depends on | Size | H/L |
| --- | --- | --- | --- | --- |
| **CRE** Create reads layout 2 | A layout-2 model's proposals in create, the plugin and the CLI; "model layout 2" in `enth.create/1`; the GR3 kit's arms; `enth-model-check` | F2b; a T0 export to test with | 1–2 | **H** |
| **INT-S2b** S2b ships | The full gate, the GS2b table, the owner sheet, the model file beside v0-b | Everything | 1–2 | **H** |
| **ENG2** (optional, not on the data path) | Owner decisions 2, 3 and 6 of [owner sheet 8](s2a-owner.md#4-eight-open-decisions-15-min-of-reading): the global one-shot LFO's restart, chain depth, a tempo field in golden cases | Your answers | 1.5–3 | L |

**Totals:** about 15–27 agent-hours without ENG2: the spine 8.5–15.5, training 4.5–7, integration 2–4.

## What layout 2 holds (proposal; LAY fixes it at F2b)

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
| **Width** | **102** | **185, so 287** |

The note lists every entry, what stays at the template's value, and the mask rules ([§3 and §4](../_local/research/2026-11-30-00-s2b-research-note.md)).

## The data

| What | Samples kept | isaac, 16 threads | Disk |
| --- | --- | --- | --- |
| `ds1` parts 101–107, on isaac's `E:` | 0.43 M | none | 20 GB, there |
| `ds1` parts 108–117, rendered again from their seeds | 0.61 M | 0.9 h | 29 GB |
| `ds2` train | 1.0 M | 1.7 h, or 4.3 h with the audibility renders (estimates until `ds2 bench`) | about 52 GB |
| `ds2` dev | 9 k | minutes | 0.5 GB |
| **One night** | **2.0 M** | **2.6–5.2 h** | **about 102 GB** |

- isaac's WSL disk has 639 GB free. The desktop's `D:` has 25 GB free, so it takes no new data; its 22 parts stay as a T1 fallback for its 1660 Ti. The laptop renders nothing.
- `ds2`'s mixture: 60 % priors v2, 25 % perturbed anchors (the 11 of `ds1` plus the four S2a create templates), 15 % uniform over safe ranges. 40 % of its keys are in the bass register (MIDI 24–48).

## Waves

**Slots.** S2b is light: it fits beside phase 4's lanes, with at most four light lanes building at once, shared with them. CRE and INT-S2b take the one heavy slot. Training takes no local slot.

| Wave | Heavy | Light | Starts when |
| --- | --- | --- | --- |
| 0 | — | DOCS-S2b, TRE | This page is merged |
| 1 | — | PRI, MSK (→ F1b) | Now; they do not wait for TRE |
| 2 | — | LAY (→ F2b); MLW's refactor, which needs no layout 2 | F1b |
| 3 | — | DS2 (→ F3m); MLW's warm start | F2b |
| 4 | — | The judge, then F3J | DS2 reports |
| 5 | CRE | RND (one night on isaac); TRN's T0 and T1 pairs | F3J; F0b; an idle GPU |
| 6 | INT-S2b | TRN's T2, then T3 | T1's winner |

- **Critical path:** PRI + MSK (1.5–2.5) → LAY (2–3.5) → DS2 (2–3.5) → F3J (0.5–1.5) → RND (0.5) → TRN (2–3), about 8.5–14.5 agent-hours, plus the render night and the GPU windows. TRE (1–2) runs beside it and must finish before T1.
- **The GPU sets the end date.** isaac is borrowed and shared with your other projects' jobs, so the T1 pairs spread over whatever idle windows appear.

## Acceptance per lane

Each lane stops at its own criteria and reports against them.

| Lane | Acceptance |
| --- | --- |
| **DOCS-S2b** | Every relative link and anchor it wrote resolves |
| **TRE** | The F0b row. Nothing of ours outside `~/utof/` and `E:\utof\` on isaac; the pause switch checked before every use; the calibration's `compare` output saved with the runs |
| **PRI** | Template 1 loads and validates inside today's caps; with its new modules off it renders template 0's bits; `catalogue-v2.txt` pinned; generator v1's golden unchanged; each drawn parameter has a range, a prior and a reason |
| **MSK** | Every v1 mask unchanged (the generator-v1 golden and a proptest over v1 codes); each new rule has a test that renders the patch with the masked parameter moved and hears no difference; the growl template's free axes are counted before and after |
| **LAY** | The F2b row; `decode(encode(p))` gives `p` back under the sample's phrase for 1,000 `ds2`-style patches; a non-finite row is dropped; the LFO swap listed with its new indices; `the_v2_layout_is_pinned` |
| **DS2** | Any worker count writes the same bytes; `r3/` and `s2/` streams are disjoint; `ds2 bench` reports candidates per second, CPU by stage, kept by source and skips by code; `ds2 anchors` reports how far projection moves each anchor; `ds2 audit` reports the share of inaudible structure labels; `exclude check` passes with the sketches listed |
| **F3J** | Every must-fix closed, with the judge's sign-off |
| **MLW** | Layout 1 trains bit for bit as before (the existing tests); a warm-started model's first 102 outputs equal v0-b's on the dev inputs before its first step; `run.json` records what was copied; a padded `ds1` batch equals what `encode` under layout 2 gives (through Rust's test file); `train smoke` passes on layout 2 |
| **RND** | Every part's manifest verified (`shards verify`); the render ran alone on the machine; the heartbeat was written and the pause switch obeyed |
| **TRN** | The decision log has one row per pair (tier, knob, delta, CI, verdict); T2 includes warm against scratch; the model card states the data, the recipe and both dev sets |
| **CRE** | A layout-2 model's proposals decode and compete in create; v0-b still loads and create with it is bit-identical; the create result records the layout |
| **INT-S2b** | The full gate; the GS2b table filled; the owner sheet written |

## The GS2b checks

Proposed; you set the criteria.

| Check | How | Who | When |
| --- | --- | --- | --- |
| Nothing moved | The generator-v1 golden, `layout-v1.txt`, every fixture and golden unchanged; v0-b loads and create with it is bit-identical | PRI, MSK, LAY, INT-S2b | Each merge |
| The prefix | Layout 2's first 102 entries equal layout 1's; template 1 with the new modules off renders template 0's bits | LAY, PRI | F1b, F2b |
| The old space is kept | Old-dev best-of-8 no worse than v0-b's by more than `compare`'s threshold | TRN | T2, T3 |
| Create does not get worse | The 30 GR3 dev targets at 250, 500 and 4,000 renders against v0-b | TRN, CRE | T2, T3 |
| S2a sounds are reached | On the S2a sketch targets, at least as many passes as the templates alone (5 of 10 today, [s2a-templates.md](s2a-templates.md#the-ten-sketch-coverage-count)) | TRN | T3 |
| The file | The model loads, its 20-input golden is pinned, parity with PyTorch on the dev set | TRN, CRE | T3 |

## Your part

| # | Decision | Default if you don't answer | When |
| --- | --- | --- | --- |
| 1 | How wide layout 2 is: seven kinds inside today's caps, or all eleven with the caps raised | Seven kinds; the other four with layout 3 | Before F1b |
| 2 | Which effect takes the last slot: `chorus`, `phaser`, `eq` or `delay` | `chorus` | Before F1b |
| 3 | The voice-effect order in template 1 | `filter1` → `comb1` → `formant1` → `dist1` | Before F1b |
| 4 | Tempo: render unsynced on a tempo grid and predict Hz, or put the tempo into the model's input (a new feature set) | Unsynced, predict Hz; snapping to the host's tempo is a later editor action | Before F1b |
| 5 | A playable generator v2 inside S2b | No: the sampler and its draw table only | Before F1b |
| 6 | The three S2b candidates of [phase-s2.md](phase-s2.md#s2b-outline) and owner decisions 2, 3 and 6 | Not on the data path; lane ENG2 after your S2a sitting; they reach the model with layout 3 | Any time |
| 7 | The lost 1.64 M `ds1` samples | Render ten parts again (0.9 h); leave the rest | Before the render night |
| 8 | The audibility check on new structure labels, at about 2.5 times the render time | Yes, for `ds2` only | Before F3m |
| 9 | The ship rule (the GS2b table) | As proposed | Before T3 |
| 10 | isaac: the environment under `~/utof/enth-train`, about 110 GB of data on its WSL disk, training on an idle GPU only, v0-b's checkpoints backed up to `E:\utof\enth-train\` | Yes | Before TRE |
| 11 | Freeze before or after your S2a sitting ([owner sheet 8](s2a-owner.md)). After F3m, a range or default you want changed on one of the seven kinds means layout 3 | Before: S2b does not wait | Before F3m |

Sittings, this plan's estimate: reading this page and the note's summary, 15 minutes; the owner sheet after T3 (the new model in the plugin's Create view on your own sounds), about 30 minutes.

Until you say otherwise: **seven kinds inside today's caps, `chorus` in the last slot, distortion last in the voice chain, no tempo in the data, a sampler and no playable generator, ten `ds1` parts rendered again, the audibility check on, and the freeze does not wait for your S2a sitting.**

## Rules for every lane

- Branch from the latest freeze, and write only the files your lane owns. Report against your acceptance criteria when you stop.
- **Privacy.** Never put your email, name or other personal details in any request, header, URL or payload; use `enth-research/0.1`. **Web etiquette:** read `robots.txt` and the site's terms before a scripted fetch.
- **Borrowed machines.** Check the pause switch before every use and stop within about 10 s if it appears; never lift a pause. On isaac, everything of ours lives under `~/utof/` and `E:\utof\`. Never use a machine that is more than 80 % busy, never a GPU that is not idle, and never `viktor`.
- **The ML rules** of [ml/README.md](../ml/README.md#the-ml-rules) bind every lane that writes in `ml/`: no shipped Python, MIT or Apache code only, features and labels from Rust, logs local.
- **A two-tier gate, judged by exit status only:** `scripts/gate.sh lane <worktree>` before a lane reports, `gate.sh full` before a merge. A Python-only lane runs `ml/`'s own tests instead. A docs-only lane checks its links and anchors.
- **Never play audio,** and no windows on the real display.
- **Merge hotspots are defused up front.**

  | Hotspot | Who edits it |
  | --- | --- |
  | `random/` (generator v1), `catalogue-v1.txt`, `starter-v1.patch.json`, `layout-v1.txt` | Nobody; frozen |
  | `random/mask.rs` | MSK only. New arms for S2a kinds; no v1 rule moves |
  | `random/starter-v2.patch.json`, `catalogue-v2.txt`, the priors v2 table | PRI until F1b, then through the coordinator |
  | `propose/decode.rs`, `layout-v2.txt` | LAY. `pack.rs`, `ops.rs` and `net.rs` are not touched: format 1 and op set 1 hold layout 2 as they are |
  | `tools/datagen/src/ds1/`, `ds1.rs` | Nobody; `ds1` v1 is frozen. DS2 writes `ds2/` beside it |
  | `content/gr3/` exclusion lists | DS2 adds the sketches' entries; the lists' hash moves on purpose, once |
  | `ml/enth_ml/model/layout.py`, `net.py`, `train/` | MLW |
  | `enth-solver/src/create/`, `enth-plugin`, `enth-cli` | CRE |
  | Create goldens that start from an S2a template | The coordinator updates them on purpose after MSK (the free sets shrink) |
  | `Cargo.lock`, root manifests, `ml/uv.lock` | The coordinator only |
  | [r3.md](r3.md), [ml/README.md](../ml/README.md) | Each lane adds its own section; nobody edits another's |

- **Ownership crossings** are additive only and listed in the report.
- **Risks** (the note's §9 has all 14, each with its mitigation):
  1. one sound with several labels (distortion against filter drive against OTT);
  2. the new structure heads learn "off" from the `ds1` half of the data;
  3. a warm start that generalises worse than scratch;
  4. forgetting layout 1's space;
  5. T1 unable to rank because seed noise is large;
  6. the intake's key on bass sounds, and the `rekey` skips it causes;
  7. a render dearer than estimated;
  8. a catalogue change on a frozen kind after F3m;
  9. single copies of v0-b's checkpoint and the surviving parts;
  10. isaac's availability.

## Deferred

Beyond S2b: `ladder`, `phaser`, `eq` and `delay` in the model (layout 3, with the caps question); a playable generator v2 with tempo in the phrase; tempo as a model input (feature set 2); stereo features; a window longer than 2 s; a k-NN bank in layout-2 space; the three candidates of phase-s2's outline (a variable-length kind, an envelope follower, a global distortion twin); MSEG points 9–16 and its loop points.

## Open checks

Not settled by the note; each is owned by a lane or by you.

| Check | Owner | When |
| --- | --- | --- |
| Does today's `enth-datagen` reproduce a stored `ds1` shard's bytes at engine 0.4.0? If not, the frozen `3a573e1` binary renders `ds1` | TRE | F0b |
| The seed SD at T1, and whether T1 agrees with T2 | TRE, then TRN | F0b; T2 |
| `ds2`'s real cost per candidate, plain and with the audibility renders | DS2 (`ds2 bench`) | Before F3m |
| The `rekey` and `quiet` skip rates on S2a sounds | DS2 | Before F3m |
| Whether an unrouted `mseg1` that is on keeps template 1 bit-identical, or it must start off | PRI | F1b |
| `lfo.phase` as a four-way choice or as a sine and cosine pair | LAY | F2b |
| The mask of a route cell that ends on a module that is off: a loss on "absent", or none | LAY, the judge | F3m |
| How long a shape may be before the 2 s window hides it | MSK | F1b |
| The pad's four copied masks against `encode` | LAY's test | F2b |
| How the desktop's 22 parts would reach isaac, if ever wanted (the transfer speed is unmeasured; rendering again is 56 minutes) | TRE | Only if asked |
| The eleven defaults above; silence means the defaults | You | Any time |
