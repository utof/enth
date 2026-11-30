"""Lane MHP: the T1 arms' classes (``enth_ml/proto/heads.py``) and their run through lane MLW's seam."""

from __future__ import annotations

import json
import pathlib
import tempfile
import unittest

from train_support import needs_torch

TINY = dict(stem=4, widths=(8, 8, 16, 16), blocks=(0, 1, 0, 1), embed=32, hyp_hidden=16, conf_hidden=16, hypotheses=4)


def batch(np, torch, n: int = 12, seed: int = 3):
    from train_support import fake_samples

    a = fake_samples(np, n, seed)
    return {k: torch.from_numpy(a[k]) for k in ("mel", "context", "label", "mask")}


@needs_torch
class Bins(unittest.TestCase):
    def test_targets_are_distributions_around_the_value(self) -> None:
        import torch

        from enth_ml.proto.heads import bin_centres, bin_targets

        v = torch.tensor([0.0, 0.03125, 0.5, 0.51, 0.999, 1.0])
        for sigma in (0.02, 0.047):
            t = bin_targets(v, 16, sigma)
            self.assertEqual(tuple(t.shape), (6, 16))
            self.assertTrue(torch.allclose(t.sum(-1), torch.ones(6), atol=1e-6))
            self.assertEqual(t.argmax(-1).tolist()[1], 0)
            self.assertEqual(t.argmax(-1).tolist()[3], 8)
            self.assertEqual(t.argmax(-1).tolist()[5], 15)
        # A value on an edge splits its weight between the two bins.
        t = bin_targets(torch.tensor([0.5]), 16, 0.02)[0]
        self.assertAlmostEqual(float(t[7]), float(t[8]), places=6)
        self.assertEqual(tuple(bin_centres(16).shape), (16,))

    def test_the_readout_inverts_the_smoothed_label(self) -> None:
        import torch

        from enth_ml.proto.heads import bin_readout, bin_targets

        v = torch.linspace(0.25, 0.75, 400)  # the semis' middle half, +-24 semitones
        worst = {}
        for sigma in (0.02, 0.047):
            logits = torch.log(bin_targets(v, 16, sigma).clamp_min(1e-30))
            worst[sigma] = float((bin_readout(logits, window=2) - v).abs().max())
        # A deviation of 0.75 bins reads back within 0.4 of a JND step of a semi (0.0026); 0.32 bins does not.
        self.assertLess(worst[0.047], 0.001)
        self.assertGreater(worst[0.02], 0.0026)
        self.assertLess(worst[0.02], 0.02)
        # Near an end of the range the renormalised label is one-sided, and the read-out is pulled inwards.
        edge = torch.tensor([0.05])
        got = bin_readout(torch.log(bin_targets(edge, 16, 0.047).clamp_min(1e-30)), window=2)
        self.assertGreater(float(got - edge), 0.004)

    def test_the_readout_follows_the_larger_mode(self) -> None:
        import torch

        from enth_ml.proto.heads import bin_readout, bin_targets

        lo, hi = 8.5 / 16, 12.5 / 16  # two modes four bins (two octaves) apart
        for sigma, window in ((0.02, 1), (0.047, 2)):
            two = 0.6 * bin_targets(torch.tensor([hi]), 16, sigma) + 0.4 * bin_targets(torch.tensor([lo]), 16, sigma)
            got = float(bin_readout(torch.log(two.clamp_min(1e-30)), window=window)[0])
            self.assertAlmostEqual(got, hi, delta=0.01)  # the larger mode, not the mean of the two (0.68)
        # One octave is two bins of 16 over +-48 semitones: at 0.75 of a bin the two modes' labels overlap, and the
        # read-out lands between them (a finding the note reports; narrower labels keep them apart).
        near = 0.6 * bin_targets(torch.tensor([10.5 / 16]), 16, 0.047) + 0.4 * bin_targets(torch.tensor([8.5 / 16]), 16, 0.047)
        self.assertLess(float(bin_readout(torch.log(near.clamp_min(1e-30)), window=2)[0]), 10.5 / 16 - 0.02)
        sharp = 0.6 * bin_targets(torch.tensor([10.5 / 16]), 16, 0.02) + 0.4 * bin_targets(torch.tensor([8.5 / 16]), 16, 0.02)
        self.assertAlmostEqual(float(bin_readout(torch.log(sharp.clamp_min(1e-30)), window=1)[0]), 10.5 / 16, delta=0.005)


    def test_interval_classes(self) -> None:
        import torch

        from enth_ml.proto.heads import check_mode, interval_targets, normalised

        values = normalised([0, 12, -12], (-48, 48))
        self.assertEqual(values.tolist(), [0.5, 0.625, 0.375])
        semis = torch.tensor([0.0, 0.1, 0.2, 12.0, 11.9, -12.0, 7.0, -48.0])
        cls = interval_targets((semis + 48) / 96, values, 0.125 / 96)
        self.assertEqual(cls.tolist(), [0, 0, 3, 1, 1, 2, 3, 3])  # within half a JND step of a listed value, else "other"
        with self.assertRaises(ValueError):
            check_mode("interval", 16, [0, 12])
        with self.assertRaises(ValueError):
            check_mode("nearest", 16, [])


@needs_torch
class Model(unittest.TestCase):
    def test_an_interval_group_snaps_or_keeps_the_scalar(self) -> None:
        import numpy as np
        import torch

        from enth_ml.model import layout as L
        from enth_ml.model.net import ModelConfig, ProposeV0
        from enth_ml.proto.heads import BinnedV0

        cfg = ModelConfig(**TINY)
        torch.manual_seed(5)
        a = ProposeV0(cfg).eval()
        torch.manual_seed(5)
        b = BinnedV0(cfg, bins=4, mode="interval", values=[0, 12, -12]).eval()
        x = batch(np, torch)
        with torch.no_grad():
            ha, _ = a(x["mel"], x["context"])
            hb, _ = b(x["mel"], x["context"])
        self.assertEqual(tuple(hb.shape), (12, 4, L.WIDTH + 8))
        seen = set()
        for i, name in enumerate(("osc1.semi", "osc2.semi")):
            off = L.CONTINUOUS_NAMES.index(name)
            cls = hb[..., L.WIDTH + 4 * i : L.WIDTH + 4 * (i + 1)].argmax(-1)
            want = torch.where(cls == 3, ha[..., off], torch.tensor([0.5, 0.625, 0.375, 0.0])[cls])
            self.assertTrue(torch.equal(hb[..., off], want))
            seen |= set(cls.flatten().tolist())
        self.assertGreater(len(seen), 1)
        # In training mode the scalar stays in its column (its regression term trains it); the classes follow it.
        torch.manual_seed(5)
        a2 = ProposeV0(cfg).train()
        torch.manual_seed(5)
        b2 = BinnedV0(cfg, bins=4, mode="interval", values=[0, 12, -12]).train()
        ha2, _ = a2(x["mel"], x["context"])
        hb2, _ = b2(x["mel"], x["context"])
        self.assertTrue(torch.equal(ha2, hb2[..., : L.WIDTH]))
        hb2[..., L.CONTINUOUS_NAMES.index("osc1.semi")].sum().backward()
        self.assertGreater(float(b2.hyp_w.grad.abs().sum()), 0.0)

    def test_the_shared_weights_start_as_propose_v0s(self) -> None:
        import torch

        from enth_ml.model.net import ModelConfig, ProposeV0
        from enth_ml.proto.heads import BinnedV0

        cfg = ModelConfig(**TINY)
        torch.manual_seed(5)
        a = ProposeV0(cfg)
        torch.manual_seed(5)
        b = BinnedV0(cfg, bins=16)
        sa, sb = a.state_dict(), b.state_dict()
        for k, v in sa.items():
            self.assertTrue(torch.equal(v, sb[k]), k)
        self.assertEqual(set(sb) - set(sa), {"bin_w", "bin_b"})
        self.assertEqual(b.exported_parameter_count() - a.cfg.hypotheses * (a.cfg.hyp_hidden + 1) * 32, __import__("enth_ml.model.net", fromlist=["x"]).exported_parameter_count(a))

    def test_the_row_is_layout_1_then_the_bins(self) -> None:
        import numpy as np
        import torch

        from enth_ml.model import layout as L
        from enth_ml.model.net import ModelConfig, ProposeV0
        from enth_ml.proto.heads import BinnedV0, bin_readout

        cfg = ModelConfig(**TINY)
        torch.manual_seed(5)
        a = ProposeV0(cfg).eval()
        torch.manual_seed(5)
        b = BinnedV0(cfg, bins=16).eval()
        x = batch(np, torch)
        with torch.no_grad():
            ha, ca = a(x["mel"], x["context"])
            hb, cb = b(x["mel"], x["context"])
        self.assertEqual(tuple(hb.shape), (12, 4, L.WIDTH + 32))
        self.assertTrue(torch.equal(ca, cb))
        binned = [L.CONTINUOUS_NAMES.index(e) for e in ("osc1.semi", "osc2.semi")]
        others = [j for j in range(L.WIDTH) if j not in binned]
        self.assertTrue(torch.equal(ha[..., others], hb[..., others]))
        for i, off in enumerate(binned):
            want = bin_readout(hb[..., L.WIDTH + 16 * i : L.WIDTH + 16 * (i + 1)], 1)
            self.assertTrue(torch.equal(hb[..., off], want))
            self.assertTrue(bool(((hb[..., off] >= 0) & (hb[..., off] <= 1)).all()))


@needs_torch
class Loss(unittest.TestCase):
    def setUp(self) -> None:
        import numpy as np
        import torch

        from train_support import fake_jnd

        self.np, self.torch = np, torch
        self.scale, self.table = fake_jnd(np)
        self.x = batch(np, torch, 16, 4)
        g = torch.Generator().manual_seed(1)
        self.hyp = torch.randn(16, 4, 102, generator=g)
        self.hyp[..., :33] = torch.sigmoid(self.hyp[..., :33])
        self.hyp[..., 86:] = torch.sigmoid(self.hyp[..., 86:])
        self.conf = torch.randn(16, 4, generator=g)

    def losses(self, **kw):
        from enth_ml.proto.heads import ProtoLoss
        from enth_ml.train.loss import LossConfig, ProposeLoss

        cfg = LossConfig(w_categorical=3.0, w_presence=2.0, presence_pos_weight=2.0, conf_soft_tau=0.1)
        return ProposeLoss(self.table, self.scale, cfg), ProtoLoss(self.table, self.scale, cfg, **kw)

    def test_with_both_switches_off_it_is_the_reference_loss(self) -> None:
        ref, proto = self.losses()
        for temperature in (0.0, 0.5):
            a = ref(self.hyp, self.conf, self.x["label"], self.x["mask"], temperature)
            b = proto(self.hyp, self.conf, self.x["label"], self.x["mask"], temperature)
            for k in ("total", "hyp", "conf", "best", "losses"):
                self.assertTrue(self.torch.allclose(a[k], b[k], rtol=1e-5, atol=1e-6), k)
            self.assertTrue(self.torch.equal(a["winner"], b["winner"]))
            self.assertTrue(self.torch.equal(a["swapped"], b["swapped"]))

    def test_evaluation_is_the_reference_loss_in_every_arm(self) -> None:
        ref, proto = self.losses(bins=16, field_average=True)
        hyp = self.torch.cat([self.hyp, self.torch.randn(16, 4, 32)], -1)
        a, sa = ref.hypothesis_losses(self.hyp, self.x["label"], self.x["mask"])
        b, sb = proto.hypothesis_losses(hyp, self.x["label"], self.x["mask"])
        self.assertTrue(self.torch.equal(a, b))
        self.assertTrue(self.torch.equal(sa, sb))

    def test_the_bin_term_replaces_the_huber_term(self) -> None:
        from enth_ml.model import layout as L
        from enth_ml.proto.heads import bin_targets

        _, proto = self.losses(bins=16, sigma=0.047)
        label, mask = self.x["label"], self.x["mask"]
        j1, j2 = L.CONTINUOUS_NAMES.index("osc1.semi"), L.CONTINUOUS_NAMES.index("osc2.semi")
        # Perfect bin logits: the two terms are 0 whatever the scalar columns hold.
        perfect = self.torch.cat([self.torch.log(bin_targets(label[:, j], 16, 0.047).clamp_min(1e-30)) for j in (j1, j2)], -1)
        hyp = self.torch.cat([self.hyp, perfect.unsqueeze(1).expand(-1, 4, -1)], -1)
        terms, _ = proto.fields(hyp, label, mask)
        self.assertLess(float(terms[..., j1].abs().max()), 1e-5)
        self.assertLess(float(terms[..., j2].abs().max()), 1e-5)
        moved = hyp.clone()
        moved[..., j1] = 1.0 - moved[..., j1]
        self.assertTrue(self.torch.equal(proto.fields(moved, label, mask)[0], terms))
        # Uniform logits cost the divergence from the target, the same for every head.
        flat = self.torch.cat([self.hyp, self.torch.zeros(16, 4, 32)], -1)
        t2, _ = proto.fields(flat, label, mask)
        self.assertGreater(float(t2[..., j1].min()), 0.5)
        # The gradient reaches the bin logits and not the scalar columns.
        flat.requires_grad_(True)
        proto(flat, self.conf, label, mask)["total"].backward()
        self.assertGreater(float(flat.grad[..., 102:118].abs().sum()), 0.0)
        self.assertEqual(float(flat.grad[..., j1].abs().sum()), 0.0)

    def test_an_interval_class_adds_to_the_huber_term(self) -> None:
        from enth_ml.model import layout as L

        ref, proto = self.losses(bins=4, mode="interval", values=[0, 12, -12], bin_weight=3.0)
        label, mask = self.x["label"].clone(), self.x["mask"]
        j1 = L.CONTINUOUS_NAMES.index("osc1.semi")
        label[:8, j1] = 0.625  # exactly +12
        hyp = self.torch.cat([self.hyp, self.torch.zeros(16, 4, 8)], -1)
        hyp[..., 102 + 1] = 9.0  # every head says "+12" for osc1.semi
        plain, _ = proto.fields(hyp, label, mask, arm=False)
        arm, _ = proto.fields(hyp, label, mask)
        extra = arm[..., j1] - plain[..., j1]
        self.assertLess(float(extra[:8].max()), 0.01)  # right class: next to nothing added
        self.assertGreater(float(extra[8:].min()), 3.0 * 8.0)  # wrong class at a margin of 9
        others = [j for j in range(76) if j not in (j1, L.CONTINUOUS_NAMES.index("osc2.semi"))]
        self.assertTrue(self.torch.equal(arm[..., others], plain[..., others]))

    def test_field_averaging_weights_a_field_by_its_own_count(self) -> None:
        from enth_ml.proto.heads import N_FIELDS

        _, proto = self.losses(field_average=True, field_floor=1.0)
        label, mask = self.x["label"].clone(), self.x["mask"].clone()
        out = proto(self.hyp, self.conf, label, mask)
        losses, swapped, terms, masks = proto.arm_losses(self.hyp, label, mask)
        k = losses.shape[1]
        w = 0.95 * self.torch.nn.functional.one_hot(losses.argmin(1), k).float() + 0.05 / k
        want = 0.0
        for f in range(N_FIELDS):
            cnt = float((w * masks[..., f]).sum())
            if cnt > 0:
                want += float(proto.field_w[f]) * float((w * terms[..., f] * masks[..., f]).sum()) / max(cnt, 1.0)
        self.assertAlmostEqual(float(out["hyp"]), want / N_FIELDS, places=4)
        # A field kept by one sample moves the total as much as one kept by all: the reference loss gives it 1/16.
        ref, _ = self.losses()
        rare = mask.clone()
        rare[1:, 10] = 0.0  # filter1.cutoff kept by the first sample only
        g = {}
        for name, fn in (("ref", ref), ("field", proto)):
            h = self.hyp.clone().requires_grad_(True)
            fn(h, self.conf, label, rare)["total"].backward()
            g[name] = float(h.grad[0, :, 10].abs().sum()) / float(h.grad[:, :, 11].abs().sum())
        self.assertGreater(g["field"], 4.0 * g["ref"])

    def test_the_boosted_selection_is_refused(self) -> None:
        from enth_ml.proto.heads import ProtoLoss
        from enth_ml.train.loss import LossConfig

        with self.assertRaises(ValueError):
            ProtoLoss(self.table, self.scale, LossConfig(select_discrete_boost=3.0))


@needs_torch
class Metrics(unittest.TestCase):
    def test_identical_heads_are_similar_and_have_no_gap(self) -> None:
        import numpy as np
        import torch

        from enth_ml.proto.heads import ProtoLoss, ProtoMetrics
        from enth_ml.train.loss import LossConfig
        from train_support import fake_jnd

        scale, table = fake_jnd(np)
        loss = ProtoLoss(table, scale, LossConfig())
        x = batch(np, torch, 16, 4)
        g = torch.Generator().manual_seed(2)
        one = torch.randn(16, 1, 102, generator=g)
        one[..., :33] = torch.sigmoid(one[..., :33])
        one[..., 86:] = torch.sigmoid(one[..., 86:])
        m = ProtoMetrics(loss, 4, persample=True)
        m.update(one.expand(-1, 4, -1), torch.zeros(16, 4), x["label"], x["mask"])
        p = m.summary()["proto"]
        self.assertAlmostEqual(p["head_similarity"], 1.0, places=6)
        self.assertAlmostEqual(p["pairs_identical"], 1.0, places=6)
        self.assertAlmostEqual(p["oracle_gap"], 0.0, places=6)
        self.assertAlmostEqual(p["oracle_gap_rel"], 0.0, places=6)
        self.assertEqual(set(p["entries"]), {"osc1.semi", "osc2.semi"})
        json.dumps(m.summary())  # the loop writes it to metrics.jsonl
        per = m.persample()
        self.assertEqual(per["fa_best"].shape, (16,))
        self.assertAlmostEqual(float(per["fa_best"].mean()), p["field_avg_best"], places=4)

    def test_the_label_itself_is_a_right_head(self) -> None:
        import numpy as np
        import torch

        from enth_ml.model import layout as L
        from enth_ml.proto.heads import ProtoLoss, ProtoMetrics
        from enth_ml.train.loss import LossConfig
        from train_support import fake_jnd

        scale, table = fake_jnd(np)
        loss = ProtoLoss(table, scale, LossConfig())
        x = batch(np, torch, 16, 4)
        label = x["label"]
        row = label.clone()
        a, b = L.CATEGORICAL[0], L.PRESENCE[1]
        row[:, a:b] = (label[:, a:b] - 0.5) * 12.0  # logits that decode to the label
        g = torch.Generator().manual_seed(2)
        hyp = torch.randn(16, 4, 102, generator=g)
        hyp[..., :33] = torch.sigmoid(hyp[..., :33])
        hyp[..., 86:] = torch.sigmoid(hyp[..., 86:])
        hyp[:, 2] = row
        m = ProtoMetrics(loss, 4)
        m.update(hyp, torch.zeros(16, 4), label, x["mask"])
        p = m.summary()["proto"]
        self.assertEqual(p["discrete_oracle"], 1.0)
        self.assertEqual(p["min_misses"], 0.0)
        self.assertLess(p["head_similarity"], 1.0)
        self.assertEqual(p["entries"]["osc1.semi"]["best"]["within_1jnd"], 1.0)


@needs_torch
class ThroughTheSeam(unittest.TestCase):
    """Each arm trains through ``train`` by its config alone, and writes the proto block."""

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

    def run_arm(self, name: str, **kw) -> tuple[dict, list[dict]]:
        from enth_ml.model.net import ModelConfig
        from enth_ml.train.config import TrainConfig
        from enth_ml.train.loop import train

        cfg = TrainConfig(
            train_dirs=[str(self.train_dir)],
            dev_dirs=[str(self.dev_dir)],
            out=str(self.dir / name),
            batch_size=8,
            workers=0,
            epochs=2,
            max_minutes=0.0,
            lr=3e-3,
            warmup_steps=5,
            log_every_steps=4,
            stats_shards=4,
            persample_evals="final",
            model=ModelConfig(**TINY),
        )
        for k, v in kw.items():
            setattr(cfg, k, v)
        summary = train(cfg, resume=False, device="cpu")
        recs = [json.loads(line) for line in (self.dir / name / "metrics.jsonl").read_text().splitlines()]
        return summary, [r for r in recs if "proto" in r or "proto" in r.get("dev", {})]

    def test_the_arms_train(self) -> None:
        import numpy as np

        arms = {
            "base": dict(metrics_class="enth_ml.proto.heads:ProtoMetrics"),
            "field": dict(metrics_class="enth_ml.proto.heads:ProtoMetrics", loss_class="enth_ml.proto.heads:ProtoLoss", loss_args={"field_average": True}),
            "bins": dict(
                metrics_class="enth_ml.proto.heads:ProtoMetrics",
                loss_class="enth_ml.proto.heads:ProtoLoss",
                model_class="enth_ml.proto.heads:BinnedV0",
                loss_args={"bins": 16, "sigma": 0.047},
                model_args={"bins": 16},
            ),
            "snap": dict(
                metrics_class="enth_ml.proto.heads:ProtoMetrics",
                loss_class="enth_ml.proto.heads:ProtoLoss",
                model_class="enth_ml.proto.heads:BinnedV0",
                loss_args={"bins": 4, "mode": "interval", "values": [0, 12, -12], "bin_weight": 3.0},
                model_args={"bins": 4, "mode": "interval", "values": [0, 12, -12]},
            ),
        }
        for name, kw in arms.items():
            with self.subTest(arm=name):
                summary, recs = self.run_arm(f"mhp-{name}-s1", **kw)
                self.assertEqual(summary["state"], "finished")
                self.assertTrue(recs, "a dev record carries the proto block")
                files = sorted((self.dir / f"mhp-{name}-s1").glob("dev-persample-*.npz"))
                self.assertTrue(files)
                with np.load(files[-1]) as z:
                    self.assertIn("fa_best", z.files)
                    self.assertTrue(np.isfinite(z["best"]).all())
        # The arms read together (arms.py): compare's verdict per arm against the base arm, and the tables.
        from enth_ml.proto import arms as A

        v = A.run(self.dir, arms=("field", "bins", "snap", "bins-wide"), seeds=(1,), log=lambda *_: None)
        out = self.dir / "mhp-compare"
        for name in ("field", "bins", "snap"):
            self.assertIn(v[name]["verdict"], ("A better", "B better", "no decision at this tier"))
            self.assertIn("VERDICT", (out / f"compare-{name}.md").read_text())
            self.assertIn("VERDICT", (out / f"compare-{name}-fieldavg.md").read_text())
        self.assertEqual(v["bins-wide"], {"verdict": "not run"})
        table = (out / "arms.md").read_text()
        self.assertIn("`mhp-base-s1`", table)
        self.assertIn("not run", table)
        self.assertIn("`mhp-snap-s1`", (out / "two-numbers.md").read_text())

    def test_the_metrics_class_does_not_change_training(self) -> None:
        import torch

        self.run_arm("plain")
        self.run_arm("plain-proto-metrics", metrics_class="enth_ml.proto.heads:ProtoMetrics")
        a = torch.load(sorted((self.dir / "plain" / "ckpt").glob("periodic-*.pt"))[-1], map_location="cpu", weights_only=False)["model"]
        b = torch.load(sorted((self.dir / "plain-proto-metrics" / "ckpt").glob("periodic-*.pt"))[-1], map_location="cpu", weights_only=False)["model"]
        for k in a:
            self.assertTrue(torch.equal(a[k], b[k]), k)


if __name__ == "__main__":
    unittest.main()


@needs_torch
class Configs(unittest.TestCase):
    """The committed arm configs load, name classes that resolve and build, and differ from proxy-v0 only in the seam's
    keys."""

    def test_each_arm_builds(self) -> None:
        import numpy as np

        from enth_ml.train import seam
        from enth_ml.train.config import TrainConfig
        from train_support import fake_jnd

        here = pathlib.Path(__file__).resolve().parents[1] / "enth_ml"
        proxy = TrainConfig.load(here / "train" / "proxy-v0.toml").to_dict()
        scale, table = fake_jnd(np)
        names = sorted(p.name for p in (here / "proto").glob("t1-*.toml"))
        self.assertEqual(names, ["t1-base.toml", "t1-bins-wide.toml", "t1-bins.toml", "t1-field.toml", "t1-snap.toml"])
        for name in names:
            with self.subTest(config=name):
                cfg = TrainConfig.load(here / "proto" / name)
                d = cfg.to_dict()
                for k in ("model_class", "loss_class", "metrics_class", "model_args", "loss_args"):
                    d.pop(k, None)
                self.assertEqual(d, proxy)
                cfg.model.stem, cfg.model.widths, cfg.model.blocks, cfg.model.embed = 4, (8, 8, 16, 16), (0, 1, 0, 1), 32
                model = seam.build_model(cfg)
                loss = seam.build_loss(cfg, table, scale)
                seam.build_metrics(cfg, loss, cfg.model.hypotheses)
                self.assertEqual(seam.class_names(cfg)["metrics"], "enth_ml.proto.heads:ProtoMetrics")
                if cfg.model_class:
                    self.assertEqual(model.bins, loss.bins)
                    self.assertEqual(model.mode, loss.mode)
                    self.assertEqual(model.entries, loss.entries)
                    self.assertTrue(bool((model.values_norm == loss.values_norm).all()))
