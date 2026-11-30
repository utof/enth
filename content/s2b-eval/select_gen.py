#!/usr/bin/env python3
"""content/s2b-eval/select_gen.py: draw the generator-v1 half of the synthetic create targets (lane EVD, 2026-11-30).

It re-runs the selection rule of sets.toml's [generator] table and prints the accepted targets as JSON. Nothing is
rendered through create, scored or listened to: the only filters are the ones below, fixed before the first draw.

For each split (dev, then test) and level 2..5, try k = 1, 2, ... in order with
    seed = base(split) + 10000 * level + k        (dev 770300000000, test 770400000000: inside GR3's seed block,
                                                   which no training set, bank or prior has ever drawn)
and accept the seed unless
  (1) enth refuses the round (a silent target);
  (2) the generator picked a two-note phrase (create hears and plays one note; GR3 keeps the two-note stratum);
  (3) its fingerprint equals an accepted target's, a GR3 target's (test or dev), GR1's or a golden challenge's;
  (4) it is within one minimum step (docs/challenge.md) of an accepted target of the same level, here or in GR3
      (test and dev): the rule and the steps are content/gr3/check.py's, imported from there.
Stop at the level's count. Level 1 is left out: it has 14 distinct targets and all are GR3's.

Run (6 to 25 minutes, depending on the build and the machine):
    python3 content/s2b-eval/select_gen.py --enth <an enth build> [--jobs 4] > selected.json
Generator v1 is frozen, so any build that has it gives the same codes and fingerprints.
"""
from __future__ import annotations

import argparse
import json
import math
import subprocess
import sys
import tomllib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
GR3 = REPO / "content" / "gr3"
BASE = {"dev": 770_300_000_000, "test": 770_400_000_000}
COUNTS = {"dev": {2: 6, 3: 12, 4: 18, 5: 24}, "test": {2: 4, 3: 8, 4: 12, 5: 16}}
MAX_K = 500


def enth_json(enth: str, *args: str) -> dict:
    out = subprocess.run([enth, *args, "--format", "json"], capture_output=True, text=True)
    try:
        return json.loads(out.stdout)
    except json.JSONDecodeError:
        return {"error": "no_json", "stderr": out.stderr[-300:]}


def units() -> dict[str, str]:
    table = {}
    for line in (REPO / "crates/enth-challenge/src/random/catalogue-v1.txt").read_text().splitlines():
        parts = line.split()
        table[parts[0]] = parts[2].split("=")[1]
    return table


def same(unit: str, addr: str, a: float, b: float) -> bool:
    """content/gr3/check.py's minimum step, value by value."""
    if unit == "None":
        return a == b
    if unit == "Hz":
        return max(a, b) / min(a, b) < 1.5 if addr.startswith("lfo") else abs(12 * math.log2(a / b)) < 2
    if unit == "Ms":
        return max(a + 1, b + 1) / min(a + 1, b + 1) < 1.5
    if unit == "Percent":
        if addr.endswith(".level") or addr.endswith(".sustain"):
            if a < 0.1 or b < 0.1:
                return a < 0.1 and b < 0.1
            return abs(20 * math.log10(a / b)) < 3
        return abs(a - b) < 10
    if unit == "Db":
        return abs(a - b) < 3
    if unit == "Semitones":
        return abs(a - b) < 1
    if unit == "Cents":
        return abs(a - b) < 3
    if unit == "Ratio":
        return max(a, b) / min(a, b) < 1.5
    raise ValueError(unit)


def summary(enth: str, code: str) -> dict:
    d = enth_json(enth, "challenge", "show", code, "--reveal")
    t = d["reveal"]["target"]
    enabled = sorted(m["id"] for g in ("generators", "fx", "voice_fx") for m in t.get(g, []) if m.get("enabled", True))
    return {"phrase": d["phrase"]["id"], "enabled": enabled,
            "routes": sorted((r["src"], r["dst"], r["depth"]) for r in t.get("routes", [])),
            "values": {v["addr"]: v["target"] for v in d["reveal"]["values"]}}


def near(u: dict[str, str], a: dict, b: dict) -> bool:
    if a["phrase"] != b["phrase"] or a["enabled"] != b["enabled"] or set(a["values"]) != set(b["values"]):
        return False
    if [r[:2] for r in a["routes"]] != [r[:2] for r in b["routes"]] or any(abs(x[2] - y[2]) >= 5 for x, y in zip(a["routes"], b["routes"])):
        return False
    return all(same(u[k], k, a["values"][k], b["values"][k]) for k in a["values"])


def select(enth: str, jobs: int, log=sys.stderr) -> dict:
    u = units()
    with open(GR3 / "synth.toml", "rb") as f:
        gr3 = [t for t in tomllib.load(f)["target"] if t["kind"] == "generator"]
    taken = {t["fingerprint"] for t in gr3}
    extra_codes = []  # GR1's and the golden challenges' codes: on the list by code only
    for line in (GR3 / "exclude-synth.txt").read_text().splitlines():
        body = line.split("#", 1)[0].split()
        if len(body) == 2 and body[0] == "fingerprint":
            taken.add(body[1])
        if line.startswith("code ") and ("gr1" in line or "golden" in line):
            extra_codes.append(line.split()[1])
    pool = ThreadPoolExecutor(max_workers=jobs)
    for d in pool.map(lambda c: enth_json(enth, "challenge", "new", "--code", c), extra_codes):
        if "fingerprint" in d:
            taken.add(d["fingerprint"])
    old = [t for t in gr3 if t["level"] >= 2]
    accepted: dict[int, list[dict]] = {lv: [] for lv in range(2, 6)}
    for t, s in zip(old, pool.map(lambda t: summary(enth, t["code"]), old)):
        accepted[t["level"]].append(s)
    print(f"GR3: {len(old)} targets of levels 2-5 summarised, {len(taken)} fingerprints taken", file=log)
    out = {"targets": [], "skipped": {}}
    for split in ("dev", "test"):
        for lv in range(2, 6):
            want, got, k0 = COUNTS[split][lv], 0, 1
            skipped = {"silent": 0, "two_note": 0, "same_fingerprint": 0, "near_duplicate": 0}
            last = 0
            while got < want and k0 <= MAX_K:
                ks = list(range(k0, min(MAX_K, k0 + max(8, 2 * (want - got))) + 1))
                k0 = ks[-1] + 1
                seeds = [BASE[split] + 10_000 * lv + k for k in ks]
                news = list(pool.map(lambda s: enth_json(enth, "challenge", "new", "--level", str(lv), "--seed", str(s)), seeds))
                cand = [(s, d) for s, d in zip(seeds, news) if d.get("error") != "silent_target" and "code" in d and d["phrase"]["id"] == 1]
                sums = dict(zip((s for s, _ in cand), pool.map(lambda sd: summary(enth, sd[1]["code"]), cand)))
                for s, d in zip(seeds, news):  # acceptance in seed order, whatever the batch size
                    if got == want:
                        break
                    last = s
                    if d.get("error") == "silent_target":
                        skipped["silent"] += 1
                    elif "code" not in d:
                        raise SystemExit(f"enth failed on seed {s}: {d}")
                    elif d["phrase"]["id"] != 1:
                        skipped["two_note"] += 1
                    elif d["fingerprint"] in taken:
                        skipped["same_fingerprint"] += 1
                    elif any(near(u, sums[s], o) for o in accepted[lv]):
                        skipped["near_duplicate"] += 1
                    else:
                        accepted[lv].append(sums[s])
                        taken.add(d["fingerprint"])
                        got += 1
                        out["targets"].append({"id": f"sg-{split[0]}-l{lv}-{got:02d}", "split": split, "level": lv, "seed": s,
                                               "code": d["code"], "fingerprint": d["fingerprint"], "phrase": 1})
            skipped["last_seed_tried"] = last
            out["skipped"][f"{split}_l{lv}"] = skipped
            print(f"{split} level {lv}: {got} of {want}, {skipped}", file=log)
            if got < want:
                raise SystemExit(f"{split} level {lv}: only {got} of {want} within k <= {MAX_K}")
    return out


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--enth", required=True)
    ap.add_argument("--jobs", type=int, default=4)
    a = ap.parse_args()
    json.dump(select(a.enth, a.jobs), sys.stdout, indent=1)
    print()
    return 0


if __name__ == "__main__":
    sys.exit(main())
