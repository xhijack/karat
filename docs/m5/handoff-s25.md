# Serah terima M5 tahap S25 (gelombang 4): persiapan bench M5 (T11, T12, memori M5a-M5d)

S25 menyiapkan bench NFR-2 M5 ([plan.md](plan.md) bagian 3.2 S25, `SPEC.md:461`, `SPEC.md:592`, M5-D24, K-M5-56):
titik T11 (`getdoc` KT Customized, c = 1 dan 8) dan T12 (`GET /api/resource/KT Customized` dengan kolom Custom Field di
`fields`) di `scripts/bench.sh`, mode memori `--mem` M5a (`karat worker` idle), M5b (`karat schedule` idle + CPU 60
detik), M5c (`karat dev` idle), M5d (50 siklus tambah/hapus Custom Field, VmRSS proses web sebelum/sesudah), ringkasan
`scripts/bench_summary.py`, skenario kesetaraan `scenarios/read/bench/`, bagian M5 (draf) `docs/bench.md`, dan baris
`bench` di `Makefile`. Gladi pengukuran memakai build release di `/mnt/01DBBA1D2B3C1F60/karat-release` (bukan angka
resmi; bench resmi milik S26b). Port 19325 (proses kedua 19425), DB `karat_m5s25`. Path pemilik: baris `S25` di
`docs/m5/owners.tsv`.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| 0. Kerangka handoff; build release HEAD `5a79c0d` di worktree `target/wt-s25` (slot `res-lock release`, `scripts/heavy.sh`): `karat` 8 menit 9 detik (sha256 `a5cddb67…`), `karat-difftest` 3 menit 26 detik | selesai | b24562f |
| 1. Skenario `read/bench/getdoc_customized` (T11) dan `read/bench/list_custom_fields` (T12), `milestone: M5`, baca saja tanpa `isolation`: self-check oracle hidup 2/2 lulus; oracle hidup vs Karat release HEAD `5a79c0d` 2/2 lulus (bersama `read/fixture/v5_getdoc` dan `read/customize/meta_merged`, 13/13 langkah); `karat-difftest --check` lulus | selesai | 2448dc0 |
| 2. `scripts/bench.sh` titik T11, T12 (set `m5`, `all` = T1..T12); `--mem` M3, M4, M5a-M5d (`m5`); `--points none` untuk run memori saja; bawaan DB/port M5 (`karat_m5s25`, 19325, `BENCH_PORT_B` 19425); `KARAT_JOBS_BACKEND` bawaan `redis`; urutan memori M5 sebelum M3/M4, jejak `m5d-trace.tsv`, `BENCH_BIN_REV` | selesai | 7e9f953, 9bbdb7f |
| 3. `scripts/bench_summary.py`: kolom `cpu_ms`/`window_s` memori, putusan `lt_150mb` (idle, M5a-M5d), `binary_rev`, rasio `-` untuk run satu sisi, selftest ujung ke ujung | selesai | 7e9f953, 9bbdb7f, 9bb361a |
| 4. Baris `bench` `Makefile`: `scripts/res-lock.sh run release -- scripts/heavy.sh scripts/bench.sh` (urutan kunci release -> heavy) | selesai | 7e9f953 |
| 5. Gladi Karat release (semua titik + M5a-M5d) dan sisi oracle (`oracle_lock_shared`, c <= 8, <= 10 menit): memori saja `s25mem-20261219T094326Z`, M5d 200 siklus `s25m5d-20261219T094739Z`, sisi oracle `s25-20261219T095343Z` (beban oracle 236 detik, ±9,5 menit di bawah kunci bersama, counter tetap), Karat penuh `s25k-20261219T100804Z`; DEV-50 terukur (K-M5-56) | selesai | 9bb361a |
| 6. `docs/bench.md` bagian 11 (draf M5): titik dan memori baru, protokol, gladi sisi oracle dan Karat, memori M5a-M5d, DEV-50 (K-M5-56), kandidat B12, prosedur S26b/G4 | selesai | 9bb361a |
| 7. Handoff lengkap (bagian 1-3, Registri, Notice, Upstream map, Ukuran, Lingkungan, Permintaan), cek akhir (fmt, clippy, deny hijau; 2 uji merah milik S22/S24), pembersihan | selesai | (commit ini) |

## 1. Antarmuka nyata

Tidak ada antarmuka Rust baru atau signature `interfaces.md` yang berubah. Antarmuka S25 adalah skrip:

- `scripts/bench.sh [opsi]`; pemanggilan berlapis kunci: `scripts/res-lock.sh run release --label bench --
  scripts/heavy.sh scripts/bench.sh ...` atau `make bench ARGS="..."`.
  - `--points core|m5|all|none|<daftar>`: `m5` = T11, T12; `all` = T1..T12; `none` = memori saja. Sisi dipaksa `karat`
    dan kunci bersama oracle tidak diambil. Dengan `none`, `--mem` wajib.
  - `--mem LIST`, dipisah koma: `M3`, `M4`, `M5a`, `M5b`, `M5c`, `M5d`, `m5`. `--mem-m3`/`--mem-m4` adalah alias.
    Urutan: M2, idle, M5a+M5b (bersama), M5d, M5c, M3, M4.
  - Env baru: `BENCH_PORT_B` (bawaan `BENCH_PORT`+100), `BENCH_SETTLE_S` (5), `BENCH_M5D_CYCLES` (50), `BENCH_BIN_REV`.
    `KARAT_JOBS_BACKEND` bawaan `redis`; M5a/M5b/M5c menolak nilai lain (exit 2). Bawaan `BENCH_DB` `karat_m5s25`,
    `BENCH_PORT` 19325 (dulu `karat_m4s17`/18317).
  - Proses tambahan: `karat worker`, `karat schedule`, `karat dev --port $BENCH_PORT_B --db-max-connections 4`. Semuanya
    memakai binary, sites, topologi DB, dan `KARAT_JOBS_BACKEND` yang sama dengan serve. Mereka tidak mewarisi fd kunci
    bersama oracle maupun `KARAT_DB_MAX_CONNECTIONS` pemanggil. Log masing-masing di `$out/{worker,schedule,dev}.log.gz`.
  - Berkas data mentah baru di `target/bench/<stamp>/`: `mem.tsv` (kolom tambahan `cpu_ms`, `window_s`),
    `m5d-codes.txt` (kode HTTP setiap request M5d), `m5d-trace.tsv` (VmRSS/RssAnon setiap 10 siklus), `events.txt`
    (start proses tambahan). `env.txt` ditambah baris `mem`, `jobs_backend`, `idle_s/settle_s/m5d_cycles/port_b`,
    `binary_rev`, `karat_m1_log_<proses>`, dan `m5d_non2xx`.
  - Exit code tetap: 0, 2, 3, 4. Dengan `--points none`, exit 4 tidak mungkin terjadi.
- `scripts/bench_summary.py`: `MEM_JUDGED` (`idle`, `M5a`..`M5d`) dan `mem_verdict(point, vmrss_kb)` ("ya", "TIDAK",
  atau ""; proses mati dianggap "TIDAK"). TSV memori mendapat kolom `lt_150mb`. Ringkasan Markdown mendapat kolom
  `CPU ms (jendela dtk)` dan `< 150 MB`. Selftest menjalankan `summary` ujung ke ujung di direktori sementara.
- Skenario: `scenarios/read/bench/getdoc_customized.yaml` (T11) dan `scenarios/read/bench/list_custom_fields.yaml`
  (T12). Path dan query-nya sama dengan `POINTS_ALL` `bench.sh` (`T12_PATH`).

## 2. Cara uji

```sh
export PATH=$HOME/.cargo/bin:$PATH
S=/tmp/claude-1001/s/655688306844/scratchpad/m5-s25   # scratch tahap (binary salinan, log)
# Prasyarat dan selftest (ringan, tanpa server):
scripts/bench.sh --dry-run --points all --mem m5,M4
python3 -I scripts/bench_summary.py selftest
# Build release (slot release dulu, lalu heavy; dari worktree HEAD supaya WIP tahap lain tidak ikut):
scripts/res-lock.sh run release --label S25-release -- scripts/heavy.sh \
  env CARGO_TARGET_DIR=/mnt/01DBBA1D2B3C1F60/karat-release cargo build --release --locked -p karat-cli
cp /mnt/01DBBA1D2B3C1F60/karat-release/release/karat $S/karat
# Skenario T11/T12 (oracle hidup baca saja; karat-difftest mengambil kunci bersama sendiri):
karat-difftest --self-check --only-exact read/bench/getdoc_customized --only-exact read/bench/list_custom_fields
DIFFTEST_KARAT_URL=http://127.0.0.1:19325 DIFFTEST_KARAT_DB=mysql://root:karat-oracle@127.0.0.1:3320/karat_m5s25 \
  DIFFTEST_KARAT_SITES=var/sites-karat_m5s25 karat-difftest --only-exact read/bench/getdoc_customized \
  --only-exact read/bench/list_custom_fields
# Gladi (setiap run: FORCE=1 KARAT_DB=karat_m5s25 KARAT_SITES_DIR=var/sites-karat_m5s25 scripts/karat-env.sh dulu
# supaya DB segar; bench.sh tanpa FORCE memakai DB yang ada):
B="BENCH_BIN=$S/karat BENCH_BIN_REV=5a79c0d BENCH_TSV_DIR=target/bench/tsv-s25"
scripts/res-lock.sh run release --label S25-bench -- scripts/heavy.sh env $B BENCH_STAMP=s25mem-<UTC> \
  scripts/bench.sh --points none --mem m5 --no-idle                                       # ±4 menit
scripts/res-lock.sh run release --label S25-bench -- scripts/heavy.sh env $B BENCH_M5D_CYCLES=200 \
  BENCH_STAMP=s25m5d-<UTC> scripts/bench.sh --points none --mem M5d --no-idle             # ±2 menit
DIFFTEST_ORACLE_DB=mysql://root:karat-oracle@127.0.0.1:3320/_3e181f3821d6dfc2 karat-difftest counters --out $S/c.json
scripts/res-lock.sh run release --label S25-bench -- scripts/heavy.sh env $B BENCH_STAMP=s25-<UTC> \
  scripts/bench.sh --polite --rounds 3 --duration 5s --points T1,T3,T7,T11,T12 --no-idle   # ±9,5 menit, oracle 236 dtk
DIFFTEST_ORACLE_DB=... karat-difftest counters --compare $S/c.json                         # 94 entri sama
scripts/res-lock.sh run release --label S25-bench -- scripts/heavy.sh env $B BENCH_STAMP=s25k-<UTC> \
  scripts/bench.sh --karat-only --points all --rounds 3 --duration 5s --mem m5,M4         # ±13 menit
```

Ukur DEV-50 (K-M5-56, Karat saja, DB pribadi): `karat serve` release di 19325 (`HEAVY_NOLOCK=1`, pool 4, topologi b).
Lalu `GET /api/method/frappe.desk.doctype.tag.tag.get_tagged_docs?doctype=KT%20Simple&tag=%25` sebagai Administrator
(sesi), `user_limited`, dan `user_perm` (token): satu pemanasan dan 10 request, median `time_total`. Jumlah query dibaca
dari span `request` log Karat (`queries`). Keadaan kedua: `INSERT INTO tabKT Simple (name, creation, modified,
modified_by, owner, title, _user_tags) SELECT CONCAT('bench-tag-', LPAD(seq, 5, '0')), NOW(6), NOW(6), 'Administrator',
'Administrator', CONCAT('Bench tag ', seq), ',kt-bench' FROM seq_1_to_2000`, hanya di DB pribadi. Hasil ada di
`docs/bench.md` 11.6.

Hasil gladi lengkap ada di `docs/bench.md` bagian 11. Data mentah (`target/bench/s25*`, `target/bench/tsv-s25/`) lokal
dan gitignored. Tidak ada salinan TSV di `docs/bench/`, karena pemiliknya S26.

## 3. Skenario

| Skenario | Langkah | Self-check oracle hidup | Oracle hidup vs Karat release `5a79c0d` |
| --- | --- | --- | --- |
| `read/bench/getdoc_customized` (T11) | 1 | 1/1 | 1/1 |
| `read/bench/list_custom_fields` (T12) | 1 | 1/1 | 1/1 |

Keduanya baca saja, `milestone: M5`, tanpa `isolation`. T12 memakai filter seed `kt5-` dan urutan bawaan dari Property
Setter `sort_field` = `title`, jadi tetap deterministik di oracle hidup. Fiturnya sudah ada sejak S16 (meta gabungan),
sehingga skenario ini lulus di Karat HEAD sejak awal. Perannya sama dengan `read/bench/*` M4, yaitu penjaga kesetaraan
body sebelum mengukur; skenario ini tidak menguji FR baru, jadi langkah "gagal di Karat" tidak berlaku. Jendela G4: tidak
ada skenario S25 yang menulis oracle (0 menit).

## Registri

Tidak ada baris stub atau deviasi baru maupun berubah. `docs/stubs.md` dan `docs/deviations.md` tidak disentuh.
K-M5-56 (biaya DEV-50) dicatat di `docs/bench.md` 11.6 sebagai catatan performa, bukan perubahan baris DEV-50.

## Notice

Tidak ada dependency, kode, atau data pihak ketiga baru. `oha` 1.17.0 tetap alat terpatok di luar `docs/deps.md`
(M4-D12, `docs/bench.md` bagian 1). Skrip memakai biner yang sudah ada: `mysql`, `curl`, `getconf`, dan sequence engine
MariaDB (`seq_1_to_N`), yang terakhir hanya untuk pengukuran DEV-50 manual.

## Upstream map

Tidak ada kode port baru. Rujukan upstream titik bench (untuk penggabungan G4/S26):

| Upstream (v16.63.1) | Karat (bench) |
| --- | --- |
| `frappe/desk/form/load.py:getdoc` + `frappe/model/meta.py:Meta.process` (`add_custom_fields`, `apply_property_setters`) | titik T11, `scenarios/read/bench/getdoc_customized.yaml` |
| `frappe/api/v1.py:document_list` -> `frappe/client.py:get_list` -> `frappe/model/db_query.py:DatabaseQuery.execute` (`set_order_by` dari meta gabungan) | titik T12, `scenarios/read/bench/list_custom_fields.yaml` |
| `frappe/custom/doctype/custom_field/custom_field.py:CustomField.on_update`, `on_trash` | siklus M5d `scripts/bench.sh` |
| `frappe/desk/doctype/tag/tag.py:get_tagged_docs` (60-63) | pengukuran DEV-50 `docs/bench.md` 11.6 |

## Ukuran

| Bagian | Baris |
| --- | --- |
| `scripts/bench.sh` | +234, -34 |
| `scripts/bench_summary.py` | +71, -8 (termasuk selftest ±40) |
| `Makefile` | 2 baris diubah |
| Skenario `read/bench/` (2 berkas) | 38 |
| `docs/bench.md` bagian 11 | 166 |

Perkiraan plan bagian 8: 300-600 baris skrip dan 100-200 baris uji/skenario, ditambah 2 skenario. Realisasinya ±305
baris skrip ditambah (42 dihapus), 38 baris skenario (2 skenario), selftest ±40 baris di `bench_summary.py`, dan
dokumen. Masih di dalam perkiraan. Waktu kerja ±2,5 jam, termasuk ±20 menit menunggu kunci giliran di belakang `acceptance5.sh` S22.

## Lingkungan

- Agen lain yang hidup bersamaan: S22, dengan OE `s22`, `acceptance5.sh`, dan commit-commitnya. Perintah berat S22 dan
  S25 bergiliran lewat `heavy.lock` (bench S25 menunggu ±3 dan ±4 menit di belakang `acceptance5.sh`). Load 1 menit
  host selama gladi 1,5-6,8. Oracle hidup tidak direstart dan tidak ditulis selain sesi login Administrator bench
  (logout di akhir). Counter oracle tetap (94 entri sebelum/sesudah run sisi oracle).
- Build release `/mnt/01DBBA1D2B3C1F60/karat-release` (tetap ada, dipakai bersama S26b): `karat` dan `karat-difftest`
  release `5a79c0d` menggantikan binary 13 Des. Disk `/mnt` 175 GB bebas.
- **Cek akhir** di worktree `target/wt-s25` pada HEAD `9bb361a` (`CARGO_TARGET_DIR=target/wt-s25-target`, lewat
  `scripts/heavy.sh`): `cargo fmt --check` dan `cargo clippy --workspace --all-targets -- -D warnings` hijau; `cargo deny
  check` hijau (`advisories ok, bans ok, licenses ok, sources ok`); `bench_summary.py selftest` dan `bench.sh --dry-run`
  hijau; `karat-difftest --check` lulus. `cargo test --workspace --no-fail-fast` **merah di 2 target milik tahap lain**,
  bukan path S25 (S25 tidak mengubah kode Rust):
  - `karat-cli --test oracle_methods` `registri_sama_dengan_karat_serve`: `lib.rs:registry` kini memanggil
    `admin::register` (S22 `45ef2d7`), sedangkan `REGISTER` di uji belum memuatnya. Berkas uji milik S24 (gel. 4).
  - `karat-db --lib` `schema::ddl::tests::tidak_ada_ddl_di_luar_sql_ddl`: "DDL di luar sql_ddl:
    karat-cli/src/admin/drop_site.rs:103" (S22, `drop-site`).
  Kedua butir dicatat untuk S22/S24/ORCH di bagian "Permintaan" di bawah. Saat cek ini S22 masih bekerja.
- **Pembersihan** selesai:
  - `karat serve`/worker/schedule/dev S25 tidak ada yang hidup; tidak ada penahan res-lock S25;
  - DB `karat_m5s25` dan user `karat_m5s25@'%'`/`@'10.0.2.1'` di-DROP; `var/sites-karat_m5s25` dihapus;
  - Redis `karat_m5s25|*` dikosongkan (7 kunci terakhir);
  - worktree `target/wt-s25` di-`git worktree remove`; `target/wt-s25-target` (9,5 GB) dihapus;
  - salinan binary di scratch dihapus.
  Tidak ada dokumen `e2e-`/`research-m5-` yang dibuat di oracle. Sesi oracle dari bench dan runner sudah di-logout.
  Yang sengaja dibiarkan: data mentah gladi `target/bench/s25*` dan `target/bench/tsv-s25/` (±13 MB, gitignored,
  dirujuk `docs/bench.md` 11), serta binary release di `/mnt/01DBBA1D2B3C1F60/karat-release` (bersama, dipakai S26b).

## Permintaan ke tahap lain dan ORCH

1. **S24** (pemilik `crates/karat-cli/tests/oracle_methods.rs`) dan **S22**: tambahkan `"admin"` ke `REGISTER`
   sebelum `"karat_jobs::manifest"` (urutan `lib.rs:registry` sejak `45ef2d7`), atau ORCH merutekan perbaikannya.
2. **S22** (`crates/karat-cli/src/admin/drop_site.rs:103`): `DROP DATABASE`/`DROP USER` dirangkai di luar
   `karat_db::schema::sql_ddl`, sehingga uji `tidak_ada_ddl_di_luar_sql_ddl` merah. Ada dua jalan: lewat penyusun DDL
   `karat-db`, atau daftar izin uji itu (pemilik `karat-db`).
3. **S26** (`docs/bench.md`, `docs/bench/**`):
   - baris "Status" di kepala `docs/bench.md` belum menyebut bagian 11; S25 sengaja hanya menambah bagian M5;
   - bench resmi memakai prosedur 11.7;
   - salin ringkasan TSV resmi ke `docs/bench/`;
   - tulis putusan NFR-2 M5 dengan prefiks baris yang berbeda dari bagian 10.
4. **S24** (`check-m5-docs.sh`): bila pemeriksa M5 menuntut putusan bench, baris di `docs/bench.md` bagian 11 belum
   berbentuk putusan. Draf memakai "Bacaan sementara"; putusan ditulis S26b.
5. **ORCH/review G4**: jendela G4 tidak butuh menit untuk S25. Butir periksa yang diusulkan:
   - urutan kunci `release` lalu `heavy` di `make bench` dan build release (lihat bagian 1);
   - M5d mendatar di ±100-111 MB, jadi tidak ada tanda kebocoran invalidasi meta;
   - biaya DEV-50 per baris (`docs/bench.md` 11.6) sebagai catatan M7.
