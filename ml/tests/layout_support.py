"""A synthetic layout wider than layout 1, and fake runs on it (lane MLW, S2b step 1).

Layout 2 does not exist yet (lane LAY fixes it at F2b). This stand-in has its shape: layout 1's 102 entries first, then
appended segments of every kind, the LFO pair's swap extended to appended entries, and a second interchangeable pair.
"""

from __future__ import annotations

import json
import pathlib

WIDE_ID = 902
WIDE_SHA = "ab" * 32


def wide_block(second_swap: bool = True) -> dict:
    """The manifest block of the synthetic layout: layout 1's block with explicit segments, plus 23 appended entries."""
    from enth_ml.model import layout as L

    b = L.LAYOUT_1.to_block()
    names = list(b["entries"])
    segs = list(b["segments"])
    groups = list(b["groups"])
    at = len(names)

    def seg(kind: str, new: list[str]) -> int:
        nonlocal at
        start = at
        names.extend(new)
        at += len(new)
        segs.append({"kind": kind, "start": start, "end": at})
        return start

    c = seg("continuous", ["wt1.semi", "wt1.level", "twin1.amount", "twin2.amount"])
    g = seg("categorical", [f"lfo1.phase={i}" for i in ("0", "90", "180")] + [f"lfo2.phase={i}" for i in ("0", "90", "180")] + ["wt1.table=a", "wt1.table=b"])
    groups += [{"name": "lfo1.phase", "start": g, "end": g + 3}, {"name": "lfo2.phase", "start": g + 3, "end": g + 6}, {"name": "wt1.table", "start": g + 6, "end": g + 8}]
    seg("structure", ["wt1.enabled", "dist1.enabled", "chorus1.enabled"])
    p = seg("presence", [f"route {s}->wt1.level present" for s in ("env2", "lfo1", "lfo2", "velocity")])
    d = seg("depth", [f"route {s}->wt1.level depth" for s in ("env2", "lfo1", "lfo2", "velocity")])
    swaps = list(b["swaps"])
    # The LFO pair now also exchanges the appended phase groups and the appended route cells (amendment A4).
    swaps[0] = {"name": swaps[0]["name"], "pairs": swaps[0]["pairs"] + [[g + i, g + 3 + i] for i in range(3)] + [[p + 1, p + 2], [d + 1, d + 2]]}
    if second_swap:
        swaps.append({"name": "twin1<->twin2", "pairs": [[c + 2, c + 3]]})
    return {"id": WIDE_ID, "name": "propose-layout/test-wide", "generator": 1, "template": 0, "width": at, "sha256": WIDE_SHA, "entries": names, "segments": segs, "groups": groups, "swaps": swaps}


def wide_layout(second_swap: bool = True):
    from enth_ml.model import layout as L

    return L.Layout.from_block(wide_block(second_swap))


def fake_jnd_for(np, layout):
    scale = np.ones(layout.width, dtype=np.float32)
    scale[layout.indices("continuous")] = 0.02
    scale[layout.indices("depth")] = 0.025
    table = np.tile(np.linspace(0.015, 0.025, 17, dtype=np.float32), (layout.count("continuous"), 1))
    return scale, table


def fake_samples_for(np, layout, n: int, seed: int):
    """``n`` samples on ``layout`` whose labels are functions of the features: layout 1's part as ``train_support``
    makes it, the appended entries by the same rules per kind."""
    from enth_ml.model import layout as L
    from train_support import fake_samples

    a = fake_samples(np, n, seed)
    feat = a["mel"].mean(axis=(2,))  # [n, 3, 64]
    label = np.zeros((n, layout.width), dtype=np.float32)
    mask = np.ones((n, layout.width), dtype=np.float32)
    label[:, : L.WIDTH] = a["label"]
    mask[:, : L.WIDTH] = a["mask"]
    new = lambda kind: [i for i in layout.indices(kind) if i >= L.WIDTH]  # noqa: E731
    for j, i in enumerate(new("continuous")):
        label[:, i] = 1.0 / (1.0 + np.exp(-(feat[:, 0, 40 + j] + 9.0) / 0.3))
    for j, (_, s, e) in enumerate(g for g in layout.groups if g[1] >= L.WIDTH):
        label[np.arange(n), s + (feat[:, 1, 20 + j] > -9.0).astype(int) % (e - s)] = 1.0
    for j, i in enumerate(new("structure")):
        label[:, i] = feat[:, 2, 40 + j] > -9.0
    for j, (ip, idp) in enumerate(zip(new("presence"), new("depth"))):
        pres = (feat[:, 2, 50 + j] > -9.0).astype(np.float32)
        label[:, ip] = pres
        label[:, idp] = np.where(pres > 0, 0.5 + 0.4 * np.tanh(feat[:, 1, 50 + j] + 9.0), 0.5)
        mask[:, idp] = pres
    return a | {"label": label, "mask": mask}


def write_layout_run(np, path: pathlib.Path, stream: str, n_shards: int, per_shard: int, seed: int, block: dict) -> pathlib.Path:
    """A run directory on the layout ``block`` describes, in ``train_support.write_run``'s shape."""
    from enth_ml.model import layout as L
    from enth_ml.train import shards as S

    layout = L.Layout.from_block(block)
    path.mkdir(parents=True, exist_ok=True)
    scale, table = fake_jnd_for(np, layout)
    stats = []
    for k in range(n_shards):
        name = f"shard-{k:06d}.bin"
        meta = {"ds1": 1, "stream": stream, "run_seed": seed, "shard": k, "first_index": k * per_shard, "candidates": per_shard}
        size = S.write_shard(path / name, fake_samples_for(np, layout, per_shard, seed * 1000 + k), meta)
        stats.append({"file": name, "shard": k, "first_index": k * per_shard, "candidates": per_shard, "kept": per_shard, "bytes": size, "sha256": S.sha256_file(path / name), "skips": {}, "sources": {}})
    manifest = {
        "schema": S.MANIFEST_SCHEMA, "kind": "clean", "ds1": 1, "stream": stream, "role": stream.split("/")[-1], "run_seed": seed,
        "count": n_shards * per_shard, "shard_size": per_shard, "kept": n_shards * per_shard, "skips": {}, "sources": {}, "engine": "0.0.0-test",
        "feature_set": {"id": 1, "name": L.FEATURE_SET_NAME, "inputs": [{"name": "mel", "dims": list(L.MEL_SHAPE)}, {"name": "context", "dims": [5]}]},
        "layout": block,
        "jnd": {"scale": scale.tolist(), "table": table.tolist()},
        "arrays": [], "sampler": {}, "exclusions": {}, "bridge": None, "warnings": [], "shards": stats,
    }  # fmt: skip
    (path / "manifest.json").write_text(json.dumps(manifest))
    return path
