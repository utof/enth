# content/s2b-eval: the S2b evaluation sets

Every sound-to-patch change of S2b is measured on the sets in this folder ([docs/s2b-eval.md](../../docs/s2b-eval.md) is the design; [docs/phase-s2b.md](../../docs/phase-s2b.md) is the plan). Lane EVD wrote them on 2026-11-30, before any S2b run. Nothing here is trained on, and nothing here is a GR3 target: `content/gr3/` stays as it is.

## The files

| File | Holds |
| --- | --- |
| `sets.toml` | Every target: a generator-v1 code, or a patch file with a performance. Never audio. Also the rules that drew them, the quality core, the quick look, the ds2 half's rule (filled by amendment 1) and the two empty slots |
| `pairs/` | Byte copies of the 22 patch files behind lane TPL's 23 S2a dev pairs, so a later retune of a sketch or a preset candidate never moves a target |
| `bass/` | The bass held-out set: 30 base recipes, each as a wet and a dry file |
| `ds2/` | The ds2 half (amendment 1): 100 patch files, `sd-d-001` … `sd-d-060` and `sd-t-001` … `sd-t-040`, each a `ds2` sample's canonical patch |
| `exclude-s2b.txt` | The entries GR3's exclusion lists must gain before any `ds2` or bank run. **One file for lanes DS2 and BNK,** in `content/gr3/exclude-synth.txt`'s grammar |
| `hashes.txt` | The SHA-256 of every frozen file above (`sha256sum -c` format, paths relative to this folder) |
| `check.py` | The check: recomputes the hashes and re-derives every rule. Standard library only |
| `select_gen.py` | The tool that drew the generator half; `check.py --reselect` runs it again |
| `select_ds2.py` | The tool that drew the ds2 half from `enth-datagen ds2 show` and `ds2 near`; `select_ds2.py --check` (or `check.py --datagen`) runs it again and compares the bytes |
| `mk_bass.py` | The record of how the bass files were written. Not run again: the files are the frozen targets |
| `power.py` | The power tables of the design, from the tests `gr3-report` uses |
| `runs.jsonl` | Every test-half run, appended and never rewritten. Lane EVB's kit creates it with the first one. Not in `hashes.txt`: it grows |

`quality-budgets.toml` (each quality-core target's render budget) is lane EVB's and has no row yet for the ds2 targets of the cores. See [What is not filled yet](#what-is-not-filled-yet).

## The sets

| Set | Split | Size | What a target is | Rule |
| --- | --- | --- | --- | --- |
| `pairs` | tune | 23 | Lane TPL's S2a dev pairs: 12 sketches, 3 renders of 2 anchor presets, 8 hold-out patches | [docs/s2a-templates.md](../../docs/s2a-templates.md#protocol-fixed-before-the-first-template-result), copied byte for byte |
| `bass` | dev 30, test 30 | 60 | A bass patch at a key in MIDI 28–43: 10 families × 3 base recipes × wet and dry | `sets.toml`, `[bass]` |
| `synth-gen` | dev 60, test 40 | 100 | A generator-v1 code of level 2–5, one held note | `sets.toml`, `[generator]` |
| `synth-ds2` | dev 60, test 40 | 100 (amendment 1) | A `ds2` sample with audible S2a structure, from the streams `s2/eval/dev` and `s2/eval/test`: its canonical patch and its one note | `sets.toml`, `[ds2]` |
| Slots | test | 0 of 20 + 40 | The owner's licensed bass one-shots; hand-made presets of other synths as audio | `sets.toml`, `[slots]` |

GR3's 30 dev targets are the second tuning set. They stay in `content/gr3/synth.toml` and are not copied.

**The three splits.**

- **tune** is spent: a knob is swept there. Lane TPL tuned the templates on the pairs, and lanes CRO and SEL tune the objective on them.
- **dev** decides adoption: one setting, fixed on the tuning sets, takes its A/B there. Nobody sweeps on dev.
- **test** is sealed: it is read once, at T3, for the GS2b table.

**The bass set.** Three base recipes for each of report 04's ten bass families (sub, wobble, reese, growl, metallic FM, riddim, vowel, screech and laser, foghorn, neuro), written from that report's descriptions. No recipe is one of the ten sketches, the four S2a create templates or TPL's hold-out patches. Each base has a **wet** file (a `dist`, an `ott` or both, as its family uses them) and a **dry** file, which is the wet one with every `dist` and `ott` module removed. The keys, the split and the dry twins follow hash rules that `check.py` re-derives. A wet and a dry render share a recipe, so intervals resample the 30 bases, not the 60 renders.

**The generator half** is drawn inside GR3's seed block, in two sub-blocks GR3 does not use (`7703…` and `7704…`). No training set, bank or prior has ever drawn a seed there, so these targets were held out of `ds1` and the v1 bank before they existed. Two-note phrases are skipped: create hears and plays one note, and GR3 keeps that stratum.

## The freeze

- **Frozen on 2026-11-30, before any S2b run.** `hashes.txt` pins every frozen file. An entry changes only through a new set version beside this one, and the old version stays.
- **One amendment is allowed, before the first test run.** It fills what a tool has to fill and changes nothing else:
  - the ds2 half: 100 `[[target]]` entries with their files under `ds2/`, and `[ds2] status`;
  - the slots a ruling fills (decisions 21 and E3), with each clip's SHA-256, licence and source;
  - the near-duplicate screen's result (below): a `near` field on a dev target, a `status = "dropped"` on a test target.

  Its commit changes only those entries and `hashes.txt`, says "S2b-eval amendment 1" in its message, and is recorded in a line at the end of this README.
- **The near-duplicate screen.** The generator targets' seeds were never drawn, but a `ds1` sample or a v1 bank entry with another seed can still sit within one just-noticeable step of one. Before the test half is read, `enth-datagen exclude check` screens the surviving `ds1` parts and `cargo xtask bank check` screens the bank against the amended lists. A dev target with a hit stays and is flagged. A test target with a hit is dropped and not replaced.
- **Tuning happens on tune only; adoption on dev only.** No setting, threshold or prior is chosen on a test target, and no test target is run through create before the read.
- **A test run needs a clean tree** and is appended to `runs.jsonl`, whatever it showed. A test run never includes an unfilled item.
- **The repository is public, so "sealed" is a rule and a log, not a secret.** The kit refuses, the log shows, and a reviewer can count the reads.
- **A tool that regenerates stored patches skips this folder,** as it must skip `content/gr3/`. The files are compared byte for byte. A patch-format migration of a target is a new set version.

## Checking the freeze

```sh
python3 content/s2b-eval/check.py                        # offline, a second: exit 0 = every check passes
python3 content/s2b-eval/check.py --enth <enth build>    # also re-derives all 100 codes and fingerprints
python3 content/s2b-eval/check.py --enth <build> --reselect   # and re-runs the seed selection (minutes)
python3 content/s2b-eval/check.py --datagen <enth-datagen release build>   # also re-selects the ds2 half and compares the bytes (2 minutes)
sha256sum -c hashes.txt                                  # the hashes alone (run inside this folder)
python3 content/s2b-eval/power.py [--check]              # the power tables; --check tests its hand values
```

`check.py` re-derives, from the files themselves:

- each seed from its formula and each code from code v1;
- the bass keys, the split, the treatments, and each dry file from its wet one;
- the quality cores and the quick look from their hash rules;
- the ds2 half: the ids in order, one file each, half of each split in the bass register, an S2a kind on in every file, and that `exclude-s2b.txt` gained no line for it;
- the sizes, and that the ids are unique;
- that no target is a GR3 target: by id, seed, code, fingerprint, file hash, stem and preset name, against `synth.toml`, the exclusion list and the preset copies as they are today;
- that `exclude-s2b.txt` lists every target that must be excluded, repeats no entry GR3's list already has, and lists no training anchor.

## For lanes DS2 and BNK

1. **Read `exclude-s2b.txt` with the three GR3 lists,** or append its lines to `content/gr3/exclude-synth.txt`. It uses that list's entry types only. The lists' hash moves once, and `content/gr3/hashes.txt`'s line for the list moves with it.
2. **`s2/eval/*` is listed as a stream.** The sampler refuses to draw it for training, for dev loss or for a bank. It is drawn only to make the targets, the way `ds1` draws `r3/test`.
3. **Near duplicates need the targets, not the list.** `sets.toml` names every file and performance. Put each target that layout 2 can express into the near index, with the generator codes. A bank drops an entry whose render is near any target's, rendered at the bank's reference performance.
4. **Two anchors are not on the list:** `wobble-machine` and `warm-reese`. They are GR3 anchor-half presets, and both samplers perturb them.
5. **The ds2 half does not move the lists again.** Its stream and its folder are listed already.

## What is not filled yet

| What | The tool that fills it | Who | When |
| --- | --- | --- | --- |
| ~~The ds2 half: 60 dev and 40 test targets~~ | **Filled by amendment 1** (below): `select_ds2.py` over `enth-datagen ds2 show` and `ds2 near`, under `[ds2] selection` | EVS | Done, 2026-12-05 |
| `quality-budgets.toml` rows for the ds2 targets of the cores (16 `sd-d-*` ids of Q48, 8 of them in Q24) | `cargo xtask gr3-run --s2b-budgets --from` the baseline's seed-1 flash records, which must now include `synth-ds2` | Whoever runs `base0` on the 60 new dev targets | Before the first Q24 or Q48 run: until then the kit refuses those tiers by naming the first id without a row |
| The near-duplicate screen of the training data against the ds2 targets | `enth-datagen exclude check` on every `ds2` part and `exclude screen` on every `ds1` part, with this folder as amended | A lane with the render night's data | Before the test read |
| `quality-budgets.toml`: each quality-core target's render budget | The kit, from the baseline arm's 4,000-render run (`[quality] budget_rule`) | EVB | With the first baseline run |
| The near-duplicate screen | `enth-datagen exclude check` and `cargo xtask bank check` under the amended lists | DS2, BNK | Before the test read |
| The slot `real-01` … `real-20` | The owner's files, hashed with `sha256sum` | The owner (decision 21) | Before the test read |
| The slot `other-01` … `other-40` | A picker over NSynth's test split, by hash | EVB, after the owner's OK (decision E3) | Before the test read |

## Licence notes (read at the source on 2026-11-30)

| Item | Licence | Use here |
| --- | --- | --- |
| Every patch file in `pairs/` and `bass/` | The project's own (MIT) | Targets |
| NSynth (Engel et al., 2017) | CC BY 4.0, as its dataset page states. 4,096 test notes, four seconds each, 16 kHz mono. Its instruments come from commercial sample libraries, and the test split's do not overlap the training split's | The default source for the other-synth slot. **Nothing is fetched** until the owner says so; the attribution goes in this table |

No audio is committed, and the root `.gitignore` excludes `*.wav`.

## Amendments

**Amendment 1 (lane EVS, 2026-12-05, commit `6608479`): the ds2 half.** Before any test run (`runs.jsonl` does not exist).

- **What it changed:** `sets.toml` gained 100 `[[target]]` entries (`sd-d-001` … `sd-d-060`, `sd-t-001` … `sd-t-040`) after a marker line, a `[ds2.skipped]` table, and `[ds2] status = "filled"`; `ds2/` gained the 100 patch files; `hashes.txt` gained their 100 lines and a new line for `sets.toml`. No existing entry, no other hash and no line of `exclude-s2b.txt` moved. The two slots stay empty.
- **The tool:** `select_ds2.py` (commit `c23e517`) runs `[ds2] selection` over `enth-datagen ds2 show --stream s2/eval/<split> --seed 1 --json` and asks `enth-datagen ds2 near` which candidates are within one step of an accepted target. It reached index 123 of the dev stream and index 86 of the test stream.
- **Hashes:** `sets.toml` is now `3698b9b49a890a1725450d92d81b5dbfa3f07812e3bdaa66731f6040866728b9` (it was `e76a35db…`); each file's SHA-256 is in its entry and in `hashes.txt`.
- **What was drawn:** dev 30 bass and 30 above, test 20 and 20. By mixture source, dev 35 `v2`, 20 `uniform`, 5 `preset`; test 27, 10, 3. No candidate was within one step of an accepted target or of another target of the file.
- **Re-run:** `python3 content/s2b-eval/select_ds2.py --datagen <enth-datagen release build> --check` selects again and compares the entries and the 100 files byte for byte (exit 0; 80 seconds on three laptop threads). It judges the draws against `sets.toml` without its `synth-ds2` tail, because with the targets in the file every one of them is its own near duplicate.
- **Not part of it:** the near-duplicate screen of the training data (the table above). Its result is a `near` field or a `status = "dropped"`, which this README already allows; it changes `sets.toml`'s hash again, and the S2a bank's header pins that hash.
