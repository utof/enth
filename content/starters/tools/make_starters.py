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


def route(src, dst, d):
    return {"src": src, "dst": dst, "depth": d}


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


def sung_lead():
    rd_lax, rd_tense = 1.7, 0.55
    g = {"rd": rd_lax, "level": 0, "tilt": 6, "breath": 2, "breath_pulse": 60, "flutter": 0, "jitter": 0.5,
         "shimmer": 0.3, "phase_mode": "reset"}
    v = {"f1": U[0], "f2": U[1], "f3": U[2], "structure": "cascade", "bandwidth": "speech", "resonance": 25,
         "consonant_freq": 4500, "consonant_width": 2.5}
    mods = [adsr("env1", 8, 0, 100, 260, 20),
            {"id": "lfo1", "kind": "lfo", "params": {"shape": "sine", "rate": 5.4}},
            # Voicing in over 60 ms after a 25 ms consonant-and-air onset (one shot per phrase: legato notes do not
            # restart it).
            mseg("mseg1", 400, [(0, 0), (6, 0), (21, 100), (100, 100)]),
            mseg("mseg2", 400, [(0, 100), (8, 100), (25, 0), (100, 0)]),
            # The vibrato's amount (lane VIA, ADR-0009): attack and decay 0, so env2 holds its sustain, which the
            # Vibrato macro, the mod wheel and pressure drive together; env2 is the via of the LFO's pitch route.
            adsr("env2", 0, 0, 0, 260)]
    vowel = [route("macro1", f"vocal1.{k}", depth(f"vocal1.{k}", a, b))
             for k, a, b in zip(("f1", "f2", "f3"), U, A)]
    timbre = [route("timbre", r["dst"], round(r["depth"] / 2, 2)) for r in vowel]
    routes = [
        route("mseg1", "glottis1.level", 60),
        route("mseg2", "vocal1.consonant", 10),
        route("mseg2", "vocal1.breath", 14),
        # Vibrato: 5.4 Hz, up to +-60 cents with env2 at full (the Vibrato macro gives 60 % of it, the mod wheel and
        # pressure 40 % each, summed and clamped at 100 %), plus a little of the glottis's own irregular flutter.
        route("lfo1", "glottis1.fine", 30),
        route("macro4", "env2.sustain", 60),
        route("modwheel", "env2.sustain", 40),
        route("pressure", "env2.sustain", 40),
        *vowel,
        route("macro2", "glottis1.breath", 22),
        route("macro2", "vocal1.breath", 3),
        route("macro3", "glottis1.rd", depth("glottis1.rd", rd_lax, rd_tense)),
        route("macro3", "glottis1.level", 25),
        route("macro3", "glottis1.tilt", -15),
        route("macro4", "glottis1.flutter", 30),
        *timbre,
        route("pressure", "glottis1.rd", round(depth("glottis1.rd", rd_lax, rd_tense) / 2, 2)),
        route("pressure", "glottis1.level", 15),
        # Vowels at high notes: F1 a third of an octave higher per octave played and every formant up 2.9 st per
        # octave, so the fundamental does not fall far below F1 (glottis.md, "High notes").
        route("key", "vocal1.f1", 100),
        route("key", "vocal1.shift", 60),
    ]
    out = patch(
        "Sung Lead", "A sung, choir-like lead: a glottal source into a vowel filter, played legato with glide.",
        ["lead", "vocal"],
        {"mode": "legato", "polyphony": 1, "glide": 70, "glide_mode": "legato", "amp_env": "env1"},
        [{"id": "glottis1", "kind": "glottis", "params": g}],
        [{"id": "vocal1", "kind": "vocal", "params": v}],
        mods, routes,
        [("Vowel", 0.5), ("Breath", 0.2), ("Effort", 0.4), ("Vibrato", 0.3)],
        ending(width={"stereoize": 20, "high_width": 110}, reverb={"wet": -16}),
    )
    for r in out["routes"]:
        if r["src"] == "lfo1" and r["dst"] == "glottis1.fine":
            r["via"] = "env2"
    return out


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
        {"mode": "legato", "polyphony": 1, "glide": 45, "glide_mode": "legato", "amp_env": "env1"},
        [{"id": "spectrum1", "kind": "spectrum", "params": sp}],
        [{"id": "filter1", "kind": "svf", "params": {"mode": "lp", "cutoff": 400, "resonance": 12, "keytrack": 50}}],
        mods, routes,
        [("Morph", 0.0), ("Tone", 0.5), ("Edge", 0.2), ("Attack", 0.0), ("Chorus", 0.3)],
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
    return patch(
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
    ]
    return patch(
        "Bell Glass", "A struck bell (modal modes) under a glass of free partials, each partial dying at its own rate.",
        ["bell", "keys"],
        {"mode": "poly", "polyphony": 12, "amp_env": "env1"},
        [{"id": "partials1", "kind": "partials", "params": pa},
         {"id": "noise1", "kind": "noise", "params": {"color": "white", "level": 0}}],
        [{"id": "filter1", "kind": "svf", "params": {"mode": "lp", "cutoff": 1200, "resonance": 0}},
         {"id": "modal1", "kind": "modal", "params": mo}],
        mods, routes,
        [("Hardness", 0.5), ("Damping", 0.1), ("Inharmonic", 0.0), ("Size", 0.0)],
        ending(width={"crossover": 200, "stereoize": 35, "high_width": 120},
               reverb={"wet": -14, "decay": 3000, "duck": 3}, delay={"mix": 6}),
    )


# ---------------------------------------------------------------------------------------------------------------
# 6. Mallet: a free-free bar struck by a short noise burst (`modal`); `string` is not built yet.
# ---------------------------------------------------------------------------------------------------------------
BAR = ("1 2.756 5.404 8.933 13.344", "0 -3 -6 -9 -12", "2.2s 1.1s 600ms 320ms 200ms")


def mallet():
    mo = {"strike": 1, "gain": -18, "mix": 100, "structure": 0, "brightness": 100, "damping": 0, "position": 0,
          "keytrack": 100}
    mo.update(lists("r", "l", "d", *BAR))
    mods = [adsr("env1", 0, 0, 100, 600, 60),
            adsr("env2", 0, 4, 0, 4)]
    routes = [
        route("env2", "noise1.level", 100),
        route("velocity", "filter1.cutoff", depth("filter1.cutoff", 4000, 12000)),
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
        [{"id": "filter1", "kind": "svf", "params": {"mode": "lp", "cutoff": 4000, "resonance": 0}},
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
LEVELS = {"sung-lead": -9.3, "choir-pad": -13.1, "morph-lead": -8.4, "bent-bass": -8.4, "bell-glass": -11.2, "mallet": 0.4, "plucked-string": 0.0}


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
