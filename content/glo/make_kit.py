"""Write the glottis comparison kit's patches (lane GLO, 2026-12-15): python3 make_kit.py (no dependencies).

Every word comes as four patches that differ only in the source and the vocal filter's structure:
saw-par / saw-cas are lane VOX's saw into `vocal` (parallel / cascade), glo-par / glo-cas the `glottis` source into
the same `vocal`, with the same voicing envelope, vibrato, formant tracks, consonant and aspiration. The glottis
patches add only what a saw cannot take: `rd`, the pulsed breath, the cycle irregularity, and an onset recipe on
`rd` and `breath`. Variants: `glo-cas-keyf1` (a `key` -> `vocal1.f1` route at 100 %), `iknow-glo-cas-nasal` (an svf
notch moved to 1.6 kHz during [n], with F1 lowered there), and three onset recipes on a held [a].
"""
import json, math, os

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "patches")

# Catalogue ranges (log-scaled parameters): what a route's depth means.
RANGES = {"f1": (100, 1000), "f2": (400, 4000), "f3": (1000, 4000), "rd": (0.3, 2.7), "cutoff": (20, 20000)}


def norm(key, v):
    lo, hi = RANGES[key]
    return math.log(v / lo) / math.log(hi / lo)


def depth(key, a, b):
    """The route depth (%) that moves `key` from a to b when its source goes 0 -> 1."""
    return round(100 * (norm(key, b) - norm(key, a)), 2)


def mseg(name, points):
    """A one-shot MSEG over 1 s: points as (time %, level %)."""
    p = {"mode": "one_shot", "sync": False, "length": 1000, "points": len(points)}
    for i, (t, l) in enumerate(points, 1):
        p[f"time{i}"], p[f"level{i}"] = t, l
    return {"id": name, "kind": "mseg", "params": p}


def route(src, dst, d):
    return {"src": src, "dst": dst, "depth": d}


ENV = {"id": "env1", "kind": "adsr", "params": {"attack": 5, "decay": 0, "sustain": 100, "release": 200}}
VIBRATO = {"id": "lfo1", "kind": "lfo", "params": {"shape": "sine", "rate": 5.5}}
# The glottis's voice-like starting values (docs/dsp/glottis.md, "Settings").
GLOTTIS = {"rd": 1.0, "breath": 2, "breath_pulse": 50, "flutter": 25, "jitter": 0.5, "shimmer": 0.3,
           "phase_mode": "reset"}


def formant_routes(src, a, b):
    """Routes moving f1-f3 from the vowel a to the vowel b (Hz triples) as `src` goes 0 -> 1."""
    return [route(src, f"vocal1.{k}", depth(k, x, y)) for k, x, y in zip(("f1", "f2", "f3"), a, b) if x != y]


# ---------------------------------------------------------------------------------------------------------------
# The words. Each returns (vocal params, modulators, routes common to both sources, source routes: a function of the
# source id and kind, description).
# ---------------------------------------------------------------------------------------------------------------

def you():
    # Lane VOX's "you" (content/vox/you-after), unchanged: [y] 260/2070/3020 -> [u] 320/900/2200 (Klatt 1980),
    # voicing in at 110-190 ms, the filter's own breath as the aspirated onset, a little air beside the formants.
    y, u = (260, 2070, 3020), (320, 900, 2200)
    vocal = {"f1": y[0], "f2": y[1], "f3": y[2], "resonance": 50, "bandwidth": "speech",
             "consonant_freq": 5000, "consonant_width": 2}
    mods = [ENV, VIBRATO,
            mseg("mseg1", [(0, 0), (11, 0), (19, 100), (100, 100)]),
            mseg("mseg2", [(0, 0), (2, 100), (16, 100), (30, 10), (100, 10)]),
            mseg("mseg3", [(0, 0), (18, 0), (48, 100), (100, 100)]),
            mseg("mseg4", [(0, 0), (2, 100), (12, 100), (22, 0), (100, 0)])]
    common = [route("mseg2", "vocal1.breath", 60), route("mseg4", "vocal1.consonant", 12)]
    # VOX's own depths and order (its f3 depth was rounded to -22.86), so the saw patches are VOX's bit for bit.
    common += [route("mseg3", "vocal1.f2", -36.17), route("mseg3", "vocal1.f1", 9.02),
               route("mseg3", "vocal1.f3", -22.86)]
    # VOX's level3 fade (6 dB with the vowel); the cascade ignores levels, as in VOX's cascade patch.
    common += [route("mseg3", "vocal1.level3", -8.33)]
    # The onset recipe: the voicing starts breathy (rd 2.2, more pulsed breath) and settles to modal by 300 ms.
    onset = mseg("mseg5", [(0, 100), (15, 100), (30, 0), (100, 0)])
    glo = [route("mseg5", "glottis1.rd", depth("rd", 1.0, 2.2)), route("mseg5", "glottis1.breath", 10)]
    return vocal, mods, common, onset, glo, "voicing 110-190 ms, the vowel gliding [y] -> [u] from 180 to 480 ms"


def there():
    # [dh] -> [eh] -> [er]: a voiced fricative (a weak voice bar under the frication from 30 ms, full voicing from
    # 120 ms), the frication beside the formants (Klatt's flat [dh], VOX's "th" band, weaker), then [eh]
    # 530/1840/2480 and the r-coloured [er] 490/1350/1690 (F3 down), Peterson and Barney's male means.
    dh, eh, er = (300, 1650, 2600), (530, 1840, 2480), (490, 1350, 1690)
    vocal = {"f1": dh[0], "f2": dh[1], "f3": dh[2], "resonance": 50, "bandwidth": "speech"}
    mods = [ENV, VIBRATO,
            mseg("mseg1", [(0, 0), (3, 30), (8, 30), (12, 100), (100, 100)]),
            mseg("mseg2", [(0, 0), (1, 100), (8, 100), (14, 0), (100, 0)]),
            mseg("mseg3", [(0, 0), (6, 0), (14, 100), (100, 100)]),
            mseg("mseg4", [(0, 0), (25, 0), (50, 100), (100, 100)])]
    common = [route("mseg2", "vocal1.consonant", 15)]
    common += formant_routes("mseg3", dh, eh) + formant_routes("mseg4", eh, er)
    # The onset recipe of a voiced consonant: the voice bar is slightly pressed (rd 0.7) and turns modal as the
    # vowel opens.
    onset = mseg("mseg5", [(0, 100), (8, 100), (14, 0), (100, 0)])
    glo = [route("mseg5", "glottis1.rd", depth("rd", 1.0, 0.7))]
    return vocal, mods, common, onset, glo, "voice bar from 30 ms, frication to 140 ms, [eh] at 140 ms, [er] by 500 ms"


def iknow():
    # [aI] -> [n] -> [oU]: [a] 730/1090/2440 gliding to [I] 390/1990/2550 (80-300 ms), the [n] closure 320-400 ms
    # (voicing down 9 dB, F1 down to 270 Hz: the nasal murmur's low resonance), released into [o] 570/840/2410
    # (400-500 ms) and [U] 440/1020/2240 (550-850 ms).
    a, i, o, u = (730, 1090, 2440), (390, 1990, 2550), (570, 840, 2410), (440, 1020, 2240)
    n = (270, 1700, 2500)
    vocal = {"f1": a[0], "f2": a[1], "f3": a[2], "resonance": 50, "bandwidth": "speech"}
    mods = [ENV, VIBRATO,
            mseg("mseg1", [(0, 0), (4, 100), (32, 100), (35, 35), (40, 35), (43, 100), (100, 100)]),
            mseg("mseg2", [(0, 0), (8, 0), (30, 100), (100, 100)]),
            mseg("mseg3", [(0, 0), (31, 0), (34, 100), (40, 100), (44, 0), (100, 0)]),
            mseg("mseg4", [(0, 0), (40, 0), (50, 100), (100, 100)]),
            mseg("mseg6", [(0, 0), (55, 0), (85, 100), (100, 100)])]
    common = formant_routes("mseg2", a, i) + formant_routes("mseg3", i, n)
    common += formant_routes("mseg4", i, o) + formant_routes("mseg6", o, u)
    # The onset recipe of a vowel: a soft onset, breathy (rd 1.8, breath 12 %) to modal over 80 ms.
    onset = mseg("mseg5", [(0, 100), (2, 100), (8, 0), (100, 0)])
    glo = [route("mseg5", "glottis1.rd", depth("rd", 1.0, 1.8)), route("mseg5", "glottis1.breath", 10)]
    return vocal, mods, common, onset, glo, "a soft vowel onset, [aI] to 300 ms, [n] 320-400 ms, [oU] from 400 ms"


WORDS = {"you": you, "there": there, "iknow": iknow}
SAY = {"you": "you", "there": "there", "iknow": "I know"}


def patch(word, source, structure, extra=None):
    vocal, mods, common, onset, glo, timing = WORDS[word]()
    vocal = dict(vocal, structure=structure)
    if source == "saw":
        gen = {"id": "osc1", "kind": "osc", "params": {"wave": "saw", "level": 0, "phase_mode": "reset"}}
        routes = [route("mseg1", "osc1.level", 100)] + common + [route("lfo1", "osc1.fine", 6)]
        modulators = list(mods)
        what = "lane VOX's saw"
    else:
        gen = {"id": "glottis1", "kind": "glottis", "params": dict(GLOTTIS, level=0)}
        routes = [route("mseg1", "glottis1.level", 100)] + common + glo + [route("lfo1", "glottis1.fine", 6)]
        modulators = list(mods) + [onset]
        what = "the glottis source (rd 1, breath 2 % pulsed 50 %, flutter 25 %, jitter 0.5 %, shimmer 0.3 dB) with an onset recipe on rd and breath"
    if structure == "cascade":
        routes = [r for r in routes if not r["dst"].startswith("vocal1.level")]
    voice_fx = [{"id": "vocal1", "kind": "vocal", "params": vocal}]
    name = f"{SAY[word]}: {source}, {structure}"
    desc = f"'{SAY[word]}' ({timing}) from {what} into a {structure} vocal at speech bandwidths."
    if extra == "keyf1":
        routes.append(route("key", "vocal1.f1", 100))
        name += ", key -> f1"
        desc += " Plus key -> vocal1.f1 at 100 %: F1 a third of an octave higher per octave of pitch (0 at C4)."
    if extra == "nasal":
        voice_fx.append({"id": "filter1", "kind": "svf",
                         "params": {"mode": "notch", "cutoff": 20000, "resonance": 30, "keytrack": 0}})
        routes.append(route("mseg3", "filter1.cutoff", depth("cutoff", 20000, 1600)))
        name += ", nasal notch"
        desc += (" Plus a nasal anti-resonance for [n]: an svf notch parked at 20 kHz that the [n]'s MSEG brings "
                 "to 1.6 kHz (Fujimura's alveolar zero, 1.4-2.2 kHz) while F1 drops to 270 Hz.")
    modulators = [m for m in modulators if any(r["src"] == m["id"] for r in routes) or m["id"] == "env1"]
    return {"schema": 1, "meta": {"name": name, "description": desc}, "voice": {"amp_env": "env1"},
            "generators": [gen], "voice_fx": voice_fx, "modulators": modulators, "routes": routes}


def onset_patch(kind):
    """Three onset recipes on a held [a] (vocal parallel), the glottis only: breathy ([h]-like), soft, hard."""
    vocal = {"f1": 730, "f2": 1090, "f3": 2440, "resonance": 50, "bandwidth": "speech", "structure": "parallel"}
    gen = {"id": "glottis1", "kind": "glottis", "params": dict(GLOTTIS, level=0)}
    level = {"breathy": [(0, 0), (8, 0), (16, 100), (100, 100)],
             "soft": [(0, 0), (6, 100), (100, 100)],
             "hard": [(0, 0), (1, 100), (100, 100)]}[kind]
    mods = [ENV, VIBRATO, mseg("mseg1", level)]
    routes = [route("mseg1", "glottis1.level", 100), route("lfo1", "glottis1.fine", 6)]
    if kind == "breathy":
        # [h] then the vowel: the filter's own breath (aspiration through the formants) for 80 ms, the voicing
        # entering breathy (rd 2.4, breath 20 %) and turning modal by 300 ms.
        mods += [mseg("mseg2", [(0, 0), (1, 100), (12, 100), (20, 0), (100, 0)]),
                 mseg("mseg5", [(0, 100), (12, 100), (30, 0), (100, 0)])]
        routes += [route("mseg2", "vocal1.breath", 40), route("mseg5", "glottis1.rd", depth("rd", 1.0, 2.4)),
                   route("mseg5", "glottis1.breath", 18)]
        what = "[h] onset: aspiration through the formants for 80 ms, then voicing that starts breathy (rd 2.4, breath 20 %) and turns modal by 300 ms"
    elif kind == "soft":
        mods += [mseg("mseg5", [(0, 100), (2, 100), (10, 0), (100, 0)])]
        routes += [route("mseg5", "glottis1.rd", depth("rd", 1.0, 1.8)), route("mseg5", "glottis1.breath", 10)]
        what = "soft onset: the level up over 60 ms while the voice turns from breathy (rd 1.8, breath 12 %) to modal by 100 ms"
    else:
        mods += [mseg("mseg5", [(0, 100), (3, 100), (12, 0), (100, 0)])]
        routes += [route("mseg5", "glottis1.rd", depth("rd", 1.0, 0.4))]
        what = "hard (glottal) onset: full level within 10 ms, the voice pressed (rd 0.4) and relaxing to modal by 120 ms"
    return {"schema": 1, "meta": {"name": f"onset: {kind}", "description": f"A held [a] from the glottis source into a parallel vocal: {what}."},
            "voice": {"amp_env": "env1"}, "generators": [gen],
            "voice_fx": [{"id": "vocal1", "kind": "vocal", "params": vocal}], "modulators": mods, "routes": routes}


def main():
    os.makedirs(OUT, exist_ok=True)
    files = {}
    for word in WORDS:
        for source in ("saw", "glo"):
            for st, short in (("parallel", "par"), ("cascade", "cas")):
                files[f"{word}-{source}-{short}"] = patch(word, source, st)
        files[f"{word}-glo-cas-keyf1"] = patch(word, "glo", "cascade", "keyf1")
    files["iknow-glo-cas-nasal"] = patch("iknow", "glo", "cascade", "nasal")
    files["iknow-glo-par-nasal"] = patch("iknow", "glo", "parallel", "nasal")
    for kind in ("breathy", "soft", "hard"):
        files[f"onset-{kind}"] = onset_patch(kind)
    for name, p in files.items():
        with open(os.path.join(OUT, f"{name}.patch.json"), "w") as f:
            json.dump(p, f, indent=2)
            f.write("\n")
    # "you" on a bent phrase: G3 scooped up from a whole tone below, held, bent up a fourth and falling back a tone.
    phrase = {"schema": "enth.perf/1", "dur_s": 4.0,
              "notes": [{"note": "G3", "vel": 100, "on_s": 0.0, "off_s": 3.0,
                         "pitch": [{"time_s": 0.0, "cents": -200}, {"time_s": 0.3, "cents": 0},
                                   {"time_s": 1.2, "cents": 0}, {"time_s": 1.7, "cents": 500},
                                   {"time_s": 2.4, "cents": 500}, {"time_s": 2.8, "cents": 300}]}]}
    with open(os.path.join(HERE, "phrase.perf.json"), "w") as f:
        json.dump(phrase, f, indent=2)
        f.write("\n")
    print(f"{len(files)} patches in patches/, phrase.perf.json")


if __name__ == "__main__":
    main()
