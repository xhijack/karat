# M4: antarmuka publik baru

Padanan [docs/m3/interfaces.md](../m3/interfaces.md) untuk M4: "panggil apa, di mana" untuk antarmuka yang dipakai
lintas tahap (M4-D1). Keputusan di [decisions.md](decisions.md), urutan kerja dan path pemilik di [plan.md](plan.md)
bagian 3 dan 9, kepemilikan yang dibaca alat commit di [owners.tsv](owners.tsv).

**Status: terkunci S1 (gelombang 1, 11 Desember 2026).** Sejak S1 selesai dokumen ini milik ORCH (M4-D1, M4-D22 d).
Perubahan signature hanya lewat orchestrator. Setiap gerbang mencocokkannya dengan HEAD (grep `pub fn`/`pub async fn`,
bukan ingatan) dan memperbaikinya lewat commit `-s G<n>` (pelajaran K16).

Penanda setiap bagian:

- **[HEAD]**: signature dicocokkan dengan kode pada HEAD `6c48a22`, termasuk commit tahap gelombang 1 yang sudah masuk.
  Diperiksa ulang pada HEAD `3150791`: commit di antaranya hanya mengubah `karat-difftest` `normalize.rs` dan
  `runner.rs` (S3 H7, di luar bagian 9), sehingga tidak ada signature di dokumen ini yang berubah. Diperiksa ulang ORCH
  sesudah G1 (tahap Persiapan, 11 Des 2026) dengan grep `pub fn`/`pub async fn`/`pub struct` pada HEAD `fc76cd4` (kode
  sama dengan `b0e9e4e`): semua signature bertanda [HEAD] di bagian 1–5 dan 7–10 cocok. Bagian 11 baru: antarmuka
  gelombang 1 lain yang dipakai gelombang 2 (handoff-wave1.md bagian 5). Diperiksa ulang G2 (12 Des 2026) pada HEAD
  `9ef1c19` (seluruh commit gelombang 2 dan G2 sampai verifikasi C-4): semua nama `pub fn`/`pub async fn`/tipe di dokumen
  ini ada di kode; signature yang berubah gelombang 2 diperbarui di bagian 1, 2, 6, 7, dan bagian 12 baru mencatat
  antarmuka gelombang 2 yang dipakai gelombang 3 (handoff-wave2.md). Diperiksa ulang G3 (12 Des 2026) pada HEAD
  gelombang 3 (grep nama `pub fn`/`pub async fn`/`pub struct`/`enum` per baris handoff): bagian 3 (submodul hook kini
  enam), 9, dan 10 dimutakhirkan, dan bagian 13 baru mencatat antarmuka gelombang 3 (handoff-wave3.md). Diperiksa
  ulang G4 (12 Des 2026) pada HEAD gelombang 4 (grep per nama handoff S16, G3-fix, G3-fix-h, B12): tidak ada signature
  terkunci yang berubah; `RealtimeStep` di bagian 9 dilengkapi field aditif (`require`, `expect_none`, `forbid`), dan
  bagian 14 baru mencatat antarmuka gelombang 4 (handoff-wave4.md).
- **[rencana]**: antarmuka tahap gelombang berikutnya yang belum ada di kode. Bentuknya usulan S1 dari plan dan catatan
  riset. Tahap penyedia meng-commit signature final dalam dua jam pertama tahapnya (M4-D1). Selama itu badan sementara
  memakai jalur D-4 baris stub yang sudah ada. Perbedaan dari usulan dilaporkan ke ORCH, yang memperbarui dokumen ini.

Konvensi umum M3 tetap berlaku:

- Fungsi async mengambil `ctx: &mut Ctx` lebih dulu, mengembalikan `FrappeResult<_>`, dan tidak commit sendiri.
  Pengecualiannya: `delete::delete_bulk` (M3-D4) dan, sejak M4, panggilan `ctx.flush_after_commit()` sesudah setiap
  commit tengah handler.
- D-4 selalu `FrappeError::not_implemented(..)` atau `ctx.not_implemented(..)` dengan komentar `// STUB <ID>`. ID
  diambil dari plan bagian 4.2 dan registri yang ada.
- Detail perilaku (urutan, pesan, SQL) tetap di catatan riset dan source upstream. Dokumen ini hanya mencatat bentuk.

## 1. Realtime: `karat_core::realtime` dan `karat_http::bridge::RealtimeSink` [HEAD]

Kontrak penerbitan untuk S9 (`delete_bulk`), S10 (Comment lampiran, `list_update` File), dan S12 (implementasi). Tipe
tanpa perilaku ada di `karat-core`. Penerbitnya trait di `karat-http`, sehingga `karat-doc`/`karat-desk` tidak
bergantung pada server socket.

```rust
// crates/karat-core/src/realtime.rs
/// Argumen `frappe.publish_realtime(event, message, room, user, doctype, docname, task_id)` sebelum resolusi room
/// (`realtime/__init__.py:publish_realtime` 30-90). None = argumen tidak diberikan.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RealtimeMsg {
    pub event: Option<String>,
    pub message: Option<Json>,
    pub room: Option<String>,
    pub user: Option<String>,
    pub doctype: Option<String>,
    pub docname: Option<String>,   // `cstr(docname)`; autoincrement ditulis sebagai angka desimal
    pub task_id: Option<String>,
}
impl RealtimeMsg {
    pub fn new(event: impl Into<String>, message: Json) -> Self;
    pub fn room(self, room: impl Into<String>) -> Self;
    pub fn user(self, user: impl Into<String>) -> Self;
    pub fn doc(self, doctype: impl Into<String>, docname: impl Into<String>) -> Self;
    pub fn doctype(self, doctype: impl Into<String>) -> Self;
    pub fn task_id(self, task_id: impl Into<String>) -> Self;
}

/// Argumen `after_commit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PublishMode {
    #[default]
    Now,          // after_commit=False: emit saat dipanggil, tetap terkirim walau nanti rollback (C10)
    AfterCommit,  // after_commit=True: diantre per transaksi (dedup `_realtime_log`), terbit saat commit berikutnya
}
```

```rust
// crates/karat-http/src/bridge.rs
pub trait RealtimeSink: Send + Sync + 'static {
    /// `frappe.publish_realtime(**msg, after_commit = mode == PublishMode::AfterCommit)`.
    fn publish<'a>(&'a self, ctx: &'a mut Ctx, msg: RealtimeMsg, mode: PublishMode) -> BoxFuture<'a, ()>;
    /// Terbitkan item `AfterCommit::Realtime` yang sudah siap (`flush_realtime_log` -> `emit_via_redis`) untuk `site`
    /// (namespace = nama site, kanal = `<db_name>|events`).
    fn emit<'a>(&'a self, site: &'a Site, item: Realtime) -> BoxFuture<'a, ()>;
}
/// Sink request ini: yang didaftarkan `karat-cli`, atau `after_commit::DiscardSink` (membuang) bila tidak ada.
pub fn realtime_sink(ctx: &Ctx) -> Arc<dyn RealtimeSink>;
/// `frappe.publish_realtime(...)`: satu-satunya titik panggil penerbit di `karat-doc`/`karat-desk` (S9, S10, S12).
pub async fn publish_realtime(ctx: &mut Ctx, msg: RealtimeMsg, mode: PublishMode);
/// Dipanggil pipeline di setiap request: memasang PermBridge, AuthEvents, RealtimeSink terdaftar, dan
/// `Arc<dyn AfterCommitFlush>` (CommitFlush) di `ctx.ext`.
pub fn install(reg: &Registry, ctx: &mut Ctx);

// crates/karat-http/src/registry.rs (slot pola PermBridge/AuthEvents)
impl Registry {
    /// Daftarkan penerbit nyata (S12: `karat_realtime::register` memanggil `reg.realtime_sink(redis_sink())`).
    /// Pendaftaran kedua = `RegistryError::DuplicateRealtimeSink`.
    pub fn realtime_sink(&mut self, sink: Arc<dyn RealtimeSink>) -> &mut Self;
    pub fn get_realtime_sink(&self) -> Option<&Arc<dyn RealtimeSink>>;
}

// crates/karat-http/src/after_commit.rs
#[derive(Debug, Clone, Copy, Default)]
pub struct DiscardSink;   // bukan stub sejak S12: hanya uji/router tanpa karat-cli (S-DOC-09, S-RT-01 dihapus S12)
pub fn discard_sink() -> Arc<dyn RealtimeSink>;
```

Pembagian kerja:

- S12 menulis implementasi Redis di crate `karat-realtime` (`publish.rs:RedisSink`, `redis_sink()`,
  `RedisSink::emit_via_redis`). Registrasinya ada di `karat-realtime/src/lib.rs:register` (dipanggil `karat-cli`
  bersama method HTTP realtime), bukan baris terpisah di `karat-cli/src/main.rs`; `main.rs` hanya menyalakan
  `realtime.start_bridge(&state)` [HEAD `9ef1c19`].
- Resolusi room terjadi di `publish` dengan session user `ctx.user`. `PublishMode::AfterCommit` diantre sebagai
  `ctx.db.after_commit(AfterCommit::Realtime(..))`, lalu diterbitkan oleh `emit` (runner akhir request dan flush per
  commit).
- Galat Redis ditelan (event hilang, request tetap sukses), seperti `emit_via_redis`.

## 2. Antrean after-commit: aksi berkas dan flush per commit [HEAD]

Perluasan M3-D4 untuk S10 (berkas) dan S9/S12 (flush per commit).

```rust
// crates/karat-core/src/after_commit.rs
/// Aksi berkas `File.on_rollback` (`core/doctype/file/file.py` 328-360; M4-D9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FsUndo {
    Remove(PathBuf),                          // flags.new_file: hapus berkas baru (sudah hilang = bukan galat)
    Restore { path: PathBuf, bytes: Vec<u8> },// flags.original_content: tulis ulang isi lama + fsync
    Move { from: PathBuf, to: PathBuf },      // flags.original_path: shutil.move(new = from, old = to)
}
pub enum AfterCommit { Realtime(Realtime), Job(Job), Invalidate(Invalidate), Fs(FsUndo) }
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AfterRollback { Invalidate(Invalidate), Fs(FsUndo) }
impl From<AfterRollback> for AfterCommit;     // Invalidate -> Invalidate, Fs -> Fs (dipakai on_rollback)

/// Penjalan item siap di setiap commit tengah handler (`database.py:Database.commit` 1224-1243). Dipasang pipeline
/// di `ctx.ext` sebagai `Arc<dyn AfterCommitFlush>`; kegagalan dicatat, tidak dilempar.
pub trait AfterCommitFlush: Send + Sync + 'static {
    fn flush<'a>(&'a self, ctx: &'a mut Ctx) -> BoxFuture<'a, ()>;
}

// crates/karat-core/src/ctx.rs
impl Ctx {
    /// Panggil sesudah `self.db.commit_and_chain()` tengah handler (S9 `delete_bulk`). No-op tanpa `AfterCommitFlush`
    /// di `ctx.ext` (uji, `Ctx` di luar pipeline).
    pub async fn flush_after_commit(&mut self);
}

// crates/karat-core/src/tx.rs (M3, tidak berubah)
impl Tx {
    pub fn after_commit(&mut self, item: AfterCommit);
    pub fn after_rollback(&mut self, item: AfterRollback);
}
```

```rust
// crates/karat-http/src/after_commit.rs
pub const MAX_ITEMS: usize = 1000;
pub fn job_ctx(ctx: &Ctx, user: &str) -> Ctx;
/// Runner akhir request: Invalidate, Realtime (sink request), Fs (`apply_fs` di thread blocking), Job (Ctx baru per
/// job, commit/rollback sendiri), FIFO sampai habis.
pub async fn run_ready(ctx: &mut Ctx, make_ctx: &(dyn Fn(&Ctx, &str) -> Ctx + Send + Sync));
/// Satu aksi berkas dengan I/O blocking (Remove/Restore/Move seperti di atas).
pub fn apply_fs(undo: &FsUndo) -> std::io::Result<()>;
/// Flush per commit (badan S12, M4-D10): item siap batch commit itu di-dedup (`dedup_realtime`), lalu `Realtime`,
/// `Invalidate`, dan `Fs` dijalankan saat itu; `Job` ditunda ke `DeferredJobs` di `ctx.ext` dan dijalankan `run_ready`
/// di akhir request (DEV-29).
#[derive(Debug, Clone, Copy, Default)]
pub struct CommitFlush;
pub fn commit_flush() -> Arc<dyn AfterCommitFlush>;
/// [S12] Dedup `_realtime_log` per batch commit (`database.py:flush_realtime_log`).
pub fn dedup_realtime(items: Vec<AfterCommit>) -> Vec<AfterCommit>;
```

Aturan pakai:

- S10 mendaftarkan `ctx.db.after_rollback(AfterRollback::Fs(..))` untuk ketiga cabang `File.on_rollback`.
- Penghapusan berkas `on_trash` adalah job after-commit
  `Job::new("frappe.core.doctype.file.file._delete_file_on_disk", ctx.user.clone(), ..)` di
  `ctx.db.after_commit(AfterCommit::Job(..))` (files.md 5 butir 5, `file.py:on_trash` 319-326 dan
  `_delete_file_on_disk` 709-724). Job itu memeriksa File lain ber-`content_hash` sama sebelum menghapus.
- `AfterCommit::Fs` juga boleh dipakai langsung untuk aksi berkas sinkron setelah commit.
- Badan `CommitFlush` sudah diisi S12 (gelombang 2). Pemanggil `ctx.flush_after_commit()` milik S9 (gelombang 3):
  `delete_bulk` memanggilnya sesudah setiap `commit_and_chain`.

## 3. Hook izin per submodul: `karat_perm::hooks` [HEAD]

`crates/karat-perm/src/hooks.rs` dipecah S1 (commit `7627a50`, tanpa perubahan perilaku). Pemanggil hook upstream
(`permissions.py:has_controller_permissions`, `database/query.py:Engine.get_permission_query_conditions`) tetap satu
titik.

```rust
// crates/karat-perm/src/hooks/mod.rs
pub mod comment; // S13 (Comment: get_doctypes_with_read)
pub mod contact; // S9 (W13: Contact, Address)
pub mod core;    // M2/M3: User, Notification Log, Kanban Board, ToDo, Note (S1)
pub mod desk;    // S5a
pub mod file;    // S11 (File: PQC klausa EXISTS per DocType; has_permission lewat karat_sdk::perm_hooks,
                 //      didaftarkan karat_desk::file_read::register)
pub mod misc;    // S14 (Notification Settings, Event; Flow* tetap D-4 Permanen (SPEC.md:73))

#[derive(Debug, Clone, Copy)]
pub struct Submodule {
    pub name: &'static str,
    pub has_permission: fn(&str) -> Option<HasPermissionHook>,
    pub query_conditions: fn(&str) -> Option<QueryConditionHook>,
    pub ported_has_permission: &'static [&'static str],
    pub ported_query: &'static [&'static str],
}
pub const SUBMODULES: &[Submodule];           // satu entri per submodul (baris registrasi tahap pemilik)

pub async fn hook_paths(ctx: &mut Ctx, name: &str, doctype: &str) -> FrappeResult<Vec<String>>;
pub async fn call_has_permission(ctx: &mut Ctx, path: &str, doc: &Document, ptype: &str, user: &str)
    -> FrappeResult<bool>;                    // tanpa port: D-4 STUB S-PERM-01
pub async fn call_query_conditions(ctx: &mut Ctx, path: &str, user: &str, doctype: &str)
    -> FrappeResult<Option<PermCond>>;        // tanpa port: D-4 STUB S-PERM-01
pub async fn permission_query_conditions(ctx: &mut Ctx, doctype: &str, table: &str, aliased: bool, user: &str)
    -> FrappeResult<Vec<PermCond>>;           // M2, tidak berubah (Server Script PQ aktif: D-4 S-PERM-02)
```

Setiap submodul `hooks/<nama>.rs` wajib mengekspor:

```rust
pub const PORTED_HAS_PERMISSION: [&str; N];   // path manifest `has_permission` yang di-port
pub const PORTED_QUERY: [&str; M];            // path manifest `permission_query_conditions` yang di-port
pub fn has_permission_hook(path: &str) -> Option<HasPermissionHook>;   // None = bukan milik submodul ini
pub fn query_conditions_hook(path: &str) -> Option<QueryConditionHook>;
// karat_sdk::perm_hooks:
//   HasPermissionHook  = for<'a> fn(&'a mut Ctx, &'a Document, &'a str /*ptype*/, &'a str /*user*/)
//                          -> BoxFuture<'a, FrappeResult<bool>>
//   QueryConditionHook = for<'a> fn(&'a mut Ctx, &'a str /*user*/, &'a str /*doctype*/)
//                          -> BoxFuture<'a, FrappeResult<Option<PermCond>>>
```

Pendaftaran cukup satu baris `pub mod <nama>;` dan satu entri `SUBMODULES` di `hooks/mod.rs` (baris bersama `*`,
`--patch`). Uji modul memastikan:

- setiap path terdaftar ada di manifest hook frappe;
- tidak ada path yang dimiliki dua submodul;
- `sql::tests::tanpa_sql_dirangkai` ikut memeriksa submodul baru (RULE2-7, D-6).

Perubahan sel Lokasi dan teks S-PERM-01 ditulis tahap di handoff, lalu diterapkan gerbang (M4-D22 a).

## 4. Navigasi Desk: `karat_desk::nav::NavCtx` (S5a) [HEAD]

```rust
// crates/karat-desk/src/nav/mod.rs
/// Konteks permission navigasi satu user dalam satu request (instans `desk/desk_views.py:DeskViews` beserta properti
/// malasnya, ditambah memo `@request_cache` `desk/desktop.py:get_workspaces`). Tanpa cache Redis tambahan (M4-D6).
#[derive(Debug, Clone)]
pub struct NavCtx { pub user: String, /* memo privat */ }
pub type PageInfo = IndexMap<String, Map<String, Json>>;
impl NavCtx {
    pub fn new(ctx: &Ctx) -> Self;
    pub fn with_perm_lists(self, lists: Arc<PermLists>) -> Self;     // daftar boot yang sudah dihitung pemanggil
    pub fn is_administrator(&self) -> bool;
    pub async fn roles(&mut self, ctx: &mut Ctx) -> FrappeResult<Arc<Vec<String>>>;
    pub async fn has_role(&mut self, ctx: &mut Ctx, role: &str) -> FrappeResult<bool>;
    pub async fn is_workspace_manager(&mut self, ctx: &mut Ctx) -> FrappeResult<bool>;
    pub async fn perm_lists(&mut self, ctx: &mut Ctx) -> FrappeResult<Arc<PermLists>>;
    pub async fn can_read_contains(&mut self, ctx: &mut Ctx, doctype: &str) -> FrappeResult<bool>;
    pub async fn allowed_pages(&mut self, ctx: &mut Ctx) -> FrappeResult<Arc<PageInfo>>;
    pub async fn allowed_reports(&mut self, ctx: &mut Ctx) -> FrappeResult<Arc<PageInfo>>;
    pub async fn dashboards(&mut self, ctx: &mut Ctx) -> FrappeResult<Arc<Vec<AllowedDashboard>>>;
    pub async fn restricted_doctypes(&mut self, ctx: &mut Ctx) -> FrappeResult<Arc<Vec<String>>>;
    pub async fn restricted_pages(&mut self, ctx: &mut Ctx) -> FrappeResult<Arc<Vec<String>>>;
    pub async fn workspaces(&mut self, ctx: &mut Ctx) -> FrappeResult<Arc<Workspaces>>;
    pub async fn allowed_workspaces_contains(&mut self, ctx: &mut Ctx, name: &str) -> FrappeResult<bool>;
    /// `desk/utils.py:is_item_allowed(name, item_type, ctx)`.
    pub async fn is_item_allowed(&mut self, ctx: &mut Ctx, name: &str, item_type: &str) -> FrappeResult<bool>;
}
pub use desk_views::{AllowedDashboard, DeskViews};
pub use workspaces::Workspaces;
pub fn register(reg: &mut karat_http::Registry);
```

Pemakai berikutnya adalah S6a/S6b (sidebar, shell, boot navigasi) dan S5b (widget K-a). Mereka memakai satu `NavCtx`
per request. Submodul baru di `nav/` didaftarkan dengan baris `pub mod` milik tahap masing-masing (plan bagian 9).

## 5. Website minimum dan tipe respons (S7) [HEAD]

```rust
// crates/karat-http/src/response.rs
/// `frappe.response.type` selain json (`utils/response.py:build_response`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResponseType {
    Csv(TextFile), Txt(TextFile), Download(Download), Pdf(Binary), Page(WebPage), Redirect(Redirect),
    Binary(Binary),
    Raw(Raw),   // method/endpoint mengembalikan werkzeug.Response jadi (mis. download_private_file)
}
pub struct TextFile { pub doctype: String, pub result: String }
pub struct Binary { pub filename: String, pub content: Bytes }
pub struct Download {
    pub filename: String, pub content: Bytes,
    pub mimetype: String,                      // dihitung pemanggil (tabel mimetypes Python, S11)
    pub display_content_as: Option<String>,    // bawaan "attachment"
}
pub struct Redirect { pub location: String }  // werkzeug.utils.redirect: 302 + body "Redirecting..."
pub struct WebPage { pub route: String, pub http_status_code: Option<u16> }
pub struct Raw { pub status: StatusCode, pub headers: HeaderMap, pub body: Bytes }
impl Raw { pub fn into_response(self) -> Response; }
pub fn set_response_type(ctx: &mut Ctx, rt: ResponseType);   // yang terakhir menang
pub fn take_response_type(ctx: &mut Ctx) -> Option<ResponseType>;   // pipeline
/// `frappe/__init__.py:respond_as_web_page(title, html, ...)`: hanya mengisi frappe.local/response (type = page).
pub fn respond_as_web_page(ctx: &mut Ctx, title: &str, html: &str, opts: WebPageOpts);
#[derive(Debug, Clone, PartialEq)]
pub struct WebPageOpts {                       // Default: primary_action Some("/"), template "message"
    pub success: Option<bool>, pub http_status_code: Option<u16>, pub context: Option<Map<String, Json>>,
    pub indicator_color: Option<String>, pub primary_action: Option<String>, pub primary_label: Option<String>,
    pub fullpage: bool, pub width: Option<Json>, pub template: String,
}
```

```rust
// crates/karat-desk/src/www/page.rs
pub use karat_http::response::{WebPageOpts, respond_as_web_page};
#[derive(Debug, Clone, Default)]
pub struct ErrorPageArgs {
    pub http_status_code: Option<u16>, pub exception: Option<FrappeError>,
    pub title: Option<String>, pub message: Option<String>,
}
/// `website/page_renderers/not_found_page.py:NotFoundPage(path, http_status_code).render()` (tanpa cache, DEV-32).
pub async fn not_found(ctx: &mut Ctx, path: &str, http_status_code: Option<u16>) -> FrappeResult<Page>;
/// `not_permitted_page.py:NotPermittedPage(path, http_status_code, exception=message).render()` (status selalu 403).
pub async fn not_permitted(ctx: &mut Ctx, path: &str, http_status_code: Option<u16>, message: &str)
    -> FrappeResult<Page>;
/// `error_page.py:ErrorPage(...).render()`.
pub async fn error_page(ctx: &mut Ctx, args: ErrorPageArgs) -> FrappeResult<Page>;
/// Halaman jadi sebelum `process_response`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub status: StatusCode, pub page_name: String, pub mimetype: String, pub body: String,
    pub link: Option<String>, pub location: Option<String>,
}
```

Path website di luar daftar M4-D7 dijawab D-4 `STUB S-WWW-12` `Permanen (SPEC.md:74)` (DEV-31). Penyaji berkas S11
mengembalikan `ResponseType::Raw` atau `Download`. Hunk `pipeline.rs` dan `response.rs` sesudah gelombang 1 hanya
lewat `--patch` (plan bagian 9).

## 6. Multipart, controller File, dan Comment lampiran (S10) [HEAD]

Signature final S10 (handoff-s10.md "Antarmuka nyata"), dicocokkan G2 pada HEAD `9ef1c19`. Beda dari usulan S1:
tidak ada `MultipartLimits` (batas `max_content_length` ditegakkan di jalur request, parser hanya menghitung part),
`field` dan nama field teks `Option<String>` (part tanpa `name` = key `None` Werkzeug), dan `save_file` ada di
`file/ops.rs`, bukan `file/mod.rs`.

```rust
// crates/karat-http/src/multipart.rs — parser gaya werkzeug.formparser, tanpa crate (M4-D9)
pub const MAX_FORM_PARTS: usize = 1000;          // werkzeug max_form_parts -> 413
pub struct FilePart { pub field: Option<String>, pub filename: String, pub content_type: Option<String>,
    pub bytes: Bytes }
pub struct FormData { pub fields: Vec<(Option<String>, String)>, pub files: Vec<FilePart> }   // urutan kiriman
impl FormData { pub fn file(&self, name: &str) -> Option<&FilePart>; }
pub enum MultipartError { TooManyParts }          // 413; ValueError Werkzeug (silent=True) -> FormData kosong
pub fn parse(params: &[(String, String)], body: &Bytes, max_parts: usize) -> Result<FormData, MultipartError>;
pub fn parse_options_header(value: &str) -> (String, Vec<(String, String)>);

// crates/karat-http/src/form.rs
pub struct RequestFiles(pub Vec<FilePart>);       // `request.files`, di `ctx.ext`
pub struct FormNoneKey;                           // penanda part multipart tanpa `name`
pub fn make_form_dict_with_files(content_type: Option<&str>, query: &str, body: &Bytes)
    -> Result<ParsedForm, FormError>;
/// `**frappe.form_dict`: TypeError "keywords must be strings" bila ada key None (execute_cmd, call_whitelisted,
/// REST v1 execute_doc_method, v2 doc_method).
pub fn splat_form_dict(ctx: &Ctx) -> Result<(), FrappeError>;
```

```rust
// crates/karat-doc/src/file/ — controller File `Ported` kecuali rename (SPEC.md:410, M4-D18; rename M7 S-DOC-12)
pub struct FileController;                        // file/mod.rs; FileFlags di `DocState.flags.file`
pub enum FileContent { Bytes(Vec<u8>), Text(String) }        // file/content.rs; `content: bytes | str | None`
#[derive(Debug, Clone, Copy, Default)]
pub struct SaveFileOpts { pub decode: bool, pub ignore_existing_file_check: bool, pub overwrite: bool }
/// file/ops.rs: `File.save_file` (895-975).
pub async fn save_file(ctx: &mut Ctx, st: &mut DocState, content: Option<FileContent>, opts: SaveFileOpts)
    -> FrappeResult<()>;
pub async fn get_max_file_size(ctx: &mut Ctx) -> FrappeResult<i64>;
/// `handler.py:check_write_permission` (doctype/name None atau kosong = lolos).
pub async fn check_write_permission(ctx: &mut Ctx, doctype: Option<&str>, name: Option<&str>) -> FrappeResult<()>;
pub async fn validate_protected_file(ctx: &mut Ctx, doc: &Document) -> FrappeResult<()>;
/// `file/utils.py:setup_folder_path`; folder (rename_doc) = D-4 S-DOC-12 (M7).
pub async fn setup_folder_path(ctx: &mut Ctx, filename: &Value, new_parent: &str) -> FrappeResult<()>;
// file/attach.rs
pub async fn attach_files_to_document(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()>;
pub async fn remove_all(ctx: &mut Ctx, doctype: &str, name: &Value, delete_permanently: bool) -> FrappeResult<()>;
pub async fn extract_images_from_html(ctx: &mut Ctx, content: &str, attach_to: (&Value, &Value), is_private: bool)
    -> FrappeResult<Option<String>>;
// file/perm.rs: hook `file.py:has_permission` (pendaftaran ke `karat_sdk::perm_hooks` milik S11)
pub async fn has_permission(ctx: &mut Ctx, doc: &Document, ptype: &str, user: Option<&str>) -> FrappeResult<bool>;
// file/zip.rs
pub async fn unzip(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<Vec<DocState>>;
pub async fn zip_files(ctx: &mut Ctx, files: &[Json]) -> FrappeResult<Vec<u8>>;

// crates/karat-doc/src/lifecycle.rs
/// `Document.insert(ignore_if_duplicate=)`; `insert` = `insert_with(.., false)`.
pub async fn insert_with(ctx: &mut Ctx, st: &mut DocState, ignore_if_duplicate: bool) -> FrappeResult<()>;

// crates/karat-doc/src/comment.rs — perluasan controller Comment sempit (M4-D18)
pub enum AttachmentComment { Attachment, AttachmentRemoved }
/// `file.py:File.add_comment_in_reference_doc` -> `Document.add_comment`; `docinfo_update` (`add` lalu `update`)
/// terbit ke room dokumen setelah commit.
pub async fn add_attachment_comment(ctx: &mut Ctx, attached_to_doctype: &str, attached_to_name: &str,
    kind: AttachmentComment, text: &str) -> FrappeResult<()>;
```

Insert File dari Rust: `DocState::from_values(ctx, "File", values)`, isi `st.flags.file.content =
Some(FileContent::Bytes(..))` (atau `Text` + `decode`), lalu `karat_doc::lifecycle::save`. `SiteFiles::of(ctx)`
(`file/store.rs`) butuh `karat_http::ServerPaths` di `ctx.ext`. Handler HTTP ada di
`crates/karat-desk/src/file_api.rs` (`upload_file`, `core.api.file.*`, `client.attach_file`,
`desk.form.utils.remove_attach`, `get_file_picker_settings`; `register(reg)`).

## 7. Docinfo dan viewers (S13) [HEAD]

```rust
// crates/karat-desk/src/form/docinfo.rs
/// `frappe/desk/form/load.py:get_docinfo(doc)` -> nilai `frappe.response["docinfo"]`.
pub async fn get_docinfo(ctx: &mut Ctx, doc: &Document, meta: &DocMeta) -> FrappeResult<Json>;
/// `load.py:add_comments(doc, docinfo)` (141-175): Comment tipe non-`Comment` dibagi ke `share_logs`,
/// `assignment_logs`, `attachment_logs`, `info_logs`, `like_logs`, `workflow_logs`. Tipe `Comment` tetap D-4.
pub async fn add_comments(ctx: &mut Ctx, doc: &Document, docinfo: &mut Map<String, Json>) -> FrappeResult<()>;
/// `comment.py:get_document_comments(dt, dn, fields)` untuk session user.
pub async fn get_document_comments(ctx: &mut Ctx, reference_doctype: &str, reference_name: &str)
    -> FrappeResult<Vec<karat_db::Row>>;
pub fn log_key(comment_type: &str) -> Option<&'static str>;
pub fn register(reg: &mut Registry);              // method whitelisted frappe.desk.form.load.get_docinfo

// crates/karat-desk/src/form/viewers.rs
pub async fn get_user_info_for_viewers(ctx: &mut Ctx, users: &Json) -> FrappeResult<Map<String, Json>>;
pub fn register(reg: &mut Registry);              // frappe.desk.form.load.get_user_info_for_viewers

// crates/karat-desk/src/reportview.rs (S8 W4, `100a1fd`, M4-D11)
/// `add_user_info(user, user_info)` untuk satu user; dipakai ulang `get_user_info_for_viewers`.
pub(crate) async fn add_user_info(ctx: &mut Ctx, user: &str, user_info: &mut Map<String, Json>) -> FrappeResult<()>;

// crates/karat-perm/src/hooks/comment.rs (submodul `comment` di SUBMODULES)
pub const MAX_COMMENT_CHAIN_DEPTH: usize = 10;
pub async fn comment_allows(ctx: &mut Ctx, doc: &Document, ptype: &str, user: &str) -> FrappeResult<bool>;
pub fn comment_condition(readable: &[String]) -> PermCond;
pub fn has_permission_hook(path: &str) -> Option<HasPermissionHook>;
pub fn query_conditions_hook(path: &str) -> Option<QueryConditionHook>;
```

## 8. Shadow method `Document` (S1, K32 L1a-3) [HEAD]

```rust
// crates/karat-doc/src/shadow.rs
/// `frappe/utils/response.py:json_handler` atas Document hasil REST v1 create/update: key klien `__json__` yang
/// menutupi `Document.__json__` -> `FrappeError::uncaught(TypeError, "'<tipe>' object is not callable")` (500 HTML,
/// pipeline me-rollback), kecuali user bukan Administrator dengan batasan baca field-level (salinan tanpa key).
pub async fn json_handler(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()>;
```

Satu-satunya pemanggil adalah `karat_desk::client_write::copy_read_dict` untuk respons v1 (`AsDict { no_nulls: true }`)
sebelum `as_dict`.

## 9. Harness difftest gelombang 1 [HEAD]

```rust
// crates/karat-difftest/src/fsrestore.rs (S2, H3)
pub enum FsSide { Local, OracleCompose { project: String } }
pub struct FsReset { pub files: usize, pub members: usize }
/// Kosongkan `public/files` dan `private/files` site, lalu ekstrak `tar` (bila ada).
pub fn reset_files(side: &FsSide, site_dir: &Path, tar: Option<&Path>) -> Result<FsReset, String>;
pub fn manifest(side: &FsSide, site_dir: &Path) -> Result<String, String>;   // format sha256sum
pub fn check_tar(tar: &Path) -> Result<usize, String>;

// crates/karat-difftest/src/scenario.rs (S3): skema skenario M4
pub struct Step { /* M3 ..., */ pub realtime: Option<RealtimeStep>, pub fs_check: Vec<FsCheck>, }
pub struct Request { /* M3 ..., */ pub multipart: Option<Multipart> }
pub struct RealtimeStep {
    pub as_user: Option<String>,               // YAML `as`; kosong = user skenario, `Guest` = tanpa sesi
    pub subscribe: Vec<Vec<Value>>,            // [[event, arg...], ...] setelah CONNECT
    pub expect_events: Vec<String>,
    pub matches: Vec<String>,                  // YAML `match`
    pub within_ms: Option<u64>,                // bawaan DEFAULT_REALTIME_MS 2_000, maks MAX_REALTIME_MS 15_000
    pub require: Vec<String>,                  // aditif G1-fix: wajib tiba di setiap sisi
    pub expect_none: bool,                     // aditif G1-fix: langkah negatif, within_ms >= DEFAULT_QUIET_MS
    pub forbid: Vec<String>,                   // aditif G3-fix-h (K-G3-7): tidak boleh tiba; wajib bersama require
}
pub struct FsCheck { pub path: String, pub sha256: Option<String>, pub absent: bool }
pub struct Multipart { pub fields: IndexMap<String, Value>, pub files: Vec<MultipartFile>, pub fields_first: bool }
pub struct MultipartFile {
    pub field: String, pub filename: String,
    pub content: Option<String>, pub content_hex: Option<String>, pub content_type: Option<String>,
}

// crates/karat-difftest/src/sio.rs (S4, H4)
pub async fn run_step(step: &RealtimeStep, ctx: &SideCtx) -> StepResult;
// runner.rs: pub struct SideCtx { .. }; pub type StepResult = Result<RealtimeOutput, String>;
```

Opsi CLI dan env:

- `--karat-log FILE` (env `DIFFTEST_KARAT_LOG`, S3 H5): baris `Karat M1:` diatribusikan ke langkah. Untuk skenario
  bergerbang hasilnya `GAGAL D4-LOG` bila `--milestone` ≥ M4, selain itu hanya dicetak (M4-D3).
- `KARAT_STUB_REPORT=1` (S14, `27a3979`): aturan 7–9 `stub_registry` hanya dicetak bila `KARAT_MILESTONE` < M4.
- `--only-exact NAMA` (G2-fix `a5a61b9`): nama skenario utuh; nama yang tidak ada menggagalkan run. `--only` tetap
  substring.
- Validasi skema (G3, K-G2-12): langkah `realtime` tanpa `require`/`expect_none` ditolak, dan `expect_none` wajib
  `within_ms` ≥ `sio::DEFAULT_QUIET_MS` (`scenario.rs:validate_realtime`).
- `forbid` (G3-fix-h, K-G3-7; `scenario.rs:validate_realtime_forbid`): wajib bersama `require`, tidak bersama
  `expect_none`, himpunan bagian `expect_events`, tidak beririsan dengan `require`, `within_ms` ≥ 500; langkah
  ber-`forbid` tidak berhenti dini di `sio.rs:observe`, dan `check_arrivals` menggagalkan sisi dengan "realtime forbid:
  event terlarang [...]".

## 10. Registri stub: `crates/karat-cli/tests/stub_registry.rs` [HEAD]

- Kolom dibaca dari header berdasarkan nama (`ID`, `Lokasi kode`, `Kelas`, `Dihapus di`; bootstrap ORCH `fd85af8`).
- `Kelas` ∈ {`D-4`, `diam`, `D-4+diam`}.
- Aturan 5 (S1, `e796b3b`): "Dihapus di" memuat token `M<n>`, "Saat app", atau tepat `Permanen (SPEC.md:<n>)` dengan
  n ∈ {73, 74, 460} (E-21). Setiap kata `Permanen` berbatas kata wajib berbentuk itu. Baris permanen tanpa token
  milestone tidak pernah tertahan aturan 6.
- Aturan 7–9 dan `KARAT_STUB_REPORT` milik S14 (gelombang 3, `27a3979`): `SPEC_SAH`, `check_jangkar`, `check_kelas`,
  `check_dinilai`, `parse_adr`, `mode_e15`. Aturan 7 juga memeriksa setiap ID tabel ADR 0003 ada di registri atau
  bertanda "baris dihapus" (review G2 A-3). Aturan 8 memakai `Row.kelas` (`enum Kelas`). Uji `todo_registry.rs`
  (M4-D23 a) menolak penanda TODO tanpa nomor issue.

## 11. Antarmuka gelombang 1 lain yang dipakai gelombang 2 [HEAD]

Ditambahkan ORCH sesudah G1 dari handoff-wave1.md bagian 5, dicocokkan dengan HEAD `fc76cd4`. Bentuk ringkas (argumen
generik dan `where` disingkat); sumber kebenaran tetap kode.

### 11.1 Hook izin Desk (S5a): `karat_perm::hooks::desk`

Dipakai S5b (widget Number Card, Dashboard Chart, Dashboard Settings) dan S13 (hook Comment
`get_doctypes_with_read`).

```rust
// crates/karat-perm/src/hooks/desk.rs
pub const WORKSPACE_MANAGER: &str = "Workspace Manager";
pub async fn is_workspace_manager(ctx: &mut Ctx, user: &str) -> FrappeResult<bool>;
pub async fn blocked_modules(ctx: &mut Ctx, user: &str) -> FrappeResult<Vec<String>>;
pub struct AppModule { pub module_name: String, pub app: String }
pub async fn modules_from_all_apps(ctx: &mut Ctx) -> FrappeResult<Vec<AppModule>>;
pub async fn modules_from_all_apps_for_user(ctx: &mut Ctx, user: &str) -> FrappeResult<Vec<AppModule>>;
/// `permissions.py:get_doctypes_with_read` / `get_cached_doctypes_with_read` (`@request_cache`).
pub async fn doctypes_with_read(ctx: &mut Ctx, user: &str) -> FrappeResult<Vec<String>>;
pub async fn cached_doctypes_with_read(ctx: &mut Ctx, user: &str) -> FrappeResult<Arc<Vec<String>>>;
pub enum PageOrReport { Page, Report }
pub async fn user_pages_or_reports(ctx: &mut Ctx, parent: PageOrReport, user: &str)
    -> FrappeResult<IndexMap<String, Map<String, Json>>>;
pub async fn allowed_report_names(ctx: &mut Ctx, user: &str) -> FrappeResult<Vec<String>>;
pub async fn cached_allowed_report_names(ctx: &mut Ctx, user: &str) -> FrappeResult<Arc<Vec<String>>>;
// Kondisi PQC widget (pypika/string tangan upstream; dipakai hook dan widget S5b)
pub fn number_card_condition(reports: &[String], doctypes: &[String], modules: &[String]) -> PermCond;
pub fn dashboard_chart_condition(doctypes: &[String], reports: &[String], modules: &[String]) -> PermCond;
pub fn dashboard_condition(modules: &[String]) -> PermCond;
pub fn dashboard_settings_condition(user: &str) -> PermCond;
pub fn is_permission_error(err: &FrappeError) -> bool;
```

### 11.2 Navigasi (S5a, S6a): `karat_desk::nav`

Dipakai S5b (`desktop_page`, `allowed_dashboards`) dan S6b (boot, layer, dock, shell). Berkas `keys.rs`, `shells.rs`,
dan `sidebar.rs` milik S6b sejak gelombang 2; baris di bawah adalah titik awalnya.

```rust
// nav/desk_views.rs
pub struct AllowedDashboard { pub name: String, pub module: Option<String> }
impl DeskViews {
    pub async fn build_entities(ctx: &mut Ctx, nav: &mut NavCtx) -> FrappeResult<Self>;
    pub fn add_to_boot(&self, boot: &mut Map<String, Json>);
}
pub async fn allowed_dashboards(ctx: &mut Ctx) -> FrappeResult<Vec<AllowedDashboard>>;
// nav/workspaces.rs
pub async fn get_workspaces(ctx: &mut Ctx, nav: &mut NavCtx) -> FrappeResult<Workspaces>;
pub async fn is_module_visible(ctx: &mut Ctx, module: Option<&str>) -> FrappeResult<bool>;
// nav/desktop_page.rs (`frappe.desk.desktop.get_desktop_page`)
pub async fn desktop_page(ctx: &mut Ctx, page: &Json) -> FrappeResult<Json>;
// nav/desktop_icons.rs
pub async fn get_desktop_page(ctx: &mut Ctx) -> FrappeResult<String>;
pub async fn is_desktop_icons_page(ctx: &mut Ctx) -> FrappeResult<bool>;
pub async fn get_desktop_icons(ctx: &mut Ctx, nav: &mut NavCtx, bootinfo: Option<&Map<String, Json>>)
    -> FrappeResult<Vec<Map<String, Json>>>;
pub fn sidebar_for_module<'a>(payload: &'a Map<String, Json>, module: Option<&str>) -> Option<&'a Json>;
pub enum AppPermission { Allowed(bool), Unported(String) }   // Unported: D-4 S-DESK-05 (e), keputusan S14 (K-G1-6)
// nav/keys.rs (pub type Item = Map<String, Json>; pub type HiddenMap = IndexMap<String, bool>)
pub fn item_key(item: &Item) -> String;
pub fn unlinked_key(item: &Item) -> String;
pub fn resolve_layers<K, A>(base: &[Item], layers: &[Vec<Item>], key: K, apply_row: A, keep_unnamed: bool)
    -> (Vec<Item>, HiddenMap);   // K: Fn(&Item) -> String, A: FnMut(&Item, Option<&Item>) -> Option<Item>
pub fn apply_layer<K, A>(items: Vec<Item>, rows: &[Item], hidden: &mut HiddenMap, key: &K, apply_row: &mut A,
    keep_unnamed: bool) -> Vec<Item>;
// nav/shells.rs (pub type Routable = IndexMap<&'static str, IndexMap<String, Option<String>>>)
impl ShellIndex {
    pub fn new(module_sidebars: &Map<String, Json>, code_only_module_heirs: &IndexMap<String, Vec<String>>) -> Self;
    pub fn resolve(&self, kind: &str, entity: &str, module: Option<&str>) -> Option<String>;
}
pub fn home_shell(module_sidebars: &Map<String, Json>, canonical: &IndexMap<String, IndexMap<String, String>>,
    workspace_shells: &IndexMap<String, String>, default_workspace: Option<&str>) -> Option<String>;
pub fn build_canonical_shells(module_sidebars: &Map<String, Json>, entity_module: &Map<String, Json>,
    routable: &Routable, code_only_module_heirs: &IndexMap<String, Vec<String>>, default_workspace: Option<&str>,
    app_of_module: impl Fn(Option<&str>) -> Option<String>) -> (IndexMap<String, IndexMap<String, String>>, Option<String>);
pub async fn canonical_shells(ctx: &mut Ctx, nav: &mut NavCtx, module_sidebars: &Map<String, Json>,
    entity_module: &Map<String, Json>, code_only_module_heirs: &IndexMap<String, Vec<String>>,
    default_workspace: Option<&str>) -> FrappeResult<(IndexMap<String, IndexMap<String, String>>, Option<String>)>;
pub async fn routable_entities(ctx: &mut Ctx, nav: &mut NavCtx) -> FrappeResult<Routable>;
// nav/sidebar.rs
pub async fn get_module_sidebars(ctx: &mut Ctx, nav: &mut NavCtx) -> FrappeResult<Map<String, Json>>;
pub async fn build_entity_module_map(ctx: &mut Ctx, module_sidebars: &Map<String, Json>)
    -> FrappeResult<Map<String, Json>>;
pub fn entity_module(module_sidebars: &Map<String, Json>, installed_apps: &[String]) -> Map<String, Json>;
pub async fn code_only_module_heirs(ctx: &mut Ctx) -> FrappeResult<IndexMap<String, Vec<String>>>;
pub async fn layer_names_for(ctx: &mut Ctx, user: &str, modules: &[String], shells: &IndexMap<String, String>)
    -> FrappeResult<IndexMap<String, Vec<String>>>;
impl SidebarContext {
    pub async fn for_modules(ctx: &mut Ctx, nav: &mut NavCtx, modules: &[String]) -> FrappeResult<Self>;
}   // cabang `// STUB S-BOOT-07` (layer) diganti `nav/layers.rs` S6b N4
pub async fn visible(ctx: &mut Ctx, nav: &mut NavCtx, types: &IndexMap<String, ItemType>, rows: &[Item])
    -> FrappeResult<Vec<bool>>;
```

### 11.3 Website dan boot (S7)

Dipakai S6b (boot `/desk`) dan S8 (`query` tak valid: HTML 404 lewat `respond_as_web_page`, bagian 5).

```rust
// crates/karat-desk/src/www/mod.rs
/// `website/serve.py:get_response(path, http_status_code)`; exception ke `handle_exception` (D-4 tetap 501).
pub async fn get_response(ctx: &mut Ctx, path: &str, http_status_code: Option<u16>) -> FrappeResult<Page>;
pub async fn handle_exception(ctx: &mut Ctx, err: FrappeError, endpoint: &str) -> FrappeResult<Page>;
// crates/karat-desk/src/www/desk.rs: boot `/desk`; galat menjadi `SessionBootFailed` (500)
pub async fn session_boot(ctx: &mut Ctx) -> FrappeResult<Json>;
// crates/karat-desk/src/www/settings.rs: `website/utils.py:get_boot_data`
pub async fn get_boot_data(ctx: &mut Ctx, _hooks: &Hooks, manifest: &AssetManifest) -> FrappeResult<Json>;
// crates/karat-http/src/response.rs (tambahan bagian 5)
pub enum PageRequest {
    Route { route: String, http_status_code: Option<u16> },
    Error { http_status_code: u16, title: String, message: String, traceback: String },
}
pub fn take_page_request(ctx: &mut Ctx) -> Option<PageRequest>;
pub fn not_implemented_page(err: &FrappeError) -> Response;
pub struct WebLocal { /* message_title, message, message_success, no_cache, context, path */ }
pub fn update_web_local(ctx: &mut Ctx, f: impl FnOnce(&mut WebLocal));
pub fn web_local(ctx: &Ctx) -> Option<&WebLocal>;
// crates/karat-auth/src/login.rs
pub async fn web_logout(ctx: &mut Ctx) -> FrappeResult<()>;
pub fn send_login_link(ctx: &mut Ctx) -> FrappeError;     // POST: D-4 S-AUTH-15 (M4-D7)
pub async fn sessions_clear(ctx: &mut Ctx) -> FrappeResult<()>;
pub fn register_web_methods(reg: &mut Registry);
```

Bukan antarmuka lintas tahap (privat, `async fn`): `karat_http::pipeline::{handle_exception, html_error_page}` dan
`karat_desk::www::resolve`. handoff-wave1.md bagian 5 menyebutnya sebagai antarmuka S7. Pemanggil di luar modulnya
memakai `get_response`/`handle_exception` `www` di atas dan `respond_as_web_page` (bagian 5). Boot Desk sendiri
(`karat_desk::boot`, `get_bootinfo` privat, `sessions_get` publik) milik S6b sejak gelombang 2.

### 11.4 Harness (S2, S3, S4)

Dipakai semua tahap gelombang 2 dan G1-fix (K-G1-4, K-G1-5).

```rust
// crates/karat-difftest/src/fsrestore.rs (S2)
pub fn oracle_lock_path() -> PathBuf;          // /tmp/karat-oracle.lock bawaan
pub fn inside_oracle_window() -> bool;
// crates/karat-difftest/src/multipart.rs (S3, H1)
pub fn build(m: &Multipart, vars: &Vars) -> Result<Encoded, MultipartError>;
pub fn encode(parts: &[Part]) -> Encoded;
pub fn boundary_for(parts: &[Part]) -> String;
pub fn escape_name(s: &str) -> String;
// crates/karat-difftest/src/sio.rs (S4, H4)
pub async fn run_step_with(step: &RealtimeStep, ctx: &SideCtx, pacing: Pacing) -> StepResult;
impl Pacing { pub fn from_env() -> Self; }     // subscribe_gap, quiet, connect_timeout
impl Socket {
    pub async fn connect(target: &Target, ns: &str, creds: Creds, timeout: Duration, connect_timeout: Duration)
        -> Result<Self, SioError>;
    pub async fn emit(&self, args: &[Value]) -> Result<(), SioError>;
    pub fn events(&self) -> Vec<Received>;
    pub async fn close(self);
}
// crates/karat-difftest/src/runner.rs
pub struct SideCtx { pub target: Target, pub socket_cookie: Option<String>, pub trigger: HttpRequest,
    pub timeout: Duration }
```

Skrip dan E2E (bukan Rust):

- `scripts/harness.sh` (S2): `oracle_lock_shared`, `oracle_lock_release`, `oracle_window_begin`, `oracle_window_end`,
  `oracle_window_token`, `inside_oracle_window`, `restore_oracle`, `kill_idle_trx`, `reset_oracle_files`,
  `reset_karat_files`, `files_manifest`, `verify_files`, `check_files_tar`, `flush_karat_redis`.
- `e2e/tests/helpers.ts` (S4): `login`, `loginApi`, `watchErrors`, `recordMethods`, `collectSocketFrames`,
  `parseSocketEvent`, `csrfToken`, `apiAs`, `requireSecondProcess`, `baseUrlFor`, konstanta user `ADMIN`,
  `USER_LIMITED`, `USER_PERM`, `USER_WEBSITE`. Ditambah G1-fix: `logout(page): Promise<number | null>` (POST
  bertoken CSRF, tidak pernah melempar; status selain 200 dicetak ke stderr sejak G2 K-G2-2) dan `apiToken(user)`
  (`call`, `deleteDoc`, `cancelAndDelete`, `dispose`; API key `user_limited`/`user_perm`).

## 12. Antarmuka gelombang 2 yang dipakai gelombang 3 [HEAD]

Ringkasan G2 (HEAD `9ef1c19`) dari bagian "Antarmuka nyata" handoff S5b, S6b, S8, S10, S12, S13, dan G1-fix; signature
lengkap ada di handoff masing-masing dan di bagian 1, 2, 6, dan 7 dokumen ini. Daftar "dipakai oleh" adalah
perkiraan G2 dari plan bagian 9 untuk S9, S11, S14, S15, dan S17.

| Antarmuka (path:fungsi) | Penyedia | Dipakai oleh |
| --- | --- | --- |
| `karat-http/src/bridge.rs:publish_realtime(ctx, RealtimeMsg, PublishMode)` (penerbit Redis `karat-realtime/src/publish.rs:RedisSink`, didaftarkan `karat_realtime::register`) | S12 | S9 (`progress` Now, `list_update` AfterCommit `delete_bulk`), S11 bila perlu |
| `karat-core/src/ctx.rs:Ctx::flush_after_commit` (badan `karat-http/src/after_commit.rs:CommitFlush::flush`, `dedup_realtime`, Job ditunda ke `run_ready`) | S1 titik, S12 badan | S9: sesudah setiap `commit_and_chain` `delete_bulk` (M4-D10) |
| `karat-desk/src/search/translate.rs:Translator::{identity, load, tr, tr_cell}` (`load` bahasa ≠ `en` = D-4 S-DESK-07) | S8 | S9 (label Report Builder/list), sudah dipakai S5b `nav/widgets.rs` |
| `karat-desk/src/reportview.rs`: `get_field_info` dan `add_user_info` (`pub(crate)`); `send_compressed_link_titles`, `get_result_key`, `parse_field` masih privat di modul yang sama (hunk W4) | S8 W4 | S9 (reportview list dan Report Builder; S9 memegang `reportview.rs` sesudah S8, jadi visibilitas boleh dinaikkan di hunk S9) |
| `karat-desk/src/search/link_title.rs`: `get_link_title_field`, `get_link_titles`, `send_link_titles`, `LinkColumn` | S8 | S9 (`_link_titles` list view) |
| `karat-desk/src/search/queries.rs:QUERIES` (registri query whitelisted Rust; tambah baris, jangan cabang baru) | S8 | tahap mana pun yang mem-port query (M5/M6) |
| `karat-desk/src/form/linked_with.rs`: `register`, `MAX_LINKED_DOCUMENTS_LISTED`, `MAX_SYNCHRONOUS_LINKED_DOCS`; `SubmittableDocumentTree` dan fungsi bantu (`cancel_linked_doc`, `publish_progress`, `process_in_dependency_order`, `get_exempted_doctypes`) privat; cabang enqueue `process_linked_docs_in_background` tetap D-4 S-HTTP-02 | S8 | S9 bila aksi massal memakai pembatalan tertaut (menaikkan visibilitas lewat ORCH, file milik S8) |
| `karat-doc/src/file/mime.rs:{guess_type, guess_mimetype, guess_extension, splitext}` | S10 | S11 (`/files`, `/private/files`): pakai modul ini, jangan tabel kedua |
| `karat-doc/src/file/perm.rs:has_permission` (port hook `file.py:has_permission`, belum terdaftar) | S10 | S11: daftarkan ke `karat_sdk::perm_hooks` dan pasang PQC File; sampai itu `GET /api/resource/File`, `frappe.client.get_list("File")`, dan `core.api.file` berbasis `get_list` dijawab D-4 bahkan untuk Administrator |
| `karat-doc/src/file/ops.rs:{validate_private_file_access, get_full_path, full_path_of}`, `file/store.rs:SiteFiles::{of, files_path, abspath, real}` | S10 | S11 (penyajian berkas privat, `SiteFiles::of` butuh `karat_http::ServerPaths` di `ctx.ext`) |
| `karat-http/src/form.rs:splat_form_dict(ctx)` (TypeError "keywords must be strings" di titik `**frappe.form_dict`) dan `karat-http/src/multipart.rs:parse` | S10 | S14 (pipeline): titik panggil baru `**form_dict` wajib memanggil `splat_form_dict` |
| `karat-desk/src/nav/widgets.rs:register` (Number Card `get_result`/`get_percentage_difference`, Dashboard Chart `get`, `create_dashboard_settings`), `karat-doc/src/desk_widgets.rs:{DOCTYPES, register, create_dashboard_settings, update_last_synced_on}` | S5b | S9 bila list/Report Builder menampilkan chart; S17 bila bench menyentuh workspace |
| `karat-desk/src/boot/`: `sessions_get`, `keys.rs:link_settings` (`notification_settings` `pub(super)`, `image_field` privat), `snapshot.rs:{GUARDS, COMPARATOR_KEYS, snapshot, guard_sections, guard_statements(key), guard_fingerprint(ctx, key), recorded}` | S6b | S14 (registri stub boot), S17 (bench `getdoc`/boot) |
| `karat-desk/src/nav/{layers.rs, dock.rs, apps.rs}` (layer sidebar, Dock, `get_app_data`) | S6b | (tidak ada pemakai gelombang 3 yang direncanakan) |
| `karat-doc/src/notification_settings.rs:{create_notification_settings, default_email_notification_types, NotificationSettingsController, register}` | S6b | S15 bila menyentuh controller; uji DB Karat-only |
| `karat-desk/src/form/docinfo.rs:{get_docinfo, add_comments, get_document_comments, log_key}`, `form/viewers.rs:get_user_info_for_viewers`, `karat-perm/src/hooks/comment.rs` | S13 | S9 (`get_list` Comment terfilter PQC Comment), S11 (docinfo `attachment_logs` sesudah berkas privat tersaji) |
| Harness: `karat-difftest/src/normalize.rs:SideNorm::add_hash_evidence`, `dbdiff.rs:full_hash_evidence`, `runner.rs:Options::{counter_refuse, reset_jobs_settle}`, `scenario.rs:RealtimeStep::{require, expect_none}`, `sio.rs:check_arrivals` | G1-fix, G2 | semua tahap gelombang 3 yang menulis skenario |

## 13. Antarmuka gelombang 3 yang dipakai gelombang 4–5 [HEAD]

Ringkasan G3 dari bagian "Antarmuka nyata" handoff S9, S11, S14, S15, S17, dan G2-fix, dicocokkan dengan HEAD
gelombang 3 (nama di kolom pertama ada di kode). Signature lengkap ada di handoff masing-masing. "Dipakai oleh" adalah
perkiraan G3 untuk S16 (integrasi acceptance) dan S18 (penutupan).

| Antarmuka (path:fungsi) | Penyedia | Dipakai oleh |
| --- | --- | --- |
| `karat-desk/src/listview.rs`: `get_list_settings`, `set_list_settings`, `get_group_by_count` (+ `assigned_to_counts`), `get_sidebar_stats`/`get_stats`/`scrub_user_tags` | S9 | S16 (E2E list view) |
| `karat-desk/src/export.rs`: `CsvWriter`, `Quoting`, `Field`, `escape_formula_injection`, `to_csv` (`pub`; penulis `csv.writer` CPython), `export_query`, `export_csv`, `Filters`/`FilterTuple`/`restrict_to_names`, `can_export`, `make_access_log` | S9 | S16; M7 (Excel, S-DESK-03) |
| `karat-desk/src/bulk.rs:submit_cancel_or_update_docs` (W9; < 20 sinkron, 20..500 job sinkron DEV-29, `publish_progress`), `karat-desk/src/delete_items.rs`, `karat-doc/src/delete.rs:delete_bulk_items` (W10) | S9 | S16 (aksi massal E2E) |
| `karat-doc/src/error_log.rs:{register, log_error}` (Error Log `Internal`, K-2, DEV-37) | S9 | pemakai `frappe.log_error` berikutnya (M5 job) |
| `karat-doc/src/report.rs`: `ReportController`, `register`, `make_perm_log(ctx, &DocState)`, `insert_perm_log(ctx, &DocState, fields)`, `PERMISSION_LOG_FIELDS`, `as_json_indent0`, `DOCTYPE`; titik panggil `doc_events.rs:make_perm_log` (G3) | S9 | DocType lain ber-`get_permission_log_options` (M5/M6: Custom DocPerm, User Permission, Has Role) memakai `insert_perm_log` |
| `karat-desk/src/reportview.rs`: `save_report`, `delete_report`, `validate_group_by_args`, `validate_group_by_field`; `guard_virtual`, `get_form_params`, `parse_field` `pub(crate)` | S9 | S16 (Report Builder E2E) |
| `karat-perm/src/hooks/contact.rs`: `has_permission_hook`, `query_conditions_hook`, `split_links`, `link_condition` | S9 | — |
| `karat-http/src/files.rs`: `PRIVATE_FILES_PREFIX`, `FORBIDDEN_DESCRIPTION`, `PRIVATE_CACHE_CONTROL`, `FORCE_DOWNLOAD_EXTENSIONS`, `HttpException`, `forbidden(desc)`, `AccelRedirect { uri, serve }`, `send_private_file(private_path, path, filename, mimetype, serve)`, `accel_redirect(site_dir, method, req_headers, res)`, `parse_unsafe_uri`, `splitext_ext`; `pipeline.rs:run` (rute `WebMatch::Prefix("/private/files/")`) dan `respond` (lapisan X-Accel hanya untuk respons ber-penanda) | S11 | S16 (E2E lampiran privat); DEV-42 |
| `karat-perm/src/hooks/file.rs`: `FILE_HAS_PERMISSION`, `PORTED_QUERY`, `query_conditions_hook`, `split_readable(ctx, user) -> ReadableSplit`, `desk_user_condition(ctx, user) -> Condition`, `user_permission_field_conditions` | S11 | — |
| `karat-desk/src/file_read.rs:register` (hook izin File ke `karat_sdk::perm_hooks`, `/private/files/`, `frappe.handler.download_file` + alias, `frappe.core.api.file.{get_attached_images, get_files_in_folder, get_files_by_search_text}`); privat `find_file_by_url` (`Found::exact`, DEV-42), `make_access_log`, `download_private_file` | S11 | S16 |
| `scripts/gen-mimetypes.sh [--check]` (tahap `rust` CI sejak G3, K-W3-7) | S11 | naik tag upstream |
| `karat-http/src/pipeline.rs`: `max_content_length(ctx)` (`upload_file`: `get_max_file_size`), `before_request(ctx)` (D-4 `monitor`, `rate_limit`, `enable_frappe_logger`, `read_from_replica`, lalu hook CORS), `log_api_request(ctx)` | S14 | S16; M5 (rate limit FR-AUTH-7) |
| `karat-http/src/cors.rs`: `AllowCors`, `set_cors_for_privileged_requests(ctx)`, `set_cors_headers(ctx, res)` | S14 | — |
| `karat-perm/src/hooks/misc.rs` (Notification Settings, Event: `has_permission_hook`, `query_conditions_hook`) | S14 | — |
| `karat-desk/src/www/env.rs`: `web_block`, `modify_header_footer_items` (titik panggil `www/settings.rs:header_footer_items`, G3), `mod soup::extract_script_and_style_tags`; `misc/session_defaults.rs:field` | S14 | S18 (laporan U4a) |
| `karat-db/src/singles.rs:get` (transaksi `Tx::has_writes` membaca Single tanpa L1, M4-D17) | S15 | semua jalur tulis Single |
| `karat-doc/src/validators.rs:EmailFrames::{RunDocMethod, RunDocMethodV2}` (titik panggil `karat-desk/src/handler.rs`, G3) | S15 | — |
| `karat-auth/src/user.rs`: `get_user_info_cached(ctx, name)` (B7; titik panggil `login.rs:login_manager` sejak G3), `clear_user_info_cache(cache, name)` (wajib dipanggil controller User M5 sesudah commit/rollback) | S17 | M5 (controller User) |
| `karat-meta/src/cache.rs:FormEntry::{Shared, Full}` (crate-internal), `FormMeta::from_shared`/`shared_assets` `pub(crate)`; `karat-perm/src/rights.rs:doctype_ptype_map` (L1), `hooks/mod.rs:permission_query_scripts` (L1, B9); `karat-db/src/decode.rs:Table::into_dicts`, `query/exec.rs:QueryOutput::into_json` (B11) | S17 | S18 (bench resmi) |
| `scripts/bench.sh`, `scripts/bench_summary.py`, `make bench` | S17 | G3 (bench ulang), S18 (angka Gate 2) |
| API aditif G2-fix: `karat_http::tasks::blocking`, `karat_db::cache::RedisBackend::set_nx` (metode inheren, trait `CacheBackend` tidak berubah), `ExcType::{DecompressionBombError, UnidentifiedImageError}`; `karat-desk/src/boot/custom_icon.rs:{to_symbol, depth_reaches, expat_namespace_error}` (`MAX_DEPTH` 990); `karat-desk/src/nav/workspaces.rs:module_placement` (`ModuleAppMemo`) | G2-fix | — |
| `karat-doc/src/ops.rs:get_doc_for_update` (Single: nama str/int yang diminta dipertahankan, review G2 B-2, G3); `karat-doc/src/doc_events.rs:clear_doctype_notifications` (Error Log di-port, G3) | G3 | — |

## 14. Antarmuka gelombang 4 yang dipakai gelombang 5 [HEAD]

Ringkasan G4 dari bagian "Antarmuka nyata" handoff S16, G3-fix, G3-fix-h, dan B12, dicocokkan dengan HEAD gelombang 4
(grep nama di kode). Semuanya aditif atau internal; tidak ada signature terkunci di bagian 1–10 yang berubah. "Dipakai
oleh" adalah perkiraan G4 untuk S18 (penutupan) dan M5/M7.

| Antarmuka (path:fungsi) | Penyedia | Dipakai oleh |
| --- | --- | --- |
| `crates/karat-cli/tests/oracle_methods.rs`: `registry()` (meniru `main.rs:registry`; `registri_sama_dengan_karat_serve` menjaga urutan `REGISTER`), `registered(reg, method)`, `audit(...)`; data `e2e/tests/data/oracle-methods.json` (29 method sejak G4) dan `oracle-methods-anchored.tsv` (kolom `method`, `jenis` `spec`/`u4b`/`g12-port`, `jangkar`, `FR`, `catatan`; kosong) | S16 (data G4) | S18 (tahap `rust` CI; bila `main.rs` menambah crate, `REGISTER` diperbarui) |
| `e2e/tests/desk-user-limited.spec.ts`: `RESTORED_RUN` (`TARGET=karat` atau `CI=1`) mengatur tes i (workspace System ber-chart, M4-D4 b); spec `www-*` memanggil `helpers.ts:recordMethods` | S16 | S18 (CI bawaan M4) |
| `karat_doc::file::pdf::pdf_contains_js(&[u8]) -> FrappeResult<bool>` (dulu `bool`; `LimitReachedError` 500, filter tak dikenal fail-closed); `file/ops.rs:{check_content, write_file}` privat dan kini `async` (pemindaian lewat `karat_http::tasks::blocking`) | G3-fix | M7 (pemindai per objek, handoff-g3fix.md isu 2) |
| `karat_core::ExcType::{PyPdfError, LimitReachedError}` (modul `pypdf.errors`) | G3-fix | — |
| `karat_core::cache::EpochMap::len(&CacheEpochs)`; `karat_meta::cache::MetaCache::set_form(&self, epochs, stamp, form)` `pub(crate)` tanpa parameter doctype (kunci `form.meta.name`, review G3 D-1) | G3-fix | — |
| `karat_http::nginx::{CLIENT_MAX_BODY_SIZE, too_large()}` (413 nginx, K-G3-8); `karat_http::static_files::serve_typed` (multipart/byteranges per bagian, review G3 B-1) | G3-fix | — |
| `karat-doc/src/error_log.rs:{sanitized_dict, metadata}` privat (review G3 A-2, DEV-37); `karat-desk/src/www/env.rs` `mod soup` (`decode`, `find_all`, `tag_string` iteratif, review G3 C-1) | G3-fix | — |
| `karat-doc/src/file/image.rs:pil_mode_not_jpeg_writable` privat (review G3 B-5, G4) | G4 | — |
| Harness G4 (temuan gladi resik): `sio.rs:{CONNECT_TRANSIENT_ATTEMPTS, transient_connect_rejection}` (CONNECT yang ditolak "TypeError: fetch failed" diulang di `run_step_with`), `dbdiff.rs:full_timed_digit_evidence` (+ privat `timed_digit_names`, `creation_ds`) dan `normalize.rs:SideNorm::add_timed_digit_evidence` (bukti nama hash seluruhnya angka di dbdiff penuh; `full_hash_evidence` dan `add_hash_evidence` tidak berubah), `normalize.rs:{name_ts_prefix, TS_PREFIX_PERIOD}` `pub(crate)`, privat `is_deleted_file_row` dan `fid_values` (nama File di `deleted_name` Deleted Document dan `?fid=` teks); aturan dbdiff `tabError Log` (DEV-37) di `scenarios/write/dbdiff.yaml` | G4 | setiap gerbang dan CI |
| Harness: `scenario.rs:RealtimeStep.forbid` (bagian 9), `runner.rs` `Side.sessions`/`logout_session` (teardown semua `sid`, review G3 E-1), `guard.rs:{KIND_SEED, SEED_DOCS, SEED_DOCS_PATH, SEED_EXTRA_TABLES, SeedList, is_seed_table, read_seed_digests, read_seed_list}`, CLI `karat-difftest seed-docs [--db URL] [--check]` | G3-fix-h | setiap tahap yang menulis skenario; regenerasi `seed-docs.txt` bila fixture/snapshot berubah |
| Skrip: `scripts/ci.sh` `start_group`, `wait_group`, `group_alive`, `kill_groups`, `install_traps`, `pair_of`, `pair_stage`, `prepare_pair <tahap>` (urutan `full`: oracle, rust ‖ e2e-oracle, audit, difftest ‖ e2e-karat; `CI_SERIAL=1` serial); `scripts/e2e-karat.sh` `h9_two_process_selected`, `h9_scan`; `e2e/tests/global-setup.ts` `seedDocs`, `seedDigests` | G3-fix-h | S18 (`ci.sh` bawaan M4) |
| Profil T6: tidak ada antarmuka baru (`authz.rs:{validate_auth, validate_api_key_secret}`, `crypto.rs:get_decrypted_password`, `session.rs:{after_response_update, write_detached}` tidak berubah) | B12 | S18 (bench resmi, E-20) |

## 15. Antarmuka G4-fix yang dipakai S18b dan M5 [HEAD]

Ringkasan dari [handoff-g4fix.md](handoff-g4fix.md) (review G4, K-G4-1). Semuanya aditif atau internal; signature
terkunci bagian 1–10 tidak berubah.

| Antarmuka (path:fungsi) | Penyedia | Dipakai oleh |
| --- | --- | --- |
| `karat_doc::controller::DocController::methods()` kini dipakai: `karat_doc::ops::run_method_on` menjalankan method whitelisted controller yang di-port (pertama: `karat_doc::file::METHODS` = `optimize_file` -> `karat_doc::file::ops::optimize_file`); kwargs tak dikenal `TypeError "<Kelas>.<m>() got an unexpected keyword argument"` | G4-fix (A-1) | M5/M6 (port method controller lain) |
| `karat_desk::rest::DocAttr::{WhitelistedIn { module }, NotWhitelistedIn { module, name }}`; `rest/mod.rs:controller_attr` membaca atribut kelas controller dari manifest controller inti untuk DocType di `CONTROLLER_ATTRS` (saat ini `File`, penentu nilai `file_value_attr`); DocType `Ported` lain tetap D-4 S-HTTP-21 (a) | G4-fix (A-1) | M6 (tambah DocType ke `CONTROLLER_ATTRS`) |
| `karat_db::query::exec::mask` (privat) dengan label kolom SQL: aturan nama upstream + kolom sumber (`source_masked`, `result_column`); `run` menyalin `Table.columns` hanya bila ada field ber-mask | G4-fix (DEV-45) | semua jalur mesin query |
| `karat_doc::file::pdf::scan` (privat): `skip_string -> Option<usize>`, `StreamDict::parse_whole`, `StreamDict::is_objstm -> Result<bool, Fail>`, `has_object_header`, `hidden_region`; `pdf_contains_js` tidak berubah | G4-fix (B-1, B-2) | M7 (pemindai per objek dari xref) |
| `karat_difftest::sio::check_forbidden_before_trigger(&RealtimeStep, &[&Received])`: `forbid` sejak ack CONNECT (fase subscribe), dipanggil `sio::observe` sebelum `check_arrivals` | G4-fix (C-1) | harness |
