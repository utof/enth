"""The seam between a run's config and the classes it trains (lane MLW, S2b): a config may name the model class, the
loss class and the dev-metrics class, so an experiment (lane MHP's head prototypes in ``enth_ml/proto/``) trains through
the same loop, checkpoints, ``smoke``, ``eval`` and ``compare`` without editing them.

    model_class = "enth_ml.proto.heads:BinnedV0"       # "" (the default): enth_ml.model.net:ProposeV0
    loss_class = "enth_ml.proto.loss:FieldAveraged"    # "": enth_ml.train.loss:ProposeLoss
    metrics_class = "enth_ml.proto.metrics:Extra"      # "": enth_ml.train.metrics:DevMetrics
    [model_args]                                        # free keywords for the model class (default: none)
    [loss_args]                                         # free keywords for the loss class (default: none)

A name is ``package.module:Class`` (or ``package.module.Class``). **A config with none of these keys builds exactly
what it built before the seam** (the same constructors with the same arguments, so the same random draws), and its
``config.json`` and ``run.json`` hold no new key (``TrainConfig.to_dict`` leaves a key at its default out).

What a class must offer (the defaults are the reference; subclassing them is the short way):

* **model:** ``Model(cfg: ModelConfig, layout=None, **model_args)``, an ``nn.Module`` with ``cfg``,
  ``set_standardisation(mel_mean, mel_std, ctx_mean, ctx_std)``, ``trunk_shape`` and
  ``forward(mel [B, 3, 128, 64], context [B, 5]) -> (hypotheses [B, K, W], confidence [B, K])`` with ``K =
  cfg.hypotheses`` and ``W = cfg.width``. Optional methods ``exported_parameter_count()``, ``count_flops()`` and
  ``audit_ops()`` replace ``net``'s functions of those names (which know ``ProposeV0`` only); without them a class
  that is not a ``ProposeV0`` gets ``None`` in ``run.json`` and fails ``smoke``'s budget check. Export
  (``export/propose.py``) writes ``ProposeV0``'s graph only.
* **loss:** ``Loss(jnd_table, jnd_scale, cfg: LossConfig, layout=None, **loss_args)``, an ``nn.Module`` whose
  ``forward(hyp, conf, label, mask, temperature=0.0)`` returns a dict with ``total`` (the scalar that is
  back-propagated), ``hyp``, ``conf``, ``best`` (scalars, logged), ``losses`` [B, K], ``winner`` [B] and ``swapped``;
  with a ``running`` buffer and ``_started`` (the checkpoint keeps both), and ``hypothesis_losses``, ``terms``,
  ``perms`` and ``layout`` as ``DevMetrics`` reads them.
* **metrics:** ``Metrics(loss, k, persample=False)`` with ``update(hyp, conf, label, mask)``, ``summary(per_entry)``
  (a JSON-able dict holding at least ``loss_best``, ``loss_top``, ``loss_mean_k``, ``conf_top1``, ``wta``, ``discrete``
  and ``best``, which the loop's log lines read) and ``persample()``.

``layout`` is the ``model.layout.Layout`` the data was written for (read from the shard manifest's layout block);
``None`` means layout 1. The loop sets ``cfg.model.width`` to the layout's width before it builds anything, so a class
reads the row's width from either. A class that hard-codes layout 1's offsets should refuse another layout.
"""

from __future__ import annotations

import importlib

DEFAULT_MODEL = "enth_ml.model.net:ProposeV0"
DEFAULT_LOSS = "enth_ml.train.loss:ProposeLoss"
DEFAULT_METRICS = "enth_ml.train.metrics:DevMetrics"


def resolve(name: str, default: str) -> type:
    """The class ``name`` names (``package.module:Class`` or ``package.module.Class``); ``default`` when empty."""
    spec = name or default
    module, sep, attr = spec.partition(":")
    if not sep:
        module, _, attr = spec.rpartition(".")
    if not module or not attr:
        raise ValueError(f"class name {spec!r}: expected package.module:Class")
    try:
        obj = getattr(importlib.import_module(module), attr)
    except (ImportError, AttributeError) as err:
        raise ValueError(f"class name {spec!r} does not resolve: {err}") from err
    if not isinstance(obj, type):
        raise ValueError(f"{spec!r} is not a class")
    return obj


def class_names(cfg) -> dict:
    """What a run manifest records of the seam: the three classes by their full names."""
    out = {}
    for key, default in (("model", DEFAULT_MODEL), ("loss", DEFAULT_LOSS), ("metrics", DEFAULT_METRICS)):
        c = resolve(getattr(cfg, f"{key}_class"), default)
        out[key] = f"{c.__module__}:{c.__qualname__}"
    return out


def is_default(cfg) -> bool:
    """True when the config names no class and no class keyword: the run is one every earlier config could describe."""
    return not (cfg.model_class or cfg.loss_class or cfg.metrics_class or cfg.model_args or cfg.loss_args)


def build_model(cfg, layout=None):
    """The config's model (``cfg`` is a ``TrainConfig``) for ``layout`` (a ``model.layout.Layout``; None: layout 1).
    The default call is ``ProposeV0(cfg.model, layout=layout)``."""
    cls = resolve(cfg.model_class, DEFAULT_MODEL)
    return cls(cfg.model, layout=layout, **cfg.model_args)


def build_loss(cfg, jnd_table, jnd_scale, layout=None):
    """The config's loss for ``layout``. The default call is ``ProposeLoss(jnd_table, jnd_scale, cfg.loss,
    layout=layout)``."""
    cls = resolve(cfg.loss_class, DEFAULT_LOSS)
    return cls(jnd_table, jnd_scale, cfg.loss, layout=layout, **cfg.loss_args)


def build_metrics(cfg, loss_fn, k: int, persample: bool = False):
    """The config's dev metrics. The default call is ``DevMetrics(loss_fn, k, persample=persample)``, as before."""
    return resolve(cfg.metrics_class, DEFAULT_METRICS)(loss_fn, k, persample=persample)


def _own_or(model, name: str, fn):
    own = getattr(model, name, None)
    if callable(own):
        return own()
    from ..model.net import ProposeV0

    if isinstance(model, ProposeV0):
        return fn(model)
    return None  # a class that is not a ProposeV0 and does not say: unknown, not a crash mid-run


def exported_parameter_count(model):
    from ..model import net

    return _own_or(model, "exported_parameter_count", net.exported_parameter_count)


def count_flops(model):
    from ..model import net

    return _own_or(model, "count_flops", net.count_flops)


def audit_ops(model):
    """Op-set problems (a list, empty when exportable); ``None`` when the class cannot say."""
    from ..model import net

    return _own_or(model, "audit_ops", net.audit_ops)
