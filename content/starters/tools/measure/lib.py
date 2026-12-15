"""Shared helpers for the starters' measurements (renders through the `enth` CLI; numpy and scipy)."""
import json, os, subprocess, tempfile, warnings

import numpy as np
from scipy.io import wavfile
from scipy.signal import butter, sosfilt

warnings.simplefilter("ignore")
ENTH = os.environ.get("ENTH", "enth")
SR = 48000
TMP = tempfile.mkdtemp(prefix="pst-")
STARTERS = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def P(name):
    """The starter patch file `name` (content/starters/<name>.patch.json)."""
    return os.path.join(STARTERS, f"{name}.patch.json")


def run(*args):
    p = subprocess.run([ENTH, *args], capture_output=True, text=True)
    try:
        out = json.loads(p.stdout)
    except json.JSONDecodeError:
        raise RuntimeError(f"enth {' '.join(args)}: {p.stdout}\n{p.stderr}")
    if p.returncode not in (0, 1):
        raise RuntimeError(f"enth {' '.join(args)}: exit {p.returncode}: {p.stdout[:2000]}")
    return out


_n = [0]


def render(patch, perf, name=None, keep=None):
    """Render `patch` (a path) with `perf` (a dict) and return (stereo float array [n, 2], render JSON)."""
    _n[0] += 1
    name = name or f"r{_n[0]}"
    pf = os.path.join(TMP, f"{name}.perf.json")
    with open(pf, "w") as f:
        json.dump(perf, f)
    wav = keep or os.path.join(TMP, f"{name}.wav")
    info = run("render", patch, "--perf", pf, "--out", wav)
    if "error" in info:
        raise RuntimeError(json.dumps(info))
    sr, x = wavfile.read(wav)
    assert sr == SR
    if keep is None:
        os.remove(wav)
    return x.astype(np.float64), info


def describe(wav):
    return run("describe", wav)


def lufs(x):
    """BS.1770-4 integrated loudness of a stereo float array (gated), as `enth describe` computes it."""
    # K-weighting at 48 kHz (the standard's coefficients).
    b1, a1 = [1.53512485958697, -2.69169618940638, 1.19839281085285], [1.0, -1.69065929318241, 0.73248077421585]
    b2, a2 = [1.0, -2.0, 1.0], [1.0, -1.99004745483398, 0.99007225036621]
    from scipy.signal import lfilter
    y = lfilter(b2, a2, lfilter(b1, a1, x, axis=0), axis=0)
    blk, hop = int(0.4 * SR), int(0.1 * SR)
    if len(y) < blk:
        return -np.inf
    z = np.array([np.mean(y[i:i + blk] ** 2, axis=0).mean() for i in range(0, len(y) - blk + 1, hop)])
    l = -0.691 + 10 * np.log10(np.maximum(z, 1e-20))
    z1 = z[l > -70]
    if len(z1) == 0:
        return -np.inf
    rel = -0.691 + 10 * np.log10(z1.mean()) - 10
    z2 = z[(l > -70) & (l > rel)]
    return -0.691 + 10 * np.log10(z2.mean())


def db(x):
    return 20 * np.log10(np.maximum(x, 1e-12))


def rms_db(x):
    return db(np.sqrt(np.mean(np.square(x))))


def seg(x, t0, t1):
    return x[int(t0 * SR):int(t1 * SR)]


def mono(x):
    return x.mean(axis=1)


def centroid(x, lo=20, hi=20000):
    m = mono(x) if x.ndim == 2 else x
    w = np.hanning(len(m))
    s = np.abs(np.fft.rfft(m * w)) ** 2
    f = np.fft.rfftfreq(len(m), 1 / SR)
    k = (f >= lo) & (f <= hi)
    return float((f[k] * s[k]).sum() / max(s[k].sum(), 1e-30))


def band_db(x, lo, hi):
    """Power in a band (dB, re full scale RMS) of the mono signal."""
    m = mono(x) if x.ndim == 2 else x
    sos = butter(4, [max(lo, 1), min(hi, SR / 2 - 1)], btype="band", fs=SR, output="sos")
    return rms_db(sosfilt(sos, m))


def side_mid_db(x):
    m = (x[:, 0] + x[:, 1]) / 2
    s = (x[:, 0] - x[:, 1]) / 2
    return rms_db(s) - rms_db(m)


def correlation(x):
    l, r = x[:, 0], x[:, 1]
    return float((l * r).sum() / np.sqrt((l * l).sum() * (r * r).sum() + 1e-30))


def harmonics_db(x, f0, n=12):
    """Levels of harmonics 1..n of f0 (dB re the strongest) from a Blackman-Harris spectrum."""
    from scipy.signal.windows import blackmanharris
    m = mono(x) if x.ndim == 2 else x
    w = blackmanharris(len(m))
    N = 1 << int(np.ceil(np.log2(len(m) * 4)))
    s = np.abs(np.fft.rfft(m * w, N))
    f = np.fft.rfftfreq(N, 1 / SR)
    out = []
    for k in range(1, n + 1):
        sel = (f > k * f0 * 0.97) & (f < k * f0 * 1.03)
        out.append(s[sel].max() if sel.any() else 0)
    out = np.array(out)
    return db(out / out.max())


def envelope_db(x, hop=0.01):
    m = mono(x) if x.ndim == 2 else x
    h = int(hop * SR)
    n = len(m) // h
    return np.array([rms_db(m[i * h:(i + 1) * h]) for i in range(n)])


def t_to_fall(x, t_on, fall_db=30, hop=0.005):
    """Seconds from the envelope's peak (after t_on) until it has fallen `fall_db` below that peak."""
    e = envelope_db(seg(x, t_on, len(x) / SR), hop)
    p = int(np.argmax(e))
    below = np.nonzero(e[p:] < e[p] - fall_db)[0]
    return (below[0] if len(below) else len(e) - p) * hop


def yin_track(x, fmin=60, fmax=1200, frame=2048, hop=256):
    """A plain YIN pitch track (Hz per frame) of the mono signal."""
    m = mono(x) if x.ndim == 2 else x
    tau_min, tau_max = int(SR / fmax), int(SR / fmin)
    out = []
    for i in range(0, len(m) - frame - tau_max, hop):
        w = m[i:i + frame + tau_max]
        d = np.array([np.sum((w[:frame] - w[t:t + frame]) ** 2) for t in range(tau_max + 1)])
        cmnd = d.copy()
        cmnd[0] = 1
        cmnd[1:] = d[1:] * np.arange(1, tau_max + 1) / np.maximum(np.cumsum(d[1:]), 1e-20)
        cand = np.nonzero(cmnd[tau_min:] < 0.15)[0]
        if len(cand) == 0:
            out.append(np.nan)
            continue
        t = cand[0] + tau_min
        while t + 1 <= tau_max and cmnd[t + 1] < cmnd[t]:
            t += 1
        if 1 <= t < tau_max:
            a, b, c = cmnd[t - 1], cmnd[t], cmnd[t + 1]
            den = a - 2 * b + c
            t = t + (0.5 * (a - c) / den if den != 0 else 0)
        out.append(SR / t)
    return np.array(out)


def perf_note(note, on, off, vel=100, **kw):
    d = {"note": note, "on_s": on, "off_s": off, "vel": vel}
    d.update(kw)
    return d


def held(note, hold, dur, controls=(), vel=100, **kw):
    perf = {"schema": "enth.perf/1", "dur_s": dur, "notes": [perf_note(note, 0, hold, vel)]}
    if controls:
        perf["controls"] = [{"control": c, "time_s": 0, "value": v} for c, v in controls]
    perf.update(kw)
    return perf


def interharmonic_db(x, f0):
    """Energy between the harmonics against the energy on them (dB): a noise-to-harmonic ratio."""
    m = mono(x) if x.ndim == 2 else x
    w = np.hanning(len(m))
    s = np.abs(np.fft.rfft(m * w)) ** 2
    f = np.fft.rfftfreq(len(m), 1 / SR)
    k = f / f0
    frac = np.abs(k - np.round(k))
    sel = (f > f0 * 0.5) & (f < 12000)
    on = s[sel & (frac < 0.12)].sum()
    off = s[sel & (frac > 0.3)].sum()
    # the off-harmonic bins are 40 % of the band, the on-harmonic ones 24 %: compare densities
    return 10 * np.log10(max(off / 0.4, 1e-30) / max(on / 0.24, 1e-30))
