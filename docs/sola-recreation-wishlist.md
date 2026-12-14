# Recreating a sound with ENTH and REAPER

December 14, 2026 · OpenAI Codex listening notes after Sola V4 · Follow-up to the [agent feedback backlog](agent-feedback-backlog.md)

**First choice: capture what the selected ENTH instance actually played.** In Sola, track 10 has a patch and two animated macros but zero MIDI items. Its notes and bends arrive from track 4. An agent handed only track 10's patch has to reconstruct the performance before it can even judge a knob change. A musician should be able to select a passage, ask for more edge on the bass, and get two immediately comparable, editable choices.

These are requests and listening experiments. The examples describe desired behavior. They are not new commands or commitments to build a service.

## What I tried

- **Music session.** ENTH at `77b34fd` in Windows REAPER 7.80 under Bottles. Five detuned saws an octave below the main bass, a high-pass to leave the bottom clear and an automated low-pass. Edge controlled brightness, Tide controlled unison blend. With the new bend support the held note sounded at the intended tuning even when starting midway at 182.55 s. I kept the original foundation and used ENTH for the moving upper layer.
- **Patch exchange.** Rebuilt the Linux CLI at `0c65b9c`. [RPP list and export](agent-cli.md#patches-in-a-reaper-project-enth-rpp) found the correct instance, two envelope identifiers and the patch. On a disposable copy I changed only Edge at 177.33 s from 0.68 to 0.15. The patch fingerprint stayed the same. Applying a 545 Hz cutoff variant verified and preserved the edited automation. Applying again with the old fingerprint after the patch changed returned `stale_fingerprint` and wrote no file. This is sensible patch protection. It also shows why the old listening result can be out of date while the patch is unchanged. I tested the file commands here, not the live actions.
- **Listening speed.** During V4 the CLI played matched 3.38 s excerpts of both the late FLAC and mix in about 0.82 s. A bent-note `step --no-wav` test took about 0.23 s in a debug build. Those are local observations. I spent considerably more effort reconstructing routes, programming many vocal envelopes and judging candidates in the song. Streaming PCM or a new MCP would be low priorities for me.
- **Work already underway.** The current CLI supports performance files, timed controls, MIDI import, pitch curves, patch exchange and labelled listening clips. Keep the [existing REAPER actions](../scripts/reaper/) and [performance import](agent-cli.md#phrases-from-a-daw-enth-perf-from-midi). I saw separate work on vocal synthesis, harmonic morphing, stereo width, ducked returns and output safety. Check what has landed before assigning work. The wishlist below builds on those experiments.

## In order of usefulness

### 1. Capture the selected passage and its dependencies

Extend the existing export action. Let REAPER resolve takes, tempo, sends, loops and automation. Start with one instrument, one direct MIDI send, pitch bends and macro envelopes. Save the existing patch, an `enth.perf/1` performance and a short receipt saying which track supplied the notes, the time span, bend range, source FX, tempo, seed when known, and anything that could not be represented. Include the starting controller values and enough lead-in to replay a held note. A fresh attack halfway through a sustained chord changes the comparison.

Compare patch and performance independently. If the owner reshapes Edge while a candidate is rendering, mark the old preview stale and offer a fresh audition of the candidate against the new curve. Keep normal patch-only application available. Flag a renamed or remapped automated macro before it silently changes meaning.

**Pass test.** Capture track 10 over 174.31–180.66 s. Its empty item lane must still produce the sent bass note, pitch bend and both macro curves. Change one point and repeat the fingerprint test above. A downstream JS gain stage, FX that transform MIDI, or a complex tempo change should be reported explicitly. Offer a host-rendered comparison when the portable version cannot reproduce the passage.

*Note, December 14, 2026 (lane CAP):* built. With a time selection, "enth: export patch" now also writes `<fx-guid>.capture.json` (REAPER's own account: every MIDI event reaching the instance from its track and from tracks that send MIDI to it, timed by REAPER; the sends; the envelopes with REAPER's own curve values; the chain; the tempo) and runs `enth perf from-reaper`, which writes the performance with a lead-in for a note held at the selection's start, and a receipt (source tracks and routes, span, lead-in, bend range, chain, tempo, seed, a performance fingerprint beside the patch's, and every item that cannot be represented, including FX before and after the instance, tempo changes and renamed or remapped macros). The `capture` REAPER scenario passes this test on a project built like track 10 (no items, a sent held note, a bend from before the span, two macro curves): the CLI's render matches REAPER's within 0.000 cents and 0.004 dB (medians), with identical onsets. Not tried on Sola itself. See [Phrases from a DAW](agent-cli.md#the-passage-an-instance-played-enth-perf-from-reaper).

*Note, December 15, 2026 (lane EXC):* the patch fingerprint no longer depends on the edit cursor. Lane CAP found that REAPER puts an automated macro's value at the edit cursor into the instance and the plugin saves it into the patch, so the same project saved with the cursor elsewhere had another patch fingerprint (the test above passed only because both saves had the cursor in one place). Scheme 2 (`fp2:`) leaves the values of the macros and slots an active envelope drives out of the hash, in the CLI and the REAPER actions alike; every real edit still changes it (a knob or a macro without an envelope, a route, a module, a slot, a name, a preset, an envelope added). An export made before is refused with a hint to export again, never compared. Parameters REAPER drives by modulation or links are not left out yet. See [the fingerprint](agent-cli.md#patches-in-a-reaper-project-enth-rpp).

### 2. Compare one layer in the song with one action

Make a short, aligned comparison of the baseline and one or two candidates at the same musical instant. Let me pick dry synth, post-FX track or full mix. Listen from before the change, carry the release, use the same seed where possible and show original level alongside any matching gain. Provide a linked stereo file for the musician and short mid, side or band-limited clips on demand for the agent.

Keep the first response small. A label, changed controls, time range, gain, peak, source and clip handle usually suffice. Fetch audio only for the chosen finalists. A listening label or a matched solo cannot establish what the mix bus sounds like.

**Pass test.** In Sola the saw layer raised the solo bass excerpt by about 0.9 LU but the later in-mix excerpt by only 0.4 LU. Repeat each pair at its own matched level. Check the mix with its limiter active, without leaking the muted reference. Cancel should leave edits, mutes, cursor, selection, transport and undo history alone. Accepting a patch should use the existing single-undo path.

*Note, December 14, 2026 (lane CAP):* built as far as REAPER's command line goes. `enth rpp audition PROJECT.rpp CANDIDATE… --start S --end E --reaper PATH --out DIR` has REAPER itself render the passage from copies of the saved project (the project and any open REAPER are never touched: no edits, mutes, cursor, selection, transport or undo entries), with the project's patch and up to three candidates, over one window from before the passage through the release, as `synth` (the track with the FX after the instance bypassed), `track` (the track soloed through a master whose FX are off) and `mix` (the master as it is, its limiter or other FX on), and hands the files to `enth audition` as labelled clips with REAPER's own level and peak beside each matching gain; the first answer is that summary and the clip paths, REAPER's stereo files stay for the musician, and `enth rpp apply` or the live apply action (one undo step) keeps a candidate. The `rpp-audition` REAPER scenario passes the brief's test: a brighter candidate's track and mix clips are both brighter than the baseline's, a muted reference track does not reach the mix (an unmuted one does), and the project file's bytes are unchanged; its master holds a gain stage, not a limiter. What the command line cannot do, and a ReaScript in the running REAPER would have to: render REAPER's own track stems (its command-line render of a "stems (selected tracks)" project stops at "Nothing to render!"), and render a session's unsaved changes. Not tried on Sola, the owner's REAPER or a Windows REAPER under Wine. See [A passage rendered by REAPER](agent-cli.md#a-passage-rendered-by-reaper-enth-rpp-audition).

*Note, December 15, 2026 (lane EXC):* `enth rpp audition` can drive a Windows REAPER under Wine: `--wine` hands it Windows paths (`/` as `Z:\`), `--path-map /folder=D:\folder` covers other drive layouts, and the renders are read back from this side. Measured with the native REAPER: every command-line render adds its temporary copy to REAPER's recent-projects list (and touches the recent-FX list and a launch counter), so `--reaper-config FILE.ini` runs REAPER on a separate configuration folder that keeps the session's own settings as they are. Built and tested with a stand-in that accepts only Windows paths; not run with Wine itself. See [A passage rendered by REAPER](agent-cli.md#a-passage-rendered-by-reaper-enth-rpp-audition).

### 3. Make the search follow a phrase and ignore unrelated sounds

Keep [`match --free`](agent-cli.md) as the starting point for focused edits. [`create`](agent-cli.md#creating-patches-from-a-sound) currently works from one inferred or overridden note. After proposing a sound, rank finalists over several windows of a supplied performance. Pin the player's tuning, timing, macro meanings and protected controls. Let one window reward a change and another protect a sound the player likes.

For a stereo song, accept an optional pitch contour, time range, frequency region and mid/side emphasis. Compare energy around the chosen partials and report collisions or weak evidence. Give a clear warning when the strongest apparent match could come from a different instrument. Let an agent hear the emphasized region alongside the original. Preserve uncertainty about which source produced a peak.

**Pass test.** Add moving saw energy around the 78/117 Hz family and its upper harmonics without copying the singer's hiss. Check the 104.6/156.7 and 89.5/134.2 families too. Reject a result that wins only by raising gain, changing the notes or drowning out a syllable. For drums, repeat on an attack and a ring-out separately.

### 4. Turn a few audible moments into editable automation

Let me mark a few states such as open vowel, closing vowel and trailing air, or pick frames in a clean sound. Propose a small set of macro curves or MSEG points with named destinations in real units. Show the largest deviations after simplification and let the musician pin points, adjust timing and audition the simplified result. Preserve existing macro assignments and human automation.

Connect the spectrum work to measured harmonic snapshots. Show the partials that track a given pitch, separate diffuse noise and allow hand corrections before mapping between snapshots. A little independent detuning and decay for non-harmonic components would help bells, drum shells and metal. Start with the existing oscillator and modulation tools.

**Pass test.** In the Sola lead, the third harmonic fades while the fourth emerges, and the breath follows its own timing. Compare the hand-drawn version against a few editable gestures at two pitches. Report which audible details were lost and how many lanes the player has to maintain.

### 5. Give the vocal filter a more expressive source

I listened to the experimental `vox/vocal` comparison kit in `content/vox` using its local debug CLI. At C3 moving F3 alone made a small difference. The parallel version gave me a more distinct “y” and a rounder sustain. The cascade version had the fullest, darkest body. At G4 the “you” gesture remained recognizable, but the held tone sounded flute-like. The “th” examples still read to me as a short hiss followed by a pitched buzzy tone. Cascade softened the buzz. These are isolated, matched listening impressions from a worktree, not a verdict on a released plugin.

Try a voiced source with controllable pulse shape, spectral tilt, air leakage and slight cycle irregularity. Coordinate the onset of voicing, tongue closure and release with the existing breath and frication controls. Test a brief nasal resonance and notch for “n” and “m”. Start with the existing oscillator, filters and MSEGs. Keep the smallest change that wins a blind comparison.

**Pass test.** Compare “you”, “there” and “I know” at C3 and G4, then on a bent phrase. Level-match, randomize order and listen without the word labels first. Check how well the consonant joins the vowel, how natural the held sound feels and whether it survives the room effect.

## Later, when a real sound calls for it

- **Impacts, mallets and strings.** Try a tunable bank of ringing modes excited by a short noise burst or a user-supplied transient. Separate each mode's pitch ratio and decay. Compare with the existing comb and a REAPER sampler first.
- **Evolving textures.** Try a small portable attack layer, imported cycles or a short grain source with deterministic position and pitch. Make missing assets recoverable. Keep samples optional so a synthesized patch still travels on its own.
- **Repeated sessions.** Keep an optional local record of the preferred take, rejected alternative, reason, excerpt and patch/performance fingerprints. “More edge in the gap, less under the singer” is more useful next time than one aggregate distance score.

The first practical milestone is a successful round trip from a time selection to two audible choices and back to one editable patch, with the musician's last change intact.
