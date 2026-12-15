# enth guide: listening (for agents that can hear audio)

If your client takes audio, listen as well as measure. The ear catches what no descriptor names: a vowel, an
"organ-like" tone, harshness, breath, space, a missing layer. The numbers stay better for pitch and tuning,
onset and attack times, levels and clipping, and beating rates. So: hear the difference, say it in words, turn
it into parameters (`enth explain <addr> --patch P` says what a small step of a knob does), then confirm the
change with `check` or `compare`. Trust the ear for character and the numbers for those four.

## A clip the model can hear
`enth render` writes a stereo 32-bit float WAV at 48 kHz (`--bits 16` or `24` for PCM). GPT-6.3-Astra in Codex
(December 2026) heard mono 16-bit PCM WAV at 24 kHz (32 kHz too), 4 to 27 s per clip, passed as
`data:audio/wav;base64,...`; a 44.1 kHz stereo clip was dropped. Convert with ffmpeg:

```sh
enth render p.patch.json --perf '<perf>' --out p.wav
ffmpeg -loglevel error -i p.wav -ac 1 -ar 24000 -c:a pcm_s16le -f wav - | base64 -w0
```

## A fair A/B
- Same performance: pass the same `--perf` to every render (after `enth create`, its `played`).
- Same window: cut the reference and the render to the same length from their onsets.
- Same loudness: louder sounds brighter and better. Match levels (`describe` gives `loudness.lufs_i`; ffmpeg's
  `volume=-3.5dB` applies a gain) unless level is the question, and note the gain you applied.
- Both clips in one turn, labelled; two or three candidates at a time, not ten.
- Zoom in: the same high-pass on both clips (`-af highpass=f=1500:p=2,highpass=f=1500:p=2`, then a gain)
  isolates shimmer and air; the side channel (`-af pan=mono|c0=0.5*c0-0.5*c1`) isolates width and reverb.

## After `enth create`
```sh
enth create --target t.wav --record run.json --out best.patch.json
PERF=$(jq -c .played run.json)
jq '.candidates[2].patch' run.json > c2.patch.json      # any of the K candidates
enth render c2.patch.json --perf "$PERF" --out c2.wav
```
Listen to the target and two or three candidates. The objective's closest (`best`) is not always the one that
sounds closest: `pick.disagrees` says when the held-out scores ranked another first.

## Check your ears first
`enth ear start --game G --out DIR` writes level-matched clips without the answers (`enth ear list` names the
games). Answer them, then score with `enth ear check` (the same set's flags plus `--answers`). It shows which
differences you hear reliably before you trust your ear on them.

## One command for all of it
`enth audition ref.flac@2:42 a.patch.json b.patch.json --out DIR` (or `--embed` for `data_uri`s) does the
above: one length, mono 16-bit 24 kHz, level-matched to -20 LUFS with each clip's gain reported (`--no-match`),
`--band 1.5k-`, `--side`, `--concat`. `enth create --listen DIR` writes the target and its candidates the same way.
Say what a file is with `--signals mix,-` (synth, track, mix, reference): a mix's reverb is not the patch's.

## Pitch curves
A performance can move pitch: a note's `"cents":38.71` (or `cents=38.7` in the short form) and its own
`"pitch":[{"time_s":0.3,"cents":0},{"time_s":0.6,"cents":400}]`, and `"bend"` (the same curve for every note,
within `"bend_range"` semitones, default 2). Hear a chord with one moving voice, or a slide, before judging an
interval by ear; `enth schema perf` has the fields.
Macro and mod-wheel moves go in `"controls"` (`{"control":"macro1","time_s":1,"value":0.8,"ramp":true}`), and
`"bpm"` and `"seed"` ride along; the flags win.
A phrase played in a DAW: `enth perf from-midi phrase.mid --out p.json` (notes, bends, CC 1, tempo; it lists
what it drops), then `--perf p.json`. What an enth instance played in REAPER: the "enth: export patch" action
with a time selection writes `<fx-guid>.perf.json` beside the patch, and a receipt of what it could not carry
(FX after the instance, tempo changes, ...); `enth perf from-reaper` builds them from its capture.
The patch inside a REAPER project: `enth rpp list song.rpp`, `enth rpp export song.rpp --fx N --out p.json`,
then `enth rpp apply song.rpp p.json --fx N --fingerprint <from export>` writes a checked copy.
Candidates in the song, rendered by REAPER itself from copies of the saved project (never the project):
`enth rpp audition song.rpp c.json --fx N --start 12 --end 18 --reaper PATH --out clips` gives the baseline and
`c.json` as aligned `synth`, `track` and `mix` clips, each with REAPER's level beside its matching gain.
The REAPER scripts (three actions and two helpers, kept together) come with the binary: `enth rpp scripts --to DIR`
writes them where a REAPER (even a sandboxed one) can open them.

## Moments into automation
`enth gesture p.json --target t.wav --perf p.perf.json --controls macro1,macro2 --at 0.5=open,1.9=air --out DIR`
fits the controls at those moments and between them, simplifies each curve to a few points (`--tolerance 3`,
`--pin macro1@1.2=0.3`, `--max-points N`, `--max-loss D`) and merges the moves into the performance (other
controls' moves kept). Its `audition` is the command that plays the target, the dense fit and the simplified
result side by side; `loss` says which harmonic or the breath the simplification moved away from the target.

## Keeping the choice
`enth journal add --from clips --prefer "B: v2.json" --reason "more edge in the gap" --tag edge` records the take
chosen, the rest, the reason and the fingerprints in `enth-journal.jsonl`; later `enth journal find --patch p.json`
(or `--file take.wav --start 2:42 --len 4`) says what was decided about that patch or passage before.

## A phrase in a mix
`enth phrase judge v7.json --spec phrase.json --full --listen z` judges a patch over windows of one played
phrase against a full mix, only where the instrument lives (the played notes' harmonics, a band, mid or side):
a distance, the target's evidence, "another source may dominate here", and guards (gain only, notes changed,
drowning). `rank` orders candidates; `refine` searches, protect windows held. `enth schema phrase-spec`.
