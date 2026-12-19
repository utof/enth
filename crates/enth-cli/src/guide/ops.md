# enth guide: ops

Every edit is an op. `--ops` takes a JSON array of ops (or one op), inline, from a file (`@ops.json`) or from stdin
(`-`). `--set k=v,k=v` is sugar for `set` ops. Ops apply in order, each to the patch the previous ones left, all or
nothing. `apply` and `step` print the `inverse` ops that undo the edit.

```json
[
  {"set": "env1.attack", "to": "600ms"},
  {"set": "voice.mode", "to": "legato"},
  {"set": "master.level", "to": "-6dB"},
  {"add": "lfo", "id": "lfo1", "params": {"rate": "0.2Hz"}},
  {"add": "svf", "at": "voice_fx[0]", "params": {"mode": "hp", "cutoff": "200Hz"}},
  {"remove": "comp1"},
  {"move": "filter2", "to": "voice_fx[0]"},
  {"route": "lfo1 -> filter1.cutoff", "depth": "30%"},
  {"route": "env2 -> filter1.cutoff", "depth": "+2oct"},
  {"via": "lfo1 -> filter1.cutoff", "to": "modwheel"},
  {"add": "wt", "id": "wt2", "params": {"level": "0%"}},
  {"route": "wt2 -> wt1.pm", "depth": "100%"},
  {"set": "lfo1.sync", "to": true},
  {"unroute": "lfo1 -> filter1.cutoff"},
  {"enable": "reverb1", "to": false},
  {"amp_env": "env2"},
  {"macro": 1, "to": 0.5, "name": "Brightness"},
  {"slot": 7, "to": "filter1.cutoff"},
  {"label": "osc1", "to": "Body"},
  {"meta": {"name": "Soft pluck", "tags": ["pluck"]}},
  {"bend_range": 12}
]
```

| verb | keys | does |
|---|---|---|
| `set` | `to`: number, unit string, enum key or bool | set a parameter, also `voice.*` and `master.*` |
| `add` | kind; `id`, `at` (`section[i]`), `params`, `enabled`, `label` | add a module; no `id` takes the next free one (`osc2`, `filter1`, `env2`, `lfo1`, `wt1`) |
| `remove` | module id | remove it with its routes and slots |
| `move` | `to`: `section[i]` | reorder within its section |
| `route` | `"src -> dst"`, `depth`, `index`, `via` | add a route or change its depth; `via` as in the next row |
| `via` | `"src -> dst"`, `to`: a source (as `src`) or null | scale an existing route by a second source: it adds `depth x src x via` (null takes the via off); a per-voice via only on a per-voice destination, none on an audio route |
| `unroute` | `"src -> dst"` | remove a route |
| `enable` | `to` (default true) | bypass or restore a module |
| `amp_env` | an `adsr` id | choose the amplitude envelope |
| `macro`, `slot`, `label`, `meta` | see above | knobs, host slots, names |
| `asset`, `use_asset` | an asset id (8+ digits), `to`: entry or null; a module, `to`: id or null | audio assets of the kinds that play one; `enth asset add` makes them from a sound file |
| `bend_range` | whole semitones 0-96 (`12`, `"1oct"`), or null | the pitch-bend range the patch proposes: the plugin takes it on a preset load or `enth rpp apply`, never on a project load; renders play the performance's `bend_range` (2 unless given) and warn when it differs |

- Kinds, by section (`enth modules` lists them, `enth params <kind>` their parameters):
  - `generators` (at most 4): `osc`, `noise`, `wt` (wavetable; FM, PM, AM, ring mod, unison).
  - `voice_fx` (at most 4, in order, per voice): `svf`, `ladder`, `comb`, `formant`, `dist`.
  - `fx` (at most 8, in order, after the voices): `reverb`, `comp`, `ott`, `chorus`, `phaser`, `eq`, `delay`.
  - `modulators` (at most 8): `adsr`, `lfo`, `mseg` (a drawn envelope of up to 16 points, one-shot or looping).
- Control routes. Sources: `adsr`, `lfo` and `mseg` modules, `velocity`, `key`, `modwheel`, `macro1`..`macro8`,
  `pressure` and `timbre` (MPE, CC 74). The destination must be modulatable (`modulatable: true` in `enth params`). A
  per-voice source (an envelope, a voice LFO or MSEG, velocity, key, pressure, timbre) can only drive per-voice
  destinations (generators, voice effects, `voice.pan`); an
  `lfo` or `mseg` with `scope: global` also drives the `fx` section.
- Ranges: `apply` and `step` print `ranges` (where each touched route takes its destination, `from`..`to`, on the
  patch after every op) and `combined` (all routes on one destination at once); `enth get p routes` gives the same.
- Audio routes (FM, PM, AM, ring mod). The source is a generator (`osc1`, `noise1`, `wt2`), the destination an audio
  input of a `wt` (`audio: true` in `enth params wt`: `wt1.pm`, `wt1.am`). Audio inputs are not modulatable: only a
  generator drives them, and a generator drives nothing else. The depth is the share of the source's output that
  arrives; `pm_index` sets how far the phase moves, and `am` at 100 % is AM, at 0 % ring mod. No loops (`wt1 ->
  wt1.pm` is refused; use `feedback`). Example: `{"route": "wt2 -> wt1.pm", "depth": "100%"}`.
- Tempo. `lfo`, `mseg`, `chorus`, `phaser` and `delay` have `sync` (on/off) and `beats` (a note value: `quarter`,
  `eighth`, `eighth_dotted`, `eighth_triplet`, ...; `enth params lfo` lists them). With `sync` on the module follows the render's
  tempo: `--bpm` on `render`, `describe`, `check` and `step` (default 140; a beat is a quarter note).
- Recipes: a wobble is a synced `lfo` on `filter1.cutoff`; a reese is a `wt` with `unison` 5-7 and `detune`; an FM
  bass is `wt2 -> wt1.pm` with `pm_index`; a growl adds an `mseg` on `pm_index` or `position`, then `formant`,
  `dist` and `ott`.
- Depth is percent of the destination's range (`30`, `30%`), or a musical interval converted at the destination's
  current value (`+1oct`, `+12st`, `-500ct`). On a cutoff (20 Hz to 20 kHz, log) 10 % is about one octave. The
  patch stores the percentage; `apply` and `step` print a route's `means`: what the depth does at the source's full
  swing. An LFO is bipolar unless its `polarity` is `unipolar`, so `+12st` on a bipolar LFO swings -12..+12 st;
  envelopes, velocity, the mod wheel and macros run 0 to 1.
- A number never stands for an enum item: write `"wave": "saw"`, not `2`.
- An unknown verb is `unknown_op`, with the verbs listed.
