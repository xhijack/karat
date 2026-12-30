//! `frappe/model/qb_query.py:DatabaseQuery.execute` (`frappe.get_list`, `frappe.get_all`, reportview).

use super::engine::{Access, GetQuery, SelectQuery, get_query, require_meta};
use super::env::QueryEnv;
use super::exec::{self, QueryOutput, RunOpts};
use super::py;
use super::{QueryError, QueryMode, QueryResult};
use crate::Row;
use karat_core::{ExcType, Value};
use serde_json::{Map, Value as Json};

/// Parameter names of `DatabaseQuery.execute` in signature order (`self` not included).
const EXECUTE_PARAMS: [&str; 31] = [
    "fields",
    "filters",
    "or_filters",
    "group_by",
    "order_by",
    "limit",
    "offset",
    "limit_start",
    "limit_page_length",
    "as_list",
    "with_childnames",
    "debug",
    "ignore_permissions",
    "user",
    "with_comment_count",
    "join",
    "distinct",
    "start",
    "page_length",
    "ignore_ifnull",
    "save_user_settings",
    "save_user_settings_fields",
    "update",
    "user_settings",
    "reference_doctype",
    "run",
    "strict",
    "pluck",
    "ignore_ddl",
    "parent_doctype",
    "ignore_user_permissions",
];

/// Keyword arguments of `DatabaseQuery.execute(**kwargs)` (Python values from `json.loads`/the form). A parameter that
/// is not set uses the signature default.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExecuteArgs(Map<String, Json>);

impl ExecuteArgs {
    pub fn new() -> Self {
        Self::default()
    }

    /// Binding `**kwargs` to the signature: an unknown key -> `TypeError` like CPython (the first key
    /// in dict order), with CPython 3.14's `Did you mean '...'?` suggestion (`Python/ceval.c`, the candidates are all
    /// parameters that can be used as a keyword, including `self`).
    pub fn from_kwargs(kwargs: Map<String, Json>) -> QueryResult<Self> {
        if let Some(k) = kwargs
            .keys()
            .find(|k| !EXECUTE_PARAMS.contains(&k.as_str()))
        {
            let candidates: Vec<&str> = std::iter::once("self")
                .chain(EXECUTE_PARAMS.iter().copied())
                .collect();
            let hint = py::suggestion(k, &candidates)
                .map(|s| format!(". Did you mean '{s}'?"))
                .unwrap_or_default();
            return Err(QueryError::raise(
                ExcType::TypeError,
                format!("DatabaseQuery.execute() got an unexpected keyword argument '{k}'{hint}"),
            ));
        }
        Ok(Self(kwargs))
    }

    /// Set one argument (a builder for Rust callers, e.g. `frappe.get_all`).
    pub fn set(mut self, key: &str, value: Json) -> Self {
        self.0.insert(key.to_owned(), value);
        self
    }

    /// Value of an argument; `None` = not set.
    pub fn get(&self, key: &str) -> Option<&Json> {
        self.0.get(key)
    }

    fn truthy(&self, key: &str) -> bool {
        self.0.get(key).is_some_and(py::truthy)
    }
}

/// `DatabaseQuery(doctype)`: meta, table columns, the session user, and permissions come from [`QueryEnv`].
#[derive(Debug, Clone, Copy)]
pub struct DatabaseQuery<'a> {
    /// DocType name as requested (table `tab<doctype>`).
    pub doctype: &'a str,
}

/// Result of preparing `execute` up to `frappe.qb.get_query`.
struct Prepared {
    query: SelectQuery,
    with_comment_count: bool,
}

impl DatabaseQuery<'_> {
    /// The part of `execute` up to `query = frappe.qb.get_query(**kwargs)`; `Ok(None)` = the table does not exist and
    /// `ignore_ddl` (result `[]`).
    async fn prepare(
        &self,
        env: &mut dyn QueryEnv,
        args: &ExecuteArgs,
    ) -> QueryResult<Option<Prepared>> {
        let null = Json::Null;
        let mut fields = args.get("fields").unwrap_or(&null).clone();
        let mut filters = args.get("filters").unwrap_or(&null).clone();
        // "filters and fields swappable".
        let fields_look_like_filters = fields.is_object()
            || (py::truthy(&fields)
                && matches!(&fields, Json::Array(a) if a.first().is_some_and(Json::is_array)));
        let filters_look_like_fields = py::truthy(&fields)
            && matches!(&filters, Json::Array(a) if a.len() > 1 && a[0].is_string());
        if fields_look_like_filters || filters_look_like_fields {
            std::mem::swap(&mut fields, &mut filters);
        }
        // `fields = [pluck or "name"]`.
        if !py::truthy(&fields) {
            let first = args
                .get("pluck")
                .filter(|p| py::truthy(p))
                .cloned()
                .unwrap_or_else(|| Json::String("name".into()));
            fields = Json::Array(vec![first]);
        }
        let meta = require_meta(env, self.doctype).await?;
        if meta.is_virtual() {
            // STUB S-QUERY-04: a virtual DocType calls `controller.get_list` (`_handle_virtual_doctype`).
            return Err(QueryError::unsupported(format!(
                "get_list virtual DocType {}",
                self.doctype
            )));
        }

        // Old arguments: `limit_start`/`start` -> offset, `limit_page_length`/`page_length` -> limit.
        let mut offset = args.get("offset").cloned().unwrap_or(Json::Null);
        let mut limit = args.get("limit").cloned().unwrap_or(Json::Null);
        if args.truthy("limit_start") && offset.is_null() {
            offset = args.get("limit_start").cloned().unwrap_or(Json::Null);
        }
        if args.truthy("limit_page_length") && limit.is_null() {
            limit = args.get("limit_page_length").cloned().unwrap_or(Json::Null);
        }
        if args.truthy("start") && offset.is_null() {
            offset = args.get("start").cloned().unwrap_or(Json::Null);
        }
        if args.truthy("page_length") && limit.is_null() {
            limit = args.get("page_length").cloned().unwrap_or(Json::Null);
        }

        let Some(columns) = env.table_columns(self.doctype).await? else {
            if args.truthy("ignore_ddl") {
                return Ok(None);
            }
            // `frappe.db.get_table_columns`: `TableMissingError("DocType", doctype)`.
            return Err(super::mysqldb::table_missing(self.doctype));
        };

        let access = if args.truthy("ignore_permissions") {
            Access::Ignore
        } else {
            if let Some(Json::String(u)) = args.get("user")
                && !u.is_empty()
                && env.perm().is_some_and(|p| p.user() != u)
            {
                // The caller creates the permission provider for one user; another `user` is not supported yet.
                return Err(QueryError::unsupported(format!(
                    "user argument {u} differs from the user of the permission provider"
                )));
            }
            Access::Perm
        };
        let distinct = args.truthy("distinct");
        // Python's unbounded `cint(limit)`/`cint(offset)` (QRY-3): one source for the query's i64 value (saturating)
        // and the LIMIT/OFFSET literals below. The i64 value used to come from an i64 `cint` (`int(s)` fails outside
        // i64, then `int(float(s))`), so text of 310..4,300 digits (`float` = inf) became 0 and the query ran without a
        // LIMIT, while upstream writes the literal and MariaDB rejects it with 1064 (G3A-1, review G3: callers of
        // `cint_big`).
        let big_limit = karat_core::pystr::cint_big(&limit);
        let big_offset = karat_core::pystr::cint_big(&offset);
        let q = GetQuery {
            doctype: self.doctype,
            fields: &fields,
            filters: Some(&filters).filter(|f| !f.is_null()),
            or_filters: args.get("or_filters").filter(|f| !f.is_null()),
            order_by: args.get("order_by"),
            group_by: args.get("group_by"),
            limit: big_limit.saturating_i64(),
            offset: big_offset.saturating_i64(),
            distinct,
            access,
            mode: QueryMode::Compat,
            parent_doctype: args.get("parent_doctype"),
            reference_doctype: args.get("reference_doctype").and_then(Json::as_str),
            ignore_user_permissions: args.truthy("ignore_user_permissions"),
        };
        let mut query = get_query(&q, env).await?;
        // pypika writes LIMIT/OFFSET as they are; MariaDB rejects a Python number above 2^64-1 when the query runs
        // (1064 `MySQLdb.ProgrammingError` `near '<value>...'`, QRY-3). Karat sends the same literal
        // so that the server message is the same; `_debug_messages` holds Karat's SQL text (DEV-19).
        if big_limit.exceeds_u64() || big_offset.exceeds_u64() {
            let text = |p: &karat_core::pystr::PyInt| match p {
                karat_core::pystr::PyInt::Small(i) => i.to_string(),
                karat_core::pystr::PyInt::Big(s) => s.clone(),
            };
            let offset_text = (q.offset != 0).then(|| text(&big_offset));
            let limit_text = if q.limit != 0 {
                text(&big_limit)
            } else {
                // `MAX_LIMIT` if there is only OFFSET.
                u64::MAX.to_string()
            };
            query.set_literal_limit(limit_text, offset_text);
        }

        // `with_comment_count`: not for `as_list`, and a `distinct` row without its own `name` can stand for
        // several documents.
        let with_comment_count = args.get("with_comment_count").is_some_and(py::sbool)
            && !args.truthy("as_list")
            && !self.doctype.is_empty()
            && (!distinct || query.selects_own_name);
        if with_comment_count
            && !args.truthy("group_by")
            && columns.iter().any(|c| c == "_comments")
        {
            query.select_column("_comments");
        }
        Ok(Some(Prepared {
            query,
            with_comment_count,
        }))
    }

    /// `execute(..., run=0)`: the query without running it (`reportview.get_count`). `Ok(None)` if the table does not
    /// exist and `ignore_ddl`.
    pub async fn get_query(
        &self,
        env: &mut dyn QueryEnv,
        args: &ExecuteArgs,
    ) -> QueryResult<Option<SelectQuery>> {
        Ok(self.prepare(env, args).await?.map(|p| p.query))
    }

    /// `execute(...)`: `query.run(debug, as_dict=not as_list, update)` or `pluck`, then
    /// `_add_comment_count`. `debug` messages/syntax errors go to `log` (`frappe.local.debug_log`).
    ///
    /// A falsy `run` (`if not run: return query`, after `ignore_ddl` and `get_query`, so validation and permission
    /// errors still win): [`QueryError::NotRun`]; the caller translates that pypika query object.
    pub async fn execute(
        &self,
        env: &mut dyn QueryEnv,
        args: &ExecuteArgs,
        log: &mut Vec<String>,
    ) -> QueryResult<QueryOutput> {
        let Some(prepared) = self.prepare(env, args).await? else {
            return Ok(QueryOutput::Dicts(Vec::new()));
        };
        if args.get("run").is_some_and(|r| !py::truthy(r)) {
            return Err(QueryError::NotRun);
        }
        let opts = RunOpts {
            as_dict: !args.truthy("as_list"),
            pluck: args.truthy("pluck"),
            update: args.get("update"),
            debug: args.truthy("debug"),
        };
        let mut out = exec::run(&prepared.query, env, &opts, log).await?;
        if prepared.with_comment_count
            && let QueryOutput::Dicts(rows) = &mut out
        {
            add_comment_count(rows);
        }
        Ok(out)
    }

    /// [`Self::execute`] with a dict result (internal callers without `pluck`/`as_list`).
    pub async fn execute_dicts(
        &self,
        env: &mut dyn QueryEnv,
        args: &ExecuteArgs,
    ) -> QueryResult<Vec<Row>> {
        let mut log = Vec::new();
        match self.execute(env, args, &mut log).await? {
            QueryOutput::Dicts(rows) => Ok(rows),
            _ => Err(QueryError::unsupported(
                "get_list result is not a dict (pluck/as_list) for an internal caller",
            )),
        }
    }
}

/// `_add_comment_count(result)`: `_comments` is dropped, `_comment_count` = the length of the JSON list (0 if it is not
/// a list or the JSON is broken) at the end of the row.
pub fn add_comment_count(rows: &mut [Row]) {
    for row in rows {
        let raw = row.shift_remove("_comments");
        let text = match &raw {
            Some(Value::Str(s)) if !s.is_empty() => s.as_str(),
            _ => "[]",
        };
        let n = match serde_json::from_str::<Json>(text) {
            Ok(Json::Array(a)) => i64::try_from(a.len()).unwrap_or(i64::MAX),
            _ => 0,
        };
        row.insert("_comment_count".into(), Value::Int(n));
    }
}

/// `frappe.get_all(doctype, filters, fields, ...)` without permissions: `limit_page_length=0` if not set.
pub async fn run_list(
    env: &mut dyn QueryEnv,
    doctype: &str,
    args: ExecuteArgs,
) -> QueryResult<Vec<Row>> {
    let mut args = args.set("ignore_permissions", Json::Bool(true));
    if args.get("limit_page_length").is_none() {
        args = args.set("limit_page_length", Json::from(0));
    }
    DatabaseQuery { doctype }.execute_dicts(env, &args).await
}

#[cfg(test)]
mod tests {
    use super::super::perm::tests::kt_simple;
    use super::*;
    use indexmap::IndexMap;
    use serde_json::json;

    async fn built(args: ExecuteArgs) -> String {
        let mut env = super::super::testenv::TestEnv::new(vec![kt_simple()]);
        let dq = DatabaseQuery {
            doctype: "KT Simple",
        };
        let p = dq.prepare(&mut env, &args).await.unwrap().unwrap();
        p.query.build().unwrap().0
    }

    #[test]
    fn unknown_kwarg_typeerror() {
        let mut m = Map::new();
        m.insert("fields".into(), json!(["name"]));
        m.insert("docstatus".into(), json!(0));
        m.insert("foo".into(), json!(1));
        assert!(matches!(
            ExecuteArgs::from_kwargs(m),
            Err(QueryError::Raise { exc: ExcType::TypeError, message })
                if message == "DatabaseQuery.execute() got an unexpected keyword argument 'docstatus'"
        ));
    }

    #[tokio::test]
    async fn legacy_arguments_and_comment_count() {
        let a = ExecuteArgs::new()
            .set("fields", json!(["name", "title"]))
            .set("start", json!(2))
            .set("page_length", json!(2))
            .set("order_by", json!("`tabKT Simple`.`creation` desc"))
            .set("with_comment_count", json!("1"));
        assert_eq!(
            built(a).await,
            "SELECT `name`, `title`, `_comments` FROM `tabKT Simple` ORDER BY `creation` DESC LIMIT ? OFFSET ?"
        );
        // An explicit `limit` beats `page_length`; distinct without name: no _comments.
        let a = ExecuteArgs::new()
            .set("fields", json!(["status"]))
            .set("limit", json!(5))
            .set("page_length", json!(2))
            .set("distinct", json!("false"))
            .set("with_comment_count", json!(1));
        assert_eq!(
            built(a).await,
            "SELECT DISTINCT `status` FROM `tabKT Simple` ORDER BY `creation` DESC LIMIT ?"
        );
        // Fields and filters swapped.
        let a = ExecuteArgs::new().set("fields", json!({"status": "Open"}));
        assert_eq!(
            built(a).await,
            "SELECT `name` FROM `tabKT Simple` WHERE `status` = ? ORDER BY `creation` DESC"
        );
    }

    /// G3A-1 (review G3, callers of `cint_big`): LIMIT/OFFSET follow Python's unbounded `cint`. Text of 310..4,300
    /// digits (`float` = inf) used to become 0 (no LIMIT, 200); now it is a literal like pypika's, so MariaDB rejects
    /// it with 1064 like the oracle. More than 4,300 digits: `int()` fails, `float` = inf, `cint` 0 (no LIMIT/OFFSET).
    #[tokio::test]
    async fn long_text_limit_offset() {
        async fn sql(args: ExecuteArgs) -> String {
            let mut env = super::super::testenv::TestEnv::new(vec![kt_simple()]);
            let dq = DatabaseQuery {
                doctype: "KT Simple",
            };
            let p = dq.prepare(&mut env, &args).await.unwrap().unwrap();
            p.query.sql().unwrap().0
        }
        let base = || ExecuteArgs::new().set("fields", json!(["name"]));
        let plain = "SELECT `name` FROM `tabKT Simple` ORDER BY `creation` DESC";
        for n in [310, 400, 4300] {
            let digits = "1".repeat(n);
            assert_eq!(
                sql(base().set("page_length", json!(digits))).await,
                format!("{plain} LIMIT {digits}"),
                "page_length {n} digit"
            );
            assert_eq!(
                sql(base()
                    .set("start", json!(digits))
                    .set("page_length", json!(5)))
                .await,
                format!("{plain} LIMIT 5 OFFSET {digits}"),
                "start {n} digit"
            );
        }
        let digits = "1".repeat(4301);
        assert_eq!(sql(base().set("page_length", json!(digits))).await, plain);
        assert_eq!(
            sql(base()
                .set("start", json!(digits))
                .set("page_length", json!(5)))
            .await,
            format!("{plain} LIMIT ?")
        );
    }

    #[tokio::test]
    async fn falsy_run_after_get_query() {
        let mut env = super::super::testenv::TestEnv::new(vec![kt_simple()]);
        let mut log = Vec::new();
        for run in [json!(false), json!(0), json!(null), json!("")] {
            let a = ExecuteArgs::new()
                .set("fields", json!(["name"]))
                .set("run", run.clone());
            let res = DatabaseQuery {
                doctype: "KT Simple",
            }
            .execute(&mut env, &a, &mut log)
            .await;
            assert!(matches!(res, Err(QueryError::NotRun)), "run={run}");
        }
        // An error from get_query (missing DocType) still beats `if not run: return query`.
        let a = ExecuteArgs::new()
            .set("fields", json!(["name"]))
            .set("run", json!(false));
        let res = DatabaseQuery { doctype: "Nope" }
            .execute(&mut env, &a, &mut log)
            .await;
        assert!(!matches!(res, Err(QueryError::NotRun) | Ok(_)), "{res:?}");
        // Without handling by the caller: the exception escapes to gunicorn.
        let e: karat_core::FrappeError = QueryError::NotRun.into();
        assert!(e.uncaught);
    }

    #[test]
    fn comment_count_per_row() {
        let mut rows: Vec<Row> = vec![IndexMap::new(), IndexMap::new(), IndexMap::new()];
        rows[0].insert("name".into(), Value::from("a"));
        rows[0].insert("_comments".into(), Value::from("[{\"x\":1},{\"y\":2}]"));
        rows[1].insert("_comments".into(), Value::from("{bad"));
        add_comment_count(&mut rows);
        assert_eq!(
            rows[0].keys().collect::<Vec<_>>(),
            ["name", "_comment_count"]
        );
        assert_eq!(rows[0]["_comment_count"], Value::Int(2));
        assert_eq!(rows[1]["_comment_count"], Value::Int(0));
        assert_eq!(rows[2]["_comment_count"], Value::Int(0));
    }
}
