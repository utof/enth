"""The ADSR envelope of ``enth-dsp::envelope`` and ``enth-engine::modules::adsr``, per 32-frame segment.

Written from docs/dsp/envelope.md. Each segment (attack, decay, release) of fractional length ``N`` control steps
moves towards an overshoot target with ``level <- target + (level - target) * c``, ``c = (r / (1 + r)) ** (1 / N)``,
lasts ``ceil(N)`` ticks and snaps to its end on the last one. In closed form the level ``j`` ticks into a segment is
``target + (start - target) * c ** j``, which is what this module evaluates for every tick at once.

**The gradient.** The closed form is smooth in the times except where ``ceil(N)`` steps: the *start* of the decay
moves by a whole tick when the attack's tick count changes. The forward value is the engine's (whole ticks, snapped
ends); the backward pass goes through a continuous-time copy of the same curve, in which the decay starts ``N``
(fractional) ticks after the note-on. That is the straight-through construction ``exact.detach() + smooth -
smooth.detach()``: the value never differs from the engine's, and the derivative with respect to a time includes
the shift of what follows it.
"""

from __future__ import annotations

import math

import torch

from .scale import clamp_pass

SEG = 32
MIN_RAMP_MS = 1.0
ATTACK_OVERSHOOT = 0.3
MAX_CURVE_DB = 80.0
CURVE_DB_PER_STEP = 8.0
VOICE_END_LEVEL = 1e-5
_LN10_OVER_20 = math.log(10.0) / 20.0


def steps(ms: torch.Tensor, sample_rate: float) -> torch.Tensor:
    """A time in control steps, fractional, at least the 1 ms minimum ramp (``Timing::steps``)."""
    min_steps = MIN_RAMP_MS * sample_rate / (1000.0 * SEG)
    return (ms.clamp(min=0.0) * sample_rate / (1000.0 * SEG)).clamp(min=min_steps, max=1.0e9)


def overshoot(n: torch.Tensor) -> torch.Tensor:
    """The decay and release overshoot ratio: 8 dB of curve per step beyond the first, 80 dB at most."""
    db = (CURVE_DB_PER_STEP * (n - 1.0).clamp(min=0.0)).clamp(max=MAX_CURVE_DB)
    return torch.exp(-db * _LN10_OVER_20)


def coefficient(r: torch.Tensor, n: torch.Tensor) -> torch.Tensor:
    """The per-step multiplier ``(r / (1 + r)) ** (1 / n)``."""
    return torch.exp(-torch.log((1.0 + r) / r) / n)


def _curve(
    attack_ms: torch.Tensor,
    decay_ms: torch.Tensor,
    sustain: torch.Tensor,
    release_ms: torch.Tensor,
    j: torch.Tensor,
    j_off: int,
    sample_rate: float,
    exact: bool,
) -> torch.Tensor:
    """The level after tick ``j`` (1 = the note-on's segment); ``j_off`` is the first tick with the gate down."""
    one = torch.ones((), dtype=j.dtype)
    na = steps(attack_ms, sample_rate)
    nd = steps(decay_ms, sample_rate)
    nr = steps(release_ms, sample_rate)
    # In the exact curve a segment ends on a whole tick; in the smooth one where its fractional length says.
    ea = torch.ceil(na) if exact else na
    ed = torch.ceil(nd) if exact else nd
    er = torch.ceil(nr) if exact else nr

    def gated(t: torch.Tensor) -> torch.Tensor:
        ra = torch.as_tensor(ATTACK_OVERSHOOT, dtype=j.dtype)
        ca = coefficient(ra, na)
        up = ((1.0 + ra) * (1.0 - ca ** t.clamp(min=0.0))).clamp(max=1.0)
        rd = overshoot(nd)
        cd = coefficient(rd, nd)
        target = sustain + (sustain - 1.0) * rd
        td = (t - ea).clamp(min=0.0)
        down = (target + (1.0 - target) * cd**td).clamp(min=sustain)
        # A sustain of 100 % has no decay in the engine (the attack hands over to the sustain stage); the decay's
        # formula gives the same 1.0 there, and keeps a gradient towards a lower sustain.
        down = torch.where(td >= ed, sustain * one, down)
        return torch.where(t < ea, up, down)

    level = gated(j)
    # The release starts from the level after the last tick with the gate up.
    l0 = gated(torch.as_tensor(float(j_off - 1), dtype=j.dtype)) if j_off > 1 else torch.zeros((), dtype=j.dtype)
    rr = overshoot(nr)
    cr = coefficient(rr, nr)
    m = (j - float(j_off) + 1.0).clamp(min=0.0)
    rel = (l0 * ((1.0 + rr) * cr**m - rr)).clamp(min=0.0)
    rel = torch.where(m >= er, torch.zeros((), dtype=j.dtype), rel)
    out = torch.where(j >= float(j_off), rel, level)
    return torch.where(j >= 1.0, out, torch.zeros((), dtype=j.dtype))


def adsr_levels(
    attack_ms: torch.Tensor,
    decay_ms: torch.Tensor,
    sustain_pct: torch.Tensor,
    release_ms: torch.Tensor,
    *,
    k_on: int,
    k_off: int,
    n_seg: int,
    sample_rate: float,
    velocity: float = 1.0,
    velocity_pct: float = 0.0,
) -> torch.Tensor:
    """The module's output at the end of each of ``n_seg`` segments, for one note.

    ``k_on`` and ``k_off`` are the segments the note-on and the note-off take effect in (the first boundary at or
    after their frame). The output is ``level * (1 - v + v * velocity)`` with ``v = velocity_pct / 100``. The value
    is the engine's; the gradient is the continuous-time curve's (module docstring).
    """
    if k_off <= k_on:
        raise ValueError("the twin needs a note held for at least one segment")
    dtype = attack_ms.dtype
    j = torch.arange(n_seg, dtype=dtype) - float(k_on) + 1.0
    sustain = clamp_pass(sustain_pct * 0.01, 0.0, 1.0)
    j_off = k_off - k_on + 1
    exact = _curve(attack_ms, decay_ms, sustain, release_ms, j, j_off, sample_rate, True)
    smooth = _curve(attack_ms, decay_ms, sustain, release_ms, j, j_off, sample_rate, False)
    level = exact.detach() + smooth - smooth.detach()
    v = velocity_pct * 0.01
    return level * (1.0 - v + v * velocity)


def reference_levels(
    attack_ms: float,
    decay_ms: float,
    sustain_pct: float,
    release_ms: float,
    *,
    k_on: int,
    k_off: int,
    n_seg: int,
    sample_rate: float,
) -> list[float]:
    """The same envelope as a plain state machine, one tick at a time, for the tests (no torch, no closed form)."""

    def n_steps(ms: float) -> float:
        return min(max(max(ms, 0.0) * sample_rate / (1000.0 * SEG), MIN_RAMP_MS * sample_rate / (1000.0 * SEG)), 1e9)

    def shoot(n: float) -> float:
        return 10.0 ** (-min(CURVE_DB_PER_STEP * max(n - 1.0, 0.0), MAX_CURVE_DB) / 20.0)

    stage, level, start, left, c, r = "idle", 0.0, 0.0, 0, 0.0, 0.0
    sustain = sustain_pct * 0.01

    def begin(new_stage: str, frm: float, end: float, ms: float) -> None:
        nonlocal stage, start, left, c, r
        stage, start = new_stage, frm
        if end == frm:
            left, r, c = 1, 0.0, 0.0
            return
        n = n_steps(ms)
        left = max(int(math.ceil(n)), 1)
        r = ATTACK_OVERSHOOT if new_stage == "attack" else shoot(n)
        c = math.exp(-math.log((1.0 + r) / r) / n)

    def advance(end: float) -> bool:
        nonlocal level, left
        left -= 1
        if left == 0:
            level = end
            return True
        target = end + (end - start) * r
        level = target + (level - target) * c
        return False

    out = []
    for k in range(n_seg):
        gate = k_on <= k < k_off
        if k == k_on:
            begin("attack", level, 1.0, attack_ms)
        if not gate and stage in ("attack", "decay", "sustain"):
            begin("release", level, 0.0, release_ms)
        if stage == "attack":
            if advance(1.0):
                if sustain >= 1.0:
                    stage = "sustain"
                else:
                    begin("decay", 1.0, sustain, decay_ms)
            else:
                level = min(level, 1.0)
        elif stage == "decay":
            if advance(sustain):
                stage = "sustain"
            else:
                level = max(level, sustain)
        elif stage == "sustain":
            level = sustain
        elif stage == "release":
            if advance(0.0):
                stage = "off"
            else:
                level = max(level, 0.0)
        out.append(level)
    return out
