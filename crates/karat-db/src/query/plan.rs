//! Permission answers for the query engine as pure data (FR-PERM-5, M2-D6, docs/m2/perm.md 7.3).
//!
//! `karat-db` must not depend on `karat-perm` (crate cycle), so the query engine does not compute permissions
//! itself. It asks through [`crate::query::QueryPermission`] (implemented by `karat-perm`) and receives the types
//! in this module. The division of work follows `database/query.py:Engine`:
//!
//! | Engine question | Upstream | Answer |
//! | --- | --- | --- |
//! | start of `get_query` | `parent_doctype` (only if `frappe.is_table`), `check_select_permission`, `permission_doctype` | [`PermPlan`] |
//! | fields/filters per table | `get_permission_type`, `_get_cached_permitted_fields`, `_get_filterable_fields`, `get_permlevel_access`, `has_permission` of the link target, `get_masked_fields` | [`DocPlan`] |
//! | end of `get_query` and the `ON` of a link join | `get_permission_conditions(doctype, table)` | [`CondPlan`] |
//!
//! The error texts stay in the query engine (`_raise_permission_error`:
//! `Insufficient Permission for <strong>X</strong>`, title `Permission Error`;
//! `You do not have permission to access field: ...`), so that the error order is the same as upstream: the select
//! check first, then fields, filters, ORDER BY/GROUP BY, then conditions. Errors that are not permission answers (DB,
//! D-4 for hooks that are not ported yet, S-PERM-01/02) come as `Err`.
//!
//! These types were locked in stage M2 S1 so that S5 (the consumer, `engine.rs`) and S8 (the producer, `karat-perm`)
//! could work in parallel; changes go through the orchestrator (docs/m2/interfaces.md).

use sea_query::Condition;

/// `Engine.get_permission_type`: `"select"` if the user only has select (`frappe.only_has_select_perm`),
/// otherwise `"read"`. For a child with a parent: the parent's type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlanType {
    Select,
    Read,
}

impl PlanType {
    /// Upstream name of the `permission_type`.
    pub fn as_str(self) -> &'static str {
        match self {
            PlanType::Select => "select",
            PlanType::Read => "read",
        }
    }
}

/// Field whose value is masked in query results (`Meta.get_masked_fields`, `model/utils/mask.py:mask_field_value`
/// needs `fieldtype` and `options`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaskedField {
    pub fieldname: String,
    pub fieldtype: String,
    pub options: Option<String>,
}

/// Input of [`crate::query::QueryPermission::plan`]: the `Engine.get_query` arguments that concern permissions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlanRequest<'a> {
    pub doctype: &'a str,
    /// The raw `parent_doctype` argument; the maker of the plan applies `frappe.is_table(doctype)`.
    pub parent_doctype: Option<&'a str>,
    /// `reference_doctype` (User Permission `applicable_for` for the `name` field, link search).
    pub reference_doctype: Option<&'a str>,
    /// The `ignore_user_permissions` argument (before `flags.ignore_user_permissions_for_doctype`).
    pub ignore_user_permissions: bool,
}

/// Table that the permission conditions are applied to (`Engine.add_permission_conditions`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermTable {
    /// `permission_doctype == doctype`: conditions on the main table.
    Own,
    /// Child with a parent that is not Single: `INNER JOIN tab<parent> ON tab<child>.parent = tab<parent>.name`,
    /// conditions on the parent table.
    JoinParent,
    /// Child with a Single parent: no join and no conditions (`has_permission` already checked).
    SingleParent,
}

/// Plan for the main table, computed once at the start of `Engine.get_query` when permissions are applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermPlan {
    /// `Engine.user` (`user or frappe.session.user`).
    pub user: String,
    pub doctype: String,
    /// `parent_doctype if parent_doctype and frappe.is_table(doctype) else None`.
    pub parent_doctype: Option<String>,
    /// `frappe.has_permission(doctype, "select", user, parent_doctype)`. False: the engine raises `Insufficient
    /// Permission for <strong>doctype</strong>` (403, title `Permission Error`) before the fields are processed.
    pub has_select: bool,
    /// `parent_doctype or doctype`.
    pub permission_doctype: String,
    pub permission_table: PermTable,
    /// `get_permission_type(doctype)` without a parent (used by `apply_field_permissions` for the main table).
    pub ptype: PlanType,
    /// Effective: the argument or `frappe.flags.ignore_user_permissions_for_doctype == doctype`.
    pub ignore_user_permissions: bool,
    pub reference_doctype: Option<String>,
}

/// Input of [`crate::query::QueryPermission::doc_plan`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocPlanRequest<'a> {
    pub doctype: &'a str,
    /// Parent for a child table (the parent's permissions are used); None for a main table that is not a child and for
    /// a link target.
    pub parenttype: Option<&'a str>,
    /// Permission type used to compute the fields. None = `get_permission_type(doctype, parenttype)`. Set explicitly
    /// for upstream cases that use another type (e.g. `apply_field_permissions` of the main table uses
    /// [`PermPlan::ptype`] with `parenttype = parent_doctype`).
    pub ptype: Option<PlanType>,
}

/// Permission answer per `(doctype, parenttype, ptype)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocPlan {
    pub doctype: String,
    pub parenttype: Option<String>,
    /// Type used to compute the content of this plan.
    pub ptype: PlanType,
    /// `meta.get_permissions(parenttype)` is not empty. False: the field check is skipped
    /// (`_check_field_permission`), every field passes.
    pub has_permissions: bool,
    /// `get_permitted_fields(doctype, parenttype, ptype, ignore_virtual=True, user)` in upstream order (a list,
    /// can contain `name` twice for select). The expansion of `*` uses this order (DEV-14, M2-D11).
    pub permitted: Vec<String>,
    /// `Engine._get_filterable_fields(doctype, parenttype, ptype)`: fields allowed in filters, ORDER BY, GROUP BY
    /// (select: all permlevel 0 fields + default + optional, empty for a child; read: `permitted`; User +
    /// `user_type`).
    pub filterable: Vec<String>,
    /// `meta.get_permlevel_access(ptype, parenttype, user)` (NULL is kept as `None`).
    pub permlevel_access: Vec<Option<i64>>,
    /// `has_permission(doctype, "select") or has_permission(doctype, "read")` without a parent (link join target).
    pub readable: bool,
    /// `meta.get_masked_fields(parenttype)` for the **session user** (Administrator: empty).
    pub masked: Vec<MaskedField>,
}

impl DocPlan {
    /// `fieldname in permitted_fields`.
    pub fn is_permitted(&self, fieldname: &str) -> bool {
        self.permitted.iter().any(|f| f == fieldname)
    }

    /// `fieldname in filterable_fields`.
    pub fn is_filterable(&self, fieldname: &str) -> bool {
        self.filterable.iter().any(|f| f == fieldname)
    }

    /// `permlevel in permlevel_access`.
    pub fn has_permlevel(&self, permlevel: Option<i64>) -> bool {
        self.permlevel_access.contains(&permlevel)
    }

    /// `fieldname` is in the session user's `meta.get_masked_fields(parenttype)` (K-M5-6, DEV-45).
    pub fn is_masked(&self, fieldname: &str) -> bool {
        self.masked.iter().any(|m| m.fieldname == fieldname)
    }
}

/// Input of [`crate::query::QueryPermission::conditions`] (`Engine.get_permission_conditions(doctype, table)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CondRequest<'a> {
    /// DocType whose permissions are applied (`permission_doctype`, or a link target).
    pub doctype: &'a str,
    /// Table name or alias in the SQL where the condition columns are (`tabKT Simple`, `tab_User_1`).
    pub table: &'a str,
    /// Aliased table (link join): hook conditions are wrapped in `table.name IN (SELECT name FROM tab<doctype> WHERE
    /// ...)` (`get_permission_query_conditions`).
    pub aliased: bool,
    pub reference_doctype: Option<&'a str>,
    pub ignore_user_permissions: bool,
    /// Other tables in the query (`get_queried_tables` without the main table). Upstream passes them to the Server
    /// Script Permission Query; Karat answers that script with a 403 (DEV-62), so nothing uses them yet.
    pub other_tables: &'a [String],
}

/// Result of `get_permission_conditions`.
#[derive(Debug, Clone, PartialEq)]
pub enum CondPlan {
    /// No extra conditions: all documents are visible by role.
    Unrestricted,
    /// Added as one condition in parentheses, `AND` with the existing WHERE (main table) or into the `ON` of a link
    /// join.
    Restricted(PermCond),
    /// No read/select role and no shared documents: the engine raises `Insufficient Permission for
    /// <strong>doctype</strong>` (`_raise_permission_error(doctype)`).
    Denied,
}

/// Permission condition. Columns are written relative to `table` (a table name or alias); the query engine decides on
/// the column namespace (only if the query has a join, pypika's rule).
#[derive(Debug, Clone, PartialEq)]
pub enum PermCond {
    /// `Criterion.all(...)`.
    All(Vec<PermCond>),
    /// `a | b`.
    Any(Vec<PermCond>),
    /// `table.owner == user` (`requires_owner_constraint`).
    OwnerEq { table: String, user: String },
    /// User Permission of one field: strict `table.column IN (docs)`; non-strict `IFNULL(table.column, '') = '' OR
    /// table.column IN (docs)`.
    UserPerm {
        table: String,
        column: String,
        docs: Vec<String>,
        strict: bool,
    },
    /// `table.name IN (names)` (shared documents).
    NameIn { table: String, names: Vec<String> },
    /// `table.name IN (SELECT name FROM tab<doctype> WHERE <cond>)` (hook conditions for an aliased table).
    NameInSelect {
        table: String,
        doctype: String,
        cond: Box<PermCond>,
    },
    /// Conditions of a `permission_query_conditions` hook ported to Rust (D-6: sea-query, bind values).
    Expr(Condition),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_type_upstream_names() {
        assert_eq!(PlanType::Select.as_str(), "select");
        assert_eq!(PlanType::Read.as_str(), "read");
    }

    #[test]
    fn doc_plan_membership() {
        let p = DocPlan {
            doctype: "KT Simple".into(),
            parenttype: None,
            ptype: PlanType::Read,
            has_permissions: true,
            permitted: vec!["name".into(), "title".into()],
            filterable: vec!["name".into()],
            permlevel_access: vec![Some(0), None],
            readable: true,
            masked: Vec::new(),
        };
        assert!(p.is_permitted("title"));
        assert!(!p.is_filterable("title"));
        assert!(p.has_permlevel(None));
        assert!(!p.has_permlevel(Some(1)));
    }
}
