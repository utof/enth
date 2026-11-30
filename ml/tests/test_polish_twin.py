"""Lane DPL: the twin's pure parts against plain reference implementations (no engine needed)."""

from __future__ import annotations

import math
import unittest

from polish_support import PERF, needs_torch, starter_patch


@needs_torch
class Envelope(unittest.TestCase):
    CASES = [
        (5.0, 300.0, 70.0, 400.0),
        (0.0, 0.0, 100.0, 0.0),  # the gate envelope: the 1 ms minimum ramp
        (0.0, 120.0, 0.0, 50.0),  # a pluck
        (400.0, 600.0, 85.0, 900.0),  # note-off during the decay
        (900.0, 100.0, 50.0, 300.0),  # note-off during the attack
        (3.3, 7.7, 33.0, 2.9),  # short segments: the flattened curve
        (0.0, 0.0, 100.0, 20000.0),  # the stems' flat envelope
    ]

    def test_the_closed_form_is_the_state_machine(self) -> None:
        import torch

        from enth_ml.polish.adsr import adsr_levels, reference_levels

        for sr in (48_000.0, 44_100.0):
            for a, d, s, r in self.CASES:
                for k_on, k_off, n in ((0, 600, 1500), (8, 100, 400), (3, 4, 60)):
                    with self.subTest(sr=sr, adsr=(a, d, s, r), on=k_on, off=k_off):
                        t = [torch.tensor(v, dtype=torch.float64) for v in (a, d, s, r)]
                        got = adsr_levels(*t, k_on=k_on, k_off=k_off, n_seg=n, sample_rate=sr).tolist()
                        want = reference_levels(a, d, s, r, k_on=k_on, k_off=k_off, n_seg=n, sample_rate=sr)
                        self.assertLess(max(abs(x - y) for x, y in zip(got, want)), 1e-12)

    def test_segment_lengths_and_exact_ends(self) -> None:
        import torch

        from enth_ml.polish.adsr import adsr_levels

        t = [torch.tensor(v, dtype=torch.float64) for v in (5.0, 300.0, 70.0, 400.0)]
        y = adsr_levels(*t, k_on=0, k_off=1000, n_seg=1700, sample_rate=48_000.0).tolist()
        # docs/dsp/envelope.md: the default envelope's times are 8, 450 and 600 ticks at 48 kHz.
        self.assertEqual(y[7], 1.0)
        self.assertLess(y[6], 1.0)
        self.assertEqual(y[7 + 450], y[900])  # the sustain level, reached exactly at the decay's last tick
        self.assertAlmostEqual(y[900], 0.7, places=12)
        self.assertGreater(y[7 + 449], y[900])
        self.assertEqual(y[999 + 600], 0.0)
        self.assertGreater(y[999 + 599], 0.0)

    def test_the_gradient_sees_the_shift_of_what_follows(self) -> None:
        import torch

        from enth_ml.polish.adsr import adsr_levels

        # A longer attack delays the decay: just after the attack, the level is higher for a longer attack.
        a = torch.tensor(40.0, dtype=torch.float64, requires_grad=True)
        rest = [torch.tensor(v, dtype=torch.float64) for v in (200.0, 10.0, 100.0)]
        y = adsr_levels(a, *rest, k_on=0, k_off=900, n_seg=1000, sample_rate=48_000.0)
        (g,) = torch.autograd.grad(y[120], a)
        self.assertGreater(float(g), 0.0)
        # ... and it agrees in sign and roughly in size with a finite difference over whole ticks.
        hi = adsr_levels(a.detach() + 4.0, *rest, k_on=0, k_off=900, n_seg=1000, sample_rate=48_000.0)[120]
        lo = adsr_levels(a.detach() - 4.0, *rest, k_on=0, k_off=900, n_seg=1000, sample_rate=48_000.0)[120]
        fd = float(hi - lo) / 8.0
        self.assertGreater(fd, 0.0)
        self.assertLess(abs(float(g) - fd) / fd, 0.25)

    def test_velocity_scales_the_output(self) -> None:
        import torch

        from enth_ml.polish.adsr import adsr_levels

        t = [torch.tensor(v, dtype=torch.float64) for v in (0.0, 0.0, 100.0, 0.0)]
        y = adsr_levels(*t, k_on=0, k_off=50, n_seg=40, sample_rate=48_000.0, velocity=0.5, velocity_pct=40.0)
        self.assertAlmostEqual(float(y[10]), 0.8, places=12)


@needs_torch
class Bounds(unittest.TestCase):
    def test_a_value_at_its_bound_still_has_a_gradient(self) -> None:
        import torch

        from enth_ml.polish.adsr import adsr_levels
        from enth_ml.polish.scale import SPECS, clamp_pass

        x = torch.tensor([-0.5, 0.0, 0.3, 1.0, 1.5], dtype=torch.float64, requires_grad=True)
        y = clamp_pass(x, 0.0, 1.0)
        self.assertEqual(y.tolist(), [0.0, 0.0, 0.3, 1.0, 1.0])
        y.sum().backward()
        self.assertEqual(x.grad.tolist(), [0.0, 1.0, 1.0, 1.0, 0.0])  # torch.clamp gives 0 at 0.0 and at 1.0
        # A level of exactly 100 % and a sustain of exactly 100 % can be moved back inside.
        n = torch.tensor(1.0, dtype=torch.float64, requires_grad=True)
        (g,) = torch.autograd.grad(SPECS[("osc", "level")].from_norm(n), n)
        self.assertEqual(float(g), 100.0)
        s = torch.tensor(100.0, dtype=torch.float64, requires_grad=True)
        t = [torch.tensor(v, dtype=torch.float64) for v in (5.0, 300.0, 400.0)]
        y = adsr_levels(t[0], t[1], s, t[2], k_on=0, k_off=900, n_seg=1000, sample_rate=48_000.0)
        (g,) = torch.autograd.grad(y[500], s)
        self.assertGreater(float(g), 0.0)


@needs_torch
class Filter(unittest.TestCase):
    def test_the_scan_is_the_per_sample_recursion(self) -> None:
        import torch

        from enth_ml.polish.svf import coefficients, k_from_resonance, ramp, svf, svf_reference

        torch.manual_seed(3)
        segments = 37
        u = torch.rand(segments, 32, dtype=torch.float64) * 2.0 - 1.0
        cutoff = 20.0 * torch.exp(torch.rand(segments, dtype=torch.float64) * math.log(1000.0))
        resonance = torch.rand(segments, dtype=torch.float64) * 100.0
        c = ramp(coefficients(cutoff, k_from_resonance(resonance), 48_000.0), 0)
        flat = [tuple(row) for row in c.reshape(-1, 4).tolist()]
        for mode in ("lp", "bp", "hp", "notch"):
            with self.subTest(mode=mode):
                got = svf(u, c, mode).reshape(-1)
                want = torch.tensor(svf_reference(u.reshape(-1).tolist(), flat, mode), dtype=torch.float64)
                self.assertLess(float((got - want).abs().max()), 1e-9)

    def test_landmarks_of_the_resonance_map_and_the_response(self) -> None:
        import torch

        from enth_ml.polish.svf import coefficients, drive_bc, k_from_resonance, ramp, svf

        # docs/dsp/svf.md: Q = 0.5 at 0 %, 25 at 100 %; k = 1 / Q.
        k = k_from_resonance(torch.tensor([0.0, 100.0], dtype=torch.float64))
        self.assertAlmostEqual(float(k[0]), 2.0, places=12)
        self.assertAlmostEqual(float(k[1]), 1.0 / 25.0, places=9)
        # 0 dB of drive is the identity; b + c / 3 = 1 at every drive (the reference level passes unchanged).
        bc = drive_bc(torch.tensor([0.0, 6.0, 24.0], dtype=torch.float64))
        self.assertEqual(bc[0].tolist(), [1.0, 0.0])
        self.assertLess(float((bc[:, 0] + bc[:, 1] / 3.0 - 1.0).abs().max()), 1e-12)
        # A low-pass passes DC with gain 1 and a 1 kHz sine at its cutoff with gain Q.
        n = 600
        sr = 48_000.0
        t = torch.arange(n * 32, dtype=torch.float64) / sr
        res = torch.full((n,), 50.0, dtype=torch.float64)
        c = ramp(coefficients(torch.full((n,), 1000.0, dtype=torch.float64), k_from_resonance(res), sr), 0)
        dc = svf(torch.ones(n, 32, dtype=torch.float64), c, "lp").reshape(-1)
        self.assertAlmostEqual(float(dc[-1]), 1.0, places=6)
        y = svf(torch.sin(2.0 * math.pi * 1000.0 * t).reshape(n, 32), c, "lp").reshape(-1)
        q = 0.5 * 50.0**0.5
        self.assertAlmostEqual(float(y[-4800:].abs().max()), q, delta=0.01 * q)

    def test_a_fresh_voice_starts_at_its_own_coefficients(self) -> None:
        import torch

        from enth_ml.polish.svf import ramp

        v = torch.tensor([1.0, 2.0, 4.0, 8.0], dtype=torch.float64)
        r = ramp(v, 2)
        self.assertEqual(r[2].tolist(), [4.0] * 32)  # the note's first segment does not ramp from before the note
        self.assertAlmostEqual(float(r[3, 0]), 4.0 + 4.0 / 32.0)
        self.assertEqual(float(r[3, 31]), 8.0)


@needs_torch
class Metric(unittest.TestCase):
    def test_identity_gain_invariance_and_a_known_loudness(self) -> None:
        import torch

        from enth_ml.polish.loss import MetricV1

        m = MetricV1(48_000.0)
        t = torch.arange(3 * 48_000, dtype=torch.float64) / 48_000.0
        sine = 0.1 * torch.sin(2.0 * math.pi * 997.0 * t)
        # enth-analysis' own test: a 997 Hz sine of amplitude 0.1 reads -23.01 LUFS.
        self.assertAlmostEqual(float(m.lufs(sine)), -23.01, delta=0.05)
        torch.manual_seed(1)
        x = torch.randn(48_000, dtype=torch.float64) * 0.1 * torch.exp(-t[:48_000] * 3.0)
        target = m.logmel(x)
        self.assertEqual(float(m(x, target)), 0.0)
        self.assertLess(float(m(0.25 * x, target)), 1e-9)  # every clip is scaled to -23 LUFS first
        self.assertGreater(float(m(x.flip(0), target)), 0.1)
        self.assertEqual([tuple(a.shape) for a in target], [(45, 64), (92, 64), (186, 64)])

    def test_the_mel_bank_matches_the_documented_shape(self) -> None:
        from enth_ml.polish.loss import mel_bank

        bank = mel_bank(48_000.0, 2048)
        self.assertEqual(tuple(bank.shape), (1025, 64))
        self.assertTrue(bool((bank.sum(0) > 0).all()))
        # 30 Hz to 16 kHz: nothing below bin 1 or above 16 kHz.
        self.assertEqual(float(bank[0].sum()), 0.0)
        self.assertEqual(float(bank[int(16_000 / (48_000 / 2048)) + 1 :].sum()), 0.0)


@needs_torch
class Scope(unittest.TestCase):
    def test_what_moves_in_the_starter_patch(self) -> None:
        from enth_ml.polish import scope as sc

        s = sc.analyse(starter_patch(), PERF)
        self.assertTrue(s.ok)
        self.assertEqual(s.cut, "levels")
        self.assertEqual(s.filters, ["filter1"])
        self.assertEqual(s.probed, ["lfo1"])
        self.assertEqual(sorted(s.moved_envs), ["env1", "env2"])
        names = [p.name for p in s.params]
        self.assertIn("filter1.cutoff", names)
        self.assertIn("osc2.level", names)
        self.assertIn("route:env2>filter1.cutoff#0", names)
        # Never pitch, waveform, pulse width, drive or anything discrete.
        for n in names:
            self.assertFalse(any(k in n for k in ("semi", "fine", "wave", ".pw", "drive", "mode", "rate")), n)

    def test_what_falls_out(self) -> None:
        from enth_ml.polish import scope as sc

        p = starter_patch()
        p["fx"] = [{"id": "reverb1", "kind": "reverb", "params": {}}]
        s = sc.analyse(p, PERF)
        self.assertFalse(s.ok)
        self.assertIn("global effect", s.reasons[0])
        p["fx"][0]["enabled"] = False
        self.assertTrue(sc.analyse(p, PERF).ok)
        # An envelope that also bends the pitch is evaluated but not moved: the stems hold its effect.
        p["routes"].append({"src": "env2", "dst": "osc1.fine", "depth": 10.0})
        s = sc.analyse(p, PERF)
        self.assertEqual(s.moved_envs, ["env1"])
        self.assertIn("env2", s.twin_envs)
        # A distortion in the chain moves the cut behind it: the levels stay in the stem.
        p = starter_patch()
        p["voice_fx"].insert(0, {"id": "dist1", "kind": "dist", "params": {}})
        s = sc.analyse(p, PERF)
        self.assertEqual((s.cut, s.filters, s.generators), ("chain", ["filter1"], []))
        p["voice_fx"].append({"id": "dist2", "kind": "dist", "params": {}})
        s = sc.analyse(p, PERF)
        self.assertEqual(s.filters, [])
        self.assertEqual([q.group for q in s.params], ["adsr"] * 4)

    def test_stem_and_probe_patches(self) -> None:
        from enth_ml.polish import scope as sc

        p = starter_patch()
        s = sc.analyse(p, PERF)
        stem = sc.stem_patch(p, s, "osc2")
        self.assertEqual([g["params"]["level"] for g in stem["generators"]], [0.0, 100.0, 0.0])
        self.assertFalse(sc.find(stem, "filter1")["enabled"])
        self.assertEqual(stem["voice"]["amp_env"], sc.FLAT_ENV)
        self.assertEqual(stem["routes"], [])
        probe = sc.probe_patch(p, "lfo1")
        self.assertEqual([g["kind"] for g in probe["generators"]], ["noise"])
        self.assertEqual(probe["routes"], [{"src": "lfo1", "dst": "voice.pan", "depth": 50.0}])
        self.assertEqual(p, starter_patch())  # the input is never edited


if __name__ == "__main__":
    unittest.main()


class Targets(unittest.TestCase):
    """The manifest reader needs neither torch nor the engine (``targets`` imports numpy only)."""

    MANIFEST = """
[quality]
core = ["a-tune", "b-dev", "not-there-yet"]
sealed = ["c-test"]

[[target]]
id = "a-tune"
set = "pairs"
split = "tune"

[[target]]
id = "b-dev"
set = "bass"
split = "dev"

[[target]]
id = "b2-dev"
set = "synth-gen"
split = "dev"

[[target]]
id = "c-test"
set = "bass"
split = "test"
"""

    def test_the_test_split_is_never_read(self) -> None:
        import pathlib
        import tempfile

        try:
            from enth_ml.polish import targets
        except ImportError as e:  # numpy lives in the train group
            self.skipTest(f"the train dependency group is not synced: {e}")
        with tempfile.TemporaryDirectory() as tmp:
            repo = pathlib.Path(tmp)
            (repo / "sets.toml").write_text(self.MANIFEST, encoding="utf-8")
            ids = lambda **kw: [t["id"] for t in targets.load_targets(repo, manifest="sets.toml", **kw)]  # noqa: E731
            self.assertEqual(ids(), ["b-dev", "b2-dev"])
            self.assertEqual(ids(sets=("bass",)), ["b-dev"])
            self.assertEqual(ids(sets=("bass",), ids_key="quality.core"), ["a-tune", "b-dev"])
            self.assertEqual(ids(split="tune"), ["a-tune"])
            with self.assertRaises(ValueError):
                ids(split="test")
            with self.assertRaises(ValueError):
                ids(ids_key="quality.sealed")
