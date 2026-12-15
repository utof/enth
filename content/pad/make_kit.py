"""Write the pad comparison kit's patches (lane PAD, 2026-12-15) with the enth CLI.

Usage: python3 make_kit.py ENTH   (from this folder; writes patches/*.patch.json)

Two pads on a chord, each in four versions that share the profile, the envelope and the level:
- before1: one `spectrum` (no unison): the profile as one static tone per note;
- before2-x4: four copies of that `spectrum`, detuned (choir +-5 and +-15 cents, strings +-4 and +-12) at half level
  each (4 copies per note);
- before2-wt7: a `wt` with 7 unison copies spread across the stereo field (the classic supersaw ensemble; its
  table is the nearest one `wt` has: a saw for the strings, the formant sweep at an 'ah' for the choir);
- after: one `pad` (one voice per note, the profile spread into bands).
The choir's profiles morph from an 'ah' (A) to an 'oo' (B) between 1 and 4 s (an MSEG on `morph`), in every
version that has a morph (`spectrum` and `pad`).
"""
import json, os, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "patches")

# 'ah' and 'oo' on harmonics 1..24 (dB, -60 = off): an F1 bump near harmonic 5 and an F2 near 9 at C3 for 'ah';
# 'oo' a steep fall from the fundamental.
CHOIR_A = "0 -4 -6 -5 0 -6 -10 -8 -3 -12 -18 -20 -22 -24 -26 -28 -30 -32 -30 -34 -40 -46 -52"
CHOIR_B = "0 -2 -8 -16 -20 -24 -28 -32 -36 -40 -44 -48 -52 -56"
# A saw's levels tilted -2 dB per octave (rounded to 0.1 dB).
STRINGS = " ".join(
    f"{round(-20 * __import__('math').log10(k) - 2 * __import__('math').log2(k), 1):g}" for k in range(1, 25)
)
ENV = [{"set": "env1.attack", "to": "250ms"}, {"set": "env1.sustain", "to": "100%"},
       {"set": "env1.release", "to": "700ms"}]
MORPH_MSEG = {"add": "mseg", "id": "mseg1", "params": {
    "mode": "one_shot", "sync": False, "length": "4000ms", "points": 3,
    "time1": 0, "level1": 0, "time2": 25, "level2": 0, "time3": 100, "level3": 100}}


def spectrum_ops(n, a, b, fines, level, morph):
    ops = []
    for i in range(n):
        sid = f"spectrum{i + 1}"
        ops += [{"add": "spectrum", "id": sid, "params": {"fine": f"{fines[i]}ct", "level": f"{level}%"}},
                {"set": f"{sid}.a", "to": a}, {"set": f"{sid}.b", "to": b}]
    if morph:
        ops.append(MORPH_MSEG)
        ops += [{"route": f"mseg1 -> spectrum{i + 1}.morph", "depth": "100%"} for i in range(n)]
    return ops


def pad_ops(a, b, params, morph):
    ops = [{"add": "pad", "id": "pad1", "params": params},
           {"set": "pad1.a", "to": a}, {"set": "pad1.b", "to": b}]
    if morph:
        ops += [MORPH_MSEG, {"route": "mseg1 -> pad1.morph", "depth": "100%"}]
    return ops


WHAT = {
    "before1": ("before 1", "one spectrum per note, no unison: the profile as one still tone"),
    "before2-x4": ("before 2, 4 copies", "four detuned spectrum copies per note at half level each (mono)"),
    "before2-wt7": ("before 2, wt x7", "a wt with 7 unison copies per note spread across the stereo field"),
    "after": ("after", "one pad per note: every harmonic spread into a band with random phases"),
}
SOUND = {"choir": "Choir pad, 'ah' morphing to 'oo' from 1 to 4 s", "strings": "String pad"}

KIT = {
    "choir-before1": spectrum_ops(1, CHOIR_A, CHOIR_B, [0], 100, True),
    "choir-before2-x4": spectrum_ops(4, CHOIR_A, CHOIR_B, [-15, -5, 5, 15], 50, True),
    "choir-before2-wt7": [{"add": "wt", "id": "wt1", "params": {
        "table": "formant", "position": "46%", "unison": 7, "detune": "30ct", "spread": "80%"}}],
    "choir-after": pad_ops(CHOIR_A, CHOIR_B, {"width": "40ct", "spread": "80%"}, True),
    "strings-before1": spectrum_ops(1, STRINGS, STRINGS, [0], 100, False),
    "strings-before2-x4": spectrum_ops(4, STRINGS, STRINGS, [-12, -4, 4, 12], 50, False),
    "strings-before2-wt7": [{"add": "wt", "id": "wt1", "params": {
        "table": "basic", "position": "66.67%", "unison": 7, "detune": "20ct", "spread": "100%"}}],
    "strings-after": pad_ops(STRINGS, STRINGS, {"width": "14ct", "spread": "100%"}, False),
}


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    enth = sys.argv[1]
    os.makedirs(OUT, exist_ok=True)
    for name, ops in KIT.items():
        path = os.path.join(OUT, f"{name}.patch.json")
        if os.path.exists(path):
            os.remove(path)
        subprocess.run([enth, "new", "--template", "init", "--out", path], check=True, capture_output=True)
        all_ops = [{"remove": "osc1"}] + ENV + ops
        r = subprocess.run([enth, "apply", path, "--ops", json.dumps(all_ops)], capture_output=True, text=True)
        if r.returncode != 0:
            sys.exit(f"{name}: {r.stdout}{r.stderr}")
        sound, version = name.split("-", 1)
        label, what = WHAT[version]
        patch = json.load(open(path))
        patch["meta"] = {"name": f"{sound} pad, {label}",
                         "description": f"{SOUND[sound]} (lane PAD's kit): {what}.",
                         "tags": ["pad", "kit"]}
        with open(path, "w") as f:
            json.dump(patch, f, indent=2)
            f.write("\n")
        print(path)


if __name__ == "__main__":
    main()
