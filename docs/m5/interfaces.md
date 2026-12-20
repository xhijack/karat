# M5: antarmuka publik baru

Padanan [docs/m4/interfaces.md](../m4/interfaces.md) untuk M5: "panggil apa, di mana" untuk antarmuka yang dipakai
lintas tahap (M5-D1). Keputusan di [decisions.md](decisions.md), urutan kerja dan path pemilik di [plan.md](plan.md)
bagian 3 dan 9, kepemilikan yang dibaca alat commit di [owners.tsv](owners.tsv).

**Status: terkunci S1 (gelombang 1, 14 Desember 2026).** Sejak S1 selesai dokumen ini milik ORCH (M5-D1, M5-D22 d).
Perubahan signature hanya lewat orchestrator (permintaan di handoff tahap). Setiap gerbang mencocokkannya dengan HEAD
(grep `pub fn`/`pub async fn`/`pub struct`/`enum`, bukan ingatan) dan memperbaikinya lewat commit `-s G<n>` (pelajaran
K16).

Penanda setiap bagian:

- **[HEAD]**: signature ada di kode pada HEAD `7d23230` (kerangka S1 `d71f456` dan DEV-46 `7d23230`).

**Dicocokkan G1 (14 Des 2026) dengan HEAD sesudah gelombang 1** (grep nama dan argumen setiap `fn`/`struct`/`enum`
bagian 1-9): semua signature terkunci bagian 1-8 ada di kode dengan nama, urutan argumen, dan tipe kembali yang sama,
kecuali dua perubahan yang dicatat di tempatnya: `karat_zxcvbn::zxcvbn` mengembalikan `Result` (K-M5-10, bagian 6)
dan bentuk nyata harness S2/S3 (bagian 9, teks lama memang indikatif). Penanda [penyedia gel. 1] bagian 1-9 kini
berarti [HEAD]. Tambahan aditif penyedia gelombang 1 ada di bagian 11.

**Dicocokkan ulang ORCH pra-gelombang 2 (14 Des 2026 malam, review G1 G1A-3 dan G1D-4, K-M5-20)** dengan HEAD
`5aec491` (grep `pub`/`fn`/`enum` di berkas yang disebut): bagian 2 kini menyatakan pengulangan sesudah commit dan
rollback sudah diantre `clear_user_cache`/`clear_doctype_cache` sendiri; bagian 5 menyebut pemanggil pertama
`clear_doctype_cache` di jalur tulis S16 (K-M5-24); bagian 6 memuat `ZxcvbnError::Internal`; bagian 11 menandai tiga
nama yang privat di HEAD. Signature lain bagian 1-11 tidak berubah sejak pencocokan G1 (commit kode sesudah G1 hanya
`ControllerRegistry::status` G1E-1 dan badan antrean Inline G1C-1, tanpa perubahan signature publik). Cek grep
semua `pub fn`/`struct`/`enum`/`trait` di blok kode: yang belum ada di `crates/` hanya nama bagian 10 [teks gel. 2]
(`log_error_with`, `LogErrorArgs`, `update_global_search`, `add_docshare`, `DocShareArgs`, `follow_document`,
`enqueue_create_notification`, `get_definition`, `DbTable`, `sql_ddl`, `updatedb`, `validate_fields_for_doctype`),
sesuai penandanya (penyedia gelombang 2).
- **[penyedia gel. 1]**: dikunci sebagai teks; tahap penyedia meng-commit signature ini di commit pertamanya (≤ 30
  menit, M5-D7 a) dengan badan sementara (jalur D-4 baris stub yang ada, atau galat bertipe), lalu mengisi badannya.
  Penyedia boleh menambah field/varian/method ber-bawaan secara aditif; mengubah nama, urutan argumen, atau tipe
  kembali lewat ORCH.
- **[teks gel. 2]**: antarmuka gelombang 2 yang dikunci sebagai teks tanpa kode (M5-D1 g), karena path-nya milik tahap
  penyedia gelombang 2. Aturan sama dengan [penyedia gel. 1].

Konvensi umum: semua fungsi async memakai `&mut Ctx` (`karat_core::Ctx`) dan mengembalikan `FrappeResult<_>`
(`karat_core::FrappeResult`) kecuali disebut lain; nama konsep mengikuti Frappe; setiap fungsi menyebut padanan
`path:fungsi` upstream di dok komentarnya.

## 1. Antrean job: `karat_core::jobs` (M5-D1 a, M5-D9) [HEAD], badan S5/S10

Berkas `crates/karat-core/src/jobs.rs` (kerangka S1, badan S5; antrean Redis S10).

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QueueName { Short, Default, Long }
impl QueueName {
    pub const ALL: [QueueName; 3];
    pub fn as_str(self) -> &'static str;
    pub fn parse(name: &str) -> Option<QueueName>;   // None = ditolak `validate_queue`
    pub fn default_timeout(self) -> u64;             // 300/300/1500 (`get_queues_timeout`)
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct JobId(pub String);                        // `create_job_id`: "<site>||<job_id ':'->'|'>" atau "<site>||<uuid4>"

#[derive(Debug, Clone, PartialEq)]
pub struct EnqueueRequest {                          // argumen `frappe.enqueue(...)`
    pub method: Cow<'static, str>,
    pub queue: QueueName,
    pub timeout: Option<u64>,
    pub event: Option<String>,
    pub is_async: bool,
    pub job_name: Option<String>,
    pub now: bool,
    pub enqueue_after_commit: bool,
    pub at_front: bool,
    pub job_id: Option<String>,                      // mentah, sebelum `create_job_id`
    pub deduplicate: bool,
    pub at_front_when_starved: bool,
    pub kwargs: Map<String, Json>,
}
impl EnqueueRequest { pub fn new(method: impl Into<Cow<'static, str>>) -> Self; } // nilai bawaan signature upstream

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobEnvelope {                             // isi hash `<db>|karat:jobs:job:<id>` field `envelope`
    pub id: JobId, pub site: String, pub method: String, pub queue: QueueName, pub timeout: u64,
    pub event: Option<String>, pub job_name: Option<String>, pub is_async: bool, pub at_front: bool,
    pub user: String, pub kwargs: Map<String, Json>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct JobInfo {                                 // `frappe.local.job`, di `ctx.ext` Ctx job
    pub id: JobId, pub site: String, pub method: String, pub job_name: Option<String>,
    pub queue: QueueName, pub kwargs: Map<String, Json>, pub user: String,
}

pub trait JobQueue: Send + Sync + 'static {          // `Arc<dyn JobQueue>` di `ctx.ext` (pola RealtimeSink)
    /// Langkah 1-13 jobs.md 2.1 (dedup, create_job_id, now/call_directly, _check_queue_size -> QueueOverloaded 503,
    /// enqueue_after_commit -> AfterCommit::Enqueue lalu Ok(None)).
    fn enqueue<'a>(&'a self, ctx: &'a mut Ctx, req: EnqueueRequest)
        -> BoxFuture<'a, FrappeResult<Option<JobId>>>;
    /// Dorong envelope tervalidasi tanpa cek ulang (enqueue_after_commit sesudah commit; job_id sama menimpa, V1).
    fn push<'a>(&'a self, site: &'a Site, env: JobEnvelope) -> BoxFuture<'a, FrappeResult<()>>;
}

pub fn queue_missing(method: &str) -> FrappeError;   // galat komposisi bila JobQueue tidak terpasang
```

`Ctx` (`crates/karat-core/src/ctx.rs`):

```rust
impl Ctx {
    pub async fn enqueue(&mut self, req: EnqueueRequest) -> FrappeResult<Option<JobId>>; // -> JobQueue di ctx.ext
    pub fn job(&self) -> Option<&JobInfo>;                                               // frappe.local.job
}
```

Tanpa `JobQueue` terpasang `Ctx::enqueue` gagal dengan `queue_missing` (galat komposisi bertipe, tidak pernah
fail-open). S5 memasang antrean bawaan lewat komposisi (`KARAT_JOBS_BACKEND=inline`, eksekusi in-process sesudah commit
seperti DEV-29 sekarang); S10 membalik bawaan ke `redis` dalam satu commit peralihan (M5-D9 g).

[penyedia gel. 1] S5, `crates/karat-core/src/request.rs`: `impl RequestHead { pub fn none() -> Self; pub fn is_none(&self)
-> bool; }` (Ctx job tanpa request; `frappe.request` = None).

[penyedia gel. 1] S5, `crates/karat-jobs/src/testing.rs`: `pub async fn drain(ctx: &mut Ctx) -> FrappeResult<usize>`
(jalankan semua job antrean Inline milik site `ctx` sampai kosong, kembalikan jumlah job; untuk uji).

## 2. Antrean after-commit M5 (M5-D1 a, M5-D11 a) [HEAD]

`crates/karat-core/src/after_commit.rs`:

```rust
pub enum AfterCommit {
    Realtime(Realtime),
    Job(Job),               // tetap: callback in-process (DEV-29; dipersempit S10)
    Enqueue(JobEnvelope),   // M5: enqueue_after_commit; dibuang saat rollback
    Invalidate(Invalidate),
    Fs(FsUndo),
}
pub enum Invalidate {
    Bus(Invalidation),
    Keys(Vec<String>),
    UserCache(Option<String>),     // M5: ulang clear_user_cache(user) sesudah commit/rollback; None = semua user
    DoctypeCache(Option<String>),  // M5: ulang clear_doctype_cache(doctype) sesudah commit/rollback; None = semua
}
```

Pemakaian (M5-D11 a; dikoreksi review G1 G1A-3 c): panggil `karat_auth::session::clear_user_cache`/
`clear_user_cache_all` atau `karat_meta::cache::clear_doctype_cache`/`clear_doctype_cache_all` di titik upstream
(sebelum commit). Pengulangan sesudah commit dan sesudah rollback sudah otomatis: fungsi itu sendiri mengantre
`ctx.db.after_commit(AfterCommit::Invalidate(..))` dan `ctx.db.after_rollback(AfterRollback::Invalidate(..))` lewat
`queue_repeat` (`crates/karat-auth/src/session.rs`, `crates/karat-meta/src/cache.rs`). Pemanggil **tidak** mengantre
`Invalidate::UserCache`/`DoctypeCache` sendiri: `AfterCommitQueue::push` tidak men-dedup, jadi antrean manual
mengulang SCAN atau query parent dua kali per commit. Varian `Invalidate::{UserCache, DoctypeCache}` tetap ada untuk
runner dan jembatan `after_commit_cache`.

Lengan runner `crates/karat-http/src/after_commit.rs` (juga di flush per commit `CommitFlush`, sama dengan callback
`frappe.db.after_commit` upstream):

```rust
// crates/karat-http/src/after_commit_jobs.rs (badan S5, lalu S10)
pub async fn push_after_commit(ctx: &mut Ctx, env: JobEnvelope);       // -> JobQueue::push; galat dicatat
// crates/karat-http/src/after_commit_cache.rs (badan S7)
pub async fn clear_user_cache(ctx: &mut Ctx, user: Option<&str>);       // kerangka: no-op
pub async fn clear_doctype_cache(ctx: &mut Ctx, doctype: Option<&str>); // kerangka: no-op
```

`karat-http` tidak bergantung pada `karat-auth`/`karat-meta`; S7 memakai jembatan (pola `PermBridge`/`AuthEvents`)
atau fungsi tingkat `karat-db`/`karat-core` untuk badan kedua fungsi itu, tanpa mengubah signature di atas.

## 3. Registri job dan rate limit: `karat_http::registry` (M5-D1 a, e) [HEAD]

```rust
pub type JobHandler =
    for<'a> fn(&'a mut Ctx, Map<String, Json>) -> BoxFuture<'a, Result<Option<Json>, FrappeError>>;
#[derive(Clone)]
pub struct JobSpec { pub method: String, pub handler: JobHandler }
impl JobSpec { pub fn new(method: &str, handler: JobHandler) -> Self; }
impl Registry {
    pub fn job(&mut self, spec: JobSpec) -> &mut Self;                  // duplikat -> RegistryError::DuplicateJob
    pub fn get_job(&self, method: &str) -> Option<&Arc<JobSpec>>;
}

pub type RateLimitFn = for<'a> fn(&'a mut Ctx) -> BoxFuture<'a, Result<u64, FrappeError>>;
#[derive(Clone, Copy)]
pub enum Limit { Fixed(u64), Dynamic(RateLimitFn) }
#[derive(Debug, Clone, Copy)]
pub struct RateLimit {           // `frappe/rate_limiter.py:rate_limit(key, limit, seconds, methods, ip_based,
    pub key: Option<&'static str>,                                     //   endpoint, user_based)`
    pub limit: Limit,
    pub seconds: u64,
    pub methods: Option<&'static [&'static str]>,                      // None = "ALL"
    pub ip_based: bool,
    pub user_based: bool,
    pub endpoint: Option<&'static str>,
}
impl Default for RateLimit { /* limit 5, seconds 86400, methods ALL, ip_based true */ }
pub struct MethodSpec { /* ..., */ pub rate_limit: Option<RateLimit> } // bawaan None
impl MethodSpec { pub fn rate_limit(self, rl: RateLimit) -> Self; }
```

Penegakan `rate_limit` (S8): `call_bind` dipecah (fase 1 `get_newargs` + `transform_parameter_types` -> cek rate limit
-> fase 2 binding CPython -> handler); tanpa request HTTP (job) cek dilewati; kunci `<db>|rl:<counter>:<identity>:<seconds>`.
[penyedia gel. 1] S8, `crates/karat-http/src/rate_limit.rs`: `pub async fn check(ctx: &mut Ctx, spec: &MethodSpec, rl:
&RateLimit) -> FrappeResult<()>`; `crates/karat-http/src/rate_limiter.rs`: `pub struct RateLimiter` dengan `pub fn
from_conf(conf: &Json, now: ...) -> FrappeResult<Option<RateLimiter>>`, `apply`, `update`, `headers` (`conf.rate_limit`,
`frappe/rate_limiter.py:RateLimiter`).

## 4. Controller dokumen dan child/field virtual (M5-D1 c, M5-D12) [HEAD], badan S7

`crates/karat-doc/src/controller.rs`:

```rust
pub trait DocController: Send + Sync + 'static {
    // ... events, run, storage, methods (M3) ...
    fn init(&self, _st: &mut DocState) {}                                   // `__setup__` (init_from_dict, load_from_db)
    fn perm_log_options(&self, _st: &DocState, _ev: Event) -> Option<PermLogOptions> { None }
    fn db_insert<'a>(&'a self, ctx: &'a mut Ctx, st: &'a mut DocState, ignore_if_duplicate: bool)
        -> BoxFuture<'a, FrappeResult<()>>;                                 // bawaan: db::db_insert_opts(meta induk)
}
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PermLogOptions {      // `insert_perm_log(..., for_doctype, for_document, fields)`
    pub for_doctype: Option<&'static str>,
    pub for_document: Option<String>,
    pub fields: Option<&'static [&'static str]>,                            // None = semua field
}
```

S7 memasang pemanggilan `init` (`DocState::new_doc`/`from_values`/`from_dict`/`load`), kait `db_insert` di
lifecycle insert induk, dan pembacaan `perm_log_options` di `doc_events.rs:make_perm_log` (juga `after_delete`).
`perm_log_options` mengembalikan `None` untuk kelas tanpa `get_permission_log_options` maupun bila upstream memasang
`self._no_perm_log = True`.

`crates/karat-doc/src/virtuals.rs`:

```rust
pub type VirtualChildFn =
    for<'a> fn(&'a mut Ctx, &'a Document) -> BoxFuture<'a, FrappeResult<Vec<Document>>>;
pub type VirtualFieldFn = for<'a> fn(&'a mut Ctx, &'a Document) -> BoxFuture<'a, FrappeResult<Value>>;
#[derive(Default, Clone)]
pub struct VirtualRegistry { /* (doctype, fieldname) -> fn */ }
impl VirtualRegistry {
    pub fn builtin() -> Self;
    pub fn child(&mut self, doctype: &str, fieldname: &str, f: VirtualChildFn) -> &mut Self;
    pub fn field(&mut self, doctype: &str, fieldname: &str, f: VirtualFieldFn) -> &mut Self;
    pub fn get_child(&self, doctype: &str, fieldname: &str) -> Option<VirtualChildFn>;
    pub fn get_field(&self, doctype: &str, fieldname: &str) -> Option<VirtualFieldFn>;
}
```

Pemakai: S7 (`User.active_sessions`, child `User Session Display`; diabaikan saat simpan), S11 (`Scheduled Job
Type.next_execution`). Field/child virtual lain tetap D-4 (S-DOC-16).

[penyedia gel. 1] S7:

```rust
// crates/karat-doc/src/perm_log.rs (dipindah dari report.rs; boleh `pub use crate::controller::PermLogOptions`)
pub async fn insert_perm_log(ctx: &mut Ctx, st: &DocState, before: Option<&Document>, opts: &PermLogOptions)
    -> FrappeResult<()>;                                  // `permission_log.py:insert_perm_log`
// crates/karat-desk/src/misc/notifications.rs (method whitelisted, MethodHandler)
fn get_open_count<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult>; // `desk/notifications.py:get_open_count`
pub fn register(reg: &mut Registry);
```

`get_open_count` memakai `karat_doc::naming::name_comparable` atas argumen `name` sebelum memuat dokumen (DEV-46,
review pembuka R0A-3).

## 5. Cache dan invalidasi (M5-D1 d, M5-D11) [penyedia gel. 1] S7

```rust
// crates/karat-auth/src/session.rs (sudah ada: clear_user_cache(ctx, user))
pub async fn clear_user_cache_all(ctx: &mut Ctx) -> FrappeResult<()>; // `clear_user_cache()` tanpa user: 17 hash utuh,
                                                                      // defaults::*, lalu clear_global_cache
// crates/karat-meta/src/cache.rs (sudah ada: clear_doctype_cache(ctx, doctype) -> Result<(), MetaError>)
pub async fn clear_global_cache(ctx: &mut Ctx) -> Result<(), MetaError>; // `cache_manager.py:clear_global_cache`
// crates/karat-core/src/cache.rs
impl SiteCache {
    /// `frappe.clear_cache()` penuh: hapus semua `<db>|*` kecuali `persistent` (pola glob padanan
    /// `persistent_cache_keys` + `karat:jobs:*`/`karat:sched:*`); tidak pernah FLUSHALL.
    pub async fn clear_site(&self, persistent: &[&str]) -> Result<u64, CacheError>;
}
pub const PERSISTENT_CACHE_KEYS: &[&str];                             // daftar pola persisten Karat (satu sumber)
```

Pemanggil `clear_doctype_cache` di jalur tulis (dicocokkan G2, 15 Des 2026): sejak S15 `3d84124`
`karat_doc::custom_docperm::on_update` memanggil `karat_meta::cache::clear_doctype_cache(ctx, parent)` (Permission
Manager `add`/`update`/`remove`, `frappe.client.set_value`/REST Custom DocPerm), dan sejak `261e5ae`
`karat_meta::cache::clear_site_cache` untuk Custom DocPerm tanpa `parent` (`frappe.clear_cache()` penuh); proses lain
memakai aturan baru sesudah pesan invalidasi (`perm_two_appstate.rs:custom_docperm_permission_manager_lintas_proses`).
Selain itu hanya definisi, jembatan internal (`repeat_doctype_cache`), dan lengan runner `after_commit.rs`. Kewajiban
C14 S16 (`on_update` Custom Field/Property Setter/Customize Form, K-M5-24, review G1 G1A-3 b) tidak berubah. L1 meta: subscriber yang tersambung
ulang membuang seluruh L1; TTL 600 detik dan batas 1.024 kunci (M5-D11 c).

## 6. Password dan pembatasan login (M5-D1 e, M5-D14)

[HEAD] `crates/karat-doc/src/flags.rs`:

```rust
pub struct DocFlags { /* ..., */ pub ignore_save_passwords: IgnoreSavePasswords }
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum IgnoreSavePasswords { #[default] No, All, Fields(Vec<String>) }
```

Kerangka: bawaan `No`, belum dibaca `validate.rs:save_passwords_doc`; penegakan (induk dan child) S8.

[penyedia gel. 1] S6:

```rust
// crates/karat-zxcvbn/src/lib.rs (port zxcvbn-python 4.5.0)
pub fn zxcvbn(password: &str, user_inputs: &[String]) -> Result<Strength, ZxcvbnError>; // K-M5-10
pub enum ZxcvbnError {
    Python { exc_type: &'static str, message: String }, // galat yang juga dilempar upstream: IndexError untuk
        // password kosong, ValueError untuk digit diikuti newline (`matching.py`), batas panjang
    Internal(String), // data terbangkit rusak atau invarian internal (bug Karat, bukan perilaku upstream); pemanggil
        // (`password_policy.rs`) menjadikannya 500 internal (review G1 G1D-4)
}
pub struct Strength { /* score, guesses, guesses_log10, sequence, crack_times_seconds, crack_times_display,
                         feedback, calc_time */ }
impl Strength { pub fn to_python_json(&self) -> serde_json::Value; } // bentuk dict Python, repr float
// crates/karat-auth/src/password_policy.rs
pub async fn test_password_strength(ctx: &mut Ctx, password: &str, user_inputs: Option<&[Json]>)
    -> FrappeResult<Json>;                         // `utils/password_strength.py:test_password_strength` (+ feedback)
pub fn handle_password_test_fail(ctx: &mut Ctx, feedback: &Json) -> FrappeError; // `user.py:handle_password_test_fail`
// method `frappe.core.doctype.user.user.test_password_strength` (allow_guest) didaftarkan S6
```

[penyedia gel. 1] S8:

```rust
// crates/karat-auth/src/tracker.rs (`auth.py:LoginAttemptTracker`)
pub struct LoginAttemptTracker { /* key, max_failed, lock_interval */ }
impl LoginAttemptTracker {
    pub async fn for_user_and_ip(ctx: &mut Ctx, user: &str) -> FrappeResult<Vec<LoginAttemptTracker>>;
    pub async fn is_user_allowed(&self, ctx: &mut Ctx) -> FrappeResult<bool>;
    pub async fn add_failure_attempt(&self, ctx: &mut Ctx) -> FrappeResult<()>;
    pub async fn add_success_attempt(&self, ctx: &mut Ctx) -> FrappeResult<()>;
}
// crates/karat-doc/src/password.rs
pub async fn get_password(ctx: &mut Ctx, doc: &Document, fieldname: &str, raise_exception: bool)
    -> FrappeResult<Option<String>>;               // `Document.get_password` (is_dummy_password, InvalidToken)
// crates/karat-auth/src/password.rs
pub async fn update_password(ctx: &mut Ctx, user: &str, pwd: &str, logout_all_sessions: bool)
    -> FrappeResult<()>;                           // `utils/password.py:update_password` (hash + upsert __Auth)
```

`karat_auth::user::update_password(ctx, user, hash)` (M2, hash yang sudah dihitung) tetap ada; versi baru di atas
menghitung hash sendiri.

## 7. Nama bukan str (DEV-46) [HEAD]

`crates/karat-doc/src/naming/mod.rs`:

```rust
pub fn name_comparable(meta: &DocMeta, name: &Value) -> bool; // Str sah; Int/Float/Json(Bool) hanya autoincrement
pub fn auth_name(meta: &DocMeta, name: &Value) -> Value;      // angka -> teks untuk query `__Auth` (DocType ber-name teks)
```

Dipakai `delete::delete_doc` (per nama, sebelum `exists`), `validate.rs:save_passwords_doc` (`DELETE __Auth`). Tahap
yang menulis jalur baru dengan argumen `name` dari klien memakainya: S7 `get_open_count`, S14
`assign_to.remove`/`remove_multiple` (DEV-46 diperluas, plan bagian 6).

## 8. CLI dan config site (M5-D1 b, M5-D15) [penyedia gel. 1] S5

```rust
// crates/karat-cli/src/lib.rs (karat-cli menjadi lib + bin)
pub struct GlobalOpts { pub site: Option<String>, pub sites: PathBuf, pub apps: PathBuf, pub verbose: bool, pub force: bool }
// crates/karat-cli/src/sites.rs
pub fn get_sites(opts: &GlobalOpts) -> Result<Vec<String>, CliError>; // `bench_helper.py:get_sites`: all/nama/FRAPPE_SITE/default_site
pub struct SiteRunner { /* Sites, Registry komposisi karat serve, clock */ }
impl SiteRunner {
    pub async fn new(opts: &GlobalOpts) -> Result<SiteRunner, CliError>;
    /// Ctx latar Administrator (`RequestHead::none()`), bridge dan Dispatcher terpasang; commit bila Ok, rollback bila Err.
    pub async fn run<T, F>(&self, site: &str, f: F) -> Result<T, CliError>
    where F: for<'a> FnOnce(&'a mut Ctx) -> BoxFuture<'a, FrappeResult<T>> + Send, T: Send;
}
// crates/karat-core/src/config.rs
pub fn update_site_config(site_dir: &Path, key: &str, value: Json) -> Result<(), ConfigError>;
    // `installer.py:update_site_config` (kunci berkas locks/site_config.lock, "None" -> hapus, tulis atomik)
```

Dipakai S10 (`karat worker`), S11/S20 (scheduler, `activate_scheduler`), S21/S22 (backup, restore, perintah admin).

## 9. Harness gelombang 1 (M5-D1 f) [penyedia gel. 1] S2, S3

Bentuk nyata di HEAD (dicocokkan G1; teks indikatif sebelumnya diganti, rincian di handoff-s02.md bagian 1):

```rust
// crates/karat-difftest/src/schema.rs (S2)
pub struct SchemaDump { pub tables: BTreeMap<String, TableSchema>, pub objects: BTreeSet<String> }
impl SchemaDump {
    pub async fn load(conn: &mut MySqlConnection, db: &str) -> Result<SchemaDump, DbError>;
    pub fn diff(&self, other: &SchemaDump) -> Vec<SchemaDelta>;   // A = self
    pub fn fingerprints(&self) -> BTreeMap<String, String>;       // FNV-1a 64-bit per tabel
    pub fn combined_fingerprint(&self, prefix: &str) -> Option<String>;
    pub fn non_transactional(&self) -> BTreeSet<String>;
}
pub enum SchemaDelta { TableOnly, TableAttr, ColumnOnly, ColumnDef, ColumnOrder, IndexOnly, IndexDef, ObjectOnly /* ..data */ }
// crates/karat-difftest/src/dbdiff.rs (S2)
pub enum TableAction { Skip, Dml, Rebuild, Sequence, Fail(String) }
pub fn plan_reset(now: &DbFacts, pristine: &DbFacts) -> Vec<(String, TableAction)>;
pub async fn reset_db(admin: &mut MySqlConnection, target: &str, p: &Pristine) -> Result<ResetStats, ResetError>;
pub async fn verify_reset(admin: &mut MySqlConnection, target: &str, p: &Pristine) -> Result<(), ResetError>;
pub enum ResetError { Db, Refused, BadTarget, Plan, Verify /* ..data */ }
// crates/karat-difftest/src/jobs_karat.rs (S3; badan S10)
pub trait KaratJobsProbe: Send + Sync {
    fn pending<'a>(&'a self) -> BoxFuture<'a, Result<u64, String>>; // job Karat antre + berjalan, satu pembacaan
    fn label(&self) -> String;
}
```

Subperintah `karat-difftest reset-db [--verify-only]` dan `karat-difftest schema`; field skenario `ddl: bool` dan langkah
`dbdiff (skema)`; target OE runner `DIFFTEST_ORACLE_KIND=oe` dengan `DIFFTEST_ORACLE_DB`/`_REDIS`/`_FILES` (M5-D18 h);
pagar oracle hidup (tanpa token jendela -> TIDAK-DIJALANKAN); aturan tabel `scenarios/write/dbdiff.yaml` field `decrypt_invalid: [token]`
(`TableRule::decrypt_invalid`, G1 aditif: token Fernet literal dari kunci lain dibandingkan literal, `docs/difftest.md`). E2E (`e2e/tests/helpers.ts`, S3): `requireRestoredRun()`,
`secondBrowser()`, `eventually(fn, ms)`, `waitListLoaded(page, doctype)`. `scripts/oracle-sandbox.sh
{serve,worker,socketio,exec,backup,restore,heartbeat,down}` (S2; port dari `SANDBOX_HTTP_PORT`/`SANDBOX_REDIS_PORT`/
`SANDBOX_SOCKETIO_PORT`, bind 127.0.0.1). `KARAT_JOBS_BACKEND={inline,redis}` (S5, dibalik S10). Semafor
`scripts/res-lock.sh` (bootstrap ORCH, [HEAD]). Bentuk Rust di bagian ini indikatif: penyedia menetapkan signature
tepat di commit pertama dan mencatatnya di handoff; konsumen (S1, S8, gelombang 2) membaca handoff penyedia, bukan
menebak.

## 10. Antarmuka gelombang 2 [teks gel. 2] (M5-D1 g)

Dikunci sebagai teks; penyedia meng-commit signature di commit pertamanya, badan sementara lewat jalur D-4 baris stub
yang ada.

```rust
// S9: crates/karat-doc/src/error_log.rs (perluasan; log_error(ctx, title, err) M4 tetap ada)
pub struct LogErrorArgs<'a> {           // `utils/error.py:log_error(title, message, reference_doctype, reference_name,
    pub title: Option<&'a str>,         //   *, defer_insert)`; metadata http_request/background_job DEV-37
    pub message: Option<String>,
    pub reference_doctype: Option<&'a str>,
    pub reference_name: Option<&'a str>,
    pub defer_insert: bool,
}
pub async fn log_error_with(ctx: &mut Ctx, args: LogErrorArgs<'_>) -> FrappeResult<Option<String>>; // nama Error Log
// S9: crates/karat-doc/src/global_search.rs
pub async fn update_global_search(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()>; // `global_search.py:update_global_search`
// S14: crates/karat-doc/src/share.rs
pub struct DocShareArgs { pub read: bool, pub write: bool, pub submit: bool, pub share: bool, pub everyone: bool, pub notify: bool }
pub async fn add_docshare(ctx: &mut Ctx, doctype: &str, name: &str, user: Option<&str>, args: DocShareArgs,
    ignore_permissions: bool) -> FrappeResult<Document>;   // `share.py:add_docshare`
// S14: crates/karat-doc/src/collab/notification.rs dan collab/follow.rs
pub async fn enqueue_create_notification(ctx: &mut Ctx, users: &[String], doc: &Json) -> FrappeResult<()>;
                                                           // `notification_log.py:enqueue_create_notification`
pub async fn follow_document(ctx: &mut Ctx, doctype: &str, doc_name: &str, user: &str) -> FrappeResult<Option<Document>>;
                                                           // `document_follow.py:follow_document`
// S12: crates/karat-db/src/schema/
pub fn get_definition(fieldtype: &str, precision: Option<&str>, length: Option<i64>, options: Option<&str>)
    -> Option<String>;                                     // `database/schema.py:get_definition`
pub struct DbTable { /* doctype, meta kolom, kolom DB terbaca, perubahan */ }
pub async fn sql_ddl(ctx: &mut Ctx, sql: &str) -> FrappeResult<()>;   // commit, after-commit, lalu DDL (M5-D10 b)
// S12: crates/karat-meta/src/schema.rs
pub async fn updatedb(ctx: &mut Ctx, doctype: &str) -> FrappeResult<()>; // `mariadb/database.py:updatedb`
// S13: crates/karat-doc/src/doctype_validate.rs
pub async fn validate_fields_for_doctype(ctx: &mut Ctx, doctype: &str) -> FrappeResult<()>;
                                                           // `doctype.py:validate_fields_for_doctype` (31 pemeriksaan)
```

Catatan HEAD (S12, dicocokkan G2): `get_definition` tidak meresolusi Link ke DocType UUID karena `karat-db` tanpa meta
(M5-D10 a); `options` diterima tetapi tidak mengubah hasil. Jalur skema memakai `ColumnSpec::link_is_uuid` yang diisi
`karat_meta::schema::table_spec`, dengan `get_definition_resolved(fieldtype, precision, length, link_is_uuid)` sebagai
fungsi tingkat rendah. Semua signature di blok di atas cocok dengan HEAD `4eb86c7` (nama, urutan argumen, tipe kembali).

Pemakai lintas tahap gelombang 2–3: `log_error_with` (S10 job gagal, S11 SJT, S17 email selamat datang, S20),
`update_global_search` (S14 ToDo, S17 User/Contact, S16), `add_docshare` (S17 `share_with_self`, S19),
`enqueue_create_notification` (S14 assign, S19 mention), `follow_document` (S14, S19), `get_definition`/`DbTable`/
`sql_ddl`/`updatedb` (S16 Customize Form, Custom Field, Property Setter), `validate_fields_for_doctype` (S16).

## 11. Tambahan aditif gelombang 1 di HEAD (dicocokkan G1, 14 Des 2026)

Tidak ada signature terkunci yang berubah selain bagian 6 (K-M5-10) dan 9. Rincian per baris dan padanan upstream ada
di handoff penyedia; daftar di bawah adalah nama yang boleh dipakai gelombang 2 tanpa menebak.

- S5 (`docs/m5/handoff-s05.md` bagian 1): `RequestHead::{none, is_none}`; `karat_core::jobs::{run_enqueue,
  create_job_id, uuid4, JobStatus, validate_queue, max_queued_jobs}` dan konstanta `RQ_*`, `MAX_QUEUED_JOBS`,
  `QUEUE_STARVATION_THRESHOLD`; primitif `JobQueue::{job_status, delete_job, queue_len, site_count, call_now,
  push_now, defer_after_commit, after_push}` (S10 wajib mengisi `job_status`, `delete_job`, `queue_len`, `call_now`,
  `site_count` di antrean Redis); `karat_core::config::{update_site_config, update_common_site_config}` +
  `ConfigError::{Write, LockTimeout}` (blocking, pemanggil async `spawn_blocking`); `Registry::{job_queue,
  get_job_queue, jobs}` + `RegistryError::DuplicateJobQueue`; `bridge::install` menaruh `Arc<dyn JobQueue>` di
  `ctx.ext`; `after_commit_jobs::{push_after_commit, inherit_bridges, job_ctx_for, as_job_ctx, install_background}`;
  `karat_jobs::{InlineQueue, JobsBackend, BackendError, JOBS_BACKEND_ENV, install}`, `testing::{drain, install}`;
  `karat_cli::{Cli, Command, GlobalOpts, CliError, registry, composed_registry, run}`, `sites::{get_sites, get_site,
  all_sites, SiteRunner, CLI_DB_MAX_CONNECTIONS}`, `serve::{ServeArgs, serve, parse_pool_size}`.
- S7 (`docs/m5/handoff-s07.md` bagian 1): `karat_doc::controller::{controller_of, run_init, check_module_function}`;
  `DocState::from_loaded` memanggil `run_init`; `load::{LoadOpts { for_update, defer_virtual_stub }, get_doc_by_opts,
  Loaded::virtual_stub}`; `virtuals::{install, registry}` (penyedia `User.active_sessions` di
  `VirtualRegistry::builtin`); `karat_desk::form::load::run_onload_dispatch(ctx, &mut DocState)` (`run_onload` lama
  dibuang ORCH pra-G3 `1ca9353`, K-M5-43: `savedocs` kini juga memakai `run_onload_dispatch`); `doc_events::{DOCTYPE_HANDLERS, notification_filters_for}`
  (`NOTIFICATION_COUNT_PORTED` privat di HEAD, review G1 G1A-3 a; tahap yang memperluasnya meminta lewat ORCH); `perm_log::{make_perm_log(ctx, &DocState, Event) -> FrappeResult<bool>,
  insert_perm_log, as_json_indent0, PermLogOptions}` (dipindah dari `report.rs`); `karat_core::cache::{
  PERSISTENT_CACHE_KEYS, KARAT_RESERVED_KEYS, USER_CACHE_KEYS, L1Limits, CLIENT_CACHE_LIMITS, EpochMap::{bounded,
  get_at, insert_at}, SiteCache::{clear_site, delete_pattern_keep}}`; `karat_meta::cache` kini `pub mod`
  (`clear_doctype_cache`, `clear_doctype_cache_all`, `clear_doctype_cache_from_redis(ctx, Option<&str>)`,
  `clear_global_cache`, `clear_site_cache -> Result<u64, MetaError>`, `register_hooks`); `karat_auth::session::{
  clear_user_cache, clear_user_cache_all}`; `karat_http::after_commit_cache::{CacheClearFn, GlobalClearFn,
  register_user_cache, register_doctype_cache, register_global_cache, clear_global_cache}`;
  `karat_desk::misc::notifications::{timeout_as_empty_count, is_statement_timeout}` (penutupan S7) **privat** di HEAD
  (review G1 G1A-3 a): bukan antarmuka gelombang 2; bila errno bertipe dibutuhkan lintas modul (K-M5-8), G1-fix-b
  mengajukannya lewat ORCH.
- S6/S8: `password_policy::test_password_strength_py` (nilai Python sebelum JSON), `karat_auth::tracker::
  {get_login_attempt_tracker, delete_login_failed_cache}`, `karat_auth::crypto::get_decrypted_password_strict`,
  `karat_http::rate_limit::call_checked`, `karat_http::rate_limiter::RateLimiter`, `registry::MethodSpec::{
  prepare_call, finish_call}` (handoff-s06.md dan handoff-s08.md bagian "Upstream map").

## 12. Tambahan aditif gelombang 2 di HEAD (dicocokkan G2, 15 Des 2026)

Tidak ada signature terkunci bagian 1-10 yang berubah (bagian 10 dicocokkan dengan HEAD `4eb86c7`, catatan S12 di
sana). Rincian per baris, tipe, dan padanan upstream ada di bagian 1 handoff penyedia; daftar di bawah adalah nama yang
boleh dipakai gelombang 3 tanpa menebak.

- S9 (`handoff-s09.md` bagian 1): `karat_doc::global_search::{global_search_value, get_global_search_fields,
  get_formatted_value, disabled, sync_value_in_queue, sync_value, sync_global_search, rebuild_for_doctype, QUEUE}`;
  `karat_doc::error_log::{deferred_insert, log_error_snapshot, skip_error_log, clear_old_logs, ErrorLogController,
  QUEUE}` dan medan `LogErrorArgs::exc`; `CacheBackend::{lpush, rpop}`, `SiteCache::{lpush_raw, rpop_raw}`;
  `karat_http::pipeline::{ErrorSnapshotFn, register_error_snapshot}`; `karat_doc::system_settings::set_default`, controller
  System Settings dan Website Settings.
- S10 (`handoff-s10.md` bagian 1): `karat_jobs::queue::{RedisJobQueue, SiteQueue, JobsRedis, RedisClients, JobsError,
  Outcome, Dequeued, Reaped, JobRecord, redis_queue_url, prefix, failed_jobs_limit, unknown_job,
  monitor_system_health_action, ABANDONED_EXC_INFO}`; `karat_jobs::worker::{run, WorkerOptions, WorkerStats,
  WorkerError, spawn_worker_watch}`; `karat_jobs::execute::{execute, ExecOptions, Executed, MAX_RETRY, is_retryable,
  job_timeout, abandoned_error, log_abandoned}`; `karat_http::jobs_bridge::{JobErrorLog, TracingErrorLog, job_ctx,
  run_after_commit, db_err}`; `JobsBackend::parse(None)` = `Redis` sejak `658f1a7`.
- S11 (`handoff-s11.md` bagian 1): `karat_jobs::cron::{Cron, CronError}`; `karat_jobs::sjt::{RUN_SCHEDULED_JOB, CRON_MAP,
  cron_map, all_cron_format, maintenance_offset, rq_job_id, get_queue_name, is_event_due, parse_cron,
  get_next_execution, NextExecution, SjtError}`; `karat_doc::scheduled_job_type::{get_next_execution,
  refresh_next_execution, next_execution_field, is_job_in_queue, is_event_due, enqueue, execute, run_scheduled_job,
  execute_event, skip_next_execution}`; `karat_desk::misc::scheduler::{is_scheduler_disabled, is_scheduler_inactive,
  scheduler_disabled, scheduler_inactive, custom_queues}`.
- S12 (`handoff-s12.md` bagian 1): `karat_db::schema::type_map::*`, `ColumnSpec` (= `DbColumn`),
  `get_definition_resolved`, `default_changed_for_time`, `escape_default`, `validate_column_name` (sejak G2 `f66dcc9`
  memakai `karat_core::pystr::py_word_char`, `[\W]` `re.UNICODE`, K-M5-27), `sql_ddl_raw`, `describe::*`, `TableSpec`,
  `DbTable::{new, validate, alter, run_alter}`, `drop_columns`, `rename_column`, `get_table_name`;
  `karat_meta::schema::{column_spec, table_spec, trim_table, delete_table_columns}`.
- S13 (`handoff-s13.md` bagian 1, semua di `crates/karat-doc/src/doctype_validate.rs`): `Row`, `Fail::{Throw, Raise}`
  (`exc_type`, `message`, `into_error`), trait `FieldRow` dan `FieldsHost` (dipasang untuk `DocMeta`/`MetaRow` dan
  `Document`), `validate_fields`, `validate_links_table_fieldnames`, `validate_decimal_length`, `validate_series`,
  `validate_autoincrement_autoname`, `check_email_append_to`, `get_fields_not_allowed_in_list_view`,
  `check_fieldname_conflicts`; predikat `karat_core::pystr::{py_isalpha, py_isdecimal, py_isdigit, py_isnumeric, py_word_char}` atas `crates/karat-core/data/
  unicode_tables.rs`.
- S14 (`handoff-s14.md` bagian 1): `karat_doc::share::{SharePerms, add_docshare_with, set_docshare_permission,
  check_share_permission, validate_user_access, get_share_name, notify_assignment, get_title, get_title_html}`;
  `karat_doc::collab::notification::{split_users, MAKE_NOTIFICATION_LOGS}`; `karat_doc::collab::follow::{
  unfollow_document, is_document_followed, LOG_TYPES, NOT_FOLLOWED}`; `karat_doc::notification_log::{
  make_notification_logs, get_user_ids, set_notifications_as_unseen, is_notifications_enabled}`;
  `karat_doc::comment::{add_comment, notify_change_key, NOTIFY_CHANGE_TYPES, may_mention}`; `karat_doc::todo::{add,
  set_status, notify_assignment, get, close_all_assignments, clear, update_in_reference}`; hook
  `karat_perm::hooks::collab`.
- S15 (`handoff-s15.md` bagian 1): `karat_desk::user_admin::{register, user_read::{common_timezones, all_roles},
  permission_manager::{PM, NOT_ALLOWED_IN_PERMISSION_MANAGER, only_system_manager, casefold_key, permissions_for}}`;
  `karat_perm::perm_list::{get_doctypes_with_custom_docperms, get_all_perms, get_linked_doctypes, get_users_with_role,
  linked_doctypes_json}`; `karat_perm::perm_admin::{setup_custom_perms, copy_perms, add_permission,
  update_permission_property, remove_permission, reset_perms, clear_permissions_cache,
  validate_permissions_for_doctype, validate_permissions}`; `karat_doc::custom_docperm::{CustomDocPermController,
  update_custom_docperm}`; `karat_desk::form::linked_with::get_linked_doctypes_map`; `search::queries::py_slice_bounds`.
- S3b (`handoff-s03b.md` bagian 1): `karat_difftest::runner::{Options::serial_sides, SidesMode, Runner::{sides_mode,
  concurrent_sides}, HarnessStats::concurrent_steps}`; kunci ringkasan `sides_mode`, `concurrent_steps`.
- G1-fix: `karat_core::json::shortest_digits(f64) -> (String, i32)` kini `pub` (dipakai `karat-realtime`; G1D-3, di luar
  kontrak M5-D1).
- G1-fix-b: `karat_desk::misc::country_info` (method `frappe.geo.country_info.get_country_timezone_info`).
- G2: `karat_core::cache::NOTIFICATION_COUNT_GROUPS` (`for_doctype` frappe yang dihitung `get_notification_info`, kunci
  `notification_count:<grup>`), dipakai `karat_auth::session::clear_user_cache_now` (padanan
  `desk/notifications.py:clear_notifications`, `f66dcc9`) dan diuji sama dengan daftar langganan
  `karat_desk::misc::notifications`.

## 13. Tambahan aditif gelombang 3 di HEAD (dicocokkan G3, 18 Des 2026)

Dicocokkan agen gerbang G3 dengan HEAD `ae62422` (grep `pub fn`/`pub async fn`/`pub struct`/`enum`/`const`, bukan
ingatan; dicek ulang agen lanjutan G3 20.55): ke-97 nama `fn`/`struct`/`enum`/`trait`/`type`/`const` di blok kode bagian
1-10 ada di `crates/` (tiga di antaranya method trait `DocController::{init, perm_log_options}` dan fungsi privat
`get_open_count` yang didaftarkan lewat registri method, sesuai teksnya), dan signature bagian 10 (`log_error_with`,
`update_global_search`, `add_docshare`, `enqueue_create_notification`, `follow_document`, `get_definition`, `sql_ddl`,
`updatedb`, `validate_fields_for_doctype`) sama dengan teksnya (nama, urutan argumen, tipe kembali). Satu-satunya
signature lintas tahap yang berubah di gelombang 3 adalah `karat_jobs::queue::SiteQueue::truncate_failed(&self, limit:
u64, now_ms: u64) -> Result<u64, JobsError>` (dulu `(limit)`, G2-fix-b; `truncate.lua` kini memangkas entri
kedaluwarsa seperti RQ `get_job_ids(cleanup=True)`). Rincian per baris dan padanan upstream ada di bagian "Antarmuka
nyata" handoff penyedia; daftar di bawah adalah nama yang boleh dipakai gelombang 4 tanpa menebak (semua `pub` di
HEAD, diperiksa satu per satu).

- G2-fix (`handoff-g2fix.md` "Antarmuka nyata"): signature `karat_meta::{get_meta_uncached, get_meta, get_form_meta,
  is_table}` tetap; perilaku L1 miss memuat meta di transaksi segar pool lepas dengan pemeriksaan epoch ganda (DEV-55,
  K-M5-31). `FreshRead`/`Fill` di `karat_meta::cache` `pub(crate)`, bukan kontrak.
- G2-fix-b (`handoff-g2fixb.md` "Antarmuka nyata"): `karat_http::after_commit::{bridged_job_ctx(parent: &Ctx, user:
  &str) -> Ctx, CALLBACK_ERROR_TITLE, CallbackErrorLogFn, register_callback_error_log(CallbackErrorLogFn),
  callback_failed(&mut Ctx, &FrappeError)}`; `karat_doc::error_log::log_callback_error(&mut Ctx, &FrappeError) ->
  BoxFuture<'_, ()>` (didaftarkan `karat_doc::error_log::register`); `SiteQueue::truncate_failed(limit, now_ms)` di
  atas; semantik `karat_jobs::execute::execute` (cabang ulang menjalankan `after_rollback` lalu antrean after-commit)
  dan `worker` (after-commit sebelum ack di bawah heartbeat, DEV-47).
- G2-fix-c (`handoff-g2fixc.md` "Antarmuka nyata"): `karat_difftest::http::Target { socketio_addr }`,
  `Target::socketio_target()`; `runner::{RedisSource, Options::redis, compare_redis}`; langkah skenario `redis_check`;
  env `KARAT_CI_PROFILE`, `KARAT_CIOPT_JOBS`, `DIFFTEST_ORACLE_SOCKETIO`, `scripts/karat-env.sh FORCE_ASSETS=1`.
- S16 (`handoff-s16.md` bagian 1): `karat_doc::custom::register`; `custom::custom_field::{create_custom_field(ctx,
  doctype, df, ignore_validate, is_system_generated) -> FrappeResult<Option<DocState>>, rename_fieldname(ctx,
  custom_field, fieldname), set_fieldname, allow_fieldtype_change, CustomFieldController}`;
  `custom::property_setter::{MakePs, make_property_setter(ctx, MakePs), PsFilters, delete_property_setter(ctx,
  &PsFilters), validate_fieldtype_change, ps_name, PropertySetterController}`; `custom::customize_form::{
  fetch_to_customize(ctx, &mut DocState), save_customization(ctx, &mut DocState), CustomizeFormController,
  DOCTYPE_PROPERTIES, DOCFIELD_PROPERTIES, ALLOWED_FIELDTYPE_CHANGE, py_json_dumps}`; `karat_desk::customize::register`.
  Pemanggil pertama `karat_meta::cache::clear_doctype_cache` di jalur tulis (K-M5-24).
- S17 (`handoff-s17.md` bagian 1): `karat_doc::user::{UserController, register, UserSaveFlags, with_save_flags,
  validate::{append_roles, populate_role_profile_roles}, roles::{add_roles, remove_roles, bulk_roles, run_bulk,
  validate_bulk_role_args, job_args}, update::{reset_password, outgoing_email_account_exists, CREATE_CONTACT}}`;
  `karat_doc::defaults::{set_default, add_default, clear_default, ClearDefault, clear_defaults_cache,
  COMMON_DEFAULT_KEYS}`; `karat_auth::login::{logout_user, login_as, impersonate}`; `karat_auth::session::{start_with,
  set_impersonated}`; `karat_doc::role::{RoleController, register, STANDARD_ROLES, remove_roles, get_users,
  replicate_role}`; `karat_doc::has_role::{HasRoleController, register}`; `karat_doc::contact::create_contact`; hook
  `karat_perm::hooks::users` (User Invitation).
- S18 (`handoff-s18.md` bagian 1): `karat_doc::user_permission::{UserPermissionController, register, REALTIME_EVENT}`;
  `karat_desk::user_admin::account::{MAX_PASSWORD_SIZE, RESET_PASSWORD_MSG, login_manager_check_password}`;
  `karat_desk::www::update_password::get_context`.
- S19 (`handoff-s19.md` bagian 1): `karat_core::markdown::{markdown, md_to_html, is_html, MARKDOWN_MARKER,
  MarkdownError}`; `karat_core::html::soup::{find_all_class, extract_script_and_style_tags}` (dipindah dari
  `karat-desk/src/www/env.rs`, re-export tetap); `karat_doc::collab::mentions::{extract_mentions, notify_mentions,
  MentionSource}`; `karat_doc::comment::{add_comment, add_attachment_comment, update_comment_in_doc,
  get_comments_from_parent, update_comments_in_parent, trim_comments, notify_change_key}`; `karat_doc::tags::{DocTags,
  update_tags, unique_nonempty, new_tag_set}`; `karat_doc::like::{toggle_like, LikeAdd}`;
  `karat_desk::form::docinfo::{get_docinfo, get_communications_rows, get_document_comments, add_comments, log_key}`.
- S20 (`handoff-s20.md` bagian 1): `karat_jobs::scheduler::{get_scheduler_tick, sleep_duration, lease_ms, leader_key,
  slot_key, SchedRedis, decide, Decision, inactive_reason}`; `karat_jobs::manifest::{Status, MANIFEST, status_of,
  warn_skipped_once, register, register_unported}`; `karat_cli::scheduler_cmd::toggle_scheduler`, perintah `karat
  schedule`/`dev`/`scheduler`; `karat_desk::deferred_insert::{deferred_insert, push, insert_record, save_to_db,
  register, RawCache, install_raw_cache, sismember}`; `karat_meta::user_settings::register`;
  `karat_doc::submission_queue::{register, register_http, queue_submission, check_if_locked, lock, unlock,
  LockedDocuments, get_signature, lock_path}`.
- S21 (`handoff-s21.md` bagian 1): `karat_cli::mariadb::{Tool, DbParams, get_command_args, ClientCommand, run_sql,
  DefaultsFile, MariaDbError}`; `karat_cli::backup::{BackupArgs, backup_sites, BackupGenerator, BackupDone,
  file_names, backup_tables, get_tables, get_table_name, backup_dir, delete_temp_backups, fernet_key}`;
  `backup::header::{dump_header, read_dump_header, is_partial, backup_version, Version, format_file_size}`;
  `karat_cli::restore::{RestoreArgs, PartialRestoreArgs, restore, partial_restore, is_encrypted, drop_line,
  contains_auth}` (`root_params` privat; S22 meminta lewat ORCH bila perlu); `karat_core::Tx::set_read_only` dan
  `karat_http::pipeline::{setup_maintenance, setup_read_only_mode}` (mode baca-saja, `4482af0`, `3c7fb8a`).
- ORCH pra-G3: `karat_desk::form::load::run_onload` dibuang (K-M5-43); `make_new_doc` privat di `karat_doc::defaults` kini
  selalu memasang `__unsaved` (K-M5-44; bukan kontrak, pengaruhnya lewat `DocState::new_doc`/`ops::new_doc_with`).

## 14. Tambahan aditif gelombang 4 di HEAD (dicocokkan G4, 19 Des 2026)

Dicocokkan agen gerbang G4 dengan HEAD `948e296` (skrip grep scratch `m5-g4/chk_names.py`: setiap nama Rust bertanda
`::` di bagian "Antarmuka nyata" handoff gelombang 4 dicari sebagai `fn`/`struct`/`enum`/`trait`/`type`/`const`/`mod`
atau varian enum di `crates/`; 112 nama, semuanya ada; empat yang tidak berbentuk definisi biasa diperiksa tangan:
varian `ExcType` lewat makro di `karat-core/src/error.rs`, field `Resolved::broken`, field `Options::barrier` harness, dan
`sha2::Sha224` crate eksternal). Signature lintas tahap yang berubah di gelombang 4:

- `karat_doc::ops::run_method_on(ctx, st, method, kwargs: Map<String, Json>)` (G3-fix-u K-M5-45 a, `793285d`; parameter
  `kwargs` baru, pemanggil REST v1/v2 dan `run_doc_method` ikut);
- `karat_core::cast::cast(fieldtype, &Value, &ParseEnv) -> FrappeResult<Value>` (S23, dulu `Result<_, CastUnsupported>`;
  `CastUnsupported` dihapus; re-export `karat_meta::cast`);
- `karat_cli::mariadb::DefaultsFile::create(password)` dan `run_sql(p, db_name, sql)` tanpa argumen direktori,
  `ClientCommand::new` tanpa `tmp_dir` (G3-fix-j G3E-1/G3E-3, `f211c97`; berkas opsi DEV-51 di `<TMPDIR>/karat-my-<acak>/`);
- `karat_desk::www::redirect::match_rules` mengembalikan `Resolved { matched, broken }` (S23).

Nama yang boleh dipakai gelombang 5 tanpa menebak (semua ada di HEAD; rincian dan padanan upstream di bagian "Antarmuka
nyata" handoff penyedia):

- S20/S21 sesudah G3-fix-j (`handoff-g3fixj.md` "Antarmuka nyata"; melengkapi baris S20/S21 bagian 13):
  `karat_jobs::scheduler::{slot_pattern(db) -> String, ended_key(db) -> String}`, `SchedRedis::{ended_seq, purge_slots}`
  (hanya prefix DB sendiri), field `SiteSnapshot.ended_seq`, kunci Redis `<db>|karat:sched:ended`, nilai kunci slot
  `<slot>:<n>`; modul `karat_cli::signals` (`install`, `spawn`/`spawn_in`, `output`/`output_in`, `guarded`/`guarded_in`,
  `fire`, `sig_ignored`, `exit`, `Sig`, `Registry`, `Guard`, `Tracked`); `karat_core::pystr::PY_INT_MAX_STR_DIGITS`
  (4.300; `py_int_str`, `cint`, `cint_str`, `cint_big`, `cint_str_big` jatuh ke `float` di atasnya, G3A-1);
  `karat_doc::submission_queue::sha224_hex` lewat `sha2::Sha224` (signature tetap).
- G3-fix-u (`handoff-g3fixu.md` "Antarmuka nyata"): `karat_doc::user::update::{security_alert_d4,
  USERS_FOR_MENTIONS_KEY}`, `karat_doc::user::validate::user_type_d4_precheck`, `karat_doc::user_group::{register,
  USER_GROUPS_KEY}` (controller User Group `Ported`), `karat_doc::ops::{method_params, doc_method_params}`,
  `karat_doc::naming::set_new_name_with_autoname(ctx, st, meta)`; perilaku `karat_perm::fields::masked_fields` (cek ulang
  `needs_recheck`, tanpa SET bila transaksi sudah menulis); API `karat_core::markdown::{markdown, md_to_html, is_html}`
  tetap.
- G3-fix-h (`handoff-g3fixh.md` "Antarmuka nyata"): `karat_http::log_barrier::{HEADER, ENV, MESSAGE, WAIT, MAX_ID,
  enabled, requested, mark}`; harness `logattr::{BARRIER_PATH, BARRIER_HEADER, BARRIER_MESSAGE, BARRIER_TIMEOUT,
  barrier_mark, barrier_failure}`, `HarnessStats::{log_barrier_count, log_barrier_seconds, log_barrier_failures}`, CLI
  `--log-barrier`/env `DIFFTEST_LOG_BARRIER`, `runner::DdlSnapshot::finish` (isi "sebelum" dari pristine); penjaga uji
  `A9Keys` per crate (`pub(crate)`, bukan kontrak).
- S22 (`handoff-s22.md` bagian 1): `karat_cli::admin::{user, config_cmd, literal, drop_site, version, backups_page,
  scheduled, clear_cache}` (perintah `set-admin-password`, `add-system-manager`, `set-config`, `clear-cache`,
  `set-maintenance-mode`, `drop-site`, `version`), `karat_desk::backups` (rute `/backups*`, `get_backup_files`,
  `fetch_latest_backups`, job `delete_downloadable_backups`); `scripts/acceptance5.sh`, tahap CI `backup-rt`.
- S23 (`handoff-s23.md` bagian 1): `karat_core::dateutil::{parse, Parsed, TzInfo, ParseEnv, DateutilError}`,
  `dateutil::data::{getdate, get_datetime, get_timedelta, to_timedelta, get_time, parse_timedelta,
  convert_type_for_between_filters}`, `dateutil::iso::{date_fromisoformat, time_fromisoformat, datetime_fromisoformat}`;
  `karat_core::sqlparse::{format, sanitize_column}`; `karat_core::pyre::{compile, Pattern, TItem, PyReError}`;
  `ExcType::{ParserError, DecimalException, InvalidOperation, PatternError}`; `karat_desk::www::redirect::{PyRegex,
  RedirectRule, Matched, Resolved, match_rules, resolve_redirect}` (cache Redis `<db>|website_redirects`).
- S24 dan S25: tanpa antarmuka Rust produksi baru (aturan 7b `stub_registry.rs`, `scripts/check-m5-docs.sh`,
  `oracle_methods.rs` `REKAMAN`/`ADMIN_M5`, helper E2E `routeOeSocketIo`/`oeSocketIoPort`/`oeWithoutSocketIo`,
  `scripts/bench.sh --points m5 --mem m5`, `scripts/bench_summary.py`).

## 15. Perubahan signature gelombang 5 yang disahkan ORCH (20 Des 2026)

Dicatat ORCH pasca-gladi (K-M5-82 e) dari diff `3bf847b` di HEAD `e9e125d`. Bagian ini bukan pencocokan penuh
gelombang 5 (pola bagian 11-14). Nama aditif lain lajur gelombang 5 ada di bagian "Antarmuka nyata"
[handoff-g4fixh.md](handoff-g4fixh.md), [handoff-g4fixu.md](handoff-g4fixu.md), dan
[handoff-g4fixj.md](handoff-g4fixj.md).

- `karat_http::AuthEvents::precheck_authentication_log<'a>(&'a self, ctx: &'a mut Ctx) -> BoxFuture<'a,
  FrappeResult<()>>` (`crates/karat-http/src/bridge.rs`): metode trait aditif berbawaan `Ok(())`, jadi implementasi
  dan jembatan uji yang sudah ada tetap terkompilasi. Implementasinya `karat_doc::activity_log::ActivityLogEvents`
  lewat `karat_doc::activity_log::precheck_authentication_log` (pagar simpan Activity Log tanpa efek samping).
  Pemanggilnya `karat_auth::feed::login_feed_d4_precheck`, yang berjalan sebelum commit `Session.start` (K-M5-75,
  aturan K-M5-70; upstream `auth.py:LoginManager.post_login` -> `sessions.py:Session.start`, lalu
  `on_session_creation` -> `core/doctype/activity_log/feed.py:login_feed`). Metode ini dibuat G4-fix-u lewat baris
  owners G4 `*`, karena lajur itu tidak punya baris `karat-http`; **disahkan** K-M5-82 e.
