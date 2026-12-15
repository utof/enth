# S2a: the table of record (GS2a)

- Date: 2026-11-29 (S2a lane INT-S2a). Main at `3598e48` (every S2a lane merged: S0d, RTE, SVP, CAT, TMP, F1M, DST, WT, FLT, OTT, MSEG, UNI, MOD, EQ, DLY, SKS, MTC, G2B, EDS, TPL, LS2, EV5, PRF) plus lane INT-S2a's branch `s2/int-s2a`, which lists the eleven kinds, bumps the engine to 0.4.0 and switches the content on. Lane P8F's scorer fix (`618446e`) merged beside it and is not in these runs.
- Where the gate comes from: [phase-s2.md](phase-s2.md#the-gs2a-checks): nothing that exists moves, the G2 reference patch stays within its CPU budget, every module's aliasing is measured, report 04's ten sketches are counted in create, the lessons are green, and you make four sounds you like.
- Status words: **passed** (measured or green, with the source), **at the line** (measured, and the number sits on the bar), **pending owner** (your ears, hands or a decision; [owner sheet 8](s2a-owner.md)), **open** (not done; the reason is given). Nothing is failed.
- Short version: **every automated GS2a check passes, with one row at the line.** No golden, fixture, pinned layout or frozen code moved when the kinds were listed; the only byte changes are the engine stamp 0.3.0 → 0.4.0 where a file records the build. G2's 4-voice reference costs 7,120 instructions per frame (0.59× G1's 12,000 cap), and its real-time row has only loaded-machine numbers, which sit at the 25 % line. Create covers 5 of the ten sketches. **What is left is yours:** the four sounds, eight decisions and the friend build.

## The GS2a checks

| # | Check | Status | Source |
| --- | --- | --- | --- |
| G1 | **Nothing moved** | **passed** ([below](#nothing-moved)) | INT-S2a's gate; each lane's merge |
| G2 | **Real time**: G2 within its budget; the p99 row with an edit every 250 ms; the swap blocks | **passed** for the budget; **at the line** for the p99 row, on a loaded machine only ([below](#real-time)) | G2B, PRF; INT-S2a's bench run |
| G3 | **Aliasing**: each module's spectral test inside its bound | **passed**: eleven kinds, each bound asserted by a test in the full gate ([below](#aliasing)) | Each module lane |
| G4 | **Coverage**: report 04's ten sketches matched in create | **measured: 5 of 10** with the S2a templates (3 of 10 without) ([below](#coverage)) | TPL |
| G5 | **Lessons**: `lesson-check --cross --solve` green; no hole for an S2a kind | **passed** ([below](#lessons)) | LS2; INT-S2a's runs |
| G6 | **Sounds you like**: a wobble, a growl, a reese and an FM bass, made in the plugin | **pending owner** (45–75 min, [owner sheet 8, step 3](s2a-owner.md#3-the-four-sounds-in-the-plugin-4575-min)) | You |

## Nothing moved

| # | Check | Status | Source |
| --- | --- | --- | --- |
| N1 | **The engine goldens** | **passed**: `cargo xtask golden` (in the full gate) and `cargo xtask golden --wasm` (wasmtime 51.0.0) both exit 0 on 197 cases, no hash file touched by the branch (`git diff 3598e48 -- tests/golden` is empty). The cases that predate S2a (the plan's "73" was F0m's count) are among them, unchanged since each lane's merge; the rest are the S2a kinds' own. The other four targets run in CI's golden workflow after the merge | INT-S2a |
| N2 | **Generator v1** (`random/catalogue-v1.txt`, the v1 golden challenges, 300 targets with no S2a kind) | **passed**: the pinned files are untouched and `generator_v1_never_draws_a_reserved_kind` still holds with the kinds listed (generator v1 never adds a module) | the full gate |
| N3 | **`layout-v1.txt`** (R3b's layout 1) and **model v0-b** | **passed**: the file is untouched and `the_v1_layout_is_pinned` passes; the model tests of `enth-solver`, `enth-cli` and `enth-plugin` load and run the fixture model against this build | the full gate |
| N4 | **Fixtures and frozen codes** | **passed**: every fixture that changed did so only in its engine stamp (0.3.0 → 0.4.0; checked by script: each changed file with the stamp put back equals main's). They are enth-patch's `patch/expected/*` and `v1/pluck`, enth-session's presets and state fixtures, enth-learn's `pack/v1/pack.json` and its archive hash, and the plugin's bundled `basics.enthpack` and `example.enthpack` (only `pack.json` differs inside each). The frozen result codes (`result/v1/codes.json`), code v1's fixtures and every answer commitment are unchanged | INT-S2a |
| N5 | **Snapshots** | **passed, each change the expected one**: the catalogue snapshot's 18 modules are the old 7 plus the old `reserved_kinds` snapshot's 11, equal by script; `enth modules` (four snapshots), `unknown_kind`'s list (two) and `create`'s starts (one) gain the kinds and templates; five CLI snapshots carry the new engine in a stamp or a code; `render --help` names the five synced kinds; one summary line changed (`lfo` now says its rate can lock to the tempo) | INT-S2a |
| N6 | **`ENGINE_VERSION` once**, both constants, and nothing keys behaviour on it | **passed**: 0.3.0 → 0.4.0 in `enth-engine` and `enth-patch::file` (`engine_version.rs` keeps them equal). The stamp is a record ([design.md](design.md) §2): an older file loads and keeps its stamp. The two readers are by design: the pack reader refuses a pack made with a newer engine ("needs a newer enth"), and a code made with another engine warns | INT-S2a |
| N7 | **G1's instruction count** | **passed**: 603,310,623 (6,285 per frame; budget 650,000,000), the same count as before this lane; +0.16 % over all of S2a ([benchmarks.md](benchmarks.md)) | INT-S2a's `cargo bench --bench g1`, exit 0 |

## Real time

| # | Check | Status | Source |
| --- | --- | --- | --- |
| R1 | **G2 within its budget** (the 4-voice reference, decided 2026-10-27) | **passed**: `reference_4v` **683,524,671** instructions per 2 s render, **7,120 per frame**, 0.59× G1's 12,000 cap (10,617 before lane PRF, −32.9 % with every output bit unchanged); the 8-voice stress case 1,224,666,808 (12,757 per frame, 1.06×; it was 1.64×). All 21 `g2` benches inside their limits (count + 10 %) | INT-S2a's `cargo bench --bench g2`, exit 0; PRF |
| R2 | **p99 under 25 % of the 64-frame deadline** (333 of 1,333 µs), steady and with an edit every 250 ms | **at the line; loaded-machine numbers only.** G2B, before PRF, three passes at load 20–33: steady p99 308–387 µs (23–29 %), instant-swap runs 26–46 %; scaled by G1's own slowdown in the same runs, about 18–19 % steady. PRF cut the instructions by a third and did not repeat the wall-clock runs. **Not measured on an idle machine** | G2B ([benchmarks.md](benchmarks.md#the-g2-row-s2a-lane-g2b-2026-10-27)) |
| R3 | **The swap blocks** | **measured**: the crossfading swap block p99 727–1,472 µs loaded (55–110 % of the deadline), about 370–510 µs scaled; the delay's and chorus's state copy is 69–132 µs of it. The delay beside G1's reverb: p99 1.2–1.3 ms loaded, 0.51 ms on a quiet thread (lane DLY). **Open decision 4** on [owner sheet 8](s2a-owner.md#4-eight-open-decisions-15-min-of-reading) | G2B, DLY |

An idle-machine run of R2 and R3 is owner-attended (it needs the machine to itself); the commands are in [benchmarks.md](benchmarks.md#the-g2-row-s2a-lane-g2b-2026-10-27).

## Aliasing

Report 02's measure through the shared harness ([dsp/aliasing.md](dsp/aliasing.md)): alias power over harmonic power, 20 Hz – 20 kHz. Each bound is the worst measured point plus 1.5 dB (2 dB for `mseg`), asserted by the named test, which runs in the full gate. The engine's own sine reads −93 dB, so a bound near −91 dB means "adds nothing".

| Kind | Bound | What it means | Test, page |
| --- | --- | --- | --- |
| `dist` | at 24 dB of drive, oversampling x4: soft −68.9, hard −67.9, asymmetric −63.1, sine fold −43.3, triangle fold −38.5 dB; off: −25.8, −25.0, −25.1, −4.1, −5.6 dB | the one kind that aliases by design; oversampling lowers it by 20–40 dB, and the folds at x1 are an effect | `tests/dist.rs`, [dsp/dist.md](dsp/dist.md#aliasing) |
| `wt` | tables −90 dB everywhere; PM −91 dB for any index up to key 72, −60 dB for an index up to 2.5 above it, no bound for an index of 5–10 above 2 kHz (FM's fold-over); feedback −90 dB up to 25 % anywhere, −21 dB near the saw | clean tables; FM folds only where FM always folds | `tests/wt.rs`, [dsp/wt.md](dsp/wt.md) |
| `ott` | −91.1 dB at the default `time`; −64.4 dB at the fastest (`time` 10 %) | the fastest setting is gritty on purpose | `tests/ott.rs`, [dsp/ott.md](dsp/ott.md) |
| `comb` | −91.0 dB | linear: nothing added | `tests/flt.rs::a_comb_adds_no_aliasing`, [dsp/comb.md](dsp/comb.md) |
| `formant` | −91.0 dB | linear: nothing added | `tests/flt.rs::a_formant_adds_no_aliasing`, [dsp/formant.md](dsp/formant.md) |
| `ladder` | −86.8 dB; with drive −24.1 dB (open) and −31.1 dB (tracked); −32.7 dB for a self-oscillating ring above 8 kHz | clean until driven or ringing near the top, like the svf's drive | `tests/flt.rs`, [dsp/ladder.md](dsp/ladder.md) |
| `mseg` | the zipper skirt of a 16-step gate: −63.5 / −75.0 / −86.0 dB at 2–4 / 4–8 / 8–16 kHz; a drawn wobble −87.5 / −96.5 / −107.5 dB | a modulator: its steps are smoothed over 0.67 ms | `tests/mseg.rs`, [dsp/mseg.md](dsp/mseg.md) |
| `chorus` | frozen −91.1 dB; the slowest full-depth sweep −101.9 dB at 110 Hz rising to −33.6 dB at 10.5 kHz | the cubic read's error grows with frequency; −89 dB or better up to 1.76 kHz | `tests/chorus.rs`, [dsp/chorus.md](dsp/chorus.md#aliasing) |
| `phaser` | −89.3 dB, frozen, slowest and at the defaults | an all-pass chain: nothing added | `tests/phaser.rs`, [dsp/phaser.md](dsp/phaser.md#aliasing) |
| `eq` | −91.2 dB | linear: nothing added | `tests/eq.rs`, [dsp/eq.md](dsp/eq.md) |
| `delay` | linear loop −91.0 dB; driven into its soft clip at 100 % feedback: −44.9 (filters open), −53.7 (default filters), −47.1 dB (ping-pong) | clean at any ordinary setting | `tests/delay.rs`, [dsp/delay.md](dsp/delay.md#aliasing) |

## Coverage

| # | Check | Status | Source |
| --- | --- | --- | --- |
| C1 | **Report 04's ten sketches matched in create** (`sound/1` at least 90 % in 2 of 3 seeds, 4,000 renders, with the bank; the rule was fixed before the grid) | **5 of 10** with the S2a templates: S2, S3, S4, S8 and S9; **3 of 10** without them (S3, S4, S8). Only S2 and S9 are covered because of the templates. Not covered either way: S1, S5, S6, S7, S10 (no template's genre; five need structure S2a lacks: `bend`, a sub lane, a frequency shifter, a 17 s decay, a reverb swell). The count is closeness of sound, not reproduction of structure | TPL ([s2a-templates.md](s2a-templates.md)) |
| C2 | **Each template beats `init`** on its genre's dev targets at 4,000 renders | **passed**: growl 87.4 → 95.0 %, reese 14.2 → 87.0 %, wobble 48.9 → 61.8 %, fm_bass 41.9 → 64.1 % mean `sound/1`. Wobble loses at 250 and 500 renders | TPL |
| C3 | **The templates are on** | **passed**: `enabled_s2a_templates()` returns all four now that their kinds are listed; `enth create` and the plugin start from eight starts before the bank's neighbours (`create_json` snapshot; the model tests take K = 16 for 8 + 8 starts). The Create view's tiles are the K candidates (8), each labelled with its start, and the four new names are no longer than `pluck_1osc`; the view's kittest tests pass, and nobody has looked at it on a real display with an S2a start (a line for your sitting) | INT-S2a |
| C4 | **Chain depth** | evidence only: every sketch but the 6-effect metallic growl fits `MAX_VOICE_FX` 4. **Open decision 3** | TPL |

Create's objective overshot `sound/1` on some S2a targets (TPL). **The cause was found and fixed on 2026-11-30** (lane CRO, `696f1b3`): `sound/1` prices pitch and the objective did not, and create now uses `logmel-pool85-robust-guard/1`, which adds the pitch term ([s2a-templates.md](s2a-templates.md#why-the-objective-overshoots-and-the-guard-lane-cro)). What is left of **decision 7** is the owner's listening call on the odd-share term ([owner sheet 8](s2a-owner.md#4-eight-open-decisions-15-min-of-reading)).

## Lessons

| # | Check | Status | Source |
| --- | --- | --- | --- |
| L1 | **`lesson-check --cross --solve` on `bass`** | **passed**: exit 0, 17 lessons, 139 steps, 0 failures, 33 notes (steps whose answer is a switch, a list, a route or a transposition, which the hint follower cannot move) | INT-S2a |
| L2 | **`lesson-check` on every pack** | **passed**: exit 0, 6 packs, 60 lessons, 561 steps, 0 failures | INT-S2a |
| L3 | **No coverage hole for an S2a kind**, measured with the kinds really listed | **passed**: `cargo xtask lesson-coverage` exit 0, "no hole": each of the eleven kinds has a lesson and a check other than a patch predicate, and every Basic-tier parameter is taught | INT-S2a |
| L4 | **Packs build reproducibly and match their pins** | **passed**: `cargo xtask pack --check` exit 0 after the bundled `basics` and `example` archives were rebuilt for the engine stamp | INT-S2a |
| L5 | **A step can name an audio route** (LS2's workaround) | **done**: the selector check accepts a generator into an audio input; the `fm` and `am-and-ring` steps' `editable` name `wt2 -> wt1.pm` and `wt2 -> wt1.am` | INT-S2a |

## S2a ships

Run on lane INT-S2a's branch at `ee2b87b` (the last code commit; only docs changed after it). The heavy runs went to the rebuilt remote runner (the remote build machine, 16 threads); REAPER, the instruction benches and the wasm goldens ran on the laptop under `flock -s`, which was loaded by another project's job (load 6–10). Every row is judged by its exit status.

| # | Check | Status | Source |
| --- | --- | --- | --- |
| S1 | **The full gate** | **passed**: `scripts/gate.sh full .` **exit 0**, "GATE PASSED (full) @ ee2b87bd6256" in 826 s: fmt, check-layers, workspace clippy, wasm-check, deny, golden, **3,743 tests passed, 0 failed**, `host-render` (with `cli-equal`) and `validate`. Two earlier runs failed in the test step, each on one test that compared a file whole across the engine stamp (`pre_f1m`, the preset promotion test); both tests now compare everything but the stamp | remote build machine |
| S2 | **The feature tests and CI's clippy line** | **passed**: the clippy line for `enth-ui` and `enth-plugin` with every editor feature **exit 0**; `cargo test -p enth-ui --features learn,create,recreate,presets,add-module,ear,duel` **exit 0** (233 tests); `cargo test -p enth-plugin --features create,ear,duel` **exit 0** (183 tests) | remote build machine |
| S3 | **`validate` and `host-render`** on `enth-plugin` | **passed**, inside the full gate (48 s and 3 s) | remote build machine |
| S4 | **The leak gate** | **passed**: `cargo xtask leak-test` **exit 0, 5 checks**: the editor grows **14.37 KB per cycle** over its baseline (slopes 14.57 and 10.21; limit 26), 3 threads after every close, 200 of 200 first frames in both runs, (200, 200) builds and `editor_closed`; churn 0.32 KB per cycle (limit 1.0), +0 threads and descriptors. SKS's 14.46 against the laptop's 12.3–12.5 was two machines, not growth ([plugin.md](plugin.md#leak-gates)) | remote build machine |
| S5 | **REAPER**, the default bundle and `--features duel` | **passed**: `xvfb-run … cargo xtask reaper-test --package enth-plugin` **exit 0, 364 checks**; with `--features duel` **exit 0, 400 checks** (the `duel` scenario 18 of 18 on CLAP and VST3). Debug bundles, headless REAPER 7.82 under Xvfb, `flock -s` | the laptop |
| S6 | **Lessons** | **passed**: rows L1 to L4 | the laptop |
| S7 | **`agent-eval audit --cross --require-discoverable`** | **passed**: exit 0, 41 goals, every required kind in `enth modules`. No paid run | the laptop |
| S8 | **`cargo xtask golden --wasm`** | **passed**: exit 0, 197 cases under wasmtime 51.0.0 | the laptop |
| S9 | **The G1 and G2 benches** | **passed**: `cargo bench -p enth-engine --bench g1` exit 0 (603,310,623) and `--bench g2` exit 0 (21 benches, none over its limit); rows N7 and R1 | the laptop |
| S10 | **`release.yml`** with the `bass` pack | **edited, not run**: `bass` added to the three `cargo xtask pack` lines; `actionlint` 1.7.12 exit 0. The workflow runs on your word | INT-S2a |
| S11 | **The friend build** | **pending owner** ([owner sheet 8, step 5](s2a-owner.md#5-the-friend-build-2-min-plus-runner-time)) | You |

## Discovery (lane EV5's findings)

| # | Finding | Status |
| --- | --- | --- |
| 1, 2 | `enth modules` and `unknown_kind` listed seven kinds | **closed**: both list eighteen; `cargo xtask agent-eval audit --cross --require-discoverable` exit 0 (41 goals, every required kind listed) |
| 3 | The ops guide was out of date | **closed**: kinds by section, control and audio routes, `sync` and `beats`, `--bpm`, four recipes; a test keeps it naming every listed kind, and another applies its examples |
| 4 | No alias for the goal words | **closed**: `fm`, `fm_osc`, `unison`, `supersaw`, `reese` and `growl` name `wt` (each is made on it) |
| 5 | `check`, `describe` and `step` had no tempo flag | **closed**: `--bpm` on all three, default 140, no output shape changed |
| 6 | `lfo`'s summary did not mention sync | **closed** |

No paid agent-eval run was made; EV5's eleven goals still have no model result.

## Open

| Item | Owner |
| --- | --- |
| The four sounds (G6) | You, [owner sheet 8](s2a-owner.md) |
| R2 and R3 on an idle machine | You (owner-attended) |
| Eight decisions: the ladder's level, the global one-shot LFO's restart, chain depth, the delay's swap margin, OTT's defaults, a tempo field for the golden harness, create's objective overshoot, `structure/2` | You; defaults on [owner sheet 8](s2a-owner.md#4-eight-open-decisions-15-min-of-reading) |
| The friend build | Your word; `release.yml` is ready and was not run |
| The other four golden targets | CI's golden workflow, after the merge |
