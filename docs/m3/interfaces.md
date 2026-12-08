# M3: antarmuka publik baru

Padanan [docs/m2/interfaces.md](../m2/interfaces.md) untuk M3: "panggil apa, di mana" untuk antarmuka yang dipakai
lintas tahap. Keputusan di [decisions.md](decisions.md), kepemilikan file di [owners.tsv](owners.tsv) dan
[plan.md](plan.md) bagian 3.

**Status: terkunci (tahap S1, 8 Desember 2026).** Bagian 1–6 dan tipe bagian 7 (`controller.rs`, `flags.rs`)
diimplementasikan S1 (kode di HEAD). Dispatcher bagian 7, bagian 8, dan bagian 9 adalah kontrak untuk gelombang 2–3:
signature yang harus dibuat tahap pemiliknya (fungsi yang sudah ada dan dipanggil lifecycle sudah ber-signature
kontrak, bagian 10). Perubahan signature hanya lewat laporan ke
orchestrator, lalu dicatat di bagian 11. Detail perilaku (urutan, pesan, SQL) tetap di catatan riset dan source
upstream; dokumen ini hanya bentuk.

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
    pub ignore_linked_doctypes: Vec<String>,  // check_no_back_links_exist / delete (ignore_linked_doctypes)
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
    pub fn plain(&mut self, doctype: &str) -> &mut Self;            // promosi eksplisit
    pub fn doc_event(&mut self, path: &str, h: DocEventHandler) -> &mut Self; // path bertitik dari manifest hooks
    pub fn status(&self, meta: &DocMeta) -> Status;
    pub fn doc_event_handler(&self, path: &str) -> Option<DocEventHandler>;
}
pub fn install(reg: ControllerRegistry) -> Result<(), Box<ControllerRegistry>>; // karat-cli, sekali
pub fn registry() -> &'static ControllerRegistry;                         // install atau builtin()
pub fn is_plain(meta: &DocMeta, use_: Use) -> bool;                       // = registry().status(meta).allows(use_)
pub async fn check_requested_name(ctx: &mut Ctx, requested: &str, meta: &DocMeta) -> FrappeResult<()>;
```

`status` urutannya: `ported`, `internal`, `plain` eksplisit, lalu aturan `Plain` bawaan (modul `Karat Fixtures`,
DocType kustom non-tree), selain itu `Unported`. `builtin()` di S1 mendaftarkan `Internal(&[Use::InternalInsert])`
untuk `Version` dan `Activity Log` (perilaku M2). S6 menambah `Deleted Document` dan `Comment` (`Internal`), handler
`doc_events["*"]`, dan manifest `data/core_controllers.v16.63.1.json`; S12 memakainya untuk hapus.

Dispatcher (S6, M3-D3):

```rust
// crates/karat-doc/src/dispatch.rs
/// Document.run_method + Document.hook: shadow::reach, status registri (Unported -> D-4 S-DOC-12 bila manifest
/// mencatat hook tidak kosong), controller, doc_events[dt][ev], doc_events["*"][ev]; nilai kembali dikomposisi
/// seperti add_to_return_value. Pagar S-DOC-08 tetap di guard.
pub async fn run_method(ctx: &mut Ctx, st: &mut DocState, ev: Event) -> FrappeResult<Option<Json>>;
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

// crates/karat-doc/src/docstatus.rs
pub fn docstatus_from_value(v: &Value) -> FrappeResult<i64>;   // DocStatus(value or 0), semantik int() (M3-D6)

// crates/karat-doc/src/single.rs
pub async fn update_single(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()>; // DELETE + INSERT per field, invalidasi

// crates/karat-doc/src/guard.rs
pub async fn check_save(ctx: &mut Ctx, meta: &DocMeta, use_: Use) -> FrappeResult<()>;   // ada (M1)
pub async fn check_delete(ctx: &mut Ctx, meta: &DocMeta) -> FrappeResult<()>;            // S6, dipakai S12
```

## 9. Fungsi lintas tahap

| Modul (pemilik) | Signature | Upstream |
| --- | --- | --- |
| `child` (S8) | `pub fn append(doc: &mut Document, metas: &Metas, parentfield: &str, value: Value) -> FrappeResult<usize>` (indeks baris) | `BaseDocument.append`, `_init_child` |
| | `pub fn extend(doc: &mut Document, metas: &Metas, parentfield: &str, values: Vec<Value>) -> FrappeResult<()>` | `BaseDocument.extend` |
| | `pub fn remove(doc: &mut Document, parentfield: &str, row_name: &str) -> bool` (nomori ulang `idx`) | `BaseDocument.remove` |
| | `pub fn set_parent_in_children(st: &mut DocState)` | `Document.set_parent_in_children` |
| | `pub async fn set_name_in_children(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()>` | `Document.set_name_in_children` |
| | `pub async fn set_children_defaults(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()>` | `_set_defaults` (child) |
| | `pub async fn update_children(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()>` (semua Table, varian DEV-25) | `Document.update_children`, `update_child_table` |
| `load` (S8) | `pub async fn get_doc(ctx, doctype, name, for_update: bool) -> FrappeResult<Option<Loaded>>` (ada; child `ORDER BY idx`, `FOR UPDATE` per Table) | `frappe.get_doc` |
| `perm_write` (S9) | `pub async fn validate_higher_perm_levels(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()>` | `Document.validate_higher_perm_levels` |
| | `pub async fn restore_masked_fields_from_db(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()>` | `_restore_masked_fields_from_db` |
| | `pub async fn check_transition_permission(ctx: &mut Ctx, st: &DocState, ptype: &str) -> FrappeResult<()>` | `_check_transition_permission` |
| | `pub async fn has_fieldlevel_read_restrictions(ctx: &mut Ctx, st: &DocState) -> FrappeResult<bool>` | `has_fieldlevel_read_restrictions` |
| | `pub async fn copy_with_fieldlevel_read_permissions(ctx: &mut Ctx, st: &DocState) -> FrappeResult<Document>` | `copy_with_fieldlevel_read_permissions` |
| `defaults` (S9) | `pub async fn new_doc_template(ctx, meta: &Arc<DocMeta>) -> FrappeResult<IndexMap<String, Value>>` (ada; + `:DocType`, list, cache) | `create_new.get_new_doc` |
| `links` (S9) | `pub async fn validate_links(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()>` (induk + child, `Row #N:`) | `Document._validate_links` |
| | `pub async fn get_invalid_links(ctx: &mut Ctx, doc: &mut Document, meta: &DocMeta, is_submittable: bool) -> FrappeResult<(Vec<String>, Vec<String>)>` (tidak ada, batal) | `BaseDocument.get_invalid_links` |
| `validate` (S10) | `pub async fn run_validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()>` (induk lalu tiap child) | `Document._validate` |
| | `pub fn validate_update_after_submit(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()>` | `Document.validate_update_after_submit` |
| `naming` (S7) | `pub async fn set_new_name(ctx: &mut Ctx, doc: &mut Document, meta: &DocMeta) -> FrappeResult<()>` (ada; `before_naming`/`autoname` controller dipanggil lifecycle lebih dulu) | `naming.set_new_name` |
| | `pub fn validate_name(doctype: &str, issingle: bool, name: &Value) -> FrappeResult<String>` (ada; + cabang int) | `naming.validate_name` |
| | `pub async fn revert_series_if_last(ctx: &mut Ctx, key: &str, name: &str, doc: Option<&Document>) -> FrappeResult<()>` | `naming.revert_series_if_last` |
| | `pub async fn update_naming_series(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()>` | `delete_doc.update_naming_series` |
| `db` (S7) | `pub async fn db_insert(ctx, doc: &mut Document, meta: &DocMeta) -> FrappeResult<()>`, `pub async fn db_update(ctx, doc: &Document, meta: &DocMeta) -> FrappeResult<()>` (ada; + error M3-D9) | `BaseDocument.db_insert/db_update` |
| `version` (S11) | `pub fn save_version<'a>(ctx: &'a mut Ctx, st: &'a DocState) -> BoxFuture<'a, FrappeResult<()>>` (ada; + child, amend, judul Link) | `Document.save_version` |
| `delete` (S12) | `pub struct DeleteOpts { pub force: bool, pub ignore_doctypes: Vec<String>, pub ignore_permissions: bool, pub ignore_on_trash: bool, pub ignore_missing: bool, pub delete_permanently: bool }` (+ `Default`) | `delete_doc` argumen |
| | `pub enum Deleted { Missing, Done }` | |
| | `pub async fn delete_doc(ctx: &mut Ctx, doctype: &str, name: &Value, opts: &DeleteOpts) -> FrappeResult<Deleted>` | `delete_doc.delete_doc` |
| | `pub async fn delete_dynamic_links(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<()>` (sebagai `Job`) | `delete_doc.delete_dynamic_links` |
| | `pub async fn delete_bulk(ctx: &mut Ctx, doctype: &str, items: Vec<String>) -> FrappeResult<()>` (commit per item) | `reportview.delete_bulk` |
| `backlinks` (S12) | `#[derive(Clone, Copy, PartialEq, Eq)] pub enum LinkMethod { Delete, Cancel }` | |
| | `pub async fn check_no_back_links_exist(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()>` (dilewati bila `flags.ignore_links`) | `Document.check_no_back_links_exist` |
| | `pub async fn check_if_doc_is_linked(ctx: &mut Ctx, st: &DocState, method: LinkMethod) -> FrappeResult<()>`, `check_if_doc_is_dynamically_linked` (sama) | `delete_doc.check_if_doc_is_linked` |
| `ops` (S13) | `pub enum NewDoc { Doc(DocState), AsDict }`; `pub async fn new_doc_with(ctx, doctype: &str, data: Map<String, Json>) -> FrappeResult<NewDoc>` | `frappe.new_doc(**kwargs)` |
| | `pub async fn get_doc_for_update(ctx, doctype: &str, name: &Json) -> FrappeResult<DocState>` | `frappe.get_doc(for_update=True)` |
| | `impl DocState { pub async fn update(&mut self, ctx: &mut Ctx, data: &Map<String, Json>) -> FrappeResult<()> }` | `Document.update` |
| | `pub async fn run_whitelisted(ctx, st: &mut DocState, method: &str, kwargs: Map<String, Json>) -> FrappeResult<Option<Json>>` | `Document.run_method` lewat `run_doc_method` |
| `karat_core::urls` (S12) | `get_url(ctx, uri)`, `slug(doctype)`, `get_url_to_form(ctx, dt, name)`, `get_link_to_form(ctx, dt, name, label)` | `utils/data.py` |
| `karat_core::json` (S12) | `pub fn as_json(v: &Json) -> String` (indent 1, `sort_keys`, `ensure_ascii`) | `frappe.as_json` |
| `karat_core::html` (S5) | `pub fn clean_html(html: &str) -> String`, `pub fn clean_email_html(html: &str) -> String`, `pub fn sanitize_svg(svg: &str) -> String` (ammonia 4.1.9, DEV-27) | `html_utils.clean_html`, `clean_email_html`, `sanitize_svg` |
| | `pub fn sanitize_html(html: &str) -> Result<String, JsonRecursionError>` (jalan pintas `is_json` lalu `has_html_tags` di dalamnya); `pub fn sanitize_html_with(html: &str, opts: SanitizeOpts<'_>) -> Result<String, JsonRecursionError>`; `#[derive(Default)] pub struct SanitizeOpts<'a> { pub always_sanitize: bool, pub disallowed_tags: Option<DisallowedTags<'a>> }`; `pub enum DisallowedTags<'a> { All, Tags(&'a [&'a str]) }`; `pub const COMMENT_DISALLOWED_TAGS: &[&str]` (`form`, `input`, `button`) | `html_utils.sanitize_html` (`linkify` tidak diwakili) |
| | `pub fn sanitize_guest_form_dict(form_dict: &mut Map<String, Json>) -> Result<(), JsonRecursionError>` (S-HTTP-11, dipanggil S13 setelah cek whitelist) | `frappe/__init__.py:is_whitelisted` |
| | `pub fn is_json_py(s: &str) -> Result<bool, JsonRecursionError>`, `pub fn check_json_py(s: &str) -> JsonCheck`; `pub enum JsonCheck { Valid, Invalid, TooDeep(JsonRecursionError) }`; `pub struct JsonRecursionError { pub container: JsonContainer }` + `impl From<JsonRecursionError> for FrappeError` (500 `RecursionError`, tanpa msgprint); `pub enum JsonContainer { Array, Object }`; `pub const PY_JSON_MAX_DEPTH: usize = 52145` (DEV-28) | `html_utils.is_json` (`json.loads` Python 3.14) |
| | `pub fn has_html_tags(s: &str) -> bool` (linear), `pub fn strip_html(text: &str) -> String`, `pub fn unescape_html(s: &str) -> String` | `html_utils.has_html_tags`, `utils/data.py:strip_html`, `html_utils.unescape_html` |
| `karat_core::pyrepr` (S5) | `pub enum PyArg { None, Bool, Int(i128), Float(f64), Str, Tuple, List, Dict, Exc { name, args } }` + `PyArg::exc(name, args)`, `PyArg::from_json(&Json)`, `From<&str/String/i64/i32/u16/f64/bool>` | objek Python |
| | `pub fn py_repr(v: &PyArg) -> String`, `pub fn py_repr_args(args: &[PyArg]) -> String` (`repr(tuple)`), `pub fn py_str_exc_args(args: &[PyArg]) -> String` (`str(e)`), `pub fn py_repr_str(s: &str) -> String`, `pub fn py_float_repr(f: f64) -> String` | `repr()`/`str()` CPython 3.14 (M3-D9) |
| `karat_desk::client_write` (S14) | `pub async fn insert_doc(ctx, doc: Map<String, Json>) -> FrappeResult<DocState>`, `pub async fn delete_doc(ctx, doctype: &str, name: &Json) -> FrappeResult<()>` (dipakai v2 S13) | `client.insert`/`client.delete` |

## 10. Titik penanda di `karat-doc`

Diisi S1 saat refactor (komentar `// M3 <tahap>: ...`). Tahap pemilik baris kanan mengisi fungsinya.

Semua di `crates/karat-doc/src/lifecycle.rs` kecuali disebut lain. Fungsi yang sudah dipanggil (kolom "Panggilan")
punya signature kontrak dan berisi perilaku M1/M2; tahap pemilik mengisinya tanpa mengubah pemanggil. Titik tanpa
panggilan adalah komentar di posisi upstream; S6 menambah panggilannya setelah fungsi pemiliknya ada.

| Tempat (fungsi) | Penanda / fungsi | Panggilan | Tahap |
| --- | --- | --- | --- |
| `set_defaults` | `defaults::new_doc_template` (`:DocType`, list, cache) | ada | S9 |
| `set_defaults` | `child::set_children_defaults` | belum | S8 |
| `set_user_and_timestamp` | timestamp dan docstatus baris child | belum | S6 |
| `docstatus` | `docstatus::docstatus_from_value` (M3-D6) | belum | S6 |
| `check_docstatus_transition` | submit/cancel/UAS (STUB S-DOC-04), `perm_write::check_transition_permission`, `backlinks::check_no_back_links_exist` | belum | S6, S9, S12 |
| `check_if_latest` | `load::get_doc` child `ORDER BY idx`, `FOR UPDATE` per Table | ada | S8 |
| `run_before_save_methods` | `dispatch::run_method` per action, `flags.ignore_validate` | belum | S6 |
| `run_post_save_methods` | `AfterCommit::Realtime` untuk `notify_update` (STUB S-DOC-09) | belum | S6 |
| `run_post_save_methods` | `version::save_version` | ada | S11 |
| `insert`, `save` | `guard::check_save` lewat cache/`karat_db::detached` (M3-D5) | ada | S6 |
| `insert` | `dispatch::run_method(BeforeInsert/BeforeNaming/Autoname)` | belum | S6 |
| `insert` | `naming::set_new_name` | ada | S7 |
| `insert`, `save` | `child::set_parent_in_children`, `child::set_name_in_children` | belum | S8 |
| `insert`, `save` | `perm_write::validate_higher_perm_levels` (STUB S-DOC-02) | ada | S9 |
| `save` | `perm_write::restore_masked_fields_from_db` | belum | S9 |
| `insert`, `save` | `validate::run_validate` | ada | S10 |
| `save` | `validate::validate_update_after_submit` (action `UpdateAfterSubmit`) | belum | S10 (fungsi), S6 (panggilan) |
| `insert`, `save` | `single::update_single` (STUB S-DOC-07) | belum | S6 |
| `insert`, `save` | `db::db_insert`/`db::db_update` (M3-D9) | ada | S7 |
| `insert` | `db_insert` baris child; `save`: `child::update_children` (DEV-25) | belum | S8 |
| `insert` | `follow_created_documents` (STUB S-DOC-04 → S-DOC-19) | ada | S6 |
| `links.rs:validate_links` | baris child `Row #N:`, Link ke Single, `fetch_from` (STUB S-DOC-04) | ada | S9 |
| `validate.rs:run_validate` | loop child, opsi Data, sanitasi, Password, `set_only_once` Table | ada | S10 |
| `controller.rs:ControllerRegistry::builtin` | `Deleted Document`, `Comment` (`Internal`), handler `doc_events["*"]` | ada | S6 |

## 11. Perubahan signature

Belum ada.

**Direncanakan (belum berlaku; keputusan 8 Desember 2026, ADR 0004 varian D+ dan U4).** Semuanya aditif: signature
yang sudah ada tidak berubah. Baris ini menjadi "berlaku" setelah kodenya masuk HEAD lewat tahap yang ditunjuk
[handoff-keputusan.md](handoff-keputusan.md) (K5, K6, K10).

| Tambahan | Bentuk yang direncanakan | Pemakai | Kapan |
| --- | --- | --- | --- |
| `ControllerRegistry::internal_with` | `pub fn internal_with(&mut self, doctype: &str, uses: &'static [Use], c: Arc<dyn DocController>) -> &mut Self;` `controller_for` menjalankan `c` untuk event yang diklaim `c.events()`; event inti lain tetap D-4 S-DOC-12. Enum `Status` tidak berubah: controller disimpan di peta terpisah registri dan dibaca lewat accessor baru (mis. `internal_controller(&str) -> Option<Arc<dyn DocController>>`) | S12 (controller Comment sempit untuk feed `Deleted`) | M3 |
| `DocFlags::internal_use` | `pub internal_use: Option<Use>` (bawaan `None`), menggantikan hardcode `st.meta().name == "Version"` di `lifecycle.rs` | S6/S11 (`save_version`), S12 (Deleted Document, feed Comment) | M3 |
| `CoreController` (field baru) | `init: Vec<String>`, `class_attrs: BTreeMap<String, Json>`, `properties: Vec<String>`, `fingerprints: BTreeMap<String, String>`; `has_hook` benar untuk semua event bila `init` tidak kosong; `pub fn no_feed_on_delete(doctype: &str) -> FrappeResult<bool>` | S12 (`insert_feed`), uji `core_controllers.rs` | M3 |
| `DocFlags::ignore_save_passwords` | `Option<IgnoreSavePasswords>` (`All` atau daftar fieldname), dihormati `_save_passwords` seperti `model/document.py:3479-3484` | promosi controller User | M5, bukan M3 |
