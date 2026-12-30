//! Recorder of the tables written during migrate (`frappe/database/database.py:Database.log_touched_tables`, FR-CLI-3).
//! Its content becomes `sites/<site>/touched_tables.json` at the end of `karat migrate`.
//!
//! Upstream records into `frappe.flags.touched_tables` if `frappe.flags.in_migrate`. Here the holder is a task-local
//! like [`crate::QueryCounter`]: it only lives inside [`TouchedTables::scope`], and outside it [`note`] does not
//! scan anything.

use karat_core::Value;
use karat_core::pystr::{is_py_space, py_word_char};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};

tokio::task_local! {
    static TOUCHED: TouchedTables;
}

/// Set of touched table names (`frappe.flags.touched_tables`).
#[derive(Debug, Clone, Default)]
pub struct TouchedTables(Arc<Mutex<BTreeSet<String>>>);

impl TouchedTables {
    pub fn new() -> Self {
        Self::default()
    }

    /// Table names in alphabetical order (upstream writes `list(set)`, whose order is random).
    pub fn names(&self) -> Vec<String> {
        let set = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        set.iter().cloned().collect()
    }

    /// Run `fut` with this recorder active.
    pub fn scope<F: Future>(self, fut: F) -> impl Future<Output = F::Output> {
        TOUCHED.scope(self, fut)
    }
}

/// `QUERY_TYPES_FOR_LOG_TOUCHED_TABLES`.
const TOUCHING: [&str; 6] = ["insert", "delete", "update", "alter", "drop", "rename"];
/// `DDL_QUERY_TYPES`.
const DDL: [&str; 5] = ["alter", "drop", "create", "rename", "truncate"];

/// Record the tables that a successful statement names. Upstream scans the text after mogrify, so string values are
/// scanned too.
///
/// DDL is also logged at DEBUG with target `karat_db::ddl`, the counterpart of `DDL Query made to DB` in
/// `logs/database.log` (`Database._log_query`); `scripts/migrate-parity.sh` compares the two.
pub(crate) fn note(query: &str, params: &[Value]) {
    let _ = TOUCHED.try_with(|touched| {
        if is_type(query, &DDL) {
            tracing::debug!(target: "karat_db::ddl", sql = query, "DDL");
        }
        if !is_type(query, &TOUCHING) {
            return;
        }
        let mut found = Vec::new();
        scan(query, false, &mut found);
        for p in params {
            match p {
                Value::Str(s) => scan(s, true, &mut found),
                Value::Json(j) => scan(&j.to_string(), true, &mut found),
                _ => {}
            }
        }
        if !found.is_empty() {
            let mut set = touched.0.lock().unwrap_or_else(PoisonError::into_inner);
            set.extend(found);
        }
    });
}

/// `get_query_type(query) in types` (`\s*([A-Za-z]*)`, case insensitive).
fn is_type(query: &str, types: &[&str]) -> bool {
    let q = query.trim_start_matches(is_py_space);
    let end = q
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(q.len());
    q.get(..end)
        .is_some_and(|word| types.iter().any(|t| word.eq_ignore_ascii_case(t)))
}

/// `SINGLE_WORD_PATTERN.findall` plus `MULTI_WORD_PATTERN.findall`:
///
/// - ``([`"]?)(tab([A-Z]\w+))\1``: not anchored, so `` `tabPatch Log` `` also gives `tabPatch`;
/// - ``([`"])(tab([A-Z]\w+)( [A-Z]\w+)+)\1``.
///
/// `escaped`: the text is a literal value, in which mysqlclient escapes `"` to `\"`, so a double quote is never a
/// closing quote.
fn scan(text: &str, escaped: bool, out: &mut Vec<String>) {
    let closes = |rest: &str, quote: char| rest.starts_with(quote) && !(escaped && quote == '"');
    let mut consumed = 0;
    for (at, _) in text.match_indices("tab") {
        // `findall` does not overlap: a `tab` inside the previous match is not the start of a new match.
        if at < consumed {
            continue;
        }
        let Some(rest) = text.get(at..) else { continue };
        let Some(single) = word(rest, "tab".len()) else {
            continue;
        };
        consumed = at + single;
        out.push(rest.get(..single).unwrap_or_default().to_owned());
        let Some(quote) = text
            .get(..at)
            .and_then(|b| b.chars().next_back())
            .filter(|c| matches!(c, '`' | '"'))
        else {
            continue;
        };
        let mut end = single;
        while rest.get(end..).is_some_and(|r| r.starts_with(' ')) {
            match word(rest, end + 1) {
                Some(next) => end = next,
                None => break,
            }
        }
        if end > single && rest.get(end..).is_some_and(|r| closes(r, quote)) {
            out.push(rest.get(..end).unwrap_or_default().to_owned());
        }
    }
}

/// End of the `[A-Z]\w+` match that starts at `start`.
fn word(text: &str, start: usize) -> Option<usize> {
    let rest = text.get(start..)?;
    if !rest.starts_with(|c: char| c.is_ascii_uppercase()) {
        return None;
    }
    let len = rest.find(|c| !py_word_char(c)).unwrap_or(rest.len());
    (len > 1).then_some(start + len)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Upstream's `log_touched_tables` on statements after mysqlclient's mogrify: named cases and 600 random texts
    /// with a fixed seed (`tests/m6s10_gen_touched.py`).
    #[tokio::test]
    async fn matches_upstream_log_touched_tables() {
        let cases: Vec<(String, Vec<String>, Vec<String>)> =
            serde_json::from_str(include_str!("../tests/m6s10_touched.json")).unwrap();
        assert!(cases.len() > 600);
        for (query, params, want) in cases {
            let touched = TouchedTables::new();
            let values: Vec<Value> = params.iter().map(|p| p.as_str().into()).collect();
            touched.clone().scope(async { note(&query, &values) }).await;
            assert_eq!(touched.names(), want, "{query} {params:?}");
        }
    }

    #[test]
    fn statement_kinds() {
        for q in [
            "insert into x",
            "  \n UPDATE x",
            "Delete from x",
            "ALTER TABLE x",
            "drop table x",
            "rename table x",
        ] {
            assert!(is_type(q, &TOUCHING), "{q}");
        }
        for q in [
            "select 1",
            "create table x",
            "inserted",
            "/* c */ update x",
            "",
        ] {
            assert!(!is_type(q, &TOUCHING), "{q}");
        }
        assert!(is_type("create table x", &DDL));
        assert!(!is_type("update x", &DDL));
    }

    #[tokio::test]
    async fn recorded_only_inside_scope() {
        let touched = TouchedTables::new();
        note("update `tabToDo` set x = 1", &[]);
        touched
            .clone()
            .scope(async {
                note("insert into `tabNote` values (?)", &["tabUser".into()]);
                note("select * from `tabRole`", &[]);
            })
            .await;
        assert_eq!(touched.names(), ["tabNote", "tabUser"]);
    }
}
