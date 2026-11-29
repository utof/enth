"""The twin of one patch under one performance: stems and probes from the engine, the smooth end in torch.

``Twin(engine, patch, perf)`` reads the patch against the scope, renders the stems and probes it needs (each one
engine render, counted by the ``Engine``), and from then on ``render(theta)`` gives the mid signal the engine would
give for the moved parameters ``theta`` (normalised, in ``scope.params`` order), differentiable in ``theta``, with
no further engine call.

One segment is 32 frames. A time in a performance becomes a frame by ``round(t * fs)`` and takes effect at the first
segment boundary at or after it, as ``enth-render`` does.
"""

from __future__ import annotations

import copy
import math

import numpy as np
import torch

from . import scope as sc
from .adsr import SEG, adsr_levels
from .engine import Engine
from .scale import SPECS, Spec, clamp_pass
from .svf import coefficients, drive_bc, k_from_resonance, ramp, saturate, svf

DTYPE = torch.float64
_NOTE_BASE = {"C": 0, "D": 2, "E": 4, "F": 5, "G": 7, "A": 9, "B": 11}


def note_key(note: int | str) -> int:
    """A MIDI key from a number or a name (``C3`` is 48, ``A4`` is 69)."""
    if isinstance(note, int):
        return note
    name = note.strip()
    key = _NOTE_BASE[name[0].upper()]
    rest = name[1:]
    while rest and rest[0] in "#b":
        key += 1 if rest[0] == "#" else -1
        rest = rest[1:]
    return key + 12 * (int(rest) + 1)


def to_norm(spec: Spec, x: torch.Tensor) -> torch.Tensor:
    x = clamp_pass(x, spec.lo, spec.hi)
    if spec.scale == "linear":
        n = (x - spec.lo) / (spec.hi - spec.lo)
    elif spec.scale == "log":
        n = torch.log(x / spec.lo) / math.log(spec.hi / spec.lo)
    else:
        n = ((x - spec.lo) / (spec.hi - spec.lo)).clamp(min=1e-300) ** (1.0 / spec.k)
    return clamp_pass(n, 0.0, 1.0)


class OutOfScope(ValueError):
    """The patch is outside the twin's scope; ``scope.reasons`` says why."""


class Twin:
    def __init__(
        self,
        engine: Engine,
        patch: dict,
        perf: dict,
        n_frames: int | None = None,
        sample_rate: int = 48_000,
        groups: tuple[str, ...] | None = None,
    ) -> None:
        """``groups`` limits what moves (``level``, ``svf``, ``adsr``, ``depth``); the rest stays at the patch's values."""
        self.patch = copy.deepcopy(patch)
        self.perf = perf
        self.scope = sc.analyse(patch, perf)
        if not self.scope.ok:
            raise OutOfScope("; ".join(self.scope.reasons))
        self.sr = sample_rate
        note = perf["notes"][0]
        self.key = note_key(note["note"])
        self.velocity = float(note.get("vel", 100)) / 127.0
        self.n_frames = n_frames if n_frames is not None else int(round(float(perf["dur_s"]) * sample_rate))
        self.perf = dict(perf, dur_s=self.n_frames / sample_rate)
        self.n_seg = -(-self.n_frames // SEG)
        self.k_on = -(-int(round(float(note.get("on_s", 0.0)) * sample_rate)) // SEG)
        self.k_off = min(-(-int(round(float(note["off_s"]) * sample_rate)) // SEG), self.n_seg + 1)
        if self.k_off <= self.k_on or self.k_on >= self.n_seg:
            raise OutOfScope("the note is not held for a segment inside the clip")
        self.params = [p for p in self.scope.params if groups is None or p.group in groups]
        self.index = {p.name: i for i, p in enumerate(self.params)}
        self.stem_renders = 0
        self._flat = self._amp_ramp(self._flat_levels())
        self.stems = self._render_stems(engine)
        self.probes = {m: self._render_probe(engine, m) for m in self.scope.probed}

    # ----- the engine's part -------------------------------------------------------------------------------------

    def _flat_levels(self) -> torch.Tensor:
        z = torch.zeros((), dtype=DTYPE)
        return adsr_levels(
            z, z, z + 100.0, z + sc.STEM_RELEASE_MS, k_on=self.k_on, k_off=self.k_off, n_seg=self.n_seg, sample_rate=self.sr
        ).detach()

    @staticmethod
    def _amp_ramp(levels: torch.Tensor) -> torch.Tensor:
        """The amp stage's per-sample gain ``[S, 32]``: linear from the previous segment's level, from 0 at the start."""
        prev = torch.cat([torch.zeros(1, dtype=levels.dtype), levels[:-1]])
        w = torch.arange(1, SEG + 1, dtype=levels.dtype) / SEG
        return prev.unsqueeze(1) + (levels - prev).unsqueeze(1) * w

    def _segments(self, x: np.ndarray) -> torch.Tensor:
        pad = self.n_seg * SEG - x.shape[-1]
        if pad < 0:
            x = x[..., : self.n_seg * SEG]
        elif pad:
            x = np.concatenate([x, np.zeros(x.shape[:-1] + (pad,))], axis=-1)
        return torch.from_numpy(np.ascontiguousarray(x)).to(DTYPE).reshape(*x.shape[:-1], self.n_seg, SEG)

    def _render_stems(self, engine: Engine) -> dict[str | None, torch.Tensor]:
        """Each stem as the voice signal before the twin's part: the render divided by the flat envelope's gain."""
        names = self.scope.generators if self.scope.cut == "levels" else [None]
        gain = self._flat * math.cos(math.pi / 4.0)
        out = {}
        for g in names:
            audio, rate = engine.render(sc.stem_patch(self.patch, self.scope, g), self.perf)
            if rate != self.sr:
                raise OutOfScope(f"the engine rendered at {rate} Hz, the twin expects {self.sr}")
            self.stem_renders += 1
            mid = self._segments(0.5 * (audio[0] + audio[1]))
            out[g] = torch.where(gain > 0.0, mid / gain.clamp(min=1e-30), torch.zeros_like(mid))
        return out

    def _render_probe(self, engine: Engine, source: str) -> torch.Tensor:
        """A modulator's value at the end of each segment, read from the pan it was routed to."""
        audio, _ = engine.render(sc.probe_patch(self.patch, source), self.perf)
        self.stem_renders += 1
        seg = self._segments(audio)  # [2, S, 32]
        left, right = seg[0, :, SEG - 1].abs().numpy(), seg[1, :, SEG - 1].abs().numpy()
        value = 4.0 / math.pi * np.arctan2(right, left) - 1.0
        idx = np.arange(self.n_seg)
        full = (idx + 1) * SEG <= self.n_frames
        good = (left + right > 1e-6) & (idx >= self.k_on) & full
        if not good.any():
            return torch.zeros(self.n_seg, dtype=DTYPE)
        value = np.interp(idx, idx[good], value[good])
        value[idx < self.k_on] = 0.0
        return torch.from_numpy(value).to(DTYPE)

    # ----- the twin's part ---------------------------------------------------------------------------------------

    def theta0(self) -> torch.Tensor:
        return torch.tensor([p.spec.to_norm(p.plain) for p in self.params], dtype=DTYPE)

    def plain(self, theta: torch.Tensor) -> torch.Tensor:
        """Plain values of ``theta``, rounded to ``f32`` in value (not in gradient).

        The engine reads ``f32`` from the patch file, and an envelope time on a tick boundary (2 ms is exactly 3
        steps at 48 kHz) must not become 3.0000000000000004 steps, which would be 4 ticks.
        """
        if not self.params:
            return theta
        x = torch.stack([p.spec.from_norm(theta[i]) for i, p in enumerate(self.params)])
        return x + (x.detach().to(torch.float32).to(DTYPE) - x.detach())

    def patch_at(self, theta: torch.Tensor) -> dict:
        """The patch with the moved parameters at ``theta`` (as ``f32``, which is what the engine reads)."""
        p = copy.deepcopy(self.patch)
        for param, value in zip(self.params, self.plain(theta.detach()).tolist()):
            sc.set_value(p, param.name, value)
        return p

    def _value(self, name: str, plain: torch.Tensor) -> torch.Tensor:
        i = self.index.get(name)
        if i is not None:
            return plain[i]
        return torch.tensor(sc.get_value(self.patch, name), dtype=DTYPE)

    def _source(self, src: str, envs: dict[str, torch.Tensor]) -> torch.Tensor | float:
        if src in envs:
            return envs[src]
        if src in self.probes:
            return self.probes[src]
        if src == "velocity":
            return self.velocity
        if src == "key":
            return (self.key - 60.0) / 120.0
        if src == "modwheel":
            return 0.0
        if src.startswith("macro"):
            return float(self.patch["macros"][int(src[5:]) - 1]["value"])
        raise OutOfScope(f"no value for modulation source {src}")

    def _modulated(self, name: str, spec: Spec, plain: torch.Tensor, envs: dict[str, torch.Tensor]) -> torch.Tensor:
        """A destination's value per segment: ``from_norm(clamp(to_norm(base) + sum(depth / 100 * source)))``."""
        base = self._value(name, plain)
        terms = None
        for i in self.scope.routes:
            r = self.patch["routes"][i]
            if r["dst"] != name:
                continue
            depth = self._value(f"route:{r['src']}>{r['dst']}#{i}", plain) * 0.01
            term = depth * self._source(r["src"], envs)
            terms = term if terms is None else terms + term
        if terms is None:
            return base.expand(self.n_seg)
        return spec.from_norm(to_norm(spec, base) + terms + torch.zeros(self.n_seg, dtype=DTYPE))

    def render(self, theta: torch.Tensor) -> torch.Tensor:
        """The mid signal ``[n_frames]`` for the moved parameters ``theta`` (normalised)."""
        plain = self.plain(theta)
        envs = {}
        for e in self.scope.twin_envs:
            envs[e] = adsr_levels(
                self._value(f"{e}.attack", plain),
                self._value(f"{e}.decay", plain),
                self._value(f"{e}.sustain", plain),
                self._value(f"{e}.release", plain),
                k_on=self.k_on,
                k_off=self.k_off,
                n_seg=self.n_seg,
                sample_rate=self.sr,
                velocity=self.velocity,
                velocity_pct=float(sc.find(self.patch, e)["params"].get("velocity", 0.0)),
            )
        if self.scope.cut == "levels":
            x = torch.zeros(self.n_seg, SEG, dtype=DTYPE)
            for g in self.scope.generators:
                kind = sc.find(self.patch, g)["kind"]
                level = self._modulated(f"{g}.level", SPECS[(kind, "level")], plain, envs) * 0.01
                x = x + ramp(level, self.k_on) * self.stems[g]
        else:
            x = self.stems[None]
        for fid in self.scope.filters:
            f = sc.find(self.patch, fid)["params"]
            cutoff = self._modulated(f"{fid}.cutoff", SPECS[("svf", "cutoff")], plain, envs)
            resonance = self._modulated(f"{fid}.resonance", SPECS[("svf", "resonance")], plain, envs)
            drive = self._modulated(f"{fid}.drive", SPECS[("svf", "drive")], plain, envs)
            keytrack = float(f.get("keytrack", 0.0))
            if keytrack != 0.0:
                cutoff = cutoff * 2.0 ** ((self.key - 60.0) * keytrack / 1200.0)
            if bool((drive.detach() > 0.0).any()):
                x = saturate(x, ramp(drive_bc(drive), self.k_on))
            x = svf(x, ramp(coefficients(cutoff, k_from_resonance(resonance), self.sr), self.k_on), f.get("mode", "lp"))
        amp_env = self.patch["voice"]["amp_env"]
        amp = envs[amp_env] if amp_env in envs else self.probes[amp_env]
        gain = sc.pan_mid_gain(float(self.patch["voice"].get("pan", 0.0))) * 10.0 ** (float(self.patch["master"].get("level", 0.0)) / 20.0)
        return (x * self._amp_ramp(amp) * gain).reshape(-1)[: self.n_frames]
