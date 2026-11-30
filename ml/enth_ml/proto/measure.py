"""The joint decode measured on a model's dev outputs, without training (docs/s2b-heads.md, "Measured on v0-b").

    python -m enth_ml.proto measure --outputs v0b-dev.npz --out DIR [--procs 3] [--limit N] [--variants a,b]

Per dev sample it builds the K = 8 starts of each decode and scores them against the label **on the entries the mask
keeps**, the LFO swap allowed either way (as the loss allows it):

* today's decode: the eight heads' own choices, in the confidence head's order;
* the heads re-ranked by the mixture's probability of their own choice (no new choice: what ranking alone buys);
* the joint decode's variants (``VARIANTS``): ``top_k`` under the mixture or the pooled product, with confidence or
  uniform weights and either pairing; ``keep-swap<m>`` and ``keep-add<e>``, the decode lane JNT builds
  (``joint.decode_keep`` with ``replace`` m or ``extra`` e); and ``decode-J<n>``, the plan's decode (``joint.decode``)
  over ``n`` distinct choices.

Numbers per decode: distinct choices among the 8; the discrete oracle (some start has every kept discrete entry right);
the rank of the first right start; whether the first start is right; the fewest discrete misses of any start; and the
continuous fit of the rows the starts carry (v0-b's Huber terms in JND units on continuous values and depths, the mean
per kept entry): the best of the 8, and the best among the starts with the fewest discrete misses. One number joins
the two, ``hard_best``: the best start's Huber terms plus a fixed price per wrong discrete decision, over the loss's own
count of kept terms (``MISS_PRICES``).

Everything here is a metric on outputs. Numpy only (the label's JND step is read from the manifest's table, as the
loss reads it).
"""

from __future__ import annotations

import json
import pathlib
import time

import numpy as np

from ..model import layout as L
from . import joint as J
from .units import DEAD, Table, layout1

K = 8
RANK_TO = 32
# What one wrong discrete decision costs in ``hard_best`` (below). 8.25 is what v0-b's loss charges its own heads for a
# wrong decision on this dev set, on average, with its weights (a right one: 0.17); the others bracket it.
MISS_PRICES = (4.0, 8.25, 16.0, 64.0, 512.0)

# name -> the model's and the pairing's options (``joint.model_of``, ``joint.top_k``); ``first_rows``: how many heads'
# rows the most probable choice gets (the others one each), so the 8 starts hold 9 - first_rows distinct choices.
VARIANTS: dict[str, dict] = {
    "mix": {},
    "mix-distinct": {"pairing": "distinct"},
    "mix-first2": {"first_rows": 2},
    "mix-first3": {"first_rows": 3},
    "mix-uniform": {"weights": "uniform"},
    "pool": {"pooled": True},
    "mix-t0.7": {"t_head": 0.7},
    "mix-t1.4": {"t_head": 1.4},
    "mix-c0.5": {"t_conf": 0.5},
    "mix-c2": {"t_conf": 2.0},
}
for _j in range(1, 8):
    VARIANTS[f"decode-J{_j}"] = {"rows": _j}  # ``joint.decode``: every head's row once, over J distinct choices
VARIANTS["decode-J8"] = {"rows": 8}
for _m in (1, 2, 3, 4, 8):
    VARIANTS[f"keep-swap{_m}"] = {"keep": True, "replace": _m}  # ``joint.decode_keep``: the lowest repeats replaced
    VARIANTS[f"keep-near{_m}"] = {"keep": True, "replace": _m, "drop": "near"}
for _e in (2, 4, 8):
    VARIANTS[f"keep-add{_e}"] = {"keep": True, "extra": _e}  # the heads' 8 starts plus new choices: K + extra starts
DEFAULT_VARIANTS = ("mix", "mix-uniform", "pool", "keep-swap2", "keep-swap4", "keep-add4", "decode-J8", "decode-J4")


def jnd_at(table: np.ndarray, label_cont: np.ndarray) -> np.ndarray:
    """``loss.ProposeLoss.jnd_at`` in numpy: the JND step of each continuous entry at its label's value."""
    q = np.clip(label_cont, 0.0, 1.0) * 16.0
    lo = np.minimum(np.floor(q), 15.0)
    frac = q - lo
    lo = lo.astype(np.int64)
    idx = np.arange(label_cont.shape[-1])
    a = table[idx, lo]
    b = table[idx, lo + 1]
    return a + (b - a) * frac


def huber(e: np.ndarray, delta: float = 1.0) -> np.ndarray:
    a = np.abs(e)
    return np.where(a <= delta, 0.5 * e * e, delta * (a - 0.5 * delta))


class Sample:
    """One dev sample's label as the measurements read it."""

    def __init__(self, table: Table, label: np.ndarray, mask: np.ndarray, jnd_table: np.ndarray, jnd_scale: np.ndarray, row_perm: np.ndarray) -> None:
        self.table = table
        self.kept = np.array([mask[v.start] > 0.5 for v in table.vars])
        self.choice = np.array(J.label_choice(table, label))
        # The swapped labelling (the loss's other permutation): label and mask exchanged between the LFOs.
        ls, ms = label[row_perm], mask[row_perm]
        self.kept_s = np.array([ms[v.start] > 0.5 for v in table.vars])
        self.choice_s = np.array(J.label_choice(table, ls))
        vm = table.index("voice.mode")
        self.hidden = frozenset() if self.kept[vm] else frozenset({vm})
        c0, c1 = L.CONTINUOUS
        d0, d1 = L.DEPTH
        self._cont = []
        for lab, msk in ((label, mask), (ls, ms)):
            jnd = jnd_at(jnd_table, lab[c0:c1])
            self._cont.append((lab[c0:c1], jnd, msk[c0:c1], lab[d0:d1], jnd_scale[d0:d1], msk[d0:d1]))

    def misses(self, choice: tuple[int, ...]) -> tuple[int, int]:
        """Kept discrete entries the choice gets wrong, as labelled and under the swapped labelling."""
        c = np.array(choice)
        return int(((c != self.choice) & self.kept).sum()), int(((c != self.choice_s) & self.kept_s).sum())

    def fit(self, row: np.ndarray) -> tuple[float, float]:
        """The row's continuous fit (mean Huber term per kept continuous or depth entry), both labellings."""
        c0, c1 = L.CONTINUOUS
        d0, d1 = L.DEPTH
        out = []
        for lab_c, jnd, m_c, lab_d, step, m_d in self._cont:
            num = (huber((row[c0:c1] - lab_c) / jnd) * m_c).sum() + (huber((row[d0:d1] - lab_d) / step) * m_d).sum()
            out.append(float(num / max(m_c.sum() + m_d.sum(), 1.0)))
        return out[0], out[1]

    def hard(self, choice: tuple[int, ...], row: np.ndarray, price: float) -> float:
        """One start in the reference loss's currency: the Huber terms of its row plus ``price`` per kept discrete
        entry its choice gets wrong, over the count of kept terms (the loss's own denominator); the better labelling."""
        c0, c1 = L.CONTINUOUS
        d0, d1 = L.DEPTH
        c = np.array(choice)
        best = float("inf")
        for (lab_c, jnd, m_c, lab_d, step, m_d), lab, kept in zip(self._cont, (self.choice, self.choice_s), (self.kept, self.kept_s)):
            num = (huber((row[c0:c1] - lab_c) / jnd) * m_c).sum() + (huber((row[d0:d1] - lab_d) / step) * m_d).sum()
            miss = float(((c != lab) & kept).sum())
            best = min(best, float((num + price * miss) / max(m_c.sum() + m_d.sum() + kept.sum(), 1.0)))
        return best

    def label_probability(self, m: J.Model) -> float:
        """The mixture's probability of the label's kept entries (the better labelling)."""
        best = 0.0
        for choice, kept in ((self.choice, self.kept), (self.choice_s, self.kept_s)):
            w = m.pi.copy()
            for i in np.nonzero(kept)[0]:
                w = w * m.p[i][choice[i]]
            best = max(best, float(w.sum()))
        return best


def score(sample: Sample, choices: list[tuple[int, ...]], rows: list[np.ndarray], k: int = K) -> dict:
    """The numbers of one decode's ordered starts (module docstring). Rank 0: no right start among them."""
    miss = []
    fit = []
    for c, r in zip(choices, rows):
        ma, mb = sample.misses(c)
        fa, fb = sample.fit(r)
        # The labelling that the start matches better: fewer misses, then the better fit (the loss's minimum).
        miss_o, fit_o = min((ma, fa), (mb, fb))
        miss.append(miss_o)
        fit.append(fit_o)
    miss_a = np.array(miss)
    fit_a = np.array(fit)
    right = np.nonzero(miss_a == 0)[0]
    first = miss_a[:k]
    hard = {f"hard_best_{p:g}": min(sample.hard(c, r, p) for c, r in zip(choices[:k], rows[:k])) for p in MISS_PRICES}
    first_miss = np.array(choices[0]) != (sample.choice if sample.misses(choices[0])[0] <= sample.misses(choices[0])[1] else sample.choice_s)
    first_kept = sample.kept if sample.misses(choices[0])[0] <= sample.misses(choices[0])[1] else sample.kept_s
    return hard | {
        "first_miss_by_var": (first_miss & first_kept),
        "rank": int(right[0]) + 1 if len(right) else 0,
        "oracle": bool((first == 0).any()),
        "top1": bool(first[0] == 0),
        "min_miss": int(first.min()),
        "fit_best": float(fit_a[:k].min()),
        "fit_at_min_miss": float(fit_a[:k][first == first.min()].min()),
        "fit_top1": float(fit_a[0]),
        "fit_right": float(fit_a[:k][first == 0].min()) if (first == 0).any() else float("nan"),
    }


def _hide(table: Table, choice: tuple[int, ...], hidden: frozenset[int]) -> tuple[int, ...]:
    return tuple(DEAD if i in hidden else c for i, c in enumerate(choice))


def measure_one(table: Table, row_perm: np.ndarray, hyp: np.ndarray, conf: np.ndarray, label: np.ndarray, mask: np.ndarray, jnd_table: np.ndarray, jnd_scale: np.ndarray, variants: tuple[str, ...]) -> dict:
    s = Sample(table, label, mask, jnd_table, jnd_scale, row_perm)
    k = hyp.shape[0]
    mix = J.model_of(table, hyp, conf)
    out: dict = {}

    # Today's decode: the heads' own choices in confidence order (ties to the lower head).
    own = [_hide(table, J.head_choice(table, hyp[h]), s.hidden) for h in range(k)]
    order = sorted(range(k), key=lambda h: (-float(conf[h]), h))
    seen: set = set()
    distinct_first = []
    for h in order:
        key = table.key(own[h])
        if key not in seen:
            seen.add(key)
            distinct_first.append(h)
    raw = {tuple(int(np.argmax(hyp[h, v.start : v.end])) if v.kind == "group" else int(hyp[h, v.start] > 0) for v in table.vars) for h in range(k)}
    r = score(s, [own[h] for h in order], [hyp[h] for h in order], k)
    # The rank among distinct choices (a duplicate takes no place).
    rd = score(s, [own[h] for h in distinct_first], [hyp[h] for h in distinct_first], k)
    r["rank_distinct"] = rd["rank"]
    r["distinct"] = len(seen)
    r["distinct_raw"] = len(raw)
    out["heads"] = r

    # The heads re-ranked by the mixture's probability of their own choice.
    probs = [J.probability(table, mix, own[h]) for h in range(k)]
    order_p = sorted(distinct_first, key=lambda h: (-probs[h], h))
    r = score(s, [own[h] for h in order_p], [hyp[h] for h in order_p], k)
    r["distinct"] = len(seen)
    out["heads-by-probability"] = r

    for name in variants:
        opt = VARIANTS[name]
        mopt = {key: opt[key] for key in ("weights", "pooled", "t_head", "t_conf") if key in opt}
        m = mix if not mopt else J.model_of(table, hyp, conf, **mopt)
        pm = J.model_of(table, hyp, conf, **{key: v for key, v in mopt.items() if key != "pooled"}) if opt.get("pooled") else None
        if "rows" in opt or "keep" in opt:
            if "keep" in opt:
                starts = J.decode_keep(table, m, hyp, conf, replace=opt.get("replace", 0), extra=opt.get("extra", 0), hidden=s.hidden, drop=opt.get("drop", "confidence"), scale=jnd_scale)
            else:
                starts = J.decode(table, m, opt["rows"], hidden=s.hidden)
            r = score(s, [st.choice for st in starts], [hyp[st.head] for st in starts], len(starts))
            r["starts"] = len(starts)
            r["distinct"] = len({table.key(st.choice) for st in starts})
            r["heads_used"] = len({st.head for st in starts})
            out[name] = r
            continue
        res = J.top_k(table, m, RANK_TO, pairing=opt.get("pairing", "agree"), hidden=s.hidden, pair_model=pm)
        starts = res.starts
        extra = opt.get("first_rows", 1) - 1
        if extra:
            # The most probable choice also takes its next most responsible heads' rows.
            lead = starts[0]
            order = sorted(range(k), key=lambda j: (-lead.weights[j], j)) if len(lead.weights) == k else list(range(k))
            twins = [J.Start(lead.choice, lead.probability, h, lead.weights) for h in order[1 : 1 + extra]]
            starts = [lead] + twins + starts[1:]
        r = score(s, [st.choice for st in starts], [hyp[st.head] for st in starts], k)
        first = starts[:k]
        r["distinct"] = len({table.key(st.choice) for st in first})
        r["heads_used"] = len({st.head for st in first})
        r["p_top1"] = first[0].probability
        r["p_top8"] = float(sum(st.probability for st in first))
        r["p_8th"] = first[-1].probability if len(first) == k else 0.0
        r["nodes_8"] = res.expanded_at[k - 1] if len(res.expanded_at) >= k else res.expanded
        r["nodes_32"] = res.expanded
        r["capped"] = res.capped
        r["own_kept"] = len({table.key(c) for c in own} & {table.key(st.choice) for st in first})
        r["nll"] = -float(np.log(max(s.label_probability(m), 1e-300)))
        out[name] = r
    out["_meta"] = {"kept": int(s.kept.sum()), "voice_mode_hidden": bool(s.hidden), "kept_by_var": s.kept.copy()}
    return out


def _chunk(args) -> list[dict]:
    path, lo, hi, variants = args
    z = np.load(path)
    table = layout1()
    row_perm = np.array(L.swap_permutation())
    jt, js = z["jnd_table"].astype(np.float64), z["jnd_scale"].astype(np.float64)
    hyp, conf, label, mask = z["hyp"][lo:hi], z["conf"][lo:hi], z["label"][lo:hi], z["mask"][lo:hi]
    return [measure_one(table, row_perm, hyp[i].astype(np.float64), conf[i].astype(np.float64), label[i].astype(np.float64), mask[i], jt, js, variants) for i in range(hi - lo)]


def run(outputs: str | pathlib.Path, out_dir: str | pathlib.Path, procs: int = 3, limit: int | None = None, variants: tuple[str, ...] = DEFAULT_VARIANTS, log=print) -> dict:
    import multiprocessing as mp

    z = np.load(outputs)
    n = int(z["hyp"].shape[0]) if limit is None else min(int(limit), int(z["hyp"].shape[0]))
    step = 128
    jobs = [(str(outputs), lo, min(lo + step, n), variants) for lo in range(0, n, step)]
    t0 = time.perf_counter()
    rows: list[dict] = []
    if procs > 1:
        with mp.get_context("fork").Pool(procs) as pool:
            for i, part in enumerate(pool.imap(_chunk, jobs)):
                rows.extend(part)
                if i % 8 == 0:
                    log(f"measure: {len(rows)} of {n} ({time.perf_counter() - t0:.0f} s)", flush=True)
    else:
        for i, job in enumerate(jobs):
            rows.extend(_chunk(job))
            if i % 8 == 0:
                log(f"measure: {len(rows)} of {n} ({time.perf_counter() - t0:.0f} s)")
    summary = summarise(rows)
    summary["n"] = n
    summary["outputs"] = pathlib.Path(outputs).name
    summary["seconds"] = time.perf_counter() - t0
    out_dir = pathlib.Path(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    (out_dir / "measure.json").write_text(json.dumps(summary, indent=1) + "\n")
    (out_dir / "measure.md").write_text(table_md(summary))
    np.savez(out_dir / "measure-persample.npz", **persample(rows))
    return summary


def persample(rows: list[dict]) -> dict[str, np.ndarray]:
    out = {}
    for name in rows[0]:
        if name.startswith("_"):
            continue
        for key in ("rank", "oracle", "min_miss", "fit_best", "fit_at_min_miss", "distinct") + tuple(f"hard_best_{p:g}" for p in MISS_PRICES):
            out[f"{name}.{key}"] = np.array([r[name][key] for r in rows])
    return out


def summarise(rows: list[dict]) -> dict:
    out: dict = {"decodes": {}}
    n = len(rows)
    for name in rows[0]:
        if name.startswith("_"):
            continue
        col = {k: np.array([r[name][k] for r in rows], dtype=np.float64) for k in rows[0][name] if k != "first_miss_by_var"}
        rank = col["rank"]
        by_var = np.mean([r[name]["first_miss_by_var"] for r in rows], axis=0)
        heads_right = np.array([r["heads"]["oracle"] for r in rows])
        d = {
            "distinct": float(col["distinct"].mean()),
            "oracle": float(col["oracle"].mean()),
            "top1": float(col["top1"].mean()),
            "rank_le": {str(t): float(((rank > 0) & (rank <= t)).mean()) for t in (1, 2, 4, 8, 16, 32)},
            "rank_mean_when_found_in_8": float(rank[(rank > 0) & (rank <= K)].mean()) if ((rank > 0) & (rank <= K)).any() else None,
            "min_miss_mean": float(col["min_miss"].mean()),
            "fit_best": float(col["fit_best"].mean()),
            "fit_at_min_miss": float(col["fit_at_min_miss"].mean()),
            "fit_top1": float(col["fit_top1"].mean()),
            "fit_right_mean": float(np.nanmean(col["fit_right"])) if np.isfinite(col["fit_right"]).any() else None,
            # On the samples where today's heads have a right start (a paired reading of the right start's row).
            "fit_right_where_heads_right": float(np.nanmean(col["fit_right"][heads_right])) if heads_right.any() and np.isfinite(col["fit_right"][heads_right]).any() else None,
            "right_where_heads_right": float(np.isfinite(col["fit_right"][heads_right]).mean()) if heads_right.any() else None,
            "first_miss_by_var": [float(x) for x in by_var],
        }
        for p in MISS_PRICES:
            d[f"hard_best_{p:g}"] = float(col[f"hard_best_{p:g}"].mean())
        for k in ("distinct_raw", "rank_distinct", "starts", "heads_used", "p_top1", "p_top8", "p_8th", "nodes_8", "nodes_32", "own_kept", "nll"):
            if k in col:
                if k == "rank_distinct":
                    rk = col[k]
                    d["rank_distinct_le"] = {str(t): float(((rk > 0) & (rk <= t)).mean()) for t in (1, 2, 4, 8)}
                else:
                    d[k] = float(col[k].mean())
        if "nodes_8" in col:
            d["nodes_8_p50_p99_max"] = [float(np.percentile(col["nodes_8"], 50)), float(np.percentile(col["nodes_8"], 99)), float(col["nodes_8"].max())]
            d["capped"] = int(col["capped"].sum())
        out["decodes"][name] = d
    out["vars"] = [v.name for v in layout1().vars]
    out["kept_by_var"] = [float(x) for x in np.mean([r["_meta"]["kept_by_var"] for r in rows], axis=0)]
    out["kept_discrete_mean"] = float(np.mean([r["_meta"]["kept"] for r in rows]))
    out["voice_mode_hidden"] = float(np.mean([r["_meta"]["voice_mode_hidden"] for r in rows]))
    # Paired: where the joint decode's oracle and today's disagree.
    if "mix" in rows[0]:
        a = np.array([r["heads"]["oracle"] for r in rows])
        b = np.array([r["mix"]["oracle"] for r in rows])
        out["oracle_paired_mix_vs_heads"] = {"both": int((a & b).sum()), "heads_only": int((a & ~b).sum()), "mix_only": int((~a & b).sum()), "neither": int((~a & ~b).sum()), "n": n}
    return out


def table_md(summary: dict) -> str:
    def pc(x) -> str:
        return "—" if x is None else f"{100 * x:.1f} %"

    def f(x, nd=3) -> str:
        return "—" if x is None else f"{x:.{nd}f}"

    lines = [
        f"Dev samples: {summary['n']} (`{summary['outputs']}`); kept discrete entries per sample: {summary['kept_discrete_mean']:.1f} of 27.",
        "",
        "| Decode | Distinct of 8 | Discrete oracle | First start right | Right within 2 / 4 | Fewest misses (mean) | Fit: best of 8 | Fit at the fewest misses | Fit of a right start |",
        "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
    ]
    for name, d in summary["decodes"].items():
        r = d["rank_le"]
        lines.append(
            f"| `{name}` | {f(d['distinct'], 2)} | {pc(d['oracle'])} | {pc(d['top1'])} | {pc(r['2'])} / {pc(r['4'])} | {f(d['min_miss_mean'])} | {f(d['fit_best'])} | {f(d['fit_at_min_miss'])} | {f(d['fit_right_mean'])} |"
        )
    return "\n".join(lines) + "\n"


def fixture(outputs: str | pathlib.Path, out: str | pathlib.Path, count: int = 20) -> dict:
    """Cross-check vectors for lane JNT's port: ``count`` dev samples spread evenly over the outputs file, each with
    its 8 rows and confidences (``f32``, printed so they read back exactly), the hidden variables (``voice.mode``, as
    under a create job's one note) and the reference decode's results: ``top_k`` (8 choices), and ``decode_keep`` at
    ``(replace, extra)`` = (0, 0), (2, 0) and (0, 4). A choice lists one value per variable in table order, -1 for a
    dead one. Probabilities are ``float64`` computed from the ``f32`` logits by numpy's ``exp``; a port through
    ``libm::expf`` agrees to about 1e-6 relative, and the order of two choices closer than that may differ."""
    z0 = np.load(outputs)
    hyp_all, conf_all = z0["hyp"], z0["conf"]
    table = layout1()
    hidden = frozenset({table.index("voice.mode")})
    idx = np.unique(np.round(np.linspace(0, len(hyp_all) - 1, count)).astype(np.int64))

    def dump(starts) -> list[dict]:
        return [{"choice": list(st.choice), "probability": st.probability, "head": st.head} for st in starts]

    samples = []
    for i in idx:
        hyp, conf = hyp_all[i], conf_all[i]
        m = J.model_of(table, hyp.astype(np.float64), conf.astype(np.float64))
        h64 = hyp.astype(np.float64)
        samples.append(
            {
                "dev_position": int(i),
                "confidence": [float(np.float32(x)) for x in conf],
                "rows": [[float(np.float32(x)) for x in row] for row in hyp],
                "pi": [float(x) for x in m.pi],
                "top_k_8": dump(J.top_k(table, m, 8, hidden=hidden).starts),
                "keep_0_0": dump(J.decode_keep(table, m, h64, conf, hidden=hidden)),
                "keep_2_0": dump(J.decode_keep(table, m, h64, conf, replace=2, hidden=hidden)),
                "keep_0_4": dump(J.decode_keep(table, m, h64, conf, extra=4, hidden=hidden)),
            }
        )
    doc = {
        "schema": "enth.proto-joint-fixture/1",
        "layout": L.LAYOUT_NAME,
        "outputs": pathlib.Path(outputs).name,
        "variables": [{"name": v.name, "kind": v.kind, "start": v.start, "end": v.end, "gate": list(v.gate) if v.gate else None} for v in table.vars],
        "swap": list(table.swaps[0]),
        "hidden": sorted(hidden),
        "samples": samples,
    }
    out = pathlib.Path(out)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(doc) + "\n")
    return {"samples": len(samples), "out": str(out), "bytes": out.stat().st_size}
