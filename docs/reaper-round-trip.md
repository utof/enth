# A round trip through REAPER: from a time selection to a kept patch

Lane DOG (2026-12-15) walked the whole path a musician's agent takes, with released commands only: a passage selected
in a REAPER project, captured, judged and refined offline, heard in the song, and one patch applied back with the
musician's last change intact. The `song-roundtrip` REAPER scenario ([docs/plugin.md](plugin.md#reaper-scenarios))
runs every step below in this order, on both formats, and checks each result. Outputs here are real, trimmed, from
that scenario (CLAP, release CLI).

**What this was tried on, and what not.** Native REAPER 7.82 on Linux, headless under `xvfb-run`, on the harness's
own copy, with a project the scenario builds: a bass instance with no items fed by a MIDI send (a held note bent
from before the selection, two automated macros, a JS gain stage and a JS saturator after it), a lead instance on
the hidden `glottis` into `vocal` with its own items and macro curve, a "singer" and a drum track from synthesised
audio, and a JS limiter on the master. Not tried: a Windows REAPER under Wine, the owner's projects, real
recordings, and listening: nobody has heard any clip of this walk.

## The path

**1. Capture.** In REAPER, select the passage (1.5-6.0 s), select the bass track, run "enth: export patch". The
console says:

```text
enth: exported enth-exchange/{guid}.patch.json (CLAP)
  fingerprint fp2:aa9818e4afa405cd
enth: captured 1.500-6.000 s
  performance enth-exchange/{guid}.perf.json
  receipt enth-exchange/{guid}.receipt.json
```

The receipt names both note sources (`own`, `send 1 -> 2`), the lead-in (1.0 s: the E2 held into the span replays
from its own note-on), both macro curves, and the two JS effects after the instance as `fx_after` (a render of the
patch does not pass through them). See [the passage an instance played](agent-cli.md#the-passage-an-instance-played-enth-perf-from-reaper).

**2. What the project holds, and the passage offline.**

```sh
enth rpp list song.rpp                     # bass fp2:aa9818e4afa405cd, host_driven macro1, macro2; lead fp2:68bc24c2cb576b32
enth render enth-exchange/{guid}.patch.json --perf enth-exchange/{guid}.perf.json --out passage.wav   # 0.06 s
```

**3. The song as REAPER plays it, from the receipt.** The receipt gives the instance, the span and the lead-in, so
the window starts where the performance does:

```sh
enth rpp audition song.rpp --performance enth-exchange/{guid}.receipt.json \
    --reaper-command 'xvfb-run -a reaper -nosplash -newinst -renderproject {project}' --out target
# window 0.5-7.5 s (pre 1.0 s = the lead-in); note: "the performance's time 0 (0.5 s in the project, 1 s before the
# span) is 0 s into every render: give it to enth phrase as target_offset_s, or to enth gesture as --target RENDER.wav@0"
# time0_s: 0 (the same number as a field, lane ENV)
```

REAPER's `synth` render and `passage.wav` agree to 0.000 dB (median of 22 windows of 250 ms; largest 0.15 dB). The
`mix` render (`target/renders/03-baseline-mix/render.wav`) is the target below.

**4. The patch and two candidates.** One with more edge on the harmonics (the filter's drive, its level kept), one
that only plays louder:

```sh
enth rpp export song.rpp --fx {GUID} --out bass.patch.json          # fp2:aa9818e4afa405cd, as in the receipt
enth apply bass.patch.json --set filter1.drive=2dB --set master.level=-4dB --out edge.patch.json
enth apply bass.patch.json --set master.level=0dB --out loud.patch.json
```

**5. Judged against the mix over windows from the capture** (the performance's notes: the held, bent E2 from the
span's start, G2 to A2; the low end protected over the whole span):

```json
{"schema": "enth.phrase-spec/1", "target": "target/renders/03-baseline-mix/render.wav", "target_offset_s": 0,
 "target_signal": "mix", "perf": "enth-exchange/{guid}.perf.json", "reference": "bass.patch.json",
 "windows": [{"name": "held-bend", "start_s": 1.0, "end_s": 2.5}, {"name": "g2-a2", "start_s": 2.7, "end_s": 4.7},
             {"name": "low-end", "start_s": 1.0, "end_s": 5.5, "role": "protect", "focus": {"kind": "band", "band": [30, 120]}}]}
```

```sh
enth phrase judge edge.patch.json --spec phrase.json      # 1.727 against the baseline's 1.831
enth phrase rank loud.patch.json edge.patch.json --spec phrase.json
# edge first; loud: flags gain_only, protect_broken (rejected)
enth phrase refine edge.patch.json --spec phrase.json --free filter1,osc1.level,osc2.level --out refined.patch.json
# 1.727 -> 1.673 in 200 renders; filter1.cutoff pinned: "macro (macro1 drives it)"
```

The figures are lane JDG's rerun of this walk's files (December 15, 2026). Lane DOG's run, with the judge before
lane JDG, read 1.693 against 1.739 and refined 1.693 -> 1.633 in 1.9 s; the judge now leaves the family that
follows the notes out of the floors and scores more of each window. Adding `--macro-base filter1.cutoff` to the
refine moved the cutoff's base 300 Hz -> 339.2 Hz (Edge then sweeps 339.2 Hz to 5.376 kHz, was 300 Hz to 4.755 kHz)
and reached 1.687, no better on the same budget of 200 renders.

The edge candidate keeps its own spec's protect window: its low end is 0.83 dB above the dry bass's (the bound is
1 dB; distance 0.60), because the 2 dB of drive before the low-pass takes level off the low end and the 2 dB more
master gives it back. Lane GFD measured it and the scenario now checks it (every protect window kept, its level and
bound in the check's line). The 3.56 dB under the bound reported against "the walk's edge" came from lane JDG's
synthetic stand-in for it (4 dB of drive with the master trimmed to -7 dB, the wrong way), not from this walk; the
stand-in now makes up the level (-3.5 dB, 0.06 dB under the dry bass) and a test pins both.

**6. A macro curve fitted to the bass as REAPER plays it** (its track render), merged into the performance:

```sh
enth gesture refined.patch.json --target target/renders/02-baseline-track/render.wav@0 \
    --perf enth-exchange/{guid}.perf.json --controls Edge --replace --out g
# distance 0.973 unmoved -> 0.302; 1 lane, 12 points to keep (the dense fit had 110); macro2's 462 moves kept
enth phrase judge refined.patch.json --spec phrase.json --perf g/gesture.perf.json
```

The fit is the causal one, `enth gesture`'s default since lane GFD (December 15, 2026): 0.299 dense, 0.302
simplified, 12 points, 3,741 renders of 442 s of audio. With `--fit held`, the default before, the same files gave
0.299 and 0.302 with 8 points (2,178 renders of 3,570 s), so on this passage the two fits are as close and the causal
one keeps more points. Lane ENV's run read the held fit's numbers with lane JDG's judge; with the judge before it,
lane DOG's run read 0.947 -> 0.287.

**7. Heard in the song.** The baseline and three candidates as the synth, its track and the mix, at matched level,
with REAPER's own level beside each:

```sh
enth rpp audition song.rpp edge.patch.json loud.patch.json refined.patch.json --labels edge,loud,refined \
    --performance enth-exchange/{guid}.receipt.json --reaper-command '…' --out clips
# 12 clips in 21 s; the gain-only candidate is +6.0 LU dry, +4.1 on its track, +1.8 in the mix
enth rpp check clips --performance enth-exchange/{guid}.receipt.json        # 12 fresh
```

**8. The musician's last change.** Meanwhile the musician moves one point of the Edge curve (0.7 to 0.55 at 4 s),
saves, and runs "enth: export patch" again over the same selection. The patch fingerprint stays `fp2:aa9818e4afa405cd`;
the performance's changes:

```sh
enth rpp check clips --performance enth-exchange/{guid}.receipt.json        # 12 stale, why: ["performance_changed"]
enth rpp check clips                                                        # the same, before any new capture
```

The second needs no capture (lane ENV): the audition recorded what the saved project plays the bass over the window
(`played`: its envelopes' points there, the MIDI reaching it by the send, the tempo), and the check reads it again
from the project.

**9. Kept.** To a copy, with the export's fingerprint:

```sh
enth rpp apply song.rpp edge.patch.json --fx {GUID} --fingerprint fp2:aa9818e4afa405cd
# song.enth.rpp, verified, fp2:2ec6916bcce711d5; "automation on 0:…, 1:… keeps playing over the new patch"
```

Reopened in REAPER: the instance holds `fp2:2ec6916bcce711d5`, the moved point is still at 0.55, and the lead, the
audio items, the sends, both JS stages and the master are as they were. Live instead: put `edge.patch.json` in place
of `enth-exchange/{guid}.patch.json` and run "enth: apply patch": one undo point, and one undo restores
`fp2:aa9818e4afa405cd` with the curve untouched. The action keeps watching the instance after the apply (lane ENV),
so the undo is in the record too:

```sh
enth rpp check clips --exchange enth-exchange/{guid}.exchange.json         # event undone: the baseline clips are the sound now
```

**10. The lead, the short way.** `enth rpp export --fx {LEAD-GUID}`, `enth render` of its capture (equal to REAPER's
render within 0.005 dB per 250 ms), `enth apply lead.patch.json --set glottis1.rd=0.6 --set vocal1.resonance=70`,
`enth rpp audition song.rpp lead-pressed.patch.json --performance enth-exchange/{lead-guid}.receipt.json` (no FX
after it: the synth is the track, rendered once), `enth rpp apply` on the copy: both candidates in.

**11. The fitted curve into REAPER** (lane ENV, 2026-12-15; steps 15 and 16 of the scenario). The Edge curve of
step 6 becomes the bass's macro 1 envelope, placed by the receipt, over the performance's window (0.5-6.0 s):

```sh
enth rpp automate song.rpp g/gesture.perf.json --performance enth-exchange/{guid}.receipt.json
# exit 2 envelope_exists: "macro1 already has an envelope with 4 point(s) …, 2 of them inside the range"
enth rpp automate song.rpp g/gesture.perf.json --performance enth-exchange/{guid}.receipt.json --controls Edge --replace
# song.enth.rpp, verified: 13 moves as 15 points (2 replaced, 1 kept before, 1 after); joins at 0.5 s (0.2 outside,
# 0.336 inside) and 6.0 s (0.35 outside, 0.528 inside); the same fingerprint (Edge had an envelope)
```

Opened in REAPER, Edge holds the 17 points the file has (difference 0); Tide, the lead's Vowel, every item, chain
and send and both fingerprints are as built. "enth: export patch" over the same selection gives the gesture's 13 Edge
moves back exactly and Tide's 462 as before. REAPER's render of the copy is `enth render` of `g/gesture.perf.json`
to a median of 0.000 dB per 250 ms (largest 0.151 dB), and to 0.001 dB in brightness (the level of the first
difference; largest 0.031 dB), where the performance before the write is 2.4 dB away in brightness (largest 3.5 dB).
The same on VST3, to the digits shown. (Numbers from lane GFD's run, with the causal fit of step 6. With the held
fit, on main with lanes MPE and JDG merged, it was 9 moves as 11 points, 13 in REAPER, the end join at 0.537 inside,
brightness largest 0.032 dB and 3.3 dB before the write; before those lanes the held curve differed slightly: joins
inside at 0.326 and 0.527, 2.3 dB before the write.)
Live instead: `--live` writes `enth-exchange/{guid}.automation.json`; with the bass track selected, "enth: write
automation" writes the same 17 points as one undo point, and one undo restores Edge with the 23 other facts
untouched. See [Macro moves into a REAPER project](agent-cli.md#macro-moves-into-a-reaper-project-enth-rpp-automate).

## Timing

This laptop, release CLI, CLAP (VST3 within 1.7 s of each). REAPER's renders dominate.

| Step | Time |
| --- | --- |
| `rpp audition`, 3 candidates x synth, track, mix (12 renders) | 23.0 s |
| `rpp audition`, lead: 1 candidate, track and mix (4 renders) | 8.2 s |
| `rpp audition`, baseline: synth, track, mix | 4.5 s |
| `rpp audition` of the automated copy (synth, track, mix) | 4.4 s |
| `gesture`, one macro on a 5.5 s passage (the causal fit) | 2.9 s |
| `phrase refine`, 200 renders | 1.9 s |
| `render` of the lead's capture | 0.32 s |
| `phrase judge` / `rank` (2 patches) | 0.15 / 0.19 s |
| `render` of the bass's capture | 0.06 s |
| `rpp list`, `export`, `apply`, `automate`, `check`, `enth apply` | under 0.01 s each |

The `gesture` row is lane GFD's run (December 15, 2026), with the causal fit, `enth gesture`'s default since then;
the held fit took 12.2 s in the run the other rows come from. Run alone on the same files, held took 5.1 s and causal
3.3 s.

## Where the pieces do not fit yet

- **The exchange record follows an undo only while the project stays open after the apply.** The apply action
  watches REAPER's project state count; once REAPER or the project is closed, nothing follows the instance until the
  next export or apply. The check notes when the saved project is newer than the record and holds another patch.
- **`rpp check` reads what plays from the saved project.** An edit not yet saved is not in `played`; with `--exchange`
  it is not compared at all (the patch then comes from the running REAPER).
- **The track render was a poor phrase target for this bass** (lane DOG): against REAPER's track render (after the
  saturator), most cells were `ambiguous` (844 of 880 in G2-A2), the saturator's products read as another harmonic
  family; and with the focus narrowed to 160-4000 Hz, a drive of 4 dB or more was rejected as `notes_changed`
  (`sub_octave`). *Lane JDG, December 15, 2026:* both are fixed in the judge, tested on a synthetic copy of this
  bass and saturator and rerun on this walk's own REAPER renders (track: 1301 of 1320 cells scored in held-bend and
  854 of 880 in G2-A2, none ambiguous; 40 and 10 before; d4-m4 under the narrow focus is no longer rejected): with `"target_signal": "track"` and the patch as the
  reference, the family an octave under is counted as the instrument's own (`osc3`), its cells are scored, and the
  window says "processing after the instrument may be present"; give the receipt's `fx_after` names as the spec's
  `target_fx_after` for a mix. A candidate tuned like the reference is never rejected for its notes.
- **Refine does not move what a macro drives** unless asked: here that is the cutoff, the obvious "edge" knob.
  `enth phrase refine ... --macro-base filter1.cutoff` (lane JDG) moves its base and keeps the route; the output's
  `free.macro_base` says what the macro then sweeps, so the musician's Edge automation lands on other cutoffs.
