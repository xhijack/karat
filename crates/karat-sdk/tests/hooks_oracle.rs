//! D-12: manifest hooks statis harus sama persis (nilai, tipe, dan urutan key) dengan `frappe.get_hooks()`
//! oracle. Fixture dibangkitkan `tests/data/gen_hooks_fixture.py`; naik tag upstream = bangkitkan ulang fixture
//! lalu port perubahan `hooks.py` ke `src/hooks/*.rs` sampai uji ini hijau.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_sdk::hooks::{app_hooks, get_hooks};
use serde_json::Value as Json;

fn fixture() -> Json {
    let raw = include_str!("data/hooks.v16.63.1.json");
    serde_json::from_str(raw).unwrap()
}

/// Bandingkan nilai dan urutan key secara rekursif (`serde_json::Map` dengan `preserve_order` tidak
/// memeriksa urutan pada `==`). Mengembalikan daftar perbedaan per path.
fn diff(path: &str, a: &Json, b: &Json, out: &mut Vec<String>) {
    match (a, b) {
        (Json::Object(x), Json::Object(y)) => {
            let kx: Vec<&String> = x.keys().collect();
            let ky: Vec<&String> = y.keys().collect();
            if kx != ky {
                out.push(format!("{path}: key karat={kx:?} oracle={ky:?}"));
            }
            for (k, v) in x {
                if let Some(w) = y.get(k) {
                    diff(&format!("{path}.{k}"), v, w, out);
                }
            }
        }
        (Json::Array(x), Json::Array(y)) => {
            if x.len() != y.len() {
                out.push(format!(
                    "{path}: panjang karat={} oracle={}",
                    x.len(),
                    y.len()
                ));
            }
            for (i, (v, w)) in x.iter().zip(y).enumerate() {
                diff(&format!("{path}[{i}]"), v, w, out);
            }
        }
        (Json::Number(x), Json::Number(y)) => {
            // int dan float dibedakan (0 != 0.0), seperti difftest.
            if x.to_string() != y.to_string() || x.is_f64() != y.is_f64() {
                out.push(format!("{path}: karat={x} oracle={y}"));
            }
        }
        _ => {
            if a != b {
                out.push(format!("{path}: karat={a} oracle={b}"));
            }
        }
    }
}

#[test]
fn gabungan_sama_dengan_get_hooks_oracle() {
    let fx = fixture();
    let apps: Vec<String> = serde_json::from_value(fx["installed_apps"].clone()).unwrap();
    let hooks = get_hooks(&apps).unwrap();
    let mut out = Vec::new();
    diff(
        "get_hooks()",
        &Json::Object(hooks.as_map().clone()),
        &fx["all"],
        &mut out,
    );
    assert!(out.is_empty(), "berbeda dari oracle:\n{}", out.join("\n"));
}

#[test]
fn per_app_sama_dengan_get_hooks_app_name() {
    let fx = fixture();
    let apps = fx["apps"].as_object().unwrap();
    assert_eq!(apps.len(), 2);
    for (app, expected) in apps {
        let hooks = app_hooks(app).unwrap();
        let mut out = Vec::new();
        diff(
            &format!("get_hooks(app_name={app})"),
            &Json::Object(hooks.as_map().clone()),
            expected,
            &mut out,
        );
        assert!(out.is_empty(), "berbeda dari oracle:\n{}", out.join("\n"));
    }
}
