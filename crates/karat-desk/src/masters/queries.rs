//! Link field queries for contacts, addresses, and Log Settings (registered in `crate::search::queries::QUERIES`).

use crate::client::frappe_get_list;
use crate::search::pyfn::Cell;
use crate::search::queries::{QueryCall, sanitize_inputs};
use crate::search::widget::{Outcome, Rows, SearchArgs, search_widget};
use karat_core::model::META_DEFAULT_FIELDS;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::QueryOutput;
use karat_db::query::py::{truthy, type_name};
use karat_doc::masters::dbapi::pluck;
use karat_doc::masters::linked_contacts::LinkedContacts;
use karat_doc::masters::log_settings::supports_log_clearing;
use karat_doc::pyval;
use serde_json::{Map, Value as Json, json};
use std::collections::BTreeSet;

pub const FILTER_DOCTYPES: &str =
    "frappe.contacts.address_and_contact.filter_dynamic_link_doctypes";
pub const ADDRESS_QUERY: &str = "frappe.contacts.doctype.address.address.address_query";
pub const CONTACT_QUERY: &str = "frappe.contacts.doctype.contact.contact.contact_query";
pub const LOG_DOCTYPES: &str = "frappe.core.doctype.log_settings.log_settings.get_log_doctypes";

const ADDRESS: &str = "Address";
const CONTACT: &str = "Contact";

type Found<'a> = BoxFuture<'a, FrappeResult<Rows>>;

fn no_attribute(value: &Json, attr: &str) -> FrappeError {
    let message = format!("'{}' object has no attribute '{attr}'", type_name(value));
    FrappeError::new(ExcType::AttributeError, message)
}

/// `filters.pop(...)`: only a dict has `pop`.
fn dict_filters(filters: Json) -> FrappeResult<Map<String, Json>> {
    match filters {
        Json::Object(m) => Ok(m),
        other => Err(no_attribute(&other, "pop")),
    }
}

fn single_column(names: impl IntoIterator<Item = String>) -> Rows {
    let cell = |name| vec![Cell::plain(Value::Str(name))];
    Rows::Lists(names.into_iter().map(cell).collect())
}

/// `contacts/address_and_contact.py:filter_dynamic_link_doctypes`: DocTypes that have a field matching `filters`
/// and that the user may read.
pub fn filter_dynamic_link_doctypes<'a>(ctx: &'a mut Ctx, call: QueryCall) -> Found<'a> {
    Box::pin(async move {
        if !sanitize_inputs(ctx, &call).await? {
            return Ok(Rows::Lists(Vec::new()));
        }
        let mut filters = match call.filters {
            Json::Object(m) => m,
            ref other if !truthy(other) => Map::new(),
            other => return Err(no_attribute(&other, "update")),
        };
        let txt = call.txt.to_lowercase();
        let matching = |names: Vec<String>| {
            let names = names.into_iter();
            names.filter(|d| d.to_lowercase().contains(&txt)).collect()
        };
        let standard = pluck(ctx, "DocField", json!(filters), "parent").await?;
        let mut doctypes: BTreeSet<String> = matching(standard);
        filters.insert("dt".to_owned(), json!(["not in", doctypes]));
        let custom: BTreeSet<String> =
            matching(pluck(ctx, "Custom Field", json!(filters), "dt").await?);
        doctypes.extend(custom);
        let readable = karat_perm::hooks::desk::doctypes_with_read(ctx, "").await?;
        doctypes.retain(|d| readable.contains(d));
        Ok(single_column(doctypes))
    })
}

/// `contacts/doctype/address/address.py:address_query`: the normal Address search, limited to linked addresses.
pub fn address_query<'a>(ctx: &'a mut Ctx, call: QueryCall) -> Found<'a> {
    Box::pin(async move {
        if !sanitize_inputs(ctx, &call).await? {
            return Ok(Rows::Lists(Vec::new()));
        }
        let mut filters = dict_filters(call.filters)?;
        let mut link = Map::new();
        link.insert("parenttype".to_owned(), json!(ADDRESS));
        for key in ["link_doctype", "link_name"] {
            if let Some(value) = filters.shift_remove(key).filter(truthy) {
                link.insert(key.to_owned(), value);
            }
        }
        let mut list: Vec<Json> = filters.iter().map(|(k, v)| json!([k, "=", v])).collect();
        if link.len() > 1 {
            // Child table filters are rejected for a user with only select permission, so the addresses are looked up
            // first.
            let names = pluck(ctx, "Dynamic Link", Json::Object(link), "parent").await?;
            list.push(json!(["name", "in", names]));
        }
        let mut args = SearchArgs {
            doctype: ADDRESS.to_owned(),
            txt: call.txt,
            searchfield: Some(call.searchfield),
            start: json!(call.start),
            page_length: json!(call.page_length),
            filters: Json::Array(list),
            ..SearchArgs::default()
        };
        if call.ignore_user_permissions_for_doctype.as_deref() == Some(ADDRESS) {
            // `search_widget` checks the flag again, so it needs the source field.
            args.ignore_user_permissions = true;
            args.reference_doctype = call.reference_doctype;
            args.link_fieldname = call.link_fieldname;
        }
        match search_widget(ctx, args).await? {
            Outcome::Rows(rows) => Ok(rows),
            Outcome::NotFoundPage => Ok(Rows::Lists(Vec::new())),
        }
    })
}

/// `contacts/doctype/contact/contact.py:contact_query`: contacts linked to one document, according to the user's
/// permissions.
pub fn contact_query<'a>(ctx: &'a mut Ctx, call: QueryCall) -> Found<'a> {
    Box::pin(async move {
        if !sanitize_inputs(ctx, &call).await? {
            return Ok(Rows::Lists(Vec::new()));
        }
        let searchfield = call.searchfield.as_str();
        let meta = karat_meta::get_meta(ctx, CONTACT).await?;
        if meta.get_field(searchfield).is_none() && !META_DEFAULT_FIELDS.contains(&searchfield) {
            return Ok(Rows::Lists(Vec::new()));
        }
        let mut filters = dict_filters(call.filters)?;
        let mut link = |key: &str| {
            let value = filters.shift_remove(key).filter(|v| !v.is_null());
            value.map(|v| pyval::cstr(&pyval::from_json(&v)))
        };
        let (link_doctype, link_name) = (link("link_doctype"), link("link_name"));

        let ignored = call.ignore_user_permissions_for_doctype.as_deref();
        let search = LinkedContacts {
            link_doctype,
            link_name,
            ignore_user_permissions: ignored == Some(CONTACT),
            searchfield: call.searchfield.clone(),
            txt: call.txt,
            start: call.start,
            page_length: call.page_length,
        };
        let rows = search.run(ctx).await?.into_iter();
        let cells = rows.map(|r| r.into_values().map(Cell::plain).collect());
        Ok(Rows::Lists(cells.collect()))
    })
}

/// `core/doctype/log_settings/log_settings.py:get_log_doctypes`.
pub fn get_log_doctypes<'a>(ctx: &'a mut Ctx, call: QueryCall) -> Found<'a> {
    Box::pin(async move {
        if !sanitize_inputs(ctx, &call).await? {
            return Ok(Rows::Lists(Vec::new()));
        }
        let mut filters = match call.filters {
            Json::Array(list) => list,
            ref other if !truthy(other) => Vec::new(),
            other => return Err(no_attribute(&other, "extend")),
        };
        filters.push(json!(["istable", "=", 0]));
        filters.push(json!(["issingle", "=", 0]));
        filters.push(json!(["name", "like", format!("%%{}%%", call.txt)]));
        let mut args = Map::new();
        args.insert("filters".to_owned(), Json::Array(filters));
        args.insert("pluck".to_owned(), json!("name"));
        let names = match frappe_get_list(ctx, "DocType", args).await? {
            QueryOutput::Pluck(names) => names,
            _ => Vec::new(),
        };
        let mut supported = Vec::new();
        for name in names.iter().map(pyval::cstr) {
            if supports_log_clearing(&name)? {
                supported.push(name);
            }
        }
        // `supported[start:page_len]`.
        let start = usize::try_from(call.start).unwrap_or(0);
        let end = usize::try_from(call.page_length).unwrap_or(0);
        let page = supported.into_iter().take(end).skip(start);
        Ok(single_column(page))
    })
}
