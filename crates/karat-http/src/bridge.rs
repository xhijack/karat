//! Jembatan antar crate yang dipasang lewat [`crate::Registry`] (M2-D7, pola [`crate::SessionLayer`]).
//!
//! Graf crate M2: `core <- db <- http <- sdk <- meta <- perm <- doc <- desk`; `auth -> perm` boleh, `doc -> auth`
//! tetap. Crate di bawah yang butuh layanan crate di atasnya memanggilnya lewat trait di sini:
//!
//! | Trait | Implementasi (tahap) | Pemakai |
//! | --- | --- | --- |
//! | [`PermBridge`] | `karat-perm` (S8), didaftarkan `karat-cli` (S9) | `karat-http` `handle_exception` (`handle_does_not_exist_error`, S11), `karat-meta` kanban dan `masked_fields` form meta (S9) |
//! | [`AuthEvents`] | `karat-doc/src/activity_log.rs` (S12), didaftarkan `karat-cli` | `karat-auth` (Activity Log login/logout/gagal) |
//! | [`MethodCaller`] | `karat-http` (S11, di atas registry; pipeline menaruh `Arc<dyn MethodCaller>` di `ctx.ext`) | `karat-desk` REST (`frappe.call` ke `frappe.client.get_list`) |
//! | [`RealtimeSink`] | penerbit Redis `karat-realtime` (S12), didaftarkan `karat_realtime::register` lewat [`Registry::realtime_sink`]; tanpa pendaftaran (uji) [`crate::after_commit::DiscardSink`] membuang | `karat-doc` `notify_update`, `delete_bulk`, Comment lampiran; runner after-commit |
//! | `AfterCommitFlush` (`karat-core`) | [`crate::after_commit::CommitFlush`] (badan S12, M4-D10) | `Ctx::flush_after_commit` (S9 `delete_bulk`) |
//!
//! Pipeline memanggil [`install`] di setiap request (setelah `ServerPaths`), sehingga handler yang hanya menerima
//! `Ctx` membaca jembatan dari `ctx.ext` lewat [`perm_bridge`], [`auth_events`], [`method_caller`],
//! [`realtime_sink`]. Uji di luar pipeline memasukkan sendiri: `ctx.ext.insert(Arc::new(X) as Arc<dyn PermBridge>)`.
//!
//! Endpoint REST (`/api/resource`, `/api/v2/...`) didaftarkan crate fitur lewat
//! [`crate::Registry::api_endpoint`] dengan kunci [`Endpoint`] (tabel rule werkzeug ada di router S11).

use crate::registry::{MethodResult, Registry};
use karat_core::after_commit::{AfterCommitFlush, Realtime};
use karat_core::realtime::{PublishMode, RealtimeMsg};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Site};
use serde_json::{Map, Value as Json};
use std::sync::Arc;

/// Layanan permission untuk crate di bawah `karat-perm`.
pub trait PermBridge: Send + Sync + 'static {
    /// `permissions.py:check_doctype_permission(doctype, ptype)`: simpan `message_log`, kosongkan,
    /// `frappe.has_permission(doctype, ptype, throw=True, ignore_share_permissions=True)`. Lolos: `Ok(())` dan
    /// `message_log` dipulihkan. Gagal: `ctx.flags.disable_traceback = true`, `message_log` berisi log izin baru,
    /// `ctx.flags.error_message` diisi, lalu `Err(PermissionError)` tanpa pesan (docs/m2/perm.md 2.11).
    fn check_doctype_permission<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        doctype: &'a str,
        ptype: &'a str,
    ) -> BoxFuture<'a, FrappeResult<()>>;

    /// `frappe.get_list(doctype, fields=fields, filters=filters)` ber-permission sebagai `ctx.user`, urutan
    /// default meta. `Ok(None)`: `frappe.PermissionError` tertangkap (`desk/form/meta.py:load_kanban_column_fields`
    /// lalu tidak mengisi asetnya); efek `message_log` dari `frappe.throw` dibiarkan seperti upstream.
    fn list_values<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        doctype: &'a str,
        fields: &'a [&'a str],
        filters: &'a Json,
    ) -> BoxFuture<'a, FrappeResult<Option<Vec<karat_db::Row>>>>;

    /// `Meta.get_masked_fields(parenttype)` untuk **session user** (`ctx.user`) sebagai daftar fieldname, urutan
    /// meta: field ber-`mask` yang permlevel-nya di luar `get_permlevel_access("mask", parenttype)`; Administrator
    /// kosong (`desk/form/meta.py:FormMeta.as_dict`, dipakai `get_meta_bundle` di `karat-meta`, tahap S9).
    fn masked_fields<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        meta: &'a karat_core::DocMeta,
        parenttype: Option<&'a str>,
    ) -> BoxFuture<'a, FrappeResult<Vec<String>>>;
}

/// Satu entri `core/doctype/activity_log/activity_log.py:add_authentication_log(subject, user, operation,
/// status)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuthLog<'a> {
    pub subject: &'a str,
    pub user: &'a str,
    /// `"Login"` atau `"Logout"`.
    pub operation: &'a str,
    /// `"Success"` atau `"Failed"`.
    pub status: &'a str,
}

/// Peristiwa autentikasi yang menulis dokumen (butuh `karat-doc`, yang bergantung pada `karat-auth`).
pub trait AuthEvents: Send + Sync + 'static {
    /// Insert dokumen Activity Log di transaksi request (`owner` = `ctx.user` saat itu). Aturan commit milik
    /// pemanggil (docs/m2/auth.md 2.4).
    fn add_authentication_log<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        log: AuthLog<'a>,
    ) -> BoxFuture<'a, FrappeResult<()>>;

    /// Prapemeriksaan D-4 [`AuthEvents::add_authentication_log`] tanpa efek samping (K-M5-75, aturan K-M5-70; review
    /// G4 G4B-2 b): pagar simpan Activity Log yang sama, untuk pemanggil yang meng-insert Activity Log sesudah commit
    /// tengah (`login_feed` di `on_session_creation` sesudah commit `Session.start`). Bawaan tidak memeriksa apa pun
    /// (jembatan uji tanpa `karat-doc`).
    fn precheck_authentication_log<'a>(
        &'a self,
        ctx: &'a mut Ctx,
    ) -> BoxFuture<'a, FrappeResult<()>> {
        let _ = ctx;
        Box::pin(async { Ok(()) })
    }
}

/// `frappe.call(fn, *args, **kwargs)` atas method terdaftar: `get_newargs`, validasi tipe pydantic, `got multiple
/// values for argument`, argumen wajib; **tanpa** cek whitelist, Guest, dan metode HTTP (docs/m2/api.md 7.2).
pub trait MethodCaller: Send + Sync + 'static {
    fn call<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        method: &'a str,
        args: Vec<Json>,
        kwargs: Map<String, Json>,
    ) -> BoxFuture<'a, MethodResult>;
}

/// Penerbit realtime (M4-D1, M4-D10; FR-RT-3, FR-RT-4): padanan `frappe.publish_realtime`
/// (`realtime/__init__.py:publish_realtime` 30-90) dan `emit_via_redis` (106-122). Crate di bawah `karat-realtime`
/// (`karat-doc`, `karat-desk`) menerbitkan lewat [`publish_realtime`] tanpa bergantung pada server socket.
///
/// Implementasi nyata milik S12 (`karat-realtime`, didaftarkan `karat-cli` lewat [`Registry::realtime_sink`]): resolusi
/// room saat dipanggil dengan session user `ctx.user`, `PublishMode::Now` terbit langsung ke kanal `<db>|events`
/// (`redis_queue`), `PublishMode::AfterCommit` diantre di `ctx.db` sebagai `AfterCommit::Realtime` (dedup
/// `_realtime_log` per transaksi) lalu diterbitkan [`RealtimeSink::emit`] oleh runner after-commit dan flush per
/// commit. Tanpa pendaftaran (uji, router tanpa `karat-cli`), [`crate::after_commit::DiscardSink`] membuang
/// semuanya. Galat koneksi Redis ditelan seperti `emit_via_redis` (event hilang, request tetap sukses).
pub trait RealtimeSink: Send + Sync + 'static {
    /// `frappe.publish_realtime(**msg, after_commit=mode == PublishMode::AfterCommit)`.
    fn publish<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        msg: RealtimeMsg,
        mode: PublishMode,
    ) -> BoxFuture<'a, ()>;

    /// Terbitkan item `AfterCommit::Realtime` yang sudah siap (`flush_realtime_log` -> `emit_via_redis`) untuk site
    /// `site` (namespace = nama site, kanal = `<db_name>|events`).
    fn emit<'a>(&'a self, site: &'a Site, item: Realtime) -> BoxFuture<'a, ()>;
}

/// Endpoint rule werkzeug `api/v1.py:url_rules` dan `api/v2.py:url_rules` (prefix `/api` dan `/api/v1` sama).
/// Router (S11) memetakan path + metode ke varian ini; handler REST didaftarkan dengan
/// [`crate::Registry::api_endpoint`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Endpoint {
    /// `/method/<path:method>` (`handle_rpc_call`, jalur M1).
    V1Rpc,
    /// `GET|QUERY /resource/<doctype>` (`document_list`).
    V1List,
    /// `POST /resource/<doctype>` (`create_doc`).
    V1Create,
    /// `GET /resource/<doctype>/<path:name>/` (`read_doc`).
    V1Read,
    /// `PUT /resource/<doctype>/<path:name>/` (`update_doc`).
    V1Update,
    /// `DELETE /resource/<doctype>/<path:name>/` (`delete_doc`).
    V1Delete,
    /// `POST|QUERY /resource/<doctype>/<path:name>/` (`execute_doc_method`, `run_method`).
    V1DocMethod,
    /// `/mcp` (`handle_mcp`).
    V2Mcp,
    /// `GET /discovery` (`discovery.root`).
    V2DiscoveryRoot,
    /// `GET /discovery/search`.
    V2DiscoverySearch,
    /// `GET /discovery/method`.
    V2DiscoveryMethods,
    /// `GET /discovery/method/<method>`.
    V2DiscoveryMethod,
    /// `GET /discovery/doctype/<doctype>`.
    V2DiscoveryDoctypeMethods,
    /// `GET /discovery/doctype/<doctype>/method/<method>`.
    V2DiscoveryDoctypeMethod,
    /// `/method/login`.
    V2Login,
    /// `POST /method/logout`.
    V2Logout,
    /// `/method/ping` (`frappe.ping`).
    V2Ping,
    /// `POST /method/upload_file`.
    V2UploadFile,
    /// `/method/<method>` (`handle_rpc_call`).
    V2Rpc,
    /// `GET|POST|QUERY /method/run_doc_method`.
    V2RunDocMethod,
    /// `/method/<doctype>/<method>` (`handle_rpc_call` dengan doctype).
    V2DoctypeRpc,
    /// `GET|QUERY /document/<doctype>` (`document_list`).
    V2List,
    /// `POST /document/<doctype>` (`create_doc`).
    V2Create,
    /// `GET /document/<doctype>/<path:name>/` (`read_doc`).
    V2Read,
    /// `GET /document/<doctype>/<path:name>/copy` (`copy_doc`).
    V2Copy,
    /// `PATCH|PUT /document/<doctype>/<path:name>/` (`update_doc`).
    V2Update,
    /// `DELETE /document/<doctype>/<path:name>/` (`delete_doc`).
    V2Delete,
    /// `GET|POST|QUERY /document/<doctype>/<path:name>/method/<method>/` (`execute_doc_method`).
    V2DocMethod,
    /// `GET /doctype/<doctype>/meta` (`get_meta`).
    V2Meta,
    /// `GET|QUERY /doctype/<doctype>/count` (`count`).
    V2Count,
}

/// Argumen path rule werkzeug (`doctype`, `name`, `method`), diteruskan ke endpoint sebagai kwargs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApiArgs(pub Vec<(&'static str, String)>);

impl ApiArgs {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(k, _)| *k == name)
            .map(|(_, v)| v.as_str())
    }
}

/// Handler endpoint REST. `Ok(Some(v))` menjadi `frappe.response["data"] = v` (`api/__init__.py:handle`),
/// `Ok(None)` tanpa `data`. Key respons lain (mis. v2 `has_next_page` sebelum `data`) lewat `ctx.set_response`.
pub type ApiHandler = for<'a> fn(&'a mut Ctx, ApiArgs) -> BoxFuture<'a, MethodResult>;

/// Taruh jembatan terdaftar di `ctx.ext` (dipanggil pipeline di setiap request dan untuk `Ctx` job after-commit),
/// termasuk penjalan flush per commit `Ctx::flush_after_commit` (M4-D10).
pub fn install(reg: &Registry, ctx: &mut Ctx) {
    if let Some(b) = reg.get_perm_bridge() {
        ctx.ext.insert(b.clone());
    }
    if let Some(a) = reg.get_auth_events() {
        ctx.ext.insert(a.clone());
    }
    if let Some(r) = reg.get_realtime_sink() {
        ctx.ext.insert(r.clone());
    }
    // M5-D9 g (S5): antrean `frappe.enqueue` (`Ctx::enqueue`); job ber-`Ctx` turunan mewarisinya lewat
    // `after_commit_jobs::inherit_bridges`.
    if let Some(q) = reg.get_job_queue() {
        ctx.ext.insert(q.clone());
    }
    ctx.ext
        .insert::<Arc<dyn AfterCommitFlush>>(crate::after_commit::commit_flush());
}

/// [`PermBridge`] request ini. None bila tidak terdaftar (uji, atau sebelum S9 memasang `karat-perm`).
pub fn perm_bridge(ctx: &Ctx) -> Option<Arc<dyn PermBridge>> {
    ctx.ext.get::<Arc<dyn PermBridge>>().cloned()
}

/// [`AuthEvents`] request ini.
pub fn auth_events(ctx: &Ctx) -> Option<Arc<dyn AuthEvents>> {
    ctx.ext.get::<Arc<dyn AuthEvents>>().cloned()
}

/// [`MethodCaller`] request ini (dipasang pipeline, S11).
pub fn method_caller(ctx: &Ctx) -> Option<Arc<dyn MethodCaller>> {
    ctx.ext.get::<Arc<dyn MethodCaller>>().cloned()
}

/// [`RealtimeSink`] request ini: yang didaftarkan `karat-cli`, atau [`crate::after_commit::DiscardSink`] (membuang)
/// bila tidak ada, sehingga penerbit tidak perlu memeriksa komposisi.
pub fn realtime_sink(ctx: &Ctx) -> Arc<dyn RealtimeSink> {
    ctx.ext
        .get::<Arc<dyn RealtimeSink>>()
        .cloned()
        .unwrap_or_else(crate::after_commit::discard_sink)
}

/// `frappe.publish_realtime(...)` lewat [`realtime_sink`] (M4-D1): dipakai `karat-doc`/`karat-desk` (S9, S10, S12).
pub async fn publish_realtime(ctx: &mut Ctx, msg: RealtimeMsg, mode: PublishMode) {
    let sink = realtime_sink(ctx);
    sink.publish(ctx, msg, mode).await;
}

/// Jembatan wajib yang tidak dipasang komposisi (`karat-cli` selalu mendaftarkan [`PermBridge`] dan [`AuthEvents`],
/// pipeline selalu memasang [`MethodCaller`]): error internal 500 tanpa `_server_messages`, bukan D-4. Tidak ada fitur
/// upstream yang belum di-port di jalur ini, jadi tidak ada baris stub; hanya terjangkau oleh uji atau router yang
/// dirakit tanpa jembatan (penutupan M2, S15).
pub fn missing(what: impl std::fmt::Display) -> FrappeError {
    FrappeError::internal(format!(
        "Karat: {what} belum terpasang (komposisi karat-cli)"
    ))
}

/// `frappe.call(method, *args, **kwargs)` lewat [`MethodCaller`] di `ctx.ext`. Tanpa caller terpasang: [`missing`].
pub async fn call_method(
    ctx: &mut Ctx,
    method: &str,
    args: Vec<Json>,
    kwargs: Map<String, Json>,
) -> MethodResult {
    let Some(caller) = method_caller(ctx) else {
        return Err(missing(format_args!(
            "MethodCaller untuk frappe.call {method}"
        )));
    };
    caller.call(ctx, method, args, kwargs).await
}

/// `frappe.get_list` ber-permission lewat [`PermBridge::list_values`]; tanpa jembatan terpasang: [`missing`] dengan
/// nama DocType.
pub async fn list_values(
    ctx: &mut Ctx,
    doctype: &str,
    fields: &[&str],
    filters: &Json,
) -> FrappeResult<Option<Vec<karat_db::Row>>> {
    let Some(bridge) = perm_bridge(ctx) else {
        return Err(missing(format_args!(
            "PermBridge untuk frappe.get_list {doctype}"
        )));
    };
    bridge.list_values(ctx, doctype, fields, filters).await
}

/// `Meta.get_masked_fields(parenttype)` session user lewat [`PermBridge::masked_fields`]. Tanpa jembatan: `[]` bila
/// user Administrator atau meta tidak punya field ber-`mask` (hasil upstream untuk user mana pun), selain itu
/// [`missing`].
pub async fn masked_fields(
    ctx: &mut Ctx,
    meta: &karat_core::DocMeta,
    parenttype: Option<&str>,
) -> FrappeResult<Vec<String>> {
    if let Some(bridge) = perm_bridge(ctx) {
        return bridge.masked_fields(ctx, meta, parenttype).await;
    }
    if ctx.user == "Administrator" || !meta.fields.iter().any(|f| f.truthy("mask")) {
        return Ok(Vec::new());
    }
    Err(missing(format_args!(
        "PermBridge untuk masked_fields {}",
        meta.name
    )))
}

/// `permissions.py:handle_does_not_exist_error`: bila `err` adalah `DoesNotExistError` ber-`doctype` dan
/// [`PermBridge`] terpasang, `check_doctype_permission(doctype)`; `PermissionError` darinya menggantikan error asal.
/// Error lain dari pemeriksaan itu juga menggantikannya (upstream: exception lolos dari `handle_exception`, 500).
/// Dipanggil `handle_exception` (S11) sebelum body error dibangun.
pub async fn handle_does_not_exist_error(ctx: &mut Ctx, err: FrappeError) -> FrappeError {
    if !err.exc.is_a(ExcType::DoesNotExistError) {
        return err;
    }
    let Some(doctype) = err.doctype.clone() else {
        return err;
    };
    let Some(bridge) = perm_bridge(ctx) else {
        return err;
    };
    match bridge.check_doctype_permission(ctx, &doctype, "read").await {
        Ok(()) => err,
        Err(e) => e,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use karat_core::RequestHead;

    fn ctx() -> Ctx {
        // Pool lazy tidak pernah tersambung dalam uji ini.
        let opts = sqlx::mysql::MySqlConnectOptions::new()
            .host("127.0.0.1")
            .port(1);
        let pool = sqlx::mysql::MySqlPoolOptions::new().connect_lazy_with(opts);
        let site = Arc::new(karat_core::Site::with_memory_cache(
            "test.localhost",
            karat_core::SiteConfig::default(),
            pool,
        ));
        Ctx::new(
            site,
            RequestHead::for_test("GET", "/api/method/x", &[]),
            Arc::new(karat_core::SystemClock),
            Arc::new(karat_core::SingleDoc::new("System Settings")),
        )
    }

    /// Menolak semua DocType kecuali `KT Simple`, seperti `check_doctype_permission` untuk user terbatas.
    struct OnlyKtSimple;

    impl PermBridge for OnlyKtSimple {
        fn check_doctype_permission<'a>(
            &'a self,
            ctx: &'a mut Ctx,
            doctype: &'a str,
            _ptype: &'a str,
        ) -> BoxFuture<'a, FrappeResult<()>> {
            Box::pin(async move {
                if doctype == "KT Simple" {
                    return Ok(());
                }
                ctx.flags.disable_traceback = true;
                Err(FrappeError::new(ExcType::PermissionError, ""))
            })
        }

        fn list_values<'a>(
            &'a self,
            _ctx: &'a mut Ctx,
            _doctype: &'a str,
            _fields: &'a [&'a str],
            _filters: &'a Json,
        ) -> BoxFuture<'a, FrappeResult<Option<Vec<karat_db::Row>>>> {
            Box::pin(async { Ok(None) })
        }

        fn masked_fields<'a>(
            &'a self,
            _ctx: &'a mut Ctx,
            _meta: &'a karat_core::DocMeta,
            _parenttype: Option<&'a str>,
        ) -> BoxFuture<'a, FrappeResult<Vec<String>>> {
            Box::pin(async { Ok(vec!["masked_note".to_owned()]) })
        }
    }

    struct NoopEvents;

    impl AuthEvents for NoopEvents {
        fn add_authentication_log<'a>(
            &'a self,
            _ctx: &'a mut Ctx,
            _log: AuthLog<'a>,
        ) -> BoxFuture<'a, FrappeResult<()>> {
            Box::pin(async { Ok(()) })
        }
    }

    fn noop<'a>(_ctx: &'a mut Ctx, _args: ApiArgs) -> BoxFuture<'a, MethodResult> {
        Box::pin(async { Ok(None) })
    }

    #[test]
    fn slot_registry_dan_duplikat() {
        let mut reg = Registry::new();
        reg.perm_bridge(Arc::new(OnlyKtSimple))
            .perm_bridge(Arc::new(OnlyKtSimple))
            .auth_events(Arc::new(NoopEvents))
            .auth_events(Arc::new(NoopEvents))
            .api_endpoint(Endpoint::V2Meta, noop)
            .api_endpoint(Endpoint::V2Meta, noop)
            .realtime_sink(Arc::new(CountSink::default()))
            .realtime_sink(Arc::new(CountSink::default()));
        assert!(reg.get_perm_bridge().is_some());
        assert!(reg.get_auth_events().is_some());
        assert!(reg.get_realtime_sink().is_some());
        assert!(reg.api_handler(Endpoint::V2Meta).is_some());
        assert!(reg.api_handler(Endpoint::V1List).is_none());
        assert_eq!(
            reg.take_errors(),
            [
                crate::RegistryError::DuplicatePermBridge,
                crate::RegistryError::DuplicateAuthEvents,
                crate::RegistryError::DuplicateApiEndpoint(Endpoint::V2Meta),
                crate::RegistryError::DuplicateRealtimeSink,
            ]
        );
    }

    /// Menghitung panggilan dan mencatat event terakhir.
    #[derive(Default)]
    pub(crate) struct CountSink {
        pub(crate) seen: std::sync::Mutex<Vec<(String, PublishMode)>>,
    }

    impl RealtimeSink for CountSink {
        fn publish<'a>(
            &'a self,
            _ctx: &'a mut Ctx,
            msg: RealtimeMsg,
            mode: PublishMode,
        ) -> BoxFuture<'a, ()> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push((msg.event.unwrap_or_default(), mode));
            })
        }

        fn emit<'a>(&'a self, _site: &'a Site, item: Realtime) -> BoxFuture<'a, ()> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push((item.event, PublishMode::AfterCommit));
            })
        }
    }

    /// Tanpa sink terdaftar `publish_realtime` dibuang (`DiscardSink`); dengan sink terdaftar, `install` memasangnya
    /// dan `flush_after_commit` (`CommitFlush`) menerbitkan item AfterCommit yang siap.
    #[tokio::test]
    async fn realtime_sink_bawaan_dan_terdaftar() {
        let mut c = ctx();
        publish_realtime(
            &mut c,
            RealtimeMsg::new("list_update", Json::Object(Map::new())),
            PublishMode::Now,
        )
        .await;
        c.flush_after_commit().await;

        let sink = Arc::new(CountSink::default());
        let mut reg = Registry::new();
        reg.realtime_sink(sink.clone());
        install(&reg, &mut c);
        assert!(c.ext.get::<Arc<dyn AfterCommitFlush>>().is_some());
        publish_realtime(
            &mut c,
            RealtimeMsg::new("doc_update", Json::Object(Map::new())).doc("KT Simple", "x"),
            PublishMode::AfterCommit,
        )
        .await;
        c.flush_after_commit().await;
        assert_eq!(
            *sink.seen.lock().unwrap(),
            [("doc_update".to_owned(), PublishMode::AfterCommit)]
        );
    }

    /// `masked_fields` lewat jembatan; tanpa jembatan hanya jawaban yang sama untuk user mana pun (Administrator, meta
    /// tanpa field ber-`mask`) yang dijawab, selain itu error internal komposisi.
    #[tokio::test]
    async fn masked_fields_lewat_jembatan() {
        let mut meta = karat_core::DocMeta::new("KT Types");
        let mut c = ctx();
        c.set_user("user_limited@example.com", Some("System User".into()));
        assert!(masked_fields(&mut c, &meta, None).await.unwrap().is_empty());
        meta.fields.push(karat_core::MetaRow::new(
            "DocField",
            [
                (
                    "fieldname".to_owned(),
                    karat_core::Value::from("masked_note"),
                ),
                ("mask".to_owned(), karat_core::Value::Int(1)),
            ]
            .into_iter()
            .collect(),
        ));
        let err = masked_fields(&mut c, &meta, None).await.unwrap_err();
        assert_eq!(err.exc, ExcType::Exception);
        assert_eq!(
            err.message,
            "Karat: PermBridge untuk masked_fields KT Types belum terpasang (komposisi karat-cli)"
        );
        let mut admin = ctx();
        admin.set_user("Administrator", Some("System User".into()));
        assert!(
            masked_fields(&mut admin, &meta, None)
                .await
                .unwrap()
                .is_empty()
        );
        let mut reg = Registry::new();
        reg.perm_bridge(Arc::new(OnlyKtSimple));
        install(&reg, &mut c);
        assert_eq!(
            masked_fields(&mut c, &meta, Some("KT Parent"))
                .await
                .unwrap(),
            ["masked_note"]
        );
    }

    #[test]
    fn api_args_get() {
        let a = ApiArgs(vec![
            ("doctype", "KT Simple".into()),
            ("name", "a/b".into()),
        ]);
        assert_eq!(a.get("name"), Some("a/b"));
        assert_eq!(a.get("method"), None);
    }

    #[tokio::test]
    async fn install_dan_does_not_exist() {
        let mut c = ctx();
        // Tanpa jembatan: error asal; pemanggil yang wajib mendapat error internal komposisi (bukan D-4).
        let err = FrappeError::throw(ExcType::DoesNotExistError, "DocType X not found")
            .with_doctype("DocType");
        let out = handle_does_not_exist_error(&mut c, err.clone()).await;
        assert_eq!(out.exc, ExcType::DoesNotExistError);
        let no_caller = call_method(&mut c, "frappe.client.get_list", vec![], Map::new())
            .await
            .unwrap_err();
        assert_eq!(no_caller.exc, ExcType::Exception);
        assert_eq!(no_caller.http_status_code(), 500);
        assert_eq!(
            no_caller.message,
            "Karat: MethodCaller untuk frappe.call frappe.client.get_list belum terpasang (komposisi karat-cli)"
        );
        assert_eq!(
            list_values(&mut c, "Kanban Board", &["field_name"], &Json::Null)
                .await
                .unwrap_err()
                .exc,
            ExcType::Exception
        );

        let mut reg = Registry::new();
        reg.perm_bridge(Arc::new(OnlyKtSimple))
            .auth_events(Arc::new(NoopEvents));
        install(&reg, &mut c);
        assert!(perm_bridge(&c).is_some());
        assert!(auth_events(&c).is_some());
        assert!(method_caller(&c).is_none());

        // DocType tanpa hak: PermissionError menggantikan 404.
        let out = handle_does_not_exist_error(&mut c, err.clone()).await;
        assert_eq!(out.exc, ExcType::PermissionError);
        assert!(c.flags.disable_traceback);
        // Hak ada: 404 tetap.
        let ok = FrappeError::new(ExcType::DoesNotExistError, "").with_doctype("KT Simple");
        assert_eq!(
            handle_does_not_exist_error(&mut c, ok).await.exc,
            ExcType::DoesNotExistError
        );
        // Tanpa atribut doctype atau bukan DoesNotExistError: tidak disentuh.
        let plain = FrappeError::new(ExcType::DoesNotExistError, "");
        assert_eq!(
            handle_does_not_exist_error(&mut c, plain).await.exc,
            ExcType::DoesNotExistError
        );
        let other = FrappeError::new(ExcType::ValidationError, "").with_doctype("DocType");
        assert_eq!(
            handle_does_not_exist_error(&mut c, other).await.exc,
            ExcType::ValidationError
        );
        assert_eq!(
            list_values(&mut c, "Kanban Board", &["field_name"], &Json::Null)
                .await
                .unwrap(),
            None
        );
    }
}
