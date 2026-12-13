#!/usr/bin/env bash
# Commit aman untuk kerja paralel (M3: docs/m3/plan.md bagian 8, M3-D18; M4: docs/m4/plan.md bagian 9, M4-D5;
# M5: docs/m5/plan.md bagian 9, M5-D6).
#
#   scripts/commit-own.sh -s <tahap> -m <file-pesan> [--dry-run] [--patch <file.patch>]... [-- <path>...]
#
# Hanya <path>... (termasuk penghapusan) yang masuk commit; isi index utama dan hunk tahap lain di working tree tidak
# disentuh. Untuk file bersama yang juga memuat hunk tahap lain yang belum di-commit (baris `mod` di lib.rs, baris
# ID di docs/stubs.md, Cargo.lock), pakai --patch: patch (format `git diff`, hanya hunk milik tahap) diterapkan ke
# index sementara dengan `git apply --cached`, file working tree tidak dibaca. Path di patch ikut diperiksa
# kepemilikannya; hunk tahap lain tetap belum di-commit di working tree. Commit dibangun dari HEAD terbaru di index
# sementara, lalu HEAD dimajukan dengan compare-and-swap (`git update-ref <ref> <baru> <lama>`). Bila HEAD bergeser
# di antaranya, langkah 2-8 diulang otomatis.
#
# Langkah (docs/m3/plan.md bagian 8, diwarisi docs/m4/plan.md dan docs/m5/plan.md bagian 9):
#  1. flock .git/karat-commit.lock (tunggu <= 120 detik)
#  2. OLD=HEAD, REF=symbolic-ref HEAD
#  3. index sementara: git read-tree OLD
#  4. git add -A -- <path>...            (hanya path yang disebut); git apply --cached <patch>...
#  5. TREE=git write-tree
#  6. path berubah (diff-tree OLD TREE) harus subset <path>... dan subset kepemilikan tahap (tabel aktif)
#  7. NEW=git commit-tree TREE -p OLD -F <file-pesan>
#  8. git update-ref -m commit-own REF NEW OLD  (CAS; gagal -> ulang dari 2)
#  9. git reset -q -- <path>...          (selaraskan index utama hanya untuk path itu)
# 10. git show --stat NEW
#
# Variabel lingkungan:
#   COMMIT_OWN_LOCK_TIMEOUT  detik menunggu kunci (bawaan 120)
#   COMMIT_OWN_RETRIES       jumlah ulang bila HEAD bergeser (bawaan 20)
#   COMMIT_OWN_OWNERS        path tabel kepemilikan (bawaan <repo>/docs/m5/owners.tsv sejak bootstrap ORCH M5, M5-D6;
#                            tabel lama: COMMIT_OWN_OWNERS=docs/m4/owners.tsv atau docs/m3/owners.tsv). Path relatif
#                            dibaca dari akar repo.
#   COMMIT_OWN_TEST_DELAY    (hanya uji) jeda detik antara write-tree dan update-ref
#
# Nama tahap (-s) dinormalkan sebelum dicocokkan dengan kolom pertama tabel:
#   S<n>[a|b]  n = 1..99, nol di depan boleh, sufiks a/b: S01 -> S1, S05A -> S5a, S03B -> S3b (rencana M5 memakai
#              S1..S26 dan S3b untuk O4 di gelombang 2; M4 memakai S1..S18 dengan S5a/S5b/S6a/S6b; M3 sampai S24)
#   B0         pengukuran dasar bench (M4-D15; tabel M5 tidak punya baris B0)
#   G<n>       gerbang integrasi n = 1..9 (G01 -> G1; M5 memakai G1..G5)
#   G<n>-fix   agen perbaikan gerbang (M4-D20): baris G<n> ditambah baris G<n>-fix bila ada. Sesudah gerbang
#              ditutup baris G<n> dihapus dari tabel; G<n>-fix lalu hanya memakai barisnya sendiri (cukup satu
#              baris G<n>-fix, termasuk pengecualian `!`), dan G<n> sendiri ditolak karena tanpa baris
#   G<n>-fix-<huruf>  agen perbaikan gerbang kedua yang berjalan paralel dengan G<n>-fix (mis. G3-fix-h untuk
#              harness/CI, keputusan ORCH sesudah G3): barisnya sendiri ditambah baris G<n> bila ada, tidak pernah
#              baris G<n>-fix (pengecualian `!` G<n>-fix justru mengecualikan path tahap ini). G03-FIX-H -> G3-fix-h;
#              M5 menyediakan nama ini untuk agen perbaikan paralel seperti G2-fix-c (O4, M5-D6)
#   ORCH       orchestrator
# Tahap tanpa baris sendiri di tabel ditolak (baris `*` saja tidak cukup). Pola berawalan `!` di tabel mengecualikan
# path dari kepemilikan tahap itu dan menang atas pola positif tahap itu maupun baris `*`.
set -euo pipefail

usage() {
    cat >&2 <<'EOF'
Pemakaian: scripts/commit-own.sh -s <tahap> -m <file-pesan> [--dry-run] [--patch FILE]... [-- <path>...]
  -s TAHAP      S1..S26 (nol di depan boleh: S01; sufiks a/b: S3b, S5a), B0, gerbang G1..G9, G<n>-fix,
                G<n>-fix-<huruf> (mis. G2-fix-c), atau ORCH;
                kepemilikan dari docs/m5/owners.tsv (env COMMIT_OWN_OWNERS menimpa, mis. docs/m4/owners.tsv)
  -m FILE       file pesan commit (Bahasa Indonesia, ID FR, path:fungsi upstream, tanpa baris atribusi)
  --patch FILE  hunk milik tahap untuk file bersama (git diff), diterapkan ke index tanpa membaca working tree
  --dry-run     periksa saja, tanpa membuat commit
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
while (($#)); do
    case "$1" in
        -s) stage="${2:-}"; shift 2 || usage ;;
        -m) msg_file="${2:-}"; shift 2 || usage ;;
        --patch) [[ -n ${2:-} ]] || usage; patches+=("$(realpath "$2")"); shift 2 ;;
        --dry-run) dry_run=1; shift ;;
        --) shift; paths=("$@"); break ;;
        -h|--help) usage ;;
        *) echo "commit-own: argumen tidak dikenal: $1" >&2; usage ;;
    esac
done
[[ -n $stage && -n $msg_file ]] || usage
((${#paths[@]} + ${#patches[@]})) || usage

# Nama kanonis (kolom pertama owners.tsv): S01 = S1, S05A = S5a; G01 = G1, G01-FIX = G1-fix, G03-FIX-H = G3-fix-h; B0
# dan ORCH apa adanya. Tahap G<n>-fix (M4-D20) dan G<n>-fix-<huruf> juga memakai baris G<n> bila masih ada (tidak
# wajib: own_rows menghitung keduanya); G<n>-fix-<huruf> tidak memakai baris G<n>-fix.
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
    die "tahap tidak dikenal: '$stage' (pakai S1..S26 dengan sufiks a/b bila terbelah, mis. S3b, B0, G1..G9, G<n>-fix, G<n>-fix-<huruf>, atau ORCH)"
fi

top=$(git rev-parse --show-toplevel) || die "bukan repo git"
cd "$top"
git_dir=$(git rev-parse --absolute-git-dir)

[[ -f $msg_file ]] || die "file pesan tidak ada: $msg_file"
msg_file=$(realpath "$msg_file")
[[ -n $(grep -v '^[[:space:]]*#' "$msg_file" | tr -d '[:space:]') ]] || die "pesan commit kosong"
# Plan bagian 8: tanpa baris atribusi alat/AI. Tidak berjangkar di awal teks (review G1 A-2): baris PR kanonis diawali
# emoji, dan `git interpret-trailers` membaca `Co-Authored-By : X` (spasi sebelum titik dua) sebagai trailer.
# - "generated with" didahului hanya karakter non-alfanumerik (emoji, tanda baca, spasi) di awal baris, atau diikuti
#   "[claude"/"claude" di mana saja;
# - kunci trailer co-author dengan spasi sebelum titik dua;
# - alamat noreply Anthropic.
attrib_re='^[^[:alnum:]]*generated with|generated with[[:space:]]*\[?claude|co-authored-by[[:space:]]*:|noreply@anthropic\.com'
if grep -Eqi -- "$attrib_re" "$msg_file" ||
    git interpret-trailers --parse <"$msg_file" 2>/dev/null | grep -Eqi '^co-authored-by[[:space:]]*:'; then
    die "pesan memuat baris atribusi (Co-Authored-By/Generated with); hapus dulu"
fi

# Path yang disentuh patch (ikut pathspec untuk cek subset dan reset index utama).
patch_paths=()
for pf in "${patches[@]}"; do
    [[ -f $pf ]] || die "patch tidak ada: $pf"
    # -z: path apa adanya, tanpa kutip core.quotePath (review G1 A-1). Rekaman: "tambah<TAB>hapus<TAB>path\0", atau
    # untuk rename "tambah<TAB>hapus<TAB>\0asal\0tujuan\0" (kedua path diperiksa).
    numstat=$(mktemp "${TMPDIR:-/tmp}/commit-own-numstat.XXXXXX")
    git apply -z --numstat "$pf" >"$numstat" || { rm -f "$numstat"; die "patch tidak sah: $pf"; }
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
    ((${#pp[@]})) || die "patch kosong: $pf"
    patch_paths+=("${pp[@]}")
done
spec=("${paths[@]}" "${patch_paths[@]}")

# Bawaan M5 (M5-D6): variabel lingkungan yang lupa diisi tidak boleh diam-diam memakai tabel M4 atau M3.
owners=${COMMIT_OWN_OWNERS:-docs/m5/owners.tsv}
[[ $owners == /* ]] || owners=$top/$owners
[[ -f $owners ]] || die "tabel kepemilikan tidak ada: $owners"
owners_label=${owners#"$top"/}

# Pola milik tahap ini (termasuk baris G<n> untuk G<n>-fix) ditambah pola bersama (`*`). Pola `!x` milik tahap ini
# mengecualikan x.
patterns=()
excludes=()
own_rows=0
while IFS=$'\t' read -r o_stage o_pattern _; do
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
done <"$owners"
((own_rows)) || die "tahap $stage tidak punya baris di $owners_label"

owned() {
    local p=$1 pat
    for pat in "${excludes[@]}"; do
        # shellcheck disable=SC2053  # pola glob disengaja
        [[ $p == $pat ]] && return 1
    done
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
    if ((${#paths[@]})); then
        GIT_INDEX_FILE=$tmp_index git add -A -- "${paths[@]}"
    fi
    for pf in "${patches[@]}"; do
        GIT_INDEX_FILE=$tmp_index git apply --cached "$pf" ||
            die "patch $pf tidak bisa diterapkan pada HEAD $OLD (buat ulang dari git diff terbaru)"
    done
    TREE=$(GIT_INDEX_FILE=$tmp_index git write-tree)

    # -z: path mentah. Tanpa -z git mengutip path non-ASCII atau ber-`"` (core.quotePath), sehingga pengecualian `!`
    # tidak cocok sementara pola `*` tetap cocok (review G1 A-1, fail-open).
    mapfile -d '' -t changed < <(git diff-tree -z -r --no-renames --name-only "$OLD" "$TREE")
    ((${#changed[@]})) || die "tidak ada perubahan pada path yang disebut"

    # Subset pathspec: diff yang dibatasi pathspec harus sama dengan diff penuh.
    mapfile -d '' -t in_spec < <(git diff-tree -z -r --no-renames --name-only "$OLD" "$TREE" -- "${spec[@]}")
    if [[ ${#in_spec[@]} -ne ${#changed[@]} ]]; then
        die "perubahan di luar pathspec: $(comm -z -23 <(printf '%s\0' "${changed[@]}" | sort -z) \
            <(printf '%s\0' "${in_spec[@]}" | sort -z) | tr '\0' ' ')"
    fi

    # Subset kepemilikan tahap.
    foreign=()
    for p in "${changed[@]}"; do
        owned "$p" || foreign+=("$p")
    done
    if ((${#foreign[@]})); then
        printf 'commit-own: path di luar kepemilikan %s (%s):\n' "$stage" "$owners_label" >&2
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
git reset -q -- "${spec[@]}" 2>/dev/null || git reset -q -- "${changed[@]}"
git --no-pager show --stat --format='%h %s' "$NEW"
