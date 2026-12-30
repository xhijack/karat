//! Permissions from roles (FR-PERM-1, FR-PERM-2 `if_owner`; docs/m2/perm.md 2.3): `permissions.py:
//! get_role_permissions`, `allow_everything`, and `frappe/__init__.py:only_has_select_perm`.

use crate::{ADMINISTRATOR, cache, rights, roles};
use indexmap::IndexMap;
use karat_core::meta::value_cint;
use karat_core::{Ctx, DocMeta, FrappeResult, MetaRow};
use serde_json::{Map, Value as Json};
use std::sync::Arc;

/// Result of `get_role_permissions`. JSON key order: `if_owner`, `has_if_owner_enabled`, then the rights in
/// `get_rights` order. Administrator (`allow_everything`) only has rights (without `if_owner`/`has_if_owner_enabled`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RolePerms {
    /// `None` for `allow_everything` (Administrator).
    pub if_owner: Option<IndexMap<String, i64>>,
    pub has_if_owner_enabled: bool,
    /// Right -> 0/1 in `get_rights(doctype)` order.
    pub rights: IndexMap<String, i64>,
}

impl RolePerms {
    /// `permissions.get(ptype)` as an int (missing key = 0).
    pub fn get(&self, ptype: &str) -> i64 {
        self.rights.get(ptype).copied().unwrap_or(0)
    }

    /// `bool(permissions.get(ptype))`.
    pub fn has(&self, ptype: &str) -> bool {
        self.get(ptype) != 0
    }

    /// `allow_everything` (Administrator).
    pub fn is_allow_everything(&self) -> bool {
        self.if_owner.is_none()
    }

    /// `role_permissions.get("if_owner")` (empty for Administrator).
    pub fn if_owner(&self) -> IndexMap<String, i64> {
        self.if_owner.clone().unwrap_or_default()
    }

    /// Python dict form (`docinfo.permissions`, `frappe.client.get_doc_permissions`).
    pub fn to_json(&self) -> Map<String, Json> {
        let mut out = Map::new();
        if let Some(if_owner) = &self.if_owner {
            out.insert(
                "if_owner".into(),
                Json::Object(
                    if_owner
                        .iter()
                        .map(|(k, v)| (k.clone(), Json::from(*v)))
                        .collect(),
                ),
            );
            out.insert(
                "has_if_owner_enabled".into(),
                Json::Bool(self.has_if_owner_enabled),
            );
        }
        for (k, v) in &self.rights {
            out.insert(k.clone(), Json::from(*v));
        }
        out
    }
}

/// `permissions.py:allow_everything(doctype)`: `{ptype: 1 for ptype in get_rights(doctype)}`.
pub async fn allow_everything(ctx: &mut Ctx, doctype: &str) -> FrappeResult<RolePerms> {
    let rights = rights::get_rights(ctx, doctype).await?;
    Ok(RolePerms {
        if_owner: None,
        has_if_owner_enabled: false,
        rights: rights.into_iter().map(|r| (r, 1)).collect(),
    })
}

/// Pure part of `get_role_permissions` for users other than Administrator: `permissions` = `meta.permissions`
/// (after Custom DocPerm), `roles` = `frappe.get_roles(user)`, `rights` = `get_rights(doctype)`.
///
/// Rows that apply: a role of the user and `cint(permlevel) == 0`. For each right: value = some row grants it. When
/// there is an `if_owner` row and only `if_owner` rows grant the right (except `create`): `if_owner[ptype] = is_owner`,
/// then the right is 1 for `select`/`read` (so that the list can still be opened and is then filtered by owner) and 0
/// for the others.
pub fn compute_role_permissions(
    permissions: &[MetaRow],
    roles: &[String],
    rights: &[String],
    is_owner: bool,
) -> RolePerms {
    let applicable: Vec<&MetaRow> = permissions
        .iter()
        .filter(|p| {
            p.get_str("role")
                .is_some_and(|r| roles.iter().any(|x| x == r))
                && value_cint(p.get("permlevel")) == 0
        })
        .collect();
    let has_if_owner_enabled = applicable.iter().any(|p| p.truthy("if_owner"));
    let mut if_owner = IndexMap::new();
    let mut out = IndexMap::new();
    for ptype in rights {
        let pvalue = applicable.iter().any(|p| p.truthy(ptype));
        let mut value = i64::from(pvalue);
        let without_if_owner = applicable
            .iter()
            .any(|p| p.truthy(ptype) && !p.truthy("if_owner"));
        if pvalue && has_if_owner_enabled && !without_if_owner && ptype != "create" {
            if_owner.insert(ptype.clone(), i64::from(is_owner));
            value = i64::from(ptype == "select" || ptype == "read");
        }
        out.insert(ptype.clone(), value);
    }
    RolePerms {
        if_owner: Some(if_owner),
        has_if_owner_enabled,
        rights: out,
    }
}

/// `permissions.py:get_role_permissions(meta, user, is_owner)`. Administrator: `allow_everything`. Cached per
/// request with the key `(doctype, user, bool(is_owner))` (`frappe.local.role_permissions`).
pub async fn get_role_permissions(
    ctx: &mut Ctx,
    meta: &DocMeta,
    user: &str,
    is_owner: bool,
) -> FrappeResult<Arc<RolePerms>> {
    if user == ADMINISTRATOR {
        return Ok(Arc::new(allow_everything(ctx, &meta.name).await?));
    }
    let key = (meta.name.clone(), user.to_owned(), is_owner);
    if let Some(p) = cache::read(ctx, |c| c.role_perms.get(&key).cloned()) {
        return Ok(p);
    }
    let roles = roles::get_roles(ctx, user).await?;
    let rights = rights::get_rights(ctx, &meta.name).await?;
    let perms = Arc::new(compute_role_permissions(
        &meta.permissions,
        &roles,
        &rights,
        is_owner,
    ));
    let value = perms.clone();
    cache::write(ctx, |c| {
        c.role_perms.insert(key, value);
    });
    Ok(perms)
}

/// `get_role_permissions` with a DocType name (the meta is loaded).
pub async fn get_role_permissions_for(
    ctx: &mut Ctx,
    doctype: &str,
    user: &str,
    is_owner: bool,
) -> FrappeResult<Arc<RolePerms>> {
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    get_role_permissions(ctx, &meta, user, is_owner).await
}

/// `frappe.only_has_select_perm(doctype, user)`: `select` without `read` from roles (permlevel 0).
pub async fn only_has_select_perm(ctx: &mut Ctx, doctype: &str, user: &str) -> FrappeResult<bool> {
    let perms = get_role_permissions_for(ctx, doctype, user, false).await?;
    Ok(perms.has("select") && !perms.has("read"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use karat_core::Value;

    fn perm(role: &str, permlevel: i64, if_owner: i64, rights: &[&str]) -> MetaRow {
        let mut v = IndexMap::new();
        v.insert("role".to_owned(), Value::from(role));
        v.insert("permlevel".to_owned(), Value::Int(permlevel));
        v.insert("if_owner".to_owned(), Value::Int(if_owner));
        for r in rights::STD_RIGHTS {
            v.insert(r.to_owned(), Value::Int(i64::from(rights.contains(&r))));
        }
        MetaRow::new("DocPerm", v)
    }

    fn std() -> Vec<String> {
        rights::STD_RIGHTS.iter().map(|s| (*s).to_owned()).collect()
    }

    fn kt_user() -> Vec<String> {
        vec![
            "KT User".into(),
            "All".into(),
            "Guest".into(),
            "Desk User".into(),
        ]
    }

    /// perm.md 2.3 [K]: KT User only has permlevel 0 `if_owner` rows with read/write/create/delete/report.
    #[test]
    fn only_if_owner() {
        let perms = vec![perm(
            "KT User",
            0,
            1,
            &["read", "write", "create", "delete", "report"],
        )];
        let p = compute_role_permissions(&perms, &kt_user(), &std(), false);
        let j = serde_json::to_string(&Json::Object(p.to_json())).unwrap();
        assert_eq!(
            j,
            r#"{"if_owner":{"read":0,"write":0,"delete":0,"report":0},"has_if_owner_enabled":true,"select":0,"read":1,"write":0,"create":1,"delete":0,"submit":0,"cancel":0,"amend":0,"print":0,"email":0,"report":0,"import":0,"export":0,"share":0}"#
        );
        let p = compute_role_permissions(&perms, &kt_user(), &std(), true);
        assert_eq!(
            p.if_owner(),
            [("read", 1), ("write", 1), ("delete", 1), ("report", 1)]
                .into_iter()
                .map(|(k, v)| (k.to_owned(), v))
                .collect::<IndexMap<String, i64>>()
        );
        assert_eq!(p.get("write"), 0);
        assert_eq!(p.get("read"), 1);
    }

    /// perm.md 2.3 [K]: read without `if_owner`, write/delete with `if_owner`.
    #[test]
    fn mixed_if_owner() {
        let perms = vec![
            perm("KT User", 0, 0, &["read", "report", "create"]),
            perm("KT User", 0, 1, &["write", "delete"]),
        ];
        let p = compute_role_permissions(&perms, &kt_user(), &std(), false);
        let j = serde_json::to_string(&Json::Object(p.to_json())).unwrap();
        assert!(j.starts_with(
            r#"{"if_owner":{"write":0,"delete":0},"has_if_owner_enabled":true,"select":0,"read":1,"write":0,"create":1,"delete":0"#
        ));
    }

    /// Rows with permlevel 1 and of other roles do not count; permlevel NULL = 0 (`cint`).
    #[test]
    fn only_permlevel_zero_and_own_roles() {
        let mut null_level = perm("KT User", 0, 0, &["email"]);
        null_level.set("permlevel", Value::Null);
        let perms = vec![
            perm("KT User", 1, 0, &["read", "write"]),
            perm("System Manager", 0, 0, &["delete"]),
            perm("KT User", 0, 0, &["select"]),
            null_level,
        ];
        let p = compute_role_permissions(&perms, &kt_user(), &std(), false);
        assert!(p.has("select"));
        assert!(!p.has("read"));
        assert!(!p.has("delete"));
        assert!(p.has("email"));
        assert!(!p.has_if_owner_enabled);
        assert!(p.if_owner().is_empty());
    }

    #[test]
    fn allow_everything_without_if_owner_key() {
        let p = RolePerms {
            if_owner: None,
            has_if_owner_enabled: false,
            rights: [("read".to_owned(), 1), ("impersonate".to_owned(), 1)]
                .into_iter()
                .collect(),
        };
        assert_eq!(
            serde_json::to_string(&Json::Object(p.to_json())).unwrap(),
            r#"{"read":1,"impersonate":1}"#
        );
        assert!(p.is_allow_everything());
    }
}
