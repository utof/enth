# The spectral table compiler (`enth-dsp::spectral`)

- **Status: implemented (lane SPC, 2026-12-14).** One shared kernel that turns harmonic descriptions into the band-limited, mip-mapped frames a wavetable oscillator reads. It builds every built-in table of `osc` and `wt` (with the bits they always had) and the frames of the hidden `spectrum` oscillator ([spectrum.md](spectrum.md)). A glottal-pulse source, an imported wavetable or a PADsynth-style table can use it as it is.
- Code: `crates/enth-dsp/src/spectral.rs`; the layout and the read are `crates/enth-dsp/src/wavetable.rs`'s ([osc.md](osc.md#wavetables)); `wt::Table::compiled` plays compiled frames through the `wt` voice.
- Sources: none ported. It is the integer-indexed additive generator `osc`'s tables always used, restructured (below). The research behind the spectrum work is `_local/research/2026-12-14-18-additive-spectral-and-wavetable.md` (local, not in the repo).

## What it does

A **spectrum** is, for each harmonic `k = 1 … 256`, the coefficient of `sin(k·x)` and of `cos(k·x)`. You compile a list of spectra, one per frame, and get **frames**: each frame holds 9 mip levels, level `l` keeping the harmonics `1 … 256 >> l` at `max(32 · (256 >> l), 1024)` samples per cycle (8,192, 4,096, 2,048, then 1,024 six times) plus 3 guard samples. A note picks the level whose top harmonic stays under the alias limit (`min(0.5, 1 − 20 kHz / sample rate)` of the sample rate), reads it with a 4-point Hermite interpolation in phase, and cross-fades two neighbouring frames linearly by the frame position. This is exactly the layout and the read of `osc`'s `table` wave and of `wt`.

```rust
use enth_dsp::spectral::{compile, compile_fn, Normalise, Spectrum};

// One frame per spectrum.
let mut a = Spectrum::silent();
for k in 1..=24 {
    a.set(k, 1.0 / k as f64, 0.0); // harmonic k: amplitude 1/k, sine phase (a saw's spectrum)
}
let mut b = Spectrum::silent();
b.set(1, 1.0, 0.0).set(3, 0.5, 0.25); // phase in turns: 0.25 is cosine phase
let frames = compile(&[a, b], Normalise::Shared);

// Or ask for each frame (frame index, a silent spectrum to fill).
let morph = compile_fn(13, Normalise::Shared, &mut |i, s| {
    let t = i as f64 / 12.0;
    s.set(1, 1.0, 0.0).set(2, t, 0.0);
});
let table = enth_dsp::wt::Table::compiled(morph).unwrap(); // 13 frames: what `wt`'s voice plays
```

### API

| Item | What it is |
| --- | --- |
| `Spectrum::silent()` | No harmonics |
| `Spectrum::set(k, amplitude, phase)` | Harmonic `k` as `amplitude · sin(k·x + 2π·phase)`, phase in turns; phase 0 stores exactly `amplitude` as the sine coefficient |
| `Spectrum::set_coefficients(k, sin, cos)` | Harmonic `k` as the coefficients of `sin(k·x)` and `cos(k·x)` (the built-in tables' form) |
| `Spectrum::coefficients(k)`, `amplitude(k)`, `top()` | Read back; `top` is the highest harmonic that is not zero |
| `Normalise::PerFrame` | Each frame by `1 / its own level-0 peak` (the built-in tables): every frame peaks at 1 |
| `Normalise::Shared` | Every frame by `1 / the largest level-0 peak of all frames`: the loudest frame peaks at 1, the others keep their level relative to it, so a cross-fade between frames is a per-harmonic interpolation of the spectra as given. **Use this for a morph.** |
| `Normalise::Gain(g)` | Every frame by `g`: the amplitudes as given |
| `compile(&[Spectrum], Normalise) -> Frames` | One frame per spectrum |
| `compile_fn(count, Normalise, &mut |i, &mut Spectrum|) -> Frames` | `count` frames, filled on request |
| `Frames::count`, `scale(f)`, `row(f, level)`, `data`, `into_data`, `bytes`, `fingerprint` | The result: the scale each frame got, one level's samples (`x(−1), x(0) … x(N−1), x(N), x(N+1)`), the raw data, its size and its FNV-1a fingerprint |
| `Frames::cursor(level, frame_pos)` | A reader for any number of frames: `.read(phase)` is the Hermite read cross-faded between the two frames around `frame_pos` (clamped to `0 … count − 1`); for 13 frames it is exactly `wt::Table::cursor`'s |
| `wt::Table::compiled(Frames) -> Option<Table>` | 13 frames as a `wt` table, played by `wt::Voice` with every `wt` feature (warps, PM, feedback, unison) |
| `spectral::{level_len, level_for, alias_limit}` | Re-exported from `wavetable` |

## How it computes

Exact integer-indexed additive synthesis in `f64`: harmonic `k` at sample `n` of a level of `N` samples is `SINE[(k · n · 8192 / N) mod 8192]`, from one table of `sin(2π · i / 8192)` built with the pinned `libm` (`cos` is the same table a quarter turn on). There is no phase accumulation, so no drift and no rounding that depends on the harmonic. The sums run in ascending `k`, the sine term before the cosine term, a zero coefficient skipped; the scale is applied in `f64`; each sample is rounded to `f32` once. Only `+ − × ÷` and `libm`: no FFT (so no platform twiddles), no `mul_add`, no SIMD. **The data is bit-identical on x86_64, AArch64 and wasm32.**

**One pass for all levels (new with the compiler).** Level `l`'s sample `i` reads the sine table at index `k · i · step` with `step = 8192 / N`, which is level 0's index at sample `i · step`. So level `l` is exactly level 0's running sum, taken at every `step`-th sample just after harmonic `256 >> l` has been added. The compiler sums level 0 once and copies each level out as the harmonic count passes the level's top. Those are the same additions in the same order as summing each level on its own, which is what `wavetable::build` did before, so **every built-in table keeps its bits**: the ten pinned fingerprints (`osc`'s five, `wt`'s five) are unchanged, and a test compiles all ten plus six random spectra (1 to 256 harmonics, with and without cosine terms) through a kept copy of the old generator and compares the fingerprints. The loop also stops at the highest harmonic that is not zero.

## Accuracy (tests in `spectral.rs`, 2026-12-14)

| Check | Bound | Measured |
| --- | --- | --- |
| One harmonic (k = 1, 7, 24, 200; phases 0, 0.25, 0.1, 0.6) at gain 1, every level that holds it: amplitude and phase by a DFT of the row, and every 37th sample against `0.5 · sin(2πkn/N + 2π·phase)` in `f64` | 1e-7 (amplitude, phase in turns, sample) | passes; levels above `k`'s top hold exact zeros |
| A 256-harmonic saw (`−2/(πk)`) and square (`4/(πk)`, odd `k`) at gain 1: each harmonic of each level against the closed form, relative to the fundamental | 1e-6 | worst 4.7e-9 (the `f32` rounding) |
| Nothing above a level's top harmonic | 1e-7 of the fundamental | passes |
| Shared normalisation: two frames keep their level ratio; half way between them is the spectrum half way between | 1e-6 | passes |
| Built-in tables and random spectra against the old generator | same bits | same bits |

## Aliasing (the repo's harness, `alias::alias_db` with report 02's measure)

Compiled 13-frame tables played by `wt::Voice` at 48 kHz, keys 24 to 105 (`compiled_tables_are_band_limited_when_played`):

| Table | Worst alias (bound) |
| --- | --- |
| A 256-harmonic saw (`1/k`, sine phase) | −93.8 dB (−90 dB, as the built-in `wt` tables' −92.6 dB) |
| A flat 256-harmonic spectrum (Newman phases): the worst case, every level's top harmonic as loud as the fundamental, where the 4-point read at 32 samples per cycle is weakest | −88.3 dB (−85 dB) |

The `spectrum` oscillator's 24-harmonic tables are measured through the engine in [spectrum.md](spectrum.md).

## Cost

Building runs at plan-compile time (it allocates), never on the audio thread. Level 0 costs 8,192 multiply-adds per harmonic that is not zero, twice that with a cosine term; copying the lower levels out is a few percent on top. The working memory is one `f64` cycle (64 KB) plus one frame of `f64` rows (164 KB), or all frames' rows for `Shared` (2.1 MB for 13 frames).

| Table (13 frames) | Before the compiler (each level summed alone) | The compiler | Per frame |
| --- | --- | --- | --- |
| 24 harmonics, sine phase | 8.6 ms | 4.1 ms | 0.31 ms |
| 24 harmonics with phases (sine and cosine terms) | 14.1 ms | 6.9 ms | 0.53 ms |
| 256 harmonics, sine phase | 50.9 ms | 33.2 ms | 2.6 ms |
| 256 harmonics with phases | 99.6 ms | 79.7 ms | 6.1 ms |

Medians of 9 builds, release build, one thread, on a loaded laptop (2026-12-14; a scratch program outside the repo, since core crates read no clock; the "before" column is the old algorithm with `std`'s `sin` for the sine table, which does not matter for the timing). The built-in `wt` tables take 3.6 ms (`metal`) to 31 ms (`basic`) each.

**Memory per table:** 20,507 floats per frame (82 KB): 13 frames are 1.07 MB, 33 frames 2.7 MB. The built-in tables are built once per process and shared (`Arc`); a `spectrum` module's table is its own, built when the plan compiles.

## Using it from another lane

- **A glottal-pulse source** (VOX): compute the pulse's harmonic amplitudes and phases (the LF model's spectrum, or a DFT of one period computed in `f64` with `alias::fft` — that FFT is the scalar one with a fixed twiddle table, deterministic everywhere), `set` them per frame for a few open quotients, `compile_fn(13, Normalise::Shared, …)`, and play with `wt::Table::compiled`. Keep the phases: a glottal pulse's shape lives in them.
- **Wavetable import**: a DFT of each imported cycle (resampled to a power of two) gives the coefficients; `Normalise::PerFrame` matches how most wavetable synths treat imported frames.
- **PADsynth tables** need a long single-cycle buffer with spread partials, not a mip-mapped harmonic table: the same integer-indexed idea applies, the layout does not. Not built.
- **More than 13 frames** (the research note suggests 17 to 33 for strongly nonlinear morphs): `compile` takes any count and `Frames::cursor` reads it; only `wt::Table` is fixed at 13.
