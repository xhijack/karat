# Serah terima M5 tahap S12 (gelombang 2): Customize I, schema sync dan DDL

S12 mengerjakan schema sync MariaDB ([plan.md](plan.md) bagian 3.2 S12, M5-D10 a-c, FR-DB-8): `karat-db/src/schema/`
(`type_map`, `get_definition`, `DbColumn.get_definition`, `default_changed*`, `validate_column_name`, `escape_default`,
`describe`, `DBTable.validate`, `MariaDBTable.alter`, `run_alter`, `drop_columns`, `rename_column`, `sql_ddl`) dan
`karat_meta::schema::{table_spec, updatedb, trim_table}`. Port 19312, DB `karat_m5s12`, OE 19712/19812/19912 (DB
`karat_m5s12_oe`). Pemakai: S16 (Custom Field, Property Setter, Customize Form; interfaces.md bagian 10).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka: modul `karat_db::schema` (`type_map`, `column`: `ColumnSpec`/`DbColumn`, `get_definition`, `get_definition_resolved`, `DbColumn::definition`, `escape_default`, `validate_column_name` versi ASCII; `ddl::sql_ddl`; `table::{TableSpec, DbTable::new}`), signature `karat_meta::schema::updatedb` (badan sementara galat bertipe), handoff | selesai | `d864b3c` |
| Badan: `describe` (`get_table_columns_description`, `get_column_index` termasuk index gabungan, `has_index`, `get_column_type`, `get_row_size` tanpa filter skema), `DbColumn::default_changed*` dan `default_changed_for_time`, `table` (`DBTable.validate`, `build_for_alter_table`, `MariaDBTable.alter` empat ALTER, `alter_primary_key`, `run_alter` 1062/1292, `drop_columns`, `rename_column`); `karat_meta::schema::{column_spec, table_spec, updatedb, trim_table, delete_table_columns}`; baris S-META-10 (`DbTable.create` D-4) | selesai | (commit ini) |
| Uji DB `karat_meta::schema::tests` (`updatedb_kt_customize_db`: Custom Field setiap fieldtype bernilai di KT Customize, tiga ALTER masing-masing didahului Commit+Begin, Commit di akhir, panggilan kedua tanpa DDL, Int unique 1062 dengan Custom Field yatim ter-commit, Single dilewati, `Wrong doctype`; `trim_table_kolom_yatim_db`), prefix Redis dan epoch sendiri (A9), serial; alias kolom `information_schema` di `describe` (MariaDB mengembalikan nama kolom huruf besar); generator golden `oracle/scripts/gen_get_definition.py` (mode `unit` dan `ddl`) | selesai | `d678503` |
| Uji grep syarat selesai: `karat_db::schema::ddl::tests::tidak_ada_ddl_di_luar_sql_ddl` (pola `ALTER/CREATE/DROP/RENAME TABLE|INDEX|SEQUENCE|...` dan `` truncate ` `` di `crates/*/src` sebelum `#[cfg(test)]`, kecuali modul `karat_db::schema` dan `karat-difftest`) dan uji negatif pola; satu pengecualian sementara baris persis S9 (bagian Permintaan) | selesai | `19171ec` |
| schema-noop (syarat selesai) atas skema buatan Karat: `schema::tests::sisakan_skema_untuk_schema_noop` (manual, `--ignored`) menyisakan 34 kolom Custom Field `custom_s12_*` (setiap fieldtype `type_map`, termasuk Link UUID, Int length 15, Currency precision 2, Check default 1, Data unique, Select ber-index, JSON) di `tabKT Customize`, lalu `ROUNDTRIP_STAGE=S12 scripts/roundtrip.sh karat_m5s12 --copy` (14 Des 21.09-21.15 WIB, log `target/roundtrip/s12-noop/`): `schema-noop.json` = `noop_checked` 335, `ddl` 0, `errors` 0 (**lulus**); migrate di salinan juga tanpa perubahan skema (7.493 baris). Status keseluruhan skrip GAGAL hanya karena langkah 1 membandingkan dengan skema DB oracle hidup yang tidak memuat kolom uji (beda = tepat 34 kolom `custom_s12_*`, `schema-base.diff`), bukan bagian syarat ini. Sesudahnya DB pribadi dibersihkan (`updatedb_kt_customize_db`), skema `tabKT Customize`/`tabCustom Field` = pristine (md5 information_schema sama) | selesai | `8cf79ad` |
| Golden Frappe dan uji `crates/karat-db/tests/schema_db.rs`: `get_definition.v16.63.1.json` (matriks 1.480 kasus, 12 kasus Link ber-`options` termasuk `kt uuid`, 71 `DbColumn.get_definition`, 15 `escape`, 32 `default_changed`, 11 `validate_column_name`) dan `get_definition.ddl.v16.63.1.json` (create dua tabel probe; fase p1 tambah 49 field setiap fieldtype + virtual + break, p2 ubah tipe/default/unique/index/nullability/panjang + `sort_field` modified, p3 unique kolom yang hilang dari meta + index plain bernama sama + index gabungan, p4 idempoten (tetap `MODIFY` default ber-kutip dan `%`, bug upstream ditiru), e0-e7 galat 1062, 1292 "Incompatible Values", revert panjang varchar, fieldname 64, panjang 1001, `InvalidColumnName`, Int unique pada tabel berisi). Dibangkitkan di container sekali pakai dari image oracle atas DB pribadi `karat_m5s12` + Redis sementara 19812 (kedua slot OE dipegang S9/S14 selama >30 menit; dua kali `serve` menunggu, satu kode 3). Semua 9 uji lulus percobaan pertama kecuali satu (pesan `throw` tanpa Ctx dibandingkan lewat `pending_message`); uji mutasi (escape `%` tidak digandakan) membuat `ddl_fase_sama_dengan_frappe` gagal 8 beda | selesai | `0cc928b` |

| Handoff bagian Registri, Notice, Upstream map, Beda kecil, Ukuran, Permintaan 2-4 | selesai | `fabec9a` |
| Cek akhir dan pembersihan (bagian Lingkungan): uji S12 lulus, `cargo deny` ok, kegagalan workspace hanya dari berkas tahap lain; DB, user, berkas site, kunci Redis tahap dibuang | selesai | (commit ini) |

## Permintaan ke tahap lain dan ORCH

1. **S9 (atau G2)**: `crates/karat-desk/src/misc/error_log.rs:clear_error_logs` (belum ter-commit saat S12 menulis
   uji grep) menjalankan `truncate` lewat `commit_and_chain` + `flush_after_commit` + `karat_db::execute`. Ganti dengan
   `karat_db::schema::sql_ddl(ctx, "truncate `tabError Log`")` (`database/database.py:truncate` -> `sql_ddl`; M5-D10 b
   "semua DDL lewat satu `sql_ddl`"): selain satu pintu, `sql_ddl` mengirim `BEGIN` lagi sesudah DDL sehingga statement
   sesudahnya tetap transaksional seperti mysqlclient `autocommit=False` (sesudah `TRUNCATE`, koneksi sqlx tanpa
   `BEGIN` ulang berjalan autocommit). Sesudah itu hapus entri `pending` di
   `crates/karat-db/src/schema/ddl.rs:tidak_ada_ddl_di_luar_sql_ddl` (path S12; boleh lewat G2).
2. **ORCH (interfaces.md bagian 10)**: catat bahwa `get_definition(fieldtype, precision, length, options)` tidak
   meresolusi Link ke DocType UUID (`karat-db` tanpa meta, M5-D10 a); resolusi lewat `ColumnSpec::link_is_uuid` yang
   diisi `karat_meta::schema::table_spec`, dengan `get_definition_resolved` sebagai fungsi tingkat rendah. Signature
   terkunci tidak berubah; tambahan aditif di bagian 1 di atas.
3. **S13 / G2 (K-M5-27)**: begitu `karat_core::pystr::py_word_char` (tabel CPython) ada, ganti
   `crates/karat-db/src/schema/column.rs:is_word_char_ascii` dengan predikat itu (`[\W]` `re.UNICODE`) dan ubah
   `golden_validate_column_name` menjadi perbandingan persis untuk semua nama (golden sudah memuat `câmpo` dan `名前`
   yang diterima Frappe). Path S12; boleh dikerjakan G2 bila S12 sudah selesai.
4. **S3b / G2 (M5-D4)**: `crates/karat-db/tests/schema_db.rs` (uji DB ±2 detik di host bersama) dan
   `karat_meta::schema::tests` (±1 detik) ringan; tidak perlu dipindah ke tahap latar O8 kecuali proyeksi berkata lain.

## 1. Antarmuka nyata

Signature terkunci interfaces.md bagian 10 ada di kode dengan nama, urutan argumen, dan tipe kembali yang sama:
`karat_db::schema::get_definition(fieldtype, precision: Option<&str>, length: Option<i64>, options: Option<&str>) ->
Option<String>`, `karat_db::schema::DbTable`, `karat_db::schema::sql_ddl(ctx, sql) -> FrappeResult<()>`,
`karat_meta::schema::updatedb(ctx, doctype) -> FrappeResult<()>`. Catatan untuk ORCH (interfaces.md bagian 10):
`get_definition` tidak meresolusi Link ke DocType UUID karena `karat-db` tanpa meta (M5-D10 a); `options` diterima
tetapi tidak mengubah hasil. Jalur skema memakai `ColumnSpec::link_is_uuid` yang diisi `karat_meta::schema::table_spec`
(`get_definition_resolved`). Tambahan aditif yang boleh dipakai S16:

| Antarmuka | Path | Upstream |
| --- | --- | --- |
| `type_map::{TYPE_MAP, type_of, base_type, VARCHAR_LEN, MAX_COLUMN_LENGTH, OPTIONAL_COLUMNS, DEFAULT_SHORTCUTS, STANDARD_VARCHAR_COLUMNS, DEFAULT_COLUMNS, CHILD_TABLE_COLUMNS, CONFIGURABLE_DECIMAL_TYPES, DEFAULT_DECIMAL_LENGTH, DEFAULT_DECIMAL_PRECISION, MAX_DECIMAL_LENGTH, NOT_NULL_TYPES, MAX_ROW_SIZE_LIMIT, get_not_null_defaults, NotNullDefault}` | `crates/karat-db/src/schema/type_map.rs` | `mariadb/mysqlclient.py:setup_type_map`, `database/database.py:Database` 92-99, `database/schema.py` 11-14/179, `utils/defaults.py:get_not_null_defaults` |
| `ColumnSpec` (= `DbColumn`) `{fieldname, fieldtype, length, default, search_index, options, unique, precision, not_nullable, link_is_uuid}`, `column_type()`, `definition(for_modification)`, `default_changed(&CurrentColumn) -> FrappeResult<bool>`, `default_changed_for_decimal`; `get_definition_resolved(fieldtype, precision, length, link_is_uuid)`, `default_changed_for_time(cur, new)`, `escape_default(s)`, `validate_column_name(n) -> Result<&str, FrappeError>` (versi ASCII, lihat bagian "Beda kecil") | `crates/karat-db/src/schema/column.rs` | `database/schema.py:get_definition`, `DbColumn`, `validate_column_name`; `mariadb/mysqlclient.py:MariaDBDatabase.escape` |
| `sql_ddl_raw(ctx, sql) -> Result<(), DbError>` (nomor error MariaDB tetap terbaca) | `crates/karat-db/src/schema/ddl.rs` | `database/database.py:sql_ddl` |
| `describe::{CurrentColumn, IndexRow, table_columns_description, column_type, has_index, column_index, plain_index_names, row_size}` (semua atas `&mut Tx`) | `crates/karat-db/src/schema/describe.rs` | `mariadb/mysqlclient.py:get_table_columns_description`, `get_column_type`, `has_index`, `get_column_index`, `get_row_size` |
| `TableSpec {doctype, istable, track_seen, is_virtual, sort_field, autoname, fields}`, `DbTable::new(spec, is_new)`, `DbTable::{validate, alter, run_alter}`, field daftar perubahan publik (`add_column`, `change_type`, ...), `drop_columns(ctx, doctype, &[String])`, `rename_column(ctx, doctype, old, new)`, `get_table_name` | `crates/karat-db/src/schema/table.rs` | `database/schema.py:DBTable`, `mariadb/schema.py:MariaDBTable`, `database/database.py:drop_columns`, `mariadb/mysqlclient.py:rename_column`, `utils/__init__.py:get_table_name` |
| `column_spec(&MetaRow, link_is_uuid) -> ColumnSpec`, `table_spec(ctx, &DocMeta) -> Result<TableSpec, MetaError>`, `updatedb`, `trim_table(ctx, doctype, dry_run) -> FrappeResult<Vec<String>>`, `delete_table_columns(ctx, doctype)` | `crates/karat-meta/src/schema.rs` | `database/schema.py:DBTable.get_columns_from_docfields`, `mariadb/mysqlclient.py:updatedb`, `model/meta.py:trim_table` |

Pemakaian oleh S16:

- Custom Field `on_update`: `karat_meta::clear_doctype_cache(ctx, dt)` lalu `karat_meta::schema::updatedb(ctx, dt)`.
  `updatedb` meng-commit di tengah request (tulisan Custom Field sebelumnya ikut ter-commit, Custom Field yatim
  upstream tertiru) dan menjalankan antrean after-commit (`flush_after_commit`) di setiap commit.
- `rename_fieldname` (DEV-49): `validate_column_name(new)?` lalu `karat_db::schema::rename_column`.
- `trim_table`/`get_orphaned_columns`: `karat_meta::schema::trim_table(ctx, dt, dry_run)`; urutan daftar = urutan kolom
  tabel (upstream urutan `set` Python, tidak deterministik).
- `get_row_size_utilization`: `karat_db::schema::describe::row_size(&mut ctx.db, dt)` (None = `int(None)` `TypeError`
  upstream, ditangkap menjadi `0.0`), lalu `flt(size / MAX_ROW_SIZE_LIMIT * 100, 2)`.
- `validate_fieldtype_length` memakai `type_map::type_of(fieldtype)` (panjang `type_map`, bukan `length` baru).

## 2. Cara uji

```text
KARAT_DB=karat_m5s12 KARAT_SITES_DIR=var/sites-karat_m5s12 scripts/karat-env.sh
cargo test -p karat-db --lib schema                       # unit: get_definition, escape, definition, uji grep DDL
cargo test -p karat-db --test schema_db golden            # golden Frappe tanpa DB
KARAT_TEST_SITES=$PWD/var/sites-karat_m5s12 cargo test -p karat-db --test schema_db      # + fase DDL, sql_ddl
KARAT_TEST_SITES=$PWD/var/sites-karat_m5s12 cargo test -p karat-meta --lib schema        # updatedb, trim_table
```

Golden dibangkitkan ulang di OE (image oracle yang sama; prosedur handoff-s02 "Prosedur OE terbukti"):

```text
export SANDBOX_STAGE=s12 SANDBOX_DB=karat_m5s12_oe SANDBOX_HTTP_PORT=19712 SANDBOX_REDIS_PORT=19812
scripts/oracle-sandbox.sh serve
scripts/oracle-sandbox.sh exec env/bin/python -I - unit < oracle/scripts/gen_get_definition.py \
  > crates/karat-db/tests/data/get_definition.v16.63.1.json
scripts/oracle-sandbox.sh exec env/bin/python -I - ddl < oracle/scripts/gen_get_definition.py \
  > crates/karat-db/tests/data/get_definition.ddl.v16.63.1.json
scripts/oracle-sandbox.sh down
```

schema-noop (syarat selesai): skema buatan `updatedb` Karat dibiarkan di DB pribadi lalu `scripts/roundtrip.sh`
(--copy) menjalankan `MariaDBTable(dt).validate(); alter()` Frappe atas semua DocType dengan `sql_ddl` direkam:

```text
KARAT_TEST_SITES=$PWD/var/sites-karat_m5s12 cargo test -p karat-meta --lib schema::tests::sisakan -- --ignored
ROUNDTRIP_STAGE=S12 ROUNDTRIP_SITES=$PWD/var/sites-karat_m5s12 scripts/roundtrip.sh karat_m5s12 --copy
# baca target/roundtrip/<log>/schema-noop.json: noop_checked > 0, ddl [], errors []
KARAT_TEST_SITES=$PWD/var/sites-karat_m5s12 cargo test -p karat-meta --lib schema::tests::updatedb   # membersihkan
```

## 3. Skenario

Tidak ada skenario difftest baru: `updatedb`/`sql_ddl` tidak punya endpoint HTTP sendiri sampai S16 (Custom Field,
Property Setter, Customize Form; skenario `write/customize/*` milik S16, `isolation: reset`). Bukti paritas S12 =
golden Python Frappe (OE) + uji DB + schema-noop (plan bagian 3.2 S12 "Syarat selesai").

## Registri

- **S-META-10** (baris milik S12, ditambahkan langsung, commit `163ac7a`): `crates/karat-meta/src/schema.rs:updatedb`,
  `MariaDBTable.create` untuk DocType non-Single yang tabelnya belum ada dijawab D-4 sesudah `validate`, tanpa DDL dan
  tanpa commit; M6 (FR-DESK-10 `SPEC.md:358`). Komentar `STUB S-META-10` di tempat itu.
- Tidak ada baris multi-tahap yang berubah dan tidak ada DEV baru (S12 tidak punya alokasi DEV di plan bagian 6).
- `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test stub_registry` di working tree bersama (14 Des ±20.55 WIB): 11
  lulus, 2 gagal, keduanya dari perubahan tahap lain yang belum ter-commit saat itu (S-DOC-19 dihapus tanpa penanda di
  tabel ADR 0003; `STUB S-JOB-03` di `notification_log.rs` tanpa baris; `STUB S-HTTP-02` di `linked_with.rs` di luar
  kolom Lokasi). Tidak ada pelanggaran untuk S-META-10.

## Notice

Tidak ada pustaka atau data pihak ketiga baru. Golden `crates/karat-db/tests/data/get_definition*.json` adalah keluaran
Frappe (MIT, sudah di `THIRD_PARTY_NOTICES.md`) atas data uji Karat.

## Upstream map

| Upstream | Karat |
| --- | --- |
| `frappe/database/mariadb/mysqlclient.py:MariaDBDatabase.setup_type_map`, `MAX_ROW_SIZE_LIMIT`; `frappe/database/database.py:Database` (konstanta kolom); `frappe/utils/defaults.py:get_not_null_defaults` | `karat_db::schema::type_map` |
| `frappe/database/schema.py:get_definition` | `karat_db::schema::{get_definition, get_definition_resolved}` |
| `frappe/database/schema.py:DbColumn.get_definition`, `default_changed`, `default_changed_for_decimal`, `default_changed_for_time`, `validate_column_name` | `karat_db::schema::column::{ColumnSpec::definition, default_changed, default_changed_for_decimal, default_changed_for_time, validate_column_name}` |
| `frappe/database/mariadb/mysqlclient.py:MariaDBDatabase.escape` | `karat_db::schema::escape_default` |
| `frappe/database/database.py:Database.sql_ddl` (+ `commit`) | `karat_db::schema::{sql_ddl, sql_ddl_raw}` |
| `frappe/database/mariadb/mysqlclient.py:get_table_columns_description`, `get_column_type`, `has_index`, `get_column_index`, `get_row_size` | `karat_db::schema::describe::{table_columns_description, column_type, has_index, column_index, row_size}` |
| `frappe/database/schema.py:DBTable.__init__`, `get_columns_from_docfields`, `validate`, `setup_table_columns`, `DbColumn.build_for_alter_table` | `karat_db::schema::DbTable::{new, validate, build_for_alter_table}` |
| `frappe/database/mariadb/schema.py:MariaDBTable.alter`, `run_alter`, `alter_primary_key` | `karat_db::schema::DbTable::{alter, run_alter, alter_primary_key}` |
| `frappe/database/database.py:drop_columns`; `frappe/database/mariadb/mysqlclient.py:rename_column`; `frappe/utils/__init__.py:get_table_name` | `karat_db::schema::{drop_columns, rename_column, get_table_name}` |
| `frappe/database/mariadb/mysqlclient.py:updatedb`; `frappe/database/schema.py:DBTable.sync` | `karat_meta::schema::updatedb` |
| `frappe/model/meta.py:trim_table` | `karat_meta::schema::trim_table` |
| `frappe/database/mariadb/schema.py:MariaDBTable.create` | D-4 S-META-10 (`karat_meta::schema::updatedb`) |

## Beda kecil yang perlu diketahui gerbang

1. **`validate_column_name` versi ASCII** (plan bagian 3.2 S12): karakter non-ASCII selalu dianggap `\W`, jadi
   fieldname berhuruf/berdigit Unicode yang diterima Frappe (`câmpo`, `名前`) ditolak `InvalidColumnName` sebelum DDL
   (fail-closed; golden mencatat Frappe menerimanya). Pengganti: `karat_core::pystr::py_word_char` dari tabel CPython
   S13 (belum ada di HEAD saat S12 selesai; handoff S13 belum ada). Satu baris di
   `crates/karat-db/src/schema/column.rs:is_word_char_ascii`; konsolidasi dinilai G2 (K-M5-27). Uji
   `golden_validate_column_name` saat itu harus diubah menjadi perbandingan persis untuk semua nama.
2. **Urutan klausa `MODIFY` dan `DROP INDEX`**: upstream menyusunnya dari `set` objek Python (urutan per proses
   berbeda); Karat memakai urutan kolom meta lalu kolom DB. Skema akhir sama (uji fase membandingkan klausa sebagai
   himpunan dan skema persis). `trim_table` mengembalikan kolom dalam urutan tabel (upstream urutan `set`).
3. **`SHOW INDEX ... WHERE` berinterpolasi** upstream diganti `information_schema.STATISTICS` dengan parameter binding
   (FR-DB-4); baris dan urutan sama (golden index gabungan, bentrok nama index plain, dan drop unique lulus).
4. **`sql_ddl`** mengirim `BEGIN` lagi sesudah DDL (tidak dihitung query, tidak direkam `TxEvent`) supaya statement
   sesudah DDL tetap transaksional seperti mysqlclient `autocommit=False`. Karat tidak punya antrean `before_commit`
   dan konsep transaksi baca-saja `in_read_only_transaction` (commit menjadi rollback); S16 `get_orphaned_columns`
   (`frappe.db.begin(read_only=True)` + `trim_table(dry_run=True)`) tidak menjalankan DDL, jadi tidak terdampak.
5. **`updatedb` mengumumkan perubahan skema** sesudah commit akhir (epoch `Meta` naik dan pesan bus
   `<db>|karat:invalidate`), selain membuang `table_columns::tab<dt>` L1 sebelum `alter` seperti upstream: L1 skema
   Karat tanpa TTL, jadi proses lain tidak boleh menahan daftar kolom lama. Hanya berarti dimuat ulang.
6. **`default_changed_for_time`**: format `strptime` hanya dengan digit ASCII (regex `\d` Python juga menerima digit
   Unicode; tidak dipakai default Time nyata).
7. **Bug upstream ditiru** (golden p4): default Data yang memuat `'` atau `%` membuat setiap `updatedb` berikutnya
   menjalankan `MODIFY` lagi (`default_changed` membandingkan `'10%%'`/`'it''s'` dari `information_schema` dengan nilai
   meta). schema-noop atas DocType nyata tidak terdampak selama default tidak memuat karakter itu.
8. `run_alter` mencetak "Failed to alter schema using query" ke stdout upstream; Karat `tracing::warn!`.

## Ukuran dibanding plan bagian 8

Produksi ±1.670 baris (`karat-db/src/schema` 1.454 tanpa modul uji, tambahan `karat-meta/src/schema.rs` ±214) dalam
rentang plan 1.400-1.900. Uji ±1.280 baris (modul uji 707 + `tests/schema_db.rs` 576) sedikit di atas 900-1.200, plus
generator 505 baris dan golden 16.096 baris JSON.

## Lingkungan

- DB pribadi `karat_m5s12` + `var/sites-karat_m5s12` dari snapshot v5 (`scripts/karat-env.sh`, 14 Des ±20.45 WIB).
  Tidak ada proses `karat serve` yang dinyalakan (port 19312 tidak dipakai): semua bukti lewat uji crate.
- **OE tidak didapat**: `scripts/oracle-sandbox.sh serve` (SANDBOX_STAGE s12, 19712/19812/19912) dua kali menunggu
  slot `oe`; kedua slot dipegang `OE-s09` dan `OE-s14` sejak 20.47/20.54 WIB. Percobaan pertama 20.55-21.10 WIB berakhir
  kode 3 ("slot OE tidak didapat dalam 900 detik"); percobaan kedua dihentikan S12 sendiri (21.13) sesudah jalur
  container sekali pakai berhasil. Tidak ada container OE, DB `karat_m5s12_oe`, atau `target/oe/s12` yang dibuat. ORCH:
  slot OE di gelombang 2 terisi lama oleh dua tahap; tahap lain yang butuh OE akan menunggu.
- **Golden lewat container sekali pakai** (bagian 2): `karat-m5-s12-gen-<pid>` (image `karat-oracle:v16.63.1`, `--rm`,
  `--network host`, Python `-I -` membaca skrip dari stdin) dan `karat-m5-s12-gen-<pid>-redis` (`redis:7.2 --rm`,
  127.0.0.1:19812, `timeout 900`, dimatikan `redis-cli shutdown nosave` di trap); tiga run (unit, ddl gagal
  `FakeMeta.get`, ddl stdout tercampur, ddl lulus), tidak ada container tersisa. Direktori sites sementara di
  `target/s12-gen.*` (dihapus trap). DB yang ditulis hanya `karat_m5s12` (tabel probe dibuat lalu di-DROP).
- **roundtrip**: `ROUNDTRIP_STAGE=S12 scripts/roundtrip.sh karat_m5s12 --copy` (21.09-21.15 WIB): container
  `karat-rt-S12-<pid>-redis`/`-migrate` (`--rm`), salinan `karat_m5s12_rt952713` di-DROP skrip; log
  `target/roundtrip/s12-noop/` (di /home) disimpan sebagai bukti.
- Redis Karat: hanya prefix `karat_m5s12|` dan prefix uji terisolasi `karat_m5s12_ts12<hash>|` (hanya pub/sub, tanpa
  kunci); 0 kunci `karat_m5s12*` sesudah uji.
- Memori: `res-lock.sh mem` 20.5x WIB MemAvailable 4.465 MiB, swap-in 0 halaman/detik; 21.2x WIB 5.436 MiB, 7,5
  halaman/detik. Disk root 8,7-9,8 GB bebas selama tahap.
- `make check` di working tree bersama gagal di `cargo fmt --check` karena berkas tahap lain (S9/S14/S15, ter-commit
  maupun belum: `karat-desk/src/{bulk.rs,form/linked_with.rs,misc/user_permission.rs,search/queries.rs,timeline/*,
  user_admin/permission_manager.rs}`, `karat-doc/src/{collab/follow.rs,comment.rs,delete.rs,docshare.rs,error_log.rs,
  global_search.rs,notification_log.rs,perm_admin.rs,share.rs}`, `karat-http/src/pipeline.rs`,
  `karat-perm/src/hooks/collab.rs`); berkas S12 rapi (`rustfmt --check`). `cargo clippy --workspace --all-targets
  -D warnings` gagal di `crates/karat-doc/src/perm_admin.rs:452` (`manual_contains`, S15 `3d84124`); `cargo clippy -p
  karat-db -p karat-meta --all-targets -D warnings` bersih. `cargo test --workspace --no-fail-fast` (±21.40 WIB): 1.649
  lulus, 1 gagal, 3 diabaikan; yang gagal `stub_registry::registri_dan_kode_sinkron_dua_arah` (`STUB S-DOC-12` di
  `karat-doc/src/custom_docperm.rs` S15 dan `STUB S-HTTP-02` di `karat-desk/src/form/linked_with.rs`, baris
  multi-tahap yang diterapkan agen gerbang, M5-D22 a). Run pertama tanpa `--no-fail-fast` berhenti di
  `deps_registry` (`redis`, `axum` dipakai `karat-jobs` tanpa entri `docs/deps.md`, S10 belum ter-commit saat itu; run
  kedua lulus). `cargo deny check` ok. Semua uji S12 lulus di kedua run (15 uji `schema`).
- **Pembersihan akhir** (±21.50 WIB): tidak ada proses `karat`/`karat-difftest` milik S12; `DROP DATABASE karat_m5s12`,
  `DROP USER 'karat_m5s12'@'%'` (`@'10.0.2.1'` tidak ada); `var/sites-karat_m5s12` dihapus; `flush_karat_redis
  karat_m5s12` (0 kunci); tidak ada container `karat-m5-s12-*`/`karat-rt-S12-*`, slot `res-lock` S12, atau
  `target/oe/s12`. Scratch `m5-s12/` hanya log, pesan commit, patch kecil, dan skrip pembungkus generator (tanpa
  biner, tanpa rahasia). Dokumen oracle hidup tidak ditulis dan tidak ada sesi login oracle.
