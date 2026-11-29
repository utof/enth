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
    bank = torch.zeros(nb, BANDS, dtype=dtype)
    for b in range(BANDS):
        left, centre, right = pts[b], pts[b + 1], pts[b + 2]
        any_bin = False
        for k in range(nb):
            f = k * bin_hz
            if left < f < centre:
                v = (f - left) / (centre - left)
            elif centre <= f < right:
                v = (right - f) / (right - centre)
            else:
                v = 0.0
            if v > 0.0:
                bank[k, b] = v
                any_bin = True
        if not any_bin:
            # A band narrower than one bin takes the nearest bin.
            bank[min(int(round(centre / bin_hz)), nb - 1), b] = 1.0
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
