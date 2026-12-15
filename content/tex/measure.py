"""Measure lane TEX's comparison kit (2026-12-15): python3 measure.py ENTH [SCRATCH_DIR] (no dependencies).

Renders every patch of make_kit.py on its performance (`pluck.perf.json`, `pad.perf.json`) with the `enth` binary
given, reads the 32-bit float WAVs in pure Python and prints the README's tables:

- the attack: for each pluck note onset (the chord counts once), the first 10 ms (Hann, a 2048-point FFT): its level,
  spectral centroid and energy above 4 kHz, and the body's level 100 to 300 ms after the onset (the click is 30 ms
  long, so the body should not move);
- the texture's motion over the held part of each chord (0.8 to 2.8 s and 4.0 to 6.0 s): the spectral flux of the
  mid signal (2048-point Hann frames, hop 1024: the mean of sum((|X_t| - |X_t-1|)^2) / sum(|X_t|^2)), the
  inter-channel correlation and the side-to-mid ratio, and the layer's own level (AFTER minus BEFORE, against BEFORE);
- the stripped patch against the patch without the layer, sample for sample, and a copy of it recovered with
  `enth asset add` against the patch with the layer.
"""
import cmath, json, math, os, shutil, struct, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))


def read_wav(path):
    """Both channels of a 32-bit float WAV: (left, right, rate)."""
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
    assert bits == 32 and tag in (3, 0xFFFE) and channels == 2, fmt
    n = len(samples) // 4
    x = struct.unpack(f"<{n}f", samples[:4 * n])
    return list(x[0::2]), list(x[1::2]), rate


def fft(a):
    """Radix-2 FFT of a list of complex numbers whose length is a power of two."""
    n = len(a)
    a = list(a)
    j = 0
    for i in range(1, n):
        bit = n >> 1
        while j & bit:
            j ^= bit
            bit >>= 1
        j |= bit
        if i < j:
            a[i], a[j] = a[j], a[i]
    size = 2
    while size <= n:
        w = cmath.exp(-2j * math.pi / size)
        for start in range(0, n, size):
            wk = 1
            for k in range(size // 2):
                u, v = a[start + k], a[start + k + size // 2] * wk
                a[start + k], a[start + k + size // 2] = u + v, u - v
                wk *= w
        size <<= 1
    return a


def hann(n):
    return [0.5 - 0.5 * math.cos(2 * math.pi * i / n) for i in range(n)]


def spectrum(x, start, n, size=2048):
    """|X| of x[start:start+n] under a Hann window, zero-padded to `size`: (magnitudes of bins 0..size/2, bin Hz)."""
    w = hann(n)
    frame = [x[start + i] * w[i] if start + i < len(x) else 0.0 for i in range(n)] + [0.0] * (size - n)
    return [abs(v) for v in fft(frame)[:size // 2 + 1]]


def db(v):
    return 20 * math.log10(v) if v > 0 else -200.0


def rms(x):
    return math.sqrt(sum(v * v for v in x) / max(1, len(x)))


def render(enth, patch, perf, out):
    r = subprocess.run([enth, "render", os.path.join(HERE, "patches", patch + ".patch.json"), "--perf",
                        os.path.join(HERE, perf), "--out", out], capture_output=True, text=True)
    if r.returncode != 0:
        sys.exit(f"{patch}: {r.stdout}{r.stderr}")
    return read_wav(out), r.stderr.strip()


def onsets(perf_path, rate):
    notes = json.load(open(perf_path))["notes"]
    return sorted({int(round(n["on_s"] * rate)) for n in notes})


def attack(enth, scratch):
    rows = []
    for patch in ("pluck-before", "pluck-attack", "pluck-attack-low"):
        (l, r, rate), _ = render(enth, patch, "pluck.perf.json", os.path.join(scratch, patch + ".wav"))
        mid = [(a + b) * 0.5 for a, b in zip(l, r)]
        n = int(0.010 * rate)
        hz = rate / 2048
        cells = []
        for on in onsets(os.path.join(HERE, "pluck.perf.json"), rate):
            mags = spectrum(mid, on, n)
            power = [m * m for m in mags]
            total = sum(power)
            centroid = sum(p * k * hz for k, p in enumerate(power)) / total
            high = sum(p for k, p in enumerate(power) if k * hz >= 4000) / total
            body = rms(mid[on + int(0.1 * rate):on + int(0.3 * rate)])
            cells.append((db(rms(mid[on:on + n])), centroid, 10 * math.log10(high) if high > 0 else -200, db(body)))
        rows.append((patch, cells))
    return rows


def motion(x_l, x_r, rate, spans):
    mid = [(a + b) * 0.5 for a, b in zip(x_l, x_r)]
    fluxes, corr, side_mid = [], [], []
    for a, b in spans:
        s, e = int(a * rate), int(b * rate)
        prev = None
        for start in range(s, e - 2048, 1024):
            mags = spectrum(mid, start, 2048)
            if prev is not None:
                num = sum((m - p) ** 2 for m, p in zip(mags, prev))
                den = sum(m * m for m in mags)
                fluxes.append(num / den if den > 0 else 0.0)
            prev = mags
        l, r = x_l[s:e], x_r[s:e]
        ml, mr = sum(l) / len(l), sum(r) / len(r)
        sxy = sum((u - ml) * (v - mr) for u, v in zip(l, r))
        sxx = sum((u - ml) ** 2 for u in l)
        syy = sum((v - mr) ** 2 for v in r)
        corr.append(sxy / math.sqrt(sxx * syy))
        side = [(u - v) * 0.5 for u, v in zip(l, r)]
        side_mid.append(db(rms(side)) - db(rms([(u + v) * 0.5 for u, v in zip(l, r)])))
    return sum(fluxes) / len(fluxes), corr, side_mid


def texture(enth, scratch):
    spans = [(0.8, 2.8), (4.0, 6.0)]
    out = {}
    wavs = {}
    for patch in ("pad-before", "pad-grain", "pad-grain-solo", "pad-grain-stripped"):
        (l, r, rate), said = render(enth, patch, "pad.perf.json", os.path.join(scratch, patch + ".wav"))
        wavs[patch] = (l, r)
        if patch != "pad-grain-stripped":
            out[patch] = motion(l, r, rate, spans)
        else:
            out["said"] = said
    (bl, br), (gl, gr) = wavs["pad-before"], wavs["pad-grain"]
    layer = []
    for a, b in spans:
        s, e = int(a * rate), int(b * rate)
        diff = [(gl[i] - bl[i] + gr[i] - br[i]) * 0.5 for i in range(s, e)]
        base = [(bl[i] + br[i]) * 0.5 for i in range(s, e)]
        layer.append(db(rms(diff)) - db(rms(base)))
    out["layer_db"] = layer
    sl, sr = wavs["pad-grain-stripped"]
    out["stripped_equals_before"] = (sl == bl and sr == br)
    # The recovery: a copy of the stripped patch, the texture put back, rendered again.
    copy = os.path.join(scratch, "recovered.patch.json")
    shutil.copyfile(os.path.join(HERE, "patches", "pad-grain-stripped.patch.json"), copy)
    r = subprocess.run([enth, "asset", "add", copy, os.path.join(HERE, "sounds", "texture.wav"), "--format", "json"],
                       capture_output=True, text=True)
    out["recovery"] = json.loads(r.stdout)["outcome"] if r.returncode == 0 else r.stdout + r.stderr
    wav = os.path.join(scratch, "recovered.wav")
    subprocess.run([enth, "render", copy, "--perf", os.path.join(HERE, "pad.perf.json"), "--out", wav],
                   capture_output=True, check=True)
    rl, rr, _ = read_wav(wav)
    out["recovered_equals_after"] = (rl == gl and rr == gr)
    return out


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    enth = sys.argv[1]
    scratch = sys.argv[2] if len(sys.argv) > 2 else tempfile.mkdtemp(prefix="tex-kit-")
    os.makedirs(scratch, exist_ok=True)
    print("## Attack (pluck.perf.json): per onset, the first 10 ms (level, centroid, share of its energy above 4 kHz), "
          "the body")
    for patch, cells in attack(enth, scratch):
        print(f"\n{patch}")
        print("| onset | first 10 ms, dB | centroid, Hz | share above 4 kHz, dB | body 100-300 ms, dB |")
        print("| --- | --- | --- | --- | --- |")
        for i, (lv, c, h, b) in enumerate(cells):
            print(f"| {i + 1} | {lv:.1f} | {c:.0f} | {h:.1f} | {b:.2f} |")
    t = texture(enth, scratch)
    print("\n## Texture (pad.perf.json, held parts 0.8-2.8 s and 4.0-6.0 s)")
    print("| patch | spectral flux | inter-channel correlation | side / mid, dB |")
    print("| --- | --- | --- | --- |")
    for patch in ("pad-before", "pad-grain", "pad-grain-solo"):
        flux, corr, sm = t[patch]
        print(f"| {patch} | {flux:.5f} | {corr[0]:.3f}, {corr[1]:.3f} | {sm[0]:.1f}, {sm[1]:.1f} |")
    print(f"\nthe grain layer (pad-grain minus pad-before) against pad-before: {t['layer_db'][0]:.1f}, "
          f"{t['layer_db'][1]:.1f} dB")
    print(f"pad-grain-stripped equals pad-before sample for sample: {t['stripped_equals_before']}")
    print(f"what enth said rendering the stripped patch: {t['said']}")
    print(f"enth asset add on a copy of it with sounds/texture.wav: {t['recovery']}; the render equals pad-grain "
          f"sample for sample: {t['recovered_equals_after']}")


if __name__ == "__main__":
    main()
