"""The README's other measures: the sung lead's onset and legato glide, the bell's Hardness at the strike and the
plucked string's Stiffness as partial tuning. Run: ENTH=path/to/enth python3 extras.py"""
import json

import numpy as np

from final_sweep import partial_cents
from lib import *


def controls(name, macro, v):
    pj = json.load(open(P(name)))
    c = {f"macro{k + 1}": m["value"] for k, m in enumerate(pj["macros"]) if m.get("name")}
    c[macro] = v
    return [{"control": k, "time_s": 0, "value": x} for k, x in c.items()]


x, _ = render(P("sung-lead"), {"dur_s": 2.0, "notes": [perf_note("C4", 0.1, 1.5, 100)]})
on, sus = seg(x, 0.1, 0.14), seg(x, 0.8, 1.2)
print("sung-lead onset: 3-8 kHz against the whole, first 40 ms", round(band_db(on, 3000, 8000) - rms_db(mono(on)), 1),
      "dB, sustain", round(band_db(sus, 3000, 8000) - rms_db(mono(sus)), 1), "dB")
x, _ = render(P("sung-lead"), {"dur_s": 2.0, "notes": [perf_note("C4", 0.1, 1.0, 100), perf_note("G4", 0.9, 1.8, 100)],
                               "controls": controls("sung-lead", "macro4", 0)})
tr = yin_track(x, frame=1024, hop=96)
t = np.arange(len(tr)) * 96 / SR + 1024 / 2 / SR
c = 1200 * np.log2(np.maximum(tr, 1) / 261.63)
sel = (t > 0.85) & (t < 1.2)
a, b = t[sel][np.argmax(c[sel] > 70)], t[sel][np.argmax(c[sel] > 630)]
print("sung-lead legato C4 -> G4: 10 % to 90 % of the glide in", round((b - a) * 1000), "ms")
for v in (0, 0.25, 0.5, 0.75, 1):
    x, _ = render(P("bell-glass"), {"dur_s": 2, "notes": [perf_note("C5", 0.1, 0.3, 100)],
                                    "controls": controls("bell-glass", "macro1", v)})
    a = seg(x, 0.1, 0.15)
    print("bell-glass Hardness", v, ": 2-8 kHz against the whole in the first 50 ms",
          round(band_db(a, 2000, 8000) - rms_db(mono(a)), 1), "dB")
for v in (0, 0.25, 0.5, 0.75, 1):
    x, _ = render(P("plucked-string"), {"dur_s": 2, "notes": [perf_note("C3", 0.1, 1.9, 100)],
                                        "controls": controls("plucked-string", "macro3", v)})
    s = seg(x, 0.15, 0.95)
    print("plucked-string Stiffness", v, ":", " ".join(f"partial {k} {partial_cents(s, 130.8128, k):+.1f} ct" for k in (2, 4, 6)))
