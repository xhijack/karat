# M3: antarmuka publik baru

Padanan [docs/m2/interfaces.md](../m2/interfaces.md) untuk M3: "panggil apa, di mana" untuk antarmuka yang dipakai
lintas tahap. Keputusan di [decisions.md](decisions.md), kepemilikan file di [owners.tsv](owners.tsv) dan
[plan.md](plan.md) bagian 3.

**Status: final (penutupan M3, tahap S16, 10 Desember 2026; K10/K16).** Dikunci S1 (8 Desember 2026) sebagai kontrak
gelombang 2–3, lalu dicocokkan S16 dengan signature nyata di kode (grep `pub fn`/`pub async fn`, bukan ingatan) pada
HEAD `a1094f0` (gelombang 4 berjalan). Semua bagian kini menggambarkan kode yang ada; tambahan dan perbedaan terhadap
kontrak awal tercatat di bagian 11 dengan hash commit-nya. Antarmuka yang bukan lintas tahap (`pub(crate)`, mis.
`db.rs:mysqldb_args`/`mogrify_named` K13 atau `client_write.rs:get_doc2`) tidak dicatat. Perubahan signature sesudah
M3 dicatat di dokumen antarmuka milestone berikutnya. Detail perilaku (urutan, pesan, SQL) tetap di catatan riset dan
source upstream; dokumen ini hanya bentuk.

Konvensi umum:

- Semua fungsi async mengambil `ctx: &mut Ctx` lebih dulu, mengembalikan `FrappeResult<_>`, dan tidak pernah commit
  sendiri (padanan `_disable_transaction_control`). Satu-satunya pengecualian adalah `delete::delete_bulk` (commit per
  item, M3-D4).
- Teks error mengikuti ADR 0002 (Tier A identik). Repr Python lewat `karat_core::pyrepr` (S5).
- D-4 selalu `FrappeError::not_implemented(..)` atau `ctx.not_implemented(..)` dengan komentar `// STUB <ID>` dari plan
  bagian 4.
- **Titik penanda**: komentar `// M3 <tahap>: <modul>::<fungsi>` di tempat panggilan yang diisi tahap lain (daftar di
  bagian 10). Pemilik modul mengisi fungsinya; pemilik file pemanggil (biasanya S6 untuk `lifecycle.rs`) mengganti
  panggilan sementara bila perlu.

## 1. Antrean after-commit: `karat_core::after_commit` (M3-D4)

Padanan `frappe.db.after_commit`/`after_rollback` (`database/database.py` 132–133, 1232–1279) dan `enqueue_after_commit`.
Antrean menempel ke `Tx`, jadi commit/rollback di tengah handler (`delete_bulk`, login, CSRF `/desk`) otomatis benar.

```rust
// crates/karat-core/src/after_commit.rs
pub type JobFn = Box<dyn for<'a> FnOnce(&'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> + Send + Sync>;

pub struct Job { /* method, user, run */ }
impl Job {
    /// `method`: path upstream untuk log (mis. "frappe.model.delete_doc.delete_dynamic_links");
    /// `user`: user yang meng-enqueue (`frappe.enqueue(..., user=frappe.session.user)`), job berjalan sebagai user ini.
    pub fn new<F>(method: impl Into<Cow<'static, str>>, user: impl Into<String>, run: F) -> Self
    where F: for<'a> FnOnce(&'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> + Send + Sync + 'static;
    pub fn method(&self) -> &str;
    pub fn user(&self) -> &str;
    pub fn into_run(self) -> JobFn;
}

#[derive(Debug, Clone, PartialEq)]
pub struct Realtime {                      // publish_realtime(..., after_commit=True)
    pub event: String,
    pub message: Json,
    pub room: Option<String>,
    pub user: Option<String>,
    pub doctype: Option<String>,
    pub docname: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invalidate {
    /// M2-D4: naikkan epoch L1 jenis ini di proses ini, lalu publish ke `<db>|karat:invalidate`.
    Bus(Invalidation),
    /// `frappe.cache.delete_value(keys)`: hapus kunci Redis site (tanpa prefix `<db>|`).
    Keys(Vec<String>),
}

pub enum AfterCommit { Realtime(Realtime), Job(Job), Invalidate(Invalidate) }
pub enum AfterRollback { Invalidate(Invalidate) }

#[derive(Default)]
pub struct AfterCommitQueue { /* pending, pending_rollback, ready */ }
impl AfterCommitQueue {
    pub fn push(&mut self, item: AfterCommit);            // tertunda sampai commit
    pub fn push_rollback(&mut self, item: AfterRollback); // tertunda sampai rollback
    pub fn on_commit(&mut self);    // pending -> ready; pending_rollback dibuang
    pub fn on_rollback(&mut self);  // pending dibuang; pending_rollback -> ready (sebagai AfterCommit::Invalidate)
    pub fn take_ready(&mut self) -> Vec<AfterCommit>;
    pub fn pending_len(&self) -> usize;
    pub fn ready_len(&self) -> usize;
}
```

`Tx` (signature `commit_and_chain`/`rollback_and_chain` tidak berubah):

```rust
impl Tx {
    pub fn after_commit(&mut self, item: AfterCommit);
    pub fn after_rollback(&mut self, item: AfterRollback);
    pub fn take_ready(&mut self) -> Vec<AfterCommit>;   // dipakai runner karat-http
    pub fn after_commit_queue(&self) -> &AfterCommitQueue;
}
```

- `commit_and_chain` yang berhasil memanggil `on_commit`, juga tanpa transaksi terbuka (upstream menjalankan
  callback `after_commit` walau tidak ada statement). Commit yang gagal diperlakukan sebagai rollback (`on_rollback`).
- `rollback_and_chain` selalu `on_rollback`. `rollback_to(savepoint)` tidak menyentuh antrean (upstream juga tidak).
- Pemakaian dari hook/lifecycle:

```rust
let (dt, dn) = (doctype.to_owned(), name.to_owned());
ctx.db.after_commit(AfterCommit::Job(Job::new(
    "frappe.model.delete_doc.delete_dynamic_links", ctx.user.clone(),
    move |ctx| Box::pin(async move { karat_doc::delete::delete_dynamic_links(ctx, &dt, &dn).await }),
)));
ctx.db.after_commit(AfterCommit::Invalidate(Invalidate::Bus(Invalidation::doctype(CacheKind::Singles, dt))));
```

## 2. Runner after-commit: `karat_http::after_commit` (M3-D4, DEV-29)

```rust
// crates/karat-http/src/after_commit.rs
pub fn job_ctx(ctx: &Ctx, user: &str) -> Ctx;           // Ctx job tanpa jembatan (uji, alat)
pub async fn run_ready(ctx: &mut Ctx, make_ctx: &(dyn Fn(&Ctx, &str) -> Ctx + Send + Sync));
pub(crate) async fn run_ready_in(state: &AppState, ctx: &mut Ctx); // dipanggil pipeline, job_ctx + jembatan
pub const MAX_ITEMS: usize = 1000;                                   // batas per request (job yang meng-enqueue job)
```

- Dipanggil `pipeline.rs:sync_database` setelah commit/rollback akhir jalur sukses, dan `pipeline.rs:rollback` di
  jalur error (antrean "siap" dari commit di tengah handler tetap jalan). Semua sebelum respons dikirim.
- `Invalidate::Bus`: `site.epochs.bump(kind)` lalu `site.cache.publish_invalidate(..)` (Redis putus ditelan, WARN).
  `Invalidate::Keys`: `site.cache.delete(..)`.
- `Realtime`: dibuang (STUB S-DOC-09, M4), dicatat `debug`.
- `Job`: `Ctx` baru dari `ctx` (site, request, clock, System Settings, `lang`, `request_ip`, user = `Job::user`,
  `user_type` request bila user sama), jembatan `karat-http` dipasang ulang (`bridge::install`, `Dispatcher::install`),
  `Tx` baru. Ok → `commit_and_chain`, Err → `rollback_and_chain` + `tracing::error` (respons tidak berubah, seperti job
  RQ gagal). Antrean siap milik `Ctx` job ikut diproses (FIFO), dibatasi `MAX_ITEMS`.
- GET/QUERY yang menjalankan method tulis di-rollback di akhir, jadi antrean tertundanya dibuang.

## 3. Perekam statement `Tx` (M3-D5, gaps G2)

```rust
// crates/karat-core/src/tx.rs
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TxEvent {
    Begin,                                  // transaksi baru dibuka (statement pertama sesudahnya)
    Statement { sql: String, write: bool }, // setiap statement lewat karat-db / Tx::control
    Detached { sql: String },               // karat_db::detached::sql (di luar transaksi)
    Commit,                                 // commit_and_chain dengan transaksi terbuka
    Rollback,                               // rollback_and_chain dengan transaksi terbuka
}
impl Tx {
    pub fn start_recording(&mut self);              // rekaman kosong baru; tanpa ini tidak ada alokasi
    pub fn stop_recording(&mut self) -> Vec<TxEvent>;
    pub fn recorded(&self) -> &[TxEvent];           // kosong bila mati
    pub fn record_detached(&mut self, sql: &str);   // dipanggil karat_db::detached
}
```

Uji S7 ("statement pertama insert KT Series"): `ctx.db.start_recording()`, `lifecycle::insert`, lalu statement pertama
setelah `TxEvent::Begin` harus `SELECT ... FROM tabSeries ... FOR UPDATE`.

## 4. `karat_db::detached` (M3-D5)

```rust
// crates/karat-db/src/detached.rs
pub const MAX_CONNECTIONS: u32 = 4;
/// Pool lepas per site: opsi koneksi `site.pool`, autocommit, terpisah dari pool transaksi request supaya satu
/// request tidak pernah menunggu dua koneksi dari pool yang sama (RF2-1). Dibuat sekali per `Site` (`site.ext`).
pub fn pool(site: &Site) -> MySqlPool;
/// SELECT konfigurasi di luar transaksi request (tanpa consistent read di `ctx.db`). `tx` hanya untuk perekam
/// (`TxEvent::Detached`); koneksinya tidak dipakai.
pub async fn sql(site: &Site, tx: &mut Tx, query: &str, params: &[Value]) -> Result<Vec<Row>>;
```

Hanya untuk data yang upstream ambil dari cache (hooks, `installed_apps`, `GUARD_SQL`, defaults, roles, user
permissions, peta Document Naming Rule, `masked_fields`, meta) dan selalu di belakang cache ber-epoch (M3-D14). Jangan
dipakai untuk data dokumen atau `tabUser` jalur token. Pemanggilan: `karat_db::detached::sql(&ctx.site, &mut ctx.db,
sql, &params)`.

## 5. Body mentah: `karat_http::RequestBody` (M3-D11)

```rust
// crates/karat-http/src/pipeline.rs (diekspor ulang dari lib.rs)
#[derive(Debug, Clone)]
pub struct RequestBody(pub Bytes);       // disimpan pipeline.rs:run di ctx.ext sebelum make_form_dict (tanpa salinan)
pub fn request_body(ctx: &Ctx) -> &[u8]; // kosong bila tidak ada (OPTIONS, uji tanpa pipeline)
```

Dipakai `get_request_form_data` v1 (S13) dan upload (M4). `MethodSpec::unchecked` dan alias `run_doc_method` milik
S13 (M3-D11), bukan bagian kontrak S1.

## 6. `DocState`, `Action`, `DocFlags` (`karat_doc`)

```rust
// crates/karat-doc/src/flags.rs (diekspor ulang dari lib.rs)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action { Save, Submit, UpdateAfterSubmit, Cancel, Discard }      // self._action
impl Action { pub fn as_str(self) -> &'static str; }                        // "save", "submit", ...

#[derive(Debug, Clone, PartialEq)]
pub struct DocFlags {                     // doc.flags (lifecycle.md 2.15); Default: semua false/kosong, notify_update true
    pub ignore_permissions: bool,
    pub ignore_validate: bool,
    pub ignore_mandatory: bool,
    pub ignore_links: bool,
    pub ignore_version: bool,
    pub ignore_validate_update_after_submit: bool,
    pub ignore_children_type: Vec<String>,
    // ignore_linked_doctypes: dihapus dari DocFlags (f66b711, L2-01); atribut dokumen `doc.get("ignore_linked_doctypes")`
    pub keep_user_and_timestamp: bool,
    pub notify_update: bool,
    pub name_set: bool,
    pub in_insert: bool,
    pub in_delete: bool,
    pub ignore_on_trash: bool,
    pub force_delete: bool,                  // delete_doc(force=True)
    pub updater_reference: Option<Json>,
    pub via_data_import: Option<Json>,
    pub notifications_executed: Vec<String>,
    pub internal_use: Option<Use>,            // K6 (296bdd1): None = Use::Save; insert internal memasang InternalInsert
}

// crates/karat-doc/src/lib.rs
pub struct DocState {
    pub doc: Document,
    pub metas: Metas,
    pub action: Option<Action>,             // self._action
    pub doc_before_save: Option<Document>,  // self._doc_before_save
    pub original_modified: Value,           // self._original_modified
    pub flags: DocFlags,
    pub from_client: bool,                  // key klien bisa menutupi method (shadow)
    pub shadow_path: Option<shadow::Path>,
}
impl DocState {
    pub fn meta(&self) -> &DocMeta;
    pub fn is_new(&self) -> bool;
    pub async fn from_dict(ctx: &mut Ctx, data: Map<String, Json>) -> FrappeResult<Self>;
    pub async fn from_values(ctx: &mut Ctx, doctype: &str, values: IndexMap<String, Value>) -> FrappeResult<Self>; // S8: baris child
    pub async fn new_doc(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Self>;
    pub fn from_loaded(doc: Document, metas: Metas) -> Self;  // dokumen dari DB (get_doc) siap disimpan
    pub async fn update(&mut self, ctx: &mut Ctx, data: &Map<String, Json>) -> FrappeResult<()>; // ops.rs, S13
    pub fn mark_client_keys(&mut self, direct_insert: bool);                                     // ops.rs, S13
}
pub async fn non_str_doctype(ctx: &mut Ctx, doctype: &Json) -> FrappeError; // `doctype` bukan str (S8)

pub struct Metas { pub parent: Arc<DocMeta>, /* by_name */ }
impl Metas {
    pub async fn load(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Self>; // meta induk + child (`df.options` Table)
    pub fn single(meta: DocMeta) -> Self;
    pub fn set_meta(&mut self, meta: Arc<DocMeta>);
    pub fn meta_of(&self, doctype: &str) -> FrappeResult<&Arc<DocMeta>>;
}
```

`karat_core::Document::flags` (`karat_core::document::DocFlags`, dibaca `karat_perm::check_permission`) tetap ada dan
terpisah; lifecycle melewati `check_permission` sendiri bila `st.flags.ignore_permissions`.

## 7. Controller (ADR 0004, M3-D2, M3-D3)

```rust
// crates/karat-doc/src/controller.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Event {
    BeforeInsert, BeforeNaming, Autoname, BeforeValidate, Validate, BeforeSave, BeforeSubmit, BeforeCancel,
    BeforeUpdateAfterSubmit, AfterInsert, OnUpdate, OnSubmit, OnCancel, OnUpdateAfterSubmit, OnChange, OnTrash,
    AfterDelete, BeforeDiscard, OnDiscard, BeforeChange, BeforeRename, AfterRename, Onload,
}
impl Event {
    pub const ALL: [Event; 23];
    pub fn as_str(self) -> &'static str;           // nama method upstream: "before_insert", ..., "onload"
    pub fn from_name(name: &str) -> Option<Event>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use { Load, Save, InternalInsert, Submit, Cancel, Delete }

pub type DocMethod = for<'a> fn(&'a mut Ctx, &'a mut DocState, Map<String, Json>)
    -> BoxFuture<'a, FrappeResult<Option<Json>>>;
pub type DocEventHandler = for<'a> fn(&'a mut Ctx, &'a mut DocState, Event)
    -> BoxFuture<'a, FrappeResult<Option<Json>>>;

/// Override penyimpanan (`db_insert`/`db_update`/`load_from_db`); titik perluasan M6, tanpa method di M3.
pub trait DocStorage: Send + Sync {}

pub trait DocController: Send + Sync + 'static {
    fn events(&self) -> &'static [Event];
    fn run<'a>(&'a self, ctx: &'a mut Ctx, st: &'a mut DocState, ev: Event)
        -> BoxFuture<'a, FrappeResult<Option<Json>>>;
    fn storage(&self) -> Option<&dyn DocStorage> { None }
    fn methods(&self) -> &'static [(&'static str, DocMethod)] { &[] }
}

#[derive(Clone)]
pub enum Status { Plain, Ported(Arc<dyn DocController>), Internal(&'static [Use]), Unported }
impl Status {
    pub fn allows(&self, use_: Use) -> bool;   // Plain/Ported: semua; Internal: daftar; Unported: tidak ada
}

#[derive(Default, Clone)]
pub struct ControllerRegistry { /* ported, internal, plain, doc_events */ }
impl ControllerRegistry {
    pub fn builtin() -> Self;                   // tabel M3 ADR 0004 butir 8 (lihat bawah)
    pub fn port(&mut self, doctype: &str, c: Arc<dyn DocController>) -> &mut Self;
    pub fn internal(&mut self, doctype: &str, uses: &'static [Use]) -> &mut Self;
    /// K6 (296bdd1): status tetap Internal(uses); `controller` dijalankan untuk event yang diklaim `events()`, event
    /// inti lain tetap mengikuti manifest (D-4 S-DOC-12 bila hook tidak kosong).
    pub fn internal_with(&mut self, doctype: &str, uses: &'static [Use], controller: Arc<dyn DocController>)
        -> &mut Self;
    pub fn internal_controller(&self, doctype: &str) -> Option<Arc<dyn DocController>>;
    pub fn plain(&mut self, doctype: &str) -> &mut Self;            // promosi eksplisit
    pub fn doc_event(&mut self, path: &str, h: DocEventHandler) -> &mut Self; // path bertitik dari manifest hooks
    pub fn status(&self, meta: &DocMeta) -> Status;
    pub fn doc_event_handler(&self, path: &str) -> Option<DocEventHandler>;
    pub fn ported_events(&self) -> Vec<(&str, &'static [Event])>;  // uji kesesuaian manifest
    pub fn internal_doctypes(&self) -> Vec<&str>;
}

/// Satu DocType inti di manifest `data/core_controllers.v16.63.1.json` (ADR 0004 butir 3; K5 a3afa7d).
pub struct CoreController {
    pub module: String, pub path: String, pub class_found: bool, pub bases: Vec<String>, pub hooks: Vec<String>,
    pub overrides: Vec<String>, pub whitelisted: Vec<String>, pub module_functions: Vec<String>, pub perm_log: bool,
    pub istable: bool, pub issingle: bool, pub is_virtual: bool,
    pub init: Vec<String>,                       // K5: `__init__`/`__setup__` tidak trivial
    pub class_attrs: BTreeMap<String, Json>,     // K5: atribut kelas -> `ast.unparse(nilai)`
    pub properties: Vec<String>,                 // K5: `property`/`cached_property`
    pub fingerprints: BTreeMap<String, String>,  // K5: "<jenis>:<nama>" -> sha256(ast.dump)[:16]; jenis hook,
                                                 //     override, whitelisted, init, method, module
}
impl CoreController {
    pub fn has_hook(&self, ev: Event) -> bool;   // hook tidak kosong, kelas dasar bukan Document, atau init terisi
    pub fn no_feed_on_delete(&self) -> bool;     // class_attrs["no_feed_on_delete"] == "True"
}
pub struct CoreManifest { /* doctype -> CoreController */ }
impl CoreManifest { pub fn get(&self, doctype: &str) -> Option<&CoreController>; }
pub const CORE_MANIFEST_JSON: &str;
pub fn parse_core_manifest(raw: &str) -> Result<CoreManifest, String>;
pub fn core_manifest() -> FrappeResult<&'static CoreManifest>;
pub fn core_hook(doctype: &str, ev: Event) -> FrappeResult<bool>;          // DocType tanpa entri: true (fail-closed)
pub fn no_feed_on_delete(doctype: &str) -> FrappeResult<bool>;             // delete_doc.py:insert_feed (K5)
pub fn install(reg: ControllerRegistry) -> Result<(), Box<ControllerRegistry>>; // karat-cli, sekali
pub fn registry() -> &'static ControllerRegistry;                         // install atau builtin()
pub fn is_plain(meta: &DocMeta, use_: Use) -> bool;                       // = registry().status(meta).allows(use_)
pub async fn check_requested_name(ctx: &mut Ctx, requested: &str, meta: &DocMeta) -> FrappeResult<()>;
```

`status` urutannya: `ported`, `internal`, `plain` eksplisit, lalu aturan `Plain` bawaan (modul `Karat Fixtures`,
DocType kustom non-tree), selain itu `Unported`. `builtin()` di S1 mendaftarkan `Internal(&[Use::InternalInsert])`
untuk `Version` dan `Activity Log` (perilaku M2). S6 menambah `Deleted Document` dan `Comment` (`Internal`), handler
`doc_events["*"]`, dan manifest `data/core_controllers.v16.63.1.json`; S12 memakainya untuk hapus. Sejak K6 (`296bdd1`)
`Comment` didaftarkan lewat `internal_with` dengan controller sempit:

```rust
// crates/karat-doc/src/comment.rs (K6, ADR 0004 varian D+)
pub const NOTIFY_CHANGE_TYPES: [&str; 6];             // key_map notify_change
pub struct CommentController;                         // DocController: validate nyata, after_insert/on_update no-op
pub const EVENTS: &[Event] = &[Event::Validate, Event::AfterInsert, Event::OnUpdate];
pub fn post_insert_is_noop(comment_type: &Value, reference_doctype: &Value, reference_name: &Value, content: &Value)
    -> bool;                                          // selain itu D-4 S-DOC-12
```

Dispatcher (S6, M3-D3):

```rust
// crates/karat-doc/src/dispatch.rs
/// Document.run_method + Document.hook: shadow::reach, status registri (Unported -> D-4 S-DOC-12 bila manifest
/// mencatat hook tidak kosong), controller, doc_events[dt][ev], doc_events["*"][ev]; nilai kembali dikomposisi
/// seperti add_to_return_value. Pagar S-DOC-08 tetap di guard.
pub async fn run_method(ctx: &mut Ctx, st: &mut DocState, ev: Event) -> FrappeResult<Option<Json>>;
pub fn add_to_return_value(acc: &mut Option<Json>, new: Option<Json>) -> FrappeResult<()>;
pub async fn check_child_method(ctx: &mut Ctx, child: &DocMeta, ev: Event) -> FrappeResult<()>; // event baris child
pub fn doc_flag(st: &DocState, key: &str) -> bool;
pub type Tracer = fn(doctype: &str, ev: Event);       // K16 (fe9dad2): pencatat urutan hook, hanya uji
pub fn set_tracer(t: Tracer) -> bool;                 // sekali per proses (tests/hook_order.rs)

// crates/karat-doc/src/shadow.rs (S6): key klien yang menutupi method Document (TypeError "not callable")
pub enum Path { Insert, Update, SubmitInsert, Submit, UpdateAfterSubmit, Cancel }
pub fn path_of(st: &DocState) -> Path;                       // jalur save()
pub fn path_for_action(st: &DocState, action: &str) -> Path; // K16 (be100d1): action savedocs Save/Submit/Update/Cancel
pub fn reach(st: &DocState, upto: &str) -> FrappeResult<()>;
```

## 8. Lifecycle publik (S6)

```rust
// crates/karat-doc/src/lifecycle.rs  (karat_doc::save tetap mengekspor ulang insert/save untuk pemanggil M1/M2)
pub async fn insert(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()>;      // Document.insert
pub async fn save(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()>;        // Document.save/_save
pub async fn submit(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()>;      // Document.submit (_submit)
pub async fn cancel(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()>;      // Document.cancel (_cancel)
pub async fn discard(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()>;     // Document.discard
pub async fn check_permission(ctx: &mut Ctx, st: &DocState, ptype: &str) -> FrappeResult<()>;
pub struct DbSetOpts { pub update_modified: bool, pub notify: bool }            // Default: true, false
pub async fn db_set(ctx: &mut Ctx, st: &mut DocState, values: &[(&str, Value)], opts: DbSetOpts) -> FrappeResult<()>;
impl DocState {                                                                 // API controller (lifecycle.md 2.17)
    pub fn get_doc_before_save(&self) -> Option<&Document>;
    pub fn has_value_changed(&self, fieldname: &str) -> bool;
    pub fn get_value_before_save(&self, fieldname: &str) -> Option<&Value>;
}

pub fn notify_update(ctx: &mut Ctx, st: &DocState);                              // AfterCommit::Realtime (S-DOC-09)
pub fn py_format_kwargs(template: &str, values: &Map<String, Json>) -> FrappeResult<String>; // set_title_field

// crates/karat-doc/src/docstatus.rs
pub fn docstatus_from_value(v: &Value) -> FrappeResult<i64>;   // DocStatus(value or 0), semantik int() (M3-D6)
pub fn transition(to: i64, current: i64) -> FrappeResult<(Action, Option<&'static str>)>; // check_docstatus_transition
pub fn transition_is_noop(to: i64) -> bool;
pub fn invalid_docstatus(n: i64) -> FrappeError;
pub async fn validate_update_after_submit(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()>; // async sejak 966de1b (L4-01)

// crates/karat-doc/src/single.rs
pub async fn update_single(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()>; // DELETE + INSERT per field;
//   invalidasi L1 saat tulis, setelah commit, dan setelah rollback (single.rs:invalidate_after_tx, b3d4665, L5-02)
pub fn single_value(v: &Value) -> FrappeResult<Value>;  // nilai kolom tabSingles; list/dict nyata sejak K13 (b6e682e)

// crates/karat-doc/src/guard.rs
pub async fn check_save(ctx: &mut Ctx, meta: &DocMeta, use_: Use) -> FrappeResult<()>;   // ada (M1)
pub async fn check_delete(ctx: &mut Ctx, meta: &DocMeta) -> FrappeResult<()>;            // S6, dipakai S12
pub fn check_status(meta: &DocMeta, use_: Use) -> FrappeResult<()>;                      // status registri, S-DOC-12
```

## 9. Fungsi lintas tahap

Signature di bawah sama dengan kode HEAD (`ctx` = `ctx: &mut Ctx` bila tidak ditulis). Kolom terakhir menyebut commit
yang memasukkannya bila berbeda dari kontrak awal atau tambahan (K16); rincian perubahannya di bagian 11.

| Modul (pemilik) | Signature | Upstream / commit |
| --- | --- | --- |
| `child` (S8) | `pub fn append(doc: &mut Document, metas: &Metas, parentfield: &str, value: Value) -> FrappeResult<usize>` (indeks baris) | `Document.append`, `_init_child` |
| | `pub fn extend(doc: &mut Document, metas: &Metas, parentfield: &str, values: Vec<Value>) -> FrappeResult<()>` | `Document.extend` |
| | `pub fn remove(doc: &mut Document, parentfield: &str, row_name: &str) -> bool` (nomori ulang `idx`) | `Document.remove` |
| | `pub fn set_parent_in_children(st: &mut DocState)` | `Document.set_parent_in_children` |
| | `pub async fn set_name_in_children(ctx, st: &mut DocState) -> FrappeResult<()>` | `Document.set_name_in_children` |
| | `pub async fn set_children_defaults(ctx, st: &mut DocState) -> FrappeResult<()>` | `_set_defaults` (child) |
| | `pub async fn update_children(ctx, st: &mut DocState) -> FrappeResult<()>` (semua Table, varian DEV-25) | `Document.update_children`, `update_child_table` |
| | Tambahan K16: `pub fn is_new(row: &Document) -> bool`; `pub fn init_child(parent: &Document, metas: &Metas, parentfield: &str, value: Value) -> FrappeResult<Document>`; `pub fn adopt(child: &mut Document, parent_name: Value, parenttype: &str, parentfield: &str) -> FrappeResult<()>`; `pub fn push_row(table: &mut Vec<Document>, row: Document) -> usize`; `pub fn set_table(doc: &mut Document, metas: &Metas, parentfield: &str, value: Value) -> FrappeResult<()>`; `pub fn update_values(doc: &mut Document, metas: &Metas, values: IndexMap<String, Value>) -> FrappeResult<()>` (= `Document.update(d)`) | `_init_child`, `Document.set`/`update`; `6661958` |
| | Tambahan K16: `pub async fn set_new_name_in_children(ctx, st) -> FrappeResult<()>`; `pub fn set_children_user_and_timestamp(st: &mut DocState)`; `pub fn set_children_docstatus(st: &mut DocState, docstatus: i64)`; `pub async fn insert_children(ctx, st) -> FrappeResult<()>`; `#[derive(Clone, Copy)] pub struct ParentRef<'a> { pub name: &'a str, pub doctype: &'a str, pub field: &'a str }`; `pub fn delete_sql(child_doctype: &str, parent: ParentRef<'_>, existing: &[Value]) -> (String, Vec<Value>)` | `set_new_name` child, `set_user_and_timestamp`, `set_docstatus`, `db_insert` child, `update_child_table`; `6661958` |
| `load` (S8) | `pub async fn get_doc(ctx, doctype: &str, name: &str, for_update: bool) -> FrappeResult<Option<Loaded>>`; `pub async fn get_doc_by(ctx, doctype: &str, name: &Value, for_update: bool) -> FrappeResult<Option<Loaded>>` (`Value::Str`/`Value::Int`: jalur cepat `load_from_db` `WHERE name = ?` tanpa `ORDER BY`, baris pertama; tipe lain bentuk `get_value` `ORDER BY creation DESC LIMIT 1`, Gerbang 4 `0e4b029`; child `ORDER BY idx`, `FOR UPDATE` per Table); `pub fn not_found(ctx, doctype: &str, name: &str) -> FrappeError` | `frappe.get_doc` |
| `perm_write` (S9) | `pub async fn validate_higher_perm_levels(ctx, st: &mut DocState) -> FrappeResult<()>` | `Document.validate_higher_perm_levels` |
| | `pub async fn restore_masked_fields_from_db(ctx, st: &mut DocState) -> FrappeResult<()>` | `_restore_masked_fields_from_db` |
| | `pub async fn check_transition_permission(ctx, st: &DocState, ptype: &str) -> FrappeResult<()>` | `_check_transition_permission` |
| | `pub async fn has_fieldlevel_read_restrictions(ctx, st: &DocState) -> FrappeResult<bool>` | `has_fieldlevel_read_restrictions` |
| | `pub async fn copy_with_fieldlevel_read_permissions(ctx, st: &DocState) -> FrappeResult<Document>`; tambahan `pub async fn copy_with_fieldlevel_read_permissions_masked(ctx, st: &DocState) -> FrappeResult<(Document, MaskedNames)>` (nama field ber-mask untuk `restore_masked` savedocs) | `copy_with_fieldlevel_read_permissions`; `85ec471` |
| `defaults` (S9) | `pub async fn new_doc_template(ctx, meta: &DocMeta) -> FrappeResult<IndexMap<String, Value>>` (kontrak awal `&Arc<DocMeta>`; + `:DocType`, list, cache) | `create_new.get_new_doc` |
| | Tambahan K16: `pub async fn new_child_template(ctx, child_meta: &DocMeta, parent: &Document, parentfield: &str) -> FrappeResult<IndexMap<String, Value>>`; `pub async fn new_doc_template_for(ctx, meta: &DocMeta, parent_doc: Option<&Document>, parentfield: Option<&str>) -> FrappeResult<IndexMap<String, Value>>` | `frappe.new_doc(..., parent_doc, parentfield, as_dict=True)` di `_set_defaults`; `c587af4` |
| `links` (S9) | `pub async fn validate_links(ctx, st: &mut DocState) -> FrappeResult<()>` (induk + child, `Row #N:`) | `Document._validate_links` |
| | `pub async fn get_invalid_links(ctx, doc: &mut Document, meta: &DocMeta, is_submittable: bool) -> FrappeResult<(Vec<String>, Vec<String>)>` (ada; kontrak awal mencatatnya "batal"). Link ke DocType virtual: D-4 S-DOC-16 | `Document.get_invalid_links`, `_get_link_values`; `83ca1c9` |
| `validate` (S10) | `pub async fn run_validate(ctx, st: &mut DocState) -> FrappeResult<()>` (induk lalu tiap child); `pub async fn save_passwords(ctx, st: &mut DocState) -> FrappeResult<()>` (U4, M3-D17); `pub fn cast_fieldtype(ctx: &Ctx, fieldtype: &str, value: &Value) -> FrappeResult<Value>`; `pub fn get_datetime(value: &Value) -> FrappeResult<Option<PyDatetime>>` | `Document._validate`, `_save_passwords`, `utils/data.py:cast_fieldtype`/`get_datetime` |
| `docstatus` (S6) | `pub async fn validate_update_after_submit(ctx, st: &DocState) -> FrappeResult<()>` (kontrak awal menaruhnya di `validate`; async sejak `966de1b`: baris child yang tidak ada di `doc_before_save` dimuat dari DB seperti `frappe.get_doc(d.doctype, d.name)`, L4-01) | `Document.validate_update_after_submit`; `fe9dad2`, `966de1b` |
| `naming` (S7) | `pub async fn set_new_name(ctx, doc: &mut Document, meta: &DocMeta) -> FrappeResult<()>` (`before_naming`/`autoname` controller dipanggil lifecycle lebih dulu); `pub async fn document_set_new_name(ctx, st: &mut DocState, force: bool, set_name: Option<&Value>) -> FrappeResult<bool>` | `naming.set_new_name`, `Document.set_new_name` |
| | `pub fn validate_name(doctype: &str, issingle: bool, name: &Value) -> FrappeResult<String>` (+ cabang int) | `naming.validate_name` |
| | `pub async fn revert_series_if_last(ctx, key: &str, name: &str, doc: Option<&Document>) -> FrappeResult<()>` | `naming.revert_series_if_last` |
| | `pub async fn update_naming_series(ctx, st: &DocState) -> FrappeResult<()>` | `delete_doc.update_naming_series` |
| | `pub async fn getseries(ctx, key: &str, digits: usize) -> FrappeResult<String>` (`naming::series`, diekspor ulang) | `naming.getseries` |
| `db` (S7) | `pub async fn db_insert(ctx, doc: &mut Document, meta: &DocMeta) -> FrappeResult<()>`, `pub async fn db_update(ctx, doc: &Document, meta: &DocMeta) -> FrappeResult<()>` (+ error M3-D9) | `BaseDocument.db_insert/db_update` |
| | Tambahan: `pub async fn db_insert_opts(ctx, doc: &mut Document, meta: &DocMeta, ignore_if_duplicate: bool) -> FrappeResult<()>` (`c1670c8`); K16: `pub async fn db_update_filtered(ctx, doc: &Document, meta: &DocMeta, extra: &[(&str, Value)]) -> FrappeResult<()>` (UPDATE baris child DEV-25 dengan `AND parent/parenttype/parentfield`) | `db_insert(ignore_if_duplicate)`; `d8d30e0` |
| `version` (S11) | `pub fn save_version<'a>(ctx: &'a mut Ctx, st: &'a DocState) -> BoxFuture<'a, FrappeResult<()>>` (+ child, amend, judul Link, `internal_use`) | `Document.save_version` |
| | `pub async fn get_diff(env: &mut dyn FormatEnv, old: &Document, new: &Document, metas: &Metas, flags: &DocFlags) -> FrappeResult<Option<Map<String, Json>>>` (publik sejak S11) | `version.get_diff`; `eb919d6` |
| `format` (S11) | `pub trait FormatEnv: Send` (`settings`, `field_currency`, `currency`, `meta`, `cached_value`, `name_and_field`); `pub struct CtxEnv<'c>` + `pub async fn new(ctx: &'c mut Ctx) -> FrappeResult<Self>`; `pub struct FormatSettings` + `pub async fn load(ctx) -> FrappeResult<Self>` | lingkungan `frappe.format_value` |
| | `pub async fn format_value(env: &mut dyn FormatEnv, value: &Value, df: &MetaRow, doc: Option<&Document>, currency: Option<&str>) -> FrappeResult<Value>`; `pub async fn get_formatted(env, doc: &Document, parent: Option<&Document>, df: &MetaRow) -> FrappeResult<Value>`; `pub async fn get_field_currency(env, df: &MetaRow, doc: Option<&Document>) -> FrappeResult<Option<Value>>`; `pub async fn get_field_precision(env, df: &MetaRow, doc: Option<&Document>) -> FrappeResult<i64>`; `pub async fn fmt_money(env, amount: &Value, precision: i64, currency: Option<&Value>) -> FrappeResult<String>` | `utils/formatters.py:format_value`, `BaseDocument.get_formatted`, `utils/data.py:fmt_money`; `eb919d6` |
| | `pub fn format_date(settings: &FormatSettings, value: &Value) -> FrappeResult<String>`, `format_time` (sama), `pub fn format_datetime(settings: &FormatSettings, value: &Value) -> FrappeResult<Option<String>>`, `pub fn format_duration(seconds: i64, hide_days: bool) -> String`, `pub fn time_fromisoformat(s: &str) -> Option<PyTime>`, `pub fn parse_iso_date(s: &str) -> Option<Date>` | `utils/data.py` |
| `delete` (S12) | `pub struct DeleteOpts { pub force: bool, pub ignore_doctypes: Vec<String>, pub ignore_permissions: bool, pub ignore_on_trash: bool, pub ignore_missing: bool, pub delete_permanently: bool }` (+ `Default`, `ignore_missing` bawaan `true`) | `delete_doc` argumen |
| | `pub enum Deleted { Missing, Done }`; `pub const LOCKED_MESSAGE: &str`; `pub fn submitted_message(doctype: &str, name: &str) -> String` | |
| | `pub async fn delete_doc(ctx, doctype: &str, name: &Value, opts: &DeleteOpts) -> FrappeResult<Deleted>` | `delete_doc.delete_doc` |
| | `pub async fn delete_dynamic_links(ctx, doctype: &str, name: &str) -> FrappeResult<()>` (sebagai `Job` bernama `pub const DELETE_DYNAMIC_LINKS: &str`, DEV-29) | `delete_doc.delete_dynamic_links` |
| | `pub async fn delete_bulk(ctx, doctype: &str, items: Vec<String>) -> FrappeResult<Vec<String>>` (commit per item, mengembalikan item gagal; kontrak awal `()`); `pub enum BulkStep { Deleted, Failed }`; `pub fn bulk_next(items: &[String], undeleted: &[String]) -> Option<Vec<String>>` | `reportview.delete_bulk`; `1b10670` |
| `backlinks` (S12) | `#[derive(Clone, Copy, PartialEq, Eq)] pub enum LinkMethod { Delete, Cancel }` + `as_str` | |
| | `pub async fn check_no_back_links_exist(ctx, st: &DocState) -> FrappeResult<()>` (dilewati bila `flags.ignore_links`) | `Document.check_no_back_links_exist` |
| | `pub async fn check_if_doc_is_linked(ctx, st: &DocState, method: LinkMethod) -> FrappeResult<()>`, `check_if_doc_is_dynamically_linked` (sama) | `delete_doc.check_if_doc_is_linked` |
| | Tambahan: `pub async fn get_linked_docs(ctx, st: &DocState, method: LinkMethod, limit: Option<usize>) -> FrappeResult<Result<Vec<LinkedDoc>, LinkedDocumentsOverflow>>`, `get_dynamic_linked_docs` (sama); `pub fn raise_link_exists_exception(ctx, st: &DocState, reference_doctype: &str, reference_docname: &str, row: &str) -> FrappeError`; `pub fn link_exists_message(doctype, doc_link, reference_doctype, reference_docname, reference_link, row: &str) -> String`; `pub struct LinkedDoc { doc, reference_doctype, reference_docname, at_position }`; `pub async fn get_link_fields`, `get_dynamic_link_map`, `ignore_links_on_delete` | `delete_doc.py`; `1b10670` |
| `ops` (S13) | `pub enum NewDoc { Doc(DocState), AsDict }`; `pub async fn new_doc_with(ctx, doctype: &str, data: Map<String, Json>) -> FrappeResult<NewDoc>`; `pub fn not_callable(value: Option<&Json>) -> FrappeError` | `frappe.new_doc(**kwargs)` |
| | `pub async fn get_doc_for_update(ctx, doctype: &str, name: &Json) -> FrappeResult<DocState>` | `frappe.get_doc(for_update=True)` |
| | `impl DocState { pub async fn update(&mut self, ctx, data: &Map<String, Json>) -> FrappeResult<()> }` | `Document.update` |
| | `pub async fn run_whitelisted(ctx, st: &mut DocState, method: &str, kwargs: Map<String, Json>) -> FrappeResult<Option<Json>>`; tambahan `pub async fn run_method_on(ctx, st: &mut DocState, method: &str, kwargs: Map<String, Json>) -> FrappeResult<RunResult>` dan `pub enum RunResult { None, SelfDoc, Value(Json) }` (submit/cancel/discard; sisanya D-4 S-HTTP-21) | `Document.run_method` lewat `run_doc_method`; `73a0281` |
| | Tambahan: `pub async fn check_if_latest(ctx, st: &mut DocState) -> FrappeResult<()>` (salinan langkah `lifecycle.rs:check_if_latest`, dipakai `run_doc_method`) | `Document.check_if_latest`; `c1a992b` |
| `karat_core::urls` (S12) | `pub fn get_url(ctx: &Ctx, uri: Option<&str>) -> String`; `pub fn slug(name: &str) -> String`; `pub fn get_url_to_form(ctx: &Ctx, doctype: &str, name: Option<&str>) -> String`; `pub fn get_link_to_form(ctx: &Ctx, doctype: &str, name: Option<&str>, label: Option<&str>) -> String`; `pub fn form_uri`, `quote`, `quoted`, `url_contains_port` | `utils/data.py`; `39b216e` |
| `karat_core::json` (S12) | `pub fn as_json(v: &Json) -> String` (indent 1, `sort_keys`, `ensure_ascii`) | `frappe.as_json` |
| `karat_core::error` (S17, K13) | `ExcType::ArithmeticError` (induk) dan `ExcType::OverflowError` (nilai list/dict sebagai nilai kolom) | `b6e682e` |
| `karat_core::html` (S5) | `pub fn clean_html(html: &str) -> String`, `pub fn clean_email_html(html: &str) -> String`, `pub fn sanitize_svg(svg: &str) -> String` (ammonia 4.1.9, DEV-27) | `html_utils.clean_html`, `clean_email_html`, `sanitize_svg` |
| | `pub fn sanitize_html(html: &str) -> Result<String, JsonRecursionError>` (jalan pintas `is_json` lalu `has_html_tags` di dalamnya); `pub fn sanitize_html_with(html: &str, opts: SanitizeOpts<'_>) -> Result<String, JsonRecursionError>`; `#[derive(Default)] pub struct SanitizeOpts<'a> { pub always_sanitize: bool, pub disallowed_tags: Option<DisallowedTags<'a>> }`; `pub enum DisallowedTags<'a> { All, Tags(&'a [&'a str]) }`; `pub const COMMENT_DISALLOWED_TAGS: &[&str]` (`form`, `input`, `button`) | `html_utils.sanitize_html` (`linkify` tidak diwakili) |
| | `pub fn sanitize_guest_form_dict(form_dict: &mut Map<String, Json>) -> Result<(), JsonRecursionError>` (sinkron, tetap). Pemanggilnya fungsi privat async `karat_http::pipeline::sanitize_guest_form_dict(ctx: &mut Ctx, spec: &MethodSpec) -> FrappeResult<()>` di `call_whitelisted` setelah cek whitelist (S13, K7 `2d8d021`): Guest tanpa `xss_safe`, nilai bertag > 64 KiB lewat `spawn_blocking` dengan semaphore `available_parallelism` | `frappe/__init__.py:is_whitelisted` |
| | `pub fn is_json_py(s: &str) -> Result<bool, JsonRecursionError>`, `pub fn check_json_py(s: &str) -> JsonCheck`; `pub enum JsonCheck { Valid, Invalid, TooDeep(JsonRecursionError) }`; `pub struct JsonRecursionError { pub container: JsonContainer }` + `impl From<JsonRecursionError> for FrappeError` (500 `RecursionError`, tanpa msgprint); `pub enum JsonContainer { Array, Object }`; `pub const PY_JSON_MAX_DEPTH: usize = 52145` (DEV-28) | `html_utils.is_json` (`json.loads` Python 3.14) |
| | `pub fn has_html_tags(s: &str) -> bool` (linear), `pub fn strip_html(text: &str) -> String`, `pub fn unescape_html(s: &str) -> String` | `html_utils.has_html_tags`, `utils/data.py:strip_html`, `html_utils.unescape_html` |
| `karat_core::pyrepr` (S5) | `pub enum PyArg { None, Bool, Int(i128), Float(f64), Str, Tuple, List, Dict, Exc { name, args } }` + `PyArg::exc(name, args)`, `PyArg::from_json(&Json)`, `From<&str/String/i64/i32/u16/f64/bool>` | objek Python |
| | `pub fn py_repr(v: &PyArg) -> String`, `pub fn py_repr_args(args: &[PyArg]) -> String` (`repr(tuple)`), `pub fn py_str_exc_args(args: &[PyArg]) -> String` (`str(e)`), `pub fn py_repr_str(s: &str) -> String`, `pub fn py_float_repr(f: f64) -> String` | `repr()`/`str()` CPython 3.14 (M3-D9) |
| `karat_auth::user` (Gerbang 2) | `pub async fn get_user_info_detached(ctx, name: &str) -> FrappeResult<Option<UserInfo>>` (lewat `karat_db::detached`, tanpa consistent read sebelum `getseries`, M3-D5) | `frappe.get_cached_value("User", ...)`; K16 `9c68534` |
| `karat_desk::client_write` (S14) | `pub async fn insert_doc(ctx, doc: Map<String, Json>) -> FrappeResult<DocState>` (baris child lewat induk), `pub async fn delete_doc(ctx, doctype: &str, name: &Json) -> FrappeResult<()>` (dipakai v2 S13; non-child ke `karat_doc::delete::delete_doc` `ignore_missing=false`); `pub async fn response_dict(ctx, st: &DocState) -> FrappeResult<Json>`; `pub fn py_dict(v: &Json) -> FrappeResult<Map<String, Json>>`; `pub fn register(reg: &mut Registry)` | `client.insert`/`client.delete`; `5ec1b87` |
| `karat_desk::rest::write` (S13) | `pub fn create_v1<'a>(ctx: &'a mut Ctx, args: ApiArgs) -> BoxFuture<'a, MethodResult>`, `update_v1`, `delete_v1`, `create_v2`, `update_v2`, `delete_v2` (sama); `pub enum FormData { Json(Json), Bytes }` + `pub fn get_request_form_data(ctx: &Ctx) -> FormData`; `pub trait DictOps`; `pub fn register(reg: &mut karat_http::Registry)` | `api/v1.py`, `api/v2.py`; `73a0281`, `1a239fc` |
| `karat_desk::rest` (S13) | `pub enum DocAttr { Missing, Value { truthy: bool, err: FrappeError }, NotWhitelisted(&'static str), Whitelisted }`; `pub fn doc_attr(doc: &Document, meta: &DocMeta, method: &str) -> FrappeResult<DocAttr>`; `pub fn is_whitelisted_doc_method(ctx, doc: &Document, meta: &DocMeta, method: &str) -> FrappeResult<()>`; `pub fn getattr_whitelisted(ctx, doc: &Document, meta: &DocMeta, method: &str) -> FrappeResult<()>` (`run_doc_method` v1 dan v2 sendiri privat di `handler.rs`) | `getattr(doc, method)`, `Document.is_whitelisted`; `c1a992b` |
| `karat_desk::form::load` (S14) | `pub fn restore_masked(d: &mut Map<String, Json>, doc: &Document, masked: &MaskedNames)` (kini `pub`, dipakai savedocs) | `5ec1b87` |
| `karat_difftest` (S18) | Opsi skenario `listdir_order: [{path, form, source}]` (`form` = `keys` atau `js_templates`) (`listdir.rs`: `Form`, `Entry`, `apply`, `rewrite_raw`); `dbdiff.rs`: `pub struct FullRule`, `pub const FULL_RULE_TABLES: &[&str] = &["tabSessions"]`, `pub fn full_table(..)`, `TableRule.full: Option<FullRule>` (hanya dbdiff penuh) | K12 `ef0ba78`, K14 `f50ee94` |

## 10. Titik penanda di `karat-doc`

Diisi S1 saat refactor (komentar `// M3 <tahap>: ...`). Tahap pemilik baris kanan mengisi fungsinya.

Semua di `crates/karat-doc/src/lifecycle.rs` kecuali disebut lain. **Keadaan penutupan M3 (S16, HEAD `a1094f0`)**:
setiap titik sudah dipanggil dan berisi perilaku M3. Komentar `// M3 <tahap>` yang tersisa di `lifecycle.rs` hanya
penanda posisi upstream (tanpa kerja tertunda); tidak ada lagi penanda `// M3 G3`.

| Tempat (fungsi) | Penanda / fungsi | Panggilan | Tahap |
| --- | --- | --- | --- |
| `set_defaults` | `defaults::new_doc_template` (`:DocType`, list, cache) | ada | S9 |
| `set_defaults` | `child::set_children_defaults` (`defaults::new_child_template`) | ada | S8, S9 |
| `set_user_and_timestamp` | timestamp dan docstatus baris child (`child::set_children_user_and_timestamp`) | ada | S6, S8 |
| `docstatus` | `docstatus::docstatus_from_value` (M3-D6) | ada | S6 |
| `check_docstatus_transition` | `docstatus::transition` (submit/cancel/UAS nyata), `perm_write::check_transition_permission`, `backlinks::check_no_back_links_exist` | ada | S6, S9, S12 |
| `check_if_latest` | `load::get_doc_by` child `ORDER BY idx`, `FOR UPDATE` per Table | ada | S8 |
| `run_before_save_methods` | `dispatch::run_method` per action, `flags.ignore_validate` | ada | S6 |
| `run_post_save_methods` | `notify_update` -> `AfterCommit::Realtime` (pengiriman STUB S-DOC-09, M4) | ada | S6 |
| `run_post_save_methods` | `version::save_version` | ada | S11 |
| `insert`, `save` | `guard::check_save` lewat cache/`karat_db::detached` (M3-D5) | ada | S6 |
| `insert` | `dispatch::run_method(BeforeInsert/BeforeNaming/Autoname)` | ada | S6 |
| `insert` | `naming::document_set_new_name` (`naming::set_new_name`) | ada | S7 |
| `insert`, `save` | `child::set_parent_in_children`, `child::set_name_in_children` | ada | S8 |
| `insert`, `save` | `perm_write::validate_higher_perm_levels` (S-DOC-02 dihapus) | ada | S9 |
| `save` | `perm_write::restore_masked_fields_from_db` | ada | S9 |
| `insert`, `save` | `validate::run_validate` | ada | S10 |
| `save` | `docstatus::validate_update_after_submit` (action `UpdateAfterSubmit`) | ada | S6 |
| `insert`, `save` | `single::update_single` (S-DOC-07 dihapus K13 `b6e682e`; list/dict nyata) | ada | S6, S17 |
| `insert`, `save` | `db::db_insert`/`db::db_update` (M3-D9) | ada | S7 |
| `insert` | `child::insert_children`; `save`: `child::update_children` (DEV-25) | ada | S8 |
| `insert` | `follow_created_documents` (STUB S-DOC-19, M5) | ada | S6 |
| `links.rs:validate_links` | baris child `Row #N:`, Link ke Single, `fetch_from` nyata (S-DOC-04 dihapus); Link ke DocType virtual STUB S-DOC-16 | ada | S9, S16 (K8) |
| `validate.rs:run_validate` | loop child, opsi Data, sanitasi, Password, `set_only_once` Table | ada | S10 |
| `controller.rs:ControllerRegistry::builtin` | `Deleted Document`, `Comment` (`Internal`, `Comment` lewat `internal_with` K6), handler `doc_events["*"]` | ada | S6, S12 |

## 11. Perubahan signature

**Berlaku** (sudah di HEAD; K10/K16, dicocokkan dengan kode oleh S16). Kecuali disebut "beda", semuanya aditif:
signature kontrak S1 yang sudah ada tidak berubah.

| Perubahan | Bentuk nyata | Pemakai | Commit |
| --- | --- | --- | --- |
| `ControllerRegistry::internal_with` (K6, ADR 0004 D+) | `pub fn internal_with(&mut self, doctype: &str, uses: &'static [Use], controller: Arc<dyn DocController>) -> &mut Self;` dan accessor `pub fn internal_controller(&self, doctype: &str) -> Option<Arc<dyn DocController>>`. Enum `Status` tidak berubah (peta terpisah `internal_controllers`) | `builtin()` (Comment), dispatcher | `296bdd1` |
| `DocFlags::internal_use` (K6) | `pub internal_use: Option<Use>` (bawaan `None` = `Use::Save`), menggantikan hardcode `st.meta().name == "Version"` di `lifecycle.rs` (`grep '== "Version"' lifecycle.rs` kosong) | `save_version` (S11), Deleted Document dan feed Comment `Deleted` (S12) | `296bdd1`, `0c8e460` |
| `CoreController` field baru (K5) | `init: Vec<String>`, `class_attrs: BTreeMap<String, Json>`, `properties: Vec<String>`, `fingerprints: BTreeMap<String, String>` (kunci `hook:`/`override:`/`whitelisted:`/`init:`/`method:`/`module:`, `sha256(ast.dump)[:16]`; manifest mencatat `generator` Python 3.14.8); `has_hook` benar untuk semua event bila `init` tidak kosong | `controller::core_hook`, uji `tests/core_controllers.rs` | `a3afa7d` |
| `controller::no_feed_on_delete` (K5) | `pub fn no_feed_on_delete(doctype: &str) -> FrappeResult<bool>` dan `CoreController::no_feed_on_delete(&self) -> bool` | `delete.rs` (`insert_feed`) | `a3afa7d` |
| `comment.rs` (K6) | `CommentController` (sempit), `EVENTS`, `NOTIFY_CHANGE_TYPES`, `post_insert_is_noop` (bagian 7) | `builtin()` | `296bdd1` |
| `delete::delete_bulk` (**beda**) | `-> FrappeResult<Vec<String>>` (item gagal), kontrak awal `-> FrappeResult<()>`; tambahan `BulkStep`, `bulk_next`, `DELETE_DYNAMIC_LINKS`, `LOCKED_MESSAGE`, `submitted_message` | `delete_items` (S14) | `1b10670` |
| `defaults::new_doc_template` (**beda**) | parameter `meta: &DocMeta` (kontrak awal `&Arc<DocMeta>`); tambahan `new_child_template`, `new_doc_template_for` (K16) | `lifecycle::set_defaults`, `child::set_children_defaults` | `c587af4` |
| `validate_update_after_submit` (**beda tempat**) | di `docstatus.rs`, bukan `validate.rs` (kontrak awal: modul `validate`, S10) | `lifecycle::save` | `fe9dad2` |
| `links::get_invalid_links` (**beda**) | ada dan publik (kontrak awal: "tidak ada, batal") | `validate_links` | `83ca1c9` |
| `karat_http::pipeline::sanitize_guest_form_dict` (K7) | privat `async fn sanitize_guest_form_dict(ctx: &mut Ctx, spec: &MethodSpec) -> FrappeResult<()>` di `call_whitelisted`; `karat_core::html::sanitize_guest_form_dict` tetap sinkron (interfaces.md lama baris 379 menulis S13 memanggil fungsi sinkron itu langsung) | `call_whitelisted` | `2d8d021` |
| `single::update_single` | signature tetap; STUB S-DOC-07 (lama baris 413) dihapus, nilai list/dict nyata (K13) | lifecycle | `b6e682e` |
| `karat_core::ExcType` (K13) | `ArithmeticError`, `OverflowError` | `db.rs`, `child.rs`, `single.rs` | `b6e682e` |
| K16: `shadow::path_for_action` | `pub fn path_for_action(st: &DocState, action: &str) -> Path` | savedocs (S14) | `be100d1` |
| K16: `dispatch::set_tracer` | `pub type Tracer = fn(doctype: &str, ev: Event); pub fn set_tracer(t: Tracer) -> bool` | `tests/hook_order.rs` | `fe9dad2` |
| K16: `db::db_update_filtered` | `pub async fn db_update_filtered(ctx, doc: &Document, meta: &DocMeta, extra: &[(&str, Value)]) -> FrappeResult<()>`; juga `db_insert_opts(.., ignore_if_duplicate: bool)` (`c1670c8`) | `child::update_children` (DEV-25) | `d8d30e0` |
| K16: tambahan `child.rs` | `is_new`, `init_child`, `adopt`, `push_row`, `set_table`, `update_values`, `set_new_name_in_children`, `set_children_user_and_timestamp`, `set_children_docstatus`, `insert_children`, `ParentRef`, `delete_sql` (bagian 9) | lifecycle, `DocState::from_values`, `ops` | `6661958` |
| K16: `karat_auth::user::get_user_info_detached` | `pub async fn get_user_info_detached(ctx, name: &str) -> FrappeResult<Option<UserInfo>>` | sesi/token sebelum `getseries` (M3-D5) | `9c68534` |
| Gelombang 3 lain (bagian 9) | `version::get_diff` publik + `format.rs` (S11, `eb919d6`); `backlinks` dan `delete` (S12, `1b10670`); `karat_core::urls` (S12, `39b216e`); `ops::{run_method_on, RunResult, check_if_latest, not_callable}` dan `DocState::mark_client_keys` (S13, `73a0281`, `c1a992b`); `karat_desk::rest::{write, DocAttr, doc_attr, getattr_whitelisted, is_whitelisted_doc_method}` (S13); `karat_desk::client_write` dan `form::load::restore_masked` publik (S14, `5ec1b87`); `perm_write::copy_with_fieldlevel_read_permissions_masked` (S9, `85ec471`); `karat_difftest` `listdir_order` dan `FullRule` (S18) | | |
| `karat serve --db-max-connections` / env `KARAT_DB_MAX_CONNECTIONS` (K18, gelombang 4) | bawaan `karat_db::DEFAULT_MAX_CONNECTIONS` = 16, nilai nol/bukan angka ditolak saat start; diteruskan ke `AppConfig::db_max_connections` (sudah ada sejak M2) | harness difftest (pool 8) | `56905ba` |
| Gelombang 4: dbdiff penuh K17 (S15) | `karat_difftest::suite::{Exec, drive, gating_first, FullDbdiff, FullPoint, FullOutcome, Outcome}`; `main.rs:LiveExec`, `fn full_dbdiff(sides, cfg)` (dipakai juga subperintah `dbdiff`); `Runner::settle_oracle_jobs(&mut self) -> Result<(), String>`; opsi `--full-dbdiff` (`DIFFTEST_FULL_DBDIFF=1` di `scripts/difftest.sh`) | `scripts/difftest.sh`, `scripts/ci.sh` | `a1094f0` |
| Gelombang 4: uji paralel `--in-flight K` (K19, S15) | `ParallelArgs::in_flight: Option<usize>` (env `DIFFTEST_PARALLEL_IN_FLIGHT`); tanpa opsi = n request serentak seperti sebelumnya | pengukuran P1 dingin | `647decd` |
| Gelombang 4: review K22 (S20) | `ops::run_method_binding_error(kwargs: &Map<String, Json>) -> Option<FrappeError>` (`d1c05dd`); `backlinks::{ignored_for_cancel(v: Option<&Value>) -> FrappeResult<Vec<String>>, ignore_contains(v: Option<&Value>, doctype: &str) -> FrappeResult<bool>}` dan `DocFlags::ignore_linked_doctypes` **dihapus** (`f66b711`); `docstatus::validate_update_after_submit` menjadi `async` (**beda**, `966de1b`); `single::invalidate_after_tx` (`pub(crate)`, after-commit + after-rollback, `b3d4665`) | `lifecycle`, `delete`, `ops` | `d1c05dd`, `f66b711`, `966de1b`, `b3d4665` |
| Gelombang 4: review K22 (S21) | `karat_desk::client_write::{copy_read_dict(ctx, st: &DocState, opts: AsDict) -> FrappeResult<Map<String, Json>>, masked_as_dict(doc, metas, masked: &MaskedNames, opts) -> FrappeResult<Map<String, Json>>, bulk_update_docs(ctx, docs: &Json) -> FrappeResult<Json>}` (`pub(crate)`; D-4 diteruskan, bukan ditelan); `delete_items::{sorted_reverse, join_str}` (privat, tiruan `list.sort(reverse=True)` CPython 3.14 dan `", ".join`) | `rest/write.rs`, `client_write::response_dict`, `delete_items` | `4ca2254`, `40e854b`, `bf7a47c` |
| Gelombang 4: harness Gerbang 4 (L7-04, L7-05) | `suite::FullPoint` + `reset_next: Option<String>`, `since: usize`; `suite::Outcome::segments: Vec<FullOutcome>`; `pub fn suite::segments_summary(&[FullOutcome]) -> Vec<String>`; `Runner::secret_masks(&self) -> [Vec<(String, String)>; 2]`; parameter baru `tol: f64` di `dbdiff::{compare, full, full_table}` (cek pergeseran timestamp); `main.rs:full_dbdiff(sides, cfg, secrets)` | `main.rs`, `scripts/difftest.sh` (lewat `--full-dbdiff`) | `4113bca` |

**Direncanakan sesudah M3** (bukan kerja M3; dicatat supaya tidak hilang):

| Tambahan | Bentuk yang direncanakan | Pemakai | Kapan |
| --- | --- | --- | --- |
| `DocFlags::ignore_save_passwords` | `Option<IgnoreSavePasswords>` (`All` atau daftar fieldname), dihormati `_save_passwords` seperti `model/document.py:3479-3484` | promosi controller User (ADR 0004) | M5 |
