//! `install_fixtures.py:install`: Gender, Salutation, and the Global Search DocType list.
//!
//! The `sync_dashboards()` at the end upstream is not called: `install_app` has already run it for every app
//! (`installer.py:install_app`), and a second call skips all files because `modified` in the DB is not older
//! (K-M6-42; test `m6s17_setup_wizard_db` of `karat-cli`).

use super::stages::get_single;
use karat_core::realtime::{PublishMode, RealtimeMsg};
use karat_core::{Ctx, FrappeError, FrappeResult, Value};
use karat_doc::DocState;
use karat_doc::global_search_settings::{DOCTYPE, TABLE};
use serde_json::{Value as Json, json};
use std::collections::HashSet;

const GENDERS: [&str; 7] = [
    "Male",
    "Female",
    "Other",
    "Transgender",
    "Genderqueer",
    "Non-Conforming",
    "Prefer not to say",
];

const SALUTATIONS: [&str; 9] = [
    "Mr", "Ms", "Mx", "Dr", "Mrs", "Madam", "Miss", "Master", "Prof",
];

pub async fn install(ctx: &mut Ctx) -> FrappeResult<()> {
    for name in GENDERS {
        insert_if_missing(ctx, "Gender", "gender", name).await?;
    }
    for name in SALUTATIONS {
        insert_if_missing(ctx, "Salutation", "salutation", name).await?;
    }
    update_global_search_doctypes(ctx).await
}

/// `doc.insert(ignore_permissions=True, ignore_if_duplicate=True)`.
async fn insert_if_missing(
    ctx: &mut Ctx,
    doctype: &str,
    field: &str,
    name: &str,
) -> FrappeResult<()> {
    let mut st = DocState::new_doc(ctx, doctype).await?;
    st.doc.set(field, Value::from(name));
    st.flags.ignore_permissions = true;
    karat_doc::lifecycle::insert_with(ctx, &mut st, true).await
}

/// `global_search_settings.py:update_global_search_doctypes`: the contents of every app's `global_search_doctypes`
/// hook for the active domains and `Default`, limited to DocTypes that exist.
pub async fn update_global_search_doctypes(ctx: &mut Ctx) -> FrappeResult<()> {
    show_message(ctx, 1, "Fetching default Global Search documents.").await;
    let site = ctx.site.clone();
    let apps = karat_db::globals::installed_apps(&site, &mut ctx.db).await?;
    let mut domains = karat_perm::boot::active_domains(ctx).await?;
    domains.retain(|d| !d.is_empty());
    domains.push("Default".to_owned());
    let mut allowed: Vec<String> = Vec::new();
    for app in apps.iter().filter(|a| !a.is_empty()) {
        let hooks = karat_sdk::hooks::app_hooks(app).map_err(FrappeError::internal)?;
        let Some(by_domain) = hooks.get("global_search_doctypes") else {
            continue;
        };
        for domain in &domains {
            for item in by_domain
                .get(domain)
                .and_then(Json::as_array)
                .into_iter()
                .flatten()
            {
                let Some(doctype) = item.get("doctype").and_then(Json::as_str) else {
                    continue;
                };
                let at = item
                    .get("index")
                    .and_then(Json::as_u64)
                    .and_then(|i| usize::try_from(i).ok())
                    .unwrap_or(allowed.len())
                    .min(allowed.len());
                allowed.insert(at, doctype.to_owned());
            }
        }
    }
    let rows = karat_db::sql(&mut ctx.db, "SELECT `name` FROM `tabDocType`", &[]).await?;
    let known: HashSet<&str> = rows
        .iter()
        .filter_map(|r| r.get("name").and_then(Value::as_str))
        .collect();
    allowed.retain(|dt| known.contains(dt.as_str()));

    show_message(ctx, 2, "Setting up Global Search documents.").await;
    let mut st = get_single(ctx, DOCTYPE).await?;
    st.doc.children.insert(TABLE.to_owned(), Vec::new());
    let metas = st.metas.clone();
    for doctype in allowed {
        let row = Value::Json(json!({ "document_type": doctype }));
        karat_doc::child::append(&mut st.doc, &metas, TABLE, row)?;
    }
    st.flags.ignore_permissions = true;
    karat_doc::lifecycle::save(ctx, &mut st).await?;
    show_message(ctx, 3, "Global Search Documents have been reset.").await;
    Ok(())
}

/// `show_message(progress, msg)`.
async fn show_message(ctx: &mut Ctx, progress: i64, msg: &str) {
    let data = json!({ "progress": progress, "total": 3, "msg": msg });
    let msg = RealtimeMsg::new("global_search_settings", data).user(ctx.user.clone());
    karat_http::bridge::publish_realtime(ctx, msg, PublishMode::Now).await;
}
