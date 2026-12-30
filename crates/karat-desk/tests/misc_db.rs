//! Desk support endpoints (docs/m1/misc-realtime.md §2.1-2.3) with data rows that the oracle does not have (only KT
//! Simple may be written on the oracle): `get_notification_logs` with logs, `get_session_default_values` with
//! Session Default + DefaultValue, `getpage desktop` with Translation. The handlers are called through the registry
//! in test transactions that are rolled back.
//!
//! ```text
//! KARAT_DB=karat_s6 KARAT_SITES_DIR=var/sites-s6 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-s6 cargo test -p karat-desk --test misc_db
//! ```
//!
//! Without `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{AppFiles, Ctx, RequestHead, SystemClock, Value};
use karat_desk::misc::{notification_log, session_defaults};
use karat_http::{Registry, ServerPaths};
use serde_json::{Map, Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";

/// (name, creation, subject, for_user, from_user, read).
type LogRow<'a> = (&'a str, &'a str, &'a str, &'a str, Option<&'a str>, i64);

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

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
    ctx.ext.insert(Arc::new(ServerPaths {
        apps: AppFiles::new(repo_root().join("var/apps")),
        assets: repo_root().join("var/assets").into(),
        sites: PathBuf::new(),
    }));
    Some(ctx)
}

async fn call(ctx: &mut Ctx, method: &str, form: Json) -> Json {
    let mut reg = Registry::new();
    karat_desk::register(&mut reg);
    let spec = reg.get(method).unwrap().clone();
    let Json::Object(form) = form else {
        panic!("form must be an object")
    };
    let args = spec.bind(&form).unwrap();
    (spec.handler)(ctx, args).await.unwrap().unwrap()
}

async fn exec(ctx: &mut Ctx, sql: &str, params: &[Value]) {
    karat_db::execute(&mut ctx.db, sql, params).await.unwrap();
}

#[tokio::test]
async fn notification_logs_of_session_user() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let insert = "INSERT INTO `tabNotification Log` (`name`, `creation`, `modified`, `modified_by`, `owner`, \
                  `docstatus`, `idx`, `subject`, `for_user`, `from_user`, `type`, `read`, `document_type`, \
                  `document_name`) VALUES (?, ?, ?, 'Administrator', 'Administrator', 0, 0, ?, ?, ?, 'Alert', ?, \
                  'KT Simple', 'kt-simple-seed-1')";
    let rows: [LogRow; 4] = [
        (
            "misc-nl-1",
            "2026-12-01 10:00:00.000001",
            "satu",
            "Administrator",
            Some("Administrator"),
            0,
        ),
        (
            "misc-nl-2",
            "2026-12-02 10:00:00.000002",
            "dua",
            "Administrator",
            None,
            1,
        ),
        (
            "misc-nl-3",
            "2026-12-03 10:00:00.000003",
            "tiga",
            "Administrator",
            Some("user_limited@example.com"),
            0,
        ),
        (
            "misc-nl-4",
            "2026-12-04 10:00:00.000004",
            "lain",
            "user_limited@example.com",
            Some("Administrator"),
            0,
        ),
    ];
    for (name, ts, subject, for_user, from_user, read) in rows {
        exec(
            &mut ctx,
            insert,
            &[
                Value::from(name),
                Value::from(ts),
                Value::from(ts),
                Value::from(subject),
                Value::from(for_user),
                from_user.map_or(Value::Null, Value::from),
                Value::Int(read),
            ],
        )
        .await;
    }

    let out = call(&mut ctx, notification_log::METHOD, json!({"limit": "20"})).await;
    let logs = out["notification_logs"].as_array().unwrap();
    // Only for_user = Administrator, `creation desc`.
    let names: Vec<&str> = logs.iter().map(|l| l["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["misc-nl-3", "misc-nl-2", "misc-nl-1"]);
    let first = logs[0].as_object().unwrap();
    assert_eq!(first["read"], json!(0));
    assert_eq!(first["docstatus"], json!(0));
    assert_eq!(first["idx"], json!(0));
    assert_eq!(first["creation"], json!("2026-12-03 10:00:00.000003"));
    assert_eq!(logs[1]["from_user"], Json::Null);
    assert_eq!(logs[1]["description"], Json::Null);
    // Optional fields are not part of the `*` expansion (database/query.py: permitted fields).
    for key in ["_user_tags", "_comments", "_assign", "_liked_by", "_seen"] {
        assert!(!first.contains_key(key), "{key}");
    }
    // user_info: an object per from_user (NULL is skipped), add_user_info entries.
    let info = out["user_info"].as_object().unwrap();
    let mut users: Vec<&String> = info.keys().collect();
    users.sort();
    assert_eq!(users, ["Administrator", "user_limited@example.com"]);
    let admin: Vec<&String> = info["Administrator"].as_object().unwrap().keys().collect();
    assert_eq!(admin, ["fullname", "image", "name", "email", "time_zone"]);
    assert_eq!(info["Administrator"]["fullname"], json!("Administrator"));

    let unread = call(
        &mut ctx,
        notification_log::METHOD,
        json!({"read": "0", "limit": "1"}),
    )
    .await;
    let names: Vec<&str> = unread["notification_logs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["misc-nl-3"]);

    // Without logs: user_info is still an empty object.
    exec(
        &mut ctx,
        "DELETE FROM `tabNotification Log` WHERE `name` LIKE 'misc-nl-%'",
        &[],
    )
    .await;
    let empty = call(&mut ctx, notification_log::METHOD, json!({})).await;
    assert_eq!(empty, json!({"notification_logs": [], "user_info": {}}));
    ctx.db.rollback_and_chain().await.unwrap();
}

#[tokio::test]
async fn session_defaults_with_rows() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    // Snapshot v5 (G1 M5): one row `kt5-session-default-1` (`KT Simple`, `idx` 1); the default of Administrator = the
    // global DefaultValue v3 `kt_simple` = `kt-simple-seed-2` (no user default for Administrator). The test rows use
    // `idx` 2 and 3 so that the `ORDER BY idx` order is fixed.
    let v5 = call(&mut ctx, session_defaults::METHOD, json!({})).await;
    assert_eq!(
        v5,
        json!(
            "[{\"fieldname\": \"kt_simple\", \"fieldtype\": \"Link\", \"options\": \"KT Simple\", \"label\": \"Default KT Simple\", \"default\": \"kt-simple-seed-2\"}]"
        )
    );

    let child = "INSERT INTO `tabSession Default` (`name`, `creation`, `modified`, `modified_by`, `owner`, \
                 `docstatus`, `idx`, `ref_doctype`, `parent`, `parentfield`, `parenttype`) VALUES (?, NOW(6), NOW(6), \
                 'Administrator', 'Administrator', 0, ?, ?, 'Session Default Settings', 'session_defaults', \
                 'Session Default Settings')";
    exec(
        &mut ctx,
        child,
        &[
            Value::from("misc-sd-2"),
            Value::Int(3),
            Value::from("Cost Center"),
        ],
    )
    .await;
    exec(
        &mut ctx,
        child,
        &[
            Value::from("misc-sd-1"),
            Value::Int(2),
            Value::from("Company"),
        ],
    )
    .await;
    exec(
        &mut ctx,
        "INSERT INTO `tabDefaultValue` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, \
         `parent`, `parentfield`, `parenttype`, `idx`, `defkey`, `defvalue`) VALUES ('misc-dv-1', NOW(6), NOW(6), \
         'Administrator', 'Administrator', 0, 'Administrator', 'system_defaults', 'User', 0, 'company', 'Acme')",
        &[],
    )
    .await;
    let out = call(&mut ctx, session_defaults::METHOD, json!({"_": "1"})).await;
    // json.dumps(fields): Python separators, idx order, default from get_user_default.
    assert_eq!(
        out,
        json!(
            "[{\"fieldname\": \"kt_simple\", \"fieldtype\": \"Link\", \"options\": \"KT Simple\", \"label\": \"Default KT Simple\", \"default\": \"kt-simple-seed-2\"}, \
             {\"fieldname\": \"company\", \"fieldtype\": \"Link\", \"options\": \"Company\", \"label\": \"Default Company\", \"default\": \"Acme\"}, \
             {\"fieldname\": \"cost_center\", \"fieldtype\": \"Link\", \"options\": \"Cost Center\", \"label\": \"Default Cost Center\", \"default\": null}]"
        )
    );
    let parsed: Vec<Map<String, Json>> = serde_json::from_str(out.as_str().unwrap()).unwrap();
    assert_eq!(parsed.len(), 3);
    ctx.db.rollback_and_chain().await.unwrap();
}

/// DOC-1: `getpage desktop` renders the `_()` calls in `desktop.html` with the user translations of the render
/// language (`utils/translations.py:_` -> `translate.py:get_all_translations(lang)` ->
/// `get_user_translations(lang)`; for `en` there is no app catalog, so `tabTranslation` rows for `en` apply
/// directly). Since S5a N6 (`1f9a4fe`, S-MISC-02 removed) Jinja rendering is ported, so an `en` row changes the
/// output and is not D-4. Translations of other languages do not affect an `en` render, and vice versa.
#[tokio::test]
async fn getpage_desktop_with_translation() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let mut reg = Registry::new();
    karat_desk::register(&mut reg);
    let spec = reg.get("frappe.desk.desk_page.getpage").unwrap().clone();
    let args = || {
        spec.bind(json!({"name": "desktop"}).as_object().unwrap())
            .unwrap()
    };
    // `docs[0].script`: the HTML template (Jinja render result) wrapped in `frappe.templates`.
    let script = async |ctx: &mut Ctx| {
        ctx.response = Map::new();
        (spec.handler)(ctx, args()).await.unwrap();
        ctx.response["docs"][0]["script"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert_eq!(ctx.lang, "en");
    let base = script(&mut ctx).await;
    assert!(!base.contains("Cari"));

    let insert = "INSERT INTO `tabTranslation` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, \
                  `idx`, `contributed`, `language`, `source_text`, `translated_text`) VALUES (?, NOW(6), NOW(6), \
                  'Administrator', 'Administrator', 0, 0, 0, ?, 'Search', 'Cari')";
    exec(
        &mut ctx,
        insert,
        &[Value::from("misc-tr-id"), Value::from("id")],
    )
    .await;
    assert_eq!(script(&mut ctx).await, base);
    ctx.lang = "id".into();
    assert!(script(&mut ctx).await.contains("Cari"));
    ctx.lang = "en".into();

    exec(
        &mut ctx,
        insert,
        &[Value::from("misc-tr-en"), Value::from("en")],
    )
    .await;
    let translated = script(&mut ctx).await;
    assert_ne!(translated, base);
    assert!(translated.contains("Cari"));
    ctx.db.rollback_and_chain().await.unwrap();
}

/// DOC-10: `getdoc(name: str | int)` loads through the fast path of `Document.load_from_db` (`model/document.py`,
/// `isinstance(self.name, str | int)`): `SELECT * FROM tab WHERE name = 734190265` without `ORDER BY`, then `d[0]`.
/// An int is bound as a number, so MariaDB compares names numerically (the `name` index is not used): a name that
/// starts with that number and goes on with letters matches, and the first row in table scan order (primary key
/// order) is taken, not the newest row (M3 Gate 4 finding: `run_doc_method` with an int `dn`). Whole floats and
/// bools become int first (pydantic). The string `"734190265"` is still a text comparison. The number and the
/// leading zeros are chosen so that no other hash name in the test DB matches or sorts first.
#[tokio::test]
async fn getdoc_int_name_compared_numerically() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let insert = "INSERT INTO `tabKT Simple` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, \
                  `idx`, `title`) VALUES (?, ?, ?, 'Administrator', 'Administrator', 0, 0, ?)";
    for (name, ts) in [
        // The name that sorts first is the older one: `ORDER BY creation DESC` would pick `...b`.
        ("734190265a", "2000-01-01 00:00:00.000000"),
        ("734190265b", "2099-01-02 00:00:00.000000"),
        ("00000001ma", "2000-01-01 00:00:00.000000"),
        ("00000001mb", "2099-01-03 00:00:00.000000"),
    ] {
        exec(
            &mut ctx,
            insert,
            &[
                Value::from(name),
                Value::from(ts),
                Value::from(ts),
                Value::from(format!("misc-{name}")),
            ],
        )
        .await;
    }
    let mut reg = Registry::new();
    karat_desk::register(&mut reg);
    let spec = reg.get("frappe.desk.form.load.getdoc").unwrap().clone();
    let mut getdoc = async |name: Json| {
        ctx.response = Map::new();
        let form = json!({"doctype": "KT Simple", "name": name});
        let args = spec.bind(form.as_object().unwrap()).unwrap();
        let out = (spec.handler)(&mut ctx, args).await.unwrap();
        let docs = ctx.response.get("docs").cloned();
        (out, docs.map(|d| d[0]["name"].clone()))
    };
    assert_eq!(getdoc(json!(734190265)).await.1, Some(json!("734190265a")));
    assert_eq!(
        getdoc(json!(734190265.0)).await.1,
        Some(json!("734190265a"))
    );
    assert_eq!(getdoc(json!(true)).await.1, Some(json!("00000001ma")));
    assert_eq!(getdoc(json!("734190265")).await, (Some(json!([])), None));
    ctx.db.rollback_and_chain().await.unwrap();
}

/// Review G2 B-2: `frappe.get_doc(<Single>, name)` (`model/document.py:Document.__init__` + `load_from_db` 498-505)
/// keeps the requested name when tabSingles has no `name` row (KT Single V4, fixture v4 F12), the name None without
/// a name argument (`get_doc_str(doctype)`), and an existing `name` row still overrides (KT Single). Before,
/// `rest::get_doc` always used the DocType name, so `get_docinfo`, `/api/resource/<Single>/<name>`, and
/// `frappe.client.get` answered with the DocType name.
#[tokio::test]
async fn get_doc_single_keeps_requested_name() {
    use karat_desk::rest::{DocTarget, get_doc};
    let Some(mut ctx) = ctx().await else {
        return;
    };
    let name = |l: &karat_doc::load::Loaded| l.doc.fields.get("name").cloned();
    let x = || DocTarget::Name(json!("x"));
    let got = get_doc(&mut ctx, "KT Single V4", x()).await.unwrap();
    assert_eq!(name(&got), Some(Value::from("x")));
    assert_eq!(got.doc.fields.get("title"), Some(&Value::from("Single V4")));
    let got = get_doc(&mut ctx, "KT Single V4", DocTarget::Single)
        .await
        .unwrap();
    assert_eq!(name(&got), Some(Value::Null));
    let got = get_doc(&mut ctx, "KT Single", x()).await.unwrap();
    assert_eq!(name(&got), Some(Value::from("KT Single")));
    let got = get_doc(
        &mut ctx,
        "KT Single V4",
        DocTarget::Name(json!("KT Single V4")),
    )
    .await
    .unwrap();
    assert_eq!(name(&got), Some(Value::from("KT Single V4")));
}

/// Rest of A4 (opening review R0A-3 "Sisa", K-M5-30): `get_open_count` with an int name on a DocType with a text
/// `name` answers `DoesNotExistError` without a query (the DEV-46 guard `name_comparable` in
/// `misc/notifications.rs`). Without the guard, `get_lazy_doc` binds an int, so MariaDB compares `name` numerically
/// and picks `734190277q` (this test fails when the guard is removed). The same name as text still finds its
/// document. The transaction is rolled back.
#[tokio::test]
async fn get_open_count_int_name_dev46() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    exec(
        &mut ctx,
        "INSERT INTO `tabKT Simple` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, `idx`, \
         `title`) VALUES ('734190277q', NOW(6), NOW(6), 'Administrator', 'Administrator', 0, 0, 'misc-a4')",
        &[],
    )
    .await;
    let mut reg = Registry::new();
    karat_desk::register(&mut reg);
    let spec = reg
        .get("frappe.desk.notifications.get_open_count")
        .unwrap()
        .clone();
    let form = json!({"doctype": "KT Simple", "name": 734190277});
    let args = spec.bind(form.as_object().unwrap()).unwrap();
    let err = (spec.handler)(&mut ctx, args)
        .await
        .expect_err("an int name on a DocType with a text name must not exist (DEV-46)");
    assert_eq!(err.exc, karat_core::ExcType::DoesNotExistError, "{err:?}");
    // Text name: the dashboard from the form meta (`get_form_meta` uses PermBridge for Kanban Board).
    ctx.ext
        .insert(Arc::new(karat_perm::Bridge) as Arc<dyn karat_http::PermBridge>);
    let form = json!({"doctype": "KT Simple", "name": "734190277q"});
    let args = spec.bind(form.as_object().unwrap()).unwrap();
    let out = (spec.handler)(&mut ctx, args).await.unwrap().unwrap();
    assert!(out.get("count").is_some(), "{out}");
    ctx.db.rollback_and_chain().await.unwrap();
}

/// K-M6-8, FR-CLI-15: `getpage` from the embedded package alone equals the result from the app source for every
/// frappe Page (script, style, and templates are read from files).
#[tokio::test]
async fn getpage_from_pack_matches_source() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let pages: Vec<String> = karat_db::sql(
        &mut ctx.db,
        "SELECT p.`name` FROM `tabPage` p JOIN `tabModule Def` m ON m.`name` = p.`module` \
         WHERE m.`app_name` = 'frappe' ORDER BY p.`name`",
        &[],
    )
    .await
    .unwrap()
    .iter()
    .map(|r| r["name"].as_str().unwrap().to_owned())
    .collect();
    assert!(pages.iter().any(|p| p == "permission-manager"), "{pages:?}");
    for page in &pages {
        let mut got = Vec::new();
        for apps in [
            AppFiles::new(repo_root().join("var/apps")),
            karat_http::layered_apps(PathBuf::from("/tidak/ada"), Vec::new()),
        ] {
            ctx.ext.insert(Arc::new(ServerPaths {
                apps,
                assets: repo_root().join("var/assets").into(),
                sites: PathBuf::new(),
            }));
            let mut doc = karat_desk::misc::desk_page::get(&mut ctx, page)
                .await
                .unwrap();
            // HTML templates (`frappe.templates[...] = ...`, one line each) come before the script in `os.listdir`
            // order (K21): filesystem order in the app source, lexicographic in the package. Only that order is made
            // equal.
            let script = doc["script"].as_str().unwrap().to_owned();
            let (mut templates, mut rest) = (Vec::new(), Vec::new());
            for line in script.lines() {
                if rest.is_empty() && line.starts_with("frappe.templates[") {
                    templates.push(line);
                } else {
                    rest.push(line);
                }
            }
            templates.sort_unstable();
            doc["script"] = json!([templates, rest]);
            got.push(doc);
        }
        if page == "permission-manager" {
            assert!(got[1]["script"][1].as_array().unwrap().len() > 100);
        }
        assert_eq!(got[0], got[1], "{page}");
    }
    ctx.db.rollback_and_chain().await.unwrap();
}
