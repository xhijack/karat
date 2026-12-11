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
  `runner.rs` (S3 H7, di luar bagian 9), sehingga tidak ada signature di dokumen ini yang berubah.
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
    /// Daftarkan penerbit nyata (S12, dipanggil `karat-cli`).
    /// Pendaftaran kedua = `RegistryError::DuplicateRealtimeSink`.
    pub fn realtime_sink(&mut self, sink: Arc<dyn RealtimeSink>) -> &mut Self;
    pub fn get_realtime_sink(&self) -> Option<&Arc<dyn RealtimeSink>>;
}

// crates/karat-http/src/after_commit.rs
#[derive(Debug, Clone, Copy, Default)]
pub struct DiscardSink;                        // STUB S-DOC-09: publish dan emit dibuang (perilaku M3)
pub fn discard_sink() -> Arc<dyn RealtimeSink>;
```

Pembagian kerja:

- S12 menulis implementasi Redis di crate `karat-realtime` dan satu baris registrasi `reg.realtime_sink(..)` di
  `karat-cli/src/main.rs`.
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
/// Flush per commit bawaan: no-op di gelombang 1 (item siap tetap dijalankan `run_ready`). S12 mengisi badannya:
/// item `Realtime` dan `Invalidate` yang siap diterbitkan saat commit itu, `Job` tetap di akhir request (DEV-29).
#[derive(Debug, Clone, Copy, Default)]
pub struct CommitFlush;
pub fn commit_flush() -> Arc<dyn AfterCommitFlush>;
```

Aturan pakai:

- S10 mendaftarkan `ctx.db.after_rollback(AfterRollback::Fs(..))` untuk ketiga cabang `File.on_rollback`.
- Penghapusan berkas `on_trash` adalah job after-commit
  `Job::new("frappe.core.doctype.file.file._delete_file_on_disk", ctx.user.clone(), ..)` di
  `ctx.db.after_commit(AfterCommit::Job(..))` (files.md 5 butir 5, `file.py:on_trash` 319-326 dan
  `_delete_file_on_disk` 709-724). Job itu memeriksa File lain ber-`content_hash` sama sebelum menghapus.
- `AfterCommit::Fs` juga boleh dipakai langsung untuk aksi berkas sinkron setelah commit.
- Badan `CommitFlush` milik S12 (hunk di `karat-http/src/after_commit.rs`). Pemanggilnya milik S9.

## 3. Hook izin per submodul: `karat_perm::hooks` [HEAD]

`crates/karat-perm/src/hooks.rs` dipecah S1 (commit `7627a50`, tanpa perubahan perilaku). Pemanggil hook upstream
(`permissions.py:has_controller_permissions`, `database/query.py:Engine.get_permission_query_conditions`) tetap satu
titik.

```rust
// crates/karat-perm/src/hooks/mod.rs
pub mod core;   // M2/M3: User, Notification Log, Kanban Board, ToDo, Note (S1)
pub mod desk;   // S5a (HEAD)
// pub mod contact;  S9 (W13: Contact, Address)
// pub mod file;     S11 (File: has_permission/PQC, klausa EXISTS per DocType)
// pub mod comment;  S13 (Comment: get_doctypes_with_read)
// pub mod misc;     S14 (Notification Settings, Event; Flow* tetap D-4 Permanen (SPEC.md:73))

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

## 6. Multipart, controller File, dan Comment lampiran (S10) [rencana]

Bentuk usulan dari files.md (bagian 5 dan 7) dan plan S10. S10 meng-commit signature final dalam dua jam pertama.

```rust
// crates/karat-http/src/multipart.rs — parser gaya werkzeug.formparser, tanpa crate (M4-D9)
pub struct MultipartLimits {
    pub max_parts: usize,                       // 1.000 (werkzeug max_form_parts) -> 413
    pub max_content_length: usize,              // get_max_file_size untuk upload_file, selain itu max_file_size/25 MiB
}
pub struct FilePart { pub field: String, pub filename: String, pub content_type: Option<String>, pub bytes: Bytes }
pub struct FormData { pub fields: Vec<(String, String)>, pub files: Vec<FilePart> }   // urutan kiriman
pub enum MultipartError { /* TooManyParts (413), TooLarge (413), Malformed (400) */ }
pub fn parse(content_type: &str, body: &[u8], limits: &MultipartLimits) -> Result<FormData, MultipartError>;
```

```rust
// crates/karat-doc/src/file/mod.rs — controller File `Ported` (SPEC.md:410, M4-D18)
pub enum FileContent { Bytes(Vec<u8>), Text(String) }        // `content: bytes | str | None`
#[derive(Default)]
pub struct SaveFileOpts { pub decode: bool, pub ignore_existing_file_check: bool, pub overwrite: bool }
/// `core/doctype/file/file.py:File.save_file` (895-975): dedup `content_hash` (md-5), `generate_file_name`,
/// `.temp-<nama>`, `save_file_on_filesystem`, `flags.new_file` + `AfterRollback::Fs(FsUndo::Remove)`.
pub async fn save_file(ctx: &mut Ctx, st: &mut DocState, content: Option<FileContent>, opts: SaveFileOpts)
    -> FrappeResult<()>;

// crates/karat-doc/src/comment.rs — perluasan controller Comment sempit (M4-D18)
pub enum AttachmentComment { Attachment, AttachmentRemoved }
/// `file.py:File.add_comment_in_reference_doc(comment_type, text)` (1034-1040) -> `Document.add_comment`
/// (`model/document.py` 2066): DoesNotExistError ditelan (`frappe.clear_messages()`); `after_insert`/`on_update`
/// Comment menerbitkan `docinfo_update` (`add`, lalu `update`) lewat `publish_realtime`.
pub async fn add_attachment_comment(ctx: &mut Ctx, attached_to_doctype: &str, attached_to_name: &str,
    kind: AttachmentComment, text: &str) -> FrappeResult<()>;
```

## 7. Docinfo (S13) [HEAD sebagian, sisanya rencana]

```rust
// crates/karat-desk/src/form/docinfo.rs
/// [HEAD, M2] `frappe/desk/form/load.py:get_docinfo(doc)` -> nilai `frappe.response["docinfo"]`. S13 menjadikannya
/// method whitelisted `frappe.desk.form.load.get_docinfo` (pendaftaran di modul yang sama).
pub async fn get_docinfo(ctx: &mut Ctx, doc: &Document, meta: &DocMeta) -> FrappeResult<Json>;
/// [rencana] `load.py:add_comments(doc, docinfo)` (141-175): membagi Comment tipe non-`Comment` ke `share_logs`,
/// `assignment_logs`, `attachment_logs`, `info_logs`, `like_logs`, `workflow_logs` (pecahan S-DOC-10). Tipe
/// `Comment` (`markdown()`) tetap D-4.
pub async fn add_comments(ctx: &mut Ctx, doc: &Document, docinfo: &mut Map<String, Json>) -> FrappeResult<()>;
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
- `KARAT_STUB_REPORT=1` (S14, [rencana]): aturan 7–9 `stub_registry` hanya dicetak bila `KARAT_MILESTONE` < M4.

## 10. Registri stub: `crates/karat-cli/tests/stub_registry.rs` [HEAD]

- Kolom dibaca dari header berdasarkan nama (`ID`, `Lokasi kode`, `Kelas`, `Dihapus di`; bootstrap ORCH `fd85af8`).
- `Kelas` ∈ {`D-4`, `diam`, `D-4+diam`}.
- Aturan 5 (S1, `e796b3b`): "Dihapus di" memuat token `M<n>`, "Saat app", atau tepat `Permanen (SPEC.md:<n>)` dengan
  n ∈ {73, 74, 460} (E-21). Setiap kata `Permanen` berbatas kata wajib berbentuk itu. Baris permanen tanpa token
  milestone tidak pernah tertahan aturan 6.
- Aturan 7–9 dan `KARAT_STUB_REPORT` milik S14 (gelombang 3). Aturan 8 memakai `Row.kelas` (`enum Kelas`).
