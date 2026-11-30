"""The targets and finalists of the measurement: dev targets, their uploads, and create's records.

A target is a patch and a performance, never audio from disk: the upload is rendered by the engine, as the GR3 kit
does it (docs/gr3.md, "One target, step by step"). ``enth create`` runs on the upload and its ``enth.create/1``
record supplies the finalists, the performance create played (``played``) and the span the intake kept; the clip
every arm is judged against is that span, rebuilt here from the upload (the lead pad, then the kept part).

Two manifests have this shape: GR3's (``content/gr3/synth.toml``, whose **dev** split is a tuning set) and lane
EVD's (``content/s2b-eval/sets.toml``: ``tune`` and ``dev``). The **test** split of either is never read here.
"""

from __future__ import annotations

import json
import pathlib
import tomllib

import numpy as np

from .engine import Engine, write_wav_f32

PHRASES = {1: "held", 2: "octave_pair", 3: "legato_pair"}


GR3_MANIFEST = "content/gr3/synth.toml"
OPEN_SPLITS = ("dev", "tune")


def load_targets(
    repo: pathlib.Path,
    split: str = "dev",
    manifest: str = GR3_MANIFEST,
    sets: tuple[str, ...] = (),
    ids_key: str | None = None,
) -> list[dict]:
    """A manifest's targets that this lane may run: never the ``test`` split.

    With neither ``sets`` nor ``ids_key``: every target of ``split``. Otherwise the union of the targets of ``split``
    whose ``set`` is in ``sets`` and the targets named by the manifest's list at ``ids_key`` (a dotted key, such as
    ``quality.q24_interim`` in lane EVD's manifest), whatever open split they are in. An id the list names and the
    manifest does not hold yet (the ds2 half) is skipped; a named test target is refused.
    """
    if split not in OPEN_SPLITS:
        raise ValueError("lane DPL reads the dev and tune splits only")
    data = tomllib.loads((repo / manifest).read_text(encoding="utf-8"))
    targets = data["target"]
    if not sets and ids_key is None:
        return [t for t in targets if t.get("split") == split]
    named: list[str] = []
    if ids_key is not None:
        node = data
        for part in ids_key.split("."):
            node = node[part]
        named = list(node)
        sealed = [t["id"] for t in targets if t["id"] in named and t.get("split") not in OPEN_SPLITS]
        if sealed:
            raise ValueError(f"{ids_key} names targets outside the open splits: {sealed[:3]}")
    return [t for t in targets if (t.get("split") == split and t.get("set") in sets) or t["id"] in named]


def resolve(engine: Engine, repo: pathlib.Path, target: dict) -> tuple[dict, dict, str | None]:
    """A target's patch, its performance (``enth.perf/1``) and its phrase name (generator targets)."""
    if target["kind"] == "generator":
        shown = engine.run("challenge", "show", target["code"], "--reveal")
        phrase = shown["phrase"]
        notes = [
            {
                "note": int(n["key"]),
                "vel": int(n["velocity"]),
                "on_s": n["start_ms"] / 1000.0,
                "off_s": (n["start_ms"] + n["hold_ms"]) / 1000.0,
            }
            for n in phrase["notes"]
        ]
        perf = {"schema": "enth.perf/1", "notes": notes, "dur_s": phrase["length_ms"] / 1000.0}
        return shown["reveal"]["target"], perf, phrase["name"]
    patch = json.loads((repo / target["file"]).read_text(encoding="utf-8"))
    p = target["perf"]
    note = {"note": int(p["key"]), "vel": int(p["velocity"]), "on_s": 0.0, "off_s": p["hold_ms"] / 1000.0}
    return patch, {"schema": "enth.perf/1", "notes": [note], "dur_s": p["length_ms"] / 1000.0}, None


def prepare(engine: Engine, repo: pathlib.Path, target: dict, out: pathlib.Path, budget: int, seed: int = 1) -> dict:
    """Render one target's upload, run create on it and cut the scored clip; everything lands in ``out``.

    Returns the case: paths, the played performance, the target patch and the create record. A finished case is
    read back from ``case.json`` instead of being run again (create is deterministic, so nothing is lost).
    """
    out.mkdir(parents=True, exist_ok=True)
    case_path = out / f"case-b{budget}-s{seed}.json"
    if case_path.exists():
        return json.loads(case_path.read_text(encoding="utf-8"))
    patch, perf, phrase = resolve(engine, repo, target)
    (out / "target.patch.json").write_text(json.dumps(patch), encoding="utf-8")
    upload = out / "upload.wav"
    engine.run("render", str(out / "target.patch.json"), "--perf", json.dumps(perf), "--out", str(upload))
    record_path = out / f"create-b{budget}-s{seed}.json"
    args = ["create", "--target", str(upload), "--budget", str(budget), "--seed", str(seed), "--seconds", "300"]
    args += ["--record", str(record_path)]
    if engine.workers:
        args += ["--workers", str(engine.workers)]
    engine.run(*args)
    record = json.loads(record_path.read_text(encoding="utf-8"))
    clip = out / f"clip-b{budget}-s{seed}.wav"
    frames = cut_clip(upload, record, clip)
    case = {
        "id": target["id"],
        "kind": target["kind"],
        "phrase": phrase,
        "target_patch": str(out / "target.patch.json"),
        "target_perf": perf,
        "upload": str(upload),
        "clip": str(clip),
        "clip_frames": frames,
        "record": str(record_path),
        "played": record["played"],
        "budget": budget,
        "seed": seed,
        "renders": record["renders"],
        "stop": record["stop"],
        "objective": record["settings"]["objective"],
        "elapsed_s": record["elapsed_s"],
    }
    case_path.write_text(json.dumps(case, indent=1), encoding="utf-8")
    return case


def cut_clip(upload: pathlib.Path, record: dict, clip: pathlib.Path) -> int:
    """The mono clip create scored: the intake's lead pad, then the upload from the span's start to its end."""
    from .engine import read_wav

    audio, rate = read_wav(upload)
    mono = audio.mean(axis=0)
    span = record["intake"]["span"]
    frames = int(record["input"]["frames"])
    lead = int(round(span.get("lead_pad_s", 0.0) * rate))
    start = int(round(span.get("start_s", 0.0) * rate))
    body = mono[start : start + max(frames - lead, 0)]
    out = np.zeros(frames, dtype=np.float64)
    out[lead : lead + len(body)] = body
    write_wav_f32(clip, out, rate)
    return frames


def finalists(record: dict, top: int = 2) -> list[dict]:
    """Create's finalists: the ``top`` candidates that finished the schedule, closest first (ties to the lower branch)."""
    done = [c for c in record["candidates"] if c["state"] in ("done", "searching")]
    pool = done if done else record["candidates"]
    return sorted(pool, key=lambda c: (c["distance"], c["branch"]))[:top]


def register_shift(patch: dict, semitones: int) -> dict:
    """The GR3 kit's register shift: move every enabled oscillator by whole semitones (docs/gr3.md)."""
    import copy

    p = copy.deepcopy(patch)
    if semitones:
        for g in p.get("generators", []):
            if g.get("enabled", True) and "semi" in g.get("params", {}):
                g["params"]["semi"] = float(g["params"]["semi"]) + semitones
    return p
