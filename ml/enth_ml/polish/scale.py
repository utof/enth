"""The catalogue's normalised domain (``enth-params``' ``Scale``) for the parameters the twin moves.

``SPECS`` repeats a few rows of the catalogue (docs/dsp/catalogue.md); ``tests/test_polish_engine.py`` checks them
against ``enth params`` when a binary is at hand, so a catalogue change shows up as a failed test, not as a wrong
gradient. Plain values are real units (Hz, ms, %); the optimiser works on the normalised 0..1 value, as host
automation, route depths and the proposal model do.
"""

from __future__ import annotations

import math
from dataclasses import dataclass

import torch


def clamp_pass(x: torch.Tensor, lo: float, hi: float) -> torch.Tensor:
    """``clamp`` whose gradient is 1 on the closed interval, bounds included.

    ``torch.clamp`` gives a value **at** a bound a zero gradient, so a level of exactly 100 % or a sustain of exactly
    100 % could never be moved back inside. Outside the interval the gradient is 0, as it must be: a modulated value
    that is saturated does not move with its base.
    """
    inside = (x >= lo) & (x <= hi)
    return torch.where(inside, x, x.detach().clamp(lo, hi))


@dataclass(frozen=True)
class Spec:
    """One float parameter: its range in plain units and its scale (``linear``, ``log`` or ``power`` with ``k``)."""

    lo: float
    hi: float
    scale: str = "linear"
    k: float = 1.0

    def to_norm(self, x: float) -> float:
        x = min(max(float(x), self.lo), self.hi)
        if self.scale == "linear":
            n = (x - self.lo) / (self.hi - self.lo)
        elif self.scale == "log":
            n = math.log(x / self.lo) / math.log(self.hi / self.lo)
        else:
            n = max((x - self.lo) / (self.hi - self.lo), 0.0) ** (1.0 / self.k)
        return min(max(n, 0.0), 1.0)

    def from_norm(self, n: torch.Tensor) -> torch.Tensor:
        """Plain value of a normalised one (clamped to 0..1 first, as the engine's modulation does)."""
        n = clamp_pass(n, 0.0, 1.0)
        if self.scale == "linear":
            return self.lo + n * (self.hi - self.lo)
        if self.scale == "log":
            return self.lo * torch.exp(n * math.log(self.hi / self.lo))
        return self.lo + (self.hi - self.lo) * n**self.k


# (module kind, parameter key) -> spec. Only what the twin moves or evaluates under modulation.
SPECS: dict[tuple[str, str], Spec] = {
    ("osc", "level"): Spec(0.0, 100.0),
    ("noise", "level"): Spec(0.0, 100.0),
    ("wt", "level"): Spec(0.0, 100.0),
    ("svf", "cutoff"): Spec(20.0, 20000.0, "log"),
    ("svf", "resonance"): Spec(0.0, 100.0),
    ("svf", "drive"): Spec(0.0, 24.0),
    ("adsr", "attack"): Spec(0.0, 10000.0, "power", 4.0),
    ("adsr", "decay"): Spec(0.0, 10000.0, "power", 4.0),
    ("adsr", "sustain"): Spec(0.0, 100.0),
    ("adsr", "release"): Spec(0.0, 20000.0, "power", 4.0),
}

# A route's depth is a percentage of the destination's normalised range; it is not itself modulated.
DEPTH = Spec(-100.0, 100.0)
