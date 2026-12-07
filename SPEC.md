# Karat — Tech Spec Port Frappe Framework ke Rust

Dec 7, 2026 · @ramdani

## Ringkasan

Karat adalah implementasi ulang server Frappe Framework v16 dalam Rust: satu binary yang memakai database site Frappe apa adanya, melayani HTTP API yang sama, dan menjalankan Desk UI asli tanpa diubah. "Karat" adalah codename sementara.

| Bagian | Perlakuan |
| --- | --- |
| Proses Python (web, worker, scheduler) dan proses Node realtime | Diganti oleh satu binary `karat` |
| Skema database, metadata DocType, bundle JS/CSS Desk | Dipakai ulang dari upstream tanpa fork |
| ERPNext, HRMS, dan app Python lain | Tidak didukung. App untuk Karat ditulis dalam Rust |
| Ukuran benar atau salah | Frappe asli pada tag yang dipatok, disebut oracle. Karat benar kalau respons HTTP dan isi database-nya sama |

Gate pertama ada di M1, sekitar 3–4 minggu kerja: user login ke Desk asli yang dilayani Karat, membuka list dan form satu DocType uji, lalu menyimpan dokumen. Di M6, site baru dibuat dan dijalankan tanpa Python sama sekali, dengan app yang ditulis dalam Rust.

Dokumen ini adalah bahan handover ke Claude Code. Section Milestone dan Aturan kerja bersifat mengikat. Prompt kickoff yang siap ditempel ada di lampiran.

## Keputusan yang dikunci dan pertanyaan terbuka

Empat belas keputusan di bawah sudah final untuk M0–M6. Mengubahnya butuh ADR baru di `docs/adr/`.

| # | Keputusan | Pilihan | Alasan |
| --- | --- | --- | --- |
| D1 | Target kompatibilitas | Frappe Framework v16, satu tag dipatok | v16 adalah major terbaru dan v17 belum ada |
| D2 | Bentuk kompatibilitas | Skema DB, HTTP API, dan kontrak Desk | Kompatibilitas source Python tidak mungkin tanpa interpreter |
| D3 | Database | MariaDB 11.8+ saja sampai M6 | Sama dengan requirement v16 dan site klien yang ada |
| D4 | HTTP dan runtime | `axum` di atas `tokio` | Ekosistem middleware `tower` paling lengkap |
| D5 | Akses DB | `sqlx` dengan query runtime, SQL dibangun `sea-query` | Skema baru diketahui saat runtime, jadi macro compile-time tidak bisa dipakai |
| D6 | Model dokumen | Dinamis: map fieldname ke `Value` | Custom Field mengubah skema tanpa compile. Struct bertipe jadi lapisan opsional hasil codegen |
| D7 | Logika app | Controller adalah trait Rust, di-compile ke binary | Tanpa embed Python di core |
| D8 | Client Script | Jalan apa adanya | Itu JS di browser, cukup disajikan dari DB |
| D9 | Server Script | Tidak dieksekusi sampai Q1 diputuskan | Script lama ditulis dalam Python |
| D10 | Template | `minijinja` | Sintaks Jinja untuk print format dan email |
| D11 | Job queue | Implementasi sendiri di Redis | Payload RQ berisi pickle Python, tidak bisa dibaca Rust |
| D12 | Realtime | Protokol Socket.IO lewat `socketioxide` | Client JS Desk tidak perlu diubah |
| D13 | Password | Verifikasi format hash passlib di tabel `__Auth` | User lama tetap bisa login |
| D14 | Frontend | Bundle Desk di-build dari tag upstream, disajikan statis | Tidak ada fork JS yang harus dirawat |

Lima pertanyaan masih menunggu jawaban. Claude Code memakai default sampai ada jawaban.

| # | Pertanyaan | Default sementara |
| --- | --- | --- |
| Q1 | Runtime Server Script: tidak didukung, RustPython dalam sandbox, atau bahasa lain seperti Rhai? | Tidak didukung. Spike dilakukan di M6 |
| Q2 | Produk mana yang jadi pilot pertama? | Tidak ada. Uji memakai DocType fixture generik |
| Q3 | Perlukah Karat jalan berdampingan dengan Frappe Python pada site yang sama? | Tidak. Satu site dipegang satu server |
| Q4 | Nama final dan status rilis: internal atau open source? | Codename Karat, repo privat |
| Q5 | Perlukah Postgres? | Tidak sampai M7 |

## Scope dan non-goals

Scope-nya adalah inti framework: semua yang dibutuhkan supaya DocType bisa didefinisikan, disimpan, dibatasi permission, dan dipakai lewat Desk serta REST API.

**Masuk scope (M0–M6)**

- Site dan config, resolusi multi-tenant per host
- Meta: DocType, DocField, Custom Field, Property Setter
- Query engine dan schema sync
- Lifecycle dokumen: insert, save, submit, cancel, delete, naming, child table
- Permission: role, permlevel, User Permission, share
- Auth: login, session, API key, CSRF
- REST API v1 dan v2, method registry
- Kontrak Desk: boot, list view, form view, search, sidebar, upload file
- Background job, scheduler, realtime
- Workflow, report, print format HTML, antrean email keluar
- CLI dan SDK untuk app Rust

**Non-goals**

- Menjalankan ERPNext, HRMS, atau app Python apa pun
- Kompatibilitas API Python `frappe.*`
- Studio (digabung ke Framework di v16.60), Flow, dan dashboard Insights
- Modul website: web page, web form, portal. Hanya halaman login yang dibuat
- SQLite

**Ditunda ke M7, bukan ditolak**

- Postgres (lihat Q5) dan PDF dari print format
- Terjemahan. Sampai M7 Desk jalan dalam bahasa Inggris
- Data Import, email masuk, OAuth provider, social login, LDAP, 2FA
- Rename dan merge dokumen
- Virtual DocType dan virtual field

## Baseline upstream

Patokannya adalah tag `v16.x.y` terbaru dari `frappe/frappe` pada hari kickoff. Tag terbaru yang terlihat saat dokumen ini ditulis adalah v16.63.0, dari daftar [halaman rilis GitHub](https://github.com/frappe/frappe/releases) di hasil pencarian awal Desember 2026. Tag persisnya dipastikan ulang saat kickoff.

| Fakta | Nilai | Sumber |
| --- | --- | --- |
| Major terbaru | v16, diumumkan 12 Januari 2026 | [Announcing Version 16](https://frappe.io/blog/engineering/announcing-version-16) |
| v17 | Belum ada. Pengumuman v16 menyebut v17 masih setidaknya dua tahun lagi | [Announcing Version 16](https://frappe.io/blog/engineering/announcing-version-16) |
| Irama rilis | Bulanan: 16.50 di Oktober, 16.60 pada 18 November 2026 | [Announcing v16.60](https://frappe.io/blog/product-updates/announcing-framework-erpnext-and-frappe-hr-v1660) |
| Python dan Node untuk oracle | Python 3.14+, Node.js 24+ | [Migrating to version 16](https://github.com/frappe/frappe/wiki/Migrating-to-version-16) |
| MariaDB dan Redis untuk oracle | MariaDB 11.8+, Redis 6+. Dari panduan komunitas, dicek ulang di M0 | [Panduan instalasi v16](https://discuss.frappe.io/t/guide-how-to-install-erpnext-v16-on-linux-ubuntu-24-04-step-by-step-instructions/159255) |

**Aturan pin**

1. `scripts/fetch-upstream.sh` meng-clone tag yang dipilih ke `reference/frappe` dan menulis tag serta commit SHA ke `UPSTREAM.md`.
2. Semua perilaku diukur terhadap tag itu. `reference/` tidak di-commit dan tidak boleh diedit.
3. Naik tag adalah tugas tersendiri: ganti tag, build ulang oracle, jalankan seluruh difftest, perbaiki selisihnya.

**Perubahan v16 yang ikut menentukan kontrak**

Daftar ini diambil dari [panduan migrasi v16](https://github.com/frappe/frappe/wiki/Migrating-to-version-16) dan [wiki migrasi query builder](https://github.com/frappe/frappe/wiki/query-builder-migration). Semuanya wajib ditiru.

- Desk ada di `/desk`, bukan lagi `/app`.
- Navigasi memakai sidebar tetap yang digerakkan DocType Workspace Sidebar.
- Urutan default list adalah `creation`, bukan `modified`. Ini berlaku juga untuk `get_all`, `get_list`, dan `get_value`.
- `get_list` dan `get_all` berjalan di atas query builder. String fungsi SQL seperti `sum(x) as y` ditolak, penggantinya bentuk dict `{"SUM": "x", "as": "y"}`.
- Filter hanya boleh 2, 3, atau 4 elemen. Elemen kelima yang lama sudah dihapus.
- `!= None` menghasilkan `IS NOT NULL`.
- Hook `has_permission` harus mengembalikan `True` secara eksplisit.
- Empat endpoint wajib POST: `logout`, `web_logout`, `upload_file`, dan `frappe.www.login.send_login_link`.
- `get_value` pada Single DocType mengembalikan nilai bertipe, bukan string.
- Site config di-cache sampai satu menit.
- `sanitize_html` memakai `nh3`. Karat memakai crate `ammonia`, yaitu library Rust di balik `nh3`.
- Energy Points, Newsletter, Backup Integrations, dan Blog sudah dipindah ke app terpisah, jadi tidak perlu di-port.

## Strategi kompatibilitas

Karat memenuhi tiga kontrak, dan oracle menjadi hakim untuk ketiganya.

### Kontrak 1: database

Karat membaca dan menulis skema yang persis sama dengan buatan Frappe.

- Tabel data bernama `tab<DocType>`, dengan kolom standar `name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`.
- Child table menambah `parent`, `parentfield`, `parenttype`.
- Tabel sistem dipakai apa adanya: `tabDocType`, `tabDocField`, `tabCustom Field`, `tabProperty Setter`, `tabDocPerm`, `tabCustom DocPerm`, `tabSingles`, `tabSeries`, `__Auth`.
- Uji bolak-balik: database yang ditulis Karat harus lolos `bench migrate` di oracle tanpa perubahan skema, dan dokumennya terbaca lewat `frappe.get_doc`.

Sampai M5, site dibuat oleh oracle dengan `bench new-site`, lalu Karat menempel ke database-nya. `karat new-site` baru dibuat di M6.

### Kontrak 2: HTTP

Yang harus sama: path, method, nama parameter, bentuk JSON, status code, serta nama dan atribut cookie.

- v1: `/api/resource/<doctype>`, `/api/resource/<doctype>/<name>`, `/api/method/<path>`.
- v2: semua rute di bawah `/api/v2/`. Daftar persisnya diambil dari `frappe/api/v2.py`.
- Sukses dibungkus `{"data": …}` untuk resource dan `{"message": …}` untuk method.
- Error membawa `exc_type` dan `_server_messages`. Status code mengikuti atribut `http_status_code` tiap kelas di `frappe/exceptions.py`.

Bentuk persis tiap respons direkam dari oracle di M0. Jangan menulisnya dari ingatan.

### Kontrak 3: Desk

Bundle JS Desk memanggil sekumpulan method saat boot, membuka list, dan membuka form. Daftar awalnya ada di lampiran. Daftar final dihasilkan dari rekaman HAR di M0 dan disimpan di `docs/desk-contract.md`.

### Deviasi yang disengaja

Setiap perbedaan dari oracle dicatat di `docs/deviations.md`. Lima sudah diketahui sejak awal:

- Field `exc` tidak berisi traceback Python. `exc_type` dan pesannya tetap sama.
- Nama hash acak, timestamp, dan token sesi berbeda nilainya. Difftest menormalkannya.
- Urutan key JSON tidak dijamin sama.
- Server Script tidak dieksekusi (D9).
- Payload job di Redis tidak kompatibel dengan RQ (D11).

### Larangan berbagi state

Karat dan Frappe Python tidak boleh jalan bersamaan pada database dan Redis yang sama. Cache Redis milik Frappe berisi pickle, dan format job-nya berbeda. Difftest memakai dua salinan database dari snapshot yang sama, masing-masing dengan Redis sendiri.

## Arsitektur

Satu binary `karat` menggantikan empat proses Frappe: `karat serve` untuk HTTP dan realtime, `karat worker` untuk job, dan `karat schedule` untuk scheduler. Kodenya dibagi ke workspace Cargo berisi 14 crate.

### Stack

| Lapisan | Pilihan | Catatan |
| --- | --- | --- |
| Bahasa | Rust stable, edition 2024 | Versi dikunci di `rust-toolchain.toml` |
| Runtime dan HTTP | `tokio`, `axum`, `tower-http` | Lihat D4 |
| Database | `sqlx` dengan driver MySQL, `sea-query` | Tanpa macro `query!` |
| Redis | `redis` dengan connection manager async | Cache, queue, pub/sub |
| Template | `minijinja` | Lihat D10 |
| Realtime | `socketioxide` | Lihat D12 |
| Sanitasi HTML | `ammonia` | Library yang sama di balik `nh3` |
| Password | `pbkdf2`, `argon2`, `fernet` | Lihat catatan passlib di bawah |
| CLI | `clap` | Subcommand di FR-CLI |
| Error | `thiserror` di library, `anyhow` hanya di binary | Lihat NFR-5 |
| Observability | `tracing`, OTLP opsional | Lihat NFR-4 |
| Test | `cargo-nextest`, `insta`, `proptest`, Playwright | Lihat Strategi testing |

Versi tiap crate adalah stable terbaru saat kickoff, dikunci lewat `Cargo.lock`. Alasan tiap dependency dicatat di `docs/deps.md`.

### Workspace

| Crate | Tanggung jawab |
| --- | --- |
| `karat-core` | `Value`, `Document`, `DocMeta`, tipe error dan pemetaannya ke HTTP, config site, `Ctx` |
| `karat-db` | Pool per site, transaksi, query engine, DDL dan schema sync |
| `karat-meta` | Memuat dan meng-cache meta efektif, invalidasi lintas proses |
| `karat-doc` | Lifecycle dokumen, naming, validasi, child table, Version |
| `karat-perm` | Evaluasi permission dan kondisi query |
| `karat-auth` | Login, session, API key, CSRF, hash password |
| `karat-jobs` | Queue, worker, scheduler |
| `karat-realtime` | Server Socket.IO dan publish event |
| `karat-http` | Router, API v1 dan v2, method registry, static, upload |
| `karat-desk` | Method `frappe.desk.*` dan `frappe.client.*`, boot payload |
| `karat-sdk` | Trait controller, registry hook, manifest app |
| `karat-macros` | Proc macro `#[whitelist]` dan codegen tipe |
| `karat-cli` | Binary `karat` |
| `karat-difftest` | Harness pembanding dengan oracle |

### Jalur satu request

1. `karat-http` menentukan site dari header `Host` atau `X-Frappe-Site-Name`, lalu membuat `Ctx`.
2. `karat-auth` mengisi user dari cookie `sid` atau header `Authorization`, dan memeriksa CSRF.
3. Router memilih handler: resource API, atau method registry untuk `/api/method/<path>`.
4. Handler memanggil `karat-doc` atau `karat-db`. Keduanya bertanya ke `karat-perm` dan `karat-meta`.
5. Request tak-aman (POST, PUT, PATCH, DELETE) yang sukses di-commit. Error dan GET di-rollback. Aturan persisnya dicek di `frappe/app.py`.
6. Setelah commit, job dan event realtime yang ditandai after-commit dikirim.

### Tipe inti

```rust
pub enum Value {
    Null,
    Int(i64),
    Float(f64),
    Str(String),
    Date(NaiveDate),
    Datetime(NaiveDateTime),
    Time(NaiveTime),
    Json(serde_json::Value),
}

pub struct Document {
    pub doctype: String,
    pub fields: IndexMap<String, Value>,            // termasuk name, owner, docstatus, idx
    pub children: IndexMap<String, Vec<Document>>,  // key = fieldname bertipe Table
    pub flags: DocFlags,                            // ignore_permissions, ignore_validate, dst.
}

#[async_trait]
pub trait DocController: Send + Sync {
    async fn validate(&self, ctx: &mut Ctx, doc: &mut Document) -> Result<()> { Ok(()) }
    async fn before_save(&self, ctx: &mut Ctx, doc: &mut Document) -> Result<()> { Ok(()) }
    async fn on_update(&self, ctx: &mut Ctx, doc: &mut Document) -> Result<()> { Ok(()) }
    async fn on_submit(&self, ctx: &mut Ctx, doc: &mut Document) -> Result<()> { Ok(()) }
    async fn on_cancel(&self, ctx: &mut Ctx, doc: &mut Document) -> Result<()> { Ok(()) }
    async fn on_trash(&self, ctx: &mut Ctx, doc: &mut Document) -> Result<()> { Ok(()) }
    // hook lain mengikuti daftar di frappe/model/document.py
}
```

`Ctx` menggantikan `frappe.local`: site, handle transaksi, user dan role, daftar pesan `msgprint`, flag, serta antrean after-commit. `Ctx` selalu dioper eksplisit. Tidak ada state global per request.

### Empat jebakan yang sudah diketahui

- **Angka.** Frappe mengolah Currency dan Float sebagai float Python, lalu membulatkannya dengan `flt()` dan `rounded()`. Karat memakai `f64` dan mem-port kedua fungsi itu dari `frappe/utils/data.py` supaya hasilnya identik. Jangan memakai tipe decimal di jalur yang dibandingkan dengan oracle.
- **Waktu.** Datetime disimpan naive dengan presisi mikrodetik, dalam zona waktu System Settings. Format JSON-nya harus sama persis dengan oracle.
- **Hash passlib.** Format `pbkdf2_sha256` milik passlib memakai varian base64 sendiri, bukan PHC standar. Parser-nya ditulis manual dan diuji dengan hash buatan oracle.
- **Password field.** Fieldtype Password dienkripsi Fernet dengan `encryption_key` dari site config.

## Requirement fungsional

Ada 90 requirement dalam 11 kelompok. Tiap kelompok menyebut file upstream acuannya dan milestone tempat ia selesai. Path acuan adalah titik awal: M0 memverifikasinya terhadap checkout dan menulis hasilnya ke `docs/upstream-map.md`.

### SITE: site dan config (M1)

Acuan: `frappe/app.py`, `frappe/__init__.py`.

- **FR-SITE-1** Membaca `sites/common_site_config.json` dan `sites/<site>/site_config.json`, dengan prioritas yang sama dengan Frappe.
- **FR-SITE-2** Menentukan site per request dari header `Host`, dengan override `X-Frappe-Site-Name`.
- **FR-SITE-3** Satu pool koneksi per site dan satu transaksi per request.
- **FR-SITE-4** `GET /api/method/ping` menjawab `{"message": "pong"}`.

### META: metadata (M1 dasar, M2 lengkap)

Acuan: `frappe/model/meta.py`, `frappe/model/__init__.py`.

- **FR-META-1** Meta efektif adalah gabungan `tabDocType`, `tabDocField`, `tabCustom Field`, dan `tabProperty Setter`. Hasilnya sama dengan `frappe.get_meta()`.
- **FR-META-2** Mendukung semua fieldtype yang didaftar di `frappe/model/__init__.py`.
- **FR-META-3** Cache per site. Perubahan DocType, Custom Field, atau Property Setter menginvalidasi cache di semua proses lewat Redis pub/sub.
- **FR-META-4** Serialisasi meta untuk Desk identik dengan keluaran `getdoctype`.

### DB: query dan skema (M2, FR-DB-8 di M5)

Acuan: `frappe/database/query.py`, `frappe/database/database.py`, `frappe/database/mariadb/`.

- **FR-DB-1** Query engine setara `frappe.qb.get_query` v16: `fields`, `filters`, `or_filters`, `order_by`, `group_by`, `limit`, `offset`, `distinct`.
- **FR-DB-2** Field boleh berupa nama kolom, field child table, atau dict agregat. String fungsi SQL mentah ditolak dengan error yang sama dengan oracle.
- **FR-DB-3** Semua operator filter di peta operator upstream didukung, termasuk `in`, `like`, `between`, `is`, `timespan`, dan operator nested set.
- **FR-DB-4** Nilai selalu lewat parameter binding. Nama tabel dan kolom dicocokkan dengan meta sebagai allowlist.
- **FR-DB-5** Urutan default mengikuti aturan v16: `creation desc`, kecuali meta menentukan `sort_field`.
- **FR-DB-6** Utilitas `get_value`, `set_value`, `exists`, `count`, `delete`, serta baca-tulis `tabSingles`.
- **FR-DB-7** Savepoint dan rollback parsial tersedia untuk controller.
- **FR-DB-8** Schema sync: peta fieldtype ke tipe kolom di-port persis dari `type_map` MariaDB, termasuk index dan unique.

### DOC: lifecycle dokumen (M3)

Acuan: `frappe/model/document.py`, `frappe/model/base_document.py`, `frappe/model/naming.py`.

- **FR-DOC-1** Operasi `get_doc`, `new_doc`, `insert`, `save`, `submit`, `cancel`, `delete`, dan amend.
- **FR-DOC-2** Urutan hook identik dengan upstream untuk tiap operasi, termasuk `doc_events` dari app.
- **FR-DOC-3** Validasi bawaan: mandatory, tipe dan panjang, opsi Select, keberadaan Link, unique, `set_only_once`, transisi `docstatus`, dan konflik `modified`.
- **FR-DOC-4** Field yang tidak boleh ditulis user menurut permlevel dikembalikan ke nilai lama.
- **FR-DOC-5** `fetch_from` dan nilai default, termasuk default per user.
- **FR-DOC-6** Child table: baris baru di-insert, baris hilang dihapus, `idx` diurutkan ulang.
- **FR-DOC-7** Semua mode `autoname`: `field:`, `naming_series:`, `format:`, `hash`, `Prompt`, autoincrement, UUID, dan pola `.####`.
- **FR-DOC-8** Counter seri di `tabSeries` memakai locking yang sama dengan upstream. Insert paralel tidak menghasilkan nama ganda.
- **FR-DOC-9** `track_changes` menulis `tabVersion` dengan bentuk diff yang sama.
- **FR-DOC-10** Port `flt`, `cint`, `rounded`, dan aturan presisi per field.
- **FR-DOC-11** Cek link sebelum hapus: dokumen yang masih dirujuk tidak bisa dihapus.

### PERM: permission (M2 baca, M3 tulis)

Acuan: `frappe/permissions.py`.

- **FR-PERM-1** Role permission dari `tabDocPerm`, digantikan `tabCustom DocPerm` bila ada, untuk semua jenis hak.
- **FR-PERM-2** `permlevel` dan `if_owner`.
- **FR-PERM-3** User Permission, termasuk `applicable_for`, `apply_to_all_doctypes`, dan `ignore_user_permissions` per field.
- **FR-PERM-4** DocShare.
- **FR-PERM-5** Kondisi permission disuntikkan ke query list. `get_list` menerapkannya, `get_all` tidak.
- **FR-PERM-6** Hook `has_permission` dan `permission_query_conditions` dari app Rust. `has_permission` harus mengembalikan `true` eksplisit.
- **FR-PERM-7** Administrator, Guest, dan role otomatis diperlakukan sama dengan upstream.

### AUTH: autentikasi (M2, FR-AUTH-6 dan 7 di M5)

Acuan: `frappe/auth.py`, `frappe/sessions.py`, `frappe/utils/password.py`. Login Administrator sudah dipakai di slice M1.

- **FR-AUTH-1** `POST /api/method/login` dengan `usr` dan `pwd` menghasilkan cookie dan body yang sama dengan oracle.
- **FR-AUTH-2** Session disimpan di Redis dan `tabSessions`, dengan masa berlaku dari System Settings.
- **FR-AUTH-3** `Authorization: token <api_key>:<api_secret>` dan `Basic`.
- **FR-AUTH-4** Request tak-aman bersesi cookie wajib membawa `X-Frappe-CSRF-Token`.
- **FR-AUTH-5** Verifikasi hash `pbkdf2_sha256` dan `argon2` dari `__Auth`. Hash baru memakai skema default oracle.
- **FR-AUTH-6** Enkripsi dan dekripsi fieldtype Password.
- **FR-AUTH-7** Pembatasan percobaan login mengikuti System Settings.

### API: HTTP (M2 baca, M3 tulis, M4 file)

Acuan: `frappe/api/`, `frappe/handler.py`, `frappe/client.py`, `frappe/exceptions.py`.

- **FR-API-1** REST v1 untuk list, baca, buat, ubah, hapus.
- **FR-API-2** REST v2 untuk semua rute di `frappe/api/v2.py`.
- **FR-API-3** Method registry memetakan path bertitik seperti `frappe.client.get_list` ke handler Rust, dengan flag `allow_guest` dan daftar HTTP method.
- **FR-API-4** Path yang tidak terdaftar dijawab sama seperti oracle menjawab method yang tidak ada.
- **FR-API-5** Pemetaan kelas error ke status code, plus `_server_messages` dari `msgprint` dan `throw`.
- **FR-API-6** `/assets/**` dari bundle upstream, `/files/**` publik, `/private/files/**` dengan cek permission.
- **FR-API-7** `POST /api/method/upload_file` (multipart) membuat dokumen File.
- **FR-API-8** Empat endpoint wajib-POST di v16 menolak GET.

### DESK: kontrak Desk (M1 slice, M4 untuk 1 sampai 6, sisanya M5 dan M6)

Acuan: `frappe/boot.py`, `frappe/desk/`, `frappe/www/`.

- **FR-DESK-1** `/login` dan `/desk` merender shell HTML dengan boot payload. Semua sub-path `/desk/*` jatuh ke shell yang sama.
- **FR-DESK-2** Boot payload cukup lengkap sehingga Desk berjalan tanpa error di console.
- **FR-DESK-3** Form: `getdoctype`, `getdoc`, dan `savedocs` untuk aksi Save, Submit, Cancel, dan Update.
- **FR-DESK-4** List: `reportview.get`, `get_count`, list settings, hitungan group-by di sidebar, dan Report Builder.
- **FR-DESK-5** Link field: `search_link` dan `validate_link`.
- **FR-DESK-6** Sidebar dan desktop dari Workspace Sidebar dan Workspace.
- **FR-DESK-7** Timeline dan docinfo: comment, version, attachment, share, assignment, tag, like. (M5)
- **FR-DESK-8** Customize Form dan Custom Field lewat Desk, dengan DDL langsung. (M5)
- **FR-DESK-9** Pengelolaan User, Role, dan Role Permission lewat Desk. (M5)
- **FR-DESK-10** Membuat dan mengubah DocType lewat Desk. (M6)
- **FR-DESK-11** Workflow: state, transisi, dan aksi. (M6)
- **FR-DESK-12** Query Report dan report yang ditulis dalam Rust. (M6)
- **FR-DESK-13** Print view HTML untuk format standar. (M6)

### JOBS: job dan scheduler (M5, FR-JOB-4 di M6)

Acuan: `frappe/utils/background_jobs.py`, `frappe/utils/scheduler.py`.

- **FR-JOB-1** `enqueue` dengan queue `short`, `default`, `long`, timeout, `job_id` untuk dedup, dan `enqueue_after_commit`.
- **FR-JOB-2** Worker at-least-once dengan visibility timeout. Kegagalan dicatat ke Error Log.
- **FR-JOB-3** Scheduler untuk `scheduler_events` dan Scheduled Job Type, dengan lock Redis supaya tidak jalan ganda.
- **FR-JOB-4** Email Queue dikirim lewat SMTP.

### RT: realtime (M4)

Acuan: `frappe/realtime.py`, dan direktori `realtime/` di root repo.

- **FR-RT-1** Endpoint `/socket.io` dengan namespace per site dan autentikasi dari cookie `sid`.
- **FR-RT-2** Nama room dan event mengikuti upstream, minimal `doc_update` dan `list_update`.
- **FR-RT-3** `publish_realtime` ke user, dokumen, atau room, dengan opsi after-commit.
- **FR-RT-4** Antar-proses lewat Redis pub/sub.

### SDK dan CLI (M6, kecuali `karat serve` di M0, serta FR-CLI-5, 9, dan 10 di M5)

- **FR-SDK-1** App adalah crate Rust yang mendaftarkan nama, modul, file DocType JSON, controller, method, hook, dan patch.
- **FR-SDK-2** Format DocType JSON sama dengan Frappe, jadi DocType bisa dirancang di Frappe lalu disalin.
- **FR-SDK-3** `#[karat::whitelist]` mendaftarkan method dengan path `<app>.<modul>.<fungsi>`.
- **FR-SDK-4** `karat gen types` menghasilkan struct bertipe per DocType.
- **FR-SDK-5** Patch adalah fungsi Rust yang dicatat di `tabPatch Log`.
- **FR-CLI-1** `karat serve`, `karat worker`, `karat schedule`.
- **FR-CLI-2** `karat new-site` menghasilkan skema dan data awal setara `bench new-site`, dari DocType JSON modul inti upstream.
- **FR-CLI-3** `karat migrate` menyinkronkan DocType JSON dan menjalankan patch.
- **FR-CLI-4** `karat doctor` melaporkan hal yang tidak didukung di sebuah site, misalnya Server Script aktif.
- **FR-CLI-5** `karat dev` menjalankan web, worker, dan scheduler dalam satu proses untuk pengembangan. (M5)
- **FR-CLI-6** `karat new <nama>` membuat project: workspace Cargo dengan crate binary, direktori `sites/`, dan `common_site_config.json`. Tidak ada virtualenv atau Node.
- **FR-CLI-7** `karat new-app <nama>` membuat kerangka crate app dan mendaftarkannya di project.
- **FR-CLI-8** `karat install-app`, `uninstall-app`, dan `list-apps` bekerja per site. App harus sudah ada di binary. Install menyinkronkan DocType, menjalankan `after_install`, dan mencatat app sebagai terpasang dengan cara yang sama dengan `frappe/installer.py`.
- **FR-CLI-9** `karat backup` dan `karat restore` memakai format dan penamaan file bench, mengacu `frappe/utils/backups.py`. Backup buatan Frappe bisa di-restore ke Karat, dan sebaliknya. (M5)
- **FR-CLI-10** Perintah admin site: `set-admin-password`, `add-system-manager`, `set-config`, `clear-cache`, `scheduler enable` dan `disable`, `set-maintenance-mode`, `drop-site`, `version`. (M5)
- **FR-CLI-11** `karat migrate --all-sites` untuk rilis: maintenance mode, backup, sinkron DocType, patch, bersihkan cache, lalu buka kembali.
- **FR-CLI-12** `karat serve` mendeteksi site yang versi app-nya tertinggal dari binary dan melayaninya dalam maintenance mode sampai di-migrate.
- **FR-CLI-13** `karat execute <path>` menjalankan fungsi terdaftar untuk satu site. `karat db-console` membuka client MariaDB dengan kredensial site.
- **FR-CLI-14** `karat setup systemd` dan `karat setup nginx` menghasilkan unit service dan config proxy multi-site.
- **FR-CLI-15** Bundle Desk untuk tag yang dipatok di-build sekali di CI dan disematkan ke binary, bersama JS per DocType milik app. Server tidak butuh Node.

### Controller inti yang di-port

DocType bawaan Frappe punya logika Python sendiri. Logika itu di-port per milestone, hanya untuk DocType yang dibutuhkan.

| Milestone | DocType |
| --- | --- |
| M4 | File |
| M5 | User, Role, Has Role, Custom DocPerm, User Permission, DocShare, Custom Field, Property Setter, Customize Form, Comment, ToDo, Tag, Error Log, Scheduled Job Type |
| M6 | DocType, Module Def, Workflow dan turunannya, Report, Print Format, Email Queue, Email Account, Patch Log |

## Padanan perintah bench

Setiap perintah bench yang dipakai sehari-hari punya padanan di `karat`, kecuali `get-app`, `build`, dan `console` yang digantikan langkah build. Padanan itu diatur oleh FR-CLI-2 sampai 15.

Acuan: `frappe/commands/`, `frappe/installer.py`, `frappe/utils/backups.py`. Perintah level bench seperti `init`, `update`, dan `setup` ada di repo terpisah `frappe/bench`. Lisensi repo itu dicek dulu. Bila bukan MIT, ia hanya menjadi acuan perilaku dan kodenya tidak disalin.

### Perbedaan model

Bench mengelola virtualenv Python, checkout git tiap app, dan build asset Node di server. Karat memindahkan semua itu ke tahap build: app adalah crate yang di-compile menjadi satu binary bersama bundle Desk. Menambah atau meng-update app berarti men-deploy binary baru, dan `install-app` hanya mengaktifkan app yang sudah ada di binary untuk satu site.

### Tabel padanan

| bench | Karat | FR | Milestone |
| --- | --- | --- | --- |
| `bench init` | `karat new` | FR-CLI-6 | M6 |
| `bench start` | `karat dev` | FR-CLI-5 | M5 |
| `bench new-app` | `karat new-app` | FR-CLI-7 | M6 |
| `bench new-site` | `karat new-site` | FR-CLI-2 | M6 |
| `install-app`, `uninstall-app`, `list-apps` | Nama sama | FR-CLI-8 | M6 |
| `bench migrate` | `karat migrate` | FR-CLI-3 | M6 |
| `bench update` | Binary baru dari CI, lalu `karat migrate --all-sites` | FR-CLI-11, FR-CLI-12 | M6 |
| `backup`, `restore` | `karat backup`, `karat restore` | FR-CLI-9 | M5 |
| `set-admin-password`, `add-system-manager`, `set-config`, `clear-cache`, `scheduler`, `set-maintenance-mode`, `drop-site`, `version` | Nama sama | FR-CLI-10 | M5 |
| `execute`, `mariadb` | `karat execute`, `karat db-console` | FR-CLI-13 | M6 |
| `bench setup production` | `karat setup systemd`, `karat setup nginx` | FR-CLI-14 | M6 |

### Tanpa padanan

- `bench get-app`: app adalah dependency Cargo. Ia ditambah dengan `cargo add` di project, lalu binary di-build ulang.
- `bench build`: server tidak mem-build asset. Bundle Desk sudah disematkan di binary (FR-CLI-15).
- `bench console`: tidak ada REPL. Penggantinya `karat execute` atau test.
- `bench restart`, `bench setup requirements`, `bench switch-to-branch`: server tidak punya supervisor, virtualenv, atau checkout git app.

### Alur rilis pengganti `bench update`

1. CI mem-build binary baru dari project: Karat, semua app, dan bundle Desk.
2. Binary dipasang di server dan service di-restart.
3. `karat serve` menahan site yang versinya tertinggal dalam maintenance mode (FR-CLI-12).
4. `karat migrate --all-sites` mem-backup, menyinkronkan DocType, menjalankan patch, lalu membuka site kembali (FR-CLI-11).

## Requirement non-fungsional

Delapan requirement ini berlaku di semua milestone. Angka performa adalah target awal yang direvisi setelah benchmark pertama di M4.

| ID | Area | Requirement |
| --- | --- | --- |
| NFR-1 | Keamanan | Tidak ada SQL yang dirangkai dari input. `#![forbid(unsafe_code)]` di semua crate. Secret tidak pernah masuk log. `cargo audit` dan `cargo deny` jalan di CI |
| NFR-2 | Performa | Throughput `GET /api/resource/<DocType>` minimal 3 kali oracle di mesin yang sama. p99 `getdoc` tidak lebih lambat dari oracle. Memori idle di bawah 150 MB per proses |
| NFR-3 | Operasional | Satu binary. Config dari file site yang sama, dengan override environment. Shutdown menunggu request yang sedang berjalan selesai |
| NFR-4 | Observability | Satu span `tracing` per request berisi site, user, method, durasi, dan jumlah query. Log berformat JSON. Query di atas 200 ms dicatat |
| NFR-5 | Kualitas kode | `cargo fmt` dan `clippy -D warnings` bersih. `unwrap()` dan `expect()` dilarang di luar test. Error bertipe, bukan string |
| NFR-6 | Waktu build | `cargo check` setelah mengubah satu crate selesai di bawah 30 detik pada laptop pengembang. Dependency baru ditimbang terhadap ini |
| NFR-7 | Integritas data | Nol selisih skema terhadap oracle setelah operasi apa pun |
| NFR-8 | Multi-tenant | Pool, cache key, dan namespace realtime terisolasi per site. Seratus site dilayani satu proses tanpa restart |

Laravel melaporkan cold build Laravel Rust sekitar 3 menit, dibanding 27 detik untuk versi PHP ([Laravel Rust](https://laravel.com/blog/laravel-rust-and-laravel-cloud-for-every-framework)). NFR-6 ada supaya iterasi Claude Code tidak tersandera hal yang sama.

## Milestone dan acceptance criteria

Ada delapan milestone dan dua gate keputusan lanjut atau berhenti: setelah M1 dan setelah M4. Durasi adalah perkiraan untuk satu orang penuh waktu yang me-review hasil Claude Code. Total M0–M6 sekitar 4–7 bulan.

| Milestone | Isi | Perkiraan | Gate |
| --- | --- | --- | --- |
| M0 | Fondasi dan oracle | 1 minggu |  |
| M1 | Slice tipis sampai Desk | 2–3 minggu | Gate 1 |
| M2 | Baca lengkap | 2–3 minggu |  |
| M3 | Tulis lengkap | 2–3 minggu |  |
| M4 | Desk untuk user biasa | 2–3 minggu | Gate 2 |
| M5 | Kustomisasi dan kolaborasi | 4–6 minggu |  |
| M6 | Mandiri tanpa oracle | 6–10 minggu |  |
| M7 | Hardening | Berkelanjutan |  |

### M0: fondasi dan oracle

Dikerjakan:

- Workspace Cargo, CI (fmt, clippy, test, audit), dan `CLAUDE.md`.
- `scripts/fetch-upstream.sh` dan `UPSTREAM.md`.
- `docker compose` oracle: Frappe pada tag yang dipatok, MariaDB, Redis, site `oracle.localhost`.
- App fixture `karat_fixtures` di oracle, berisi DocType uji tanpa controller Python: `KT Simple`, `KT Parent` dengan `KT Child`, `KT Submittable`, `KT Single`, `KT Series`.
- Tiga user uji: Administrator, user dengan role terbatas, user dengan User Permission.
- `docs/upstream-map.md`, dan `docs/desk-contract.md` dari rekaman HAR alur login, `/desk`, list, form, save.
- Kerangka `karat-difftest` dan snapshot `fixtures/snapshot.sql.gz`.

Acceptance:

- [ ] `make oracle-up` menyiapkan oracle dari nol dengan satu perintah.
- [ ] `make difftest` berjalan dan melaporkan semua skenario sebagai pending.
- [ ] `karat serve` menjawab `/api/method/ping`. Belum ada fitur lain.
- [ ] `docs/desk-contract.md` memuat setiap request yang terekam, dengan contoh request dan response.

### M1: slice tipis sampai Desk (Gate 1)

M1 membuktikan bagian paling berisiko, yaitu kontrak Desk, sebelum investasi besar. Slice boleh sempit tetapi tidak boleh palsu.

Dikerjakan: login Administrator, shell `/desk` dan boot payload, static assets hasil bench build di container oracle, meta untuk `KT Simple`, `getdoctype`, `getdoc`, `reportview.get`, serta `savedocs` untuk insert dan update. Permission dilewati karena hanya Administrator yang dipakai. Endpoint /socket.io cukup menerima koneksi tanpa mengirim event, dan dicatat sebagai stub.

Acceptance:

- [ ] Playwright terhadap Karat dengan bundle Desk asli: login, buka list `KT Simple`, buat dokumen, simpan, buka lagi, ubah, simpan.
- [ ] Nol error di console browser dan nol respons 5xx selama skenario itu.
- [ ] Skenario yang sama lulus terhadap oracle.
- [ ] Setiap respons yang masih stub terdaftar di `docs/stubs.md` beserta milestone penghapusannya.
- [ ] Laporan Gate 1: jam kerja, jumlah endpoint, daftar kejutan, dan revisi perkiraan M2–M6.

### M2: baca lengkap

Dikerjakan: FR-META, FR-DB-1 sampai 7, FR-PERM jalur baca, FR-AUTH-1 sampai 5, FR-API jalur baca.

Acceptance:

- [ ] Suite difftest `read/` lulus 100% dengan minimal 150 skenario: operator filter, fields, agregat, order, paging, field child, ketiga user, dan Guest.
- [ ] Property test: 1.000 kombinasi filter valid menghasilkan baris yang sama dengan oracle.
- [ ] Login dengan password buatan oracle berhasil, dan nama serta atribut cookie sama.

### M3: tulis lengkap

Dikerjakan: FR-DOC, FR-PERM jalur tulis, FR-API jalur tulis, dan method `frappe.client.*` yang menulis.

Acceptance:

- [ ] Suite difftest `write/` lulus 100%: respons sama dan selisih isi database kosong setelah normalisasi.
- [ ] Jalur error lulus: mandatory, Link tidak valid, duplikat, konflik `modified`, transisi `docstatus` ilegal, permission ditolak.
- [ ] 50 insert paralel ke `KT Series` tidak menghasilkan nama ganda.
- [ ] Uji bolak-balik: database hasil Karat lolos `bench migrate` di oracle tanpa perubahan skema.

### M4: Desk untuk user biasa (Gate 2)

Dikerjakan: FR-DESK-1 sampai 6 dengan permission penuh, FR-API-6 sampai 8, FR-RT, controller File, dan penghapusan semua stub M1.

Acceptance:

- [ ] E2E sebagai user terbatas: hanya DocType yang diizinkan yang terlihat, Link autocomplete jalan, submit dan cancel `KT Submittable`, upload lampiran.
- [ ] Dua browser: perubahan dokumen di satu sisi muncul di sisi lain lewat realtime.
- [ ] `docs/stubs.md` tidak lagi memuat stub dari M1.
- [ ] `docs/bench.md` berisi hasil NFR-2 terhadap oracle.
- [ ] Laporan Gate 2: kecepatan aktual, biaya, daftar deviasi, rekomendasi lanjut atau berhenti.

### M5: kustomisasi dan kolaborasi

Dikerjakan: FR-DESK-7 sampai 9, FR-DB-8, FR-JOB-1 sampai 3, FR-AUTH-6 dan 7, controller inti kelompok M5, serta FR-CLI-5, 9, dan 10.

Acceptance:

- [ ] Admin menambah Custom Field lewat Customize Form. Field muncul di form dan nilainya tersimpan.
- [ ] Admin membuat user dan role lewat Desk, dan permission-nya langsung berlaku.
- [ ] Dengan dua proses scheduler aktif, job terjadwal jalan tepat sekali per jadwal.
- [ ] Comment, assignment, dan tag muncul di timeline.
- [ ] Backup buatan oracle bisa di-restore ke Karat, dan backup buatan Karat bisa di-restore ke oracle.

### M6: mandiri tanpa oracle

Dikerjakan: FR-SDK, FR-CLI selain yang selesai di M5, FR-DESK-10 sampai 13, FR-JOB-4, controller inti kelompok M6, dan keputusan Q1.

Acceptance:

- [ ] `karat new-site` membuat site yang bisa dipakai di mesin tanpa Python dan Node.
- [ ] App contoh dalam Rust dengan 3 DocType, 1 controller, 1 report, dan 1 workflow lulus E2E.
- [ ] Site buatan Karat lolos `bench migrate` di oracle tanpa perubahan skema.
- [ ] `karat doctor` melaporkan Server Script aktif pada site hasil restore.
- [ ] Project dari `karat new` dan `karat new-app` ter-build, lalu `karat install-app` mengaktifkan app-nya di site.
- [ ] Uji rilis: binary baru yang membawa satu patch dan satu field baru dipasang, lalu `karat migrate --all-sites` menyelesaikan dua site tanpa kehilangan data.

### M7: hardening

Isinya Postgres, PDF, terjemahan, Data Import, OAuth dan 2FA, rename dokumen, serta naik tag upstream tiap kuartal.

## Strategi testing

Differential test terhadap oracle adalah penentu lulus. Lima lapis lain menopangnya.

| Lapis | Alat | Yang dibuktikan | Kapan jalan |
| --- | --- | --- | --- |
| Unit | `cargo nextest` | Parser naming, parser filter, `flt` dan pembulatan, evaluasi permission dengan meta in-memory | Tiap push |
| Differential | `karat-difftest` | Respons HTTP dan isi database sama dengan oracle | Tiap PR |
| Property | `proptest` | Filter dan fields acak yang valid memberi hasil yang sama | Tiap PR |
| E2E browser | Playwright | Desk asli berjalan tanpa error di atas Karat | Tiap PR sejak M1 |
| Bolak-balik skema | `bench migrate` di container oracle | Database hasil Karat tetap sah bagi Frappe | Tiap malam |
| Benchmark | `oha` | NFR-2 | Di M4, lalu tiap milestone |

### Cara kerja difftest

1. `fixtures/snapshot.sql.gz` dibuat sekali dari oracle setelah fixture terpasang.
2. Sebelum tiap suite, snapshot di-restore ke dua database: satu untuk oracle, satu untuk Karat. Redis masing-masing dikosongkan.
3. Tiap langkah skenario dikirim ke kedua server dengan user yang sama.
4. Status code, header terpilih, dan body dibandingkan setelah normalisasi.
5. Bila langkah punya `db_check`, tabel yang disebut di-dump dari kedua database dan dibandingkan.

Contoh skenario ada di lampiran C.

### Normalisasi

- `creation`, `modified`, dan timestamp lain diganti penanda `<TS>`.
- Nama hash acak dipetakan menurut urutan kemunculan, sehingga nama pertama di kedua sisi menjadi `<H1>`.
- `sid`, token CSRF, dan isi `exc` diabaikan.
- `_server_messages` di-parse dulu sebagai JSON, baru dibandingkan.
- Angka dibandingkan persis, tanpa toleransi.

### Aturan suite

- Setiap bug yang ditemukan menjadi skenario baru sebelum diperbaiki.
- Skenario tidak boleh dihapus, dilonggarkan, atau ditandai skip supaya hijau. Perbedaan yang memang disengaja masuk `docs/deviations.md` dan dirujuk dari skenarionya.
- E2E selalu dijalankan terhadap oracle juga. Tes yang gagal di oracle berarti tesnya yang salah.

## Aturan kerja untuk Claude Code

Aturan ini disalin ke `CLAUDE.md` di M0 dan berlaku untuk setiap sesi.

### Urutan sumber kebenaran

1. Perilaku oracle yang sedang berjalan.
2. Source di `reference/frappe` pada tag yang dipatok.
3. Dokumen ini.
4. Dokumentasi resmi Frappe.

Perilaku Frappe tidak boleh ditulis dari ingatan. Buka file upstream-nya dulu, lalu sebut path dan nama fungsinya di pesan commit.

### Alur per fitur

1. Baca kode upstream untuk FR yang dikerjakan.
2. Tulis skenario difftest. Pastikan gagal terhadap Karat dan lulus terhadap oracle.
3. Implementasikan sampai lulus.
4. Tambah unit test untuk logika yang bercabang.
5. Perbarui `docs/` yang terdampak.

Satu commit mencakup satu FR atau satu kelompok skenario, dan menyebut ID FR di pesannya.

### Yang dilarang

- Mengubah apa pun di `reference/`.
- Menghapus, melonggarkan, atau men-skip skenario supaya suite hijau.
- Respons hardcode yang tidak terdaftar di `docs/stubs.md`.
- `unsafe`, serta `unwrap()` atau `expect()` di luar test.
- Dependency baru tanpa entri di `docs/deps.md`.
- Menyalin kode dari ERPNext atau app berlisensi GPL ke repo ini.
- Mengerjakan milestone berikutnya sebelum acceptance milestone berjalan terpenuhi.

### Gaya port

- Struktur kode boleh idiomatik Rust. Nama konsep tetap mengikuti Frappe: DocType, DocField, `docstatus`, `permlevel`.
- Bila upstream punya bug yang terlihat dari luar, tiru. Bila memilih berbeda, catat di `docs/deviations.md`.
- Frappe Framework berlisensi MIT. Sertakan teks lisensi dan copyright-nya di `THIRD_PARTY_NOTICES.md`, disalin dari file `LICENSE` di checkout.

### Kapan harus berhenti dan bertanya

- Pekerjaan menyentuh pertanyaan terbuka Q1–Q5.
- Keputusan D1–D14 perlu diubah.
- Oracle dan source upstream tampak bertentangan.
- Satu FR ternyata butuh lebih dari tiga kali perkiraan.

Dalam kasus itu, tulis draft ADR di `docs/adr/NNNN-judul.md` berisi opsi dan rekomendasi, lalu tunggu jawaban.

### Definition of done per milestone

- [ ] Semua acceptance lulus di CI, bukan hanya di lokal.
- [ ] `docs/stubs.md`, `docs/deviations.md`, dan `docs/upstream-map.md` mutakhir.
- [ ] `CHANGELOG.md` mencatat FR yang selesai.
- [ ] Tidak ada `TODO` tanpa nomor issue.
- [ ] Laporan singkat dikirim: yang selesai, yang berbeda dari spec, dan pertanyaan.

### Struktur repo

```text
karat/
├── CLAUDE.md
├── SPEC.md                  # ekspor dokumen ini
├── UPSTREAM.md              # tag dan SHA upstream
├── Cargo.toml               # workspace
├── rust-toolchain.toml
├── Makefile                 # oracle-up, difftest, e2e, bench
├── crates/
│   ├── karat-core/  karat-db/  karat-meta/  karat-doc/  karat-perm/
│   ├── karat-auth/  karat-jobs/  karat-realtime/  karat-http/  karat-desk/
│   └── karat-sdk/  karat-macros/  karat-cli/  karat-difftest/
├── oracle/                  # docker compose, app karat_fixtures
├── fixtures/                # snapshot.sql.gz
├── scenarios/               # read/, write/, desk/
├── e2e/                     # Playwright
├── scripts/
├── reference/               # checkout upstream, di-gitignore
└── docs/                    # adr/, upstream-map, desk-contract, stubs, deviations, deps, bench
```

## Risiko dan mitigasi

Risiko terbesar adalah kontrak Desk yang tidak terdokumentasi, dan M1 dirancang untuk mengujinya paling awal.

| Risiko | Dampak | Mitigasi |
| --- | --- | --- |
| Kontrak Desk besar dan tidak terdokumentasi | M1 molor, atau Desk asli tidak bisa dipakai | Rekaman HAR di M0, slice tipis di M1, Gate 1 |
| Upstream rilis tiap bulan | Kompatibilitas basi | Tag dipatok, naik tag tiap kuartal, difftest menangkap selisih |
| Tidak ada ekosistem app | Nilai bisnis terbatas pada produk sendiri | Jawab Q2 sebelum M5 supaya fitur diprioritaskan untuk pilot |
| Server Script tidak jalan | Site lama yang memakai script tidak bisa pindah | Q1, dan `karat doctor` melaporkannya |
| Selisih halus pada angka dan waktu | Data berbeda tanpa error | Port `flt` dan `rounded`, perbandingan persis, property test |
| Konkurensi pada seri penamaan | Nama ganda | Tiru SQL locking upstream, uji 50 insert paralel |
| Review oleh satu orang | Bottleneck, kode tidak terperiksa | Commit kecil per FR, difftest sebagai pemeriksa otomatis, dua gate |
| Nama dan lisensi | Masalah saat rilis publik | Codename tanpa kata Frappe, notice MIT, cek kebijakan trademark Frappe sebelum Q4 diputuskan |
| Waktu build Rust | Iterasi lambat | NFR-6, workspace terpecah, `sccache` |
| Biaya dan waktu melampaui manfaat | Proyek menggantung | Berhenti di Gate 1 atau Gate 2 bila laporannya tidak meyakinkan |

## Lampiran

### A. Peta file upstream

Ini titik awal dari struktur repo Frappe. M0 memverifikasi tiap baris terhadap checkout dan menulis versi finalnya ke `docs/upstream-map.md`.

| Subsistem | File di `reference/frappe/frappe/` |
| --- | --- |
| Siklus request, commit dan rollback | `app.py`, `handler.py` |
| REST API | `api/`, `client.py` |
| Error dan status code | `exceptions.py` |
| Meta | `model/meta.py`, `model/__init__.py` |
| Dokumen | `model/document.py`, `model/base_document.py` |
| Naming | `model/naming.py` |
| Query engine | `database/query.py`, `model/db_query.py` |
| Database dan skema | `database/database.py`, `database/schema.py`, `database/mariadb/` |
| Permission | `permissions.py` |
| Auth dan session | `auth.py`, `sessions.py`, `utils/password.py` |
| Boot dan Desk | `boot.py`, `desk/form/`, `desk/reportview.py`, `desk/search.py`, `desk/desktop.py`, `www/` |
| Job dan scheduler | `utils/background_jobs.py`, `utils/scheduler.py` |
| Realtime | `realtime.py`, dan `realtime/` di root repo |
| Angka dan tanggal | `utils/data.py` |
| Migrasi | `migrate.py`, `model/sync.py`, `modules/import_file.py`, `modules/patch_handler.py` |
| DocType inti | `core/doctype/`, `desk/doctype/`, `custom/doctype/`, `workflow/doctype/` |

### B. Kontrak Desk, daftar awal

Daftar ini berasal dari struktur Desk sebelum v16 dan hampir pasti bergeser. Rekaman HAR di M0 menggantikannya.

- `POST /api/method/login`, `POST /api/method/logout`
- `GET /desk` beserta boot payload
- `frappe.desk.form.load.getdoctype`
- `frappe.desk.form.load.getdoc`
- `frappe.desk.form.save.savedocs`
- `frappe.desk.reportview.get`, `frappe.desk.reportview.get_count`
- `frappe.desk.search.search_link`
- `frappe.client.validate_link`
- `frappe.client.get`, `get_list`, `get_value`, `get_count`, `insert`, `save`, `set_value`, `submit`, `cancel`, `delete`
- `frappe.desk.listview.get_list_settings`, `get_group_by_count`
- `frappe.model.utils.user_settings.get`, `save`
- Method untuk sidebar, workspace, dan notifikasi, yang namanya diambil dari rekaman

### C. Contoh skenario difftest

```yaml
name: write/insert_simple_mandatory
as: user_limited@example.com
steps:
  - name: insert tanpa field wajib
    request:
      method: POST
      path: /api/resource/KT Simple
      json: { title: null, qty: 3 }
    expect_same: [status, body.exc_type, body._server_messages]

  - name: insert valid
    request:
      method: POST
      path: /api/resource/KT Simple
      json: { title: "Satu", qty: 3, rate: 1250.5 }
    expect_same: [status, body.data]
    db_check: [tabKT Simple, tabVersion]
```

### D. Prompt kickoff

Tempel ini ke Claude Code setelah dokumen ini disimpan sebagai `SPEC.md` di repo kosong.

```text
Baca SPEC.md sampai habis sebelum menulis apa pun.

Kerjakan Milestone M0 saja:
1. Buat workspace Cargo dan struktur repo sesuai section "Struktur repo".
2. Tulis CLAUDE.md dari section "Aturan kerja untuk Claude Code".
3. Buat scripts/fetch-upstream.sh. Ambil tag v16.x.y terbaru dari
   github.com/frappe/frappe, clone ke reference/frappe, tulis tag dan
   commit SHA ke UPSTREAM.md.
4. Buat oracle/: docker compose berisi Frappe pada tag itu, MariaDB,
   Redis, site oracle.localhost, app karat_fixtures, dan tiga user uji.
5. Verifikasi Lampiran A terhadap checkout, tulis docs/upstream-map.md.
6. Rekam HAR untuk alur login, /desk, list, form, save pada oracle.
   Tulis docs/desk-contract.md.
7. Buat kerangka karat-difftest, fixtures/snapshot.sql.gz, dan
   Makefile dengan target oracle-up, difftest, e2e.
8. Buat karat serve yang hanya menjawab /api/method/ping.

Berhenti setelah semua acceptance M0 terpenuhi. Laporkan: yang selesai,
yang berbeda dari SPEC.md, dan pertanyaan. Jangan mulai M1.
```

## Sumber

Halaman berikut dibuka pada 7 Desember 2026. Halaman rilis GitHub hanya terbaca lewat salinan akhir Oktober dan daftar hasil pencarian, jadi tag terbaru wajib dicek ulang saat kickoff.

- [Rilis frappe/frappe di GitHub](https://github.com/frappe/frappe/releases)
- [Announcing Version 16](https://frappe.io/blog/engineering/announcing-version-16)
- [Announcing Framework, ERPNext, and Frappe HR v16.60](https://frappe.io/blog/product-updates/announcing-framework-erpnext-and-frappe-hr-v1660)
- [Migrating to version 16](https://github.com/frappe/frappe/wiki/Migrating-to-version-16)
- [Query builder migration](https://github.com/frappe/frappe/wiki/query-builder-migration)
- [Evolving Frappe's ORM for security and flexibility](https://frappe.io/blog/engineering/evolving-frappes-orm-for-security-and-flexibility)
- [Panduan instalasi ERPNext v16 di Ubuntu 24.04](https://discuss.frappe.io/t/guide-how-to-install-erpnext-v16-on-linux-ubuntu-24-04-step-by-step-instructions/159255)
- [Laravel Rust and Laravel Cloud for every framework](https://laravel.com/blog/laravel-rust-and-laravel-cloud-for-every-framework)
