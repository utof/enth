"""A checkpoint's outputs on a dev set, as one ``.npz`` the measurements read (so the network runs once).

    python -m enth_ml.proto outputs --ckpt b-best.pt --dev DEV --out v0b-dev.npz

The weights are the ones the model file holds (``export.propose.as_stored``: BatchNorm folded, matrices rounded to
``f16``, FP32 arithmetic), because lane JNT's decode will read our kernels' outputs of that file, not the trained
``f32`` weights. Arrays: ``hyp`` [N, K, 102] and ``conf`` [N, K] (``f32``), ``label`` and ``mask`` [N, 102], ``source``
(``u8``) and ``index`` (``u64``), ``jnd_table`` [33, 17] and ``jnd_scale`` [102] from the dev manifest.
"""

from __future__ import annotations

import pathlib

import numpy as np


def dump(ckpt: str | pathlib.Path, dev_dirs: list[str], out: str | pathlib.Path, stored: bool = True, limit: int | None = None, batch: int = 128, log=print) -> dict:
    import torch

    from ..export.propose import as_stored, load_checkpoint
    from ..train.data import DevSet
    from ..train.shards import open_dataset

    model, state = load_checkpoint(ckpt)
    if stored:
        model = as_stored(model)
    model.eval()
    ds = open_dataset(dev_dirs, "dev")
    dev = DevSet(ds.shards, limit)
    hyp, conf = [], []
    with torch.no_grad():
        for i, b in enumerate(dev.batches(batch)):
            h, c = model(b["mel"].float(), b["context"])
            hyp.append(h.numpy().astype(np.float32))
            conf.append(c.numpy().astype(np.float32))
            if i % 10 == 0:
                log(f"outputs: {min((i + 1) * batch, dev.n)} of {dev.n}")
    arrays = {
        "hyp": np.concatenate(hyp),
        "conf": np.concatenate(conf),
        "label": dev.arrays["label"].astype(np.float32),
        "mask": dev.arrays["mask"].astype(np.float32),
        "source": dev.meta["source"],
        "index": dev.meta["index"],
        "jnd_table": np.asarray(ds.jnd_table, dtype=np.float32),
        "jnd_scale": np.asarray(ds.jnd_scale, dtype=np.float32),
        "step": np.int64(state.get("step", -1)),
        "stored": np.bool_(stored),
    }
    out = pathlib.Path(out)
    out.parent.mkdir(parents=True, exist_ok=True)
    np.savez(out, **arrays)
    return {"n": int(dev.n), "k": int(arrays["hyp"].shape[1]), "out": str(out), "step": int(arrays["step"])}
