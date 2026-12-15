# R5a: the table of record (GR5)

- Date: 2026-11-29 (R5a lane INT5). Main at `3522d8a` (every R5a lane merged: S0e, RC, SE, F1E, SKD, DUI, ANS; S2a shipped the same day, engine 0.4.0) plus lane INT5's branch `r4/int5`, which turns the plugin's `duel` feature on by default.
- Where the gate comes from: [duels.md](duels.md#gr5) and [phase-4.md](phase-4.md#the-gr4-and-gr5-checks): three duels verified both ways, codes that survive chat apps, no personal data in any code, and the receiver's score decides.
- Status words: **passed** (measured or green, with the source), **stand-in passed** (the automated substitute is green and the real check is yours), **pending owner** (your hands, your chat, your phone or a decision; [owner sheet 6](r5-owner.md)), **open** (not done; the reason is given). Nothing is failed.
- Short version: **every automated GR5 row passes, and R5a is switched on.** The corpus of mangled pastes, the privacy tests and the receiver test are green in CI on main; the two-instance REAPER duel passes on the default bundle; an R3a build prints exactly what [challenge.md](challenge.md#what-older-builds-print) predicted for every code kind. **What is left is yours:** three real duels with a friend, your chat apps and your phone, GR5's criteria, and your word for the friend build.

## The GR5 checks

| # | Check | Status | Source |
| --- | --- | --- | --- |
| G1 | **Three async duels** finish with both codes verified both ways; any score difference is explained by a flagged engine difference | **stand-in passed** ([below](#the-duel-rows-stand-ins)); the real duels are **pending owner** ([owner sheet 6, step 4](r5-owner.md#4-the-duel-check-with-a-friend-2030-min)) | SKD, DUI; INT5's runs; you and a friend |
| G2 | **Codes survive chat apps** (Discord, Telegram, WhatsApp, Signal, SMS, iMessage), smart punctuation included | **passed** for the corpus ([below](#codes-survive-chat-apps)); the real apps and phone data detectors are **pending owner** ([step 5](r5-owner.md#5-paste-survival-and-phone-detectors-10-min)) | RC; you |
| G3 | **No personal data** in any code | **passed** ([below](#no-personal-data)) | RC, DUI |
| G4 | **The receiver's score decides**, on the 25 golden challenges | **passed** on every `golden.yml` leg ([below](#the-receiver-decides)) | RC, F1E; CI |
| G5 | **R5a ships**: the full gate, REAPER, leak; the friend sheet and the friend build | **passed** for the gates ([below](#the-gates-lane-int5-ran)); the sheets are written; the friend build is **pending owner** (it runs on your word) | INT5 |

## The duel row's stand-ins

No agent can play a duel over a chat with a friend, so three automated checks stand in. Each runs the real codes through the real worker; none of them replaces the owner's row.

| # | Check | Status | Source |
| --- | --- | --- | --- |
| D1 | **The two-instance REAPER duel** (`cargo xtask reaper-test`, scenario `duel`, built by lane SKD and grown by lane DUI): two instances on two tracks, real X events, the transport stopped. A passes a saved round and shares; its message goes through the X clipboard into B (Ctrl+V), its answer through B's **Paste** button; the answer arrives sealed, opens once B has played, and B's worker checks it "as reported" with the commitment matched; both instances' entries are in one history file | **passed**: `xvfb-run … cargo xtask reaper-test --package enth-plugin` on the default bundle **exit 0, 400 checks**; `duel` **18 of 18** on CLAP (28.4 s) and on VST3 (23.7 s). Debug bundles, headless REAPER 7.82 under Xvfb, `flock -s` | INT5's run, the laptop |
| D2 | **Both ways in the plugin, without a host**: `a_duel_between_two_instances_shares_reads_checks_and_loads` and `a_duel_survives_closing_the_plugin` (`enth-plugin/src/tests_duel.rs`): A shares and closes; B reads, passes, shares and checks A's answer; A, in a new instance, pastes B's message and answer, gets its own result, salt and codes back, and checks B's; a third instance reopens the duel with **Open** | **passed**: in `cargo test --workspace` (the full gate) now that `duel` is a default feature | the full gate |
| D3 | **Three duels through the CLI, both ways** (`enth duel result`, then `enth duel verify … --mine`; levels 1, 3 and 5 on seed 2026; player A answers with the target, player B with six to eight knobs left off round values, still passing): six checks | **passed**: all six exit 0, each "as reported" with the commitment matched, `engine_differs` false; the level-3 answer B sent re-scored 99.98 % sound against a card that says 100.0 % (the card carries tenths) | INT5's run (`enth` at this branch, debug) |

- **What the stand-ins do not cover:** a second computer, a real chat in between, a second person's ears, and a flagged engine difference between two real builds (the flag itself is unit-tested: `ClaimCheck::engine_differs`, and the card's line "They play engine …; you run …").
- **Sizes seen in D3** (symbols): scorecards 51 at every level; answers 45, 98 and 173 for the target at levels 1, 3 and 5, and 74, 118 and 201 with knobs left off round values.

## Codes survive chat apps

| # | Check | Status | Source |
| --- | --- | --- | --- |
| C1 | **The corpus of mangled pastes**: one code of every kind (a challenge, a scorecard, answers at levels 1 and 4, an ear challenge, an ear result) through 35 manglings: dashes of every kind, zero-width characters and soft hyphens, markdown, quotes, links, line wraps, non-breaking spaces, full-width letters, and their combinations | **passed**: `paste::tests::every_code_survives_every_mangle` (`enth-challenge`), with `a_whole_message_gives_every_code_in_order_each_once`, `two_codes_on_one_line_split_by_spaces_are_both_found`, `a_typo_or_a_newer_kind_is_refused_with_its_reason` and three never-panics property tests; in `cargo test --workspace` on every push (`ci.yml`) and in the full gate | RC |
| C2 | **A whole chat message in the card**, mangled as a phone does it | **passed**: `a_pasted_message_imports_their_scorecard_and_the_answer_stays_sealed_until_you_have_played` (`enth-ui/tests/duel.rs`); the REAPER scenario pastes through the real X clipboard (D1) | DUI |
| C3 | **Single typos are caught, never misread**: every single substitution and adjacent swap, and a truncation, on every kind | **passed**: `every_single_substitution_and_adjacent_swap_in_a_scorecard_is_caught`, `…in_an_ear_result_is_caught`, `a_truncated_scorecard_is_caught` (`result/tests.rs`) and the answer code's property tests (`answer/tests.rs`) | RC |
| C4 | **The real apps**: Discord, Telegram, WhatsApp, Signal, SMS, iMessage | **pending owner** ([step 5](r5-owner.md#5-paste-survival-and-phone-detectors-10-min)): send a message and a long answer code through each app you use, copy it back, **Paste** | you |
| C5 | **Phone data detectors** underlining part of a code as a phone number, a date or a link | **pending owner** (the same step): look at the message on your phone, note what is marked, and check that copying still gives a code that reads | you |

## No personal data

| # | Check | Status | Source |
| --- | --- | --- | --- |
| P1 | **The answer code**: a patch with a name, `meta.author`, labels, macro names, slots and a typed module id gives the same symbols as the patch without them | **passed**: `no_name_meta_label_macro_name_slot_or_custom_id_survives` (`enth-challenge/src/answer/tests.rs`); the frozen fixture "answer, level 3, every op kind and personal fields" (`tests/fixtures/result/v1/codes.json`, SHA-256 pinned in `tests/result_codes.rs`) | RC |
| P2 | **The scorecard and the ear codes** hold only what [duels.md](duels.md#the-two-codes) lists: the challenge, the engine, the scorer set, scores, counts, a duration and the commitment; no name, machine id or absolute time has a field to live in | **passed**: the round-trip property tests decode every field there is (`scorecards_round_trip`, `ear_results_round_trip`); the frozen fixtures pin the bytes | RC; the F1e judge's privacy check |
| P3 | **The salt is OS randomness**, never a clock or a seed | **passed**: `salts_are_drawn_from_the_os_and_differ` (`enth-plugin`); the rule cannot be proved by a test of the codes (F1e's M6), so the code is `getrandom::u64` in the plugin and std's `RandomState` keys in the CLI, and nothing else | SKD |
| P4 | **The duel history file** holds no account, machine id, path, user name or time of day; only a name the receiver typed | **passed**: `the_file_holds_no_personal_data` (`enth-plugin/src/duel/history.rs`) | DUI |
| P5 | **The share message** is two lines of words (level, code, score, time, submits, hints) and the scorecard | **passed**: `the_share_lines_follow_duels_md` (`result/tests.rs`) | RC |

## The receiver decides

| # | Check | Status | Source |
| --- | --- | --- | --- |
| R1 | **The 25 golden challenges**: every pinned answer goes through the answer code and `verify`, and the receiver's score is the golden's, bit for bit with the harness and within the pins | **passed** on every leg: `enth-golden`'s `gr5_receiver` test (`the_receivers_score_of_every_golden_answer_is_the_goldens`) runs inside `cargo test -p enth-golden` on each `golden.yml` leg. **CI run 46292085419 on main `3522d8a` (2026-11-29): success** on linux-x86_64, linux-aarch64, windows-x86_64, macos-aarch64 and wasm32-wasip1 under wasmtime, with both determinism legs | F1E; CI |
| R2 | **Locally**, the same test in the full gate, and the goldens under wasm | **passed**: `the_receivers_score_of_every_golden_answer_is_the_goldens` in the full gate's `cargo test --workspace` (exit 0); `cargo xtask golden` (in the full gate) and `cargo xtask golden --wasm` (wasmtime 51.0.0) both exit 0 on 197 cases | INT5's runs |
| R3 | **A claimed number never decides**: an answer that is not the committed one is flagged; an answer for another challenge is refused; a newer scorer set is re-scored with this build's and both numbers shown | **passed**: `another_answer_than_the_committed_one_is_flagged_and_another_challenge_refused`, `a_newer_scorer_set_is_checked_with_this_builds_and_flagged` (`verify.rs`), `an_answer_for_another_challenge_fails_the_check` (`enth-plugin`) | RC, SKD |

## What an older build prints

An R1–R3 build has no duel card, so a friend who has not updated can only paste a code into the Recreate bar's **Paste a code**. Measured on 2026-11-29 with the `enth` CLI of **`ea896e1`** (the R3a merge, 2026-10-22: owner build 5, the last build before any R4 or R5 code), built in a throwaway worktree. `crates/enth-challenge/src/code.rs` is byte-identical in the R1 friend build's commit (`1462695`), R2's (`aacaa99`) and R3a's, so one build answers for all three. Each code was given to `enth challenge decode` and `enth challenge show`; both printed the same error. In the plugin of those builds the bar shows the hint after "That code does not work: ".

| Pasted | Symbols | The R3 build's error | Its hint (what the friend reads) | As predicted |
| --- | --- | --- | --- | --- |
| A challenge code, level 2 (`1080-1000-0002-D9`) | 14 | none: it plays | | yes |
| A daily challenge's code (`10C0-1FYS-GTCM-85`, 2026-10-22, level 3) | 14 | none: a daily is a plain code v1, so it plays | | yes |
| A scorecard, a short challenge (two fixtures; three real ones, levels 1, 3 and 5) | 51 | `code_too_new`, exit 3 | "made by a newer enth: update enth to play it" | yes |
| A scorecard with custom settings (fixture) | 75 | `bad_length`, exit 3 | "a code has 14 symbols, or 35 to 44 for custom settings, hyphens not counted: part of it is missing or extra" | yes |
| An answer, level 1: the target (fixture 51; real 45) | 45, 51 | `code_too_new` | "made by a newer enth: update enth to play it" | yes |
| An answer, level 1, three knobs left off round values (real, passing) | 74 | `bad_length` | "a code has 14 symbols, … part of it is missing or extra" | yes |
| An answer, level 3 (fixtures 92 and 106; real 98 and 118) | 92–118 | `bad_length` | the same | yes |
| An answer, level 5 (fixture 190; real 173 and 201) | 173–201 | `bad_length` | the same | yes |
| An ear challenge (fixture) | 19 | `code_too_new` | "made by a newer enth: update enth to play it" | yes |
| An ear result, five answers (fixture) | 47 | `code_too_new` | the same | yes |
| **A whole share message** (two lines of words, then the scorecard), as **Copy message** gives it | 109 characters | `bad_symbol` ("'u' at position 6 is not a code symbol") | "codes use 0-9 and A-Z without I, L, O and U: check for a typo" | **not in the plan** |
| A scorecard with one symbol changed | 51 | `bad_check` | "the check symbol does not match: there is a typo in the code" | yes |

- **The prediction held for every kind:** `code_too_new` at 64 symbols or fewer, `bad_length` above. The error's message reads "code version 15 is newer than this build's 1" and "N symbols is not a code length".
- **One line the plan did not have:** an old build reads the box as one code, so a friend who pastes the whole message (which is what the new card asks for) is told to "check for a typo". The friend sheet lists all three lines, and each says "update enth" ([duel-friends.md](duel-friends.md#if-enth-does-not-accept-a-code)).
- **There is no daily kind:** a daily challenge is an ordinary short code, so old builds play it.
- The logs are `logs/probe-r3-fixtures.txt` and `logs/probe-r3-all.txt` in the lane's scratch (`~/code/enth-scratch/r45/int5/`).

## Switched on

| # | Check | Status | Source |
| --- | --- | --- | --- |
| S1 | **`duel` is a default feature** of `enth-plugin` (`default = ["recreate", "learn", "duel"]`); `enth-ui`'s own defaults are unchanged | **done** | INT5 |
| S2 | **The REAPER `duel` scenario is in the default run** (sixteen scenarios), as `lesson` is since `learn` became a default; `--features` stays for `create` | **done** (`xtask/src/reaper.rs`) | INT5 |
| S3 | **Snapshots and fixtures** | **passed, nothing moved**: no snapshot, fixture, golden or pinned file changed with the switch (`git diff 3522d8a --name-only` lists none), and `cargo test --workspace --no-fail-fast` exits 0 with the new default. The whole-editor snapshots are drawn by `enth-ui`'s own tests, where **Duel** shows only when a shell says duels are available (`nothing_changes_until_a_shell_says_duels_are_available`) | INT5 |
| S4 | **`release.yml`** (edited, never run): each zip carries `duel-friends.md`; `BUILD.txt` reads `features default (recreate, learn, duel)`, with ` create` after it when that input is on | **done**; `actionlint` exit 0 | INT5 |
| S5 | **CI**: `ci.yml`'s editor-features job still names `enth-plugin/duel` and `enth-ui/duel` explicitly; that is right, because `enth-ui`'s `duel` is not a default of its own crate | unchanged | INT5 |

## The gates lane INT5 ran

All judged by exit status. The remote-machine runs checked `7b398a1` (the switch and `release.yml`) with this lane's docs uncommitted beside it (`+dirty`: only files under `docs/`); the laptop runs checked the same code. The commits after it change only `docs/`.

| # | Gate | Status | Where |
| --- | --- | --- | --- |
| 1 | `scripts/gate.sh full .`: fmt, layers, workspace clippy, wasm-check, cargo-deny, golden, `cargo test --workspace`, host-render, validate | **exit 0**: GATE PASSED in 904 s; **3,772 tests passed, 0 failed**; host-render 11 cases and `cli-equal` 76 of 76; clap-validator 36 passed, 0 failed, 8 skipped | remote build machine |
| 2 | CI's clippy line, `cargo clippy --workspace --all-targets --locked -- -D warnings` | **exit 0** (in the gate, and once more on its own) | remote build machine |
| 3 | CI's editor-features clippy line (`enth-ui` and `enth-plugin` with every editor feature) | **exit 0** | remote build machine |
| 4 | `cargo test -p enth-ui --features learn,create,recreate,presets,add-module,ear,duel`, under `xvfb-run` | **exit 0**: 233 tests | remote build machine |
| 5 | `cargo test -p enth-plugin --features create,ear` (the default features, now with `duel`, plus `create` and `ear`), under `xvfb-run` | **exit 0**: 183 tests, 3 ignored | remote build machine |
| 6 | `cargo test -p enth-plugin` (the default features alone), under `xvfb-run` | **exit 0**: 147 tests, the duel tests among them | remote build machine |
| 7 | `cargo xtask leak-test` (the default bundle, which now holds the duel card) | **exit 0**, 5 checks: 13.53 KB per editor cycle (limit 26), threads constant, 200 of 200 opens drawn in both runs, churn 0.55 KB per instance life (limit 1.0) | remote build machine |
| 8 | `cargo xtask reaper-test --package enth-plugin`, under `flock -s` and `xvfb-run` | **exit 0**: 400 checks, sixteen scenarios on CLAP and VST3, `duel` 18 of 18 on each | the laptop |
| 9 | `cargo xtask golden --wasm` | **exit 0**: 197 cases under wasmtime 51.0.0 | the laptop |
| 10 | `cargo xtask agent-eval audit --cross --require-discoverable` | **exit 0**: 41 goals, every required kind listed | the laptop |
| 11 | `actionlint .github/workflows/release.yml` | **exit 0** | the laptop |
| 12 | `cargo test --workspace --locked --no-fail-fast` straight after the switch, to find every test that assumed `duel` was off | **exit 0**: none did | remote build machine |
| 13 | Links and anchors of the three new pages and the pages this lane edited | **0 broken** in this lane's lines (three older broken anchors in `plugin.md` and `editor.md` are not this lane's) | the laptop |

## Open

| # | What | Why it is open | Owner |
| --- | --- | --- | --- |
| O1 | **Three real duels** | GR5's first row needs two people and a chat | you and a friend ([owner sheet 6](r5-owner.md)) |
| O2 | **The real chat apps and phone data detectors** | no agent can run them | you (step 5) |
| O3 | **The friend build** | `release.yml` runs only on your word; one run carries S2a and R5a | you (step 3) |
| O4 | **GR5's criteria** | proposed, not confirmed (Q11) | you (step 6) |
| O5 | **The daily challenge has no button** | `daily::v1` is built, frozen and pinned, and the bar's code field takes a daily's code, but neither the plugin nor the CLI computes today's; no R5a lane owned it | a later lane (decision A on the owner sheet) |
| O6 | **Ear duels** | after R4's games; the codes (kinds 3 and 4) and `verify_ear` exist | R4 |
| O7 | **`challenge.md`'s older-builds table says level-1 targets are "42–50" symbols**; since the widening of 2026-10-26 they are 47–51 (45 was seen here on seed 2026) | a stale figure in RC's section; it changes no reading (all are 64 or fewer) | RC's section, at the next edit |
| O8 | **A flagged engine difference between two real builds** | the flag and its wording are tested, but the only two builds with a duel card run the same engine (0.4.0) | the first duel across a later engine bump |
