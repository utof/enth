"""Lane MLW (S2b step 1): the layout read from the shard manifest's block (``model/layout.py``), on layout 1's block as
lane DG writes it today and on a synthetic wider layout (``layout_support.py``; layout 2 does not exist yet)."""

from __future__ import annotations

import copy
import json
import pathlib
import tempfile
import unittest

from train_support import needs_torch


class Block(unittest.TestCase):
    """Standard library only: what a block gives, and what is refused."""

    def v1_block(self) -> dict:
        from enth_ml.model import layout as L

        # What `enth-datagen ds1 gen` writes today: no segments, groups or swaps.
        return {"id": 1, "name": L.LAYOUT_NAME, "generator": 1, "template": 0, "width": 102, "sha256": L.LAYOUT_SHA256, "entries": L.expected_entry_names()}

    def feature_set(self) -> dict:
        return {"id": 1, "inputs": [{"name": "mel", "dims": [3, 128, 64]}, {"name": "context", "dims": [5]}]}

    def test_layout_1s_block_gives_the_pinned_values(self) -> None:
        from enth_ml.model import layout as L

        lay = L.check_layout_block(self.v1_block(), self.feature_set())
        self.assertIs(lay, L.LAYOUT_1)
        self.assertEqual((lay.id, lay.width, lay.sha256), (1, 102, L.LAYOUT_SHA256))
        self.assertEqual({k: lay.ranges(k) for k in L.KINDS}, {"continuous": (L.CONTINUOUS,), "categorical": (L.CATEGORICAL,), "structure": (L.STRUCTURE,), "presence": (L.PRESENCE,), "depth": (L.DEPTH,)})
        self.assertEqual(lay.groups, L.GROUPS)
        self.assertEqual(lay.sigmoid_ranges, L.SIGMOID_RANGES)
        self.assertEqual(lay.swap_permutations(), [L.swap_permutation()])
        self.assertEqual(lay.names("continuous"), L.CONTINUOUS_NAMES)
        self.assertEqual(lay.names("structure"), L.STRUCTURE_NAMES)
        self.assertEqual(lay.summary(), {"id": 1, "sha256": L.LAYOUT_SHA256, "width": 102}, "run.json's layout block is unchanged")
        self.assertTrue(lay.pinned)
        # The explicit form of layout 1 reads back as layout 1; a layout-1 block that spells out other offsets is refused.
        self.assertIs(L.Layout.from_block(lay.to_block()), L.LAYOUT_1)
        moved = lay.to_block()
        moved["swaps"] = []
        with self.assertRaises(L.LayoutMismatch):
            L.Layout.from_block(moved)
        self.assertIs(L.of_checkpoint({"model": {}}), L.LAYOUT_1, "a checkpoint without a block (v0-b's) is layout 1")

    def test_layout_1_is_still_refused_when_misread(self) -> None:
        from enth_ml.model import layout as L

        for change in ({"sha256": "0" * 64}, {"width": 103}, {"entries": L.expected_entry_names()[::-1]}, {"entries": L.expected_entry_names()[:-1]}):
            with self.subTest(change=list(change)), self.assertRaises(L.LayoutMismatch):
                L.check_layout_block(self.v1_block() | change, self.feature_set())
        with self.assertRaises(L.LayoutMismatch):
            L.check_layout_block(self.v1_block(), self.feature_set() | {"id": 2})
        # Another id with layout 1's bare block: this reader pins only layout 1's offsets, so it must not guess.
        with self.assertRaises(L.LayoutMismatch) as cm:
            L.check_layout_block(self.v1_block() | {"id": 2, "sha256": "1" * 64}, self.feature_set())
        self.assertIn("segments", str(cm.exception))

    def test_a_wider_layout_reads_from_its_block(self) -> None:
        from enth_ml.model import layout as L
        from layout_support import WIDE_ID, wide_block

        block = wide_block()
        lay = L.check_layout_block(block, self.feature_set())
        self.assertEqual((lay.id, lay.width), (WIDE_ID, 125))
        self.assertEqual(lay.entries[:102], L.LAYOUT_1.entries, "layout 1 is a prefix (S2b rule 1)")
        self.assertEqual(lay.count("continuous"), 37)
        self.assertEqual(lay.ranges("continuous"), ((0, 33), (102, 106)))
        self.assertEqual(lay.ranges("depth"), ((86, 102), (121, 125)))
        self.assertEqual(lay.sigmoid_ranges, ((0, 33), (86, 106), (121, 125)), "adjacent 0-1 ranges merge")
        self.assertEqual(len(lay.groups), 10)
        self.assertEqual(lay.names("structure"), (*L.STRUCTURE_NAMES, "wt1", "dist1", "chorus1"))
        self.assertFalse(lay.pinned)
        perms = lay.swap_permutations()
        self.assertEqual(len(perms), 3, "two listed pairs: either, or both")
        for perm in perms:
            self.assertEqual(sorted(perm), list(range(125)))
            self.assertEqual([perm[i] for i in perm], list(range(125)), "an involution")
        self.assertEqual(perms[0][:102], L.swap_permutation(), "the LFO pair still exchanges layout 1's entries")
        self.assertEqual(perms[0][106:112], [109, 110, 111, 106, 107, 108], "and the appended phase groups")
        self.assertEqual(perms[1][:102], list(range(102)))
        self.assertEqual(L.Layout.from_block(lay.to_block()), lay)
        self.assertEqual(L.Layout.from_block(json.loads(json.dumps(lay.to_block()))), lay, "the block survives JSON")
        self.assertEqual(L.of_checkpoint({"layout": lay.to_block()}), lay)
        self.assertEqual(lay.summary()["counts"], {"continuous": 37, "categorical": 41, "structure": 7, "presence": 20, "depth": 20})

    def test_a_block_this_reader_would_misread_is_refused(self) -> None:
        from enth_ml.model import layout as L
        from layout_support import wide_block

        def broken(edit) -> dict:
            b = copy.deepcopy(wide_block())
            edit(b)
            return b

        def set_kind(b, i, kind):
            b["segments"][i]["kind"] = kind

        cases = {
            "a kind without a loss": lambda b: set_kind(b, 5, "bins"),
            "a gap in the row": lambda b: b["segments"][6].update(start=107),
            "segments short of the width": lambda b: b["segments"].pop(),
            "a name that contradicts its segment": lambda b: b["entries"].__setitem__(102, "wt1.enabled"),
            "a logit segment called continuous": lambda b: set_kind(b, 7, "continuous"),
            "a group that is not named by its entries": lambda b: b["groups"][7].update(name="lfo9.phase"),
            "a categorical entry in no group": lambda b: b["groups"].pop(),
            "a duplicate entry name": lambda b: b["entries"].__setitem__(103, "wt1.semi"),
            "a swap across kinds": lambda b: b["swaps"][1]["pairs"].append([102, 115]),
            "a swap that splits a group": lambda b: b["swaps"][0]["pairs"].remove([106, 109]),
            "a swap that uses an entry twice": lambda b: b["swaps"][1]["pairs"].append([31, 103]),
            "a swap out of the row": lambda b: b["swaps"][1]["pairs"].append([103, 400]),
            "too many swaps": lambda b: b["swaps"].extend({"name": f"s{i}", "pairs": [[0, 1]]} for i in range(4)),
            "no swaps key": lambda b: b.pop("swaps"),
            "a bad hash": lambda b: b.update(sha256="xyz"),
            "a width that is not the entries'": lambda b: b.update(width=126),
        }
        for name, edit in cases.items():
            with self.subTest(case=name), self.assertRaises(L.LayoutMismatch):
                L.Layout.from_block(broken(edit))
        L.Layout.from_block(broken(lambda b: None))  # the unbroken block reads


@needs_torch
class Wide(unittest.TestCase):
    """The model, the loss, the metrics and the loop on the synthetic wider layout."""

    @classmethod
    def setUpClass(cls) -> None:
        import numpy as np

        from layout_support import wide_block, write_layout_run
        from train_support import write_run

        cls.tmp = tempfile.TemporaryDirectory()
        cls.dir = pathlib.Path(cls.tmp.name)
        cls.train_dir = write_layout_run(np, cls.dir / "train", "r3/train", 4, 16, 1, wide_block())
        cls.dev_dir = write_layout_run(np, cls.dir / "dev", "r3/dev", 2, 16, 2, wide_block())
        cls.v1_dev = write_run(np, cls.dir / "v1-dev", "r3/dev", 2, 16, 2)

    @classmethod
    def tearDownClass(cls) -> None:
        cls.tmp.cleanup()

    def cfg(self, out: str, **kw):
        from enth_ml.model.net import ModelConfig
        from enth_ml.train.config import TrainConfig

        cfg = TrainConfig(
            train_dirs=[str(self.train_dir)], dev_dirs=[str(self.dev_dir)], out=str(self.dir / out), batch_size=8, workers=0, epochs=3, max_minutes=0.0,
            lr=3e-3, warmup_steps=5, log_every_steps=4, stats_shards=4,
            model=ModelConfig(stem=4, widths=(8, 8, 16, 16), blocks=(0, 1, 0, 1), embed=32, hyp_hidden=16, conf_hidden=16, hypotheses=4),
        )  # fmt: skip
        for k, v in kw.items():
            setattr(cfg, k, v)
        return cfg

    def test_the_run_reads_its_layout_and_jnd_block(self) -> None:
        from enth_ml.train import shards as S
        from layout_support import wide_layout

        ds = S.open_dataset([self.train_dir])
        self.assertEqual(ds.layout, wide_layout())
        self.assertEqual((ds.jnd_scale.shape, ds.jnd_table.shape), ((125,), (37, 17)))
        a = S.read_shard(ds.shards[0][0])
        self.assertEqual((a["label"].shape, a["mask"].shape), ((16, 125), (16, 125)))
        S.read_header(ds.shards[0][0], width=125)
        with self.assertRaises(S.ShardError):
            S.read_header(ds.shards[0][0], width=102)
        # A JND block that does not fit the layout is refused, and so are runs on two layouts read as one set.
        m = json.loads((self.train_dir / "manifest.json").read_text())
        bad = self.dir / "bad-jnd"
        bad.mkdir()
        m["jnd"]["table"] = m["jnd"]["table"][:33]
        (bad / "manifest.json").write_text(json.dumps(m))
        with self.assertRaises(S.ShardError):
            S.load_run(bad)
        with self.assertRaises(S.ShardError):
            S.open_dataset([self.dev_dir, self.v1_dev])

    def test_the_network_puts_sigmoids_where_the_layout_says(self) -> None:
        import torch

        from enth_ml.model.net import ModelConfig, ProposeV0, count_flops
        from layout_support import wide_layout

        lay = wide_layout()
        small = dict(stem=4, widths=(8, 8, 16, 16), blocks=(0, 1, 0, 1), embed=32, hyp_hidden=16, conf_hidden=16, hypotheses=4)
        with self.assertRaises(ValueError):
            ProposeV0(ModelConfig(**small), layout=lay)  # 102 wide on a layout of 125
        torch.manual_seed(3)
        m = ProposeV0(ModelConfig(**small, width=lay.width), layout=lay).eval()
        mel, ctx = torch.randn(5, 3, 128, 64) * 3, torch.randn(5, 5)
        with torch.no_grad():
            m.hyp_b.mul_(20.0)  # push the raw outputs far from 0, so a missing sigmoid shows
            hyp, conf = m(mel, ctx)
            e = m.embed(mel, ctx)
            h = m.act(m.hyp_in(e)).reshape(5, 4, 16)
            raw = torch.matmul(h.transpose(0, 1), m.hyp_w).transpose(0, 1) + m.hyp_b
        self.assertEqual((tuple(hyp.shape), tuple(conf.shape)), ((5, 4, 125), (5, 4)))
        sig = sorted(lay.indices("continuous") + lay.indices("depth"))
        rest = sorted(set(range(125)) - set(sig))
        # (Not bit for bit: a sigmoid over a slice and one over gathered entries may round the last bit apart.)
        self.assertTrue(torch.allclose(hyp[..., sig], torch.sigmoid(raw[..., sig]), atol=1e-6, rtol=0))
        self.assertTrue(torch.allclose(hyp[..., rest], raw[..., rest], atol=1e-6, rtol=0))
        self.assertGreater(float(raw[..., sig].abs().max()), 2.0, "the raw values there are far outside 0-1")
        self.assertGreater(float(raw[..., rest].abs().max()), 2.0)
        v1 = ProposeV0(ModelConfig(**small))
        self.assertEqual(count_flops(m) - count_flops(v1), 2 * 4 * 16 * 23 + 4 * 23 + 4 * 8, "23 more columns, 8 of them sigmoids")

    def loss_and_batch(self, lay, n: int = 6, k: int = 3):
        import numpy as np
        import torch

        from enth_ml.train.loss import ProposeLoss
        from layout_support import fake_jnd_for, fake_samples_for

        scale, table = fake_jnd_for(np, lay)
        a = fake_samples_for(np, lay, n, 5)
        label, mask = torch.from_numpy(a["label"]), torch.from_numpy(a["mask"])
        logit = sorted(set(range(lay.width)) - set(lay.indices("continuous")) - set(lay.indices("depth")))
        perfect = label.unsqueeze(1).repeat(1, k, 1)
        perfect[..., logit] = (perfect[..., logit] * 2 - 1) * 30.0
        return ProposeLoss(table, scale, layout=lay), label, mask, perfect

    def test_the_loss_takes_the_minimum_over_every_listed_swap(self) -> None:
        import torch

        from layout_support import wide_layout

        lay = wide_layout()
        loss, label, mask, perfect = self.loss_and_batch(lay)
        self.assertEqual(tuple(loss.perms.shape), (3, 125))
        # Make the two slots of each pair differ, so a swapped row is another row.
        label[:, 31], label[:, 32] = 0.2, 0.8
        label[:, 104], label[:, 105] = 0.3, 0.9
        mask[:, [31, 32, 104, 105]] = 1.0
        perfect[:, :, [31, 32, 104, 105]] = label[:, [31, 32, 104, 105]].unsqueeze(1)
        l0, w0 = loss.hypothesis_losses(perfect, label, mask)
        self.assertLess(float(l0.max()), 1e-6)
        self.assertFalse(bool(w0.any()), "as labelled wins a perfect row (a tie keeps the labelling as written)")
        for p, perm in enumerate(loss.perms):
            lp, wp = loss.hypothesis_losses(perfect[:, :, perm], label, mask)
            self.assertTrue(torch.allclose(lp, l0, atol=1e-6), f"permutation {p} is the same sound")
            self.assertTrue(bool((wp == p + 1).all()), f"permutation {p} is the labelling that wins")
        # A row that is no listed labelling of the sound does pay: half a swap (one LFO rate, not the pair's other entries).
        half = perfect.clone()
        half[:, :, [31, 32]] = perfect[:, :, [32, 31]]
        self.assertGreater(float(loss.hypothesis_losses(half, label, mask)[0].min()), 0.1)
        # With one listed pair the answer is 0 or 1, as layout 1's always was.
        one = wide_layout(second_swap=False)
        loss1, label1, mask1, perfect1 = self.loss_and_batch(one)
        self.assertEqual(tuple(loss1.perms.shape), (1, 125))
        self.assertTrue(torch.equal(loss1.perm, loss1.perms[0]))

    def test_masked_appended_entries_leave_layout_1s_loss(self) -> None:
        """A row whose appended entries are all masked out costs exactly what its first 102 entries cost under layout 1:
        the general path (several ranges per kind) and layout 1's (one slice per kind) are the same loss."""
        import numpy as np
        import torch

        from enth_ml.train.loss import ProposeLoss
        from layout_support import wide_layout
        from train_support import fake_jnd

        lay = wide_layout(second_swap=False)
        loss, label, mask, _ = self.loss_and_batch(lay)
        mask[:, 102:] = 0.0
        torch.manual_seed(1)
        hyp = torch.rand(6, 3, 125)
        hyp[..., 33:86] = torch.randn(6, 3, 53) * 2
        hyp[..., 106:117] = torch.randn(6, 3, 11) * 2
        scale, table = fake_jnd(np)
        v1 = ProposeLoss(table, scale)
        wide_l, wide_w = loss.hypothesis_losses(hyp, label, mask)
        v1_l, v1_w = v1.hypothesis_losses(hyp[..., :102], label[:, :102], mask[:, :102])
        self.assertTrue(torch.equal(wide_l, v1_l))
        self.assertTrue(torch.equal(wide_w, v1_w))
        r_w = loss(hyp, torch.zeros(6, 3), label, mask)
        r_1 = v1(hyp[..., :102], torch.zeros(6, 3), label[:, :102], mask[:, :102])
        self.assertTrue(torch.equal(r_w["total"], r_1["total"]))

    def test_appended_entries_get_gradient_only_where_the_mask_keeps_them(self) -> None:
        import torch

        from layout_support import wide_layout

        lay = wide_layout()
        loss, label, mask, _ = self.loss_and_batch(lay)
        mask[:, 102] = 0.0  # one appended continuous entry unheard
        mask[:, 117] = 0.0  # and one appended structure entry
        hyp = torch.full((6, 3, 125), 0.4, requires_grad=True)
        loss(hyp, torch.zeros(6, 3), label, mask)["total"].backward()
        g = hyp.grad.abs().sum((0, 1))
        self.assertEqual(float(g[102]), 0.0)
        self.assertEqual(float(g[117]), 0.0)
        for i in (103, 106, 114, 118, 119, 120):
            self.assertGreater(float(g[i]), 0.0, lay.entries[i])

    def test_training_evaluating_and_resuming_on_the_wider_layout(self) -> None:
        import torch

        from enth_ml.export import propose as P
        from enth_ml.model import layout as L
        from enth_ml.train.config import TrainConfig
        from enth_ml.train.loop import evaluate_checkpoint, train
        from layout_support import WIDE_ID, WIDE_SHA, wide_layout

        cfg = self.cfg("wide", stop_at_step=5)
        self.assertEqual(cfg.model.width, 102, "the config does not say the width: the data does")
        s = train(cfg, device="cpu")
        self.assertEqual(s["state"], "stopped")
        out = pathlib.Path(cfg.out)
        self.assertEqual(json.loads((out / "config.json").read_text())["model"]["width"], 125)
        run = json.loads((out / "run.json").read_text())
        self.assertEqual((run["layout"]["id"], run["layout"]["width"], run["layout"]["sha256"], run["layout"]["pinned"]), (WIDE_ID, 125, WIDE_SHA, False))
        self.assertEqual(run["layout"]["swaps"], [{"name": "lfo1<->lfo2", "pairs": 21}, {"name": "twin1<->twin2", "pairs": 1}])
        # The same config file resumes (its width is adopted again before the check), and the run finishes.
        s2 = train(self.cfg("wide"), device="cpu")
        self.assertEqual(s2["state"], "finished")
        recs = [json.loads(line) for line in (out / "metrics.jsonl").read_text().splitlines()]
        dev = [r for r in recs if r["kind"] == "dev"]
        self.assertLess(dev[-1]["loss_best"], dev[0]["loss_best"], "dev loss falls on a learnable fake")
        ev = dev[-1]["best"]
        self.assertIn("wt1.semi", ev["continuous_per_entry"])
        self.assertIn("osc1.semi", ev["continuous_per_entry"])
        self.assertEqual(len(ev["continuous_per_entry"]), 37)
        self.assertEqual(list(ev["structure_acc"])[4:], ["wt1", "dist1", "chorus1"])
        self.assertIn("lfo2.phase", ev["categorical_acc"])
        self.assertEqual(len(dev[-1]["discrete"]["categorical_oracle_acc"]), 10)
        # The checkpoint carries its layout; a layout-1 checkpoint carries none (test_train_resume's files are unchanged).
        state = torch.load(out / "ckpt" / "best.pt", map_location="cpu", weights_only=False)
        self.assertEqual(L.of_checkpoint(state), wide_layout())
        self.assertEqual(tuple(state["model"]["hyp_w"].shape), (4, 16, 125))
        res = evaluate_checkpoint(out / "ckpt" / "best.pt", device="cpu")
        self.assertAlmostEqual(res["loss_best"], min(r["loss_best"] for r in dev), places=5)
        # Layout-1 dev data against this checkpoint, and this data against a layout-1 run, are refused by name.
        with self.assertRaises(ValueError):
            evaluate_checkpoint(out / "ckpt" / "best.pt", dev_dirs=[str(self.v1_dev)], device="cpu")
        mixed = self.cfg("mixed")
        mixed.dev_dirs = [str(self.v1_dev)]
        with self.assertRaises(ValueError):
            train(mixed, device="cpu")
        # The model loads on its layout; the exporter writes layout 1 only and says so (layout 2's export is step 2).
        model, _ = P.load_checkpoint(out / "ckpt" / "best.pt")
        self.assertEqual(model.layout, wide_layout())
        with self.assertRaises(ValueError) as cm:
            P.build_writer(P.as_stored(model), "exp-wide")
        self.assertIn("layout 1 only", str(cm.exception))
        self.assertEqual(TrainConfig.from_dict(state["config"]).model.width, 125)


if __name__ == "__main__":
    unittest.main()
