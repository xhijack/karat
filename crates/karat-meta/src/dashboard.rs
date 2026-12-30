//! `Meta.get_dashboard_data` and `Meta.add_doctype_links` (`frappe/model/meta.py`) for `__dashboard`.
//!
//! The upstream `<doctype>_dashboard.py` modules are Python code; Karat uses a static registry of hand-ported modules
//! (in frappe only `core/doctype/user_type/user_type_dashboard.py`; karat_fixtures has none) and the `dashboards()` of
//! Rust apps ([`karat_sdk::app::AppDef::dashboards`]). Modules of Python apps: STUB S-META-06.

use crate::error::MetaError;
use karat_core::{DocMeta, MetaRow, Value};
use serde_json::{Map, Value as Json, json};

/// `get_data()` of the ported `<doctype>_dashboard.py` modules, per (app, DocType).
fn dashboard_module(app: &str, doctype: &str) -> Option<Json> {
    match (app, doctype) {
        // frappe/core/doctype/user_type/user_type_dashboard.py:get_data
        ("frappe", "User Type") => Some(json!({
            "fieldname": "user_type",
            "transactions": [{"label": "Reference", "items": ["User"]}],
        })),
        _ => app_dashboard(app, doctype).map(|get_data| get_data()),
    }
}

/// `get_data` of a Rust app for this DocType.
pub fn app_dashboard(app: &str, doctype: &str) -> Option<karat_sdk::app::DashboardFn> {
    let def = karat_sdk::app::apps().get(app)?;
    def.dashboards
        .iter()
        .find(|(dt, _)| *dt == doctype)
        .map(|(_, get_data)| *get_data)
}

/// `get_dashboard_data()` without the hook `override_doctype_dashboards` (checked by the caller).
///
/// `module_file_exists`: the file `<scrub(name)>_dashboard.py` exists in the DocType directory, or a Rust app registers
/// an [`app_dashboard`]. Changes `meta.links` (attribute `added` per row, like upstream, which mutates the link
/// documents).
pub fn get_dashboard_data(
    meta: &mut DocMeta,
    app: Option<&str>,
    module_file_exists: bool,
) -> Result<Map<String, Json>, MetaError> {
    let mut data = Map::new();
    if !meta.custom() && module_file_exists {
        let app = app.unwrap_or_default();
        match dashboard_module(app, &meta.name) {
            Some(Json::Object(m)) => data = m,
            _ => {
                // STUB S-META-06
                return Err(MetaError::Unsupported(format!(
                    "dashboard module {}_dashboard.py not ported yet",
                    crate::modules::scrub(&meta.name)
                )));
            }
        }
    }
    add_doctype_links(&mut data, &mut meta.links);
    Ok(data)
}

/// `bool(x)` for a JSON value (an attribute of `frappe._dict`, `None` when absent).
fn truthy(v: Option<&Json>) -> bool {
    v.is_some_and(karat_core::pystr::truthy)
}

/// Python dict key from a cell value (orjson `OPT_NON_STR_KEYS`: `None` -> `"null"`).
fn key_of(v: Option<&Value>) -> String {
    match v {
        Some(Value::Str(s)) => s.clone(),
        Some(Value::Int(i)) => i.to_string(),
        Some(Value::Null) | None => "null".into(),
        Some(other) => match other.to_json() {
            Json::String(s) => s,
            j => j.to_string(),
        },
    }
}

fn json_of(v: Option<&Value>) -> Json {
    v.map_or(Json::Null, Value::to_json)
}

/// `Meta.add_doctype_links(data)`.
pub fn add_doctype_links(data: &mut Map<String, Json>, links: &mut [MetaRow]) {
    if !truthy(data.get("transactions")) {
        data.insert("transactions".into(), Json::Array(Vec::new()));
    }
    if !truthy(data.get("non_standard_fieldnames")) {
        data.insert("non_standard_fieldnames".into(), Json::Object(Map::new()));
    }
    if !truthy(data.get("internal_links")) {
        data.insert("internal_links".into(), Json::Object(Map::new()));
    }

    for link in links.iter_mut() {
        link.set("added", Value::Json(Json::Bool(false)));
        if link.truthy("hidden") {
            continue;
        }
        let is_child_table = link.truthy("is_child_table");
        // `doctype = link.parent_doctype or link.link_doctype`
        let doctype = if link.truthy("parent_doctype") {
            json_of(link.get("parent_doctype"))
        } else {
            json_of(link.get("link_doctype"))
        };
        let link_group = link.get("group").cloned();
        let link_doctype_key = key_of(link.get("link_doctype"));
        let link_fieldname = json_of(link.get("link_fieldname"));

        if let Some(Json::Array(groups)) = data.get_mut("transactions") {
            for group in groups.iter_mut() {
                let Json::Object(group) = group else { continue };
                // `if link.group and _(group.label) == _(link.group)` (English: identity).
                let label_matches = value_truthy_json(link_group.as_ref())
                    && group.get("label") == Some(&json_of(link_group.as_ref()));
                if !label_matches {
                    continue;
                }
                if let Some(Json::Array(items)) = group.get_mut("items")
                    && !items.contains(&doctype)
                {
                    items.push(doctype.clone());
                }
                link.set("added", Value::Json(Json::Bool(true)));
                // `group = frappe._dict(group)` copies the dict: `group["fieldnames"] = {}` on the copy is lost,
                // but a `fieldnames` dict that already exists is the same object in the original dict.
                if !is_child_table
                    && let Some(Json::Object(fieldnames)) = group.get_mut("fieldnames")
                {
                    fieldnames.insert(link_doctype_key.clone(), link_fieldname.clone());
                }
            }
        }

        if !link.truthy("added") {
            let mut new_group = Map::new();
            new_group.insert("label".into(), json_of(link_group.as_ref()));
            new_group.insert("items".into(), Json::Array(vec![doctype.clone()]));
            if !is_child_table {
                let mut fieldnames = Map::new();
                fieldnames.insert(link_doctype_key.clone(), link_fieldname.clone());
                new_group.insert("fieldnames".into(), Json::Object(fieldnames));
            }
            if let Some(Json::Array(groups)) = data.get_mut("transactions") {
                groups.push(Json::Object(new_group));
            }
        }

        if !truthy(data.get("fieldname")) && karat_core::pystr::truthy(&link_fieldname) {
            data.insert("fieldname".into(), link_fieldname.clone());
        }

        if !is_child_table {
            if let Some(Json::Object(m)) = data.get_mut("non_standard_fieldnames") {
                m.insert(link_doctype_key, link_fieldname);
            }
        } else if let Some(Json::Object(m)) = data.get_mut("internal_links") {
            m.insert(
                key_of(link.get("parent_doctype")),
                Json::Array(vec![json_of(link.get("table_fieldname")), link_fieldname]),
            );
        }
    }
}

fn value_truthy_json(v: Option<&Value>) -> bool {
    karat_core::meta::value_truthy(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use indexmap::IndexMap;

    fn link(group: &str, link_doctype: &str, fieldname: &str) -> MetaRow {
        let mut v = IndexMap::new();
        v.insert("name".into(), Value::from(format!("l-{link_doctype}")));
        v.insert("group".into(), Value::from(group));
        v.insert("link_doctype".into(), Value::from(link_doctype));
        v.insert("link_fieldname".into(), Value::from(fieldname));
        v.insert("hidden".into(), Value::Int(0));
        v.insert("is_child_table".into(), Value::Int(0));
        MetaRow::new("DocType Link", v)
    }

    #[test]
    fn empty_has_three_keys() {
        let mut data = Map::new();
        add_doctype_links(&mut data, &mut []);
        assert_eq!(
            Json::Object(data).to_string(),
            r#"{"transactions":[],"non_standard_fieldnames":{},"internal_links":{}}"#
        );
    }

    #[test]
    fn groups_merged_and_added() {
        // Pattern of the User meta (oracle): the Logs group holds three links.
        let mut links = vec![
            link("Profile", "Contact", "user"),
            link("Logs", "Access Log", "user"),
            link("Logs", "Activity Log", "user"),
        ];
        let mut data = Map::new();
        add_doctype_links(&mut data, &mut links);
        assert_eq!(
            Json::Object(data).to_string(),
            concat!(
                r#"{"transactions":[{"label":"Profile","items":["Contact"],"fieldnames":{"Contact":"user"}},"#,
                r#"{"label":"Logs","items":["Access Log","Activity Log"],"fieldnames":{"Access Log":"user","Activity Log":"user"}}],"#,
                r#""non_standard_fieldnames":{"Contact":"user","Access Log":"user","Activity Log":"user"},"#,
                r#""internal_links":{},"fieldname":"user"}"#
            )
        );
        let added: Vec<Json> = links
            .iter()
            .map(|l| l.get("added").map(Value::to_json).unwrap_or_default())
            .collect();
        assert_eq!(added, [json!(false), json!(false), json!(true)]);
    }

    #[test]
    fn hidden_and_child_table() {
        let mut hidden = link("G", "A", "a");
        hidden.set("hidden", Value::Int(1));
        let mut child = link("G", "B", "b");
        child.set("is_child_table", Value::Int(1));
        child.set("parent_doctype", Value::from("P"));
        child.set("table_fieldname", Value::from("items"));
        let mut links = vec![hidden, child];
        let mut data = Map::new();
        add_doctype_links(&mut data, &mut links);
        let j = Json::Object(data);
        assert_eq!(j["transactions"], json!([{"label": "G", "items": ["P"]}]));
        assert_eq!(j["internal_links"], json!({"P": ["items", "b"]}));
        assert_eq!(j["non_standard_fieldnames"], json!({}));
        assert_eq!(links[0].get("added"), Some(&Value::Json(json!(false))));
    }

    #[test]
    fn user_type_modules() {
        let mut meta = DocMeta::new("User Type");
        meta.attrs.insert("custom".into(), Value::Int(0));
        let data = get_dashboard_data(&mut meta, Some("frappe"), true).unwrap();
        assert_eq!(
            Json::Object(data).to_string(),
            r#"{"fieldname":"user_type","transactions":[{"label":"Reference","items":["User"]}],"non_standard_fieldnames":{},"internal_links":{}}"#
        );
        let mut other = DocMeta::new("X");
        assert!(get_dashboard_data(&mut other, Some("frappe"), true).is_err());
        assert!(get_dashboard_data(&mut other, Some("frappe"), false).is_ok());
    }
}
