#!/usr/bin/env bash
# Commit aman untuk kerja paralel M3 (docs/m3/plan.md bagian 8, M3-D18).
#
#   scripts/commit-own.sh -s S<NN> -m <file-pesan> [--dry-run] -- <path>...
#
# Hanya <path>... (termasuk penghapusan) yang masuk commit; isi index utama dan hunk tahap lain di working tree tidak
# disentuh. Commit dibangun dari HEAD terbaru di index sementara, lalu HEAD dimajukan dengan compare-and-swap
# (`git update-ref <ref> <baru> <lama>`). Bila HEAD bergeser di antaranya, langkah 2-8 diulang otomatis.
#
# Langkah (plan bagian 8):
#  1. flock .git/karat-commit.lock (tunggu <= 120 detik)
#  2. OLD=HEAD, REF=symbolic-ref HEAD
#  3. index sementara: git read-tree OLD
#  4. git add -A -- <path>...            (hanya path yang disebut)
#  5. TREE=git write-tree
#  6. path berubah (diff-tree OLD TREE) harus subset <path>... dan subset kepemilikan tahap (docs/m3/owners.tsv)
#  7. NEW=git commit-tree TREE -p OLD -F <file-pesan>
#  8. git update-ref -m commit-own REF NEW OLD  (CAS; gagal -> ulang dari 2)
#  9. git reset -q -- <path>...          (selaraskan index utama hanya untuk path itu)
# 10. git show --stat NEW
#
# Variabel lingkungan:
#   COMMIT_OWN_LOCK_TIMEOUT  detik menunggu kunci (bawaan 120)
#   COMMIT_OWN_RETRIES       jumlah ulang bila HEAD bergeser (bawaan 20)
#   COMMIT_OWN_OWNERS        path tabel kepemilikan (bawaan <repo>/docs/m3/owners.tsv)
#   COMMIT_OWN_TEST_DELAY    (hanya uji) jeda detik antara write-tree dan update-ref
set -euo pipefail

usage() {
    cat >&2 <<'EOF'
Pemakaian: scripts/commit-own.sh -s S<NN> -m <file-pesan> [--dry-run] -- <path>...
  -s S<NN>    tahap (S1..S16, S01..S16, atau ORCH); kepemilikan dari docs/m3/owners.tsv
  -m FILE     file pesan commit (Bahasa Indonesia, ID FR, path:fungsi upstream, tanpa baris atribusi)
  --dry-run   periksa saja, tanpa membuat commit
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
while (($#)); do
    case "$1" in
        -s) stage="${2:-}"; shift 2 || usage ;;
        -m) msg_file="${2:-}"; shift 2 || usage ;;
        --dry-run) dry_run=1; shift ;;
        --) shift; paths=("$@"); break ;;
        -h|--help) usage ;;
        *) echo "commit-own: argumen tidak dikenal: $1" >&2; usage ;;
    esac
done
[[ -n $stage && -n $msg_file && ${#paths[@]} -gt 0 ]] || usage

# S01 dan S1 setara; ORCH apa adanya.
if [[ $stage =~ ^[Ss]0*([1-9][0-9]?)$ ]]; then
    stage="S${BASH_REMATCH[1]}"
elif [[ $stage != ORCH ]]; then
    die "tahap tidak dikenal: $stage (pakai S1..S16 atau ORCH)"
fi

top=$(git rev-parse --show-toplevel) || die "bukan repo git"
cd "$top"
git_dir=$(git rev-parse --absolute-git-dir)

[[ -f $msg_file ]] || die "file pesan tidak ada: $msg_file"
msg_file=$(realpath "$msg_file")
[[ -n $(grep -v '^[[:space:]]*#' "$msg_file" | tr -d '[:space:]') ]] || die "pesan commit kosong"
# Plan bagian 8: tanpa baris atribusi alat/AI.
if grep -Eqi '^[[:space:]]*(co-authored-by:|generated with)|noreply@anthropic\.com' "$msg_file"; then
    die "pesan memuat baris atribusi (Co-Authored-By/Generated with); hapus dulu"
fi

owners=${COMMIT_OWN_OWNERS:-$top/docs/m3/owners.tsv}
[[ -f $owners ]] || die "tabel kepemilikan tidak ada: $owners"

# Pola milik tahap ini ditambah pola bersama (`*`).
patterns=()
while IFS=$'\t' read -r o_stage o_pattern _; do
    [[ -z $o_stage || $o_stage == \#* || -z ${o_pattern:-} ]] && continue
    if [[ $o_stage == "$stage" || $o_stage == '*' ]]; then
        patterns+=("$o_pattern")
    fi
done <"$owners"
((${#patterns[@]})) || die "tahap $stage tidak punya baris di $owners"

owned() {
    local p=$1 pat
    for pat in "${patterns[@]}"; do
        # shellcheck disable=SC2053  # pola glob disengaja
        [[ $p == $pat ]] && return 0
    done
    return 1
}

exec 9>"$git_dir/karat-commit.lock"
flock -w "${COMMIT_OWN_LOCK_TIMEOUT:-120}" 9 || die "kunci $git_dir/karat-commit.lock tidak didapat"

tmp_index=$(mktemp "${TMPDIR:-/tmp}/commit-own-index.XXXXXX")
trap 'rm -f "$tmp_index"' EXIT

retries=${COMMIT_OWN_RETRIES:-20}
attempt=0
while :; do
    attempt=$((attempt + 1))
    OLD=$(git rev-parse --verify HEAD)
    REF=$(git symbolic-ref -q HEAD) || die "HEAD terlepas (detached); commit-own butuh cabang"

    rm -f "$tmp_index"
    GIT_INDEX_FILE=$tmp_index git read-tree "$OLD"
    GIT_INDEX_FILE=$tmp_index git add -A -- "${paths[@]}"
    TREE=$(GIT_INDEX_FILE=$tmp_index git write-tree)

    mapfile -t changed < <(git diff-tree -r --no-renames --name-only "$OLD" "$TREE")
    ((${#changed[@]})) || die "tidak ada perubahan pada path yang disebut"

    # Subset pathspec: diff yang dibatasi pathspec harus sama dengan diff penuh.
    mapfile -t in_spec < <(git diff-tree -r --no-renames --name-only "$OLD" "$TREE" -- "${paths[@]}")
    if [[ ${#in_spec[@]} -ne ${#changed[@]} ]]; then
        die "perubahan di luar pathspec: $(comm -23 <(printf '%s\n' "${changed[@]}" | sort) \
            <(printf '%s\n' "${in_spec[@]}" | sort) | tr '\n' ' ')"
    fi

    # Subset kepemilikan tahap.
    foreign=()
    for p in "${changed[@]}"; do
        owned "$p" || foreign+=("$p")
    done
    if ((${#foreign[@]})); then
        printf 'commit-own: path di luar kepemilikan %s (docs/m3/owners.tsv):\n' "$stage" >&2
        printf '  %s\n' "${foreign[@]}" >&2
        exit 1
    fi

    if ((dry_run)); then
        echo "commit-own: dry-run $stage, basis $OLD, ${#changed[@]} path:"
        printf '  %s\n' "${changed[@]}"
        exit 0
    fi

    NEW=$(git commit-tree "$TREE" -p "$OLD" -F "$msg_file")
    if [[ -n ${COMMIT_OWN_TEST_DELAY:-} ]]; then
        sleep "$COMMIT_OWN_TEST_DELAY"
    fi
    if git update-ref -m "commit-own $stage" "$REF" "$NEW" "$OLD" 2>/dev/null; then
        break
    fi
    ((attempt < retries)) || die "HEAD terus bergeser; menyerah setelah $attempt percobaan"
    echo "commit-own: HEAD bergeser dari $OLD, ulang (percobaan $((attempt + 1)))" >&2
done

# Index utama hanya diselaraskan untuk path milik commit ini.
git reset -q -- "${paths[@]}" 2>/dev/null || git reset -q -- "${changed[@]}"
git --no-pager show --stat --format='%h %s' "$NEW"
