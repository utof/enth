# Vocal filter (`vocal`; `enth-dsp::vocal`, `enth-engine::modules::vocal`)

- **Status: built, hidden, waiting for a listener (lane VOX, 2026-12-14).** Kind `vocal`, discriminant 18 (appended after S2a's eleven), section `voice_fx`, id prefix `vocal` (vocal1, vocal2…), rate voice. `ModuleSpec::hidden`: a patch, the engine and every CLI op take it by key (`enth params vocal`, `{"add": "vocal"}`, `set`, `route`, `get`), but the Add menu, `enth modules`, the generator, `lesson-coverage` and suggestions do not list it. [Listing it](#listing-it) says what that needs.
- Code: `crates/enth-dsp/src/vocal.rs` (the filter, the cascade's and the consonant band's closed forms, 16 white-box tests), `crates/enth-engine/src/modules/vocal.rs` (the per-voice module). Catalogue entry: `crates/enth-patch/src/catalogue/vocal.rs`. Engine-level acceptance tests: `crates/enth-engine/tests/vox.rs`. Goldens: `tests/golden/cases/vocal-*.toml`. The comparison kit: `content/vox/`.
- What it is: [`formant`](formant.md)'s bank of three band-passes with what Klatt's synthesiser controls separately and `formant` fixes: the **third formant's frequency** (`f3`), a **level per formant** (`level1`–`level3`), **bandwidths in Hz** (`bandwidth` speech), **Klatt's cascade** of all-pole resonators as a second structure (`structure` cascade: the low harmonics stay full and the formants' levels follow from their frequencies, as in speech), and a **noise source of its own** that reaches the output two ways: **`breath`**, through the formants (aspiration: the "h" before a vowel, a breathy tone), and **`consonant`**, through its own band beside them (frication: "th", "f", "s", "sh"), so a consonant can brighten while the vowel does not.
- Sources: K. N. Klatt, "Software for a cascade/parallel formant synthesizer", *JASA* 67(3), 1980: Fig. 6 (one noise generator feeding aspiration into the vocal tract and frication into the parallel branch and its bypass, never through F1), Table I (F3 1300–3500 Hz; bandwidths 40–500 Hz; amplitudes in dB), Tables II and III (formant and bandwidth values of vowels and consonants; [θ] is the bypass path with no resonant peak, Sec. II.F), and the 5 ms linear interpolation of the source amplitudes. The TPT state-variable section is [svf.md](svf.md)'s (A. Simper, Cytomic, 2013; V. Zavalishin, *The Art of VA Filter Design*), the bank and its signs [formant.md](formant.md)'s, the noise generator [noise.md](noise.md)'s. **Provenance: written from those equations; no code ported, no third-party source consulted, so no `THIRD_PARTY_NOTICES.md` entry.**

## Why a new kind

Lane VOX's Stage 0 (2026-12-14) found that the three requests cannot be parameters on `formant` or `noise` without breaking the shipped sound-to-patch bank:

- **The S2a bank (`ENTHBANK` format 2) stores template 1's parameters flattened in spec order** (`crates/enth-solver/src/nearest/v2.rs`, `Template::new`) and pins the SHA-256 of template 1's dense `patch.to_json()`. Template 1 holds `formant1` and `noise1`, so one appended key on either kind shifts every later value slot and changes the hash: the shipped bank would be refused (`bank_template`) or, worse, read misaligned. `noise` is in template 0 too, so generator v1 and bank v1 are at stake as well.
- What does **not** block a parameter (checked, for the record): patch files are sparse-in, dense-out (a missing key takes its default); layout 1 and layout 2 (`fd05885e…`) and `catalogue-v2.txt` pin only the addresses they read; the answer code's table is append-only; the 64 host slots are assigned by the user.
- A **new kind** leaves every pinned table, hash and file untouched, and catalogue rule 2 prefers it anyway. Hidden, it also stays out of the generator and every model's vocabulary until someone decides otherwise.

The bank's arithmetic is `formant`'s, so **a `vocal` set as a `formant` renders the `formant`'s bits** (same `f1`, `f2`, `shift`, `resonance`, `mix`; `f3` 2.7 kHz, `structure` parallel, `bandwidth` relative, levels 0 dB, no breath, no consonant): `tests/vox.rs::a_vocal_set_as_a_formant_renders_formants_bits` checks it over five settings and a sweep, and the golden `vocal-as-formant` has `formant-a`'s hash. A patch can swap one kind for the other and lose nothing.

## Parameters

Generated from `crates/enth-patch/src/catalogue/vocal.rs` (`cargo test -p enth-patch --test catalogue -- --ignored --nocapture print_reserved_markdown`). The shared keys (`f1`, `f2`, `shift`, `resonance`, `mix`) have `formant`'s ranges, defaults and meanings.

| Key | Unit | Range | Scale | Default | Flags | Tier | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `f1` | hz | 100Hz … 1kHz | log | 850Hz | mod, auto | basic | The first formant: how open the vowel is, from 'ee' and 'oo' (about 250 Hz) to 'ah' (about 850 Hz). |
| `f2` | hz | 400Hz … 4kHz | log | 1.61kHz | mod, auto | basic | The second formant: how far forward the vowel is, from 'oo' (about 600 Hz) through 'ah' (1.6 kHz) to 'ee' (2.4 kHz); sweep it for 'yoi' and 'wow'. |
| `f3` | hz | 1kHz … 4kHz | log | 2.7kHz | mod, auto | intermediate | The third formant: the vowel's edge, about 3 kHz in 'ee' and 'y', 2.2 kHz in 'oo', 1.4 kHz in an 'r'; the formant filter fixes it at 2.7 kHz. |
| `shift` | semitones | -24st … +24st | linear | 0st | mod, auto | intermediate | Moves every formant up or down together, keeping the vowel: a smaller, brighter voice or a bigger, darker one. |
| `resonance` | percent | 0% … 100% | linear | 50% | mod, auto | intermediate | How narrow and strong the formant peaks are: low is a soft, breathy vowel, high a sharp, whistling one. |
| `structure` | none | `parallel`, `cascade` | enum | parallel | auto | intermediate | How the formants are joined: parallel (as the formant filter, each peak with its own level) or cascade (in a row, as in a throat: fuller low harmonics and speech's balance of peaks). |
| `bandwidth` | none | `relative`, `speech` | enum | relative | auto | intermediate | How the peaks' widths follow their frequencies: relative (as the formant filter) or speech (fixed widths in Hz, as measured in speech). |
| `level1` | db | -60dB … 12dB | linear | 0dB | mod, auto | intermediate | The first formant's level against the others: lower it for a thinner, more distant vowel; -60 dB turns it off (parallel only). |
| `level2` | db | -60dB … 12dB | linear | 0dB | mod, auto | intermediate | The second formant's level: it carries most of which vowel you hear; -60 dB turns it off (parallel only). |
| `level3` | db | -60dB … 12dB | linear | 0dB | mod, auto | intermediate | The third formant's level: presence and edge; lower it to soften the vowel without touching the consonant; -60 dB turns it off (parallel only). |
| `breath` | percent | 0% … 100% | linear | 0% | mod, auto | basic | Breath noise through the vowel's formants, as air through the throat: the 'h' before a word or a breathy tone; route an envelope or MSEG here. |
| `consonant` | percent | 0% … 100% | linear | 0% | mod, auto | basic | Hiss beside the vowel through its own band, not the formants: 'th', 'f', 's' or 'sh'; it brightens the consonant without brightening the vowel. |
| `consonant_freq` | hz | 1kHz … 16kHz | log | 6kHz | mod, auto | intermediate | The centre of the consonant's band: about 6 kHz and wide for 'th' and 'f', 7 kHz and narrower for 's', 3 kHz for 'sh'. |
| `consonant_width` | octaves | +0.5oct … +6oct | linear | +4oct | mod, auto | intermediate | How wide the consonant's band is: 4 octaves or more is a flat, soft hiss ('th', 'f'), 1 octave a focused one ('s', 'sh'). |
| `mix` | percent | 0% … 100% | linear | 100% | mod, auto | intermediate | How much of the effect is heard: at 0 % the input passes unchanged; lower values keep some of the unfiltered body. |

- **Fifteen parameters** (of 63). `structure` and `bandwidth` are enums (persisted, rule 7), automatable but not modulatable, as every enum. The levels' "−60 dB is off" follows reverb's precedent (rule 3); they are the parallel bank's weights, so the cascade ignores them (the mask marks them dead there).
- **The breath and consonant amounts are linear fractions of a full-scale white noise**, like `noise.level`: `breath` 60 % puts the same noise into the bank as a `noise` generator at level 60 % summed before a `formant`. Both are 0 by default and are meant to be driven by an envelope or an MSEG.

## The filter

```text
n      = white noise in [−1, 1), one xorshift32 stream per note (noise.md's generator and seeding)
in     = x + breath · n                                          aspiration: through the formants (Klatt's AH)
tract  = M(Q) · ( g1·bp1(f1') − g2·bp2(f2') + ½·g3·bp3(f3') )     parallel: formant's bank, f_i' = f_i · 2^(shift/12)
       | lp(c5) · lp(c4) · lp(c3) · lp(c2) · lp(c1) · G · in       cascade: Klatt's all-pole tract, c = ordered centres
cons   = consonant · bp_c(n)                                     frication beside the tract, never through F1 (AF, AB)
out    = (1 − mix)·x + mix·(tract + cons)
g_i    = 10^(level_i / 20), exactly 0 at or below −60 dB
```

- **The bank** is `formant`'s three TPT band-passes with its signs and make-up `M(Q) = 1.5·√Q`, run by `formant`'s own `process_block` when there is no noise (so its bits are `formant`'s) and by the same loop with a separate dry input when there is.
- **`bandwidth` relative**: one Q for all three sections from `resonance` (`Q = 2·25^(resonance/100)`), as `formant`: every peak is `f/Q` wide, so `shift` moves the response along the log-frequency axis and keeps the vowel's shape.
- **`bandwidth` speech**: each section is a fixed number of hertz wide, `B_i = (70, 100, 140 Hz) · (10/Q) · 2^(shift/12)`: at resonance 50 % (Q 10) the medians of Klatt's Table II, and `resonance` widens or narrows all three by the factor it gives `formant`'s Q, so the knob means the same in both modes. `shift` scales the widths with the centres, so a shift keeps the vowel's shape in this mode too. The damping is pre-warped for the bilinear transform, `k_i = 2π·B_i / (fs·sin(2π·f_i'/fs))` (without it a 3 kHz section came out 2.5 % narrow); measured −3 dB widths are within 0.28 % of `B_i` over three vowels, three resonances and two shifts (`speech_bandwidths_are_constant_in_hz`). The make-up is the same `M(Q)`, so the peaks are as high in either mode and only their widths differ. Clamped to `k` 1/400 … 8 (never reached inside the catalogue's ranges).
- **Why 70/100/140 Hz**: fitting Klatt's 96 tabulated bandwidths (Tables II and III, vowels and sonorants), a constant-Q rule misses by 0.67 octave on average (×1.59; the best Q is 11), constant Hz at the table's medians by 0.44 octave (×1.35), and a Q per formant by 0.42. Constant Hz is nearly as good as the best per-band rule and keeps one knob. At "i" (F1 240 Hz) relative mode gives F1 24 Hz wide where speech has about 60; speech mode gives 70.
- **The cascade** (`structure` cascade) is Klatt's vocal tract for laryngeal sources: five TPT sections in series, each read at its **low-pass** output, which is Klatt's resonator (two poles, unity gain at DC, `1/k` at the centre): `f1`, `f2`, `f3` and a fixed F4 and F5 at Table I's 3300 and 3750 Hz, all times the shift. Their widths follow `bandwidth` (F4/F5 250 and 200 Hz in speech mode, Table I's B4/B5). In series the formants' relative levels come out of their frequencies and widths (Klatt's rules: a lower F1 lowers every formant above it, a wider formant has a lower peak), so the levels do nothing here; voicing and breath both pass through it, as Klatt's AV and AH do.
  - **Ordered centres.** In a tract the formants never cross and never come closer than about 200 Hz (Klatt, rule 5), and in series two coinciding peaks multiply. So each centre is pushed to at least 2 semitones above the one below (`CASCADE_SPACING`), F4/F5 included; at the defaults and every Klatt vowel nothing moves.
  - **Gain.** `G = ½·√(10/Q)` at the cascade's input: −6 dB at resonance 50 %, which puts a saw through it at about the bank's loudness (unity gain measured +4 to +12 dB above the dry saw at C3 over four vowels, the bank −5 to +7), and a peak then rises with resonance as the bank's does (`√Q`). A ceiling (`CASCADE_CEILING`, +24 dB, the cascade's exact gain at its five centres, computed from the coefficients alone) lowers `G` for clustered narrow formants; natural vowels stay below it (+5 to +20 dB), and over 300 random shapes across every knob's range the static peak gain is at most +24.6 dB, under the bank's worst (+32.5 dB with a level at +12 dB). Since the centres ascend, no partial cascade peaks above the whole, so putting `G` at the input keeps the states as bounded as the output.
  - **Moving.** A moving cascade ramps each section's warped frequency and damping (`g`, `k`) per sample and rebuilds its three coefficients (one division per section per sample, only while it moves): a straight line between two coefficient sets can pass through a damping far below both ends', which the bank's band output (weighted by `k`) hides and a low-pass output in series would multiply. A change of `structure` restarts the sections from silence (the two structures' states mean different things; without the restart a switch rang up to 150× in a stress test).
  - **What it changes, in closed form** (a saw at C3 through each, against Klatt's own cascade with his Table II/III bandwidths and F4/F5 as the reference; `H1−A1` is the fundamental against the strongest harmonic near F1, "distance" the RMS of the level-matched dB difference over the first 40 harmonics; `vocal` at resonance 50 %, speech widths; `py/topology.py` in lane VOX's scratch folder):

    | Vowel (Klatt) | Reference H1−A1 | `formant` H1−A1, distance | `vocal` parallel H1−A1, distance | `vocal` cascade H1−A1, distance |
    | --- | --- | --- | --- | --- |
    | [a] 700/1220/2600 | −3.0 dB | −19.9 dB, 19.9 dB | −19.3 dB, 18.1 dB | −5.7 dB, 0.6 dB |
    | [i] 310/2020/2960 | −2.6 dB | −9.2 dB, 14.5 dB | −7.7 dB, 14.6 dB | −1.8 dB, 1.7 dB |
    | [u] 350/1250/2200 | 0.0 dB | −12.1 dB, 20.6 dB | −9.0 dB, 18.0 dB | +0.2 dB, 0.1 dB |
    | [y] 260/2070/3020 | −7.9 dB | −17.9 dB, 16.5 dB | −9.0 dB, 14.3 dB | −3.1 dB, 2.5 dB |

    The band-pass bank's zero at DC costs the fundamental 7–17 dB against the F1 peak, and its F2/F3 sit 10–20 dB too high on close vowels ([i] A1−A2 8 dB against the reference's 29). Reading F1 at its low-pass output in the parallel bank fixed H1 but not the upper balance (distance 15–21 dB, no better than the bank). Only the cascade closes the gap, which is why it is a structure and not a tweak of the bank; its relative-width variant is 1.2–1.5 dB from the reference.
- **The third formant** keeps `formant`'s half weight (−6 dB) and sign; `f3` (1–4 kHz) moves it, `shift` moves it with the rest. Klatt's Table I range is 1.3–3.5 kHz; [y] has F3 3020 Hz, [u] 2200 Hz, [r] 1380 Hz.
- **The levels** scale a section's weight: `level2` carries most of the vowel's identity, `level3` its edge and presence. With `level1` and `level3` at −60 dB the bank is one band-pass.
- **The consonant band** is one more TPT band-pass at `consonant_freq` with unity peak gain, its damping the analogue prototype's for `consonant_width` octaves between the −3 dB points (`k = 2^(w/2) − 2^(−w/2)`: 4 octaves is `k` 3.75). Its spectrum matches the closed form (`consonant_response`) within 0.24 dB from 500 Hz to 16 kHz for 'th' (6 kHz, 4 oct), 's' (7 kHz, 1 oct) and 'sh' (3 kHz, 1.5 oct) (`the_consonant_band_is_its_closed_form`). **It is narrower than `consonant_width` asks, and how much depends on the sample rate:** only the centre is pre-warped, so the bilinear transform pulls both edges in, the upper one far more (towards Nyquist). The width in octaves is right within 2 % only well below Nyquist (a 1 kHz centre: `the_consonant_width_is_its_octaves`). At the default it is 19 % narrower at 44.1 kHz and 2 % at 192 kHz, and a narrow band at the top of `consonant_freq` keeps a third of its width at 44.1 kHz (found by the December 15 review, RV5 V1). The band is kept as built, so every patch keeps its sound (the coordinator's default, 2026-12-19); `the_consonant_width_per_sample_rate_is_pinned` measures these widths on the band's impulse response and pins them, so a change is deliberate:

    | `consonant_freq`, `consonant_width` asked | 44.1 kHz | 48 kHz | 96 kHz | 192 kHz |
    | --- | --- | --- | --- | --- |
    | 6 kHz, 4 oct (the default; 'th', 'f') | 3.24 oct (1,592–15,004 Hz) | 3.32 oct (1,577–15,703 Hz) | 3.76 oct (1,518–20,537 Hz) | 3.93 oct (1,505–22,936 Hz) |
    | 7 kHz, 1 oct ('s') | 0.836 oct (5,160–9,212 Hz) | 0.860 oct (5,126–9,305 Hz) | 0.963 oct (4,993–9,733 Hz) | 0.991 oct (4,961–9,857 Hz) |
    | 3 kHz, 1.5 oct ('sh') | 1.447 oct | 1.455 oct | 1.489 oct | 1.497 oct |
    | 1 kHz, 6 oct | 5.86 oct (125–7,282 Hz) | 5.88 oct | 5.97 oct | 5.99 oct |
    | 1 kHz, 0.5 oct | 0.498 oct | 0.499 oct | 0.500 oct | 0.500 oct |
    | 16 kHz, 0.5 oct (the top centre, narrowest) | 0.167 oct (15,026–16,871 Hz) | 0.207 oct | 0.413 oct | 0.477 oct |
    | 16 kHz, 6 oct (the top centre, widest) | 2.51 oct (3,726–21,244 Hz) | 2.81 oct | 4.24 oct | 5.08 oct (2,046–69,323 Hz) |

    So the same patch has a narrower consonant at 44.1 kHz than at 96 kHz, most of all for a high, narrow 's'. The fix the review proposed (pre-warp both edges, which moves the centre to their geometric mean on the warped axis) would change the `vocal-th`, `vocal-levels` and `vocal-you` goldens and every patch with a consonant; it waits for a listener's call. It never passes through the formants (`the_consonant_bypasses_the_formants`: the same bits whatever the vowel). Klatt's [θ] has no resonant peak (the bypass path); the default 4-octave band at 6 kHz is that soft, flat hiss above about 1.5 kHz. It runs only while `consonant` is above 0 and starts cold every time it rises from 0.
- **The noise** is drawn every sample whatever the amounts, so the stream depends only on the seed and the samples since the note began: moving `breath` or `consonant` never shifts it (`the_noise_stream_never_depends_on_the_levels`), and an envelope at 60 % gives exactly twice the noise of one at 30 %. The seed is the voice seed every voice processor gets (the render seed, the module id, the note index), so two notes and two `vocal`s have different streams and a render is reproducible (`the_noise_is_seeded_per_note_and_never_by_a_parameter`). A stereo plan runs the right channel's twin from the right channel's own seed (engine.md, "Stereo voice path"): the breath and the consonant are another noise stream than the left's, not the same noise on both channels.
- **Zipper-free**, as `formant`: every coefficient and weight ramps linearly across the 32-frame segment from the previous one's end, and `mix`, `breath` and `consonant` ramp the same way (Klatt interpolates AF and AH over each 5 ms update for the same reason).
- **Linear in the noise.** The voice and the noise add: the render with breath and consonant equals the render without them plus the render of the noise alone, to $10^{-6}$ of the RMS (`the_voice_and_the_noise_add_linearly`). The kit measures its noise-to-harmonic ratio on this basis.

## Stability, aliasing, determinism

- **Fast sweeps (the cascade's limit).** A five-pole cascade swept several octaves faster than about 10 Hz rings far above its static gain: one LFO on `f2` at full depth (400 Hz–4 kHz) peaks at 2.4–2.8 at 1–5 Hz, like the cascade at rest (1.4–3.1), but 4–11 at 10 Hz and 10–31 at 37 Hz; with every control at 23–50 Hz, 350. The parallel bank stays near 2 under the same LFO, and coefficient ramps instead of (`g`, `k`) ramps change nothing (10–28), so it is the cascade's own time variation, not the ramp. Speech moves formants at a few octaves per second (a [j]→[u] glide about 4); this LFO moves them at hundreds. Moderate depths are fine (±⅓ octave at 37 Hz: 2.4–5.7), and a test checks speech-rate moves (`f2` over its whole range at 5 Hz and `f1` at 3 Hz) stay within 3× the cascade at rest (4.7 against 3.0). Use the parallel structure for audio-rate formant sweeps; a slew limit on the cascade's centres is the fix if one is wanted (not built).
- **Stability.** Every section is an SVF with `k > 0`; the largest eigenvalue along every straight interpolation path between two coefficient sets over the speech mode's and the consonant's damping (`k` 1/400 … 8, centres 20 Hz … 0.45·fs) is 0.999997 (`the_coefficients_stay_stable_along_every_interpolation_path`). 20 s of every control jumping every segment, both structures included, with ±0.5 noise in: finite, output peak 11.0, then a 30 s ring-out to exact zero with no subnormal. The cascade matches its closed form (`cascade_response`) within 0.07 dB from 50 Hz to 10 kHz down to −90 dB (`the_cascade_is_its_closed_form`), passes 20 Hz at its output gain within 0.1 dB where the bank is 37 dB lower, and ignores the levels bit for bit. Through the engine, LFOs at 23–50 Hz on all thirteen continuous controls at full depth for 10 s of overlapping notes (resonance 90 %, speech mode, levels reaching +12 dB): finite, peak 21.3 (a resonant peak is `M`·`g` above its input, up to 10.6 × 4 here; there is no limiter, as in `formant`).
- **Aliasing**: the bank adds none, as `formant`'s: a sine on the first formant's peak in speech mode, keys 33–93, worst −92.7 dB with the shared harness (`a_vocal_adds_no_aliasing`; bound −91 dB, `formant`'s).

| Note | 55 Hz | 110 Hz | 220 Hz | 440 Hz | 880 Hz | 1760 Hz |
| --- | --- | --- | --- | --- | --- | --- |
| Alias level | −93.2 dB | −103.3 dB | −97.7 dB | −93.4 dB | −95.5 dB | −92.7 dB |

- **Determinism.** Transcendentals (`exp2`, `tan`, `sin`) only when a voice's tuning changes, through `enth_dsp::util::math`; the per-sample code is `+ − ×` (and `÷` in a moving cascade), no `mul_add`; states flushed once per block. Tests (`tests/vox.rs`): the same bits under every FTZ/DAZ mode over 20 s; zero subnormals in the output and every engine state over a 40 s render of four notes through two noisy `vocal`s in series (resonance 100 % at 25 Hz, and a cascade 'ee' in speech mode at resonance 100 % with breath and a half-octave consonant), with a 3 s and a 20 s release, every voice below −100 dB at the end; no allocation in `process`; two instances keep separate state; `mix` 0 passes the input bit for bit with breath and consonant at full. **Latency 0.**

## Goldens

| Case | What it pins |
| --- | --- |
| `vocal-as-formant` | `formant-a` with a `vocal` at its defaults: its hash is `formant-a`'s |
| `vocal-you` | the kit's "you" (shortened): the noise stream and its seeding, breath and consonant ramps, speech mode, routes onto `f3` and `level3` |
| `vocal-th` | the kit's "th" (shortened): the consonant beside the vowel, its cold start, the overlap with the voicing |
| `vocal-levels` | an 'ee' shifted +5 st in speech mode with levels −6/+3/off and a sustained 1-octave 's' at 7 kHz: pre-warped damping under a shift, level gains, the off level, a narrow consonant band |
| `vocal-cascade` | `vocal-you` in the cascade: the cascade loop and its (`g`, `k`) ramps under a glide, the ordered centres, the gain, and the levels ignored (`level3` is still routed) |

## The comparison kit

`content/vox/` holds the before/after patches for two moments on one held note (C3, velocity 100, held 1.5 s): breath into "you" ([y] → [u], Klatt's Tables II–III) and a soft "th" into "ah". Each "before" is the best today's modules do (a saw and a white-noise generator into one `formant`; for the "th", an MSEG switching `formant1.mix` from dry to wet so the hiss stays flat); each "after" is the same performance through one `vocal`, in the parallel structure and in the cascade. The folder's README has the one `enth audition` call that joins the seven clips level-matched (and a `--band 3k-` zoom for the consonants), what to listen for, and `measure.py`, which renders each patch with and without its noise keys (the paths are linear, so noise = full − twin).

**Nobody has listened yet.** Measured (README, "Measured"):

- **The sustain gets no brighter** in any "after": centroid 698 → 445 Hz ("you", parallel), 251 Hz (cascade); 1230 → 1230 Hz ("th", parallel), 827 Hz (cascade).
- **"you": the air moves to the onset.** The consonant band (4–12 kHz) goes from 3.4 dB weaker in the onset than in the sustain to 35.4 dB stronger (70.5 dB in the cascade); the sustain's noise against the voice from −28.7 to −32.7 dB. Moving `f3` alone changes almost nothing measurable.
- **"th": the hiss overlaps the vowel.** Onset and sustain measure the same as before; in 120–200 ms, where the voicing starts, the noise is 16 dB stronger against the voice (−16.1 against −32.2 dB).
- **The cascade's fundamental** is within 1.7–3.3 dB of the strongest harmonic in the sustain, against 7.8–18.8 dB through the band-pass bank. It is also 22–36 dB darker in 4–8 kHz (nothing above F5; a sixth formant or a shelf would restore it, not built).

## Cost

Not measured with callgrind (no bench or budget yet: the kind is hidden). By construction: parallel without breath and consonant is `formant`'s loop (48 instructions per sample per voice static in `formant`'s bench); with noise, one xorshift32 per sample, two more ramps, the extra input add, and the consonant section (an svf, 28 in `svf`'s bench) while `consonant` is above 0. The cascade runs five sections instead of three (about 5/3 of the bank's section cost) plus, while it moves, one division per section per sample. There is no SIMD stereo path (`formant::process_lanes`); a stereo plan runs `vocal` twice. A bench is owed before the kind is listed.

## Behaviour other lanes must know

- **Hidden, not reserved**: the kind is built and tested; only the listings skip it. The answer code has no row for it, so `enth-challenge`'s encoder refuses a patch that holds one (as for any kind without a row); the challenge generator never draws it; the S2b scorer pairs it with a `formant` as a close substitute (shared keys `f1`, `f2`, `shift`, `resonance`, `mix`).
- **No layout slot.** Layout 1, layout 2, `catalogue-v2.txt`, template 1, the S2a bank and the model do not know it; a model never proposes it. Whether a future layout 3 should hold it is open.
- **The peaks are `M` above the input** (+13.5 dB at the default, +25.5 dB with a level at +12 dB); a consonant at 100 % adds a full-scale band of noise. No limiter. The cascade's static peak gain is at most +24.6 dB, but see [Fast sweeps](#stability-aliasing-determinism).
- **A voice start cuts the ring and restarts the noise stream** from the note's seed.
- **In a stereo plan** (a unison `wt` in the patch) the right channel's instance has the right channel's seed (engine.md, "Stereo voice path"), so its breath and consonant are another noise stream: a wider breath, while the voice through the formants is the same on both channels. The mono path, and so every render without a unison `wt`, has one stream. The alternative, the same noise on both channels so that `spread` 0 equals mono with a breath too, needs a channel-free seed in `VoiceStart`; not done (the coordinator's call).
- **The editor shows its card** as it shows every kind's (knobs from the catalogue, no picture, as `formant`'s): nothing was laid out by hand; the only additions are short labels in `present.rs`'s tables (`Level 1`, `Cons freq`; `Form 1`, `C width` in the dense layout's 48 px cells), as `formant` has. Not in the Add menu while hidden.

## What it leaves out

Lane V3F's hidden [`tract`](tract.md) (kind 32, 2026-12-20) builds what this section and the backlog's row still miss, as a kind of its own (no `vocal` patch changes): a width per formant and a movable F4 in the cascade, the breath through its own bank with its own widths and gains, and two consonant bands with both edges pre-warped.

The research survey of 2026-12-14 proposes Klatt's synthesiser as three kinds: `tract` (the cascade), `fric` (the consonant branch) and `glottis` (a source). `vocal` is the first two in one kind beside `formant`'s bank, because a vowel, its breath and its consonant are one gesture on one card, and one kind keeps one noise stream per note. Against Klatt and the survey it leaves out:

- **The glottal source** (an LF pulse with Fant's Rd, flutter, aspiration modulated at the voicing period, tilt): another lane's. Lane GLO built it as the hidden generator `glottis` (2026-12-15, [glottis.md](glottis.md)); "With `vocal`" there says how the two go together (which breath is which, onset recipes, a nasal notch, high notes). The cascade closes the envelope gap on a saw (within 0.1–2.5 dB of Klatt's own cascade on the same source, above); what is left between this and a voice is the source's: perfect periodicity, a fixed tilt and open quotient, unmodulated breath. Klatt and Klatt (1990) found that raising H1 alone was heard as nasality, so the cascade on a saw may trade the reed for a nasal tone: the kit should tell.
- **Klatt's parallel frication bands** (F2–F6 with gains A2–A6 and a bypass AB): one band of adjustable centre and width instead, the bypass being a very wide band (6 octaves at 6 kHz is flat from 750 Hz up). Enough for the "th", "f", "s" and "sh" the brief names; not for a consonant with two peaks.
- **The first difference** on Klatt's frication noise (a +6 dB/octave tilt): the band's centre and width do that job here.
- **"No make-up gain" in the cascade**: it has −6 dB at the default resonance and a ceiling, so swapping the structure keeps the level near the bank's (above, "Gain").
- **An "F1 follows f0" rule** for notes above F1 (sopranos tune F1 to the fundamental from about C5): not built; at high notes the fundamental can fall below F1 and lose level.
- **Noise modulated by the voicing** (Klatt's 50 % amplitude modulation of the noise at the voicing period): not built here; with a saw there is no glottal cycle to follow. `glottis.breath` is that noise, at the source (lane GLO).
- **Anything above F5 in the cascade** (see the kit's 4–8 kHz numbers).

The kind's number (18) is the next free one on this branch; if main gains kinds before this merges, `vocal` moves after them (nothing persisted holds the number: it is hidden, without a layout slot or an answer-code row).

## Listing it

The coordinator's decision. Listing (clearing `hidden`) needs: a lesson (`lesson-coverage` requires one per listed kind), an answer-code row (append to `RESULT_PARAMS_V1`), the guide's ops page naming it, the Add menu tests' title (`Vocal 1`, already in `add_module.rs`), an agent eval if it is user-facing (AGENTS.md), a bench with a budget, and a listener's verdict on the kit.

## Files

| What | Where |
| --- | --- |
| Parameter table | `crates/enth-patch/src/catalogue/vocal.rs` |
| DSP core | `crates/enth-dsp/src/vocal.rs` (16 white-box tests) |
| Engine module | `crates/enth-engine/src/modules/vocal.rs` |
| Engine acceptance tests | `crates/enth-engine/tests/vox.rs` (12 tests) |
| Golden cases | `tests/golden/cases/vocal-*.toml` (five) |
| Comparison kit | `content/vox/` (seven patches, a README with the audition commands and measurements, `measure.py`) |

## References

- K. N. Klatt, "Software for a cascade/parallel formant synthesizer", *Journal of the Acoustical Society of America* 67(3), 971–995, 1980. Fig. 6, Tables I–III, Sec. I.D and II.F.
- A. Simper, *Linear Trapezoidal Integrated State Variable Filter*, Cytomic, 2013; V. Zavalishin, *The Art of VA Filter Design*, rev. 2.1. The sections.
- [formant.md](formant.md) (the bank), [noise.md](noise.md) (the generator and seeding), [svf.md](svf.md) (the section).
- The coordinator's survey of 2026-12-14 (`_local/research/2026-12-14-18-vocal-and-formant-synthesis.md`, not in the repository): the case against band-pass banks for voices (H1 and the upper balance), checked here in closed form before the cascade was built.
