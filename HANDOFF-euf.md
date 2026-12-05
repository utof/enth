# Handoff: lane EUF (the Ear view's six open items)

Branch `r4/euf`, from main `4353de5`. Everything below is committed and pushed; nothing is left uncommitted.
The design, the decisions and their reasons are in `docs/ear.md`, "The Ear view's open items, as built (lane EUF)".

## State per item

All six items are implemented, documented and have tests that passed when last run. Nothing is half built.

| Item | Done | Where | Test that shows it |
| --- | --- | --- | --- |
| 1 Slider estimate | Frequency finder level 11: level 10's stimulus answered on a log slider (88 Hz to 11.3 kHz, right within half an octave). `Answer::Value` in the generator, mapped to `EarKey::Value`, asked through `EarQuestion::value` | `enth-music/src/ear.rs`, `ladder/bands.rs`; `enth-challenge/src/ear/question.rs`; `enth-plugin/src/ear.rs` (`session_question`) | plugin `frequency_finders_slider_level_is_asked_on_a_slider`; UI `frequency_finders_slider_level_is_a_slider_round`; challenge `tests/euf.rs` |
| 2 Match it (Dial it in) | Listed (`matches`, 8 rounds). `EarRecord::Match` starts a Recreate round (`Session::ear_match_start`, `RoundOrigin::Ear`, new `GameError::RoundLive`), `ShellEar::matched` reports it, `MatchEnd` restores the player's patch | `enth-session/src/ear.rs`, `game.rs`; `enth-plugin/src/ear.rs` (`apply_matches`, `matched`); `enth-challenge` `question::dial_round` | plugin `dial_it_in_runs_as_a_recreate_round_and_ends_with_the_players_patch`, `dial_it_in_does_not_start_over_the_players_own_round`; session `tests/ear_match.rs` |
| 3 Physical thresholds | `EarGame::ladder` filled from the ladders' own definitions (`ear::ladder_of`): Ear check in semitones (its drill now plays the cutoff staircase, 8 rungs, via `drill_questions_at`), Interval stacks and note naming in semitones, Frequency finder in octaves. The end page says the session threshold in the game's unit | `enth-music/src/ladder/facts.rs`; `enth-challenge/src/ear/ladder.rs`, `question.rs`; `enth-plugin/src/ear.rs`; `enth-ui/src/editor/ear/state.rs` | plugin `the_games_carry_their_ladders_in_physical_units`, `an_ear_check_drill_plays_the_staircase_on_one_skill`; UI `the_end_page_says_the_threshold_in_the_games_unit` |
| 4 Words about the sound | Made by the generators (`question::move_words`, `ladder::facts::about`), passed on unchanged by the shell; music games have words | same files | plugin `the_words_about_the_sound_are_in_physical_units`; UI `the_replay_says_what_the_sound_was_in_physical_units` |
| 5 Note naming | Listed opt-in (`EarGame::opt_in`, `note`), under "Optional, never in a workout", with the copy in `facts::NOTE_NAMING_COPY` | `enth-plugin/src/ear.rs`; `enth-ui/src/editor/ear/panel.rs`, `state.rs` | plugin `the_panel_lists_the_games_from_their_crates`; UI `note_naming_is_listed_opt_in_with_its_copy_and_never_in_a_workout` |
| 6 Confusable pairs | `ShellEar::confusable` from `facts::confusable_skills` (m2/M2, m3/M3, m6/M6, m7/M7) and `ladder::CONFUSABLE` (attack/decay, room/decay), fed to `Catalog::confusing` | same | plugin `confusable_pairs_are_filled_and_the_composer_keeps_them_apart`; UI `confusable_skills_from_the_shell_are_met_alone_first` |

Also changed: `tools/lesson` ear-check (value items judged, ladder over the levels with options), `enth-cli` (`enth ear` refuses a slider level with `not_playable_here`).

## Goldens and snapshots that moved (all append only, on purpose)

- `crates/enth-music/tests/golden/ear-v1.txt`: one new block `g=04 l=11`; no existing line changed.
- `tools/lesson/src/ear/golden/items-v1.txt`: one new line `g=04 l=11`; no existing line changed.
- `crates/enth-cli/tests/snapshots/err_ear_slider.snap`: new. No existing snapshot moved.

## Last results (exit codes)

| Command | Last result | At commit |
| --- | --- | --- |
| `cargo fmt --all --check` | 0 | fa0d4e3 (gate) |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | 0 | 05c8405 (one test-only file changed since, clippy on `enth-lesson-tool` 0) |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` (the gate's) | 0 | fa0d4e3 |
| `cargo xtask check-layers`, `cargo xtask wasm-check` | 0, 0 | fa0d4e3 |
| `cargo test -p enth-plugin --features ear,create --lib ear` | 0 (37 passed) | 73a6ccc; the plugin's ear code has not changed since except docs |
| `cargo test -p enth-ui --features create,learn,ear,duel --test ear` | 0 (25 passed) | 73a6ccc; one assertion reworded since for clippy |
| `cargo test -p enth-challenge -p enth-music` | 0 | e035dd1 |
| `cargo test -p enth-session --test ear_match` | 0 (2 passed) | 32a02fe |
| `cargo test -p enth-cli --test ear` | 0 (7 passed) | f067c8c |
| `cargo test -p enth-lesson-tool` | 0 (36 passed) | fa0d4e3 |
| `cargo xtask ear-check --update-golden` | 0 | before 73a6ccc |
| `scripts/gate.sh lane .` | **not finished.** Run 1 failed at clippy (a test lint, fixed), run 2 failed at one `enth-lesson-tool` test (fixed in fa0d4e3; it was the only failure in that test step, which stops at the first failing crate). Run 3 on fa0d4e3 was still in the test step when the lane was stopped | fa0d4e3 |

## Untested, to run first

1. `scripts/gate.sh lane .` to its end (about 20 to 30 min). It includes `cargo xtask ear-check` without `--update-golden`, which has not completed on the final tree (the one attempt raced a mid-edit build).
2. The brief's full commands on the final tree: `cargo test -p enth-music -p enth-learn -p enth-session`, `cargo test -p enth-ui --features create,learn,ear,duel` (only `--test ear` was run after the changes; the other UI tests and their snapshots were not), `cargo test -p enth-plugin --features ear,create` (only the `ear` lib tests were run).
3. The whole workspace's tests: a run on an earlier tree was stopped part way with no failure seen (challenge, music, learn and CLI had passed).
4. The REAPER `ear` scenario was not run (out of scope). The first two game rows are unchanged, but the list is longer.

## Do not redo

- Do not regenerate the two goldens again; they are current. If `ear-check` reports a moved line other than `g=04 l=11`, that is a real change.
- Do not move the slider level to a generator v2 without a decision: `docs/ear.md` records that this reverses lane G3's note, as an append-only level 11 of v1.
- Do not add a ladder table in the shell: `ear::ladder_of` reads the ladder crates.

## Still open (by design, listed in docs/ear.md)

Slider at third-octave centres or a narrower window (needs a listening review); drills on the resonance and fine-tune staircases, and any ladder in ms or dB; a music game's session threshold is shown, not stored; a Dial it in round does not survive a project reload; header overlap at 1200 px, Tap back and the REAPER scenario were out of scope.
