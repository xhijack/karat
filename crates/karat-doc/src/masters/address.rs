//! Address (`contacts/doctype/address/address.py`). The display and Address Template are in `karat_desk::contacts`,
//! because the templates are Jinja.

use super::dbapi::{self, field};
use crate::contact::{deduplicate_dynamic_links, exists_name, may_write, set_link_title};
use crate::controller::{ControllerRegistry, DocController, Event};
use crate::translate::translate;
use crate::{DocState, load, pyval};
use karat_core::{BoxFuture, Ctx, Document, FrappeResult, Value};
use karat_db::query::ExecuteArgs;
use serde_json::{Value as Json, json};
use std::sync::Arc;

pub const DOCTYPE: &str = "Address";

const PREFERRED: [&str; 2] = ["is_primary_address", "is_shipping_address"];

struct AddressController;

pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(AddressController));
}

impl DocController for AddressController {
    /// All events, because the manifest marks all of them due to `__setup__`. It only holds
    /// `self.flags.linked = False`, a flag that is not read anywhere.
    fn events(&self) -> &'static [Event] {
        crate::file::EVENTS
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::Autoname => autoname(ctx, st).await?,
                Event::Validate => {
                    link_address(ctx, st).await?;
                    validate_preferred_address(ctx, st).await?;
                    set_link_title(ctx, st).await?;
                    deduplicate_dynamic_links(st)?;
                }
                // No body in `Address` (only `__setup__`).
                _ => {}
            }
            Ok(None)
        })
    }
}

fn links(st: &DocState) -> &[Document] {
    st.doc.children.get("links").map_or(&[], Vec::as_slice)
}

fn text(row: &Document, name: &str) -> String {
    row.get(name).map(pyval::cstr).unwrap_or_default()
}

async fn autoname(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if field(st, "address_title").is_empty()
        && let Some(link) = links(st).first()
    {
        let title = Some(text(link, "link_title")).filter(|t| !t.is_empty());
        let title = title.unwrap_or_else(|| text(link, "link_name"));
        st.doc.set("address_title", Value::Str(title));
    }
    let title = field(st, "address_title");
    if title.is_empty() {
        return Err(dbapi::throw(ctx, "Address Title is mandatory."));
    }
    // The name uses the translated type, the series does not.
    let address_type = field(st, "address_type");
    let translated = translate(ctx, &address_type).await?;
    let mut name = format!("{}-{}", title.trim(), translated.trim());
    if exists_name(ctx, DOCTYPE, &name).await? {
        let series = format!("{}-{}-.#", title.trim(), address_type.trim());
        name = crate::naming::make_autoname(ctx, &series, None, true).await?;
    }
    st.doc.set("name", Value::Str(name));
    Ok(())
}

/// `link_address`: without links, copy the links of the document owner's Contact.
async fn link_address(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if !links(st).is_empty() {
        return Ok(());
    }
    let filters = json!({ "email_id": field(st, "owner") });
    let Some(contact) = dbapi::get_text(ctx, "Contact", &filters, "name").await? else {
        return Ok(());
    };
    let Some(contact) = load::get_doc(ctx, "Contact", &contact, false).await? else {
        return Ok(());
    };
    for link in contact.doc.children.get("links").into_iter().flatten() {
        let row = json!({
            "link_doctype": link.get("link_doctype").map(Value::to_json),
            "link_name": link.get("link_name").map(Value::to_json),
        });
        crate::child::append(&mut st.doc, &st.metas, "links", Value::Json(row))?;
    }
    Ok(())
}

/// `validate_preferred_address`: the previous primary address of every linked document loses its flag. As upstream, the
/// address found can be this address itself; this save writes its flag again. If the user may not write one of them,
/// the old address stays as it is and the flag on this address is dropped.
async fn validate_preferred_address(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let own = field(st, "name");
    'field: for preferred in PREFERRED {
        if !st.doc.get(preferred).is_some_and(pyval::truthy) {
            continue;
        }
        let mut replaced = Vec::new();
        for link in links(st) {
            let sql = format!(
                "SELECT addr.`name` FROM `tabAddress` addr, `tabDynamic Link` dl WHERE dl.`parent` = addr.`name` AND \
                 dl.`link_doctype` = ? AND dl.`link_name` = ? AND IFNULL(addr.`disabled`, 0) = 0 AND `{preferred}` = 1"
            );
            let get = |f: &str| link.get(f).cloned().unwrap_or(Value::Null);
            let params = [get("link_doctype"), get("link_name")];
            let rows = karat_db::sql(&mut ctx.db, &sql, &params).await?;
            let names = rows.iter().filter_map(|r| dbapi::text(r, "name"));
            let names: Vec<String> = names.collect();
            for old in names.iter().filter(|old| **old != own) {
                if !may_write(ctx, st, old).await? {
                    st.doc.set(preferred, Value::Int(0));
                    continue 'field;
                }
            }
            let first = names.into_iter().find(|name| !replaced.contains(name));
            replaced.extend(first);
        }
        for old in replaced {
            dbapi::set_value(ctx, DOCTYPE, &json!(old), &[(preferred, Value::Int(0))]).await?;
        }
    }
    Ok(())
}

/// `get_default_address(doctype, name, sort_key="is_primary_address")`.
pub async fn get_default_address(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Json,
    sort_key: &str,
) -> FrappeResult<Option<String>> {
    if !PREFERRED.contains(&sort_key) {
        return Ok(None);
    }
    let args = ExecuteArgs::new()
        .set("fields", json!(["name"]))
        .set(
            "filters",
            json!([
                ["Dynamic Link", "link_doctype", "=", doctype],
                ["Dynamic Link", "link_name", "=", name],
                ["disabled", "=", 0]
            ]),
        )
        .set("order_by", json!(format!("{sort_key} DESC")))
        .set("limit_page_length", json!(1));
    let rows = dbapi::get_all(ctx, DOCTYPE, args).await?;
    Ok(rows.first().and_then(|r| dbapi::text(r, "name")))
}
