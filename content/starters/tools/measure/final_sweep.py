"""Final macro sweeps on the level-matched patches: each macro at 0, .25, .5, .75, 1, the others at their saved
values; per value the loudness (LUFS of the measured window), the sample peak, the limiter's reduction and the
patch-specific measures. Run: ENTH=... python3 final_sweep.py [names]"""
import json, sys
import numpy as np
from lib import *
VALS = (0, 0.25, 0.5, 0.75, 1.0)

def peaks(x, lo, hi, n=5):
    from scipy.signal import find_peaks
    m = mono(x); N = 1 << 19
    s = np.abs(np.fft.rfft(m * np.hanning(len(m)), N)); f = np.fft.rfftfreq(N, 1 / SR)
    sel = (f > lo) & (f < hi); fs, ss = f[sel], s[sel]
    pk, _ = find_peaks(ss, distance=int(15 / (SR / N)))
    top = sorted(pk, key=lambda i: -ss[i])[:n]
    return " ".join(f"{fs[i]:.0f}" for i in sorted(top))

def partial_cents(x, f0, k):
    """Measured frequency of partial k near k*f0 (parabolic peak), in cents from k*f0."""
    m = mono(x); N = 1 << 20
    s = np.abs(np.fft.rfft(m * np.hanning(len(m)), N)); f = np.fft.rfftfreq(N, 1 / SR)
    lo, hi = k * f0 * 2 ** (-40 / 1200), k * f0 * 2 ** (160 / 1200)
    sel = np.where((f > lo) & (f < hi))[0]; i = sel[np.argmax(s[sel])]
    a, b, c = np.log(s[i - 1:i + 2] + 1e-30); p = 0.5 * (a - c) / (a - 2 * b + c)
    return 1200 * np.log2((f[i] + p * SR / N) / (k * f0))

def att_ms(x, t_on, ref):
    """ms from note-on until the envelope is within 6 dB of `ref` dB."""
    e = envelope_db(seg(x, t_on, len(x) / SR), 0.005)
    i = np.argmax(e >= ref - 6)
    return i * 5

def pitch_dev(x, f0):
    tr = yin_track(x)
    tr = tr[(tr > f0 * 0.8) & (tr < f0 * 1.25)]
    if len(tr) < 10:  # no pitch to follow (the sung lead's Closure at 1: the voicing is nearly off)
        return float("nan"), float("nan")
    c = 1200 * np.log2(tr / f0)
    return np.sqrt(np.mean((c - c.mean()) ** 2)), (np.percentile(c, 97.5) - np.percentile(c, 2.5)) / 2

def one(name, c):
    ctrls = [{"control": k, "time_s": 0, "value": v} for k, v in c.items()]
    path = P(name)
    if name == "choir-pad":
        x, i = render(path, {"dur_s": 7.0, "notes": [perf_note(n, 0.1, 3.9, 100) for n in (48, 55, 60, 64)], "controls": ctrls})
        s = seg(x, 3.0, 3.8); h = harmonics_db(seg(x, 3.0, 3.8), 130.81, 9)
        x1, _ = render(path, {"dur_s": 12.0, "notes": [perf_note("C4", 0.1, 6.0, 100)], "controls": ctrls})
        sus = rms_db(mono(seg(x1, 5.0, 5.9)))
        e = envelope_db(seg(x1, 6.0, 12.0), 0.005); rel = np.argmax(e < sus - 30) * 5
        m = f"cen {centroid(s):5.0f}Hz H5-H1 {h[4]-h[0]:5.1f} side/mid {side_mid_db(s):5.1f}dB corr {correlation(s):5.2f} attack(-6dB) {att_ms(x1,0.1,sus):5.0f}ms release(-30dB) {rel:5.0f}ms"
        L = lufs(seg(x, 0.1, 3.9))
    elif name in ("sung-lead", "morph-lead"):
        x, i = render(path, {"dur_s": 2.6, "notes": [perf_note("C4", 0.1, 2.1, 100)], "controls": ctrls})
        s = seg(x, 0.8, 2.0); h = harmonics_db(s, 261.63, 6)
        L = lufs(seg(x, 0.1, 2.1))
        if name == "sung-lead":
            rms, half = pitch_dev(seg(x, 0.5, 2.0), 261.63)
            m = f"cen {centroid(s):5.0f}Hz H1-H2 {h[0]-h[1]:5.1f} NHR {interharmonic_db(s,261.63):6.1f}dB vib rms {rms:4.1f}ct half-p2p {half:4.1f}ct"
        else:
            e = envelope_db(seg(x, 0.1, 1.1), 0.002); rise = (np.argmax(e >= e.max() - 3)) * 2
            m = f"cen {centroid(s):5.0f}Hz H3 {h[2]:5.1f} H4 {h[3]:5.1f} >2k {band_db(s,2000,8000)-rms_db(mono(s)):6.1f}dB rise(-3dB) {rise:4d}ms"
    elif name == "bent-bass":
        x, i = render(path, {"dur_s": 1.6, "notes": [perf_note("E2", 0.1, 1.4, 100)], "controls": ctrls})
        s = seg(x, 0.15, 0.7); t = rms_db(mono(s)); e = envelope_db(seg(x, 0.1, 1.5), 0.01)
        L = lufs(seg(x, 0.1, 1.4))
        m = f"cen {centroid(s):5.0f}Hz <80 {band_db(s,20,80)-t:5.1f} 300-2k {band_db(s,300,2000)-t:6.1f} 2.4-5k {band_db(s,2400,5000)-t:6.1f}dB level@1.2s {e[110]-e.max():5.1f}dB"
    else:
        f0 = {"bell-glass": 523.25, "mallet": 261.63, "plucked-string": 130.81}[name]
        note = {"bell-glass": "C5", "mallet": "C4", "plucked-string": "C3"}[name]
        x, i = render(path, {"dur_s": 4.0, "notes": [perf_note(note, 0.1, 0.3 if name != "plucked-string" else 3.0, 100)], "controls": ctrls})
        L = lufs(seg(x, 0.1, 3.0))
        a = seg(x, 0.1, 0.2)
        if name == "plucked-string":
            s = seg(x, 0.15, 0.45); h = harmonics_db(s, f0, 8)
            m = (f"cen(0-100ms) {centroid(a):5.0f}Hz fall30 {t_to_fall(x,0.1,30):4.2f}s H2..H6-H1 {' '.join(f'{v-h[0]:5.1f}' for v in h[1:6])} "
                 f"k8 {partial_cents(seg(x,0.15,0.65), f0, 8):+6.1f}ct <300 {band_db(s,60,300)-rms_db(mono(s)):5.1f}dB")
        else:
            m = f"cen(0-100ms) {centroid(a):5.0f}Hz fall30 {t_to_fall(x,0.1,30):4.2f}s peaks[Hz] {peaks(seg(x,0.15,1.1), f0*0.3, f0*6)}"
    return L, i, m

def main():
  names = sys.argv[1:] or ["sung-lead", "choir-pad", "morph-lead", "bent-bass", "bell-glass", "mallet", "plucked-string"]
  for name in names:
      pj = json.load(open(P(name)))
      ms = [(f"macro{k+1}", m["name"], m["value"]) for k, m in enumerate(pj["macros"]) if m.get("name")]
      print(f"== {name}  (saved: {', '.join(f'{n} {v}' for _, n, v in ms)})", flush=True)
      for ctl, mname, _ in ms:
          for v in VALS:
              c = {k: dv for k, _, dv in ms}; c[ctl] = v
              L, info, m = one(name, c)
              print(f"{mname:10s} {v:4.2f} LUFS {L:6.1f} pk {info['peak_dbfs']:6.1f} lim {info['safety']['max_reduction_db']:4.1f} | {m}", flush=True)


if __name__ == "__main__":
    main()
