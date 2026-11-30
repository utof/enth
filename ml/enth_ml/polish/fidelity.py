"""The twin's two acceptance checks, both against the real engine (docs/phase-s2b.md, lane DPL's acceptance row).

1. **The render.** For patches inside the scope, at their own values and after random moves of each module's
   parameters, the twin's render is compared with the engine's render of the same patch **by the objective
   itself**: the twin's audio is written to a WAV and ``enth compare`` scores the engine's render against it
   (``logmel-l1/1``). The share under a stated fraction of one just-noticeable step is reported per module.
2. **The gradient.** With a nearby patch's render as the target, the twin's gradient at the patch is compared,
   parameter by parameter, with a central finite difference of the objective over two engine renders. The
   difference is taken with this package's full-precision copy of the metric on the engine's audio, because
   ``enth compare`` prints four significant digits; the copy is itself checked against ``enth compare`` on two of
   each patch's renders.

The patch pool is drawn from the Recreate generator through ``enth challenge new`` on seeds of this lane's own
block (``SEED_BLOCK``; GR3's block is never touched), plus variants with the global effects switched off, which
exist only to exercise the modules on structures the scope would otherwise reject.
"""

from __future__ import annotations

import copy
import json
import math
import pathlib
import random

import numpy as np
import torch

from .engine import Engine, write_wav_f32
from .loss import MetricV1
from .twin import OutOfScope, Twin

SEED_BLOCK = 424_200_000_000  # lane DPL's own seeds; below GR3's block (770e9) and R3's training streams
JND_V1 = 0.2832  # the median just-noticeable step of metric v1 (docs/challenge.md, "Calibration")
GROUPS = ("level", "svf", "adsr", "depth")


def pool(engine: Engine, count: int, rng: random.Random, strip_fx: bool) -> list[dict]:
    """``count`` generator patches (levels 1 to 5 in turn), each with a one-note performance."""
    out = []
    for i in range(count):
        level = 1 + i % 5
        seed = SEED_BLOCK + 10_000 * level + i
        made = engine.run("challenge", "new", "--level", str(level), "--seed", str(seed))
        patch = engine.run("challenge", "show", made["code"], "--reveal")["reveal"]["target"]
        hold = rng.choice([0.25, 0.6, 1.0])
        perf = {
            "schema": "enth.perf/1",
            "notes": [{"note": rng.choice([36, 43, 48, 55, 60, 67]), "vel": rng.choice([64, 100, 127]), "on_s": 0.0, "off_s": hold}],
            "dur_s": hold + rng.choice([0.3, 0.6]),
        }
        out.append({"name": f"gen-l{level}-{seed}", "patch": patch, "perf": perf, "stripped": False})
        if strip_fx and any(m.get("enabled", True) for m in patch.get("fx", [])):
            bare = copy.deepcopy(patch)
            for m in bare["fx"]:
                m["enabled"] = False
            out.append({"name": f"gen-l{level}-{seed}+nofx", "patch": bare, "perf": perf, "stripped": True})
    return out


def _mid(audio: np.ndarray) -> torch.Tensor:
    return torch.from_numpy(0.5 * (audio[0] + audio[1]))


def _moved(twin: Twin, group: str | None, rng: random.Random, spread: float) -> torch.Tensor:
    theta = twin.theta0().clone()
    for i, p in enumerate(twin.params):
        if group is None or p.group == group:
            theta[i] = min(max(float(theta[i]) + rng.uniform(-spread, spread), 0.0), 1.0)
    return theta


def render_check(engine: Engine, twin: Twin, theta: torch.Tensor, metric: MetricV1, scratch: pathlib.Path) -> dict:
    """One comparison of the twin's render with the engine's, by ``enth compare`` and by the metric's copy."""
    with torch.no_grad():
        mine = twin.render(theta)
    patch = twin.patch_at(theta)
    audio, rate = engine.render(patch, twin.perf)
    theirs = _mid(audio)
    err = mine - theirs
    power = float((theirs**2).sum())
    row = {
        "peak": float(theirs.abs().max()),
        "max_err": float(err.abs().max()),
        "snr_db": 10.0 * math.log10(power / max(float((err**2).sum()), 1e-300)) if power > 0 else float("nan"),
    }
    with torch.no_grad():
        row["copy"] = float(metric(mine, metric.logmel(theirs))) if power > 0 else float("nan")
    wav = scratch / "twin.wav"
    write_wav_f32(wav, mine.numpy(), rate)
    try:
        row["objective"] = engine.compare(patch, wav, twin.perf)
    except Exception as e:  # a silent clip has no distance
        row["objective"] = float("nan")
        row["error"] = str(e)[:120]
    return row


STEPS = (0.02, 0.005)  # the finite-difference half-widths, in the normalised domain


def gradient_check(engine: Engine, twin: Twin, metric: MetricV1, rng: random.Random, scratch: pathlib.Path) -> list[dict]:
    """Per moved parameter: the twin's gradient against central differences of the objective on the engine.

    Two half-widths (``STEPS``): the wide one spans several of the engine's control ticks, the narrow one is closer
    to a derivative. ``twin_fd`` is the same difference on the twin's own render, which separates "the twin is not
    the engine" from "a derivative is not a finite difference".
    """
    target_theta = _moved(twin, None, rng, 0.1)
    audio, rate = engine.render(twin.patch_at(target_theta), twin.perf)
    target = _mid(audio)
    if float(target.abs().max()) < 1e-6:
        return []
    target_wav = scratch / "target.wav"
    write_wav_f32(target_wav, target.numpy(), rate)
    maps = metric.logmel(target)
    theta = twin.theta0().clone().requires_grad_(True)
    loss = metric(twin.render(theta), maps)
    (grad,) = torch.autograd.grad(loss, theta)
    rows = []
    for i, p in enumerate(twin.params):
        row = {"param": p.name, "group": p.group, "grad": float(grad[i]), "theta": float(theta[i]), "copy_vs_printed": None}
        for h in STEPS:
            lo, hi = max(float(theta[i]) - h, 0.0), min(float(theta[i]) + h, 1.0)
            if hi - lo < 1e-6:
                continue
            ends, twin_ends, printed = [], [], []
            for v in (lo, hi):
                t = theta.detach().clone()
                t[i] = v
                patch = twin.patch_at(t)
                a, _ = engine.render(patch, twin.perf)
                with torch.no_grad():
                    ends.append(float(metric(_mid(a), maps)))
                    twin_ends.append(float(metric(twin.render(t), maps)))
                if i == 0 and h == STEPS[0]:
                    # One parameter per patch also gets enth compare's printed distance, to check the copy.
                    printed.append(engine.compare(patch, target_wav, twin.perf))
            row[f"engine_fd_{h}"] = (ends[1] - ends[0]) / (hi - lo)
            row[f"twin_fd_{h}"] = (twin_ends[1] - twin_ends[0]) / (hi - lo)
            row[f"engine_delta_{h}"] = ends[1] - ends[0]
            if printed:
                row["copy_vs_printed"] = max(abs(a - b) for a, b in zip(ends, printed))
        rows.append(row)
    return rows


def run(engine: Engine, count: int, out: pathlib.Path, seed: int = 1, moves: int = 2) -> dict:
    """Both checks over a pool of ``count`` generator patches; rows go to ``out`` as JSON lines, the summary is returned."""
    torch.set_num_threads(1)
    rng = random.Random(seed)
    metric = MetricV1(48_000.0)
    scratch = engine.dir
    cases = pool(engine, count, rng, strip_fx=True)
    rows = []
    with out.open("w", encoding="utf-8") as f:
        for case in cases:
            row = {"name": case["name"], "stripped": case["stripped"]}
            try:
                twin = Twin(engine, case["patch"], case["perf"])
            except OutOfScope as e:
                row.update(in_scope=False, reason=str(e))
                rows.append(row)
                f.write(json.dumps(row) + "\n")
                f.flush()
                continue
            groups = sorted({p.group for p in twin.params})
            checks = [dict(render_check(engine, twin, twin.theta0(), metric, scratch), move="none")]
            for g in groups:
                for _ in range(moves):
                    checks.append(dict(render_check(engine, twin, _moved(twin, g, rng, 0.15), metric, scratch), move=g))
            for _ in range(moves):
                checks.append(dict(render_check(engine, twin, _moved(twin, None, rng, 0.15), metric, scratch), move="all"))
            row.update(
                in_scope=True,
                cut=twin.scope.cut,
                params=[p.name for p in twin.params],
                probed=twin.scope.probed,
                notes=twin.scope.notes,
                stems=twin.stem_renders,
                render=checks,
                gradient=gradient_check(engine, twin, metric, rng, scratch),
            )
            rows.append(row)
            f.write(json.dumps(row) + "\n")
            f.flush()
    return summarise(rows)


def summarise(rows: list[dict], flat: float = 1e-4) -> dict:
    """The acceptance numbers: scope share, render fidelity per module, gradient sign agreement per module.

    A parameter is *live* at a half-width when the objective moves by more than ``flat`` between the two engine
    renders (the copy's own error against ``enth compare`` is a few 1e-4 in absolute terms, but it is common to
    both renders; what limits a difference is the engine's 32-bit audio, far below ``flat``).
    """
    raw = [r for r in rows if not r["stripped"]]
    inside = [r for r in rows if r.get("in_scope")]
    out = {
        "pool": len(raw),
        "in_scope_as_drawn": sum(1 for r in raw if r.get("in_scope")),
        "in_scope_with_fx_off": len(inside),
        "reasons": {},
        "render": {},
        "gradient": {},
        "jnd_v1": JND_V1,
    }
    for r in raw:
        if not r.get("in_scope"):
            key = r["reason"].split(":")[0]
            out["reasons"][key] = out["reasons"].get(key, 0) + 1
    for move in ("none",) + GROUPS + ("all",):
        vals = [c["objective"] for r in inside for c in r["render"] if c["move"] == move and not math.isnan(c["objective"])]
        snr = [c["snr_db"] for r in inside for c in r["render"] if c["move"] == move and not math.isnan(c["snr_db"])]
        if not vals:
            continue
        vals.sort()
        out["render"][move] = {
            "n": len(vals),
            "median": vals[len(vals) // 2],
            "p95": vals[min(int(0.95 * len(vals)), len(vals) - 1)],
            "max": vals[-1],
            "share_under_0.01_jnd": sum(1 for v in vals if v < 0.01 * JND_V1) / len(vals),
            "share_under_1_jnd": sum(1 for v in vals if v < JND_V1) / len(vals),
            "median_snr_db": sorted(snr)[len(snr) // 2] if snr else float("nan"),
            "min_snr_db": min(snr) if snr else float("nan"),
        }
    for g in GROUPS:
        gr = [x for r in inside for x in r["gradient"] if x["group"] == g]
        if not gr:
            continue
        block = {"params": len(gr), "max_copy_vs_printed": max((x["copy_vs_printed"] for x in gr if x["copy_vs_printed"] is not None), default=None)}
        for h in STEPS:
            have = [x for x in gr if f"engine_delta_{h}" in x]
            live = [x for x in have if abs(x[f"engine_delta_{h}"]) > flat]
            agree = [x for x in live if x["grad"] * x[f"engine_fd_{h}"] > 0]
            twin_agree = [x for x in live if x[f"twin_fd_{h}"] * x[f"engine_fd_{h}"] > 0]
            block[f"h={h}"] = {
                "live": len(live),
                "gradient_sign_agrees": len(agree),
                "share": len(agree) / len(live) if live else float("nan"),
                "twin_difference_sign_agrees": len(twin_agree),
                "twin_share": len(twin_agree) / len(live) if live else float("nan"),
            }
        out["gradient"][g] = block
    return out
