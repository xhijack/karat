//! Keputusan permission Karat dibandingkan dengan oracle (FR-PERM-1..7, docs/m2/perm.md, tahap M2 S8).
//!
//! Fixture `tests/data/perm.oracle.json` dibangkitkan `tests/data/gen_perm_oracle.py` di `bench console` oracle
//! (nol tulis) untuk Administrator, `user_limited`, `user_perm`, `user_website`, dan Guest atas snapshot v3. Uji
//! ini menghitung hal yang sama dengan `karat-perm` atas DB pribadi yang dipulihkan dari snapshot yang sama:
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m2s08 cargo test -p karat-perm --test perm_db
//! ```
//!
//! Kondisi list dibandingkan secara semantik: SQL kondisi oracle (`render_criterion`) dan kondisi Karat (dirender
//! sea-query) dijalankan pada tabel yang sama di DB pribadi, termasuk baris sintetis (ToDo, Note, Kanban Board,
//! Notification Log) yang disisipkan di transaksi uji lalu di-rollback. Daftar nama `frappe.get_list` oracle
//! dibandingkan dengan `SELECT name ... WHERE <filter> AND <kondisi Karat>`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, RequestHead, Site, SystemClock, Value};
use karat_db::query::plan::{CondPlan, CondRequest, PermCond, PlanRequest, PlanType};
use karat_perm::check::{self, HasPerm};
use karat_perm::{errors, fields, query, role, roles, share, user_perm};
use sea_query::{Alias, Condition, Expr, ExprTrait, Func, MysqlQueryBuilder, Query};
use serde_json::{Map, Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";

struct Env {
    site: Arc<Site>,
    ss: Arc<karat_core::SingleDoc>,
}

impl Env {
    async fn new() -> Option<Env> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(PathBuf::from(sites));
        let site = sites.get(SITE).await.unwrap();
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .unwrap();
        Some(Env { site, ss })
    }

    /// Ctx dengan session user `user` (`frappe.set_user`).
    async fn ctx(&self, user: &str) -> Ctx {
        let mut ctx = Ctx::new(
            self.site.clone(),
            RequestHead::for_test("GET", "/api/method/x", &[]),
            Arc::new(SystemClock),
            self.ss.clone(),
        );
        let user_type = if user == "Guest" {
            None
        } else {
            roles::user_type(&mut ctx, user).await.unwrap()
        };
        ctx.set_user(user, user_type);
        karat_perm::cache::clear(&mut ctx);
        ctx
    }
}

fn oracle() -> Vec<Json> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/perm.oracle.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Hook frappe yang sengaja belum di-port (STUB S-PERM-01, docs/stubs.md): Karat menjawab D-4
/// (`NotImplementedError`) di tempat oracle menjalankan hook. Hanya path ini yang boleh berbeda.
const STUB_HOOKS: [&str; 2] = [
    "hook permission_query_conditions frappe.core.doctype.comment.comment.get_permission_query_conditions",
    "hook has_permission frappe.core.doctype.comment.comment.has_permission",
];

/// Pengumpul selisih: semua dicetak lalu uji gagal sekali. Jawaban D-4 untuk [`STUB_HOOKS`] dicatat terpisah.
#[derive(Default)]
struct Diffs(Vec<String>, Vec<String>);

impl Diffs {
    fn eq(&mut self, what: impl std::fmt::Display, karat: &Json, oracle: &Json) {
        if serde_json::to_string(karat).unwrap() == serde_json::to_string(oracle).unwrap() {
            return;
        }
        let text = serde_json::to_string(karat).unwrap();
        if text.contains("NotImplementedError") && STUB_HOOKS.iter().any(|h| text.contains(h)) {
            self.1.push(format!("{what}: {karat}"));
            return;
        }
        self.0
            .push(format!("{what}\n  karat : {karat}\n  oracle: {oracle}"));
    }
}

fn s(v: &Json) -> &str {
    v.as_str().unwrap_or_default()
}

/// `message_log` sebagai dict Python tanpa `__frappe_exc_id`.
fn messages(ctx: &Ctx) -> Json {
    Json::Array(
        ctx.message_log
            .iter()
            .map(|m| {
                let mut j = m.to_json();
                if let Json::Object(o) = &mut j {
                    o.shift_remove("__frappe_exc_id");
                }
                j
            })
            .collect(),
    )
}

/// Bentuk `as_user` generator: nilai, err, messages, error_message, disable_traceback.
fn outcome(ctx: &Ctx, value: Json, err: Option<&karat_core::FrappeError>) -> Json {
    json!({
        "value": if err.is_some() { Json::Null } else { value },
        "err": err.map(|e| json!({"exc": e.exc.name(), "message": e.message})),
        "messages": messages(ctx),
        "error_message": ctx.flags.error_message.clone(),
        "disable_traceback": ctx.flags.disable_traceback,
    })
}

fn sorted(mut v: Vec<String>) -> Json {
    v.sort();
    json!(v)
}

/// List nama diurut ulang dengan urutan byte Rust (oracle mengurut dengan collation MariaDB).
fn sort_json(v: &Json) -> Json {
    match v {
        Json::Array(items) => {
            let mut names: Vec<String> = items
                .iter()
                .filter_map(|x| x.as_str().map(str::to_owned))
                .collect();
            names.sort();
            json!(names)
        }
        other => other.clone(),
    }
}

fn res_json<T: Into<Json>>(r: karat_core::FrappeResult<T>) -> Json {
    match r {
        Ok(v) => v.into(),
        Err(e) => json!({"exc": e.exc.name(), "message": e.message}),
    }
}

fn levels(v: &[Option<i64>]) -> Json {
    json!(v)
}

// ---------------------------------------------------------------------------------------------------------------
// Render PermCond (uji): mesin query (S5) punya renderer sendiri; di sini cukup untuk menjalankan kondisi.

fn col(table: &str, column: &str) -> Expr {
    Expr::col((Alias::new(table), Alias::new(column)))
}

fn render(c: &PermCond) -> Condition {
    match c {
        PermCond::All(v) => v.iter().fold(Condition::all(), |acc, x| acc.add(render(x))),
        PermCond::Any(v) => v.iter().fold(Condition::any(), |acc, x| acc.add(render(x))),
        PermCond::OwnerEq { table, user } => {
            Condition::all().add(col(table, "owner").eq(user.as_str()))
        }
        PermCond::UserPerm {
            table,
            column,
            docs,
            strict,
        } => {
            let isin = col(table, column).is_in(docs.iter().map(String::as_str));
            if *strict {
                Condition::all().add(isin)
            } else {
                Condition::any()
                    .add(Expr::expr(Func::if_null(col(table, column), "")).eq(""))
                    .add(isin)
            }
        }
        PermCond::NameIn { table, names } => {
            Condition::all().add(col(table, "name").is_in(names.iter().map(String::as_str)))
        }
        PermCond::NameInSelect {
            table,
            doctype,
            cond,
        } => {
            let sub = Query::select()
                .column(Alias::new("name"))
                .from(Alias::new(format!("tab{doctype}")))
                .cond_where(render(cond))
                .to_owned();
            Condition::all().add(col(table, "name").in_subquery(sub))
        }
        PermCond::Expr(e) => e.clone(),
    }
}

/// Teks SQL WHERE kondisi Karat (nilai disisipkan sea-query).
fn where_sql(c: &PermCond) -> String {
    let q = Query::select()
        .column(Alias::new("x"))
        .from(Alias::new("t"))
        .cond_where(render(c))
        .to_string(MysqlQueryBuilder);
    q.split_once(" WHERE ").map(|(_, w)| w.to_owned()).unwrap()
}

async fn names(ctx: &mut Ctx, sql: &str) -> Vec<String> {
    let rows = karat_db::sql(&mut ctx.db, sql, &[]).await.unwrap();
    let mut out: Vec<String> = rows
        .into_iter()
        .filter_map(|r| r.into_iter().next())
        .map(|(_, v)| match v {
            Value::Str(s) => s,
            other => format!("{other:?}"),
        })
        .collect();
    out.sort();
    out
}

/// Bandingkan kondisi Karat dengan SQL oracle secara semantik pada tabel (beralias) yang sama.
async fn compare_cond(
    ctx: &mut Ctx,
    diffs: &mut Diffs,
    what: &str,
    doctype: &str,
    alias: Option<&str>,
    karat: Result<CondPlan, karat_core::FrappeError>,
    oracle: &Json,
) {
    let from = match alias {
        Some(a) => format!("`tab{doctype}` AS `{a}`"),
        None => format!("`tab{doctype}`"),
    };
    let tname = alias.map_or_else(|| format!("tab{doctype}"), str::to_owned);
    let all = format!("SELECT `{tname}`.`name` FROM {from}");
    let oracle_err = oracle.get("err").filter(|e| !e.is_null());
    let karat_rows = match &karat {
        Err(e) => {
            diffs.eq(
                format!("{what} error"),
                &json!({"exc": e.exc.name(), "message": e.message}),
                oracle_err.unwrap_or(&Json::Null),
            );
            return;
        }
        Ok(CondPlan::Denied) => {
            let msg = format!("Insufficient Permission for <strong>{doctype}</strong>");
            diffs.eq(
                format!("{what} denied"),
                &json!({"exc": "PermissionError", "message": msg}),
                oracle_err.unwrap_or(&Json::Null),
            );
            return;
        }
        Ok(CondPlan::Unrestricted) => names(ctx, &all).await,
        Ok(CondPlan::Restricted(c)) => names(ctx, &format!("{all} WHERE {}", where_sql(c))).await,
    };
    if let Some(e) = oracle_err {
        diffs.eq(format!("{what} (oracle error)"), &json!(karat_rows), e);
        return;
    }
    let oracle_rows = match oracle.get("sql").and_then(Json::as_str) {
        Some(sql) => names(ctx, &format!("{all} WHERE ({sql})")).await,
        None => names(ctx, &all).await,
    };
    diffs.eq(
        format!("{what} rows ({})", plan_text(&karat)),
        &json!(karat_rows),
        &json!(oracle_rows),
    );
}

fn plan_text(p: &Result<CondPlan, karat_core::FrappeError>) -> String {
    match p {
        Ok(CondPlan::Restricted(c)) => where_sql(c),
        other => format!("{other:?}"),
    }
}

/// Baris sintetis untuk DocType hook yang kosong di snapshot (disisipkan di transaksi ctx, tidak di-commit).
async fn synthetic_rows(ctx: &mut Ctx) {
    let base = "`creation`, `modified`, `modified_by`, `docstatus`, `idx`";
    let now = "'2026-12-01 00:00:00', '2026-12-01 00:00:00', 'Administrator', 0, 0";
    let users = [
        "Administrator",
        "user_limited@example.com",
        "user_perm@example.com",
        "user_website@example.com",
    ];
    for (i, owner) in users.iter().enumerate() {
        for (j, other) in users.iter().enumerate() {
            let n = i * 10 + j;
            for sql in [
                format!(
                    "INSERT INTO `tabToDo` (`name`, `owner`, `allocated_to`, `assigned_by`, `description`, {base}) \
                     VALUES ('s8-todo-{n}', '{owner}', '{other}', NULL, 'x', {now})"
                ),
                format!(
                    "INSERT INTO `tabToDo` (`name`, `owner`, `allocated_to`, `assigned_by`, `description`, {base}) \
                     VALUES ('s8-todo-b{n}', 'Guest', NULL, '{other}', 'x', {now})"
                ),
                format!(
                    "INSERT INTO `tabNote` (`name`, `title`, `owner`, `public`, {base}) \
                     VALUES ('s8-note-{n}', 's8-note-{n}', '{owner}', {}, {now})",
                    j % 2
                ),
                format!(
                    "INSERT INTO `tabKanban Board` (`name`, `kanban_board_name`, `reference_doctype`, `field_name`, \
                     `owner`, `private`, {base}) VALUES ('s8-kb-{n}', 's8-kb-{n}', 'KT Simple', 'status', '{owner}', \
                     {}, {now})",
                    j % 2
                ),
                format!(
                    "INSERT INTO `tabNotification Log` (`name`, `for_user`, `owner`, `subject`, {base}) \
                     VALUES ('s8-nl-{n}', '{other}', '{owner}', 'x', {now})"
                ),
            ] {
                karat_db::sql(&mut ctx.db, &sql, &[]).await.unwrap();
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------

async fn check_user(env: &Env, u: &Json, diffs: &mut Diffs) {
    let user = s(&u["user"]).to_owned();
    let mut admin = env.ctx("Administrator").await;

    let roles = roles::get_roles(&mut admin, &user).await.unwrap();
    diffs.eq(format!("{user} roles"), &json!(*roles), &u["roles"]);
    let up = user_perm::get_user_permissions(&mut admin, &user)
        .await
        .unwrap();
    diffs.eq(
        format!("{user} user_permissions"),
        &up.to_json(),
        &u["user_permissions"],
    );

    // Per DocType.
    let mut conds_ctx = env.ctx(&user).await;
    synthetic_rows(&mut conds_ctx).await;
    for (dt, o) in u["doctypes"].as_object().unwrap() {
        let w = format!("{user} {dt}");
        let meta = karat_meta::get_meta(&mut admin, dt).await.unwrap();
        for (key, owner) in [("role_perms", false), ("role_perms_owner", true)] {
            let p = role::get_role_permissions(&mut admin, &meta, &user, owner)
                .await
                .unwrap();
            diffs.eq(format!("{w} {key}"), &Json::Object(p.to_json()), &o[key]);
        }
        let mut has = Map::new();
        for r in karat_perm::rights::STD_RIGHTS {
            let v = check::has_permission(&mut admin, HasPerm::new(dt, r).user(&user).quiet())
                .await
                .unwrap();
            has.insert(r.to_owned(), Json::Bool(v));
        }
        diffs.eq(format!("{w} has"), &Json::Object(has), &o["has"]);
        for (pt, expected) in o["logs"].as_object().unwrap() {
            let mut c = env.ctx(&user).await;
            let r = check::has_permission(&mut c, HasPerm::new(dt, pt)).await;
            assert!(r.is_ok(), "{w} logs {pt}: {r:?}");
            diffs.eq(format!("{w} logs {pt}"), &messages(&c), expected);
        }
        diffs.eq(
            format!("{w} only_select"),
            &json!(
                role::only_has_select_perm(&mut admin, dt, &user)
                    .await
                    .unwrap()
            ),
            &o["only_select"],
        );
        let ptype = fields::get_permission_type(&mut admin, dt, None, &user)
            .await
            .unwrap();
        diffs.eq(format!("{w} ptype"), &json!(ptype.as_str()), &o["ptype"]);
        for (key, pt) in [
            ("permitted", None),
            ("permitted_select", Some(PlanType::Select)),
            ("permitted_read", Some(PlanType::Read)),
        ] {
            let r = fields::permitted_fields(&mut admin, dt, None, &user, pt, true).await;
            diffs.eq(format!("{w} {key}"), &res_json(r), &o[key]);
        }
        let f = fields::filterable_fields(&mut admin, dt, None, None, &user)
            .await
            .unwrap();
        diffs.eq(format!("{w} filterable"), &sorted(f), &o["filterable"]);
        for (pt, expected) in o["permlevel"].as_object().unwrap() {
            let v = fields::permlevel_access(&mut admin, &meta, pt, None, &user)
                .await
                .unwrap();
            diffs.eq(format!("{w} permlevel {pt}"), &levels(&v), expected);
        }
        {
            let mut c = env.ctx(&user).await;
            let m = fields::masked_fields(&mut c, &meta, None).await.unwrap();
            let names: Vec<&str> = m.iter().filter_map(|d| d.fieldname()).collect();
            diffs.eq(format!("{w} masked"), &json!(names), &o["masked"]);
        }
        let shared = share::get_shared(&mut admin, dt, &user, &["read"], None, None)
            .await
            .unwrap();
        diffs.eq(format!("{w} shared"), &sorted(shared), &o["shared"]);
        {
            let table = format!("tab{dt}");
            let plan = query::conditions(
                &mut conds_ctx,
                &user,
                CondRequest {
                    doctype: dt,
                    table: &table,
                    aliased: false,
                    reference_doctype: None,
                    ignore_user_permissions: false,
                    other_tables: &[],
                },
            )
            .await;
            if meta.issingle() {
                // Tanpa tabel: cukup bentuk rencananya.
                let kind = match &plan {
                    Ok(CondPlan::Unrestricted) => json!({"sql": null, "err": null}),
                    Ok(CondPlan::Denied) => json!({"sql": null, "err": {
                        "exc": "PermissionError",
                        "message": format!("Insufficient Permission for <strong>{dt}</strong>"),
                    }}),
                    other => json!({"sql": format!("{other:?}"), "err": null}),
                };
                diffs.eq(format!("{w} cond"), &kind, &o["cond"]);
            } else {
                compare_cond(
                    &mut conds_ctx,
                    diffs,
                    &format!("{w} cond"),
                    dt,
                    None,
                    plan,
                    &o["cond"],
                )
                .await;
            }
        }
        {
            let mut c = env.ctx(&user).await;
            let r = errors::check_doctype_permission(&mut c, dt, "read").await;
            let out = outcome(&c, Json::Null, r.as_ref().err());
            diffs.eq(format!("{w} check_doctype"), &out, &o["check_doctype"]);
        }
    }

    // Child table dengan parent.
    for o in u["child"].as_array().unwrap() {
        let (child, parent) = (s(&o["doctype"]), s(&o["parent"]));
        let w = format!("{user} {child}<{parent}>");
        let mut has = Map::new();
        for r in karat_perm::rights::STD_RIGHTS {
            let v = check::has_permission(
                &mut admin,
                HasPerm::new(child, r)
                    .user(&user)
                    .parent(Some(parent))
                    .quiet(),
            )
            .await
            .unwrap();
            has.insert(r.to_owned(), Json::Bool(v));
        }
        diffs.eq(format!("{w} has"), &Json::Object(has), &o["has"]);
        {
            let mut c = env.ctx(&user).await;
            check::has_permission(&mut c, HasPerm::new(child, "read").parent(Some(parent)))
                .await
                .unwrap();
            diffs.eq(format!("{w} logs"), &messages(&c), &o["logs"]);
        }
        let pt = fields::get_permission_type(&mut admin, child, Some(parent), &user)
            .await
            .unwrap();
        diffs.eq(format!("{w} ptype"), &json!(pt.as_str()), &o["ptype"]);
        let r = fields::permitted_fields(&mut admin, child, Some(parent), &user, None, true).await;
        diffs.eq(format!("{w} permitted"), &res_json(r), &o["permitted"]);
        let f = fields::filterable_fields(&mut admin, child, Some(parent), None, &user)
            .await
            .unwrap();
        diffs.eq(format!("{w} filterable"), &sorted(f), &o["filterable"]);
        let meta = karat_meta::get_meta(&mut admin, child).await.unwrap();
        {
            let mut c = env.ctx(&user).await;
            let m = fields::masked_fields(&mut c, &meta, Some(parent))
                .await
                .unwrap();
            let names: Vec<&str> = m.iter().filter_map(|d| d.fieldname()).collect();
            diffs.eq(format!("{w} masked"), &json!(names), &o["masked"]);
        }
        for (pt, expected) in o["permlevel"].as_object().unwrap() {
            let v = fields::permlevel_access(&mut admin, &meta, pt, Some(parent), &user)
                .await
                .unwrap();
            diffs.eq(format!("{w} permlevel {pt}"), &levels(&v), expected);
        }
    }

    // Per dokumen.
    for o in u["docs"].as_array().unwrap() {
        let (dt, name) = (s(&o["doctype"]), s(&o["name"]));
        let w = format!("{user} {dt} {name}");
        let mut has = Map::new();
        for (pt, _) in o["has"].as_object().unwrap() {
            let mut c = env.ctx("Administrator").await;
            let r =
                check::has_permission(&mut c, HasPerm::new(dt, pt).name(name).user(&user).quiet())
                    .await;
            has.insert(pt.clone(), res_json(r));
        }
        diffs.eq(format!("{w} has"), &Json::Object(has), &o["has"]);
        {
            let mut c = env.ctx(&user).await;
            let r = match check::load_doc(&mut c, dt, name).await {
                Ok(doc) => check::get_doc_permissions(&mut c, &doc, Some(&user), Some("read"))
                    .await
                    .map(|p| p.to_json()),
                Err(e) => Err(e),
            };
            let out = match r {
                Ok(v) => outcome(&c, v, None),
                Err(e) => outcome(&c, Json::Null, Some(&e)),
            };
            diffs.eq(format!("{w} docperms"), &out, &o["docperms"]);
        }
        for (key, pt) in [("logs_read", "read"), ("logs_write", "write")] {
            let mut c = env.ctx(&user).await;
            let r = check::has_permission(&mut c, HasPerm::new(dt, pt).name(name)).await;
            let out = match r {
                Ok(v) => outcome(&c, json!(v), None),
                Err(e) => outcome(&c, Json::Null, Some(&e)),
            };
            diffs.eq(format!("{w} {key}"), &out, &o[key]);
        }
        {
            let mut c = env.ctx(&user).await;
            let r = match check::load_doc(&mut c, dt, name).await {
                Ok(doc) => errors::check_permission(&mut c, &doc, "read").await,
                Err(e) => Err(e),
            };
            let out = match r {
                Ok(()) => outcome(&c, json!(true), None),
                Err(e) => outcome(&c, Json::Null, Some(&e)),
            };
            diffs.eq(format!("{w} check"), &out, &o["check"]);
        }
        {
            let mut c = env.ctx(&user).await;
            let r =
                errors::has_permission_or_throw(&mut c, HasPerm::new(dt, "write").name(name)).await;
            let out = match r {
                Ok(v) => outcome(&c, json!(v), None),
                Err(e) => outcome(&c, Json::Null, Some(&e)),
            };
            diffs.eq(format!("{w} throw"), &out, &o["throw"]);
        }
    }

    // Kondisi tabel ber-alias, reference_doctype, ignore_user_permissions.
    for o in u["conds_extra"].as_array().unwrap() {
        let dt = s(&o["doctype"]);
        let alias = o["alias"].as_str();
        let table = alias.map_or_else(|| format!("tab{dt}"), str::to_owned);
        let plan = query::conditions(
            &mut conds_ctx,
            &user,
            CondRequest {
                doctype: dt,
                table: &table,
                aliased: alias.is_some(),
                reference_doctype: o["reference_doctype"].as_str(),
                ignore_user_permissions: o["ignore_user_permissions"].as_bool().unwrap(),
                other_tables: &[],
            },
        )
        .await;
        compare_cond(
            &mut conds_ctx,
            diffs,
            &format!("{user} extra {o}"),
            dt,
            alias,
            plan,
            o,
        )
        .await;
    }

    // Nama dokumen `frappe.get_list` (filter `name like`, kondisi permission Karat).
    for (dt, expected) in u["rows"].as_object().unwrap() {
        let mut c = env.ctx(&user).await;
        let w = format!("{user} rows {dt}");
        let plan = query::plan(
            &mut c,
            &user,
            PlanRequest {
                doctype: dt,
                parent_doctype: None,
                reference_doctype: None,
                ignore_user_permissions: false,
            },
        )
        .await
        .unwrap();
        let denied = json!({"exc": "PermissionError", "message": format!("Insufficient Permission for <strong>{dt}</strong>")});
        if !plan.has_select {
            diffs.eq(format!("{w} select"), &denied, expected);
            continue;
        }
        let table = format!("tab{dt}");
        let cond = query::conditions(
            &mut c,
            &user,
            CondRequest {
                doctype: dt,
                table: &table,
                aliased: false,
                reference_doctype: None,
                ignore_user_permissions: false,
                other_tables: &[],
            },
        )
        .await
        .unwrap();
        let filter = match dt.as_str() {
            "KT Simple" => "`name` LIKE 'kt-%'",
            "KT Parent" => "`name` LIKE 'KTP-%'",
            "KT Submittable" => "`name` LIKE 'KTS-%'",
            "KT Types" => "`name` LIKE 'ktt-%'",
            "KT Tree" => "`name` LIKE 'tree-%'",
            "KT Owned" => "`name` LIKE 'kto-%'",
            "KT Public" => "`name` LIKE 'ktpub-%'",
            _ => "1 = 1",
        };
        let got = match cond {
            CondPlan::Denied => denied,
            CondPlan::Unrestricted => {
                json!(
                    names(
                        &mut c,
                        &format!("SELECT `name` FROM `{table}` WHERE {filter}")
                    )
                    .await
                )
            }
            CondPlan::Restricted(p) => json!(
                names(
                    &mut c,
                    &format!(
                        "SELECT `name` FROM `{table}` WHERE {filter} AND ({})",
                        where_sql(&p)
                    )
                )
                .await
            ),
        };
        diffs.eq(&w, &got, &sort_json(expected));
    }

    // 17 list boot `user.can_*` (`UserPermissions.build_permissions`, session = user) sebagai himpunan.
    {
        let mut c = env.ctx(&user).await;
        let roles = roles::get_roles(&mut c, &user).await.unwrap();
        let lists = karat_perm::boot::build_permissions(&mut c, &user, &roles)
            .await
            .unwrap();
        for (key, list) in lists.entries() {
            diffs.eq(format!("{user} boot {key}"), &sorted(list), &u["boot"][key]);
        }
    }

    // `Document.apply_fieldlevel_read_permissions` (session = user).
    for o in u["fieldlevel"].as_array().unwrap() {
        let (dt, name) = (s(&o["doctype"]), s(&o["name"]));
        let mut c = env.ctx(&user).await;
        let mut doc = check::load_doc(&mut c, dt, name).await.unwrap();
        let masked = fields::apply_fieldlevel_read_permissions(&mut c, &mut doc)
            .await
            .unwrap();
        let meta = karat_meta::get_meta(&mut c, dt).await.unwrap();
        let present: Vec<&str> = meta
            .fields
            .iter()
            .filter_map(|df| df.fieldname())
            .filter(|f| doc.fields.contains_key(*f) || doc.children.contains_key(*f))
            .collect();
        let mut masked_names: Vec<String> = masked.parent.iter().cloned().collect();
        masked_names.sort();
        let masked_values: Map<String, Json> = masked_names
            .iter()
            .map(|f| (f.clone(), doc.get(f).map_or(Json::Null, Value::to_json)))
            .collect();
        let mut children = Map::new();
        for (tf, child) in meta.table_doctypes(true) {
            let cmeta = karat_meta::get_meta(&mut c, &child).await.unwrap();
            let rows: Vec<Json> = doc
                .children
                .get(&tf)
                .map(|rows| {
                    rows.iter()
                        .map(|r| {
                            json!(
                                cmeta
                                    .fields
                                    .iter()
                                    .filter_map(|df| df.fieldname())
                                    .filter(|f| r.fields.contains_key(*f))
                                    .collect::<Vec<_>>()
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            children.insert(tf, Json::Array(rows));
        }
        let got = json!({
            "present": present,
            "masked": masked_names,
            "masked_values": masked_values,
            "children": children,
        });
        diffs.eq(format!("{user} fieldlevel {dt} {name}"), &got, &o["value"]);
    }

    // Default User Permission (`frappe.defaults.get_user_default`, session = user).
    {
        let mut c = env.ctx(&user).await;
        let defaults = user_defaults(&mut c, &user).await;
        for (key, expected) in u["user_default"].as_object().unwrap() {
            let v = user_perm::get_user_default(&mut c, key, &user, &defaults)
                .await
                .unwrap();
            diffs.eq(
                format!("{user} user_default {key}"),
                &v.unwrap_or(Json::Null),
                expected,
            );
        }
    }
}

/// `frappe.defaults.get_defaults(user)` (tanpa listify; cukup untuk kunci uji).
async fn user_defaults(ctx: &mut Ctx, user: &str) -> Map<String, Json> {
    let mut out = Map::new();
    for parent in ["__default", user] {
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `defkey`, `defvalue` FROM `tabDefaultValue` WHERE `parent` = ? ORDER BY `creation`",
            &[Value::from(parent)],
        )
        .await
        .unwrap();
        for r in rows {
            if let (Some(k), Some(v)) = (r.get("defkey").and_then(Value::as_str), r.get("defvalue"))
            {
                out.insert(k.to_owned(), v.to_json());
            }
        }
    }
    out.insert("user".into(), json!(user));
    out.insert("owner".into(), json!(user));
    out
}

#[tokio::test]
async fn keputusan_permission_sama_dengan_oracle() {
    let Some(env) = Env::new().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let mut diffs = Diffs::default();
    for u in oracle() {
        check_user(&env, &u, &mut diffs).await;
    }
    for d in &diffs.1 {
        eprintln!("D-4 (S-PERM-01): {d}");
    }
    if !diffs.0.is_empty() {
        let n = diffs.0.len();
        for d in diffs.0.iter().take(60) {
            eprintln!("{d}");
        }
        panic!("{n} selisih permission dengan oracle");
    }
}

/// `frappe.get_list(doctype, filters, pluck="name", limit_page_length=0, order_by="name asc")` lewat mesin query
/// (M2-D6) dengan [`karat_perm::PermEnv`]: hasil sama dengan oracle untuk kelima user (perm.md 2.10).
#[tokio::test]
async fn get_list_lewat_mesin_query_sama_dengan_oracle() {
    use karat_db::query::{DatabaseQuery, ExecuteArgs};
    let Some(env) = Env::new().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let mut diffs = Diffs::default();
    for u in oracle() {
        let user = s(&u["user"]).to_owned();
        for (dt, expected) in u["rows"].as_object().unwrap() {
            let filters = match dt.as_str() {
                "KT Simple" => json!([["name", "like", "kt-%"]]),
                "KT Parent" => json!([["name", "like", "KTP-%"]]),
                "KT Submittable" => json!([["name", "like", "KTS-%"]]),
                "KT Types" => json!([["name", "like", "ktt-%"]]),
                "KT Tree" => json!([["name", "like", "tree-%"]]),
                "KT Owned" => json!([["name", "like", "kto-%"]]),
                "KT Public" => json!([["name", "like", "ktpub-%"]]),
                _ => json!([]),
            };
            let args = ExecuteArgs::new()
                .set("fields", json!(["name"]))
                .set("filters", filters)
                .set("order_by", json!("name asc"))
                .set("limit_page_length", json!(0));
            let mut c = env.ctx(&user).await;
            let result = {
                let mut penv = karat_perm::PermEnv::new(&mut c, None);
                DatabaseQuery { doctype: dt }
                    .execute_dicts(&mut penv, &args)
                    .await
            };
            let got = match result {
                Ok(rows) => {
                    let mut n: Vec<String> = rows
                        .into_iter()
                        .filter_map(|r| r.get("name").and_then(Value::as_str).map(str::to_owned))
                        .collect();
                    n.sort();
                    json!(n)
                }
                Err(e) => {
                    let e = karat_core::FrappeError::from(e);
                    json!({"exc": e.exc.name(), "message": e.message})
                }
            };
            diffs.eq(format!("{user} get_list {dt}"), &got, &sort_json(expected));
        }
    }
    if !diffs.0.is_empty() {
        let n = diffs.0.len();
        for d in &diffs.0 {
            eprintln!("{d}");
        }
        panic!("{n} selisih get_list dengan oracle");
    }
}

/// `karat_http::PermBridge` (M2-D7): `handle_does_not_exist_error` (perm.md 2.11) dan `list_values` kanban.
#[tokio::test]
async fn jembatan_permission() {
    use karat_core::{ExcType, FrappeError};
    let Some(env) = Env::new().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let bridge: Arc<dyn karat_http::PermBridge> = Arc::new(karat_perm::Bridge);

    // `getdoc` Error Log tidak ada sebagai user_limited: 404 menjadi 403 doctype access (pesan "not found" hilang).
    let mut c = env.ctx("user_limited@example.com").await;
    c.ext.insert(bridge.clone());
    let nf = c
        .throw(ExcType::DoesNotExistError, "Error Log nope-x not found")
        .with_doctype("Error Log");
    let e = karat_http::bridge::handle_does_not_exist_error(&mut c, nf).await;
    assert_eq!(e.exc, ExcType::PermissionError);
    assert!(c.flags.disable_traceback);
    assert_eq!(
        c.flags.error_message.as_deref(),
        Some("No permission for Error Log")
    );
    assert_eq!(
        messages(&c),
        json!([{"message": "User <strong>user_limited@example.com</strong> does not have doctype access via role permission for document <strong>Error Log</strong>", "as_table": false, "title": "Message"}])
    );

    // KT Simple tidak ada sebagai user_perm: tetap 404.
    let mut c = env.ctx("user_perm@example.com").await;
    c.ext.insert(bridge.clone());
    let nf = c
        .throw(ExcType::DoesNotExistError, "KT Simple nope-x not found")
        .with_doctype("KT Simple");
    let e = karat_http::bridge::handle_does_not_exist_error(&mut c, nf).await;
    assert_eq!(e.exc, ExcType::DoesNotExistError);
    assert!(!c.flags.disable_traceback);
    assert_eq!(c.message_log.len(), 1);

    // DoesNotExistError tanpa doctype tidak disentuh.
    let plain = FrappeError::new(ExcType::DoesNotExistError, "x");
    let e = karat_http::bridge::handle_does_not_exist_error(&mut c, plain.clone()).await;
    assert_eq!(e, plain);

    // Kanban: user_limited (Desk User punya read Kanban Board, hook) -> list; Guest -> PermissionError ditelan.
    let mut c = env.ctx("user_limited@example.com").await;
    let rows = karat_perm::bridge::list_values(
        &mut c,
        "Kanban Board",
        &["field_name"],
        &json!({"reference_doctype": "KT Simple"}),
    )
    .await
    .unwrap();
    assert_eq!(rows, Some(Vec::new()));
    let mut c = env.ctx("Guest").await;
    let rows = karat_perm::bridge::list_values(
        &mut c,
        "Kanban Board",
        &["field_name"],
        &json!({"reference_doctype": "KT Simple"}),
    )
    .await
    .unwrap();
    assert_eq!(rows, None);
    assert_eq!(
        c.message_log.len(),
        1,
        "pesan frappe.throw tetap di message_log"
    );
}

/// Temuan review M2 PERM-1 dan PERM-2 (permissions.py:has_permission truthiness `if doc:`,
/// model/document.py:Document.load_from_db Single tanpa melihat nama). Nilai oracle dari `bench console` sebagai
/// user_limited, baris child yatim disisipkan lalu di-rollback: KT Child `research-fx2-orphan` (parent `''`) read
/// dan write True, KT Single `foo` read True, KT Simple `''` read True, KT Owned `''` write False. Sejak fixture v3
/// (M3-D16 d) user_limited punya DocShare write `kto-admin-4`, jadi KT Owned `''` write menjadi True lewat share
/// (permissions.py:has_permission, `frappe.share.get_shared`); cabang False tanpa share dicek dengan user_perm
/// (oracle v3: user_limited True, user_perm False).
#[tokio::test]
async fn nama_falsy_dan_single_nama_bebas() {
    let Some(env) = Env::new().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let mut c = env.ctx("user_limited@example.com").await;
    // Di transaksi ctx, tidak di-commit.
    karat_db::sql(
        &mut c.db,
        "INSERT INTO `tabKT Child` (`name`, `parent`, `parenttype`, `parentfield`, `creation`, `modified`, \
         `modified_by`, `owner`, `docstatus`, `idx`) VALUES ('research-fx2-orphan', '', 'KT Parent', 'items', \
         '2026-12-01 00:00:00', '2026-12-01 00:00:00', 'Administrator', 'Administrator', 0, 1)",
        &[],
    )
    .await
    .unwrap();
    for (doctype, name, ptype, expected) in [
        ("KT Child", "research-fx2-orphan", "read", true),
        ("KT Child", "research-fx2-orphan", "write", true),
        ("KT Single", "foo", "read", true),
        ("KT Single", "kt single", "read", true),
        ("KT Single", "foo", "write", false),
        ("KT Single", "", "read", true),
        ("KT Simple", "", "read", true),
        ("KT Owned", "", "write", true),
    ] {
        karat_perm::cache::clear(&mut c);
        let got = check::has_permission(&mut c, HasPerm::new(doctype, ptype).name(name).quiet())
            .await
            .unwrap_or_else(|e| panic!("{doctype} {name:?} {ptype}: {e:?}"));
        assert_eq!(got, expected, "{doctype} {name:?} {ptype}");
    }
    let mut c = env.ctx("user_perm@example.com").await;
    karat_perm::cache::clear(&mut c);
    let got = check::has_permission(&mut c, HasPerm::new("KT Owned", "write").name("").quiet())
        .await
        .unwrap();
    assert!(!got, "user_perm KT Owned \"\" write");
}

/// Cabang bug upstream `report_name IN ()` PQC Number Card (review G1 A-3/D-1; `number_card.py:
/// get_permission_query_conditions`, pypika `isin([])`). Di fixture v4 daftar report user_limited tidak pernah
/// kosong (`kt4-report-limited` ber-Has Role KT User, `kt4-report-norole` tanpa Has Role tetap diizinkan lewat
/// `desk_views.py: DeskViews._build_user_pages_or_reports` cabang `rows_with_no_roles`), jadi skenario
/// `read/perm/desk_doctypes_*` menjawab 200. Cabang `IN ()` hanya tercapai bila semua report nonaktif
/// (`exclude_disabled_reports`), dan menghapus Has Role tidak cukup.
///
/// Golden oracle (bench console, `UPDATE tabReport SET disabled=1 WHERE name LIKE 'kt4-report%'` lalu
/// `frappe.db.rollback()`, 12 Desember 2026): `DeskViews.get_allowed_report_names` = `[]`, PQC diawali
/// `` ((`type`='Report' AND `report_name` IN ()) OR (`type`='Custom' AND `document_type` IN ( ``, dan
/// `frappe.get_list("Number Card")` sebagai user_limited melempar `MySQLdb.ProgrammingError` args[0] 1064 dengan
/// pesan `You have an error in your SQL syntax; ... near ')) OR (`type`='Custom' AND `document_type` IN ('KT UUID',
/// ...` (sisa teks `near` memuat urutan set Python). Karat: kelas, kode, dan pesan sampai awal teks `near` sama;
/// teks SQL sesudahnya memuat placeholder bind (`` `type` = ? ``), Tier B DEV-23. Update hanya di transaksi ctx,
/// tidak di-commit.
#[tokio::test]
async fn number_card_tanpa_report_diizinkan_1064() {
    use karat_db::query::{DatabaseQuery, ExecuteArgs};
    let Some(env) = Env::new().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let mut c = env.ctx("user_limited@example.com").await;
    karat_db::sql(
        &mut c.db,
        "UPDATE `tabReport` SET `disabled` = 1 WHERE `name` LIKE 'kt4-report%'",
        &[],
    )
    .await
    .unwrap();
    karat_perm::cache::clear(&mut c);
    let args = ExecuteArgs::new().set("fields", json!(["name"]));
    let result = {
        let mut penv = karat_perm::PermEnv::new(&mut c, None);
        DatabaseQuery {
            doctype: "Number Card",
        }
        .execute_dicts(&mut penv, &args)
        .await
    };
    let e =
        karat_core::FrappeError::from(result.expect_err("report_name IN () harus ditolak MariaDB"));
    assert_eq!(e.exc, karat_core::ExcType::ProgrammingError, "{e:?}");
    // Bentuk pesan sama dengan oracle sampai awal teks `near`; sisanya teks SQL yang dirender berbeda (oracle: nilai
    // literal pypika + mogrify, Karat: placeholder bind `?` dan kurung WHERE tambahan), Tier B DEV-23.
    assert!(
        e.message.starts_with(
            "(1064, \"You have an error in your SQL syntax; check the manual that corresponds to your MariaDB \
             server version for the right syntax to use near '"
        ),
        "{}",
        e.message
    );
    assert!(
        e.message.contains("`report_name`") || e.message.contains("OR (`type`"),
        "{}",
        e.message
    );
    // Kendali: tanpa update (transaksi baru), daftar report tidak kosong dan list berhasil.
    let mut c = env.ctx("user_limited@example.com").await;
    let rows = {
        let mut penv = karat_perm::PermEnv::new(&mut c, None);
        DatabaseQuery {
            doctype: "Number Card",
        }
        .execute_dicts(&mut penv, &args)
        .await
        .unwrap()
    };
    let names: Vec<&str> = rows
        .iter()
        .filter_map(|r| r.get("name").and_then(Value::as_str))
        .collect();
    assert_eq!(names, ["kt4-card-simple"]);
}
