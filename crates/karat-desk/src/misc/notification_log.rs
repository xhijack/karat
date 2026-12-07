//! `frappe/desk/doctype/notification_log/notification_log.py:get_notification_logs` (docs/m1/misc-realtime.md
//! §2.3, §4.3). Dipanggil `ui/notifications/notifications.js:NotificationsView.make` (`limit=20`) dari sidebar di
//! setiap halaman Desk dan dari popover halaman desktop.

use crate::boot::query::row_json;
use karat_core::{BoxFuture, Ctx, FrappeResult, Value};
use karat_db::query::{DatabaseQuery, ExecuteArgs, permitted_fields};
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
        // `frappe.db.get_list` = `frappe.get_list` (dengan permission). Hook `permission_query_conditions`
        // Notification Log mengembalikan None untuk Administrator; user lain berhenti di D-4 mesin query (S-QUERY-01).
        let meta = karat_meta::get_meta(ctx, DOCTYPE).await?;
        let columns = karat_meta::schema::table_columns(ctx, DOCTYPE).await?;
        let user = ctx.user.clone();
        let query = DatabaseQuery {
            doctype: DOCTYPE,
            meta: &meta,
            columns: &columns,
            session_user: &user,
        };
        // `fields=["*"]` diekspansi menjadi field yang diizinkan (`database/query.py`: `list(permitted_fields_set)`,
        // urutan set Python). Karat memakai urutan `get_permitted_fields` (DEV-14), sama dengan reportview.
        let fields: Vec<Json> = permitted_fields(&meta, DOCTYPE)
            .into_iter()
            .map(Json::String)
            .collect();
        let exec = ExecuteArgs::new()
            .set("fields", Json::Array(fields))
            .set("filters", Json::Object(filters))
            .set("limit", limit)
            .set("order_by", json!("creation desc"));
        let rows = query.execute(&mut ctx.db, &exec).await?;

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

pub fn register(reg: &mut Registry) {
    reg.method(MethodSpec::new(METHOD, get_notification_logs).params(&[
        Param::with_default("limit", ParamType::Int),
        Param::optional("read", ParamType::Int),
    ]));
}
