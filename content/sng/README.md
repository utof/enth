# Sung lead phrase kit (lane SNG, 2026-12-15)

**Nobody has listened to these yet.** The numbers below are measurements of renders, not a verdict. The kit answers
the first listening review (December 15, 2026, [agent feedback backlog](../../docs/agent-feedback-backlog.md)), whose
listener asked for "a phrase demo with a dry stem and an in-context version", with "a short consonant closure
between two vowels, an airy pickup and an irregularly fading held note", to "compare vibrato onset and
pitch-dependent formant movement before adding more generators". Of the sung-lead starter the same listener wrote:
"Add a demo with a brief tongue closure and voicing that restarts under the breath."

Nothing here is audio: `python3 make_kit.py` writes the patches and the four performances, byte for byte the files
here; `python3 make_kit.py --mix ENTH` also renders `clips/` (the dry stems and the in-context mixes, 32-bit WAVs, not
committed). Every sound is synthesised by `enth`.

## What is compared

Seven versions of the [sung-lead starter](../starters/README.md), from `sung_lead(features)` in
[make_starters.py](../starters/tools/make_starters.py). `before` is the starter as it was (lane PST's patch with lane
VIA's vibrato via); each of the five additions alone on top of it; `after` all five, which is the starter now. No new
module: every addition is routes, vias, modulators and timed macro moves on the kinds the starter already had
(`glottis` into a cascade `vocal`).

| Version | What it adds, and how |
| --- | --- |
| `before` | the old starter: two one-shot MSEGs bring the voicing in over 25-85 ms under a consonant puff; a 5.4 Hz LFO on `glottis1.fine` through `env2` (Vibrato macro, wheel, pressure) |
| `closure` | **Closure**, macro 5 (new; the four other names are unchanged): toward 1 it takes 65 % off the glottis level (`macro5 -> glottis1.level -65`: the voicing is gone by 0.74 at the saved Effort, a voice bar left at 1), raises Rd 30 % (breathier) and the breath through the formants 20 %, moves F2 up 0.9 octave and F3 0.2 octave toward an alveolar stop's loci, and takes F1 to the [u]'s 300 Hz whatever the vowel (`macro5 -> vocal1.f1` with the Vowel macro's F1 depth negated, `via macro1`) |
| `pickup` | one one-shot MSEG (`mseg1`, 300 ms: 0 until 30 %, up to 100 at 50 %) gates the voicing (and Effort's and pressure's share of it, through `via mseg1`) while it lifts the breath through the formants (14 % at the start, `mseg1 -> vocal1.breath -14`) and starts the glottis breathy (Rd 2.4 easing to 1.7); `macro2 -> mseg1.length` (Breath 0 to 1: the lead an octave longer) and `velocity -> mseg1.length` (a harder note, a shorter lead) set the lead time. It restarts at every articulated note-on, so a note after a gap is another pickup |
| `fade` | two smooth random LFOs (`lfo2` 0.45 Hz, `lfo3` 1.3 Hz) drift the glottis level (±6 % and ±3 %), Rd (∓3 %, ±2 %), the glottis breath (±2 %), F1 (±1 %, ∓0.7 %) and F2 (±1 %); the voicing goes through `env1` twice (`env1 -> glottis1.level via mseg1`, and Effort's and pressure's level and Rd routes `via env1`), so when `env1` falls the voicing falls twice as fast in dB as the breath and turns laxer; Effort below 0.4 lowers `env1`'s sustain (60 % at 0, through `macro3 -> env1.sustain`); the breath through the formants rises as `env1` falls (`env1 -> vocal1.breath -12` over a base of 12 %); release 420 ms (was 260) |
| `vibrato` | an MSEG (`mseg3`, one shot, 1.6 s: nothing for 350 ms, an S-curve to full by 1.2 s) replaces the Vibrato macro as `env2`'s source, with the macro as its via (`mseg3 -> env2.sustain 60 via macro4`); the wheel and pressure still add at once (lane VIA's routes kept); `lfo2` drifts the depth (±8 % of `env2`, via `mseg3`) and `lfo3` the rate (±0.6 % of the rate's range, about ±5 %) |
| `formants` | `env3` holds clamp(0.025 + key − 0.167·Vowel − 0.083·timbre) (an ADSR with attack and decay 0 used as a clamp): 0 until the note nears the vowel's F1, then it grows with pitch and raises F1 (`env3 -> f1 100`) and every formant (`env3 -> shift 100`, F2 and F3 taken back by −100), so F1 stays above the fundamental; these four routes go through `mseg1` (see below); a small general rise of every formant with pitch (`key -> shift 25`, 1.2 semitones per octave, was 60) replaces `key -> f1 100`; the Vowel macro (and timbre at half) adds glottal tilt (15 %), and `key -> vocal1.resonance -100` widens the formants with pitch (35 % at C3, 15 % at C5), both for the vowel's level across pitch |
| `after` | all five (eight modulators: `env1`, `lfo1`, `mseg1`, `env2`, `mseg3`, `lfo2`, `lfo3`, `env3`; 49 routes, 15 with a via) |

**The phrase** (`phrase.perf.json`, 7.2 s, seed 15, the same for every version, so the fundamentals are the same): an
airy pickup into an open [a] on C4 (0.30 s, velocity 96); the closure as a gesture an agent places between two notes:
Closure 0 to 1 over 1.44-1.50 s while the vowel starts toward [u], note-off at 1.50 s, a 60 ms gap, the second note
(G4, velocity 100) at 1.56 s, Closure back to 0 by 1.64 s; then the long [u] with the Vibrato macro at 0.5, softened
from 3.6 s (Effort 0.45 to 0.05, Breath 0.2 to 0.45), its note-off at 6.0 s and its release. `phrase-legato.perf.json`
is the same with the notes overlapping (C4 off at 1.62 s): the Closure macro alone, as a hand plays it, nothing
retriggered.

**Dry and in context.** `patches/dry/` are the versions without their reverb and delay sends (width and safety kept):
the dry stems. `patches/full/` have the whole ending, as the starter plays; the in-context mixes put them over a
backing made with the starters: `choir-pad` (C3 G3 E4, then B2 G3 E4 at 1.5 s; Vowel 0.6) at −4 dB and `bent-bass`
(C2, then E2 at 1.56 s) at −6 dB. Each version's master level puts its dry stem within 0.5 LU of `before`'s
(`MATCH_DB` in `make_kit.py`; measured below: within 0.01 LU).

## Listen

From this folder, with `ENTH` the `enth` binary (mono 16-bit 24 kHz clips, each level-matched to −20 LUFS; the
in-context lines need `python3 make_kit.py --mix $ENTH` first):

```sh
# the dry stems, all seven in one file (before, the five one at a time, after)
$ENTH audition patches/dry/before.patch.json patches/dry/closure.patch.json patches/dry/pickup.patch.json patches/dry/fade.patch.json patches/dry/vibrato.patch.json patches/dry/formants.patch.json patches/dry/after.patch.json --labels before,closure,pickup,fade,vibrato,formants,after --perf phrase.perf.json --concat --out clips/dry
# before against after, dry
$ENTH audition patches/dry/before.patch.json patches/dry/after.patch.json --labels before,after --perf phrase.perf.json --concat --out clips/dry-pair
# one addition against before (closure, pickup, fade, vibrato or formants)
$ENTH audition patches/dry/before.patch.json patches/dry/closure.patch.json --labels before,closure --perf phrase.perf.json --concat --out clips/dry-closure
# in context: the full patches over the pad and the bass
$ENTH audition clips/mix-before.wav clips/mix-after.wav --labels before,after --signals mix,mix --dur 7.2 --concat --out clips/context
$ENTH audition clips/mix-before.wav clips/mix-closure.wav clips/mix-pickup.wav clips/mix-fade.wav clips/mix-vibrato.wav clips/mix-formants.wav clips/mix-after.wav --labels before,closure,pickup,fade,vibrato,formants,after --signals mix,mix,mix,mix,mix,mix,mix --dur 7.2 --concat --out clips/context-all
# the closure played by hand (one macro in a slurred line)
$ENTH audition patches/dry/before.patch.json patches/dry/after.patch.json --labels before,after --perf phrase-legato.perf.json --concat --out clips/legato
```

What to listen for: whether the break between the two vowels reads as a tongue closure (and which: the gesture
version is closer to an aspirated stop, the slurred one to a voiced stop or a tap), whether the breath comes back
before the voicing and the voicing fades in under it; whether the first note starts on air; whether the long note
moves (slowly, irregularly) and ends on its air rather than on a straight fade; whether the vibrato's late start is
heard on the long note; whether the [u] at G4 and the vowels at high notes hold their level and colour (the pitch
table below). For a blind test, copy the patches under neutral names first.

## Measured

`python3 measure.py ENTH` (numpy, scipy; about 4 minutes) renders every version with `enth render` and prints the
tables below. Voice and breath are told apart by twin renders (the noise paths are linear, so a render with every
noise amount at 0 is the voice and the difference is the breath; effects removed for these); formants are read by LPC
from the tract alone (the glottis silent, the vocal filter's breath at 100 %). Measured with the release build of
`edbf1686` plus this lane's patches.

### Levels and fundamentals (phrase.perf.json)

| Version | Dry stem LUFS | Dry peak dBFS | Full lead LUFS | f0 median, C4 | f0 median, G4 |
| --- | --- | --- | --- | --- | --- |
| `before` | −17.87 | −11.5 | −17.72 | −1.1 ct | +0.6 ct |
| `closure` | −17.87 | −11.6 | −17.71 | −1.1 ct | +0.6 ct |
| `pickup` | −17.87 | −11.5 | −17.72 | −1.1 ct | +0.6 ct |
| `fade` | −17.87 | −11.0 | −17.70 | −1.1 ct | +0.4 ct |
| `vibrato` | −17.87 | −11.8 | −17.66 | −1.4 ct | +0.4 ct |
| `formants` | −17.87 | −10.9 | −17.73 | −1.1 ct | +0.5 ct |
| `after` | −17.88 | −10.7 | −17.64 | −1.3 ct | +0.3 ct |

The in-context mixes read −16.31 to −16.52 LUFS (backing −22.2 LUFS alone), peaks −7.1 to −7.4 dBFS.

### The closure in the phrase (the gesture: Closure and a 60 ms gap)

dB against the first vowel's voice (1.0-1.35 s); times from the second note-on (1.56 s). "Voice off" counts the time
the voice is more than 30 dB down between 1.3 and 2.0 s.

| Version | Voice at 1.50 s | Voice off | Breath peak | Breath in the gap (1.52-1.56 s) | Voice back within 6 dB | F1 / F2 at 1.42, 1.50, 1.75 s |
| --- | --- | --- | --- | --- | --- | --- |
| `before` | +1.1 dB | 0 ms | −18.9 dB at +22 ms | −46.8 dB | 50 ms | 654 / 1047, 470 / 1064, 404 / 1042 Hz |
| `closure` | −14.1 dB | 85 ms | −15.9 dB at +10 ms | −38.7 dB | 70 ms | 654 / 1047, 284 / 1586, 404 / 1042 Hz |
| `pickup` | +1.1 dB | 75 ms | −21.5 dB at +22 ms | −46.8 dB | 115 ms | 654 / 1047, 470 / 1064, 404 / 1042 Hz |
| `fade` | +1.2 dB | 0 ms | −17.8 dB at +22 ms | −36.3 dB | 50 ms | 660 / 1039, 480 / 1059, 404 / 1026 Hz |
| `vibrato` | +1.1 dB | 0 ms | −18.9 dB at +22 ms | −46.7 dB | 50 ms | 654 / 1047, 470 / 1064, 404 / 1042 Hz |
| `formants` | +1.4 dB | 0 ms | −18.9 dB at +10 ms | −46.1 dB | 50 ms | 654 / 1047, 470 / 1064, 426 / 907 Hz |
| `after` | −15.6 dB | 138 ms | −16.7 dB at +10 ms | −29.4 dB | 117 ms | 660 / 1039, 292 / 1577, 426 / 895 Hz |

### The Closure macro alone in a slurred line (the hand's timing)

C4 [a] slurred into G4 [u]; Closure 0 to 1 in 20 ms at 1.44 s, held 50 ms, back to 0 over the opening time; dB
against the vowel's voice; times from the start of the opening.

| Version | Opening | Voice closed | Breath closed | Voice −20 dB | Voice −6 dB | Breath above the voice |
| --- | --- | --- | --- | --- | --- | --- |
| `closure` | 30 ms | −22.7 dB | −25.3 dB | 8 ms | 30 ms | 0 ms |
| `closure` | 90 ms | −22.8 dB | −25.2 dB | 12 ms | 57 ms | 0 ms |
| `closure` | 200 ms | −22.8 dB | −25.2 dB | 20 ms | 100 ms | 0 ms |
| `after` | 30 ms | −31.5 dB | −23.5 dB | 10 ms | 28 ms | 5 ms |
| `after` | 90 ms | −31.5 dB | −23.4 dB | 18 ms | 57 ms | 8 ms |
| `after` | 200 ms | −31.5 dB | −23.4 dB | 30 ms | 107 ms | 12 ms |

### The pickup's lead (one C4 at 0.2 s)

Times from the note-on; the breath's peak before the voicing, against the held voice.

| Version | Breath | Velocity | Voice −20 dB | Voice −6 dB | Breath before the voice |
| --- | --- | --- | --- | --- | --- |
| `before` | 0.2 | 100 | 5 ms | 50 ms | none |
| `after` | 0 | 40 | 95 ms | 122 ms | −15.1 dB |
| `after` | 0 | 100 | 80 ms | 102 ms | −16.7 dB |
| `after` | 0 | 127 | 75 ms | 95 ms | −17.4 dB |
| `after` | 0.2 | 40 | 110 ms | 138 ms | −14.7 dB |
| `after` | 0.2 | 100 | 92 ms | 118 ms | −16.3 dB |
| `after` | 0.2 | 127 | 87 ms | 110 ms | −17.0 dB |
| `after` | 1 | 40 | 188 ms | 238 ms | −13.5 dB |
| `after` | 1 | 100 | 160 ms | 202 ms | −15.1 dB |
| `after` | 1 | 127 | 150 ms | 190 ms | −15.7 dB |

### A held G4 (8 s, saved macros; Vibrato 0.5 for the vibrato columns)

Modulation: the RMS of each trajectory, less its straight line, over 1.5-7.5 s in three bands (0.1-1 / 1-3 / 3-8 Hz);
level in dB (40 ms frames), H1−H2 in dB, spectral centroid in semitones. Vibrato: half peak-to-peak, cents (the
3.5-8 Hz band of the pitch track, its Hilbert envelope; the glottis's flutter and jitter alone read about 4-8 cents
there).

| Version | f0 median | Level | H1−H2 | Centroid | Vibrato 0.1-0.3 / 0.3-0.6 / 0.6-1.0 / 1.0-1.5 / 2.5-7.5 s | Per-second extent sd / rate sd | Wheel at full, Vibrato 0: 0.1-0.3 s |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `before` | +0.9 ct | 0.02 / 0.03 / 0.06 | 0.01 / 0.02 / 0.13 | 0.01 / 0.01 / 0.05 | 12.6 / 22.2 / 20.6 / 14.2 / 17.7 | 1.4 ct / 0.04 Hz | 21.6 ct |
| `closure` | +0.9 ct | 0.02 / 0.03 / 0.06 | 0.01 / 0.02 / 0.13 | 0.01 / 0.01 / 0.05 | 12.6 / 22.2 / 20.6 / 14.2 / 17.7 | 1.4 ct / 0.04 Hz | 21.6 ct |
| `pickup` | +0.9 ct | 0.02 / 0.03 / 0.06 | 0.01 / 0.02 / 0.13 | 0.01 / 0.01 / 0.05 | 11.3 / 21.8 / 20.6 / 14.2 / 17.7 | 1.4 ct / 0.05 Hz | 23.9 ct |
| `fade` | +0.8 ct | 0.25 / 0.05 / 0.06 | 0.27 / 0.03 / 0.13 | 0.16 / 0.02 / 0.04 | 12.3 / 22.2 / 20.6 / 14.2 / 17.6 | 1.4 ct / 0.05 Hz | 21.2 ct |
| `vibrato` | +0.5 ct | 0.02 / 0.03 / 0.06 | 0.01 / 0.02 / 0.12 | 0.01 / 0.01 / 0.04 | 7.9 / 6.7 / 8.2 / 15.3 / 16.0 | 2.0 ct / 0.10 Hz | 22.7 ct |
| `formants` | +0.9 ct | 0.02 / 0.03 / 0.08 | 0.01 / 0.02 / 0.10 | 0.00 / 0.01 / 0.04 | 13.2 / 22.3 / 20.6 / 14.2 / 17.7 | 1.5 ct / 0.04 Hz | 22.1 ct |
| `after` | +0.7 ct | 0.19 / 0.04 / 0.07 | 0.15 / 0.02 / 0.09 | 0.04 / 0.01 / 0.03 | 2.5 / 6.6 / 8.2 / 15.3 / 16.0 | 2.0 ct / 0.10 Hz | 26.1 ct |

### The softening and the end of the long note (phrase.perf.json)

Effort 0.45 to 0.05 and Breath 0.2 to 0.45 over 3.6-6.0 s, note-off at 6.0 s: the level's straight-line slope over
3.6-5.95 s (40 ms frames) and its RMS distance from that line; after the note-off, the time the voice and the breath
each take to fall 30 dB.

| Version | Slope | Off the line | Voice −30 dB | Breath −30 dB |
| --- | --- | --- | --- | --- |
| `before` | −0.07 dB/s | 0.12 dB | 100 ms | 100 ms |
| `closure` | −0.07 dB/s | 0.12 dB | 100 ms | 100 ms |
| `pickup` | −0.07 dB/s | 0.12 dB | 100 ms | 100 ms |
| `fade` | −3.92 dB/s | 0.53 dB | 75 ms | 190 ms |
| `vibrato` | −0.07 dB/s | 0.12 dB | 100 ms | 95 ms |
| `formants` | −0.18 dB/s | 0.13 dB | 100 ms | 95 ms |
| `after` | −3.87 dB/s | 0.48 dB | 80 ms | 175 ms |

### Formants and loudness against pitch

Each note held 2 s at velocity 100, the Vowel macro at 0 ([u]), 0.5 and 1 ([a]); F1 / F2 / F3 by LPC of the tract
alone (3 s); LUFS of the note with its effects (the versions' kit levels); the swing is the loudest vowel less the
quietest at that note.

| Version | Note (f0) | [u]: F1 / F2 / F3, LUFS | 0.5: F1 / F2 / F3, LUFS | [a]: F1 / F2 / F3, LUFS | Swing |
| --- | --- | --- | --- | --- | --- |
| `before` | C3 (131 Hz) | 189 / 716 / 1864, −23.9 | 308 / 808 / 1964, −21.7 | 482 / 910 / 2046, −21.6 | 2.3 LU |
| `before` | G3 (196 Hz) | 258 / 798 / 2096, −22.3 | 380 / 916 / 2219, −19.4 | 615 / 999 / 2262, −18.5 | 3.8 LU |
| `before` | C4 (262 Hz) | 288 / 862 / 2261, −20.3 | 454 / 982 / 2363, −19.1 | 738 / 1114 / 2483, −16.4 | 3.9 LU |
| `before` | G4 (392 Hz) | 373 / 938 / 2457, −18.7 | 581 / 1094 / 2594, −18.7 | 922 / 1204 / 2645, −13.1 | 5.7 LU |
| `before` | C5 (523 Hz) | 443 / 997 / 2697, −19.6 | 681 / 1124 / 2811, −16.4 | 1082 / 1144 / 1356, −7.0 | 12.6 LU |
| `formants` | C3 (131 Hz) | 285 / 802 / 2099, −21.0 | 438 / 898 / 2187, −21.5 | 679 / 1013 / 2279, −21.3 | 0.5 LU |
| `formants` | G3 (196 Hz) | 292 / 832 / 2183, −21.7 | 448 / 941 / 2281, −19.0 | 715 / 1081 / 2411, −19.3 | 2.7 LU |
| `formants` | C4 (262 Hz) | 322 / 876 / 2354, −19.8 | 454 / 982 / 2363, −18.3 | 738 / 1114 / 2483, −16.6 | 3.1 LU |
| `formants` | G4 (392 Hz) | 457 / 904 / 2637, −17.6 | 461 / 1041 / 2473, −16.8 | 751 / 1139 / 2564, −12.8 | 4.8 LU |
| `formants` | C5 (523 Hz) | 588 / 1012 / 2794, −16.3 | 600 / 1035 / 2703, −15.0 | 754 / 1134 / 2669, −15.4 | 1.3 LU |
| `after` | C3 (131 Hz) | 282 / 795 / 2099, −20.4 | 433 / 891 / 2188, −20.6 | 673 / 1001 / 2276, −20.5 | 0.3 LU |
| `after` | G3 (196 Hz) | 290 / 825 / 2182, −21.2 | 443 / 934 / 2283, −18.1 | 707 / 1070 / 2407, −18.8 | 3.0 LU |
| `after` | C4 (262 Hz) | 317 / 871 / 2360, −19.2 | 448 / 976 / 2367, −18.0 | 732 / 1106 / 2483, −16.4 | 2.8 LU |
| `after` | G4 (392 Hz) | 453 / 897 / 2632, −17.0 | 456 / 1034 / 2474, −16.1 | 746 / 1132 / 2564, −12.5 | 4.5 LU |
| `after` | C5 (523 Hz) | 579 / 1001 / 2794, −15.8 | 594 / 1026 / 2700, −14.4 | 748 / 1127 / 2663, −14.9 | 1.4 LU |

### Read it as

- **The closure.** As a gesture between two notes (`after`), the voicing is more than 30 dB down for 138 ms; the
  breath is there all through (−29 dB in the gap), peaks at −16.7 dB 10 ms after the second note-on and the voicing
  returns within 6 dB 117 ms after it (50 ms in `before`, whose gap only dips the voice). F2 goes from the [a]'s
  1039 Hz to 1577 Hz at the closure and leaves it toward the [u]'s 895 Hz; F1 drops from 660 to 292 Hz. In a slurred
  line (the macro alone) the voice drops to a bar 31.5 dB down with the breath 8 dB above it, and how fast the voicing
  returns is how fast the hand opens: 28, 57 and 107 ms to −6 dB for openings of 30, 90 and 200 ms; the breath is
  above the voice for 5-12 ms of the opening.
- **The pickup.** The voicing is 20 dB down for 75-188 ms after the note-on (Breath 0 to 1, velocity 127 to 40) while
  the breath through the formants sounds 13.5-17.4 dB under the held voice; `before` voices within 5 ms.
- **The held note.** The drift raises the slow (0.1-1 Hz) movement of the level from 0.02 to 0.19-0.25 dB RMS, of
  H1−H2 from 0.01 to 0.15-0.27 dB and of the centroid from 0.01 to 0.04-0.16 semitones, with the 1-3 Hz band almost
  unchanged and the fundamentals within 0.4 cents. Under the softening the level falls 3.9 dB/s and leaves a straight
  line by 0.5 dB RMS (0.1 in `before`, whose level barely moves under the same Effort move); after the note-off the
  voicing is 30 dB down in 75-80 ms and the breath in 175-190 ms (100 and 100 in `before`).
- **The vibrato.** In `before` it is there from the start (22 cents in 0.3-0.6 s); in `vibrato` and `after` it stays
  at the flutter's 7-8 cents for the first second and reaches 15-16 cents from 1.0 s. Its per-second extent and rate
  spread a little more (sd 2.0 cents and 0.10 Hz against 1.4 and 0.04); the mod wheel at full still gives 21-26 cents
  at once in every version.
- **Formants and pitch.** [u]'s F1 stays above the fundamental at G4 and C5 (453 and 579 Hz against f0 392 and 523;
  `before` 373 and 443, below it). The Vowel macro's level swing is 0.3, 3.0, 2.8, 4.5 and 1.4 LU at C3, G3, C4, G4 and
  C5 (`before` 2.3, 3.8, 3.9, 5.7 and 12.6): lower at every note, most at C5, where `before`'s [a] put F1 and F2 on
  the second harmonic (1082 and 1144 Hz) and read 9.4 LU above its [ə]. G4 keeps the largest swing: there the [a]'s F1
  (746 Hz) sits near the second harmonic (784 Hz).

## What the existing modules could not do

- **A closure timed by the patch inside a slurred line.** Nothing in the engine turns a continuous control into a
  delayed or lagged one: macros are smoothed over 10 ms, an ADSR in its sustain follows its sustain at once, an MSEG's
  times and levels are not modulatable and a one-shot restarts only at an articulated note-on. So one macro gives a
  closure whose every state depends only on where the macro is: closing and opening pass through the same states, and
  the order breath-then-voicing on the way out comes from the hand's speed (the table above: the voice returns as
  fast as the hand opens). A note-off and a new note-on are what give the patch's own timing (the gesture version:
  the breath first, the voicing after the pickup's lead). A slew or lag modulator (a source that follows a control
  with its own rise and fall times) would let one macro carry it; not built, a decision for the coordinator.
- **An envelope used as a clamp reads 1.0 for one step.** An ADSR with attack and decay 0 goes to its peak for one
  control step (32 frames) before it settles on a lower sustain. On `env3`'s formant routes that one step of a jump
  of several octaves rang the cascade at each articulated note-on (a 3 ms burst 3.6 dB above the vowel's voice,
  measured on the noise path). The four routes go through `mseg1`, which is 0 at every such note-on; measured after
  the fix, the breath rises smoothly from −36 to −13 dB over 10 ms there. Lane VIA's `env2` has the same step on the
  vibrato's via; there the LFO starts at phase 0, and with the Vibrato macro at 0 the step changes the old starter's
  first 20 ms by at most 62 dB under the note's peak (against the same patch without the vibrato route).
- **Formant drift numbers.** The research note gives rates (Pink Trombone's wobbles: 0.36 and 0.46 Hz for tenseness,
  4.07, 2.15, 0.96 and 0.5 Hz for pitch) and healthy jitter and shimmer (0.2-1 %, 0.1-0.35 dB: the starter keeps
  0.5 % and 0.3 dB) but no depth for a slow formant or level drift; two searches found none. The depths here are
  this lane's choices (listed above), small by design. Vibrato: Johnson-Read et al. (J Voice 2015) measured about
  6.4 Hz and 112-138 cents in trained singers, with a longer onset delay in lieder; no onset number was found, and the
  starter keeps its 5.4 Hz.

## Files

- `make_kit.py`: the patch and performance writer (`--mix ENTH` renders `clips/`; numpy and scipy for the mix).
- `measure.py`: the tables above.
- `patches/dry/`, `patches/full/`: the seven versions; `phrase.perf.json`, `phrase-legato.perf.json`: the phrase;
  `backing-pad.perf.json`, `backing-bass.perf.json`: the backing.
