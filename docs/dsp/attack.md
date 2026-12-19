# Attack layer (`attack`; `enth-dsp::sample`, `enth-engine::modules::attack`)

- Kind `attack`, discriminant 29 (appended after lane STR's `string`, 28), section `generators`, id prefix `attack` (attack1, attack2…), rate voice, 9 parameters. **Hidden**: patches, the engine and every CLI command accept it by key and address, and `enth modules`, the near-miss suggestions, the generator, the answer code and the editor's Add menu leave it out until a listing lane gives it an answer-code row, a lesson and a guide page.
- The first kind that plays an **audio asset** of the patch (lane TEX, 2026-12-15; [ADR-0008](../adr/0008-patch-assets.md), [assets.md](../assets.md)): a short sound kept inside the patch, played once at each note's start. The reader is `enth-dsp/src/sample.rs` (shared with lane TEX's `grain`), the module `enth-engine/src/modules/attack.rs`, the parameters `enth-patch/src/catalogue/attack.rs`.
- **One listener has heard it**, in the comparison kit [`content/tex/`](../../content/tex/README.md) (the December 15, 2026 listening review, [agent-feedback-backlog.md](../agent-feedback-backlog.md)): "The attack layer on a pluck made a much more obvious click. I'd keep the latter low in a sparse mix." Everything else below is measured, not heard; see [Level in a mix](#level-in-a-mix).
- **In the editor** (lane UIC): drop a sound file on the card to store it (as `enth asset add … --to attack1`); the card draws the sound with `start`, the end of `length` and the end of `fade` as markers to drag ([editor.md](../editor.md#the-waveform-attack-grain-lane-uic)).

## From the CLI

```sh
enth new --template init --out pluck.patch.json
enth apply pluck.patch.json --ops '[
  {"add": "attack", "id": "attack1", "params": {"length": "40ms", "fade": "10ms", "velocity": "60%"}}
]'
enth asset add pluck.patch.json click.wav --to attack1 --source "synthesised: …" --licence CC0-1.0
enth apply pluck.patch.json --set attack1.track=on --set attack1.root=57    # play it at the note's pitch, A3 = as recorded
enth get pluck.patch.json attack1.length attack1.track attack1.root
enth render pluck.patch.json --note A3 --hold 0.5s --dur 1s --out pluck.wav
enth audition pluck.patch.json --note E3 --hold 0.5s --dur 1s --out clips
enth asset strip pluck.patch.json --out small.patch.json   # the reference stays: the layer is silent, every command says how to recover
enth asset add small.patch.json click.wav                   # recovered: the same samples, the same id
enth params attack                                          # the 9 parameters
```

- **By key and address only.** `{"add": "attack"}` (or `"kind": "attack"` in a patch file) adds one; every parameter is `attack1.<key>`; `level`, `semi` and `fine` take routes from any voice source. `enth modules` does not list it.
- **The sound is the module's binding, not a parameter.** `enth asset add PATCH SOUND --to attack1` puts a WAV's 16-bit mono samples into the patch and gives them to `attack1`; `{"use_asset": "attack1", "to": "<id or 8+ hex digits>"}` (or `null`) changes or removes the binding through `apply`. A file's module carries it as `"asset": "<64 hex digits>"`. Without an asset, or with a missing one, the module is silent and the patch still loads, renders and saves.

## What it plays

Per voice, from the note-on:

- **Once per note.** The read starts at `start` into the sound and runs at a step $s$ source frames per output sample until the sound's end, or until `length` (in ms of what is heard), then fades out with a raised cosine over `fade`; after that the voice writes zeros and reads nothing, whatever the gate does. `length` at its top (20 s) means the whole sound.
- **The step**, per 32-sample segment, from the segment's mean pitch (so bends and glide are followed within a segment):

  $$s = \frac{r_\text{asset}}{f_s}\; 2^{\,(\tau\,(p - \text{root}) + \text{semi} + \text{fine}/100)/12}, \qquad \tau = \begin{cases}1 & \text{track on}\\ 0 & \text{off}\end{cases}$$

  in `f64` through the pinned `libm` (`exp2`), rounded once to 32.32 fixed point. With `track` off every key plays the sound at its own speed (a click, a breath, a hammer); with it on, `root` plays it as recorded and 12 keys up twice as fast.
- **Level**: `level` (linear %) ramped per segment, times the velocity gain $1 - v_s + v_s\,v$ ($v_s$ = `velocity`, $v$ the note's velocity) and the envelope, both taken at the segment's ends and ramped between.
- **Declicks, per sample.** A note that starts inside the sound (`start` > 0) fades in with a raised cosine over 1 ms. A **mono retrigger** (a note-on on a voice that sounds, `voice.mode` mono) restarts the sound while the old read fades out with a raised cosine over 2.5 ms, at the new step, from the level its last sample had (the fade-in's too, when it was still fading in). A read still fading keeps fading through later retriggers: a voice holds up to 30 of them, as many as 2.5 ms spans segments at the highest supported rate (384 kHz), so a flam or a quick run on a mono patch cuts no read short (RV5 A1, fixed by lane SFU on 2026-12-20: before, a second retrigger within 2.5 ms cut the older read to 0, and a retrigger during the fade-in started its tail at full level). A new note on a free voice starts the sound as recorded (at `start` 0 its first sample is the asset's).
- **Audio routes out** carry the output before `level` (with the envelope and velocity), as every generator's.

## The reader (`enth_dsp::sample`)

Prepared once per asset at plan compile (off the audio thread), kept per thread by the asset's id while a plan holds it, shared behind an `Arc` by every module, plan and snapshot that plays it:

1. **A 1 ms raised-cosine fade to exactly 0** on the sound's last millisecond (a sound cut mid-wave never clicks at its end).
2. **2× upsampling** by a half-band Kaiser FIR designed for 90 dB (pass to 0.225, stop from 0.275 of the doubled rate: flat within $10^{-4}$ to 0.45 of the asset's rate, at most $4\times10^{-5}$ = −88 dB from 0.55).
3. **Mip levels**: level $k$ is level $k-1$ low-passed (pass 0.1125, stop 0.1375 of its rate, the same Kaiser design) and decimated 2:1, while it keeps 4 samples; at most 8 levels. Every level keeps its filters' tails, so nothing is cut.
4. **Pre-emphasis**: a 65-tap linear-phase FIR on every level, the inverse of the read polynomial's response (held above 0.25), designed by Simpson integration and a Kaiser window ($\beta$ = 8), normalised at DC.
5. **The read**: Olli Niemitalo's 6-point, 5th-order polynomial "optimal" for 2× oversampled input (deip.pdf, section 6.13; THIRD_PARTY_NOTICES.md) on level $k$, at the position $x\cdot 2^{1-k}$ level samples ($x$ in source frames), the fraction from the 32.32 position's top 24 bits. Everything up to here is `f64` with `libm`, rounded to `f32` once; the read is `f32` (no FMA), so the bits are the same on x86_64, AArch64 and wasm32.
6. **The level** per segment: the finest $k$ with $s \le 2^k$ (so whatever the level holds lands below 0.45 of the output rate), rising at once and falling only a semitone late (hysteresis), and a change crossfades the two levels' reads linearly over the segment.

**Why this resampler.** At 2× oversampling the optimal polynomial's images are about 118 dB down (its modified SNR in the paper is 111.4 dB, against 35 dB for 6-point Lagrange or Hermite of the same order at 2×), so the half-band filter sets the floor. The price is a droop the paper expects a pre-emphasis to fix (section 8): −1.117 dB at 0.1 and −5.762 dB at 0.225 of the level's rate without it, within 0.05 dB to 0.225 with it. Rejected: linear or 4-point Hermite on the raw samples (far higher images and a dull top, by the paper's tables), a windowed sinc per output sample (tens of taps per voice-sample, and the mip levels would still be needed for transposition up), resampling the whole sound per note (allocation and work at note-on, on the audio thread).

## Measurements

From `crates/enth-dsp/src/sample/tests.rs` and `crates/enth-engine/tests/attack.rs` (`cargo test -p enth-engine --test attack -- --include-ignored --nocapture`), x86_64:

| What | Measured |
| --- | --- |
| A 440 Hz sine read at its own speed (48 kHz into 48 kHz), largest error | $1.06\times10^{-6}$ of the peak (−119.5 dB) |
| The read between samples, 480 Hz … 19.2 kHz at 48 kHz | within 0.29 % (0.05 dB) of the sine |
| Pass band, polynomial and pre-emphasis together | flat within 0.05 dB to 0.45 of the asset's rate |
| The polynomial's images (0.775 … 1.225 of the level's rate) | below −117 dB |
| Every mip level, a 6 kHz tone on levels 3 and up | below $5\times10^{-5}$ (80 dB under the tone) |
| Pitch: track on, key 72 (root 60); a fifth down; root 72; a +2 st bend; track off with semi +12, fine −50 at keys 40 and 90; 22.05 kHz and 96 kHz assets at 48 kHz | within 0.05 ct (0.0000 ct printed) |
| The end of a 200 ms sound | silent 44 samples after its last frame (the filters' tails) |
| `length` 50 ms, `fade` 20 ms | silent from sample 3359 (70 ms = 3360) |
| `start` 101 ms (at 0.87 of the peak) | largest step 0.01528, the tone's own; largest second difference 4.0 times the tone's (a linear one-segment fade would be 15 times, a cut 460) |
| Mono retrigger (a 330 Hz tone restarted a tone up) | largest second difference 0.00186 around it, under the two tones' own (0.00069 + 0.00084) times 1.5 |
| Three mono retriggers 32 samples apart on a held 330 Hz tone (`quick_mono_retriggers_cut_no_tail`) | largest second difference 0.00072 around them, the tone's own 0.00069; largest step 0.01528, the tone's (before lane SFU's fix: 0.14095 and 0.12978, the first read cut to 0) |
| A retrigger 32 samples into a note that starts at 101 ms, during its 1 ms fade-in (`a_retrigger_during_the_fade_in_fades_out_from_where_it_was`) | largest step 0.01528, the tone's; largest second difference 4.8 times the tone's, the fade-in's own curvature (before: a step of 0.03128 and 28.6 times, the tail starting at full level) |

**Aliasing**, measured with the repo's harness (`enth_dsp::alias`): a band-limited saw on middle C (harmonics to 21.6 kHz, 0.45 of 48 kHz; 131,072 frames, the asset cap) with `track` on, from two octaves down to three up, in dB of the harmonics. Up to key 78 the harness's own measure (32,768 samples); above, the sound is shorter than that and a short window (8,192, ±4 bins) measures it:

| Key | $f_0$ | Alias |
| --- | --- | --- |
| 36 | 65.4 Hz | −89.6 dB |
| 48 | 130.8 Hz | −88.8 dB |
| 60 (as recorded) | 261.6 Hz | −88.7 dB |
| 61 | 277.2 Hz | −90.8 dB |
| 66 | 370.0 Hz | −90.0 dB |
| 72 | 523.3 Hz | −91.2 dB |
| 78 | 740.0 Hz | −92.7 dB (short window −88.2) |
| 84 | 1046.5 Hz | −87.8 dB (short) |
| 90 | 1480.0 Hz | −87.9 dB (short) |
| 95 | 1975.5 Hz | −90.4 dB (short) |
| 96 | 2093.0 Hz | −89.6 dB (short) |

The asset's own samples, read by no resampler, measure −88.7 dB (−86.6 dB on the short window): PCM16's quantisation is the floor, and no transposition rises above it. The test bounds every point at −85 dB.

**State, memory and preparation** (the ignored test `state_memory_and_preparation_time`, the best of five, run while other tests ran):

| | Measured |
| --- | --- |
| The module | 56 bytes by value, and its 32 voices' state on the heap, 32,512 bytes, allocated when the plan is prepared (lane SFU: room for 30 fading reads per voice; before, one, and 2,592 bytes inline); the bank is shared behind an `Arc` (a snapshot copies the 32 KB, never the bank) |
| A 30 ms click (1,440 frames at 48 kHz) | 8 levels, 6,868 floats (27 KB), 4.1 ms to build (the first build also designs the filters) |
| 1 s at 48 kHz | 192,380 floats (0.77 MB, 8.0× the PCM16 data), 52 ms |
| The cap, 131,072 frames at 48 kHz or 192 kHz | 523,370 floats (2.09 MB), 133–136 ms |

A plan that keeps the asset (any edit but the binding and the data) rebuilds nothing: the bank is found by id. The audio thread never decodes, allocates or blocks; a retired plan's bank is dropped where the plan is collected.

## Cost

The `attack` case of `benches/cost.rs`: `attack2` at its defaults (track off) playing a synthesised 2 s noise at 44.1 kHz, so all 16 voices read for the whole second at a step of 0.919. Measured 2026-12-15 on the lane's merge of main `11c2d095`: 130,648,466 instructions against `base_16v`'s 37,803,740, so about 1,930 per frame and 121 per voice-sample (the 6-point read of the 2x bank and the envelope's and the level's ramps). The limit in `cost.rs` is 143,714,000 (+10 %). A real attack layer is a few tens of milliseconds long; once its sound has ended a voice skips the read, and only a pitch `exp2` and the level ramp per segment remain (docs/dsp/cost.md).

## The comparison kit

[`content/tex/`](../../content/tex/README.md): a synthesised pluck BEFORE, and AFTER with an attack layer of a synthesised noise-and-click (at 40 %, and at 10 % in `pluck-attack-low`); the same patch with its asset stripped and the recovery command; audition commands and the measured attack spectrum. The 40 % version was heard on December 15, 2026 (above); nobody has listened to the 10 % one.

## Level in a mix

`level` is linear, so halving it lowers the layer by 6 dB. On the kit's soft pluck (a triangle under a 400 ms decay, no filter; `velocity` 50 %, `pluck.perf.json`), the share of the first 10 ms above 4 kHz, measured with the kit's method (`content/tex/measure.py`: the mid signal, a 10 ms Hann window, a 2048-point FFT) on copies of `pluck-attack` at each level (lane SNG, 2026-12-15):

| `attack1.level` | C3, velocity 100 | E3, 70 | G3, 40 | C4, 100 | G2, 100 | C major chord, 90 |
| --- | --- | --- | --- | --- | --- | --- |
| no layer | −52.9 dB | −49.9 | −47.5 | −44.4 | −57.1 | −47.4 |
| 40 % (the kit's `pluck-attack`, heard) | −17.9 | −19.1 | −20.6 | −17.9 | −17.6 | −11.8 |
| 20 % | −23.8 | −25.1 | −26.6 | −23.9 | −23.6 | −17.6 |
| 10 % (`pluck-attack-low`) | −29.8 | −31.1 | −32.5 | −29.7 | −29.6 | −23.6 |
| 5 % | −35.8 | −36.9 | −38.1 | −35.3 | −35.6 | −29.6 |
| 2.5 % | −41.6 | −42.3 | −42.9 | −39.9 | −41.5 | −35.4 |

The onset's level (the first 10 ms) stays within 0.1 dB of the pluck alone at 20 % and below (+0.1 to +0.5 dB at 40 %), and the body 100 to 300 ms after the onset is the same to 0.01 dB at every level.

**A starting point for a sparse mix: about 10 %** (−12 dB from the kit's 40 %), with `velocity` at 50 % or more so soft notes carry less of it; raise it from there only while the click still reads as the note's start. The recommendation follows the listener's sentence above and the table; nobody has listened to 10 %. The level that sounds right depends on the asset (a 30 ms noise-and-click here), on what follows the layer in the voice (a low-pass after it takes the top off) and on the mix around it. The module's own default, 100 %, plays the asset as recorded, for a layer that is the whole attack rather than an edge on a body.

## What it does not do

- No loop, no reverse, no stereo asset (a stereo file is mixed to mono when added), no modulation of `start` (it is read at the note's start), no sample-accurate retrigger inside a segment (events land on the 32-sample grid, as everywhere in the engine).
- A retrigger restarts the sound only in mono mode; legato notes slide the pitch of the sound that plays (`track` on) without restarting it.
- The read's pass band ends at 0.45 of the asset's rate: a 48 kHz asset loses what lies above 21.6 kHz.

## Pitch facts (the phrase judge)

Its row in `crates/enth-cli/src/judge/facts.rs` (docs/agent-cli.md, "Where the pitch comes from"): **pitched**, `semi` and `fine` move it by their units and `track` and `root` by no one size (`How::FromRoot`), `start` changes what is heard without moving it, harmonic. A click or breath has no pitch, but the judge cannot know what an asset holds, so it counts the layer on the note: a change of those four reads as a change of the notes.

## Tests and goldens

- `enth-dsp`: `sample/tests.rs` (integer positions read the source; a sine between samples; the emphasised read flat and its images; every level's band; the level's hysteresis; reads past the end silent and the tails dying; a one-frame sound; one bank per asset per thread; the filters' design; the bank pinned bit for bit).
- `enth-engine`: `tests/attack.rs` (the measurements above: silent without its asset or with a missing one; once per note; track, root, bends, semi and fine; other rates; length, fade and start; velocity; the mono retrigger, quick retriggers and a retrigger during the fade-in; the same bits for any host block and any render seed; an edit plays on through a swap while another asset crossfades; aliasing), `tests/reserved_kinds.rs`, the `attack` case of `benches/cost.rs`.
- `enth-patch`: `tests/attack.rs` (the binding through the file, the ops and their inverses, the wire form by prefix, the diff; hashes and the canonical form follow it; an entry a module plays cannot be removed and its change is heard), `tests/rejections.rs` (`asset_in_use`), the catalogue's `nine_parameters_in_the_design_pages_order` and `attack_runs_per_voice`, the reserved-kinds snapshot.
- `enth-cli`: `tests/attack.rs` (by key: `params`, `apply` with `add`, `set`, `route` and `use_asset`, `asset add --to`, `get`, `render`, `audition`; stripped and recovered bit for bit), `tests/reserved_kinds.rs` (hidden).
- Goldens (each embeds its synthesised asset): `attack-click` (a 30 ms noise-and-click at its own speed over the init saw, a chord at three velocities), `attack-track` (a 24 kHz pluck transient on middle C with `track`, `start`, `length` and `fade`, an LFO on `semi`, a bend, keys from C2 to C7: mip levels 0–3), `attack-retrigger` (mono retriggers, velocity 100 %, the level automated, a fresh note after the sound has ended). The resume test (`tests/golden/tests/resume.rs`) passes for all three. Through the plugin, `cargo xtask host-render`'s CLI = plugin (`crates/enth-plugin/tests/cli-equal.profile.toml`) gives the engine's hashes for `attack-click` and `attack-track` at host blocks 1, 64, 100 and 4096; `attack-retrigger` is skipped there, since its automation of an engine address has no host parameter (as `wt-automation`).

## Provenance

- O. Niemitalo, "Polynomial Interpolators for High-Quality Resampling of Oversampled Audio", revised version, October 2001 ("Distribute, host and use this paper freely"): the "optimal 2×" 6-point, 5th-order polynomial (section 6.13), its coefficients copied digit for digit; the pre-emphasis it presumes (section 8) is designed here. THIRD_PARTY_NOTICES.md.
- J. F. Kaiser's window and its $\beta$ formula for the FIR designs (textbook; no code taken).
- No code from any sampler was read or ported.

## Parameters

The table, generated from `crates/enth-patch/src/catalogue/attack.rs` by `cargo test -p enth-patch --test catalogue -- --ignored --nocapture print_reserved_markdown`:

### `attack` — Attack (generators, ids `attack1`, `attack2`…; 9 parameters)

| Key | Unit | Range | Scale | Default | Flags | Tier | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `level` | percent | 0% … 100% | linear | 100% | mod, auto | basic | Output level of the attack layer into the voice, as a linear percentage. |
| `start` | ms | 0ms … 2s | power 2 | 0ms | auto | intermediate | Where in the sound each note starts, in ms: 0 plays it from its beginning; later skips its first part (with a 1 ms fade-in). |
| `track` | none | off, on | toggle | off | auto | intermediate | Off plays the sound at its own speed on every note (a fixed click or breath); on plays it at the note's pitch, at its own speed on the root key, following bends. |
| `root` | none | 0 … 127 | int | 60 | auto | advanced | With key tracking on, the MIDI key on which the sound plays at its own speed (60 is middle C). |
| `semi` | semitones | -48st … +48st | linear | 0st | mod, auto | basic | Transposition in semitones, with key tracking on or off: +12 plays the sound twice as fast, an octave up. |
| `fine` | cents | -100ct … +100ct | linear | 0ct | mod, auto | basic | Fine transposition in cents. |
| `length` | ms | 1ms … 20s | log | 20s | auto | intermediate | How long the sound plays before it fades out, in ms of what you hear; the top plays the whole sound. |
| `fade` | ms | 1ms … 5s | log | 10ms | auto | intermediate | How long the fade-out after the length takes, in ms (a raised cosine). |
| `velocity` | percent | 0% … 100% | linear | 50% | auto | intermediate | How much the note's velocity sets the layer's level: 0 % plays every note at full level, 100 % scales it by the velocity. |
