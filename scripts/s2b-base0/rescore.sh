#!/usr/bin/env bash
# base0's records rescored with a later build (lane BAS, S2b, 2026-12-05). sound/1 moved on S2a targets between
# base0's build and main (the mask rules of F1b), so a baseline is rescored with the build of the arm it is compared
# with (lane EVB's finding and its `enth-datagen gr3 rescore`). Run from the root of a tree at the scoring commit:
#
#   rescore.sh [LIST...]     LIST: flash and/or quality (default both)
#
# Builds enth-datagen once, writes $BASE0_OUT/families-<commit>/<run>.families.jsonl for every finished run, then prints
# the families, the runs and the patches sidecars as a base64 tar.
set -eu
O=${BASE0_OUT:-/mnt/d/enth-rt/base0}
commit=$(git rev-parse --short=7 HEAD)
TOOL=$O/bin/enth-datagen-$commit
F=$O/families-$commit
mkdir -p "$F"
if [ ! -x "$TOOL" ]; then
    cargo build --release --locked --package enth-datagen --bin enth-datagen
    cp "$CARGO_TARGET_DIR/release/enth-datagen" "$TOOL.tmp" && mv "$TOOL.tmp" "$TOOL"
fi
st=0
for list in "${@:-flash quality}"; do
    for l in $list; do
        while read -r id; do
            [ -n "$id" ] || continue
            run=$O/runs/$id.jsonl
            tail -n 1 "$run" 2> /dev/null | grep -q '"record":"run_end"' || { echo "[rescore] $id: not finished, skipped"; st=3; continue; }
            if [ -s "$F/$id.families.jsonl" ] && [ -f "$F/$id.done" ]; then echo "[rescore] $id: done already"; continue; fi
            rm -f "$F/$id.families.jsonl"
            if "$TOOL" gr3 rescore --job "$O/jobs/$id.json" --runs "$run" --patches "$O/runs/$id.patches.jsonl" \
                --out "$F/$id.families.jsonl" --workers "${RESCORE_WORKERS:-8}" > "$F/$id.log" 2>&1; then
                touch "$F/$id.done"; echo "[rescore] $id: ok, $(wc -l < "$F/$id.families.jsonl") lines"
            else
                echo "[rescore] $id: FAILED"; tail -n 3 "$F/$id.log"; st=1
            fi
        done < "$O/jobs/$l.list"
    done
done
(cd "$O" && sha256sum "bin/enth-datagen-$commit" > "$F/TOOL.sha256")
cd "$O"
echo "-----BEGIN BASE0 TAR-----"
tar -czf - --exclude='runs/aborted' "families-$commit" runs jobs budgets.json SHA256SUMS BUILD.txt logs proposals/*.side.json | base64 -w 120
echo "-----END BASE0 TAR-----"
exit $st
