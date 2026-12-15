"""Measure lane WID's comparison kits (2026-12-14; lane FIX, 2026-12-15). Needs numpy and scipy.

Usage: python3 measure.py ENTH   (from anywhere; renders into a temporary folder)

Every patch is rendered with `enth render` on its performance (48 kHz, 32-bit float, stereo), and the README's
numbers are read from the renders (lane WID's analysis, the same as the engine tests `the_comparison_kit_numbers`
in `crates/enth-engine/tests/width.rs` and `send.rs`):

- width, 0.5-2.0 s: the mono fold-down's loss (the power of (L + R) against twice L's and R's, dB); the channels'
  correlation below 60 Hz and above 480 Hz (Linkwitz-Riley 4th-order splits); the side against the mid below 60 Hz;
- reverb: the wet path, the mid minus a render of the same saw with no effect, its RMS during the notes (0.1-0.95 s
  and 2.1-2.95 s) and in the gaps (1.1-2.0 s and 3.1-4.0 s), and the dry render's RMS during the notes;
- the loudness `enth audition` reports for the side view (its clips' `heard` LUFS, before any matching): the width
  pair's side, the width pair's side below 150 Hz, the reverb kit's side.
"""
import json, os, subprocess, sys, tempfile, warnings

import numpy as np
from scipy.io import wavfile
from scipy.signal import butter, sosfilt

warnings.simplefilter("ignore")  # scipy skips the `enth` chunk of a render with a warning
HERE = os.path.dirname(os.path.abspath(__file__))


def path(name):
    return os.path.join(HERE, name)


def render(enth, patch, perf, out):
    subprocess.run([enth, "render", patch, "--perf", perf, "--out", out], check=True, capture_output=True)
    sr, x = wavfile.read(out)
    return sr, x[:, 0].astype(np.float64), x[:, 1].astype(np.float64)


def lr4(x, sr, fc, kind):
    sos = butter(2, fc, btype=kind, fs=sr, output="sos")
    return sosfilt(sos, sosfilt(sos, x))


def rho(l, r):
    return float(np.sum(l * r) / np.sqrt(np.sum(l * l) * np.sum(r * r)))


def db(v):
    return 10 * np.log10(v)


def heard(enth, patches, perf, extra, out):
    """The `heard` loudness of each clip of one `enth audition` call."""
    res = subprocess.run([enth, "audition", *patches, "--perf", perf, "--out", out, *extra], check=True,
                         capture_output=True, text=True)
    return [c["heard"]["lufs"] for c in json.loads(res.stdout)["clips"]]


def main():
    enth = sys.argv[1]
    tmp = tempfile.mkdtemp(prefix="wid-kit-")
    pad, phrase = path("pad.perf.json"), path("phrase.perf.json")

    print("Width kit (pad.perf.json), 0.5-2.0 s:\n")
    print("| Patch | Fold-down loss | Correlation below 60 Hz | Correlation above 480 Hz | Side vs mid below 60 Hz |")
    print("| --- | --- | --- | --- | --- |")
    for n in ("width-before", "width-after"):
        sr, l, r = render(enth, path(n + ".patch.json"), pad, os.path.join(tmp, n + ".wav"))
        a, b = int(0.5 * sr), int(2.0 * sr)
        fold = db(np.sum((l + r)[a:b] ** 2) / (2 * np.sum(l[a:b] ** 2 + r[a:b] ** 2)))
        ll, rl = lr4(l, sr, 60, "low")[a:b], lr4(r, sr, 60, "low")[a:b]
        lh, rh = lr4(l, sr, 480, "high")[a:b], lr4(r, sr, 480, "high")[a:b]
        side_mid = db(np.sum((ll - rl) ** 2) / np.sum((ll + rl) ** 2))
        print(f"| `{n}` | {fold:+.2f} dB | {rho(ll, rl):.3f} | {rho(lh, rh):.3f} | {side_mid:+.1f} dB |")
    w = [path("width-before.patch.json"), path("width-after.patch.json")]
    side = heard(enth, w, pad, ["--labels", "before,after", "--side"], os.path.join(tmp, "width-side"))
    low = heard(enth, w, pad, ["--labels", "before,after", "--side", "--band", "0-150", "--no-match"],
                os.path.join(tmp, "width-side-low"))
    print(f"\n`enth audition --side` (heard, before matching): {side[0]:g} LUFS before, {side[1]:g} after; "
          f"below 150 Hz {low[0]:g} and {low[1]:g} LUFS")

    print("\nReverb kit (phrase.perf.json): the wet path (the mid minus the dry render), RMS:\n")
    with open(path("reverb-before.patch.json")) as f:
        dry = json.load(f)
    dry["fx"] = []
    dry_path = os.path.join(tmp, "reverb-dry.patch.json")
    with open(dry_path, "w") as f:
        json.dump(dry, f)
    sr, dl, dr = render(enth, dry_path, phrase, os.path.join(tmp, "reverb-dry.wav"))
    s = lambda t: int(t * sr)
    during = [(s(0.1), s(0.95)), (s(2.1), s(2.95))]
    gaps = [(s(1.1), s(2.0)), (s(3.1), s(4.0))]

    def rms(x, spans):
        return db(sum(np.sum(x[a:b] ** 2) for a, b in spans) / sum(b - a for a, b in spans))

    dry_mid = 0.5 * (dl + dr)
    print("| Patch | Wet during the notes | Wet in the gaps | Contrast |")
    print("| --- | --- | --- | --- |")
    names = ("reverb-before", "reverb-after", "reverb-after-bloom")
    for n in names:
        sr, l, r = render(enth, path(n + ".patch.json"), phrase, os.path.join(tmp, n + ".wav"))
        wet = 0.5 * (l + r) - dry_mid
        dn, gp = rms(wet, during), rms(wet, gaps)
        print(f"| `{n}` | {dn:.1f} dBFS | {gp:.1f} dBFS | {gp - dn:+.1f} dB |")
    print(f"\nThe dry saw during the notes: {rms(dry_mid, during):.1f} dBFS.")
    rv = heard(enth, [path(n + ".patch.json") for n in names], phrase,
               ["--labels", "before,after,after-bloom", "--side", "--no-match"], os.path.join(tmp, "reverb-side"))
    print(f"`enth audition --side --no-match` (heard): {rv[0]:g} LUFS before, {rv[1]:g} after, "
          f"{rv[2]:g} after-bloom")


if __name__ == "__main__":
    main()
