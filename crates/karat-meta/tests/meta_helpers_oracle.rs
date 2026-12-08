//! Helper meta murni `karat_core::DocMeta` (docs/m2/meta.md 2.3) atas meta yang dimuat Karat dari DB uji,
//! dibandingkan dengan keluaran `frappe.model.meta.Meta` oracle untuk 46 DocType (FR-META-1/2, QRY-1; 11 di
//! antaranya DocType fixture v3).
//!
//! Butuh DB pribadi berisi snapshot (bukan `karat_dev`):
//!
//! ```text
//! KARAT_DB=karat_m2s01 KARAT_SITES_DIR=var/sites-karat_m2s01 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m2s01 cargo test -p karat-meta --test meta_helpers_oracle
//! ```
//!
//! Fixture `tests/data/meta_helpers.oracle.json` dibangkitkan `tests/data/gen_meta_helpers.py` (bench console,
//! nol tulis). Tanpa `KARAT_TEST_SITES` uji dilewati.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::model::get_default_df;
use karat_core::{Ctx, DocMeta, FieldRef, MetaRow, RequestHead, SystemClock};
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";

async fn ctx() -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get(SITE).await.unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site,
        RequestHead::for_test("GET", "/api/method/x", &[]),
        Arc::new(SystemClock),
        ss,
    );
    ctx.set_user("Administrator", Some("System User".into()));
    Some(ctx)
}

fn fixture() -> Json {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/meta_helpers.oracle.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn names(rows: Vec<&MetaRow>) -> Json {
    json!(rows.iter().map(|r| r.fieldname()).collect::<Vec<_>>())
}

fn refs(rows: &[FieldRef<'_>]) -> Json {
    json!(rows.iter().map(FieldRef::fieldname).collect::<Vec<_>>())
}

fn strs(v: &Json) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_owned())
        .collect()
}

/// Hasil helper Karat untuk satu DocType dalam bentuk fixture oracle.
fn helpers(
    meta: &DocMeta,
    parent: Option<&DocMeta>,
    parent_dt: Option<&str>,
    want: &Json,
    roles: &Json,
) -> Json {
    let table_fields = |computed: bool| -> Json {
        if meta.name == "DocType" {
            json!(meta.table_doctypes(computed).keys().collect::<Vec<_>>())
        } else {
            names(meta.table_fields(computed))
        }
    };
    let mut by_link = serde_json::Map::new();
    for k in want["fields_to_fetch_by_link"].as_object().unwrap().keys() {
        by_link.insert(k.clone(), names(meta.fields_to_fetch(Some(k))));
    }
    let mut labels = serde_json::Map::new();
    for k in want["labels"].as_object().unwrap().keys() {
        labels.insert(k.clone(), json!(meta.label(k)));
    }
    let mut access = serde_json::Map::new();
    for key in want["permlevel_access"].as_object().unwrap().keys() {
        let mut parts = key.split('|');
        let (user, ptype, pt) = (
            parts.next().unwrap(),
            parts.next().unwrap(),
            parts.next().unwrap(),
        );
        let user_roles = strs(&roles[user]);
        let p = if pt.is_empty() { None } else { parent };
        access.insert(
            key.clone(),
            json!(meta.permlevel_access(ptype, &user_roles, p)),
        );
    }
    let mut default_df = serde_json::Map::new();
    for k in want["default_df"].as_object().unwrap().keys() {
        let v = get_default_df(k).map(|d| {
            let mut m = serde_json::Map::new();
            m.insert("fieldname".into(), json!(d.fieldname));
            m.insert("fieldtype".into(), json!(d.fieldtype));
            if let Some(o) = d.options {
                m.insert("options".into(), json!(o));
            }
            Json::Object(m)
        });
        default_df.insert(k.clone(), json!(v));
    }
    let perm_names = |rows: &[MetaRow]| json!(rows.iter().map(MetaRow::name).collect::<Vec<_>>());
    json!({
        "doctype": want["doctype"],
        "name": meta.name,
        "parent_dt": parent_dt,
        "field_names": names(meta.fields.iter().collect()),
        "valid_columns": meta.valid_columns(),
        "valid_fields": meta.valid_fields(),
        "table_fields": table_fields(false),
        "table_fields_computed": table_fields(true),
        "link_fields": names(meta.link_fields()),
        "dynamic_link_fields": names(meta.dynamic_link_fields()),
        "data_fields": names(meta.data_fields()),
        "phone_fields": names(meta.phone_fields()),
        "select_fields": names(meta.select_fields()),
        "image_fields": names(meta.image_fields()),
        "code_fields": names(meta.code_fields()),
        "custom_fields": names(meta.custom_fields()),
        "search_fields": meta.search_fields(),
        "select_fieldnames": meta.select_fieldnames(true),
        "select_fieldnames_no_virtual": meta.select_fieldnames(false),
        "title_field": meta.title_field(),
        "list_fields": meta.list_fields(),
        "global_search_fields": meta
            .global_search_fields()
            .iter()
            .map(|f| json!([f.fieldname(), f.fieldtype(), f.label()]))
            .collect::<Vec<_>>(),
        "high_permlevel_fields": names(meta.high_permlevel_fields()),
        "fieldnames_with_value": names(meta.fieldnames_with_value(false)),
        "fieldnames_with_value_virtual": names(meta.fieldnames_with_value(true)),
        "set_only_once_fields": refs(&meta.set_only_once_fields()),
        "fields_to_fetch": names(meta.fields_to_fetch(None)),
        "fields_to_fetch_by_link": by_link,
        "labels": labels,
        "naming_series_options": meta.naming_series_options(),
        "is_nested_set": meta.is_nested_set(),
        "permissions": perm_names(meta.permissions_for(None)),
        "permissions_parent": parent.map(|p| perm_names(meta.permissions_for(Some(p)))),
        "permlevel_access": access,
        "default_df": default_df,
    })
}

#[tokio::test]
async fn helper_meta_sama_dengan_oracle() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let fx = fixture();
    let roles = &fx["roles"];
    let mut failures = Vec::new();
    for want in fx["doctypes"].as_array().unwrap() {
        let dt = want["doctype"].as_str().unwrap();
        let meta = karat_meta::get_meta(&mut ctx, dt).await.unwrap();
        let parent_dt = karat_meta::get_parent_dt(&mut ctx, dt).await.unwrap();
        let parent_dt = (!parent_dt.is_empty()).then_some(parent_dt);
        let parent = match &parent_dt {
            Some(p) => Some(karat_meta::get_meta(&mut ctx, p).await.unwrap()),
            None => None,
        };
        let got = helpers(&meta, parent.as_deref(), parent_dt.as_deref(), want, roles);
        for (k, w) in want.as_object().unwrap() {
            if got.get(k) != Some(w) {
                failures.push(format!("{dt}.{k}:\n  oracle {w}\n  karat  {}", got[k]));
            }
        }
        assert_eq!(
            got.as_object().unwrap().len(),
            want.as_object().unwrap().len(),
            "{dt}: key fixture"
        );
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
