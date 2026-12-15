"""Write lane SNP's two comparison kits (2026-12-14; brought into the repo by lane FIX, 2026-12-15). Needs numpy and
scipy (to synthesise the ORIGINALs) and the enth CLI (to read them and build the patches).

Usage: python3 make_kit.py ENTH   (from anywhere)

Writes `sounds/*.wav` (synthesised here; the repository ignores WAV files, so they are not committed), then reads
them with `enth spectrum` and writes `patches/*.patch.json` and the performances, byte for byte the committed files
with the same `enth` (it prints each sound's SHA-256, listed in README.md, so another numpy can be checked).

Part 1, the song's lead's timbre gesture from two measured snapshots (`enth spectrum`, the hidden `spectrum`):
- ORIGINAL `sounds/lead-C3.wav`, `sounds/lead-G4.wav`: a harmonic tone (H1 0 dB, H2 -6, then -4 dB per harmonic to H8)
  through a formant bump (+20 dB, a Gaussian a quarter octave wide in log frequency) whose centre glides from
  harmonic 3 to harmonic 4 between 0.5 and 3.5 s, so the third harmonic fades while the fourth emerges, plus a breath
  (white noise band-passed 1.5-5 kHz) swelling from 0.8 s to a peak at 2.0 s and gone by 3.0 s over a faint constant
  air. Held 0-4.0 s (30 ms attack, 150 ms release), 4.5 s, 48 kHz mono float.
- BEFORE `lead-before`: lane SPC's hand-set `spectrum` (`0 -6 0` to `0 -6 off 0`), one macro lane on `morph`.
- AFTER `lead-after`: two `enth spectrum` snapshots of the C3 ORIGINAL (0.15 s into `spectrum1.a`, 3.6 s into `.b`),
  the same one lane. Played with `lead-line-*` (2 points) and, as AFTER2, with `lead-curve-*` (4 points: the morph
  at 1.5 and 2.5 s fitted to the ORIGINAL's H1-H8 under the morph's law).
- AFTER3 `lead-breath`: AFTER plus a white `noise` whose level a second macro lane moves (`lead-breath-*`: 0 at
  0.8 s, 1 at 2.0 s, 0 at 3.0 s, routed at 3 %).

Part 2, inharmonic tones (`enth spectrum --partials`, the hidden `partials`):
- ORIGINAL `sounds/glass.wav`: a struck wine glass at C5 (523.25 Hz), the Csound manual's modal ratios for a wine glass
  (Appendix E, "Modal Frequency Ratios", contributed by Scott Lindroth, compiled by John Bower): 1, 2.32, 4.25, 6.63,
  9.38; `sounds/bell.wav`: a small handbell at E6 (1318.51 Hz), the manual's first 16 modes of its 22 (doublets
  included: 1 and 1.0019 beat at 2.5 Hz). Levels and decays are this kit's choice (the manual gives ratios only).
  Both are the modes as exponentially decaying sines from t = 0 (seeded random phases) and a 4 ms strike (white noise
  through a one-pole high-pass, 25 dB under the sum's peak), normalised to -6 dBFS, 5 s, 48 kHz mono float.
- BEFORE `glass-before`, `bell-before`: the best `spectrum` approximation: a sub-fundamental (the glass on f0/3 with
  harmonics 3, 7, 13, 20; the bell on f0/4 with harmonics 4, 7, 10, 12, 15, 18, 20, 24 and a twin 3 ct sharp for the
  doublets' beating), A at the onset, B as the modes stand 2 s later, a one-shot MSEG moving `morph` over 2 s, the amp
  envelope falling as the fundamental does.
- AFTER `glass-after`, `bell-after`: `enth spectrum ORIGINAL@0 --partials` read into one `partials` bank (the glass
  with 250 ms windows, the bell with 2 s windows, decays from a second window 0.5 s later).
- AFTER2 `bell-after2`: the bell read with 1 s windows, which merge its 2.5 Hz doublet into one partial.
"""
import hashlib, json, os, subprocess, sys

import numpy as np
from scipy.io import wavfile
from scipy.signal import butter, sosfilt

HERE = os.path.dirname(os.path.abspath(__file__))
SOUNDS = os.path.join(HERE, "sounds")
PATCHES = os.path.join(HERE, "patches")
SR = 48000

# ---- Part 1: the lead gesture -----------------------------------------------------------------------------------
LEAD = {"C3": (130.8128, 1), "G4": (391.9954, 2)}  # note: (f0, noise seed)
LEAD_DUR = 4.5
BASE = [0.0, -6.0, -18.0, -20.0, -24.0, -28.0, -32.0, -36.0]
GAIN, SIGMA = 20.0, 0.25
T0, T1 = 0.5, 3.5


def levels_db(t, f0):
    u = np.clip((t - T0) / (T1 - T0), 0.0, 1.0)
    fc = f0 * 3.0 * (4.0 / 3.0) ** u
    return np.array([b + GAIN * np.exp(-0.5 * (np.log2(k * f0 / fc) / SIGMA) ** 2)
                     for k, b in enumerate(BASE, start=1)])


def lead(f0, seed):
    n = int(LEAD_DUR * SR)
    t = np.arange(n) / SR
    env = np.clip(t / 0.03, 0, 1) * np.where(t > 4.0, np.exp(-(t - 4.0) / 0.05), 1.0)
    amp = 10 ** (levels_db(t, f0) / 20.0)
    x = np.zeros(n)
    for k in range(len(BASE)):
        x += amp[k] * np.sin(2 * np.pi * (k + 1) * f0 * t + 0.4 * k)
    x *= 0.12 * env
    rng = np.random.default_rng(seed)
    noise = sosfilt(butter(2, [1500, 5000], btype="bandpass", fs=SR, output="sos"), rng.standard_normal(n))
    noise /= np.sqrt(np.mean(noise ** 2))
    swell = np.where(t < 2.0, np.clip((t - 0.8) / 1.2, 0, 1), np.clip((3.0 - t) / 1.0, 0, 1)) ** 2
    # The breath at its peak is -30 dB against H1's RMS (0.12 / sqrt 2), over a faint constant air (0.03).
    x += noise * (0.03 + swell) * env * (0.12 / np.sqrt(2)) * 10 ** (-30 / 20)
    return x.astype(np.float32)


COMMON = [{"remove": "osc1"}, {"add": "spectrum", "id": "spectrum1", "params": {"phase_mode": "reset"}},
          {"set": "env1.attack", "to": "30ms"}, {"set": "env1.decay", "to": "10ms"},
          {"set": "env1.sustain", "to": "100%"}, {"set": "env1.release", "to": "150ms"},
          {"route": "macro1 -> spectrum1.morph", "depth": "100%"}]
BREATH = [{"add": "noise", "id": "noise1", "params": {"color": "white", "level": "0%"}},
          {"route": "macro2 -> noise1.level", "depth": "3%"}]


def lead_perf(note, controls):
    return {"schema": "enth.perf/1", "notes": [{"note": note, "on_s": 0, "off_s": 4.0}], "dur_s": 4.5,
            "controls": controls}


def move(control, t, value, ramp=True):
    m = {"control": control, "time_s": t, "value": value}
    if ramp:
        m["ramp"] = True
    return m


def morph_law(a, b, m):
    """The levels H1-H8 against H1 (dB) of `spectrum`'s morph at m: each spectrum at unit power, then
    sqrt((1 - m) a^2 + m b^2) per harmonic."""
    amp = [((1 - m) * x * x + m * y * y) ** 0.5 for x, y in zip(a, b)]
    return [20 * np.log10(v / amp[0]) if v > 0 else None for v in amp[:8]]


def unit(levels):
    v = [None if e == "off" else float(e) for e in levels.split()] + [None] * 24
    amp = [0.0 if x is None else 10 ** (x / 20) for x in v[:24]]
    norm = sum(x * x for x in amp) ** 0.5
    return [x / norm for x in amp]


# ---- Part 2: the glass and the bell -----------------------------------------------------------------------------
GLASS = dict(f0=523.25, seconds=5.0, modes=[
    (1.0, 0.0, 6.0), (2.32, -4.0, 3.5), (4.25, -9.0, 2.0), (6.63, -14.0, 1.2), (9.38, -20.0, 0.8)])
BELL_RATIOS = [1, 1.0019054878049, 1.7936737804878, 1.8009908536585, 2.5201981707317, 2.5224085365854,
               2.9907012195122, 2.9940548780488, 3.7855182926829, 3.8061737804878, 4.5689024390244,
               4.5754573170732, 5.0296493902439, 5.0455030487805, 6.0759908536585, 5.9094512195122]
# Levels: a doublet's second mode 3 dB under its first; the pairs fall 3 dB per pair. Decays: 4.5 s at the
# fundamental, shorter as 1/ratio (a common first guess for small bells), 0.4 s at the least.
BELL = dict(f0=1318.51, seconds=5.0, modes=[
    (r, -3.0 * (i // 2) - (3.0 if i % 2 else 0.0), max(0.4, 4.5 / r)) for i, r in enumerate(BELL_RATIOS)])
# The readings: (sound, its pitch, the extra `enth spectrum` arguments)
READS = {"glass": (523.25, []), "bell": (1318.51, ["--window", "2s"]), "bell-1s": (1318.51, ["--window", "1s"])}


def struck(spec, seed):
    rng = np.random.default_rng(seed)
    n = int(spec["seconds"] * SR)
    t = np.arange(n) / SR
    x = np.zeros(n)
    for r, db, t60 in spec["modes"]:
        x += 10 ** (db / 20) * np.exp(-np.log(1000) * t / t60) * np.sin(
            2 * np.pi * spec["f0"] * r * t + rng.uniform(0, 2 * np.pi))
    strike = np.zeros(n)
    m = int(0.004 * SR)
    w = rng.standard_normal(m) * np.hanning(m)
    hp = np.zeros(m)
    for i in range(1, m):
        hp[i] = 0.9 * (hp[i - 1] + w[i] - w[i - 1])
    strike[:m] = hp / np.max(np.abs(hp)) * np.max(np.abs(x)) * 10 ** (-25 / 20)
    y = x + strike
    return (y / np.max(np.abs(y)) * 10 ** (-6 / 20)).astype(np.float32)


ENV_STRUCK = [{"set": "env1.attack", "to": "0ms"}, {"set": "env1.sustain", "to": "100%"},
              {"set": "env1.release", "to": "2s"}]
MSEG = {"add": "mseg", "id": "mseg1", "params": {"mode": "one_shot", "sync": False, "length": "2000ms", "points": 2,
                                                 "time1": 0, "level1": 0, "time2": 100, "level2": 100}}
GLASS_BEFORE = [
    {"remove": "osc1"},
    {"add": "spectrum", "id": "spectrum1", "params": {"phase_mode": "reset", "semi": -19, "fine": -2}},
    {"set": "spectrum1.a", "to": "off off 0 off off off -4 off off off off off -9 off off off off off off -14"},
    {"set": "spectrum1.b", "to": "off off 0 off off off -18.3 off off off off off -49"},
    MSEG, {"route": "mseg1 -> spectrum1.morph", "depth": "100%"},
    {"set": "env1.attack", "to": "0ms"}, {"set": "env1.decay", "to": "8s"}, {"set": "env1.sustain", "to": "0%"},
    {"set": "env1.release", "to": "2s"}]
BELL_A = "off off off 0 off off -3 off off -6 off -9 off off -12 off off -15 off -18 off off off -21"
BELL_B = "off off off 0 off off -24.1 off off -46.5"
BELL_BEFORE = [
    {"remove": "osc1"},
    {"add": "spectrum", "id": "spectrum1", "params": {"phase_mode": "reset", "semi": -24}},
    {"add": "spectrum", "id": "spectrum2", "params": {"phase_mode": "reset", "semi": -24, "fine": 3, "level": 70}},
    {"set": "spectrum1.a", "to": BELL_A}, {"set": "spectrum1.b", "to": BELL_B},
    {"set": "spectrum2.a", "to": BELL_A}, {"set": "spectrum2.b", "to": BELL_B},
    MSEG, {"route": "mseg1 -> spectrum1.morph", "depth": "100%"}, {"route": "mseg1 -> spectrum2.morph", "depth": "100%"},
    {"set": "env1.attack", "to": "0ms"}, {"set": "env1.decay", "to": "6s"}, {"set": "env1.sustain", "to": "0%"},
    {"set": "env1.release", "to": "2s"}]


def enth_json(enth, *args):
    return json.loads(subprocess.run([enth, *args], check=True, capture_output=True, text=True).stdout)


def new(enth, name, ops, sets=()):
    p = os.path.join(PATCHES, name + ".patch.json")
    subprocess.run([enth, "new", "--template", "init", "--out", p], check=True, capture_output=True)
    subprocess.run([enth, "apply", p, "--ops", json.dumps(ops)], check=True, capture_output=True)
    if sets:
        subprocess.run([enth, "apply", p, *[a for s in sets for a in ("--set", s)]], check=True, capture_output=True)
    return p


def write_json(name, value):
    with open(os.path.join(HERE, name), "w") as f:
        f.write(json.dumps(value) + "\n")


def snapshot(enth, wav, t, into=None):
    args = ["spectrum", f"{wav}@{t}"] + (["--into", into] if into else [])
    return enth_json(enth, *args)


def main():
    enth = sys.argv[1]
    for d in (SOUNDS, PATCHES):
        os.makedirs(d, exist_ok=True)
    wavs = {}
    for note, (f0, seed) in LEAD.items():
        wavs[f"lead-{note}"] = lead(f0, seed)
    wavs["glass"] = struck(GLASS, 1)
    wavs["bell"] = struck(BELL, 2)
    for name, x in wavs.items():
        path = os.path.join(SOUNDS, name + ".wav")
        wavfile.write(path, SR, x)
        with open(path, "rb") as f:
            print(f"sounds/{name}.wav sha256 {hashlib.sha256(f.read()).hexdigest()}")

    # Part 1. Two snapshots of the C3 ORIGINAL: before the gesture and after it.
    lead_c3 = os.path.join(SOUNDS, "lead-C3.wav")
    a = snapshot(enth, lead_c3, 0.15, "spectrum1.a")
    b = snapshot(enth, lead_c3, 3.6, "spectrum1.b")
    print(f"snapshot A: {a['set']}\nsnapshot B: {b['set']}")
    new(enth, "lead-before", COMMON, ["spectrum1.a=0 -6 0", "spectrum1.b=0 -6 off 0"])
    after = new(enth, "lead-after", COMMON, [a["set"], b["set"]])
    breath = os.path.join(PATCHES, "lead-breath.patch.json")
    with open(after) as src, open(breath, "w") as dst:
        dst.write(src.read())
    subprocess.run([enth, "apply", breath, "--ops", json.dumps(BREATH)], check=True, capture_output=True)
    # The 4-point lane: the morph at 1.5 and 2.5 s that best explains the ORIGINAL's H1-H8 there (150 ms windows).
    ua, ub = unit(a["list"]), unit(b["list"])
    points = []
    for t in (1.5, 2.5):
        hs = enth_json(enth, "spectrum", f"{lead_c3}@{t - 0.075:.3f}", "--window", "150ms", "--hz",
                       "130.8128")["harmonics"][:8]
        ref = hs[0]["level_db"]
        o = [h["level_db"] - ref if h["level_db"] is not None else None for h in hs]
        best = min((sum((l - x) ** 2 for l, x in zip(morph_law(ua, ub, i / 1000), o)
                        if l is not None and x is not None), i / 1000) for i in range(1001))
        points.append((t, round(best[1], 3)))
        print(f"t {t}: morph {best[1]:.3f} (squared error {best[0]:.2f} dB^2 over H1-H8)")
    for note in LEAD:
        line = [move("macro1", 0.5, 0, False), move("macro1", 3.5, 1)]
        curve = [move("macro1", 0.5, 0, False)] + [move("macro1", t, m) for t, m in points] + [move("macro1", 3.5, 1)]
        swell = [move("macro2", 0.8, 0, False), move("macro2", 2.0, 1), move("macro2", 3.0, 0)]
        write_json(f"lead-line-{note}.perf.json", lead_perf(note, line))
        write_json(f"lead-curve-{note}.perf.json", lead_perf(note, curve))
        write_json(f"lead-breath-{note}.perf.json", lead_perf(note, curve + swell))

    # Part 2. Each ORIGINAL read as a bank; the bell also with 1 s windows.
    sets = {}
    for name, (hz, extra) in READS.items():
        wav = os.path.join(SOUNDS, name.split("-")[0] + ".wav")
        sets[name] = enth_json(enth, "spectrum", f"{wav}@0", "--hz", str(hz), *extra, "--partials", "--decay-at",
                               "0.5")["partials"]["set"]
        print(f"{name}: {' '.join(sets[name])}")
    bank = [{"remove": "osc1"}, {"add": "partials", "id": "partials1", "params": {"phase_mode": "reset"}}]
    new(enth, "glass-after", bank + ENV_STRUCK, sets["glass"])
    new(enth, "bell-after", bank + ENV_STRUCK, sets["bell"])
    new(enth, "bell-after2", bank + ENV_STRUCK, sets["bell"] + sets["bell-1s"])
    new(enth, "glass-before", GLASS_BEFORE)
    new(enth, "bell-before", BELL_BEFORE)
    print(f"wrote 8 patches to {PATCHES} and 6 performances")


if __name__ == "__main__":
    main()
