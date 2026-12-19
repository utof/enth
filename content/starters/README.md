# Starting patches (lane PST, 2026-12-15)

**One listener has heard all seven** (the December 15, 2026 listening review in
[the backlog](../../docs/agent-feedback-backlog.md); its sentences are quoted under each patch below). **Nobody has
listened to the changes lane SNG made after it** (the sung lead's additions; morph-lead, bell-glass and mallet's
changes the same day). Every number on this page is a measurement of a render, not a judgement of how anything sounds.
Treat them as starting points to audition, not as finished sounds.

Seven playable instruments built from this week's modules, for an agent working with a musician: each has four named
macros, a demo performance, a level matched to the others, and the same ending (`width`, a `reverb_send`, a
`delay_send` and the `safety` limiter). Most of their module kinds are hidden from `enth modules` and the editor's Add
menu; the patches, the CLI and the plugin play them all.

| Patch | For | Voices | Macros (1 to 4) | Pressure / timbre |
| --- | --- | --- | --- | --- |
| `sung-lead` | a sung line: `glottis` into a `vocal` formant filter | 1, legato, 70 ms glide | Vowel, Breath, Effort, Vibrato (also the mod wheel), Closure | pressure: effort, level and vibrato; timbre: vowel |
| `choir-pad` | slow choir chords: one `pad` (PADsynth) voice per note | 8 | Vowel, Ensemble, Brightness, Swell | pressure: brightness and level; timbre: vowel |
| `morph-lead` | a lead moving between two measured spectra (`spectrum`) | 1, legato, 15 ms glide | Morph (also the mod wheel), Tone, Edge, Attack, Chorus | none |
| `bent-bass` | a bass for scoops and bends: saw, sine sub, filter, then drive | 1, legato | Edge, Sub, Pluck, Tone | none |
| `bell-glass` | struck bells under a glass of free partials (`modal`, `partials`) | 12 | Hardness, Damping, Inharmonic, Size | none |
| `mallet` | a mallet on a free-free bar (`modal`) over a tuned tube (`comb`) | 12 | Position, Damping, Stiffness, Body | none |
| `plucked-string` | a plucked string (`string`) with a body of fixed low resonances (`modal`) | 8 | Position, Damping, Stiffness, Body | none |

## Listen, apply, judge

From the repository root, with `enth` on the path:

```sh
enth audition content/starters/sung-lead.patch.json --perf content/starters/sung-lead.perf.json --out clips/sung-lead
enth audition content/starters/*.patch.json --perf content/starters/choir-pad.perf.json --out clips/all-on-the-choir-demo
enth render content/starters/bent-bass.patch.json --perf content/starters/bent-bass.perf.json --out bent-bass.wav
enth get content/starters/sung-lead.patch.json routes          # what each macro, pressure and timbre move, and how far
enth apply content/starters/sung-lead.patch.json --ops '[{"macro": 1, "to": 0.8}]' --out my-lead.patch.json
```

Each `<name>.perf.json` is that patch's demo (`enth.perf/1`, 7 to 15 s): bends, macro moves, and for the sung lead
and the choir pressure and timbre curves. `enth audition` level-matches its clips, so play them through `enth render`
to hear the patches' own levels.

Into a REAPER project (the instance's patch only; MIDI, envelopes and slots stay):

```sh
enth rpp list song.rpp                                          # the instances and their fingerprints
enth rpp apply song.rpp content/starters/bent-bass.patch.json --fx 2 --fingerprint fp2:...   # writes song.enth.rpp
enth rpp audition song.rpp --fx 2 --start 32 --end 48 --reaper /path/to/reaper --out clips/in-song content/starters/bent-bass.patch.json
```

To judge a patch inside a phrase of the song, and to fit a gesture to a target, see `enth phrase judge --help` and
`enth gesture --help` (and `docs/agent-cli.md`): for example `enth phrase judge --spec phrase.json
content/starters/sung-lead.patch.json`, or `enth gesture --target take.wav@12.5 --perf take.perf.json --controls macro1,macro3
content/starters/sung-lead.patch.json` (the notes the take sings, for example from `enth perf from-midi`), which turns a sung take's vowel and effort into macro moves.

**Pitch bend range.** The plugin reads MIDI pitch bend with its instance's range (2 semitones unless the instance's
state, its MIDI menu or an RPN 0 message sets another). A patch may propose one (`"bend_range"`, lane BND,
ADR-0009 B), which the instance takes when the patch is loaded from the preset browser or by `enth rpp apply` (and
`enth rpp audition` renders a candidate at it), and never when a project opens. **`bent-bass` proposes 12** (an octave each way: the wheel's full throw is an octave
drop or rise; the demo's 2-semitone scoops use a sixth of it), because it is the patch made for bends; the others
propose none and play at the instance's range, 2 by default (their bends are vibrato and small scoops, which need the
wheel's finer steps at a narrow range). The demos read their bends at 2, except the bass's at 12 (`bend_range` in the performance): a
render plays the performance's range, never the patch's, and `enth render` warns when the two differ. Moving the bass
demo from 2 to 12 changed its render by a residual 86 dB under the signal (the -200 cent scoops land on the ±12
semitone MIDI grid at -199.95 cents). A note's own `pitch` curve (a CLAP note expression in the plugin) still carries
the bass demo's one-octave drop on the last note.

## The macros, measured

Each macro alone from 0 to 1, the others at their saved values, at velocity 100 (single notes: C4 for the leads and
the mallet, E2 for the bass, C5 for the bell, C3 for the plucked string, a C major chord for the choir). LUFS is the
loudness of the note's window; "peak" is the sample peak. No macro end made the limiter act in these renders.

**sung-lead** (saved 0.5, 0.2, 0.4, 0.3, 0)

Lane SNG (2026-12-15) answered the first listening review (December 15, 2026; [the backlog](../../docs/agent-feedback-backlog.md)).
The listener wrote of this patch: "Clean, soft rounded vowel opening toward ah. The steps in the movement and
flute-like sustain stand out. Add a demo with a brief tongue closure and voicing that restarts under the breath."
Five additions, all routes, vias and modulators on the same two modules (no new kind), each measured alone and
together in the phrase kit [`content/sng/`](../sng/README.md): a fifth macro, **Closure**; an airy pickup; a slow
irregular drift and a softening fade; a late vibrato; formants that follow the pitch. The four old macros keep their
names and saved values; the level is matched again (master -9.3 to -8.2 dB).

- **Vowel**: the formants slide in a straight line from [u] (300, 870, 2240 Hz) through about [ʊ] to [ɑ] (730, 1090,
  2440 Hz), as written in the routes, at C4; above it F1 follows the fundamental from below (F1 579 Hz on [u] at C5,
  f0 523; it was 443) and every formant rises 1.2 semitones per octave played; the Vowel macro also adds a little
  glottal tilt, and the formants widen with pitch. Spectral centroid 288 to 629 Hz; level -23.5 to -20.7 LUFS (the
  loudest at 0.75, -20.0). The vowel's level swing at C3, G3, C4, G4, C5: 0.3, 3.0, 2.8, 4.5, 1.4 LU (it was 2.3, 3.8,
  3.9, 5.7, 12.6; [the kit's pitch table](../sng/README.md#formants-and-loudness-against-pitch)).
- **Breath**: the noise between the harmonics, -35.7 to -26.4 dB under them; level flat (0.1 LU). It also lengthens
  the pickup's lead (below).
- **Effort**: lax and breathy at 0 (glottis Rd 1.7), pressed at 1 (Rd 0.55), the glottis level and tilt moving with
  it. H1-H2 +6.0 to -6.5 dB, centroid 332 to 516 Hz; level -34.3, -26.3 at 0.25, -21.8 at 0.5, -22.5 at 1: below 0.4
  Effort now also lowers the amplitude envelope's sustain (to 60 % at 0; the voicing falls twice as fast in dB as the
  breath), so lowering it softens a held note (lane SNG; at 0 it was -25.2 LUFS, 9.1 LU louder).
- **Vibrato** (and the mod wheel and pressure, added; lane VIA): how deep a 5.4 Hz vibrato goes, through a route's via
  (`lfo1 -> glottis1.fine via env2`; env2 holds its sustain, which the macro drives 60 % through a one-shot MSEG that
  holds it back for 350 ms and brings it in by 1.2 s (lane SNG), the wheel and pressure 40 % each at once, summed and
  clamped), plus a little of the glottis's irregular flutter; a slow random source moves its depth and rate a
  little (per-second spread on a held G4: 2.0 cents and 0.10 Hz, against 1.4 and 0.04 before). Over 0.4-1.9 s after
  a note-on: pitch deviation 2.1 to 22.0 cents RMS, half peak-to-peak 4.2 to 39.7 cents; level flat. On a held G4 at 0.5 it stays at the flutter's 7-8 cents for the first second and is 15-16
  cents from 1 s (it was 22 cents from 0.3 s); the wheel at full still gives 21-26 cents at once.
- **Closure** (lane SNG; saved 0): a tongue closure between two vowels. Toward 1 the voicing falls (gone by 0.74 at
  the saved Effort, a voice bar left at 1), turns breathier, the breath through the formants rises, F1 goes to 300 Hz
  whatever the vowel and F2 and F3 rise toward an alveolar stop's loci. Moved alone on a held C4: -22.3, -26.5, -29.6,
  -34.6, -45.1 LUFS at 0 to 1; the noise between the harmonics -34.6 to -2.4 dB; centroid 423 to 276 Hz at 0.5. Played
  as a macro move in a slurred line its timing is the hand's (the voice back within 6 dB 28 to 107 ms after an opening
  of 30 to 200 ms); with a note-off and a new note-on between two notes the patch times the return: the breath first,
  the voicing after the pickup's lead (the kit's phrase: the voicing more than 30 dB down for 138 ms, back within
  6 dB 117 ms after the new note).
- Onset (lane SNG; it was two MSEGs with a consonant puff): one one-shot MSEG holds the voicing back while breath
  sounds through the vowel's formants, then brings it in breathy (Rd 2.4 easing to 1.7): at velocity 100 and Breath
  0.2 the voicing is 20 dB down for 92 ms, at -6 dB after 118 ms; 75 ms (Breath 0, velocity 127) to 188 ms (Breath 1,
  velocity 40); the breath before it 13.5 to 17.4 dB under the held voice. It restarts at every note after a gap, not
  on slurred notes. In the first 40 ms the 3-8 kHz band is 34.0 dB under the whole (it was 10 dB: the consonant puff is
  gone), against 40.6 dB in the sustain. A legato C4 to G4 glides 10 % to 90 % in 56 ms.
- Held notes drift (lane SNG): two smooth random sources (0.45 and 1.3 Hz) move the glottis level, Rd and breath and
  F1 and F2 a little: on a held G4 the level's slow (0.1-1 Hz) movement is 0.19 dB RMS (it was 0.02), H1-H2's 0.15 dB
  (0.01), the centroid's 0.04 semitones (0.01). After a note-off the voicing falls 30 dB in about 80 ms and the breath
  in about 175 ms (both 100 ms before), and the release is 420 ms (it was 260).

**choir-pad** (saved 0.3, 0.4, 0.5, 0.3)

The listener wrote (December 15, 2026): "Smooth, airy, slow, closer to high strings than a group forming consonants.
Good behind a singer." Unchanged.

- **Vowel**: "ah" to "oo" (the morph between lane PAD's two choir profiles): centroid 445 to 314 Hz, harmonic 5 against
  1 from -2.2 to -6.1 dB; level -22.8 to -20.4 LUFS.
- **Ensemble**: the pad's stereo spread and the width above 180 Hz: side against mid -9.0 to -2.1 dB, left-right
  correlation 0.78 to 0.24 (never negative); level flat. Below 180 Hz the sound stays mono.
- **Brightness**: a low-pass, 300 Hz to 2.4 kHz (key-tracked 30 %): centroid 261 to 631 Hz; level -25.6 to -19.4 LUFS.
- **Swell**: the attack 0.7 to 4 s and the release 1.8 to 6 s: time to come within 6 dB of the sustain 305 to 1220 ms,
  release to -30 dB 655 to 2130 ms.

**morph-lead** (saved 0, 0.5, 0.2, 0, 0.1)

The listener wrote (December 15, 2026): "A bright horn quality and very audible portamento. Too playful here." Lane SNG
(the same day) shortened the glide from 45 to 15 ms and saved the Chorus macro at 0.1 (it was 0.3), keeping the
morph: a legato C4 to G4 now moves 10 % to 90 % of the way in 13 ms (37 ms before; harmonic 3 followed in 16 ms
frames); on a held C4 the chorus's part of the sound (the patch minus the patch with Chorus at 0) is 30.2 dB under the
rest (20.6 dB before), and the slow level wobble of the note is 0.19 dB (standard deviation of a 50 ms RMS; 0.28 dB
before, 0.17 dB with no chorus). Level matched again (master -8.4 to -8.9 dB).

- **Morph** (and the mod wheel, added): spectrum A (harmonic 3 strong, 4 weak) to B (4 strong, 3 weak). Harmonic 3 at
  0, -1.5, -26.9 dB of the strongest at 0, 0.5, 1; harmonic 4 at -43.6, -3.6, -0.7 dB; level within 0.4 LU.
- **Tone**: a low-pass 400 Hz to 4 kHz: energy above 2 kHz -37.2 to -14.6 dB; level jumps 2.7 LU between 0 and 0.25,
  flat after.
- **Edge**: the filter's drive and resonance: above 2 kHz -23.9 to -14.9 dB, centroid 615 to 768 Hz; level +2.8 LU.
- **Attack**: the amplitude attack 6 to 658 ms (rise to -3 dB measured 4 to 366 ms); a note takes it at its start.
- **Chorus** (lane VIA: a fifth global effect, before the ending): a stereo chorus (0.8 Hz, depth 40 %, 9 ms), its mix
  0 to 50 %: side against mid -12.8 to -9.2 dB, left-right correlation 0.92 to 0.80; level -22.4 to -24.6 LUFS (the
  chorus's output is the dry plus the taps halved, so a wetter mix is quieter; a compensation on the source would
  change how hard Edge drives the filter, so it is left).

**bent-bass** (saved 0.3, 0.5, 0.3, 0.4)

The listener wrote (December 15, 2026): "Rounded short driven buzz." (They kept their own bass patch in the song, since
the starter's second macro means something else.) Unchanged.

- **Edge**: a soft drive above 140 Hz with its tone at 2.4 kHz, so it adds mids and presence and leaves the sub
  clean: 2.4-5 kHz -43.9 to -29.6 dB of the whole (between 0 and 0.25 it dips 4 dB first), 300 Hz-2 kHz -11.0 to -9.5
  dB, below 80 Hz -3.4 to -5.9 dB; level -23.2 to -18.6 LUFS (+4.6 LU). The demo pushes it in the gaps and eases it
  back under the (imagined) singer.
- **Sub**: the sine an octave down: below 80 Hz -6.3 to -1.8 dB, centroid 157 to 90 Hz; level +1.8 LU.
- **Pluck**: a shorter filter envelope and a lower sustain: level 1.1 s after the start -3.8 to -6.2 dB under the
  attack; level -21.6 to -25.5 LUFS.
- **Tone**: the low-pass 380 Hz to 1.5 kHz: centroid 109 to 149 Hz, 2.4-5 kHz -54.5 to -36.4 dB; level within 0.4 LU.

**bell-glass** (saved 0.5, 0.1, 0, 0)

The listener wrote (December 15, 2026): "Pretty glassy metallic decay, sharp top on the high hits." Lane SNG (the same
day) added a second low-pass after the strike's that follows the key down an octave per octave played (14 kHz at C4,
7 kHz at C5, 3.5 kHz at C6; one route from `key`), so the glass's upper partials on the high notes are taken down and
the notes at C5 and below change little. On the demo, the share of each window's energy per octave band, before to
after (the 1-2 kHz band holds C6's fundamental):

| Demo note | Window | 2-4 kHz | 4-8 kHz | 8-16 kHz |
| --- | --- | --- | --- | --- |
| C6, velocity 127 (Hardness 0.83) | first 100 ms | -19.7 to -22.2 dB | -26.9 to -34.9 | -42.1 to -56.1 |
| | 100 to 600 ms | -23.5 to -26.1 | -31.3 to -38.8 | -56.0 to -67.3 |
| G5, 110 | first 100 ms | -23.8 to -25.5 | -34.1 to -40.4 | -63.3 to -64.2 |
| E5, 95 | first 100 ms | -24.5 to -25.4 | -36.9 to -40.5 | -65.2 to -65.4 |
| C5, 80 | first 100 ms | -30.7 to -31.4 | -47.9 to -48.5 | -65.5 to -65.7 |

The demo's loudness is unchanged (-18.5 LUFS); level matched again (master -11.2 to -11.0 dB). The measures below are at
C5, where the new filter is at 7 kHz.

- **Hardness**: the strike's low-pass 1.2 to 16 kHz and the bell's upper modes ring longer: 2-8 kHz in the first
  50 ms -29.5 to -24.3 dB of the whole (most of it below 0.5); level -23.9 to -22.6 LUFS.
- **Damping**: time to fall 30 dB 0.66 to 0.20 s; level -22.2 to -30.9 LUFS.
- **Inharmonic**: the bell's modes leave their ratios (Rings-style structure): its 523 Hz mode moves to 490 Hz and the
  628 Hz mode to 552 Hz; level within 2.2 LU.
- **Size**: the bell (not the glass) down an octave: its 628 Hz mode moves to 314 Hz; level -22.9 to -28.5 LUFS.

**mallet** (saved 0.2, 0.1, 0, 0.5)

The listener wrote (December 15, 2026): "Hollow bright drops. I would try more wood and less high ping." Lane SNG (the
same day) made the bar's upper modes quieter (-5, -11, -17, -23 dB against the first; they were -3, -6, -9, -12) and
shorter (700, 300, 150, 90 ms; they were 1.1 s, 600, 320, 200 ms; the first 1.8 s, was 2.2), let the higher modes die
sooner (`brightness` 70 %, was 100) and softened the strike (its low-pass 3 kHz opening to 8 kHz at full velocity; it
was 4 to 12 kHz). Single notes at the saved macros, before to after:

| Note | First 100 ms above 2 kHz | Centroid, first 100 ms | Modes 2, 3, 4, 5 against mode 1 (20-250 ms) | Above 2 kHz falls 30 dB in |
| --- | --- | --- | --- | --- |
| C4, velocity 100 | -32.1 to -54.2 dB | 326 to 284 Hz | -11.6, -25.4, -47.7, -56.8 to -18.0, -46.0, -73.5, -84.2 dB | 205 to 140 ms |
| C5, 110 | -23.6 to -37.7 dB | 649 to 574 Hz | -11.0, -32.7, -39.0, -62.0 to -17.4, -53.1, -70.7, -90.5 dB | 330 to 285 ms |

On the demo's 16 notes the first 100 ms above 2 kHz averages -53.2 dB of the window (-32.5 before; the loudest note
-17.0, was -5.5). The whole note still falls 30 dB in about the same time (C4: 450 to 435 ms): the first mode carries
the ring. Level matched again (master 0.4 to 0.7 dB).

- **Position**: where the bar is struck: the second mode (722 Hz) weakens; attack centroid 287 to 263 Hz, peak -6.3
  to -8.6 dBFS; level within 0.2 LU.
- **Damping**: time to fall 30 dB 0.38 to 0.12 s; level -21.3 to -26.6 LUFS.
- **Stiffness**: the second mode's ratio moves up: 722 Hz to about 1456 Hz at C4 (not evenly: 737, 797, 986 Hz on the
  way); level within 0.2 LU.
- **Body**: a key-tracked comb (a resonator tube) from no feedback to 97 %: attack centroid 305 to 287 Hz, peak -4.7
  to -10.4 dBFS; level -21.9 to -23.8 LUFS; ring time almost unchanged (0.35 to 0.41 s to -30 dB).

**plucked-string** (saved 0.2, 0.2, 0, 0.3)

The listener wrote (December 15, 2026): "A convincing finger-like attack and a warm, hollow, long lower note. A good
starting point for the answering figure." Unchanged.

- **Position**: plucked 10 % to 30 % along the string: the notches move down (harmonic 3 -9.2 to -25.9 dB under the
  fundamental) and the fundamental grows: level -32.0 to -25.3 LUFS (+6.7 LU, the largest level change of any macro).
- **Damping**: the upper partials die faster (30 to 100 %): harmonic 6 -35.7 to -64.4 dB in the first 300 ms; the
  fundamental's decay stays 3 s, level within 0.9 LU.
- **Stiffness**: 25 % to 85 % (a stiff string's sharp upper partials): partial 4 +0.2 to +39 cents, partial 6 -0.8 to
  +72 cents at C3; the first quarter changes little (+4 cents at partial 4). Level flat.
- **Body**: the fixed body modes (about 100, 200, 250, 400, 550 Hz) mixed in, 0 to 60 %: harmonic 2 of C3 -5.8 to
  +2.1 dB, ring to -30 dB 1.30 to 1.02 s; level dips 2 LU in the middle and returns.

## Level, peaks and CPU

- **Level-matched**: each patch's reference phrase (four notes, C E G E, 1 s each in its register at velocity 100;
  the choir a held four-note chord) reads -23.0 LUFS (±0.07), set by `master.level`, with no limiting.
- **Full polyphony at full velocity** (every voice struck at once at velocity 127; the mono patches a fast phrase at
  127): sample peaks stay at or under the safety's -1 dBFS ceiling by construction, true peaks at most -0.73 dBTP. The
  leads, the bass and the choir never reach the limiter. The struck patches do: 12 bells at once would peak at +7.0
  dBFS (the limiter takes 8.0 dB off for 8 % of the clip; +6.7 and 7.7 dB before lane SNG's change), 12 mallets +5.8
  (6.8 dB, 5 %; +5.2 and 6.2 dB before), 8 plucked strings +10.6 (11.6 dB, 12 %). The plucked-string demo's arpeggio touches it too (1.3 dB).
- **CPU** (`enth bench`, wall clock, median of three, on a 12-thread laptop that was busy with other builds, load about
  9; so these are upper bounds): one voice with the ending: sung-lead 1.70 µs per sample (12x real time on one core),
  choir-pad 1.17, morph-lead 0.98, bent-bass 0.77, bell-glass 0.64, mallet 0.55, plucked-string 0.69. At full
  polyphony per voice-sample: choir-pad 8 voices 245 ns (10.6x real time), bell-glass 12 voices 80 ns (21.6x), mallet
  12 voices 90 ns (19.3x), plucked-string 8 voices 135 ns (19.3x): every patch's whole polyphony plays in real time on
  one core with room to spare.
- **Lane SNG's sung lead** (8 modulators and 49 routes, against 5 and 23): its fast full-velocity phrase peaks at
  -8.4 dBFS with no limiting; one voice with the ending measured 994 ns per sample, the old patch 994 ns, in an
  interleaved pair of `enth bench` runs on the same busy laptop (load about 11; an earlier pair under more load read
  1308 ns for the new and 2029 ns for the old, so the wall clock cannot tell them apart here).

## Checked

- **The plugin plays them as the CLI does.** `checks/` holds, per patch, a short performance with a jump of every
  macro, the mod wheel, a bend, channel pressure and CC 74 (`checks/<name>.perf.json`), the same as a golden case
  with the patch inline (`checks/cases/`), and the hash of `enth render`'s 32-bit float WAV of it
  (`checks/expected/`). `enth-test-host cli-equal target/bundled/enth-plugin.clap --cases content/starters/checks/cases
  --expected content/starters/checks/expected --min-compared 7` plays each case through the plugin's CLAP entry at host
  blocks of 1, 64, 100 and 4096 samples: all seven equal, bit for bit. (`cargo xtask bundle --release` and `cargo build
  --release -p enth-test-host` first; `python3 tools/make_checks.py ENTH` rewrites the hashes after a patch changes.)
  Since lane PLG `cargo xtask host-render` (the full gate) runs this check after the engine's cli-equal cases. Since
  lane TST a check is tied to the patch that ships: `enth-golden`'s `tests/starter_checks.rs` (every gate that touches
  the starters) fails when a starter has no check, when a check's inline patch is not `<name>.patch.json`, or when its
  expected hash is not the engine's render of the case, and says to run `make_checks.py`.
- **In REAPER** (7.82, CLAP, the repository's headless harness): `sung-lead` and `plucked-string` loaded as plugin
  state, 32 short notes rendered offline, saved, reopened in a new process and rendered again. Notes 2 to 32 are within
  0.09 dB in level and 1.2 Hz in spectral centroid of `enth render` of the same notes, the loudness within 0.05 LU,
  and the patch REAPER saves is the starter (`enth diff`: the same). Not bit-identical: REAPER restarts the plugin
  about 30 ms into an offline render. (Run once by giving the harness's `wt` scenario these patches; there is no
  committed scenario for the starters.)
- **The editor opens them** (`crates/enth-ui/tests/starters.rs`): a card for every module, the four named macros on
  the macro bar under the header, and a drag on each moves that macro only. In the default 1200 x 800 window the
  generic cards of the hidden kinds draw their first parameters (the rest behind "More"); a tall voice-effect card can
  push the next one out of view (`modal` under `string` in the plucked string, `modal` under the filter in the bell),
  and the effect column shows `width` and the top of `reverb_send`, with `delay_send` and `safety` below the edge.

## What nobody verified

- One listener heard the seven patches as lane PST and lane VIA left them (December 15, 2026). Nobody has listened
  to lane SNG's changes: the sung lead's closure, pickup, drift, late vibrato and pitch-following formants, the morph
  lead's shorter glide and lower chorus, the bell's key-tracked top and the mallet's quieter, shorter upper modes.
  Whether a range is musical and whether the sung lead's new onset and closure read as a consonant are open; the
  listener heard the choir as "closer to high strings than a group forming consonants".
- The levels are matched by loudness (BS.1770) on one phrase per patch; a listener may find the struck patches louder
  or quieter than the measure says.
- The demos were written, not played: their timing and moves are guesses at musical use.

## Files

- `<name>.patch.json`: the patches; `<name>.perf.json`: their demos; `checks/`: the plugin = CLI cases.
- `tools/make_starters.py` writes the patches (it synthesises the two source sounds of the morph lead and reads them
  with `enth spectrum`, so it needs `ENTH`); `tools/demos.py` the demos; `tools/make_checks.py` the checks;
  `tools/measure/` the sweeps, the level match and the CPU and peak runs behind this page (numpy and scipy).
