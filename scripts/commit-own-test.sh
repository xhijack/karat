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
# S3b (S03B, s3b) diterima dan terpisah dari S3. Kasus 9 membaca salinan tabel nyata docs/m5/owners.tsv (gelombang 4,
# regenerasi ORCH sesudah G3 dan ORCH pasca-G3: ORCH, S22..S25, G3-fix-u, G3-fix-j, G3-fix-h, G4; tahap gelombang 1-3,
# G1..G3, G1-fix*, G2-fix*, G3-fix dan G3-fix-a..d, tahap M4, G5, dan S26 ditolak; G4-fix memakai baris G4; kepemilikan
# dan penolakan silang S22..S25 dan ketiga lajur G3-fix; path tahap yang sudah ditutup ditolak untuk S22..S25; tanpa
# konflik pemilik, pemeriksanya diuji negatif dengan baris suntikan).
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

# 9. Tabel nyata docs/m5/owners.tsv gelombang 4 (regenerasi ORCH sesudah G3, M5-D22 c): baris bersama `*`, ORCH `*`,
#    S22..S25 persis dari butir "Pemilik" plan bagian 3.2 ditambah handoff-sNN.md, baris tabel bagian 9/4.1/4.2/5.1/5.2
#    yang memberi path ke tahap gelombang 4, baris stub S-MISC-05 S24 (K-M5-37), e2e/playwright.config.ts S24
#    (permintaan handoff-s09/wave2/wave3), penanda STUB S-DOC-15 di notification_log.rs S23, dan G4 `*`. Tahap gelombang
#    1-3 (S1..S21, S3b), G1..G3 (ditutup), G1-fix*, G2-fix*, G3-fix dan G3-fix-a..d (label butir handoff-wave3, bukan
#    tahap), tahap M4, G5, dan S26 tidak punya baris. G4-fix dan G4-fix-<huruf> memakai baris G4 selama G4 belum
#    ditutup. ORCH pasca-G3 (K-M5-47, K-M5-54) menambah lajur G3-fix-u, G3-fix-j, G3-fix-h (review-g3.md bagian 4.2 dan
#    4.3) dan celah gelombang 4 yang dilaporkan cb22615 (status manifest job dan backup-rt ci-parallel-test.sh S22; uji
#    between, validate_redirects, komentar widgets.rs, fancy-regex S23; ci-stats.py, global-setup.ts, D-4 Dock/Sidebar
#    S24). G3-fix-j menambah tiga baris skenario G3A-1 (`read/limit_digits_4301`, `write/validate/int_digits_4301`,
#    `write/customize/int_default_4301`) dan hunk sha2 docs/deps.md (K-M5-45 e) dengan izin orchestrator. S22 menambah
#    hunk CLIENT_DDL_FILES crates/karat-db/src/schema/ddl.rs (drop_site.rs) dengan izin orchestrator. Kasus ini
#    terikat ke isi tabel gelombang 4; perbarui bersama regenerasi tabel berikutnya (M5-D22 c).
cp "$src_dir/../docs/m5/owners.tsv" docs/m5/owners-real.tsv
real=docs/m5/owners-real.tsv
real_paths=(
    crates/karat-cli/src/admin/mod.rs crates/karat-cli/src/admin/set_config.rs crates/karat-desk/src/backups.rs
    crates/karat-http/src/pipeline.rs scripts/acceptance5.sh scripts/ci.sh scripts/ci-acceptance-map.tsv
    crates/karat-cli/tests/admin.rs scenarios/read/backups/route_forbidden.yaml
    scenarios/read/backups/route_admin_missing.yaml scenarios/read/backups/route_admin_indexerror.yaml
    scenarios/write/backups/route_traversal.yaml scenarios/desk/backups/page_admin.yaml
    scenarios/desk/backups/page_limited.yaml scenarios/desk/backups/page_load.yaml docs/difftest.md
    crates/karat-cli/src/main.rs
    crates/karat-core/src/dateutil/mod.rs crates/karat-core/src/dateutil/parser.rs crates/karat-core/src/sqlparse.rs
    crates/karat-core/tests/data/dateutil_corpus.jsonl crates/karat-core/tests/data/sqlparse_corpus.jsonl
    oracle/scripts/gen_dateutil_corpus.py oracle/scripts/gen_sqlparse_corpus.py crates/karat-core/src/cast.rs
    crates/karat-db/src/query/dates.rs crates/karat-db/src/query/dbutil.rs crates/karat-meta/src/loader.rs
    crates/karat-doc/src/format.rs crates/karat-doc/src/naming/rule.rs crates/karat-doc/src/validate.rs
    crates/karat-desk/src/www/redirect.rs crates/karat-meta/tests/cast_oracle.rs crates/karat-doc/tests/format_oracle.rs
    crates/karat-doc/tests/d4_paths.rs crates/karat-desk/src/misc/notification_log.rs
    scenarios/write/www/redirect_regex.yaml scenarios/read/filter_shape/between_non_ascii.yaml
    scenarios/write/naming/review_dnr_sanitize_column_upper.yaml
    e2e/tests/desk-sweep-m5.spec.ts e2e/tests/helpers.ts e2e/tests/data/fixtures.json
    crates/karat-cli/tests/stub_registry.rs crates/karat-cli/tests/oracle_methods.rs crates/karat-cli/tests/todo_registry.rs
    scripts/check-m5-docs.sh docs/adr/0003-stub-m1-melewati-m4.md e2e/tests/desk-password.spec.ts
    e2e/tests/error-log.spec.ts e2e/tests/desk-customize.spec.ts e2e/tests/desk-custom-field.spec.ts
    e2e/tests/desk-user-role.spec.ts e2e/tests/desk-my-settings.spec.ts e2e/tests/desk-timeline.spec.ts
    e2e/tests/desk-timeline-two.spec.ts e2e/tests/desk-jobs-scheduler.spec.ts e2e/tests/desk-slice.spec.ts
    e2e/tests/www-login.spec.ts e2e/playwright.config.ts
    scripts/bench.sh scripts/bench_summary.py scenarios/read/bench/points.yaml scenarios/read/bench/t11_customized.yaml
    docs/bench.md Makefile
    docs/stubs.md docs/deviations.md crates/karat-cli/src/lib.rs crates/karat-desk/src/lib.rs crates/karat-core/src/lib.rs
    crates/karat-desk/src/www/mod.rs crates/karat-doc/src/controller.rs crates/karat-doc/src/virtuals.rs
    crates/karat-doc/src/doc_events.rs
    docs/m5/handoff-s21.md docs/m5/handoff-s22.md docs/m5/handoff-s23.md docs/m5/handoff-s24.md docs/m5/handoff-s25.md
    docs/m5/handoff-s26.md
    crates/karat-doc/src/custom/custom_field.rs crates/karat-doc/src/user/user.rs crates/karat-doc/src/comment.rs
    crates/karat-jobs/src/scheduler.rs crates/karat-cli/src/restore.rs crates/karat-cli/src/backup/encrypt.rs
    crates/karat-core/src/tx.rs crates/karat-auth/src/login.rs crates/karat-http/tests/perm_two_appstate.rs
    scenarios/write/dbdiff.yaml crates/karat-meta/src/cache.rs crates/karat-difftest/src/runner.rs
    crates/karat-jobs/src/worker.rs crates/karat-doc/src/website_settings.rs scripts/oracle-sandbox.sh
    scripts/karat-env.sh scripts/difftest.sh scripts/e2e-karat.sh crates/karat-jobs/src/manifest.rs
    scripts/ci-parallel-test.sh crates/karat-db/src/query/filters/tests.rs scripts/report/ci-stats.py
    crates/karat-doc/src/lifecycle.rs e2e/tests/global-setup.ts e2e/tests/target-kind.ts crates/karat-doc/tests/hook_order.rs
    crates/karat-desk/src/nav/widgets.rs e2e/scripts/run-tagged.sh crates/karat-desk/Cargo.toml crates/karat-meta/src/cast.rs
    crates/karat-core/src/pyre.rs crates/karat-desk/tests/data/redirect_regex_corpus.jsonl oracle/scripts/gen_redirect_regex_corpus.py
    docs/m5/decisions.md docs/m5/interfaces.md docs/m5/handoff-keputusan.md docs/m5/workflows.tsv Cargo.toml Cargo.lock
    THIRD_PARTY_NOTICES.md CLAUDE.md docs/upstream-map.md CHANGELOG.md docs/spec-errata.md docs/m5/report.md zz/acak.txt
    crates/karat-desk/src/nav/dock.rs crates/karat-desk/src/nav/sidebar.rs
    crates/karat-desk/src/user_admin/account.rs crates/karat-doc/src/user/update.rs crates/karat-doc/src/user/validate.rs
    crates/karat-auth/src/session.rs crates/karat-auth/src/password.rs crates/karat-core/src/markdown/emphasis.rs
    crates/karat-core/src/markdown/mod.rs crates/karat-core/tests/data/markdown2_corpus.jsonl
    oracle/scripts/gen_markdown2_corpus.py crates/karat-desk/src/form/docinfo.rs crates/karat-desk/src/timeline/form_utils.rs
    scenarios/read/timeline/docinfo_comments.yaml scenarios/read/timeline/get_next.yaml
    crates/karat-desk/src/search/mentions.rs crates/karat-doc/src/collab/mentions.rs crates/karat-doc/src/user_group.rs
    scenarios/write/timeline/mentions_cache.yaml scenarios/write/user/reset_password_outgoing.yaml
    scenarios/write/user/change_password_outgoing.yaml crates/karat-perm/src/fields.rs crates/karat-desk/src/handler.rs
    crates/karat-doc/src/ops.rs crates/karat-desk/src/rest/mod.rs crates/karat-desk/src/rest/document_methods.rs
    crates/karat-doc/src/role.rs scenarios/write/role/replicate_role.yaml crates/karat-doc/src/naming/mod.rs
    crates/karat-doc/src/flags.rs crates/karat-doc/src/custom/property_setter.rs crates/karat-doc/src/contact.rs
    crates/karat-doc/src/file/ops.rs crates/karat-doc/src/child.rs crates/karat-desk/tests/g3fixu_reset.rs
    crates/karat-doc/tests/g3fixu_autoname.rs crates/karat-auth/tests/g3fixu_sesi.rs crates/karat-core/tests/g3fixu_md.rs
    docs/m5/handoff-g3fixu.md
    crates/karat-jobs/src/sjt.rs crates/karat-jobs/src/queue.rs crates/karat-jobs/src/lua/finish.lua
    crates/karat-jobs/src/lua/reap.lua crates/karat-jobs/src/lua/enqueue.lua crates/karat-jobs/src/testing.rs
    crates/karat-jobs/tests/g3fixj_slot.rs crates/karat-cli/tests/scheduler_two_procs.rs crates/karat-cli/src/mariadb.rs
    crates/karat-cli/src/backup/mod.rs crates/karat-cli/src/signals.rs crates/karat-cli/tests/backup_restore.rs
    crates/karat-cli/tests/g3fixj_sinyal.rs crates/karat-core/src/pystr.rs crates/karat-core/src/html/json_py.rs
    crates/karat-db/src/schema/column.rs crates/karat-db/src/schema/ddl.rs crates/karat-doc/src/serialize.rs
    crates/karat-core/tests/g3fixj_cint.rs crates/karat-db/tests/g3fixj_kolom.rs crates/karat-doc/tests/g3fixj_int.rs
    crates/karat-doc/Cargo.toml crates/karat-doc/src/submission_queue.rs docs/m5/handoff-g3fixj.md
    scenarios/write/customize/validation_errors.yaml crates/karat-difftest/src/logattr.rs crates/karat-difftest/src/main.rs
    crates/karat-difftest/tests/runner_o4.rs crates/karat-difftest/src/jobs_karat.rs crates/karat-http/src/log_barrier.rs
    crates/karat-auth/src/tracker.rs crates/karat-db/tests/cache_redis.rs crates/karat-desk/src/misc/scheduler.rs
    crates/karat-desk/src/nav/desktop_page.rs crates/karat-desk/src/nav/onboarding.rs crates/karat-doc/src/error_log.rs
    crates/karat-doc/src/global_search.rs crates/karat-doc/src/scheduled_job_type.rs crates/karat-http/src/rate_limit.rs
    docs/m5/ci.md docs/adr/0009-oracle-kedua-self-check-o6.md docs/m5/handoff-g3fixh.md
    crates/karat-db/src/query/list.rs crates/karat-desk/src/reportview.rs crates/karat-desk/src/rest/v2.rs
    scenarios/write/customize/unique_orphan.yaml crates/karat-desk/src/rest/v1.rs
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
wave4=(S22 S23 S24 S25)
# Contoh wajib regenerasi gelombang 4 (tahap "ORCH owners gelombang 4" butir 2).
check "tabel nyata: S22 diterima untuk crates/karat-cli/src/admin/set_config.rs" \
    test "$(dry_real S22 crates/karat-cli/src/admin/set_config.rs)" = S22
check "tabel nyata: S16 ditolak (gelombang 3 selesai, tanpa baris)" \
    rejected_real "tahap S16 tidak punya baris" S16 crates/karat-doc/src/custom/custom_field.rs
for p in zz/acak.txt scripts/ci.sh crates/karat-auth/src/login.rs Cargo.toml docs/stubs.md docs/m5/workflows.tsv \
    crates/karat-difftest/src/runner.rs crates/karat-cli/src/admin/set_config.rs crates/karat-core/src/dateutil/parser.rs \
    e2e/tests/helpers.ts scripts/bench.sh crates/karat-jobs/src/manifest.rs; do
    check "tabel nyata: G4 diterima untuk $p" test "$(dry_real G4 "$p")" = G4
    check "tabel nyata: ORCH diterima untuk $p" test "$(dry_real ORCH "$p")" = ORCH
done
check "tabel nyata: S022 dinormalkan ke S22" test "$(dry_real S022 docs/m5/handoff-s22.md)" = S22
check "tabel nyata: s23 dinormalkan ke S23" test "$(dry_real s23 crates/karat-core/src/sqlparse.rs)" = S23
check "tabel nyata: G04 dinormalkan ke G4" test "$(dry_real G04 zz/acak.txt)" = G4
# Tahap gelombang 1-3, gerbang G1..G3 yang sudah ditutup, G<n>-fix* gelombang sebelumnya (baris G2-fix* dihapus), G3-fix
# dan G3-fix-a..d (label butir handoff-wave3; lajur ORCH pasca-G3 bernama G3-fix-u/j/h), tahap M4, G5, dan S26 ditolak
# (tanpa baris).
for gone in S1 S2 S3 S3b S4 S5 S6 S7 S8 S9 S10 S11 S12 S13 S14 S15 S16 S17 S18 S19 S20 S21 G1 G2 G3 G1-fix G1-fix-b \
    G2-fix G2-fix-b G2-fix-c G3-fix G3-fix-a G3-fix-c G3-fix-d S5a S6b B0 G5 G5-fix S26; do
    check "tabel nyata: $gone ditolak (tanpa baris)" rejected_real "tahap $gone tidak punya baris" "$gone" zz/acak.txt
done
check "tabel nyata: G03-FIX-D dinormalkan ke G3-fix-d dan ditolak (tanpa baris)" \
    rejected_real "tahap G3-fix-d tidak punya baris" G03-FIX-D crates/karat-difftest/src/runner.rs
# G4-fix dan G4-fix-<huruf> memakai baris G4 selama G4 belum ditutup (M4-D20, diwarisi M5).
check "tabel nyata: G4-fix memakai baris G4" test "$(dry_real G4-fix zz/acak.txt)" = G4-fix
check "tabel nyata: G04-FIX dinormalkan ke G4-fix" test "$(dry_real G04-FIX scripts/ci.sh)" = G4-fix
check "tabel nyata: g4-fix-A dinormalkan ke G4-fix-a dan memakai baris G4" \
    test "$(dry_real g4-fix-A crates/karat-cli/src/main.rs)" = G4-fix-a
# Kepemilikan per tahap (plan bagian 3.2 "Pemilik"; hunk di file bersama dan baris tabel bagian 9/4.1/4.2/5.1/5.2).
for case in \
    "S22 crates/karat-cli/src/admin/mod.rs" "S22 crates/karat-desk/src/backups.rs" "S22 crates/karat-http/src/pipeline.rs" \
    "S22 scripts/acceptance5.sh" "S22 scripts/ci.sh" "S22 scripts/ci-acceptance-map.tsv" "S22 crates/karat-cli/tests/admin.rs" \
    "S22 scenarios/read/backups/route_forbidden.yaml" "S22 scenarios/read/backups/route_admin_missing.yaml" \
    "S22 scenarios/read/backups/route_admin_indexerror.yaml" "S22 scenarios/write/backups/route_traversal.yaml" \
    "S22 scenarios/desk/backups/page_admin.yaml" "S22 scenarios/desk/backups/page_limited.yaml" \
    "S22 scenarios/desk/backups/page_load.yaml" "S22 docs/difftest.md" "S22 crates/karat-cli/src/main.rs" \
    "S23 crates/karat-core/src/dateutil/mod.rs" "S23 crates/karat-core/src/dateutil/parser.rs" \
    "S23 crates/karat-core/src/sqlparse.rs" "S23 crates/karat-core/tests/data/dateutil_corpus.jsonl" \
    "S23 crates/karat-core/tests/data/sqlparse_corpus.jsonl" "S23 oracle/scripts/gen_dateutil_corpus.py" \
    "S23 oracle/scripts/gen_sqlparse_corpus.py" "S23 crates/karat-core/src/cast.rs" "S23 crates/karat-db/src/query/dates.rs" \
    "S23 crates/karat-db/src/query/dbutil.rs" "S23 crates/karat-meta/src/loader.rs" "S23 crates/karat-doc/src/format.rs" \
    "S23 crates/karat-doc/src/naming/rule.rs" "S23 crates/karat-doc/src/validate.rs" \
    "S23 crates/karat-desk/src/www/redirect.rs" "S23 crates/karat-meta/tests/cast_oracle.rs" \
    "S23 crates/karat-doc/tests/format_oracle.rs" "S23 crates/karat-doc/tests/d4_paths.rs" \
    "S23 crates/karat-desk/src/misc/notification_log.rs" "S23 scenarios/write/www/redirect_regex.yaml" \
    "S23 scenarios/read/filter_shape/between_non_ascii.yaml" \
    "S23 scenarios/write/naming/review_dnr_sanitize_column_upper.yaml" "S23 crates/karat-meta/src/cast.rs" \
    "S23 crates/karat-core/src/pyre.rs" "S23 crates/karat-desk/tests/data/redirect_regex_corpus.jsonl" \
    "S23 oracle/scripts/gen_redirect_regex_corpus.py" \
    "S24 e2e/tests/desk-sweep-m5.spec.ts" "S24 e2e/tests/helpers.ts" "S24 e2e/tests/data/fixtures.json" \
    "S24 crates/karat-cli/tests/stub_registry.rs" "S24 crates/karat-cli/tests/oracle_methods.rs" \
    "S24 crates/karat-cli/tests/todo_registry.rs" "S24 scripts/ci-acceptance-map.tsv" "S24 scripts/check-m5-docs.sh" \
    "S24 scripts/ci.sh" "S24 docs/adr/0003-stub-m1-melewati-m4.md" "S24 e2e/tests/desk-password.spec.ts" \
    "S24 e2e/tests/error-log.spec.ts" "S24 e2e/tests/desk-customize.spec.ts" "S24 e2e/tests/desk-custom-field.spec.ts" \
    "S24 e2e/tests/desk-user-role.spec.ts" "S24 e2e/tests/desk-my-settings.spec.ts" "S24 e2e/tests/desk-timeline.spec.ts" \
    "S24 e2e/tests/desk-timeline-two.spec.ts" "S24 e2e/tests/desk-jobs-scheduler.spec.ts" \
    "S24 e2e/tests/desk-slice.spec.ts" "S24 e2e/tests/www-login.spec.ts" "S24 e2e/playwright.config.ts" \
    "S25 scripts/bench.sh" "S25 scripts/bench_summary.py" "S25 scenarios/read/bench/points.yaml" \
    "S25 scenarios/read/bench/t11_customized.yaml" "S25 docs/bench.md" "S25 Makefile" \
    "S22 crates/karat-jobs/src/manifest.rs" "S22 scripts/ci-parallel-test.sh" "S22 crates/karat-db/src/schema/ddl.rs" \
    "S23 crates/karat-db/src/query/filters/tests.rs" "S23 crates/karat-doc/src/website_settings.rs" \
    "S23 crates/karat-desk/src/nav/widgets.rs" "S23 crates/karat-desk/Cargo.toml" \
    "S24 scripts/report/ci-stats.py" "S24 e2e/tests/global-setup.ts" "S24 crates/karat-desk/src/nav/dock.rs" \
    "S24 crates/karat-desk/src/nav/sidebar.rs"; do
    read -r st p <<<"$case"
    check "tabel nyata: $st diterima untuk $p" test "$(dry_real "$st" "$p")" = "$st"
done
# Lajur G3-fix (ORCH pasca-G3, K-M5-47, K-M5-54; review-g3.md bagian 4.2 dan 4.3). G03-FIX-U dinormalkan ke G3-fix-u.
check "tabel nyata: G03-FIX-U dinormalkan ke G3-fix-u" \
    test "$(dry_real G03-FIX-U crates/karat-desk/src/user_admin/account.rs)" = G3-fix-u
check "tabel nyata: g3-fix-J dinormalkan ke G3-fix-j" test "$(dry_real g3-fix-J crates/karat-cli/src/restore.rs)" = G3-fix-j
for case in \
    "G3-fix-u crates/karat-desk/src/user_admin/account.rs" "G3-fix-u crates/karat-doc/src/user/update.rs" \
    "G3-fix-u crates/karat-doc/src/user/validate.rs" "G3-fix-u crates/karat-auth/src/session.rs" \
    "G3-fix-u crates/karat-auth/src/password.rs" "G3-fix-u crates/karat-core/src/markdown/emphasis.rs" \
    "G3-fix-u crates/karat-core/tests/data/markdown2_corpus.jsonl" "G3-fix-u oracle/scripts/gen_markdown2_corpus.py" \
    "G3-fix-u crates/karat-desk/src/form/docinfo.rs" "G3-fix-u crates/karat-desk/src/timeline/form_utils.rs" \
    "G3-fix-u scenarios/read/timeline/docinfo_comments.yaml" "G3-fix-u scenarios/read/timeline/get_next.yaml" \
    "G3-fix-u crates/karat-desk/src/search/mentions.rs" "G3-fix-u crates/karat-doc/src/collab/mentions.rs" \
    "G3-fix-u crates/karat-doc/src/user_group.rs" "G3-fix-u scenarios/write/timeline/mentions_cache.yaml" \
    "G3-fix-u scenarios/write/user/reset_password_outgoing.yaml" \
    "G3-fix-u scenarios/write/user/change_password_outgoing.yaml" "G3-fix-u scenarios/write/dbdiff.yaml" \
    "G3-fix-u crates/karat-perm/src/fields.rs" "G3-fix-u crates/karat-http/tests/perm_two_appstate.rs" \
    "G3-fix-u crates/karat-desk/src/handler.rs" "G3-fix-u crates/karat-doc/src/ops.rs" \
    "G3-fix-u crates/karat-desk/src/rest/mod.rs" "G3-fix-u crates/karat-desk/src/rest/document_methods.rs" \
    "G3-fix-u crates/karat-doc/src/role.rs" "G3-fix-u scenarios/write/role/replicate_role.yaml" \
    "G3-fix-u crates/karat-doc/src/lifecycle.rs" "G3-fix-u crates/karat-doc/src/naming/mod.rs" \
    "G3-fix-u crates/karat-doc/src/flags.rs" "G3-fix-u crates/karat-doc/src/custom/custom_field.rs" \
    "G3-fix-u crates/karat-doc/src/custom/property_setter.rs" "G3-fix-u crates/karat-doc/src/contact.rs" \
    "G3-fix-u crates/karat-doc/src/file/ops.rs" "G3-fix-u crates/karat-doc/src/child.rs" "G3-fix-u docs/stubs.md" \
    "G3-fix-u docs/deviations.md" "G3-fix-u crates/karat-desk/tests/g3fixu_reset.rs" \
    "G3-fix-u crates/karat-doc/tests/g3fixu_autoname.rs" "G3-fix-u crates/karat-auth/tests/g3fixu_sesi.rs" \
    "G3-fix-u crates/karat-core/tests/g3fixu_md.rs" "G3-fix-u docs/m5/handoff-g3fixu.md" \
    "G3-fix-j crates/karat-jobs/src/scheduler.rs" "G3-fix-j crates/karat-jobs/src/sjt.rs" \
    "G3-fix-j crates/karat-jobs/src/queue.rs" "G3-fix-j crates/karat-jobs/src/lua/finish.lua" \
    "G3-fix-j crates/karat-jobs/src/lua/reap.lua" "G3-fix-j crates/karat-jobs/src/lua/enqueue.lua" \
    "G3-fix-j crates/karat-jobs/src/testing.rs" "G3-fix-j crates/karat-jobs/tests/g3fixj_slot.rs" \
    "G3-fix-j crates/karat-cli/tests/scheduler_two_procs.rs" "G3-fix-j crates/karat-cli/src/restore.rs" \
    "G3-fix-j crates/karat-cli/src/mariadb.rs" "G3-fix-j crates/karat-cli/src/backup/mod.rs" \
    "G3-fix-j crates/karat-cli/src/signals.rs" "G3-fix-j crates/karat-cli/tests/backup_restore.rs" \
    "G3-fix-j crates/karat-cli/tests/g3fixj_sinyal.rs" "G3-fix-j crates/karat-core/src/pystr.rs" \
    "G3-fix-j crates/karat-core/src/html/json_py.rs" "G3-fix-j crates/karat-db/src/schema/column.rs" \
    "G3-fix-j crates/karat-db/src/schema/ddl.rs" "G3-fix-j crates/karat-doc/src/serialize.rs" \
    "G3-fix-j crates/karat-doc/src/validate.rs" "G3-fix-j crates/karat-core/tests/g3fixj_cint.rs" \
    "G3-fix-j crates/karat-db/tests/g3fixj_kolom.rs" "G3-fix-j crates/karat-doc/tests/g3fixj_int.rs" \
    "G3-fix-j crates/karat-doc/Cargo.toml" "G3-fix-j Cargo.lock" "G3-fix-j crates/karat-doc/src/submission_queue.rs" \
    "G3-fix-j docs/stubs.md" "G3-fix-j docs/deviations.md" "G3-fix-j docs/m5/handoff-g3fixj.md" \
    "G3-fix-j crates/karat-db/src/query/list.rs" "G3-fix-j crates/karat-desk/src/reportview.rs" \
    "G3-fix-j crates/karat-desk/src/rest/v2.rs" "G3-fix-h scenarios/write/customize/unique_orphan.yaml" \
    "G3-fix-u crates/karat-desk/src/rest/v1.rs" "G3-fix-u crates/karat-desk/src/rest/v2.rs" \
    "G3-fix-h scenarios/write/customize/validation_errors.yaml" "G3-fix-h crates/karat-difftest/src/runner.rs" \
    "G3-fix-h crates/karat-difftest/src/logattr.rs" "G3-fix-h crates/karat-difftest/src/main.rs" \
    "G3-fix-h crates/karat-difftest/tests/runner_o4.rs" "G3-fix-h crates/karat-difftest/src/jobs_karat.rs" \
    "G3-fix-h crates/karat-http/src/pipeline.rs" "G3-fix-h crates/karat-http/src/log_barrier.rs" \
    "G3-fix-h crates/karat-jobs/src/worker.rs" "G3-fix-h scripts/difftest.sh" "G3-fix-h scripts/ci-parallel-test.sh" \
    "G3-fix-h crates/karat-auth/src/tracker.rs" "G3-fix-h crates/karat-db/tests/cache_redis.rs" \
    "G3-fix-h crates/karat-desk/src/misc/scheduler.rs" "G3-fix-h crates/karat-desk/src/nav/desktop_page.rs" \
    "G3-fix-h crates/karat-desk/src/nav/onboarding.rs" "G3-fix-h crates/karat-doc/src/error_log.rs" \
    "G3-fix-h crates/karat-doc/src/global_search.rs" "G3-fix-h crates/karat-doc/src/scheduled_job_type.rs" \
    "G3-fix-h crates/karat-doc/src/user/update.rs" "G3-fix-h crates/karat-http/src/rate_limit.rs" \
    "G3-fix-h crates/karat-jobs/src/queue.rs" "G3-fix-h crates/karat-jobs/src/scheduler.rs" "G3-fix-h docs/difftest.md" \
    "G3-fix-h docs/m5/ci.md" "G3-fix-h docs/adr/0009-oracle-kedua-self-check-o6.md" "G3-fix-h docs/m5/handoff-g3fixh.md"; do
    read -r st p <<<"$case"
    check "tabel nyata: $st diterima untuk $p" test "$(dry_real "$st" "$p")" = "$st"
done
# Lajur G3-fix ditolak di path lajur lain dan tahap gelombang 4 yang bukan hunk-nya, di path ORCH, dan di handoff lain.
for case in \
    "G3-fix-u crates/karat-cli/src/restore.rs" "G3-fix-u crates/karat-difftest/src/runner.rs" \
    "G3-fix-u crates/karat-jobs/src/scheduler.rs" "G3-fix-u crates/karat-desk/src/backups.rs" \
    "G3-fix-u crates/karat-core/src/sqlparse.rs" "G3-fix-u scripts/bench.sh" "G3-fix-u scripts/ci.sh" \
    "G3-fix-u crates/karat-cli/tests/stub_registry.rs" "G3-fix-u docs/adr/0003-stub-m1-melewati-m4.md" \
    "G3-fix-u crates/karat-doc/Cargo.toml" "G3-fix-u Cargo.lock" "G3-fix-u crates/karat-doc/src/naming/rule.rs" \
    "G3-fix-u crates/karat-doc/src/validate.rs" "G3-fix-u docs/m5/handoff-g3fixj.md" "G3-fix-u docs/m5/decisions.md" \
    "G3-fix-j crates/karat-desk/src/user_admin/account.rs" "G3-fix-j crates/karat-difftest/src/logattr.rs" \
    "G3-fix-j crates/karat-cli/src/admin/set_config.rs" "G3-fix-j crates/karat-cli/src/main.rs" \
    "G3-fix-j docs/difftest.md" "G3-fix-j crates/karat-core/src/markdown/emphasis.rs" \
    "G3-fix-j crates/karat-doc/src/lifecycle.rs" "G3-fix-j scripts/acceptance5.sh" "G3-fix-j crates/karat-jobs/src/manifest.rs" \
    "G3-fix-j crates/karat-jobs/src/worker.rs" "G3-fix-j docs/m5/handoff-g3fixh.md" "G3-fix-j Cargo.toml" \
    "G3-fix-h crates/karat-jobs/src/lua/finish.lua" "G3-fix-h crates/karat-core/src/markdown/emphasis.rs" \
    "G3-fix-h crates/karat-desk/src/search/mentions.rs" "G3-fix-h crates/karat-doc/src/lifecycle.rs" \
    "G3-fix-h crates/karat-cli/src/restore.rs" "G3-fix-h scripts/ci.sh" "G3-fix-h Cargo.lock" \
    "G3-fix-h crates/karat-doc/Cargo.toml" "G3-fix-h crates/karat-cli/src/main.rs" "G3-fix-h scripts/bench.sh" \
    "G3-fix-h e2e/tests/helpers.ts" "G3-fix-h docs/m5/handoff-g3fixu.md" "G3-fix-h docs/m5/workflows.tsv" \
    "G3-fix-u scenarios/write/customize/unique_orphan.yaml" "G3-fix-h crates/karat-desk/src/reportview.rs" \
    "G3-fix-u crates/karat-desk/src/reportview.rs" "G3-fix-h crates/karat-desk/src/rest/v1.rs"; do
    read -r st p <<<"$case"
    check "tabel nyata: $st ditolak untuk $p" rejected_real "di luar kepemilikan $st" "$st" "$p"
done
# Path lajur G3-fix ditolak untuk tahap gelombang 4 (kecuali hunk yang tabel berikan ke tahap itu).
for st in "${wave4[@]}"; do
    for p in crates/karat-desk/src/user_admin/account.rs crates/karat-core/src/markdown/emphasis.rs \
        crates/karat-desk/src/timeline/form_utils.rs crates/karat-jobs/src/sjt.rs crates/karat-cli/src/mariadb.rs \
        crates/karat-doc/src/submission_queue.rs crates/karat-difftest/src/logattr.rs \
        scenarios/write/customize/validation_errors.yaml docs/m5/handoff-g3fixu.md docs/m5/handoff-g3fixj.md \
        docs/m5/handoff-g3fixh.md; do
        check "tabel nyata: $st ditolak untuk $p" rejected_real "di luar kepemilikan $st" "$st" "$p"
    done
done
# Penolakan silang antartahap gelombang 4 (path berkas milik tahap lain, termasuk hunk yang tidak diberikan).
for case in \
    "S22 crates/karat-core/src/sqlparse.rs" "S22 crates/karat-desk/src/www/redirect.rs" "S22 crates/karat-doc/src/validate.rs" \
    "S22 crates/karat-desk/src/misc/notification_log.rs" "S22 scripts/check-m5-docs.sh" \
    "S22 crates/karat-cli/tests/stub_registry.rs" "S22 e2e/tests/helpers.ts" "S22 docs/adr/0003-stub-m1-melewati-m4.md" \
    "S22 e2e/playwright.config.ts" "S22 scripts/bench.sh" "S22 Makefile" "S22 docs/bench.md" \
    "S23 crates/karat-desk/src/backups.rs" "S23 crates/karat-cli/src/admin/set_config.rs" "S23 crates/karat-http/src/pipeline.rs" \
    "S23 scripts/ci.sh" "S23 scripts/acceptance5.sh" "S23 docs/difftest.md" "S23 crates/karat-cli/src/main.rs" \
    "S23 scripts/ci-acceptance-map.tsv" "S23 e2e/tests/desk-sweep-m5.spec.ts" "S23 crates/karat-cli/tests/oracle_methods.rs" \
    "S23 scripts/bench_summary.py" "S23 scenarios/read/bench/points.yaml" \
    "S24 crates/karat-cli/src/admin/set_config.rs" "S24 crates/karat-desk/src/backups.rs" "S24 crates/karat-cli/tests/admin.rs" \
    "S24 scenarios/read/backups/route_forbidden.yaml" "S24 docs/difftest.md" "S24 crates/karat-cli/src/main.rs" \
    "S24 crates/karat-http/src/pipeline.rs" "S24 crates/karat-core/src/sqlparse.rs" "S24 crates/karat-doc/tests/d4_paths.rs" \
    "S24 scenarios/write/www/redirect_regex.yaml" "S24 scripts/bench.sh" "S24 Makefile" "S24 docs/bench.md" \
    "S25 crates/karat-desk/src/backups.rs" "S25 crates/karat-core/src/dateutil/parser.rs" "S25 e2e/tests/helpers.ts" \
    "S25 scripts/check-m5-docs.sh" "S25 e2e/tests/desk-sweep-m5.spec.ts" "S25 scripts/acceptance5.sh" "S25 scripts/ci.sh" \
    "S25 scripts/ci-acceptance-map.tsv" "S25 docs/difftest.md" "S25 crates/karat-meta/src/loader.rs"; do
    read -r st p <<<"$case"
    check "tabel nyata: $st ditolak untuk $p" rejected_real "di luar kepemilikan $st" "$st" "$p"
done
# Path tahap gelombang 3 dan G2-fix* yang sudah ditutup, path ORCH/G4/S26, path lajur G3-fix (lifecycle.rs,
# scheduler.rs, restore.rs, runner.rs, perm_two_appstate.rs), dan path tanpa pemilik gelombang 4 (pola hook_order.rs
# gelombang 3) ditolak untuk semua tahap gelombang 4. Celah cb22615 yang kini diberikan (manifest.rs,
# ci-parallel-test.sh S22; filters/tests.rs, website_settings.rs, widgets.rs, karat-desk/Cargo.toml S23; ci-stats.py,
# global-setup.ts S24) diuji di bawah: ditolak untuk tahap gelombang 4 lainnya.
for st in "${wave4[@]}"; do
    for p in crates/karat-doc/src/custom/custom_field.rs crates/karat-doc/src/user/user.rs crates/karat-doc/src/comment.rs \
        crates/karat-jobs/src/scheduler.rs crates/karat-cli/src/restore.rs crates/karat-cli/src/backup/encrypt.rs \
        crates/karat-core/src/tx.rs crates/karat-auth/src/login.rs crates/karat-http/tests/perm_two_appstate.rs \
        scenarios/write/dbdiff.yaml crates/karat-meta/src/cache.rs crates/karat-difftest/src/runner.rs \
        crates/karat-jobs/src/worker.rs scripts/oracle-sandbox.sh \
        scripts/karat-env.sh scripts/difftest.sh scripts/e2e-karat.sh \
        crates/karat-doc/src/lifecycle.rs e2e/tests/target-kind.ts \
        crates/karat-doc/tests/hook_order.rs e2e/scripts/run-tagged.sh \
        docs/m5/decisions.md docs/m5/interfaces.md docs/m5/handoff-keputusan.md \
        docs/m5/workflows.tsv Cargo.toml Cargo.lock THIRD_PARTY_NOTICES.md CLAUDE.md docs/upstream-map.md CHANGELOG.md \
        docs/spec-errata.md docs/m5/report.md zz/acak.txt; do
        check "tabel nyata: $st ditolak untuk $p" rejected_real "di luar kepemilikan $st" "$st" "$p"
    done
done
# Hunk CLIENT_DDL_FILES ddl.rs (S22, izin orchestrator): tahap gelombang 4 lain ditolak.
for st in S23 S24 S25; do
    check "tabel nyata: $st ditolak untuk crates/karat-db/src/schema/ddl.rs (hunk milik S22 dan G3-fix-j)" \
        rejected_real "di luar kepemilikan $st" "$st" crates/karat-db/src/schema/ddl.rs
done
# Celah cb22615: hanya tahap penerimanya (ORCH pasca-G3).
for case in \
    "S22 crates/karat-jobs/src/manifest.rs" "S22 scripts/ci-parallel-test.sh" "S23 crates/karat-db/src/query/filters/tests.rs" \
    "S23 crates/karat-doc/src/website_settings.rs" "S23 crates/karat-desk/src/nav/widgets.rs" "S23 crates/karat-desk/Cargo.toml" \
    "S24 scripts/report/ci-stats.py" "S24 e2e/tests/global-setup.ts" "S24 crates/karat-desk/src/nav/dock.rs" \
    "S24 crates/karat-desk/src/nav/sidebar.rs"; do
    read -r owner p <<<"$case"
    for st in "${wave4[@]}"; do
        [[ $st == "$owner" ]] && continue
        check "tabel nyata: $st ditolak untuk $p (celah milik $owner)" rejected_real "di luar kepemilikan $st" "$st" "$p"
    done
done
# docs/m5/owners.tsv sendiri hanya milik ORCH (dan G4, G4-fix lewat baris G4): salinan sintetis bawaan diubah sementara
# lalu dipulihkan.
echo ubah >>docs/m5/owners.tsv
for st in "${wave4[@]}" G3-fix-u G3-fix-j G3-fix-h; do
    check "tabel nyata: $st ditolak untuk docs/m5/owners.tsv" rejected_real "di luar kepemilikan $st" "$st" docs/m5/owners.tsv
done
check "tabel nyata: ORCH diterima untuk docs/m5/owners.tsv" test "$(dry_real ORCH docs/m5/owners.tsv)" = ORCH
check "tabel nyata: G4 diterima untuk docs/m5/owners.tsv" test "$(dry_real G4 docs/m5/owners.tsv)" = G4
git checkout -q -- docs/m5/owners.tsv
# File bersama (`*`) berlaku untuk semua tahap gelombang 4 dan lajur G3-fix, termasuk baris registrasi controller (plan
# bagian 9).
for st in "${wave4[@]}" G3-fix-u G3-fix-j G3-fix-h; do
    for p in docs/stubs.md docs/deviations.md crates/karat-cli/src/lib.rs crates/karat-desk/src/lib.rs \
        crates/karat-core/src/lib.rs crates/karat-desk/src/www/mod.rs crates/karat-doc/src/controller.rs \
        crates/karat-doc/src/virtuals.rs crates/karat-doc/src/doc_events.rs; do
        check "tabel nyata: $st mendapat file bersama $p" test "$(dry_real "$st" "$p")" = "$st"
    done
done
# Setiap tahap gelombang 4 memiliki handoff sendiri dan tidak memiliki handoff tahap lain (gelombang 3 atau 5).
handoffs=(s22 s23 s24 s25)
for i in "${!wave4[@]}"; do
    st=${wave4[$i]}
    own=${handoffs[$i]}
    other=${handoffs[$(((i + 1) % ${#handoffs[@]}))]}
    check "tabel nyata: $st diterima untuk docs/m5/handoff-$own.md" test "$(dry_real "$st" "docs/m5/handoff-$own.md")" = "$st"
    check "tabel nyata: $st ditolak untuk docs/m5/handoff-$other.md" \
        rejected_real "di luar kepemilikan $st" "$st" "docs/m5/handoff-$other.md"
    check "tabel nyata: $st ditolak untuk docs/m5/handoff-s21.md" \
        rejected_real "di luar kepemilikan $st" "$st" docs/m5/handoff-s21.md
    check "tabel nyata: $st ditolak untuk docs/m5/handoff-s26.md" \
        rejected_real "di luar kepemilikan $st" "$st" docs/m5/handoff-s26.md
done
# Bentuk tabel: tahap yang ada, tanpa pengecualian `!`, tanpa kurung kurawal, jumlah baris per tahap (sidik gelombang 4).
check "tabel nyata: tahap = * G3-fix-h G3-fix-j G3-fix-u G4 ORCH S22..S25" \
    test "$(awk -F'\t' '!/^#/ && NF { print $1 }' "$real" | LC_ALL=C sort -u | tr '\n' ' ')" = '* G3-fix-h G3-fix-j G3-fix-u G4 ORCH S22 S23 S24 S25 '
check "tabel nyata: tanpa pengecualian !" test -z "$(awk -F'\t' '!/^#/ && $2 ~ /^!/' "$real")"
check "tabel nyata: tanpa kurung kurawal atau ** di pola" test -z "$(awk -F'\t' '!/^#/ && NF && ($2 ~ /[{}]/ || $2 ~ /\*\*/)' "$real")"
check "tabel nyata: setiap baris data 2-3 kolom" test -z "$(awk -F'\t' '!/^#/ && NF && (NF < 2 || NF > 3)' "$real")"
check "tabel nyata: tanpa baris (tahap, pola) ganda" test -z "$(awk -F'\t' '!/^#/ && NF && seen[$1 FS $2]++' "$real")"
check "tabel nyata: jumlah baris S22..S25 = 21 32 27 6, * = 7, G3-fix-u/j/h = 43 37 28" \
    test "$(for st in "${wave4[@]}" '*' G3-fix-u G3-fix-j G3-fix-h; do awk -F'\t' -v s="$st" '$1 == s' "$real" | wc -l; done | tr '\n' ' ')" = '21 32 27 6 7 43 37 28 '
check "tabel nyata: setiap lajur G3-fix punya handoff sendiri" \
    test "$(for x in u j h; do awk -F'\t' -v s="G3-fix-$x" -v h="docs/m5/handoff-g3fix$x.md" '$1 == s && $2 == h' "$real"; done | wc -l)" = 3
check "tabel nyata: G4 dan ORCH hanya punya baris *" \
    test "$(awk -F'\t' '($1 == "G4" || $1 == "ORCH") { print $1 ":" $2 }' "$real" | sort | tr '\n' ' ')" = 'G4:* ORCH:* '
check "tabel nyata: setiap tahap gelombang 4 punya handoff sendiri" \
    test "$(for st in "${wave4[@]}"; do awk -F'\t' -v s="$st" -v h="docs/m5/handoff-s${st#S}.md" '$1 == s && $2 == h' "$real"; done | wc -l)" = 4
check "tabel nyata: baris hunk file bersama bercatatan hunk" test -z "$(awk -F'\t' '!/^#/ && $1 != "*" &&
    ($2 == "docs/stubs.md" || $2 == "docs/deviations.md" || $2 == "scripts/ci.sh" || $2 == "scripts/ci-acceptance-map.tsv" ||
     $2 == "crates/karat-http/src/pipeline.rs" || $2 == "crates/karat-cli/src/main.rs" || $2 == "docs/difftest.md" ||
     $2 == "crates/karat-core/src/cast.rs" || $2 == "crates/karat-db/src/query/dates.rs" ||
     $2 == "crates/karat-db/src/query/dbutil.rs" || $2 == "crates/karat-meta/src/loader.rs" ||
     $2 == "crates/karat-doc/src/format.rs" || $2 == "crates/karat-doc/src/naming/rule.rs" ||
     $2 == "crates/karat-doc/src/validate.rs" || $2 == "crates/karat-desk/src/www/redirect.rs" ||
     $2 == "crates/karat-meta/tests/cast_oracle.rs" || $2 == "crates/karat-doc/tests/format_oracle.rs" ||
     $2 == "crates/karat-doc/tests/d4_paths.rs" || $2 == "crates/karat-desk/src/misc/notification_log.rs" ||
     $2 == "docs/bench.md" || $2 == "Makefile" || $2 == "scripts/ci-parallel-test.sh" ||
     $2 == "crates/karat-desk/Cargo.toml" || $2 == "crates/karat-doc/Cargo.toml" || $2 == "Cargo.lock" ||
     $2 == "crates/karat-desk/src/rest/mod.rs" || $2 == "crates/karat-doc/src/lifecycle.rs" ||
     $2 == "crates/karat-jobs/src/queue.rs" || $2 == "crates/karat-http/tests/perm_two_appstate.rs" ||
     $2 == "crates/karat-desk/src/handler.rs" || $2 == "crates/karat-doc/src/ops.rs" ||
     $2 == "crates/karat-auth/src/session.rs" || $2 == "docs/m5/ci.md" || $2 == "scenarios/write/dbdiff.yaml" ||
     $2 == "docs/adr/0009-oracle-kedua-self-check-o6.md" || $2 == "crates/karat-jobs/src/manifest.rs") &&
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
printf '%s\t%s\t%s\n' S22 scripts/check-m5-docs.sh 'suntikan uji negatif' >>"$work/owners-inject.tsv"
check "tabel nyata: pemeriksa konflik menangkap baris suntikan S22 check-m5-docs.sh (pemilik berkas S24)" \
    test "$(owner_conflicts "$work/owners-inject.tsv")" = "scripts/check-m5-docs.sh: S24 S22 "
cp "$real" "$work/owners-inject.tsv"
printf '%s\t%s\t%s\n' S25 scripts/ci.sh 'hunk: suntikan kontrol' >>"$work/owners-inject.tsv"
check "tabel nyata: baris suntikan bercatatan hunk di file bersama bukan konflik" \
    test -z "$(owner_conflicts "$work/owners-inject.tsv")"
cp "$real" "$work/owners-inject.tsv"
printf '%s\t%s\t%s\n' S23 'e2e/tests/*' 'suntikan uji negatif pola glob' >>"$work/owners-inject.tsv"
check "tabel nyata: pemeriksa konflik menangkap pola glob suntikan S23 e2e/tests/* (pemilik berkas S24)" \
    test "$(owner_conflicts "$work/owners-inject.tsv" | grep -c ': S24 S23 $')" -ge 1
rm -f "$work/owners-inject.tsv"
for p in "${real_paths[@]}"; do
    rm -f "$p"
done
rm -rf zz oracle crates e2e scenarios scripts/report docs/adr docs/m5/owners-real.tsv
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
