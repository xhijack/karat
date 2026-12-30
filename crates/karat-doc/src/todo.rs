//! `Ported` ToDo controller and the core of `frappe/desk/form/assign_to.py` (M5 S14, FR-DESK-7, M5-D13;
//! `frappe/desk/doctype/todo/todo.py`).
//!
//! Controller:
//! - `validate` (40-66): new `_assignment` -> `"{fullname(assigned_by)} self assigned this task: {description}"`
//!   (when `assigned_by == allocated_to`, including both None) or `"{fullname(assigned_by)} assigned
//!   {fullname(allocated_to)}: {description}"`, type `Assigned`; an existing one whose `status` differs from the DB ->
//!   `"{fullname} removed their assignment."` (assignee = the session user) or `"Assignment of {allocated} removed by
//!   {session}"`, type `Assignment Completed`. The value is kept per ToDo name in `ctx.ext` until `on_update`.
//! - `on_update` (68-72): `add_assign_comment` (`get_doc(reference).add_comment(type, text)`), then
//!   [`update_in_reference`].
//! - `on_trash` (74-76): delete the `tabCommunication Link` rows of the ToDo, then [`update_in_reference`].
//!
//! `assign_to.py`: [`add`] (`_add` 72-161), [`set_status`] (229-258), [`notify_assignment`] (286-325), [`get`]
//! (27-41), [`close_all_assignments`] and [`clear`] for Rust callers (M6). The whitelisted methods are in
//! `karat-desk/src/timeline/assign_to.rs`.

use crate::DocState;
use crate::controller::{ControllerRegistry, DocController, Event};
use crate::pyval;
use crate::share::{bold, fullname, get_title, get_title_html};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use karat_perm::check::{HasPerm, has_permission};
use serde_json::{Map, Value as Json, json};
use std::collections::HashMap;
use std::sync::Arc;

/// DocType name.
pub const DOCTYPE: &str = "ToDo";

/// Events claimed (manifest: `on_trash`, `on_update`, `validate`).
pub const EVENTS: &[Event] = &[Event::Validate, Event::OnUpdate, Event::OnTrash];

/// Controller ToDo.
#[derive(Debug, Default, Clone, Copy)]
pub struct ToDoController;

/// Registration with status `Ported` (called by [`crate::collab::register`]).
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(ToDoController));
}

/// `self._assignment` per ToDo name (from `validate` to the `on_update` of the same document).
#[derive(Debug, Default)]
struct PendingAssignment(HashMap<String, (String, &'static str)>);

fn fv(st: &DocState, field: &str) -> Value {
    st.doc.get(field).cloned().unwrap_or(Value::Null)
}

/// Python `str(x)` for `str.format` insertion (`None` -> `"None"`).
fn py_format(v: &Value) -> String {
    match v {
        Value::Null | Value::Json(Json::Null) => "None".to_owned(),
        other => pyval::cstr(other),
    }
}

/// User text (`None` for an empty/None value).
fn opt_text(v: &Value) -> Option<String> {
    match v {
        Value::Null | Value::Json(Json::Null) => None,
        other => Some(pyval::cstr(other)),
    }
}

fn doc_name(st: &DocState) -> String {
    pyval::cstr(&fv(st, "name"))
}

/// `ToDo.validate()`.
async fn validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let name = doc_name(st);
    let mut assignment: Option<(String, &'static str)> = None;
    if st.is_new() {
        let assigned_by = fv(st, "assigned_by");
        let allocated_to = fv(st, "allocated_to");
        let by = fullname(ctx, opt_text(&assigned_by).as_deref()).await?;
        let desc = py_format(&fv(st, "description"));
        let text = if pyval::py_eq(&assigned_by, &allocated_to) {
            format!("{by} self assigned this task: {desc}")
        } else {
            let to = fullname(ctx, opt_text(&allocated_to).as_deref()).await?;
            format!("{by} assigned {to}: {desc}")
        };
        assignment = Some((text, "Assigned"));
    } else {
        // `self.get_db_value("status")` (`frappe.db.get_value(self.doctype, self.name, "status")`).
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `status` FROM `tabToDo` WHERE `name` = ?",
            &[fv(st, "name")],
        )
        .await?;
        let db_status = rows
            .first()
            .and_then(|r| r.get("status"))
            .cloned()
            .unwrap_or(Value::Null);
        if !pyval::py_eq(&db_status, &fv(st, "status")) {
            let allocated_to = fv(st, "allocated_to");
            let text = if opt_text(&allocated_to).as_deref() == Some(ctx.user.as_str()) {
                let me = fullname(ctx, None).await?;
                format!("{me} removed their assignment.")
            } else {
                let to = fullname(ctx, opt_text(&allocated_to).as_deref()).await?;
                let me = fullname(ctx, None).await?;
                format!("Assignment of {to} removed by {me}")
            };
            assignment = Some((text, "Assignment Completed"));
        }
    }
    if ctx.ext.get::<PendingAssignment>().is_none() {
        ctx.ext.insert(PendingAssignment::default());
    }
    if let Some(p) = ctx.ext.get_mut::<PendingAssignment>() {
        match assignment {
            Some(a) => {
                p.0.insert(name, a);
            }
            None => {
                p.0.remove(&name);
            }
        }
    }
    Ok(())
}

/// `ToDo.on_update()`.
async fn on_update(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let name = doc_name(st);
    let pending = ctx
        .ext
        .get_mut::<PendingAssignment>()
        .and_then(|p| p.0.remove(&name));
    if let Some((text, comment_type)) = pending {
        add_assign_comment(ctx, st, &text, comment_type).await?;
    }
    update_in_reference(ctx, st).await
}

/// `ToDo.add_assign_comment(text, comment_type)` (78-82): `frappe.get_doc(reference_type,
/// reference_name).add_comment(comment_type, text)` (a document that does not exist -> DoesNotExistError).
async fn add_assign_comment(
    ctx: &mut Ctx,
    st: &DocState,
    text: &str,
    comment_type: &str,
) -> FrappeResult<()> {
    let rt = fv(st, "reference_type");
    let rn = fv(st, "reference_name");
    if !pyval::truthy(&rt) || !pyval::truthy(&rn) {
        return Ok(());
    }
    let rt = pyval::cstr(&rt);
    let Some(loaded) = crate::load::get_doc_by(ctx, &rt, &rn, false).await? else {
        return Err(crate::load::not_found(ctx, &rt, &pyval::cstr(&rn)));
    };
    let name = loaded.doc.get("name").cloned().unwrap_or(Value::Null);
    crate::comment::add_comment(
        ctx,
        &loaded.doc.doctype,
        &name,
        comment_type,
        Some(text),
        None,
        None,
    )
    .await?;
    Ok(())
}

/// `ToDo.update_in_reference()` (88-135): `frappe.db.get_values("ToDo", {reference_type, reference_name:
/// str(reference_name), status not in (Cancelled, Closed), allocated_to is set}, "allocated_to", pluck=True,
/// for_update=True)` (default ToDo order `creation desc`), reversed, then `_assign` = `json.dumps(list)` or `""`
/// (not NULL, T-16) with `update_modified=False` (Single: `set_single_value`).
pub async fn update_in_reference(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let rt = fv(st, "reference_type");
    let rn = fv(st, "reference_name");
    if !pyval::truthy(&rt) || !pyval::truthy(&rn) {
        return Ok(());
    }
    let rt = pyval::cstr(&rt);
    let rn_s = pyval::cstr(&rn);
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `allocated_to` FROM `tabToDo` WHERE `reference_type` = ? AND `reference_name` = ? \
         AND `status` NOT IN ('Cancelled', 'Closed') AND IFNULL(`allocated_to`, '') != '' \
         ORDER BY `creation` DESC FOR UPDATE",
        &[Value::from(rt.as_str()), Value::from(rn_s.as_str())],
    )
    .await?;
    let mut assignments: Vec<Json> = rows
        .iter()
        .filter_map(|r| r.get("allocated_to"))
        .map(|v| Json::String(pyval::cstr(v)))
        .collect();
    assignments.reverse();
    let value = if assignments.is_empty() {
        String::new()
    } else {
        karat_core::json::py_json_dumps(&Json::Array(assignments))
    };
    let meta = karat_meta::get_meta(ctx, &rt).await?;
    if meta.issingle() {
        karat_db::execute(
            &mut ctx.db,
            "DELETE FROM `tabSingles` WHERE `field` = '_assign' AND `doctype` = ?",
            &[Value::from(rt.as_str())],
        )
        .await?;
        karat_db::execute(
            &mut ctx.db,
            "INSERT INTO `tabSingles` (`doctype`, `field`, `value`) VALUES (?, '_assign', ?)",
            &[Value::from(rt.as_str()), Value::from(value.as_str())],
        )
        .await?;
        karat_db::singles::invalidate(&ctx.site, &rt);
        crate::single::invalidate_after_tx(ctx, &rt);
    } else {
        let sql = format!(
            "UPDATE {} SET `_assign` = ? WHERE `name` = ?",
            karat_db::quote_ident(&karat_db::table_name(&rt))
        );
        karat_db::execute(&mut ctx.db, &sql, &[Value::from(value.as_str()), rn]).await?;
    }
    Ok(())
}

/// `ToDo.on_trash()`.
async fn on_trash(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    // `delete_communication_links`: `frappe.db.delete("Communication Link", {"link_doctype": "ToDo", "link_name":
    // self.name})`.
    karat_db::execute(
        &mut ctx.db,
        "DELETE FROM `tabCommunication Link` WHERE `link_doctype` = 'ToDo' AND `link_name` = ?",
        &[fv(st, "name")],
    )
    .await?;
    update_in_reference(ctx, st).await
}

impl DocController for ToDoController {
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
                Event::Validate => validate(ctx, st).await?,
                Event::OnUpdate => on_update(ctx, st).await?,
                Event::OnTrash => on_trash(ctx, st).await?,
                other => {
                    return Err(FrappeError::internal(format!(
                        "ToDoController does not claim {}",
                        other.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

/// `assign_to.get(args)` (27-41): `frappe.get_all("ToDo", fields=["allocated_to as owner", "name"], filters=
/// {reference_type, reference_name, status not in (Cancelled, Closed)}, limit=5)` (default order `creation desc`,
/// T-13).
pub async fn get(ctx: &mut Ctx, doctype: &Value, name: &Value) -> FrappeResult<Vec<Json>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `allocated_to` AS `owner`, `name` FROM `tabToDo` WHERE `reference_type` = ? AND `reference_name` = ? \
         AND `status` NOT IN ('Cancelled', 'Closed') ORDER BY `creation` DESC LIMIT 5",
        &[doctype.clone(), name.clone()],
    )
    .await?;
    Ok(rows
        .iter()
        .map(|r| {
            json!({
                "owner": r.get("owner").map_or(Json::Null, Value::to_json),
                "name": r.get("name").map_or(Json::Null, Value::to_json),
            })
        })
        .collect())
}

/// `notify_assignment(assigned_by, allocated_to, doc_type, doc_name, action="CLOSE", description=None)`
/// (286-325): returns when one of them is empty, on self-assign, or when the assignee is disabled; an unknown user ->
/// `AttributeError` (`assigned_user.enabled` on None).
pub async fn notify_assignment(
    ctx: &mut Ctx,
    assigned_by: &Value,
    allocated_to: &Value,
    doc_type: &Value,
    doc_name: &Value,
    assign: bool,
    description: Option<&Value>,
) -> FrappeResult<()> {
    if !pyval::truthy(assigned_by)
        || !pyval::truthy(allocated_to)
        || !pyval::truthy(doc_type)
        || !pyval::truthy(doc_name)
    {
        return Ok(());
    }
    let allocated = pyval::cstr(allocated_to);
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `language`, `enabled` FROM `tabUser` WHERE `name` = ?",
        &[Value::from(allocated.as_str())],
    )
    .await?;
    let Some(user) = rows.first() else {
        return Err(FrappeError::new(
            ExcType::AttributeError,
            "'NoneType' object has no attribute 'enabled'",
        ));
    };
    if pyval::py_eq(assigned_by, allocated_to) || !user.get("enabled").is_some_and(pyval::truthy) {
        return Ok(());
    }
    // `frappe.get_cached_value("User", frappe.session.user, "full_name")`.
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `full_name` FROM `tabUser` WHERE `name` = ?",
        &[Value::from(ctx.user.as_str())],
    )
    .await?;
    let user_name = py_format(
        &rows
            .first()
            .and_then(|r| r.get("full_name"))
            .cloned()
            .unwrap_or(Value::Null),
    );
    let dt = pyval::cstr(doc_type);
    let title = get_title(ctx, &dt, doc_name).await?;
    let description_html = description
        .filter(|d| pyval::truthy(d))
        .map(|d| format!("<div>{}</div>", py_format(d)));
    let subject = if assign {
        format!(
            "{} assigned a new task {} {} to you",
            bold(&user_name),
            bold(&dt),
            get_title_html(&title)
        )
    } else {
        format!(
            "Your assignment on {} {} has been removed by {}",
            bold(&dt),
            get_title_html(&title),
            bold(&user_name)
        )
    };
    let doc = json!({
        "type": "Assignment",
        "document_type": dt,
        "subject": subject,
        "document_name": doc_name.to_json(),
        "from_user": ctx.user.clone(),
        "email_content": description_html,
    });
    let users = crate::collab::notification::split_users(&allocated);
    crate::collab::notification::enqueue_create_notification(ctx, &users, &doc).await
}

/// `frappe.get_doc(doctype, name).check_permission()` (read).
async fn check_read(ctx: &mut Ctx, doctype: &str, name: &Value) -> FrappeResult<()> {
    let Some(loaded) = crate::load::get_doc_by(ctx, doctype, name, false).await? else {
        return Err(crate::load::not_found(ctx, doctype, &pyval::cstr(name)));
    };
    let st = DocState::from_loaded(loaded.doc, loaded.metas);
    crate::lifecycle::check_permission(ctx, &st, "read").await
}

/// `frappe.db.set_value(doctype, name, "assigned_to", value)` (`update_modified=True`: `modified` and
/// `modified_by` change too).
async fn set_assigned_to(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
    value: Value,
) -> FrappeResult<()> {
    let now = ctx.now()?;
    let sql = format!(
        "UPDATE {} SET `assigned_to` = ?, `modified` = ?, `modified_by` = ? WHERE `name` = ?",
        karat_db::quote_ident(&karat_db::table_name(doctype))
    );
    karat_db::execute(
        &mut ctx.db,
        &sql,
        &[
            value,
            Value::Datetime(now),
            Value::from(ctx.user.as_str()),
            name.clone(),
        ],
    )
    .await?;
    Ok(())
}

/// `frappe.get_meta(doctype).get_field("assigned_to")`.
async fn has_assigned_to(ctx: &mut Ctx, doctype: &str) -> FrappeResult<bool> {
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    Ok(meta.has_field("assigned_to"))
}

/// `frappe.get_cached_value("User", user, field)` truthy.
async fn user_flag(ctx: &mut Ctx, user: &str, field: &str) -> FrappeResult<bool> {
    let sql = format!(
        "SELECT {} AS v FROM `tabUser` WHERE `name` = ?",
        karat_db::quote_ident(field)
    );
    let rows = karat_db::sql(&mut ctx.db, &sql, &[Value::from(user)]).await?;
    Ok(rows
        .first()
        .and_then(|r| r.get("v"))
        .is_some_and(pyval::truthy))
}

/// `get_user_display_id(user)` (`utils/__init__.py` 92-104): Guest/Administrator as is, otherwise the user's email
/// or `user`.
async fn get_user_display_id(ctx: &mut Ctx, user: &str) -> FrappeResult<String> {
    if user == "Guest" || user == "Administrator" {
        return Ok(user.to_owned());
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `email` FROM `tabUser` WHERE `name` = ?",
        &[Value::from(user)],
    )
    .await?;
    Ok(rows
        .first()
        .and_then(|r| r.get("email"))
        .filter(|v| pyval::truthy(v))
        .map_or_else(|| user.to_owned(), pyval::cstr))
}

/// `format_message_for_assign_to(users)` (328-329).
async fn format_message_for_assign_to(ctx: &mut Ctx, users: &[String]) -> FrappeResult<String> {
    let mut ids = Vec::new();
    for u in users {
        ids.push(get_user_display_id(ctx, u).await?);
    }
    Ok(format!("<br><br>{}", ids.join("<br>")))
}

/// `frappe.utils.nowdate()` (System Settings time zone).
fn nowdate(ctx: &Ctx) -> FrappeResult<Value> {
    Ok(Value::Date(ctx.now()?.date()))
}

/// `args.get(key, default)`: a key that is present (including `""`/None) is used as is.
fn arg_or(args: &Map<String, Json>, key: &str, default: Value) -> Value {
    args.get(key).map_or(default, pyval::from_json)
}

/// `assign_to._add(args, ignore_permissions=False, validate_assignees=False)` (72-161). `args` is changed in place as
/// upstream (an empty `args["description"]` is replaced by `"Assignment for {doctype} {name}"`, T-14). The response is
/// `get(args)`.
pub async fn add(
    ctx: &mut Ctx,
    args: &mut Map<String, Json>,
    ignore_permissions: bool,
    validate_assignees: bool,
) -> FrappeResult<Vec<Json>> {
    let mut duplicates: Vec<String> = Vec::new();
    let mut shared_with: Vec<String> = Vec::new();
    let assignees = parse_assign_to(args.get("assign_to"))?;
    for assign_to in assignees {
        let doctype_v = args.get("doctype").map_or(Value::Null, pyval::from_json);
        let name_v = args.get("name").map_or(Value::Null, pyval::from_json);
        let doctype = pyval::cstr(&doctype_v);
        if !ignore_permissions {
            check_read(ctx, &doctype, &name_v).await?;
        }
        if validate_assignees {
            crate::share::validate_user_access(ctx, Some(&assign_to), "Allocated To").await?;
        }
        let dup = karat_db::sql(
            &mut ctx.db,
            "SELECT `name` FROM `tabToDo` WHERE `reference_type` = ? AND `reference_name` = ? AND `status` = 'Open' \
             AND `allocated_to` = ? LIMIT 1",
            &[doctype_v.clone(), name_v.clone(), Value::from(assign_to.as_str())],
        )
        .await?;
        if !dup.is_empty() {
            duplicates.push(assign_to);
            continue;
        }
        let description = args
            .get("description")
            .filter(|d| karat_core::pystr::truthy(d))
            .map(|d| match d {
                Json::String(s) => s.clone(),
                other => other.to_string(),
            })
            .unwrap_or_default();
        let has_content =
            !karat_core::html::strip_html(&description).is_empty() || description.contains("<img");
        if !has_content {
            args.insert(
                "description".to_owned(),
                Json::String(format!(
                    "Assignment for {} {}",
                    doctype,
                    pyval::cstr(&name_v)
                )),
            );
        }
        let mut st = DocState::new_doc(ctx, DOCTYPE).await?;
        st.doc.set("allocated_to", Value::from(assign_to.as_str()));
        st.doc.set("reference_type", doctype_v.clone());
        st.doc
            .set("reference_name", Value::from(pyval::cstr(&name_v)));
        st.doc
            .set("description", arg_or(args, "description", Value::Null));
        st.doc
            .set("priority", arg_or(args, "priority", Value::from("Medium")));
        st.doc.set("status", Value::from("Open"));
        let today = nowdate(ctx)?;
        st.doc.set("date", arg_or(args, "date", today));
        st.doc.set(
            "assigned_by",
            arg_or(args, "assigned_by", Value::from(ctx.user.as_str())),
        );
        st.doc.set(
            "assignment_rule",
            arg_or(args, "assignment_rule", Value::Null),
        );
        st.flags.ignore_permissions = true;
        Box::pin(crate::lifecycle::insert(ctx, &mut st)).await?;
        if has_assigned_to(ctx, &doctype).await? {
            set_assigned_to(ctx, &doctype, &name_v, Value::from(assign_to.as_str())).await?;
        }
        let Some(loaded) = crate::load::get_doc_by(ctx, &doctype, &name_v, false).await? else {
            return Err(crate::load::not_found(ctx, &doctype, &pyval::cstr(&name_v)));
        };
        // `frappe.has_permission(doc=doc, user=assign_to)` (ptype read, throw=False).
        let readable = has_permission(
            ctx,
            HasPerm::new(&doctype, "read")
                .doc(&loaded.doc)
                .user(&assign_to)
                .quiet(),
        )
        .await?;
        if !readable {
            if ctx.system_settings.truthy("disable_document_sharing") {
                let display = get_user_display_id(ctx, &assign_to).await?;
                let msg = format!(
                    "User {} is not permitted to access this document.<br>As document sharing is disabled, please give them the required permissions before assigning.",
                    bold(&display)
                );
                return Err(ctx.throw_with(
                    MsgPrint::new(msg)
                        .title("Missing Permission")
                        .raise(ExcType::ValidationError),
                ));
            }
            let doc_name_s = pyval::cstr(&loaded.doc.get("name").cloned().unwrap_or(Value::Null));
            crate::share::add_docshare_with(
                ctx,
                &loaded.doc.doctype,
                &Value::from(doc_name_s.as_str()),
                Some(&assign_to),
                &crate::share::SharePerms::default(),
                false,
            )
            .await?;
            shared_with.push(assign_to.clone());
        }
        if user_flag(ctx, &assign_to, "follow_assigned_documents").await? {
            crate::collab::follow::follow_document(
                ctx,
                &doctype,
                &pyval::cstr(&name_v),
                &assign_to,
            )
            .await?;
        }
        let description = args.get("description").map(pyval::from_json);
        notify_assignment(
            ctx,
            &fv(&st, "assigned_by"),
            &fv(&st, "allocated_to"),
            &fv(&st, "reference_type"),
            &fv(&st, "reference_name"),
            true,
            description.as_ref(),
        )
        .await?;
    }
    if !shared_with.is_empty() {
        let list = format_message_for_assign_to(ctx, &shared_with).await?;
        ctx.msgprint(MsgPrint::new(format!(
            "Shared with the following Users with Read access:{list}"
        )))?;
    }
    if !duplicates.is_empty() {
        let list = format_message_for_assign_to(ctx, &duplicates).await?;
        ctx.msgprint(MsgPrint::new(format!(
            "Already in the following Users ToDo list:{list}"
        )))?;
    }
    let doctype_v = args.get("doctype").map_or(Value::Null, pyval::from_json);
    let name_v = args.get("name").map_or(Value::Null, pyval::from_json);
    get(ctx, &doctype_v, &name_v).await
}

/// `frappe.parse_json(args.get("assign_to"))` for the loop `for assign_to in ...`: a list of strings (a value that is
/// not a string as its text), JSON list text, or other JSON text (iterating per character or per key is not replicated,
/// typed error). Text that is not JSON or is above the limit: `orjson.JSONDecodeError`.
fn parse_assign_to(v: Option<&Json>) -> FrappeResult<Vec<String>> {
    let text_of = |j: &Json| match j {
        Json::String(s) => s.clone(),
        other => other.to_string(),
    };
    match v {
        Some(Json::Array(items)) => Ok(items.iter().map(text_of).collect()),
        Some(text @ Json::String(_)) => match karat_core::json::parse_json(text)? {
            Json::Array(items) => Ok(items.iter().map(text_of).collect()),
            _ => Err(FrappeError::new(
                ExcType::TypeError,
                "assign_to must be a JSON list (iteration per character of text is not replicated)",
            )),
        },
        None | Some(Json::Null) => Err(FrappeError::new(
            ExcType::TypeError,
            "'NoneType' object is not iterable",
        )),
        Some(other) => Err(FrappeError::new(
            ExcType::TypeError,
            format!("'{}' object is not iterable", py_json_type(other)),
        )),
    }
}

fn py_json_type(v: &Json) -> &'static str {
    match v {
        Json::Bool(_) => "bool",
        Json::Number(n) if n.is_f64() => "float",
        Json::Number(_) => "int",
        Json::Object(_) => "dict",
        _ => "str",
    }
}

/// `assign_to.set_status(doctype, name, todo=None, assign_to=None, status="Cancelled", ignore_permissions=False)`
/// (229-258): check read on the document (except with `ignore_permissions`), the first ToDo
/// `{reference, allocated_to, status != status}` (so `remove` turns a `Closed` ToDo into `Cancelled` too, T-6) is saved
/// with the new status, then the CLOSE notification; a `DoesNotExistError` in that block is swallowed; the field
/// `assigned_to` is cleared; the response is `get(...)`.
pub async fn set_status(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
    todo: Option<&str>,
    assign_to: Option<&str>,
    status: &str,
    ignore_permissions: bool,
) -> FrappeResult<Vec<Json>> {
    if !ignore_permissions {
        check_read(ctx, doctype, name).await?;
    }
    match set_status_inner(ctx, doctype, name, todo, assign_to, status).await {
        Ok(()) => {}
        Err(e) if e.exc == ExcType::DoesNotExistError => {}
        Err(e) => return Err(e),
    }
    if (status == "Cancelled" || status == "Closed") && has_assigned_to(ctx, doctype).await? {
        set_assigned_to(ctx, doctype, name, Value::Null).await?;
    }
    get(ctx, &Value::from(doctype), name).await
}

async fn set_status_inner(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
    todo: Option<&str>,
    assign_to: Option<&str>,
    status: &str,
) -> FrappeResult<()> {
    let todo = match todo.filter(|t| !t.is_empty()) {
        Some(t) => Some(t.to_owned()),
        None => {
            // `frappe.db.get_value("ToDo", {...})`: filter `allocated_to: None` -> `IS NULL`.
            let rows = match assign_to {
                Some(a) => {
                    karat_db::sql(
                        &mut ctx.db,
                        "SELECT `name` FROM `tabToDo` WHERE `reference_type` = ? AND `reference_name` = ? \
                         AND `allocated_to` = ? AND `status` != ? ORDER BY `creation` DESC LIMIT 1",
                        &[
                            Value::from(doctype),
                            name.clone(),
                            Value::from(a),
                            Value::from(status),
                        ],
                    )
                    .await?
                }
                None => {
                    karat_db::sql(
                        &mut ctx.db,
                        "SELECT `name` FROM `tabToDo` WHERE `reference_type` = ? AND `reference_name` = ? \
                         AND `allocated_to` IS NULL AND `status` != ? ORDER BY `creation` DESC LIMIT 1",
                        &[Value::from(doctype), name.clone(), Value::from(status)],
                    )
                    .await?
                }
            };
            rows.first().and_then(|r| r.get("name")).map(pyval::cstr)
        }
    };
    let Some(todo) = todo else {
        return Ok(());
    };
    let Some(loaded) = crate::load::get_doc(ctx, DOCTYPE, &todo, false).await? else {
        return Err(crate::load::not_found(ctx, DOCTYPE, &todo));
    };
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    st.doc.set("status", Value::from(status));
    st.flags.ignore_permissions = true;
    Box::pin(crate::lifecycle::save(ctx, &mut st)).await?;
    notify_assignment(
        ctx,
        &fv(&st, "assigned_by"),
        &fv(&st, "allocated_to"),
        &fv(&st, "reference_type"),
        &fv(&st, "reference_name"),
        false,
        None,
    )
    .await
}

/// `assign_to.close_all_assignments(doctype, name, ignore_permissions=False)` (176-195).
pub async fn close_all_assignments(
    ctx: &mut Ctx,
    doctype: &str,
    name: &str,
    ignore_permissions: bool,
) -> FrappeResult<bool> {
    set_all(ctx, doctype, name, "Closed", true, ignore_permissions).await
}

/// `assign_to.clear(doctype, name, ignore_permissions=False)` (261-283).
pub async fn clear(
    ctx: &mut Ctx,
    doctype: &str,
    name: &str,
    ignore_permissions: bool,
) -> FrappeResult<bool> {
    set_all(ctx, doctype, name, "Cancelled", false, ignore_permissions).await
}

async fn set_all(
    ctx: &mut Ctx,
    doctype: &str,
    name: &str,
    status: &str,
    only_open: bool,
    ignore_permissions: bool,
) -> FrappeResult<bool> {
    let sql = if only_open {
        "SELECT `allocated_to`, `name` FROM `tabToDo` WHERE `reference_type` = ? AND `reference_name` = ? \
         AND `status` NOT IN ('Cancelled', 'Closed') ORDER BY `creation` DESC"
    } else {
        "SELECT `allocated_to`, `name` FROM `tabToDo` WHERE `reference_type` = ? AND `reference_name` = ? \
         ORDER BY `creation` DESC"
    };
    let rows = karat_db::sql(&mut ctx.db, sql, &[Value::from(doctype), Value::from(name)]).await?;
    if rows.is_empty() {
        return Ok(false);
    }
    for r in rows {
        let todo = r.get("name").map(pyval::cstr);
        let allocated = r.get("allocated_to").and_then(opt_text_ref);
        set_status(
            ctx,
            doctype,
            &Value::from(name),
            todo.as_deref(),
            allocated.as_deref(),
            status,
            ignore_permissions,
        )
        .await?;
    }
    Ok(true)
}

fn opt_text_ref(v: &Value) -> Option<String> {
    opt_text(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_python() {
        assert_eq!(py_format(&Value::Null), "None");
        assert_eq!(py_format(&Value::from("x")), "x");
        assert_eq!(py_format(&Value::Int(3)), "3");
    }

    #[test]
    fn assign_to_list() {
        assert_eq!(
            parse_assign_to(Some(&json!("[\"a@x.com\", \"b@x.com\"]"))).unwrap(),
            vec!["a@x.com".to_owned(), "b@x.com".to_owned()]
        );
        assert_eq!(
            parse_assign_to(Some(&json!(["a@x.com"]))).unwrap(),
            vec!["a@x.com".to_owned()]
        );
        assert_eq!(parse_assign_to(None).unwrap_err().exc, ExcType::TypeError);
        let over = format!("[0{}]", ",0".repeat(karat_core::limits::JSON_VALUES));
        for (text, exc) in [
            ("a@x.com", ExcType::OrjsonJSONDecodeError),
            (over.as_str(), ExcType::OrjsonJSONDecodeError),
            ("{\"a\": 1}", ExcType::TypeError),
        ] {
            assert_eq!(parse_assign_to(Some(&json!(text))).unwrap_err().exc, exc);
        }
        assert_eq!(
            parse_assign_to(Some(&json!(3))).unwrap_err().message,
            "'int' object is not iterable"
        );
    }

    #[test]
    fn claimed_events() {
        assert_eq!(
            ToDoController.events(),
            &[Event::Validate, Event::OnUpdate, Event::OnTrash]
        );
    }
}
