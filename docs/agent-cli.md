# The `enth` CLI — built for agents, usable by humans

**Goal: an LLM agent can build a patch on its own** — choose modules, set parameters, render, get feedback it can act on, and iterate until the sound meets a goal. The same CLI serves humans, shell scripts, ML pipelines and other programs. An MCP wrapper can be added later as a thin shim over it.

## The division of labour

LLMs are good at intent and structure ("a pluck needs a fast attack and a filter envelope") and bad at tuning numbers by ear. Audio-input models tested in early 2026 performed near chance on basic attributes like pitch and brightness ([SonicBench, 2026](https://arxiv.org/html/2601.11039)). So the work is split three ways, plus a fourth role for a model that can hear:

| Who | Does what |
| --- | --- |
| **The LLM** | Picks modules and routing, sets rough values in real units, writes expectations for text goals, explains choices |
| **The engine** | Renders deterministically and measures: descriptors, pass/fail checks, distances, and *measured* parameter sensitivities |
| **The optimiser** | Fine-tunes the parameters the LLM chose to free, when there is a reference sound |
| **A listening LLM** (when its client takes audio) | Hears the reference and two or three candidates, names differences in character, picks among candidates, and turns what it hears into parameter changes; leaves pitch, timing, level and clipping to the engine's measurements |

![The agent loop: the LLM decides, the engine measures, the optimiser fine-tunes](media/agent-loop.svg)

**Models that hear (2026-12-14).** On 2026-12-13 GPT-6.3-Astra in Codex listened to a reference and its renders in a real session. It named differences no descriptor measures: "organ-like", a chord that stays bright too long, where a breath opens into a vowel. It heard clips passed as `data:audio/wav;base64,...` in mono 16-bit PCM WAV at 24 kHz (32 kHz too), 4 to 27 s long. A 44.1 kHz stereo clip was dropped, and enth's default stereo 32-bit float render has not been tried. It compared clips cut to the same window, zoomed in with a high-pass or the side channel, and read a small band-by-time table beside each listen. This adds a role and keeps the split: the engine still measures pitch, timing, level and clipping better than an ear. `enth guide --topic listen` covers making such clips and a fair A/B. `enth audition` makes them in one call, and `enth create --listen DIR` makes them for a job's target and candidates ([below](#listening-clips-enth-audition); lane AUD, 2026-12-14, from [the agent feedback backlog](agent-feedback-backlog.md)).

## Design rules

1. **JSON by default when stdout is not a TTY**; tables for humans. One JSON object per call (JSONL for streams). Every object carries `"schema": "enth.<command>/<version>"`.
2. **Real units everywhere.** `filter1.cutoff=800Hz`, `env1.attack=40ms`, `osc2.fine=12ct`, `comp1.mix=30%`. The CLI parses unit strings into the parameter's plain value using the parameter schema ([design.md §1](design.md#1-one-parameter-schema-eight-consumers)); normalised 0–1 values never appear in the CLI.
3. **Stateless files.** Every command reads a patch file and, if it changes it, writes it back, or a new one with `--out`. History is files: agents can branch, diff and roll back. An optional daemon may come later purely for speed.
4. **Deterministic.** Fixed default seed, sample rate (48 kHz) and render length; sorted keys; numbers rounded to 4 significant digits (2026-10-19, as built: an integral number prints exactly, so `65535` and `48000` survive; the `ops` and `inverse` arrays stay exact so they can be replayed).
5. **Self-describing.** `enth schema`, `enth modules`, `enth params <module>` and `enth guide` (a one-page workflow guide for agents) mean no outside docs are needed.
6. **Errors teach.** Exit codes are stable; error JSON says what was wrong and how to fix it:
   `{"error":"unknown_param","path":"filter1.cutof","did_you_mean":["filter1.cutoff"],"hint":"enth params svf"}`
   `did_you_mean` also draws on the CLI's alias table: names an agent is likely to guess, mapped to the catalogue's keys (`detune` → `fine`, `res` → `resonance`). So `osc1.detune` gets `"did_you_mean":["osc1.fine"]` where edit distance alone would find nothing. The table lives in the CLI and only feeds suggestions; the catalogue keys, which patches store, have no aliases.
7. **Small outputs.** Summaries by default; `--full` or `--fields` for more. Never dump a whole patch unless asked.
8. **Every edit is an op** — the same ops the UI emits and undo stores ([design.md §2](design.md#2-patch-model-ops-and-versioning)).
9. **Types are the schema.** Each output is a Rust struct (`Serialize + Deserialize + JsonSchema`, `deny_unknown_fields`) and `enth schema <name>` prints its JSON Schema (draft 2020-12, from `schemars`). Tests snapshot the output (insta), deserialize it back into the struct, and snapshot the schema itself, so code and schema cannot drift. There is no `jsonschema` crate: its default features pull in a C build. Any change to an output's shape, or to a field's meaning (like `decay_ms` between the spike and P1), bumps its version and updates the snapshots (AGENTS.md).

| Exit code | Meaning | Error codes (`enth.error/1`, as built in P1a) |
| --- | --- | --- |
| 0 | OK (for `check`: all expectations passed) | |
| 1 | Ran fine, but `check` had failures | |
| 2 | Usage error (bad flags) | `usage` (clap, with the usage line in `hint`), `bad_expect`, `bad_perf`, `nothing_to_apply`; R1: `bad_level`, `bad_budget`, `bad_stop_at`, `bad_seconds`, `bad_free`, `bad_workers`, `bad_amount`, `perf_required`, `perf_fixed`, `phrase_fixed`, `unknown_phrase`; R3 `enth create`: `bad_candidates`, `bad_score_seconds`, `bad_out`, `dur_fixed` (and the R1 `bad_budget`, `bad_stop_at`, `bad_seconds`, `bad_workers`, `bad_perf`); `enth audition`: `bad_start`, `bad_dur`, `bad_rate`, `bad_gain`, `bad_band`, `bad_labels`, `bad_gap`, `no_output`, `too_many_sources` |
| 3 | Validation error (bad patch, unknown param, value out of range) | every `enth-patch` code (`unknown_param`, `unknown_module`, `out_of_range` with `try`, `min`, `max`, `bad_value`, `wrong_unit`, `bad_json`, `unknown_op`, …), `unknown_feature`, `unknown_kind`, `unknown_template`, `unknown_topic`, `unknown_schema`, `not_a_patch`; R1: every `enth-challenge` code a code or file can raise (`bad_check`, `bad_symbol`, `code_too_new`, `target_mismatch`, `silent_target` for a code whose target nobody can hear, …), `unknown_category`, `nothing_to_search`; R3 `enth create`: `unknown_format`, `bad_file`, `sample_rate`, `no_audio` (the file), `intake` (a silent file or one the analysis refuses), `not_a_bank` and the bank's other codes, `bad_bank` (two `--bank` files of one format; S2b); `enth audition`: `past_the_end` and the decoder's codes |
| 4 | Render or analysis failure | `render_failed`, `analysis_failed`, `unsupported_wav`, `write_failed`; R1: `start_failed`, `pool_failed`, `silent_target` and the solver's own codes; R3 `enth create`: `time_cap`, `no_candidate` |
| 5 | File not found | `file_not_found` |

Every error object has `error`, `message`, `exit`, `hint` and `did_you_mean` (possibly empty), and where it applies `path` (an address such as `filter1.cutof`, an op such as `ops[2]`, or a path into a file such as `generators[1].params.cutoff`), `file`, `known` (the valid names, when the list is short) and `errors` (every problem, when a file has several). On a terminal the error is plain text on stderr instead.

## Commands

| Command | Purpose |
| --- | --- |
| `enth guide [--topic expect\|ops\|descriptors\|duel\|listen]` | Print the agent workflow guide (one markdown page, at most about 6 KB) |
| `enth schema [patch\|ops\|perf\|describe\|check\|…]` | JSON Schemas for files and outputs (the list without a name) |
| `enth modules` / `enth params <kind\|voice\|master\|id> [--patch p]` | Catalogue: module kinds; params with units, ranges (shown prominently: agents in the Phase 0 probe were surprised by range limits), defaults, accepted spellings, one-line descriptions, perceptual effect, and `reads_as` where a knob and its descriptor differ (2026-10-20: `envelope.release_ms` reads about half the `release` knob). A module id (`filter1`) resolves to its kind |
| `enth new --template <name> --out p.patch.json` / `enth new --list` | Start from a template (`init`, `pluck_1osc`, `pad_2osc`, `bass_sub`); the file is written dense and stamped with the engine version |
| `enth random --seed 7 --difficulty 0.4 [--amounts filter=0.5,effects=0] [--musical 0.8] --out t.patch.json` | Generate a Recreate target with the same randomizer as the game ([design.md §9](design.md#9-randomizer-and-difficulty)) |
| `enth apply p.patch.json --ops '<json>' \| --set k=v[,…] [--out p2.patch.json] [--dry-run]` | Apply ops (`--set` is sugar for `set` ops; both may be given, ops first); in place without `--out`. Prints the applied changes in real units (a route change adds `means`: what its depth does to the destination, at that point in the op list), `ranges` and `combined` (where the touched routes take their destinations on the patch after every op), the resolved ops and the inverse ops (exact). `--ops` takes inline JSON, `@file.json` or `-` (stdin) |
| `enth get p.patch.json [addr…] [--plain]` / `enth diff a.patch.json b.patch.json [--describe]` | Read values (unit strings; numbers with `--plain`; `filter1`, `voice`, `master`, `routes`, `modules`, `meta` as well as addresses; no address gives a summary of what differs from the defaults); compare patches (the changes, and ops that turn `a` into `b`, verified by applying them) |
| `enth render p.patch.json [--note C3 --vel 100 --hold 1.5 --dur 3 \| --perf perf.json] [--out p.wav] [--bits f32\|16\|24] [--seed n] [--bpm 140]` | Deterministic render; `--bpm` (20 to 999, a beat is a quarter note) is the tempo a tempo-synced module follows (an `lfo`, `mseg`, `chorus`, `phaser` or `delay` with `sync` on), and changes nothing for a patch with no synced module; `describe`, `check` and `step` take the same flag since 2026-11-29 (lane INT-S2a), so a synced patch is judged at the tempo it is rendered at (default: the performance's `bpm`, else 140, lane PRF; a WAV ignores it; no output shape changed). Writes a stereo 32-bit float WAV with an `enth` chunk holding the performance (`--bits 16\|24` for integer PCM, same chunk); reports `peak_dbfs`, `true_peak_dbtp`, `clipped_pct` and `clipping` over both channels. A patch with the hidden `safety` stage (lane SAF, 2026-12-14: `--ops '{"add": "safety"}'`, then `safety1.ceiling`, default −1 dB) also gets a `safety` object: `ceiling_db`, `max_reduction_db` (the deepest gain reduction), `reduced_s` and `reduced_pct` (how long it acted) and `non_finite`; it is left out otherwise ([dsp/safety.md](dsp/safety.md)). A note on stderr says when the engine replaced NaN or infinity by silence |
| `enth describe <wav\|patch> [--perf perf.json] [--bpm 140]` | Perceptual descriptors (renders first if given a patch). A WAV needs its performance. Precedence: `--perf`, then the `enth` chunk that `render` wrote, then an inferred note-off (`perf.source` says which: `flag`, `default`, `wav`, `inferred`, `none`); otherwise decay, sustain and release come back null, and `missing` says why for every null descriptor |
| `enth check <wav\|patch> --expect '<list>' [--perf perf.json] [--no-fix] [--fix-budget 16] [--bpm 140]` | Pass/fail per expectation with its margin and noise, and one measured multi-parameter `fix` for all the failures |
| `enth compare <patch> --target <patch\|wav>` / `--code <code>` / `--challenge FILE` | Distance to a reference (patch or WAV) with the perceptual differences, or the Recreate score against a challenge (`enth.compare/2`) |
| `enth suggest p.patch.json --code <code> [--level 1..4]` | The game's hint button: which aspect is off, which module, which parameter and which way, a range; never the target's values at levels 1 to 3 (`enth.suggest/1`) |
| `enth match --target <wav\|patch\|code> [--start p] [--free <addrs>\|--level N] [--budget N] [--workers N] [--stop-at D] --out p2.patch.json` | Optimiser fine-tunes only the freed params; the same result for any worker count (`enth.match/1`) |
| `enth gesture <patch> --target <file[@start]\|patch> [--perf …] [--controls macro1,filter1.cutoff] [--at 0.5=open,1.9=air \| --auto N] [--pin C@T=V] [--tolerance 3] [--max-points N] [--max-loss D] [--out DIR]` | A target's moments as editable automation: the controls fitted at each moment and along a grid, each curve simplified to a few points, the performance with the moves merged (other controls' moves kept) or an MSEG proposal, the largest deviations, what the simplification loses and the `enth audition` command (`enth.gesture/1`; [Gestures from moments](#gestures-from-moments-enth-gesture)) |
| `enth step p.patch.json --ops '<json>' \| --set k=v[,…] [--expect …\|--target …] --out p2.patch.json [--wav p2.wav \| --no-wav]` | apply + render + describe + check/compare in one call (fewest round trips). It echoes only the features named in `--expect` plus a headline, unless `--full`; `--no-wav` saves the patch and reports the same readings without writing a WAV |
| `enth explain <addr\|module\|kind> [--patch p]` | Plain text and JSON from the catalogue for a parameter, a module or a kind; with `--patch`, what a just-noticeable step of the parameter does in that patch (`enth.explain/1`) |
| `enth challenge new\|show\|decode` | Make, regenerate and read Recreate challenges and their codes (`enth.challenge-new/2`, `enth.challenge-show/2`, `enth.challenge-decode/1`) |
| `enth lesson list\|show\|start\|check\|hint\|closest <pack> …` | A lesson pack's lessons and steps; what a step loads; one do step's check against a patch file; a step's hint; a round's nearest passing patch (`enth.lesson-list/1`, `-show/1`, `-start/1`, `-check/1`, `-hint/1`, `-closest/1`; [below](#lessons-on-the-command-line-enth-lesson)) |
| `enth create --target <wav\|flac\|ogg\|mp3> [--mode flash\|quality] [--candidates K] [--seconds S] [--budget N] [--stop-at D] [--score-seconds S] [--bank F [--bank F2]] [--model M] [--perf …] [--out P] [--record F]` | Patches that sound like a recording: the intake finds the sound in the file, a portfolio of starts is screened, K branches are refined by the robust distance; K candidates with their provenance and traces, every start as a patch, and what to do next (`enth.create/1`; [below](#creating-patches-from-a-sound-enth-create)) |
| `enth duel result <patch> --code <code> [--submits N] [--seconds S] [--hints N] [--salt HEX]` / `enth duel verify <text>… [--mine p] [--out p]` | Duels (R5a): a played patch's scorecard and answer code; a friend's pasted message checked on this computer ([below](#duels-on-the-command-line-enth-duel)) (`enth.duel-result/1`, `enth.duel-verify/1`) |
| `enth ear list` / `enth ear start --game G [--level N] [--seed S] [--count N] [--out DIR] [--rate HZ]` / `enth ear check … --answers 0,2,-` | Ear games (R4): the games this build has; a set's questions without their keys, the clips as WAVs; the answers judged, with the keys ([below](#ear-games-on-the-command-line-enth-ear); `enth.ear-list/1`, `enth.ear/1`, `enth.ear-check/1`) |
| `enth audition <SOURCE[@START]>… [--labels A,B] [--signals synth,mix,…] [--perf …\|--note --vel --hold] [--dur T] [--bpm 140] [--seed N] [--rate 24000] [--no-match] [--gain DB] [--band LO-HI] [--side] [--concat [--gap S]] [--out DIR] [--embed] [--workers N]` | Listening clips for a model that hears audio (or a person): patches rendered with one performance and sound files from a start, as labelled mono 16-bit WAVs of one length, level-matched with each clip's gain reported; written to `DIR` with `audition.json` and/or embedded as `data:audio/wav;base64,…`; each clip says what kind of sound it is and, for a patch, what makes it again (`enth.audition/2`; [below](#listening-clips-enth-audition)) |
| `enth perf from-midi <FILE.mid> [--start T] [--dur T] [--track N\|NAME] [--bend-range 2] [--mpe off\|lower\|upper\|lower=N,upper=M] [--held-notes drop\|start] [--out perf.json]` | A performance (`enth.perf/1`) from a Standard MIDI File: notes and velocities at exact times through the file's tempo map, pitch bend, the mod wheel (CC 1) and the tempo at the window's start; what it cannot carry is listed (`enth.perf-from-midi/1`, lane PRF; [below](#phrases-from-a-daw-enth-perf-from-midi)) |
| `enth rpp list\|export\|apply <PROJECT.rpp> ...` | The enth instances in a REAPER project (track, FX index, format, GUID, envelopes, fingerprint); one instance's patch out as a `.patch.json`; a candidate patch written back into a copy of the project, only if the fingerprint is still the project's (`enth.rpp-list/2`, `enth.rpp-export/2`, `enth.rpp-apply/2`, lane PRF; [below](#patches-in-a-reaper-project-enth-rpp)) |
| `enth rpp check <AUDITION> [--project P.rpp \| --exchange FX.exchange.json] [--performance RECEIPT.json]` | Whether an audition's clips still stand for the project, clip by clip: fresh, or stale because the patch, the performance (or what the project plays the instance) or the span changed (`enth.rpp-check/2`, lane EXC, ENV; [below](#are-the-clips-still-current-enth-rpp-check)) |
| `enth rpp audition <PROJECT.rpp> [CANDIDATE…] (--start S --end E\|--performance RECEIPT.json) (--reaper PATH\|--reaper-command 'T {project}') --out DIR [--fx N] [--sources synth,track,mix] [--pre S] [--tail S] [--labels A,B] [--wine] [--path-map POSIX=WINDOWS] [--reaper-config FILE.ini]` | A passage rendered by REAPER itself from copies of the project (never the project), with its patch and up to three candidates, as the synth, its track or the mix, handed to `enth audition` as aligned clips with REAPER's level beside each gain (`enth.rpp-audition/3`, lane CAP; [below](#a-passage-rendered-by-reaper-enth-rpp-audition)) |
| `enth spectrum <FILE[@START]> [--window 250ms] [--note C3\|--hz 130.8] [--tolerance 20ct] [--into spectrum1.a] [--partials [ID]] [--decay-at TIME]` | A harmonic snapshot of a short window of a sound: the levels of harmonics 1 to 24 of its pitch (detected or given), whether each tracks the pitch, the noise beside them, the peaks off their grid, a confidence with its reasons, and the list, op and `--set` text that put the levels into a `spectrum` module's A or B (or a `pad`'s); with `--partials`, also the strongest 16 peaks as a `partials` bank (ratios, levels, decays from a second window) and its three lists' ops (`enth.spectrum/1`, lane SNP; [below](#a-spectrum-from-a-sound-enth-spectrum)) |
| `enth journal add\|list\|find\|show\|forget [--journal FILE]` | An optional, local, append-only record of listening decisions (`enth-journal.jsonl`, JSON Lines): `add` the take chosen, those it was chosen over, the reason, tags, the passage and the fingerprints (`--from` an `enth audition` or `enth rpp audition` manifest, or by hand); `list` newest first by tag, patch fingerprint, project, file or a word of the reason; `find` what was decided before about a patch, a performance or an overlapping passage; `show` one entry and whether its files are still there; `forget` withdraws one by appending a line (`enth.journal-entry/1`, `-withdraw/1`, `-add/1`, `-list/1`, `-show/1`, `-forget/1`, lane JRN; [below](#a-record-of-listening-decisions-enth-journal)) |
| `enth phrase judge <patch> \| rank <patch>… \| refine <patch> --spec SPEC [--target F] [--offset S] [--perf P] [--reference R] [--full] [--workers N]` (judge: `[--listen DIR]`; refine: `[--free …] [--protect …] [--budget 200] [--seed N] [--stop-at D] [--max-seconds S] [--out P]`) | A patch judged over several windows of one played phrase against a target that may be a full mix, listening only where the instrument lives (a band, or narrow bands following the harmonics of the played pitch; mid or side), with reward and protect windows, the target's evidence, other-source warnings and guards against winning by gain, changed notes or drowning; several ranked with why each loses; one refined with the judge as the objective (`enth.phrase-judge/1`, `-rank/1`, `-refine/1`, lane PHR; [below](#judging-a-patch-in-a-phrase-enth-phrase)) |

| `enth duel result <patch> --code <code> [--submits N] [--seconds S] [--hints N] [--salt HEX]` / `enth duel verify <text>… [--mine p] [--out p]` / `enth duel start <code> [--out p]` / `enth duel open <text>… (--mine p \| --gave-up) [--out p] [--ops-out f]` | Duels (R5a): a played patch's scorecard and answer code; a friend's pasted message checked on this computer; a round's start patch from its code; a friend's answer opened after your own submit, with the ops that load it as one undo step ([below](#duels-on-the-command-line-enth-duel)) (`enth.duel-result/1`, `enth.duel-verify/1`, `enth.duel-start/1`, `enth.duel-open/1`) |
| `enth validate` / `enth migrate` | Check and upgrade patch files |
| `enth bench [--patch p] [--voices 8] [--seconds 10]` | Engine speed: ×realtime per core, ns per voice per frame (wall-clock, information only; the regression gate is instruction counts in `xtask`) |

**CLI v0 (P1a) is 13 commands:** `schema`, `modules`, `params`, `new`, `apply`, `get`, `diff`, `render`, `describe`, `check`, `step`, `guide` and `bench`, each with a defined output shape. R1 adds `challenge`, `compare`, `suggest`, `match` and `explain` (below); `random`, `validate` and `migrate` come later (`challenge new` already generates targets with the game's randomizer).

### CLI v0 as built (2026-10-19, P1a lane C)

`crates/enth-cli` is a thin binary over `enth_cli::run(args, stdin) -> Output { code, stdout, stderr }`; snapshot tests run in process.

| Schema id | Printed by |
| --- | --- |
| `enth.schema/1`, `enth.modules/1`, `enth.params/2`, `enth.guide/1` | `schema` (the list), `modules`, `params`, `guide` |
| `enth.new/1`, `enth.templates/1` | `new`, `new --list` |
| `enth.apply/3`, `enth.get/2`, `enth.diff/2` | `apply`, `get`, `diff` |
| `enth.render/1`, `enth.describe/2`, `enth.check/2`, `enth.step/3`, `enth.bench/1` | `render`, `describe`, `check`, `step`, `bench` |
| `enth.suggest/1`, `enth.match/1`, `enth.explain/1` | `suggest`, `match`, `explain` (R1, lane CL) |
| `enth.challenge-new/2`, `enth.challenge-show/2`, `enth.challenge-decode/1`, `enth.compare/2` | `challenge new\|show\|decode`, `compare` (R1: lane SKR's /1 shapes, versioned by lane CL) |
| `enth.error/1` | every error |
| `enth.patch/1`, `enth.ops/1`, `enth.perf/1`, `enth.wavmeta/1` | input documents: a patch file, the ops JSON, a performance, the WAV chunk |

`enth schema <name>` prints the JSON Schema itself (draft 2020-12, `$id` set to the schema id, the `schema` field pinned with `const`).

Version 2 (2026-10-20, P1b lane EV, the G1 eval findings in [p1a-g1.md](p1a-g1.md)): `params` adds `reads_as`; `apply`, `diff` and `step` add `means` to route changes; `describe` adds `tonal` and `modulation.filter_sweep` and reads its envelope with a tremolo fitted out; `check` and `step` call a true/false item `thin` only when the re-renders disagree.

`apply/3`, `step/3` and `get/2` (2026-12-14, lane CLQ): route ranges on the patch after every op ("Route ranges" under [Files](#files)). `diff/2` is unchanged.

- **Performance.** Patch files (schema 1) carry no performance. Without flags every command plays the default: C3, velocity 100, held 1.5 s, in a 3 s clip (`perf.source: "default"`). `--perf` takes inline JSON (`enth.perf/1`; `schema` may be left out, so an eval goal's `perf` table works as is), a file, `-` (stdin) or the short form `note=A3,vel=100,hold=1.5s,dur=2.5s`; `--note`, `--vel`, `--hold`, `--dur` change one field of a single-note performance (`--hold` alone sets the clip to hold + 1.5 s). The judge passes the goal's performance, so agents must pass it on every `step` too. `perf.source` is `flag`, `default`, `wav`, `inferred` or `none` (there is no `patch` source while patches store no performance).
- **Pitch curves (lane PB, additive within `enth.perf/1`).** A note takes `cents` (a fixed offset; `38.71` is 1200/31 cents; the short form takes `cents=38.7`) and `pitch`, its own curve: `[{"time_s":0.3,"cents":0},{"time_s":0.6,"cents":38.71}]`, times from the start of the clip, linear between points (two points at one time make a step), held before the first and after the last; it applies from the note-on through the release and moves no other note. The performance takes `bend`, a curve of the same shape that moves every note (MIDI pitch bend on channel 0), and `bend_range` (semitones, default 2, up to 96; `bend` must stay within it, else `bad_perf` names the fix); a note's total offset is `cents + pitch + bend`, up to ±9,600 cents. Every curve is played one value per 32-frame segment (0.67 ms) and the engine joins the values by straight lines, so the pitch follows the curve one segment behind (a sine bent by ±400 cents at 1,333 cents/s is −75 dB off the ideal chirp; `enth-cli/tests/pitch.rs`); the bend is rounded to the 14-bit MIDI grid of `bend_range` first, so the plugin given the same MIDI bend with the same range plays the same bits ([plugin.md](plugin.md#pitch-bend-and-note-tuning-lane-pb)). The fields are left out when empty, so older files read and print as before, and the WAV's `enth` chunk carries them, so `describe`, `check`, `compare --target` and `match` on a rendered WAV replay the bent performance. `render`, `describe`, `check`, `step`, `diff --describe`, `compare`, `explain`, `match` and `audition` play it; `create` plays one steady note at the inferred key and says in `notes` that the pitch is not used. Outputs that echo the performance (`perf` in `describe`, `check`, …) show notes, times and velocities, not the pitch. [The backlog's request 1](agent-feedback-backlog.md) names what this is for: one held pitch under a second that moves by a 31-TET step, legato curves.
- **Pressure and timbre (lane MPE, additive within `enth.perf/1`).** The performance takes `pressure` (0 to 1, MIDI channel pressure) and `timbre` (−1 to 1, 0 at rest: MIDI CC 74, 64 = 0), curves of `{"time_s","value"}` points shaped like `bend` (linear between points, two at one time make a step, held before the first and after the last) that reach every note; each note takes its own `pressure` and `timbre` (CLAP's pressure and brightness note expressions, polyphonic key pressure, an MPE member channel's values), added to the performance's and clamped. A patch hears them through the `pressure` and `timbre` modulation sources (`{"src":"pressure","dst":"osc1.level","depth":-50}`). Played one value per 32-frame segment like the pitch; the performance's values are rounded to the 7-bit MIDI grid (`k / 127`; CC 74 `(k − 64) / 64` below 64, `(k − 64) / 63` above), so the plugin given the same MIDI plays the same bits, and a note's own values are played as they are. Left out when empty: older files read, print and render as before. An MPE performance is written in this form (no zones): the zone master's values as the performance's, each member channel's as its note's own, frozen at the note-off; it renders the same bits as the plugin playing the MPE MIDI ([plugin.md](plugin.md#mpe-rpn-0-pressure-and-timbre-lane-mpe)).
- **Control moves, tempo and seed (lane PRF, additive within `enth.perf/1`).** A performance takes `controls`, timed moves of the eight macros and the mod wheel, what a DAW's macro automation and MIDI CC 1 play: `[{"control":"macro1","time_s":0.5,"value":0.2},{"control":"macro1","time_s":2,"value":0.9,"ramp":true},{"control":"modwheel","time_s":1,"value":0.5}]`. `control` is `macro1` … `macro8` or `modwheel`, `value` the position 0 to 1. A move jumps at its time (the engine smooths every move over 10 ms, as the plugin does with host automation); with `"ramp":true` the control glides in a straight line from its previous move, one step per 32-frame segment like a pitch curve. Each control's moves are in time order (controls may interleave), a ramp needs an earlier move of its control, and before its first move a control is where the patch leaves it (a macro at its patch value, the mod wheel at 0). The mod wheel is rounded to the 7-bit MIDI grid (`k / 127`, what CC 1 gives the plugin), so the plugin given the same CC 1 and macro automation plays the same bits: the golden case `mod-controls` holds such moves and `cli-equal` plays it through the plugin as host macro automation and CC 1 at four block sizes; `enth-cli/tests/perf_controls.rs` shows a performance file plays exactly that case's controls. The performance also takes `bpm` (20 to 999) and `seed`; `--bpm` and `--seed` win over them, and without either the tempo is 140 and the seed the fixed default. The WAV's `enth` chunk keeps the moves and records the tempo and seed the clip was played at whenever they are not the defaults (so a default render's file is byte for byte what it was, and a render at `--bpm 174` now says so in its chunk; `compare --target` on it replays that tempo). `render`, `describe`, `check`, `step`, `diff --describe`, `compare`, `explain`, `match` and `audition` play the moves; `create` plays one steady note and says in `notes` that the moves, `bpm` and `seed` are not used. All three fields are left out when empty, so older files read, render and print as before.
- **The WAV.** Stereo IEEE float (format 3, an 18-byte `fmt ` chunk and a `fact` chunk), then an `enth` chunk with `enth.wavmeta/1` JSON (`engine`, `sample_rate`, `seed`, `patch_hash`, `perf`), padded with spaces to an even length so no pad byte follows it (hound skips unknown chunks but not their pad byte), then `data`. `describe` and `check` on a WAV analyse the mean of its channels.
- **`check`.** The judged render uses the default seed (or `--seed`); the two nuisance re-renders use seeds derived from it, which move only the start phases of oscillators in `free` phase mode (the default). On a WAV the noise comes from re-analysing the signal delayed by 137 and 311 samples. Per item: `expect` (canonical), `got` (in `unit`), `pass`, `margin`, `margin_unit` (only when it differs from `unit`: `ct` for a pitch judged against a note), `margin_pct` (Hz and ms items), `noise`, `thin`, `note` (pitch and tonal-pitch items: `C3+9ct`), `why` (when `got` is null), and `lower_bound`, `estimated`, `unstable` when true. A true/false item has margin 0 and is `thin` only when a nuisance render disagrees with it (2026-10-20; before, every `clipping = false` was thin). `check` and `step` judge identically.
- **`fix` and `blocked`.** The search is lane H's `enth-solver::hint` ([dsp/hints.md](dsp/hints.md)); the CLI (`crates/enth-cli/src/fix.rs`) calls it only for a patch with failures, not with `--no-fix` and not with `--fix-budget 0`, with the goal's performance and a rayon evaluator that is the solver's own `measure` (so the hint's `before` is `check`'s reading, to the bit, for any number of workers). `fix.ops` are `{"set": "<addr>", "to": "<value with unit>"}` in the units the parameter shows (`1.199kHz`, `7.984%`): the values were rounded to four significant digits *before* the final render, so replaying them with `step --ops` reproduces `fix.after` exactly. `fix.renders` counts every evaluation of the search, the base included, against `--fix-budget` (default 16). `fix.note` says what still fails; `fix.after` holds booleans as booleans, like `got`. `blocked[]` carries `expect`, `why`, `reason` (`performance`, `at_bound`, `conflict`, `no_effect`, `absent` or `unmodelled`), `at_bound` (addresses) and `conflicts_with` (indices into `results`). For a blocked item whose structure is the limit (`no_effect`, `absent`, `at_bound`) the item also carries a `hint` with `"measured": false`: add a second oscillator for beating, an LFO routed to a level for tremolo, a filter for brightness, a noise source for noisiness, a filter with an LFO or envelope on its cutoff for a filter sweep, and for pitch the transposed oscillator to set back (`osc2.semi` to `0st`: the fix never moves `semi`), the noise to lower or `tonal_pitch` to judge instead (each with an `--ops` example that applies as written). Since 2026-10-20 `why` names the module behind the verdict (`enth-solver`'s `hint/culprit.rs`): on `bass_sub` at C2, "it reads C1, 12 st below the note: osc2 is transposed -12 st (osc2.semi) and sets the period". **A list can end with no `fix` and nothing `blocked`:** the search ran out of renders or steps before it could prove a verdict (a real conflict between two items at the default budget did); `fix.renders` of a later call, or a larger `--fix-budget`, continues.
- **Clipping first.** When an item about `clipping`, `clipped_pct`, `peak` or `true_peak` fails and lowering `master.level` makes every such item pass without failing a passing one (checked on the judged readings, since gain at the end of the chain moves only the level readings), the fix starts with exactly that: `master.level` lowered by the overshoot plus 1 dB (1.5 dB for `peak`/`true_peak` bounds), frozen while the search continues on the rest. When it is the whole fix it costs one render. Otherwise the solver searches the whole space as usual.
- **`step`.** Writes the patch (in place without `--out`) and a WAV beside it (`--wav` to choose), echoes a flat `describe` map of the features named in `--expect` plus a headline (`pitch.note`, `spectrum.centroid_hz`, `envelope.attack_ms`, `envelope.sustain_db`, `envelope.duration_ms`, `loudness.peak_dbfs`, `loudness.clipping`; everything with `--full`), the applied changes and the inverse ops. **`--no-wav`** (lane CLQ, 2026-12-14; the December 13 and 14 agent requests in [agent-feedback-backlog.md](agent-feedback-backlog.md)) writes the patch and skips the listening render and its WAV: `wav` is absent from the output (additive within `enth.step/2`, kept in `/3`; the default output and its WAV are unchanged), and every other field is the same as without the flag for the same patch, ops, performance, `--bpm`, `--seed` and `--expect`, because the readings, the check and the fix always came from their own renders (a test compares the two outputs field by field). `--no-wav` with `--wav` is a usage error (exit 2) that writes nothing. It saves one render of the call's two or more: in a release build (median of 31 calls, 2026-12-14, a loaded laptop) 2 to 5 ms of 70 to 95 ms on `pluck_1osc` with the default 3 s or a 2 s clip, and 129 ms of 590 ms (22 %) on `pad_2osc` with a 6 s clip and one `--expect` item.
- **Templates** live in `content/templates/*.patch.json` (sparse files, embedded in the binary), each with one piece of modulation so an agent meets routes and voice modes in a working patch (2026-10-19, P1a integration pass). `pluck_1osc`: a second envelope `env2` (1 ms attack, 220 ms decay, no sustain) routed to `filter1.cutoff` at 45 % (about +4 octaves) over a 1 kHz cutoff, so the note starts bright and closes. `pad_2osc`: a per-voice sine `lfo1` at 0.3 Hz routed to the cutoff at 10 % (about an octave either way) over 1 kHz, on top of the two detuned saws. `bass_sub`: `voice.mode = mono` with a 40 ms glide in `legato` glide mode (notes played while another is held slide; a single note is unaffected). `init` is unchanged. 2026-10-20: `pad_2osc` and `bass_sub` have `master.level` −6 dB (`pad_2osc` peaked at +1.9 dBFS at C3, `bass_sub` near 0 dBFS with 2.8 dB of phase noise); both now peak at −3.8 dBFS or lower.
- **The guide** is `enth guide` (6.0 KB of markdown in `enth.guide/1`'s `text`, raw markdown on a terminal) with topic pages `expect`, `ops`, `descriptors` (generated from `enth-analysis`'s vocabulary) and `duel` (lane EV4D, 2026-11-30: the duel flow). 2026-10-20: it states how envelope knobs read (release about 0.5 × the knob), what a route's `means` is, `tonal_pitch` and the filter-sweep features.

## Files

**Patch** (`*.patch.json`, abridged). Values are plain numbers in each parameter's unit (`enth params svf` shows `cutoff` is Hz, `resonance` is %); enums are names; route depth is a percentage of the destination's range. Reading accepts sparse parameters (defaults fill in) and any key order; writing is always dense, in spec order. The sections are `generators` and `voice_fx` (per voice), `fx` (global) and `modulators`; `voice` and `master` are built-in, so `voice.glide` and `master.level` are ordinary addresses:

```json
{
  "schema": 1,
  "engine": "0.2.0",
  "meta": { "name": "Soft pluck", "tags": ["pluck"] },
  "voice": { "mode": "poly", "polyphony": 8, "glide": 0, "amp_env": "env1" },
  "master": { "level": 0 },
  "generators": [
    { "id": "osc1", "kind": "osc", "params": { "wave": "saw", "level": 100, "fine": 0 } }
  ],
  "modulators": [
    { "id": "env1", "kind": "adsr", "params": { "attack": 2, "decay": 300, "sustain": 0, "release": 200 } }
  ],
  "voice_fx": [ { "id": "filter1", "kind": "svf", "params": { "mode": "lp", "cutoff": 900, "resonance": 20 } } ],
  "fx": [],
  "routes": [ { "src": "env1", "dst": "filter1.cutoff", "depth": 40 } ]
}
```

**Ops**. One format, with values as plain numbers or unit strings. Every op has an inverse that is also expressible, so undo logs and future duel messages are serialisable:

```json
[
  {"set": "env1.attack", "to": "600ms"},
  {"set": "voice.mode", "to": "legato"},
  {"set": "master.level", "to": "-6dB"},
  {"add": "lfo", "id": "lfo1", "at": "modulators[1]", "params": {"rate": "0.2Hz"}},
  {"remove": "comp1"},
  {"move": "filter2", "to": "voice_fx[0]"},
  {"route": "lfo1 -> filter1.cutoff", "depth": "30%"},
  {"route": "env2 -> filter1.cutoff", "depth": "+1oct", "index": 2},
  {"unroute": "lfo1 -> filter1.cutoff"},
  {"enable": "reverb1", "to": false},
  {"macro": 1, "to": 0.5},
  {"slot": 7, "to": "filter1.cutoff"},
  {"amp_env": "env1"}
]
```

- `add` without `id` takes the lowest free `<prefix><n>` (`osc1`, `filter2`, `reverb1`, `comp1`; the prefix belongs to the kind: an `svf` is a `filter`, an `adsr` an `env`). `at` is `section[index]` and defaults to the end of the kind's section.
- `set` reaches `voice.*` and `master.*` too. `route` takes `index` to place the route in the summation order (undo uses it) and a depth in percent or musical units (`+1oct`, `+12st`), converted to a percentage at the parameter's current value. The change that `apply` and `step` print says what the stored percentage does (`means`, 2026-10-20, eval finding 2): `"osc1.semi swings -12st..+12st around 0st (-12 st / +12 st) as lfo1 swings -1 to 1 (bipolar); 12.5% of osc1.semi's -48st..+48st linear range"`. An LFO is bipolar unless its `polarity` is `unipolar`; envelopes, velocity, the mod wheel and macros run 0 to 1. An audio route (S2a: a generator into `wt`'s `pm` or `am`, lane SKS) has its own `means`, since its depth is a share of the source's output, not a place in the input's range: `"osc1 phase-modulates wt1: the phase moves by up to +-1.8 rad as osc1 swings -1 to 1 (pm_index 3 x pm 100% x 60% of osc1's output); …"`, `"… amplitude-modulates …: its gain swings 0.75..1.25 around 1 …"`, `"… ring-modulates …"` (am at 0 %). `enth params <kind>` marks an audio input with `"audio": true` (absent otherwise), `enth explain` says so, lists the audio routes of the patch that touch the module or input it explains, and `explain wt1.pm` no longer says routes cannot reach it.
- **Route ranges** (2026-12-14, lane CLQ; request 3 of the [December 14 review](agent-feedback-backlog.md)). `means` describes the patch at that point in the op list, so a route op followed by a `set` of its destination used to describe a base that was gone (env2 on a formant's F1 and F2 read "750Hz -> 1kHz, clamped" after the bases moved to 300 Hz and 2.2 kHz; the ops the other way round read "300Hz -> 819.6Hz"). Now `apply` and `step` add `ranges`: the routes the edit touched (a route, depth or unroute op on their destination, a `set` of their destination or of their source's `polarity`, an `enable` of either module), computed **on the patch after every op**, so the order of the ops no longer changes them. A route's `means` that the final patch no longer bears out starts with `at this point in the op list:`; it stays because it says what the op did (a musical depth like `+1.45oct` becomes a percentage at the value the parameter had then). `get` (no addresses, or `routes`) gives every route the same fields. Per route: `swing` (the source as the engine runs it: `0..1`, `-1..1` for a bipolar LFO or MSEG, `-0.5..0.5583` for `key` over notes 0 to 127 unbent; `key` follows the sounding pitch, so a pitch bend takes it further and the figures leave that out), `from` and `to` (the destination with this route alone, the other routes' sources at 0, at the two ends of the swing, in its units), `clamped` (the range stops the route short), and `note` for a bypassed source (it adds nothing: `from` = `to` = the base), a bypassed destination module or an audio route. `combined` lists each destination more than one route moves: `base`, `routes` in summation order, and `low`/`high` with every source at either end at once (one source in two routes at the same end in both), which is not the single-route figures added up: the engine sums the routes in its normalised domain (`to_norm(base) + Σ depth/100 × source`, in `f32`, route order) and clamps once, so octaves of a Log parameter and units of a linear one simply add until the clamp. The figures are the engine's own: a test plays the patch and reads the destination's value per segment (an envelope at sustain 100 %, a square LFO at both ends, velocity past the limit, `key` at notes 0 and 127, an envelope and an LFO together) and finds the reported values to the bit. Fixed with it: a bipolar MSEG's `means` said 0 to 1.
- Macros and slots are 1-based in text and 0-based in the engine; a macro's value is its knob position, 0–1.
- **A spectrum as one list** (2026-12-14, lane SPC; the hidden `spectrum` oscillator, [spectrum.md](dsp/spectrum.md)). `spectrum1.a` and `spectrum1.b` stand for a `spectrum` module's 24 harmonic levels `a1` … `a24` and `b1` … `b24`: `{"set": "spectrum1.a", "to": "0 -6 -9.5 off -14"}` or `"to": [0, -6, "off", -12]`, dB, harmonic 1 first, `off` (or `-inf`) for −60 dB; the harmonics after the list are off. In `--set` the entries are separated by spaces (commas split the pairs there): `--set 'spectrum1.a=0 -6 0,spectrum1.morph=50%'`. A list becomes 24 plain `set` ops; more than 24 entries or none is `bad_op`, a bad entry is the level's own error with its path (`to[2]`). `enth get p spectrum1.a` prints the list back (trailing offs left out; `off` when all are off), and `enth explain spectrum1 --patch p` says what the two spectra are in words. The kind is hidden: not in `enth modules` or the suggestions, but `add`, `set`, `route`, `get`, `render`, `audition`, `describe` and `explain` take it by key and address.
- **A partial bank as three lists** (2026-12-15, lane SNP; the hidden `partials` module, [partials.md](dsp/partials.md); lane RES's hidden `modal` resonator takes the same three lists, `modal1.ratios` and so on, [modal.md](dsp/modal.md)). `partials1.ratios`, `partials1.levels` and `partials1.decays` stand for a `partials` module's 16 ratios `r1` … `r16` (0.25 to 32), levels `l1` … `l16` (dB, `off` or `-inf` for −60) and decays `d1` … `d16` (the time to fall 60 dB: `800ms`, `3.5s`, a number in ms; `hold` or `inf` for none), partial 1 first: `{"set": "partials1.ratios", "to": "1 2.32 4.25 6.63 9.38"}`, `"to": [0, -4, "off", -14]`, `--set 'partials1.decays=6s 3.5s 2s'`. The partials after a list take their rest value (ratio `k` for partial `k`, level off, decay hold). A list becomes 16 plain `set` ops; more than 16 entries or none is `bad_op`, a bad entry is the parameter's own error with its path (`to[2]`). `enth get p partials1.ratios` prints a list back (trailing rest values left out). Hidden like `spectrum`, and taken by key and address the same way.
- **A pad's profiles as lists** (2026-12-15, lane PAD; the hidden `pad` module, [pad.md](dsp/pad.md)). `pad1.a` and `pad1.b` work exactly like `spectrum1.a` and `.b` (a `pad`'s levels `a1` … `a24`, `b1` … `b24` and its macros sit at `spectrum`'s indices): `{"set": "pad1.a", "to": "0 -6 off -12"}`, `enth get p.json pad1.a`, and `enth spectrum FILE@START --into pad1.a` (its hint adds a `pad`, not a `spectrum`, when the id reads as one).
- **`--set` sugar.** `enth apply p --set filter1.cutoff=1.2kHz,env1.attack=40ms` becomes `set` ops. The agents in the Phase 0 trial wrote 3 to 10 `--set` pairs per step and none used ops JSON, so `--set` stays.
- An unknown verb is a `unknown_op` error that lists the verbs.

## Descriptors (`enth describe`)

Stable feature names with units. These names are also what expectations, hints and `compare` use. Descriptor names carry their unit (`envelope.attack_ms`) because they are measurements of audio; parameter keys don't (`env1.attack`), because a parameter's unit comes from its schema.

Envelope descriptors are measured on a beat-corrected envelope: the beat rate is measured first, and the periodic part of the log envelope at that rate is fitted and divided out ([design.md §6](design.md#6-challenge-and-scoring)). Smoothing over a beat period (a crest or boxcar envelope) was tried and rejected: it reaches only 23 % invariance against 64 % for the fit, and it moves attack edges. In the Phase 0 probe ([spikes/agent-probe.md](spikes/agent-probe.md)), a raw envelope on a detuned patch put the "peak" on the first beat, so `attack_ms` read about 1/(4 × beat rate) whatever the attack was, beat nulls looked like decay, and `sustain_db` moved by several dB with where the hold time fell in the beat cycle. All three agents in the trial ran into it.

| Feature | Unit / type | Meaning |
| --- | --- | --- |
| `pitch.f0_hz`, `pitch.note`, `pitch.cents_dev` | Hz, note, cents | Fundamental and tuning: the waveform's period, 25 Hz–2 kHz (a sub oscillator an octave down reads the octave below) |
| `tonal.f0_hz`, `tonal.note`, `tonal.cents_dev` | Hz, note, cents | Pitch of the tonal part from the steady spectral peaks: found under noise where `pitch` is not (2026-10-20). Expectations: `tonal_pitch ~ A3` |
| `pitch.stability` | 0–1 | 1 = steady pitch |
| `envelope.attack_ms`, `decay_ms`, `sustain_db`, `release_ms`, `duration_ms` | ms, dB | Estimated amplitude envelope on the beat-corrected curve (a tremolo is fitted out too when there is no beat). `decay_ms` is the time until the level settles within a dB threshold of the sustain (not the ADSR parameter, and not the spike's "90 % of the way"). `release_ms` is extrapolated when the clip ends first |
| `envelope.beat_corrected`, `ripple_db`, `release_extrapolated` | bool, dB, bool | Honesty fields. `beat_corrected` is false when a beat was found but is too slow to remove (less than one period in the held part), so the sustain may be off by a few dB |
| `envelope.shape` | word | `pluck`, `stab`, `pad`, `swell`, `drone`, `percussive` |
| `spectrum.centroid_hz` | Hz | Brightness |
| `spectrum.centroid_track_hz` | [start, mid, end] Hz | Brightness over time (reveals filter envelopes) |
| `spectrum.rolloff85_hz`, `flatness`, `tilt_db_oct` | Hz, 0–1, dB/oct | Spectral shape |
| `spectrum.harmonics_db`, `odd_even_ratio` | dB list, ratio | Harmonic recipe (square-ish vs saw-ish) |
| `noise_ratio` | 0–1 | Noise vs tone |
| `modulation.pitch_lfo`, `modulation.amp_lfo` | `{hz, depth}` or null | Detected vibrato / tremolo (depth in cents / dB) |
| `modulation.filter_sweep` | `{kind, dir, ms, hz, depth_oct}` or null | Built 2026-10-20, from the spectral centroid over time. `kind`: `env` (one-shot, `dir` up/down, `ms` onset to 90 % of the change) or `lfo` (cyclic, `hz` rate); `depth_oct` the swing or change in octaves; unused fields are null. A tremolo does not move it. Expectations: `filter_lfo` (`.hz`), `filter_sweep` (`.depth_oct`), `sweep_ms` (`.ms`) |
| `detune.beating_hz`, `detune.depth_db`, `detune.voices_est` | Hz, dB, count | Chorus/unison thickness. `beating_hz` comes from a multi-harmonic estimator (0.15–25 Hz) that tells detune from a tremolo LFO; it is null below that band |
| `stereo.width`, `stereo.corr` | 0–1, −1–1 | Stereo image |
| `loudness.lufs_i`, `peak_dbfs`, `true_peak_dbtp`, `clipped_pct`, `clipping` | LUFS, dBFS, dBTP, %, bool | Level, measured on the engine's float render, so `peak_dbfs` can be above 0. `clipped_pct` is the share of samples at or beyond full scale; `clipping` is true when it is above 0. Clipping bends brightness (a centroid read 24 % high in one case, 116 % in another), so it is reported and fixed first: the patch's `master.level` (dB) undoes it without retuning every module (agents in the probe had no way back from clipping) |
| `perf.source` | word | Where the performance came from: `flag`, `default` (the CLI's default performance; patches store none), `wav` (the `enth` chunk), `inferred` or `none` |
| `words` | list | Controlled vocabulary: `bright`, `dark`, `plucky`, `wide`, `detuned`, `noisy`, `hollow`… |

Example output (~300 tokens):

```json
{"schema":"enth.describe/2","file":"p1.wav","dur_s":3.0,
 "pitch":{"f0_hz":130.8,"note":"C3","cents_dev":-2,"stability":0.98},
 "tonal":{"f0_hz":130.9,"note":"C3","cents_dev":-1},
 "perf":{"source":"default","dur_s":3,"notes":[{"note":"C3","vel":100,"on_s":0,"off_s":1.5}]},
 "envelope":{"attack_ms":4,"decay_ms":310,"sustain_db":-9.5,"release_ms":420,"shape":"pluck","beat_corrected":true},
 "spectrum":{"centroid_hz":1840,"centroid_track_hz":[3100,1500,900],"rolloff85_hz":5200,"flatness":0.07,
             "tilt_db_oct":-5.1,"harmonics_db":[0,-6.1,-9.4,-12.2,-14.0,-16.3],"odd_even_ratio":1.0},
 "noise_ratio":0.04,"modulation":{"amp_lfo":null,"filter_sweep":{"kind":"env","dir":"down","ms":400,"hz":null,"depth_oct":1.4}},
 "detune":{"beating_hz":1.8,"voices_est":3},"stereo":{"width":0.18,"corr":0.91},
 "loudness":{"lufs_i":-14.2,"peak_dbfs":-1.1,"true_peak_dbtp":-0.9,"clipped_pct":0,"clipping":false},
 "words":["bright","plucky","slightly detuned","narrow"]}
```

## Expectations (`enth check`)

A comma-separated list of `<feature> <op> <value>`. Operators: `<`, `<=`, `>`, `>=`, `~` (within tolerance, e.g. `pitch.note ~ C3`), `in [a,b]`, `!= null`, `== null`.

```bash
enth check p1.wav --expect 'envelope.attack_ms > 200, spectrum.centroid_hz < 1500, stereo.width > 0.5, modulation.filter_sweep != null'
```

```json
{"schema":"enth.check/2","pass":false,"passed":2,"failed":2,"thin":0,
 "results":[
  {"expect":"envelope.attack_ms > 200","got":540,"unit":"ms","pass":true,"margin":340,"noise":3},
  {"expect":"spectrum.centroid_hz < 1500","got":2310,"unit":"Hz","pass":false,"margin":-810,"noise":6},
  {"expect":"stereo.width > 0.5","got":0.18,"pass":false,"margin":-0.32,"noise":0.01,
   "hint":{"text":"No unison or stereo effect in the patch. Add osc unison with spread, or a chorus in fx.","measured":false}},
  {"expect":"modulation.filter_sweep != null","got":{"kind":"lfo","dir":null,"ms":null,"hz":0.2},"pass":true}],
 "fix":{"measured":true,"pass_all":false,"renders":14,
        "ops":[{"set":"filter1.cutoff","to":"1.2kHz"}],
        "after":{"spectrum.centroid_hz":1420,"envelope.attack_ms":540},
        "single_param_enough":true,
        "note":"apply these ops together; stereo.width still fails, see blocked"},
 "blocked":[{"expect":"stereo.width > 0.5","why":"no module in the patch can widen the stereo image","at_bound":[]}]}
```

The numbers are illustrative. A `fix` is one move for the whole list, rendered and measured: `after` holds real values from a render, not predictions. Structural suggestions (`"measured": false`, for example "add a second oscillator with detune") stay on the result, because no parameter of the current structure can create the missing descriptor. `check` still exits 1 when it offers a fix.

- **Margins and noise.** Every result carries `margin`: how far the measured value is inside (positive) or outside (negative) the threshold, in the feature's unit (`margin_pct` as well for Hz and ms features), and `noise`: the largest change of the reading over two nuisance re-renders (a common phase shift of the oscillators, plus a different inter-oscillator phase when they are detuned). A result is `thin: true` when |margin| ≤ 2 × noise. A pass at 3,211 Hz against `> 3 kHz` is thin, and agents need to see that: in the trial re-judged with the corrected descriptors, a 9 ms attack against `> 8 ms` had a noise of 1–2 ms. Two renders plus a describe cost about 50 ms on the toy synth.
- **One hint solves all failing items at once.** A one-parameter hint can break an item that already passes (in the probe, "lower detune" for decay pushed the beating out of its window). So `check` takes a least-squares step on the finite-difference Jacobian it measures, across every failing item, constrained to keep passing items passing, and returns it as one multi-parameter `fix` ([design.md §7](design.md#7-how-far-were-your-knobs-when-many-answers-are-right)). `pass_all` says whether it satisfies the whole list, and `single_param_enough` whether one parameter would have done. The probes use the goal's performance whenever the list has an envelope or beating item. `--fix-budget` caps the renders (default 16); `--no-fix` turns it off for scripts.
- **`blocked` says what cannot be done.** When no move of the free parameters satisfies an item, the result names the item and the parameters sitting at their bounds, and says when the performance or the structure is the limit (a held note lasts at least `perf.hold`; there is no noise source). It never offers a hint that trades one failure for another.
- **`check` on a WAV** gives margins and noise (the noise comes from re-analysing shifted windows, not re-rendering) but no `fix`: there is no patch to move.

## The Recreate game on the command line (`challenge`, `compare`, `suggest`, `match`, `explain`)

R1 (lanes SKR and CL, 2026-10-20). Every command here calls the functions the game's worker and the golden challenges call (`enth_challenge::{prepare_round, score_round}`, lane SN's coach, lane MT's search), so the CLI judges exactly what the plugin judges. All of it is deterministic: the same inputs give the same bytes, and `--workers` changes the speed only. The examples below are real output (engine 0.2.0, the `init` template, debug build) with the long fields shortened.

A challenge is named by `--code <code>` (what the game shows; case, hyphens and spaces are ignored) or `--challenge FILE` (an `enth.challenge/1` document). Anything about a challenge's *target* stays hidden unless the command's job is to show it (`challenge show --reveal`, `compare --reveal`): an agent that is playing the round must not be able to read the answer from the tools it uses to play.

| Command | Output | Does |
| --- | --- | --- |
| `enth challenge new [--level N \| --difficulty D] [--seed S] [--amount CAT=PCT,…] [--musical PCT] [--template N] [--generator N]` | `enth.challenge-new/2` | A challenge from a level's preset (1–5, default 1) or any difficulty 0–100, a seed (default a fresh 40-bit one, so the code stays short; from 2^40 the long code) and overrides: `--amount filter=80,effects=0` sets a category's share of randomized parameters (`oscillators`, `filter`, `envelopes`, `modulation`, `effects`, `structure`), `--musical` mixes the musical priors with uniform draws. A preset's settings give the short code; custom settings give the long one (`preset` is null). With `--code X` it re-derives the challenge a code names. Prints the code and its form, the settings, the phrase, the target's fingerprint and its 8-digit prefix, the engine and the `enth.challenge/1` JSON |
| `enth challenge show <code> [--reveal] [--out T.patch.json]` | `enth.challenge-show/2` | Decodes the code, regenerates the target, checks a long code's fingerprint prefix (`target_mismatch`) and engine (`engine_differs`, a warning on stderr), and shows the phrase, the scoring, the randomized parameters' addresses and the draw count; **no target value** unless `--reveal`, which adds every randomized value beside the start's and the target patch (`--out` writes it) |
| `enth challenge decode <code>` | `enth.challenge-decode/1` | Reads a code without rendering anything: its form, settings, the preset it equals (if any), the engine and the target prefix (a long code has them) |
| `enth compare <patch> --code X \| --challenge FILE \| --target REF.patch.json \| --target REF.wav` | `enth.compare/2` | How close the patch is to a target, three ways (below) |
| `enth suggest <patch> --code X [--level 1..4] [--workers N]` | `enth.suggest/1` | The game's hint button |
| `enth match --target <wav\|patch\|code> […]` | `enth.match/1` | The optimiser |
| `enth explain <addr\|module\|kind> [--patch p] [--perf …]` | `enth.explain/1` | What something does |

```sh
enth challenge new --level 2 --seed 7        # code 1080-1000-0000-7N, "preset":"Level 2", "form":"short"
enth challenge new --level 3 --seed 9 --amount filter=50,effects=0 --musical 60
                                             # code H000-G000-0000-0000-9CKR-0000-8075-4DC0-94S0-0Q, "preset":null
enth challenge decode 1080-1000-0000-7N
```

```json
{"schema":"enth.challenge-decode/1","code":"1080-1000-0000-7N","form":"short",
 "preset":{"id":2,"name":"Level 2"},
 "spec":{"amounts":[null,null,null,null,null,null],"difficulty":25,"generator":1,"musical":100,"seed":7,"template":0},
 "categories":["oscillators","filter","envelopes","modulation","effects","structure"],
 "engine":null,"engine_current":null,"target_prefix":null,
 "hint":"`enth challenge show 1080-1000-0000-7N` regenerates the target and summarises it; …"}
```

`amounts` is one entry per category, in the order of `categories`; `null` means "what the difficulty gives". A short code holds a preset and a seed below 2^40; a long code holds any settings, the engine and the first four bytes of the target's fingerprint.

### `enth compare`: three kinds of target

`compare` always reports `distance` (the metric `enth match` minimises, `logmel-l1/1`, so a `match` and a `compare` of the same target agree) and, for a patch or a WAV reference, `differences`: the descriptors that differ by more than the game tolerates in them, in words, sorted by size. The scores are the game's.

| Target | Scores | Exit 1 when |
| --- | --- | --- |
| `--code X` / `--challenge FILE` | `sound`, `structure`, `combined` %, `pass_mark`, `passed`, `margin`, `scorers` and the full `enth.score-report/1` as the game's results drawer shows it (each aspect's direction and closeness, **not** the target's readings: `--reveal` adds them) | the patch does not pass |
| `--target REF.patch.json [--phrase N\|name]` | the same scores, on a hand-made round: the reference stands for the target, heard through a phrase of the table (default: the held note; the generator's phrases 1–3 and the lesson phrases 4–7, `chord`, `long_hold`, `staccato`, `staccato_run`, lane SKL), the parameters it moved off their defaults stand for the randomized ones, the pass mark is the game's (90) | the patch does not pass |
| `--target REF.wav [--perf …]` | none (`sound`, `structure`, `combined`, `pass_mark`, `passed`, `margin` and `report` are null): the game's scores scale by re-rendering the target with nuisance changes, which needs a patch behind it. The notes that made the WAV come from `--perf` or its `enth` chunk (`perf_required` when neither says) | never (exit 0) |

```json
{"schema":"enth.compare/2","mode":"patch","patch":"mine.patch.json",
 "target":{"kind":"patch","source":"matched.patch.json","code":null,"fingerprint":null,
           "phrase":{"id":1,"name":"held"},"perf":null},
 "distance":1.835,"metric":"logmel-l1/1",
 "sound":27.48,"structure":0,"combined":13.74,"pass_mark":90,"passed":false,"margin":-62.52,
 "scorers":["sound/1","structure/1","combined/1"],"report":{"schema":"enth.score-report/1","…":"…"},
 "differences":[
  {"feature":"spectrum.centroid_hz","aspect":"brightness","direction":"higher","ours":3441,"target":296.7,
   "units":12.86,"severity":"high","perceptual":"ours is brighter than the target"},
  {"feature":"modulation.filter_sweep.depth_oct","aspect":"sweep","direction":"extra","ours":0.2045,"target":null,
   "units":null,"severity":"high","perceptual":"ours has a filter sweep that the target lacks"},
  {"feature":"envelope.decay_ms","aspect":"decay","direction":"lower","ours":25,"target":31,"units":1.128,
   "severity":"low","perceptual":"ours decays faster than the target"}],
 "hint":"not yet: `differences` says which way each descriptor is off; …"}
```

`units` is the size of the difference in units of the smallest difference the game tolerates in that descriptor (under 0.5 is not listed; 2 or more is `medium`, 4 or more `high`); `ours` and `target` are in the descriptor's unit. At most 8 differences are listed. `--phrase` and `--perf` are refused where they cannot apply (`phrase_fixed`, `perf_fixed`).

Version 2 of `enth.compare` (it was `/1` in lane SKR's first cut): `code` and `fingerprint` moved into `target` (which also says the `kind`: `code`, `patch` or `wav`); `sound`, `structure`, `combined`, `pass_mark`, `passed`, `margin` and `report` may be null (a WAV has no game score); new `mode`, `distance`, `metric`, `differences`. **Behaviour change:** `compare --code` no longer prints the target's component readings in `report` unless `--reveal` (the first cut printed `target` and `answer` values for each component, which let a player read the answer off the scoring tool). `enth.challenge-new` and `enth.challenge-show` went to `/2` for `preset`.

### `enth suggest`: the hint button

`enth suggest p.patch.json --code X --level N` runs lane SN's coach: the target's descriptors become an expectation list, the solver measures a move on your patch and the verified move becomes four graded hints. **Level 1** says which aspect is off and how, **2** the module, **3** the parameter and which way to turn it, **4** a range for it. Levels 1 to 3 print no number at all, and level 4 a range around the fix, never the target's own value: the output carries a field only from its level on (a test checks that no level leaks a higher level's field). A hint makes a round *assisted* in the game; here it is only information. It costs the target's sensitivity (one render per randomized parameter) and a few renders of your patch (`renders` says how many).

```json
{"schema":"enth.suggest/1","patch":"mine.patch.json","code":"1080-1000-0000-7N","level":3,"levels":4,
 "close":false,"measured":false,"aspect":"brightness","difference":"higher","module":"osc1","param":"osc1.wave",
 "text":"Your sound is brighter than the target: change Wave on the oscillator (osc1).","renders":8,
 "hint":"`--level 4` reveals more; each level costs one coach run, and the game counts a hint as assistance"}
```

At level 1 the object has `aspect`, `difference` and `text` only; level 2 adds `module`; level 3 adds `param` and, for a continuous parameter, `turn` (`raise` or `lower`); level 4 adds `range`, `[lo, hi]` in the parameter's real units. A categorical parameter (an oscillator's wave) is changed, not turned: it has no `turn` or `range`, and level 4's text names the setting. `measured` is true when the hint comes from a verified render (the coach's fix) rather than from comparing the patches or from general advice. `close: true` means nothing measured is off: submit it. `suggest` does not take `--target` yet (a patch or WAV reference); use `compare` for the differences against one.

### `enth match`: the optimiser

```sh
enth match --target 1080-1000-0000-7N --free filter1.cutoff,osc1.wave --budget 40 --out matched.patch.json
enth match --target t.wav --start p.patch.json --free filter1,env1.release --out p2.patch.json
enth match --target t.patch.json --level 2 --stop-at 0.005
enth match --target 1080-1000-0000-7N --free drawn --budget 600
```

`--target` is a WAV (its performance from `--perf` or the file's `enth` chunk), a patch (played with `--perf`, default C3 held 1.5 s) or a challenge code (played through its phrase from the challenge's start patch). `--start` is the patch to search from (default: the challenge's start for a code, the `init` template otherwise). The free set is what may move: addresses and module ids (`--free filter1,env1.release`), `observable` (every parameter that can be heard; the default), `drawn` (a code's randomized parameters) or `--level N` (the observable parameters of the Recreate categories up to level N: 1 oscillators and noise, 2 the filter, 3 envelopes, 4 LFOs, 5 effects and the voice). **Structure is never searched**: modules and routes stay as the start has them. The search is lane MT's: a heuristic start from the target's descriptors, then CMA-ES with restarts, inside `--budget` renders (default 1500, the probe included), stopping early at `--stop-at D`. `--seed` (default 1) explores differently; the same seed repeats the search exactly. **The output is identical for any `--workers`** (the batches go through one rayon pool and come back by index); only `--max-seconds` (a wall-clock cap, off by default) can make a result depend on the machine.

```json
{"schema":"enth.match/1","target":{"kind":"code","source":"1080-1000-0000-7N","fingerprint":"231b82a9…"},
 "start":"challenge start","free":{"how":"listed","count":2,"continuous":1,"categorical":1,
                                    "addrs":["filter1.cutoff","osc1.wave"]},
 "settings":{"budget":40,"seed":1},"stop":"budget","renders":40,"runs":1,
 "start_distance":1.049,"heuristic_distance":0.5138,"distance":0.05009,
 "start_score":{"sound":38.88,"structure":53,"combined":44.95,"pass_mark":90,"passed":false},
 "score":{"sound":98.62,"structure":85.41,"combined":92.94,"pass_mark":90,"passed":true},
 "changes":[{"op":"set","target":"filter1.cutoff","from":"2kHz","to":"9.057kHz"},
            {"op":"set","target":"osc1.wave","from":"saw","to":"triangle"}],
 "ops":[{"set":"filter1.cutoff","to":9056.711},{"set":"osc1.wave","to":"triangle"}],
 "trace":{"batches":10,"steps":[{"stage":"probe","renders":6,"best":0.05288},{"stage":"run 0","renders":10,"best":0.05223}]},
 "wrote":"matched.patch.json","hint":"it passes the challenge: the best patch is written to --out"}
```

`score` and `start_score` appear for a code target only (the game's score of the best patch and of the start). `ops` replays with `enth apply --ops`. `trace.steps` lists the points where the search improved (`--full` lists every batch). `stop` is `budget` (the renders ran out), `goal` (`--stop-at` was reached), `exhausted` (nothing left to try) or `time` (`--max-seconds`).

### `enth explain`: what something does

`enth explain filter1.cutoff`, `enth explain svf` or `enth explain voice` prints the catalogue's facts in plain text on a terminal and as JSON otherwise: what it does, its unit and range, the descriptor it moves and how the knob is scaled. A module id (`filter1`) needs `--patch` to say which kind it is. With `--patch`, it also measures: lane SN's sensitivity renders the patch once and once with each parameter moved one just-noticeable step, and reports which descriptors moved. A parameter's `reach` is how far the most affected descriptor moves, in units of the smallest difference the game tolerates in it; under 0.25 the parameter is `inert` in this patch: nothing here notices it.

```json
{"schema":"enth.explain/1","what":"param","subject":"filter1.cutoff","kind":"svf","name":"Cutoff",
 "summary":"The corner frequency: lower is darker for a low-pass; route an envelope here for plucks and sweeps.",
 "param":{"key":"cutoff","unit":"Hz","min":20,"max":20000,"default":2000,"scale":"log","tier":"basic",
          "accepts":["800","800Hz","1.2kHz","A4","C#3","Db2"],"automatable":true,"modulatable":true,
          "moves":{"feature":"spectrum.centroid_hz","meaning":"Average frequency of the sound's energy, …"}},
 "measured":{"patch":"pluck.patch.json","renders":2,"perf":{"…":"…"},
             "params":[{"param":"filter1.cutoff","from":"1kHz","to":"890.9Hz","reach":0.3557,"inert":false,
                        "effects":[{"feature":"spectrum.centroid_hz","change":"lower","from":1183,"to":1105}]}]},
 "text":"filter1.cutoff (Cutoff) is a parameter of the filter (svf). …","hint":"…"}
```

Asking for a module (`params`) or a kind lists its parameters; a module with `--patch` measures them all and ranks them by `reach`. The `text` field is the same prose a terminal prints.

### Errors and exits

All errors are `enth.error/1` with a stable `code` and a `hint`. Usage mistakes are exit 2 (`bad_level`, `bad_budget`, `bad_stop_at`, `bad_seconds`, `bad_free`, `bad_workers`, `bad_amount`, `perf_required`, `perf_fixed`, `phrase_fixed`, `unknown_phrase`), a code or file the build refuses is exit 3 (`bad_check`, `bad_symbol`, `code_too_new`, `target_mismatch`, `silent_target`, `out_of_range`, `unknown_category`, `unknown_kind`, `unknown_param`, `nothing_to_search`), a render or analysis failure exit 4, a missing file exit 5. `compare` exits 1 when a scored patch does not pass, like `check`; `suggest`, `match`, `explain` and `challenge` exit 0 when they ran.

## Lessons on the command line (`enth lesson`)

R2 (lane SKL, freeze point F2l: `show` and `check`; lane EV3 adds `list`, `start`, `hint` and `closest`). Stateless like `enth check`: a pack is read from a path, and the lesson logic is `enth-learn`'s, so the CLI judges what the plugin's Learn view judges ([learn.md](learn.md)). A pack is a folder in the authoring layout (`content/lessons/<pack>/` with `pack.toml`; the CLI turns each TOML file into its canonical JSON and seals the manifest, as `cargo xtask pack` will), a built folder (`pack.json`) or an `.enthpack` archive; every one goes through `enth-learn`'s verified reader, and a refused pack is exit 3 with the reader's code (`hash_mismatch`, `bad_field`, `pack_too_new`, …) and hint.

| Command | Output | Does |
| --- | --- | --- |
| `enth lesson show <pack> [--lesson ID] [--reveal]` | `enth.lesson-show/1` | The pack (id, version, title, the engine it was sealed on) and its lessons (one with `--lesson`): each lesson's key (`pack/lesson`), title, tier, objective and `teaches`, and each step's number (1-based), id, kind, text (markdown), hints, view (`start`, `highlight`, `hide`, `editable`, `locked`), a do step's check (as the lesson file holds it), the labels of a listen step's examples or a choose step's options, a recreate step's challenge. **No answers** (a choose step's answer, a witness patch) unless `--reveal` |
| `enth lesson check <pack> --lesson ID --step ID\|N <patch> [--from START]` | `enth.lesson-check/1` | One do step's check against a patch file: its patch predicates (each with `pass`; a `touched` predicate reads the editor's edit log, which a file has not, so it fails here and `note` says so, unless `--from` gives the patch the step started from (`enth lesson start --out`), when it reads how far the control moved from there: lane EV3, because a step with a `touched` predicate could not otherwise pass on the command line) and its sound checks (each item rendered through its phrase at the scored rate and seed and judged, with its margin). `pass` when every predicate and item passes; **exit 1** otherwise, like `check` |
| `enth lesson list <path>…` | `enth.lesson-list/1` | Every pack at the paths (a pack, or a folder of packs such as `content/lessons`) and its lessons, steps in short: per pack its id, version, title, engine, `covers` and tracks; per lesson its key, title, tier, objective and `teaches`; per step its number, id, kind and how many authored hints it has. A folder entry the reader refuses is listed under `refused` with the reader's code and hint, and does not stop the rest; no pack at all is exit 3 (`not_a_pack`) |
| `enth lesson start <pack> --lesson ID --step ID\|N [--out P] [--challenge-out F] [--examples-out DIR]` | `enth.lesson-start/1` | What the Learn view loads when the step opens, written to files, because a command line has no editor and no speakers. `--out`: the step's start patch (the pack patch its view names; a recreate step's is its challenge's own start). `--challenge-out`: a recreate step's round, the file `compare`, `suggest` and `match` take with `--challenge`. `--examples-out DIR`: a listen step's examples or a choose step's options, each as `N-label.patch.json` and `N-label.perf.json` (the step's phrase, transposed), which `enth describe PATCH --perf PERF` measures where the player would listen; the answer to a choose step is one of the labels. A step with no start of its own carries the patch over from the step before (`carried_start`, exit 2, naming that step) |
| `enth lesson hint <pack> --lesson ID --step ID\|N [--n N] [<patch>]` | `enth.lesson-hint/1` | One rung of the step's hint ladder; stateless, so `--n` names the rung (default 1) and a caller wanting the next hint asks for `n + 1`. `--n 1` to the step's authored hints are the lesson's own words (`source: authored`, no patch, no render). The rung after them is **measured on your patch file**: a do step's is the solver's move over the failing sound checks within the step's editable controls (`source: measured`: the Learn view's sentence, `measured.moves` with each control, direction and values, `measured.ops` for `enth apply --ops`, `measured.pass_all` whether the move passes every check, `measured.blocked` what no parameter can fix); a recreate step's are the round's coach, four levels (`source: coach`, the `enth suggest` object under `coach`, whose last level names the control and a range). A choose step has authored hints only. `renders` says what a measured hint cost. The player marks a step assisted at its first hint; here `next` says so and the caller keeps the count |
| `enth lesson closest <pack> --lesson ID --step ID\|N <patch> [--budget N] [--free ADDR,…] [--out P]` | `enth.lesson-closest/1` | A recreate step's "How close am I?": the nearest patch to yours that passes the round, searched in the step's editable controls (or the ones `--free` names) with at most `--budget` renders (default 300; yours is the first). `deltas` lists each control's move (`from`, `to`, `moved`); `passed`, `percent` and `start_percent` are the round's sound score before and after, `stop` why the search ended, `renders` and `first_pass_renders` what it cost; `--out` writes the answer patch. Exit 0 whenever the search ran, even if no patch within the budget passes (`passed: false`): `compare --challenge` on the answer is the pass check. The same answer for any `--workers` |

```sh
enth lesson show content/lessons/example --lesson cutoff
enth lesson check content/lessons/example --lesson cutoff --step try content/lessons/example/patches/dark.patch.json
```

```json
{"schema":"enth.lesson-check/1","lesson":"example/cutoff","step":"try","number":2,
 "patch":"content/lessons/example/patches/dark.patch.json","pass":true,"predicates":[],
 "sounds":[{"phrase":1,"item":"brightness<500Hz","pass":true,"margin":178.9}],
 "note":null,"next":"the step passes with this patch"}
```

Errors: `unknown_lesson` and `unknown_step` (exit 2, with `did_you_mean` and `known`), `not_checkable` (exit 2: a read, listen, choose or recreate step has no patch check; a recreate step is scored with `enth compare --challenge`), `not_a_pack` (exit 3: a folder with neither `pack.toml` nor `pack.json`), a render that fails exit 4, a missing file exit 5.

**A lesson, step by step** (lane EV3; what an agent does, and the agent lesson track measures, [agent-evals.md](agent-evals.md#the-lesson-track)):

```sh
enth lesson list content/lessons                       # which lessons there are
enth lesson show content/lessons/basics --lesson cutoff   # the steps, their texts, controls and checks (no answers)
enth lesson start content/lessons/basics --lesson cutoff --step try --out try.patch.json
enth apply try.patch.json --set filter1.cutoff=600Hz   # edit it
enth lesson check content/lessons/basics --lesson cutoff --step try try.patch.json   # exit 0 passes
enth lesson hint content/lessons/basics --lesson cutoff --step try --n 3 try.patch.json   # stuck: the measured move
enth lesson start content/lessons/basics --lesson cutoff --step round-1 --out r1.patch.json --challenge-out r1.challenge.json
enth compare r1.patch.json --challenge r1.challenge.json   # a round: exit 0 passes
enth lesson closest content/lessons/basics --lesson cutoff --step round-1 r1.patch.json --out r1.answer.patch.json
enth lesson start content/lessons/basics --lesson cutoff --step which-darker --examples-out ears   # an ear question
enth describe ears/1-a.patch.json --perf ears/1-a.perf.json   # measure each option, answer with a label
```

```json
{"schema":"enth.lesson-hint/1","lesson":"basics/cutoff","step":"try","number":5,"kind":"do","n":3,"authored":2,
 "source":"measured","text":"Try turning Cutoff (filter1.cutoff) down.","patch":"try.patch.json",
 "measured":{"highlight":["filter1.cutoff"],"pass_all":true,"blocked":[],
  "moves":[{"param":"filter1.cutoff","name":"Cutoff","direction":"down","from":"2kHz","to":"706.1Hz"}],
  "ops":[{"set":"filter1.cutoff","to":"706.1Hz"}]},
 "coach":null,"more":false,"renders":5,"next":"apply the move with `enth apply try.patch.json --ops '<ops>'`, then `enth lesson check` …"}
```

Choices the commands make, so nobody has to rediscover them:

- **Stateless, and honest about help.** The Learn view counts hints per step; a file-based command cannot, so `hint` and `closest` say that using them marks the step assisted in the player, and the caller keeps the count (the lesson track reads it from the call log). `--reveal` stays on `show` only: it prints a choose step's answer and a do step's witness, which is also why an exercise built on these commands refuses it.
- **`enth lesson check` does not enforce `locked` and `editable`.** The editor does not let the player touch them; a patch file has no editor. A caller that must hold a patch to a step's controls diffs it against the start (`enth diff start.patch.json patch.json`) and tests each change's `target` against the step's `locked` and `editable` selectors (`filter1.cutoff`, `osc1.*`), as the lesson track's judge does.
- **The measured hint is the player's.** A do step's hint is built by the same `Player` the plugin uses (its free set, its macro pins) and solved by `enth_solver::hint`; a recreate step's is `enth_solver::coach`, the game's hint button. So the CLI never says what the Learn view would not.
- **Errors carry a `hint`**, like every error: `bad_n` (`--n 0`), `not_hintable` (a read or listen step has no hints), `no_more_hints` (names the last rung and how many the step has), `patch_required` (a measured rung needs the patch file), `unknown_lesson`, `unknown_step` (with `did_you_mean` and `known`), `not_a_round` and `no_editable_set` and `bad_budget` (`closest`), `nothing_to_write`, `no_examples`, `no_round` and `carried_start` (`start`; exit 2), a pack the reader refuses exit 3.

## Creating patches from a sound (`enth create`)

R3 (lane SK3 built the command and its engine at freeze point F2s; lane CLC finished the flags, typed `enth.create/1`, pinned it with snapshots and wrote this section; lane PUIb added `--model`, R3b). `enth create --target kick.wav` is the plugin's "Create from sound" on the command line, the same code ([r3.md](r3.md), [plugin.md](plugin.md#create-lane-sk3-r3)): it decodes a recording; the **intake** finds the sound in it (where it starts and ends, its pitch and hold, and what the upload has lost: a cut-off, a noise floor, clipping); a **portfolio** of starts (the heuristic start, the templates, with `--bank` the nearest patches of a k-NN bank, and with `--model` a model's hypotheses) is screened; and K branches are refined by successive halving. Every render is scored by the **robust distance** (`logmel-pool85-robust/1`), which does not pay a candidate for reproducing the recording's noise, band limit or clipping. It is deterministic: the same file, flags and renders give the same bytes for any `--workers`; only the clock fields differ (`elapsed_s`, `rounds[].seconds`). A run the `--seconds` cap stopped repeats as the same job with its `renders` as the budget, on any machine.

| Flag | Default | Does |
| --- | --- | --- |
| `--target FILE` | required | The sound: WAV, AIFF (and AIFF-C), FLAC, Ogg Vorbis or MP3, read by the plugin's own decoder (so both shells get the same bits). 192 kHz and above are decimated exactly 2:1; M4A/AAC is not read yet. A short sound is never rejected for its length. Render and analysis run at the file's own rate, with no resampling |
| `--mode MODE` | `flash` | S2b lane CRE. `flash` is today's create (a 4,000-render cap, a result in under 5 minutes); `quality` is the same job continued to 128,000 renders, up to 15 minutes (`--seconds` 900 by default): its first renders are flash's, and a run the clock stops returns its best so far. `settings.mode` records `quality` (absent for flash) |
| `--candidates K` | 8 | The branches refined at once, 1 to 16. Fewer come back when the portfolio holds fewer starts (4 without a bank: the heuristic and three templates; a bank adds up to 16 neighbours), and `notes` says so |
| `--seconds S` | 60 (900 in quality) | The wall-clock cap, above 0 and at most 300 in flash (every result arrives in under 5 minutes) and 900 in quality, from decoding to the last candidate. Checked before every render; a batch it interrupts is dropped. A capped run depends on the machine's speed. If it passes before the first round ends there is no candidate to give: `time_cap`, exit 4, never an empty result |
| `--budget N` | 4000 (128000 in quality) | The most renders, at least 1. Only a cap: the schedule never depends on it, so a run is a prefix of any longer one. The last round keeps the whole batches that fit, so `renders` can be a few under `N` |
| `--stop-at D` | none | End the job as soon as a candidate's distance is at or below `D` (`stop` reads `goal`). `D` is in the objective's units (`settings.objective`): 0 is identical, and the patch that made a clean sound scores under 0.02. Not `compare`'s units |
| `--score-seconds S` | 3 | The scored window, 0.1 to 5: every candidate is rendered for, and compared over, the first `S` seconds of the clip (the intake keeps up to 5 s of a file). A shorter window is cheaper per render, a longer one hears more of the decay; a window longer than the clip scores the clip. 3 is the product's setting (`create::SCORE_S`; on the dev set 2 s ended farther on 13 of 30 targets and 5 s was level, [gr3.md](gr3.md)). When it cuts the clip, `notes` says so |
| `--bank FILE` | none | The k-NN bank, `enth-bank-v1.bin` from `cargo xtask bank`. Without one the job runs on the heuristic and the templates and says so in `notes`. A missing file is `file_not_found` and a file that is not a bank is `not_a_bank` (exit 3); neither is ignored. **Give it twice** for the S2a bank as well (`enth-bank-v2.bin`, `cargo xtask bank --format 2`; S2b lane CRE): each file is read by its format, the S2a bank's 16 neighbours (picked to cover several structures) join after the first bank's as `knn_s2a` starts, and `settings.bank_s2a` records it; a second file of one format is `bad_bank` (exit 3) |
| `--model FILE` | none | A proposal model, `enth-model-<id>.bin` (R3b; lane PUIb). Its hypotheses join the starts after the k-NN neighbours, in descending confidence (its input from the intake before any override, each hypothesis decoded under the performance played), and `settings.model` records it, with `settings.model_cap: true` (the model's share cap, lane EVM: the hypotheses hold at most half of the branches at screening and at every rung, so they cannot crowd out the other starts; [r3.md](r3.md#the-full-run-model-in-create-and-the-models-share-cap-lane-evm-2026-10-22)). The file is parsed before the clock starts; inference runs inside `--seconds`. A missing file is `file_not_found` (exit 5). **A file the model reader refuses is not an error** (the model contract, [r3.md](r3.md#refusals)): the job runs search alone, `settings.model` is absent and a note gives the code and the hint (`model_hash`: download it again; `model_mismatch`: use the model released with this build; `model_too_new`: update enth) |
| `--seed N` | 1 | The search's seed. The same seed, file and renders repeat a run exactly |
| `--workers N` | every core | Worker threads, 1 to 256. The output is the same for any number |
| `--perf PERF`, `--note NOTE`, `--vel V`, `--hold T` | the intake's | Override the performance the intake inferred ([below](#the-performance-the-intake-inferred)) |
| `--out PATCH` | none | Write the closest candidate's patch, named after the file (`kick.wav` gives a patch named `kick`). It must not be the `--target` file or `--record`'s (`bad_out`) |
| `--record FILE` | none | Write the whole `enth.create/1` record as well: the file is the printed object |
| `--listen DIR` | none | Lane AUD. After the job, write listening clips to `DIR` (made if missing; a file is `bad_out`), through `enth audition`'s core: the target's scored window (`target`), the objective's closest (`best`), the held-out pick when it is another patch (`pick`) and the next two by distance (`rank 2`, `rank 3`), each rendered again as the job rendered it (`played`, the file's rate, the job's seed), so every clip has the target's onset and window; mono 16-bit 24 kHz, level-matched, with `DIR/audition.json`. The record gains `listen`. These renders come after the clock stops: they are **not** in `renders` and **not** under `--seconds` |

`--dur` is refused (`dur_fixed`): the clip's length is the file's, and `--score-seconds` sets what is scored. The global `--format table` prints the K candidates as a table instead of the record.

### The performance the intake inferred

The intake reads one note from the recording: its key (the note nearest the measured pitch; C3 when unpitched), a fixed velocity (100), its onset on the engine's render grid and how long it is held (to the note-off it found, or to where the sound fell into the floor). Every candidate is rendered with that note, and `input.perf` holds it. When it is wrong (a chord reads as its lowest tone, a pitch an octave off, a hold that ended early) the intake says so in `intake.warnings`, and you override it:

| Form | Replaces |
| --- | --- |
| `--note A3`, `--vel 80`, `--hold 0.4s` | That one field of the inferred note; the others stay |
| `--perf note=A3,hold=0.4s` | Exactly the fields it names (`note`, `vel`, `hold`); the rest stay the intake's. This differs from the other commands, where the rest of the short form is the CLI's default (C3, 100, 1.5 s): here the rest is the recording's |
| `--perf perf.json`, `--perf '{"notes":[…],"dur_s":…}'`, `--perf -` | A whole performance (`enth schema perf`): the key, velocity and hold of its one note. Several notes: the first by note-on is played, and `notes` says so |

A flag given with `--perf` wins for its field. The onset and the clip stay the intake's, so a `--perf` note-on and `dur_s` are not used (`notes` says so); `--score-seconds` sets the window. The intake's own reading stays in `intake.perf`, and `notes` records `performance overridden: key A3, velocity 100, hold 0.400 s`. `played` in the output is the performance every candidate was rendered with, as an `enth.perf/1` object.

### Output: `enth.create/1`

Printed **exactly**, unlike the other commands (no 4-digit rounding, keys sorted): the patch values and seeds replay the run. `enth schema create` prints the JSON Schema (the intake report is left open there: it is FE's `IntakeReport`, version 1, described in [r3.md](r3.md)). The solver's `CreateRecord` (`enth_solver::create::record`) reads a printed object back and ignores the fields the CLI adds. An object that gains a field stays `/1`; a changed meaning is `/2`.

| Field | What |
| --- | --- |
| `schema` | `enth.create/1` |
| `input` | What the job was given: `audio_sha256` (the scored mono clip; a lossy decoder may differ in its last bits across CPUs, so a replay checks it), `features_sha256`, `sample_rate`, `frames`, `render_seed`, `perf` (`key`, `velocity` 0 to 1, `on_s`, `hold_s`, `duration_s`, `f0_hz`: what was **played**, overrides included), `bandwidth_hz`, `noise_floor_dbfs` (a confirmed floor only) |
| `intake` | FE's report whole: its settings and the codec hint, the performance it **inferred**, the `span` it kept, the `degradation` it found (bandwidth, floor, clipping, hum, SNR, tail) and its `warnings` |
| `settings` | What the job ran under: `k`, `budget`, `seed`, `stop_at`, `mode` (`quality`; absent for flash, S2b lane CRE), the schedule (`first_rung`, `eta`, `finalists`, `lambda`), `neighbours` and `min_spread`, `objective` (`logmel-pool85-robust-guard/1`: the robust distance plus the pitch guard, [r3.md](r3.md#the-pitch-guard-lane-cro); `logmel-pool85-robust/1` in records made before 2026-11-30), `embedding`, `bank` (`sha256`, `entries`, `generator`) or null, `bank_s2a` with a second bank (`sha256`, `entries`, `ds2`, `template`, `layout`, `neighbours`; absent otherwise), the `templates` proposed, and with `--model` **`model`**: its `id`, `sha256` (the file's as its header defines it, with the hash's own 32 bytes read as zeros, so not `sha256sum`'s), `input_sha256` and `outputs_sha256` (what the model was given and gave, so anyone can check inference gave the same bits), `hypotheses` (Kₘ), the `dropped` ones (`hypothesis`, `code`), and for a model on layout 2 (an S2b model) its `layout` (2) and `decode` (`scalar`), absent for layout 1. **Absent without a model**, so an output without `--model` is what it was before R3b |
| `starts` | **Every start as a patch file** (`enth schema patch`), with its `provenance`, its `screen_distance` and the `branch` it became (null when screening dropped it). `provenance.kind` is `heuristic`, `template` (with `name`), `knn` (`rank`, `bank_index`, the generator spec, `embedding_distance`), `knn_s2a` (S2b: `rank`, `bank_index`, the `ds2` `key` and `stratum`, the `structure` it holds such as `osc1+wt1+dist1 pm lfo`, `embedding_distance`; the table says "S2a k-NN 2") or `model` (`model`, its `hypothesis` from 0, its `confidence`; the table says "model 3" for hypothesis 2). A replay needs neither the bank nor the model file: every start is recorded as a patch |
| `candidates` | The K branches in branch order: the refined `patch`, its `distance` (smaller is closer), the `proposal_distance` its start had, `state` (`proposed`, `searching`, `done`, `pruned`), `rung`, `renders`, `runs`, and a `trace` of its best distance after each round it ran in |
| `rounds` | Each round: `renders` so far, `rung` (null for the screening round), `live` branches and `seconds` since the start |
| `renders`, `stop`, `best`, `notes` | Renders used; why it ended (`budget`, `cancelled` for the `--seconds` cap, `exhausted`, `goal`); the closest candidate's index in `candidates`; notices in the order they arose (what the decoder found, the window, an override, a missing bank, fewer candidates than K, the cap) |
| `decoded` | How the file was read: `WAV, 16-bit, 48000 Hz, mono` |
| `elapsed_s`, `cap_s`, `score_s` | The wall-clock seconds, the `--seconds` cap and the `--score-seconds` window |
| `played` | The performance every candidate was played with, as `enth.perf/1`: pass it as `--perf` to `enth render`, `enth describe`, `enth compare --target FILE` or `enth match` |
| `wrote` | The files written, `--out` then `--record`, then `--listen`'s `audition.json` |
| `hint` | What to do next: where the closest candidate is and how it was played |
| `archive` | S2b lane SEL, absent when the job reached no mark: every branch's incumbent at 250, 500, 1,000, 2,000 and 4,000 renders of the job (`mark`, `renders`, `branch`, `start`, `patch`, `distance`, `branch_renders`, `pruned`), each the state a run capped at that mark ends in. A branch's `patch` is written once and is `null` while it stays the same ([r3.md](r3.md#selection-the-archive-the-tie-band-and-the-two-modes-lane-sel)) |
| `pick` | S2b lane SEL: the held-out pick. The objective's best at each mark and at the end (`entries`: `branch`, `marks`, `last`, `distance`, the four held-out `scores` `mfcc-dtw/1`, `sot/1`, `rms-env/1`, `modspec/1`, `rank_sum`), each rendered once more through the whole clip and ranked by `rank-sum/1` over the `members`; `chosen`, `order`, and the two disagreement readings: `disagrees` (the pick is not the objective's best; `earlier` when it is an earlier checkpoint) and `steps_worse` of `steps` (marks where the objective improved and the held-out rank got worse). `renders` is what the pick cost, beside the budget |
| `returned` | S2b lane SEL, with `pick`: what `--out` wrote (`by`: `objective`, the default, or `held-out`; `branch`; `mark` for an earlier checkpoint; `distance`) |
| `listen` | Lane AUD, with `--listen DIR` only (additive within `/1`): the `enth.audition/2` object (`/1` before lane PRF; the object names its own version, so `enth.create` stays `/1`) that `DIR/audition.json` holds, exact like the rest of the record. Each candidate clip's `source.candidate` says its `role` (`best`, `pick`, `rank`), `rank` by distance, `branch` and `distance` (and `marks` for a pick that is an earlier checkpoint); the target's `source.scored` is true and its `start_s` is where the intake's clip starts in the file (below 0 when it put silence before an onset near the start) |

The notes also go to stderr, one `note:` line each. **Exit 0 whatever stopped the job** once a candidate exists: a run the cap or `--stop-at` ended is a result, and `stop` says which. The distances are the objective's: they are **not** on `enth compare`'s or `enth match`'s scale (`logmel-l1/1`), so a candidate's `distance` and the `compare` distance of its patch against the same file differ (0.023 and 0.107 for the fixture tone below).

```sh
enth create --target kick.wav --out kick.patch.json --record run.json     # 8 candidates, up to 60 s
enth create --target snare.wav --note C2 --hold 0.15s --candidates 4 --out snare.patch.json
enth create --target pad.flac --bank target/bank/enth-bank-v1.bin --score-seconds 5 --seconds 120
enth create --target x.wav --stop-at 0.05 --out good-enough.patch.json   # ends once a candidate is that close
enth create --target pluck.wav --bank enth-bank-v1.bin --model enth-model-propose-v0-pilot.bin --out p.patch.json
enth create --target reese.wav --mode quality --bank enth-bank-v1.bin --bank enth-bank-v2.bin --out r.patch.json  # up to 15 min
```

A real run (the plugin's `tone.wav` fixture, an A3 tone; engine 0.3.0, debug build, patches and the intake's report left out):

```json
{"schema":"enth.create/1","decoded":"WAV, 16-bit, 48000 Hz, mono",
 "input":{"audio_sha256":"a051d91c…","features_sha256":"b686c018…","sample_rate":48000,"frames":18016,
          "render_seed":236412653,"bandwidth_hz":null,"noise_floor_dbfs":null,
          "perf":{"key":57,"velocity":0.787401556968689,"on_s":0.005333333333333333,"hold_s":0.27,
                  "duration_s":0.37533333333333335,"f0_hz":219.76246886441328}},
 "intake":{"…":"FE's report: cfg, span, degradation, perf, warnings"},
 "settings":{"k":2,"budget":60,"seed":1,"stop_at":null,"neighbours":16,"min_spread":0.25,"lambda":0,
             "first_rung":50,"eta":2,"finalists":2,"objective":"logmel-pool85-robust-guard/1",
             "embedding":"knn-logmel-rel/1","bank":null,"templates":["pluck_1osc","pad_2osc","bass_sub"]},
 "starts":[{"index":0,"provenance":{"kind":"heuristic"},"screen_distance":0.3466,"branch":0,"patch":{"…":"…"}},
           {"index":1,"provenance":{"kind":"template","name":"pluck_1osc"},"screen_distance":0.02267,"branch":1,"patch":{"…":"…"}},
           {"index":2,"provenance":{"kind":"template","name":"pad_2osc"},"screen_distance":3.117,"branch":null,"patch":{"…":"…"}},
           {"index":3,"provenance":{"kind":"template","name":"bass_sub"},"screen_distance":0.7743,"branch":null,"patch":{"…":"…"}}],
 "candidates":[{"branch":0,"start":0,"provenance":{"kind":"heuristic"},"distance":0.3241,"proposal_distance":0.3466,
                "state":"done","rung":0,"renders":20,"runs":1,"trace":["…"],"patch":{"…":"…"}},
               {"branch":1,"start":1,"provenance":{"kind":"template","name":"pluck_1osc"},"distance":0.02267,
                "proposal_distance":0.02267,"state":"done","rung":0,"renders":31,"runs":1,"trace":["…"],"patch":{"…":"…"}}],
 "rounds":[{"round":0,"renders":4,"rung":null,"live":4,"seconds":1.697},{"round":1,"renders":28,"rung":0,"live":2,"seconds":4.578},
           {"round":2,"renders":47,"rung":0,"live":2,"seconds":6.424},{"round":3,"renders":55,"rung":0,"live":1,"seconds":7.044}],
 "renders":55,"stop":"budget","best":1,
 "notes":["no --bank: running on the heuristic and the templates (k-NN needs enth-bank-v1.bin from `cargo xtask bank`)"],
 "elapsed_s":7.046,"cap_s":60.0,"score_s":3.0,"wrote":["best.patch.json"],
 "played":{"schema":"enth.perf/1","notes":[{"note":"A3","vel":100,"on_s":0.005333333333333333,"off_s":0.2753333333333334}],"dur_s":0.37533333333333335},
 "hint":"the closest is candidates[1] (template pluck_1osc, distance 0.0227), written to best.patch.json; `played` is how every candidate was played: pass it as --perf to `enth render`, `enth describe` or `enth compare --target tone.wav` (their distances are `compare`'s, not this objective's)"}
```

**From the closest candidate to a better one** (what an agent does; `played` is the performance, so every step plays the note the candidates were made for):

```sh
enth create --target kick.wav --out kick.patch.json --record run.json
PERF=$(jq -c .played run.json)
enth render kick.patch.json --perf "$PERF" --out kick-created.wav            # hear what it made (deterministic)
enth compare kick.patch.json --target kick.wav --perf "$PERF"                 # the descriptors that differ, in words
enth match --target kick.wav --start kick.patch.json --perf "$PERF" --free observable --budget 600 --out kick2.patch.json
enth apply kick2.patch.json --set filter1.cutoff=1.2kHz                       # or edit by hand
```

`create` renders at the file's own rate and `render`, `compare` and `match` at 48 kHz, so for a 44.1 kHz file their numbers are close but not equal.

Errors (all `enth.error/1` with a `hint`; every flag is checked before the file is read):

| Exit | Code | When |
| --- | --- | --- |
| 2 | `usage` | A flag clap refuses, or no `--target` (the usage line in `hint`) |
| 2 | `bad_candidates`, `bad_seconds`, `bad_budget`, `bad_score_seconds`, `bad_stop_at`, `bad_workers` | A flag outside its range (the message names the range) |
| 2 | `bad_perf` | `--perf`, `--note`, `--vel` or `--hold` is not a performance (`enth schema perf`) |
| 2 | `dur_fixed` | `--dur`: the clip's length is the file's |
| 2 | `bad_out` | `--out` is the `--target` file (it would overwrite the sound), or `--out` and `--record` are one file, or `--listen` is a file |
| 3 | `unknown_format` | Not a sound this build reads. A JSON file (a patch, say) gets its own hint: to match a patch use `enth match --target PATCH` |
| 3 | `bad_file`, `sample_rate`, `no_audio` | The decoder reads the format but the file is damaged, at a rate the analysis refuses, or has no samples |
| 3 | `intake` | The file holds no sound the analysis can use: it is silent, not finite, or at a rate it refuses |
| 3 | `not_a_bank` and the bank's other codes | `--bank` is not a k-NN bank, is a newer format, or was built for another embedding; the hint says `cargo xtask bank` |
| 4 | `time_cap` | The `--seconds` cap passed before the first candidate was made (while decoding or in the first round) |
| 4 | `no_candidate` | No start rendered to a distance (a bug: keep the file and the flags) |
| 4 | `write_failed` | `--out`, `--record` or `--listen` cannot be written (`--listen`'s directory is made before the job, so a bad one costs no search) |
| 5 | `file_not_found` | `--target`, `--bank` or `--model` is missing or unreadable (the hint for a bank is the bank's, for a model the model's) |

Choices the command makes, so nobody has to rediscover them:

- **One objective, the robust distance.** The plugin uses the same, so the CLI judges what the Create view shows. A different objective is a different `settings.objective` id, not a flag; the metric `enth compare` and `enth match` use stays `logmel-l1/1`.
- **A refused model is a note, a missing one an error.** A model file made for another build, damaged or over a budget leaves the job to search alone and says why (the model contract's rule, the plugin's too); a `--model` path that does not exist is a typo, exit 5.
- **No silent no-ops.** A file that cannot be a sound, a bank that cannot be read, an output that would overwrite the input and a cap that leaves nothing are errors with a hint, never a result with an empty `candidates`. `--candidates` above the number of starts is not an error (the job runs on what exists), and `notes` says what it did.
- **The search's tuning stays out of the flags.** `neighbours`, `min_spread`, `lambda`, `first_rung`, `eta` and `finalists` are in `settings` for the record but are `create`'s defaults, tuned on the dev set (EVK); a caller that needs another value uses the solver's API.
- **A window is a flag, a clip length is not.** `--score-seconds` is `Target::from_intake_scored`'s window, and the robust objective compares the silence after a sound that ends in its floor up to that window (`RobustMetricTarget::from_intake_scored`), so a 5 s window differs from the 3 s default only for a long sound.

## Duels on the command line (`enth duel`)

R5a (lane SKD, freeze point F2d; lane EV4 adds the agent track and the rest of the command). The plugin's duel card on the command line, on the same `enth-challenge` functions, so the CLI checks exactly what the plugin checks ([duels.md](duels.md), [plugin.md](plugin.md#duels-lane-skd-r5a)). **No network code:** a code is text you move through any chat. Scores are **checked on your computer**; times and assists are **reported** (the sender's app's, never checked).

| Command | Output | Does |
| --- | --- | --- |
| `enth duel result <patch> --code <code> [--submits N] [--seconds S] [--hints N] [--salt HEX]` | `enth.duel-result/1` | A played patch's two codes. The **answer code** (`AnswerCode::new`: the patch as a diff from the round's start, its `meta`, labels, macro names and slots stripped, so no name survives), the round prepared once and the **canonical answer** scored on it (`score`: what any receiver re-scores), the **scorecard** with the answer's salted commitment, and the share `message` (two human lines and the scorecard). `--submits` (1–127, default 1: the submits up to the compared one), `--seconds` (the time to the pass) and `--hints` (0–15) are what the scorecard reports. The `salt` is 64 bits of OS randomness (std's `RandomState` keys), **never a clock**; keep it with the codes: `--salt` makes the same answer code again, the one the scorecard fixed. A patch that does not pass still gets codes, marked "not passed" (a note says so); exit 0 whenever the codes were made |
| `enth duel verify <text>… [--mine p] [--out p]` | `enth.duel-verify/1` | Every code in the text (a whole chat message: paste-anything undoes smart dashes, odd spaces, full-width letters and line breaks inside a code; `-` reads stdin): `found` (each code's kind and canonical text), `refused` (code-looking tokens that did not decode, with their code and hint: "a typo", "update enth"), `cards` (each scorecard **as reported**: the claim, the engine, the scorer set, the reported submits, time and assists) and `checks`: each answer code decoded (the challenge regenerated, the ops applied, the 40-bit tail checked), the round prepared once with its scorecard's scorer set when this build has it (else this build's), the answer scored (`theirs`), and the claim beside it (`as_reported`, `engine_differs`, `scorers_differ`, `commitment_matches`: false means the answer was changed after the scorecard; flagged, never refused). `--mine` scores your patch as its canonical answer on the same round (`mine`), so both numbers come from one machine; `--out` writes their answer's patch (one answer code in the text). Exit 0 when the text held a code |
| `enth duel start <code> [--out p]` | `enth.duel-start/1` | Lane EV4D (2026-11-30). Where a duel begins: the round regenerated from its code, its **start patch** written to `--out`, and `level`, `pass_mark` and `randomized` (the controls the target moved: where to look, never what to set). Never the target. Without `--out` nothing is written and `next` says how |
| `enth duel open <text>… (--mine p \| --gave-up) [--out p] [--ops-out f]` | `enth.duel-open/1` | Lane EV4D. The card's **sealed answer**: the one answer code in the text opens only with the patch you submitted (`--mine`) or a give-up (`--gave-up`); with neither it is refused before anything is decoded (`sealed`, exit 2). Then as `verify`: the round prepared once, their answer scored (`theirs`), yours on the same round (`mine`), the scorecard's `claim` when one is in the text. `ops` are the ops from your patch (`base: "mine"`; the round's start after a give-up, `base: "start"`) to their answer, and `--ops-out` writes them: `enth apply <your patch> --ops @FILE` loads their answer in **one call**, and the `inverse` it prints takes it back, which is the card's "one undo step". `--out` writes their patch. The seal is the card's guard, not cryptography: `verify --out` still decodes any answer |

```sh
enth challenge new --level 2 --seed 77                           # both play 1080-1000-0002-D9
enth duel result mine.patch.json --code 1080-1000-0002-D9 --submits 3 --seconds 161
#   send `message` now; keep `answer` and `salt`; send `answer` once your friend has played
enth duel start 1080-1000-0002-D9 --out mine.patch.json          # or begin here: the round's start patch
enth duel open "$(cat their-answer.txt)" --mine mine.patch.json --ops-out theirs.ops.json
enth apply mine.patch.json --ops @theirs.ops.json --out loaded.patch.json   # their answer, as one undo step
enth duel verify "$(cat their-message.txt)"                       # their scorecard: as reported
enth duel verify - --mine mine.patch.json < their-answer.txt      # their answer, checked here, beside yours
```

```json
{"schema":"enth.duel-verify/1","found":[{"kind":"challenge","code":"1080-1000-0002-D9"},{"kind":"scorecard","code":"F120-…"},{"kind":"answer","code":"F220-…"}],
 "refused":[],"cards":[{"challenge":"1080-1000-0002-D9","sound":100,"passed":true,"engine":"0.3.0","engine_here":"0.3.0","scorers":1,"scorers_known":true,…}],
 "checks":[{"challenge":"1080-1000-0002-D9","symbols":52,"ops":3,"theirs":{"sound":100,"structure":100,"combined":100,"pass_mark":90,"passed":true},"scorers":1,
   "claim":{"claimed_sound":100,"sound":100,"as_reported":true,"engine_differs":false,"scorers_differ":false,"commitment_matches":true,…},"warnings":[]}],
 "next":"the scores above were checked on your computer; times and assists are reported by their app, and enth can't check them"}
```

Errors teach: `bad_salt` (not 16 hex digits), `bad_submits`, `bad_seconds`, `bad_hints`, `one_answer` (`--out` with no or several answer codes; `open` with no or several), `sealed` (`open` with neither `--mine` nor `--gave-up`) are exit 2; `no_code` (nothing code-like in the text), a code's own refusal (`bad_check`, `bad_length`, `code_too_new`, `answer_too_new`, `answer_mismatch`, `target_mismatch`, `not_the_same_challenge`, `unencodable` for a patch an answer code cannot carry) exit 3; a render that fails exit 4; a missing file exit 5. The snapshots are `crates/enth-cli/tests/snapshots/duel_*.snap` and `err_duel_*.snap`. `enth guide --topic duel` is the flow as one page for agents, and the [agent duel track](agent-evals.md#the-duel-track-r5a-lane-ev4d) checks that every subcommand and flag is in `--help` and on that page.

**A code proves what a patch scores, not who made it or how long it took:** `enth match` passes many challenges in seconds and `enth challenge show --reveal` writes the target, so a duel is for friends (docs/duels.md, "What a code proves").

## Ear games on the command line (`enth ear`)

R4 (lane SKE, freeze point F2e; lane EV4 adds the agent track and the rest of the command). The plugin's ear games on the command line, on the same functions (`enth_challenge::ear::question` over the frozen generators, the scorer `ear/1` through `EarSet::judge`), so the CLI asks and judges exactly what the plugin does ([ear.md](ear.md), [plugin.md](plugin.md#ear-games-lane-ske-r4)). Like `enth lesson` it is **stateless**: a set is five integers (game, generator, level, seed, count), and the same five give the same questions on every machine. **A set's keys are computable by anyone who holds it, and `check` prints them: this is practice, never proof.**

| Command | Output | Does |
| --- | --- | --- |
| `enth ear list` | `enth.ear-list/1` | The games this build has, in id order: `id`, the short name `key` (`spot`, `dial`, `check`, `band`, `interval`, `chord`, `rhythm`, `progression`, `pitch`, `tap`), `title`, `generator`, `levels`, `answer` (`choice`, `taps` or `patch`) and `playable`. Every choice game plays; Dial it in (a Recreate round on one knob) and Tap back (taps) say why not in `note` |
| `enth ear start --game G [--level N] [--seed S] [--count N] [--out DIR] [--rate HZ]` | `enth.ear/1` | A set's questions, in order: `item`, the `clips` to listen to (`A` and `B` for Spot the change, `1` to `3` for Ear check, `Play` otherwise) and the `options`. **No key and no skill** (a skill names the answer). `--game` takes the short name or the id; the defaults are level 1, seed 1, 10 questions. `--out` writes every clip as a stereo 32-bit float WAV (`q01-a.wav`, `q01-b.wav`, `q02-play.wav`, …; `file` and `seconds` in the output) at `--rate` (48,000), **level-matched as the plugin plays it** and with no `enth` chunk (a clip's notes would give an interval away), for `enth describe`: a command line cannot play them. `code` is the set as an ear-challenge code when its seed is below 2^40 |
| `enth ear check --game G … --answers 0,2,-,1` | `enth.ear-check/1` | One answer per question: an option's index from 0, as `start` lists them, or `-` for none. Each `items` row has the `answer` and the `key` (index and label), `right`, the Review `skill` it trains (`osc.wave`, `ear.interval.p5`) and, for a parameter game, how far the control moved in parameter `steps`; then `right`, `percent`, `pass_mark` (80) and `passed` |

Both `start` and `check` take `--code CODE` instead of the four set options (what `start` printed).

```sh
enth ear list                                                        # which games, how many levels
enth ear start --game spot --level 3 --seed 7 --count 4 --out clips  # four questions, eight WAVs
enth describe clips/q01-a.wav && enth describe clips/q01-b.wav       # "listen": what changed between A and B?
enth ear check --game spot --level 3 --seed 7 --count 4 --answers 1,0,-,2
```

```json
{"schema":"enth.ear/1","title":"Spot the change","spec":{"game":1,"generator":1,"level":3,"seed":7,"count":4},"code":"F320-810C-0000-000W-20F",
 "questions":[{"item":0,"clips":[{"label":"A"},{"label":"B"}],"options":["Sustain","Mode","Wave","Semitones"]},…],
 "next":"add --out DIR to get the clips as WAVs; then `enth ear check --game spot --level 3 --seed 7 --count 4 --answers ...`: one option index (from 0) per question, `-` for none"}
```

Errors teach: `unknown_game` (the hint lists the names) and `bad_answers` (the wrong number of answers, or an index a question does not have) are exit 2; `not_playable_here` (Dial it in, Tap back), `code_too_new` (a level above the game's ladder: the hint says how many it has), `bad_field` (a count of 0) and an ear code's own refusals (`bad_check`, `bad_length`, `wrong_kind`) are exit 3; a clip that cannot be rendered or written is exit 4. The snapshots are `crates/enth-cli/tests/snapshots/ear_*.snap` and `err_ear_*.snap`; `ear list` is checked by its fields, because the ladder lanes still add levels.

**Not built yet (lane EV4's):** a run that starts at a burst's item (`first`), labels as answers, a drill (the staircase choosing each level) and the agent track.

## Listening clips (`enth audition`)

Lane AUD (2026-12-14), from [the agent feedback backlog](agent-feedback-backlog.md)'s "short, labeled A/B previews" row. A model whose client takes audio hears differences no descriptor names (see [the division of labour](#the-division-of-labour)), but only when the clips are fair: the same performance, the same window, the same loudness, a format it accepts. `enth audition` makes them in one call:

```sh
enth audition ref.flac@2:42 v6.patch.json v7.patch.json --dur 8 --out clips          # three clips, 8 s each
enth audition ref.flac@2:42 v7.patch.json --dur 8 --band 1.5k- --embed               # the highs, as data URIs
enth audition ref.wav v7.patch.json --side --out side                                # width and reverb only
enth audition a.wav b.wav --no-match --out level                                     # when level is the question
enth audition ref.wav v6.patch.json v7.patch.json --concat --labels ref,v6,v7 --embed  # one clip, parts at at_s
```

Then hand each clip to the listener as audio (`data_uri`, or `data:audio/wav;base64,` plus the file's base64) with its `label` as text beside it, and ask about character; leave pitch, timing, level and clipping to `describe`, `check` and `compare`.

**Sources.** In the order given, up to 16: a patch (a file whose first character is `{`) is rendered at 48 kHz with the shared performance (`--perf`, `--note`, `--vel`, `--hold`; the CLI's default C3, velocity 100, 1.5 s held), `--bpm` and `--seed`; anything else is read by the plugin's decoder (WAV, AIFF, FLAC, Ogg Vorbis, MP3), as `enth create` reads it. `FILE@START` starts the window `START` into the file (`12.5`, `12.5s`, `800ms`, `2:42`, `1:02:03.5`; an existing file whose name holds an `@` is taken whole); a patch with a start is rendered for `START` plus the window. The default labels are `A: <file name>`, `B: …`.

**The window.** Every clip has one length: `--dur` (0.05 to 60 s), else the performance's length when a patch is given (3 s by default), else the shortest file's rest from its start (at most 30 s). A source that ends inside it is followed by silence (`source_s`, a note); a window cut inside a sound gets a 2 ms half-cosine fade at that edge (`fade_in` where the window starts inside the file, `fade_out` where the source fills the window), never at a patch's first frame, so attacks stay as rendered. Clips over 30 s get a note: the model that was tried took 4 to 27 s.

**The clip.** Mono (`mid`, the mean of the channels; `--side` hears `(L - R) / 2`, and a mono source is silent there, said in a note), resampled to `--rate` (default 24000; 8000 to 48000, a note for anything but 24000 and 32000, the rates heard to work) by one windowed-sinc filter for every clip (Kaiser, $\beta = 9$, 64 taps at the lower rate, cut-off at 0.45 of the lower rate: flat within 0.1 dB to 0.4 of it, 80 dB down from 0.5), then `--band LO-HI` (`1.5k-` a high-pass, `0-300` a low-pass, `200-2k` both; each edge 2 cascaded 2-pole Butterworth sections, 24 dB/oct and $-6$ dB at the corner, `enth-dsp`'s biquad), then 16-bit PCM in a plain 44-byte-header WAV.

**Levels.** `level.measure` is BS.1770-4 integrated loudness (the workspace's own, `enth_challenge::loudness`) of each clip **as heard**: after the view, the band and the resampling, so a band zoom is matched in the band. Matched (the default), every clip is brought to $-20$ LUFS (`level.target_lufs`), a boost capped at +40 dB (a note when a clip stays under); `--gain DB` adds the same dB to every clip; then, if any sample would pass $-1$ dBFS, **every** clip is lowered by the same `level.cut_db`, so the match holds and nothing clips. `--no-match` keeps the level differences (only `--gain` and the cut). Each clip reports `original` (the source over the window, mean of its channels, full band, own rate: LUFS and peak dBFS), `heard` (what the match measured), `gain_db` and `out` (read back from the 16-bit samples): matched clips' `out.lufs` agree within 0.1 dB. A silent clip (at or under $-70$ LUFS) is left as is, with a note.

**What a clip is** (lane PRF, 2026-12-14, the backlog's Dec 13 rows). A listener judging a patch against a file must know what the file is: the synth alone, the synth's track after its effects, or a whole mix (a mix's reverb is not the patch's). `--signals` says it, one per source like `--labels`: `synth` (the synth alone, no effects after it), `track` (a synth's track after its effects), `mix` (a full mix), `reference` (a sound to match, not made with enth), or `-` for the default; `--signals=-,mix` or `--signals -,mix` both work. Each clip's `source.signal` carries it: a patch rendered here is always `synth` (anything else is `bad_signals`), a WAV `enth render` wrote is `synth` unless said, any other file `unstated`, and a note names the unstated files; another note asks the listener to judge only the synth's part when a `track` or `mix` sits beside a `synth`. `enth create --listen` calls its target `reference` and its candidates `synth`. **What makes a patch clip again:** `patch_hash` (exact), `perf` as played (the performance with its `bpm` and `seed` in it whenever they are not the defaults, so `--perf` with it alone renders the same samples; `tests/audition_source.rs` checks the bytes), and `render` (`sample_rate`, `seed`, `bpm`, `engine`), with `perf` and `render` printed exactly.

**Output: `enth.audition/2`** (`enth schema audition`; `/1` had no `signal` or `render.engine`, and rounded `perf`): `format` (`WAV`, `PCM`, 16 bits, 1 channel, `sample_rate`, `audio/wav`), `window_s`, `view`, `band` (`lo_hz`, `hi_hz`, `filter`), `level` (`matched`, `measure`, `target_lufs`, `max_boost_db`, `extra_db`, `ceiling_dbfs`, `cut_db`), `fade_ms`, `clips`, `concat`, `manifest`, `notes`, `hint`. Each clip: `label`, `source`, `start_s`, `source_s`, `fade_in`, `fade_out`, `original`, `heard`, `gain_db`, `out`, and `file` (`--out`), `data_uri` (`--embed`), `at_s` (`--concat`). `source` has `signal` (above) and is `kind: patch` with `file`, `patch_hash` (exact, 64 hex digits), `perf` (`enth.perf/1` as played, ready for `--perf`) and `render` (`sample_rate`, `seed`, `bpm`, `engine`), or `kind: audio` with `file`, `decoded` (`FLAC, 16-bit, 44100 Hz, stereo`), `sample_rate` and, for a WAV `enth render` wrote, its `wavmeta` (the patch hash, performance and seed behind it). `--out DIR` writes `DIR/01-<label>.wav`, … and `DIR/audition.json` (the object without `data_uri`); `--concat` writes one `DIR/concat.wav` instead, the clips `--gap` apart (0 to 5 s, default 0.6), with every part's `at_s` and a `concat.label` such as `ref at 0 s | v7 at 8.6 s`. Without `--out` or `--embed` nothing would be written: `no_output`. Numbers are rounded to 4 significant digits as everywhere except under `perf` and `render` (exact, lane PRF); `enth create --listen` keeps its record's exact numbers.

**Deterministic.** The same sources and flags give the same bytes on every run and for any `--workers` (the renders run on the pool and come back by index; every step is fixed-order `f64` with `libm` through `enth_dsp::util::math`). The tests pin this for 1 and 3 workers, and for `create --listen`.

| Exit | Code | When |
| --- | --- | --- |
| 2 | `usage` | A flag clap refuses (`--gap` without `--concat`, say) |
| 2 | `no_output`, `too_many_sources` | Neither `--out` nor `--embed`; more than 16 sources |
| 2 | `bad_start`, `bad_dur`, `bad_rate`, `bad_gain`, `bad_band`, `bad_labels`, `bad_signals`, `bad_gap`, `bad_perf`, `bad_bpm`, `bad_workers` | A flag or a start that is not a value in range (the message names the range; `bad_start` also when a patch's start plus the window passes 120 s) |
| 3 | `unknown_format`, `bad_file`, `sample_rate`, `no_audio` | A source that is neither a patch nor a sound the decoder reads, or a damaged one |
| 3 | `past_the_end` | A start at or past the file's end (the message gives its length) |
| 3 | the patch codes | A patch that does not load (`bad_json`, `unknown_param`, …) |
| 4 | `render_failed`, `write_failed` | A render or a clip or the manifest cannot be made or written |
| 5 | `file_not_found` | A source is missing or unreadable |

Choices, so nobody has to rediscover them:

- **The core is the CLI's.** `crates/enth-cli/src/listen/` is pure functions (no I/O), at layer 8 beside the loudness it needs; `enth audition` and `enth create --listen` both call it, so the clips they make are the same kind. The plugin does not audition yet.
- **Its own resampler.** `enth-dsp`'s is a 2x/4x half-band oversampler; 48 kHz to 32 kHz and 44.1 kHz to 24 kHz need a rational one. One filter for every clip, whatever its rate, keeps the comparison fair; equal rates are copied untouched.
- **A clip longer than 60 s of file.** The decoder reads up to the window's end (`decode_path_up_to`, beside `create`'s 60 s `decode_path`), so `ref.flac@2:42` works.
- **A late window costs what an early one does** (lane CLQ, 2026-12-14). A file source is read from its window's first frame where the format seeks exactly (`decode_window`): WAV and AIFF by position; FLAC by halving the bytes on frame headers (CRC-checked) to the frame that holds the start; MP3 by nanomp3's sample-exact seek, after a check that it agrees with the read from the start a few frames in; Ogg Vorbis by a page seek a second early, placing samples by granule position (plus lewton's 448-sample lead after a long block that a short one follows), only past the stream's first page and only when that page's position matches what decodes from the start. Anything else (192 kHz and up, which is decimated; an Ogg window in the first second or so; a position that does not check out; a damaged stretch inside the window) falls back to the read from the start, which also gives the errors and `past_the_end`. The clips and the JSON are byte for byte what the read from the start gave (a test compares the samples of 12 files, WAV, AIFC, FLAC, MP3 and Ogg, at 10 starts and 3 lengths each and 31 more starts in the two Ogg files; 507 starts in each of four 5-minute files gave no difference). A damaged stretch **before** the window is no longer read, so it no longer fails the call. Release, `--dur 2.4`, a 5-minute 44.1 kHz stereo file at 161.5 s / 290 s: WAV 352 / 635 ms before, 24 / 22 ms after; FLAC 490 / 820 to 22 / 22; MP3 295 / 470 to 26 / 26; Ogg 598 / 1092 to 33 / 34 (median of 3 on a loaded laptop; at 0 s all four stay 21 to 29 ms).
- **No new crates.** The clip's WAV (a 44-byte header and the samples) and the base64 are a few lines here; `enth-cli` only gained `enth-dsp`, a workspace crate, for the biquad and `libm`.

## Phrases from a DAW (`enth perf from-midi`)

Lane PRF (2026-12-14), from [the agent feedback backlog](agent-feedback-backlog.md)'s "preserve full performance metadata" row. The owner plays a phrase in REAPER; an agent hears and judges patches with the CLI. For the two to agree, the CLI must play what the plugin played: the same notes at the same times, the same bends and mod-wheel moves, at the same tempo.

```sh
enth perf from-midi phrase.mid --out phrase.perf.json                 # the whole file (to its last note-off + 1.5 s)
enth perf from-midi song.mid --track lead --start 1:02.5 --dur 8      # one track, an 8 s window
enth perf from-midi seaboard.mid --mpe lower                          # an MPE phrase (the instance in MPE mode)
enth render v7.patch.json --perf phrase.perf.json --out v7.wav        # then render, describe, check, step, audition
```

Export the MIDI from REAPER with File > Export project MIDI, or a MIDI item's "Export to new MIDI file". The reader is the CLI's own (`crates/enth-cli/src/midi.rs`; written when the one maintained pure-Rust reader, `midly`, was under a licence `deny.toml` did not list; the Unlicense is allowed since (ADR-0004), and the reader stays because it is small and tested): SMF formats 0 and 1 (format 2 is refused: its tracks share no time line), ticks per quarter note or SMPTE, running status, a note-on at velocity 0 as a note-off.

**What is carried**, played as the plugin plays MIDI (`crates/enth-plugin/src/notes.rs`):

- **Notes.** Key, velocity, on and off in seconds from `--start`, exact through every tempo change in the file (the tempo map is summed in whole microseconds and divided once). A note-off ends the oldest open note of its track, channel and key. A note that started before the window and still sounds at its start is left out (`counts.held_at_start`); `--held-notes start` starts it at 0 instead. A note whose note-off is past the window keeps its real `off_s` (the clip ends with it held; `counts.held_past_end`); a note the file never releases is held to the end.
- **Every controller through the plugin's own MIDI state machine** (lane MPE: `enth_engine::midi::MidiState`, the code the plugin runs), all tracks' events merged in time order, starting from the instance's settings: `--bend-range` and `--mpe` (`off`, the default; `lower`, the lower zone with 15 member channels; `upper`; `lower=N,upper=M`). So an RPN 0 in the file sets its channel's range, an MPE Configuration Message sets zones, CC 121 resets its channel (an MPE master's: its zone), and an MPE layout change or a master's CC 123 ends the notes it reaches, exactly as the plugin would.
- **Pitch bend** on the plugin's 14-bit mapping (`bend_semitones`: 8192 is centre, 16383 the top of the range) at the channel's range when the bend came (`--bend-range`, 1 to 96, default 2, or the channel's RPN 0, or MPE's 48 for a member and 2 for a master). When every note kept is on one channel (or in one MPE zone), that channel's bends (the zone master's) become the performance's `bend` (steps, with `bend_range` when it is not 2; per-note curves instead if the range changes inside the window); when the notes are on several channels (a split), each note gets its own channel's bends as its `pitch` curve, so each note bends alone as it did in the DAW. Under MPE a note on a member channel gets its member channel's bends as its `pitch` curve, frozen at its note-off (plus the master's when the notes are in several groups); `bend` says which (`none`, `bend`, `pitch`, `bend+pitch`).
- **Pressure and CC 74** (lane MPE) are carried the same way, as the performance's `pressure` and `timbre` or each note's own; polyphonic key pressure is added to its note's own `pressure` from its note-on.
- **The mod wheel**: CC 1 on any channel (but an MPE member channel) becomes a `modwheel` move (`value / 127`).
- **The window's start state.** A DAW resends the bend and the controllers in force when playback starts mid-item ("chase"), so the performance starts from them: the bend, pressure, CC 74 and the mod wheel in effect at `--start` are carried as a point or a move at 0. Whether REAPER also chases RPN 0 and the MPE Configuration Message at a mid-item start: see [plugin.md](plugin.md#mpe-rpn-0-pressure-and-timbre-lane-mpe).
- **The tempo** at `--start` becomes the performance's `bpm` (what a tempo-synced module follows). Later tempo changes move the notes' times but are not carried (`tempo_changes` counts those inside the window; the engine has one tempo per performance file until a `tempo_changes` field is added). A tempo outside 20 to 999 bpm is left out with a note.

**What is not**, listed in `dropped` with a count for the window: other CCs (`CC 7`, ...; the RPN and NRPN selection and data-entry CCs 6, 38, 98 to 101 are read, never dropped), program changes, system exclusive, meta events (time signature, markers, ...), and bends, pressure and CC 74 on a channel no kept note hears (pressure and CC 74 counted only when they move away from rest). Shaped curves (REAPER's linear or bezier CC and bend shapes) arrive as whatever points the export wrote; if a bend glides in REAPER but steps in the performance, the export kept only the points (unverified for REAPER's exporter).

**Output: `enth.perf-from-midi/1`** (`enth schema perf-from-midi`), printed exactly (no 4-digit rounding, so `perf` can be passed on as it is): `source`, `format`, `division`, `tracks` (`index`, `name`, `notes`, `used`), `window` (`start_s`, `dur_s`), `bpm`, `tempo_changes`, `bend` (`none`, `bend`, `pitch`, `bend+pitch`), `bend_range`, `channels` (1 to 16), `counts` (`notes`, `held_at_start`, `started_at_zero`, `held_past_end`, `never_released`, `mod_wheel_moves`, `bends`), `dropped` (`what`, `count`), `perf` (`enth.perf/1`), `out` (with `--out`), `notes`, `hint`. Without `--dur` the window runs to the last note-off in it plus 1.5 s, at most 120 s (`too_long` names the length).

| Exit | Code | When |
| --- | --- | --- |
| 2 | `bad_window`, `bad_track`, `bad_bend_range`, `bad_mpe`, `too_long`, `usage` | A time that is not one, a track the file does not have (`did_you_mean` names), a range that is not a whole 1 to 96, an `--mpe` that is not `off`, `lower`, `upper` or `lower=N,upper=M`, a phrase past 120 s without `--dur`, a `--held-notes` other than `drop` or `start` |
| 3 | `bad_midi`, `no_notes` | Not a format 0 or 1 MIDI file, or a damaged one; no note in the window |
| 4 | `write_failed` | `--out` cannot be written |
| 5 | `file_not_found` | The file is missing |

**Tested** (`crates/enth-cli/tests/perf_from_midi.rs`): a two-track file (a conductor at 120 bpm changing to 90 at beat 4; C3 on channel 1 and G4 on channel 2, each bent by its own channel; a CC 1 move; a CC 7, a program change and a time signature) converts to exact times (the note-offs at beat 5, 2.667 s, where the tempo change puts them), per-note `pitch` curves, one mod-wheel move and three dropped kinds. Its render, measured with the repo's YIN on the two notes split by a zero-phase crossover, holds each note's pitch within 0.2 cents of the bend it was given while the other stays within 0.1 cents of its own (C3 +99.83 cents for +100.01; G4 -99.90 for -100), lowers the level when the wheel moves (0.709 to 0.284 RMS) and releases at beat 5. Windows chase the bend and the wheel, a one-channel chord at a range of 12 plays the top of the range exactly, and bad files and flags are clear errors. Lane MPE: an MPE phrase (two notes on member channels with their own bends at 48, pressure and CC 74, the master bending and pressing for both, a member bend after a note-off) gives the master's values as the performance's and each member's as its note's own, frozen at the note-off, the same with the file's MCM and with `--mpe lower`; without MPE the same events stay per-channel at the default range. `perf_from_reaper.rs` carries a capture's channel pressure.

**Not built: reading MIDI items from a `.rpp` directly.** REAPER's project text holds each item's MIDI as delta ticks at 960 per quarter note, but placing them in time needs the item's position, its take offset, playrate and loop, pooled sources, the project tempo envelope (whose points can ramp), and REAPER's CC and bend shapes expanded into points. A reader that gets the simple case right and silently mistimes the rest is worse than the export step; the faithful route is a ReaScript that reads each take with `MIDI_GetAllEvts` and times every event with `MIDI_GetProjTimeFromPPQPos`, which applies all of that in REAPER's own terms. Lane CAP built that route: the next section.

### The passage an instance played (`enth perf from-reaper`)

Lane CAP (2026-12-14), wishlist item 1 ([sola-recreation-wishlist.md](sola-recreation-wishlist.md)). With a **time selection** in REAPER, the "enth: export patch" action also captures what the selected enth instance plays there, as REAPER itself answers it, and the CLI turns that into a performance and a receipt beside the exported patch:

```sh
# in REAPER: select the passage, select the enth track, run "enth: export patch". The exchange folder then holds
#   <fx-guid>.patch.json  <fx-guid>.capture.json  <fx-guid>.perf.json  <fx-guid>.receipt.json
enth render <fx-guid>.patch.json --perf <fx-guid>.perf.json --out passage.wav   # what the instance played, offline
enth perf from-reaper <fx-guid>.capture.json --out p.perf.json --receipt r.json # by hand (the action runs this itself)
```

The action finds the CLI in the ExtState `enth`/`cli` (set it once in REAPER's console: `reaper.SetExtState("enth", "cli", "/path/to/enth", true)`), else `enth` on the PATH; without one it prints the command to run. Without a time selection the action does only the export, as before.

**The split.** The ReaScript (`scripts/reaper/enth_capture.lua`) interprets nothing: it writes `<fx-guid>.capture.json` (`enth.reaper-capture/1`, `enth schema reaper-capture`) with REAPER's facts in project seconds. The CLI (`crates/enth-cli/src/capture.rs`) makes every decision, with the same note, bend and mod-wheel code as `from-midi` (`crates/enth-cli/src/phrase.rs`), so the two readers cannot drift apart. The reason: REAPER's time model (tempo map, item position, take offset, play rate, loops) is only exact in REAPER's own API, and enth's MIDI rules should live once, in Rust, under tests.

- **Notes and where they come from.** Every MIDI item on the instance's track and on every track that sends MIDI to it (followed through other tracks; a send's channel filter and remap applied in order; muted sends, sends with MIDI off, muted items and muted events give nothing). Each event is timed by `MIDI_GetProjTimeFromPPQPos`; a looped item's events are repeated per loop. An item plays notes only between its start and end: a note-on before its start (a take offset) is not played, a note held at its end is released there, and a CC or bend before its start is chased to it when the item chases (REAPER's default). The receipt's `sources` names each track, its route (`own`, `send 3 -> 2 -> 1`), the channels it lets through (`2 -> 5, then all`) and the notes each item gave.
- **The lead-in.** A note sounding at the selection's start is replayed from its own note-on: the performance starts at the earliest such note-on (`lead_in_s` before the selection, `window.start_s` in project seconds) and ends at the selection's end. So its time `lead_in_s` is the selection's start. A note that started earlier and sounded into the window but not at the selection's start is left out (`counts.cut_at_window_start`).
- **Bends, pressure, CC 74 and the mod wheel**, as in `from-midi` (the same state machine), at the instance's own bend range (the `enth` field's `midi.bend_range`, `bend_range_from: state`; else 2, `default`; 0 means the instance ignores bends, and so does the performance, unless an RPN 0 in the items sets a channel's range) and MPE mode (`midi.mpe`; absent: off). REAPER's CC shapes are expanded: linear as straight lines, square as steps, and the curved ones (slow start/end, fast start, fast end, bezier with its tension) through enth's stand-in curves every 5 ms (`curve_approximated` in the receipt: REAPER does not document its own formulas).
- **Macro automation.** Each macro envelope becomes `macroN` moves: straight segments as ramps and square ones as jumps (exact), curved segments through REAPER's own values every 5 ms (`Envelope_Evaluate`), automation items through REAPER's own values over the whole range. The value at the window's start comes first. Slot envelopes, inactive envelopes and parameters driven by REAPER's modulation, links or learn are listed, not carried (a performance has no slots).
- **Starting values.** `at_span_start` gives the bend of each channel, the mod wheel and each automated macro at the selection's start (what was in force there), so a reader can see what the lead-in replays.
- **Renamed or remapped macros.** An envelope whose lane label, parameter name and the patch's macro name disagree is `renamed` (`macro_renamed`). The action passes the instance's previous receipt as `--previous`, so a macro whose name or routes changed since the last capture is flagged too (`macro_changed`: "macro2 was 'Detune' (osc1.fine +25%) at the previous capture and is 'Shimmer' (osc1.fine +50%) now").
- **The tempo** at the window's start is the performance's `bpm`; the note times follow every tempo change (REAPER timed them), and `tempo_change` reports changes inside the window.
- **Two fingerprints.** `fingerprints.patch` is the patch's (the exchange's, `enth rpp`'s: `fp2:`, [the fingerprint](#patches-in-a-reaper-project-enth-rpp)), `fingerprints.perf` FNV-1a 64 of the performance's compact JSON (`fnv1a64:`, times rounded to the nanosecond). Moving one envelope point changes the second and not the first. Until 2026-12-15 the patch fingerprint depended on where the edit cursor stood when the project was saved (REAPER puts an automated macro's value at the cursor into the instance, and the plugin saves it into the patch; lane CAP's finding); scheme 2 leaves those values out (lane EXC). A capture by an older action (`fnv1a64:` for the patch) is still read, checked under its own scheme; the receipt gives the `fp2:` value.
- **The seed** is the plugin's render seed (`seed`; the performance leaves it out, so a render uses the same).

**What cannot be carried** is listed in `unrepresented` (`what`, `detail`), never dropped silently: FX before the instance (`fx_before`: MIDI passes through them and they may transform the notes), FX after it (`fx_after`: REAPER hears them, a render of the patch does not), FX on a sending track before its send (`source_fx`), take FX (`take_fx`), audio sends from the instance's track and audio receives to it (`audio_send`, `audio_receive`), muted MIDI sends (`muted_send`), sends on other MIDI buses (`midi_bus`), tempo changes inside the window (`tempo_change`), other CCs and program changes (`dropped_events`), slot and other parameter automation (`slot_automation`, `param_automation`), inactive envelopes, driven parameters, renamed or changed macros, a bypassed, offline or partly wet instance, muted tracks, notes released just before the window whose tails may still sound (`released_before`), items read by two routes (`duplicate_route`), note-ons before an item's start (`before_item`), items that ignore the project tempo (`ignores_tempo`), and shapes drawn with stand-in curves (`curve_approximated`).

**Output: `enth.perf-from-reaper/1`** (`enth schema perf-from-reaper`), printed exactly: `capture`, `reaper`, `project`, `instance` (`track_index`, `track`, `fx_index`, `fx_guid`, `fx_name`, `format`), `span`, `lead_in_s`, `window`, `sources`, `bend`, `bend_range`, `bend_range_from`, `channels`, `counts` (`notes`, `held_at_span_start`, `held_past_end`, `cut_at_window_start`, `mod_wheel_moves`, `bends`, `macro_moves`), `at_span_start` (`bend`, `mod_wheel`, `macros`), `envelopes` (`param_index`, `target`, `param_name`, `lane_name`, `macro_name`, `routes`, `renamed`, `carried`, `how`, `points_in_window`), `tempo` (`bpm`, `at_span_start`, `changes_inside`), `seed`, `fingerprints` (`patch`, `perf`), `unrepresented`, `perf` (`enth.perf/1`), `out`, `receipt`, `notes`, `hint`. The receipt file (`--receipt`) is the same object without `perf`.

| Exit | Code | When |
| --- | --- | --- |
| 2 | `too_long`, `usage` | The selection with its lead-in runs past 120 s |
| 3 | `bad_capture`, `no_notes` | Not a capture this reads (another schema, a damaged file, a patch whose fingerprint is not the one saved with it); no note reaches the instance in the window |
| 4 | `write_failed` | `--out` or `--receipt` cannot be written |
| 5 | `file_not_found` | The capture is missing |

**Tested.** `crates/enth-cli/tests/perf_from_reaper.rs`: REAPER 7.82's own capture (the scenario below) gives the sent notes with the lead-in, the bend from before the selection and both macro curves; routes through two sends with a channel filter and remap; items that clip notes and chase a bend; the fingerprints; renamed and remapped macros; the `unrepresented` list; refusals. The `capture` REAPER scenario ([docs/plugin.md](plugin.md#reaper-scenarios), both formats) runs the shipped action on a project whose enth track has **no items**, fed by a MIDI send from a track holding a note held across the selection's start and a bend that starts before it, with macro 1 automated in straight lines and macro 2 by a step and a curve; it then sets REAPER's offline render of the passage against `enth render` of the captured patch and performance. Measured on 2026-12-14 (both formats the same): pitch within 0.000 cents (median of 138 windows of 40 ms; 95th percentile 1.57, largest 7.25 at the macro step), level within 0.004 dB (95th 0.11, largest 1.41), onsets of both notes on the same sample; sample by sample, the held note before the bend is identical to -140 dB and the next note, under the macro-2 curve, to -48 dB. During the bend the phase drifts (REAPER plays a linear CC shape as steps of its own; the performance glides on 32-frame segments), leaving a 0.69 ms phase offset on the held note that no one can hear; over the whole passage the residual is -5 dB at lag 0 for that reason alone.

## Patches in a REAPER project (`enth rpp`)

Lane PRF (2026-12-14), from [the agent feedback backlog](agent-feedback-backlog.md)'s handoff rows. The owner edits a sound in REAPER, an agent edits it with the CLI, and neither may lose the other's work. A REAPER project holds each enth instance's patch inside its plugin state (base64 of the state [docs/plugin.md](plugin.md#state) describes, whose `patch` field is the `.patch.json` text), so a patch can be taken out of a saved project and written back without REAPER running.

```sh
enth rpp list song.rpp                                                 # every enth instance: track, FX index, format, GUID, fingerprint
enth rpp export song.rpp --fx 2 --out lead.patch.json                  # its patch, and the fingerprint to give back
enth apply lead.patch.json --set filter1.cutoff=2kHz                   # ...edit, render, check as usual...
enth rpp apply song.rpp lead.patch.json --fx 2 --fingerprint fp2:…     # writes song.enth.rpp: open it in REAPER
```

- **Which instance.** `--fx` takes the number `list` printed (from 1, in file order) or the FX GUID (`{…}`, braces and case optional), which stays the instance's whatever the owner moves; a project with one enth instance needs neither. Track FX, take FX, record-input FX, master FX and `.RfxChain` files are read; CLAP and VST3 both.
- **The fingerprint** (scheme 2, lane EXC, 2026-12-15) is `fp2:` and 16 hex digits: FNV-1a 64 of the instance's saved patch text with the value of every **host-driven** parameter replaced by `null`. A host parameter (the 8 macros and the 64 slots) is host-driven when an active automation envelope drives it (`host_driven` lists them: `macro1`, `slot3 filter1.cutoff`); REAPER puts such a parameter's envelope value at the edit cursor into the instance and the plugin saves it into the patch, so that value tells where the cursor stood, not what anyone edited. For a macro the value left out is `macros[N].value`; for a slot, the value of the parameter the slot points at. `apply` refuses with `stale_fingerprint` (exit 3, the project's fingerprint in the error) when the project no longer has the patch that was exported. **What changes it:** any edit of a parameter no active envelope drives (a knob, a macro or slot without an envelope), a route, a module added or removed, a slot assigned, a macro renamed, a preset loaded, the patch's name, and an envelope made active or inactive or added on a macro or slot (the set of left-out values changes). **What does not:** the edit cursor, playback, and a hand move of an automated macro or slot (the envelope sets it again as soon as it plays). **Not covered yet:** a parameter REAPER drives by parameter modulation, a link or MIDI learn rather than an envelope (its value is counted, so the fingerprint can still follow that modulation when the project is saved). Export again and merge, or write anyway with `--force` (`forced: true`). Without `--force`, `--fingerprint` is required (`fingerprint_required`). A fingerprint of another scheme (`fnv1a64:`, scheme 1, from an enth before 2026-12-15, which counted the automated values; or no scheme at all) is refused as `fingerprint_scheme` (exit 2) with the hint to export again: it is never compared. The same fingerprint comes from the live scripts below (one definition; `xtask/reaper/fingerprint-vectors.json` holds cases both must give, and the `patch-exchange` scenario sets them against each other on projects saved with the cursor in two places), so an export from a running REAPER can be applied to the saved project and the other way round.
- **Never in place by default.** `apply` writes `PROJECT.enth.rpp` beside the project (or `--out`, which must not exist unless `--overwrite`, and must not be the project: `same_file`). `--in-place` writes the project itself after copying its old bytes to `PROJECT.rpp.enth-backup`. Save in REAPER first: REAPER does not reload a project file that changes under it, and its next save would write over the change.
- **Only the patch changes.** The candidate is read as every command reads a patch (validated and migrated; a bad one fails with its own code before anything is written) and written as the plugin saves it (`Patch::to_json()`, so the next export is the same text). In the file only that instance's state lines change (`lines` says which: the first and how many before and after); the host parameter values in the state, the instance's `enth` field (its monitor bypass and bend range), its automation envelopes (`envelopes` lists them; they keep playing over the new patch, so a macro the envelope drives is still driven), its bypass, the MIDI items, other instances and every other byte are the project's. Line endings, indent and REAPER's line width are kept.
- **Verified.** Before writing, the result is parsed again: the instance holds the candidate, every line before and after its state is the project's, and every other instance reads the same. After writing, the file is read back (`verified: true`); a mismatch is `verify_failed` (exit 4) and the copy is left as written for inspection.

**Output:** `enth.rpp-list/2` (`instances`: `index`, `format`, `chain`, `track_index`, `track`, `fx_index`, `fx_name`, `fx_guid`, `bypassed`, `offline`, `envelopes`, `host_driven`, `patch_name`, `fingerprint`), `enth.rpp-export/2` (`instance`, `fingerprint`, and `out` with `--out` or the parsed `patch` without), `enth.rpp-apply/2` (`candidate`, `out`, `backup`, `instance`, `fingerprint_before`, `fingerprint`, `forced`, `changed`, `lines`, `verified`, `notes`). All printed exactly. Version 2 (lane EXC, 2026-12-15): the fingerprint is scheme 2 and every instance has `host_driven`.

| Exit | Code | When |
| --- | --- | --- |
| 2 | `which_fx`, `unknown_fx`, `fingerprint_required`, `fingerprint_scheme`, `out_exists`, `same_file`, `usage` | Several instances and no `--fx` (`known` lists them), an `--fx` no instance has, no `--fingerprint` and no `--force`, a fingerprint that is not `fp2:` (an older enth's export: export again), an `--out` that exists, an `--out` that is the project |
| 3 | `bad_rpp`, `no_instance`, `stale_fingerprint`, a candidate's own codes | Not a project REAPER wrote, or an enth state it cannot read; no enth instance; the project changed since the export; a bad candidate |
| 4 | `write_failed`, `verify_failed` | The copy cannot be written, or does not read back as planned |
| 5 | `file_not_found` | The project or the candidate is missing |

**Live, in a running REAPER** (`scripts/reaper/`, ReaScript Lua, REAPER 6.71 or later; Actions > Show action list > New action > Load ReaScript for `enth_export_patch.lua` and `enth_apply_patch.lua`, with all four files in one folder): `enth_export_patch.lua` writes the selected instance's patch (the focused enth window, else the first enth instance on the first selected track) to `<fx-guid>.patch.json` in the exchange folder (`enth-exchange` beside the project, or the ExtState `enth`/`exchange_dir`), with its fingerprint in `<fx-guid>.exchange.json` (`enth.exchange/2` since lane EXC: also the parameters automation drives, whether an export or an apply wrote it and when, and after an apply what was applied: the fingerprints written and before, whether the plugin kept the text and whether it was forced; [`enth rpp check --exchange`](#are-the-clips-still-current-enth-rpp-check) reads it; `enth.exchange/3` since lane ENV, 2026-12-15: after an apply the action keeps watching the instance while the project stays open, and rewrites the record when REAPER's project state changes and the instance's fingerprint with it: event `undone` after Edit > Undo of the apply, `apply` again after a redo, `changed` after any other edit of the patch; running the apply or export action again for the instance ends the old watch, and on REAPER 7.03 or later re-running the action replaces the running one without a dialog). The agent edits or replaces the patch file; `enth_apply_patch.lua` writes it into the instance through REAPER's `clap_chunk` / `vst_chunk` state as **one undo point**, "enth: apply patch" (Edit > Undo restores the old patch exactly: a checkpoint "enth: state before apply" goes under it, because REAPER's undo returns to the snapshot of the point before, and a change REAPER made no undo point for is in no snapshot), only if the instance's fingerprint is still the record's (a record of scheme 1, written by an older script, is refused: export again); otherwise it writes nothing and says so in the console (the ExtState `enth`/`apply_force` = `1` writes anyway). Both report in REAPER's console, never a dialog. The library, `enth_exchange.lua`, replaces only the `patch` string of the state, as `enth rpp apply` does. With a time selection, the export also captures the passage the instance plays ([the passage an instance played](#the-passage-an-instance-played-enth-perf-from-reaper), `enth_capture.lua`).

**Tested.** `crates/enth-cli/tests/rpp.rs` on the repo's REAPER fixtures (CLAP, VST3, the four-track starter, an LF copy and an `.RfxChain`): every instance found with its track, GUID and fingerprint; an apply changes only the state lines, keeps CRLF and the 128-character lines, chains (the new fingerprint applies the next candidate); MIDI, envelopes and a second instance stay byte for byte; every guard refuses before anything is written. The `patch-exchange` REAPER scenario ([docs/plugin.md](plugin.md#reaper-scenarios)) runs both halves in REAPER 7.82 on both formats (the two shipped actions run as REAPER runs them): the live export is the injected patch, a stale fingerprint is refused live and by the CLI, one undo restores the patch, the live save and the CLI's copy reopen with the new patch, the macro envelope and the MIDI, and both play what `enth render` of the candidate plays (+700.00 cents for a fifth up) with the envelope still acting. Lane EXC added the edit cursor: with macro 1 and slot 2 automated, the instance saved at 0 s and at 3 s holds two different patch texts (REAPER put the envelopes' values at 3 s into it within 0.14 s), and the live fingerprint, the CLI's from both saves, and an apply across them all agree; an added envelope changes the fingerprint, a hand move of the automated macro does not, and a scheme-1 record is refused live. The library also gives every shared vector the CLI gives.

### A passage rendered by REAPER (`enth rpp audition`)

Lane CAP (2026-12-14), item 2 of [the Sola recreation wishlist](sola-recreation-wishlist.md#2-compare-one-layer-in-the-song-with-one-action). A candidate patch can sound right alone and wrong in the song: the track's effects, the bus, the master and the other parts change what is heard. `enth rpp audition` has **REAPER itself** render a passage of the saved project with the project's patch (`baseline`) and with up to three candidates, over one window, as the synth, its track or the mix, and hands the files to [`enth audition`](#listening-clips-enth-audition) as aligned, labelled clips:

```sh
enth rpp audition song.rpp brighter.patch.json --fx 2 --start 174.31 --end 180.66 \
    --reaper /opt/reaper/reaper --out clips                          # baseline and candidate, synth/track/mix: 6 clips
enth rpp audition song.rpp a.patch.json b.patch.json --labels a,b --sources track,mix --start 12 --end 18 \
    --reaper-command 'xvfb-run -a /opt/reaper/reaper -nosplash -newinst -renderproject {project}' --out clips
enth rpp audition song.rpp brighter.patch.json --performance enth-exchange/{guid}.receipt.json \
    --reaper /opt/reaper/reaper --out clips                          # the instance, span and lead-in from a capture
enth audition clips/renders/04-brighter-track/render.wav@0 --band 1.5k- --out highs   # a closer look, on demand
enth rpp apply song.rpp brighter.patch.json --fx 2 --fingerprint fp2:…               # keep it (a copy), or the live action
```

- **The project is never written.** For every patch and source, a copy of the project is written **beside it** (`PROJECT.enth-audition-N.rpp`, where its relative media paths still resolve) with the patch in the instance exactly as `enth rpp apply` writes it, read back (the instance holds the patch, every instance is where it was), rendered, and removed (`--keep-copies` keeps them; an existing one is refused unless `--overwrite`). REAPER is a new process each time (`REAPER -nosplash -newinst -renderproject COPY`): a REAPER the owner has open is not told anything, so its edits, mutes, cursor, selection, transport and undo history stay as they are. The project's bytes are read again at the end: `project_unchanged` (false only when something else saved it meanwhile, with a note).
- **Which REAPER.** `--reaper PATH` runs that binary as above. `--reaper-command TEMPLATE` runs a shell command (`sh -c`; `cmd /C` on Windows) with `{project}` replaced by the copy's path in single quotes: a REAPER that needs a wrapper (a display, as the harness's `xvfb-run`; a Wine prefix). The template must start a new REAPER (`-newinst`), never hand the file to a running one. A run that passes `--timeout` (default 120 s) is ended with its process group (`render_timeout`, exit 4): a dialog blocks a command-line render (missing media or plugin), and a wrapper that starts process groups of its own (`timeout` does) must end them itself. REAPER's output goes to `renders/NN-…log`.
- **A Windows REAPER under Wine** (lane EXC, 2026-12-15). `--wine` gives REAPER Windows paths: the copy's (`{project}`, or the argument after `-renderproject`), the render folder written into the copy (`RENDER_FILE`), and `--reaper-config`'s. `/` is `Z:\`, Wine's default drive, so `/home/me/song/song.rpp` becomes `Z:\home\me\song\song.rpp`. A prefix without `Z:`, or with the songs on another drive, takes `--path-map POSIX=WINDOWS` (repeatable; it implies `--wine`): `--path-map /media/songs=D:\songs` maps that folder and everything under it; the longest folder wins, matched by whole names; `--path-map /=Y:` moves the root. A folder whose name Windows cannot have (`< > : " | ? *`, a backslash) is refused before anything is written (`unmapped_path`): rename it, copy the project, or map it. The copy keeps the project's own line endings (REAPER reads LF and CRLF on every system); only the render folder in it is written as a Windows path. REAPER writes into that folder through the prefix's drive, which is the same folder seen from here, so the renders are read back from here (`.wav` in any case). `renders.paths` says `windows` and `renders.path_map` lists the maps. A template for any Wine prefix, the songs reachable through `Z:`:

  ```sh
  enth rpp audition song.rpp lead.patch.json --fx 2 --start 174.31 --end 180.66 --wine --out clips \
      --reaper-command 'WINEPREFIX=/path/to/prefix wine "C:\Program Files\REAPER (x64)\reaper.exe" -nosplash -newinst -renderproject {project}'
  ```

  A Wine manager that keeps its prefixes for you has its own command that runs a program in a prefix: the template is that command, with `-nosplash -newinst -renderproject {project}` given to REAPER as its arguments (`{project}` is replaced by the Windows path in single quotes for `sh`). Each render shows REAPER's render window for about a second; put `xvfb-run -a` in front to keep it off the screen. When REAPER writes nothing, the error says where it was told to write; a template that runs `wine` or an `.exe` without `--wine` gets the hint to add it.
- **The REAPER in use keeps its settings with `--reaper-config FILE.ini`** (lane EXC). Measured in the `rpp-audition` scenario (REAPER 7.82, its configuration in its own folder): every command-line render adds the copy it rendered to REAPER's recent-projects list (`reaper.ini`, `[Recent]`; the copy is deleted afterwards, so the list fills with dead entries and the owner's projects move down), rewrites the recent-FX list (`reaper-recentfx.ini`), counts a launch in `reaper-reginfo2.ini`, and the first one stores the render window's place (`renderproc_*`); nothing else in that folder changes, and the home folder gets only a shader cache. `--reaper-config FILE.ini` runs REAPER with `-cfgfile FILE.ini`, which makes FILE's folder REAPER's resource folder for the renders: in the scenario the REAPER folder in use stayed exactly as it was, and the renders were sample for sample the same. Keep one such folder for audition renders, holding a copy of your `reaper.ini` (it says where your plugins are; copying the plugin cache files `reaper-vstplugins64.ini` and `reaper-clap-*.ini` too skips a scan); REAPER fills it with its default resources on the first run (2358 files, 102 MB measured), so reuse it. With `--reaper-command`, write `-cfgfile {config}` in the template where REAPER's options go (`{config}` is the file's path, Windows-style with `--wine`); a template with `{config}` and no `--reaper-config`, or the other way round, is `bad_template`. `renders.config` says which file REAPER ran with.
- **What the clips were made against** (lane EXC). The output records each patch's fingerprint (the baseline's is the instance's, `fp2:`; a candidate's is counted with the parameters automation drives in the instance, as `rpp apply` would see it) and, with `--performance FILE`, the performance's: the receipt the export action writes with a time selection (`<fx-guid>.receipt.json`: its performance fingerprint, its span and the patch fingerprint it was captured with) or an `enth.perf/1` file (its fingerprint only). REAPER renders the project's own playing either way; the fingerprint is there so a later [`enth rpp check`](#are-the-clips-still-current-enth-rpp-check) can tell whether the playing changed. A receipt of another instance is refused (`other_instance`); a receipt over another span than `--start`/`--end`, or captured with another patch, is noted.
- **A receipt gives the passage** (lane DOG, 2026-12-15). With `--performance <fx-guid>.receipt.json`, `--start`, `--end` and `--fx` default to the receipt's span and instance (`--fx` still wins, and another instance is still refused), and `--pre` to the receipt's lead-in when it is longer than 0.5 s, so a note held into the span sounds from its own note-on, as in the capture, and not from a restart at the window's start. A note then says where the performance's time 0 sits in every render (the receipt's `window.start_s` less the output's `window.start_s`), and since lane ENV the field `time0_s` gives the same number (null without a receipt of this span; negative when `--pre` is shorter than the lead-in): the `target_offset_s` of an [`enth phrase`](#judging-a-patch-in-a-phrase-enth-phrase) spec, the `@START` of `enth gesture --target RENDER.wav@START`. A `--pre` shorter than the lead-in is noted (the clips and the capture then differ at the start). Measured in the `song-roundtrip` scenario: REAPER's `synth` render of a passage with a note held from 1 s before it and the CLI's render of the capture agree within 0.15 dB in every 250 ms window; with the default 0.5 s they differed by up to 3 dB over the first 2 s. Without a receipt, `--start` and `--end` are needed (`bad_span`).
- **One window.** Every render is of the same range: the span (`--start`, `--end`, project seconds) with `--pre` before it (default 0.5 s, so the window starts before the passage) and `--tail` after it (default 1.5 s: the release and the effects' tails), at most 10 s each and 60 s in all (`window`). REAPER starts each render at the window's start as playback does, so a note held across that start sounds only if REAPER chases it; give a `--start` before the passage's first note.
- **The render settings** in each copy are replaced, nothing else of the project's: the window as custom bounds, the master mix as the source, WAV 32-bit float, stereo, at `--render-rate` (default 48000), no tail, no dither, nothing added to the project, into `OUT/renders/NN-<label>-<source>/`. The project's own render settings, and the preferences REAPER keeps outside the project, are not used.

**The three sources** (`--sources`, default all three; `sources` says how each was made and what else is in it):

| Source | How the copy is rendered | Also in it (cannot be taken out this way) |
| --- | --- | --- |
| `mix` | the master mix, only the render settings changed | everything REAPER plays: other tracks, sends and buses, mutes and solos as saved, the master's FX, fader and automation |
| `track` | the instance's track **soloed** (solo, not "in place", so its sends are not heard) and every other track unsoloed; the master's FX off (`MASTER_FX 0`), its fader at 0 dB and centred, its mute and solo cleared, its volume, pan and width envelopes inactive | the track's FX, fader, pan, width and their automation; what other tracks send to it (a MIDI send is measured, audio receives are not); the folder tracks it sits in, with their FX and faders (`includes` names them); its child tracks if it is a folder |
| `synth` | as `track`, and every FX after the instance on its track bypassed in the copy (`bypassed` names them) | as `track`, without the FX after the instance: the fader and pan stay, and the FX before the instance (MIDI FX shape what it plays) |

`synth` is left out when no FX follows the instance (it would be the track, a note says). Its sends (an effect bus the track feeds) are in `mix` only. Notes say when the instance's track is muted or does not send to its parent (its `track` and `synth` renders are silent) and when other tracks are soloed (the mix plays only those, as REAPER does). **Why not REAPER's stems:** REAPER 7.82's command-line render of a project set to "stems (selected tracks)" stops at a "Nothing to render!" dialog, the project REAPER itself saved that way included (measured in the harness); a stem would be the track before the master without the folder parents. That, and anything in the live session not yet saved (it renders the saved file), would need a ReaScript in the running REAPER: render the selected track's stem there, or save a copy of the unsaved session without changing the open project's file name, dirty flag or undo history, then run the same command-line render. Not built here.

**The clips** are `enth audition`'s (one call, every source's patches side by side, labels `<patch> <source>`, `--signals` set to the source): mono, 16-bit, `--rate` (default 24000), level-matched to $-20$ LUFS unless `--no-match`; each clip says `original` (REAPER's render as it is: LUFS and peak dBFS) beside its `gain_db`. REAPER's own stereo 32-bit files stay in `renders/` (`render` in each clip) for the musician, and for `enth audition FILE@0 --side`, `--band` and the like on demand. `OUT` must be empty or new unless `--overwrite`.

**Output: `enth.rpp-audition/3`** (`enth schema rpp-audition`; version 2 since lane EXC's scheme-2 fingerprints and `host_driven`, 2026-12-15; version 3 since lane ENV the same day: `time0_s` and `played`), small on purpose: `project`, `project_unchanged`, `instance` (as `rpp list`), `span`, `window` (`start_s`, `end_s`, `pre_s`, `tail_s`), `patches` (`label`, `file`, `fingerprint`, `changes` as `enth diff` gives them, `same_as_baseline`), `sources` (`name`, `how`, `bypassed`, `includes`), `clips` (`label`, `patch`, `source`, `file`, `render`, `copy`, `original`, `gain_db`, `render_s`), `renders` (`count`, `seconds`, `reaper`, `sample_rate`, `paths`, `path_map`, `config`), `performance` (`from`, `file`, `fingerprint`, `span`, `patch_fingerprint`; null without `--performance`), `time0_s` (above), `played` (what the project plays the instance over the window, as one fingerprint: [below](#are-the-clips-still-current-enth-rpp-check)), `record`, `out`, `manifest` (`audition.json`, the clips' full description), `notes`, `hint`. No audio in it. `project` and each candidate's `file` are absolute paths; `span`, `window`, `time0_s` and `played` print exactly (other numbers to 4 significant digits). The same object, every number exact, is saved as `OUT/rpp-audition.json` (`record`): what [`enth rpp check`](#are-the-clips-still-current-enth-rpp-check) reads. **To keep a candidate**, the `hint` gives `enth rpp apply` with the baseline's fingerprint (a copy of the project), or the live "enth: apply patch" action (one undo step).

| Exit | Code | When |
| --- | --- | --- |
| 2 | `no_reaper`, `bad_template` | Neither `--reaper` nor `--reaper-command`; a template without `{project}`, or `{config}` without `--reaper-config` (or the other way round) |
| 2 | `bad_path_map`, `unmapped_path` | A `--path-map` that is not `/absolute/folder=D:\path` (or `\\server\share`); a path REAPER would be given that Windows cannot name |
| 2, 3 | `other_instance`, `bad_performance` | `--performance` is a receipt of another instance; not a receipt or a performance |
| 2 | `bad_span`, `bad_sources`, `bad_labels`, `too_many_candidates`, `bad_timeout`, `bad_rate` | A time, a source, a label (one per candidate, none `baseline`, none twice) or a value out of range; no span (neither `--start` and `--end` nor a receipt); more than three candidates |
| 2 | `not_on_a_track`, `out_exists`, `which_fx`, `unknown_fx` | `track` or `synth` for an instance in a master or take chain; `OUT` holds files, or a copy is already beside the project; which instance |
| 3 | `bad_rpp`, `no_instance`, a candidate's own codes | As `enth rpp apply` |
| 4 | `render_failed`, `render_timeout`, `write_failed`, `verify_failed` | REAPER could not be run or wrote no file (its log is named); it did not finish in time; a copy or folder cannot be written; a copy would not hold its patch |
| 5 | `file_not_found` | The project or a candidate is missing |

**Tested.** `crates/enth-cli/src/rpp_render.rs`'s unit tests on the repo's four-track starter project (only the render lines change for `mix`; the solo, the master and the bypasses for `track` and `synth`; folders, mutes and sends reported). `tests/rpp_audition.rs` runs the whole command with a stand-in renderer (a `sh` command that copies the copy it is handed and a WAV into the render folder): the copies beside the project hold the window, the master mix, the right patch and, for `track`, the solo and the master's FX off; none is left; the project's bytes are the same; a renderer that writes nothing is `render_failed` and one that hangs is ended at `--timeout` (`render_timeout`); every flag error comes before anything is written. Lane EXC added a stand-in for a Windows REAPER under Wine, which takes only Windows paths: with `--wine` it is handed `Z:\…\song.enth-audition-N.rpp`, the copy's `RENDER_FILE` is the Windows form of the render folder, and the command finds the `render.WAV` it wrote there; with `--path-map` for the scratch folder (`D:\work`) and `--reaper-config` the same, through `D:`; a template that runs `wine` without `--wine` is told to add it; a folder named `a:b` is `unmapped_path` before anything is written (`rpp_render.rs` unit-tests the map itself). The `rpp-audition` REAPER scenario ([docs/plugin.md](plugin.md#reaper-scenarios)) runs it against REAPER 7.82 itself on both formats (20 checks each, both pass): the project has the instance on track 2, fed by a MIDI send from track 1, a JS volume stage at $-6$ dB after it, a muted track holding a steady tone and a JS volume stage at $-3$ dB on the master. A candidate with the low-pass at 6 kHz instead of 400 Hz gives `track` and `mix` clips both brighter than the baseline's (the first difference's RMS relative to the RMS 3.45 times the baseline's in each); `synth` is 6.02 dB above `track` and `track` 3.01 dB above `mix` (so the bypasses and the transparent master did what `sources` says); every render is 192000 frames (4.000 s at 48 kHz) with the first note 0.5 s in, within 0.15 ms of each other; the mix is digital silence before the first note while the same project with the tone unmuted has it at $-15$ dBFS there (the muted reference does not leak); the project file's bytes are unchanged and no copy is left. REAPER takes about 1 s a render there (six in 5.9 to 6.3 s on CLAP and 6.2 to 6.7 s on VST3 over two runs; the whole command 7.9 to 8.8 s). Lane EXC added three runs to the scenario (22 checks each format, all pass): `--reaper PATH` with the command itself under Xvfb (2 renders in 2.4 s, sample for sample the template's), `--reaper-config` with a throwaway folder (the REAPER folder in use unchanged, the renders the same), and the list of what the renders wrote into REAPER's folder (above). Not tried: the owner's REAPER, a Windows REAPER under Wine itself (the paths are built and tested with the stand-in; no Wine was run), audio receives, folders and master envelopes in REAPER itself (the text edits are unit-tested), and a listener.

### Are the clips still current? (`enth rpp check`)

Lane EXC (2026-12-15), item 1 of [the Sola recreation wishlist](sola-recreation-wishlist.md#1-capture-the-selected-passage-and-its-dependencies) ("compare patch and performance independently; mark the old preview stale"). Clips take a while to judge, and the owner keeps working: a knob turned, a point of the Edge curve moved. `enth rpp check` sets an audition's record against the project as it is now and says, clip by clip, whether it still stands for it:

```sh
enth rpp audition song.rpp brighter.patch.json --fx 2 --start 174.31 --end 180.66 \
    --performance enth-exchange/{GUID}.receipt.json --reaper-command '…' --out clips   # records what the clips were made against
# … the owner moves a point of a macro curve, captures the same span again with "enth: export patch", saves …
enth rpp check clips --performance enth-exchange/{GUID}.receipt.json                     # both clips stale: performance_changed
enth rpp check clips                                                                      # the same, without the new capture (lane ENV)
enth rpp check clips --exchange enth-exchange/{GUID}.exchange.json                       # after the live "apply patch": which clip is the instance now
```

- **Stale, and why.** A clip is `stale` when what it rendered is not what would be rendered now: `patch_changed` (for the baseline, the instance's patch fingerprint now is not the one rendered; for a candidate, its file is gone or has another fingerprint, counted with the parameters automation drives now), `performance_changed` (the performance given now has another fingerprint than the one the audition recorded, or the saved project plays the instance something else over the clips' window: see `played` below), `span_changed` (that performance covers another span than the clips, to the half millisecond), `instance_missing` (the project has no such instance now). Otherwise it is `fresh`. Moving an envelope point changes the performance and not the patch fingerprint, so the clips are stale for the performance alone; turning a knob makes the baseline's clips stale and leaves the candidates' fresh (they never had the old knob).
- **What the project plays** (lane ENV, 2026-12-15, item 2 of [the wishlist](sola-recreation-wishlist.md)). The audition records `played`: one FNV-1a 64 fingerprint of what the saved project plays the instance over the window: the instance's envelopes (identifier, active, range, automation items, and the points that set its values in the window: the last before it, those inside, the first after), the MIDI items overlapping the window on its track and on the tracks that send to it (position, length, loop, mute, offset, rate, takes, events), those sends and tracks' mutes, and the tempo; with the counts (`envelopes`, `points`, `items`, `tracks`). The check computes it again from the project (`played_now`): a moved point or an edited note makes every clip stale with `performance_changed`, without a new capture and without `--performance`. Selection, editor views, GUIDs, other tracks' envelopes, audio items and points outside the window do not count. Not compared with `--exchange` (the patch then comes from the running REAPER, the project from its last save; `unchecked` says `played`).
- **What it cannot see** is said, never guessed: each clip's `unchecked` lists `performance` when the audition recorded none or none is given now, `span` for a performance file (it has no span), and `played` for a record from before lane ENV (`enth.rpp-audition/2`, still read) or with `--exchange`. Other tracks, their effects and the master are not compared, so a `track` or `mix` clip can be out of date for reasons the check does not see (a note says so).
- **The patch now** comes from the saved project (`--project`, by default the one the audition rendered; edits not saved yet are not in it) or from the record the live actions keep, `--exchange <fx-guid>.exchange.json` (`enth.exchange/2` or `/3`, as of the last export, apply, undo or change the actions recorded in the running REAPER: its `event` and `at`). After the "enth: apply patch" action wrote a candidate, `patch_now.applied` names it and its clips have `is_patch_now: true`: they are what the instance sounds like now. After Edit > Undo of that apply the action's watch has rewritten the record (`event` `undone`, the fingerprint from before): the baseline's clips are the instance's sound again. The watch follows the project only while it stays open after the apply: when the saved project is newer than the record and holds another patch, a note says the record may be behind (check with `--project`). A record written by an older action (`enth.exchange/1`, a scheme-1 fingerprint) is refused (`fingerprint_scheme`): run the export action again.
- **Exit 0 either way**; `all_fresh`, `fresh` and `stale` sum it up, and the `hint` gives the audition to run again when something is stale.

**Output: `enth.rpp-check/2`** (`enth schema rpp-check`; version 2 since lane ENV: `played_now`, and the events `undone` and `changed`): `audition`, `instance`, `patch_now` (`from`, `file`, `fingerprint`, `event`, `at`, `applied`), `performance_now` (as the audition's `performance`, or null), `played_now` (as the audition's `played`, or null), `clips` (`label`, `patch`, `source`, `file`, `state`, `why`, `unchecked`, `is_patch_now`), `fresh`, `stale`, `all_fresh`, `notes`, `hint`.

| Exit | Code | When |
| --- | --- | --- |
| 2 | `other_instance`, `fingerprint_scheme`, `usage` | A receipt or exchange record of another instance; an exchange record by an older action; `--project` with `--exchange` |
| 3 | `bad_audition`, `bad_record`, `bad_performance`, `bad_rpp` | Not an `enth.rpp-audition/2` or `/3` record (an audition before 2026-12-15 recorded nothing to check: render it again); not an exchange record; not a receipt or a performance; a project it cannot read |
| 5 | `file_not_found` | The record, the project, the exchange record or the performance is missing |

**Tested.** `tests/rpp_audition.rs` (`check_says_which_clips_are_stale_and_why`, the stand-in renderer): nothing changed gives every clip fresh (with `span` unchecked for a performance file, `performance` unchecked without one); another performance makes every clip stale for it alone; the candidate written into a copy of the project (`rpp apply`) makes the baseline's clip stale and the candidate's `is_patch_now`; the same from an `enth.exchange/2` record as the live action writes it, with `applied`; the candidate file edited makes its clip stale; a project without the instance gives `instance_missing`; REAPER's own capture as a receipt is refused for another instance, recorded for this one (its span and patch noted), and then reported `span_changed`; an older record, another instance's record, `--project` with `--exchange` and a record that is not an audition's are refused. The `capture` REAPER scenario ([docs/plugin.md](plugin.md#reaper-scenarios), both formats) runs the brief's case in REAPER 7.82: `rpp audition` of the saved project with capture 1's receipt, then one point of macro 2's envelope moved, the project saved and captured again: `rpp check` against the first project and receipt says both clips fresh, against the second says both stale with `why` exactly `performance_changed`, and the instance's patch fingerprint is the one rendered. The `patch-exchange` scenario checks the live record after an apply (`enth.exchange/3` since lane ENV, `event` `apply`, `applied` with the fingerprints written and before, `host_params`). Lane ENV added `check_sees_what_the_project_plays_without_a_capture` (on the project REAPER 7.82 saved for the `song-roundtrip` scenario): with no performance given, a point of Edge moved inside the window or one note changed makes the clip stale with `performance_changed`, a selected item does not; a version 2 record still reads (`played` unchecked); an `enth.exchange/3` record with `event` `undone` makes the baseline the instance's sound. `rpp_played.rs` unit-tests what counts (only the points around the window; selection, the editor's view and GUIDs not). In REAPER, `song-roundtrip` steps 10 and 14 ([the round trip](reaper-round-trip.md), steps 8 and 9).

### Macro moves into a REAPER project (`enth rpp automate`)

Lane ENV (2026-12-15), the last hand step of [the round trip](reaper-round-trip.md). A performance's timed macro moves (the curve `enth gesture` fits, or any `enth.perf/1` with macro moves) are written as the instance's automation envelopes: into a copy of the project, or live into the running REAPER as one undo point.

```sh
enth rpp automate song.rpp g/gesture.perf.json --performance enth-exchange/{GUID}.receipt.json --controls Edge --replace
#   writes song.enth.rpp: Edge's points over the performance's window replaced, every other line the project's
enth rpp automate song.rpp g/gesture.perf.json --at 12.5 --fx 2 --controls macro3          # no receipt: time 0 at 12.5 s
enth rpp automate song.rpp g/gesture.perf.json --performance enth-exchange/{GUID}.receipt.json --controls Edge --replace --live
#   writes enth-exchange/{guid}.automation.json; in REAPER: select the track, run "enth: write automation"
```

- **Where.** The receipt the export action wrote with the capture places the performance: its time 0 is the receipt's `window.start_s` (the span's start less the lead-in), and the range written is the performance's window, `window.start_s` to `window.start_s + dur_s` (the lead-in and the span), unless `--from` / `--to` (project seconds, inside it) narrow it. The instance is the receipt's (`--fx` must agree: `other_instance`); without a receipt, `--at TIME` and `--fx` say both.
- **Which macros.** By default every macro the performance moves; `--controls` names them (`macro1`, `1`, or the macro's name in the instance's patch). A gesture's performance also holds the macros it kept (sampled from REAPER's curves): leave those out with `--controls`, or they are written back as many short lines. Mod wheel moves are MIDI CC in REAPER's items and are not written (a note says how many). A macro that drives nothing in the instance's patch gets a note: apply the gesture's carrier patch first (`enth rpp apply` with its `played.patch.json`).
- **Exact shapes.** A performance's moves are jumps and straight glides from the previous move; each becomes one point, linear (shape 0) when the next move glides to it and square (shape 1) when the next one jumps, the last one square (the performance holds a control after its last move). REAPER plays both shapes as the engine does, so nothing is approximated (`shapes: "exact"`), and a new capture of the range reads the same moves back. Before its first move a macro sits at the patch's value, which is where the new points start.
- **Only the range changes.** An envelope's points inside `[from, to)` are replaced; without `--replace` an envelope that has points is refused (`envelope_exists`, with how many are inside). The points outside stay byte for byte, and the curve outside the range stays what it was: at the start a square point holds the old value when the new curve starts elsewhere (a line ending there, cut at its value); at the end a point carries the old curve on (its value there and the shape of its segment). Straight and square segments cut exactly; a curved one (shapes 2-5) cannot be cut without changing its shape, so an edge inside one is refused (`curved_join`: make that segment straight in REAPER, or move the edge to a point). An envelope with automation items is refused (`automation_items`). A macro with no envelope gets a new block after the instance's last envelope (or its `FXID`), identifier `INDEX:HASH` as REAPER writes it in CLAP and VST3 projects (`0:825615486` for macro 1), holding the patch's value outside the range; that changes the instance's fingerprint (the macro becomes host-driven), and the output gives the new one (`fingerprint`) for the next `enth rpp apply`.
- **Never in place by default.** As `rpp apply`: `PROJECT.enth.rpp` beside the project or `--out` (`out_exists` unless `--overwrite`; `same_file`), or `--in-place` with the old bytes in `PROJECT.rpp.enth-backup`. Before writing, the result is parsed again: every instance's patch and every line outside the written envelope blocks are the project's, the points read back are the planned ones, and the curve plays the performance inside the range and the old curve outside it (sampled at every point and between them); the file is read back after (`verified: true`).
- **Live.** `--live` writes the plan instead of a copy (`enth.rpp-automation/1`, `<guid>.automation.json` in the exchange folder: the range and each macro's new points). `scripts/reaper/enth_write_automation.lua` ("enth: write automation", loaded like the other actions) applies it to the selected instance by the same rules, computing the joins on the live envelopes (an edit made since the save is joined, not lost), after a checkpoint and inside one undo block: one Edit > Undo takes it all back. It refuses another instance's plan, an envelope with points when the plan does not say `replace`, a curved edge and automation items, before writing anything; it says what it wrote in the console and in ExtState `enth`/`automation_result`.

**Output: `enth.rpp-automate/1`** (`enth schema rpp-automate`): `project`, `performance` (`file`, `fingerprint`, `dur_s`, `receipt`), `instance` (after the write), `time0_s`, `range` (`from_s`, `to_s`, `lead_in`), `envelopes` (`control`, `name`, `routes`, `param_index`, `ident`, `created`, `moves`, `points`, `shapes`, `replaced`, `kept_before`, `kept_after`, `joins` with `edge`, `at_s`, `outside`, `inside`), `fingerprint_before`, `fingerprint`, `out`, `backup`, `plan`, `verified`, `notes`, `hint`.

| Exit | Code | When |
| --- | --- | --- |
| 2 | `which_fx`, `unknown_fx`, `other_instance`, `bad_at`, `bad_range`, `envelope_exists`, `not_a_macro`, `no_moves`, `out_exists`, `same_file`, `no_guid`, `usage` | No receipt and no `--at`; a receipt of another instance; a range outside the performance; an envelope with points and no `--replace`; a control that is not a macro or does not move; the copy exists or is the project |
| 3 | `bad_rpp`, `no_instance`, `bad_performance`, `curved_join`, `automation_items`, `no_fxid`, a performance's own codes | Not a project or receipt it reads; a range edge inside a curved segment; automation items on the envelope |
| 4 | `write_failed`, `verify_failed` | The copy cannot be written, or would not read back as planned |
| 5 | `file_not_found` | The project, the performance or the receipt is missing |

**Tested.** `crates/enth-cli/src/rpp_env.rs` (the identifiers REAPER wrote, REAPER's values on both sides of a point, moves to points, restricting, joins that keep the outside curve, a curved edge refused) and `crates/enth-cli/tests/rpp_automate.rs` on the project REAPER 7.82 saved for the `song-roundtrip` scenario and its capture's receipt: a gesture-like Edge curve over the window changes only Edge's points inside it (two lines out, six in; CRLF kept; Tide and the lead's Vowel untouched; the same fingerprint), the points read the way the capture reads them give the gesture's moves back, `--at` gives the same copy, a narrower range keeps more; a macro with no envelope gets one (new fingerprint, read back as its moves); `--live` writes the plan and no project; `--in-place` keeps the backup; every guard refuses before anything is written. In REAPER: the `song-roundtrip` scenario, steps 15 and 16 (step 11 of [the round trip](reaper-round-trip.md), with its numbers): the points REAPER reads from the copy are the ones written, REAPER's render of the copy is `enth render` of the gesture's performance (by level and by brightness), a new capture gives the moves back, and the live action writes the same points as one undo point that one undo takes back.

## A spectrum from a sound (`enth spectrum`)

Lane SNP (2026-12-14), for [the Sola wishlist](sola-recreation-wishlist.md)'s item 4: the hidden [`spectrum`](dsp/spectrum.md) oscillator plays two lists of 24 harmonic levels, and this command reads such a list from a moment of a sound. Two snapshots fill A and B; one lane on `morph` carries the gesture between them.

```sh
enth spectrum lead.wav@0.15                         # the start: harmonics, noise, the list, the op for spectrum1.a
enth spectrum lead.wav@3.6 --into spectrum1.b       # the end, for B
enth apply p.patch.json --set 'spectrum1.a=-2 -6.7 0 -17 -25.7 -30 -34 -38' --set 'spectrum1.b=0 -6 -13 0 -15.3 -26.7 -31.9 -36'
enth spectrum lead.wav@1:02.5 --note A3 --window 120ms --tolerance 35ct   # a given pitch, a short window, wider tolerance
enth spectrum glass.wav@0 --partials --decay-at 0.5   # an inharmonic sound as a partials bank: ratios, levels, decays
```

**The window.** `FILE@START` as `enth audition` takes it (seconds, `1:02.5`, `500ms`; the decoder reads WAV, AIFF, FLAC, Ogg Vorbis and MP3, from the window's first frame where the format seeks), `--window` long (20 ms to 4 s, 250 ms by default), the mean of the channels. Harmonics stay apart from about 8 periods of the pitch (a note says when the window is shorter, with the length that would do); shorter windows follow a moving sound more closely.

**The pitch.** `--note` or `--hz` (20 Hz to 4 kHz) when given, else YIN's median over the window, else the harmonic series that best explains the spectral peaks; either way refined through the harmonics that track it (never by more than the tolerance). When YIN and the peaks disagree, the reading whose harmonics explain more of the peaks' power is taken (`pitch.yin_hz` and `pitch.peaks_hz` show both). When YIN's harmonics are a sparse series without a fundamental (what inharmonic partials give against a low pitch, the glass below), the sound is read against its lowest strong peak instead (`pitch.from` = `lowest_peak`, with a reason).

**The harmonics.** Each `k` from 1 to 24 is the strongest peak of a Blackman-Harris spectrum (4 terms, side lobes at $-92$ dB, zero-padded 4 times) within `--tolerance` cents of $k f_0$ (1 to 100, 20 by default), its frequency refined on the window's own DFT in f64 and its level read there. `status` is `tracks` (in the list), `off_pitch` (the nearest peak sits outside the tolerance but within three times it: an inharmonic partial, another sound or a detuned layer; left off the list, with a note naming the `--tolerance` that would keep it), `below_noise` (less than 10 dB over the noise per bin, or more than 80 dB under the loudest) or `above_band` (over $\min(0.45 f_s, 20\,\text{kHz})$). Levels are dB against the loudest harmonic that tracks, so the list starts at its loudest at 0 dB, as `spectrum` normalises anyway; `listed` rounds to 0.1 dB and writes `off` from $-60$ dB, `spectrum`'s floor.

**The noise.** Beside each harmonic, `noise_db` is the noise in a band one harmonic spacing wide around $k f_0$, on the harmonics' scale: the bins within one and a half spacings, away from every harmonic's and peak's main lobe, read as a mean (median / ln 2; a noise spectrum's bins are exponentially distributed). `noise.level_db` is the loudest band's, `noise.hnr_db` the harmonics' power over the noise's in their bands. The list never carries the noise: a breath stays a separate layer (a `noise` module with its own envelope or lane).

**The peaks.** Every local maximum 20 dB over the local floor (a 20th-percentile curve over sixth-octave bands) and within 80 dB of the strongest, placed on the grid of $f_0$ (harmonics 1 to 24, or higher: `beyond_share`) or off it (`off_grid` with each peak's ratio to $f_0$ and level). The off-grid peaks are searched for a second harmonic series (`other_series`).

**Confidence.** `high` when there is nothing to say; `medium` with a reason to know; `low` when the reading is weak, the reasons first. The reasons: no harmonic tracks; inharmonic (two or more strong partials off the grid that form no series of their own: a spectrum cannot hold them, a partial bank can); **"the strongest apparent match could come from a different instrument"** (a second series holding 5 % or more of the peak power, named with its note); power off the grid (10 % or more); power above harmonic 24; the pitch re-read; YIN and the peaks disagreeing; no period heard; an unsteady pitch (a glide or vibrato inside the window); noisy (under 15 dB HNR); too few periods; clipped samples.

**A partial bank (`--partials [ID]`, 2026-12-15).** For a sound whose partials are not harmonics (a glass, a bell, a bar), the window's strongest spectral peaks (the same peaks as above, at most 16, in rising frequency) become the bank of a hidden [`partials`](dsp/partials.md) module (`partials1` unless `ID` names another): each one's **ratio** to the pitch (the snapshot's; give `--hz` or `--note` to read against a pitch of your own), its **level**, and its **decay**: the same peak read again in a second window as long at `--decay-at` (0.5 s after the start by default), its fall over the gap giving the time to fall 60 dB (`decay`: `t60`; `holds` under 0.1 dB of fall; `gone` when it is under the second window's floor, `t60_s` then an upper bound; `unread` without a second window). Each level is put back to the window's start (`onset_db`: the window reads a decaying partial weighted by the window, and that weighting of the measured fall is divided back out), so a bank started at the window's start sounds as the sound did there; `window_db` is the level in the window as read. The lists round ratios to 1/10000, levels to 0.1 dB and decays to 3 figures; a ratio outside 0.25 to 32 is left out with a note. Two partials closer than the window resolves (about 4 bins: 16 Hz with 250 ms, 4 Hz with 1 s) read as one, and its decay is the beat's: give a longer `--window`. If the default second window runs past the end of the file, there are no decays (a note says so); a `--decay-at` past the end is `past_the_end`. Measured: a rendered glass bank (ratios 1 to 9.38, decays 6 to 0.8 s) reads back to the same three lists at C4 and G5; on a synthetic glass the onset levels within 0.05 dB and T60s within 0.2 % (`crates/enth-analysis/src/snapshot/bank.rs`, `crates/enth-cli/tests/partials.rs`). **Into a `modal` resonator** (2026-12-15, lane RES): an `ID` with the `modal` prefix (`--partials modal1`) names lane RES's hidden [`modal`](dsp/modal.md) voice effect instead, whose lists are `partials`' own; only the hint's add op changes (`{"add": "modal", "id": "modal1"}`). Struck, the bank rings back with the same ratios and decays; its levels follow the strike's spectrum (`crates/enth-cli/tests/modal.rs`).

**Output: `enth.spectrum/1`** (`enth schema spectrum`): `source` (`file`, `decoded`, `sample_rate`, `start_s`, `window_s`, `view`), `pitch` (`f0_hz`, `note`, `cents_dev`, `from`, `yin_hz`, `peaks_hz`, `stability`, `periods`), `tolerance_ct`, `harmonics` (24: `k`, `expected_hz`, `hz`, `cents_off`, `status`, `level_db`, `noise_db`, `listed`), `list` (the levels as `spectrum1.a` takes them, trailing offs dropped), `into`, `op` (`{"set": "spectrum1.a", "to": "<list>"}`, ready for `enth apply --ops`), `set` (the same as `--set` text), `noise` (`level_db`, `hnr_db`, `method`), `peaks` (`count`, `grid_share`, `beyond_share`, `off_grid_share`, `off_grid`, `other_series`), `confidence` (`level`, `reasons`), with `--partials` a `partials` object (`into`, `f0_hz`, `decay_at_s`, `partials`: each `hz`, `ratio`, `window_db`, `onset_db`, `decay`, `t60_s`; `dropped`, `ratios`, `levels`, `decays`, `ops`, `set`, `method`), `notes`, `hint`. The table view (`--format table`, a terminal's default) prints the same. The measurement is `enth_analysis::snapshot` (f64, `libm`, the scalar FFT path): the same numbers for the same file on every platform.

**Measured** (`crates/enth-analysis/src/snapshot/tests.rs`, `crates/enth-cli/tests/spectrum_snapshot.rs`). A rendered `spectrum` with 20 harmonics set between 0 and $-55$ dB reads back with the same list at C3 and G4 (worst level error 0.0000 dB after rounding, 0.001 dB before; the pitch within 0.001 cents). Sixteen saw-like harmonics at 220 Hz under white noise: every harmonic within 0.1 dB where it stands 30 dB over the noise and within 0.5 dB below that; the noise per band within 2 dB, $+0.10$ dB on average; above harmonic 16 the list ends. A wine glass (ratios 1, 2.32, 4.25, 6.63, 9.38 on C5): `low`, "inharmonic", the list `0`, the four other ratios in `off_grid` within 0.001. A C3 tone mixed with an F#4 tone: C3 read, F#4 named as the different instrument.

| Exit | Code | When |
| --- | --- | --- |
| 2 | `bad_start`, `bad_window`, `bad_note`, `bad_tolerance`, `bad_into`, `bad_decay_at` | A start, window, note, frequency, tolerance or target that is not a value in range (`--into` takes `spectrumN.a` or `spectrumN.b`, or a `pad`'s `padN.a` or `padN.b`, `--partials` a module id), or a `--decay-at` not after the start |
| 3 | `unknown_format`, `bad_file`, `past_the_end` | A file the decoder cannot read, or a window that does not fit inside it (the message gives the file's length) |
| 4 | `silent_window`, `no_pitch` | Nothing sounds in the window; no pitch found (`--note` or `--hz` gives one) |
| 5 | `file_not_found` | The file is missing or unreadable |

## Gestures from moments (`enth gesture`)

Lane MOM (2026-12-15), item 4 of [the Sola wishlist](sola-recreation-wishlist.md#4-turn-a-few-audible-moments-into-editable-automation). A sound that changes inside a note (a vowel that closes, a breath that comes and goes) is a patch plus a gesture: where a few controls sit over time. `enth gesture` turns a target and a few marked moments into that gesture, in a form a musician can edit. With a `spectrum` oscillator, [`enth spectrum`](#a-spectrum-from-a-sound-enth-spectrum) sets its A and B from the target's first and last moments; `enth gesture` then draws the morph (and anything else allowed) between them.

```sh
enth gesture voice.patch.json --target lead.wav@12.4 --perf phrase.perf.json \
    --controls Vowel,Breath --at '0.5=open vowel,1.2=closing,1.9=air,2.4' --out g    # marked moments
enth gesture voice.patch.json --target lead.wav --auto 4 --out g                    # moments picked, with why
enth gesture voice.patch.json --target ref.patch.json --target-perf drawn.perf.json \
    --controls macro1,filter1.cutoff --pin macro1@1.2=0.3 --max-points 6 --max-loss 0.02
```

**Inputs.** The patch (never written). The performance (`--perf`, or a WAV's own `enth render` chunk, or the default for a patch target): its notes, timing and tuning are never changed. The target: a sound file's window (`FILE@START`, any format `enth audition` reads, resampled to 48 kHz, the performance's length) or a patch played with `--target-perf` (default: the performance itself, its moves included). The controls (`--controls`): macros by number (`macro1`, `1`) or name (`Vowel`), and continuous parameters by address (`filter1.cutoff`); by default every macro with a route. A macro the performance already moves is refused (`control_has_moves`) unless `--replace`; when the performance is the target file's own, those moves are the gesture being fitted and are left out with a note. The moments: `--at` (times as `0.4`, `1.2s`, `800ms`, each with an optional `=label`), else `--auto N` (default 4).

**The fit** (`enth_solver::gesture`, the solver's public CMA-ES with its own driver: see "the missing hook" below). Frames are the moments, the pins and a grid at most `--hop` (50 ms) apart over the notes. Each frame judges one window (`--window`, 120 ms) with the **window metric** `window-logmel-l1/1`: metric v1's log-mel spectra (FFT 2048, 1024, 512; 64 bands) on the window alone, without loudness normalisation (a breath that grows is part of the gesture), every cell floored 60 dB below the target window's loudest (without the floor a breath fading to nothing outweighed every audible difference). A candidate is the patch with the controls held at one setting, played from the start to the window's end (a render cut there is the whole render's prefix, a test pins it). The moments are fitted first, in time order, each from the one before: a coarse grid, CMA-ES and a compass search inside `--budget` (48) renders. The grid frames follow outwards from them, each from its neighbour, with the line between the moments and the nearer moment's setting as more starts, by a compass search inside `--frame-budget` (12): one step up and down per control in one batch, widened on a gain, halved on none, with a parabolic step at the end. A control the window hardly hears (a morph under a breath) is where CMA-ES with a dozen renders went astray; the compass follows it. Then each frame tries its neighbours' settings until nothing changes. Pins (`--pin macro1@1.2=0.3`, a parameter in its units: `--pin filter1.cutoff@0.8=900`) fix a control at a time and the others fit around it. Deterministic: frames in a fixed order, CMA-ES seeded from `--seed` and the frame, batches evaluated on the pool and returned by index; the same bytes for any `--workers` (tested with 1 and 3).

**Simplification.** Per control, a greedy Ramer-Douglas-Peucker on the dense curve (vertical error, the farthest point first over the whole curve, the ends and pins kept) until every dense point is within `--tolerance` (3 % of the control's range: a macro's knob, a parameter's normalised range) or the control has `--max-points`. With `--max-loss D` the simplified curves are played and, while a window's judged distance exceeds the dense curves' by more than `D`, the point a curve misses most near that window is added back (`loss.refined`, `loss.within`). Each control prints its `points` (time, `macro_value` 0-1, `real` per destination in its units, `shape` `hold` for the first and `linear` after, the moment's `label`, `pinned`) and its three largest `deviations` from the dense fit (time, `off_pct`, both values in real units).

**Played and measured.** The command renders the performance three times: the patch unmoved, the dense curves (a move at every frame) and the simplified ones, as the moves it writes. `distances` gives the window metric's mean over the frames for each, and the static fit's (`fit`), with the window whose distance grew most. `loss.descriptors` names, per descriptor of the target window (`level`, `centroid` in octaves, `harmonic N` of the sounding note in dB, only those standing 10 dB above the noise beside them, `between harmonics` for breath and noise), the largest growth of `|version - target|` from dense to simplified, where, and the means; `loss.windows` the windows that grew most and the descriptors behind each. `lanes` is how many points the player keeps (controls x points).

**The forms.** `forms.perf.perf_json` is the performance with the new moves merged, printed exactly: per control a jump at 0 to the first point, then a ramp to each point; every other control's moves (the mod wheel, other macros) exactly as they were (`kept` lists them). A parameter reaches the performance through a **carrier**: the lowest macro no route starts at and the performance does not move gets a new route to it over exactly the range the curve sweeps, the parameter's base at the bottom of it and the macro named after it (`forms.perf.ops`, for `enth apply`; nothing existing changes). `forms.mseg` proposes one one-shot MSEG per control (a macro's: routed to the macro's destinations at its depths, the macro's knob set to 0; a parameter's: over its sweep), at most 16 points, `fits` `yes` when every note's stretch of the curve stays within twice the tolerance of the first note's (an MSEG restarts with each note), `no` when not (use the moves), `unknown` with one note. `--out DIR` writes `gesture.perf.json`, `dense.perf.json`, `dense.wav`, `simplified.wav`, a patch target's `target.wav`, `played.patch.json` and `carrier.ops.json` with a carrier, `mseg.ops.json`; `audition` is then the `enth audition` command for the target window, the dense fit and the simplified result. `rerun` is the `--at` (and `--pin`) that repeat the fit: edit a moment's time there to shift it. `--full` adds every frame and every window.

**Output: `enth.gesture/1`** (`enth schema gesture`): `patch`, `target` (`kind`, `source`, `start_s`, `perf_from`), `perf`, `settings`, `moments` (`time_s`, `label`, `picked`, `why`, `values`, `distance`), `controls`, `distances` (`unmoved`, `fit`, `dense`, `simplified`, `worst_growth`, `worst_growth_at_s`), `loss`, `lanes`, `forms`, `kept`, `renders`, `rerun`, `audition`, `wrote`, `frames` (`--full`), `hint`.

| Exit | Code | When |
| --- | --- | --- |
| 2 | `bad_tolerance`, `bad_max_points`, `bad_max_loss`, `bad_window`, `bad_hop`, `bad_budget`, `bad_auto`, `bad_at`, `bad_pin`, `bad_start`, `bad_workers` | A flag out of range, a moment or pin outside the performance or not a control |
| 2 | `perf_required` | A sound file without `--perf` and without its own chunk (or a window not from its start) |
| 2 | `target_perf_for_file`, `control_has_moves` | `--target-perf` with a file; a fitted macro the performance moves, without `--replace` |
| 3 | `no_controls`, `unknown_control`, `not_continuous`, `duplicate_control` | No macro routes anywhere; a control the patch lacks; an enum, toggle or integer |
| 3 | `past_the_end`, `unknown_format`, `bad_file`, the patch codes | The target or patch cannot be read |
| 4 | `render_failed`, `write_failed`, `gesture_failed` | A render or a file failed |
| 5 | `file_not_found` | A file is missing |

**The pass test** (`crates/enth-cli/tests/gesture.rs`, `pass_test_*`, ignored: `cargo test -p enth-cli --test gesture -- --ignored --nocapture` prints the numbers). A hidden `spectrum` oscillator whose A spectrum has harmonic 3 and B harmonic 4 (`0 -6 0 off -12 -14` against `0 -6 off 0 -12 -14`), macro 1 on its morph, macro 2 on a white noise's level (30 %), the mod wheel closing a 6 kHz low-pass by 15 %. The target moves the morph along a curve drawn with 10 points (harmonic 3 fades while 4 emerges, with turns) and the breath along one of 8 points timed otherwise; the performance moves the mod wheel to 0.5 at 0.2 s. The command gets the same patch, macros 1 and 2 and four moments, defaults otherwise (52 frames, 1089 renders, about 3 s on 4 threads):

| | C3 | G4 |
| --- | --- | --- |
| morph off the drawn curve, median / p90 / max (% of 0-100 %) | 0.92 / 3.18 / 10.35 | 1.09 / 2.58 / 10.35 |
| breath off the drawn curve, median / p90 / max (noise level %) | 0.39 / 1.10 / 1.77 | 0.44 / 1.25 / 2.15 |
| points: drawn, dense, simplified (morph + breath) | 10 + 8, 52 + 52, 16 + 14 | 10 + 8, 52 + 52, 18 + 15 |
| distance: unmoved, fit, dense, simplified | 1.832, 0.083, 0.050, 0.060 | 1.628, 0.072, 0.046, 0.052 |
| worst window growth | 0.052 at 1.05 s | 0.044 at 1.05 s |
| largest descriptor losses | between harmonics +0.48 dB (0.21 s), harmonic 4 +0.33 dB, harmonic 3 +0.29 dB | harmonic 4 +0.56 dB (0.21 s), between harmonics +0.44 dB, harmonic 3 +0.29 dB |

The mod wheel's move is in the merged performance unchanged (0.2 s, 0.5). The largest morph errors sit at the last moment (2.4 s, where the breath fades towards the note-off) and in the first window (the onset). With `--max-loss 0.02` the C3 case keeps 42 points and the simplified distance (0.047) is below the dense one (0.050): the simplification smooths the fit's jitter. **The interaction case** (`pass_test_interaction`): the morph and a low-pass cutoff (400 Hz, a macro adding 25 % of its range) both shift the balance of harmonics 3 and 4, moved along curves timed differently. Given the morph alone, the fit cannot explain the target: morph error median 12.8 %, p90 30.0 %, distance 0.110 (unmoved 0.208). Given both (the cutoff as a parameter, so through a carrier): morph median 0.18 %, p90 2.2 %, max 11.1 % (where both move at once, about 1.2 s); cutoff median 0.016 octave (19 cents), p90 0.098 octave, max 0.25 octave; distance 0.0036, 12 points in all. Nobody has listened to any of it.

Choices and limits, so nobody has to rediscover them:

- **The missing hook.** The match search (`search_with`) moves parameters only: `FreeSet` (`search/free.rs`) has no axis for a macro (`Op::SetMacro`), and every frame here judges another window. With a macro axis in `FreeSet` and a per-window `Objective`, the anchors could use `search_with` itself. Until then `enth_solver::gesture` drives `Cmaes` directly and evaluates through `FrameObjective`, the per-frame form of `Objective`.
- **Each candidate renders from the start.** The engine cannot start from a saved state, so a frame at 10 s renders 10 s; a long phrase costs about its length squared. A snapshot-and-resume hook in `enth-render` would make it linear.
- **A static setting per window.** A frame's fit holds the controls still across its window; a control that moves fast inside 120 ms is fitted to its middle, and the played dense curve (`distances.dense`) is usually closer than the static fits (`distances.fit`). A path-dependent sound (a long reverb tail, a delay's echoes of the gesture) is fitted less well.
- **One note at a time for the descriptors.** `harmonic N` needs one sounding note; a chord's windows report level, centroid and the metric only.
- **REAPER envelopes** are written by `enth rpp automate` (lane ENV, 2026-12-15): the gesture's `gesture.perf.json` with the capture's receipt, `--controls` naming the fitted macros (the kept ones are sampled REAPER curves), into a copy or live as one undo point ([Macro moves into a REAPER project](#macro-moves-into-a-reaper-project-enth-rpp-automate)). A carrier's ops are applied to the instance's patch first (`enth rpp apply`); the mod wheel stays MIDI CC in its item.

## A record of listening decisions (`enth journal`)

Lane JRN (2026-12-15), the wishlist's "repeated sessions". An audition ends with a choice, and the reason ("more edge in the gap, less under the singer") is lost when the session ends. `enth journal` keeps it in one local file that nothing else in the CLI reads or needs; it is optional and holds no personal field (the reason and tags are the listener's own words), and it makes no network request.

```sh
# after: enth audition v1.patch.json v2.patch.json ref.wav --note A2 --out clips
enth journal add --from clips --prefer "B: v2.patch.json" --reason "more edge in the gap, less under the singer" --tag edge,gap
# or by hand: the take chosen and the ones it beat, as patch and sound files joined by commas
enth journal add --prefer v2.patch.json,v2.wav --reject v1.patch.json,v1.wav --reason "less mud" \
     --file take.wav --start 2:42 --len 4 --performance p.perf.json
enth journal list --tag edge                  # newest first; --patch fp2:… | FILE, --project, --file, --text, --limit, --full
enth journal find --patch v3.patch.json       # "what did we decide about this patch before?" (fingerprint)
enth journal find --file take.wav --start 2:44 --len 2   # … about this passage (overlap in seconds)
enth journal show j-0123456789                # whole, with each file's state: ok, changed, missing
enth journal forget j-0123456789 --reason "wrong take"
```

**The file** is `enth-journal.jsonl` in the current folder (beside the project for `add --project` or an `enth rpp audition` manifest, which names one; a read with `--project` falls back to the one beside it), or `--journal FILE`. Each line is one record: a decision (`enth.journal-entry/1`) or a withdrawal (`enth.journal-withdraw/1`). A line is appended under an exclusive file lock in one write (two writers do not interleave; a line torn by a crashed writer is closed before the next one). Nothing is rewritten: `forget` appends a withdrawal, `list` hides the entry (`--withdrawn` shows it). A line that cannot be read, or one of a newer schema, is skipped and reported (`damaged`, and on stderr); a file an entry names that is gone is `missing` in `show`, never an error. Recorded paths are relative to the journal's folder when under it, else absolute, so a project folder with its journal moves as one.

**What an entry holds.** The preferred take and the rejected ones, each a label, a patch (file and `fp2:` fingerprint) and its clips (file and a content hash); the reason; sorted tags; the passage (project or file, start, length); the performance's fingerprint; the manifest it came from; an id (`j-` and ten hex digits of the entry's own FNV-1a 64) and the time (UTC; `--at` sets it for scripts and tests). Fingerprints are taken by the command, never typed: a patch's is `enth rpp`'s definition over its text (the same `fp2:` an `enth rpp audition` records for a candidate), a performance's is the receipt's `fingerprints.perf` or the performance file's (`fnv1a64:`), a clip's is FNV-1a 64 of its bytes. From an `enth.audition/2` manifest, each clip is a take (a `reference` clip is the target and is not recorded as rejected unless named; the first sound-file clip gives the passage); from an `enth.rpp-audition/2` or `/3` one, each patch is a take with its clips, `--prefer` takes a patch label or a clip label, and the passage is the span asked for, with the audition's performance. Flags override what the manifest gave.

**`find`** matches a patch fingerprint (whole, or its first 8 digits or more) against the preferred and the rejected patches (`patch preferred: v2`, `patch rejected: v1`), a performance fingerprint (`same performance`), and a passage in the same project or file whose seconds overlap `--start`/`--len` (`excerpt overlaps 2 s`; without a window, any passage of that file). Newest first, withdrawn entries left out.

| Exit | Codes | Meaning |
| --- | --- | --- |
| 2 | `no_choice`, `empty_reason`, `bad_tag`, `bad_at`, `bad_time`, `bad_excerpt`, `same_take`, `nothing_to_find`, `bad_limit`, `duplicate_entry`, `already_withdrawn` | Something to say first, a malformed flag, or nothing to do |
| 3 | `unknown_label`, `unknown_entry`, `bad_manifest`, the patch codes | A label or id the manifest or journal lacks; a manifest or patch that cannot be read |
| 4 | `write_failed` | The journal cannot be written |
| 5 | `file_not_found` | A journal, patch or clip given by hand is missing |

Left out on purpose: scores or ranking, any sync, a database, and a field for who listened (the file is the listener's). Nothing has been listened to for this lane: it records what a listener says, it does not judge it.
## Judging a patch in a phrase (`enth phrase`)

Lane PHR (2026-12-15), item 3 of [the Sola recreation wishlist](sola-recreation-wishlist.md#3-make-the-search-follow-a-phrase-and-ignore-unrelated-sounds). `enth compare` and `enth match` hear one note against a clean target. In a song the bass plays a phrase (several chords, bends, a scoop) under a singer, hiss and drums. `enth phrase` judges a patch over several windows of that phrase, listening only where the instrument lives, and says how far to trust each reading:

```sh
enth phrase judge v7.patch.json --spec phrase.json                   # compact: a distance, words and flags per window
enth phrase judge v7.patch.json --spec phrase.json --full --listen z # every number, and clips of each window's focus
enth phrase rank a.patch.json b.patch.json v7.patch.json --spec phrase.json   # best first, why each loses
enth phrase refine v7.patch.json --spec phrase.json --free filter1,env2 --protect filter1.drive --out v8.patch.json
```

**The spec** (`enth.phrase-spec/1`, `enth schema phrase-spec`; paths relative to its folder; `--target`, `--offset`, `--perf` and `--reference` win):

```json
{"target": "song.flac", "target_offset_s": 174.31, "target_signal": "mix",
 "perf": "bass.perf.json", "reference": "v7.patch.json",
 "focus": {"kind": "partials", "band": [40, 6000], "width_cents": 60},
 "windows": [{"name": "scoop", "start_s": 0, "end_s": 1.9, "weight": 2},
             {"name": "under-the-voice", "start_s": 2, "end_s": 3.4, "focus": {"band": [40, 900]}},
             {"name": "low-end", "start_s": 3.5, "end_s": 4.9, "role": "protect", "focus": {"kind": "band", "band": [30, 160]}}]}
```

- **Windows** (1 to 16): spans of the performance, `reward` (closer to the target is better; `weight`, default 1) or `protect` (stay within `bound_db`, default 1.5, and `level_bound_db`, default 1, of the **reference**, the current patch, rendered the same way). Performance time 0 sits `target_offset_s` into the target.
- **Renders.** Each patch is rendered once over the performance, cut at the last window's end (48 kHz, the performance's tempo and seed), and cut into the windows, so a held note and a release tail are what the phrase plays there. The target is read once (any format `create` reads; resampled to 48 kHz by `enth audition`'s resampler; a mono file is both channels).
- **The focus**, per window field by field over the spec's: `channel` `mid` (default) or `side`; `band` (default 30 to 16000 Hz); `kind` `partials` (the default when the performance has notes or a `contour` is given) or `band`. Partials follow every harmonic (up to `max_harmonic`, default 40) of every sounding note: its key, cents, own curve and the bend, `transpose_st` added, followed `tail_s` (default 0.3) after its note-off; or an explicit `contour` (`[{"time_s", "hz"}]`). Each partial's band is `width_cents` wide (default 60), but never wider than half the way to the nearest other partial of any sounding note (a chord leaves room between its notes), never narrower than four FFT bins, and widened by where a bending partial travels while the frame looks. The FFT has about 8 bins between the closest two partials (2048 to 16384 samples, hop a quarter); a band focus reads 2048.

**The reading** (`crate::judge`, pure functions; [dsp/match.md](dsp/match.md#the-phrase-objective) has the formulas). Per frame and partial, a cell: its energy above the median level of the bins between the harmonics around it (the partial's own energy). A target cell is scored when its partial stands 6 dB above that level (**supported**) or nothing at all is there (**quiet**, 50 dB under the window's strongest partial); a cell where something else fills the band (**masked**) or another harmonic family's partial lands (**ambiguous**) is left out: nobody can tell which source made it. The **distance** (`phrase-partials-db/1`; a band focus: third-octave cells, `phrase-band-db/1`) is the mean absolute dB difference over the scored cells after each side is scaled to the same total, so gain alone changes nothing: "on average its partials are 2.8 dB off the target's". 0 is identical; a silent candidate is 40.

**What it says besides the distance:**

- **Evidence** (reward windows with partials): the share of the band's energy on the partials' bands against the share they cover (what noise would put there), and the share of partials that stand out, in words: `strong`, `fair` or `weak` ("weak evidence: …; about what noise would put there, so this window's distance says little about the instrument").
- **Another source**: a second harmonic family searched for between the partials in each frame (harmonic contrast over 12 partials; its fundamental is the median over the frames, an estimate), kept when it is there in a fifth of the frames and holds 1 % of the band. "another source may dominate here" when more than half the band's energy lies between the played partials, or the family's share is within 3 dB of the partials' (the partials' share is an upper bound, it holds whatever lands on them; the family's a lower bound). The words name its fundamental and how many partials it shares (left out of the distance).
- **Collisions** (`--full`): partials (or bands) the target has and the patch lacks by 10 dB (`missing`), and the reverse (`extra`), level-matched, at most five each.
- **Guards**: `louder` (the scored partials over 3 dB louder than the target's, and 1.5 dB over the reference's when there is one); `gain_only` (every reward distance within 0.05 dB of the reference's, the level 1.5 dB away: the reference's sound, louder or softer); `notes_changed` (its partials sit over 20 cents from the performance, the median over partials of each peak within ±150 cents refined by a parabola, or it gained or lost an octave under; relative to the reference's when there is one); `drowns` (partials only: with its partials matched to the target's level, it puts 3 dB more energy between the partials than the whole target has there over the window, and 3 dB more than the reference does: it would cover what else plays; a faithful copy stays at or under 0 dB); `silent`; `protect_broken`. `notes_changed`, `drowns`, `silent` and `protect_broken` **reject** (`verdict` `rejected`); `louder` and `gain_only` **flag** (`flagged`).
- **Score**: the weighted mean of the reward distances plus 4 per dB a protect window passes its bounds; lower is better.

**The ear zoom.** `judge --listen DIR` writes per window `DIR/NN-<window>/`: the target (a protect window: the reference) as it is, the same through the focus, and the patch through the focus (a short-time mask that keeps only the partials' bands, or the band filter), as `enth audition` clips (mono 16-bit 24 kHz, level-matched, with `audition.json`). `--full` gives each window's `enth audition` command for the target and the patch side by side in the focus's band and channel (`--band`, `--side`); `enth audition` itself is unchanged. Nobody has listened to these clips yet.

**Rank.** Not rejected before rejected, then by score (to 0.01 dB, a flagged one after an unflagged one of the same score), then in the order given. Each candidate after the first gets `loses`: every guard that fires with its number, the reward windows where it is farther than the first, a higher protect penalty, "no better than the reference". `best_per_window` names each window's closest candidate that no guard rejects there: an attack and a ring-out can disagree.

**Refine.** `enth_solver::search::search_with` (the solver's public API; its files are untouched) with this judge as the `Objective`: each candidate renders the phrase once and scores `score` plus the guards' penalty (half a point per cent past 20 the notes move, 10 for a sub-octave, 2 per dB of drowning plus 2, 40 for silence). Never moved: the performance; `--protect` (addresses or module ids); a parameter a macro drives (`macro (macro1 drives it)`: moving it changes what the macro means; macros and routes are structure, never searched); tuning (`semi`, `fine`) unless named by address in `--free`. `pinned` lists each with why. The reference defaults to the start. The result is the same for any `--workers` (the renders run on the pool and come back by index); `--max-seconds` makes it depend on the machine.

**Outputs.** `enth.phrase-judge/1`: `patch`, `target` (`file`, `offset_s`, `signal`, `decoded`), `perf` (`source`, `notes`, `dur_s`, `pitch_from`), `reference`, `windows` (`name`, `role`, `start_s`, `end_s`, `distance`, `reference_distance`, `level_db`, `evidence`, `another_source`, `other_source`, `flags`, `protect` with `bound_db`, `level_bound_db`, `ok`, `penalty`; `listen` with `--listen`; `detail` with `--full`: `focus`, `frames`, `cells`, `scored`, `ambiguous`, `evidence`, `other` with `family`, `guards`, `missing`, `extra`, `audition`), `overall` (`score`, `reward`, `penalty`, `verdict`, `flags`), `reference_score`, `listen`, `notes`, `hint`. `enth.phrase-rank/1`: `windows` (their focus, evidence and other-source words), `reference_score`, `ranking` (`rank`, `patch`, `overall`, `distances`, `loses`, `windows` with `--full`), `best_per_window`. `enth.phrase-refine/1`: `start`, `reference`, `free` (`free` as `enth match` says it, `pinned`), `settings`, `stop`, `renders`, `runs`, `objective`, `start_objective`, `score`, `start_score`, `windows` (`before`, `after`, `protect`, `flags`), `changes`, `ops` (exact), `wrote`, `trace`.

| Exit | Code | When |
| --- | --- | --- |
| 2 | `bad_spec` | The spec is not an `enth.phrase-spec/1` object, or a window, focus or contour is out of range (the message names it) |
| 2 | `perf_required`, `target_required`, `reference_required` | No performance; no target; a protect window and no reference |
| 2 | `too_many_candidates`, `bad_free`, `bad_protect`, `bad_budget`, `bad_stop_at`, `bad_seconds`, `bad_workers`, `bad_perf` | More than 32 candidates; a refine flag out of range |
| 3 | `past_the_end`, the decoder's codes, the patch codes | The target ends before the last window; a target or patch that does not load |
| 4 | `render_failed`, `write_failed`, the solver's codes | A render, the clips or `--out` cannot be made |
| 5 | `file_not_found` | The spec, target, performance, a patch or the reference is missing |

**Tested** on a synthetic mix (`tests/phrase.rs`; nothing fetched): an enth bass line (power chords at 78/117, 104.6/156.7 and 89.5/134.2 Hz with a scoop and a fall) plus a formant-shaped "singer" with its own pitch and vibrato, hiss bursts at 4 to 10 kHz and a drum hit (a noise click, a 120 Hz ring). Moving saw energy on the bass harmonics ranks first and well ahead of a dull sine with the hiss copied; gain only is flagged, a +45 cent detune and a noise layer are rejected; the window under the loud singer warns and names a family near 196 Hz; a refine of a dull start improves the reward window while the protect window stays inside its bound, the same for 1 and 3 workers; the drum's attack and ring-out pick different candidates. Not tried on Sola or any real mix.

Choices, so nobody has to rediscover them:

- **A sibling command, not `compare` flags.** The objects differ in kind (windows, evidence, guards); `enth compare` and `enth match` keep their shapes. The judge lives beside `listen/` in the CLI (layer 8); no core crate changed.
- **Level-matched distances, the level as a guard.** A mix's bass sits at whatever level the mix gives it; matching the scored energy first means the distance hears timbre and movement, and `level_db` with `louder`/`gain_only` keeps the gain visible.
- **Masked and ambiguous cells are left out, not guessed.** Separating sources is out of scope; the judge says how much it could not hear (`scored` against `cells`, the evidence words).

## Three typical workflows

**Text goal** ("make a warm evolving pad"):

1. `enth guide` once; `enth modules` if needed.
2. LLM writes expectations: `envelope.attack_ms > 300, spectrum.centroid_hz < 1500, stereo.width > 0.5, modulation.filter_sweep != null`.
3. `enth new --template pad_2osc`, then `enth step` with ops + `--expect` until `pass: true` or the render budget runs out.
4. `enth explain` to describe what it built.

**Reference sound** ("make this"):

1. `enth describe target.wav` → LLM picks a template and structure.
2. `enth step` with ops for the coarse moves, then `enth compare p.patch.json --target target.wav` for the distance and the descriptors that differ (`ours is brighter than the target`); repeat until the differences are small.
3. `enth match --target target.wav --start p.patch.json --free <params> --out p2.patch.json` to fine-tune only the parameters the LLM freed; `--stop-at 0.005` ends it at a close match.

**Recording to patch** ("make a patch that sounds like this recording"): `enth create --target kick.wav --out kick.patch.json --record run.json` gives K candidates and the closest as a patch; `enth render kick.patch.json --perf "$(jq -c .played run.json)"` plays it the way it was made; `enth compare` against the recording says which descriptors differ, and `enth match --start kick.patch.json` fine-tunes (the section above has the commands). If `intake.warnings` or `intake.perf` read the wrong note or hold, rerun with `--note` or `--hold`.

**Recreate challenge** ("get as close to the game's target as you can"): `enth challenge new --level 2` gives a code; `enth compare p.patch.json --code <code>` scores a patch and exits 1 until it passes; `enth suggest p.patch.json --code <code> --level 1` (then 2, 3, 4) is the hint button; `enth match --target <code> --level 2` lets the optimiser have a go at the first two categories.

**Edit** ("less clicky, a bit brighter"):

1. `enth describe` before → LLM picks ops → `enth step` → `enth diff` on the descriptors.

## Evaluating the CLI like a product

`content/agent-evals/` holds text goals (each with an expectation list) and, from R1, reference sounds (rendered from hidden patches and from real recordings). 2026-10-19: P1a ships the harness and the 10 starter text goals, because G1 needs them; R1 grows the set to about 30 goals and about 30 reference sounds. `cargo xtask agent-eval` runs an agent against them and records:

| Metric | Why |
| --- | --- |
| Solve rate (all expectations pass / score ≥ threshold) | Does the loop work? |
| Renders used per solve | Is the feedback informative? |
| Tokens per solve | Are outputs compact? |
| Invalid-command rate | Are the CLI and its errors learnable? |

These numbers are the regression test for CLI changes, following Anthropic's advice to evaluate tools with real agent transcripts ([Writing effective tools for agents, Sep 2025](https://www.anthropic.com/engineering/writing-tools-for-agents)).

**Protocol** (2026-10-19, from the Phase 0 agent-loop probe and risk #8 of the plan-risks report; it is the G1 gate in [roadmap.md](roadmap.md#p1--minimal-synth--cli-v0-46-weeks)):

- When the expectation list is given, the loop is easy: in the probe three fresh agents (Claude Sonnet 5.5) passed 15 of 15 goals on a 10-parameter toy synth in 1–7 renders each, and a mechanical hint follower passed 4 of 5. So a solve rate on given lists measures whether descriptors and hints are consistent, not whether the sound matches the words. 2026-10-19, P1a research: part of that 15 of 15 was a descriptor bug. Re-judged with beat-corrected descriptors, 13 of the 15 final patches pass and 3 of those 13 pass within noise; and a mechanical follower using multi-parameter hints passes 5 of 5 goals in one hint step each.
- **Given lists:** each text goal comes with its expectation list. 3 runs per goal; report the median renders, tokens and cost, and record the model name and the date.
- **A blind listen:** you judge whether the final sounds match their text, without seeing the numbers; G1 needs at least 7 of 10.
- **Agent-written lists:** a second, harder track where the agent writes its own expectations from the brief. Reported separately, not gated at G1. Both are scored: does the agent's own list pass (self-consistency), and does the hidden designer list pass (the real score).
- `cargo xtask agent-eval` runs nightly or on demand, **never as a merge gate**: it needs API access, costs money and is not deterministic.
- **The lesson track** (R2, lane EV3): `cargo xtask agent-eval lesson` has the agent complete whole lessons of the basics pack through `enth lesson` and the patch CLI, in the same harness, with its own wrapper mode (cost units, `--reveal` refused), a per-step judge and a scripted `follower` floor that costs nothing ([agent-evals.md](agent-evals.md#the-lesson-track-r2-lane-ev3)). Paid runs of it need the owner's approval too.

### The harness (P1a, lane E)

Goals live one per file in `content/agent-evals/goals/<id>.toml`, so reviews and diffs stay small:

```toml
schema = "enth.agent-eval/1"
id = "pluck-bright-short"
difficulty = 1                       # 1..5
brief = "a short bright pluck"       # the only text the agent gets on the self-written track
perf = { notes = [{ note = "A3", vel = 100, on_s = 0.0, off_s = 1.5 }], dur_s = 2.0 }
template = "init"                    # the starting patch (templates are part of the product)
expect = "envelope.attack_ms < 10, spectrum.centroid_hz > 2kHz, envelope.sustain_db < -30, envelope.duration_ms < 800, pitch.note ~ A3"
budget = { renders = 20, turns = 60, usd = 1.0 }
```

From eval version 4 (S2a, lane EV5) a goal may be schema `enth.agent-eval/2`, which is `/1` plus an optional `requires = ["wt x2", "wt -> wt.pm", "lfo.sync = on", ...]`: what the final patch must be made of (kinds, routes, parameter values), because the descriptors cannot tell an FM growl from a filtered saw. The judge applies it beside `enth check` ([agent-evals.md](agent-evals.md#requires-the-judge-checks-how-the-patch-is-built)); `/1` goals load unchanged.

The prompt templates (`prompts/given.md`, `prompts/self.md`) are versioned; changing one is an eval-version change. Committed results are summaries only (`results/<date>-<model>.json`); transcripts, patches and WAVs go to `target/agent-eval/` and stay out of git.

`cargo xtask agent-eval [--track given|self|both] [--goals …] [--trials 3] [--model …] [--runner claude-code] [--max-usd 20] [--jobs 1]` runs each trial in an empty temp dir whose only tool is a wrapper named `enth`. The wrapper logs every call and refuses the 21st render. It drives headless Claude Code:

```bash
claude --bare -p "$(render prompt)" --output-format stream-json --verbose --model <id> \
  --max-turns 60 --max-budget-usd 1.00 --tools "Bash,Read" --allowedTools "Bash(enth *)" "Read" \
  --permission-mode dontAsk --no-session-persistence
```

The judge is `enth check <the agent's patch> --perf <goal perf> --expect <goal list>` (exit 0 is solved; a `/2` goal also needs its `requires` to hold, read with `enth get`), and it also records whether the patch came from `enth` rather than hand-written JSON. `--bare` needs an API key; on a subscription, drop it and set the `CLAUDE_CODE_DISABLE_*` variables and a clean `CLAUDE_CONFIG_DIR`, so personal Claude Code instructions stay out of the agent's context. Claude Code has no seed or temperature flag, so runs are not reproducible: that is why there are 3 trials.

Per goal and track it records the solve rate over 3 trials (pass@3 and pass^3), median and maximum renders, tokens and cost (`total_cost_usd` is a client-side estimate), the invalid-command rate (exit 2 or 3 calls over all calls), wall time and the final margins, with the model id, Claude Code version, enth git hash and eval version in the header. For the blind listen it picks one passing trial per goal (a seeded choice, median renders), loudness-matches the 10 WAVs to −23 LUFS, shuffles the names and shows only the brief; `agent-eval listen` is run by the owner. Estimated cost: about $0.14 per trial on Sonnet 5.5, so about $9 for 10 goals × 3 trials × 2 tracks (an estimate; the first run measures it).

## Why CLI first, MCP later

- A local CLI is versatile: agents, humans, shell scripts and other programs can all call it, and it embeds anywhere.
- In one 2026 benchmark the CLI used far fewer tokens than an equivalent MCP server on the same tasks; another found them roughly equal ([research.md](research.md#6-agents-cli-vs-mcp)). The difference depends on how many tool schemas an MCP server loads.
- If a chat client without a shell needs it, a ~30-line MCP server can shell out to the same commands.
