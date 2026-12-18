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
# S3b (S03B, s3b) diterima dan terpisah dari S3. Kasus 9 membaca salinan tabel nyata docs/m5/owners.tsv (gelombang 3,
# regenerasi ORCH sesudah G2 ditambah baris G2-fix, G2-fix-b, G2-fix-c dari ORCH pra-gelombang 3, K-M5-30: ORCH,
# S16..S21, G2-fix*, G3; tahap gelombang 1 dan 2, G1, G2, G1-fix, G1-fix-b, tahap M4, dan tahap gelombang berikutnya
# ditolak; G3-fix memakai baris G3; kepemilikan dan penolakan silang S16..S21; G2-fix* diterima di path-nya dan ditolak
# di path S16..S21 yang bukan hunk-nya serta di path agen G2-fix* lain; tanpa konflik pemilik, pemeriksanya diuji
# negatif dengan baris suntikan).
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

# 9. Tabel nyata docs/m5/owners.tsv gelombang 3 (regenerasi ORCH sesudah G2, M5-D22 c): baris bersama `*`, ORCH `*`,
#    S16..S21 persis dari butir "Pemilik" plan bagian 3.2 ditambah handoff-sNN.md, baris tabel bagian 9/4.1/5.1 yang
#    memberi path ke tahap gelombang 3, kewajiban M5-D11 d S16 (K-M5-24), G3 `*`, dan baris G2-fix, G2-fix-b, G2-fix-c
#    (ORCH pra-gelombang 3, K-M5-30: temuan review G2, tanpa path milik S16..S21 kecuali hunk bercatatan "hunk"). Tahap
#    gelombang 1 dan 2 (S1..S15, S3b), G1 dan G2 (ditutup), G1-fix dan G1-fix-b, tahap M4, dan tahap gelombang
#    berikutnya (S22..S26) tidak punya baris. G3-fix dan G3-fix-<huruf> memakai baris G3 selama G3 belum ditutup.
#    Kasus ini terikat ke isi tabel gelombang 3; perbarui bersama regenerasi tabel berikutnya (M5-D22 c).
cp "$src_dir/../docs/m5/owners.tsv" docs/m5/owners-real.tsv
real=docs/m5/owners-real.tsv
real_paths=(
    crates/karat-doc/src/custom/custom_field.rs crates/karat-doc/src/custom/property_setter.rs crates/karat-desk/src/customize.rs
    scenarios/read/customize/fetch_doctypes.yaml scenarios/read/customize/meta_merged.yaml
    scenarios/desk/customize_form_open.yaml scenarios/write/customize/add_field_desk.yaml
    scenarios/write/custom_field/rename_fieldname.yaml scenarios/write/property_setter/rest.yaml
    e2e/tests/desk-customize.spec.ts e2e/tests/desk-custom-field.spec.ts scenarios/write/dbdiff.yaml
    crates/karat-http/tests/perm_two_appstate.rs crates/karat-http/tests/customize_two_appstate.rs
    crates/karat-doc/src/user/user.rs crates/karat-doc/src/role.rs crates/karat-doc/src/has_role.rs
    crates/karat-doc/src/contact.rs crates/karat-doc/src/defaults.rs crates/karat-auth/src/login.rs
    crates/karat-auth/src/session.rs crates/karat-desk/src/user_admin/impersonate.rs crates/karat-perm/src/hooks/users.rs
    scenarios/read/user/getdoc_user_admin.yaml scenarios/write/user/insert_minimal.yaml
    scenarios/write/role/replicate_role.yaml scenarios/write/perm_manager/effect_immediate.yaml
    crates/karat-doc/src/user_permission.rs crates/karat-desk/src/misc/user_permission.rs
    crates/karat-desk/src/user_admin/account.rs crates/karat-desk/src/www/update_password.rs
    crates/karat-desk/templates/update-password.html scenarios/write/user/add_role_then_login.yaml
    scenarios/write/auth/change_password.yaml scenarios/write/user_permission/insert_validate.yaml
    scenarios/read/auth/verify_password.yaml scenarios/www/update_password_key.yaml e2e/tests/desk-user-role.spec.ts
    e2e/tests/desk-my-settings.spec.ts
    crates/karat-doc/src/comment.rs crates/karat-doc/src/tags.rs crates/karat-doc/src/like.rs
    crates/karat-doc/src/collab/mentions.rs crates/karat-doc/src/version.rs crates/karat-core/src/markdown/parse.rs
    crates/karat-core/src/html/soup.rs crates/karat-core/src/html/allowlist.rs crates/karat-desk/src/www/env.rs
    crates/karat-desk/src/timeline/form_utils.rs crates/karat-desk/src/timeline/tag.rs
    crates/karat-desk/src/timeline/like.rs crates/karat-desk/src/form/docinfo.rs crates/karat-desk/src/search/mentions.rs
    crates/karat-desk/src/misc/notification_log.rs crates/karat-desk/src/rest/mod.rs oracle/scripts/gen_markdown2_corpus.py
    crates/karat-core/tests/data/markdown2_corpus.jsonl scenarios/read/timeline/tags.yaml
    scenarios/write/timeline/comment.yaml scenarios/write/timeline/notification_read.yaml scenarios/desk/timeline_form.yaml
    scenarios/desk/realtime/timeline_comment_events.yaml e2e/tests/desk-timeline.spec.ts
    e2e/tests/desk-timeline-two.spec.ts
    crates/karat-jobs/src/scheduler.rs crates/karat-jobs/src/manifest.rs crates/karat-cli/src/schedule.rs
    crates/karat-cli/src/dev.rs crates/karat-cli/src/scheduler_cmd.rs crates/karat-cli/src/main.rs
    crates/karat-desk/src/deferred_insert.rs crates/karat-meta/src/user_settings.rs crates/karat-desk/src/boot/mod.rs
    crates/karat-doc/src/submission_queue.rs crates/karat-doc/src/lifecycle.rs crates/karat-desk/src/form/save.rs
    crates/karat-desk/src/bulk.rs crates/karat-cli/tests/scheduler_two_procs.rs crates/karat-cli/tests/dev_smoke.rs
    scenarios/read/jobs/submission_queue_latest.yaml scripts/ci-acceptance-map.tsv e2e/tests/desk-jobs-scheduler.spec.ts
    e2e/tests/jobs-scheduler.spec.ts
    crates/karat-cli/src/backup/mod.rs crates/karat-cli/src/backup/encrypt.rs crates/karat-cli/src/restore.rs
    crates/karat-cli/src/mariadb.rs crates/karat-core/src/tx.rs crates/karat-http/src/pipeline.rs
    crates/karat-cli/tests/backup_restore.rs crates/karat-http/tests/maintenance.rs
    docs/stubs.md docs/deviations.md crates/karat-cli/src/lib.rs crates/karat-desk/src/lib.rs
    crates/karat-desk/src/user_admin/mod.rs crates/karat-perm/src/hooks/mod.rs crates/karat-desk/src/search/mod.rs
    crates/karat-doc/src/controller.rs crates/karat-doc/src/virtuals.rs crates/karat-doc/src/doc_events.rs
    docs/m5/handoff-s15.md docs/m5/handoff-s16.md docs/m5/handoff-s17.md docs/m5/handoff-s18.md docs/m5/handoff-s19.md
    docs/m5/handoff-s20.md docs/m5/handoff-s21.md docs/m5/handoff-s22.md
    scripts/ci.sh scripts/difftest.sh scripts/e2e-karat.sh scripts/oracle-sandbox.sh crates/karat-difftest/src/runner.rs
    crates/karat-jobs/src/queue.rs crates/karat-jobs/src/cron.rs crates/karat-doc/src/error_log.rs
    crates/karat-db/src/schema/column.rs crates/karat-core/src/pystr.rs crates/karat-doc/src/doctype_validate.rs
    crates/karat-desk/src/user_admin/permission_manager.rs crates/karat-doc/src/collab/follow.rs
    crates/karat-desk/src/misc/notifications.rs crates/karat-zxcvbn/src/matching.rs crates/karat-doc/tests/hook_order.rs
    docs/difftest.md e2e/tests/error-log.spec.ts e2e/tests/helpers.ts docs/m5/decisions.md docs/m5/interfaces.md
    docs/m5/handoff-keputusan.md docs/m5/workflows.tsv Cargo.toml Cargo.lock THIRD_PARTY_NOTICES.md CLAUDE.md zz/acak.txt
    crates/karat-meta/src/loader.rs crates/karat-meta/src/cache.rs crates/karat-meta/src/lib.rs crates/karat-auth/src/authz.rs
    crates/karat-db/src/detached.rs crates/karat-core/src/cache.rs crates/karat-doc/src/system_settings.rs
    crates/karat-doc/src/website_settings.rs scenarios/write/file/settings_reset.yaml
    scenarios/write/www/login_footer_topbar.yaml crates/karat-db/src/query/perm.rs crates/karat-db/src/query/order.rs
    crates/karat-db/src/query/dbutil.rs crates/karat-db/src/query/dbutil/tests.rs crates/karat-desk/src/search/widget.rs
    crates/karat-desk/src/search/pyfn.rs scenarios/read/perm/mask_filter.yaml scenarios/read/perm/mask.yaml
    scenarios/write/perm/mask_sort_field.yaml crates/karat-desk/src/timeline/follow.rs scenarios/write/timeline/follow.yaml
    crates/karat-auth/src/user.rs crates/karat-desk/tests/misc_db.rs docs/m5/handoff-g2fix.md
    crates/karat-db/src/schema/ddl.rs crates/karat-db/src/schema/table.rs crates/karat-db/tests/schema_db.rs
    crates/karat-meta/src/schema.rs crates/karat-jobs/src/worker.rs crates/karat-jobs/src/execute.rs
    crates/karat-jobs/src/lua/enqueue.lua crates/karat-jobs/src/lua/truncate.lua crates/karat-jobs/tests/worker_redis.rs
    crates/karat-http/src/after_commit.rs crates/karat-http/src/after_commit_jobs.rs crates/karat-http/src/jobs_bridge.rs
    crates/karat-core/src/after_commit.rs crates/karat-http/tests/after_commit.rs docs/m5/handoff-g2fixb.md
    scripts/ci-parallel-test.sh scripts/prune-target.sh scripts/karat-env.sh e2e/tests/target-kind.ts
    e2e/scripts/target-kind-selftest.ts crates/karat-difftest/src/main.rs crates/karat-difftest/src/scenario.rs
    crates/karat-difftest/src/sio.rs crates/karat-difftest/tests/live_fence.rs
    scenarios/desk/realtime/timeline_assign_events.yaml scenarios/write/jobs/scheduled_job_type_stop.yaml
    crates/karat-doc/src/scheduled_job_type.rs crates/karat-jobs/src/sjt.rs scenarios/write/jobs/error_log_insert_limited.yaml
    docs/m5/ci.md docs/m5/handoff-g2fixc.md docs/m5/handoff-wave2.md docs/adr/0009-oracle-kedua-self-check-o6.md
)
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
wave3=(S16 S17 S18 S19 S20 S21)
# Contoh wajib regenerasi gelombang 3 (tahap "ORCH owners gelombang 3" butir 2).
check "tabel nyata: S16 diterima untuk crates/karat-doc/src/custom/custom_field.rs" \
    test "$(dry_real S16 crates/karat-doc/src/custom/custom_field.rs)" = S16
check "tabel nyata: S9 ditolak (gelombang 2 selesai, tanpa baris)" \
    rejected_real "tahap S9 tidak punya baris" S9 crates/karat-doc/src/error_log.rs
for p in zz/acak.txt scripts/ci.sh crates/karat-auth/src/login.rs Cargo.toml docs/stubs.md docs/m5/workflows.tsv \
    crates/karat-difftest/src/runner.rs crates/karat-jobs/src/queue.rs crates/karat-doc/src/custom/custom_field.rs \
    crates/karat-cli/src/main.rs e2e/tests/helpers.ts; do
    check "tabel nyata: G3 diterima untuk $p" test "$(dry_real G3 "$p")" = G3
    check "tabel nyata: ORCH diterima untuk $p" test "$(dry_real ORCH "$p")" = ORCH
done
check "tabel nyata: S016 dinormalkan ke S16" test "$(dry_real S016 docs/m5/handoff-s16.md)" = S16
check "tabel nyata: s21 dinormalkan ke S21" test "$(dry_real s21 crates/karat-cli/src/restore.rs)" = S21
check "tabel nyata: G03 dinormalkan ke G3" test "$(dry_real G03 zz/acak.txt)" = G3
# Tahap gelombang 1 dan 2, gerbang G1/G2 yang sudah ditutup (baris G2 dihapus; G2-fix* hanya memakai barisnya sendiri),
# G1-fix/G1-fix-b, huruf G2-fix lain yang tidak diberi baris, tahap M4, dan tahap gelombang berikutnya ditolak (tanpa
# baris).
for gone in S1 S2 S3 S3b S4 S5 S6 S7 S8 S9 S10 S11 S12 S13 S14 S15 G1 G2 G1-fix G1-fix-b G1-fix-c G2-fix-a G2-fix-d \
    S5a S6b B0 G4 G4-fix G5 S22 S23 S24 S25 S26; do
    check "tabel nyata: $gone ditolak (tanpa baris)" rejected_real "tahap $gone tidak punya baris" "$gone" zz/acak.txt
done
check "tabel nyata: G02-FIX-C dinormalkan ke G2-fix-c dan diterima untuk scripts/karat-env.sh" \
    test "$(dry_real G02-FIX-C scripts/karat-env.sh)" = G2-fix-c
check "tabel nyata: g2-fix-B dinormalkan ke G2-fix-b" test "$(dry_real g2-fix-B crates/karat-jobs/src/worker.rs)" = G2-fix-b
check "tabel nyata: G02-FIX dinormalkan ke G2-fix" test "$(dry_real G02-FIX crates/karat-meta/src/loader.rs)" = G2-fix
# G3-fix dan G3-fix-<huruf> memakai baris G3 selama G3 belum ditutup (M4-D20, diwarisi M5).
check "tabel nyata: G3-fix memakai baris G3" test "$(dry_real G3-fix zz/acak.txt)" = G3-fix
check "tabel nyata: G03-FIX-C memakai baris G3" test "$(dry_real G03-FIX-C crates/karat-cli/src/main.rs)" = G3-fix-c
# Kepemilikan per tahap (plan bagian 3.2 "Pemilik"; hunk di file bersama dan baris tabel bagian 9/4.1/5.1).
for case in \
    "S16 crates/karat-doc/src/custom/property_setter.rs" "S16 crates/karat-desk/src/customize.rs" \
    "S16 scenarios/read/customize/fetch_doctypes.yaml" "S16 scenarios/read/customize/meta_merged.yaml" \
    "S16 scenarios/desk/customize_form_open.yaml" "S16 scenarios/write/customize/add_field_desk.yaml" \
    "S16 scenarios/write/custom_field/rename_fieldname.yaml" "S16 scenarios/write/property_setter/rest.yaml" \
    "S16 e2e/tests/desk-customize.spec.ts" "S16 e2e/tests/desk-custom-field.spec.ts" "S16 scenarios/write/dbdiff.yaml" \
    "S16 crates/karat-http/tests/perm_two_appstate.rs" "S16 crates/karat-http/tests/customize_two_appstate.rs" \
    "S17 crates/karat-doc/src/user/user.rs" "S17 crates/karat-doc/src/role.rs" "S17 crates/karat-doc/src/has_role.rs" \
    "S17 crates/karat-doc/src/contact.rs" "S17 crates/karat-doc/src/defaults.rs" "S17 crates/karat-auth/src/login.rs" \
    "S17 crates/karat-auth/src/session.rs" "S17 crates/karat-desk/src/user_admin/impersonate.rs" \
    "S17 crates/karat-perm/src/hooks/users.rs" "S17 scenarios/write/dbdiff.yaml" \
    "S17 crates/karat-http/tests/perm_two_appstate.rs" "S17 scenarios/read/user/getdoc_user_admin.yaml" \
    "S17 scenarios/write/user/insert_minimal.yaml" "S17 scenarios/write/role/replicate_role.yaml" \
    "S17 scenarios/write/perm_manager/effect_immediate.yaml" \
    "S18 crates/karat-doc/src/user_permission.rs" "S18 crates/karat-desk/src/misc/user_permission.rs" \
    "S18 crates/karat-desk/src/user_admin/account.rs" "S18 crates/karat-desk/src/www/update_password.rs" \
    "S18 crates/karat-desk/templates/update-password.html" "S18 crates/karat-http/tests/perm_two_appstate.rs" \
    "S18 scenarios/write/user/add_role_then_login.yaml" "S18 scenarios/write/auth/change_password.yaml" \
    "S18 scenarios/write/user_permission/insert_validate.yaml" "S18 scenarios/read/auth/verify_password.yaml" \
    "S18 scenarios/www/update_password_key.yaml" "S18 e2e/tests/desk-user-role.spec.ts" \
    "S18 e2e/tests/desk-my-settings.spec.ts" \
    "S19 crates/karat-doc/src/comment.rs" "S19 crates/karat-doc/src/tags.rs" "S19 crates/karat-doc/src/like.rs" \
    "S19 crates/karat-doc/src/collab/mentions.rs" "S19 crates/karat-doc/src/version.rs" \
    "S19 crates/karat-core/src/markdown/parse.rs" "S19 crates/karat-core/src/html/soup.rs" \
    "S19 crates/karat-core/src/html/allowlist.rs" "S19 crates/karat-desk/src/www/env.rs" \
    "S19 crates/karat-desk/src/timeline/form_utils.rs" "S19 crates/karat-desk/src/timeline/tag.rs" \
    "S19 crates/karat-desk/src/timeline/like.rs" "S19 crates/karat-desk/src/form/docinfo.rs" \
    "S19 crates/karat-desk/src/search/mentions.rs" "S19 crates/karat-desk/src/misc/notification_log.rs" \
    "S19 crates/karat-desk/src/rest/mod.rs" "S19 oracle/scripts/gen_markdown2_corpus.py" \
    "S19 crates/karat-core/tests/data/markdown2_corpus.jsonl" "S19 scenarios/read/timeline/tags.yaml" \
    "S19 scenarios/write/timeline/comment.yaml" "S19 scenarios/write/timeline/notification_read.yaml" \
    "S19 scenarios/desk/timeline_form.yaml" "S19 scenarios/desk/realtime/timeline_comment_events.yaml" \
    "S19 e2e/tests/desk-timeline.spec.ts" "S19 e2e/tests/desk-timeline-two.spec.ts" \
    "S20 crates/karat-jobs/src/scheduler.rs" "S20 crates/karat-jobs/src/manifest.rs" "S20 crates/karat-cli/src/schedule.rs" \
    "S20 crates/karat-cli/src/dev.rs" "S20 crates/karat-cli/src/scheduler_cmd.rs" "S20 crates/karat-cli/src/main.rs" \
    "S20 crates/karat-desk/src/deferred_insert.rs" "S20 crates/karat-meta/src/user_settings.rs" \
    "S20 crates/karat-auth/src/session.rs" "S20 crates/karat-auth/src/login.rs" "S20 crates/karat-desk/src/boot/mod.rs" \
    "S20 crates/karat-doc/src/submission_queue.rs" "S20 crates/karat-doc/src/lifecycle.rs" \
    "S20 crates/karat-desk/src/form/save.rs" "S20 crates/karat-desk/src/bulk.rs" \
    "S20 crates/karat-cli/tests/scheduler_two_procs.rs" "S20 crates/karat-cli/tests/dev_smoke.rs" \
    "S20 scenarios/read/jobs/submission_queue_latest.yaml" "S20 scripts/ci-acceptance-map.tsv" \
    "S20 e2e/tests/desk-jobs-scheduler.spec.ts" \
    "S21 crates/karat-cli/src/backup/mod.rs" "S21 crates/karat-cli/src/backup/encrypt.rs" "S21 crates/karat-cli/src/restore.rs" \
    "S21 crates/karat-cli/src/mariadb.rs" "S21 crates/karat-cli/src/main.rs" "S21 crates/karat-core/src/tx.rs" \
    "S21 crates/karat-http/src/pipeline.rs" "S21 crates/karat-cli/tests/backup_restore.rs" \
    "S21 crates/karat-http/tests/maintenance.rs"; do
    read -r st p <<<"$case"
    check "tabel nyata: $st diterima untuk $p" test "$(dry_real "$st" "$p")" = "$st"
done
# Penolakan silang antartahap gelombang 3 (path berkas milik tahap lain, termasuk hunk yang tidak diberikan).
for case in \
    "S16 crates/karat-doc/src/user/user.rs" "S16 crates/karat-doc/src/comment.rs" "S16 crates/karat-jobs/src/scheduler.rs" \
    "S16 crates/karat-cli/src/restore.rs" "S16 crates/karat-auth/src/login.rs" "S16 crates/karat-desk/src/www/update_password.rs" \
    "S16 scenarios/write/user/insert_minimal.yaml" "S16 e2e/tests/desk-timeline.spec.ts" \
    "S17 crates/karat-doc/src/custom/custom_field.rs" "S17 crates/karat-doc/src/user_permission.rs" \
    "S17 crates/karat-desk/src/user_admin/account.rs" "S17 crates/karat-desk/src/misc/user_permission.rs" \
    "S17 scenarios/write/user/add_role_then_login.yaml" "S17 crates/karat-doc/src/submission_queue.rs" \
    "S17 crates/karat-cli/src/main.rs" "S17 e2e/tests/desk-user-role.spec.ts" \
    "S18 crates/karat-doc/src/user/user.rs" "S18 crates/karat-doc/src/defaults.rs" "S18 crates/karat-auth/src/session.rs" \
    "S18 crates/karat-auth/src/login.rs" "S18 crates/karat-desk/src/www/env.rs" "S18 scenarios/write/dbdiff.yaml" \
    "S18 scenarios/write/user/insert_minimal.yaml" "S18 crates/karat-desk/src/user_admin/impersonate.rs" \
    "S19 crates/karat-doc/src/custom/custom_field.rs" "S19 crates/karat-jobs/src/scheduler.rs" "S19 crates/karat-desk/src/bulk.rs" \
    "S19 crates/karat-http/tests/perm_two_appstate.rs" "S19 crates/karat-desk/src/www/update_password.rs" \
    "S19 scenarios/write/dbdiff.yaml" "S19 crates/karat-doc/src/lifecycle.rs" \
    "S20 crates/karat-cli/src/restore.rs" "S20 crates/karat-cli/src/backup/encrypt.rs" "S20 crates/karat-core/src/tx.rs" \
    "S20 crates/karat-http/src/pipeline.rs" "S20 crates/karat-doc/src/comment.rs" \
    "S20 crates/karat-desk/src/misc/notification_log.rs" "S20 crates/karat-core/src/html/soup.rs" \
    "S21 crates/karat-cli/src/schedule.rs" "S21 crates/karat-jobs/src/scheduler.rs" "S21 crates/karat-auth/src/session.rs" \
    "S21 crates/karat-doc/src/lifecycle.rs" "S21 crates/karat-cli/tests/scheduler_two_procs.rs" \
    "S21 crates/karat-core/src/markdown/parse.rs" "S21 scripts/ci-acceptance-map.tsv" \
    "S20 e2e/tests/jobs-scheduler.spec.ts"; do
    read -r st p <<<"$case"
    check "tabel nyata: $st ditolak untuk $p" rejected_real "di luar kepemilikan $st" "$st" "$p"
done
# Baris G2-fix, G2-fix-b, G2-fix-c (ORCH pra-gelombang 3, K-M5-30; review-g2.md bagian 4.2 dan 4.4): diterima di
# path-nya sendiri (termasuk hunk bercatatan di file bersama dan path ORCH yang diberikan sebagai hunk).
g2fix=(G2-fix G2-fix-b G2-fix-c)
for case in \
    "G2-fix crates/karat-meta/src/loader.rs" "G2-fix crates/karat-meta/src/cache.rs" "G2-fix crates/karat-meta/src/lib.rs" \
    "G2-fix crates/karat-auth/src/authz.rs" "G2-fix crates/karat-db/src/detached.rs" "G2-fix crates/karat-core/src/cache.rs" \
    "G2-fix crates/karat-http/tests/perm_two_appstate.rs" "G2-fix crates/karat-doc/src/system_settings.rs" \
    "G2-fix crates/karat-doc/src/website_settings.rs" "G2-fix scenarios/write/file/settings_reset.yaml" \
    "G2-fix scenarios/write/www/login_footer_topbar.yaml" "G2-fix crates/karat-db/src/query/perm.rs" \
    "G2-fix crates/karat-db/src/query/order.rs" "G2-fix crates/karat-db/src/query/dbutil.rs" \
    "G2-fix crates/karat-db/src/query/dbutil/tests.rs" "G2-fix crates/karat-desk/src/search/widget.rs" \
    "G2-fix crates/karat-desk/src/search/pyfn.rs" "G2-fix scenarios/read/perm/mask_filter.yaml" \
    "G2-fix scenarios/read/perm/mask.yaml" "G2-fix scenarios/write/perm/mask_sort_field.yaml" \
    "G2-fix crates/karat-desk/src/timeline/follow.rs" "G2-fix crates/karat-doc/src/collab/follow.rs" \
    "G2-fix scenarios/write/timeline/follow.yaml" "G2-fix crates/karat-auth/src/user.rs" "G2-fix crates/karat-core/src/pystr.rs" \
    "G2-fix crates/karat-desk/src/misc/notifications.rs" "G2-fix crates/karat-desk/tests/misc_db.rs" \
    "G2-fix docs/m5/handoff-g2fix.md" \
    "G2-fix-b crates/karat-db/src/schema/ddl.rs" "G2-fix-b crates/karat-db/src/schema/column.rs" \
    "G2-fix-b crates/karat-db/src/schema/table.rs" "G2-fix-b crates/karat-core/src/pystr.rs" \
    "G2-fix-b crates/karat-db/tests/schema_db.rs" "G2-fix-b crates/karat-meta/src/schema.rs" \
    "G2-fix-b crates/karat-jobs/src/worker.rs" "G2-fix-b crates/karat-jobs/src/execute.rs" "G2-fix-b crates/karat-jobs/src/queue.rs" \
    "G2-fix-b crates/karat-jobs/src/lua/enqueue.lua" "G2-fix-b crates/karat-jobs/src/lua/truncate.lua" \
    "G2-fix-b crates/karat-jobs/tests/worker_redis.rs" "G2-fix-b crates/karat-http/src/after_commit.rs" \
    "G2-fix-b crates/karat-http/src/after_commit_jobs.rs" "G2-fix-b crates/karat-http/src/jobs_bridge.rs" \
    "G2-fix-b crates/karat-core/src/after_commit.rs" "G2-fix-b crates/karat-doc/src/error_log.rs" \
    "G2-fix-b crates/karat-http/tests/after_commit.rs" "G2-fix-b docs/m5/handoff-g2fixb.md" \
    "G2-fix-c Cargo.toml" "G2-fix-c scripts/ci.sh" "G2-fix-c scripts/ci-parallel-test.sh" "G2-fix-c scripts/difftest.sh" \
    "G2-fix-c scripts/e2e-karat.sh" "G2-fix-c scripts/prune-target.sh" "G2-fix-c scripts/oracle-sandbox.sh" \
    "G2-fix-c scripts/karat-env.sh" "G2-fix-c e2e/tests/target-kind.ts" "G2-fix-c e2e/scripts/target-kind-selftest.ts" \
    "G2-fix-c crates/karat-difftest/src/runner.rs" "G2-fix-c crates/karat-difftest/src/main.rs" \
    "G2-fix-c crates/karat-difftest/src/scenario.rs" "G2-fix-c crates/karat-difftest/src/sio.rs" \
    "G2-fix-c crates/karat-difftest/tests/live_fence.rs" "G2-fix-c scenarios/desk/realtime/timeline_assign_events.yaml" \
    "G2-fix-c scenarios/write/jobs/scheduled_job_type_stop.yaml" "G2-fix-c crates/karat-doc/src/scheduled_job_type.rs" \
    "G2-fix-c crates/karat-jobs/src/sjt.rs" "G2-fix-c scenarios/write/jobs/error_log_insert_limited.yaml" \
    "G2-fix-c docs/difftest.md" "G2-fix-c docs/m5/ci.md" "G2-fix-c docs/m5/handoff-g2fixc.md"; do
    read -r st p <<<"$case"
    check "tabel nyata: $st diterima untuk $p" test "$(dry_real "$st" "$p")" = "$st"
done
# G2-fix* ditolak di path berkas milik S16..S21 yang bukan hunk-nya (M5-D22 c), termasuk tx.rs S21 (K-M5-31: tanpa hunk
# G2D-1 di tx.rs), login.rs/session.rs S17/S20, dan registri perintah karat-cli; serta di path ORCH.
for st in "${g2fix[@]}"; do
    for p in crates/karat-doc/src/custom/custom_field.rs crates/karat-desk/src/customize.rs crates/karat-doc/src/user/user.rs \
        crates/karat-doc/src/role.rs crates/karat-auth/src/login.rs crates/karat-auth/src/session.rs \
        crates/karat-doc/src/user_permission.rs crates/karat-desk/src/www/update_password.rs crates/karat-doc/src/comment.rs \
        crates/karat-desk/src/search/mentions.rs crates/karat-desk/src/misc/notification_log.rs crates/karat-core/src/html/soup.rs \
        crates/karat-jobs/src/scheduler.rs crates/karat-jobs/src/manifest.rs crates/karat-desk/src/deferred_insert.rs \
        crates/karat-meta/src/user_settings.rs crates/karat-doc/src/lifecycle.rs crates/karat-cli/src/main.rs \
        crates/karat-core/src/tx.rs crates/karat-http/src/pipeline.rs crates/karat-cli/src/restore.rs \
        scenarios/write/dbdiff.yaml scenarios/write/customize/add_field_desk.yaml scenarios/write/user/insert_minimal.yaml \
        scenarios/write/timeline/comment.yaml scenarios/desk/realtime/timeline_comment_events.yaml \
        scripts/ci-acceptance-map.tsv e2e/tests/desk-user-role.spec.ts e2e/tests/desk-jobs-scheduler.spec.ts \
        docs/m5/handoff-s16.md docs/m5/handoff-s21.md docs/m5/decisions.md docs/m5/interfaces.md \
        docs/m5/handoff-keputusan.md docs/m5/workflows.tsv docs/m5/handoff-wave2.md docs/adr/0009-oracle-kedua-self-check-o6.md \
        Cargo.lock THIRD_PARTY_NOTICES.md CLAUDE.md zz/acak.txt; do
        check "tabel nyata: $st ditolak untuk $p" rejected_real "di luar kepemilikan $st" "$st" "$p"
    done
done
# Tiga agen G2-fix* tidak saling mewarisi baris (G2-fix-b/G2-fix-c tidak memakai baris G2-fix; berkas yang dipegang
# dua agen hanya pystr.rs dan docs/deviations.md, keduanya hunk).
for case in \
    "G2-fix crates/karat-jobs/src/worker.rs" "G2-fix crates/karat-meta/src/schema.rs" "G2-fix crates/karat-db/src/schema/ddl.rs" \
    "G2-fix scripts/ci.sh" "G2-fix crates/karat-difftest/src/runner.rs" "G2-fix Cargo.toml" "G2-fix docs/m5/handoff-g2fixb.md" \
    "G2-fix-b crates/karat-meta/src/loader.rs" "G2-fix-b crates/karat-auth/src/authz.rs" "G2-fix-b crates/karat-db/src/query/perm.rs" \
    "G2-fix-b scripts/karat-env.sh" "G2-fix-b crates/karat-jobs/src/sjt.rs" "G2-fix-b Cargo.toml" "G2-fix-b docs/m5/handoff-g2fix.md" \
    "G2-fix-c crates/karat-meta/src/cache.rs" "G2-fix-c crates/karat-jobs/src/execute.rs" "G2-fix-c crates/karat-core/src/pystr.rs" \
    "G2-fix-c crates/karat-http/tests/perm_two_appstate.rs" "G2-fix-c crates/karat-doc/src/system_settings.rs" \
    "G2-fix-c docs/m5/handoff-g2fixb.md"; do
    read -r st p <<<"$case"
    check "tabel nyata: $st ditolak untuk $p" rejected_real "di luar kepemilikan $st" "$st" "$p"
done
# Path tahap gelombang 2 yang sudah ditutup, path ORCH, path G2-fix* (runner.rs, ci.sh, column.rs, pystr.rs, follow.rs,
# notifications.rs: baris G2-fix*, bukan S16..S21), dan path tanpa pemilik gelombang 3 (hook_order.rs: syarat selesai
# S17 tanpa baris Pemilik) ditolak untuk semua tahap gelombang 3.
for st in "${wave3[@]}"; do
    for p in scripts/ci.sh scripts/difftest.sh scripts/e2e-karat.sh scripts/oracle-sandbox.sh \
        crates/karat-difftest/src/runner.rs crates/karat-jobs/src/queue.rs crates/karat-jobs/src/cron.rs \
        crates/karat-doc/src/error_log.rs crates/karat-db/src/schema/column.rs crates/karat-core/src/pystr.rs \
        crates/karat-doc/src/doctype_validate.rs crates/karat-desk/src/user_admin/permission_manager.rs \
        crates/karat-doc/src/collab/follow.rs crates/karat-desk/src/misc/notifications.rs crates/karat-zxcvbn/src/matching.rs \
        crates/karat-doc/tests/hook_order.rs docs/difftest.md e2e/tests/error-log.spec.ts e2e/tests/helpers.ts \
        docs/m5/decisions.md docs/m5/interfaces.md docs/m5/handoff-keputusan.md docs/m5/workflows.tsv Cargo.toml \
        Cargo.lock THIRD_PARTY_NOTICES.md CLAUDE.md zz/acak.txt; do
        check "tabel nyata: $st ditolak untuk $p" rejected_real "di luar kepemilikan $st" "$st" "$p"
    done
done
# docs/m5/owners.tsv sendiri hanya milik ORCH (dan G3): salinan sintetis bawaan diubah sementara lalu dipulihkan.
echo ubah >>docs/m5/owners.tsv
check "tabel nyata: S16 ditolak untuk docs/m5/owners.tsv" rejected_real "di luar kepemilikan S16" S16 docs/m5/owners.tsv
check "tabel nyata: ORCH diterima untuk docs/m5/owners.tsv" test "$(dry_real ORCH docs/m5/owners.tsv)" = ORCH
check "tabel nyata: G3 diterima untuk docs/m5/owners.tsv" test "$(dry_real G3 docs/m5/owners.tsv)" = G3
for st in "${g2fix[@]}"; do
    check "tabel nyata: $st ditolak untuk docs/m5/owners.tsv" rejected_real "di luar kepemilikan $st" "$st" docs/m5/owners.tsv
done
git checkout -q -- docs/m5/owners.tsv
# File bersama (`*`) berlaku untuk semua tahap gelombang 3, termasuk baris registrasi controller (plan bagian 9).
for st in "${wave3[@]}" "${g2fix[@]}"; do
    for p in docs/stubs.md docs/deviations.md crates/karat-cli/src/lib.rs crates/karat-desk/src/lib.rs \
        crates/karat-desk/src/user_admin/mod.rs crates/karat-perm/src/hooks/mod.rs crates/karat-desk/src/search/mod.rs \
        crates/karat-doc/src/controller.rs crates/karat-doc/src/virtuals.rs crates/karat-doc/src/doc_events.rs; do
        check "tabel nyata: $st mendapat file bersama $p" test "$(dry_real "$st" "$p")" = "$st"
    done
done
# Setiap tahap gelombang 3 memiliki handoff sendiri dan tidak memiliki handoff tahap lain (gelombang 2 atau 4).
handoffs=(s16 s17 s18 s19 s20 s21)
for i in "${!wave3[@]}"; do
    st=${wave3[$i]}
    own=${handoffs[$i]}
    other=${handoffs[$(((i + 1) % ${#handoffs[@]}))]}
    check "tabel nyata: $st diterima untuk docs/m5/handoff-$own.md" test "$(dry_real "$st" "docs/m5/handoff-$own.md")" = "$st"
    check "tabel nyata: $st ditolak untuk docs/m5/handoff-$other.md" \
        rejected_real "di luar kepemilikan $st" "$st" "docs/m5/handoff-$other.md"
    check "tabel nyata: $st ditolak untuk docs/m5/handoff-s15.md" \
        rejected_real "di luar kepemilikan $st" "$st" docs/m5/handoff-s15.md
    check "tabel nyata: $st ditolak untuk docs/m5/handoff-s22.md" \
        rejected_real "di luar kepemilikan $st" "$st" docs/m5/handoff-s22.md
done
g2handoffs=(g2fix g2fixb g2fixc)
for i in "${!g2fix[@]}"; do
    st=${g2fix[$i]}
    own=${g2handoffs[$i]}
    other=${g2handoffs[$(((i + 1) % ${#g2handoffs[@]}))]}
    check "tabel nyata: $st diterima untuk docs/m5/handoff-$own.md" test "$(dry_real "$st" "docs/m5/handoff-$own.md")" = "$st"
    check "tabel nyata: $st ditolak untuk docs/m5/handoff-$other.md" \
        rejected_real "di luar kepemilikan $st" "$st" "docs/m5/handoff-$other.md"
    check "tabel nyata: $st ditolak untuk docs/m5/handoff-s16.md" \
        rejected_real "di luar kepemilikan $st" "$st" docs/m5/handoff-s16.md
done
# Bentuk tabel: tahap yang ada, tanpa pengecualian `!`, tanpa kurung kurawal, jumlah baris per tahap (sidik gelombang 3).
check "tabel nyata: tahap = * G2-fix G2-fix-b G2-fix-c G3 ORCH S16..S21" \
    test "$(awk -F'\t' '!/^#/ && NF { print $1 }' "$real" | LC_ALL=C sort -u | tr '\n' ' ')" \
    = '* G2-fix G2-fix-b G2-fix-c G3 ORCH S16 S17 S18 S19 S20 S21 '
check "tabel nyata: tanpa pengecualian !" test -z "$(awk -F'\t' '!/^#/ && $2 ~ /^!/' "$real")"
check "tabel nyata: tanpa kurung kurawal atau ** di pola" test -z "$(awk -F'\t' '!/^#/ && NF && ($2 ~ /[{}]/ || $2 ~ /\*\*/)' "$real")"
check "tabel nyata: setiap baris data 2-3 kolom" test -z "$(awk -F'\t' '!/^#/ && NF && (NF < 2 || NF > 3)' "$real")"
check "tabel nyata: tanpa baris (tahap, pola) ganda" test -z "$(awk -F'\t' '!/^#/ && NF && seen[$1 FS $2]++' "$real")"
check "tabel nyata: jumlah baris S16..S21 = 22 33 24 38 24 14, G2-fix* = 25 20 21, * = 7" \
    test "$(for st in "${wave3[@]}" "${g2fix[@]}" '*'; do
    awk -F'\t' -v s="$st" '$1 == s' "$real" | wc -l; done | tr '\n' ' ')" = '22 33 24 38 24 14 25 20 21 7 '
check "tabel nyata: G3 dan ORCH hanya punya baris *" \
    test "$(awk -F'\t' '($1 == "G3" || $1 == "ORCH") { print $1 ":" $2 }' "$real" | sort | tr '\n' ' ')" = 'G3:* ORCH:* '
check "tabel nyata: setiap tahap gelombang 3 punya handoff sendiri" \
    test "$(for st in "${wave3[@]}"; do awk -F'\t' -v s="$st" -v h="docs/m5/handoff-s${st#S}.md" '$1 == s && $2 == h' "$real"; done | wc -l)" = 6
check "tabel nyata: setiap agen G2-fix* punya handoff sendiri" \
    test "$(for i in "${!g2fix[@]}"; do awk -F'\t' -v s="${g2fix[$i]}" -v h="docs/m5/handoff-${g2handoffs[$i]}.md" '$1 == s && $2 == h' "$real"; done | wc -l)" = 3
check "tabel nyata: baris hunk file bersama bercatatan hunk" test -z "$(awk -F'\t' '!/^#/ && $1 != "*" &&
    ($2 == "docs/stubs.md" || $2 == "docs/deviations.md" || $2 == "scenarios/write/dbdiff.yaml" ||
     $2 == "crates/karat-http/tests/perm_two_appstate.rs" || $2 == "crates/karat-auth/src/login.rs" ||
     $2 == "crates/karat-auth/src/session.rs" || $2 == "crates/karat-cli/src/main.rs" ||
     $2 == "crates/karat-doc/src/lifecycle.rs" || $2 == "crates/karat-doc/src/version.rs" ||
     $2 == "crates/karat-desk/src/www/env.rs" || $2 == "crates/karat-desk/src/rest/mod.rs" ||
     $2 == "crates/karat-desk/src/boot/mod.rs" || $2 == "crates/karat-meta/src/user_settings.rs" ||
     $2 == "crates/karat-http/src/pipeline.rs" || $2 == "scripts/ci-acceptance-map.tsv" ||
     $2 == "Cargo.toml" || $2 == "crates/karat-core/src/pystr.rs" || $2 == "crates/karat-meta/src/lib.rs") &&
    $3 !~ /^hunk|, hunk/' "$real")"
# Tanpa konflik pemilik: setiap path yang diklaim dua tahap atau lebih (selain `*`, ORCH, G<n>) punya paling banyak satu
# baris tanpa catatan hunk (pemilik berkas); pola glob dicoba dengan `*` diganti `zz` (pencocokan seperti
# commit-own.sh). Pemeriksa diuji negatif dengan baris suntikan (path pemilik berkas tahap lain tanpa catatan hunk).
owner_conflicts() { # owner_conflicts <tabel>: cetak "<path>: <tahap...>" untuk setiap konflik
    local rows=() stv=() patv=() hunkv=() r a b c i j cand all plain a_all a_plain
    mapfile -t rows < <(awk -F'\t' '!/^#/ && NF && $1 != "*" && $1 != "ORCH" && $1 !~ /^G[0-9]+$/ { print $1 "\t" $2 "\t" $3 }' "$1")
    for r in "${rows[@]}"; do
        IFS=$'\t' read -r a b c <<<"$r"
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
            [[ $all == *" ${stv[$j]} "* ]] || all+="${stv[$j]} "
            if ((hunkv[j] == 0)) && [[ $plain != *" ${stv[$j]} "* ]]; then plain+="${stv[$j]} "; fi
        done
        read -ra a_all <<<"$all"
        read -ra a_plain <<<"$plain"
        if ((${#a_all[@]} >= 2 && ${#a_plain[@]} >= 2)); then echo "$cand:$plain"; fi
    done | sort -u
}
conflicts=$(owner_conflicts "$real")
check "tabel nyata: tanpa konflik pemilik (path dua tahap tanpa catatan hunk)" test -z "$conflicts"
[[ -z $conflicts ]] || printf '     konflik: %s\n' "$conflicts"
cp "$real" "$work/owners-inject.tsv"
printf '%s\t%s\t%s\n' S17 crates/karat-doc/src/comment.rs 'suntikan uji negatif' >>"$work/owners-inject.tsv"
check "tabel nyata: pemeriksa konflik menangkap baris suntikan S17 comment.rs (pemilik berkas S19)" \
    test "$(owner_conflicts "$work/owners-inject.tsv")" = "crates/karat-doc/src/comment.rs: S19 S17 "
cp "$real" "$work/owners-inject.tsv"
printf '%s\t%s\t%s\n' S21 crates/karat-auth/src/session.rs 'hunk: suntikan kontrol' >>"$work/owners-inject.tsv"
check "tabel nyata: baris suntikan bercatatan hunk di file bersama bukan konflik" \
    test -z "$(owner_conflicts "$work/owners-inject.tsv")"
cp "$real" "$work/owners-inject.tsv"
printf '%s\t%s\t%s\n' G2-fix crates/karat-core/src/tx.rs 'suntikan uji negatif G2D-1' >>"$work/owners-inject.tsv"
check "tabel nyata: pemeriksa konflik menangkap baris suntikan G2-fix tx.rs (pemilik berkas S21)" \
    test "$(owner_conflicts "$work/owners-inject.tsv")" = "crates/karat-core/src/tx.rs: S21 G2-fix "
rm -f "$work/owners-inject.tsv"
for p in "${real_paths[@]}"; do
    rm -f "$p"
done
rm -rf zz oracle crates e2e scenarios docs/m5/owners-real.tsv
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
