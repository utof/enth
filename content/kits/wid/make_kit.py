"""Write lane WID's comparison kits (2026-12-14): python3 make_kit.py (no dependencies).

Writes the five patches and two performances of this folder, byte for byte the committed files (compact JSON, one
line each; lane WID wrote them by hand, lane FIX put them in this script on 2026-12-15). Nothing here is audio: the
sounds are a unison saw pad and a saw phrase, played by the engine.

- Width: `width-before`, a seven-copy unison wavetable saw at full spread (the way to widen a pad without the hidden
  `width`); `width-after`, the same through `width` at its defaults. Performance `pad.perf.json`: C1, C2 and a C3
  triad held 2 s.
- Reverb: `reverb-before`, a reset-phase saw with a 30 ms release through the plain `reverb` at its defaults;
  `reverb-after`, the same through `reverb_send` at its defaults; `reverb-after-bloom`, the send with the wet at
  -1 dB, a 12 dB duck and a 150 ms release. Performance `phrase.perf.json`: two phrases of four 0.2 s notes, a
  second of silence after each.
"""
import json, os

HERE = os.path.dirname(os.path.abspath(__file__))

PAD_VOICE = {"position": 67, "unison": 7, "detune": 25, "spread": 100, "phase_mode": "seeded", "level": 50}
PAD_ENV = {"attack": 20, "decay": 0, "sustain": 100, "release": 300}
SAW = {"wave": "saw", "phase_mode": "reset"}


def patch(name, description, generators, env, fx=None):
    p = {"schema": 1, "engine": "0.2.0", "meta": {"name": name, "description": description, "tags": ["kit", "wid"]},
         "voice": {"amp_env": "env1", "polyphony": 8}, "master": {"level": -6}, "generators": generators,
         "modulators": [{"id": "env1", "kind": "adsr", "params": env}]}
    if fx is not None:
        p["fx"] = fx
    return p


def pad(name, description, fx=None):
    return patch(name, description, [{"id": "wt1", "kind": "wt", "params": dict(PAD_VOICE)}], dict(PAD_ENV), fx)


def saw(name, description, fx):
    return patch(name, description, [{"id": "osc1", "kind": "osc", "params": dict(SAW)}], {"release": 30}, fx)


PATCHES = {
    "width-before": pad(
        "Width kit: before",
        "Lane WID comparison kit, BEFORE: a seven-copy unison wavetable saw at full spread (today's way to widen a "
        "pad), no width stage. Play pad.perf.json (C1, C2 and a C3 triad)."),
    "width-after": pad(
        "Width kit: after",
        "Lane WID comparison kit, AFTER: the BEFORE pad through width at its defaults (crossover 120 Hz, low width "
        "0 %, high width 100 %): the bass mono, the highs as they were, the mono fold-down unchanged. Play "
        "pad.perf.json.",
        [{"id": "width1", "kind": "width"}]),
    "reverb-before": saw(
        "Reverb kit: before",
        "Lane WID comparison kit, BEFORE: a reset-phase saw with a short release through the plain reverb at its "
        "defaults. Play phrase.perf.json (two phrases of four notes, a second of silence after each).",
        [{"id": "reverb1", "kind": "reverb"}]),
    "reverb-after": saw(
        "Reverb kit: after",
        "Lane WID comparison kit, AFTER: the same saw through reverb_send at its defaults (the reverb's defaults, "
        "30 ms pre-delay, the tail ducked 9 dB by the dry sound, 300 ms release). Play phrase.perf.json.",
        [{"id": "reverb_send1", "kind": "reverb_send"}]),
    "reverb-after-bloom": saw(
        "Reverb kit: after, bloom",
        "Lane WID comparison kit, AFTER (a second setting): reverb_send with the wet raised to -1 dB, a 12 dB duck "
        "and a 150 ms release, so the gaps keep the plain reverb's level while the notes stay clear. Play "
        "phrase.perf.json.",
        [{"id": "reverb_send1", "kind": "reverb_send", "params": {"wet": -1, "duck": 12, "duck_release": 150}}]),
}


def note(n, vel, on, off):
    return {"note": n, "vel": vel, "on_s": on, "off_s": off}


PERFS = {
    # C1 and C2 at velocity 110, a C3 triad 50 ms later at 100, all held to 2 s, a 3 s clip.
    "pad": {"schema": "enth.perf/1", "notes": [note("C1", 110, 0, 2), note("C2", 110, 0, 2), note("C3", 100, 0.05, 2),
                                               note("E3", 100, 0.05, 2), note("G3", 100, 0.05, 2)], "dur_s": 3},
    # C3 E3 G3 C4, 0.2 s each a quarter second apart, twice (at 0 and 2 s), a 4 s clip.
    "phrase": {"schema": "enth.perf/1", "notes": [note(n, 100, on, off) for n, on, off in (
        ("C3", 0, 0.2), ("E3", 0.25, 0.45), ("G3", 0.5, 0.7), ("C4", 0.75, 0.95),
        ("C3", 2, 2.2), ("E3", 2.25, 2.45), ("G3", 2.5, 2.7), ("C4", 2.75, 2.95))], "dur_s": 4},
}


def dump(path, value):
    with open(path, "w") as f:
        f.write(json.dumps(value, separators=(",", ":"), ensure_ascii=False) + "\n")


def main():
    for name, p in PATCHES.items():
        dump(os.path.join(HERE, name + ".patch.json"), p)
    for name, p in PERFS.items():
        dump(os.path.join(HERE, name + ".perf.json"), p)
    print(f"wrote {len(PATCHES)} patches and {len(PERFS)} performances to {HERE}")


if __name__ == "__main__":
    main()
