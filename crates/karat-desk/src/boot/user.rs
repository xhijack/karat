//! `boot.user` (boot.md §2.6): `utils/user.py:UserPermissions.load_user` dan `build_permissions`,
//! `permissions.py:get_roles`/`get_valid_perms`, `share.py:get_shared_doctypes`, serta `user_info`
//! (`utils/__init__.py:add_user_info`).
//!
//! Ini isi boot, bukan penegakan permission: router dan `frappe.model.can_*` di Desk membaca list ini (J5, J6).
//! Upstream memakai `list(set(...))` sehingga urutan list tidak stabil antar proses; Karat memakai urutan
//! kemunculan pertama (difftest membandingkan sebagai himpunan, boot.md §5.4).

use super::defaults;
use super::query::{self, pluck};
use indexmap::{IndexMap, IndexSet};
use karat_core::{Ctx, FrappeResult, Value};
use serde_json::{Map, Value as Json};

/// `permissions.py:std_rights`.
const STD_RIGHTS: [&str; 14] = [
    "select", "read", "write", "create", "delete", "submit", "cancel", "amend", "print", "email",
    "report", "import", "export", "share",
];

/// `permissions.py:get_roles(user)`: Administrator memegang semua `tabRole` (urutan default `get_all`); user lain
/// `Has Role` tanpa role otomatis (`AUTOMATIC_ROLES`), lalu `All`, `Guest`, dan `Desk User` untuk System User.
pub async fn get_roles(ctx: &mut Ctx, user: &str) -> FrappeResult<Vec<String>> {
    if user == "Guest" || user.is_empty() {
        return Ok(vec!["Guest".into()]);
    }
    if user == "Administrator" {
        let order = query::default_order(ctx, "Role").await?;
        return pluck(
            ctx,
            &format!("SELECT `name` FROM `tabRole` ORDER BY {order}"),
            &[],
        )
        .await;
    }
    let mut roles = pluck(
        ctx,
        "SELECT `role` FROM `tabHas Role` WHERE `parenttype` = 'User' AND `parent` = ? \
         AND `role` NOT IN ('Guest', 'All', 'Desk User', 'Administrator')",
        &[Value::from(user)],
    )
    .await?;
    roles.push("All".into());
    roles.push("Guest".into());
    let user_type = pluck(
        ctx,
        "SELECT `user_type` FROM `tabUser` WHERE `name` = ?",
        &[Value::from(user)],
    )
    .await?;
    if user_type.first().map(String::as_str) == Some("System User") {
        roles.push("Desk User".into());
    }
    Ok(roles)
}

/// Satu baris `doctype_map` (`build_doctype_map`).
struct DoctypeInfo {
    name: String,
    in_create: bool,
    module: Option<String>,
    istable: bool,
    issingle: bool,
    read_only: bool,
}

/// 17 list `UserPermissions` (urutan key `load_user`).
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
    /// `(key, list(set(value)))` dalam urutan `load_user`.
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

/// `domain_settings.py:get_active_domains`: domain di `Has Domain` (parent `Domain Settings`) ditambah `""`.
pub async fn active_domains(ctx: &mut Ctx) -> FrappeResult<Vec<String>> {
    let order = query::default_order(ctx, "Has Domain").await?;
    let mut domains: Vec<String> = pluck(
        ctx,
        &format!(
            "SELECT DISTINCT `domain` FROM `tabHas Domain` WHERE `parent` = 'Domain Settings' ORDER BY {order}"
        ),
        &[],
    )
    .await?;
    domains.push(String::new());
    Ok(domains)
}

/// `domain_settings.py:get_active_modules`: Module Def tanpa `restrict_to_domain` atau dengan domain aktif.
async fn active_modules(ctx: &mut Ctx, domains: &[String]) -> FrappeResult<Vec<String>> {
    let order = query::default_order(ctx, "Module Def").await?;
    let rows = karat_db::sql(
        &mut ctx.db,
        &format!("SELECT `name`, `restrict_to_domain` FROM `tabModule Def` ORDER BY {order}"),
        &[],
    )
    .await?;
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

/// `permission_type.py:get_doctype_ptype_map`: hak kustom per DocType (urut `perm_type`).
pub async fn doctype_ptype_map(ctx: &mut Ctx) -> FrappeResult<IndexMap<String, Vec<String>>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `perm_type`, `doc_type` FROM `tabPermission Type` ORDER BY `perm_type` ASC",
        &[],
    )
    .await?;
    let mut map: IndexMap<String, Vec<String>> = IndexMap::new();
    for r in rows {
        let ptype = r
            .get("perm_type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let dt = r
            .get("doc_type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let entry = map.entry(dt.to_owned()).or_default();
        if !entry.iter().any(|p| p == ptype) {
            entry.push(ptype.to_owned());
        }
    }
    Ok(map)
}

/// `get_perms_for(roles, perm_doctype)`: baris permlevel 0, docstatus 0, role dalam `roles`.
async fn perms_for(
    ctx: &mut Ctx,
    perm_doctype: &str,
    roles: &[String],
) -> FrappeResult<Vec<karat_db::Row>> {
    if roles.is_empty() {
        return Ok(Vec::new());
    }
    let order = query::default_order(ctx, perm_doctype).await?;
    let placeholders = vec!["?"; roles.len()].join(", ");
    let sql = format!(
        "SELECT * FROM {} WHERE `permlevel` = 0 AND `docstatus` = 0 AND `role` IN ({placeholders}) ORDER BY {order}",
        karat_db::quote_ident(&karat_db::table_name(perm_doctype)),
    );
    let params: Vec<Value> = roles.iter().map(|r| Value::from(r.as_str())).collect();
    Ok(karat_db::sql(&mut ctx.db, &sql, &params).await?)
}

/// `permissions.py:get_valid_perms()` tanpa doctype: Custom DocPerm, lalu DocPerm untuk DocType tanpa Custom
/// DocPerm.
async fn valid_perms(ctx: &mut Ctx, roles: &[String]) -> FrappeResult<Vec<karat_db::Row>> {
    let perms = perms_for(ctx, "DocPerm", roles).await?;
    let mut custom = perms_for(ctx, "Custom DocPerm", roles).await?;
    let with_custom = pluck(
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
    let ptypes = doctype_ptype_map(ctx).await?;
    let mut perm_map: IndexMap<String, IndexMap<String, bool>> = IndexMap::new();
    for r in valid_perms(ctx, roles).await? {
        let dt = r
            .get("parent")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let rights: Vec<String> = STD_RIGHTS
            .iter()
            .map(|s| (*s).to_owned())
            .chain(ptypes.get(&dt).cloned().unwrap_or_default())
            .collect();
        let entry = perm_map.entry(dt).or_default();
        for k in rights {
            if !entry.get(&k).copied().unwrap_or(false) {
                entry.insert(k.clone(), truthy(r.get(&k)));
            }
        }
    }

    let user_shared = pluck(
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

    let shared = pluck(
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
        let importable = pluck(
            ctx,
            "SELECT `name` FROM `tabDocType` WHERE `allow_import` = 1 ORDER BY `creation` DESC",
            &[],
        )
        .await?;
        l.can_import.extend(importable);
        let custom = pluck(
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

/// `UserPermissions.load_user()` (+ `default_workspace` dan `onboarding_status`). `user_permissions` dan
/// `impersonated_by` ditambahkan `sessions.get` / hook `extend_bootinfo`.
pub async fn load_user(ctx: &mut Ctx, user: &str) -> FrappeResult<Map<String, Json>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `creation`, `desk_theme`, `code_editor_type`, `document_follow_notify`, `email`, \
         `email_signature`, `first_name`, `language`, `last_name`, `mute_sounds`, \
         `show_absolute_datetime_in_timeline`, `send_me_a_copy`, `send_read_receipt`, `user_type`, \
         `onboarding_status`, `default_workspace` FROM `tabUser` WHERE `name` = ?",
        &[Value::from(user)],
    )
    .await?;
    let Some(row) = rows.into_iter().next() else {
        // `d.get(...)` pada None: AttributeError di upstream.
        return Err(karat_core::FrappeError::new(
            karat_core::ExcType::AttributeError,
            "'NoneType' object has no attribute 'get'",
        ));
    };
    let mut d = query::row_json(&row);
    let roles = get_roles(ctx, user).await?;
    let perms = build_permissions(ctx, user, &roles).await?;

    if let Some(Json::String(ws)) = d.get("default_workspace").cloned()
        && !ws.is_empty()
    {
        let found = query::rows_json(
            ctx,
            "SELECT `name`, `public`, `title` FROM `tabWorkspace` WHERE `name` = ?",
            &[Value::from(ws.as_str())],
        )
        .await?;
        let value = found.into_iter().next().map_or(Json::Null, Json::Object);
        d.insert("default_workspace".into(), value);
    }
    d.insert("name".into(), Json::String(user.to_owned()));
    let onboarding = match d.get("onboarding_status") {
        // frappe.parse_json: string -> json.loads.
        Some(Json::String(s)) => serde_json::from_str::<Json>(s).map_err(|e| {
            karat_core::FrappeError::new(
                karat_core::ExcType::ValueError,
                format!("onboarding_status bukan JSON: {e}"),
            )
        })?,
        Some(other) => other.clone(),
        None => Json::Null,
    };
    d.insert("onboarding_status".into(), onboarding);
    d.insert(
        "roles".into(),
        Json::Array(roles.into_iter().map(Json::String).collect()),
    );
    d.insert(
        "defaults".into(),
        Json::Object(defaults::get_defaults(ctx, user).await?),
    );
    for (key, list) in perms.entries() {
        d.insert(
            key.into(),
            Json::Array(list.into_iter().map(Json::String).collect()),
        );
    }
    Ok(d)
}

/// `boot.get_user_info()` -> `utils/__init__.py:add_user_info(user, {})`.
pub async fn user_info(ctx: &mut Ctx, user: &str) -> FrappeResult<Map<String, Json>> {
    let rows = query::rows_json(
        ctx,
        "SELECT `full_name`, `user_image`, `name`, `email`, `time_zone` FROM `tabUser` WHERE `name` IN (?)",
        &[Value::from(user)],
    )
    .await?;
    let mut out = Map::new();
    for r in rows {
        let name = r.get("name").cloned().unwrap_or(Json::Null);
        let fullname = match r.get("full_name") {
            Some(v) if karat_core::pystr::truthy(v) => v.clone(),
            _ => name.clone(),
        };
        let mut info = Map::new();
        info.insert("fullname".into(), fullname);
        info.insert(
            "image".into(),
            r.get("user_image").cloned().unwrap_or(Json::Null),
        );
        info.insert("name".into(), name.clone());
        info.insert(
            "email".into(),
            r.get("email").cloned().unwrap_or(Json::Null),
        );
        info.insert(
            "time_zone".into(),
            r.get("time_zone").cloned().unwrap_or(Json::Null),
        );
        out.insert(query::json_text(&name), Json::Object(info));
    }
    Ok(out)
}

/// `user_permission.py:get_user_permissions(user)` untuk hook `send_user_permissions`: Administrator dan Guest
/// `{}` tanpa query.
pub async fn user_permissions(ctx: &mut Ctx, user: &str) -> FrappeResult<Json> {
    if user.is_empty() || user == "Administrator" || user == "Guest" {
        return Ok(Json::Object(Map::new()));
    }
    let n = pluck(
        ctx,
        "SELECT COUNT(*) FROM `tabUser Permission` WHERE `user` = ?",
        &[Value::from(user)],
    )
    .await?;
    if n.first().map(String::as_str) != Some("0") {
        // STUB S-BOOT-20: struktur get_user_permissions (apply_to_all_doctypes, hide_descendants, is_default).
        return Err(
            ctx.not_implemented("boot user.user_permissions untuk user dengan User Permission")
        );
    }
    Ok(Json::Object(Map::new()))
}
