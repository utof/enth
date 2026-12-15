"""Measure lane SAF's comparison kit (2026-12-14; lane FIX, 2026-12-15): python3 measure.py ENTH (no dependencies).

Renders every patch with `enth render` (48 kHz, 32-bit float, stereo; hot and ring on `chord.perf.json`, warm on
`bass.perf.json`, init and quiet on the default note) into a temporary folder and prints the README's table:

- sample peak, true peak (`enth render`'s 4x reading) and the share of clipped samples, both channels, from
  `enth.render/1`;
- the integrated loudness (LUFS-I) of the WAV, from `enth describe`;
- for an AFTER, the stage's reading (`enth.render/1`'s `safety`: the largest reduction, and how long it acted);
- whether the quiet pair's sample data are identical, byte for byte.
"""
import json, os, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
PERF = {"hot": "chord", "warm": "bass", "ring": "chord", "init": None, "quiet": None}


def run_json(enth, *args):
    return json.loads(subprocess.run([enth, *args], check=True, capture_output=True, text=True).stdout)


def data_chunk(path):
    b = open(path, "rb").read()
    i = 12
    while i < len(b):
        cid, n = b[i:i + 4], int.from_bytes(b[i + 4:i + 8], "little")
        if cid == b"data":
            return b[i + 8:i + 8 + n]
        i += 8 + n + (n & 1)
    return None


def main():
    enth = sys.argv[1]
    tmp = tempfile.mkdtemp(prefix="saf-kit-")
    print("| Pair | | Sample peak (dBFS) | True peak (dBTP) | Clipped (%) | LUFS-I | Max reduction (dB) "
          "| Acting (s / % of the clip) |")
    print("| --- | --- | --- | --- | --- | --- | --- | --- |")
    wavs = {}
    for pair, perf in PERF.items():
        for v in ("before", "after"):
            wav = os.path.join(tmp, f"{pair}-{v}.wav")
            args = ["render", os.path.join(HERE, "patches", f"{pair}-{v}.patch.json"), "--out", wav]
            if perf:
                args += ["--perf", os.path.join(HERE, perf + ".perf.json")]
            r = run_json(enth, *args)
            lufs = run_json(enth, "describe", wav)["loudness"]["lufs_i"]
            s = r.get("safety")
            red = f"{s['max_reduction_db']:g} | {s['reduced_s']:g} / {s['reduced_pct']:g}" if s else " | "
            print(f"| {pair if v == 'before' else ''} | {v} | {r['peak_dbfs']:+g} | {r['true_peak_dbtp']:+g} "
                  f"| {r['clipped_pct']:g} | {lufs:+.1f} | {red} |")
            wavs[pair, v] = wav
    same = data_chunk(wavs["quiet", "before"]) == data_chunk(wavs["quiet", "after"])
    print(f"\nquiet: before and after sample data identical: {same}")


if __name__ == "__main__":
    main()
