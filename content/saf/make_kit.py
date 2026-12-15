"""Write lane SAF's comparison kit (2026-12-14; brought into the repo by lane FIX, 2026-12-15) with the enth CLI.

Usage: python3 make_kit.py ENTH   (from anywhere; writes patches/*.patch.json and the two performances)

Five BEFORE/AFTER pairs, each AFTER its BEFORE plus the hidden `safety` stage at its defaults (`{"add": "safety"}`:
ceiling -1 dBFS, knee 3 dB, hold 20 ms, release 200 ms), made from the CLI's templates (no audio is read):

- hot: the `pad_2osc` template with the master at +12 dB, on a four-note chord (`chord.perf.json`);
- warm: the `bass_sub` template with the master at +6 dB, on a bass line (`bass.perf.json`);
- ring: the `init` template with a `ladder` at resonance 100 % and 700 Hz (it self-oscillates), the master at +12 dB,
  on the chord;
- init: the `init` template as it comes, on the default note;
- quiet: `init` with the master at -12 dB (below the stage's knee), on the default note.
"""
import json, os, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "patches")


def note(n, vel, on, off):
    return {"note": n, "vel": vel, "on_s": on, "off_s": off}


PERFS = {
    "chord": {"schema": "enth.perf/1", "dur_s": 4,
              "notes": [note(n, 110, 0, 2.5) for n in ("C3", "E3", "G3", "B3")]},
    "bass": {"schema": "enth.perf/1", "dur_s": 4,
             "notes": [note("C2", 120, 0, 0.4), note("C2", 120, 0.5, 0.9), note("G1", 120, 1, 1.4),
                       note("A#1", 120, 1.5, 3)]},
}

# (pair, template, edits: --set and --ops arguments of one `enth apply`)
PAIRS = [
    ("hot", "pad_2osc", ["--set", "master.level=+12dB"]),
    ("warm", "bass_sub", ["--set", "master.level=+6dB"]),
    ("ring", "init", ["--set", "master.level=+12dB",
                      "--ops", '[{"add":"ladder","id":"ladder1","params":{"resonance":"100%","cutoff":"700Hz"}}]']),
    ("init", "init", []),
    ("quiet", "init", ["--set", "master.level=-12dB"]),
]


def run(enth, *args):
    subprocess.run([enth, *args], check=True, capture_output=True)


def main():
    enth = sys.argv[1]
    os.makedirs(OUT, exist_ok=True)
    for name, p in PERFS.items():
        with open(os.path.join(HERE, name + ".perf.json"), "w") as f:
            f.write(json.dumps(p, separators=(",", ":")) + "\n")
    for pair, template, edits in PAIRS:
        before = os.path.join(OUT, f"{pair}-before.patch.json")
        after = os.path.join(OUT, f"{pair}-after.patch.json")
        run(enth, "new", "--template", template, "--out", before)
        if edits:
            run(enth, "apply", before, *edits)
        with open(before) as src, open(after, "w") as dst:
            dst.write(src.read())
        run(enth, "apply", after, "--ops", '{"add":"safety"}')
    print(f"wrote {2 * len(PAIRS)} patches to {OUT}")


if __name__ == "__main__":
    main()
