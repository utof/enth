# enth guide (for agents)

enth renders a synth patch and **measures** it. Work from the numbers (descriptors approximate hearing); if you
can hear, listen too (`--topic listen`). Each call prints one JSON object (`"schema": "enth.<cmd>/<n>"`); errors are JSON
with a `hint`.

## Workflow
1. `enth new --template pluck_1osc --out p.patch.json` (`enth new --list`: init; pluck_1osc, a filter envelope `env2`
   on the cutoff; pad_2osc, a slow LFO `lfo1` on the cutoff; bass_sub, mono with a short glide).
2. Turn the goal into expectations (below), or use the list you were given.
3. `enth step p.patch.json --set filter1.cutoff=2kHz,env1.decay=200ms --expect '<list>' --perf '<perf>'`; repeat
   until it exits 0 (`check.pass: true`) with no `thin` item.
4. `enth get p.patch.json` shows where you are; `enth params <kind>` shows units and ranges.

## Commands
| command | does |
|---|---|
| `modules`, `params <kind or id>` | module kinds; params: unit, range, default, effect |
| `new --template T --out P` | start a patch |
| `apply P --set k=v,... or --ops JSON [--out P2] [--dry-run]` | edit (in place without `--out`); prints `inverse` ops |
| `get P [addr...]`, `diff A B` | read values; compare two patches |
| `render P [--out x.wav]` | float WAV and its levels |
| `describe P or x.wav` | every descriptor |
| `check P or x.wav --expect L` | pass/fail, margin, noise; exit 1 on a failure |
| `step P [--set ... or --ops ...] --expect L` | apply + render + describe + check in one call |
| `schema [name]`, `guide --topic expect, ops, descriptors, duel, listen, ear` | JSON Schemas; more help |

## Edits
`--set` takes `address=value` pairs: `osc1.fine=7ct`, `osc2.semi=-12st`, `filter1.cutoff=1.2kHz`,
`env1.sustain=0%`, `master.level=-6dB`. A bare number is in the parameter's unit. Addresses are `<module id>.<key>`
plus `voice.*` and `master.*`. Out of range is an error that names the nearest valid value (`try`). Adding,
removing and routing modules takes `--ops` (`--topic ops`); a route's `means` says what its depth does (`+12st` on
a bipolar LFO swings both ways).

**Knobs are not readings.** Envelope knobs are whole curves, descriptors stop at thresholds: `release_ms` is about
0.5 x `release`, `attack_ms` 0.7 x `attack`, `decay_ms` 0.07-0.4 x `decay`, `sustain_db` about
20 log10(`sustain`); see `reads_as` in `enth params adsr`.

## Performance
Patches store no performance. Without flags a command plays C3, velocity 100, held 1.5 s, in a 3 s clip. Pass the
goal's performance on every `step` and `check` (`--perf note=A3,vel=100,hold=1.5s,dur=2.5s`): the judge uses it,
so changing the note or the length never counts.

## Expectations
Comma-separated `<feature> <op> <value>`; ops `< <= > >= = ~ in [a, b] == null != null`; values take units:
`brightness > 2kHz, attack < 10ms, sustain > -6dB, pitch = A3 +- 30ct, beating in [3Hz, 9Hz], tremolo == null`.

| name | path | unit, meaning |
|---|---|---|
| pitch | pitch.f0_hz | Hz or a note; `=` compares in cents |
| tonal_pitch | tonal.f0_hz | the same, for a tone under noise |
| attack | envelope.attack_ms | ms, onset to within 1 dB of the peak |
| decay | envelope.decay_ms | ms until the level settles near sustain (not the knob) |
| sustain | envelope.sustain_db | dB re the peak before note-off (-80 silent) |
| release | envelope.release_ms | ms from note-off to 40 dB down |
| duration | envelope.duration_ms | ms within 40 dB of the peak |
| brightness | spectrum.centroid_hz | Hz, spectral centroid |
| noisiness | noise_ratio | 0..1, 0 is a clean tone |
| beating | detune.beating_hz | Hz from detuned oscillators; null if none |
| tremolo | modulation.amp_lfo.hz | Hz of an amplitude LFO |
| filter_lfo | modulation.filter_sweep.hz | Hz of a brightness swing (filter LFO) |
| filter_sweep | modulation.filter_sweep.depth_oct | octaves of a filter LFO or envelope |
| peak | loudness.peak_dbfs | dBFS of the float render |

## Reading check
- `margin`: how far inside (+) or outside (-) the threshold, in `unit` (`margin_unit`: `ct` for pitch).
- `noise`: how far the reading moves across two re-renders that differ only in oscillator start phase.
  `thin: true` means |margin| <= 2 x noise: it could flip. Aim further.
- `got: null`: not measurable; `why` says why.
- `fix`: one measured move for every failure; apply all its `ops` together (`--ops`); `after` was measured. Null
  with nothing `blocked`: raise `--fix-budget`.
- `blocked`: no parameter in reach can satisfy it; `reason` (`at_bound`, `conflict` with `conflicts_with`,
  `no_effect`, `absent`, `performance`) and `why` name the module or limit. An item `hint` says what to change.
- `lower_bound` or `estimated`: the clip ended first; lengthen `dur`.

## Gotchas
- Pitch is the waveform's period: a sub oscillator an octave down reads an octave low. Noise hides it; use
  `tonal_pitch` for a tone under noise.
- Clipping bends brightness and levels: lower `master.level` first.
- Detune between oscillators sets the beating: about f0 x cents / 1731 Hz.
- `envelope.beat_corrected: false` (a beat slower than the hold) leaves sustain a few dB uncertain.

## Budget
One `step` is one render. Change 2 to 6 parameters per step. Stop when every item passes and none is `thin`.

## Exit codes
0 ok; 1 `check` failed; 2 usage; 3 validation (unknown name, out of range); 4 render, analysis or write; 5 file
not found. Errors carry `error`, `message`, `hint`, `did_you_mean`, often `path`.

## Writing your own expectations (starting points)
| word | try |
|---|---|
| pluck | attack < 10ms, sustain < -30dB, duration < 800ms |
| pad | attack > 300ms, sustain > -6dB, release > 800ms |
| bass | pitch = C2 +- 30ct, sustain > -8dB, brightness < 1.5kHz |
| lead | attack < 20ms, sustain > -6dB, brightness > 2kHz |
| bell | decay > 600ms, sustain < -30dB |
| bright, dark | brightness > 2.5kHz; brightness < 800Hz |
| soft | attack > 20ms, brightness < 1.2kHz |
| detuned, chorused | beating in [1Hz, 8Hz] |
| noisy, breathy | noisiness > 0.3 |
| snare | noisiness in [0.4, 0.85], tonal_pitch ~ A3 |
| wobbly | tremolo != null |
| filter wobble | filter_lfo in [1Hz, 6Hz], filter_sweep > 0.5oct |
