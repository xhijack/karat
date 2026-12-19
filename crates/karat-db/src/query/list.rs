//! `frappe/model/qb_query.py:DatabaseQuery.execute` (`frappe.get_list`, `frappe.get_all`, reportview).

use super::engine::{Access, GetQuery, SelectQuery, get_query, require_meta};
use super::env::QueryEnv;
use super::exec::{self, QueryOutput, RunOpts};
use super::py;
use super::{QueryError, QueryMode, QueryResult};
use crate::Row;
use karat_core::{ExcType, Value};
use serde_json::{Map, Value as Json};

/// Nama parameter `DatabaseQuery.execute` dalam urutan signature (`self` tidak termasuk).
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

/// Keyword argument `DatabaseQuery.execute(**kwargs)` (nilai Python hasil `json.loads`/form). Parameter yang
/// tidak diisi memakai default signature.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExecuteArgs(Map<String, Json>);

impl ExecuteArgs {
    pub fn new() -> Self {
        Self::default()
    }

    /// Binding `**kwargs` ke signature: key yang tidak dikenal -> `TypeError` seperti CPython (key pertama
    /// dalam urutan dict), dengan saran `Did you mean '...'?` CPython 3.14 (`Python/ceval.c`, kandidat semua
    /// parameter yang bisa dipakai sebagai keyword termasuk `self`).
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

    /// Isi satu argumen (builder untuk pemanggil Rust, mis. `frappe.get_all`).
    pub fn set(mut self, key: &str, value: Json) -> Self {
        self.0.insert(key.to_owned(), value);
        self
    }

    /// Nilai argumen; `None` = tidak diisi.
    pub fn get(&self, key: &str) -> Option<&Json> {
        self.0.get(key)
    }

    fn truthy(&self, key: &str) -> bool {
        self.0.get(key).is_some_and(py::truthy)
    }
}

/// `DatabaseQuery(doctype)`: meta, kolom tabel, user sesi, dan permission diambil dari [`QueryEnv`].
#[derive(Debug, Clone, Copy)]
pub struct DatabaseQuery<'a> {
    /// Nama DocType seperti diminta (tabel `tab<doctype>`).
    pub doctype: &'a str,
}

/// Hasil persiapan `execute` sampai `frappe.qb.get_query`.
struct Prepared {
    query: SelectQuery,
    with_comment_count: bool,
}

impl DatabaseQuery<'_> {
    /// Bagian `execute` sampai `query = frappe.qb.get_query(**kwargs)`; `Ok(None)` = tabel tidak ada dan
    /// `ignore_ddl` (hasil `[]`).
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
            // STUB S-QUERY-04: DocType virtual memanggil `controller.get_list` (`_handle_virtual_doctype`).
            return Err(QueryError::unsupported(format!(
                "get_list DocType virtual {}",
                self.doctype
            )));
        }

        // Argumen lama: `limit_start`/`start` -> offset, `limit_page_length`/`page_length` -> limit.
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
                // Penyedia permission dibuat pemanggil untuk satu user; `user` lain belum didukung.
                return Err(QueryError::unsupported(format!(
                    "argumen user {u} berbeda dari user penyedia permission"
                )));
            }
            Access::Perm
        };
        let distinct = args.truthy("distinct");
        // `cint(limit)`/`cint(offset)` Python tanpa batas (QRY-3): satu sumber untuk nilai i64 query (saturasi) dan
        // literal LIMIT/OFFSET di bawah. Dulu nilai i64 diambil dari `cint` i64 (`int(s)` gagal di luar i64 lalu
        // `int(float(s))`), sehingga teks 310..4.300 digit (`float` = inf) menjadi 0 dan query berjalan tanpa LIMIT,
        // padahal upstream menulis literalnya dan MariaDB menolak 1064 (G3A-1, review G3: pemanggil `cint_big`).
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
        // pypika menulis LIMIT/OFFSET apa adanya; bilangan Python di atas 2^64-1 ditolak MariaDB saat query
        // dijalankan (1064 `MySQLdb.ProgrammingError` `near '<nilai>...'`, QRY-3). Karat mengirim literal yang
        // sama supaya pesan server sama; `_debug_messages` memuat teks SQL Karat (DEV-19).
        if big_limit.exceeds_u64() || big_offset.exceeds_u64() {
            let text = |p: &karat_core::pystr::PyInt| match p {
                karat_core::pystr::PyInt::Small(i) => i.to_string(),
                karat_core::pystr::PyInt::Big(s) => s.clone(),
            };
            let offset_text = (q.offset != 0).then(|| text(&big_offset));
            let limit_text = if q.limit != 0 {
                text(&big_limit)
            } else {
                // `MAX_LIMIT` bila hanya OFFSET.
                u64::MAX.to_string()
            };
            query.set_literal_limit(limit_text, offset_text);
        }

        // `with_comment_count`: tidak untuk `as_list`, dan baris `distinct` tanpa `name` sendiri bisa mewakili
        // beberapa dokumen.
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

    /// `execute(..., run=0)`: query tanpa dijalankan (`reportview.get_count`). `Ok(None)` bila tabel tidak
    /// ada dan `ignore_ddl`.
    pub async fn get_query(
        &self,
        env: &mut dyn QueryEnv,
        args: &ExecuteArgs,
    ) -> QueryResult<Option<SelectQuery>> {
        Ok(self.prepare(env, args).await?.map(|p| p.query))
    }

    /// `execute(...)`: `query.run(debug, as_dict=not as_list, update)` atau `pluck`, lalu
    /// `_add_comment_count`. Pesan `debug`/error sintaks masuk `log` (`frappe.local.debug_log`).
    ///
    /// `run` falsy (`if not run: return query`, setelah `ignore_ddl` dan `get_query` sehingga error validasi dan
    /// permission tetap menang): [`QueryError::NotRun`]; pemanggil menerjemahkan objek query pypika itu.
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

    /// [`Self::execute`] dengan hasil dict (pemanggil internal tanpa `pluck`/`as_list`).
    pub async fn execute_dicts(
        &self,
        env: &mut dyn QueryEnv,
        args: &ExecuteArgs,
    ) -> QueryResult<Vec<Row>> {
        let mut log = Vec::new();
        match self.execute(env, args, &mut log).await? {
            QueryOutput::Dicts(rows) => Ok(rows),
            _ => Err(QueryError::unsupported(
                "hasil get_list bukan dict (pluck/as_list) untuk pemanggil internal",
            )),
        }
    }
}

/// `_add_comment_count(result)`: `_comments` dibuang, `_comment_count` = panjang list JSON (0 bila bukan
/// list atau JSON rusak) di akhir baris.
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

/// `frappe.get_all(doctype, filters, fields, ...)` tanpa permission: `limit_page_length=0` bila tidak diisi.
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
    fn kwarg_asing_typeerror() {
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
    async fn argumen_lama_dan_comment_count() {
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
        // `limit` eksplisit menang atas `page_length`; distinct tanpa name: tanpa _comments.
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
        // Field dan filter tertukar.
        let a = ExecuteArgs::new().set("fields", json!({"status": "Open"}));
        assert_eq!(
            built(a).await,
            "SELECT `name` FROM `tabKT Simple` WHERE `status` = ? ORDER BY `creation` DESC"
        );
    }

    /// G3A-1 (review G3, pemanggil `cint_big`): LIMIT/OFFSET mengikuti `cint` Python tanpa batas. Teks 310..4.300
    /// digit (`float` = inf) dulu menjadi 0 (tanpa LIMIT, 200); kini literal seperti pypika sehingga MariaDB menolak
    /// 1064 seperti oracle. Lebih dari 4.300 digit: `int()` gagal, `float` = inf, `cint` 0 (tanpa LIMIT/OFFSET).
    #[tokio::test]
    async fn limit_offset_teks_panjang() {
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
    async fn run_falsy_setelah_get_query() {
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
        // Error dari get_query (DocType tidak ada) tetap menang atas `if not run: return query`.
        let a = ExecuteArgs::new()
            .set("fields", json!(["name"]))
            .set("run", json!(false));
        let res = DatabaseQuery { doctype: "Nope" }
            .execute(&mut env, &a, &mut log)
            .await;
        assert!(!matches!(res, Err(QueryError::NotRun) | Ok(_)), "{res:?}");
        // Tanpa penanganan pemanggil: exception lolos ke gunicorn.
        let e: karat_core::FrappeError = QueryError::NotRun.into();
        assert!(e.uncaught);
    }

    #[test]
    fn comment_count_per_baris() {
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
