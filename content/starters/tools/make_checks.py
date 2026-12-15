"""Plugin = CLI cases for the starters (lane PST): python3 make_checks.py ENTH [FOLDER] (default: content/starters).

For each starter, a short performance of steps only (notes, a jump of each macro, the mod wheel, a pitch bend,
channel pressure and CC 74), written twice: as `checks/<name>.perf.json` (what `enth render` plays) and as
`checks/cases/<name>.toml` in the golden case format, with the patch inline (what `enth-test-host cli-equal` plays
through the plugin). The expected hash in `checks/expected/<name>.toml` is the CLI's: the SHA-256 of the 32-bit
float WAV `enth render` writes, framed as the engine's golden hashes (`tests/golden/src/summary.rs`). So
`enth-test-host cli-equal <plugin.clap> --cases checks/cases --expected checks/expected` proves the plugin plays
each starter bit for bit as `enth render` does.

Steps land on 32-frame segment boundaries (multiples of 1/1500 s at 48 kHz): the performance's curves step 0.3 ms
before one, so the CLI's sampled curve moves at that boundary, where the case's event is.
"""
import hashlib, json, os, struct, subprocess, sys, tempfile

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
SR = 48000
NAMES = ["sung-lead", "choir-pad", "morph-lead", "bent-bass", "bell-glass", "mallet", "plucked-string"]
NOTES = {  # (key, on, off)
    "sung-lead": [(60, 0.05, 0.9), (64, 0.8, 1.5), (67, 1.5, 1.8)],
    "morph-lead": [(60, 0.05, 0.9), (64, 0.8, 1.5), (67, 1.5, 1.8)],
    "choir-pad": [(48, 0.05, 1.4), (55, 0.05, 1.4), (60, 0.05, 1.4), (64, 0.05, 1.4)],
    "bent-bass": [(28, 0.05, 0.5), (31, 0.6, 1.0), (40, 1.1, 1.5)],
    "bell-glass": [(72, 0.05, 0.25), (76, 0.3, 0.5), (79, 0.6, 0.8)],
    "mallet": [(60, 0.05, 0.25), (64, 0.3, 0.5), (67, 0.6, 0.8)],
    "plucked-string": [(48, 0.05, 1.4), (52, 0.25, 1.4), (55, 0.45, 1.4), (60, 0.65, 1.4)],
}
SECONDS = 2.0
VEL = 100


def f32(x):
    return float(np.float32(x))


def vel(v):
    return f32(np.float32(v) / np.float32(127))


def k127(k):
    return f32(np.float32(k) / np.float32(127))


def timbre(raw):
    return f32(np.float32(raw - 64) / np.float32(63 if raw >= 64 else 64))


EPS = 0.0003


def step_curve(steps, key):
    """[(boundary_time, value)] -> curve points stepping EPS before each boundary."""
    pts, prev = [], 0.0
    for t, v in steps:
        pts += [{"time_s": round(t - EPS, 6), key: prev}, {"time_s": round(t - EPS, 6), key: v}]
        prev = v
    return pts


def perf_and_case(name, patch):
    notes = NOTES[name]
    macros = [i for i, m in enumerate(patch["macros"]) if m.get("name")]
    controls = [(round(0.4 + 0.1 * j, 2), f"macro{i + 1}", 0.75 if patch["macros"][i]["value"] < 0.75 else 0.25)
                for j, i in enumerate(macros)]
    controls.append((0.9, "modwheel", 96))
    bends = [(1.0, 100.0), (1.2, 0.0)]               # cents; 14-bit 12288 and 8192 at a range of 2
    pressure = [(0.3, 100)]                          # 7-bit
    timbres = [(0.35, 96)]                           # 7-bit CC 74
    perf = {
        "schema": "enth.perf/1", "dur_s": SECONDS,
        "notes": [{"note": k, "vel": VEL, "on_s": on, "off_s": off} for k, on, off in notes],
        "controls": [{"control": c, "time_s": t, "value": (k127(v) if c == "modwheel" else v)} for t, c, v in controls],
        "bend": step_curve(bends, "cents"), "bend_range": 2,
        "pressure": step_curve([(t, k127(k)) for t, k in pressure], "value"),
        "timbre": step_curve([(t, timbre(r)) for t, r in timbres], "value"),
    }
    case = {
        "notes": [{"key": k, "velocity": vel(VEL), "on_s": on, "off_s": off} for k, on, off in notes],
        "controls": [{"time_s": t, "source": c, "value": (k127(v) if c == "modwheel" else v)} for t, c, v in controls],
        "bends": [{"time_s": t, "value": 8192 + round(c / 100 * 4096)} for t, c in bends],
        "pressure": [{"time_s": t, "value": k127(k)} for t, k in pressure],
        "timbre": [{"time_s": t, "value": timbre(r)} for t, r in timbres],
    }
    return perf, case


def tv(v):
    """A JSON value as inline TOML."""
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, (int, float)):
        return repr(v)
    if isinstance(v, str):
        return json.dumps(v)
    if isinstance(v, list):
        return "[" + ", ".join(tv(x) for x in v) + "]"
    if isinstance(v, dict):
        return "{ " + ", ".join(f"{k} = {tv(x)}" for k, x in v.items()) + " }" if v else "{}"
    raise TypeError(v)


def toml_case(name, patch, case):
    out = [f'description = {json.dumps("Lane PST starter " + repr(name)[1:-1] + ": the starter patch played with a jump of each macro, the mod wheel, a bend, channel pressure and CC 74; expected is the hash of `enth render` with checks/" + name + ".perf.json.")}',
           f"sample_rate = {SR}", f"seconds = {SECONDS}", "", "[source]", 'kind = "patch"']
    for key in ("notes", "controls", "bends", "pressure", "timbre"):
        out.append(f"{key} = [")
        out += [f"    {tv(x)}," for x in case[key]]
        out.append("]")
    out += ["", "[source.patch]"]
    for k, v in patch.items():
        if isinstance(v, list) and v and isinstance(v[0], dict):
            out.append(f"{k} = [")
            out += [f"    {tv(x)}," for x in v]
            out.append("]")
        else:
            out.append(f"{k} = {tv(v)}")
    return "\n".join(out) + "\n"


def wav_hash(path):
    data = open(path, "rb").read()
    assert data[:4] == b"RIFF" and data[8:12] == b"WAVE"
    i, fmt, payload = 12, None, None
    while i < len(data):
        cid, size = data[i:i + 4], struct.unpack("<I", data[i + 4:i + 8])[0]
        body = data[i + 8:i + 8 + size]
        if cid == b"fmt ":
            fmt = struct.unpack("<HHIIHH", body[:16])
        elif cid == b"data":
            payload = body
        i += 8 + size + (size & 1)
    tag, ch, sr, _, _, bits = fmt
    assert tag == 3 and bits == 32, fmt
    n = len(payload) // 4
    h = hashlib.sha256()
    h.update(struct.pack("<IHQ", sr, ch, n))
    h.update(payload)
    return sr, ch, n // ch, h.hexdigest()


def main():
    enth = sys.argv[1]
    src = sys.argv[2] if len(sys.argv) > 2 else os.path.dirname(HERE)
    out = os.path.join(src, "checks")
    for d in ("cases", "expected"):
        os.makedirs(os.path.join(out, d), exist_ok=True)
    for name in NAMES:
        pfile = os.path.join(src, f"{name}.patch.json")
        patch = json.load(open(pfile))
        perf, case = perf_and_case(name, patch)
        perf_path = os.path.join(out, f"{name}.perf.json")
        with open(perf_path, "w") as f:
            json.dump(perf, f, indent=1)
            f.write("\n")
        with open(os.path.join(out, "cases", f"{name}.toml"), "w") as f:
            f.write(toml_case(name, patch, case))
        with tempfile.TemporaryDirectory() as tmp:
            wav = os.path.join(tmp, "x.wav")
            subprocess.run([enth, "render", pfile, "--perf", perf_path, "--out", wav], check=True,
                           capture_output=True)
            sr, ch, frames, digest = wav_hash(wav)
        assert frames == round(SECONDS * SR), frames
        with open(os.path.join(out, "expected", f"{name}.toml"), "w") as f:
            f.write(f'sample_rate = {sr}\nframes = {frames}\nhash = "{digest}"\n')
        print(name, digest[:16])


if __name__ == "__main__":
    main()
