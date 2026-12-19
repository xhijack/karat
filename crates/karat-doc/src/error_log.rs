//! Error Log (M4-D18, DEV-37; M5 S9, M5-D16 a, FR-JOB-2): penulis tunggal `frappe/utils/error.py:log_error`
//! ([`log_error_with`]; [`log_error`] M4 tetap sebagai pembungkus) dan controller
//! `core/doctype/error_log/error_log.py:ErrorLog` (`Ported`: `validate`, `onload`; `clear_old_logs`). Endpoint
//! whitelisted `clear_error_logs` dan `get_fingerprint_stats` ada di `karat_desk::misc::error_log`, snapshot 5xx
//! (`log_error_snapshot`, S-HTTP-12) di `karat_http::pipeline::handle_exception`.
//!
//! `tabError Log` di skema frappe ber-engine MyISAM (snapshot fixture), jadi baris yang di-insert tetap ada walau
//! transaksi request di-rollback sesudahnya, sama dengan oracle. `log_error` dengan `defer_insert`, atau di
//! `flags.read_only`, tidak menulis DB: `Document.deferred_insert` men-`RPUSH` `json.dumps(get_valid_dict(...))` ke
//! antrean Redis `insert_queue_for_Error Log` (dipindah ke DB oleh job `deferred_insert.save_to_db`, S20).
//!
//! DEV-37 (diperluas M5): kolom `error` berisi teks error gaya Karat (`<exception>: <pesan>`, DEV-1) alih-alih
//! traceback Python; `fingerprint` = md5 hex dari nama exception, lokasi (`cmd`/path request atau method job), dan
//! judul eksplisit (upstream: sha1 frame traceback Python; `None` di luar `except` di kedua sisi); `trace_id` kosong
//! (sama dengan oracle tanpa monitor); `metadata` bentuk `http_request` (`form_dict` lewat `sanitized_dict`, `method`,
//! `path`, `referrer`, `type`, `user`) atau `background_job` (`job_id`, `job_name`, `queue` `<bench_id>:<queue>`,
//! `kwargs` `sanitized_dict(queue_args)`, `scheduled`/`job_type` untuk `run_scheduled_job`, `user`) saat
//! [`Ctx::job`] terpasang.

use crate::DocState;
use crate::controller::{ControllerRegistry, DocController, Event, Use};
use crate::lifecycle;
use crate::serialize::{ValidDict, get_valid_dict};
use indexmap::IndexMap;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};
use std::sync::Arc;

pub const DOCTYPE: &str = "Error Log";

/// Kunci antrean `deferred_insert` Error Log (`frappe/deferred_insert.py:queue_prefix` + doctype).
pub const QUEUE: &str = "insert_queue_for_Error Log";

/// Event controller (manifest kelas `ErrorLog`: `validate`, `onload`).
pub const EVENTS: &[Event] = &[Event::Validate, Event::Onload];

/// Controller Error Log (`Ported`, ADR 0004 varian D+).
pub struct ErrorLogController;

/// Daftarkan Error Log `Ported` di registri bawaan, beserta penulis Error Log callback after-commit yang gagal untuk
/// runner `karat-http` ([`log_callback_error`], G2A-3; dipanggil komposisi lewat `ControllerRegistry::builtin`).
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(ErrorLogController));
    karat_http::after_commit::register_callback_error_log(log_callback_error);
}

/// `frappe.log_error("Failed to run after transaction callback", defer_insert=True)`
/// (`database.py:run_after_transaction_callbacks` 1246-1258) untuk runner after-commit `karat-http` (G2A-3, K-M5-34):
/// push `enqueue_after_commit` atau aksi berkas `File.on_rollback` yang gagal. `error` = galat callback gaya Karat
/// (DEV-37), metadata dari `Ctx` yang menjalankan antrean. Galat penulisan hanya dicatat: upstream membiarkan
/// exception `log_error` naik ke pemanggil `commit()`, Karat tidak menggagalkan respons yang transaksinya sudah selesai.
pub fn log_callback_error<'a>(ctx: &'a mut Ctx, err: &'a FrappeError) -> BoxFuture<'a, ()> {
    Box::pin(async move {
        let args = LogErrorArgs {
            title: Some(karat_http::after_commit::CALLBACK_ERROR_TITLE),
            defer_insert: true,
            exc: Some(err),
            ..LogErrorArgs::default()
        };
        if let Err(e) = log_error_with(ctx, args).await {
            tracing::error!(error = %e, "Error Log callback after-commit gagal ditulis");
        }
    })
}

/// `str(x)` Python untuk nilai kolom (`None` -> `"None"`).
fn py_str(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => "None".to_owned(),
        Some(v) => crate::pyval::cstr(v),
    }
}

/// `ErrorLog.validate`: `method` dan `error` di-`str()`; `method` lebih dari 140 karakter dipindah ke awal `error`
/// lalu dipotong 140 karakter.
fn validate(st: &mut DocState) {
    let method = py_str(st.doc.get("method"));
    let error = py_str(st.doc.get("error"));
    let (method, error) = split_method(method, error);
    st.doc.set("method", Value::Str(method));
    st.doc.set("error", Value::Str(error));
}

/// Inti [`validate`] (panjang dalam code point, seperti `len(str)` Python).
fn split_method(method: String, error: String) -> (String, String) {
    if method.chars().count() > 140 {
        let error = format!("{method}\n{error}");
        let method = method.chars().take(140).collect();
        (method, error)
    } else {
        (method, error)
    }
}

/// Syarat `ErrorLog.onload` meng-commit di tengah request: `not self.seen and not frappe.flags.read_only`. Dipakai
/// `getdoc` (`karat_desk::form::load`) untuk memeriksa D-4 sesudah `run_onload` sebelum commit itu (K-M5-63 b,
/// aturan ADR 0003 K-M5-52).
pub fn onload_commits(ctx: &Ctx, doc: &karat_core::Document) -> bool {
    !doc.get("seen").is_some_and(crate::pyval::truthy) && !ctx.flags.read_only
}

/// `ErrorLog.onload`: `if not self.seen and not frappe.flags.read_only: self.db_set("seen", 1, update_modified=0);
/// frappe.db.commit()`. Commit di tengah request (juga GET) menjalankan item after-commit yang siap.
async fn onload(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if !onload_commits(ctx, &st.doc) {
        return Ok(());
    }
    lifecycle::db_set(
        ctx,
        st,
        &[("seen", Value::Int(1))],
        lifecycle::DbSetOpts {
            update_modified: false,
            notify: false,
        },
    )
    .await?;
    ctx.db.commit_and_chain().await?;
    ctx.flush_after_commit().await;
    Ok(())
}

/// `ErrorLog.clear_old_logs(days=30)` (`@staticmethod`, dipanggil `log_settings.run_log_clean_up`): hapus baris
/// `creation < NOW() - INTERVAL days DAY`. Jumlah baris terhapus.
pub async fn clear_old_logs(ctx: &mut Ctx, days: i64) -> FrappeResult<u64> {
    let res = karat_db::execute(
        &mut ctx.db,
        "DELETE FROM `tabError Log` WHERE `creation` < NOW() - INTERVAL ? DAY",
        &[Value::Int(days)],
    )
    .await?;
    Ok(res)
}

impl DocController for ErrorLogController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::Validate => validate(st),
                Event::Onload => onload(ctx, st).await?,
                other => {
                    return Err(FrappeError::internal(format!(
                        "ErrorLogController tidak mengklaim {}",
                        other.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

/// `utils/logger.py:sanitized_dict(form_dict)`: nilai setiap key top-level yang memuat (peka huruf) salah satu kata
/// blocklist diganti `"********"`; key bersarang tidak disentuh (review G3 A-2).
fn sanitized_dict(form_dict: &Map<String, Json>) -> Map<String, Json> {
    const BLOCKLIST: [&str; 6] = ["password", "passwd", "secret", "token", "key", "pwd"];
    form_dict
        .iter()
        .map(|(k, v)| {
            let v = if BLOCKLIST.iter().any(|kw| k.contains(kw)) {
                Json::String("********".into())
            } else {
                v.clone()
            };
            (k.clone(), v)
        })
        .collect()
}

/// `utils/background_jobs.py:get_bench_id`: `conf.bench_id`, atau path bench (induk direktori sites, dari
/// `KARAT_SITES`) tanpa `/` di ujung dengan `/` -> `-`.
fn bench_id(ctx: &Ctx) -> String {
    if let Some(id) = ctx.site.config.str("bench_id") {
        return id.to_owned();
    }
    let sites = std::env::var("KARAT_SITES").unwrap_or_else(|_| "var/sites".to_owned());
    let path = std::path::Path::new(&sites);
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let bench = abs
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    bench.trim_matches('/').replace('/', "-")
}

/// `get_error_metadata()` (`utils/error.py`, `frappe.as_json`: indent 1, key terurut): `background_job` bila
/// [`Ctx::job`] terpasang (`rq.get_current_job()`), selain itu `http_request` (`form_dict` lewat
/// [`sanitized_dict`]).
fn metadata(ctx: &Ctx) -> String {
    let mut m = Map::new();
    if let Some(job) = ctx.job() {
        // `job.kwargs` RQ = `queue_args` `frappe.enqueue`: site, user, method, event, job_name, is_async, kwargs.
        let mut queue_args = Map::new();
        queue_args.insert("site".into(), Json::String(job.site.clone()));
        queue_args.insert("user".into(), Json::String(job.user.clone()));
        queue_args.insert("method".into(), Json::String(job.method.clone()));
        queue_args.insert("event".into(), Json::Null);
        queue_args.insert(
            "job_name".into(),
            Json::String(job.job_name.clone().unwrap_or_else(|| job.method.clone())),
        );
        queue_args.insert("is_async".into(), Json::Bool(true));
        queue_args.insert("kwargs".into(), Json::Object(job.kwargs.clone()));
        m.insert("type".into(), Json::String("background_job".into()));
        m.insert("job_id".into(), Json::String(job.id.to_string()));
        m.insert("job_name".into(), Json::String(job.method.clone()));
        m.insert(
            "queue".into(),
            Json::String(format!("{}:{}", bench_id(ctx), job.queue.as_str())),
        );
        m.insert("kwargs".into(), Json::Object(sanitized_dict(&queue_args)));
        if job.method.contains("run_scheduled_job") {
            m.insert("scheduled".into(), Json::Bool(true));
            // `job.kwargs.get("kwargs", {}).get("job_type", "")`: `job.kwargs` RQ = `queue_args`, jadi `["kwargs"]` =
            // kwargs method = `JobInfo.kwargs` Karat (bukan `queue_args`).
            let job_type = job
                .kwargs
                .get("job_type")
                .cloned()
                .unwrap_or_else(|| Json::String(String::new()));
            m.insert("job_type".into(), job_type);
        }
    } else {
        m.insert(
            "form_dict".into(),
            Json::Object(sanitized_dict(&ctx.form_dict)),
        );
        m.insert("method".into(), Json::String(ctx.request.method.clone()));
        m.insert("path".into(), Json::String(ctx.request.path.clone()));
        let referrer = ctx
            .request
            .headers
            .get("referer")
            .and_then(|v| v.to_str().ok())
            .map_or(Json::Null, |r| Json::String(r.to_owned()));
        m.insert("referrer".into(), referrer);
        m.insert("type".into(), Json::String("http_request".into()));
    }
    m.insert("user".into(), Json::String(ctx.user.clone()));
    karat_core::json::as_json(&Json::Object(m))
}

/// Lokasi galat untuk fingerprint gaya Karat (DEV-37): method job, `cmd` request, atau path request.
fn error_location(ctx: &Ctx) -> String {
    if let Some(job) = ctx.job() {
        return job.method.clone();
    }
    match ctx.form_dict.get("cmd") {
        Some(Json::String(cmd)) if !cmd.is_empty() => cmd.clone(),
        _ => ctx.request.path.clone(),
    }
}

/// `get_error_fingerprint()` gaya Karat (DEV-37): `None` tanpa galat yang sedang ditangani (sama dengan upstream);
/// selain itu md5 hex dari nama exception berkualifikasi, [`error_location`], dan judul eksplisit (upstream: sha1
/// frame traceback, yang tidak ada padanannya di Karat).
fn fingerprint(
    ctx: &Ctx,
    exc: Option<&FrappeError>,
    explicit_title: Option<&str>,
) -> Option<String> {
    let exc = exc?;
    let mut parts = vec![exc.exc.qualified_name(), error_location(ctx)];
    if let Some(t) = explicit_title {
        parts.push(t.to_owned());
    }
    Some(crate::file::content::md5_hex(parts.join("\n").as_bytes()))
}

/// Argumen `utils/error.py:log_error(title=None, message=None, reference_doctype=None, reference_name=None, *,
/// defer_insert=False)` (interfaces.md bagian 10). `exc` = galat yang sedang ditangani (padanan `sys.exc_info()`
/// untuk `frappe.get_traceback(with_context=True)` dan `get_error_fingerprint()`); `None` di luar `except`.
#[derive(Debug, Clone, Default)]
pub struct LogErrorArgs<'a> {
    pub title: Option<&'a str>,
    pub message: Option<String>,
    pub reference_doctype: Option<&'a str>,
    pub reference_name: Option<&'a str>,
    pub defer_insert: bool,
    pub exc: Option<&'a FrappeError>,
}

/// Judul dan traceback sesudah aturan tukar upstream: `message` truthy -> bila `"\n" in title` keduanya ditukar,
/// selain itu `traceback = message`; `traceback or frappe.get_traceback()`; judul kosong -> baris terakhir traceback
/// (140 karakter) atau `"Error"`. `title` `None` bersama `message` -> `TypeError` (`"\n" in None`).
fn title_and_traceback(args: &LogErrorArgs<'_>) -> FrappeResult<(String, String)> {
    let mut title = args.title.map(str::to_owned);
    let mut traceback = None;
    if let Some(message) = args.message.as_deref().filter(|m| !m.is_empty()) {
        let Some(t) = title.as_deref() else {
            return Err(FrappeError::new(
                ExcType::TypeError,
                "argument of type 'NoneType' is not iterable",
            ));
        };
        if t.contains('\n') {
            traceback = Some(t.to_owned());
            title = Some(message.to_owned());
        } else {
            traceback = Some(message.to_owned());
        }
    }
    let traceback = match traceback.filter(|t| !t.is_empty()) {
        Some(t) => t,
        None => args.exc.map(FrappeError::to_string).unwrap_or_default(),
    };
    let title = match title.filter(|t| !t.is_empty()) {
        Some(t) => t,
        None if !traceback.is_empty() => karat_core::pystr::splitlines(&traceback)
            .last()
            .map(|l| l.chars().take(140).collect())
            .unwrap_or_default(),
        None => "Error".to_owned(),
    };
    Ok((title, traceback))
}

/// `frappe.log_error(...)` penuh (`utils/error.py:log_error`): dokumen Error Log (`error` = traceback gaya Karat,
/// `method` = judul, `reference_*`, `trace_id` kosong, `metadata`, `fingerprint`), lalu `deferred_insert()` bila
/// `flags.read_only` atau `defer_insert` (`frappe.db.in_read_only_transaction` tidak ada di Karat), selain itu
/// `insert(ignore_permissions=True)`. Nama Error Log yang di-insert, `None` untuk `deferred_insert`.
pub async fn log_error_with(ctx: &mut Ctx, args: LogErrorArgs<'_>) -> FrappeResult<Option<String>> {
    let (title, traceback) = title_and_traceback(&args)?;
    let explicit = args.title.filter(|t| !t.is_empty() && !t.contains('\n'));
    let fingerprint = fingerprint(ctx, args.exc, explicit);
    let mut values = IndexMap::new();
    values.insert("error".to_owned(), Value::Str(traceback));
    values.insert("method".to_owned(), Value::Str(title));
    values.insert(
        "reference_doctype".to_owned(),
        args.reference_doctype.map_or(Value::Null, Value::from),
    );
    values.insert(
        "reference_name".to_owned(),
        args.reference_name.map_or(Value::Null, Value::from),
    );
    values.insert("trace_id".to_owned(), Value::Null);
    values.insert("metadata".to_owned(), Value::Str(metadata(ctx)));
    values.insert(
        "fingerprint".to_owned(),
        fingerprint.map_or(Value::Null, Value::Str),
    );
    let mut st = DocState::from_values(ctx, DOCTYPE, values).await?;
    if ctx.flags.read_only || args.defer_insert {
        deferred_insert(ctx, &mut st).await?;
        return Ok(None);
    }
    st.flags.ignore_permissions = true;
    st.flags.internal_use = Some(Use::InternalInsert);
    lifecycle::insert(ctx, &mut st).await?;
    Ok(st.doc.get("name").map(crate::pyval::cstr))
}

/// `Document.deferred_insert()` (`model/document.py:2310-2325`): `set_user_and_timestamp` (dokumen baru:
/// `creation` = `modified` = `now()`, `owner` = `modified_by` = user sesi), lalu `json.dumps(get_valid_dict(
/// convert_dates_to_str=True, ignore_virtual=True))` di-`RPUSH` ke `insert_queue_for_<doctype>`
/// (`deferred_insert.py:deferred_insert`). Redis tidak terjangkau: upstream mengiterasi key dict lalu `insert_record`
/// gagal di `record.update` per key (hanya log), jadi tidak ada yang tersimpan; ditiru.
pub async fn deferred_insert(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let now = Value::Str(crate::defaults::now_str(ctx)?);
    let user = Value::from(ctx.user.as_str());
    let creation = st.doc.get("creation").cloned().filter(|v| !v.is_null());
    let owner = st.doc.get("owner").cloned().filter(|v| !v.is_null());
    st.doc.set("modified", now.clone());
    st.doc.set("modified_by", user.clone());
    st.doc.set("creation", creation.unwrap_or(now));
    st.doc.set("owner", owner.unwrap_or(user));
    let opts = ValidDict {
        convert_dates_to_str: true,
        ignore_virtual: true,
        ..ValidDict::default()
    };
    let doc = get_valid_dict(&st.doc, st.meta(), opts)?;
    let record: Map<String, Json> = doc.into_iter().map(|(k, v)| (k, v.to_json())).collect();
    let text = karat_core::json::py_json_dumps(&Json::Object(record.clone()));
    let queue = format!("insert_queue_for_{}", st.doc.doctype);
    match ctx.site.cache.rpush_raw(&queue, &text).await {
        Ok(_) => Ok(()),
        Err(karat_core::cache::CacheError::Connection(e)) => {
            tracing::warn!(error = %e, doctype = %st.doc.doctype, "Redis Karat tidak terjangkau saat deferred_insert");
            for _ in record.keys() {
                tracing::error!(
                    "Error while inserting deferred {} record: 'str' object has no attribute 'update'",
                    st.doc.doctype
                );
            }
            Ok(())
        }
        Err(e) => Err(FrappeError::from(e)),
    }
}

/// `utils/error.py:log_error_snapshot(exception)`: dilewati bila exception ber-`skip_error_log` (`SecurityException`,
/// `AuthenticationError`, `InReadOnlyMode`, dan turunannya; `_is_ldap_exception` tidak relevan), selain itu
/// `log_error(title=str(exception), defer_insert=True)` dengan exception itu sebagai traceback. Galat saat mengambil
/// snapshot hanya dicatat (`logger.error("Could not take error snapshot: ...")`).
pub async fn log_error_snapshot(ctx: &mut Ctx, err: &FrappeError) {
    if skip_error_log(err.exc) {
        return;
    }
    let title = err.message.clone();
    let args = LogErrorArgs {
        title: Some(title.as_str()),
        defer_insert: true,
        exc: Some(err),
        ..LogErrorArgs::default()
    };
    match log_error_with(ctx, args).await {
        Ok(_) => tracing::error!("New Exception collected in error log"),
        Err(e) => tracing::error!(error = %e, "Could not take error snapshot: {e}"),
    }
}

/// Atribut kelas `skip_error_log = True` (`frappe/exceptions.py`): `AuthenticationError`, `CSRFTokenError`,
/// `SecurityException`, `InReadOnlyMode`, beserta subkelasnya (MRO; mis. `InvalidAuthorizationToken`).
pub fn skip_error_log(exc: ExcType) -> bool {
    [
        ExcType::AuthenticationError,
        ExcType::CSRFTokenError,
        ExcType::SecurityException,
        ExcType::InReadOnlyMode,
    ]
    .into_iter()
    .any(|base| exc.is_a(base))
}

/// `frappe.log_error(title)` dari dalam `except` (M4, aksi massal): [`log_error_with`] dengan judul dan galat yang
/// ditangkap, insert langsung.
pub async fn log_error(ctx: &mut Ctx, title: &str, err: &FrappeError) -> FrappeResult<()> {
    log_error_with(
        ctx,
        LogErrorArgs {
            title: Some(title),
            exc: Some(err),
            ..LogErrorArgs::default()
        },
    )
    .await
    .map(|_| ())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Aturan A9 (K-M5-9) di jalur gagal (usulan G3-fix-b, review G3 bagian 4.5): saat di-drop, juga ketika uji panik
    /// sebelum pembersihan biasanya, penjaga menghapus semua kunci `<prefix>|*` di Redis `url` (pola penjaga `Work`
    /// di `karat-cli/tests/backup_restore.rs`). Klien Redis baru di thread dan runtime sendiri: klien uji terikat ke
    /// runtime uji, dan runtime `current_thread` itu tertahan sampai drop ini selesai.
    pub(crate) struct A9Keys {
        url: String,
        prefix: String,
    }

    impl A9Keys {
        pub(crate) fn new(url: &str, prefix: &str) -> Self {
            Self {
                url: url.to_owned(),
                prefix: prefix.to_owned(),
            }
        }

        /// Redis `redis_cache` config site (bawaan sama dengan `karat_db::Sites`, `_apply_common_env_overrides`).
        pub(crate) fn for_site(config: &karat_core::SiteConfig, prefix: &str) -> Self {
            Self::new(
                config
                    .str("redis_cache")
                    .unwrap_or("redis://127.0.0.1:13311"),
                prefix,
            )
        }
    }

    impl Drop for A9Keys {
        fn drop(&mut self) {
            let (url, prefix) = (self.url.clone(), self.prefix.clone());
            let done = std::thread::spawn(move || -> Result<u64, String> {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| e.to_string())?;
                rt.block_on(async {
                    let backend: std::sync::Arc<dyn karat_core::cache::CacheBackend> =
                        std::sync::Arc::new(karat_db::cache::RedisBackend::new(&url));
                    karat_core::cache::SiteCache::new(backend, &prefix)
                        .delete_pattern("*")
                        .await
                        .map_err(|e| e.to_string())
                })
            })
            .join();
            if !matches!(done, Ok(Ok(_))) {
                eprintln!("A9: kunci Redis {}|* tidak terhapus: {done:?}", self.prefix);
            }
        }
    }

    /// Uji negatif A9 (usulan G3-fix-b): uji yang panik sesudah menulis kunci berprefiks acak tidak meninggalkan
    /// kuncinya di Redis Karat bersama bila memegang [`A9Keys`]; tanpa penjaga kuncinya tertinggal (bukti uji ini
    /// menangkap jalur gagal). Panik terjadi di dalam runtime `current_thread`, sama dengan `#[tokio::test]`.
    #[test]
    fn a9_penjaga_membuang_kunci_saat_uji_panik() {
        let Some(url) = std::env::var("KARAT_TEST_REDIS")
            .ok()
            .filter(|u| !u.is_empty())
        else {
            eprintln!("KARAT_TEST_REDIS tidak diset, uji A9 dilewati");
            return;
        };
        let on_runtime = |url: String, prefix: String, guarded: bool, panic: bool| {
            std::thread::spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                rt.block_on(async {
                    let _a9 = guarded.then(|| A9Keys::new(&url, &prefix));
                    let backend: std::sync::Arc<dyn karat_core::cache::CacheBackend> =
                        std::sync::Arc::new(karat_db::cache::RedisBackend::new(&url));
                    let cache = karat_core::cache::SiteCache::new(backend, &prefix);
                    if panic {
                        assert!(cache.raw_set_nx_ex("a9", "1", 300).await.unwrap());
                        panic!("panik sengaja sebelum pembersihan biasa (uji A9)");
                    }
                    cache
                        .backend()
                        .keys(&format!("{prefix}|*"))
                        .await
                        .unwrap()
                        .len()
                })
            })
            .join()
        };
        for guarded in [true, false] {
            let prefix = format!(
                "karat_test_a9_doc_{}_{}",
                std::process::id(),
                u8::from(guarded)
            );
            let died = on_runtime(url.clone(), prefix.clone(), guarded, true);
            assert!(died.is_err(), "uji tiruan harus panik");
            let left = on_runtime(url.clone(), prefix.clone(), false, false).unwrap();
            assert_eq!(left, usize::from(!guarded), "guarded={guarded}");
            drop(A9Keys::new(&url, &prefix));
            assert_eq!(on_runtime(url.clone(), prefix, false, false).unwrap(), 0);
        }
    }

    /// `skip_error_log = True` di `frappe/exceptions.py` beserta subkelasnya; exception lain di-snapshot.
    #[test]
    fn skip_error_log_mengikuti_atribut_kelas() {
        for e in [
            ExcType::AuthenticationError,
            ExcType::CSRFTokenError,
            ExcType::InvalidAuthorizationToken,
            ExcType::SecurityException,
            ExcType::InReadOnlyMode,
        ] {
            assert!(skip_error_log(e), "{e:?}");
        }
        for e in [
            ExcType::ValidationError,
            ExcType::JSONDecodeError,
            ExcType::TypeError,
            ExcType::PermissionError,
            ExcType::SessionExpired,
        ] {
            assert!(!skip_error_log(e), "{e:?}");
        }
    }

    /// Aturan tukar `title`/`message` `utils/error.py:log_error`.
    #[test]
    fn judul_dan_traceback_seperti_log_error() {
        let err = FrappeError::new(ExcType::ValidationError, "nilai salah");
        let tt = |args: LogErrorArgs<'_>| title_and_traceback(&args).unwrap();
        // Dari dalam `except` tanpa judul: baris terakhir traceback.
        let (t, tb) = tt(LogErrorArgs {
            exc: Some(&err),
            ..LogErrorArgs::default()
        });
        assert_eq!(tb, "frappe.exceptions.ValidationError: nilai salah");
        assert_eq!(t, tb);
        // Judul satu baris + message: message = traceback.
        let (t, tb) = tt(LogErrorArgs {
            title: Some("Judul"),
            message: Some("isi".into()),
            ..LogErrorArgs::default()
        });
        assert_eq!((t.as_str(), tb.as_str()), ("Judul", "isi"));
        // Traceback dikirim sebagai judul (memuat newline): ditukar.
        let (t, tb) = tt(LogErrorArgs {
            title: Some("baris1\nbaris2"),
            message: Some("Judul asli".into()),
            ..LogErrorArgs::default()
        });
        assert_eq!((t.as_str(), tb.as_str()), ("Judul asli", "baris1\nbaris2"));
        // Tanpa apa pun di luar except: traceback kosong, judul "Error".
        let (t, tb) = tt(LogErrorArgs::default());
        assert_eq!((t.as_str(), tb.as_str()), ("Error", ""));
        // Judul kosong + traceback panjang: 140 karakter baris terakhir.
        let long = FrappeError::new(ExcType::ValidationError, "x".repeat(300));
        let (t, _) = tt(LogErrorArgs {
            title: Some(""),
            exc: Some(&long),
            ..LogErrorArgs::default()
        });
        assert_eq!(t.chars().count(), 140);
        // `"\n" in None`: TypeError.
        let e = title_and_traceback(&LogErrorArgs {
            message: Some("isi".into()),
            ..LogErrorArgs::default()
        })
        .unwrap_err();
        assert_eq!(e.exc, ExcType::TypeError);
    }

    fn mem_ctx() -> Ctx {
        let opts = sqlx::mysql::MySqlConnectOptions::new().host("127.0.0.1");
        let pool = sqlx::mysql::MySqlPoolOptions::new().connect_lazy_with(opts);
        let site = Arc::new(karat_core::Site::with_memory_cache(
            "uji.localhost",
            karat_core::config::SiteConfig::default(),
            pool,
        ));
        Ctx::new(
            site,
            karat_core::RequestHead::for_test("GET", "/api/method/frappe.x.y", &[]),
            Arc::new(karat_core::SystemClock),
            Arc::new(karat_core::SingleDoc::default()),
        )
    }

    /// `get_error_metadata()` cabang job dan fingerprint gaya Karat (DEV-37): `None` tanpa exception, stabil per
    /// lokasi dan jenis exception.
    #[tokio::test]
    async fn metadata_job_dan_fingerprint() {
        let mut ctx = mem_ctx();
        ctx.set_user("Administrator", Some("System User".into()));
        ctx.form_dict
            .insert("cmd".into(), Json::String("frappe.x.y".into()));
        let err = FrappeError::new(ExcType::ValidationError, "a");
        let other = FrappeError::new(ExcType::ValidationError, "b");
        assert_eq!(fingerprint(&ctx, None, None), None);
        let f = fingerprint(&ctx, Some(&err), None);
        assert_eq!(f, fingerprint(&ctx, Some(&other), None), "pesan tidak ikut");
        assert_ne!(f, fingerprint(&ctx, Some(&err), Some("Judul")));
        assert_eq!(f.as_deref().map(str::len), Some(32));
        let http: Json = serde_json::from_str(&metadata(&ctx)).unwrap();
        assert_eq!(http["type"], "http_request");
        assert_eq!(http["form_dict"]["cmd"], "frappe.x.y");

        let mut kwargs = Map::new();
        kwargs.insert("job_type".into(), Json::String("x.y".into()));
        kwargs.insert("api_key".into(), Json::String("rahasia".into()));
        ctx.ext.insert(karat_core::jobs::JobInfo {
            id: karat_core::jobs::JobId("job-1".into()),
            site: "uji.localhost".into(),
            method: "frappe.core.doctype.scheduled_job_type.scheduled_job_type.run_scheduled_job"
                .into(),
            job_name: None,
            queue: karat_core::jobs::QueueName::Long,
            kwargs,
            user: "Administrator".into(),
        });
        let job: Json = serde_json::from_str(&metadata(&ctx)).unwrap();
        assert_eq!(job["type"], "background_job");
        assert_eq!(job["job_id"], "job-1");
        assert_eq!(job["scheduled"], true);
        assert_eq!(
            job["job_type"], "x.y",
            "kwargs method, bukan queue_args bersarang"
        );
        assert!(job["queue"].as_str().unwrap().ends_with(":long"));
        assert_eq!(
            job["kwargs"]["kwargs"]["api_key"], "rahasia",
            "kwargs bersarang tidak disanitasi"
        );
        assert_eq!(job["kwargs"]["site"], "uji.localhost");
        assert_ne!(
            fingerprint(&ctx, Some(&err), None),
            f,
            "lokasi job berbeda dari cmd"
        );
    }

    #[test]
    fn method_panjang_dipindah_ke_error() {
        let (m, e) = split_method("Bulk action failed".into(), "x".into());
        assert_eq!((m.as_str(), e.as_str()), ("Bulk action failed", "x"));
        let long = "é".repeat(141);
        let (m, e) = split_method(long.clone(), "err".into());
        assert_eq!(m.chars().count(), 140);
        assert_eq!(e, format!("{long}\nerr"));
        assert_eq!(py_str(None), "None");
        assert_eq!(py_str(Some(&Value::Int(5))), "5");
    }

    #[test]
    fn form_dict_disanitasi_seperti_logger_sanitized_dict() {
        let Json::Object(fd) = serde_json::json!({
            "action": "update",
            "new_password": "SuperSecret123",
            "api_secret": "apisecretXYZ",
            "csrf_token": "t",
            "api_key": "k",
            "user_pwd": "p",
            "passwd": "p",
            "API_SECRET": "huruf besar tidak dimasker",
            "data": {"password": "bersarang tidak dimasker"},
            "cmd": "frappe.desk.doctype.bulk_update.bulk_update.submit_cancel_or_update_docs",
        }) else {
            unreachable!()
        };
        let out = sanitized_dict(&fd);
        let masked = Json::String("********".into());
        for k in [
            "new_password",
            "api_secret",
            "csrf_token",
            "api_key",
            "user_pwd",
            "passwd",
        ] {
            assert_eq!(out.get(k), Some(&masked), "{k}");
        }
        for k in ["action", "API_SECRET", "data", "cmd"] {
            assert_eq!(out.get(k), fd.get(k), "{k}");
        }
        let keys: Vec<&String> = out.keys().collect();
        assert_eq!(keys, fd.keys().collect::<Vec<_>>());
    }

    /// Ctx atas site uji dengan prefix cache acak (aturan A9: antrean `insert_queue_for_Error Log` tidak dibagi).
    async fn db_ctx_prefix() -> Option<Ctx> {
        db_ctx_prefix_with(&[]).await
    }

    /// [`db_ctx_prefix`] dengan kunci config site tambahan.
    async fn db_ctx_prefix_with(extra: &[(&str, Json)]) -> Option<Ctx> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.ok()?;
        let prefix = format!(
            "karat_test_s09el_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_nanos()
        );
        let cache = karat_core::cache::SiteCache::new(site.cache.backend().clone(), &prefix);
        if !cache.ping().await {
            return None;
        }
        // A9 di jalur gagal (G3-fix-b): kunci prefix dibuang saat `Ctx` di-drop, juga bila uji panik.
        let a9 = A9Keys::for_site(&site.config, &prefix);
        let mut config = site.config.clone();
        for (k, v) in extra {
            config.0.insert((*k).to_owned(), v.clone());
        }
        let site = Arc::new(karat_core::Site::new(
            site.name.clone(),
            config,
            site.pool.clone(),
            cache,
            site.epochs.clone(),
        ));
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .ok()?;
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::for_test(
                "GET",
                "/api/method/frappe.desk.desktop.get_desktop_page",
                &[],
            ),
            Arc::new(karat_core::SystemClock),
            ss,
        );
        ctx.set_user("Administrator", Some("System User".into()));
        ctx.form_dict.insert(
            "cmd".into(),
            Json::String("frappe.desk.desktop.get_desktop_page".into()),
        );
        ctx.ext.insert(a9);
        Some(ctx)
    }

    /// Snapshot 5xx (`log_error_snapshot` -> `log_error(defer_insert=True)` -> `Document.deferred_insert`): satu
    /// record `json.dumps(get_valid_dict(...))` di antrean `insert_queue_for_Error Log` dengan urutan kolom oracle,
    /// tanpa baris `tabError Log`; `skip_error_log` (AuthenticationError) dilewati; `flags.read_only` juga ditunda.
    #[tokio::test]
    async fn snapshot_5xx_ke_antrean_redis_db() {
        let Some(mut ctx) = db_ctx_prefix().await else {
            eprintln!("KARAT_TEST_SITES atau Redis Karat tidak tersedia, dilewati");
            return;
        };
        let cache = ctx.site.cache.clone();
        let err = FrappeError::new(
            ExcType::JSONDecodeError,
            "Expecting value: line 1 column 1 (char 0) s09-uji",
        );
        log_error_snapshot(&mut ctx, &err).await;
        log_error_snapshot(
            &mut ctx,
            &FrappeError::new(ExcType::AuthenticationError, "s09-uji"),
        )
        .await;
        let q = cache.lrange_raw(QUEUE, 0, -1).await.unwrap();
        assert_eq!(q.len(), 1, "AuthenticationError tidak di-snapshot: {q:?}");
        let rec: Map<String, Json> = serde_json::from_str(&q[0]).unwrap();
        let keys: Vec<&str> = rec.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "name",
                "owner",
                "creation",
                "modified",
                "modified_by",
                "docstatus",
                "idx",
                "seen",
                "reference_doctype",
                "reference_name",
                "method",
                "error",
                "trace_id",
                "fingerprint",
                "metadata"
            ]
        );
        assert_eq!(rec["name"], Json::Null);
        assert_eq!(rec["owner"], "Administrator");
        assert_eq!(rec["creation"], rec["modified"]);
        assert_eq!(rec["seen"], 0);
        assert_eq!(rec["docstatus"], 0);
        assert_eq!(
            rec["method"],
            "Expecting value: line 1 column 1 (char 0) s09-uji"
        );
        assert!(rec["fingerprint"].is_string());
        // `flags.read_only` (maintenance): log_error biasa pun ditunda.
        ctx.flags.read_only = true;
        let name = log_error_with(
            &mut ctx,
            LogErrorArgs {
                title: Some("s09-uji-readonly"),
                ..LogErrorArgs::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(name, None);
        assert_eq!(cache.llen(QUEUE).await.unwrap(), 2);
        let n = karat_db::sql(
            &mut ctx.db,
            "SELECT COUNT(*) AS `n` FROM `tabError Log` WHERE `method` LIKE '%s09-uji%'",
            &[],
        )
        .await
        .unwrap();
        ctx.db.rollback_and_chain().await.unwrap();
        cache.delete_pattern("*").await.unwrap();
        assert_eq!(n[0].get("n"), Some(&Value::Int(0)));
    }

    /// `redis-server` pribadi (soket unix di direktori sementara) sebagai replika baca-saja: tulis apa pun dijawab
    /// `READONLY` (cara repro G2A-3 verifikator review G2; OOM tidak memicu kegagalan push lama). `None` bila
    /// `redis-server` tidak ada (`KARAT_TEST_REDIS_SERVER` mengganti biner). Dimatikan dan dihapus saat drop.
    struct ReadonlyRedis {
        child: std::process::Child,
        dir: std::path::PathBuf,
    }

    impl ReadonlyRedis {
        fn start(tag: &str) -> Option<Self> {
            let dir =
                std::env::temp_dir().join(format!("karat-redis-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).ok()?;
            let sock = dir.join("r.sock");
            let bin =
                std::env::var("KARAT_TEST_REDIS_SERVER").unwrap_or_else(|_| "redis-server".into());
            let child = std::process::Command::new(bin)
                .args(["--port", "0", "--unixsocket"])
                .arg(&sock)
                .args([
                    "--unixsocketperm",
                    "700",
                    "--save",
                    "",
                    "--appendonly",
                    "no",
                ])
                .args(["--replicaof", "127.0.0.1", "1"])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .ok()?;
            let me = Self { child, dir };
            for _ in 0..250 {
                if sock.exists() {
                    return Some(me);
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            None
        }

        fn url(&self) -> String {
            format!("redis+unix://{}", self.dir.join("r.sock").display())
        }
    }

    impl Drop for ReadonlyRedis {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// G2A-3 (K-M5-34): callback after-commit/after-rollback yang gagal menulis Error Log deferred "Failed to run after
    /// transaction callback" (`database.py:run_after_transaction_callbacks` 1246-1258) ke `insert_queue_for_Error Log`:
    /// push `enqueue_after_commit` (`delete_doc.py` `delete_dynamic_links`) ke Redis antrean replika baca-saja, dan aksi
    /// berkas `File.on_rollback` yang gagal; callback berikutnya tetap jalan. Sebelum perbaikan antrean kosong (hanya
    /// log tracing "dorong job enqueue_after_commit gagal").
    #[tokio::test]
    async fn callback_after_commit_gagal_ke_error_log_deferred_db() {
        use karat_core::after_commit::{AfterRollback, FsUndo};
        use karat_core::jobs::{EnqueueRequest, JobQueue};
        let Some(redis) = ReadonlyRedis::start("g2a3") else {
            eprintln!("redis-server tidak tersedia, dilewati");
            return;
        };
        let Some(mut ctx) = db_ctx_prefix_with(&[("redis_queue", Json::String(redis.url()))]).await
        else {
            eprintln!("KARAT_TEST_SITES atau Redis Karat tidak tersedia, dilewati");
            return;
        };
        register(&mut ControllerRegistry::default());
        let cache = ctx.site.cache.clone();
        let queue = karat_jobs::RedisJobQueue::from_registry(&karat_http::Registry::default(), 1);
        ctx.ext.insert::<Arc<dyn JobQueue>>(Arc::new(queue));
        ctx.ext.insert(karat_http::after_commit::commit_flush());
        let mut r = EnqueueRequest::new("frappe.model.delete_doc.delete_dynamic_links");
        r.enqueue_after_commit = true;
        r.kwargs
            .insert("doctype".into(), Json::String("ToDo".into()));
        assert_eq!(ctx.enqueue(r).await.unwrap(), None);
        ctx.db.commit_and_chain().await.unwrap();
        ctx.flush_after_commit().await;
        let q = cache.lrange_raw(QUEUE, 0, -1).await.unwrap();
        assert_eq!(q.len(), 1, "{q:?}");
        let rec: Map<String, Json> = serde_json::from_str(&q[0]).unwrap();
        assert_eq!(rec["method"], "Failed to run after transaction callback");
        assert!(
            rec["error"].as_str().unwrap().contains("READONLY"),
            "{rec:?}"
        );
        assert!(
            rec["metadata"].as_str().unwrap().contains("http_request"),
            "{rec:?}"
        );

        let dir = std::env::temp_dir().join(format!("karat-g2a3-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let next = dir.join("berikut.txt");
        std::fs::write(&next, b"x").unwrap();
        ctx.db.after_rollback(AfterRollback::Fs(FsUndo::Move {
            from: dir.join("tidak-ada.txt"),
            to: dir.join("tujuan.txt"),
        }));
        ctx.db
            .after_rollback(AfterRollback::Fs(FsUndo::Remove(next.clone())));
        ctx.db.rollback_and_chain().await.unwrap();
        karat_http::after_commit::run_ready(&mut ctx, &karat_http::after_commit::job_ctx).await;
        assert!(!next.exists(), "callback berikutnya tetap jalan");
        let q = cache.lrange_raw(QUEUE, 0, -1).await.unwrap();
        assert_eq!(q.len(), 2, "{q:?}");
        let rec: Map<String, Json> = serde_json::from_str(&q[1]).unwrap();
        assert_eq!(rec["method"], "Failed to run after transaction callback");
        assert!(
            rec["error"]
                .as_str()
                .unwrap()
                .starts_with("FileNotFoundError"),
            "{rec:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
        ctx.db.rollback_and_chain().await.unwrap();
        cache.delete_pattern("*").await.unwrap();
    }

    /// `log_error` lewat `doc_events["*"]["on_update"]` `clear_doctype_notifications` (Error Log di
    /// `notification_config.for_doctype` frappe): `delete_notification_count_for("Error Log")` menghapus kunci
    /// `notification_count:Error Log` site, tidak lagi D-4 (permintaan 1 S9, G3). Baris Error Log (MyISAM, tidak ikut
    /// rollback) dihapus lagi di akhir.
    #[tokio::test]
    async fn log_error_membersihkan_notification_count_db() {
        let Some(sites) = std::env::var("KARAT_TEST_SITES").ok() else {
            eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
            return;
        };
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.unwrap();
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .unwrap();
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::for_test("POST", "/api/method/ping", &[]),
            Arc::new(karat_core::SystemClock),
            ss,
        );
        ctx.set_user("Administrator", Some("System User".into()));
        let key = "notification_count:Error Log";
        ctx.site.cache.set(key, &Json::from(3), None).await.unwrap();
        assert!(ctx.site.cache.exists(key).await.unwrap());
        let title = "g3-log-error-notification-count";
        let err = FrappeError::not_implemented("uji");
        let hasil = log_error(&mut ctx, title, &err).await;
        let n = karat_db::sql(
            &mut ctx.db,
            "DELETE FROM `tabError Log` WHERE `method` = ?",
            &[Value::from(title)],
        )
        .await;
        ctx.db.rollback_and_chain().await.unwrap();
        hasil.unwrap();
        n.unwrap();
        assert!(
            !ctx.site.cache.exists(key).await.unwrap(),
            "kunci notification_count:Error Log tidak dihapus"
        );
    }
}
