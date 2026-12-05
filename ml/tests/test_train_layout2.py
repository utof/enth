"""Lane MLW (S2b step 2): training on layout 2. The real layout-2 block, the swap over every listed pair and the
negations, the interval classes, the appended segments' weights, ``ds1`` and ``ds2`` parts mixed by a recorded share,
old-dev and new-dev read apart, the head-column norms, the warm start into layout 2, ``eval`` of a layout-2
checkpoint on old-dev alone, ``compare --set --metric prefix``, the export for layout 2 and ``smoke`` on layout 2.
(The pad against Rust's fixture is ``test_train_pad.py``; layout 1 training bit for bit as before is every other
``test_train_*.py``.)"""

from __future__ import annotations

import json
import pathlib
import tempfile
import unittest

from layout2_support import fake_jnd2, v2_block, v2_layout, write_ds2_run
from train_support import needs_numpy, needs_torch, write_run

SMALL = dict(stem=4, widths=(8, 8, 16, 16), blocks=(0, 1, 0, 1), embed=32, hyp_hidden=16, conf_hidden=16, hypotheses=4)


class Block(unittest.TestCase):
    """Standard library only."""

    def test_layout_2_reads_from_its_block_and_is_pinned(self) -> None:
        from enth_ml.model import layout as L

        lay = v2_layout()
        self.assertEqual((lay.id, lay.width, lay.sha256, lay.pinned), (2, 346, L.LAYOUT_2_SHA256, True))
        self.assertEqual((lay.old_width, lay.appended, lay.generator, lay.template), (102, True, 2, 1))
        self.assertEqual({k: lay.count(k) for k in L.ALL_KINDS}, {"continuous": 92, "categorical": 84, "structure": 10, "presence": 48, "depth": 48, "classes": 64})
        self.assertEqual(lay.summary()["counts"]["classes"], 64)
        self.assertEqual([(n, a, b, t) for n, a, b, t in lay.classes], [
            ("osc1.semi classes", 282, 298, 1), ("osc2.semi classes", 298, 314, 4), ("wt1.semi classes", 314, 330, 104), ("comb1.semi classes", 330, 346, 112),
        ])  # fmt: skip
        self.assertEqual([(n, ab) for n, ab, _ in lay.negations], [("lfo1 saw_up<->saw_down", (54, 55)), ("lfo2 saw_up<->saw_down", (61, 62))])
        self.assertEqual(lay.fixed_depths, (278, 280))
        self.assertEqual(lay.sigmoid_ranges, ((0, 33), (86, 161), (246, 274), (278, 282)))
        self.assertEqual(lay.entries[:102], L.LAYOUT_1.entries)
        # The checkpoint's block (to_block) reads back as the same layout; layout 1's block is unchanged.
        self.assertEqual(L.Layout.from_block(lay.to_block()), lay)
        self.assertEqual(set(L.LAYOUT_1.to_block()), {"id", "name", "width", "sha256", "entries", "segments", "groups", "swaps"})
        self.assertEqual((L.LAYOUT_1.old_width, L.LAYOUT_1.appended, L.LAYOUT_1.classes, L.LAYOUT_1.pad), (102, False, (), None))

    def test_a_block_this_reader_would_misread_is_refused(self) -> None:
        from enth_ml.model import layout as L

        def broken(edit) -> dict:
            b = v2_block()
            edit(b)
            return b

        for why, edit in (
            ("the hash is not the pin", lambda b: b.update(sha256="ab" * 32)),
            ("a reserved kind with no loss here", lambda b: b["reserved"][0].update(kind="bins")),
            ("a class group off its segment", lambda b: b["reserved"][0].update(start=281)),
            ("a class group on the wrong twin", lambda b: b["reserved"][0].update(twin_index=2)),
            ("a negation across groups", lambda b: b["negations"][0].update(items=[54, 62])),
            ("a negation of a continuous entry", lambda b: b["negations"][0]["depths"].append(31)),
            ("a fixed depth that is no depth", lambda b: b.update(fixed_depths=[277])),
            ("a prefix that is not layout 1's", lambda b: b.update(prefix=101)),
            ("a swap that moves a class", lambda b: b["swaps"][0]["pairs"].append([290, 306])),
        ):
            with self.subTest(why), self.assertRaises(L.LayoutMismatch):
                L.Layout.from_block(broken(edit))


@needs_torch
class Loss(unittest.TestCase):
    def loss(self, **cfg):
        import numpy as np

        from enth_ml.train.loss import LossConfig, ProposeLoss

        lay = v2_layout()
        scale, table = fake_jnd2(np, lay)
        return ProposeLoss(table, scale, LossConfig(**cfg), layout=lay), lay

    def batch(self, lay, n: int = 8, seed: int = 3):
        import numpy as np
        import torch

        from layout2_support import fake_samples2

        a = fake_samples2(np, lay, n, seed)
        return torch.from_numpy(a["label"]), torch.from_numpy(a["mask"])

    def perfect(self, lay, label, k: int = 3):
        """Heads that predict ``label`` (0-1 values as they are, logits of +-6 for the discrete entries)."""
        import torch

        hyp = torch.where(label > 0.5, 6.0, -6.0)
        sig = [i for a, b in lay.sigmoid_ranges for i in range(a, b)]
        hyp[:, sig] = label[:, sig]
        return hyp.unsqueeze(1).repeat(1, k, 1)

    def test_the_swap_covers_every_pair_lay_lists(self) -> None:
        import torch

        loss, lay = self.loss()
        label, mask = self.batch(lay)
        (name, pairs), = lay.swaps
        self.assertEqual((name, len(pairs)), ("lfo1<->lfo2", 34))
        self.assertEqual([list(p) for p in pairs], v2_block()["swaps"][0]["pairs"])
        labs = loss.labellings(label, mask)
        self.assertEqual(len(labs), 8, "2 negations x 1 swap")
        swapped, smask = labs[4]  # the swap of the label as written (base labellings 0-3, then each swapped)
        for a, b in pairs:
            self.assertTrue(torch.equal(swapped[:, a], label[:, b]) and torch.equal(swapped[:, b], label[:, a]), (a, b))
            self.assertTrue(torch.equal(smask[:, a], mask[:, b]), (a, b))
        moved = {i for p in pairs for i in p}
        rest = [i for i in range(lay.width) if i not in moved]
        self.assertTrue(torch.equal(swapped[:, rest], label[:, rest]))
        # The loss does not care which LFO a head calls lfo1: swapping the heads' rows gives the same minimum.
        hyp = torch.randn(8, 3, lay.width)
        sig = [i for a, b in lay.sigmoid_ranges for i in range(a, b)]
        hyp[..., sig] = torch.sigmoid(hyp[..., sig])
        perm = lay.swap_permutations()[0]
        a, _ = loss.hypothesis_losses(hyp, label, mask)
        b, _ = loss.hypothesis_losses(hyp[..., perm], label, mask)
        self.assertTrue(torch.allclose(a, b, atol=1e-5), float((a - b).abs().max()))
        # A head that predicts the swapped label costs what a head predicting the label does.
        ok, _ = loss.hypothesis_losses(self.perfect(lay, label), label, mask)
        sw, which = loss.hypothesis_losses(self.perfect(lay, swapped), label, mask)
        self.assertTrue(torch.allclose(ok, sw, atol=1e-6))

    def test_a_saw_and_its_negation_cost_the_same(self) -> None:
        import torch

        from enth_ml.model import layout as L

        loss, lay = self.loss()
        label, mask = self.batch(lay)
        label[:, 52:59] = 0.0
        label[:4, 54] = 1.0  # saw_up on the first four samples
        label[4:, 52] = 1.0  # sine on the rest: no negation there
        mask[:, 52:59] = 1.0
        (_, (a, b), depths) = lay.negations[0]
        label[:, list(depths)] = torch.linspace(0.1, 0.9, len(depths))
        mask[:, list(depths)] = 1.0
        neg = loss.negate(label, a, b, torch.tensor(depths))
        self.assertTrue(torch.equal(neg[:4, 55], torch.ones(4)) and torch.equal(neg[:4, 54], torch.zeros(4)))
        self.assertTrue(torch.allclose(neg[:4][:, list(depths)], 1.0 - label[:4][:, list(depths)]))
        self.assertTrue(torch.equal(neg[4:], label[4:]), "a sine is not negated")
        ok, _ = loss.hypothesis_losses(self.perfect(lay, label), label, mask)
        got, which = loss.hypothesis_losses(self.perfect(lay, neg), label, mask)
        self.assertTrue(torch.allclose(ok, got, atol=1e-6))
        self.assertTrue(bool((which[:4] == 1).all()), "the negation of lfo1 is labelling 1")
        # Without the listed negation, the negated saw is a wrong shape and wrong depths.
        plain = v2_block()
        plain["negations"] = []
        lay0 = L.Layout.from_block(plain)
        import numpy as np

        from enth_ml.train.loss import ProposeLoss

        scale, table = fake_jnd2(np, lay0)
        loss0 = ProposeLoss(table, scale, layout=lay0)
        bad, _ = loss0.hypothesis_losses(self.perfect(lay, neg), label, mask)
        self.assertTrue(bool((bad[:4] > ok[:4] + 0.5).all()))
        self.assertTrue(torch.allclose(bad[4:], ok[4:], atol=1e-6))

    def test_the_classes_add_their_cross_entropy_beside_the_twin(self) -> None:
        import torch
        import torch.nn.functional as F

        loss3, lay = self.loss()
        loss0, _ = self.loss(w_classes=0.0)
        label, mask = self.batch(lay)
        mask[:2, 282:314] = 0.0  # as the pad gives a ds1 sample: no loss on the osc classes
        hyp = torch.randn(8, 3, lay.width)
        t = loss3.terms(hyp, label, mask)
        self.assertEqual(tuple(t["ce_cls"].shape), (8, 3, 4))
        ce = torch.stack([F.cross_entropy(hyp[..., a:b].reshape(-1, b - a), label[:, a:b].argmax(-1).repeat_interleave(3), reduction="none").reshape(8, 3) for _, a, b, _ in lay.classes], -1)
        self.assertTrue(torch.allclose(t["ce_cls"], ce, atol=1e-6))
        den = sum(t[k].sum(-1) for k in ("m_cont", "m_depth", "m_cat", "m_s", "m_p")).clamp_min(1.0)
        want = loss0.per_hypothesis(hyp, label, mask) + 3.0 * (ce * t["m_cls"]).sum(-1) / den
        self.assertTrue(torch.allclose(loss3.per_hypothesis(hyp, label, mask), want, atol=1e-5))
        self.assertTrue(torch.equal(t["m_cls"][:2, 0, :2], torch.zeros(2, 2)))

    def test_the_appended_segments_weights_touch_the_appended_entries_only(self) -> None:
        import torch

        base, lay = self.loss()
        label, mask = self.batch(lay)
        hyp = torch.randn(8, 3, lay.width)
        old_only = mask.clone()
        old_only[:, 102:] = 0.0
        for kw in ({"w_new_structure": 3.0}, {"w_new_presence": 0.5}, {"new_pos_weight": 4.0}):
            other, _ = self.loss(**kw)
            self.assertTrue(torch.allclose(base.per_hypothesis(hyp, label, old_only), other.per_hypothesis(hyp, label, old_only), atol=1e-6), kw)
            self.assertFalse(torch.allclose(base.per_hypothesis(hyp, label, mask), other.per_hypothesis(hyp, label, mask)), kw)


@needs_numpy
class Mix(unittest.TestCase):
    def test_the_share_is_drawn_per_epoch(self) -> None:
        from enth_ml.train.data import mix_shards

        shards = [(f"a{i}", 60) for i in range(40)] + [(f"b{i}", 64) for i in range(10)]
        samplers = ["ds1"] * 40 + ["ds2"] * 10
        self.assertEqual(mix_shards(shards, samplers, None, 1, 0), (shards, None))
        for share in (0.5, 0.3, 0.8):
            got, rec = mix_shards(shards, samplers, share, 1, 0)
            self.assertLess(abs(rec["share_drawn"] - share), 0.05, share)
            self.assertEqual(rec["samples"]["ds1"] + rec["samples"]["ds2"], sum(n for _, n in got))
            self.assertEqual([s for s in shards if s in got], got, "the shards keep their order")
        one, _ = mix_shards(shards, samplers, 0.5, 1, 0)
        self.assertEqual(one, mix_shards(shards, samplers, 0.5, 1, 0)[0], "a pure function of (seed, epoch)")
        self.assertNotEqual(one, mix_shards(shards, samplers, 0.5, 1, 1)[0], "another epoch draws other ds1 shards")
        seen = set().union(*(set(mix_shards(shards, samplers, 0.5, 1, e)[0]) for e in range(40)))
        self.assertEqual(len(seen), 50, "over epochs every shard is drawn")
        self.assertEqual(mix_shards(shards, samplers, 0.0, 1, 0)[0], shards[40:])
        self.assertEqual(mix_shards(shards, samplers, 1.0, 1, 0)[0], shards[:40])
        # ds2 is the abundant side: all of ds1, part of ds2.
        got, rec = mix_shards(shards, samplers, 0.95, 1, 0)
        self.assertEqual((rec["shards"]["ds1"], rec["samples"]["ds1"]), (40, 2400))
        for bad in ((0.5, ["ds1"] * 50), (1.5, samplers), (0.5, ["ds2"] * 50)):
            with self.assertRaises(ValueError):
                mix_shards(shards, bad[1], bad[0], 1, 0)


@needs_torch
class Mixed(unittest.TestCase):
    """Tiny runs on ``ds1`` (layout 1) and ``ds2`` (layout 2) parts mixed, with old-dev and new-dev."""

    @classmethod
    def setUpClass(cls) -> None:
        import numpy as np

        from enth_ml.model.net import ModelConfig
        from enth_ml.train.config import TrainConfig
        from enth_ml.train.loop import train

        cls.tmp = tempfile.TemporaryDirectory()
        cls.dir = d = pathlib.Path(cls.tmp.name)
        cls.ds1_train = write_run(np, d / "ds1-train", "r3/train", 6, 16, 1)
        cls.ds1_dev = write_run(np, d / "ds1-dev", "r3/dev", 2, 16, 2)
        cls.ds2_train = write_ds2_run(np, d / "ds2-train", "s2/train", 4, 16, 3)
        cls.ds2_dev = write_ds2_run(np, d / "ds2-dev", "s2/dev", 2, 16, 4)
        # The source of the warm start: a layout-1 run trained a few steps, standing in for v0-b.
        src = TrainConfig(train_dirs=[str(cls.ds1_train)], dev_dirs=[str(cls.ds1_dev)], out=str(d / "source"), batch_size=8, workers=0, epochs=1, max_minutes=0.0,
                          lr=3e-3, warmup_steps=5, log_every_steps=4, stats_shards=4, model=ModelConfig(**SMALL))  # fmt: skip
        train(src, device="cpu")
        cls.source = d / "source" / "ckpt" / "best.pt"
        cls.mixed = cls.cfg("mixed", persample_evals="final")
        cls.mixed_summary = train(cls.mixed, device="cpu")

    @classmethod
    def tearDownClass(cls) -> None:
        cls.tmp.cleanup()

    @classmethod
    def cfg(cls, out: str, **kw):
        from enth_ml.model.net import ModelConfig
        from enth_ml.train.config import TrainConfig

        cfg = TrainConfig(train_dirs=[str(cls.ds1_train), str(cls.ds2_train)], dev_dirs=[str(cls.ds1_dev), str(cls.ds2_dev)], out=str(cls.dir / out), batch_size=8,
                          workers=0, epochs=2, max_minutes=0.0, lr=3e-3, warmup_steps=5, log_every_steps=4, stats_shards=4, ds1_share=0.5,
                          model=ModelConfig(**SMALL))  # fmt: skip
        for k, v in kw.items():
            setattr(cfg, k, v)
        return cfg

    def records(self, out) -> list[dict]:
        return [json.loads(x) for x in (pathlib.Path(out) / "metrics.jsonl").read_text().splitlines()]

    def test_the_run_records_its_share_and_reads_old_and_new_dev_apart(self) -> None:
        import numpy as np

        from enth_ml.model import layout as L

        out = pathlib.Path(self.mixed.out)
        run = json.loads((out / "run.json").read_text())
        self.assertEqual(run["config"]["ds1_share"], 0.5)
        mix = run["data"]["mix"]
        self.assertEqual((mix["ds1_share"], mix["epoch0"]["available"]), (0.5, {"ds1": 96, "ds2": 64}))
        self.assertEqual(mix["epoch0"]["samples"], {"ds1": 64, "ds2": 64})
        self.assertEqual(run["data"]["train"]["samples_by_sampler"], {"ds1": 96, "ds2": 64})
        self.assertEqual(run["data"]["dev"]["sets"], {"old": 32, "new": 32})
        self.assertEqual(run["layout"]["id"], 2)
        recs = self.records(out)
        epochs = [r for r in recs if r["kind"] == "epoch"]
        self.assertEqual([r["mix"]["share_drawn"] for r in epochs], [0.5, 0.5])
        dev = [r for r in recs if r["kind"] == "dev"][-1]
        self.assertEqual(set(dev["dev_sets"]), {"old", "new"})
        old, new = dev["dev_sets"]["old"], dev["dev_sets"]["new"]
        self.assertEqual((old["n"], new["n"]), (32, 32))
        self.assertAlmostEqual(dev["loss_best"], (old["loss_best"] + new["loss_best"]) / 2, places=5)
        for key in ("prefix", "heads", "oracle_gap", "head_columns"):
            self.assertIn(key, dev, key)
        self.assertEqual(set(dev["best"]["by_part"]), {"old", "new"})
        self.assertEqual(set(dev["best"]["classes_acc"]), {n for n, *_ in v2_layout().classes})
        self.assertIsNone(old["best"]["classes_acc"]["osc1.semi classes"], "the pad gives old-dev's osc classes no loss")
        hc = dev["head_columns"]
        self.assertEqual((hc["old"]["columns"], hc["new"]["columns"]), (102, 244))
        self.assertEqual(set(hc["new"]["by_kind"]), {"continuous", "categorical", "structure", "presence", "depth", "classes"})
        # The per-sample file: both sets, the set of each sample and layout 1's loss on the prefix.
        z = np.load(sorted(out.glob("dev-persample-*.npz"))[-1])
        self.assertEqual(np.bincount(z["set"]).tolist(), [32, 32])
        self.assertEqual(json.loads(bytes(z["meta"]).decode())["sets"], {"0": "old", "1": "new"})
        self.assertAlmostEqual(float(z["best_prefix"][z["set"] == 0].mean()), old["prefix"]["loss_best"], places=5)
        # The checkpoint carries the layout and its JND block.
        import torch

        st = torch.load(out / "ckpt" / "best.pt", map_location="cpu", weights_only=False)
        self.assertEqual(L.of_checkpoint(st), v2_layout())
        self.assertEqual(len(st["jnd"]["scale"]), 346)

    def test_a_mixed_run_resumes_exactly(self) -> None:
        import torch

        from enth_ml.train.loop import train

        cut = self.cfg("cut", stop_at_step=13)
        s = train(cut, device="cpu")
        self.assertEqual(s["state"], "stopped")
        cut.stop_at_step = 0
        train(cut, device="cpu")
        a = torch.load(pathlib.Path(self.mixed.out) / "ckpt" / "periodic-000000032.pt", map_location="cpu", weights_only=False)
        b = torch.load(pathlib.Path(cut.out) / "ckpt" / "periodic-000000032.pt", map_location="cpu", weights_only=False)
        for k, v in a["model"].items():
            self.assertTrue(torch.equal(v, b["model"][k]), k)
        self.assertEqual(a["plan"], b["plan"])

    def test_train_in_ram_mixed_equals_disk(self) -> None:
        import torch

        from enth_ml.train.loop import train

        cfg = self.cfg("ram", train_in_ram=True, persample_evals="final")
        train(cfg, device="cpu")
        a = torch.load(pathlib.Path(self.mixed.out) / "ckpt" / "periodic-000000032.pt", map_location="cpu", weights_only=False)
        b = torch.load(pathlib.Path(cfg.out) / "ckpt" / "periodic-000000032.pt", map_location="cpu", weights_only=False)
        for k, v in a["model"].items():
            self.assertTrue(torch.equal(v, b["model"][k]), k)

    def test_old_dev_alone_is_padded_and_dev_select_picks_a_set(self) -> None:
        from enth_ml.train.loop import train

        s = train(self.cfg("old-dev", dev_dirs=[str(self.ds1_dev)], epochs=1), device="cpu")
        self.assertEqual(s["state"], "finished")
        run = json.loads((pathlib.Path(self.dir / "old-dev") / "run.json").read_text())
        self.assertEqual((run["layout"]["id"], run["data"]["dev"]["runs"][0]["padded_from_layout"]), (2, 1))
        s = train(self.cfg("select-new", dev_select="new", epochs=1), device="cpu")
        dev = [r for r in self.records(self.dir / "select-new") if r["kind"] == "dev"]
        self.assertEqual(s["best_dev_loss"], min(r["dev_sets"]["new"]["loss_best"] for r in dev))
        with self.assertRaises(ValueError):
            train(self.cfg("select-bad", dev_dirs=[str(self.ds2_dev)], dev_select="old", epochs=1), device="cpu")

    def test_a_warm_start_gives_the_first_102_outputs_bit_for_bit(self) -> None:
        import torch

        from enth_ml.export.propose import load_checkpoint
        from enth_ml.train.data import DevSet
        from enth_ml.train.loop import train
        from enth_ml.train.shards import open_dataset

        cfg = self.cfg("warm", init_from=str(self.source), epochs=0, schedule_steps=10)
        self.assertEqual(train(cfg, device="cpu")["steps"], 0)
        wm, wst = load_checkpoint(pathlib.Path(cfg.out) / "ckpt" / "periodic-000000000.pt")
        sm, _ = load_checkpoint(self.source)
        for d in (self.ds1_dev, self.ds2_dev):
            dev = DevSet(open_dataset([d]).shards, None)
            mel, ctx = torch.from_numpy(dev.arrays["mel"]).float(), torch.from_numpy(dev.arrays["context"])
            with torch.no_grad():
                wh, wc = wm(mel, ctx)
                sh, sc = sm(mel, ctx)
            self.assertTrue(torch.equal(wh[..., :102], sh), f"{d.name}: max {float((wh[..., :102] - sh).abs().max()):.3g}")
            self.assertTrue(torch.equal(wc, sc))
            self.assertTrue(torch.equal(wh[..., 102:], wh[:1, :1, 102:].expand_as(wh[..., 102:])), "every head proposes the prior")
        rec = json.loads((pathlib.Path(cfg.out) / "run.json").read_text())
        self.assertEqual(rec["init_from"]["counts"]["new_entries"], 244)
        self.assertEqual(rec["data"]["mix"]["ds1_share"], 0.5)

    def test_eval_and_compare_read_old_dev_against_a_layout_1_run(self) -> None:
        import numpy as np

        from enth_ml.train import compare as C
        from enth_ml.train.loop import evaluate_checkpoint

        out = self.dir / "eval"
        out.mkdir(exist_ok=True)
        # The layout-2 checkpoint on old-dev alone (padded, with the checkpoint's JND block).
        res = evaluate_checkpoint(pathlib.Path(self.mixed.out) / "ckpt" / "best.pt", [str(self.ds1_dev)], "cpu", persample_out=out / "l2-old.npz")
        self.assertEqual(res["n"], 32)
        self.assertIn("prefix", res)
        # The layout-1 source on the same old-dev: its own losses are the prefix measure.
        src = evaluate_checkpoint(self.source, [str(self.ds1_dev)], "cpu", persample_out=out / "l1-old.npz")
        rep = C.compare([str(out / "l1-old.npz")], [str(out / "l2-old.npz")], metric="prefix", n_boot=200)
        self.assertEqual(rep["n"], 32)
        self.assertAlmostEqual(rep["losses"]["best"]["mean_a"], src["loss_best"], places=5)
        self.assertAlmostEqual(rep["losses"]["best"]["mean_b"], res["prefix"]["loss_best"], places=5)
        # A run evaluated on both sets, read on old-dev only, against the layout-1 file.
        rep = C.compare([str(out / "l1-old.npz")], [self.mixed.out], set_name="old", metric="prefix", n_boot=200)
        z = np.load(sorted(pathlib.Path(self.mixed.out).glob("dev-persample-*.npz"))[-1])
        self.assertAlmostEqual(rep["losses"]["best"]["mean_b"], float(z["best_prefix"][z["set"] == 0].mean()), places=5)
        self.assertIn("dev set old", C.format_report(rep))
        with self.assertRaises(ValueError):
            C.compare([self.mixed.out], [self.mixed.out], set_name="nope")

    def test_the_export_writes_layout_2(self) -> None:
        import torch

        from enth_ml.export import enthmodl as E
        from enth_ml.export import propose as P
        from enth_ml.model import layout as L

        out = pathlib.Path(self.mixed.out)
        data, stored, state = P.export_checkpoint(out / "ckpt" / "best.pt", out / "run.json", "mlw2-test")
        f = E.read(data)
        h = f.header
        self.assertEqual((h["layout"], h["generator"], h["template"], h["width"], h["hypotheses"]), (2, 2, 1, 346, 4))
        self.assertEqual(h["layout_sha256"].hex(), L.LAYOUT_2_SHA256)
        self.assertEqual(h["ds1"], 1, "the ds2 sampler's version")
        self.assertEqual([(n, d) for n, _, d in f.outputs], [("hypotheses", (4, 346)), ("confidence", (4,))])
        info = dict(f.info)
        self.assertEqual(info["data.ds1_share"], "0.5 of each epoch's samples")
        self.assertIn("s2/train", info["data.train"])
        self.assertNotIn(str(self.dir), json.dumps(info))
        # The graph's output row: a Sigmoid on each of the layout's 0-1 ranges, the logits between, one Concat.
        nodes = f.nodes
        cat = [n for n in nodes if n[0] == "Concat"][-1]
        self.assertEqual(len(cat[1]), 8)
        slices = [n[2][1:3] for n in nodes if n[0] == "Slice"]
        self.assertEqual(slices, [(0, 33), (33, 86), (86, 161), (161, 246), (246, 274), (274, 278), (278, 282), (282, 346)])
        # The file's weights are the stored model's (the export reads its own file back exactly), and the model's
        # outputs are a layout-2 row.
        with torch.no_grad():
            hyp, _ = stored(torch.zeros(1, 3, 128, 64), torch.zeros(1, 5))
        self.assertEqual(tuple(hyp.shape), (1, 4, 346))

    def test_smoke_passes_on_layout_2(self) -> None:
        from enth_ml.train.smoke import smoke

        toml = self.dir / "tiny.toml"
        base = pathlib.Path(__file__).resolve().parents[1] / "enth_ml/train/full-v0-b.toml"
        toml.write_text('base = "%s"\nlr = 3e-3\n[model]\nstem = 4\nwidths = [8, 8, 16, 16]\nblocks = [0, 1, 0, 1]\nembed = 32\nhyp_hidden = 16\nconf_hidden = 16\nhypotheses = 4\n' % base.as_posix())
        res = smoke(str(toml), [str(self.ds2_dev)], self.dir / "smoke", device="cpu", samples=32, steps=150, batch=32, log=lambda *_: None)
        self.assertTrue(res["pass"], json.dumps(res["checks"])[:2000])
        self.assertEqual(res["layout"]["id"], 2)
        self.assertTrue(res["checks"]["export"]["pass"])


if __name__ == "__main__":
    unittest.main()
