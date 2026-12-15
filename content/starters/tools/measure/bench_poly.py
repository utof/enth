"""CPU (enth bench, wall clock, median of 3) and the full-polyphony full-velocity peaks of each starter.
Run: ENTH=path/to/enth python3 bench_poly.py"""
import copy, json, os, statistics, subprocess
from lib import ENTH, P, TMP, render, lufs
POLY = {"sung-lead": 1, "choir-pad": 8, "morph-lead": 1, "bent-bass": 1, "bell-glass": 12, "mallet": 12, "plucked-string": 8}
CHORDS = {
    "choir-pad": [36, 43, 48, 52, 55, 60, 64, 67],
    "bell-glass": [60, 64, 67, 71, 72, 76, 79, 83, 84, 88, 91, 96],
    "mallet": [48, 52, 55, 59, 60, 64, 67, 71, 72, 76, 79, 84],
    "plucked-string": [40, 45, 50, 55, 59, 64, 69, 76],
}
def bench(p, v):
    r = []
    for _ in range(3):
        out = json.loads(subprocess.run([ENTH, "bench", "--patch", p, "--voices", str(v), "--seconds", "10"], capture_output=True, text=True, check=True).stdout)
        r.append(out)
    ns = statistics.median(o["ns_per_voice_sample"] for o in r)
    rt = statistics.median(o["realtime_x_per_core"] for o in r)
    return ns, rt
for name, poly in POLY.items():
    p = P(name)
    ns1, rt1 = bench(p, 1)
    nsN, rtN = bench(p, poly) if poly > 1 else (ns1, rt1)
    # full velocity, every voice at once
    if poly > 1:
        notes = [{"note": k, "vel": 127, "on_s": 0.0, "off_s": 2.0} for k in CHORDS[name]]
    else:
        notes = [{"note": k, "vel": 127, "on_s": 0.25 * i, "off_s": 0.25 * i + 0.3} for i, k in enumerate([48, 55, 60, 67, 72, 79, 84, 72] if name != "bent-bass" else [28, 35, 40, 47, 28, 40, 52, 28])]
    perf = {"dur_s": 5.0, "notes": notes}
    x, info = render(p, perf)
    raw = copy.deepcopy(json.load(open(p))); raw["fx"] = [m for m in raw["fx"] if m["kind"] != "safety"]
    json.dump(raw, open(os.path.join(TMP, "raw.patch.json"), "w"))
    xr, ir = render(os.path.join(TMP, "raw.patch.json"), perf)
    s = info["safety"]
    print(json.dumps({"patch": name, "poly": poly, "ns_voice_sample_1v": ns1, "rt_x_1v": rt1, f"ns_voice_sample_{poly}v": nsN, f"rt_x_{poly}v": rtN,
                      "fullvel_peak": info["peak_dbfs"], "fullvel_tp": info["true_peak_dbtp"], "limiter_max_db": s["max_reduction_db"], "limiter_pct": s["reduced_pct"],
                      "raw_peak_no_safety": ir["peak_dbfs"], "raw_tp_no_safety": ir["true_peak_dbtp"], "fullvel_lufs": round(lufs(x), 1)}), flush=True)
