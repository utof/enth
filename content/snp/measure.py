"""Measure lane SNP's two comparison kits (2026-12-14; lane FIX, 2026-12-15). Needs numpy and scipy.

Usage: python3 measure.py ENTH   (from anywhere, after make_kit.py: it reads sounds/; renders into a temporary folder)

Every render is read back with `enth spectrum` itself, the reading an agent would use.

Part 1 (lane SNP's kit1 `analyze.py`): the ORIGINAL and each version at C3 and G4 (BEFORE and AFTER on `lead-line-*`,
AFTER2 = `lead-after` on `lead-curve-*`, AFTER3 = `lead-breath` on `lead-breath-*`), 150 ms windows every 0.25 s from
0.25 to 3.75 s, the pitch given: harmonics 1-8 in dB against harmonic 1 ("off" where a harmonic does not track the
pitch), and the noise beside the harmonic nearest 2.6 kHz (inside the breath's 1.5-5 kHz band at both pitches). Each
version's error against the ORIGINAL: a harmonic the ORIGINAL holds under -50 dB counts only if the version plays
it (as its level + 60), a harmonic the version leaves off counts as -60 dB; the breath's error where the ORIGINAL's
noise stands above -60 dB.

Part 2 (lane SNP's kit2 `analyze.py`): the ORIGINAL and each version (rendered at C5 for the glass, E6 for the bell,
held 4.5 s of 5) read with `enth spectrum FILE@0 --partials --decay-at 0.5` (the bell with 2 s windows), each true
mode against the nearest read partial within 1.5 %: modes found, RMS ratio error (cents), RMS level error (dB, onset
levels against the fundamental's), median T60 error (%); and a band-energy error over time against the ORIGINAL
(triangular bands every sixth of an octave from 200 Hz to 16 kHz, 8,192-point Hann frames at 0.05, 0.5, 1 and 2 s,
RMS dB over the bands within 40 dB of the ORIGINAL's loudest, each file against its own loudest band at 0.05 s).
"""
import json, os, subprocess, sys, tempfile, warnings

import numpy as np
from scipy.io import wavfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.dont_write_bytecode = True  # no __pycache__ beside the kit
from make_kit import BELL, GLASS  # noqa: E402

SOUNDS = os.path.join(HERE, "sounds")
warnings.simplefilter("ignore")  # scipy skips the `enth` chunk of a render with a warning


def patch(name):
    return os.path.join(HERE, "patches", name + ".patch.json")


def run_json(enth, *args):
    return json.loads(subprocess.run([enth, *args], check=True, capture_output=True, text=True).stdout)


# ---- Part 1 -----------------------------------------------------------------------------------------------------
TIMES = [round(0.25 * i, 2) for i in range(1, 16)]
F0 = {"C3": 130.8128, "G4": 391.9954}
H = 8


def snap(enth, wav, t, f0):
    hs = run_json(enth, "spectrum", f"{wav}@{t - 0.075:.3f}", "--window", "150ms", "--hz", str(f0))["harmonics"]
    ref = hs[0]["level_db"]
    lv = [(h["level_db"] - ref) if h["level_db"] is not None and h["status"] == "tracks" else None for h in hs[:H]]
    k = max(1, min(24, round(2600 / f0)))
    return lv, hs[k - 1]["noise_db"] - ref


def errors(v, o, ks):
    es = []
    for k in ks:
        if o[k] is None or o[k] < -50:
            if v[k] is not None and v[k] > -50:
                es.append(v[k] + 60)
            continue
        es.append((v[k] if v[k] is not None else -60.0) - o[k])
    return es


def rms(xs):
    return (sum(x * x for x in xs) / len(xs)) ** 0.5 if xs else 0.0


def part1(enth, tmp):
    renders = {"before": ("lead-before", "lead-line"), "after": ("lead-after", "lead-line"),
               "after2": ("lead-after", "lead-curve"), "after3": ("lead-breath", "lead-breath")}
    lanes = {"before": "1 (2)", "after": "1 (2)", "after2": "1 (4)", "after3": "2 (4 + 3)"}
    print("## Part 1: the lead gesture\n")
    for note, f0 in F0.items():
        wavs = {"orig": os.path.join(SOUNDS, f"lead-{note}.wav")}
        for v, (p, perf) in renders.items():
            wavs[v] = os.path.join(tmp, f"{v}-{note}.wav")
            subprocess.run([enth, "render", patch(p), "--perf", os.path.join(HERE, f"{perf}-{note}.perf.json"),
                            "--out", wavs[v]], check=True, capture_output=True)
        res = {v: [snap(enth, w, t, f0) for t in TIMES] for v, w in wavs.items()}
        f = lambda x: "off" if x is None else f"{x:.1f}"
        print(f"### {note}: H3 / H4 (dB against H1) and the breath band's noise (dB against H1)\n")
        print("| t (s) | ORIGINAL | BEFORE | AFTER (2 pt) | AFTER2 (4 pt) | ORIGINAL breath | AFTER2 breath "
              "| AFTER3 breath |")
        print("| --- | --- | --- | --- | --- | --- | --- | --- |")
        for i, t in enumerate(TIMES):
            cells = [f"{f(res[v][i][0][2])} / {f(res[v][i][0][3])}" for v in ("orig", "before", "after", "after2")]
            print(f"| {t:.2f} | " + " | ".join(cells)
                  + f" | {res['orig'][i][1]:.1f} | {res['after2'][i][1]:.1f} | {res['after3'][i][1]:.1f} |")
        print(f"\n| Version ({note}) | Lanes (points) | RMS error H1-H4 (dB) | Worst H1-H4 | RMS error H1-H8 "
              "| Worst H1-H8 | Breath RMS error (dB) |")
        print("| --- | --- | --- | --- | --- | --- | --- |")
        for v in renders:
            e4 = [e for i in range(len(TIMES)) for e in errors(res[v][i][0], res["orig"][i][0], range(4))]
            e8 = [e for i in range(len(TIMES)) for e in errors(res[v][i][0], res["orig"][i][0], range(H))]
            eb = [res[v][i][1] - res["orig"][i][1] for i in range(len(TIMES)) if res["orig"][i][1] > -60]
            print(f"| {v.upper()} | {lanes[v]} | {rms(e4):.2f} | {max(map(abs, e4)):.1f} | {rms(e8):.2f} "
                  f"| {max(map(abs, e8)):.1f} | {rms(eb):.1f} |")
        print()


# ---- Part 2 -----------------------------------------------------------------------------------------------------
SETS = {"glass": (GLASS, "C5", [], ["glass-before", "glass-after"]),
        "bell": (BELL, "E6", ["--window", "2s"], ["bell-before", "bell-after", "bell-after2"])}


def read_bank(enth, wav, f0, extra):
    return run_json(enth, "spectrum", f"{wav}@0", "--hz", str(f0), *extra, "--partials", "--decay-at",
                    "0.5")["partials"]


def compare(bank, modes):
    rs = [float(v) for v in bank["ratios"].split()]
    ps = bank["partials"]
    fund = min(range(len(ps)), key=lambda i: abs(rs[i] - 1.0))
    rows = []
    for r, db, t60 in modes:
        i = min(range(len(ps)), key=lambda i: abs(rs[i] / r - 1))
        if abs(rs[i] / r - 1) > 0.015:
            rows.append(None)
            continue
        lev = ps[i]["onset_db"] - ps[fund]["onset_db"]
        rows.append((1200 * np.log2(rs[i] / r), lev - db, ps[i]["t60_s"], t60))
    return rows


def bands(x, t, sr=48000, n=8192):
    i = int(t * sr)
    p = np.abs(np.fft.rfft(x[i:i + n] * np.hanning(n))) ** 2
    lf = np.log2(np.maximum(np.fft.rfftfreq(n, 1 / sr), 1.0) / 200.0) * 6
    return np.array([(np.clip(1 - np.abs(lf - c), 0, None) * p).sum() + 1e-30 for c in range(39)])


def band_error(orig, other, times=(0.05, 0.5, 1.0, 2.0)):
    ref0, oth0 = bands(orig, times[0]).max(), bands(other, times[0]).max()
    out = []
    for t in times:
        a = 10 * np.log10(bands(orig, t) / ref0)
        b = 10 * np.log10(bands(other, t) / oth0)
        floor = a.max() - 40
        keep = a > floor
        out.append(float(np.sqrt(np.mean((a[keep] - np.maximum(b[keep], floor)) ** 2))))
    return out


def part2(enth, tmp):
    print("## Part 2: the glass and the bell\n")
    for name, (spec, note, extra, versions) in SETS.items():
        f0, modes = spec["f0"], spec["modes"]
        orig_wav = os.path.join(SOUNDS, name + ".wav")
        _, orig = wavfile.read(orig_wav)
        print(f"### {name} ({len(modes)} true modes, f0 {f0} Hz)\n")
        print("| Version | Modes found (within 1.5 %) | RMS ratio error | RMS level error | Median T60 error "
              "| Band error at 0.05 / 0.5 / 1 / 2 s |")
        print("| --- | --- | --- | --- | --- | --- |")
        for v in [name] + versions:
            if v == name:
                wav = orig_wav
            else:
                wav = os.path.join(tmp, v + ".wav")
                subprocess.run([enth, "render", patch(v), "--note", note, "--hold", "4.5", "--dur", "5", "--out", wav],
                               check=True, capture_output=True)
            hit = [r for r in compare(read_bank(enth, wav, f0, extra), modes) if r]
            ct = np.sqrt(np.mean([r[0] ** 2 for r in hit]))
            lev = np.sqrt(np.mean([r[1] ** 2 for r in hit]))
            t60 = np.median([abs(r[2] / r[3] - 1) * 100 for r in hit if r[2]])
            _, x = wavfile.read(wav)
            if x.ndim == 2:
                x = x.mean(axis=1)
            be = band_error(orig, x) if v != name else [0.0] * 4
            print(f"| {v} | {len(hit)} of {len(modes)} | {ct:.2f} ct | {lev:.2f} dB | {t60:.1f} % "
                  f"| {' / '.join(f'{e:.1f}' for e in be)} dB |")
        print()


def main():
    enth = sys.argv[1]
    tmp = tempfile.mkdtemp(prefix="snp-kit-")
    part1(enth, tmp)
    part2(enth, tmp)


if __name__ == "__main__":
    main()
