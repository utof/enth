"""Dev metrics for propose v0: per-entry errors in JND units, accuracies, WTA statistics and the confidence's ranking.

Every metric is on the entries the mask keeps (what the sample's phrase reveals; an approximation of "on decoded
patches", since decoding canonicalises in Rust under the job's performance). Two hypotheses are scored per sample:

* ``best``: the oracle winner (the lowest loss of the Kₘ), what create gets when it renders all Kₘ and keeps the best;
* ``top``: the hypothesis the confidence head ranks first, what a single proposal would be.

The segments, the categorical groups and the entry names come from the loss's ``Layout`` (``model/layout.py``, read from
the shard manifest), so a wider layout is scored by the same code; layout 1's records are unchanged. ``summary`` returns
a plain dict, and ``metrics_class`` (``seam.py``) lets an experiment add its own keys.

**A layout with appended entries (layout 2; lane MLW step 2)** gets these keys beside layout 1's, which keep their
meaning over the whole row (a layout-1 record has none of them):

* ``best`` and ``top``: ``by_part`` (``old``: the first 102 entries, layout 1's; ``new``: the appended ones), each with
  the continuous errors, the depth errors (the layout's ``fixed_depths``, gauges, left out), the categorical,
  structure and presence readings pooled over the part; and ``classes_acc`` per interval-class group;
* ``discrete``: ``distinct_old_mean`` and ``distinct_new_mean`` (distinct joint choices among the K on each part),
  ``classes_oracle_acc``;
* ``heads`` (lane MHP's two logged numbers, ported from ``proto.heads.ProtoMetrics`` and taken over every discrete
  decision of the row, the class groups included): ``similarity`` (the mean share of decisions two heads agree on,
  over the pairs), ``similarity_kept`` (over the decisions the label keeps), ``pairs_identical``, ``discrete_oracle``
  (some head has every kept decision right, under the labelling that suits it best), ``discrete_top``, ``min_misses``;
* ``oracle_gap``: top-ranked minus best-of-K, mean-K minus best-of-K, and that over mean-K;
* ``prefix``: best-of-K, top-ranked and mean-K of **layout 1's loss on the first 102 entries** (the LFO swap only, as
  v0-b was scored), so an old-dev reading compares with v0-b's own (GS2b "the old space is kept"); with
  ``persample=True`` also ``best_prefix``, ``top_prefix`` and ``meank_prefix`` per sample (``compare --metric
  prefix``).
"""

from __future__ import annotations

from collections import defaultdict

import numpy as np
import torch

from ..model import layout as L
from .loss import ProposeLoss, take


def _rank_desc(x: torch.Tensor) -> torch.Tensor:
    """Ranks (0 = largest) along the last axis."""
    order = x.argsort(dim=-1, descending=True)
    ranks = torch.empty_like(order)
    ranks.scatter_(-1, order, torch.arange(x.shape[-1], device=x.device).expand_as(order))
    return ranks


class DevMetrics:
    """``persample=True`` (lane FTL) also keeps each sample's best, top and mean-K loss, the winner and the number of
    distinct joint discrete choices, for :meth:`persample` (the paired comparison's input)."""

    def __init__(self, loss: ProposeLoss, k: int, persample: bool = False) -> None:
        self.loss = loss
        self.layout = loss.layout  # the layout the loss was built for: the segments, the groups and their names
        self.k = k
        self.keep = persample
        # Appended entries (layout 2): the extra readings, and layout 1's loss on the prefix (``prefix``).
        self.extra = bool(self.layout.appended)
        self.prefix_loss = None
        if self.extra and self.layout.old_width == L.WIDTH and self.layout.entries[: L.WIDTH] == L.LAYOUT_1.entries and hasattr(loss, "jnd_scale"):
            n_cont = sum(1 for i in self.layout.indices("continuous") if i < L.WIDTH)
            self.prefix_loss = ProposeLoss(loss.table[:n_cont].cpu(), loss.jnd_scale[: L.WIDTH], loss.cfg, layout=L.LAYOUT_1).to(loss.table.device)
        self.reset()

    def reset(self) -> None:
        self.n = 0
        self.sums: dict[str, float] = defaultdict(float)
        lay = self.layout
        self.cont_err = {w: [[] for _ in range(lay.count("continuous"))] for w in ("best", "top")}
        self.depth_err = {w: [] for w in ("best", "top")}
        self.cat = {w: np.zeros((len(lay.groups), 2)) for w in ("best", "top")}  # correct, count
        self.struct = {w: np.zeros((lay.count("structure"), 2)) for w in ("best", "top")}
        self.pres = {w: np.zeros((lay.count("presence"), 4)) for w in ("best", "top")}  # tp, fp, fn, tn
        self.win = np.zeros(self.k, dtype=np.int64)
        self.topk = np.zeros(self.k, dtype=np.int64)
        self.rank_of_winner = np.zeros(self.k, dtype=np.int64)
        self.spearman: list[float] = []
        self.distinct = 0.0  # summed over samples: distinct joint discrete choices among the K hypotheses
        self.cat_oracle = np.zeros((len(lay.groups), 2))  # some hypothesis right, count
        self.per: dict[str, list[np.ndarray]] = defaultdict(list)
        if self.extra:
            self.dep_cols = {w: [[] for _ in range(lay.count("depth"))] for w in ("best", "top")}
            self.cls = {w: np.zeros((len(lay.classes), 2)) for w in ("best", "top")}
            self.cls_oracle = np.zeros((len(lay.classes), 2))
            self.x: dict[str, float] = defaultdict(float)

    @torch.no_grad()
    def update(self, hyp: torch.Tensor, conf: torch.Tensor, label: torch.Tensor, mask: torch.Tensor) -> None:
        hyp, conf, label, mask = hyp.float(), conf.float(), label.float(), mask.float()
        losses, swapped = self.loss.hypothesis_losses(hyp, label, mask)
        b = hyp.shape[0]
        best_l, winner = losses.min(1)
        top = conf.argmax(1)
        ar = torch.arange(b, device=hyp.device)
        self.n += b
        self.sums["loss_best"] += best_l.sum().item()
        self.sums["loss_top"] += losses[ar, top].sum().item()
        self.sums["loss_mean_k"] += losses.mean(1).sum().item()
        self.sums["top_is_best"] += (top == winner).sum().item()
        self.win += np.bincount(winner.cpu().numpy(), minlength=self.k)
        self.topk += np.bincount(top.cpu().numpy(), minlength=self.k)
        ranks = _rank_desc(conf)
        self.rank_of_winner += np.bincount(ranks[ar, winner].cpu().numpy(), minlength=self.k)
        # Spearman between the confidence and -loss over the K hypotheses of each sample.
        rc = ranks.float()
        rl = _rank_desc(-losses).float()
        rc = rc - rc.mean(1, keepdim=True)
        rl = rl - rl.mean(1, keepdim=True)
        rho = (rc * rl).sum(1) / (rc.norm(dim=1) * rl.norm(dim=1)).clamp_min(1e-9)
        self.spearman.extend(rho.cpu().tolist())

        # Do the K hypotheses explore discrete alternatives? (TR2: the pilot's agreed on them.)
        groups = self.layout.groups
        rs, rp = self.layout.ranges("structure"), self.layout.ranges("presence")
        code = torch.cat(
            [torch.stack([hyp[..., a:bnd].argmax(-1) for _, a, bnd in groups], -1), (take(hyp, rs) > 0).long(), (take(hyp, rp) > 0).long()], -1
        )  # [B, K, G + 4 + 16] for layout 1
        eq = (code.unsqueeze(2) == code.unsqueeze(1)).all(-1)  # [B, K, K]
        earlier = torch.tril(torch.ones(self.k, self.k, dtype=torch.bool, device=hyp.device), diagonal=-1)
        firsts = ~(eq & earlier).any(-1)  # [B, K]: the first hypothesis of each distinct choice
        self.distinct += float(firsts.sum().item())
        if self.keep:
            self.per["best"].append(best_l.cpu().numpy().astype(np.float32))
            self.per["top"].append(losses[ar, top].cpu().numpy().astype(np.float32))
            self.per["meank"].append(losses.mean(1).cpu().numpy().astype(np.float32))
            self.per["winner"].append(winner.cpu().numpy().astype(np.uint8))
            self.per["distinct"].append(firsts.sum(-1).cpu().numpy().astype(np.uint8))
        for g, (_, a, bnd) in enumerate(groups):
            gm = mask[:, a] > 0.5
            ok = (hyp[..., a:bnd].argmax(-1) == label[:, a:bnd].argmax(-1).unsqueeze(1)).any(1)
            self.cat_oracle[g, 0] += (ok & gm).sum().item()
            self.cat_oracle[g, 1] += gm.sum().item()

        # [(label, mask)]: as written, then the other labellings in order (a seam loss without ``labellings``: its perms).
        labs = self.loss.labellings(label, mask) if hasattr(self.loss, "labellings") else [(label, mask)] + [(label[:, q], mask[:, q]) for q in self.loss.perms]
        for which, idx in (("best", winner), ("top", top)):
            # Score each chosen hypothesis against the labelling it won under (0: as written; p: labellings[p]).
            sw = swapped[ar, idx]
            lab, msk = labs[0]
            for p, (lab_p, msk_p) in enumerate(labs[1:]):
                on = (sw == p + 1).unsqueeze(1)
                lab = torch.where(on, lab_p, lab)
                msk = torch.where(on, msk_p, msk)
            h = hyp[ar, idx]
            t = self.loss.terms(h.unsqueeze(1), lab, msk)
            e = t["e_cont"][:, 0].abs().cpu().numpy()
            m = t["m_cont"][:, 0].cpu().numpy() > 0.5
            for j in range(e.shape[1]):
                self.cont_err[which][j].append(e[m[:, j], j])
            ed = t["e_depth"][:, 0].abs().cpu().numpy()
            md = t["m_depth"][:, 0].cpu().numpy() > 0.5
            self.depth_err[which].append(ed[md])
            if self.extra:
                for j in range(ed.shape[1]):
                    self.dep_cols[which][j].append(ed[md[:, j], j])
                for g, (_, a, bnd, _) in enumerate(self.layout.classes):
                    gm = msk[:, a] > 0.5
                    ok = h[:, a:bnd].argmax(1) == lab[:, a:bnd].argmax(1)
                    self.cls[which][g, 0] += (ok & gm).sum().item()
                    self.cls[which][g, 1] += gm.sum().item()
            for g, (_, a, bnd) in enumerate(groups):
                gm = msk[:, a] > 0.5
                ok = h[:, a:bnd].argmax(1) == lab[:, a:bnd].argmax(1)
                self.cat[which][g, 0] += (ok & gm).sum().item()
                self.cat[which][g, 1] += gm.sum().item()
            sm = take(msk, rs) > 0.5
            sok = (take(h, rs) > 0) == (take(lab, rs) > 0.5)
            self.struct[which][:, 0] += (sok & sm).sum(0).cpu().numpy()
            self.struct[which][:, 1] += sm.sum(0).cpu().numpy()
            pm = take(msk, rp) > 0.5
            pp = take(h, rp) > 0
            pt = take(lab, rp) > 0.5
            for col, val in enumerate(((pp & pt), (pp & ~pt), (~pp & pt), (~pp & ~pt))):
                self.pres[which][:, col] += (val & pm).sum(0).cpu().numpy()
        if self.extra:
            self._update_extra(hyp, conf, label, mask, labs, losses, top, ar)

    # -- layout 2's extra readings -------------------------------------------------------------------------------------
    def _codes(self, x: torch.Tensor, logits: bool) -> torch.Tensor:
        """Every discrete decision of a row (``[..., W]`` -> ``[..., D]``): each group's and class group's arg-max, then
        each structure and presence entry on (a logit above 0, or a label above 0.5)."""
        lay = self.layout
        cut = 0.0 if logits else 0.5
        parts = [x[..., a:b].argmax(-1) for _, a, b in lay.groups] + [x[..., a:b].argmax(-1) for _, a, b, _ in lay.classes]
        return torch.cat([torch.stack(parts, -1), (take(x, lay.ranges("structure")) > cut).long(), (take(x, lay.ranges("presence")) > cut).long()], -1)

    def _code_parts(self, device) -> tuple[torch.Tensor, torch.Tensor]:
        """Which of the ``_codes`` positions are kept by the label's mask (their first entry) and which are appended."""
        lay = self.layout
        firsts = [a for _, a, _ in lay.groups] + [a for _, a, _, _ in lay.classes] + lay.indices("structure") + lay.indices("presence")
        return torch.tensor(firsts, device=device), torch.tensor([i >= lay.old_width for i in firsts], device=device)

    @torch.no_grad()
    def _update_extra(self, hyp, conf, label, mask, labs, losses, top, ar) -> None:
        k = self.k
        firsts, new = self._code_parts(hyp.device)
        code = self._codes(hyp, True)  # [B, K, D]
        earlier = torch.tril(torch.ones(k, k, dtype=torch.bool, device=hyp.device), diagonal=-1)
        for name, sel in (("old", ~new), ("new", new)):
            eq = (code[..., sel].unsqueeze(2) == code[..., sel].unsqueeze(1)).all(-1)
            self.x[f"distinct_{name}"] += float((~(eq & earlier).any(-1)).sum().item())
        # The heads' similarity on discrete decisions, over the pairs of heads.
        eq = (code.unsqueeze(2) == code.unsqueeze(1)).float()  # [B, K, K, D]
        pairs = torch.triu(torch.ones(k, k, device=hyp.device), diagonal=1) > 0
        n_pairs = max(float(pairs.sum().item()), 1.0)
        kept = (mask[:, firsts] > 0.5).float()  # [B, D], as labelled (the swaps and negations move no kept count)
        self.x["sim"] += eq.mean(-1)[:, pairs].sum().item() / n_pairs
        self.x["sim_kept"] += ((eq * kept[:, None, None, :]).sum(-1) / kept.sum(-1).clamp_min(1.0)[:, None, None])[:, pairs].sum().item() / n_pairs
        self.x["identical"] += eq.min(-1).values[:, pairs].sum().item() / n_pairs
        # The discrete oracle: the fewest wrong kept decisions of each head over the labellings.
        miss = None
        for lab, msk in labs:
            lc, kc = self._codes(lab, False), msk[:, firsts] > 0.5
            m = ((code != lc.unsqueeze(1)) & kc.unsqueeze(1)).sum(-1)
            miss = m if miss is None else torch.minimum(miss, m)
        self.x["disc_oracle"] += (miss.min(1).values == 0).sum().item()
        self.x["disc_top"] += (miss[ar, top] == 0).sum().item()
        self.x["min_misses"] += miss.min(1).values.float().sum().item()
        for g, (_, a, b, _) in enumerate(self.layout.classes):
            gm = mask[:, a] > 0.5
            ok = (hyp[..., a:b].argmax(-1) == label[:, a:b].argmax(-1).unsqueeze(1)).any(1)
            self.cls_oracle[g, 0] += (ok & gm).sum().item()
            self.cls_oracle[g, 1] += gm.sum().item()
        # Layout 1's loss on the prefix (v0-b's own dev measure).
        if self.prefix_loss is not None:
            n = L.WIDTH
            lp, _ = self.prefix_loss.hypothesis_losses(hyp[..., :n], label[:, :n], mask[:, :n])
            bp, tp, mp = lp.min(1).values, lp[ar, top], lp.mean(1)
            self.x["prefix_best"] += bp.sum().item()
            self.x["prefix_top"] += tp.sum().item()
            self.x["prefix_meank"] += mp.sum().item()
            if self.keep:
                self.per["best_prefix"].append(bp.cpu().numpy().astype(np.float32))
                self.per["top_prefix"].append(tp.cpu().numpy().astype(np.float32))
                self.per["meank_prefix"].append(mp.cpu().numpy().astype(np.float32))

    def _summary_extra(self, out: dict) -> None:
        lay = self.layout
        n = max(self.n, 1)
        x = self.x
        out["discrete"]["distinct_old_mean"] = x["distinct_old"] / n
        out["discrete"]["distinct_new_mean"] = x["distinct_new"] / n
        out["discrete"]["classes_oracle_acc"] = {name: (float(c / t) if t else None) for (name, *_), (c, t) in zip(lay.classes, self.cls_oracle)}
        out["heads"] = {
            "similarity": x["sim"] / n,
            "similarity_kept": x["sim_kept"] / n,
            "pairs_identical": x["identical"] / n,
            "discrete_oracle": x["disc_oracle"] / n,
            "discrete_top": x["disc_top"] / n,
            "min_misses": x["min_misses"] / n,
        }
        out["oracle_gap"] = {
            "top_minus_best": out["loss_top"] - out["loss_best"],
            "mean_k_minus_best": out["loss_mean_k"] - out["loss_best"],
            "relative": (out["loss_mean_k"] - out["loss_best"]) / max(out["loss_mean_k"], 1e-9),
        }
        if self.prefix_loss is not None:
            out["prefix"] = {"loss_best": x["prefix_best"] / n, "loss_top": x["prefix_top"] / n, "loss_mean_k": x["prefix_meank"] / n}
        old_w = lay.old_width
        cont_idx, dep_idx = lay.indices("continuous"), lay.indices("depth")
        s_idx, p_idx = lay.indices("structure"), lay.indices("presence")

        def ratio(c, t):
            return float(c / t) if t else None

        for which in ("best", "top"):
            parts = {}
            for part, keep in (("old", lambda i: i < old_w), ("new", lambda i: i >= old_w)):
                cont = [e for j, i in enumerate(cont_idx) if keep(i) for e in self.cont_err[which][j]]
                c = np.concatenate(cont) if cont else np.zeros(0)
                dep = [e for j, i in enumerate(dep_idx) if keep(i) and i not in lay.fixed_depths for e in self.dep_cols[which][j]]
                d = np.concatenate(dep) if dep else np.zeros(0)
                cat = self.cat[which][[g for g, (_, a, _) in enumerate(lay.groups) if keep(a)]].sum(0) if lay.groups else np.zeros(2)
                st = self.struct[which][[j for j, i in enumerate(s_idx) if keep(i)]].sum(0)
                tp, fp, fn, tn = self.pres[which][[j for j, i in enumerate(p_idx) if keep(i)]].sum(0)
                parts[part] = {
                    "continuous_mean_jnd": float(c.mean()) if c.size else None,
                    "continuous_median_jnd": float(np.median(c)) if c.size else None,
                    "continuous_within_1jnd": float((c <= 1).mean()) if c.size else None,
                    "depth_mean_jnd": float(d.mean()) if d.size else None,
                    "depth_median_jnd": float(np.median(d)) if d.size else None,
                    "categorical_acc": ratio(*cat),
                    "structure_acc": ratio(*st),
                    "presence_acc": ratio(tp + tn, tp + fp + fn + tn),
                    "presence_precision": ratio(tp, tp + fp),
                    "presence_recall": ratio(tp, tp + fn),
                }
            parts["new"]["classes_acc"] = ratio(*self.cls[which].sum(0)) if len(lay.classes) else None
            out[which]["by_part"] = parts
            out[which]["classes_acc"] = {name: ratio(c, t) for (name, *_), (c, t) in zip(lay.classes, self.cls[which])}

    def persample(self) -> dict[str, np.ndarray]:
        """The kept per-sample arrays, in dev order (empty without ``persample=True``)."""
        return {k: np.concatenate(v) for k, v in self.per.items()}

    def summary(self, per_entry: bool = True) -> dict:
        n = max(self.n, 1)
        out: dict = {
            "n": self.n,
            "loss_best": self.sums["loss_best"] / n,
            "loss_top": self.sums["loss_top"] / n,
            "loss_mean_k": self.sums["loss_mean_k"] / n,
            "conf_top1": self.sums["top_is_best"] / n,
        }
        win = self.win / max(self.win.sum(), 1)
        out["wta"] = {
            "win_share": [round(float(x), 4) for x in win],
            "heads_winning_2pct": int((win >= 0.02).sum()),
            "max_share": float(win.max()) if self.win.sum() else 0.0,
            "entropy_bits": float(-(win[win > 0] * np.log2(win[win > 0])).sum()),
            "top_share": [round(float(x), 4) for x in self.topk / max(self.topk.sum(), 1)],
        }
        r = self.rank_of_winner / max(self.rank_of_winner.sum(), 1)
        out["conf"] = {
            "top1": out["conf_top1"],
            "winner_rank_share": [round(float(x), 4) for x in r],
            "winner_in_top3": float(r[:3].sum()),
            "mean_winner_rank": float((r * np.arange(self.k)).sum()),
            "spearman": float(np.mean(self.spearman)) if self.spearman else 0.0,
            "regret": out["loss_top"] - out["loss_best"],
        }
        lay = self.layout
        oracle = {name: (float(c / t) if t else None) for (name, _, _), (c, t) in zip(lay.groups, self.cat_oracle)}
        known = [v for v in oracle.values() if v is not None]
        out["discrete"] = {
            "distinct_mean": self.distinct / n,
            "categorical_oracle_acc": oracle,
            "categorical_oracle_mean": float(np.mean(known)) if known else None,
        }
        for which in ("best", "top"):
            errs = [np.concatenate(x) if x else np.zeros(0) for x in self.cont_err[which]]
            allc = np.concatenate(errs) if errs else np.zeros(0)
            dep = np.concatenate(self.depth_err[which]) if self.depth_err[which] else np.zeros(0)
            seg = {
                "continuous_mean_jnd": float(allc.mean()) if allc.size else None,
                "continuous_median_jnd": float(np.median(allc)) if allc.size else None,
                "continuous_within_1jnd": float((allc <= 1).mean()) if allc.size else None,
                "continuous_within_3jnd": float((allc <= 3).mean()) if allc.size else None,
                "depth_mean_jnd": float(dep.mean()) if dep.size else None,
                "depth_median_jnd": float(np.median(dep)) if dep.size else None,
                "categorical_acc": {
                    name: (float(c / t) if t else None) for (name, _, _), (c, t) in zip(lay.groups, self.cat[which])
                },
                "structure_acc": {
                    name: (float(c / t) if t else None) for name, (c, t) in zip(lay.names("structure"), self.struct[which])
                },
            }
            p = self.pres[which].sum(0)
            tp, fp, fn, tn = p
            seg["presence_acc"] = float((tp + tn) / max(p.sum(), 1))
            seg["presence_precision"] = float(tp / max(tp + fp, 1))
            seg["presence_recall"] = float(tp / max(tp + fn, 1))
            if per_entry:
                seg["continuous_per_entry"] = {
                    name: {
                        "mean": float(e.mean()) if e.size else None,
                        "median": float(np.median(e)) if e.size else None,
                        "n": int(e.size),
                    }
                    for name, e in zip(lay.names("continuous"), errs)
                }
            out[which] = seg
        if self.extra:
            self._summary_extra(out)
        return out
