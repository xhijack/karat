//! Identity and columns of sidebar rows, used by the read path (`karat-desk`, `nav/keys.rs`) and the write path
//! ([`crate::custom_sidebar`]).
//!
//! - Item columns (`desk/doctype/sidebar_item/sidebar_item.py`: `payload_columns`, `as_item_type_columns`,
//!   `item_type_columns`, `as_payload_row`): the old shape `type`/`link_type` and the item type shape
//!   `item_type`/`link_doctype`.
//! - Identity (`desk/doctype/sidebar/sidebar.py`: `is_linked`, `item_key`, `unlinked_key`, `is_computed_key`). An item
//!   without a link uses `sha1("<type>|<label>")[:10]` (crate `sha1`, M4-D6).

use karat_core::pystr::truthy;
use serde_json::{Map, Value as Json};
use sha1::{Digest, Sha1};

/// One navigation row or entry (Python dict).
pub type Item = Map<String, Json>;

/// `sidebar_item.py:UNLINKED_PAYLOAD_TYPES`: item types whose payload `type` is not their own name.
const UNLINKED_PAYLOAD_TYPES: [(&str, &str); 2] =
    [("Section", "Section Break"), ("Spacer", "Spacer")];

/// `sidebar_item.py:DESK_LINK_TYPES`: the kinds that `link_type` can name; each is `type: Link` in the payload.
pub const DESK_LINK_TYPES: [&str; 6] =
    ["DocType", "Page", "Report", "Workspace", "Dashboard", "URL"];

/// `sidebar_item.py:OLD_VALUES`: old values by their lower case form.
const OLD_VALUES: [&str; 9] = [
    "Link",
    "Section Break",
    "Spacer",
    "DocType",
    "Page",
    "Report",
    "Workspace",
    "Dashboard",
    "URL",
];

/// `sidebar.py:LINKED_IDENTITY_FIELDS`.
pub const LINKED_IDENTITY_FIELDS: [&str; 6] =
    ["type", "link_type", "link_to", "url", "filters", "route"];

/// `row.get(field)` with `None` for a missing key.
fn get(row: &Item, field: &str) -> Json {
    row.get(field).cloned().unwrap_or(Json::Null)
}

/// Python `str(v)` for a cell value (text as is; numbers and other values as JSON text).
fn py_text(v: &Json) -> String {
    match v {
        Json::String(s) => s.clone(),
        Json::Null => "None".into(),
        Json::Bool(true) => "True".into(),
        Json::Bool(false) => "False".into(),
        other => other.to_string(),
    }
}

/// `value or ""`, then `str`: a falsy value becomes empty text.
fn or_empty(v: &Json) -> String {
    if truthy(v) { py_text(v) } else { String::new() }
}

/// `sidebar_item.py:as_item_type_columns(type, link_type)`: `item_type` and `link_doctype` for a row in the old
/// shape, whatever its letter case.
pub fn as_item_type_columns(type_: &Json, link_type: &Json) -> (Json, Json) {
    // `OLD_VALUES.get(value.strip().lower(), value) if value else value`
    let fold = |v: &Json| -> Json {
        if !truthy(v) {
            return v.clone();
        }
        let Json::String(s) = v else {
            return v.clone();
        };
        let lowered = s.trim().to_lowercase();
        OLD_VALUES
            .iter()
            .find(|o| o.to_lowercase() == lowered)
            .map_or_else(|| v.clone(), |o| Json::String((*o).to_owned()))
    };
    let (t, lt) = (fold(type_), fold(link_type));
    match t.as_str() {
        Some("Section Break") => return (Json::String("Section".into()), lt),
        Some("Spacer") => return (t, lt),
        _ => {}
    }
    if truthy(&t) && t.as_str() != Some("Link") {
        return (t, lt);
    }
    if lt.as_str() == Some("URL") {
        return (Json::String("URL".into()), Json::Null);
    }
    // `return link_type or None, link_type or None`
    if truthy(&lt) {
        (lt.clone(), lt)
    } else {
        (Json::Null, Json::Null)
    }
}

/// `sidebar_item.py:item_type_columns(row)`: `item_type` and `link_doctype` of a stored row or payload entry.
pub fn item_type_columns(row: &Item) -> (Json, Json) {
    let item_type = get(row, "item_type");
    if truthy(&item_type) {
        return (item_type, get(row, "link_doctype"));
    }
    as_item_type_columns(&get(row, "type"), &get(row, "link_type"))
}

/// `sidebar_item.py:payload_columns(row)`: the `type` and `link_type` that Desk reads for a stored row or payload
/// entry.
pub fn payload_columns(row: &Item) -> (Json, Json) {
    let item_type = get(row, "item_type");
    if !truthy(&item_type) {
        return (get(row, "type"), get(row, "link_type"));
    }
    let link_doctype = get(row, "link_doctype");
    let it = item_type.as_str().unwrap_or_default();
    if let Some((_, payload)) = UNLINKED_PAYLOAD_TYPES.iter().find(|(t, _)| *t == it) {
        return (Json::String((*payload).to_owned()), link_doctype);
    }
    if it == "URL" {
        return (Json::String("Link".into()), Json::String("URL".into()));
    }
    if DESK_LINK_TYPES.contains(&it) {
        let lt = if truthy(&link_doctype) {
            link_doctype
        } else {
            item_type.clone()
        };
        return (Json::String("Link".into()), lt);
    }
    (item_type, link_doctype)
}

/// `sidebar_item.py:as_payload_row(row)`: `type`/`link_type` replace `item_type`/`link_doctype` (in place;
/// existing `type`/`link_type` keys keep their position).
pub fn as_payload_row(mut row: Item) -> Item {
    let (t, lt) = payload_columns(&row);
    row.insert("type".into(), t);
    row.insert("link_type".into(), lt);
    row.shift_remove("item_type");
    row.shift_remove("link_doctype");
    row
}

/// `sidebar.py:is_linked(item)`: a row that links somewhere (not a Section Break or spacer).
pub fn is_linked(item: &Item) -> bool {
    item.get("link_to").is_some_and(truthy) || item.get("url").is_some_and(truthy)
}

/// `sidebar.py:item_key(item)`: the identity of one sidebar item.
///
/// A fixed key (without `|`) wins; a linked item uses the columns of `LINKED_IDENTITY_FIELDS` (the payload version of
/// `type`/`link_type`, `|route` only when present); an item without a link uses the stored `key` or [`unlinked_key`].
pub fn item_key(item: &Item) -> String {
    let key = get(item, "key");
    let stored = truthy(&key).then(|| py_text(&key));
    if !is_linked(item) {
        return stored.unwrap_or_else(|| unlinked_key(item));
    }
    if let Some(k) = &stored
        && !k.contains('|')
    {
        return k.clone();
    }
    let (t, lt) = payload_columns(item);
    let columns = [
        or_empty(&t),
        or_empty(&lt),
        or_empty(&get(item, "link_to")),
        or_empty(&get(item, "url")),
        or_empty(&get(item, "filters")),
    ];
    let joined = columns.join("|");
    let route = get(item, "route");
    if truthy(&route) {
        format!("{joined}|{}", py_text(&route))
    } else {
        joined
    }
}

/// `sidebar.py:is_computed_key(key)`: the form of an [`unlinked_key`] key (10 lower case hex digits).
pub fn is_computed_key(key: &str) -> bool {
    key.len() == 10
        && key
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// `sidebar.py:unlinked_key(item)`: `sha1("<type payload>|<label>").hexdigest()[:10]`.
pub fn unlinked_key(item: &Item) -> String {
    let (t, _) = payload_columns(item);
    let identity = format!("{}|{}", or_empty(&t), or_empty(&get(item, "label")));
    let digest = Sha1::digest(identity.as_bytes());
    let mut hex = String::with_capacity(40);
    for b in digest.iter() {
        hex.push_str(&format!("{b:02x}"));
    }
    hex.truncate(10);
    hex
}
