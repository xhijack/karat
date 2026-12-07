//! Manifest hooks app `karat_fixtures` (D-12): port manual `oracle/apps/karat_fixtures/karat_fixtures/hooks.py`.

use serde_json::{Value as Json, json};

pub(super) fn hooks() -> Vec<(&'static str, Json)> {
    vec![
        ("after_install", json!("karat_fixtures.setup.after_install")),
        ("app_description", json!("DocType uji untuk oracle Karat")),
        ("app_email", json!("karat@example.com")),
        ("app_license", json!("mit")),
        ("app_name", json!("karat_fixtures")),
        ("app_publisher", json!("Karat")),
        ("app_title", json!("Karat Fixtures")),
        (
            "before_install",
            json!("karat_fixtures.setup.before_install"),
        ),
    ]
}
