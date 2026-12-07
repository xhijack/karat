# M1: antarmuka publik siklus request (tahap S1)

Ringkasan antarmuka yang dibuat tahap S1 untuk tahap berikutnya (auth, www, meta, boot, reportview, dokumen,
realtime). Perilaku acuan ada di [lifecycle.md](lifecycle.md) dan [decisions.md](decisions.md); dokumen ini
menjawab "panggil apa, di mana". Detail ada di rustdoc masing-masing modul.

## Komposisi

- Crate fitur mengekspor `pub fn register(reg: &mut karat_http::Registry)`. Crate yang punya route di luar
  siklus Frappe (aset statis, socket.io) juga mengekspor `pub fn routes() -> axum::Router<karat_http::AppState>`.
  Kerangka kosong sudah ada di `karat-auth`, `karat-meta`, `karat-desk` (+`routes`), dan `karat-sdk`. `karat-realtime`
  memakai objek `Realtime` (route + shutdown), lihat "Realtime dan endpoint pendukung Desk".
- `karat-cli` (`crates/karat-cli/src/main.rs:registry`, `extra_routes`) memanggil semuanya, lalu
  `karat_http::app(state, extra_routes)` dan `karat_http::serve(listeners, router, shutdown)`.
- `serve` melayani HTTP/1.1 (dengan upgrade websocket) lewat `hyper` + `TokioTimer`, bukan `axum::serve`, supaya
  `header_read_timeout` aktif (SEC-5). `serve_with(listeners, router, header_read_timeout, shutdown)` untuk uji.
  `AppConfig::timeouts` (`karat_http::Timeouts`: `header_read` 60 detik, `client_body` 60 detik antar potongan
  body, `proxy_read` 120 detik sampai respons) meniru nginx oracle; selisihnya DEV-17.
- `pipeline::handle` menjalankan siklus request di task sendiri (RF2-2): klien yang memutus koneksi tidak
  membatalkan request (`sync_database` tetap commit, seperti WSGI). Handler tidak perlu menangani pembatalan di
  tengah, tetapi pekerjaan setelah respons tetap lewat `SessionLayer::finish`.
- `karat-http` tidak boleh bergantung pada `karat-sdk` atau crate fitur (siklus). Data hooks yang dibutuhkan
  HTTP masuk lewat `Registry` (mis. `override_whitelisted_method`).
- Route dari `routes()` tidak melewati siklus Frappe (tanpa site, sesi, cookie). Pakai `axum::routing::any`
  bila method lain (POST, QUERY) tidak boleh menjadi 405 axum.

`karat serve [--bind ADDR]... [--sites DIR] [--assets DIR] [--apps DIR]`, env `KARAT_BIND` (dipisah koma),
`KARAT_SITES`, `KARAT_ASSETS`, `KARAT_APPS`. Default bind `127.0.0.1:8021` dan `[::1]:8021` (D-10); alamat yang
tidak tersedia di host dilewati dengan peringatan selama minimal satu berhasil.

## `karat_http::Registry` dan method

```rust
fn get_count<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        Ok(Some(json!(3)))            // {"message": 3}; Ok(None) -> tanpa "message"
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new("frappe.desk.reportview.get_count", get_count)
            .methods(&["GET"])          // default GET, POST, PUT, DELETE, QUERY; GET menambah QUERY
            .params(&[
                Param::required("doctype", ParamType::Str),
                Param::optional("filters", ParamType::Any),  // default None
            ]),
            // .kwargs()       fungsi punya **kwargs: semua key form_dict diteruskan
            // .allow_guest()  .xss_safe()  .py_module("frappe.utils.data") untuk pesan error
    );
    reg.alias("logout", "frappe.handler.logout"); // nama di globals() handler.py
}
```

- Urutan dispatch per method (`handler.py:execute_cmd`): override, cek app terpasang (`installed_apps`),
  lookup registry, `is_whitelisted` (Guest vs `allow_guest`, 401 `SessionExpired` bila
  `ctx.response["session_expired"]`), method HTTP (`403 Not permitted`), `MethodSpec::bind` (`get_newargs`
  membuang key asing, `ignore_permissions`, `flags`; validasi tipe pydantic lax -> 417 `FrappeTypeError`; argumen
  wajib hilang -> 500 `TypeError` dengan pesan CPython), lalu handler.
- `Args`: `get`, `str`, `int`, `truthy`, `into_map`. Nilai sudah dikoersi sesuai `ParamType` (`"3"` -> 3 untuk
  `Int`). `ParamType` baru cukup ditambah di `registry.rs:coerce` dan `type_display`.
- Path yang tidak terdaftar: pesan 417/403 oracle ditiru dari source app (`pymodule.rs`); fungsi whitelisted
  upstream yang belum di-port dijawab D-4 501 (`S-HTTP-02`). Mendaftarkan method otomatis mengeluarkannya dari
  jalur stub ini.
- Halaman web (cabang `website.serve.get_response`, GET/HEAD/POST di luar `/api`):
  `reg.web(WebMatch::Exact("/login".into()), handler)`, `WebMatch::Prefix("/desk/".into())`, `WebMatch::Any`
  (renderer umum). `WebHandler = fn(&mut Ctx) -> BoxFuture<Result<axum::response::Response, FrappeError>>`.
  Renderer `WebMatch::Any` wajib (`RegistryError::MissingWebRenderer`; `karat serve` memasang `karat_desk::www`,
  uji memasang renderer uji). Error dari handler web mengikuti `handle_exception` (JSON bila
  `respond_as_json`, selain itu halaman HTML stub `S-HTTP-04`).

## `SessionLayer` (dipasang `karat-auth`)

`reg.session_layer(Arc::new(MyLayer))`, satu per proses dan wajib: `AppState::new` menolak registry tanpa lapisan
sesi (`RegistryError::MissingSessionLayer`). `GuestSession` (S-HTTP-01) dihapus di tahap S9; uji memasang lapisan
uji sendiri (contoh `crates/karat-http/tests/common/mod.rs:TestSession`, `tests/db_pipeline.rs:GuestOnly`).

| Hook | Upstream | Kapan |
| --- | --- | --- |
| `resume(&self, ctx) -> BoxFuture<FrappeResult<()>>` | `auth.py:HTTPRequest.__init__`: request_ip, `LoginManager` (login atau resume), `set_lang`, `validate_csrf_token`, `init_cookies` | setelah `form_dict` jadi, kecuali OPTIONS |
| `validate_auth(&self, ctx)` | `auth.py:validate_auth` (header `Authorization`) | setelah `resume`, semua method |
| `on_error(&self, ctx, &err)` | `handle_exception`: `AuthenticationError` (kelas persis) -> `login_manager.clear_cookies()` | setiap exception non-Werkzeug, sebelum body error dibangun |
| `finish(&self, ctx) -> Option<BoxFuture<'static, ()>>` | `sync_database`: `request.after_response.add(session.update)` | jalur sukses setelah commit/rollback; future dijalankan `karat_http::spawn_after_response(site, user, task)` setelah respons dibangun (task sendiri dengan span NFR-4 `after_response`; bawa `Arc<Site>`/pool sendiri). Task itu dan siklus request terdaftar di `karat_http::tasks`; `serve` menunggunya sebelum kembali (NFR-3, `tasks::DRAIN_TIMEOUT` 30 detik = `graceful_timeout` gunicorn, RF2-4). Pekerjaan latar lain yang harus selesai sebelum proses berhenti memakai `karat_http::tasks::spawn` |

Kontrak untuk login: `resume` mengenali `ctx.request.path == "/api/method/login"` atau
`ctx.form_dict["cmd"] == "login"`, lalu mengisi `ctx.response` (`message`, `home_page`, `full_name`) dan
`ctx.set_user(user, Some(user_type))`. Dispatch tidak mengeksekusi apa pun untuk `cmd == "login"`.
Sesi kedaluwarsa: set `ctx.response["session_expired"] = 1` di `resume` supaya key itu muncul sebelum `message`.
`ctx.user_type == "System User"` menentukan traceback di body error (`is_traceback_allowed`). Objek sesi milik
`karat-auth` disimpan di `ctx.ext` (`RequestExt::insert/get/get_mut`).

## `karat-auth` (tahap S2)

`karat_auth::register` memasang `AuthLayer` dan method `frappe.handler.logout` (alias `logout`, POST,
allow_guest) serta `frappe.auth.get_logged_user`. Setelah `resume`, `ctx` berisi:

| Isi | Upstream |
| --- | --- |
| `ctx.user`, `ctx.user_type` | `frappe.session.user`, `User.user_type` (Guest: `"Website User"`) |
| `ctx.lang` | `frappe.local.lang` setelah `HTTPRequest.set_lang` (`get_user_lang` untuk sesi login, `Accept-Language`/`preferred_language` untuk Guest, `_lang` di form_dict) |
| `ctx.request_ip` | `frappe.local.request_ip` (`X-Forwarded-For` pertama, `Remote-Addr`, peer TCP) |
| `ctx.ext.get::<karat_auth::Session>()` | `frappe.local.session_obj` + `frappe.session`: `sid` mentah, `local_sid` (`frappe.session.sid`), `user`, `data` (`sessiondata`: `user_type`, `csrf_token`, `session_ip`, ...), `update_in_cache` |
| `ctx.ext.get::<karat_auth::LoginManager>()` | `frappe.local.login_manager` (ada bila `LoginManager()` selesai) |

Fungsi untuk tahap www/boot:

- `karat_auth::session(ctx) -> Option<&Session>`: mis. `www/desk.py` membaca `session.data["user_type"]`.
- `karat_auth::csrf_token(ctx) -> Option<String>`: token tanpa membuat baru. Halaman website menulis
  `frappe.csrf_token = "None"` bila None (`base_template_page.py:add_csrf_token`).
- `karat_auth::get_or_create_csrf_token(ctx).await -> FrappeResult<String>`: `sessions.get_csrf_token()` untuk
  `/desk`. Token baru ditulis lewat `Session.update(force=True)`: `UPDATE tabSessions`, `tabUser.last_active`,
  lalu `ctx.db.commit_and_chain()` (ikut meng-commit tulisan request sebelumnya, mis. `last_known_versions`,
  sama seperti upstream), lalu cache. Guest: token dibuat tetapi tidak disimpan.
- `karat_auth::update_session(ctx, force).await -> FrappeResult<bool>`: `session_obj.update(force)`.
- `karat_auth::session::{hash_sid, expiry_period, expiry_in_seconds, system_expiry_seconds}`,
  `karat_auth::login::{init_cookies, clear_cookies}`, `karat_auth::lang::get_language`.

Catatan perilaku: login (pemicu path persis `/api/method/login` atau `form_dict.cmd == "login"`) terjadi
sebelum CSRF dan memakai sesi baru; login gagal tidak mengirim cookie; `AuthenticationError` setelah
`LoginManager` ada menghapus enam cookie sesi; `Session.update` setelah respons di-spawn dari `finish` dengan
koneksi pool sendiri (keputusan ambang diambil saat respons dibangun). Uji DB: `crates/karat-auth/tests/auth_db.rs`
(`KARAT_TEST_SITES`), termasuk handler web uji yang memanggil `get_or_create_csrf_token`.

## Halaman web, aset, dan hooks (tahap S3)

### `karat_sdk::hooks` (D-12)

- `hooks::get_hooks(&installed_apps) -> Result<Arc<Hooks>, HooksError>` = `frappe.get_hooks()`;
  `hooks::app_hooks(app)` = `frappe.get_hooks(app_name=app)`; `hooks::site_hooks(&ctx.site, &mut ctx.db).await`
  memakai `installed_apps` site (error `SiteHooksError` -> `FrappeError` lewat `?`).
- `Hooks::list(hook) -> &[Json]` (default `[]`), `strs(hook)`, `dict(hook)`, `get(hook)`, `as_map()`. Nilai
  sudah digabung seperti upstream: skalar menjadi list, dict digabung per key (mis.
  `hooks.dict("doc_events")["*"]["on_update"]` adalah list).
- App yang terpasang tetapi tidak punya manifest ditolak (`HooksError::UnknownApp`). Menambah app = menulis
  `src/hooks/<app>.rs` lalu bangkitkan ulang fixture (`tests/data/gen_hooks_fixture.py`).
- `karat_sdk::register` mendaftarkan `override_whitelisted_methods` ke `Registry`.

### Lapisan nginx (`karat_http::nginx`, `karat_http::static_files`)

Middleware di luar router (`karat_http::app`): `/assets/**` dari `KARAT_ASSETS` (perilaku nginx oracle),
`/protected/*` 404, rewrite 301 slash akhir/`.html`, file publik `<sites>/<site>/public/<uri>`, lalu route
crate fitur dan siklus Frappe; lima header keamanan nginx ditambahkan ke semua respons. Route dari `routes()`
tetap menerima path `/socket.io`. Crate lain tidak perlu memanggilnya; `static_files::serve` boleh dipakai
ulang untuk file lain yang harus dilayani gaya nginx (mis. `/files` M4).

`X-Forwarded-For` dari klien tidak pernah sampai ke siklus Frappe (temuan review SEC-3): lapisan ini menimpanya
dengan `nginx::remote_addr(peer, headers)` seperti `proxy_set_header X-Forwarded-For $remote_addr` oracle, dan
`/socket.io` mendapat `$proxy_add_x_forwarded_for`. `$remote_addr` = alamat peer TCP; hanya peer `127.0.0.1`
(`set_real_ip_from 127.0.0.1`, `real_ip_recursive off`) yang dipercaya meneruskan alamat terakhir header. Proxy
lain di depan Karat harus terhubung dari `127.0.0.1` dan menambahkan alamat klien di akhir `X-Forwarded-For`.
Pengecualian kolom IP dari `db_check` tetap berlaku (M2-D17).

### `karat_http::ServerPaths`

`ServerPaths::of(ctx) -> Option<Arc<ServerPaths>>` memberi `apps: AppFiles`, `assets`, `sites` untuk handler
yang hanya menerima `Ctx` (pipeline memasukkannya ke `ctx.ext` di setiap request).

### `karat_desk::www`

- `www::register` memasang renderer website `WebMatch::Any` (`website.serve.get_response`): `/login`, `/`
  (Guest), `/website_script.js`, `/desk`, `/desk/*`, redirect `website_redirects`/`route_redirects`; path lain
  D-4 (`S-WWW-01`).
- `www::desk::render(ctx, "desk")` menangani Guest (301) dan Website User (403), lalu memanggil
  `www::desk::session_boot(ctx)` = `karat_desk::boot::sessions_get` (tahap S5, lihat "Boot Desk" di bawah).
  `www::desk::render_with_boot(ctx, page_name, boot)` membuat/membaca token CSRF
  (`karat_auth::get_or_create_csrf_token`, commit), menyusun konteks `desk.py` (hooks `app_include_*`, `sounds`, `desk_theme` dari `boot.desk_theme`), merender
  `www/desk.html`, dan mengisi header `Link`/`X-Page-Name`. Boot diserialisasi `orjson_dumps` apa adanya
  (`BootJson`, tanpa escape `</script>`, www §6.13).
- Render murni tanpa DB (uji): `www::env::build(AppFiles, assets_dir, &installed) -> WwwEnv`,
  `www::desk::{desk_context, render_desk}`, `www::template_context(&RenderVars, &Map)`,
  `WwwEnv::render(name, ctx) -> (html, PreloadAssets)`. Contoh: `crates/karat-desk/tests/www_render.rs`.
- Data website untuk tahap lain: `www::settings::{website_context, get_boot_data, get_apps, get_default_path,
  website_setting, system_setting}`; `www::assets::AssetManifest` (`assets_json` untuk `boot.assets_json`,
  `build_version()`), tersedia lewat `WwwEnv::for_ctx(ctx).await?.manifest`.
- Hasil halaman: `www::Page { status, page_name, mimetype, body, link, location }` -> `into_response()`
  (`build_response`: `X-Page-Name`, `X-From-Cache: False`, `Link` kecuali 404, `Location` lewat `iri_to_uri`).
  `Cache-Control` dan cookie ditambahkan `process_response` (`ctx.response_headers` untuk `public`).

## Boot Desk (tahap S5)

`karat_desk::boot` (FR-DESK-2, [boot.md](boot.md)): port `sessions.py:get` dan `boot.py:get_bootinfo`.

| Fungsi | Upstream |
| --- | --- |
| `boot::sessions_get(ctx) -> FrappeResult<Json>` | `frappe.sessions.get()`: boot segar untuk `ctx.user`, urutan key upstream, `ctx.lang` = `get_user_lang` (`set_user_lang`). Satu-satunya tulisan: `last_known_versions` NULL (gaps C6) di transaksi request, ter-commit oleh pembuatan CSRF |
| `boot::user::{get_roles, build_permissions, load_user, user_info, active_domains, doctype_ptype_map}` | `permissions.py:get_roles`, `utils/user.py:UserPermissions.build_permissions`/`load_user`, `add_user_info`, `domain_settings.py:get_active_domains`, `permission_type.py:get_doctype_ptype_map`. `PermLists` = 17 list `can_*` (isi boot, bukan penegakan permission) |
| `boot::defaults::{get_defaults_for, get_defaults, get_default, listify}` | `defaults.py:get_defaults_for`/`get_defaults`, `frappe.db.get_default` (tanpa cache, M1) |
| `boot::doc::{get_doc_as_dict, singles_dict, cast_valid}` | `get_cached_doc(...).as_dict(no_nulls=True)` lewat `karat_doc::get_doc` + `karat_doc::as_dict` (sejak S9; S-BOOT-21 dihapus), `frappe.db.get_singles_dict` mentah |
| `boot::query::{default_order, single_value, cast_fieldtype, pluck, rows_json}` | urutan default `frappe.get_all` (`_apply_default_order_by`, compat), `frappe.db.get_single_value` |
| `boot::versions::{get_versions, version_map, get_change_log}` | `utils/change_log.py` (`branch` selalu `""`, versi beda D-4: S-BOOT-19) |
| `boot::snapshot::{check_guard, guard_fingerprint, snapshot}` | stub S-BOOT-01..16: rekaman `crates/karat-desk/data/boot-administrator.json` + guard sha256 `data/boot-guard.sql`; rekam ulang dengan `scripts/record-boot.sh` lalu rebuild |

- Stub boot S-BOOT-01..16, 18..20, 22..26 di `docs/stubs.md`. Boot untuk user selain Administrator atau keadaan DB lain dari
  snapshot dijawab D-4 oleh guard.
- Uji DB: `KARAT_TEST_SITES=$PWD/var/sites-<nama> cargo test -p karat-desk --test boot_db` (urutan key boot oracle,
  `user`, C6, guard). Skenario `scenarios/www/desk_boot.yaml`; difftest punya akar `boot`/`shell` dan
  `db_check.columns` ([docs/difftest.md](../difftest.md)).
- `scripts/karat-env.sh` menulis `socketio_port: 9000` (common) dan `developer_mode: 0` (site) seperti config
  oracle, karena boot mengirim kedua key itu hanya bila ada di `frappe.conf`.

## Meta, getdoctype, user settings (tahap S4)

### `karat_core::meta` (tipe)

- `DocMeta { name, attrs, fields, permissions, actions, links, states, extra_attrs, is_large_table }`: meta
  efektif dalam urutan `__dict__` upstream (kolom `tabDocType` ordinal, lima list child, atribut baru Property
  Setter, `is_large_table` `None` untuk special doctype). Accessor: `get`, `get_str`, `truthy`, `istable`,
  `issingle`, `custom`, `module`, `is_submittable`, `get_field` (entri terakhir menang), `has_field`,
  `table_fields(include_computed)`, `table_doctypes`, `valid_columns` (`_valid_columns`), `valid_fields`
  (`_valid_fields`, urutan `Document.as_dict`), `to_json(no_nulls)` (`Meta.as_dict` = `_serialize`).
- `MetaRow { doctype, values }`: satu baris child (DocField, DocPerm, Custom DocPerm, DocType Link/Action/State);
  `get`, `get_str`, `get_int` (cint), `truthy`, `set`, `fieldname`, `fieldtype`, `options`, `is_custom_field`,
  `to_json(no_nulls)`.
- Konstanta `frappe.model`: `TABLE_FIELDS`, `DATA_FIELDTYPES`, `NO_VALUE_FIELDS`, `CHILD_TABLE_FIELDS`,
  `META_DEFAULT_FIELDS`, `DOCTYPE_TABLE_FIELDS`, `SPECIAL_DOCTYPES`; helper `is_table_fieldtype`,
  `is_data_fieldtype`, `value_cint`, `value_truthy`, `serializable` (aturan `SerializableTypes`).

### `karat_meta` (loader dan cache)

| Fungsi | Upstream |
| --- | --- |
| `get_meta(ctx, dt) -> Arc<DocMeta>` | `frappe.get_meta(dt)` (cache per site, key `meta.name`) |
| `get_meta_uncached(ctx, dt)` | `frappe.get_meta(dt, cached=False)` (tetap mengisi cache) |
| `get_form_meta(ctx, dt) -> Arc<FormMeta>` | `frappe.desk.form.meta.get_meta(dt)` (`doctype_form_meta::`, mati di `developer_mode`) |
| `get_meta_bundle(ctx, dt) -> Vec<Json>` | `desk/form/load.py:get_meta_bundle` (FormMeta `as_dict(no_nulls=True)` + child table) |
| `get_parent_dt(ctx, dt)`, `is_table(ctx, dt)` | `model/meta.py:get_parent_dt`, `frappe.is_table` |
| `clear_cache(site, Option<dt>)` | `clear_meta_cache` + form meta (belum ada pemanggil, S-META-01) |
| `user_settings::{get_user_settings, update_user_settings, save, entries}` | `model/utils/user_settings.py` (hash `_user_settings` in-process, S-META-02) |
| `form::masked_fields(ctx, meta)` | `Meta.get_masked_fields` sebagai fieldname (Administrator `[]`) |
| `loader::load_meta`, `sort::sort_fields`, `cast::cast`, `include::{render_include, get_html_format, scrub_html_template}`, `modules::{scrub, module_app, DoctypeDir}`, `schema::{table_exists, table_columns, estimate_count}` | bagian `Meta.process`, `utils/data.py:cast`, `model/utils:render_include`, `modules/utils.py` |

- Semua query lewat transaksi request `ctx.db` (meta yang dimuat di GET ikut di-rollback, tidak ada tulisan).
  SQL dengan nama tabel dinamis memakai `karat_db::qb::select(&mut ctx.db, &stmt)` (sea-query, D-6).
- `FormMeta` butuh `ServerPaths` di `ctx.ext` (pipeline mengisinya) untuk source app `KARAT_APPS`; di luar
  pipeline (uji) masukkan `Arc<ServerPaths>` sendiri (contoh `crates/karat-meta/tests/meta_db.rs`).
- `FormMeta::to_json(no_nulls, &masked_fields)` dan `FormMeta::from_parts` (uji tanpa DB,
  `tests/serialize_oracle.rs`). Aset: `Asset::{Str, Null, Bool, Json}` dalam urutan set.
- Untuk boot: `karat_meta::get_meta_bundle(ctx, "Page").await?` memberi meta Page (`__js` dari `page.js`) dan
  child Has Role persis oracle; masukkan ke `boot.docs`.
- Untuk reportview/dokumen: `get_meta(ctx, dt)` lalu `meta.valid_fields()`/`get_field()`/`table_doctypes()`.
  `save_user_settings` reportview memakai `karat_meta::user_settings::update_user_settings(ctx, dt, &json)`.
- Error: `MetaError` -> `FrappeError` lewat `?` (DocType tidak ada -> 404 `DoesNotExistError` dengan
  `_server_messages` `DocType X not found`; cabang belum di-port -> D-4).

### Method (`karat-desk`)

`frappe.desk.form.load.getdoctype` (`form_load.rs`, `with_parent: int | bool = False` lewat
`Param::with_default(.., ParamType::IntOrBool)`), `frappe.desk.listview.get_list_settings` (`listview.rs`,
serializer umum `karat_doc::as_dict` sejak S8), `frappe.model.utils.user_settings.get/save` (`user_settings.rs`).

Registry (`karat-http`): `ParamType::IntOrBool` (pydantic `int | bool` lax, dicek ke oracle),
`ParamType::StrOrListOfDict` (`str | list[dict[str, Any]]`, tahap S9), `ParamType::StrOrInt` (`str | int` lax:
float bulat di dalam int64 dan bool menjadi int, `getdoc` `name`, DOC-10), dan `Param::with_default` (default bukan
`None`: `None` ditolak, pesan tanpa `| None`).

Uji: `crates/karat-meta/tests/meta_db.rs` (`KARAT_TEST_SITES`, bundle KT Simple/Page/KT Parent/DocShare/User
Type/Web Page byte demi byte dengan fixture oracle, kustomisasi dalam transaksi yang di-rollback),
`tests/serialize_oracle.rs` (tanpa DB). Skenario: `scenarios/read/{getdoctype,getdoctype_variants,
get_list_settings,user_settings,meta_guest}.yaml`.

## Mesin query dan reportview (tahap S7)

### `karat_db::query` (FR-DB-1, FR-DB-3, FR-DB-5)

Port `database/query.py:Engine.get_query` (SELECT satu tabel) dan `model/qb_query.py:DatabaseQuery.execute`,
SQL dibangun sea-query (D-6), nilai selalu bind, kolom dicocokkan ke meta (FR-DB-4). Tidak bergantung pada
`karat-meta`: pemanggil memuat `DocMeta` dan kolom tabel sendiri.

| API | Upstream |
| --- | --- |
| `get_query(&GetQuery) -> QueryResult<SelectQuery>` | `frappe.qb.get_query(...)`. `GetQuery { doctype, meta, fields, filters, or_filters, order_by, group_by, limit, offset, distinct, access, mode, parent_doctype }`: `order_by: None` = `DefaultOrderBy` (urutan meta), nilai falsy = tanpa ORDER BY; `limit`/`offset` sudah `cint`; `parent_doctype` truthy untuk child table dengan permission: D-4 (S-QUERY-01) |
| `QueryMode::{Compat, Qb}` | `db_query_compat` (gaps C10): Compat = reportview, `get_list`, `get_all` (tanpa arah = ASC, IFNULL, `None` untuk in = `("",)`); Qb = `frappe.qb.get_query` biasa (tanpa arah = DESC) |
| `Access::{Ignore, User(&str)}` | `ignore_permissions` / `user`. `User("Administrator")` = bypass S-QUERY-01 (field diizinkan dari meta); user lain D-4 |
| `SelectQuery::{build, select_column, count_statement, selects_own_name}` | teks SQL + bind, `query.select(_comments)`, `frappe.qb.from_(q).select(Count("*"))` (`SELECT COUNT(*) FROM (...) AS sq0`), `query._selects_own_name` |
| `DatabaseQuery { doctype, meta, columns, session_user }.execute(&mut tx, &ExecuteArgs)` / `.get_query(&args)` | `DatabaseQuery(doctype).execute(**kwargs)` / `run=0`: tukar fields/filters, argumen lama `start`/`page_length`/`limit_start`/`limit_page_length`, `with_comment_count` (`_comments` -> `_comment_count` di akhir baris), `ignore_ddl`. `columns` = `karat_meta::schema::table_columns` (kosong = tabel tidak ada) |
| `ExecuteArgs::from_kwargs(map)` / `ExecuteArgs::new().set(k, v)` | binding `**kwargs`: key asing -> `TypeError: DatabaseQuery.execute() got an unexpected keyword argument 'x'` |
| `run_list(&mut tx, doctype, meta, columns, args)` | `frappe.get_all` (`ignore_permissions`, `limit_page_length=0`) |
| `permitted_fields(meta, doctype)` | `frappe.model.get_permitted_fields(..., permission_type="read", ignore_virtual=True)` untuk Administrator |
| `QueryError` -> `FrappeError` lewat `?` | `Throw` = `frappe.throw` (dengan `title`), `Raise` = exception Python tanpa msgprint (`ValueError`, `KeyError`, `TypeError`), `Unsupported` = D-4, `UnknownColumn` = kolom di luar meta pada jalur `Ignore` (500) |
| `DbError::is_statement_timeout()` | `frappe.db.is_statement_timeout` (MariaDB 1969) |

Contoh `frappe.get_all` dari crate lain:

```rust
let meta = karat_meta::get_meta(ctx, "User").await?;
let cols = karat_meta::schema::table_columns(ctx, "User").await?;
let args = ExecuteArgs::new()
    .set("filters", json!({"name": ["in", ["Administrator"]]}))
    .set("fields", json!(["name", "full_name"]));
let rows = karat_db::query::run_list(&mut ctx.db, "User", &meta, &cols, args).await?;
```

Uji: unit test parser field, filter, ORDER BY, dan SQL hasil di `crates/karat-db/src/query/*.rs`; DB nyata
`KARAT_TEST_SITES=$PWD/var/sites-<nama> cargo test -p karat-db --test query_db`.

### Method `frappe.desk.reportview.*` (`karat-desk::reportview`, FR-DESK-4)

`get` (`compress` + `user_info`), `get_list` (tanpa `compress`), `get_count` (`SET STATEMENT
max_statement_time=1 FOR` bila `limit > 0`, timeout 1969 -> body tanpa `message`, `Cache-Control` private bila
hitungan = `limit` atau timeout). Ketiganya method default (`GET POST PUT DELETE QUERY`), tanpa parameter
(membaca `ctx.form_dict` seperti `get_form_params`). `_save_user_settings` hanya mengisi cache `_user_settings`
lewat `karat_meta::user_settings::get_user_settings` (cabang lain selalu gagal diam-diam di upstream). Stub
S-QUERY-01..03, deviasi DEV-12. Skenario `scenarios/read/reportview_{get,filters,options,errors}.yaml`,
`read/get_list`, `read/get_count`, `desk/list_view`.

## Realtime dan endpoint pendukung Desk (tahap S6)

### `karat-realtime` (D12 SPEC, [misc-realtime.md](misc-realtime.md) §2.5-2.7, §5.1)

| API | Upstream |
| --- | --- |
| `Realtime::new(RealtimeConfig) -> Result<Realtime, RealtimeError>` | `realtime/index.js` (socket.io 4.8.4): engine.io v4 polling + websocket di `/socket.io`, `pingInterval` 25000, `pingTimeout` 20000, `maxPayload` 1000000, `connectTimeout` 45000 (`RealtimeConfig::default()`); namespace dinamis `/{site}` dengan middleware, namespace root `/` diterima tanpa middleware |
| `Realtime::routes() -> Router<AppState>` | route `/socket.io`, `/socket.io/`, `/socket.io/{*rest}` (di luar siklus Frappe: tanpa transaksi, CSRF, cookie, 404 site). Site handshake = resolusi HTTP (`X-Frappe-Site-Name` lalu Host), ditempel di `http::Extensions` request handshake |
| `Realtime::close()` | shutdown NFR-3: menutup semua socket sebelum server HTTP berhenti (`karat-cli` memanggilnya setelah sinyal) |
| `Realtime::io() -> &SocketIo` | pegangan socketioxide untuk M4 (`io.of("/<site>").to(room).emit(...)`) |
| `auth::{validate_namespace, validate_origin, read_credentials, get_hostname, cookie_value}`, `ConnectReject`, `Credential` | `realtime/middlewares/authenticate.js:authenticate_with_frappe` (teks penolakan persis), `realtime/utils.js:get_hostname`, `frappe/realtime/auth.py:_validate_origin` (Origin hanya bila ada, DEV-13) |
| `Identity { site, user, user_type }` (extension socket) | `socket.user`, `socket.user_type`; diisi request sintetis `GET /api/method/frappe.realtime.get_user_info` (Cookie `sid` atau `Authorization`) lewat `AppState.session` (`resume`, `validate_auth`, rollback, `finish`), tanpa loopback HTTP. Sid tak dikenal = Guest |

Setelah CONNECT socket bergabung ke `user:<user>`, `website`, dan `all` (System User), seperti
`realtime/handlers.js:frappe_handlers`. Event client diabaikan dan server tidak emit (S-RT-01). Komposisi di
`karat-cli` (`main.rs:serve`): `Realtime::new` -> `extra_routes(&realtime)` -> shutdown menunggu sinyal lalu
`realtime.close()`. Uji: `crates/karat-realtime/tests/socketio.rs` (tanpa DB: handshake, CONNECT, penolakan, room,
event, websocket lewat TCP), `tests/socketio_db.rs` (`KARAT_TEST_SITES`, sesi `karat-auth` nyata), Playwright
`e2e/tests/desk-realtime.spec.ts` (project `desk`).

### `karat_desk::misc` (FR-DESK-1, misc-realtime.md §2.1-2.3)

| Method | Upstream | Catatan |
| --- | --- | --- |
| `session_defaults::METHOD` | `session_default_settings.py:get_session_default_values` | `message` string `json.dumps` Python (`py_json_dumps`); baris `Session Default` hanya untuk Administrator `en` (S-MISC-01) |
| `desk_page::METHOD` (`allow_guest`, `name: str`) | `desk/desk_page.py:getpage`/`get`, `page.py:is_permitted`/`load_assets`/`as_dict`/`get_island_name`, `custom_role.py:get_custom_allowed_roles` | body `docs` lewat `ctx.set_response("docs", ...)` dan `Ok(None)`; tidak diizinkan: `ctx.response["403"] = 1` + `PermissionError`; Jinja `desktop` dari rekaman ber-guard (S-MISC-02, `scripts/record-page-desktop.sh`), cabang lain S-MISC-03 |
| `notification_log::METHOD` (`limit: int = 20`, `read: int \| None`) | `notification_log.py:get_notification_logs`, `utils/__init__.py:add_user_info` | `frappe.get_list` lewat `karat_db::query::DatabaseQuery` (`*` = `permitted_fields`, DEV-14), `user_info` selalu objek |
| `route_history::METHOD` (`routes: str \| list[dict[str, Any]]`, tahap S9) | `desk/doctype/route_history/route_history.py:deferred_insert`, `utils/data.py:parse_json` | respons `{}`; `karat_desk::deferred_insert::{deferred_insert, queued}` = `frappe/deferred_insert.py` (antrean in-process per site, tanpa `save_to_db`, S-MISC-04) |

Uji: `crates/karat-desk/tests/misc_db.rs` (`KARAT_TEST_SITES`, log dan Session Default dalam transaksi yang
di-rollback). Skenario `read/{getpage_variants,misc_guest,notification_logs_variants,session_default_values_variants}`,
`desk/route_history`, dan `read/getpage_guest_not_found` (M2).

## Dokumen: `getdoc` dan `savedocs` (tahap S8)

### `karat-doc` (FR-DOC-1/3/6/7/9/10, [document.md](document.md))

Dokumen dinamis = `karat_core::Document`: `fields` meniru `Document.__dict__` (valid column dalam urutan sisip,
nilai klien apa adanya lewat `pyval::from_json`: int, float, str, `Value::Json(Bool)` untuk bool, list/dict
JSON; plus key privat `__islocal`, `__unsaved`, `__onload`, `localname`, `__temporary_name`), `children` per
fieldname Table.

| API | Upstream |
| --- | --- |
| `serialize::get_valid_dict(&doc, &meta, ValidDict { sanitize, convert_dates_to_str, ignore_nulls, ignore_virtual })` | `Document.get_valid_dict`: urutan `meta.valid_fields()`, koersi Check/Int/Float/Currency/Percent/Read Only/tanggal kosong/unique, `not_nullable` |
| `as_dict(&doc, &Metas, AsDict { no_nulls })` | `Document.as_dict` (`__json__` = `no_nulls=True` untuk `getdoc`; `savedocs` memakai null): valid dict, `doctype`, child table, `_user_tags`/`__islocal`/`__onload`/`_liked_by`/`__run_link_triggers`/`__unsaved` bila truthy |
| `Metas::load(ctx, dt)` | `frappe.get_meta(dt)` + meta setiap child table (`meta_of(dt)`) |
| `get_doc(ctx, dt, name, for_update) -> Option<Loaded { doc, metas }>` | `frappe.get_doc(dt, name)` / `load_from_db`: `SELECT *` (+ `FOR UPDATE`), Single dari `tabSingles` (teks, `_fix_numeric_types`, template `new_doc` bila kosong), child `ORDER BY idx` |
| `DocState::{from_dict, from_values, new_doc}` | `frappe.get_doc(dict)` (`init_from_dict` tanpa `RESERVED_KEYWORDS`, `init_child_tables`, `init_valid_columns`) dan `frappe.new_doc(dt)`. Atribut non-`__dict__`: `action` (`_action`), `doc_before_save`, `original_modified`, flag `ignore_*`, `name_set`, `in_insert` |
| `save::{save, insert}(ctx, &mut DocState)` | `Document._save` / `Document.insert` langkah demi langkah: `_set_defaults`, `set_user_and_timestamp` (`ctx.now()` 6 digit mikrodetik), `check_if_latest` (`FOR UPDATE`, `TimestampMismatchError`), `_validate_links` (kanonisasi nama), `set_new_name`, `_validate`, `db_insert`/`db_update` (sea-query), `save_version` |
| `naming::{set_new_name, make_hash, hash_name, timestamp_prefix, random_string, validate_name}` | `model/naming.py` (`make_autoname("hash")` = 3 karakter waktu + 7 acak base32hex) |
| `validate::{validate_mandatory, validate_selects, validate_length, validate_set_only_once, sanitize_content, get_datetime, strip_html, has_html_tags, ...}` | `Document._validate` dan pembantunya; D-8 di `sanitize_content` |
| `version::{get_diff, diff_docs, save_version}` | `version.py:get_diff` (semantik `!=` Python, nilai truthy di-`get_formatted`), `Version.set_diff` (`as_json_compact`), `set_impersonator` |
| `format::{FormatSettings::load, fmt_money, format_date, format_value, get_formatted, NumberFormat}` | `utils/formatters.py:format_value`, `utils/data.py:fmt_money`/`format_date`, `locale.py:get_number_format`, `meta.py:get_field_precision` |
| `num::{flt, flt_prec, cint, rounded, rounded_checked, RoundingMethod, py_round}` | `utils/data.py:flt`/`cint`/`rounded` (tiga metode pembulatan). `rounded_checked` = None bila upstream melempar (`math.floor` pada nilai tak hingga/NaN untuk Banker's dan legacy); `flt_prec` lalu memberi 0.0 seperti `flt` |
| `defaults::{get_defaults_for, get_defaults, get_default, get_global_default, new_doc_template, now_str}` | `defaults.py`, `frappe.db.get_default`, `model/create_new.py`, `utils/data.py:now` |
| `controller::is_plain(meta, Use)`, `guard::check_save` | controller kosong (S-DOC-01) dan pagar fail-closed efek samping simpan (S-DOC-08) |

Stub S-DOC-01..11. Uji: unit test per modul (naming, flt/cint/rounded, `fmt_money`, `get_diff` dengan nilai
Version oracle, koersi `get_valid_dict`), DB nyata `KARAT_TEST_SITES=$PWD/var/sites-<nama> cargo test -p
karat-doc --test doc_db` (di-rollback).

### Method (`karat-desk::form`, FR-DESK-3)

| Method | Upstream | Catatan |
| --- | --- | --- |
| `frappe.desk.form.load.getdoc` (`doctype: str`, `name: str \| int`) | `desk/form/load.py:getdoc`, `run_onload`, `set_link_titles` | tidak ada -> `{"message": []}`; respons `docs` (`as_dict(no_nulls=True)`), `docinfo`, `_link_titles` |
| `frappe.desk.form.save.savedocs` (POST/PUT, `doc: str`, `action: str`) | `desk/form/save.py:savedocs`, `set_local_name`, `send_updated_docs` | hanya `Save`; respons `docs` (`as_dict()` + `localname`), `docinfo` sesudah simpan, `_server_messages` "Saved" |
| `form::docinfo::get_docinfo(ctx, &doc, &meta)` | `load.py:get_docinfo`, `add_comments`, `get_attachments`, `get_versions`, `get_assignments`, `share._get_users`, `get_milestones`, `is_document_followed`, `get_tags`, `get_document_email`, `update_user_info` | 23 key, query nyata; Comment/Communication/hook berisi -> D-4 (S-DOC-10) |
| `form::load::{run_onload, push_doc, check_read}` | `run_onload`, `frappe.response.docs.append`, bypass permission (S-DOC-02) | |

`get_list_settings` kini memakai `karat_doc::as_dict` (S-DESK-01 dihapus). Skenario `desk/savedocs`,
`desk/savedocs_values`, `desk/savedocs_errors`, `desk/form_new`, `read/getdoc`, `read/getdoc_variants`.

## `karat_core::Ctx`

Pengganti `frappe.local`, dibuat pipeline per request.

| Field / method | Isi |
| --- | --- |
| `site: Arc<Site>` | nama, config, pool, `ext` (state per site) |
| `request: RequestHead` | `method` (huruf besar, termasuk `QUERY`), `path` terdekode, `query` mentah, `headers`, `scheme`, `remote_addr`; `header(name)`, `cookie(name)`, `is_ajax()`, `netloc()` |
| `form_dict: serde_json::Map` | `make_form_dict` persis (JSON eksklusif; query lalu form, form menang, nilai pertama; `_` dibuang). `/api/method/x` menambah `cmd` |
| `user`, `user_type`, `set_user`, `is_guest`, `is_system_user` | sesi; default `Guest` |
| `lang` | `conf.lang or "en"` |
| `db: Tx` | transaksi request (lihat bawah) |
| `now() -> FrappeResult<PrimitiveDateTime>` | `frappe.utils.now_datetime()`: naive di zona System Settings `time_zone` (default `Asia/Kolkata`), presisi mikrodetik (D-2) |
| `clock: Arc<dyn Clock>` | satu-satunya sumber waktu; `clock.now_utc()` untuk UTC (mis. tanggal cookie) |
| `system_settings: Arc<SingleDoc>` | System Settings (cache per site): `get_str`, `get_int` (cint), `truthy`, `time_zone()` |
| `msgprint(MsgPrint)`, `throw(exc, msg)`, `throw_with(MsgPrint)`, `not_implemented(fitur)`, `permission_error()` | `frappe.msgprint`/`frappe.throw`/D-4. Pakai `return Err(ctx.throw(ExcType::X, "..."))` |
| `clear_messages()`, `clear_last_message()` | `frappe.clear_messages`, `clear_last_message` |
| `response: Map`, `set_response(k, v)` | `frappe.response`. Dimulai `{"docs": []}`; mengisi `docs` menaruhnya di posisi pertama, `docs` kosong dibuang |
| `http_status_code: Option<u16>` | status sukses selain 200 |
| `response_headers: HeaderMap` | menimpa header respons, termasuk `Cache-Control` default (mis. `@http_cache`) |
| `flags: RequestFlags` | `commit`, `disable_traceback` (CSRF), `mute_messages`, `error_message`, `read_only` |
| `cookies: CookieManager` | `set_cookie(&request, key, value, SetCookie { expires, max_age, secure, httponly, deduplicate })`, `delete_cookie(key)`. Di-flush di `process_response`, juga pada respons error, kecuali `Cache-Control` memuat `public` |
| `error_log`, `debug_log`, `message_log` | `exc`, `_debug_messages`, `_server_messages` |
| `ext: RequestExt` | state per request bertipe milik crate lain |

## Transaksi: `karat_core::Tx` + `karat_db`

- Query di jalur request: `karat_db::sql(&mut ctx.db, "select ... where name = ?", &[Value::from(x)])` dan
  `karat_db::execute(...)`. Transaksi dibuka lazy pada query pertama; setiap statement dihitung untuk span NFR-4
  dan statement >= 200 ms dicatat (`karat_core::tx::log_slow_query`, WARN `query lambat`).
- Span NFR-4 (DOC-8): `karat_http::app` membuka span `request` (method, path, site, user, queries, status,
  duration_ms) dan memasang `karat_db::QueryCounter` sebagai task-local. Semua helper query (`sql`, `execute`,
  `sql_conn`, `execute_conn`) menambah penghitung yang aktif, jadi query di luar transaksi request (cache dingin
  `get_detached`) ikut terhitung. `site` diisi lapisan nginx untuk setiap request (juga `/assets`, file publik,
  `/socket.io`), `user` oleh pipeline setelah autentikasi; request yang dijawab sebelum siklus Frappe tidak punya
  `user` (nginx dan Node oracle tidak mengautentikasi di sana). Pekerjaan yang dipindah ke task lain memasang ulang
  penghitung (`QueryCounter::current()` lalu `scope`). Pekerjaan setelah respons memakai span `after_response`
  (`karat_http::spawn_after_response`), CONNECT Socket.IO span `socketio_connect` (site, user, queries,
  duration_ms), karena keduanya berjalan di luar span request.
- Akhir request (D-13, `app.py:sync_database`): commit bila method POST/PUT/DELETE/PATCH atau `ctx.flags.commit`,
  selain itu rollback; error selalu rollback.
- Commit di tengah request (G8: CSRF di `/desk`, `Session.update`): `ctx.db.commit_and_chain().await?`.
  `rollback_and_chain()` juga ada. Query berikutnya membuka transaksi baru.
- Di luar transaksi request (setelah respons): `karat_db::sql_conn(&mut conn, ...)`/`execute_conn` dengan
  `site.pool.acquire()` atau transaksi sendiri (tetap dihitung dan dicatat bila lambat). **Satu request memegang paling banyak satu koneksi pool** (RF2-1): selama transaksi
  request terbuka, jangan mengambil koneksi kedua (`acquire`, `begin`, `Tx::new`), karena request yang berjalan
  bersamaan saling menunggu sampai pool habis (pool `DEFAULT_MAX_CONNECTIONS` = 16 per site, `ACQUIRE_TIMEOUT`
  30 detik; `AppConfig::db_max_connections`).
- `karat_db::singles::get(&ctx.site, &mut ctx.db, "System Settings")` (cache per site; cache dingin dibaca lewat
  transaksi request seperti `frappe.db.get_singles_dict`), `get_detached(&site, doctype)` hanya untuk pemanggil
  tanpa transaksi request (sebelum `Ctx` dibuat, setelah transaksi ditutup, realtime), `invalidate` (wajib dipanggil
  setelah menyimpan Single), `prime` (uji). `karat_db::globals::installed_apps(&ctx.site, &mut ctx.db)`,
  `get_global(&mut ctx.db, key)`.
- `DbError` -> `FrappeError` lewat `From` (dicatat): deadlock 1213/1020 -> `QueryDeadlockError`, lock wait timeout
  1205 -> `QueryTimeoutError` (pesan `(errno, 'pesan')`, `FrappeError::from_db_error`, juga untuk `sqlx::Error`
  langsung), float tak hingga -> `MySQLdb.ProgrammingError`, error server lain -> kelas MySQLdb
  (`ExcType::from_mysql_errno`, M2 S5/M2-D8; stub S-HTTP-16 lama ditutup), kegagalan koneksi/IO -> 500 `Exception`.

## Error: `karat_core::{ExcType, FrappeError}`

- `ExcType` memuat semua kelas `frappe/exceptions.py` (induk dan `http_status_code` persis, status diwarisi) plus
  builtin yang terlihat dari luar (`TypeError`, `AttributeError`, `KeyError`, `ValueError`, `Exception`),
  `JSONDecodeError` (`json.decoder`) dan `OrjsonJSONDecodeError` (`orjson`, `exc_type` juga `JSONDecodeError`;
  macro menerima `Varian as "NamaPython"`), dan `NotImplementedError` 501 (D-4). `name()` = `exc_type`,
  `qualified_name()` = awal baris `exception`.
- `FrappeError::new(exc, msg)` = `raise exc(msg)` tanpa `_server_messages`; `FrappeError::throw(exc, msg)` =
  `frappe.throw` tanpa akses `Ctx` (pesan dimasukkan saat ditangani); `FrappeError::not_implemented(fitur)`;
  `FrappeError::internal(err)` (500). `?` pada `sqlx::Error` dan `DbError` menghasilkan 500.
- Body error v1 (`report_error`): `exception` (hanya System User, `allow_error_traceback`, bukan
  `disable_traceback`, status != 404), `exc_type`, `exc` (DEV-1: berisi baris exception), `_server_messages`.
  v2 (`/api/v2`): `{"errors":[{type, exception?, message...}]}`.
- JSON vs HTML: `respond_as_json = (Accept ada dan (XHR atau "application/json" di Accept)) atau (path /api/ dan
  Accept tidak diawali "text")`.

## Pesan: `karat_core::messages`

`MsgPrint::new("Saved").indicator("green").alert()`, `.title(..)`, `.as_table()`, `.as_list()`, `.raise(exc)`,
`.primary_action(json)`, `.minimizable()`, `.wide()`, `.allow_dangerous_html()`. Urutan key entri
`message_log`: `message`, `as_table`/`as_list`, `title`, `indicator`, `is_minimizable`, `alert`,
`raise_exception`, `__frappe_exc_id`, `primary_action`, `wide`. `server_messages(&log)` membuat string berlapis
dua. `clean_html` versi M1 (`S-HTTP-15`).

## JSON: `karat_core::json` (D-11)

| Fungsi | Untuk |
| --- | --- |
| `orjson_dumps(&Json)` | respons API, boot, `_server_messages` (kompak, urutan sisip, `1e+16`, UTF-8 mentah) |
| `as_json_compact(&Json)` | `tabSessions.sessiondata`, `Version.data` (key terurut, `ensure_ascii`, float `repr`) |
| `as_json(&Json)` | `frappe.as_json` default (indent 1) |
| `py_json_dumps(&Json)` | `user_settings`, `last_known_versions` (`", "`/`": "`, `ensure_ascii`) |
| `orjson_float`, `py_float_repr` | format float tunggal |
| `orjson_loads(&str)`, `parse_json(&Json)` | `orjson.loads` dan `frappe.parse_json` (`utils/data.py`): gagal -> `ExcType::OrjsonJSONDecodeError` (`exc_type` `JSONDecodeError`, baris `orjson.JSONDecodeError: ...`, pesan gaya yyjson, DEV-16). `json.loads` modul Python (pesan DEV-11) ada di `karat_meta::user_settings::json_loads` |

`Value::to_json()` memberi tipe JSON oracle (Datetime `str()`, Time `format_timedelta` dengan quirk `1e-06`,
NaN -> null). Diuji terhadap fixture Python oracle `crates/karat-core/tests/data/json_fixtures.json`
(pembangkit: `gen_json_fixtures.py` di direktori yang sama).

## `karat_core::AppFiles` (D-3)

`state.apps` (root `KARAT_APPS`): `app_path(app, rel)` (= `frappe.get_app_path`), `repo_path`,
`read_to_string(app, rel) -> Result<Option<String>>`, `read`, `exists`, `is_dir`, `list_dir` (urutan
`os.listdir`), `apps()`. Path absolut, `..`,
dan symlink yang keluar dari root ditolak (`AppFilesError::Escape`).

## `AppState` dan uji

- `AppState::new(AppConfig, Registry)` / `with_clock(.., Arc<dyn Clock>)`; field publik lewat `Deref`:
  `sites`, `registry`, `session`, `apps`, `assets`, `clock`, `server_name`.
- Uji router tanpa DB: `crates/karat-http/tests/common/mod.rs` (direktori sites sementara dengan DB yang tidak
  bisa dihubungi, `karat_db::singles::prime`, `globals::prime_installed_apps`, `FixedClock`, `SessionLayer`
  uji). Uji yang butuh DB: `KARAT_TEST_SITES=$PWD/var/sites-<nama>` (lihat `tests/db_pipeline.rs`), jangan
  `karat_dev`.
- Bantuan lain: `karat_core::random::generate_hash(len)` (CSPRNG, untuk sid/CSRF), `cookies::{quote, unquote,
  http_date}`, `pystr::{truthy, cint, cint_str, splitlines}`, `RequestHead::for_test`.
- `karat_core::pystr::{py_float_str, py_int_str}` = `float(str)`/`int(str)` Python, termasuk digit desimal dan spasi
  Unicode (`to_ascii_decimal` = `_PyUnicode_TransformDecimalAndSpaceToASCII`, tabel Unicode 16.0 seperti Python
  3.14 oracle). Dipakai `num::flt`/`cint` dan `pystr::cint_str`.
- Nilai bind `Value::Float` tak hingga/NaN ditolak `karat_db::sql`/`execute` sebelum query dikirim:
  `DbError::NonFiniteFloat` -> 500 `MySQLdb.ProgrammingError: inf can not be used with MySQL`
  (`ExcType::ProgrammingError`, `MySQLdb/converters.py:Float2Str`).
