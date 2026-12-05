"""The T1 arms' classes, named by a config through lane MLW's seam (``train/seam.py``; docs/s2b-heads.md, "The arms").

    model_class = "enth_ml.proto.heads:BinnedV0"       # propose v0 plus bin logits for some continuous entries
    loss_class = "enth_ml.proto.heads:ProtoLoss"       # the binned terms and/or the field-averaged total
    metrics_class = "enth_ml.proto.heads:ProtoMetrics" # the dev metrics plus a "proto" block
    [model_args]  bins = 16, entries = ["osc1.semi", "osc2.semi"], sigma = 0.02
    [loss_args]   bins = 16, entries = [...], sigma = 0.02, field_average = true

Two kinds of bin group (``mode``): ``"smooth"``, equal bins over the entry's range with Gaussian-smoothed labels, read
*instead of* the scalar; and ``"interval"``, one class per listed exact value (``values``, in the entry's own unit over
``span``) plus a last class "other", read as "the class's value, or the scalar when the class is other", with the
scalar's regression kept.

**Every arm is evaluated by the reference loss.** ``ProtoLoss.forward`` (training) is the arm's objective;
``hypothesis_losses`` and ``terms`` (what the dev metrics and ``compare`` read) stay ``ProposeLoss``'s, and
``BinnedV0`` writes each binned entry's read-out value into the entry's own column of the row, so the first 102
columns are a layout-1 row whatever the arm. Dev best-of-K is therefore the same measure in every arm.

**The prototype-only exception** (the package docstring): ``bin_targets`` computes a label, the smoothed bin weights of
a scalar that Rust wrote. Layout 2's bins come from ``encode``.

Layout 1 only: the offsets are ``model/layout.py``'s constants. Needs torch (the ``train`` group).
"""

from __future__ import annotations

import inspect
import math

import numpy as np
import torch
import torch.nn.functional as F
from torch import nn

from ..model import layout as L
from ..model.net import ProposeV0
from ..train.loss import ProposeLoss, huber
from ..train.metrics import DevMetrics

DEFAULT_ENTRIES = ("osc1.semi", "osc2.semi")


def _layout_kw(base: type, layout) -> dict:
    """``{"layout": layout}`` when the base class takes the seam's keyword (it does from MLW's seam commit on)."""
    return {"layout": layout} if "layout" in inspect.signature(base.__init__).parameters else {}


def entry_offsets(entries) -> list[int]:
    return [L.CONTINUOUS_NAMES.index(e) for e in entries]


# -- bins --------------------------------------------------------------------------------------------------------------


def bin_centres(bins: int) -> torch.Tensor:
    """The centres of ``bins`` equal bins over the normalised range 0-1."""
    return (torch.arange(bins, dtype=torch.float32) + 0.5) / bins


def bin_targets(value: torch.Tensor, bins: int, sigma: float) -> torch.Tensor:
    """Gaussian-smoothed bin weights of normalised values (``[...]`` -> ``[..., bins]``): the mass a normal
    distribution centred on the value with deviation ``sigma`` (a share of the range) puts in each bin, renormalised
    over the range. **The prototype-only label computation** (module docstring)."""
    edges = torch.arange(bins + 1, dtype=value.dtype, device=value.device) / bins
    z = (edges - value.unsqueeze(-1)) / (sigma * math.sqrt(2.0))
    cdf = 0.5 * (1.0 + torch.erf(z))
    w = (cdf[..., 1:] - cdf[..., :-1]).clamp_min(0.0)
    return w / w.sum(-1, keepdim=True).clamp_min(1e-12)


def interval_targets(value: torch.Tensor, values_norm: torch.Tensor, tol: float) -> torch.Tensor:
    """The interval class of normalised values (``[...]`` -> ``[...]``, a class index): the listed value within ``tol``
    of the label, else the last class, "other". **A prototype-only label computation**, as ``bin_targets`` is."""
    d = (value.unsqueeze(-1) - values_norm.to(value.device, value.dtype)).abs()
    near, idx = d.min(-1)
    return torch.where(near <= tol, idx, torch.full_like(idx, values_norm.numel()))


def bin_readout(logits: torch.Tensor, window: int = 1) -> torch.Tensor:
    """A value from bin logits (``[..., bins]`` -> ``[...]``): the expectation of the bin centres over the arg-max bin
    and ``window`` bins either side, renormalised. The arg-max picks the mode; the neighbours place the value inside
    it, which the smoothed labels teach."""
    bins = logits.shape[-1]
    centres = bin_centres(bins).to(logits.device, logits.dtype)
    top = logits.argmax(-1, keepdim=True)
    idx = torch.arange(bins, device=logits.device).expand_as(logits)
    near = (idx - top).abs() <= window
    p = torch.softmax(logits.masked_fill(~near, float("-inf")), dim=-1)
    return (p * centres).sum(-1)


def check_mode(mode: str, bins: int, values) -> str:
    if mode not in ("smooth", "interval"):
        raise ValueError(f"mode {mode!r}: \"smooth\" or \"interval\"")
    if mode == "interval" and len(values) != int(bins) - 1:
        raise ValueError(f"an interval group of {bins} classes lists {int(bins) - 1} values and keeps the last class for \"other\" (got {len(values)})")
    return mode


def normalised(values, span) -> torch.Tensor:
    lo, hi = float(span[0]), float(span[1])
    return torch.tensor([(float(v) - lo) / (hi - lo) for v in values], dtype=torch.float32)


class BinnedV0(ProposeV0):
    """propose v0 with ``bins`` logits per head for each of ``entries``, appended after the 102 columns:
    ``forward`` gives ``[B, K, 102 + bins * len(entries)]``, and the entries' own columns hold the bins' read-out
    (an interval group's only in evaluation mode: in training its column keeps the scalar the regression term trains).

    The bin layer is a second per-hypothesis matrix, drawn after everything ``ProposeV0`` draws, so the shared
    parameters start exactly as the regression arm's do with the same seed."""

    def __init__(self, cfg=None, layout=None, bins: int = 16, entries=DEFAULT_ENTRIES, window: int = 1, mode: str = "smooth", values=(), span=(-48.0, 48.0), **_ignored) -> None:
        super().__init__(cfg, **_layout_kw(ProposeV0, layout))
        self.mode = check_mode(mode, bins, values)
        self.bins = int(bins)
        self.entries = tuple(entries)
        self.window = int(window)
        self.register_buffer("values_norm", normalised(values, span), persistent=False)
        self.offsets = entry_offsets(self.entries)
        k, h1 = self.cfg.hypotheses, self.cfg.hyp_hidden
        n = self.bins * len(self.entries)
        self.bin_w = nn.Parameter(torch.empty(k, h1, n))
        self.bin_b = nn.Parameter(torch.zeros(k, n))
        with torch.no_grad():
            bound = 1.0 / h1**0.5
            self.bin_w.uniform_(-bound, bound)

    def heads(self, e: torch.Tensor) -> tuple[torch.Tensor, torch.Tensor]:
        hyp, conf = super().heads(e)
        k, h1 = self.cfg.hypotheses, self.cfg.hyp_hidden
        h = self.act(self.hyp_in(e)).reshape(e.shape[0], k, h1)
        logits = torch.matmul(h.transpose(0, 1), self.bin_w).transpose(0, 1) + self.bin_b  # [B, K, E * bins]
        cols = [hyp[..., j] for j in range(hyp.shape[-1])]
        for i, off in enumerate(self.offsets):
            group = logits[..., i * self.bins : (i + 1) * self.bins].detach()
            if self.mode == "interval":
                if self.training:
                    continue  # the scalar stays in its column, so its regression term trains it on every sample
                cls = group.argmax(-1)
                other = cls == self.bins - 1
                snap = self.values_norm.to(cols[off].dtype)[cls.clamp_max(self.bins - 2)]
                cols[off] = torch.where(other, cols[off], snap)
            else:
                cols[off] = bin_readout(group, self.window)
        return torch.cat([torch.stack(cols, -1), logits], dim=-1), conf

    # The seam's optional methods: the budgets with the bin layer counted.
    def exported_parameter_count(self) -> int:
        from ..model.net import exported_parameter_count

        return exported_parameter_count(self) + self.bin_w.numel() + self.bin_b.numel()

    def count_flops(self) -> int:
        from ..model.net import count_flops

        k, h1 = self.cfg.hypotheses, self.cfg.hyp_hidden
        n = self.bins * len(self.entries)
        return count_flops(self) + 2 * k * h1 * n + k * n

    def audit_ops(self) -> list[str]:
        return ["BinnedV0 is a prototype: its read-out (arg-max, a windowed softmax) is not written to ENTHMODL"]


# -- the loss ----------------------------------------------------------------------------------------------------------

# The 76 fields of a layout-1 row, in this order: 33 continuous, 16 depths, 7 groups, 4 flags, 16 cells.
N_CONT = L.CONTINUOUS[1] - L.CONTINUOUS[0]
N_DEPTH = L.DEPTH[1] - L.DEPTH[0]
N_FIELDS = N_CONT + N_DEPTH + len(L.GROUPS) + (L.STRUCTURE[1] - L.STRUCTURE[0]) + (L.PRESENCE[1] - L.PRESENCE[0])


def field_names() -> list[str]:
    names = list(L.CONTINUOUS_NAMES)
    names += [f"depth {s}->{d}" for s in L.ROUTE_SOURCES for d in L.ROUTE_DESTS]
    names += [g for g, _, _ in L.GROUPS]
    names += [f"{m}.enabled" for m in L.STRUCTURE_NAMES]
    names += [f"present {s}->{d}" for s in L.ROUTE_SOURCES for d in L.ROUTE_DESTS]
    return names


class ProtoLoss(ProposeLoss):
    """propose v0's loss with two switches, both off by default (then ``forward`` is ``ProposeLoss``'s, to rounding).

    ``bins`` > 0: each of ``entries`` is trained by a cross-entropy against its smoothed bin weights instead of the
    Huber term (the row then has the bin logits after column 102: ``BinnedV0``). The term is the KL divergence from the
    target, so a perfect fit costs 0 as a perfect regression does, times ``bin_weight``. With ``mode="interval"`` the
    entry keeps its Huber term and adds ``bin_weight`` times the cross-entropy of its interval class (a label within
    ``tol`` of a listed value has that value's class, any other the last class).

    ``field_average``: the total is the mean over the 76 fields of each field's own mean, taken over the samples of the
    batch that keep the field (a count below ``field_floor`` is raised to it, so a field seen once in a batch is not
    weighted by the whole batch). ``ProposeLoss`` divides each sample's sum by the sample's own count, so a field kept
    in 2 % of the samples moves the weights 50 times less than one kept in all of them. Which head wins a sample is
    still decided by the per-sample loss, so the arms differ in the gradient only.
    """

    def __init__(self, jnd_table, jnd_scale, cfg=None, layout=None, bins: int = 0, entries=DEFAULT_ENTRIES, sigma: float = 0.02, bin_weight: float = 1.0, field_average: bool = False, field_floor: float = 8.0, mode: str = "smooth", values=(), span=(-48.0, 48.0), tol: float = 0.125, **_ignored) -> None:
        super().__init__(jnd_table, jnd_scale, cfg, **_layout_kw(ProposeLoss, layout))
        self.mode = check_mode(mode, bins, values) if bins else "smooth"
        self.register_buffer("values_norm", normalised(values, span), persistent=False)
        self.tol = float(tol) / (float(span[1]) - float(span[0]))  # ``tol`` is in the entry's unit (half a JND step of a semi)
        if self.cfg.select_discrete_boost != 1.0:
            raise ValueError("ProtoLoss does not implement select_discrete_boost (the arms build on full-v0-b, where it is 1)")
        self.bins = int(bins)
        self.entries = tuple(entries)
        self.sigma = float(sigma)
        self.bin_weight = float(bin_weight)
        self.field_average = bool(field_average)
        self.field_floor = float(field_floor)
        self.offsets = entry_offsets(self.entries) if self.bins else []
        c = self.cfg
        w = [c.w_continuous] * N_CONT + [c.w_depth] * N_DEPTH + [c.w_categorical] * len(L.GROUPS)
        w += [c.w_structure] * (L.STRUCTURE[1] - L.STRUCTURE[0]) + [c.w_presence] * (L.PRESENCE[1] - L.PRESENCE[0])
        self.register_buffer("field_w", torch.tensor(w, dtype=torch.float32))
        self.register_buffer("swap_perm", torch.tensor(L.swap_permutation(), dtype=torch.long))

    # -- per-field terms ----------------------------------------------------------------------------------------------
    def fields(self, hyp: torch.Tensor, label: torch.Tensor, mask: torch.Tensor, arm: bool = True) -> tuple[torch.Tensor, torch.Tensor]:
        """Unweighted per-field terms ``[B, K, 76]`` and their mask ``[B, 1, 76]`` against one labelling. ``arm``: the
        binned entries' Huber terms are replaced by their bin terms (when the loss has bins)."""
        t = self.terms(hyp[..., : L.WIDTH], label, mask)
        d = self.cfg.huber_delta
        cont = huber(t["e_cont"], d)
        if arm and self.bins:
            cols = [cont[..., j] for j in range(N_CONT)]
            for i, off in enumerate(self.offsets):
                logits = hyp[..., L.WIDTH + i * self.bins : L.WIDTH + (i + 1) * self.bins]
                logp = F.log_softmax(logits, dim=-1)
                if self.mode == "interval":
                    # The class's cross-entropy beside the scalar's Huber term, which stays.
                    cls = interval_targets(label[:, off], self.values_norm, self.tol)  # [B]
                    ce = -logp.gather(-1, cls[:, None, None].expand(-1, logp.shape[1], 1)).squeeze(-1)
                    cols[off] = cols[off] + self.bin_weight * ce
                    continue
                target = bin_targets(label[:, off], self.bins, self.sigma).unsqueeze(1)  # [B, 1, bins]
                kl = (target * (torch.log(target.clamp_min(1e-12)) - logp)).sum(-1)
                cols[off] = self.bin_weight * kl
            cont = torch.stack(cols, -1)
        terms = torch.cat([cont, huber(t["e_depth"], d), t["ce"], t["bce_s"], t["bce_p"]], dim=-1)
        masks = torch.cat([t["m_cont"], t["m_depth"], t["m_cat"], t["m_s"], t["m_p"]], dim=-1)
        return terms, masks

    def arm_losses(self, hyp: torch.Tensor, label: torch.Tensor, mask: torch.Tensor, arm: bool = True) -> tuple[torch.Tensor, torch.Tensor, torch.Tensor, torch.Tensor]:
        """``(losses [B, K], swapped [B, K], terms [B, K, 76], masks [B, K, 76])``: the per-sample loss of each head
        under its better labelling (the LFO swap), and that labelling's per-field terms and masks."""
        ta, ma = self.fields(hyp, label, mask, arm)
        tb, mb = self.fields(hyp, label[:, self.swap_perm], mask[:, self.swap_perm], arm)
        la = (ta * ma * self.field_w).sum(-1) / ma.sum(-1).clamp_min(1.0)
        lb = (tb * mb * self.field_w).sum(-1) / mb.sum(-1).clamp_min(1.0)
        swapped = lb < la
        sw = swapped.unsqueeze(-1)
        return torch.where(swapped, lb, la), swapped, torch.where(sw, tb, ta), torch.where(sw, mb.expand_as(tb), ma.expand_as(ta))

    # -- training -----------------------------------------------------------------------------------------------------
    def forward(self, hyp: torch.Tensor, conf: torch.Tensor, label: torch.Tensor, mask: torch.Tensor, temperature: float = 0.0) -> dict[str, torch.Tensor]:
        hyp = hyp.float()
        conf = conf.float()
        losses, swapped, terms, masks = self.arm_losses(hyp, label.float(), mask.float())
        k = losses.shape[1]
        best, winner = losses.min(dim=1)
        with torch.no_grad():
            m = losses.mean()
            if self.training:
                self.running.copy_(0.99 * self.running + 0.01 * m if self._started else m)
                self._started = True
            s = self.running.clamp_min(1e-6)
            if temperature > 0.0:
                q = torch.softmax(-losses / (temperature * s), dim=1)
            else:
                q = F.one_hot(losses.argmin(dim=1), k).float()
            w = (1.0 - self.cfg.eps) * q + self.cfg.eps / k
            conf_target = torch.softmax(-losses / (self.cfg.conf_soft_tau * s), dim=1) if self.cfg.conf_soft_tau > 0 else winner
        if self.field_average:
            wk = w.unsqueeze(-1)  # [B, K, 1]
            num = (wk * terms * masks).sum(dim=(0, 1))  # [76]
            cnt = (wk * masks).sum(dim=(0, 1))
            hyp_loss = (self.field_w * num / cnt.clamp_min(self.field_floor)).sum() / N_FIELDS
        else:
            hyp_loss = (w * losses).sum(1).mean()
        conf_loss = F.cross_entropy(conf, conf_target)
        total = hyp_loss + self.cfg.conf_weight * conf_loss
        return {
            "total": total,
            "hyp": hyp_loss,
            "conf": conf_loss,
            "best": best.mean().detach(),
            "losses": losses.detach(),
            "winner": winner.detach(),
            "swapped": swapped.detach(),
        }


# -- the dev metrics ---------------------------------------------------------------------------------------------------


def discrete_code(hyp: torch.Tensor) -> torch.Tensor:
    """Each head's discrete decisions as today's decode reads them, ``[..., 27]``: the 7 groups' arg-max, the 4 flags
    and the 16 cells above 0 (``DevMetrics``'s code, in its order)."""
    s0, s1 = L.STRUCTURE
    p0, p1 = L.PRESENCE
    return torch.cat([torch.stack([hyp[..., a:b].argmax(-1) for _, a, b in L.GROUPS], -1), (hyp[..., s0:s1] > 0).long(), (hyp[..., p0:p1] > 0).long()], -1)


def label_code(label: torch.Tensor, mask: torch.Tensor) -> tuple[torch.Tensor, torch.Tensor]:
    """The label's code ``[B, 27]`` and which of its entries the mask keeps."""
    s0, s1 = L.STRUCTURE
    p0, p1 = L.PRESENCE
    code = torch.cat([torch.stack([label[:, a:b].argmax(-1) for _, a, b in L.GROUPS], -1), (label[:, s0:s1] > 0.5).long(), (label[:, p0:p1] > 0.5).long()], -1)
    kept = torch.cat([torch.stack([mask[:, a] for _, a, _ in L.GROUPS], -1), mask[:, s0:s1], mask[:, p0:p1]], -1) > 0.5
    return code, kept


class ProtoMetrics(DevMetrics):
    """``DevMetrics`` plus a ``"proto"`` block in the summary (and ``fa_best`` in the per-sample arrays):

    * ``head_similarity``: over the pairs of heads, the mean share of the 27 discrete decisions two heads agree on
      (``_kept``: of the decisions the sample's mask keeps); ``pairs_identical``: the share of pairs with one joint
      choice. 1.0 means the heads never differ on a discrete choice;
    * ``oracle_gap``: top-ranked minus best-of-K (what a perfect ranking would save), ``oracle_gap_mean``: mean-K minus
      best-of-K, and ``oracle_gap_rel``: that as a share of mean-K (0: the heads are interchangeable);
    * ``discrete_oracle``: some head has every kept discrete entry right (the LFO swap allowed); ``discrete_top``: the
      top-ranked head has; ``min_misses``: the fewest wrong kept entries of any head;
    * ``entries``: for ``osc1.semi`` and ``osc2.semi`` (the binned candidates), the error of the best and the
      top-ranked head in JND steps: the median, the shares within 1 and 4 JND (a quarter and one semitone), the share
      of errors of an octave (48 +- 4 JND), and whether some head is within 1 JND;
    * ``field_avg_best``: the best head's loss with every field weighted equally (each field's mean over the samples
      that keep it, then the mean over the 76 fields by the loss's weights), and the same per segment.
    """

    ENTRIES = DEFAULT_ENTRIES

    def reset(self) -> None:
        super().reset()
        self.p_sums: dict[str, float] = {}
        self.p_err: dict[str, dict[str, list]] = {e: {"best": [], "top": [], "any1": []} for e in self.ENTRIES}
        self.p_field = np.zeros((2, N_FIELDS))  # sum of terms, count
        self.p_rows: list[np.ndarray] = []  # per sample: the best head's masked terms [76] (for fa_best)
        self.p_masks: list[np.ndarray] = []

    def _add(self, key: str, value: float) -> None:
        self.p_sums[key] = self.p_sums.get(key, 0.0) + float(value)

    @torch.no_grad()
    def update(self, hyp: torch.Tensor, conf: torch.Tensor, label: torch.Tensor, mask: torch.Tensor) -> None:
        super().update(hyp, conf, label, mask)
        hyp, conf, label, mask = hyp.float(), conf.float(), label.float(), mask.float()
        b, k = hyp.shape[0], hyp.shape[1]
        ar = torch.arange(b, device=hyp.device)
        losses, swapped = self.loss.hypothesis_losses(hyp, label, mask)
        winner = losses.argmin(1)
        top = conf.argmax(1)

        # The heads' similarity on discrete choices.
        code = discrete_code(hyp)  # [B, K, 27]
        eq = (code.unsqueeze(2) == code.unsqueeze(1)).float()  # [B, K, K, 27]
        pairs = torch.triu(torch.ones(k, k, device=hyp.device), diagonal=1) > 0
        n_pairs = float(pairs.sum().item())
        lab, kept = label_code(label, mask)
        kf = kept.float()
        self._add("sim", eq.mean(-1)[:, pairs].sum().item() / n_pairs)
        self._add("sim_kept", ((eq * kf[:, None, None, :]).sum(-1) / kf.sum(-1).clamp_min(1.0)[:, None, None])[:, pairs].sum().item() / n_pairs)
        self._add("identical", eq.min(-1).values[:, pairs].sum().item() / n_pairs)

        # The discrete oracle: every kept entry right, as labelled or with the LFOs swapped.
        perm = torch.as_tensor(L.swap_permutation(), device=hyp.device)
        lab_s, kept_s = label_code(label[:, perm], mask[:, perm])
        miss = torch.minimum(((code != lab.unsqueeze(1)) & kept.unsqueeze(1)).sum(-1), ((code != lab_s.unsqueeze(1)) & kept_s.unsqueeze(1)).sum(-1))  # [B, K]
        self._add("disc_oracle", (miss.min(1).values == 0).sum().item())
        self._add("disc_top", (miss[ar, top] == 0).sum().item())
        self._add("min_misses", miss.min(1).values.float().sum().item())

        # The binned candidates' errors, in JND steps (the semis are not swapped entries).
        t = self.loss.terms(hyp[..., : L.WIDTH], label, mask)
        for name in self.ENTRIES:
            j = L.CONTINUOUS_NAMES.index(name)
            e = t["e_cont"][..., j].abs()  # [B, K]
            m = mask[:, j] > 0.5
            self.p_err[name]["best"].append(e[ar, winner][m].cpu().numpy())
            self.p_err[name]["top"].append(e[ar, top][m].cpu().numpy())
            self.p_err[name]["any1"].append((e.min(1).values <= 1.0)[m].cpu().numpy())

        # The best head's per-field terms under its own labelling.
        # The base loss returns which labelling won as an index (0 as labelled, 1 the LFO swap, the one `perm` is);
        # ProtoLoss.arm_losses returns a flag. Either way: was the winner's labelling the swapped one?
        sw = swapped[ar, winner] > 0
        lab_w = torch.where(sw.unsqueeze(1), label[:, perm], label)
        msk_w = torch.where(sw.unsqueeze(1), mask[:, perm], mask)
        tw = self.loss.terms(hyp[ar, winner][:, None, : L.WIDTH], lab_w, msk_w)
        d = self.loss.cfg.huber_delta
        terms = torch.cat([huber(tw["e_cont"], d), huber(tw["e_depth"], d), tw["ce"], tw["bce_s"], tw["bce_p"]], -1)[:, 0]
        masks = torch.cat([tw["m_cont"], tw["m_depth"], tw["m_cat"], tw["m_s"], tw["m_p"]], -1)[:, 0]
        self.p_field[0] += (terms * masks).sum(0).cpu().numpy()
        self.p_field[1] += masks.sum(0).cpu().numpy()
        if self.keep:
            self.p_rows.append((terms * masks).cpu().numpy().astype(np.float32))
            self.p_masks.append(masks.cpu().numpy().astype(np.float32))

    def _field_weights(self) -> np.ndarray:
        c = self.loss.cfg
        w = [c.w_continuous] * N_CONT + [c.w_depth] * N_DEPTH + [c.w_categorical] * len(L.GROUPS)
        return np.array(w + [c.w_structure] * (L.STRUCTURE[1] - L.STRUCTURE[0]) + [c.w_presence] * (L.PRESENCE[1] - L.PRESENCE[0]))

    def persample(self) -> dict[str, np.ndarray]:
        out = super().persample()
        if self.p_rows:
            rows = np.concatenate(self.p_rows)
            share = np.concatenate(self.p_masks).mean(0)  # each field's kept share of this dev set
            w = self._field_weights() / np.maximum(share, 1e-9) / N_FIELDS
            out["fa_best"] = (rows * np.where(share > 0, w, 0.0)).sum(1).astype(np.float32)
        return out

    def summary(self, per_entry: bool = True) -> dict:
        out = super().summary(per_entry)
        n = max(self.n, 1)
        s = self.p_sums
        proto: dict = {
            "head_similarity": s.get("sim", 0.0) / n,
            "head_similarity_kept": s.get("sim_kept", 0.0) / n,
            "pairs_identical": s.get("identical", 0.0) / n,
            "oracle_gap": out["loss_top"] - out["loss_best"],
            "oracle_gap_mean": out["loss_mean_k"] - out["loss_best"],
            "oracle_gap_rel": (out["loss_mean_k"] - out["loss_best"]) / max(out["loss_mean_k"], 1e-9),
            "discrete_oracle": s.get("disc_oracle", 0.0) / n,
            "discrete_top": s.get("disc_top", 0.0) / n,
            "min_misses": s.get("min_misses", 0.0) / n,
        }
        entries = {}
        for name, d in self.p_err.items():
            row = {}
            for which in ("best", "top"):
                e = np.concatenate(d[which]) if d[which] else np.zeros(0)
                if e.size:
                    row[which] = {
                        "median_jnd": float(np.median(e)),
                        "mean_jnd": float(e.mean()),
                        "within_1jnd": float((e <= 1).mean()),
                        "within_4jnd": float((e <= 4).mean()),
                        "octave_off": float(((e >= 44) & (e <= 52)).mean()),
                        "n": int(e.size),
                    }
            a = np.concatenate(d["any1"]) if d["any1"] else np.zeros(0)
            if a.size:
                row["some_head_within_1jnd"] = float(a.mean())
            entries[name] = row
        proto["entries"] = entries
        mean = self.p_field[0] / np.maximum(self.p_field[1], 1.0)
        w = self._field_weights()
        seen = self.p_field[1] > 0
        proto["field_avg_best"] = float((w * mean)[seen].sum() / N_FIELDS)
        seg = {"continuous": (0, N_CONT), "depth": (N_CONT, N_CONT + N_DEPTH), "categorical": (N_CONT + N_DEPTH, N_CONT + N_DEPTH + len(L.GROUPS))}
        seg["structure"] = (seg["categorical"][1], seg["categorical"][1] + 4)
        seg["presence"] = (seg["structure"][1], N_FIELDS)
        proto["field_mean_by_segment"] = {k: float(mean[a:b][seen[a:b]].mean()) if seen[a:b].any() else None for k, (a, b) in seg.items()}
        if per_entry:
            proto["field_mean"] = {name: (float(mean[i]) if seen[i] else None) for i, name in enumerate(field_names())}
            proto["field_kept_share"] = {name: float(self.p_field[1][i] / n) for i, name in enumerate(field_names())}
        out["proto"] = proto
        return out
