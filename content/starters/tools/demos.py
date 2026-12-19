"""Demo performances (enth.perf/1) for the starters: python3 demos.py [OUTDIR] (default: content/starters). Lane PST.

Each is a short phrase with pitch bends, macro moves and (sung lead, choir pad) pressure and timbre curves. Bends use
the plugin's default range of 2 semitones, so a plugin instance at its default plays the same, except the bent bass's,
read at the 12 its patch proposes (lane BND: what an instance that loaded it plays); per-note `pitch` curves (CLAP
note expressions in the plugin) carry the larger slides."""
import json, os, sys

OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def n(note, on, off, vel=100, **kw):
    d = {"note": note, "vel": vel, "on_s": on, "off_s": off}
    d.update(kw)
    return d


def ramp(control, points):
    """[(t, v), ...] -> a jump to the first value, then straight ramps."""
    out = [{"control": control, "time_s": points[0][0], "value": points[0][1]}]
    out += [{"control": control, "time_s": t, "value": v, "ramp": True} for t, v in points[1:]]
    return out


def curve(points, key="value"):
    return [{"time_s": t, key: v} for t, v in points]


DEMOS = {
    # A sung line: an airy pickup into a slurred climb, a tongue closure slurred inside the line (the Closure macro
    # alone) and one placed between two notes (the macro and a 60 ms gap: the breath comes back first, then the
    # voicing), a scoop into the long note, vibrato that comes in late on it, a vowel that opens; the last note
    # softens (Effort down) and ends on its air. Pressure swells the long notes (effort), timbre leans the vowel.
    # Lane SNG (2026-12-15) added the two closures, the gap before the long note and the softening at the end.
    "sung-lead": {
        "dur_s": 9.0,
        "notes": [n("G3", 0.0, 1.25, 90), n("C4", 1.15, 2.4, 96), n("D4", 2.3, 3.04, 100), n("E4", 3.1, 5.6, 108),
                  n("F4", 5.5, 6.2, 100), n("E4", 6.1, 8.0, 96)],
        "bend": curve([(0, 0), (3.1, -100), (3.28, 0), (7.6, 0), (8.0, -200)], "cents"), "bend_range": 2,
        "controls": ramp("macro1", [(0, 0.2), (2.4, 0.55), (4.6, 0.85), (6.2, 0.4), (8.0, 0.6)])
        + ramp("macro4", [(0, 0.15), (3.7, 0.15), (5.4, 0.75), (5.6, 0.3), (6.8, 0.3), (7.8, 0.6)])
        + ramp("macro3", [(0, 0.35), (3.1, 0.45), (4.8, 0.75), (6.5, 0.4), (8.0, 0.1)])
        + ramp("macro5", [(0, 0.0), (2.26, 0.0), (2.29, 1.0), (2.33, 1.0), (2.42, 0.0), (2.98, 0.0), (3.04, 1.0),
                          (3.10, 1.0), (3.18, 0.0)]),
        "pressure": curve([(0, 0.25), (1.2, 0.45), (3.1, 0.4), (4.6, 0.95), (5.6, 0.5), (7.5, 0.7), (8.0, 0.2)]),
        "timbre": curve([(0, -0.3), (3.0, 0.0), (4.8, 0.5), (6.5, -0.2), (8.0, 0.1)]),
    },
    # Three chords that swell and change vowel; pressure swells them, timbre leans the vowel, a small sigh of a bend.
    "choir-pad": {
        "dur_s": 15.0,
        "notes": [n(k, 0.0, 4.2, 90) for k in ("C3", "G3", "C4", "E4")]
        + [n(k, 4.0, 8.2, 90) for k in ("A2", "E3", "C4", "A4")]
        + [n(k, 8.0, 12.0, 95) for k in ("F2", "C3", "A3", "F4")],
        "bend": curve([(0, 0), (11.0, 0), (11.8, -50)], "cents"), "bend_range": 2,
        "controls": ramp("macro1", [(0, 0.1), (6.0, 0.8), (12.0, 0.3)])
        + ramp("macro2", [(0, 0.3), (8.0, 0.8), (12.0, 0.5)])
        + ramp("macro3", [(0, 0.35), (9.0, 0.7), (13.0, 0.4)]),
        "pressure": curve([(0, 0.2), (2.5, 0.8), (4.2, 0.4), (6.5, 0.9), (8.2, 0.4), (10.5, 1.0), (12.0, 0.3)]),
        "timbre": curve([(0, -0.5), (6.0, 0.4), (12.0, -0.2)]),
    },
    # The morph on the mod wheel across a phrase, then on the macro back; a whole-tone bend up and back on the long
    # note, a legato slide.
    "morph-lead": {
        "dur_s": 9.0,
        "notes": [n("A3", 0.0, 0.9, 100), n("C4", 0.8, 1.7, 100), n("E4", 1.6, 4.2, 110), n("D4", 4.1, 5.0, 100),
                  n("C4", 4.9, 7.5, 104)],
        "bend": curve([(0, 0), (2.6, 0), (2.9, 200), (3.6, 200), (3.9, 0)], "cents"), "bend_range": 2,
        "controls": ramp("modwheel", [(0, 0.0), (1.6, 0.0), (4.2, 1.0)])
        + ramp("macro1", [(0, 0.0), (5.0, 0.0), (5.01, 1.0), (7.5, 0.0)])
        + [{"control": "modwheel", "time_s": 5.0, "value": 0.0}]
        + ramp("macro2", [(0, 0.45), (2.0, 0.45), (4.0, 0.75), (7.0, 0.35)]),
    },
    # A bass line with scoops into notes (2-semitone bends), Edge pushed in the gap between phrases and eased under
    # the (imagined) singer, and a one-octave drop on the last note (a per-note pitch curve). The bends are read at
    # +-12, the range the patch proposes (lane BND), so the demo is what an instance that loaded it plays.
    "bent-bass": {
        "dur_s": 8.0,
        "notes": [n("E1", 0.0, 0.45, 110), n("E1", 0.5, 0.95, 90), n("G1", 1.0, 1.7, 105), n("A1", 2.0, 2.45, 100),
                  n("E1", 2.5, 3.4, 112), n("D2", 4.0, 4.45, 100), n("B1", 4.5, 4.95, 96), n("A1", 5.0, 5.45, 100),
                  n("E1", 6.0, 7.6, 115, pitch=curve([(6.0, 0), (7.0, 0), (7.6, -1200)], "cents"))],
        "bend": curve([(0, -200), (0.1, 0), (0.99, 0), (1.0, -200), (1.12, 0), (2.49, 0), (2.5, -200), (2.62, 0),
                       (3.99, 0), (4.0, -200), (4.1, 0)], "cents"), "bend_range": 12,
        "controls": ramp("macro1", [(0, 0.2), (3.4, 0.2), (3.7, 0.8), (4.0, 0.25)])
        + ramp("macro3", [(0, 0.3), (5.5, 0.3), (6.0, 0.0)]),
    },
    # Struck bells and glass at several velocities; Hardness rises, Size drops the bell a fifth, a bent last note.
    "bell-glass": {
        "dur_s": 10.0,
        "notes": [n("C5", 0.0, 0.3, 80), n("E5", 0.6, 0.9, 95), n("G5", 1.2, 1.5, 110), n("C6", 1.8, 2.1, 127),
                  n("B4", 3.0, 3.3, 90), n("G4", 4.0, 4.3, 100), n("C5", 5.5, 5.8, 120)],
        "bend": curve([(0, 0), (6.5, 0), (8.0, -100)], "cents"), "bend_range": 2,
        "controls": ramp("macro1", [(0, 0.2), (2.0, 0.9)])
        + [{"control": "macro4", "time_s": 3.9, "value": 0.58}, {"control": "macro4", "time_s": 5.4, "value": 0.0}]
        + ramp("macro2", [(0, 0.1), (5.4, 0.1), (5.5, 0.05)]),
    },
    # A mallet pattern: Position moves from the end toward the middle, Damping chokes the last bars.
    "mallet": {
        "dur_s": 7.0,
        "notes": [n(k, 0.25 * i, 0.25 * i + 0.2, v) for i, (k, v) in enumerate(
            [("C4", 100), ("E4", 80), ("G4", 90), ("C5", 110), ("G4", 80), ("E4", 90), ("D4", 100), ("G3", 115),
             ("A3", 100), ("C4", 85), ("E4", 95), ("A4", 115), ("G4", 90), ("E4", 85), ("D4", 95), ("C4", 120)])],
        "bend": curve([(0, 0), (4.0, 0), (4.6, -30), (5.2, 0)], "cents"), "bend_range": 2,
        "controls": ramp("macro1", [(0, 0.0), (4.0, 0.9)]) + ramp("macro2", [(0, 0.1), (3.0, 0.1), (4.0, 0.8)]),
    },
    # An arpeggio, a whole-tone bend on the top note with a vibrato on the bend, Position and Damping moves.
    "plucked-string": {
        "dur_s": 9.0,
        "notes": [n(k, 0.3 * i, 2.6, v) for i, (k, v) in enumerate([("C3", 85), ("G3", 75), ("C4", 80), ("E4", 90)])]
        + [n("A3", 2.8, 3.6, 85), n("D4", 3.6, 6.0, 100), n("G2", 6.2, 8.5, 95)],
        "bend": curve([(0, 0), (4.0, 0), (4.25, 200), (4.6, 200), (4.7, 170), (4.8, 200), (4.9, 170), (5.0, 200),
                       (5.1, 170), (5.2, 200), (5.6, 200), (5.9, 0)], "cents"), "bend_range": 2,
        "controls": ramp("macro1", [(0, 0.1), (2.6, 0.6)]) + ramp("macro2", [(0, 0.2), (6.0, 0.2), (6.2, 0.7)])
        + ramp("macro4", [(0, 0.3), (6.0, 0.3), (6.2, 0.7)]),
    },
}


def main():
    for name, d in DEMOS.items():
        perf = {"schema": "enth.perf/1"}
        perf.update(d)
        perf["controls"] = sorted(perf.get("controls", []), key=lambda c: c["time_s"])
        with open(os.path.join(OUT, f"{name}.perf.json"), "w") as f:
            json.dump(perf, f, indent=1)
            f.write("\n")


if __name__ == "__main__":
    main()
