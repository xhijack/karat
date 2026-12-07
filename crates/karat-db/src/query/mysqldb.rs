//! Error MariaDB di jalur query sebagai kelas mysqlclient (FR-DB-4, M2-D8, temuan review M1 QRY-4).
//!
//! - Kelas per errno: [`karat_core::ExcType::from_mysql_errno`] (`MySQLdb/_mysql.c:_mysql_Exception`), dipakai
//!   `From<DbError> for FrappeError` untuk error server apa pun.
//! - Allowlist kolom (FR-DB-4): setiap rujukan kolom di AST dicocokkan ke `table_columns` tabelnya sebelum SQL
//!   dikirim. Kolom tak dikenal dijawab tiruan error MariaDB 11.8 `MySQLdb.OperationalError: (1054, "Unknown
//!   column '<x>' in '<klausa>'")` dengan urutan pelaporan server: `SELECT`, `WHERE`, `ON`, `ORDER BY`,
//!   `GROUP BY`, `HAVING` (diamati di MariaDB 11.8.9 oracle; `setup_fields` -> `setup_conds` (WHERE lalu ON) ->
//!   `setup_order` -> `setup_group`). `<x>` = nama seperti tertulis di SQL: `kolom` atau `tabel.kolom` bila
//!   ber-namespace. Nama kolom tidak peka huruf (aturan MariaDB), nama tabel peka huruf.
//! - Tabel tidak ada: `database/database.py:get_table_columns` -> `TableMissingError("DocType", dt)` =
//!   `MySQLdb.ProgrammingError: ('DocType', '<dt>')`.

use super::QueryError;
use super::ast::{Column, Select, TableRef};
use karat_core::pystr::repr_str;
use karat_core::{ExcType, FrappeError};
use std::collections::HashMap;
use std::sync::Arc;

/// Klausa di pesan 1054 MariaDB 11.8.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clause {
    Select,
    Where,
    On,
    OrderBy,
    GroupBy,
    Having,
    /// `UPDATE ... SET` (`frappe.db.set_value`, dilaporkan sebelum `WHERE`).
    Set,
}

impl Clause {
    pub fn as_str(self) -> &'static str {
        match self {
            Clause::Select => "SELECT",
            Clause::Where => "WHERE",
            Clause::On => "ON",
            Clause::OrderBy => "ORDER BY",
            Clause::GroupBy => "GROUP BY",
            Clause::Having => "HAVING",
            Clause::Set => "SET",
        }
    }
}

/// `MySQLdb.OperationalError: (1054, "Unknown column '<x>' in '<klausa>'")`.
pub fn unknown_column(reported: &str, clause: Clause) -> QueryError {
    QueryError::Frappe(FrappeError::mysqldb(
        1054,
        &format!("Unknown column '{reported}' in '{}'", clause.as_str()),
    ))
}

/// `TableMissingError("DocType", doctype)`: `MySQLdb.ProgrammingError: ('DocType', '<dt>')`.
pub fn table_missing(doctype: &str) -> QueryError {
    QueryError::Frappe(FrappeError::new(
        ExcType::ProgrammingError,
        format!("('DocType', {})", repr_str(doctype)),
    ))
}

/// Kolom tabel yang dikenal per nama tabel SQL (`tab<dt>` atau alias). Tabel yang kolomnya tidak diketahui
/// (tabel tidak ada di DB) tidak dimasukkan: rujukan ke sana dibiarkan sampai ke MariaDB (1146).
pub type TableColumns = HashMap<String, Arc<Vec<String>>>;

fn has_column(cols: &[String], name: &str) -> bool {
    cols.iter()
        .any(|c| c.eq_ignore_ascii_case(name) || c.to_lowercase() == name.to_lowercase())
}

struct Checker<'a> {
    q: &'a Select,
    ns: bool,
    known: Vec<&'a TableRef>,
    columns: &'a TableColumns,
    aliases: Vec<&'a str>,
}

impl Checker<'_> {
    /// Satu rujukan kolom; `Err` = tiruan 1054.
    fn check(&self, c: &Column, clause: Clause) -> Result<(), QueryError> {
        match &c.table {
            // Tanpa namespace kolom tabel asing tertulis `` `kolom` `` saja (SELECT/ORDER BY/GROUP BY pypika tidak
            // menandai `_foreign_table`): MariaDB mencarinya di tabel FROM/JOIN seperti `Field(nama)`.
            Some(t) if !self.ns && t.alias.is_none() && !self.known.contains(&t) => self.check(
                &Column {
                    table: None,
                    name: c.name.clone(),
                },
                clause,
            ),
            Some(t) => {
                let reported = if self.ns || t.alias.is_some() {
                    format!("{}.{}", t.sql_name(), c.name)
                } else {
                    c.name.clone()
                };
                if !self.known.contains(&t) {
                    return Err(unknown_column(&reported, clause));
                }
                match self.columns.get(&t.sql_name()) {
                    Some(cols) if !has_column(cols, &c.name) => {
                        Err(unknown_column(&reported, clause))
                    }
                    _ => Ok(()),
                }
            }
            None => {
                // `Field(nama)` tanpa tabel: alias SELECT (hanya ORDER BY/GROUP BY) atau kolom tabel mana pun.
                if matches!(clause, Clause::OrderBy | Clause::GroupBy | Clause::Having)
                    && self.aliases.iter().any(|a| a.eq_ignore_ascii_case(&c.name))
                {
                    return Ok(());
                }
                let found = self.known.iter().any(|t| {
                    self.columns
                        .get(&t.sql_name())
                        .is_none_or(|cols| has_column(cols, &c.name))
                });
                if found {
                    Ok(())
                } else {
                    Err(unknown_column(&c.name, clause))
                }
            }
        }
    }
}

/// Periksa semua rujukan kolom `q` dalam urutan pelaporan MariaDB (FR-DB-4, M2-D8).
pub fn check_columns(q: &Select, columns: &TableColumns) -> Result<(), QueryError> {
    let ck = Checker {
        q,
        ns: q.with_namespace(),
        known: q.known_tables(),
        columns,
        aliases: q.select.iter().filter_map(|s| s.alias.as_deref()).collect(),
    };
    let mut cols = Vec::new();
    for s in &ck.q.select {
        s.term.columns(&mut cols);
    }
    for c in cols.drain(..) {
        ck.check(c, Clause::Select)?;
    }
    for w in &ck.q.wheres {
        w.columns(&mut cols);
    }
    for c in cols.drain(..) {
        ck.check(c, Clause::Where)?;
    }
    for j in &ck.q.joins {
        j.on.columns(&mut cols);
    }
    for c in cols.drain(..) {
        ck.check(c, Clause::On)?;
    }
    for (o, _) in &ck.q.order_by {
        o.columns(&mut cols);
    }
    for c in cols.drain(..) {
        ck.check(c, Clause::OrderBy)?;
    }
    for g in &ck.q.group_by {
        g.columns(&mut cols);
    }
    for c in cols.drain(..) {
        ck.check(c, Clause::GroupBy)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::super::ast::{Dir, Join, JoinKind, Selected, Term};
    use super::*;

    fn cols() -> TableColumns {
        let mut m = TableColumns::new();
        m.insert(
            "tabKT Simple".into(),
            Arc::new(vec!["name".into(), "title".into(), "user".into()]),
        );
        m.insert(
            "tab_User_1".into(),
            Arc::new(vec!["name".into(), "full_name".into()]),
        );
        m
    }

    fn msg(r: Result<(), QueryError>) -> String {
        match r {
            Err(QueryError::Frappe(f)) => f.exception_line(),
            other => format!("{other:?}"),
        }
    }

    #[test]
    fn urutan_klausa_mariadb() {
        let main = TableRef::doctype("KT Simple");
        let mut q = Select::new("KT Simple");
        q.select.push(Selected {
            term: Term::col(&main, "name"),
            alias: Some("n".into()),
        });
        q.wheres.push(Term::col(&main, "nopeW").eq(Term::val(1)));
        q.order_by.push((Term::col(&main, "nopeO"), Dir::Desc));
        q.group_by.push(Term::col(&main, "nopeG"));
        assert_eq!(
            msg(check_columns(&q, &cols())),
            "MySQLdb.OperationalError: (1054, \"Unknown column 'nopeW' in 'WHERE'\")"
        );
        q.wheres.clear();
        assert_eq!(
            msg(check_columns(&q, &cols())),
            "MySQLdb.OperationalError: (1054, \"Unknown column 'nopeO' in 'ORDER BY'\")"
        );
        q.order_by = vec![(Term::bare("n"), Dir::Asc), (Term::bare("TITLE"), Dir::Asc)];
        assert_eq!(
            msg(check_columns(&q, &cols())),
            "MySQLdb.OperationalError: (1054, \"Unknown column 'nopeG' in 'GROUP BY'\")"
        );
        q.group_by.clear();
        assert!(check_columns(&q, &cols()).is_ok());
    }

    /// Dengan join kolom dilaporkan `tabel.kolom`; WHERE sebelum ON.
    #[test]
    fn namespace_dan_on() {
        let main = TableRef::doctype("KT Simple");
        let user = TableRef::aliased("User", "tab_User_1");
        let mut q = Select::new("KT Simple");
        q.select.push(Selected {
            term: Term::col(&main, "name"),
            alias: None,
        });
        q.joins.push(Join {
            kind: JoinKind::Left,
            table: user.clone(),
            on: Term::col(&user, "name").eq(Term::col(&main, "nopeON")),
        });
        q.wheres.push(Term::col(&user, "nopeX").eq(Term::val(1)));
        assert_eq!(
            msg(check_columns(&q, &cols())),
            "MySQLdb.OperationalError: (1054, \"Unknown column 'tab_User_1.nopeX' in 'WHERE'\")"
        );
        q.wheres.clear();
        assert_eq!(
            msg(check_columns(&q, &cols())),
            "MySQLdb.OperationalError: (1054, \"Unknown column 'tabKT Simple.nopeON' in 'ON'\")"
        );
    }

    #[test]
    fn tabel_asing_dan_tabel_hilang() {
        let main = TableRef::doctype("KT Simple");
        let mut q = Select::new("KT Simple");
        q.select.push(Selected {
            term: Term::col(&main, "name"),
            alias: None,
        });
        q.wheres
            .push(Term::col(&TableRef::doctype("User"), "name").eq(Term::val("x")));
        assert_eq!(
            msg(check_columns(&q, &cols())),
            "MySQLdb.OperationalError: (1054, \"Unknown column 'tabUser.name' in 'WHERE'\")"
        );
        let e = FrappeError::from(table_missing("KT Single"));
        assert_eq!(
            e.exception_line(),
            "MySQLdb.ProgrammingError: ('DocType', 'KT Single')"
        );
        assert_eq!(e.http_status_code(), 500);
        assert!(e.pending_message.is_none());
    }
}
