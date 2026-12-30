//! Child table and link fields through joins (`database/query.py`: `DynamicTableField.parse`, `ChildTableField`,
//! `LinkTableField`, `Engine.get_link_table_alias`), FR-DB-1/FR-DB-2.
//!
//! - `ChildTableField`: `LEFT JOIN tab<Child> ON parent = main.name AND parenttype = '<main>'`, plus
//!   `AND parentfield = '<field>'` if accessed through a Table field (`items.qty`), without it if accessed through the
//!   `tabChild.f` notation. The first join wins (`query.is_joined`).
//! - `LinkTableField`: `` LEFT JOIN `tab<Target>` `tab_<Target>_<n>` ON alias.name = main.<link> `` (+ the target's
//!   permission condition, filled in by the engine). Aliases are keyed by `(doctype, link_fieldname)` and counted per
//!   target DocType ([`LinkAliases`]).

use super::ast::{Criterion, Join, JoinKind, Select, TableRef, Term};
use super::env::QueryEnv;
use super::plan::{CondPlan, CondRequest};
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
        .ok_or_else(|| QueryError::unsupported("a query engine regex pattern failed to compile"))
}

/// Result of `DynamicTableField.parse`.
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
    /// DocType of the target table (child or link).
    pub fn doctype(&self) -> &str {
        match self {
            DynamicField::Child { doctype, .. } | DynamicField::Link { doctype, .. } => doctype,
        }
    }

    /// Field in the target table.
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

/// `DynamicTableField.parse(field, doctype, allow_tab_notation)`; `meta` = the meta of `doctype` (the main table).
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
            // Alias from the last occurrence of ` as `.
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

/// `ChildTableField.apply_join`: the child table (without an alias) is LEFT JOINed if it is not yet.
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

/// The `Engine` permission arguments that a link join uses (`apply_permissions`).
#[derive(Debug, Clone, Copy)]
pub struct LinkPerm<'a> {
    pub reference_doctype: Option<&'a str>,
    pub ignore_user_permissions: bool,
}

/// `LinkTableField.apply_join`: alias `tab_<doctype>_<n>`; if not joined yet, `LEFT JOIN ... ON alias.name =
/// main.<link>` plus the target's permission condition (`clause &= get_permission_conditions(doctype, alias)`)
/// when `perm` is set. `CondPlan::Denied` -> `Insufficient Permission for <strong>target</strong>`.
pub async fn join_link(
    q: &mut Select,
    aliases: &mut LinkAliases,
    env: &mut dyn QueryEnv,
    perm: Option<LinkPerm<'_>>,
    target: &str,
    link_fieldname: &str,
) -> QueryResult<TableRef> {
    let alias = aliases.alias(target, link_fieldname);
    let table = TableRef::aliased(target, &alias);
    if q.is_joined(&table) {
        return Ok(table);
    }
    let base = Term::col(&table, "name").eq(Term::col(&q.from, link_fieldname));
    let mut on = base;
    if let Some(p) = perm {
        let other_tables: Vec<String> = q
            .known_tables()
            .iter()
            .filter(|t| **t != &q.from)
            .map(|t| t.sql_name())
            .collect();
        let provider = env.perm().ok_or_else(|| {
            QueryError::unsupported("link join with permission but without a permission provider")
        })?;
        let cond = provider
            .conditions(CondRequest {
                doctype: target,
                table: &alias,
                aliased: true,
                reference_doctype: p.reference_doctype,
                ignore_user_permissions: p.ignore_user_permissions,
                other_tables: &other_tables,
            })
            .await?;
        match cond {
            CondPlan::Unrestricted => {}
            CondPlan::Restricted(c) => {
                let mut tables = q.known_tables();
                tables.push(&table);
                let crit = super::perm::perm_criterion(&c, &tables);
                on = Criterion::All(vec![on, crit]);
            }
            CondPlan::Denied => return Err(super::engine::insufficient_permission(target)),
        }
    }
    q.joins.push(Join {
        kind: JoinKind::Left,
        table: table.clone(),
        on,
    });
    Ok(table)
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
    fn parse_child_link_and_last_alias() {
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
    fn link_alias_per_doctype_and_field() {
        let mut a = LinkAliases::default();
        assert_eq!(a.alias("User", "owner"), "tab_User_1");
        assert_eq!(a.alias("User", "modified_by"), "tab_User_2");
        assert_eq!(a.alias("User", "owner"), "tab_User_1");
        assert_eq!(a.alias("KT Simple", "simple"), "tab_KT Simple_1");
    }

    /// Link join with the target's permission condition in `ON` (perm.md 4, user_limited `user.full_name`).
    #[tokio::test]
    async fn link_join_with_on_condition() {
        use super::super::env::FixedPermission;
        use super::super::plan::{PermCond, PermPlan, PermTable, PlanType};
        let mut conds = HashMap::new();
        conds.insert(
            ("User".to_owned(), "tab_User_1".to_owned()),
            CondPlan::Restricted(PermCond::Any(vec![PermCond::NameIn {
                table: "tab_User_1".into(),
                names: vec!["user_limited@example.com".into()],
            }])),
        );
        let fixed = FixedPermission {
            user: "user_limited@example.com".into(),
            plan: PermPlan {
                user: "user_limited@example.com".into(),
                doctype: "KT Simple".into(),
                parent_doctype: None,
                has_select: true,
                permission_doctype: "KT Simple".into(),
                permission_table: PermTable::Own,
                ptype: PlanType::Read,
                ignore_user_permissions: false,
                reference_doctype: None,
            },
            docs: HashMap::new(),
            conds,
        };
        let mut env = super::super::testenv::TestEnv::new(vec![]).fixed(fixed);
        let mut q = Select::new("KT Simple");
        let mut aliases = LinkAliases::default();
        let perm = Some(LinkPerm {
            reference_doctype: None,
            ignore_user_permissions: false,
        });
        let t = join_link(&mut q, &mut aliases, &mut env, perm, "User", "user")
            .await
            .unwrap();
        // A second join through the same field uses the same alias without a new join.
        let t2 = join_link(&mut q, &mut aliases, &mut env, perm, "User", "user")
            .await
            .unwrap();
        assert_eq!(t, t2);
        q.select.push(super::super::ast::Selected {
            term: Term::col(&t, "full_name"),
            alias: None,
        });
        assert_eq!(
            qb::build(&q.statement()).unwrap().0,
            "SELECT `tab_User_1`.`full_name` FROM `tabKT Simple` LEFT JOIN `tabUser` AS `tab_User_1` ON \
             `tab_User_1`.`name` = `tabKT Simple`.`user` AND `tab_User_1`.`name` IN (?)"
        );
    }

    /// `is_joined`: the first child join wins, so `tabKT Child.item` and then `items.qty` has no `parentfield`.
    #[test]
    fn first_child_join_wins() {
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
