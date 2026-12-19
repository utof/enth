# Listening checklist: the hidden module kinds

For the owner and the audio agent (lane HID, 2026-12-20). One sitting per wave, in the order of
[hidden-kinds.md](hidden-kinds.md#6-the-order-and-why). A verdict decides whether a kind is listed, and which defaults
change first (a listed kind's defaults are frozen in the answer code). Nobody has given one yet.

**Before you start.** From the repository root: `cargo build --release -p enth-cli --bin enth`, then
`ENTH=$PWD/target/release/enth` and `export PATH="$PWD/target/release:$PATH"` (some READMEs write `enth`); note
`git rev-parse --short HEAD`. Three kits write files first, each from its own folder: `content/snp/` its sounds
(`python3 make_kit.py $ENTH`; numpy and scipy), `content/tex/` its sounds for the recovery check
(`python3 make_kit.py`), `content/sng/` its in-context mixes (`python3 make_kit.py --mix $ENTH`). `content/glo/` is
blind: `python3 blind.py --seed N` there, and keep `blind-N/KEY.md` away from the listener. For any other kit, a blind
test means copying the patches under neutral names first. Clips are mono, 16-bit, 24 kHz and level-matched to
−20 LUFS unless a command says `--no-match`: judge timbre, not loudness. Never commit clips.

| Wave | Kind | Render (each README's "Listen" block) | Judge |
| --- | --- | --- | --- |
| 1 | `vocal` | `content/vox/README.md` lines 17-35 | Does the breath in "you" come before the vowel or sit on it? Is the [y]→[u] glide clearer? Is the sustain no brighter or hissier than before? Does the "th" overlap the vowel with no click? Cascade or parallel? Is the cascade's measured loss above 4 kHz audible? |
| 2 | `width` | `content/kits/wid/README.md` lines 20-27 (the three width calls) | Are the two mids the same? Is the side's low end gone after, and are the highs as wide? |
| 2 | `reverb_send` | the same README, lines 28-30 | Are the notes clearer with the send? Does the tail still fill the gaps? Default or bloom: which would you keep? |
| 2 | `delay_send` | the block below (no kit yet) | Do the echoes come up in the gaps and stay out from under the notes? |
| 3 | `spectrum` | `content/spc/README.md` lines 17-28 (C3 and G4); `content/snp/README.md` lines 40-44 (part 1) | Is the linear version's dip audible? Do the two equal-power versions sound alike? Does the handover read as one vowel turning into another? Do the snapshots follow the ORIGINAL better than the hand-set spectra? |
| 3 | `safety` | `content/saf/README.md` lines 19-31 | Any pumping after the chord's attack? Distortion on the bass's first cycles? How does the ringing filter change? Limited against clipped: which would you keep? |
| 3 | `glottis` (with `vocal`) | `content/glo/README.md` lines 17-37 (blind); `content/sng/README.md` lines 46-65 | Voice or reed in the sustains? Air and voice starting together? Does the [n] read as nasal? Do the vowels keep their body at G4? In the phrase: the closure, the pickup, the fade. |
| 4 | `partials` | `content/snp/README.md` lines 45-46 (glass, bell) | One struck object with its own decays? The bell's beating in AFTER, none in AFTER2? How much does the missing strike matter? |
| 4 | `modal` | `content/res/README.md` lines 20-31 | Does each strike read as the instrument struck? Are attack and ring one event? Are the decays natural? |
| 4 | `pad` | `content/pad/README.md` lines 19-28 | Many voices, or one with a chorus? Slow motion or a regular wobble? Wide, and still mono-compatible? Does the choir keep its level through the morph? **Does the loop repeat audibly?** |
| 4 | `string` | `content/str/README.md` lines 20-30 | One string across four octaves? Piano-like stiffness, or out of tune? Bends and vibrato with no click or zipper? |
| 5 | `attack` | `content/tex/README.md` lines 18-19 (`pluck`, `pluck-low`) | A pick or hammer, or a separate tick? Too loud at velocity 100, still there at 40? Which level, 40 % or 10 %? |
| 5 | `grain` | the same README, lines 20-21 and 27-30 (`pad`, `pad-layer`, the stripped patch and its recovery) | Does the pad move without noise laid over it? Does the cloud follow the chord? Is the stripped patch the pad alone, with no click or gap? |
| 6 | `lag` | `content/lag/README.md` lines 16-23 | Jumps against movements? Does the 25 ms closure read as a closure and the 80 ms opening as voicing coming back? |

**`delay_send`, until it has a kit:** a `delay` and a `delay_send` at their defaults on the WID kit's phrase. They
differ only by the send's 9 dB duck: its pre-delay is 0, and at a 0 dB duck it is the delay bit for bit
([dsp/send.md](dsp/send.md) line 24). The patches go to a temporary folder:

```sh
K=content/kits/wid; OUT=$(mktemp -d)
$ENTH apply $K/reverb-before.patch.json --ops '[{"remove":"reverb1"},{"add":"delay"}]' --out $OUT/delay.patch.json
$ENTH apply $K/reverb-before.patch.json --ops '[{"remove":"reverb1"},{"add":"delay_send"}]' --out $OUT/delay-send.patch.json
$ENTH audition $OUT/delay.patch.json $OUT/delay-send.patch.json --perf $K/phrase.perf.json --labels "delay,delay_send" --out $OUT/clips
$ENTH audition $OUT/delay.patch.json $OUT/delay-send.patch.json --perf $K/phrase.perf.json --labels "delay,delay_send" --no-match --out $OUT/clips-unmatched
```

**How to report.** One block per kind, pasted to the coordinator, who copies it into
[the verdicts table](hidden-kinds.md#verdicts). Answer every question of its row on its own line, and say which clip
each answer is about; "unsure" is an answer. An audio agent says which model it is and does not average across clips.

```text
kind:        vocal
listener:    owner | <agent, model>
build:       <git rev-parse --short HEAD>
clips:       <the README block or the commands run>; blind: no | seed N
verdict:     list | list after changes | keep hidden | drop
answers:     <one line per question: yes / no / unsure, a few words why, the clip>
defaults:    <parameter = the value you want> | none
next:        <what you would want to hear before deciding, if anything>
```
