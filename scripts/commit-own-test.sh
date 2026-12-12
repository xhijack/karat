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
# (G3-fix-h) memakai barisnya sendiri dan baris G<n>, bukan baris G<n>-fix. Kasus 9 membaca salinan tabel nyata
# docs/m4/owners.tsv (gelombang 4: S16, G3-fix-h, G3-fix `*` dengan pengecualian = pola S16 + G3-fix-h, G4 `*`).
# Kasus 10 dan 11 (review G1 A-1, A-2): path non-ASCII/ber-kutip dan baris atribusi yang dulu lolos.
set -euo pipefail

src_dir=$(cd "$(dirname "$0")" && pwd)
work=${1:-$(mktemp -d "${TMPDIR:-/tmp}/commit-own-test.XXXXXX")}
mkdir -p "$work"
repo=$work/repo
rm -rf "$repo"
mkdir -p "$repo/scripts" "$repo/docs/m3" "$repo/docs/m4" "$repo/a" "$repo/b" "$repo/shared"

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
# Tabel bawaan (docs/m4/owners.tsv, M4-D5). Kasus 1-7 memakai bawaannya tanpa COMMIT_OWN_OWNERS.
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
    S5a 'n5a/*' 'tahap terbelah' \
    S6b 'n6b/*' 'tahap terbelah' \
    S18 'n18/*' '' \
    B0 'bench/*' 'pengukuran dasar' \
    ORCH '*' 'orchestrator' \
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

# 8. Tabel bawaan docs/m4/owners.tsv, nama tahap M4, pengecualian `!`, tabel M3 lewat COMMIT_OWN_OWNERS (M4-D5).
mkdir -p n5a n6b n18 bench x3 m3only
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
check "S5a diterima dari tabel bawaan M4" test "$(dry S5a n5a/f.txt)" = S5a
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
check "G1-fix-h tetap mendapat baris bersama" test "$(dry G1-fix-h shared/kunci.txt)" = G1-fix-h
check "G1-fix-h menolak path di luar baris G1" rejected "di luar kepemilikan G1-fix-h" G1-fix-h n5a/f.txt
check "G2-fix-h tanpa baris G2 ditolak" rejected "tahap G2-fix-h tidak punya baris" G2-fix-h g/fix.txt
for bad in S0 S00 S100 S5c S5ab S5a-fix S1x B1 B00 G0 G10 G1fix G1-fixx G1-fix- G1-fix-hh G1-fix-1 G1-fixh G1-h \
    S1-fix-h G-1 ORCH2 orch X1 S-1 5a; do
    check "nama tahap tidak sah '$bad' ditolak" rejected "tahap tidak dikenal" "$bad" n5a/f.txt
done
check "S5a menolak path S6b (pesan menyebut docs/m4/owners.tsv)" \
    rejected "di luar kepemilikan S5a (docs/m4/owners.tsv)" S5a n6b/f.txt
check "S5a menolak campuran milik + asing" bash -c '! "$1" -s S5a -m "$2" --dry-run -- n5a n6b 2>/dev/null' _ "$co" "$msg"
check "S3 memiliki x3/milik-s3.txt" test "$(dry S3 x3/milik-s3.txt)" = S3
check "pengecualian ! menolak x3/milik-s2-fs.txt untuk S3" rejected "di luar kepemilikan S3" S3 x3/milik-s2-fs.txt
check "pengecualian ! menang atas baris *" rejected "di luar kepemilikan S3" S3 shared/kunci.txt
check "baris * tetap berlaku untuk tahap lain" test "$(dry S1 shared/kunci.txt)" = S1
check "tahap tanpa baris sendiri ditolak walau path bersama" rejected "tahap S8 tidak punya baris di docs/m4/owners.tsv" \
    S8 shared/z.txt
check "S24 (hanya tabel M3) ditolak tabel bawaan" rejected "tahap S24 tidak punya baris di docs/m4/owners.tsv" \
    S24 m3only/f.txt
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
mv docs/m4/owners.tsv "$work/m4-owners.tsv"
check "tanpa docs/m4/owners.tsv tidak jatuh ke tabel M3" rejected "tabel kepemilikan tidak ada" S1 a
mv "$work/m4-owners.tsv" docs/m4/owners.tsv
base=$(git rev-parse HEAD)
check "S05a commit nyata dengan tabel bawaan" "$co" -s S05a -m "$msg" -- n5a/f.txt >/dev/null
check "commit S5a hanya memuat n5a/f.txt" \
    test "$(git rev-list --count "$base"..HEAD):$(git show --name-only --format= HEAD)" = "1:n5a/f.txt"
rm -rf n6b n18 bench x3 g/fix.txt shared/kunci.txt
check "working tree bersih setelah kasus 8" test -z "$(git status --short)"

# 9. Tabel nyata docs/m4/owners.tsv gelombang 4 (regenerasi ORCH sesudah G3, M4-D22 c): S16, G3-fix-h (harness dan
#    CI), G3-fix (baris `*` dengan pengecualian `!` per pola positif S16 dan G3-fix-h; B12 dan port G12 memakai tag
#    yang sama), dan G4 `*`. Baris gelombang 3 (S9, S11, S14, S15, S17), G2-fix, dan G3 sudah dihapus, begitu pula
#    gelombang 1-2. Kasus ini terikat ke isi tabel gelombang 4; perbarui bersama regenerasi tabel di gerbang berikutnya.
cp "$src_dir/../docs/m4/owners.tsv" docs/m4/owners-real.tsv
real=docs/m4/owners-real.tsv
mkdir -p crates/karat-cli/tests crates/karat-difftest/src crates/karat-doc/src/file crates/karat-auth/src \
    crates/karat-http/src crates/karat-desk/src/boot e2e/tests/data scenarios/desk/realtime scenarios/desk/limited \
    scenarios/write/file zz
echo audit >crates/karat-cli/tests/oracle_methods.rs
echo sio >crates/karat-difftest/src/sio.rs
echo lib >crates/karat-difftest/src/lib.rs
echo pdf >crates/karat-doc/src/file/pdf.rs
echo user >crates/karat-auth/src/user.rs
echo lib >crates/karat-http/src/lib.rs
echo boot >crates/karat-desk/src/boot/mod.rs
echo perm >e2e/tests/desk-user-perm.spec.ts
echo limited >e2e/tests/desk-user-limited.spec.ts
echo helpers >e2e/tests/helpers.ts
echo setup >e2e/tests/global-setup.ts
echo data >e2e/tests/data/limited-can-read.json
echo ci >scripts/ci.sh
echo connect >scenarios/desk/realtime/connect.yaml
echo boot >scenarios/desk/limited/desk_boot.yaml
echo rt >scenarios/desk/limited/realtime_doc.yaml
echo upload >scenarios/desk/limited/upload_attach.yaml
echo pdf >scenarios/write/file/pdf.yaml
echo review >docs/m4/review-g3.md
echo stubs >docs/stubs.md
echo acak >zz/acak.txt
dry_real() { # dry_real <tahap> <path>: seperti dry, dengan tabel nyata
    COMMIT_OWN_OWNERS=$real "$co" -s "$1" -m "$msg" --dry-run -- "$2" 2>/dev/null |
        sed -n 's/^commit-own: dry-run \([^,]*\),.*/\1/p'
}
rejected_real() { # rejected_real <pola-pesan> <tahap> <path>: seperti rejected, dengan tabel nyata
    local out
    if out=$(COMMIT_OWN_OWNERS=$real "$co" -s "$2" -m "$msg" --dry-run -- "$3" 2>&1); then return 1; fi
    [[ $out == *"$1"* ]] || { echo "     pesan: $out"; return 1; }
}
check "tabel nyata: tanpa baris G3 lagi" test -z "$(awk -F'\t' '$1 == "G3"' "$real")"
for gone in S9 S11 S14 S15 S17 G2-fix G3 G1 G2 G1-fix S5b S6b S8 S10 S12 S13; do
    check "tabel nyata: $gone ditolak (tanpa baris)" rejected_real "tahap $gone tidak punya baris" "$gone" zz/acak.txt
done
# S16: pemilik plan bagian 3.2 ditambah spec @M4 dan data ekspektasinya, kecuali helper Playwright bersama.
check "tabel nyata: S16 diterima untuk crates/karat-cli/tests/oracle_methods.rs" \
    test "$(dry_real S16 crates/karat-cli/tests/oracle_methods.rs)" = S16
check "tabel nyata: S16 diterima untuk e2e/tests/desk-user-perm.spec.ts" \
    test "$(dry_real S16 e2e/tests/desk-user-perm.spec.ts)" = S16
check "tabel nyata: S016 diterima untuk e2e/tests/data/limited-can-read.json" \
    test "$(dry_real S016 e2e/tests/data/limited-can-read.json)" = S16
check "tabel nyata: S16 diterima untuk scenarios/desk/limited/desk_boot.yaml" \
    test "$(dry_real S16 scenarios/desk/limited/desk_boot.yaml)" = S16
check "tabel nyata: S16 ditolak untuk e2e/tests/helpers.ts (milik G3-fix-h)" \
    rejected_real "di luar kepemilikan S16" S16 e2e/tests/helpers.ts
check "tabel nyata: S16 ditolak untuk e2e/tests/global-setup.ts (milik G3-fix-h)" \
    rejected_real "di luar kepemilikan S16" S16 e2e/tests/global-setup.ts
check "tabel nyata: S16 ditolak untuk scenarios/desk/limited/realtime_doc.yaml (milik G3-fix-h)" \
    rejected_real "di luar kepemilikan S16" S16 scenarios/desk/limited/realtime_doc.yaml
check "tabel nyata: S16 ditolak untuk crates/karat-doc/src/file/pdf.rs" \
    rejected_real "di luar kepemilikan S16" S16 crates/karat-doc/src/file/pdf.rs
# G3-fix-h: harness dan CI; tidak mewarisi baris G3-fix.
check "tabel nyata: G3-fix-h diterima untuk scripts/ci.sh" test "$(dry_real G3-fix-h scripts/ci.sh)" = G3-fix-h
check "tabel nyata: G03-FIX-H diterima untuk crates/karat-difftest/src/sio.rs" \
    test "$(dry_real G03-FIX-H crates/karat-difftest/src/sio.rs)" = G3-fix-h
check "tabel nyata: G3-fix-h diterima untuk e2e/tests/helpers.ts" \
    test "$(dry_real G3-fix-h e2e/tests/helpers.ts)" = G3-fix-h
check "tabel nyata: G3-fix-h diterima untuk scenarios/desk/realtime/connect.yaml (K-G3-7)" \
    test "$(dry_real G3-fix-h scenarios/desk/realtime/connect.yaml)" = G3-fix-h
check "tabel nyata: G3-fix-h diterima untuk scenarios/desk/limited/realtime_doc.yaml (K-G3-7)" \
    test "$(dry_real G3-fix-h scenarios/desk/limited/realtime_doc.yaml)" = G3-fix-h
check "tabel nyata: G3-fix-h tetap mendapat file bersama docs/stubs.md" \
    test "$(dry_real G3-fix-h docs/stubs.md)" = G3-fix-h
check "tabel nyata: G3-fix-h ditolak untuk crates/karat-doc/src/file/pdf.rs" \
    rejected_real "di luar kepemilikan G3-fix-h" G3-fix-h crates/karat-doc/src/file/pdf.rs
check "tabel nyata: G3-fix-h ditolak untuk e2e/tests/desk-user-perm.spec.ts (milik S16)" \
    rejected_real "di luar kepemilikan G3-fix-h" G3-fix-h e2e/tests/desk-user-perm.spec.ts
check "tabel nyata: G3-fix-h ditolak untuk docs/m4/review-g3.md (milik G3-fix)" \
    rejected_real "di luar kepemilikan G3-fix-h" G3-fix-h docs/m4/review-g3.md
# G3-fix: `*` kecuali path S16 dan G3-fix-h (B12 dan port G12 memakai tag ini).
check "tabel nyata: G3-fix diterima untuk crates/karat-doc/src/file/pdf.rs (K-G3-1)" \
    test "$(dry_real G3-fix crates/karat-doc/src/file/pdf.rs)" = G3-fix
check "tabel nyata: G3-fix diterima untuk crates/karat-auth/src/user.rs (B12)" \
    test "$(dry_real G3-fix crates/karat-auth/src/user.rs)" = G3-fix
check "tabel nyata: G3-fix diterima untuk scenarios/write/file/pdf.yaml (K-G3-1)" \
    test "$(dry_real G3-fix scenarios/write/file/pdf.yaml)" = G3-fix
check "tabel nyata: G3-fix diterima untuk scenarios/desk/limited/upload_attach.yaml" \
    test "$(dry_real G3-fix scenarios/desk/limited/upload_attach.yaml)" = G3-fix
check "tabel nyata: G3-fix diterima untuk crates/karat-desk/src/boot/mod.rs" \
    test "$(dry_real G3-fix crates/karat-desk/src/boot/mod.rs)" = G3-fix
check "tabel nyata: G3-fix diterima untuk docs/m4/review-g3.md" test "$(dry_real G3-fix docs/m4/review-g3.md)" = G3-fix
check "tabel nyata: G3-fix tetap mendapat file bersama docs/stubs.md" test "$(dry_real G3-fix docs/stubs.md)" = G3-fix
check "tabel nyata: G3-fix tetap mendapat file bersama crates/karat-http/src/lib.rs (baris *)" \
    test "$(dry_real G3-fix crates/karat-http/src/lib.rs)" = G3-fix
check "tabel nyata: G3-fix ditolak untuk scripts/ci.sh (milik G3-fix-h)" \
    rejected_real "di luar kepemilikan G3-fix" G3-fix scripts/ci.sh
check "tabel nyata: G3-fix ditolak untuk crates/karat-difftest/src/lib.rs (pola G3-fix-h menang atas baris *)" \
    rejected_real "di luar kepemilikan G3-fix" G3-fix crates/karat-difftest/src/lib.rs
check "tabel nyata: G3-fix ditolak untuk e2e/tests/desk-user-limited.spec.ts (milik S16)" \
    rejected_real "di luar kepemilikan G3-fix" G3-fix e2e/tests/desk-user-limited.spec.ts
check "tabel nyata: G3-fix ditolak untuk crates/karat-cli/tests/oracle_methods.rs (milik S16)" \
    rejected_real "di luar kepemilikan G3-fix" G3-fix crates/karat-cli/tests/oracle_methods.rs
# G4: gerbang integrasi `*`.
for p in crates/karat-cli/tests/oracle_methods.rs e2e/tests/desk-user-perm.spec.ts e2e/tests/helpers.ts scripts/ci.sh \
    crates/karat-difftest/src/sio.rs crates/karat-doc/src/file/pdf.rs crates/karat-auth/src/user.rs \
    scenarios/desk/realtime/connect.yaml docs/m4/review-g3.md docs/stubs.md zz/acak.txt; do
    check "tabel nyata: G4 diterima untuk $p" test "$(dry_real G4 "$p")" = G4
done
check "tabel nyata: S16 memiliki docs/m4/handoff-s16.md" \
    test -n "$(awk -F'\t' '$1 == "S16" && $2 == "docs/m4/handoff-s16.md"' "$real")"
check "tabel nyata: G3-fix-h memiliki docs/m4/handoff-g3fixh.md" \
    test -n "$(awk -F'\t' '$1 == "G3-fix-h" && $2 == "docs/m4/handoff-g3fixh.md"' "$real")"
for h in docs/m4/review-g3.md docs/m4/handoff-g3fix.md docs/m4/handoff-b12.md docs/m4/handoff-g12port.md; do
    check "tabel nyata: G3-fix punya baris $h" test -n "$(awk -F'\t' -v h="$h" '$1 == "G3-fix" && $2 == h' "$real")"
done
# Setiap pola positif S16 dan G3-fix-h yang tidak dicakup baris `*` (glob bash, seperti commit-own.sh) punya tepat satu
# pengecualian G3-fix, dan G3-fix tidak mengecualikan pola lain.
mapfile -t shared_pats < <(awk -F'\t' '$1 == "*" { print $2 }' "$real")
wave4_patterns=$(awk -F'\t' '$1 ~ /^(S16|G3-fix-h)$/ && $2 !~ /^!/ { print $2 }' "$real" | sort -u |
    while IFS= read -r p; do
        for s in "${shared_pats[@]}"; do
            # shellcheck disable=SC2053  # pola glob disengaja
            [[ $p == $s ]] && continue 2
        done
        printf '%s\n' "$p"
    done)
fix_excludes=$(awk -F'\t' '$1 == "G3-fix" && $2 ~ /^!/ { print substr($2, 2) }' "$real" | sort)
check "tabel nyata: pola S16 + G3-fix-h tidak kosong" test -n "$wave4_patterns"
check "tabel nyata: pengecualian G3-fix = pola S16 + G3-fix-h" test "$wave4_patterns" = "$fix_excludes"
check "tabel nyata: pengecualian G3-fix tanpa duplikat" \
    test "$(printf '%s\n' "$fix_excludes" | uniq -d | wc -l)" -eq 0
check "tabel nyata: pengecualian G3-fix tidak menyentuh file bersama" test -z "$(comm -12 \
    <(printf '%s\n' "$fix_excludes") <(printf '%s\n' "${shared_pats[@]}" | sort))"
check "tabel nyata: S16 dan G3-fix-h tanpa pengecualian sendiri" \
    test -z "$(awk -F'\t' '$1 ~ /^(S16|G3-fix-h)$/ && $2 ~ /^!/' "$real")"
check "tabel nyata: G3-fix dan G4 punya baris *" \
    test "$(awk -F'\t' '($1 == "G3-fix" || $1 == "G4") && $2 == "*" { print $1 }' "$real" | sort | tr '\n' ' ')" = "G3-fix G4 "
rm -rf crates scenarios zz e2e scripts/ci.sh docs/m4/owners-real.tsv docs/m4/review-g3.md docs/stubs.md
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
((fail == 0))
