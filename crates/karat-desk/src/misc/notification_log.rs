//! `frappe/desk/doctype/notification_log/notification_log.py:get_notification_logs` (docs/m1/misc-realtime.md
//! §2.3, §4.3). Dipanggil `ui/notifications/notifications.js:NotificationsView.make` (`limit=20`) dari sidebar di
//! setiap halaman Desk dan dari popover halaman desktop.
//!
//! M5 S19 (FR-DESK-7, `docs/m5/timeline.md` 2.10): baca notifikasi `mark_as_read`, `mark_all_as_read`
//! (`_mark_as_read`: `set_value("Notification Log", {..., for_user: sesi, read: 0}, "read", 1, update_modified=False)`,
//! dilewati saat `frappe.flags.read_only`), `trigger_indicator_hide` (realtime `indicator_hide` ke user sesi), dan
//! `notification_settings.py:set_seen_value` (A3; panel lonceng `notifications.js` menulis `seen` user sesi, argumen
//! `user` diabaikan).

use crate::boot::query::row_json;
use karat_core::{BoxFuture, Ctx, FrappeResult, Value};
use karat_db::query::{DatabaseQuery, ExecuteArgs};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::{Map, Value as Json, json};

/// Path method.
pub const METHOD: &str =
    "frappe.desk.doctype.notification_log.notification_log.get_notification_logs";

const DOCTYPE: &str = "Notification Log";

/// `get_notification_logs(limit: int = 20, read: int | None = None)`.
fn get_notification_logs<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let limit = args.get("limit").cloned().unwrap_or(json!(20));
        // Administrator pun hanya membaca log miliknya (`for_user = session.user`).
        let mut filters = Map::new();
        filters.insert("for_user".into(), Json::String(ctx.user.clone()));
        if let Some(read) = args.get("read").filter(|v| !v.is_null()) {
            filters.insert("read".into(), read.clone());
        }
        // `frappe.db.get_list` = `frappe.get_list` (dengan permission, session user): hook
        // `permission_query_conditions` Notification Log (`for_user = user`, Administrator tanpa kondisi) lewat
        // `karat-perm`. `fields=["*"]` diekspansi mesin dari field yang diizinkan (`database/query.py`:
        // `list(permitted_fields_set)`, urutan set Python); Karat memakai urutan `get_permitted_fields` (DEV-14).
        let exec = ExecuteArgs::new()
            .set("fields", json!(["*"]))
            .set("filters", Json::Object(filters))
            .set("limit", limit)
            .set("order_by", json!("creation desc"));
        let rows = DatabaseQuery { doctype: DOCTYPE }
            .execute_dicts(&mut karat_perm::PermEnv::new(ctx, None), &exec)
            .await?;

        // `users = [*set(log.from_user ...)]`: urutan set Python tidak stabil; Karat memakai urutan kemunculan
        // (DEV-14).
        let mut users: Vec<Option<String>> = Vec::new();
        for row in &rows {
            let u = match row.get("from_user") {
                Some(Value::Str(s)) => Some(s.clone()),
                _ => None,
            };
            if !users.contains(&u) {
                users.push(u);
            }
        }
        let mut user_info = Map::new();
        for u in users.into_iter().flatten() {
            add_user_info(ctx, &u, &mut user_info).await?;
        }
        let logs: Vec<Json> = rows.iter().map(|r| Json::Object(row_json(r))).collect();
        Ok(Some(json!({
            "notification_logs": logs,
            "user_info": Json::Object(user_info),
        })))
    })
}

/// `utils/__init__.py:add_user_info(user, user_info)` untuk satu user: `frappe.get_all("User",
/// {"name": ("in", missing)}, ["full_name", "user_image", "name", "email", "time_zone"])`, lalu
/// `user_info.setdefault(info.name, {}).update(fullname=full_name or name, image, name, email, time_zone)`.
async fn add_user_info(
    ctx: &mut Ctx,
    user: &str,
    user_info: &mut Map<String, Json>,
) -> FrappeResult<()> {
    if user.is_empty() || user_info.contains_key(user) {
        return Ok(());
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `full_name`, `user_image`, `name`, `email`, `time_zone` FROM `tabUser` WHERE `name` IN (?)",
        &[Value::from(user)],
    )
    .await?;
    for row in rows {
        let get = |k: &str| row.get(k).map_or(Json::Null, Value::to_json);
        let name = get("name");
        let Some(key) = name.as_str().map(str::to_owned) else {
            continue;
        };
        let full_name = get("full_name");
        let fullname = if karat_core::pystr::truthy(&full_name) {
            full_name
        } else {
            name.clone()
        };
        let entry = user_info
            .entry(key)
            .or_insert_with(|| Json::Object(Map::new()));
        if let Json::Object(e) = entry {
            e.insert("fullname".into(), fullname);
            e.insert("image".into(), get("user_image"));
            e.insert("name".into(), name);
            e.insert("email".into(), get("email"));
            e.insert("time_zone".into(), get("time_zone"));
        }
    }
    Ok(())
}

const MARK_AS_READ: &str = "frappe.desk.doctype.notification_log.notification_log.mark_as_read";
const MARK_ALL_AS_READ: &str =
    "frappe.desk.doctype.notification_log.notification_log.mark_all_as_read";
const TRIGGER_INDICATOR_HIDE: &str =
    "frappe.desk.doctype.notification_log.notification_log.trigger_indicator_hide";
const SET_SEEN_VALUE: &str =
    "frappe.desk.doctype.notification_settings.notification_settings.set_seen_value";

/// `_mark_as_read(filters)`: `UPDATE tabNotification Log SET read=1 WHERE <filters> AND for_user=<sesi> AND read=0`
/// (tanpa `modified`).
async fn mark_read(ctx: &mut Ctx, name: Option<&str>) -> FrappeResult<()> {
    if ctx.flags.read_only {
        return Ok(());
    }
    let user = Value::from(ctx.user.as_str());
    match name {
        Some(n) => {
            karat_db::execute(
                &mut ctx.db,
                "UPDATE `tabNotification Log` SET `read` = 1 WHERE `name` = ? AND `for_user` = ? AND `read` = 0",
                &[Value::from(n), user],
            )
            .await?;
        }
        None => {
            karat_db::execute(
                &mut ctx.db,
                "UPDATE `tabNotification Log` SET `read` = 1 WHERE `for_user` = ? AND `read` = 0",
                &[user],
            )
            .await?;
        }
    }
    Ok(())
}

/// `mark_as_read(docname: str)`: `if docname: _mark_as_read({"name": str(docname)})`.
fn mark_as_read<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        if let Some(docname) = args.str("docname").filter(|d| !d.is_empty()) {
            let docname = docname.to_owned();
            mark_read(ctx, Some(&docname)).await?;
        }
        Ok(None)
    })
}

/// `mark_all_as_read()`: `_mark_as_read({})`.
fn mark_all_as_read<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        mark_read(ctx, None).await?;
        Ok(None)
    })
}

/// `trigger_indicator_hide()`: `frappe.publish_realtime("indicator_hide", user=frappe.session.user)` (message None ->
/// `{}`, langsung, bukan sesudah commit).
fn trigger_indicator_hide<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let msg = karat_core::realtime::RealtimeMsg::new("indicator_hide", json!({}))
            .user(ctx.user.as_str());
        karat_http::bridge::publish_realtime(ctx, msg, karat_core::realtime::PublishMode::Now)
            .await;
        Ok(None)
    })
}

/// `set_seen_value(value: int, user: str)` (`notification_settings.py` 190-195): `set_value("Notification Settings",
/// frappe.session.user, "seen", value, update_modified=False)`; dilewati saat `frappe.flags.read_only`.
fn set_seen_value<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        if ctx.flags.read_only {
            return Ok(None);
        }
        let value = args
            .get("value")
            .map(karat_doc::pyval::from_json)
            .unwrap_or(Value::Null);
        let user = Value::from(ctx.user.as_str());
        karat_db::execute(
            &mut ctx.db,
            "UPDATE `tabNotification Settings` SET `seen` = ? WHERE `name` = ?",
            &[value, user],
        )
        .await?;
        Ok(None)
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(MethodSpec::new(METHOD, get_notification_logs).params(&[
        Param::with_default("limit", ParamType::Int),
        Param::optional("read", ParamType::Int),
    ]));
    reg.method(
        MethodSpec::new(MARK_AS_READ, mark_as_read)
            .params(&[Param::required("docname", ParamType::Str)]),
    );
    reg.method(MethodSpec::new(MARK_ALL_AS_READ, mark_all_as_read));
    reg.method(MethodSpec::new(
        TRIGGER_INDICATOR_HIDE,
        trigger_indicator_hide,
    ));
    reg.method(MethodSpec::new(SET_SEEN_VALUE, set_seen_value).params(&[
        Param::required("value", ParamType::Int),
        Param::required("user", ParamType::Str),
    ]));
}
