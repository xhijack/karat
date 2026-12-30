//! `desk/query_report.py:get_filtered_data`: the rows and columns of a report result that the user may see.
//!
//! What it does (S13 item 3):
//! - columns with `mask` in the reference DocType are rewritten in every row;
//! - rows whose Link column points to a document outside the User Permissions are dropped, for every linked
//!   DocType;
//! - if a User Permission applies, a row only passes for a user with read permission without `if_owner`, for
//!   the user's own rows (`if_owner` + `report`), or for documents shared with the user.

use super::columns::{Column, Row, fieldname, key_error, text};
use indexmap::{IndexMap, IndexSet};
use karat_core::busy::{MANY_ROWS, Pace, in_place};
use karat_core::{Ctx, FrappeResult, Value};
use karat_db::query::dbutil;
use karat_db::query::py;
use karat_doc::pyval::truthy;
use karat_perm::user_perm::{self, UserPerms};
use serde_json::Value as Json;
use std::collections::{HashMap, HashSet};

/// `linked_doctypes`: target DocType → its Link column.
type Linked = IndexMap<String, String>;

/// `match_filters_per_doctype`: linked DocType → (DocType → permitted documents).
type MatchFilters = IndexMap<String, IndexMap<String, HashSet<String>>>;

/// `get_filtered_data(ref_doctype, columns, data, user)` for the session user.
pub async fn filtered(
    ctx: &mut Ctx,
    ref_doctype: &str,
    columns: &[Column],
    mut data: Vec<Row>,
) -> FrappeResult<Vec<Row>> {
    let user = ctx.user.clone();
    let many = data.len() >= MANY_ROWS;
    let linked = in_place(many, || linked_doctypes(columns, &data))?;
    let filters = match_filters(ctx, &linked, &user).await?;
    let shared: HashSet<String> =
        karat_perm::share::get_shared(ctx, ref_doctype, &user, &["read"], None, None)
            .await?
            .into_iter()
            .collect();
    let meta = karat_meta::get_meta(ctx, ref_doctype).await?;
    let perms = karat_perm::role::get_role_permissions(ctx, &meta, &user, false).await?;
    let if_owner = perms.if_owner().get("report").is_some_and(|v| *v != 0);
    for df in karat_perm::fields::masked_fields(ctx, &meta, None)
        .await?
        .iter()
    {
        let Some(name) = df.fieldname() else { continue };
        in_place(many, || {
            for row in &mut data {
                let val = row.get(name).unwrap_or(&Value::Null);
                let masked =
                    karat_perm::fields::mask_field_value(df.fieldtype(), df.options(), val);
                row.insert(name.to_owned(), masked);
            }
        });
    }
    if filters.is_empty() {
        return Ok(data);
    }
    let name_column = linked.get(ref_doctype);
    let mut check = Matcher {
        ref_doctype,
        user: &user,
        linked: &linked,
        filters: &filters,
        if_owner,
        unrestricted: None,
        existing: HashMap::new(),
    };
    let mut out = Vec::with_capacity(data.len());
    let mut pace = Pace::default();
    for row in data {
        // Its checks rarely wait for the DB.
        pace.step().await;
        let is_shared = name_column
            .and_then(|f| row.get(f))
            .is_some_and(|v| matches!(v, Value::Str(s) if shared.contains(s)));
        if is_shared || check.row(ctx, &row).await? {
            out.push(row);
        }
    }
    Ok(out)
}

/// `get_linked_doctypes(columns, data)`: the Link columns per target DocType, according to `columns` and the
/// contents of `data`.
fn linked_doctypes(columns: &[Column], data: &[Row]) -> FrappeResult<Linked> {
    let mut linked = Linked::new();
    for col in columns {
        if text(col, "fieldtype") != Some("Link")
            || col.get("ignore_user_permissions").is_some_and(py::truthy)
        {
            continue;
        }
        let options = col.get("options").ok_or_else(|| key_error("options"))?;
        let doctype = options
            .as_str()
            .map_or_else(|| py::str_of(options), str::to_owned);
        linked.insert(doctype, fieldname(col).to_owned());
    }
    let mut with_value: IndexSet<&str> = IndexSet::new();
    for row in data {
        // Rows whose length equals the number of columns that already have a value are not read.
        if row.len() == with_value.len() {
            continue;
        }
        for (k, v) in row {
            if truthy(v) {
                with_value.insert(k);
            }
        }
    }
    linked.retain(|_, field| with_value.contains(field.as_str()));
    Ok(linked)
}

/// `get_user_match_filters(doctypes, user)`: `build_match_conditions(dt, user, as_condition=False)` per DocType.
async fn match_filters(ctx: &mut Ctx, linked: &Linked, user: &str) -> FrappeResult<MatchFilters> {
    let up = user_perm::get_user_permissions(ctx, user).await?;
    let mut out = MatchFilters::new();
    if up.is_empty() {
        return Ok(out);
    }
    for doctype in linked.keys() {
        let meta = karat_meta::get_meta(ctx, doctype).await?;
        let targets = meta
            .link_fields()
            .into_iter()
            .filter(|df| !df.truthy("ignore_user_permissions"))
            .filter_map(|df| df.options().map(str::to_owned));
        let mut allowed = IndexMap::new();
        // The first Link is the DocType itself, through `name`.
        for target in std::iter::once(doctype.clone()).chain(targets) {
            let docs = allowed_docs(&up, &target, doctype);
            if !docs.is_empty() {
                allowed.insert(target, docs);
            }
        }
        if !allowed.is_empty() {
            out.insert(doctype.clone(), allowed);
        }
    }
    Ok(out)
}

/// The `target` documents permitted for Links in `doctype` (`applicable_for` empty or that DocType).
fn allowed_docs(up: &UserPerms, target: &str, doctype: &str) -> HashSet<String> {
    up.get(target)
        .iter()
        .filter(|e| match e.applicable_for.as_deref() {
            None | Some("") => true,
            Some(a) => a == doctype,
        })
        .filter_map(|e| e.doc.clone())
        .collect()
}

struct Matcher<'a> {
    ref_doctype: &'a str,
    user: &'a str,
    linked: &'a Linked,
    filters: &'a MatchFilters,
    if_owner: bool,
    /// `has_unrestricted_read_access` (`@request_cache`).
    unrestricted: Option<bool>,
    /// `frappe.db.exists` per (DocType, value).
    existing: HashMap<(String, String), bool>,
}

impl Matcher<'_> {
    /// `has_match(...)`: every DocType with a User Permission must match.
    async fn row(&mut self, ctx: &mut Ctx, row: &Row) -> FrappeResult<bool> {
        if row.is_empty() {
            return Ok(true);
        }
        for (doctype, allowed) in self.filters {
            let owner = doctype == self.ref_doctype && self.if_owner && self.is_owner(row)?;
            if !owner && !self.allowed(ctx, row, allowed).await? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// A Link column to User that holds the document owner.
    fn owner_column(&self) -> bool {
        self.linked.get("User").is_some_and(|f| f == "owner")
    }

    fn is_owner(&self, row: &Row) -> FrappeResult<bool> {
        let Some(field) = self.linked.get("User") else {
            return Ok(false);
        };
        let cell = row.get(field).ok_or_else(|| key_error(field))?;
        Ok(self.owner_column() && matches!(cell, Value::Str(s) if s == self.user))
    }

    /// One `match_filters`: no Link cell points to a document outside the list, and the reference DocType may
    /// be read without `if_owner`.
    async fn allowed(
        &mut self,
        ctx: &mut Ctx,
        row: &Row,
        allowed: &IndexMap<String, HashSet<String>>,
    ) -> FrappeResult<bool> {
        let mut unrestricted = true;
        for (doctype, field) in self.linked {
            if doctype == "User" && self.owner_column() {
                continue;
            }
            if let Some(docs) = allowed.get(doctype) {
                let cell = row.get(field).unwrap_or(&Value::Null);
                let listed = matches!(cell, Value::Str(s) if docs.contains(s));
                if !listed && self.exists(ctx, doctype, cell).await? {
                    return Ok(false);
                }
            }
            unrestricted = self.unrestricted(ctx).await?;
        }
        Ok(unrestricted)
    }

    /// `has_unrestricted_read_access(ref_doctype, user)`: a DocPerm or Custom DocPerm of permlevel 0 with `read` and
    /// without `if_owner` for one of the user's roles.
    async fn unrestricted(&mut self, ctx: &mut Ctx) -> FrappeResult<bool> {
        if let Some(v) = self.unrestricted {
            return Ok(v);
        }
        let roles = karat_perm::roles::get_roles(ctx, self.user).await?;
        let mut found = false;
        for sql in [
            "SELECT DISTINCT `role` FROM `tabDocPerm` WHERE `parent` = ? AND `permlevel` = 0 AND `read` = 1 \
             AND `if_owner` = 0",
            "SELECT DISTINCT `role` FROM `tabCustom DocPerm` WHERE `parent` = ? AND `permlevel` = 0 AND `read` = 1 \
             AND `if_owner` = 0",
        ] {
            let rows = karat_db::sql(&mut ctx.db, sql, &[Value::from(self.ref_doctype)]).await?;
            found |= rows
                .iter()
                .filter_map(|r| r.get("role").and_then(Value::as_str))
                .any(|r| roles.iter().any(|x| x == r));
        }
        self.unrestricted = Some(found);
        Ok(found)
    }

    /// `frappe.db.exists(doctype, cell)`.
    async fn exists(&mut self, ctx: &mut Ctx, doctype: &str, cell: &Value) -> FrappeResult<bool> {
        let cell = cell.to_json();
        let key = (doctype.to_owned(), cell.to_string());
        if let Some(v) = self.existing.get(&key) {
            return Ok(*v);
        }
        let found = exists(ctx, doctype, &cell).await?;
        self.existing.insert(key, found);
        Ok(found)
    }
}

/// `frappe.db.exists`; a NULL cell is sent as `dn=None`.
async fn exists(ctx: &mut Ctx, doctype: &str, name: &Json) -> FrappeResult<bool> {
    let mut log = Vec::new();
    let found = {
        let mut env = karat_meta::query_env::CtxEnv::new(ctx);
        dbutil::exists(
            &mut env,
            &Json::String(doctype.to_owned()),
            Some(name).filter(|n| !n.is_null()),
            false,
            &mut log,
        )
        .await
    };
    ctx.debug_log.extend(log);
    Ok(match found? {
        Some(dbutil::OneValue::Scalar(v)) => truthy(&v),
        Some(_) => true,
        None => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use karat_sdk::report::ReportColumn;
    use serde_json::json;

    fn column(j: Json) -> Column {
        match j {
            Json::Object(m) => {
                super::super::columns::column_as_dict(ReportColumn::Dict(m.into_iter().collect()))
                    .unwrap_or_default()
            }
            _ => Column::new(),
        }
    }

    fn row(cells: &[(&str, &str)]) -> Row {
        cells
            .iter()
            .map(|(k, v)| ((*k).to_owned(), Value::from(*v)))
            .collect()
    }

    #[test]
    fn doctypes_linked_from_report() {
        let cols = [
            column(json!({"fieldname": "b", "fieldtype": "Link", "options": "X"})),
            column(json!({"fieldname": "c", "fieldtype": "Link", "options": "Y"})),
            column(
                json!({"fieldname": "d", "fieldtype": "Link", "options": "Z", "ignore_user_permissions": 1}),
            ),
            column(json!({"fieldname": "e", "fieldtype": "Data"})),
        ];
        let data = [
            row(&[("b", "1"), ("c", "3"), ("d", "4"), ("e", "5")]),
            row(&[("b", "2")]),
        ];
        let linked = linked_doctypes(&cols, &data).unwrap_or_default();
        assert_eq!(
            linked.into_iter().collect::<Vec<_>>(),
            [
                ("X".to_owned(), "b".to_owned()),
                ("Y".to_owned(), "c".to_owned())
            ]
        );
        let e = linked_doctypes(
            &[column(json!({"fieldname": "a", "fieldtype": "Link"}))],
            &[],
        )
        .err();
        assert_eq!(
            e.map(|e| e.exception_line()).as_deref(),
            Some("KeyError: 'options'")
        );
    }
}
