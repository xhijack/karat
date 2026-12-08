# M2: antarmuka publik baru

Padanan [docs/m1/interfaces.md](../m1/interfaces.md) untuk M2 (gaps G4): "panggil apa, di mana" untuk antarmuka
yang dipakai lintas tahap. Keputusan di [decisions.md](decisions.md), kepemilikan file dan urutan tahap di
[plan.md](plan.md).

**Status: final (tahap S15, 8 Desember 2026).** Semua bagian sesuai kode HEAD penutupan M2. Bagian 1–6 ditulis S1
dan dikunci selama M2; perubahan yang tak terhindarkan tercatat di bagian masing-masing: `PermBridge::masked_fields`
(S9, bagian 6 dan 15), field `FrappeError.uncaught` (S14, bagian 4), dan jembatan yang belum terpasang menjawab error
internal, bukan D-4 (S15, bagian 6). Bagian 7 merangkum antarmuka per tahap; rinciannya di bagian 8–16. M3
membangun di atas kontrak ini; perubahan signature di M3 dicatat di dokumen kontrak M3, bukan di sini.

## 1. Konstanta `frappe.model`: `karat_core::model` (FR-META-2)

Satu tempat untuk semua konstanta, nama upstream dalam huruf besar. Isi dan urutan diuji terhadap oracle
(`crates/karat-core/tests/model_oracle.rs`, fixture `tests/data/model_constants.oracle.json`, pembangkit
`gen_model_constants.py`).

| Konstanta | Upstream |
| --- | --- |
| `DATA_FIELDTYPES` (34), `NO_VALUE_FIELDS` (12), `DISPLAY_FIELDTYPES` (10), `TABLE_FIELDS`, `NUMERIC_FIELDTYPES`, `FLOAT_LIKE_FIELDS`*, `DATETIME_FIELDS`*, `ATTACHMENT_FIELDTYPES`, `DATA_FIELD_OPTIONS` | `model/__init__.py` |
| `DEFAULT_FIELDS` (dengan `doctype`), `META_DEFAULT_FIELDS` (tanpa), `CHILD_TABLE_FIELDS`, `OPTIONAL_FIELDS` | `model/__init__.py`, `Meta.default_fields` |
| `CORE_DOCTYPES` (18, `core_doctypes_list`, dipakai `get_permitted_fields` dan `PERMITTED_CORE_DOCTYPES`) | `model/__init__.py` |
| `QUERY_CORE_DOCTYPES`* (14, `database/query.py:CORE_DOCTYPES`: urutan default `creation DESC`, tanpa mask) | `database/query.py` |
| `LOG_TYPES`, `STD_FIELDS: [StdField; 10]`, `DEFAULT_FIELD_LABELS: [(&str, &str); 10]` | `model/__init__.py`, `model/meta.py` |
| `DOCTYPE_TABLE_FIELDS: [(fieldname, child); 5]`, `SPECIAL_DOCTYPES`*, `DOCTYPES_FOR_DOCTYPE`* | `model/document.py`, `Meta.special_doctypes` |
| `RESERVED_KEYWORDS`* (11: enam nama + `CACHED_PROPERTIES` `Document`) | `model/document.py` |

`*` = himpunan Python (urutan tidak bermakna). Fungsi: `is_table_fieldtype`, `is_data_fieldtype`,
`is_no_value_fieldtype`, `is_display_fieldtype`, `is_numeric_fieldtype`, `is_float_like`, `is_datetime_fieldtype`,
`is_attachment_fieldtype`, `is_core_doctype`, `is_query_core_doctype`, `is_reserved_keyword`, `default_field_label`,
`get_default_df(fieldname) -> Option<DefaultDf { fieldname, fieldtype, options }>` (`model/meta.py:get_default_df`).
Nama M1 (`karat_core::meta::{DATA_FIELDTYPES, ...}`, `karat_db::query::{DEFAULT_FIELDS, OPTIONAL_FIELDS,
MODEL_CORE_DOCTYPES, is_query_core_doctype}`) diekspor ulang dari sini; kode baru mengimpor `karat_core::model`.

## 2. Helper meta murni: `karat_core::DocMeta` (FR-META-1, docs/m2/meta.md 2.3)

Tanpa DB. Diuji terhadap `frappe.model.meta.Meta` oracle untuk 35 DocType
(`crates/karat-meta/tests/meta_helpers_oracle.rs`, `KARAT_TEST_SITES`).

```rust
impl DocMeta {
    pub table_columns: Option<Arc<Vec<String>>>;              // field: kolom tabel special doctype (diisi loader)
    pub fn valid_columns(&self) -> Vec<String>;                // special + tabel ada: kolom tabel tanpa `_comments` (QRY-1)
    pub fn valid_fields(&self) -> Vec<String>;
    pub fn link_fields(&self) -> Vec<&MetaRow>;                // Link, options != "[Select]"
    pub fn dynamic_link_fields / data_fields / phone_fields / image_fields / code_fields / custom_fields(&self) -> Vec<&MetaRow>;
    pub fn select_fields(&self) -> Vec<&MetaRow>;              // Select, options not in ("[Select]", "Loading...")
    pub fn search_fields(&self) -> Vec<String>;                // (search_fields or "name"), strip, + name
    pub fn select_fieldnames(&self, with_virtual: bool) -> Vec<String>; // get_select_fieldnames
    pub fn title_field(&self) -> String;                       // get_title_field
    pub fn list_fields(&self) -> Vec<String>;
    pub fn global_search_fields(&self) -> Vec<FieldRef<'_>>;
    pub fn high_permlevel_fields(&self) -> Vec<&MetaRow>;      // (permlevel or 0) > 0
    pub fn fieldnames_with_value(&self, with_virtual: bool) -> Vec<&MetaRow>;
    pub fn set_only_once_fields(&self) -> Vec<FieldRef<'_>>;   // + creation/owner sintetis
    pub fn fields_to_fetch(&self, link_fieldname: Option<&str>) -> Vec<&MetaRow>;
    pub fn label(&self, fieldname: &str) -> Option<String>;    // None = label field NULL; DEFAULT_FIELD_LABELS; "No Label"
    pub fn naming_series_options(&self) -> Vec<String>;
    pub fn is_nested_set(&self) -> bool;
    pub fn permissions_for<'a>(&'a self, parent: Option<&'a DocMeta>) -> &'a [MetaRow]; // get_permissions(parenttype)
    pub fn permlevel_access(&self, ptype: &str, roles: &[String], parent: Option<&DocMeta>) -> Vec<Option<i64>>;
    pub fn masked_fields(&self, mask_access: &[Option<i64>]) -> Vec<&MetaRow>; // bagian murni get_masked_fields
}
pub enum FieldRef<'a> { Row(&'a MetaRow), Std { fieldname, fieldtype, label: Option<&'static str> } }
pub fn permlevel_of(row: &MetaRow) -> Option<i64>;            // NULL dipertahankan (meta.md jebakan 8)
pub fn fetch_from_link_fieldname(df: &MetaRow) -> Option<&str>;
```

- `parent` selalu meta parent yang sudah dimuat pemanggil (`get_meta(parenttype)`); `roles` dari
  `frappe.get_roles(user)` (`karat-perm`). Aturan yang bergantung user (Administrator `[]` untuk mask, cache per
  request) ada di `karat-perm`.
- `table_fields(include_computed)` untuk DocType `DocType` tetap kosong (barisnya bukan DocField); pakai
  `table_doctypes(..)`.

## 3. `karat-meta` (FR-META-1)

| Perubahan | Isi |
| --- | --- |
| `loader::load_meta` | Special doctype: `DocMeta::table_columns` = `schema::table_columns` (kosong = tabel tidak ada → rumus field) |
| `loader::apply_property_setters` | Property Setter level DocType untuk `fields`/`permissions`/`actions`/`links`/`states` di-port (`Document.set` → `extend`): falsy mengosongkan tabel, teks → 500 `TypeError: 'str' object does not support item assignment`, nilai lain → 500 `ValueError` tanpa pesan. `RESERVED_KEYWORDS` lengkap |
| `cast::cast(fieldtype, &Value) -> Result<Value, CastUnsupported>` | Time `None`/`""` → `timedelta(0)`. Date/Datetime/Time non-ISO (dateutil) → `CastUnsupported` (D-4, STUB S-META-09). Diuji 500 kasus oracle (`tests/cast_oracle.rs`) |
| `get_form_meta` | Cache meta (`get_meta`) disimpan **sebelum** `form::build` (`load_dashboard`): meta biasa tanpa `added`, form meta dengan `added` (gaps V14; REST v2 meta S11) |
| `MetaError::NotFound` → `FrappeError` | `.doctype = Some("DocType")` (`DoesNotExistError(doctype=...)`) |

## 4. Error: `karat_core::{ExcType, FrappeError}` (FR-API-5)

- `FrappeError.doctype: Option<String>` + `FrappeError::with_doctype(dt)`. Diisi oleh pembuat `DoesNotExistError` yang
  upstream membawa `doctype` (meta tidak ada: `"DocType"` sudah; `karat-doc::load` dan `getpage` `"Page"`: S9).
  Struct literal `FrappeError { .. }` di crate lain wajib menulis `doctype`.
- `FrappeError::http_not_found(description)` = `raise werkzeug.exceptions.NotFound(description)`;
  `FrappeError::is_http_exception()` = `isinstance(e, HTTPException)`. Pipeline (S11) menjawabnya dengan
  `werkzeug::not_found(&err.message)` (HTML) walau klien meminta JSON.
- (S14, perubahan kontrak) `FrappeError.uncaught: bool` + `FrappeError::uncaught(exc, msg)`: exception yang lolos dari
  `app.py:application` karena `handle_exception` sendiri gagal (`report_error` tidak bisa menserialisasi respons).
  Pipeline melewati `handle_exception`, `process_response`, cookie, dan tugas setelah respons, lalu menjawab
  `karat_http::gunicorn::internal_error()` (halaman 500 gunicorn 23.0.0, 141 byte, `text/html`); jalur commit gagal
  dan panic task request memakai halaman yang sama. Struct literal `FrappeError { .. }` wajib menulis
  `uncaught: false`. `QueryError::NotRun` (`execute(run=False)` mengembalikan objek query) dikonversi menjadi error ini
  bila pemanggil tidak menerjemahkannya (`reportview.get_list`); `reportview.get` menerjemahkannya ke `TypeError`.
- `ExcType` baru:

| Varian | `exc_type` / baris `exception` | Induk, status |
| --- | --- | --- |
| `ImportError`, `ModuleNotFoundError` | builtins | `Exception` / `ImportError`, 500 |
| `LookupError`, `IndexError` (`KeyError` kini anak `LookupError`) | builtins | 500 |
| `MySQLError`, `MySqlError` (`"Error"`), `DatabaseError` | `MySQLdb.<Kelas>` | rantai MRO mysqlclient, 500 |
| `OperationalError`, `ProgrammingError`, `IntegrityError`, `MySqlDataError` (`"DataError"`), `InternalError` | `MySQLdb.<Kelas>` | `DatabaseError`, 500 |
| `DiscoveryCacheUnavailable` | `frappe.api.discovery.DiscoveryCacheUnavailable` | `ValidationError`, 503 |
| `HTTPException`, `NotFound` | `werkzeug.exceptions` | `Exception` / `HTTPException`, 404 |

  `IncorrectSitePath` kini anak `NotFound`. `ExcType::from_name("DataError")` tetap kelas Frappe. Pemetaan errno
  MariaDB ke kelas MySQLdb (`mysqldb.rs`) milik S5 (M2-D8).

## 5. Mesin query: `karat_db::query::{env, plan}` (FR-DB-1, FR-PERM-5, M2-D6)

```rust
pub trait QueryEnv: Send {                                    // objek trait: &mut dyn QueryEnv
    fn meta<'a>(&'a mut self, doctype: &'a str) -> BoxFuture<'a, QueryResult<Option<Arc<DocMeta>>>>; // None = tidak ada
    fn table_columns<'a>(&'a mut self, doctype: &'a str) -> BoxFuture<'a, QueryResult<Option<Arc<Vec<String>>>>>; // None = tabel tidak ada
    fn tx(&mut self) -> &mut Tx;
    fn session_user(&self) -> &str;
    fn now(&self) -> QueryResult<PrimitiveDateTime>;          // now_datetime(), D-2
    fn today(&self) -> QueryResult<Date>;                      // default: now().date()
    fn first_day_of_week(&self) -> Weekday;
    fn perm(&mut self) -> Option<&mut dyn QueryPermission>;    // None = ignore_permissions
}
pub trait QueryPermission: Send {
    fn user(&self) -> &str;                                    // Engine.user
    fn plan<'a>(&'a mut self, req: PlanRequest<'a>) -> BoxFuture<'a, QueryResult<PermPlan>>;
    fn doc_plan<'a>(&'a mut self, req: DocPlanRequest<'a>) -> BoxFuture<'a, QueryResult<Arc<DocPlan>>>;
    fn conditions<'a>(&'a mut self, req: CondRequest<'a>) -> BoxFuture<'a, QueryResult<CondPlan>>;
}
```

| Tipe (`plan.rs`) | Isi |
| --- | --- |
| `PlanType { Select, Read }` | `get_permission_type`; `as_str()` |
| `PlanRequest { doctype, parent_doctype, reference_doctype, ignore_user_permissions }` | argumen `Engine.get_query` |
| `PermPlan { user, doctype, parent_doctype, has_select, permission_doctype, permission_table: PermTable, ptype, ignore_user_permissions, reference_doctype }` | awal `get_query`: `parent_doctype` hanya bila `is_table`; `has_select` false → mesin melempar `Insufficient Permission for <strong>X</strong>` (403, judul `Permission Error`); `ptype` = tipe tabel utama tanpa parent |
| `PermTable { Own, JoinParent, SingleParent }` | `add_permission_conditions`: INNER JOIN parent non-Single, Single tanpa kondisi |
| `DocPlanRequest { doctype, parenttype, ptype: Option<PlanType> }` | `ptype` None = `get_permission_type(doctype, parenttype)` |
| `DocPlan { doctype, parenttype, ptype, has_permissions, permitted, filterable, permlevel_access, readable, masked }` | `is_permitted`, `is_filterable`, `has_permlevel`; `permitted` berurutan (ekspansi `*`, DEV-14) |
| `MaskedField { fieldname, fieldtype, options }` | `mask_field_value` |
| `CondRequest { doctype, table, aliased, reference_doctype, ignore_user_permissions, other_tables }` | `get_permission_conditions(doctype, table)`; `table` = nama tabel atau alias SQL |
| `CondPlan { Unrestricted, Restricted(PermCond), Denied }` | `Denied` → mesin melempar `Insufficient Permission for <doctype>` |
| `PermCond { All, Any, OwnerEq{table,user}, UserPerm{table,column,docs,strict}, NameIn{table,names}, NameInSelect{table,doctype,cond}, Expr(sea_query::Condition) }` | `NameInSelect` = hook untuk tabel ber-alias; `Expr` = hook Rust (D-6, nilai bind) |

- Pembagian: `karat-meta/src/query_env.rs` (S5) mengimplementasikan `QueryEnv` untuk `Ctx` dengan `perm() = None`;
  `karat-perm` (S8) mengimplementasikan `QueryEnv` **dan** `QueryPermission` pada satu struct yang memegang `&mut Ctx`
  (`perm()` = `Some(self)`). Teks error permission tetap di mesin (urutan error upstream: select, field, filter,
  order/group, kondisi).
- `get_query` (S5) menjadi `async fn get_query(q: &GetQuery<'_>, env: &mut dyn QueryEnv)`; `Access::User` diganti
  `Access::{Ignore, Perm}` (`Perm` mewajibkan `env.perm()` berisi; Administrator juga lewat plan).
- `QueryError::Frappe(FrappeError)` (baru, `From`): exception dari lingkungan diteruskan apa adanya.
- `FixedPermission { user, plan, docs: HashMap<(dt, Option<parent>, Option<PlanType>), Arc<DocPlan>>, conds:
  HashMap<(dt, table), CondPlan> }`: implementasi data tetap untuk uji mesin dengan rencana buatan tangan (S5) dan uji
  pembanding (S8).

## 6. Jembatan antar crate: `karat_http::bridge` (M2-D7)

```rust
pub trait PermBridge: Send + Sync + 'static {
    fn check_doctype_permission<'a>(&'a self, ctx: &'a mut Ctx, doctype: &'a str, ptype: &'a str) -> BoxFuture<'a, FrappeResult<()>>;
    fn list_values<'a>(&'a self, ctx: &'a mut Ctx, doctype: &'a str, fields: &'a [&'a str], filters: &'a Json)
        -> BoxFuture<'a, FrappeResult<Option<Vec<karat_db::Row>>>>;            // None = PermissionError ditelan
    // Ditambah tahap S9 (perubahan kontrak terkunci, lihat bagian 15): Meta.get_masked_fields(parenttype) session user.
    fn masked_fields<'a>(&'a self, ctx: &'a mut Ctx, meta: &'a DocMeta, parenttype: Option<&'a str>)
        -> BoxFuture<'a, FrappeResult<Vec<String>>>;
}
pub struct AuthLog<'a> { pub subject: &'a str, pub user: &'a str, pub operation: &'a str, pub status: &'a str }
pub trait AuthEvents: Send + Sync + 'static {
    fn add_authentication_log<'a>(&'a self, ctx: &'a mut Ctx, log: AuthLog<'a>) -> BoxFuture<'a, FrappeResult<()>>;
}
pub trait MethodCaller: Send + Sync + 'static {                 // frappe.call(fn, *args, **kwargs)
    fn call<'a>(&'a self, ctx: &'a mut Ctx, method: &'a str, args: Vec<Json>, kwargs: Map<String, Json>) -> BoxFuture<'a, MethodResult>;
}
pub enum Endpoint { V1Rpc, V1List, V1Create, V1Read, V1Update, V1Delete, V1DocMethod, V2Mcp, V2DiscoveryRoot,
    V2DiscoverySearch, V2DiscoveryMethods, V2DiscoveryMethod, V2DiscoveryDoctypeMethods, V2DiscoveryDoctypeMethod,
    V2Login, V2Logout, V2Ping, V2UploadFile, V2Rpc, V2RunDocMethod, V2DoctypeRpc, V2List, V2Create, V2Read, V2Copy,
    V2Update, V2Delete, V2DocMethod, V2Meta, V2Count }
pub struct ApiArgs(pub Vec<(&'static str, String)>);           // argumen path rule: get("doctype"), get("name"), get("method")
pub type ApiHandler = for<'a> fn(&'a mut Ctx, ApiArgs) -> BoxFuture<'a, MethodResult>; // Some(v) -> response["data"]
```

`Some(Json::Null)` dari method (`handler.py:handle`, `response["message"]`) maupun `ApiHandler`
(`api/__init__.py:handle`, `response["data"]`) diperlakukan seperti `None`: key tidak dikirim, seperti `if data is not
None` upstream (None Python = `null` JSON; temuan review QRY2-1).

| Fungsi / slot | Isi |
| --- | --- |
| `Registry::perm_bridge(Arc<dyn PermBridge>)`, `auth_events(Arc<dyn AuthEvents>)` | satu per proses (duplikat: `RegistryError::DuplicatePermBridge`/`DuplicateAuthEvents`); `karat-cli` mendaftarkan (S9, S12) |
| `Registry::api_endpoint(Endpoint, ApiHandler)`, `api_handler(Endpoint) -> Option<ApiHandler>` | handler REST dari crate fitur (S11); duplikat `DuplicateApiEndpoint`; tanpa handler = stub sempit router |
| `Registry::get_perm_bridge()`, `get_auth_events()` | |
| `bridge::install(&Registry, &mut Ctx)` | dipanggil pipeline setiap request (sudah dipasang di `pipeline.rs:cycle`) |
| `bridge::{perm_bridge, auth_events, method_caller}(&Ctx) -> Option<Arc<dyn ..>>` | baca dari `ctx.ext`; uji memasukkan sendiri `ctx.ext.insert(Arc::new(X) as Arc<dyn PermBridge>)` |
| `call_method(ctx, method, args, kwargs) -> MethodResult` | lewat `MethodCaller` di `ctx.ext` (pipeline S11 memasangnya); tanpa caller: error internal komposisi (S15, sebelumnya D-4) |
| `bridge::list_values(ctx, doctype, fields, filters)` | lewat `PermBridge`; tanpa jembatan: error internal komposisi (S15, sebelumnya D-4). Dipakai `FormMeta.load_kanban_column_fields` (S9) |
| `bridge::masked_fields(ctx, meta, parenttype)` (S9) | lewat `PermBridge::masked_fields`; tanpa jembatan: `[]` untuk Administrator atau meta tanpa field ber-`mask`, selain itu error internal komposisi (S15, sebelumnya D-4). Dipakai `get_meta_bundle` (`FormMeta.as_dict`) |
| `bridge::missing(what)` (S15) | `FrappeError::internal("Karat: <what> belum terpasang ...")` (500 `Exception`, tanpa `_server_messages`): jembatan yang wajib dipasang komposisi (`karat-cli` selalu memasang `PermBridge`, `AuthEvents`; pipeline memasang `MethodCaller`) tidak ada. Bukan D-4: tidak ada fitur upstream yang belum di-port, jadi tidak ada baris stub; hanya terjangkau oleh uji atau router yang dirakit tanpa jembatan |
| `bridge::handle_does_not_exist_error(ctx, err) -> FrappeError` | `permissions.py:handle_does_not_exist_error`: `DoesNotExistError` ber-`doctype` + jembatan → `check_doctype_permission(doctype, "read")`; error darinya menggantikan. S11 memanggilnya di `handle_exception` |

## 7. Ringkasan antarmuka per tahap (semua selesai)

| Tahap | Antarmuka | Rincian |
| --- | --- | --- |
| S1 (**selesai**) | Bagian 1–6 | — |
| S2 (**selesai**, data) | Fixture v2 dan snapshot v2, tanpa antarmuka Rust | `docs/difftest.md` bagian "Data fixture" |
| S3 (**selesai**) | `karat_core::cache`, `karat_db::cache`, `Site::{cache, epochs}`, harness `ensure_karat_redis`/`flush_karat_redis` | Bagian 8 |
| S4 (**selesai**, alat uji) | `unordered_keys`, langkah HEAD, `error_shape`, rujukan deviasi, penghitung `read/**` | `docs/difftest.md` |
| S5 (**selesai**) | `karat_meta::query_env::{CtxEnv, AdminQueryEnv}`, `karat_db::query::{ast, dynamic, mysqldb, exec}` | Lihat bagian 10 |
| S6 (**selesai**) | `karat_db::query::{child_query, py::suggestion, administrator_doc_plan_for}`, `SelectQuery.child_queries`, `ast::Term::Lit`, `karat_desk::reportview::{clean_params, validate_args, get_count_from_form}` | Lihat bagian 14 |
| S7 (**selesai**) | `karat_db::query::{dbutil, dates, nested}`, filter `filters.rs`, `QueryEnv::log_message`, `karat_core::cast` (dipindah dari karat-meta), `Tx::{savepoint, rollback_to, release_savepoint, value_cache}` | Lihat bagian 11 |
| S8 (**selesai**) | `karat_perm::{roles, rights, role, user_perm, share, check, errors, fields, query, cache, hooks, boot, bridge}`, `karat_sdk::perm_hooks::{HasPermissionHook, QueryConditionHook, register_has_permission, register_query_conditions}` | Lihat bagian 9 |
| S10 (**selesai**, alat uji saja) | CLI `karat-difftest --property N [--seed HEX] [--property-spec F] [--property-only]` dan `karat-difftest gen [--check]`; `karat_difftest::property::{load_catalog, case_strategy, drive, Judge, LiveJudge, Report, failure_signature}`, `karat_difftest::generator::{Matrix, diff_tree, write_tree, validate_generated}`, `runner::Runner::{open_session, run_session_step, close_session}`, `scenario::PROPERTY_DIR`; CI `KARAT_PROPERTY_SELF_CASES` (200) dan `KARAT_PROPERTY_CASES` (1.000) di `scripts/ci.sh` | `docs/difftest.md` bagian "Property test (M2-D15)" dan "Generator matriks" |
| S9 (**selesai**) | Integrasi permission jalur baca: `PermEnv` di reportview/Notification Log, getdoc/docinfo, `PermBridge::masked_fields`, kanban form meta, `get_current_user_permissions`, `karat_doc::load::not_found` | Lihat bagian 15 |
| S11 (**selesai**) | `karat_http::api::{route::match_api, Dispatcher, rpc_v2}`, `ParamType::Union(&[Atom])`, `MethodSpec::{call_bind, type_error, param}`, `werkzeug::method_not_allowed`, `karat_desk::{client, rest}`, `karat_doc::copy` | Lihat bagian 16 |
| S12 (**selesai**) | `karat_auth::{authz::validate_auth, b64, crypto, hooks}`, `AuthEvents` di `karat-doc/src/activity_log.rs` | Lihat bagian 12 |
| S13 (**selesai**) | `karat_meta::{clear_doctype_cache, metadata_version}`, cache `bootinfo` | Lihat bagian 13 |
| S14 (**selesai**, alat uji dan skenario) | `karat_difftest::generator::{Spec, MetaMatrix, MetaFile, MetaEndpoint, DEFAULT_META_MATRIX, DEFAULT_SPECS}`: `Spec::load/parse` memilih `Matrix` (filter) atau `MetaMatrix` dari key `kind`; CLI `karat-difftest gen [--matrix F]... [--check]` (bawaan semua spesifikasi `crates/karat-difftest/matrix/`) | `docs/difftest.md` bagian "Generator matriks"; `Matrix` S10 tidak berubah |
| S14 (**selesai**, error) | `FrappeError.uncaught` + `FrappeError::uncaught(exc, msg)`, `karat_http::gunicorn::internal_error()`, `karat_db::query::QueryError::NotRun` | Bagian 4 |
| S15 (**selesai**) | `karat_http::bridge::missing(what)`: jembatan yang belum terpasang = error internal komposisi (bukan D-4); tahap CI `rust` menjalankan uji integrasi DB (`KARAT_TEST_SITES` ke DB `karat_citest`) | Bagian 6, "Uji dan lingkungan" |

## 8. Cache Redis milik Karat (tahap S3; M2-D1..M2-D4, FR-AUTH-2/FR-META-3 infrastruktur)

Satu server Redis untuk semua instans Karat di server dev: container `karat-redis` (`scripts/redis/compose.yaml`,
`127.0.0.1:6320`, `make redis-up`/`redis-down`). Isolasi lewat prefix `<db_name>|`; Redis itu tidak pernah di-FLUSHALL.

### 8.1 `karat_core::cache` (tanpa dependency `redis`)

```rust
pub trait CacheBackend: Send + Sync + Debug + 'static {       // perintah mentah, kunci lengkap, nilai byte
    get, set(ttl), delete(&[String]) /* UNLINK */, keys(pattern) /* SCAN MATCH */, exists, hget, hset, hdel,
    hdel_names /* MULTI/EXEC */, hgetall -> HashEntries, hkeys, rpush, lrange, llen, ping, publish
}
pub struct SiteCache;                                         // Clone; Site.cache
impl SiteCache {
    pub fn new(backend: Arc<dyn CacheBackend>, db_name: &str) -> Self;
    pub fn memory(db_name: &str) -> Self;                     // MemoryBackend baru (uji)
    pub fn make_key(&self, key) -> String;                    // "<db>|<key>"
    pub fn user_key(user, key) -> String;                     // "user:<u>:<k>" (lalu diberi prefix seperti kunci biasa)
    // Fail-open (Connection ditelan): get/set(ttl)/hget/hset/hdel/hdel_names/delete/get_keys/delete_keys/
    // delete_pattern/exists/hkeys/publish_invalidate. Tidak ditelan: hgetall/rpush_raw/lrange_raw/llen.
    pub async fn get<T: DeserializeOwned>(&self, key) -> CacheResult<Option<T>>;
    pub async fn set<T: Serialize + ?Sized>(&self, key, &T, ttl: Option<Duration>) -> CacheResult<()>;
    pub async fn hget<T>(&self, name, field) -> CacheResult<Option<T>>;  pub async fn hset<T>(&self, name, field, &T);
    pub async fn hdel(&self, name, &[&str]);  pub async fn hdel_names(&self, &[&str], field);
    pub async fn hgetall<T>(&self, name) -> CacheResult<Vec<(String, T)>>;  pub async fn hkeys(&self, name);
    pub async fn delete(&self, &[&str]);  pub async fn exists(&self, key) -> CacheResult<bool>;
    pub async fn get_keys(&self, key) -> CacheResult<Vec<String>>;   // pola "<db>|<key>*" apa adanya
    pub async fn delete_keys(&self, key) -> CacheResult<u64>;        // RedisWrapper.delete_keys
    pub async fn delete_pattern(&self, glob) -> CacheResult<u64>;    // "<db>|<glob>", mis. "*KT Simple*"
    pub async fn rpush_raw(&self, key, &str) -> CacheResult<u64>;    // teks apa adanya (deferred insert)
    pub async fn lrange_raw(&self, key, start, stop) -> CacheResult<Vec<String>>;  pub async fn llen(&self, key);
    pub async fn ping(&self) -> bool;                                // RedisWrapper.connected()
    pub async fn publish_invalidate(&self, &Invalidation) -> CacheResult<()>; // kanal "<db>|karat:invalidate"
}
pub enum CacheError { Connection(String), Protocol(String), Serde { key, message } } // From<CacheError> for FrappeError (500)
pub enum CacheKind { Meta, Singles, InstalledApps, Www, All }  // serde snake_case
pub struct Invalidation { kind: CacheKind, doctype: Option<String> } // {"kind":"meta","doctype":"KT Simple"}
pub struct CacheEpochs;                                        // Site.epochs: Arc<CacheEpochs>
impl CacheEpochs { fn stamp(kind) -> EpochStamp; fn is_current(kind, stamp) -> bool; fn bump(kind); fn current(kind) -> u64 }
pub struct EpochMap<V: Clone>;                                 // L1 per proses yang kosong saat epoch naik
impl<V> EpochMap<V> { fn new(kind); fn get(&epochs, key) -> Option<V>; fn insert(&epochs, stamp, key, V) -> bool; fn remove; fn clear }
pub struct MemoryBackend;                                      // uji: set_unreachable(bool), published(), all_keys()
pub fn glob_match(pattern: &[u8], s: &[u8]) -> bool;           // util.c:stringmatchlen
```

- Nilai = JSON kompak `serde_json` (bukan pickle; SPEC "Larangan berbagi state"), urutan key dan int/float
  dipertahankan. List menyimpan teks apa adanya (`py_json_dumps` untuk `insert_queue_for_*`, jebakan infra 11).
- **Pola L1** (S13: meta, Single, `installed_apps`, www): ambil `site.epochs.stamp(kind)` **sebelum** memuat dari DB,
  simpan dengan `EpochMap::insert(&site.epochs, stamp, ..)` (ditolak bila invalidasi tiba selama memuat), baca dengan
  `EpochMap::get(&site.epochs, ..)`. Setelah mengubah sesuatu yang di-cache: kosongkan L1 lokal lalu
  `site.cache.publish_invalidate(&Invalidation::doctype(CacheKind::Meta, dt))` (setelah commit, D-13).
- `Site::new(name, config, pool, cache, epochs)`; `Site::with_memory_cache(name, config, pool)` untuk uji tanpa Redis
  (struct literal `Site { .. }` tidak dipakai lagi di luar karat-core).

### 8.2 `karat_db::cache` dan `Sites`

| Item | Isi |
| --- | --- |
| `RedisBackend::new(url)` | `ConnectionManager` lazy (tanpa retry sambungan, sambung 1 detik, balasan 3 detik; DEV-24). Kegagalan koneksi = `CacheError::Connection`; setiap perintah selalu mencoba Redis (jeda `RETRY_AFTER` dihapus, temuan review STATE-1). Koneksi yang putus (`is_dropped`: pipa patah, reset, EOF; bukan ditolak/batas waktu) disambung ulang dan perintahnya dikirim sekali lagi, padanan redis-py `ConnectionPool.get_connection`. WARN sekali per putus, INFO saat tersambung lagi. URL tidak sah = fail-open + ERROR log |
| `CacheHub::new(url)` | Backend + `EpochRegistry` (epoch per DB) + bus pub/sub (task latar, berhenti saat hub di-drop). `site_cache(db)`, `epochs(db)`, `stats()` (`connects`, `messages`), `bus_tag()` (`lib-ver` koneksi bus, `lib-name=karat-bus` di `CLIENT LIST`) |
| Bus | `PSUBSCRIBE *\|karat:invalidate`; pesan menaikkan epoch jenisnya untuk DB itu (isi tak dikenal = `All`); setiap tersambung (pertama dan sesudah putus) dan saat putus: `All` untuk semua DB registri. `PING` keepalive 30 detik |
| `ping_url(url)` | PING sekali tanpa klien permanen (`karat serve` mencatat WARN saat start bila gagal) |
| `Sites::get` | Membuat hub per URL `redis_cache` (config site efektif; default upstream `redis://127.0.0.1:13311` bila tidak diset) dan `Site { cache, epochs }`. Config dibaca ulang bila umur > `CONFIG_TTL` (60 detik, `site_cache(ttl=60)`): config sama = `Site` sama; berubah = `Site` baru (pool lama dipakai lagi bila parameter DB sama; `ext` baru). `Sites::cache_hub(url)`, `with_config_ttl(d)` (uji) |

### 8.3 Harness (`scripts/harness.sh`)

`KARAT_REDIS_URL` (`redis://127.0.0.1:6320`), `ensure_karat_redis` (nyalakan bila perlu + PING wajib),
`karat_redis_ping`, `check_sites_redis SITES_DIR` (`redis_cache` wajib Redis Karat; tidak ada = peringatan),
`flush_karat_redis DB [SITES_DIR]` (Lua `SCAN MATCH "<DB>|*"` + `UNLINK` lewat `redis-cli` di container; nama DB
`[A-Za-z0-9_]`). `scripts/karat-env.sh` menulis `redis_cache` (hanya 6320 yang diterima), menyalin `encryption_key`
site oracle, mengosongkan `<DB>|*` setiap kali DB dipulihkan, dan memakai penanda `var/apps/.tag` = tag +
`karat.fixture-hash`. `scripts/ci.sh` tahap rust mengekspor `KARAT_TEST_REDIS` (uji `crates/karat-db/tests/
cache_redis.rs`, prefix acak `karat_test_<pid>_<n>|`); tahap oracle juga `make redis-up`; tahap difftest/e2e-karat
mensyaratkan PING.

## 9. Permission: `karat-perm` (tahap S8, FR-PERM-1..7, M2-D16)

Semua fungsi menerima `user` eksplisit bila upstream menerimanya; yang upstream baca dari session (`frappe.get_roles()`
tanpa argumen, `Meta.get_masked_fields`, `Document.get_permlevel_access`, `get_user_permission_default`) memakai
`ctx.user`. Cache per request di `ctx.ext` (`karat_perm::cache::clear(ctx)` membuangnya).

```rust
// check: permissions.py:has_permission (+ dekorator log), get_doc_permissions, has_controller_permissions
pub struct HasPerm<'a> { doctype, ptype, target: Target<'a>, user: Option<&'a str>, parent_doctype, print_logs, ignore_share }
HasPerm::new(dt, ptype).doc(&doc) | .name("n") .user("u") .parent(Some("P")) .quiet()   // default print_logs=True
pub enum Target<'a> { None, Name(&'a str), Doc(&'a Document) }      // Name: dimuat seperti frappe.get_lazy_doc
// Name("") = None (truthiness `if doc:`, review M2 PERM-1; int 0 dipetakan pemanggil, mis. frappe.client.has_permission);
// Single: nama apa pun memuat tabSingles bernama meta.name (Document.load_from_db, review M2 PERM-2)
pub fn has_permission<'a>(ctx: &'a mut Ctx, req: HasPerm<'a>) -> BoxFuture<'a, FrappeResult<bool>>;
pub async fn get_doc_permissions(ctx, doc: &Document, user: Option<&str>, ptype: Option<&str>) -> FrappeResult<DocPerms>; // .to_json() = docinfo.permissions
pub async fn load_doc(ctx, doctype, name) -> FrappeResult<Document>;   // baris + child; tidak ada: DoesNotExistError ber-doctype
// errors
pub async fn check_doctype_permission(ctx, doctype, ptype) -> FrappeResult<()>;  // message_log, disable_traceback, error_message
pub async fn has_permission_or_throw(ctx, req: HasPerm) -> FrappeResult<bool>;    // frappe.has_permission(throw=True)
pub async fn check_permission(ctx, doc: &Document, ptype) -> FrappeResult<()>;    // Document.check_permission
// roles / role / rights
pub async fn get_roles(ctx, user) -> FrappeResult<Arc<Vec<String>>>;  roles::{session_roles, is_system_user, user_type,
    get_doctype_roles(meta, access_type), only_for(ctx, &[roles], message), check_app_permission(ctx)}
pub async fn get_role_permissions(ctx, meta: &DocMeta, user, is_owner) -> FrappeResult<Arc<RolePerms>>; // .to_json(): if_owner, has_if_owner_enabled, hak
role::{allow_everything, only_has_select_perm, compute_role_permissions}; rights::{STD_RIGHTS, doctype_ptype_map, get_rights}
// user_perm / share
pub async fn get_user_permissions(ctx, user) -> FrappeResult<Arc<UserPerms>>;  // .to_json() = boot user.user_permissions
user_perm::{filter_allowed_docs_for_doctype, get_allowed_docs_for_doctype, get_user_default(ctx, key, user, &defaults),
    not_in_user_permission(ctx, key, &value, user), is_a_user_permission_key, scrub, unscrub}
share::{get_shared(ctx, dt, user, &rights, share_name, limit), get_shared_doctypes, get_users(ctx, &doc) /* docinfo.shared */}
// fields
fields::{permlevel_access(ctx, meta, ptype, parenttype, user), get_permission_type(ctx, dt, parent, user),
    permitted_fieldnames, permitted_fields(ctx, dt, parenttype, user, Option<PlanType>, ignore_virtual),
    filterable_fields(ctx, dt, parenttype, Option<PlanType>, user), masked_fields(ctx, meta, parenttype) /* session */,
    mask_field_value(fieldtype, options, &Value), mask_fields(ctx, &mut doc),
    apply_fieldlevel_read_permissions(ctx, &mut doc) -> MaskedNames}   // MaskedNames: field ber-mask (serializer jangan cast ke 0)
// query: jawaban mesin query (bagian 5)
pub struct PermEnv<'c>;  PermEnv::new(ctx, user: Option<&str>)   // QueryEnv + QueryPermission; perm() = Some(self)
query::{plan(ctx, user, PlanRequest), doc_plan(ctx, user, DocPlanRequest), conditions(ctx, user, CondRequest),
    requires_owner_constraint(&RolePerms), user_permission_conditions(..)}
// boot, bridge, hooks
boot::{build_permissions(ctx, user, &roles) -> PermLists, PermLists::entries(), active_domains};
pub struct Bridge;  // impl karat_http::PermBridge; bridge::list_values(ctx, dt, fields, filters) = DatabaseQuery::execute_dicts + PermEnv
hooks::{hook_paths, call_has_permission, call_query_conditions, permission_query_conditions, PORTED_HAS_PERMISSION, PORTED_QUERY}
```

- Pemasangan (S9): `reg.perm_bridge(Arc::new(karat_perm::Bridge))` di `karat-cli`; mesin query ber-permission:
  `let mut env = karat_perm::PermEnv::new(ctx, user); DatabaseQuery { doctype }.execute(&mut env, &args, &mut log)`.
- `getdoc`/`frappe.client.get`/REST read (S9/S11): `check_permission(ctx, &doc, "read")` lalu
  `apply_fieldlevel_read_permissions(ctx, &mut doc)`; `docinfo.permissions` = `get_doc_permissions(ctx, &doc, None,
  None)`; dokumen tidak ada: `check_doctype_permission` + `clear_last_message` + `[]`.
- `boot/user.rs` (S9): ganti `get_roles`, `build_permissions`, `doctype_ptype_map`, `user_permissions` dengan versi
  `karat-perm` (salinan M1 di `karat-desk` lalu dihapus; S-BOOT-20).
- Uji pembanding oracle: `crates/karat-perm/tests/perm_db.rs` (fixture `tests/data/perm.oracle.json`, pembangkit
  `gen_perm_oracle.py`; bangkitkan ulang bila snapshot berubah).

## 10. Mesin query fondasi (tahap S5, FR-DB-1, FR-DB-4, FR-PERM-5 mesin)

```rust
// karat_db::query
pub enum Access { Ignore, Perm }                                  // Perm: env.perm() wajib berisi
pub struct GetQuery<'a> { doctype, fields, filters, or_filters, order_by, group_by, limit, offset, distinct,
    access, mode, parent_doctype, reference_doctype, ignore_user_permissions }   // GetQuery::new(dt, &fields)
pub async fn get_query(q: &GetQuery<'_>, env: &mut dyn QueryEnv) -> QueryResult<SelectQuery>;
pub fn validate_doctype(name: &str) -> QueryResult<()>;   // builder.py:validate_doctype (TABLE_NAME_PATTERN), Throw
                                                          // "Invalid DocType: X"; dipakai juga karat-auth (RULE2-5)
// karat_core::pystr: cint_big(v) -> PyInt { Small(i64), Big(String) }; exceeds_u64(), saturating_i64(), text(),
// plus_one() (`limit + 1` Python tanpa batas, v2 document_list RULE2-4)
impl SelectQuery {
    pub fn ast(&self) -> &ast::Select; pub fn statement(&self) -> SelectStatement;
    pub fn check_columns(&self) -> QueryResult<()>;               // allowlist FR-DB-4, tiruan 1054 (M2-D8)
    pub fn build(&self) / sql(&self) -> Result<(String, Vec<Value>), DbError>;   // sql(): + LIMIT literal QRY-3
    pub fn set_literal_limit(&mut self, limit: String, offset: Option<String>);  // cint Python > 2^64-1 (v1, v2 RULE2-4)
    pub fn count_statement(&self) -> SelectStatement; pub fn select_column(&mut self, col: &str);
    pub selects_own_name: bool; pub name_field_injected: bool; pub mask_doctype: Option<String>;
    pub masked: Vec<MaskedField>;
}
pub struct DatabaseQuery<'a> { pub doctype: &'a str }
impl DatabaseQuery<'_> {
    pub async fn execute(&self, env, args: &ExecuteArgs, log: &mut Vec<String>) -> QueryResult<QueryOutput>;
    pub async fn execute_dicts(&self, env, args) -> QueryResult<Vec<Row>>;    // pemanggil internal
    pub async fn get_query(&self, env, args) -> QueryResult<Option<SelectQuery>>;   // run=0, None = ignore_ddl
}
pub async fn run_list(env, doctype, args) -> QueryResult<Vec<Row>>;          // frappe.get_all
// exec
pub struct RunOpts<'a> { as_dict, pluck, update: Option<&'a Json>, debug }
pub enum QueryOutput { Dicts(Vec<Row>), Lists(Vec<Vec<Value>>), Pluck(Vec<Value>) }   // to_json()
pub async fn exec::run(q: &SelectQuery, env, opts: &RunOpts, log: &mut Vec<String>) -> QueryResult<QueryOutput>;
pub fn exec::mask_field_value(f: &MaskedField, v: &Value) -> Value;
// ast: TableRef{doctype, alias}, Column, Term{Col, Star, Val, Func{name: &'static str, args}, Arith},
//      Criterion{Cmp, In, Like{escape}, Between, Null, All, Any, InSelect, Raw}, Join{Left|Inner}, Select, Dir
// dynamic: parse(field, doctype, meta, allow_tab_notation) -> Option<DynamicField{Child|Link}>, LinkAliases,
//          join_child(&mut Select, child, parent, parentfield), join_link(&mut Select, &mut LinkAliases, env,
//          Option<LinkPerm>, target, link_fieldname) -> TableRef   // kondisi permission target di ON
// mysqldb: Clause, unknown_column(x, clause), table_missing(dt), check_columns(&Select, &TableColumns)
// administrator_doc_plan(meta, doctype) -> DocPlan                 // STUB S-QUERY-01, dipakai AdminQueryEnv
```

- `karat_core::ExcType::from_mysql_errno(errno)` dan `FrappeError::mysqldb(errno, msg)`: kelas mysqlclient untuk
  setiap error server; `From<DbError>`/`From<sqlx::Error>` sudah memakainya (S-HTTP-16 lama ditutup).
- Lingkungan request: `karat_meta::query_env::CtxEnv::new(ctx)` (tanpa permission) dan
  `AdminQueryEnv::new(ctx)` (Administrator dari meta; user lain D-4 S-QUERY-01). S8/S9 mengganti `AdminQueryEnv`
  dengan struct `karat-perm` yang mengimplementasikan `QueryEnv` + `QueryPermission`.
- Pesan `debug`/`Syntax error in query` dikembalikan lewat `log`; pemanggil memindahkannya ke `ctx.debug_log`
  (lingkungan memegang `&mut Ctx`, jadi `log` dibuat lokal lalu `ctx.debug_log.extend(log)`).
- Untuk S6/S7: field/filter/order pada tabel lain dibangun sebagai `Term::col(&TableRef, f)`; namespace dan
  allowlist otomatis. `Selected.alias` dipakai `check_columns` sebagai alias SELECT (ORDER BY/GROUP BY). Label
  ekspresi tanpa alias (query.md 7.3) dipasang S6 sebagai alias item SELECT. `Engine.name_field_injected` diisi
  bersama `ChildQuery`; pemeriksaan 417 dengan distinct/group_by/agregat (`COUNT/SUM/AVG/MAX/MIN`) sudah ada.

## 11. Mesin query: filter, tanggal, nested set, utilitas `frappe.db`, savepoint (tahap S7, FR-DB-3, FR-DB-6, FR-DB-7)

Filter dibangun async di dalam `get_query` (bagian 10): semua bentuk `database/query.py:Engine.apply_filters`
(skalar, dict, list 2/3/4/5, list nama, bersarang kiri ke kanan, grup tunggal, `or_filters`), semua operator
`OPERATOR_MAP`, nested set, `timespan`/`previous`/`next`, IFNULL compat, `_assign`/`_liked_by`, link/child (join
lewat `dynamic`), child otomatis, `[doctype, f, op, v]`, error Python/`frappe.throw` dengan teks upstream. Nilai
list/dict yang pypika tulis apa adanya menjadi `Criterion::Malformed` (template tanda baca + `?`, ditolak MariaDB
1064, teks DEV-23); `regex`/`ilike` = `Criterion::Matching`; aritmetika sebagai kondisi = `Criterion::Expr`.

```rust
// karat_db::query
trait QueryEnv { fn log_message(&mut self, msg: Message) {} }   // default membuang; CtxEnv/AdminQueryEnv/PermEnv -> ctx.message_log
karat_meta::query_env::log_message(ctx, msg);                   // kecuali flags.mute_messages
// dates (utils/data.py, model/db_query.py)
dates::{get_timespan_date_range(ts, today, week_start) -> Option<(Date, Date)>, get_date_range(op, &Json, today, week),
    between_today(datetime_field, today), convert_type_for_between_filters(&Json, end_of_day, today) /* non-ISO: STUB S-QUERY-05 */,
    parse_iso_date, format_date, format_datetime, bound_time}
// nested (database/query.py:get_nested_set_hierarchy_result)
nested::{NESTED_SET_OPERATORS, is_negated, hierarchy_result(env, ref_doctype, &name, hierarchy) -> Vec<Json>}
// dbutil (database/database.py:Database)
dbutil::sql(tx, sql, params, log) -> crate::Result<Vec<Row>>          // frappe.db.sql: log "Syntax error in query" (1064)
dbutil::get_values(env, dt, filters: Option<&Json>, fieldname: &Json, &ValuesOpts, log) -> QueryResult<Values>
dbutil::get_value(env, dt, filters, fieldname, &ValuesOpts, log) -> QueryResult<Option<OneValue>>   // .to_json()
dbutil::get_values_from_single(env, SingleFields::{Star, List(&[Json]), Tuple(&[Json])}, filters, dt, &SingleOpts, log) -> Values
dbutil::get_singles_dict(env, dt, cast: bool, debug, log) -> QueryResult<Row>
dbutil::get_single_value(env, dt, field, cache: bool, log) -> QueryResult<Value>  // 417 "Field <strong>f</strong> does not exist on <strong>dt</strong>"
dbutil::exists(env, dt: &Json, dn: Option<&Json>, cache, log) -> QueryResult<Option<OneValue>>
dbutil::count(env, dt, filters, distinct, cache, log) -> QueryResult<Value>      // SELECT DISTINCT COUNT(*)
dbutil::a_row_exists(env, dt) -> QueryResult<bool>
dbutil::set_value(env, site, dt, dn: Option<&Json>, &[(field, Value)], &SetOpts, log)   // dn None/== dt -> set_single_value
dbutil::set_single_value(env, site, dt, &[(field, Value)], &SetOpts, log)             // + singles::invalidate (L1)
dbutil::delete(env, dt, filters, log) -> QueryResult<u64>
dbutil::is_single_doctype(env, dt)
pub struct ValuesOpts { ignore, as_dict, debug, order_by: OrderBy::{Default, None, By(&str)}, update, cache, pluck, distinct, limit }
pub enum Values { None, EmptyDict /* {} */, Rows(QueryOutput) }   pub enum OneValue { Dict(Row), Tuple(Vec<Value>), Scalar(Value) }
pub struct SetOpts { modified, modified_by, update_modified /* default true */ }
// karat_core
cast::{cast, flt, cint_sbool, CastUnsupported}      // utils/data.py:cast; karat_meta::cast mengekspor ulang
Tx::{savepoint(name), rollback_to(name) /* + value_cache.clear() */, release_savepoint(name)}   // nama ^\w+$ (sqlx::Error::InvalidArgument)
Tx::{value_cache(), value_cache_mut()} -> ValueCache { get::<T>, insert, contains, clear }      // dibersihkan commit/rollback
```

- Lingkungan: `let mut env = karat_meta::query_env::CtxEnv::new(ctx); let mut log = Vec::new(); let r =
  dbutil::get_single_value(&mut env, dt, f, true, &mut log).await; ctx.debug_log.extend(log);`. Query `dbutil`
  dibangun tanpa permission (mode qb) lewat lingkungan `Lenient` (meta kosong untuk DocType tanpa meta, seperti
  `Engine` upstream yang tidak mewajibkan meta; `tabSingles` = DocType `Singles`).
- `frappe.client.get_value` Single (S11): `dbutil::get_values_from_single(&mut env, SingleFields::List(&fields),
  filters, dt, &SingleOpts { as_dict, ..Default::default() }, &mut log)` lalu `value[0] if value else {}`.
  `frappe.client.get_single_value`: `dbutil::get_single_value(.., cache=true, ..)`.
- Penulis Single (M3): `set_single_value` membuang L1 proses ini; setelah commit pemanggil wajib
  `karat_db::singles::clear_cache(site, dt)` (D-13). `clear_document_cache` dokumen biasa: tidak ada cache dokumen
  lintas request di M2 (M2-D4).
- Di luar M2: `for_update`/`skip_locked`/`wait`, `run=False`, `bulk_update`. UPDATE/DELETE dengan filter yang butuh
  join dan DocType dict di filter empat elemen: D-4 (STUB S-QUERY-08).
- Uji: `cargo test -p karat-db --lib query::` (filters/tests.rs, dates, dbutil/tests.rs);
  `KARAT_TEST_SITES=$PWD/var/sites-karat_m2s07 cargo test -p karat-meta --test dbutil_db` (80 kasus pembanding
  `tests/data/dbutil.oracle.json`, pembangkit `gen_dbutil_oracle.py` bench console nol tulis; jalur tulis dan
  savepoint di transaksi yang di-rollback); skenario `scenarios/read/filter_shape/` (10 file).

## 12. Auth lengkap dan sesi di Redis (tahap S12, FR-AUTH-1..5, M2-D1, M2-D7, M2-D17..M2-D19)

```rust
// karat_auth::session (sessions.py) — hash Redis "<db>|session", field sha256(sid), nilai JSON sessiondata, tanpa TTL
pub const SESSION_HASH: &str = "session";
pub async fn cache_get(site: &Site, sid_hash: &str) -> FrappeResult<Option<Map<String, Json>>>; // miss bila Redis mati
pub async fn cache_set(site: &Site, sid_hash: &str, data: &Map<String, Json>) -> FrappeResult<()>;
pub async fn cache_del(site: &Site, sid_hash: &str) -> FrappeResult<()>;
pub const USER_CACHE_KEYS: [&str; 17];                               // cache_manager.user_cache_keys
pub async fn clear_user_cache(ctx: &mut Ctx, user: &str) -> FrappeResult<()>;   // frappe.clear_cache(user=), saat login
pub async fn delete_session(ctx, sid: &str, user: Option<&str>, reason: &str) -> FrappeResult<()>;
pub async fn delete_session_hash(ctx, sid_hash: &str, user: Option<&str>, reason: &str) -> FrappeResult<()>; // + logout_feed
pub async fn clear_sessions(ctx, user: &str, keep_current: bool, force: bool) -> FrappeResult<()>;
pub fn sessions_to_clear_offset(simultaneous: i64, same_user: bool, keep_current: bool, force: bool) -> i64;
// karat_auth::authz (auth.py) — SessionLayer::validate_auth memanggil validate_auth
pub async fn validate_auth(ctx: &mut Ctx) -> FrappeResult<()>;
pub async fn set_user(ctx: &mut Ctx, user: &str) -> FrappeResult<()>; // frappe.set_user: Session.user = local_sid = user
pub fn split_header(raw: &[u8]) -> Vec<&[u8]>;  pub fn latin1(bytes: &[u8]) -> String;
pub enum ApiKeyError { Swallowed, Raise(FrappeError) }             // except (AttributeError, TypeError, ValueError)
// karat_auth::b64 (base64.b64decode non-strict CPython)
pub fn py_b64decode(input: &[u8]) -> Result<Vec<u8>, PyB64Error>;  pub fn py_urlsafe_b64decode(input: &[u8]) -> ..;
pub enum PyB64Error { NonAscii /* ValueError */, Binascii /* binascii.Error */ }
// karat_auth::crypto (utils/password.py; Fernet port di atas aes/cbc/hmac, DEV-21)
pub fn fernet_decrypt(token: &str, key: &str) -> Result<String, DecryptError>; // BadKey | InvalidToken | NotUtf8
pub async fn get_decrypted_password(ctx, doctype, name, fieldname) -> FrappeResult<Result<String, Decrypted>>;
pub enum Decrypted { None /* tidak ada / InvalidToken, pesan sudah di message_log */, ValueError }
// karat_auth::feed (activity_log/feed.py, lewat karat_http::AuthEvents)
pub async fn login_feed(ctx, user: &str); pub async fn logout_feed(ctx, user: Option<&str>, reason: &str);
pub async fn add_authentication_log(ctx, subject, user, operation, status) -> FrappeResult<()>; // tanpa jembatan: WARN
pub async fn get_fullname(ctx, user: &str) -> FrappeResult<String>; pub fn bold(&str) -> String;
// karat_auth::hooks (LoginManager.run_trigger, manifest D-12; path app lain D-4 S-AUTH-14)
pub async fn run_trigger(ctx, event: &str, lm_user: &str) -> FrappeResult<()>;
pub async fn validate_auth_via_hooks(ctx) -> FrappeResult<()>;
pub async fn unseen_notes(ctx) -> FrappeResult<()>;                 // on_login: SET "unseen_notes::<ctx.user>" (JSON list)
pub async fn clear_session_defaults(ctx); pub async fn clear_default(ctx, key, parent); pub async fn is_setup_complete(ctx);
pub const UNSEEN_NOTES_KEY: &str = "unseen_notes::";
// karat_auth::home (website/utils.py, auth.py:set_user_info)
pub async fn get_home_page(ctx) -> FrappeResult<String>;            // hget/hset "home_page" per ctx.user
pub async fn system_user_home_page(ctx, &UserInfo) -> ..; pub async fn website_user_home_page(ctx, &UserInfo) -> ..;
pub async fn get_role_home_page(ctx) -> FrappeResult<Option<String>>; pub fn get_url_to_workspace(name, public) -> String;
// karat_auth::apps (apps.py, installed_applications.py)
pub async fn get_apps(ctx) -> FrappeResult<Vec<Json>>; pub async fn get_default_path(ctx) -> FrappeResult<Option<String>>;
pub async fn get_default_app(ctx); pub async fn get_route(ctx, app); pub fn is_desk_apps(&[Json]) -> bool;
// karat_auth::login / password / user
pub fn login::validate_ip_address(ctx, Option<&UserInfo>) -> FrappeResult<()>; pub fn login::ip_allowed(ip, &[String]);
pub fn password::hash_default(pwd: &str, salt: &[u8; 16]) -> String; pub fn password::needs_update(hash: &str) -> bool;
pub async fn user::update_password(ctx, user: &str, hash: &str) -> FrappeResult<()>;
// karat_doc::activity_log
pub struct ActivityLogEvents;                                       // impl karat_http::AuthEvents
pub async fn add_authentication_log(ctx: &mut Ctx, log: AuthLog<'_>) -> FrappeResult<()>;
```

- Komposisi: `karat-cli` mendaftarkan `reg.auth_events(Arc::new(karat_doc::activity_log::ActivityLogEvents))`. Owner
  Activity Log = `ctx.user` saat dipanggil (kosong = NULL, resume sesi kedaluwarsa). Commit: `LoginManager.fail` dan
  `delete_session` commit sendiri; Activity Log login sukses ikut transaksi request (login GET di-rollback, D-13).
- `www` memakai port yang sama: `karat_desk::www::settings::{get_apps, get_default_path}` dan `www::get_home_page`
  memanggil `karat_auth::{apps, home}`; boot membaca `unseen_notes::<user>` yang ditulis hook `on_login`.
- Uji: `crates/karat-auth/tests/auth_db.rs` (`KARAT_TEST_SITES`, Redis Karat dari config site; sesi lintas proses,
  Redis mati, token + `last_active`, `deny_multiple_sessions`, `restrict_ip` tiga titik, `default_workspace`, hash ulang
  argon2, Activity Log "Session Expired" tanpa owner), unit `b64` (400 kasus rekaman Python
  `tests/data/b64_cases.oracle.json`), `crypto` (vektor Fernet dan `api_secret` fixture), skenario `scenarios/auth/`
  dan `scenarios/read/token/` (yang terakhir butuh permission non-Administrator S9).

## 13. State Redis non-auth dan invalidasi (tahap S13, FR-META-3, FR-AUTH-2 bagian boot, M2-D4)

Pola L1 bagian 8.1 dipakai semua cache per proses; state kelas A ada di Redis Karat (prefix `<db_name>|`).

```rust
// karat_meta (cache.rs, user_settings.rs)
pub async fn clear_doctype_cache(ctx: &mut Ctx, doctype: &str) -> Result<(), MetaError>; // frappe.clear_cache(doctype=)
pub async fn metadata_version(site: &Site) -> Result<String, MetaError>;      // GET, reset bila kosong
pub async fn reset_metadata_version(site: &Site) -> Result<String, MetaError>; // generate_hash(56) -> SET
pub const METADATA_VERSION: &str = "metadata_version";
pub fn clear_cache(site: &Site, doctype: Option<&str>);                        // L1 proses ini saja
user_settings::{HASH /* "_user_settings" */, get_user_settings, update_user_settings, save,
    entries(site) -> Result<Vec<(String, String)>, CacheError> /* hgetall, terurut */}
// karat_db (singles.rs, globals.rs)
singles::{get, get_detached, prime, invalidate /* L1 lokal */, clear_cache(site, dt) -> CacheResult<()> /* + publish */}
globals::{installed_apps, prime_installed_apps, clear_installed_apps(site) -> CacheResult<()>}
// karat_desk
boot::{BOOTINFO /* "bootinfo" */, REDIS_DOWN_MESSAGE, sessions_get};
boot::momentjs::{timezone_info(Option<&Json>) -> FrappeResult<Json>, get_all_timezones, source_sha256};
deferred_insert::{deferred_insert(ctx, dt, &Json) -> FrappeResult<()>, push(&SiteCache, dt, &Json) -> Pushed,
    queued(&SiteCache, dt), queue_key, QUEUE_PREFIX};
www::env::{WwwEnv::is_fresh(&apps), WwwEnv::sources(), SourceFiles}; www::assets::AssetManifest::is_fresh();
```

| Cache / state | Tempat | Jenis epoch / kunci Redis | Invalidasi |
| --- | --- | --- | --- |
| Meta, form meta, `is_table` (`karat-meta/src/cache.rs`) | L1 | `Meta` | `clear_doctype_cache` (lokal: `Meta`, `All` untuk `DocType`; publish `Meta` + `Singles`), sambung ulang bus |
| Daftar tabel, kolom tabel, `estimate_count` (`schema.rs`) | L1 (`estimate_count` TTL 3600 detik) | `Meta` | sama |
| Single (`karat-db/src/singles.rs`) | L1 | `Singles` | `singles::clear_cache` (setelah commit), `clear_doctype_cache` |
| `installed_apps` (`globals.rs`) | L1 | `InstalledApps` | `globals::clear_installed_apps` (pemasang app, M5) |
| Lingkungan www dan `assets.json` (`karat-desk/src/www/env.rs`) | L1 | `Www` | mtime `assets.json`/`assets-rtl.json`/template yang dimuat, urutan app, epoch |
| `metadata_version` | Redis | `metadata_version` (JSON string) | `reset_metadata_version` (dipanggil `clear_doctype_cache`) |
| `_user_settings` | Redis | hash `_user_settings`, field `<dt>::<user>`, nilai JSON string `json.dumps` | sinkron `__UserSettings` M5 (S-META-02) |
| `bootinfo` | Redis | hash `bootinfo`, field user, nilai = keluaran `get_bootinfo()` (objek JSON) | `clear_user_cache` saat login (S12: `karat_auth::session::USER_CACHE_KEYS`) |
| `unseen_notes::<user>` | Redis (baca di boot, `boot/keys.rs:unseen_notes`) | string JSON list | ditulis hook `on_login`/`on_logout` `karat_auth::hooks::unseen_notes` (S12); kunci tidak ada = `[]` |
| `insert_queue_for_<dt>` | Redis | list, teks `py_json_dumps` | `save_to_db` M5 (S-MISC-04) |

- Kontrak boot dari cache (infra.md 2.4): disimpan tepat setelah `get_bootinfo()` (sebelum `messages`/`change_log`);
  varian cache = key `get_bootinfo` -> `from_cache: 1` -> key yang dihitung ulang; `user.recent = "null"` sebelum
  `user_permissions`/`impersonated_by`. Guard S-BOOT-01 diperiksa ulang pada boot dari cache. `disable_session_cache`
  di config hanya melewati pembacaan (penulisan tetap). Redis mati: boot segar setiap kali, `messages` berisi
  `REDIS_DOWN_MESSAGE` sebelum `change_log`.
- `clear_doctype_cache` hanya langkah "sekarang"; pengulangan setelah commit/rollback dan semua pemanggil (DocType,
  Custom Field, Property Setter, ...) milik M3. Penulis Single (S7 `set_single_value`, M3) memanggil
  `singles::invalidate` saat menulis dan `singles::clear_cache` setelah commit (D-13).
- `deferred_insert` saat Redis tidak terjangkau (`Pushed`): string, dict, dan list tanpa elemen dict dilewati seperti
  `insert_record` upstream (hanya log); list dengan elemen dict = D-4 (S-MISC-04, insert langsung ke DB M5).
- Uji: `crates/karat-meta/tests/cache_redis.rs` (dua `Sites` pada satu Redis: meta, form meta, `metadata_version`,
  pola `*{dt}*` + parent Table, Single, `installed_apps`, sambung ulang bus, `_user_settings`; uji di berkas itu
  bergiliran lewat kunci `SERIAL` karena berbagi kanal invalidasi), `crates/karat-desk/tests/boot_db.rs` (urutan key
  varian cache, Redis mati), unit `boot::momentjs` (pembanding rekaman oracle, drift sha256 `var/apps`),
  `deferred_insert`, `www::env`/`www::assets` (mtime). Menjalankan: `KARAT_TEST_SITES=$PWD/var/sites-karat_m2sNN
  cargo test -p karat-meta --test cache_redis` dan `-p karat-desk --test boot_db` (config site harus menunjuk Redis
  Karat 6320; tanpa itu uji dilewati). Difftest: `scenarios/read/state/*` dan `www/desk_boot` (langkah 2 = varian
  cache di kedua sisi; normalizer membuang `from_cache`, `change_log`, `user.recent`).

## 14. Mesin query: field, fungsi, label, child query, ORDER/GROUP BY, reportview (tahap S6, FR-DB-1, FR-DB-2, FR-DB-5)

Semua bentuk masuk lewat `get_query`/`DatabaseQuery` (bagian 10); modul baru `pub(crate)` kecuali yang disebut.

```rust
// karat_db::query
pub mod child_query {
    pub struct ChildQuery { pub fieldname, pub fields: Vec<Json>, pub parent_doctype, pub doctype,
        pub masked: Option<Vec<MaskedField>> }   // masked None = permission tidak diterapkan
    pub enum ChildSlot { Full(ChildQuery), Half } // Half = field bukan Table (objek setengah jadi upstream)
}
impl SelectQuery { pub child_queries: Vec<ChildSlot> }   // check_columns(): error render pypika tertunda lebih dulu
pub fn administrator_doc_plan_for(meta, doctype, parent: Option<&DocMeta>) -> DocPlan;   // STUB S-QUERY-01 (S9)
pub mod py { pub fn suggestion<'a>(name: &str, candidates: &[&'a str]) -> Option<&'a str>; } // "Did you mean"
// ast: Term::Lit(String) (angka/bool/null/satuan EXTRACT dari nilai bertipe, bukan teks klien),
//      Term::arith_op(), ArithOp::{symbol, left_needs_parens, right_needs_parens} (kurung pypika)
// internal: fields.rs (parse_fields, apply_field_permissions, apply_fields, check_field_permission),
//      functions.rs (FnParser: parse_function/parse_operator), labels.rs (label, render, Style, ifnull_to_coalesce),
//      order.rs (apply_order_by, apply_group_by, apply_default_order_by), child_query::execute (dari exec::run)

// karat_desk::reportview
pub fn clean_params(data: &mut Map<String, Json>);
pub async fn validate_args(ctx: &mut Ctx, data: &mut Map<String, Json>) -> FrappeResult<()>; // parse_json,
    // setup_group_by, validate_fields, validate_filters, strict = None
pub async fn get_count_from_form(ctx: &mut Ctx) -> MethodResult;  // reportview.get_count dari ctx.form_dict
```

- Nama kolom ekspresi tanpa alias (`COUNT(*)`, `` `qty`+1 ``, `coalesce(...)`) dipasang sebagai alias SELECT di akhir
  `get_query` setelah semua join (namespace final), dipotong 255 karakter seperti MariaDB.
- `exec::run` menjalankan child query (satu query per field Table, `parent in names`, `idx asc`, tanpa
  permission) setelah query utama bila hasilnya dict dan baris pertama punya `name`, lalu mask anak, lalu mask induk.
  `name` sisipan dibuang; `_name_field_injected` dengan distinct/group_by/agregat = 417.
- `*` dengan permission di mesin: `DocPlan.permitted` (urutan meta, DEV-14); `reportview` mengganti `"*"`/`["*"]`
  dengan list `get_permitted_fields(parenttype=parenttype or parent_doctype)` sebelum mesin, dan menolak `*` yang
  tidak sendirian (`DataError`). S11 (`frappe.client.get_list`, v1, v2) akan meneruskan `*` ke mesin: skenario
  memakai `unordered_keys`.
- Kolom tabel lain di SELECT/ORDER BY/GROUP BY tanpa join ditulis tanpa namespace (pypika `_foreign_table` hanya
  dari WHERE); allowlist 1054 mencarinya di tabel FROM/JOIN.
- `DatabaseQuery.execute(**kwargs)` kwarg asing: `TypeError ... got an unexpected keyword argument 'x'. Did you mean
  'y'?` (CPython 3.14). Pemanggil lain yang meniru binding kwarg Python (S11: `frappe.client.*`, v2) memakai
  `py::suggestion` dengan daftar parameter berurutan (termasuk `self` untuk method).
- Uji: `cargo test -p karat-db --lib query::` (fields, functions, labels, order, child_query, py) dan
  `cargo test -p karat-desk --lib reportview`; skenario `read/{fields,agg,order,child}` (27 file) terhadap Karat
  pribadi `KARAT_DB=karat_m2s06`, port 18106.

## 15. Integrasi permission jalur baca (tahap S9, FR-PERM-1..7, FR-META-4, M2-D6, M2-D7)

Semua jalur baca Desk memakai `karat-perm` untuk session user; Administrator juga lewat jalur yang sama (hook
`permission_query_conditions` tetap dipanggil). `AdminQueryEnv` (karat-meta) sudah dihapus; `CtxEnv` tetap untuk
`frappe.get_all`/pemanggil internal tanpa permission.

| Upstream | Karat |
| --- | --- |
| `desk/reportview.py` `execute`/`get_count` | `DatabaseQuery{..}.execute/get_query(&mut karat_perm::PermEnv::new(ctx, None), ..)`; `fields *` = `karat_perm::fields::permitted_fields(ctx, dt, parenttype, &ctx.user, None, true)`; `validate_fields` permlevel = `fields::permlevel_access(ctx, &meta_field, "read", Some(data.doctype), user)` |
| `notification_log.get_notification_logs` | `fields=["*"]` + `PermEnv` (hook Notification Log) |
| `desk/form/load.py:getdoc` | `karat_perm::check_doctype_permission` + `ctx.clear_last_message()` + `[]` bila tidak ada; `karat_perm::check_permission(ctx, &doc, "read")`; `fields::apply_fieldlevel_read_permissions` -> `MaskedNames` (nilai mask truthy tidak dikoersi saat `as_dict`, `form/load.rs:restore_masked`) |
| `get_docinfo` `permissions`/`shared` | `karat_perm::get_doc_permissions(ctx, doc, None, None).to_json()`, `karat_perm::share::get_users(ctx, doc)` |
| `Document.load_from_db` tidak ada | `karat_doc::load::not_found(ctx, doctype, name) -> FrappeError` (`DoesNotExistError` ber-`doctype`, msgprint "X Y not found"); getpage memakai `not_found(ctx, "Page", name)` |
| `Document.check_permission` (insert/save) | `karat_perm::check_permission` nyata; `validate_higher_perm_levels` non-Administrator D-4 (S-DOC-02, M3) |
| `create_new.set_user_and_static_default_values`, `defaults.get_global_default` | User Permission session user (`karat_perm::get_user_permissions`, `user_perm::filter_allowed_docs_for_doctype`, `not_in_user_permission`) |
| `FormMeta.as_dict` `masked_fields` | `karat_http::bridge::masked_fields(ctx, &meta, parenttype)` (child: `Some(doctype induk)`) |
| `FormMeta.load_kanban_column_fields` | `karat_http::bridge::list_values(ctx, "Kanban Board", &["field_name"], {"reference_doctype": dt})`; `None` -> key tidak di-set |
| boot `user` | `karat_desk::boot::user::{get_roles, active_domains, doctype_ptype_map, user_permissions}` membungkus `karat_perm::{get_roles, boot::active_domains, rights::doctype_ptype_map, get_user_permissions}`; `load_user` memakai `karat_perm::boot::build_permissions` |
| `session_default_settings.get_session_default_values` | `karat_perm::user_perm::get_user_default(ctx, key, &ctx.user, &defaults)` |
| `user_permission.get_current_user_permissions` | `karat_desk::misc::user_permission` (method baru) |

- **Perubahan kontrak terkunci bagian 6**: `PermBridge::masked_fields` (metode wajib, tanpa implementasi bawaan)
  ditambahkan karena `karat-meta` (`get_meta_bundle`) tidak boleh bergantung pada `karat-perm` (M2-D7) sedangkan
  `FormMeta.as_dict` upstream menghitung `get_masked_fields` per session user. Implementasi: `karat_perm::Bridge`.
- Pemasangan: `karat-cli` `reg.perm_bridge(Arc::new(karat_perm::Bridge))`. Uji di luar pipeline yang membangun form
  meta (`get_form_meta`, `get_meta_bundle`, boot) wajib memasang jembatan:
  `ctx.ext.insert(Arc::new(karat_perm::Bridge) as Arc<dyn karat_http::PermBridge>)` (karat-meta memakai
  dev-dependency `karat-perm`; siklus dev-dependency diizinkan Cargo). Router uji seperti `karat serve` memanggil
  `reg.perm_bridge(..)` juga.
- Uji: unit `karat-doc` `defaults::tests` (User Permission default), `karat-desk` `form::load::tests`
  (`restore_masked`), `karat-http` `bridge::tests::masked_fields_lewat_jembatan`; DB `karat-desk --test boot_db`,
  `--test pool_db`, `karat-meta --test meta_db/cache_redis/meta_cache_added` (`KARAT_TEST_SITES`). Skenario
  `scenarios/read/perm/` (29 file; 2 di antaranya milestone M5 karena docinfo Comment S-DOC-10 dan child virtual User
  S-DOC-01) dan `scenarios/read/meta/getdoctype_user_*` (3 file).

## 16. Router `/api`, REST v1/v2, `frappe.client` baca (tahap S11, FR-API-1..5, M2-D9, M2-D11, M2-D20)

```rust
// karat_http::api::route (werkzeug 3.1.9 routing/rules.py + matcher.py, api/v1.py dan api/v2.py:url_rules)
pub enum Matched { Hit { endpoint: Endpoint, args: Vec<(&'static str, String)> }, MethodNotAllowed(Vec<&'static str>), NotFound }
pub fn match_api(path: &str, method: &str) -> Matched;          // path sudah ter-percent-decode (RequestHead.path)
// karat_http::api
pub struct Dispatcher;                                          // MethodCaller atas registry, dipasang pipeline di ctx.ext
pub async fn rpc_v2(ctx: &mut Ctx, method: &str) -> MethodResult;   // api/v2.py:handle_rpc_call untuk path lengkap
// karat_http::registry
pub enum ParamType { .., Union(&'static [Atom]) }               // pydantic smart union lax; teks "a | b"
pub enum Atom { Str, Int, Bool, None, List, ListOf(&'static [Atom]), DictStrAny }
impl MethodSpec {
    pub fn call_bind(&self, args: Vec<Json>, kwargs: &Map<String, Json>) -> Result<Args, FrappeError>; // frappe.call
    pub fn type_error(&self, p: &Param, value_type: &str) -> FrappeError;  // raise_type_error dengan nama tipe bebas
    pub fn param(&self, name: &str) -> Option<&Param>;
}
pub enum RegistryError { .., MissingApiEndpoint(Endpoint) }      // endpoint baca tanpa handler = kesalahan komposisi
// karat_http::werkzeug
pub fn method_not_allowed(valid_methods: &[&str]) -> Response;  // 405 HTML + Allow (DEV-18)
// karat_desk::client (frappe/client.py)
pub const GET_LIST_PARAMS: [Param; 12]; pub fn get_list_spec() -> MethodSpec;
pub async fn get_list_impl(ctx, &Args) -> FrappeResult<Json>;
pub async fn frappe_get_list(ctx, doctype, kwargs: Map) -> FrappeResult<QueryOutput>; // frappe.get_list ber-permission (PermEnv)
pub fn get_safe_filters(&Json) -> Json; pub fn frappe_dict_type_error(err, parsed: &[&str], kwargs) -> FrappeError;
// karat_desk::rest
pub enum DocTarget { Single, Name(Json), Filters(Json) }
pub async fn get_doc(ctx, doctype, DocTarget) -> FrappeResult<Loaded>;   // get_controller (ImportError) + load_from_db
pub fn not_found(doctype, name: &Json) -> FrappeError; pub fn sbool(&Json) -> Json;
pub fn is_whitelisted_doc_method(ctx, &Loaded, method) -> FrappeResult<()>;  // Document.is_whitelisted (S-HTTP-17)
rest::expand::attach_expanded_links(ctx, doctype, docs: &mut Json, fields: &[Json]);
rest::v1::execute_doc_method(ctx, doctype, name, Option<String>);
// karat_doc::copy
pub fn copy_doc(&Document) -> Document; pub async fn get_doc_by_filters(ctx, doctype, &Json) -> FrappeResult<Option<Loaded>>;
```

- Pipeline: `pipeline.rs:api_handle` memakai `match_api`: `NotFound` -> `DoesNotExistError` tanpa pesan, `MethodNotAllowed`
  -> `werkzeug::method_not_allowed` (cookie dan `Cache-Control` tetap dari `process_response`). `V1Rpc` = jalur M1
  (`handler.handle`), `V2Rpc` = `rpc_v2`, `V2Ping`/`V2Login` statis; endpoint lain lewat `Registry::api_handler`.
  Tanpa handler: rute tulis S-HTTP-16, `run_doc_method` S-HTTP-17, mcp S-HTTP-19, upload_file S-HTTP-20, sisanya
  `RegistryError::MissingApiEndpoint` (500).
- `handle_exception` kini async: `HTTPException` werkzeug dari endpoint (`FrappeError::http_not_found`) dijawab HTML
  404; error lain dibungkus `bridge::handle_does_not_exist_error` (PermBridge didaftarkan S9). v2
  `_link_error_with_message_log` menautkan pesan pertama dengan `exc_id` sama, termasuk `None == None`.
- Pemanggilan internal Python yang melewati wrapper validasi memakai `karat_http::call_method(ctx,
  "frappe.client.get_list", vec![doctype], kwargs)` (validasi tipe dulu, lalu `got multiple values`). Nilai dari
  `frappe.parse_json` yang berupa dict bernama tipe `frappe.types.frappedict._dict` di pesan pydantic
  (`frappe_dict_type_error`).
- Handler REST terdaftar di `karat_desk::rest::{v1,v2}::register`: v1 `V1List`, `V1Read`, `V1DocMethod`; v2 `V2List`,
  `V2Read`, `V2Copy`, `V2Meta`, `V2Count`, `V2DoctypeRpc`, `V2Logout`, `V2DocMethod`, `V2Discovery*`.
- `frappe.client.get_list`, `/api/resource`, `attach_expanded_links` memakai `karat_perm::PermEnv`; v2 list memakai
  `karat_db::query::get_query` mode `Qb` + `Access::Perm` lalu `exec::run`. `frappe.client.get`/REST read:
  `karat_perm::check_permission(read)` lalu `apply_fieldlevel_read_permissions`.
- Uji: `cargo test -p karat-http --lib api::` (router), `registry` (union, `call_bind`), `--test router`;
  `cargo test -p karat-desk --lib client rest`; `cargo test -p karat-doc --lib copy`. Skenario `read/rest_v1` (10),
  `read/rest_v2` (12), `read/client` (8), `read/paging` (4), `read/guest` (5), `read/meta/v2_*` (2) terhadap Karat
  pribadi `KARAT_DB=karat_m2s11` port 18111.

## Uji dan lingkungan

- DB pribadi tahap: `KARAT_DB=karat_m2sNN KARAT_SITES_DIR=var/sites-karat_m2sNN scripts/karat-env.sh`, lalu
  `KARAT_TEST_SITES=$PWD/var/sites-karat_m2sNN cargo test -p <crate>`; `karat serve` di `181NN`.
- CI (S15): tahap `rust` di `scripts/ci.sh` memulihkan DB `karat_citest` (`var/sites-citest`) dari snapshot bila
  oracle jalan, lalu menjalankan `cargo test --workspace` dengan `KARAT_TEST_SITES` dan `KARAT_TEST_REDIS`, jadi
  semua uji integrasi DB (`crates/*/tests/*_db.rs`, `*_oracle.rs` yang butuh DB, `cache_redis.rs`) ikut menentukan
  hasil CI. Tanpa oracle (atau `KARAT_CI_DB_TESTS=0`) uji itu dilewati dengan pesan. Jangan menjalankan uji DB
  bersamaan dengan difftest/property ke DB yang sama: `auth_db` login dan `clear_sessions` mematikan sesi harness.
- Golden S1 (bench console, baca saja; cara menjalankan di kepala tiap skrip): `crates/karat-core/tests/data/
  gen_model_constants.py`, `crates/karat-meta/tests/data/gen_meta_helpers.py` (menjadikan `client_cache.set_value`,
  `cache.set_value`, `cache.hset` no-op), `crates/karat-meta/tests/data/gen_cast_cases.py`. Fixture meta helper
  bergantung DB snapshot: dibangkitkan ulang di S2 untuk snapshot v2 (Custom DocPerm KT Series, lima DocType KT baru);
  bangkitkan ulang setiap kali snapshot berubah.
- Skenario QRY-1: `scenarios/read/valid_columns_special.yaml` (Administrator, milestone M2).
