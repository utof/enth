#!/usr/bin/env bash
# base0's runner (lane BAS, S2b, 2026-12-05): runs the jobs of a list one after another with a frozen enth-datagen,
# skips a job whose run file already ends with `run_end`, and stops between jobs once MAX_S seconds have passed, so a
# long tier is run in slices of a few hours. A job that was cut short (no `run_end`) is moved to runs/aborted/ and run
# again from its first target: a render-mode run is the same on any machine at any load.
#
#   run.sh OUT TOOL MODEL LIST [MAX_S]
#
# OUT    the folder mk_jobs.py wrote (jobs/, runs/, proposals/)
# TOOL   the frozen enth-datagen binary
# MODEL  enth-model-propose-v0-b.bin
# LIST   flash or quality (jobs/<LIST>.list)
# Exit 0: every job of the list is done. Exit 3: the time limit came first; run it again. Other: a job failed.
set -u
out=$1 tool=$2 model=$3 list=$4 max_s=${5:-1000000}
mkdir -p "$out/runs/aborted" "$out/proposals" "$out/logs"
left=0
while read -r id; do
    [ -n "$id" ] || continue
    run="$out/runs/$id.jsonl"
    if [ -f "$run" ] && tail -n 1 "$run" | grep -q '"record":"run_end"'; then
        echo "[base0] $id: done already"
        continue
    fi
    if [ "$SECONDS" -ge "$max_s" ]; then
        left=$((left + 1))
        continue
    fi
    stamp=$(date -u +%Y%m%dT%H%M%SZ)
    for f in "$run" "$out/runs/$id.patches.jsonl"; do
        [ -f "$f" ] && mv "$f" "$out/runs/aborted/$(basename "$f").$stamp"
    done
    echo "[base0] $id: start $(date -u +%FT%TZ)"
    "$tool" gr3 proposals --job "$out/jobs/$id.json" --model "$model" --out "$out/proposals/$id.json" \
        --side "$out/proposals/$id.side.json" 2> "$out/logs/$id.proposals.log" || { echo "[base0] $id: proposals failed"; tail -n 5 "$out/logs/$id.proposals.log"; exit 1; }
    "$tool" gr3 run --job "$out/jobs/$id.json" > "$out/logs/$id.log" 2>&1
    status=$?
    tail -n 2 "$out/logs/$id.log"
    echo "[base0] $id: exit $status at $(date -u +%FT%TZ), ${SECONDS}s into this slice"
    [ "$status" -eq 0 ] || exit "$status"
done < "$out/jobs/$list.list"
if [ "$left" -gt 0 ]; then
    echo "[base0] $list: $left job(s) left after ${SECONDS}s; run again"
    exit 3
fi
echo "[base0] $list: all done"
