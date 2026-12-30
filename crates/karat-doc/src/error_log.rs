//! Error Log (M4-D18, DEV-37; M5 S9, M5-D16 a, FR-JOB-2): the only writer for `frappe/utils/error.py:log_error`
//! ([`log_error_with`]; [`log_error`] from M4 stays as a wrapper) and the controller
//! `core/doctype/error_log/error_log.py:ErrorLog` (`Ported`: `validate`, `onload`; `clear_old_logs`). The
//! whitelisted endpoints `clear_error_logs` and `get_fingerprint_stats` are in `karat_desk::misc::error_log`, the
//! 5xx snapshot (`log_error_snapshot`, S-HTTP-12) is in `karat_http::pipeline::handle_exception`.
//!
//! `tabError Log` has the MyISAM engine in frappe's schema (fixture snapshot), so an inserted row stays even when
//! the request transaction is rolled back afterwards, same as the oracle. `log_error` with `defer_insert`, or in
//! `flags.read_only`, does not write to the DB: `Document.deferred_insert` does an `RPUSH` of
//! `json.dumps(get_valid_dict(...))` to the Redis queue `insert_queue_for_Error Log` (moved to the DB by the job
//! `deferred_insert.save_to_db`, S20).
//!
//! DEV-37 (extended in M5): the column `error` holds Karat-style error text (`<exception>: <message>`, DEV-1)
//! instead of a Python traceback; `fingerprint` = md5 hex of the exception name, the location (`cmd`/request path
//! or job method), and the explicit title (upstream: sha1 of the Python traceback frames; `None` outside `except`
//! on both sides); `trace_id` is empty (same as an oracle without a monitor); `metadata` has the shape
//! `http_request` (`form_dict` through `sanitized_dict`, `method`, `path`, `referrer`, `type`, `user`) or
//! `background_job` (`job_id`, `job_name`, `queue` `<bench_id>:<queue>`, `kwargs` `sanitized_dict(queue_args)`,
//! `scheduled`/`job_type` for `run_scheduled_job`, `user`) when [`Ctx::job`] is set.

use crate::DocState;
use crate::controller::{ControllerRegistry, DocController, Event, Use};
use crate::lifecycle;
use crate::serialize::{ValidDict, get_valid_dict};
use indexmap::IndexMap;
use karat_core::limits::ERROR_METADATA_BYTES;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};
use std::path::PathBuf;
use std::sync::Arc;

pub const DOCTYPE: &str = "Error Log";

/// Key of the `deferred_insert` queue for Error Log (`frappe/deferred_insert.py:queue_prefix` + doctype).
pub const QUEUE: &str = "insert_queue_for_Error Log";

/// Controller events (manifest of class `ErrorLog`: `validate`, `onload`).
pub const EVENTS: &[Event] = &[Event::Validate, Event::Onload];

/// Error Log controller (`Ported`, ADR 0004 variant D+).
pub struct ErrorLogController;

/// Register Error Log as `Ported` in the built-in registry, along with the Error Log writer for failed after-commit
/// callbacks of the `karat-http` runner ([`log_callback_error`], G2A-3; called by the composition through
/// `ControllerRegistry::builtin`).
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(ErrorLogController));
    karat_http::after_commit::register_callback_error_log(log_callback_error);
}

/// `frappe.log_error("Failed to run after transaction callback", defer_insert=True)`
/// (`database.py:run_after_transaction_callbacks` 1246-1258) for the `karat-http` after-commit runner (G2A-3,
/// K-M5-34): a failed `enqueue_after_commit` push or `File.on_rollback` file action. `error` = the callback error
/// in Karat style (DEV-37), metadata from the `Ctx` that runs the queue. A write error is only logged: upstream
/// lets the `log_error` exception reach the caller of `commit()`, Karat does not fail a response whose transaction
/// is already complete.
pub fn log_callback_error<'a>(ctx: &'a mut Ctx, err: &'a FrappeError) -> BoxFuture<'a, ()> {
    Box::pin(async move {
        let args = LogErrorArgs {
            title: Some(karat_http::after_commit::CALLBACK_ERROR_TITLE),
            defer_insert: true,
            exc: Some(err),
            ..LogErrorArgs::default()
        };
        if let Err(e) = log_error_with(ctx, args).await {
            tracing::error!(error = %e, "failed to write the Error Log of an after-commit callback");
        }
    })
}

/// Python's `str(x)` for a column value (`None` -> `"None"`).
fn py_str(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => "None".to_owned(),
        Some(v) => crate::pyval::cstr(v),
    }
}

/// `ErrorLog.validate`: `method` and `error` go through `str()`; a `method` longer than 140 characters is moved to
/// the start of `error` and then cut to 140 characters.
fn validate(st: &mut DocState) {
    let method = py_str(st.doc.get("method"));
    let error = py_str(st.doc.get("error"));
    let (method, error) = split_method(method, error);
    st.doc.set("method", Value::Str(method));
    st.doc.set("error", Value::Str(error));
}

/// Core of [`validate`] (length in code points, like Python's `len(str)`).
fn split_method(method: String, error: String) -> (String, String) {
    if method.chars().count() > 140 {
        let error = format!("{method}\n{error}");
        let method = method.chars().take(140).collect();
        (method, error)
    } else {
        (method, error)
    }
}

/// The condition for `ErrorLog.onload` to commit in the middle of a request:
/// `not self.seen and not frappe.flags.read_only`. Used by `getdoc` (`karat_desk::form::load`) to check for D-4
/// after `run_onload`, before that commit (K-M5-63 b, ADR 0003 rule K-M5-52).
pub fn onload_commits(ctx: &Ctx, doc: &karat_core::Document) -> bool {
    !doc.get("seen").is_some_and(crate::pyval::truthy) && !ctx.flags.read_only
}

/// `ErrorLog.onload`: `if not self.seen and not frappe.flags.read_only: self.db_set("seen", 1, update_modified=0);
/// frappe.db.commit()`. The commit in the middle of the request (GET too) runs the after-commit items that are
/// ready.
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

/// `ErrorLog.clear_old_logs(days=30)` (`@staticmethod`, called by `log_settings.run_log_clean_up`): delete rows
/// with `creation < NOW() - INTERVAL days DAY`. The number of deleted rows.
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
                        "ErrorLogController does not claim {}",
                        other.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

/// Marker for a value that is not stored in the Error Log metadata.
const OMITTED: &str = "[omitted: too large]";

/// `utils/logger.py:sanitized_dict(form_dict)`: the value of every top-level key that contains (case-sensitive) one
/// of the blocklist words is replaced with `"********"`; nested keys are not touched (review G3 A-2).
fn sanitized_dict(form_dict: &Map<String, Json>) -> Map<String, Json> {
    const BLOCKLIST: [&str; 6] = ["password", "passwd", "secret", "token", "key", "pwd"];
    bounded_dict(form_dict, ERROR_METADATA_BYTES, |k| {
        BLOCKLIST.iter().any(|kw| k.contains(kw))
    })
}

/// A copy of `dict` whose `as_json` text is about `max` bytes (DEV-82): a value that does not fit in the remaining
/// room is replaced with [`OMITTED`] without being copied, and when there is no room even for the key, the rest is
/// represented by one [`OMITTED`] key. Values of keys that satisfy `mask` are replaced with `"********"`.
fn bounded_dict(
    dict: &Map<String, Json>,
    max: usize,
    mask: impl Fn(&str) -> bool,
) -> Map<String, Json> {
    let mut left = max;
    let mut out = Map::new();
    for (k, v) in dict {
        // `\uXXXX`: at most six output bytes per key byte.
        let Some(rest) = left.checked_sub(6 * k.len() + OMITTED.len()) else {
            out.insert(OMITTED.into(), Json::Null);
            break;
        };
        left = rest;
        let v = if mask(k) {
            Json::String("********".into())
        } else if let Some(size) = karat_core::json::as_json_len(v, left) {
            left -= size;
            v.clone()
        } else {
            Json::String(OMITTED.into())
        };
        out.insert(k.clone(), v);
    }
    out
}

/// `utils/__init__.py:get_bench_id`: `conf.bench_id`, or the bench path (parent of this process's sites directory,
/// [`karat_http::ServerPaths`]) without a trailing `/` and with `/` -> `-`. `KARAT_SITES` and `var/sites` are only
/// a fallback for a `Ctx` outside the pipeline and the job runner.
fn bench_id(ctx: &Ctx) -> String {
    if let Some(id) = ctx.site.config.str("bench_id") {
        return id.to_owned();
    }
    let sites = karat_http::ServerPaths::of(ctx)
        .map(|paths| paths.sites.clone())
        .filter(|sites| !sites.as_os_str().is_empty())
        .or_else(|| std::env::var_os("KARAT_SITES").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("var/sites"));
    let abs = std::path::absolute(&sites).unwrap_or(sites);
    let bench = abs
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    bench.trim_matches('/').replace('/', "-")
}

/// `get_error_metadata()` (`utils/error.py`, `frappe.as_json`: indent 1, sorted keys): `background_job` when
/// [`Ctx::job`] is set (`rq.get_current_job()`), otherwise `http_request` (`form_dict` through
/// [`sanitized_dict`]).
fn metadata(ctx: &Ctx) -> String {
    let mut m = Map::new();
    if let Some(job) = ctx.job() {
        let kwargs = bounded_dict(&job.kwargs, ERROR_METADATA_BYTES / 2, |_| false);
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
        queue_args.insert("kwargs".into(), Json::Object(kwargs));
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
            // `job.kwargs.get("kwargs", {}).get("job_type", "")`: `job.kwargs` in RQ = `queue_args`, so `["kwargs"]` =
            // the method kwargs = Karat's `JobInfo.kwargs` (not `queue_args`).
            let job_type = job
                .kwargs
                .get("job_type")
                .cloned()
                .unwrap_or_else(|| Json::String(String::new()));
            m.insert("job_type".into(), job_type);
        }
    } else {
        // The setup wizard arguments are masked at all levels ([`crate::redact`]).
        let wizard = crate::redact::wizard_form(ctx);
        let form = wizard.as_ref().unwrap_or(&ctx.form_dict);
        m.insert("form_dict".into(), Json::Object(sanitized_dict(form)));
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

/// Error location for the Karat-style fingerprint (DEV-37): job method, request `cmd`, or request path.
fn error_location(ctx: &Ctx) -> String {
    if let Some(job) = ctx.job() {
        return job.method.clone();
    }
    match ctx.form_dict.get("cmd") {
        Some(Json::String(cmd)) if !cmd.is_empty() => cmd.clone(),
        _ => ctx.request.path.clone(),
    }
}

/// `get_error_fingerprint()` in Karat style (DEV-37): `None` without an error being handled (same as upstream);
/// otherwise md5 hex of the qualified exception name, [`error_location`], and the explicit title (upstream: sha1
/// of the traceback frames, which have no counterpart in Karat).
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

/// Arguments of `utils/error.py:log_error(title=None, message=None, reference_doctype=None, reference_name=None, *,
/// defer_insert=False)` (interfaces.md section 10). `exc` = the error being handled (counterpart of
/// `sys.exc_info()` for `frappe.get_traceback(with_context=True)` and `get_error_fingerprint()`); `None` outside
/// `except`.
#[derive(Debug, Clone, Default)]
pub struct LogErrorArgs<'a> {
    pub title: Option<&'a str>,
    pub message: Option<String>,
    pub reference_doctype: Option<&'a str>,
    pub reference_name: Option<&'a str>,
    pub defer_insert: bool,
    pub exc: Option<&'a FrappeError>,
}

/// Title and traceback after upstream's swap rule: `message` truthy -> the two are swapped when `"\n" in title`,
/// otherwise `traceback = message`; `traceback or frappe.get_traceback()`; empty title -> the last traceback line
/// (140 characters) or `"Error"`. `title` `None` together with `message` -> `TypeError` (`"\n" in None`).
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
    let (mut title, mut traceback) = (title, traceback);
    karat_core::messages::clip(&mut title);
    karat_core::messages::clip(&mut traceback);
    Ok((title, traceback))
}

/// The full `frappe.log_error(...)` (`utils/error.py:log_error`): an Error Log document (`error` = Karat-style
/// traceback, `method` = title, `reference_*`, empty `trace_id`, `metadata`, `fingerprint`), then
/// `deferred_insert()` when `flags.read_only` or `defer_insert` (`frappe.db.in_read_only_transaction` does not
/// exist in Karat), otherwise `insert(ignore_permissions=True)`. The name of the inserted Error Log, `None` for
/// `deferred_insert`.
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

/// `Document.deferred_insert()` (`model/document.py:2310-2325`): `set_user_and_timestamp` (new document:
/// `creation` = `modified` = `now()`, `owner` = `modified_by` = session user), then an `RPUSH` of
/// `json.dumps(get_valid_dict(
/// convert_dates_to_str=True, ignore_virtual=True))` to `insert_queue_for_<doctype>`
/// (`deferred_insert.py:deferred_insert`). Redis not reachable: upstream iterates over the dict keys and then
/// `insert_record` fails in `record.update` per key (log only), so nothing is stored; replicated.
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
    let keys = doc.len();
    let record = Json::Object(doc.into_iter().map(|(k, v)| (k, v.to_json())).collect());
    let text = karat_core::json::py_json_dumps(&record);
    let queue = format!("insert_queue_for_{}", st.doc.doctype);
    match ctx.site.cache.rpush_raw(&queue, &text).await {
        Ok(_) => Ok(()),
        Err(karat_core::cache::CacheError::Connection(e)) => {
            tracing::warn!(error = %e, doctype = %st.doc.doctype, "Karat Redis is unreachable during deferred_insert");
            for _ in 0..keys {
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

/// `utils/error.py:log_error_snapshot(exception)`: skipped when the exception has `skip_error_log`
/// (`SecurityException`, `AuthenticationError`, `InReadOnlyMode`, and their descendants; `_is_ldap_exception` is
/// not relevant), otherwise `log_error(title=str(exception), defer_insert=True)` with that exception as the
/// traceback. An error while taking the snapshot is only logged
/// (`logger.error("Could not take error snapshot: ...")`).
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

/// Class attribute `skip_error_log = True` (`frappe/exceptions.py`): `AuthenticationError`, `CSRFTokenError`,
/// `SecurityException`, `InReadOnlyMode`, with their subclasses (MRO; e.g. `InvalidAuthorizationToken`).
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

/// `frappe.log_error(title)` from inside an `except` (M4, bulk actions): [`log_error_with`] with the title and the
/// caught error, direct insert.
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

    /// Rule A9 (K-M5-9) on the failure path (proposal G3-fix-b, review G3 section 4.5): when dropped, also when a test
    /// panics before its usual cleanup, the guard deletes all `<prefix>|*` keys in the Redis at `url` (the pattern of
    /// the `Work` guard in `karat-cli/tests/backup_restore.rs`). A new Redis client in its own thread and runtime: the
    /// test's client is bound to the test runtime, and that `current_thread` runtime is blocked until this drop
    /// finishes.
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

        /// Redis from `redis_cache` in the site config (same default as `karat_db::Sites`,
        /// `_apply_common_env_overrides`).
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
                eprintln!(
                    "A9: Redis keys {}|* were not deleted: {done:?}",
                    self.prefix
                );
            }
        }
    }

    /// Negative test for A9 (proposal G3-fix-b): a test that panics after writing keys with a random prefix leaves no
    /// keys in the shared Karat Redis when it holds [`A9Keys`]; without the guard the keys stay behind (proof that this
    /// test catches the failure path). The panic happens inside a `current_thread` runtime, same as `#[tokio::test]`.
    #[test]
    fn a9_guard_drops_keys_when_test_panics() {
        let Some(url) = std::env::var("KARAT_TEST_REDIS")
            .ok()
            .filter(|u| !u.is_empty())
        else {
            eprintln!("KARAT_TEST_REDIS is not set, A9 test skipped");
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
                        panic!("deliberate panic before the normal cleanup (A9 test)");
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
            assert!(died.is_err(), "the mock test must panic");
            let left = on_runtime(url.clone(), prefix.clone(), false, false).unwrap();
            assert_eq!(left, usize::from(!guarded), "guarded={guarded}");
            drop(A9Keys::new(&url, &prefix));
            assert_eq!(on_runtime(url.clone(), prefix, false, false).unwrap(), 0);
        }
    }

    /// `skip_error_log = True` in `frappe/exceptions.py` with its subclasses; other exceptions get a snapshot.
    #[test]
    fn skip_error_log_follows_class_attribute() {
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

    /// The `title`/`message` swap rule of `utils/error.py:log_error`.
    #[test]
    fn title_and_traceback_like_log_error() {
        let err = FrappeError::new(ExcType::ValidationError, "nilai salah");
        let tt = |args: LogErrorArgs<'_>| title_and_traceback(&args).unwrap();
        // From inside an `except` without a title: the last traceback line.
        let (t, tb) = tt(LogErrorArgs {
            exc: Some(&err),
            ..LogErrorArgs::default()
        });
        assert_eq!(tb, "frappe.exceptions.ValidationError: nilai salah");
        assert_eq!(t, tb);
        // One-line title + message: message = traceback.
        let (t, tb) = tt(LogErrorArgs {
            title: Some("Judul"),
            message: Some("isi".into()),
            ..LogErrorArgs::default()
        });
        assert_eq!((t.as_str(), tb.as_str()), ("Judul", "isi"));
        // A traceback sent as the title (contains a newline): swapped.
        let (t, tb) = tt(LogErrorArgs {
            title: Some("baris1\nbaris2"),
            message: Some("Judul asli".into()),
            ..LogErrorArgs::default()
        });
        assert_eq!((t.as_str(), tb.as_str()), ("Judul asli", "baris1\nbaris2"));
        // Nothing at all, outside an except: empty traceback, title "Error".
        let (t, tb) = tt(LogErrorArgs::default());
        assert_eq!((t.as_str(), tb.as_str()), ("Error", ""));
        // Empty title + long traceback: 140 characters of the last line.
        let long = FrappeError::new(ExcType::ValidationError, "x".repeat(300));
        let (t, _) = tt(LogErrorArgs {
            title: Some(""),
            exc: Some(&long),
            ..LogErrorArgs::default()
        });
        assert_eq!(t.chars().count(), 140);
        // `"\n" in None`: TypeError.
        // Text that contains the whole client input is limited in both columns.
        let long = "x".repeat(2 * karat_core::limits::MESSAGE_BYTES);
        let (title, error) = tt(LogErrorArgs {
            title: Some(&long),
            message: Some(long.clone()),
            ..LogErrorArgs::default()
        });
        for text in [title, error] {
            assert!(text.len() < karat_core::limits::MESSAGE_BYTES + 100);
            assert!(text.ends_with("more bytes omitted]"));
        }
        // A message already cut by the pipeline is not cut again, so its marker still names the right number.
        let mut message = long.clone();
        karat_core::messages::clip(&mut message);
        let err = FrappeError::new(ExcType::ValidationError, message);
        let (_, error) = tt(LogErrorArgs {
            exc: Some(&err),
            ..LogErrorArgs::default()
        });
        let shown = error.matches('x').count();
        let note = format!("... [{} more bytes omitted]", long.len() - shown + 1);
        assert!(error.contains(&note), "{}", &error[error.len() - 60..]);
        let e = title_and_traceback(&LogErrorArgs {
            message: Some("isi".into()),
            ..LogErrorArgs::default()
        })
        .unwrap_err();
        assert_eq!(e.exc, ExcType::TypeError);
    }

    pub(crate) fn mem_ctx() -> Ctx {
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

    /// The job branch of `get_error_metadata()` and the Karat-style fingerprint (DEV-37): `None` without an exception,
    /// stable per location and kind of exception.
    #[tokio::test]
    async fn job_metadata_and_fingerprint() {
        let mut ctx = mem_ctx();
        ctx.set_user("Administrator", Some("System User".into()));
        ctx.form_dict
            .insert("cmd".into(), Json::String("frappe.x.y".into()));
        let err = FrappeError::new(ExcType::ValidationError, "a");
        let other = FrappeError::new(ExcType::ValidationError, "b");
        assert_eq!(fingerprint(&ctx, None, None), None);
        let f = fingerprint(&ctx, Some(&err), None);
        assert_eq!(
            f,
            fingerprint(&ctx, Some(&other), None),
            "the message is not included"
        );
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
            "method kwargs, not nested queue_args"
        );
        assert!(job["queue"].as_str().unwrap().ends_with(":long"));
        // Sites directory of the process (`--sites`, or the default of the project binary), not env.
        ctx.ext.insert(Arc::new(karat_http::ServerPaths {
            apps: karat_core::AppFiles::new(PathBuf::from("/srv/proj/apps")),
            assets: PathBuf::from("/srv/proj/assets").into(),
            sites: PathBuf::from("/srv/proj/sites"),
        }));
        let job: Json = serde_json::from_str(&metadata(&ctx)).unwrap();
        assert_eq!(job["queue"], "srv-proj:long");
        assert_eq!(
            job["kwargs"]["kwargs"]["api_key"], "rahasia",
            "nested kwargs are not sanitized"
        );
        assert_eq!(job["kwargs"]["site"], "uji.localhost");
        assert_ne!(
            fingerprint(&ctx, Some(&err), None),
            f,
            "the job location differs from cmd"
        );
    }

    #[test]
    fn long_method_moved_to_error() {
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
    fn form_dict_sanitized_like_logger_sanitized_dict() {
        let Json::Object(fd) = serde_json::json!({
            "action": "update",
            "new_password": "SuperSecret123",
            "api_secret": "apisecretXYZ",
            "csrf_token": "t",
            "api_key": "k",
            "user_pwd": "p",
            "passwd": "p",
            "API_SECRET": "upper case is not masked",
            "data": {"password": "nested is not masked"},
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

    /// The metadata is limited (DEV-82): a value that does not fit is replaced with a marker while the small values
    /// around it stay, and too many keys end in one marker. The stored text does not exceed its limit by much.
    #[test]
    fn large_form_dict_gets_marker() {
        let text = |fd: &Map<String, Json>| {
            karat_core::json::as_json(&Json::Object(sanitized_dict(fd))).len()
        };
        // Deeply nested: its text is short, its `as_json` output is not.
        let mut deep = Json::Array(vec![Json::from(1); 4000]);
        for _ in 0..400 {
            deep = Json::Array(vec![deep]);
        }
        let mut fd = Map::new();
        fd.insert("cmd".into(), "frappe.client.save".into());
        fd.insert("doc".into(), deep);
        fd.insert("teks".into(), "x".repeat(ERROR_METADATA_BYTES).into());
        fd.insert("name".into(), "A".into());
        let out = sanitized_dict(&fd);
        assert_eq!(out["cmd"], fd["cmd"]);
        assert_eq!(out["doc"], Json::from(OMITTED));
        assert_eq!(out["teks"], Json::from(OMITTED));
        assert_eq!(out["name"], fd["name"]);

        let near: Map<String, Json> = [(
            "teks".to_owned(),
            "x".repeat(ERROR_METADATA_BYTES - 100).into(),
        )]
        .into_iter()
        .collect();
        assert_eq!(sanitized_dict(&near), near);

        let many: Map<String, Json> = (0..200_000).map(|i| (format!("k{i}"), i.into())).collect();
        let out = sanitized_dict(&many);
        assert!(out.len() > 10_000 && out.len() < many.len());
        assert_eq!(out.keys().next_back().map(String::as_str), Some(OMITTED));
        assert!(text(&many) < 2 * ERROR_METADATA_BYTES);
    }

    /// Ctx on the test site with a random cache prefix (rule A9: the queue `insert_queue_for_Error Log` is not shared).
    async fn db_ctx_prefix() -> Option<Ctx> {
        db_ctx_prefix_with(&[]).await
    }

    /// [`db_ctx_prefix`] with extra site config keys.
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
        // A9 on the failure path (G3-fix-b): the prefix keys are dropped when the `Ctx` is dropped, also when the test
        // panics.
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

    /// 5xx snapshot (`log_error_snapshot` -> `log_error(defer_insert=True)` -> `Document.deferred_insert`): one
    /// `json.dumps(get_valid_dict(...))` record in the queue `insert_queue_for_Error Log` with the oracle's column
    /// order, no `tabError Log` row; `skip_error_log` (AuthenticationError) is skipped; `flags.read_only` is deferred
    /// too.
    #[tokio::test]
    async fn snapshot_5xx_to_redis_queue_db() {
        let Some(mut ctx) = db_ctx_prefix().await else {
            eprintln!("KARAT_TEST_SITES or Karat Redis is not available, skipped");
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
        assert_eq!(q.len(), 1, "AuthenticationError is not snapshotted: {q:?}");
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
        // `flags.read_only` (maintenance): even a normal log_error is deferred.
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

    /// A private `redis-server` (unix socket in a temporary directory) as a read-only replica: any write is answered
    /// with `READONLY` (the way the G2 review verifier reproduced G2A-3; OOM does not trigger the old push failure).
    /// `None` when `redis-server` does not exist (`KARAT_TEST_REDIS_SERVER` replaces the binary). Stopped and deleted
    /// on drop.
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

    /// G2A-3 (K-M5-34): a failed after-commit/after-rollback callback writes a deferred Error Log "Failed to run after
    /// transaction callback" (`database.py:run_after_transaction_callbacks` 1246-1258) to `insert_queue_for_Error Log`:
    /// the `enqueue_after_commit` push (`delete_doc.py` `delete_dynamic_links`) to a queue Redis that is a read-only
    /// replica, and a failed `File.on_rollback` file action; the next callbacks still run. Before the fix the queue was
    /// empty (only a tracing log "enqueue_after_commit job push failed").
    #[tokio::test]
    async fn failed_after_commit_callback_to_deferred_error_log_db() {
        use karat_core::after_commit::{AfterRollback, FsUndo};
        use karat_core::jobs::{EnqueueRequest, JobQueue};
        let Some(redis) = ReadonlyRedis::start("g2a3") else {
            eprintln!("redis-server is not available, skipped");
            return;
        };
        let Some(mut ctx) = db_ctx_prefix_with(&[("redis_queue", Json::String(redis.url()))]).await
        else {
            eprintln!("KARAT_TEST_SITES or Karat Redis is not available, skipped");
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
        assert!(!next.exists(), "the next callback still runs");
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

    /// `log_error` through `doc_events["*"]["on_update"]` `clear_doctype_notifications` (Error Log is in frappe's
    /// `notification_config.for_doctype`): `delete_notification_count_for("Error Log")` deletes the site key
    /// `notification_count:Error Log`, no longer D-4 (request 1 of S9, G3). The Error Log row (MyISAM, not part of the
    /// rollback) is deleted again at the end.
    #[tokio::test]
    async fn log_error_clears_notification_count_db() {
        let Some(sites) = std::env::var("KARAT_TEST_SITES").ok() else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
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
        let outcome = log_error(&mut ctx, title, &err).await;
        let n = karat_db::sql(
            &mut ctx.db,
            "DELETE FROM `tabError Log` WHERE `method` = ?",
            &[Value::from(title)],
        )
        .await;
        ctx.db.rollback_and_chain().await.unwrap();
        outcome.unwrap();
        n.unwrap();
        assert!(
            !ctx.site.cache.exists(key).await.unwrap(),
            "the notification_count:Error Log key was not deleted"
        );
    }
}
