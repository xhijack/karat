//! Permissions of the Flow DocTypes (S-PERM-01, K-M6-124): the hooks `has_permission` and `permission_query_conditions`
//! select the same rows for System Manager, Flow User, and other users. The expectations come from
//! `frappe/flow/permissions.py`.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_x cargo test -p karat-perm --test m6_flow_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, RequestHead, SystemClock, Value};
use karat_db::query::match_condition;
use karat_perm::hooks::{call_has_permission, call_query_conditions, hook_paths};
use sea_query::{Alias, Order, Query};
use std::path::PathBuf;
use std::sync::Arc;

const MANAGER: &str = "user_sysmgr@example.com";
/// Gets the role Flow User in the test transaction.
const FLOW: &str = "user_limited@example.com";
const OTHER: &str = "user_perm2@example.com";

async fn ctx() -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get("karat.localhost").await.unwrap();
    let settings = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let head = RequestHead::for_test("GET", "/api/method/x", &[]);
    Some(Ctx::new(site, head, Arc::new(SystemClock), settings))
}

async fn insert(ctx: &mut Ctx, doctype: &str, row: &[(&str, &str)]) {
    let cols: Vec<String> = row.iter().map(|(c, _)| format!("`{c}`")).collect();
    let marks = vec!["?"; row.len()].join(", ");
    let sql = format!(
        "INSERT INTO `tab{doctype}` ({}) VALUES ({marks})",
        cols.join(", ")
    );
    let params: Vec<Value> = row.iter().map(|(_, v)| (*v).into()).collect();
    karat_db::execute(&mut ctx.db, &sql, &params).await.unwrap();
}

/// The `m6flow-*` names that `user` sees in the list and those that pass the check per document (without the prefix).
async fn visible(ctx: &mut Ctx, doctype: &str, user: &str) -> (Vec<String>, Vec<String>) {
    ctx.set_user(user, Some("System User".into()));
    let mut query = Query::select();
    query
        .column(Alias::new("name"))
        .from(Alias::new(format!("tab{doctype}")))
        .order_by(Alias::new("name"), Order::Asc);
    let names = |rows: Vec<karat_db::Row>| -> Vec<String> {
        rows.iter()
            .filter_map(|r| r.get("name").and_then(Value::as_str))
            .filter_map(|n| n.strip_prefix("m6flow-").map(str::to_owned))
            .collect()
    };
    let all = names(karat_db::qb::select(&mut ctx.db, &query).await.unwrap());
    let path = hook_paths(ctx, "permission_query_conditions", doctype)
        .await
        .unwrap();
    if let Some(cond) = call_query_conditions(ctx, &path[0], user, doctype)
        .await
        .unwrap()
    {
        query.cond_where(match_condition(&cond));
    }
    let listed = names(karat_db::qb::select(&mut ctx.db, &query).await.unwrap());
    let path = hook_paths(ctx, "has_permission", doctype).await.unwrap();
    let mut allowed = Vec::new();
    for short in all {
        let doc = karat_perm::check::load_doc(ctx, doctype, &format!("m6flow-{short}"))
            .await
            .unwrap();
        if call_has_permission(ctx, &path[0], &doc, "read", user)
            .await
            .unwrap()
        {
            allowed.push(short);
        }
    }
    (listed, allowed)
}

/// All rows only exist in the test transaction.
#[tokio::test]
async fn flow_list_and_document_agree() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let c = &mut ctx;
    // A role inserted in this transaction is read too.
    karat_perm::cache::bypass(c);
    insert(
        c,
        "Has Role",
        &[
            ("name", "m6flow-hr0"),
            ("parent", FLOW),
            ("parenttype", "User"),
            ("parentfield", "roles"),
            ("role", "Flow User"),
        ],
    )
    .await;
    for (name, owner, source, personal, access) in [
        ("m6flow-a", FLOW, "Manual", "0", "Restricted"),
        ("m6flow-b", "Administrator", "Manual", "0", "Restricted"),
        ("m6flow-c", "Administrator", "Trigger", "0", "Restricted"),
        ("m6flow-d", OTHER, "Trigger", "1", "Restricted"),
        ("m6flow-e", "Guest", "Manual", "0", "Restricted"),
    ] {
        insert(
            c,
            "Flow Session",
            &[
                ("name", name),
                ("owner", owner),
                ("source", source),
                ("personal_trigger", personal),
                ("general_access", access),
            ],
        )
        .await;
        insert(
            c,
            "Flow Run",
            &[
                ("name", name),
                ("owner", owner),
                ("source", source),
                ("session", name),
            ],
        )
        .await;
    }
    // `m6flow-r`: System Manager only; `m6flow-s`: holders of KT User; `m6flow-t`: without a role.
    for (name, role) in [
        ("m6flow-r", "System Manager"),
        ("m6flow-s", "KT User"),
        ("m6flow-t", ""),
    ] {
        for dt in ["Flow Agent", "Flow Model"] {
            insert(c, dt, &[("name", name), ("owner", "Administrator")]).await;
            if !role.is_empty() {
                let row = format!("{name}-{dt}");
                insert(
                    c,
                    "Has Role",
                    &[
                        ("name", &row),
                        ("parent", name),
                        ("parenttype", dt),
                        ("parentfield", "roles"),
                        ("role", role),
                    ],
                )
                .await;
            }
        }
    }
    for (name, enabled, global, agent) in [
        ("m6flow-k1", "1", "1", ""),
        ("m6flow-k2", "1", "0", "m6flow-s"),
        ("m6flow-k3", "1", "0", "m6flow-r"),
        ("m6flow-k4", "0", "1", ""),
        ("m6flow-k5", "1", "0", ""),
    ] {
        insert(
            c,
            "Flow Skill",
            &[("name", name), ("enabled", enabled), ("is_global", global)],
        )
        .await;
        if !agent.is_empty() {
            insert(
                c,
                "Flow Agent Skill",
                &[
                    ("name", name),
                    ("parent", agent),
                    ("parenttype", "Flow Agent"),
                    ("parentfield", "skills"),
                    ("skill", name),
                ],
            )
            .await;
        }
    }
    for (name, scope, user) in [
        ("m6flow-m1", "Agent", ""),
        ("m6flow-m2", "User", FLOW),
        ("m6flow-m3", "User", OTHER),
    ] {
        insert(
            c,
            "Flow Agent Memory",
            &[("name", name), ("scope", scope), ("user", user)],
        )
        .await;
    }

    for (doctype, user, want) in [
        ("Flow Session", MANAGER, "c e"),
        ("Flow Session", FLOW, "a"),
        ("Flow Session", OTHER, "d"),
        ("Flow Session", "Administrator", "a b c d e"),
        ("Flow Run", MANAGER, "c e"),
        ("Flow Run", FLOW, "a"),
        ("Flow Agent", MANAGER, "r s t"),
        ("Flow Agent", FLOW, "s t"),
        ("Flow Model", FLOW, "s t"),
        ("Flow Skill", MANAGER, "k1 k2 k3 k4 k5"),
        ("Flow Skill", FLOW, "k1 k2"),
        ("Flow Agent Memory", MANAGER, "m1"),
        ("Flow Agent Memory", FLOW, "m1 m2"),
        ("Flow Agent Memory", "Administrator", "m1 m2 m3"),
    ] {
        let want: Vec<String> = want.split(' ').map(str::to_owned).collect();
        assert_eq!(
            visible(c, doctype, user).await,
            (want.clone(), want),
            "{doctype} {user}"
        );
    }

    // A session open to everyone only passes the check per document, and only for read.
    karat_db::execute(
        &mut c.db,
        "UPDATE `tabFlow Session` SET `general_access` = 'Everyone' WHERE `name` = 'm6flow-b'",
        &[],
    )
    .await
    .unwrap();
    let doc = karat_perm::check::load_doc(c, "Flow Session", "m6flow-b")
        .await
        .unwrap();
    let path = "frappe.flow.permissions.has_session_permission";
    assert!(
        call_has_permission(c, path, &doc, "read", FLOW)
            .await
            .unwrap()
    );
    assert!(
        !call_has_permission(c, path, &doc, "write", FLOW)
            .await
            .unwrap()
    );
    c.db.rollback_and_chain().await.unwrap();
}
