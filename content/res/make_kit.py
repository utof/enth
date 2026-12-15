"""Write the modal comparison kit's patches (lane RES, 2026-12-15): python3 make_kit.py (no dependencies).

Four struck instruments, each as three patches on the same performance (one note, the same noise strike):

- `<set>-comb`: BEFORE, the best the visible kinds do: an 8 ms burst of white noise into a key-tracked `comb`
  (lane FLT's Karplus-Strong recipe, golden case `comb-pluck`), its feedback and damping chosen per instrument.
- `<set>-partials`: BEFORE, lane SNP's hidden `partials` bank playing the same lists as sines (no strike).
- `<set>-modal`: AFTER, the same noise burst into lane RES's hidden `modal` resonator holding the published ratios.

The ratios are published ones (sources in README.md); the levels and decays are chosen here, the same in `partials`
and `modal`. The amplitude envelope is flat with a 3 s release, so the rings are the modes' own.
"""
import json, os

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "patches")

# (set, note, description, ratios, levels dB, decays ms, comb params)
SETS = [
    ("marimba", "C4", "a marimba-like bar: its first three modes tuned 1 : 4 : 10",
     [1, 4, 10], [0, -12, -20], [1200, 400, 150],
     {"feedback": 98, "damping": "3kHz"}),
    ("bar", "C5", "a free-free uniform bar (untuned, as a glockenspiel bar): 1, 2.756, 5.404, 8.933, 13.344",
     [1, 2.756, 5.404, 8.933, 13.344], [0, -6, -10, -14, -18], [3000, 1500, 800, 400, 250],
     {"feedback": 99, "damping": "8kHz"}),
    ("bell", "C5", "a small tuned bell: hum, prime, tierce, quint and nominal at 0.5, 1, 1.2, 1.5 and 2 times the prime",
     [0.5, 1, 1.2, 1.5, 2], [-6, -3, 0, -10, -2], [4000, 2500, 2000, 1200, 1000],
     {"feedback": 99, "damping": "8kHz"}),
    ("membrane", "C3", "an ideal struck circular membrane: modes (0,1) (1,1) (2,1) (0,2) (1,2) (2,2) (0,3) at 1, 1.593, "
     "2.136, 2.295, 2.918, 3.5, 3.598",
     [1, 1.593, 2.136, 2.295, 2.918, 3.5, 3.598], [0, -3, -6, -9, -12, -15, -18],
     [1200, 1000, 900, 800, 700, 600, 500],
     {"feedback": 90, "damping": "2kHz"}),
]

ENV = {"id": "env1", "kind": "adsr", "params": {"attack": 0, "decay": 0, "sustain": 100, "release": 3000}}
# The strike: white noise whose level a second envelope takes from full to nothing in 8 ms.
BURST = {"id": "env2", "kind": "adsr", "params": {"attack": 0, "decay": 8, "sustain": 0, "release": 0}}
NOISE = {"id": "noise1", "kind": "noise", "params": {"color": "white", "level": 0}}
BURST_ROUTE = {"src": "env2", "dst": "noise1.level", "depth": 100}


def lists(ratios, levels, decays):
    p = {}
    for k in range(1, 17):
        p[f"r{k}"] = ratios[k - 1] if k <= len(ratios) else k
        p[f"l{k}"] = levels[k - 1] if k <= len(levels) else -60
        p[f"d{k}"] = decays[k - 1] if k <= len(decays) else 60000
    return p


def patch(name, desc, generators, voice_fx, burst):
    mods = [ENV] + ([BURST] if burst else [])
    p = {"schema": 1, "meta": {"name": name, "description": desc}, "voice": {"amp_env": "env1"},
         "generators": generators, "voice_fx": voice_fx, "modulators": mods}
    if burst:
        p["routes"] = [BURST_ROUTE]
    return p


def main():
    os.makedirs(OUT, exist_ok=True)
    for name, note, what, ratios, levels, decays, comb in SETS:
        bank = lists(ratios, levels, decays)
        out = {
            "comb": patch(f"{name}: comb (before)",
                          f"BEFORE: an 8 ms white-noise burst into a key-tracked comb ({comb['feedback']} % feedback, "
                          f"damping {comb['damping']}), the visible kinds' nearest to {what}. Lane RES kit.",
                          [NOISE], [{"id": "comb1", "kind": "comb", "params": comb}], True),
            "partials": patch(f"{name}: partials (before)",
                              f"BEFORE: the hidden partials bank playing {what} as sines, every partial in sine phase "
                              "(no strike). Lane RES kit.",
                              [{"id": "partials1", "kind": "partials", "params": {"phase_mode": "reset", **bank}}],
                              [], False),
            "modal": patch(f"{name}: modal (after)",
                           f"AFTER: an 8 ms white-noise burst into the hidden modal resonator holding {what} "
                           "(Rings' shapers at rest). Lane RES kit.",
                           [NOISE], [{"id": "modal1", "kind": "modal",
                                      "params": {"strike": 10, "gain": -20, **bank}}], True),
        }
        for which, p in out.items():
            with open(os.path.join(OUT, f"{name}-{which}.patch.json"), "w") as f:
                json.dump(p, f, indent=2)
                f.write("\n")
    print(f"wrote {3 * len(SETS)} patches to {OUT}")


if __name__ == "__main__":
    main()
