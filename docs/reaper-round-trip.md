# Start here: an agent that can hear audio, a song in REAPER, and enth

This is the page to read first if you are an agent that can listen to audio and you help a musician with a song in
REAPER. It walks the round trip as it is today: from a time selection in the song, through starting patches,
judging and refining offline, a macro curve fitted to what you hear, the candidates heard in the song, to one patch
and one curve written back with the musician's last change intact, and a record of what was chosen. Each step is one
or two commands with trimmed real output and a link to its reference section in [agent-cli.md](agent-cli.md).

**How this was run (2026-12-15, lane DOC).** The release CLI built from main `38a3632c`. The REAPER steps ran inside
the repository's headless harness, the `song-roundtrip` scenario (`cargo xtask reaper-test --release --scenario
song-roundtrip`; [plugin.md](plugin.md#reaper-scenarios)): native REAPER 7.82 on Linux under `xvfb-run`, on the
harness's own copy, both formats, 63 of 63 checks each. Every other command was then run again by hand on copies of
that scenario's files. Steps marked **(REAPER)** ran only inside the scenario.

> **What was tested, and what not.** Tested: one project the scenario builds from synthesised material: a bass with
> no items, fed by a MIDI send, with two automated macros (Edge, Tide) and a JS gain stage and saturator after it; a
> lead on the hidden `glottis` into `vocal`; a synthesised "singer" and drums; a JS limiter on the master. **Nobody
> has listened to any clip of this walk.** Not tried by anyone: a Windows REAPER under Wine (`--wine` is tested only
> with a stand-in renderer), the owner's REAPER or projects, real recordings.

> **What is new since this page was first written** (lane DOG's walk, earlier on 2026-12-15):
> - `enth gesture` fits causally by default (lane GFD); `--fit held` is the old default.
> - Every judge, rank and refine score carries `guard_penalty` and `objective` (refine's number), so they agree
>   (lane GFD).
> - `enth phrase refine --macro NAME` turns a macro's knob (lane GFT); `--macro-base` moves the base of a
>   parameter a macro drives (lane JDG); `--bounds constraints` keeps the guards as bounds (lane GFT).
> - `enth rpp check` notices the musician's later edits without a new capture, and the exchange record follows an
>   undo (lane ENV).
> - `enth rpp automate` writes a fitted curve into the project as macro envelopes, offline or live (lane ENV).
> - `enth journal` keeps the listening decisions (lane JRN).
> - Seven starting patches in `content/starters/` (lane PST).
> - The judge reads a target that went through a saturator, and knows where each module's pitch comes from (lanes
>   JDG, JDT); hidden kinds and audio assets for voices, resonators, pads, strings, attacks and grains (see
>   [the status of every wish](sola-recreation-wishlist.md#status-2026-12-15)).

## 0. Orient, and start from a starter

```sh
enth guide                       # the workflow (one page); --topic listen covers audition, perf, rpp, gesture, journal
enth audition content/starters/bent-bass.patch.json --perf content/starters/bent-bass.perf.json --out clips/bent-bass
# one clip, "A: bent-bass.patch.json", -25.04 LUFS as rendered, +4.99 dB to -20 LUFS
enth get content/starters/bent-bass.patch.json routes
# "macro1 -> dist1.drive" 0dB to 28.8dB, "macro4 -> filter1.cutoff" ...: what each macro moves, and how far
```

The seven starters (`bell-glass`, `bent-bass`, `choir-pad`, `mallet`, `morph-lead`, `plucked-string`, `sung-lead`)
each come with a performance that moves their macros; see [content/starters/README.md](../content/starters/README.md).

## 1. Capture the passage (REAPER)

In REAPER, select the passage (1.5-6.0 s), select the bass track and run "enth: export patch". The console says:

```text
enth: exported enth-exchange/{guid}.patch.json (CLAP)
  fingerprint fp2:aa9818e4afa405cd
  edit or replace that file, then run 'enth: apply patch'
enth: captured 1.500-6.000 s
  performance enth-exchange/{guid}.perf.json
  receipt enth-exchange/{guid}.receipt.json
```

The receipt names both note sources (`own`, `send 1 -> 2`), the lead-in (1.0 s: the note held into the span replays
from its note-on), both macro curves, and the two JS effects after the instance as `fx_after`: 4 notes, 466 macro
moves, 3 bends. Reference: [the passage an instance played](agent-cli.md#the-passage-an-instance-played-enth-perf-from-reaper).

## 2. What the project holds, and the passage offline

```sh
enth rpp list song.rpp       # bass fp2:aa9818e4afa405cd, host_driven macro1, macro2; lead fp2:68bc24c2cb576b32
enth render enth-exchange/{guid}.patch.json --perf enth-exchange/{guid}.perf.json --out passage.wav   # 5.5 s
```

## 3. The song as REAPER plays it (REAPER)

```sh
enth rpp audition song.rpp --performance enth-exchange/{guid}.receipt.json \
    --reaper-command 'xvfb-run -a reaper -nosplash -newinst -renderproject {project}' --out target
# window 0.5-7.5 s (pre 1.0 s = the lead-in), time0_s 0; note: "the performance's time 0 (0.5 s in the project,
# 1 s before the span) is 0 s into every render: give it to enth phrase as target_offset_s, or to enth gesture as
# --target RENDER.wav@0"
```

REAPER's `synth` render and `passage.wav` agree to a median of 0.000 dB over 22 windows of 250 ms (largest 0.152 dB).
The `mix` render, `target/renders/03-baseline-mix/render.wav`, is the target below. Reference:
[a passage rendered by REAPER](agent-cli.md#a-passage-rendered-by-reaper-enth-rpp-audition).

## 4. The patch and two candidates

```sh
enth rpp export song.rpp --fx {GUID} --out bass.patch.json        # fp2:aa9818e4afa405cd, as in the receipt
enth apply bass.patch.json --set filter1.drive=2dB --set master.level=-4dB --out edge.patch.json
# filter1.drive 0dB -> 2dB, master.level -6dB -> -4dB
enth apply bass.patch.json --set master.level=0dB --out loud.patch.json
```

## 5. Judged against the mix, with the patch as the reference

```json
{"schema": "enth.phrase-spec/1", "target": "target/renders/03-baseline-mix/render.wav", "target_offset_s": 0,
 "target_signal": "mix", "perf": "enth-exchange/{guid}.perf.json", "reference": "bass.patch.json",
 "windows": [{"name": "held-bend", "start_s": 1.0, "end_s": 2.5}, {"name": "g2-a2", "start_s": 2.7, "end_s": 4.7},
             {"name": "low-end", "start_s": 1.0, "end_s": 5.5, "role": "protect", "focus": {"kind": "band", "band": [30, 120]}}]}
```

```sh
enth phrase judge edge.patch.json --spec phrase.json
# score 1.727 (objective 1.727), the reference's 1.831; held-bend 2.104, g2-a2 1.35, low-end (protect) 0.6019
enth phrase rank loud.patch.json edge.patch.json --spec phrase.json
# 1. edge 1.727 "ok"; 2. loud 21.83 "rejected", flags gain_only, protect_broken, guard_penalty 10, objective 31.83
```

The reference is the musician's current patch, rendered the same way: the protect window must stay within its
bounds of it, `gain_only` and `notes_changed` are judged against it, and `reference_score` is its own score (the
number a candidate has to beat). Reference: [judging a patch in a phrase](agent-cli.md#judging-a-patch-in-a-phrase-enth-phrase).

## 6. Refine, and turn a macro's knob

```sh
enth phrase refine edge.patch.json --spec phrase.json --free filter1,osc1.level,osc2.level --out refined.patch.json
# 1.727 -> 1.673 in 200 renders (1.6 s); filter1.cutoff pinned: "macro (macro1 drives it)"
enth phrase refine edge.patch.json --spec phrase.json --free filter1 --macro Edge
# exit 2 macro_has_moves: "the performance moves macro1 at 0 s, before the last window ends at 5.5 s"
enth phrase refine edge.patch.json --spec phrase.json --free filter1,osc1.level,osc2.level --macro-base filter1.cutoff
# 1.687; "macro1 (Edge) now sweeps filter1.cutoff 339.2Hz -> 5.376kHz (was 300Hz -> 4.755kHz)"
```

Here both macros are automated, so `--macro` refuses them: the performance, not the knob, sets them there. On a
starter whose Tone macro the performance leaves alone, against a synthesised target (the same starter rendered with
Tone at 0.9):

```sh
enth phrase refine bent-bass.patch.json --spec starter.json --free filter1.resonance --macro Tone --budget 60
# 3.082 -> 0.07716 in 60 renders (4.6 s); macros: Tone 0.4 -> 0.8938
```

## 7. A macro curve fitted to the bass as REAPER plays it

```sh
enth gesture refined.patch.json --target target/renders/02-baseline-track/render.wav@0 \
    --perf enth-exchange/{guid}.perf.json --controls Edge --replace --out g
# fit "causal"; distance 0.9727 unmoved -> 0.2991 dense, 0.3016 simplified; "1 lane, 12 points to keep (the dense
# fit had 110)"; macro2's 462 moves kept; 3741 renders of 442 s of audio in 3.8 s
```

`g/gesture.perf.json` is the performance with the fitted Edge curve in place of the captured one. Reference:
[gestures](agent-cli.md#gestures-from-moments-enth-gesture).

## 8. Heard in the song (REAPER)

```sh
enth rpp audition song.rpp edge.patch.json loud.patch.json refined.patch.json --labels edge,loud,refined \
    --performance enth-exchange/{guid}.receipt.json --reaper-command '…' --out clips
# 12 renders in 13.1 s; the gain-only candidate is +6.00 LU over the baseline dry, +4.08 on its track, +1.80 in the mix
enth rpp check clips --performance enth-exchange/{guid}.receipt.json        # fresh 12, stale 0
```

## 9. The musician's last change, seen without a new capture

Meanwhile the musician moves one point of the Edge curve (0.7 to 0.55 at 4 s) and saves. Then:

```sh
enth rpp check clips
# all 12 clips stale, why ["performance_changed"]; note: "the project plays the instance something else over
# 0.5-7.5 s than at the audition (its envelopes, the MIDI reaching it or the tempo there)"
enth rpp check clips --performance enth-exchange/{guid}.receipt.json        # after a new capture: the same
```

The audition recorded what the saved project plays the instance over the window (`played`), and the check reads it
again from the project, so it needs no new capture. Without `--performance` it also notes that the playing was
checked from the saved project alone (until lane FIX, 2026-12-15, that note said the playing was not checked, which
the next note and the clips contradicted). Reference:
[are the clips still current?](agent-cli.md#are-the-clips-still-current-enth-rpp-check)

## 10. Kept

```sh
enth rpp apply song.rpp edge.patch.json --fx {GUID} --fingerprint fp2:aa9818e4afa405cd
# song.enth.rpp, verified, fp2:aa9818e4afa405cd -> fp2:2ec6916bcce711d5; note: "automation on 0:825615486,
# 1:825615487 keeps playing over the new patch"
```

**(REAPER)** Reopened, the instance holds `fp2:2ec6916bcce711d5` and the moved point is still at 0.55. Live instead:
put `edge.patch.json` in place of `enth-exchange/{guid}.patch.json` and run "enth: apply patch": one undo point;
one undo restores `fp2:aa9818e4afa405cd` with the curve untouched, and `enth rpp check clips --exchange
enth-exchange/{guid}.exchange.json` then names the baseline clips as the instance's sound.

## 11. The fitted curve into the project

```sh
enth rpp automate song.rpp g/gesture.perf.json --performance enth-exchange/{guid}.receipt.json
# exit 2 envelope_exists: "macro1 already has an envelope with 4 point(s) in song.rpp, 2 of them inside the range"
enth rpp automate song.rpp g/gesture.perf.json --performance enth-exchange/{guid}.receipt.json --controls Edge --replace
# verified; range 0.5-6.0 s; Edge: 13 moves as 15 points (2 replaced, 1 kept before, 1 after); joins at 0.5 s
# (0.2 outside, 0.336 inside) and 6.0 s (0.35 outside, 0.528 inside); the fingerprint stays fp2:aa9818e4afa405cd
```

**(REAPER)** Opened, Edge holds the 17 points the file has (difference 0) and everything else is as built; REAPER's
render of the copy is `enth render` of `g/gesture.perf.json` to a median of 0.000 dB per 250 ms (largest 0.151 dB).
`--live` writes a plan that "enth: write automation" writes as one undo point. Reference:
[macro moves into a REAPER project](agent-cli.md#macro-moves-into-a-reaper-project-enth-rpp-automate).

## 12. What was chosen, for next time

```sh
enth journal add --from clips --prefer "edge mix" --reject "loud mix" --reason "more edge in the gap" --tag edge
# recorded j-…; the passage (song-clap.rpp, 1.5 s, 4.5 s), the performance fnv1a64:1c325b150369a4f6, each take's
# patch fp2: and clip hashes
enth journal find --patch fp2:2ec6916bcce711d5 --project song.rpp
# the entry, why: ["patch preferred: edge mix", "same project or file"]
```

The journal is `enth-journal.jsonl` beside the project the clips name, so a read gives `--project` (or `--journal
FILE`). Looking up by the patch file instead (`--patch edge.patch.json`) finds the same entry since lane FIX
(2026-12-15): the entry keeps which of the instance's parameters its automation drives (`host_params`, here macros 1
and 2), and the lookup takes the file's fingerprint with them left out, as the audition did. Before, it took the
file's own fingerprint and found nothing. Reference:
[a record of listening decisions](agent-cli.md#a-record-of-listening-decisions-enth-journal).

## The lead, the short way (REAPER)

`enth rpp export --fx {LEAD-GUID}`, `enth render` of its capture (REAPER's render within 0.005 dB per 250 ms, median
0.001), `enth apply lead.patch.json --set glottis1.rd=0.6 --set vocal1.resonance=70`, `enth rpp audition` of it with
the lead's receipt (4 clips), and `enth rpp apply` on the copy: `fp2:68bc24c2cb576b32 -> fp2:ca6b7f6af5e4f077`.

## Timing

This laptop, release CLI, CLAP, from the scenario's run of 2026-12-15 (VST3 within 2 s of each); the hand runs gave
the same within 0.6 s. REAPER's renders dominate.

| Step | Time |
| --- | --- |
| `rpp audition`, 3 candidates x synth, track, mix (12 renders) | 13.8 s |
| `rpp audition`, the lead: track and mix | 4.8 s |
| `rpp audition`, the baseline: synth, track, mix | 3.5 s |
| `gesture`, one macro on a 5.5 s passage (causal) | 3.3 s |
| `phrase refine`, 200 renders | 1.3 s |
| `phrase judge` / `rank` (2 patches) | 0.14 / 0.14 s |
| `render` of the lead's capture / the bass's | 0.13 / 0.05 s |
| `rpp list`, `export`, `apply`, `automate`, `check`, `enth apply` | under 0.01 s each |

Earlier figures (lane DOG's first walk, and the reruns by lanes JDG, ENV and GFD) are in this page's git history and
in the wishlist's dated notes.

## REAPER in a sandbox (Wine, Bottles, Flatpak)

A REAPER that runs in a sandbox (a Windows REAPER under Wine or Bottles, or a Flatpak build) reads only the folders
exposed to it, and sees them under its own drive letters (`Z:` is Wine's view of `/`; a Flatpak or a bottle may expose
less). This section comes from one user's report, not from a test: the project's automated tests cover a native Linux
REAPER only.

1. **Install the scripts where that REAPER can open them.** `enth rpp scripts --to DIR` writes the five files (the
   three actions and `enth_exchange.lua`, `enth_capture.lua`); give it a folder the sandboxed REAPER can browse to in
   its "Load ReaScript" dialog, and load the three actions from there. Keep all five together: each action loads its
   helpers from its own folder, so a copy of one action without the helpers fails when it starts. A source checkout
   outside the sandbox's view is not readable from inside it; the report that led to this section copied the five
   files into a Windows temporary folder inside the prefix, and that worked.
2. **Both sides must see the exchange folder.** The scripts write `<fx-guid>.patch.json`, `.exchange.json`,
   `.capture.json`, `.perf.json` and `.receipt.json` into the exchange folder: the ExtState `enth`/`exchange_dir` if
   set, else `enth-exchange` beside the saved project, else `enth-exchange` in REAPER's resource folder. The CLI then
   reads those files by the paths you give it (`--performance enth-exchange/{guid}.receipt.json`, `enth render
   enth-exchange/{guid}.patch.json`, `enth rpp apply`'s candidate, which you put in the folder for "enth: apply
   patch"). So that folder must be one both REAPER (by its own path, such as `C:\users\me\Temp\enth-exchange`) and
   the shell running `enth` (by its path, such as the prefix's `drive_c/users/me/Temp/enth-exchange`) can open.
   Easiest: keep the project and its exchange folder inside the prefix, or set the ExtState to a folder both can
   reach. After an export, check that the file is there from the CLI's side before going on.
3. **The CLI the export action runs.** With a time selection the export action runs `enth perf from-reaper` through
   `reaper.ExecProcess`, from inside the sandbox; the ExtState `enth`/`cli` must name an `enth` that the sandbox can
   run, or leave it unset and run the command it prints yourself from outside.
4. **The plugin is the Windows build inside that prefix.** A Windows REAPER loads Windows plugins: install the Windows
   `enth.vst3` or `enth.clap` into the prefix, not the Linux one.

If an older `enth` binary is on the path, the patch may hold a module it does not know and fail with `unknown_kind`;
the hint names the binary's engine version. Rebuild or reinstall `enth` and run again.

The other way round is the common one here: a Linux CLI rebuilt daily writes a patch with a module the Windows plugin
in the prefix does not know yet. "enth: apply patch" then says `enth: not applied: the plugin could not load the
patch … (unknown_kind: …); it plays its init patch now … Edit > Undo ('enth: apply patch') brings the old patch
back`, and the plugin's window shows `Not loaded: …` where the preset name goes, with editing off until you load a
preset or undo. Do the Edit > Undo, then install the plugin from the same build as the CLI.

5. **`enth rpp automate --live` and the ExtState folder.** The CLI writes the plan beside the project unless
   `--exchange-dir` says otherwise, and "enth: write automation" reads the folder the ExtState names first. With the
   ExtState set (step 2), give `--exchange-dir` that folder (by the CLI's path to it). The CLI's note says where it
   wrote and how the action looks; the action names the plan file it used, how old it is and the performance it came
   from, and names a plan for the instance it found in another folder and did not use.

### When a live action says no (lane FXA, 2026-12-15)

- **`stale fingerprint: the instance's patch changed in REAPER … since the export or apply the agent's patch was made
  from`.** You changed the sound after the export or after the last apply (a knob, an undo, another apply). Nothing
  was written. Run "enth: export patch" again and have the agent rebuild its patch from that new export; then apply.
  (Until lane FXA, an apply after another apply compared the instance with itself and could write over your change.)
- **`not applied: the plugin could not load the patch`.** See above: Edit > Undo, then the same build for plugin
  and CLI.
- **`refused: plan … was made for the instance's patch …`** ("enth: write automation"). The patch changed since the
  project was saved for the plan: save the project and run `enth rpp automate … --live` again. A plan the action
  wrote is renamed `<guid>.automation.done.json`; running the action again says the plan was used, instead of writing
  the same moves twice.
- **Stopping the watch.** After an apply the action keeps the exchange record up to date while the project is open
  (it reads the instance twice after each change, and only decodes it when it changed). To stop it, run "enth: apply
  patch" again with no new patch in the folder: it says `nothing to apply … stopped watching the instance`.

## Where the pieces do not fit yet

- **The exchange record follows an undo only while the project stays open after the apply.** Once REAPER or the
  project is closed, nothing follows the instance until the next export or apply. The stale check no longer depends
  on it: the record's `base` stays the last export's or apply's.
- **An enth inside an FX container** is not one the actions pick (they take the focused enth window or the first
  enth on the selected track's top level), and the CLI reads it but refuses to write to it (`in_container`). REAPER
  keeps the envelopes of a plugin inside a container on the container (REAPER 7.82's own save:
  `crates/enth-cli/tests/data/reaper-7.82-container-clap.rpp`). Move enth out of the container to use these tools.
- **`rpp check` reads what plays from the saved project.** An edit not yet saved is not in `played`.
- **Refine does not move what a macro drives**, and `--macro` refuses a macro the performance moves: use
  `--macro-base` for the first and `enth gesture` for the second.
- **The two bugs above** (step 9's contradictory note, step 12's file fingerprint).
- **Nobody has listened.** Every "closer" on this page is a distance.
