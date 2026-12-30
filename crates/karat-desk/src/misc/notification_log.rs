//! `frappe/desk/doctype/notification_log/notification_log.py:get_notification_logs` (docs/m1/misc-realtime.md
//! §2.3, §4.3). Called by `ui/notifications/notifications.js:NotificationsView.make` (`limit=20`) from the sidebar
//! on every Desk page and from the popover of the desktop page.
//!
//! M5 S19 (FR-DESK-7, `docs/m5/timeline.md` 2.10): reading notifications with `mark_as_read`, `mark_all_as_read`
//! (`_mark_as_read`: `set_value("Notification Log", {..., for_user: session, read: 0}, "read", 1,
//! update_modified=False)`, skipped when `frappe.flags.read_only`), `trigger_indicator_hide` (realtime
//! `indicator_hide` to the session user), and `notification_settings.py:set_seen_value` (A3; the bell panel in
//! `notifications.js` writes `seen` of the session user, the `user` argument is ignored).
//!
//! R0B-1 (K-M5-8): `frappe/desk/doctype/event/event.py:get_events` (the Events tab of the bell panel, `GET` with
//! `start = end = today`; `@http_cache(max_age=300, stale_while_revalidate=3600)`): the query for candidate Events
//! (Public, owned by the user, or DocShare), resolution of recurring events
//! (Daily/Weekly/Monthly/Quarterly/Yearly/Half Yearly), the weekday fields are dropped.

use crate::boot::query::row_json;
use karat_core::limits::EVENT_BYTES;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::{DatabaseQuery, ExecuteArgs, FilterConditions};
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
        // Even Administrator reads only its own logs (`for_user = session.user`).
        let mut filters = Map::new();
        filters.insert("for_user".into(), Json::String(ctx.user.clone()));
        if let Some(read) = args.get("read").filter(|v| !v.is_null()) {
            filters.insert("read".into(), read.clone());
        }
        // `frappe.db.get_list` = `frappe.get_list` (with permissions, session user): the
        // `permission_query_conditions` hook of Notification Log (`for_user = user`, no condition for Administrator)
        // through `karat-perm`. The engine expands `fields=["*"]` from the permitted fields (`database/query.py`:
        // `list(permitted_fields_set)`, Python set order); Karat uses the order of `get_permitted_fields` (DEV-14).
        let exec = ExecuteArgs::new()
            .set("fields", json!(["*"]))
            .set("filters", Json::Object(filters))
            .set("limit", limit)
            .set("order_by", json!("creation desc"));
        let rows = DatabaseQuery { doctype: DOCTYPE }
            .execute_dicts(&mut karat_perm::PermEnv::new(ctx, None), &exec)
            .await?;

        // `users = [*set(log.from_user ...)]`: Python set order is not stable; Karat uses the order of appearance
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

/// `utils/__init__.py:add_user_info(user, user_info)` for one user: `frappe.get_all("User",
/// {"name": ("in", missing)}, ["full_name", "user_image", "name", "email", "time_zone"])`, then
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

/// `_mark_as_read(filters)`: `UPDATE tabNotification Log SET read=1 WHERE <filters> AND for_user=<session> AND
/// read=0` (without `modified`).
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

/// `trigger_indicator_hide()`: `frappe.publish_realtime("indicator_hide", user=frappe.session.user)` (message None
/// -> `{}`, immediately, not after commit).
fn trigger_indicator_hide<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let msg = karat_core::realtime::RealtimeMsg::new("indicator_hide", json!({}))
            .user(ctx.user.as_str());
        karat_http::bridge::publish_realtime(ctx, msg, karat_core::realtime::PublishMode::Now)
            .await;
        Ok(None)
    })
}

/// `set_seen_value(value: int, user: str)` (`notification_settings.py` 190-195):
/// `set_value("Notification Settings", frappe.session.user, "seen", value, update_modified=False)`; skipped when
/// `frappe.flags.read_only`.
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

/// `getdate(v)` for the `start`/`end` arguments (`str | date`): empty = today (System Settings time zone),
/// `0001-01-01...`/`0000-00-00...` = None, `date.fromisoformat`, then `dateutil.parser.parse(...).date()`
/// ([`karat_core::dateutil::data::getdate`]; broken text gives `ValidationError` "... is not a valid date
/// string.").
pub(crate) fn getdate_arg(ctx: &Ctx, v: Option<&Json>) -> FrappeResult<Option<Date>> {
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
    let env = karat_core::dateutil::ParseEnv::from_clock(ctx.clock.as_ref());
    karat_core::dateutil::data::getdate(s, &env, false)
}

fn add_days(d: Date, n: i64) -> FrappeResult<Date> {
    d.checked_add(Duration::days(n)).ok_or_else(|| {
        FrappeError::new(
            karat_core::ExcType::OverflowError,
            "date value out of range",
        )
    })
}

/// `add_months(d, n)` (`relativedelta(months=n)`: the day is clipped to the end of the month).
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

/// Estimated memory of one occurrence apart from its text content (a row of 21 columns, then its JSON form).
const EVENT_ROW_BYTES: usize = 3 * 1024;

/// The range and the resolution result of `get_events`.
struct Resolver {
    start: Date,
    end: Date,
    out: Vec<EventRow>,
    /// What is left of [`EVENT_BYTES`].
    left: usize,
}

impl Resolver {
    fn new(start: Date, end: Date) -> Self {
        Self {
            start,
            end,
            out: Vec::new(),
            left: EVENT_BYTES,
        }
    }

    /// The body of `for e in event_candidates`: a normal event as it is, a recurring event per occurrence.
    fn run(mut self, rows: Vec<EventRow>) -> FrappeResult<Vec<EventRow>> {
        for e in rows {
            if e.get("repeat_this_event")
                .is_some_and(karat_doc::pyval::truthy)
            {
                self.repeating(&e)?;
            } else {
                self.out.push(e);
            }
        }
        Ok(self.out)
    }

    /// The budget for one copy of `e`, taken before it is copied.
    fn take(&mut self, e: &EventRow) -> FrappeResult<()> {
        let text: usize = e.values().filter_map(Value::as_str).map(str::len).sum();
        self.left = self
            .left
            .checked_sub(EVENT_ROW_BYTES + text)
            .ok_or_else(|| {
                FrappeError::throw(
                    ExcType::ValidationError,
                    "Too many recurring events in this date range. Please choose a shorter range.",
                )
            })?;
        Ok(())
    }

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
            // `timedelta.days` rounds down.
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
        self.take(e)?;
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

    /// The `for e in event_candidates` loop for one recurring event.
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
                .map_err(|_| FrappeError::internal("date 3000-01-01"))?,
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
                // `resolve` ignores dates before `starts_on` and after `repeat_till`; the end of the calendar is still
                // an `OverflowError`.
                let last = self.end.min(repeat_till);
                let begins = as_date(e.get("starts_on")).unwrap_or(self.start);
                let mut target = self.start.max(begins);
                while target <= last {
                    self.resolve(e, target, repeat_till)?;
                    target = add_days(target, 1)?;
                }
                if self.start <= self.end {
                    add_days(self.end, 1)?;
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
                // Monthly: `month_diff - 1`; the others `month_diff // step` (Python floor division).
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

/// The operators that `get_filters_cond` knows in an `[operator, value]` value.
const PAIR_OPERATORS: [&str; 12] = [
    "=", ">", "<", ">=", "<=", "!=", "like", "not like", "in", "not in", "between", "is",
];

/// `desk/reportview.py:get_filters_cond("Event", filters, [])`: calendar filters and dict filters become SQL
/// conditions.
async fn event_filters(ctx: &mut Ctx, filters: &Json) -> FrappeResult<FilterConditions> {
    let parsed;
    let filters = match filters {
        Json::String(s) => {
            parsed = karat_meta::user_settings::json_loads_stdlib(s)?;
            &parsed
        }
        other => other,
    };
    if !karat_core::pystr::truthy(filters) {
        return Ok(FilterConditions::default());
    }
    let list = match filters {
        Json::Object(m) => Json::Array(
            m.iter()
                .map(|(field, v)| pair_filter(field, v))
                .collect::<FrappeResult<_>>()?,
        ),
        other => other.clone(),
    };
    let mut env = karat_perm::PermEnv::new(ctx, None);
    Ok(karat_db::query::filter_conditions("Event", &list, &mut env).await?)
}

/// One dict pair of `get_filters_cond`: `"!x"`, `[operator, value]`, or a value that must be equal.
fn pair_filter(field: &str, value: &Json) -> FrappeResult<Json> {
    let index = |kind| FrappeError::new(ExcType::IndexError, format!("{kind} index out of range"));
    match value {
        Json::String(s) if s.is_empty() => Err(index("string")),
        Json::String(s) if s.starts_with('!') => Ok(json!(["Event", field, "!=", &s[1..]])),
        Json::Array(pair) => {
            let Some(Json::String(op)) = pair.first() else {
                return Err(match pair.first() {
                    None => index("list"),
                    Some(v) => FrappeError::new(
                        ExcType::AttributeError,
                        format!(
                            "'{}' object has no attribute 'lower'",
                            karat_db::query::py::type_name(v)
                        ),
                    ),
                });
            };
            if !PAIR_OPERATORS.contains(&op.to_lowercase().as_str()) {
                return Ok(json!(["Event", field, "=", value]));
            }
            let v = pair.get(1).ok_or_else(|| index("list"))?;
            Ok(json!(["Event", field, op, v]))
        }
        _ => Ok(json!(["Event", field, "=", value])),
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
        let filters = event_filters(ctx, &filters).await?;
        let participants = "`tabEvent Participants`";
        let tables = if filters.tables.iter().any(|t| t == "tabEvent Participants") {
            // Without a join condition, as upstream: an event repeats once for each matching participant row.
            format!(", {participants}")
        } else {
            String::new()
        };
        let filter_condition = match filters.sql.as_str() {
            "" => String::new(),
            cond => format!("AND {cond}"),
        };
        let reminder = if args.truthy("for_reminder") {
            "AND `tabEvent`.`send_reminder` = 1"
        } else {
            ""
        };
        let sql = format!(
            "SELECT `tabEvent`.`name`, `tabEvent`.`subject`, `tabEvent`.`description`, `tabEvent`.`color`,              `tabEvent`.`starts_on`, `tabEvent`.`ends_on`, `tabEvent`.`owner`, `tabEvent`.`all_day`,              `tabEvent`.`event_type`, `tabEvent`.`repeat_this_event`, `tabEvent`.`repeat_on`,              `tabEvent`.`repeat_till`, `tabEvent`.`monday`, `tabEvent`.`tuesday`, `tabEvent`.`wednesday`,              `tabEvent`.`thursday`, `tabEvent`.`friday`, `tabEvent`.`saturday`, `tabEvent`.`sunday`              FROM `tabEvent`{tables} WHERE (                ((date(`tabEvent`.`starts_on`) BETWEEN date(?) AND date(?))                 OR (date(`tabEvent`.`ends_on`) BETWEEN date(?) AND date(?))                 OR (date(`tabEvent`.`starts_on`) <= date(?) AND date(`tabEvent`.`ends_on`) >= date(?)))                OR (date(`tabEvent`.`starts_on`) <= date(?) AND `tabEvent`.`repeat_this_event` = 1                 AND coalesce(`tabEvent`.`repeat_till`, '3000-01-01') > date(?))              ) {reminder} {filter_condition}              AND (`tabEvent`.`event_type` = 'Public' OR `tabEvent`.`owner` = ?                OR EXISTS(SELECT `tabDocShare`.`name` FROM `tabDocShare` WHERE `tabDocShare`.`share_doctype` = 'Event'                  AND `tabDocShare`.`share_name` = `tabEvent`.`name` AND `tabDocShare`.`user` = ?))              AND `tabEvent`.`status` = 'Open' ORDER BY `tabEvent`.`starts_on`"
        );
        let sv = start.map_or(Value::Null, Value::Date);
        let ev = end.map_or(Value::Null, Value::Date);
        let uv = Value::from(target_user.as_str());
        let mut params = vec![
            sv.clone(),
            ev.clone(),
            sv.clone(),
            ev.clone(),
            sv.clone(),
            ev,
            sv.clone(),
            sv,
        ];
        params.extend(filters.params);
        params.extend([uv.clone(), uv]);
        let rows = karat_db::sql(&mut ctx.db, &sql, &params).await?;
        let mut out = Vec::new();
        if let (Some(start), Some(end)) = (start, end) {
            out =
                karat_http::tasks::blocking(move || Resolver::new(start, end).run(rows)).await??;
        } else if !rows.is_empty() {
            // `date(NULL)` never matches; such a row is impossible here, it still fails closed.
            return Err(FrappeError::internal(
                "get_events without a date returned rows",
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
    fn dict_filter_becomes_list() {
        let pair = |v: Json| pair_filter("status", &v);
        assert_eq!(
            pair(json!("!Open")).unwrap(),
            json!(["Event", "status", "!=", "Open"])
        );
        assert_eq!(
            pair(json!(["Like", "%a"])).unwrap(),
            json!(["Event", "status", "Like", "%a"])
        );
        assert_eq!(
            pair(json!(["a", "b"])).unwrap(),
            json!(["Event", "status", "=", ["a", "b"]])
        );
        assert_eq!(pair(json!(1)).unwrap(), json!(["Event", "status", "=", 1]));
        for (v, exc) in [
            (json!(""), ExcType::IndexError),
            (json!([]), ExcType::IndexError),
            (json!(["in"]), ExcType::IndexError),
            (json!([1, 2]), ExcType::AttributeError),
        ] {
            assert_eq!(pair(v).unwrap_err().exc, exc);
        }
    }

    #[test]
    fn added_months_are_clamped() {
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
    fn recurrence_resolution() {
        let mut r = Resolver::new(date!(2026 - 12 - 14), date!(2026 - 12 - 20));
        // Daily: every day in the range, the 1 hour duration is kept.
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
        // Weekly: only the checked days (Wednesday = 16 Dec 2026).
        r.repeating(&ev("Weekly", datetime!(2026 - 12 - 01 09:00), None))
            .unwrap();
        assert_eq!(r.out.len(), 1);
        assert_eq!(
            r.out[0].get("starts_on"),
            Some(&Value::Datetime(datetime!(2026 - 12 - 16 09:00)))
        );
        assert_eq!(r.out[0].get("ends_on"), Some(&Value::Null));
        r.out.clear();
        // Monthly: the 15th of every month.
        r.repeating(&ev("Monthly", datetime!(2026 - 10 - 15 08:00), None))
            .unwrap();
        assert_eq!(r.out.len(), 1);
        r.out.clear();
        // Yearly: 18 Dec of last year.
        r.repeating(&ev("Yearly", datetime!(2025 - 12 - 18 08:00), None))
            .unwrap();
        assert_eq!(r.out.len(), 1);
        r.out.clear();
        // repeat_till before start: skipped.
        let mut e = ev("Daily", datetime!(2026 - 12 - 01 09:00), None);
        e.insert("repeat_till".to_owned(), Value::Date(date!(2026 - 12 - 10)));
        r.repeating(&e).unwrap();
        assert!(r.out.is_empty());
    }

    /// A range as long as the calendar for an event that ends: only the dates `starts_on..=repeat_till` are walked,
    /// and the end of the calendar is still an `OverflowError`, like upstream's `add_days`.
    #[test]
    fn long_range_clipped_to_event_lifetime() {
        let mut e = ev("Daily", datetime!(2026 - 12 - 01 09:00), None);
        e.insert("repeat_till".to_owned(), Value::Date(date!(2026 - 12 - 10)));
        let mut r = Resolver::new(date!(0002 - 01 - 01), date!(9999 - 12 - 30));
        r.repeating(&e).unwrap();
        assert_eq!(r.out.len(), 10);
        let mut r = Resolver::new(date!(2026 - 12 - 01), date!(9999 - 12 - 31));
        assert_eq!(r.repeating(&e).unwrap_err().exc, ExcType::OverflowError);
    }

    /// The number of copies is limited by their memory, long texts count too; normal events are not limited.
    #[test]
    fn occurrences_limited_by_their_memory() {
        let mut e = ev("Daily", datetime!(2000 - 01 - 01 09:00), None);
        // A full year for 100 daily events is still served.
        let mut r = Resolver::new(date!(2026 - 01 - 01), date!(2026 - 12 - 31));
        for _ in 0..100 {
            r.repeating(&e).unwrap();
        }
        assert_eq!(r.out.len(), 36_500);
        // One event with a 1 MiB description: 191 copies fit, the 192nd does not.
        e.insert(
            "description".to_owned(),
            Value::from("x".repeat(1024 * 1024)),
        );
        let days = |n: i64| {
            Resolver::new(
                date!(2026 - 01 - 01),
                date!(2026 - 01 - 01) + Duration::days(n - 1),
            )
        };
        assert_eq!(days(191).run(vec![e.clone()]).unwrap().len(), 191);
        let err = days(192).run(vec![e]).unwrap_err();
        assert_eq!(err.exc, ExcType::ValidationError);
        // A normal event as it is, without a budget.
        let mut plain = ev("", datetime!(2026 - 01 - 01 09:00), None);
        plain.insert("repeat_this_event".to_owned(), Value::Int(0));
        assert_eq!(days(1).run(vec![plain; 3]).unwrap().len(), 3);
    }
}
