"""propose v0's loss (docs/r3.md, "The model: propose v0", and the model contract's TR row).

Per hypothesis k, the loss of a sample is the masked sum of

(Offsets below are layout 1's; the loss reads them from the ``Layout`` it is given, ``model/layout.py``.)

* continuous values (offsets 0-32): a Huber loss (delta 1) on the error **in JND units**: the error divided by the
  just-noticeable step at the label's value, interpolated linearly from the manifest's 33 x 17 table (computed in Rust;
  we never re-implement ``ParamSpec``);
* route depths (86-101): a Huber loss on the error in steps of the manifest's scale (0.025, one 5 % step);
* categoricals (33-65): cross-entropy per group;
* structure (66-69) and route presence (70-85): binary cross-entropy on the logits;

divided by the number of terms that carry a loss (the mask decides: ``observable()``, the 2 s window's releases, an
absent route's depth). The two LFOs are symmetric, so each hypothesis takes the **minimum over the two permutations**
(the contract's swap, masks swapped too); in general, over every labelling the layout's list of interchangeable slots
allows (``Layout.swap_permutations``).

Over the Kₘ hypotheses: **winner-takes-all**, annealed then relaxed. Each sample's hypotheses are weighted by
``(1 - eps) * softmax(-L_k / (T * s)) + eps / K`` (``s`` a running mean of the loss, so ``T`` has no units), with the
temperature ``T`` annealed to 0 (hard WTA: the arg-min) and a floor ``eps`` that keeps every head learning (relaxed WTA).
The confidence head learns the hard winner by cross-entropy.

Lane TR2's options for the full run (defaults off): a positive-class weight on route presence; the confidence on soft
targets ``softmax(-L_k / (tau * s))`` from the per-head losses; and a **WTA selection that counts discrete misses more**
(``select_discrete_boost``): the weights ``q`` (and the hard winner) come from a selection loss whose categorical,
structure and presence terms are multiplied by the boost, while the gradient still flows through the training loss, so
a head is made responsible for the samples whose discrete choices it gets right and the heads can specialise on
discrete alternatives instead of agreeing on them.

**Layout 2 (lane MLW step 2).** Three more things, none of which a layout-1 run has, so its loss is unchanged:

* **interval classes** (the ``classes`` segments, lane MHP's ``snap`` arm, which won at T1 on 2026-12-05): each class
  group adds ``w_classes`` times its cross-entropy against the one-hot label Rust wrote (masked as the label says;
  the pad gives a ``ds1`` sample's ``osc`` classes no loss) to the sample's sum, beside its twin's Huber term, and like
  the arm it does not count as a term of its own;
* **negations** (the F3m judge's S1): the minimum is also taken over the label with a listed pair of shape items
  exchanged and that modulator's depths read as ``1 - n``, where the label's item is one of the two (``saw_up`` at
  depth d is ``saw_down`` at -d), with and without each swap: 2 negations x 1 swap give 8 labellings;
* **weights on the appended segments** (arm 6): ``w_new_structure`` and ``w_new_presence`` multiply the appended
  structure and presence terms, and ``new_pos_weight`` is their BCE weight of "on".
"""

from __future__ import annotations

from dataclasses import asdict, dataclass

import torch
import torch.nn.functional as F
from torch import nn

from ..model import layout as L


@dataclass
class LossConfig:
    w_continuous: float = 1.0
    w_depth: float = 1.0
    w_categorical: float = 2.0
    w_structure: float = 2.0
    w_presence: float = 1.0
    huber_delta: float = 1.0  # in JND units
    conf_weight: float = 0.2
    eps: float = 0.05  # relaxed WTA floor
    t_start: float = 1.0  # annealing temperature at step 0 (in units of the running mean loss)
    t_end: float = 0.01
    anneal_frac: float = 0.3  # share of the run over which T falls geometrically; hard WTA after it
    # Lane FTL: > 0 anneals over this many steps instead (absolute, whatever the run's length), so a proxy, a long run
    # and a cooldown branch share one temperature curve; 0 keeps anneal_frac (the share of the run's progress).
    anneal_steps: int = 0
    # Lane TR2 (the full run; every default keeps the pilot's behaviour):
    presence_pos_weight: float = 1.0  # BCE weight of a present route (the pilot's presence recall was 0.55)
    conf_soft_tau: float = 0.0  # > 0: the confidence learns softmax(-L_k / (tau * s)) instead of the hard winner
    select_discrete_boost: float = 1.0  # > 1: the WTA winner is chosen with the discrete terms weighted this much more
    # Lane MLW step 2 (layout 2; a layout without these entries ignores them, and each is left out of config.json while
    # at its default, so a layout-1 config writes the file it always wrote):
    w_classes: float = 3.0  # an interval-class group's cross-entropy, beside its twin's term (the snap arm's weight)
    w_new_structure: float = 1.0  # times w_structure on the appended structure entries (arm 6)
    w_new_presence: float = 1.0  # times w_presence on the appended presence entries, route and audio cells (arm 6)
    new_pos_weight: float = 0.0  # > 0: the BCE weight of "on" for the appended structure and presence entries (arm 6)

    #: The keys above left out of a saved config while at their default (``TrainConfig.to_dict``).
    OMIT_AT_DEFAULT = {"w_classes": 3.0, "w_new_structure": 1.0, "w_new_presence": 1.0, "new_pos_weight": 0.0}

    def to_dict(self) -> dict:
        return asdict(self)

    def temperature(self, progress: float, step: int | None = None) -> float:
        """T at ``progress`` in [0, 1] of the run (or, with ``anneal_steps``, at ``step``): geometric from ``t_start`` to
        ``t_end``, then 0 (hard)."""
        if self.anneal_steps > 0 and step is not None:
            if step >= self.anneal_steps:
                return 0.0
            r = step / self.anneal_steps
            return float(self.t_start * (self.t_end / self.t_start) ** r)
        if self.anneal_frac <= 0 or progress >= self.anneal_frac:
            return 0.0
        r = progress / self.anneal_frac
        return float(self.t_start * (self.t_end / self.t_start) ** r)


def take(x: torch.Tensor, ranges) -> torch.Tensor:
    """The entries of ``x``'s last axis in ``ranges`` (half-open, in row order): a slice when there is one range, as
    every kind of layout 1 has, else the slices concatenated."""
    if len(ranges) == 1:
        a, b = ranges[0]
        return x[..., a:b]
    if not ranges:
        return x[..., 0:0]
    return torch.cat([x[..., a:b] for a, b in ranges], dim=-1)


def huber(e: torch.Tensor, delta: float) -> torch.Tensor:
    a = e.abs()
    return torch.where(a <= delta, 0.5 * e * e, delta * (a - 0.5 * delta))


class ProposeLoss(nn.Module):
    """Per-hypothesis losses, the WTA weighting and the confidence loss."""

    def __init__(self, jnd_table, jnd_scale, cfg: LossConfig | None = None, layout: L.Layout | None = None) -> None:
        super().__init__()
        self.cfg = cfg or LossConfig()
        # The layout (read from the shard manifest; None is layout 1) says where each kind of entry sits, which
        # categorical groups there are and which slots are interchangeable. The JND table has one row per continuous
        # entry, in row order, and the scale one step per entry.
        lay = self.layout = layout or L.LAYOUT_1
        self._r = {k: lay.ranges(k) for k in L.KINDS}
        table = torch.as_tensor(jnd_table, dtype=torch.float32)
        scale = torch.as_tensor(jnd_scale, dtype=torch.float32)
        if table.shape != (lay.count("continuous"), 17) or scale.shape != (lay.width,):
            raise ValueError(f"JND table {tuple(table.shape)} and scale {tuple(scale.shape)} for layout {lay.id} ({lay.count('continuous')} continuous of {lay.width})")
        if not torch.all(table > 0) or not torch.all(scale > 0):
            raise ValueError("JND steps must be positive")
        self.register_buffer("table", table)
        self.register_buffer("depth_step", take(scale, self._r["depth"]).clone())
        self.jnd_scale = scale  # the whole scale (the metrics build the prefix's loss from it); not a buffer
        # Every labelling but the one as written: [P, W] (layout 1: the LFO swap alone, P = 1). ``perm`` is the first.
        perms = lay.swap_permutations()
        self.register_buffer("perms", torch.tensor(perms, dtype=torch.long).reshape(len(perms), lay.width))
        self.register_buffer("perm", torch.tensor(perms[0] if perms else list(range(lay.width)), dtype=torch.long))
        self.register_buffer("running", torch.tensor(0.0))
        self._started = False
        self.register_buffer("pos_weight", torch.full((lay.count("presence"),), float(self.cfg.presence_pos_weight)))
        groups = torch.zeros(len(lay.groups), lay.width, dtype=torch.bool)
        for g, (_, a, b) in enumerate(lay.groups):
            groups[g, a:b] = True
        self.register_buffer("groups", groups)
        # Layout 2 (none of this exists for layout 1): the negations, and the appended segments' weights.
        self.negations = []
        for n, (name, (a, b), depths) in enumerate(lay.negations):
            self.register_buffer(f"neg{n}_depths", torch.tensor(depths, dtype=torch.long), persistent=False)
            self.negations.append((name, a, b, f"neg{n}_depths"))
        for name in ("struct_w", "pres_w", "struct_pos"):
            self.register_buffer(name, None, persistent=False)
        if lay.appended:
            c = self.cfg
            new_s = [i >= lay.old_width for i in lay.indices("structure")]
            new_p = [i >= lay.old_width for i in lay.indices("presence")]
            if c.w_new_structure != 1.0:
                self.register_buffer("struct_w", torch.tensor([c.w_new_structure if x else 1.0 for x in new_s]), persistent=False)
            if c.w_new_presence != 1.0:
                self.register_buffer("pres_w", torch.tensor([c.w_new_presence if x else 1.0 for x in new_p]), persistent=False)
            if c.new_pos_weight > 0:
                self.register_buffer("struct_pos", torch.tensor([c.new_pos_weight if x else 1.0 for x in new_s]), persistent=False)
                self.pos_weight.copy_(torch.tensor([c.new_pos_weight if x else c.presence_pos_weight for x in new_p]))
        self._pos_on = self.cfg.presence_pos_weight != 1.0 or (lay.appended and self.cfg.new_pos_weight > 0)

    # -- JND --------------------------------------------------------------------------------------------------------
    def jnd_at(self, label_cont: torch.Tensor) -> torch.Tensor:
        """The JND step of each continuous entry at its label's value: ``label_cont`` [..., n] -> [..., n] (layout 1:
        n = 33)."""
        q = label_cont.clamp(0.0, 1.0) * 16.0
        lo = q.floor().clamp(max=15.0)
        frac = q - lo
        lo = lo.long()
        n = label_cont.shape[-1]
        t = self.table  # [n, 17]
        idx = torch.arange(n, device=label_cont.device)
        a = t[idx, lo]  # advanced indexing broadcasts idx over the leading axes
        b = t[idx, lo + 1]
        return a + (b - a) * frac

    # -- per-term losses --------------------------------------------------------------------------------------------
    def terms(self, hyp: torch.Tensor, label: torch.Tensor, mask: torch.Tensor) -> dict[str, torch.Tensor]:
        """Unweighted per-entry terms for ``hyp`` [B, K, W] against ``label``/``mask`` [B, W].

        Returns continuous and depth errors in JND units (signed), categorical cross-entropy per group, structure and
        presence BCE, and the matching masks [B, 1, n]. For layout 1: [B, K, 33], [B, K, 16], [B, K, 7], [B, K, 4] and
        [B, K, 16]. Each kind's entries are taken in row order (``take``: a slice when the kind is one range)."""
        rc, rd, rs, rp = (self._r[k] for k in ("continuous", "depth", "structure", "presence"))
        lab = label.unsqueeze(1)
        msk = mask.unsqueeze(1)
        jnd = self.jnd_at(take(label, rc)).unsqueeze(1)
        e_cont = (take(hyp, rc) - take(lab, rc)) / jnd
        e_depth = (take(hyp, rd) - take(lab, rd)) / self.depth_step
        ce = []
        gmask = []
        for _, a, b in self.layout.groups:
            logits = hyp[..., a:b]
            target = lab[..., a:b].argmax(-1).expand(logits.shape[:-1])
            ce.append(F.cross_entropy(logits.reshape(-1, b - a), target.reshape(-1), reduction="none").reshape(target.shape))
            gmask.append(msk[..., a])
        hs, hp = take(hyp, rs), take(hyp, rp)
        bce_s = F.binary_cross_entropy_with_logits(hs, take(lab, rs).expand_as(hs), reduction="none", pos_weight=self.struct_pos)
        pw = self.pos_weight if self._pos_on else None
        bce_p = F.binary_cross_entropy_with_logits(hp, take(lab, rp).expand_as(hp), reduction="none", pos_weight=pw)
        out = {
            "e_cont": e_cont,
            "e_depth": e_depth,
            "ce": torch.stack(ce, -1),
            "bce_s": bce_s,
            "bce_p": bce_p,
            "m_cont": take(msk, rc),
            "m_depth": take(msk, rd),
            "m_cat": torch.stack(gmask, -1),
            "m_s": take(msk, rs),
            "m_p": take(msk, rp),
        }
        if self.layout.classes:  # layout 2's interval classes: [B, K, groups] and [B, 1, groups]
            ce_c, m_c = [], []
            for _, a, b, _ in self.layout.classes:
                logits = hyp[..., a:b]
                target = lab[..., a:b].argmax(-1).expand(logits.shape[:-1])
                ce_c.append(F.cross_entropy(logits.reshape(-1, b - a), target.reshape(-1), reduction="none").reshape(target.shape))
                m_c.append(msk[..., a])
            out["ce_cls"] = torch.stack(ce_c, -1)
            out["m_cls"] = torch.stack(m_c, -1)
        return out

    def per_hypothesis(self, hyp: torch.Tensor, label: torch.Tensor, mask: torch.Tensor, discrete_boost: float = 1.0) -> torch.Tensor:
        """The loss of each hypothesis against one labelling: [B, K]. ``discrete_boost`` multiplies the categorical,
        structure and presence terms (the WTA selection loss; 1 is the training loss)."""
        c = self.cfg
        t = self.terms(hyp, label, mask)
        cont = c.w_continuous * (huber(t["e_cont"], c.huber_delta) * t["m_cont"]).sum(-1) + c.w_depth * (huber(t["e_depth"], c.huber_delta) * t["m_depth"]).sum(-1)
        s_terms = t["bce_s"] * t["m_s"] if self.struct_w is None else t["bce_s"] * t["m_s"] * self.struct_w
        p_terms = t["bce_p"] * t["m_p"] if self.pres_w is None else t["bce_p"] * t["m_p"] * self.pres_w
        disc = c.w_categorical * (t["ce"] * t["m_cat"]).sum(-1) + c.w_structure * s_terms.sum(-1) + c.w_presence * p_terms.sum(-1)
        if "ce_cls" in t:
            disc = disc + c.w_classes * (t["ce_cls"] * t["m_cls"]).sum(-1)
        den = t["m_cont"].sum(-1) + t["m_depth"].sum(-1) + t["m_cat"].sum(-1) + t["m_s"].sum(-1) + t["m_p"].sum(-1)
        num = cont + disc if discrete_boost == 1.0 else cont + discrete_boost * disc
        return num / den.clamp_min(1.0)

    def negate(self, label: torch.Tensor, a: int, b: int, depths: torch.Tensor) -> torch.Tensor:
        """``label`` [B, W] with items ``a`` and ``b`` exchanged and ``depths`` read as ``1 - n``, on the samples whose
        label is item ``a`` or ``b``; the others as they are (a listed negation, ``Layout.negations``)."""
        on = ((label[:, a] > 0.5) | (label[:, b] > 0.5)).unsqueeze(1)
        out = label.clone()
        ab = torch.tensor([a, b], device=label.device)
        out[:, ab] = torch.where(on, label[:, ab.flip(0)], label[:, ab])
        out[:, depths] = torch.where(on, 1.0 - label[:, depths], label[:, depths])
        return out

    def labellings(self, label: torch.Tensor, mask: torch.Tensor) -> list[tuple[torch.Tensor, torch.Tensor]]:
        """Every labelling of each sample the loss takes the minimum over, the first as written: the label with each
        subset of the listed negations applied, then each of those under every listed swap (``perms``). Layout 1: as
        written and the LFO swap (``label[:, perm]``), as always."""
        base = [(label, mask)]
        for _, a, b, buf in self.negations:
            depths = getattr(self, buf)
            base = base + [(self.negate(lab, a, b, depths), msk) for lab, msk in base]
        return base + [(lab[:, perm], msk[:, perm]) for perm in self.perms for lab, msk in base]

    def hypothesis_losses(self, hyp: torch.Tensor, label: torch.Tensor, mask: torch.Tensor, discrete_boost: float = 1.0) -> tuple[torch.Tensor, torch.Tensor]:
        """[B, K] losses with the minimum taken over the labellings the layout's interchangeable slots and negations
        allow (``labellings``), and which one won: 0 as labelled, p for ``labellings(...)[p]`` (layout 1: 1 is the LFO
        swap, ``perms[0]``). A tie keeps the earlier one."""
        labs = self.labellings(label, mask)
        best = self.per_hypothesis(hyp, labs[0][0], labs[0][1], discrete_boost)
        which = torch.zeros(best.shape, dtype=torch.long, device=best.device)
        for p, (lab, msk) in enumerate(labs[1:]):
            b = self.per_hypothesis(hyp, lab, msk, discrete_boost)
            better = b < best
            best = torch.where(better, b, best)
            which = torch.where(better, p + 1, which)
        return best, which

    def forward(self, hyp: torch.Tensor, conf: torch.Tensor, label: torch.Tensor, mask: torch.Tensor, temperature: float = 0.0) -> dict[str, torch.Tensor]:
        hyp = hyp.float()
        conf = conf.float()
        losses, swapped = self.hypothesis_losses(hyp, label.float(), mask.float())
        k = losses.shape[1]
        best, winner = losses.min(dim=1)
        with torch.no_grad():
            m = losses.mean()
            if self.training:
                # No .item(): a host sync every step would stall the GPU queue.
                self.running.copy_(0.99 * self.running + 0.01 * m if self._started else m)
                self._started = True
            s = self.running.clamp_min(1e-6)
            boost = self.cfg.select_discrete_boost
            sel = losses if boost == 1.0 else self.hypothesis_losses(hyp, label.float(), mask.float(), boost)[0]
            if temperature > 0.0:
                q = torch.softmax(-sel / (temperature * s * (1.0 if boost == 1.0 else boost)), dim=1)
            else:
                q = F.one_hot(sel.argmin(dim=1), k).float()
            w = (1.0 - self.cfg.eps) * q + self.cfg.eps / k
            conf_target = torch.softmax(-losses / (self.cfg.conf_soft_tau * s), dim=1) if self.cfg.conf_soft_tau > 0 else winner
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
