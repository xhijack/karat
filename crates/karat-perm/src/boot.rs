//! Permission lists of boot `user.can_*` (FR-PERM-1/7, docs/m2/perm.md 2.2 and 7.2): a port of
//! `utils/user.py:UserPermissions.build_doctype_map`, `build_perm_map`, and `build_permissions`, together with
//! `permissions.py:get_valid_perms()` (Custom DocPerm replaces DocPerm per DocType), `get_perms_for`, and
//! `domain_settings.py:get_active_domains`/`get_active_modules`.
//!
//! Moved from `karat-desk/src/boot/user.rs` (M1) so that boot and search (M4) use one implementation;
//! non-Administrator boot works since S6b (M4-D6), and these lists are also tested through DB tests
//! (`tests/perm_db.rs`, 17 lists as sets). Upstream uses `list(set(...))`, so its order is not stable
//! between processes; Karat uses the order of first occurrence.

use crate::{rights, sql};
use indexmap::{IndexMap, IndexSet};
use karat_core::{Ctx, FrappeResult, Value};
use sea_query::{Alias, Asterisk, Expr, ExprTrait, Query};

/// One row of `doctype_map` (`build_doctype_map`).
struct DoctypeInfo {
    name: String,
    in_create: bool,
    module: Option<String>,
    istable: bool,
    issingle: bool,
    read_only: bool,
}

/// The 17 `UserPermissions` lists (`load_user` key order).
#[derive(Debug, Default, Clone)]
pub struct PermLists {
    pub can_select: Vec<String>,
    pub can_create: Vec<String>,
    pub can_write: Vec<String>,
    pub can_read: Vec<String>,
    pub can_submit: Vec<String>,
    pub can_cancel: Vec<String>,
    pub can_delete: Vec<String>,
    pub can_get_report: Vec<String>,
    pub allow_modules: Vec<String>,
    pub all_read: Vec<String>,
    pub can_search: Vec<String>,
    pub in_create: Vec<String>,
    pub can_export: Vec<String>,
    pub can_import: Vec<String>,
    pub can_print: Vec<String>,
    pub can_email: Vec<String>,
    pub permitted_modules: Vec<String>,
}

impl PermLists {
    /// `(key, list(set(value)))` in `load_user` order.
    pub fn entries(&self) -> [(&'static str, Vec<String>); 17] {
        let set = |v: &Vec<String>| -> Vec<String> {
            v.iter()
                .cloned()
                .collect::<IndexSet<_>>()
                .into_iter()
                .collect()
        };
        [
            ("can_select", set(&self.can_select)),
            ("can_create", set(&self.can_create)),
            ("can_write", set(&self.can_write)),
            ("can_read", set(&self.can_read)),
            ("can_submit", set(&self.can_submit)),
            ("can_cancel", set(&self.can_cancel)),
            ("can_delete", set(&self.can_delete)),
            ("can_get_report", set(&self.can_get_report)),
            ("allow_modules", set(&self.allow_modules)),
            ("all_read", set(&self.all_read)),
            ("can_search", set(&self.can_search)),
            ("in_create", set(&self.in_create)),
            ("can_export", set(&self.can_export)),
            ("can_import", set(&self.can_import)),
            ("can_print", set(&self.can_print)),
            ("can_email", set(&self.can_email)),
            ("permitted_modules", set(&self.permitted_modules)),
        ]
    }
}

/// `domain_settings.py:get_active_domains`: the domains in `Has Domain` (parent `Domain Settings`) plus `""`.
pub async fn active_domains(ctx: &mut Ctx) -> FrappeResult<Vec<String>> {
    let order = sql::default_order(ctx, "Has Domain").await?;
    let mut stmt = Query::select()
        .distinct()
        .column("domain")
        .from(Alias::new("tabHas Domain"))
        .and_where(Expr::col("parent").eq("Domain Settings"))
        .to_owned();
    sql::order_by(&mut stmt, order);
    let mut domains: Vec<String> = sql::pluck_stmt(ctx, &stmt).await?;
    domains.push(String::new());
    Ok(domains)
}

/// `domain_settings.py:get_active_modules`: Module Defs without `restrict_to_domain` or with an active domain.
async fn active_modules(ctx: &mut Ctx, domains: &[String]) -> FrappeResult<Vec<String>> {
    let order = sql::default_order(ctx, "Module Def").await?;
    let mut stmt = Query::select()
        .columns(["name", "restrict_to_domain"])
        .from(Alias::new("tabModule Def"))
        .to_owned();
    sql::order_by(&mut stmt, order);
    let rows = karat_db::qb::select(&mut ctx.db, &stmt).await?;
    Ok(rows
        .into_iter()
        .filter_map(|r| {
            let name = r.get("name").and_then(Value::as_str)?.to_owned();
            let domain = r
                .get("restrict_to_domain")
                .and_then(Value::as_str)
                .unwrap_or_default();
            (domain.is_empty() || domains.iter().any(|d| d == domain)).then_some(name)
        })
        .collect())
}

/// `get_perms_for(roles, perm_doctype)`: rows with permlevel 0, docstatus 0, and a role in `roles`.
async fn perms_for(
    ctx: &mut Ctx,
    perm_doctype: &str,
    roles: &[String],
) -> FrappeResult<Vec<karat_db::Row>> {
    if roles.is_empty() {
        return Ok(Vec::new());
    }
    let order = sql::default_order(ctx, perm_doctype).await?;
    let mut stmt = Query::select()
        .column(Asterisk)
        .from(sql::table(perm_doctype))
        .and_where(Expr::col("permlevel").eq(0))
        .and_where(Expr::col("docstatus").eq(0))
        .and_where(Expr::col("role").is_in(roles.iter().map(String::as_str)))
        .to_owned();
    sql::order_by(&mut stmt, order);
    Ok(karat_db::qb::select(&mut ctx.db, &stmt).await?)
}

/// `permissions.py:get_valid_perms()` without a doctype: Custom DocPerm, then DocPerm for DocTypes without Custom
/// DocPerm.
async fn valid_perms(ctx: &mut Ctx, roles: &[String]) -> FrappeResult<Vec<karat_db::Row>> {
    let perms = perms_for(ctx, "DocPerm", roles).await?;
    let mut custom = perms_for(ctx, "Custom DocPerm", roles).await?;
    let with_custom = sql::pluck(
        ctx,
        "SELECT DISTINCT `parent` FROM `tabCustom DocPerm` ORDER BY `creation` DESC",
        &[],
    )
    .await?;
    for p in perms {
        let parent = p.get("parent").and_then(Value::as_str).unwrap_or_default();
        if !with_custom.iter().any(|c| c == parent) {
            custom.push(p);
        }
    }
    Ok(custom)
}

fn truthy(v: Option<&Value>) -> bool {
    karat_core::meta::value_truthy(v)
}

/// `UserPermissions.build_permissions` (`utils/user.py:110-202`).
pub async fn build_permissions(
    ctx: &mut Ctx,
    user: &str,
    roles: &[String],
) -> FrappeResult<PermLists> {
    // build_doctype_map
    let domains = active_domains(ctx).await?;
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name`, `in_create`, `module`, `istable`, `issingle`, `read_only`, `restrict_to_domain` \
         FROM `tabDocType` ORDER BY `creation` DESC",
        &[],
    )
    .await?;
    let doctypes: Vec<DoctypeInfo> = rows
        .into_iter()
        .filter_map(|r| {
            let domain = r
                .get("restrict_to_domain")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if !domain.is_empty() && !domains.iter().any(|d| d == domain) {
                return None;
            }
            Some(DoctypeInfo {
                name: r.get("name").and_then(Value::as_str)?.to_owned(),
                in_create: truthy(r.get("in_create")),
                module: r.get("module").and_then(Value::as_str).map(str::to_owned),
                istable: truthy(r.get("istable")),
                issingle: truthy(r.get("issingle")),
                read_only: truthy(r.get("read_only")),
            })
        })
        .collect();

    // build_perm_map
    let ptypes = rights::doctype_ptype_map(ctx).await?;
    let mut perm_map: IndexMap<String, IndexMap<String, bool>> = IndexMap::new();
    for r in valid_perms(ctx, roles).await? {
        let dt = r
            .get("parent")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let keys: Vec<String> = rights::STD_RIGHTS
            .iter()
            .map(|s| (*s).to_owned())
            .chain(ptypes.get(&dt).cloned().unwrap_or_default())
            .collect();
        let entry = perm_map.entry(dt).or_default();
        for k in keys {
            if !entry.get(&k).copied().unwrap_or(false) {
                entry.insert(k.clone(), truthy(r.get(&k)));
            }
        }
    }

    let user_shared = sql::pluck(
        ctx,
        "SELECT DISTINCT `share_doctype` FROM `tabDocShare` WHERE `user` = ? OR `everyone` = 1",
        &[Value::from(user)],
    )
    .await?;
    let active_modules = active_modules(ctx, &domains).await?;

    let mut l = PermLists::default();
    let mut no_list_view_link: Vec<String> = Vec::new();
    for dtp in &doctypes {
        let dt = &dtp.name;
        let mut p = perm_map.get(dt).cloned().unwrap_or_default();
        let has = |p: &IndexMap<String, bool>, k: &str| p.get(k).copied().unwrap_or(false);
        if !has(&p, "read") && user_shared.contains(dt) {
            p.insert("read".into(), true);
        }
        if has(&p, "select") {
            l.can_select.push(dt.clone());
        }
        if !dtp.istable {
            if has(&p, "create") && !dtp.issingle {
                if dtp.in_create {
                    l.in_create.push(dt.clone());
                } else {
                    l.can_create.push(dt.clone());
                }
            } else if has(&p, "write") {
                l.can_write.push(dt.clone());
            } else if has(&p, "read") {
                if dtp.read_only {
                    l.all_read.push(dt.clone());
                    no_list_view_link.push(dt.clone());
                } else {
                    l.can_read.push(dt.clone());
                    let module = dtp.module.clone().unwrap_or_default();
                    if !l.permitted_modules.contains(&module) {
                        l.permitted_modules.push(module);
                    }
                }
            }
        }
        if has(&p, "submit") && karat_meta::get_meta(ctx, dt).await?.is_submittable() {
            l.can_submit.push(dt.clone());
        }
        if has(&p, "cancel") {
            l.can_cancel.push(dt.clone());
        }
        if has(&p, "delete") {
            l.can_delete.push(dt.clone());
        }
        if has(&p, "read") || has(&p, "write") || has(&p, "create") {
            if has(&p, "report") {
                l.can_get_report.push(dt.clone());
            }
            if has(&p, "import") {
                l.can_import.push(dt.clone());
            }
            if has(&p, "print") {
                l.can_print.push(dt.clone());
            }
            if has(&p, "email") {
                l.can_email.push(dt.clone());
            }
            if !dtp.istable {
                if user == "Administrator" || (!dtp.issingle && !dtp.read_only) {
                    l.can_search.push(dt.clone());
                }
                let module = dtp.module.clone().unwrap_or_default();
                if !l.allow_modules.contains(&module)
                    && (active_modules.is_empty() || active_modules.contains(&module))
                {
                    l.allow_modules.push(module);
                }
            }
            if has(&p, "export") {
                l.can_export.push(dt.clone());
            }
        }
    }

    let can_create = l.can_create.clone();
    let in_create = l.in_create.clone();
    l.can_write.extend(can_create);
    l.can_write.extend(in_create);
    let can_write = l.can_write.clone();
    l.can_read.extend(can_write);

    let shared = sql::pluck(
        ctx,
        "SELECT DISTINCT `share_doctype` FROM `tabDocShare` WHERE `user` = ? AND `read` = 1",
        &[Value::from(user)],
    )
    .await?;
    // list(set(can_read + shared))
    l.can_read = l
        .can_read
        .iter()
        .chain(shared.iter())
        .cloned()
        .collect::<IndexSet<_>>()
        .into_iter()
        .collect();
    let can_read = l.can_read.clone();
    l.all_read.extend(can_read);
    for dt in &no_list_view_link {
        if let Some(pos) = l.can_read.iter().position(|x| x == dt) {
            l.can_read.remove(pos);
        }
    }

    if roles.iter().any(|r| r == "System Manager") {
        let importable = sql::pluck(
            ctx,
            "SELECT `name` FROM `tabDocType` WHERE `allow_import` = 1 ORDER BY `creation` DESC",
            &[],
        )
        .await?;
        l.can_import.extend(importable);
        let custom = sql::pluck(
            ctx,
            "SELECT `doc_type` FROM `tabProperty Setter` WHERE `property` = 'allow_import' AND `value` = '1' \
             ORDER BY `creation` DESC",
            &[],
        )
        .await?;
        l.can_import.extend(custom);
    }
    Ok(l)
}
