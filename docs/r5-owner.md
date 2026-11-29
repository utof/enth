# Owner sheet 6: R5a (Duels with friends)

- Date: 2026-11-29 (R5a lane INT5). Every R5a lane is merged (RC, SE, F1E, SKD, DUI, ANS), the plugin's `duel` feature is on by default, and every automated GR5 check is in [r5-gates.md](r5-gates.md). What is left needs you and one friend: **the duel check** (one real duel over your own chat, then two more for GR5), a look at how codes survive your chat apps and your phone, GR5's criteria, and your word for the friend build.
- **The build is owner build 7,** the same one as [owner sheet 8](s2a-owner.md) (S2a): one build carries both. The sheet numbers follow the plan ([phase-4.md](phase-4.md)), not the date: sheet 7 will be R4's.
- **Order:** top to bottom. Steps 1 and 2 need only you (20 minutes). Step 3 is the friend build, step 4 the duel with a friend (20–30 minutes), step 5 a paste check you can do during step 4. Step 6 is reading; silence means the defaults.
- Windows open on your real display in steps 2, 4 and 5. Before the sitting read P1b's [Before each sitting](p1b-owner.md#before-each-sitting): save your work, wait 10 s between windows, and stop and note the step if Xorg crashes.
- Keep notes in `~/code/enth-scratch/owner/r5-notes.md` (template [at the end](#how-to-report)), then give the file to an agent.

| Step | What | Time | Unblocks |
| --- | --- | --- | --- |
| 1 | [Install owner build 7](#1-install-owner-build-7-10-min-no-windows) | 10 min, no windows (most of it is the build) | steps 2 to 5 |
| 2 | [A duel against yourself](#2-a-duel-against-yourself-10-min) | 10 min | you know the card before a friend is waiting |
| 3 | [The friend build](#3-the-friend-build-2-min-plus-runner-time) | 2 min, plus runner time | your friend can play |
| 4 | [The duel check with a friend](#4-the-duel-check-with-a-friend-2030-min) | 20–30 min, plus a friend | **GR5's duel row** (the first of three) |
| 5 | [Paste survival and phone detectors](#5-paste-survival-and-phone-detectors-10-min) | 10 min | GR5's chat-app row; an open check |
| 6 | [GR5's criteria and the defaults in effect](#6-gr5s-criteria-and-the-defaults-in-effect-5-min-of-reading) | 5 min | the gate's bar |

**Still pending from earlier sheets** (not repeated here): [owner sheet 8](s2a-owner.md) (S2a), [owner sheet 5](r3-owner.md) (R3a), [owner sheet 4](r2-owner.md) (R2), [owner sheet 3](r1s1-owner.md) (R1 and S1) and P1b's [owner sheet](p1b-owner.md). None of them blocks this one.

## 1. Install owner build 7 (10 min, no windows)

Skip this if you installed owner build 7 for sheet 8 **after** this lane was merged (the Duel button in step 2 tells you).

```bash
cd ~/code/enth && git pull
cargo xtask install --package enth-plugin --release          # ~/.clap and ~/.vst3 (about 7 min)
```

The default build now holds Recreate, Learn and the duel card. Nothing else changed for your patches or projects: a duel is not saved in a project, and your duels are kept in `~/Documents/enth/Duels/duels.json`.

## 2. A duel against yourself (10 min)

Two instances in one REAPER project stand in for two people, and the clipboard stands in for the chat. This is what the automated REAPER test does with real clicks; here you see it on your display.

1. In REAPER, insert "CLAPi: enth (enth)" on **two** tracks ([Install](p1b-owner.md#install-about-10-minutes-no-windows)). Open both plugin windows. Call them A and B.
2. **A plays.** In A: **Recreate**, level **1** (the first of the five dots), **Start**. Rebuild the sound (**Target ▶**, **Mine ▶**, **Submit**) until it passes. Level 1 moves only the oscillator's wave and pitch.
3. **A shares.** In A: **Duel** (the overview's bottom-left corner), **Share result**, then **Copy message**. The card shows your result and "Scorecard 51 symbols; answer code … symbols".
4. **B reads.** In B: **Duel**, then **Paste** (beside the box). The card says "Their scorecard, as reported by their app: … Swap answer codes to check it."
5. **The seal.** In A: **Copy answer**. In B: **Paste**. B says "Their answer code is here, sealed until you have submitted or given up." **Verify** stays off.
6. **B plays.** In B: **Play**. A round starts on the same hidden sound. Pass it, or submit once and **End** (keep **Reveal** for another time: a revealed target gives no scorecard).
7. **B checks.** In B: **Verify**. Expect "Checked on your computer: their patch scores … %, as reported." and "Their answer is the one their scorecard fixed.", with the two results side by side.
8. **The other way.** In B: **Share result**, **Copy message**; in A: **Paste**. In B: **Copy answer**; in A: **Paste**, **Verify**. A now shows the same check from its side.
9. **The lesson.** In A: **▶ Theirs** plays B's patch; **Use theirs** loads it; the header's **Undo** gives your patch back.

**Pass (proposed):** both instances end with "checked on your computer … as reported" and "the one their scorecard fixed"; the answer stayed sealed in step 5; nothing crackled, froze or crashed. Note anything you had to hunt for.

### What "checked on your computer" means

- **Checked on your computer:** your enth rebuilt the patch from the answer code (the round's start plus the changes the code carries), rendered it, and scored it against the target it regenerated itself. The number is your machine's, so a claimed number never decides. "As reported" means it equals what their scorecard claimed.
- **Reported:** the time, the submits and the hints. They come from the other app's clock and counters, and nothing can check them.
- **"The one their scorecard fixed":** the scorecard carries a salted fingerprint of the answer, so an answer swapped after the scorecard was sent is flagged.
- **What no code proves:** who made the patch, or how long it took. `enth match` passes many challenges in seconds and `enth challenge show --reveal` writes the target. The card's About line says so, and the friend sheet does too.

## 3. The friend build (2 min, plus runner time)

**Default: not until you say so.** Nothing was run: `release.yml` runs on your word. It is the same friend build as sheet 8's step 5, so one run serves both sheets; if you already ran it for sheet 8 **from a commit that has this lane's merge**, skip this step.

```bash
cd ~/code/enth
gh workflow run release.yml --ref main -f macos=false       # drop -f macos=false if a friend has a Mac
gh run list --workflow release.yml --limit 1               # its id and state
gh run watch <id>                                          # red: give the id to an agent
gh run download <id> --dir ~/enth-friend-build-r5
```

- **What it builds:** the default features, which now include the duel card (`BUILD.txt` in each zip reads `features default (recreate, learn, duel)`); `create` stays off unless you add `-f create=true`.
- **What each zip carries:** the two bundles, `INSTALL.md`, the friends' sheets (now with [duel-friends.md](duel-friends.md)), and `Packs/` with `shaping`, `space-and-dynamics`, `studies` and `bass`.
- **Send your friend** the zip for their OS and point them at `duel-friends.md` inside it.
- **You and your friend must run the same build.** If you play from your local owner build 7 and your friend from the zip, build both from the same commit; otherwise the card flags "They play engine …; you run …" when the engines differ, and shows both numbers.

## 4. The duel check with a friend (20–30 min)

Use the chat you two already use. You start.

1. **Play.** **Recreate**, level **2**, **Start**; rebuild the sound until it passes (or **End** when you have had enough).
2. **Send the scorecard.** **Duel**, **Share result**, **Copy message**, paste into the chat and send. Your friend pastes the whole message into their Duel box, clicks **Read**, then **Play**.
3. **Wait** for your friend's message. Paste it whole (**Paste**): "Their scorecard, as reported by their app: …".
4. **Swap answers.** **Copy answer**, send it. Paste your friend's answer code (**Paste**), then **Verify**.
5. **Read the check.** Write down the line under "Your friend": the score checked here, "as reported" or the two numbers, and whether the answer is "the one their scorecard fixed". Ask your friend for the same line from their side.
6. **Listen.** **▶ Theirs**, then **Use theirs** and the header's **Undo**.
7. **Close and reopen** the plugin window (or REAPER). Open **Duel**: the duel is in **History**; **Open** brings it back with the same codes.

**GR5 wants three duels,** each checked on both sides. Play two more whenever it suits: let your friend start one, and try a higher level (answer codes at level 5 are up to about 300 characters).

**Pass (proposed):** each duel ends with both sides reading "checked on your computer", and any difference between a checked and a reported score comes with the engine note.

## 5. Paste survival and phone detectors (10 min)

Codes are capital letters and digits in groups of four, so chat apps should not touch them. The automated corpus mangles codes 35 ways (smart dashes, zero-width characters, markdown, quotes, line wraps, full-width letters); what it cannot do is run your apps.

For each chat app you and your friends use (Discord, Telegram, WhatsApp, Signal, SMS, iMessage: the ones you have):

1. Send yourself, or your friend, one **message** (**Copy message**) and one **answer code** (**Copy answer**), ideally a long one from level 3 or above.
2. **On your phone**, look at the message. Is any part of a code underlined or coloured as a phone number, a date, an address or a link? Note the app and what it marked. (It is only a display matter unless the copied text changes.)
3. **Copy it back.** On the phone, copy the whole message bubble and send it on (or forward it); on the desktop, copy it from the chat and **Paste** it into the Duel box. It should read: "Challenge …", the scorecard, the answer.
4. Note every app where a code did **not** read, and what the card said ("a typo", for instance). Keep the mangled text: paste it into your notes exactly as it arrived.

**Pass (proposed):** every app you tried carries both codes; a detector's underline is noted but does not fail the check unless copying breaks the code.

## 6. GR5's criteria and the defaults in effect (5 min of reading)

**Gate GR5 (proposed; yours to change, [duels.md](duels.md#gr5)).** The table of record is [r5-gates.md](r5-gates.md).

| # | Criterion | Automated half | Your half |
| --- | --- | --- | --- |
| 1 | Three async duels finish with both codes verified both ways; any score difference is explained by a flagged engine difference | passed (the two-instance REAPER scenario, the plugin's two-instance tests, three CLI duels) | step 4: three real duels |
| 2 | Codes survive a paste through Discord, Telegram, WhatsApp, Signal, SMS and iMessage, smart punctuation included | passed (the corpus test) | step 5 |
| 3 | No name, `meta` or absolute time in any code | passed (tests on every kind and on the history file) | nothing |
| 4 | The receiver's score decides, on the 25 golden challenges | passed (`gr5_receiver` on every `golden.yml` leg) | nothing |

**The defaults in effect.** Nothing below changes unless you say so. The question numbers are the research summary's ([phase-4.md](phase-4.md#your-part)).

| # | Decision | Default in effect |
| --- | --- | --- |
| Q3 | The result codes | Two codes: a scorecard sent on finishing, an answer code swapped after both have played |
| Q4 | Which submit a duel compares | The first passing submit; otherwise the best, marked "not passed" |
| Q5 | The order | R5a ships before R4's ear games |
| Q6 | Spoilers and the daily challenge | A friend's answer stays sealed until you have submitted or given up. One daily challenge per level from a frozen formula of the UTC day: **the formula is built and pinned, but no button offers it yet** (decision A below) |
| Q10 | GR4's criteria | Not this sheet: R4's, with owner sheet 7 |
| Q11 | GR5's criteria | The four rows above |
| Q12 | Live duels | Not now: after GR1, in the standalone app first |
| D3 | The answer code's fields (decided 2026-10-26) | Widened in place; no multi-part and no quantised answers. So an enth from before duels reads most answer codes as "bad length", and the friend sheet says that means "update enth" |

**New from this lane** (each keeps today's behaviour until you answer):

| # | Decision | What is known | Default |
| --- | --- | --- | --- |
| A | **The daily challenge has no button.** | `daily::v1` is frozen with a golden, and the Recreate bar's code field takes a daily's code, but neither the plugin nor the CLI computes "today's" code ([editor.md](editor.md#the-recreate-ui-lane-rui): "No Daily seed yet") | Add it with R4's editor work (a small lane); until then friends agree on a code by sending one |
| B | **The friend build carries S2a and duels together.** | One `release.yml` run from main after this merge; `create` off | Yes, one build; run it when sheet 8's step 3 or this sheet's step 2 has passed, whichever you do first |
| C | **Friends on an older build cannot duel.** | Their build has no duel card; pasting a duel code into **Paste a code** says "update enth to play it" (51 symbols or fewer) or "part of it is missing or extra" (longer), and a whole message says "check for a typo" ([r5-gates.md](r5-gates.md#what-an-older-build-prints)) | Send the new build with the friend sheet, which lists all three lines |
| D | **The history has no "forget this duel" control.** | The file is yours to edit or delete (`~/Documents/enth/Duels/duels.json`); it holds codes, scores, a day number and any name you typed | Leave it; add a control if you ask |

## How to report

`~/code/enth-scratch/owner/r5-notes.md`, one line per item; an agent fills the owner rows of [r5-gates.md](r5-gates.md). If you like, add a copy of `~/Documents/enth/Duels/duels.json` (it holds the codes and both checks, and no personal data except a friend's name if you typed one).

```text
date: 2026-__-__   commit: _______   REAPER 7.82   friend's OS and DAW: ______
1    installed: yes | no; Duel button in the corner: yes | no
2    self-duel: B's check: as reported | two numbers (__ / __) ; fixed answer: yes | no
     A's check: as reported | two numbers ; sealed in step 5: yes | no ; awkward: __
3    friend build: not yet | yes, run id ______ result: green | red at step __
4    duel 1: level __ code ______________ ; my check of theirs: __ % as reported | __ here, __ reported
     their check of mine: __ ; engine note shown: no | yes (__ / __) ; history Open: worked | failed
     duel 2: ______   duel 3: ______
5    apps tried: __ ; codes that did not read: none | app, which code, what the card said
     phone underlines: none | app and what it marked ; copying still worked: yes | no
6    GR5 criteria: as proposed | changed: __ ; decisions: A __  B __  C __  D __   (blank = the default)
crashes: none | step and time
```
