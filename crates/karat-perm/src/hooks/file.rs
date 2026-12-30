//! Port of the File permission hooks (FR-PERM-6, FR-API-6, M4-D9, stage S11): `frappe/core/doctype/file/file.py`
//! `get_permission_query_conditions` (1169-1219) with `_scoped_attachment_condition` (1222-1238),
//! `_split_doctypes_by_owner_constraint` (1241-1258), `_split_doctypes_by_user_permissions` (1261-1290), and
//! `_get_user_permission_field_conditions` (1293-1322), registered in `frappe/hooks.py:permission_query_conditions`
//! for the DocType `File`.
//!
//! - Administrator: no condition (`""`).
//! - Without the role `Desk User` (Website User): only the user's own Files.
//! - Desk user: an OR of public Files, the user's own unattached Files, Files attached to a DocType that is openly
//!   readable, plus per DocType with `if_owner` and per DocType restricted by User Permissions the clause
//!   `attached_to_doctype = X AND (EXISTS (SELECT 1 FROM tabX WHERE tabX.name = tabFile.attached_to_name AND ...) OR
//!   attached_to_name IN (<shared>))`.
//!
//! The upstream SQL string is written as `sea_query::Condition` with bind values (D-6); `repr(dt)` and
//! `frappe.db.escape(...)` become equivalent bind values.
//!
//! The File `has_permission` hook (`file.py:has_permission` 1129-1166) loads the attached document (`get_lazy_doc`), so
//! its port is in `karat_doc::file::perm::has_permission` (S10) and is registered in `karat_sdk::perm_hooks` by
//! `karat_desk::file_read::register` (S11; karat-perm does not depend on karat-doc). That is why
//! [`PORTED_HAS_PERMISSION`] is empty and [`FILE_HAS_PERMISSION`] is exported for that registration.

use super::col;
use crate::roles::{self, SYSTEM_USER_ROLE};
use crate::{ADMINISTRATOR, query, role, share, sql, user_perm};
use karat_core::{BoxFuture, Ctx, FrappeResult};
use karat_db::query::plan::PermCond;
use karat_sdk::perm_hooks::{HasPermissionHook, QueryConditionHook};
use sea_query::{Alias, Condition, Expr, ExprTrait, Func, Query, SimpleExpr};

/// Manifest path of the File `has_permission` hook (port in `karat_doc::file::perm`, registered through the SDK).
pub const FILE_HAS_PERMISSION: &str = "frappe.core.doctype.file.file.has_permission";
const FILE_QUERY: &str = "frappe.core.doctype.file.file.get_permission_query_conditions";

/// Manifest paths of `has_permission` ported by this submodule (empty: see the module docs).
pub const PORTED_HAS_PERMISSION: [&str; 0] = [];

/// Manifest paths of `permission_query_conditions` ported by this submodule.
pub const PORTED_QUERY: [&str; 1] = [FILE_QUERY];

/// This submodule's `has_permission` implementation (none; File is registered through `karat_sdk::perm_hooks`).
pub fn has_permission_hook(_path: &str) -> Option<HasPermissionHook> {
    None
}

/// This submodule's `permission_query_conditions` implementation for the manifest `path` (None = not owned by this
/// submodule).
pub fn query_conditions_hook(path: &str) -> Option<QueryConditionHook> {
    (path == FILE_QUERY).then_some(file_query as QueryConditionHook)
}

/// User Permission condition of one DocType (`_get_user_permission_field_conditions`): the column and the permitted
/// documents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldCondition {
    /// Fieldname (`name` or a Link field).
    pub fieldname: String,
    /// `doc` values of the User Permission entries (None for an entry without `doc`; `frappe.db.escape(None)` =
    /// `NULL`).
    pub docs: Vec<Option<String>>,
}

/// `_get_user_permission_field_conditions(doctype, user_permissions, strict)`, pure part: `link_fields` =
/// `(options, fieldname)` from `[{"options": doctype, "fieldname": "name"}, *meta.get_link_fields()]` without
/// `ignore_user_permissions` fields. An entry is used when `applicable_for` is empty or equals `doctype`.
pub fn user_permission_field_conditions(
    up: &user_perm::UserPerms,
    doctype: &str,
    link_fields: &[(Option<String>, String)],
) -> Vec<FieldCondition> {
    let mut out = Vec::new();
    for (options, fieldname) in link_fields {
        let Some(options) = options else {
            continue;
        };
        let permitted = up.get(options);
        if permitted.is_empty() {
            continue;
        }
        let docs: Vec<Option<String>> = permitted
            .iter()
            .filter(|p| {
                p.applicable_for
                    .as_deref()
                    .is_none_or(|a| a.is_empty() || a == doctype)
            })
            .map(|p| p.doc.clone())
            .collect();
        if docs.is_empty() {
            continue;
        }
        out.push(FieldCondition {
            fieldname: fieldname.clone(),
            docs,
        });
    }
    out
}

/// Bind value of `frappe.db.escape(doc, percent=False)`.
fn doc_values(docs: &[Option<String>]) -> Vec<SimpleExpr> {
    docs.iter()
        .map(|d| match d {
            Some(s) => Expr::val(s.as_str()),
            None => Expr::val(Option::<String>::None),
        })
        .collect()
}

/// `{table}.`{fieldname}` IN (docs)` (strict) or `(ifnull({field}, '') = '' OR {field} IN (docs))`.
fn field_condition(doctype: &str, fc: &FieldCondition, strict: bool) -> Condition {
    let field = || col(doctype, &fc.fieldname);
    let in_docs = field().is_in(doc_values(&fc.docs));
    if strict {
        Condition::all().add(in_docs)
    } else {
        Condition::any()
            .add(Expr::expr(Func::if_null(field(), "")).eq(""))
            .add(in_docs)
    }
}

/// `_scoped_attachment_condition(doctype, user, exists_condition)`.
fn scoped_attachment_condition(
    doctype: &str,
    exists_condition: Condition,
    shared: &[String],
) -> Condition {
    let table = karat_db::table_name(doctype);
    let exists = Query::select()
        .expr(Expr::val(1))
        .from(Alias::new(table.as_str()))
        .and_where(
            col(doctype, "name").equals((Alias::new("tabFile"), Alias::new("attached_to_name"))),
        )
        .cond_where(exists_condition)
        .to_owned();
    let mut inner = Condition::any().add(Expr::exists(exists));
    if !shared.is_empty() {
        inner = inner.add(col("File", "attached_to_name").is_in(shared.iter().map(String::as_str)));
    }
    Condition::all()
        .add(col("File", "attached_to_doctype").eq(doctype))
        .add(inner)
}

/// Result of splitting the readable DocTypes for the File clauses.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReadableSplit {
    /// Openly readable: `attached_to_doctype IN (...)`.
    pub open: Vec<String>,
    /// Readable by the owner only (`if_owner`).
    pub owner_restricted: Vec<String>,
    /// Restricted by User Permissions: the DocType and the conditions per field (joined with AND).
    pub user_perm_restricted: Vec<(String, Vec<FieldCondition>)>,
}

/// `frappe.get_all("DocType", filters={"name": ["in", candidate_doctypes]}, pluck="name")`.
async fn existing_doctypes(ctx: &mut Ctx, candidates: &[String]) -> FrappeResult<Vec<String>> {
    if candidates.is_empty() {
        return Ok(Vec::new());
    }
    let stmt = Query::select()
        .column("name")
        .from(sql::table("DocType"))
        .and_where(Expr::col("name").is_in(candidates.iter().map(String::as_str)))
        .to_owned();
    sql::pluck_stmt(ctx, &stmt).await
}

/// `_split_doctypes_by_owner_constraint` and then `_split_doctypes_by_user_permissions` for the DocTypes readable by
/// `user` (`get_doctypes_with_read`, filtered to DocTypes that exist).
pub async fn split_readable(ctx: &mut Ctx, user: &str) -> FrappeResult<ReadableSplit> {
    let candidates = super::desk::doctypes_with_read(ctx, user).await?;
    let existing = existing_doctypes(ctx, &candidates).await?;
    let readable: Vec<String> = candidates
        .into_iter()
        .filter(|dt| existing.iter().any(|e| e == dt))
        .collect();

    let mut split = ReadableSplit::default();
    let mut openly = Vec::new();
    for dt in readable {
        let meta = karat_meta::get_meta(ctx, &dt).await?;
        if meta.issingle() {
            openly.push(dt);
            continue;
        }
        let perms = role::get_role_permissions(ctx, &meta, user, false).await?;
        if query::requires_owner_constraint(&perms) {
            split.owner_restricted.push(dt);
        } else {
            openly.push(dt);
        }
    }

    let up = user_perm::get_user_permissions(ctx, user).await?;
    if up.is_empty() {
        split.open = openly;
        return Ok(split);
    }
    for dt in openly {
        let meta = karat_meta::get_meta(ctx, &dt).await?;
        if meta.issingle() {
            split.open.push(dt);
            continue;
        }
        let mut link_fields: Vec<(Option<String>, String)> =
            vec![(Some(dt.clone()), "name".into())];
        link_fields.extend(
            meta.link_fields()
                .into_iter()
                .filter(|df| !df.truthy("ignore_user_permissions"))
                .map(|df| {
                    (
                        df.options().map(str::to_owned),
                        df.fieldname().unwrap_or_default().to_owned(),
                    )
                }),
        );
        let conds = user_permission_field_conditions(&up, &dt, &link_fields);
        if conds.is_empty() {
            split.open.push(dt);
        } else {
            split.user_perm_restricted.push((dt, conds));
        }
    }
    Ok(split)
}

/// `get_permission_query_conditions(user)` for a Desk user other than Administrator.
pub async fn desk_user_condition(ctx: &mut Ctx, user: &str) -> FrappeResult<Condition> {
    let split = split_readable(ctx, user).await?;
    let strict = ctx.system_settings.truthy("apply_strict_user_permissions");
    let mut any = Condition::any().add(col("File", "is_private").eq(0)).add(
        Condition::all()
            .add(col("File", "attached_to_doctype").is_null())
            .add(col("File", "owner").eq(user)),
    );
    if !split.open.is_empty() {
        any = any
            .add(col("File", "attached_to_doctype").is_in(split.open.iter().map(String::as_str)));
    }
    for dt in &split.owner_restricted {
        let shared = share::get_shared(ctx, dt, user, &[], None, None).await?;
        let owner = Condition::all().add(col(dt, "owner").eq(user));
        any = any.add(scoped_attachment_condition(dt, owner, &shared));
    }
    for (dt, conds) in &split.user_perm_restricted {
        let shared = share::get_shared(ctx, dt, user, &[], None, None).await?;
        let mut all = Condition::all();
        for fc in conds {
            all = all.add(field_condition(dt, fc, strict));
        }
        any = any.add(scoped_attachment_condition(dt, all, &shared));
    }
    Ok(any)
}

fn file_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async move {
        // `user = user or frappe.session.user`.
        let user = if user.is_empty() {
            ctx.user.clone()
        } else {
            user.to_owned()
        };
        if user == ADMINISTRATOR {
            return Ok(None);
        }
        let roles = roles::get_roles(ctx, &user).await?;
        if !roles.iter().any(|r| r == SYSTEM_USER_ROLE) {
            return Ok(Some(PermCond::Expr(
                Condition::all().add(col("File", "owner").eq(user.as_str())),
            )));
        }
        Ok(Some(PermCond::Expr(desk_user_condition(ctx, &user).await?)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::user_perm::{PyNum, UpEntry, UserPerms};
    use indexmap::IndexMap;
    use sea_query::{Asterisk, MysqlQueryBuilder};

    fn where_sql(cond: Condition) -> String {
        Query::select()
            .column(Asterisk)
            .from(sql::table("File"))
            .cond_where(cond)
            .to_string(MysqlQueryBuilder)
    }

    fn entry(doc: &str, applicable_for: Option<&str>) -> UpEntry {
        UpEntry {
            doc: Some(doc.into()),
            applicable_for: applicable_for.map(str::to_owned),
            is_default: PyNum::Int(0),
            hide_descendants: PyNum::Int(0),
        }
    }

    #[test]
    fn path_manifest() {
        assert!(query_conditions_hook(FILE_QUERY).is_some());
        assert!(query_conditions_hook(FILE_HAS_PERMISSION).is_none());
        assert!(has_permission_hook(FILE_HAS_PERMISSION).is_none());
        assert!(PORTED_HAS_PERMISSION.is_empty());
    }

    /// `_get_user_permission_field_conditions`: the field `name` and Links, `applicable_for` empty or equal to the
    /// DocType, fields without options are skipped, a DocType without entries gives no condition.
    #[test]
    fn user_permission_conditions_per_field() {
        let mut m = IndexMap::new();
        m.insert(
            "KT Simple".to_owned(),
            vec![
                entry("kt-simple-seed-1", None),
                entry("kt-m2-002", Some("")),
                entry("kt-simple-seed-3", Some("KT Parent")),
            ],
        );
        m.insert(
            "KT Tree".to_owned(),
            vec![entry("tree-a", Some("KT Attach"))],
        );
        let up = UserPerms(m);
        let fields = vec![
            (Some("KT Attach".to_owned()), "name".to_owned()),
            (Some("KT Simple".to_owned()), "simple".to_owned()),
            (Some("KT Tree".to_owned()), "tree".to_owned()),
            (None, "tanpa_options".to_owned()),
        ];
        let got = user_permission_field_conditions(&up, "KT Attach", &fields);
        assert_eq!(
            got,
            vec![
                FieldCondition {
                    fieldname: "simple".into(),
                    docs: vec![Some("kt-simple-seed-1".into()), Some("kt-m2-002".into())],
                },
                FieldCondition {
                    fieldname: "tree".into(),
                    docs: vec![Some("tree-a".into())],
                },
            ]
        );
        // KT Parent uses the applicable_for KT Parent entry for its KT Simple `name` field.
        let parent = vec![(Some("KT Simple".to_owned()), "simple".to_owned())];
        let got = user_permission_field_conditions(&up, "KT Parent", &parent);
        assert_eq!(got[0].docs.len(), 3);
        assert!(user_permission_field_conditions(&up, "KT Other", &[]).is_empty());
    }

    /// The clause text is equivalent to the upstream string (`_scoped_attachment_condition`, strict and non-strict).
    #[test]
    fn exists_clause_per_doctype() {
        let fc = FieldCondition {
            fieldname: "simple".into(),
            docs: vec![Some("a".into()), None],
        };
        let cond = scoped_attachment_condition(
            "KT Attach",
            Condition::all().add(field_condition("KT Attach", &fc, false)),
            &["s1".to_owned()],
        );
        assert_eq!(
            where_sql(cond),
            "SELECT * FROM `tabFile` WHERE `tabFile`.`attached_to_doctype` = 'KT Attach' AND (EXISTS(SELECT 1 FROM \
             `tabKT Attach` WHERE `tabKT Attach`.`name` = `tabFile`.`attached_to_name` AND (IFNULL(`tabKT \
             Attach`.`simple`, '') = '' OR `tabKT Attach`.`simple` IN ('a', NULL))) OR \
             `tabFile`.`attached_to_name` IN ('s1'))"
        );
        let strict = scoped_attachment_condition(
            "KT Owned",
            Condition::all().add(col("KT Owned", "owner").eq("u@x")),
            &[],
        );
        assert_eq!(
            where_sql(strict),
            "SELECT * FROM `tabFile` WHERE `tabFile`.`attached_to_doctype` = 'KT Owned' AND EXISTS(SELECT 1 FROM \
             `tabKT Owned` WHERE `tabKT Owned`.`name` = `tabFile`.`attached_to_name` AND `tabKT Owned`.`owner` = \
             'u@x')"
        );
        let s = where_sql(Condition::all().add(field_condition("KT Attach", &fc, true)));
        assert!(
            s.ends_with("WHERE `tabKT Attach`.`simple` IN ('a', NULL)"),
            "{s}"
        );
    }

    /// Ctx on a private DB (`KARAT_TEST_SITES`, site `karat.localhost` from the snapshot) with session user `user`.
    async fn db_ctx(user: &str) -> Option<Ctx> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.unwrap();
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .unwrap();
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::for_test("GET", "/api/method/x", &[]),
            std::sync::Arc::new(karat_core::SystemClock),
            ss,
        );
        let user_type = crate::roles::user_type(&mut ctx, user).await.unwrap();
        ctx.set_user(user, user_type);
        Some(ctx)
    }

    /// Names of the seed v4 Files (`kt4-file-*`) that pass the hook condition for `user`.
    async fn visible(ctx: &mut Ctx, user: &str) -> Vec<String> {
        let hook = query_conditions_hook(FILE_QUERY).unwrap();
        let cond = hook(ctx, user, "File").await.unwrap();
        let mut stmt = Query::select()
            .column((Alias::new("tabFile"), Alias::new("name")))
            .from(sql::table("File"))
            .and_where(col("File", "name").like("kt4-file-%"))
            .to_owned();
        match cond {
            None => {}
            Some(PermCond::Expr(c)) => {
                stmt.cond_where(c);
            }
            Some(other) => panic!("not a PermCond::Expr: {other:?}"),
        }
        let mut names = sql::pluck_stmt(ctx, &stmt).await.unwrap();
        names.sort();
        names
    }

    /// The hook result on seed v4 equals the oracle's File list per user (files.md 2.5, observed 12 Dec 2026):
    /// user_limited sees public files, their own private ones, and private ones attached to KT Attach (openly
    /// readable), but neither Administrator's unattached private ones nor those attached to KT Restricted. user_perm
    /// (User Permission KT Simple `kt-simple-seed-1`) sees the private attachments of `kt4-attach-1` (field `simple` =
    /// seed-1). user_website only sees their own.
    #[tokio::test]
    async fn seed_v4_per_user_db() {
        let Some(mut ctx) = db_ctx("Administrator").await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        let all = visible(&mut ctx, "Administrator").await;
        assert_eq!(all.len(), 8, "{all:?}");
        let limited = visible(&mut ctx, "user_limited@example.com").await;
        assert_eq!(
            limited,
            [
                "kt4-file-limited",
                "kt4-file-pixel",
                "kt4-file-private",
                "kt4-file-public",
                "kt4-file-remote-1",
                "kt4-file-remote-2",
            ]
        );
        let perm = visible(&mut ctx, "user_perm@example.com").await;
        assert_eq!(
            perm,
            [
                "kt4-file-pixel",
                "kt4-file-private",
                "kt4-file-public",
                "kt4-file-remote-1",
                "kt4-file-remote-2",
            ]
        );
        let website = visible(&mut ctx, "user_website@example.com").await;
        assert!(website.is_empty(), "{website:?}");
        ctx.db.rollback_and_chain().await.unwrap();
    }

    /// Branches `if_owner` (KT Owned) and DocShare: a private File attached to a KT Owned of Administrator only shows
    /// up for user_limited when that document is shared with them (fixture v3: `kto-admin-4`), and the attachments of
    /// their own KT Owned documents always show up. Synthetic rows in a transaction that is rolled back.
    #[tokio::test]
    async fn if_owner_and_share_db() {
        let user = "user_limited@example.com";
        let Some(mut ctx) = db_ctx(user).await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        let owned: Vec<String> = sql::pluck(
            &mut ctx,
            "SELECT `name` FROM `tabKT Owned` WHERE `owner` = ? ORDER BY `name` LIMIT 1",
            &[karat_core::Value::from(user)],
        )
        .await
        .unwrap();
        let mut rows = vec![
            ("kt4-file-s11-shared", "kto-admin-4"),
            ("kt4-file-s11-hidden", "s11-tidak-ada"),
        ];
        if let Some(o) = owned.first() {
            rows.push(("kt4-file-s11-own", o.as_str()));
        }
        for (name, dn) in &rows {
            karat_db::sql(
                &mut ctx.db,
                "INSERT INTO `tabFile` (`name`, `creation`, `modified`, `owner`, `is_private`, `file_name`, \
                 `attached_to_doctype`, `attached_to_name`) VALUES (?, NOW(6), NOW(6), 'Administrator', 1, ?, \
                 'KT Owned', ?)",
                &[
                    karat_core::Value::from(*name),
                    karat_core::Value::from(*name),
                    karat_core::Value::from(*dn),
                ],
            )
            .await
            .unwrap();
        }
        let split = split_readable(&mut ctx, user).await.unwrap();
        assert!(
            split.owner_restricted.iter().any(|d| d == "KT Owned"),
            "{split:?}"
        );
        let got = visible(&mut ctx, user).await;
        assert!(got.iter().any(|n| n == "kt4-file-s11-shared"), "{got:?}");
        assert!(!got.iter().any(|n| n == "kt4-file-s11-hidden"), "{got:?}");
        assert_eq!(
            got.iter().any(|n| n == "kt4-file-s11-own"),
            rows.len() == 3,
            "{got:?}"
        );
        ctx.db.rollback_and_chain().await.unwrap();
    }
}
