# Ear training (R4): games, drills and workouts

R4 trains the ear that sound design needs: which knob moved, how far, where a band sits, and then the music side (intervals, chords, rhythm). Every game is built from what exists: a stimulus is an offline render played through the Target ▶ slot, an answer is a label, a value, a patch or taps, and every skill feeds Review's boxes. This page is the design of record; the lane plan is [phase-4.md](phase-4.md), duels on these games are in [duels.md](duels.md), and the evidence is the [R4/R5 research session](../_local/sessions/2026-10-22-r4-r5-ear-games-and-duels/summary.md) (reports 01 pedagogy and game design, 02 architecture and the lane plan, 03 duels; the summary wins where it corrects a report).

**Status (2026-10-22): planned; nothing is built.** Every decision here is provisional until you steer; work proceeds on the defaults meanwhile. MUS, CV3, BQ, DRL, ECK, EUI and TAP add their sections as they land, and INT4 keeps this status line ([phase-4.md](phase-4.md#rules-for-every-lane)).

| Piece | Home | Lane | State |
| --- | --- | --- | --- |
| Theory tables, rhythm, ear generator v1 | `enth-music` (L1, new) | MUS; G1–G3 the ladders | MUS built, level 1 of every ladder ([as built](#ear-generator-v1-as-built-lane-mus)); freezes at INT4 (F1e judges the API) |
| Challenge v3: `Target::Ear`, choice, value and tap answers, ear rendering, timbres, scorers, the ear-challenge code | `enth-challenge` (L4) | CV3 | Planned (F1e; [challenge.md](challenge.md#challenge-v3-planned-lane-cv3-r4)) |
| The parameter games' items (Spot the change, Dial it in, Ear check) | `enth-challenge` (L4), on v2 draws | CV3; G4 the ladder | Planned |
| The EQ biquad | `enth-dsp/src/biquad.rs` (L0) | BQ | Built ([as built](#the-offline-biquad-as-built-lane-bq); [dsp/biquad.md](dsp/biquad.md)); `Clip::render` applies it |
| The drill player: staircase, ear skills in Review, `StepKind::Drill`, the `drills` field, the workout composer | `enth-learn` (L5) | DRL | Built (F1e; [learn.md](learn.md#ear-skills-bursts-and-drills-r4-lane-drl)) |
| Ear sessions | `enth-session/src/ear.rs` (L6) | SE | Planned (F1e) |
| Ear jobs, examples, the restart flag; `enth ear` | `enth-plugin/src/ear.rs`, `enth-cli/src/cmd/ear.rs` (L8) | SKE, EV4 | SKE built ([as built](#the-ear-skeleton-as-built-lane-ske)); EV4 built (merged 2026-12-19; [agent-cli.md](agent-cli.md#ear-games-on-the-command-line-enth-ear)) |
| The Ear view | `enth-ui/src/editor/ear/` (L7, feature `ear`) | EUI | Built ([as built](#the-ear-view-as-built-lane-eui); [editor.md](editor.md#the-ear-view-lane-eui)) |
| Tap input | Fork patch 12 (`vendor/egui-baseview`), the plugin's tap path | FK4, TAP | Planned |
| `ear-check` | `tools/lesson/src/ear/`, `cargo xtask ear-check`, `ear.yml`, the `scripts/gate.sh lane` hook | ECK | Built ([as built](#ear-check-as-built-lane-eck)) |
| GR4 | `docs/r4-gates.md`, `cargo xtask gr4-report` (both planned) | INT4 | Planned |

## Why sound-design games come first

- **Pitch training does not train brightness.** Musicians beat non-musicians on pitch difference limens (0.8 % against 1.9 %) but not on spectral-centroid limens (4.0 % against 5.0 %, p = .18), and pitch and brightness interfere both ways (Allen & Oxenham 2014; report 01 §2). So interval and chord drills won't train a cutoff, envelope or reverb ear; those need games of their own.
- **They are the cheapest to build.** Each is a one-item v2 draw plus a choice, or a one-knob Recreate round: the machinery lessons already use.
- **What works elsewhere is short and varied** (SoundGym's five-game workout, TrainYourEars' "correct it by ear"). The complaints are "pot luck" difficulty from random settings, repetition and abstract sine quizzes. People quit when gains are slow and invisible: 35 of 48 starters in an absolute-pitch study (Wong 2025), 14 of 34 in a 15-week EQ course (Kim 2015). No product shows progress in physical units; R4 does.
- **Synth-parameter ear training has no controlled study.** The case rests on timbre needing its own training, targeted spectral training working (Kim 2013, 2015), and learning generalising only when training varies (Wright 2010). GR4's held-out design is enth's own evidence.

## The games

**R4a, in order** (report 01 §4, with the summary's changes: EQ now, rhythm listening-only in R4a). The staircase moves within a level.

| # | Game | Round | Ladder | Scoring | Session | Reuses |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | **Spot the change** | A, then B with one control moved; pick it from 2–6 knob names; replay with the answer | L1: 2 far options (filter against envelope), at least 6 JND, Init saw · L2–3: 3–4 options in one module · L4: 4 JND · L5: generator level 2–3 bases · L6: 6 options, 3 JND · L7: a roving note, preset bases · L8: 2 JND | Right or wrong; level; bursts | 16 items, about 4 min | A one-item `Target::Draw`, a label choice, the observability mask, Review's keys. It supplies GR2's dropped "what changed?" items |
| 2 | **Dial it in** | B differs by one knob; turn it to match; Submit | The pass tolerance narrows from 4 to 1.5 JND; the parameter pool widens by tier; two knobs from L6 | Error in JND units; the rings | 6–8 rounds, about 5 min | A constrained Recreate round (`Constraints.editable`, `structure/1`, the coach); `closest` and a sibling redo after a fail |
| 3 | **Ear check** | A 3-interval odd one out on one parameter | 3-down/1-up, 40 trials or 8 reversals, starting at 8 JND | **A threshold in st, ms, ct or dB** | 3–4 min per skill | Draw value sets, the staircase, placement; GR4's instrument |
| 4 | **Frequency finder** | Noise or saw through an svf band-pass or a resonant low-pass peak: pick the band, later place it on a log slider. EQ boost or cut on the biquad | Bands 2 → 10 (octaves, then thirds); Q and gain fall; noise → saw → patch → chord | Right or wrong, or error in octaves | 15 items, about 4 min | A draw on `svf.cutoff` band centres; later S2's `eq.*` |
| 5 | **Interval stacks** | A two-oscillator stack, then a two-note phrase; name the interval | P1 against P8, then one interval at a time (P5, P4, M3, m3, …); harmonic, then melodic with a roving root; timbre roving | Accuracy per interval | 20 items, about 4 min | `osc.semi` draws; `ear.interval.*` skills |
| 6 | **Chord quality** | A chord on a pad; name its quality | maj/min (with a "some people plateau" note) → dim/aug → sus → sevenths → inversions | Right or wrong | 15 items | Phrase 4 and generated chords, `transpose` |
| 7 | **Rhythm pattern** | A one-bar pattern: pick 1 of 4, then mark it on a 16-step grid | Syncopation index low → high (Longuet-Higgins and Lee; Fitch & Rosenfeld 2007), density, swing | Steps right, judged exactly, with no input timing | 10 items | Generated phrases with their own tempo |

**R4b:** progressions (seeded phrases, Functional Ear Trainer's order); **note naming, opt-in and never in the default workout** (Wong 2025's ladder, with this copy: "Most adults who train for about 20 hours learn to name a handful of notes; a few learn all twelve; most stop sooner"); tap-back (after the TAP spike, [below](#rhythm-input)). Tap-along is deferred: it needs a calibration screen.

- **Spot the change** offers observable controls only, labelled with the editor's own knob names. Pairs `sound/1` can't hear (attacks under about 60 ms, sustain, slow beating, pluck resonance) use parameter steps, are marked *not measured* and get a listening review.
- **Dial it in** is the hear-to-knob mapping that sound design is. At L1–3 the rings show only after Submit, as in R2 (no live meter during Do).
- **Ear check** gives a number that means something ("decay changes of × 1.2"). It runs for placement and every two weeks, not daily.
- **Frequency finder** keeps its svf form after the EQ form lands, because it teaches the synth's own filter. Nothing under 80 Hz below L5, for small monitors.
- **Interval stacks:** the harmonic form *is* the synth parameter `osc.semi`. Playing the answer back on MIDI waits for the owner's OK on host MIDI ([below](#rhythm-input)).
- **Chord quality:** results are bimodal (about 70 % of listeners sit near chance on major/minor tone scrambles, Chubb 2013), so **no content is ever gated on it**, nor on intervals or note naming.
- **Parameter games stay on one-note phrases**, where `sound/1` can measure them, and hold the pitch fixed while training brightness.

## Round types

Report 02 §3. Every target is deterministic; answer keys are seeded integers, so an ear result verifies without rendering.

| Round | Answer | Target | Scored | Reuses | New |
| --- | --- | --- | --- | --- | --- |
| **Label choice** (interval, chord, note, band, which knob moved) | An index | The ear generator, or a draw | Exact | The examples slot | Label buttons, the restart flag |
| **Clip choice** | An index | The generator or a draw | Exact | `Choose` as it is | — |
| **A/B, same/different, 2AFC, odd one out** (cents, a cutoff ratio) | An index | The generator plus the staircase | Exact; replayed from the answers | Two or three locked loops | The staircase |
| **Slider estimate** (the attack? the cutoff?) | A value | A one-item draw | Error in perceptual units (octaves, log ms): `ear-value/1` | A knob, a v2 draw | `ear-value/1` |
| **Match it** | A patch | A v2 draw, the rest locked | `sound/1` | **The whole Recreate round** | Nothing |
| **Tap back** (rhythm, syncopation) | Onsets | The rhythm generator | Inter-onset intervals after a best-fit offset, ±10 % tempo, misses and extras: `taps/1` | A count-in inside the clip | [Rhythm input](#rhythm-input) |

## Where R4 lives

| Piece | Home | Why |
| --- | --- | --- |
| Interval, chord, scale and progression tables (simple voice leading), a 16-step rhythm grid, a syncopation measure, note names; **ear generator v1** (an `EarSpec` → questions), frozen by a golden | **`enth-music`, new, L1** (needs only `enth-dsp`'s `derive` and `fnv1a64`) | Pure and tiny; the UI and CLI get labels without the challenge crate; spares `enth-challenge` (15.8k lines) a third owner set. It cannot be L0 (it uses `enth-dsp`, and same-layer edges are refused), nor L4 (`enth-challenge` must embed `EarSpec`) |
| Challenge v3 (`Target::Ear(EarSpec)`, `AnswerKind::{Choice, Value, Taps}`); `ear.rs` (a question → a timbre patch, a `Performance`, an optional post-EQ band); the timbre pool `timbres-v1/` (frozen, append-only); the scorers `ear/1`, `ear-value/1`, `taps/1`; the parameter games' items on v2 draws; the ear-challenge code kind | `enth-challenge` (L4) | Persisted challenge types live here, and the parameter games need the catalogue |
| A peaking and shelf biquad (RBJ form, coefficients through `math`) | `enth-dsp` (L0) | One primitive for the game EQ now and S2's EQ later |
| The drill player: N questions, the 3-down/1-up staircase, ear skills into Review's boxes, `StepKind::Drill` and the `drills` progress field (both additive), the workout composer | `enth-learn` (L5) | Progress and Review live here |
| `ear.rs`: questions as jobs, answers and taps with times from the shell, nothing saved per project (like Create) | `enth-session` (L6) | The seams of `game`, `learn` and `create` |
| `editor/ear/`, feature `ear`, the header hook, `sizes/ear.rs` | `enth-ui` (L7) | A right column like Create's, so a parameter game keeps a card in view |
| Ear jobs on the game worker, examples at the host's rate, the tap path; `enth ear` | `enth-plugin`, `enth-cli` (L8) | Shells translate |
| `ear-check`: oracle, random, bias and deaf players, audibility per level, the golden | `tools/lesson`, driven by `cargo xtask ear-check` | As `lesson-check` (built: [as built](#ear-check-as-built-lane-eck)) |

**Rejected:** everything inside `enth-challenge` (one crate fewer, but the result codes, v3 and the ladder tuning would collide; question 9 keeps it open); an L4 `enth-ear` (`enth-challenge` must embed `EarSpec`, and an L4 → L4 edge is refused); drills as `Choose` steps (`Choose` options are clips, while drills are open-ended and use labels).

```rust
pub struct EarSpec { game: u8, generator: u8, level: u8, seed: u64 /* ≤ 2^53 − 1 */, count: u8 }
pub struct Question { timbre: u8, notes: Vec<NoteSpec /* key, vel, start_ms, hold_ms */>, length_ms: u32,
                      post: Option<EqBand /* integers */>, answer: Answer, options: Options }
pub enum Answer { Choice(u8), Value { key: &'static str, bits: u32 }, Taps(Vec<u32 /* ms */>) }
```

A sketch from report 02 §2; the F1e judge fixes the real types. The types as built are in [Ear generator v1, as built](#ear-generator-v1-as-built-lane-mus).

## The ear generator

- **Keyed streams, as generator v1's.** Each item draws from `derive(seed, fnv1a64("game/item#/level"))`, so adding a game or an item never moves another's draw. A practice session is (game, seed, settings) plus the answer log.
- **Questions are integers:** notes (key, velocity, start and hold in ms), a length, a timbre id, an optional EQ band, the answer and the options. Generated phrases stay within C1–C7, at most 8 notes at once and at most 10 s.
- **Timbres** come from a frozen pool of our own patches (sine, saw low-pass, pluck, organ table, pad, a noise-burst click), append-only. Pitch drills rotate them, so the timbre is never the cue.
- **Answer keys are integer arithmetic**, identical on every platform and engine version; only a generator change moves them, and that is a new frozen version.
- **Frozen by a golden:** fixed specs → question-set digests, one block per (game, level), on Linux, Windows and wasm (macOS weekly), like generator v1's. **When it freezes** (this page's default; an open check in [phase-4.md](phase-4.md#open-checks)): at INT4's friend build, the first build that shares ear codes. Until then G1–G3 tune the ladders and update the golden on purpose (the commit names the games and why); after it, a change is ear generator v2.
- **The parameter games** (Spot the change, Dial it in, Ear check) are not in `enth-music`: they need the catalogue, which is L1 too. Their items are v2 draws built in `enth-challenge`: the game picks the option controls and the one that moves, at the level's distance in parameter steps (design §9's steps: cutoff 2 semitones, times × 1.5, levels 3 dB; generous steps for reverb), in parameter space only, as every generator rule is ([design.md §9](design.md#9-randomizer-and-difficulty)). `ear-check` measures each level's distances with `sound/1` offline; items in its deaf spots are listed as *not measured*.

## Ear generator v1, as built (lane MUS)

Built 2026-10-22 in `enth-music` (L1: `theory`, `rhythm`, `ear`, `ladder/`), with level 1 of every ladder file. Start at `enth_music::ear::EarSpec` and `enth_music::ear::question`. The types are proposals for the F1e judge; the rest is frozen from INT4's friend build.

**Games and ids.** One numbering for every ear game, so a spec names its game with one byte. The parameter games are generated in `enth-challenge` (they need the catalogue), and this crate refuses their ids.

| Id | Game | Generated in | Ladder file | Answer | Levels built |
| --- | --- | --- | --- | --- | --- |
| 1, 2, 3 | Spot the change, Dial it in, Ear check | `enth-challenge` (CV3; G4 the ladder) | — | — | refused here (`UnknownGame`) |
| 4 | Frequency finder | `enth-music` | `ladder::bands` (G3) | a choice of band centre | 1 |
| 5 | Interval stacks | `enth-music` | `ladder::intervals` (G1) | a choice of interval | 1 |
| 6 | Chord quality | `enth-music` | `ladder::chords` (G2) | a choice of quality | 1 |
| 7 | Rhythm pattern | `enth-music` | `ladder::rhythm` (G2) | a choice of one of four patterns | 1 |
| 8 | Progressions (R4b) | `enth-music` | `ladder::progressions` (G2) | a choice of progression | 1 |
| 9 | Note naming (R4b, opt-in) | `enth-music` | `ladder::pitch` (G1) | a choice of pitch class | 1 |
| 10 | Tap back (R4b, after the TAP spike) | `enth-music` | `ladder::taps` (TAP) | tap times | 1 |

**The spec.** `{"game":5,"generator":1,"level":1,"seed":42,"count":20}`: unsigned integers in this order, unknown fields refused. **One type for every game and every crate** (lane F1E, the F1e review's M3): `enth-challenge` re-exports it, and the session's ear plan holds it. `EarSpec::validate_music` accepts a generator from 1 to the build's latest (1), a music game, a level from 1 to the game's `max_level()` (at most 15), a seed below 2^53 and a count of 1 to 64; each refusal is a distinct `EarError`, and a build maps any of them to "update enth". It knows only the music games (the parameter games are `UnknownGame` here); `enth_challenge::ear::validate` checks both families and is what challenges, codes and sessions use. **`generator` is read per family** (should-fix S9): `enth_music::ear::LATEST_GENERATOR` counts games 4 and up, `enth_challenge::ear::params::PARAMS_GENERATOR` games 1 to 3. A released level never changes its questions; a change is that family's next version.

**The question.** `Question { timbre, notes, length_ms, post, answer, options }`, all integers:

| Field | Form |
| --- | --- |
| `timbre` | An id into `enth-challenge`'s frozen pool `timbres-v1` (0 sine, 1 saw low-pass, 2 pluck, 3 organ table, 4 pad, 5 noise-burst click), and **6, sustained pink noise, which level 1 of Frequency finder needs and the pool must add** (append-only) |
| `notes` | `NoteSpec { key, velocity, start_ms, hold_ms }`, the same four integers as the challenge crate's `PhraseNote`, so a question becomes a phrase one to one. Keys C1 to C7 (24 to 96, C4 = 60), velocities 1 to 127 |
| `length_ms` | The last note-off plus a 1 s release tail, at most 10,000 |
| `post` | An optional `EqBand { kind, freq_hz, gain_cdb, q_milli }`: `Peak`, `LowShelf`, `HighShelf` (the biquad) or `BandPass` (the synth's svf band-pass, Frequency finder's level 1) |
| `answer` | `Choice(index into options)` or `Taps { onsets_ms, window_ms }` (onsets from the start of the response bar, strictly increasing). Since lane EUF also `Value { value, tolerance_milli, min, max }`, a value placed on a slider (Frequency finder's level 11, [below](#the-ear-views-open-items-as-built-lane-euf)); it has its own tag in the canonical bytes, so no choice question's bytes changed |
| `options` | `Options { kind, ids }`: what the ids mean (an interval size, a chord index, a pitch class, a band centre in Hz, a 16-bit rhythm mask, a progression index) so labels and skills come from the tables; none for taps |

`Question::validate` checks the invariants: C1 to C7, at most 8 notes sounding at once (half-open intervals, as the phrase facts count), at most 10 s, every note inside the clip, a known timbre, a sane band, and a choice that is one of 2 to 12 distinct options. The proptests run it on every game and level.

**Keyed streams.** Item `i` of a game at level `l` draws from `derive(seed, fnv1a64("<game key>/<i>/<l>"))` with the keys `band`, `interval`, `chord`, `rhythm`, `progression`, `pitch` and `tap` (`interval/7/1`). `ear::question(game, level, seed, item)` computes any item at any level, which is what a staircase, a replay and an ear duel's fixed ladder (item `i`'s level a function of `i`) need. Each ladder file documents its **draw order**; it is part of the frozen form. Label games list options in ascending order of their id, so buttons keep their places, and the answer's position is uniform (a test checks it, and that every timbre meets every answer). The rhythm patterns are listed in draw order. Review skill keys come from the right answer (`Question::skill()`): `ear.interval.m3`, `ear.chord.min`, `ear.band.1k`, `ear.pitch.cs`, `ear.progression.i-iv-v-i`, `ear.rhythm.pattern`, `ear.rhythm.taps`. A burst on one skill (the drill player's 5 items) has no field in the spec: `ear::find_skill_item(game, level, seed, skill, from)` scans the keyed items from `from` for the next whose question exercises the skill, so the burst is a function of the seed and two players get the same one.

**Level 1 of each ladder**, as G1 to G3 and TAP find it:

| Game | Level 1 |
| --- | --- |
| Interval stacks | P1 against P8, harmonic, root C3 to C5, a saw, an organ or a pad, held 2 s. A unison is one note (a stack of two oscillators on one key); an octave is the root and the key 12 above |
| Chord quality | Major or minor, root position, root C3 to C4, a pad, an organ or a saw, held 2.5 s |
| Note naming | Two pitch classes a fourth or more apart (circular distance 5 or 6), one note over C3 to B5, four timbres |
| Frequency finder | The svf band-pass (Q 8) on noise at one of 125, 250, 500, 2,000, 4,000 or 8,000 Hz; two options at least three octaves apart |
| Progressions | `I-IV-V-I` against `I-V-vi-IV` in any of 12 major keys, four chords of 1.2 s voiced with small moves (root in the bass, three upper voices), a pad or an organ |
| Rhythm pattern | Four eighth-note patterns (3 to 6 onsets, the downbeat always struck, syncopation 0 or 1, pairwise at least 3 steps apart) at 100 bpm; a bar of clicks, then two bars of the pattern over the clicks, 8.2 s. Mark the answer on the grid with `options.ids[answer]` |
| Tap back | A pattern of 3 to 5 eighth-note onsets, syncopation 0, after a bar of clicks; the answer is its onset times in one 2.4 s bar |

**The tables** (`theory`, append-only): 13 intervals, 11 chord qualities (triads, sus, sevenths) with inversions, 13 scales, 12 progressions with `voice_progression`, note names with sharps and flats. **The rhythm grid** (`rhythm`): a bar of 16 sixteenths as a `u16` mask, density, swing as an integer percentage, and the Longuet-Higgins and Lee syncopation measure on the metric weights 0, -1, -2, -3, -4 (the sum, over the onsets, of how far the silence after an onset climbs the hierarchy above it; son clave measures 4, rumba clave 5).

**The golden.** `crates/enth-music/tests/golden/ear-v1.txt`, written by `cargo test -p enth-music --test ear_golden -- --ignored regenerate`: **one block per (game, level)** (should-fix S4 of the F1e review, lane F1E): a `block` line, then 150 specs of that game and level, the `j`-th with a 53-bit seed from a `SplitMix64` stream keyed by (game, level, `j`) and a count of 1 to 20 (every tenth 64), each line the first 16 hex digits of the SHA-256 of the canonical bytes of its questions, then a `sum` line, the SHA-256 of the block's digests. A spec depends only on its game, level and `j`, so **a new level or game appends a block and no existing line changes**, and tuning a level changes its block alone: a ladder lane's diff names its games (MUS's first form cycled 1,000 specs through every pair, so any new level rewrote every line). The test prints a hash of the block sums (`blocks b6449a68…`); `golden.yml` runs it on Linux (x86-64 and aarch64), Windows, macOS and under wasmtime (wasm32-wasip1); lane F1E ran it natively in debug and release and on wasm32-wasip1 under node's WASI, with the same hash. The questions are unchanged by the restructure (the old file still passed before it was replaced). **Not yet frozen:** until INT4's friend build a ladder lane that adds or tunes a level regenerates the file on purpose, and the commit names the games and why.

## Rendering and playback

- **No engine change.** `Performance` already takes any notes and times; polyphony 1–16 exists, and timbre patches set it to at least 8; 12-TET pitch goes through the pinned `libm`.
- **Cheap:** one render is about 15–30 ms, so a 10-question set prepares in about 0.3 s, as a job on the game worker.
- **Played through the Target ▶ examples slot** (at most 8 position-locked loops, an `AtomicPtr` mailbox, never freed on the audio thread), with one additive flag: "play from the top".
- **No host transport.** Stimuli carry their own tempo and count-in, so a game or a duel never depends on a project. Target ▶ already relies on every REAPER setup running effects with the transport stopped; SKE checks it.
- **Level-matched** within 0.5 LU unless level is the cue.
- **EQ:** one band from the level's set (7 octave bands at ±12 dB, down to ⅓-octave at ±3 dB, as Quiztones' tiers) on pink noise or a pad, played as two level-matched loops. The band is integers in the question; lane BQ's biquad renders it offline, within 0.1 dB of the cookbook and with the same bits on six targets. S2's EQ module wraps the same primitive later.

## Challenge v3 as built (lane CV3)

**Built 2026-10-22; judged at F1e.** The reference is [challenge.md](challenge.md#challenge-v3-planned-lane-cv3-r4); what a game lane needs to know:

- **One target for every question game.** `Target::Ear(EarSpec)` names games 1 (Spot the change) and 3 (Ear check), generated in `enth_challenge::ear::params` on v2 draws, and games 4 and up, `enth-music`'s. Dial it in (game 2) stays a constrained Recreate round: `ear::params::dial_it_in` gives each round as a v2 draw challenge. An ear target takes phrase 0, the template 0 start, no constraint, and the answer its game asks for.
- **Level 1 of each parameter game** (two far options, filter against envelope, 6 steps; Ear check from 8 steps on one control drawn per set; Dial it in 6 steps), on the starter through the held note. G4's ladder replaces `params::level`.
- **The timbre pool `timbres-v1`:** 0 sine, 1 saw low-pass, 2 pluck, 3 organ table, 4 pad, 5 noise click, 6 sustained pink noise (MUS's Frequency finder), frozen by SHA-256 and append-only.
- **Bands:** a band-pass band sets the timbre's own filter (Frequency finder's svf form, rendered by the engine); a peak or shelf band is applied after the engine by BQ's biquad ([as built](#the-offline-biquad-as-built-lane-bq); `needs_biquad` was the answer before BQ landed).
- **Judged with no render:** `ear/1` (an index), `ear-value/1` (an error in octaves, doublings of ms or the unit, within a tolerance), `taps/1` (after the best-fit offset and a tempo within ±10 %, a one-to-one match; misses and extras count). Keys are integers (a value's `f32` bits), logarithms go through the pinned `libm`.
- **The ear-challenge code** (kind 3): 19 symbols starting with `F`, code v1's check last; an R1–R3 build reads it as "update enth". A seed above 40 bits has no code, as for a short challenge code.
- **Closed at F1e (lane F1E):** an `EarSpec` names no skill (the judge accepted it: fixed-ladder duels need none); a burst's focus goes through one resolver over both families, `enth_challenge::ear::find_item(&spec, skill, from)` (should-fix S3), which the session's ear plan takes as its start item. The music games are wired (`ear::music`, `question::music_question`), so every game from 4 to 10 prepares, judges and has a code.

## The offline biquad as built (lane BQ)

**Built 2026-10-22.** The reference is [dsp/biquad.md](dsp/biquad.md); what a game lane needs to know:

- **What it is:** `enth_dsp::biquad`, the Audio EQ Cookbook's `peakingEQ`, `lowShelf` and `highShelf` in their `Q` form, designed and run in `f64` through the pinned `libm` (`pow`, `sin`, `cos`), over an `f32` buffer in place. `Coeffs::design(kind, freq_hz, gain_db, q, sample_rate)` then `Biquad::new(coeffs).process(&mut buf)`; no allocation, any block size gives the same bits, a gain of 0 is the identity bit for bit.
- **Accuracy:** against the cookbook's analog prototypes under its pre-warped bilinear transform, the coefficients agree to 3.8e-8 dB over 84,672 points and the processed response (impulse response through `process` in `f32`) to 5.1e-5 dB over 285 sections, against the 0.1 dB acceptance. The cookbook's digital curve is squeezed near Nyquist relative to the analog one at the plain frequency (2.2 dB at most for an 8 kHz peak, 7.2 dB for a 16 kHz one, +12 dB, `Q` 1, 48 kHz): the corner is exact, the shape above about 4 kHz is the cookbook's.
- **The golden:** `crates/enth-dsp/tests/biquad_golden.rs` (117 sections, coefficient bits and output hashes, one sum), run by `golden.yml` on the six golden targets: Linux x86-64 and aarch64, Windows, macOS arm64, wasm32-wasip1 and the same with `simd128`.
- **Wired in:** `Clip::render` (in `ear/question.rs`) renders a stimulus with the engine and then filters both channels, release tail included, with the section its peak or shelf band designs; the band's integers become `f64` by one IEEE division each (`gain_cdb / 100`, `q_milli / 1000`). `needs_biquad` is no longer returned (the variant and its code stay, so nothing that matches on it moves). A band-pass band never reaches the biquad.
- **For G3:** the ranges in [challenge.md](challenge.md) (20 Hz to 20 kHz, ±0.01 to ±24 dB, `Q` 0.1 to 25) are well inside the biquad's; a +24 dB boost can pass full scale, so **level matching stays playback's**. The first banded questions are G3's to write: the generator needs no change, only a level that draws a peak or shelf band.
- **S2's EQ** wraps `Coeffs` and `Biquad`; per-segment coefficient ramps (automation) are its to add.

## `ear-check` as built (lane ECK)

**Built 2026-10-25.** `cargo xtask ear-check [options]` drives `enth-lesson-tool ear-check` (`tools/lesson/src/ear/`; `--help` lists the options: `--items`, `--bot-items`, `--runs`, `--jobs`, `--seed`, `--only`, `--strict`, `--ladders enforce|report`, `--update-golden`). It plays every level of every shipped game and prints one report; the exit status is the verdict.

**What it plays.** An *item* is a question plus the clip of **every option as it would be if that option were the answer** (the counterfactual). Music games get theirs from `enth_music::ladder::with_answer` (the question with another right answer; identity-tested: for the question's own answer it returns the question). Spot the change gets the base and one patch per option, each moved by that control (the other direction when the wanted one is out of range); Ear check gets the base and the odd interval. Anything that implements `EarGame` (id, levels, `item(level, seed, index)`) can be checked, which is how the tests plant bad games.

**Players, all judged through the real `ear/1`:**

| Player | Picks | What it finds |
| --- | --- | --- |
| Oracle | the key | 100 % right, or the key and the judge disagree |
| Random, deaf | uniformly; `item index mod options` | a key that follows the order of play |
| Bias bots: first, last, longest, loudest (note energy), highest, densest | the extreme option of one property, ties by a seeded draw | a leak: the key correlates with a property of the options |
| Ideal observer | the option whose clip is within 1 JND of the right clip (guesses among those); the change must be at least 1 JND to be detected | a pair `sound/1` cannot tell apart; exact expected accuracy, no sampling |
| Loudest as rendered | the option with the highest rendered loudness | a finding only: playback level-matches ([above](#rendering-and-playback)), so it never fails |

**Checks and the exit policy.** A **hard** check fails the run always; a **ladder** check is reported for a game that has one level (G1–G4's ladders are still to come) and fails the run for a game with two levels or more; `--strict` (`--ladders enforce`) makes every ladder check hard, `--ladders report` makes none.

| Check | Gate | Holds when |
| --- | --- | --- |
| `golden-music` | hard | `crates/enth-music/tests/golden/ear-v1.txt`, recomputed from the file's own seeds and counts with the build's generator, has 0 differences and no missing or extra block |
| `golden-items` | hard | every (game, level)'s 1,000 items (4 seeds of 250: question and every option's clip) digest to the line in `tools/lesson/src/ear/golden/items-v1.txt` |
| `structure` | hard | every item draws, draws the same twice, names a Review skill key, and the judge accepts every answer (music: the counterfactual of the key is the question) |
| `bursts` | hard | each skill a cell exercises finds five items and a burst of them moves its Review boxes |
| `oracle`, `chance` | hard | the key through the judge is 100 %; random and deaf are at chance ± 3 % (five standard errors on a run shorter than 10,000 items) |
| `bias` | hard | every bias bot at chance ± 3 % over 10,000 items per level (same allowance) |
| `bias-render` | note | the loudest option as rendered is at chance, with a binomial allowance |
| `audibility` | ladder | every option pair of a 24-item sample per level is at least 2 JND apart, 6 at level 1 |
| `observer` | ladder | at the top level the ideal observer scores at least 95 % |
| `staircase` | ladder | for a game of four levels or more, and for Ear check's step ladder: the F1e judge's criteria (below) |
| `coverage` | ladder | every observable Basic-tier P1 parameter is in the pool of game 1 or 2 |

**`sound/1` offline.** `sound/1` only compares patches under one table phrase, and a music clip's notes are not a table phrase, so `ear/metric.rs` replays its pipeline over any clip: the scoring-seed render (and the biquad band of an EQ question), the pooled log-mel at -23 LUFS, the nuisance floor from two other-seed renders, the scale from 16 jittered copies, and the pitch and odd-harmonic guard. It uses `enth-challenge`'s own functions (`analyse_render` and `clip_distance`, two additive public functions in `score/sound.rs`), and a test pins it to `score_round`'s `jnd` on a patch pair to 1e-9, so a change to `sound/1` moves both.

**Not measured, listed apart:** pairs whose clips hold the same pitch classes for the same total time and differ only in order or timing (rhythm patterns, progressions' voice order, which a pooled spectrum cannot hear); the ideal observer is credited with telling such a pair apart, so an unmeasured pair never makes a level look unsolvable. Ear check's parameter steps of controls `sound/1` cannot hear (attack under 60 ms, sustain, detune) are `DEAF`, and are listed, not counted.

**Staircases.** `enth_learn::drill::Staircase` (3-down/1-up, estimate the mean of the last 12 reversals at most) plays 40 trials, 300 runs per cell, against a Gaussian m-alternative listener with `d' = 0.954 x acuity x JND` (acuities 0.5, 0.7, 1, 1.4, 2; lapse 0 and 3 %), whose threshold is where it is 79.4 % right on the game's own **measured** ladder (one row per level: the median closest pair, in JND). A ladder is simulated from four levels; at least three of the five acuities must have a threshold on it; a ladder is steep from a median 0.75 JND per level and must be monotone (a harder level at most 0.25 JND easier). The ruling checked is the F1e one: steep, at least 90 % pooled within one level and every listener-and-start cell at least 75 %; flat, at least 90 % within two; success at threshold 75 to 85 %.

**How a game lane uses it.**

- A new level of a music game is a `LEVELS` entry plus an appended block in the music golden; of a parameter game, the new rows of `params::level`. Run `cargo xtask ear-check --update-golden` and commit the lines it lists as moved (the commit message says which games and why; it is refused under CI). Level 2 makes the ladder checks hard for that game: `cargo xtask ear-check --only <game>` is the loop.
- A level that fails `audibility` names its closest pair (item, seed, options) in the report: replay it with `--only <game> --items N`; fix the generator, or if `sound/1` is deaf there, say so in the game's doc and ask for the pair to be listed as not measured (the `order_only` and `DEAF` tables are in `audibility.rs`).
- **The unit tests that repeat it are out of the gate** (lane TSH, 2026-12-20). `the_committed_items_digest_is_current` (the same digests against the same file as `golden-items`) and `the_shipped_games_hold_every_hard_check` (the same `check_games` on the shipped games, with a quarter of the bot items, a fifth of the staircase runs, no audibility renders and another seed) took 58 and 74 s on the remote build machine and ran on every core-crate change. They are `#[ignore]`d: `ear.yml` runs them after `ear-check` (release) and the nightly in a debug build, so a core change that breaks an ear golden fails `ear.yml` (its paths cover every crate a sound depends on), not the lane gate, unless the change touches the ear paths and the gate's `ear-check` step runs. `tools/lesson/tests/check.rs`'s `the_tests_the_gate_skips_run_in_their_workflows` fails if one is renamed or a workflow stops running it. The seeded faults (the planted games) stay in the gate.

**Numbers on main today (2026-10-25).** The hard checks pass for every game. The run is 109 s on the dev machine (4 threads, 8 s golden, 91 s levels, 10 s staircases) and 54 s on a quiet 12-thread desktop, with identical output on both; the release build of the tool is the rest of CI's time (about 5 min cold at 2 jobs, one to two minutes with `rust-cache` warm), so the workflow takes well under its 10 minutes. `gate.sh lane` ran it as its last step (83 s there, build included). Today's single levels fail some ladder criteria, reported and not failing:

| Game | Closest pair, min / median (6 JND at L1) | Observer (95 %) | Not measured |
| --- | --- | --- | --- |
| Spot the change | 0.0 / 2.0 | 85.4 % | 0 of 72 |
| Ear check | 0.0 / 0.4 | 33.3 % | 0 of 96 |
| Frequency finder | 9.4 / 11.4 | 100 % | 0 of 24 |
| Interval stacks | 0.8 / 1.0 | 77.1 % | 0 of 24 |
| Chord quality | 0.1 / 48.4 | 91.7 % | 0 of 24 |
| Rhythm pattern | 2.3 / 4.4 | 100 % (credit) | 29 of 144 |
| Progressions | 0.1 / 0.2 | 50.0 % | 0 of 24 |
| Note naming | 20.4 / 25.9 | 100 % | 0 of 24 |
| Tap back | no options | n/a | n/a |

Ear check's reference step ladder (8 steps, one control per set), simulated as a ladder: `filter1.cutoff` is steep (0.77 JND per level) and places 92.6 % within one level, but its worst cell (acuity 0.5, from the hard end) is 72.7 %, under 75 %; `filter1.resonance` is flat and passes (94.2 % within two); `env1.decay` is inaudible through the held phrase (0.0 to 0.2 JND at every step); `env1.release` is flat and not monotone. Coverage: 4 of the 10 observable Basic-tier parameters are in game 1 or 2's pool (missing `osc1.wave`, `osc1.semi`, `osc1.fine`, `filter1.mode`, `env1.attack`, `env1.sustain`).

**Open.** The golden's six-target run is for the music generator (`golden.yml`, by `ear_golden.rs`); the parameter games' items digest runs on `ear.yml`'s Linux runner only. The rendered-loudness note says Ear check's odd interval is louder as rendered, which playback's level matching must cover. `sound/1` hears a unison and an octave 0.8 JND apart, and progressions' order 0.1 JND apart: G1 and G2's L1 pairs need another cue, or the 6-JND bar for those games needs the owner's ruling.

## The interval and note-naming ladders (lane G1)

**Built 2026-11-29.** Interval stacks has 10 levels (`enth-music/src/ladder/intervals.rs`) and note naming 3 (`ladder/pitch.rs`). Level 1 of each is lane MUS's and did not move. `cargo xtask ear-check --only interval --only naming` exits 0 with the ladder checks enforced: 109 checks, 108 pass, none fails the run (the one reported is the parameter coverage note).

**`sound/1` is the wrong ruler for Interval stacks, so no pair of this game is measured.** It reads one pitch per clip, and its pooled spectrum carries no order. Measured on 13 sizes, the three level-1 timbres and five roots (stacks held 2 s), and three roots (phrases of two 900 ms notes):

| Pair | `sound/1` says | Why that is not what is heard |
| --- | --- | --- |
| Stack: P1 against P8 | 0.7 to 0.9 JND | The octave's partials sit on the root's, the pitch reading is the root's for both, and the clips are loudness-matched |
| Stack: P1 against P5 | 48 JND | A fifth's pitch reading is the pair's common subharmonic, an octave under the root (1200 ct, at 25 ct a JND); a major third reads two octaves under |
| Stack: m3 against m6 | 0.3 (least) to 1.4 (median) JND | Both read near the same subharmonic |
| Stack: the tritone against anything | 0.0 (the least over contexts) to 116 JND (a median) | The reading jumps between candidates with the root and the timbre |
| Phrase: a repeated note against an octave leap | 1.7 JND (median; least 0.4) | The pitch reading is the first note's, which both options share |
| Phrase: any two sizes a semitone apart | 0.0 (least) to 1.1 JND (median) | The same |

So `ear-check` lists every pair of this game as *not measured*, with the reason "an interval on one root (sound/1 reads one pitch per clip)", credits the ideal observer, and prints that the ladder is not simulated. The rule is in `tools/lesson/src/ear/audibility.rs` (`interval_on_one_root`: two clips of one or two notes that share their first note and differ in the second); a test holds it at the first and the last level. Nothing passes silently: the level table shows `22/22` and on in the not-measured column, and no distance.

**Interval stacks, every level.** The distance is the closest pair of options in semitones, which is steps of `osc.semi` (`ladder::intervals::closest_semitones`, pinned by a test). Every level lists its whole pool, so it is every item's closest pair.

| Level | Form | Pool | Options | Closest pair | Under `sound/1` |
| --- | --- | --- | --- | --- | --- |
| 1 | stack | P1 P8 | 2 | 12 semitones | not measured |
| 2 | stack | P1 P5 P8 | 3 | 5 | not measured |
| 3 | stack | P1 P4 P5 P8 | 4 | 2 | not measured |
| 4 | stack | P1 M3 P4 P5 P8 | 5 | 1 | not measured |
| 5 | stack | P1 m3 M3 P4 P5 P8 | 6 | 1 | not measured |
| 6 | stack or rising phrase | the same six; root A2 to E5, five timbres | 6 | 1 | not measured |
| 7 | stack or rising phrase | + m6 M6 | 8 | 1 | not measured |
| 8 | stack or rising phrase | + M2 m7 | 10 | 1 | not measured |
| 9 | stack or rising phrase | m2 to P8, all twelve (P1 leaves: twelve options at most) | 12 | 1 | not measured |
| 10 | stack, rising or falling phrase | all twelve | 12 | 1 | not measured |

From level 4 the closest pair stays a semitone, and each level moves one of the other things a staircase may move: the number of categories, then the context (form, root range, timbres, direction). A stack holds 2 s; a phrase is two legato notes of 800 ms.

**How big is a semitone to a listener?** In a two-interval "which is larger" task, non-musicians' thresholds for melodic interval size were about the size of the interval itself, 1 to 3 semitones; amateur musicians' were often over a semitone, and music students' under one (McDermott, Keebler, Micheyl and Oxenham 2010, [PMC2981111](https://pmc.ncbi.nlm.nih.gov/articles/PMC2981111), read 2026-11-29; the numbers are in its figure 2, and the text gives these ranges). So levels 1 to 3 (12, 5 and 2 semitones) are above an untrained listener's threshold, and from level 4 the closest pair is near or under it: that is where the game starts to train, and why no content is gated on it.

**Level 1's fairness is not shown by a measurement.** The 6-JND bar cannot be checked for P1 against P8: the 0.8 JND above is the wrong ruler's number, not evidence either way. What speaks for the pair: on a saw, the octave doubles every even partial of the root (about +9.5 dB each, for two equal saws in phase), which is the `osc.semi` +12 stack every synth player knows. It needs your ear: the taste-check WAVs hold the pair.

**Note naming, every level.** Opt-in, never in the default workout (the composer skips game 9), with the honest copy above. Single notes of different pitch are what `sound/1`'s pitch reading is for, so every pair is measured.

| Level | Pitch classes | Options | Closest pair | Under `sound/1`: min / 10th percentile / median | Observer |
| --- | --- | --- | --- | --- | --- |
| 1 (MUS) | any two a fourth or more apart | 2 | 5 semitones | 20.4 / 20.9 / 25.9 JND (6 needed) | 100 % |
| 2 | E F | 2 | 1 | 4.1 / 4.2 / 4.5 (2 needed) | 100 % |
| 3 | E F F# | 3 | 1 | 4.2 / 4.3 / 4.5 (2 needed) | 100 % |

The order is Wong et al. 2025's ([PMC12325523](https://pmc.ncbi.nlm.nih.gov/articles/PMC12325523/), read 2026-11-29): start at F and add one class at a time next to the set, from below and from above in turn, over three octaves. `ladder::pitch::WONG_ORDER` holds all twelve (F E F# D# G D G# C# A C A# B).

**Note naming stops at level 3, and going on needs your decision.** With all twelve levels built, every level passed audibility (4.0 JND at the least) and the observer, and the staircase check failed: "1 of 5 acuities have a threshold on the ladder", the other four "too easy". The simulated listener is a discriminator, right whenever two options are far enough apart, and a semitone is 4 JND, so it is never wrong. What makes note naming hard is memory for a pitch with no reference, which the simulation does not model. A ladder under four levels is not simulated, so three levels are what passes today without bending a check. The choices:

| Choice | What it takes |
| --- | --- |
| **A (default until you say): keep 3 levels** | Nothing. The game is playable and narrow |
| B: all 12 levels, the staircase check reported and not enforced for game 9 | Nine rows in `pitch.rs` (they are `WONG_ORDER`'s prefixes) and one exemption in `ear-check`; the drill's 3-down/1-up then finds how many classes you name at 79 % |
| C: Wong's own rule | B, plus mastery steps (90 % at a level before the next) in the drill player, a *none of these* answer for notes outside the set, and an answer deadline: none is in ear generator v1 or the drill today |

**The golden moved on purpose.** `crates/enth-music/tests/golden/ear-v1.txt` gained 11 blocks (1,672 lines: `g=05 l=02` to `l=10`, `g=09 l=02` and `l=03`), and `tools/lesson/src/ear/golden/items-v1.txt` gained the same 11 lines. No existing line changed in either.

**Taste check.** 39 WAVs (never played by the lane) and `MANIFEST.tsv` are in `~/code/enth-scratch/r45/g1/wav/`: per level, a question, the option next to its answer in the same context, and a second question. Clips are matched to one RMS level, as playback matches them.

**Open.** (1) Level 1's listening review, above. (2) The note-naming choice, above. (3) Interval stacks has no simulated staircase; a ruler in semitones for `ear-check` (a listener model for interval size) would give it one, and is lane ECK's to add if you want it. (4) Whether the melodic form should come before the harmonic one: phrases are commonly held to be easier than stacks (not checked against a study here), and this ladder follows the order of "The games" (stacks first, because a stack is `osc.semi`).

## The parameter games' ladder (lane G4)

**Built 2026-11-29.** The tables are `enth_challenge::ear::ladder` (levels, Ear check's staircases, the *not measured* list); the items are `ear::params`. It replaces level 1 of each game as CV3 left it, so [`ear-check` as built](#ear-check-as-built-lane-eck)'s numbers for games 1 and 3 (2.0 and 0.4 JND, 4 of 10 parameters, the 8-to-1 step ladders) are superseded by this section.

**Each control has its own distance.** A level no longer moves every control by one number of parameter steps: on the games' base (the starter, the held note) a step is worth very different amounts under `sound/1`, so a level names its controls as *moves*, each with its distance in tenths of a parameter step, up and down apart, or the values a wave or a mode may take. Measured on the base (JND, the smaller of the two directions of comparison):

| Control | One parameter step | What `sound/1` hears |
| --- | --- | --- |
| `filter1.cutoff` | 2 semitones | Down: 0.8, 1.7, 2.6, 3.5, 4.5, 5.4, 6.4, 7.4 JND at 1 to 8 steps (about 0.95 a step). Up it flattens: 1.6 at 2 steps, 3.0 at 4, 4.2 at 6, 5.3 at 8, 6.4 at 10, 7.3 at 12 |
| `filter1.resonance` | 10 points | Up from 10 %: 0.6, 1.1, 1.4, 1.6, 1.8, 2.0, 2.4, 2.9, 3.3 at 100 %. The range ends there |
| `filter1.mode` | any change | `hp` 18.6, `bp` 12.1, `notch` 6.7 |
| `osc1.wave` | any change | `sine` 16.0, `triangle` 10.9, `table` 5.3, `pulse` 3.7 |
| `osc1.semi` | 1 semitone | 4.6 a semitone (the pitch guard) |
| `osc1.fine` | 3 cents | 0.047 a cent: 2.0 at 42 ct, 4.6 at 100 ct |
| `env1.release` | × 1.5 | Up: 1.3 at 600 ms, 2.6 at 901 ms, 3.9 at 1350 ms, where the phrase's 1.5 s tail ends. Down: 0.8, 1.4, 1.7, 2.0, then 2.1 at any shorter time |
| `env1.attack` | × 1.5 | 0.0 up to 67 ms, 0.1 at 102 ms, 0.6 at 345 ms, 1.9 at 1.17 s: **not measured** |
| `env1.sustain` | 10 points | 0.0 from 100 % down to 50 %, 0.4 at 20 %, 1.2 at 10 %, 4.2 at 0 %: **not measured** |
| `env1.decay` | × 1.5 | 0.4 at most, at any time from 0 to 7.7 s: **not measured** |

**Spot the change: 7 levels.** The options grow from 2 to 6 while the closest pair falls about a JND a level, to the 2-JND floor. The closest pair is each item's least distance among A against every option's B and every two options' Bs (`params::spot_option_draw` gives the B an item would have played had another option moved). `ear-check`, 24 items a level, seed `0x45434B5F7631`:

| L | Options | The moves (from cutoff 2 kHz, resonance 10 %, saw, low-pass, release 400 ms, attack 5 ms, sustain 70 %) | Closest pair, min / median (JND) | Needed | Pairs not measured |
| --- | --- | --- | --- | --- | --- |
| 1 | 2, the filter against the oscillator | Cutoff 24 st up or 16 st down; mode to `bp` or `hp`; semitones ± 2; wave to `sine` or `triangle` | 7.3 / 7.4 | 6 | 0 of 72 |
| 2 | 3, always these three | Cutoff 18.6 st up or 13.2 down; mode to `bp` or `hp`; wave to `sine` or `triangle` | 5.7 / 6.0 | 2 | 0 of 144 |
| 3 | 4 | Cutoff 14.8 st up or 11 down; mode; semitones ± 1; wave; *attack to 153 ms; sustain to 30 %* | 4.6 / 4.6 | 2 | 122 of 240 |
| 4 | 5 | Cutoff 11.2 st up or 9 down; mode, with `notch`; semitones ± 1; wave, with `table`; release to 1350 ms; *attack to 102 ms; sustain to 30 %* | 3.9 / 3.9 | 2 | 159 of 360 |
| 5 | 6 | Cutoff 8.8 st up or 7.4 down; resonance to 100 %; mode; fine ± 69 ct; wave; release to 1350 ms; *attack to 102 ms; sustain to 40 %* | 3.2 / 3.2 | 2 | 214 of 504 |
| 6 | 6 | Cutoff 6 st up or 5.2 down; resonance to 79 %; mode; fine ± 49.5 ct; wave, with `pulse`; release to 901 ms; *attack to 67 ms; sustain to 40 %* | 2.2 / 2.2 | 2 | 179 of 504 |
| 7 | 6 | Cutoff 5.6 st up or 5 down; resonance to 73 %; mode; fine ± 45 ct; wave; release to 34 ms; *attack to 45 ms; sustain to 50 %* | 2.1 / 2.1 | 2 | 199 of 504 |

The moves in italics are placed by parameter steps, not by `sound/1` ([below](#the-not-measured-list)). The ideal observer scores 100 % at every level (95 % is needed at the top), the bias bots stay within 1.0 % of chance over 10,000 items. Simulated listeners over the ladder: steep (0.85 JND a level), monotone, 94.3 % of 40-trial estimates within one level (worst cell 87.7 %), success at threshold 78.8 to 83.0 %, and three of five acuities (0.5, 0.7 and 1) have a threshold on it. The same checks pass for samples of 4 to 24 items a level and under three other seeds.

Three rules shaped the pools beyond the distances:

- **A level's distance does not depend on which options an item drew.** From level 2 on, so many controls sit at the level's distance that an item without any of them is rare (1 in 15 at level 3, 1 in 21 at level 4) or impossible. A first draft had the cutoff alone at the level's distance, and a 19-item sample then read level 3 as 8.7 JND.
- **Semitones and fine tuning never share a level.** A semitone and 87 ct are 0.6 JND apart, and no ear can say which knob made the shift. Semitones to level 4, fine tuning from level 5.
- **A value joins where its nearest neighbour is far enough:** `notch` is 2.7 JND from a cutoff 24 st up (so from level 4), `table` 3.9 from a cutoff 16 st down (level 4), `pulse` 2.7 from a full resonance (level 6).

**It differs from the plan's ladder** ([The games](#the-games)) where `sound/1` on the starter cannot follow it: level 1 is the filter against the oscillator, not against the envelope (no envelope move reaches 6 JND); levels 2 and 3 mix modules (one module has too few measured controls); there are 7 levels, and no level changes the base, the note or a preset yet.

**Dial it in: 5 levels.** One knob, measured controls only, because `sound/1` scores the round. The pass tolerance narrows from 4 to 1.5 JND (`ladder::DIAL_TOLERANCE`); a level's pass mark is that distance on `sound/1`'s curve. `crates/enth-challenge/tests/g4_dial.rs` plays every distinct round of 64 items a level through the real scorer:

| L | Within | Pass mark | The knobs | Closest start (JND from the target) |
| --- | --- | --- | --- | --- |
| 1 | 4 JND | 58 % | Cutoff, mode, semitones ± 2, wave (level 1's moves above) | 7.3 |
| 2 | 3 JND | 67 % | Cutoff, mode with `notch`, semitones ± 1, wave with `table` | 4.6 |
| 3 | 2.5 JND | 72 % | Cutoff, mode, semitones ± 1, fine ± 87 ct, wave, release to 1350 ms | 3.9 |
| 4 | 2 JND | 78 % | Cutoff, resonance to 100 %, mode, fine ± 87 ct, wave with `pulse`, release to 1350 ms | 3.3 |
| 5 | 1.5 JND | 84 % | Cutoff 8 st up or 6.8 down, resonance to 90 %, mode, fine ± 69 ct, wave, release to 901 ms | 2.6 |

The untouched start is at least 6 JND from the target at level 1, 2 JND above it and a JND beyond the tolerance at every level, so it never passes; the target passes. Two knobs from level 6 (the plan) are not built.

**Ear check: a staircase per control.** A set (`EarSpec` game 3) has one level, the first rung of the cutoff's staircase: 7.4 JND for every item (6 needed), the ideal observer at 100 %. The staircases are `ladder::CHECK_LADDERS`, played with `params::ear_check_rung(control, rung, …)`; each moves one way only, so a threshold is one number in the control's unit (`CheckLadder::sizes`, which the drill player's `Ladder` takes):

| Control | Rungs, easiest first | Measured (JND) | JND a rung | Acuities on it | Within one level (worst cell) | Success at threshold |
| --- | --- | --- | --- | --- | --- | --- |
| `filter1.cutoff`, down | 16, 14, 12, 10, 8, 6, 4, 2 st | 7.4, 6.4, 5.4, 4.5, 3.5, 2.6, 1.7, 0.8 | 0.95 | 4 of 5 | 94.2 % (80.3 %) | 79.1 to 82.6 % |
| `filter1.resonance`, up | 90, 70, 30, 10 points | 3.3, 2.4, 1.4, 0.6 | 0.94 | 3 of 5 | 98.8 % (93.7 %) | 76.7 to 81.1 % |
| `osc1.fine`, up | 100, 75, 51, 25.5, 12 ct | 4.6, 3.4, 2.3, 1.2, 0.6 | 1.11 | 5 of 5 | 98.4 % (92.0 %) | 77.0 to 82.8 % |

All three pass the F1e criteria. The cutoff's worst cell was 72.7 % on ECK's reference ladder, whose rungs mixed both directions at 0.77 JND a rung; one direction at 0.95 a rung lifts it to 80.3 %. The resonance and fine staircases start where their ranges end (3.3 and 4.6 JND), under the plan's "starting at 8 JND". The release has no staircase: `sound/1` hears it only between 1.3 JND (one step up; a v2 draw refuses a smaller move) and 3.9, which holds two of the five acuities.

### The not measured list

`ladder::NOT_MEASURED`: every step of an observable Basic-tier parameter that `sound/1` cannot rule on through the held note. `ear-check` lists pairs with these controls apart and counts them neither as audible nor as inaudible.

| Parameter | Steps | Why `sound/1` cannot say | In the games |
| --- | --- | --- | --- |
| `env1.attack` | Every step | The spectrum pooled over the held note carries no onset shape: 0.1 JND at 102 ms, 1.9 at 1.17 s | Spot the change from level 3, by parameter steps: 153, 102, 67 and 45 ms. **Needs a listening review** |
| `env1.sustain` | Every step above 0 % | Clips are compared at one loudness: under 0.5 JND down to 20 % | Spot the change from level 3, by parameter steps: to 30, 40 and 50 %. **Needs a listening review** |
| `env1.decay` | Every step | Above a 70 % sustain the decay shapes 3 dB of level and no spectrum: 0.4 JND at most | **In no game.** It needs a base with a low sustain (a pluck) |

Measured, but short of what a level needs, so held back rather than listed: the release (2.1 JND at most downward, 3.9 upward) joins at level 4, the resonance (3.3 at most) at level 5, fine tuning (2.0 at 42 ct) at level 5.

**Coverage.** The base has 10 observable Basic-tier parameters. Nine are in a pool of game 1 or 2: cutoff, resonance, mode, wave, semitones, fine, attack, sustain and release (Dial it in holds the seven measured ones). `env1.decay` is in no pool and on the list above; `ear-check`'s coverage check counts a listed parameter as accounted for and prints it apart.

**S2a's kinds are not in the pools.** The pools are addresses on the frozen template 0 (`starter-v1.patch.json`: `osc`, `noise`, `svf`, `comp`, `reverb`, `adsr`, `lfo`), never a catalogue walk, and `ear-check`'s coverage walks that base's modules. So unhiding S2a's eleven kinds changed nothing here: the observable Basic-tier set is the same 10 as on 2026-10-25. Whether the parameter games should ask S2a parameters (which needs a base that holds them) is an open decision.

**`ear-check` follows the ladder** (ECK's files, edited by G4): Spot the change's counterfactuals come from `params::spot_option_draw`; the step ladders are `CHECK_LADDERS`' rungs; the *not measured* reasons come from `NOT_MEASURED` first; coverage counts a listed parameter as accounted for.

**Goldens moved on purpose** (2026-11-29): `tools/lesson/src/ear/golden/items-v1.txt`, lines `g=01 l=01` and `g=03 l=01` changed and `g=01 l=02` to `l=07` added; the item pin in `ear/params.rs` (`b8e57cb7…` to `88cebd47…`, now over every level of the three games). Generator v1's golden, the challenge codes and `structure/1`'s golden did not move.

## The ear skeleton as built (lane SKE)

**Built 2026-11-30 (freeze point F2e).** Spot the change and Interval stacks play end to end in the plugin (feature `ear`, off by default) and through `enth ear`. The references are [plugin.md](plugin.md#ear-games-lane-ske-r4) and [agent-cli.md](agent-cli.md#ear-games-on-the-command-line-enth-ear); what a game lane and lane EUI need to know:

- **Every choice game already prepares and plays** in the shell and the CLI: the jobs are generic over `questions_at`. The plugin's panel lists the two skeleton games only (`enth_plugin::ear::games`); `enth ear list` shows all ten with which it plays. A new level needs nothing here.
- **Playback.** A clip is rendered at the host's rate, level-matched (`enth_challenge::ear::question::level_match`: −23 LUFS, the gain capped at full scale) and played **once, from its first frame**, through the Target slot, with the transport stopped. A level that makes level the cue must skip the match: none does today, and nothing in a question says so yet (a field for G3's or EUI's to ask for when one needs it).
- **Clip names** are the shell's and the CLI's, the same in both: `A` and `B` (Spot the change), `1` to `3` (Ear check's intervals), `Play` (one stimulus). Every clip plays while the question is open. **The replay with the answer has no clip of its own yet:** the counterfactual clips (`enth_music::ladder::with_answer`, Spot the change's `spot_option_draw`) are what lane EUI's replay asks the shell to add, as `EarExample::replay` clips.
- **A run is one game at one level.** The drill player (the staircase, bursts, the `drills` field, the workout) is not wired into the plugin: it comes with lane EUI's view. `EarRequest::Result` carries what it needs.
- **`enth ear check` prints the keys**, and a set's keys are computable from its five integers: practice, never proof (ear duels say the same, [above](#ear-duels)).

## The chord, rhythm and progression ladders (lane G2)

**Built 2026-11-29.** Chord quality has 7 levels (`enth-music/src/ladder/chords.rs`), Rhythm pattern 8 (`ladder/rhythm.rs`, listening only) and Progressions 7 (`ladder/progressions.rs`). Level 1 of each is lane MUS's and did not move. `cargo xtask ear-check --only chord --only rhythm --only progressions` exits 0 with the ladder checks enforced: 182 checks, all pass.

**`sound/1` is the wrong ruler for all three games, so no pair of them is measured.** That is the same finding as G1's for Interval stacks, measured again here for each game. Each level's distance is stated in the game's own steps instead (tones, grid steps, chords), by a function a test pins, and **no staircase is simulated**: `ear-check` simulates a listener over measured rows only, and these games have none.

| Game | What `sound/1` says | Why that is not what is heard |
| --- | --- | --- |
| Chord quality | Its spectrum: two qualities on one root are 0.0 to 0.3 JND apart (the median over contexts; 0.0 at the least for every pair). Its whole number: major against minor 48 JND at the median and 0.1 at the least; minor against the dominant seventh 0.9 at the median | The spectrum is pooled over mel bands, where one tone moved a semitone hardly shows. The rest is the pitch guard, which reads one pitch per clip: for a chord a subharmonic of its tones that jumps by octaves with the quality, the root and the timbre |
| Progressions | Its spectrum: any two of the eleven four-chord loops in one key are 0.0 to 0.4 JND apart (median), and the three-chord cadence is 3.1 to 3.4 from each. Its whole number: 48 between a major loop and a minor one, 0.4 at most between two major loops | The features are pooled over the clip, and two loops in one key share most of their tones. The 3.3 is the cadence's length and its sevenths. The 48 is the guard's reading of the first chord (I against i), not of the loop |
| Rhythm pattern | Patterns of one size: nothing (the same notes at other times; ECK's *order or timing only* rule). Patterns of two sizes: 2.3 to 4.4 JND at level 1 | Between sizes it hears the share of pattern notes against metronome clicks, which is how many onsets and never when. When is what the game asks |

Measured with the tool's own metric (`ear/metric.rs`): chords on all eleven qualities in root position, held 2.5 s, on roots C3, D#3, G3, A#3 and C4 with the pad, the organ and the saw, and on C3, G3 and C4 with the sine and the pluck (21 contexts); progressions on all twelve loops in C, E and G with the pad and the organ (6 contexts). The scratch probe is `~/code/enth-scratch/r45/g2/probe-scratch.rs`, not in the repository.

**Level 1's 0.1-JND pairs are listed, not fixed.** `ear-check` on main reported Chord quality's level 1 as 0.1 / 0.5 / 48.4 JND (least, 10th percentile, median) with 4 of 24 items short, and Progressions' as 0.1 / 0.2 with all 24 short. Both are the table above: the chord items that read 48 are those where the guard's subharmonic happened to differ between major and minor, and the four that read 0.1 are those where it happened to agree; the two progressions start on the same chord, so the guard is silent and only the pooled spectrum is left. No change to the clip moves that (a sine, a pluck, other roots: the spectrum stays at 0.2 or under), so every pair of the two games is listed with the reason "chords (sound/1 reads one pitch per clip and pools its spectrum over it)". Rhythm's pairs are listed as "the options differ only in order or timing" (one size) or "rhythms on the same keys (sound/1 pools its features over the clip: how many onsets, never when)" (two sizes). The rules are `chords` and `rhythms_on_the_same_keys` in `tools/lesson/src/ear/audibility.rs`; a test holds them at each game's first and last level, and holds Frequency finder and note naming measured. Nothing passes silently: the level table shows `13/13` and on in the not-measured column, and no distance.

**Chord quality, every level.** The distance is the fewest tones two options do not share on one root (`ladder::chords::closest_tones`): 2 is one tone moved, 1 is one tone added. Every level lists its whole pool, so it is every item's closest pair.

| Level | Pool | Options | Closest pair | Context | Under `sound/1` |
| --- | --- | --- | --- | --- | --- |
| 1 (MUS) | maj min | 2 | 2 tones: the third, moved a semitone | Root position, root C3 to C4, a pad, an organ or a saw, held 2.5 s | not measured |
| 2 | maj min dim aug | 4 | 2: a third or a fifth, a semitone | The same | not measured |
| 3 | maj min dim aug sus2 sus4 | 6 | 2: a semitone | The same | not measured |
| 4 | The same six | 6 | 2: a semitone | Root G2 to G4, five timbres (a pluck and a sine join) | not measured |
| 5 | + dom7 maj7 min7 | 9 | 1: a triad against its seventh | The same | not measured |
| 6 | + hdim7 dim7, all eleven | 11 | 1 | The same | not measured |
| 7 | The nine without sus2 and sus4 | 9 | 1 | Any inversion | not measured |

- **The closest pair is a semitone on one tone from level 1 on.** That is the game: about 70 % of listeners sit near chance on major against minor ([The games](#the-games), Chubb 2013), so the ladder cannot start easier than its hardest idea. What a level moves is the number of categories, then the context, then the voicing. **No content is gated on it.**
- **Inversions leave the suspended chords out.** G sus4 in first inversion holds the keys of C sus2 in root position, so with inversions the two names are one sound (a test pins the identity). Level 7 has 9 options where level 6 has 11.
- **Level 1's fairness is not shown by a measurement.** The 6-JND bar cannot be checked for major against minor. It needs your ear: the taste-check WAVs hold the pair.

**Rhythm pattern, every level** (listening only; tap-back is lane TAP's). Four options at every level, a pluck over metronome clicks at 100 bpm, a bar of count-in and two bars of the pattern. The distance is the number of grid steps at which two options differ (`ladder::rhythm::Level::closest_steps` is the least a level allows; the middle column is what 2,000 items a level drew). One step is a sixteenth, 150 ms.

| Level | Grid | Onsets | Syncopation (Longuet-Higgins and Lee) | Closest pair allowed | Closest pair of an item: least / median / most | Under `sound/1` |
| --- | --- | --- | --- | --- | --- | --- |
| 1 (MUS) | Eighths | 3 to 6 | 0 or 1 | 3 steps | 3 / 3 / 4 | not measured |
| 2 | Eighths | 3 to 6 | 0 to 2 | 2 | 2 / 2 / 4 | not measured |
| 3 | Eighths | 3 to 6 | 2 to 4 | 2 | 2 / 2 / 4 | not measured |
| 4 | Sixteenths | 4 to 8 | 0 to 2 | 3 | 3 / 3 / 7 | not measured |
| 5 | Sixteenths | 4 to 8 | 3 to 5 | 3 | 3 / 4 / 8 | not measured |
| 6 | Sixteenths | 5 to 9 | 6 to 11 | 2 | 2 / 3 / 7 | not measured |
| 7 | Sixteenths | 4 to 8 | 3 to 8 | 2: one onset moved a sixteenth | 2 / 2 / 2 | not measured |
| 8 | Sixteenths, swung 60 % | 4 to 8 | 3 to 8 | 2: one onset moved | 2 / 2 / 2 | not measured |

- **The order is the plan's:** syncopation from low to high (on eighths, then on sixteenths), then density, then swing. The grid change at level 4 starts again at low syncopation with far options.
- **Near options (levels 7 and 8).** The first pattern is drawn by the rule; each other option is that pattern with one onset moved to the free step beside it (`ladder::rhythm::variants`). The answer is then drawn among the four, so being the pattern the others were made from says nothing: the bias bots stay within 0.7 % of chance at both levels.
- **Swing** puts the off sixteenths 180 ms into their pair, not 150. The grid a player marks does not change.
- **The distance in steps is not monotone** (3, 2, 2, 3, 3, 2, 2, 2): levels 4 and 5 trade closeness for the finer grid and the syncopation. Whether that order is the right one is a listening question.

**Progressions, every level** (R4b). In the default workout or not is the composer's rule, which this lane did not change: [The games](#the-games) makes only note naming opt-in. Four chords of 1.2 s on a pad or an organ in any of 12 keys, voiced with small moves. The distance is the number of places at which two options play a different chord (`ladder::progressions::closest_chords`).

| Level | Pool | Options | Closest pair | Under `sound/1` |
| --- | --- | --- | --- | --- |
| 1 (MUS) | I-IV-V-I, I-V-vi-IV | 2 | 3 chords | not measured |
| 2 | + I-IV-I-V | 3 | 2 (I-IV-V-I against I-IV-I-V: the same chords, the last two in the other order) | not measured |
| 3 | + I-vi-IV-V | 4 | 2 | not measured |
| 4 | + I-vi-ii-V, I-ii-V-I | 6 | 1 (ii against IV, which share two tones) | not measured |
| 5 | + I-iii-IV-V | 7 | 1 | not measured |
| 6 | + i-iv-V-i, i-VI-III-VII, i-VII-VI-V, i-iv-VII-III | 11 | 1 | not measured |
| 7 | + ii7-V7-Imaj7, all twelve | 12 | 1 | not measured |

The functions arrive in the order of `theory::PROGRESSIONS` (tonic, subdominant and dominant, then vi, ii and iii, then the minor loops and the seventh cadence). The cadence has three chords, so its clip is 1.2 s shorter than the others: that is a property of the progression a listener may use, and the *longest* bot stays at chance because every level lists its whole pool.

**The golden moved on purpose.** `crates/enth-music/tests/golden/ear-v1.txt` gained 19 blocks (2,888 lines: `g=06 l=02` to `l=07`, `g=07 l=02` to `l=08`, `g=08 l=02` to `l=07`), and `tools/lesson/src/ear/golden/items-v1.txt` gained the same 19 lines. No existing line changed in either.

**`ear-check`'s time.** With 19 more levels the whole run is 325 checks in 134 s on the dev machine under load (4 threads: 8 s golden, 120 s levels, 6 s staircases), against the 99 s lane G1 measured before G4's and these levels. The tool spreads a fixed budget of rendered items over the levels, so the full run now measures 6 items a level (13 when only these three games run), and every other lane's ladder still passes at that sample. The 10-minute CI limit is not near.

**Taste check.** 66 WAVs (never played by the lane) and `MANIFEST.tsv` are in `~/code/enth-scratch/r45/g2/wav/`: per level, a question, the option next to its answer in the same context, and a second question. Clips are matched to one RMS level, as playback matches them.

**Open.** (1) Level 1 of Chord quality and of Progressions: a listening review, above. (2) None of the three games has a simulated staircase. A listener model in each game's own steps (tones, grid steps, chords) for `ear-check` would give them one; it is lane ECK's to add, and the same request as G1's for Interval stacks. (3) Rhythm's level order, above. (4) Chord quality's level 7 drops two categories; a ladder that keeps the suspended chords in root position only would hold 11 options, at the cost of a voicing that tells which family the chord is in.

## The Frequency finder's bands (lane G3)

**Built 2026-11-29.** Frequency finder has 10 levels (`enth-music/src/ladder/bands.rs`): the svf form on levels 1 to 4 (`SVF_LEVELS`) and the EQ form on levels 5 to 10 (`EQ_LEVELS`), a peak on the [offline biquad](#the-offline-biquad-as-built-lane-bq), not the engine's `eq` module. Level 1 is lane MUS's and did not move. `cargo xtask ear-check --only frequency --strict` exits 0: every pair of every level is measured, and the staircase check passes.

**Every level.** The question is always "which band?", and the options are octave centres from 125 Hz to 8 kHz. `ear-check --only frequency`, 24 items a level, seed `0x45434B5F7631`; the distance is each item's closest pair of options under `sound/1`:

| L | Form | Source | Band | Options | Closest pair, min / 10th percentile / median (JND) | Needed | Pairs not measured |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 (MUS) | svf | noise | band-pass, Q 8 | 2 of 125, 250, 500, 2k, 4k, 8k, three octaves apart or more | 9.4 / 9.4 / 11.4 | 6 | 0 of 24 |
| 2 | svf | noise | band-pass, Q 8 | 3 of the seven octaves, two octaves apart or more | 7.2 / 7.5 / 8.2 | 2 | 0 of 72 |
| 3 | svf | noise | band-pass, Q 2 | 125, 500, 2k and 8k, always these four | 6.1 / 6.1 / 6.6 | 2 | 0 of 144 |
| 4 | svf | saw on C2 | band-pass, Q 2 | 4 of the seven octaves, an octave apart or more | 3.7 / 4.3 / 4.8 | 2 | 0 of 144 |
| 5 | EQ | noise | +9 dB, Q 1.4 | 1k, 2k, 4k and 8k, always these four | 4.4 / 4.4 / 4.6 | 2 | 0 of 144 |
| 6 | EQ | noise | −9 dB, Q 1.4 | the same four | 3.7 / 3.7 / 3.7 | 2 | 0 of 144 |
| 7 | EQ | saw on C2 | +18 dB, Q 1.4 | all seven octaves | 3.0 / 3.0 / 3.3 | 2 | 0 of 504 |
| 8 | EQ | saw on C2 | +15 dB, Q 1.4 | all seven | 2.5 / 2.5 / 2.8 | 2 | 0 of 504 |
| 9 | EQ | saw on C2 | −20 dB, Q 1.4 | all seven | 2.2 / 2.2 / 2.4 | 2 | 0 of 504 |
| 10 | EQ | saw on C2 | −19 dB, Q 1.4 | all seven | 2.1 / 2.1 / 2.1 | 2 | 0 of 504 |

Q 1.4 is a band one octave wide. The ideal observer scores 100 % at every level (95 % is needed at the top), and the bias bots stay within 1.1 % of chance over 10,000 items. Simulated listeners over the ladder: flat (0.55 JND a level), monotone, 99.0 % of 40-trial estimates within two levels (90 % is needed on a flat ladder; 83.8 % are within one, worst cell 76.3 %), success at threshold 78.4 to 82.2 %, and three of five acuities (0.5, 0.7 and 1) have a threshold on it. The same checks pass under four other seeds (7, 12345, and 99 and 3 with 12 and 8 items a level), and in the full run, which measures 8 items a level.

**The top of the ladder is tight.** Levels 9 and 10 sit 0.1 to 0.2 JND over the 2-JND floor, and they differ by 1 dB: the simulated listener of acuity 1 has a threshold on the ladder only when both top levels are under about 2.4 JND with seven options. A change to `sound/1` or to the saw timbre can push them under the floor, and `ear-check` will say so. A first draft had a +13 dB boost two octaves wide (Q 0.7) at level 9; its closest pair depends on which band is the answer (median 2.2 to 2.7 JND by sample), and under seed 7 the staircase check failed on it.

**What `sound/1` hears of a band.** Probed on one clip per band (2.5 s held), every pair measured both ways and the smaller taken. Neighbouring octaves, from 125 against 250 Hz up to 4 against 8 kHz, in JND:

| Band | 125/250 | 250/500 | 500/1k | 1k/2k | 2k/4k | 4k/8k |
| --- | --- | --- | --- | --- | --- | --- |
| svf band-pass on noise, Q 8 | 48.8 | 49.6 | 53.0 | 4.1 | 4.8 | 5.1 |
| svf on noise, Q 2 | 2.7 | 3.2 | 3.5 | 4.0 | 5.1 | 5.7 |
| svf on noise, Q 0.7 | 2.4 | 2.5 | 2.7 | 3.2 | 4.2 | 5.0 |
| svf on the saw (C2), Q 2 | 5.3 | 4.4 | 4.3 | 4.4 | 4.7 | 4.1 |
| EQ peak on noise, Q 1.4, +12 dB | 0.0 | 1.7 | 4.2 | 7.4 | 9.1 | 9.6 |
| the same, +9 dB | — | 0.1 | 2.0 | 4.4 | 5.7 | 6.0 |
| the same, +6 dB | 0.0 | 0.0 | 0.0 | 1.4 | 2.2 | 2.5 |
| the same, +3 dB | — | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 |
| the same, −12 dB | 0.0 | 1.1 | 3.7 | 6.2 | 7.9 | 8.3 |
| the same, −9 dB | — | 0.0 | 1.8 | 3.7 | 5.0 | 5.4 |
| EQ peak on the saw (C2), Q 1.4, +18 dB | 4.3 | 3.6 | 3.4 | 4.1 | 3.4 | 3.0 |
| the same, +15 dB | 3.7 | 2.8 | 2.8 | 3.3 | 2.8 | 2.5 |
| the same, +12 dB | 3.0 | 2.0 | 2.1 | 2.4 | 2.1 | 1.9 |
| the same, +9 dB | 2.2 | 1.2 | 1.4 | 1.6 | 1.4 | 1.3 |
| the same, −18 dB | 2.8 | 2.1 | 2.5 | 2.9 | 3.1 | 2.8 |
| the same, −12 dB | 2.0 | 1.3 | 1.6 | 1.8 | 2.0 | 1.8 |
| EQ peak on the pad (C3), Q 1.4, +12 dB | 2.0 | 1.9 | 1.0 | 1.3 | 0.9 | 0.7 |

Third-octave neighbours between 1 and 4 kHz: 1.3 to 1.7 JND for the svf on noise at Q 8, and 0.0 to 0.4 for a +12 dB peak of Q 4.3 on noise. The raw tables are in the lane's scratch (`r45/g3/runs/p1.log` to `p3.log`).

Three things follow, and they shaped the ladder:

- **A narrow band of noise under about 1 kHz reads as a pitch.** At Q 8 the pitch guard adds about 50 JND an octave there, so levels 1 and 2 are limited by their pairs that cross 1 kHz (7 to 12 JND), and from level 3 the band is wide (Q 2), where the distance is the spectrum's alone.
- **`sound/1` hears a cut as a smaller change than a boost of the same size:** 0.84 times in noise (6.2 against 7.4 JND at 12 dB), and on the saw an 18 dB cut is worth about a 13 dB boost. So each cut level comes after the boost of its source, and the saw's cuts are deeper than its boosts.
- **A peak in noise is measured only from 1 kHz up and from 9 dB.** That is `sound/1`'s limit, not the ear's ([below](#what-sound1-cannot-rule-on-for-bands)). The saw gives all seven octaves, at larger gains.

**Sources for the choices.**

| Choice | Source |
| --- | --- |
| Octave bands, boosts that shrink, the weak bands found per person | Kim 2015's course ([JASA-EL 138](https://pubs.aip.org/asa/jasa/article/138/1/EL110/916336/An-assessment-of-individualized-technical-ear), report 01): 7 octave bands, boosts from +12 to +3 dB. The ladder takes the bands; it cannot follow the gains under 9 dB |
| Boosts before cuts, cuts deeper | Bücklein 1981, "The audibility of frequency response irregularities" (JAES 29 (3), 126–131; the abstract, read 2026-11-29): peaks are heard where valleys of the same size are not. Moore, Oldfield and Dooley 1989 ([PMID 2925997](https://pubmed.ncbi.nlm.nih.gov/2925997/), the abstract, read 2026-11-29): detection and discrimination are worse for notches than for peaks, more so for narrow ones |
| Bands an octave wide (Q 1.4), nothing narrower | Moore, Oldfield and Dooley 1989: the threshold height of a peak or depth of a notch in noise rises as it narrows (widths of 0.125, 0.25 and 0.5 times the centre), most for notches. Toole and Olive 1988 (JAES 36 (3), 122–142) measure the same against Q; only its abstract was read, so no number is taken from it |
| The top of the band range is not the easy end | Moore, Oldfield and Dooley 1989: performance was generally worse at 8 kHz than at 1 kHz. `sound/1` says the opposite in noise (9.6 JND at 4k/8k against 4.2 at 500/1k), so no level is made of the top bands alone |
| Noise, then the saw | [The games](#the-games): noise → saw → patch → chord. The patch and the chord are not built (the pad measures 0.7 to 2.0 JND at +12 dB) |

None of these papers gives a threshold for *naming* one of several octave bands, which is what the game asks; the levels are placed by `sound/1`, and the papers set the order of the forms only.

### What `sound/1` cannot rule on, for bands

No pair of the shipped levels is unmeasured. These are kept out of the ladder because `sound/1` cannot place them; each needs a listening review, or another ruler, before it can be a level:

| Item | What `sound/1` says | Why that is not a ruling |
| --- | --- | --- |
| An EQ peak in noise under 1 kHz | 0.0 JND for 125 against 250 Hz at ±12 dB, an octave wide; 1.7 for 250 against 500 | The distance is taken net of the noise's own seed-to-seed spread, and the low octaves are few mel bands: a 12 dB change there is under that floor. An ear hears it |
| An EQ gain under 9 dB in noise; on the saw a boost under 15 dB or a cut under 19 | +6 dB in noise: 0.0 to 2.5 JND; +3 dB: 0.0 everywhere. Saw: 1.2 to 2.2 at +9 dB, 1.9 at the least at +12, 2.0 at −18 over seven options | The same floor. Kim 2015 trains people down to +3 dB, so the ear's range goes on where the ruler stops |
| Third-octave bands in the EQ form | 0.0 to 0.4 JND at +12 dB, Q 4.3 | The same |
| Third-octave bands in the svf form above 1 kHz | 1.3 to 1.7 JND at Q 8 | Measured, and under the 2-JND floor: held back, not listed as unmeasured |
| Svf bands on noise under 1 kHz at Q 8 | 13 to 17 JND a third of an octave, about 50 an octave | The pitch guard's number, not the spectrum's. Real (a narrow band has a pitch), but not on the scale of the other levels; only levels 1 and 2 use Q 8 |
| Which of two sources is harder | Levels 7 to 10 (saw, 15 to 20 dB) measure harder than levels 5 and 6 (noise, 9 dB) | The two sources have different floors and scales under `sound/1`. To an ear an 18 dB boost may well be easier than a 9 dB one. **Needs your ear:** the taste-check WAVs hold both |

**It differs from the plan's ladder** ([The games](#the-games)): 7 bands at most, not 10, and no thirds; the gain falls only as far as `sound/1` follows it, and on the saw the gains are large; no log slider (generator v1 had no value answer then; lane EUF appended level 11, the slider, [below](#the-ear-views-open-items-as-built-lane-euf)), no resonant low-pass form (`EqKind` has none), no shelves, no patch or chord source. The svf form comes first and the EQ form second because that order is monotone under `sound/1`; an easy EQ level (+12 dB, two far bands, 12 to 14 JND) would sit beside level 1.

**The golden moved on purpose, append only.** `crates/enth-music/tests/golden/ear-v1.txt` gained 9 blocks (1,368 lines: `g=04 l=02` to `l=10`) and `tools/lesson/src/ear/golden/items-v1.txt` the same 9 lines. No existing line changed in either.

**Taste check.** 30 WAVs (never played by the lane) and `MANIFEST.tsv` are in `~/code/enth-scratch/r45/g3/wav/`: per level, a question, the option next to its answer, and a second question. Clips are matched to one RMS level, as playback matches them.

**Open.** (1) The listening review of levels 5 to 10, above: whether the saw levels are really the hard end. (2) Whether to add EQ levels `sound/1` cannot measure (+6 and +3 dB, the low octaves in noise, thirds), placed by parameter steps and listed as not measured, as G4 did for the attack and the sustain; it needs one rule in `ear-check`'s `audibility.rs` and a listening review. (3) A longer noise clip or more calibration seeds may lower the noise floor enough to measure the low octaves; not tried. (4) The log slider needs a value answer in the generator; lane EUF added it as level 11 of generator v1, append only ([below](#the-ear-views-open-items-as-built-lane-euf)).

## The Ear view as built (lane EUI)

**Built 2026-12-05.** The Ear column plays workouts and single games through the drill player, in the plugin (feature `ear`, still off by default) and in kittest. The reference is [editor.md](editor.md#the-ear-view-lane-eui); what the next lanes need:

- **Where the drill loop runs.** In the view's state (`enth-ui`'s `editor/ear/state.rs`), on `enth-learn`'s pure `Drill`, `compose` and `one_more`: an item is a one-question run of the session (`Item::plan`), the session judges, the drill takes the answer, and a finished drill goes to the shell as a record, which the plugin writes to the progress file after unlocking (`ProgressFile::observe_drill`, `finish_workout`). The session takes no type from the drill player, as before.
- **Games listed in the plugin:** every game answered by a choice (Spot the change, Interval stacks, Ear check, Frequency finder, Chord quality, Rhythm pattern, Progressions), with sessions of 16, 20, 40, 15, 15, 10 and 10 items. Lane EUF added Dial it in and the opt-in note naming ([below](#the-ear-views-open-items-as-built-lane-euf)); Tap back (lane TAP) is not listed.
- **The catalogue is the learner's.** A game offers the composer the skills its questions train **at the levels the learner has reached** (level 1 for a game never played), read off the generators' own questions (`enth_plugin::ear::games_for`), so a workout never asks for a skill not met yet, and a ladder that grows needs no table.
- **The replay with the answer** has its clips: after the answer the question's own clips stay open, and one replay-only clip per other option plays what that option would have sounded like, everything else held (`spot_option_draw` for Spot the change, `enth_music::ladder::with_answer` for the music games; Ear check has none, its options being the clips). They are rendered when one is first played, so an unanswered question costs no extra render. The words about the sound were crude here ("Cutoff moved by 4.0 of its steps", nothing for the music games); lane EUF moved them to the generators, in physical units.
- **Thresholds:** a session that stayed on one skill records a threshold (`Summary::measuring`): in the game's unit when the shell hands a ladder (`EarGame::ladder`), in levels otherwise. The Progress page prints whatever unit the file holds. Lane EUF hands the ladders that exist (semitones and octaves); ms, cents and dB are still open.
- **Round types:** label choice, clip choice and odd one out, and Match it are driven end to end by the view; the **slider estimate** is built on an additive session type (`EarQuestion::value`, `EarAnswer::value`, `EarKey::Value`, judged as `ear-value/1` judges) and driven in kittest, and since lane EUF asked by Frequency finder's level 11.
- **Not decided here:** when `ear` turns on (lane INT4). The confusable pairs (`Catalog::confusing`) are filled since lane EUF.

## The Ear view's open items, as built (lane EUF)

**Built 2026-12-05; merged on 2026-12-19 (lane EAR, with EV4's `enth ear` beside it: an `enth ear drill` is the plugin's drill, so it climbs Ear check's staircase and stops before the slider level).** Lane EUI left six items open; each is closed below, with what is still open at the end. Where this document was silent the lane chose, and says why. The feature `ear` is still off by default.

**1. A generator asks a value question: Frequency finder's level 11.**

- **What it is.** Level 10's stimulus (the saw on C2, a 19 dB cut, Q 1.4, any of the seven octave centres) answered by **placing the band on a logarithmic slider** from 88 Hz to 11.3 kHz (half an octave beyond the outer centres), right within **half an octave** either way. The skill is the nearest octave band (`ear.band.500`), so Review keeps one box per band whatever the answer's form.
- **Why level 11, and why the same stimulus.** [The games](#the-games) names the slider as Frequency finder's later form, and a ladder changes one thing per step: here the answer's form (no option list to compare against, so recall instead of recognition). Half an octave is the widest window that still tells two neighbouring octave centres apart.
- **Why in generator v1.** A released level never changes; a new level is appended. The golden files gained one block each (`g=04 l=11`) and no existing line moved. `Answer::Value { value, tolerance_milli, min, max }` has its own tag in the canonical bytes, so no choice question's bytes changed. **This reverses lane G3's note** that the slider waits for generator v2; if INT4 prefers v2, the level moves there unchanged.
- **How it is judged.** `music_question` maps it to `EarKey::Value` on `ValueScale::Octaves`, which `ear-value/1` already judges. `ear-check` plays the key's own value through the judge and a value one and a half tolerances away, which must be wrong.
- **What it is not.** One level. Third-octave centres and a narrower window need a listening review first: `sound/1` measures pairs of options, and a slider has none, so `ear-check` reports nothing on the level's audibility beyond level 10's own row. The staircase simulation runs over levels 1 to 10.

**2. Dial it in runs: the plugin starts the Recreate round.**

- **The round.** On `EarRecord::Match { spec, index }` the plugin starts `params::dial_it_in(&spec, index)` as a Recreate round (`Session::ear_match_start`) and reports it through `ShellEar::matched`: the one editable knob by the editor's name, its Review skill, and after the first scored submit whether it passed and where the target's knob was ("The target's Cutoff was 2.52kHz, 4 semitones above the start's 2kHz"). **Next** takes the result and starts the next round; `EarRecord::MatchEnd` ends the round and brings the player's patch back (`EndChoice::Restore`). The Recreate UI is unchanged.
- **A round origin of its own.** `RoundOrigin::Ear` (additive; an older build reads it as `other`): the round stashes like a game round, and `gr1-report` leaves it out, as it does Review rounds. A Dial it in round is practice on one knob, not a GR1 data point.
- **The first submit is the answer, unassisted** (lane EAR, 2026-12-19, review F1; the rule Review rounds follow). The round gives no hint before its first submit (`first_try`), so an answer cannot be the coach's move; after it the coach opens as in any round. A Reveal before any submit is a wrong answer with the same words, and Next moves on (before, the drill waited for a submit the revealed round no longer took).
- **It never takes over the player's round.** While a lesson or a round of the player's own is live the start is refused (`lesson_live`, `round_live`) and the panel says so (`round_live`'s hint names the control: "the Recreate bar's End menu: End and restore my patch"; lane EAR, review F4). A round the player ends by hand is gone from `matched`; the view waits and **Close game** leaves.
- **Listed** with sessions of 8 rounds (the table's 6 to 8) over the 5 levels G4 built. Its skills for the composer are its rounds' own knobs at the levels reached.
- **The words come from the challenge** (`enth_challenge::ear::question::dial_round`): the knob from its `editable` constraint, the sentence from its own draw, so they cannot disagree with what the scorer judges.

**3. Thresholds in physical units, from the ladders' own definitions.** One source of truth: `EarGame::ladder` is read from the ladder modules, and no table is typed twice.

| Game | Unit | Read from | A level means |
| --- | --- | --- | --- |
| Ear check | semitones | `ladder::check_staircase()` (the cutoff's measured staircase, G4) | the odd clip's cutoff distance: 16, 14, 12, 10, 8, 6, 4, 2 |
| Interval stacks | semitones | `ladder::facts::physical` over `intervals::closest_semitones` | the closest two options: 12, 5, 2, then 1 |
| Note naming | semitones | the same over `pitch::LEVELS`' least gap | 5, 1, 1 |
| Frequency finder | octaves | the same over `bands::resolution_millioctaves` | 3, 2, 2, then 1 (level 11: the window's width, 1) |
| Spot the change, Dial it in | none | — | a session mixes controls with different units |
| Chord quality, Rhythm pattern, Progressions | none | — | no physical axis (rhythm's steps are not monotone) |

- **Ear check can now measure a threshold.** Its drill has **8 levels: the rungs of the cutoff staircase** (`question::drill_questions_at`, `params::ear_check_rung`). Every question is on one skill (`svf.cutoff`), so 40 answers record a threshold in semitones (`Summary::measuring`). Before, a drill saw Ear check's one level and could measure nothing. A challenge or a code still names Ear check by its set level (`questions_at`), unchanged.
- **Why the cutoff.** It is the set's first control (`CHECK[0].moves[0]`), G4 measured its staircase end to end, and a drill names a game, not a control. The resonance (%) and fine tune (cents) staircases exist in `ladder::CHECK_LADDERS` and no drill plays them yet.
- **Music games span skills**, and a threshold is stored per skill, so their per-skill measure rarely fires. The end page's line therefore says the session's threshold in the game's unit whenever the staircase has one ("Interval stacks: 14 of 20 right, level 2 to 4, threshold about 2.0 semitones"). It is shown, not stored.
- **Not in ms or dB.** No game's ladder is on a time or a level axis today: Spot the change mixes them, and the EQ gains `sound/1` cannot measure are not levels. The units exist (`Unit::Ms`, `Unit::Db`, `Unit::Cents`); nothing records in them yet.

**4. Words about the sound, from the generators.** The shell passes `EarQuestion::about` on unchanged; "moved by N of its steps" is gone.

| Game | Words (after the answer) | Made in |
| --- | --- | --- |
| Spot the change | "Cutoff went down 16 semitones, from 2kHz to 794Hz"; a time says its ratio ("went up × 3.4, from … to …"); "Mode changed from lp to bp" | `question::move_words`: the size in the control's own just-noticeable unit (`priors::jnd`), the values as the editor prints them |
| Ear check | "Clip 2 had Cutoff lower by 16 semitones: 794Hz against 2kHz" | the same |
| Interval stacks | "A perfect octave: 12 semitones, F#4 and F#5 together" | `enth_music::ladder::facts::about` |
| Frequency finder | "A band of the sound around 500 Hz (Q 8.0)"; "A 19 dB cut around 500 Hz (Q 1.4)" | the same |
| Chord quality, Rhythm pattern, Progressions, Note naming | "A major chord: F3, A3 and C4"; "Notes on steps 1, 7, 9 and 15 of 16"; "I-V-vi-IV in D# major"; "The note was A3" | the same |

**5. Note naming is listed, opt-in.** `EarGame::opt_in` and `EarGame::note`: the home page lists opt-in games last, under "Optional, never in a workout", each with its note. Note naming's is the copy [The games](#the-games) gives, held once in `enth_music::ladder::facts::NOTE_NAMING_COPY`. The composer skips game 9 as before. The entry comes after every other game, so the rows above it keep their places (the REAPER `ear` scenario clicks by position).

**6. The confusable pairs are filled.** `ShellEar::confusable`, which the view hands to `Catalog::confusing`:

- **Intervals:** minor against major of the same number (m2/M2, m3/M3, m6/M6, m7/M7), derived from `theory::INTERVALS` (`ladder::facts::confusable_skills`), so a new interval needs no table.
- **Parameters:** attack against decay, and the reverb's room against its decay (`enth_challenge::ear::ladder::CONFUSABLE`, as [The drill player](#the-drill-player) names them). The decay and the reverb are in no game's pool yet; the pairs are listed so the rule holds the day they join.

**Tests.** `crates/enth-plugin/src/tests_ear.rs` (the real worker and session: the listing, the ladders, the staircase drill, the slider level, the words, the pairs through the composer, a whole Dial it in round and its refusal), `crates/enth-ui/tests/ear.rs` (kittest, by label: the generator's slider round, the replay's words, the opt-in entry and its copy, the pairs, the threshold line), `crates/enth-challenge/tests/euf.rs`, and `enth-music`'s `ladder::facts` and `ladder::bands` tests.

**Still open.** (1) The slider at third-octave centres and a narrower window, after a listening review of level 11. (2) Drills on the resonance and fine-tune staircases (% and cents), and any ladder in ms or dB. (3) A music game's session threshold is shown and not stored: storing it needs a per-game threshold in the progress file (lane DRL's type). (4) A Dial it in round does not survive a project reload (a draw target has no code; the round restores broken with its stash kept, as any challenge round outside a lesson). (5) The REAPER `ear` scenario was not run by this lane; the header overlap at 1200 px and Tap back were out of scope.

## Rhythm input

**The facts** (report 02 §4, *measured* in the vendored source): egui-baseview sets the frame's input time once per frame and events wait for that frame, so at about 30 fps an editor tap is quantised to up to about 33 ms. Fork patch 4 gives keyboard focus only while a text field is edited, so keys reach the host unless a tap pad takes focus; clicks always arrive. Host notes reach `process()` with a sample offset in the buffer. People also tap tens of milliseconds early (Repp 2005), so tap scoring needs an offset anyway.

- **Rhythm pattern comes first and needs no input timing** (listen, pick, mark a grid), so it ships in R4a.
- **Tap-back is call and response:** `taps/1` scores the intervals between taps after a best-fit offset, with a one-to-one match, so constant output, block and input latencies cancel.
- **Two tap sources, picked by lane TAP's measurement:**
  - *Editor taps stamped on arrival* (the default): fork patch 12 (lane FK4) records an instant per baseview event, plus a tap pad that takes focus. No audio-thread contact.
  - *Host MIDI in the response window:* the player writes note-on sample positions into a preallocated `rtrb` ring, with an overflow test under `assert_no_alloc`. Sample-exact on our side, but **a new audio-thread path, so it waits for the owner's OK** (question 8). REAPER's live-input offsets are unmeasured.
- **Tap-along waits** for a calibration screen (16 clicks, the median offset kept in progress).
- **Missing evidence:** real jitter on the owner's display, in REAPER, on Windows and macOS; whether the tap pad's focus grab works with fork patch 4 (the TAP spike, [phase-4.md](phase-4.md#open-checks)).

## Difficulty and the staircase

- **3-down/1-up (about 79 %) for drills and Ear check;** Recreate keeps its 2-down/1-up (about 71 %, [design.md §9](design.md#9-randomizer-and-difficulty)). A higher preset success rate meant more practice and larger gains (Jansen 2013, n = 207 over 6 weeks); letting learners pick their own rate gave no benefit (Jansen 2016); 85 % is theory for machine learners (Wilson 2019). So about 80 %, and no difficulty slider beyond Recreate's.
- **Items are placed by measured JND distance**, never by random settings: SoundGym's "pot luck" came from random settings. Each item's distance is stated in JND units under `sound/1`, or in parameter steps where `sound/1` is deaf.
- **What a staircase may move**, one thing at a time: the step in JND units, the number of categories, their similarity, the context (a sine, then generator levels 3–5), roving (note, wave, velocity) and memory load.
- **A 2-JND floor** (`choice_audibility`'s rule) for morale and fairness, although even impossible items teach a little (Amitay 2006).
- **No visible streak:** the staircase's run counter stays internal.
- **Simulated before it ships:** DRL's test retargets to 79 %, holds 75–85 % success, and recovers simulated listeners' 40-trial thresholds as the F1e judge ruled: **pooled over the simulated listeners, at least 90 % within one level on ladders of about one JND or more per level; every listener-and-start cell at least 75 %; flat ladders at least 90 % within two levels; success at threshold 75–85 %.** 40 answers cannot place a threshold within one level of half a JND (the maximum-likelihood bound is about 89 % there), so the criterion changed, not the rule: G1–G4 build ladders with steps of at least about one JND and list each level's measured distance, and the Ear view shows thresholds as trends.

## The drill player

Lane DRL, in `enth-learn` (L5). The skill is the unit of spacing; the game is its vehicle ([learn.md](learn.md#ear-skills-bursts-and-drills-r4-lane-drl)).

- **Skill keys:** `module.param` (Review's keys today) and `ear.*` (`ear.interval.m3`, `ear.chord.min`, `ear.band.1k`). The progress file keeps unknown keys, so this is additive.
- **Bursts:** 5 items on one skill, in any game; 4 or more right moves its box up, 3 holds it, 2 or fewer moves it down. Single answers in 2–4 option items are 25–50 % guessable.
- **Due skills choose the games.** A due `svf.cutoff` comes back as Spot the change one day, Dial it in another and Frequency finder later: varied retrieval, which is what generalises (Wright 2010). Weakness-targeted training beat uniform training for EQ (Kim 2015).
- **Interleaving:** each category is met alone first, then confusable ones mix (m3/M3, attack/decay, room/decay); one line of copy says why mixing feels harder (Carvalho & Goldstone 2014).
- **This closes learn.md's open item** "ear questions as Review items": a due skill without a Recreate step plays as a burst.
- **`StepKind::Drill`** (an `enth.lesson/2` piece, so a pack with one says `requires.lesson = 2` and an R2 or R3 build answers "needs a newer enth"; the F1e review's M1) lets a lesson play a drill; **the `drills` progress field** (additive) keeps thresholds per skill over time and the practised days.
- **As built (2026-10-22, lane DRL):** all of the above is in `enth-learn` and pure; [learn.md](learn.md#ear-skills-bursts-and-drills-r4-lane-drl) has the built form, the shell's loop and the numbers. Two things differ from the plan's wording. The estimate is the mean of the last up to 12 reversals (a 40-trial track turns about ten times), and "within one step in 90 % of 40-trial runs" holds pooled for steep ladders (a level of about a JND or more: 92 % over 60 simulated listeners), not in every cell and not for ladders of half a JND a level, where 40 answers cannot carry it (79 % within one level, 97 % within two): build ladders with steps of about a JND. The F1e judge ruled the criterion accordingly ([Difficulty and the staircase](#difficulty-and-the-staircase)), and these numbers meet it. And the composer drills every due skill its catalogue lists, so the shell lists only the parameter skills the learner has met.

## Workouts

- **A workout is 3 games × 12–20 items, about 10–15 minutes,** chosen by due skills, ending in "done for today", with "one more" optional. DRL's composer is pure: the same progress file on the same day gives the same workout.
- **After each item you replay A, B and the answer.** Practice plus passive exposure was the only regime that learned intervals and transferred to new timbres (Little 2019).
- **Feedback talks about the sound** ("the cutoff moved 3 semitones down"), never the person.
- **Progress is thresholds per skill over time,** in semitones, ms, cents or dB, plus a month calendar of practised days that is cumulative and can't be "lost".
- **After a break,** a warm-up one level below the last level reached, and no "you missed N days".
- **Not in R4:** streak counters (broken streaks cause drop-off, worse when self-blamed), loss messages, daily quests, "playing by appointment", grinding, currency, leaderboards (a leaderboard course lowered motivation and exam scores, Hanus & Fox 2015), perfect-pitch promises.
- **Dose:** the evidence conflicts (about 8 minutes a day learned fastest per trial in Molloy 2012; frequency discrimination needed more than 360 trials a day in Wright & Sabin 2007), so the default is short and the end is clear.

## The session and the Ear view

- **`session::ear`** (lane SE): questions go out as jobs, answers and taps come back with times the shell supplies, and nothing is saved per project, as with a create job; thresholds and practised days live in the per-user progress file.
- **`editor/ear/`** (lane EUI, feature `ear`): a right column like Create's, so a parameter game keeps its card in view; the Ear and Create columns are exclusive, and its overflow at 1200 × 800 is reported. Every round type is driven by label in kittest; 0 idle frames.
- **`enth ear`** (SKE, then EV4): play and answer ear games from the CLI, so agents can take them too (paid agent runs only with the owner's OK).

## Ear duels

Adaptive sessions diverge between players, so two players would hear different items. **Ear duels use a fixed ladder:** item *i*'s level depends only on *i*, and both players hear the same items. They come after R4's games exist. Anyone holding the code can compute the answer keys; the UI says so. The ear-challenge and ear-result codes are in [duels.md](duels.md#ear-duels).

## GR4

**Gate GR4** (proposed; the owner sets the criteria): the games are deterministic, fair and solvable, and you and your friends hear finer differences on trained skills than on held-out ones. The table of record will be `docs/r4-gates.md` (INT4, planned).

**Mechanical half** (CI: `cargo xtask ear-check`, lane ECK; built, with its exit policy and today's numbers: [as built](#ear-check-as-built-lane-eck)):

- **Determinism:** 1,000 items per game regenerate identical hashes on the six golden targets.
- **Audibility:** every option pair is at least 2 JND apart under `sound/1` (at least 6 at L1); items scored on parameter steps are listed apart.
- **Solvable:** an ideal-observer bot (picks the option nearest by `sound/1`) scores at least 95 % at the top level.
- **No leaks:** bias bots (always option 1, always the loudest, always the longest) stay at chance ± 3 % over 10,000 items.
- **Staircases** (as the F1e judge ruled): simulated listeners' 40-trial estimates are, pooled, within one level in at least 90 % of runs on ladders of about one JND or more per level; every listener-and-start cell at least 75 %; flat ladders within two levels in at least 90 %; training holds 75–85 % success at threshold. ECK checks ladder steps against `sound/1` distances where it can measure them and lists the rest as *not measured*.
- **Coverage:** every observable Basic-tier P1 parameter is in game 1 or 2, and bursts move Review boxes (proptests, as REV's).

**Human half** (local, per person, as GR2; about 2.5 h for you over two weeks):

| Part | What | Time |
| --- | --- | --- |
| Retest pilot (you) | Ear check on 4 skills twice, a day apart; "real change" is more than twice the retest spread | 2 × 12 min |
| Pre-test | Ear check on 4 skills: 2 to train and 2 held out, counterbalanced (A trains cutoff and decay and holds out room and detune; B the reverse), plus an interval block | 15 min |
| Training | Two weeks, at least six workouts of 15 minutes or less, on the trained skills only | About 1.5 h |
| Post-test | The same checks with new seeds; a delayed one (2–4 weeks) is optional | 15 min each |
| Transfer (exploratory) | GR2's family codes, trained against held-out families | 10 min |
| Debrief | Fun 1–5; too easy or too hard; "name something you now hear" | 3 min |

- **Why held-out skills:** test practice alone improves auditory thresholds (Amitay 2006), so only improvement *relative to the held-out skills* counts. Report 02's lighter gate (the level rises on two games over three sessions, about 40 minutes) would pass from test practice alone; it stays the alternative (question 10).
- **Proposed criteria:** the median person improves both trained skills beyond the retest bar and by more than the held-out ones; no trained skill gets worse on average; you and at least half the friends play at least one workout beyond the required ones (from the local log, sent by choice); everyone names something specific they now hear.
- **Results are described, not tested** (N = 3–6). Far transfer to Recreate is reported, not gated, because it is expected to be weak.
- **Privacy:** the progress file and logs stay local; people send them by choice, and INT4's `gr4-report` reads them, as `gr2-report` does.

## Risks

| Risk | Retirement |
| --- | --- |
| **Tap jitter:** a frame-quantised editor, the host's keyboard focus, unknown MIDI offsets per host | Listening-only rhythm first; interval scoring; the TAP spike; your REAPER check |
| **Scope:** six round types × five families × ladders | R4a first; tap-back and progressions after; one game per ladder lane |
| **`sound/1`'s deaf spots** make parameter games gate weakly | Parameter steps, a *not measured* list, a listening review |
| **No transfer evidence** for synth-parameter games | GR4's held-out design and the Recreate row: enth's own evidence |
| **Hard skills:** bimodal chords, slow intervals, absolute-pitch training sheds most players | Honest copy; no content gated on them; note naming opt-in |
| **Repetitiveness** | Many skills across four vehicles, roving, workouts with an end |
| **No crowd calibration** (no telemetry) | Measured distances and simulated listeners |
| **Monitors** | Nothing under 80 Hz below L5; level matching |
| **Columns squeeze cards** at 1200 × 800 | Ear and Create columns exclusive; an overflow report; since lane UIL the layout `beside` draws dense cards in lanes beside the column, none cut sideways (docs/editor.md) |
| **Your ears:** GR4 needs listening, and you can't always listen | The mechanical half in CI; short sittings; defaults |

## Decisions (provisional)

| Area | Decision (the default unless you say otherwise) | Evidence | Status |
| --- | --- | --- | --- |
| Order | Spot the change, Dial it in, Ear check, Frequency finder, Interval stacks, Chord quality, Rhythm pattern; then progressions, note naming, tap-back | Report 01 §4 | Needs you (Q1) |
| Perfect pitch | Opt-in note naming with honest copy, outside the default workout | Report 01 §2 | Needs you (Q2) |
| Difficulty | 3-down/1-up for drills and Ear check; items by measured JND distance; Recreate keeps 2-down/1-up | Report 01 §3 | Proposed |
| Sessions | 3 games, 10–15 min, a clear end; replay with the answer; thresholds in physical units; no streaks, leaderboards or currency | Report 01 §3 | Proposed |
| Spacing | Skill keys `module.param` and `ear.*`; 5-item bursts move boxes; due skills choose the games | Report 01 §3 | Proposed |
| Crate | `enth-music` at L1 | Report 02 §2 | Needs you (Q9) |
| Challenge v3 | `Target::Ear(EarSpec)`, `AnswerKind::{Choice, Value, Taps}`, scorers `ear/1`, `ear-value/1`, `taps/1` | Report 02 §2 | Proposed (F1e judge) |
| Drill player | In `enth-learn`: the staircase, ear skills into Review, `StepKind::Drill`, the workout composer | Reports 02 §2, 01 §3 | Proposed |
| EQ games | An offline RBJ biquad in `enth-dsp` now; S2's EQ wraps it; Frequency finder keeps its svf form | Report 02 §2–§3 | Needs you (Q7) |
| Rhythm v1 | Listening-only in R4a; tap-back on inter-onset intervals after TAP; no host transport | Reports 01 §2, 02 §4 | Proposed |
| Tap source | Editor stamps (fork patch 12) first; a host-MIDI ring only with your OK | Report 02 §4 | Needs you (Q8) |
| Generator freeze | Ear generator v1 freezes at INT4's friend build; ladders move its golden on purpose until then | This page | Proposed |
| Ear duels | A fixed ladder, after R4's games; computable keys said plainly | Report 01 §4 | Proposed |
| GR4 | The CI half plus trained against held-out skills over two weeks | Reports 01 §5, 02 §6 | Needs you (Q10) |
