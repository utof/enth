#!/usr/bin/env python3
"""base0's job files for the GR3 kit (lane BAS, S2b, 2026-12-05). Standard library only.

`base0` (docs/s2b-eval.md) is create as it stood before S2b's first change, with v0-b and the v1 bank, run once at
the gate's tier. This script writes `enth.gr3-job/1` files by hand, the way lanes TPL and CRO did, because the kit's
own selection support for lane EVD's sets is lane EVB's and does not exist yet. It is a record of how base0's runs
were made, not a part of the kit.

    mk_jobs.py freeze-gr3-dev --repo REPO --out DIR     the GR3 dev presets' frozen bytes, out of git history
    mk_jobs.py flash   --src SRC --gr3-frozen DIR --bank BANK --out OUT [--workers 8]
    mk_jobs.py budgets --out OUT [--machine TEXT]       c_t and Q_t from the flash tier's seed-1 records
    mk_jobs.py quality --src SRC --gr3-frozen DIR --bank BANK --out OUT [--workers 10] [--chunk 4]

SRC is a tree that holds `content/s2b-eval/` and `content/gr3/synth.toml`. OUT gets `jobs/<run>.json`,
`jobs/flash.list`, `jobs/quality.list`, and the runs go to `runs/<run>.jsonl` (run.sh beside this file runs them).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import pathlib
import subprocess
import sys
import tomllib

OBJECTIVE = "logmel-pool85-robust/1"  # create's objective before lane CRO's guard (the gain table's row 0)
FLASH_MARKS = [250, 500, 1000, 2000, 4000]
QUALITY_MARKS = [8000, 16000, 32000, 64000, 128000]
CAP = 128000
B_AB = 4000.0  # CPU-seconds: the 10-minute reading
B_GATE = 6000.0  # the 15-minute reading
CFG = {  # create's defaults (docs/gr3.md, "Chosen: create's defaults, unchanged")
    "k": 8,
    "first_rung": 50,
    "eta": 2,
    "finalists": 2,
    "neighbours": 16,
    "min_spread": 0.25,
    "lambda": 0,
    "score_s": 3.0,
}


def sha256_file(p: pathlib.Path) -> str:
    return hashlib.sha256(p.read_bytes()).hexdigest()


def freeze_gr3_dev(repo: pathlib.Path, out: pathlib.Path) -> None:
    """Write each GR3 dev preset's bytes as `synth.toml` lists them (the files moved on 2026-10-26, commit e194910)."""
    synth = tomllib.loads((repo / "content/gr3/synth.toml").read_text(encoding="utf-8"))
    out.mkdir(parents=True, exist_ok=True)
    done = {}
    for t in synth["target"]:
        if t.get("split") != "dev" or t["kind"] == "generator" or t["stem"] in done:
            continue
        want = t["sha256"]
        revs = subprocess.run(
            ["git", "-C", str(repo), "log", "--format=%H", "--", t["file"]], check=True, capture_output=True, text=True
        ).stdout.split()
        for rev in revs:
            blob = subprocess.run(["git", "-C", str(repo), "show", f"{rev}:{t['file']}"], capture_output=True).stdout
            if hashlib.sha256(blob).hexdigest() == want:
                (out / f"{t['stem']}.patch.json").write_bytes(blob)
                done[t["stem"]] = rev
                break
        else:
            sys.exit(f"no commit holds {t['file']} with SHA-256 {want}")
    for stem, rev in sorted(done.items()):
        print(f"{stem}: frozen bytes from {rev[:7]}")


def load_sets(src: pathlib.Path, frozen: pathlib.Path):
    sets_path = src / "content/s2b-eval/sets.toml"
    synth_path = src / "content/gr3/synth.toml"
    sets = tomllib.loads(sets_path.read_text(encoding="utf-8"))
    synth = tomllib.loads(synth_path.read_text(encoding="utf-8"))

    def job_target(t: dict, file: pathlib.Path | None) -> dict:
        v = {"id": t["id"], "split": "dev", "kind": "generator" if t["kind"] == "generator" else "preset"}
        if t["kind"] == "generator":
            v.update(level=t["level"], phrase=t["phrase"], code=t["code"], fingerprint=t["fingerprint"])
        else:
            v.update(file=str(file), sha256=t["sha256"], perf=t["perf"])
        return v

    groups: dict[str, list[dict]] = {"pairs": [], "gr3dev": [], "bass": [], "gen": []}
    for t in sets["target"]:
        if t["split"] == "test":
            continue  # sealed: no create run includes a test target before T3
        key = {"pairs": "pairs", "bass": "bass", "synth-gen": "gen"}[t["set"]]
        groups[key].append(job_target(t, (src / t["file"]).resolve() if "file" in t else None))
    for t in synth["target"]:
        if t.get("split") != "dev":
            continue
        file = (frozen / f"{t['stem']}.patch.json").resolve() if t["kind"] != "generator" else None
        groups["gr3dev"].append(job_target(t, file))
    want = {"pairs": 23, "gr3dev": 30, "bass": 30, "gen": 60}
    got = {k: len(v) for k, v in groups.items()}
    if got != want:
        sys.exit(f"the sets hold {got}, expected {want}")
    hashes = {"sets.toml": sha256_file(sets_path), "synth.toml": sha256_file(synth_path)}
    return sets, groups, hashes


def write_job(out: pathlib.Path, run_id: str, targets: list[dict], args, seed: int, header: dict, **kw) -> None:
    job = {
        "schema": "enth.gr3-job/1",
        "run_id": run_id,
        "out": str(out / "runs" / f"{run_id}.jsonl"),
        "patches_out": str(out / "runs" / f"{run_id}.patches.jsonl"),
        "arm": "B",  # create's product configuration: its own portfolio plus v0-b's starts
        "mode": "renders",
        "workers": args.workers,
        "cfg": dict(CFG, seed=seed),
        "bank": str(pathlib.Path(args.bank).resolve()),
        "proposals": str(out / "proposals" / f"{run_id}.json"),
        # "templates" absent: create's own three plus every enabled S2a template (the product's list)
        "objective": OBJECTIVE,
        "split": "dev",
        "header": header,
        "targets": targets,
    }
    job.update(kw)
    (out / "jobs").mkdir(parents=True, exist_ok=True)
    (out / "jobs" / f"{run_id}.json").write_text(json.dumps(job, indent=1) + "\n", encoding="utf-8")


def base_header(args, hashes: dict, tier: str, group: str, seed: int) -> dict:
    return {
        "lane": "BAS",
        "arm_name": "base0",
        "tier": tier,
        "set": group,
        "seed": seed,
        "sets": hashes,
        "bank_sha256": sha256_file(pathlib.Path(args.bank)),
        "note": "base0 (docs/s2b-eval.md): create before S2b's first change, objective "
        + OBJECTIVE
        + ", v0-b's proposals (arm B), the v1 bank, create's default settings and template list",
    }


def flash(args) -> None:
    out = pathlib.Path(args.out)
    sets, groups, hashes = load_sets(pathlib.Path(args.src), pathlib.Path(args.gr3_frozen))
    gate = sets["seeds"]["gate"]
    seeds = {"pairs": gate["pairs"], "gr3dev": gate["gr3_dev"], "bass": gate["bass"], "gen": gate["synth"]}
    names = []
    # Seed 1 first: the budgets (c_t) need only those.
    order = [(g, s) for s in (1, 2, 3) for g in ("pairs", "gr3dev", "bass", "gen") if s in seeds[g]]
    for g, s in order:
        run_id = f"base0-flash-{g}-s{s}"
        write_job(
            out, run_id, groups[g], args, s, base_header(args, hashes, "flash", g, s),
            budget=4000, marks=[float(m) for m in FLASH_MARKS],
        )
        names.append(run_id)
    (out / "jobs" / "flash.list").write_text("\n".join(names) + "\n", encoding="utf-8")
    print(f"flash: {len(names)} jobs, {sum(len(groups[g]) for g, _ in order)} runs")


def read_records(path: pathlib.Path) -> list[dict]:
    return [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines() if line.strip()]


def budgets(args) -> None:
    """c_t = this process's CPU seconds over the timed window / renders, in the flash tier's seed-1 run."""
    out = pathlib.Path(args.out)
    table = {}
    for path in sorted((out / "runs").glob("base0-flash-*-s1.jsonl")):
        for r in read_records(path):
            if r.get("record") != "target":
                continue
            renders, cpu = r["final"]["renders"], r["machine"]["cpu_s"]
            c = cpu / renders
            table[r["target"]["id"]] = {
                "c_t": round(c, 6),
                "renders": renders,
                "cpu_s": round(cpu, 3),
                "q_ab": min(CAP, math.floor(B_AB / c)),
                "q_gate": min(CAP, math.floor(B_GATE / c)),
                "run": r["run_id"],
            }
    doc = {
        "schema": "enth.s2b-base0-budgets/1",
        "rule": "Q_t = min(128000, floor(B / c_t)); B = 4000 (q_ab) and 6000 (q_gate) CPU-seconds",
        "machine": args.machine,
        "targets": table,
    }
    (out / "budgets.json").write_text(json.dumps(doc, indent=1) + "\n", encoding="utf-8")
    cs = sorted(v["c_t"] for v in table.values())
    print(f"budgets: {len(table)} targets, c_t {cs[0] * 1e3:.1f} to {cs[-1] * 1e3:.1f} ms, median {cs[len(cs) // 2] * 1e3:.1f}")


def quality(args) -> None:
    out = pathlib.Path(args.out)
    sets, groups, hashes = load_sets(pathlib.Path(args.src), pathlib.Path(args.gr3_frozen))
    table = json.loads((out / "budgets.json").read_text(encoding="utf-8"))["targets"]
    by_id = {t["id"]: (g, t) for g in ("pairs", "bass", "gen") for t in groups[g]}
    core = sets["quality"]["q48_interim"]  # the ds2 half does not exist yet
    q24 = set(sets["quality"]["q24_interim"])
    picked = []
    for tid in core:
        g, t = by_id[tid]
        b = table[tid]
        picked.append((g, dict(t, budget=b["q_gate"]), b))
    # Q24 first, so the core every A/B reads is whole before the rest starts.
    picked.sort(key=lambda p: p[1]["id"] not in q24)
    names = []
    for i in range(0, len(picked), args.chunk):
        part = picked[i : i + args.chunk]
        run_id = f"base0-quality-{i // args.chunk + 1:02d}"
        marks = sorted({float(m) for m in FLASH_MARKS + QUALITY_MARKS} | {float(b["q_ab"]) for _, _, b in part})
        header = base_header(args, hashes, "quality: Q48 (interim) at the 15-minute budget", "q48_interim", 1)
        header["budgets"] = {t["id"]: {"c_t": b["c_t"], "q_ab": b["q_ab"], "q_gate": b["q_gate"]} for _, t, b in part}
        header["q24"] = [t["id"] for _, t, _ in part if t["id"] in q24]
        header["marks_note"] = "every target's 10-minute budget is a mark of the chunk; its own cap is its 15-minute budget"
        write_job(out, run_id, [t for _, t, _ in part], args, 1, header, marks=marks)
        names.append(run_id)
    (out / "jobs" / "quality.list").write_text("\n".join(names) + "\n", encoding="utf-8")
    total = sum(b["q_gate"] * b["c_t"] for _, _, b in picked)
    print(f"quality: {len(names)} jobs, {len(picked)} targets, about {total / 3600:.1f} CPU-hours at the flash run's c_t")


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("cmd", choices=["freeze-gr3-dev", "flash", "budgets", "quality"])
    ap.add_argument("--repo")
    ap.add_argument("--src")
    ap.add_argument("--gr3-frozen")
    ap.add_argument("--bank")
    ap.add_argument("--out", required=True)
    ap.add_argument("--workers", type=int, default=8)
    ap.add_argument("--chunk", type=int, default=4)
    ap.add_argument("--machine", default="")
    args = ap.parse_args()
    if args.cmd == "freeze-gr3-dev":
        freeze_gr3_dev(pathlib.Path(args.repo), pathlib.Path(args.out))
    elif args.cmd == "flash":
        flash(args)
    elif args.cmd == "budgets":
        budgets(args)
    else:
        quality(args)


if __name__ == "__main__":
    main()
