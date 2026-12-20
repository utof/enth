# Vocal tract comparison kit (lane V3F, 2026-12-20)

**Nobody has listened to these yet, and nothing here has been measured.** The kit exists so one listener (a person or an audio model) can judge, in one call, whether the hidden [`tract`](../../docs/dsp/tract.md) does what lane VOX's [`vocal`](../../docs/dsp/vocal.md) cascade cannot: filter the pitched vowel, the breath and the consonant each on its own.

Every patch plays lane VOX's held note (C3, velocity 100, held 1.5 s) with VOX's voicing, vibrato, vowel and MSEGs; the "before" patches of the first two moments are VOX's own (`../vox/`). The tract patches carry VOX's routes over unchanged: `f1`, `f2` and `f3` have the same ranges on both kinds, so a route's depth moves the same hertz.

| File | What it is |
| --- | --- |
| `../vox/you-cascade.patch.json` | **Breath into "you", before.** `vocal`'s cascade: the breath enters the same five resonators as the voice. |
| `you-breath.patch.json` | **After.** The same vowel glide and widths (70/100/140 Hz, F4 250 Hz) on a `tract`; the breath through its own bank at the vowel's centres, three times as wide, its first formant 12 dB down and its third and fourth 3 dB up; the onset's air band as VOX's (5 kHz, 2 octaves, both edges pre-warped). |
| `you-breath-same.patch.json` | The same with the breath bank shaped as the vowel (`breath_width` 1, every breath level 0 dB): what the breath's own path changes without its own shape. |
| `../vox/th-cascade.patch.json` | **Soft "th" into "ah", before.** `vocal`'s cascade with its one consonant band (6 kHz, 4 octaves, its edges not pre-warped). |
| `th-one.patch.json` | **After.** The same on a `tract`: one band at 6 kHz, 4 octaves between pre-warped −3 dB edges. |
| `sh-one.patch.json` | **"sh" into "ah", one band** (tract only): 2.8 kHz, 1.5 octaves, at 35 %. |
| `sh-two.patch.json` | **"sh" into "ah", two bands**: `sh-one` plus a band at 6 kHz, 2 octaves, 8 dB below it. |
| `whisper-vocal.patch.json` | **Whisper "ah", before.** No voicing; the breath held at 60 % into `vocal`'s cascade 'a'. |
| `whisper-tract.patch.json` | **Whisper "ah", after.** `voice` 0; the breath held at 60 % through the tract's own bank (twice the vowel's widths). |

## Listen

From this folder, with the `enth` binary on the path (`cargo build -p enth-cli --bin enth`, then `target/debug/enth`):

```sh
enth audition ../vox/you-cascade.patch.json you-breath.patch.json you-breath-same.patch.json \
  ../vox/th-cascade.patch.json th-one.patch.json sh-one.patch.json sh-two.patch.json \
  whisper-vocal.patch.json whisper-tract.patch.json \
  --labels "A: you before,B: you after,C: you breath as vowel,D: th before,E: th after,F: sh one band,G: sh two bands,H: whisper before,I: whisper after" \
  --concat --out tract-clips
```

One mono WAV (`tract-clips/concat.wav`, 24 kHz, 16-bit), the nine parts one after another, each level-matched (`gain_db` in `audition.json`), so judge timbre, not loudness. Then the consonants alone, high-passed at 3 kHz and level-matched again:

```sh
enth audition ../vox/you-cascade.patch.json you-breath.patch.json \
  ../vox/th-cascade.patch.json th-one.patch.json sh-one.patch.json sh-two.patch.json \
  --labels "A: you before,B: you after,D: th before,E: th after,F: sh one band,G: sh two bands" \
  --concat --band 3k- --out tract-clips-3k
```

Questions for the listener (answer each; nobody has):

1. **A against B:** does the onset of "you" sound like air in front of the vowel rather than a copy of the vowel in hiss, and is the sustain no brighter than A's? **B against C:** does the breath's own shape make a difference you hear?
2. **D against E:** does the "th" overlap the start of the vowel the same way, and does the pre-warped band change its colour?
3. **F against G:** which reads more as "sh"?
4. **H against I:** is the vowel still recognisable without voicing, and in which?

VOX's patches are read from `../vox/` and not changed. The tract patches were written by a short script from VOX's (the `vocal1` entry made a `tract1`, its shared keys and routes carried over, `consonant_freq` and `consonant_width` renamed `cons1_freq` and `cons1_width`, `resonance`, `bandwidth` and `structure` dropped: the tract's widths at their defaults are VOX's speech widths at resonance 50 %).
