"""Write lane SPC's comparison kit (2026-12-14; brought into the repo by lane FIX, 2026-12-15) with the enth CLI.

Usage: python3 make_kit.py ENTH   (from anywhere; writes patches/*.patch.json and the four performances)

The choir case: harmonics 1 and 2 held at 0 and -6 dB, harmonic 3 falling from 0 dB to off as harmonic 4 rises from
off to 0 dB, from 0.25 s to 3.25 s of a note held 3.5 s (a 4 s clip), at C3 and at G4. The lanes are timed macro
moves in `enth.perf/1` (`controls`), what a DAW's macro automation plays. Three patches (no audio is read):

- before1: four sine `osc`s, one per harmonic (+0, +12, +19 st +1.955 ct, +24 st; phases reset; levels 50, 25, 50,
  0 %), ONE macro lane (`macro1`, 2 points, `line-*.perf.json`) routed to `osc3.level` (-50 %) and `osc4.level`
  (+50 %): the fewest lanes the listed modules need, a linear cross-fade;
- before2: the same oscillators, TWO macro lanes (`macro1` drawing 1 - cos, `macro2` drawing sin, 7 points each,
  `ep-*.perf.json`) on the same two levels: an equal-power cross-fade by hand;
- after: one hidden `spectrum` (`a` = `0 -6 0`, `b` = `0 -6 off 0`, phases reset), ONE macro lane (`macro1`, 2
  points, `line-*.perf.json`) on `morph` (100 %).
"""
import json, math, os, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "patches")

OSCS = [
    {"set": "osc1.wave", "to": "sine"}, {"set": "osc1.phase_mode", "to": "reset"}, {"set": "osc1.level", "to": "50%"},
    {"add": "osc", "id": "osc2", "params": {"wave": "sine", "phase_mode": "reset", "semi": 12, "level": "25%"}},
    {"add": "osc", "id": "osc3", "params": {"wave": "sine", "phase_mode": "reset", "semi": 19, "fine": 1.955,
                                             "level": "50%"}},
    {"add": "osc", "id": "osc4", "params": {"wave": "sine", "phase_mode": "reset", "semi": 24, "level": "0%"}},
]
PATCHES = {
    "before1": OSCS + [{"route": "macro1 -> osc3.level", "depth": "-50%"},
                       {"route": "macro1 -> osc4.level", "depth": "50%"}],
    "before2": OSCS + [{"route": "macro1 -> osc3.level", "depth": "-50%"},
                       {"route": "macro2 -> osc4.level", "depth": "50%"}],
    "after": [{"remove": "osc1"}, {"add": "spectrum", "id": "spectrum1", "params": {"phase_mode": "reset"}},
              {"set": "spectrum1.a", "to": "0 -6 0"}, {"set": "spectrum1.b", "to": "0 -6 off 0"},
              {"route": "macro1 -> spectrum1.morph", "depth": "100%"}],
}


def perf(note, controls):
    return {"schema": "enth.perf/1", "notes": [{"note": note, "on_s": 0, "off_s": 3.5}], "dur_s": 4,
            "controls": controls}


# One straight lane: macro1 from 0 at 0.25 s to 1 at 3.25 s.
LINE = [{"control": "macro1", "time_s": 0.25, "value": 0},
        {"control": "macro1", "time_s": 3.25, "value": 1, "ramp": True}]


def equal_power():
    """Two lanes of 7 points each over the same 3 s: macro1 draws 1 - cos, macro2 sin (a quarter turn)."""
    moves = []
    for control, f in (("macro1", lambda x: 1 - math.cos(x)), ("macro2", math.sin)):
        for i in range(7):
            x = i / 6
            m = {"control": control, "time_s": round(0.25 + 3 * x, 4), "value": round(f(math.pi / 2 * x), 6)}
            if i:
                m["ramp"] = True
            moves.append(m)
    moves.sort(key=lambda m: (m["time_s"], m["control"]))
    return moves


def main():
    enth = sys.argv[1]
    os.makedirs(OUT, exist_ok=True)
    for name, ops in PATCHES.items():
        p = os.path.join(OUT, name + ".patch.json")
        subprocess.run([enth, "new", "--template", "init", "--out", p], check=True, capture_output=True)
        subprocess.run([enth, "apply", p, "--ops", json.dumps(ops)], check=True, capture_output=True)
    for note in ("C3", "G4"):
        for name, controls in (("line", LINE), ("ep", equal_power())):
            with open(os.path.join(HERE, f"{name}-{note}.perf.json"), "w") as f:
                f.write(json.dumps(perf(note, controls)) + "\n")
    print(f"wrote {len(PATCHES)} patches to {OUT} and 4 performances")


if __name__ == "__main__":
    main()
