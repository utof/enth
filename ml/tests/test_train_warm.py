"""Lane MLW (S2b step 1): ``--init-from``, the name-based warm start (``train/warm.py``). The acceptance check: a
warm-started model's outputs on the entries it shares with its source equal the source's on dev inputs before its first
step, and ``run.json`` records what was copied."""

from __future__ import annotations

import hashlib
import json
import pathlib
import tempfile
import unittest

from train_support import needs_torch

SMALL = dict(stem=4, widths=(8, 8, 16, 16), blocks=(0, 1, 0, 1), embed=32, hyp_hidden=16, conf_hidden=16, hypotheses=4)


@needs_torch
class Warm(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        import numpy as np

        from enth_ml.model.net import ModelConfig
        from enth_ml.train.config import TrainConfig
        from enth_ml.train.loop import train
        from layout_support import wide_block, write_layout_run
        from train_support import write_run

        cls.tmp = tempfile.TemporaryDirectory()
        cls.dir = pathlib.Path(cls.tmp.name)
        cls.v1_train = write_run(np, cls.dir / "v1-train", "r3/train", 4, 16, 1)
        cls.v1_dev = write_run(np, cls.dir / "v1-dev", "r3/dev", 2, 16, 2)
        cls.wide_train = write_layout_run(np, cls.dir / "wide-train", "r3/train", 4, 16, 3, wide_block())
        cls.wide_dev = write_layout_run(np, cls.dir / "wide-dev", "r3/dev", 2, 16, 4, wide_block())
        # The source: a layout-1 run trained for a few steps (so its weights, BatchNorm statistics and standardisation
        # are not an initialisation's), standing in for v0-b.
        cfg = TrainConfig(train_dirs=[str(cls.v1_train)], dev_dirs=[str(cls.v1_dev)], out=str(cls.dir / "source"), batch_size=8, workers=0, epochs=2, max_minutes=0.0,
                          lr=3e-3, warmup_steps=5, log_every_steps=4, stats_shards=4, model=ModelConfig(**SMALL))  # fmt: skip
        train(cfg, device="cpu")
        cls.source = cls.dir / "source" / "ckpt" / "best.pt"

    @classmethod
    def tearDownClass(cls) -> None:
        cls.tmp.cleanup()

    def cfg(self, out: str, wide: bool = True, **kw):
        from enth_ml.model.net import ModelConfig
        from enth_ml.train.config import TrainConfig

        tr, dv = (self.wide_train, self.wide_dev) if wide else (self.v1_train, self.v1_dev)
        cfg = TrainConfig(train_dirs=[str(tr)], dev_dirs=[str(dv)], out=str(self.dir / out), batch_size=8, workers=0, epochs=2, max_minutes=0.0,
                          lr=3e-3, warmup_steps=5, log_every_steps=4, stats_shards=4, model=ModelConfig(**SMALL), init_from=str(self.source))  # fmt: skip
        for k, v in kw.items():
            setattr(cfg, k, v)
        return cfg

    def outputs(self, ckpt: pathlib.Path, dev_dir: pathlib.Path):
        """``(hypotheses, confidence)`` of a checkpoint's model, in eval mode, on every sample of a dev run."""
        import torch

        from enth_ml.export.propose import load_checkpoint
        from enth_ml.train.data import DevSet
        from enth_ml.train.shards import open_dataset

        model, state = load_checkpoint(ckpt)
        dev = DevSet(open_dataset([dev_dir]).shards, None)
        with torch.no_grad():
            hyp, conf = model(torch.from_numpy(dev.arrays["mel"]).float(), torch.from_numpy(dev.arrays["context"]))
        return hyp, conf, state

    def test_first_102_outputs_equal_the_sources_before_the_first_step(self) -> None:
        import numpy as np
        import torch

        from enth_ml.model import layout as L
        from enth_ml.train import warm
        from enth_ml.train.loop import train
        from enth_ml.train.shards import open_dataset
        from layout_support import wide_layout

        # stop_at_step is checked after a step; a run of no epochs stops before its first: its checkpoint is the start.
        cfg = self.cfg("warm-wide", epochs=0, schedule_steps=10)
        s = train(cfg, device="cpu")
        self.assertEqual(s["steps"], 0)
        out = pathlib.Path(cfg.out)
        warm_hyp, warm_conf, state = self.outputs(out / "ckpt" / "periodic-000000000.pt", self.wide_dev)
        src_hyp, src_conf, src_state = self.outputs(self.source, self.wide_dev)  # the same dev inputs through the source
        self.assertEqual((tuple(warm_hyp.shape), tuple(src_hyp.shape)), ((32, 4, 125), (32, 4, 102)))
        # Every copied weight is the source's bit for bit, and so is the confidence. The 102 shared outputs agree to
        # float32 rounding, not always to the last bit: the matrix product over 125 columns rounds some of the first
        # 102 differently from the product over 102 (measured on v0-b: at most 1.8e-7 apart; ml/README.md).
        for name, v in src_state["model"].items():
            got = state["model"][name]
            self.assertTrue(torch.equal(got[..., :102] if name in ("hyp_w", "hyp_b") else got, v), name)
        self.assertTrue(torch.equal(warm_conf, src_conf))
        diff = float((warm_hyp[..., :102] - src_hyp).abs().max())
        self.assertLessEqual(diff, 1e-6, f"max |difference| {diff:.3g}")
        # The product over the 102 columns alone is the source's product, bit for bit
        with torch.no_grad():
            from enth_ml.export.propose import load_checkpoint

            wm, sm = load_checkpoint(out / "ckpt" / "periodic-000000000.pt")[0], load_checkpoint(self.source)[0]
            h = torch.randn(4, 32, 16)
            self.assertTrue(torch.equal(torch.matmul(h, wm.hyp_w[..., :102].contiguous()) + wm.hyp_b[..., :102].unsqueeze(1), torch.matmul(h, sm.hyp_w) + sm.hyp_b.unsqueeze(1)))
        self.assertGreater(float(src_hyp.std(dim=1).mean()), 1e-3, "the source's heads differ, so equality is not trivial")
        # The 23 new entries: every head proposes the label prior, whatever the input.
        lay = wide_layout()
        new = warm_hyp[..., 102:]
        self.assertTrue(torch.equal(new, new[:1, :1].expand_as(new)))
        prior = warm.label_prior(open_dataset([self.wide_train]).shards, lay, 4, cfg.seed)
        mean = np.clip(prior["mean"], warm.PRIOR_FLOOR, 1 - warm.PRIOR_FLOOR)
        for i in (102, 103, 121, 124):  # continuous and depth: the mean value itself
            self.assertAlmostEqual(float(new[0, 0, i - 102]), float(mean[i]), places=5, msg=lay.entries[i])
        for i in (114, 115, 116, 117, 120):  # structure and presence: the logit of the rate
            self.assertAlmostEqual(float(torch.sigmoid(new[0, 0, i - 102])), float(mean[i]), places=5, msg=lay.entries[i])
        for _, a, b in lay.groups[7:]:  # a categorical group: the items' shares
            share = torch.softmax(new[0, 0, a - 102 : b - 102], -1).numpy()
            self.assertTrue(np.allclose(share, np.clip(prior["mean"][a:b], warm.PRIOR_FLOOR, 1) / np.clip(prior["mean"][a:b], warm.PRIOR_FLOOR, 1).sum(), atol=1e-5))
        self.assertTrue(torch.equal(state["model"]["hyp_w"][..., 102:], torch.zeros(4, 16, 23)))
        # The standardisation is the source's, not the new data's.
        for k in ("mel_mean", "mel_std", "ctx_mean", "ctx_std"):
            self.assertTrue(np.array_equal(state["stats"][k], src_state["stats"][k]), k)
        self.assertEqual(L.of_checkpoint(state), lay)

        # run.json records what was copied, what was left, and the checkpoint's SHA-256.
        rec = json.loads((out / "run.json").read_text())["init_from"]
        self.assertEqual(rec["schema"], "enth.train-init/1")
        self.assertEqual(rec["sha256"], hashlib.sha256(self.source.read_bytes()).hexdigest())
        self.assertEqual((rec["checkpoint"], rec["run"], rec["bytes"]), ("best.pt", "source", self.source.stat().st_size))
        self.assertEqual(rec["step"], int(src_state["step"]))
        self.assertEqual(rec["layout"], {"id": 1, "sha256": L.LAYOUT_SHA256, "width": 102})
        self.assertNotIn(str(self.dir), json.dumps(rec), "no local path in the record")
        names = lambda key: [t["name"] for t in rec[key]]  # noqa: E731
        every = set(src_state["model"])
        self.assertEqual(set(names("copied")), every - {"hyp_w", "hyp_b"})
        for must in ("stem.conv.weight", "stages.3.blocks.0.b.bn.running_var", "proj.weight", "mix.bias", "hyp_in.weight", "conf_in.weight", "conf_out.bias", "mel_scale", "ctx_shift"):
            self.assertIn(must, names("copied"))
        self.assertEqual(rec["widened"], [
            {"name": "hyp_w", "shape": [4, 16, 125], "shape_in_checkpoint": [4, 16, 102], "columns_copied": 102, "columns_new": 23, "new_columns": "zero"},
            {"name": "hyp_b", "shape": [4, 125], "shape_in_checkpoint": [4, 102], "columns_copied": 102, "columns_new": 23, "new_columns": "the label prior"},
        ])  # fmt: skip
        self.assertEqual((rec["left"], rec["unused"], rec["dropped_entries"]), ([], [], []))
        self.assertEqual(rec["new_entries"], list(lay.entries[102:]))
        self.assertEqual(rec["counts"], {"copied": len(every) - 2, "widened": 2, "left": 0, "unused": 0, "new_entries": 23, "dropped_entries": 0})
        self.assertEqual((rec["prior"]["samples"], rec["prior"]["entries_without_a_label"]), (64, []))
        self.assertEqual(rec["standardisation"], "the checkpoint's")

    def test_a_warm_run_trains_and_resumes_as_its_own_run(self) -> None:
        import torch

        from enth_ml.train.loop import train

        cfg = self.cfg("warm-train", stop_at_step=4)
        self.assertEqual(train(cfg, device="cpu")["state"], "stopped")
        out = pathlib.Path(cfg.out)
        first = json.loads((out / "run.json").read_text())
        self.assertEqual(json.loads((out / "config.json").read_text())["init_from"], str(self.source))
        recs = [json.loads(line) for line in (out / "metrics.jsonl").read_text().splitlines()]
        self.assertEqual([r["step"] for r in recs if r["kind"] == "train"], [4], "the step count starts at 0: a new run, not a resume")
        # A resume carries on from the run's own checkpoint (the source is not read again), and still says where it began.
        s = train(self.cfg("warm-train"), device="cpu")
        self.assertEqual(s["state"], "finished")
        resumed = json.loads((out / "run-resume-4.json").read_text())
        self.assertEqual(resumed["init_from"], first["init_from"])
        self.assertEqual(first["init_from"]["counts"]["widened"], 2)
        self.assertEqual(resumed["resumed_from"]["step"], 4)
        end = torch.load(sorted((out / "ckpt").glob("periodic-*.pt"))[-1], map_location="cpu", weights_only=False)
        self.assertEqual(end["init_from"], first["init_from"], "the checkpoint carries the record, so a branch of it does too")
        src = torch.load(self.source, map_location="cpu", weights_only=False)
        self.assertFalse(torch.equal(end["model"]["hyp_w"][..., :102], src["model"]["hyp_w"]), "training moved the copied columns")
        self.assertGreater(float(end["model"]["hyp_w"][..., 102:].abs().max()), 0.0, "and the new ones off zero")
        # Warm or scratch is the run's identity: the same directory without the key is another run.
        with self.assertRaises(ValueError):
            train(self.cfg("warm-train", init_from=""), device="cpu")

    def test_the_same_layout_copies_everything(self) -> None:
        import torch

        from enth_ml.train.loop import train

        cfg = self.cfg("warm-v1", wide=False, epochs=0, schedule_steps=10)
        train(cfg, device="cpu")
        out = pathlib.Path(cfg.out)
        hyp, conf, state = self.outputs(out / "ckpt" / "periodic-000000000.pt", self.v1_dev)
        src_hyp, src_conf, src_state = self.outputs(self.source, self.v1_dev)
        self.assertTrue(torch.equal(hyp, src_hyp))
        self.assertTrue(torch.equal(conf, src_conf))
        for k, v in src_state["model"].items():
            self.assertTrue(torch.equal(v, state["model"][k]), k)
        rec = json.loads((out / "run.json").read_text())["init_from"]
        self.assertEqual(rec["counts"], {"copied": len(src_state["model"]), "widened": 0, "left": 0, "unused": 0, "new_entries": 0, "dropped_entries": 0})
        self.assertNotIn("prior", rec, "no new entry: the labels are not read")
        self.assertNotIn("layout", state, "a layout-1 checkpoint still carries no layout block")
        self.assertEqual(state["init_from"]["sha256"], rec["sha256"])
        # The run starts fresh otherwise: no optimiser state from the source, step 0, no best dev yet.
        self.assertEqual((state["step"], state["epoch"], state["samples_seen"]), (0, 0, 0))
        self.assertEqual(state["opt"]["state"], {})

    def test_a_tensor_that_does_not_fit_is_left_and_named(self) -> None:
        import torch

        from enth_ml.model import layout as L
        from enth_ml.model.net import ModelConfig, ProposeV0
        from enth_ml.train import warm
        from layout_support import wide_layout

        src = torch.load(self.source, map_location="cpu", weights_only=False)["model"]
        # Another embedding width and another K: the trunk still copies, the head does not.
        torch.manual_seed(5)
        m = ProposeV0(ModelConfig(**(SMALL | {"embed": 24, "hypotheses": 3})))
        before = {k: v.clone() for k, v in m.state_dict().items()}
        rec = warm.warm_start(m, src | {"extra.weight": torch.zeros(2, 2)}, L.LAYOUT_1, L.LAYOUT_1)
        after = m.state_dict()
        left = {t["name"]: t["why"] for t in rec["left"]}
        self.assertEqual(set(left), {"proj.weight", "proj.bias", "mix.weight", "mix.bias", "hyp_in.weight", "hyp_in.bias", "hyp_w", "hyp_b", "conf_in.weight", "conf_out.weight", "conf_out.bias"})
        self.assertEqual(left["hyp_w"], "shape [4, 16, 102] in the checkpoint")
        for name in left:
            self.assertTrue(torch.equal(after[name], before[name]), f"{name} keeps its initialisation")
        self.assertTrue(torch.equal(after["stem.conv.weight"], src["stem.conv.weight"]))
        self.assertIn("conf_in.bias", [t["name"] for t in rec["copied"]])
        self.assertEqual(rec["unused"], [{"name": "extra.weight", "shape": [2, 2]}])
        # New entries without a prior are refused, not zero-filled silently.
        wide = ProposeV0(ModelConfig(**SMALL, width=125), layout=wide_layout())
        with self.assertRaises(ValueError):
            warm.warm_start(wide, src, L.LAYOUT_1, wide_layout())
        with self.assertRaises(ValueError):
            warm.load_source(self.v1_dev / "manifest.json") if False else warm.warm_start(wide, src, L.LAYOUT_1, wide_layout(), None)

    def test_columns_follow_their_names_not_their_positions(self) -> None:
        """A layout that holds the source's entries elsewhere in the row, and drops one: each kept entry's column goes
        where its name is."""
        import numpy as np
        import torch

        from enth_ml.model import layout as L
        from enth_ml.model.net import ModelConfig, ProposeV0
        from enth_ml.train import warm

        b = L.LAYOUT_1.to_block()
        # Layout 1 with two new continuous entries in front and noise1.level (index 9) renamed away.
        names = ["new.a", "new.b"] + b["entries"]
        names[2 + 9] = "noise9.level"
        shift = lambda v: v + 2  # noqa: E731
        block = {
            "id": 903, "name": "propose-layout/test-shifted", "width": 104, "sha256": "cd" * 32, "entries": names,
            "segments": [{"kind": s["kind"], "start": 0 if s["start"] == 0 else shift(s["start"]), "end": shift(s["end"])} for s in b["segments"]],
            "groups": [{"name": g["name"], "start": shift(g["start"]), "end": shift(g["end"])} for g in b["groups"]],
            "swaps": [{"name": w["name"], "pairs": [[shift(x), shift(y)] for x, y in w["pairs"]]} for w in b["swaps"]],
        }  # fmt: skip
        lay = L.Layout.from_block(block)
        src = torch.load(self.source, map_location="cpu", weights_only=False)["model"]
        m = ProposeV0(ModelConfig(**SMALL, width=104), layout=lay)
        prior = {"mean": np.full(104, 0.25), "count": np.ones(104), "samples": 1, "shards": 1}
        prior["count"][1] = 0  # no label ever seen for new.b
        rec = warm.warm_start(m, src, L.LAYOUT_1, lay, prior)
        sd = m.state_dict()
        keep = [j for j in range(102) if j != 9]
        self.assertTrue(torch.equal(sd["hyp_w"][..., [j + 2 for j in keep]], src["hyp_w"][..., keep]))
        self.assertTrue(torch.equal(sd["hyp_b"][..., [j + 2 for j in keep]], src["hyp_b"][..., keep]))
        self.assertTrue(torch.equal(sd["hyp_w"][..., [0, 1, 11]], torch.zeros(4, 16, 3)))
        self.assertTrue(torch.allclose(sd["hyp_b"][:, [0, 11]], torch.full((4, 2), float(np.log(0.25 / 0.75)))))
        self.assertTrue(torch.equal(sd["hyp_b"][:, 1], torch.zeros(4)), "an entry no label was seen for starts even")
        self.assertEqual((rec["new_entries"], rec["dropped_entries"]), (["new.a", "new.b", "noise9.level"], ["noise1.level"]))
        self.assertEqual(rec["prior"]["entries_without_a_label"], ["new.b"])
        self.assertEqual(rec["widened"][0]["columns_copied"], 101)

    def test_the_command_line_sets_the_key(self) -> None:
        from unittest import mock

        from enth_ml.train import __main__ as cli
        from enth_ml.train import loop

        cfg_path = self.dir / "cli.json"
        d = self.cfg("warm-cli", init_from="").to_dict()
        self.assertNotIn("init_from", d, "a scratch config holds no such key")
        cfg_path.write_text(json.dumps(d))
        seen = {}
        with mock.patch.object(loop, "train", lambda cfg, **kw: seen.update(init_from=cfg.init_from) or {"state": "finished"}):
            self.assertEqual(cli.main(["run", "--config", str(cfg_path), "--init-from", str(self.source)]), 0)
            self.assertEqual(seen["init_from"], str(self.source))
            self.assertEqual(cli.main(["run", "--config", str(cfg_path)]), 0)
            self.assertEqual(seen["init_from"], "", "without the flag the run starts from scratch")


if __name__ == "__main__":
    unittest.main()
