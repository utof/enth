"""Classes a test config names through the seam (lane MLW; ``enth_ml/train/seam.py``): stand-ins for lane MHP's
prototypes, which live outside ``enth_ml/model`` and ``enth_ml/train`` and are found by name."""

from __future__ import annotations

from enth_ml.model.net import ProposeV0
from enth_ml.train.loss import ProposeLoss
from enth_ml.train.metrics import DevMetrics


class ScaledV0(ProposeV0):
    """propose v0 with its confidence scaled: a different network, the same contract."""

    def __init__(self, cfg, layout=None, conf_scale: float = 1.0) -> None:
        super().__init__(cfg, layout=layout)
        self.conf_scale = conf_scale

    def forward(self, mel, context):
        hyp, conf = super().forward(mel, context)
        return hyp, conf * self.conf_scale


class WeightedLoss(ProposeLoss):
    """propose v0's loss with the total scaled: a different loss, the same contract."""

    def __init__(self, jnd_table, jnd_scale, cfg=None, layout=None, total_scale: float = 1.0) -> None:
        super().__init__(jnd_table, jnd_scale, cfg, layout=layout)
        self.total_scale = total_scale

    def forward(self, hyp, conf, label, mask, temperature: float = 0.0):
        r = super().forward(hyp, conf, label, mask, temperature)
        r["total"] = r["total"] * self.total_scale
        return r


class CountingMetrics(DevMetrics):
    """The dev metrics plus one number of its own, as an experiment's would add."""

    def summary(self, per_entry: bool = True) -> dict:
        out = super().summary(per_entry)
        out["proto"] = {"samples_counted": self.n}
        return out


NOT_A_CLASS = 3
