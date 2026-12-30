//! Methods that the Desk email dialog calls besides sending: recipient suggestions, Email Template, and relinking a
//! Communication (`frappe/email/__init__.py`, `email_template.py`).

use crate::queue_controller::format_template;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::Row;
use karat_db::query::QueryOutput;
use karat_desk::client::frappe_get_list;
use karat_desk::reportview::add_user_info_missing;
use karat_desk::search::queries::sanitize_search_inputs;
use karat_doc::communication::DOCTYPE;
use karat_doc::pyval::{cstr, from_json, truthy};
use karat_doc::{DocState, lifecycle, load};
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_perm::{HasPerm, has_permission, has_permission_or_throw};
use serde_json::{Map, Value as Json, json};
use std::collections::HashSet;

const CONTACT: &str = "Contact";
const TEMPLATE: &str = "Email Template";
/// Addresses per call of `get_recipient_avatars`.
const MAX_AVATARS: usize = 100;

pub fn register(reg: &mut Registry) {
    use ParamType::{Int, Str, StrOrInt, Union};
    const ANY_FILTERS: ParamType = Union(&[Atom::Str, Atom::List, Atom::Dict]);
    const DICT_FILTERS: ParamType = Union(&[Atom::Dict, Atom::Str]);
    const DOC: ParamType = Union(&[Atom::Str, Atom::DictStrAny]);
    let search = |filters: Param| {
        [
            Param::required("doctype", Str),
            Param::required("txt", Str),
            Param::required("searchfield", Str),
            Param::required("start", Int),
            Param::required("page_len", Int),
            filters,
        ]
    };
    let path = |name: &str| format!("frappe.email.{name}");
    reg.method(
        MethodSpec::new(&path("get_contact_list"), get_contact_list).params(&[
            Param::required("txt", Str),
            Param::with_default("page_length", Int),
            Param::optional("extra_filters", Str),
        ]),
    );
    reg.method(
        MethodSpec::new(&path("get_recipient_avatars"), get_recipient_avatars)
            .params(&[Param::required("emails", Str)]),
    );
    reg.method(MethodSpec::new(&path("relink"), relink).params(&[
        Param::required("name", Str),
        Param::optional("reference_doctype", Str),
        Param::optional("reference_name", StrOrInt),
    ]));
    let filters = Param::required("filters", ANY_FILTERS);
    reg.method(
        MethodSpec::new(
            &path("get_communication_doctype"),
            get_communication_doctype,
        )
        .params(&search(filters)),
    );
    let path = |name: &str| format!("frappe.email.doctype.email_template.email_template.{name}");
    reg.method(
        MethodSpec::new(&path("get_email_template"), get_email_template).params(&[
            Param::required("template_name", Str),
            Param::required("doc", DOC),
            Param::optional("sender", Str),
        ]),
    );
    let filters = Param::optional("filters", DICT_FILTERS);
    reg.method(
        MethodSpec::new(&path("get_email_templates"), get_email_templates).params(&search(filters)),
    );
}

/// `frappe.get_list(doctype, **kwargs)` as a dict per row.
async fn get_list(ctx: &mut Ctx, doctype: &str, kwargs: Json) -> FrappeResult<Vec<Row>> {
    let Json::Object(kwargs) = kwargs else {
        return Err(FrappeError::internal("get_list: kwargs is not an object"));
    };
    match frappe_get_list(ctx, doctype, kwargs).await? {
        QueryOutput::Dicts(rows) => Ok(rows),
        _ => Err(FrappeError::internal("get_list: row is not a dict")),
    }
}

/// Contact addresses the user may read, for the recipient field.
fn get_contact_list<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let mut filters = vec![json!(["Contact Email", "email_id", "is", "set"])];
        if let Some(extra) = args.str("extra_filters").filter(|e| !e.is_empty()) {
            match karat_core::json::parse_json(&Json::from(extra))? {
                Json::Array(extra) => filters.extend(extra),
                // `list.extend(dict)` adds the column names, which the query engine rejects.
                Json::Object(extra) => filters.extend(extra.into_iter().map(|(k, _)| k.into())),
                extra if karat_core::pystr::truthy(&extra) => {
                    let message = "extra_filters must be a list";
                    return Err(FrappeError::new(ExcType::TypeError, message));
                }
                _ => {}
            }
        }
        let like = format!("%{}%", args.str("txt").unwrap_or_default());
        let mut any: Vec<Json> = ["first_name", "middle_name", "last_name", "company_name"]
            .iter()
            .map(|field| json!([field, "like", like]))
            .collect();
        any.push(json!(["Contact Email", "email_id", "like", like]));
        let query = json!({
            "fields": ["full_name", "`tabContact Email`.email_id"],
            "filters": filters,
            "or_filters": any,
            "limit_page_length": args.get("page_length").cloned().unwrap_or(json!(20)),
        });
        let value = |row: &Row, field: &str| row.get(field).map_or(Json::Null, Value::to_json);
        let rows = get_list(ctx, CONTACT, query).await?;
        let contacts = rows.iter().map(|row| {
            let email = value(row, "email_id");
            json!({"value": email, "label": email, "description": value(row, "full_name")})
        });
        Ok(Some(contacts.collect()))
    })
}

/// The name and image of the User for a recipient address; the Contact's image for non-Users, if it may be read.
fn get_recipient_avatars<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let emails = args.get("emails").map(karat_core::json::parse_json);
        let mut seen = HashSet::new();
        let mut addresses: Vec<String> = Vec::new();
        if let Some(Ok(Json::Array(emails))) = &emails {
            let emails = emails.iter().filter_map(Json::as_str);
            let emails = emails.map(|e| karat_core::pystr::py_strip(e).to_lowercase());
            addresses = emails
                .filter(|e| !e.is_empty() && seen.insert(e.clone()))
                .take(MAX_AVATARS)
                .collect();
        }
        let mut user_info = Map::new();
        let mut contact_images = Map::new();
        if !addresses.is_empty() {
            let names = addresses.iter().map(|a| Json::from(a.as_str())).collect();
            add_user_info_missing(ctx, names, &mut user_info).await?;
        }
        addresses.retain(|a| {
            let image = user_info.get(a).and_then(|info| info.get("image"));
            !image.is_some_and(karat_core::pystr::truthy)
        });
        if !addresses.is_empty()
            && has_permission(ctx, HasPerm::new(CONTACT, "read").quiet()).await?
        {
            let query = json!({
                "fields": ["`tabContact Email`.email_id", "image"],
                "filters": [
                    ["Contact Email", "email_id", "in", addresses],
                    ["Contact", "image", "is", "set"],
                ],
                "limit_page_length": 0,
            });
            for row in get_list(ctx, CONTACT, query).await? {
                let email = row.get("email_id").map(cstr).unwrap_or_default();
                let image = row.get("image").map_or(Json::Null, Value::to_json);
                if !email.is_empty() {
                    contact_images.entry(email.to_lowercase()).or_insert(image);
                }
            }
        }
        Ok(Some(
            json!({"user_info": user_info, "contact_images": contact_images}),
        ))
    })
}

/// A Communication is moved to another document, directly in the table as upstream: no controller and no Version.
fn relink<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let name = args.str("name").unwrap_or_default();
        has_permission_or_throw(ctx, HasPerm::new(DOCTYPE, "write").name(name)).await?;
        let sql = "UPDATE `tabCommunication` SET `reference_doctype` = ?, `reference_name` = ?, \
                   `status` = 'Linked' WHERE `communication_type` = 'Communication' AND `name` = ?";
        let value = |field: &str| args.get(field).map_or(Value::Null, from_json);
        let reference = [value("reference_doctype"), value("reference_name")];
        let [doctype, reference] = reference;
        let params = [doctype, reference, Value::from(name)];
        karat_db::execute(&mut ctx.db, sql, &params).await?;
        Ok(None)
    })
}

/// DocTypes the user may read, for the Relink dialog. `txt` does not filter, as upstream.
fn get_communication_doctype<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        if !sanitize(ctx, &args).await? {
            return Ok(Some(json!([])));
        }
        let user = ctx.user.clone();
        let roles = karat_perm::get_roles(ctx, &user).await?;
        let perms = karat_perm::boot::build_permissions(ctx, &user, &roles).await?;
        let can_read: HashSet<String> = perms.can_read.into_iter().collect();
        let sql = "SELECT `name` FROM `tabDocType` WHERE `issingle` = 0 AND `istable` = 0 \
                   AND `hide_toolbar` = 0 ORDER BY `creation` DESC";
        let rows = karat_db::sql(&mut ctx.db, sql, &[]).await?;
        let names = rows.iter().filter_map(|r| r.get("name")).map(cstr);
        let names = names.filter(|name| can_read.contains(name));
        Ok(Some(names.map(|name| json!([name])).collect()))
    })
}

/// `validate_and_sanitize_search_inputs`; `false`: the result is `[]`.
async fn sanitize(ctx: &mut Ctx, args: &Args) -> FrappeResult<bool> {
    let text = |field: &str| args.str(field).unwrap_or_default();
    sanitize_search_inputs(ctx, text("doctype"), text("searchfield")).await
}

/// `{subject, message, use_html}` of an Email Template on the `doc` the client sends.
fn get_email_template<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let name = args.str("template_name").unwrap_or_default();
        let Some(found) = load::get_doc(ctx, TEMPLATE, name, false).await? else {
            return Err(load::not_found(ctx, TEMPLATE, name));
        };
        let st = DocState::from_loaded(found.doc, found.metas);
        lifecycle::check_permission(ctx, &st, "read").await?;
        let doc = karat_core::json::parse_json(args.get("doc").unwrap_or(&Json::Null))?;
        let Json::Object(doc) = doc else {
            let message = "doc must be a JSON object";
            return Err(FrappeError::new(ExcType::TypeError, message));
        };
        let [subject, message] = format_template(ctx, &st, doc, args.str("sender")).await?;
        let use_html = i64::from(st.doc.get("use_html").is_some_and(truthy));
        Ok(Some(
            json!({"subject": subject, "message": message, "use_html": use_html}),
        ))
    })
}

/// Email Templates for the reference DocType, or those not bound to a DocType.
fn get_email_templates<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        if !sanitize(ctx, &args).await? {
            return Ok(Some(json!([])));
        }
        let filters = args.get("filters").filter(|f| karat_core::pystr::truthy(f));
        let filters = karat_core::json::parse_json(filters.unwrap_or(&Json::Null))?;
        let doctype = filters.get("reference_doctype").cloned();
        let query = json!({
            "filters": {"name": ["like", format!("%{}%", args.str("txt").unwrap_or_default())]},
            "or_filters": [
                ["reference_doctype", "=", doctype.unwrap_or(json!(""))],
                ["reference_doctype", "is", "not set"],
                ["reference_doctype", "=", ""],
            ],
            "fields": ["name", "reference_doctype"],
            "limit_start": args.get("start"),
            "limit_page_length": args.get("page_len"),
            "as_list": true,
        });
        let Json::Object(query) = query else {
            return Err(FrappeError::internal("get_email_templates"));
        };
        let rows = frappe_get_list(ctx, TEMPLATE, query).await?;
        Ok(Some(rows.to_json()))
    })
}
