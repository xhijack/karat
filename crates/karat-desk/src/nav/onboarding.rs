//! Onboarding di `get_desktop_page` (M5 S10, S-DESK-05 c; FR-DESK-2, docs/m4/boot.md bagian 7): blok `onboarding`
//! workspace menjadi `{"label", "title", "items"}` per Module Onboarding yang belum selesai, dan onboarding yang semua
//! langkah wajibnya sudah beres ditandai selesai lewat job `mark_as_completed` sesudah commit.
//!
//! Upstream:
//! - `desk/desktop.py:Workspace.get_onboarding_doc` dan `get_onboardings` (tanpa `handle_not_exist`: DoesNotExistError
//!   naik ke `get_desktop_page`, yang menulis Error Log "Workspace Missing" lalu `{}`; dipetakan di
//!   [`super::desktop_page`]);
//! - `desk/doctype/module_onboarding/module_onboarding.py:ModuleOnboarding.get_allowed_roles`,
//!   `required_steps_done`, `check_completion` (`frappe.enqueue(self.mark_as_completed, enqueue_after_commit=True)`),
//!   `mark_as_completed`, `capture_onboarding_completed`;
//! - `desk/doctype/onboarding_step/onboarding_step.py:OnboardingStep.is_done`, `is_work_done`, `is_onboarding_done`,
//!   `get_record_filters`, `get_step_details`, `can_import`.
//!
//! Job: upstream mem-pickle dokumen (bound method), jadi worker menyimpan keadaan saat enqueue dengan
//! `is_complete = True`. Karat membawa `name` dan `modified` saat enqueue; handler memuat ulang dokumen dan memasang
//! `modified` itu, sehingga `check_if_latest` menolak dokumen yang berubah di antaranya seperti upstream
//! (TimestampMismatchError). `is_complete` dipasang `True` Python ([`Value::Json`] bool), jadi Version mencatat
//! `["is_complete", 0, true]` seperti oracle. Controller `on_update`: `karat_doc::module_onboarding`.

use super::workspaces::{json_truthy, py_str};
use karat_core::jobs::EnqueueRequest;
use karat_core::{BoxFuture, Ctx, Document, FrappeError, FrappeResult, Value};
use karat_db::query::ExecuteArgs;
use karat_doc::{AsDict, DocState, Loaded};
use karat_meta::query_env::CtxEnv;
use karat_perm::HasPerm;
use serde_json::{Map, Value as Json, json};

/// `f"{method.__module__}.{method.__qualname__}"` untuk `self.mark_as_completed` (path job dan `method` Error Log).
pub const MARK_AS_COMPLETED: &str =
    "frappe.desk.doctype.module_onboarding.module_onboarding.ModuleOnboarding.mark_as_completed";

const MODULE_ONBOARDING: &str = "Module Onboarding";
const ONBOARDING_STEP: &str = "Onboarding Step";
/// `module_onboarding.py:IMPLICIT_ROLE` / `get_allowed_roles`.
const IMPLICIT_ROLE: &str = "System Manager";

fn truthy(doc: &Document, field: &str) -> bool {
    karat_core::meta::value_truthy(doc.get(field))
}

/// Nilai field teks; `None` untuk None/hilang.
fn text(doc: &Document, field: &str) -> Option<String> {
    match doc.get(field) {
        None | Some(Value::Null) => None,
        Some(v) => Some(py_str(v)),
    }
}

/// `_(text)` untuk bahasa `en` (identitas; bahasa lain sudah D-4 di `get_desktop_page`). `None` tetap None.
fn translate(doc: &Document, field: &str) -> Json {
    text(doc, field).map_or(Json::Null, Json::String)
}

fn action(doc: &Document) -> String {
    text(doc, "action").unwrap_or_default()
}

fn rows<'a>(doc: &'a Document, field: &str) -> &'a [Document] {
    doc.children.get(field).map_or(&[][..], Vec::as_slice)
}

/// `frappe.get_doc(doctype, name)`: DoesNotExistError (pesan `not found` di message_log) bila tidak ada.
async fn load(ctx: &mut Ctx, doctype: &str, name: Option<&Value>) -> FrappeResult<Loaded> {
    let name = match name {
        Some(Value::Str(s)) => s.clone(),
        _ => {
            // STUB S-DESK-05: `step`/`module_onboarding` bukan str (None dari baris yang disisipkan langsung):
            // `frappe.get_doc(doctype, None)` memuat Single bernama doctype itu.
            return Err(ctx.not_implemented(format!(
                "get_desktop_page onboarding: frappe.get_doc({doctype}, nama bukan str)"
            )));
        }
    };
    match karat_doc::get_doc(ctx, doctype, &name, false).await? {
        Some(l) => Ok(l),
        None => Err(karat_doc::load::not_found(ctx, doctype, &name)),
    }
}

/// `frappe.db.exists(doctype, name)` untuk nama str.
async fn exists(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<bool> {
    let sql = format!("SELECT `name` FROM `tab{doctype}` WHERE `name` = ? LIMIT 1");
    let rows = karat_db::sql(&mut ctx.db, &sql, &[Value::from(name)]).await?;
    Ok(!rows.is_empty())
}

/// `frappe.db.get_value(doctype, name, field)` untuk nama str; None bila baris tidak ada.
async fn get_value(ctx: &mut Ctx, doctype: &str, name: &str, field: &str) -> FrappeResult<Json> {
    let sql = format!("SELECT `{field}` FROM `tab{doctype}` WHERE `name` = ? LIMIT 1");
    let rows = karat_db::sql(&mut ctx.db, &sql, &[Value::from(name)]).await?;
    Ok(rows
        .first()
        .and_then(|r| r.get(field))
        .map_or(Json::Null, Value::to_json))
}

/// `get_onboardings()`: untuk setiap nama blok, `get_onboarding_doc` lalu `{"label", "title", "items"}`.
pub(super) async fn onboardings(ctx: &mut Ctx, names: &[String]) -> FrappeResult<Vec<Json>> {
    let mut out = Vec::new();
    for name in names {
        let Some(loaded) = onboarding_doc(ctx, name).await? else {
            continue;
        };
        let mut items = Vec::new();
        for row in rows(&loaded.doc, "steps") {
            let optional = truthy(row, "is_optional");
            items.push(step_details(ctx, row.get("step"), optional).await?);
        }
        out.push(json!({
            "label": name,
            "title": translate(&loaded.doc, "title"),
            "items": items,
        }));
    }
    Ok(out)
}

/// `Workspace.get_onboarding_doc(onboarding)`.
async fn onboarding_doc(ctx: &mut Ctx, name: &str) -> FrappeResult<Option<Loaded>> {
    if !ctx.system_settings.truthy("enable_onboarding") {
        return Ok(None);
    }
    // Blok bisa lebih awet dari onboarding yang dirujuknya: blok disembunyikan, bukan workspace-nya.
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `is_complete` FROM `tabModule Onboarding` WHERE `name` = ? LIMIT 1",
        &[Value::from(name)],
    )
    .await?;
    let complete = match rows.first().and_then(|r| r.get("is_complete")) {
        None => true,
        Some(v) => karat_core::meta::value_truthy(Some(v)),
    };
    if complete {
        return Ok(None);
    }
    let loaded = load(ctx, MODULE_ONBOARDING, Some(&Value::from(name))).await?;
    let user = ctx.user.clone();
    let user_roles = karat_perm::get_roles(ctx, &user).await?;
    if !allowed_roles(&loaded.doc)
        .iter()
        .any(|r| user_roles.contains(r))
    {
        return Ok(None);
    }
    if check_completion(ctx, &loaded.doc).await? {
        return Ok(None);
    }
    Ok(Some(loaded))
}

/// `ModuleOnboarding.get_allowed_roles()`: `allow_roles` ditambah System Manager (role None tidak pernah cocok).
fn allowed_roles(doc: &Document) -> Vec<String> {
    let mut roles: Vec<String> = rows(doc, "allow_roles")
        .iter()
        .filter_map(|r| match r.get("role") {
            Some(Value::Str(s)) => Some(s.clone()),
            _ => None,
        })
        .collect();
    if !roles.iter().any(|r| r == IMPLICIT_ROLE) {
        roles.push(IMPLICIT_ROLE.to_owned());
    }
    roles
}

/// `ModuleOnboarding.check_completion()`: langkah wajib beres -> `is_complete = True` (hanya di memori) dan
/// `frappe.enqueue(self.mark_as_completed, enqueue_after_commit=True)` (antrean `default`, dibuang bila request
/// tidak commit, mis. GET).
async fn check_completion(ctx: &mut Ctx, doc: &Document) -> FrappeResult<bool> {
    if truthy(doc, "is_complete") {
        return Ok(true);
    }
    if required_steps_done(ctx, doc).await? {
        let mut job = EnqueueRequest::new(MARK_AS_COMPLETED);
        job.enqueue_after_commit = true;
        job.kwargs.insert(
            "name".into(),
            Json::String(doc.name().unwrap_or_default().to_owned()),
        );
        job.kwargs.insert(
            "modified".into(),
            doc.get("modified").map_or(Json::Null, Value::to_json),
        );
        ctx.enqueue(job).await?;
        return Ok(true);
    }
    Ok(false)
}

/// `ModuleOnboarding.required_steps_done()`: `all(...)` atas langkah tidak opsional, berhenti di langkah pertama
/// yang belum beres (langkah sesudahnya tidak dimuat).
async fn required_steps_done(ctx: &mut Ctx, doc: &Document) -> FrappeResult<bool> {
    for row in rows(doc, "steps") {
        if truthy(row, "is_optional") {
            continue;
        }
        let step = load(ctx, ONBOARDING_STEP, row.get("step")).await?;
        if !is_done(ctx, &step.doc).await? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `OnboardingStep.is_done()`: `is_complete or is_skipped or is_work_done()`.
async fn is_done(ctx: &mut Ctx, step: &Document) -> FrappeResult<bool> {
    if truthy(step, "is_complete") || truthy(step, "is_skipped") {
        return Ok(true);
    }
    Ok(is_work_done(ctx, step).await? == Some(true))
}

/// `OnboardingStep.is_work_done()`; `None` = tidak ada yang bisa dibaca.
async fn is_work_done(ctx: &mut Ctx, step: &Document) -> FrappeResult<Option<bool>> {
    if action(step) == "Complete Onboarding" {
        return is_onboarding_done(ctx, step).await;
    }
    record_work_done(ctx, step).await
}

/// Cabang `is_work_done` selain "Complete Onboarding" (tidak pernah memanggil `is_onboarding_done`).
async fn record_work_done(ctx: &mut Ctx, step: &Document) -> FrappeResult<Option<bool>> {
    let Some(doctype) = text(step, "reference_document").filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if !exists(ctx, "DocType", &doctype).await? {
        return Ok(None);
    }
    // Administrator, Guest, dan user setup wizard selalu ada: user ada tidak berarti tim sudah diundang.
    if doctype == "User" {
        return Ok(None);
    }
    let meta = karat_meta::get_meta(ctx, &doctype).await?;
    let act = action(step);
    if act == "Create Entry" && !meta.issingle() {
        let mut filters = record_filters(step, &meta)?;
        if meta.is_submittable() {
            filters.insert("docstatus".into(), json!(1));
        }
        let args = ExecuteArgs::new()
            .set("filters", Json::Object(filters))
            .set("fields", json!(["name"]))
            .set("limit", json!(1));
        let found = karat_db::query::run_list(&mut CtxEnv::new(ctx), &doctype, args).await?;
        return Ok(Some(!found.is_empty()));
    }
    let field = text(step, "field").filter(|s| !s.is_empty());
    if act == "Update Settings"
        && truthy(step, "validate_action")
        && let Some(field) = field
        && meta.issingle()
    {
        let mut log = Vec::new();
        let value = {
            let mut env = CtxEnv::new(ctx);
            karat_db::query::dbutil::get_single_value(&mut env, &doctype, &field, true, &mut log)
                .await
        };
        ctx.debug_log.extend(log);
        let value = value.map_err(FrappeError::from)?;
        let want = text(step, "value_to_validate").unwrap_or_default();
        if want == "%" {
            return Ok(Some(karat_core::meta::value_truthy(Some(&value))));
        }
        return Ok(Some(py_str(&value) == want));
    }
    Ok(None)
}

/// `OnboardingStep.is_onboarding_done()`: dibaca satu tingkat; langkah "Complete Onboarding" di onboarding tujuan
/// hanya dihitung bila dicentang atau dilewati, jadi dua onboarding yang saling merujuk tidak berputar.
async fn is_onboarding_done(ctx: &mut Ctx, step: &Document) -> FrappeResult<Option<bool>> {
    let Some(target) = text(step, "module_onboarding").filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if !exists(ctx, MODULE_ONBOARDING, &target).await? {
        return Ok(None);
    }
    let onboarding = load(ctx, MODULE_ONBOARDING, Some(&Value::from(target.as_str()))).await?;
    if truthy(&onboarding.doc, "is_complete") {
        return Ok(Some(true));
    }
    for row in rows(&onboarding.doc, "steps") {
        if truthy(row, "is_optional") {
            continue;
        }
        let inner = load(ctx, ONBOARDING_STEP, row.get("step")).await?;
        let flags = truthy(&inner.doc, "is_complete") || truthy(&inner.doc, "is_skipped");
        let done = if action(&inner.doc) == "Complete Onboarding" {
            flags
        } else {
            flags || record_work_done(ctx, &inner.doc).await? == Some(true)
        };
        if !done {
            return Ok(Some(false));
        }
    }
    Ok(Some(true))
}

/// `OnboardingStep.get_record_filters(meta)`: `route_options` (JSON) dengan key yang merupakan field DocType dan nilai
/// str/int/float (bool ikut: subkelas int).
fn record_filters(
    step: &Document,
    meta: &karat_core::meta::DocMeta,
) -> FrappeResult<Map<String, Json>> {
    let Some(raw) = text(step, "route_options").filter(|s| !s.is_empty()) else {
        return Ok(Map::new());
    };
    let Json::Object(options) = karat_meta::user_settings::json_loads_stdlib(&raw)? else {
        return Ok(Map::new());
    };
    Ok(options
        .into_iter()
        .filter(|(k, v)| {
            meta.has_field(k) && matches!(v, Json::String(_) | Json::Number(_) | Json::Bool(_))
        })
        .collect())
}

/// `get_step_details(name, is_optional)`.
async fn step_details(ctx: &mut Ctx, name: Option<&Value>, optional: bool) -> FrappeResult<Json> {
    let loaded = load(ctx, ONBOARDING_STEP, name).await?;
    let doc = &loaded.doc;
    let mut step = karat_doc::as_dict(doc, &loaded.metas, AsDict { no_nulls: false })?;
    step.insert("is_optional".into(), json!(i64::from(optional)));
    let title = translate(doc, "title");
    step.insert("label".into(), title.clone());
    step.insert("title".into(), title);
    for field in ["description", "action_label"] {
        let v = if truthy(doc, field) {
            translate(doc, field)
        } else {
            Json::Null
        };
        step.insert(field.into(), v);
    }
    let complete = truthy(doc, "is_complete") || is_work_done(ctx, doc).await? == Some(true);
    step.insert("is_complete".into(), json!(i64::from(complete)));
    match action(doc).as_str() {
        "Create Entry" => {
            let doctype = text(doc, "reference_document").unwrap_or_default();
            let is_submittable = get_value(ctx, "DocType", &doctype, "is_submittable").await?;
            if is_submittable.is_null() {
                // STUB S-DESK-05: langkah "Create Entry" tanpa DocType yang ada (`get_value` None lalu
                // `can_import` -> `frappe.get_meta` DocType yang tidak ada).
                return Err(ctx.not_implemented(format!(
                    "get_step_details Create Entry dengan reference_document {doctype:?} yang tidak ada"
                )));
            }
            let import = can_import(ctx, &doctype, &is_submittable).await?;
            step.insert("is_submittable".into(), is_submittable);
            step.insert("can_import".into(), Json::Bool(import));
        }
        "Complete Onboarding" => {
            // Widget membuka modul ini dan menampilkan ikonnya.
            let module = match text(doc, "module_onboarding") {
                Some(target) => get_value(ctx, MODULE_ONBOARDING, &target, "module").await?,
                None => Json::Null,
            };
            step.insert("module".into(), module);
        }
        _ => {}
    }
    Ok(Json::Object(step))
}

/// `can_import(doctype, is_submittable)`: bukan submittable, `allow_import`, dan `frappe.has_permission(doctype,
/// "import")` (tanpa log).
async fn can_import(ctx: &mut Ctx, doctype: &str, is_submittable: &Json) -> FrappeResult<bool> {
    if json_truthy(Some(is_submittable)) {
        return Ok(false);
    }
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    if !meta.truthy("allow_import") {
        return Ok(false);
    }
    karat_perm::has_permission(ctx, HasPerm::new(doctype, "import").quiet()).await
}

/// `utils/telemetry/pulse/client.py:is_enabled` (dibaca `capture_onboarding_completed`).
fn pulse_enabled(ctx: &Ctx) -> bool {
    let conf = &ctx.site.config;
    conf.truthy("pulse_api_key")
        && (conf.truthy("pulse_force_enabled")
            || (!conf.truthy("developer_mode") && ctx.system_settings.truthy("enable_telemetry")))
}

/// Handler job `ModuleOnboarding.mark_as_completed()`: `self.is_complete = True`, `self.save(ignore_permissions=True)`,
/// lalu `capture_onboarding_completed(self)` (no-op tanpa Pulse).
fn mark_as_completed_job<'a>(
    ctx: &'a mut Ctx,
    kwargs: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        if pulse_enabled(ctx) {
            // STUB S-DESK-05: telemetri Pulse `onboarding_completed` (dicek sebelum menyimpan).
            return Err(
                ctx.not_implemented("mark_as_completed capture_onboarding_completed (Pulse)")
            );
        }
        let name = kwargs.get("name").and_then(Json::as_str).map(Value::from);
        let loaded = load(ctx, MODULE_ONBOARDING, name.as_ref()).await?;
        let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
        if let Some(Json::String(modified)) = kwargs.get("modified") {
            st.doc.set("modified", Value::from(modified.as_str()));
        }
        st.doc.set("is_complete", Value::Json(Json::Bool(true)));
        st.flags.ignore_permissions = true;
        karat_doc::lifecycle::save(ctx, &mut st).await?;
        Ok(None)
    })
}

pub fn register(reg: &mut karat_http::Registry) {
    reg.job(karat_http::registry::JobSpec::new(
        MARK_AS_COMPLETED,
        mark_as_completed_job,
    ));
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::nav::desktop_page::desktop_page;
    use karat_core::ExcType;

    /// Golden OE (oracle v16.63.1, 15 Des 2026): `seed_sql` disisipkan langsung ke DB OE (salinan fixture v5), lalu
    /// `POST get_desktop_page` oleh user_limited, Administrator, dan Administrator untuk workspace `s10ob-ws-bad`;
    /// `version_data` dan `job_error_norole` dari DB OE sesudah worker menjalankan `mark_as_completed`.
    const GOLDEN: &str = include_str!("onboarding.golden.json");

    fn golden() -> Json {
        serde_json::from_str(GOLDEN).unwrap()
    }

    /// `Ctx` uji (M5 S10): DB pribadi dari snapshot (`KARAT_TEST_SITES`), prefix cache acak (aturan A9, K-M5-9), dan
    /// antrean uji Inline berisi job `mark_as_completed` (enqueue after-commit tertunda karena transaksi tidak pernah
    /// di-commit; di-rollback saat selesai).
    async fn db_ctx_as(user: &str) -> Option<(Ctx, karat_core::cache::SiteCache)> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.ok()?;
        let prefix = format!(
            "karat_test_s10onb_{}_{}",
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
        let a9 = crate::misc::scheduler::tests::A9Keys::for_site(&site.config, &prefix);
        let site = std::sync::Arc::new(karat_core::Site::new(
            site.name.clone(),
            site.config.clone(),
            site.pool.clone(),
            cache.clone(),
            site.epochs.clone(),
        ));
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .ok()?;
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::for_test(
                "POST",
                "/api/method/frappe.desk.desktop.get_desktop_page",
                &[],
            ),
            std::sync::Arc::new(karat_core::SystemClock),
            ss,
        );
        ctx.set_user(user, Some("System User".into()));
        let mut jobs = karat_http::Registry::default();
        register(&mut jobs);
        karat_jobs::testing::install(&mut ctx, &jobs);
        ctx.ext.insert(a9);
        Some((ctx, cache))
    }

    async fn seed(ctx: &mut Ctx, g: &Json) {
        for stmt in g["seed_sql"].as_array().unwrap() {
            karat_db::execute(&mut ctx.db, stmt.as_str().unwrap(), &[])
                .await
                .unwrap();
        }
    }

    async fn page(ctx: &mut Ctx, name: &str) -> Json {
        desktop_page(ctx, &json!({ "name": name })).await.unwrap()
    }

    async fn onboarding_row(ctx: &mut Ctx, name: &str) -> (i64, String) {
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `is_complete`, `modified_by` FROM `tabModule Onboarding` WHERE `name` = ?",
            &[Value::from(name)],
        )
        .await
        .unwrap();
        let r = &rows[0];
        (
            r.get("is_complete").unwrap().to_json().as_i64().unwrap(),
            py_str(r.get("modified_by").unwrap()),
        )
    }

    fn job_kwargs(name: &str, modified: &str) -> Map<String, Json> {
        let mut m = Map::new();
        m.insert("name".into(), json!(name));
        m.insert("modified".into(), json!(modified));
        m
    }

    /// S-DESK-05 (c): onboarding di `get_desktop_page` sama dengan golden OE untuk user_limited (hanya onboarding
    /// ber-role KT User, tanpa enqueue) dan Administrator (onboarding terbuka 9 langkah: Create Entry dengan
    /// `route_options`, submittable, User, `can_import`; View Report; Update Settings `1` dan `%`; Complete Onboarding
    /// dengan `module`; langkah dilewati); onboarding siap meng-enqueue `mark_as_completed` after-commit; onboarding
    /// selesai, tidak ada, dan tanpa role tidak tampil. Job: `is_complete` 1, Version `["is_complete", 0, true]`,
    /// `modified` lama -> TimestampMismatchError, onboarding tanpa `allow_roles` -> MandatoryError seperti oracle.
    #[tokio::test]
    async fn onboarding_desktop_page_golden_oe_db() {
        let Some((mut ctx, cache)) = db_ctx_as("user_limited@example.com").await else {
            eprintln!("KARAT_TEST_SITES atau Redis Karat tidak tersedia, dilewati");
            return;
        };
        let g = golden();
        seed(&mut ctx, &g).await;
        if !ctx.system_settings.truthy("enable_onboarding") {
            ctx.db.rollback_and_chain().await.unwrap();
            cache.delete_pattern("*").await.unwrap();
            panic!("snapshot tanpa System Settings.enable_onboarding");
        }

        // user_limited: hanya s10ob-onb-kt; onboarding siap (role KT Manager) tidak diperiksa, jadi tanpa enqueue.
        let out = page(&mut ctx, "s10ob-ws").await;
        assert_eq!(out["onboardings"], g["user_limited"]);
        assert_eq!(ctx.db.after_commit_queue().pending_len(), 0);

        // Administrator: s10ob-onb-open dan s10ob-onb-kt; s10ob-onb-done dan s10ob-onb-norole meng-enqueue job.
        ctx.set_user("Administrator", Some("System User".into()));
        let out = page(&mut ctx, "s10ob-ws").await;
        assert_eq!(out["onboardings"], g["administrator"]);
        assert_eq!(ctx.db.after_commit_queue().pending_len(), 2);

        // Job (dijalankan langsung di transaksi uji, user Administrator seperti `user` envelope).
        let done = "s10ob-onb-done";
        let e = mark_as_completed_job(&mut ctx, job_kwargs(done, "2026-12-01 10:00:00.000001"))
            .await
            .unwrap_err();
        assert_eq!(e.exc, ExcType::TimestampMismatchError);
        assert_eq!(onboarding_row(&mut ctx, done).await.0, 0);
        mark_as_completed_job(&mut ctx, job_kwargs(done, "2026-12-01 10:00:01.200002"))
            .await
            .unwrap();
        assert_eq!(
            onboarding_row(&mut ctx, done).await,
            (1, "Administrator".to_owned())
        );
        let versions = karat_db::sql(
            &mut ctx.db,
            "SELECT `data` FROM `tabVersion` WHERE `ref_doctype` = 'Module Onboarding' AND `docname` = ?",
            &[Value::from(done)],
        )
        .await
        .unwrap();
        assert_eq!(versions.len(), 1);
        let data: Json = serde_json::from_str(&py_str(versions[0].get("data").unwrap())).unwrap();
        assert_eq!(data, g["version_data"]);
        let norole = "s10ob-onb-norole";
        let e = mark_as_completed_job(&mut ctx, job_kwargs(norole, "2026-12-01 10:00:01.200006"))
            .await
            .unwrap_err();
        assert_eq!(e.exc, ExcType::MandatoryError);
        assert_eq!(Json::String(e.message.clone()), g["job_error_norole"]);

        // Sesudah job: hasil sama (oracle: panggilan kedua identik), hanya s10ob-onb-norole yang di-enqueue lagi.
        let before = ctx.db.after_commit_queue().pending_len();
        let out = page(&mut ctx, "s10ob-ws").await;
        let after = ctx.db.after_commit_queue().pending_len();
        ctx.db.rollback_and_chain().await.unwrap();
        cache.delete_pattern("*").await.unwrap();
        assert_eq!(out["onboardings"], g["administrator"]);
        assert_eq!(after - before, 1);
    }

    /// Onboarding Step yang dirujuk tidak ada: DoesNotExistError dari `get_onboardings` (tanpa `handle_not_exist`)
    /// -> `{}`, pesan `not found` tetap di message_log, satu Error Log "Workspace Missing" (golden OE).
    #[tokio::test]
    async fn onboarding_langkah_hilang_workspace_missing_db() {
        let Some((mut ctx, cache)) = db_ctx_as("Administrator").await else {
            eprintln!("KARAT_TEST_SITES atau Redis Karat tidak tersedia, dilewati");
            return;
        };
        let g = golden();
        seed(&mut ctx, &g).await;
        let out = page(&mut ctx, "s10ob-ws-bad").await;
        let msgs: Vec<Json> = ctx.message_log.iter().map(|m| m.message.clone()).collect();
        // `tabError Log` MyISAM bertahan sesudah rollback: ambil lalu hapus.
        let params = [
            Value::from("Workspace Missing"),
            Value::from("%Onboarding Step s10ob-hilang not found%"),
        ];
        let where_ = "FROM `tabError Log` WHERE `method` = ? AND `error` LIKE ?";
        let logs = karat_db::sql(&mut ctx.db, &format!("SELECT `name` {where_}"), &params)
            .await
            .unwrap();
        karat_db::execute(&mut ctx.db, &format!("DELETE {where_}"), &params)
            .await
            .unwrap();
        ctx.db.rollback_and_chain().await.unwrap();
        cache.delete_pattern("*").await.unwrap();
        assert_eq!(out, g["bad_message"]);
        assert_eq!(Json::Array(msgs), g["bad_server_messages"]);
        assert_eq!(logs.len(), 1);
    }

    #[test]
    fn allowed_roles_selalu_memuat_system_manager() {
        let mut doc = Document::new(MODULE_ONBOARDING);
        assert_eq!(allowed_roles(&doc), vec![IMPLICIT_ROLE.to_owned()]);
        let mut row = Document::new("Onboarding Permission");
        row.set("role", "KT User");
        let mut none = Document::new("Onboarding Permission");
        none.set("role", Value::Null);
        let mut sm = Document::new("Onboarding Permission");
        sm.set("role", IMPLICIT_ROLE);
        doc.children
            .insert("allow_roles".into(), vec![row, none, sm]);
        assert_eq!(
            allowed_roles(&doc),
            vec!["KT User".to_owned(), IMPLICIT_ROLE.to_owned()]
        );
    }
}
