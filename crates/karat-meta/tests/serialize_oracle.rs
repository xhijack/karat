//! Serialisation of `FormMeta.as_dict(no_nulls=True)` without a DB (FR-META-4): every document of the oracle fixture
//! (`get_meta_bundle`, orjson) is parsed back into [`DocMeta`] + assets, then serialised again and must be
//! identical byte for byte. Tests the rules of `_serialize` (`__dict__` order, empty lists at the end, nulls dropped,
//! bool) and `FormMeta.as_dict` (assets in set order, `ASSET_KEYS`, `masked_fields`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use indexmap::IndexMap;
use karat_core::json::orjson_dumps;
use karat_core::meta::DOCTYPE_TABLE_FIELDS;
use karat_core::{DocMeta, MetaRow, Value};
use karat_meta::{Asset, FormMeta};
use serde_json::{Map, Value as Json};
use std::path::PathBuf;
use std::sync::Arc;

fn fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(format!("bundle.{name}.oracle.json"));
    std::fs::read_to_string(path).unwrap()
}

fn to_value(j: &Json) -> Value {
    match j {
        Json::Null => Value::Null,
        Json::String(s) => Value::Str(s.clone()),
        Json::Number(n) if n.is_f64() => Value::Float(n.as_f64().unwrap()),
        Json::Number(n) => Value::Int(n.as_i64().unwrap()),
        other => Value::Json(other.clone()),
    }
}

fn row(j: &Json) -> MetaRow {
    let obj = j.as_object().unwrap();
    let doctype = obj["doctype"].as_str().unwrap().to_owned();
    let values: IndexMap<String, Value> = obj
        .iter()
        .filter(|(k, _)| k.as_str() != "doctype")
        .map(|(k, v)| (k.clone(), to_value(v)))
        .collect();
    MetaRow::new(doctype, values)
}

/// One document from `FormMeta.as_dict` -> (FormMeta, masked_fields).
fn rebuild(doc: &Map<String, Json>) -> (FormMeta, Vec<String>) {
    let mut meta = DocMeta::new(doc["name"].as_str().unwrap());
    let mut assets: IndexMap<&'static str, Asset> = IndexMap::new();
    let mut masked = Vec::new();
    let mut after_children = false;
    for (k, v) in doc {
        if k == "doctype" {
            continue;
        }
        if let Some(list) = meta.child_list_mut(k) {
            *list = v.as_array().unwrap().iter().map(row).collect();
            if DOCTYPE_TABLE_FIELDS.iter().any(|(f, _)| f == k) && !list.is_empty() {
                after_children = true;
            }
            continue;
        }
        if k == "is_large_table" {
            meta.is_large_table = v.as_bool();
            continue;
        }
        if k == "masked_fields" {
            masked = v
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s.as_str().unwrap().to_owned())
                .collect();
            continue;
        }
        if k.starts_with("__") {
            let key: &'static str = Box::leak(k.clone().into_boxed_str());
            match v {
                Json::Null => {}
                Json::String(s) => {
                    assets.insert(key, Asset::Str(s.clone()));
                }
                Json::Bool(b) => {
                    assets.insert(key, Asset::Bool(*b));
                }
                other => {
                    assets.insert(key, Asset::Json(other.clone()));
                }
            }
            continue;
        }
        if after_children {
            meta.extra_attrs.insert(k.clone(), to_value(v));
        } else {
            meta.attrs.insert(k.clone(), to_value(v));
        }
    }
    (FormMeta::from_parts(Arc::new(meta), assets), masked)
}

fn roundtrip(name: &str) {
    let want = fixture(name);
    let docs: Json = serde_json::from_str(&want).unwrap();
    let rebuilt: Vec<Json> = docs
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            let (form, masked) = rebuild(d.as_object().unwrap());
            Json::Object(form.to_json(true, &masked))
        })
        .collect();
    assert_eq!(orjson_dumps(&Json::Array(rebuilt)), want, "{name}");
}

#[test]
fn kt_simple() {
    roundtrip("KT_Simple");
}

#[test]
fn page_and_has_role() {
    // Page: `__js` from page.js right after `is_large_table`; Has Role (child): all assets null,
    // `permissions: []` after `__assets_loaded`.
    roundtrip("Page");
}

#[test]
fn kt_parent_and_child() {
    roundtrip("KT_Parent");
}

#[test]
fn docshare_custom_field() {
    roundtrip("DocShare");
}

#[test]
fn user_type_dashboard() {
    roundtrip("User_Type");
}

#[test]
fn web_page_hook_js() {
    roundtrip("Web_Page");
}

#[test]
fn no_nulls_false_writes_null_in_place() {
    // `as_dict(no_nulls=False)`: NULL columns stay at their `__dict__` position, None assets take part in the loop.
    let mut meta = DocMeta::new("X");
    meta.attrs.insert("name".into(), Value::from("X"));
    meta.attrs.insert("description".into(), Value::Null);
    meta.is_large_table = Some(false);
    let mut assets = IndexMap::new();
    assets.insert("__custom_js", Asset::Str("a".into()));
    assets.insert("__templates", Asset::Null);
    assets.insert("__assets_loaded", Asset::Bool(true));
    let form = FormMeta::from_parts(Arc::new(meta), assets);
    let out = form.to_json(false, &[]);
    let keys: Vec<&str> = out.keys().map(String::as_str).collect();
    assert_eq!(
        &keys[..8],
        [
            "doctype",
            "name",
            "description",
            "is_large_table",
            "__custom_js",
            "__templates",
            "__assets_loaded",
            "fields"
        ]
    );
    assert_eq!(out["__js"], Json::Null);
    assert_eq!(keys.last(), Some(&"masked_fields"));
}
