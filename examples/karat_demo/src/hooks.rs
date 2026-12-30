//! Contents of `hooks.py`.

use karat::{Json, json};

pub fn hooks() -> Json {
    json!({
        "app_publisher": "Karat",
        "app_description": "Karat example app",
        "app_email": "karat@example.com",
        "app_license": "mit",
        "before_install": "karat_demo.install.before_install",
        "after_install": "karat_demo.install.after_install",
        "before_uninstall": "karat_demo.install.before_uninstall",
        "after_uninstall": "karat_demo.install.after_uninstall",
        "doc_events": { "Demo Task": { "on_update": "karat_demo.events.log_total" } },
        "scheduler_events": { "daily": ["karat_demo.tasks.daily"] },
    })
}
