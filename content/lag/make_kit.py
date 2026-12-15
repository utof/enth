"""Write lane LAG's comparison kit (2026-12-15) with the enth CLI.

Usage: python3 make_kit.py ENTH   (from anywhere; writes patches/*.patch.json and jump.perf.json)

One BEFORE/AFTER pair on one performance (`jump.perf.json`: a held G3, macro 1 jumping 0 -> 1 at 0.6 s and back to 0
at 0.75 s), both built from one base patch (no audio is read):

- base: the `init` template with its saw removed, the hidden `glottis` (the voice's pulse source) into a `formant`
  set to an open vowel (F1 850 Hz, F2 1200 Hz), the envelope at full sustain;
- BEFORE: the base, macro 1 routed straight into `glottis1.level` (-85 %) and `formant1.f1` (-45 %, 850 Hz down to
  about 300 Hz): a closure and an opening at the speed of the macro (the engine's 10 ms smoothing);
- AFTER: the base, macro 1 routed into `lag1.input` (100 %) and `lag1` into the same two destinations at the same
  depths; `lag1` linear, rise 25 ms (the closure), fall 80 ms (the opening).
"""
import json, os, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "patches")

PERF = {
    "schema": "enth.perf/1",
    "dur_s": 1.6,
    "notes": [{"note": "G3", "vel": 100, "on_s": 0, "off_s": 1.3}],
    "controls": [
        {"control": "macro1", "time_s": 0.6, "value": 1},
        {"control": "macro1", "time_s": 0.75, "value": 0},
    ],
}

BASE = [
    {"remove": "osc1"},
    {"add": "glottis", "id": "glottis1"},
    {"add": "formant", "id": "formant1", "params": {"f1": "850Hz", "f2": "1200Hz"}},
    {"set": "env1.attack", "to": "30ms"},
    {"set": "env1.sustain", "to": "100%"},
    {"set": "env1.release", "to": "120ms"},
]

# The two destinations and their depths, the same in both versions.
DESTS = [("glottis1.level", "-85%"), ("formant1.f1", "-45%")]

BEFORE = [
    {"meta": {"name": "closure: direct (before)", "tags": ["lag-kit"],
              "description": "BEFORE: macro 1 moves the glottal source's level (-85 %) and the formant's F1 (-45 %) "
                             "directly, at the macro's 10 ms smoothing. Lane LAG kit."}},
] + [{"route": f"macro1 -> {d}", "depth": depth} for d, depth in DESTS]

AFTER = [
    {"meta": {"name": "closure: through a lag (after)", "tags": ["lag-kit"],
              "description": "AFTER: macro 1 into lag1 (linear, rise 25 ms, fall 80 ms), lag1 moving the glottal "
                             "source's level (-85 %) and the formant's F1 (-45 %). Lane LAG kit."}},
    {"add": "lag", "id": "lag1", "params": {"rise": "25ms", "fall": "80ms"}},
    {"route": "macro1 -> lag1.input", "depth": "100%"},
] + [{"route": f"lag1 -> {d}", "depth": depth} for d, depth in DESTS]


def run(enth, *args):
    subprocess.run([enth, *args], check=True, capture_output=True)


def main():
    enth = sys.argv[1]
    os.makedirs(OUT, exist_ok=True)
    with open(os.path.join(HERE, "jump.perf.json"), "w") as f:
        f.write(json.dumps(PERF, separators=(",", ":")) + "\n")
    for name, ops in (("before", BEFORE), ("after", AFTER)):
        path = os.path.join(OUT, f"closure-{name}.patch.json")
        run(enth, "new", "--template", "init", "--out", path)
        run(enth, "apply", path, "--ops", json.dumps(BASE))
        run(enth, "apply", path, "--ops", json.dumps(ops))
    print(f"wrote 2 patches to {OUT} and jump.perf.json")


if __name__ == "__main__":
    main()
