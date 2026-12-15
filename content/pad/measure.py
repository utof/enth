"""Measure the pad comparison kit (lane PAD, 2026-12-15). Needs numpy and scipy.

Usage: python3 measure.py ENTH [--json FILE]   (from this folder, after make_kit.py)

Every patch is rendered with `enth render` (48 kHz, 32-bit float, stereo) twice:
- one note held for 5 s (C3 for the choir, D3 for the strings), and the four-note chord (`choir.perf.json`,
  `strings.perf.json`), both with the routes dropped (the morph stays at 0: profile A, a still tone), for:
  - spread: per harmonic k = 1..8 of the note, the power-weighted RMS distance of the spectrum from k*f0 in cents,
    within +-50 cents (1-5 s, Hann, zero-padded to 2^19 points). A still harmonic reads the window's own width
    (about 2 ct at C3), so `before1` is the floor;
  - beating: each harmonic band (k*f0 +- f0/2) of the note as an envelope (the analytic signal's magnitude):
    its depth (standard deviation over mean, %) and its rate (the centroid of the envelope's spectrum from 0.2 to
    40 Hz). Median over k = 1..8, and the 10th and 90th percentiles of the per-harmonic rate;
  - width: the correlation of the chord's channels (1-5 s), and the mono sum's level against the channels' mean
    power (0 dB for equal channels, -3 dB for unrelated ones; a comb would show as ripple: its spread over 1/3-octave
    bands 100 Hz - 8 kHz);
- the choir once more as auditioned (the morph from A at 1 s to B at 4 s), one note, at 16 render seeds (each a
  different texture: free starts and phases): the level through the morph, the power in 250 ms windows over 1-4 s
  averaged over the seeds, against its median (worst deviation, dB), next to the same statistic of the still
  renders (what is left of the texture's own fluctuation after the average), and the level of B (4.3-4.9 s)
  against A (0.5-1.0 s); for the `pad`, the same at width 0 (one render: a still tone, the morph law alone).
"""
import json, os, subprocess, sys, tempfile, warnings

import numpy as np
from scipy.io import wavfile
from scipy.signal import hilbert

warnings.simplefilter("ignore")
HERE = os.path.dirname(os.path.abspath(__file__))
SR = 48000
PATCHES = ["before1", "before2-x4", "before2-wt7", "after"]
SETS = {"choir": ("C3", 48), "strings": ("D3", 50)}
SEEDS = range(1, 17)


def render(enth, patch, args, tmp, tag):
    out = os.path.join(tmp, f"{tag}.wav")
    r = subprocess.run([enth, "render", patch, *args, "--out", out], capture_output=True, text=True)
    if r.returncode != 0:
        sys.exit(f"{patch}: {r.stdout}{r.stderr}")
    sr, x = wavfile.read(out)
    assert sr == SR
    x = x.astype(np.float64)
    return (x[:, 0], x[:, 1]) if x.ndim == 2 else (x, x)


def still(path, tmp):
    p = json.load(open(path))
    p["routes"] = []
    q = os.path.join(tmp, os.path.basename(path))
    json.dump(p, open(q, "w"))
    return q


def win(x, a, b):
    return x[int(a * SR):int(b * SR)]


def spread_cents(x, f0):
    seg = win(x, 1.0, 5.0)
    n = 1 << 19
    spec = np.abs(np.fft.rfft(seg * np.hanning(len(seg)), n)) ** 2
    f = np.fft.rfftfreq(n, 1 / SR)
    out = []
    for k in range(1, 9):
        fk = k * f0
        m = (f > fk * 2 ** (-50 / 1200)) & (f < fk * 2 ** (50 / 1200))
        c = 1200 * np.log2(f[m] / fk)
        p = spec[m]
        out.append(np.sqrt(np.sum(p * c * c) / np.sum(p)))
    return np.median(out), out


def beating(x, f0):
    seg = win(x, 1.0, 5.0)
    n = len(seg)
    spec = np.fft.rfft(seg)
    f = np.fft.rfftfreq(n, 1 / SR)
    rates, depths = [], []
    for k in range(1, 9):
        m = (f > (k - 0.5) * f0) & (f < (k + 0.5) * f0)
        band = np.fft.irfft(np.where(m, spec, 0), n)
        env = np.abs(hilbert(band))[SR // 4: -SR // 4]
        depths.append(100 * np.std(env) / np.mean(env))
        e = env - np.mean(env)
        es = np.abs(np.fft.rfft(e * np.hanning(len(e)))) ** 2
        ef = np.fft.rfftfreq(len(e), 1 / SR)
        mm = (ef >= 0.2) & (ef <= 40)
        rates.append(np.sum(ef[mm] * es[mm]) / np.sum(es[mm]))
    return np.median(rates), np.percentile(rates, 10), np.percentile(rates, 90), np.median(depths)


def width(l, r):
    l, r = win(l, 1.0, 5.0), win(r, 1.0, 5.0)
    corr = np.sum(l * r) / np.sqrt(np.sum(l * l) * np.sum(r * r))
    mono = 10 * np.log10(np.mean(((l + r) / 2) ** 2) / np.mean((l * l + r * r) / 2))
    n = len(l)
    h = np.hanning(n)
    L = np.abs(np.fft.rfft(l * h)) ** 2
    R = np.abs(np.fft.rfft(r * h)) ** 2
    M = np.abs(np.fft.rfft((l + r) / 2 * h)) ** 2
    f = np.fft.rfftfreq(n, 1 / SR)
    bands = []
    lo = 100.0
    while lo < 8000:
        hi = lo * 2 ** (1 / 3)
        m = (f >= lo) & (f < hi)
        bands.append(10 * np.log10(np.sum(M[m]) / np.sum((L[m] + R[m]) / 2)))
        lo = hi
    return corr, mono, np.std(bands)


def flatness(xs, a, b):
    w = SR // 4
    segs = [win(x, a, b) for x in xs]
    n = len(segs[0])
    p = np.array([np.mean([np.mean(seg[i:i + w] ** 2) for seg in segs]) for i in range(0, n - w + 1, w)])
    db = 10 * np.log10(p / np.median(p))
    return np.max(np.abs(db))


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    enth = sys.argv[1]
    rows = []
    with tempfile.TemporaryDirectory() as tmp:
        for name, (note, key) in SETS.items():
            f0 = 440.0 * 2 ** ((key - 69) / 12)
            perf = os.path.join(HERE, f"{name}.perf.json")
            for v in PATCHES:
                path = os.path.join(HERE, "patches", f"{name}-{v}.patch.json")
                s = still(path, tmp)
                one = render(enth, s, ["--note", note, "--hold", "5s", "--dur", "6s"], tmp, f"{name}-{v}-one")
                chord = render(enth, s, ["--perf", perf], tmp, f"{name}-{v}-chord")
                sp, per_k = spread_cents(one[0], f0)
                rate, r10, r90, depth = beating(one[0], f0)
                corr, mono, ripple = width(*chord)
                row = {"set": name, "patch": v, "spread_ct": sp, "spread_per_k": per_k, "rate_hz": rate,
                       "rate_p10": r10, "rate_p90": r90, "depth_pct": depth, "corr": corr, "mono_db": mono,
                       "ripple_db": ripple}
                p = json.load(open(path))
                if name == "choir" and p.get("routes"):
                    # The level through the morph: the power per 250 ms window averaged over SEEDS renders (free
                    # starts and phases: each seed another texture), so the texture's own fluctuation averages out.
                    hold = ["--note", note, "--hold", "5s", "--dur", "6s"]
                    moving = [render(enth, path, hold + ["--seed", str(sd)], tmp, f"m{sd}")[0] for sd in SEEDS]
                    steady = [render(enth, s, hold + ["--seed", str(sd)], tmp, f"s{sd}")[0] for sd in SEEDS]
                    row["morph_dev_db"] = flatness(moving, 1.0, 4.0)
                    row["still_dev_db"] = flatness(steady, 1.0, 4.0)
                    a = np.mean([np.mean(win(x, 0.5, 1.0) ** 2) for x in moving])
                    b = np.mean([np.mean(win(x, 4.3, 4.9) ** 2) for x in moving])
                    row["b_vs_a_db"] = 10 * np.log10(b / a)
                    # The morph law alone: a `pad` at width 0 plays a still, periodic tone (random phases, no bands),
                    # so one render shows the law with no texture to average away.
                    if any(m["kind"] == "pad" for m in p["generators"]):
                        q = json.loads(json.dumps(p))
                        for m in q["generators"]:
                            if m["kind"] == "pad":
                                m["params"]["width"] = 0.0
                        w0 = os.path.join(tmp, "w0.patch.json")
                        json.dump(q, open(w0, "w"))
                        x = render(enth, w0, hold, tmp, "w0")[0]
                        row["morph_dev_w0_db"] = flatness([x], 1.0, 4.0)
                        a0 = np.mean(win(x, 0.5, 1.0) ** 2)
                        b0 = np.mean(win(x, 4.3, 4.9) ** 2)
                        row["b_vs_a_w0_db"] = 10 * np.log10(b0 / a0)
                rows.append(row)
                print(json.dumps({k: (round(v, 3) if isinstance(v, float) else v) for k, v in row.items()
                                  if k != "spread_per_k"}), flush=True)
    print()
    print("| Set | Patch | Spread (ct) | Beating rate, median (10th-90th) | Envelope depth | Correlation L/R | "
          "Mono sum | Mono ripple | Morph: level dev / still dev / B vs A |")
    print("| --- | --- | --- | --- | --- | --- | --- | --- | --- |")
    for r in rows:
        morph = (f"{r['morph_dev_db']:.2f} / {r['still_dev_db']:.2f} / {r['b_vs_a_db']:+.2f} dB"
                 if "morph_dev_db" in r else "")
        if "morph_dev_w0_db" in r:
            morph += f"; width 0: {r['morph_dev_w0_db']:.2f} / {r['b_vs_a_w0_db']:+.2f} dB"
        print(f"| {r['set']} | `{r['patch']}` | {r['spread_ct']:.1f} | {r['rate_hz']:.2f} Hz "
              f"({r['rate_p10']:.2f}-{r['rate_p90']:.2f}) | {r['depth_pct']:.0f} % | {r['corr']:+.3f} | "
              f"{r['mono_db']:+.2f} dB | {r['ripple_db']:.2f} dB | {morph} |")
    if "--json" in sys.argv:
        json.dump(rows, open(sys.argv[sys.argv.index("--json") + 1], "w"), indent=1, default=float)


if __name__ == "__main__":
    main()
