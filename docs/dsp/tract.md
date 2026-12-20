# Vocal tract (`tract`; `enth-dsp::tract`, `enth-engine::modules::tract`)

- **Status: built, hidden, waiting for a listener (lane V3F, 2026-12-20).** Kind `tract`, discriminant 32 (appended after lane LAG's `lag`), section `voice_fx`, id prefix `tract` (tract1, tract2…), rate voice. `ModuleSpec::hidden`: a patch, the engine and every CLI op take it by key (`enth params tract` or `vocal_tract`, `{"add": "tract"}`, `set`, `route`, `get`, `render`, `audition`), but the Add menu (outside its "Experimental modules" switch), `enth modules`, the generator, `lesson-coverage` and suggestions do not list it. [Listing it](#listing-it) says what that needs.
- Code: `crates/enth-dsp/src/tract.rs` (the three paths, their closed forms) with `tract/tests.rs` (white-box tests), `crates/enth-engine/src/modules/tract.rs` (the per-voice module). Catalogue entry: `crates/enth-patch/src/catalogue/tract.rs`. Engine-level acceptance tests: `crates/enth-engine/tests/tract.rs`; the CLI's: `crates/enth-cli/tests/tract.rs`. Goldens: `tests/golden/cases/tract-*.toml`. The comparison kit: `content/tract/`.
- What it is: the backlog's first "High" row ([agent-feedback-backlog.md](../agent-feedback-backlog.md)): "independently shape the pitched vowel, breath and consonant. Try adjustable third formant, separate band gains and bandwidths, and an independently filtered noise path." One voice's pitched sound, its breath and its consonant, **each through a filter of its own**: the voice through Klatt's cascade with **four movable formants and a width in Hz for each**; the breath through **its own bank** at the vowel's centres, with **its own widths and a gain per formant**; the consonant through **two free bands** with a level each, beside both.
- Sources: K. N. Klatt, "Software for a cascade/parallel formant synthesizer", *JASA* 67(3), 1980 (the cascade of two-pole resonators, Table I's F4/F5 and their widths, Fig. 6's one noise generator feeding aspiration and frication); D. H. Klatt and L. C. Klatt, "Analysis, synthesis, and perception of voice quality variations among female and male talkers", *JASA* 87(2), 1990 (KLSYN88: frication through parallel resonators with gains A2F–A6F and bandwidths B2F–B6F of their own, plus a bypass AB; a wider first formant while the glottis is open). The TPT state-variable section is [svf.md](svf.md)'s (A. Simper, Cytomic, 2013; V. Zavalishin, *The Art of VA Filter Design*), the cascade, its ordered centres and its ceiling [vocal.md](vocal.md)'s, the noise generator [noise.md](noise.md)'s. **Provenance: written from those papers and from enth's own `vocal`, `formant` and `svf` equations; no code ported, no third-party source read, so no `THIRD_PARTY_NOTICES.md` entry.**

## Why a new kind

`vocal` (lane VOX, kind 18) shapes the three apart only partly:

1. **One width rule for all formants.** Its `bandwidth` mode is relative (one Q) or speech (fixed 70/100/140 Hz), both scaled together by `resonance`; B1, B2 and B3 cannot be set apart, though Klatt's tables vary them per vowel and per consonant ([vocal.md](vocal.md), "Why 70/100/140 Hz": one constant-Hz rule misses them by 0.44 octave on average).
2. **The breath shares the vowel's filter.** `breath` is added to the formants' input: the same centres, widths and levels as the voice. Aspiration through an open glottis has wider formants than voicing (Klatt and Klatt 1990), and an "h" may want less F1 and more top than the vowel it leads into; in `vocal` the vowel changes with it.
3. **No gains for the noise.** `vocal`'s levels weight the voice and the breath together, and only in the parallel structure; in the cascade, the structure that measured closest to speech (VOX's kit), they do nothing.
4. **One consonant band**, its −3 dB edges not pre-warped (RV5 V1: a 4-octave band at 6 kHz is 3.24 octaves wide at 44.1 kHz; kept in `vocal` so no patch changes). KLSYN88 shapes frication with several resonators of their own gains and widths; an "sh", or a voiced fricative's two regions, wants two.
5. **F4 is fixed** at 3.3 kHz in the cascade.

`vocal` cannot take any of this: a new parameter on a shipped kind shifts the dense slots the sound-to-patch bank decodes and rehashes every patch of the kind (lane VOX's rule for new kinds). So a new hidden kind, appended.

## Parameters

Generated from `crates/enth-patch/src/catalogue/tract.rs` by `cargo test -p enth-patch --test catalogue -- --ignored --nocapture print_reserved_markdown`. The shared keys (`f1`, `f2`, `f3`, `shift`, `mix`) have `vocal`'s ranges, scales, defaults and meanings, so a route's depth onto one moves the same hertz on either kind.

### `tract` — Vocal tract (voice_fx, ids `tract1`, `tract2`…; 24 parameters)

| Key | Unit | Range | Scale | Default | Flags | Tier | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `f1` | hz | 100Hz … 1kHz | log | 850Hz | mod, auto | basic | The first formant: how open the vowel is, from 'ee' and 'oo' (about 250 Hz) to 'ah' (about 850 Hz). The breath's first band follows it. |
| `f2` | hz | 400Hz … 4kHz | log | 1.61kHz | mod, auto | basic | The second formant: how far forward the vowel is, from 'oo' (about 600 Hz) through 'ah' (1.6 kHz) to 'ee' (2.4 kHz). |
| `f3` | hz | 1kHz … 4kHz | log | 2.7kHz | mod, auto | intermediate | The third formant: the vowel's edge, about 3 kHz in 'ee' and 'y', 2.2 kHz in 'oo', 1.4 kHz in an 'r'. |
| `f4` | hz | 2kHz … 5kHz | log | 3.3kHz | mod, auto | advanced | The fourth formant: presence above the vowel, about 3.3 kHz; a fifth stays fixed above it. |
| `bw1` | hz | 20Hz … 1kHz | log | 70Hz | mod, auto | intermediate | How wide the first formant is, in Hz: narrow is a ringing, focused vowel, wide a soft, damped one (speech: about 50-100 Hz). |
| `bw2` | hz | 20Hz … 1kHz | log | 100Hz | mod, auto | intermediate | How wide the second formant is, in Hz (speech: about 60-150 Hz). |
| `bw3` | hz | 20Hz … 1kHz | log | 140Hz | mod, auto | intermediate | How wide the third formant is, in Hz (speech: about 100-200 Hz). |
| `bw4` | hz | 20Hz … 1kHz | log | 250Hz | mod, auto | advanced | How wide the fourth formant is, in Hz (speech: about 250 Hz). |
| `shift` | semitones | -24st … +24st | linear | 0st | mod, auto | intermediate | Moves every formant and its width up or down together, keeping the vowel: a smaller, brighter voice or a bigger, darker one. The breath follows; the consonant bands stay where they are. |
| `voice` | percent | 0% … 100% | linear | 100% | mod, auto | basic | How much of the pitched sound passes through the vowel: 0 % leaves only the breath and the consonant (a whisper). |
| `breath` | percent | 0% … 100% | linear | 0% | mod, auto | basic | Breath noise through formants of its own at the vowel's frequencies: the 'h' before a word, or air in the tone; route an envelope or MSEG here. |
| `breath_width` | none | 1 … 8 | log | 2 | mod, auto | intermediate | How much wider the breath's formants are than the vowel's: 1 is the vowel's own widths, higher a more diffuse, airier breath. |
| `breath_level1` | db | -60dB … 12dB | linear | 0dB | mod, auto | intermediate | The breath's level at the first formant: lower it for a breath without the low 'throat'; -60 dB turns it off. |
| `breath_level2` | db | -60dB … 12dB | linear | 0dB | mod, auto | intermediate | The breath's level at the second formant; -60 dB turns it off. |
| `breath_level3` | db | -60dB … 12dB | linear | 0dB | mod, auto | intermediate | The breath's level at the third formant; -60 dB turns it off. |
| `breath_level4` | db | -60dB … 12dB | linear | 0dB | mod, auto | intermediate | The breath's level at the fourth formant: raise it for an airy top; -60 dB turns it off. |
| `consonant` | percent | 0% … 100% | linear | 0% | mod, auto | basic | Hiss beside the vowel through two bands of its own, never through the formants: 'th', 'f', 's', 'sh'; route an envelope or MSEG here. |
| `cons1_freq` | hz | 1kHz … 16kHz | log | 6kHz | mod, auto | intermediate | The centre of the consonant's first band: about 6 kHz and wide for 'th' and 'f', 7 kHz and narrow for 's'. |
| `cons1_width` | octaves | +0.5oct … +6oct | linear | +4oct | mod, auto | intermediate | How wide the first band is between its -3 dB edges: 4 octaves or more is a flat, soft hiss, 1 octave a focused one. |
| `cons1_level` | db | -60dB … 12dB | linear | 0dB | mod, auto | intermediate | The first band's level; -60 dB turns it off. |
| `cons2_freq` | hz | 1kHz … 16kHz | log | 3kHz | mod, auto | intermediate | The centre of the consonant's second band: about 2.5-3 kHz with the first band higher for 'sh'. |
| `cons2_width` | octaves | +0.5oct … +6oct | linear | +1.5oct | mod, auto | intermediate | How wide the second band is between its -3 dB edges. |
| `cons2_level` | db | -60dB … 12dB | linear | -60dB | mod, auto | intermediate | The second band's level: off (-60 dB) by default, so the consonant starts as one band. |
| `mix` | percent | 0% … 100% | linear | 100% | mod, auto | intermediate | How much of the effect is heard: at 0 % the input passes unchanged; lower values keep some of the unfiltered body. |

- **24 parameters** (of 63). Nothing is structural and every one is modulatable; none is an enum.
- **The three amounts are linear**: `breath` 60 % puts a full-scale white noise at 60 % into the breath bank, as `vocal`'s; `voice` 100 % is the voice through the cascade unchanged in level. Levels are dB, and −60 dB is exactly off (reverb's precedent, rule 3).
- **The defaults** are a cascade 'a' (850/1610/2700/3300 Hz with Klatt's median widths 70/100/140/250 Hz) with no breath and no consonant: the vowel of `vocal`'s cascade in speech mode at resonance 50 %. The consonant's first band is `vocal`'s defaults (6 kHz, 4 octaves, a "th"); the second is an "sh" region (3 kHz, 1.5 octaves) at −60 dB, off.

## The three paths

```text
n       = white noise in [−1, 1), one xorshift32 stream per note (noise.md's generator, the voice's seed)
c_i     = f_i · 2^(shift/12), i = 1…4, each ≥ 1.122 × the one below; c_5 = 3750 Hz · 2^(shift/12) above them
B_i     = bw_i · 2^(shift/12)  (B_5 = 200 Hz · 2^(shift/12))
vowel   = voice · lp(c_5, B_5) ← lp(c_4, B_4) ← … ← lp(c_1, B_1) ← G·x          Klatt's cascade, a width each
breath  = breath · Σ_{i=1..4} s_i · g_i · bp(c_i, B_i · breath_width)[n]      its own bank, s = +, −, +, −
cons    = consonant · ( h_1 · bp(band_1)[n] + h_2 · bp(band_2)[n] )           two free bands beside both
out     = (1 − mix)·x + mix·(vowel + breath + cons)
g_i, h_j = 10^(level/20), exactly 0 at or below −60 dB
```

- **Sections.** Every filter is the TPT state-variable section ([svf.md](svf.md)). `lp` reads it at its low-pass output, Klatt's resonator (two poles, unity at DC, `1/k` at the centre); `bp` reads its unity-peak band output `k·v1`. A width in Hz becomes the damping pre-warped for the bilinear transform, `k = 2π·B / (fs·sin(2π·c/fs))` (`vocal`'s speech formula, `tract::width_k`), clamped to 1/400 … 8.
- **The vowel** is `vocal`'s cascade with what it fixed made free: `f4` moves, and `bw1`–`bw4` set each formant's width. F5 stays at Table I's 3750 Hz, 200 Hz wide (times the shift), as in `vocal`. The centres keep their order: each is pushed to at least 2 semitones above the one below (`vocal::CASCADE_SPACING`), F5 included; at the defaults and at Klatt's vowels nothing moves. In series the formants' relative levels follow from their frequencies and widths, as in a throat, so the vowel has no level controls; what the voice's balance needs is in the widths.
  - **Gain.** The input gain `G` is 0.5 (−6 dB, `vocal`'s cascade at resonance 50 %, the widths this kind starts from), lowered when the cascade's own peak estimate (`vocal::cascade_peak_estimate`: the product of each section's static gain at every centre) passes +24 dB (`vocal::CASCADE_CEILING`), so narrow formants pressed together cannot multiply without bound. A test checks the estimate meets the ceiling exactly on two such settings and the scanned peak stays within 1.5 × of it.
- **The breath** is the noise through a parallel bank of four unity-peak band-passes at the vowel's own ordered, shifted centres (an "h" has the formants of the vowel it leads into; Klatt 1980, Table III), but **its widths are `breath_width` × the vowel's** (2 by default: an open glottis damps the formants of breath) and **each formant has its own gain** (`breath_level1`–`4`). The signs alternate (+, −, +, −), as `formant`'s and Klatt's parallel branch, so the sum does not dig a notch between two neighbours. It never passes the cascade: the breath's balance is its own, whatever the vowel's widths.
- **The consonant** is the noise through two band-passes beside the tract (KLSYN88's frication resonators, two of them free here), each with its centre (`cons*_freq`, the geometric mean of the edges), its width in octaves between its −3 dB edges (`cons*_width`) and its level (`cons*_level`). **Both edges are pre-warped**: with `t = tan(π·f/fs)` at `f_lo = f·2^(−w/2)` and `f_hi = f·2^(w/2)`, the section's `g = √(t_lo·t_hi)` and `k = (t_hi − t_lo)/g`, so the band is exactly `w` octaves wide at every sample rate (`tract::band_edges`; `vocal`'s band warps only its centre). The upper edge stops at 0.45·fs (`svf::MAX_CUTOFF_FRACTION`) and the lower at 20 Hz, at least 0.1 octave below the upper: a 6-octave band at 16 kHz is clamped to fit.
- **Amounts at the outputs.** `voice`, `breath` and `consonant` scale their paths' outputs, so a path at 0 is exactly silent (`voice` 0 is a whisper). A noise branch whose amount is 0 at both ends of a segment does not run, and its state is zeroed: it starts cold when its amount rises again, under the amount's 10 ms ramp from 0. The cascade always runs: its input is the voice, and a voice at 0 % that comes back must not start from a stale ring.
- **One noise stream** per note feeds the breath and the consonant (Klatt's one generator; `vocal`'s), drawn every sample whatever the amounts, so the stream depends only on the voice's seed and the samples since the note began: a level never moves it. The voice and the noise add linearly, so a render's noise is its render minus the render without noise, sample for sample.
- **Zipper-free, as `vocal`.** Every coefficient, weight and amount ramps linearly across the 32-frame segment from the previous segment's end; a moving cascade ramps each section's warped frequency `g` and damping `k` and rebuilds its coefficients per sample (one division per section), because a straight line between two low-pass coefficient sets can pass through a damping below both ends', which five sections in series multiply. A voice's tuning (the `tan`, `sin` and `exp2` of every section) is computed once per segment, and only when one of its 20 shape parameters changed.

## Stability, determinism

- **Stability.** Every section is an SVF with `k > 0`; `vocal`'s interpolation-path proof covers the same range of `k` (1/400 … 8) and centres (20 Hz … 0.45·fs). The white-box tests jump every control every segment for 20 s with ±0.5 noise in (finite; output peak 7.3, integrator peak 0.46), then let it ring out 30 s to exact zero with no subnormal.
- **Fast sweeps** are the cascade's limit, as in `vocal` ([vocal.md](vocal.md#stability-aliasing-determinism)): a five-pole cascade swept several octaves at audio rates rings far above its static gain. Speech-rate moves (`f2` over its whole range at 5 Hz, `f1` at 3 Hz, a little breath) are checked to stay within 3 × the tract at rest: 4.57 against 3.12 at rest (`vocal`'s cascade: 4.7 against 3.0). LFOs at 23–50 Hz at full depth on all 24 controls, narrow widths at the base, every noise path on, for 10 s of overlapping notes: finite, peak 164.8 (`vocal`'s cascade under the same treatment: 350). There is no limiter.
- **Closed forms.** `tract_response`, `breath_response` and `consonant_response` give each path's magnitude response from its coefficients; the tests compare them with the paths' FFTs down to −90 dB (worst: vowel 0.056 dB from 50 Hz to 10 kHz, breath 0.0007 dB and consonant below 0.0001 dB to 20 kHz; the bound is 0.1 dB), and the consonant band's −3 dB edges with `band_edges` at 44.1, 48, 96 and 192 kHz (the response there is $1/\sqrt{2}$ within $4.1\cdot10^{-7}$). Through the engine, a render with breath and consonant equals the render without them plus the render of the noise alone to $6.9\cdot10^{-8}$ of its RMS.
- **Determinism.** Transcendentals only in `Tuning::new`, through `enth_dsp::util::math`; the per-sample code is `+ − ×` (and `÷` in a moving cascade), no `mul_add`; states flushed once per block. Tests (`tests/tract.rs`): the same bits under every FTZ/DAZ mode over 20 s; zero subnormals in the output and every engine state over a 40 s render through two noisy tracts in series with a 3 s and a 20 s release, every voice below −100 dB at the end; no allocation in `process`; two instances keep separate state; `mix` 0 passes the input bit for bit with every path at full. **Latency 0.**

## Cost

Measured with callgrind (the bench case `tract` in `crates/enth-engine/benches/cost.rs`: the base patch's 16 held voices plus the kind at its defaults, 1 s at 48 kHz): **152,049,761 instructions, 2,380 per frame, 148.8 per voice-sample** over the base (37,802,149 in the same run; `vocal` at its defaults 98,150,823 there, 78.6 per voice-sample, [cost.md](cost.md)). The limit is that + 10 % (167,255,000). The defaults run the five-section cascade and draw the noise every sample (kept so no setting shifts the stream), where `vocal`'s defaults run `formant`'s three-section bank; the breath and the consonant, at 0 by default, are not in that number. Running the cascade one section at a time over the block (the same bits) measured 9 % more instructions (165,684,905), so the per-sample loop stays. By construction the breath adds four band sections, the consonant two, and a moving tract five divisions and coefficient rebuilds per sample plus a tuning per segment; none of these is measured. There is no SIMD stereo path; a stereo plan runs it twice.

## Goldens

| Case | What it pins |
| --- | --- |
| `tract-defaults` | the kind at its defaults after two overlapping saws: the static cascade, its gain and ordered centres, the per-voice tuning cache, and idle noise branches that neither run nor move the output |
| `tract-you` | the kit's `you-breath`, shortened (lane VOX's `vocal-cascade` performance): the noise stream and its per-note seeding, the breath bank's own widths and levels following moving centres, the moving cascade's (`g`, `k`) ramps with `bw2` moving too, the amounts' ramps and an idle branch's cold start |
| `tract-bands` | at 44.1 kHz, both consonant bands on with an LFO on the first one's centre, the voice at half, shifted +5 st with F4 at 4 kHz and a narrow F1: the pre-warped edges at another rate, the second band's level, the shift on the tract but not the bands |

All three are compared through the plugin by `cli-equal --every-case` (no exclusion: no engine-address automation, the default seed). `tract-you` and `tract-bands` hold noise, so the stereo-path test counts them as seeded voice effects. Adding them moved no other case's hash (238 cases `ok` under `--update` on x86_64-linux).

## The comparison kit

`content/tract/` holds the after-patches for four moments on VOX's held note (C3, velocity 100, held 1.5 s; the same voicing, vibrato and MSEGs as `content/vox/`); the "before" of the first two are VOX's own cascade patches. Its README has the one `enth audition` call that joins them level-matched, and a `--band 3k-` zoom for the consonants. **Nobody has listened yet, and nothing in the kit has been measured.**

## Behaviour other lanes must know

- **Hidden, not reserved**: the kind is built and tested; only the listings skip it. The answer code has no row for it (the encoder refuses a patch holding one, as for any kind without a row); the challenge generator never draws it; the S2b scorer has no family link for it yet (it would share `f1`, `f2`, `f3`, `shift` and `mix` with `vocal`; the listing lane's call); the random mask treats its parameters as observable.
- **No layout slot.** Layout 1, layout 2, `catalogue-v2.txt`, the S2a bank and the model do not know it.
- **The noise is unpitched**: `enth judge` treats the kind as a shaper whose breath and consonant are unpitched and whose `shift` moves the formants, not the pitch.
- **No limiter.** A breath or consonant level at +12 dB is 4 × the noise at its peak; the cascade's static peak is capped at +24 dB over `G`.
- **A voice start cuts the ring and restarts the noise stream** from the note's seed.
- **In a stereo plan** (a unison `wt` or a `grain` in the patch) the right channel's instance has the right channel's seed, so its breath and consonant are another noise stream, as `vocal`'s ([vocal.md](vocal.md#behaviour-other-lanes-must-know)).
- **The editor** shows its card as it shows every kind's (knobs from the catalogue, no picture); the only additions are short labels in `present.rs`'s tables and its line in the Experimental modules menu.

## What it leaves out

- **The parallel vowel.** `vocal` already has the parallel bank with a level per formant; the cascade is the structure that measured closest to speech, and the new freedoms (widths, F4) are the cascade's.
- **A gain per voiced formant** in the cascade: in series the levels follow from the frequencies and widths (Klatt's point). A formant's prominence is set by its width here.
- **A sixth formant or a high shelf** in the cascade: as in `vocal`, nothing above F5 (3.75 kHz), so the voiced sound is dark above 4 kHz at 48 kHz. The breath bank and the consonant bands are unaffected.
- **Klatt's bypass path (AB)** as its own control: a very wide consonant band (6 octaves) is flat from about 750 Hz at 6 kHz.
- **Noise modulated by the voicing** (Klatt's 50 % amplitude modulation at the voicing period): with a saw there is no glottal cycle to follow; `glottis.breath` is that noise at the source.
- **A slew limit on the cascade's centres** for audio-rate sweeps (as `vocal`).

## Listing it

The coordinator's decision. Listing (clearing `hidden`) needs: a lesson (`lesson-coverage` requires one per listed kind), an answer-code row (append to `RESULT_PARAMS_V1`), a family link and mask rules if wanted, the guide's ops page naming it, an agent eval if it is user-facing (AGENTS.md), the bench's limit re-based to a measurement, and a listener's verdict on the kit.

## Files

| What | Where |
| --- | --- |
| Parameter table | `crates/enth-patch/src/catalogue/tract.rs` |
| DSP core | `crates/enth-dsp/src/tract.rs`, white-box tests `crates/enth-dsp/src/tract/tests.rs` |
| Engine module | `crates/enth-engine/src/modules/tract.rs` |
| Engine acceptance tests | `crates/enth-engine/tests/tract.rs` |
| CLI test | `crates/enth-cli/tests/tract.rs` |
| Cost case | `crates/enth-engine/benches/cost.rs`, `tract` |
| Golden cases | `tests/golden/cases/tract-*.toml` (three) |
| Comparison kit | `content/tract/` |

## References

- K. N. Klatt, "Software for a cascade/parallel formant synthesizer", *Journal of the Acoustical Society of America* 67(3), 971–995, 1980.
- D. H. Klatt and L. C. Klatt, "Analysis, synthesis, and perception of voice quality variations among female and male talkers", *Journal of the Acoustical Society of America* 87(2), 820–857, 1990.
- A. Simper, *Linear Trapezoidal Integrated State Variable Filter*, Cytomic, 2013; V. Zavalishin, *The Art of VA Filter Design*, rev. 2.1. The sections.
