# Starting patches (lane PST, 2026-12-15)

**Nobody has listened to these.** Every number on this page is a measurement of a render, not a judgement of how
anything sounds. Treat them as starting points to audition, not as finished sounds.

Seven playable instruments built from this week's modules, for an agent working with a musician: each has four named
macros, a demo performance, a level matched to the others, and the same ending (`width`, a `reverb_send`, a
`delay_send` and the `safety` limiter). Most of their module kinds are hidden from `enth modules` and the editor's Add
menu; the patches, the CLI and the plugin play them all.

| Patch | For | Voices | Macros (1 to 4) | Pressure / timbre |
| --- | --- | --- | --- | --- |
| `sung-lead` | a sung line: `glottis` into a `vocal` formant filter | 1, legato, 70 ms glide | Vowel, Breath, Effort, Vibrato (also the mod wheel) | pressure: effort, level and vibrato; timbre: vowel |
| `choir-pad` | slow choir chords: one `pad` (PADsynth) voice per note | 8 | Vowel, Ensemble, Brightness, Swell | pressure: brightness and level; timbre: vowel |
| `morph-lead` | a lead moving between two measured spectra (`spectrum`) | 1, legato, 45 ms glide | Morph (also the mod wheel), Tone, Edge, Attack, Chorus | none |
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
state or an RPN 0 message sets another); a patch cannot carry it. The demos use 2. For deeper bass scoops set the
instance's range (RPN 0) and the performance's `bend_range` to the same value, or use a note's own `pitch` curve (a
CLAP note expression in the plugin), as the bass demo's last note does for its one-octave drop.

## The macros, measured

Each macro alone from 0 to 1, the others at their saved values, at velocity 100 (single notes: C4 for the leads and
the mallet, E2 for the bass, C5 for the bell, C3 for the plucked string, a C major chord for the choir). LUFS is the
loudness of the note's window; "peak" is the sample peak. No macro end made the limiter act in these renders.

**sung-lead** (saved 0.5, 0.2, 0.4, 0.3)

- **Vowel**: the formants slide in a straight line from [u] (300, 870, 2240 Hz) through about [ʊ] to [ɑ] (730, 1090,
  2440 Hz), as written in the routes. Spectral centroid 276 to 676 Hz; level -23.3 to -19.4 LUFS (it rises with the
  vowel; 3.9 LU at C4, more at higher notes).
- **Breath**: the noise between the harmonics, -35.9 to -26.3 dB under them; level flat (0.0 LU).
- **Effort**: lax and breathy at 0 (glottis Rd 1.7), pressed at 1 (Rd 0.55), the glottis level and tilt moving with
  it. H1-H2 +5.0 to -7.9 dB, centroid 339 to 525 Hz; level -25.2, -21.6 at 0.5, -22.4 at 1 (a pressed glottis has less
  power, so the level peaks in the middle).
- **Vibrato** (and the mod wheel and pressure, added; lane VIA): how deep a 5.4 Hz vibrato goes, through a route's via
  (`lfo1 -> glottis1.fine via env2`; env2 holds its sustain, which the macro drives 60 %, the wheel and pressure 40 %
  each, summed and clamped), plus a little of the glottis's irregular flutter. The 5.4 Hz component 0.4 to 32 cents
  (half peak-to-peak, a sine fit to the pitch track), pitch deviation 2.1 to 24.9 cents RMS; with the macro at 0, the
  wheel or pressure at full gives 21 cents, all three at full 54; level flat. (Before lane VIA the macro moved only
  the flutter, and the 5.4 Hz vibrato stayed at about 6 cents at every setting.)
- Onset: two one-shot MSEGs at each note-on bring the voice in between 24 and 84 ms while a frication burst (the
  vocal filter's consonant noise at 4.5 kHz) and extra breath fall away: in the first 40 ms the 3-8 kHz band is 10 dB
  under the whole, against 39 dB under it in the sustain. A legato C4 to G4 glides 10 % to 90 % in 58 ms.

**choir-pad** (saved 0.3, 0.4, 0.5, 0.3)

- **Vowel**: "ah" to "oo" (the morph between lane PAD's two choir profiles): centroid 445 to 314 Hz, harmonic 5 against
  1 from -2.2 to -6.1 dB; level -22.8 to -20.4 LUFS.
- **Ensemble**: the pad's stereo spread and the width above 180 Hz: side against mid -9.0 to -2.1 dB, left-right
  correlation 0.78 to 0.24 (never negative); level flat. Below 180 Hz the sound stays mono.
- **Brightness**: a low-pass, 300 Hz to 2.4 kHz (key-tracked 30 %): centroid 261 to 631 Hz; level -25.6 to -19.4 LUFS.
- **Swell**: the attack 0.7 to 4 s and the release 1.8 to 6 s: time to come within 6 dB of the sustain 305 to 1220 ms,
  release to -30 dB 655 to 2130 ms.

**morph-lead** (saved 0, 0.5, 0.2, 0, 0.3)

- **Morph** (and the mod wheel, added): spectrum A (harmonic 3 strong, 4 weak) to B (4 strong, 3 weak). Harmonic 3 at
  0, -1.5, -26.9 dB of the strongest at 0, 0.5, 1; harmonic 4 at -43.6, -3.6, -0.7 dB; level within 0.4 LU.
- **Tone**: a low-pass 400 Hz to 4 kHz: energy above 2 kHz -37.2 to -14.6 dB; level jumps 2.7 LU between 0 and 0.25,
  flat after.
- **Edge**: the filter's drive and resonance: above 2 kHz -23.9 to -14.9 dB, centroid 615 to 768 Hz; level +2.8 LU.
- **Attack**: the amplitude attack 6 to 658 ms (rise to -3 dB measured 4 to 374 ms); a note takes it at its start.
- **Chorus** (lane VIA: a fifth global effect, before the ending): a stereo chorus (0.8 Hz, depth 40 %, 9 ms), its mix
  0 to 50 %: side against mid -12.8 to -9.2 dB, left-right correlation 0.92 to 0.80; level -21.9 to -24.1 LUFS (the
  chorus's output is the dry plus the taps halved, so a wetter mix is quieter; a compensation on the source would
  change how hard Edge drives the filter, so it is left).

**bent-bass** (saved 0.3, 0.5, 0.3, 0.4)

- **Edge**: a soft drive above 140 Hz with its tone at 2.4 kHz, so it adds mids and presence and leaves the sub
  clean: 2.4-5 kHz -43.9 to -29.6 dB of the whole (between 0 and 0.25 it dips 4 dB first), 300 Hz-2 kHz -11.0 to -9.5
  dB, below 80 Hz -3.4 to -5.9 dB; level -23.2 to -18.6 LUFS (+4.6 LU). The demo pushes it in the gaps and eases it
  back under the (imagined) singer.
- **Sub**: the sine an octave down: below 80 Hz -6.3 to -1.8 dB, centroid 157 to 90 Hz; level +1.8 LU.
- **Pluck**: a shorter filter envelope and a lower sustain: level 1.1 s after the start -3.8 to -6.2 dB under the
  attack; level -21.6 to -25.5 LUFS.
- **Tone**: the low-pass 380 Hz to 1.5 kHz: centroid 109 to 149 Hz, 2.4-5 kHz -54.5 to -36.4 dB; level within 0.4 LU.

**bell-glass** (saved 0.5, 0.1, 0, 0)

- **Hardness**: the strike's low-pass 1.2 to 16 kHz and the bell's upper modes ring longer: 2-8 kHz in the first
  50 ms -29.1 to -23.5 dB of the whole (most of it below 0.5); level -24.0 to -22.7 LUFS.
- **Damping**: time to fall 30 dB 0.66 to 0.20 s; level -22.3 to -31.0 LUFS.
- **Inharmonic**: the bell's modes leave their ratios (Rings-style structure): its 523 Hz mode moves to 490 Hz and the
  628 Hz mode to 552 Hz; level within 2.2 LU.
- **Size**: the bell (not the glass) down an octave: its 628 Hz mode moves to 314 Hz; level -23.0 to -28.8 LUFS.

**mallet** (saved 0.2, 0.1, 0, 0.5)

- **Position**: where the bar is struck: the second mode (722 Hz) weakens; attack centroid 343 to 269 Hz, peak -5.3
  to -9.2 dBFS; level within 0.6 LU.
- **Damping**: time to fall 30 dB 0.39 to 0.14 s; level -21.6 to -26.7 LUFS.
- **Stiffness**: the second mode's ratio moves up: 722 Hz to about 1456 Hz at C4 (not evenly: 737, 797, 986 Hz on the
  way); level within 0.6 LU.
- **Body**: a key-tracked comb (a resonator tube) from no feedback to 97 %: attack centroid 377 to 335 Hz, peak -4.6
  to -10.2 dBFS; level -21.9 to -24.2 LUFS; ring time almost unchanged (0.36 to 0.41 s to -30 dB).

**plucked-string** (saved 0.2, 0.2, 0, 0.3)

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
  leads, the bass and the choir never reach the limiter. The struck patches do: 12 bells at once would peak at +6.7
  dBFS (the limiter takes 7.7 dB off for 8 % of the clip), 12 mallets +5.2 (6.2 dB), 8 plucked strings +10.6 (11.6 dB,
  12 %). The plucked-string demo's arpeggio touches it too (1.3 dB).
- **CPU** (`enth bench`, wall clock, median of three, on a 12-thread laptop that was busy with other builds, load about
  9; so these are upper bounds): one voice with the ending: sung-lead 1.70 µs per sample (12x real time on one core),
  choir-pad 1.17, morph-lead 0.98, bent-bass 0.77, bell-glass 0.64, mallet 0.55, plucked-string 0.69. At full
  polyphony per voice-sample: choir-pad 8 voices 245 ns (10.6x real time), bell-glass 12 voices 80 ns (21.6x), mallet
  12 voices 90 ns (19.3x), plucked-string 8 voices 135 ns (19.3x): every patch's whole polyphony plays in real time on
  one core with room to spare.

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

- Nobody has listened: not the vowels, the choir, the morph, the bass's edge under a voice, the bells, the bar or the
  string. Whether a range is musical, whether the onset of the sung lead reads as a consonant, whether the pad's
  ensemble sounds like a choir, are all open.
- The levels are matched by loudness (BS.1770) on one phrase per patch; a listener may find the struck patches louder
  or quieter than the measure says.
- The demos were written, not played: their timing and moves are guesses at musical use.

## Files

- `<name>.patch.json`: the patches; `<name>.perf.json`: their demos; `checks/`: the plugin = CLI cases.
- `tools/make_starters.py` writes the patches (it synthesises the two source sounds of the morph lead and reads them
  with `enth spectrum`, so it needs `ENTH`); `tools/demos.py` the demos; `tools/make_checks.py` the checks;
  `tools/measure/` the sweeps, the level match and the CPU and peak runs behind this page (numpy and scipy).
