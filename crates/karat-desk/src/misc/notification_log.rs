//! `frappe/desk/doctype/notification_log/notification_log.py:get_notification_logs` (docs/m1/misc-realtime.md
//! §2.3, §4.3). Dipanggil `ui/notifications/notifications.js:NotificationsView.make` (`limit=20`) dari sidebar di
//! setiap halaman Desk dan dari popover halaman desktop.
//!
//! M5 S19 (FR-DESK-7, `docs/m5/timeline.md` 2.10): baca notifikasi `mark_as_read`, `mark_all_as_read`
//! (`_mark_as_read`: `set_value("Notification Log", {..., for_user: sesi, read: 0}, "read", 1, update_modified=False)`,
//! dilewati saat `frappe.flags.read_only`), `trigger_indicator_hide` (realtime `indicator_hide` ke user sesi), dan
//! `notification_settings.py:set_seen_value` (A3; panel lonceng `notifications.js` menulis `seen` user sesi, argumen
//! `user` diabaikan).
//!
//! R0B-1 (K-M5-8): `frappe/desk/doctype/event/event.py:get_events` (tab Events panel lonceng, `GET` dengan
//! `start = end = hari ini`; `@http_cache(max_age=300, stale_while_revalidate=3600)`): query kandidat Event (Public,
//! milik user, atau DocShare), resolusi event berulang (Daily/Weekly/Monthly/Quarterly/Yearly/Half Yearly), field
//! hari dibuang. `filters` tidak kosong (`get_filters_cond`) dan teks tanggal non-ISO (`dateutil`) dijawab D-4.

use crate::boot::query::row_json;
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult, Value};
use karat_db::query::{DatabaseQuery, ExecuteArgs};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::{Map, Value as Json, json};
use time::{Date, Duration, Month, PrimitiveDateTime};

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

/// `filters: str | list | dict[str, Any] | None`.
const EVENT_FILTERS: &[karat_http::registry::Atom] = &[
    karat_http::registry::Atom::Str,
    karat_http::registry::Atom::List,
    karat_http::registry::Atom::DictStrAny,
    karat_http::registry::Atom::None,
];

const GET_EVENTS: &str = "frappe.desk.doctype.event.event.get_events";
/// `@http_cache(max_age=5 * 60, stale_while_revalidate=60 * 60)`.
const EVENTS_CACHE_CONTROL: &str = "private,max-age=300,stale-while-revalidate=3600";
const WEEKDAYS: [&str; 7] = [
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];

/// `getdate(v)` untuk argumen `start`/`end` (`str | date`): kosong = hari ini (zona System Settings),
/// `0001-01-01...`/`0000-00-00...` = None, `date.fromisoformat` atau `datetime.fromisoformat`; teks lain D-4.
fn getdate_arg(ctx: &Ctx, v: Option<&Json>) -> FrappeResult<Option<Date>> {
    let s = match v {
        None | Some(Json::Null) => return Ok(Some(ctx.now()?.date())),
        Some(Json::String(s)) => s.as_str(),
        Some(other) => {
            return Err(FrappeError::new(
                karat_core::ExcType::TypeError,
                format!("getdate: {other}"),
            ));
        }
    };
    if s.is_empty() {
        return Ok(Some(ctx.now()?.date()));
    }
    if s.starts_with("0001-01-01") || s.starts_with("0000-00-00") {
        return Ok(None);
    }
    if let Some(d) = karat_db::query::dates::parse_iso_date(s) {
        return Ok(Some(d));
    }
    match karat_doc::validate::parse_iso_datetime(s) {
        Some(
            karat_doc::validate::PyDatetime::Naive(dt)
            | karat_doc::validate::PyDatetime::Aware(dt, _),
        ) => Ok(Some(dt.date())),
        // STUB S-DOC-15: `getdate` `get_events` untuk teks tanggal non-ISO (`dateutil.parser.parse`).
        None => Err(FrappeError::not_implemented(format!(
            "get_events getdate untuk {s:?} (dateutil)"
        ))),
    }
}

fn add_days(d: Date, n: i64) -> FrappeResult<Date> {
    d.checked_add(Duration::days(n)).ok_or_else(|| {
        FrappeError::new(
            karat_core::ExcType::OverflowError,
            "date value out of range",
        )
    })
}

/// `add_months(d, n)` (`relativedelta(months=n)`: hari dipotong ke akhir bulan).
fn add_months(d: Date, n: i64) -> FrappeResult<Date> {
    let total = i64::from(d.year()) * 12 + i64::from(u8::from(d.month())) - 1 + n;
    let year = i32::try_from(total.div_euclid(12))
        .map_err(|_| FrappeError::new(karat_core::ExcType::ValueError, "year out of range"))?;
    let month = u8::try_from(total.rem_euclid(12) + 1).unwrap_or(1);
    let month = Month::try_from(month)
        .map_err(|_| FrappeError::new(karat_core::ExcType::ValueError, "month out of range"))?;
    let day = d.day().min(month.length(year));
    Date::from_calendar_date(year, month, day)
        .map_err(|_| FrappeError::new(karat_core::ExcType::ValueError, "year is out of range"))
}

/// `month_diff(ed, st)`: `(ed.year - st.year) * 12 + ed.month - st.month + 1`.
fn month_diff(ed: Date, st: Date) -> i64 {
    (i64::from(ed.year()) - i64::from(st.year())) * 12 + i64::from(u8::from(ed.month()))
        - i64::from(u8::from(st.month()))
        + 1
}

fn as_datetime(v: Option<&Value>) -> Option<PrimitiveDateTime> {
    match v {
        Some(Value::Datetime(dt)) => Some(*dt),
        Some(Value::Date(d)) => Some(PrimitiveDateTime::new(*d, time::Time::MIDNIGHT)),
        _ => None,
    }
}

fn as_date(v: Option<&Value>) -> Option<Date> {
    match v {
        Some(Value::Date(d)) => Some(*d),
        Some(Value::Datetime(dt)) => Some(dt.date()),
        _ => None,
    }
}

type EventRow = indexmap::IndexMap<String, Value>;

/// Rentang dan hasil resolusi `get_events`.
struct Resolver {
    start: Date,
    end: Date,
    out: Vec<EventRow>,
}

impl Resolver {
    /// `resolve_event(e, target_date, repeat_till)`.
    fn resolve(&mut self, e: &EventRow, target: Date, repeat_till: Date) -> FrappeResult<()> {
        let truthy = |k: &str| e.get(k).is_some_and(karat_doc::pyval::truthy);
        let weekly = matches!(e.get("repeat_on"), Some(Value::Str(s)) if s == "Weekly");
        let wd = WEEKDAYS[usize::from(target.weekday().number_days_from_monday())];
        if weekly && !truthy(wd) {
            return Ok(());
        }
        let Some(starts_on) = as_datetime(e.get("starts_on")) else {
            return Err(FrappeError::new(
                karat_core::ExcType::AttributeError,
                "'NoneType' object has no attribute 'date'",
            ));
        };
        if !(starts_on.date() <= target
            && target >= self.start
            && target <= self.end
            && target <= repeat_till)
        {
            return Ok(());
        }
        let ends_on = as_datetime(e.get("ends_on"));
        let ends_on_date = match ends_on {
            // `timedelta.days` dibulatkan ke bawah.
            Some(en) => Some(add_days(
                target,
                (en - starts_on).whole_seconds().div_euclid(86_400),
            )?),
            None => None,
        };
        let e_repeat_till = as_date(e.get("repeat_till"));
        if let (Some(eod), Some(rt)) = (ends_on_date, e_repeat_till)
            && (eod > rt || eod < self.start)
        {
            return Ok(());
        }
        let mut new_event = e.clone();
        new_event.insert(
            "original_starts_on".to_owned(),
            e.get("starts_on").cloned().unwrap_or(Value::Null),
        );
        new_event.insert(
            "original_ends_on".to_owned(),
            e.get("ends_on").cloned().unwrap_or(Value::Null),
        );
        new_event.insert(
            "starts_on".to_owned(),
            Value::Datetime(PrimitiveDateTime::new(target, starts_on.time())),
        );
        let new_ends = match (ends_on_date, ends_on) {
            (Some(d), Some(en)) => Value::Datetime(PrimitiveDateTime::new(d, en.time())),
            _ => Value::Null,
        };
        new_event.insert("ends_on".to_owned(), new_ends);
        self.out.push(new_event);
        Ok(())
    }

    /// Loop `for e in event_candidates` untuk satu event berulang.
    fn repeating(&mut self, e: &EventRow) -> FrappeResult<()> {
        let e_repeat_till = as_date(e.get("repeat_till"));
        if let Some(rt) = e_repeat_till
            && rt < self.start
        {
            return Ok(());
        }
        let repeat_till = match e_repeat_till {
            Some(rt) => rt,
            None => Date::from_calendar_date(3000, Month::January, 1)
                .map_err(|_| FrappeError::internal("tanggal 3000-01-01"))?,
        };
        let repeat_on = match e.get("repeat_on") {
            Some(Value::Str(s)) => s.clone(),
            _ => String::new(),
        };
        let first = || -> FrappeResult<Date> {
            as_datetime(e.get("starts_on"))
                .map(|d| d.date())
                .ok_or_else(|| {
                    FrappeError::new(
                        karat_core::ExcType::AttributeError,
                        "'NoneType' object has no attribute 'date'",
                    )
                })
        };
        match repeat_on.as_str() {
            "Daily" | "Weekly" => {
                let mut target = self.start;
                while target <= self.end {
                    self.resolve(e, target, repeat_till)?;
                    target = add_days(target, 1)?;
                }
            }
            "Monthly" | "Quarterly" | "Half Yearly" | "Yearly" => {
                let step: i64 = match repeat_on.as_str() {
                    "Monthly" => 1,
                    "Quarterly" => 3,
                    "Half Yearly" => 6,
                    _ => 12,
                };
                let first = first()?;
                let diff = month_diff(self.start, first);
                // Monthly: `month_diff - 1`; lainnya `month_diff // step` (pembagian lantai Python).
                let jump = if step == 1 {
                    diff - 1
                } else {
                    diff.div_euclid(step) * step
                };
                let mut target = add_months(first, jump)?;
                while target <= self.end {
                    self.resolve(e, target, repeat_till)?;
                    target = add_months(target, step)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// `get_events(start, end, user=None, for_reminder=False, filters=None)` (`event.py` 342-525).
fn get_events<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let start = getdate_arg(ctx, args.get("start"))?;
        let end = getdate_arg(ctx, args.get("end"))?;
        let caller = ctx.user.clone();
        let user_arg = args
            .str("user")
            .filter(|u| !u.is_empty())
            .map(str::to_owned);
        let target_user = user_arg.clone().unwrap_or_else(|| caller.clone());
        if let Some(u) = &user_arg
            && u != &caller
        {
            karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
        }
        let filters = match args.get("filters") {
            Some(Json::String(s)) => karat_meta::user_settings::json_loads_stdlib(s)?,
            Some(other) => other.clone(),
            None => Json::Null,
        };
        if karat_core::pystr::truthy(&filters) {
            // STUB S-HTTP-02: `get_events` dengan `filters` tidak kosong (`get_filters_cond("Event", filters, [])`).
            return Err(FrappeError::not_implemented(
                "get_events dengan filters (get_filters_cond)",
            ));
        }
        let reminder = if args.truthy("for_reminder") {
            "AND `tabEvent`.`send_reminder` = 1"
        } else {
            ""
        };
        let sql = format!(
            "SELECT `tabEvent`.`name`, `tabEvent`.`subject`, `tabEvent`.`description`, `tabEvent`.`color`,              `tabEvent`.`starts_on`, `tabEvent`.`ends_on`, `tabEvent`.`owner`, `tabEvent`.`all_day`,              `tabEvent`.`event_type`, `tabEvent`.`repeat_this_event`, `tabEvent`.`repeat_on`,              `tabEvent`.`repeat_till`, `tabEvent`.`monday`, `tabEvent`.`tuesday`, `tabEvent`.`wednesday`,              `tabEvent`.`thursday`, `tabEvent`.`friday`, `tabEvent`.`saturday`, `tabEvent`.`sunday`              FROM `tabEvent` WHERE (                ((date(`tabEvent`.`starts_on`) BETWEEN date(?) AND date(?))                 OR (date(`tabEvent`.`ends_on`) BETWEEN date(?) AND date(?))                 OR (date(`tabEvent`.`starts_on`) <= date(?) AND date(`tabEvent`.`ends_on`) >= date(?)))                OR (date(`tabEvent`.`starts_on`) <= date(?) AND `tabEvent`.`repeat_this_event` = 1                 AND coalesce(`tabEvent`.`repeat_till`, '3000-01-01') > date(?))              ) {reminder}              AND (`tabEvent`.`event_type` = 'Public' OR `tabEvent`.`owner` = ?                OR EXISTS(SELECT `tabDocShare`.`name` FROM `tabDocShare` WHERE `tabDocShare`.`share_doctype` = 'Event'                  AND `tabDocShare`.`share_name` = `tabEvent`.`name` AND `tabDocShare`.`user` = ?))              AND `tabEvent`.`status` = 'Open' ORDER BY `tabEvent`.`starts_on`"
        );
        let sv = start.map_or(Value::Null, Value::Date);
        let ev = end.map_or(Value::Null, Value::Date);
        let uv = Value::from(target_user.as_str());
        let params = [
            sv.clone(),
            ev.clone(),
            sv.clone(),
            ev.clone(),
            sv.clone(),
            ev,
            sv.clone(),
            sv,
            uv.clone(),
            uv,
        ];
        let rows = karat_db::sql(&mut ctx.db, &sql, &params).await?;
        let mut out = Vec::new();
        if let (Some(start), Some(end)) = (start, end) {
            let mut r = Resolver {
                start,
                end,
                out: Vec::new(),
            };
            for e in rows {
                if !e
                    .get("repeat_this_event")
                    .is_some_and(karat_doc::pyval::truthy)
                {
                    r.out.push(e);
                    continue;
                }
                r.repeating(&e)?;
            }
            out = r.out;
        } else if !rows.is_empty() {
            // `date(NULL)` tidak pernah cocok; baris di sini mustahil, tetap fail-closed.
            return Err(FrappeError::internal(
                "get_events tanpa tanggal mengembalikan baris",
            ));
        }
        let events: Vec<Json> = out
            .into_iter()
            .map(|mut e| {
                for wd in WEEKDAYS {
                    e.shift_remove(wd);
                }
                Json::Object(e.into_iter().map(|(k, v)| (k, v.to_json())).collect())
            })
            .collect();
        if ctx.request.method == "GET" && ctx.request.path.contains(GET_EVENTS) {
            ctx.response_headers.insert(
                axum::http::header::CACHE_CONTROL,
                axum::http::HeaderValue::from_static(EVENTS_CACHE_CONTROL),
            );
        }
        Ok(Some(Json::Array(events)))
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(MethodSpec::new(GET_EVENTS, get_events).params(&[
        Param::required("start", ParamType::Str),
        Param::required("end", ParamType::Str),
        Param::optional("user", ParamType::Str),
        Param::with_default("for_reminder", ParamType::Bool),
        Param::optional("filters", ParamType::Union(EVENT_FILTERS)),
    ]));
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

#[cfg(test)]
mod event_tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use time::macros::{date, datetime};

    #[test]
    fn tambah_bulan_dipotong() {
        assert_eq!(
            add_months(date!(2026 - 01 - 31), 1).unwrap(),
            date!(2026 - 02 - 28)
        );
        assert_eq!(
            add_months(date!(2024 - 01 - 31), 1).unwrap(),
            date!(2024 - 02 - 29)
        );
        assert_eq!(
            add_months(date!(2026 - 12 - 15), 1).unwrap(),
            date!(2027 - 01 - 15)
        );
        assert_eq!(
            add_months(date!(2026 - 03 - 15), -3).unwrap(),
            date!(2025 - 12 - 15)
        );
        assert_eq!(
            add_months(date!(2024 - 02 - 29), 12).unwrap(),
            date!(2025 - 02 - 28)
        );
        assert_eq!(month_diff(date!(2026 - 12 - 01), date!(2026 - 10 - 31)), 3);
        assert_eq!(month_diff(date!(2026 - 01 - 01), date!(2026 - 03 - 01)), -1);
    }

    fn ev(repeat_on: &str, starts: PrimitiveDateTime, ends: Option<PrimitiveDateTime>) -> EventRow {
        let mut e = EventRow::new();
        e.insert("name".to_owned(), Value::from("e1"));
        e.insert("starts_on".to_owned(), Value::Datetime(starts));
        e.insert(
            "ends_on".to_owned(),
            ends.map_or(Value::Null, Value::Datetime),
        );
        e.insert("repeat_this_event".to_owned(), Value::Int(1));
        e.insert("repeat_on".to_owned(), Value::from(repeat_on));
        e.insert("repeat_till".to_owned(), Value::Null);
        for (i, wd) in WEEKDAYS.iter().enumerate() {
            e.insert((*wd).to_owned(), Value::Int(i64::from(i == 2)));
        }
        e
    }

    #[test]
    fn resolusi_berulang() {
        let mut r = Resolver {
            start: date!(2026 - 12 - 14),
            end: date!(2026 - 12 - 20),
            out: Vec::new(),
        };
        // Daily: setiap hari di rentang, durasi 1 jam dipertahankan.
        r.repeating(&ev(
            "Daily",
            datetime!(2026 - 12 - 01 09:00),
            Some(datetime!(2026 - 12 - 01 10:00)),
        ))
        .unwrap();
        assert_eq!(r.out.len(), 7);
        assert_eq!(
            r.out[0].get("starts_on"),
            Some(&Value::Datetime(datetime!(2026 - 12 - 14 09:00)))
        );
        assert_eq!(
            r.out[0].get("original_starts_on"),
            Some(&Value::Datetime(datetime!(2026 - 12 - 01 09:00)))
        );
        r.out.clear();
        // Weekly: hanya hari yang dicentang (Rabu = 16 Des 2026).
        r.repeating(&ev("Weekly", datetime!(2026 - 12 - 01 09:00), None))
            .unwrap();
        assert_eq!(r.out.len(), 1);
        assert_eq!(
            r.out[0].get("starts_on"),
            Some(&Value::Datetime(datetime!(2026 - 12 - 16 09:00)))
        );
        assert_eq!(r.out[0].get("ends_on"), Some(&Value::Null));
        r.out.clear();
        // Monthly: tanggal 15 tiap bulan.
        r.repeating(&ev("Monthly", datetime!(2026 - 10 - 15 08:00), None))
            .unwrap();
        assert_eq!(r.out.len(), 1);
        r.out.clear();
        // Yearly: 18 Des tahun lalu.
        r.repeating(&ev("Yearly", datetime!(2025 - 12 - 18 08:00), None))
            .unwrap();
        assert_eq!(r.out.len(), 1);
        r.out.clear();
        // repeat_till sebelum start: dilewati.
        let mut e = ev("Daily", datetime!(2026 - 12 - 01 09:00), None);
        e.insert("repeat_till".to_owned(), Value::Date(date!(2026 - 12 - 10)));
        r.repeating(&e).unwrap();
        assert!(r.out.is_empty());
    }
}
