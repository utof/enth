# Your first hour with enth

Two short tracks, each a list of steps you can follow without reading anything else. **Track A** is for a person in
the plugin's window, **Track B** for an agent (or a person) with the `enth` command line. Both start from a checkout of
this repository on Linux, which is where everything below was built and tested. Written 2026-12-15 against main
`2769fc6c`.

> **What is not proven yet.** Nobody has used the plugin's window by hand since the starters, the Experimental
> modules, the harmonic bars and the file drops arrived (2026-12-15): every check of them is a headless test under
> Xvfb, and the REAPER checks ran in the repository's own harness, a native Linux REAPER 7.82 driven headless. Nobody
> has listened to the starters, the new modules or any clip below. Each step says where this matters.

If you have a friend build (a zip) instead of a checkout, install it with [friends-install.md](friends-install.md) and
start Track A at step 3; the Starters tab and the Experimental modules are only in builds from 2026-12-15 or later.

## Track A: a person in the plugin's window

1. **Install the build tools** (once; Debian or Ubuntu package names, the list the release build uses):

   ```sh
   sudo apt-get install -y --no-install-recommends pkg-config libasound2-dev libgl-dev libjack-jackd2-dev \
     libx11-xcb-dev libxcb1-dev libxcb-dri2-0-dev libxcb-icccm4-dev libxcursor-dev libxkbcommon-dev \
     libxcb-shape0-dev libxcb-xfixes0-dev
   ```

   and Rust through [rustup](https://rustup.rs). The repository pins its toolchain (`rust-toolchain.toml`), so the
   first `cargo` command in the checkout installs the right one by itself.

2. **Build and install the plugin.** In the checkout:

   ```sh
   cargo xtask install --release
   ```

   You should see, after the build (several minutes the first time), two lines:
   `installed /home/<you>/.clap/enth-plugin.clap` and `installed /home/<you>/.vst3/enth-plugin.vst3`. These are the
   folders Linux hosts scan.

3. **Open it in a host.** Start a CLAP or VST3 host (REAPER, Bitwig, …), let it rescan its plugins, and put **enth**
   on a new instrument track (REAPER lists it as "CLAPi: enth (enth)" and "VST3i: enth (enth)"). Open the plugin's
   window. You should see a 1200 × 800 window: a header with the patch name between ◀ and ▶, then **Browse** and
   **Save**, and among the buttons on the right **+ Add**, Undo and Redo; the module cards below, and a bar of eight
   macro knobs. A fresh instance plays the patch "Init". **Turn your volume down first**: the first sound can be loud.
   (On a laptop with the NVIDIA 595-series X driver, save your work in other programs first: that driver crashed the
   desktop once while plugin windows opened and closed, [AGENTS.md](../AGENTS.md).)

4. **Load a starter.** Click **Browse**, then the **Starters** tab. You should see seven rows: Bell Glass, Bent Bass,
   Choir Pad, Mallet, Morph Lead, Plucked String and Sung Lead, each with its macros' names and one line saying what
   it is for. Click **Morph Lead** to load it (a double-click loads it and closes the browser). The header now names
   it, and Undo would take the load back in one step.

5. **Play.** Arm the track and play notes from a MIDI keyboard or the host's on-screen keyboard (in REAPER:
   *View → Virtual MIDI keyboard*). In the browser, holding a row's ▶ loads that preset and plays middle C until you
   let go.
   *Not proven:* how any starter sounds. Nobody has listened; the numbers measured for each macro are in
   [content/starters/README.md](../content/starters/README.md).

6. **Move the macros.** The macro bar now reads **Morph, Tone, Edge, Attack, Chorus** (Morph Lead has five, and so
   does Sung Lead, whose fifth is Closure; the other five starters have four), and the unnamed knobs read "Macro 6" to "Macro 8". Drag a knob up or down: its ring
   follows, and the host sees the move as one of enth's automatable parameters, so you can record it as automation.

7. **Turn on the Experimental modules.** Click **+ Add** and tick **Experimental modules**, the checkbox at the bottom
   of the menu. Open **+ Add** again: the menu now ends with **Experimental ▸**, listing the 16 newer module kinds
   under **Sources**, **Voice effects**, **Effects** and **Modulators**, each with a one-line tooltip. The switch is saved with this
   instance in the host's project; a new instance starts with it off. Recreate rounds and lessons never show it.

8. **Paint harmonic bars.** Morph Lead's source card, **Spectrum 1**, shows three graphs: **A**, **B** and
   **Result at** the current morph. Press on a bar of A and drag across the others: each bar follows the pointer, the
   bottom band means off, and the caption reads the bar under the pointer (for example "3: −12 dB"). One stroke is one
   undo step. Choir Pad's **Pad 1** card works the same way, except that its tables are rebuilt once, when you let go.
   To start from an empty one instead: **+ Add → Experimental ▸ → Spectrum oscillator** (or **PADsynth pad**).

9. **Drop a sound file on a grain card.** **+ Add → Experimental ▸ → Grain** (under Sources; Morph Lead uses one of
   its four source places). The new **Grain 1** card says **No sound stored** and plays silence. Drag a short WAV,
   AIFF, FLAC, Ogg Vorbis or MP3 file from your file manager over the window: the areas that take a file get an
   outline, and over the grain card the status line says "Drop to store this sound". Drop it: the card says
   "Reading <file>…", then draws the sound's waveform with three markers (spread, position and size) that you can drag.
   The sound is stored inside the patch, at most 131,072 frames (2.73 s at 48 kHz); a longer file is refused with the
   reason on the card. The card's "…" menu has **Remove sound**.
   *Not proven in a real host:* the host may not tell the window where the file is. Then nothing lights while the
   file hovers, and a drop that cannot be placed ends with the status line saying "The host did not say where the
   file was dropped: drop it again on a card": drop it again. If it never lands, store the sound from the command
   line: save the preset (step 10), run `enth asset add <the preset file> sound.wav --to grain1`, and load the preset
   again from **Browse → User** ([assets.md](assets.md)).

10. **Save a preset.** Click **Save**. The dialog "Save the sound as a preset" has the preset's name, a folder and tags;
    type a name and press **Save preset** (or Enter). It is written as `<name>.patch.json` under `enth/Presets/` in
    your Documents folder (`~/Documents/enth/Presets/` on most Linux systems; `ENTH_PRESETS_DIR` chooses another),
    and **Browse → User** lists it. A name already in use asks before replacing. The file is an ordinary patch, so
    Track B's commands read it. Saving the host's project also keeps the patch in the instance.

More: everything the window does is in [editor.md](editor.md) ([Starters and experimental modules](editor.md#starters-and-experimental-modules-lane-uia),
[Card bodies](editor.md#card-bodies-lane-uib), [Sound files](editor.md#sound-files-lane-uic),
[The MIDI menu](editor.md#the-midi-menu-lane-plg)); the browser and the preset files in [presets.md](presets.md).

## Track B: an agent with the command line

Each command prints one JSON object when its output goes to a program (as an agent runs it) and a table on a
terminal; errors carry a `hint`. The outputs below are trimmed. The commands work in any folder; the
`content/starters/` paths are relative to the checkout's root, so from elsewhere give their full path.

1. **Build `enth`.** In the checkout:

   ```sh
   cargo build --release -p enth-cli
   export PATH="$PWD/target/release:$PATH"
   enth --version            # enth 0.0.0
   ```

2. **Read the guide.** `enth guide` prints one page (about 6 KB of markdown; JSON `enth.guide/1` with the page in
   `text` when piped): the workflow, the commands, edits, expectations and exit codes. An agent that can hear audio
   reads `enth guide --topic listen` next.

3. **Make a patch.**

   ```sh
   enth new --list                                        # init, pluck_1osc, pad_2osc, bass_sub
   enth new --template pluck_1osc --out v1.patch.json
   # {"schema":"enth.new/1","template":"pluck_1osc","modules":["osc1","filter1","env1","env2"],"wrote":"v1.patch.json",...}
   ```

   Or copy a starter: `cp content/starters/morph-lead.patch.json .` (the seven are listed in
   [content/starters/README.md](../content/starters/README.md); most of their module kinds are hidden from
   `enth modules`, and every command plays them).

4. **Render and measure it.**

   ```sh
   enth render v1.patch.json --out v1.wav
   # {"schema":"enth.render/1","sample_rate":48000,"channels":2,"dur_s":3,"peak_dbfs":-2.398,"wav":"v1.wav",...}
   enth describe v1.wav
   # "envelope":{"attack_ms":4,"decay_ms":145,...},"loudness":{"lufs_i":-22.11,...}: the descriptors
   ```

   Without a performance every command plays C3 at velocity 100, held 1.5 s, in a 3 s clip.

5. **Audition it.**

   ```sh
   enth audition v1.patch.json --out clips
   # clips/01-a-v1-patch-json.wav and clips/audition.json (enth.audition/2): mono 16-bit 24 kHz, matched to -20 LUFS
   ```

   Hand the WAV to a listener (a person, or a model that takes audio) with its `label`. A starter with its demo
   performance: `enth audition content/starters/morph-lead.patch.json --perf content/starters/morph-lead.perf.json --out clips/morph-lead`.

6. **Apply ops.**

   ```sh
   enth apply v1.patch.json --set filter1.cutoff=2.5kHz --out v2.patch.json
   # {"schema":"enth.apply/3","applied":[{"target":"filter1.cutoff","from":"1kHz","to":"2.5kHz",...}],
   #  "inverse":[...],"ranges":[{"route":"env2 -> filter1.cutoff","from":"2.5kHz","to":"20kHz","clamped":true,...}],...}
   enth diff v1.patch.json v2.patch.json
   ```

   `inverse` undoes the edit; `ranges` says where each route moves the parameter on the new patch. Adding,
   removing and routing modules take `--ops` (`enth guide --topic ops`).

7. **Judge the two versions against a phrase.** A phrase is a performance and a target. Here the target is a stand-in
   made with enth; in a song it is a recording or the whole mix (`"target_signal": "mix"`, and `target_offset_s` for
   where the phrase starts in it; [agent-cli.md](agent-cli.md#judging-a-patch-in-a-phrase-enth-phrase)).

   ```sh
   cat > phrase.perf.json <<'EOF'
   {"schema": "enth.perf/1", "dur_s": 4,
    "notes": [{"note": "C3", "vel": 100, "on_s": 0, "off_s": 0.4},
              {"note": "E3", "vel": 100, "on_s": 1, "off_s": 1.4},
              {"note": "G3", "vel": 100, "on_s": 2, "off_s": 2.4}]}
   EOF
   cat > phrase.json <<'EOF'
   {"target": "target.wav", "target_signal": "synth", "perf": "phrase.perf.json",
    "windows": [{"name": "notes", "start_s": 0, "end_s": 3}]}
   EOF
   enth apply v1.patch.json --set filter1.cutoff=2kHz --out target.patch.json
   enth render target.patch.json --perf phrase.perf.json --out target.wav
   enth phrase rank v1.patch.json v2.patch.json --spec phrase.json
   ```

   On a terminal you should see:

   ```text
   phrase rank against target.wav (synth)
     1. v2.patch.json score 0.1325 (ok)
     2. v1.patch.json score 0.478 (ok)
        farther from the target than v2.patch.json in notes (0.478 dB against 0.1325 dB)
     best in notes: v2.patch.json
   ```

   (JSON: `enth.phrase-rank/4`.) A score is a distance in dB between the patch's partials and the target's, lower is
   closer; it is a measurement, not a judgement of the sound. `enth phrase judge v2.patch.json --spec phrase.json
   --listen zoom` writes each window's clips (the target, the target through the judge's focus, the patch through it)
   for a listener, and `enth audition target.wav v1.patch.json v2.patch.json --perf phrase.perf.json --labels
   target,v1,v2 --out ab` makes a plain A/B. `enth phrase refine` searches for a better patch with the same judge.

8. **Write the choice in the journal.**

   ```sh
   enth journal add --prefer v2.patch.json --reject v1.patch.json --reason "closer to the target in the phrase" --tag first-hour
   # {"schema":"enth.journal-add/2","journal":"enth-journal.jsonl","entry":{"id":"j-…",
   #  "preferred":{"label":"v2","patch":{"file":"v2.patch.json","fingerprint":"fp2:…"}},...}}
   enth journal find --patch v2.patch.json                # finds it again by the patch's fingerprint
   ```

   The journal is one local file, `enth-journal.jsonl` in the current folder; nothing else reads it.
   `enth journal add --from ab --prefer v2 --reason …` fills an entry from step 7's A/B (its `audition.json`): the
   clips, their hashes, the passage and the performance, with the other takes recorded as rejected.

9. **Where the REAPER loop starts.** With REAPER (6.71 or later) and a song:

   ```sh
   enth rpp scripts --to ~/reaper-scripts/enth
   # five files written (enth.rpp-scripts/1); steps: "In REAPER: Actions > Show action list > New action >
   # Load ReaScript, and pick each of the three actions in the folder"
   ```

   Load the three actions ("enth: export patch", "enth: apply patch", "enth: write automation"), select a passage and
   the enth track, and run "enth: export patch". From there [reaper-round-trip.md](reaper-round-trip.md) walks the
   whole loop: the capture, judging candidates against the mix, a macro curve fitted to a target, the candidates
   heard in the song, the patch and the curve written back, and the journal. Without REAPER running,
   `enth rpp list|export|apply` work on a saved project file.
   *Not proven outside the harness:* the loop was run only in the repository's headless native Linux REAPER, on
   synthesised material (scenario `song-roundtrip`, 63 of 63 checks per format); not under Wine, not on a real song,
   and nobody has listened to its clips.

More: every command is in [agent-cli.md](agent-cli.md); the patch's sounds (assets) in [assets.md](assets.md); each
module kind's page is under [dsp/](dsp/catalogue.md).
