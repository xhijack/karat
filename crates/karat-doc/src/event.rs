//! Event controller (`frappe/desk/doctype/event/event.py`). Row permissions of Event are in
//! `karat_perm::hooks::misc`, `get_events`, `update_attending_status`, and `delete_communication` in `karat-desk`,
//! the Google Calendar sync in [`crate::doc_events`] (only the branch without sync).

use crate::controller::{ControllerRegistry, DocController, Event};
use crate::delete::{self, DeleteOpts};
use crate::share::bold;
use crate::{DocState, communication, format, pyval};
use karat_core::dateutil::ParseEnv;
use karat_core::{BoxFuture, Ctx, Document, ExcType, FrappeResult, Value};
use karat_meta::user_settings;
use serde_json::{Value as Json, json};
use std::sync::Arc;

pub const DOCTYPE: &str = "Event";
const PARTICIPANTS: &str = "event_participants";

/// Claimed events (manifest: `before_save`, `on_trash`, `on_update`, `validate`).
pub const EVENTS: &[Event] = &[
    Event::Validate,
    Event::BeforeSave,
    Event::OnUpdate,
    Event::OnTrash,
];

#[derive(Debug, Default, Clone, Copy)]
pub struct EventController;

pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(EventController));
    // Its class is empty upstream (`pass`).
    reg.plain("Calendar View");
}

impl DocController for EventController {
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
                Event::Validate => validate(ctx, st)?,
                Event::BeforeSave => set_participants_email(ctx, st).await?,
                Event::OnUpdate => sync_communication(ctx, st).await?,
                _ => on_trash(ctx, st).await?,
            }
            Ok(None)
        })
    }
}

fn fv(doc: &Document, field: &str) -> Value {
    doc.get(field).cloned().unwrap_or(Value::Null)
}

fn truthy(doc: &Document, field: &str) -> bool {
    doc.get(field).is_some_and(pyval::truthy)
}

/// `Event.validate()`.
fn validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if !truthy(&st.doc, "starts_on") {
        st.doc.set("starts_on", Value::Datetime(ctx.now()?));
    }
    let starts_on = fv(&st.doc, "starts_on");
    if pyval::py_eq(&starts_on, &fv(&st.doc, "ends_on")) {
        st.doc.set("ends_on", Value::Null);
    }
    if truthy(&st.doc, "ends_on") {
        let env = ParseEnv::from_clock(ctx.clock.as_ref());
        let starts = format::getdate(&starts_on, &env)?;
        let ends = format::getdate(&fv(&st.doc, "ends_on"), &env)?;
        if ends < starts {
            let label = |f: &str| bold(&st.meta().label(f).unwrap_or_else(|| f.to_owned()));
            let msg = format!("{} must be after {}", label("ends_on"), label("starts_on"));
            return Err(ctx.throw(ExcType::InvalidDates, msg));
        }
        if fv(&st.doc, "repeat_on") == Value::from("Daily") && starts != ends {
            let msg = "Daily Events should finish on the Same Day.";
            return Err(ctx.throw(ExcType::ValidationError, msg));
        }
    }
    if !truthy(&st.doc, "sync_with_google_calendar") {
        st.doc.set("add_video_conferencing", Value::Int(0));
    } else if !truthy(&st.doc, "google_calendar") {
        let msg = "Select Google Calendar to which event should be synced.";
        return Err(ctx.throw(ExcType::ValidationError, msg));
    }
    let meet = fv(&st.doc, "google_meet_link");
    if pyval::truthy(&meet) && !pyval::cstr(&meet).starts_with("https://") {
        st.doc.set("google_meet_link", Value::from(""));
    }
    Ok(())
}

/// `set_participants_email()`: a participant's email is taken from their Contact.
async fn set_participants_email(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    for row in st.doc.children.get_mut(PARTICIPANTS).into_iter().flatten() {
        if truthy(row, "email") {
            continue;
        }
        let (doctype, name) = (fv(row, "reference_doctype"), fv(row, "reference_docname"));
        let contact = if doctype == Value::from("Contact") {
            Some(name).filter(pyval::truthy)
        } else {
            default_contact(ctx, &doctype, &name).await?
        };
        let email = match contact {
            Some(contact) => {
                let sql = "SELECT `email_id` FROM `tabContact` WHERE `name`=?";
                let rows = karat_db::sql(&mut ctx.db, sql, &[contact]).await?;
                rows.first().and_then(|r| r.get("email_id")).cloned()
            }
            None => None,
        };
        row.set("email", email.unwrap_or(Value::Null));
    }
    Ok(())
}

/// `contact.py:get_default_contact(doctype, name)`: the linked primary Contact, or the first linked Contact.
async fn default_contact(
    ctx: &mut Ctx,
    doctype: &Value,
    name: &Value,
) -> FrappeResult<Option<Value>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT dl.`parent`, IFNULL((SELECT `is_primary_contact` FROM `tabContact` c WHERE c.`name`=dl.`parent`), 0) \
         AS `is_primary_contact` FROM `tabDynamic Link` dl \
         WHERE dl.`link_doctype`=? AND dl.`link_name`=? AND dl.`parenttype`='Contact'",
        &[doctype.clone(), name.clone()],
    )
    .await?;
    let primary = |r: &&karat_db::Row| r.get("is_primary_contact").is_some_and(pyval::truthy);
    let row = rows.iter().find(primary).or_else(|| rows.first());
    Ok(row.and_then(|r| r.get("parent")).cloned())
}

/// `sync_communication()`: one Communication per participant whose DocType shows events in the timeline.
async fn sync_communication(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    for row in st.doc.children.get(PARTICIPANTS).into_iter().flatten() {
        let link = [fv(row, "reference_doctype"), fv(row, "reference_docname")];
        let names = communication::of_event_link(ctx, &fv(&st.doc, "name"), &link).await?;
        for name in &names {
            let mut comm = communication::load(ctx, name).await?;
            update_communication(ctx, st, &link, &mut comm).await?;
        }
        if names.is_empty() {
            let meta = karat_meta::get_meta(ctx, &pyval::cstr(&link[0])).await?;
            if meta.truthy("allow_events_in_timeline") {
                let mut comm = DocState::new_doc(ctx, communication::DOCTYPE).await?;
                update_communication(ctx, st, &link, &mut comm).await?;
            }
        }
    }
    Ok(())
}

/// `update_communication(participant, communication)`.
async fn update_communication(
    ctx: &mut Ctx,
    st: &DocState,
    link: &[Value; 2],
    comm: &mut DocState,
) -> FrappeResult<()> {
    let event = &st.doc;
    let owner = fv(event, "owner");
    let full_name = crate::share::fullname(ctx, Some(&pyval::cstr(&owner))).await?;
    let content = match fv(event, "description") {
        d if pyval::truthy(&d) => d,
        _ => fv(event, "subject"),
    };
    let medium = match pyval::cstr(&fv(event, "event_category")).as_str() {
        "" => Value::from(""),
        "Call" => Value::from("Phone"),
        "Sent/Received Email" => Value::from("Email"),
        same @ ("Event" | "Meeting" | "Other") => Value::from(same),
        _ => Value::Null,
    };
    for (field, value) in [
        ("subject", fv(event, "subject")),
        ("content", content),
        ("communication_date", fv(event, "starts_on")),
        ("sender", owner),
        ("sender_full_name", Value::from(full_name)),
        ("reference_doctype", Value::from(DOCTYPE)),
        ("reference_name", fv(event, "name")),
        ("communication_medium", medium),
        ("status", Value::from("Linked")),
    ] {
        comm.doc.set(field, value);
    }
    communication::add_link(ctx, comm, link).await?;
    communication::save(ctx, comm).await
}

/// `Event.on_trash()`: the event's Communications are deleted too, then the event is removed from the user's
/// notification panel.
async fn on_trash(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let name = fv(&st.doc, "name");
    let sql = "SELECT `name` FROM `tabCommunication` WHERE `reference_doctype`='Event' AND `reference_name`=? \
               ORDER BY `creation` DESC";
    let rows = karat_db::sql(&mut ctx.db, sql, std::slice::from_ref(&name)).await?;
    let opts = DeleteOpts {
        force: true,
        ..DeleteOpts::default()
    };
    for comm in rows.iter().filter_map(|r| r.get("name")) {
        delete::delete_doc(ctx, communication::DOCTYPE, comm, &opts).await?;
    }
    remove_from_user_settings(ctx, &pyval::cstr(&name)).await
}

/// `remove_event_from_user_settings()`.
async fn remove_from_user_settings(ctx: &mut Ctx, name: &str) -> FrappeResult<()> {
    let raw = user_settings::get_user_settings(ctx, DOCTYPE, true).await?;
    let mut settings = user_settings::json_loads_stdlib(&raw)?;
    if let Some(Json::Array(done)) = settings.pointer_mut("/notifications/completedEvents")
        && let Some(i) = done.iter().position(|e| e == &json!(name))
    {
        done.remove(i);
    }
    user_settings::update_user_settings(ctx, DOCTYPE, &settings).await?;
    user_settings::sync_user_settings(ctx).await
}
