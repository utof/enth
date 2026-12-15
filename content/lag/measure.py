"""Measure lane LAG's comparison kit (2026-12-15): python3 measure.py ENTH (no dependencies; a few seconds).

1. The kit as rendered: BEFORE and AFTER on `jump.perf.json` (48 kHz, 32-bit float) into a temporary folder; the left
   channel's RMS level in windows of two periods of G3 (490 samples, 10.2 ms; a window is placed by its centre, so it
   smears a move by about 5 ms either side). It prints the open level (the mean over 0.45-0.58 s), the closed level
   (the mean over the 20 ms before 0.75 s), the level at times after each move of macro 1 (up at 0.6 s: the closure;
   down at 0.75 s: the opening), and the time from each move until the level stays within 1 dB of where it goes. The
   level is the sound's (the formant's move changes it too), not the control's: part 2 times the control.
2. The control alone: two probe patches built here, a sine at full sustain whose `level` macro 1 moves at 100 %,
   directly (BEFORE) or through a lag with the AFTER patch's own `lag1` settings (AFTER), rendered on the same
   performance. The sine's amplitude in every sample (A^2 = (x[n]^2 - x[n-1] x[n+1]) / sin^2 w, exact for a steady
   sine) gives the times from each move at which the level is 10, 50, 90 and 99.9 % of the way.
"""
import json, math, os, shutil, struct, subprocess, sys, tempfile
from array import array

HERE = os.path.dirname(os.path.abspath(__file__))
PERF = os.path.join(HERE, "jump.perf.json")
SR = 48_000
UP, DOWN = 0.6, 0.75
G3 = 440.0 * 2 ** ((55 - 69) / 12)


def run(enth, *args):
    return subprocess.run([enth, *args], check=True, capture_output=True, text=True).stdout


def left(path):
    """The left channel of a 32-bit float WAV."""
    b = open(path, "rb").read()
    i, channels = 12, 2
    while i < len(b):
        cid, n = b[i:i + 4], int.from_bytes(b[i + 4:i + 8], "little")
        if cid == b"fmt ":
            fmt, channels = struct.unpack("<HH", b[i + 8:i + 12])
            assert fmt == 3, "a 32-bit float WAV"
        if cid == b"data":
            x = array("f")
            x.frombytes(b[i + 8:i + 8 + n])
            return list(x[0::channels])
        i += 8 + n + (n & 1)
    raise ValueError(path)


def envelope(x, win=490, hop=48):
    """RMS in windows of `win` samples every `hop`; the time of each window's centre."""
    c = [0.0]
    for v in x:
        c.append(c[-1] + v * v)
    return [((s + win / 2) / SR, math.sqrt((c[s + win] - c[s]) / win)) for s in range(0, len(x) - win, hop)]


def mean(env, a, b):
    v = [e for t, e in env if a <= t < b]
    return sum(v) / len(v)


def crossing(curve, start, level, down):
    """The first time from `start` at which `curve` passes `level` (downward when `down`)."""
    for t, e in curve:
        if t >= start and (e <= level if down else e >= level):
            return t
    return float("nan")


def ways(curve, start, frm, to, fractions):
    """Times from `start` at which `curve` has gone each fraction of the way from `frm` to `to`."""
    down = to < frm
    return [crossing(curve, start, frm + f * (to - frm), down) - start for f in fractions]


def amplitude(x):
    s2 = math.sin(2 * math.pi * G3 / SR) ** 2
    return [((n + 1) / SR, math.sqrt(max(0.0, (x[n] ** 2 - x[n - 1] * x[n + 1]) / s2))) for n in range(1, len(x) - 1)]


def probe(enth, tmp, name, lag):
    path = os.path.join(tmp, f"probe-{name}.patch.json")
    run(enth, "new", "--template", "init", "--out", path)
    ops = [
        {"set": "osc1.wave", "to": "sine"}, {"set": "osc1.phase_mode", "to": "reset"},
        {"set": "osc1.level", "to": "0%"}, {"set": "env1.attack", "to": "0ms"},
        {"set": "env1.sustain", "to": "100%"},
    ]
    if lag is None:
        ops.append({"route": "macro1 -> osc1.level", "depth": "100%"})
    else:
        ops += [{"add": "lag", "id": "lag1", "params": lag}, {"route": "macro1 -> lag1.input", "depth": "100%"},
                {"route": "lag1 -> osc1.level", "depth": "100%"}]
    run(enth, "apply", path, "--ops", json.dumps(ops))
    wav = os.path.join(tmp, f"probe-{name}.wav")
    run(enth, "render", path, "--perf", PERF, "--out", wav)
    return amplitude(left(wav))


def main():
    enth = sys.argv[1]
    tmp = tempfile.mkdtemp(prefix="lag-kit-")
    try:
        after = json.load(open(os.path.join(HERE, "patches", "closure-after.patch.json")))
        lag = next(m for m in after["modulators"] if m["id"] == "lag1")["params"]
        print(f"AFTER's lag1: {json.dumps(lag)}\n")
        offsets = (0, 5, 10, 15, 20, 25, 30, 40, 60, 80, 100)
        db = lambda a: 20 * math.log10(a)
        head = " | ".join(f"+{t}" for t in offsets)
        print(f"Level (dBFS RMS) at ms after the move, and ms until it stays within 1 dB:\n")
        print(f"| Version | Move | Open, closed | {head} | Within 1 dB |")
        print("| --- | --- | --- | " + " | ".join("---" for _ in offsets) + " | --- |")
        for v in ("before", "after"):
            wav = os.path.join(tmp, f"{v}.wav")
            run(enth, "render", os.path.join(HERE, "patches", f"closure-{v}.patch.json"), "--perf", PERF, "--out", wav)
            env = [(t, db(max(e, 1e-9))) for t, e in envelope(left(wav), hop=48)]
            o, c = mean(env, 0.45, 0.58), mean(env, DOWN - 0.02, DOWN)
            for move, at, goal, end in (("closure", UP, c, DOWN - 0.006), ("opening", DOWN, o, 1.25)):
                at_ms = [next(e for t, e in env if t >= at + ms / 1000) for ms in offsets]
                last_out = max((t for t, e in env if at <= t < end and abs(e - goal) > 1.0), default=at)
                print(f"| {v.upper() if move == 'closure' else ''} | {move} | {o:.1f}, {c:.1f} | "
                      + " | ".join(f"{e:.1f}" for e in at_ms) + f" | {1000 * (last_out - at) + 1:.0f} |")
        print("\nThe control alone (a sine's level moved by macro 1 at 100 %), ms from the macro's move to 10, 50, 90 "
              "and 99.9 % of the way:\n")
        print("| Probe | Up: 10 / 50 / 90 / 99.9 % | Down: 10 / 50 / 90 / 99.9 % |")
        print("| --- | --- | --- |")
        for name, settings in (("direct", None), ("lag", lag)):
            a = probe(enth, tmp, name, settings)
            top = mean(a, DOWN - 0.02, DOWN)
            f = (0.1, 0.5, 0.9, 0.999)
            up = ways(a, UP, 0.0, top, f)
            down = ways(a, DOWN, top, 0.0, f)
            fmt = lambda ts: " / ".join(f"{1000 * t:.1f}" for t in ts)
            print(f"| {name} | {fmt(up)} | {fmt(down)} |")
    finally:
        shutil.rmtree(tmp)


if __name__ == "__main__":
    main()
