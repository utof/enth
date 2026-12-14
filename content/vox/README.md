# Vocal comparison kit (lane VOX, 2026-12-14)

**Nobody has listened to these yet.** The numbers below are measurements, not a verdict. The kit exists so one listener (a person or an audio model) can judge, in one call, whether the hidden [`vocal`](../../docs/dsp/vocal.md) filter does what [`formant`](../../docs/dsp/formant.md) cannot: shape the pitched vowel, the breath and the consonant separately.

Two moments, each on the same held note (C3, velocity 100, held 1.5 s) with the same voicing, vibrato and vowel:

| File | What it is |
| --- | --- |
| `you-before.patch.json` | **Breath into "you", before.** The best today's modules do: a saw and a white-noise generator summed into one `formant`; the breath (an aspirated onset, then a little breathiness) goes through the same two moving formants, the third fixed at 2.7 kHz, one shared Q. The vowel glides from [y] (260/2070 Hz) to [u] (320/900 Hz), Klatt 1980's Tables II–III. |
| `you-f3.patch.json` | The same, through a `vocal` set as that `formant`, plus one move: the third formant glides 3020 → 2200 Hz with the vowel. Isolates what `f3` alone earns. |
| `you-after.patch.json` | **After, parallel.** The breath is the filter's own noise through the formants (`breath`, the same shape and depth); bandwidths in Hz (`bandwidth` speech: 70/100/140 Hz); `f3` glides and `level3` fades 6 dB; a little air beside the formants during the onset only (`consonant`, 5 kHz, 2 octaves). |
| `you-cascade.patch.json` | **After, cascade.** `you-after` with `structure` cascade: Klatt's all-pole tract (f1–f3 and fixed F4/F5 at 3.3/3.75 kHz in series), voicing and breath both through it. No `level3` fade (levels do nothing there). |
| `th-before.patch.json` | **Soft "th" into "ah", before.** A saw and white noise into one `formant` at 'a'. The only way to keep the "th" flat is to time-share the filter: an MSEG holds `formant1.mix` at 0 % (dry noise) for the consonant and brings the filter in at 90–110 ms, before the voicing starts at 115 ms (it would pass the saw dry). The consonant and the vowel take turns. |
| `th-after.patch.json` | **After, parallel.** The same voicing and vowel at `mix` 100 % throughout; the "th" is `consonant` (25 %, a 4-octave band at 6 kHz: Klatt's flat [θ]), beside the formants, held to 90 ms and fading across the voicing to 0 at 200 ms, so hiss and vowel overlap as in speech. |
| `th-cascade.patch.json` | `th-after` with `structure` cascade; the "th" still bypasses the tract. |

## Listen

From this folder, with the `enth` binary on the path (`cargo build -p enth-cli --bin enth`, then `target/debug/enth`):

```sh
enth audition you-before.patch.json you-f3.patch.json you-after.patch.json you-cascade.patch.json \
  th-before.patch.json th-after.patch.json th-cascade.patch.json \
  --labels "A: you before,B: you f3 only,C: you after,D: you cascade,E: th before,F: th after,G: th cascade" \
  --concat --out vox-clips
```

One 24.6 s mono WAV (`vox-clips/concat.wav`, 24 kHz, 16-bit), the parts at 0, 3.6, 7.2, 10.8, 14.4, 18 and 21.6 s, each level-matched to −20 LUFS (`gain_db` in `audition.json`), so judge timbre, not loudness. Then the consonant band alone, high-passed at 3 kHz and level-matched again:

```sh
enth audition you-before.patch.json you-after.patch.json you-cascade.patch.json \
  th-before.patch.json th-after.patch.json th-cascade.patch.json \
  --labels "A: you before,C: you after,D: you cascade,E: th before,F: th after,G: th cascade" \
  --concat --band 3k- --out vox-clips-3k
```

What to listen for: in "you", an aspirated onset that sounds like air in front of the vowel rather than a hiss on top of it, a clearer [y] → [u] glide, and a sustain that is not brighter or hissier than before; in "th", a soft hiss that overlaps the start of the vowel instead of stopping before it, with no click where the filter used to come in. The cascade versions should sound fuller in the low harmonics and less like a reed; they are also darker above 4 kHz (below).

## Measured

`python3 measure.py ENTH *.patch.json --table` (numpy and scipy) renders each patch with the same performance as the audition and again with its noise keys at 0 (the noise-free twin: the paths are linear, so noise = full − twin, sample for sample). The onset is 0–120 ms, the overlap 120–200 ms, the sustain 0.7–1.5 s; levels are dB RMS re full scale before the audition's level match.

| Patch | Peak, dBFS | 4–12 kHz onset − sustain, dB | Noise/voice 120–200 ms, dB | Onset centroid, Hz | Sustain centroid, Hz | Sustain 4–8 kHz, dB | Sustain noise/voice, dB | Sustain H1 − strongest, dB |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `you-before` | 5.66 | −3.4 | −9.4 | 2046 | 698 | −46.3 | −28.7 | −11.3 (H7) |
| `you-f3` | 5.68 | −0.6 | −9.3 | 2140 | 692 | −51.3 | −29.1 | −11.2 (H7) |
| `you-after` | 5.71 | 35.4 | −13.1 | 1632 | 445 | −67.8 | −32.7 | −7.8 (H2) |
| `you-cascade` | −1.30 | 70.5 | −15.3 | 2509 | 251 | −103.5 | −37.0 | −1.7 (H2) |
| `th-before` | 0.77 | 24.1 | −32.2 | 11847 | 1230 | −48.8 | < −60 | −18.8 (H7) |
| `th-after` | 0.82 | 23.7 | −16.1 | 9286 | 1230 | −48.8 | < −60 | −18.8 (H7) |
| `th-cascade` | 5.46 | 45.5 | −20.7 | 9286 | 827 | −70.5 | < −60 | −3.3 (H6) |

- **The sustain gets no brighter** in any "after": its centroid falls from 698 to 445 Hz ("you", parallel) and 251 Hz (cascade), and stays at 1230 Hz ("th", parallel; 827 Hz in the cascade).
- **"you": the air moves to the onset.** Before, the consonant band (4–12 kHz) is 3.4 dB *weaker* in the onset than in the sustain: the breath through two formants has no highs, and the breathiness that follows keeps hissing at the same level. After, it is 35 dB stronger in the onset than in the sustain (70 dB in the cascade), and the sustain's noise falls from −28.7 to −32.7 dB against the voice. Moving `f3` alone (`you-f3`) changes almost nothing measurable: what changes "you" is the breath's own path and the bandwidths.
- **"th": the consonant overlaps the vowel.** The onset and the sustain measure the same before and after (the "th" is flat noise either way, and gone by the sustain), but in 120–200 ms, where the voicing starts, the noise is 16 dB stronger against the voice (−16.1 against −32.2 dB): before, the filter had to switch from dry to vowel before the voicing could start.
- **The cascade's low harmonics.** Its fundamental is within 1.7–3.3 dB of the strongest harmonic, against 7.8–18.8 dB for the band-pass bank: the bank's zero at DC is what thins a sustained vowel into a reed.
- **The cascade is dark above 4 kHz.** It has no resonance above F5 (3.75 kHz), so above it the spectrum falls about 60 dB per octave: the sustain's 4–8 kHz band is 22–36 dB below the parallel versions'. Klatt's synthesiser ran at 10 kHz and needed nothing there; at 48 kHz a fixed sixth formant or a high shelf would restore the air (not built). The consonant band is unaffected (it bypasses the tract).
- **Peaks.** The "before" patches already peak above 0 dBFS (the formant bank's +13.5 dB at its centre); `enth render` writes float, and the audition matches loudness and keeps every clip below −1 dBFS.
