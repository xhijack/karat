//! Field child table dan link lewat join (`database/query.py`: `DynamicTableField.parse`, `ChildTableField`,
//! `LinkTableField`, `Engine.get_link_table_alias`), FR-DB-1/FR-DB-2.
//!
//! - `ChildTableField`: `LEFT JOIN tab<Child> ON parent = utama.name AND parenttype = '<utama>'`, ditambah
//!   `AND parentfield = '<field>'` bila diakses lewat field Table (`items.qty`), tanpa bila lewat notasi
//!   `tabChild.f`. Join pertama yang menang (`query.is_joined`).
//! - `LinkTableField`: `` LEFT JOIN `tab<Target>` `tab_<Target>_<n>` ON alias.name = utama.<link> `` (+ kondisi
//!   permission target, diisi mesin). Alias dikunci per `(doctype, link_fieldname)` dan dihitung per DocType
//!   target ([`LinkAliases`]).

use super::ast::{Criterion, Join, JoinKind, Select, TableRef, Term};
use super::py::is_alnum;
use super::{QueryError, QueryResult};
use karat_core::DocMeta;
use karat_core::meta::is_table_fieldtype;
use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;

/// `CHILD_TABLE_FIELD_PATTERN` = ``^[`"]?tab([\w\s]+)[`"]?\.([`"]?)(\w+)\2$``.
static CHILD_TABLE_FIELD: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r#"^[`"]?tab([\w\s]+)[`"]?\.(?:`(\w+)`|"(\w+)"|(\w+))$"#).ok());

/// `re.split(r"\s+as\s+", field, flags=re.IGNORECASE)`.
static AS_SPLIT: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"(?i)\s+as\s+").ok());

fn re(r: &'static LazyLock<Option<Regex>>) -> QueryResult<&'static Regex> {
    r.as_ref()
        .ok_or_else(|| QueryError::unsupported("pola regex mesin query gagal dikompilasi"))
}

/// Hasil `DynamicTableField.parse`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DynamicField {
    /// `ChildTableField(doctype, fieldname, parent_doctype, parent_fieldname, alias)`.
    Child {
        doctype: String,
        fieldname: String,
        parent_doctype: String,
        parent_fieldname: Option<String>,
        alias: Option<String>,
    },
    /// `LinkTableField(doctype, fieldname, parent_doctype, link_fieldname, alias)`.
    Link {
        doctype: String,
        fieldname: String,
        parent_doctype: String,
        link_fieldname: String,
        alias: Option<String>,
    },
}

impl DynamicField {
    /// DocType tabel target (child atau link).
    pub fn doctype(&self) -> &str {
        match self {
            DynamicField::Child { doctype, .. } | DynamicField::Link { doctype, .. } => doctype,
        }
    }

    /// Field di tabel target.
    pub fn fieldname(&self) -> &str {
        match self {
            DynamicField::Child { fieldname, .. } | DynamicField::Link { fieldname, .. } => {
                fieldname
            }
        }
    }

    pub fn alias(&self) -> Option<&str> {
        match self {
            DynamicField::Child { alias, .. } | DynamicField::Link { alias, .. } => {
                alias.as_deref()
            }
        }
    }
}

/// `DynamicTableField.parse(field, doctype, allow_tab_notation)`; `meta` = meta `doctype` (tabel utama).
pub fn parse(
    field: &str,
    doctype: &str,
    meta: &DocMeta,
    allow_tab_notation: bool,
) -> QueryResult<Option<DynamicField>> {
    if !field.contains('.') {
        return Ok(None);
    }
    let mut field = field.to_owned();
    let mut alias = None;
    if field.to_lowercase().contains(" as ") {
        let parts: Vec<String> = re(&AS_SPLIT)?.split(&field).map(str::to_owned).collect();
        if parts.len() > 1 {
            // Alias dari kemunculan ` as ` terakhir.
            alias = parts.last().map(|a| {
                a.trim()
                    .trim_matches(|c| c == '`' || c == '"' || c == '\'')
                    .to_owned()
            });
            field = parts[0].trim().to_owned();
        }
    }
    if allow_tab_notation && let Some(caps) = re(&CHILD_TABLE_FIELD)?.captures(&field) {
        let child = caps.get(1).map_or("", |m| m.as_str());
        if child == doctype {
            return Ok(None);
        }
        let name = caps
            .get(2)
            .or_else(|| caps.get(3))
            .or_else(|| caps.get(4))
            .map_or("", |m| m.as_str());
        return Ok(Some(DynamicField::Child {
            doctype: child.to_owned(),
            fieldname: name.to_owned(),
            parent_doctype: doctype.to_owned(),
            parent_fieldname: None,
            alias,
        }));
    }
    let Some((parent_field, target)) = field.split_once('.') else {
        return Ok(None);
    };
    if !is_alnum(&parent_field.replace('_', "")) || !is_alnum(&target.replace('_', "")) {
        return Ok(None);
    }
    let Some(linked) = meta.get_field(parent_field) else {
        return Ok(None);
    };
    let options = linked.options().unwrap_or_default().to_owned();
    let ft = linked.fieldtype();
    Ok(if ft == "Link" {
        Some(DynamicField::Link {
            doctype: options,
            fieldname: target.to_owned(),
            parent_doctype: doctype.to_owned(),
            link_fieldname: parent_field.to_owned(),
            alias,
        })
    } else if is_table_fieldtype(ft) {
        Some(DynamicField::Child {
            doctype: options,
            fieldname: target.to_owned(),
            parent_doctype: doctype.to_owned(),
            parent_fieldname: Some(parent_field.to_owned()),
            alias,
        })
    } else {
        None
    })
}

/// `Engine.link_table_aliases`/`link_table_counts`.
#[derive(Debug, Clone, Default)]
pub struct LinkAliases {
    aliases: HashMap<(String, String), String>,
    counts: HashMap<String, u32>,
}

impl LinkAliases {
    /// `get_link_table_alias(doctype, link_fieldname)`: `tab_<doctype>_<n>`.
    pub fn alias(&mut self, doctype: &str, link_fieldname: &str) -> String {
        let key = (doctype.to_owned(), link_fieldname.to_owned());
        if let Some(a) = self.aliases.get(&key) {
            return a.clone();
        }
        let n = self.counts.entry(doctype.to_owned()).or_insert(0);
        *n += 1;
        let alias = format!("tab_{doctype}_{n}");
        self.aliases.insert(key, alias.clone());
        alias
    }
}

/// `ChildTableField.apply_join`: tabel child (tanpa alias) di-LEFT JOIN bila belum.
pub fn join_child(
    q: &mut Select,
    child: &str,
    parent_doctype: &str,
    parent_fieldname: Option<&str>,
) -> TableRef {
    let table = TableRef::doctype(child);
    if !q.is_joined(&table) {
        let main = TableRef::doctype(parent_doctype);
        let mut on = vec![
            Term::col(&table, "parent").eq(Term::col(&main, "name")),
            Term::col(&table, "parenttype").eq(Term::val(parent_doctype)),
        ];
        if let Some(pf) = parent_fieldname {
            on.push(Term::col(&table, "parentfield").eq(Term::val(pf)));
        }
        q.joins.push(Join {
            kind: JoinKind::Left,
            table: table.clone(),
            on: Criterion::All(on),
        });
    }
    table
}

/// `LinkTableField.apply_join` tanpa kondisi permission: `None` bila alias sudah di-join, selain itu kondisi
/// `ON` dasar yang akan ditambah kondisi permission oleh mesin lalu diserahkan ke [`push_link_join`].
pub fn link_join_on(q: &Select, target: &TableRef, main_doctype: &str, link: &str) -> Option<Term> {
    (!q.is_joined(target)).then(|| Term::col(&TableRef::doctype(main_doctype), link))
}

/// Pasang join link `target` dengan kondisi `ON` (`clause &= permission`).
pub fn push_link_join(q: &mut Select, target: TableRef, link_col: Term, perm: Option<Criterion>) {
    let base = Term::col(&target, "name").eq(link_col);
    let on = match perm {
        Some(c) => Criterion::All(vec![base, c]),
        None => base,
    };
    q.joins.push(Join {
        kind: JoinKind::Left,
        table: target,
        on,
    });
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::qb;
    use indexmap::IndexMap;
    use karat_core::{MetaRow, Value};

    fn meta() -> DocMeta {
        let mut m = DocMeta::new("KT Parent");
        for (f, ft, opt) in [
            ("simple", "Link", "KT Simple"),
            ("items", "Table", "KT Child"),
            ("title", "Data", ""),
        ] {
            let mut v = IndexMap::new();
            v.insert("fieldname".to_owned(), Value::from(f));
            v.insert("fieldtype".to_owned(), Value::from(ft));
            v.insert("options".to_owned(), Value::from(opt));
            m.fields.push(MetaRow::new("DocField", v));
        }
        m
    }

    #[test]
    fn parse_child_link_dan_alias_terakhir() {
        let m = meta();
        let p = |f: &str, tab: bool| parse(f, "KT Parent", &m, tab).unwrap();
        assert_eq!(
            p("simple.title as t", true),
            Some(DynamicField::Link {
                doctype: "KT Simple".into(),
                fieldname: "title".into(),
                parent_doctype: "KT Parent".into(),
                link_fieldname: "simple".into(),
                alias: Some("t".into()),
            })
        );
        assert_eq!(
            p("items.qty AS a as `b`", true).and_then(|d| d.alias().map(str::to_owned)),
            Some("b".into())
        );
        assert!(matches!(
            p("`tabKT Child`.`item`", true),
            Some(DynamicField::Child {
                parent_fieldname: None,
                ..
            })
        ));
        assert_eq!(p("`tabKT Child`.`item`", false), None);
        assert_eq!(p("`tabKT Parent`.title", true), None);
        assert_eq!(p("title.x", true), None);
        assert_eq!(p("simple.a-b", true), None);
    }

    #[test]
    fn alias_link_per_doctype_dan_field() {
        let mut a = LinkAliases::default();
        assert_eq!(a.alias("User", "owner"), "tab_User_1");
        assert_eq!(a.alias("User", "modified_by"), "tab_User_2");
        assert_eq!(a.alias("User", "owner"), "tab_User_1");
        assert_eq!(a.alias("KT Simple", "simple"), "tab_KT Simple_1");
    }

    /// `is_joined`: join child pertama menang, jadi `tabKT Child.item` lalu `items.qty` tanpa `parentfield`.
    #[test]
    fn join_child_pertama_menang() {
        let mut q = Select::new("KT Parent");
        let t1 = join_child(&mut q, "KT Child", "KT Parent", None);
        let t2 = join_child(&mut q, "KT Child", "KT Parent", Some("items"));
        assert_eq!(t1, t2);
        assert_eq!(q.joins.len(), 1);
        q.select.push(super::super::ast::Selected {
            term: Term::col(&t1, "item"),
            alias: None,
        });
        assert_eq!(
            qb::build(&q.statement()).unwrap().0,
            "SELECT `tabKT Child`.`item` FROM `tabKT Parent` LEFT JOIN `tabKT Child` ON \
             `tabKT Child`.`parent` = `tabKT Parent`.`name` AND `tabKT Child`.`parenttype` = ?"
        );
    }
}
