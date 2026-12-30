//! The whitelisted methods of `frappe/desk/form/assign_to.py` and `frappe/desk/doctype/todo/todo.py:new_todo` (M5
//! S14, FR-DESK-7): `add` (44-60), `add_multiple` (164-173), `remove` (198-204), `remove_multiple` (207-218),
//! `close` (221-226), `new_todo` (175-177). The "Assigned To" sidebar of the Desk form (`form/sidebar/assign_to.js`
//! 69, 88, 353, 361, 425) and the bulk actions of the list view. The core is in [`karat_doc::todo`].
//!
//! DEV-46 (U5 K1, plan section 6): `remove`/`set_status` with a `name` that is not str on a DocType with a text
//! `name` answers `<DocType> <name> not found` without a query; `remove_multiple` skips that name like a document
//! without assignments (empty `get()`). Upstream binds the number: `get_doc(doctype, 0)` and `get_value("ToDo",
//! {"reference_name": 0, ...})` match numerically, so assignments of other documents become `Cancelled` too.

use karat_core::{BoxFuture, Ctx, ExcType, FrappeResult, Value};
use karat_doc::todo;
use karat_http::registry::Atom;
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::{Map, Value as Json};

const ADD: &str = "frappe.desk.form.assign_to.add";
const ADD_MULTIPLE: &str = "frappe.desk.form.assign_to.add_multiple";
const REMOVE: &str = "frappe.desk.form.assign_to.remove";
const REMOVE_MULTIPLE: &str = "frappe.desk.form.assign_to.remove_multiple";
const CLOSE: &str = "frappe.desk.form.assign_to.close";
const NEW_TODO: &str = "frappe.desk.doctype.todo.todo.new_todo";

/// `dict[str, typing.Any] | None`.
const DICT_OR_NONE: &[Atom] = &[Atom::DictStrAny, Atom::None];

fn arg_str(args: &Args, name: &str) -> String {
    match args.get(name) {
        None | Some(Json::Null) => String::new(),
        Some(Json::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

/// `name: str | int` as a Python value.
fn arg_name(v: Option<&Json>) -> Value {
    match v {
        Some(Json::Number(n)) => n.as_i64().map_or(Value::Null, Value::Int),
        Some(Json::String(s)) => Value::from(s.as_str()),
        Some(other) => karat_doc::pyval::from_json(other),
        None => Value::Null,
    }
}

/// `args` or `frappe.local.form_dict` (`if not args: args = frappe.local.form_dict`).
fn args_or_form(ctx: &Ctx, args: &Args) -> Map<String, Json> {
    match args.get("args") {
        Some(Json::Object(m)) if !m.is_empty() => m.clone(),
        _ => ctx.form_dict.clone(),
    }
}

/// `is_endpoint_call(method)` (63-69): the HTTP request being served is that endpoint (the last path segment or
/// `form_dict.cmd`).
fn is_endpoint_call(ctx: &Ctx, method: &str) -> bool {
    if ctx.request.is_none() {
        return false;
    }
    let path = ctx
        .request
        .path
        .strip_suffix('/')
        .unwrap_or(&ctx.request.path);
    let last = path.rsplit_once('/').map_or(path, |(_, l)| l);
    last == method || ctx.form_dict.get("cmd").and_then(Json::as_str) == Some(method)
}

/// DEV-46: a name that is not str on a DocType with a text `name`.
async fn comparable(ctx: &mut Ctx, doctype: &str, name: &Value) -> FrappeResult<bool> {
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    let ok = karat_doc::naming::name_comparable(&meta, name);
    if !ok {
        tracing::warn!(
            doctype,
            name = ?name,
            "DEV-46: a name that is not a str on a DocType with a text name is treated as a missing document (assign_to)"
        );
    }
    Ok(ok)
}

/// `add(args=None)`: `_add(args, ignore_permissions=False, validate_assignees=is_endpoint_call(...))`.
fn add<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let mut a = args_or_form(ctx, &args);
        let validate = is_endpoint_call(ctx, ADD);
        let out = todo::add(ctx, &mut a, false, validate).await?;
        Ok(Some(Json::Array(out)))
    })
}

/// `add_multiple(args=None)`: `json.loads(args["name"])`, then `_add(args, validate_assignees=True)` per name
/// with the same `args` (an empty description that was replaced at the first name carries over, T-14); response
/// None.
fn add_multiple<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let mut a = args_or_form(ctx, &args);
        let names = match a.get("name") {
            Some(Json::String(s)) => karat_meta::user_settings::json_loads_stdlib(s)?,
            Some(other) => {
                return Err(karat_core::FrappeError::new(
                    ExcType::TypeError,
                    format!(
                        "the JSON object must be str, bytes or bytearray, not {}",
                        py_type(other)
                    ),
                ));
            }
            None => {
                return Err(karat_core::FrappeError::new(ExcType::KeyError, "'name'"));
            }
        };
        let Json::Array(list) = names else {
            return Err(karat_core::FrappeError::new(
                ExcType::TypeError,
                "add_multiple: name is not a JSON list",
            ));
        };
        for docname in list {
            a.insert("name".to_owned(), docname);
            todo::add(ctx, &mut a, false, true).await?;
        }
        Ok(None)
    })
}

fn py_type(v: &Json) -> &'static str {
    match v {
        Json::Null => "NoneType",
        Json::Bool(_) => "bool",
        Json::Number(n) if n.is_f64() => "float",
        Json::Number(_) => "int",
        Json::Array(_) => "list",
        Json::Object(_) => "dict",
        Json::String(_) => "str",
    }
}

/// `remove(doctype, name, assign_to)` (the core for the method and `remove_multiple`).
async fn remove_one(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
    assign_to: Option<&str>,
) -> FrappeResult<Vec<Json>> {
    if !comparable(ctx, doctype, name).await? {
        return Err(karat_doc::load::not_found(
            ctx,
            doctype,
            &karat_doc::pyval::cstr(name),
        ));
    }
    todo::set_status(ctx, doctype, name, None, assign_to, "Cancelled", false).await
}

fn remove<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = arg_str(&args, "doctype");
        let name = arg_name(args.get("name"));
        let assign_to = args
            .get("assign_to")
            .and_then(Json::as_str)
            .map(str::to_owned);
        let out = remove_one(ctx, &doctype, &name, assign_to.as_deref()).await?;
        Ok(Some(Json::Array(out)))
    })
}

/// `remove_multiple(doctype, names)`: `json.loads(names)`, per name `get(...)` (at most 5, T-13), then
/// `remove(...)` per assignment; response None.
fn remove_multiple<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = arg_str(&args, "doctype");
        let names = karat_meta::user_settings::json_loads_stdlib(&arg_str(&args, "names"))?;
        let list = match names {
            Json::Array(l) => l,
            other => {
                return Err(karat_core::FrappeError::new(
                    ExcType::TypeError,
                    format!("'{}' object is not iterable", py_type(&other)),
                ));
            }
        };
        for n in list {
            let name = arg_name(Some(&n));
            if !comparable(ctx, &doctype, &name).await? {
                continue;
            }
            let assignments = todo::get(ctx, &Value::from(doctype.as_str()), &name).await?;
            for a in assignments {
                let owner = a.get("owner").and_then(Json::as_str).map(str::to_owned);
                remove_one(ctx, &doctype, &name, owner.as_deref()).await?;
            }
        }
        Ok(None)
    })
}

/// `close(doctype, name, assign_to)`: only the assignee (`Only the assignee can complete this to-do.`), then
/// `set_status(..., "Closed")`.
fn close<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = arg_str(&args, "doctype");
        let name = arg_name(args.get("name"));
        let assign_to = arg_str(&args, "assign_to");
        if assign_to != ctx.user {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "Only the assignee can complete this to-do.",
            ));
        }
        let out = todo::set_status(
            ctx,
            &doctype,
            &name,
            None,
            Some(&assign_to),
            "Closed",
            false,
        )
        .await?;
        Ok(Some(Json::Array(out)))
    })
}

/// `new_todo(description)`: `frappe.get_doc({"doctype": "ToDo", "description": description}).insert()` (with
/// the create permission check); response None.
fn new_todo<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let mut d = Map::new();
        d.insert("doctype".to_owned(), Json::String("ToDo".to_owned()));
        d.insert(
            "description".to_owned(),
            args.get("description").cloned().unwrap_or(Json::Null),
        );
        let mut st = karat_doc::DocState::from_dict(ctx, d).await?;
        karat_doc::lifecycle::insert(ctx, &mut st).await?;
        Ok(None)
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new(ADD, add)
            .params(&[Param::with_default("args", ParamType::Union(DICT_OR_NONE))]),
    );
    reg.method(
        MethodSpec::new(ADD_MULTIPLE, add_multiple)
            .params(&[Param::with_default("args", ParamType::Union(DICT_OR_NONE))]),
    );
    reg.method(MethodSpec::new(REMOVE, remove).params(&[
        Param::required("doctype", ParamType::Str),
        Param::required("name", ParamType::StrOrInt),
        Param::required("assign_to", ParamType::Str),
    ]));
    reg.method(MethodSpec::new(REMOVE_MULTIPLE, remove_multiple).params(&[
        Param::required("doctype", ParamType::Str),
        Param::required("names", ParamType::Str),
    ]));
    reg.method(MethodSpec::new(CLOSE, close).params(&[
        Param::required("doctype", ParamType::Str),
        Param::required("name", ParamType::Str),
        Param::required("assign_to", ParamType::Str),
    ]));
    reg.method(
        MethodSpec::new(NEW_TODO, new_todo)
            .params(&[Param::required("description", ParamType::Str)]),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    mod db {
        #![allow(clippy::unwrap_used, clippy::expect_used)]

        use super::super::*;
        use karat_core::{RequestHead, SystemClock};
        use std::path::PathBuf;
        use std::sync::Arc;

        async fn ctx() -> Option<Ctx> {
            let sites = std::env::var("KARAT_TEST_SITES").ok()?;
            let sites = karat_db::Sites::new(PathBuf::from(sites));
            let site = sites.get("karat.localhost").await.unwrap();
            let ss = karat_db::singles::get_detached(&site, "System Settings")
                .await
                .unwrap();
            let mut ctx = Ctx::new(
                site,
                RequestHead::for_test("POST", "/api/method/frappe.desk.form.assign_to.remove", &[]),
                Arc::new(SystemClock),
                ss,
            );
            ctx.set_user("Administrator", Some("System User".into()));
            Some(ctx)
        }

        async fn status(ctx: &mut Ctx, todo: &str) -> Value {
            karat_db::sql(
                &mut ctx.db,
                "SELECT `status` FROM `tabToDo` WHERE `name` = ?",
                &[Value::from(todo)],
            )
            .await
            .unwrap()
            .first()
            .and_then(|r| r.get("status").cloned())
            .unwrap_or(Value::Null)
        }

        /// DEV-46 (U5 K1, S14): `remove`/`remove_multiple` with an int name on a DocType with a text `name`. Upstream's
        /// `get_value("ToDo", {"reference_name": 0, ...})` matches `kt5-timeline-1` numerically and then
        /// cancels the seed ToDo `kt5-todo-1`; Karat answers `DoesNotExistError` (remove) or skips it
        /// (remove_multiple) without effect. The test transaction is rolled back when `Ctx` is dropped.
        #[tokio::test]
        async fn dev46_remove_int_name_has_no_effect() {
            let Some(mut ctx) = ctx().await else {
                eprintln!("KARAT_TEST_SITES is not set, skipped");
                return;
            };
            assert_eq!(status(&mut ctx, "kt5-todo-1").await, Value::from("Open"));
            let mut m = Map::new();
            m.insert("doctype".into(), Json::from("KT Timeline"));
            m.insert("name".into(), Json::from(0));
            m.insert("assign_to".into(), Json::from("user_limited@example.com"));
            let err = remove(&mut ctx, Args(m)).await.unwrap_err();
            assert_eq!(err.exc, ExcType::DoesNotExistError, "{err:?}");
            let mut m = Map::new();
            m.insert("doctype".into(), Json::from("KT Timeline"));
            m.insert("names".into(), Json::from("[0, false]"));
            assert_eq!(remove_multiple(&mut ctx, Args(m)).await.unwrap(), None);
            assert_eq!(status(&mut ctx, "kt5-todo-1").await, Value::from("Open"));
        }
    }

    #[test]
    fn python_types() {
        assert_eq!(py_type(&Json::from(1)), "int");
        assert_eq!(py_type(&Json::from(1.5)), "float");
        assert_eq!(arg_name(Some(&Json::from(0))), Value::Int(0));
        assert_eq!(arg_name(Some(&Json::from("x"))), Value::from("x"));
    }
}
