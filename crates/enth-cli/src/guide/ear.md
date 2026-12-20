# enth guide: ear games

Ear-training games on the command line: the same questions the plugin's Ear view asks. A question is one or more
clips and a list of options; you pick the option. You cannot hear, so write the clips as WAVs and measure them with
`enth describe <clip.wav>`. Every call is stateless: a set is its game, level, seed and count.

## The calls

| call | what it gives |
|---|---|
| `enth ear list` | the games: `key`, `levels`, `answer`, and `playable` (false: not played here; `note` says why) |
| `enth ear start --game G --level N --seed S --count N --out DIR` | the set's questions: `clips` (with `--out`, each a WAV `file`) and `options`; never a key. `code` names the same set |
| `enth ear start --code CODE --out DIR` | the same set from the code a friend sent |
| `enth ear check --game G --level N --seed S --count N --answers A,B,...` | your answers judged: each `key`, `right`, `skill`; `percent`, `pass_mark`, `passed` |
| `enth ear find --game G --level N --seed S --skill K --from I` | `first`: the next item at or after `--from` that trains skill K (a burst's start) |
| `enth ear start ... --count 5 --first F`, then `enth ear check ... --count 5 --first F --answers ...` | a burst: the 5 questions from item F on |
| `enth ear drill --game G --seed S --items N --start-level L --answers A,B,... --out DIR` | a drill on a staircase: the answers so far judged, the `level` now, the open `question`; after the last, `summary` |

`--rate HZ` (with `--out`) sets the clips' sample rate; 48000 when left out.

## Answers

- One answer per question, comma-separated, in question order: an option's **index from 0**, or its **label** as
  `options` spells it (case does not matter), or `-` for no answer. `--answers Semitones,0,-`.
- A number is always an index. Ear check's options are labelled `1`, `2`, `3` (the clips): answer those by index.
- `check` prints every key, so **the first check of a set is the one that counts**: listen first, check once. A set
  is practice, never proof: anyone who holds its spec can compute its keys.

## Listening with `describe`

- Spot the change (`spot`): clips `A` and `B` are one patch with one control moved; the options are knob names.
  Describe both and compare: `pitch.f0_hz` (Semitones, Octave), `spectrum.centroid_hz` and `brightness` (Cutoff,
  Mode, Wave), `envelope.*` (Attack, Decay, Sustain, Release), `detune.*`, `modulation.*`, `noise_ratio`.
- Ear check (`check`): three clips, two the same; pick the one that differs.
- Frequency finder (`band`): one clip with one band boosted or kept; compare `spectrum.*` with the band labels.
- Interval stacks, Chord quality, Note naming, Progressions, Rhythm pattern (`interval`, `chord`, `pitch`,
  `progression`, `rhythm`): one clip; `pitch.*`, `tonal.note` and `perf.notes` say what was played and when.
  `describe` reads one pitch per clip, so stacked notes are hard to tell apart from the numbers.
- `dial` (a Recreate round) and `tap` (tapping) are not played here.

## Bursts

A burst is 5 questions that start at an item training one skill; Review moves the skill's box on 4 or more right.
Skills are spelled as `check` prints them (`svf.cutoff`, `osc.semi`, `ear.band.4k`, `ear.interval.P5`).
`enth ear find` gives the start as `first`; pass it as `--first` to both `start` and `check`. `find` names the first
item's skill, which names its answer.

## Drills

A drill asks `--items` questions of one game on a 3-down/1-up staircase: three right in a row move one level up, one
wrong moves one down. It keeps no state: each call gives **every answer so far** in `--answers` (none on the first
call) and returns them judged (`answered`), the `level` now, and the open `question` (with `--out`, its clips as
`dNN-<label>.wav`). Answer it by calling again with one more answer. After the last answer `done` is true and
`summary` has `end_level`, `peak_level`, `reversals`, `percent`, and `threshold` (in levels) once the track turned
often enough. An answer already given cannot be changed without changing the questions after it. The levels are the
plugin's drill's: Ear check climbs the 8 rungs of its cutoff staircase, and Frequency finder stops at level 10 (its
level 11 is answered on a slider).
