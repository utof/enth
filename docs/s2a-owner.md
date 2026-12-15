# Owner sheet 8: S2a (Depth for bass music)

- Date: 2026-11-29 (S2a lane INT-S2a). Every S2a lane is merged, the eleven new kinds are listed (`dist`, `wt`, `ott`, `comb`, `formant`, `mseg`, `chorus`, `phaser`, `eq`, `delay`, `ladder`), the engine is 0.4.0, and every automated check is in [s2a-gates.md](s2a-gates.md). What is left needs you: owner build 7 and **the four sounds** (a wobble, a growl, a reese and an FM bass you like, made in the plugin), a listen to twelve exported WAVs, eight open decisions, and your word for the friend build.
- **Order:** top to bottom. Steps 1 to 3 are GS2a's last row (60–90 minutes with the build). Step 4 is reading and answering; silence means the defaults. Step 5 is the friend build.
- Windows open on your real display in steps 2 and 3. Before the sitting read P1b's [Before each sitting](p1b-owner.md#before-each-sitting): save your work, wait 10 s between windows, and stop and note the step if Xorg crashes.
- Keep notes in `~/code/enth-scratch/owner/s2a-notes.md` (template [at the end](#how-to-report)), then give the file to an agent.

| Step | What | Time | Unblocks |
| --- | --- | --- | --- |
| 1 | [Install owner build 7 and the `bass` pack](#1-install-owner-build-7-and-the-bass-pack-15-min-no-windows) | 15 min, no windows (most of it is the build) | steps 2 and 3 |
| 2 | [Listen to twelve WAVs](#2-listen-to-twelve-wavs-15-min) | 15 min | a first opinion on the modules' character |
| 3 | [The four sounds in the plugin](#3-the-four-sounds-in-the-plugin-4575-min) | 45–75 min | **GS2a's "Sounds you like" row; S2a ships** |
| 4 | [Eight open decisions](#4-eight-open-decisions-15-min-of-reading) | 15 min | S2b's scope and a few defaults |
| 5 | [The friend build](#5-the-friend-build-2-min-plus-runner-time) | 2 min, plus runner time | friends get S2a |

**Still pending from earlier sheets** (not repeated here): [owner sheet 5](r3-owner.md) (R3a), [owner sheet 4](r2-owner.md) (R2), [owner sheet 3](r1s1-owner.md) (R1 and S1) and P1b's [owner sheet](p1b-owner.md). None of them blocks this one.

## 1. Install owner build 7 and the `bass` pack (15 min, no windows)

```bash
cd ~/code/enth && git pull
cargo xtask install --package enth-plugin --release          # ~/.clap and ~/.vst3 (about 7 min)
cargo xtask pack --out ~/Documents/enth/Packs bass            # the S2a lesson pack (17 lessons), about 0.2 MB
ls ~/Documents/enth/Packs                                     # bass.enthpack, beside the packs you already have
```

- The plugin now stamps patches with engine **0.4.0**. Your older patches, presets and challenge codes load as before (the stamp is a record), and a duel code made on 0.3.0 only shows the "made with another engine" note.
- The `bass` pack is optional for this sheet. Its lessons teach the same four sounds one control at a time (Learn view: **U10 Tempo**, **U11 Grit**, **U12 The wavetable oscillator**, **U13 Filters**, **U14 Effects**, and a riddim wobble study), which is the slow, guided version of step 3.

## 2. Listen to twelve WAVs (15 min)

Agents exported these and never played them. They are in `_local/owner/sheet-8/` of the lane's worktree (the coordinator copies the folder to `~/code/enth/_local/owner/sheet-8/` at the merge; a second copy is in `~/code/enth-scratch/s2/int-s2a/sheet-8/`). Nothing clips (peaks −2.3 to −9.3 dBFS). Play them in any player at a normal level.

| File | What it is | Listen for |
| --- | --- | --- |
| `01-template-growl.wav` | create's `growl` template, C2: an FM wavetable, a looping MSEG on index and position, distortion, band-pass, formant, fold, OTT | does it growl, or is it harsh |
| `02-template-reese.wav` | the `reese` template, C2: two detuned saws and a sub, soft distortion, a slow phaser | the slow beating; is the low end solid |
| `03-template-wobble.wav` | the `wobble` template, C2: a synced eighth-note LFO on a low-pass, distortion, OTT | four wobbles a beat at 140 BPM, even and in time |
| `04-template-fm-bass.wav` | the `fm_bass` template, C2: a sine at 4× into the wavetable's PM, a ladder low-pass closing with the envelope | a clear FM "pluck into body" |
| `05-dist-saw-fold-sine.wav` | lane DST: a saw through the sine fold | the fold's metallic edge; any fizz at the top is aliasing |
| `06-wt-formant-sweep.wav` | lane WT: the formant table, position swept | a vowel-like sweep without zipper noise |
| `07-formant-yoi.wav` | lane FLT: the formant filter saying "yoi" | whether you hear vowels |
| `08-mseg-wobble-eighth.wav` | lane MSEG: a drawn eighth-note wobble, E2 | the drawn shape against sheet 03's sine LFO |
| `09-unison-reese-wide.wav` | lane UNI: a two-copy reese with stereo spread, E2 | width on speakers and headphones; mono-safe low end |
| `10-ott-bass-full.wav` | lane OTT: the `bass_sub` template through OTT at depth 100 %, a bass line | loud, dense and bright, or over-squashed (see decision 5) |
| `11-delay-dub-quarter.wav` | lane DLY: a pluck into a quarter-note delay | echoes on the beat, no click |
| `12-flanger-chord.wav` | lane MOD: a chord through the flanger | the sweep; no whistle |

The other lane exports were patches only when this sheet was written (the first renders were cleared from scratch with the month's other WAVs); every patch is still beside its lane's notes (`~/code/enth-scratch/s2/<lane>/wav/` or `patches/`), and `enth render <patch> --out x.wav` makes any of them again.

## 3. The four sounds in the plugin (45–75 min)

In REAPER, insert "CLAPi: enth (enth)" on a new track and arm it for the virtual keyboard ([Install](p1b-owner.md#install-about-10-minutes-no-windows)). **Set the project tempo to 140 BPM** (synced modules follow the host's tempo, playing or stopped). Play low: C1 to C3.

Each recipe starts from **Init**, the patch a fresh instance plays (the preset browser's "Init"): Osc 1 into Filter 1 with Env 1 on the amp; Osc 2, Noise 1, Comp 1 and Reverb 1 are there but switched off; Env 2, LFO 1 and LFO 2 are there and routed to nothing. You switch a card on, add modules from the header's **+ Add** menu, turn knobs, and drag a source's **⊕** handle onto a knob to make a route. A right-click on a knob takes a typed value ("150 Hz", "eighth"). A card's "…" menu removes or moves it. A patch with an S2a module switches the editor to the dense layout by itself; **More** on a card shows its advanced controls. The sections hold 4 generators, 4 voice effects, 8 effects (4 before lane VIA) and 8 modulators; a full section offers nothing to add, so remove a card you don't use (Noise 1 is the usual one).

The numbers are create's four templates (`content/templates/s2a/`), so they are known to work; change anything you like. The goal is four sounds **you** like, not these four.

### 3.1 A wobble (10 min)

1. **Voice** card: Mode **legato**, Glide 30 ms.
2. Switch **Osc 2** on: Wave **pulse**, Semi −12, Fine +7. (Osc 1 stays a saw.)
3. **Filter 1**: low-pass, Cutoff **150 Hz**, Resonance 45 %, Drive 12 dB.
4. **LFO 1**: Shape sine, Polarity **unipolar**, **Sync on**, Beats **eighth**, Phase 270° (Sync and Beats may be behind **More**).
5. Drag LFO 1's **⊕** onto Filter 1's **Cutoff**; set the route's depth to **50 %**.
6. **+ Add → Distortion**: Mode soft, Drive 12 dB. **+ Add → OTT**: Depth 30 %.
7. Hold a low note. Try Beats **quarter**, **eighth triplet** and **sixteenth**; change REAPER's tempo and hear it follow.

### 3.2 A reese (10 min)

1. **Voice**: Mode legato, Glide 200 ms.
2. Osc 1: saw, Semi +12, Fine **−14**. Switch Osc 2 on: saw, Semi +12, Fine **+14**. **+ Add → Oscillator** (Osc 3): **sine**, Level 50 % (the clean sub).
3. Filter 1: low-pass, Cutoff 700 Hz, Resonance 18 %, Drive 6 dB.
4. **+ Add → Distortion**: soft, Drive 8 dB, Keep lows 120 Hz. **+ Add → Phaser**: Stages 6, Rate 0.2 Hz, Feedback 50 %, Mix 40 %.
5. Optional: LFO 1, triangle, Sync on, Beats **bar**, onto Filter 1's Cutoff at 10 %.
6. The other way: in place of the two saws, **+ Add → Wavetable**, **More**, Unison **7**, Detune 20–40 ct, Spread to taste (WAV 09 is that with two copies).

### 3.3 An FM bass (15 min)

1. **Voice**: Mode legato, Glide 20 ms. Switch **Osc 1** off (or keep it as the sub: Wave sine, Level 50 %).
2. **+ Add → Wavetable** (WT 1): Table basic, Position 50 %, PM index **2** (behind **More**).
3. The modulator: switch **Osc 2** on, Wave **sine**, Semi **+24**, Level **0 %** (it is heard only through the route).
4. Drag Osc 2's **⊕** onto WT 1's **PM**: a generator dropped on PM makes an **audio route**. Give it full depth (100 %).
5. **+ Add → Ladder filter**: lp24, Cutoff 300 Hz, Resonance 25 %. Switch Filter 1 off or leave it open.
6. **Env 2**: Attack 23 ms, Decay 4.2 s, Sustain 0. Drag Env 2's ⊕ onto the ladder's **Cutoff** (30 %), WT 1's **PM index** (20 %) and **Position** (15 %).
7. **+ Add → Distortion**: hard, Drive 18 dB, Keep lows 200 Hz.
8. Move **PM index** and Osc 2's **Semi** (0, +12, +19, +24): that is the whole FM vocabulary.

### 3.4 A growl (15–20 min)

1. Start from 3.3's steps 1 to 4, with Osc 2 at Semi 0 and Osc 1 off.
2. **+ Add → MSEG**: Mode **loop**, **Sync on**, Beats **quarter**, Points 4: levels about 10, 100, 30 and 70 % at times 0, 35, 70 and 100 %.
3. Drag the MSEG's ⊕ onto WT 1's **PM index** (40 %) and **Position** (25 %).
4. Voice effects (the section holds four, and Filter 1 is one of them): Filter 1 as a **band-pass**, 1 kHz, Resonance 30 %; **+ Add → Distortion** (asymmetric, Drive 18 dB); **+ Add → Formant filter** (Mix 40 %); a second **+ Add → Distortion** (sine fold, Drive 8 dB, Mix 40 %). The template runs the first distortion before the band-pass; a card's "…" menu moves it there.
5. Drag the MSEG's ⊕ onto the band-pass's **Cutoff** (15 %) and the formant's **F1** and **F2** (−30 % each): the vowel moves with the index.
6. **+ Add → OTT**: Depth 50 %. **+ Add → EQ**: Low cut 150 Hz, Bell 1 at 400 Hz, −6 dB. (With Comp 1 and Reverb 1 that fills the effects section.)
7. Try the MSEG's Beats (eighth, eighth dotted) and drag its points.

**Pass (proposed; yours to change):** you made all four and would keep each of them; nothing crackled, dropped out, froze or crashed at 4 held voices; the wobble and the growl stayed in time when you changed the tempo. Note what was awkward: a control you could not find, a knob with a useless range, a card that did not fit.

## 4. Eight open decisions (15 min of reading)

The lanes left these to you. Nothing below is in the code; each keeps its current behaviour until you say otherwise. The default is what happens if you don't answer. Decision 8's default is the coordinator's; the others are lane INT-S2a's proposals from the lanes' evidence, which the coordinator may change.

| # | Decision | What is known | Default |
| --- | --- | --- | --- |
| 1 | **The ladder's level falls as resonance rises** | −3 dB at the default 10 %, −13.6 dB at 90 %, and nothing compensates (lane FLT; [dsp/ladder.md](dsp/ladder.md)). A real ladder does this; many plugins add a make-up | Leave it (authentic); revisit if step 3.3 feels quiet at high resonance. A make-up would change every `ladder` render, so it needs an engine bump |
| 2 | **Should a global one-shot LFO restart like the MSEG?** | A global one-shot `lfo` restarts only when the plugin is activated; the `mseg` restarts at the first key of a phrase (a note-on while no key is down), and its hook is there for the LFO (lane MSEG, F1m S7) | Yes, in S2b, with that phase's engine bump (it changes renders of global one-shot LFOs only) |
| 3 | **Chain depth**: `MAX_VOICE_FX` and `MAX_FX` are 4 | Nine of report 04's ten sketches fit; the metallic growl as written needs 6 voice effects and is refused; cut to 4 it is still matched at 97–100 % (lane TPL, [s2a-templates.md](s2a-templates.md)). The growl in 3.4 sits exactly at 4. Raising the cap makes patches that older builds refuse | Keep 4 through S2a; raise to 6 in S2b if 3.4 felt cramped |
| 4 | **The delay's swap margin** | With a delay and G1's reverb, the block a crossfading plan swap lands in takes p99 1.2–1.3 ms of the 1.333 ms deadline on a loaded machine, and one run's max was 1.447 ms (lane DLY). On a quiet thread it is 0.51 ms. Options: copy only the reachable part of the ring, crossfade before the effects, or copy in pieces ([dsp/delay.md](dsp/delay.md)) | Measure on an idle machine first (owner-attended, with [benchmarks.md](benchmarks.md)'s commands); fix only if the idle p99 is above 50 % of the deadline |
| 5 | **OTT's defaults are low-confidence** | The crossover points come from two secondary sources and `depth`'s default 30 % from none (lane OTT; Ableton's manual gives no numbers) | Keep them; change after you hear WAV 10 and use OTT in 3.1 and 3.4. Tell us if 30 % is too little |
| 6 | **The golden harness has no tempo field** | Golden cases render at 140 BPM only; tempo exactness (changes, block sizes) is tested at engine level (lanes MSEG, DLY) | Add an optional `bpm` to the case format in S2b (additive, no hash moves) |
| 7 | **Create's objective overshoots `sound/1`** | Where an S2a template wins, `sound/1` peaks near 500 renders (82–93 %) and falls by 4,000 (70–82 %) while the objective keeps falling; one target went from 94.9 % to 2.1 % (lane TPL) | **The cause is found and fixed (lane CRO, 2026-11-30, `696f1b3`):** `sound/1` prices pitch and create's objective did not, so the search traded pitch away. Create's objective is now `logmel-pool85-robust-guard/1`, which adds the pitch term ([s2a-templates.md](s2a-templates.md#why-the-objective-overshoots-and-the-guard-lane-cro)). **Still yours:** whether the odd-share term goes in too, a listening call on the exports described there; it is built and stays off until you say |
| 8 | **`structure/2`**: the exact generator pairing, which tries every partner of the level reference for every answer | It would move 2 of `structure/1`'s 300 golden answers: 62.07 → 67.86 % and 64.5 → 68.75 %. Merged now instead (option A, lane P8F): a narrow fix that changes nothing frozen | **The coordinator's default: later, with the next scorer version** |

Also yours, from earlier pages and unchanged: G2's real-time row is "at the line" on a loaded machine and has never been measured on an idle one ([s2a-gates.md](s2a-gates.md#real-time)); and EV5's eleven new agent-eval goals have had no paid run (about $9, [agent-evals.md](agent-evals.md)).

## 5. The friend build (2 min, plus runner time)

**Default: not until step 3 passes.** Nothing was run: `release.yml` runs on your word. It is ready: each zip now also carries `Packs/bass.enthpack` beside `shaping`, `space-and-dynamics` and `studies` ([distribution.md](distribution.md)).

```bash
cd ~/code/enth
gh workflow run release.yml --ref main -f macos=false       # drop -f macos=false if a friend has a Mac
gh run list --workflow release.yml --limit 1               # its id and state
gh run watch <id>                                          # red: give the id to an agent
gh run download <id> --dir ~/enth-friend-build-s2a
```

Friends on the older build keep working: their patches load in the new one, and a patch or pack made with 0.4.0 that uses an S2a kind is refused by the old build with "needs a newer enth". No friend round is planned for S2a.

## How to report

`~/code/enth-scratch/owner/s2a-notes.md`, one line per item; an agent fills the owner rows of [s2a-gates.md](s2a-gates.md):

```text
date: 2026-__-__   commit: _______   REAPER 7.82   tempo: 140
1    installed: yes | no; bass.enthpack in Packs: yes | no
2    WAVs: liked __ ; disliked __ (why) ; aliasing or clicks heard in: __
3.1  wobble: keep | redo (why) ; in time after a tempo change: yes | no
3.2  reese: keep | redo (why)
3.3  FM bass: keep | redo (why) ; the audio-route drag: worked | awkward | failed
3.4  growl: keep | redo (why) ; four voice effects enough: yes | no
3    dropouts or crackles: none | when ; awkward: __ ; pass: yes | no | changed criteria: __
4    decisions: 1 __  2 __  3 __  4 __  5 __  6 __  7 __  8 __   (blank = the default)
5    friend build: not yet | yes, run id ______ result: green | red at step __
crashes: none | step and time
```
