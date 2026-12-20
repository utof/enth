"""Write lane MRF's comparison kit (2026-12-20) with the enth CLI.

Usage: python3 make_kit.py ENTH          (from anywhere; writes patches/*.patch.json and the two performances)
       python3 make_kit.py --perfs-only  (the two performances alone; they need no binary)

Lane SPC's choir case (content/spc/): harmonics 1 and 2 held at 0 and -6 dB, harmonic 3 falling from 0 dB to off as
harmonic 4 rises from off to 0 dB, from 0.25 s to 3.25 s of a note held 3.5 s (a 4 s clip), at C3 and at G4, on ONE
straight macro lane (`macro1`, 2 points, `line-*.perf.json`, the same moves as SPC's). Four patches:

- before1: one hidden `spectrum` (`a` = `0 -6 0`, `b` = `0 -6 off 0`, phases reset), macro1 on `morph` (100 %):
  lane SPC's AFTER, the table-based morph;
- before2: two hidden `partials` banks, the first with A's levels, the second with B's (harmonic ratios, phases
  reset, the second at level 0 %), macro1 on `partials1.level` (-100 %) and `partials2.level` (+100 %): what the
  partial bank does today for a morph, a linear cross-fade of two banks;
- after1: one hidden `harmonics` with the same A and B, macro1 on `morph` (100 %): the new kind, no detune, no decay;
- after2: the same with small detunes on harmonics 2 to 4 (+3, -4, +5 cents): what neither `spectrum` (harmonics
  only) nor one `partials` bank (no second spectrum) does with one lane.
"""
import json, os, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "patches")

HARMONICS = [{"remove": "osc1"},
             {"add": "harmonics", "id": "harmonics1", "params": {"phase_mode": "reset"}},
             {"set": "harmonics1.a", "to": "0 -6 0"}, {"set": "harmonics1.b", "to": "0 -6 off 0"},
             {"route": "macro1 -> harmonics1.morph", "depth": "100%"}]
PATCHES = {
    "before1": [{"remove": "osc1"}, {"add": "spectrum", "id": "spectrum1", "params": {"phase_mode": "reset"}},
                {"set": "spectrum1.a", "to": "0 -6 0"}, {"set": "spectrum1.b", "to": "0 -6 off 0"},
                {"route": "macro1 -> spectrum1.morph", "depth": "100%"}],
    "before2": [{"remove": "osc1"},
                {"add": "partials", "id": "partials1", "params": {"phase_mode": "reset"}},
                {"set": "partials1.levels", "to": "0 -6 0"},
                {"add": "partials", "id": "partials2", "params": {"phase_mode": "reset", "level": "0%"}},
                {"set": "partials2.levels", "to": "0 -6 off 0"},
                {"route": "macro1 -> partials1.level", "depth": "-100%"},
                {"route": "macro1 -> partials2.level", "depth": "100%"}],
    "after1": HARMONICS,
    "after2": HARMONICS + [{"set": "harmonics1.detunes", "to": "0 3 -4 5"}],
}


def perf(note):
    # One straight lane: macro1 from 0 at 0.25 s to 1 at 3.25 s (lane SPC's `line-*.perf.json`).
    line = [{"control": "macro1", "time_s": 0.25, "value": 0},
            {"control": "macro1", "time_s": 3.25, "value": 1, "ramp": True}]
    return {"schema": "enth.perf/1", "notes": [{"note": note, "on_s": 0, "off_s": 3.5}], "dur_s": 4,
            "controls": line}


def perfs():
    for note in ("C3", "G4"):
        with open(os.path.join(HERE, f"line-{note}.perf.json"), "w") as f:
            f.write(json.dumps(perf(note)) + "\n")


def main():
    perfs()
    if sys.argv[1:] == ["--perfs-only"]:
        print("wrote 2 performances")
        return
    enth = sys.argv[1]
    os.makedirs(OUT, exist_ok=True)
    for name, ops in PATCHES.items():
        p = os.path.join(OUT, name + ".patch.json")
        subprocess.run([enth, "new", "--template", "init", "--out", p], check=True, capture_output=True)
        subprocess.run([enth, "apply", p, "--ops", json.dumps(ops)], check=True, capture_output=True)
    print(f"wrote {len(PATCHES)} patches to {OUT} and 2 performances")


if __name__ == "__main__":
    main()
