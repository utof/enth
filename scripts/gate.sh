#!/usr/bin/env bash
# enth merge gates. Judge them by the exit status and nothing else: 0 means every check passed.
#
#   scripts/gate.sh lane <worktree>   Fast, for a lane before it reports. In order: fmt; layers; workspace clippy
#                                     (-D warnings) with the default features and again with `--all-features`; CI's
#                                     cross-target clippy of enth-plugin and xtask for x86_64-pc-windows-gnu and
#                                     aarch64-apple-darwin, only when either is affected; wasm-check, only when a
#                                     core crate (L0-L5) is affected or the check or the layer file changed (both
#                                     decided by `cargo xtask affected --steps`, lane GTW); the tests, under
#                                     cargo-nextest (profile `gate`: a process per test, ten minutes at most per
#                                     test, no retries), of the crates the change touches plus every crate that
#                                     depends on them (`cargo xtask affected`, against the merge base with main;
#                                     ENTH_GATE_BASE=<rev> names another base), then `cargo test --doc` on those with
#                                     a library; when `enth-ui` or `enth-plugin` is among them, their test targets
#                                     whose code names a feature once more with `--all-features` (step
#                                     `test-features`, below). When the change
#                                     touches content/lessons/, also `cargo xtask lesson-check` (every pack) and
#                                     `lesson-check --cross --solve` on the packs it touches. When it touches the
#                                     ear generator, the ear files or `sound/1` (enth-music, the challenge crate's ear
#                                     files, tools/lesson/src/ear*), also `cargo xtask ear-check` (R4, lane ECK).
#                                     When `enth-plugin` is affected, also `cargo xtask validate` (the pinned
#                                     clap-validator on the debug bundle; lane VAL).
#   scripts/gate.sh full <worktree>   Everything, for the coordinator before a merge: the lane checks with the
#                                     whole workspace's tests and doctests (and cross-target, wasm-check and every
#                                     enth-ui and enth-plugin test target in `test-features`, always), plus
#                                     cargo-deny (bans, licenses, sources), golden,
#                                     host-render and validate on the default plugin (`cargo xtask host-render`,
#                                     `cargo xtask validate`; see xtask/src/plugin.rs for the default).
#   scripts/gate.sh preflight <worktree>
#                                     Not a gate: a lane's own check on its machine before it queues for the lane
#                                     gate (lane GTW, row 8 of the 2026-12-20 workflow report): fmt, the private-terms
#                                     check (`scripts/check-private-terms.sh`, with the list ENTH_PRIVATE_TERMS names;
#                                     without one, its generic rule only), clippy with the default and with all
#                                     features on the affected crates only, and nextest plus the doctests of the crates
#                                     the change touches and of those whose tests read a changed file, without their
#                                     dependants (`cargo xtask affected --touched`). fmt or clippy failures were 4 of
#                                     the 8 failed gate runs from 12-15 to 12-20, each costing a place in the remote
#                                     queue. Minutes on the laptop at 2 build jobs; ends with "PREFLIGHT PASSED".
#
# Every mode needs cargo-nextest (it stops at once without it) and, when enth-cli's tests run, a Lua 5.4 interpreter
# (ENTH_LUA names one, else lua5.4 on the PATH): ENTH_REQUIRE_LUA=1 makes the REAPER scripts' Lua tests fail rather
# than skip without one, as in CI. The cross-target step needs both standard libraries (`rustup target add`).
#
# Not part of any mode: `cargo xtask reaper-test` (headless REAPER under Xvfb, a local gate), `cargo xtask bench`
# (valgrind), `golden --wasm`, and the advisories check (it needs the network; CI runs it as an allowed failure).
# What a gate did not run is said out loud (lane TST, 2026-12-15): the last line names the checks the project promises
# for this change that this mode does not run (`cargo xtask affected --not-run lane|full`: `host-render` when the plugin,
# the test host, a golden case or a starter changed, in the lane gate; `reaper-test`, the only run of the shipped Lua
# scripts, when they, the REAPER harness or the plugin changed), as "GATE PASSED ... NOT RUN: ...". A Lua-only change
# selects `enth-cli` and `xtask` (they embed, test and load the scripts); their Lua runs only in enth-cli's
# tests/lua_scripts.rs (the scripts' own Lua tests) and in `reaper-test`.
#
# Features that are off by default (lane GFX, 2026-12-05). `ear` and `create` are off in the default build, and so are
# the measurement features (`rt-stats`, `editor-counts`, `ab-toggle`, `create-harness`) and enth-ui's `dev-window`; a
# default-features build compiles none of their code. So two steps use `--all-features`, which needs no list to keep
# up to date when a feature is added:
#   - `clippy-features`: the whole workspace, after the default-features `clippy` (which stays: it is the build that
#     ships, and only it sees the code and the unused items of a feature being off);
#   - `test-features`: in the lane gate, the test targets of `enth-ui` and `enth-plugin` (the only crates whose
#     features gate tests) whose own code names a feature, found by grep (`feature_targets`, lane GTW): the libraries
#     and today 17 of enth-ui's 41 test files; the full gate runs all of both crates' targets.
#     `dev-window` only builds the example (eframe); nothing opens a window, and no display variable is set here.
# Both reuse the default steps' target directory (the dependencies are already built).
#
# Rules this script keeps (P1a's gate lesson):
#   - `set -euo pipefail`, and no pipe whose first stage's status matters: every step's output goes to a log file
#     through a redirect, so `cmd | tail && echo ok` (which reports tail's status) cannot happen here;
#   - a failing step prints its last 60 lines and the script exits with that step's status, so the first failure
#     is the last thing on screen;
#   - "GATE PASSED" is printed last, and only when every step passed;
#   - every mode prints the commit it checked, with "+dirty" when the working tree differs from it.
#
# Builds run under a shared lock (`flock -s /tmp/enth-quiet.lock`): a timing measurement holds it exclusively and
# nothing builds while it runs. At most 3 build jobs (CARGO_BUILD_JOBS), warnings are errors (CARGO_BUILD_WARNINGS),
# and no display variable reaches any child. Logs: <worktree>/target/gate-logs/. Foreground only: a cold full gate
# takes several minutes, so give it a timeout above that (the first run in a fresh worktree is the slow one).
set -Eeuo pipefail

self=$(readlink -f -- "${BASH_SOURCE[0]}")
usage() {
  echo "usage: $0 lane|full|preflight <worktree>" >&2
  exit 2
}
mode=${1:-}
tree=${2:-}
case "$mode" in
  lane | full | preflight) ;;
  *) usage ;;
esac
[ -n "$tree" ] || usage
[ -d "$tree" ] || { echo "gate: $tree is not a directory" >&2; exit 2; }
root=$(cd "$tree" && git rev-parse --show-toplevel)
cd "$root"
[ -f xtask/layers.toml ] || { echo "gate: $root is not an enth worktree (no xtask/layers.toml)" >&2; exit 2; }

if [ -z "${ENTH_GATE_LOCKED:-}" ]; then
  export ENTH_GATE_LOCKED=1
  exec flock -s /tmp/enth-quiet.lock "$self" "$mode" "$root"
fi

export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3}
export CARGO_BUILD_WARNINGS=deny
export CARGO_TERM_COLOR=never
# nextest runs as many tests at once as the gate has build jobs (10 on the remote build machine, which shares its CPUs
# with another project's work; 2 or 3 on the laptop), unless told otherwise; retries stay the profile's 0 (a flaky test
# is a bug, .config/nextest.toml), whatever the environment says.
export NEXTEST_TEST_THREADS=${NEXTEST_TEST_THREADS:-${RUST_TEST_THREADS:-$CARGO_BUILD_JOBS}}
unset NEXTEST_RETRIES
# The REAPER scripts' Lua tests (enth-cli's tests/lua_scripts.rs) skip themselves without a Lua 5.4 interpreter unless
# ENTH_REQUIRE_LUA=1, as CI sets it. The remote build machine had none, so a broken script passed the lane gate there
# and failed only in CI (the eighth review, 2026-12-20): the gate requires one too, and checks for it before building.
export ENTH_REQUIRE_LUA=1
unset DISPLAY WAYLAND_DISPLAY

trap 'rc=$?; echo "GATE FAILED ($mode): the script itself failed at line $LINENO (exit $rc)" >&2' ERR

sha=$(git rev-parse --short=12 HEAD)
dirty=""
if [ -n "$(git status --porcelain)" ]; then dirty="+dirty"; fi
echo "gate $mode: $root @ $sha$dirty ($(git rev-parse --abbrev-ref HEAD))"

# The tests run under cargo-nextest (lane GTW): without it the gate stops here, in a second, and says what to install.
if ! nextest_version=$(cargo nextest --version 2>/dev/null); then
  echo "GATE FAILED ($mode): cargo-nextest is missing, and the gate's tests run under it: install it once with" \
    "\`cargo install --locked cargo-nextest\`, or its prebuilt binary (https://get.nexte.st; CI pins the version in" \
    ".github/workflows/ci.yml)" >&2
  exit 127
fi
echo "   ${nextest_version%%$'\n'*}, $NEXTEST_TEST_THREADS tests at a time"

logdir=$root/target/gate-logs
mkdir -p "$logdir"
count=0

# step <name> <command...>: run it with its output in a log; on failure show the log's tail and exit with its status.
step() {
  local name=$1
  shift
  count=$((count + 1))
  local log=$logdir/$mode-$count-$name.log
  local started=$SECONDS
  echo "== [$name] $*"
  if "$@" >"$log" 2>&1; then
    echo "   ok ($((SECONDS - started)) s)"
  else
    local rc=$?
    echo "   FAILED (exit $rc, $((SECONDS - started)) s); the last 60 lines of $log:"
    tail -n 60 "$log"
    echo "GATE FAILED ($mode): $name (exit $rc) @ $sha$dirty" >&2
    exit "$rc"
  fi
}

# test_step <name> <cargo nextest run arguments...>: the tests under nextest's `gate` profile (.config/nextest.toml: a
# process per test, ten minutes at most per test, no retries) as step <name>; then its summary line, and its junit.xml
# (each test's time) beside the step logs, where the remote runner fetches them. Doctests are not run by nextest: every
# caller runs `cargo test --doc` on the same crates.
test_step() {
  local name=$1
  # nextest keeps its store under the workspace's target/nextest whatever CARGO_TARGET_DIR says (checked: a run with
  # CARGO_TARGET_DIR elsewhere wrote <workspace>/target/nextest/<profile>/junit.xml).
  local junit=$root/target/nextest/gate/junit.xml
  shift
  rm -f "$junit"
  step "$name" cargo nextest run --locked --profile gate --no-tests=warn "$@"
  awk '/^ *Summary \[/ { sub(/^ +/, ""); s = $0 } END { print "   " (s == "" ? "(no nextest summary)" : s) }' \
    "$logdir/$mode-$count-$name.log"
  if [ -f "$junit" ]; then cp "$junit" "$logdir/$mode-$count-$name-junit.xml"; fi
}

# need_lua: the interpreter tests/lua_scripts.rs will pick (ENTH_LUA alone when it is set, else the first of lua5.4,
# lua54 and lua on the PATH whose `-v` says "Lua 5.4"), or stop now, before the build, with what to do. Called when
# enth-cli's tests will run.
need_lua() {
  local c out
  for c in ${ENTH_LUA:+"$ENTH_LUA"} lua5.4 lua54 lua; do
    if out=$("$c" -v 2>&1) && [[ $out == "Lua 5.4"* ]]; then
      echo "   Lua for enth-cli's REAPER script tests: $c (${out%%$'\n'*})"
      return 0
    fi
    if [ -n "${ENTH_LUA:-}" ]; then break; fi
  done
  echo "GATE FAILED ($mode): enth-cli's tests run the REAPER scripts' Lua tests, and the gate requires a Lua 5.4" \
    "interpreter (ENTH_REQUIRE_LUA=1): ${ENTH_LUA:+ENTH_LUA=$ENTH_LUA is not one; }install lua5.4 (apt-get install" \
    "lua5.4) or point ENTH_LUA at one, e.g. \`ENTH_LUA=/path/to/lua5.4 scripts/gate.sh $mode .\`" >&2
  exit 1
}

# feature_targets <crate dir>: the cargo target flags of the crate's tests whose own code names a feature (lane GTW,
# row 7 of the 2026-12-20 workflow report), one per line: `--lib` when src/ does (the plugin's `tests_ear` and
# `tests_create`, enth-ui's feature-gated modules), `--test <name>` for each tests/<name>.rs that does (a whole-file
# `#![cfg(feature = ...)]`, a `#[cfg(not(feature = ...))]` site, a `cfg!`), and `--tests` when a shared module under
# tests/ does. Found by grep for `feature = "`, so a new gated file is picked up with no list to keep. The other test
# targets compile the same code either way, and the `test` step ran them: `test-features` used to run all 46 enth-ui and
# enth-plugin test binaries again, the 116 s starters test included, to reach these. CI's editor-features job still runs
# every test of both crates with every feature on, after the merge.
feature_targets() {
  local dir=$1 file name
  if grep -rqE 'feature *= *"' "$dir/src"; then echo --lib; fi
  for file in "$dir"/tests/*.rs; do
    [ -e "$file" ] || continue
    if grep -qE 'feature *= *"' "$file"; then
      name=${file##*/}
      printf '%s\n' --test "${name%.rs}"
    fi
  done
  if grep -rqE --include='*.rs' 'feature *= *"' "$dir"/tests/*/ 2>/dev/null; then echo --tests; fi
}

# unique_flags <flag...>: cargo target flags (`--lib`, `--tests`, `--test <name>`) with each flag once, in order, one
# per line.
unique_flags() {
  local -A seen=()
  local key
  while [ "$#" -gt 0 ]; do
    if [ "$1" = --test ]; then key="--test $2"; else key=$1; fi
    if [ -z "${seen[$key]:-}" ]; then
      seen[$key]=1
      if [ "$1" = --test ]; then printf '%s\n' --test "$2"; else printf '%s\n' "$1"; fi
    fi
    if [ "$1" = --test ]; then shift 2; else shift; fi
  done
}

# The `test result:` lines of the last step's log, summed. Display only: the step's own status already decided.
test_totals() {
  awk '/^test result/ { p += $4; f += $6 } END { print "   tests passed:", p + 0, "failed:", f + 0 }' "$logdir/$mode-$count-${1:-test}.log"
}

base_args=()
if [ -n "${ENTH_GATE_BASE:-}" ]; then base_args=(--base "$ENTH_GATE_BASE"); fi

# `gate.sh preflight` (lane GTW, row 8; see the header): lint the affected crates, test the touched ones, and stop.
if [ "$mode" = preflight ]; then
  step fmt cargo fmt --all --check
  step private-terms env ENTH_CHECK_ROOT="$root" scripts/check-private-terms.sh
  affected=$(cargo xtask affected "${base_args[@]}")
  touched=$(cargo xtask affected "${base_args[@]}" --touched)
  if [ -z "$affected" ]; then
    echo "== no Rust crate is affected by this change: nothing to lint or test"
  else
    packages=()
    for name in $affected; do packages+=(-p "$name"); done
    echo "== crates to lint (the affected ones): $(paste -sd' ' <<<"$affected")"
    step clippy cargo clippy --locked --all-targets "${packages[@]}" -- -D warnings
    step clippy-features cargo clippy --locked --all-targets --all-features "${packages[@]}" -- -D warnings
    packages=()
    for name in $touched; do packages+=(-p "$name"); done
    echo "== crates to test (touched, or reading a changed file; the gate tests their dependants): $(paste -sd' ' <<<"$touched")"
    if grep -qx enth-cli <<<"$touched"; then need_lua; fi
    test_step test "${packages[@]}"
    doc_packages=()
    for name in $(cargo xtask affected "${base_args[@]}" --touched --libs); do doc_packages+=(-p "$name"); done
    if [ "${#doc_packages[@]}" -gt 0 ]; then
      step doctests cargo test --doc --locked "${doc_packages[@]}"
      test_totals doctests
    fi
  fi
  echo "PREFLIGHT PASSED @ $sha$dirty in $SECONDS s (not a gate: \`scripts/gate.sh lane\` adds layers, the whole" \
    "workspace's clippy, the cross-target and wasm checks when called for, the dependants' tests, test-features," \
    "validate and the content checks)"
  exit 0
fi

# Cheap checks first, so the first failure comes early.
step metadata cargo metadata --format-version 1 --locked
step fmt cargo fmt --all --check
step layers cargo xtask check-layers

# The lane gate's conditional steps (lane GTW): `cargo xtask affected --steps` prints the ones this change calls for
# as `<step>\t<why>`; the full gate runs them all.
lane_steps=""
if [ "$mode" = lane ]; then
  affected=$(cargo xtask affected "${base_args[@]}")
  lane_steps=$(cargo xtask affected "${base_args[@]}" --steps)
fi
# The standard libraries the cross-target step needs (`rustup target add`, once per machine): missing ones fail here, in
# seconds, rather than as a long "can't find crate for `std`" after the default clippy steps.
cross_targets=(x86_64-pc-windows-gnu aarch64-apple-darwin)
if [ "$mode" = full ] || awk -F'\t' '$1 == "cross-target" { f = 1 } END { exit !f }' <<<"$lane_steps"; then
  if command -v rustup >/dev/null 2>&1; then
    installed=$(rustup target list --installed)
    for target in "${cross_targets[@]}"; do
      if ! grep -qx "$target" <<<"$installed"; then
        echo "GATE FAILED ($mode): the cross-target clippy needs the standard library for $target: run \`rustup target add $target\` once on this machine" >&2
        exit 1
      fi
    done
  fi
fi
if [ "$mode" = full ] || grep -qx enth-cli <<<"${affected:-}"; then need_lua; fi
# calls_for <step> <why not>: true when this gate runs <step>, saying why it does or does not.
calls_for() {
  local why
  if [ "$mode" = full ]; then return 0; fi
  why=$(awk -F'\t' -v s="$1" '$1 == s { print $2; exit }' <<<"$lane_steps")
  if [ -n "$why" ]; then
    echo "== [$1] runs: $why"
    return 0
  fi
  echo "== [$1] skipped: $2"
  return 1
}

step clippy cargo clippy --workspace --all-targets --locked -- -D warnings
step clippy-features cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
# Lane GTW (row 4): CI's cross-target job, exactly as ci.yml runs it (type checking only, so no mingw or Apple SDK is
# needed). No gate ran it, and on 2026-12-19 main turned red twice on Windows-only dead code in the plugin that the lane
# gates had passed; on CI it fails after under a minute.
if calls_for cross-target "neither enth-plugin nor xtask is affected"; then
  for target in "${cross_targets[@]}"; do
    step "clippy-$target" cargo clippy -p enth-plugin -p xtask --all-targets --all-features --locked --target "$target" -- -D warnings
  done
fi
if calls_for wasm-check "no core crate (L0-L5) is affected, and neither the check nor xtask/layers.toml changed"; then
  step wasm-check cargo xtask wasm-check
fi

if [ "$mode" = lane ]; then
  if [ -z "$affected" ]; then
    echo "== [test] no Rust crate is affected by this change: nothing to test"
  else
    names=()
    packages=()
    for name in $affected; do
      names+=("$name")
      packages+=(-p "$name")
    done
    echo "== crates to test: ${names[*]}"
    test_step test "${packages[@]}"
    # The doctests of those with a library (nextest does not run doctests; cargo refuses `--doc` on a binary alone).
    doc_packages=()
    for name in $(cargo xtask affected "${base_args[@]}" --libs); do doc_packages+=(-p "$name"); done
    if [ "${#doc_packages[@]}" -gt 0 ]; then
      step doctests cargo test --doc --locked "${doc_packages[@]}"
      test_totals doctests
    fi
    # Lane GFX: the crates with feature-gated tests, of those affected, once more with every feature on; since lane GTW
    # only their targets whose code names a feature (`feature_targets`), as the `test` step ran the rest.
    # Cargo's target flags apply to every selected package (a `--test` runs in each package that has it) and nextest
    # takes each flag once, so the packages come first and their flags follow, each once.
    feature_packages=()
    feature_flags=()
    for name in "${names[@]}"; do
      case "$name" in
        enth-ui | enth-plugin)
          mapfile -t targets < <(feature_targets "crates/$name")
          if [ "${#targets[@]}" -gt 0 ]; then
            feature_packages+=(-p "$name")
            feature_flags+=("${targets[@]}")
          fi
          ;;
      esac
    done
    if [ "${#feature_packages[@]}" -gt 0 ]; then
      mapfile -t feature_flags < <(unique_flags "${feature_flags[@]}")
      test_step test-features --all-features "${feature_packages[@]}" "${feature_flags[@]}"
    fi
    # Lane VAL (2026-12-15): when `enth-plugin` is affected (a change to it, to `enth-session` or to anything they
    # build on), the pinned clap-validator on the debug bundle, as CI's `validate` job runs it. Lane PLG's change passed
    # this gate and failed the validator's three state-reproducibility tests in CI. The bundle reuses what the `test`
    # step built: measured on the remote build machine after a change to `enth-session`, the step took 3 s (2.2 s for the bundle); the first
    # run in a fresh target also downloads the pinned validator (1.5 MB).
    case " ${names[*]} " in
      *" enth-plugin "*) step validate cargo xtask validate ;;
    esac
  fi
  # R2 lane LCK: a change under content/lessons/ (against the same base as `affected`: committed, uncommitted and
  # untracked) runs `lesson-check`: the files and the playthrough of every pack, then `--cross --solve` on each pack
  # the change touches (docs/learn.md, "`lesson-check` and the authoring loop").
  lesson_base=${ENTH_GATE_BASE:-main}
  lesson_base=$(git merge-base HEAD "$lesson_base" 2>/dev/null || git merge-base HEAD origin/main)
  lesson_changes=$({ git diff --name-only "$lesson_base" -- content/lessons; git ls-files --others --exclude-standard -- content/lessons; } | sort -u)
  if [ -n "$lesson_changes" ]; then
    lesson_packs=()
    for pack in $(printf '%s\n' "$lesson_changes" | awk -F/ 'NF > 3 { print $3 }' | sort -u); do
      if [ -f "content/lessons/$pack/pack.toml" ]; then lesson_packs+=("$pack"); fi
    done
    step lesson-check cargo xtask lesson-check
    if [ "${#lesson_packs[@]}" -gt 0 ]; then
      step lesson-solve cargo xtask lesson-check --cross --solve "${lesson_packs[@]}"
    fi
  fi
  # R4 lane ECK: a change to the ear generator (`enth-music`), the ear files of the challenge crate, `sound/1` (which
  # measures every audibility), the drill player's staircase or the ear-check files runs `cargo xtask ear-check`
  # (docs/ear.md, "`ear-check` as built"): the golden digests, the leaks, the audibility and the staircases of the
  # shipped games. Same base and same changes (committed, uncommitted, untracked) as the lesson hook above.
  ear_paths=(crates/enth-music crates/enth-challenge/src/ear.rs crates/enth-challenge/src/ear crates/enth-challenge/src/v3.rs
    crates/enth-challenge/src/score/sound.rs crates/enth-challenge/src/calibrate.rs crates/enth-learn/src/drill.rs
    crates/enth-learn/src/drill tools/lesson/src/ear.rs tools/lesson/src/ear xtask/src/ear.rs)
  ear_changes=$({ git diff --name-only "$lesson_base" -- "${ear_paths[@]}"; git ls-files --others --exclude-standard -- "${ear_paths[@]}"; } | sort -u)
  if [ -n "$ear_changes" ]; then
    step ear-check cargo xtask ear-check
  fi
else
  step deny cargo deny --locked check bans licenses sources
  step golden cargo xtask golden
  test_step test --workspace
  step doctests cargo test --workspace --doc --locked
  test_totals doctests
  test_step test-features -p enth-ui -p enth-plugin --all-features
  step host-render cargo xtask host-render
  step validate cargo xtask validate
fi

# Lane TST: the promised checks this gate did not run, named in the last line.
not_run=$(cargo xtask affected "${base_args[@]}" --not-run "$mode") ||
  not_run=$'unknown\tthe change against main could not be worked out, so neither could the checks it calls for'
not_run_tail=""
if [ -n "$not_run" ]; then
  echo "== not run by this gate, though this change calls for them:"
  printf '%s\n' "$not_run" | sed 's/^/   /; s/\t/: /'
  not_run_tail="; NOT RUN: $(printf '%s\n' "$not_run" | cut -f1 | paste -sd, - | sed 's/,/, /g') (see above)"
fi
echo "GATE PASSED ($mode) @ $sha$dirty in $SECONDS s$not_run_tail"
