//! The Event calendar (`desk/doctype/event/event.py:get_events`) and the general calendar
//! (`desk/calendar.py:get_events`). Read only, except for a sample event in a transaction that is rolled back. Without
//! `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, FrappeResult, RequestHead, SystemClock};
use karat_http::Registry;
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

const LIMITED: &str = "user_limited@example.com";
const SYSMGR: &str = "user_sysmgr@example.com";
const EVENT_EVENTS: &str = "frappe.desk.doctype.event.event.get_events";
const CALENDAR_EVENTS: &str = "frappe.desk.calendar.get_events";

async fn new_ctx(user: &str) -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get("karat.localhost").await.unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site,
        RequestHead::for_test("GET", "/api/method/x", &[]),
        Arc::new(SystemClock),
        ss,
    );
    ctx.set_user(user, Some("System User".into()));
    Some(ctx)
}

async fn call(ctx: &mut Ctx, method: &str, form: Json) -> FrappeResult<Json> {
    let mut reg = Registry::new();
    karat_desk::register(&mut reg);
    let spec = reg.get(method).unwrap().clone();
    let Json::Object(form) = form else {
        panic!("form must be an object")
    };
    let args = spec.bind(&form).unwrap();
    Ok((spec.handler)(ctx, args).await?.unwrap_or_default())
}

#[tokio::test]
async fn event_calendar_with_and_without_filters() {
    let Some(mut ctx) = new_ctx(LIMITED).await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let sql = "INSERT INTO `tabEvent` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`, \
               `subject`, `event_type`, `event_category`, `status`, `starts_on`, `ends_on`) VALUES ('s32-kal-umum', \
               NOW(6), NOW(6), 'Administrator', 'Administrator', 0, 0, 's32-kal-umum', 'Public', 'Meeting', 'Open', \
               '2031-05-06 09:00:00', '2031-05-06 10:00:00')";
    karat_db::execute(&mut ctx.db, sql, &[]).await.unwrap();
    for (filters, want) in [
        (json!([]), 1),
        (json!([["Event", "event_category", "=", "Meeting"]]), 1),
        (json!([["Event", "event_category", "=", "Call"]]), 0),
    ] {
        let form =
            json!({"start": "2031-05-01", "end": "2031-05-31", "filters": filters.to_string()});
        let rows = call(&mut ctx, EVENT_EVENTS, form).await.unwrap();
        let found = rows
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["name"] == "s32-kal-umum")
            .count();
        assert_eq!(found, want, "filter {filters}");
    }
    ctx.db.rollback_and_chain().await.unwrap();
}

fn calendar(start: &str, end: &str) -> Json {
    let map = json!({"start": start, "end": end, "title": "name"});
    json!({
        "doctype": "KT Types", "start": "1900-01-01", "end": "2199-12-31", "field_map": map.to_string(),
        "fields": "[\"name\"]", "order_by": "name asc"
    })
}

#[tokio::test]
async fn calendar_returns_dated_rows() {
    for user in [LIMITED, SYSMGR, "Administrator"] {
        let Some(mut ctx) = new_ctx(user).await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        let form = calendar("posting_date", "end_dt");
        let rows = call(&mut ctx, CALENDAR_EVENTS, form).await.unwrap();
        assert!(!rows.as_array().unwrap().is_empty(), "{user}");
    }
}
