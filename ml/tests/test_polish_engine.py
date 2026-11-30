"""Lane DPL: the twin, the probes, the metric's copy and the polish against the real engine.

Skipped unless ``ENTH_BIN`` names a release build of the ``enth`` CLI (``cargo build --release -p enth-cli``) and
torch is installed. These are the per-module fidelity checks of docs/s2b-polish.md in miniature; the numbers of
record come from ``python -m enth_ml.polish fidelity``.
"""

from __future__ import annotations

import copy
import math
import unittest

from polish_support import PERF, enth_binary, needs_engine, starter_patch


def snr_db(mine, theirs) -> float:
    err = float(((mine - theirs) ** 2).sum())
    return 10.0 * math.log10(float((theirs**2).sum()) / max(err, 1e-300))


@needs_engine
class AgainstTheEngine(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        import torch

        from enth_ml.polish.engine import Engine

        torch.set_num_threads(1)
        cls.torch = torch
        cls.engine = Engine(enth_binary())

    def mid(self, patch: dict, perf: dict):
        audio, rate = self.engine.render(patch, perf)
        self.assertEqual(rate, 48_000)
        return self.torch.from_numpy(0.5 * (audio[0] + audio[1]))

    def test_the_specs_are_the_catalogues(self) -> None:
        from enth_ml.polish.scale import SPECS

        for (kind, key), spec in SPECS.items():
            with self.subTest(kind=kind, key=key):
                rows = {p["key"]: p for p in self.engine.run("params", kind)["params"]}
                self.assertEqual((rows[key]["min"], rows[key]["max"], rows[key]["scale"]), (spec.lo, spec.hi, spec.scale))
                self.assertTrue(rows[key]["modulatable"])
        # A power scale's exponent is not printed: 625 ms is the middle of 0..10 s (docs/dsp/catalogue.md).
        self.assertAlmostEqual(float(SPECS[("adsr", "attack")].from_norm(self.torch.tensor(0.5))), 625.0)
        self.assertAlmostEqual(SPECS[("svf", "cutoff")].to_norm(632.4555), 0.5, places=6)

    def test_the_envelope_is_the_engines(self) -> None:
        """The engine's own envelope, read back through a probe, against the closed form: every tick."""
        from enth_ml.polish.adsr import adsr_levels
        from enth_ml.polish.twin import Twin

        patch = starter_patch()
        # A route into env2's decay makes the scope probe env2; the depth is too small to move a tick.
        patch["routes"].append({"src": "velocity", "dst": "env2.decay", "depth": 1e-6})
        twin = Twin(self.engine, patch, PERF)
        self.assertIn("env2", twin.scope.probed)
        p = {k: self.torch.tensor(float(v), dtype=self.torch.float64) for k, v in patch["modulators"][1]["params"].items()}
        mine = adsr_levels(
            p["attack"], p["decay"], p["sustain"], p["release"],
            k_on=twin.k_on, k_off=twin.k_off, n_seg=twin.n_seg, sample_rate=48_000.0,
        )
        self.assertLess(float((mine - twin.probes["env2"]).abs().max()), 2e-5)

    def test_the_twin_renders_what_the_engine_renders(self) -> None:
        from enth_ml.polish.twin import Twin

        patch = starter_patch()
        twin = Twin(self.engine, patch, PERF)
        self.assertEqual(twin.stem_renders, 4)  # three generators and the LFO's probe
        theta = twin.theta0()
        self.assertGreater(snr_db(twin.render(theta), self.mid(patch, twin.perf)), 90.0)
        self.torch.manual_seed(5)
        for _ in range(2):
            moved = (theta + (self.torch.rand_like(theta) * 2.0 - 1.0) * 0.15).clamp(0.0, 1.0)
            self.assertGreater(snr_db(twin.render(moved), self.mid(twin.patch_at(moved), twin.perf)), 90.0)

    def test_every_filter_mode_and_a_tick_boundary(self) -> None:
        from enth_ml.polish.twin import Twin

        for mode in ("bp", "hp", "notch"):
            with self.subTest(mode=mode):
                patch = starter_patch()
                patch["voice_fx"][0]["params"].update(mode=mode, drive=0.0, keytrack=0.0)
                # 2 ms is exactly 3 control steps at 48 kHz: the twin must not make it 4.
                patch["modulators"][0]["params"]["attack"] = 2.0
                twin = Twin(self.engine, patch, PERF)
                self.assertGreater(snr_db(twin.render(twin.theta0()), self.mid(patch, twin.perf)), 90.0)

    def test_the_cut_behind_a_distortion(self) -> None:
        from enth_ml.polish.twin import Twin

        patch = starter_patch()
        dist = {"mode": "soft", "drive": 12.0, "bias": 0.0, "bits": 8.0, "rate": 6000.0, "tone": 20000.0,
                "keep_lows": 20.0, "oversample": "x2", "mix": 100.0}
        patch["voice_fx"].insert(0, {"id": "dist1", "kind": "dist", "params": dist})
        twin = Twin(self.engine, patch, PERF)
        self.assertEqual((twin.scope.cut, twin.stem_renders), ("chain", 2))
        self.assertNotIn("osc2.level", [p.name for p in twin.params])
        theta = twin.theta0()
        moved = (theta + 0.1).clamp(0.0, 1.0)
        self.assertGreater(snr_db(twin.render(moved), self.mid(twin.patch_at(moved), twin.perf)), 90.0)

    def test_the_metrics_copy_is_enth_compares(self) -> None:
        from enth_ml.polish.engine import write_wav_f32
        from enth_ml.polish.loss import MetricV1

        a, b = starter_patch(), starter_patch()
        b["voice_fx"][0]["params"]["cutoff"] = 2500.0
        b["modulators"][0]["params"]["decay"] = 90.0
        perf = dict(PERF, dur_s=1.2)
        target = self.mid(b, perf)
        wav = self.engine.dir / "metric-target.wav"
        write_wav_f32(wav, target.numpy(), 48_000)
        metric = MetricV1(48_000.0)
        mine = float(metric(self.mid(a, perf), metric.logmel(target)))
        theirs = self.engine.compare(a, wav, perf)
        self.assertGreater(theirs, 0.05)
        self.assertLess(abs(mine - theirs), 2e-3)

    def test_the_polish_keeps_only_what_the_engine_confirms(self) -> None:
        from enth_ml.polish.engine import write_wav_f32
        from enth_ml.polish.polish import PolishCfg, polish

        start = starter_patch()
        goal = copy.deepcopy(start)
        goal["voice_fx"][0]["params"]["cutoff"] = 1800.0
        goal["modulators"][0]["params"]["sustain"] = 35.0
        perf = dict(PERF, dur_s=1.2)
        target = self.mid(goal, perf)
        wav = self.engine.dir / "polish-target.wav"
        write_wav_f32(wav, target.numpy(), 48_000)
        before = self.engine.renders
        result = polish(self.engine, start, perf, str(wav), target, PolishCfg(steps=20, verify_at=(10, 20)))
        self.assertEqual(result.renders, self.engine.renders - before)
        self.assertEqual(result.renders, 4 + 1 + 2)  # stems and the probe, the start's score, two checkpoints
        self.assertLess(result.distance, 0.8 * result.start_distance)
        # What comes back is a patch the engine scored, at the score it got.
        self.assertEqual(self.engine.compare(result.patch, wav, perf), result.distance)
        for step in result.trace:
            self.assertLess(abs(step["twin_loss"] - step["distance"]), 2e-3)
        # Nothing outside the twin's parameters moved.
        self.assertEqual(result.patch["generators"][0]["params"]["semi"], start["generators"][0]["params"]["semi"])
        self.assertEqual(result.patch["voice_fx"][0]["params"]["drive"], start["voice_fx"][0]["params"]["drive"])


if __name__ == "__main__":
    unittest.main()
