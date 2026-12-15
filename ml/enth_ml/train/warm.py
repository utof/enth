"""``--init-from CKPT``: start a run from another run's weights (lane MLW, S2b step 1; docs/phase-s2b.md, "The
training arms", arm 1).

    python -m enth_ml.train run --config C --init-from RUN/ckpt/best.pt        # or init_from = "..." in the config

The mapper is by name, twice over. **Tensors** are matched by their names in the two state dicts: one of the same
shape is copied (the trunk, the embedding, ``hyp_in``, the confidence head, the BatchNorm statistics, the input
standardisation). **The columns of the per-hypothesis output layer** (``hyp_w`` [K, H1, W] and ``hyp_b`` [K, W]) are
matched by entry name between the checkpoint's layout and the run's: an entry both layouts have keeps its column, and a
column the checkpoint has no entry for starts at **zero weight with its bias at the label prior** (the masked mean of
the training labels: the logit of a rate or of a mean value, the log share of a categorical item), so before the first
step every hypothesis proposes the prior there. Anything else (a tensor the checkpoint lacks or holds in another shape)
is left as the run initialised it, and says so.

So a model started from a narrower layout's checkpoint gives, before its first step, that checkpoint's outputs on every
entry the two share (``tests/test_train_warm.py``; for layout 2 from v0-b: its first 102 outputs), and the record in
``run.json`` (``init_from``) names every tensor copied, widened, left and unused, the entries that are new, and the
checkpoint's SHA-256. The input standardisation is the checkpoint's, not recomputed: the copied trunk was trained on it.

The optimiser, the WTA loss's running mean, the step and the schedule start fresh: this is a new run, not a resume.
A scratch run is the same config without the key.
"""

from __future__ import annotations

import hashlib
import math
import pathlib

import numpy as np
import torch

from ..model import layout as L
from .shards import read_shard

INIT_SCHEMA = "enth.train-init/1"
HEAD_TENSORS = ("hyp_w", "hyp_b")  # their last axis is the layout's row
PRIOR_FLOOR = 1e-3  # a rate or a share is clamped to [floor, 1 - floor] before its logit or log


def load_source(path: str | pathlib.Path) -> tuple[dict, dict]:
    """The checkpoint (a file this project wrote: ``weights_only=False``, as ``ckpt.py`` loads its own) and what the
    record says of it: its file name (no directory), size and SHA-256, its step, and its layout."""
    path = pathlib.Path(path)
    data = path.read_bytes()
    import io

    state = torch.load(io.BytesIO(data), map_location="cpu", weights_only=False)
    if not isinstance(state, dict) or "model" not in state:
        raise ValueError(f"{path.name}: not a training checkpoint (no model state)")
    layout = L.of_checkpoint(state)
    best = state.get("best_dev")
    info = {
        "checkpoint": path.name,
        "bytes": len(data),
        "sha256": hashlib.sha256(data).hexdigest(),
        "step": int(state["step"]) if "step" in state else None,
        "epoch": int(state["epoch"]) if "epoch" in state else None,
        "best_dev": None if best is None or math.isinf(float(best)) else float(best),
        "run": pathlib.PurePosixPath(str(state.get("config", {}).get("out", "")).replace("\\", "/")).name or None,
        "layout": layout.summary(),
    }
    return state, info


def label_prior(shards: list[tuple[pathlib.Path, int]], layout: L.Layout, max_shards: int = 64, seed: int = 0, pad=None) -> dict:
    """The masked mean of the training labels per entry, from up to ``max_shards`` shards picked by ``seed`` (the same
    pick as the standardisation's). ``mean`` [W] (NaN where no sample's mask keeps the entry) and ``count`` [W].

    ``pad``: a ``ds1`` shard among ``shards`` is widened as the loader widens it, so its appended entries count where
    the pad's mask keeps them (a new module off, an MSEG route into an old destination absent). With ``ds1`` and
    ``ds2`` parts mixed, ``shards`` is the first epoch's draw (the loop passes it), so the prior follows the share."""
    pick = np.random.default_rng([seed, 7]).permutation(len(shards))[:max_shards]
    s = np.zeros(layout.width, dtype=np.float64)
    n = np.zeros(layout.width, dtype=np.float64)
    samples = 0
    for i in pick:
        a = read_shard(shards[i][0], ("label", "mask"), pad=pad)
        if a["label"].shape[1] != layout.width:
            raise ValueError(f"{shards[i][0]}: labels {a['label'].shape[1]} wide, the layout is {layout.width}")
        m = a["mask"].astype(np.float64)
        s += (a["label"].astype(np.float64) * m).sum(0)
        n += m.sum(0)
        samples += a["label"].shape[0]
    with np.errstate(invalid="ignore", divide="ignore"):
        mean = np.where(n > 0, s / n, np.nan)
    return {"mean": mean, "count": n, "samples": samples, "shards": int(len(pick))}


def prior_bias(layout: L.Layout, prior: dict) -> tuple[np.ndarray, list[str]]:
    """The raw (pre-sigmoid) output that proposes the label prior, per entry [W], and the entries no label was seen for
    (their bias is 0: a value of 0.5, an even logit).

    Continuous and depth entries: the logit of the mean value. Structure and presence: the logit of the rate.
    A categorical group or an interval-class group: the log of each item's share, centred on the group."""
    mean, count = np.asarray(prior["mean"], dtype=np.float64), np.asarray(prior["count"], dtype=np.float64)
    bias = np.zeros(layout.width, dtype=np.float64)
    unseen = [layout.entries[i] for i in range(layout.width) if not count[i] > 0]
    seen = count > 0
    p = np.clip(np.where(seen, mean, 0.5), PRIOR_FLOOR, 1.0 - PRIOR_FLOOR)
    for kind in ("continuous", "depth", "structure", "presence"):
        idx = layout.indices(kind)
        bias[idx] = np.log(p[idx] / (1.0 - p[idx]))
    for a, b in [(a, b) for _, a, b in layout.groups] + [(a, b) for _, a, b, _ in layout.classes]:
        if seen[a:b].all():
            logp = np.log(np.clip(mean[a:b], PRIOR_FLOOR, 1.0))
            bias[a:b] = logp - logp.mean()
    bias[~seen] = 0.0
    return bias.astype(np.float32), unseen


def _shape(t) -> list[int]:
    return [int(x) for x in t.shape]


@torch.no_grad()
def warm_start(model: torch.nn.Module, src_model: dict, src_layout: L.Layout, layout: L.Layout, prior: dict | None = None) -> dict:
    """Copy ``src_model`` (a checkpoint's model state dict, on ``src_layout``) into ``model`` (on ``layout``) by name,
    as the module docstring says; ``prior`` (``label_prior``) is needed only when ``layout`` has entries the checkpoint
    lacks. Returns the record: ``copied``, ``widened``, ``left``, ``unused``, ``new_entries``, ``dropped_entries``."""
    dst = model.state_dict()
    src_at = src_layout.index_of()
    pairs = [(i, src_at[n]) for i, n in enumerate(layout.entries) if n in src_at]  # (column here, column there)
    new = [i for i, n in enumerate(layout.entries) if n not in src_at]
    kept = {n for n in layout.entries if n in src_at}
    dropped = [n for n in src_layout.entries if n not in kept]
    same_row = layout.entries == src_layout.entries
    bias, unseen = (None, [])
    if new and any(n in dst and n in src_model for n in HEAD_TENSORS):
        if prior is None:
            raise ValueError(f"{len(new)} entries are new to the checkpoint: their bias needs the label prior")
        bias, unseen = prior_bias(layout, prior)
        unseen = [n for n in unseen if n not in src_at]  # the prior is used for the new entries only
    rec: dict = {"copied": [], "widened": [], "left": [], "unused": []}
    here = torch.tensor([i for i, _ in pairs], dtype=torch.long)
    there = torch.tensor([j for _, j in pairs], dtype=torch.long)
    for name, t in dst.items():
        if name not in src_model:
            rec["left"].append({"name": name, "shape": _shape(t), "why": "not in the checkpoint"})
            continue
        s = src_model[name]
        if name in HEAD_TENSORS and not (same_row and s.shape == t.shape):
            if s.shape[:-1] != t.shape[:-1] or s.shape[-1] != src_layout.width or t.shape[-1] != layout.width:
                rec["left"].append({"name": name, "shape": _shape(t), "why": f"shape {_shape(s)} in the checkpoint"})
                continue
            if name == "hyp_w":
                t.zero_()
            else:
                t.copy_(torch.as_tensor(bias if bias is not None else np.zeros(layout.width, np.float32)).to(t).expand_as(t))
            t[..., here] = s[..., there].to(t)
            rec["widened"].append({
                "name": name, "shape": _shape(t), "shape_in_checkpoint": _shape(s), "columns_copied": len(pairs), "columns_new": len(new),
                "new_columns": "zero" if name == "hyp_w" else "the label prior",
            })  # fmt: skip
            continue
        if s.shape != t.shape:
            rec["left"].append({"name": name, "shape": _shape(t), "why": f"shape {_shape(s)} in the checkpoint"})
            continue
        t.copy_(s.to(t))
        rec["copied"].append({"name": name, "shape": _shape(t)})
    rec["unused"] = [{"name": n, "shape": _shape(s)} for n, s in src_model.items() if n not in dst]
    rec["new_entries"] = [layout.entries[i] for i in new]
    rec["dropped_entries"] = dropped
    rec["counts"] = {k: len(rec[k]) for k in ("copied", "widened", "left", "unused", "new_entries", "dropped_entries")}
    if bias is not None:
        rec["prior"] = {"samples": int(prior["samples"]), "shards": int(prior["shards"]), "floor": PRIOR_FLOOR, "entries_without_a_label": unseen}
    return rec


def init_run(model: torch.nn.Module, path: str | pathlib.Path, layout: L.Layout, train_shards, stats_shards: int, seed: int, log=print, pad=None) -> tuple[dict, dict]:
    """Warm-start ``model`` from the checkpoint at ``path``; returns ``run.json``'s ``init_from`` record and the
    checkpoint's standardisation statistics (which the run then uses as its own). ``pad``: the training set's
    (``label_prior``)."""
    state, info = load_source(path)
    src_layout = L.of_checkpoint(state)
    new = [n for n in layout.entries if n not in src_layout.index_of()]
    prior = label_prior(train_shards, layout, stats_shards, seed, pad) if new else None
    rec = warm_start(model, state["model"], src_layout, layout, prior)
    stats = {k: np.asarray(v) for k, v in state["stats"].items()}
    c = rec["counts"]
    log(
        f"init from {info['checkpoint']} (sha256 {info['sha256'][:12]}, step {info['step']}, layout {src_layout.id}): {c['copied']} tensors copied, "
        f"{c['widened']} widened ({c['new_entries']} new entries), {c['left']} left as initialised, {c['unused']} unused"
    )
    return {"schema": INIT_SCHEMA} | info | {"standardisation": "the checkpoint's"} | rec, stats
