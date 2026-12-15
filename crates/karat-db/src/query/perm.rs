//! Bagian permission mesin query yang dihitung dari meta saja.
//!
//! Upstream (`database/query.py`): `_check_field_permission`, `_get_filterable_fields`, dan
//! `frappe/model/__init__.py:get_permitted_fields` (`Meta.get_permitted_fieldnames`, `Meta.get_permlevel_access`).
//! Jawaban permission datang sebagai [`DocPlan`] dari [`super::QueryPermission`] (M2-D6); modul ini memeriksa
//! field terhadap plan itu dengan teks error upstream.
//!
//! [`administrator_doc_plan`] adalah rencana Administrator yang dihitung dari meta saja, untuk uji mesin query
//! (`testenv.rs`, `tests/query_db.rs`) tanpa `karat-perm`: `get_role_permissions` memberi semua hak
//! (`allow_everything`), `get_roles` semua Role, dan `get_user_permissions` kosong, sehingga yang tersisa hanya
//! penyaringan field menurut permlevel DocPerm (setiap role yang disebut DocPerm dianggap ada di `tabRole`).
//! Jalur request memakai `karat_perm::PermEnv` (M2 S9), termasuk untuk Administrator.

use super::ast::{Criterion, TableRef, Term};
use super::plan::{DocPlan, PermCond, PlanType};
use super::{DEFAULT_FIELDS, MODEL_CORE_DOCTYPES, OPTIONAL_FIELDS, QueryError, QueryResult, bold};
use karat_core::meta::permlevel_of;
use karat_core::meta::{
    CHILD_TABLE_FIELDS, META_DEFAULT_FIELDS, is_no_value_fieldtype, is_table_fieldtype,
};
use karat_core::{DocMeta, ExcType, MetaRow};

/// `get_fieldnames_with_value(with_field_meta=True, with_virtual_fields=False)`.
fn value_fields(meta: &DocMeta) -> impl Iterator<Item = &MetaRow> {
    meta.fields
        .iter()
        .filter(|df| !is_no_value_fieldtype(df.fieldtype()) && !df.truthy("is_virtual"))
}

/// `meta.get_permlevel_access("read", parenttype)` untuk Administrator: permlevel DocPerm yang memberi `read`
/// (`perms` = `meta.get_permissions(parenttype)`: DocPerm parent untuk child table).
fn permlevel_access(perms: &[MetaRow]) -> Vec<i64> {
    let mut out: Vec<i64> = Vec::new();
    for perm in perms {
        if perm.truthy("read") {
            let level = perm.get_int("permlevel");
            if !out.contains(&level) {
                out.push(level);
            }
        }
    }
    out
}

/// `meta.get_permitted_fieldnames(parenttype, permission_type="read", with_virtual_fields=False)` untuk
/// Administrator.
fn permitted_fieldnames(meta: &DocMeta, parent: Option<&DocMeta>, access: &[i64]) -> Vec<String> {
    if meta.istable() && parent.is_none() {
        // `self.istable and not parenttype`.
        return Vec::new();
    }
    if meta.permissions_for(parent).is_empty() {
        return value_fields(meta)
            .filter_map(|df| df.fieldname().map(str::to_owned))
            .collect();
    }
    // `0 not in permlevel_access`: cek dokumen yang di-share tidak relevan untuk Administrator.
    value_fields(meta)
        .filter(|df| access.contains(&df.get_int("permlevel")))
        .filter_map(|df| df.fieldname().map(str::to_owned))
        .collect()
}

/// `frappe.model.get_permitted_fields(doctype, user="Administrator", permission_type="read",
/// ignore_virtual=True)`: dipakai `reportview` untuk `fields="*"` dan oleh mesin query.
pub fn permitted_fields(meta: &DocMeta, doctype: &str) -> Vec<String> {
    permitted_fields_for(meta, doctype, None)
}

/// [`permitted_fields`] dengan `parenttype` (child table memakai DocPerm parent, ditambah
/// `child_table_fields`).
fn permitted_fields_for(meta: &DocMeta, doctype: &str, parent: Option<&DocMeta>) -> Vec<String> {
    let valid_columns = meta.valid_columns();
    if MODEL_CORE_DOCTYPES.contains(&doctype) && doctype != "User" {
        return valid_columns;
    }
    if valid_columns
        .iter()
        .all(|c| DEFAULT_FIELDS.contains(&c.as_str()))
    {
        return valid_columns;
    }
    let access = permlevel_access(meta.permissions_for(parent));
    let permitted = permitted_fieldnames(meta, parent, &access);
    let mut result: Vec<String> = META_DEFAULT_FIELDS
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    result.extend(
        OPTIONAL_FIELDS
            .iter()
            .filter(|f| valid_columns.iter().any(|c| c == *f))
            .map(|f| (*f).to_owned()),
    );
    if permitted.is_empty() {
        return result;
    }
    if meta.istable() {
        result.extend(CHILD_TABLE_FIELDS.iter().map(|s| (*s).to_owned()));
    }
    result.extend(permitted);
    result
}

/// [`DocPlan`] Administrator untuk `doctype` (rencana uji dari meta): `ptype` read, field yang diizinkan =
/// [`permitted_fields`], filterable = permitted (+ `user_type` untuk User, `_get_filterable_fields`), permlevel
/// DocPerm ber-`read`, tanpa mask.
pub fn administrator_doc_plan(meta: &DocMeta, doctype: &str) -> DocPlan {
    administrator_doc_plan_for(meta, doctype, None)
}

/// [`administrator_doc_plan`] untuk child table dengan `parenttype` (`parent` = meta parent): DocPerm parent.
pub fn administrator_doc_plan_for(
    meta: &DocMeta,
    doctype: &str,
    parent: Option<&DocMeta>,
) -> DocPlan {
    let parent = parent.filter(|_| meta.istable());
    let permitted = permitted_fields_for(meta, doctype, parent);
    let mut filterable = permitted.clone();
    if doctype == "User" && !filterable.iter().any(|f| f == "user_type") {
        filterable.push("user_type".into());
    }
    let perms = meta.permissions_for(parent);
    DocPlan {
        doctype: doctype.to_owned(),
        parenttype: parent.map(|p| p.name.clone()),
        ptype: PlanType::Read,
        has_permissions: !perms.is_empty(),
        permitted,
        filterable,
        permlevel_access: permlevel_access(perms).into_iter().map(Some).collect(),
        readable: true,
        masked: Vec::new(),
    }
}

/// `Engine._check_field_permission(doctype, fieldname, parent_doctype, for_filtering)` terhadap jawaban
/// `doc_plan(doctype, parent_doctype)`: `for_filtering` memakai `filterable`, selain itu `permitted`.
///
/// K-M5-6 (DEV-45 diperluas, R0A-2): untuk `for_filtering` (filter, `or_filters`, ORDER BY, GROUP BY), field
/// ber-mask bagi session user (`DocPlan::masked`, `Meta.get_masked_fields`) diperlakukan seperti field permlevel tak
/// terbaca: [`no_field_permission`]. Upstream hanya menolak field di luar `_get_filterable_fields`, sehingga
/// `masked_note like '0812%'` atau ORDER BY atas field ber-mask memulihkan nilai yang dimasker di hasil
/// (`frappe/model/utils/mask.py`). Select tidak ditolak: nilainya dimasker [`super::exec`] (DEV-45).
pub(crate) fn check_field(
    meta: &DocMeta,
    doctype: &str,
    plan: &DocPlan,
    fieldname: &str,
    for_filtering: bool,
) -> QueryResult<()> {
    if OPTIONAL_FIELDS.contains(&fieldname) {
        return Ok(());
    }
    if !plan.has_permissions {
        return masked_guard(doctype, plan, fieldname, for_filtering);
    }
    if plan.parenttype.is_some() && plan.ptype == PlanType::Select {
        return Err(QueryError::throw(
            ExcType::PermissionError,
            format!(
                "You do not have permission to access child table field: {}",
                bold(&format!("{doctype}.{fieldname}"))
            ),
        ));
    }
    let allowed = if for_filtering {
        plan.is_filterable(fieldname)
    } else {
        plan.is_permitted(fieldname)
    };
    if allowed {
        return masked_guard(doctype, plan, fieldname, for_filtering);
    }
    if let Some(df) = meta.get_field(fieldname)
        && is_table_fieldtype(df.fieldtype())
        && plan.has_permlevel(permlevel_of(df))
    {
        return Err(QueryError::throw_titled(
            ExcType::ValidationError,
            format!(
                "{} is a table field. Use one of its fields instead, for example {}.",
                bold(&format!("{doctype}.{fieldname}")),
                bold(&format!("{fieldname}.name"))
            ),
            "Invalid Field",
        ));
    }
    Err(no_field_permission(doctype, fieldname))
}

/// `frappe.throw(_("You do not have permission to access field: {0}").format(frappe.bold(f"{doctype}.{fieldname}")),
/// frappe.PermissionError, title=_("Permission Error"))` (`database/query.py:Engine._check_field_permission`).
pub(crate) fn no_field_permission(doctype: &str, fieldname: &str) -> QueryError {
    QueryError::throw_titled(
        ExcType::PermissionError,
        format!(
            "You do not have permission to access field: {}",
            bold(&format!("{doctype}.{fieldname}"))
        ),
        "Permission Error",
    )
}

/// K-M5-6: field yang lolos cek permlevel tetapi ber-mask bagi session user tidak boleh dipakai filter, ORDER BY,
/// atau GROUP BY (DEV-45 diperluas). Select (`for_filtering` false) tidak berubah.
fn masked_guard(
    doctype: &str,
    plan: &DocPlan,
    fieldname: &str,
    for_filtering: bool,
) -> QueryResult<()> {
    if for_filtering && plan.is_masked(fieldname) {
        return Err(no_field_permission(doctype, fieldname));
    }
    Ok(())
}

/// Tabel `PermCond` (nama tabel atau alias SQL) sebagai [`TableRef`] query.
fn table_of(name: &str, tables: &[&TableRef]) -> TableRef {
    tables
        .iter()
        .find(|t| t.sql_name() == name)
        .map(|t| (*t).clone())
        .unwrap_or_else(|| TableRef::doctype(name.strip_prefix("tab").unwrap_or(name)))
}

/// `PermCond` (jawaban `get_permission_conditions`) sebagai kriteria AST (`Engine.get_permission_conditions`,
/// `get_user_permission_conditions`, `requires_owner_constraint`, share).
pub(crate) fn perm_criterion(c: &PermCond, tables: &[&TableRef]) -> Criterion {
    let text = |v: &str| Term::val(v.to_owned());
    match c {
        PermCond::All(v) => Criterion::All(v.iter().map(|c| perm_criterion(c, tables)).collect()),
        PermCond::Any(v) => Criterion::Any(v.iter().map(|c| perm_criterion(c, tables)).collect()),
        PermCond::OwnerEq { table, user } => {
            Term::col(&table_of(table, tables), "owner").eq(text(user))
        }
        PermCond::UserPerm {
            table,
            column,
            docs,
            strict,
        } => {
            let col = Term::col(&table_of(table, tables), column);
            let isin = Criterion::In {
                l: col.clone(),
                values: docs.iter().map(|d| text(d)).collect(),
                negated: false,
            };
            if *strict {
                isin
            } else {
                // `functions.IfNull(table[field_name], "") == ""` | `table[field_name].isin(docs)`.
                Criterion::Any(vec![col.if_null(text("")).eq(text("")), isin])
            }
        }
        PermCond::NameIn { table, names } => Criterion::In {
            l: Term::col(&table_of(table, tables), "name"),
            values: names.iter().map(|n| text(n)).collect(),
            negated: false,
        },
        PermCond::NameInSelect {
            table,
            doctype,
            cond,
        } => {
            let base = TableRef::doctype(doctype);
            Criterion::InSelect {
                l: Term::col(&table_of(table, tables), "name"),
                doctype: doctype.clone(),
                cond: Box::new(perm_criterion(cond, &[&base])),
            }
        }
        PermCond::Expr(c) => Criterion::Raw(c.clone()),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use indexmap::IndexMap;
    use karat_core::Value;

    fn row(doctype: &str, pairs: &[(&str, Value)]) -> MetaRow {
        let mut v = IndexMap::new();
        for (k, val) in pairs {
            v.insert((*k).to_owned(), val.clone());
        }
        MetaRow::new(doctype, v)
    }

    /// Meta KT Simple seperti oracle: `secret_note` permlevel 1, DocPerm permlevel 0 dan 1.
    pub(crate) fn kt_simple() -> DocMeta {
        let mut m = DocMeta::new("KT Simple");
        m.set_attr("sort_field", Value::from("creation"));
        m.set_attr("sort_order", Value::from("DESC"));
        for (f, ft, level) in [
            ("title", "Data", 0),
            ("qty", "Int", 0),
            ("rate", "Currency", 0),
            ("amount", "Currency", 0),
            ("status", "Select", 0),
            ("posting_date", "Date", 0),
            ("user", "Link", 0),
            ("column_break_1", "Column Break", 0),
            ("notes", "Text Editor", 0),
            ("secret_note", "Data", 1),
        ] {
            m.fields.push(row(
                "DocField",
                &[
                    ("fieldname", Value::from(f)),
                    ("fieldtype", Value::from(ft)),
                    ("permlevel", Value::Int(level)),
                ],
            ));
        }
        for level in [0, 1] {
            m.permissions.push(row(
                "DocPerm",
                &[
                    ("role", Value::from("System Manager")),
                    ("permlevel", Value::Int(level)),
                    ("read", Value::Int(1)),
                ],
            ));
        }
        m
    }

    #[test]
    fn field_administrator_kt_simple() {
        let m = kt_simple();
        assert_eq!(
            permitted_fields(&m, "KT Simple"),
            [
                "name",
                "owner",
                "creation",
                "modified",
                "modified_by",
                "docstatus",
                "idx",
                "title",
                "qty",
                "rate",
                "amount",
                "status",
                "posting_date",
                "user",
                "notes",
                "secret_note"
            ]
        );
    }

    #[test]
    fn permlevel_tanpa_akses_disaring() {
        let mut m = kt_simple();
        m.permissions.retain(|p| p.get_int("permlevel") == 0);
        let p = administrator_doc_plan(&m, "KT Simple");
        assert!(!p.is_permitted("secret_note"));
        let err = check_field(&m, "KT Simple", &p, "secret_note", true);
        assert!(matches!(
            err,
            Err(QueryError::Throw { exc: ExcType::PermissionError, message, title: Some("Permission Error") })
                if message == "You do not have permission to access field: <strong>KT Simple.secret_note</strong>"
        ));
        assert!(check_field(&m, "KT Simple", &p, "_assign", true).is_ok());
    }

    /// K-M5-6 (DEV-45 diperluas): field ber-mask bagi session user ditolak untuk filter/ORDER BY/GROUP BY
    /// (`for_filtering`) dengan teks field permlevel tak terbaca, juga bila DocType tanpa DocPerm; select tetap.
    #[test]
    fn field_bermask_ditolak_hanya_untuk_filter() {
        let m = kt_simple();
        let mut p = administrator_doc_plan(&m, "KT Simple");
        p.masked = vec![super::super::plan::MaskedField {
            fieldname: "title".into(),
            fieldtype: "Data".into(),
            options: None,
        }];
        let denied = |r: QueryResult<()>| {
            matches!(
                r,
                Err(QueryError::Throw { exc: ExcType::PermissionError, message, title: Some("Permission Error") })
                    if message == "You do not have permission to access field: <strong>KT Simple.title</strong>"
            )
        };
        assert!(check_field(&m, "KT Simple", &p, "title", false).is_ok());
        assert!(denied(check_field(&m, "KT Simple", &p, "title", true)));
        assert!(check_field(&m, "KT Simple", &p, "qty", true).is_ok());
        assert!(check_field(&m, "KT Simple", &p, "_assign", true).is_ok());
        p.has_permissions = false;
        assert!(denied(check_field(&m, "KT Simple", &p, "title", true)));
        assert!(check_field(&m, "KT Simple", &p, "title", false).is_ok());
        p.masked.clear();
        assert!(check_field(&m, "KT Simple", &p, "title", true).is_ok());
    }
}
