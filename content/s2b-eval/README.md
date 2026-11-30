# content/s2b-eval: the S2b evaluation sets

Every sound-to-patch change of S2b is measured on the sets in this folder ([docs/s2b-eval.md](../../docs/s2b-eval.md) is the design; [docs/phase-s2b.md](../../docs/phase-s2b.md) is the plan). Lane EVD wrote them on 2026-11-30, before any S2b run. Nothing here is trained on, and nothing here is a GR3 target: `content/gr3/` stays as it is.

## The files

| File | Holds |
| --- | --- |
| `sets.toml` | Every target: a generator-v1 code, or a patch file with a performance. Never audio. Also the rules that drew them, the quality core, the quick look, the ds2 half's rule (pending) and the two empty slots |
| `pairs/` | Byte copies of the 22 patch files behind lane TPL's 23 S2a dev pairs, so a later retune of a sketch or a preset candidate never moves a target |
| `bass/` | The bass held-out set: 30 base recipes, each as a wet and a dry file |
| `exclude-s2b.txt` | The entries GR3's exclusion lists must gain before any `ds2` or bank run. **One file for lanes DS2 and BNK,** in `content/gr3/exclude-synth.txt`'s grammar |
| `hashes.txt` | The SHA-256 of every frozen file above (`sha256sum -c` format, paths relative to this folder) |
| `check.py` | The check: recomputes the hashes and re-derives every rule. Standard library only |
| `select_gen.py` | The tool that drew the generator half; `check.py --reselect` runs it again |
| `mk_bass.py` | The record of how the bass files were written. Not run again: the files are the frozen targets |
| `power.py` | The power tables of the design, from the tests `gr3-report` uses |
| `runs.jsonl` | Every test-half run, appended and never rewritten. Lane EVB's kit creates it with the first one. Not in `hashes.txt`: it grows |

Still to come, each from a named tool: `ds2/` (the ds2 half's patch files) and `quality-budgets.toml` (each quality-core target's render budget). See [What is not filled yet](#what-is-not-filled-yet).

## The sets

| Set | Split | Size | What a target is | Rule |
| --- | --- | --- | --- | --- |
| `pairs` | tune | 23 | Lane TPL's S2a dev pairs: 12 sketches, 3 renders of 2 anchor presets, 8 hold-out patches | [docs/s2a-templates.md](../../docs/s2a-templates.md#protocol-fixed-before-the-first-template-result), copied byte for byte |
| `bass` | dev 30, test 30 | 60 | A bass patch at a key in MIDI 28–43: 10 families × 3 base recipes × wet and dry | `sets.toml`, `[bass]` |
| `synth-gen` | dev 60, test 40 | 100 | A generator-v1 code of level 2–5, one held note | `sets.toml`, `[generator]` |
| `synth-ds2` | dev 60, test 40 | 100, **pending** | A `ds2` sample with audible S2a structure, from the streams `s2/eval/dev` and `s2/eval/test` | `sets.toml`, `[ds2]` |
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
sha256sum -c hashes.txt                                  # the hashes alone (run inside this folder)
python3 content/s2b-eval/power.py [--check]              # the power tables; --check tests its hand values
```

`check.py` re-derives, from the files themselves:

- each seed from its formula and each code from code v1;
- the bass keys, the split, the treatments, and each dry file from its wet one;
- the quality cores and the quick look from their hash rules;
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
| The ds2 half: 60 dev and 40 test targets | `enth-datagen ds2 show --stream s2/eval/<split> --seed 1 --index I`, driven by `select_ds2.py` beside `select_gen.py`, under `[ds2] selection` | DS2 builds the sampler; EVB writes the driver | After F3m |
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

None yet.
