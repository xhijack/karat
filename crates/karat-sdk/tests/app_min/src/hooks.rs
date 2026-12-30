//! Contents of `hooks.py` and the functions it points to.

use karat::{Ctx, DocState, Document, Event, ExcType, FrappeError, FrappeResult, HookFlow};
use karat::{Json, JsonMap, PermCond, Value, json};

pub fn hooks() -> Json {
    json!({
        "app_publisher": "Karat",
        "after_install": "app_min.hooks.prepare",
        "before_uninstall": "app_min.hooks.prepare",
        "extend_bootinfo": "app_min.hooks.boot",
        "on_login": "app_min.hooks.login",
        "has_permission": { "Min Note": "app_min.hooks.allowed" },
        "permission_query_conditions": { "Min Note": "app_min.hooks.condition" },
        "doc_events": { "KT Simple": { "validate": "app_min.hooks.mark" } },
        "scheduler_events": { "daily": ["app_min.hooks.daily"] },
        "add_to_apps_screen": [
            { "name": "app_min", "title": "App Min", "route": "/desk/min-note", "has_permission": "app_min.hooks.screen" },
            { "name": "archive", "title": "Archive Min", "route": "/desk/archive", "has_permission": "app_min.hooks.archive" },
        ],
    })
}

/// `after_install` and `before_uninstall`: panics when the process is asked to, after writing.
pub async fn prepare(ctx: &mut Ctx) -> FrappeResult<HookFlow> {
    if std::env::var_os("APP_MIN_PANIC").is_some() {
        let query =
            "UPDATE `tabKT Simple` SET `status` = 'Closed' WHERE `title` = 'app_min: panic'";
        karat::db::execute(ctx, query, &[]).await?;
        panic!("app_min setup failed");
    }
    Ok(HookFlow::Continue)
}

/// `extend_bootinfo`.
pub async fn boot(ctx: &mut Ctx, bootinfo: &mut JsonMap) -> FrappeResult<()> {
    bootinfo.insert("app_min".into(), json!({ "user": ctx.user }));
    Ok(())
}

/// `on_login`: one user is rejected so that the effect of the hook is visible from outside.
pub async fn login(ctx: &mut Ctx, user: &str) -> FrappeResult<()> {
    if user == "user_nonotif@example.com" {
        return Err(ctx.throw(ExcType::ValidationError, "app_min refuses login"));
    }
    Ok(())
}

/// `has_permission` of the first `add_to_apps_screen` entry; one user gets an error.
pub async fn screen(ctx: &mut Ctx) -> FrappeResult<bool> {
    if ctx.user == "user_follow@example.com" {
        return Err(ctx.throw(ExcType::ValidationError, "app_min screen failed"));
    }
    Ok(ctx.user != "user_perm@example.com")
}

/// `has_permission` of the second entry: always fails.
pub async fn archive(_: &mut Ctx) -> FrappeResult<bool> {
    let message = "app_min archive failed";
    Err(FrappeError::throw(ExcType::ValidationError, message))
}

/// `has_permission` of Min Note: the title "secret" is only for its owner.
pub async fn allowed(_: &mut Ctx, doc: &Document, _: &str, user: &str) -> FrappeResult<bool> {
    let is = |field: &str, value: &str| matches!(doc.get(field), Some(Value::Str(s)) if s == value);
    Ok(!is("title", "secret") || is("owner", user))
}

/// `permission_query_conditions` of Min Note: the list only contains the user's own documents.
pub async fn condition(_: &mut Ctx, user: &str, doctype: &str) -> FrappeResult<Option<PermCond>> {
    Ok(Some(PermCond::OwnerEq {
        table: format!("tab{doctype}"),
        user: user.to_owned(),
    }))
}

/// `doc_events` on a DocType of another app.
pub async fn mark(_: &mut Ctx, st: &mut DocState, _: Event) -> FrappeResult<Option<Json>> {
    if matches!(st.doc.get("title"), Some(Value::Str(s)) if s.starts_with("app_min")) {
        st.doc.set("qty", Value::Int(42));
    }
    Ok(None)
}

/// `scheduler_events.daily`.
pub async fn daily(_: &mut Ctx, _: JsonMap) -> FrappeResult<Option<Json>> {
    Ok(None)
}
