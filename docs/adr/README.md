# Architecture decision records

One file per decision. When a decision changes, add a new ADR that supersedes the old one (or update the status line and add a dated note) — never silently edit history.

| ADR | Decision | Status |
| --- | --- | --- |
| [0001](0001-plugin-shell.md) | Plugin shell: start on nice-plug, keep it thin; clack as escape hatch | Accepted (G0, 2026-10-19) |
| [0002](0002-ui-toolkit.md) | UI: native Rust, egui on glow, no WebView, no second toolkit; design tokens in enth-ui | Accepted (G0, 2026-10-19); real-display checks pending with the owner |
| [0003](0003-agent-cli.md) | Agent interface: CLI first, JSON, real units; MCP shim later | Accepted |
| [0004](0004-licensing.md) | MIT; permissive dependencies only; no GPL code | Accepted |
| [0005](0005-patch-format.md) | Patch: JSON, plain values with units, ops, versioned | Accepted |
| [0006](0006-effects-strategy.md) | Effects: port permissive DSP into our own deterministic modules; global FX bypass; no plugin hosting | Proposed — confirm at G1 |
| [0007](0007-metric-v1.md) | Scoring metric v1 (provisional): multi-resolution log-mel L1 on loudness-normalised audio, components reported separately | Proposed — until the owner's listening sessions; recalibrate again in R1 |
| [0008](0008-patch-assets.md) | Audio assets travel inside the patch: content-addressed mono PCM16, optional, capped at 131,072 frames, missing ones silent and recoverable by id | Proposed (lane TEX, 2026-12-15) |
| [0009](0009-route-via-bend-range-fx-slots.md) | A route's depth scaled by a second source (`via`, optional, absent when unused); a bend range the patch proposes and a deliberate load adopts; eight global effects | Proposed (lane VIA, 2026-12-15) |
| [0010](0010-lag-modulator.md) | A hidden `lag` (slew) modulator, kind 31: its output follows its `input` parameter at separate rise and fall times, linear or exponential, per voice or global, so one control can carry a timed gesture | Proposed (lane LAG, 2026-12-15) |

Upcoming (written during Phase 0–1): determinism contract, lesson format.

## Template

```markdown
# ADR-NNNN: <title>

- Status: Proposed | Accepted | Superseded by ADR-XXXX
- Date: YYYY-MM-DD

## Context
What forces are at play; what we know and don't.

## Decision
What we will do.

## Consequences
What gets easier, what gets harder, what we must watch.

## Alternatives considered
Each with why it lost.

## How we'd know we're wrong
The measurement or event that would reopen this.
```
