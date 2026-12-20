# Hidden module kinds 18–31: what each is, what a listener must judge, and how to list it

- **Lane HID, 2026-12-20, written at main `f314d264` and checked again at `58c82ffe`. A plan: this page changes no
  code.** Every claim about the code cites `file:line` at `58c82ffe`; if a line moves, the function or constant named
  beside it is the anchor.
- **No kind here has a verdict.** The owner has not listened to any of them. One audio-capable agent's review of
  December 15 recorded impressions of parts of some kits ([agent-feedback-backlog.md](agent-feedback-backlog.md) lines
  29–33; it says it "did not audition every kit permutation or isolate every effect", line 7). It judges no kind on its
  own, so this page treats every kind as unheard. This page describes no sound: where it says what to listen for, it
  asks a question.
- **The listening checklist** for the owner and the audio agent is its own page: [hidden-kinds-checklist.md](hidden-kinds-checklist.md).

## In short

1. **One flag hides them.** `ModuleSpec::hidden` (`crates/enth-patch/src/catalogue/mod.rs:511-518`) is `true` for the
   fourteen kinds after S2a (`mod.rs:789`, `803`, `817`, `831`, `845`, `859`, `873`, `887`, `903`, `917`, `933`, `949`,
   `964`, `980`). A hidden kind works everywhere by key: patch files, the engine, every CLI op, the seven starters, and
   the editor's "Experimental modules" switch. It is kept out of `enth modules`, the near-miss suggestions, the regular
   Add menus, Recreate rounds, duels and lessons (a session guard), create's template gate and lesson coverage
   ([section 1](#1-every-place-the-flag-is-read)).
2. **Listing a kind** is: clear the flag, append its answer-code row, give it a lesson, name it on the CLI's ops page,
   and update the tests and snapshots that pin today's lists. [Section 4](#4-listing-one-kind-the-exact-change-worked-for-vocal)
   is the exact change for `vocal`; [section 5](#5-the-kinds) gives each kind's extra steps.
3. **Listing moves no frozen generator, bank, layout, model or `mask_v1.rs`** ([section 2](#2-what-listing-does-not-touch)).
   It must extend one frozen table, the answer code's `result-params-v1`, and that table is **positional by
   discriminant**: listing kind *k* needs the rows of every kind from 18 to *k* ([section 3](#3-the-answer-code-rows-decide-the-order)).
4. **The order, in waves** ([section 6](#6-the-order-and-why)): `vocal`; then `width`, `reverb_send`, `delay_send`;
   then `spectrum`, `safety`, `glottis`; then `partials`, `modal`, `pad`, `string`; then `attack`, `grain`; `lag` last.
5. **The risks that decide the work** (details per kind in [section 5](#5-the-kinds)):
   - an answer-code row freezes its kind's parameter keys, order, codings and defaults, so defaults a listener may
     change (the sends' release, `attack.level`, `safety`'s knee, `modal.gain`) must be settled first;
   - today's mask gives every parameter of these kinds the placeholder `Observable`, seeds and phases included
     (`crates/enth-challenge/src/random/mask.rs:544-571`); only `vocal` has rules (`mask.rs:514-525`);
   - six kinds have card bodies whose tests require them hidden (`crates/enth-ui/src/editor/cards/bodies.rs:142-167`,
     `crates/enth-ui/tests/bodies.rs:831-976`);
   - the asset kinds `attack` and `grain` play silence in Recreate and lessons, where the editor refuses sound-file drops
     ([editor.md](editor.md) line 423), and an asset cannot travel in an answer code (`crates/enth-challenge/src/answer.rs:1187`);
   - the session guard's tests use `pad` and `glottis` as "the hidden kind" (section 1, the F8 row).

## 1. Every place the flag is read

Found with a search for `.hidden`, `is_hidden(`, `listed()`, `all_kinds_visible`, `enabled_s2a_templates` and
`hidden_kinds` over `crates/`, `xtask/` and `tools/` (107 lines at `58c82ffe`, test names and comments included; the
other matches of the word, such as `.hidden.patch.json`, the solver's hidden variables in `propose/joint.rs` or a
card's hidden parameters in `cards/view.rs`, are unrelated). The two accessors are
`ModuleKind::is_hidden` (`catalogue/mod.rs:1068-1072`) and `ModuleKind::listed` (`mod.rs:1081-1085`, every kind
without the flag, in discriminant order).

### Code that reads it

| Where | What it does with the flag | What listing a kind changes there |
| --- | --- | --- |
| `crates/enth-patch/src/catalogue/mod.rs:1197-1206` (`UnknownKind`'s message) | "the kinds are …" names the listed kinds | the message names it |
| `crates/enth-patch/src/error.rs:642-660` (`all_param_keys`, `kind_keys`) | the near-miss pools for a key no kind has and for an unknown kind | its keys and its key join the pools |
| `crates/enth-cli/src/cmd/info.rs:75-91` (`enth modules`) | lists the kinds without the flag | it is listed (an agent can discover it) |
| `crates/enth-cli/src/cmd/info.rs:138-150`, `crates/enth-cli/src/cmd/explain.rs:140-154` (`unknown_kind`) | `suggest` and `known` draw from the listed kinds | it is suggested and named in `known` |
| `crates/enth-cli/src/aliases.rs:307-316` (`target_keys`) | an unknown target's key pool | its keys join it |
| `crates/enth-cli/src/guide.rs:79-96` (test) | the ops page must name every listed kind in backticks | `crates/enth-cli/src/guide/ops.md:48-52` must name it; the page must stay ASCII and under 8 KB (`guide.rs:68-77`; 5,768 bytes today) |
| `crates/enth-learn/src/coverage.rs:55-66` (`Group::all`) | lesson coverage counts the listed kinds' tables | it is a coverage hole until a lesson teaches the table and each Basic-tier parameter with a non-patch check (`coverage.rs:20-23`). CI runs coverage as a report only (`.github/workflows/lessons.yml:16-17`, `96-98`), and AGENTS.md line 27 asks for a lesson anyway |
| `crates/enth-learn/src/predicate.rs:180-188` (`has <kind>`) | accepts every kind by key; only its error lists the listed ones | the error names it |
| `crates/enth-session/src/frozen.rs:1-28`, `33-54`, `100-111` | while a Recreate round, a duel or a lesson is live, refuses a preset holding a hidden kind and an `AddModule` of one | **it may enter rounds, duels and lessons** |
| `crates/enth-ui/src/editor/browser.rs:498-502` | the restricted browser refuses a preset holding a hidden kind | such a preset loads (starters stay out of restricted modes by their own rule, [editor.md](editor.md) line 491) |
| `crates/enth-ui/src/editor/add_module.rs:144-148` (`kinds`) | the regular Add menus are the listed kinds | it is in every Add menu, Recreate's and a lesson's included |
| `crates/enth-ui/src/editor/experimental.rs:40-47` (`kinds`), `add_module.rs:101-110` | the "Experimental" submenu offers the hidden kinds while the switch is on | it leaves the submenu |
| `crates/enth-ui/src/editor/experimental.rs:49-106` (`line`) | an exhaustive match: a plain line for each hidden kind, `None` for a listed one | its arm moves to the `None` arm (its test, `experimental.rs:127-149`, requires it) |
| `crates/enth-solver/src/create/s2a.rs:86-102` (`all_kinds_visible`, `enabled_s2a_templates`; called from `crates/enth-cli/src/cmd/create.rs:782`, `crates/enth-plugin/src/create.rs:203`, `tools/datagen/src/gr3.rs:171`) | create proposes an S2a template only when none of its kinds is hidden | nothing today: no template holds a hidden kind (`s2a.rs:23-44`; growl, reese, wobble, fm_bass), and its test (`s2a.rs:293-309`) holds either way. It is the gate a future template with one would use |
| `xtask/src/agent_eval/audit.rs:172-203` | the discovery report marks a goal's required kind that `enth modules` lacks | a goal may require it without the "hidden" warning |
| `xtask/src/cost.rs:276` | writes "(hidden)" after the kind in `docs/dsp/cost.md`'s table (lines 68-81) | the marker goes at the next `cargo xtask cost --write` (or by hand) |

### Tests that pin today's state

Each of these fails, or quietly weakens, when a kind is listed, and changes in the listing commit.

| Test | What it pins | Change for a listed kind |
| --- | --- | --- |
| `crates/enth-patch/src/catalogue/mod.rs:1405-1464` | each later kind's number, section and `is_hidden()` | drop that kind's `is_hidden` assert |
| `mod.rs:1467-1494` (`the_wid_kinds_are_appended_hidden_and_global`) | `width`, `reverb_send`, `delay_send` hidden | drop the assert for a listed one |
| `mod.rs:1496-1521` (`every_kind_is_listed_since_s2a`) | `listed() == ALL[..18]`, `ALL[18..]` hidden, the unknown-kind message | the slice bounds and the message |
| `crates/enth-patch/tests/catalogue.rs:122-169` | insta snapshots of the listed kinds (`catalogue`) and the hidden ones (`reserved_kinds`) | the kind moves from one snapshot to the other |
| `crates/enth-patch/tests/catalogue.rs:344-369`, `371-379` (`print_markdown`, `print_reserved_markdown`; ignored, run by hand) | the first prints the listed kinds' tables for [dsp/catalogue.md](dsp/catalogue.md), the second S2a's and the hidden kinds' for each `docs/dsp/<kind>.md` | the kind's table moves from the second printer to the first |
| `crates/enth-challenge/src/answer/tests.rs:60-69` | the SHA-256 of `result-params-v1` | the new hash (an append moves it on purpose; `f1e_entries_are_unchanged`, `72-102`, still holds) |
| `answer/tests.rs:108-161` (`result_params_v1_covers_the_catalogue`) | a listed kind needs a row that matches the catalogue (line 153) | passes once the row is right; it checks keys, order, defaults and codings |
| `answer/tests.rs:174-206` (`the_widths_cover_the_patch_model_and_the_catalogue`) | every kind after S2a is hidden and has no row | the slice bound and `kind_row(..) == Some(row)` |
| `answer/tests.rs:694-699` (the op fuzz) | adds random modules of the listed kinds and round-trips the code | exercises the new row (no edit) |
| `crates/enth-challenge/tests/reserved_kinds.rs:11-13` (`later`) | generator v1 never draws S2a's kinds "or any kind still hidden" | weakens: write `later` as "every kind after F1e's seven" so v1 stays checked against a listed kind |
| `crates/enth-cli/tests/reserved_kinds.rs:24-60`, `94-119` | the exact hidden and listed lists; no suggestion of `vocal` for `vocl` | the lists; for `vocal`, the near miss now suggests it |
| `crates/enth-cli/tests/snapshots/`: `modules.snap`, `modules_table.snap`, `e2e_modules_json.snap`, `e2e_modules_table.snap`, `err_unknown_kind.snap`, `err_explain_unknown_kind.snap` | `enth modules` and the unknown-kind lists | gain the kind (read each diff, then accept) |
| `crates/enth-cli/tests/explain.rs:25-40`, `crates/enth-cli/tests/audio_routes.rs:63-67` | every parameter of a listed kind explains; no listed kind but `wt` has an audio input | newly exercise the kind (no edit expected; none of the fourteen has an audio parameter) |
| `crates/enth-learn/tests/predicate.rs:24-45`, `260-288` | every parameter of a listed kind parses in a predicate | newly exercise the kind (no edit expected) |
| `crates/enth-ui/src/editor/add_module.rs:691-719` | the regular menus' counts per section, `[3, 5, 7, 3]` | the count of the kind's section |
| `crates/enth-ui/src/editor/experimental.rs:127-149` | the submenu's counts per section, `[6, 3, 4, 1]`; `line(listed) == None` | the count; the `line` arm |
| `crates/enth-ui/tests/add_module.rs:166-185` | every listed kind added and removed from the header with one undo step each | newly exercises the kind (no edit expected: the card title each kind gets is already in the test's table, `add_module.rs:115-163`) |
| `crates/enth-ui/tests/experimental.rs:353-357`, `401`, `448-486`, `487-501` | adds `modal` from the submenu; hovers `width` in a full section; adds `attack` and `grain` from it; the two menu snapshots (hovering `glottis`) | re-point each to a kind still hidden; re-render `experimental_menu_off.png` and `experimental_menu_on.png` |
| `crates/enth-ui/src/editor/cards/bodies.rs:142-167`, `crates/enth-ui/tests/bodies.rs:831-976` | every kind with a card body (`spectrum`, `pad`, `partials`, `modal`, `attack`, `grain`) is hidden, in no lesson and no generated patch | rewrite for a listed body kind (section 5) |
| F8 guard tests: `crates/enth-ui/tests/guards.rs:80-200`, `crates/enth-session/tests/game.rs:2373-2590`, `crates/enth-session/tests/learn.rs:1201-1300`, `crates/enth-session/src/frozen.rs:184-200`, `crates/enth-plugin/src/tests_game.rs:538` | use `pad` (and `glottis`) as the hidden kind a round or a lesson refuses | re-point to a kind still hidden when `pad` or `glottis` is listed; when the last kind is listed the guard has nothing to refuse and these tests need a test-only answer (section 7) |
| `crates/enth-plugin/src/init.rs:41-54` | every listed kind but S2a's is in Init | write the loop over P1's seven (`ModuleKind::ALL[..7]`) |
| `crates/enth-session/tests/presets.rs:1144-1153` | no factory preset holds a hidden kind | loosens; stays true |

## 2. What listing does not touch

- **Recreate's generator, duels and the daily challenge.** Generator v1 "never disables a module the start has on, and
  never adds or removes one" (`crates/enth-challenge/src/random.rs:34-36`); its start is a frozen copy of template 0
  (`random.rs:94-96`, `starter-v1.patch.json`), and what it reads from the catalogue is pinned in
  `random/catalogue-v1.txt` (`random.rs:46-52`). No hidden kind is in template 0, so listing one moves no target, no
  fingerprint and no code. `crates/enth-challenge/tests/reserved_kinds.rs` checks it over 300 seeds (see the `later`
  row above).
- **`mask_v1.rs`.** `crates/enth-challenge/tests/msk_frozen/mask_v1.rs` is the frozen oracle of the v1 mask; its only
  allowed edit is an appended kind or source in two exhaustive matches (`tests/msk_frozen_pin.rs:23-30`), which every
  lane from VOX to LAG did when it appended its kind (header, `mask_v1.rs:1-12`). Listing appends nothing, so it never
  edits this file.
- **Today's mask needs rules before a target holds one of these kinds, not for the listing itself.**
  `src/random/mask.rs` gives `vocal` real rules (`mask.rs:514-525`) and every other later kind the placeholder
  `Observable` (`mask.rs:544-571`). Harmless while no generated or lesson target holds one. But a lesson's `recreate`
  step on a patch that holds one would ask the player to match things nobody can hear: its `seed` and `phase` (for
  `osc` these are nuisances), a first generator's `level` (for `osc` and `noise` a gauge; `mask.rs:451-471`), and every
  parameter of `width`, which the mid-only score cannot hear (`mask.rs:8-9`; width leaves the mono fold-down
  untouched, [dsp/width.md](dsp/width.md) line 8). Rules go in `src/random/mask.rs` only; `tests/msk_v1_masks.rs`
  proves no v1 patch moves.
- **Sound-to-patch.** Template 1 (`crates/enth-challenge/src/random/v2.rs:11-15`), the `ds2` sampler, the S2a bank
  (format 2 stores template 1's values and pins its SHA-256: `crates/enth-solver/src/nearest/v2.rs:5-7`, `232-268`),
  layout 1 and layout 2 (`crates/enth-solver/src/propose/decode.rs:3946-3960` pins `layout-v2.txt`) and the model hold
  no hidden kind. Listing changes none of them, and no model will propose a listed kind: that needs a new template, a
  layout 3 and a model trained on it ([phase-s2b.md](phase-s2b.md); [dsp/vocal.md](dsp/vocal.md) lines 12-14 for why
  these were new kinds and not new parameters).
- **Create's templates.** The gate in `create/s2a.rs:86-102` is the only solver code that reads the flag, and none of
  the four S2a templates holds a hidden kind.
- **The ear games.** Their pools are the starter's own parameters (`crates/enth-challenge/src/ear/ladder.rs:508-546`).
- **The structure score's passes.** Every kind already has its pass (`crates/enth-challenge/src/score/matching/families.rs:204-243`);
  only `formant` ~ `vocal` is linked (`families.rs:193-199`). The other links are open decisions recorded there
  (`families.rs:48-57`): a send for its effect, `osc` or `wt` ~ `spectrum`, `osc` ~ `glottis`, `spectrum` ~ `pad`.
  A link only pairs leftover modules of its two kinds (rule 2, `families.rs:18-21`), so it changes no score of a pair
  without the kind, and no v1 pair at all (rule 4, `families.rs:27-29`).
- **The engine and its renders.** Listing changes no DSP and no golden. INT-S2a bumped `ENGINE_VERSION` once when it
  listed S2a's kinds, because their DSP had landed without a bump ([phase-s2.md](phase-s2.md) line 121); the fourteen
  kinds here landed the same way (both constants are still `0.4.0`: `crates/enth-engine/src/lib.rs:69`,
  `crates/enth-patch/src/file/mod.rs:84`). The stamp is a record that nothing reads ([design.md](design.md) line 67;
  a long challenge code from another engine only warns, `crates/enth-challenge/src/code.rs:98-100`). Whether to bump
  is a decision (section 7).

## 3. The answer-code rows decide the order

The answer code (R5's duels) writes an added module's kind and its non-default values by index into the frozen,
append-only table `RESULT_PARAMS_V1` (`crates/enth-challenge/src/answer.rs:57-62`, `621-648`). Three facts make it
the one frozen piece that listing must extend:

- **A listed kind needs a row** (`answer/tests.rs:151-154`), or the encoder refuses every answer that adds one
  (`answer.rs:1149-1153`, "module kind … is not in layout 1") and a decoder reads it as `answer_too_new`
  (`answer.rs:1451-1460`). The session guard keeps hidden kinds out of rounds today, which is why they need no row yet.
- **Rows are positional.** `kind_row` maps kind *k* ≥ 7 to row *k* + 2 and returns `None` past the table's end
  (`answer.rs:655-665`); compile-time asserts require every row to name the kind at its position (`answer.rs:667-692`).
  So the row of `glottis` (24) can only exist once the rows of 18–23 do. A row may be appended while its kind stays
  hidden (lane CAT added S2a's eleven rows while they were hidden: `answer/tests.rs:148-150`).
- **A row freezes its kind.** `result_params_v1_covers_the_catalogue` (`answer/tests.rs:108-161`) requires each row to
  match the live catalogue: the same keys in the same order, the same default bits, a coding that holds every value.
  After a row is appended, a parameter can only be appended to the kind; a changed default, a reordered key or an enum
  that outgrows its field is a new layout (`answer.rs:105-106`, `621-626`). No friend build has been cut, so no code
  has travelled yet ([r5-gates.md](r5-gates.md) line 16), but the table is treated as frozen from its pin.

What this means for the plan:

- List in discriminant order, or append the rows below a listed kind in the same change and accept that those kinds'
  tables are frozen while they are still hidden.
- **Settle a kind's defaults before its row.** The listening is what may change them.
- Row sizes (parameters against the 63 a row holds, `answer.rs:98`): `vocal` 15, `width` 4, `reverb_send` 17,
  `delay_send` 16, `spectrum` 60, `safety` 4, `glottis` 13, `partials` 57, `modal` 57, `pad` 62 (one left, as
  [dsp/pad.md](dsp/pad.md) line 161 says), `string` 10, `attack` 9, `grain` 13, `lag` 7. All fit (the width test
  checks every kind already, `answer/tests.rs:253-259`).
- Codings that are not a plain float (from the catalogue snapshot, by the table's own conventions: an enum gets the
  bits for one more item, `seed` is `int(0, 16)` as in `osc` and `wt`): `vocal` `structure`, `bandwidth` enum 2 →
  `item(_, 2, _)`; `reverb_send` `pre_sync` toggle, `pre_beats` enum 9 → bits 4; `delay_send` `sync`, `ping_pong`,
  `pre_sync`, `duck_feedback` toggles, `beats` enum 18 → bits 5, `pre_beats` enum 9 → bits 4; `spectrum` `phases` enum 2
  → 2, `phase_mode` enum 3 → 2, `seed` int 0–65535 → 16; `glottis`, `partials`, `pad` `phase_mode` enum 3 → 2, `seed`
  → 16; `attack` `track` toggle, `root` int 0–127 → 7; `grain` the same and `seed` → 16; `lag` `shape`, `start`,
  `polarity`, `scope` enum 2 → 2 each. `width`, `safety`, `modal` and `string` are floats only.

## 4. Listing one kind: the exact change, worked for `vocal`

`vocal` is the example because its row is the next one (row 20). For another kind, do the same and add its own steps
from [section 5](#5-the-kinds). One commit, gated as a whole.

1. **The flag.** `crates/enth-patch/src/catalogue/mod.rs:787-789`: `hidden: true` → `hidden: false`, and the comment
   says who listed it and when. Update the docs that name the hidden kinds: the field's doc (`mod.rs:511-518`), the
   enum's comment (`mod.rs:447-449`), the module doc (`mod.rs:32`).
2. **The answer-code row.** In `crates/enth-challenge/src/answer.rs`, after `LADDER_V1` (line 619), and in the table
   (`627`, `647`):

   ```rust
   /// `vocal` (lane VOX's kind 18).
   const VOCAL_V1: &[ResultParam] = &[
       f("f1", 850.0),
       f("f2", 1610.0),
       f("f3", 2700.0),
       f("shift", 0.0),
       f("resonance", 50.0),
       item("structure", 2, 0.0),
       item("bandwidth", 2, 0.0),
       f("level1", 0.0),
       f("level2", 0.0),
       f("level3", 0.0),
       f("breath", 0.0),
       f("consonant", 0.0),
       f("consonant_freq", 6000.0),
       f("consonant_width", 4.0),
       f("mix", 100.0),
   ];

   pub const RESULT_PARAMS_V1: [(&str, &[ResultParam]); 21] = [
       // … the twenty rows as they are …
       ("ladder", LADDER_V1),
       ("vocal", VOCAL_V1),
   ];
   ```

   The defaults are the catalogue's (`crates/enth-patch/src/catalogue/vocal.rs:58-114`). Then in
   `answer/tests.rs`: the pinned hash (line 65; the failing assertion prints the new one), and in lines 183-206
   `ALL[s2a_end..]` → `ALL[s2a_end + 1..]` and `kind_row(ModuleKind::Vocal)` → `Some(20)`. Update the table's doc
   (`answer.rs:621-626`) and `crates/enth-challenge/tests/reserved_kinds.rs:11-13` (`later`, section 1).
3. **The catalogue's tests and snapshots.** `catalogue/mod.rs:1496-1521`: `ALL[..18]` → `ALL[..19]`, `ALL[18..]` →
   `ALL[19..]`, and `, vocal` after `ladder` in the message; the comment at 1405-1408. Run
   `cargo test -p enth-patch --test catalogue`, read the two snapshot diffs (`vocal` leaves `reserved_kinds` and joins
   `catalogue`), accept.
4. **The CLI.** `crates/enth-cli/src/guide/ops.md:50` adds `` `vocal` `` to the `voice_fx` line (ASCII only).
   `crates/enth-cli/tests/reserved_kinds.rs`: drop `"vocal"` from the hidden list (lines 26-44) and its message, add it
   after `"ladder"` in the listed one (50-53), and turn line 118 around (`vocl` now suggests `vocal`); rename the test
   at 94. Accept the six snapshot diffs listed in section 1 after reading them.
5. **The editor.** `crates/enth-ui/src/editor/experimental.rs`: delete the `K::Vocal` arm (52-54) and add `| K::Vocal`
   to the `None` arm (88-105); in its test, `[6, 3, 4, 1]` → `[6, 2, 4, 1]` (148) and the comment above it.
   `crates/enth-ui/src/editor/add_module.rs:713-718`: `[3, 5, 7, 3]` → `[3, 6, 7, 3]`, and the doc at 700-701.
   Re-render `experimental_menu_off.png` and `experimental_menu_on.png` (`crates/enth-ui/tests/experimental.rs:488-501`)
   under lavapipe and look at both. The comment at `crates/enth-ui/tests/add_module.rs:137`.
6. **The plugin's Init test.** `crates/enth-plugin/src/init.rs:48-49`: loop over `ModuleKind::ALL[..7]` (P1's seven)
   instead of `listed()` without S2a's kinds.
7. **A lesson.** One lesson that teaches `vocal`'s table and its Basic-tier parameters (`f1`, `f2`, `breath`,
   `consonant`) with a sound, recreate or ear check (`crates/enth-learn/src/coverage.rs:8-23`), in a pack under
   `content/lessons/` (the pack's pin moves: `cargo xtask pack`), with its row in `content/lessons/PLAN.md`. The gate runs
   `lesson-check` when `content/lessons/` changes; run `cargo xtask lesson-check --cross --solve <pack>` and
   `cargo xtask lesson-coverage` too.
8. **An agent eval** (AGENTS.md line 27, "an agent eval when the module is user-facing"): a goal under
   `content/agent-evals/goals/` that `requires` it, its witness, and the eval version in `content/agent-evals/eval.toml`
   ([agent-evals.md](agent-evals.md) lines 3-7); `cargo xtask agent-eval audit`.
9. **Docs.** [dsp/vocal.md](dsp/vocal.md) (status line 3, "Behaviour other lanes must know" 129-136, "Listing it"
   152-154); [dsp/catalogue.md](dsp/catalogue.md) (move its table to the listed part with `print_markdown`,
   `crates/enth-patch/tests/catalogue.rs:344-369`); [editor.md](editor.md) line 482 (the Experimental list);
   [README.md](README.md) line 5 and its `dsp/` per-kind row; [dsp/cost.md](dsp/cost.md) line 68 (the marker); the status table in
   `crates/enth-engine/src/modules/mod.rs:40`; this page's [verdicts](#verdicts).
10. **Not needed for `vocal`:** a mask rule (it has one), a family link (it has one), a card-body test change, a guard
    test change, a golden (it has five: `tests/golden/cases/vocal-*.toml`), a cost case (every kind has a budgeted one,
    `crates/enth-engine/benches/cost.rs:18-19`).

The gate for this commit is the full lane gate: an `enth-patch` change selects nearly every crate's tests
(`cargo xtask affected`), `enth-ui` and `enth-plugin` again with `--all-features`, and the lesson tool.

## 5. The kinds

Each entry: what it is (what it does, never how it sounds), its kit, the listening so far, what a listener must judge,
the risks of listing it, and what its listing needs beyond [section 4](#4-listing-one-kind-the-exact-change-worked-for-vocal).
"Basic" is the Basic-tier parameters a lesson must teach. Kits run from a release `enth` (`$ENTH`); their READMEs
have the commands and the measurements.

### `vocal` (18, voice effect, lane VOX)

- **What:** a vowel filter per voice: three formants with their own levels and widths, a parallel or cascade
  structure, and its own noise as breath through the formants and a consonant band beside them ([dsp/vocal.md](dsp/vocal.md)).
- **Kit:** `content/vox/` (seven patches; README lines 17-37), and with `glottis` the blind kit `content/glo/`.
- **So far:** the December 15 reviewer ran the GLO kit blind at G4 and preferred some variants
  (agent-feedback-backlog.md line 29), and used a `glottis` into cascade `vocal` patch in the owner's arrangement
  (line 11). The owner has not listened.
- **Judge:** the README's questions (line 37): whether the onset's breath comes before the vowel or sits on it,
  whether the [y]→[u] glide is clearer, whether the sustain is no brighter or hissier than before, whether the "th"
  overlaps the vowel without a click; and the cascade against the parallel bank, including whether its measured loss
  above 4 kHz (README's "Measured", the 4–8 kHz column) is heard, which decides whether an F6 or a shelf is wanted
  (VOX's decision 5, not published).
- **Risks:** peaks `M` above the input, +13.5 dB at the defaults and +25.5 dB with a level at +12 dB, with no limiter
  (`dsp/vocal.md` line 133); in a stereo plan its noise differs per channel (line 135, VOX's open decision 3). Once
  listed it can be added in a Recreate round, so a player can make a loud patch; that is true of other kinds too.
- **Needs:** section 4 as written. Basic: `f1`, `f2`, `breath`, `consonant`.

### `width` (19, effect, lane WID)

- **What:** stereo width by frequency after the voices: the side below a crossover removed, above it kept or widened,
  plus a decorrelated "stereoize" that cancels in mono ([dsp/width.md](dsp/width.md)).
- **Kit:** `content/kits/wid/` (`width-before`, `width-after`; README lines 20-32: the mid, the side, the side below
  150 Hz unmatched).
- **So far:** impressions of the width pair and the sends "as a chain" (backlog line 33). In all seven starters
  (each starter's `fx`: `width1`, `reverb_send1`, `delay_send1`, `safety1`; [editor.md](editor.md) line 483).
- **Judge:** whether the mid of the two is the same, whether the side's low end is gone and the highs as wide; whether
  `stereoize` at high settings smears transients (`dsp/width.md` line 97 asks for that judgment).
- **Risks:** no `mix` (rule 4's exception: WID's decision 1, a blend would notch at the crossover); its parameters are
  not observable by the mid-only score, so the mask must call them dead or gauges before a lesson uses it in a
  `recreate` step (section 2); `tests/experimental.rs:401` hovers it as a hidden effect.
- **Needs:** row `WIDTH_V1` (4 floats) after `vocal`'s; the Fx counts (one more in `add_module.rs:713-718`, one
  fewer in the submenu's, `experimental.rs:148`); mask rules; re-point `experimental.rs:401`. Basic: `crossover`, `low_width`, `high_width`.

### `reverb_send` (20, effect, lane WID)

- **What:** the reverb with a pre-delay on its input and its wet path ducked by the dry signal; its first ten
  parameters are the reverb's ([dsp/send.md](dsp/send.md) line 29).
- **Kit:** `content/kits/wid/` (`reverb-before`, `reverb-after`, `reverb-after-bloom`; README lines 20-32).
- **So far:** as `width` (backlog line 33).
- **Judge:** whether the notes are clearer with the send and the tail still fills the gaps; whether the default
  300 ms release should be shorter or the default wet higher (`dsp/send.md` line 144, WID's decision 3). **This is a
  default: settle it before the row.**
- **Risks:** no `mix` (`dry`/`wet`, as the reverb; `dsp/send.md` line 141); `dry` should be a gauge in the mask, as
  `reverb.dry` is (`mask.rs:480-483`); whether it may stand in for a `reverb` in the structure score is open
  (`families.rs:48-52`).
- **Needs:** row (17; `pre_sync` toggle, `pre_beats` bits 4); mask rule for `dry`; the link decision. Basic: `wet`,
  `room`, `decay`, `pre_delay`, `duck`.

### `delay_send` (21, effect, lane WID)

- **What:** the delay with a pre-delay and its echoes ducked by the dry signal (optionally its feedback too); its
  first seven parameters and its `mix` are the delay's (`dsp/send.md` line 29).
- **Kit: none.** Its only listening material is the starters and the golden case `delay-send-duck`. The checklist
  builds a pair from the WID kit's patch (a `delay` against a `delay_send` at their defaults, which differ only by the
  duck): [hidden-kinds-checklist.md](hidden-kinds-checklist.md).
- **So far:** heard in the starters' chain only (backlog line 33).
- **Judge:** whether the echoes come up in the gaps and stay out from under the notes; `duck_feedback` on a busy
  phrase; the same release default question as the reverb send.
- **Risks:** `sync` and `beats` need the rules `chorus` has (`mask.rs:534-543`) so a synced `time` is not counted.
- **Needs:** a kit or the checklist's pair first; row (16; four toggles, `beats` bits 5, `pre_beats` bits 4); mask
  rules; the link decision (`delay` ~ `delay_send`). Basic: `sync`, `beats`, `feedback`, `duck`.

### `spectrum` (22, generator, lane SPC)

- **What:** a pitched oscillator drawn as two sets of 24 harmonic levels, A and B, with an equal-power `morph` between
  them ([dsp/spectrum.md](dsp/spectrum.md)).
- **Kit:** `content/spc/` (a harmonic handover, three versions at C3 and G4; README lines 17-28), and part 1 of
  `content/snp/` (spectra read from a sound by `enth spectrum`; README lines 35-49).
- **So far:** the reviewer heard the `morph-lead` starter and "did not isolate spectrum from the rest of the morph
  chain" (backlog line 30).
- **Judge:** whether the linear version's 1.1 dB dip is audible; whether the two equal-power versions sound alike;
  whether the handover reads as one vowel turning into another; whether two snapshots follow the original better than
  hand-set spectra (snp part 1).
- **Risks:** a card body (harmonic bars): `bodies.rs:142-167` and `tests/bodies.rs:831-976` require it hidden and in no
  lesson; a 60-parameter row freezes the 24 + 24 levels and their defaults, so the harmonic count is final; the peak
  normalisation (SPC's decision 2) is open;
  `seed`, `phase`, `phase_mode` and a first generator's `level` need mask rules; a level or macro change rebuilds its
  table at plan compile, 4–7 ms (SPC's decision 3).
- **Needs:** row (60); mask rules; the body tests rewritten to "a body kind is offered in its menu and a lesson may hold
  it"; links `osc`/`wt` ~ `spectrum` decided. Basic: `morph`, `semi`, `fine`, `level`.

### `safety` (23, effect, lane SAF)

- **What:** a zero-latency limiter the engine runs last, after `master.level`, that keeps sample peaks under a ceiling
  and passes everything below its knee bit for bit ([dsp/safety.md](dsp/safety.md)).
- **Kit:** `content/saf/` (five BEFORE/AFTER pairs; README lines 19-31, including the clipped 24-bit BEFORE).
- **So far:** "I did not compare the limiter in isolation" (backlog line 33). In all seven starters.
- **Judge:** whether there is pumping after a chord's attack (20 ms hold, 200 ms release) or distortion on a bass's
  first cycles, how a ringing filter changes when 10 dB comes off it, and the limited version against the clipped one
  (the README's questions, line 31).
- **Risks:** **its place is undecided**: a listed kind, a default in new patches, or an engine setting (SAF's
  decisions 1-2; [roadmap.md](roadmap.md) line 246). The defaults are open too: the knee starts at −4 dBFS, so `init`
  as it comes loses 0.04 dB (`dsp/safety.md` line 96), and only a −3 dBFS ceiling guarantees 0 dBTP (line 73). It is
  the only kind no golden case holds (`tests/golden/tests/resume.rs:14`, `228`; the starter checks cover it). No
  Basic-tier parameter, so its lesson teaches the table alone.
- **Needs:** the placement decision first. Its row (4 floats) is needed by every later kind's row whatever the
  decision, so it can be appended while `safety` stays hidden. A golden case if listed.

### `glottis` (24, generator, lane GLO)

- **What:** a voice's pulse source before the mouth shapes it: an LF glottal pulse from pressed to breathy (`rd`),
  pulsed breath noise, flutter, jitter and shimmer; made to feed `vocal` ([dsp/glottis.md](dsp/glottis.md)).
- **Kit:** `content/glo/`, blind by design (`python3 blind.py --seed N`; README lines 17-39), and `content/sng/` (the
  sung-lead starter's phrase in seven versions; README lines 46-65).
- **So far:** one blind run by the reviewer (backlog line 29) and use in the owner's arrangement (line 11); the
  `sng` kit is unheard (line 41).
- **Judge:** the GLO README's questions (line 39): voice or reed in the sustain, air and voice starting together at the
  onsets, the nasal [n], the vowels' body at G4; and in `sng`, the closure, the pickup and the fade.
- **Risks:** `seed`, `phase`, `phase_mode` and a first generator's `level` need mask rules; the guard tests use it with
  `pad` (`frozen.rs:189-195`); `tests/experimental.rs:499` hovers it in a snapshot.
- **Needs:** rows for 22 and 23 first; row (13); mask rules; re-point the tests; link `osc` ~ `glottis` decided (GLO's
  decision 2). Basic: `rd`, `semi`, `fine`, `level`, `breath`.

### `partials` (25, generator, lane SNP)

- **What:** a bank of 16 sine partials per voice, each with its own ratio to the note, level and decay
  ([dsp/partials.md](dsp/partials.md)); `enth spectrum --partials` reads them from a sound.
- **Kit:** `content/snp/` part 2 (a glass and a handbell, read and replayed; README lines 35-49; `make_kit.py` writes
  the original sounds first, with numpy and scipy), and `content/res/` (as a BEFORE beside `modal`).
- **So far:** "Modal and partials both …" (backlog line 31), on the RES kit.
- **Judge:** whether the glass and the bell ring as one struck object with their own decays; whether the bell's 2.5 Hz
  beating is there (AFTER) or not (AFTER2, 1 s windows); how much the missing strike matters.
- **Risks:** a card body (the partial table): the body tests; a 57-parameter row; `seed`, `phase`, `phase_mode`,
  first-generator `level` in the mask.
- **Needs:** row (57); mask rules; body tests. Basic: `semi`, `fine`, `level`.

### `modal` (26, voice effect, lane RES)

- **What:** 16 ringing modes per voice that the voice's own sound strikes, each with its own pitch ratio, level and
  ring time ([dsp/modal.md](dsp/modal.md)).
- **Kit:** `content/res/` (marimba, bar, bell and membrane: `comb`, `partials`, `modal`; README lines 20-31).
- **So far:** backlog line 31 (the reviewer also notes the short ring and the comb's level make decay judgments
  less certain).
- **Judge:** whether the strikes read as the instrument struck (mallet, bar, bell, drum head); whether the attack and
  the ring are one event; whether the decays are natural.
- **Risks:** level: at `gain` 0 dB a held exciter peaks beyond +63 dBFS (`dsp/modal.md` line 94; the default −36 dB
  is measured safe for a 1 ms strike), and RES's decision 1 (an exception to the 0 dB feedback rule) is open; its mode
  levels follow the strike's spectrum (line 140); 2.2 times `comb`'s cost per voice (RES's decision 4); a card body
  (the table); `tests/experimental.rs:353-357` adds it from the submenu.
- **Needs:** row (57); the level decision; body tests; re-point that test. Basic: `semi`, `damping`, `gain`.

### `pad` (27, generator, lane PAD)

- **What:** PADsynth: every harmonic of two profiles spread into a narrow band of `width` cents with seeded random
  phases and baked into long looping tables, with a level-flat `morph` and a stereo `spread` ([dsp/pad.md](dsp/pad.md)).
- **Kit:** `content/pad/` (a choir and a string pad, four versions each; README lines 19-30).
- **So far:** backlog line 30 (the pad comparison against the wavetable unison).
- **Judge:** the README's questions (line 30): many voices or one with a chorus, slow motion or a regular wobble, wide
  and mono-compatible, the morph's level, and **whether the loop repeats audibly** (0.9 s at low notes).
- **Risks:** memory chosen by the values, up to 30 MB per module and 120 MB per patch; every structural edit
  recompiles in 30–90 ms and is heard up to about 0.1 s late (`dsp/pad.md` lines 79-80; PAD's decisions 1 and 3); it turns on
  the stereo voice path, which doubles every voice module's cost (decision 2); a 62-parameter row leaves one slot;
  **it is the hidden kind the F8 guard tests use** (section 1, last table); a card body.
- **Needs:** row (62); mask rules (`seed`, `phase_mode`, first-generator `level`); body tests; the guard tests moved to
  another hidden kind; link `spectrum` ~ `pad`. Basic: `morph`, `semi`, `fine`, `level`, `width`, `spread`.

### `string` (28, voice effect, lane STR)

- **What:** an extended Karplus-Strong string per voice that the voice's sound excites, with a decay time, damping,
  stiffness and a pick position ([dsp/string.md](dsp/string.md)).
- **Kit:** `content/str/` (guitar-, piano- and harp-like, `comb` against `string`, across four octaves and a bent
  phrase; README lines 20-30).
- **So far:** backlog line 31.
- **Judge:** one string across four octaves (where the comb changes with the period); whether the piano-like stiffness
  reads as a piano's or as out of tune; the harp near the bridge; bends and vibrato with no click or zipper.
- **Risks:** about 220 instructions per voice-sample under pitch modulation, 299 with `stiffness` (STR's decision 2);
  the phrase judge reads pitch from generators only, so it misses a string's `semi`, `keytrack` and stiffness
  (STR's decision 4).
- **Needs:** rows for 25-27 first; row (10 floats). Basic: `semi`, `decay`, `damping`, `gain`.

### `attack` (29, generator, lane TEX)

- **What:** a short sound kept inside the patch, played once at each note's start, at its own speed or the note's
  pitch ([dsp/attack.md](dsp/attack.md), [assets.md](assets.md), ADR-0008).
- **Kit:** `content/tex/` (a): `pluck-before`, `pluck-attack` (40 %), `pluck-attack-low` (10 %); README lines 13-33.
- **So far:** the reviewer heard `pluck-attack` (backlog line 32); nobody has heard `pluck-attack-low` (README line 3).
- **Judge:** pick or hammer, or a separate tick; too loud at velocity 100, still there at 40; **the default level**:
  the catalogue's `level` default is 100 % and the page suggests about 10 % in a sparse mix (`dsp/attack.md`
  lines 111-127). Settle it before the row.
- **Risks:** **in Recreate and lessons it plays silence**: the editor refuses sound-file drops there ([editor.md](editor.md)
  line 423), so a player's `attack` has no sound; an agent that stores one through the CLI makes its duel answer
  unencodable (`SetAsset` and `UseAsset` are not encoded, `answer.rs:1187`); a lesson patch must carry the asset
  inside its pack (ADR-0008's caps: 8 entries, 131,072 frames); a card body (the waveform) and
  `tests/experimental.rs:448-486`.
- **Needs:** a decision whether asset kinds belong in Recreate and duels at all (section 7); row (9; `track` toggle,
  `root` int bits 7). Basic: `level`, `semi`, `fine`.

### `grain` (30, generator, lane TEX)

- **What:** a cloud of short grains read from a sound kept inside the patch, with seeded position, pitch and pan
  spreads; stereo ([dsp/grain.md](dsp/grain.md)).
- **Kit:** `content/tex/` (b) and (c): `pad-before`, `pad-grain`, `pad-grain-solo`, `pad-grain-stripped`.
- **So far:** the reviewer heard `pad-grain` (backlog line 32).
- **Judge:** whether the pad moves without noise laid over it, whether the spread widens it, whether the cloud follows
  the chord; that the stripped patch is the pad without its layer, with no click or gap.
- **Risks:** as `attack` (silent in Recreate, assets not in answer codes, packs); cost: about 278 instructions per
  voice-sample at its defaults, and a dense cloud at 16 voices is 1.7 times G1's whole budget (`dsp/grain.md` line 103);
  `seed` in the mask; a card body.
- **Needs:** as `attack`; row (13). Basic: `level`, `position`, `length`, `density`, `semi`, `fine`.

### `lag` (31, modulator, lane LAG)

- **What:** a slew modulator: its output follows its own `input` parameter (where a macro or any source is routed)
  with separate rise and fall times, per voice or global ([dsp/lag.md](dsp/lag.md), [ADR-0010](adr/0010-lag-modulator.md)).
- **Kit:** `content/lag/` (a closure made by one macro jump, direct against through a `lag`; README lines 16-25). Its
  patches use the hidden `glottis`.
- **So far:** nobody (README line 3).
- **Judge:** jumps against movements; whether a 25 ms closure and an 80 ms opening read as a consonant-like closure and
  voicing coming back; whether level and formant move as one gesture.
- **Risks:** ADR-0010 is still proposed (LAG's decision 1); the macro's own 10 ms smoothing stays in front of it
  (decision 2); its mask treatment is the modulators' fallback (`mask.rs:565-571`).
- **Needs:** every earlier row; ADR-0010 accepted; row (7; four enums bits 2). The submenu's Modulators count goes to
  0. Basic: `input`, `rise`, `fall`.

### `tract` (32, voice effect, lane V3F): added after this plan

- **What:** Klatt's cascade with four movable formants and a width in Hz for each, the breath through its own bank at
  the vowel's centres (its own widths and a gain per formant), two consonant bands beside both with both edges
  pre-warped, and `voice`, `breath` and `consonant` amounts ([dsp/tract.md](dsp/tract.md)); the backlog's High row 1
  again, as a kind of its own so no `vocal` patch changes.
- **Kit:** `content/tract/` (VOX's cascade "you" and "th" as the BEFORE, the tract's AFTER, "sh" with one band and two,
  a whisper; README "Listen").
- **So far:** nobody (README line 3).
- **Judge:** the kit README's four questions.
- **Risks:** the cost case's limit is a first estimate until `cargo xtask cost` measures it; the same fast-sweep limit as
  `vocal`'s cascade; no family link or mask rules yet (its mask treatment is the observable fallback).
- **Needs:** an answer-code row (24 parameters, no enums), a lesson, and whether it should be listed beside `vocal`
  at all or replace `vocal`'s cascade use: the owner's call after the two kits are heard.

## 6. The order, and why

| Wave | Kinds | Why here |
| --- | --- | --- |
| 1 | `vocal` | Row 20 is the next one, so nothing else is frozen with it. It already has mask rules and a family link, no card body, no asset, no seed, 15 parameters. It has the most use so far (the reviewer's blind run and arrangement). |
| 2 | `width`, `reverb_send`, `delay_send` | Rows 21-23, small (4, 17, 16). In all seven starters. Their open questions are few and named (the release default, the no-`mix` exceptions, the links); `delay_send` needs a pair first. |
| 3 | `spectrum`, `safety`, `glottis` | `glottis` has the next-best evidence, but its row needs the rows of 22 and 23. `safety`'s row can be appended with it hidden if the owner makes it an engine setting. `spectrum` brings the first body-test rewrite. |
| 4 | `partials`, `modal`, `pad`, `string` | The instrument models: three body kinds, the largest rows (57, 57, 62), `pad`'s memory and latency and the guard tests that use it. |
| 5 | `attack`, `grain` | The asset kinds need a decision on Recreate and duels first, and packs that carry sounds. |
| 6 | `lag` | Unheard; its ADR is proposed; its row is last anyway. |

- **One wave, one listing lane**, after the owner's verdicts on that wave's kits: rows, flags, lessons, tests, docs and
  one gate, as INT-S2a did for eleven kinds at once (commit `4ebdab6d`, 45 files). A lane may stop at the rows of a
  wave whose verdict says "change first".
- **Considered and not recommended:**
  - *All fourteen at once* (INT-S2a's way): it freezes every table before most kits are heard, and puts every body,
    asset and guard rewrite in one gate.
  - *A second flag* (listed in the Synth editor and `enth modules`, still kept out of rounds, duels and lessons): the
    asset kinds and `pad` could then be listed without answer-code rows or lessons. It splits every reader in
    section 1 in two and adds a third state to explain; the "Experimental modules" switch already gives a person the
    editor half. Worth it only if the owner wants agents to discover the kinds before any lesson exists (section 7,
    item 3).
  - *Rows by key instead of by position* (a layout 2 of the answer code): removes the ordering constraint, costs a new
    layout and its readers. Not needed while the waves follow the discriminants.

## 7. Decisions for the owner

1. **Listen first, per wave** (the checklist). Default: no kind is listed without a verdict from the owner (the
   reviewer's impressions count as input, not as the verdict).
2. **`safety`: a listed kind, a default of new patches, or an engine setting?** (SAF's decisions 1-2.) Default: keep
   it hidden and append its row in wave 3; it already sits in every starter.
3. **Asset kinds in Recreate and duels.** Default: list them in wave 5 as they are and say on their menu item that they
   play silence in a round (drops are refused there); the alternative is the second flag above.
4. **Defaults before rows:** the sends' release and wet, `attack.level` (100 % against the 10 % the page suggests),
   `safety`'s knee and ceiling, `modal.gain`. Default: change only what a verdict asks for, before the wave's rows.
5. **Structure-score links:** `reverb` ~ `reverb_send`, `delay` ~ `delay_send`, `osc`/`wt` ~ `spectrum`, `osc` ~
   `glottis`, `spectrum` ~ `pad` (`families.rs:48-57`). Default: add each with its wave, at the "close" tier for the
   sends (their tables start with their effect's).
6. **`ENGINE_VERSION`:** bump once with wave 1, as INT-S2a did (default), or never for a listing.
7. **Mask rules** for every kind with a seed, a phase or a first-generator level, and `width` as not observable.
   Default: in each wave's lane, in `src/random/mask.rs` only.
8. **The last hidden kind.** When wave 6 lists `lag`, nothing is hidden: the switch offers nothing, and the F8 guard
   tests have no kind to refuse. Default: keep the flag and the guard for the next new kind, and give the tests a
   kind that is hidden in tests only (or keep `lag` hidden until a newer kind exists).

## 8. Found on the way (not changed here)

- `crates/enth-engine/src/modules/mod.rs:36-52`, the status table of the kinds after S2a, has no `pad` row.
- [README.md](README.md) line 5 says "31 module kinds: the 18 listed ones and 13 newer ones"; there are 32 kinds
  (`catalogue/mod.rs:1409`) and 14 hidden ones (lane LAG's `lag` is missing from that sentence).
- `delay_send` has no comparison kit (section 5).
- `safety` has no golden case of its own (`tests/golden/tests/resume.rs:14`).
- `crates/enth-challenge/tests/reserved_kinds.rs:11-13` weakens as kinds are listed (section 1).
- [editor.md](editor.md) line 482 names the submenu's sources, voice effects and effects but not its one modulator,
  `lag` (the submenu's counts are `[6, 3, 4, 1]`, `experimental.rs:148`).

## Verdicts

Filled by the coordinator from the listeners' reports (the checklist's form). Empty on 2026-12-20.

| Kind | Listener | Build | Kit, blind? | Verdict | Defaults to change | Date |
| --- | --- | --- | --- | --- | --- | --- |
| | | | | | | |

## How this page was checked

Every `file:line` was read at `f314d264` in this worktree; the search in section 1 was rerun before the commit. After
merging main at `58c82ffe`, every cited file that main had changed (`docs/editor.md`, `docs/design.md`,
`crates/enth-patch/src/file/mod.rs`) was read again and the moved lines re-pointed. The
row sizes and codings in section 3 were read from `crates/enth-patch/tests/snapshots/catalogue__reserved_kinds.snap`
and checked against the conventions of `OSC_V1` and `LFO_V1`; the `VOCAL_V1` block was compared with
`catalogue/vocal.rs` by hand. Nothing was built or run for this page except the checklist's `delay_send` ops, applied
once with an `enth` built on 2026-12-15 (they apply). The code changes in section 4 have not been compiled.
