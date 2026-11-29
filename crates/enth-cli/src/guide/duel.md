# enth guide: duels

A duel is two people playing the same **challenge code** and comparing scores. Nothing goes over a network: a code
is text you move through any chat. Three kinds of code:

| code | made by | says | when to send |
|---|---|---|---|
| challenge (`1080-1000-0002-D9`) | `enth challenge new` | which round to play | first |
| scorecard (`F1...`) | `enth duel result` | a score, submits, time, hints; spoils nothing | when you finish |
| answer (`F2...`) | `enth duel result` | the patch itself | after your friend has played |

## The flow
1. **Start.** `enth duel start <CODE> --out mine.patch.json` writes the round's start patch and prints `pass_mark`
   and `randomized` (the controls the target moved: where to look, never what to set).
2. **Play.** Edit with `enth apply mine.patch.json --set osc1.wave=saw,...`; **submit** with
   `enth compare mine.patch.json --code <CODE>`: `sound` at or above `pass_mark` passes; `differences` says what
   is off. Count your submits. (`enth suggest` gives hints; count them too.)
3. **Share.** `enth duel result mine.patch.json --code <CODE> --submits N [--seconds S] [--hints N]` prints
   `message` (two lines and the `scorecard`: send it now), `answer` (send it later) and `salt` (keep it: `--salt`
   makes the same answer code again; a new salt gives a code the scorecard does not match).
4. **Read their scorecard.** `enth duel verify '<their whole message>'`: `cards` shows what they **reported**.
   Nothing is checked yet: a scorecard is a claim.
5. **Check their answer.** `enth duel verify '<their scorecard and answer code>' --mine mine.patch.json`:
   `checks[0].theirs` is their patch scored **on your computer**, `mine` is yours on the same round, and `claim`
   compares: `as_reported` (the claim matches), `commitment_matches` (false: the answer is not the one the scorecard
   fixed, it was changed afterwards), `engine_differs`, `scorers_differ`. Your computer's scores decide.
6. **Open their answer.** `enth duel open '<their answer code>' --mine mine.patch.json --out theirs.patch.json
   --ops-out theirs.ops.json`. An answer stays **sealed** until you have submitted: without `--mine` (or
   `--gave-up`) it is refused (`sealed`, exit 2). Open it only after your own `duel result`.
7. **Load it as one undo step.** `enth apply mine.patch.json --ops @theirs.ops.json --out loaded.patch.json`
   turns your patch into theirs in one call; the `inverse` it prints is the undo (save it, `--ops` takes it back).

## Pasting
`verify` and `open` take a whole chat message, in one argument or several; `-` reads stdin
(`enth duel verify - < message.txt`). Smart dashes, odd spaces and line breaks inside a code are undone. `found`
lists each code read; `refused` lists code-looking text that did not read, with why (`bad_check`: a typo;
`code_too_new`: update enth).

## What is checked and what is reported
- **Checked on your computer:** every score in `checks` and in `duel open` (`theirs`, `mine`).
- **Reported, never checked:** everything in `cards`, and submits, seconds, hints and assists everywhere.
- A code proves what a patch scores, not who made it or how long it took. Never say "verified time" or "proof".

## Errors
`sealed`, `one_answer`, `bad_salt`, `bad_submits`, `bad_seconds`, `bad_hints` exit 2; `no_code`, `bad_check`,
`bad_length`, `code_too_new`, `answer_too_new`, `answer_mismatch`, `not_the_same_challenge` (the scorecard and the
answer are for different rounds), `unencodable` exit 3; a missing file exits 5. A patch that does not pass still
gets codes: its scorecard says "not passed".
