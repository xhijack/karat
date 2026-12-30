//! Whitelisted methods of Contact (`contacts/doctype/contact/contact.py`). The controller is in
//! `karat_doc::contact`, `contact_query` in `super::queries`.

use super::vcard;
use crate::export::make_access_log;
use indexmap::IndexMap;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value, json as pyjson};
use karat_db::query::py::type_name;
use karat_doc::masters::dbapi::{self, field};
use karat_doc::{DocState, defaults, lifecycle, pyval};
use karat_http::response::{Binary, ResponseType, set_response_type};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_meta::user_settings::json_loads_stdlib;
use karat_perm::HasPerm;
use serde_json::{Map, Value as Json, json};

const DOCTYPE: &str = "Contact";

/// The keys of the `get_contact_details` response and their source fields.
const DETAILS: [(&str, &str); 7] = [
    ("contact_person", "name"),
    ("contact_display", "full_name"),
    ("contact_email", "email_id"),
    ("contact_mobile", "mobile_no"),
    ("contact_phone", "phone"),
    ("contact_designation", "designation"),
    ("contact_department", "department"),
];

pub fn register(reg: &mut Registry) {
    const PATH: &str = "frappe.contacts.doctype.contact.contact";
    const CONTACT: &[Param] = &[Param::required("contact", ParamType::Str)];
    let path = |method: &str| format!("{PATH}.{method}");
    reg.method(MethodSpec::new(&path("get_contact_details"), get_contact_details).params(CONTACT));
    reg.method(MethodSpec::new(&path("invite_user"), invite_user).params(CONTACT));
    reg.method(MethodSpec::new(&path("download_vcard"), download_vcard).params(CONTACT));
    reg.method(
        MethodSpec::new(&path("download_vcards"), download_vcards)
            .params(&[Param::required("contacts", ParamType::Str)]),
    );
    reg.method(
        MethodSpec::new(&path("address_query"), address_query)
            .params(&[Param::required("links", ParamType::Str)]),
    );
}

/// `frappe.get_doc("Contact", name)`, then `check_permission()`.
async fn readable(ctx: &mut Ctx, name: &str) -> FrappeResult<DocState> {
    let st = dbapi::get_doc(ctx, DOCTYPE, name).await?;
    lifecycle::check_permission(ctx, &st, "read").await?;
    Ok(st)
}

fn get_contact_details<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let st = readable(ctx, args.str("contact").unwrap_or_default()).await?;
        let details: Map<String, Json> = DETAILS
            .iter()
            .map(|(key, f)| {
                let value = st.doc.get(f).map_or(Json::Null, Value::to_json);
                ((*key).to_owned(), value)
            })
            .collect();
        Ok(Some(Json::Object(details)))
    })
}

fn invite_user<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let contact = readable(ctx, args.str("contact").unwrap_or_default()).await?;
        if field(&contact, "email_id").is_empty() {
            return Err(dbapi::throw(ctx, "Please set Email Address"));
        }
        let copy = |f: &str| contact.doc.get(f).cloned().unwrap_or(Value::Null);
        let values: IndexMap<String, Value> = [
            ("first_name", copy("first_name")),
            ("last_name", copy("last_name")),
            ("email", copy("email_id")),
            ("user_type", Value::from("Website User")),
            ("send_welcome_email", Value::Int(1)),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect();
        let mut user = DocState::from_values(ctx, "User", values).await?;
        lifecycle::insert(ctx, &mut user).await?;
        Ok(user.doc.get("name").map(Value::to_json))
    })
}

fn respond_vcf(ctx: &mut Ctx, filename: String, content: String) {
    let content = content.into_bytes().into();
    set_response_type(ctx, ResponseType::Binary(Binary { filename, content }));
}

fn download_vcard<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let contact = readable(ctx, args.str("contact").unwrap_or_default()).await?;
        let name = field(&contact, "name");
        make_access_log(ctx, DOCTYPE, Some(&name), &json!("vcf"), &Json::Null, None).await?;
        respond_vcf(ctx, format!("{name}.vcf"), vcard::serialize(&contact.doc));
        Ok(None)
    })
}

fn download_vcards<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let names = pyjson::parse_json(&json!(args.str("contacts").unwrap_or_default()))?;
        let mut cards = Vec::new();
        for name in &iterate(&names)? {
            let name = pyval::cstr(&pyval::from_json(name));
            let contact = readable(ctx, &name).await?;
            cards.push(vcard::serialize(&contact.doc));
        }
        // `json.dumps(..., ensure_ascii=False, indent="\t")`.
        let filters = tabbed_json(&json!([["name", "in", names]]))?;
        make_access_log(
            ctx,
            DOCTYPE,
            None,
            &json!("vcf"),
            &Json::Null,
            Some(filters),
        )
        .await?;
        let now = defaults::now_str(ctx)?;
        let stamp = now.get(..19).unwrap_or(&now);
        respond_vcf(ctx, format!("{stamp} Contacts.vcf"), cards.join("\n"));
        Ok(None)
    })
}

/// `for x in value` over JSON: list items, dict keys, or characters of a text.
fn iterate(value: &Json) -> FrappeResult<Vec<Json>> {
    match value {
        Json::Array(items) => Ok(items.clone()),
        Json::Object(m) => Ok(m.keys().map(|k| json!(k)).collect()),
        Json::String(s) => Ok(s.chars().map(|c| json!(c.to_string())).collect()),
        other => Err(FrappeError::new(
            ExcType::TypeError,
            format!("'{}' object is not iterable", type_name(other)),
        )),
    }
}

fn tabbed_json(value: &Json) -> FrappeResult<String> {
    let pretty = serde_json::to_string_pretty(value).map_err(FrappeError::internal)?;
    let lines = pretty.lines().map(|line| {
        let text = line.trim_start_matches("  ");
        "\t".repeat((line.len() - text.len()) / 2) + text
    });
    Ok(lines.collect::<Vec<_>>().join("\n"))
}

/// Addresses linked to the same documents as this contact, limited to documents and addresses that the user may
/// read.
fn address_query<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let links = json_loads_stdlib(args.str("links").unwrap_or_default())?;
        let mut targets = Vec::new();
        for link in &iterate(&links)? {
            let Json::Object(link) = link else {
                let message = format!("'{}' object has no attribute 'get'", type_name(link));
                return Err(FrappeError::new(ExcType::AttributeError, message));
            };
            let get = |key| link.get(key).map(pyval::from_json);
            let text = |key| get(key).as_ref().map(pyval::cstr).unwrap_or_default();
            targets.push((text("link_doctype"), text("link_name")));
        }
        let mut found = Vec::new();
        for (doctype, name) in targets {
            let perm = HasPerm::new(&doctype, "read").name(&name).quiet();
            if !karat_perm::has_permission(ctx, perm).await? {
                continue;
            }
            let rows = karat_db::sql(
                &mut ctx.db,
                "SELECT `tabAddress`.`name` FROM `tabAddress`, `tabDynamic Link` \
                 WHERE `tabDynamic Link`.`parenttype` = 'Address' AND `tabDynamic Link`.`parent` = `tabAddress`.`name` \
                 AND `tabDynamic Link`.`link_doctype` = ? AND `tabDynamic Link`.`link_name` = ?",
                &[Value::from(doctype), Value::from(name)],
            )
            .await?;
            for address in rows.iter().filter_map(|r| dbapi::text(r, "name")) {
                let perm = HasPerm::new("Address", "read").name(&address).quiet();
                if karat_perm::has_permission(ctx, perm).await? {
                    found.push(address);
                }
            }
        }
        Ok(Some(json!(found)))
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn input_iterated_like_python() {
        assert_eq!(iterate(&json!(["a", 5])).unwrap(), [json!("a"), json!(5)]);
        assert_eq!(iterate(&json!("ab")).unwrap(), [json!("a"), json!("b")]);
        for (value, name) in [(json!(5), "int"), (Json::Null, "NoneType")] {
            let err = iterate(&value).unwrap_err();
            assert_eq!(err.exc, ExcType::TypeError);
            assert_eq!(err.message, format!("'{name}' object is not iterable"));
        }
    }

    #[test]
    fn filter_access_log() {
        let text = tabbed_json(&json!([["name", "in", ["B\u{e9}"]]])).unwrap();
        let want = "[\n\t[\n\t\t\"name\",\n\t\t\"in\",\n\t\t[\n\t\t\t\"B\u{e9}\"\n\t\t]\n\t]\n]";
        assert_eq!(text, want);
    }
}
