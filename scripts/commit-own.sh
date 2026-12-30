#!/usr/bin/env bash
# Safe commits for parallel work (M3: docs/m3/plan.md section 8, M3-D18; M4: docs/m4/plan.md section 9, M4-D5;
# M5: docs/m5/plan.md section 9, M5-D6; M6: docs/m6/plan.md section 9, M6-D22, M6-D28).
#
#   scripts/commit-own.sh -s <stage> -m <message-file> [--dry-run] [--patch <file.patch>]... [-- <path>...]
#   scripts/commit-own.sh --check-owners [table]
#
# Only <path>... (including deletions) goes into the commit; the content of the main index and the hunks of other stages
# in the working tree are not touched. For a shared file that also has uncommitted hunks of other stages (`mod` lines in
# lib.rs, ID rows in docs/stubs.md, Cargo.lock), use --patch: the patch (`git diff` format, only the hunks of the stage)
# is applied to the temporary index with `git apply --cached`, the working tree file is not read. The paths in the patch
# are checked for ownership too; hunks of other stages stay uncommitted in the working tree. The commit is built from
# the latest HEAD in a temporary index, then HEAD is advanced with compare-and-swap
# (`git update-ref <ref> <new> <old>`). If HEAD moves in between, steps 2-8 are repeated automatically.
#
# The rights of a stage are read from the ownership table in commit OLD (HEAD), not from the working tree (review G0
# R0B-10): rows that are not committed yet give no rights to anyone. The only exception: a commit that changes the table
# itself, by ORCH or S1 when they do own the table according to HEAD (or the table does not exist at HEAD yet), is
# judged with the content of the table in TREE.
#
# Steps (docs/m3/plan.md section 8, inherited by docs/m4/plan.md, docs/m5/plan.md, and docs/m6/plan.md section 9):
#  1. flock .git/karat-commit.lock (wait <= 120 seconds), then the shared lock target/locks/ci-full.lock (without
#     waiting; see "Commit freeze" below)
#  2. OLD=HEAD, REF=symbolic-ref HEAD
#  3. temporary index: git read-tree OLD
#  4. git add -A -- <path>...            (only the paths named); git apply --cached <patch>...
#  5. TREE=git write-tree
#  6. the changed paths (diff-tree OLD TREE) must be a subset of <path>... and a subset of the stage's ownership (the
#     active table in OLD, or in TREE for the exception above); if the active table itself changes too, its content in
#     TREE must pass --check-owners
#  7. NEW=git commit-tree TREE -p OLD -F <message-file>
#  8. check ci-full.lock once more, then git update-ref -m commit-own REF NEW OLD  (CAS; failed -> repeat from 2)
#  9. git reset -q -- <path>...          (align the main index only for those paths)
# 10. git show --stat NEW
#
# Commit freeze (M6-D28; contract in docs/m6/interfaces.md section 13): `scripts/ci.sh full` holds an exclusive `flock`
# on target/locks/ci-full.lock during the run. This script takes a shared lock on that file without waiting and holds it
# until it ends. If the exclusive lock is held, the commit is rejected with code 4 and nothing changes; repeat it after
# the run ends. A lock file that exists but is not held blocks nothing. --dry-run and --check-owners make no commit, so
# they do not check this lock.
#
# Exit codes: 0 success, 1 rejected, 2 wrong usage, 4 `ci.sh full` is running.
#
# --check-owners [table] (default: the active table) checks an ownership table with `#@` directives (M6 format, the
# opening of docs/m6/owners.tsv) against `git ls-files` (docs/m6/plan.md section 3.2 S1):
#   - every pattern matches at least one file, or its note is marked `(baru)` (new);
#   - the patterns of two concurrent stages (lanes A and B of one wave, `#@lajur`; plus every pair in one `#@serentak`
#     line, also when they are in the same lane) do not overlap, unless at least one of the two rows has a `hunk` note.
#     A pattern that contains the name of its own stage (`m6sNN_`) is exempt;
#   - every stage S<n> is named exactly once in `#@lajur` or `#@sendiri`; `#@serentak` only names stages that are in
#     `#@lajur`; canonical stage names; no braces, duplicate rows, or rows without TAB (the table reader silently
#     ignores such rows).
# This check reads the files in the working tree, so that edits can be checked before they are committed.
#
# Environment variables:
#   COMMIT_OWN_LOCK_TIMEOUT  seconds to wait for the lock (default 120)
#   COMMIT_OWN_RETRIES       number of retries if HEAD moves (default 20)
#   COMMIT_OWN_OWNERS        path of the ownership table (default <repo>/docs/m6/owners.tsv since S1 M6, M6-D22; old
#                            tables: COMMIT_OWN_OWNERS=docs/m5/owners.tsv, docs/m4/owners.tsv, or docs/m3/owners.tsv).
#                            A relative path is read from the repo root. The table must be in the repo and committed.
#   COMMIT_OWN_TEST_DELAY    (tests only) pause in seconds between write-tree and update-ref
#
# The stage name (-s) is normalised before it is matched with the first column of the table:
#   S<n>[a|b]  n = 1..99, a leading zero is allowed, suffix a/b: S01 -> S1, S07A -> S7a, S11B -> S11b (the M6 plan uses
#              S1..S22 with S7a/S7b, S11a/S11b, S22a/S22b; M5 S1..S26 and S3b; M4 S1..S18 with S5a/S5b/S6a/S6b;
#              M3 up to S24)
#   B0         baseline bench measurement (M4-D15; the M5 table has no B0 rows)
#   G<n>       integration gate n = 1..9 (G01 -> G1; M6 uses G1..G4, M5 G1..G5)
#   G<n>-fix   gate fix agent (M4-D20): the G<n> rows plus the G<n>-fix rows if there are any. After the gate is
#              closed the G<n> rows are removed from the table; G<n>-fix then only uses its own rows (one G<n>-fix row
#              is enough, `!` exclusions included), and G<n> itself is rejected because it has no rows
#   G<n>-fix-<letter>  a second gate fix agent that runs in parallel with G<n>-fix (e.g. G3-fix-h for the
#              harness/CI, ORCH decision after G3): its own rows plus the G<n> rows if there are any, never the
#              G<n>-fix rows (the `!` exclusions of G<n>-fix exclude exactly the paths of this stage). G03-FIX-H ->
#              G3-fix-h; M5 provides this name for parallel fix agents such as G2-fix-c (O4, M5-D6)
#   ORCH       orchestrator
# A stage without rows of its own in the table is rejected (the `*` rows alone are not enough). A pattern that starts
# with `!` in the table excludes a path from the ownership of that stage and wins over the positive patterns of that
# stage and over the `*` rows.
set -euo pipefail

usage() {
    cat >&2 <<'EOF'
Usage: scripts/commit-own.sh -s <stage> -m <message-file> [--dry-run] [--patch FILE]... [-- <path>...]
       scripts/commit-own.sh --check-owners [TABLE]
  -s STAGE      S1..S22 (a leading zero is allowed: S01; suffix a/b: S7a, S11b, S22a), B0, gate G1..G9, G<n>-fix,
                G<n>-fix-<letter> (e.g. G2-fix-c), or ORCH;
                ownership from docs/m6/owners.tsv (env COMMIT_OWN_OWNERS overrides it, e.g. docs/m5/owners.tsv)
  -m FILE       commit message file (English, FR ID, upstream path:function, no attribution lines)
  --patch FILE  hunks of the stage for a shared file (git diff), applied to the index without reading the working tree
  --dry-run     only check, make no commit
  --check-owners  check the M6 ownership table (patterns, the mark "(baru)", overlap of concurrent stages)
Exit code 4: scripts/ci.sh full is running (target/locks/ci-full.lock); repeat after the run ends.
EOF
    exit 2
}

die() {
    echo "commit-own: $*" >&2
    exit 1
}

stage=""
msg_file=""
dry_run=0
paths=()
patches=()
check_only=0
check_table=""
while (($#)); do
    case "$1" in
        -s) stage="${2:-}"; shift 2 || usage ;;
        -m) msg_file="${2:-}"; shift 2 || usage ;;
        --patch) [[ -n ${2:-} ]] || usage; patches+=("$(realpath "$2")"); shift 2 ;;
        --dry-run) dry_run=1; shift ;;
        --check-owners)
            check_only=1
            shift
            if (($#)); then
                check_table=$1
                shift
            fi
            (($# == 0)) || usage
            ;;
        --) shift; paths=("$@"); break ;;
        -h|--help) usage ;;
        *) echo "commit-own: unknown argument: $1" >&2; usage ;;
    esac
done

# Checker of an ownership table with `#@` directives: check_owners <table-file> <label> <NUL-path-list-file>.
check_owners() {
    python3 - "$1" "$2" "$3" <<'PY'
import re
import sys

table, label, list_path = sys.argv[1:4]
with open(list_path, "rb") as f:
    files = [p.decode("utf-8", "surrogateescape") for p in f.read().split(b"\0") if p]
errors = []
rows = []  # (line number, stage, pattern, note, is_exclusion)
lanes = {}  # wave -> {"A": [...], "B": [...]}
concurrent = []  # (line number, [stage...]) of `#@serentak`
named = {}
has_directive = False
STAGE = re.compile(r"(\*|ORCH|B0|S[1-9][0-9]?[ab]?|G[1-9](-fix(-[a-z])?)?)")


def tokens(pattern):
    """Tokens of a bash glob: ("*",), ("?",), ("[", regex), or ("c", character)."""
    out, i = [], 0
    while i < len(pattern):
        c = pattern[i]
        if c == "*":
            if not out or out[-1] != ("*",):
                out.append(("*",))
        elif c == "?":
            out.append(("?",))
        elif c == "[" and "]" in pattern[i + 2 :]:
            j = pattern.index("]", i + 2)
            body = pattern[i + 1 : j].replace("\\", "\\\\")
            out.append(("[", "[^" + body[1:] + "]" if body[0] in "!^" else "[" + body + "]"))
            i = j
        else:
            out.append(("c", c))
        i += 1
    return out


def regex(pattern):
    parts = {"*": lambda t: ".*", "?": lambda t: ".", "[": lambda t: t[1], "c": lambda t: re.escape(t[1])}
    return re.compile("".join(parts[t[0]](t) for t in tokens(pattern)), re.S)


def tokens_meet(a, b):
    if a[0] == "c" and b[0] == "c":
        return a[1] == b[1]
    if a[0] == "c" and b[0] == "[":
        return re.fullmatch(b[1], a[1]) is not None
    if a[0] == "[" and b[0] == "c":
        return re.fullmatch(a[1], b[1]) is not None
    return True


def overlap(pa, pb):
    """Whether there is a path that matches both patterns."""
    a, b = tokens(pa), tokens(pb)
    queue, seen = [(0, 0)], set()
    while queue:
        i, j = queue.pop()
        if (i, j) in seen:
            continue
        seen.add((i, j))
        if i == len(a) and j == len(b):
            return True
        if i < len(a) and a[i][0] == "*":
            queue.append((i + 1, j))
            if j < len(b):
                queue.append((i, j + 1))
        if j < len(b) and b[j][0] == "*":
            queue.append((i, j + 1))
            if i < len(a):
                queue.append((i + 1, j))
        if i < len(a) and j < len(b) and a[i][0] != "*" and b[j][0] != "*" and tokens_meet(a[i], b[j]):
            queue.append((i + 1, j + 1))
    return False


with open(table, encoding="utf-8") as f:
    content = f.read().split("\n")
for no, l in enumerate(content, 1):
    if l.startswith("#@"):
        has_directive = True
        k = l[2:].split()
        if len(k) >= 4 and k[0] == "lajur" and k[1].isdigit() and k[2] in ("A", "B"):
            names = k[3:]
            if k[2] in lanes.setdefault(k[1], {}):
                errors.append(f"line {no}: duplicate lane {k[2]} of wave {k[1]}")
            lanes[k[1]][k[2]] = names
        elif len(k) >= 2 and k[0] == "sendiri":
            names = k[1:]
        elif len(k) >= 3 and k[0] == "serentak":
            concurrent.append((no, k[1:]))
            continue
        else:
            errors.append(
                f"line {no}: unknown directive: {l!r} (`#@lajur <wave> <A|B> <stage>...` or "
                "`#@sendiri <stage>...` or `#@serentak <stage> <stage>...`)"
            )
            continue
        for t in names:
            if t in named:
                errors.append(f"line {no}: stage {t} is already named in line {named[t]}")
            named.setdefault(t, no)
        continue
    if not l.strip() or l.startswith("#"):
        continue
    cells = l.split("\t")
    if len(cells) < 2 or not cells[0] or not cells[1]:
        errors.append(f"line {no}: not `<stage><TAB><pattern><TAB><note>`: {l[:80]!r}")
        continue
    if len(cells) > 3:
        errors.append(f"line {no}: {len(cells)} columns, at most 3")
    stage, pattern, note = cells[0], cells[1], cells[2] if len(cells) > 2 else ""
    if not STAGE.fullmatch(stage):
        errors.append(f"line {no}: stage name is not canonical: {stage!r}")
        continue
    is_exclusion = pattern.startswith("!")
    pattern = pattern[1:] if is_exclusion else pattern
    if re.search(r"[{}()|\s]", pattern):
        errors.append(f"line {no}: pattern {pattern!r} contains a brace, a bracket, `|`, or a space (one file per row)")
        continue
    rows.append((no, stage, pattern, note, is_exclusion))

if not has_directive:
    errors.append("no directives `#@lajur`/`#@sendiri` (not a table in M6 format)")
seen = {}
for no, stage, pattern, _, is_exclusion in rows:
    key = (stage, pattern, is_exclusion)
    if key in seen:
        errors.append(f"line {no}: ({stage}, {pattern}) is the same as line {seen[key]}")
    seen.setdefault(key, no)
with_rows = {r[1] for r in rows}
for t in sorted(with_rows):
    if t.startswith("S") and t not in named:
        errors.append(f"stage {t} has rows but is not named in `#@lajur` or `#@sendiri`")
for t, no in named.items():
    if t not in with_rows:
        errors.append(f"line {no}: stage {t} of the directive has no rows")
for no, stage, pattern, note, _ in rows:
    if "(baru)" in note:
        continue
    r = regex(pattern)
    if not any(r.fullmatch(p) for p in files):
        errors.append(f"line {no}: pattern {pattern!r} ({stage}) matches no file of `git ls-files` and has no mark (baru)")


def names_own_stage(stage, pattern):
    """`crates/*/tests/m6s07_*` belongs to S7a/S7b: its files cannot belong to another stage."""
    n = re.match(r"S(\d+)", stage)
    return n is not None and re.search(rf"(^|/)m6s0*{n.group(1)}_", pattern) is not None


def excluded(stage, pattern):
    """A pattern without wildcards that is covered by a `!` of that stage does not belong to it."""
    if re.search(r"[*?\[]", pattern):
        return False
    return any(k and t == stage and regex(x).fullmatch(pattern) for _, t, x, _, k in rows)


# Pairs of concurrent stages, each pair once: (label, a, b).
pairs, done = [], set()
for g in sorted(lanes):
    for a in lanes[g].get("A", []):
        for b in lanes[g].get("B", []):
            if frozenset((a, b)) not in done:
                done.add(frozenset((a, b)))
                pairs.append((f"wave {g}", a, b))
in_lanes = {t for g in lanes.values() for lane in g.values() for t in lane}
for no, names in concurrent:
    for t in names:
        if t not in in_lanes:
            errors.append(f"line {no}: stage {t} of `#@serentak` is not named in `#@lajur`")
    if len(set(names)) != len(names):
        errors.append(f"line {no}: duplicate stage in `#@serentak`")
    for i, a in enumerate(names):
        for b in names[i + 1 :]:
            if a != b and frozenset((a, b)) not in done:
                done.add(frozenset((a, b)))
                pairs.append((f"concurrent (line {no})", a, b))

overlaps = 0
for pair_label, a, b in pairs:
    for na, _, pa, ca, _ in (x for x in rows if x[1] == a and not x[4]):
        for nb, _, pb, cb, _ in (x for x in rows if x[1] == b and not x[4]):
            if not overlap(pa, pb) or excluded(a, pb) or excluded(b, pa):
                continue
            if names_own_stage(a, pa) or names_own_stage(b, pb):
                continue
            overlaps += 1
            if not (re.search(r"\bhunk\b", ca) or re.search(r"\bhunk\b", cb)):
                errors.append(
                    f"{pair_label}: {a} {pa!r} (line {na}) and {b} {pb!r} (line {nb}) overlap "
                    'without a `hunk` note (plan section 9 "Satu penulis per file bersama")'
                )
if errors:
    print(f"commit-own: ownership table {label} breaks the rules ({len(errors)}):", file=sys.stderr)
    for e in errors:
        print(f"  {e}", file=sys.stderr)
    sys.exit(1)
print(
    f"commit-own: table {label} is valid: {len(rows)} rows, {len(named)} stages in directives, {len(files)} files; "
    f"{overlaps} overlapping pattern pairs of concurrent stages, all with a hunk note"
)
PY
}

if ((check_only)); then
    [[ -z $stage && -z $msg_file ]] || usage
    top=$(git rev-parse --show-toplevel) || die "not a git repo"
    check_table=${check_table:-${COMMIT_OWN_OWNERS:-docs/m6/owners.tsv}}
    [[ $check_table == /* ]] || check_table=$top/$check_table
    [[ -f $check_table ]] || die "ownership table does not exist: $check_table"
    tracked=$(mktemp "${TMPDIR:-/tmp}/commit-own-files.XXXXXX")
    trap 'rm -f "$tracked"' EXIT
    git -C "$top" ls-files -z >"$tracked"
    check_owners "$check_table" "${check_table#"$top"/}" "$tracked"
    exit
fi
[[ -n $stage && -n $msg_file ]] || usage
((${#paths[@]} + ${#patches[@]})) || usage

# Canonical name (first column of owners.tsv): S01 = S1, S05A = S5a; G01 = G1, G01-FIX = G1-fix, G03-FIX-H = G3-fix-h;
# B0 and ORCH as they are. The stages G<n>-fix (M4-D20) and G<n>-fix-<letter> also use the G<n> rows if they still exist
# (not required: own_rows counts both); G<n>-fix-<letter> does not use the G<n>-fix rows.
stage_rows=()
if [[ $stage =~ ^[Ss]0*([1-9][0-9]?)([abAB]?)$ ]]; then
    stage="S${BASH_REMATCH[1]}${BASH_REMATCH[2],,}"
    stage_rows=("$stage")
elif [[ $stage =~ ^[Gg]0*([1-9])(-[Ff][Ii][Xx](-[A-Za-z])?)?$ ]]; then
    if [[ -n ${BASH_REMATCH[3]} ]]; then
        stage="G${BASH_REMATCH[1]}-fix${BASH_REMATCH[3],,}"
        stage_rows=("$stage" "G${BASH_REMATCH[1]}")
    elif [[ -n ${BASH_REMATCH[2]} ]]; then
        stage="G${BASH_REMATCH[1]}-fix"
        stage_rows=("$stage" "G${BASH_REMATCH[1]}")
    else
        stage="G${BASH_REMATCH[1]}"
        stage_rows=("$stage")
    fi
elif [[ $stage =~ ^[Bb]0$ ]]; then
    stage=B0
    stage_rows=("$stage")
elif [[ $stage == ORCH ]]; then
    stage_rows=("$stage")
else
    die "unknown stage: '$stage' (use S1..S22 with suffix a/b if it is split, e.g. S7a, B0, G1..G9, G<n>-fix, G<n>-fix-<letter>, or ORCH)"
fi

top=$(git rev-parse --show-toplevel) || die "not a git repo"
cd "$top"
git_dir=$(git rev-parse --absolute-git-dir)

[[ -f $msg_file ]] || die "message file does not exist: $msg_file"
msg_file=$(realpath "$msg_file")
[[ -n $(grep -v '^[[:space:]]*#' "$msg_file" | tr -d '[:space:]') ]] || die "commit message is empty"
# Plan section 8: no tool/AI attribution lines. Not anchored at the start of the text (review G1 A-2): the canonical PR
# line starts with an emoji, and `git interpret-trailers` reads `Co-Authored-By : X` (a space before the colon) as a
# trailer.
# - "generated with" preceded only by non-alphanumeric characters (emoji, punctuation, spaces) at the start of a line,
#   or followed by "[claude"/"claude" anywhere;
# - a co-author trailer key with a space before the colon;
# - the noreply address of Anthropic.
attrib_re='^[^[:alnum:]]*generated with|generated with[[:space:]]*\[?claude|co-authored-by[[:space:]]*:|noreply@anthropic\.com'
if grep -Eqi -- "$attrib_re" "$msg_file" ||
    git interpret-trailers --parse <"$msg_file" 2>/dev/null | grep -Eqi '^co-authored-by[[:space:]]*:'; then
    die "the message contains an attribution line (Co-Authored-By/Generated with); remove it first"
fi

# Paths touched by the patch (part of the pathspec for the subset check and the reset of the main index).
patch_paths=()
for pf in "${patches[@]}"; do
    [[ -f $pf ]] || die "patch does not exist: $pf"
    # -z: paths as they are, without core.quotePath quoting (review G1 A-1). Record: "added<TAB>deleted<TAB>path\0", or
    # for a rename "added<TAB>deleted<TAB>\0source\0target\0" (both paths are checked).
    numstat=$(mktemp "${TMPDIR:-/tmp}/commit-own-numstat.XXXXXX")
    git apply -z --numstat "$pf" >"$numstat" || { rm -f "$numstat"; die "invalid patch: $pf"; }
    mapfile -d '' -t recs <"$numstat"
    rm -f "$numstat"
    pp=()
    for rec in "${recs[@]}"; do
        if [[ $rec == *$'\t'*$'\t'* ]]; then
            rest=${rec#*$'\t'}
            rest=${rest#*$'\t'}
            [[ -n $rest ]] && pp+=("$rest")
        else
            pp+=("$rec")
        fi
    done
    ((${#pp[@]})) || die "empty patch: $pf"
    patch_paths+=("${pp[@]}")
done
spec=("${paths[@]}" "${patch_paths[@]}")

# M6 default (M6-D22): a forgotten environment variable must not silently use the table of an old milestone.
owners=${COMMIT_OWN_OWNERS:-docs/m6/owners.tsv}
[[ $owners == /* ]] || owners=$top/$owners
owners_label=$(realpath -m --relative-to="$top" -- "$owners")
[[ $owners_label != ../* && $owners_label != .. ]] ||
    die "ownership table outside the repo: $owners (the rights are read from HEAD, R0B-10)"

# load_owners <tree-ish>: fill patterns/excludes/own_rows from the active table in that tree; fails if the table does
# not exist. The patterns of this stage (including the G<n> rows for G<n>-fix) plus the shared patterns (`*`). A pattern
# `!x` of this stage excludes x.
patterns=()
excludes=()
own_rows=0
load_owners() {
    local o_stage o_pattern r mine
    git cat-file blob "$1:$owners_label" >"$tmp_table" 2>/dev/null || return 1
    patterns=()
    excludes=()
    own_rows=0
    while IFS=$'\t' read -r o_stage o_pattern _ || [[ -n $o_stage ]]; do
        [[ -z $o_stage || $o_stage == \#* || -z ${o_pattern:-} ]] && continue
        mine=0
        for r in "${stage_rows[@]}"; do
            [[ $o_stage == "$r" ]] && mine=1
        done
        if ((mine)); then
            own_rows=$((own_rows + 1))
            if [[ $o_pattern == '!'* ]]; then
                excludes+=("${o_pattern#!}")
            else
                patterns+=("$o_pattern")
            fi
        elif [[ $o_stage == '*' ]]; then
            patterns+=("$o_pattern")
        fi
    done <"$tmp_table"
    return 0
}
no_rows() { die "stage $stage has no rows in $owners_label"; }

owned() {
    local p=$1 pat
    for pat in "${excludes[@]}"; do
        # shellcheck disable=SC2053  # glob pattern is intended
        [[ $p == $pat ]] && return 1
    done
    for pat in "${patterns[@]}"; do
        # shellcheck disable=SC2053  # glob pattern is intended
        [[ $p == $pat ]] && return 0
    done
    return 1
}

exec 9>"$git_dir/karat-commit.lock"
flock -w "${COMMIT_OWN_LOCK_TIMEOUT:-120}" 9 || die "lock $git_dir/karat-commit.lock not acquired"

# Commit freeze during `ci.sh full` (M6-D28). Called twice: the second call reopens the lock path while still holding
# the first one, so it stays correct if the lock file was replaced in between (e.g. target/ was recreated).
ci_lock=$top/target/locks/ci-full.lock
ci_full_gate() {
    local fd holder
    mkdir -p "${ci_lock%/*}" || die "cannot create ${ci_lock%/*}"
    exec {fd}>>"$ci_lock" || die "cannot open $ci_lock"
    if ! flock -n -s "$fd"; then
        holder=$(head -n 1 "$ci_lock" 2>/dev/null || true)
        echo "commit-own: ci full is running (${ci_lock#"$top"/}${holder:+: $holder});" \
            "commit rejected (M6-D28), repeat it after the run ends" >&2
        exit 4
    fi
}
((dry_run)) || ci_full_gate

tmp_index=$(mktemp "${TMPDIR:-/tmp}/commit-own-index.XXXXXX")
tmp_table=$(mktemp "${TMPDIR:-/tmp}/commit-own-table.XXXXXX")
tmp_files=$(mktemp "${TMPDIR:-/tmp}/commit-own-files.XXXXXX")
trap 'rm -f "$tmp_index" "$tmp_table" "$tmp_files"' EXIT

retries=${COMMIT_OWN_RETRIES:-20}
attempt=0
while :; do
    attempt=$((attempt + 1))
    OLD=$(git rev-parse --verify HEAD)
    REF=$(git symbolic-ref -q HEAD) || die "HEAD is detached; commit-own needs a branch"

    # Rights according to HEAD. The owners of the table (ORCH, S1) may bring a new table; otherwise the table must be
    # committed already. table_from_tree: 0 rights from HEAD, 1 may come from TREE if the table changes too, 2 the table
    # does not exist at HEAD yet.
    table_from_tree=0
    if load_owners "$OLD"; then
        ((own_rows)) || no_rows
        if [[ $stage == ORCH || $stage == S1 ]] && owned "$owners_label"; then
            table_from_tree=1
        fi
    elif [[ $stage == ORCH || $stage == S1 ]]; then
        table_from_tree=2
    else
        die "ownership table does not exist at HEAD: $owners_label"
    fi

    rm -f "$tmp_index"
    GIT_INDEX_FILE=$tmp_index git read-tree "$OLD"
    if ((${#paths[@]})); then
        GIT_INDEX_FILE=$tmp_index git add -A -- "${paths[@]}"
    fi
    for pf in "${patches[@]}"; do
        GIT_INDEX_FILE=$tmp_index git apply --cached "$pf" ||
            die "patch $pf does not apply to HEAD $OLD (make it again from the latest git diff)"
    done
    TREE=$(GIT_INDEX_FILE=$tmp_index git write-tree)

    # -z: raw paths. Without -z git quotes paths that are non-ASCII or contain `"` (core.quotePath), so a `!` exclusion
    # does not match while the pattern `*` still matches (review G1 A-1, fail-open).
    mapfile -d '' -t changed < <(git diff-tree -z -r --no-renames --name-only "$OLD" "$TREE")
    ((${#changed[@]})) || die "no changes in the named paths"

    # Pathspec subset: the diff limited to the pathspec must equal the full diff.
    mapfile -d '' -t in_spec < <(git diff-tree -z -r --no-renames --name-only "$OLD" "$TREE" -- "${spec[@]}")
    if [[ ${#in_spec[@]} -ne ${#changed[@]} ]]; then
        die "changes outside the pathspec: $(comm -z -23 <(printf '%s\0' "${changed[@]}" | sort -z) \
            <(printf '%s\0' "${in_spec[@]}" | sort -z) | tr '\0' ' ')"
    fi

    # A commit that changes the table, made by its owner, is judged with the table in TREE (deleted table: still the
    # HEAD table).
    table_changed=0
    for p in "${changed[@]}"; do
        [[ $p != "$owners_label" ]] || table_changed=1
    done
    if ((table_from_tree && table_changed)) && load_owners "$TREE"; then
        ((own_rows)) || no_rows
    elif ((table_from_tree == 2)); then
        die "ownership table does not exist at HEAD or in this commit: $owners_label"
    fi

    # Subset of the stage's ownership.
    foreign=()
    for p in "${changed[@]}"; do
        owned "$p" || foreign+=("$p")
    done
    if ((${#foreign[@]})); then
        printf 'commit-own: paths outside the ownership of %s (%s):\n' "$stage" "$owners_label" >&2
        printf '  %s\n' "${foreign[@]}" >&2
        exit 1
    fi

    # The active table changes too: its content in TREE must pass --check-owners. A table without `#@` directives both
    # at HEAD and in TREE (tables of old milestones) and the deletion of a table are not checked.
    for p in "${changed[@]}"; do
        [[ $p == "$owners_label" ]] || continue
        git cat-file blob "$TREE:$p" >"$tmp_table" 2>/dev/null || continue
        git cat-file blob "$OLD:$p" >"$tmp_files" 2>/dev/null || true
        if grep -q '^#@' "$tmp_table" "$tmp_files"; then
            git ls-tree -r -z --name-only "$TREE" >"$tmp_files"
            check_owners "$tmp_table" "$p" "$tmp_files" >&2 || exit 1
        fi
    done

    if ((dry_run)); then
        echo "commit-own: dry-run $stage, base $OLD, ${#changed[@]} paths:"
        printf '  %s\n' "${changed[@]}"
        exit 0
    fi

    NEW=$(git commit-tree "$TREE" -p "$OLD" -F "$msg_file")
    if [[ -n ${COMMIT_OWN_TEST_DELAY:-} ]]; then
        sleep "$COMMIT_OWN_TEST_DELAY"
    fi
    ci_full_gate
    if git update-ref -m "commit-own $stage" "$REF" "$NEW" "$OLD" 2>/dev/null; then
        break
    fi
    ((attempt < retries)) || die "HEAD keeps moving; giving up after $attempt attempts"
    echo "commit-own: HEAD moved from $OLD, retrying (attempt $((attempt + 1)))" >&2
done

# The main index is aligned only for the paths of this commit.
git reset -q -- "${spec[@]}" 2>/dev/null || git reset -q -- "${changed[@]}"
git --no-pager show --stat --format='%h %s' "$NEW"
