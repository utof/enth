"""The second reading: the polish under create's own objective, against what create's own search still buys.

``measure`` compares the two polishes under ``logmel-l1/1``, the only objective the CLI scores one patch by. But
create minimises ``logmel-pool85-robust/1``, and a finalist that is optimal there is not optimal under
``logmel-l1/1``: polishing it by the wrong measure moves it away from where ``sound/1`` judges. So this module
polishes by a copy of create's objective (``loss.CreateObjective``, clean uploads only), which is first checked
against the exact distances ``enth create`` recorded for its own candidates.

* **The polish**: from each in-scope finalist, the twin descends the copy; every checkpoint is rendered by the
  engine and judged by the copy **on the engine's audio**. (The engine renders and the engine's audio decides, but
  the number is computed here, because ``enth`` has no command that scores one patch by create's objective. That is
  the flag this lane asks for; until it exists this reading is provisional.)
* **Create continued**, read from the record itself: the finalist's own trace gives its best distance after every
  round, by the real objective, so what create's search bought in its last ``window`` renders is known exactly. By
  diminishing returns that bounds what the next ``window`` renders would buy.
* **The judge neither optimises**: ``sound/1`` through ``enth compare``, before and after.
"""

from __future__ import annotations

import json
import pathlib

import torch

from . import scope as sc
from . import targets as tg
from .engine import Engine, read_wav
from .loss import CreateObjective
from .measure import MATCH_GROUPS, bootstrap, sign_test, sound
from .polish import PolishCfg, metric_for, polish_with, warm_up


def create_tail(candidate: dict, window: int) -> dict:
    """What the finalist's own search gained over the job's last ``window`` renders (the record's exact numbers)."""
    trace = candidate["trace"]
    end = trace[-1]["job_renders"]
    before = [t for t in trace if t["job_renders"] <= end - window]
    return {
        "job_renders": end,
        "final": trace[-1]["best"],
        "before_window": before[-1]["best"] if before else None,
        "gain_in_window": (before[-1]["best"] - trace[-1]["best"]) if before else None,
    }


def one_finalist(engine: Engine, case: dict, record: dict, candidate: dict, cfg: PolishCfg, window: int) -> dict:
    patch, perf = candidate["patch"], case["played"]
    row = {"id": case["id"], "branch": candidate["branch"], "provenance": candidate["provenance"], "recorded": candidate["distance"]}
    clip, _ = read_wav(case["clip"])
    objective = CreateObjective(metric_for(48_000.0), torch.from_numpy(clip[0]), record)
    scope = sc.analyse(patch, perf)
    row.update(in_scope=scope.ok, objective_supported=objective.supported, tail=create_tail(candidate, window))
    if not scope.ok:
        row["reasons"] = scope.reasons
        return row
    if not objective.supported:
        row["in_scope"] = False
        row["reasons"] = ["upload with damage: the objective's copy does not cover it"]
        return row

    def judge(p: dict, twin_perf: dict) -> float:
        audio, _ = engine.render(p, twin_perf)
        with torch.no_grad():
            return float(objective(torch.from_numpy(0.5 * (audio[0] + audio[1]))))

    row["depths"] = [p.name for p in scope.params if p.group == "depth"]
    row["sound_start"] = sound(engine, case, patch)
    for tag, groups in (("same_parameters", MATCH_GROUPS), ("with_depths", None)):
        if tag == "with_depths" and not row["depths"]:
            continue
        r = polish_with(engine, patch, perf, objective.frames, objective, judge, cfg, groups)
        row[tag] = {
            "start": r.start_distance,
            "polish": r.distance,
            "renders": r.renders,
            "cpu_s": r.cpu_s,
            "twin_cpu_s": r.twin_cpu_s,
            "moved": r.moved,
            "trace": r.trace,
            "polish_patch": r.patch,
            "sound_polish": sound(engine, case, r.patch),
        }
    row["copy_error"] = abs(row["same_parameters"]["start"] - candidate["distance"])
    return row


def run(engine: Engine, cases: list[dict], out: pathlib.Path, cfg: PolishCfg | None = None, top: int = 2, window: int = 1000) -> None:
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
                    row = one_finalist(engine, case, record, candidate, cfg, window)
                except Exception as e:
                    row = {"id": case["id"], "branch": candidate["branch"], "in_scope": None, "error": repr(e)[:400]}
                f.write(json.dumps(row) + "\n")
                f.flush()


def summarise(rows: list[dict], tie: float = 2e-4) -> dict:
    """Polish gain against create's own gain in its last window, both on create's objective; ``sound/1`` beside.

    ``tie`` is the copy's measured error against the recorded distances: a difference under it is not a difference.
    """
    inside = [r for r in rows if r.get("in_scope") and "same_parameters" in r]
    out = {
        "finalists": len(rows),
        "in_scope": len(inside),
        "targets": len({r["id"] for r in inside}),
        "max_copy_error": max((r["copy_error"] for r in inside), default=None),
    }
    for tag in ("same_parameters", "with_depths"):
        rs = [r for r in inside if tag in r]
        if not rs:
            continue
        gain = [r[tag]["start"] - r[tag]["polish"] for r in rs]
        rel = [(r[tag]["start"] - r[tag]["polish"]) / r[tag]["start"] for r in rs if r[tag]["start"] > 0]
        tails = [r["tail"]["gain_in_window"] for r in rs if r["tail"]["gain_in_window"] is not None]
        paired = [(r[tag]["start"] - r[tag]["polish"]) - r["tail"]["gain_in_window"] for r in rs if r["tail"]["gain_in_window"] is not None]
        wins = sum(1 for d in paired if d > tie)
        losses = sum(1 for d in paired if d < -tie)
        snd = [r[tag]["sound_polish"] - r["sound_start"] for r in rs if r[tag].get("sound_polish") is not None and r.get("sound_start") is not None]
        up = sum(1 for d in snd if d > 0.05)
        down = sum(1 for d in snd if d < -0.05)
        g, glo, ghi = bootstrap(gain)
        t, tlo, thi = bootstrap(tails)
        d, dlo, dhi = bootstrap(paired)
        s, slo, shi = bootstrap(snd)
        out[tag] = {
            "n": len(rs),
            "improved": sum(1 for x in gain if x > tie),
            "polish_gain": {"mean": g, "ci95": [glo, ghi], "mean_relative": sum(rel) / len(rel) if rel else None},
            "create_last_window_gain": {"n": len(tails), "mean": t, "ci95": [tlo, thi]},
            "polish_minus_create_window": {"mean": d, "ci95": [dlo, dhi], "polish_wins": wins, "ties": len(paired) - wins - losses, "polish_loses": losses, "sign_test_p": sign_test(wins, losses)},
            "sound1_change": {"n": len(snd), "mean": s, "ci95": [slo, shi], "up": up, "down": down, "sign_test_p": sign_test(up, down)},
            "renders_mean": sum(r[tag]["renders"] for r in rs) / len(rs),
            "cpu_s_mean": sum(r[tag]["cpu_s"] for r in rs) / len(rs),
        }
    return out
