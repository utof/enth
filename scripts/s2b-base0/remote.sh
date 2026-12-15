#!/usr/bin/env bash
# base0 on the training machine, through the remote runner (lane BAS, S2b, 2026-12-05). Run from the root of a tree
# at base0's commit that also holds content/s2b-eval/ and base0-in/ (these scripts, the model, the GR3 dev presets'
# frozen bytes):
#
#   remote.sh build              build enth-datagen once and freeze the binary; rebuild the v1 bank and check its SHA-256
#   remote.sh flash [MAX_S]      the flash tier with the gate's seeds (219 runs), then the budgets and the quality jobs
#   remote.sh quality [MAX_S]    the next slice of Q48 at the 15-minute budget
#   remote.sh fetch              print the records as a base64 tar (the runner's log carries them home)
#
# Everything is kept under $BASE0_OUT (default $HOME/utof/enth-train/base0; set it to keep the runs elsewhere).
set -eu
O=${BASE0_OUT:-$HOME/utof/enth-train/base0}
COMMIT=fb2ce13
BANK_SHA=66d5f3808b5b9d6f14a28c049bee6ef65555a840f13e8f0ac58ae9c5e351a72c
MODEL_SHA=01ad8d68b7bdbdfc7ac89be6f0c35d77c71a4f5b01f0b90b774f357894d00bc0
TOOL=$O/bin/enth-datagen-$COMMIT
BANK=$O/bank/enth-bank-v1.bin
MODEL=$O/model/enth-model-propose-v0-b.bin
SRC=$O/src
IN=$SRC/base0-in
mkdir -p "$O/bin" "$O/bank" "$O/model"

build() {
    head=$(git rev-parse --short=7 HEAD)
    [ "$head" = "$COMMIT" ] || { echo "HEAD is $head, not $COMMIT"; exit 1; }
    if [ ! -x "$TOOL" ]; then
        cargo build --release --locked --package enth-datagen --bin enth-datagen
        cp "$CARGO_TARGET_DIR/release/enth-datagen" "$TOOL.tmp" && mv "$TOOL.tmp" "$TOOL"
    fi
    # The targets and the inputs, frozen beside the runs (the runner's source copy is rewritten by every later run).
    rm -rf "$SRC.tmp" && mkdir -p "$SRC.tmp/content" && cp -r content/s2b-eval content/gr3 "$SRC.tmp/content/" \
        && cp -r base0-in "$SRC.tmp/" && rm -rf "$SRC" && mv "$SRC.tmp" "$SRC"
    cp "$IN/model/enth-model-propose-v0-b.bin" "$MODEL"
    echo "$MODEL_SHA  $MODEL" | sha256sum -c -
    if [ ! -f "$BANK" ]; then
        t0=$SECONDS
        "$TOOL" bank --out "$O/bank/build/enth-bank-v1.bin" --threads "${BANK_THREADS:-10}"
        echo "[base0] bank built in $((SECONDS - t0)) s"
        got=$(sha256sum "$O/bank/build/enth-bank-v1.bin" | cut -d' ' -f1)
        echo "[base0] bank sha256 $got"
        [ "$got" = "$BANK_SHA" ] || { echo "[base0] BANK MISMATCH: expected $BANK_SHA"; exit 4; }
        cp "$O/bank/build/"* "$O/bank/"
    fi
    (cd "$O" && sha256sum bank/enth-bank-v1.bin bank/*.json model/*.bin "bin/enth-datagen-$COMMIT" > SHA256SUMS && cat SHA256SUMS)
    { echo "commit $COMMIT"; git rev-parse HEAD; rustc --version; date -u +%FT%TZ; uname -srm; grep -m1 'model name' /proc/cpuinfo; nproc; } > "$O/BUILD.txt"
    cat "$O/BUILD.txt"
}

case ${1:-} in
build)
    build
    ;;
flash)
    [ -x "$TOOL" ] && [ -f "$BANK" ] || build
    python3 "$IN/mk_jobs.py" flash --src "$SRC" --gr3-frozen "$IN/gr3-dev-frozen" --bank "$BANK" --out "$O" --workers "${FLASH_WORKERS:-8}"
    bash "$IN/run.sh" "$O" "$TOOL" "$MODEL" flash "${2:-1000000}"
    python3 "$IN/mk_jobs.py" budgets --out "$O" --machine "$(grep -m1 'model name' /proc/cpuinfo | cut -d: -f2 | xargs), ${FLASH_WORKERS:-8} workers"
    [ -f "$O/jobs/quality.list" ] || python3 "$IN/mk_jobs.py" quality --src "$SRC" --gr3-frozen "$IN/gr3-dev-frozen" --bank "$BANK" --out "$O" --workers "${QUALITY_WORKERS:-10}" --chunk "${QUALITY_CHUNK:-4}"
    ;;
quality)
    bash "$IN/run.sh" "$O" "$TOOL" "$MODEL" quality "${2:-1000000}"
    ;;
fetch)
    cd "$O"
    echo "-----BEGIN BASE0 TAR-----"
    tar -czf - --exclude='runs/aborted' --exclude='*.patches.jsonl' SHA256SUMS BUILD.txt bank/*.json budgets.json jobs runs logs proposals/*.side.json 2>/dev/null | base64 -w 120
    echo "-----END BASE0 TAR-----"
    ;;
*)
    echo "usage: remote.sh build | flash [MAX_S] | quality [MAX_S] | fetch"
    exit 2
    ;;
esac
