"""Measure the sung-lead phrase kit (lane SNG, 2026-12-15): python3 measure.py ENTH [sections]

Sections (default all): levels closure hand pickup held fade pitch. Every number is a measurement of an `enth render`
(48 kHz, 32-bit float); nothing here is a listening judgement. numpy and scipy; about 4 minutes.

The voice and the breath are told apart by twin renders: the noise paths (vocal breath and consonant, glottis
breath) are linear, so a render with every noise amount at 0 is the voice alone and the difference is the noise
(effects removed for these). Formants are read by LPC from the tract alone (glottis silent, the vocal filter's breath
at 100 %, a noise-driven all-pole cascade).
"""
import copy, json, os, subprocess, sys, tempfile, warnings
from concurrent.futures import ThreadPoolExecutor
import numpy as np
from scipy.io import wavfile
from scipy.signal import butter, sosfiltfilt, hilbert, lfilter

warnings.simplefilter("ignore")
HERE = os.path.dirname(os.path.abspath(__file__))
SR = 48000
TMP = tempfile.mkdtemp(prefix="sng-measure-")
VARIANTS = ("before", "closure", "pickup", "fade", "vibrato", "formants", "after")
T_OFF1, T_ON2 = 1.50, 1.56
F_C4, F_G4 = 261.626, 391.995
ENTH = None
_count = iter(range(1 << 30))


def load(path):
    with open(path) as f:
        return json.load(f)


def patch(name, kind="dry"):
    return load(os.path.join(HERE, "patches", kind, f"{name}.patch.json"))


def render(p, perf):
    i = next(_count)
    pp, pf, wav = (os.path.join(TMP, f"{i}.{e}") for e in ("patch.json", "perf.json", "wav"))
    with open(pp, "w") as f:
        json.dump(p, f)
    with open(pf, "w") as f:
        json.dump(perf, f)
    r = subprocess.run([ENTH, "render", pp, "--perf", pf, "--out", wav], capture_output=True, text=True)
    if r.returncode != 0:
        raise SystemExit(f"enth render: {r.stdout}{r.stderr}")
    x = wavfile.read(wav)[1].astype(np.float64)
    for q in (pp, pf, wav):
        os.remove(q)
    return x, json.loads(r.stdout)


def mono(x):
    return x.mean(axis=1) if x.ndim == 2 else x


def db(v):
    return 20 * np.log10(np.maximum(v, 1e-12))


def seg(x, t0, t1):
    return x[int(t0 * SR):int(t1 * SR)]


def lufs(x):
    """BS.1770-4 integrated loudness (48 kHz K-weighting, 400 ms blocks, both gates)."""
    b1, a1 = [1.53512485958697, -2.69169618940638, 1.19839281085285], [1.0, -1.69065929318241, 0.73248077421585]
    b2, a2 = [1.0, -2.0, 1.0], [1.0, -1.99004745483398, 0.99007225036621]
    y = lfilter(b2, a2, lfilter(b1, a1, x if x.ndim == 2 else x[:, None], axis=0), axis=0)
    blk, hop = int(0.4 * SR), int(0.1 * SR)
    z = np.array([np.mean(y[i:i + blk] ** 2, axis=0).sum() for i in range(0, len(y) - blk + 1, hop)])
    l = -0.691 + 10 * np.log10(np.maximum(z, 1e-20))
    rel = -0.691 + 10 * np.log10(z[l > -70].mean()) - 10
    return -0.691 + 10 * np.log10(z[(l > -70) & (l > rel)].mean())


def frames(m, win, hop):
    w, h = int(win * SR), int(hop * SR)
    n = 1 + (len(m) - w) // h
    idx = np.arange(w)[None, :] + h * np.arange(n)[:, None]
    return (np.arange(n) * h + w / 2) / SR, m[idx]


def env_db(x, win, hop):
    t, F = frames(mono(x), win, hop)
    return t, db(np.sqrt(np.mean(F ** 2, axis=1)))


def yin(x, fmin=70, fmax=1100, frame=1536, hop=240, thr=0.15):
    """YIN f0 per frame (Hz, nan where unvoiced): (t, f0)."""
    m = mono(x)
    tmin, tmax = int(SR / fmax), int(SR / fmin)
    ts, out = [], []
    for i in range(0, len(m) - frame - tmax, hop):
        w = m[i:i + frame + tmax]
        x0 = w[:frame]
        e0 = np.sum(x0 ** 2)
        cs = np.concatenate([[0], np.cumsum(w ** 2)])
        N = 1 << int(np.ceil(np.log2(len(w) + frame)))
        r = np.fft.irfft(np.fft.rfft(w, N) * np.conj(np.fft.rfft(x0, N)), N)[:tmax + 1]
        d = e0 + cs[frame:frame + tmax + 1] - cs[:tmax + 1] - 2 * r
        d[0] = 0
        c = np.ones_like(d)
        c[1:] = d[1:] * np.arange(1, tmax + 1) / np.maximum(np.cumsum(d[1:]), 1e-20)
        ts.append((i + frame / 2) / SR)
        cand = np.nonzero(c[tmin:] < thr)[0]
        if len(cand) == 0 or e0 < 1e-9:
            out.append(np.nan)
            continue
        t = cand[0] + tmin
        while t + 1 <= tmax and c[t + 1] < c[t]:
            t += 1
        if 1 <= t < tmax:
            den = c[t - 1] - 2 * c[t] + c[t + 1]
            t = t + (0.5 * (c[t - 1] - c[t + 1]) / den if den else 0)
        out.append(SR / t)
    return np.array(ts), np.array(out)


def cents_track(x, f_ref, step=0.005):
    t, f = yin(x)
    c = 1200 * np.log2(f / f_ref)
    ok = np.isfinite(c)
    tu = np.arange(t[ok][0], t[-1], step)
    return tu, np.interp(tu, t[ok], c[ok])


def harmonics(x, f0_of_t, win=0.04, hop=0.01, n=2):
    t, F = frames(mono(x), win, hop)
    S = np.abs(np.fft.rfft(F * np.hanning(F.shape[1]), 1 << 15, axis=1))
    f = np.fft.rfftfreq(1 << 15, 1 / SR)
    H = np.full((len(t), n), np.nan)
    for i, ti in enumerate(t):
        f0 = f0_of_t(ti)
        for k in range(1, n + 1):
            sel = (f > k * f0 * 0.94) & (f < k * f0 * 1.06)
            H[i, k - 1] = db(S[i, sel].max())
    return t, H


def centroid(x, win=0.04, hop=0.01):
    t, F = frames(mono(x), win, hop)
    S = np.abs(np.fft.rfft(F * np.hanning(F.shape[1]), axis=1)) ** 2
    f = np.fft.rfftfreq(F.shape[1], 1 / SR)
    k = (f >= 50) & (f <= 12000)
    return t, (S[:, k] * f[k]).sum(1) / np.maximum(S[:, k].sum(1), 1e-30)


def mod_bands(v, hop, bands=((0.1, 1.0), (1.0, 3.0), (3.0, 8.0))):
    """RMS of a trajectory (less its straight line) in each modulation band, in the trajectory's units."""
    v = np.asarray(v, float)
    tt = np.arange(len(v))
    r = v - np.polyval(np.polyfit(tt, v, 1), tt)
    W = np.hanning(len(r))
    S = np.abs(np.fft.rfft(r * W)) ** 2 / np.sum(W ** 2) * 2 / len(r)
    f = np.fft.rfftfreq(len(r), hop)
    return [float(np.sqrt(S[(f >= lo) & (f < hi)].sum())) for lo, hi in bands]


def lpc_formants(s, order=16, decim=4):
    from scipy.signal import decimate
    from scipy.linalg import solve_toeplitz
    y = decimate(s, decim, ftype="fir") * 1.0
    y = y * np.hamming(len(y))
    r = np.correlate(y, y, "full")[len(y) - 1:len(y) + order]
    a = solve_toeplitz(r[:order], -r[1:order + 1])
    z = np.roots(np.concatenate([[1], a]))
    z = z[np.imag(z) > 0]
    fs = SR / decim
    f, bw = np.angle(z) * fs / (2 * np.pi), -np.log(np.abs(z)) * fs / np.pi
    return np.sort(f[(f > 90) & (f < 5000) & (bw < 700)])


def no_fx(p):
    p = copy.deepcopy(p)
    p["fx"] = []
    return p


def voice_only(p):
    p = no_fx(p)
    p["routes"] = [r for r in p["routes"] if r["dst"] not in ("vocal1.breath", "vocal1.consonant", "glottis1.breath")]
    p["generators"][0]["params"]["breath"] = 0
    p["voice_fx"][0]["params"].update(breath=0, consonant=0)
    return p


def tract_only(p):
    p = no_fx(p)
    p["routes"] = [r for r in p["routes"] if r["dst"] not in ("glottis1.level", "vocal1.breath", "vocal1.consonant")]
    p["generators"][0]["params"].update(level=0, breath=0)
    p["voice_fx"][0]["params"].update(breath=100, consonant=0)
    return p


def split(p, perf, win=0.01, hop=0.0025):
    """Voice and noise level curves (dB) of a render: (tv, Lv, Ln)."""
    xd, _ = render(no_fx(p), perf)
    xv, _ = render(voice_only(p), perf)
    tv, Lv = env_db(xv, win, hop)
    _, Ln = env_db(xd - xv, win, hop)
    return tv, Lv, Ln


def first(t, cond, default=np.nan):
    return t[np.argmax(cond)] if cond.any() else default


def ramp(control, pts):
    out = [{"control": control, "time_s": pts[0][0], "value": pts[0][1]}]
    return out + [{"control": control, "time_s": t, "value": v, "ramp": True} for t, v in pts[1:]]


def pmap(fn, items, workers=4):
    with ThreadPoolExecutor(workers) as ex:
        return list(ex.map(fn, items))


# ---------------------------------------------------------------------------------------------------------------
def levels():
    phrase = load(os.path.join(HERE, "phrase.perf.json"))
    print("\n### Levels and fundamentals (phrase.perf.json)\n")
    print("| Variant | Dry stem LUFS | Dry peak dBFS | Full lead LUFS | f0 median, C4 | f0 median, G4 |")
    print("| --- | --- | --- | --- | --- | --- |")

    def one(n):
        x, info = render(patch(n), phrase)
        xf, _ = render(patch(n, "full"), phrase)
        t, f = yin(no_fx_render(n, phrase))
        c1 = 1200 * np.log2(f[(t > 0.8) & (t < 1.35)] / F_C4)
        c2 = 1200 * np.log2(f[(t > 2.0) & (t < 5.6)] / F_G4)
        return (f"| `{n}` | {lufs(x):.2f} | {info['peak_dbfs']:.1f} | {lufs(xf):.2f} | {np.nanmedian(c1):+.1f} ct "
                f"| {np.nanmedian(c2):+.1f} ct |")
    for row in pmap(one, VARIANTS):
        print(row)


def no_fx_render(n, perf):
    return render(no_fx(patch(n)), perf)[0]


def closure():
    phrase = load(os.path.join(HERE, "phrase.perf.json"))
    print("\n### The closure in the phrase (a gesture between two notes: the Closure macro and a 60 ms gap)\n")
    print("dB against the first vowel's voice (1.0-1.35 s); times from the second note-on (1.56 s).\n")
    print("| Variant | Voice at 1.50 s | Voice off (< -30 dB) | Breath peak | Breath in the gap (1.52-1.56 s) "
          "| Voice back within 6 dB | F1 / F2 at 1.42, 1.50, 1.75 s |")
    print("| --- | --- | --- | --- | --- | --- | --- |")

    def one(n):
        p = patch(n)
        tv, Lv, Ln = split(p, phrase)
        ref = np.median(Lv[(tv > 1.0) & (tv < 1.35)])
        ref2 = np.median(Lv[(tv > 2.0) & (tv < 2.2)])
        at = lambda t, L: L[np.argmin(abs(tv - t))] - ref
        off = (tv > 1.3) & (tv < 2.0) & (Lv < ref - 30)
        off_ms = off.sum() * 2.5
        k = (tv > 1.40) & (tv < 1.80)
        pk = np.argmax(Ln[k])
        gap = np.median(Ln[(tv > 1.52) & (tv < 1.56)]) - ref
        back = first(tv[tv > T_ON2], Lv[tv > T_ON2] > ref2 - 6) - T_ON2
        xp, _ = render(tract_only(p), phrase)
        fm = []
        for t in (1.42, 1.50, 1.75):
            f = lpc_formants(mono(seg(xp, t - 0.0125, t + 0.0125)), order=12)
            fm.append(f"{f[0]:.0f} / {f[1]:.0f}")
        return (f"| `{n}` | {at(1.50, Lv):.1f} dB | {off_ms:.0f} ms | {Ln[k][pk] - ref:.1f} dB at "
                f"{(tv[k][pk] - T_ON2) * 1000:+.0f} ms | {gap:.1f} dB | {back * 1000:.0f} ms | {', '.join(fm)} Hz |")
    for row in pmap(one, VARIANTS):
        print(row)


def hand():
    print("\n### The Closure macro alone in a legato line (the hand's timing)\n")
    print("C4 [a] slurred into G4 [u]; Closure 0 to 1 in 20 ms at 1.44 s, held 50 ms, back to 0 over the opening time; "
          "dB against the vowel's voice; times from the start of the opening.\n")
    print("| Variant | Opening | Voice closed | Breath closed | Voice -20 dB | Voice -6 dB | Breath above the voice |")
    print("| --- | --- | --- | --- | --- | --- | --- |")
    jobs = [(n, t) for n in ("closure", "after") for t in (0.03, 0.09, 0.2)]

    def one(job):
        n, t_open = job
        t0, t1 = 1.44, 1.46
        t2, t3 = t1 + 0.05, t1 + 0.05 + t_open
        perf = {"schema": "enth.perf/1", "dur_s": 2.6, "seed": 15,
                "notes": [{"note": "C4", "vel": 96, "on_s": 0.30, "off_s": t2 + 0.01},
                          {"note": "G4", "vel": 100, "on_s": t2, "off_s": 2.5}],
                "controls": sorted(ramp("macro1", [(0.0, 0.85), (t0, 0.85), (t3, 0.12)])
                                   + ramp("macro5", [(0.0, 0.0), (t0, 0.0), (t1, 1.0), (t2, 1.0), (t3, 0.0)])
                                   + ramp("macro3", [(0.0, 0.45)]) + ramp("macro4", [(0.0, 0.5)]),
                                   key=lambda c: c["time_s"])}
        tv, Lv, Ln = split(patch(n), perf)
        ref = np.median(Lv[(tv > 1.0) & (tv < 1.35)])
        ref2 = np.median(Lv[(tv > 2.1) & (tv < 2.3)])
        kc = (tv > t1) & (tv < t2)
        k = tv > t2
        r20 = first(tv[k], Lv[k] > ref2 - 20) - t2
        r6 = first(tv[k], Lv[k] > ref2 - 6) - t2
        ko = (tv > t2) & (tv < t3 + 0.1)
        return (f"| `{n}` | {t_open * 1000:.0f} ms | {np.median(Lv[kc]) - ref:.1f} dB | {np.median(Ln[kc]) - ref:.1f} dB "
                f"| {r20 * 1000:.0f} ms | {r6 * 1000:.0f} ms | {np.sum(Ln[ko] > Lv[ko]) * 2.5:.0f} ms |")
    for row in pmap(one, jobs):
        print(row)


def pickup():
    print("\n### The pickup's lead (one C4 at 0.2 s)\n")
    print("Times from the note-on; the breath's peak before the voicing, against the held voice.\n")
    print("| Variant | Breath | Velocity | Voice -20 dB | Voice -6 dB | Breath before the voice |")
    print("| --- | --- | --- | --- | --- | --- |")
    jobs = [("before", 0.2, 100)] + [("after", b, v) for b in (0.0, 0.2, 1.0) for v in (40, 100, 127)]

    def one(job):
        n, br, vel = job
        perf = {"schema": "enth.perf/1", "dur_s": 1.2, "seed": 15,
                "notes": [{"note": "C4", "vel": vel, "on_s": 0.2, "off_s": 1.1}],
                "controls": [{"control": "macro2", "time_s": 0.0, "value": br}]}
        tv, Lv, Ln = split(patch(n), perf)
        ref = np.median(Lv[(tv > 0.7) & (tv < 0.9)])
        k = tv > 0.19
        t20 = first(tv[k], Lv[k] > ref - 20) - 0.2
        t6 = first(tv[k], Lv[k] > ref - 6) - 0.2
        kn = (tv > 0.21) & (tv < 0.2 + t20)
        nb = f"{np.max(Ln[kn]) - ref:.1f} dB" if kn.sum() > 2 else "none"
        return f"| `{n}` | {br} | {vel} | {t20 * 1000:.0f} ms | {t6 * 1000:.0f} ms | {nb} |"
    for row in pmap(one, jobs):
        print(row)


def held():
    print("\n### A held G4 (8 s, saved macros; Vibrato 0.5 for the vibrato columns)\n")
    print("Modulation: RMS of each trajectory, less its straight line, over 1.5-7.5 s in three bands (0.1-1 / 1-3 / "
          "3-8 Hz); level in dB (40 ms frames), H1-H2 in dB, centroid in semitones. Vibrato: half peak-to-peak "
          "(the 3.5-8 Hz band of the pitch track, its Hilbert envelope), cents.\n")
    print("| Variant | f0 median | Level | H1-H2 | Centroid | Vibrato 0.1-0.3 / 0.3-0.6 / 0.6-1.0 / 1.0-1.5 / 2.5-7.5 s "
          "| Per-second extent sd / rate sd | Wheel at full, Vibrato 0: 0.1-0.3 s |")
    print("| --- | --- | --- | --- | --- | --- | --- | --- |")

    def note(p, ctr):
        perf = {"schema": "enth.perf/1", "dur_s": 8.0, "seed": 15,
                "notes": [{"note": "G4", "vel": 100, "on_s": 0.0, "off_s": 7.8}],
                "controls": [{"control": k, "time_s": 0, "value": v} for k, v in ctr.items()]}
        return render(no_fx(p), perf)[0]

    def vib(x):
        tu, cu = cents_track(x, F_G4)
        b = sosfiltfilt(butter(2, [3.5, 8.0], btype="band", fs=200, output="sos"), cu)
        a = hilbert(b)
        rate = np.gradient(np.unwrap(np.angle(a)), tu) / (2 * np.pi)
        return tu, np.abs(a), rate

    def one(n):
        p = patch(n)
        x = note(p, {})
        tu, cu = cents_track(x, F_G4)
        f0i = lambda t: F_G4 * 2 ** (np.interp(t, tu, cu) / 1200)
        xs = seg(x, 0, 7.8)
        cols = []
        for t, v in (env_db(xs, 0.04, 0.01), (lambda th, H: (th, H[:, 0] - H[:, 1]))(*harmonics(xs, f0i)),
                     (lambda tc, C: (tc, 12 * np.log2(C)))(*centroid(xs))):
            k = (t > 1.5) & (t < 7.5)
            cols.append(" / ".join(f"{b:.2f}" for b in mod_bands(v[k], 0.01)))
        tv, ev, rate = vib(note(p, {"macro4": 0.5}))
        ext = [ev[(tv > a) & (tv < b)].mean() for a, b in ((0.1, 0.3), (0.3, 0.6), (0.6, 1.0), (1.0, 1.5), (2.5, 7.5))]
        secs = [(a, a + 1) for a in np.arange(2.5, 7.5, 1.0)]
        es = [ev[(tv > a) & (tv < b)].mean() for a, b in secs]
        rs = [np.median(rate[(tv > a) & (tv < b)]) for a, b in secs]
        tw, ew, _ = vib(note(p, {"macro4": 0.0, "modwheel": 1.0}))
        k = (tu > 1.5) & (tu < 7.5)
        return (f"| `{n}` | {np.median(cu[k]):+.1f} ct | {cols[0]} | {cols[1]} | {cols[2]} | "
                f"{' / '.join(f'{e:.1f}' for e in ext)} | {np.std(es):.1f} ct / {np.std(rs):.2f} Hz | "
                f"{ew[(tw > 0.1) & (tw < 0.3)].mean():.1f} |")
    for row in pmap(one, VARIANTS):
        print(row)


def fade():
    phrase = load(os.path.join(HERE, "phrase.perf.json"))
    print("\n### The softening and the end of the long note (phrase.perf.json)\n")
    print("Effort 0.45 to 0.05 and Breath 0.2 to 0.45 over 3.6-6.0 s, note-off at 6.0 s. The level's straight-line "
          "slope over 3.6-5.95 s (40 ms frames) and its RMS distance from that line; after the note-off, the time "
          "the voice and the breath each take to fall 30 dB.\n")
    print("| Variant | Slope | Off the line | Voice -30 dB | Breath -30 dB |")
    print("| --- | --- | --- | --- | --- |")

    def one(n):
        p = patch(n)
        xd, _ = render(no_fx(p), phrase)
        te, L = env_db(xd, 0.04, 0.01)
        k = (te > 3.6) & (te < 5.95)
        c = np.polyfit(te[k], L[k], 1)
        dev = np.sqrt(np.mean((L[k] - np.polyval(c, te[k])) ** 2))
        tv, Lv, Ln = split(p, phrase, 0.01, 0.005)
        r = (tv > 6.0) & (tv < 6.9)
        i = np.argmin(abs(tv - 5.95))
        vr = first(tv[r], Lv[r] < Lv[i] - 30) - 6.0
        nr = first(tv[r], Ln[r] < Ln[i] - 30) - 6.0
        return f"| `{n}` | {c[0]:+.2f} dB/s | {dev:.2f} dB | {vr * 1000:.0f} ms | {nr * 1000:.0f} ms |"
    for row in pmap(one, VARIANTS):
        print(row)


def pitch():
    print("\n### Formants and loudness against pitch\n")
    print("Each note held 2 s at velocity 100, the Vowel macro at 0 ([u]), 0.5 and 1 ([a]); F1 / F2 / F3 by LPC of "
          "the tract alone (3 s); LUFS of the note with its effects; the swing is the loudest vowel less the "
          "quietest at that note.\n")
    print("| Variant | Note (f0) | [u] F1 / F2 / F3, LUFS | 0.5: F1 / F2 / F3, LUFS | [a] F1 / F2 / F3, LUFS | Swing |")
    print("| --- | --- | --- | --- | --- | --- |")
    keys = (("C3", 130.8), ("G3", 196.0), ("C4", 261.6), ("G4", 392.0), ("C5", 523.3))
    jobs = [(n, k) for n in ("before", "formants", "after") for k in keys]

    def one(job):
        n, (kn, f0) = job
        p = patch(n, "full")
        cells, lv = [], []
        for m1 in (0.0, 0.5, 1.0):
            ctr = [{"control": "macro1", "time_s": 0, "value": m1}]
            xp, _ = render(tract_only(p), {"schema": "enth.perf/1", "dur_s": 3.0, "controls": ctr,
                                           "notes": [{"note": kn, "vel": 100, "on_s": 0, "off_s": 3.0}]})
            f = lpc_formants(mono(seg(xp, 0.4, 2.9)))
            x, _ = render(p, {"schema": "enth.perf/1", "dur_s": 2.2, "controls": ctr,
                              "notes": [{"note": kn, "vel": 100, "on_s": 0, "off_s": 2.0}]})
            lv.append(lufs(seg(x, 0, 2.0)))
            cells.append(f"{f[0]:.0f} / {f[1]:.0f} / {f[2]:.0f}, {lv[-1]:.1f}")
        return f"| `{n}` | {kn} ({f0:.0f} Hz) | {' | '.join(cells)} | {max(lv) - min(lv):.1f} LU |"
    for row in pmap(one, jobs):
        print(row)


SECTIONS = {"levels": levels, "closure": closure, "hand": hand, "pickup": pickup, "held": held, "fade": fade,
            "pitch": pitch}

if __name__ == "__main__":
    if len(sys.argv) < 2:
        raise SystemExit(__doc__)
    ENTH = sys.argv[1]
    for s in sys.argv[2:] or SECTIONS:
        SECTIONS[s]()
