"""The reference phrase per patch (the level match) and the level, peaks and limiter reading at it.
Run: ENTH=path/to/enth python3 ref.py sung-lead choir-pad ..."""
import json, sys
from lib import *
HOME = {"plucked-string": 48, "sung-lead": 60, "morph-lead": 60, "bent-bass": 36, "bell-glass": 72, "mallet": 60}
def ref_perf(name):
    if name == "choir-pad":
        notes = [perf_note(n, 0.0, 3.8, 100) for n in (48, 55, 60, 64)]
    else:
        r = HOME[name]
        notes = [perf_note(r + o, i * 1.0, i * 1.0 + 0.9, 100) for i, o in enumerate((0, 4, 7, 4))]
    return {"schema": "enth.perf/1", "dur_s": 6.5, "notes": notes}
if __name__ == "__main__":
    for name in sys.argv[1:]:
        wav = os.path.join(TMP, f"ref-{name}.wav")
        x, info = render(P(name), ref_perf(name), keep=wav)
        d = describe(wav)
        print(f"{name:11s} LUFS {d['loudness']['lufs_i']:6.2f}  peak {info['peak_dbfs']:6.2f}  TP {info['true_peak_dbtp']:6.2f}  "
              f"limiter {info.get('safety',{}).get('max_reduction_db')} dB {info.get('safety',{}).get('reduced_pct')} %")
