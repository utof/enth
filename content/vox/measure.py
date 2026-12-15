"""Measure a vocal comparison patch: render it and its noise-free twin with `enth render`, then report
band levels in the onset and the sustain, the sustain's spectral centroid and the noise-to-harmonic ratio over time.
The paths are linear (formant, vocal, sums), so noise = full - harmonic, sample for sample.
The performance is `enth audition`'s default (C3, velocity 100, held 1.5 s, 3 s long), so the numbers describe
the clips the README's audition command makes. Needs numpy and scipy.
Usage: measure.py ENTH PATCH... [--perf SPEC] [--table]   (MEASURE_JSON=FILE also writes every number as JSON)"""
import json, shutil, subprocess, sys, os, tempfile, warnings
import numpy as np
from scipy.io import wavfile
warnings.simplefilter("ignore")

PERF = "note=C3,vel=100,hold=1.5s,dur=3s"
F0 = 130.8128
NOISE_KEYS = {"noise": ["level"], "vocal": ["breath", "consonant"]}

def harmonic_twin(p):
    q = json.loads(json.dumps(p))
    ids = {}
    for sec in ("generators", "voice_fx"):
        for m in q.get(sec, []):
            if m["kind"] in NOISE_KEYS:
                for k in NOISE_KEYS[m["kind"]]:
                    m.setdefault("params", {})[k] = 0
                    ids.setdefault(m["id"], []).append(k)
    q["routes"] = [r for r in q.get("routes", []) if not any(
        r["dst"] == f"{i}.{k}" for i, ks in ids.items() for k in ks)]
    return q

def render(enth, patch, perf):
    d = tempfile.mkdtemp()
    pf, wf = os.path.join(d, "p.patch.json"), os.path.join(d, "p.wav")
    json.dump(patch, open(pf, "w"))
    out = subprocess.run([enth, "render", pf, "--perf", perf, "--out", wf], capture_output=True, text=True)
    if out.returncode:
        raise SystemExit(out.stdout + out.stderr)
    sr, x = wavfile.read(wf)
    shutil.rmtree(d)
    x = x.astype(np.float64)
    return sr, (x.mean(axis=1) if x.ndim == 2 else x)

BANDS = [(0, 500), (500, 1000), (1000, 2000), (2000, 4000), (4000, 8000), (8000, 16000)]

def spec(x, sr, t0, t1):
    a, b = int(t0 * sr), int(t1 * sr)
    w = np.hanning(b - a)
    X = np.fft.rfft(x[a:b] * w)
    # one-sided power per bin, scaled so that the sum over bins is the window-weighted mean square (dB RMS re FS)
    P = np.abs(X) ** 2 * 2 / ((b - a) * (w ** 2).sum())
    f = np.fft.rfftfreq(b - a, 1 / sr)
    return f, P

def band_db(f, P, lo, hi, n=None):
    return 10 * np.log10(P[(f >= lo) & (f < hi)].sum() + 1e-30)

def centroid(f, P):
    return float((f * P).sum() / P.sum())

def clampdb(v):
    return max(-60.0, min(60.0, v))

def frames(x, sr, hop=0.02, win=0.04):
    out = []
    t = 0.0
    while t + win <= len(x) / sr:
        a, b = int(t * sr), int((t + win) * sr)
        out.append((t + win / 2, float((x[a:b] ** 2).mean())))
        t += hop
    return out

def main():
    args = sys.argv[1:]
    table = "--table" in args
    if table:
        args.remove("--table")
    perf = PERF
    if "--perf" in args:
        i = args.index("--perf"); perf = args[i + 1]; del args[i:i + 2]
    enth, files = args[0], args[1:]
    rows = []
    for fn in files:
        p = json.load(open(fn))
        sr, full = render(enth, p, perf)
        _, harm = render(enth, harmonic_twin(p), perf)
        noise = full - harm
        win = {"onset": (0.0, 0.12), "transition": (0.12, 0.5), "sustain": (0.7, 1.5)}
        r = {"file": os.path.basename(fn)}
        for name, (t0, t1) in win.items():
            f, P = spec(full, sr, t0, t1)
            n = (t1 - t0) * sr
            r[name] = {f"{lo}-{hi}": round(band_db(f, P, lo, hi, n), 1) for lo, hi in BANDS}
            r[name]["total"] = round(10 * np.log10(P.sum() + 1e-30), 1)
            r[name]["centroid_hz"] = round(centroid(f, P))
            e_n = float((noise[int(t0*sr):int(t1*sr)] ** 2).mean()); e_h = float((harm[int(t0*sr):int(t1*sr)] ** 2).mean())
            r[name]["nhr_db"] = round(clampdb(10 * np.log10((e_n + 1e-30) / (e_h + 1e-30))), 1)
        # consonant band (4-12 kHz) energy in the onset against the sustain
        def bandE(t0, t1):
            f, P = spec(full, sr, t0, t1); return band_db(f, P, 4000, 12000, (t1 - t0) * sr)
        r["cons_band_onset_minus_sustain_db"] = round(bandE(0.0, 0.12) - bandE(0.7, 1.5), 1)
        # the overlap of consonant and voicing, 120-200 ms: the noise against the voice
        e_n = float((noise[int(0.12*sr):int(0.2*sr)] ** 2).mean()); e_h = float((harm[int(0.12*sr):int(0.2*sr)] ** 2).mean())
        r["overlap_nhr_db"] = round(clampdb(10 * np.log10((e_n + 1e-30) / (e_h + 1e-30))), 1)
        # NHR over time, 40 ms frames every 20 ms, first 0.6 s
        fn_, fh_ = frames(noise, sr), frames(harm, sr)
        r["nhr_track"] = [(round(t, 2), round(clampdb(10 * np.log10((a + 1e-30) / (b + 1e-30))), 1)) for (t, a), (_, b) in zip(fn_, fh_) if t < 0.62][::2]
        r["peak_dbfs"] = round(20 * np.log10(np.abs(full).max() + 1e-30), 2)
        # The sustain's low harmonics from the noise-free twin: H1-H2 and H1 against the strongest harmonic, at C3
        f, P = spec(harm, sr, 0.7, 1.5)
        def harm_db(n):
            sel = (f > n * F0 * 0.97) & (f < n * F0 * 1.03)
            return 10 * np.log10(P[sel].sum() + 1e-30)
        hs = [harm_db(n) for n in range(1, 40)]
        r["sustain_h1_h2_db"] = round(hs[0] - hs[1], 1)
        r["sustain_h1_minus_strongest_db"] = round(hs[0] - max(hs), 1)
        r["sustain_strongest_harmonic"] = int(np.argmax(hs)) + 1
        rows.append(r)
    for r in rows:
        print(r["file"], "peak", r["peak_dbfs"], "dBFS; consonant band 4-12k onset-sustain", r["cons_band_onset_minus_sustain_db"], "dB;",
              "sustain H1-H2", r["sustain_h1_h2_db"], "H1-strongest", r["sustain_h1_minus_strongest_db"], "(harmonic", r["sustain_strongest_harmonic"], ")")
        for w in ("onset", "transition", "sustain"):
            d = r[w]
            print(f"  {w:10s}", " ".join(f"{k}:{v}" for k, v in d.items()))
        print("  nhr_track", " ".join(f"{t}:{v}" for t, v in r["nhr_track"]))
    json.dump(rows, open(os.environ.get("MEASURE_JSON", "/dev/null"), "w"), indent=1)
    if table:
        print()
        print("| Patch | Peak, dBFS | 4-12 kHz onset - sustain, dB | Noise/voice 120-200 ms, dB | Onset centroid, Hz | "
              "Sustain centroid, Hz | Sustain 4-8 kHz, dB | Sustain noise/voice, dB | Sustain H1 - strongest, dB |")
        print("| --- | --- | --- | --- | --- | --- | --- | --- | --- |")
        for r in rows:
            print(f"| `{r['file']}` | {r['peak_dbfs']} | {r['cons_band_onset_minus_sustain_db']} | {r['overlap_nhr_db']} | "
                  f"{r['onset']['centroid_hz']} | {r['sustain']['centroid_hz']} | {r['sustain']['4000-8000']} | "
                  f"{r['sustain']['nhr_db']} | {r['sustain_h1_minus_strongest_db']} (H{r['sustain_strongest_harmonic']}) |")

main()
