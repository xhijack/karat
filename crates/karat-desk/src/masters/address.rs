//! Address Template (`contacts/doctype/address_template/address_template.py`), address display
//! (`contacts/doctype/address/address.py`), and unlinking (`contacts/address_and_contact.py`).

use crate::print::{check_syntax, render_translated, validate_template};
use crate::search::translate::Translator;
use karat_core::{BoxFuture, Ctx, Document, FrappeResult, MsgPrint, Value};
use karat_doc::controller::{ControllerRegistry, DocController, Event};
use karat_doc::masters::address::get_default_address;
use karat_doc::masters::dbapi::{self, field};
use karat_doc::{AsDict, DocState, as_dict, lifecycle, pyval};
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_perm::HasPerm;
use serde_json::{Map, Value as Json, json};
use std::sync::Arc;

const TEMPLATE: &str = "Address Template";
const ADDRESS: &str = "Address";

/// `address_template.jinja`.
const DEFAULT_TEMPLATE: &str = include_str!("../../data/address_template.jinja");

struct AddressTemplate;

pub fn register_controllers(reg: &mut ControllerRegistry) {
    reg.port(TEMPLATE, Arc::new(AddressTemplate));
}

pub fn register(reg: &mut Registry) {
    const NAME: ParamType = ParamType::Union(&[Atom::Str, Atom::None]);
    const DISPLAY: ParamType = ParamType::Union(&[Atom::DictStrAny, Atom::Str, Atom::None]);
    reg.method(MethodSpec::new(
        "frappe.contacts.doctype.address_template.address_template.get_default_address_template",
        get_default_address_template,
    ));
    reg.method(
        MethodSpec::new(
            "frappe.contacts.doctype.address.address.get_address_display",
            get_address_display,
        )
        .params(&[Param::required("address_dict", DISPLAY)]),
    );
    reg.method(
        MethodSpec::new(
            "frappe.contacts.doctype.address.address.get_default_address",
            get_default_address_method,
        )
        .params(&[
            Param::required("doctype", ParamType::Str),
            Param::required("name", NAME),
            Param::with_default("sort_key", ParamType::Str),
        ]),
    );
    reg.method(
        MethodSpec::new(
            "frappe.contacts.address_and_contact.remove_link",
            remove_link,
        )
        .params(&[
            Param::required("doctype", ParamType::Str),
            Param::required("name", ParamType::Str),
            Param::required("link_doctype", ParamType::Str),
            Param::required("link_name", ParamType::Str),
        ]),
    );
}

impl DocController for AddressTemplate {
    fn events(&self) -> &'static [Event] {
        &[Event::Validate, Event::OnUpdate, Event::OnTrash]
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            let is_default = st.doc.get("is_default").is_some_and(pyval::truthy);
            match ev {
                Event::Validate => validate(ctx, st, is_default).await?,
                Event::OnUpdate if is_default => {
                    if let Some(old) = previous_default(ctx, st).await? {
                        let off = [("is_default", Value::Int(0))];
                        dbapi::set_value(ctx, TEMPLATE, &json!(old), &off).await?;
                    }
                }
                Event::OnTrash if is_default => {
                    let message = "Default Address Template cannot be deleted";
                    return Err(dbapi::throw(ctx, message));
                }
                Event::OnUpdate | Event::OnTrash => {}
                _ => return Err(dbapi::unclaimed(TEMPLATE, ev)),
            }
            Ok(None)
        })
    }
}

async fn validate(ctx: &mut Ctx, st: &mut DocState, is_default: bool) -> FrappeResult<()> {
    let template = field(st, "template");
    if template.is_empty() {
        st.doc.set("template", DEFAULT_TEMPLATE);
    } else {
        let importing = ctx.flags.in_migrate || ctx.flags.in_install.is_some();
        let error = check_syntax(ctx, template).await?;
        validate_template(error, importing)?;
    }
    if !is_default && previous_default(ctx, st).await?.is_none() {
        st.doc.set("is_default", Value::Int(1));
        if karat_auth::hooks::is_setup_complete(ctx).await? {
            let message = "Setting this Address Template as default as there is no other default";
            ctx.msgprint(MsgPrint::new(message))?;
        }
    }
    Ok(())
}

async fn previous_default(ctx: &mut Ctx, st: &DocState) -> FrappeResult<Option<String>> {
    let filters = json!({ "is_default": 1, "name": ["!=", field(st, "name")] });
    dbapi::get_text(ctx, TEMPLATE, &filters, "name").await
}

fn get_default_address_template<'a>(_ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async { Ok(Some(json!(DEFAULT_TEMPLATE))) })
}

/// `render_address(address_dict)`: a dict from the client as it is, or an Address that the user may read.
fn get_address_display<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let address = match args.get("address_dict") {
            Some(Json::Object(m)) if !m.is_empty() => m.clone(),
            Some(Json::String(name)) if !name.is_empty() => {
                let st = dbapi::get_doc(ctx, ADDRESS, name).await?;
                lifecycle::check_permission(ctx, &st, "read").await?;
                as_dict(&st.doc, &st.metas, AsDict::default())?
            }
            _ => return Ok(None),
        };
        render_address(ctx, address)
            .await
            .map(|html| Some(json!(html)))
    })
}

async fn render_address(ctx: &mut Ctx, address: Map<String, Json>) -> FrappeResult<String> {
    let country = address.get("country").cloned().unwrap_or_default();
    let (name, template) = address_template(ctx, &country).await?;
    let tr = Translator::load(ctx, "get_address_display").await?;
    let [html] = render_translated(ctx, tr, &name, [template], address).await?;
    Ok(html)
}

/// The template of that country, or the default template.
async fn address_template(ctx: &mut Ctx, country: &Json) -> FrappeResult<(String, String)> {
    for filters in [json!({ "country": country }), json!({ "is_default": 1 })] {
        let row = dbapi::get_tuple(ctx, TEMPLATE, &filters, &["name", "template"]).await?;
        if let Some([name, template]) = row.as_deref() {
            return Ok((pyval::cstr(name), pyval::cstr(template)));
        }
    }
    let message = "No default Address Template found. Please create a new one from Setup > Printing and Branding > \
                   Address Template.";
    Err(dbapi::throw(ctx, message))
}

fn get_default_address_method<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default();
        let name = args.get("name").cloned().unwrap_or_default();
        let sort_key = args.str("sort_key").unwrap_or("is_primary_address");
        let found = get_default_address(ctx, doctype, &name, sort_key).await?;
        Ok(found.map(Json::String))
    })
}

fn is_link(row: &Document, doctype: &str, name: &str) -> bool {
    let get = |field| row.get(field).map(pyval::cstr);
    get("link_doctype").as_deref() == Some(doctype) && get("link_name").as_deref() == Some(name)
}

fn remove_link<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let get = |key| args.str(key).unwrap_or_default();
        let (doctype, name) = (get("doctype"), get("name"));
        let (link_doctype, link_name) = (get("link_doctype"), get("link_name"));
        if !matches!(doctype, "Address" | "Contact") {
            return Err(dbapi::throw(ctx, "Can only unlink an Address or a Contact"));
        }
        let mut st = dbapi::get_doc(ctx, doctype, name).await?;
        lifecycle::check_permission(ctx, &st, "write").await?;
        let links = st.doc.children.entry("links".to_owned()).or_default();
        let before = links.len();
        links.retain(|row| !is_link(row, link_doctype, link_name));
        if links.len() == before {
            return Ok(None);
        }
        lifecycle::save(ctx, &mut st).await?;
        clear_stale_primary_link(ctx, doctype, name, link_doctype, link_name).await?;
        Ok(None)
    })
}

/// Clears primary address or contact fields (their name contains "primary") that still point to the record being
/// unlinked, together with their `fetch_from` fields.
async fn clear_stale_primary_link(
    ctx: &mut Ctx,
    doctype: &str,
    name: &str,
    link_doctype: &str,
    link_name: &str,
) -> FrappeResult<()> {
    let meta = karat_meta::get_meta(ctx, link_doctype).await?;
    let mut stale = Vec::new();
    for df in meta.link_fields() {
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        let is_primary = df.fieldtype() == "Link"
            && df.options() == Some(doctype)
            && fieldname.to_lowercase().contains("primary");
        if is_primary {
            let filters = json!(link_name);
            let value = dbapi::get_text(ctx, link_doctype, &filters, fieldname).await?;
            if value.as_deref() == Some(name) {
                stale.push(fieldname);
            }
        }
    }
    if stale.is_empty() {
        return Ok(());
    }
    let perm = HasPerm::new(link_doctype, "write").name(link_name);
    karat_perm::has_permission_or_throw(ctx, perm).await?;

    let mut updates: Vec<(&str, Value)> = stale.iter().map(|f| (*f, Value::Null)).collect();
    for df in &meta.fields {
        let source = df.get_str("fetch_from").and_then(|f| f.split('.').next());
        if let (Some(source), Some(fieldname)) = (source, df.fieldname())
            && stale.contains(&source)
            && !stale.contains(&fieldname)
        {
            updates.push((fieldname, Value::Null));
        }
    }
    dbapi::set_value(ctx, link_doctype, &json!(link_name), &updates).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The embedded copy equals the upstream file (read when `reference/` exists).
    #[test]
    fn default_template() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../reference/frappe/frappe/contacts/doctype/address_template/address_template.jinja"
        );
        match std::fs::read_to_string(path) {
            Ok(upstream) => assert_eq!(upstream, DEFAULT_TEMPLATE),
            Err(_) => eprintln!("reference/frappe does not exist, skipped"),
        }
    }
}
