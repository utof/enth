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
        ids = [r["id"] for r in rs]
        with_tail = [r["id"] for r in rs if r["tail"]["gain_in_window"] is not None]
        with_sound = [r["id"] for r in rs if r[tag].get("sound_polish") is not None and r.get("sound_start") is not None]
        g, glo, ghi = bootstrap(gain, ids)
        t, tlo, thi = bootstrap(tails, with_tail)
        d, dlo, dhi = bootstrap(paired, with_tail)
        s, slo, shi = bootstrap(snd, with_sound)
        out[tag] = {
            "n": len(rs),
            "improved": sum(1 for x in gain if x > tie),
            "polish_gain": {"mean": g, "ci95": [glo, ghi], "mean_relative": sum(rel) / len(rel) if rel else None, "median_relative": sorted(rel)[len(rel) // 2] if rel else None},
            "create_last_window_gain": {"n": len(tails), "mean": t, "ci95": [tlo, thi]},
            "polish_minus_create_window": {"mean": d, "ci95": [dlo, dhi], "polish_wins": wins, "ties": len(paired) - wins - losses, "polish_loses": losses, "sign_test_p": sign_test(wins, losses)},
            "sound1_change": {"n": len(snd), "mean": s, "ci95": [slo, shi], "up": up, "down": down, "sign_test_p": sign_test(up, down)},
            "renders_mean": sum(r[tag]["renders"] for r in rs) / len(rs),
            "cpu_s_mean": sum(r[tag]["cpu_s"] for r in rs) / len(rs),
        }
    return out


# ----- create continued, from a longer run of the same job --------------------------------------------------------


def continued(engine: Engine, cases_dir: pathlib.Path, rows: list[dict], out: pathlib.Path, budget: int = 4000, longer: int = 5000) -> list[dict]:
    """For every polished finalist: where the same branch stands in a ``longer`` run of the same create job.

    ``enth create``'s schedule never depends on its budget, so the ``longer`` run's first ``budget`` renders are the
    shorter run (checked per row: ``prefix``), and the branch's distance at the end is what create's own search
    made of the extra renders, by the real objective. ``sound/1`` of its patch is read through the engine. Rows
    are cached in ``out``.
    """
    done = {}
    if out.exists():
        for line in out.read_text(encoding="utf-8").splitlines():
            r = json.loads(line)
            done[(r["id"], r["branch"])] = r
    result = []
    with out.open("a", encoding="utf-8") as f:
        for row in rows:
            if not row.get("in_scope") or "same_parameters" not in row:
                continue
            key = (row["id"], row["branch"])
            if key in done:
                result.append(done[key])
                continue
            base = cases_dir / row["id"]
            long_path = base / f"create-b{longer}-s1.json"
            case_path = base / f"case-b{budget}-s1.json"
            if not long_path.exists() or not case_path.exists():
                continue
            case = json.loads(case_path.read_text(encoding="utf-8"))
            short = json.loads(pathlib.Path(case["record"]).read_text(encoding="utf-8"))
            record = json.loads(long_path.read_text(encoding="utf-8"))
            candidate = next(c for c in record["candidates"] if c["branch"] == row["branch"])
            at_budget = [t for t in candidate["trace"] if t["job_renders"] <= short["renders"]]
            item = {
                "id": row["id"],
                "branch": row["branch"],
                "renders_short": short["renders"],
                "renders_long": record["renders"],
                "stop_long": record["stop"],
                "prefix": bool(at_budget) and abs(at_budget[-1]["best"] - row["recorded"]) < 1e-12,
                "branch_renders_added": candidate["renders"] - next(c for c in short["candidates"] if c["branch"] == row["branch"])["renders"],
                "distance_short": row["recorded"],
                "distance_long": candidate["distance"],
                "sound_long": sound(engine, case, candidate["patch"]),
            }
            f.write(json.dumps(item) + "\n")
            f.flush()
            result.append(item)
    return result


def summarise_continued(rows: list[dict], cont: list[dict], tie: float = 2e-4) -> dict:
    """The polish against create continued, paired by finalist, on create's objective and on ``sound/1``."""
    by_key = {(c["id"], c["branch"]): c for c in cont if c["prefix"]}
    out = {"pairs_with_a_longer_run": len(cont), "prefix_holds": len(by_key)}
    for tag in ("same_parameters", "with_depths"):
        pairs = [(r, by_key[(r["id"], r["branch"])]) for r in rows if r.get("in_scope") and tag in r and (r["id"], r["branch"]) in by_key]
        if not pairs:
            continue
        polish_gain = [r[tag]["start"] - r[tag]["polish"] for r, _ in pairs]
        create_gain = [c["distance_short"] - c["distance_long"] for _, c in pairs]
        diff = [p - c for p, c in zip(polish_gain, create_gain)]
        wins = sum(1 for d in diff if d > tie)
        losses = sum(1 for d in diff if d < -tie)
        snd = [
            r[tag]["sound_polish"] - c["sound_long"]
            for r, c in pairs
            if r[tag].get("sound_polish") is not None and c.get("sound_long") is not None
        ]
        snd_create = [c["sound_long"] - r["sound_start"] for r, c in pairs if c.get("sound_long") is not None and r.get("sound_start") is not None]
        up = sum(1 for d in snd if d > 0.05)
        down = sum(1 for d in snd if d < -0.05)
        ids = [r["id"] for r, _ in pairs]
        pg, plo, phi = bootstrap(polish_gain, ids)
        cg, clo, chi = bootstrap(create_gain, ids)
        dg, dlo, dhi = bootstrap(diff, ids)
        sg, slo, shi = bootstrap(snd, [r["id"] for r, c in pairs if r[tag].get("sound_polish") is not None and c.get("sound_long") is not None])
        scg, sclo, schi = bootstrap(snd_create, [r["id"] for r, c in pairs if c.get("sound_long") is not None and r.get("sound_start") is not None])
        out[tag] = {
            "n": len(pairs),
            "polish_gain": {"mean": pg, "ci95": [plo, phi]},
            "create_continued_gain": {"mean": cg, "ci95": [clo, chi], "improved": sum(1 for x in create_gain if x > tie)},
            "polish_minus_create": {"mean": dg, "ci95": [dlo, dhi], "polish_wins": wins, "ties": len(diff) - wins - losses, "polish_loses": losses, "sign_test_p": sign_test(wins, losses)},
            "sound1_polish_minus_create": {"n": len(snd), "mean": sg, "ci95": [slo, shi], "polish_higher": up, "polish_lower": down, "sign_test_p": sign_test(up, down)},
            "sound1_create_continued_minus_start": {"n": len(snd_create), "mean": scg, "ci95": [sclo, schi]},
            "branch_renders_added_mean": sum(c["branch_renders_added"] for _, c in pairs) / len(pairs),
        }
    return out
