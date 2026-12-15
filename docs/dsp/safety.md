# Safety limiter (`enth-dsp::safety`, kind `safety`)

- Lane: SAF (2026-12-14). Hidden kind `safety` (discriminant 23, appended after S2a's kinds, lane VOX's `vocal`, lane WID's three and lane SPC's `spectrum`), `fx` section, global rate, **not** `time_based`. Catalogue: `crates/enth-patch/src/catalogue/safety.rs`.
- Code: `crates/enth-dsp/src/safety.rs` (the core and its white-box tests); the engine module `crates/enth-engine/src/modules/safety.rs`; the engine step in `engine.rs` (`render_plan`, step 8). Tests through the engine: `crates/enth-engine/tests/safety.rs`; through the CLI: `crates/enth-cli/tests/reserved_kinds.rs`. Cost: the `safety` and `heavy_safety_16v` cases of `crates/enth-engine/benches/cost.rs` ([cost.md](cost.md)).
- Decisions: [ADR-0006](../adr/0006-effects-strategy.md) (zero latency; its 2026-12-14 note records how this stage reads it).
- **Nobody has listened to it yet.** Everything below is measured, not heard.

A zero-latency stereo peak limiter for ears and speakers: it keeps every output sample at or under a ceiling (−1 dBFS by default), changes nothing at all below its knee, and turns NaN and infinity into silence. It is our own code, written from the design in Signalsmith's article "Designing a straightforward limiter" (2022: the gain a peak requires, held, then released exponentially) and the soft-knee idea of Giannoulis, Massberg and Reiss (JAES 60(6), 2012). No code was ported, so it has no notice. Signalsmith's look-ahead smoothing (`basics/limiter.h`) is not used: it delays the audio, and enth's effects have zero latency.

## Where it runs

The engine runs every `safety` module **after `master.level`**, as the last thing before the output, wherever it sits in `fx`: the other effects run in their order, then the master level (−36 … +12 dB), then the safety stages. So `master.level` at +12 dB cannot push the output past the ceiling. The monitor bypass (ADR-0006's global FX bypass) applies to `time_based` effects only, so it never turns the stage off.

Turn it on: add the module, like any effect (`enth apply p.patch.json --ops '{"add": "safety"}'`; its id is `safety1`). Its parameters are addressed as usual (`safety1.ceiling`). It is hidden: `enth modules` and the plugin's Add menu do not list it, but every command takes it by key and address.

## Signal path, per frame

With `C` the ceiling, `W` the knee width (both linear amplitude from dB), `K = C·10^(−W/20)` the knee start:

```text
x_L, x_R  ← 0 if non-finite (counted)                          sanitise
p         = min(max(|x_L|, |x_R|), 1e30)                       linked detector (one gain for both channels)
if e = 0 and p ≤ K: output = input, next frame                  at rest below the knee: the identity
if hold > 0: hold −= 1  else: e ← e·d                           hold, then a constant-dB-per-frame fall
if p ≥ e: e ← p, hold ← H                                       instant attack: the current sample is covered
elif p ≥ e·10^(−1/20): hold ← H                                 a peak within 1 dB re-arms the hold
if e ≤ K: e ← 0, hold ← 0, output = input, next frame           recovered: back to rest, exactly
u         = (e − K)/(C − K)
curve(e)  = K + (C − K)·(u − u²/4)  if u < 2,  else C           soft knee: slope 1 at K, slope 0 at C
g         = curve(e)/e
y_L, y_R  = clamp(x·g, −C, C)                                   only rounding can reach the clamp
```

- `H` = `hold` ms in frames; `d = 10^(−(20 + knee_dB)/(20·N))` with `N` = `release` ms in frames: the envelope falls `20 + knee` dB in `release` ms, so **a 20 dB reduction recovers completely (to the identity) `hold + release` after its last peak**.
- `curve(e)/e` falls as `e` rises, so `|x·g| ≤ curve(e) ≤ C` for every `|x| ≤ e`: no output sample is above the ceiling, by construction; the clamp only catches rounding. On the first sample of a transient `e = |x|`, so the output there is exactly the soft clip `sign(x)·curve(|x|)`: the soft clip at the ceiling and the limiter are one curve.
- **Bit-transparent below the knee.** While no sample goes above `K` (−4 dBFS at the defaults), the envelope stays exactly 0 and the frame is not touched (`−0.0` and subnormals included). After a reduction the envelope falls to `K` and is reset to exactly 0, so the stage is the identity again, bit for bit, and nothing decays into subnormals.
- **Release is smooth.** The gain moves at most `(20 + knee)/N` dB per frame on the way back (0.0024 dB per frame at the defaults), monotonic; the hold keeps a steady bass note from rippling (a 40 Hz sine at +6 dB over the ceiling: under 0.01 dB of ripple), because each of its peaks re-arms the hold before the gain moves.
- **Deterministic and real-time safe:** `+ − × ÷`, comparisons and clamps per frame; `libm` (`exp`, `powf`) only when a parameter changes; no heap memory, no recursion below `K`. A plan swap carries the envelope, the hold and the reading (`copy_state_from` / `take_state_from`). When the stage is at rest and its input is silent, the engine skips it: bit-identical to running it.

## Parameters

| Key | Unit | Range | Scale | Default | Flags | Tier | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `ceiling` | dB | −24 … 0 | linear | −1 | auto | intermediate | The highest level any output sample may reach; −1 dB leaves room for the peaks between samples. |
| `knee` | dB | 0 … 12 | linear | 3 | auto | advanced | How far below the ceiling it starts to act, rounding peaks off softly; 0 is a hard limiter. |
| `hold` | ms | 0 … 100 | linear | 20 | auto | advanced | How long a peak's reduction is held before it lets go (covers a 50 Hz cycle). |
| `release` | ms | 10 … 2,000 | log | 200 | auto | advanced | How long a 20 dB reduction takes to recover completely once the hold is over. |

None is modulatable: a ceiling that an LFO moves is not a safety stage. `ceiling` and `knee` are smoothed (10 ms, linear) like every effect parameter. **No `mix`:** catalogue rule 4 gives every effect a `mix`, and this kind is the documented exception, because a dry share would put unlimited signal back on the output.

## The reading

`Engine::safety()` returns the ceiling and a `SafetyReading` (cumulative since the stage was created or reset): the smallest gain applied (`max_reduction_db()` gives it in dB), the frames during which the gain was below 1, and the non-finite samples it silenced. `enth render` reports it as `enth.render/1`'s `safety` object (left out when the patch has no stage):

```json
"safety": {"ceiling_db": -1.0, "max_reduction_db": 21.4, "reduced_s": 1.62, "reduced_pct": 54.0, "non_finite": 0}
```

## NaN and infinity at the engine's output

Independently of this stage, the engine now replaces every non-finite output sample by 0.0 before it leaves `process` (a branch-free scan of each segment; the count is `EngineStats::non_finite_samples`, and `enth render` prints a note when it is not 0). Before, release builds passed a NaN through to the host and to WAVs; debug builds still panic on it first (the `debug_assert` stays, as a bug detector). A sound patch never produces one, so no golden case changes.

## Measured

All at the defaults (ceiling −1 dBFS, knee 3 dB, hold 20 ms, release 200 ms), 48 kHz, through the engine (`tests/safety.rs`, `cargo test -p enth-engine --test safety -- --nocapture`).

| Case | Without the stage | With it: sample peak | 4× true peak | Over the ceiling |
| --- | --- | --- | --- | --- |
| 8 sines at +12 dB master, bent −48 … +48 semitones over 2 s | above +12 dBFS | −1.000 dBFS | −0.579 dBTP | +0.42 dB |
| 16 saws into a `ladder` at resonance 100 % (self-oscillating at 700 Hz), +12 dB master | above +12 dBFS | −1.000 dBFS | −0.956 dBTP | +0.04 dB |
| A sine at 12,001 Hz (a quarter of the rate, the worst case for a pure tone), +12 dB master | above +12 dBFS | −1.000 dBFS | +0.865 dBTP | +1.87 dB |

The 4× true peak is a 64-point windowed-sinc reading at three points between every pair of samples. **The ceiling:** the stage limits sample peaks only (no oversampling, by the brief), so an inter-sample peak can rise above it; on music-like material (the sweep, the ringing filter) by under 0.5 dB, and on a pure tone near a quarter of the sample rate by up to 3 dB in theory (1.9 dB measured here). −1 dBFS therefore keeps the realistic hard cases under 0 dBTP, and the default is −1 dBFS. A ceiling that guarantees 0 dBTP for every signal would be −3 dBFS, or a 4× oversampled detector, which this stage does not have.

Tests (all pass): no sample above the ceiling for ceilings of −12 / −1 / 0 dB and knees of 0 / 3 / 12 dB at amplitudes up to `f32::MAX`; the identity below the knee bit for bit, in the core and through the engine (a quiet patch with every P1 kind, with and without the stage: the same bits); a 20 dB overshoot recovers within `hold + release` (+2 frames) and not 10 ms sooner; release steps within 1 % of the stated rate and monotonic; linked gain (left and right gains equal within 1e-5 on a panned patch); runs after `master.level` and after a compressor with +24 dB make-up wherever it sits in `fx` (the same bits in either position); a plan swap mid-reduction gives the bits of no swap; `assert_no_alloc` around every block; NaN and ±∞ inputs become 0 and are counted.

Cost ([cost.md](cost.md)): about 76 instructions per frame while it limits (its `safety` row, where it acts for 99.9 % of the second), about 35 per frame on the heavy reference (`heavy_safety_16v` minus `heavy_16v`); below the knee it only reads and compares the two samples (not measured separately). The engine's NaN guard costs about 2.4 per frame on every patch.

## Comparison kit (measured; nobody has listened)

Five BEFORE/AFTER pairs, each AFTER being its BEFORE plus `{"add": "safety"}` at the defaults, made from the CLI's templates so anyone can rebuild them: the kit is [`content/saf/`](../../content/saf/README.md) (lane SAF's, moved into the repository by lane FIX on 2026-12-15; `make_kit.py ENTH` writes the patches, `measure.py ENTH` this table, re-measured on 2026-12-15: the same numbers). Peaks from `enth render` (both channels; the true peak is its 4× reading), loudness from `enth describe` on the WAV.

| Pair | BEFORE | | Sample peak (dBFS) | True peak (dBTP) | Clipped (%) | LUFS-I | Max reduction (dB) | Acting (s / % of the clip) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| hot | `pad_2osc`, master +12 dB, 4-note chord | before | +22.67 | +22.68 | 50.4 | +9.4 | | |
| | | after | −1.00 | −0.95 | 0 | −11.3 | 23.7 | 3.02 / 75.6 |
| warm | `bass_sub`, master +6 dB, a 4-note bass line | before | +6.41 | +6.42 | 19.2 | −7.5 | | |
| | | after | −1.00 | −0.98 | 0 | −13.3 | 7.4 | 3.07 / 76.8 |
| ring | `init` + `ladder` at resonance 100 %, 700 Hz, master +12 dB, chord | before | +8.55 | +8.56 | 13.7 | −2.9 | | |
| | | after | −1.00 | −0.96 | 0 | −10.3 | 9.6 | 2.61 / 65.3 |
| init | `init` as it comes, the default note | before | −3.22 | −2.39 | 0 | −12.1 | | |
| | | after | −3.26 | −2.44 | 0 | −12.1 | 0.04 | 0.04 / 1.4 |
| quiet | `init`, master −12 dB | before | −15.21 | −14.39 | 0 | −24.1 | | |
| | | after | −15.21 | −14.39 | 0 | −24.1 | 0 | 0 / 0 (sample data identical, bit for bit) |

- `init` as it comes peaks at −3.2 dBFS, above the default knee start (−4 dBFS), so the stage takes 0.04 dB off its loudest moments: **the threshold is `ceiling − knee`, not the ceiling.** A patch that must pass untouched stays under −4 dBFS (or the stage gets a smaller knee).
- The hot pad is extreme on purpose (23.7 dB of reduction); the bass and the ringing filter are the realistic overshoots (7–10 dB).

To hear it (mono 16-bit 24 kHz clips, level-matched to −20 LUFS; `audition.json` lists each clip's gain), from `content/saf/` (its README has the warm and ring pairs too):

```sh
# The stage against the clean float signal (what the limiting does to the sound):
enth audition patches/hot-before.patch.json patches/hot-after.patch.json --labels before,after --perf chord.perf.json --out clips/hot
# The stage against what an interface plays without it (BEFORE as 24-bit PCM, clipped at full scale):
enth render patches/hot-before.patch.json --perf chord.perf.json --bits 24 --out hot-before-pcm24.wav
enth audition hot-before-pcm24.wav patches/hot-after.patch.json --labels clipped,limited --perf chord.perf.json --out clips/hot-clipped
```

The hot pair is the `pad_2osc` template with `--set master.level=+12dB`, and its AFTER the same with `--ops '{"add":"safety"}'`; `chord.perf.json` is C3 E3 G3 B3 at velocity 110, held 2.5 s of 4.

The first comparison is the honest one for the stage's sound: `audition` level-matches from the float render, so its BEFORE clip is the unclipped signal turned down (−29.5 dB), not what a DAC would play. The second puts the clipped PCM file beside it. What to listen for: pumping after the chord's attack (the 20 ms hold and 200 ms release), distortion on the bass's first cycles (the instant attack soft-clips the first peak), and how the ringing filter's tone changes when 10 dB comes off it.
