"""The measurement: gradient polish against CMA-ES polish, from the same finalists, at equal renders and equal time.

Per dev target, ``targets.prepare`` gives create's record and the clip it scored. For every finalist inside the
twin's scope, on the parameters ``enth match`` can free (so both arms move **the same parameters**; a route's depth
has no address there and is moved only in the separate ``depths`` arm):

* ``cmaes``: ``enth match --start <finalist> --free <those addresses>``, one long run whose trace gives the best
  distance after any number of renders (a shorter budget is a prefix of a longer one; checked per case);
* ``polish``: the gradient polish from the finalist;
* ``tail``: the same two from where CMA-ES stands after ``tail_start`` renders, which is the tail the polish is
  aimed at: the polish from that patch against CMA-ES simply continuing.

**Equal renders** reads CMA-ES at the polish's render count (stems, probes, the start's score and the checkpoints).
**Equal time** converts the CPU seconds of the twin's gradient steps (this process, single-threaded) into CMA-ES
renders at the CPU seconds per render that ``enth match --workers 1`` measured on the same target, adds the
polish's own renders one for one, and reads CMA-ES there. CPU seconds, not wall-clock: the laptop is shared, and a
loaded machine stretches wall-clock but not CPU time. (``equal_time_cli`` charges the polish's renders at what a
whole ``enth`` process costs instead, which is this harness's overhead and not the method's.)

Both arms decide by ``enth compare``'s ``logmel-l1/1`` (the CLI cannot score one patch by create's own objective;
docs/s2b-polish.md, "What the CLI lacks"). ``sound/1`` is read through ``enth compare --target <patch>`` after the
GR3 kit's register shift, for generator targets; it needs a patch, and CMA-ES's patch exists only where a run
ended, so those readings compare the polish with CMA-ES after ``tail_start`` renders (from the finalist) and at the
long run's end (the tail), and ``cmaes_patch_time_ratio`` says how much more time than the polish that gave it.
"""

from __future__ import annotations

import json
import math
import pathlib
import random

import torch

from . import scope as sc
from . import targets as tg
from .engine import Engine, read_wav
from .loss import MetricV1
from .polish import PolishCfg, cpu_seconds, metric_for, polish, warm_up
from .twin import note_key

MATCH_GROUPS = ("level", "svf", "adsr")


def curve_at(steps: list[dict], renders: float) -> float:
    """CMA-ES's best distance after ``renders`` renders, from the improvement points of a match trace."""
    best = steps[0]["best"]
    for s in steps:
        if s["renders"] <= renders:
            best = min(best, s["best"])
    return best


def sound(engine: Engine, case: dict, patch: dict) -> float | None:
    """``sound/1`` (percent) of a candidate against the target patch through the target's phrase, register-shifted."""
    if case["kind"] != "generator":
        return None
    target = json.loads(pathlib.Path(case["target_patch"]).read_text(encoding="utf-8"))
    heard = note_key(case["played"]["notes"][0]["note"])
    played = int(case["target_perf"]["notes"][0]["note"])
    try:
        out = engine.score(tg.register_shift(patch, heard - played), target, case["phrase"])
    except Exception:
        return None
    return out.get("sound")


def mfcc_mse(metric: MetricV1, engine: Engine, patch: dict, perf: dict, target: torch.Tensor) -> float:
    """The GR3 kit's independent reading, from this package's copy of the features: MFCC c0..c12 mean squared error
    between the engine's render of ``patch`` and the clip, at the middle resolution (one render, not counted)."""
    before = engine.renders
    audio, _ = engine.render(patch, perf)
    engine.renders = before
    mine = torch.from_numpy(0.5 * (audio[0] + audio[1]))[: target.shape[-1]]
    with torch.no_grad():
        a, b = metric.logmel(mine)[1], metric.logmel(target)[1]
    frames = min(a.shape[0], b.shape[0])
    bands = a.shape[1]
    k = torch.arange(13, dtype=a.dtype).unsqueeze(1)
    n = torch.arange(bands, dtype=a.dtype).unsqueeze(0)
    dct = torch.cos(math.pi * k * (n + 0.5) / bands) * math.sqrt(2.0 / bands)
    return float((((a[:frames] - b[:frames]) @ dct.T) ** 2).mean())


def one_finalist(engine: Engine, case: dict, candidate: dict, cfg: PolishCfg, long_budget: int, tail_start: int) -> dict:
    """Every arm for one finalist; a row of numbers (and nothing else) comes back."""
    patch, perf = candidate["patch"], case["played"]
    row = {"id": case["id"], "branch": candidate["branch"], "provenance": candidate["provenance"], "create_distance": candidate["distance"]}
    scope = sc.analyse(patch, perf)
    row["in_scope"] = scope.ok
    if not scope.ok:
        row["reasons"] = scope.reasons
        return row
    clip, _ = read_wav(case["clip"])
    target = torch.from_numpy(clip[0])
    metric = metric_for(48_000.0)
    free = [p.address() for p in scope.params if p.group in MATCH_GROUPS]
    row.update(cut=scope.cut, free=free, depths=[p.name for p in scope.params if p.group == "depth"], notes=scope.notes)
    if not free:
        row["in_scope"] = False
        row["reasons"] = ["nothing to move"]
        return row

    def arms(start: dict, tag: str, offset: int, cmaes_patch: dict, cmaes_renders: int) -> None:
        """Polish from ``start`` against the long CMA-ES run read ``offset`` renders in.

        ``cmaes_patch`` is CMA-ES's patch ``cmaes_renders`` renders after ``start``, for the readings that need a
        patch (``sound/1``, the MFCC error); ``cmaes_patch_time_ratio`` says how much more CPU time than the polish
        that patch had.
        """
        r = polish(engine, start, perf, case["clip"], target, cfg, groups=MATCH_GROUPS)
        per_render = row["cmaes_cpu_per_render"]
        # The polish's time in CMA-ES renders: its gradient steps' CPU time at CMA-ES's CPU time per render, plus
        # its own renders one for one. (Its renders go through one CLI process each here, which costs far more
        # than a render inside a search; "cli" is the same conversion with that overhead left in.)
        equal_time = r.twin_cpu_s / per_render + r.renders
        equal_time_cli = r.cpu_s / per_render
        row[tag] = {
            "start": r.start_distance,
            "polish": r.distance,
            "polish_renders": r.renders,
            "polish_cpu_s": r.cpu_s,
            "polish_twin_cpu_s": r.twin_cpu_s,
            "trace": r.trace,
            "polish_patch": r.patch,
            "cmaes_patch": cmaes_patch,
            "cmaes_equal_renders": min(curve_at(steps, offset + r.renders), r.start_distance),
            "cmaes_equal_time_renders": equal_time,
            "cmaes_equal_time": min(curve_at(steps, offset + equal_time), r.start_distance),
            "cmaes_equal_time_cli_renders": equal_time_cli,
            "cmaes_equal_time_cli": min(curve_at(steps, offset + equal_time_cli), r.start_distance),
            "cmaes_censored": offset + equal_time_cli > long_budget,
            "cmaes_patch_renders": cmaes_renders,
            "cmaes_patch_time_ratio": cmaes_renders / max(equal_time, 1e-9),
            "cmaes_patch_distance": min(curve_at(steps, offset + cmaes_renders), r.start_distance),
            "sound_start": sound(engine, case, start),
            "sound_polish": sound(engine, case, r.patch),
            "sound_cmaes": sound(engine, case, cmaes_patch),
            "mfcc_start": mfcc_mse(metric, engine, start, r_perf(case, target), target),
            "mfcc_polish": mfcc_mse(metric, engine, r.patch, r_perf(case, target), target),
            "mfcc_cmaes": mfcc_mse(metric, engine, cmaes_patch, r_perf(case, target), target),
        }

    # The long CMA-ES run: the curve every reading of this finalist uses.
    c0 = cpu_seconds()
    long_patch, long_rec = engine.match(patch, case["clip"], perf, free, long_budget)
    steps = long_rec["trace"]["steps"]
    row["cmaes_cpu_per_render"] = (cpu_seconds() - c0) / max(long_rec["renders"], 1)
    row["cmaes_long"] = {"budget": long_budget, "renders": long_rec["renders"], "distance": long_rec["distance"], "steps": steps, "runs": long_rec.get("runs")}
    # Where CMA-ES stands after tail_start renders: the from-finalist arm's CMA-ES patch, and the tail's start.
    tail_patch, tail_rec = engine.match(patch, case["clip"], perf, free, tail_start)
    row["tail_start"] = {"budget": tail_start, "distance": tail_rec["distance"], "prefix_of_long": abs(tail_rec["distance"] - curve_at(steps, tail_start)) < 1e-9}
    arms(patch, "from_finalist", 0, tail_patch, tail_start)
    # The tail: the polish from CMA-ES's patch against CMA-ES continuing to the long run's end.
    arms(tail_patch, "tail", tail_start, long_patch, long_budget - tail_start)
    if row["depths"]:
        r = polish(engine, patch, perf, case["clip"], target, cfg)
        row["with_depths"] = {
            "start": r.start_distance, "polish": r.distance, "renders": r.renders, "cpu_s": r.cpu_s,
            "twin_cpu_s": r.twin_cpu_s, "polish_patch": r.patch, "sound_polish": sound(engine, case, r.patch),
        }
    return row


def r_perf(case: dict, target: torch.Tensor) -> dict:
    """The played performance at the clip's length."""
    return dict(case["played"], dur_s=target.shape[-1] / 48_000.0)


def run(
    engine: Engine,
    cases: list[dict],
    out: pathlib.Path,
    cfg: PolishCfg | None = None,
    top: int = 2,
    long_budget: int = 2000,
    tail_start: int = 1000,
) -> None:
    """Every finalist of every case; one JSON line each, appended (finished finalists are skipped on a rerun)."""
    torch.set_num_threads(1)
    warm_up()
    cfg = cfg or PolishCfg()
    done = set()
    if out.exists():
        for line in out.read_text(encoding="utf-8").splitlines():
            r = json.loads(line)
            done.add((r["id"], r["branch"]))
    with out.open("a", encoding="utf-8") as f:
        for case in cases:
            record = json.loads(pathlib.Path(case["record"]).read_text(encoding="utf-8"))
            for candidate in tg.finalists(record, top):
                if (case["id"], candidate["branch"]) in done:
                    continue
                try:
                    row = one_finalist(engine, case, candidate, cfg, long_budget, tail_start)
                except Exception as e:  # one failed finalist must not lose the run; the row says what happened
                    row = {"id": case["id"], "branch": candidate["branch"], "in_scope": None, "error": repr(e)[:400]}
                f.write(json.dumps(row) + "\n")
                f.flush()


# ----- statistics ------------------------------------------------------------------------------------------------


def bootstrap(values: list[float], clusters: list | None = None, seed: int = 1, draws: int = 5_000) -> tuple[float, float, float]:
    """The mean and its 95 % percentile-bootstrap interval.

    With ``clusters`` (one label per value: the target's id) whole targets are resampled, because a target's two
    finalists are not independent observations.
    """
    if not values:
        return (float("nan"),) * 3
    rng = random.Random(seed)
    if clusters is None:
        groups = [[v] for v in values]
    else:
        by_label: dict = {}
        for v, c in zip(values, clusters):
            by_label.setdefault(c, []).append(v)
        groups = list(by_label.values())
    n = len(groups)
    means = []
    for _ in range(draws):
        total, count = 0.0, 0
        for _ in range(n):
            g = groups[rng.randrange(n)]
            total += sum(g)
            count += len(g)
        means.append(total / count)
    means.sort()
    return sum(values) / len(values), means[int(0.025 * draws)], means[int(0.975 * draws) - 1]


def sign_test(wins: int, losses: int) -> float:
    """The exact two-sided sign test's p-value (ties dropped)."""
    n = wins + losses
    if n == 0:
        return 1.0
    k = min(wins, losses)
    tail = sum(math.comb(n, i) for i in range(k + 1)) / 2.0**n
    return min(1.0, 2.0 * tail)


def summarise(rows: list[dict], tie: float = 5e-5) -> dict:
    """Per arm pairing: mean paired difference (CMA-ES minus polish, so positive favours the polish) with its
    interval, wins, ties and losses, and the sign test. ``tie`` is half of what ``enth compare`` prints."""
    inside = [r for r in rows if r.get("in_scope")]
    out = {
        "finalists": len(rows),
        "in_scope": len(inside),
        "out_of_scope": sum(1 for r in rows if r.get("in_scope") is False),
        "errors": sum(1 for r in rows if r.get("in_scope") is None),
        "targets_with_a_finalist_in_scope": len({r["id"] for r in inside}),
        "reasons": {},
    }
    for r in rows:
        for reason in r.get("reasons", []):
            key = reason.split(":")[0]
            out["reasons"][key] = out["reasons"].get(key, 0) + 1
    for tag in ("from_finalist", "tail"):
        pairs = [(r["id"], r[tag]) for r in inside if tag in r]
        ids = [i for i, _ in pairs]
        rs = [x for _, x in pairs]
        block = {"n": len(rs), "targets": len(set(ids))}

        def paired(a: str, b: str, need_both: bool = True) -> tuple[list[float], list]:
            keep = [(i, x) for i, x in pairs if x.get(a) is not None and x.get(b) is not None]
            return [x[a] - x[b] for _, x in keep], [i for i, _ in keep]

        for name, key in (("equal_renders", "cmaes_equal_renders"), ("equal_time", "cmaes_equal_time"), ("equal_time_cli", "cmaes_equal_time_cli")):
            diff = [x[key] - x["polish"] for x in rs]
            wins = sum(1 for d in diff if d > tie)
            losses = sum(1 for d in diff if d < -tie)
            mean, lo, hi = bootstrap(diff, ids)
            block[name] = {
                "mean_cmaes_minus_polish": mean, "ci95": [lo, hi], "polish_wins": wins, "ties": len(diff) - wins - losses,
                "polish_loses": losses, "sign_test_p": sign_test(wins, losses),
            }
        for name, key in (("polish", "polish"), ("cmaes_equal_renders", "cmaes_equal_renders"), ("cmaes_equal_time", "cmaes_equal_time")):
            gain = [x["start"] - x[key] for x in rs]
            mean, lo, hi = bootstrap(gain, ids)
            rel = sorted((x["start"] - x[key]) / x["start"] for x in rs if x["start"] > 0)
            block[f"gain_{name}"] = {
                "mean": mean, "ci95": [lo, hi], "mean_relative": sum(rel) / len(rel) if rel else float("nan"),
                "median_relative": rel[len(rel) // 2] if rel else float("nan"), "improved": sum(1 for g in gain if g > tie),
            }
        for a, b, name in (("sound_polish", "sound_cmaes", "sound1_polish_minus_cmaes_patch"), ("sound_polish", "sound_start", "sound1_polish_minus_start"), ("sound_cmaes", "sound_start", "sound1_cmaes_patch_minus_start")):
            d, who = paired(a, b)
            mean, lo, hi = bootstrap(d, who)
            up, down = sum(1 for v in d if v > 0.05), sum(1 for v in d if v < -0.05)
            block[name] = {"n": len(d), "mean": mean, "ci95": [lo, hi], "up": up, "down": down, "sign_test_p": sign_test(up, down)}
        for a, b, name in (("mfcc_cmaes", "mfcc_polish", "mfcc_cmaes_minus_polish"), ("mfcc_start", "mfcc_polish", "mfcc_start_minus_polish"), ("mfcc_start", "mfcc_cmaes", "mfcc_start_minus_cmaes")):
            d, who = paired(a, b)
            mean, lo, hi = bootstrap(d, who)
            block[name] = {"n": len(d), "mean": mean, "ci95": [lo, hi], "positive": sum(1 for v in d if v > 0), "negative": sum(1 for v in d if v < 0)}
        if rs:
            block["polish_renders_mean"] = sum(x["polish_renders"] for x in rs) / len(rs)
            block["polish_cpu_s_mean"] = sum(x["polish_cpu_s"] for x in rs) / len(rs)
            block["polish_twin_cpu_s_mean"] = sum(x["polish_twin_cpu_s"] for x in rs) / len(rs)
            block["equal_time_renders_mean"] = sum(x["cmaes_equal_time_renders"] for x in rs) / len(rs)
            block["equal_time_cli_renders_mean"] = sum(x["cmaes_equal_time_cli_renders"] for x in rs) / len(rs)
            block["censored"] = sum(1 for x in rs if x["cmaes_censored"])
            block["cmaes_patch_time_ratio_mean"] = sum(x["cmaes_patch_time_ratio"] for x in rs) / len(rs)
            diff = [x["cmaes_patch_distance"] - x["polish"] for x in rs]
            mean, lo, hi = bootstrap(diff, ids)
            block["cmaes_patch_minus_polish"] = {"mean": mean, "ci95": [lo, hi]}
        out[tag] = block
    if inside:
        out["cmaes_cpu_per_render_mean"] = sum(r["cmaes_cpu_per_render"] for r in inside) / len(inside)
        out["params_mean"] = sum(len(r["free"]) for r in inside) / len(inside)
    deep = [r["with_depths"] for r in inside if "with_depths" in r]
    if deep:
        same = [r["from_finalist"]["polish"] - r["with_depths"]["polish"] for r in inside if "with_depths" in r and "from_finalist" in r]
        mean, lo, hi = bootstrap(same, [r["id"] for r in inside if "with_depths" in r and "from_finalist" in r])
        out["with_depths"] = {"n": len(deep), "mean_gain_over_polish_without_depths": mean, "ci95": [lo, hi]}
    out["prefix_property_holds"] = sum(1 for r in inside if r.get("tail_start", {}).get("prefix_of_long"))
    return out
