# Serah terima M5 tahap G2-fix-b (gelombang 3): schema dan antrean

G2-fix-b memperbaiki temuan review G2 kelas schema dan antrean (M5-D20, K-M5-30, K-M5-34;
[review-g2.md](review-g2.md) bagian 2-4), paralel dengan gelombang 3. Port 19522 (proses kedua 19527; OE
19796/19896/19996) menurut prompt tahap; baris komentar `owners.tsv` menulis 19332/19432, tidak dipakai. DB
`karat_m5g22` (DB OE `karat_m5g22_oe`). Path pemilik: baris `G2-fix-b` di `docs/m5/owners.tsv` (ORCH `753026a`).

Butir (urut prioritas, prompt tahap):

1. G2B-2 [harness]: pemindai `tidak_ada_ddl_di_luar_sql_ddl` memindai kode produksi sesudah `#[cfg(test)]` dan bentuk
   DDL yang diperluas, dengan uji negatif.
2. G2B-1 (K-M5-34: tiru 1067) dengan golden `get_definition` default besar; G2B-3 `announce_schema_change` di
   `trim_table` dan di `updatedb` yang gagal sebagian.
3. G2A-2 lalu G2A-1 (K-M5-34): jalur ulang `execute_job` menjalankan AfterRollback dan tidak membuang DeferredJobs commit
   tengah; item after-commit commit terakhir job dijalankan sebelum ack; teks DEV-47/DEV-29.
4. G2A-3 (Error Log deferred "Failed to run after transaction callback"), G2A-4 (`enqueue.lua` gagal saat Redis OOM),
   `truncate.lua` membersihkan entri kedaluwarsa (RQ `get_job_ids cleanup=True`).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff | selesai | (commit ini) |
| 1. G2B-2 pemindai DDL | selesai (lihat "Pengumuman untuk S16" di bawah). `crates/karat-db/src/schema/ddl.rs`: sumber dileksikal per byte (komentar `//`/`/* */` bersarang, string, raw string, char vs lifetime), setiap item `#[cfg(test)]` dibuang sampai `;`/kurung kurawal penutup (penghitung hanya di kode), bentuk `#[cfg(test)]` tak dikenal = uji gagal; pola dicocokkan atas seluruh berkas (lintas baris, `\` sambungan, `\n` di string, potongan `concat!`) dan diperluas (CREATE [OR REPLACE] [UNIQUE/FULLTEXT/SPATIAL/TEMPORARY] ..., ALTER [ONLINE/IGNORE] ..., DROP ..., RENAME ..., TRUNCATE [TABLE] tanpa backtick, OPTIMIZE/ANALYZE/REPAIR, [UN]LOCK TABLES). Pengecualian seluruh `karat-db/src/schema/` dicabut; baris teks DDL di `table.rs` diberi penanda `// ddl: lewat sql_ddl` (hunk). Uji negatif `pola_ddl_menangkap` (21 bentuk tertangkap, 7 kata biasa tidak) dan `pemindai_melihat_kode_sesudah_cfg_test` (sumber sintetis: DDL produksi sesudah `#[cfg(test)] mod`/`fn`/`use`/`const`, kurung kurawal di string/char/raw string/komentar, `sql_ddl(` dan penanda diizinkan). Sebelum perbaikan kedua uji baru gagal (bentuk baru tidak cocok regex lama, dan pemindai lama berhenti di `#[cfg(test)]` pertama, review G2B-2); `tidak_ada_ddl_di_luar_sql_ddl` di HEAD lulus (310 atribut `#[cfg(test)]` dikenali, 0 DDL di luar `sql_ddl`) | (commit ini) |

### Pengumuman untuk S16 (G2B-2, berlaku sejak commit ini)

Pemindai `karat-db` `schema::ddl::tests::tidak_ada_ddl_di_luar_sql_ddl` kini memindai seluruh `crates/*/src/**/*.rs`
kecuali `karat-difftest`, termasuk kode sesudah `#[cfg(test)]` dan `karat-db/src/schema/`. Jalur DDL baru S16
(`customize.rs`, `karat-doc/src/custom/*`, `rename_fieldname`) harus lewat `karat_db::schema::sql_ddl`/`sql_ddl_raw`
atau fungsi schema yang memakainya. Baris yang memuat teks DDL lolos bila baris itu (baris awal cocokan) memuat
`sql_ddl(`/`sql_ddl_raw(`, atau diberi komentar penanda `// ddl: lewat sql_ddl` (teks disusun di baris ini lalu
dijalankan lewat `sql_ddl` di baris lain; rustfmt memindah komentar sesudah `{` ke baris berikutnya, jadi taruh
sesudah literal string atau sebagai `/* ddl: lewat sql_ddl */`). Atribut `#[cfg(test)]` harus diikuti item (`mod`,
`fn`, `pub`, `use`, `impl`, `struct`, `enum`, `const`, `static`, `async`, `type`, `trait`, `let`, `macro_rules!`).

## Antarmuka nyata

(diisi per butir)

## Registri

(diisi per butir: teks DEV-29, DEV-47)

## Permintaan lintas tahap

(diisi per butir)

## Skenario untuk jendela G3

(diisi per butir)

## Isu terbuka

(diisi per butir)

## Lingkungan

- Worktree build `target/wt-g2fixb` (HEAD terlepas) dengan `CARGO_TARGET_DIR=target/wt-g2fixb-target`; `var` dan
  `reference` di worktree adalah symlink ke tree utama. Edit dan commit dari tree utama lewat `commit-own.sh`.
- DB pribadi `karat_m5g22` dan `var/sites-karat_m5g22` dari `scripts/karat-env.sh` (snapshot v5, tanpa `FORCE=1`).
