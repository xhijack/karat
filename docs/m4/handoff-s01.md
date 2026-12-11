# Serah terima M4 tahap S1 (gelombang 1)

S1 mengerjakan kontrak M4, alat dan dependency, pemecahan modul hook, titik after-commit, dan perbaikan `__json__` (K32
L1a-3). Acuan: [plan.md](plan.md) bagian 3.2 S1. Keputusan disalin di [decisions.md](decisions.md), signature di
[interfaces.md](interfaces.md). Sejak S1 selesai, `interfaces.md` milik ORCH (M4-D1, M4-D22 d).

## Commit

| Commit | Isi |
| --- | --- |
| `0731ef1` | Dependency langsung `sha1` dan `md-5` 0.11 (sudah ada di lock sebagai transitif sqlx), `docs/deps.md` |
| `e796b3b` | Aturan 5 `stub_registry`: `Permanen (SPEC.md:73\|74\|460)` (M4-D13 b, E-21), registri palsu lulus/gagal, uji jangkar SPEC |
| `7627a50` | `karat-perm/src/hooks.rs` dipecah menjadi `hooks/{mod.rs,core.rs}` tanpa perubahan perilaku, registri `SUBMODULES`, sel Lokasi S-PERM-01/S-PERM-02 |
| `7176699` (ORCH) | Izin path `crates/karat-perm/src/sql.rs` (uji `tanpa_sql_dirangkai` menelusuri `src/hooks/`) |
| `9ae530f` (ORCH) | Izin path `crates/karat-http/src/registry.rs` (slot `Registry::realtime_sink`) |
| `f0f7f72` | `RealtimeMsg`/`PublishMode`, `RealtimeSink` + `DiscardSink`, `FsUndo` (`AfterRollback::Fs`, `AfterCommit::Fs`, `apply_fs`), `AfterCommitFlush` + `Ctx::flush_after_commit` (no-op) |
| `8f51f81` | Dependency `image` 0.25 (jpeg, png, gif, webp) dan `zip` 9.9 (`deflate-flate2-zlib-rs`), U5 a/c |
| `f056a19` (ORCH) | Izin path `crates/karat-desk/src/client_write.rs` (titik panggil `shadow::json_handler`) |
| `280447f` | K32 L1a-3: `karat_doc::shadow::json_handler`, skenario `write/api/review_shadow_json_key`, uji DB |
| `24721d2` | `docs/m4/decisions.md` dan `docs/m4/interfaces.md` |

## Antarmuka nyata

Signature lengkap ada di [interfaces.md](interfaces.md), bagian 1–3 dan 8–10. Ringkasan per path:

- Realtime:
  - `crates/karat-core/src/realtime.rs`: `RealtimeMsg` (builder `new`, `room`, `user`, `doc`, `doctype`, `task_id`)
    dan `PublishMode::{Now, AfterCommit}`.
  - `crates/karat-http/src/bridge.rs`: trait `RealtimeSink::{publish, emit}`, `realtime_sink(ctx)`,
    `publish_realtime(ctx, msg, mode)`, dan `install`, yang kini juga memasang `Arc<dyn AfterCommitFlush>`.
  - `crates/karat-http/src/registry.rs`: `Registry::realtime_sink`, `get_realtime_sink`, dan
    `RegistryError::DuplicateRealtimeSink`.
  - `crates/karat-http/src/after_commit.rs`: `DiscardSink` dan `discard_sink()`.
- After-commit:
  - `crates/karat-core/src/after_commit.rs`: `FsUndo::{Remove, Restore{path, bytes}, Move{from, to}}`,
    `AfterCommit::Fs`, `AfterRollback::Fs`, `From<AfterRollback> for AfterCommit`, dan trait `AfterCommitFlush`.
  - `crates/karat-core/src/ctx.rs`: `Ctx::flush_after_commit()`.
  - `crates/karat-http/src/after_commit.rs`: `apply_fs(&FsUndo)`, `CommitFlush` dan `commit_flush()`, serta lengan
    `Fs` di `run_ready`.
- Hook izin (`crates/karat-perm/src/hooks/mod.rs`): `Submodule`, `SUBMODULES`, `hook_paths`, `call_has_permission`,
  `call_query_conditions`, dan `permission_query_conditions`. Port M2/M3 dipindah ke `hooks/core.rs`. Submodul baru
  mengikuti kontrak ekspor di interfaces.md bagian 3. Pemiliknya: `desk` S5a (sudah masuk), `contact` S9, `file` S11,
  `comment` S13, `misc` S14.
- Shadow (`crates/karat-doc/src/shadow.rs`): `json_handler(ctx, st)`. Satu-satunya pemanggil adalah
  `crates/karat-desk/src/client_write.rs:copy_read_dict` untuk respons v1.
- Registri stub (`crates/karat-cli/tests/stub_registry.rs`): `check_dihapus` dengan `permanen_anchors` dan
  `PERMANEN_SAH = {73, 74, 460}`.

## Cara uji

```sh
export PATH=$HOME/.cargo/bin:$PATH
make check                                   # fmt, clippy -D warnings, test (rc=0 pada 11 Des 2026 ±19.10 WIB)
cargo deny check                             # advisories, bans, licenses, sources ok
KARAT_STUB_GATE=M3 cargo test -p karat-cli --test stub_registry   # 9/9 lulus (M4: gagal sesuai acceptance 5.4)
cargo test -p karat-core --lib -- after_commit realtime   # FsUndo saat rollback/commit, builder RealtimeMsg
cargo test -p karat-http --lib -- after_commit bridge     # apply_fs, run_ready Fs/Realtime, sink, CommitFlush
cargo test -p karat-perm --lib hooks        # registri SUBMODULES, path unik dan ada di manifest (11 uji)
# Uji DB json_handler (DB pribadi dari snapshot, tanpa tulis):
KARAT_DB=karat_m4s01 KARAT_SITES_DIR=var/sites-karat_m4s01 scripts/karat-env.sh
KARAT_TEST_SITES=$PWD/var/sites-karat_m4s01 cargo test -p karat-doc --lib json_handler
# Skenario (oracle hidup di bawah kunci bersama, Karat pribadi di 18301):
bash -c 'source scripts/harness.sh; oracle_lock_shared &&
  DIFFTEST_ORACLE_DB=mysql://root:karat-oracle@127.0.0.1:3320/_3e181f3821d6dfc2 \
  target/debug/karat-difftest --only write/api/review_shadow_json_key \
    --karat-url http://127.0.0.1:18301 --karat-sites var/sites-karat_m4s01'
```

## Skenario

`scenarios/write/api/review_shadow_json_key.yaml` (`milestone: M4`, `isolation: shared`):

- Langkah 500 `[status, raw]` dengan `db_check` kosong:
  - create Administrator KT Simple dengan `__json__` teks;
  - create Administrator KT Validate dengan `__json__` dict (Administrator selalu menerima dokumen itu sendiri);
  - create `user_limited` KT Simple dengan `__json__` null (tanpa batasan baca field-level).
- Create `user_limited` KT Validate dengan `__json__`: 200 `[status, body]`, karena salinannya tidak membawa key itu.
  Dokumen itu lalu dihapus.

Hasil 11 Des 2026:

| Run | Hasil |
| --- | --- |
| `--self-check` (oracle vs oracle) | 5/5 lulus |
| Oracle vs Karat biner tanpa perbaikan (titik panggil dimatikan sementara, tidak di-commit) | Semua langkah gagal: Karat 200 dan baris tersisip |
| Oracle vs Karat pribadi dengan perbaikan | 5/5 langkah lulus |

Pada run terakhir, dbdiff skenario hanya berbeda di `tabUser` `user_limited` (`last_login`, `last_ip`,
`last_known_versions`). Penyebabnya oracle hidup sudah bergeser dari snapshot karena login agen lain, sedangkan DB
Karat baru dipulihkan. Kolom yang ditulis skenario (`last_active`) sama. `docs/difftest.md`: dbdiff terhadap oracle
hidup tidak bermakna; gerbangnya run berpemulihan.

Regresi oracle vs Karat pribadi (`--db-diff off`) lulus 6/6 skenario, 75 langkah: `write/api/rest_v1_update`,
`write/api/review_orjson_fallback`, `write/client/review_shadow_{insert_order,paths,shapes}`, dan skenario baru.

Regresi `read/perm/` sesudah pemecahan hooks (`--db-diff off --milestone M3`, oracle hidup vs Karat pribadi): 36
skenario, 33 lulus, 251 langkah PASS.

- 1 gagal bergerbang, `read/perm/limited_select_only` langkah 4 (`order_by: last_login desc`). Urutan
  `user_website` dan `user_perm` tertukar. Sebabnya data: `last_login` di oracle hidup terus digeser login agen lain,
  sedangkan di DB pribadi digeser login run ini sendiri. Urutan `last_login` menurun saat diperiksa:
  - oracle: `user_website`, `user_limited`, `user_perm`, `Administrator`;
  - `karat_m4s01`: `user_website`, `user_limited`, `Administrator`, `user_perm`.

  Ini derau data hidup (`docs/difftest.md` bagian "Oracle hidup bersama (M4)"), bukan regresi S1. Jalur `reportview`
  order_by tidak disentuh S1.
- 2 gagal di luar gerbang: `read/perm/if_owner_shared` dan `read/perm/website_shared` (berlabel M5; Karat 501).

## Dependency dan disk (M4-D24)

| Crate | Versi | Fitur | Pemakai | Commit |
| --- | --- | --- | --- | --- |
| `sha1` | 0.11 | bawaan | `karat-desk` (S6a `nav/keys.rs`) | `0731ef1` |
| `md-5` | 0.11 | bawaan | `karat-doc` (S10 `content_hash`) | `0731ef1` |
| `image` | 0.25 | jpeg, png, gif, webp, tanpa rayon | `karat-doc` (S10) | `8f51f81` |
| `zip` | 9.9 | `deflate-flate2-zlib-rs` saja | `karat-doc` (S10) | `8f51f81` |

- `image` dan `zip` membawa 28 crate transitif baru. Daftarnya di `docs/deps.md`.
- `deny.toml` tidak berubah, karena semua lisensi sudah di allowlist. `serde_json/unbounded_depth` tidak ditambahkan
  (sudah aktif lewat `karat-core`).
- Build workspace `--all-targets` sesudah semua commit dependency (11 Des 2026 19.02 WIB):

  | Ukuran | Nilai |
  | --- | --- |
  | `du -sh target` | 22G (`target/debug` 22G) |
  | `df -h /` | 103G total, 87G terpakai, sisa 11G (90%) |

- Sampai S10 memakainya, cargo 1.100 mencetak peringatan manifest `unused_dependencies` untuk `image`, `zip`, dan
  `md-5` di `karat-doc`. `clippy -D warnings` tetap rc=0.

## Registri

Perubahan baris di luar wewenang S1. Diterapkan agen gerbang (M4-D22 a):

- **S-PERM-01**: sel Lokasi sudah diperbarui S1 di `7627a50` (pengecualian M4-D22 a). Usulan teks Perilaku: ganti
  "Di-port: User, Notification Log, Kanban Board, ToDo, Note (`karat_perm::hooks`)" menjadi
  "... (`karat_perm::hooks::core`; submodul per tahap M4: `desk` S5a, `contact` S9, `file` S11, `comment` S13,
  `misc` S14)". Gabungkan dengan perubahan S-PERM-01 dari handoff S5a.
- **S-DOC-09** (pemilik penghapusan: S12, gelombang 2):
  - Lokasi `crates/karat-http/src/after_commit.rs:run_ready` menjadi
    `crates/karat-http/src/after_commit.rs:DiscardSink`.
    Komentar `// STUB S-DOC-09` pindah ke `DiscardSink::publish`/`emit` di `f0f7f72`, karena item `Realtime` kini
    diserahkan `run_ready` ke `RealtimeSink::emit`.
  - Perilaku "dibuang runner after-commit (M3-D4)" menjadi "dibuang `RealtimeSink` bawaan `DiscardSink` (M4-D1),
    baik dari runner after-commit maupun `publish_realtime` langsung".
- Tidak ada baris stub yang ditambah atau dihapus S1.

## Upstream map

Baris untuk `docs/upstream-map.md`, digabung gerbang:

- Baris "Siklus request, commit dan rollback", tambahan M4 S1:
  - `database/database.py::Database.commit` (1224-1243: `after_commit` dijalankan di setiap commit) ->
    `karat_core::after_commit::AfterCommitFlush`, `Ctx::flush_after_commit`, `karat_http::after_commit::CommitFlush`
    (no-op sampai S12);
  - `core/doctype/file/file.py::File.on_rollback` (328-360) -> `FsUndo`, `AfterRollback::Fs`;
  - `core/doctype/file/utils.py::delete_file` dan `shutil.move` -> `karat_http::after_commit::apply_fs`.
- Baris "Realtime", tambahan M4 S1: `realtime/__init__.py::publish_realtime` (argumen 30-90) ->
  `karat_core::realtime::{RealtimeMsg, PublishMode}`; `emit_via_redis` (106-122) -> kontrak
  `karat_http::bridge::RealtimeSink` (implementasi S12, bawaan `DiscardSink`).
- Baris "REST API tulis", tambahan M4 S1 (K32 L1a-3): `utils/response.py::json_handler` (`hasattr(obj, "__json__")`)
  dan `model/document.py::Document.__json__` (2338) / `copy_with_fieldlevel_read_permissions` (1238-1246) ->
  `karat_doc::shadow::json_handler`, dipanggil `karat_desk::client_write::copy_read_dict` untuk respons v1.
- Baris "Permission", tambahan M4 S1: pemanggil hook `permissions.py::has_controller_permissions` dan
  `database/query.py::Engine.get_permission_query_conditions` -> `karat_perm::hooks::{call_has_permission,
  call_query_conditions}` dengan registri `SUBMODULES`; port hook frappe M2/M3 di `karat_perm::hooks::core`.

## Temuan dan permintaan

1. **Oracle membiarkan transaksi terbuka bila exception lolos ke gunicorn.** Diamati 11 Des 2026 dengan
   `information_schema.innodb_trx`.
   - Mekanisme: `app.py:application` gagal di `handle_exception` (serialisasi ulang), sehingga
     `after_response_wrapper`/`frappe.destroy` tidak berjalan. Koneksi MariaDB worker tetap memegang transaksi
     sampai objek koneksinya dikumpulkan GC Python. Teramati 3–25 detik dengan lalu lintas agen lain, dan 16 ping
     berurutan tidak melepasnya.
   - Jejak: transaksi create `__json__` = `trx_rows_modified` 1, satu tabel. Transaksi update juga memegang kunci
     `get_doc(for_update=True)`, sehingga DELETE berikutnya atas baris yang sama acak 500 `QueryTimeoutError` di oracle.
     Karena itu jalur PUT tidak diskenariokan; jalur itu diuji DB.
   - Karat me-rollback segera (`pipeline.rs`, cabang `uncaught`).
   - **Untuk ORCH**: ini kandidat deviasi (perilaku tidak deterministik di oracle; meniru kebocoran koneksi tidak
     berguna, pola DEV-6). Plan bagian 6 tidak punya nomornya, jadi S1 tidak menulis baris di `docs/deviations.md`.
     Mohon nomor DEV, atau putusan bahwa ini bukan deviasi.
   - **Untuk S2/G1 (`scripts/harness.sh:restore_oracle`, `crates/karat-difftest/src/dbdiff.rs` reset sisi oracle)**:
     transaksi bocor seperti ini menahan MDL tabel. `DROP DATABASE` di `restore_oracle` bisa menunggu sampai
     `lock_wait_timeout` (86400 detik di MariaDB oracle). `DELETE FROM` reset `isolation: reset` bisa menunggu 50
     detik (`innodb_lock_wait_timeout`) bila baris bocor ada di tabel yang direset.
     - Usulan: sebelum DROP/DELETE, `KILL` koneksi site oracle yang `Sleep` dengan transaksi terbuka (join
       `information_schema.processlist` dan `innodb_trx`, filter `db = <db site oracle>`).
     - Skenario `write/api/review_shadow_json_key` (3 langkah) adalah skenario pertama di suite yang memicunya. Langkah
       500 HTML M3 yang ada (`review_text_packet`, `list_dict`) memutus koneksi (2006), jadi tidak bocor.
2. **Cookie jar harness dan langkah token.** Langkah ber-`Authorization: token` dengan `Cookie: ""` menimpa sesi
   skenario Administrator: langkah Administrator berikutnya berjalan sebagai Guest (403 "User Guest does not have
   doctype access"). Konvensi yang ada (`write/errors/link_client`) adalah menaruh langkah token di akhir, dan
   skenario S1 mengikutinya. Catatan untuk S3: pertimbangkan agar respons langkah ber-`Cookie: ""` tidak memperbarui
   jar.
3. **Pemilik submodul hook.** Pesan commit `7627a50` menyebut "S9 misc, S10 file/comment/contact". Yang benar menurut
   plan 3.2 adalah `contact` S9, `file` S11, `comment` S13, dan `misc` S14. interfaces.md sudah memakai pembagian yang
   benar.
4. **KT Validate** punya default dinamis waktu (`start_time` = Now). Skenario yang membandingkan body atau `db_check`
   harus mengirim `posting_date`, `posting_dt`, dan `start_time` eksplisit.

## Pembersihan

- Proses `karat serve` 18301 dimatikan. Tidak ada proses 18401.
- `DROP DATABASE karat_m4s01` (tanpa `_pristine`), `DROP USER karat_m4s01`, `rm -rf var/sites-karat_m4s01`, dan
  `flush_karat_redis karat_m4s01`.
- Dokumen oracle buatan S1 dihapus (KT Simple `gjng02p0t7` `research-m4-s1-upd`, KT Validate `gjprpidiq2`
  `research-m4-s1-lim` dari percobaan sebelumnya, serta sisa self-check `e2e-…-rsj-*`). Probe `research-m4-s1-leak*`
  tidak pernah ter-commit. Counter `tabSeries` dan DNR tidak berubah.
- Berkas sementara di scratch `m4-s01` (biner salinan, cookie jar, log) dihapus.
