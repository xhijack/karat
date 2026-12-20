#!/usr/bin/env bash
# Uji scripts/commit-own.sh di repo sementara (tidak menyentuh repo ini).
#
#   scripts/commit-own-test.sh [dir-kerja]
#
# Bawaan dir-kerja: mktemp -d di $TMPDIR. Kasus: commit path milik sendiri, hunk tahap lain tetap di working tree,
# path di luar kepemilikan ditolak, pathspec bersama, penghapusan, baris atribusi ditolak, HEAD bergeser -> ulang,
# dua proses commit paralel (riwayat linear, tidak ada yang tertimpa), dan sejak bootstrap M4 (M4-D5): tabel bawaan
# docs/m4/owners.tsv, nama tahap M4 (S5a, S018, B0, G<n>-fix) diterima dan nama tidak sah ditolak, pengecualian `!`,
# tahap tanpa baris sendiri ditolak, serta tabel M3 lewat COMMIT_OWN_OWNERS. Sejak sesudah G3: nama G<n>-fix-<huruf>
# (G3-fix-h) memakai barisnya sendiri dan baris G<n>, bukan baris G<n>-fix. Sejak bootstrap ORCH M5 (M5-D6): tabel
# bawaan docs/m5/owners.tsv (tabel M4 dan M3 hanya lewat COMMIT_OWN_OWNERS, tanpa jatuh diam-diam ke tabel lama), nama
# S3b (S03B, s3b) diterima dan terpisah dari S3. Kasus 9 membaca salinan tabel nyata docs/m5/owners.tsv (gelombang 5,
# regenerasi ORCH sesudah G4 dan lajur G4-fix ORCH pasca-G4: ORCH, S26, G4, G5, G4-fix-h/u/j, G4-fix; tahap gelombang
# 1-4, G1..G3, G1-fix*, G2-fix*, G3-fix* termasuk lajur G3-fix-u/j/h, tahap M4, S26a/S26b, S27, dan G6 ditolak; G4-fix*
# memakai baris G4 dikurangi pengecualian `!` lajurnya (path S26 kecuali hunk lajur, dokumen kendali ORCH) dan G5-fix
# baris G5; ORCH, G4, dan G5 diterima untuk path apa pun; S26 persis dari butir "Pemilik" plan ditambah handoff dan baris
# plan bagian 9, ditolak di path tahap yang sudah ditutup, path ORCH, dan celah yang tidak diberikan; tanpa konflik
# pemilik dan tanpa baris positif yang tertutup `!` tahapnya sendiri, kedua pemeriksa diuji negatif dengan baris
# suntikan). Tambahan ORCH pasca-gladi (K-M5-82 b dan d): hunk G4-fix-h scenarios/write/user/self_settings.yaml dan
# hunk G4-fix-j crates/karat-doc/src/validate.rs serta crates/karat-desk/src/www/settings.rs. Tambahan ORCH catat
# verifikasi (K-M5-84, K-M5-86): hunk G4-fix-u lifecycle.rs, share.rs, docshare.rs, dan ADR 0003 (pengecualian `!`
# G4-fix-u untuk ADR 0003 dicabut), hunk G4-fix-j cast.rs, load.rs, defaults.rs, dan karat-meta loader.rs.
# Kasus 10 dan 11 (review G1 A-1, A-2): path non-ASCII/ber-kutip dan baris atribusi yang dulu lolos.
set -euo pipefail

src_dir=$(cd "$(dirname "$0")" && pwd)
# Direktori kerja bawaan (tanpa argumen) dihapus sendiri bila semua kasus lulus (usulan handoff-s18.md, K-G4-6:
# direktori /tmp/commit-own-test.* tidak lagi tertinggal); bila ada yang gagal, dibiarkan untuk diperiksa.
own_work=0
[ -n "${1:-}" ] || own_work=1
work=${1:-$(mktemp -d "${TMPDIR:-/tmp}/commit-own-test.XXXXXX")}
mkdir -p "$work"
repo=$work/repo
rm -rf "$repo"
mkdir -p "$repo/scripts" "$repo/docs/m3" "$repo/docs/m4" "$repo/docs/m5" "$repo/a" "$repo/b" "$repo/shared"

fail=0
pass=0
ok() { pass=$((pass + 1)); echo "ok   - $*"; }
ko() { fail=$((fail + 1)); echo "GAGAL - $*"; }
check() { # check <deskripsi> <perintah...>
    local d=$1; shift
    if "$@"; then ok "$d"; else ko "$d"; fi
}

cd "$repo"
git init -q -b main .
git config user.name "Uji Commit Own"
git config user.email "uji@example.invalid"
cp "$src_dir/commit-own.sh" scripts/commit-own.sh
# Tabel bawaan (docs/m5/owners.tsv sejak bootstrap ORCH M5, M5-D6; sebelumnya docs/m4/owners.tsv, M4-D5). Kasus 1-7
# memakai bawaannya tanpa COMMIT_OWN_OWNERS.
printf '%s\t%s\t%s\n' \
    '*' 'shared/*' 'bersama' \
    S1 'a/*' 'milik S1' \
    S1 'scripts/*' 'alat' \
    S2 'b/*' 'milik S2' \
    S2 'b2.txt' '' \
    G1 'g/*' 'gerbang integrasi' \
    S3 'x3/*' 'harness' \
    S3 '!x3/milik-s2*' 'pengecualian: milik S2' \
    S3 '!shared/kunci.txt' 'pengecualian atas baris *' \
    S3b 'n3b/*' 'O4 gelombang 2 M5' \
    S5a 'n5a/*' 'tahap terbelah' \
    S6b 'n6b/*' 'tahap terbelah' \
    S18 'n18/*' '' \
    B0 'bench/*' 'pengukuran dasar' \
    ORCH '*' 'orchestrator' \
    >docs/m5/owners.tsv
# Tabel M4 (hanya lewat COMMIT_OWN_OWNERS sejak M5): tahap S17 tidak ada di tabel bawaan.
printf '%s\t%s\t%s\n' \
    '*' 'shared/*' 'bersama' \
    S17 'm4only/*' 'tahap M4' \
    >docs/m4/owners.tsv
printf '# komentar\n\n' >docs/m3/owners.tsv
# Tabel M3 (hanya lewat COMMIT_OWN_OWNERS): tahap S24 tidak ada di tabel M4.
printf '%s\t%s\t%s\n' \
    '*' 'shared/*' 'bersama' \
    S1 'a/*' 'milik S1' \
    S24 'm3only/*' 'tahap M3' \
    >>docs/m3/owners.tsv
echo satu >a/x.txt
echo dua >b/y.txt
echo tiga >shared/z.txt
echo hapus >a/hapus.txt
git add -A
git commit -q -m awal
co=$repo/scripts/commit-own.sh
msg=$work/pesan.txt
printf 'FR-UJI-1: pesan uji\n\nbadan pesan\n' >"$msg"

# 1. Commit path milik sendiri; perubahan tahap lain tetap belum di-commit.
echo satu-ubah >a/x.txt
echo dua-ubah >b/y.txt
base=$(git rev-parse HEAD)
check "S1 commit a/x.txt" "$co" -s S1 -m "$msg" -- a/x.txt >/dev/null
check "HEAD maju satu commit dengan parent basis" test "$(git rev-parse HEAD~1)" = "$base"
check "commit hanya memuat a/x.txt" test "$(git show --name-only --format= HEAD)" = "a/x.txt"
check "b/y.txt tetap berubah di working tree" test "$(git status --short -- b/y.txt)" = " M b/y.txt"
check "a/x.txt bersih setelah commit (index selaras)" test -z "$(git status --short -- a/x.txt)"

# 2. Path di luar kepemilikan ditolak, HEAD tetap.
before=$(git rev-parse HEAD)
if "$co" -s S1 -m "$msg" -- b/y.txt 2>/dev/null; then ko "S1 menolak b/y.txt"; else ok "S1 menolak b/y.txt"; fi
check "HEAD tidak berubah setelah penolakan" test "$(git rev-parse HEAD)" = "$before"
if "$co" -s S1 -m "$msg" -- a b 2>/dev/null; then ko "campuran milik+asing ditolak"; else ok "campuran milik+asing ditolak"; fi

# 3. Normalisasi S02, path bersama, penghapusan.
echo tiga-ubah >shared/z.txt
check "S02 commit b/y.txt + shared/z.txt" "$co" -s S02 -m "$msg" -- b/y.txt shared/z.txt >/dev/null
check "commit S2 memuat dua path" test "$(git show --name-only --format= HEAD | sort | tr '\n' ' ')" = "b/y.txt shared/z.txt "
rm a/hapus.txt
check "S1 commit penghapusan" "$co" -s S1 -m "$msg" -- a/hapus.txt >/dev/null
check "a/hapus.txt hilang dari HEAD" test -z "$(git ls-tree HEAD a/hapus.txt)"
check "tidak ada sisa status untuk a/hapus.txt" test -z "$(git status --short -- a/hapus.txt)"

# 4. Pesan beratribusi ditolak; tidak ada perubahan ditolak; tahap tak dikenal ditolak.
printf 'FR-UJI-1: x\n\nCo-Authored-By: Bot <noreply@anthropic.com>\n' >"$work/atribusi.txt"
echo satu-lagi >a/x.txt
if "$co" -s S1 -m "$work/atribusi.txt" -- a/x.txt 2>/dev/null; then ko "atribusi ditolak"; else ok "atribusi ditolak"; fi
if "$co" -s S1 -m "$msg" -- a/tidak-ada-perubahan 2>/dev/null; then ko "pathspec kosong ditolak"; else ok "pathspec kosong ditolak"; fi
if "$co" -s S99X -m "$msg" -- a/x.txt 2>/dev/null; then ko "tahap tak dikenal ditolak"; else ok "tahap tak dikenal ditolak"; fi
# Tahap gerbang G<N> (G01 = G1) memakai baris G1 sendiri; S1 tidak mewarisi milik G1.
mkdir -p g && echo gerbang >g/w.txt
if "$co" -s S1 -m "$msg" -- g/w.txt 2>/dev/null; then ko "S1 menolak g/w.txt"; else ok "S1 menolak g/w.txt"; fi
check "G01 commit g/w.txt" "$co" -s G01 -m "$msg" -- g/w.txt >/dev/null
check "g/w.txt ada di HEAD" test "$(git show HEAD:g/w.txt)" = "gerbang"
if "$co" -s G2 -m "$msg" -- a/x.txt 2>/dev/null; then ko "gerbang tanpa baris ditolak"; else ok "gerbang tanpa baris ditolak"; fi
before=$(git rev-parse HEAD)
check "dry-run lulus pemeriksaan" "$co" -s S1 -m "$msg" --dry-run -- a/x.txt >/dev/null
check "HEAD tetap setelah dry-run" test "$(git rev-parse HEAD)" = "$before"
git checkout -q -- a/x.txt

# 4b. Entri index utama tahap lain (sudah di-stage) tidak disentuh.
echo dua-staged >b/y.txt
git add -- b/y.txt
echo satu-staged >a/x.txt
check "S1 commit saat index utama memuat stage S2" "$co" -s S1 -m "$msg" -- a/x.txt >/dev/null
check "b/y.txt tetap ter-stage" test "$(git status --short -- b/y.txt)" = "M  b/y.txt"
check "commit tidak memuat b/y.txt" test "$(git show --name-only --format= HEAD)" = "a/x.txt"
git reset -q -- b/y.txt
git checkout -q -- b/y.txt

# 5. HEAD bergeser di tengah (commit biasa tanpa kunci) -> CAS gagal -> ulang.
echo b2 >b2.txt
echo satu-geser >a/x.txt
base=$(git rev-parse HEAD)
COMMIT_OWN_TEST_DELAY=2 "$co" -s S1 -m "$msg" -- a/x.txt >"$work/geser.log" 2>&1 &
pid=$!
sleep 1
git add -- b2.txt
git commit -q -m "commit biasa di tengah" -- b2.txt
wait "$pid" && rc=0 || rc=$?
check "commit-own sukses setelah HEAD bergeser" test "$rc" -eq 0
check "pesan ulang tercatat" grep -q "HEAD bergeser" "$work/geser.log"
check "commit biasa tetap di riwayat" git merge-base --is-ancestor "$(git log --format=%H -1 --grep='commit biasa di tengah')" HEAD
check "b2.txt ada di HEAD" test -n "$(git ls-tree HEAD b2.txt)"
check "a/x.txt baru ada di HEAD" test "$(git show HEAD:a/x.txt)" = "satu-geser"
check "riwayat linear sejak basis (2 commit)" test "$(git rev-list --count "$base"..HEAD)" -eq 2

# 6. Dua proses paralel untuk tahap berbeda: keduanya masuk, tidak ada yang tertimpa.
base=$(git rev-parse HEAD)
for i in 1 2 3 4 5; do
    echo "s1-$i" >"a/p$i.txt"
    echo "s2-$i" >"b/q$i.txt"
done
pids=()
for i in 1 2 3 4 5; do
    COMMIT_OWN_TEST_DELAY=0.2 "$co" -s S1 -m "$msg" -- "a/p$i.txt" >/dev/null 2>"$work/par-a$i.log" &
    pids+=($!)
    COMMIT_OWN_TEST_DELAY=0.2 "$co" -s S2 -m "$msg" -- "b/q$i.txt" >/dev/null 2>"$work/par-b$i.log" &
    pids+=($!)
done
prc=0
for p in "${pids[@]}"; do wait "$p" || prc=1; done
check "10 commit paralel sukses" test "$prc" -eq 0
check "10 commit baru, linear" test "$(git rev-list --count "$base"..HEAD)" -eq 10
check "tidak ada merge" test "$(git rev-list --merges --count "$base"..HEAD)" -eq 0
allin=1
for i in 1 2 3 4 5; do
    [[ $(git show "HEAD:a/p$i.txt" 2>/dev/null) == "s1-$i" ]] || allin=0
    [[ $(git show "HEAD:b/q$i.txt" 2>/dev/null) == "s2-$i" ]] || allin=0
done
check "semua file paralel ada di HEAD" test "$allin" -eq 1
check "working tree bersih setelah paralel" test -z "$(git status --short)"
# Setiap commit hanya menyentuh satu file (tidak ada commit yang membalik file lain).
single=1
while read -r c; do
    [[ $(git show --name-only --format= "$c" | wc -l) -eq 1 ]] || single=0
done < <(git rev-list "$base"..HEAD)
check "setiap commit paralel hanya satu file" test "$single" -eq 1

# 7. File bersama dengan hunk dua tahap: S1 meng-commit hunk-nya saja lewat --patch.
printf 'baris1\nbaris2\nbaris3\nbaris4\nbaris5\nbaris6\nbaris7\nbaris8\n' >shared/lib.txt
git add -- shared/lib.txt
git commit -q -m "lib awal" -- shared/lib.txt
printf 'baris1\nS1-mod\nbaris2\nbaris3\nbaris4\nbaris5\nbaris6\nbaris7\nS2-mod\nbaris8\n' >shared/lib.txt
git diff -U1 -- shared/lib.txt >"$work/full.patch"
# Hanya hunk pertama (S1).
awk '/^@@/{n++} n<2' "$work/full.patch" >"$work/s1.patch"
base=$(git rev-parse HEAD)
check "S1 commit hunk lewat --patch" "$co" -s S1 -m "$msg" --patch "$work/s1.patch" >/dev/null
check "HEAD memuat hunk S1 saja" test "$(git show HEAD:shared/lib.txt | tr '\n' ' ')" = "baris1 S1-mod baris2 baris3 baris4 baris5 baris6 baris7 baris8 "
check "working tree tetap memuat hunk S2" grep -q "S2-mod" shared/lib.txt
check "sisa diff hanya hunk S2" test "$(git diff -- shared/lib.txt | grep -c '^+S')" -eq 1
check "index utama selaras dengan HEAD" test -z "$(git diff --cached -- shared/lib.txt)"
check "S2 commit sisanya" "$co" -s S2 -m "$msg" -- shared/lib.txt >/dev/null
check "dua commit sejak basis, file lengkap" test "$(git rev-list --count "$base"..HEAD):$(git show HEAD:shared/lib.txt | grep -c mod)" = "2:2"
# Patch ke path di luar kepemilikan ditolak.
echo "b-ubah" >b/y.txt
git diff -- b/y.txt >"$work/b.patch"
if "$co" -s S1 -m "$msg" --patch "$work/b.patch" 2>/dev/null; then ko "patch path asing ditolak"; else ok "patch path asing ditolak"; fi
git checkout -q -- b/y.txt

# 8. Tabel bawaan docs/m5/owners.tsv (M5-D6), nama tahap M4 dan M5 (S3b), pengecualian `!`, tabel M4 dan M3 lewat
#    COMMIT_OWN_OWNERS.
mkdir -p n5a n6b n18 bench x3 m3only m4only n3b
echo s3b >n3b/f.txt
echo m4 >m4only/f.txt
echo s5a >n5a/f.txt
echo s6b >n6b/f.txt
echo s18 >n18/f.txt
echo b0 >bench/f.txt
echo s3 >x3/milik-s3.txt
echo s2 >x3/milik-s2-fs.txt
echo kunci >shared/kunci.txt
echo m3 >m3only/f.txt
echo fix >g/fix.txt
dry() { # dry <tahap> <path>: nama tahap kanonis dari keluaran --dry-run (kosong bila ditolak)
    "$co" -s "$1" -m "$msg" --dry-run -- "$2" 2>/dev/null | sed -n 's/^commit-own: dry-run \([^,]*\),.*/\1/p'
}
rejected() { # rejected <pola-pesan> <tahap> <path>: ditolak dan stderr memuat pola
    local out
    if out=$("$co" -s "$2" -m "$msg" --dry-run -- "$3" 2>&1); then return 1; fi
    [[ $out == *"$1"* ]] || { echo "     pesan: $out"; return 1; }
}
check "S5a diterima dari tabel bawaan" test "$(dry S5a n5a/f.txt)" = S5a
check "S3b diterima dari tabel bawaan (M5)" test "$(dry S3b n3b/f.txt)" = S3b
check "S03B dinormalkan ke S3b" test "$(dry S03B n3b/f.txt)" = S3b
check "s3b dinormalkan ke S3b" test "$(dry s3b n3b/f.txt)" = S3b
check "S3b mendapat baris bersama tanpa mewarisi pengecualian S3" test "$(dry S3b shared/kunci.txt)" = S3b
check "S3b menolak path S3 (baris S3 tidak diwarisi)" rejected "di luar kepemilikan S3b" S3b x3/milik-s3.txt
check "S3 menolak path S3b" rejected "di luar kepemilikan S3" S3 n3b/f.txt
check "S05A dinormalkan ke S5a" test "$(dry S05A n5a/f.txt)" = S5a
check "s5a dinormalkan ke S5a" test "$(dry s5a n5a/f.txt)" = S5a
check "S6b diterima" test "$(dry S6b n6b/f.txt)" = S6b
check "S018 dinormalkan ke S18" test "$(dry S018 n18/f.txt)" = S18
check "B0 diterima" test "$(dry B0 bench/f.txt)" = B0
check "b0 dinormalkan ke B0" test "$(dry b0 bench/f.txt)" = B0
check "ORCH diterima untuk path mana pun" test "$(dry ORCH m3only/f.txt)" = ORCH
check "G1-fix memakai baris G1" test "$(dry G1-fix g/fix.txt)" = G1-fix
check "G01-FIX dinormalkan ke G1-fix" test "$(dry G01-FIX g/fix.txt)" = G1-fix
check "G1-fix tetap mendapat baris bersama" test "$(dry G1-fix shared/kunci.txt)" = G1-fix
check "G1-fix menolak path di luar baris G1" rejected "di luar kepemilikan G1-fix" G1-fix n5a/f.txt
check "G2-fix tanpa baris G2 ditolak" rejected "tahap G2-fix tidak punya baris" G2-fix g/fix.txt
# G<n>-fix-<huruf> (keputusan ORCH sesudah G3, G3-fix-h): baris sendiri + baris G<n>, tanpa baris G<n>-fix.
check "G1-fix-h memakai baris G1" test "$(dry G1-fix-h g/fix.txt)" = G1-fix-h
check "G01-FIX-H dinormalkan ke G1-fix-h" test "$(dry G01-FIX-H g/fix.txt)" = G1-fix-h
check "G01-FIX-C dinormalkan ke G1-fix-c (pola G2-fix-c M5-D6)" test "$(dry G01-FIX-C g/fix.txt)" = G1-fix-c
check "G1-fix-h tetap mendapat baris bersama" test "$(dry G1-fix-h shared/kunci.txt)" = G1-fix-h
check "G1-fix-h menolak path di luar baris G1" rejected "di luar kepemilikan G1-fix-h" G1-fix-h n5a/f.txt
check "G2-fix-h tanpa baris G2 ditolak" rejected "tahap G2-fix-h tidak punya baris" G2-fix-h g/fix.txt
for bad in S0 S00 S100 S5c S5ab S5a-fix S1x B1 B00 G0 G10 G1fix G1-fixx G1-fix- G1-fix-hh G1-fix-1 G1-fixh G1-h \
    S1-fix-h G-1 ORCH2 orch X1 S-1 5a S3bb S3c S3-b 3b; do
    check "nama tahap tidak sah '$bad' ditolak" rejected "tahap tidak dikenal" "$bad" n5a/f.txt
done
check "S5a menolak path S6b (pesan menyebut docs/m5/owners.tsv)" \
    rejected "di luar kepemilikan S5a (docs/m5/owners.tsv)" S5a n6b/f.txt
check "S5a menolak campuran milik + asing" bash -c '! "$1" -s S5a -m "$2" --dry-run -- n5a n6b 2>/dev/null' _ "$co" "$msg"
check "S3 memiliki x3/milik-s3.txt" test "$(dry S3 x3/milik-s3.txt)" = S3
check "pengecualian ! menolak x3/milik-s2-fs.txt untuk S3" rejected "di luar kepemilikan S3" S3 x3/milik-s2-fs.txt
check "pengecualian ! menang atas baris *" rejected "di luar kepemilikan S3" S3 shared/kunci.txt
check "baris * tetap berlaku untuk tahap lain" test "$(dry S1 shared/kunci.txt)" = S1
check "tahap tanpa baris sendiri ditolak walau path bersama" rejected "tahap S8 tidak punya baris di docs/m5/owners.tsv" \
    S8 shared/z.txt
check "S24 (hanya tabel M3) ditolak tabel bawaan" rejected "tahap S24 tidak punya baris di docs/m5/owners.tsv" \
    S24 m3only/f.txt
check "S17 (hanya tabel M4) ditolak tabel bawaan" rejected "tahap S17 tidak punya baris di docs/m5/owners.tsv" \
    S17 m4only/f.txt
check "S17 diterima dengan COMMIT_OWN_OWNERS=docs/m4/owners.tsv" \
    test "$(COMMIT_OWN_OWNERS=docs/m4/owners.tsv dry S17 m4only/f.txt)" = S17
check "tabel M4 menolak path asing (pesan menyebut docs/m4/owners.tsv)" \
    env COMMIT_OWN_OWNERS=docs/m4/owners.tsv bash -c \
    'out=$("$1" -s S17 -m "$2" --dry-run -- n5a/f.txt 2>&1); [[ $? -ne 0 && $out == *"(docs/m4/owners.tsv)"* ]]' \
    _ "$co" "$msg"
check "tabel M4 menolak S3b (tanpa baris)" env COMMIT_OWN_OWNERS=docs/m4/owners.tsv bash -c \
    '! "$1" -s S3b -m "$2" --dry-run -- n3b/f.txt 2>/dev/null' _ "$co" "$msg"
base=$(git rev-parse HEAD)
check "S24 commit dengan COMMIT_OWN_OWNERS=docs/m3/owners.tsv" \
    env COMMIT_OWN_OWNERS=docs/m3/owners.tsv "$co" -s S24 -m "$msg" -- m3only/f.txt >/dev/null
check "commit tabel M3 hanya memuat m3only/f.txt" \
    test "$(git rev-list --count "$base"..HEAD):$(git show --name-only --format= HEAD)" = "1:m3only/f.txt"
check "tabel M3 menolak path asing (pesan menyebut docs/m3/owners.tsv)" \
    env COMMIT_OWN_OWNERS=docs/m3/owners.tsv bash -c \
    'out=$("$1" -s S24 -m "$2" --dry-run -- n5a/f.txt 2>&1); [[ $? -ne 0 && $out == *"(docs/m3/owners.tsv)"* ]]' \
    _ "$co" "$msg"
check "tabel M3 menolak S5a" env COMMIT_OWN_OWNERS=docs/m3/owners.tsv bash -c \
    '! "$1" -s S5a -m "$2" --dry-run -- n5a/f.txt 2>/dev/null' _ "$co" "$msg"
echo s1-lagi >a/x.txt
check "COMMIT_OWN_OWNERS absolut: S1 lewat tabel M3" \
    test "$(COMMIT_OWN_OWNERS="$repo/docs/m3/owners.tsv" dry S1 a/x.txt)" = S1
git checkout -q -- a/x.txt
check "COMMIT_OWN_OWNERS tidak ada ditolak" bash -c \
    'COMMIT_OWN_OWNERS=docs/m9/owners.tsv "$1" -s S1 -m "$2" --dry-run -- a 2>&1 | grep -q "tabel kepemilikan tidak ada"' \
    _ "$co" "$msg"
mv docs/m5/owners.tsv "$work/m5-owners.tsv"
check "tanpa docs/m5/owners.tsv tidak jatuh ke tabel M4 atau M3" rejected "tabel kepemilikan tidak ada" S1 a
check "tanpa docs/m5/owners.tsv: tahap tabel M4 juga ditolak" rejected "tabel kepemilikan tidak ada" S17 m4only/f.txt
mv "$work/m5-owners.tsv" docs/m5/owners.tsv
base=$(git rev-parse HEAD)
check "S05a commit nyata dengan tabel bawaan" "$co" -s S05a -m "$msg" -- n5a/f.txt >/dev/null
check "commit S5a hanya memuat n5a/f.txt" \
    test "$(git rev-list --count "$base"..HEAD):$(git show --name-only --format= HEAD)" = "1:n5a/f.txt"
rm -rf n6b n18 bench x3 n3b m4only g/fix.txt shared/kunci.txt
check "working tree bersih setelah kasus 8" test -z "$(git status --short)"

# 9. Tabel nyata docs/m5/owners.tsv gelombang 5 (regenerasi ORCH sesudah G4, M5-D22 c, K-M5-66): baris bersama `*`,
#    ORCH `*`, S26 persis dari butir "Pemilik" plan bagian 3.2 ditambah handoff-s26.md dan baris tabel plan bagian 9
#    yang memberi path ke S26 (THIRD_PARTY_NOTICES.md, hunk pemeriksaan akhir docs/stubs.md), G4 `*` (dipertahankan
#    untuk gladi resik M5 ulang sesudah G4-fix, K-M5-66 butir 6), dan G5 `*` (perbaikan integrasi kecil S26b, plan
#    bagian 3.3). S26a dan S26b commit dengan `-s S26`: commit-own.sh menormalkan S26a/S26b menjadi tahap tersendiri
#    yang tidak punya baris, jadi keduanya ditolak (pola S18a/S18b M4). Tahap gelombang 1-4 (S1..S25, S3b), G1..G3,
#    G1-fix*, G2-fix*, G3-fix*, termasuk lajur G3-fix-u/j/h, dan tahap M4 tidak punya baris. Lajur G4-fix-h, G4-fix-u,
#    dan G4-fix-j (ORCH pasca-G4, K-M5-79) memakai barisnya sendiri ditambah baris G4 `*`, jadi batasnya ditegakkan
#    pengecualian `!`: satu per pola S26 kecuali hunk lajur itu (G4-fix-h scripts/ci.sh, G4-fix-u dan G4-fix-j
#    docs/stubs.md) dan satu per dokumen kendali ORCH; G4-fix polos (tidak dipakai) mendapat semua pengecualian itu;
#    G4-fix-<huruf> lain tetap hanya baris G4; G5-fix memakai baris G5. Path yang hanya disebut rincian tahap, syarat
#    selesai, atau keputusan (uji runner mode laporan, kasus 7 ci-parallel-test.sh, berkas harga cost.py) tidak diberikan
#    ke S26 (pola cb22615); docs/m5/gaps.md (K-M5-64) ditambah S26a dengan izin orchestrator (commit -s ORCH). Kasus ini terikat ke isi tabel gelombang 5; perbarui bersama
#    regenerasi tabel berikutnya (M5-D22 c). ORCH pasca-gladi (20 Des 2026, K-M5-82 b dan d) menambah tiga baris hunk:
#    G4-fix-h scenarios/write/user/self_settings.yaml (G4-C opsi a; berkas di bawah baris G4-fix-u
#    scenarios/write/user/*), G4-fix-j crates/karat-doc/src/validate.rs (cast_fieldtype) dan
#    crates/karat-desk/src/www/settings.rs (cint_or). ORCH catat verifikasi (20 Des 2026, K-M5-84 dan K-M5-86,
#    review-g4 bagian 6) menambah hunk G4-fix-u crates/karat-doc/src/lifecycle.rs, share.rs, docshare.rs, dan
#    docs/adr/0003-stub-m1-melewati-m4.md bagian "Perluasan K-M5-70" (pengecualian `!` G4-fix-u untuk berkas itu
#    dicabut; pemilik berkas tetap S26, pola hunk G4-fix-h scripts/ci.sh), serta hunk G4-fix-j
#    crates/karat-core/src/cast.rs, crates/karat-doc/src/load.rs, crates/karat-doc/src/defaults.rs, dan
#    crates/karat-meta/src/loader.rs.
cp "$src_dir/../docs/m5/owners.tsv" docs/m5/owners-real.tsv
real=docs/m5/owners-real.tsv
# Path milik S26 (satu contoh per baris S26; docs/bench/* juga melewati `/`).
s26_paths=(
    scripts/ci.sh e2e/scripts/run-tagged.sh scripts/check-m5-docs.sh docs/m5/report.md docs/bench.md
    docs/bench/20261221T000000Z.tsv docs/bench/m5/rincian.tsv CHANGELOG.md CLAUDE.md docs/spec-errata.md
    docs/upstream-map.md docs/adr/0003-stub-m1-melewati-m4.md THIRD_PARTY_NOTICES.md docs/stubs.md docs/m5/handoff-s26.md
)
# File bersama (`*`, plan bagian 9): hanya hunk milik tahap.
shared_paths=(
    docs/stubs.md docs/deviations.md crates/karat-cli/src/lib.rs crates/karat-desk/src/lib.rs crates/karat-core/src/lib.rs
    crates/karat-desk/src/www/mod.rs crates/karat-doc/src/controller.rs crates/karat-doc/src/virtuals.rs
    crates/karat-doc/src/doc_events.rs
)
# Path bukan milik S26: berkas tahap gelombang 4 dan lajur G3-fix yang sudah ditutup, path ORCH, handoff tahap lain dan
# review G4, path harness yang mungkin disentuh G4-fix, dan celah gelombang 5 yang sengaja tidak diberikan (uji runner
# mode laporan, ci-parallel-test.sh kasus 7 bawaan MILESTONE, berkas harga cost.py, bawaan e2e-karat.sh,
# docs/difftest.md).
foreign_paths=(
    crates/karat-cli/src/admin/set_config.rs crates/karat-desk/src/backups.rs crates/karat-http/src/pipeline.rs
    scripts/acceptance5.sh scripts/ci-acceptance-map.tsv crates/karat-cli/tests/admin.rs
    scenarios/read/backups/route_forbidden.yaml crates/karat-core/src/dateutil/parser.rs crates/karat-core/src/sqlparse.rs
    crates/karat-core/src/pyre.rs crates/karat-doc/src/validate.rs crates/karat-desk/src/www/redirect.rs
    scenarios/write/www/redirect_regex.yaml crates/karat-desk/Cargo.toml e2e/tests/desk-sweep-m5.spec.ts
    e2e/tests/helpers.ts e2e/tests/data/fixtures.json e2e/playwright.config.ts crates/karat-cli/tests/stub_registry.rs
    crates/karat-cli/tests/oracle_methods.rs scripts/report/ci-stats.py scripts/bench.sh scripts/bench_summary.py
    scenarios/read/bench/points.yaml Makefile crates/karat-desk/src/user_admin/account.rs
    crates/karat-core/src/markdown/emphasis.rs crates/karat-desk/src/timeline/form_utils.rs crates/karat-jobs/src/scheduler.rs
    crates/karat-cli/src/restore.rs crates/karat-cli/src/mariadb.rs crates/karat-difftest/src/runner.rs
    crates/karat-difftest/src/suite.rs crates/karat-difftest/src/logattr.rs scripts/difftest.sh scenarios/write/dbdiff.yaml
    crates/karat-doc/src/lifecycle.rs
    docs/m5/decisions.md docs/m5/interfaces.md docs/m5/handoff-keputusan.md docs/m5/workflows.tsv docs/m5/plan.md
    Cargo.toml Cargo.lock deny.toml docs/deps.md scripts/res-lock.sh
    docs/m5/handoff-s25.md docs/m5/handoff-s24.md docs/m5/handoff-wave4.md docs/m5/handoff-g3fixh.md docs/m5/review-g4.md
    docs/m5/handoff-g4fix.md
    scripts/ci-e2e-report-test.sh scripts/ci-parallel-test.sh scripts/report/cost.py
    scripts/report/prices-20261221.json scripts/e2e-karat.sh docs/difftest.md zz/acak.txt
)
# Contoh path lajur G4-fix (K-M5-79): diterima untuk lajurnya (baris sendiri, hunk, atau baris `*`).
h_ok=(
    crates/karat-difftest/src/schema.rs crates/karat-difftest/src/suite.rs crates/karat-difftest/tests/g4fixh_isolasi.rs
    scripts/difftest.sh scripts/harness.sh scripts/ci.sh scripts/ci-parallel-test.sh scripts/report/ci-stats.py
    scripts/bench_summary.py scripts/bench.sh crates/karat-cli/tests/stub_registry.rs oracle/scripts/oracle_cache_clear.sh
    docs/difftest.md docs/m5/ci.md scenarios/write/custom_field/rename_fieldname.yaml scenarios/write/auth/login_lockout.yaml
    scenarios/write/harness/isolasi_optin.yaml docs/deviations.md docs/m5/handoff-g4fixh.md
    scenarios/write/user/self_settings.yaml
)
u_ok=(
    crates/karat-desk/src/user_admin/account.rs crates/karat-desk/src/timeline/form_utils.rs crates/karat-desk/src/form/load.rs
    crates/karat-desk/src/handler.rs crates/karat-doc/src/ops.rs crates/karat-doc/src/guard.rs
    crates/karat-doc/src/user/validate.rs crates/karat-doc/src/error_log.rs crates/karat-auth/src/login.rs
    crates/karat-desk/tests/g4fixu_reset_password_db.rs scenarios/read/timeline/get_next.yaml
    scenarios/write/role/replicate_role.yaml scenarios/auth/sign_up_disabled.yaml docs/stubs.md docs/deviations.md
    docs/m5/users.md docs/m5/handoff-g4fixu.md crates/karat-doc/src/user/update.rs crates/karat-doc/src/lifecycle.rs
    crates/karat-doc/src/share.rs crates/karat-doc/src/docshare.rs docs/adr/0003-stub-m1-melewati-m4.md
    crates/karat-desk/src/form/save.rs
)
j_ok=(
    crates/karat-core/src/pyre.rs crates/karat-doc/src/website_settings.rs crates/karat-desk/src/www/redirect.rs
    crates/karat-desk/tests/data/redirect_regex_corpus.jsonl scenarios/write/www/redirect_ignorecase.yaml
    crates/karat-core/src/markdown/mod.rs crates/karat-core/src/pystr.rs crates/karat-cli/src/admin/config_cmd.rs
    crates/karat-cli/src/restore.rs crates/karat-jobs/src/queue.rs crates/karat-core/Cargo.toml Cargo.lock docs/deps.md
    docs/stubs.md docs/deviations.md docs/m5/handoff-g4fixj.md crates/karat-doc/src/validate.rs
    crates/karat-desk/src/www/settings.rs crates/karat-core/src/pyre_regex.rs crates/karat-cli/src/admin/literal.rs
    crates/karat-core/src/cast.rs crates/karat-doc/src/load.rs crates/karat-doc/src/defaults.rs
    crates/karat-meta/src/loader.rs
)
# Dokumen kendali ORCH yang dikecualikan dari semua G4-fix* (M5-D22 d); owners.tsv sendiri diuji terpisah di bawah.
orch_docs=(
    docs/m5/decisions.md docs/m5/plan.md docs/m5/interfaces.md docs/m5/handoff-keputusan.md docs/m5/workflows.tsv
    docs/m5/review-g4.md
)
real_paths=("${s26_paths[@]}" "${shared_paths[@]}" "${foreign_paths[@]}" docs/m5/gaps.md)
declare -A seen_path=()
for p in "${real_paths[@]}"; do seen_path[$p]=1; done
for p in "${h_ok[@]}" "${u_ok[@]}" "${j_ok[@]}"; do
    [[ -n ${seen_path[$p]:-} ]] || { real_paths+=("$p"); seen_path[$p]=1; }
done
for p in "${real_paths[@]}"; do
    mkdir -p "$(dirname "$p")"
    echo "$p" >"$p"
done
dry_real() { # dry_real <tahap> <path>: seperti dry, dengan tabel nyata
    COMMIT_OWN_OWNERS=$real "$co" -s "$1" -m "$msg" --dry-run -- "$2" 2>/dev/null |
        sed -n 's/^commit-own: dry-run \([^,]*\),.*/\1/p'
}
rejected_real() { # rejected_real <pola-pesan> <tahap> <path>: seperti rejected, dengan tabel nyata
    local out
    if out=$(COMMIT_OWN_OWNERS=$real "$co" -s "$2" -m "$msg" --dry-run -- "$3" 2>&1); then return 1; fi
    [[ $out == *"$1"* ]] || { echo "     pesan: $out"; return 1; }
}
# Contoh wajib regenerasi gelombang 5 (tahap "ORCH owners gelombang 5" butir 2).
check "tabel nyata: S26 diterima untuk docs/m5/report.md" test "$(dry_real S26 docs/m5/report.md)" = S26
check "tabel nyata: S22 ditolak (gelombang 4 selesai, tanpa baris)" \
    rejected_real "tahap S22 tidak punya baris" S22 crates/karat-cli/src/admin/set_config.rs
# ORCH, G4 (dipertahankan, K-M5-66), dan G5 (plan bagian 3.3) diterima untuk path apa pun, termasuk owners.tsv nyata.
for p in "${real_paths[@]}"; do
    check "tabel nyata: ORCH diterima untuk $p" test "$(dry_real ORCH "$p")" = ORCH
    check "tabel nyata: G4 diterima untuk $p" test "$(dry_real G4 "$p")" = G4
    check "tabel nyata: G5 diterima untuk $p" test "$(dry_real G5 "$p")" = G5
done
check "tabel nyata: S026 dinormalkan ke S26" test "$(dry_real S026 docs/m5/handoff-s26.md)" = S26
check "tabel nyata: s26 dinormalkan ke S26" test "$(dry_real s26 CHANGELOG.md)" = S26
check "tabel nyata: G04 dinormalkan ke G4" test "$(dry_real G04 zz/acak.txt)" = G4
check "tabel nyata: g05 dinormalkan ke G5" test "$(dry_real g05 zz/acak.txt)" = G5
# Tahap gelombang 1-4, gerbang G1..G3 yang sudah ditutup, G<n>-fix* gelombang sebelumnya termasuk lajur G3-fix-u/j/h,
# tahap M4, S26a/S26b (commit dengan -s S26), S27, dan G6 ditolak (tanpa baris).
for gone in S1 S2 S3 S3b S4 S5 S6 S7 S8 S9 S10 S11 S12 S13 S14 S15 S16 S17 S18 S19 S20 S21 S22 S23 S24 S25 G1 G2 G3 \
    G1-fix G1-fix-b G2-fix G2-fix-b G2-fix-c G3-fix G3-fix-a G3-fix-c G3-fix-d G3-fix-u G3-fix-j G3-fix-h S5a S6b B0 \
    S26a S26b S27 G6 G6-fix; do
    check "tabel nyata: $gone ditolak (tanpa baris)" rejected_real "tahap $gone tidak punya baris" "$gone" zz/acak.txt
done
check "tabel nyata: S26A dinormalkan ke S26a dan ditolak (tanpa baris; S26a commit dengan -s S26)" \
    rejected_real "tahap S26a tidak punya baris" S26A docs/m5/report.md
check "tabel nyata: s026b dinormalkan ke S26b dan ditolak (tanpa baris; S26b commit dengan -s S26)" \
    rejected_real "tahap S26b tidak punya baris" s026b scripts/ci.sh
check "tabel nyata: G03-FIX-U dinormalkan ke G3-fix-u dan ditolak (lajur gelombang 4 ditutup)" \
    rejected_real "tahap G3-fix-u tidak punya baris" G03-FIX-U crates/karat-desk/src/user_admin/account.rs
# G4-fix dan G4-fix-<huruf> memakai baris G4 selama baris itu ada (M4-D20, diwarisi M5), termasuk path S26, sampai ORCH
# menambah baris G4-fix ber-pengecualian `!` (M5-D22 c); G5-fix memakai baris G5.
check "tabel nyata: G4-fix memakai baris G4" test "$(dry_real G4-fix zz/acak.txt)" = G4-fix
check "tabel nyata: G04-FIX dinormalkan ke G4-fix" test "$(dry_real G04-FIX crates/karat-difftest/src/suite.rs)" = G4-fix
check "tabel nyata: g4-fix-A dinormalkan ke G4-fix-a dan memakai baris G4" \
    test "$(dry_real g4-fix-A scripts/difftest.sh)" = G4-fix-a
check "tabel nyata: G4-fix polos ditolak untuk path S26 scripts/ci.sh (pengecualian !, K-M5-79)" \
    rejected_real "di luar kepemilikan G4-fix" G4-fix scripts/ci.sh
check "tabel nyata: G4-fix-a (bukan lajur K-M5-79) tetap hanya memakai baris G4" \
    test "$(dry_real G4-fix-a scripts/ci.sh)" = G4-fix-a
# Lajur G4-fix-h/u/j (ORCH pasca-G4, K-M5-79): diterima di path lajurnya, ditolak di path S26 yang bukan hunk-nya dan
# di dokumen kendali ORCH; G4-fix polos ditolak di semua path S26 dan dokumen kendali ORCH.
for p in "${h_ok[@]}"; do
    check "tabel nyata: G4-fix-h diterima untuk $p" test "$(dry_real G4-fix-h "$p")" = G4-fix-h
done
for p in "${u_ok[@]}"; do
    check "tabel nyata: G4-fix-u diterima untuk $p" test "$(dry_real G4-fix-u "$p")" = G4-fix-u
done
for p in "${j_ok[@]}"; do
    check "tabel nyata: G4-fix-j diterima untuk $p" test "$(dry_real G4-fix-j "$p")" = G4-fix-j
done
check "tabel nyata: G04-FIX-H dinormalkan ke G4-fix-h" test "$(dry_real G04-FIX-H scripts/difftest.sh)" = G4-fix-h
check "tabel nyata: g4-fix-U dinormalkan ke G4-fix-u" test "$(dry_real g4-fix-U crates/karat-doc/src/ops.rs)" = G4-fix-u
for p in "${s26_paths[@]}" "${orch_docs[@]}"; do
    if [[ $p != scripts/ci.sh ]]; then
        check "tabel nyata: G4-fix-h ditolak untuk $p" rejected_real "di luar kepemilikan G4-fix-h" G4-fix-h "$p"
    fi
    if [[ $p != docs/stubs.md ]]; then
        if [[ $p != docs/adr/0003-stub-m1-melewati-m4.md ]]; then
            check "tabel nyata: G4-fix-u ditolak untuk $p" rejected_real "di luar kepemilikan G4-fix-u" G4-fix-u "$p"
        fi
        check "tabel nyata: G4-fix-j ditolak untuk $p" rejected_real "di luar kepemilikan G4-fix-j" G4-fix-j "$p"
    fi
    check "tabel nyata: G4-fix polos ditolak untuk $p" rejected_real "di luar kepemilikan G4-fix" G4-fix "$p"
done
check "tabel nyata: G4-fix-h ditolak untuk docs/stubs.md (tanpa baris ID stub)" \
    rejected_real "di luar kepemilikan G4-fix-h" G4-fix-h docs/stubs.md
check "tabel nyata: G4-fix-u ditolak untuk scripts/ci.sh (hunk hanya G4-fix-h)" \
    rejected_real "di luar kepemilikan G4-fix-u" G4-fix-u scripts/ci.sh
check "tabel nyata: G4-fix-j ditolak untuk scripts/ci.sh (hunk hanya G4-fix-h)" \
    rejected_real "di luar kepemilikan G4-fix-j" G4-fix-j scripts/ci.sh
check "tabel nyata: G4-fix-j ditolak untuk ADR 0003 (hunk hanya G4-fix-u, K-M5-84)" \
    rejected_real "di luar kepemilikan G4-fix-j" G4-fix-j docs/adr/0003-stub-m1-melewati-m4.md
check "tabel nyata: G4-fix-h ditolak untuk ADR 0003 (hunk hanya G4-fix-u, K-M5-84)" \
    rejected_real "di luar kepemilikan G4-fix-h" G4-fix-h docs/adr/0003-stub-m1-melewati-m4.md
check "tabel nyata: G5-fix memakai baris G5" test "$(dry_real G5-fix zz/acak.txt)" = G5-fix
# Kepemilikan S26 (plan bagian 3.2 "Pemilik", baris tabel bagian 9) dan file bersama `*`.
# docs/m5/gaps.md (K-M5-64) bukan pola S26 plan, jadi tidak ikut pengecualian `!` lajur G4-fix (baris G4 `*` tetap).
for p in "${s26_paths[@]}" "${shared_paths[@]}" docs/m5/gaps.md; do
    check "tabel nyata: S26 diterima untuk $p" test "$(dry_real S26 "$p")" = S26
done
# Penolakan S26 di path tahap yang sudah ditutup, path ORCH, handoff lain, dan celah yang sengaja tidak diberikan.
for p in "${foreign_paths[@]}"; do
    check "tabel nyata: S26 ditolak untuk $p" rejected_real "di luar kepemilikan S26" S26 "$p"
done
# docs/m5/owners.tsv sendiri hanya milik ORCH (dan G4, G4-fix, G5 lewat baris `*`): salinan sintetis bawaan diubah
# sementara lalu dipulihkan.
echo ubah >>docs/m5/owners.tsv
check "tabel nyata: S26 ditolak untuk docs/m5/owners.tsv" rejected_real "di luar kepemilikan S26" S26 docs/m5/owners.tsv
for st in ORCH G4 G5; do
    check "tabel nyata: $st diterima untuk docs/m5/owners.tsv" test "$(dry_real "$st" docs/m5/owners.tsv)" = "$st"
done
for st in G4-fix G4-fix-h G4-fix-u G4-fix-j; do
    check "tabel nyata: $st ditolak untuk docs/m5/owners.tsv (dokumen kendali ORCH)" \
        rejected_real "di luar kepemilikan $st" "$st" docs/m5/owners.tsv
done
git checkout -q -- docs/m5/owners.tsv
# Bentuk tabel: tahap yang ada, tanpa pengecualian `!`, tanpa kurung kurawal, jumlah baris per tahap (sidik gelombang 5).
check "tabel nyata: tahap = * G4 G4-fix G4-fix-h G4-fix-j G4-fix-u G5 ORCH S26" \
    test "$(awk -F'\t' '!/^#/ && NF { print $1 }' "$real" | LC_ALL=C sort -u | tr '\n' ' ')" = \
    '* G4 G4-fix G4-fix-h G4-fix-j G4-fix-u G5 ORCH S26 '
check "tabel nyata: pengecualian ! hanya di baris G4-fix*" \
    test -z "$(awk -F'\t' '!/^#/ && $2 ~ /^!/ && $1 !~ /^G4-fix(-[hju])?$/' "$real")"
check "tabel nyata: G4-fix polos hanya punya pengecualian !" \
    test -z "$(awk -F'\t' '$1 == "G4-fix" && $2 !~ /^!/' "$real")"
# Himpunan pengecualian ! per lajur persis: pola S26 kecuali hunk lajur, ditambah dokumen kendali ORCH (K-M5-79).
s26_pats=(
    scripts/ci.sh e2e/scripts/run-tagged.sh scripts/check-m5-docs.sh docs/m5/report.md docs/bench.md 'docs/bench/*'
    CHANGELOG.md CLAUDE.md docs/spec-errata.md docs/upstream-map.md docs/adr/0003-stub-m1-melewati-m4.md
    THIRD_PARTY_NOTICES.md docs/stubs.md docs/m5/handoff-s26.md
)
expect_excl() { # expect_excl <pola-yang-tidak-dikecualikan...>: pola ! yang diharapkan, terurut
    local p k skip
    for p in "${s26_pats[@]}" "${orch_docs[@]}" docs/m5/owners.tsv; do
        skip=0
        for k in "$@"; do [[ $p == "$k" ]] && skip=1; done
        ((skip)) || echo "$p"
    done | LC_ALL=C sort | tr '\n' ' '
}
got_excl() { # got_excl <tahap>
    awk -F'\t' -v s="$1" '$1 == s && $2 ~ /^!/ { print substr($2, 2) }' "$real" | LC_ALL=C sort | tr '\n' ' '
}
check "tabel nyata: pengecualian G4-fix-h = S26 kecuali scripts/ci.sh + dokumen kendali ORCH" \
    test "$(got_excl G4-fix-h)" = "$(expect_excl scripts/ci.sh)"
check "tabel nyata: pengecualian G4-fix-u = S26 kecuali docs/stubs.md dan ADR 0003 + dokumen kendali ORCH" \
    test "$(got_excl G4-fix-u)" = "$(expect_excl docs/stubs.md docs/adr/0003-stub-m1-melewati-m4.md)"
check "tabel nyata: pengecualian G4-fix-j = S26 kecuali docs/stubs.md + dokumen kendali ORCH" \
    test "$(got_excl G4-fix-j)" = "$(expect_excl docs/stubs.md)"
check "tabel nyata: pengecualian G4-fix polos = semua S26 + dokumen kendali ORCH" \
    test "$(got_excl G4-fix)" = "$(expect_excl)"
check "tabel nyata: hunk lajur di path S26 bercatatan hunk (G4-fix-h ci.sh, G4-fix-u/j stubs.md, G4-fix-u ADR 0003)" \
    test "$(awk -F'\t' '($1 == "G4-fix-h" && $2 == "scripts/ci.sh" || $1 ~ /^G4-fix-[uj]$/ && $2 == "docs/stubs.md" ||
        $1 == "G4-fix-u" && $2 == "docs/adr/0003-stub-m1-melewati-m4.md") && $3 ~ /^hunk/' "$real" | wc -l)" = 4
check "tabel nyata: hunk K-M5-82 (G4-fix-h self_settings.yaml, G4-fix-j validate.rs dan settings.rs) bercatatan hunk" \
    test "$(awk -F'\t' '($1 == "G4-fix-h" && $2 == "scenarios/write/user/self_settings.yaml" ||
        $1 == "G4-fix-j" && ($2 == "crates/karat-doc/src/validate.rs" || $2 == "crates/karat-desk/src/www/settings.rs")) &&
        $3 ~ /^hunk/ && $3 ~ /K-M5-82/' "$real" | wc -l)" = 3
check "tabel nyata: hunk K-M5-84 (G4-fix-u, 4 path) dan K-M5-86 (G4-fix-j, 4 path) bercatatan hunk" \
    test "$(awk -F'\t' '($1 == "G4-fix-u" && ($2 == "crates/karat-doc/src/lifecycle.rs" ||
        $2 == "crates/karat-doc/src/share.rs" || $2 == "crates/karat-doc/src/docshare.rs" ||
        $2 == "docs/adr/0003-stub-m1-melewati-m4.md") && $3 ~ /K-M5-84/ ||
        $1 == "G4-fix-j" && ($2 == "crates/karat-core/src/cast.rs" || $2 == "crates/karat-doc/src/load.rs" ||
        $2 == "crates/karat-doc/src/defaults.rs" || $2 == "crates/karat-meta/src/loader.rs") && $3 ~ /K-M5-86/) &&
        $3 ~ /^hunk/' "$real" | wc -l)" = 8
for st in G4-fix-h G4-fix-u G4-fix-j; do
    hf=docs/m5/handoff-${st//-/}.md
    hf=${hf/G4fix/g4fix}
    check "tabel nyata: $st punya handoff sendiri ($hf)" \
        test "$(awk -F'\t' -v s="$st" -v h="$hf" '$1 == s && $2 == h' "$real" | wc -l)" = 1
done
check "tabel nyata: tanpa kurung kurawal atau ** di pola" test -z "$(awk -F'\t' '!/^#/ && NF && ($2 ~ /[{}]/ || $2 ~ /\*\*/)' "$real")"
check "tabel nyata: setiap baris data 2-3 kolom" test -z "$(awk -F'\t' '!/^#/ && NF && (NF < 2 || NF > 3)' "$real")"
check "tabel nyata: tanpa baris (tahap, pola) ganda" test -z "$(awk -F'\t' '!/^#/ && NF && seen[$1 FS $2]++' "$real")"
check "tabel nyata: jumlah baris S26 = 15, * = 7, G4 = 1, G5 = 1, ORCH = 1, G4-fix-h = 40, G4-fix-u = 54, G4-fix-j = 61, G4-fix = 21" \
    test "$(for st in S26 '*' G4 G5 ORCH G4-fix-h G4-fix-u G4-fix-j G4-fix; do awk -F'\t' -v s="$st" '$1 == s' "$real" | wc -l; done |
        tr '\n' ' ')" = '15 7 1 1 1 40 54 61 21 '
# Pola S26 persis: 11 path butir "Pemilik" plan bagian 3.2 S26 (`docs/bench/**` ditulis `docs/bench/*`), handoff-s26.md,
# dua baris tabel plan bagian 9 (THIRD_PARTY_NOTICES.md, hunk docs/stubs.md "Akhir: S26"), dan docs/m5/gaps.md (K-M5-64,
# ditambah S26a dengan izin orchestrator; handoff-keputusan bagian 16).
check "tabel nyata: pola S26 = Pemilik plan 3.2 + handoff-s26.md + baris plan bagian 9 + gaps.md K-M5-64" \
    test "$(awk -F'\t' '$1 == "S26" { print $2 }' "$real" | LC_ALL=C sort | tr '\n' ' ')" = \
    "$(printf '%s\n' scripts/ci.sh e2e/scripts/run-tagged.sh scripts/check-m5-docs.sh docs/m5/report.md docs/bench.md \
        'docs/bench/*' CHANGELOG.md CLAUDE.md docs/spec-errata.md docs/upstream-map.md \
        docs/adr/0003-stub-m1-melewati-m4.md docs/m5/handoff-s26.md THIRD_PARTY_NOTICES.md docs/stubs.md docs/m5/gaps.md |
        LC_ALL=C sort | tr '\n' ' ')"
check "tabel nyata: baris S26 dari tabel plan bagian 9 bercatatan plan bagian 9" \
    test "$(awk -F'\t' '$1 == "S26" && ($2 == "THIRD_PARTY_NOTICES.md" || $2 == "docs/stubs.md") && $3 ~ /plan bagian 9/' "$real" | wc -l)" = 2
check "tabel nyata: G4, G5, dan ORCH hanya punya baris *" \
    test "$(awk -F'\t' '($1 == "G4" || $1 == "G5" || $1 == "ORCH") { print $1 ":" $2 }' "$real" | sort | tr '\n' ' ')" = 'G4:* G5:* ORCH:* '
check "tabel nyata: S26 punya handoff sendiri" \
    test "$(awk -F'\t' '$1 == "S26" && $2 == "docs/m5/handoff-s26.md"' "$real" | wc -l)" = 1
check "tabel nyata: baris hunk file bersama bercatatan hunk" test -z "$(awk -F'\t' '!/^#/ && $1 != "*" &&
    ($2 == "docs/stubs.md" || $2 == "docs/deviations.md") && $3 !~ /^hunk|, hunk/' "$real")"
# Tanpa konflik pemilik: setiap path yang diklaim dua tahap atau lebih (selain `*`, ORCH, G<n>) punya paling banyak satu
# baris tanpa catatan hunk (pemilik berkas); pola glob dicoba dengan `*` diganti `zz` (pencocokan seperti
# commit-own.sh). Baris pengecualian `!` bukan klaim: path yang tertutup `!` suatu tahap tidak dihitung sebagai milik
# tahap itu (seperti commit-own.sh, `!` menang). Pemeriksa diuji negatif dengan baris suntikan (path pemilik berkas S26
# tanpa catatan hunk, path lajur G4-fix lain tanpa catatan hunk). Pemeriksa kedua (self_excluded) menangkap baris
# positif yang tertutup `!` tahapnya sendiri (baris mati).
owner_conflicts() { # owner_conflicts <tabel>: cetak "<path>: <tahap...>" untuk setiap konflik
    local rows=() stv=() patv=() hunkv=() exst=() expat=() r a b c i j k cand all plain a_all a_plain skip
    mapfile -t rows < <(awk -F'\t' '!/^#/ && NF && $1 != "*" && $1 != "ORCH" && $1 !~ /^G[0-9]+$/ { print $1 "\t" $2 "\t" $3 }' "$1")
    for r in "${rows[@]}"; do
        IFS=$'\t' read -r a b c <<<"$r"
        if [[ $b == '!'* ]]; then
            exst+=("$a")
            expat+=("${b#!}")
            continue
        fi
        stv+=("$a")
        patv+=("$b")
        if [[ ${c:-} =~ ^hunk|,\ hunk ]]; then hunkv+=(1); else hunkv+=(0); fi
    done
    for i in "${!patv[@]}"; do
        cand=${patv[$i]//\*/zz}
        all=" " plain=" "
        for j in "${!patv[@]}"; do
            # shellcheck disable=SC2053  # pola glob disengaja
            [[ $cand == ${patv[$j]} ]] || continue
            skip=0
            for k in "${!expat[@]}"; do
                # shellcheck disable=SC2053  # pola glob disengaja
                if [[ ${exst[$k]} == "${stv[$j]}" && $cand == ${expat[$k]} ]]; then skip=1; fi
            done
            ((skip == 0)) || continue
            [[ $all == *" ${stv[$j]} "* ]] || all+="${stv[$j]} "
            if ((hunkv[j] == 0)) && [[ $plain != *" ${stv[$j]} "* ]]; then plain+="${stv[$j]} "; fi
        done
        read -ra a_all <<<"$all"
        read -ra a_plain <<<"$plain"
        if ((${#a_all[@]} >= 2 && ${#a_plain[@]} >= 2)); then echo "$cand:$plain"; fi
    done | sort -u
}
self_excluded() { # self_excluded <tabel>: cetak "<tahap> <pola>" untuk baris positif yang tertutup `!` tahapnya sendiri
    local rows=() r a b c ex=() k cand
    mapfile -t rows < <(awk -F'\t' '!/^#/ && NF && $1 != "*" { print $1 "\t" $2 }' "$1")
    for r in "${rows[@]}"; do
        IFS=$'\t' read -r a b <<<"$r"
        [[ $b == '!'* ]] && ex+=("$a"$'\t'"${b#!}")
    done
    for r in "${rows[@]}"; do
        IFS=$'\t' read -r a b <<<"$r"
        [[ $b == '!'* ]] && continue
        cand=${b//\*/zz}
        for k in "${ex[@]}"; do
            IFS=$'\t' read -r c _ <<<"$k"
            # shellcheck disable=SC2053  # pola glob disengaja
            if [[ $c == "$a" && $cand == ${k#*$'\t'} ]]; then echo "$a $b"; fi
        done
    done | sort -u
}
check "tabel nyata: tanpa baris positif yang tertutup pengecualian ! tahapnya sendiri" test -z "$(self_excluded "$real")"
conflicts=$(owner_conflicts "$real")
check "tabel nyata: tanpa konflik pemilik (path dua tahap tanpa catatan hunk)" test -z "$conflicts"
[[ -z $conflicts ]] || printf '     konflik: %s\n' "$conflicts"
cp "$real" "$work/owners-inject.tsv"
printf '%s\t%s\t%s\n' S25 scripts/check-m5-docs.sh 'suntikan uji negatif' >>"$work/owners-inject.tsv"
check "tabel nyata: pemeriksa konflik menangkap baris suntikan S25 check-m5-docs.sh (pemilik berkas S26)" \
    test "$(owner_conflicts "$work/owners-inject.tsv")" = "scripts/check-m5-docs.sh: S26 S25 "
cp "$real" "$work/owners-inject.tsv"
printf '%s\t%s\t%s\n' S25 scripts/ci.sh 'hunk: suntikan kontrol' >>"$work/owners-inject.tsv"
check "tabel nyata: baris suntikan bercatatan hunk di file bersama bukan konflik" \
    test -z "$(owner_conflicts "$work/owners-inject.tsv")"
cp "$real" "$work/owners-inject.tsv"
printf '%s\t%s\t%s\n' S25 'docs/*' 'suntikan uji negatif pola glob' >>"$work/owners-inject.tsv"
check "tabel nyata: pemeriksa konflik menangkap pola glob suntikan S25 docs/* (pemilik berkas S26)" \
    test "$(owner_conflicts "$work/owners-inject.tsv" | grep -c ': S26 S25 $')" -ge 1
cp "$real" "$work/owners-inject.tsv"
printf '%s\t%s\t%s\n' G4-fix-u scripts/difftest.sh 'suntikan uji negatif lajur' >>"$work/owners-inject.tsv"
check "tabel nyata: pemeriksa konflik menangkap baris suntikan G4-fix-u scripts/difftest.sh (milik G4-fix-h)" \
    test "$(owner_conflicts "$work/owners-inject.tsv")" = "scripts/difftest.sh: G4-fix-h G4-fix-u "
cp "$real" "$work/owners-inject.tsv"
printf '%s\t%s\t%s\n' G4-fix-j scripts/check-m5-docs.sh 'suntikan uji negatif baris mati' >>"$work/owners-inject.tsv"
check "tabel nyata: pemeriksa baris mati menangkap suntikan G4-fix-j scripts/check-m5-docs.sh (tertutup !)" \
    test "$(self_excluded "$work/owners-inject.tsv")" = "G4-fix-j scripts/check-m5-docs.sh"
check "tabel nyata: baris tertutup ! bukan konflik pemilik (seperti commit-own.sh, ! menang)" \
    test -z "$(owner_conflicts "$work/owners-inject.tsv")"
cp "$real" "$work/owners-inject.tsv"
printf '%s\t%s\t%s\n' G4-fix-u scripts/ci.sh 'suntikan uji negatif tanpa !' >>"$work/owners-inject.tsv"
sed -i '/^G4-fix-u\t!scripts\/ci\.sh\t/d' "$work/owners-inject.tsv"
check "tabel nyata: tanpa ! lajur, baris suntikan G4-fix-u scripts/ci.sh tertangkap konflik (pemilik berkas S26)" \
    test "$(owner_conflicts "$work/owners-inject.tsv")" = "scripts/ci.sh: S26 G4-fix-u "
rm -f "$work/owners-inject.tsv"
for p in "${real_paths[@]}"; do
    rm -f "$p"
done
rm -rf zz oracle crates e2e scenarios scripts/report docs/adr docs/bench docs/m5/owners-real.tsv
check "working tree bersih setelah kasus 9" test -z "$(git status --short)"

# 10. Path non-ASCII dan ber-`"` (review G1 A-1): git mengutipnya (core.quotePath) tanpa -z, sehingga pengecualian `!`
#     dulu meleset untuk tahap ber-`*` (fail-open) dan tahap tanpa `*` menolak path miliknya (fail-closed).
printf '%s\t%s\t%s\n' \
    S9 '*' 'tahap ber-bintang' \
    S9 '!other/boot/*' 'milik S10' \
    S10 'other/*' 'milik S10' \
    >docs/m4/owners-quote.tsv
qt=docs/m4/owners-quote.tsv
git add -- "$qt"
git commit -q -m "tabel uji kutip" -- "$qt"
mkdir -p other/boot
echo b >other/boot/b.txt
echo e >"other/boot/é.txt"
echo q >'other/boot/q"x.txt'
echo u >"other/ü.txt"
check "kutip: core.quotePath aktif di repo uji (path ber-kutip tanpa -z)" \
    bash -c 'git add -N -- "other/boot/é.txt" && git diff --name-only -- other/boot | grep -q "^\"" ; rc=$?; git reset -q -- "other/boot/é.txt"; exit $rc'
rejected_q() { # rejected_q <tahap> <path>: ditolak dengan pesan kepemilikan, tabel uji kutip
    local out
    if out=$(COMMIT_OWN_OWNERS=$qt "$co" -s "$1" -m "$msg" --dry-run -- "$2" 2>&1); then return 1; fi
    [[ $out == *"di luar kepemilikan $1"* ]] || { echo "     pesan: $out"; return 1; }
}
check "kutip: S9 menolak other/boot/b.txt (pengecualian !, ASCII)" rejected_q S9 other/boot/b.txt
check "kutip: S9 menolak other/boot/é.txt (pengecualian !, non-ASCII)" rejected_q S9 "other/boot/é.txt"
check "kutip: S9 menolak other/boot/q\"x.txt (pengecualian !, tanda kutip)" rejected_q S9 'other/boot/q"x.txt'
check "kutip: S9 menolak direktori other/boot berisi nama non-ASCII" rejected_q S9 other/boot
check "kutip: S10 menerima other/ü.txt miliknya (tanpa pola *)" \
    bash -c 'COMMIT_OWN_OWNERS=$1 "$2" -s S10 -m "$3" --dry-run -- "other/ü.txt" >/dev/null 2>&1' _ "$qt" "$co" "$msg"
base=$(git rev-parse HEAD)
check "kutip: S10 commit nyata other/ü.txt dan other/boot/é.txt" \
    env COMMIT_OWN_OWNERS=$qt "$co" -s S10 -m "$msg" -- "other/ü.txt" "other/boot/é.txt" >/dev/null
check "kutip: commit S10 memuat path mentah" test "$(git -c core.quotePath=false show --name-only --format= HEAD | sort | tr '\n' '|')" \
    = "other/boot/é.txt|other/ü.txt|"
check "kutip: index utama selaras untuk path non-ASCII" test -z "$(git status --porcelain -- "other/ü.txt" "other/boot/é.txt")"
# --patch dengan path non-ASCII: kepemilikan dibaca dari path mentah numstat -z.
echo e2 >"other/boot/é.txt"
git diff -- "other/boot/é.txt" >"$work/kutip.patch"
check "kutip: patch S9 ke other/boot/é.txt ditolak" bash -c \
    'out=$(COMMIT_OWN_OWNERS=$1 "$2" -s S9 -m "$3" --patch "$4" 2>&1); [[ $? -ne 0 && $out == *"di luar kepemilikan S9"* ]]' \
    _ "$qt" "$co" "$msg" "$work/kutip.patch"
check "kutip: patch S10 ke other/boot/é.txt diterima (dry-run)" bash -c \
    'COMMIT_OWN_OWNERS=$1 "$2" -s S10 -m "$3" --dry-run --patch "$4" >/dev/null 2>&1' _ "$qt" "$co" "$msg" "$work/kutip.patch"
git checkout -q -- "other/boot/é.txt"
rm -f other/boot/b.txt 'other/boot/q"x.txt'
check "working tree bersih setelah kasus 10" test -z "$(git status --short)"

# 11. Baris atribusi yang dulu lolos (review G1 A-2) dan kontrol yang harus diterima.
echo atribusi >a/x.txt
attrib_rejected() { # attrib_rejected <isi-pesan-printf>
    printf "$1" >"$work/attr.txt"
    ! "$co" -s S1 -m "$work/attr.txt" --dry-run -- a/x.txt >/dev/null 2>&1
}
check "atribusi: baris PR ber-emoji ditolak" \
    attrib_rejected 'uji\n\n\xf0\x9f\xa4\x96 Generated with [Claude Code](https://claude.com/claude-code)\n'
check "atribusi: generated with claude di tengah baris ditolak" attrib_rejected 'uji\n\nbadan ini generated with claude\n'
check "atribusi: trailer co-author dengan spasi sebelum titik dua ditolak" attrib_rejected 'uji\n\nCo-Authored-By : Claude <c@x>\n'
check "atribusi: trailer co-author dengan tab sebelum titik dua ditolak" attrib_rejected 'uji\n\nco-authored-by\t: X <x@y>\n'
check "atribusi: bentuk kanonis tetap ditolak" attrib_rejected 'uji\n\nCo-Authored-By: X <x@y>\n'
check "kontrol: pesan dengan 'golden generated with Python' diterima" \
    bash -c 'printf "uji\n\ngolden generated with Python ElementTree\n" >"$1"; "$2" -s S1 -m "$1" --dry-run -- a/x.txt >/dev/null 2>&1' \
    _ "$work/attr.txt" "$co"
check "kontrol: pesan yang menyebut co-author tanpa titik dua diterima" \
    bash -c 'printf "uji\n\ntrailer co-author ditolak\n" >"$1"; "$2" -s S1 -m "$1" --dry-run -- a/x.txt >/dev/null 2>&1' \
    _ "$work/attr.txt" "$co"
git checkout -q -- a/x.txt
check "working tree bersih setelah kasus 11" test -z "$(git status --short)"

echo "commit-own-test: $pass lulus, $fail gagal (repo: $repo)"
if ((own_work == 1 && fail == 0)); then
    cd /
    rm -rf "$work"
    echo "commit-own-test: direktori kerja bawaan $work dihapus"
fi
((fail == 0))
