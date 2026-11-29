"""A differentiable copy of metric v1 (``logmel-l1/1``, ``enth-analysis``' ``features`` and ``distance``).

Written from docs/dsp/analysis.md, "Features and metric v1": a clip is scaled to -23 LUFS (BS.1770 integrated
loudness, EBU R 128 gating), then natural-log mel magnitudes are taken at FFT 2048, 1024 and 512 (hop n/2, periodic
Hann, magnitudes divided by the window's sum, 64 unnormalised triangular bands from 30 Hz to 16 kHz on the
``2595 log10(1 + f / 700)`` scale, ``ln(m + 1e-5)``), and the distance is the mean absolute difference over the
frames both clips have, averaged over the three resolutions.

This copy exists so that the twin has something to differentiate. **It never decides anything**: every candidate
is rendered by the engine and judged by ``enth compare`` (docs/phase-s2b.md, rule 16). ``fidelity`` reports how far
this copy is from ``enth compare`` on engine renders.

Loudness: the K-weighting is applied as a magnitude response in the frequency domain over the whole clip (the two
BS.1770 biquads at 48 kHz, evaluated at each bin's frequency), which differs from the time-domain filters only at
the clip's edges; the gating blocks (400 ms, 100 ms apart, the -70 LUFS and -10 LU gates) are chosen on detached
values and the gated mean stays differentiable.
"""

from __future__ import annotations

import math

import torch

BANDS = 64
FFT_SIZES = (2048, 1024, 512)
MEL_RANGE_HZ = (30.0, 16_000.0)
TARGET_LUFS = -23.0
LOG_FLOOR = 1e-5
SILENCE_LUFS = -70.0

# ITU-R BS.1770-4, the two K-weighting biquads for 48 kHz (b0, b1, b2, a1, a2).
_K_SHELF = (1.53512485958697, -2.69169618940638, 1.19839281085285, -1.69065929318241, 0.73248077421585)
_K_HIGHPASS = (1.0, -2.0, 1.0, -1.99004745483398, 0.99007225036621)


def _hz_to_mel(f: float) -> float:
    return 2595.0 * math.log10(1.0 + f / 700.0)


def _mel_to_hz(m: float) -> float:
    return 700.0 * (10.0 ** (m / 2595.0) - 1.0)


def mel_bank(sample_rate: float, n_fft: int, dtype: torch.dtype = torch.float64) -> torch.Tensor:
    """``[n_fft / 2 + 1, 64]`` triangular weights, unnormalised, as ``features.rs`` builds them."""
    lo, hi = _hz_to_mel(MEL_RANGE_HZ[0]), _hz_to_mel(MEL_RANGE_HZ[1])
    pts = [_mel_to_hz(lo + (hi - lo) * i / (BANDS + 1)) for i in range(BANDS + 2)]
    bin_hz = sample_rate / n_fft
    nb = n_fft // 2 + 1
    f = torch.arange(nb, dtype=torch.float64) * bin_hz
    bank = torch.zeros(nb, BANDS, dtype=torch.float64)
    for b in range(BANDS):
        left, centre, right = pts[b], pts[b + 1], pts[b + 2]
        rise = torch.where((f > left) & (f < centre), (f - left) / (centre - left), torch.zeros_like(f))
        fall = torch.where((f >= centre) & (f < right), (right - f) / (right - centre), torch.zeros_like(f))
        column = rise + fall
        if not bool((column > 0.0).any()):
            # A band narrower than one bin takes the nearest bin.
            column[min(int(round(centre / bin_hz)), nb - 1)] = 1.0
        bank[:, b] = column
    bank = bank.to(dtype)
    return bank


def _biquad_power(coeffs: tuple[float, ...], w: torch.Tensor) -> torch.Tensor:
    b0, b1, b2, a1, a2 = coeffs
    z1 = torch.polar(torch.ones_like(w), -w)
    z2 = torch.polar(torch.ones_like(w), -2.0 * w)
    num = b0 + b1 * z1 + b2 * z2
    den = 1.0 + a1 * z1 + a2 * z2
    return (num.abs() / den.abs()) ** 2


class MetricV1:
    """Metric v1 for one sample rate; ``target`` clips are prepared once."""

    def __init__(self, sample_rate: float, dtype: torch.dtype = torch.float64) -> None:
        self.sample_rate = float(sample_rate)
        self.dtype = dtype
        self.windows = {}
        self.banks = {}
        self._k: dict[int, torch.Tensor] = {}
        for n in FFT_SIZES:
            i = torch.arange(n, dtype=dtype)
            self.windows[n] = 0.5 - 0.5 * torch.cos(2.0 * math.pi * i / n)
            self.banks[n] = mel_bank(self.sample_rate, n, dtype)

    def _k_gain(self, size: int) -> torch.Tensor:
        """The K-weighting's magnitude at each bin of a ``size``-point FFT (cached)."""
        if size not in self._k:
            # The biquads are defined at 48 kHz; at another rate the same response is read at each bin's Hz.
            w = 2.0 * math.pi * torch.arange(size // 2 + 1, dtype=self.dtype) * (self.sample_rate / size) / 48_000.0
            self._k[size] = torch.sqrt(_biquad_power(_K_SHELF, w) * _biquad_power(_K_HIGHPASS, w))
        return self._k[size]

    def lufs(self, x: torch.Tensor) -> torch.Tensor:
        """Integrated loudness of a mono clip, differentiable; ``-inf``-like values mean silence."""
        n = x.shape[-1]
        # Zero-padded to a power of two: a clip length with a large prime factor makes the FFT many times slower.
        size = 1 << (2 * n - 1).bit_length()
        spec = torch.fft.rfft(x, n=size)
        y = torch.fft.irfft(spec * self._k_gain(size), n=size)[..., :n]
        block = int(round(0.4 * self.sample_rate))
        hop = int(round(0.1 * self.sample_rate))
        if n < block:
            z = (y * y).mean().unsqueeze(0)
        else:
            z = (y * y).unfold(-1, block, hop).mean(-1)
        with torch.no_grad():
            loud = -0.691 + 10.0 * torch.log10(z.clamp(min=1e-30))
            keep = loud > SILENCE_LUFS
            if keep.any():
                rel = -0.691 + 10.0 * torch.log10(z[keep].mean()) - 10.0
                keep = keep & (loud > rel)
            if not keep.any():
                keep = torch.ones_like(keep)
        return -0.691 + 10.0 * torch.log10(z[keep].mean().clamp(min=1e-30))

    def logmel(self, x: torch.Tensor) -> list[torch.Tensor]:
        """The three log-mel maps (``[frames, 64]`` each) of a clip scaled to -23 LUFS."""
        gain = 10.0 ** ((TARGET_LUFS - self.lufs(x)) / 20.0)
        x = x * gain
        out = []
        for n in FFT_SIZES:
            if x.shape[-1] < n:
                out.append(torch.zeros(0, BANDS, dtype=self.dtype))
                continue
            frames = x.unfold(-1, n, n // 2) * self.windows[n]
            mag = torch.fft.rfft(frames).abs() / self.windows[n].sum()
            out.append(torch.log(mag @ self.banks[n] + LOG_FLOOR))
        return out

    def distance(self, a: list[torch.Tensor], b: list[torch.Tensor]) -> torch.Tensor:
        """``logmel_l1``: per resolution the summed absolute difference over ``min(len)`` frames, then the mean."""
        total = torch.zeros((), dtype=self.dtype)
        for p, q in zip(a, b):
            frames = min(p.shape[0], q.shape[0])
            if frames == 0:
                continue
            total = total + (p[:frames] - q[:frames]).abs().sum() / (frames * BANDS)
        return total / len(FFT_SIZES)

    def __call__(self, x: torch.Tensor, target: list[torch.Tensor]) -> torch.Tensor:
        return self.distance(self.logmel(x), target)


POOL_FRAMES = (4, 8, 16)
SILENCE_NEPERS = 60.0 * math.log(10.0) / 20.0
LOG_FLOOR_LN = math.log(LOG_FLOOR)
ROBUST_TAIL_S = 0.5


class CreateObjective:
    """A copy of create's objective ``logmel-pool85-robust/1`` for an upload **with no damage found**.

    Written from ``enth-analysis``' ``pooled`` and ``robust`` module docs: metric v1.1 pools the mel magnitudes over
    blocks of 4, 8 and 16 frames (85 ms) before the log, and the robust distance on a clean upload adds one rule, the
    silence after the sound: when the clip ends because the sound fell into the floor, the candidate is rendered up
    to 0.5 s longer (inside the scored window), scaled by the loudness of its first ``clip`` samples, and its extra
    blocks are compared with silence (60 dB under the clip's loudest cell, or a band's quietest block when that is
    lower), a quieter candidate costing nothing there.

    The band mask, the noise floor and the attack lead (a detected bandwidth or a confirmed floor) are **not**
    copied: ``supported`` is false for such an upload and the measurement skips it. ``measure_create`` checks this
    copy against the exact distances ``enth create`` recorded for its own candidates before using it.
    """

    def __init__(self, metric: MetricV1, clip: torch.Tensor, record: dict) -> None:
        self.metric = metric
        self.clip_len = int(clip.shape[-1])
        intake = record["intake"]
        damage, span = intake["degradation"], intake["span"]
        self.supported = (
            damage.get("bandwidth_hz") is None
            and not (damage.get("floor_confirmed") and damage.get("noise_floor_dbfs") is not None)
            and not damage.get("clipping")
        )
        sr = metric.sample_rate
        with torch.no_grad():
            self.target = self.pool(metric.logmel(clip))
        self.after = []
        for t in self.target:
            if t.shape[0] == 0:
                self.after.append(torch.full((BANDS,), LOG_FLOOR_LN, dtype=metric.dtype))
                continue
            top = float(t.max().clamp(min=LOG_FLOOR_LN)) - SILENCE_NEPERS
            self.after.append(t.min(dim=0).values.clamp(max=top).clamp(min=LOG_FLOOR_LN))
        tail_kept = span["end_s"] - span["signal_end_s"] >= 0.5 * intake["cfg"]["tail_ms"] / 1000.0
        ends_in_floor = (not span.get("capped", False)) and (tail_kept or span.get("tail_pad_s", 0.0) > 0.0)
        window = float(record.get("score_s", 3.0))
        if window + 0.5e-3 < float(intake["perf"]["duration_s"]):
            ends_in_floor = False
        self.extra_blocks = [0, 0, 0]
        self.extra_samples = 0
        if ends_in_floor:
            room = max(window * sr - self.clip_len, 0.0)
            want = max(int(round(min(ROBUST_TAIL_S, room / sr) * sr)), 0)
            for r, n in enumerate(FFT_SIZES):
                length = self.clip_len + want
                frames = (length - n) // (n // 2) + 1 if length >= n else 0
                self.extra_blocks[r] = max(frames // POOL_FRAMES[r] - self.target[r].shape[0], 0)
            if any(self.extra_blocks):
                self.extra_samples = want
            else:
                self.extra_blocks = [0, 0, 0]

    @property
    def frames(self) -> int:
        """How long a candidate must be rendered: the clip plus the silence that is compared after it."""
        return self.clip_len + self.extra_samples

    @staticmethod
    def pool(maps: list[torch.Tensor]) -> list[torch.Tensor]:
        """Metric v1.1's pooling: per block and band, the log of the mean of ``exp(logmel)``."""
        out = []
        for lm, w in zip(maps, POOL_FRAMES):
            frames = lm.shape[0]
            if frames == 0:
                out.append(lm)
                continue
            blocks = max(frames // w, 1)
            if frames < w:
                out.append(torch.log(torch.exp(lm).mean(dim=0, keepdim=True)))
            else:
                out.append(torch.log(torch.exp(lm[: blocks * w]).reshape(blocks, w, -1).mean(dim=1)))
        return out

    def candidate(self, x: torch.Tensor) -> list[torch.Tensor]:
        """A candidate's pooled maps; with a tail to compare, the gain is the first ``clip`` samples' loudness."""
        m = self.metric
        if self.extra_samples == 0 or x.shape[-1] <= self.clip_len:
            return self.pool(m.logmel(x[..., : self.clip_len] if self.extra_samples == 0 else x))
        gain = 10.0 ** ((TARGET_LUFS - m.lufs(x[..., : self.clip_len])) / 20.0)
        x = x * gain
        maps = []
        for n in FFT_SIZES:
            frames = x.unfold(-1, n, n // 2) * m.windows[n]
            mag = torch.fft.rfft(frames).abs() / m.windows[n].sum()
            maps.append(torch.log(mag @ m.banks[n] + LOG_FLOOR))
        return self.pool(maps)

    def __call__(self, x: torch.Tensor) -> torch.Tensor:
        total = torch.zeros((), dtype=self.metric.dtype)
        for r, (t, c) in enumerate(zip(self.target, self.candidate(x))):
            nt, nc = t.shape[0], c.shape[0]
            common = min(nt, nc)
            blocks = max(min(nc, nt + self.extra_blocks[r]), common) if self.extra_blocks[r] else common
            acc = (t[:common] - c[:common]).abs().sum()
            if blocks > nt:
                after = self.after[r]
                acc = acc + (torch.maximum(c[nt:blocks], after) - after).abs().sum()
            total = total + acc / max(blocks * BANDS, 1)
        return total / len(FFT_SIZES)
