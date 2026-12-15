"""Measure the glottis comparison kit (lane GLO, 2026-12-15). Needs numpy and scipy.

Usage: python3 measure.py ENTH [--json FILE]   (from this folder; renders every comparison's patches at its note)

Each patch is rendered three times with `enth render`, at the comparison's performance:
- full: as auditioned;
- harmonic twin: every noise key at 0 (`glottis.breath`, `vocal.breath`, `vocal.consonant`, `noise.level`) and the
  routes into them dropped. The paths are linear in the noise and the glottis draws its breath from a stream of its
  own, so noise = full - twin, sample for sample;
- source twin: the harmonic twin with no voice effects: the bare source, where each glottal cycle is found.

Reported, in the sustain (the vowel settled; dB re full scale before the audition's level match):
- tilt: H1-H2 and H1-A3 of the output (A3: the strongest harmonic within 15 % of the last vowel's F3) and the
  source's slope (dB per octave, harmonics 2-32 up to 5 kHz, least squares);
- NHR over the glottal cycle: the noise's power in 8 bins of the cycle (from each closure, the source twin's
  per-cycle minimum, to the next), as dB against the voice's mean power, and the depth (max - min bin) - at the
  output and in the bare source;
- pitch: per-cycle f0 from the closures (0.3 s to the end of the hold): cents RMS and peak about the mean, the RMS
  left after removing the 5.5 Hz vibrato (a least-squares sine), local jitter (%), local shimmer (dB);
- low harmonics: H1 ... H4 of the output against its strongest harmonic;
- the onset (the first 150 ms after the voicing reaches -20 dB of its sustain): the noise against the voice, H1-H2
  of the output, and the voicing's rise from -20 to -3 dB of its sustain level (ms);
- for "I know", the [n] (330-390 ms) against the [I] before it (200-290 ms): the level and the 1.3-2.0 kHz band.
"""
import json, os, shutil, subprocess, sys, tempfile, warnings

import numpy as np
from scipy.io import wavfile
from scipy.signal import find_peaks

warnings.simplefilter("ignore")
HERE = os.path.dirname(os.path.abspath(__file__))
NOISE_KEYS = {"noise": ["level"], "vocal": ["breath", "consonant"], "glottis": ["breath"]}
F3_END = {"you": 2200, "there": 1690, "iknow": 2240, "onset": 2440}
SUSTAIN = {"you": (0.7, 1.5), "there": (0.7, 1.5), "iknow": (0.95, 1.5), "onset": (0.5, 1.5)}
NOTES = {"C3": 48, "G4": 67, "G3": 55}
SETS = {
    "you-C3": ("C3", ["you-saw-par", "you-saw-cas", "you-glo-par", "you-glo-cas"]),
    "you-G4": ("G4", ["you-saw-par", "you-saw-cas", "you-glo-par", "you-glo-cas", "you-glo-cas-keyf1"]),
    "there-C3": ("C3", ["there-saw-par", "there-saw-cas", "there-glo-par", "there-glo-cas"]),
    "there-G4": ("G4", ["there-saw-par", "there-saw-cas", "there-glo-par", "there-glo-cas", "there-glo-cas-keyf1"]),
    "iknow-C3": ("C3", ["iknow-saw-par", "iknow-saw-cas", "iknow-glo-par", "iknow-glo-cas", "iknow-glo-cas-nasal"]),
    "iknow-G4": ("G4", ["iknow-saw-par", "iknow-saw-cas", "iknow-glo-par", "iknow-glo-cas", "iknow-glo-cas-keyf1",
                        "iknow-glo-cas-nasal"]),
    "you-phrase": ("phrase", ["you-saw-par", "you-saw-cas", "you-glo-par", "you-glo-cas"]),
    "onsets-C3": ("C3", ["onset-breathy", "onset-soft", "onset-hard"]),
}


def perf_args(note):
    if note == "phrase":
        return ["--perf", os.path.join(HERE, "phrase.perf.json")]
    return ["--note", note, "--hold", "1.5s", "--dur", "3s"]


def twin(p, source_only):
    q = json.loads(json.dumps(p))
    zero = {}
    for sec in ("generators", "voice_fx"):
        for m in q.get(sec, []):
            for k in NOISE_KEYS.get(m["kind"], []):
                m.setdefault("params", {})[k] = 0
                zero.setdefault(m["id"], []).append(k)
    gone = set()
    if source_only:
        gone = {m["id"] for m in q.get("voice_fx", [])}
        q["voice_fx"] = []
    q["routes"] = [r for r in q.get("routes", []) if not (
        any(r["dst"] == f"{i}.{k}" for i, ks in zero.items() for k in ks) or r["dst"].split(".")[0] in gone)]
    return q


def render(enth, patch, note):
    d = tempfile.mkdtemp()
    pf, wf = os.path.join(d, "p.patch.json"), os.path.join(d, "p.wav")
    json.dump(patch, open(pf, "w"))
    out = subprocess.run([enth, "render", pf, *perf_args(note), "--out", wf], capture_output=True, text=True)
    if out.returncode:
        raise SystemExit(out.stdout + out.stderr)
    sr, x = wavfile.read(wf)
    shutil.rmtree(d)
    x = x.astype(np.float64)
    return sr, (x.mean(axis=1) if x.ndim == 2 else x)


def db(x):
    return 10 * np.log10(x + 1e-30)


def spectrum(x, sr, t0, t1):
    a, b = int(t0 * sr), int(t1 * sr)
    w = np.blackman(b - a)
    X = np.abs(np.fft.rfft(x[a:b] * w)) ** 2
    return np.fft.rfftfreq(b - a, 1 / sr), X


def harmonic_levels(x, sr, t0, t1, f0, n):
    f, P = spectrum(x, sr, t0, t1)
    return np.array([db(P[(f > k * f0 * 0.97) & (f < k * f0 * 1.03)].sum()) for k in range(1, n + 1)])


def closures(src, sr, f0_max):
    """Each cycle's closure: the source's per-cycle minimum (parabolic), as fractional sample positions."""
    scale = np.abs(src).max()
    idx, _ = find_peaks(-src, distance=max(2, int(0.7 * sr / f0_max)), prominence=0.4 * scale)
    out = []
    for i in idx:
        if 0 < i < len(src) - 1:
            a, b, c = src[i - 1], src[i], src[i + 1]
            den = a - 2 * b + c
            off = 0.5 * (a - c) / den if den != 0 else 0.0
            out.append((i + off, -(b - 0.25 * (a - c) * off)))
    return np.array(out)


def pitch_stats(gci, sr, t0, t1):
    sel = (gci[:, 0] >= t0 * sr) & (gci[:, 0] < t1 * sr)
    g = gci[sel]
    per = np.diff(g[:, 0])
    t = (g[:-1, 0] + g[1:, 0]) / 2 / sr
    cents = 1200 * np.log2(per.mean() / per)
    cents -= cents.mean()
    # Remove the 5.5 Hz vibrato: least squares on a sine and a cosine.
    A = np.stack([np.sin(2 * np.pi * 5.5 * t), np.cos(2 * np.pi * 5.5 * t), np.ones_like(t)], axis=1)
    resid = cents - A @ np.linalg.lstsq(A, cents, rcond=None)[0]
    jitter = np.abs(np.diff(per)).mean() / per.mean() * 100
    amp = g[:, 1]
    shimmer = np.abs(np.diff(20 * np.log10(amp))).mean()
    return {"cycles": int(len(per)), "cents_rms": float(np.sqrt((cents ** 2).mean())), "cents_peak": float(np.abs(cents).max()),
            "residual_cents_rms": float(np.sqrt((resid ** 2).mean())), "jitter_pct": float(jitter), "shimmer_db": float(shimmer)}


def nhr_by_phase(noise, harm, gci, sr, t0, t1, bins=8):
    pw = np.zeros(bins)
    cnt = np.zeros(bins)
    sel = gci[(gci[:, 0] >= t0 * sr) & (gci[:, 0] < t1 * sr), 0]
    for a, b in zip(sel[:-1], sel[1:]):
        i0, i1 = int(np.ceil(a)), int(np.floor(b))
        n = np.arange(i0, i1 + 1)
        ph = np.clip(((n - a) / (b - a) * bins).astype(int), 0, bins - 1)
        np.add.at(pw, ph, noise[n] ** 2)
        np.add.at(cnt, ph, 1)
    a, b = int(t0 * sr), int(t1 * sr)
    voice = (harm[a:b] ** 2).mean()
    rel = db(pw / np.maximum(cnt, 1) / voice)
    return {"bins_db": [round(float(v), 1) for v in rel], "depth_db": float(rel.max() - rel.min()),
            "mean_db": float(db((noise[a:b] ** 2).mean() / voice))}


def measure(enth, name, note):
    p = json.load(open(os.path.join(HERE, "patches", f"{name}.patch.json")))
    word = name.split("-")[0]
    sr, full = render(enth, p, note)
    _, harm = render(enth, twin(p, False), note)
    _, src = render(enth, twin(p, True), note)
    noise = full - harm
    t0, t1 = SUSTAIN[word]
    if note == "phrase":
        t0, t1 = 0.4, 1.2
    f0 = 440 * 2 ** ((NOTES["G3" if note == "phrase" else note] - 69) / 12)
    hs = harmonic_levels(harm, sr, t0, t1, f0, 40)
    f3 = F3_END[word]
    near = [k for k in range(1, 41) if abs(k * f0 - f3) <= 0.15 * f3]
    a3 = max(hs[k - 1] for k in near) if near else float("nan")
    srcs = harmonic_levels(src, sr, t0, t1, f0, 32)
    ks = np.array([k for k in range(2, 33) if k * f0 <= 5000])
    slope = float(np.polyfit(np.log2(ks), srcs[ks - 1], 1)[0]) if len(ks) > 2 else float("nan")
    gci = closures(src, sr, f0 * 2 ** (6 / 12))
    hold_end = 1.5
    p0 = 0.4 if note == "phrase" else 0.3
    if note == "phrase":
        hold_end = 1.2
    r = {"patch": name, "note": note, "peak_dbfs": float(20 * np.log10(np.abs(full).max() + 1e-30)),
         "h1_h2_db": float(hs[0] - hs[1]), "h1_a3_db": float(hs[0] - a3), "source_slope_db_oct": slope,
         "source_h1_h2_db": float(srcs[0] - srcs[1]),
         "low_harmonics_db": [round(float(v - hs.max()), 1) for v in hs[:4]],
         "strongest_harmonic": int(np.argmax(hs)) + 1,
         "pitch": pitch_stats(gci, sr, p0, hold_end),
         "nhr_out": nhr_by_phase(noise, harm, gci, sr, t0, t1)}
    # The bare source's own noise against its own voice: render the source twin with its breath back.
    q = twin(p, True)
    for m in q["generators"]:
        if m["kind"] == "glottis":
            m["params"]["breath"] = p["generators"][0]["params"].get("breath", 0)
    q["routes"] = [x for x in p["routes"] if x["dst"].split(".")[0] not in {m["id"] for m in p.get("voice_fx", [])}]
    _, src_full = render(enth, q, note)
    r["nhr_src"] = nhr_by_phase(src_full - src, src, gci, sr, t0, t1)
    # The onset: the harmonic twin's 10 ms RMS against its sustain level.
    hop = int(0.005 * sr)
    env = np.array([np.sqrt((harm[i:i + 2 * hop] ** 2).mean()) for i in range(0, int(0.6 * sr), hop)])
    sus = np.sqrt((harm[int(t0 * sr):int(t1 * sr)] ** 2).mean())
    rel = 20 * np.log10(env / sus + 1e-12)
    i20 = int(np.argmax(rel > -20))
    i3 = int(np.argmax(rel > -3))
    a, b = i20 * hop, i20 * hop + int(0.15 * sr)
    e_n, e_h = (noise[a:b] ** 2).mean(), (harm[a:b] ** 2).mean()
    oh = harmonic_levels(harm, sr, a / sr, b / sr, f0, 2)
    r["onset"] = {"start_ms": round(i20 * 5.0), "rise_ms": round((i3 - i20) * 5.0), "nhr_db": float(db(e_n / e_h)),
                  "h1_h2_db": float(oh[0] - oh[1])}
    if word == "iknow":
        def band(t0_, t1_, lo, hi):
            f, P = spectrum(full, sr, t0_, t1_)
            return db(P[(f >= lo) & (f < hi)].sum() / (t1_ - t0_)), db(P.sum() / (t1_ - t0_))
        nb, nt = band(0.33, 0.39, 1300, 2000)
        ib, it = band(0.20, 0.29, 1300, 2000)
        r["nasal"] = {"level_db": float(nt - it), "band_1k3_2k_db": float(nb - ib)}
    return r


def main():
    args = sys.argv[1:]
    out_json = None
    if "--json" in args:
        i = args.index("--json"); out_json = args[i + 1]; del args[i:i + 2]
    enth = args[0]
    rows = []
    for set_name, (note, members) in SETS.items():
        for name in members:
            r = measure(enth, name, note)
            r["set"] = set_name
            rows.append(r)
            pt = r["pitch"]
            nhr = "none" if r["nhr_out"]["mean_db"] < -150 else f"{r['nhr_out']['mean_db']:.1f} / {r['nhr_out']['depth_db']:.1f}"
            on = r["onset"]
            extra = f" [n] {r['nasal']['level_db']:+.1f} / {r['nasal']['band_1k3_2k_db']:+.1f}" if "nasal" in r else ""
            print(f"| {set_name} | `{name}` | {r['peak_dbfs']:.1f} | {r['h1_h2_db']:+.1f} | {r['h1_a3_db']:+.1f} | "
                  f"{r['source_slope_db_oct']:.1f} | {nhr} | "
                  f"{r['nhr_src']['depth_db']:.1f} | {pt['cents_rms']:.1f} / {pt['residual_cents_rms']:.1f} | "
                  f"{pt['jitter_pct']:.2f} | {pt['shimmer_db']:.2f} | {' '.join(f'{v:.1f}' for v in r['low_harmonics_db'])} | "
                  f"{on['rise_ms']} / {'none' if on['nhr_db'] < -150 else format(on['nhr_db'], '.1f')} / "
                  f"{on['h1_h2_db']:+.1f}{extra} |",
                  flush=True)
    if out_json:
        json.dump(rows, open(out_json, "w"), indent=1)


if __name__ == "__main__":
    main()
