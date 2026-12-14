# Benchmarks and measurement protocol

**Measure what users feel, not just averages.** A plugin that averages 1% CPU but occasionally takes 3 ms on the audio thread causes dropouts; an editor that idles at 0% but leaks 2 MB per open/close bloats a long session. This doc defines what we measure, how, and the pass/fail thresholds.

Three areas: the **UI stack** (decided in Phase 0), the **engine** (tracked forever), and the **agent loop** (from Phase 1).

## Two tiers of GUI measurement

2026-10-19: the NVIDIA 595-series X driver crashed Xorg (and the DAW with it) after short-lived X clients ran on the real display. That matches a known driver bug that plugin editors, which open and close windows constantly, would trigger. So GUI measurements come in two tiers, and agents run only the first.

| Tier | Where | Who | What it measures |
| --- | --- | --- | --- |
| Automated | Xvfb + Mesa software rendering (`xvfb-run`), headless REAPER, the test host | Agents, CI | CPU, wake-ups, PSS, leaks, threads, open time, keyboard, in-host HiDPI, screenshots |
| Owner-attended | The real display and the real GPU, work saved, ≥ 10 s between launches | The owner | Frame pacing, GPU %, VRAM, first-open behaviour, crash exposure, behaviour under the real window manager |

Never automate rapid editor open/close on the real NVIDIA display.

## What to watch beyond CPU, GPU, RAM and startup

| Dimension | Why it matters | Metric |
| --- | --- | --- |
| Worst-case audio block time | Dropouts come from spikes, not averages | p99 and p99.9 `process()` time vs the block deadline, under real-time priority (max is information; [Real-time measurement](#real-time-measurement-p1b)) |
| Dropouts (xruns) while the GUI is busy | A UI that steals CPU or locks causes clicks | xrun count over 10 min with editors animating, attributed by an editor-open vs editor-closed A/B (never read as an absolute zero) |
| Cost with the editor **closed** | Most instances in a project are closed | GUI-thread CPU ≈ 0, no timers |
| Cost when **occluded or minimised** | Hidden editors shouldn't keep drawing | CPU ≤ idle value, ideally 0 |
| Memory per instance (PSS, not RSS) | RSS double-counts shared libraries | Marginal PSS per instance, closed and open |
| Scaling | Fixed per-instance costs multiply | 1 / 10 / 50 instances |
| Leaks | Long sessions open editors hundreds of times | PSS growth and thread count after 200 open/close cycles, against a host-only baseline (REAPER's own ReaEQ is flat) |
| Frame time and jank | Dragging a knob must feel instant | CPU time per frame p50/p99; achieved fps vs requested (baseview caps near 30 fps); frames > 50 ms |
| Wake-ups per second | An idle editor should sleep | `pidstat -w` on the GUI thread, open and idle (egui-baseview polls at 64/s today) |
| First-open reliability | A blank first open ruins trust (nice-plug #95) | Editor draws within 1 s on 20 of 20 opens, on the real display |
| Knob → sound latency | Feel | Time from param event to the first audio block reflecting it |
| Automation → UI latency | Knobs must follow host automation | UI lag behind a host ramp |
| Scope/meter throughput | Visual feedback for learning | Updates/s delivered without drops |
| Power on battery | Laptops | Watts in each state |
| Editor open time | Feel | `gui.create` → first presented frame |
| Plugin scan / load time | Hosts scan many plugins | Load without GUI |
| Install footprint and runtime dependencies | e.g. a WebView depends on the system's WebKitGTK | Bundle size; system libraries required |
| Host integration | Many bugs live here | Checklist below |
| Accessibility | Inclusion | Screen reader (Orca) and keyboard-only use |

## The reference panel (identical in every UI arm)

- 64 knobs bound to real host parameters, with value labels.
- A modulation-matrix list of 16 rows.
- 3 draggable module cards in a lane (drag to reorder).
- A modulation ring animating on 8 knobs (driven by an LFO's value from the audio thread).
- 2 scopes: an oscilloscope (2048 samples) and a 512-bin spectrum, fed from the audio thread through a lock-free ring at 60 Hz, drawn at ≤ 30 fps while baseview 0.4.1 caps near 30 fps.
- A lesson pane: ~1,500 words with headings, bold text, one image and a scrolling list.
- Window 1100×768 logical pixels; test at scale 1.0 and 2.0.

**Repaint gating (egui):** repaint only on input, on a parameter change, or when a *visible* scope has new data; stop entirely when the editor is closed. Scopes ask for the next frame after `1 / motion.scope_hz` = 1/60 s, only while visible and fed: under baseview 0.4.1 a 60 Hz request gives about 30 fps (28.6–29.6 measured), and a 1/30 s request lands on about 20 fps (19.5), so the token stays at 60 until baseview's pacing changes ([spikes/ui.md](spikes/ui.md)). **2026-10-20 (P1b lane INT):** the product editor (lane ED2) asks for every live frame at `motion.animated_hz`, 1/30 s, the scope included; `motion.scope_hz` is not used by it. Its exact-delay tests check 0 frames idle and 33.33 ms while data changes; what baseview makes of that on the real display (about 20 fps by the Phase 0 measurement) is an open check for owner build 1 ([phase-1b.md](phase-1b.md#open-checks)). **2026-10-20 (R1/S1 lane AM):** the editor now asks for live frames at `motion.scope_hz`, 1/60 s (the exact-delay tests expect 16.67 ms), which gave about 30 fps under baseview 0.4.1 in Phase 0; the plugin's `editor-counts` feature counts the frames really drawn and the live frame rate (`live_fps`) for owner check 1.3 ([plugin.md](plugin.md#leak-gates)). Its editor frame cost is in [editor.md](editor.md#frame-cost): the worst case is 9.58 M of the proposed 10 M. Measured 2026-10-19 under Xvfb: 0 frames while idle, about 26 frames/s while host automation plays (research 02) and 28.6–29.6 fps with a chord playing in the reference panel. Name the GUI thread (`prctl(PR_SET_NAME)` inside `build()`) and log `CLOCK_THREAD_CPUTIME_ID` per window of frames, to attribute CPU per editor.

## Procedure

1. **Automated tier.** Headless REAPER under Xvfb (Dummy Audio, driven by `cargo xtask reaper-test`-style Lua scripts), 48 kHz, 64-sample buffer, 8 instances each playing a held chord. Editor states: closed → open idle → open animating (→ covered → minimised, owner tier only: under Xvfb a covering window does not stop drawing, because there is no compositor). 120 s per state. The REAPER copy used for automation is a throwaway, never your own config.
2. Repeat with 1, 10 and 50 instances (editors closed), then 10 editors open. Scaling to 50 instances and watts move to S1.
3. In `tools/test-host` (clack-host): 200 scripted open/close cycles (`enth-test-host editor-cycles`, Xvfb only; it refuses a real display), with threads and PSS recorded per cycle against a no-editor baseline; editor open time; knob → sound latency; process-time distribution. For leak attribution use `valgrind --leak-check=full` (about 100 s for 6 cycles): heaptrack segfaults as soon as the plugin opens a window, and REAPER crashes under it ([spikes/test-host.md](spikes/test-host.md)).
4. Repeat a subset in a second host: Carla (VST3 only; the plugin's VST3 build). CLAP poly-mod needs Bitwig (trial). Ardour hosts VST3 only.
5. Run the host-integration checklist.
6. **Owner-attended tier.** On the real display, with work saved: first-open reliability (20 opens in REAPER), idle and animating cost on the real GPU (`nvidia-smi pmon -s um -d 1`, accounting for the compositor's own GPU and CPU use), covered and minimised, glow against wgpu, and the same again with `prime-select on-demand` if the X driver crashes.

### Tools (Linux)

```bash
xvfb-run -a -s "-screen 0 1920x1080x24" <command that opens a window>   # all automated GUI work
pidstat -t -p "$(pidof reaper)" 1 120 > cpu.txt                 # per-thread CPU (add -w for wake-ups)
smem -P reaper -c "pid pss uss" ; cat /proc/<pid>/smaps_rollup   # PSS / USS
nvidia-smi dmon -s um -d 1                                       # GPU SM % and memory
perf stat -e task-clock,context-switches -p <pid> -- sleep 60    # overall cost; blocked while kernel.perf_event_paranoid is 4
perf record -g -p <pid> -- sleep 30                              # where the GUI spends time; same limit
valgrind --tool=callgrind <engine bench>                         # instruction counts: load-independent
heaptrack <test-host> …                                          # allocations / leaks
sudo powertop                                                    # watts on battery
clap-validator validate ~/.clap/enth.clap                        # correctness
```

REAPER's *Performance Meter* (View menu) shows real-time CPU and xruns per track.

## UI thresholds

The thresholds are the Phase 0 defaults; lane Z filled in the measured values and the G0 status on 2026-10-19 (lane U2's measurements were made by lanes U1 and H: [spikes/ui.md](spikes/ui.md), [spikes/test-host.md](spikes/test-host.md)). The tier column says who measures: **A** automated (Xvfb), **O** owner-attended (real GPU). Automated numbers ran under Xvfb with Mesa software rendering on a shared, loaded laptop: frame counts, idle behaviour, CPU before the GPU, threads and leaks transfer to a real GPU; drawing cost and memory under llvmpipe don't. Status is *passed*, *pending owner* or *failed*.

| Metric | Pass | Tier | Measured, Phase 0 | G0 status |
| --- | --- | --- | --- | --- |
| Extra xruns attributable to the GUI (10 min, 8 instances, 64-sample buffer), by editor-open vs editor-closed A/B | 0 | A, O | Not measured: Dummy Audio only, no 8-instance run | Pending owner (real audio device) |
| Real-time CPU increase from opening an editor | < 1% | A | Idle: none measurable (REAPER 7.7–9.9 % with the editor open, 7.9–9.9 % never opened). Animating: dominated by llvmpipe under Xvfb | Passed when idle; animating pending owner |
| GUI CPU, editor closed | ≈ 0% (no timers) | A | 0: no GUI thread exists while closed | Passed |
| GUI CPU, open and idle | < 1% of one core per editor; report wake-ups/s | A | 0.05–0.19 %, 0 frames in 22 s (6 runs); 64 wake-ups/s (egui-baseview's notifier poll) | Passed |
| GUI CPU, open and animating (scopes ≤ 30 fps) | < 5% of one core per editor (borderline at 20–30 fps: about 3.5–6%) | A, O | CPU before the GPU: 1.16–1.41 ms per frame, 3.5–4.2 % at 30 fps (headless). Under Xvfb 24–31 %, which is software GL | Pending owner (real GPU); the CPU side passes |
| GUI CPU, occluded or minimised | ≤ idle (gate only on "closed" until the owner has checked a real window manager) | O | Not measured (no compositor under Xvfb); the panel schedules nothing when egui reports it minimised or occluded | Pending owner |
| CPU time per frame p99 | < 16.7 ms; no frame > 50 ms during a knob drag; achieved fps reported | A | Headless p99 1.12–2.30 ms, max 4.90 ms (scale 1 and 2); `ui()` p50 0.55–0.67 ms in REAPER; 6.69 M / 7.64 M instructions per idle / animating frame (callgrind); 28.6–29.6 fps achieved for 60 requested | Passed |
| Marginal PSS per open editor | < 30 MB | A | +71 MB under Xvfb, almost all Mesa's llvmpipe | Pending owner (real GPU); the Xvfb figure is not a GPU number |
| Marginal PSS per closed instance (above DSP state) | < 5 MB | A | ≤ 3.2 MB: the whole test-host process with the plugin loaded and playing, editor never opened | Passed |
| PSS growth after 200 open/close cycles | No growth beyond the host-only baseline; threads constant. The unfixed baseview leak is ≈70–160 KB per cycle, so the strict "< 2 MB" is a goal once it is fixed upstream | A | Editor minus baseline **76.9 KB per cycle** (≈15 MB per 200; baseline 0.2 KB). About 61 KB of it is one xkb keymap baseview 0.4.1 never frees; with that one line fixed, **16.1 KB per cycle** (≈3.2 MB per 200). Threads 3 closed and 30 open, constant over 200 cycles | **Failed** (baseview, fix drafted for upstream); threads passed |
| Editor open time | < 150 ms warm, < 400 ms cold | A, O | Test host, create → show: median 53.1 ms, p95 69 ms, max 87 ms (release; debug median 70.6 ms, max 131 ms). REAPER, `build()` → first frame: 44–67 ms | Passed (A); real display pending owner |
| First open | Draws within 1 s on 20 of 20 opens | O | Under Xvfb: 200 of 200 in the test host; 22 of 22 in REAPER (research 02) | Pending owner |
| GPU per open editor | < 5% SM, < 100 MB VRAM | O | Not measured | Pending owner |
| Knob → sound latency | ≤ 1 audio block + 1 frame | A | Not measured | Not measured; owned by lane TH in P1b (test host, [phase-1b.md](phase-1b.md)) |
| Host-integration checklist | All pass in REAPER and one other Linux host (Carla, VST3) | A, O | REAPER under Xvfb: open, close and reopen without a crash; typing into a field works; at scale 2 REAPER clips the editor (baseview #359); Space no longer reaches the transport after a click in the editor. Carla: editor not tried | **Failed** (HiDPI and Space, both baseview); the rest pending owner |

2026-10-19 (P1b research): a prototype of the generated editor (cards, knobs and segmented controls built from `ParamSpec`s, no macro bar, matrix or spectrum yet) costs 4.55 M instructions for an idle frame and 4.90 M for an animating one, against the spike panel's 6.69 M and 7.64 M; the real editor should land near 7–8 M. With the vendored baseview's xkb fix, the leak gate is at most 26 KB per open/close cycle (16.1 KB measured plus 10 of margin; stock baseview would need 87 KB). See the [ADR-0002 note](adr/0002-ui-toolkit.md#note--2026-10-19-p1b-research-layout-as-data-stable-ids-keyboard-focus).

### Host-integration checklist

- [ ] Opens, closes and reopens without crashing or leaking
- [ ] Resizes (host-driven and plugin-driven); correct at HiDPI scale 2.0, tested **in the host** with `Xft.dpi: 192` on the root window (REAPER currently sizes its FX window for scale 1 while baseview draws at scale 2, so the editor is clipped)
- [ ] Keyboard, three separate checks: typing into a value field works (passes today); spacebar still reaches the host for transport after clicking an empty editor area (fails today under Xvfb: clicking the editor moves keys to the plugin); focus returns to the host after clicking the host. Expect the focus items to fail until baseview's focus policy is fixed, and log them rather than treating them as surprises
- [ ] Copy/paste in text fields
- [ ] Drag-and-drop inside the editor
- [ ] Tooltips and context menus appear in the right place
- [ ] Mouse wheel and fine-drag (Shift) on knobs
- [ ] Host automation moves the knobs; knob moves record as automation
- [ ] Works when the host runs the plugin bridged/sandboxed (REAPER option)

## Decision rules for the UI toolkit (Gate G0)

2026-10-19: there is one arm, **egui rendered with glow**. vizia is stale and iced spins a core while idle, so neither is built; the WebView arm is cut ([ADR-0002](adr/0002-ui-toolkit.md)).

1. Reject egui (and open a new research session, rather than keep a second toolkit warm) if it causes GUI-attributable xruns, a crash or hang in REAPER, or fails the PSS or CPU thresholds after reasonable tuning.
2. Keep **glow** unless the owner-attended real-GPU run shows wgpu clearly better on open time, fps and VRAM. wgpu creates a device per editor and adds 16–21 MB of PSS under software rendering.
3. If the real-GPU first-open test fails, or the NVIDIA crash recurs with plugin editors, decide about a CPU-rendered fallback (softbuffer or tiny-skia) before accepting the toolkit.

Applied at G0 (2026-10-19): rule 1 did not trigger. There was no GUI-caused crash or hang in REAPER, and the CPU thresholds pass on the CPU side; the PSS growth fails only through baseview's keymap leak, which sits below egui and every other toolkit on baseview. Rules 2 and 3 wait for the owner's real-GPU run ([spikes/owner-checklist.md](spikes/owner-checklist.md), B2, C1 and D3). ADR-0002 is accepted on that basis, with the reopen conditions listed there.

## Engine benchmarks (tracked from Phase 1, in CI)

**The CPU budget per module kind and per reference patch** (instructions per frame and per voice-sample at 16 voices, regenerated by `cargo xtask cost`) is in [dsp/cost.md](dsp/cost.md) (lane SAF, 2026-12-14).

The measured column is the Phase 0 engine spike (`spikes/spike-engine`, [spikes/engine.md](spikes/engine.md)): 2 s renders at 48 kHz, block 64, one core, release, timings at load 6–10 (read wall-clock as ±20 %; instruction counts are exact).

| Metric | Tool | Target | Measured, Phase 0 |
| --- | --- | --- | --- |
| Offline render speed | `enth bench`, `hyperfine` | G0 floor ≥ 100× realtime per core (met). From P1: ≥ 1,000× for the 1-voice template and ≥ 100× for an 8-voice P1-like patch, on the scalar path; G1 adds the 16-voice budget ([roadmap](roadmap.md#p1--minimal-synth--cli-v0-46-weeks)). Report min and median with the load average | 1 voice: 1,993× best, 1,783× median (wasmtime 1,357×). 16 voices: 129× / 122× scalar, 245× / 213× f32x8. 8-voice P1-like with reverb: 152× / 149× scalar, 231× / 217× f32x8 |
| CPU per voice at 48 kHz | **Instruction counts** (callgrind, gungraun), per module | Regression gate: an absolute `hard_limits` budget per benchmark (measured + 10 %) that fails the run when exceeded; it needs no stored baseline, so it works in CI. Re-measure budgets with the golden hashes after a toolchain, `libm` or `wide` bump. Criterion and wall-clock time are information only: with no code change Criterion reported two false "improvements" (−13%, −36%) under load | Per 2 s render (budget in brackets): 1 voice 8.15 M (9.0 M); 16 voices scalar 122.4 M (135 M), f32x4 65.1 M (72 M), f32x8 62.9 M (69.5 M); P1-like 8 voices scalar 112.4 M (124 M), f32x8 62.3 M (69 M). That is 80–85 instructions per sample and voice for the simple voice, 146 for the P1-like one. Passes locally and on GitHub's ubuntu-24.04 runner |
| Subnormals | A deterministic test: render a 40 s release tail and count subnormal values | 0. Instruction counts under-report the denormal penalty (4.1× more instructions against 33.5× more wall time in the spike), so this test is half of the gate | 0 subnormal output samples and state values over 40 s tails (scalar and lanes, 12 random patches). Negative control without flushing: 203,962 subnormal samples, voices never end |
| p99 and p99.9 `process()` time at 64 samples | test host `process-stats`, under rtkit `SCHED_RR` | p99 and p99.9 < 25% of the block deadline (333 µs of 1.33 ms at 48 kHz); max is information | Engine only, 2026-10-19 ([details](#real-time-measurement-p1b)): p99 125–146 µs, p99.9 166–186 µs (12–14 %). Plugin, release bundle, 2026-10-20 ([lane RT](#lane-rt-the-plugin-measured-2026-10-20)): p99 112–123 µs, p99.9 125–134 µs (8–10 %), at load 2–6. G2, S2a's reference patch (4 voices), 2026-10-27 ([the G2 row](#the-g2-row-s2a-lane-g2b-2026-10-27)): p99 308–387 µs (23–29 %) at load 4–21, 2.1–2.2× G1's in the same passes (148–176 µs), about 18–19 % scaled to a quiet machine; the 8-voice stress case 468–642 µs (35–48 %) |
| Plan swap time | test host `process-stats` | Swap-block p99 < 25% of the deadline with a structural edit every 250 ms; compile off the audio thread | Engine only, 2026-10-19: with the state copy, instant-swap block p99 797 µs (max 997 µs, 75 %); with the move, p99 139 µs (max 149 µs). A crossfading swap still copies (p99 1,052 µs). Compiling the G1 patch takes about 0.9 ms on the main thread. Plugin, 2026-10-20 ([lane RT](#lane-rt-the-plugin-measured-2026-10-20)): instant-swap block p99 107–148 µs, crossfade blocks p99 180 µs, the crossfading swap block p99 337–339 µs (max 521 µs, reported); gungraun budgets in `benches/swap.rs`. G2 reference ([the G2 row](#the-g2-row-s2a-lane-g2b-2026-10-27)), at load 4–21: instant-swap block p99 387–699 µs, crossfading swap block p99 727–1,472 µs (G1 579–979 µs in the same passes; the 8-voice stress case 1,273–1,423 µs, 95–107 % of the deadline); gungraun budgets in `benches/g2.rs` |
| Allocations on the audio thread | `assert_no_alloc` in engine tests (debug builds only); nice-plug's `assert_process_allocs` in plugin debug builds | 0 | 0: `assert_no_alloc` around every `process()` block (scalar, x4, x8; 16 random patches), negative control caught; clap-validator's process tests pass with `assert_process_allocs` on |
| Real-time safety | RTSan, one nightly run (nightly Rust; the runtime ships in rust-std) | No findings. It catches `malloc` but misses an uncontended `std::sync::Mutex`, so `enth-engine` also has no `Mutex` or `RwLock` | One manual run (rustc 1.101.0-nightly 2026-10-17): no findings; an injected allocation is reported, an uncontended `Mutex` is not |
| Determinism | golden tests in CI | Hashes identical across platforms, wasm engines and build flags (Linux, wasm32 under wasmtime and node, Windows; aarch64 if runners exist); a feature summary with tolerances is only the diagnostic when a hash differs | 1,010 hashes identical on Linux x86-64, Windows x86-64 (CI) and `wasm32-wasip1` under wasmtime (with and without simd128), across debug, release, `target-cpu=native`, FMA, LTO, lanes and FTZ/DAZ. aarch64: manual CI job only. node/V8 not re-run (research 03 ran it on an earlier engine) |

## Real-time measurement (P1b)

2026-10-19, from the P1b research (report 03). The numbers are engine-only (`enth-engine` standing in for the plugin; there is no `enth-plugin` yet): paced 64-frame blocks at 48 kHz, one G1 instance, on this laptop at a **load average of 7 to 26** because other builds were running, so wall-clock numbers are upper bounds. Re-run the G1 numbers on a quiet machine before the gate, with the environment snapshot recorded. Lane RT did that with the plugin on 2026-10-20, at load 1.5–7: [the results](#lane-rt-the-plugin-measured-2026-10-20).

### Real-time priority first

A normal-priority thread measures the scheduler, not the plugin. One G1 instance, 64 frames, 60 s, paced:

| Thread | Deadline misses (of 45,000 blocks) | p99.9 `process()` | Wake-up lateness, max |
| --- | --- | --- | --- |
| `SCHED_OTHER` | 980–2,299 (2–5 %) | 179–663 µs | up to 95 ms |
| `SCHED_RR` 10, via rtkit | **3** | **166–185 µs** (12–14 % of the 1,333 µs deadline) | 1.5–1.9 ms |

The engine's own CPU time is the same in both, 152–187 µs at p99.9. The misses were scheduler noise, not plugin CPU.

- **No `ulimit -r` is needed.** rtkit already grants this user `SCHED_RR` up to priority 20. Lower `RLIMIT_RTTIME` to at most 200 ms, call `org.freedesktop.RealtimeKit1.MakeThreadRealtimeWithPID`, and the thread becomes `SCHED_RR|SCHED_RESET_ON_FORK`. A runaway RR thread is then killed by the limit instead of freezing the desktop (16 G1 instances on one thread were killed this way). rtkit allows 25 real-time threads per user and PipeWire already holds four, so test runs use few threads. `SCHED_FIFO` would need a system change and is not needed.
- **Pinning without isolation makes `SCHED_OTHER` worse** (2,299 misses). Use RR without pinning, or RR pinned for slightly tighter tails.
- **Max is not a gate.** Max under RR (1.1–1.4 ms) is a property of this laptop: interrupts, SMIs and frequency changes charged to the thread, because `IRQ_TIME_ACCOUNTING` is off. Report max, p99.99, lateness, misses and max(wall − cpu) as information.

### The G1 row

The `process()` row of Gate G1 ([roadmap.md](roadmap.md#p1--minimal-synth--cli-v0-46-weeks)) is measured like this:

- **Conditions:** the real `enth-plugin` release bundle; the G1 patch with a held 16-note chord; 64 frames at 48 kHz; `enth-test-host process-stats` with rtkit RR 10; one instance; 120 s after a 10 s warm-up; the environment snapshot recorded (load, governor, quantum, kernel, preempt mode).
- **Pass:** p99 under 25 % of the deadline (333 µs) **and** p99.9 under 25 %. With a structural edit every 250 ms, the p99 of instant-swap blocks and of the blocks during a crossfade is under 25 % too.
- **Today** (the engine standing in): steady p99 125–146 µs and p99.9 166–186 µs pass. Swap blocks on main fail (below).
- **The plugin, 2026-10-20 (lane RT):** every gated condition passes ([below](#lane-rt-the-plugin-measured-2026-10-20)); the guards are `benches/swap.rs` and the move test.
- **Guards that need no wall clock**, because wall-clock time is information only: a test that an instant swap moves the state (the new plan's reverb buffers are the old plan's), and gungraun budgets for three spiky blocks (an instant swap, a crossfade, 16 note-ons). Instruction counts under-state a memory copy, so the move test, not the budgets, guards against a copy.

### The plan swap

The cause is memory bandwidth, not page faults (0 in the swap block): the reverb's six delay rings are 1.6 MB, and copying them takes 148–249 µs alone, 2–4× more when paced because caches are cold after a sleep and the cores clock down. A normal block costs 57–93 µs. Paced under RR with a plan sent every 250 ms (30 s each):

| Swap | Swap block, copy (main) | Swap block, with the move (prototype) |
| --- | --- | --- |
| Instant (nothing added or removed) | p50 328, p99 797, **max 997 µs** (75 % of the deadline) | p50 103, p99 139, **max 149 µs** |
| Crossfading (a module added or removed) | p50 354, p99 1,052, **max 1,057 µs** (79 %); crossfade blocks p50 174, max 294 µs | Unchanged: both plans run, so the copy stays |

P1b adopts the move ([design.md §3](design.md#3-engine-and-real-time-safety)). A prototype that blends the two voice sums before one effect chain would bring the crossfading swap to p99 189, max 195 µs, but it changes the crossfade definition; it is not adopted now ([phase-1b.md](phase-1b.md#open-checks)). Compiling the G1 patch on the main thread takes about 0.9 ms (p50; the reverb's preparation dominates), which is fine.

### Multiple instances

One G1 instance costs about 100 µs per 64-frame block when paced, about 7.5 % of a core. That is 1.5–1.8× the offline figure of 4.3 % (taken at load 7), because of cold caches and frequency scaling. Each thread below has its own independent timer, unlike REAPER's synchronised worker pool.

| Instances × threads (RR) | Callback p50 | Max | Misses |
| --- | --- | --- | --- |
| 8 × 1 | 788 µs (59 % of the deadline) | 1,214 µs (91 %) | 0 in 30 s |
| 16 × 1 | — | — | Cannot keep up: killed by the `RLIMIT_RTTIME` limit |
| 16 × 4 | 423–426 µs | 600–931 µs | 0–1 per thread |

Eight instances fit on one thread. Sixteen need several threads, which hosts provide. Information gate: 16 instances on 4 RR threads, each thread's p99 under 50 % (measured 472–477 µs, 35–36 %). With 8 RT threads, some saw wake-ups 10–35 ms late (cause not isolated).

### In a host, and xruns

- **REAPER's anticipative FX.** `process()` runs on anticipative-FX worker threads unless the track sets `I_PERFFLAGS` bit 2 (`SetMediaTrackInfo_Value(tr, "I_PERFFLAGS", 2)`), so it is not on the device deadline. Xrun checks set that flag. REAPER exposes no per-call plugin timing, so the plugin measures itself: an `rt-stats` cargo feature, off by default, with a fixed log-bucketed atomic histogram of `process()` wall time, dumped as JSON at `deactivate()` on the main thread. The same histogram works in REAPER, Carla, Bitwig and the test host.
- **A private PipeWire daemon for agents:** no hardware, quantum 64, its own socket, and `rtportal.enabled = false`; `pw-jack -r` then gives a silent 64-frame JACK graph without touching the owner's PipeWire. Without that setting, PipeWire 1.0.5's `module-rt` silently fails through xdg-desktop-portal on this machine and the thread stays `SCHED_OTHER`. Its Dummy-Driver overruns raise no JACK xrun callbacks: count them with `pw-top -b` (ERR) and cycles completed against expected.
- **Headless REAPER over JACK did not connect**, so a REAPER xrun test stays owner-attended. The owner's PipeWire config forces min-quantum 1024; `pw-metadata -n settings 0 clock.force-quantum 64` bypasses the config's limits (documented), and `clock.force-quantum 0` puts it back.
- **Editor against audio, under Xvfb** (llvmpipe is a worst-case CPU competitor). With an RR audio thread, opening an animating 1100×768 editor made no measurable difference: 0 and 2 misses closed, 4 and 3 open, per 45,000 blocks. With `SCHED_OTHER` the misses roughly doubled (1,024–1,146 closed, 1,947–2,114 open, per 22,500). So GUI-caused xruns come from the scheduling class, from locks shared with the audio thread and from GPU-driver latency, not from editor CPU as such. Only the last needs the real GPU, which is the owner tier. At 2–4 misses a minute a 60 s A/B cannot resolve a difference: use interleaved runs of 10 minutes.
- **Allocation checks.** `assert_process_allocs` wraps nice-plug's whole process wrapper in debug builds only, so keep it on for debug bundles under the test host and clap-validator. An RTSan-built test host (nightly, date pinned, linked with `--export-dynamic`) that wraps the plugin call in `__rtsan_realtime_enter` and `__rtsan_realtime_exit` catches `malloc` in a plain stable-built plugin. It misses an uncontended `std::sync::Mutex` and a `thread::sleep`, and the entry symbol is internal, not part of Clang's public API. R1/S1 lane INT built it: `cargo xtask rtsan` ([plugin.md](plugin.md#realtimesanitizer-lane-int-r1s1)), with the plugin built under RTSan too (`--cfg enth_rtsan` marks its `process()`), ten scenarios and a positive control.

### Lane RT: the plugin, measured (2026-10-20)

**Conditions.** The coordinator's release bundle of main `0f4f29d`, and the same build with `--features rt-stats` for the plugin's own share. The G1 patch (`tools/test-host/golden/enth-plugin.g1.patch.json`, which is `Patch::to_json()` of `crates/enth-engine/benches/common/g1.rs`) holds the 16-note chord. 64 frames at 48 kHz. `enth-test-host process-stats --require-rt`: rtkit RR 10, `RLIMIT_RTTIME` 200 ms, not pinned. Steady runs last 120 s after a 10 s warm-up; swap runs 120 s; flood and multi-instance runs 60 s. Every run held `flock -x /tmp/enth-quiet.lock`, so no lane built meanwhile.

**Environment.** i7-9750H, kernel 7.0.0-38 `PREEMPT_DYNAMIC`, governor `powersave` (EPP `balance_performance`), 10–11 GB of swap in use. PipeWire's quantum is 2048, which does not matter here: the test host drives its own timer. The load average was 1.5–7, because the owner's other work ran at times (a pytest at 240–500 % CPU early on). The raw JSON reports, with the environment snapshot and the load at the start and end of each run, are in `~/code/enth-scratch/p1b/rt/runs/`.

| Condition | Measured | Limit | Result | Load |
| --- | --- | --- | --- | --- |
| `process()` p99, steady | 112.5–123.3 µs, median 116.4 (3 runs; 8.4–9.2 %) | < 333 µs | **Pass** | 2.1–5.6 |
| `process()` p99.9, steady | 125.1–133.6 µs, median 128.7 (9.4–10.0 %) | < 333 µs | **Pass** | 2.1–5.6 |
| `process()` max, steady | 179–1,336 µs | information | — | 2.1–5.6 |
| Instant-swap block p99, an edit every 250 ms (480 swaps a run) | 106.7 and 147.9 µs (max 133 and 166) | < 333 µs | **Pass** | 1.5–4.9 |
| Crossfade blocks p99 | 180.5 and 179.7 µs (max 216 and 197) | < 333 µs | **Pass** | 1.7–2.1 |
| Crossfading swap block p99 | 336.6 and 339.2 µs (25.2–25.4 %); p50 220–225, max 484–521 | reported, not gated | At the line | 1.7–2.1 |
| 8 instances on 1 thread: callback p50 and max | p50 388–454 µs (29–34 %); max 1,243–2,778 µs (93–208 %) | information (research: 59 % and 91 %) | — | 2.1–4.1 |
| 16 instances on 4 threads: each thread's callback p99 | 353–397 µs (26.5–29.8 %) | < 50 % (information) | **Pass** | 2.0–4.1 |

**The plugin's own share.** Three rt-stats runs were interleaved with the three plain ones.

- The plugin's histogram (`process_block`, nice-plug's wrapper excluded) read p50 49.2–55.3, p99 81.9–118.8 and p99.9 114.7–131.1 µs.
- The host's view of the same calls read p50 48.1–56.6, p99 79.5–119.6 and p99.9 109.5–133.2 µs. The histogram's percentiles are bucket upper edges, up to 6.25 % high.
- The two agree within the histogram's resolution (about 3 µs at 50 µs), so the whole call is the plugin's work; the plugin's histogram also counts the 10 s warm-up. The spread between runs (p99 79.5–123.3 µs over six steady runs, either bundle) comes from the laptop (frequency, caches, other work), not from the feature.
- Callgrind agrees. For a 64-frame G1 block, nice-plug's `Wrapper::process` runs 405,798 instructions, 401,599 of them in `Engine::process`. The shell's own 4,199 (1.0 %) are the ledger's sweep (2,655), the host-value pass (572) and nice-plug (about 600).
- A silent G1 instance with the editor closed costs 7,576 instructions per block in all. The telemetry tap is off while the editor is closed, so ED2's quiet rule is not in these numbers.

**Max and misses.** Every steady run had a max of 0.18–1.7 ms and 2–14 deadline misses per 90,000 blocks, with wake-up lateness up to 2.5 ms. That is this laptop's noise, as research 03 found: max(wall − cpu) reached 200 µs, and the CPU time charged to the thread includes interrupts.

**Swaps** (`--swap-state`). The host's main thread loads the G1 state and a variant alternately every 250 ms: `g1-value` (osc1's level changed) gives an instant swap, `g1-lfo3` (an unrouted voice LFO added) a crossfading one.

- `state.load` takes p50 380–470 µs and p99 0.7–1.0 ms on the main thread (parse, compile, send).
- The host cannot see the swap, so the swap block is taken as the largest block of each load's window: an upper bound for the instant swap.
- The per-offset profile shows the crossfade's shape plainly. p50 at offsets −1 to +4 is 55, 225, 105, 102, 105 and 53 µs: one tall block and three raised ones.
- Against research 03's engine-only paced numbers at load 13–17: the instant-swap block p99 went from 797 to 107–148 µs (the move, E+); the crossfading swap block from 1,052 to 337–339 µs (it still copies; the load is lower); crossfade blocks from p50 174 to 100–104 µs.

**The pre-effects crossfade: do not reopen it for P1b.**

- The crossfading swap block is the one block that reaches 25 %: p99 337–339 µs (25.2–25.4 %) and max 484–521 µs (36–39 %), on a quiet machine.
- It happens once per edit that adds or removes a module while a reverb survives.
- It costs a single instance no deadline: the two crossfade runs had 2 and 5 misses, as many as steady runs.
- It is memory bandwidth, so it grows with memory contention: research 03 measured up to 1,057 µs at load 13–17.
- Keep it reported, and reopen the pre-effects crossfade (or effect state held outside plans) when any of these happens:
  - a second large-state effect lands (S2: a delay or a chorus adds its own copy to the same block);
  - the host-level xrun check attributes an xrun to an edit;
  - `benches/swap.rs`'s `crossfade_swap` budget has to grow.
- **S2a lane MOD, 2026-10-27: the chorus is not that second effect.** It copies 32 KiB at a crossfading swap (64 KiB at 96 kHz, 128 KiB at 192 kHz; the phaser 128 bytes), and the copy measured alone is 1 µs warm and at most 15 µs at p99 cold at 48 kHz, against the reverb's 221–452 µs. With both effects in the G1 chain the plugin's crossfading swap block moved by no more than the run-to-run spread (median p99 1,086 µs against 1,049 µs without, on a machine at load 3–14 where the unchanged G1 patch itself read 919–1,150 µs). The `delay` lane's rings are the next candidate; the figures and the method are in [dsp/chorus.md](dsp/chorus.md#memory-and-the-plan-swap).

**Event floods** (`--flood N`). One flood every 250 ms for 60 s, at load 4–7. Each flood block also presses the chord again (16 note-ons).

| Note events in one block | Flood block p50 / p99 / max | Next block p50 / p99 | Misses (of 45,000 blocks) |
| --- | --- | --- | --- |
| 1,000 | 330 / 626 / 640 µs | 248 / 483 µs | 1 |
| 2,000 | 554 / 1,047 / 1,069 µs | 372 / 679 µs | 2 |
| 4,000 | 1,042 / 1,913 / 1,946 µs | 580 / 1,088 µs | 80 |

- The cost is linear, about 0.25 µs per event in the flood block. The next block pays for the notes in the flood block's second half, which apply at the next segment boundary.
- Callgrind, over 12 floods of 4,016 events, gives 11.9 M instructions per flood (2,960 per event):
  - the engine's note handling is most of it: `NoteCx::apply`, 5.7 M a flood. Every note-on steals a voice, and `Plan::start_voice` prepares it, though only the last 16 survive to render;
  - the plugin's `push_note` takes 1.4 M: its same-frame scan for a zero-length note is quadratic in the events per frame;
  - then come `render_chunk` and the `NOTE_END`s (0.8 M), the ledger's sweep (0.7 M) and nice-plug's input handling (0.3 M).
- Not a G1 condition: no host sends thousands of note events in 1.3 ms (that would be more than 700,000 events a second). If it ever matters (S1), the engine could skip preparing voices that are stolen before they render, and `push_note` could index its scan. Neither is needed now.

**Instruction counts.** `crates/enth-engine/benches/swap.rs` holds research 03's three spiky blocks plus a reference block, on G1 with the held chord, 64-frame blocks, after 0.5 s:

| Case | Instructions | Against a normal block | Budget (+10 %) |
| --- | --- | --- | --- |
| `normal` | 407,869 | 1 | 449,000 |
| `instant` (the block an instant swap lands in) | 444,921 | 1.09× | 490,000 |
| `crossfade_swap` (the block a crossfading swap lands in) | 2,489,265 | 6.1× (the copy: 6.0 M L1 hits against 0.55 M) | 2,739,000 |
| `crossfade` (the 3 blocks after it) | 2,407,222 | 2.0× per block | 2,648,000 |
| `note_ons` (16 new notes, every voice stolen) | 647,848 | 1.6× | 713,000 |

The other engine budgets were re-measured on `0f4f29d` with `cargo xtask bench`, and every one holds. None of these benches attaches a tap or runs the plugin, so ED2's quiet rule and PL's ledger are not in them (the ledger is costed above).

| Bench | Measured | Budget | Headroom | Against the measurement in the bench file |
| --- | --- | --- | --- | --- |
| `engine` saw_1v / saw_16v | 3,542,811 / 36,884,506 | 3,617,000 / 38,412,000 | **2.1 % / 4.0 %** | +7.7 % / +5.6 % |
| `g1` g1_16v | 602,344,687 (6,274 per frame) | 650,000,000 | 7.3 % | +2.0 % |

**The G1 figure today (S2a lane INT-S2a, 2026-11-29): 603,310,623 instructions (6,285 per frame), 7.2 % under the 650,000,000 budget.** The 602,344,687 above is `0f4f29d`'s (2026-10-20) and is kept as that row's measurement. Since then the figure went 602,542,415 (`30fad03`, before S2a) → 602,615,188 (S0d: the reserved kinds' dispatch arms) → 603,291,345 (after wave 3) → 603,331,584 (G2B's run) → 603,310,623 (PRF, and unchanged by INT-S2a, which changes no engine code): **+0.16 % over all of S2a**, none of it from a P1 module's own code. `cargo bench -p enth-engine --bench g1` under callgrind, `gungraun-runner` 0.20.0; the count is deterministic.
| `svf` lp_1v / lp_16v / drive_16v / moving_16v | 4,995,647 / 56,836,437 / 63,077,925 / 73,189,536 | 6,070,000 / 71,722,000 / 78,588,000 / 78,520,000 | 17.7 / 20.8 / 19.7 / 6.8 % | −9.5 / −12.8 / −11.7 / +2.5 % |
| `reverb` 1v / 16v | 116,957,149 / 150,298,844 | 129,200,000 / 174,200,000 | 9.5 / 13.7 % | −0.4 / −5.1 % |
| `comp` 1v / 16v | 12,819,819 / 46,166,700 | 14,550,000 / 59,600,000 | 11.9 / 22.5 % | −2.8 / −14.7 % |
| `adsr` 1v / 16v | 3,782,354 / 38,709,519 | 4,732,000 / 51,779,000 | 20.1 / 25.2 % | −12.1 / −17.8 % |
| `lfo` voice_sine 1v / 16v, voice_random_16v, global_sine_16v | 4,009,093 / 39,817,448 / 38,663,288 / 37,255,081 | 5,064,000 / 53,822,000 / 52,553,000 / 48,175,000 | 20.8 / 26.0 / 26.4 / 22.7 % | −12.9 / −18.6 / −19.1 / −14.9 % |
| `noise` white_1v / white_16v / pink_16v | 4,822,796 / 53,714,046 / 81,665,046 | 5,710,000 / 65,660,000 / 96,400,000 | 15.5 / 18.2 / 15.3 % | (in docs/dsp/noise.md) |
| `osc` saw_1v / saw_16v / triangle / pulse / sine / table / table_on_frame / synced_saw (16v) | 5,500,975 / 64,012,267 / 76,596,219 / 71,927,439 / 77,056,725 / 117,189,897 / 102,562,855 / 66,549,593 | 6,830,000 / 80,640,000 / 94,490,000 / 89,370,000 / 94,990,000 / 139,170,000 / 123,080,000 / 83,430,000 | 15.8–20.6 % | (in docs/dsp/osc.md) |
| `wt` plain_1v / plain_16v / pm_16v / full_16v (S2a lane WT's budgets, recorded by lane SKS; measured on the SKS branch) | 8,534,956 / 111,925,466 / 121,159,455 / 171,778,450 | 9,409,000 / 123,490,000 / 133,776,000 / 187,692,000 | 9.3 / 9.4 / 9.4 / 8.5 % | (in docs/dsp/wt.md) |

Proposed for the coordinator; lane RT changed none of these budgets.

`svf` after the drive's make-up gain (FU1 lane DRV, engine 0.3.0; the same "before" counts as the row above): 5,001,648 / 56,932,453 / 63,894,229 / 73,309,536, so headroom 17.6 / 20.6 / 18.7 / 6.6 % (`drive_16v` +1.06 instructions per sample per voice, [dsp/svf.md](dsp/svf.md#cost)).

- **Re-base `engine` to measured + 10 %: 3,898,000 and 40,573,000.** It has 2.1 % and 4.0 % left after growing 7.7 % and 5.6 % since its recorded measurement (taken when D1, D2 and S2b merged, before P1b's engine work). The next small engine change in any lane would fail it for growth that is already merged. **Re-based again (lane SAF, 2026-12-15): 4,272,000 and 41,271,000**, from 3,883,524 and 37,518,844 measured after the engine's NaN guard (about 2.4 instructions per frame) left `saw_1v` 0.4 % under 3,898,000 ([dsp/cost.md](dsp/cost.md)).
- **Tighten the module budgets with 15–26 % of headroom to measured + 10 %.** The engine skeleton got cheaper under them, so each now lets a 15–25 % regression of its module through.

**Reproduce:**

```bash
B=~/code/enth-scratch/bundles/<sha>/enth-plugin.clap; G=tools/test-host/golden
flock -x /tmp/enth-quiet.lock enth-test-host process-stats $B --state $G/enth-plugin.g1.patch.json --gate g1
flock -x /tmp/enth-quiet.lock enth-test-host process-stats $B --state $G/enth-plugin.g1.patch.json --require-rt \
  --swap-state $G/enth-plugin.g1-lfo3.patch.json --swap-kind crossfade   # or g1-value.patch.json --swap-kind instant
flock -x /tmp/enth-quiet.lock enth-test-host process-stats $B --state $G/enth-plugin.g1.patch.json --require-rt --secs 60 --flood 2000
flock -x /tmp/enth-quiet.lock enth-test-host process-stats $B --state $G/enth-plugin.g1.patch.json --gate g1-multi --secs 60
ENTH_RT_STATS=rt.jsonl enth-test-host process-stats <rt-stats bundle> …           # the plugin's own histogram, at deactivate
GUNGRAUN_RUNNER=… flock -x /tmp/enth-quiet.lock cargo xtask bench --bench swap
```

**Not done: the private PipeWire xrun harness.** The agent tier has no JACK host for the plugin without a new dependency. The candidate is `carla-single` (VST3) over `pw-jack -r` on the private daemon (research 03's `pw/`). It needs three things: the G1 state injected through a Carla project, a MIDI source on the private graph, and a check that the client sits on the private daemon before any note plays, so nothing can reach the owner's speakers.

### The G2 row (S2a lane G2B, 2026-10-27)

G2 is the reference patch for S2a, the way G1 is for P1a: a dubstep growl voice that uses what S2a added, with its own instruction budget and its own real-time row. It lives in `crates/enth-engine/benches/common/g2.rs` (the builder), `benches/g2.rs` (the gungraun benches and their budgets), `crates/enth-engine/tests/g2.rs` (the patch plays, is block-independent, swaps without allocating), `tests/golden/cases/g2-growl.toml` (the golden case) and `tools/test-host/golden/enth-plugin.g2*.patch.json` (the test host's states; `tests/golden/tests/g2.rs` checks that all of them are this patch).

**Decision (coordinator, 2026-10-27): the reference has 4 voices; 8 voices stays as the recorded stress case.** Bass is played mono or with low polyphony, and 4 voices cover the overlap of releases. The first measurements, at 8 voices, are why the choice mattered: 19,672 instructions per frame (1.64× G1's cap of 12,000) and 35–49 % of the deadline at p99 ([the stress case](#the-stress-case-8-voices-not-the-budget)). The stress case keeps its own bench and hard limit (`stress_8v`) so the price of the stereo voice path at 8 voices stays visible, and it is **not the budget**. A performance lane should follow for the two things that make 8 voices dear, the stereo doubling of the voice-FX chain (26 % of the stress case) and `dist`'s cost (39 %): [the follow-up](#follow-up-a-performance-lane).

**The patch** is report 04's S4 "FM growl", built from the modules that exist:

- **Source:** a `wt` on the `basic` table at 60 % with 7-copy unison (22 cents, 80 % blend, 60 % spread), phase-modulated by a sine `osc` (level 0, heard only through the audio route), with an MSEG (one pass per eighth note, five bent points) moving `pm_index` by 4 radians and the table position by 25 %.
- **Voice FX:** `dist` (asymmetric, 18 dB, 2× oversampling, velocity on its drive) into a `ladder` band-pass (the MSEG on its cutoff) into a `formant` (a dotted-eighth synced LFO on F2).
- **FX:** `ott` (60 %), `chorus` (30 % mix) and a synced `delay` (dotted eighth, ping-pong, 30 % feedback, 25 % mix); master −9 dB.
- **Voices:** `polyphony` **4**, and the bass chord E1 B1 E2 G2 held for the whole run, so no voice is stolen. The stress case is the same patch with `polyphony` 8 and E1 B1 E2 G2 B2 E3 G3 B3.

#### The reference: 4 voices

**Instruction budget.** One 2 s render at 48 kHz (96,000 frames, 512-frame host blocks, the held chord), callgrind through gungraun, the pinned toolchain, main `f59fb60` plus this lane. A hard limit is the measured count plus 10 %, rounded up to 1,000, and needs no stored baseline. Counts are exact: a second run of every bench matched the first to within 2 instructions.

| | Instructions | Per frame | Against G1's 12,000 | Hard limit |
| --- | --- | --- | --- | --- |
| G1, 16 voices (`benches/g1.rs`, unchanged) | 603,331,584 | 6,285 | 0.52× | 650,000,000 |
| **G2 reference, 4 voices** (`reference_4v`) | **1,019,252,374** | **10,617** | **0.88×** | **1,121,178,000** (11,679 per frame) |
| ↳ after lane PRF, 2026-10-27 ([the performance lane](#the-performance-lane-prf-2026-10-27)) | 1,019,252,374 → **683,668,671** (−32.9 %) | 7,122 | 0.59× | **752,036,000** (7,834 per frame) |

The reference is inside G1's cap with 12 % to spare, and its own hard limit is the budget.

**Swap blocks, in instructions** (`benches/g2.rs`, the way `benches/swap.rs` does it for G1: 64-frame blocks of the held chord after 0.5 s, the engine and its plan link, one block each):

| Case | G2 reference | Against a normal block | Hard limit | G1 (`benches/swap.rs`) |
| --- | --- | --- | --- | --- |
| `normal` | 692,721 (10,824 per frame) | 1× | 763,000 | 408,776 |
| `instant` (the block an instant swap lands in) | 773,338 | 1.12× | 851,000 | 449,504 (1.10×) |
| `crossfade_swap` (the block a crossfading swap lands in) | 2,259,803 | 3.26× | 2,486,000 | 2,495,571 (6.10×) |
| `crossfade` (the 3 blocks after it, together) | 4,160,489 (1,386,830 each) | 2.00× per block | 4,577,000 | 2,411,695 (1.97× per block) |

The swap block's extra over a crossfade block is 872,973 instructions for G2 (the delay's and the chorus's state) against 1,691,673 for G1 (the reverb's). Instruction counts under-state a memory copy, so the wall clock below is the guard for the copy, not these budgets. `crates/enth-engine/tests/g2.rs` runs both swaps under `assert_no_alloc`, at 4 and at 8 voices.

**Real-time rows (wall clock).** The release bundle of main `f59fb60` plus this lane (the G2 patch with `delay` in the chain), `enth-test-host process-stats --require-rt`: rtkit `SCHED_RR` 10, `RLIMIT_RTTIME` 200 ms, not pinned, 64 frames at 48 kHz, one instance, 120 s after a 10 s warm-up; G1 beside G2 in the same session, in three passes, each group under `flock -x /tmp/enth-quiet.lock` (obtained at once every time, 08:46–09:45). Passes 1 and 2 ran back to back at load 8.4–21.5; pass 3 ran later at load 4.0–14.8 with G1, the reference and the 8-voice stress case in turn. The raw reports, with the environment snapshot and the load at the start and end of each run, are in `~/code/enth-scratch/s2/g2b/rt/out2/` (passes 1 and 2) and `out4/` (pass 3).

**Measured on a loaded machine.** The exclusive lock kept the other lanes off, but the owner's own long-running jobs did not stop, so the machine was never idle: 12 threads (i7-9750H, kernel 7.0.0-38 `PREEMPT_DYNAMIC`, governor `powersave`, EPP `balance_performance`, 11 GB of swap in use) at a load average of 4–21. Every number below carries that caveat and **the comparison that counts is G2 against G1 in the same pass**. The runs are noisy: G1's own steady p99 read 175, 176 and 148 µs against 112.5–123.3 µs on a quiet machine (lane RT, 2026-10-20, median 116 µs), and in pass 3 G1's p99 doubled between its steady run and its instant-swap run (148 and 302 µs) with the load average unchanged, so some interference does not show in it. Read pass 3's swap rows by their ratio to G1 more than by their size.

Steady, no edits (p99 as a share of the 1,333 µs deadline in brackets; the gate is 25 % = 333 µs). Three passes, written 1 / 2 / 3:

| Patch | Instructions per frame | p50 | p99 | p99.9 | Max | Deadline misses (of 90,000) |
| --- | --- | --- | --- | --- | --- | --- |
| G1 (16 voices) | 6,285 | 138 / 139 / 85 µs | 175 / 176 / 148 µs (13.1 / 13.2 / 11.1 %) | 207 / 196 / 203 µs | 434 / 1,115 / 1,422 µs | 0 / 6 / 1 |
| **G2 reference (4 voices)** | **10,617** | **317 / 286 / 186 µs** | **387 / 365 / 308 µs (29.1 / 27.4 / 23.1 %)** | **435 / 407 / 363 µs** | 601 / 1,210 / 549 µs | 3 / 4 / 0 |
| G2 reference against G1 | 1.69× | 2.3 / 2.1 / 2.2× | 2.21 / 2.07 / 2.08× | | | |

With an edit every 250 ms (480 swaps a run): `--swap-state`, G1 and G2 each against a variant of themselves (`*-value`: one generator's level changed, an instant swap; `*-lfo3`: an unrouted voice LFO added, a crossfading swap). The host cannot see the swap, so the swap block is the largest block of each load's window, as in lane RT. Passes 1 / 2 / 3:

| Patch | Instant swap: all blocks p99 | Instant swap block p99 | Crossfade: swap block p99 (max) | Crossfade blocks p99 (the 3 after the swap) | Misses (of 90,000), instant / crossfade |
| --- | --- | --- | --- | --- | --- |
| G1 | 171 / 212 / 302 µs (12.8 / 15.9 / 22.6 %) | 214 / 253 / 365 µs | 742 / 579 / 979 µs (827 / 670 / 1,036) | 316 / 306 / 491 µs | 3 / 1 / 0 and 3 / 5 / 0 |
| **G2 reference** | **341 / 442 / 611 µs (25.6 / 33.1 / 45.8 %)** | **387 / 478 / 699 µs** | **807 / 727 / 1,472 µs (999 / 853 / 1,508)** | **631 / 571 / 1,230 µs** | 2 / 0 / 0 and 6 / 0 / 11 |
| G2 against G1 | 2.0 / 2.1 / 2.0× | 1.8 / 1.9 / 1.9× | 1.09 / 1.26 / 1.50× | 2.0 / 1.9 / 2.5× | |

**Reading them.**

- **Steady, the reference is at the line loaded and under it scaled.** p99 is 23.1–29.1 % of the deadline here, 2.1–2.2× G1's in the same pass (the instruction ratio is 1.69×: the wall clock per instruction is about 1.25× G1's). Scaling by G1's quiet-machine p99 (116 µs) gives about 240–255 µs (18–19 %). That is an estimate, not a measurement: it needs an idle machine and `flock -x`, re-run, before a number is quoted outside this page.
- **Instant swaps track the steady blocks**: the swap block is 1.8–1.9× G1's, an instant-swap block is 1.12× a normal block in instructions, and the move works with the delay's rings in the plan. Scaled by G1's quiet instant-swap block (107–148 µs) that is about 195–285 µs (15–21 %).
- **The crossfade is where the reference is near or over the line.** The three blocks after a crossfading swap run both plans, so they cost 2× a normal block (instructions 2.00×; crossfade-block p50 479–550 µs against a normal block's 248–285 µs in passes 1 and 2). They read 571–1,230 µs here and 1.9–2.5× G1's; scaled by G1's quiet 180 µs (13.5 %) that is about 340–450 µs, and by the reference's own scaled steady p99 times its loaded crossfade-to-normal ratio (1.9) about 470 µs: 25–35 % in all. That is at or over the line by construction: a patch whose normal block is over about 12 % of the deadline cannot keep two plans' worth of blocks under 25 %, and G1's normal block is 9 %.
- **The crossfading swap block p99 is 727–1,472 µs here** (55–110 % of the deadline; pass 3 had 11 deadline misses), 1.09–1.50× G1's block in the same pass, and scaled by G1's quiet 337–339 µs about 370–510 µs (28–38 %); G1's own block sits at 25.2–25.4 % quiet, "reported, not gated" in lane RT. It is not a gated row, but pass 3 shows that on a disturbed machine this block reaches the deadline.
- **The delay's and the chorus's state copy** is the swap block's p50 less the crossfade blocks' p50: **69–132 µs** over the three passes for the 768,000-byte rings plus the chorus's 32 KiB, against 193–258 µs for G1's 1.6 MB reverb in the same runs: 5–10 % of the deadline, about half of G1's or less for half the bytes. OTT's state is small and shows nothing. The lane RT trigger for reopening the pre-effects crossfade ("a second large-state effect lands") is met by the delay, but the copy is 69–132 µs of a 727–1,472 µs block, and the doubled voice chains are the rest.

**Verdict, reference.**

| Check | Result |
| --- | --- |
| G2 within G1's 12,000 per frame | **Yes:** 10,617 per frame (0.88×); the hard limit is 1,121,178,000 per 2 s render |
| p99 under 25 % of the deadline with an edit every 250 ms | Loaded: steady 23.1–29.1 %; instant-swap runs 25.6–45.8 % (pass 3's G1 was itself at 22.6 %). Scaled by G1's load factor: steady about 18–19 %, instant-swap blocks 15–21 %. **At the line, not shown on an idle machine yet** |
| Crossfading swap block p99 against the 1,333 µs deadline | 727–1,472 µs loaded (55–110 %), about 370–510 µs scaled (28–38 %); crossfade blocks 571–1,230 µs loaded, about 340–470 µs scaled (25–35 %) |
| G1 unchanged | Yes: 603,331,584 instructions against 603,331,580 measured on this branch before the merges (+4); `benches/g1.rs` and G1's fixtures are untouched |

#### The stress case: 8 voices (not the budget)

The same patch with `polyphony` 8 and E1 B1 E2 G2 B2 E3 G3 B3 held (`stress_8v`, fixtures `enth-plugin.g2-stress*.patch.json`). It is kept so the price of the stereo voice path at eight voices stays visible and so a performance lane has a number to move; it has its own hard limit and **does not meet G1's cap**.

| | Instructions | Per frame | Against G1's 12,000 | Hard limit |
| --- | --- | --- | --- | --- |
| **G2 stress, 8 voices** (`stress_8v`) | 1,888,530,829 | 19,672 | 1.64× | 2,077,384,000 (21,640 per frame) |
| ↳ after lane PRF, 2026-10-27 | 1,888,530,829 → 1,224,954,808 (−35.1 %) | 12,760 | 1.06× | 1,347,451,000 (14,036 per frame) |

Its swap blocks (`stress_normal`, `stress_instant`, `stress_crossfade_swap`, `stress_crossfade`): 1,257,740 (19,652 per frame); 1,351,210 (1.07×); 3,405,197 (2.71×, 884,738 over a crossfade block); 7,561,377 (2.00× each), with hard limits 1,384,000, 1,487,000, 3,746,000 and 8,318,000.

**Where the instructions go** (callgrind, inclusive; the reference beside it):

| Part | Stress, 8 voices | Reference, 4 voices | Notes |
| --- | --- | --- | --- |
| `dist` | 39.4 % | 36.5 % | the asymmetric curve calls libm `exp` (10.0 % / 9.2 % of the whole run); 2× oversampling doubles the curve evaluations |
| `wt` (unison and PM) | 35.0 % | 32.4 % | `UnisonVoice::render` 33.9 % / 31.4 %; the `floorf` calls take 4.7 % / 4.3 % of the run |
| the right-channel twin of the voice-FX chain | 26.3 % | 24.4 % | already counted in the `dist`, `formant` and `ladder` shares, which cover both channels |
| `formant` | 7.2 % | 6.7 % | |
| `ladder` | 6.0 % | 5.6 % | |
| `ott` | 4.9 % | 9.2 % | independent of the voice count (about 93.5 M either way) |
| `osc` (the PM source) | 2.1 % | 2.0 % | |
| `chorus` | 1.5 % | 2.9 % | 29.1 M either way |
| `delay` | 0.8 % | 1.5 % | about 150 instructions per frame either way |

The cause is S2a's stereo voice path ([dsp/engine.md](dsp/engine.md#stereo-voice-path)): a `wt` with `unison` ≥ 2 makes the plan stereo, so every voice-FX module is instantiated twice (a right-channel twin) and each voice runs `dist`, `ladder` and `formant` twice. The chain is 52.7 % of the stress case and 48.8 % of the reference, and half of it is the twin. The unison lanes always compute 8 copies, so 7 copies cost almost what 8 do: going to 3 copies saves 4.4 %, and only 1 copy (which turns the stereo path off) halves the run.

**What each choice costs** (the bench measures every row on the stress case; per frame, same chord):

| Variant | Per frame | Against the stress case | Against 12,000 |
| --- | --- | --- | --- |
| Stress (8 voices, 7 copies, dist asymmetric ×2) | 19,672 | | 1.64× |
| `dist` oversampling ×4 | 26,186 | +33 % | 2.18× |
| `dist` soft curve | 19,612 | −0.3 % | 1.63× |
| `dist` hard clip | 15,121 | −23 % | 1.26× |
| `dist` oversampling off | 15,598 | −21 % | 1.30× |
| MSEG not on the table position | 19,390 | −1.4 % | 1.62× |
| no `ladder` | 18,411 | −6.4 % | 1.53× |
| no `formant` | 18,181 | −7.6 % | 1.52× |
| 3 unison copies | 18,805 | −4.4 % | 1.57× |
| 1 copy (mono plan) | 9,637 | −51 % | 0.80× |
| 6 voices | 15,157 | −23 % | 1.26× |
| 6 voices, `dist` hard clip | 11,745 | −40 % | 0.98× |
| **4 voices (the reference)** | 10,617 | −46 % | 0.88× |

Between 4, 6 and 8 voices the patch costs about 2,260 instructions per voice and frame plus about 1,560 fixed (the effects, the skeleton); with the hard clip it is about 1,690 per voice.

**Real-time rows, stress case.** The same method as the reference's, 120 s runs, each group under `flock -x`. Three sets: the first campaign, on the loaded machine (load 19.7–32.8, G1 beside it: steady p99 162 / 171 µs, crossfading swap block 691 / 656 µs); two passes at load 4–11 without G1; and one pass with G1 beside at load 4–15 (the same pass 3 as the reference's, G1: steady p99 148 µs, crossfading swap block 979 µs). p99 as a share of the deadline in brackets:

| Run | Steady p99 | Instant: all blocks p99 (swap block p99) | Crossfade: swap block p99 (max) | Crossfade blocks p99 | Misses, crossfade runs (of 90,000) |
| --- | --- | --- | --- | --- | --- |
| load 20–33, pass 1 / 2 | 642 / 628 µs (48.1 / 47.1 %) | 654 / 620 µs (49.0 / 46.5 %) (713 / 672) | 1,423 / 1,420 µs (1,495 / 1,434) | 1,232 / 1,209 µs | 115 / 55 |
| load 4–11, pass 1 / 2 | 498 / 468 µs (37.3 / 35.1 %) | 514 / 583 µs (38.5 / 43.8 %) (551 / 658) | 1,290 / 1,295 µs (1,348 / 1,426) | 1,119 / 1,121 µs | 2 / 4 |
| load 4–15, pass 3 (G1 beside) | 596 µs (44.7 %) | 553 µs (41.5 %) (593) | 1,273 µs (2,406) | 1,248 µs | 37 |

At 8 voices the steady p99 is 35–48 % of the deadline, 4.0× G1's in pass 3 (p50 3.7×), and **the crossfading swap block p99 is 1,273–1,423 µs, 95–107 % of the 1,333 µs deadline**, with 2–115 deadline misses in a 120 s run. The swap block less the crossfade blocks (the state copy) is 115–155 µs, as at 4 voices. This is the measurement behind the decision above: it is the full cost of S2a's stereo voice path at eight voices of a growl patch, and why the reference is 4.

#### Follow-up: a performance lane

*Done by lane PRF, 2026-10-27: [the next section](#the-performance-lane-prf-2026-10-27) has the measurements. What follows is the brief it started from.*

The stress case is the yardstick for a lane that makes the two big costs cheaper, outside G2B's scope:

- **The stereo doubling of the voice-FX chain** (24–26 % of the run): the right channel's `dist`, `ladder` and `formant` run the same code on a second buffer, so a SIMD pair (left and right in one pass) could remove up to half of it.
- **`dist`'s cost** (36–39 %, of which libm `exp` is 9–10 %): the asymmetric curve evaluates `exp` for every oversampled sample; a cheaper form, or a polynomial, is the candidate. `floorf` in the unison (4–5 %) likewise.

Together these are worth up to about 27 % of either case (an estimate, not a measurement): about 7,800 per frame at 4 voices and 14,400 at 8, so 8 voices would still be over G1's cap. When the lane lands, re-measure `stress_8v` and the reference, and re-set their hard limits to the new counts plus 10 %.

#### The performance lane (PRF, 2026-10-27)

Lane PRF (S2a, branch `s2/prf`, main `a38ee3e`) made the G2 patch cheaper with every output bit unchanged: the stereo twins of the voice-FX chain run in pairs, `dist` got a lane-wise `exp` and `log`, and the unison read and `ott` were tightened. **Every golden (native and `--wasm`), G1, `cli-equal`, the stereo-path tests and the unison scalar-reference tests are unchanged**; G1 is 603,310,623 against 603,331,584 before.

Each step is measured alone on `reference_4v` (callgrind through gungraun, deterministic; the 8-voice stress case before and after only):

| Step | What it does | `reference_4v` after | Saving |
| --- | --- | --- | --- |
| (start) | main `a38ee3e` | 1,019,252,374 | |
| S1 | the unison phase wrap skips the `floorf` library call when no lane needs it | 956,610,419 | −62.6 M |
| P1, P2 | the seam (`process_pair`), the half-band and phase filters generic over one `f64` or two lanes | (±0: −7,500 per bench) | |
| P3 | `dist`: the two channels of a pair through one `f64x2` loop (`dist::pair`), the curves still the scalar functions per lane | 904,874,254 | −51.7 M |
| P4 | `dist`: `exp` and `log` of the `ln cosh` on two lanes, libm 0.2.16's own algorithm, bit for bit | 803,285,817 | −101.6 M |
| P5a | `ladder`: four instances (two voices × left and right) to an `f32x4` loop | 769,522,739 | −33.8 M |
| P5b | `formant`: the same | 742,821,439 | −26.7 M |
| U1 | unison: the Hermite on the two `f32x4` halves of the transposes, joined once | 727,284,501 | −15.5 M |
| U2 | unison: all eight taps loaded in straight code (a lane beyond the copies reads zeros) | 719,712,444 | −7.6 M |
| U3 | unison: the tap load checks one bound, not two | 695,224,702 | −24.5 M |
| O1 | `ott`: the left and right crossover filters in the two lanes of an `f64x2` | 686,461,651 | −8.8 M |
| INL | keep the mono path's code shape (`process` of the three modules not inlined into the dispatch, the segment helpers inlined) | **683,668,671** | −2.8 M |
| **Total** | | **683,668,671** | **−335.6 M (−32.9 %)** |

The 8-voice stress case went from 1,888,530,829 to 1,224,954,808 (−35.1 %, 12,760 per frame: 1.06× G1's cap, down from 1.64×) and its variants fell 31–38 % (`dist` ×4 −37.5 %, 6 voices −34.4 %; the table of choices above is now: `dist` hard clip 10,372 per frame, oversampling off 10,516, no `ladder` 12,223, no `formant` 11,838, 3 copies 12,675, 6 voices 9,943, the reference 7,122). The swap blocks fell by the same share (normal 692,721 → 466,265; crossfading swap 2,259,803 → 1,806,888). The mono plan (`mono_1_copy`) fell 0.9 % (`ott` alone): nothing pairs there.

What a pair costs by itself (the stereo-forced benches, 16 voices, 1 s, `a38ee3e` → now): `dist` default 768,574,246 → 453,472,706 (−41.0 %), `dist` asymmetric 18 dB (G2's curve) 796,235,196 → 473,435,348 (−40.5 %), `ladder` 121,422,871 → 72,342,863 (−40.4 %), `formant` 112,252,367 → 88,690,335 (−21.0 %). The module-level benches `unison7_full_16v` 615,022,188 → 468,155,724 (−23.9 %) and `ott_16v` 83,807,601 → 79,436,543 (−5.2 %) show the other two.

What did not pay or got dearer, in numbers: the mono `dist`, `ladder` and `formant` benches moved −0.3 … +1.2 % (`dist` default_16v +0.14 %, `formant` static_16v +0.25 %, `ladder` lp24_16v −0.25 %, `dist` `mix` 0 +1.2 %); `unison2_plain_16v` rose 2.1 % (260,356,686 → 265,885,702: all eight lanes are loaded whatever the count, which the seven- and eight-copy cases repay several times over). Where it stands now (G2 reference, callgrind, inclusive; the shares before are in the table above): `wt` 32.1 % (`UnisonVoice::render` 30.6 %), `dist` 31.9 % (the paired kernel, its lane `exp` and `log` included), `ott` 12.4 %, `formant` 6.0 %, `chorus` 4.3 %, `ladder` 3.3 %, `osc` 2.9 %, `delay` 2.3 %; the paired voice-FX chain in all is 41.3 % (it was about 49 %, both channels).

The hard limits of every `g2` bench, the `ott` benches and the seven- and eight-copy `wt` benches were reset to the new count plus 10 % (rounded up to 1,000); the mono `dist`, `ladder`, `formant` and `stereo` benches did not gain and keep theirs. New benches: `dist` `stereo_default_16v` and `stereo_asym_16v`, `ladder` `stereo_lp24_16v`, `formant` `stereo_static_16v` (the stereo plan forced on). Method and the exactness arguments: [dsp/dist.md](dsp/dist.md#the-paired-kernel-and-lane-exp-and-log-lane-prf), [dsp/engine.md](dsp/engine.md#stereo-voice-path). A benchmark whose function ends in a tail call reads 0 instructions under callgrind (the stereo bench did once the engine grew); `benches/stereo.rs` now keeps the call.

**Reproduce:**

```bash
export GUNGRAUN_RUNNER=~/code/enth-scratch/lane-b/tools/bin/gungraun-runner
flock -s /tmp/enth-quiet.lock cargo bench -p enth-engine --bench g2      # the budgets (exit 0 = all hold)
B=target/bundled/enth-plugin.clap; G=tools/test-host/golden               # cargo xtask bundle enth-plugin --release
N4="E1@0+3600:0.8, B1@0+3600:0.8, E2@0+3600:0.8, G2@0+3600:0.8"           # the reference's chord (NOTES in benches/common/g2.rs)
N8="$N4, B2@0+3600:0.8, E3@0+3600:0.8, G3@0+3600:0.8, B3@0+3600:0.8"      # the stress case's chord (STRESS_NOTES)
flock -x /tmp/enth-quiet.lock enth-test-host process-stats $B --state $G/enth-plugin.g2.patch.json --notes "$N4" --require-rt --rt 10 --secs 120 --warmup 10
flock -x /tmp/enth-quiet.lock enth-test-host process-stats $B --state $G/enth-plugin.g2.patch.json --notes "$N4" --require-rt --rt 10 --secs 120 --warmup 10 \
  --swap-state $G/enth-plugin.g2-lfo3.patch.json --swap-kind crossfade     # or g2-value.patch.json --swap-kind instant
# the stress case: enth-plugin.g2-stress.patch.json, -stress-lfo3 / -stress-value, and --notes "$N8"
# G1 beside it: enth-plugin.g1.patch.json (no --notes), g1-lfo3 / g1-value
cargo test -p enth-golden --test g2 -- --ignored write_the_fixtures      # regenerate the fixtures after changing benches/common/g2.rs
```

## Measurement hygiene

Every timing taken in Phase 0 ran at a load average of 2–30 on a shared laptop, so treat wall-clock numbers as upper bounds and instruction counts as the reference. The machine itself is described in [spikes/environment.md](spikes/environment.md).

- Measure on a rebooted machine with heavy applications closed, the repo and `target/` on ext4, and nothing else building.
2026-10-20 (P1b lane INT), on `enth-plugin` with the vendored fork: `cargo xtask leak-test` measures the editor at 12.31 and 12.45 KB per open/close cycle over 200 cycles (baseline 0.0; the gate is 26 KB), 3 threads after every close, 200 of 200 first frames drawn under Xvfb; instance churn 0.54 KB per cycle with no thread or descriptor left ([plugin.md](plugin.md#leak-gates)). The "PSS growth after 200 open/close cycles" row's failure was baseview's keymap; with the fix it passes the P1b gate. The real-display rows go to owner build 1 ([p1b-owner.md](p1b-owner.md)).

- Record an **environment snapshot with every result**: `uptime` load average, free RAM and swap, the PRIME mode, the preempt mode, the PipeWire quantum, and the kernel and NVIDIA driver versions.
- Report timings as min and median, never a single run. Compare configurations interleaved, not one after the other.
- Attribute xruns by an editor-open vs editor-closed A/B, not as an absolute zero.

## Agent-loop benchmarks (from Phase 1)

Defined in [agent-cli.md](agent-cli.md#evaluating-the-cli-like-a-product): solve rate, renders per solve, tokens per solve, invalid-command rate, on `content/agent-evals`.

## Results template

Copy into `docs/spikes/ui.md`. One toolkit, two tiers; every row carries the environment snapshot.

| Metric | egui/glow, Xvfb (A) | egui/glow, real GPU (O) | Threshold | Notes |
| --- | --- | --- | --- | --- |
| GUI CPU, closed | | | ≈ 0% | |
| GUI CPU, open idle | | | < 1% | |
| Wake-ups/s, open idle | | | report | |
| GUI CPU, open animating (≤ 30 fps) | | | < 5% | |
| Achieved fps vs requested | | | report | |
| GUI CPU, occluded | | | ≤ idle | |
| xruns (10 min), open vs closed A/B | | | 0 extra | |
| PSS per open editor | | | < 30 MB | |
| PSS growth per cycle / threads after N cycles, vs host-only baseline | | | no growth beyond baseline | |
| CPU time per frame p99 | | | < 16.7 ms | |
| Editor open (warm / cold) | | | 150 / 400 ms | |
| First open draws (of 20) | | | 20 / 20 | |
| GPU SM % / VRAM | | | 5% / 100 MB | |
| Keyboard: field typing / Space after click / focus back to host | | | all pass | |
| HiDPI in host (scale 1 and 2) | | | correct | |
| Checklist (REAPER / Carla) | | | all pass | |
