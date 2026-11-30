"""Lane DPL: shared pieces of the polish tests (docs/s2b-polish.md).

The pure tests need torch (``uv run --group train``) and are skipped without it. The engine tests also need a
release build of the ``enth`` CLI, named by ``ENTH_BIN``; they are skipped without one, so ``ml/``'s suite stays
runnable with no Rust build.
"""

from __future__ import annotations

import importlib.util
import os
import shutil
import unittest

HAVE_TORCH = importlib.util.find_spec("torch") is not None and importlib.util.find_spec("numpy") is not None
needs_torch = unittest.skipUnless(HAVE_TORCH, "torch and numpy are not installed (uv run --group train)")


def enth_binary() -> str | None:
    path = os.environ.get("ENTH_BIN")
    if path and (os.path.isfile(path) or shutil.which(path)):
        return path
    return None


needs_engine = unittest.skipUnless(
    HAVE_TORCH and enth_binary() is not None, "needs torch and ENTH_BIN (a release build of the enth CLI)"
)


def starter_patch() -> dict:
    """A small patch inside the twin's scope: two saws and noise into a low-pass, an envelope on the cutoff."""

    def osc(i: int, wave: str, level: float, semi: float = 0.0, fine: float = 0.0) -> dict:
        return {
            "id": f"osc{i}",
            "kind": "osc",
            "params": {
                "wave": wave, "semi": semi, "fine": fine, "level": level, "pw": 50.0, "sync": False,
                "table": "basic", "position": 0.0, "phase_mode": "free", "phase": 0.0, "seed": 0.0,
            },
        }

    def adsr(i: int, a: float, d: float, s: float, r: float) -> dict:
        return {"id": f"env{i}", "kind": "adsr", "params": {"attack": a, "decay": d, "sustain": s, "release": r, "velocity": 0.0}}

    return {
        "schema": 1,
        "engine": "0.4.0",
        "meta": {"name": "polish test", "description": "", "tags": []},
        "voice": {"mode": "poly", "polyphony": 8.0, "glide": 0.0, "glide_mode": "always", "pan": 0.0, "amp_env": "env1"},
        "master": {"level": -3.0},
        "generators": [
            osc(1, "saw", 100.0),
            osc(2, "pulse", 60.0, 0.0, 7.0),
            {"id": "noise1", "kind": "noise", "params": {"color": "white", "level": 15.0}},
        ],
        "voice_fx": [
            {"id": "filter1", "kind": "svf", "params": {"mode": "lp", "cutoff": 900.0, "resonance": 35.0, "keytrack": 50.0, "drive": 6.0}}
        ],
        "fx": [],
        "modulators": [
            adsr(1, 12.0, 250.0, 60.0, 300.0),
            adsr(2, 2.0, 400.0, 20.0, 500.0),
            {
                "id": "lfo1",
                "kind": "lfo",
                "params": {
                    "shape": "sine", "rate": 5.0, "polarity": "bipolar", "scope": "voice", "phase_mode": "reset",
                    "phase": 0.0, "seed": 0.0, "sync": False, "beats": "quarter", "one_shot": False,
                },
            },
        ],
        "routes": [
            {"src": "env2", "dst": "filter1.cutoff", "depth": 30.0},
            {"src": "lfo1", "dst": "filter1.cutoff", "depth": 6.0},
            {"src": "velocity", "dst": "osc2.level", "depth": 20.0},
        ],
        "macros": [{"value": 0.0} for _ in range(8)],
        "slots": {},
    }


PERF = {"schema": "enth.perf/1", "notes": [{"note": "A2", "vel": 96, "on_s": 0.01, "off_s": 0.7}], "dur_s": 1.2}
