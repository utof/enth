"""Write the string comparison kit's patches and performance (lane STR, 2026-12-15): python3 make_kit.py (no
dependencies).

Three plucked or struck sounds, each as two patches with the same exciter (white noise whose level a second envelope
takes from full to nothing in a few milliseconds) on the same performance (`phrase.perf.json`):

- `<set>-comb`: BEFORE, the best the visible kinds do: the burst into a key-tracked `comb` (lane FLT's Karplus-Strong
  recipe, golden case `comb-pluck`), its feedback and damping chosen per sound.
- `<set>-string`: AFTER, the same burst into lane STR's hidden `string`.

The amplitude envelope is a gate with a 3 s release, so the rings are the loops' own.
"""
import json, math, os

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "patches")

# (set, description, burst ms, comb params, string params)
SETS = [
    ("guitar", "a guitar-like pluck: an 8 ms noise burst, picked an eighth of the way along, ringing about 3 s",
     8, {"feedback": 98.5, "damping": "5kHz"},
     {"decay": 3000, "damping": 35, "position": 13, "excite": "6kHz", "gain": -6}),
    ("piano", "a piano-like struck string: a 3 ms burst through a soft (felt) colour, struck an eighth of the way "
     "along, stiff, ringing about 6 s",
     3, {"feedback": 99, "damping": "2500Hz"},
     {"decay": 6000, "damping": 55, "stiffness": 55, "position": 12, "excite": "2kHz", "gain": 0}),
    ("harp", "a harp-like pluck near the bridge: a 4 ms burst plucked 3 % of the way along (thin and bright), "
     "ringing about 4 s",
     4, {"feedback": 99, "damping": "9kHz"},
     {"decay": 4000, "damping": 15, "position": 3, "excite": "9kHz", "gain": -6}),
]

ENV = {"id": "env1", "kind": "adsr", "params": {"attack": 0, "decay": 0, "sustain": 100, "release": 3000}}
NOISE = {"id": "noise1", "kind": "noise", "params": {"color": "white", "level": 0}}

# The performance: C2, C3, C4 and C5 alone (1 s each, 0.2 s apart), then a short bent phrase: G3 bent up a whole tone
# and back, then D4 with a 5 Hz vibrato of +-30 cents, then A3 sliding down a whole tone (bend range 2 semitones).
NOTES = [("C2", 0.0, 1.0), ("C3", 1.2, 2.2), ("C4", 2.4, 3.4), ("C5", 3.6, 4.6),
         ("G3", 5.0, 6.4), ("D4", 6.6, 7.8), ("A3", 8.0, 9.0)]


def bend():
    """The bend curve, cents: G3 up a whole tone and back, a 5 Hz vibrato of +-30 cents on D4 (a point every 10 ms),
    A3 down a whole tone."""
    pts = [(0.0, 0), (5.25, 0), (5.55, 200), (5.9, 200), (6.2, 0), (6.9, 0)]
    pts += [(round(6.9 + i / 100, 2), round(30 * math.sin(2 * math.pi * 5 * i / 100), 1) + 0.0) for i in range(1, 81)]
    pts += [(8.3, 0), (8.8, -200), (9.0, -200)]
    return [{"time_s": a, "cents": c} for a, c in pts]


def perf():
    return {"schema": "enth.perf/1",
            "notes": [{"note": n, "vel": 100, "on_s": on, "off_s": off} for n, on, off in NOTES],
            "dur_s": 12, "bend": bend(), "bend_range": 2}


def patch(name, desc, voice_fx, burst_ms):
    burst = {"id": "env2", "kind": "adsr", "params": {"attack": 0, "decay": burst_ms, "sustain": 0, "release": 0}}
    return {"schema": 1, "meta": {"name": name, "description": desc}, "voice": {"amp_env": "env1"},
            "generators": [NOISE], "voice_fx": voice_fx, "modulators": [ENV, burst],
            "routes": [{"src": "env2", "dst": "noise1.level", "depth": 100}]}


def main():
    os.makedirs(OUT, exist_ok=True)
    for name, what, burst_ms, comb, string in SETS:
        out = {
            "comb": patch(f"{name}: comb (before)",
                          f"BEFORE: a {burst_ms} ms white-noise burst into a key-tracked comb ({comb['feedback']} % "
                          f"feedback, damping {comb['damping']}), the visible kinds' nearest to {what}. Lane STR kit.",
                          [{"id": "comb1", "kind": "comb", "params": comb}], burst_ms),
            "string": patch(f"{name}: string (after)",
                            f"AFTER: the same burst into the hidden string: {what}. Lane STR kit.",
                            [{"id": "string1", "kind": "string", "params": {"strike": burst_ms + 2, **string}}],
                            burst_ms),
        }
        for which, p in out.items():
            with open(os.path.join(OUT, f"{name}-{which}.patch.json"), "w") as f:
                json.dump(p, f, indent=2)
                f.write("\n")
    with open(os.path.join(HERE, "phrase.perf.json"), "w") as f:
        json.dump(perf(), f)
        f.write("\n")
    print(f"wrote {2 * len(SETS)} patches to {OUT} and phrase.perf.json")


if __name__ == "__main__":
    main()
