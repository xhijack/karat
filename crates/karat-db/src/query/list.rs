//! `frappe/model/qb_query.py:DatabaseQuery.execute` (`frappe.get_list`, `frappe.get_all`, reportview).

use super::engine::{Access, GetQuery, SelectQuery, get_query};
use super::py;
use super::{QueryError, QueryMode, QueryResult};
use crate::{Row, Tx};
use karat_core::{DocMeta, ExcType, Value};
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
    /// dalam urutan dict).
    pub fn from_kwargs(kwargs: Map<String, Json>) -> QueryResult<Self> {
        if let Some(k) = kwargs
            .keys()
            .find(|k| !EXECUTE_PARAMS.contains(&k.as_str()))
        {
            return Err(QueryError::raise(
                ExcType::TypeError,
                format!("DatabaseQuery.execute() got an unexpected keyword argument '{k}'"),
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

/// `DatabaseQuery(doctype)` dengan meta dan kolom tabel yang sudah dimuat pemanggil.
#[derive(Debug, Clone, Copy)]
pub struct DatabaseQuery<'a> {
    /// Nama DocType seperti diminta (tabel `tab<doctype>`).
    pub doctype: &'a str,
    pub meta: &'a DocMeta,
    /// `frappe.db.get_table_columns(doctype)` (kosong = tabel tidak ada).
    pub columns: &'a [String],
    /// `frappe.session.user` (dipakai bila argumen `user` kosong).
    pub session_user: &'a str,
}

/// Hasil persiapan `execute` sampai `frappe.qb.get_query`.
struct Prepared {
    query: SelectQuery,
    with_comment_count: bool,
}

impl DatabaseQuery<'_> {
    /// Bagian `execute` sampai `query = frappe.qb.get_query(**kwargs)`; `Ok(None)` = tabel tidak ada dan
    /// `ignore_ddl` (hasil `[]`).
    fn prepare(&self, args: &ExecuteArgs) -> QueryResult<Option<Prepared>> {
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
        if args.truthy("pluck") {
            // STUB S-QUERY-02: `pluck` (hasil list nilai).
            return Err(QueryError::unsupported("argumen pluck pada get_list"));
        }
        if !py::truthy(&fields) {
            fields = Json::Array(vec![Json::String("name".into())]);
        }
        if self.meta.is_virtual() {
            // STUB S-QUERY-02: DocType virtual memanggil `controller.get_list`.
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

        if self.columns.is_empty() {
            if args.truthy("ignore_ddl") {
                return Ok(None);
            }
            // STUB S-QUERY-02: `TableMissingError` (oracle: 500 `ProgrammingError ('DocType', X)`).
            return Err(QueryError::unsupported(format!(
                "get_list tanpa tabel (DocType {})",
                self.doctype
            )));
        }

        let user = match args.get("user") {
            Some(Json::String(u)) if !u.is_empty() => u.as_str(),
            _ => self.session_user,
        };
        let access = if args.truthy("ignore_permissions") {
            Access::Ignore
        } else {
            Access::User(user)
        };
        let distinct = args.truthy("distinct");
        let q = GetQuery {
            doctype: self.doctype,
            meta: self.meta,
            fields: &fields,
            filters: Some(&filters).filter(|f| !f.is_null()),
            or_filters: args.get("or_filters").filter(|f| !f.is_null()),
            order_by: args.get("order_by"),
            group_by: args.get("group_by"),
            limit: karat_core::pystr::cint(&limit),
            offset: karat_core::pystr::cint(&offset),
            distinct,
            access,
            mode: QueryMode::Compat,
            parent_doctype: args.get("parent_doctype"),
        };
        let mut query = get_query(&q)?;
        // pypika menulis LIMIT/OFFSET apa adanya; bilangan Python di atas 2^64-1 ditolak MariaDB saat query
        // dijalankan (1064 `MySQLdb.ProgrammingError` dengan `near '<nilai>...'` dan `_debug_messages` berisi
        // teks SQL, QRY-3).
        if karat_core::pystr::cint_big(&limit).exceeds_u64()
            || karat_core::pystr::cint_big(&offset).exceeds_u64()
        {
            // STUB S-QUERY-02: error sintaks MariaDB untuk LIMIT/OFFSET di luar BIGINT UNSIGNED (kelas MySQLdb
            // dan `_debug_messages`, M2-D8/M2-D12).
            return Err(QueryError::unsupported(
                "LIMIT/OFFSET di atas 18446744073709551615 (MariaDB 1064)",
            ));
        }

        // `with_comment_count`: tidak untuk `as_list`, dan baris `distinct` tanpa `name` sendiri bisa mewakili
        // beberapa dokumen.
        let with_comment_count = args.get("with_comment_count").is_some_and(py::sbool)
            && !args.truthy("as_list")
            && !self.doctype.is_empty()
            && (!distinct || query.selects_own_name);
        if with_comment_count
            && !args.truthy("group_by")
            && self.columns.iter().any(|c| c == "_comments")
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
    pub fn get_query(&self, args: &ExecuteArgs) -> QueryResult<Option<SelectQuery>> {
        Ok(self.prepare(args)?.map(|p| p.query))
    }

    /// `execute(...)`: baris dict (urutan kolom SELECT, nama ganda satu key di posisi pertama).
    pub async fn execute(&self, tx: &mut Tx, args: &ExecuteArgs) -> QueryResult<Vec<Row>> {
        if args.get("run").is_some_and(|r| !py::truthy(r)) {
            // STUB S-QUERY-02: `run=False` mengembalikan objek query pypika ke klien HTTP.
            return Err(QueryError::unsupported("argumen run=0 pada get_list"));
        }
        for key in ["as_list", "debug", "update"] {
            if args.truthy(key) {
                // STUB S-QUERY-02: `as_list` (list of list), `debug` (EXPLAIN ke msgprint), `update`.
                return Err(QueryError::unsupported(format!(
                    "argumen {key} pada get_list"
                )));
            }
        }
        let Some(prepared) = self.prepare(args)? else {
            return Ok(Vec::new());
        };
        let (sql, params) = prepared.query.build()?;
        let mut rows = crate::sql(tx, &sql, &params).await?;
        if prepared.with_comment_count {
            add_comment_count(&mut rows);
        }
        Ok(rows)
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
    tx: &mut Tx,
    doctype: &str,
    meta: &DocMeta,
    columns: &[String],
    args: ExecuteArgs,
) -> QueryResult<Vec<Row>> {
    let mut args = args.set("ignore_permissions", Json::Bool(true));
    if args.get("limit_page_length").is_none() {
        args = args.set("limit_page_length", Json::from(0));
    }
    DatabaseQuery {
        doctype,
        meta,
        columns,
        session_user: "Administrator",
    }
    .execute(tx, &args)
    .await
}

#[cfg(test)]
mod tests {
    use super::super::perm::tests::kt_simple;
    use super::*;
    use indexmap::IndexMap;
    use serde_json::json;

    fn columns() -> Vec<String> {
        [
            "name",
            "creation",
            "title",
            "status",
            "_comments",
            "_assign",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect()
    }

    fn built(args: ExecuteArgs) -> String {
        let m = kt_simple();
        let cols = columns();
        let dq = DatabaseQuery {
            doctype: "KT Simple",
            meta: &m,
            columns: &cols,
            session_user: "Administrator",
        };
        let p = dq.prepare(&args).unwrap().unwrap();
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

    #[test]
    fn argumen_lama_dan_comment_count() {
        let a = ExecuteArgs::new()
            .set("fields", json!(["name", "title"]))
            .set("start", json!(2))
            .set("page_length", json!(2))
            .set("order_by", json!("`tabKT Simple`.`creation` desc"))
            .set("with_comment_count", json!("1"));
        assert_eq!(
            built(a),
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
            built(a),
            "SELECT DISTINCT `status` FROM `tabKT Simple` ORDER BY `creation` DESC LIMIT ?"
        );
        // Field dan filter tertukar.
        let a = ExecuteArgs::new().set("fields", json!({"status": "Open"}));
        assert_eq!(
            built(a),
            "SELECT `name` FROM `tabKT Simple` WHERE `status` = ? ORDER BY `creation` DESC"
        );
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
