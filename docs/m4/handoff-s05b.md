# Serah terima S5b: Boot I-b (widget K-a, skenario v4, spec workspace)

Tahap S5b gelombang 2 rencana M4 ([plan.md](plan.md) bagian 3.2, [handoff-wave1.md](handoff-wave1.md) bagian 10).
FR-DESK-2, FR-DESK-6; keputusan M4-D6 (K-a), M4-D18 (promosi registri), M4-D22 (Registri), perluasan DEV-29.
Port 18305, DB `karat_m4s05` (dibersihkan di akhir tahap, bersama DB pristine pribadi `karat_m4s05_pristine`).

## 1. Progres

| Butir | Status | Commit |
| --- | --- | --- |
| N8: skenario `desk/desktop_page_fixture_v4` (48 langkah, baca saja) | selesai; langkah token dipindah ke akhir dengan `Cookie: ""` | `3c61081`, `8030627` |
| N7: Number Card `get_result`/`get_percentage_difference`, Dashboard Chart `get` (tiruan `cache_source`, job `update_last_synced_on`), `create_dashboard_settings` nyata, promosi registri (M4-D18) | selesai | `b4881f8` |
| N7: `_()` label chart dan galat "Invalid Filter Value" | selesai | `79cc142`, `7abaab3` |
| Aturan dbdiff `tabDashboard Chart` `last_synced_on`; kepemilikan hunk `scenarios/write/dbdiff.yaml` | selesai | `fcdc87f` (ORCH), `36b1387` |
| Skenario tulis `write/desk/{dashboard_settings_create,workspace_widgets_admin,workspace_system_limited}` (`isolation: reset`) dan perluasan DEV-29 | selesai di Karat vs Karat; self-check oracle menunggu jendela G2 | `36b1387` |
| Uji unit dan DB widget | selesai (13 uji `nav::widgets`) | `96e0994`, `79cc142` |
| N8: `e2e/tests/desk-workspace.spec.ts` (@M4) | selesai; lulus terhadap oracle (`scripts/e2e-oracle-local.sh`, counter tetap) dan Karat pribadi; sesi ditutup di `afterEach` | `41f53ef`, `71ab68d` |
| Korpus v4 `crates/karat-desk/tests/data/desktop_page*` | tidak berubah: G1 sudah merekam ulang terhadap v4. `scripts/record-nav-corpus.sh` tidak diubah | — |
| Bagian widget S-DOC-12 | lewat bagian "Registri" di bawah (M4-D22) | — |

## 2. Antarmuka nyata

### `karat_desk::nav::widgets` (`crates/karat-desk/src/nav/widgets.rs`)

- `pub fn register(reg: &mut Registry)` (dipanggil `nav/mod.rs:register`) mendaftarkan empat method whitelisted.
  Semua parameter `ParamType::Any`, kecuali `user` yang `Str` wajib. Validasi tipe
  (`typing_validations.py:transform_parameter_types`, pydantic) dijalankan per parameter, urut sesuai signature:
  - `frappe.desk.doctype.number_card.number_card.get_result(doc, filters, to_date)`
  - `frappe.desk.doctype.number_card.number_card.get_percentage_difference(doc, filters, result)`
  - `frappe.desk.doctype.dashboard_chart.dashboard_chart.get(chart_name, chart, no_cache, filters, from_date, to_date,
    timespan, time_interval, heatmap_year, refresh)`
  - `frappe.desk.doctype.dashboard_settings.dashboard_settings.create_dashboard_settings(user)`
- `cache_source` (`chart_get`):
  - Membaca kunci `chart-data:<nama>` di cache site. Upstream v16.63.1 tidak pernah menulis kunci ini, jadi hasilnya
    selalu dihitung ulang.
  - `refresh` dibaca dengan `cint`.
  - Bila `!ctx.flags.read_only` (sama dengan upstream `if not frappe.flags.read_only`), `enqueue_last_synced`
    mendaftarkan `AfterCommit::Job` `frappe.utils.dashboard.update_last_synced_on`:
    - `synced_on` = `defaults::now_str` saat enqueue;
    - dedup per `job_id` `chart-last-synced:<site>:<chart>` dalam satu request (`ctx.ext` `EnqueuedJobs`);
    - `ctx.flags.commit = true`, supaya GET/QUERY tidak membuang job.
- `TypeError "'NoneType' object is not iterable"` dari `generate_and_cache_results`:
  - Sumber dokumen: `ValidationError` "Please check the filter values set for Dashboard Chart: <link>" dengan title
    "Invalid Filter Value" (`invalid_filter_value`, `karat_core::urls::get_link_to_form`).
  - Sumber argumen `chart`: `AttributeError` `'<tipe>' object has no attribute 'doctype'`.
- Label: `_()` lewat `crate::search::translate::Translator::load`, yang dijawab D-4 untuk bahasa selain `en`
  (registri S-DESK-07). Fungsi bantu `tr_value` meniru `translate.py:_`: kunci `strip()`, nilai bukan teks
  dikonversi `str()`, dan nilai asli dikembalikan bila tidak ada terjemahan.
- Tanggal (`getdate`/`get_datetime`, `add_to_date`, `dates_from_timegrain`, `day_first_label_date`):
  - Teks non-ISO memakai `karat_doc::validate::get_datetime` (D-4 S-DOC-15).
  - Tahun dua digit di label Daily/Weekly memakai `dateutil` `convertyear` dengan tahun berjalan UTC.

### `karat_doc::desk_widgets` (`crates/karat-doc/src/desk_widgets.rs`)

- `pub const DOCTYPES: [&str; 3]` berisi Dashboard Chart, Dashboard Settings, dan Number Card. Dipakai uji registri
  `controller.rs` (`status_bawaan_sama_dengan_m2` mengecualikan ketiganya).
- `pub fn register(reg: &mut ControllerRegistry)`, dipanggil `ControllerRegistry::builtin` setelah `doc_events`:
  - Number Card dan Dashboard Chart: `Internal(Load)`.
  - Dashboard Settings: `Internal(InternalInsert)`.
- `pub async fn create_dashboard_settings(ctx, user: &str) -> FrappeResult<Option<Json>>`:
  - `frappe.db.exists` (kolasi MariaDB; `dt == dn` dianggap Single yang ada) lalu `insert(ignore_permissions)`.
  - Sesudah itu `db.commit` di tengah handler, termasuk item after-commit yang siap.
  - Hasil `as_dict(no_nulls)`, atau `None` (`{}`) bila dokumen sudah ada.
  - Tanpa cek izin atas `user`, seperti upstream: user mana pun bisa membuat settings untuk user lain.
- `pub async fn update_last_synced_on(ctx, chart_name, synced_on) -> FrappeResult<()>`: memanggil
  `dbutil::set_value(update_modified=False)` dan menelan `QueryDeadlockError`.

## 3. Cara uji

```bash
export PATH=$HOME/.cargo/bin:$PATH
cargo test -p karat-desk --lib nav::widgets                     # unit (tanpa DB: uji DB dilewati)
KARAT_TEST_SITES=$PWD/var/sites-<db> cargo test -p karat-desk --lib nav::widgets   # + kartu_dan_chart_dari_db,
                                                                # chart_memakai_izin_user (13 uji)
KARAT_TEST_SITES=$PWD/var/sites-<db> cargo test -p karat-desk --test nav_db
cargo test -p karat-doc --lib && cargo test -p karat-doc --test core_controllers
```

Bandingkan oracle hidup dengan Karat pribadi (baca saja, tanpa pemulihan). Jalankan dengan kunci bersama
`oracle_lock_shared` dan penjaga `karat-difftest counters`:

```bash
karat-difftest --db-diff off --only desk/desktop_page_fixture_v4 --only desk/desktop_page_admin \
  --only desk/desktop_page_limited --only read/perm/desk_doctypes_doc \
  --karat-url http://127.0.0.1:183NN --karat-host karat.localhost --karat-sites var/sites-<db>
```

Skenario `isolation: reset` tanpa oracle (Karat vs Karat, [difftest.md](../difftest.md) "Tanpa oracle"):

- Buat DB pristine pribadi `<db>_pristine` dari `fixtures/snapshot.sql.gz` di MariaDB 3320.
- Jalankan:

  ```bash
  DIFFTEST_RESET=karat DIFFTEST_RESTORE=karat DIFFTEST_PRISTINE_DB=<db>_pristine \
  DIFFTEST_ADMIN_DB=mysql://root:karat-oracle@127.0.0.1:3320/<db>_pristine \
  karat-difftest --self-check --self-check-target karat --karat-url http://127.0.0.1:183NN \
    --karat-host karat.localhost --karat-sites var/sites-<db> \
    --only write/desk/dashboard_settings_create --only write/desk/workspace_widgets_admin \
    --only write/desk/workspace_system_limited
  ```

- **Penting**: reset dijalankan sebelum skenario, bukan sesudahnya. Setelah run ini, `tabDashboard Chart`
  (`last_synced_on`) dan `tabDashboard Settings` di DB pribadi sudah berubah. Pulihkan keduanya dari pristine
  (`DELETE` + `INSERT … SELECT`) dan jalankan `flush_karat_redis <db>` sebelum skenario baca. Kalau tidak,
  `read/perm/desk_doctypes_doc` dan `desk/desktop_page_fixture_v4` langkah 6 (`getdoc` Dashboard Chart) gagal di
  `last_synced_on`.

Playwright terhadap oracle dan Karat:

```bash
scripts/e2e-oracle-local.sh --project=desk tests/desk-workspace.spec.ts      # kunci oracle + penjaga counter
(cd e2e && TARGET=karat KARAT_URL=http://karat.localhost:183NN npx playwright test --project=desk tests/desk-workspace.spec.ts)
```

## 4. Skenario

| Skenario | Langkah | Hasil |
| --- | --- | --- |
| `desk/desktop_page_fixture_v4` (M4, Administrator, baca) | 48 | Self-check oracle 48/48; oracle vs Karat 48/48; counter oracle tetap |
| `write/desk/dashboard_settings_create` (`isolation: reset`) | 13 + dbdiff | Karat vs Karat lulus, dbdiff kosong |
| `write/desk/workspace_widgets_admin` (`isolation: reset`) | 20 + dbdiff | Karat vs Karat lulus `--repeat 3` |
| `write/desk/workspace_system_limited` (`isolation: reset`, `user_limited`) | 10 + dbdiff | Karat vs Karat lulus `--repeat 3` |
| Regresi: `desk/desktop_page_{admin,errors,limited,perm}`, `desk/getpage_workspace_routes`, `desk/workspace_navigation`, `read/perm/desk_doctypes_{list,count,doc,admin}` | — | lulus terhadap oracle (DBDIFF off) |

Isi skenario:

- `desk/desktop_page_fixture_v4`:
  - `get_desktop_page` untuk empat workspace v4;
  - `getdoc` Number Card dan Dashboard Chart;
  - `get_result` dalam berbagai bentuk argumen. Termasuk 500 tiruan untuk `filters` dict dengan `to_date`, teks JSON
    `result`/`doc`, dan tanpa `filters`;
  - `get_percentage_difference`;
  - izin `user_limited` dan `user_perm` lewat token di akhir skenario.

  Skenario ini tidak memanggil `dashboard_chart.get` dan `create_dashboard_settings`.
- `write/desk/dashboard_settings_create`:
  - create Administrator, ulang, `administrator` (kolasi), `Dashboard Settings` (Single), dan `user: 5` (417);
  - PQC `get_list`;
  - create untuk user lain (`user_perm2`), termasuk oleh `user_limited` lewat token;
  - `db_check` Dashboard Settings dan Version (insert tanpa Version).
- `write/desk/workspace_widgets_admin`:
  - `get_desktop_page` KT Workspace Charts;
  - 14 varian `dashboard_chart.get`:
    - Last Quarter Weekly, rentang Weekly/Quarterly, All Time Yearly, Last Month Monthly;
    - chart System (Login Activity, Webpage Views, Notifications By Type, Background Job Activity);
    - `filters` strict dan `refresh` `"abc"` (417);
  - `get_result`/`get_percentage_difference` Error Log;
  - `frappe.client.get` Dashboard Chart. Bagian `body.message.last_synced_on` diabaikan, DEV-29.
- `write/desk/workspace_system_limited`:
  - `user_limited` membuka System: `get_desktop_page`, `get_list`/`create_dashboard_settings`;
  - Group By `Notifications By Type` (`refresh` 1/0) dan `kt4-chart-simple`;
  - `Background Job Activity` 403;
  - token `user_perm`.

**Daftar `isolation: reset` untuk jendela G2** (self-check oracle; jangan dijalankan di oracle hidup karena
`dashboard_chart.get` menulis `last_synced_on` dan `create_dashboard_settings` menulis Dashboard Settings):

- `write/desk/dashboard_settings_create`
- `write/desk/workspace_widgets_admin`
- `write/desk/workspace_system_limited`

Catatan untuk G2:

- Group By dengan jumlah seri (10/10/10) berurutan tidak stabil antar-reset di MariaDB, juga Karat vs Karat. Langkah
  chart yang terkena memakai `unordered: [body.message.labels, "body.message.datasets[*].values"]`. Bila self-check
  oracle masih berbeda urutan di langkah lain, pakai `unordered` yang sama. Jangan melonggarkan langkah lain.
- Oracle menjalankan job `update_last_synced_on` secara async di worker RQ. Kolom itu di-mask dbdiff
  (`scenarios/write/dbdiff.yaml` `tabDashboard Chart` `mask_columns: [last_synced_on]`, DEV-29), dan respons
  `frappe.client.get` meng-`ignore` path-nya.
- Langkah token memakai `Cookie: ""`. Upstream `auth.py:validate_api_key_secret` hanya memanggil `set_user` bila
  `login_manager.user` adalah Guest, jadi token yang dikirim bersama cookie sesi Administrator berjalan sebagai
  Administrator. Respons token tanpa cookie menulis `sid=Guest` ke jar, karena itu langkah token selalu di akhir
  skenario.
- Skenario tulis sengaja tanpa langkah 500. Oracle mencatat Error Log 500 lewat `log_error_snapshot` +
  `defer_insert`, sehingga barisnya baru ditulis scheduler setelah skenario selesai dan muncul di dbdiff.

## 5. Registri

Perubahan baris milik banyak tahap untuk diterapkan agen gerbang G2 (M4-D22):

- **S-DOC-12** (bagian widget, rencana bagian 6 "Kode: S5b (widget)"):
  - Kolom kondisi (sel "DocType fixture (`Karat Fixtures`) berstatus Plain; …"): tambahkan "Number Card dan Dashboard
    Chart `Internal(Load)` (muat `getdoc` workspace), Dashboard Settings `Internal(InternalInsert)` (insert
    `create_dashboard_settings`), didaftarkan `crates/karat-doc/src/desk_widgets.rs:register` (M4 S5b, M4-D18); simpan
    dan hapus ketiganya dari klien tetap D-4".
  - Lokasi dan kelas tidak berubah. `desk_widgets.rs` tidak memuat komentar `STUB S-DOC-12`, karena status registri
    yang menolak jalur lain sudah ditangani `controller.rs`.
- **S-DESK-07** (pemilik S8, cadangan): perluas Perilaku dengan "juga `_()` label chart widget untuk bahasa selain
  `en`: `dashboard_chart.py:get_chart_config` (bulan Monthly, `Quarter {0} {1}`, nama dataset) dan
  `get_group_by_chart_config` (Link ber-`translated_doctype`, Select, nama dataset), lewat `Translator::load`".
  - Lokasi boleh tetap: D-4 terjadi di `search/translate.rs:Translator::load`, yang sudah memuat komentarnya.
    `widgets.rs` menyebutnya sebagai teks biasa ("registri S-DESK-07"), supaya `stub_registry` tetap sinkron.
  - Bila G2 ingin menambah `crates/karat-desk/src/nav/widgets.rs:tr_value` ke Lokasi, ganti "registri S-DESK-07"
    menjadi "STUB S-DESK-07" di `widgets.rs` dalam commit yang sama. Uji `stub_registry` butir 4 mewajibkan
    komentarnya ada.
- **S-DOC-15** (teks saja, tanpa Lokasi baru): argumen tanggal widget (`to_date` Number Card, `from_date`/`to_date`
  Dashboard Chart) yang berupa teks non-ISO melewati `validate::get_datetime`, jadi termasuk D-4 baris ini.
- **S-MISC-05**: pesan "Please check the filter values set for Dashboard Chart" dan title "Invalid Filter Value"
  memakai `_()` identitas. Sudah tercakup teks baris (`throw`), tidak perlu diubah.

Diubah langsung oleh S5b:

- **DEV-29** (kolom pemilik "S9; S5b", `36b1387`). Kolom 1 ditambah job `update_last_synced_on` dari
  `utils/dashboard.py:cache_source`: dijalankan sinkron setelah commit, dengan dedup per `job_id` dalam satu request
  (`crates/karat-desk/src/nav/widgets.rs:enqueue_last_synced`, `crates/karat-doc/src/desk_widgets.rs:update_last_synced_on`).
  Kolom alasan menyebut `body.message.last_synced_on` dan mask dbdiff. Milestone menjadi "M3 (S12); M4 (S5b)".
- Tidak ada baris stub baru dan tidak ada DEV baru.

Di luar hunk registrasi `controller.rs`, S5b mengubah satu baris uji, `status_bawaan_sama_dengan_m2`, supaya
mengecualikan `crate::desk_widgets::DOCTYPES`. Status bawaan ketiga DocType itu sengaja berubah dari M2.

## 6. Upstream map

Baris baru untuk [docs/upstream-map.md](../upstream-map.md), di bawah baris "Navigasi Desk":

| Area | Upstream | Status |
| --- | --- | --- |
| Widget workspace (`karat-desk::nav::widgets`, `karat-doc::desk_widgets`, tahap S5b M4) | `desk/doctype/number_card/number_card.py`, `desk/doctype/dashboard_chart/dashboard_chart.py`, `desk/doctype/dashboard_settings/dashboard_settings.py`, `utils/dashboard.py`, `utils/dateutils.py` | ada. Rincian di bawah tabel |

Fungsi yang di-port, untuk sel Status:

- `number_card.py`: `get_result`, `get_percentage_difference`, `calculate_previous_result`.
- `dashboard_chart.py`: `get`, `get_chart_config`, `get_heatmap_chart_config`, `get_group_by_chart_config`,
  `get_aggregate_function`, `get_result`.
- `dashboard_settings.py::create_dashboard_settings`.
- `utils/dashboard.py`: `cache_source`, `generate_and_cache_results`, `update_last_synced_on` (job sinkron setelah
  commit, DEV-29).
- `utils/dateutils.py`: `get_dates_from_timegrain`, `get_from_date_from_timespan`, `get_period`,
  `get_period_beginning`, `get_period_ending`.
- `utils/data.py`: `add_to_date`, `getdate`, `get_datetime`, `get_first_day_of_week`, `get_last_day_of_week`,
  `get_first_day`, `get_last_day`, `get_quarter_start`, `get_quarter_ending`, `get_year_start`, `get_year_ending`,
  `format_date` (`parse_day_first`), `get_link_to_form`.
- `locale.py::get_first_day_of_the_week`.
- `utils/typing_validations.py::transform_parameter_types` (koersi pydantic `datetime`/`float`/`Document`).
- `translate.py::_` untuk label.

Sisa: S-DESK-07 (label bahasa selain `en`), S-DOC-15 (teks tanggal non-ISO), dan S-DOC-12 (simpan dari klien).

## 7. Ukuran

| Berkas | Produksi (baris kode tanpa kosong/komentar) | Total baris | Uji |
| --- | --- | --- | --- |
| `crates/karat-desk/src/nav/widgets.rs` | 1.576 | 1.822 | 515 baris (463 kode), 13 uji |
| `crates/karat-doc/src/desk_widgets.rs` | 82 | 123 | 11 baris |

Perkiraan rencana adalah 1.000–1.200 baris produksi dan 400 baris uji. Realisasinya ±1.660 baris kode produksi
(±1,4×, masih di bawah ambang 3× yang mewajibkan bertanya) dan ±470 baris uji. Selisihnya berasal dari dua hal yang
tidak masuk perkiraan:

- port aritmetika tanggal `utils/data.py`/`dateutils.py`, beserta `relativedelta` dan tahun dua digit `dateutil`;
- koersi argumen pydantic per parameter, dengan pesan `TypeError`/`ValidationError` CPython yang persis.

Skenario: 4 file YAML (854 baris) ditambah hunk `scenarios/write/dbdiff.yaml`, dan 1 spec (146 baris).

## 8. Untuk tahap berikutnya

- **G2**:
  - Jalankan self-check oracle untuk tiga skenario `isolation: reset` (bagian 4) di jendela.
  - Terapkan bagian 5 dan 6.
  - `cargo test -p karat-cli --test stub_registry` saat serah terima S5b hanya gagal pada S-HTTP-02
    (`crates/karat-desk/src/file_api.rs`, milik S10), bukan S5b.
- **S9** (Error Log, Report di gelombang 3):
  - `get_result` Number Card bertipe Report dan chart sumber Report/Custom dihitung di klien upstream, jadi tidak
    menyentuh `widgets.rs`.
  - Promosi Error Log tidak mengubah `desk_widgets::DOCTYPES`.
- **Pemilik `e2e/tests/helpers.ts`** (temuan S5b, belum diperbaiki karena bukan berkas S5b):
  - `helpers.ts:logout` memanggil `GET /api/method/logout`. Upstream `handler.py:logout` di-whitelist dengan
    `methods=["POST"]`, jadi GET dijawab 403 di oracle maupun Karat, dan sesi login form tidak tertutup.
  - Dampaknya, `afterEach` `desk-user-limited.spec.ts` (K-G1-6, review G1 B-9) meninggalkan sesi `user_limited` di
    oracle hidup.
  - Perbaikan yang dipakai `desk-workspace.spec.ts`: `(await apiAs(page.context())).call("logout")`, yaitu POST
    bertoken CSRF sesi, dengan respons diperiksa 200.
- **S16/E2E**: `desk-workspace.spec.ts` sengaja tidak membuka workspace ber-chart. Workspace KT Workspace Charts dan
  System hanya aman di Karat pribadi atau di jendela gerbang.
- **Heatmap**: `get_heatmap_chart_config` di-port, tetapi tanpa skenario oracle, karena fixture v4 tidak punya chart
  bertipe Heatmap. Kandidat fixture berikutnya.
- **`record-nav-corpus.sh`**: tetap merekam lewat API tanpa membuka chart. Korpus v4 rekaman G1 dipakai apa adanya.

## 9. Catatan lingkungan

- Oracle hidup tidak pernah menerima `dashboard_chart.get` maupun `create_dashboard_settings` dari S5b. Counter
  (termasuk jenis `rows`: Dashboard Settings 0 dan `MAX(last_synced_on)`) tetap sama di setiap run oracle vs Karat.
- Tidak ada dokumen `e2e-`/`research-m4-` yang dibuat di oracle.
- Sesi oracle Administrator curl milik S5b di-logout lewat token CSRF dari `GET /desk` + `POST /api/method/logout`.
- Run Playwright oracle sebelum `71ab68d` (beberapa run selama pengembangan spec) tidak menutup sesi form
  Administrator-nya. Sesi itu tidak bisa dibedakan dari sesi Administrator agen lain di `tabSessions`, jadi
  dibiarkan kedaluwarsa atau hilang saat pemulihan gerbang. Run sesudah `71ab68d` menutup sesinya sendiri.
- Pembersihan akhir tahap:
  - proses `karat serve` :18305 dihentikan;
  - `DROP DATABASE karat_m4s05`, `karat_m4s05_pristine`, dan `DROP USER karat_m4s05`;
  - `var/sites-karat_m4s05` dihapus;
  - `flush_karat_redis karat_m4s05`;
  - artefak Playwright di scratch dihapus.
