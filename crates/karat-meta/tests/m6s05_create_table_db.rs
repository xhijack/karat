//! `DbTable::create` (FR-DB-8, S-META-10) and special DocTypes from JSON (S-META-08) against the snapshot DB: tables
//! created by upstream `MariaDBTable.create` (`bench new-site` of the oracle, `fixtures/snapshot.sql.gz`) are compared
//! with the tables that Karat creates from the meta of the same DocTypes.
//!
//! ```text
//! KARAT_DB=karat_m6s05 KARAT_SITES_DIR=var/sites-karat_m6s05 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s05 cargo test -p karat-meta --test m6s05_create_table_db
//! ```
//!
//! Skipped without `KARAT_TEST_SITES`. The test tables and sequences (`tabS5T *`, `s5t_*`) are dropped at the start and
//! end.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, RequestHead, SystemClock, Value};
use karat_db::schema::{DbTable, SequenceOpts, create_sequence, sql_ddl};
use karat_http::ServerPaths;
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";
/// Prefix of the test DocTypes.
const PREFIX: &str = "S5T ";

/// The tests in this file create and drop objects with the same prefix.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn ctx() -> Option<Ctx> {
    let Some(sites) = std::env::var_os("KARAT_TEST_SITES") else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return None;
    };
    let site = karat_db::Sites::new(PathBuf::from(sites))
        .get(SITE)
        .await
        .unwrap();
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
        apps: karat_http::layered_apps(PathBuf::from("/tidak/ada"), Vec::new()),
        assets: PathBuf::new().into(),
        sites: PathBuf::new(),
    }));
    Some(ctx)
}

async fn strings(ctx: &mut Ctx, sql: &str, params: &[Value]) -> Vec<String> {
    karat_db::sql(&mut ctx.db, sql, params)
        .await
        .unwrap()
        .into_iter()
        .filter_map(|r| match r.into_iter().next() {
            Some((_, Value::Str(s))) => Some(s),
            _ => None,
        })
        .collect()
}

async fn cleanup(ctx: &mut Ctx) {
    let objects = karat_db::sql(
        &mut ctx.db,
        "SELECT `table_name`, `table_type` FROM `information_schema`.`tables` WHERE `table_schema` = DATABASE() \
         AND (`table_name` LIKE 'tabS5T %' OR `table_name` LIKE 's5t\\_%')",
        &[],
    )
    .await
    .unwrap();
    for row in objects {
        let cells: Vec<String> = row
            .values()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect();
        let kind = if cells[1] == "SEQUENCE" {
            "sequence"
        } else {
            "table"
        };
        sql_ddl(ctx, &format!("drop {kind} `{}`", cells[0]))
            .await
            .unwrap();
    }
}

/// `SHOW CREATE TABLE` without the table name and `AUTO_INCREMENT`, one definition per element.
async fn definition(ctx: &mut Ctx, table: &str) -> Vec<String> {
    let rows = karat_db::sql(&mut ctx.db, &format!("SHOW CREATE TABLE `{table}`"), &[])
        .await
        .unwrap();
    let text = rows[0]
        .values()
        .nth(1)
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned();
    text.lines()
        .skip(1)
        .map(|l| l.trim().trim_end_matches(',').to_owned())
        .collect()
}

/// Tables created by `frappe/database/mariadb/framework_mariadb.sql`, not by `create()`.
const BOOTSTRAP: [&str; 7] = [
    "DefaultValue",
    "DocField",
    "DocPerm",
    "DocType",
    "DocType Action",
    "DocType Link",
    "File",
];
/// Tables that got Custom Field columns (Customize Form, Permission Type `impersonate`) through `ALTER TABLE` after
/// they were created, so the position of those columns and indexes belongs to `alter()`: definitions are compared
/// without order.
const ALTERED: [&str; 4] = [
    "Custom DocPerm",
    "DocShare",
    "KT Customized",
    "KT Customized Row",
];

/// Definitions that the controller adds after `create()` (`core/doctype/doctype/doctype.py:DocType.on_update`:
/// `on_doctype_update` on every save, `after_doctype_insert` only on insert), exactly as in `SHOW CREATE TABLE`.
/// `DefaultValue` and `File` have them too, but their tables are in [`BOOTSTRAP`].
const AFTER_CREATE: [(&str, &[&str]); 22] = [
    (
        "Activity Log",
        &[
            "KEY `reference_doctype_reference_name_index` (`reference_doctype`,`reference_name`)",
            "KEY `timeline_doctype_timeline_name_index` (`timeline_doctype`,`timeline_name`)",
        ],
    ),
    (
        "Automation Event Subscription",
        &[
            "KEY `event_correlation_status` (`event_name`,`correlation_key`,`status`)",
            "KEY `event_expiry_status` (`status`,`expires_at`)",
        ],
    ),
    (
        "Automation Run",
        &[
            "KEY `automation_creation_index` (`automation`,`creation`)",
            "KEY `reference_doctype_reference_name_index` (`reference_doctype`,`reference_name`)",
        ],
    ),
    (
        "Automation Trigger Queue",
        &[
            "`dedup_key` varchar(420) GENERATED ALWAYS AS (case when `status` in ('Pending','Scheduled') and \
             `resume_run` is null then concat_ws(':',`automation`,`ref_doctype`,`ref_name`) end) VIRTUAL",
            "UNIQUE KEY `unique_dedup_key` (`dedup_key`)",
            "KEY `drain_scan` (`status`,`run_after`,`triggered_at`)",
            "KEY `pending_lookup` (`automation`,`ref_doctype`,`ref_name`)",
        ],
    ),
    (
        "Comment",
        &["KEY `reference_doctype_reference_name_index` (`reference_doctype`,`reference_name`)"],
    ),
    (
        "Communication",
        &[
            "KEY `status_communication_type_index` (`status`,`communication_type`)",
            "KEY `message_id_index` (`message_id`(140))",
            "KEY `comm_ref_type_date_idx` \
             (`reference_doctype`,`reference_name`,`communication_date`,`communication_type`)",
        ],
    ),
    (
        "Communication Link",
        &[
            "KEY `link_doctype_link_name_index` (`link_doctype`,`link_name`)",
            "KEY `link_doctype_link_name_communication_date_parent_index` \
             (`link_doctype`,`link_name`,`communication_date`,`parent`)",
        ],
    ),
    (
        "Custom Sidebar",
        &[
            "UNIQUE KEY `unique_sidebar_layer` (`sidebar`,`user`)",
            "KEY `module_user_index` (`module`,`user`)",
        ],
    ),
    (
        "DocShare",
        &[
            "KEY `user_share_doctype_index` (`user`,`share_doctype`)",
            "KEY `share_doctype_share_name_index` (`share_doctype`,`share_name`)",
        ],
    ),
    (
        "Dock",
        &["UNIQUE KEY `unique_layer_address` (`app`,`user`,`standard`)"],
    ),
    (
        "Dynamic Link",
        &["KEY `link_doctype_link_name_index` (`link_doctype`,`link_name`)"],
    ),
    (
        "Email Account",
        &[
            "UNIQUE KEY `unique_email_account_type` (`email_id`,`enable_incoming`,`enable_outgoing`)",
        ],
    ),
    (
        "Email Group Member",
        &["UNIQUE KEY `unique_email_group_email` (`email_group`,`email`)"],
    ),
    (
        "Email Queue",
        &[
            "KEY `index_bulk_flush` (`status`,`send_after`,`priority`,`creation`)",
            "KEY `message_id_index` (`message_id`(140))",
        ],
    ),
    (
        "Email Queue Recipient",
        &["KEY `modified_index` (`modified`)"],
    ),
    (
        "Milestone",
        &["KEY `reference_type_reference_name_index` (`reference_type`,`reference_name`)"],
    ),
    (
        "Scheduled Job Type",
        &["UNIQUE KEY `unique_scheduled_job` (`frequency`,`cron_format`,`method`)"],
    ),
    (
        "Studio App File",
        &["UNIQUE KEY `unique_app_file_path` (`studio_app`,`file_path`)"],
    ),
    (
        "Tag Link",
        &["KEY `document_type_document_name_index` (`document_type`,`document_name`)"],
    ),
    (
        "ToDo",
        &["KEY `reference_type_reference_name_index` (`reference_type`,`reference_name`)"],
    ),
    (
        "Version",
        &["KEY `ref_doctype_docname_index` (`ref_doctype`,`docname`)"],
    ),
    (
        "Workflow Action",
        &["KEY `reference_name_reference_doctype_status_index` \
             (`reference_name`,`reference_doctype`,`status`)"],
    ),
];

fn after_create(doctype: &str) -> &'static [&'static str] {
    AFTER_CREATE
        .iter()
        .find(|(d, _)| *d == doctype)
        .map_or(&[], |(_, lines)| lines)
}

/// The frappe DocType controllers (from the embedded package) that have a module function after `updatedb` are
/// [`AFTER_CREATE`] plus two [`BOOTSTRAP`] tables: no other DocType may have extra indexes.
#[tokio::test]
async fn after_create_follows_controller() {
    let Some(mut ctx) = ctx().await else {
        return;
    };
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name`, `module` FROM `tabDocType` ORDER BY `name`",
        &[],
    )
    .await
    .unwrap();
    let apps = &ServerPaths::of(&ctx).unwrap().apps;
    let scrub = |s: &str| s.replace([' ', '-'], "_").to_lowercase();
    let mut found: Vec<String> = Vec::new();
    for row in rows {
        let cells: Vec<&str> = row.values().map(|v| v.as_str().unwrap()).collect();
        let (module, name) = (scrub(cells[1]), scrub(cells[0]));
        let py = format!("{module}/doctype/{name}/{name}.py");
        let Some(source) = apps.read("frappe", &py).unwrap() else {
            continue;
        };
        let source = String::from_utf8(source).unwrap();
        if source.lines().any(|l| {
            l.starts_with("def on_doctype_update(") || l.starts_with("def after_doctype_insert(")
        }) {
            found.push(cells[0].to_owned());
        }
    }
    let mut expected: Vec<&str> = AFTER_CREATE.iter().map(|(d, _)| *d).collect();
    expected.extend(["DefaultValue", "File"]);
    found.sort();
    expected.sort_unstable();
    assert_eq!(found, expected);
}

/// Every non-Single DocType: the table made by Karat equals the table made by `bench new-site`. The only thing that may
/// (and must) be extra on the upstream side is the [`AFTER_CREATE`] definition of that DocType.
#[tokio::test]
async fn new_table_matches_upstream() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = ctx().await else {
        return;
    };
    cleanup(&mut ctx).await;
    let doctypes = strings(
        &mut ctx,
        "SELECT `name` FROM `tabDocType` WHERE `issingle` = 0 AND `is_virtual` = 0 ORDER BY `name`",
        &[],
    )
    .await;
    for (doctype, _) in AFTER_CREATE {
        assert!(doctypes.iter().any(|d| d == doctype), "{doctype}");
    }
    let (mut identical, mut other) = (0, 0);
    let mut problems: Vec<String> = Vec::new();
    for (i, doctype) in doctypes.iter().enumerate() {
        if BOOTSTRAP.contains(&doctype.as_str()) {
            continue;
        }
        assert!(
            karat_meta::schema::table_exists(&mut ctx, doctype)
                .await
                .unwrap(),
            "table {doctype} is not in the snapshot"
        );
        let meta = karat_meta::get_meta(&mut ctx, doctype).await.unwrap();
        let mut spec = karat_meta::schema::table_spec(&mut ctx, &meta)
            .await
            .unwrap();
        spec.doctype = format!("{PREFIX}{i}");
        let own: Vec<String> = spec
            .fields
            .iter()
            .filter(|f| f.search_index || f.unique)
            .map(|f| format!("KEY `{0}` (`{0}`)", f.fieldname))
            .collect();
        DbTable::new(spec, true).create(&mut ctx).await.unwrap();
        let mut ours = definition(&mut ctx, &format!("tab{PREFIX}{i}")).await;
        let mut theirs = definition(&mut ctx, &format!("tab{doctype}")).await;
        for extra in after_create(doctype) {
            // Field indexes from meta belong to `create()` and may never count as a controller addition.
            if own.iter().any(|k| extra.ends_with(k.as_str())) {
                problems.push(format!("{doctype}: {extra} is a field index"));
            }
            match theirs.iter().position(|l| l == extra) {
                Some(at) => drop(theirs.remove(at)),
                None => problems.push(format!("{doctype}: not in upstream: {extra}")),
            }
        }
        if ALTERED.contains(&doctype.as_str()) {
            for l in &mut ours {
                // `alter()` names the index of a Custom Field column `<field>_index`.
                if doctype == "KT Customized" && l == "KEY `custom_score` (`custom_score`)" {
                    *l = "KEY `custom_score_index` (`custom_score`)".to_owned();
                }
            }
            ours.sort();
            theirs.sort();
        }
        if ours != theirs {
            let only = |a: &[String], b: &[String]| -> Vec<String> {
                a.iter().filter(|l| !b.contains(l)).cloned().collect()
            };
            problems.push(format!(
                "{doctype}: only Karat {:?}; only upstream {:?}",
                only(&ours, &theirs),
                only(&theirs, &ours)
            ));
        } else if after_create(doctype).is_empty() && !ALTERED.contains(&doctype.as_str()) {
            identical += 1;
        } else {
            other += 1;
        }
    }
    cleanup(&mut ctx).await;
    println!("{identical} identical tables, {other} equal after AFTER_CREATE/ALTERED");
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    // `DocShare` is in both lists.
    let special = AFTER_CREATE.len() + ALTERED.len() - 1;
    assert_eq!(other, special);
    assert_eq!(identical, doctypes.len() - BOOTSTRAP.len() - special);
}

/// `create_sequence` for an `autoincrement` DocType: the definition equals the sequence made by upstream (KT AutoInc in
/// the snapshot), `check_not_exists` keeps a value that is already running, and `get_next_val` starts from 1.
#[tokio::test]
async fn autoincrement_sequence_and_name() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = ctx().await else {
        return;
    };
    cleanup(&mut ctx).await;
    let meta = karat_meta::get_meta(&mut ctx, "KT AutoInc").await.unwrap();
    let mut spec = karat_meta::schema::table_spec(&mut ctx, &meta)
        .await
        .unwrap();
    spec.doctype = format!("{PREFIX}Auto");
    let doctype = spec.doctype.clone();
    DbTable::new(spec, true).create(&mut ctx).await.unwrap();
    assert_eq!(
        definition(&mut ctx, &format!("tab{doctype}")).await[0],
        "`name` bigint(20) NOT NULL"
    );
    let sequence = async |ctx: &mut Ctx, name: &str| {
        let rows = karat_db::sql(&mut ctx.db, &format!("SHOW CREATE SEQUENCE `{name}`"), &[])
            .await
            .unwrap();
        let text = rows[0]
            .values()
            .nth(1)
            .unwrap()
            .as_str()
            .unwrap()
            .to_owned();
        text.replace(name, "X")
    };
    let ours = sequence(&mut ctx, "s5t_auto_id_seq").await;
    let theirs = sequence(&mut ctx, &karat_db::sequence::sequence_name("KT AutoInc")).await;
    assert_eq!(ours, theirs);

    let next = async |ctx: &mut Ctx| {
        karat_db::sequence::get_next_val(&mut ctx.db, &doctype)
            .await
            .unwrap()
    };
    assert_eq!(next(&mut ctx).await, Some(1));
    assert_eq!(next(&mut ctx).await, Some(2));
    let opts = SequenceOpts {
        check_not_exists: true,
        ..SequenceOpts::default()
    };
    assert_eq!(
        create_sequence(&mut ctx, &doctype, opts).await.unwrap(),
        "s5t_auto_id_seq"
    );
    assert_eq!(next(&mut ctx).await, Some(3));
    let e = create_sequence(&mut ctx, &doctype, SequenceOpts::default())
        .await
        .unwrap_err();
    assert!(e.message.contains("already exists"), "{e:?}");
    cleanup(&mut ctx).await;
}

/// `updatedb` for a DocType whose table does not exist yet creates the table, commits, and `table_exists` in this
/// process sees it at once; a second call (`alter`) changes nothing.
#[tokio::test]
async fn updatedb_creates_new_table() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = ctx().await else {
        return;
    };
    let doctype = format!("{PREFIX}Baru");
    cleanup(&mut ctx).await;
    let purge = async |ctx: &mut Ctx| {
        for sql in [
            "DELETE FROM `tabDocType` WHERE `name` = ?",
            "DELETE FROM `tabDocField` WHERE `parent` = ?",
        ] {
            karat_db::execute(&mut ctx.db, sql, &[Value::from(doctype.as_str())])
                .await
                .unwrap();
        }
        ctx.db.commit_and_chain().await.unwrap();
    };
    purge(&mut ctx).await;
    assert!(
        !karat_meta::schema::table_exists(&mut ctx, &doctype)
            .await
            .unwrap()
    );
    let row = [Value::from(doctype.as_str())];
    karat_db::execute(
        &mut ctx.db,
        "INSERT INTO `tabDocType` (`name`, `module`, `custom`, `autoname`, `sort_field`, `engine`, `row_format`) \
         VALUES (?, 'Core', 1, 'UUID', 'creation', 'InnoDB', 'Compressed')",
        &row,
    )
    .await
    .unwrap();
    karat_db::execute(
        &mut ctx.db,
        "INSERT INTO `tabDocField` (`name`, `parent`, `parenttype`, `parentfield`, `idx`, `fieldname`, `fieldtype`, \
         `search_index`) VALUES ('s5t-baru-1', ?, 'DocType', 'fields', 1, 'judul', 'Data', 1)",
        &row,
    )
    .await
    .unwrap();
    karat_meta::schema::updatedb(&mut ctx, &doctype)
        .await
        .unwrap();
    // Already committed: a rollback does not remove it.
    ctx.db.rollback_and_chain().await.unwrap();
    assert!(
        karat_meta::schema::table_exists(&mut ctx, &doctype)
            .await
            .unwrap()
    );
    let created = definition(&mut ctx, &format!("tab{doctype}")).await;
    assert_eq!(created[0], "`name` uuid NOT NULL");
    assert!(
        created.contains(&"`judul` varchar(140) DEFAULT NULL".to_owned()),
        "{created:?}"
    );
    assert!(
        created.contains(&"KEY `judul` (`judul`)".to_owned()),
        "{created:?}"
    );
    assert!(
        created.contains(&"KEY `creation` (`creation`)".to_owned()),
        "{created:?}"
    );
    assert!(
        !created.iter().any(|l| l.contains("KEY `modified`")),
        "{created:?}"
    );
    assert!(
        created.last().unwrap().ends_with("ROW_FORMAT=COMPRESSED"),
        "{created:?}"
    );
    karat_meta::schema::updatedb(&mut ctx, &doctype)
        .await
        .unwrap();
    assert_eq!(
        definition(&mut ctx, &format!("tab{doctype}")).await,
        created
    );
    purge(&mut ctx).await;
    cleanup(&mut ctx).await;
}

/// `load_doctype_from_file` (`model/meta.py:108-123`): during `in_install`, a special DocType whose row does not exist
/// yet is read from the package JSON. Every value written in the JSON equals the one that upstream imported into the
/// DB.
#[tokio::test]
async fn special_doctype_from_json_on_install() {
    let Some(mut ctx) = ctx().await else {
        return;
    };
    for doctype in karat_core::model::SPECIAL_DOCTYPES {
        ctx.flags.in_install = None;
        let db = karat_meta::loader::load_meta(&mut ctx, doctype)
            .await
            .unwrap();
        karat_db::sql(
            &mut ctx.db,
            "DELETE FROM `tabDocType` WHERE `name` = ?",
            &[Value::from(doctype)],
        )
        .await
        .unwrap();
        let e = karat_meta::loader::load_meta(&mut ctx, doctype)
            .await
            .unwrap_err();
        assert!(matches!(e, karat_meta::MetaError::NotFound { .. }), "{e}");
        ctx.flags.in_install = Some("frappe".into());
        let json = karat_meta::loader::load_meta(&mut ctx, doctype)
            .await
            .unwrap();
        ctx.db.rollback_and_chain().await.unwrap();

        let same = |a: Option<&Value>, b: Option<&Value>| {
            let text = |v: Option<&Value>| match v {
                None | Some(Value::Null) => String::new(),
                Some(Value::Str(s)) => s.clone(),
                Some(v) => karat_core::meta::serializable(v, false)
                    .unwrap()
                    .to_string(),
            };
            text(a) == text(b)
        };
        for (key, value) in &json.attrs {
            // `creation`/`modified` in the DB: times with microseconds; JSON attributes that are not columns
            // (`__islocal`, ...) are absent.
            if matches!(key.as_str(), "creation" | "modified" | "owner") || db.get(key).is_none() {
                continue;
            }
            // The bootstrap `tabDocType` (`framework_mariadb.sql`) does not have these two columns yet when its rows
            // are imported during install (`model/sync.py:sync_for`), so their values are missing in the DB until the
            // file changes.
            if matches!(
                (doctype, key.as_str()),
                ("DocType", "documentation") | ("DocType Action", "quick_entry")
            ) {
                assert!(same(None, db.get(key)) || db.get(key) == Some(&Value::Int(0)));
                continue;
            }
            assert!(
                same(Some(value), db.get(key)),
                "{doctype}.{key}: {value:?} {:?}",
                db.get(key)
            );
        }
        for list in ["fields", "permissions"] {
            let (j, d) = (json.child_list(list).unwrap(), db.child_list(list).unwrap());
            assert_eq!(j.len(), d.len(), "{doctype}.{list}");
            for (i, j) in j.iter().enumerate() {
                // The order of `fields` in the JSON is not the `field_order` order (DB: `idx`), and `Meta.process` does
                // not sort them for a special DocType.
                let d = match j.fieldname() {
                    Some(name) => d.iter().find(|d| d.fieldname() == Some(name)).unwrap(),
                    None => &d[i],
                };
                assert_eq!(j.doctype, d.doctype);
                for (key, value) in &j.values {
                    if matches!(key.as_str(), "idx") || d.get(key).is_none() {
                        continue;
                    }
                    assert!(
                        same(Some(value), d.get(key)),
                        "{doctype}.{list}.{:?}.{key}: {value:?} {:?}",
                        j.fieldname(),
                        d.get(key)
                    );
                }
            }
        }
        assert_eq!(json.is_special(), db.is_special());
        assert_eq!(json.table_columns, db.table_columns, "{doctype}");
    }
    // Not special: still absent even during install.
    ctx.flags.in_install = Some("frappe".into());
    let e = karat_meta::loader::load_meta(&mut ctx, "S5T Tidak Ada")
        .await
        .unwrap_err();
    assert!(matches!(e, karat_meta::MetaError::NotFound { .. }), "{e}");
}
