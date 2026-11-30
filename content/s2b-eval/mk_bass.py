#!/usr/bin/env python3
"""content/s2b-eval/mk_bass.py: how the bass held-out set's patch files were written (lane EVD, 2026-11-30).

The files in bass/ are the frozen targets (hashes.txt pins them); this script is their record and is not run again.
Thirty base recipes, three for each of report 04's ten bass families (the S2 research session's report 04, section 1),
written from that report's descriptions with recipes other than the ten sketches, the four S2a create templates and lane
TPL's eight hold-out patches. Nothing was run through create, scored or listened to; each file was validated and
rendered once to see that it is audible (sets.toml records the check).

Every base is written "wet": with a distortion, an OTT, or both. Its "dry" twin is the same patch with every `dist` and
`ott` module removed, and every route into one (check.py re-derives each dry file from its wet one).

    python3 content/s2b-eval/mk_bass.py OUT_DIR     # writes <stem>-wet.patch.json and <stem>-dry.patch.json
"""
from __future__ import annotations

import copy
import json
import math
import os
import sys

FAMILIES = ["sub", "wobble", "reese", "growl", "metal", "riddim", "vowel", "screech", "foghorn", "neuro"]


def gen(mid, kind, **p):
    return {"id": mid, "kind": kind, "params": p}


def route(src, dst, depth):
    return {"src": src, "dst": dst, "depth": round(depth, 3)}


def env(mid, a, d, s, r):
    return gen(mid, "adsr", attack=a, decay=d, sustain=s, release=r)


def lfo(mid, shape, beats=None, rate=None, **p):
    if beats is not None:
        return gen(mid, "lfo", shape=shape, sync=True, beats=beats, **p)
    return gen(mid, "lfo", shape=shape, rate=rate, **p)


def mseg(mid, beats, pts, mode="loop", **p):
    q = {"mode": mode, "sync": True, "beats": beats, "points": len(pts)}
    for i, (t, lv, c) in enumerate(pts, start=1):
        q[f"time{i}"], q[f"level{i}"], q[f"curve{i}"] = t, lv, c
    q.update(p)
    return gen(mid, "mseg", **q)


def octs(o):  # a cutoff route's depth for o octaves (the range 20 Hz to 20 kHz is log2(1000) octaves)
    return 100.0 * o / math.log2(1000.0)


def semis(st):  # a semi route's depth for st semitones (the range is 96)
    return 100.0 * st / 96.0


MONO = {"mode": "mono", "polyphony": 1, "amp_env": "env1"}


def legato(glide):
    return {"mode": "legato", "polyphony": 1, "glide": glide, "amp_env": "env1"}


def patch(name, desc, family, voice, gens, vfx, mods, fx, routes, master=-6):
    d = {"schema": 1, "meta": {"name": name, "description": desc, "tags": ["bass", "s2b-eval", family]}, "voice": voice,
         "master": {"level": master}, "generators": gens}
    if vfx:
        d["voice_fx"] = vfx
    d["modulators"] = mods
    if fx:
        d["fx"] = fx
    if routes:
        d["routes"] = routes
    return d


B: dict[str, dict] = {}

# ---- 1 sub -------------------------------------------------------------------------------------------------------
B["sub-tri-soft"] = patch("Sub: filtered triangle", "A triangle through a 200 Hz low-pass with a slow attack; wet: soft saturation with a dark tone.", "sub", MONO,
    [gen("osc1", "osc", wave="triangle")],
    [gen("filter1", "svf", mode="lp", cutoff=200, resonance=5), gen("dist1", "dist", mode="soft", drive=5, tone=900)],
    [env("env1", 12, 0, 100, 90)], None, [])
B["sub-808-drop"] = patch("Sub: 808 with a pitch drop", "A sine whose pitch falls an octave in 60 ms, on a 1.2 s decay; wet: hard clipping at 6 dB and OTT 20 %.", "sub", MONO,
    [gen("osc1", "osc", wave="sine", phase_mode="reset")],
    [gen("dist1", "dist", mode="hard", drive=6)],
    [env("env1", 0, 1200, 25, 200), env("env2", 0, 60, 0, 0)],
    [gen("ott1", "ott", depth=20)], [route("env2", "osc1.semi", semis(12))])
B["sub-octave-pump"] = patch("Sub: two sines with a quarter pump", "A sine and a quieter sine an octave up, the level pumped by a quarter-note falling saw; wet: OTT 30 %.", "sub", legato(80),
    [gen("osc1", "osc", wave="sine"), gen("osc2", "osc", wave="sine", semi=12, level=30)],
    [gen("filter1", "svf", mode="lp", cutoff=320)],
    [env("env1", 4, 0, 100, 60), lfo("lfo1", "saw_down", "quarter", polarity="unipolar", phase_mode="reset")],
    [gen("ott1", "ott", depth=30)], [route("lfo1", "osc1.level", -45), route("lfo1", "osc2.level", -45)])

# ---- 2 wobble ----------------------------------------------------------------------------------------------------
B["wobble-triplet-square"] = patch("Wobble: quarter-triplet squares", "Two squares an octave apart through a resonant low-pass opened four octaves by a quarter-triplet sine; wet: asymmetric distortion and OTT 35 %.", "wobble", MONO,
    [gen("osc1", "osc", wave="pulse", pw=50), gen("osc2", "osc", wave="pulse", pw=50, semi=-12, level=80)],
    [gen("filter1", "svf", mode="lp", cutoff=180, resonance=50), gen("dist1", "dist", mode="asymmetric", drive=10)],
    [env("env1", 2, 0, 100, 50), lfo("lfo1", "sine", "quarter_triplet", polarity="unipolar", phase_mode="reset", phase=270)],
    [gen("ott1", "ott", depth=35)], [route("lfo1", "filter1.cutoff", octs(4))], master=-12)
B["wobble-sixteenth-ladder"] = patch("Wobble: sixteenth saw on a ladder", "A saw through a 24 dB ladder closed by a sixteenth-note falling saw; wet: soft distortion at 12 dB.", "wobble", MONO,
    [gen("osc1", "osc", wave="saw")],
    [gen("ladder1", "ladder", mode="lp24", cutoff=140, resonance=35), gen("dist1", "dist", mode="soft", drive=12)],
    [env("env1", 1, 0, 100, 40), lfo("lfo1", "saw_down", "sixteenth", polarity="unipolar", phase_mode="reset")],
    None, [route("lfo1", "ladder1.cutoff", octs(4.5))])
B["wobble-volume-eighth"] = patch("Wobble: an eighth-note volume wobble", "A saw and a pulse with a slight pitch drift, the level wobbled by an eighth-note triangle and the low-pass moving an octave with it; wet: OTT 50 %.", "wobble", legato(30),
    [gen("osc1", "osc", wave="saw"), gen("osc2", "osc", wave="pulse", pw=35, fine=-9)],
    [gen("filter1", "svf", mode="lp", cutoff=700, resonance=20)],
    [env("env1", 3, 0, 100, 70), lfo("lfo1", "triangle", "eighth", polarity="unipolar", phase_mode="reset"), lfo("lfo2", "sine", rate=5.5)],
    [gen("ott1", "ott", depth=50)],
    [route("lfo1", "osc1.level", -80), route("lfo1", "osc2.level", -80), route("lfo1", "filter1.cutoff", -octs(1)), route("lfo2", "osc1.semi", semis(0.12))])

# ---- 3 reese -----------------------------------------------------------------------------------------------------
B["reese-27"] = patch("Reese: two saws 27 cents apart", "Two saws 27 cents either side of the note, mono, through a 500 Hz low-pass; wet: soft distortion that spares the lows.", "reese", legato(90),
    [gen("osc1", "osc", wave="saw", fine=27), gen("osc2", "osc", wave="saw", fine=-27)],
    [gen("filter1", "svf", mode="lp", cutoff=500, resonance=12), gen("dist1", "dist", mode="soft", drive=6, keep_lows=100)],
    [env("env1", 6, 0, 100, 140)], None, [])
B["reese-pulse-notch"] = patch("Reese: pulses under a drifting notch", "Two narrow pulses 40 cents apart and a quiet saw an octave up, a notch drifting on a 0.3 Hz sine; wet: hard distortion at 8 dB and OTT 40 %.", "reese", legato(200),
    [gen("osc1", "osc", wave="pulse", pw=35, fine=20), gen("osc2", "osc", wave="pulse", pw=35, fine=-20), gen("osc3", "osc", wave="saw", semi=12, level=25)],
    [gen("filter1", "svf", mode="notch", cutoff=900, resonance=40), gen("dist1", "dist", mode="hard", drive=8, keep_lows=90)],
    [env("env1", 8, 0, 100, 160), lfo("lfo1", "sine", rate=0.3)],
    [gen("ott1", "ott", depth=40)], [route("lfo1", "filter1.cutoff", octs(1.5))], master=-10)
B["reese-unison-seven"] = patch("Reese: a seven-voice wavetable", "A seven-voice wavetable saw, 35 cents wide, through a 12 dB ladder at 800 Hz with an ensemble chorus; wet: OTT 25 %.", "reese", legato(120),
    [gen("wt1", "wt", table="basic", position=100, unison=7, detune=35)],
    [gen("ladder1", "ladder", mode="lp12", cutoff=800, resonance=15)],
    [env("env1", 5, 0, 100, 150)],
    [gen("chorus1", "chorus", mode="ensemble", mix=30), gen("ott1", "ott", depth=25)], [])

# ---- 4 growl -----------------------------------------------------------------------------------------------------
B["growl-formant-table"] = patch("Growl: a squeezed formant table", "The formant wavetable, squeezed, its position and warp moved by a dotted-eighth triangle, through a band-pass and a formant filter; wet: asymmetric distortion and OTT 60 %.", "growl", legato(25),
    [gen("wt1", "wt", table="formant", position=35, warp="squeeze", warp_amount=20)],
    [gen("filter1", "svf", mode="bp", cutoff=700, resonance=25), gen("formant1", "formant", f1=363, f2=1400, mix=50), gen("dist1", "dist", mode="asymmetric", drive=14)],
    [env("env1", 2, 0, 100, 60), lfo("lfo1", "triangle", "eighth_dotted", phase_mode="reset")],
    [gen("ott1", "ott", depth=60)], [route("lfo1", "wt1.position", 35), route("lfo1", "wt1.warp_amount", 20), route("lfo1", "filter1.cutoff", octs(1))], master=0)
B["growl-saw-bandpass"] = patch("Growl: a saw in a moving band-pass", "A saw through a band-pass near 1 kHz drawn up and down by a quarter-note shape; wet: downsampling at half mix and OTT 100 %.", "growl", legato(20),
    [gen("osc1", "osc", wave="saw")],
    [gen("filter1", "svf", mode="bp", cutoff=600, resonance=45), gen("dist1", "dist", mode="downsample", rate=9000, mix=50)],
    [env("env1", 2, 0, 100, 60), mseg("mseg1", "quarter", [(0, 10, 30), (30, 100, -40), (65, 35, 0), (100, 10, 0)], polarity="unipolar")],
    [gen("ott1", "ott", depth=100)], [route("mseg1", "filter1.cutoff", octs(2))], master=0)
B["growl-fm-triangle"] = patch("Growl: a triangle modulating a sine", "A sine carrier phase-modulated by a silent triangle 7 cents off the same pitch, the index swept by an eighth-note sine; wet: soft distortion at 15 dB.", "growl", MONO,
    [gen("wt1", "wt", table="basic", position=0, pm_index=1.5), gen("osc2", "osc", wave="triangle", fine=7, level=0)],
    [gen("filter1", "svf", mode="hp", cutoff=90), gen("dist1", "dist", mode="soft", drive=15)],
    [env("env1", 2, 0, 100, 70), lfo("lfo1", "sine", "eighth", polarity="unipolar", phase_mode="reset")],
    None, [route("osc2", "wt1.pm", 100), route("lfo1", "wt1.pm_index", 45)])

# ---- 5 metallic FM -----------------------------------------------------------------------------------------------
B["metal-ratio-clang"] = patch("Metal: a 3.5 ratio", "A sine carrier phase-modulated at a ratio near 3.5, the index stepped by a looping sixteenth-note shape; wet: 10-bit crushing at 40 %.", "metal", MONO,
    [gen("wt1", "wt", table="basic", position=0, pm_index=3), gen("osc2", "osc", wave="sine", semi=21.69, level=0)],
    [gen("dist1", "dist", mode="bitcrush", bits=10, mix=40)],
    [env("env1", 1, 0, 100, 50), mseg("mseg1", "sixteenth", [(0, 100, -50), (60, 20, 0), (100, 100, 0)], polarity="unipolar")],
    None, [route("osc2", "wt1.pm", 100), route("mseg1", "wt1.pm_index", 40)])
B["metal-table-saw"] = patch("Metal: the metal table on a falling saw", "The metal wavetable with feedback, its position pulled down by a sixteenth-note saw, above a 150 Hz high-pass; wet: hard distortion at 10 dB and OTT 40 %.", "metal", MONO,
    [gen("wt1", "wt", table="metal", position=60, feedback=50)],
    [gen("filter1", "svf", mode="hp", cutoff=150), gen("dist1", "dist", mode="hard", drive=10)],
    [env("env1", 1, 0, 100, 40), lfo("lfo1", "saw_down", "sixteenth", polarity="unipolar", phase_mode="reset")],
    [gen("ott1", "ott", depth=40)], [route("lfo1", "wt1.position", -50)])
B["metal-comb-fifth"] = patch("Metal: feedback into a comb a fifth up", "The octave-FM wavetable with heavy feedback into a comb a fifth above the note, the index falling on a 300 ms envelope; wet: OTT 60 %.", "metal", legato(15),
    [gen("wt1", "wt", table="fm_octave", position=50, feedback=70, pm_index=2)],
    [gen("comb1", "comb", semi=7, feedback=80, damping=7000, mix=60)],
    [env("env1", 0, 500, 80, 120), env("env2", 0, 300, 10, 100)],
    [gen("ott1", "ott", depth=60)], [route("env2", "wt1.position", 40)])

# ---- 6 riddim ----------------------------------------------------------------------------------------------------
B["riddim-bark-flanger"] = patch("Riddim: an eighth-note bark through a flanger", "A saw and a narrow pulse chopped by an eighth-note bark shape, through a flanger; wet: hard distortion at 12 dB.", "riddim", MONO,
    [gen("osc1", "osc", wave="saw"), gen("osc2", "osc", wave="pulse", pw=25, semi=12, level=70)],
    [gen("filter1", "svf", mode="lp", cutoff=2200, resonance=20), gen("dist1", "dist", mode="hard", drive=12, keep_lows=80)],
    [env("env1", 1, 0, 100, 30), mseg("mseg1", "eighth", [(0, 100, 0), (55, 60, 40), (70, 0, 0), (100, 0, 0)], polarity="unipolar")],
    [gen("chorus1", "chorus", mode="flanger", rate=0.25, feedback=60, mix=50)],
    [route("mseg1", "osc1.level", 100), route("mseg1", "osc2.level", 100)])
B["riddim-phaser-triplet"] = patch("Riddim: a square through four all-pass stages", "A square whose low-pass is closed by an eighth-triplet falling saw, through a four-stage phaser with strong feedback; wet: OTT 80 %.", "riddim", MONO,
    [gen("osc1", "osc", wave="pulse", pw=50)],
    [gen("filter1", "svf", mode="lp", cutoff=300, resonance=30, drive=6)],
    [env("env1", 1, 0, 100, 30), lfo("lfo1", "saw_down", "eighth_triplet", polarity="unipolar", phase_mode="reset")],
    [gen("phaser1", "phaser", stages=4, rate=0.15, feedback=75, center=800, mix=60), gen("ott1", "ott", depth=80)], [route("lfo1", "filter1.cutoff", octs(3.5))])
B["riddim-comb-wonk"] = patch("Riddim: a wonky comb", "A square into a comb a fifth up with negative feedback, the comb bent two semitones by a quarter-note triangle and the level gated in quarter triplets; wet: asymmetric distortion and OTT 50 %.", "riddim", MONO,
    [gen("osc1", "osc", wave="pulse", pw=50), gen("osc2", "osc", wave="sine", semi=-12, level=60)],
    [gen("comb1", "comb", semi=7, feedback=-70, damping=5000, mix=55), gen("dist1", "dist", mode="asymmetric", drive=14, keep_lows=90)],
    [env("env1", 1, 0, 100, 30), lfo("lfo1", "triangle", "quarter", phase_mode="reset"), lfo("lfo2", "square", "quarter_triplet", polarity="unipolar", phase_mode="reset")],
    [gen("ott1", "ott", depth=50)], [route("lfo1", "comb1.semi", semis(2)), route("lfo2", "osc1.level", -100)])

# ---- 7 yoi and vowel ---------------------------------------------------------------------------------------------
B["vowel-yoy-downsample"] = patch("Vowel: the resonant low-pass and downsampler", "A saw through a 300 Hz low-pass at 50 % resonance that a half-note sine opens two octaves; wet: a downsampler at half mix whose rate the same sine moves.", "vowel", legato(40),
    [gen("osc1", "osc", wave="saw")],
    [gen("filter1", "svf", mode="lp", cutoff=300, resonance=50), gen("dist1", "dist", mode="downsample", rate=8000, mix=50)],
    [env("env1", 3, 0, 100, 80), lfo("lfo1", "sine", "half", polarity="unipolar", phase_mode="reset")],
    None, [route("lfo1", "filter1.cutoff", octs(2)), route("lfo1", "dist1.rate", 20)])
B["vowel-a-to-o"] = patch("Vowel: a to o", "A saw and a narrow pulse through a formant filter that glides from a to o over a half note, once; wet: OTT 50 %.", "vowel", legato(40),
    [gen("osc1", "osc", wave="saw"), gen("osc2", "osc", wave="pulse", pw=30, level=70)],
    [gen("formant1", "formant", f1=850, f2=1610, resonance=65)],
    [env("env1", 3, 0, 100, 80), mseg("mseg1", "half", [(0, 0, 20), (80, 100, 0), (100, 100, 0)], mode="one_shot", polarity="unipolar")],
    [gen("ott1", "ott", depth=50)], [route("mseg1", "formant1.f1", -37), route("mseg1", "formant1.f2", -40)])
B["vowel-ee-oo"] = patch("Vowel: ee to oo and back", "The formant table through a formant filter whose second formant swings between ee and oo on a quarter-note sine; wet: soft distortion and OTT 40 %.", "vowel", legato(30),
    [gen("wt1", "wt", table="formant", position=60)],
    [gen("formant1", "formant", f1=250, f2=1200, resonance=70), gen("dist1", "dist", mode="soft", drive=10)],
    [env("env1", 3, 0, 100, 70), lfo("lfo1", "sine", "quarter", phase_mode="reset")],
    [gen("ott1", "ott", depth=40)], [route("lfo1", "formant1.f2", 30), route("lfo1", "wt1.position", 20)])

# ---- 8 screech and laser -----------------------------------------------------------------------------------------
B["screech-sync-triangle"] = patch("Screech: a synced saw swept by a triangle", "A hard-synced saw whose pitch a quarter-note triangle sweeps over an octave and a half, above a 250 Hz high-pass; wet: hard distortion at 10 dB and OTT 50 %.", "screech", legato(50),
    [gen("osc1", "osc", wave="saw", level=0), gen("osc2", "osc", wave="saw", sync=True, semi=12)],
    [gen("filter1", "svf", mode="hp", cutoff=250), gen("dist1", "dist", mode="hard", drive=10)],
    [env("env1", 2, 0, 100, 90), lfo("lfo1", "triangle", "quarter", polarity="unipolar", phase_mode="reset")],
    [gen("ott1", "ott", depth=50)], [route("lfo1", "osc2.semi", semis(18))])
B["screech-wt-sync-vibrato"] = patch("Screech: a sync-warped table with vibrato", "A wavetable with the sync warp falling on a 180 ms envelope and a 6 Hz vibrato; wet: soft distortion at 8 dB.", "screech", legato(60),
    [gen("wt1", "wt", table="basic", position=100, warp="sync", warp_amount=20)],
    [gen("filter1", "svf", mode="hp", cutoff=180), gen("dist1", "dist", mode="soft", drive=8)],
    [env("env1", 2, 0, 100, 90), env("env2", 0, 180, 15, 100), lfo("lfo1", "sine", rate=6)],
    None, [route("env2", "wt1.warp_amount", 35), route("lfo1", "wt1.semi", semis(0.4))])
B["screech-laser-bass"] = patch("Laser: a two-octave dive into the note", "A saw that dives two octaves in 120 ms and then holds the note, under a 2 kHz low-pass; wet: OTT 40 %.", "screech", MONO,
    [gen("osc1", "osc", wave="saw", phase_mode="reset")],
    [gen("filter1", "svf", mode="lp", cutoff=2000, resonance=15)],
    [env("env1", 0, 0, 100, 60), env("env2", 0, 120, 0, 0)],
    [gen("ott1", "ott", depth=40)], [route("env2", "osc1.semi", semis(24))])

# ---- 9 foghorn ---------------------------------------------------------------------------------------------------
B["foghorn-saw-swell"] = patch("Foghorn: a swelling stack of saws", "A five-voice wavetable saw and a sine an octave down through a 24 dB ladder at 180 Hz that a slow envelope opens and closes, with reverb; wet: soft distortion that spares the lows and OTT 30 %.", "foghorn", MONO,
    [gen("wt1", "wt", table="basic", position=100, unison=5, detune=30), gen("osc2", "osc", wave="sine", semi=-12, level=60)],
    [gen("ladder1", "ladder", mode="lp24", cutoff=180, resonance=20), gen("dist1", "dist", mode="soft", drive=14, keep_lows=150)],
    [env("env1", 10, 0, 100, 400), env("env2", 300, 2500, 0, 400)],
    [gen("ott1", "ott", depth=30), gen("reverb1", "reverb", wet=-14, decay=2000)], [route("env2", "ladder1.cutoff", octs(3))])
B["foghorn-fm-twelfth"] = patch("Foghorn: a modulator a twelfth up", "A sine carrier phase-modulated by a sine an octave and a fifth above, the index and a 12 dB ladder opened by a 1.8 s envelope, widened by an ensemble chorus; wet: asymmetric distortion at 12 dB.", "foghorn", MONO,
    [gen("wt1", "wt", table="basic", position=0, pm_index=1.5), gen("osc2", "osc", wave="sine", semi=19, level=0)],
    [gen("ladder1", "ladder", mode="lp12", cutoff=260, resonance=15), gen("dist1", "dist", mode="asymmetric", drive=12, keep_lows=120)],
    [env("env1", 8, 0, 100, 350), env("env2", 40, 1800, 10, 300)],
    [gen("chorus1", "chorus", mode="ensemble", mix=35)],
    [route("osc2", "wt1.pm", 100), route("env2", "wt1.pm_index", 30), route("env2", "ladder1.cutoff", octs(2.5))])
B["foghorn-brass-pulse"] = patch("Foghorn: a brassy pulse and saw", "A pulse and a saw 12 cents apart through a low-pass at 220 Hz that an 80 ms attack opens three octaves, compressed; wet: OTT 45 %.", "foghorn", MONO,
    [gen("osc1", "osc", wave="pulse", pw=40), gen("osc2", "osc", wave="saw", fine=12)],
    [gen("filter1", "svf", mode="lp", cutoff=220, resonance=20, keytrack=50)],
    [env("env1", 15, 0, 100, 300), env("env2", 80, 1500, 20, 300)],
    [gen("ott1", "ott", depth=45), gen("comp1", "comp", threshold=-22, ratio=4)], [route("env2", "filter1.cutoff", octs(3))], master=-3)

# ---- 10 neuro ----------------------------------------------------------------------------------------------------
B["neuro-notch-phaser"] = patch("Neuro: a warped table and a saw under a moving notch", "The FM wavetable with an asymmetric warp and a saw 45 cents off, a notch swept by a half-note triangle, through a phaser; wet: asymmetric distortion at 16 dB and 70 % mix.", "neuro", legato(140),
    [gen("wt1", "wt", table="fm", position=30, warp="asymmetric", warp_amount=35), gen("osc2", "osc", wave="saw", fine=45, level=70)],
    [gen("filter1", "svf", mode="notch", cutoff=500, resonance=55), gen("dist1", "dist", mode="asymmetric", drive=16, mix=70)],
    [env("env1", 2, 0, 100, 70), lfo("lfo1", "triangle", "half", phase_mode="reset")],
    [gen("phaser1", "phaser", stages=6, rate=0.4, feedback=45, mix=45)],
    [route("lfo1", "filter1.cutoff", octs(2)), route("lfo1", "wt1.position", 30)])
B["neuro-stepped-filters"] = patch("Neuro: stepped notch and band-pass", "The metal wavetable and a narrow pulse an octave down, a notch stepped at random every sixteenth and a ladder band-pass in parallel mix, with chorus; wet: OTT 60 %.", "neuro", legato(100),
    [gen("wt1", "wt", table="metal", position=20), gen("osc2", "osc", wave="pulse", pw=20, semi=-12)],
    [gen("filter1", "svf", mode="notch", cutoff=600, resonance=60), gen("ladder1", "ladder", mode="bp", cutoff=1200, resonance=30, mix=50)],
    [env("env1", 2, 0, 100, 70), lfo("lfo1", "sample_hold", "sixteenth", phase_mode="seeded", seed=7)],
    [gen("chorus1", "chorus", mix=30), gen("ott1", "ott", depth=60)],
    [route("lfo1", "filter1.cutoff", octs(1.5)), route("lfo1", "ladder1.cutoff", -octs(1))])
B["neuro-squeeze-fold"] = patch("Neuro: a squeezed table under phase modulation", "A squeezed wavetable phase-modulated from an octave up, the squeeze rising over a bar while a sixteenth-note sine trembles the index, above a 120 Hz high-pass; wet: a sine fold at half mix and OTT 30 %.", "neuro", legato(120),
    [gen("wt1", "wt", table="basic", position=70, warp="squeeze", warp_amount=10, pm_index=1.2), gen("osc2", "osc", wave="sine", semi=12, level=0)],
    [gen("filter1", "svf", mode="hp", cutoff=120), gen("dist1", "dist", mode="sine_fold", drive=6, mix=50)],
    [env("env1", 2, 0, 100, 70), lfo("lfo1", "saw_up", "bar", polarity="unipolar", phase_mode="reset"), lfo("lfo2", "sine", "sixteenth", phase_mode="reset")],
    [gen("ott1", "ott", depth=30)],
    [route("osc2", "wt1.pm", 100), route("lfo1", "wt1.warp_amount", 30), route("lfo2", "wt1.pm_index", 12)])

WET_KINDS = ("dist", "ott")


def dry_of(wet: dict) -> dict:
    """The dry twin: every dist and ott module removed, with the routes into them."""
    d = copy.deepcopy(wet)
    gone = set()
    for sect in ("voice_fx", "fx"):
        if sect in d:
            gone |= {m["id"] for m in d[sect] if m["kind"] in WET_KINDS}
            d[sect] = [m for m in d[sect] if m["kind"] not in WET_KINDS]
            if not d[sect]:
                del d[sect]
    if "routes" in d:
        d["routes"] = [r for r in d["routes"] if r["dst"].split(".")[0] not in gone]
        if not d["routes"]:
            del d["routes"]
    d["meta"]["name"] += " (dry)"
    d["meta"]["description"] = d["meta"]["description"].split("; wet:")[0] + "."
    d["meta"]["tags"] = d["meta"]["tags"] + ["dry"]
    return d


def treatment(wet: dict) -> str:
    kinds = {m["kind"] for sect in ("voice_fx", "fx") for m in wet.get(sect, [])}
    return "+".join(k for k in WET_KINDS if k in kinds)


def write(path: str, d: dict) -> None:
    with open(path, "w", encoding="utf-8") as f:
        json.dump(d, f, indent=2)
        f.write("\n")


def main() -> int:
    out = sys.argv[1]
    os.makedirs(out, exist_ok=True)
    assert len(B) == 30 and all(sum(v["meta"]["tags"][2] == fam for v in B.values()) == 3 for fam in FAMILIES)
    for stem, wet in B.items():
        assert treatment(wet), stem
        w = copy.deepcopy(wet)
        w["meta"]["tags"] = w["meta"]["tags"] + ["wet"]
        write(os.path.join(out, f"{stem}-wet.patch.json"), w)
        write(os.path.join(out, f"{stem}-dry.patch.json"), dry_of(wet))
    counts = {}
    for wet in B.values():
        counts[treatment(wet)] = counts.get(treatment(wet), 0) + 1
    print(len(B), "bases;", counts)
    return 0


if __name__ == "__main__":
    sys.exit(main())
