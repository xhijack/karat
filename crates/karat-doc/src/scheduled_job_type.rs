//! Controller Scheduled Job Type `Ported` (M5 S11, FR-JOB-3, controller `SPEC.md:411`, docs/m5/plan.md S11, jobs.md 2.4
//! dan 6.2): `frappe/core/doctype/scheduled_job_type/scheduled_job_type.py`.
//!
//! - `validate` (55-69): frekuensi selain All/Cron -> `create_log = 1`; Cron tanpa `cron_format` -> `ValidationError`
//!   "Cron format is required for job types with Cron frequency."; `croniter(cron_format)` yang gagal
//!   `CroniterBadCronError` (beserta turunannya) -> `ValidationError` "<code>expr</code> is not a valid Cron
//!   expression." berjudul "Bad Cron Expression" (tag `<code>` dibersihkan `msgprint` seperti oracle).
//! - `on_trash` (193-194): `frappe.db.delete("Scheduled Job Log", {"scheduled_job_type": self.name})`.
//! - Properti `next_execution` (103-105) = [`get_next_execution`] (107-144, bagian murni di [`karat_jobs::sjt`]):
//!   penyedia field virtual [`next_execution_field`] (registri [`crate::virtuals`], dihitung saat dokumen dimuat) dan
//!   dihitung ulang di akhir `validate` ([`refresh_next_execution`]) supaya respons simpan (`savedocs`,
//!   `frappe.client.save`/`insert`, `skip_next_execution`) membawa nilai properti saat `as_dict`, bukan nilai yang
//!   dikirim klien. Mutasi `self.cron_format = CRON_MAP[frequency]` di dalam properti tidak terlihat di respons
//!   `getdoc`/`frappe.client.get` (`as_dict` menyerialkan `cron_format` sebelum `next_execution`, jobs.md 3.2), jadi
//!   penyedia tidak memutasi dokumen; [`skip_next_execution`] menerapkannya karena `doc.save()` upstream menyimpan
//!   nilai itu (jobs.md 3.5).
//! - `enqueue(force)` (71-88), `is_event_due` (90-93), `is_job_in_queue`/`rq_job_id` (95-101), `execute` (146-164),
//!   `log_status`/`update_scheduler_log` (166-188), job `run_scheduled_job` (214-221), method whitelisted
//!   `execute_event` (197-202) dan `skip_next_execution` (205-211; registrasi di `karat-desk/src/misc/scheduler.rs`).
//!
//! Beda yang diketahui: penyedia `next_execution` dihitung setiap kali dokumen dimuat (`frappe.get_doc`), termasuk
//! pemuatan internal yang upstream tidak menyerialkan (mis. `run_scheduled_job`); galat croniter (cron yang lolos
//! `validate` tetapi `get_next` gagal, mis. `0 0 31 2 *`) karena itu muncul lebih awal di jalur tanpa `as_dict`.
//! `sync_jobs`/`insert_events`/`clear_events` (`bench migrate`) M6 (FR-CLI-3).

use crate::controller::{ControllerRegistry, DocController, Event};
use crate::lifecycle::{self, DbSetOpts};
use crate::validate::PyDatetime;
use crate::{DocState, pyval};
use indexmap::IndexMap;
use karat_core::jobs::{EnqueueRequest, JobQueue, QueueName};
use karat_core::{BoxFuture, Ctx, Document, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use karat_jobs::cron::{Cron, CronError};
use karat_jobs::sjt::{self, SjtError};
use serde_json::{Map, Value as Json};
use std::sync::Arc;
use time::PrimitiveDateTime;

/// Nama DocType.
pub const DOCTYPE: &str = "Scheduled Job Type";

pub use karat_jobs::sjt::RUN_SCHEDULED_JOB;

/// Event yang diklaim (manifest: `on_trash`, `validate`).
pub const EVENTS: &[Event] = &[Event::Validate, Event::OnTrash];

/// Status Scheduled Job Log yang ditulis `log_status`.
pub const STATUS_START: &str = "Start";
pub const STATUS_COMPLETE: &str = "Complete";
pub const STATUS_FAILED: &str = "Failed";

/// Controller Scheduled Job Type.
#[derive(Debug, Default, Clone, Copy)]
pub struct ScheduledJobTypeController;

/// Registrasi status `Ported` (dipanggil [`crate::controller::ControllerRegistry::builtin`]).
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(ScheduledJobTypeController));
}

impl DocController for ScheduledJobTypeController {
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
                Event::Validate => validate(ctx, st).await?,
                Event::OnTrash => on_trash(ctx, st).await?,
                other => {
                    return Err(FrappeError::internal(format!(
                        "ScheduledJobTypeController tidak mengklaim {}",
                        other.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

fn fv(doc: &Document, field: &str) -> Value {
    doc.get(field).cloned().unwrap_or(Value::Null)
}

/// Teks field bila nilainya `str` Python.
fn text(doc: &Document, field: &str) -> Option<String> {
    doc.get(field).and_then(pyval::as_str).map(str::to_owned)
}

/// Galat croniter sebagai exception Frappe (`exc_type` kelas croniter, MRO di [`ExcType`]).
pub fn cron_error(e: &CronError) -> FrappeError {
    let exc = match e {
        CronError::BadCron(_) => ExcType::CroniterBadCronError,
        CronError::NotAlpha(_) => ExcType::CroniterNotAlphaError,
        CronError::UnsupportedSyntax(_) => ExcType::CroniterUnsupportedSyntaxError,
        CronError::BadDate(_) => ExcType::CroniterBadDateError,
        CronError::OutOfRange(_) => ExcType::OverflowError,
    };
    FrappeError::new(exc, e.to_string())
}

/// Galat `get_next_execution` sebagai exception Frappe.
pub fn sjt_error(e: &SjtError) -> FrappeError {
    match e {
        SjtError::Cron(c) => cron_error(c),
        SjtError::NoneCron => FrappeError::new(ExcType::AttributeError, e.to_string()),
        SjtError::Type(m) => FrappeError::new(ExcType::TypeError, m.clone()),
        SjtError::Overflow => FrappeError::new(ExcType::OverflowError, e.to_string()),
    }
}

/// `croniter(value)`: hanya `str` yang punya `.lower()`; nilai lain -> `AttributeError` (bukan
/// `CroniterBadCronError`, jadi tidak ditangkap `validate`).
fn parse_cron_value(value: &Value) -> FrappeResult<Result<Cron, CronError>> {
    match pyval::as_str(value) {
        Some(s) => Ok(Cron::parse(s)),
        None => Err(FrappeError::new(
            ExcType::AttributeError,
            format!(
                "'{}' object has no attribute 'lower'",
                pyval::py_type_name(value)
            ),
        )),
    }
}

/// `ScheduledJobType.validate()`.
async fn validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let frequency = text(&st.doc, "frequency");
    if !matches!(frequency.as_deref(), Some("All" | "Cron")) {
        // force logging for all events other than All/Cron
        st.doc.set("create_log", Value::Int(1));
    }
    if frequency.as_deref() == Some("Cron") {
        let cron = fv(&st.doc, "cron_format");
        if !pyval::truthy(&cron) {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "Cron format is required for job types with Cron frequency.",
            ));
        }
        match parse_cron_value(&cron)? {
            Ok(_) => {}
            Err(e) if e.is_bad_cron() => {
                return Err(ctx.throw_with(
                    MsgPrint::new(format!(
                        "<code>{}</code> is not a valid Cron expression.",
                        pyval::cstr(&cron)
                    ))
                    .title("Bad Cron Expression")
                    .indicator("red")
                    .raise(ExcType::ValidationError),
                ));
            }
            Err(e) => return Err(cron_error(&e)),
        }
    }
    refresh_next_execution(ctx, st).await
}

/// `ScheduledJobType.on_trash()`.
async fn on_trash(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let name = fv(&st.doc, "name");
    karat_db::execute(
        &mut ctx.db,
        "DELETE FROM `tabScheduled Job Log` WHERE `scheduled_job_type`=?",
        &[name],
    )
    .await?;
    Ok(())
}

/// Nilai properti `next_execution` yang terlihat di `as_dict` dokumen yang sedang disimpan (lihat dokumen modul).
pub async fn refresh_next_execution(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let next = get_next_execution(ctx, &st.doc).await?;
    st.doc.set("next_execution", next.value);
    Ok(())
}

/// Dasar `get_datetime(self.last_execution or self.creation)`: `None` -> `now_datetime()`; nilai bukan teks/tanggal
/// (`is_invalid_date_string`) juga `None`, yang di sini disamakan dengan `now_datetime()` (croniter memakai waktu
/// objeknya sendiri, tidak terjangkau dari Desk).
async fn base_datetime(ctx: &mut Ctx, doc: &Document) -> FrappeResult<PyDatetime> {
    let last = fv(doc, "last_execution");
    let raw = if pyval::truthy(&last) {
        last
    } else {
        fv(doc, "creation")
    };
    if raw.is_null() {
        return Ok(PyDatetime::Naive(ctx.now()?));
    }
    match crate::validate::get_datetime(&raw)? {
        Some(dt) => Ok(dt),
        None => Ok(PyDatetime::Naive(ctx.now()?)),
    }
}

/// Hasil [`get_next_execution`]: nilai properti dan nilai `self.cron_format` sesudah mutasi upstream.
#[derive(Debug, Clone, PartialEq)]
pub struct NextExecution {
    /// `Value::Datetime` (naive), atau teks `str(datetime)` ber-offset bila dasarnya ber-zona.
    pub value: Value,
    /// Naive (jam dinding) untuk perbandingan `is_event_due`; `None` bila ber-zona (`TypeError` upstream saat
    /// dibandingkan dengan `now_datetime()` naive).
    pub naive: Option<PrimitiveDateTime>,
    /// `Some(teks)` bila `cron_format` kosong dan diisi `CRON_MAP` (`''` bila frekuensi tidak ada di peta).
    pub mutated_cron_format: Option<String>,
}

/// `ScheduledJobType.get_next_execution()` untuk dokumen `doc` di site `ctx`.
pub async fn get_next_execution(ctx: &mut Ctx, doc: &Document) -> FrappeResult<NextExecution> {
    let base = base_datetime(ctx, doc).await?;
    let (start, offset) = match base {
        PyDatetime::Naive(dt) => (dt, None),
        PyDatetime::Aware(dt, off) => (dt, Some(off)),
    };
    let frequency = text(doc, "frequency");
    let cron = fv(doc, "cron_format");
    // `if not self.cron_format`: nilai falsy apa pun diganti CRON_MAP; nilai truthy bukan str gagal di croniter.
    let cron_text = if pyval::truthy(&cron) {
        match pyval::as_str(&cron) {
            Some(s) => Some(s.to_owned()),
            None => {
                return Err(FrappeError::new(
                    ExcType::AttributeError,
                    format!(
                        "'{}' object has no attribute 'lower'",
                        pyval::py_type_name(&cron)
                    ),
                ));
            }
        }
    } else {
        None
    };
    let interval = ctx.site.config.get("scheduler_interval").cloned();
    let next = sjt::get_next_execution(
        &ctx.site.name,
        frequency.as_deref(),
        cron_text.as_deref(),
        start,
        interval.as_ref(),
    )
    .map_err(|e| sjt_error(&e))?;
    let value = match offset {
        None => Value::Datetime(next.next),
        Some(off) => Value::Str(format!(
            "{}{}",
            karat_core::value::py_str_datetime(&next.next),
            utc_offset_text(off)
        )),
    };
    Ok(NextExecution {
        value,
        naive: offset.is_none().then_some(next.next),
        mutated_cron_format: next.mutated_cron_format,
    })
}

/// Akhiran `str(datetime)` ber-zona tetap (`+HH:MM`, detik bila ada).
fn utc_offset_text(seconds: i32) -> String {
    let sign = if seconds < 0 { '-' } else { '+' };
    let s = seconds.unsigned_abs();
    let (h, m, sec) = (s / 3600, (s % 3600) / 60, s % 60);
    if sec == 0 {
        format!("{sign}{h:02}:{m:02}")
    } else {
        format!("{sign}{h:02}:{m:02}:{sec:02}")
    }
}

/// Penyedia field virtual `Scheduled Job Type.next_execution` (registri [`crate::virtuals`]).
pub fn next_execution_field<'a>(
    ctx: &'a mut Ctx,
    doc: &'a Document,
) -> BoxFuture<'a, FrappeResult<Value>> {
    Box::pin(async move { Ok(get_next_execution(ctx, doc).await?.value) })
}

/// Antrean job `Ctx` ini.
fn job_queue(ctx: &Ctx, method: &str) -> FrappeResult<Arc<dyn JobQueue>> {
    ctx.ext
        .get::<Arc<dyn JobQueue>>()
        .cloned()
        .ok_or_else(|| karat_core::jobs::queue_missing(method))
}

/// `is_job_enqueued(self.rq_job_id)` (`utils/background_jobs.py`): status RQ `queued` atau `started`.
pub async fn is_job_in_queue(ctx: &mut Ctx, name: &str) -> FrappeResult<bool> {
    let q = job_queue(ctx, sjt::RUN_SCHEDULED_JOB)?;
    let id = karat_core::jobs::create_job_id(&ctx.site.name, Some(&sjt::rq_job_id(name)))?;
    Ok(q.job_status(ctx, &id)
        .await?
        .is_some_and(karat_core::jobs::JobStatus::is_enqueued))
}

/// `ScheduledJobType.is_event_due(current_time=None)`: `get_next_execution() <= now_datetime()`.
pub async fn is_event_due(ctx: &mut Ctx, doc: &Document) -> FrappeResult<bool> {
    let next = get_next_execution(ctx, doc).await?;
    let Some(next) = next.naive else {
        return Err(FrappeError::new(
            ExcType::TypeError,
            "can't compare offset-naive and offset-aware datetimes",
        ));
    };
    Ok(sjt::is_event_due(next, ctx.now()?))
}

/// `ScheduledJobType.enqueue(force)`: `is_event_due()` selalu dievaluasi lebih dulu (`self.is_event_due() or
/// force`), lalu bila job `scheduled_job||<name>` belum antre, `frappe.enqueue(run_scheduled_job, queue=
/// get_queue_name(), job_type=method, job_id=rq_job_id, scheduled_job_type=name)` tanpa `deduplicate`. Bila sudah
/// antre: log "Skipped queueing ..." dan `False`.
pub async fn enqueue(ctx: &mut Ctx, doc: &Document, force: bool) -> FrappeResult<bool> {
    let due = is_event_due(ctx, doc).await?;
    if !(due || force) {
        return Ok(false);
    }
    let name = pyval::cstr(&fv(doc, "name"));
    let method = fv(doc, "method");
    if is_job_in_queue(ctx, &name).await? {
        tracing::error!(
            target: "scheduler",
            "Skipped queueing {} because it was found in queue for {}",
            pyval::cstr(&method),
            ctx.site.name
        );
        return Ok(false);
    }
    let frequency = text(doc, "frequency").unwrap_or_default();
    let mut req = EnqueueRequest::new(sjt::RUN_SCHEDULED_JOB);
    req.queue = QueueName::parse(sjt::get_queue_name(&frequency)).unwrap_or(QueueName::Default);
    req.job_id = Some(sjt::rq_job_id(&name));
    req.kwargs.insert("job_type".into(), method.to_json());
    req.kwargs
        .insert("scheduled_job_type".into(), Json::String(name));
    ctx.enqueue(req).await?;
    Ok(true)
}

/// `frappe.db.commit()` di tengah job (item after-commit yang siap ikut dijalankan).
async fn commit(ctx: &mut Ctx) -> FrappeResult<()> {
    ctx.db.commit_and_chain().await?;
    ctx.flush_after_commit().await;
    Ok(())
}

/// `ScheduledJobType.update_scheduler_log(status)` (`log_status` memanggil logger lalu ini). `scheduler_log` =
/// `self.scheduler_log`; `err` = exception yang sedang ditangani (`frappe.get_traceback(with_context=True)` untuk
/// `details` status `Failed`, teks galat gaya Karat, perluasan DEV-37). `frappe.debug_log` (hanya terisi mode
/// debug upstream) tidak ditulis.
async fn update_scheduler_log(
    ctx: &mut Ctx,
    st: &mut DocState,
    status: &str,
    scheduler_log: &mut Option<DocState>,
    err: Option<&FrappeError>,
) -> FrappeResult<()> {
    let no_modified = DbSetOpts {
        update_modified: false,
        notify: false,
    };
    if !pyval::truthy(&fv(&st.doc, "create_log")) {
        // self.get_next_execution will work properly iff self.last_execution is properly set
        let now = ctx.now()?;
        lifecycle::db_set(
            ctx,
            st,
            &[("last_execution", Value::Datetime(now))],
            no_modified,
        )
        .await?;
        return commit(ctx).await;
    }
    if scheduler_log.is_none() {
        let mut values = IndexMap::new();
        values.insert("scheduled_job_type".to_owned(), fv(&st.doc, "name"));
        let mut log = DocState::from_values(ctx, crate::scheduled_job_log::DOCTYPE, values).await?;
        log.flags.ignore_permissions = true;
        lifecycle::insert(ctx, &mut log).await?;
        *scheduler_log = Some(log);
    }
    if let Some(log) = scheduler_log.as_mut() {
        lifecycle::db_set(
            ctx,
            log,
            &[("status", Value::from(status))],
            DbSetOpts::default(),
        )
        .await?;
        if status == STATUS_FAILED {
            let details = err.map(FrappeError::to_string).unwrap_or_default();
            lifecycle::db_set(
                ctx,
                log,
                &[("details", Value::Str(details))],
                DbSetOpts::default(),
            )
            .await?;
        }
    }
    if status == STATUS_START {
        let now = ctx.now()?;
        lifecycle::db_set(
            ctx,
            st,
            &[("last_execution", Value::Datetime(now))],
            no_modified,
        )
        .await?;
    }
    commit(ctx).await
}

/// `ScheduledJobType.log_status(status)`.
async fn log_status(
    ctx: &mut Ctx,
    st: &mut DocState,
    status: &str,
    scheduler_log: &mut Option<DocState>,
    err: Option<&FrappeError>,
) -> FrappeResult<()> {
    tracing::info!(
        target: "scheduler",
        "Scheduled Job {status}: {} for {}",
        pyval::cstr(&fv(&st.doc, "method")),
        ctx.site.name
    );
    update_scheduler_log(ctx, st, status, scheduler_log, err).await
}

/// `frappe.get_attr(self.method)()`: handler job terdaftar untuk path itu dijalankan sinkron di transaksi job
/// (`JobQueue::call_now`, sama dengan `enqueue(now=True)`); path yang tidak terdaftar gagal `ImportError` (masuk
/// cabang `except` seperti modul yang tidak bisa diimpor). Method `scheduler_events` yang belum di-port tidak
/// dijadwalkan Karat (S-JOB-01, M5 S20).
async fn call_method(ctx: &mut Ctx, method: &str) -> FrappeResult<()> {
    let q = job_queue(ctx, method)?;
    q.call_now(ctx, method, Map::new()).await?;
    Ok(())
}

/// Badan `try` di `execute()`.
async fn execute_try(
    ctx: &mut Ctx,
    st: &mut DocState,
    scheduler_log: &mut Option<DocState>,
) -> FrappeResult<()> {
    log_status(ctx, st, STATUS_START, scheduler_log, None).await?;
    let server_script = fv(&st.doc, "server_script");
    if pyval::truthy(&server_script) {
        // `frappe.db.get_value("Server Script", self.server_script)` lalu `execute_scheduled_method()`: Server
        // Script tidak didukung Karat (D9); galat masuk cabang `except` (SJL `Failed`).
        return Err(FrappeError::new(
            ExcType::ImportError,
            format!(
                "Karat: Server Script {} tidak didukung (D9)",
                pyval::cstr(&server_script)
            ),
        ));
    }
    let method = pyval::cstr(&fv(&st.doc, "method"));
    call_method(ctx, &method).await?;
    commit(ctx).await?;
    log_status(ctx, st, STATUS_COMPLETE, scheduler_log, None).await
}

/// `ScheduledJobType.execute()`: `log_status("Start")`, method, `commit`, `log_status("Complete")`; exception apa pun
/// -> `rollback` lalu `log_status("Failed")`. `frappe.job.frequency/cron_format` (atribut info job RQ, tidak dibaca
/// di jalur yang di-port) tidak ditiru.
pub async fn execute(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let mut scheduler_log: Option<DocState> = None;
    if let Err(err) = execute_try(ctx, st, &mut scheduler_log).await {
        ctx.db.rollback_and_chain().await?;
        log_status(ctx, st, STATUS_FAILED, &mut scheduler_log, Some(&err)).await?;
    }
    Ok(())
}

/// Badan `try` `run_scheduled_job`: `frappe.get_doc("Scheduled Job Type", name).execute()`.
async fn run_try(ctx: &mut Ctx, name: &str) -> FrappeResult<()> {
    let Some(loaded) = crate::load::get_doc(ctx, DOCTYPE, name, false).await? else {
        return Err(crate::load::not_found(ctx, DOCTYPE, name));
    };
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    execute(ctx, &mut st).await
}

/// Job `run_scheduled_job(scheduled_job_type, job_type=None)`: `conf.maintenance_mode` -> `InReadOnlyMode("Scheduled
/// jobs can't run in maintenance mode.")` di luar `try` (worker rollback, Error Log `background_job` ber-`scheduled`,
/// job `failed`; `background_jobs.py:execute_job` 362-368); exception dari `get_doc(...).execute()` hanya dicetak
/// (`print(frappe.get_traceback())`), job tetap `finished`.
pub fn run_scheduled_job<'a>(
    ctx: &'a mut Ctx,
    kwargs: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        for key in kwargs.keys() {
            if key != "scheduled_job_type" && key != "job_type" {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    format!("run_scheduled_job() got an unexpected keyword argument '{key}'"),
                ));
            }
        }
        let Some(name) = kwargs.get("scheduled_job_type") else {
            return Err(FrappeError::new(
                ExcType::TypeError,
                "run_scheduled_job() missing 1 required positional argument: 'scheduled_job_type'",
            ));
        };
        if ctx.site.config.truthy("maintenance_mode") {
            return Err(FrappeError::new(
                ExcType::InReadOnlyMode,
                "Scheduled jobs can't run in maintenance mode.",
            ));
        }
        let name = pyval::cstr(&pyval::from_json(name));
        if let Err(err) = run_try(ctx, &name).await {
            tracing::error!(
                target: "scheduler",
                scheduled_job_type = %name,
                error = %err,
                "run_scheduled_job: exception dicetak (print(frappe.get_traceback()))"
            );
        }
        Ok(None)
    })
}

/// `json.loads(doc)` (stdlib, [`karat_meta::user_settings::json_loads_stdlib`]) lalu `doc.get("name")` (method
/// whitelisted `execute_event`/`skip_next_execution`): JSON tidak sah -> `JSONDecodeError`; bukan dict ->
/// `AttributeError` `'<type>' object has no attribute 'get'`.
pub fn doc_arg(raw: &str) -> FrappeResult<(Json, Value)> {
    let parsed = karat_meta::user_settings::json_loads_stdlib(raw)?;
    let name = match &parsed {
        Json::Object(m) => m.get("name").map_or(Value::Null, pyval::from_json),
        other => {
            return Err(FrappeError::new(
                ExcType::AttributeError,
                format!(
                    "'{}' object has no attribute 'get'",
                    pyval::py_type_name(&pyval::from_json(other))
                ),
            ));
        }
    };
    Ok((parsed, name))
}

/// `frappe.get_doc("Scheduled Job Type", name)`.
async fn load(ctx: &mut Ctx, name: &Value) -> FrappeResult<DocState> {
    let Some(loaded) = crate::load::get_doc_by(ctx, DOCTYPE, name, false).await? else {
        let shown = pyval::cstr(name);
        return Err(crate::load::not_found(ctx, DOCTYPE, &shown));
    };
    if let Some(stub) = loaded.virtual_stub {
        return Err(stub);
    }
    Ok(DocState::from_loaded(loaded.doc, loaded.metas))
}

/// `execute_event(doc)` sesudah `frappe.only_for("System Manager")`: `get_doc(...).enqueue(force=True)`, lalu
/// mengembalikan `doc` input apa adanya.
pub async fn execute_event(ctx: &mut Ctx, raw: &str) -> FrappeResult<Json> {
    let (parsed, name) = doc_arg(raw)?;
    let st = load(ctx, &name).await?;
    enqueue(ctx, &st.doc, true).await?;
    Ok(parsed)
}

/// `skip_next_execution(doc)` sesudah `frappe.only_for("System Manager")`: `doc.last_execution =
/// doc.next_execution` (properti memutasi `cron_format` kosong menjadi nilai `CRON_MAP`, ikut tersimpan), lalu
/// `return doc.save()`. Dokumen tersimpan dikembalikan ke pemanggil (diserialkan `as_dict(no_nulls=True)`).
pub async fn skip_next_execution(ctx: &mut Ctx, raw: &str) -> FrappeResult<DocState> {
    let (_, name) = doc_arg(raw)?;
    let mut st = load(ctx, &name).await?;
    let next = get_next_execution(ctx, &st.doc).await?;
    if let Some(cron) = next.mutated_cron_format {
        st.doc.set("cron_format", Value::Str(cron));
    }
    st.doc.set("last_execution", next.value);
    lifecycle::save(ctx, &mut st).await?;
    Ok(st)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn galat_croniter_berkelas() {
        let e = cron_error(&CronError::BadDate("failed to find next date".into()));
        assert_eq!(e.exc, ExcType::CroniterBadDateError);
        assert_eq!(e.exc.name(), "CroniterBadDateError");
        assert_eq!(e.exc.module(), "croniter.croniter");
        assert_eq!(e.exc.parent(), Some(ExcType::CroniterError));
        assert_eq!(ExcType::CroniterError.parent(), Some(ExcType::ValueError));
        assert_eq!(
            ExcType::CroniterNotAlphaError.parent(),
            Some(ExcType::CroniterBadCronError)
        );
        assert_eq!(
            cron_error(&CronError::NotAlpha("x".into())).exc,
            ExcType::CroniterNotAlphaError
        );
        assert_eq!(
            sjt_error(&SjtError::NoneCron).message,
            "'NoneType' object has no attribute 'lower'"
        );
        assert_eq!(sjt_error(&SjtError::NoneCron).exc, ExcType::AttributeError);
    }

    #[test]
    fn offset_zona_seperti_str_datetime() {
        assert_eq!(utc_offset_text(7 * 3600), "+07:00");
        assert_eq!(utc_offset_text(-(5 * 3600 + 30 * 60)), "-05:30");
        assert_eq!(utc_offset_text(0), "+00:00");
        assert_eq!(utc_offset_text(3661), "+01:01:01");
    }

    #[test]
    fn argumen_doc_json() {
        let (j, n) = doc_arg(r#"{"name": "rcq39omfe0", "x": 1}"#).unwrap();
        assert_eq!(n, Value::Str("rcq39omfe0".into()));
        assert_eq!(j["x"], 1);
        let (_, n) = doc_arg("{}").unwrap();
        assert_eq!(n, Value::Null);
        let e = doc_arg("[1]").unwrap_err();
        assert_eq!(e.exc, ExcType::AttributeError);
        assert_eq!(e.message, "'list' object has no attribute 'get'");
        assert_eq!(doc_arg("{").unwrap_err().exc, ExcType::JSONDecodeError);
    }

    #[test]
    fn nilai_cron_bukan_str() {
        let e = parse_cron_value(&Value::Int(5)).unwrap_err();
        assert_eq!(e.exc, ExcType::AttributeError);
        assert_eq!(e.message, "'int' object has no attribute 'lower'");
        assert!(
            parse_cron_value(&Value::from("60 * * * *"))
                .unwrap()
                .is_err()
        );
        assert!(
            parse_cron_value(&Value::from("0/5 * * * *"))
                .unwrap()
                .is_ok()
        );
    }

    // --- Uji DB (`KARAT_TEST_SITES`; tanpa itu dilewati). Prefix cache acak per uji (aturan A9). ---

    use karat_http::registry::{JobSpec, Registry};
    use time::macros::datetime;

    async fn db_ctx(config_extra: &[(&str, Json)]) -> Option<Ctx> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.ok()?;
        let prefix = format!(
            "karat_test_s11sjt_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_nanos()
        );
        // A9 di jalur gagal (G3-fix-b): kunci prefix dibuang saat `Ctx` di-drop, juga bila uji panik.
        let a9 = crate::error_log::tests::A9Keys::for_site(&site.config, &prefix);
        let cache = karat_core::cache::SiteCache::new(site.cache.backend().clone(), &prefix);
        let mut config = site.config.clone();
        for (k, v) in config_extra {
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
            karat_core::RequestHead::for_test("POST", "/api/method/uji", &[]),
            Arc::new(karat_core::SystemClock),
            ss,
        );
        ctx.set_user("Administrator", Some("System User".into()));
        ctx.ext.insert(a9);
        Some(ctx)
    }

    async fn loaded(ctx: &mut Ctx, name: &str) -> DocState {
        let l = crate::load::get_doc(ctx, DOCTYPE, name, false)
            .await
            .unwrap()
            .unwrap();
        DocState::from_loaded(l.doc, l.metas)
    }

    /// `next_execution` dari `creation` snapshot (semua `last_execution` NULL) di site `karat.localhost`
    /// (offset Maintenance 34; oracle 38, jobs.md 2.5), `cron_format` dokumen tidak berubah (mutasi properti tidak
    /// terlihat di `as_dict`).
    #[tokio::test]
    async fn next_execution_dari_snapshot_db() {
        let Some(mut ctx) = db_ctx(&[]).await else {
            eprintln!("KARAT_TEST_SITES tidak di-set, dilewati");
            return;
        };
        for (name, want) in [
            ("rcq39omfe0", datetime!(2026-12-07 07:52:00)),
            ("rcp9602nlc", datetime!(2026-12-07 07:50:00)),
            ("rcq9hr2tcb", datetime!(2026-12-07 09:00:00)),
            ("rcqjapgrbl", datetime!(2026-12-07 08:00:00)),
            ("rcq1ia0p02", datetime!(2026-12-08 00:00:00)),
            ("rcq176sqjs", datetime!(2026-12-13 00:00:00)),
            ("rcqme25u9m", datetime!(2027-01-01 00:00:00)),
            ("rcq34bsmhb", datetime!(2026-12-08 00:34:00)),
            ("rcqmv46jgm", datetime!(2026-12-07 08:34:00)),
        ] {
            let st = loaded(&mut ctx, name).await;
            assert_eq!(
                st.doc.get("next_execution"),
                Some(&Value::Datetime(want)),
                "{name}"
            );
            let d = crate::as_dict(&st.doc, &st.metas, crate::AsDict { no_nulls: true }).unwrap();
            assert_eq!(
                d["next_execution"],
                Json::String(karat_core::value::py_str_datetime(&want))
            );
            if name != "rcp9602nlc" && name != "rcq9hr2tcb" {
                assert_eq!(d["cron_format"], "", "{name}");
            }
        }
        ctx.db.rollback_and_chain().await.unwrap();
        ctx.site.cache.delete_pattern("*").await.unwrap();
    }

    /// `validate`: create_log paksa, Cron wajib, `CroniterBadCronError` -> ValidationError berjudul, `BadDate`
    /// lolos validasi croniter tetapi properti `next_execution` gagal `CroniterBadDateError`.
    #[tokio::test]
    async fn validate_seperti_oracle_db() {
        let Some(mut ctx) = db_ctx(&[]).await else {
            eprintln!("KARAT_TEST_SITES tidak di-set, dilewati");
            return;
        };
        let mut st = loaded(&mut ctx, "rcp9602nlc").await;
        st.doc.set("cron_format", Value::from(""));
        let e = validate(&mut ctx, &mut st).await.unwrap_err();
        assert_eq!(e.exc, ExcType::ValidationError);
        assert_eq!(
            e.message,
            "Cron format is required for job types with Cron frequency."
        );
        assert_eq!(ctx.message_log.last().unwrap().title, "Message");
        st.doc.set("cron_format", Value::from("60 * * * *"));
        let e = validate(&mut ctx, &mut st).await.unwrap_err();
        assert_eq!(e.exc, ExcType::ValidationError);
        let m = ctx.message_log.last().unwrap();
        assert_eq!(m.title, "Bad Cron Expression");
        assert_eq!(m.message, "60 * * * * is not a valid Cron expression.");
        st.doc.set("cron_format", Value::from("0 0 31 2 *"));
        let e = validate(&mut ctx, &mut st).await.unwrap_err();
        assert_eq!(e.exc, ExcType::CroniterBadDateError);
        assert_eq!(e.message, "failed to find next date");
        st.doc.set("cron_format", Value::from("* * * * * */2"));
        validate(&mut ctx, &mut st).await.unwrap();
        assert_eq!(st.doc.get("create_log"), Some(&Value::Int(0)));
        assert_eq!(
            st.doc.get("next_execution"),
            Some(&Value::Datetime(datetime!(2026-12-07 07:49:48)))
        );
        let mut st = loaded(&mut ctx, "rcq39omfe0").await;
        st.doc.set("frequency", Value::from("Daily"));
        validate(&mut ctx, &mut st).await.unwrap();
        assert_eq!(st.doc.get("create_log"), Some(&Value::Int(1)));
        assert_eq!(
            st.doc.get("next_execution"),
            Some(&Value::Datetime(datetime!(2026-12-08 00:00:00)))
        );
        ctx.db.rollback_and_chain().await.unwrap();
        ctx.site.cache.delete_pattern("*").await.unwrap();
    }

    /// `skip_next_execution` (jobs.md 3.5, transaksi di-rollback): `cron_format` kosong tersimpan sebagai nilai
    /// `CRON_MAP`, `last_execution` = `next_execution` lama, properti dihitung ulang, Version dibuat.
    #[tokio::test]
    async fn skip_next_execution_menyimpan_cron_map_db() {
        let Some(mut ctx) = db_ctx(&[]).await else {
            eprintln!("KARAT_TEST_SITES tidak di-set, dilewati");
            return;
        };
        let st = skip_next_execution(&mut ctx, r#"{"name": "rcqjapgrbl"}"#)
            .await
            .unwrap();
        assert_eq!(st.doc.get("cron_format"), Some(&Value::from("0 * * * *")));
        assert_eq!(
            st.doc.get("next_execution"),
            Some(&Value::Datetime(datetime!(2026-12-07 09:00:00)))
        );
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `cron_format`, `last_execution` FROM `tabScheduled Job Type` WHERE `name`='rcqjapgrbl'",
            &[],
        )
        .await
        .unwrap();
        assert_eq!(rows[0].get("cron_format"), Some(&Value::from("0 * * * *")));
        assert_eq!(
            rows[0].get("last_execution"),
            Some(&Value::Datetime(datetime!(2026-12-07 08:00:00)))
        );
        let v = karat_db::sql(
            &mut ctx.db,
            "SELECT COUNT(*) AS `n` FROM `tabVersion` WHERE `ref_doctype`='Scheduled Job Type' \
             AND `docname`='rcqjapgrbl'",
            &[],
        )
        .await
        .unwrap();
        assert_eq!(v[0].get("n"), Some(&Value::Int(1)));
        let e = skip_next_execution(&mut ctx, r#"{"name": "tidak-ada"}"#)
            .await
            .unwrap_err();
        assert_eq!(e.exc, ExcType::DoesNotExistError);
        ctx.db.rollback_and_chain().await.unwrap();
        ctx.site.cache.delete_pattern("*").await.unwrap();
    }

    fn sukses<'a>(
        ctx: &'a mut Ctx,
        _kw: Map<String, Json>,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            // Tulis sesuatu di transaksi job: ikut di-commit `execute` sebelum `log_status("Complete")`.
            karat_db::execute(
                &mut ctx.db,
                "UPDATE `tabScheduled Job Type` SET `server_script`=NULL WHERE `method`='uji.s11.sukses'",
                &[],
            )
            .await?;
            Ok(None)
        })
    }

    fn gagal<'a>(
        _ctx: &'a mut Ctx,
        _kw: Map<String, Json>,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async { Err(FrappeError::new(ExcType::ValidationError, "uji s11 gagal")) })
    }

    async fn bersihkan(ctx: &mut Ctx) {
        karat_db::execute(
            &mut ctx.db,
            "DELETE FROM `tabScheduled Job Log` WHERE `scheduled_job_type` IN (SELECT `name` FROM \
             `tabScheduled Job Type` WHERE `method` LIKE 'uji.s11.%')",
            &[],
        )
        .await
        .unwrap();
        karat_db::execute(
            &mut ctx.db,
            "DELETE FROM `tabScheduled Job Type` WHERE `method` LIKE 'uji.s11.%'",
            &[],
        )
        .await
        .unwrap();
        ctx.db.commit_and_chain().await.unwrap();
    }

    async fn sjt_baru(ctx: &mut Ctx, method: &str, frequency: &str, cron: &str) -> DocState {
        let mut values = IndexMap::new();
        values.insert("method".to_owned(), Value::from(method));
        values.insert("frequency".to_owned(), Value::from(frequency));
        values.insert("cron_format".to_owned(), Value::from(cron));
        let mut st = DocState::from_values(ctx, DOCTYPE, values).await.unwrap();
        lifecycle::insert(ctx, &mut st).await.unwrap();
        ctx.db.commit_and_chain().await.unwrap();
        st
    }

    async fn logs(ctx: &mut Ctx, sjt: &str) -> Vec<(String, String)> {
        karat_db::sql(
            &mut ctx.db,
            "SELECT `status`, `details` FROM `tabScheduled Job Log` WHERE `scheduled_job_type`=? ORDER BY `creation`",
            &[Value::from(sjt)],
        )
        .await
        .unwrap()
        .iter()
        .map(|r| {
            (
                r.get("status").map(pyval::cstr).unwrap_or_default(),
                r.get("details").map(pyval::cstr).unwrap_or_default(),
            )
        })
        .collect()
    }

    async fn last_execution(ctx: &mut Ctx, sjt: &str) -> Value {
        let r = karat_db::sql(
            &mut ctx.db,
            "SELECT `last_execution` FROM `tabScheduled Job Type` WHERE `name`=?",
            &[Value::from(sjt)],
        )
        .await
        .unwrap();
        r[0].get("last_execution").cloned().unwrap_or(Value::Null)
    }

    /// `execute`/`update_scheduler_log` (meng-commit seperti upstream; baris `uji.s11.*` dihapus sesudahnya):
    /// `create_log` 1 -> SJL `Complete`/`Failed` (`details` = galat), `last_execution` saat Start; `create_log` 0 ->
    /// tanpa SJL; `run_scheduled_job` menelan galat `execute`, `maintenance_mode` -> `InReadOnlyMode`; `execute_event`
    /// meng-enqueue `run_scheduled_job` sekali (dedup `scheduled_job||<name>`).
    #[tokio::test]
    async fn execute_dan_run_scheduled_job_db() {
        let Some(mut ctx) = db_ctx(&[]).await else {
            eprintln!("KARAT_TEST_SITES tidak di-set, dilewati");
            return;
        };
        let mut reg = Registry::new();
        reg.job(JobSpec::new("uji.s11.sukses", sukses));
        reg.job(JobSpec::new("uji.s11.gagal", gagal));
        reg.job(JobSpec::new(sjt::RUN_SCHEDULED_JOB, run_scheduled_job));
        let q = karat_jobs::testing::install(&mut ctx, &reg);
        bersihkan(&mut ctx).await;

        let mut ok = sjt_baru(&mut ctx, "uji.s11.sukses", "Hourly", "").await;
        let ok_name = pyval::cstr(&fv(&ok.doc, "name"));
        assert_eq!(ok.doc.get("create_log"), Some(&Value::Int(1)));
        execute(&mut ctx, &mut ok).await.unwrap();
        assert_eq!(
            logs(&mut ctx, &ok_name).await,
            vec![("Complete".into(), String::new())]
        );
        assert!(matches!(
            last_execution(&mut ctx, &ok_name).await,
            Value::Datetime(_)
        ));

        let mut bad = sjt_baru(&mut ctx, "uji.s11.gagal", "Hourly", "").await;
        let bad_name = pyval::cstr(&fv(&bad.doc, "name"));
        execute(&mut ctx, &mut bad).await.unwrap();
        let l = logs(&mut ctx, &bad_name).await;
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].0, "Failed");
        assert!(l[0].1.contains("uji s11 gagal"), "{l:?}");
        assert!(matches!(
            last_execution(&mut ctx, &bad_name).await,
            Value::Datetime(_)
        ));

        let mut cron = sjt_baru(&mut ctx, "uji.s11.gagal", "Cron", "* * * * *").await;
        let cron_name = pyval::cstr(&fv(&cron.doc, "name"));
        assert_eq!(cron.doc.get("create_log"), Some(&Value::Int(0)));
        execute(&mut ctx, &mut cron).await.unwrap();
        assert!(logs(&mut ctx, &cron_name).await.is_empty());
        assert!(matches!(
            last_execution(&mut ctx, &cron_name).await,
            Value::Datetime(_)
        ));

        // `run_scheduled_job` menelan galat `get_doc` (nama tidak ada) dan menjalankan job lain.
        let mut kw = Map::new();
        kw.insert("scheduled_job_type".into(), Json::from("tidak-ada-s11"));
        assert_eq!(run_scheduled_job(&mut ctx, kw).await.unwrap(), None);
        let mut kw = Map::new();
        kw.insert("scheduled_job_type".into(), Json::from(ok_name.clone()));
        kw.insert("job_type".into(), Json::from("uji.s11.sukses"));
        run_scheduled_job(&mut ctx, kw).await.unwrap();
        assert_eq!(logs(&mut ctx, &ok_name).await.len(), 2);
        let e = run_scheduled_job(&mut ctx, Map::new()).await.unwrap_err();
        assert_eq!(e.exc, ExcType::TypeError);

        // `execute_event` (force): enqueue sekali, kedua kalinya dilewati karena masih antre.
        let raw = format!(r#"{{"name": "{ok_name}", "x": 1}}"#);
        let echo = execute_event(&mut ctx, &raw).await.unwrap();
        assert_eq!(echo["x"], 1);
        assert!(is_job_in_queue(&mut ctx, &ok_name).await.unwrap());
        execute_event(&mut ctx, &raw).await.unwrap();
        ctx.db.commit_and_chain().await.unwrap();
        let n = karat_jobs::testing::drain(&mut ctx).await.unwrap();
        assert_eq!(n, 1);
        assert_eq!(q.queued(&ctx.site.name, None), 0);
        assert_eq!(logs(&mut ctx, &ok_name).await.len(), 3);

        // `maintenance_mode`: InReadOnlyMode di luar try.
        let Some(mut mctx) = db_ctx(&[("maintenance_mode", Json::from(1))]).await else {
            return;
        };
        let mut kw = Map::new();
        kw.insert("scheduled_job_type".into(), Json::from(ok_name.clone()));
        let e = run_scheduled_job(&mut mctx, kw).await.unwrap_err();
        assert_eq!(e.exc, ExcType::InReadOnlyMode);
        assert_eq!(e.message, "Scheduled jobs can't run in maintenance mode.");

        // on_trash: SJL ikut terhapus.
        let mut st = loaded(&mut ctx, &ok_name).await;
        on_trash(&mut ctx, &mut st).await.unwrap();
        assert!(logs(&mut ctx, &ok_name).await.is_empty());
        ctx.db.rollback_and_chain().await.unwrap();
        bersihkan(&mut ctx).await;
        // Kunci prefix acak (`defaults::*`) kedua konteks dibuang supaya tidak tertinggal di Redis Karat bersama
        // (aturan A9, K-M5-9; pola `global_search::tests`).
        mctx.site.cache.delete_pattern("*").await.unwrap();
        ctx.site.cache.delete_pattern("*").await.unwrap();
    }
}
