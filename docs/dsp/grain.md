# Grain cloud (`grain`; `enth-engine::modules::grain`, the reader `enth-dsp::sample`)

- Kind `grain`, discriminant 30 (appended after `attack`, 29), section `generators`, id prefix `grain` (grain1, grain2…), rate voice, **stereo** (an enabled `grain` turns the plan's stereo voice path on, as a `pad` does), 13 parameters. **Hidden**: patches, the engine and every CLI command accept it by key and address, and `enth modules`, the near-miss suggestions, the generator, the answer code and the editor's Add menu leave it out until a listing lane gives it an answer-code row, a lesson and a guide page.
- The second kind that plays an **audio asset** of the patch (lane TEX part 4, 2026-12-15; [ADR-0008](../adr/0008-patch-assets.md), [assets.md](../assets.md)): it reads a short sound kept inside the patch as a cloud of short grains, for evolving textures, shimmer and smeared pads. The reader is `attack`'s ([attack.md](attack.md), "The reader"); the module is `enth-engine/src/modules/grain.rs`, the parameters `enth-patch/src/catalogue/grain.rs`.
- **Nobody has listened to it yet.** Everything below is measured, not heard; the comparison kit is [`content/tex/`](../../content/tex/README.md).
- **In the editor** (lane UIC): drop a sound file on the card to store it (as `enth asset add … --to grain1`); the card draws the sound with `position`, the spread and the grain's size (`length`) as markers to drag ([editor.md](../editor.md#the-waveform-attack-grain-lane-uic)).

## From the CLI

```sh
enth new --template init --out pad.patch.json
enth apply pad.patch.json --ops '[
  {"add": "grain", "id": "grain1", "params": {"length": "90ms", "density": "30Hz", "position_spread": "40%", "stereo_spread": "80%"}},
  {"add": "lfo", "id": "lfo2", "params": {"rate": "0.2Hz"}}, {"route": "lfo2 -> grain1.position", "depth": "30%"}
]'
enth asset add pad.patch.json texture.wav --to grain1 --source "synthesised: …" --licence CC0-1.0
enth apply pad.patch.json --set grain1.pitch_spread=0.2st --set grain1.seed=3
enth render pad.patch.json --note C3 --hold 2s --dur 3s --out pad.wav
enth audition pad.patch.json --note C3 --hold 2s --dur 3s --out clips
enth asset strip pad.patch.json --out small.patch.json   # the cloud is silent, every command says how to recover
enth asset add small.patch.json texture.wav               # recovered: the same samples, the same id, the same render
enth params grain                                         # the 13 parameters
```

By key and address only, as `attack`: `{"add": "grain"}` adds one, every parameter is `grain1.<key>`, and the sound is the module's binding (`asset add --to grain1`, `{"use_asset": "grain1", "to": …}`, `"asset"` on the module in a file). One entry can feed an `attack` and a `grain` at once. Without an asset, or with a missing one, the module is silent and the patch still loads, renders and saves.

## What it plays

Per voice, from the note-on (a mono legato note keeps the cloud going and slides its pitch; a new voice starts a new cloud):

- **Onsets.** Grain $n$ starts on the first sample at or after the note-on plus $n$ intervals of $f_s/\text{density}$ (the interval as it is in the segment the previous grain started in, kept as an `f64` count so it never drifts), regular, not random. At most **8 grains** sound at once per voice (`MAX_GRAINS`): a grain due while 8 sound is skipped, so the work per voice is bounded whatever `density` and `length` say.
- **A grain**, when it starts, takes its length $L$ = `length` in samples, its window, its start, its pitch offset and its pan, and keeps them for its life:
  - **Window**: raised-cosine edges of $e = \max(\text{1 ms}, \tfrac12 L\,(1 - 0.9\,\text{shape}))$ samples (at most $L/2$), flat between: `shape` 0 % is a Hann bell, 100 % fades only its first and last 5 %. Edges come from a 1,025-point raised-cosine table (`enth_dsp::sample::rise_table`, `f64` and `libm`, rounded once) read with linear interpolation, within $10^{-6}$. The window is never 0 inside the grain and its implicit zeros sit one sample outside it.
  - **Draws**: three uniforms from `Rng::new(derive(seed_voice, n))`, `seed_voice = seeded_voice_seed(seed, module key, note index)` (the module's own `seed` parameter, its id and the note's index, never the render seed or a parameter value). Grain $n$ is the same bits whatever came before it, skipped grains included.
  - **Pitch**: a ratio $\rho = 2^{\,\text{pitch\_spread}\,(2u_2 - 1)/12}$.
  - **Start**: $x_0 = \text{clamp}(\text{position} + \text{position\_spread}\,(2u_1 - 1),\ 0, 1)\cdot\max(0,\ N - L\,s\,\rho)$ source frames, $N$ the sound's frames and $s$ the voice's step when it starts: `position` 100 % ends the grain at the sound's end at its starting pitch, so no part of the cloud reads silence.
  - **Pan**: constant power, $\theta = \tfrac{\pi}{4}(1 + \text{stereo\_spread}\,(2u_3 - 1))$, gains $(\sqrt2\cos\theta, \sqrt2\sin\theta)$: unity on both sides in the centre (`stereo_spread` 0 gives two equal channels bit for bit).
- **Pitch, per 32-sample segment**: the voice's step from the segment's mean pitch, as `attack`'s,

  $$s = \frac{r_\text{asset}}{f_s}\; 2^{\,(\tau\,(p - \text{root}) + \text{semi} + \text{fine}/100)/12},\qquad \tau = 1 \text{ with track on, else } 0,$$

  and each sounding grain reads at $s\rho$ (rounded once to 32.32), so bends, glide and routes into `semi` and `fine` move every grain already sounding.
- **The sound's end**: a grain that reaches it (a bend up, or a grain longer than the sound) fades out over the last $\lceil\text{1 ms}\cdot f_s\rceil\,s\rho$ source frames (its starting step), a raised cosine of the read position alone, so a change of pitch never steps it, and ends there. However fast it reads, no grain cuts.
- **Level**: the grains' sum times $1/\sqrt{\text{overlap}}$, $\text{overlap} = \text{density}\cdot\text{length}$ clamped to 1 … 8 (ramped over the segment when it changes, so automation of `density` or `length` never steps), then `level` ramped per segment. A sparser cloud than one grain at a time leaves gaps and is quieter by them.
- **Out**: left and right in a stereo plan; their mean in a mono one (`StereoMode::Off`). Audio routes out carry the mean before `level`.

## State and resume

Everything the scheduler knows lives in the module (its voices in a `Vec` it owns, built at plan compile): per voice the seed, the grain count $n$, the next onset, the 8 grain slots (each: its read position and mip level, ratio, age, length, edge, end guard, pan gains, start offset in the segment), the last overlap gain and the count of skipped grains. The bank and the window table are shared and read-only. So `Engine::snapshot()` copies the cloud and the copy continues the same grains: `tests/golden/tests/resume.rs` passes for `grain-cloud` and `grain-scan` and for the kind, and `tests/grain.rs` pauses a busy chord at frames inside grains and resumes it bit for bit.

## Measurements

From `crates/enth-engine/tests/grain.rs` (`cargo test -p enth-engine --test grain -- --include-ignored --nocapture`) and the unit tests in `modules/grain.rs`, x86_64:

| What | Measured |
| --- | --- |
| Determinism | the same bits for host blocks of 1, 37, 512 and 4,096 frames and for any render seed; another `seed` another cloud; the same note later another cloud (its note index) |
| Resume | a snapshot at frames 4,001, 19,013 and 25,600 of a busy three-note chord continues bit for bit, both channels |
| Pitch: one 400 ms grain a second, track on, key 72 (root 60) | 440.0000 Hz from a 220 Hz sound (0.0000 ct); track off with semi −5, fine +20 at keys 30 and 100 within 0.05 ct |
| A +2 st bend inside a sounding grain | followed: 246.9416 Hz (−0.0001 ct) |
| `pitch_spread` 12 st | six grains at −0.57, +0.60, +4.33, +5.64, −0.10, +5.28 st, all within ±12 |
| Scheduler | one onset a sample: 8 start, 24 skipped per segment; 20 a second: onsets at 0, 2,400, 4,800, 7,200 |
| Level at 17, 30, 60, 100 grains a second of 60 ms (noise) | −15.70, −15.69, −15.69, −15.66 dB |
| Inter-channel correlation (noise, `position_spread` 100 %) | 1 exactly at `stereo_spread` 0; 0.908 at 50 %; 0.668 at 100 % (each grain is one signal panned: uniform pans give $E[\sin 2\theta] = 2/\pi \approx 0.64$) |

**No clicks.** A constant sound (half scale, with 200 ms fades of its own) leaves only the windows in the output, so its largest second difference measures the module: a raised-cosine edge of 1 ms bends at most $\tfrac12(\pi/49)^2$ of a grain's output per sample, eight at once with pans up to $\sqrt2$ and a factor 1.5 for a window meeting the end guard is the bound, and a cut would bend by about the grain's output itself. Measured after the voice's own 1 ms onset ramp (its first two segments):

| Setting | Largest bend, of the bound |
| --- | --- |
| defaults | 0.02 % |
| shortest (5 ms), firmest (shape 100 %), densest (100 a second) | 7.7 % |
| longest (500 ms), densest | 0.01 % |
| sparse firm 20 ms grains | 7.2 % (one 1 ms edge: $\tfrac12(\pi/49)^2$ exactly) |
| every spread at its top, 12 ms firm grains, 100 a second | 12.5 % |
| `position` and `position_spread` 100 % (the sound's ends) | 0.8 % |
| four octaves up, 500 ms grains longer than the sound (the end guard) | 0.3 % |
| up to six octaves up (semi 48, pitch spread 24) | 0.9 % |
| automation jumps of density (1 ↔ 100), length (500 ↔ 5 ms), level (100 ↔ 0 %), shape, position and semi (±24) mid-note | 26.7 % (the level's own per-segment ramp) |

The window table is within $10^{-6}$ of the raised cosine; every window is symmetric, never 0 inside, and steps by at most $\pi/(2(e+1))$.

**State, memory and time** (the ignored test `state_size_and_time_per_voice`, release build, the best of five, on this laptop while other lanes built; wall time is information, the instruction counts below are the budget):

| | Measured |
| --- | --- |
| The module | 56 bytes by value; its 32 voice slots of 8 grain slots are 17,664 bytes (552 a voice) in a `Vec` built at plan compile, never on the audio thread; the bank and the window table are shared (a snapshot copies the 17 KB, never the bank) |
| The bank | `attack`'s: 8.0× the PCM16 data in floats (a 1 s texture at 48 kHz: 0.77 MB), about 50 ms per second of sound to build at plan compile, once per asset |
| 16 voices for 1 s, 20 grains a second of 80 ms as the defaults (1.6 sounding on average), position and pitch spread wide | 54.4 ms, 1.3 ms of it the engine without the asset: 0.33 % of one core per voice |
| 16 voices for 1 s with eight grains sounding all the time (100 a second of 500 ms, the same spreads) | 96.6 ms: 0.60 % of one core per voice, the ceiling (the rest are skipped) |

## Cost

The `grain` case of `benches/cost.rs`: `grain2` at its defaults (20 grains a second of 80 ms, 1.6 sounding on average) reading a synthesised 2 s noise at 44.1 kHz on a 16-note chord; `grain_full` the ceiling (100 a second of 500 ms with every spread wide: all eight of every voice sound all the time). docs/dsp/cost.md has the table.

Measured 2026-12-15 on the lane's merge of main `11c2d095` (callgrind, 16 voices for 1 s at 48 kHz in 512-frame blocks):

| Case | Instructions (1 s) | Own cost per frame | Per voice-sample | Limit in `cost.rs` (+10 %) |
| --- | --- | --- | --- | --- |
| `base_16v` (subtracted) | 37,803,740 | | | |
| `grain`: the defaults | 251,704,463 | 4,456.3 (37 % of G1's cap) | 278.5 | 276,875,000 |
| `grain_full`: the ceiling | 1,008,896,430 | 20,231.1 (169 % of G1's cap) | 1,264.4 | 1,109,787,000 |

Solved from the two rows: a sounding grain costs about 154 instructions per sample (the 6-point read of the 2x bank, the window, the end guard and the constant-power pan), and a voice about 30 more for the scheduler, the gains and the stereo voice path it turns on. The ceiling is bounded by the eight slots, whatever the density and length ask for. At 16 voices it is 1.7 times G1's whole budget, so a dense, long-grained cloud is for a few voices; at its defaults a `grain` costs about 1.6 times a `pad` (278 against 176 per voice-sample).

## The comparison kit

[`content/tex/`](../../content/tex/README.md): a static pad BEFORE, and AFTER with a grain layer from a synthesised texture; the texture's motion measured (spectral flux, inter-channel correlation) and the CPU per voice. **Nobody has listened.**

## What it does not do

- No reverse grains, no random onsets (the onsets are regular; the scatter is in position, pitch and pan), no per-grain envelope other than the window, no freeze of the read position other than `position_spread` 0, no stereo asset (a stereo file is mixed to mono when added).
- `position` is where a grain starts, not a playhead: a scan through the sound is a route into `position` (an LFO, an envelope, a macro).
- A grain longer than the sound, or bent past its end, fades out there and leaves a gap until the next grain; nothing loops.
- The pans are uniform over the arc set by `stereo_spread`, so the channels share each grain: correlation about 0.64 at full spread, never near 0.
- `seed` fixes the cloud for a note index; the same patch played in another order gives each note another cloud (the note index counts note-ons since the engine started).

## Pitch facts (the phrase judge)

Its row in `crates/enth-cli/src/judge/facts.rs` (docs/agent-cli.md, "Where the pitch comes from"): **pitched**, `semi` and `fine` by their units, `track` and `root` by no one size (`How::FromRoot`, as `attack`'s), `pitch_spread` around the note (`How::Wobble`, as a vibrato), and `position`, `position_spread`, `length` and `density` change what is heard without moving it; harmonic. A noise texture has no pitch, but the judge cannot know what the asset holds, so it counts the cloud as a layer on the note.

## Tests and goldens

- `enth-engine`: `modules/grain.rs` unit tests (at most eight sound and the rest are skipped; grain $n$ the same whatever came before; the draws in their ranges, constant power, the centre at unity; the window smooth and never 0 inside; the table), `tests/grain.rs` (the measurements above, the swap: an edit keeps the cloud, another asset crossfades), the `grain` and `grain_full` cases of `benches/cost.rs`.
- `enth-patch`: `tests/attack.rs` (`ASSET_KINDS`, an `attack` and a `grain` sharing one entry), the catalogue's `thirteen_parameters_in_the_design_pages_order` and `grain_runs_per_voice`, the reserved-kinds snapshot.
- `enth-cli`: `tests/grain.rs` (by key: `params`, `apply` with `add`, `set` and `route`, `asset add --to`, `get`, `render` in stereo and the same file twice, `audition`; stripped and recovered bit for bit), `tests/reserved_kinds.rs` (hidden).
- Goldens (each embeds a synthesised 400 ms texture at 24 kHz): `grain-cloud` (30 grains a second of 70 ms, spreads of position, pitch and stereo, seed 5, a chord) and `grain-scan` (80 a second of 200 ms, so eight sound and the rest are skipped; firm windows; LFOs on `position` and `semi`; 12 st of pitch spread; centred, so both channels equal the mono reference; mono legato glide and a bend; the end guard). `tests/golden/tests/stereo_path.rs` knows both; the resume test passes for both. Through the plugin, `cargo xtask host-render`'s CLI = plugin (`crates/enth-plugin/tests/cli-equal.profile.toml`) loads both through the state's `patch` field and gives the engine's hashes at host blocks 1, 64, 100 and 4096.

## Provenance

The scheduler, window and pan law are textbook granular synthesis (Roads, *Microsound*, 2001, for the vocabulary); no code was read or ported. The reader is `attack`'s (Niemitalo's polynomial; THIRD_PARTY_NOTICES.md).

## Parameters

The table, generated from `crates/enth-patch/src/catalogue/grain.rs` by `cargo test -p enth-patch --test catalogue -- --ignored --nocapture print_reserved_markdown`:

### `grain` — Grain (generators, ids `grain1`, `grain2`…; 13 parameters)

| Key | Unit | Range | Scale | Default | Flags | Tier | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `level` | percent | 0% … 100% | linear | 100% | mod, auto | basic | Output level of the grain cloud into the voice, as a linear percentage. |
| `position` | percent | 0% … 100% | linear | 50% | mod, auto | basic | Where in the sound the grains are read, from its start (0 %) to its end (100 %); route an envelope or a slow LFO here to scan through it. |
| `position_spread` | percent | 0% … 100% | linear | 10% | mod, auto | intermediate | How far each grain's start strays from the position, either way, as a percentage of the sound: 0 % reads one place, more scatters the grains for a smeared texture. |
| `length` | ms | 5ms … 500ms | log | 80ms | mod, auto | basic | How long each grain lasts, in ms: short grains buzz and blur, long ones keep the sound's own shape. |
| `density` | hz | 1Hz … 100Hz | log | 20Hz | mod, auto | basic | How many grains start per second: few leave gaps, many overlap into a continuous cloud (at most 8 sound at once). |
| `track` | none | off, on | toggle | on | auto | intermediate | On plays the grains at the note's pitch, at the sound's own speed on the root key, following bends; off plays them at the sound's own speed on every note. |
| `root` | none | 0 … 127 | int | 60 | auto | advanced | With key tracking on, the MIDI key on which the grains play at the sound's own speed (60 is middle C). |
| `semi` | semitones | -48st … +48st | linear | 0st | mod, auto | basic | Transposition of every grain in semitones, with key tracking on or off. |
| `fine` | cents | -100ct … +100ct | linear | 0ct | mod, auto | basic | Fine transposition of every grain in cents. |
| `pitch_spread` | semitones | 0st … +24st | power 2 | 0st | mod, auto | intermediate | How far each grain's pitch strays from the note, either way, in semitones: a little thickens the cloud like a chorus, a lot scatters it into a shimmer. |
| `shape` | percent | 0% … 100% | linear | 50% | mod, auto | intermediate | The grain's window: 0 % is all fade (a smooth Hann bell), 100 % fades only its first and last 5 % (a firmer, clearer grain); the fades never go under 1 ms, so no setting clicks. |
| `stereo_spread` | percent | 0% … 100% | linear | 50% | mod, auto | intermediate | How far each grain is panned at random, either way: 0 % keeps the cloud in the centre, 100 % scatters grains from hard left to hard right. |
| `seed` | none | 0 … 65535 | int | 0 |  | advanced | The seed of the grains' random positions, pitches and pans; part of the patch, unlike the render seed, so the cloud is the same in every render. |
