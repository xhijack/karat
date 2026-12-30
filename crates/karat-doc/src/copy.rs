//! `frappe/__init__.py:copy_doc` and `frappe.get_doc(doctype, filters)` (the `Document.load_from_db` branch
//! `frappe.db.get_value(doctype, filters, "*")`), used by the read REST API (stage S11).

use crate::load::Loaded;
use karat_core::{Ctx, Document, FrappeResult, Value};
use karat_db::query::QueryOutput;
use karat_db::query::dbutil::{self, Values, ValuesOpts};
use serde_json::Value as Json;

/// `fields_to_clear` of `copy_doc` (not in tests: `docstatus` is cleared too).
const FIELDS_TO_CLEAR: [&str; 6] = [
    "name",
    "owner",
    "creation",
    "modified",
    "modified_by",
    "docstatus",
];

/// `frappe.copy_doc(doc, ignore_no_copy=True)`: a copy with `name`, `owner`, `creation`, `modified`,
/// `modified_by`, `docstatus`, `amended_from`, `amendment_date` = None; child rows lose
/// `fields_to_clear` but keep `parent`/`parentfield`/`parenttype`/`idx`. `__islocal` is not set (the caller's
/// `as_dict(no_private_properties=True)` always drops it). `ignore_no_copy=False` cannot be sent through REST
/// v2 (arguments come only from the URL), so it is not ported.
pub fn copy_doc(doc: &Document) -> Document {
    let mut newdoc = doc.clone();
    for f in FIELDS_TO_CLEAR
        .iter()
        .chain(["amended_from", "amendment_date"].iter())
    {
        if newdoc.fields.contains_key(*f) {
            newdoc.set(*f, Value::Null);
        }
    }
    for rows in newdoc.children.values_mut() {
        for child in rows.iter_mut() {
            for f in FIELDS_TO_CLEAR {
                if child.fields.contains_key(f) {
                    child.set(f, Value::Null);
                }
            }
        }
    }
    newdoc
}

/// `frappe.get_doc(doctype, filters)` for a non-Single DocType:
/// `frappe.db.get_value(doctype, filters, "*", as_dict=True)` (`ORDER BY creation DESC LIMIT 1`, without
/// permission), then the document is loaded again by the name of that row (children through `self.name`). `None`
/// when there is no row.
pub async fn get_doc_by_filters(
    ctx: &mut Ctx,
    doctype: &str,
    filters: &Json,
) -> FrappeResult<Option<Loaded>> {
    let mut log = Vec::new();
    let res = {
        let mut env = karat_meta::query_env::CtxEnv::new(ctx);
        dbutil::get_values(
            &mut env,
            doctype,
            Some(filters),
            &Json::String("*".into()),
            &ValuesOpts {
                as_dict: true,
                limit: Some(1),
                ..ValuesOpts::default()
            },
            &mut log,
        )
        .await
    };
    ctx.debug_log.extend(log);
    let name = match res? {
        Values::Rows(QueryOutput::Dicts(rows)) => {
            rows.into_iter().next().and_then(|r| r.get("name").cloned())
        }
        _ => None,
    };
    let Some(name) = name else {
        return Ok(None);
    };
    crate::load::get_doc_by(ctx, doctype, &name, false).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_clears_standard_fields() {
        let mut d = Document::new("KT Parent");
        for (k, v) in [
            ("name", Value::from("KTP-1")),
            ("owner", Value::from("Administrator")),
            ("docstatus", Value::Int(1)),
            ("idx", Value::Int(0)),
            ("title", Value::from("x")),
            ("amended_from", Value::from("KTP-0")),
        ] {
            d.set(k, v);
        }
        let mut c = Document::new("KT Child");
        c.set("name", Value::from("c1"));
        c.set("parent", Value::from("KTP-1"));
        c.set("idx", Value::Int(1));
        d.children.insert("items".into(), vec![c]);
        let n = copy_doc(&d);
        assert_eq!(n.get("name"), Some(&Value::Null));
        assert_eq!(n.get("docstatus"), Some(&Value::Null));
        assert_eq!(n.get("amended_from"), Some(&Value::Null));
        assert_eq!(n.get("title"), Some(&Value::from("x")));
        assert_eq!(n.get("idx"), Some(&Value::Int(0)));
        let child = &n.children["items"][0];
        assert_eq!(child.get("name"), Some(&Value::Null));
        assert_eq!(child.get("parent"), Some(&Value::from("KTP-1")));
        assert_eq!(child.get("idx"), Some(&Value::Int(1)));
    }
}
