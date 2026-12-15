"""Write the sung-lead phrase kit (lane SNG, 2026-12-15): the variants' patches, the phrase and the backing.

Usage, from this folder:
  python3 make_kit.py                write patches/ and the performances (no enth needed)
  python3 make_kit.py --mix ENTH     also render clips/: each variant's dry stem and its in-context mix (32-bit WAVs)

The variants come from `sung_lead(features)` in ../starters/tools/make_starters.py: `before` is the sung-lead starter
as it was before this lane (lane PST's patch with lane VIA's vibrato via), each of the five additions alone on top of
it, and `after`, all five (the starter as it is now). They play one performance, so the fundamentals are the same,
and each has a master level that puts its dry stem within 0.5 LU of `before`'s (MATCH_DB, measured by measure.py).

- patches/dry/<variant>.patch.json: the lead without its reverb and delay sends (width and safety kept): the stem.
- patches/full/<variant>.patch.json: the lead with its whole ending, as the starter plays; the in-context mixes use it.
"""
import copy, json, os, subprocess, sys, warnings

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "starters", "tools"))
import make_starters as ms  # noqa: E402

VARIANTS = {"before": (), **{f: (f,) for f in ms.SNG_FEATURES}, "after": ms.SNG_FEATURES}
WHAT = {
    "before": "the sung-lead starter before lane SNG (lane PST's patch, lane VIA's vibrato via)",
    "closure": "+ the Closure macro (macro 5): voicing down, breath up, formants to an alveolar stop's loci",
    "pickup": "+ the airy pickup: breath first, the voicing after a lead set by Breath and velocity",
    "fade": "+ the irregular fade: slow random drift of level, Rd, breath and formants; Effort softens; air in the release",
    "vibrato": "+ the late vibrato: an envelope delays and grows it; its depth and rate drift a little",
    "formants": "+ pitch-dependent formants: F1 follows the fundamental from below, a small general rise with pitch",
    "after": "all five: the sung-lead starter as it is now",
}
# dB added to the old starter's master level (-9.3 dB) so each variant's dry stem reads within 0.5 LU of `before`'s
# on phrase.perf.json (measure.py prints the check).
MATCH_DB = {"before": 0.0, "closure": 0.06, "pickup": 0.02, "fade": 1.29, "vibrato": 0.0, "formants": 1.04,
            "after": 2.38}
BEFORE_MASTER = -9.3


def ramp(control, pts):
    out = [{"control": control, "time_s": pts[0][0], "value": pts[0][1]}]
    return out + [{"control": control, "time_s": t, "value": v, "ramp": True} for t, v in pts[1:]]


def ordered(controls):
    return sorted(controls, key=lambda c: (c["time_s"], c["control"]))


# The phrase: an airy pickup into an open [a] on C4; a closure as a gesture an agent places between two notes (the
# Closure macro up in 60 ms, a 60 ms gap between the notes, the macro down over 80 ms while the vowel moves to [u]);
# then a long G4 [u] that Effort softens from 3.6 s while Breath rises, and its release.
PHRASE = {
    "schema": "enth.perf/1", "dur_s": 7.2, "seed": 15,
    "notes": [{"note": "C4", "vel": 96, "on_s": 0.30, "off_s": 1.50},
              {"note": "G4", "vel": 100, "on_s": 1.56, "off_s": 6.00}],
    "controls": ordered(
        ramp("macro1", [(0.0, 0.85), (1.44, 0.85), (1.60, 0.12)])
        + ramp("macro5", [(0.0, 0.0), (1.44, 0.0), (1.50, 1.0), (1.56, 1.0), (1.64, 0.0)])
        + ramp("macro3", [(0.0, 0.45), (3.6, 0.45), (6.0, 0.05)])
        + ramp("macro2", [(0.0, 0.2), (3.6, 0.2), (6.0, 0.45)])
        + ramp("macro4", [(0.0, 0.5)])),
}
# The same phrase slurred (the notes overlap, nothing retriggers): the Closure macro alone, as a hand plays it.
LEGATO = copy.deepcopy(PHRASE)
LEGATO["notes"][0]["off_s"] = 1.62
# The backing: choir-pad and bent-bass starters, C major under the first vowel, E minor under the long note.
PAD = {"schema": "enth.perf/1", "dur_s": 7.2, "seed": 15,
       "notes": [{"note": "C3", "vel": 80, "on_s": 0.0, "off_s": 1.52}, {"note": "B2", "vel": 80, "on_s": 1.50, "off_s": 6.2}]
       + [{"note": k, "vel": 80, "on_s": 0.0, "off_s": 6.2} for k in ("G3", "E4")],
       "controls": [{"control": "macro1", "time_s": 0.0, "value": 0.6}]}
BASS = {"schema": "enth.perf/1", "dur_s": 7.2, "seed": 15,
        "notes": [{"note": "C2", "vel": 90, "on_s": 0.0, "off_s": 1.5}, {"note": "E2", "vel": 90, "on_s": 1.56, "off_s": 6.0}]}
# In-context mix: the backing's gains (dB) against the renders of the two starters as they are.
PAD_DB, BASS_DB = -4.0, -6.0


def variant(name, dry):
    p = ms.sung_lead(VARIANTS[name])
    p["meta"]["name"] = f"Sung Lead ({name}{', dry' if dry else ''})"
    p["meta"]["description"] = WHAT[name]
    p["master"]["level"] = round(BEFORE_MASTER + MATCH_DB[name], 2)
    if dry:
        p["fx"] = [f for f in p["fx"] if f["kind"] not in ("reverb_send", "delay_send")]
    return p


def dump(obj, path):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        json.dump(obj, f, indent=1)
        f.write("\n")


def write():
    for name in VARIANTS:
        dump(variant(name, True), os.path.join(HERE, "patches", "dry", f"{name}.patch.json"))
        dump(variant(name, False), os.path.join(HERE, "patches", "full", f"{name}.patch.json"))
    for perf, fname in ((PHRASE, "phrase"), (LEGATO, "phrase-legato"), (PAD, "backing-pad"), (BASS, "backing-bass")):
        dump(perf, os.path.join(HERE, f"{fname}.perf.json"))


def render(enth, patch, perf, out):
    p = subprocess.run([enth, "render", patch, "--perf", perf, "--out", out], capture_output=True, text=True)
    if p.returncode != 0:
        raise SystemExit(f"enth render {patch}: {p.stdout}{p.stderr}")


def mix(enth):
    import numpy as np
    from scipy.io import wavfile
    warnings.simplefilter("ignore")  # enth's WAVs carry a metadata chunk scipy does not read
    clips = os.path.join(HERE, "clips")
    os.makedirs(clips, exist_ok=True)
    starters = os.path.join(HERE, "..", "starters")
    render(enth, os.path.join(starters, "choir-pad.patch.json"), os.path.join(HERE, "backing-pad.perf.json"),
           os.path.join(clips, "backing-pad.wav"))
    render(enth, os.path.join(starters, "bent-bass.patch.json"), os.path.join(HERE, "backing-bass.perf.json"),
           os.path.join(clips, "backing-bass.wav"))
    read = lambda f: wavfile.read(os.path.join(clips, f))[1].astype(np.float64)
    backing = read("backing-pad.wav") * 10 ** (PAD_DB / 20) + read("backing-bass.wav") * 10 ** (BASS_DB / 20)
    for name in VARIANTS:
        render(enth, os.path.join(HERE, "patches", "dry", f"{name}.patch.json"), os.path.join(HERE, "phrase.perf.json"),
               os.path.join(clips, f"dry-{name}.wav"))
        render(enth, os.path.join(HERE, "patches", "full", f"{name}.patch.json"),
               os.path.join(HERE, "phrase.perf.json"), os.path.join(clips, f"lead-{name}.wav"))
        lead = read(f"lead-{name}.wav")
        n = min(len(lead), len(backing))
        wavfile.write(os.path.join(clips, f"mix-{name}.wav"), 48000, (lead[:n] + backing[:n]).astype(np.float32))
    print(f"wrote {clips}/dry-*.wav, mix-*.wav")


if __name__ == "__main__":
    write()
    if len(sys.argv) > 2 and sys.argv[1] == "--mix":
        mix(sys.argv[2])
