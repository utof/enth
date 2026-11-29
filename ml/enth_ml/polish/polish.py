"""The polish step: gradient steps on the twin, every candidate rendered and judged by the engine.

From a finalist, Adam moves the twin's parameters (normalised, clamped to 0..1) down the twin's own copy of the
objective. The twin's loss **never decides anything**: at the checkpoints of ``verify_at`` the current parameters
are written into a patch, the real engine renders it and ``enth compare`` scores it against the target clip, and
the polish returns the best patch *by that score* (docs/phase-s2b.md, rule 16). If no checkpoint beats the
finalist, the finalist is returned unchanged.

**The cost is kept in two currencies.** Renders: the stems and probes the twin needed, the finalist's own score,
and one per checkpoint. CPU seconds: this process's (the twin's gradient steps, single-threaded) plus the engine
subprocesses'. The trace records both after every checkpoint, so the result can be read at equal renders or at
equal time against another arm.
"""

from __future__ import annotations

import os
import time
from dataclasses import dataclass, field

import torch

from .engine import Engine
from .loss import MetricV1
from .scale import clamp_pass
from .twin import Twin


@dataclass
class PolishCfg:
    """``steps`` counts gradient evaluations of the twin, whichever optimiser spends them."""

    optimiser: str = "adam"  # "adam" or "lbfgs" (strong-Wolfe line search; the box is kept by clamping)
    steps: int = 40
    lr: float = 0.02
    verify_at: tuple[int, ...] = (5, 10, 20, 40)
    betas: tuple[float, float] = (0.8, 0.99)


@dataclass
class PolishResult:
    patch: dict
    start_distance: float
    distance: float
    renders: int
    cpu_s: float
    twin_cpu_s: float
    trace: list[dict] = field(default_factory=list)  # step, renders, cpu_s, twin_loss, distance, best
    twin_start: float = float("nan")
    moved: list[str] = field(default_factory=list)


def cpu_seconds() -> float:
    """CPU time of this process and of its finished children (the ``enth`` calls), user and system."""
    t = os.times()
    return t.user + t.system + t.children_user + t.children_system


_METRICS: dict[float, MetricV1] = {}


def metric_for(sample_rate: float) -> MetricV1:
    """The metric's tables for one rate, built once per process (they do not depend on the patch or the target)."""
    if sample_rate not in _METRICS:
        _METRICS[sample_rate] = MetricV1(sample_rate)
    return _METRICS[sample_rate]


def warm_up() -> None:
    """Pay torch's one-time costs (FFT plans, the autograd engine's start) before anything is timed."""
    metric = metric_for(48_000.0)
    x = torch.linspace(-1.0, 1.0, 24_000, dtype=torch.float64).requires_grad_(True)
    metric(torch.sin(40.0 * x), metric.logmel(torch.cos(55.0 * x.detach()))).backward()


def polish(
    engine: Engine,
    patch: dict,
    perf: dict,
    target_wav: str,
    target: torch.Tensor,
    cfg: PolishCfg | None = None,
    groups: tuple[str, ...] | None = None,
) -> PolishResult:
    """Polish ``patch`` towards the mono clip ``target`` under ``logmel-l1/1``.

    The twin descends this package's copy of metric v1; the engine's render of every checkpoint is judged by
    ``enth compare`` against ``target_wav`` (the same clip on disk).
    """
    metric = metric_for(48_000.0)
    target_maps = [t.detach() for t in metric.logmel(target)]
    return polish_with(
        engine,
        patch,
        perf,
        int(target.shape[-1]),
        lambda mid: metric(mid, target_maps),
        lambda candidate, twin_perf: engine.compare(candidate, target_wav, twin_perf),
        cfg,
        groups,
    )


def polish_with(
    engine: Engine,
    patch: dict,
    perf: dict,
    n_frames: int,
    loss_fn,
    judge,
    cfg: PolishCfg | None = None,
    groups: tuple[str, ...] | None = None,
) -> PolishResult:
    """The polish for any objective: ``loss_fn(mid)`` is what the twin descends (a differentiable function of the
    twin's mid signal of ``n_frames`` samples), ``judge(patch, perf)`` is what decides, on an engine render."""
    cfg = cfg or PolishCfg()
    renders0, cpu0 = engine.renders, cpu_seconds()
    twin = Twin(engine, patch, perf, n_frames=n_frames, groups=groups)
    start_distance = judge(patch, twin.perf)
    best_distance, best_patch = start_distance, patch
    result = PolishResult(patch, start_distance, start_distance, 0, 0.0, 0.0, moved=[p.name for p in twin.params])
    if not twin.params:
        result.renders, result.cpu_s = engine.renders - renders0, cpu_seconds() - cpu0
        return result
    theta = twin.theta0().clone().requires_grad_(True)
    state = {"evals": 0, "twin_cpu": 0.0, "best_twin": float("inf"), "best_theta": theta.detach().clone(), "checked": set()}
    marks = sorted(set(cfg.verify_at) | {cfg.steps})

    def evaluate() -> torch.Tensor:
        """One gradient evaluation of the twin at the clamped parameters; remembers the best point by twin loss."""
        t0 = time.process_time()
        loss = loss_fn(twin.render(clamp_pass(theta, 0.0, 1.0)))
        if theta.grad is not None:
            theta.grad.zero_()
        loss.backward()
        state["evals"] += 1
        value = float(loss.detach())
        if state["evals"] == 1:
            result.twin_start = value
        if value < state["best_twin"]:
            state["best_twin"], state["best_theta"] = value, theta.detach().clamp(0.0, 1.0).clone()
        state["twin_cpu"] += time.process_time() - t0
        return loss

    def checkpoint() -> None:
        """Render the best point so far with the engine and let ``enth compare`` judge it."""
        nonlocal best_distance, best_patch
        mark = max(m for m in marks if m <= state["evals"])
        if mark in state["checked"]:
            return
        state["checked"].add(mark)
        candidate = twin.patch_at(state["best_theta"])
        distance = judge(candidate, twin.perf)
        if distance < best_distance:
            best_distance, best_patch = distance, candidate
        result.trace.append(
            {
                "step": state["evals"],
                "renders": engine.renders - renders0,
                "cpu_s": cpu_seconds() - cpu0,
                "twin_loss": state["best_twin"],
                "distance": distance,
                "best": best_distance,
            }
        )

    if cfg.optimiser == "adam":
        optimiser = torch.optim.Adam([theta], lr=cfg.lr, betas=cfg.betas)
        while state["evals"] < cfg.steps:
            evaluate()
            optimiser.step()
            with torch.no_grad():
                theta.clamp_(0.0, 1.0)
            if state["evals"] in marks:
                # The point Adam just left was evaluated; the best one seen is what gets rendered.
                checkpoint()
    elif cfg.optimiser == "lbfgs":
        while state["evals"] < cfg.steps:
            before = state["evals"]
            next_mark = min(m for m in marks if m > before)
            optimiser = torch.optim.LBFGS(
                [theta], lr=1.0, max_iter=next_mark - before, max_eval=next_mark - before, history_size=10,
                tolerance_grad=1e-9, tolerance_change=1e-12, line_search_fn="strong_wolfe",
            )
            with torch.no_grad():
                theta.copy_(state["best_theta"])
            optimiser.step(evaluate)
            if state["evals"] == before:
                break
            if state["evals"] >= next_mark:
                checkpoint()
        if not result.trace or result.trace[-1]["twin_loss"] > state["best_twin"]:
            marks.append(state["evals"])
            checkpoint()
    else:
        raise ValueError(f"unknown optimiser {cfg.optimiser!r}")
    twin_cpu = state["twin_cpu"]
    result.patch, result.distance = best_patch, best_distance
    result.renders, result.cpu_s, result.twin_cpu_s = engine.renders - renders0, cpu_seconds() - cpu0, twin_cpu
    return result
