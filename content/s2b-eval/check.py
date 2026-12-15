#!/usr/bin/env python3
"""content/s2b-eval/check.py: check the S2b evaluation sets' freeze (lane EVD, 2026-11-30).

Recomputes every hash in hashes.txt and re-derives every rule of sets.toml from the files themselves: seeds from
their formula, codes from code v1, the bass keys, split and dry twins, the quality core and the quick look, the sizes,
and that nothing here is a GR3 target (test half or dev, the two documented anchor renders aside). It also checks
that exclude-s2b.txt holds every target that must be excluded and nothing that must not be. Standard library only.
The ds2 half (amendment 1) is checked by its own rule: ids, files, registers and kinds here, and the whole selection
again with --datagen (select_ds2.py --check's comparison, byte for byte).

    python3 content/s2b-eval/check.py                      # offline, a second: exit 0 = every check passes
    python3 content/s2b-eval/check.py --enth <enth build>  # also re-derives every generator code and fingerprint
    python3 content/s2b-eval/check.py --enth <build> --reselect   # and re-runs the whole seed selection (minutes)
    python3 content/s2b-eval/check.py --datagen <enth-datagen release build>   # re-selects the ds2 half (minutes)
"""
from __future__ import annotations

import argparse
import copy
import hashlib
import importlib.util
import json
import subprocess
import tomllib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
GR3 = REPO / "content" / "gr3"
FAMILIES = ["sub", "wobble", "reese", "growl", "metal", "riddim", "vowel", "screech", "foghorn", "neuro"]
KEYS = [28, 29, 31, 33, 34, 36, 38, 40, 41, 43]
GEN_BASE = {"dev": 770_300_000_000, "test": 770_400_000_000}
GEN_COUNTS = {"dev": {2: 6, 3: 12, 4: 18, 5: 24}, "test": {2: 4, 3: 8, 4: 12, 5: 16}}
LIST_TYPES = {"seed-range", "stream", "code", "fingerprint", "preset-stem", "preset-name", "file-sha256", "path"}
ANCHOR_STEMS = {"wobble-machine", "warm-reese"}
S2A_KINDS = {"wt1", "dist1", "comb1", "formant1", "ott1", "chorus1", "mseg1"}
DS2_COUNTS = {"dev": 60, "test": 40}
WET_KINDS = ("dist", "ott")

failures: list[str] = []


def check(ok: bool, what: str) -> bool:
    if not ok:
        failures.append(what)
    return ok


def sha256_file(p: Path) -> str:
    return hashlib.sha256(p.read_bytes()).hexdigest()


def hkey(salt: str, s: str) -> str:
    return hashlib.sha256(f"{salt}:{s}".encode()).hexdigest()


def load_module(path: Path, name: str):
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def read_list(path: Path) -> list[tuple[str, str]]:
    out = []
    for n, line in enumerate(path.read_text(encoding="utf-8").splitlines(), start=1):
        body = line.split("#", 1)[0].strip()
        if not body:
            continue
        kind, _, value = body.partition(" ")
        check(kind in LIST_TYPES and value.strip() != "", f"{path.name}:{n}: unknown entry type or empty value: {line!r}")
        out.append((kind, value.strip()))
    return out


def check_hashes() -> None:
    listed = {}
    for line in (HERE / "hashes.txt").read_text().splitlines():
        digest, _, name = line.partition("  ")
        listed[name] = digest
        p = HERE / name
        check(p.is_file() and sha256_file(p) == digest, f"hashes.txt: {name} is missing or changed")
    want = {"sets.toml", "exclude-s2b.txt"} | {f"{d}/{p.name}" for d in ("pairs", "bass", "ds2") if (HERE / d).is_dir() for p in (HERE / d).glob("*.patch.json")}
    check(set(listed) == want, f"hashes.txt: lists {sorted(set(listed) ^ want)[:4]} differently from the folder")


def dry_of(wet: dict) -> dict:
    d = copy.deepcopy(wet)
    gone = set()
    for sect in ("voice_fx", "fx"):
        if sect in d:
            gone |= {m["id"] for m in d[sect] if m["kind"] in WET_KINDS}
            d[sect] = [m for m in d[sect] if m["kind"] not in WET_KINDS]
            if not d[sect]:
                del d[sect]
    if "routes" in d:
        d["routes"] = [r for r in d["routes"] if r["dst"].split(".")[0] not in gone]
        if not d["routes"]:
            del d["routes"]
    return d


def ranked(ids: list[str], salt: str) -> list[str]:
    return sorted(ids, key=lambda i: hkey(salt, i))


def check_sets(sets: dict, gr3: dict, gr3_list: list[tuple[str, str]], ours: list[tuple[str, str]], short_code) -> None:
    check(sets.get("schema") == "enth.s2b-eval-sets/1", "sets.toml: schema")
    targets = sets["target"]
    ids = [t["id"] for t in targets]
    check(len(ids) == len(set(ids)), "sets.toml: duplicate target ids")
    by = lambda s, sp=None: [t for t in targets if t["set"] == s and (sp is None or t["split"] == sp)]  # noqa: E731
    sizes = sets["sizes"]
    pairs, bass, gen, ds2 = by("pairs"), by("bass"), by("synth-gen"), by("synth-ds2")
    check(len(pairs) == sizes["pairs"] == 23 and all(t["split"] == "tune" for t in pairs), "sets.toml: 23 pairs, all tune")
    check(len(by("bass", "dev")) == sizes["bass_dev"] == 30 and len(by("bass", "test")) == sizes["bass_test"] == 30, "sets.toml: bass 30 dev, 30 test")
    check(len(by("synth-gen", "dev")) == sizes["synth_gen_dev"] == 60 and len(by("synth-gen", "test")) == sizes["synth_gen_test"] == 40, "sets.toml: synth-gen 60 dev, 40 test")
    if sets["ds2"]["status"] == "pending":
        check(not ds2, "sets.toml: ds2 is pending but has targets")
    else:
        check(len(by("synth-ds2", "dev")) == sizes["synth_ds2_dev"] == 60 and len(by("synth-ds2", "test")) == sizes["synth_ds2_test"] == 40, "sets.toml: synth-ds2 60 dev, 40 test")
    check(sizes["dev_total"] == 150 and sizes["test_total"] == 110, "sets.toml: totals")

    # GR3: nothing here is one of its targets
    g_targets = gr3["target"]
    g_ids = {t["id"] for t in g_targets}
    g_seeds = {t["seed"] for t in g_targets if "seed" in t}
    g_codes = {t["code"] for t in g_targets if "code" in t} | {v for k, v in gr3_list if k == "code"}
    g_fps = {t["fingerprint"] for t in g_targets if "fingerprint" in t} | {v for k, v in gr3_list if k == "fingerprint"}
    g_files = {t["sha256"] for t in g_targets if t.get("sha256") not in (None, "pending")} | {v for k, v in gr3_list if k == "file-sha256"}
    g_stems = {v for k, v in gr3_list if k == "preset-stem"}
    g_names = {v for k, v in gr3_list if k == "preset-name"}
    g_test_files = {t["sha256"] for t in g_targets if t["split"] == "test" and "sha256" in t}
    g_test_files |= {sha256_file(p) for p in (GR3 / "presets").glob("*.patch.json")}  # the copies as they are today, whatever hashes.txt says
    g_test_stems = set(gr3["preset_split"]["test"])
    check(not (set(ids) & g_ids), "an id is also a GR3 target id")

    # generator targets
    lo, hi = gr3["generator"]["block"]
    for t in gen:
        rel = t["seed"] - GEN_BASE[t["split"]]
        check(lo <= t["seed"] <= hi and rel // 10_000 == t["level"] and 1 <= rel % 10_000 <= 500 and t["level"] in (2, 3, 4, 5), f"{t['id']}: seed outside its formula")
        check(short_code(t["level"], 1, t["seed"]) == t["code"], f"{t['id']}: code does not encode level {t['level']}, generator 1, seed {t['seed']}")
        check(len(t["fingerprint"]) == 64 and t["phrase"] == 1 and t["kind"] == "generator", f"{t['id']}: fingerprint, phrase or kind")
        check(t["seed"] not in g_seeds and t["code"] not in g_codes and t["fingerprint"] not in g_fps, f"{t['id']}: is a GR3 target or on GR3's list")
    for split in ("dev", "test"):
        for lv, n in GEN_COUNTS[split].items():
            got = [t for t in gen if t["split"] == split and t["level"] == lv]
            check(len(got) == n and [t["id"] for t in got] == [f"sg-{split[0]}-l{lv}-{i:02d}" for i in range(1, n + 1)], f"synth-gen {split} level {lv}: {n} targets in id order")
            check([t["seed"] for t in got] == sorted(t["seed"] for t in got), f"synth-gen {split} level {lv}: seeds in order")
    for field in ("seed", "code", "fingerprint"):
        check(len({t[field] for t in gen}) == len(gen), f"synth-gen: {field}s not unique")

    # patch-file targets
    for t in pairs + bass + ds2:
        p = REPO / t["file"]
        check(t["kind"] == "preset" and p.is_file() and sha256_file(p) == t["sha256"], f"{t['id']}: file missing or changed")
        if p.is_file():
            meta = json.loads(p.read_text())["meta"]
            check(meta["name"] == t["preset"] and p.name == t["stem"] + ".patch.json", f"{t['id']}: name or stem")
        check(t["sha256"] not in g_test_files and t["stem"] not in g_test_stems, f"{t['id']}: is a preset of GR3's test half")
        if t["stem"] not in ANCHOR_STEMS:
            check(t["sha256"] not in g_files and t["stem"] not in g_stems and t["preset"] not in g_names, f"{t['id']}: on GR3's list")
    groups = [t["group"] for t in pairs]
    check((groups.count("sketch"), groups.count("anchor"), groups.count("hold-out")) == (12, 3, 8), "pairs: 12 sketches, 3 anchor renders, 8 hold-outs")
    anchors = set(gr3["preset_split"]["anchor"])
    check(all((t["stem"] in ANCHOR_STEMS) == (t["group"] == "anchor") and (t["group"] != "anchor" or t["stem"] in anchors) for t in pairs), "pairs: the anchors are GR3 anchor-half presets")
    for t in pairs:
        if t["group"] == "sketch":
            src = REPO / "content/templates/s2a/sketches" / (t["stem"] + ".patch.json")
            check(src.is_file() and sha256_file(src) == t["sha256"], f"{t['id']}: no longer a byte copy of its sketch (the copy here is the frozen one)")

    # bass: families, keys, split, twins
    stems = sorted({t["base"] for t in bass})
    check(len(stems) == 30 and sets["bass"]["families"] == FAMILIES, "bass: 30 bases, ten families")
    fam_of = {t["base"]: t["family"] for t in bass}
    key_order = sorted(stems, key=lambda s: hkey("s2b-eval/bass-key/v1", s))
    want_key = {s: KEYS[i % len(KEYS)] for i, s in enumerate(key_order)}
    want_split = {}
    for i, fam in enumerate(FAMILIES):
        fs = sorted([s for s in stems if fam_of[s] == fam], key=lambda s: hkey("s2b-eval/bass-split/v1", s))
        check(len(fs) == 3, f"bass: family {fam} has {len(fs)} bases")
        for j, s in enumerate(fs):
            want_split[s] = ("dev" if j < 2 else "test") if i % 2 == 0 else ("dev" if j < 1 else "test")
    for s in stems:
        wet = [t for t in bass if t["base"] == s and t["treatment"] != "dry"]
        dry = [t for t in bass if t["base"] == s and t["treatment"] == "dry"]
        if not check(len(wet) == 1 and len(dry) == 1, f"bass {s}: one wet and one dry render"):
            continue
        w, d = wet[0], dry[0]
        check(w["id"] == f"bass-{s}-wet" and d["id"] == f"bass-{s}-dry" and w["stem"] == f"{s}-wet" and d["stem"] == f"{s}-dry", f"bass {s}: ids and stems")
        check(w["split"] == d["split"] == want_split.get(s), f"bass {s}: split rule")
        check(w["perf"] == d["perf"] == {"key": want_key[s], "velocity": 100, "hold_ms": 1500, "length_ms": 3000}, f"bass {s}: key rule or performance")
        wj, dj = json.loads((REPO / w["file"]).read_text()), json.loads((REPO / d["file"]).read_text())
        kinds = {m["kind"] for sect in ("voice_fx", "fx") for m in wj.get(sect, [])}
        check("+".join(k for k in WET_KINDS if k in kinds) == w["treatment"] and w["treatment"] != "", f"bass {s}: treatment")
        a, b = dry_of(wj), dj
        check({k: v for k, v in a.items() if k != "meta"} == {k: v for k, v in b.items() if k != "meta"} and b["meta"]["name"] == wj["meta"]["name"] + " (dry)", f"bass {s}: the dry file is not the wet one less its dist and ott")
        check(w["lufs"] > -60 and d["lufs"] > -60, f"bass {s}: loudness")
    check(sum(1 for t in bass if t["split"] == "dev") == 30, "bass: 15 bases each side")

    # the exclusion entries
    have = {}
    for k, v in ours:
        have.setdefault(k, set()).add(v)
    check("s2/eval/*" in have.get("stream", set()), "exclude-s2b.txt: the ds2 evaluation streams")
    check({"770300000000..770399999999", "770400000000..770499999999"} <= have.get("seed-range", set()), "exclude-s2b.txt: the generator blocks")
    check({"content/s2b-eval/**", "content/templates/s2a/sketches/**"} <= have.get("path", set()), "exclude-s2b.txt: the paths")
    for t in gen:
        check(t["code"] in have["code"] and t["fingerprint"] in have["fingerprint"], f"{t['id']}: not in exclude-s2b.txt")
    # The ds2 targets are held out by the list's `stream s2/eval/*` and `path content/s2b-eval/**` entries and by the
    # near test (every sampler and the bank read sets.toml's patch targets): the amendment adds no line, so the lists'
    # hash, which every ds2 run's key holds, does not move (README, "For lanes DS2 and BNK", point 5).
    for t in ds2:
        check(t["stem"] not in have["preset-stem"] and t["sha256"] not in have["file-sha256"], f"{t['id']}: the ds2 half must not move exclude-s2b.txt")
    for t in pairs + bass:
        listed = t["stem"] in have["preset-stem"] and t["preset"] in have["preset-name"] and t["sha256"] in have["file-sha256"]
        if t["stem"] in ANCHOR_STEMS:
            check(t["stem"] not in have["preset-stem"] and t["sha256"] not in have["file-sha256"], f"{t['id']}: an anchor must not be excluded")
        else:
            check(listed, f"{t['id']}: not in exclude-s2b.txt")
    for p in sorted((REPO / "content/templates/s2a/sketches").glob("*.patch.json")):
        check(sha256_file(p) in have["file-sha256"], f"sketch {p.name}: not in exclude-s2b.txt")
    check(not (anchors & have["preset-stem"]), "exclude-s2b.txt: lists a training anchor")
    old = {(k, v) for k, v in gr3_list if k not in ("path",)}
    check(not (old & set(ours)), "exclude-s2b.txt: repeats an entry GR3's list already has")

    # the ds2 half (amendment 1): ids in order, one file each under ds2/, the register classes, an S2a kind heard
    if ds2:
        text = (HERE / "sets.toml").read_text(encoding="utf-8")
        first = text.find('set = "synth-ds2"')
        check(first > text.find("# ----- targets: synth-ds2") > max(text.rfind('set = "synth-gen"'), text.rfind('set = "bass"'), text.rfind('set = "pairs"')), "synth-ds2: the entries are not the file's tail, after the marker line")
        for split, n in DS2_COUNTS.items():
            got = by("synth-ds2", split)
            check([t["id"] for t in got] == [f"sd-{split[0]}-{i:03d}" for i in range(1, n + 1)], f"synth-ds2 {split}: {n} targets in id order")
            check([t["stream_index"] for t in got] == sorted({t["stream_index"] for t in got}), f"synth-ds2 {split}: stream indices not increasing")
            check(sum(1 for t in got if t["register"] == "bass") == n // 2 == sum(1 for t in got if t["register"] == "above"), f"synth-ds2 {split}: half in the bass register, half above")
        for t in ds2:
            key = t["perf"]["key"]
            check(t["file"] == f"content/s2b-eval/ds2/{t['id']}.patch.json" and t["stem"] == t["id"], f"{t['id']}: file or stem")
            check(t["register"] == ("bass" if 24 <= key <= 48 else "above"), f"{t['id']}: register class against its key")
            check(t["kinds"] and set(t["kinds"]) <= S2A_KINDS and t["phrase"] == 1, f"{t['id']}: no S2a kind, or not one note")
            check(t["source"] in ("v2", "preset", "uniform") and ("anchor_stem" in t) == (t["source"] == "preset"), f"{t['id']}: mixture source")
            check(1 <= t["perf"]["velocity"] <= 127 and t["lufs"] > -60, f"{t['id']}: performance or loudness")
            p = REPO / t["file"]
            if p.is_file():
                j = json.loads(p.read_text())
                on = {m["id"] for sect in ("generators", "voice_fx", "fx") for m in j.get(sect, []) if m.get("enabled", True)}
                on |= {"mseg1"} if any(r["src"] == "mseg1" for r in j.get("routes", [])) else set()
                check(set(t["kinds"]) <= on, f"{t['id']}: a listed kind is not on in its file")
        check(len({t["sha256"] for t in ds2}) == len(ds2) and len({t["sample_seed"] for t in ds2}) == len(ds2), "synth-ds2: files or sample seeds not unique")
        check(sets["ds2"]["run_seed"] == 1 and sets["ds2"]["streams"] == {"dev": "s2/eval/dev", "test": "s2/eval/test"}, "synth-ds2: streams or run seed")
        check({p.name for p in (HERE / "ds2").glob("*")} == {f"{t['id']}.patch.json" for t in ds2}, "ds2/: files that are no target's")

    # the quality core and the quick look
    qb = ranked([t["id"] for t in bass if t["split"] == "dev"], "s2b-eval/qcore/v1")
    qg = ranked([t["id"] for t in gen if t["split"] == "dev" and t["level"] >= 4], "s2b-eval/qcore/v1")
    qd = ranked([f"sd-d-{i:03d}" for i in range(1, 61)], "s2b-eval/qcore/v1")
    qp = ["s09-foghorn"] + ranked([t["id"] for t in pairs if t["id"] != "s09-foghorn"], "s2b-eval/qcore/v1")
    q = sets["quality"]
    check(q["q24"] == qb[:6] + qd[:8] + qg[:6] + qp[:4] and q["q48"] == qb[:12] + qd[:16] + qg[:12] + qp[:8], "quality: q24 or q48 is not the rule's")
    check(q["q24_interim"] == qb[:10] + qg[:8] + qp[:6] and q["q48_interim"] == qb[:20] + qg[:16] + qp[:12], "quality: an interim core is not the rule's")
    check(set(q["q24"]) <= set(q["q48"]) and set(q["q24_interim"]) <= set(q["q48_interim"]), "quality: the cores are not nested")
    tb = ranked([t["id"] for t in bass if t["split"] == "test"], "s2b-eval/qcore/v1")
    tg = ranked([t["id"] for t in gen if t["split"] == "test" and t["level"] >= 4], "s2b-eval/qcore/v1")
    td = ranked([f"sd-t-{i:03d}" for i in range(1, 41)], "s2b-eval/qcore/v1")
    check(q["tq24"] == tb[:10] + td[:8] + tg[:6], "quality: the test core is not the rule's")
    lg = ranked([t["id"] for t in gen if t["split"] == "dev"], "s2b-eval/look/v1")
    ld = ranked([f"sd-d-{i:03d}" for i in range(1, 61)], "s2b-eval/look/v1")
    check(sets["flash"]["look"] == lg[:20] + ld[:20] and sets["flash"]["look_interim"] == lg[:40], "flash: the quick look is not the rule's")
    known = set(ids) | {f"sd-d-{i:03d}" for i in range(1, 61)}
    check(all(i in known for k in ("q24", "q48", "q24_interim", "q48_interim") for i in q[k]), "quality: an unknown id")


def enth_json(enth: str, *args: str) -> dict:
    out = subprocess.run([enth, *args, "--format", "json"], capture_output=True, text=True)
    return json.loads(out.stdout)


def check_enth(enth: str, sets: dict, jobs: int) -> None:
    gen = [t for t in sets["target"] if t["kind"] == "generator"]
    with ThreadPoolExecutor(max_workers=jobs) as pool:
        got = list(pool.map(lambda t: enth_json(enth, "challenge", "new", "--level", str(t["level"]), "--seed", str(t["seed"])), gen))
    for t, d in zip(gen, got):
        check(d.get("code") == t["code"] and d.get("fingerprint") == t["fingerprint"] and d.get("phrase", {}).get("id") == 1, f"{t['id']}: enth gives {d.get('code')} {d.get('fingerprint')}")
    print(f"enth: {len(gen)} generator targets re-derived")


def check_reselect(enth: str, sets: dict, jobs: int) -> None:
    sel = load_module(HERE / "select_gen.py", "select_gen").select(enth, jobs)
    want = [(t["id"], t["seed"]) for t in sets["target"] if t["kind"] == "generator"]
    check([(t["id"], t["seed"]) for t in sel["targets"]] == want, "reselect: the selection rule gives other seeds")
    check(sel["skipped"] == sets["generator"]["skipped"], "reselect: the skip counts differ")
    print(f"reselect: {len(sel['targets'])} seeds re-selected")


def check_reselect_ds2(datagen: str) -> None:
    mod = load_module(HERE / "select_ds2.py", "select_ds2")
    sel = mod.select(datagen)
    for bad in mod.compare(sel):
        check(False, f"reselect ds2: {bad}")
    print(f"reselect ds2: {len(sel['targets'])} targets re-selected")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--enth", help="an enth build: re-derive every generator code and fingerprint (no render)")
    ap.add_argument("--reselect", action="store_true", help="with --enth: re-run the whole seed selection (minutes)")
    ap.add_argument("--jobs", type=int, default=4)
    ap.add_argument("--datagen", help="an enth-datagen release build: re-run the ds2 half's selection and compare the bytes (minutes)")
    args = ap.parse_args()

    check_hashes()
    with open(HERE / "sets.toml", "rb") as f:
        sets = tomllib.load(f)
    with open(GR3 / "synth.toml", "rb") as f:
        gr3 = tomllib.load(f)
    gr3_check = load_module(GR3 / "check.py", "gr3_check")
    check_sets(sets, gr3, read_list(GR3 / "exclude-synth.txt"), read_list(HERE / "exclude-s2b.txt"), gr3_check.short_code)
    if args.enth:
        check_enth(args.enth, sets, args.jobs)
        if args.reselect:
            check_reselect(args.enth, sets, args.jobs)

    if args.datagen:
        check_reselect_ds2(args.datagen)

    if failures:
        for f in failures:
            print(f"FAIL {f}")
        print(f"s2b-eval check: {len(failures)} failure(s)")
        return 1
    print("s2b-eval check: OK (hashes match; sizes, rules, disjointness from GR3 and the exclusion entries hold)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
