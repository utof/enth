#!/usr/bin/env python3
"""content/s2b-eval/power.py: what difference each S2b evaluation set can detect (lane EVD, 2026-11-30).

The tests are the ones `cargo xtask gr3-report` uses (docs/gr3.md, "The statistics"): the exact one-sided McNemar
test on pass/fail discordance, and the exact Wilcoxon signed-rank test on per-target differences. This script
computes, with the standard library only and no randomness:

1. McNemar: the smallest lift in pass rate that an n-target set detects with 80 % power at one-sided p < 0.05,
   for a given rate of noise flips (pairs that change sides with no real effect).
2. The sign test on untied targets, as a floor for the Wilcoxon test: the smallest win rate detected.
3. The mean paired difference in `sound/1` percent that n targets and s seeds resolve, from the variance
   components measured on lane TPL's and lane MS's dev records (docs/s2b-eval.md, "The noise we measured").

Run: python3 content/s2b-eval/power.py            # prints the tables of docs/s2b-eval.md
     python3 content/s2b-eval/power.py --check    # exit 0 if the hand values hold
"""
from __future__ import annotations

import math
import sys
from functools import lru_cache

ALPHA = 0.05
POWER = 0.80
Z = 1.6449 + 0.8416  # one-sided 5 %, 80 % power


def binom_pmf(n: int, k: int, p: float) -> float:
    if p <= 0.0:
        return 1.0 if k == 0 else 0.0
    if p >= 1.0:
        return 1.0 if k == n else 0.0
    return math.exp(math.lgamma(n + 1) - math.lgamma(k + 1) - math.lgamma(n - k + 1) + k * math.log(p) + (n - k) * math.log1p(-p))


def upper_tail_half(n: int, k: int) -> float:
    """P(X >= k) for X ~ Bin(n, 1/2): the one-sided p of k wins among n untied or discordant pairs."""
    return sum(math.comb(n, i) for i in range(k, n + 1)) / 2.0**n


@lru_cache(maxsize=None)
def critical(n: int) -> int | None:
    """The smallest k whose one-sided p is below ALPHA, or None when even n of n is not enough."""
    tail, best = 0, None
    for k in range(n, -1, -1):  # exact integers: the tail grows as k falls
        tail += math.comb(n, k)
        if tail * 20 < 2**n:  # tail / 2^n < 0.05
            best = k
        else:
            break
    return best


def sign_power(n: int, win: float) -> float:
    k = critical(n)
    if k is None:
        return 0.0
    return sum(binom_pmf(n, i, win) for i in range(k, n + 1))


def sign_detectable(n: int) -> float | None:
    """The smallest win rate among n untied targets detected with POWER."""
    for w in range(501, 1000):
        if sign_power(n, w / 1000.0) >= POWER:
            return w / 1000.0
    return None


def sign_n_for(win: float) -> int:
    """The smallest n from which the sign test keeps POWER at this win rate (the power is not monotone in n)."""
    last_bad = 0
    for n in range(1, 400):
        if sign_power(n, win) < POWER:
            last_bad = n
    return last_bad + 1


def mcnemar_power(n: int, b_only: float, a_only: float) -> float:
    """Power of the exact one-sided McNemar test: each target is B-only with b_only, A-only with a_only."""
    q = b_only + a_only
    if q <= 0.0:
        return 0.0
    share = b_only / q
    total = 0.0
    for d in range(1, n + 1):
        pd = binom_pmf(n, d, q)
        if pd < 1e-9:
            continue
        k = critical(d)
        if k is None:
            continue
        total += pd * sum(binom_pmf(d, i, share) for i in range(k, d + 1))
    return total


def mcnemar_detectable(n: int, noise: float) -> float | None:
    """The smallest lift (B-only minus A-only, in share of targets) detected with POWER when a share `noise` of
    targets flips with no real effect, half each way."""
    lo, hi = 0.0, 1.0 - noise
    if mcnemar_power(n, noise / 2.0 + hi, noise / 2.0) < POWER:
        return None
    for _ in range(12):  # bisection to a quarter of a point; the power rises with the lift
        mid = (lo + hi) / 2.0
        if mcnemar_power(n, noise / 2.0 + mid, noise / 2.0) >= POWER:
            hi = mid
        else:
            lo = mid
    return hi


def mean_detectable(targets: int, seeds: int, sd_target: float, sd_seed: float) -> float:
    """The mean paired difference resolved with POWER (normal approximation): target effects and seed noise."""
    var = sd_target**2 / targets + sd_seed**2 / (targets * seeds)
    return Z * math.sqrt(var)


def check() -> int:
    ok = True
    ok &= abs(upper_tail_half(10, 8) - 56 / 1024) < 1e-12  # docs/gr3.md's hand value: 2 against 8
    ok &= sign_n_for(0.65) in range(60, 80) and sign_n_for(0.70) in range(30, 45) and sign_n_for(0.60) in range(140, 175)
    ok &= critical(5) == 5 and critical(4) is None  # five of five is the least that can reach p < 0.05
    ok &= mcnemar_power(30, 0.2, 0.0) > 0.6
    print("check:", "ok" if ok else "FAILED", "| sign test n for 65 %, 70 %, 60 %:", sign_n_for(0.65), sign_n_for(0.70), sign_n_for(0.60))
    return 0 if ok else 1


SETS = [  # name, targets, seeds
    ("pairs (S2a dev pairs)", 23, 3),
    ("GR3 dev", 30, 1),
    ("bass-dev", 30, 1),
    ("bass-dev at a gate", 30, 2),
    ("synth-dev, generator half", 60, 1),
    ("synth-dev, ds2 half", 60, 1),
    ("synth-dev", 120, 1),
    ("all dev (flash tier)", 203, 1),
    ("quality screen Q24", 24, 1),
    ("quality gate Q48", 48, 1),
    ("bass-test", 30, 2),
    ("synth-test", 80, 1),
    ("all test", 110, 1),
]
# sd of the paired difference in sound/1 percent: (between targets, between seeds of one target)
NOISE = {"S2a-like (TPL's 23 targets, today's templates against + S2a, bank, 4,000 renders)": (13.2, 25.7),
         "generator-like (GR3 dev, arm A against arm B, 4,000 renders; one seed, so one number)": (9.5, 0.0)}


def main() -> int:
    if "--check" in sys.argv:
        return check()
    print("McNemar, exact, one-sided p < 0.05, 80 % power: the smallest pass-rate lift detected (points)")
    print("| Set | Targets | No noise flips | 5 % flip | 10 % flip | 15 % flip |")
    print("| --- | ---: | ---: | ---: | ---: | ---: |")
    for name, n, _ in SETS:
        cells = []
        for noise in (0.0, 0.05, 0.10, 0.15):
            d = mcnemar_detectable(n, noise)
            cells.append("-" if d is None else f"{100 * d:.0f}")
        print(f"| {name} | {n} | " + " | ".join(cells) + " |")
    print()
    print("Sign test on untied targets (a floor for the Wilcoxon test): the smallest win rate detected")
    print("| Set | Targets | All untied | Half tied | Fewest wins of the untied for p < 0.05 (all untied) |")
    print("| --- | ---: | ---: | ---: | ---: |")
    for name, n, _ in SETS:
        a, h = sign_detectable(n), sign_detectable(n // 2)
        print(f"| {name} | {n} | {'-' if a is None else f'{100 * a:.0f} %'} | {'-' if h is None else f'{100 * h:.0f} %'} | {critical(n)} of {n} |")
    print()
    print("Mean paired difference in sound/1 percent resolved (normal approximation, one-sided 5 %, 80 % power)")
    for label, (st, ss) in NOISE.items():
        print(f"noise model: {label}: sd between targets {st}, between seeds {ss}")
    print("| Set | Targets x seeds | S2a-like | Generator-like |")
    print("| --- | --- | ---: | ---: |")
    (s_t, s_s), (g_t, _) = NOISE.values()
    for name, n, s in SETS:
        print(f"| {name} | {n} x {s} | {mean_detectable(n, s, s_t, s_s):.1f} | {mean_detectable(n, s, g_t, 0.0):.1f} |")
    print()
    print("sign test: targets needed for a 60 %, 65 %, 70 %, 75 %, 80 % win rate:", [sign_n_for(w) for w in (0.60, 0.65, 0.70, 0.75, 0.80)])
    return 0


if __name__ == "__main__":
    sys.exit(main())
