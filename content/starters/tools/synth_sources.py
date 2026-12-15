"""Synthesise the two source sounds the morphing lead's spectra are read from (no recordings).

A and B are 1.5 s of C3 (130.81 Hz): 24 harmonics falling 6 dB per octave, with a resonance (+12 dB, a third of an
octave wide) on harmonic 3 in A and on harmonic 4 in B, and the other of the two pulled 18 dB down, so A's third
harmonic falls as B's fourth rises (the case of docs/agent-feedback-backlog.md). `write_sources(folder)` writes a.wav and b.wav there,
mono 32-bit float at 48 kHz.
"""
import math, os, struct
SR, F0, DUR = 48000, 130.8128, 1.5


def levels(peak, dip):
    out = []
    for k in range(1, 25):
        l = -6.02 * math.log2(k) + 12 * math.exp(-0.5 * (math.log2(k / peak) / (1 / 3)) ** 2)
        if k == dip:
            l -= 18
        out.append(l)
    return out


def write(path, lv):
    n = int(SR * DUR)
    amps = [10 ** (l / 20) for l in lv]
    phases = [((k - 1) ** 2) * math.pi / 24 for k in range(1, 25)]  # low-crest phases
    x = [sum(a * math.sin(2 * math.pi * F0 * k * i / SR + p) for k, (a, p) in enumerate(zip(amps, phases), 1))
         for i in range(n)]
    peak = max(abs(v) for v in x)
    x = [0.5 * v / peak for v in x]
    data = struct.pack(f"<{n}f", *x)
    with open(path, "wb") as f:
        f.write(b"RIFF" + struct.pack("<I", 36 + len(data)) + b"WAVEfmt " +
                struct.pack("<IHHIIHH", 16, 3, 1, SR, SR * 4, 4, 32) + b"data" + struct.pack("<I", len(data)) + data)


def write_sources(folder):
    write(os.path.join(folder, "a.wav"), levels(3, 4))
    write(os.path.join(folder, "b.wav"), levels(4, 3))
