# Ducked, pre-delayed returns (`reverb_send`, `delay_send`; `enth-dsp::send`, `enth-engine::modules::{reverb_send, delay_send}`)

- **Status: built, hidden, waiting for a listener (lane WID, 2026-12-14).** Kinds `reverb_send` (discriminant 20) and `delay_send` (21), section `fx`, id prefixes `reverb_send` and `delay_send` (reverb_send1, delay_send1…), rate global, time-based (the plugin's FX bypass mutes them like the reverb and the delay). **Hidden** (`ModuleSpec::hidden`): left out of the Add menu, `enth modules`, suggestions and the generators, accepted everywhere else (`enth params reverb_send`, `apply` with `{"add": "reverb_send"}`, `set reverb_send1.duck 12dB`, `route lfo1 -> reverb_send1.duck`, `render`, `audition`). **Nobody has listened to them yet.** [The comparison kit](#comparison-kit) is ready for a listener.
- Code: the pre-delay and the ducker are `crates/enth-dsp/src/send.rs` (white-box tests in `send/tests.rs`); the effects' cores gained a send path that reuses their DSP: `Reverb::process_send` (`crates/enth-dsp/src/reverb/mod.rs`, `tick` split into `tick_wet` plus the mix) and `Delay::process_send` (`crates/enth-dsp/src/delay.rs`, one generic loop for both paths). The modules are `crates/enth-engine/src/modules/reverb_send.rs` and `delay_send.rs`; engine tests `crates/enth-engine/tests/send.rs`; the tables `crates/enth-patch/src/catalogue/reverb_send.rs` and `delay_send.rs`.
- **Provenance: nothing is ported.** A delay line and a one-pole gain computer; the reverb is lane FX1's Signalsmith port and the delay lane DLY's core, unchanged in what they compute (the reverb's C++ hash tests and every golden case still pass bit for bit). No `THIRD_PARTY_NOTICES.md` entry.
- Decisions behind it: `_local/research/2026-12-14-18-stereo-space-and-effects.md` §3 and §9 (not published); [ADR-0006](../adr/0006-effects-strategy.md) (effects in series on the global bus).

The return of a reverb or a delay, the way a mixer's send is set up: **a pre-delay on what enters the effect, never on the dry path, and the wet path turned down while the dry sound plays**, so the dry attack stays clear and the tail blooms in the gaps.

## Signal path

```text
input ──┬──────────────────────────────────────────────────────── dry path (never delayed) ──┐
        ├─ PreDelay (0 … 500 ms) ─▶ reverb network or echo loop ─▶ wet · duck ───────────────┴─▶ output
        └─ Ducker: peak of |input| ─▶ level re threshold ─▶ duck (dB, attack/release) ─┘
                                                          (delay_send with duck_feedback: also the loop's feedback)
```

**Why a new kind that wraps the core, not a send bus.** The engine's global effects run in series on one stereo bus ([engine.md](engine.md), ADR-0006); a send/return bus would be a routing change for every patch and plan. A send needs three things the series slot does not give: the effect fed a *different* signal from the dry path (pre-delayed), a gain on the wet path alone, and the dry signal as a key. The reverb and the delay already compute the dry and wet paths separately inside their cores, so the smallest change is a second entry point into each core (`process_send`) that takes the send signal and a gain per frame, and a module that puts the pre-delay and the ducker in front. A design that wrapped "the next module" in the chain was rejected: the inner effect's own dry path is mixed into its output, and a pre-delay in series would delay the dry sound.

- **The pre-delay** is a stereo line of 500 ms (192 KB at 48 kHz, allocated at `prepare`), a whole number of samples: `round(ms·sr/1000)`, or synced `round(num·60·sr/(den·bpm))` of the segment's tempo, clamped to 500 ms. A change on a running line crossfades the read position over 20 ms (`w = s²(3 − 2s)`, one fade at a time, like the delay's time); a clear line takes the new time at once. A delay of 0 passes its input through bit for bit.
- **The ducker** listens to the module's input (the dry sound, before anything of this module): a stereo-linked peak detector with an instant attack and a fixed 50 ms fall; the target gain is $-\text{duck}\cdot\min(env/T, 1)$ dB, so the full depth applies at `duck_threshold` $T$ and above and fades out in proportion to the level below it (half the depth 6 dB under it). The gain in dB follows the target through a one-pole, `duck_attack` going down and `duck_release` coming back (the 63 % times); per 32-frame segment the linear gain $10^{g/20}$ is computed once (pinned `libm` `exp2`) and ramped per sample. It snaps to exactly 0 dB within $10^{-4}$ dB, so a ducker at rest writes gains of exactly 1.
- **No look-ahead, zero added latency.** The wet path is late by the pre-delay and by the effect itself, so a ducker that reacts within a few milliseconds of the dry onset already holds the wet down when its first energy arrives. The dry path is not delayed at all.
- **`duck` 0 dB with `pre_delay` 0 ms is the plain effect, bit for bit**: the pre-delay passes its input through, the gains are exactly 1, and `x · 1 = x` (tested through the engine across host blocks, idle and wake-up, 48 and 96 kHz, a tempo change, ping-pong).
- **`delay_send`'s `duck_feedback`** also scales the loop's feedback by the duck gain (`soft_clip(feedback·duck·e)`), as Bitwig's Delay+ does, so the echoes of a busy phrase pile up less; off (the default), only what is heard is ducked and the loop is the delay's.

## Parameters

*Generated by `cargo test -p enth-patch --test catalogue -- --ignored --nocapture print_reserved_markdown`. The first ten parameters of `reverb_send` are the `reverb`'s, the same specs in the same order ([reverb.md](reverb.md)); the first seven and the last of `delay_send` are the `delay`'s ([delay.md](delay.md)). So a `reverb` or a `delay` becomes a send by changing its kind and appending the send's values.*

#### `reverb_send` — Reverb send (fx, ids `reverb_send1`, `reverb_send2`…; 17 parameters)

| Key | Unit | Range | Scale | Default | Flags | Tier | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `dry` | db | -60dB … 6dB | linear | 0dB | mod, auto | intermediate | Level of the untouched signal passing through; -60 dB is off, for a fully wet sound. |
| `wet` | db | -60dB … 6dB | linear | -6dB | mod, auto | basic | Level of the reverb tail: more wet sounds further away; -60 dB is off. |
| `room` | ms | 10ms … 200ms | linear | 80ms | auto | basic | Size of the space, as a delay time (1 ms is about a foot): small rooms to large halls. |
| `decay` | ms | 100ms … 30s | log | 3s | auto | basic | How long the tail takes to fall by 60 dB (RT60). |
| `early` | percent | 0% … 250% | linear | 150% | mod, auto | advanced | Level of the first reflections, which tell the ear the size of the room. |
| `detune` | none | 0 … 50 | power 3 | 2 | mod, auto | advanced | How much the pitch wobbles inside the tail (about cents per pass at a 1 s room): smears metallic ringing, chorus-like when high. |
| `low_cut` | hz | 10Hz … 500Hz | log | 80Hz | mod, auto | intermediate | Removes lows below this frequency from the reverb, keeping bass clean. |
| `high_cut` | hz | 1kHz … 20kHz | log | 12kHz | mod, auto | intermediate | Removes highs above this frequency from the reverb: lower sounds darker and softer. |
| `low_damp` | none | 1 … 10 | log | 1.5 | mod, auto | advanced | How much faster low frequencies die away than the decay time (1 = the same). |
| `high_damp` | none | 1 … 10 | log | 2.5 | mod, auto | advanced | How much faster high frequencies die away than the decay time (1 = the same): higher is darker. |
| `pre_delay` | ms | 0ms … 250ms | linear | 30ms | auto | basic | A gap before the reverb starts, when pre-sync is off: the dry attack stays clear and the room sounds larger. |
| `pre_sync` | none | off, on | toggle | off | auto | intermediate | On: the pre-delay is a note division of the song's tempo. Off: it is milliseconds. |
| `pre_beats` | none | `sixty_fourth`, `thirty_second_triplet`, `thirty_second`, `sixteenth_triplet`, `thirty_second_dotted`, `sixteenth`, `eighth_triplet`, `sixteenth_dotted`, `eighth` | enum | thirty_second | auto | intermediate | The pre-delay when pre-sync is on, from 1/64 to an eighth note. |
| `duck` | db | 0dB … 30dB | linear | 9dB | mod, auto | basic | How far the reverb is turned down while the dry sound plays, so it blooms in the gaps: 0 dB never ducks. |
| `duck_threshold` | db | -60dB … 0dB | linear | -30dB | auto | intermediate | The dry level at which the full duck applies; quieter dry sound ducks less, in proportion. |
| `duck_attack` | ms | 0.1ms … 100ms | log | 5ms | auto | advanced | How fast the reverb goes down when the dry sound starts. |
| `duck_release` | ms | 10ms … 2s | log | 300ms | auto | intermediate | How fast the reverb comes back when the dry sound stops: longer blooms more slowly. |

#### `delay_send` — Delay send (fx, ids `delay_send1`, `delay_send2`…; 16 parameters)

| Key | Unit | Range | Scale | Default | Flags | Tier | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `sync` | none | off, on | toggle | on | auto | basic | On: the delay time is beats of the song's tempo. Off: it is time, in milliseconds. |
| `time` | ms | 1ms … 2s | log | 300ms | auto | intermediate | The delay time when tempo sync is off: under 30 ms thickens, 80-150 ms is a slapback, longer is an echo. |
| `beats` | none | `sixty_fourth`, `thirty_second_triplet`, `thirty_second`, `sixteenth_triplet`, `thirty_second_dotted`, `sixteenth`, `eighth_triplet`, `sixteenth_dotted`, `eighth`, `quarter_triplet`, `eighth_dotted`, `quarter`, `half_triplet`, `quarter_dotted`, `half`, `bar_triplet`, `half_dotted`, `bar` | enum | eighth_dotted | auto | basic | The delay time when tempo sync is on, as a note division up to a bar: 1/8D is the classic bouncing echo. |
| `feedback` | percent | 0% … 100% | linear | 35% | mod, auto | basic | How much of each echo returns for another: more is more repeats; 100 % repeats for ever. |
| `ping_pong` | none | off, on | toggle | off | auto | intermediate | Bounces the echoes between the left and right channels. |
| `low_cut` | hz | 20Hz … 2kHz | log | 150Hz | mod, auto | intermediate | Removes lows from every repeat, so echoes stay off the bass; each repeat gets thinner. |
| `high_cut` | hz | 1kHz … 20kHz | log | 6kHz | mod, auto | intermediate | Removes highs from every repeat: each echo gets darker, like tape. |
| `pre_delay` | ms | 0ms … 250ms | linear | 0ms | auto | intermediate | Extra time before the first echo, when pre-sync is off: an offset on top of the delay time. |
| `pre_sync` | none | off, on | toggle | off | auto | intermediate | On: the pre-delay is a note division of the song's tempo. Off: it is milliseconds. |
| `pre_beats` | none | `sixty_fourth`, `thirty_second_triplet`, `thirty_second`, `sixteenth_triplet`, `thirty_second_dotted`, `sixteenth`, `eighth_triplet`, `sixteenth_dotted`, `eighth` | enum | thirty_second | auto | intermediate | The pre-delay when pre-sync is on, from 1/64 to an eighth note. |
| `duck` | db | 0dB … 30dB | linear | 9dB | mod, auto | basic | How far the echoes are turned down while the dry sound plays, so they come up in the gaps: 0 dB never ducks. |
| `duck_threshold` | db | -60dB … 0dB | linear | -30dB | auto | intermediate | The dry level at which the full duck applies; quieter dry sound ducks less, in proportion. |
| `duck_attack` | ms | 0.1ms … 100ms | log | 5ms | auto | advanced | How fast the echoes go down when the dry sound starts. |
| `duck_release` | ms | 10ms … 2s | log | 300ms | auto | intermediate | How fast the echoes come back when the dry sound stops: longer swells more slowly. |
| `duck_feedback` | none | off, on | toggle | off | auto | advanced | Also ducks the repeats inside the loop, so the echoes of a busy phrase pile up less. |
| `mix` | percent | 0% … 100% | linear | 100% | mod, auto | intermediate | How loud the echoes are against the dry sound, which always passes unchanged: 100 % makes the first echo as loud as the dry; 0 % is no echo at all. |

`pre_delay`, `pre_sync` and `pre_beats` are not modulatable (a time that moves every segment would restart the 20 ms crossfade; the delay's `time` is the same). `duck` is modulatable with 10 ms smoothing; the threshold and the times are automatable only.

## Measured numbers

### Comparison kit numbers (engine, `crates/enth-engine/tests/send.rs`, `the_comparison_kit_numbers`)

The kit's phrase (two phrases of four 0.2 s saw notes, C3 E3 G3 C4 a quarter second apart, a second of silence after each) at 48 kHz. The wet path is the output's mid minus the dry render's; its RMS during the notes (0.1–0.95 s and 2.1–2.95 s) and in the gaps (1.1–2.0 s and 3.1–4.0 s). The dry sound is −11.2 dBFS during the notes.

| Render | Wet during the notes | Wet in the gaps | Gaps − notes |
| --- | --- | --- | --- |
| BEFORE: `reverb` at its defaults | −19.4 dBFS | −30.9 dBFS | −11.5 dB |
| AFTER: `reverb_send` at its defaults (pre 30 ms, duck 9 dB, release 300 ms) | −28.5 dBFS | −35.8 dBFS | −7.3 dB |
| AFTER: pre 40 ms, duck 15 dB, release 400 ms | −34.5 dBFS | −39.6 dBFS | −5.1 dB |
| AFTER, bloom: wet −1 dB, duck 12 dB, release 150 ms | −26.5 dBFS | −30.2 dBFS | −3.7 dB |

At its defaults the send takes 9 dB of reverb out from under the notes; the gaps lose 5 dB too, because a 300 ms release is still recovering for much of a one-second gap. The bloom setting raises the wet to keep the gaps at the plain reverb's level (−30.2 against −30.9 dBFS) while the notes carry 7 dB less reverb. Which balance sounds right is for a listener.

### Dip and recovery (`the_wet_path_dips_during_a_burst_and_blooms_after_it`)

A one-second three-note saw chord, then silence, through `reverb_send` with the dry path off (decay 8 s, pre-delay 20 ms). With the network fed the same signal, the ducked output is the unducked one times the duck gain exactly, so the ratio per 32-frame segment is the gain:

| Duck | Release | During the burst | Within 3 dB after the dry stops | Within 1 dB |
| --- | --- | --- | --- | --- |
| 12 dB | 300 ms | −12.00 dB | 621 ms | 951 ms |
| 24 dB | 300 ms | −24.00 dB | 830 ms | 1,159 ms |
| 12 dB | 1,000 ms | −12.00 dB | 1,589 ms | 2,687 ms |

The recovery is the detector's fall from the chord's level to the threshold (about $50\,\text{ms}\cdot\ln(\text{level}/T)$, 140 ms here) plus about $\text{release}\cdot\ln(\text{duck}/1\,\text{dB})$ to within 1 dB.

### Pre-delay

The first nonzero wet sample moves by exactly the set samples: 1 ms → 48, 12.5 ms → 600, 30 ms → 1,440, 250 ms → 12,000; synced 1/16 at 140 BPM → 5,143. For `delay_send`, the echoes (where the dry sound is silent) are the pre-delay-free echoes moved by exactly `d` samples, bit for bit when `d` is a whole number of 32-frame segments and within $10^{-12}$ otherwise (the loop's state is flushed below $10^{-15}$ once per segment, so the flush lands elsewhere in the decaying filter tails).

## Idle, reset and swaps

- `reverb_send` keeps the reverb wrapper's idle logic (input and output exact zeros for a while, then a scan of the network) and also needs the pre-delay to have nothing left to send; going idle clears the line and resets the ducker, so the idle path (silent input: return at once) is exactly what the engine's skip gives. A wake-up restarts the network as the reverb does.
- `delay_send` is idle when the echo loop is idle, the line is clear and the ducker at rest; when the loop and the line are quiet the line is cleared and the ducker reset.
- An instant plan swap exchanges the network, the rings and the line in O(1); a crossfading one copies them. Both run under `assert_no_alloc` in the tests.

## Tests

- DSP (`crates/enth-dsp/src/send/tests.rs`, 10): a pre-delay of 0 is the identity (subnormals and −0 included); an impulse moves by exactly 1 to 24,000 samples; a running change crossfades over 20 ms with no step more than 1.2 times a 440 Hz sine's own; a clear line does nothing on silence; the ducker writes exactly 1 at depth 0; the dip and the recovery; the proportional depth under the threshold (−12, −6 and −1.2 dB at −6, −36 and −50 dBFS); both cores' send paths with their own input and no duck are their plain paths bit for bit (with a parameter change); a duck gain of 0 leaves the dry path alone; the delay's echoes and, with `duck_feedback`, its repeats scale as they should.
- Engine (`crates/enth-engine/tests/send.rs`, 8): the bit-for-bit equalities above through the engine; the pre-delay's first energy, free and synced; the exact echo shift; the dip and the bloom; the kit's numbers; `process` and both kinds of plan swap under `assert_no_alloc`.
- Golden cases: `reverb-send-phrase` (the kit's phrase through the defaults), `delay-send-duck` (a dotted-eighth ping-pong with a synced pre-delay, a 12 dB duck on the feedback too, and an automation that turns `pre_sync` off while echoes ring, so the line crossfades).

## Comparison kit

The patches and the performance are in [`content/kits/wid/`](../../content/kits/wid/README.md), with its README, a `make_kit.py` that writes them and a `measure.py` that prints the numbers below (lane FIX, 2026-12-15; re-measured then: the same numbers). **Nobody has listened to them yet.** From the repository root:

```sh
enth audition content/kits/wid/reverb-before.patch.json content/kits/wid/reverb-after.patch.json \
  content/kits/wid/reverb-after-bloom.patch.json --perf content/kits/wid/phrase.perf.json \
  --labels before,after,after-bloom --out kit-reverb                   # level-matched: the balance of notes and tail
enth audition content/kits/wid/reverb-before.patch.json content/kits/wid/reverb-after.patch.json \
  content/kits/wid/reverb-after-bloom.patch.json --perf content/kits/wid/phrase.perf.json \
  --labels before,after,after-bloom --side --no-match --out kit-reverb-side   # the tail alone (the saw is mono)
```

Measured on these files' own renders (`enth render`; the wet path is the mid minus a render with no effect; the same windows as above): the wet sits at −25.4 / −36.9 dBFS (notes / gaps) before, −34.5 / −41.8 after and −32.5 / −36.2 for after-bloom, against a dry −17.2 dBFS during the notes; the contrasts are the table's, −11.5, −7.3 and −3.7 dB (the kit's master is 6 dB lower than the test's). In `enth audition`'s side view (`--no-match`) the tail measures −27.3 LUFS before, −36.7 after and −33.7 after-bloom.

`--side` hears only the reverb here, since the dry saw is mono: the clearest view of where the tail sits against the notes. The `--no-match` keeps the level differences, which are the point.

## Limits and decisions

- **Hidden kinds, not parameters on `reverb` and `delay`.** The brief forbids new parameters on existing kinds (they would rehash every patch with one and shift S2a's bank slots), so each send is its own kind whose table starts with its effect's.
- **No send around an arbitrary effect.** Only the reverb and the delay have one; a chorus or phaser send would follow the same pattern (a `process_send` in its core).
- **The ducker's key is this module's input**, which is the dry signal only when the send sits first after the voices or after effects that should count as dry. A send after another reverb hears that reverb as dry.
- **`reverb_send` has no `mix`**, like the `reverb` it copies (a v1 kind older than catalogue rule 4): its `dry` and `wet` set the balance, and `dry` −60 dB with `wet` 0 dB is a fully wet return. `delay_send` keeps the delay's `mix`, last.
- **The pre-delay line is 500 ms**, so `pre_beats` stops at an eighth note (500 ms at 60 BPM; longer clamps).
- **The detector's fall is fixed at 50 ms**, not a parameter; the release the user sets comes after it.
- **The defaults lose some tail in short gaps** (the table above): a listener may prefer a shorter default release, or a default wet a little higher than the reverb's. Left at the research's values (release 300 ms) until someone has listened.

## Sources

- Bitwig Studio user guide, Delay+ (its Ducking lowers the feedback and the wet gain together): the `duck_feedback` idea, as quoted in the research report; no code.
- `_local/research/2026-12-14-18-stereo-space-and-effects.md` §3 (not published; send design, typical pre-delays and ducking times).
