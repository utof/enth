"""The state-variable filter of ``enth-dsp::svf`` with its drive, as a differentiable parallel scan.

Written from docs/dsp/svf.md (Simper's trapezoidal SVF; the equations are the paper's, the code is ours). Per sample,
with input ``u`` and integrator states ``ic1``, ``ic2``::

    v1  = a1*ic1 - a2*ic2 + a2*u            v2  = a2*ic1 + (1 - a3)*ic2 + a3*u
    ic1 = 2*v1 - ic1                        ic2 = 2*v2 - ic2

so the state update is affine, ``x' = A x + b u``, and each output is ``c . x + d u``. The engine computes
``a1, a2, a3, k`` once per 32-frame segment and ramps all four linearly per sample from the previous segment's
values; so does this module. A per-sample Python loop over a 3 s clip would be 144,000 autograd steps, so the
recursion is restructured without changing its arithmetic:

1. inside every segment at once (32 vectorised steps over all segments) the samples are composed into one affine
   map of the segment's start state, ``x_end = M x_0 + q``, and each output is kept as ``G_i . x_0 + h_i``;
2. the start state of every segment is a prefix composition of those maps (a Hillis-Steele scan, about 13
   passes for 4,500 segments);
3. the outputs are read off.

The result is the sequential recursion's up to rounding (``tests/test_polish_twin.py`` compares the two), in
``float64``; the engine runs in ``f32``.
"""

from __future__ import annotations

import math

import torch

SEG = 32
LOG2_Q_RANGE = 5.643_856_189_774_724
MIN_CUTOFF_HZ = 20.0
MAX_CUTOFF_FRACTION = 0.45
MAX_DRIVE_DB = 24.0
DRIVE_REFERENCE_SQ = 1.0 / 3.0
MODES = ("lp", "bp", "hp", "notch")


def k_from_resonance(percent: torch.Tensor) -> torch.Tensor:
    """``k = 1/Q = 2 * 50 ** (-resonance / 100)``."""
    r = percent.clamp(0.0, 100.0) * 0.01
    return 2.0 * torch.exp2(-LOG2_Q_RANGE * r)


def coefficients(cutoff_hz: torch.Tensor, k: torch.Tensor, sample_rate: float) -> torch.Tensor:
    """``[..., 4]``: ``a1, a2, a3, k`` for a cutoff clamped to 20 Hz .. 0.45 fs."""
    fc = cutoff_hz.clamp(MIN_CUTOFF_HZ, MAX_CUTOFF_FRACTION * sample_rate)
    g = torch.tan(math.pi * fc / sample_rate)
    a1 = 1.0 / (1.0 + g * (g + k))
    a2 = g * a1
    a3 = g * a2
    return torch.stack([a1, a2, a3, k + torch.zeros_like(a1)], dim=-1)


def drive_bc(drive_db: torch.Tensor) -> torch.Tensor:
    """``[..., 2]``: the saturator's ``b, c`` (``y = x / sqrt(b + c x^2)``); 0 dB is the identity ``(1, 0)``."""
    db = drive_db.clamp(0.0, MAX_DRIVE_DB)
    a = torch.expm1(db * (math.log(10.0) / 10.0))
    b = 1.0 / (1.0 + a * DRIVE_REFERENCE_SQ)
    return torch.stack([b, a * b], dim=-1)


def ramp(per_segment: torch.Tensor, k_on: int) -> torch.Tensor:
    """Per-sample values ``[S, 32, ...]`` of a per-segment value ``[S, ...]`` the engine ramps linearly.

    Sample ``i`` of segment ``s`` holds ``v[s-1] + (v[s] - v[s-1]) * (i + 1) / 32``; a fresh voice's first segment
    (``k_on``) starts from its own value, so it is constant there.
    """
    prev = torch.cat([per_segment[:1], per_segment[:-1]], dim=0)
    if 0 < k_on < per_segment.shape[0]:
        head, tail = prev[:k_on], prev[k_on + 1 :]
        prev = torch.cat([head, per_segment[k_on : k_on + 1], tail], dim=0)
    w = (torch.arange(1, SEG + 1, dtype=per_segment.dtype) / SEG).reshape([1, SEG] + [1] * (per_segment.dim() - 1))
    return prev.unsqueeze(1) + (per_segment - prev).unsqueeze(1) * w


def saturate(x: torch.Tensor, bc: torch.Tensor) -> torch.Tensor:
    """The drive stage on ``[S, 32]`` samples with per-sample ``[S, 32, 2]`` coefficients."""
    return x / torch.sqrt(bc[..., 0] + bc[..., 1].clamp(min=0.0) * x * x)


def _compose(
    second: tuple[torch.Tensor, ...], first: tuple[torch.Tensor, ...]
) -> tuple[torch.Tensor, ...]:
    """The affine map ``second o first`` of 2-vectors, as six tensors ``m00, m01, m10, m11, q0, q1``.

    Written out by component: a batched ``matmul`` of 2x2 matrices costs one BLAS call per matrix.
    """
    a00, a01, a10, a11, a0, a1 = second
    b00, b01, b10, b11, b0, b1 = first
    return (
        a00 * b00 + a01 * b10,
        a00 * b01 + a01 * b11,
        a10 * b00 + a11 * b10,
        a10 * b01 + a11 * b11,
        a00 * b0 + a01 * b1 + a0,
        a10 * b0 + a11 * b1 + a1,
    )


def _prefix(maps: tuple[torch.Tensor, ...]) -> tuple[torch.Tensor, ...]:
    """``P[s] = T[s] o T[s-1] o ... o T[0]`` for affine maps batched along dimension 0 (a Hillis-Steele scan)."""
    n = maps[0].shape[0]
    d = 1
    while d < n:
        tail = _compose(tuple(t[d:] for t in maps), tuple(t[:-d] for t in maps))
        maps = tuple(torch.cat([t[:d], u], dim=0) for t, u in zip(maps, tail))
        d *= 2
    return maps


def svf(u: torch.Tensor, coeffs: torch.Tensor, mode: str) -> torch.Tensor:
    """Filter ``u`` (``[S, 32]`` samples) with per-sample coefficients ``[S, 32, 4]``; the state starts at zero."""
    if mode not in MODES:
        raise ValueError(f"unknown filter mode {mode!r}")
    s = u.shape[0]
    one = torch.ones(s, dtype=u.dtype)
    zero = torch.zeros(s, dtype=u.dtype)
    # The segment's map so far: state = M x0 + q.
    m = (one, zero, zero, one, zero, zero)
    g0, g1, hs = [], [], []
    for i in range(SEG):
        a1, a2, a3, k = coeffs[:, i, 0], coeffs[:, i, 1], coeffs[:, i, 2], coeffs[:, i, 3]
        ui = u[:, i]
        # v1 = a1*ic1 - a2*ic2 + a2*u and v2 = a2*ic1 + (1 - a3)*ic2 + a3*u, as rows over the state before the sample.
        if mode == "lp":
            c0, c1, dy = a2, 1.0 - a3, a3
        elif mode == "bp":
            c0, c1, dy = k * a1, -k * a2, k * a2
        elif mode == "hp":
            c0, c1, dy = -k * a1 - a2, k * a2 - (1.0 - a3), 1.0 - k * a2 - a3
        else:
            c0, c1, dy = -k * a1, k * a2, 1.0 - k * a2
        m00, m01, m10, m11, q0, q1 = m
        g0.append(c0 * m00 + c1 * m10)
        g1.append(c0 * m01 + c1 * m11)
        hs.append(c0 * q0 + c1 * q1 + dy * ui)
        step = (2.0 * a1 - 1.0, -2.0 * a2, 2.0 * a2, 1.0 - 2.0 * a3, 2.0 * a2 * ui, 2.0 * a3 * ui)
        m = _compose(step, m)
    # The state at the start of each segment is the translation of the prefix of the maps before it.
    p = _prefix(m)
    x0 = torch.cat([torch.zeros(1, dtype=u.dtype), p[4][:-1]])
    x1 = torch.cat([torch.zeros(1, dtype=u.dtype), p[5][:-1]])
    return torch.stack(g0, dim=1) * x0.unsqueeze(1) + torch.stack(g1, dim=1) * x1.unsqueeze(1) + torch.stack(hs, dim=1)


def svf_reference(u: list[float], coeffs: list[tuple[float, float, float, float]], mode: str) -> list[float]:
    """The plain per-sample recursion (``State::step_with``), for the tests."""
    ic1 = ic2 = 0.0
    out = []
    for x, (a1, a2, a3, k) in zip(u, coeffs):
        v3 = x - ic2
        v1 = a1 * ic1 + a2 * v3
        v2 = ic2 + a2 * ic1 + a3 * v3
        ic1 = 2.0 * v1 - ic1
        ic2 = 2.0 * v2 - ic2
        out.append({"lp": v2, "bp": k * v1, "hp": x - k * v1 - v2, "notch": x - k * v1}[mode])
    return out
