"""Lane MLW (S2b): the seam that lets a config name its model, loss and dev-metrics classes (``train/seam.py``)."""

from __future__ import annotations

import json
import pathlib
import tempfile
import unittest

from train_support import needs_torch

SEAM_KEYS = ("model_class", "loss_class", "metrics_class", "model_args", "loss_args")


@needs_torch
class Seam(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        import numpy as np

        from train_support import write_run

        cls.tmp = tempfile.TemporaryDirectory()
        cls.dir = pathlib.Path(cls.tmp.name)
        cls.train_dir = write_run(np, cls.dir / "train", "r3/train", 4, 16, 1)
        cls.dev_dir = write_run(np, cls.dir / "dev", "r3/dev", 2, 16, 2)

    @classmethod
    def tearDownClass(cls) -> None:
        cls.tmp.cleanup()

    def cfg(self, out: str, **kw):
        from enth_ml.model.net import ModelConfig
        from enth_ml.train.config import TrainConfig

        cfg = TrainConfig(
            train_dirs=[str(self.train_dir)],
            dev_dirs=[str(self.dev_dir)],
            out=str(self.dir / out),
            batch_size=8,
            workers=0,
            epochs=2,
            max_minutes=0.0,
            lr=3e-3,
            warmup_steps=5,
            log_every_steps=4,
            stats_shards=4,
            model=ModelConfig(stem=4, widths=(8, 8, 16, 16), blocks=(0, 1, 0, 1), embed=32, hyp_hidden=16, conf_hidden=16, hypotheses=4),
        )
        for k, v in kw.items():
            setattr(cfg, k, v)
        return cfg

    def test_a_config_without_the_keys_saves_none_of_them(self) -> None:
        from enth_ml.train import seam
        from enth_ml.train.config import TrainConfig

        cfg = self.cfg("unused")
        d = cfg.to_dict()
        for k in SEAM_KEYS:
            self.assertNotIn(k, d, "a key at its default stays out of config.json and run.json")
        self.assertTrue(seam.is_default(cfg))
        self.assertEqual(TrainConfig.from_dict(d).to_dict(), d)
        self.assertEqual(cfg.identity_diff(d), [])
        self.assertEqual(seam.class_names(cfg), {"model": seam.DEFAULT_MODEL, "loss": seam.DEFAULT_LOSS, "metrics": seam.DEFAULT_METRICS})
        # Every committed config is such a config.
        for toml in sorted((pathlib.Path(__file__).resolve().parents[1] / "enth_ml" / "train").glob("*.toml")):
            with self.subTest(config=toml.name):
                c = TrainConfig.load(toml)
                self.assertTrue(seam.is_default(c))
                self.assertFalse(set(SEAM_KEYS) & set(c.to_dict()))

    def test_the_default_classes_are_built_as_before(self) -> None:
        import torch

        from enth_ml.model.net import ProposeV0
        from enth_ml.train import seam
        from enth_ml.train.loss import ProposeLoss
        from enth_ml.train.metrics import DevMetrics
        from train_support import fake_jnd

        import numpy as np

        cfg = self.cfg("unused")
        torch.manual_seed(7)
        a = seam.build_model(cfg)
        after_a = torch.rand(1)
        torch.manual_seed(7)
        b = ProposeV0(cfg.model)
        after_b = torch.rand(1)
        self.assertIs(type(a), ProposeV0)
        self.assertTrue(torch.equal(after_a, after_b), "the same random draws were consumed")
        for (ka, va), (kb, vb) in zip(a.state_dict().items(), b.state_dict().items()):
            self.assertEqual(ka, kb)
            self.assertTrue(torch.equal(va, vb), ka)
        scale, table = fake_jnd(np)
        loss = seam.build_loss(cfg, table, scale)
        self.assertIs(type(loss), ProposeLoss)
        self.assertIs(loss.cfg, cfg.loss)
        self.assertIs(type(seam.build_metrics(cfg, loss, 4)), DevMetrics)

    def test_names_resolve_or_are_refused(self) -> None:
        from enth_ml.train import seam

        import seam_support

        self.assertIs(seam.resolve("seam_support:ScaledV0", seam.DEFAULT_MODEL), seam_support.ScaledV0)
        self.assertIs(seam.resolve("seam_support.ScaledV0", seam.DEFAULT_MODEL), seam_support.ScaledV0)
        for bad in ("seam_support:Missing", "no_such_module_xyz:Thing", "seam_support:NOT_A_CLASS", "JustAName"):
            with self.subTest(name=bad), self.assertRaises(ValueError):
                seam.resolve(bad, seam.DEFAULT_MODEL)

    def test_named_classes_train_checkpoint_resume_and_evaluate(self) -> None:
        import torch

        import seam_support
        from enth_ml.export.propose import load_checkpoint
        from enth_ml.train.config import TrainConfig, set_key
        from enth_ml.train.loop import evaluate_checkpoint, train

        # As a command line would give them: --set model_class=... --set model_args.conf_scale=0.5
        d = self.cfg("named", epochs=3).to_dict()
        for s in ("model_class=seam_support:ScaledV0", "loss_class=seam_support:WeightedLoss", "metrics_class=seam_support:CountingMetrics", "model_args.conf_scale=0.5", "loss_args.total_scale=2.0"):
            set_key(d, s)
        cfg = TrainConfig.from_dict(d)
        cfg.stop_at_step = 6
        s = train(cfg, device="cpu")
        self.assertEqual(s["state"], "stopped")
        out = pathlib.Path(cfg.out)
        saved = json.loads((out / "config.json").read_text())
        self.assertEqual(saved["model_class"], "seam_support:ScaledV0")
        self.assertEqual(saved["model_args"], {"conf_scale": 0.5})
        run = json.loads((out / "run.json").read_text())
        self.assertEqual(run["model"]["classes"], {"model": "seam_support:ScaledV0", "loss": "seam_support:WeightedLoss", "metrics": "seam_support:CountingMetrics"})
        # A resume must name the same classes: they are the run's identity, not operational keys.
        other = TrainConfig.from_dict(d | {"loss_class": ""})
        self.assertEqual(other.identity_diff(saved), ["loss_class"])
        with self.assertRaises(ValueError):
            train(other, device="cpu")
        cfg2 = TrainConfig.from_dict(d)
        s2 = train(cfg2, device="cpu")
        self.assertEqual(s2["state"], "finished")
        self.assertEqual(s2["last_eval"]["proto"], {"samples_counted": 32}, "the named metrics class wrote the dev record")
        model, state = load_checkpoint(out / "ckpt" / "best.pt")
        self.assertIs(type(model), seam_support.ScaledV0)
        self.assertEqual(model.conf_scale, 0.5)
        res = evaluate_checkpoint(out / "ckpt" / "best.pt", device="cpu")
        self.assertEqual(res["proto"], {"samples_counted": 32})
        self.assertTrue(torch.isfinite(torch.tensor(res["loss_best"])))

    def test_the_named_loss_changes_the_training(self) -> None:
        """The loop back-propagates the named loss's total, not ProposeLoss's: a scaled total moves the weights elsewhere."""
        import torch

        from enth_ml.train.config import TrainConfig
        from enth_ml.train.loop import train

        def weights(out: str, **extra) -> dict:
            cfg = TrainConfig.from_dict(self.cfg(out, epochs=1).to_dict() | extra)
            train(cfg, device="cpu")
            p = sorted((pathlib.Path(cfg.out) / "ckpt").glob("periodic-*.pt"))[-1]
            return torch.load(p, map_location="cpu", weights_only=False)["model"]

        base = weights("w-base")
        same = weights("w-same", loss_class="seam_support:WeightedLoss")  # total_scale 1: the same loss by another name
        moved = weights("w-moved", loss_class="seam_support:WeightedLoss", loss_args={"total_scale": 0.01})
        self.assertTrue(all(torch.equal(base[k], same[k]) for k in base))
        self.assertFalse(all(torch.equal(base[k], moved[k]) for k in base))


if __name__ == "__main__":
    unittest.main()
