"""Measure lane MRF's comparison kit (2026-12-20; NOT RUN by the lane, which had no build: its VERIFY.md lists it).
Needs numpy. Lane SPC's `content/spc/measure.py`, with this kit's four versions, all on `line-*`.

Usage: python3 measure.py ENTH   (from anywhere, after make_kit.py; renders into a temporary folder)

Renders each patch at C3 and G4 with `enth render` on its performance (`line-*`; 48 kHz, 32-bit float) and reads the
left channel:

- harmonics 1 to 5 of the note every 0.25 s from 0.25 to 3.75 s: a 4,096-sample Blackman window centred there, each
  harmonic the root of the power within +-3 bins, in dB against harmonic 1 in the same window;
- the RMS of 0.1 s around each time, in dB against the first (0.25 s);
- per version: the routes in the patch, the RMS and H3 / H4 at the crossing (1.75 s), the largest RMS deviation
  over the move (0.25-3.25 s), and the largest difference between the C3 and G4 readings of H1-H4 (where both
  stand above -30 dB).
"""
import json, os, struct, subprocess, sys, tempfile

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
F0 = {"C3": 130.8128, "G4": 391.9954}
VERSIONS = (("before1", "line", "Before, spectrum"), ("before2", "line", "Before, two partials banks"),
            ("after1", "line", "After, harmonics"), ("after2", "line", "After, harmonics with detunes"))
TIMES = [round(0.25 * i, 2) for i in range(1, 16)]
TABLE_TIMES = (0.5, 1.0, 1.75, 2.5, 3.0, 3.25)
N = 4096


def read(path):
    data = open(path, "rb").read()
    pos, fmt, raw = 12, None, None
    while pos < len(data):
        cid, size = data[pos:pos + 4], struct.unpack("<I", data[pos + 4:pos + 8])[0]
        body = data[pos + 8:pos + 8 + size]
        if cid == b"fmt ":
            fmt = struct.unpack("<HHIIHH", body[:16])
        elif cid == b"data":
            raw = body
        pos += 8 + size + (size & 1)
    tag, ch, sr, _, _, bits = fmt
    assert tag in (3, 0xFFFE) and bits == 32, fmt
    return np.frombuffer(raw, dtype="<f4").reshape(-1, ch)[:, 0].astype(np.float64), sr


def analyse(x, sr, f0):
    w = np.blackman(N)
    out = []
    for t in TIMES:
        s = int(t * sr) - N // 2
        p = np.abs(np.fft.rfft(x[s:s + N] * w)) ** 2
        hs = []
        for k in range(1, 6):
            c = int(round(k * f0 * N / sr))
            hs.append(np.sqrt(p[c - 3:c + 4].sum()))
        rms = np.sqrt(np.mean(x[int(t * sr) - 2400:int(t * sr) + 2400] ** 2))
        out.append((hs, rms))
    rms0 = out[0][1]
    return {t: ([20 * np.log10(max(h / hs[0], 1e-9)) for h in hs], 20 * np.log10(rms / rms0))
            for t, (hs, rms) in zip(TIMES, out)}


def main():
    enth = sys.argv[1]
    tmp = tempfile.mkdtemp(prefix="mrf-kit-")
    res = {}
    for v, perf, _ in VERSIONS:
        for note, f0 in F0.items():
            wav = os.path.join(tmp, f"{v}-{note}.wav")
            subprocess.run([enth, "render", os.path.join(HERE, "patches", v + ".patch.json"), "--perf",
                            os.path.join(HERE, f"{perf}-{note}.perf.json"), "--out", wav], check=True,
                           capture_output=True)
            x, sr = read(wav)
            res[v, note] = analyse(x, sr, f0)
    f = lambda d: f"{d:.1f}" if d > -150 else "off"
    print("C3: H3 and H4 in dB against H1, the RMS of 0.1 s in dB against the first window\n")
    print("| t (s) | " + " | ".join(f"{label}: H3 | H4 | RMS" for _, _, label in VERSIONS) + " |")
    print("| --- |" + " --- | --- | --- |" * len(VERSIONS))
    for t in TABLE_TIMES:
        cells = []
        for v, _, _ in VERSIONS:
            hs, rms = res[v, "C3"][t]
            cells.append(f"{f(hs[2])} | {f(hs[3])} | {rms:+.2f}")
        print(f"| {t:.2f} | " + " | ".join(cells) + " |")
    print("\n| Version | Routes | RMS at the crossing (C3 / G4) | Largest RMS deviation over the move (C3 / G4) "
          "| H3 / H4 at the crossing (C3) | C3 against G4, H1-H4 |")
    print("| --- | --- | --- | --- | --- | --- |")
    for v, _, label in VERSIONS:
        with open(os.path.join(HERE, "patches", v + ".patch.json")) as fh:
            routes = len(json.load(fh).get("routes", []))
        move = [t for t in TIMES if 0.25 <= t <= 3.25]
        cross = " / ".join(f"{res[v, n][1.75][1]:+.2f} dB" for n in F0)
        dev = " / ".join(f"{max(abs(res[v, n][t][1]) for t in move):.2f} dB" for n in F0)
        hs = res[v, "C3"][1.75][0]
        # Harmonics 1-4 where both readings stand above -30 dB (deeper, the window's leakage differs by pitch).
        pitch = max(abs(a - b) for t in TIMES for a, b in zip(res[v, "C3"][t][0][:4], res[v, "G4"][t][0][:4])
                    if a > -30 and b > -30)
        print(f"| {label} | {routes} | {cross} | {dev} | {f(hs[2])} / {f(hs[3])} dB | within {pitch:.2f} dB |")


if __name__ == "__main__":
    main()
