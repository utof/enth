"""Layout 2 for lane MLW's step-2 tests: the real block (``crates/enth-solver/src/propose/layout-v2.json``, pinned at
F3m) and fake ``ds2`` runs on it (format 2, ``enth.ds2-shards/1``) whose labels are functions of the features, beside
``train_support``'s fake ``ds1`` runs, whose JND block they repeat on the prefix (as ``ds2``'s ``jnd.rs`` repeats
``ds1``'s), so the two may be mixed and a ``ds1`` run padded.
"""

from __future__ import annotations

import json
import pathlib

ROOT = pathlib.Path(__file__).resolve().parents[2]
BLOCK = ROOT / "crates/enth-solver/src/propose/layout-v2.json"


def v2_block() -> dict:
    return json.loads(BLOCK.read_text())


def v2_layout():
    from enth_ml.model import layout as L

    return L.Layout.from_block(v2_block())


def fake_jnd2(np, layout):
    """``train_support.fake_jnd`` on the prefix, the same rule on the appended entries."""
    from train_support import fake_jnd

    s1, t1 = fake_jnd(np)
    scale = np.ones(layout.width, dtype=np.float32)
    scale[:102] = s1
    for i in layout.indices("continuous"):
        if i >= 102:
            scale[i] = 0.02
    for i in layout.indices("depth"):
        if i >= 102:
            scale[i] = 0.025
    table = np.tile(np.linspace(0.015, 0.025, 17, dtype=np.float32), (layout.count("continuous"), 1))
    table[: len(t1)] = t1
    return scale, table


def fake_samples2(np, layout, n: int, seed: int):
    """``n`` layout-2 samples: ``fake_samples`` on the prefix, the appended entries by the same rules per kind, the
    interval classes one-hot, the fixed (gauge) depths without a loss, and a stratum."""
    from train_support import fake_samples

    a = fake_samples(np, n, seed)
    feat = a["mel"].mean(axis=(2,)).reshape(n, -1)  # [n, 192]
    f = lambda j: feat[:, (37 + 7 * j) % feat.shape[1]]  # noqa: E731  a feature per appended decision
    label = np.zeros((n, layout.width), dtype=np.float32)
    mask = np.ones((n, layout.width), dtype=np.float32)
    label[:, :102], mask[:, :102] = a["label"], a["mask"]
    j = 0
    for i in layout.indices("continuous"):
        if i >= 102:
            label[:, i] = 1.0 / (1.0 + np.exp(-(f(j) + 9.0) / 0.3))
            j += 1
    for _, s, e in layout.groups[7:]:
        label[np.arange(n), s + (f(j) > -9.0).astype(int) % (e - s)] = 1.0
        j += 1
    for i in layout.indices("structure"):
        if i >= 102:
            label[:, i] = f(j) > -9.0
            j += 1
    pres = [i for i in layout.indices("presence") if i >= 102]
    deps = [i for i in layout.indices("depth") if i >= 102]
    for ip, idp in zip(pres, deps):
        on = (f(j) > -9.0).astype(np.float32)
        label[:, ip] = on
        label[:, idp] = np.where(on > 0, 0.5 + 0.4 * np.tanh(f(j + 1) + 9.0), 0.5)
        mask[:, idp] = on
        j += 2
    for d in layout.fixed_depths:
        label[:, d], mask[:, d] = 1.0, 0.0
    for _, s, e, _ in layout.classes:
        label[np.arange(n), s + (f(j) > -9.0).astype(int) * 6 % (e - s)] = 1.0
        j += 1
    stratum = (2 * a["source"] + (np.arange(n) % 2)).astype(np.uint8)
    return a | {"label": label, "mask": mask, "stratum": stratum}


def write_ds2_run(np, path: pathlib.Path, stream: str, n_shards: int, per_shard: int, seed: int) -> pathlib.Path:
    """A run directory like ``enth-datagen ds2 gen`` writes, on the real layout 2."""
    from enth_ml.model import layout as L
    from enth_ml.train import shards as S

    block = v2_block()
    layout = L.Layout.from_block(block)
    path.mkdir(parents=True, exist_ok=True)
    scale, table = fake_jnd2(np, layout)
    stats = []
    for k in range(n_shards):
        name = f"shard-{k:06d}.bin"
        meta = {"ds2": 1, "stream": stream, "run_seed": seed, "shard": k, "first_index": k * per_shard, "candidates": per_shard}
        size = S.write_shard(path / name, fake_samples2(np, layout, per_shard, seed * 1000 + k), meta)
        stats.append({"file": name, "shard": k, "first_index": k * per_shard, "candidates": per_shard, "kept": per_shard, "bytes": size, "sha256": S.sha256_file(path / name), "skips": {}, "sources": {}, "strata": {}})
    manifest = {
        "schema": S.MANIFEST_SCHEMA_2, "kind": "clean", "ds2": 1, "stream": stream, "role": stream.split("/")[-1], "run_seed": seed,
        "count": n_shards * per_shard, "shard_size": per_shard, "kept": n_shards * per_shard, "skips": {}, "sources": {"v2": n_shards * per_shard}, "strata": {},
        "engine": "0.0.0-test",
        "feature_set": {"id": 1, "name": L.FEATURE_SET_NAME, "inputs": [{"name": "mel", "dims": list(L.MEL_SHAPE)}, {"name": "context", "dims": [5]}]},
        "layout": block, "jnd": {"scale": scale.tolist(), "table": table.tolist()},
        "arrays": [], "sampler": {}, "exclusions": {}, "warnings": [], "shards": stats,
    }  # fmt: skip
    (path / "manifest.json").write_text(json.dumps(manifest))
    return path
