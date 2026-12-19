"""Write the starting patches (lane PST, 2026-12-15): ENTH=path/to/enth python3 make_starters.py [names].

No dependencies beyond Python 3 and `enth` (the morph lead's spectra are read with `enth spectrum`).

Each patch is a complete instrument: its sound, four to six named macros (each a route set measured by measure/final_sweep.py),
pressure and timbre where an MPE or pressure performance should work, and the same ending: `width`, a `reverb_send`,
a `delay_send` and `safety`. The demo performances (`*.perf.json`) are demos.py's.
"""
import json, math, os, sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.dirname(HERE)  # content/starters

# Catalogue ranges of the log-scaled parameters a route reaches here: what a route's depth means.
LOG = {"f1": (100, 1000), "f2": (400, 4000), "f3": (1000, 4000), "rd": (0.3, 2.7), "cutoff": (20, 20000),
       "crossover": (40, 1000), "consonant_freq": (1000, 16000), "excite": (100, 20000)}
LIN = {"level": (0, 100), "breath": (0, 100), "tilt": (0, 40), "flutter": (0, 100), "morph": (0, 100),
       "spread": (0, 100), "high_width": (0, 200), "low_width": (0, 200), "stereoize": (0, 100),
       "drive": (0, 48), "resonance": (0, 100), "consonant": (0, 100), "attack": None, "fine": (-100, 100),
       "semi": (-48, 48), "damping": (0, 100), "position": (0, 50), "structure": (-100, 100),
       "brightness": (0, 100), "gain": (-80, 24), "sustain": (0, 100), "wet": (-60, 6), "mix": (0, 100),
       "feedback": (-99, 99), "rate": None}


# Power-scaled envelope times: normalized = (v / max) ** (1/4) (read off `enth get ... routes`).
POW = {"attack": 10000, "decay": 10000, "release": 20000}


def norm(key, v):
    if key in POW:
        return (v / POW[key]) ** 0.25
    if key in LOG:
        lo, hi = LOG[key]
        return math.log(v / lo) / math.log(hi / lo)
    lo, hi = LIN[key]
    return (v - lo) / (hi - lo)


def depth(addr, a, b):
    """The route depth (%) that moves `addr` from a to b as its source goes 0 -> 1."""
    key = addr.split(".")[1]
    return round(100 * (norm(key, b) - norm(key, a)), 2)


def route(src, dst, d, via=None):
    r = {"src": src, "dst": dst, "depth": d}
    if via:
        r["via"] = via
    return r


def mseg(name, length_ms, points, **extra):
    """A one-shot MSEG: points as (time %, level %)."""
    p = {"mode": "one_shot", "sync": False, "length": length_ms, "points": len(points)}
    for i, (t, l) in enumerate(points, 1):
        p[f"time{i}"], p[f"level{i}"] = t, l
    p.update(extra)
    return {"id": name, "kind": "mseg", "params": p}


def adsr(name, a, d, s, r, vel=0):
    return {"id": name, "kind": "adsr", "params": {"attack": a, "decay": d, "sustain": s, "release": r,
                                                    "velocity": vel}}


def ending(width=None, reverb=None, delay=None):
    """The shared ending: width, the two sends (conservative), and the safety stage at its defaults."""
    w = {"crossover": 140, "low_width": 0, "high_width": 100, "stereoize": 0}
    w.update(width or {})
    r = {"dry": 0, "wet": -18, "room": 70, "decay": 2200, "low_cut": 180, "high_cut": 7000, "pre_delay": 35,
         "duck": 9, "duck_threshold": -30, "duck_release": 350}
    r.update(reverb or {})
    d = {"sync": True, "beats": "eighth_dotted", "feedback": 22, "low_cut": 300, "high_cut": 4500,
         "duck": 12, "duck_threshold": -30, "duck_release": 300, "mix": 12}
    d.update(delay or {})
    return [{"id": "width1", "kind": "width", "params": w},
            {"id": "reverb_send1", "kind": "reverb_send", "params": r},
            {"id": "delay_send1", "kind": "delay_send", "params": d},
            {"id": "safety1", "kind": "safety", "params": {}}]


def macros(named):
    """Eight macros: (name, value) for the first ones, the rest blank."""
    out = [{"value": float(v), "name": n} for n, v in named]
    return out + [{"value": 0.0} for _ in range(8 - len(out))]


def patch(name, description, tags, voice, generators, voice_fx, modulators, routes, named, fx, master=0.0):
    return {"schema": 1, "engine": "0.4.0",
            "meta": {"name": name, "description": description, "tags": tags},
            "voice": voice, "master": {"level": master},
            "generators": generators, "voice_fx": voice_fx, "fx": fx, "modulators": modulators,
            "routes": routes, "macros": macros(named), "slots": {}}


# ---------------------------------------------------------------------------------------------------------------
# 1. Sung lead: glottis into vocal.
# ---------------------------------------------------------------------------------------------------------------
# The vowel line: [u] 300/870/2240 -> [a] 730/1090/2440 Hz (Peterson and Barney's male means); a straight line in log
# frequency passes [U] (440/1020/2240) about 45 % of the way (0.09 octave off), so one macro crosses three vowels.
U, A = (300, 870, 2240), (730, 1090, 2440)


# The five additions of lane SNG (2026-12-15), from the first listening review (docs/agent-feedback-backlog.md, December
# 15): `sung_lead(features)` with none of them is lane PST's patch as it was (with lane VIA's via), byte for byte; the
# starter has all five; content/sng/ renders each alone on the same phrase.
SNG_FEATURES = ("closure", "pickup", "fade", "vibrato", "formants")


def sung_lead(features=SNG_FEATURES):
    features = set(features)
    assert features <= set(SNG_FEATURES), features
    rd_lax, rd_tense = 1.7, 0.55
    g = {"rd": rd_lax, "level": 0, "tilt": 6, "breath": 2, "breath_pulse": 60, "flutter": 0, "jitter": 0.5,
         "shimmer": 0.3, "phase_mode": "reset"}
    v = {"f1": U[0], "f2": U[1], "f3": U[2], "structure": "cascade", "bandwidth": "speech", "resonance": 25,
         "consonant_freq": 4500, "consonant_width": 2.5}
    env1 = adsr("env1", 8, 0, 100, 260, 20)
    mods = [env1,
            {"id": "lfo1", "kind": "lfo", "params": {"shape": "sine", "rate": 5.4}}]
    if "pickup" in features:
        # The airy pickup (SNG 2): one shot per phrase. Breath through the vowel's formants from the note's start; the
        # voicing comes in after a lead (30 % of the length) and is full at 50 %, breathy (rd 2.4) as it starts and
        # modal by the end of the fade-in; the breath falls as the voicing rises. The lead is 79 ms at the defaults
        # (length 300 ms, Breath 0.2, velocity 100): Breath and velocity move it (routes below).
        mods.append(mseg("mseg1", 300, [(0, 0), (30, 0), (50, 100), (100, 100)], curve2=-35))
    else:
        # Voicing in over 60 ms after a 25 ms consonant-and-air onset (one shot per phrase: legato notes do not
        # restart it).
        mods += [mseg("mseg1", 400, [(0, 0), (6, 0), (21, 100), (100, 100)]),
                 mseg("mseg2", 400, [(0, 100), (8, 100), (25, 0), (100, 0)])]
    # The vibrato's amount (lane VIA, ADR-0009): attack and decay 0, so env2 holds its sustain, which the
    # Vibrato macro, the mod wheel and pressure drive together; env2 is the via of the LFO's pitch route.
    mods.append(adsr("env2", 0, 0, 0, 260))
    drift = "fade" in features or "vibrato" in features
    if "vibrato" in features:
        # The vibrato's onset (SNG 4): nothing for 350 ms, then an S-shaped rise to full by 1.2 s; one shot per
        # articulated note. The Vibrato macro scales it (a via); the wheel and pressure still add at once.
        mods.append(mseg("mseg3", 1600, [(0, 0), (22, 0), (48, 50), (75, 100), (100, 100)], curve2=-45, curve3=45))
    if drift:
        # Slow irregular drift (SNG 3): two smooth random sources at different rates (one new random target per
        # cycle, smoothly joined). 0.45 Hz is Pink Trombone's slow tenseness wobble (0.36 and 0.46 Hz), 1.3 Hz a
        # faster one between that and its pitch wobble (2.15 Hz).
        mods += [{"id": "lfo2", "kind": "lfo", "params": {"shape": "smooth_random", "rate": 0.45}},
                 {"id": "lfo3", "kind": "lfo", "params": {"shape": "smooth_random", "rate": 1.3}}]
    if "formants" in features:
        # F1 follows the fundamental from below (SNG 5): env3 holds clamp(c + key - b * vowel) (attack and decay 0),
        # which is 0 until the note nears the vowel's F1 and then grows with the pitch; it raises F1 (and, through
        # shift, every formant, F2 and F3 taken back), so F1 stays about 15 % above the fundamental (Joliveau, Smith
        # and Wolfe 2004: sopranos tune R1 to f0; Faust's autobendFreq: F1 >= f0).
        mods.append(adsr("env3", 0, 0, KF1_C, 20000))
    vowel = [route("macro1", f"vocal1.{k}", depth(f"vocal1.{k}", a, b))
             for k, a, b in zip(("f1", "f2", "f3"), U, A)]
    timbre = [route("timbre", r["dst"], round(r["depth"] / 2, 2)) for r in vowel]
    if "pickup" in features:
        onset = [route("mseg1", "vocal1.breath", -PICKUP_BREATH),
                 route("mseg1", "glottis1.rd", -depth("glottis1.rd", rd_lax, PICKUP_RD)),
                 # The lead: Breath 0 -> 1 lengthens it by an octave, a harder note shortens it.
                 route("macro2", "mseg1.length", round(100 / math.log2(60000 / 10), 2)),
                 route("velocity", "mseg1.length", round(-50 / math.log2(60000 / 10), 2))]
        v["breath"] = PICKUP_BREATH
        g["rd"] = PICKUP_RD
    else:
        onset = [route("mseg2", "vocal1.consonant", 10), route("mseg2", "vocal1.breath", 14)]
    level_src = route("env1", "glottis1.level", 60, via="mseg1") if "fade" in features else \
        route("mseg1", "glottis1.level", 60)
    # Effort's and pressure's share of the voicing waits for the pickup's lead too (through mseg1); without the
    # pickup the fade sends it through env1 like the rest.
    level_via = "mseg1" if "pickup" in features else "env1" if "fade" in features else None
    routes = [
        level_src,
        *onset,
        # Vibrato: 5.4 Hz, up to +-60 cents with env2 at full (the Vibrato macro gives 60 % of it, the mod wheel and
        # pressure 40 % each, summed and clamped at 100 %), plus a little of the glottis's own irregular flutter.
        route("lfo1", "glottis1.fine", 30, via="env2"),
        route("mseg3", "env2.sustain", 60, via="macro4") if "vibrato" in features else
        route("macro4", "env2.sustain", 60),
        route("modwheel", "env2.sustain", 40),
        route("pressure", "env2.sustain", 40),
        *vowel,
        route("macro2", "glottis1.breath", 22),
        route("macro2", "vocal1.breath", 3),
        route("macro3", "glottis1.rd", depth("glottis1.rd", rd_lax, rd_tense)),
        route("macro3", "glottis1.level", 25, via=level_via),
        route("macro3", "glottis1.tilt", -15),
        route("macro4", "glottis1.flutter", 30),
        *timbre,
        route("pressure", "glottis1.rd", round(depth("glottis1.rd", rd_lax, rd_tense) / 2, 2)),
        route("pressure", "glottis1.level", 15, via=level_via),
    ]
    if "formants" in features:
        routes += [
            # A small general rise of every formant with pitch (1.2 semitones per octave played), then the F1 rule.
            route("key", "vocal1.shift", KEY_SHIFT),
            route("key", "env3.sustain", 100),
            route("macro1", "env3.sustain", -KF1_B),
            route("timbre", "env3.sustain", round(-KF1_B / 2, 2)),
            # Through mseg1 (0 at every articulated note-on): an envelope with attack and decay 0 still reads 1.0 for
            # one control step before it settles on its sustain, and that one step of a formant jump rang the
            # cascade (a 3 ms burst at -3.6 dB against the vowel, measured).
            route("env3", "vocal1.f1", 100, via="mseg1"),
            route("env3", "vocal1.shift", 100, via="mseg1"),
            route("env3", "vocal1.f2", -100, via="mseg1"),
            route("env3", "vocal1.f3", -100, via="mseg1"),
            # The vowel's loudness across pitch: an open vowel loses a little top (its harmonics near F1 and F2 are
            # what make it louder), and the formants widen a little with pitch (resonance 35 % at C3, 15 % at C5),
            # so a harmonic landing on a formant matters less.
            route("macro1", "glottis1.tilt", VOWEL_TILT),
            route("timbre", "glottis1.tilt", VOWEL_TILT / 2),
            route("key", "vocal1.resonance", -100),
        ]
    else:
        # Vowels at high notes: F1 a third of an octave higher per octave played and every formant up 2.9 st per
        # octave, so the fundamental does not fall far below F1 (glottis.md, "High notes").
        routes += [route("key", "vocal1.f1", 100), route("key", "vocal1.shift", 60)]
    if "closure" in features:
        # Closure (SNG 1, macro 5): an alveolar stop between two vowels. Toward 1 the voicing falls to nothing (by
        # 0.74) and turns breathy, breath rises through the formants, and the formants leave the vowel: F1 falls to
        # the [u]'s 300 Hz whatever the vowel (the Vowel macro's F1 route taken back through a via), F2 rises 0.9
        # octave and F3 0.2 octave toward the alveolar loci (1800 and 2700 Hz; Delattre et al. 1955, Klatt 1980).
        # Opened again, the tract opens first: the breath sounds through it before the voicing returns below 0.74
        # (the hand or the performance sets how long that takes).
        routes += [
            route("macro5", "glottis1.level", CLOSE_LEVEL),
            route("macro5", "glottis1.rd", CLOSE_RD),
            route("macro5", "vocal1.breath", CLOSE_BREATH),
            route("macro5", "vocal1.f1", -vowel[0]["depth"], via="macro1"),
            route("macro5", "vocal1.f2", CLOSE_F2),
            route("macro5", "vocal1.f3", CLOSE_F3),
        ]
    if drift:
        # The level, rd, breath and formant drifts belong to the fade, the vibrato's depth and rate drifts to the
        # vibrato.
        vib = ("env2.", "lfo1.")
        routes += [dict(r) for r in DRIFT_ROUTES
                   if ("vibrato" in features if r["dst"].startswith(vib) else "fade" in features)]
    if "fade" in features:
        # Softening and the end (SNG 3). The voicing goes through env1 twice (its level routes have env1 as via), so
        # whenever env1 falls (a lower Effort, a release, a gap between notes) the voicing falls twice as fast in dB
        # as the breath, and Effort's and pressure's pressing fade with it (rd back toward 1.7). Effort below 0.4
        # now lowers env1's sustain (to 60 % at 0: the voicing -8.9 dB, the breath -4.4 dB); at and above 0.4 nothing
        # changes. The breath through the formants rises as env1 falls (a puff of air under a release).
        for r in routes:
            if r["dst"] == "glottis1.rd" and r["src"] in ("macro3", "pressure"):
                r["via"] = "env1"
        env1["params"]["release"] = FADE_RELEASE
        env1["params"]["sustain"] = FADE_S0
        env1["params"]["decay"] = 40  # from the attack's peak to a sustain under 100 % without a step
        routes += [route("macro3", "env1.sustain", round((100 - FADE_S0) / 0.4, 2)),
                   route("env1", "vocal1.breath", -FADE_AIR)]
        v["breath"] = v.get("breath", 0) + FADE_AIR
    named = [("Vowel", 0.5), ("Breath", 0.2), ("Effort", 0.4), ("Vibrato", 0.3)]
    if "closure" in features:
        named.append(("Closure", 0.0))
    out = patch(
        "Sung Lead", "A sung, choir-like lead: a glottal source into a vowel filter, played legato with glide.",
        ["lead", "vocal"],
        {"mode": "legato", "polyphony": 1, "glide": 70, "glide_mode": "legato", "amp_env": "env1"},
        [{"id": "glottis1", "kind": "glottis", "params": g}],
        [{"id": "vocal1", "kind": "vocal", "params": v}],
        mods, routes, named,
        ending(width={"stereoize": 20, "high_width": 110}, reverb={"wet": -16}),
    )
    return out


# SNG's constants (measured choices: content/sng/README.md).
PICKUP_BREATH = 14            # % of vocal1.breath at the phrase's first moment, falling as the voicing comes in
PICKUP_RD = 2.4               # the glottis's rd as the voicing starts (GLO's breathy onset), easing to the lax 1.7
CLOSE_LEVEL = -65             # Closure: the voicing at full closure: about a tenth of its level (a voice bar)
CLOSE_RD = 30                 # Closure: rd up by 30 % of its log range at full closure (breathier)
CLOSE_BREATH = 20             # Closure: breath through the formants at full closure, % (it takes over from the voicing)
CLOSE_F2 = 27.1               # Closure: F2 up 0.9 octave (870 -> 1630 Hz on [u], 1090 -> 2030 on [a]; the locus 1800)
CLOSE_F3 = 10.0               # Closure: F3 up 0.2 octave (to about 2600-2800 Hz)
KEY_SHIFT = 25                # key -> shift: every formant up 1.2 semitones per octave played
KF1_C = 2.5                   # env3's base: F1 starts following the pitch 3 semitones below C4 on [u]
KF1_B = 16.7                  # how much the Vowel macro holds it back ([a]: from about F5)
VOWEL_TILT = 15               # Vowel -> glottis tilt, % of its range (the open vowel's level, measured across pitch)
FADE_RELEASE = 420            # env1's release: the breath's tail after note-off (the voicing's is about half)
FADE_S0 = 60                  # env1's sustain at Effort 0 (100 % from Effort 0.4 up)
FADE_AIR = 12                 # % of breath through the formants that a falling env1 lets through
# The drift (SNG 3 and 4): depths in % of each destination's range, bipolar sources (+-depth).
DRIFT_ROUTES = [
    route("lfo2", "glottis1.level", 6), route("lfo3", "glottis1.level", 3),
    route("lfo2", "glottis1.rd", -3), route("lfo3", "glottis1.rd", 2),
    route("lfo3", "glottis1.breath", 2),
    route("lfo3", "vocal1.f1", 1), route("lfo2", "vocal1.f1", -0.7),
    route("lfo2", "vocal1.f2", 1),
    route("lfo2", "env2.sustain", 8, via="mseg3"),
    route("lfo3", "lfo1.rate", 0.6),
]


# ---------------------------------------------------------------------------------------------------------------
# 2. Choir pad: one `pad` per note (PADsynth), morphing "ah" -> "oo".
# ---------------------------------------------------------------------------------------------------------------
# The profiles of lane PAD's choir (content/pad): an "ah" (peaks on harmonics 1, 5 and 9) and an "oo".
AH = "0 -4 -6 -5 0 -6 -10 -8 -3 -12 -18 -20 -22 -24 -26 -28 -30 -32 -30 -34 -40 -46 -52"
OO = "0 -2 -8 -16 -20 -24 -28 -32 -36 -40 -44 -48 -52 -56"


def levels(prefix, text):
    vals = [(-60.0 if v == "off" else float(v)) for v in text.split()]
    vals += [-60.0] * (24 - len(vals))
    return {f"{prefix}{i}": v for i, v in enumerate(vals, 1)}


def choir_pad():
    p = {"width": 30, "width_scale": 1, "spread": 50, "level": 80, "phase_mode": "free", "seed": 7}
    p.update(levels("a", AH))
    p.update(levels("b", OO))
    mods = [adsr("env1", 700, 400, 100, 1800, 20),
            {"id": "lfo1", "kind": "lfo", "params": {"shape": "smooth_random", "rate": 0.25, "phase_mode": "free"}}]
    routes = [
        route("macro1", "pad1.morph", 100),
        route("timbre", "pad1.morph", 50),
        route("lfo1", "pad1.morph", 6),
        route("macro2", "pad1.spread", 35),
        route("macro2", "width1.high_width", 10),
        route("macro3", "filter1.cutoff", depth("filter1.cutoff", 300, 2400)),
        route("pressure", "filter1.cutoff", depth("filter1.cutoff", 300, 600)),
        route("pressure", "pad1.level", 20),
        route("macro4", "env1.attack", depth("env1.attack", 700, 4000)),
        route("macro4", "env1.release", depth("env1.release", 1800, 6000)),
    ]
    return patch(
        "Choir Pad", "A slow choir pad: one PADsynth voice per note morphing from 'ah' to 'oo', wide but mono-safe.",
        ["pad", "vocal"],
        {"mode": "poly", "polyphony": 8, "amp_env": "env1"},
        [{"id": "pad1", "kind": "pad", "params": p}],
        [{"id": "filter1", "kind": "svf", "params": {"mode": "lp", "cutoff": 300, "resonance": 8, "keytrack": 30}}],
        mods, routes,
        [("Vowel", 0.3), ("Ensemble", 0.4), ("Brightness", 0.5), ("Swell", 0.3)],
        ending(width={"crossover": 180, "high_width": 100, "stereoize": 0},
               reverb={"wet": -14, "decay": 3500, "duck": 4, "pre_delay": 40},
               delay={"mix": 8, "feedback": 30, "duck": 6}),
    )


# ---------------------------------------------------------------------------------------------------------------
# 3. Morphing lead: `spectrum` with A and B read by `enth spectrum` from two synthesised sounds.
# ---------------------------------------------------------------------------------------------------------------
def read_spectrum(wav, into):
    """`enth spectrum WAV@0.5 --into ...`: the level list it prints for the module."""
    import subprocess
    enth = os.environ.get("ENTH", "enth")
    out = json.loads(subprocess.run([enth, "spectrum", f"{wav}@0.5", "--into", into], capture_output=True,
                                    text=True, check=True).stdout)
    return out["set"].split("=", 1)[1]


def morph_lead():
    import tempfile
    sys.path.insert(0, HERE)
    import synth_sources
    with tempfile.TemporaryDirectory() as tmp:
        synth_sources.write_sources(tmp)
        a = read_spectrum(os.path.join(tmp, "a.wav"), "spectrum1.a")
        b = read_spectrum(os.path.join(tmp, "b.wav"), "spectrum1.b")
    sp = {"phase_mode": "reset", "phases": "soft"}
    sp.update(levels("a", a))
    sp.update(levels("b", b))
    mods = [adsr("env1", 6, 300, 85, 220, 30),
            {"id": "lfo1", "kind": "lfo", "params": {"shape": "sine", "rate": 5.2}},
            adsr("env2", 0, 450, 0, 300)]
    routes = [
        route("macro1", "spectrum1.morph", 100),
        route("modwheel", "spectrum1.morph", 100),
        route("lfo1", "spectrum1.fine", 3),
        route("env2", "filter1.cutoff", depth("filter1.cutoff", 400, 800)),
        route("macro2", "filter1.cutoff", depth("filter1.cutoff", 400, 4000)),
        route("macro3", "filter1.drive", 50),
        route("macro3", "filter1.resonance", 25),
        route("macro4", "env1.attack", 35),
        route("velocity", "filter1.cutoff", depth("filter1.cutoff", 400, 566)),
        # Chorus (lane VIA: a fifth global effect, MAX_FX 8): a stereo chorus before the ending, 0 to 50 % mix. Its
        # output is (dry + taps) / 2, so it costs about 2 LU at 50 %; a compensation on the source's level would change
        # how hard Edge drives the filter, so the macro keeps that cost (measured in the README).
        route("macro5", "chorus1.mix", 50),
    ]
    return patch(
        "Morph Lead", "A lead between two measured spectra (harmonic 3 handing over to harmonic 4) on a macro and the "
        "mod wheel.",
        ["lead"],
        # Lane SNG (2026-12-15), after the first listening review ("A bright horn quality and very audible
        # portamento. Too playful here."): glide 15 ms (was 45) and the Chorus macro saved at 0.1 (was 0.3).
        {"mode": "legato", "polyphony": 1, "glide": 15, "glide_mode": "legato", "amp_env": "env1"},
        [{"id": "spectrum1", "kind": "spectrum", "params": sp}],
        [{"id": "filter1", "kind": "svf", "params": {"mode": "lp", "cutoff": 400, "resonance": 12, "keytrack": 50}}],
        mods, routes,
        [("Morph", 0.0), ("Tone", 0.5), ("Edge", 0.2), ("Attack", 0.0), ("Chorus", 0.1)],
        [{"id": "chorus1", "kind": "chorus", "params": {"mode": "chorus", "rate": 0.8, "depth": 40, "delay": 9,
                                                         "mix": 0}},
         *ending(width={"stereoize": 25, "high_width": 110})],
    )


# ---------------------------------------------------------------------------------------------------------------
# 4. Bent bass with edge: a saw and a sub, the edge saturated above the lows and kept under the singer's presence.
# ---------------------------------------------------------------------------------------------------------------
def bent_bass():
    mods = [adsr("env1", 2, 500, 80, 90, 40),
            adsr("env2", 0, 260, 0, 120)]
    routes = [
        route("env2", "filter1.cutoff", depth("filter1.cutoff", 380, 380 * 4)),
        route("macro1", "dist1.drive", 60),
        route("macro1", "dist1.mix", 70),
        route("macro2", "osc2.level", 80),
        route("macro3", "env2.decay", -35),
        route("macro3", "env1.sustain", -30),
        route("macro4", "filter1.cutoff", depth("filter1.cutoff", 380, 1520)),
        route("velocity", "filter1.cutoff", depth("filter1.cutoff", 380, 537)),
    ]
    p = patch(
        "Bent Bass", "A bass for bends and scoops: a saw over a sine sub, its edge driven above 140 Hz and darkened "
        "above 2.4 kHz so it sits under a voice.",
        ["bass"],
        {"mode": "legato", "polyphony": 1, "glide": 0, "glide_mode": "legato", "amp_env": "env1"},
        [{"id": "osc1", "kind": "osc", "params": {"wave": "saw", "level": 80, "phase_mode": "reset"}},
         {"id": "osc2", "kind": "osc", "params": {"wave": "sine", "semi": -12, "level": 0, "phase_mode": "reset"}}],
        [{"id": "filter1", "kind": "svf", "params": {"mode": "lp", "cutoff": 380, "resonance": 15, "keytrack": 40}},
         {"id": "dist1", "kind": "dist", "params": {"mode": "soft", "drive": 0, "mix": 0, "keep_lows": 140,
                                                     "tone": 2400}}],
        mods, routes,
        [("Edge", 0.3), ("Sub", 0.5), ("Pluck", 0.3), ("Tone", 0.4)],
        ending(width={"crossover": 120, "high_width": 100}, reverb={"wet": -30, "low_cut": 300},
               delay={"mix": 0, "duck": 15}),
    )
    # Lane BND (ADR-0009 B): the bass proposes an octave of pitch bend, for scoops and drops with the wheel; the
    # plugin takes it on a preset load (the Starters tab) or `enth rpp apply`. No render reads it.
    p["bend_range"] = 12
    return p


# ---------------------------------------------------------------------------------------------------------------
# 5. Bell and glass: a `partials` glass over a struck `modal` bell.
# ---------------------------------------------------------------------------------------------------------------
GLASS = ("1 2.32 4.25 6.63 9.38", "0 -4 -9 -14 -20", "6s 3.5s 2s 1.2s 800ms")
BELL = "0.5 1 1.2 1.5 2 2.5 3 4"           # a tuned bell's hum, prime, tierce, quint, nominal and above
BELL_L = "-6 0 -3 -6 -4 -10 -12 -15"
BELL_D = "6s 4s 3s 2.5s 2s 1.4s 1s 700ms"


def lists(prefix_r, prefix_l, prefix_d, ratios, lv, dec):
    out = {}
    def t(v):
        if v in ("hold", "inf"):
            return 60000.0
        return float(v[:-2]) if v.endswith("ms") else float(v[:-1]) * 1000
    for i, v in enumerate(ratios.split(), 1):
        out[f"r{i}"] = float(v)
    vals = lv.split()
    for i in range(1, 17):
        out[f"l{i}"] = float(vals[i - 1]) if i <= len(vals) else -60.0
    for i, v in enumerate(dec.split(), 1):
        out[f"d{i}"] = t(v)
    return out


def bell_glass():
    pa = {"phase_mode": "reset", "level": 55, "detune": 3, "seed": 3}
    pa.update(lists("r", "l", "d", *GLASS))
    mo = {"strike": 3, "gain": -18, "mix": 60, "structure": 0, "brightness": 50, "damping": 0, "position": 10,
          "keytrack": 100, "semi": 0}
    mo.update(lists("r", "l", "d", BELL, BELL_L, BELL_D))
    mods = [adsr("env1", 0, 9000, 0, 2500, 60),
            adsr("env2", 0, 18, 0, 18)]
    routes = [
        route("env2", "noise1.level", 100),
        route("macro1", "filter1.cutoff", depth("filter1.cutoff", 1200, 16000)),
        route("macro1", "modal1.brightness", 40),
        route("velocity", "filter1.cutoff", depth("filter1.cutoff", 1200, 1800)),
        route("macro2", "modal1.damping", 45),
        route("macro2", "env1.decay", -40),
        route("macro3", "modal1.structure", -60),
        route("macro4", "modal1.semi", depth("modal1.semi", 0, -12)),
        # Lane SNG (2026-12-15), after the first listening review ("Pretty glassy metallic decay, sharp top on the
        # high hits."): a second low-pass that follows the key down, an octave per octave played (14 kHz at C4, 7 kHz
        # at C5, 3.5 kHz at C6), so the glass's top partials of the high notes are taken down; at C5 and below it
        # changes little.
        route("key", "filter2.cutoff", -100),
    ]
    return patch(
        "Bell Glass", "A struck bell (modal modes) under a glass of free partials, each partial dying at its own rate.",
        ["bell", "keys"],
        {"mode": "poly", "polyphony": 12, "amp_env": "env1"},
        [{"id": "partials1", "kind": "partials", "params": pa},
         {"id": "noise1", "kind": "noise", "params": {"color": "white", "level": 0}}],
        [{"id": "filter1", "kind": "svf", "params": {"mode": "lp", "cutoff": 1200, "resonance": 0}},
         {"id": "filter2", "kind": "svf", "params": {"mode": "lp", "cutoff": 14000, "resonance": 0}},
         {"id": "modal1", "kind": "modal", "params": mo}],
        mods, routes,
        [("Hardness", 0.5), ("Damping", 0.1), ("Inharmonic", 0.0), ("Size", 0.0)],
        ending(width={"crossover": 200, "stereoize": 35, "high_width": 120},
               reverb={"wet": -14, "decay": 3000, "duck": 3}, delay={"mix": 6}),
    )


# ---------------------------------------------------------------------------------------------------------------
# 6. Mallet: a free-free bar struck by a short noise burst (`modal`); `string` is not built yet.
# ---------------------------------------------------------------------------------------------------------------
# Lane SNG (2026-12-15), after the first listening review ("Hollow bright drops. I would try more wood and less high
# ping."): the upper modes quieter (-5 to -23 dB, were -3 to -12) and shorter (700 to 90 ms, were 1.1 s to 200 ms), the
# fundamental 1.8 s (was 2.2), a higher mode dying sooner (brightness 70, was 100) and a softer strike (the strike's
# low-pass 3 kHz, opening to 8 kHz at full velocity; it was 4 to 12 kHz).
BAR = ("1 2.756 5.404 8.933 13.344", "0 -5 -11 -17 -23", "1.8s 700ms 300ms 150ms 90ms")


def mallet():
    mo = {"strike": 1, "gain": -18, "mix": 100, "structure": 0, "brightness": 70, "damping": 0, "position": 0,
          "keytrack": 100}
    mo.update(lists("r", "l", "d", *BAR))
    mods = [adsr("env1", 0, 0, 100, 600, 60),
            adsr("env2", 0, 4, 0, 4)]
    routes = [
        route("env2", "noise1.level", 100),
        route("velocity", "filter1.cutoff", depth("filter1.cutoff", 3000, 8000)),
        route("macro1", "modal1.position", 70),
        route("macro2", "modal1.damping", 45),
        route("macro3", "modal1.structure", 45),
        route("macro4", "comb1.feedback", 49),
    ]
    return patch(
        "Mallet", "A mallet on a free-free bar: a short noise strike into a bank of the bar's modes, over a tuned "
        "resonator tube.",
        ["pluck", "keys"],
        {"mode": "poly", "polyphony": 12, "amp_env": "env1"},
        [{"id": "noise1", "kind": "noise", "params": {"color": "white", "level": 0}}],
        [{"id": "filter1", "kind": "svf", "params": {"mode": "lp", "cutoff": 3000, "resonance": 0}},
         {"id": "modal1", "kind": "modal", "params": mo},
         {"id": "comb1", "kind": "comb", "params": {"feedback": 0, "damping": 3000, "mix": 50, "keytrack": 100}}],
        mods, routes,
        [("Position", 0.2), ("Damping", 0.1), ("Stiffness", 0.0), ("Body", 0.5)],
        ending(width={"crossover": 160, "stereoize": 25}, reverb={"wet": -17}, delay={"mix": 8}),
    )


# ---------------------------------------------------------------------------------------------------------------
# 7. Plucked string: lane STR's hidden `string` (an extended Karplus-Strong loop) plucked by a noise burst, through
#    a `modal` body of fixed low modes.
# ---------------------------------------------------------------------------------------------------------------
BODY = ("0.76 1.53 1.91 3.06 4.2", "0 -3 -2 -6 -9", "120ms 90ms 80ms 60ms 45ms")  # ~100, 200, 250, 400, 550 Hz


def plucked_string():
    st = {"strike": 4, "decay": 3000, "damping": 30, "position": 10, "excite": 3000, "gain": 0, "stiffness": 25}
    mo = {"strike": 10000, "gain": -30, "mix": 0, "structure": 0, "brightness": 50, "damping": 0, "position": 0,
          "keytrack": 0, "semi": -12}
    mo.update(lists("r", "l", "d", *BODY))
    mods = [adsr("env1", 0, 0, 100, 900, 60),
            adsr("env2", 0, 8, 0, 0)]
    routes = [
        route("env2", "noise1.level", 25),
        route("velocity", "string1.excite", depth("string1.excite", 3000, 9000)),
        route("macro1", "string1.position", 40),
        route("macro2", "string1.damping", 70),
        route("macro3", "string1.stiffness", 60),
        route("macro4", "modal1.mix", 60),
    ]
    return patch(
        "Plucked String", "A plucked string (the hidden `string`, an extended Karplus-Strong loop) taking the first 4 ms "
        "of a saw and a short noise burst as its pick, with a body of fixed low resonances to blend in.",
        ["pluck", "guitar"],
        {"mode": "poly", "polyphony": 8, "amp_env": "env1"},
        [{"id": "osc1", "kind": "osc", "params": {"wave": "saw", "level": 100, "phase_mode": "reset"}},
         {"id": "noise1", "kind": "noise", "params": {"color": "white", "level": 0}}],
        [{"id": "string1", "kind": "string", "params": st},
         {"id": "modal1", "kind": "modal", "params": mo}],
        mods, routes,
        [("Position", 0.2), ("Damping", 0.2), ("Stiffness", 0.0), ("Body", 0.3)],
        ending(width={"crossover": 160, "stereoize": 30}, reverb={"wet": -18}, delay={"mix": 8}),
    )


PATCHES = {"sung-lead": sung_lead, "choir-pad": choir_pad, "morph-lead": morph_lead, "bent-bass": bent_bass,
           "bell-glass": bell_glass, "mallet": mallet, "plucked-string": plucked_string}


# master.level (dB) per patch: each patch's reference phrase (measure/ref.py) at -23 LUFS (measure/level_match.py).
LEVELS = {"sung-lead": -8.2, "choir-pad": -13.1, "morph-lead": -8.9, "bent-bass": -8.4, "bell-glass": -11.0, "mallet": 0.7, "plucked-string": 0.0}


def main():
    names = sys.argv[1:] or list(PATCHES)
    for n in names:
        p = PATCHES[n]()
        p["master"]["level"] = LEVELS[n]
        with open(os.path.join(OUT, f"{n}.patch.json"), "w") as f:
            json.dump(p, f, indent=1)
            f.write("\n")
        print(n)


if __name__ == "__main__":
    main()
