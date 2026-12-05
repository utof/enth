"""Lane MLW (S2b step 2): the pad at load. A ``ds1`` sample's layout-2 label is its layout-1 label widened by the
table Rust writes (``decode::Pad``, ``layout-v2.json``'s ``pad``), and the loader applies it as it reads a layout-1
shard. The acceptance check: **a padded ``ds1`` batch equals what ``encode`` under layout 2 gives, through Rust's test
file** (``crates/enth-solver/tests/fixtures/layout-v2-pad-samples.json``: twelve generator-v1 samples, each with its
layout-1 label and mask and the layout-2 ones Rust's pad gives, which ``Pad::agrees`` holds equal to ``encode``'s bar the
pad's ``unlabelled`` columns, the ``osc`` interval classes, which carry no loss)."""

from __future__ import annotations

import json
import pathlib
import tempfile
import unittest

from train_support import needs_numpy, needs_torch

ROOT = pathlib.Path(__file__).resolve().parents[2]
BLOCK = ROOT / "crates/enth-solver/src/propose/layout-v2.json"
FIXTURE = ROOT / "crates/enth-solver/tests/fixtures/layout-v2-pad-samples.json"


def layout_2():
    from enth_ml.model import layout as L

    return L.Layout.from_block(json.loads(BLOCK.read_text()))


def fixture(np):
    f = json.loads(FIXTURE.read_text())
    s = f["samples"]
    arr = lambda key, dt: np.array([x[key] for x in s], dtype=dt)  # noqa: E731
    return f, arr("label_1", np.float32), arr("mask_1", np.float32), arr("label_2", np.float32), arr("mask_2", np.float32)


@needs_numpy
class Pad(unittest.TestCase):
    def test_the_fixture_is_for_the_pinned_layouts(self) -> None:
        import numpy as np

        from enth_ml.model import layout as L

        f, l1, m1, l2, m2 = fixture(np)
        self.assertEqual((f["layout_1_sha256"], f["layout_2_sha256"]), (L.LAYOUT_SHA256, L.LAYOUT_2_SHA256))
        self.assertEqual((l1.shape, m1.shape, l2.shape, m2.shape), ((12, 102), (12, 102), (12, 346), (12, 346)))
        lay = layout_2()
        self.assertTrue(lay.pinned)
        self.assertEqual((lay.pad.from_layout, lay.pad.from_width, lay.pad.width), (1, 102, 346))

    def test_a_padded_batch_is_rusts_label_bit_for_bit(self) -> None:
        import numpy as np

        from enth_ml.train.shards import pad_arrays

        _, l1, m1, l2, m2 = fixture(np)
        out = pad_arrays(layout_2().pad, {"label": l1, "mask": m1})
        self.assertEqual(out["label"].dtype, np.float32)
        # Bit for bit: the values as integers, so -0.0 and NaN could not hide.
        self.assertTrue(np.array_equal(out["label"].view(np.uint32), l2.view(np.uint32)))
        self.assertTrue(np.array_equal(out["mask"].view(np.uint32), m2.view(np.uint32)))
        # One sample at a time gives the same rows (the pad holds no state across a batch).
        for i in range(len(l1)):
            one = pad_arrays(layout_2().pad, {"label": l1[i : i + 1], "mask": m1[i : i + 1]})
            self.assertTrue(np.array_equal(one["label"][0].view(np.uint32), l2[i].view(np.uint32)), i)
            self.assertTrue(np.array_equal(one["mask"][0], m2[i]), i)

    def test_what_the_pad_does_and_does_not_know(self) -> None:
        import numpy as np

        from enth_ml.train.shards import pad_arrays

        lay = layout_2()
        _, l1, m1, _, _ = fixture(np)
        out = pad_arrays(lay.pad, {"label": l1, "mask": m1})
        # The prefix is the layout-1 label untouched.
        self.assertTrue(np.array_equal(out["label"][:, :102], l1) and np.array_equal(out["mask"][:, :102], m1))
        # The osc interval classes (282-313) carry no loss: a ds1 label cannot hold them (rule 6).
        self.assertEqual(lay.pad.unlabelled, ((282, 298), (298, 314)))
        self.assertTrue((out["mask"][:, 282:314] == 0).all())
        # The LFOs' phase and one-shot groups follow their shape group's mask (lfo1 52, lfo2 59).
        for a, b, src in lay.pad.copies:
            self.assertTrue(np.array_equal(out["mask"][:, a:b], np.repeat(m1[:, src : src + 1], b - a, axis=1)), (a, b, src))
        # The six new modules are off and labelled off, with a loss (a ds1 sample has none of them).
        self.assertTrue((out["label"][:, 212:218] == 0).all() and (out["mask"][:, 212:218] == 1).all())
        # A label already 346 wide passes through; one of another width is refused.
        wide = {"label": out["label"], "mask": out["mask"]}
        self.assertIs(pad_arrays(lay.pad, wide), wide)
        with self.assertRaises(ValueError):
            pad_arrays(lay.pad, {"label": l1[:, :100], "mask": m1[:, :100]})

    def test_a_malformed_pad_is_refused(self) -> None:
        from enth_ml.model import layout as L

        good = json.loads(BLOCK.read_text())
        for edit in (
            lambda b: b["pad"].update(from_width=101),
            lambda b: b["pad"]["values"].pop(),
            lambda b: b["pad"]["mask"].__setitem__(0, 2),
            lambda b: b["pad"]["mask_copies"].append({"start": 10, "end": 12, "source": 52}),
            lambda b: b["pad"]["unlabelled"].append({"start": 212, "end": 218}),  # those keep a loss
        ):
            b = json.loads(json.dumps(good))
            edit(b)
            with self.assertRaises(L.LayoutMismatch):
                L.Layout.from_block(b)


@needs_torch
class PadAtLoad(unittest.TestCase):
    """The fixture's samples written as a layout-1 shard and read back through every reader the loop uses."""

    @classmethod
    def setUpClass(cls) -> None:
        import numpy as np

        from enth_ml.train import shards as S

        cls.tmp = tempfile.TemporaryDirectory()
        cls.dir = pathlib.Path(cls.tmp.name)
        _, cls.l1, cls.m1, cls.l2, cls.m2 = fixture(np)
        n = len(cls.l1)
        rng = np.random.default_rng(7)
        arrays = {
            "mel": rng.normal(-9, 2, (n, 3, 128, 64)).astype(np.float32), "context": np.zeros((n, 5), np.float32), "label": cls.l1, "mask": cls.m1,
            "index": np.arange(n, dtype=np.uint64), "seed": np.arange(n, dtype=np.uint64), "gen_seed": np.zeros(n, np.uint64),
            "rate": np.full(n, 48000, np.uint32), "source": np.zeros(n, np.uint8),
        }  # fmt: skip
        cls.path = cls.dir / "shard-000000.bin"
        S.write_shard(cls.path, arrays, {"ds1": 1, "stream": "r3/train", "run_seed": 1, "shard": 0, "first_index": 0, "candidates": n})

    @classmethod
    def tearDownClass(cls) -> None:
        cls.tmp.cleanup()

    def same(self, label, mask) -> None:
        import numpy as np

        self.assertTrue(np.array_equal(np.asarray(label).view(np.uint32), self.l2.view(np.uint32)))
        self.assertTrue(np.array_equal(np.asarray(mask), self.m2))

    def test_every_reader_pads(self) -> None:
        import numpy as np

        from enth_ml.train import data as Dt
        from enth_ml.train.shards import read_shard

        pad = layout_2().pad
        a = read_shard(self.path, Dt.TRAIN_ARRAYS, pad=pad)
        self.same(a["label"], a["mask"])
        self.assertEqual(read_shard(self.path, Dt.TRAIN_ARRAYS)["label"].shape, (12, 102), "no pad: as stored")
        dev = Dt.DevSet([(self.path, 12)], None, pad=pad)
        self.same(dev.arrays["label"], dev.arrays["mask"])
        ram = Dt.RamSlice([(self.path, 12)], "f2", pad=pad)
        self.same(ram.arrays["label"], ram.arrays["mask"])
        # The training batches: in the plan's order, so undo it by index before comparing.
        plan = Dt.EpochPlan([(self.path, 12)], seed=1, epoch=0, buffer_shards=2, batch_size=4)
        seq = ram.sequence(plan)
        got = list(Dt.batches_from(plan, 0, workers=0, pad=pad))
        lab = np.concatenate([b["label"].numpy() for b in got])
        msk = np.concatenate([b["mask"].numpy() for b in got])
        self.assertTrue(np.array_equal(lab.view(np.uint32), self.l2[seq].view(np.uint32)))
        self.assertTrue(np.array_equal(msk, self.m2[seq]))
        lab_r = np.concatenate([b["label"].numpy() for b in Dt.batches_from_ram(plan, 0, ram)])
        self.assertTrue(np.array_equal(lab_r, lab), "RAM and disk give the same padded batches")


if __name__ == "__main__":
    unittest.main()
