#!/usr/bin/env bash
# The S2b render night on the training machine (lane RND, 2026-12-05; docs/phase-s2b.md, the RND row and "The data").
# Run it from the root of an enth tree whose git history holds COMMIT, through the remote runner, so that the runner holds
# the machine's one job slot, writes the owner's CPU heartbeat and stops the run when the owner pauses:
#
#   render.sh all          build, the ds2 dev run, the ds2 train parts, the ds1 check, the ds1 parts, the inventory
#   render.sh build|dev|ds2|ds1check|ds1|inventory      one step
#
# Every step is safe to run again: a finished part (its `.VERIFIED` file) is skipped, and `gen` resumes a part from its
# finished shards, so after a pause (the runner's exit 78) the same command carries on from where it stopped.
# A file `$ET/data/RENDER-STOP` ends the run between parts (exit 0); nothing here creates, edits or deletes the pause
# switch.
#
# The order is amendment A5's: `ds2` first (the dev run, then the train parts, each holding the dev run out with
# `--holdout`), then `ds1` parts from seed 108 upward. Each part is checked as soon as it is written, beside the next
# part's render: `shards verify`, `exclude check` (`--against` the dev run for a ds2 train part), and for ds1 also
# `exclude screen` (EVD's screen against the S2b targets, which reports and fails nothing). A ds1 part is then cached
# to f16 as parts 101-107 are (`train cache`, ml/README.md) and its f32 copy deleted.
#
# Paths (everything under the training root ET, nothing outside it):
#   $ET/rnd/src-<sha>/                the tree at COMMIT (`git archive`): the build's source and the lists every part names
#   $ET/rnd/bin/enth-datagen-<sha7>   the release build, with its .sha256
#   $ET/rnd/logs/, $ET/rnd/records/   per-part logs; per-part records (stream, seed, kept, manifest SHA-256, seconds)
#   $ET/data/ds2/dev-s1, train-s<seed>          ds2 runs (shard format 2, f32 mel), each with <dir>.VERIFIED beside it
#   $ET/data/ds1/train-s<seed>-f16              ds1 parts (TR's f16 cache), each with <dir>.VERIFIED beside it
#   $ET/data/rnd-inventory.tsv                  part, stream, seed, candidates, kept, manifest SHA-256, path, seconds
set -uo pipefail

ET=${RND_ET:-${REAL_HOME:-$HOME}/utof/enth-train}
COMMIT=${RND_COMMIT:-e3d3b0d}
LAYOUT_PIN=${RND_LAYOUT_PIN:-fd05885e608e4736d84472c5381ac9b3d93c4061f96ec524611e25fa469e1e35}
W=${RND_WORKERS:-10}                 # render workers (the runner's job cap on that machine; F3J measured at 10)
SHARD=${RND_SHARD:-256}              # candidates a shard (ds1's parts and dev use 256)
PART=${RND_PART:-65536}              # candidates a part (ds1's parts are 65,536)
DEV_COUNT=${RND_DEV_COUNT:-10000}    # the ds2 dev run: about 9 k kept
DS2_TARGET=${RND_DS2_KEPT:-1000000}  # ds2 train: parts until this many are kept
DS2_BASE=${RND_DS2_SEED_BASE:-100}   # ds2 train part k has run seed BASE + k
DS2_MAX=${RND_DS2_MAX_PARTS:-20}
DS1_FIRST=${RND_DS1_FIRST:-108}      # ds1 parts from 108 upward
DS1_LAST=${RND_DS1_LAST:-117}        # at most ten
PY=${RND_PY:-$ET/venv/bin/python}    # numpy is all `train cache` needs
CHECK_THREADS=${RND_CHECK_THREADS:-2} # threads for a check that runs beside a render
MIN_FREE_GB=${RND_MIN_FREE_GB:-40}   # margin kept free on the data disk and on the Windows drive that holds it

R=$ET/rnd; D2=$ET/data/ds2; D1=$ET/data/ds1; STAGE=$D1/staging
LOGS=$R/logs; REC=$R/records; STOP=$ET/data/RENDER-STOP
JOBS=${RT_JOBS_DIR:-$(dirname "$ET")/jobs}
mkdir -p "$R/bin" "$LOGS" "$REC" "$D2" "$D1" "$STAGE"
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$R/target}
FULL=$(git rev-parse --verify "$COMMIT^{commit}" 2>/dev/null) || { echo "render: $COMMIT is not in this tree's history" >&2; exit 2; }
SHORT=${FULL:0:7}
SRC=$R/src-$FULL
BIN=$R/bin/enth-datagen-$SHORT
G=$SRC/content/gr3
S=$SRC/content/s2b-eval
DEV=$D2/dev-s1

say() { echo "[render $(date '+%F %T')] $*"; }
die() { say "FAILED: $1"; wait; exit "${2:-1}"; }   # wait: a check running beside us finishes and records first
now() { date +%s; }
json_get() { "$PY" -c 'import json,sys; m=json.load(open(sys.argv[1])); print(eval(sys.argv[2], {}, {"m": m}))' "$1" "$2"; }
sha() { sha256sum "$1" | cut -d' ' -f1; }
free_gb() { df -BG --output=avail "$1" 2>/dev/null | tail -1 | tr -dc 0-9; }

# Between parts: the owner's pause (the runner's watcher stops us within seconds anyway), the stop file, the disk.
gate() { # gate NEED_GB
    if [ -e "$JOBS/paused" ]; then say "the owner's pause switch is set: stopping here (resume with the same command after the owner resumes)"; exit 78; fi
    if [ -e "$STOP" ]; then say "$STOP exists: stopping between parts"; finish; exit 0; fi
    local need=$(( $1 + MIN_FREE_GB )) f c
    f=$(free_gb "$ET"); [ -n "$f" ] && [ "$f" -lt "$need" ] && die "the data disk has ${f} GB free, under ${need} GB: stopping before the next part" 3
    if mountpoint -q /mnt/c 2>/dev/null; then
        c=$(free_gb /mnt/c); [ -n "$c" ] && [ "$c" -lt "$need" ] && die "C: has ${c} GB free, under ${need} GB: stopping before the next part" 3
    fi
    return 0
}

# One record per part (JSON), the inventory is made from them.
record() { # record NAME STREAM SEED DIR MANIFEST VERIFY_LOG [CACHE_MANIFEST]
    local name=$1 stream=$2 seed=$3 dir=$4 man=$5 vlog=$6 cman=${7:-} secs=0 starts=0
    if [ -f "$REC/$name.seconds" ]; then   # "start EPOCH" when a gen starts, the seconds when it finishes
        secs=$(awk 'NF == 1 {s += $1} END {print s + 0}' "$REC/$name.seconds"); starts=$(grep -c '^start' "$REC/$name.seconds")
    fi
    "$PY" - "$REC/$name.json" "$name" "$stream" "$seed" "$dir" "$man" "$(sha "$man")" "$secs" "$vlog" "$FULL" "$(sha "$BIN")" \
        "$starts" "${cman:+$(sha "$cman")}" <<'P'
import json, sys
out, name, stream, seed, d, man, msha, secs, vlog, commit, binsha, starts, csha = sys.argv[1:14]
m = json.load(open(man))
rec = {"part": name, "stream": stream, "run_seed": int(seed), "candidates": m["count"], "kept": m["kept"],
       "shards": len(m["shards"]), "shard_size": m["shard_size"], "manifest_sha256": msha, "path": d,
       "render_seconds": round(float(secs), 1), "layout_sha256": m["layout"]["sha256"], "skips": m.get("skips"),
       "engine": m.get("engine"), "commit": commit, "enth_datagen_sha256": binsha,
       "gen_invocations": int(starts), "cache_manifest_sha256": csha,
       "checks": [l.strip() for l in open(vlog) if l.startswith(("ok:", "clean:", "screened", "targets with", "- "))]}
for k in ("strata", "sources"):
    if k in m: rec[k] = m[k]
json.dump(rec, open(out, "w"), indent=1)
P
}

# ---- 1. the build ----------------------------------------------------------------------------------------------------
build() {
    if [ -x "$BIN" ] && [ -f "$BIN.sha256" ] && [ "$(sha "$BIN")" = "$(cut -d' ' -f1 "$BIN.sha256")" ]; then
        say "build: $BIN exists (sha256 $(sha "$BIN"))"; return 0
    fi
    if [ ! -f "$SRC/COMMIT" ] || [ "$(cat "$SRC/COMMIT")" != "$FULL" ]; then
        say "build: the tree at $FULL into $SRC"
        rm -rf "$SRC.tmp" && mkdir -p "$SRC.tmp" && git archive "$FULL" | tar -x -C "$SRC.tmp" || die "git archive"
        echo "$FULL" > "$SRC.tmp/COMMIT"; rm -rf "$SRC"; mv "$SRC.tmp" "$SRC"
    fi
    local t0; t0=$(now)
    (cd "$SRC" && cargo build --release --locked --package enth-datagen --bin enth-datagen) || die "cargo build"
    cp "$CARGO_TARGET_DIR/release/enth-datagen" "$BIN.tmp" && mv "$BIN.tmp" "$BIN"
    sha256sum "$BIN" > "$BIN.sha256"
    say "build: $BIN in $(( $(now) - t0 )) s, sha256 $(sha "$BIN"); $(cd "$SRC" && rustc --version)"
}

# ---- 2. the ds2 dev run ----------------------------------------------------------------------------------------------
dev() {
    [ -f "$DEV.VERIFIED" ] && { say "dev: $DEV verified before ($(cat "$DEV.VERIFIED"))"; return 0; }
    if compgen -G "$D2/train-s*" > /dev/null; then
        die "dev: train parts exist but the dev run is not verified: a train part names its dev run, so nothing is remade here"
    fi
    gate 2
    say "dev: ds2 gen --count $DEV_COUNT --seed 1 --stream s2/dev -> $DEV"
    local t0; t0=$(now); echo "start $t0" >> "$REC/dev-s1.seconds"
    "$BIN" ds2 gen --count "$DEV_COUNT" --seed 1 --stream s2/dev --out "$DEV" --workers "$W" --shard-size "$SHARD" \
        --gr3 "$G" --s2b "$S" > "$LOGS/dev-s1.gen.log" 2>&1 || { tail -5 "$LOGS/dev-s1.gen.log"; die "dev gen"; }
    echo $(( $(now) - t0 )) >> "$REC/dev-s1.seconds"
    grep -E '^(wrote|manifest|computed)' "$LOGS/dev-s1.gen.log"
    local vlog=$LOGS/dev-s1.verify.log
    { "$BIN" shards verify "$DEV" && "$BIN" exclude check "$DEV" --gr3 "$G" --s2b "$S"; } > "$vlog" 2>&1 || { cat "$vlog"; die "dev verify"; }
    cat "$vlog"
    local lay; lay=$(json_get "$DEV/manifest.json" 'm["layout"]["sha256"]')
    [ "$lay" = "$LAYOUT_PIN" ] || die "dev: the manifest's layout is $lay, not the pinned $LAYOUT_PIN"
    record dev-s1 s2/dev 1 "$DEV" "$DEV/manifest.json" "$vlog"
    echo "$(date '+%F %T') manifest $(sha "$DEV/manifest.json") layout $lay" > "$DEV.VERIFIED"
    say "dev: verified; kept $(json_get "$DEV/manifest.json" 'm["kept"]'), layout $lay (the pin)"
}

# ---- 3. the ds2 train parts ------------------------------------------------------------------------------------------
check_ds2_part() { # NAME: runs beside the next render
    local name=$1 dir=$D2/$1 vlog=$LOGS/$1.verify.log seed=${1#train-s}
    if { "$BIN" shards verify "$dir" && RAYON_NUM_THREADS=$CHECK_THREADS "$BIN" exclude check "$dir" --gr3 "$G" --s2b "$S" --against "$DEV"; } > "$vlog" 2>&1; then
        record "$name" s2/train "$seed" "$dir" "$dir/manifest.json" "$vlog"
        echo "$(date '+%F %T') manifest $(sha "$dir/manifest.json")" > "$dir.VERIFIED"
        say "check $name: $(grep -E '^ok:' "$vlog" | cut -c1-120)"
    else
        touch "$dir.CHECK-FAILED"; say "check $name FAILED:"; tail -5 "$vlog"; return 1
    fi
}
kept_so_far() { # kept over the ds2 train parts whose gen finished
    local t=0 m
    for m in "$D2"/train-s*/manifest.json; do [ -f "$m" ] && t=$(( t + $(json_get "$m" 'm["kept"]') )); done
    echo $t
}
ds2() {
    [ -f "$DEV.VERIFIED" ] || die "ds2: the dev run is not verified"
    local k seed name dir t0 bg="" kept
    for k in $(seq 1 "$DS2_MAX"); do
        seed=$(( DS2_BASE + k )); name=train-s$seed; dir=$D2/$name
        compgen -G "$D2/*.CHECK-FAILED" > /dev/null && die "ds2: a part failed its check ($(ls "$D2"/*.CHECK-FAILED); logs in $LOGS)"
        if [ -f "$dir/manifest.json" ]; then
            [ -f "$dir.VERIFIED" ] && continue
            # gen finished before, the check did not: check now (in the background like any other)
        else
            kept=$(kept_so_far)
            if [ "$kept" -ge "$DS2_TARGET" ]; then say "ds2: $kept kept in the finished parts (target $DS2_TARGET)"; break; fi
            gate 8
            say "ds2: part $k, $name ($kept kept so far): ds2 gen --count $PART --seed $seed --stream s2/train --holdout dev-s1"
            t0=$(now); echo "start $t0" >> "$REC/$name.seconds"
            "$BIN" ds2 gen --count "$PART" --seed "$seed" --stream s2/train --out "$dir" --workers "$W" --shard-size "$SHARD" \
                --gr3 "$G" --s2b "$S" --holdout "$DEV" > "$LOGS/$name.gen.log" 2>&1 || { tail -5 "$LOGS/$name.gen.log"; die "ds2 gen $name"; }
            echo $(( $(now) - t0 )) >> "$REC/$name.seconds"
            grep -E '^(wrote|manifest|computed)' "$LOGS/$name.gen.log"
        fi
        if [ -n "$bg" ]; then wait "$bg" || die "ds2: a part failed its check"; fi
        check_ds2_part "$name" & bg=$!
    done
    if [ -n "$bg" ]; then wait "$bg" || die "ds2: a part failed its check"; fi
    for dir in "$D2"/train-s*; do
        [ -d "$dir" ] || continue
        [ -f "$dir.VERIFIED" ] || die "ds2: $(basename "$dir") is not verified"
    done
    kept=$(kept_so_far)
    [ "$kept" -ge "$DS2_TARGET" ] || die "ds2: only $kept kept after $DS2_MAX parts"
    say "ds2: done, $kept kept in $(ls -d "$D2"/train-s*/ | wc -l) parts, every part verified"
}

# ---- 4. does this build reproduce the stored ds1 bytes? (TRE's et-ds1-check: dev-s1 and part 101's first shards) -----
ds1check() {
    [ -f "$REC/ds1-check.ok" ] && { say "ds1check: passed before"; return 0; }
    [ -x "$ET/bin/et-ds1-check" ] || die "ds1check: $ET/bin/et-ds1-check is missing"
    gate 2
    say "ds1check: et-ds1-check rnd-$SHORT"
    "$ET/bin/et-ds1-check" "rnd-$SHORT" "$BIN" "$G" "$W" > "$LOGS/ds1-check.log" 2>&1; local rc=$?
    cat "$LOGS/ds1-check.log"
    [ $rc = 0 ] || die "ds1check: exit $rc: this build does not reproduce the stored ds1 bytes, so no ds1 part is rendered"
    cp "$ET/tmp/ds1-check-rnd-$SHORT/result.json" "$REC/ds1-check.json" 2>/dev/null
    rm -rf "$ET/tmp/ds1-check-rnd-$SHORT"
    date '+%F %T' > "$REC/ds1-check.ok"
}

# ---- 5. the ds1 parts ------------------------------------------------------------------------------------------------
post_ds1_part() { # SEED: verify the f32 run, screen it, cache it to f16, check the cache, delete the f32 copy
    local seed=$1 name=train-s$1 src=$STAGE/train-s$1 final=$D1/train-s$1-f16 vlog=$LOGS/train-s$1-ds1.verify.log
    {
        "$BIN" shards verify "$src" && RAYON_NUM_THREADS=$CHECK_THREADS "$BIN" exclude check "$src" --gr3 "$G" \
            && { echo "screen (EVD's S2b targets; reports, fails nothing):"; RAYON_NUM_THREADS=$CHECK_THREADS "$BIN" exclude screen "$src" --gr3 "$G" --s2b "$S"; }
    } > "$vlog" 2>&1 || { touch "$final.CHECK-FAILED"; say "check ds1 $name FAILED:"; tail -5 "$vlog"; return 1; }
    local msha; msha=$(sha "$src/manifest.json")
    cp "$src/manifest.json" "$REC/ds1-$name.f32-manifest.json"
    if [ ! -f "$final/manifest.json" ] || [ "$(json_get "$final/manifest.json" 'm["tr_cache"]["source_manifest_sha256"]')" != "$msha" ]; then
        rm -rf "$final.tmp" "$final"
        (cd "$SRC/ml" && PYTHONDONTWRITEBYTECODE=1 PYTHONNOUSERSITE=1 nice -n 5 "$PY" -m enth_ml.train cache "$src" "$final.tmp" --workers 3) >> "$vlog" 2>&1 \
            || { touch "$final.CHECK-FAILED"; say "cache ds1 $name FAILED:"; tail -5 "$vlog"; return 1; }
        mv "$final.tmp" "$final"
    fi
    # the cache must be the verified run: its source manifest, every kept shard, the same count
    local ok
    ok=$("$PY" - "$final" "$src/manifest.json" "$msha" <<'P'
import json, pathlib, sys
final, src_man, msha = pathlib.Path(sys.argv[1]), sys.argv[2], sys.argv[3]
c = json.load(open(final / "manifest.json")); s = json.load(open(src_man))
want = [x for x in s["shards"] if int(x["kept"]) > 0]
files = [x["file"] for x in c["shards"] if int(x["kept"]) > 0]
print("ok" if c["tr_cache"]["source_manifest_sha256"] == msha and c["kept"] == s["kept"] and len(files) == len(want)
      and all((final / f).is_file() for f in files) else "mismatch")
P
)
    [ "$ok" = ok ] || { touch "$final.CHECK-FAILED"; say "cache ds1 $name does not match its run"; return 1; }
    record "ds1-$name" r3/train "$seed" "$final" "$src/manifest.json" "$vlog" "$final/manifest.json"
    echo "$(date '+%F %T') f32 manifest $msha; f16 cache manifest $(sha "$final/manifest.json")" > "$final.VERIFIED"
    rm -rf "$src"
    say "check ds1 $name: $(grep -E '^ok:' "$vlog" | cut -c1-110); cached to f16 ($(du -sh "$final" | cut -f1))"
}
ds1() {
    [ -f "$REC/ds1-check.ok" ] || die "ds1: run ds1check first"
    # A5: no ds1 part before the ds2 parts are all done and verified
    [ -f "$DEV.VERIFIED" ] && [ "$(kept_so_far)" -ge "$DS2_TARGET" ] || die "ds1: ds2 is not finished (A5: ds2 renders first)"
    local d; for d in "$D2"/train-s*/; do [ -f "${d%/}.VERIFIED" ] || die "ds1: $(basename "$d") is not verified (A5: ds2 first)"; done
    local seed src final t0 bg=""
    for seed in $(seq "$DS1_FIRST" "$DS1_LAST"); do
        src=$STAGE/train-s$seed; final=$D1/train-s$seed-f16
        compgen -G "$D1/*.CHECK-FAILED" > /dev/null && die "ds1: a part failed its check ($(ls "$D1"/*.CHECK-FAILED); logs in $LOGS)"
        [ -f "$final.VERIFIED" ] && continue
        if [ ! -f "$src/manifest.json" ]; then
            gate 12
            say "ds1: part train-s$seed: ds1 gen --count $PART --seed $seed --stream r3/train"
            t0=$(now); echo "start $t0" >> "$REC/ds1-train-s$seed.seconds"
            "$BIN" ds1 gen --count "$PART" --seed "$seed" --stream r3/train --out "$src" --workers "$W" --shard-size "$SHARD" \
                --gr3 "$G" > "$LOGS/train-s$seed-ds1.gen.log" 2>&1 || { tail -5 "$LOGS/train-s$seed-ds1.gen.log"; die "ds1 gen train-s$seed"; }
            echo $(( $(now) - t0 )) >> "$REC/ds1-train-s$seed.seconds"
            grep -E '^(wrote|manifest|computed)' "$LOGS/train-s$seed-ds1.gen.log"
        fi
        if [ -n "$bg" ]; then wait "$bg" || die "ds1: a part's check failed"; fi
        post_ds1_part "$seed" & bg=$!
    done
    if [ -n "$bg" ]; then wait "$bg" || die "ds1: a part's check failed"; fi
    say "ds1: done, $(ls -d "$D1"/train-s*-f16.VERIFIED 2>/dev/null | wc -l) parts verified"
}

# ---- 6. the inventory ------------------------------------------------------------------------------------------------
inventory() {
    "$PY" - "$REC" "$ET/data/rnd-inventory" <<'P'
import glob, json, sys
rec, out = sys.argv[1], sys.argv[2]
rows = [json.load(open(p)) for p in sorted(glob.glob(rec + "/*.json")) if not p.endswith(("ds1-check.json", "f32-manifest.json"))]
order = lambda r: (0 if r["stream"] == "s2/dev" else 1 if r["stream"] == "s2/train" else 2, r["run_seed"])
rows.sort(key=order)
cols = ["part", "stream", "run_seed", "candidates", "kept", "manifest_sha256", "path", "render_seconds", "gen_invocations", "cache_manifest_sha256"]
with open(out + ".tsv", "w") as f:
    f.write("\t".join(cols) + "\n")
    for r in rows:
        f.write("\t".join(str(r.get(c, "")) for c in cols) + "\n")
json.dump(rows, open(out + ".json", "w"), indent=1)
tot = {}
for r in rows:
    t = tot.setdefault(r["stream"], [0, 0, 0, 0.0]); t[0] += 1; t[1] += r["candidates"]; t[2] += r["kept"]; t[3] += r["render_seconds"]
print("\t".join(cols))
for r in rows:
    print("\t".join(str(r.get(c, "")) for c in cols))
for s, (n, c, k, secs) in tot.items():
    print(f"total {s}: {n} parts, {c} candidates, {k} kept, {secs / 3600:.2f} h of render, "
          f"{c / secs if secs else 0:.1f} candidates/s, {k / secs if secs else 0:.1f} kept/s")
P
    du -sh "$D2" "$D1" 2>/dev/null
    df -h "$ET" | tail -1
    mountpoint -q /mnt/c 2>/dev/null && echo "C: free $(free_gb /mnt/c) GB"
    return 0
}
finish() { inventory; }

say "render.sh $* at $(git rev-parse --short HEAD) (renders $FULL); ET $ET; workers $W; $(nproc) threads; load $(cut -d' ' -f1-3 /proc/loadavg)"
say "disk: data $(free_gb "$ET") GB free$(mountpoint -q /mnt/c 2>/dev/null && echo ", C: $(free_gb /mnt/c) GB free"); in $ET/data: $(ls "$ET/data" 2>/dev/null | tr '\n' ' ')"
case ${1:-all} in
    all) build && dev && ds2 && ds1check && ds1 && inventory ;;
    build | dev | ds2 | ds1check | ds1 | inventory) "$1" ;;
    *) sed -n '2,10p' "$0"; exit 2 ;;
esac
