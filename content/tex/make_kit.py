"""Write lane TEX's comparison kit (2026-12-15): python3 make_kit.py (no dependencies).

Every sound is synthesised here, by this file (no recording, no third-party audio): `sounds/click.wav`, a 30 ms
noise-and-click, and `sounds/texture.wav`, a 1 s texture of band-swept filtered noise with three sine glints. The
patches embed them as audio assets (docs/assets.md): a top-level `assets` entry with the samples in base64 and the
module's `"asset"` naming it by its SHA-256 id.

- (a) `pluck-before`: a soft pluck with no edge of its own (the `init` template's oscillator as a triangle under a
  400 ms decay, no filter: an attack layer passes through the voice's effects, so a low-pass would hide it).
  `pluck-attack`: the same with lane TEX's hidden `attack` playing the click at each note's start (at its own
  speed, level 40 %, velocity 50 %). Both with the master at -10 dB, so the chord does not clip.
- (b) `pad-before`: the `pad_2osc` template held still (its LFO route removed, the low-pass at 1.8 kHz, so it is a
  static pad; the master at -14 dB, so a chord does not clip). `pad-grain`: the same with lane TEX's hidden `grain`
  reading the texture (30 grains a second of 90 ms, scattered over 40 % of the sound, 0.15 semitones of pitch
  spread, 100 % stereo spread, a 0.15 Hz LFO scanning `position`, track on so the cloud follows the chord).
  `pad-grain-solo`: the layer alone (both oscillators at 0 %).
- (c) `pad-grain-stripped`: `pad-grain` with the texture's samples taken out (what `enth asset strip` writes): the
  patch loads, renders and saves, the cloud is silent, and `enth asset add patches/pad-grain-stripped.patch.json
  sounds/texture.wav` puts the same samples back (the same id, the same render).
"""
import base64, hashlib, json, math, os, struct, wave

HERE = os.path.dirname(os.path.abspath(__file__))
SOURCE = "synthesised by content/tex/make_kit.py (lane TEX)"


def lcg(seed):
    x = seed & 0xFFFFFFFF
    while True:
        x = (x * 1664525 + 1013904223) & 0xFFFFFFFF
        yield (x >> 8) / float(1 << 24) * 2.0 - 1.0


def click(rate=48000, ms=30.0, seed=7):
    """A noise-and-click: a one-sample spike, a 3.2 kHz knock decaying in 1.5 ms, and white noise (first-differenced,
    so bright) decaying in 6 ms."""
    n = int(round(rate * ms / 1000))
    noise = lcg(seed)
    prev = 0.0
    out = []
    for i in range(n):
        t = i / rate
        x = next(noise)
        bright = x - prev
        prev = x
        v = 0.5 * bright * math.exp(-t / 0.006)
        v += 0.45 * math.sin(2 * math.pi * 3200 * t) * math.exp(-t / 0.0015)
        if i == 0:
            v += 0.6
        out.append(max(-32768, min(32767, int(round(v * 32767)))))
    return rate, out


def texture(rate=24000, ms=1000.0, seed=11):
    """Band-swept filtered noise (a two-pole band-pass from 600 Hz to 3 kHz and back, Q 6) with three sine glints
    (1318.5, 1975.5 and 2637 Hz) that swell at 0.7 Hz."""
    n = int(round(rate * ms / 1000))
    noise = lcg(seed)
    y1 = y2 = 0.0
    out = []
    for i in range(n):
        t = i / rate
        fc = 600 + 2400 * (0.5 - 0.5 * math.cos(2 * math.pi * t / (ms / 1000)))
        q = 6.0
        w0 = 2 * math.pi * fc / rate
        alpha = math.sin(w0) / (2 * q)
        b0, a0, a1, a2 = alpha, 1 + alpha, -2 * math.cos(w0), 1 - alpha
        x = next(noise)
        y = (b0 * x - a1 * y1 - a2 * y2) / a0
        y2, y1 = y1, y
        v = 0.6 * y
        for f, ph in ((1318.5, 0.0), (1975.5, 1.3), (2637.0, 2.1)):
            v += 0.05 * (0.5 + 0.5 * math.sin(2 * math.pi * 0.7 * t + ph)) * math.sin(2 * math.pi * f * t)
        out.append(v)
    # Normalised to a peak of -1 dBFS.
    peak = max(abs(v) for v in out)
    return rate, [int(round(v / peak * 0.891 * 32767)) for v in out]


def asset_id(rate, s):
    """SHA-256 of b"enth-asset-a1", the rate and frame count (u32 LE) and the samples (i16 LE): docs/assets.md."""
    h = hashlib.sha256()
    h.update(b"enth-asset-a1")
    h.update(struct.pack("<II", rate, len(s)))
    h.update(struct.pack("<%dh" % len(s), *s))
    return h.hexdigest()


def write_wav(path, rate, s):
    with wave.open(path, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(rate)
        w.writeframes(struct.pack("<%dh" % len(s), *s))


def entry(name, rate, s):
    return {"id": asset_id(rate, s), "rate": rate, "frames": len(s), "name": name, "source": SOURCE,
            "licence": "CC0-1.0", "pcm16": base64.b64encode(struct.pack("<%dh" % len(s), *s)).decode()}


def template(name):
    with open(os.path.join(HERE, "..", "templates", name + ".patch.json")) as f:
        return json.load(f)


def pluck_before():
    p = template("init")
    p["meta"] = {"name": "TEX pluck: before", "description": "A soft synthesised pluck with no edge of its own: a "
                 "triangle under a short envelope (1 ms attack, 400 ms decay to nothing, 200 ms release), no filter; "
                 "the master at -10 dB so a chord does not clip.", "tags": ["pluck", "tex-kit"]}
    p["generators"][0]["params"] = {"wave": "triangle"}
    p["modulators"][0]["params"] = {"attack": 1, "decay": 400, "sustain": 0, "release": 200}
    p["master"] = {"level": -10}
    return p


def pluck_attack(click_entry):
    p = pluck_before()
    p["meta"] = {"name": "TEX pluck: after", "description": "The same pluck with an attack layer: a synthesised 30 ms "
                 "noise-and-click played at its own speed at each note's start (level 40 %, velocity 50 %).",
                 "tags": ["pluck", "tex-kit"]}
    p["generators"].append({"id": "attack1", "kind": "attack", "asset": click_entry["id"],
                            "params": {"level": 40, "velocity": 50}})
    p["assets"] = [click_entry]
    return p


# Lane SNG (2026-12-15), after the first listening review ("The attack layer on a pluck made a much more obvious
# click. I'd keep the latter low in a sparse mix."): the same layer at 10 %, a quarter of the heard 40 % (-12 dB), the
# level docs/dsp/attack.md suggests to start from in a sparse mix. `pluck-attack` stays as the listener heard it.
LOW_LEVEL = 10


def pluck_attack_low(click_entry):
    p = pluck_attack(click_entry)
    p["meta"]["name"] = "TEX pluck: after, the layer low"
    p["meta"]["description"] = ("The same pluck with the attack layer at 10 % (velocity 50 %), a quarter of "
                                "pluck-attack's level: the starting point for a sparse mix.")
    p["generators"][-1]["params"]["level"] = LOW_LEVEL
    return p


def pad_before():
    p = template("pad_2osc")
    p["meta"] = {"name": "TEX pad: before", "description": "The pad_2osc template held still: two detuned saws "
                 "through a low-pass at 1.8 kHz (its LFO route removed), a slow swell and some reverb; the master at "
                 "-14 dB so a three-note chord does not clip.", "tags": ["pad", "tex-kit"]}
    p["master"] = {"level": -14}
    p.pop("routes", None)
    p["modulators"] = [m for m in p["modulators"] if m["id"] != "lfo1"]
    for m in p["voice_fx"]:
        if m["id"] == "filter1":
            m["params"]["cutoff"] = 1800
    return p


GRAIN = {"level": 100, "density": 30, "length": 90, "shape": 40, "position_spread": 40, "pitch_spread": 0.15,
         "stereo_spread": 100, "seed": 3}


def pad_grain(texture_entry):
    p = pad_before()
    p["meta"] = {"name": "TEX pad: after", "description": "The same static pad with a grain layer: a synthesised 1 s "
                 "texture read as 30 grains a second of 90 ms, scattered, slightly detuned and spread across the "
                 "stereo field, its position scanned by a slow LFO, following the chord.", "tags": ["pad", "tex-kit"]}
    p["generators"].append({"id": "grain1", "kind": "grain", "asset": texture_entry["id"], "params": dict(GRAIN)})
    p["modulators"].append({"id": "lfo2", "kind": "lfo", "params": {"shape": "sine", "rate": 0.15}})
    p["routes"] = [{"src": "lfo2", "dst": "grain1.position", "depth": 35}]
    p["assets"] = [texture_entry]
    return p


def solo(p):
    q = json.loads(json.dumps(p))
    q["meta"]["name"] = "TEX pad: the grain layer alone"
    q["meta"]["description"] = "pad-grain with both oscillators at 0 %: what the grain layer adds, on its own."
    for m in q["generators"]:
        if m["kind"] == "osc":
            m["params"]["level"] = 0
    return q


def stripped(p):
    q = json.loads(json.dumps(p))
    q["meta"]["name"] = "TEX pad: after, its texture stripped"
    q["meta"]["description"] = ("pad-grain with the texture's samples taken out (what `enth asset strip` writes): the "
                                "grain layer is silent until `enth asset add` puts sounds/texture.wav back.")
    for e in q["assets"]:
        e.pop("pcm16")
    return q


def perf(notes, dur):
    return {"schema": "enth.perf/1", "notes": [{"note": n, "vel": v, "on_s": on, "off_s": off}
                                                for n, v, on, off in notes], "dur_s": dur}


# Five plucked notes at three velocities, then a three-note chord.
PLUCK = perf([("C3", 100, 0.0, 0.35), ("E3", 70, 0.45, 0.8), ("G3", 40, 0.9, 1.25), ("C4", 100, 1.35, 1.7),
              ("G2", 100, 1.8, 2.15), ("C3", 90, 2.4, 3.0), ("E3", 90, 2.4, 3.0), ("G3", 90, 2.4, 3.0)], 3.6)
# Two held chords: C major (C3 E3 G3) for 3 s, then A minor (A2 C3 E3) for 3 s, each with its release.
PAD = perf([("C3", 90, 0.0, 3.0), ("E3", 90, 0.0, 3.0), ("G3", 90, 0.0, 3.0),
            ("A2", 90, 3.2, 6.2), ("C3", 90, 3.2, 6.2), ("E3", 90, 3.2, 6.2)], 8.0)


def main():
    # The repository ignores WAV files, so a fresh checkout has no sounds/ until this writes it.
    for d in ("sounds", "patches"):
        os.makedirs(os.path.join(HERE, d), exist_ok=True)
    rate, c = click()
    write_wav(os.path.join(HERE, "sounds", "click.wav"), rate, c)
    click_entry = entry("click", rate, c)
    rate, t = texture()
    write_wav(os.path.join(HERE, "sounds", "texture.wav"), rate, t)
    texture_entry = entry("texture", rate, t)
    patches = {
        "pluck-before": pluck_before(),
        "pluck-attack": pluck_attack(click_entry),
        "pluck-attack-low": pluck_attack_low(click_entry),
        "pad-before": pad_before(),
        "pad-grain": pad_grain(texture_entry),
    }
    patches["pad-grain-solo"] = solo(patches["pad-grain"])
    patches["pad-grain-stripped"] = stripped(patches["pad-grain"])
    for name, p in patches.items():
        with open(os.path.join(HERE, "patches", name + ".patch.json"), "w") as f:
            json.dump(p, f, indent=2)
            f.write("\n")
    for name, p in (("pluck", PLUCK), ("pad", PAD)):
        with open(os.path.join(HERE, name + ".perf.json"), "w") as f:
            json.dump(p, f)
            f.write("\n")
    print("click", click_entry["id"], "texture", texture_entry["id"])


if __name__ == "__main__":
    main()
