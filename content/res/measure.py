"""Measure the modal comparison kit (lane RES, 2026-12-15): python3 measure.py ENTH [SCRATCH_DIR] (no dependencies).

Renders every patch of make_kit.py at its set's note (held 2.5 s, 3 s long) with the `enth` binary given, reads each
render back through `enth spectrum --partials` (the window's strongest peaks: frequency, onset level, T60 from a second
window) and prints the README's table:

- modes: how many of the published ratios the render holds (a peak within 30 cents of the note times the ratio), and
  the worst of those in cents;
- T60: the worst T60 of the matched modes against the lists' decays (%), for the two banks that hold the lists;
- levels: each matched mode's onset level as read (dB under the loudest), the lists' levels beside them;
- attack: the peak over the first 30 ms against the RMS over 0.3-0.6 s (dB), and the peak in dBFS.
"""
import json, math, os, struct, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from make_kit import SETS  # noqa: E402

NOTES = {"C3": 48, "C4": 60, "C5": 72}
# Analysis windows (default 250 ms): the membrane's modes (2,1) and (0,2) are 21 Hz apart at C3, so its window is
# longer; the marimba's third mode falls 60 dB in 150 ms, so its window (and the gap to the second) is shorter.
WINDOW = {"membrane": 0.5, "marimba": 0.1}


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


def db(v):
    return 20 * math.log10(max(v, 1e-12))


def measure(enth, wav, note, name):
    x, rate = read_wav(wav)
    attack = max(abs(s) for s in x[:int(0.03 * rate)])
    sustain = x[int(0.3 * rate):int(0.6 * rate)]
    rms = math.sqrt(sum(s * s for s in sustain) / len(sustain))
    w = WINDOW.get(name, 0.25)
    out = subprocess.run([enth, "spectrum", f"{wav}@0.02", "--hz", f"{hz(note):.3f}", "--window", f"{w}",
                          "--partials", "modal1", "--decay-at", f"{0.02 + w:.3f}"],
                         capture_output=True, text=True, check=True)
    bank = json.loads(out.stdout)["partials"]
    return bank["partials"], db(attack) - db(rms), db(max(abs(s) for s in x))


def main():
    if len(sys.argv) < 2:
        sys.exit("usage: python3 measure.py ENTH [SCRATCH_DIR]")
    enth = sys.argv[1]
    scratch = sys.argv[2] if len(sys.argv) > 2 else tempfile.mkdtemp(prefix="res-kit-")
    rows = []
    for name, note, _, ratios, levels, decays, _ in SETS:
        for which in ("comb", "partials", "modal"):
            p = os.path.join(HERE, "patches", f"{name}-{which}.patch.json")
            wav = os.path.join(scratch, f"{name}-{which}.wav")
            subprocess.run([enth, "render", p, "--note", note, "--hold", "2.5s", "--dur", "3s", "--out", wav],
                           capture_output=True, check=True)
            peaks, attack, peak = measure(enth, wav, note, name)
            matched, worst_ct, worst_t60, read = 0, 0.0, 0.0, []
            for r, l, d in zip(ratios, levels, decays):
                near = min(peaks, key=lambda q: abs(math.log2(q["ratio"] / r)))
                ct = 1200 * math.log2(near["ratio"] / r)
                if abs(ct) < 30:
                    matched += 1
                    worst_ct = max(worst_ct, abs(ct))
                    read.append(f"{round(near['onset_db']) + 0:d}")
                    if which != "comb" and near.get("t60_s"):
                        worst_t60 = max(worst_t60, abs(near["t60_s"] / (d / 1000) - 1))
                else:
                    read.append("-")
            t60 = f"{100 * worst_t60:.2f}" if which != "comb" else "n/a"
            rows.append(f"| {name} | `{name}-{which}` | {matched}/{len(ratios)} | {worst_ct:.2f} | {t60} | "
                        f"{' '.join(read)} ({' '.join(str(v) for v in levels)}) | {attack:+.1f} | {peak:+.1f} |")
    print("| Set | Patch | Modes held | Worst (ct) | Worst T60 (%) | Levels read (lists) | Attack over sustain (dB) "
          "| Peak (dBFS) |")
    print("| --- | --- | --- | --- | --- | --- | --- | --- |")
    print("\n".join(rows))


if __name__ == "__main__":
    main()
