#!/usr/bin/env bash
# Keep private names out of the public tree (lane SCRUB, 2026-12-15).
#
#   scripts/check-private-terms.sh              check every tracked file's content and path
#   scripts/check-private-terms.sh --self-test  prove the check on a throw-away git repository
#
# The term list is a local, untracked file: the path in ENTH_PRIVATE_TERMS, else _local/private-terms.txt at the
# repository root. One term per line; a line starting with `sub:` matches as a substring, any other line as a whole
# word; matching is case-insensitive; blank lines and lines starting with `#` are ignored. With no list the term
# check is skipped (one line says so) and the script still runs the generic rule below, so CI and other machines
# are unaffected unless a tracked file breaks the generic rule.
#
# Generic rule (needs no list): no tracked file holds a home path of the form /home/<name>/ or C:\Users\<name>
# unless <name> is one of the invented names the tests use (ALLOWED_NAMES below).
#
# On a match the script exits 1 and prints only `path:line` and the LINE NUMBER of the term in the list ("term 7"),
# never the term or the matching text; a file whose path matches is printed as `path:0`. Run it before every merge.
# ENTH_CHECK_ROOT overrides the repository root (the self-test uses it).
set -u

ALLOWED_NAMES="u ana alex someone x me alice USERNAME"

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
SELF="$here/$(basename "${BASH_SOURCE[0]}")"

check() {
    local root=${ENTH_CHECK_ROOT:-$(cd "$here/.." && pwd)}
    cd "$root" || { echo "check-private-terms: cannot enter $root"; return 2; }
    local fail=0 list=${ENTH_PRIVATE_TERMS:-$root/_local/private-terms.txt}

    if [ -f "$list" ]; then
        local n=0 term pat flag
        while IFS= read -r term || [ -n "$term" ]; do
            n=$((n + 1))
            term=${term%$'\r'}
            case "$term" in '' | '#'*) continue ;; esac
            if [ "${term#sub:}" != "$term" ]; then pat=${term#sub:}; flag=""; else pat=$term; flag="-w"; fi
            [ -n "$pat" ] || continue
            # content: path:line only (the pipe drops the matching text)
            while IFS= read -r hit; do
                echo "$hit: term $n"; fail=1
            done < <(git grep -n -a -i -F $flag -e "$pat" 2>/dev/null | cut -d: -f1,2 | sort -u)
            # path
            while IFS= read -r p; do
                echo "$p:0: term $n (file name)"; fail=1
            done < <(git ls-files | grep -i -F $flag -e "$pat" 2>/dev/null)
        done < "$list"
    else
        echo "check-private-terms: no term list ($list), term check skipped"
    fi

    # generic rule: home paths with a real account name
    local allow=" $ALLOWED_NAMES " line name
    while IFS= read -r line; do
        # line is path:lineno:match; judge the name, print only path:lineno
        name=${line#*:}; name=${name#*:}
        name=${name#/home/}
        case "$name" in
            [A-Za-z]:*) name=${name##*[Uu]sers}; name=${name##*[\\]} ;;
            *) name=${name%%/*} ;;
        esac
        case "$allow" in *" $name "*) continue ;; esac
        echo "${line%:*}: home path with an account name (generic rule)"; fail=1
    done < <(git grep -n -a -o -E '/home/[A-Za-z0-9_.-]+/|[A-Za-z]:\\+[Uu]sers\\+[A-Za-z0-9_.-]+' 2>/dev/null)

    if [ "$fail" -ne 0 ]; then
        echo "check-private-terms: FAILED (line numbers refer to the term list; fix the files, not the list)"
        return 1
    fi
    echo "check-private-terms: ok"
}

self_test() {
    local out rc ok=0
    d=$(mktemp -d) || exit 2
    trap 'rm -rf "$d"' EXIT
    git init -q "$d/repo" && cd "$d/repo" || exit 2
    git config user.email t@example.invalid && git config user.name t
    mkdir _local
    printf '# a comment\n\nzzqterm\nsub:qqsub\n' > "$d/list.txt"
    printf 'a clean line\nthe word zzqtermination is not the term\n' > clean.txt
    git add -A >/dev/null && git commit -qm base

    run() { ENTH_CHECK_ROOT="$d/repo" ENTH_PRIVATE_TERMS="${1:-$d/list.txt}" bash "$SELF" 2>&1; }
    expect() { # name, expected rc, got rc
        if [ "$2" = "$3" ]; then echo "  ok   $1"; else echo "  FAIL $1 (wanted exit $2, got $3)"; ok=1; fi
    }

    echo "self-test:"
    out=$(run); rc=$?; expect "a clean tree passes" 0 $rc
    printf 'x\nhas ZZQTerm here\n' > dirty.txt; git add dirty.txt
    out=$(run); rc=$?; expect "a whole-word match fails" 1 $rc
    case "$out" in *"dirty.txt:2: term 3"*) echo "  ok   it names path:line and the term's line number" ;; *) echo "  FAIL wrong report: $out"; ok=1 ;; esac
    case "$out" in *[Zz][Zz][Qq]*) echo "  FAIL the output contains the term"; ok=1 ;; *) echo "  ok   the output never contains the term" ;; esac
    git rm -qf dirty.txt
    printf 'has aaQQSUBbb inside\n' > sub.txt; git add sub.txt
    out=$(run); rc=$?; expect "a sub: term matches inside a word" 1 $rc
    git rm -qf sub.txt
    printf 'x\n' > "pre-zzqterm-name.txt"; git add -A
    out=$(run); rc=$?; expect "a file name that is the term fails" 1 $rc
    case "$out" in *"pre-zzqterm-name.txt:0: term 3 (file name)"*) echo "  ok   it prints the path (the file's own name) and the term's number" ;; *) echo "  FAIL wrong path report: $out"; ok=1 ;; esac
    git rm -qf pre-zzqterm-name.txt
    out=$(run "$d/none.txt"); rc=$?; expect "a missing list skips" 0 $rc
    case "$out" in *skipped*) echo "  ok   and says so in one line" ;; *) echo "  FAIL no skip message"; ok=1 ;; esac
    printf 'see /home/%s/work\n' "someone" > ok-home.txt; git add ok-home.txt
    out=$(run "$d/none.txt"); rc=$?; expect "an invented home name is allowed" 0 $rc
    git rm -qf ok-home.txt
    printf 'see /home/%s/work\n' "zzrealperson" > home.txt; git add home.txt
    out=$(run "$d/none.txt"); rc=$?; expect "a real-looking home path fails with no list" 1 $rc
    case "$out" in *zzrealperson*) echo "  FAIL the output contains the account name"; ok=1 ;; *) echo "  ok   without printing the name" ;; esac
    cd / && return $ok
}

case "${1:-}" in
    --self-test) self_test; exit $? ;;
    -h | --help) sed -n '2,19p' "$SELF"; exit 0 ;;
    '') check; exit $? ;;
    *) echo "usage: $0 [--self-test]"; exit 2 ;;
esac
