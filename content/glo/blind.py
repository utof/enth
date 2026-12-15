"""Blind audition sets for the glottis comparison kit (lane GLO, 2026-12-15): python3 blind.py [--seed N] [--out DIR]

For each comparison set (measure.py's SETS) the patches are shuffled with the seed and copied as A.patch.json,
B.patch.json, ... into DIR/<set>/ with neutral names and descriptions, so nothing a listener can see (the labels,
the clip names, the audition manifest) says which is which. Writes DIR/audition.sh (one level-matched `enth
audition` per set, clips to DIR/clips/<set>/) and DIR/KEY.md (the answers: keep it away from the listener).
Default: seed 1, DIR blind-<seed>. Then: ENTH=path/to/enth sh DIR/audition.sh
"""
import json, os, random, sys

from measure import HERE, SETS

LISTEN = {
    "you": "the aspirated onset, the [y] -> [u] glide, and whether the sustain sounds like a voice or a reed",
    "there": "the voiced 'th' (a buzz under the hiss), the [eh] -> [er] glide, and the vowel's body",
    "iknow": "the [aI] glide, the [n] (a hum, the mouth closed), the [oU], and whether it sounds sung or buzzed",
    "onsets": "how each note starts: an [h], a soft start, a hard (glottal) start",
}


def main():
    args = sys.argv[1:]
    seed = int(args[args.index("--seed") + 1]) if "--seed" in args else 1
    out = args[args.index("--out") + 1] if "--out" in args else os.path.join(HERE, f"blind-{seed}")
    os.makedirs(out, exist_ok=True)
    lines = ["#!/bin/sh", f"# Blind audition sets, seed {seed} (python3 blind.py --seed {seed}). The answers are in KEY.md.",
             'set -e', 'ENTH="${ENTH:-enth}"', 'cd "$(dirname "$0")"']
    key = [f"# Key, seed {seed}", "", "Which patch is which letter in each set. Keep this away from the listener.", "",
           "| Set | Note | Letter | Patch |", "| --- | --- | --- | --- |"]
    for name, (note, members) in SETS.items():
        order = list(members)
        random.Random(f"{seed}:{name}").shuffle(order)
        d = os.path.join(out, name)
        os.makedirs(d, exist_ok=True)
        files = []
        for i, m in enumerate(order):
            letter = chr(ord("A") + i)
            p = json.load(open(os.path.join(HERE, "patches", f"{m}.patch.json")))
            p["meta"] = {"name": f"{name} {letter}", "description": f"Comparison set {name}, clip {letter}."}
            with open(os.path.join(d, f"{letter}.patch.json"), "w") as f:
                json.dump(p, f, indent=2)
                f.write("\n")
            files.append(f"{name}/{letter}.patch.json")
            key.append(f"| {name} | {note} | {letter} | `{m}` |")
        labels = ",".join(chr(ord("A") + i) for i in range(len(order)))
        perf = '--perf ../phrase.perf.json' if note == "phrase" else f"--note {note} --hold 1.5s --dur 3s"
        if note == "phrase":
            perf = f"--perf {os.path.relpath(os.path.join(HERE, 'phrase.perf.json'), out)}"
        lines.append(f"# {name}: listen for {LISTEN[name.split('-')[0]]}.")
        lines.append(f'"$ENTH" audition {" ".join(files)} --labels "{labels}" {perf} --concat --out clips/{name}')
    with open(os.path.join(out, "audition.sh"), "w") as f:
        f.write("\n".join(lines) + "\n")
    with open(os.path.join(out, "KEY.md"), "w") as f:
        f.write("\n".join(key) + "\n")
    print(f"{out}/audition.sh, {out}/KEY.md")


if __name__ == "__main__":
    main()
