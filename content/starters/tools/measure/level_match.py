"""Set LEVELS in ../make_starters.py so each reference phrase (ref.py) reads TARGET LUFS (enth describe), then rewrite
the patches. Run: ENTH=path/to/enth python3 level_match.py"""
import json, os, re, subprocess, sys
from ref import ref_perf
from lib import P, TMP, render, describe
MAKE = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "make_starters.py")
TARGET = -23.0
src = open(MAKE).read()
levels = json.loads(re.search(r"^LEVELS = (\{.*\})$", src, re.M).group(1))
for it in range(3):
    subprocess.run([sys.executable, MAKE], check=True, capture_output=True)
    worst = 0
    for name in levels:
        wav = os.path.join(TMP, f"ref-{name}.wav")
        x, info = render(P(name), ref_perf(name), keep=wav)
        l = describe(wav)["loudness"]["lufs_i"]
        err = TARGET - l
        worst = max(worst, abs(err))
        levels[name] = round(max(-36.0, min(12.0, levels[name] + err)), 1)
        print(it, name, round(l, 2), "->", levels[name], "limiter", info["safety"]["max_reduction_db"])
    src = re.sub(r"^LEVELS = \{.*\}$", "LEVELS = " + json.dumps(levels), src, flags=re.M)
    open(MAKE, "w").write(src)
    if worst < 0.15:
        break
subprocess.run([sys.executable, MAKE], check=True, capture_output=True)
