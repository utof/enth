#!/usr/bin/env python3
"""content/s2b-eval/select_ds2.py: draw the ds2 half of the synthetic create targets (lane EVS, 2026-12-05).

It runs the selection rule of sets.toml's [ds2] table: for each split (dev, then test) it takes the candidates of
the stream s2/eval/<split> (ds2 version 1, run seed 1, the frozen strata weights) at index 0, 1, 2, ... and accepts
a sample unless
  (1) ds2 skips it, by any of its skip codes (the near test against every other target of sets.toml that layout 2
      can express is one of them, `near_target`: the second half of rule 5);
  (2) its phrase has two notes;
  (3) none of the seven S2a kinds (wt, dist, comb, formant, ott, chorus, mseg) is both on and audible
      (`kinds_audible` of `ds2 show`: on in the canonical patch, and not flagged inaudible);
  (4) its register class is full: half of each split has its key in MIDI 24-48 (bass), half above;
  (5) its layout-2 label is within one just-noticeable step of an accepted target's, in either split
      (`enth-datagen ds2 near`: the near test itself, ds2's loss scale).
It stops at the split's count (60 dev, 40 test). The target is the sample's canonical patch, written as
content/s2b-eval/ds2/<id>.patch.json, and its one note as the performance. Nothing is rendered through create,
scored or listened to: the only filters are the five above, fixed on 2026-11-30 before ds2 existed.

The draws are judged against sets.toml **without its synth-ds2 targets** (the file as it was before the amendment),
so a re-run after the amendment gives the same bytes: with them in, every target would be its own near duplicate.

    python3 content/s2b-eval/select_ds2.py --datagen <an enth-datagen release build>            # a report, no write
    python3 content/s2b-eval/select_ds2.py --datagen <build> --check     # re-select; compare with the folder: exit 0 = the same bytes
    python3 content/s2b-eval/select_ds2.py --datagen <build> --write     # the amendment: ds2/*.patch.json and the entries (printed)

ds2 version 1 is frozen (F3m), so any build that has it gives the same samples. Minutes on a laptop.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
GR3 = REPO / "content" / "gr3"
OUT = HERE / "ds2"
MARKER = "# ----- targets: synth-ds2"  # the amendment's targets start at this line of sets.toml
STREAMS = {"dev": "s2/eval/dev", "test": "s2/eval/test"}
COUNTS = {"dev": 60, "test": 40}
RUN_SEED = 1
BASS = (24, 48)  # MIDI: the bass register
MAX_INDEX = 4096
SKIPS = ("ds2_skip", "two_note", "no_s2a_kind_audible", "register_full", "near_accepted")


def base_sets_text() -> str:
    """sets.toml as it was before the amendment added the synth-ds2 targets."""
    text = (HERE / "sets.toml").read_text(encoding="utf-8")
    cut = text.find(MARKER)
    return text if cut < 0 else text[:cut]


def run_json(cmd: list[str]) -> str:
    out = subprocess.run(cmd, capture_output=True, text=True, cwd=REPO)
    if out.returncode != 0:
        raise SystemExit(f"{' '.join(cmd)}\nfailed ({out.returncode}): {out.stderr[-2000:]}")
    return out.stdout


def show(datagen: str, s2b: Path, split: str, start: int, count: int) -> list[dict]:
    text = run_json([datagen, "ds2", "show", "--stream", STREAMS[split], "--seed", str(RUN_SEED), "--index", str(start),
                     "--count", str(count), "--json", "--gr3", str(GR3), "--s2b", str(s2b)])
    if count == 1:
        return [json.loads(text)]
    rows = [json.loads(line) for line in text.splitlines() if line.strip()]
    if [r["index"] for r in rows] != list(range(start, start + count)):
        raise SystemExit(f"ds2 show: indices {start}..{start + count} came back out of order")
    return rows


def near_pairs(datagen: str, tmp: Path, rows: list[tuple[str, dict]]) -> dict[str, list[tuple[str, float]]]:
    """For each row id, the earlier rows within one step (the near test), in order."""
    path = tmp / "rows.jsonl"
    with open(path, "w", encoding="utf-8") as f:
        for rid, r in rows:
            f.write(json.dumps({"id": rid, "label": r["label"], "mask": r["mask"]}) + "\n")
    got = json.loads(run_json([datagen, "ds2", "near", "--rows", str(path)]))
    if got.get("schema") != "enth.ds2-near/1" or got["rows"] != len(rows):
        raise SystemExit("ds2 near: an unexpected answer")
    out: dict[str, list[tuple[str, float]]] = {}
    for p in got["pairs"]:
        out.setdefault(p["a"], []).append((p["b"], p["steps"]))
    return out


def register_of(key: int) -> str:
    return "bass" if BASS[0] <= key <= BASS[1] else "above"


def patch_file(target_id: str, r: dict) -> str:
    """The target's file: the sample's canonical patch under a name of its own, as `ds2 show` prints it."""
    patch = dict(r["patch"])
    meta = dict(patch.get("meta") or {})
    meta["name"] = preset_name(target_id)
    meta["description"] = (f"S2b evaluation target {target_id}: ds2 version {r['ds2']}, stream {r['stream']}, run seed "
                           f"{r['run_seed']}, index {r['index']} (content/s2b-eval/select_ds2.py). Never trained on.")
    meta["tags"] = ["s2b-eval", "synth-ds2"]
    patch["meta"] = meta
    return json.dumps(patch, indent=2, ensure_ascii=False) + "\n"


def preset_name(target_id: str) -> str:
    return f"S2b eval ds2 {target_id}"


def select(datagen: str, batch: int = 96, log=sys.stderr) -> dict:
    """The selection: `targets` (each with its file text) and `skipped` per split."""
    out = {"targets": [], "skipped": {}}
    accepted: list[tuple[str, dict]] = []  # (id, row), both splits: rule 5 holds across them
    with tempfile.TemporaryDirectory(prefix="enth-select-ds2-") as td:
        tmp = Path(td)
        s2b = tmp / "s2b-eval"
        s2b.mkdir()
        (s2b / "sets.toml").write_text(base_sets_text(), encoding="utf-8")
        (s2b / "exclude-s2b.txt").write_bytes((HERE / "exclude-s2b.txt").read_bytes())
        for split in ("dev", "test"):
            want = COUNTS[split]
            room = {"bass": want // 2, "above": want - want // 2}
            skipped = dict.fromkeys(SKIPS, 0)
            ds2_codes: dict[str, int] = {}
            got, start, last = 0, 0, -1
            while got < want:
                if start >= MAX_INDEX:
                    raise SystemExit(f"{split}: only {got} of {want} within {MAX_INDEX} candidates")
                rows = show(datagen, s2b, split, start, batch)
                start += batch
                # Rules 1-3 need no other row; rule 5 needs the near pairs among the rows that pass them.
                verdict: dict[int, str | None] = {}
                for r in rows:
                    if r.get("skip") is not None:
                        verdict[r["index"]] = "ds2_skip"
                    elif len(r["notes"]) != 1:
                        verdict[r["index"]] = "two_note"
                    elif not r["kinds_audible"]:
                        verdict[r["index"]] = "no_s2a_kind_audible"
                    else:
                        verdict[r["index"]] = None
                live = [(f"{split}#{r['index']}", r) for r in rows if verdict[r["index"]] is None]
                pairs = near_pairs(datagen, tmp, accepted + live)
                taken = {rid for rid, _ in accepted}
                for r in rows:  # acceptance in index order, whatever the batch size
                    if got == want:
                        break
                    last = r["index"]
                    v = verdict[r["index"]]
                    rid = f"{split}#{r['index']}"
                    if v == "ds2_skip":
                        ds2_codes[r["skip"]] = ds2_codes.get(r["skip"], 0) + 1
                    elif v is None:
                        note = r["notes"][0]
                        reg = register_of(note["key"])
                        if reg != r["register"]:
                            raise SystemExit(f"{rid}: key {note['key']} is {reg}, the draw says {r['register']}")
                        if note["start_ms"] != 0:
                            raise SystemExit(f"{rid}: a single note that does not start at 0 ms")
                        if room[reg] == 0:
                            v = "register_full"
                        elif any(o in taken for o, _ in pairs.get(rid, [])):
                            v = "near_accepted"
                        else:
                            got += 1
                            room[reg] -= 1
                            tid = f"sd-{split[0]}-{got:03d}"
                            text = patch_file(tid, r)
                            taken.add(rid)
                            accepted.append((rid, r))
                            out["targets"].append({
                                "id": tid, "split": split, "preset": preset_name(tid), "stem": tid,
                                "file": f"content/s2b-eval/ds2/{tid}.patch.json",
                                "sha256": hashlib.sha256(text.encode("utf-8")).hexdigest(),
                                "perf": {"key": note["key"], "velocity": note["velocity"], "hold_ms": note["hold_ms"],
                                         "length_ms": r["length_ms"]},
                                "register": reg, "source": r["source"], "anchor_stem": r.get("anchor"),
                                "kinds": list(r["kinds_audible"]), "stream_index": r["index"],
                                "sample_seed": str(r["seed"]), "lufs": round(r["lufs"], 1), "text": text,
                            })
                    if v is not None:
                        skipped[v] += 1
            skipped["ds2_skip_codes"] = dict(sorted(ds2_codes.items()))
            skipped["last_index_tried"] = last
            out["skipped"][split] = skipped
            print(f"{split}: {got} of {want}, {skipped}", file=log)
    return out


def toml_value(v) -> str:
    if isinstance(v, str):
        return json.dumps(v, ensure_ascii=False)
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, (int, float)):
        return repr(v)
    if isinstance(v, list):
        return "[" + ", ".join(toml_value(x) for x in v) + "]"
    if isinstance(v, dict):
        return "{ " + ", ".join(f"{k} = {toml_value(x)}" for k, x in v.items()) + " }"
    raise TypeError(type(v))


def entries_text(sel: dict) -> str:
    """The amendment's tail of sets.toml: the marker line, the skip counts, then the 100 entries."""
    lines = [
        MARKER + " dev, synth-ds2 test (amendment 1: content/s2b-eval/select_ds2.py, the rule of [ds2] selection) -----",
        "",
        "[ds2.skipped]  # candidates tried and not accepted, per split, by the selection's rule (ds2_skip: rule 1, with ds2's codes; two_note: 2; no_s2a_kind_audible: 3; register_full: 4; near_accepted: 5)",
    ]
    for split in ("dev", "test"):
        lines.append(f"{split} = {toml_value(sel['skipped'][split])}")
    for t in sel["targets"]:
        lines += ["", "[[target]]", f"id = {toml_value(t['id'])}", 'set = "synth-ds2"', f"split = {toml_value(t['split'])}",
                  'kind = "preset"']
        for k in ("preset", "stem", "file", "sha256", "perf", "register", "source"):
            lines.append(f"{k} = {toml_value(t[k])}")
        if t["anchor_stem"]:
            lines.append(f"anchor_stem = {toml_value(t['anchor_stem'])}")
        for k in ("kinds", "stream_index", "sample_seed", "lufs"):
            lines.append(f"{k} = {toml_value(t[k])}")
        lines.append("phrase = 1")
    return "\n".join(lines) + "\n"


def compare(sel: dict) -> list[str]:
    """How the folder differs from a selection (empty = the same bytes)."""
    bad = []
    text = (HERE / "sets.toml").read_text(encoding="utf-8")
    cut = text.find(MARKER)
    if cut < 0:
        return ["sets.toml has no synth-ds2 targets (the amendment is not written)"]
    if text[cut:] != entries_text(sel):
        bad.append("sets.toml: the synth-ds2 entries are not the selection's")
    want = {f"{t['id']}.patch.json": t["text"] for t in sel["targets"]}
    have = {p.name for p in OUT.glob("*.patch.json")} if OUT.is_dir() else set()
    if have != set(want):
        bad.append(f"ds2/: files differ from the selection's: {sorted(have ^ set(want))[:4]}")
    for name, body in want.items():
        p = OUT / name
        if p.is_file() and p.read_bytes() != body.encode("utf-8"):
            bad.append(f"ds2/{name}: other bytes than the selection's")
    return bad


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--datagen", required=True, help="an enth-datagen release build (ds2 show, ds2 near)")
    ap.add_argument("--batch", type=int, default=96, help="candidates per ds2 show call (the result does not depend on it)")
    ap.add_argument("--check", action="store_true", help="compare the selection with sets.toml and ds2/: exit 0 = the same bytes")
    ap.add_argument("--write", action="store_true", help="write ds2/*.patch.json and print the entries (the amendment)")
    ap.add_argument("--entries", help="with --write: write the entries text here instead of stdout")
    a = ap.parse_args()
    sel = select(a.datagen, a.batch)
    if a.check:
        bad = compare(sel)
        for b in bad:
            print(f"FAIL {b}")
        print("select_ds2: the re-selection gives the same bytes (100 files, the entries)" if not bad else f"select_ds2: {len(bad)} difference(s)")
        return 1 if bad else 0
    if a.write:
        OUT.mkdir(exist_ok=True)
        for t in sel["targets"]:
            (OUT / f"{t['id']}.patch.json").write_text(t["text"], encoding="utf-8")
        body = entries_text(sel)
        if a.entries:
            Path(a.entries).write_text(body, encoding="utf-8")
        else:
            sys.stdout.write(body)
        return 0
    json.dump({"targets": [{k: v for k, v in t.items() if k != "text"} for t in sel["targets"]], "skipped": sel["skipped"]},
              sys.stdout, indent=1)
    print()
    return 0


if __name__ == "__main__":
    sys.exit(main())
