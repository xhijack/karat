//! Methods for events, notes, and reminders: `frappe/desk/doctype/event/event.py` (`update_attending_status`,
//! `delete_communication`), `frappe/desk/doctype/note/note.py`, and `frappe/automation/doctype/reminder/reminder.py`.
//! `get_events` is in [`crate::misc::notification_log`].

use crate::client::frappe_get_list;
use crate::client_write::get_doc2;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::{QueryOutput, dbutil};
use karat_doc::delete::{self, DeleteOpts};
use karat_doc::{AsDict, DocState, lifecycle, note, pyval, reminder};
use karat_http::registry::JobSpec;
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_meta::user_settings::json_loads_stdlib;
use serde_json::{Map, Value as Json, json};

const STR_NONE: ParamType = ParamType::Union(&[Atom::Str, Atom::None]);

fn text(st: &DocState, field: &str) -> String {
    st.doc.get(field).map(pyval::cstr).unwrap_or_default()
}

/// `frappe.db.set_value(doctype, name, "attending", status)`.
async fn set_attending(ctx: &mut Ctx, doctype: &str, name: &str, status: &str) -> FrappeResult<()> {
    let site = ctx.site.clone();
    let mut log = Vec::new();
    let mut env = karat_meta::query_env::CtxEnv::new(ctx);
    dbutil::set_value(
        &mut env,
        &site,
        doctype,
        Some(&json!(name)),
        &[("attending".to_owned(), Value::from(status))],
        &dbutil::SetOpts::default(),
        &mut log,
    )
    .await?;
    Ok(())
}

/// `update_attending_status(event_name, attendee, status)`: the attendance answer of the event owner or a participant.
fn update_attending_status<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let name = args.str("event_name").unwrap_or_default();
        let attendee = args.str("attendee").unwrap_or_default();
        let status = args.str("status").unwrap_or_default();
        let st = get_doc2(ctx, &json!("Event"), &json!(name)).await?;
        let owned = text(&st, "owner") == ctx.user;
        if attendee != ctx.user && !owned {
            let perm = karat_perm::HasPerm::new("Event", "write")
                .doc(&st.doc)
                .quiet();
            if !karat_perm::has_permission(ctx, perm).await? {
                let msg = "You are not allowed to update attendance for another user.";
                return Err(ctx.throw(ExcType::PermissionError, msg));
            }
        }
        if owned {
            set_attending(ctx, "Event", &text(&st, "name"), status).await?;
            return Ok(None);
        }
        let rows = st.doc.children.get("event_participants");
        let row = rows.into_iter().flatten().find(|r| {
            r.get("email")
                .is_some_and(|email| !email.is_null() && pyval::cstr(email) == attendee)
        });
        let Some(row) = row.and_then(|r| r.get("name")).map(pyval::cstr) else {
            let msg = "Attendee not found in this event.";
            return Err(ctx.throw(ExcType::ValidationError, msg));
        };
        set_attending(ctx, "Event Participants", &row, status).await?;
        Ok(None)
    })
}

/// `delete_communication(event, reference_doctype, reference_docname)`: called by the Event form after a participant
/// row is deleted.
fn delete_communication<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let null = Json::Null;
        let event = match args.get("event").unwrap_or(&null) {
            Json::String(s) => json_loads_stdlib(s)?,
            other => other.clone(),
        };
        let Json::Object(event) = event else {
            let kind = karat_db::query::py::type_name(&event);
            return Err(FrappeError::new(
                ExcType::AttributeError,
                format!("'{kind}' object has no attribute 'get'"),
            ));
        };
        let part = |k: &str| args.get(k).unwrap_or(&null);
        let row = get_doc2(ctx, part("reference_doctype"), part("reference_docname")).await?;
        let of = |k: &str| {
            row.doc.get(k).map(Value::to_json).ok_or_else(|| {
                let msg = format!("'{}' object has no attribute '{k}'", row.doc.doctype);
                FrappeError::new(ExcType::AttributeError, msg)
            })
        };
        let filters = json!([
            [
                "Communication",
                "reference_doctype",
                "=",
                event.get("doctype")
            ],
            ["Communication", "reference_name", "=", event.get("name")],
            [
                "Communication Link",
                "link_doctype",
                "=",
                of("reference_doctype")?
            ],
            [
                "Communication Link",
                "link_name",
                "=",
                of("reference_docname")?
            ],
        ]);
        let mut list = Map::new();
        list.insert("filters".to_owned(), filters);
        list.insert("pluck".to_owned(), json!("name"));
        let names = match frappe_get_list(ctx, "Communication", list).await? {
            QueryOutput::Pluck(names) => names,
            _ => Vec::new(),
        };
        for name in &names {
            delete::delete_doc(ctx, "Communication", name, &DeleteOpts::default()).await?;
        }
        Ok(None)
    })
}

/// `note.mark_as_seen(note)`: saved as Administrator, so that the name of the reader does not become `modified_by`.
fn mark_as_seen<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let name = json!(args.str("note"));
        let mut st = get_doc2(ctx, &json!(note::DOCTYPE), &name).await?;
        karat_perm::check_permission(ctx, &st.doc, "read").await?;
        let (user, user_type) = (ctx.user.clone(), ctx.user_type.clone());
        ctx.set_user("Administrator", Some("System User".to_owned()));
        let saved = match note::mark_seen_by(&mut st, &user) {
            Ok(true) => lifecycle::save_with(ctx, &mut st, true).await,
            other => other.map(|_| ()),
        };
        ctx.set_user(user, user_type);
        saved?;
        Ok(None)
    })
}

/// `note.reset_notes()`: the list of notes that the session user has not seen is cleared after its popup is shown.
fn reset_notes<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let key = format!("{}{}", karat_auth::hooks::UNSEEN_NOTES_KEY, ctx.user);
        ctx.site.cache.set(&key, &json!([]), None).await?;
        Ok(Some(json!([])))
    })
}

/// `reminder.create_new_reminder(remind_at, description, reminder_doctype=None, reminder_docname=None)`.
fn create_new_reminder<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let mut st = DocState::new_doc(ctx, reminder::DOCTYPE).await?;
        for field in [
            "description",
            "remind_at",
            "reminder_doctype",
            "reminder_docname",
        ] {
            let value = args.get(field).unwrap_or(&Json::Null);
            st.doc.set(field, pyval::from_json(value));
        }
        lifecycle::insert(ctx, &mut st).await?;
        let doc = karat_doc::as_dict(&st.doc, &st.metas, AsDict { no_nulls: true })?;
        Ok(Some(Json::Object(doc)))
    })
}

fn send_reminders_job<'a>(
    ctx: &'a mut Ctx,
    _kwargs: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        reminder::send_reminders(ctx).await?;
        Ok(None)
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new(
            "frappe.desk.doctype.event.event.update_attending_status",
            update_attending_status,
        )
        .params(&[
            Param::required("event_name", ParamType::Str),
            Param::required("attendee", ParamType::Str),
            Param::required("status", ParamType::Str),
        ]),
    );
    reg.method(
        MethodSpec::new(
            "frappe.desk.doctype.event.event.delete_communication",
            delete_communication,
        )
        .params(&[
            Param::required("event", ParamType::Union(&[Atom::Str, Atom::DictStrAny])),
            Param::required("reference_doctype", ParamType::Str),
            Param::required("reference_docname", ParamType::StrOrInt),
        ]),
    );
    reg.method(
        MethodSpec::new("frappe.desk.doctype.note.note.mark_as_seen", mark_as_seen)
            .methods(&["POST"])
            .params(&[Param::required("note", ParamType::Str)]),
    );
    reg.method(MethodSpec::new(
        "frappe.desk.doctype.note.note.reset_notes",
        reset_notes,
    ));
    reg.method(
        MethodSpec::new(
            "frappe.automation.doctype.reminder.reminder.create_new_reminder",
            create_new_reminder,
        )
        .params(&[
            Param::required("remind_at", ParamType::Str),
            Param::required("description", ParamType::Str),
            Param::optional("reminder_doctype", STR_NONE),
            Param::optional("reminder_docname", STR_NONE),
        ]),
    );
    reg.job(JobSpec::new(
        "frappe.automation.doctype.reminder.reminder.send_reminders",
        send_reminders_job,
    ));
}
