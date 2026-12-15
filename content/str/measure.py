"""Measure the string comparison kit (lane STR, 2026-12-15): python3 measure.py ENTH [SCRATCH_DIR] (no dependencies).

Renders every patch of make_kit.py on single notes (C2, C3, C4, C5, each held 2.5 s in a 3 s clip, so no release
tail overlaps) with the `enth` binary given, and reads each render in pure Python: partials 1 to 8 from two
Blackman-Harris windows (each 16 periods long) 0.1 s apart, their frequency from the phase advance (first over 128
samples, then over the 0.1 s) and their T60 from the level fall. Prints the README's tables:

- tuning: each partial against `k·f0` (comb) or the stiff-string law for the patch's `stiffness` (string), the
  worst of partials 2 to 8 and the fundamental;
- decay: the fundamental's T60 and the 2nd, 4th and 8th partials' T60 over it;
- pick comb: for each string patch, each partial's level against the same patch with `position` 0 (the same noise:
  the render seed is fixed), beside the comb's formula `|1 - c·e^(-i·2π·r_k·β)| / √(1 + c²)` (`r_k` the partial's
  ratio to the fundamental: `k` stretched by the stiffness law; `c = min(1, β / 5 %)`).
"""
import cmath, json, math, os, struct, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from make_kit import SETS  # noqa: E402

NOTES = {"C2": 36, "C3": 48, "C4": 60, "C5": 72}


def hz(note):
    return 440.0 * 2 ** ((NOTES[note] - 69) / 12)


def read_wav(path):
    """The left channel of a 32-bit float WAV."""
    data = open(path, "rb").read()
    pos, fmt, samples = 12, None, None
    while pos + 8 <= len(data):
        cid, size = data[pos:pos + 4], struct.unpack("<I", data[pos + 4:pos + 8])[0]
        body = data[pos + 8:pos + 8 + size]
        if cid == b"fmt ":
            fmt = struct.unpack("<HHIIHH", body[:16])
        elif cid == b"data":
            samples = body
        pos += 8 + size + (size & 1)
    tag, channels, rate, _, _, bits = fmt
    assert bits == 32 and tag in (3, 0xFFFE), fmt
    n = len(samples) // 4
    x = struct.unpack(f"<{n}f", samples[:4 * n])
    return list(x[0::channels]), rate


def window(n):
    a = (0.35875, 0.48829, 0.14128, 0.01168)
    return [a[0] - a[1] * math.cos(2 * math.pi * i / n) + a[2] * math.cos(4 * math.pi * i / n)
            - a[3] * math.cos(6 * math.pi * i / n) for i in range(n)]


def tone(x, start, f, n, rate, w):
    """The windowed DTFT at f Hz of x[start:start+n], phase referred to sample 0: (amplitude, phase)."""
    acc = 0j
    step = cmath.exp(-2j * math.pi * f / rate)
    z = cmath.exp(-2j * math.pi * f * start / rate)
    for i in range(n):
        acc += x[start + i] * w[i] * z
        z *= step
    return 2 * abs(acc) / sum(w), cmath.phase(acc)


def partial(x, rate, f, start, n, w, gap):
    """A partial near f: (Hz, amplitude at start, T60 s)."""
    def advance(f, g):
        a0, p0 = tone(x, start, f, n, rate, w)
        a1, p1 = tone(x, start + g, f, n, rate, w)
        d = p1 - p0
        d -= 2 * math.pi * round(d / (2 * math.pi))
        return f + d * rate / (2 * math.pi * g), a0, a1
    f1, _, _ = advance(f, 128)
    f2, a0, a1 = advance(f1, gap)
    fall = 20 * math.log10(a0 / a1) if a1 > 0 else float("inf")
    return f2, a0, (60 * gap / rate / fall) if fall > 1e-6 else float("inf")


def law(k, b):
    return k * math.sqrt((1 + b * k * k) / (1 + b))


def render(enth, patch, note, wav):
    subprocess.run([enth, "render", patch, "--note", note, "--hold", "2.5s", "--dur", "3s", "--out", wav],
                   capture_output=True, check=True)
    return read_wav(wav)


def analyse(x, rate, f0, b):
    period = rate / f0
    n = 1 << math.ceil(math.log2(16 * period))
    w = window(n)
    start, gap = int(0.05 * rate), int(0.1 * rate)
    out = []
    for k in range(1, 9):
        want = f0 * law(k, b)
        if want > 0.45 * rate:
            break
        got, amp, t60 = partial(x, rate, want, start, n, w, gap)
        out.append((k, 1200 * math.log2(got / want), amp, t60))
    return out


def main():
    if len(sys.argv) < 2:
        sys.exit("usage: python3 measure.py ENTH [SCRATCH_DIR]")
    enth = sys.argv[1]
    scratch = sys.argv[2] if len(sys.argv) > 2 else tempfile.mkdtemp(prefix="str-kit-")
    tuning, decay, notches = [], [], []
    for name, _, _, _, string in SETS:
        for which in ("comb", "string"):
            path = os.path.join(HERE, "patches", f"{name}-{which}.patch.json")
            b = 0.004 * (string.get("stiffness", 0) / 100) ** 3 if which == "string" else 0.0
            cells_t, cells_d = [], []
            for note in NOTES:
                x, rate = render(enth, path, note, os.path.join(scratch, f"{name}-{which}-{note}.wav"))
                parts = analyse(x, rate, hz(note), b)
                f1 = parts[0][1]
                worst = max(parts[1:], key=lambda p: abs(p[1]))
                cells_t.append(f"{f1:+.3f} / {worst[1]:+.2f} (k{worst[0]})")
                t1 = parts[0][3]
                ratios = {p[0]: p[3] / t1 for p in parts}
                cells_d.append(f"{t1:.2f} s; " + " ".join(f"{ratios[k]:.2f}" if k in ratios else "-"
                                                            for k in (2, 4, 8)))
                if which == "string" and string.get("position", 0) > 0 and note == "C3":
                    flat = json.load(open(path))
                    flat["voice_fx"][0]["params"]["position"] = 0
                    flat_path = os.path.join(scratch, f"{name}-flat.patch.json")
                    json.dump(flat, open(flat_path, "w"))
                    y, _ = render(enth, flat_path, note, os.path.join(scratch, f"{name}-flat-{note}.wav"))
                    ref = analyse(y, rate, hz(note), b)
                    beta = string["position"] / 100
                    c = min(1.0, beta / 0.05)
                    row = []
                    for (k, _, a, _), (_, _, r, _) in zip(parts, ref):
                        want = abs(1 - c * cmath.exp(-2j * math.pi * law(k, b) * beta)) / math.sqrt(1 + c * c)
                        row.append(f"{20 * math.log10(a / r):+.1f} ({20 * math.log10(max(want, 1e-6)):+.1f})")
                    notches.append(f"| `{name}-string` | {string['position']} % | " + " | ".join(row) + " |")
            tuning.append(f"| `{name}-{which}` | " + " | ".join(cells_t) + " |")
            decay.append(f"| `{name}-{which}` | " + " | ".join(cells_d) + " |")
    head = " | ".join(NOTES)
    print(f"Tuning: fundamental / worst of partials 2-8, cents\n\n| Patch | {head} |\n| --- |"
          + " --- |" * len(NOTES))
    print("\n".join(tuning))
    print(f"\nDecay: the fundamental's T60; partials 2, 4 and 8's T60 over it\n\n| Patch | {head} |\n| --- |"
          + " --- |" * len(NOTES))
    print("\n".join(decay))
    print("\nPick comb at C3: each partial's level against position 0, dB (the comb's formula)\n\n| Patch | Position | "
          + " | ".join(f"k{k}" for k in range(1, 9)) + " |\n| --- | --- |" + " --- |" * 8)
    print("\n".join(notches))


if __name__ == "__main__":
    main()
