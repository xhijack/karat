//! Cek link balik saat hapus dan cancel (FR-DOC-11, docs/m3/delete.md 2.3–2.5): port
//! `frappe/model/delete_doc.py:get_linked_docs`, `check_if_doc_is_linked`, `get_dynamic_linked_docs`,
//! `check_if_doc_is_dynamically_linked`, `raise_link_exists_exception`, `frappe/model/rename_doc.py:get_link_fields`,
//! `frappe/model/dynamic_links.py:get_dynamic_link_map`/`get_dynamic_links`/`fetch_distinct_link_doctypes`, dan
//! `frappe/model/document.py:check_no_back_links_exist`.
//!
//! - Link statis: tiga query `get_link_fields` dengan SQL sama persis dan **tanpa** `ORDER BY` (urutan pesan mengikuti
//!   rencana query MariaDB, delete.md jebakan 2), di-cache per request seperti `frappe.flags.link_fields`. Delete tidak
//!   memfilter `docstatus`; Cancel hanya perujuk submitted, melewati `amended_from`, dan menghormati atribut dokumen
//!   `ignore_linked_doctypes` (`doc.get(...)`, bukan `flags`: diisi `Document.update` dari body klien atau oleh
//!   controller; semantik Python di [`ignored_for_cancel`] dan [`ignore_contains`]).
//! - Link dinamis: peta dibangun per request dari `select distinct <options>`; oracle menyimpan hasil itu di cache
//!   Redis `dynamic_link_map::<doctype>::<field>` (12 jam) yang di-invalidasi `Document._get_link_doctype` setiap
//!   dokumen ber-Dynamic Link disimpan dengan DocType baru, jadi lewat HTTP hasilnya sama kecuali cache oracle basi
//!   (SQL mentah, insert internal ber-`ignore_links`). Nomor DEV-26 dicadangkan untuk selisih itu dan tidak dipakai
//!   (pembuka `docs/deviations.md`). Delete `docstatus<>2`, Cancel `=1`, Submission Queue + Delete
//!   `status='Queued'`, baris child melaporkan induknya dengan `at Row: <idx>`.
//! - `ignore_links_on_delete` dibaca dari manifest hooks site ([`guard::hooks`]).
//! - Pesan memakai [`karat_core::urls::get_link_to_form`]: spasi di akhir untuk `row` kosong, dua spasi untuk Single.

use crate::{DocState, guard, pyval};
use karat_core::urls::get_link_to_form;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_meta::MetaError;
use serde_json::Value as Json;
use std::collections::HashMap;
use std::sync::Arc;

/// Argumen `method` `get_linked_docs`/`get_dynamic_linked_docs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkMethod {
    Delete,
    Cancel,
}

impl LinkMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            LinkMethod::Delete => "Delete",
            LinkMethod::Cancel => "Cancel",
        }
    }
}

/// Satu baris `get_link_fields(doctype)`: field Link (DocField, Custom Field, atau Property Setter `options`) yang
/// merujuk DocType itu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkField {
    pub parent: String,
    pub fieldname: String,
    pub issingle: bool,
}

/// Satu baris `get_dynamic_links()`: field Dynamic Link beserta field DocType-nya (`options`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DynLinkField {
    pub parent: String,
    pub fieldname: String,
    pub options: String,
}

/// `{"doc", "reference_doctype", "reference_docname"[, "at_position"]}` hasil `get_linked_docs` /
/// `get_dynamic_linked_docs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedDoc {
    pub doc: String,
    pub reference_doctype: String,
    pub reference_docname: String,
    /// `"at Row: <idx>"` untuk baris child Dynamic Link, selain itu kosong.
    pub at_position: String,
}

/// `LinkedDocumentsOverflow`: pencarian ber-`limit` mencapai batasnya.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkedDocumentsOverflow;

/// `frappe.flags.link_fields` (per request).
#[derive(Debug, Default)]
struct LinkFieldsCache(HashMap<String, Arc<Vec<LinkField>>>);

/// `frappe.local.dynamic_link_map` (per request): DocType tujuan -> field Dynamic Link yang pernah merujuknya.
#[derive(Debug, Default, Clone)]
pub struct DynamicLinkMap(pub HashMap<String, Vec<DynLinkField>>);

const VIRTUAL_DOCTYPES_SQL: &str =
    "SELECT `name` FROM `tabDocType` WHERE `is_virtual`=1 ORDER BY `creation` DESC";

const STANDARD_LINK_FIELDS_SQL: &str = "SELECT `tabDocField`.`parent`,`tabDocField`.`fieldname`,`tabDocType`.`issingle` `issingle` \
FROM `tabDocField` JOIN `tabDocType` ON `tabDocField`.`parent`=`tabDocType`.`name` \
WHERE `tabDocField`.`options`=? AND `tabDocField`.`fieldtype`='Link' AND `tabDocType`.`is_virtual`=0 AND `tabDocField`.`is_virtual`=0";

/// `select ... from tabDocField, tabDocType` dan Custom Field (`dynamic_links.py:dynamic_link_queries`).
const DYNAMIC_LINK_QUERIES: [&str; 2] = [
    "select `tabDocField`.parent, `tabDocType`.read_only, `tabDocType`.in_create, `tabDocField`.fieldname, \
`tabDocField`.options from `tabDocField`, `tabDocType` where `tabDocField`.fieldtype='Dynamic Link' and \
`tabDocType`.`name`=`tabDocField`.parent and `tabDocType`.is_virtual = 0 and `tabDocField`.is_virtual = 0 \
order by `tabDocType`.read_only, `tabDocType`.in_create",
    "select `tabCustom Field`.dt as parent, `tabDocType`.read_only, `tabDocType`.in_create, \
`tabCustom Field`.fieldname, `tabCustom Field`.options from `tabCustom Field`, `tabDocType` where \
`tabCustom Field`.fieldtype='Dynamic Link' and `tabDocType`.`name`=`tabCustom Field`.dt \
order by `tabDocType`.read_only, `tabDocType`.in_create",
];

/// `NOT IN (?, ?, ...)` untuk daftar DocType virtual (kosong: tanpa klausa, seperti `if virtual_doctypes:`).
fn not_in_clause(column: &str, n: usize) -> String {
    if n == 0 {
        return String::new();
    }
    let marks = vec!["?"; n].join(",");
    format!(" AND {column} NOT IN ({marks})")
}

/// SQL Custom Field dan Property Setter `get_link_fields` (`rename_doc.py` 486–500) untuk `n` DocType virtual.
fn custom_link_fields_sql(n_virtual: usize) -> (String, String) {
    let cf = format!(
        "SELECT `dt` `parent`,`fieldname`,(SELECT `tabDocType`.`issingle` FROM `tabDocType` WHERE `tabDocType`.`name`=`tabCustom Field`.`dt`) `issingle` \
FROM `tabCustom Field` WHERE `options`=? AND `fieldtype`='Link' AND `is_virtual`=0{}",
        not_in_clause("`dt`", n_virtual)
    );
    let ps = format!(
        "SELECT `doc_type` `parent`,`field_name` `fieldname`,(SELECT `tabDocType`.`issingle` FROM `tabDocType` WHERE `tabDocType`.`name`=`tabProperty Setter`.`doc_type`) `issingle` \
FROM `tabProperty Setter` WHERE `property`='options' AND `value`=? AND NOT `field_name` IS NULL{}",
        not_in_clause("`doc_type`", n_virtual)
    );
    (cf, ps)
}

fn row_str(row: &karat_db::Row, key: &str) -> String {
    row.get(key).map(pyval::cstr).unwrap_or_default()
}

/// `rename_doc.get_link_fields(doctype)`: DocField, lalu Custom Field, lalu Property Setter (urutan DB), di-cache per
/// request.
pub async fn get_link_fields(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Arc<Vec<LinkField>>> {
    if let Some(found) = ctx
        .ext
        .get::<LinkFieldsCache>()
        .and_then(|c| c.0.get(doctype))
    {
        return Ok(found.clone());
    }
    let dt = Value::from(doctype);
    let virtual_doctypes: Vec<Value> = karat_db::sql(&mut ctx.db, VIRTUAL_DOCTYPES_SQL, &[])
        .await?
        .iter()
        .filter_map(|r| r.get("name").cloned())
        .collect();
    let mut out = Vec::new();
    let mut push_rows = |rows: Vec<karat_db::Row>| {
        for r in rows {
            out.push(LinkField {
                parent: row_str(&r, "parent"),
                fieldname: row_str(&r, "fieldname"),
                issingle: r.get("issingle").is_some_and(pyval::truthy),
            });
        }
    };
    push_rows(
        karat_db::sql(
            &mut ctx.db,
            STANDARD_LINK_FIELDS_SQL,
            std::slice::from_ref(&dt),
        )
        .await?,
    );
    let (cf_sql, ps_sql) = custom_link_fields_sql(virtual_doctypes.len());
    let mut params = vec![dt];
    params.extend(virtual_doctypes);
    push_rows(karat_db::sql(&mut ctx.db, &cf_sql, &params).await?);
    push_rows(karat_db::sql(&mut ctx.db, &ps_sql, &params).await?);
    let found = Arc::new(out);
    if ctx.ext.get::<LinkFieldsCache>().is_none() {
        ctx.ext.insert(LinkFieldsCache::default());
    }
    if let Some(cache) = ctx.ext.get_mut::<LinkFieldsCache>() {
        cache.0.insert(doctype.to_owned(), found.clone());
    }
    Ok(found)
}

/// MariaDB 1146 (`ER_NO_SUCH_TABLE`): `frappe.db.TableMissingError`.
fn is_table_missing(e: &karat_db::DbError) -> bool {
    match e {
        karat_db::DbError::Sqlx(sqlx::Error::Database(d)) => d
            .try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>()
            .is_some_and(|m| m.number() == 1146),
        _ => false,
    }
}

/// `get_dynamic_link_map()`: dibangun sekali per request. Single selalu dipetakan ke namanya sendiri; DocType lain ke
/// setiap nilai distinct kolom `options` (`TableMissingError` ditelan).
pub async fn get_dynamic_link_map(ctx: &mut Ctx) -> FrappeResult<Arc<DynamicLinkMap>> {
    if let Some(map) = ctx.ext.get::<Arc<DynamicLinkMap>>() {
        return Ok(map.clone());
    }
    let mut fields = Vec::new();
    for query in DYNAMIC_LINK_QUERIES {
        for r in karat_db::sql(&mut ctx.db, query, &[]).await? {
            fields.push(DynLinkField {
                parent: row_str(&r, "parent"),
                fieldname: row_str(&r, "fieldname"),
                options: row_str(&r, "options"),
            });
        }
    }
    let mut map: HashMap<String, Vec<DynLinkField>> = HashMap::new();
    for df in fields {
        let meta = karat_meta::get_meta(ctx, &df.parent).await?;
        if meta.issingle() {
            map.entry(meta.name.clone()).or_default().push(df);
            continue;
        }
        // `fetch_distinct_link_doctypes`: oracle membaca cache Redis 12 jam (di-invalidasi `_get_link_doctype`),
        // Karat membaca langsung; tanpa cache basi tidak ada selisih (DEV-26 dicadangkan, tidak dipakai; lihat
        // pembuka modul).
        let sql = format!(
            "select distinct {} from {}",
            karat_db::quote_ident(&df.options),
            karat_db::quote_ident(&karat_db::table_name(&df.parent))
        );
        let rows = match karat_db::sql(&mut ctx.db, &sql, &[]).await {
            Ok(rows) => rows,
            Err(e) if is_table_missing(&e) => continue,
            Err(e) => return Err(e.into()),
        };
        for r in rows {
            // Key `None` juga ada di oracle, tetapi tidak pernah sama dengan `doc.doctype`.
            match r.get(&df.options) {
                None | Some(Value::Null) => {}
                Some(v) => map.entry(pyval::cstr(v)).or_default().push(df.clone()),
            }
        }
    }
    let map = Arc::new(DynamicLinkMap(map));
    ctx.ext.insert(map.clone());
    Ok(map)
}

/// `frappe.get_hooks("ignore_links_on_delete")`.
pub async fn ignore_links_on_delete(ctx: &mut Ctx) -> FrappeResult<Vec<String>> {
    let hooks = guard::hooks(ctx).await?;
    Ok(hooks
        .strs("ignore_links_on_delete")
        .into_iter()
        .map(str::to_owned)
        .collect())
}

/// Badan loop baris `get_linked_docs` (delete_doc.py 382–405) untuk satu baris hasil query: `Some((reference_doctype,
/// reference_docname))` bila baris itu menahan hapus/cancel.
#[allow(clippy::too_many_arguments)]
pub fn keep_linked_row(
    method: LinkMethod,
    link_dt: &str,
    doc_doctype: &str,
    doc_name: &Value,
    item_name: &Value,
    item_parent: Option<&Value>,
    item_parenttype: Option<&Value>,
    docstatus: i64,
    ignored: &[String],
) -> Option<(String, String)> {
    // `getattr(item, "parent", None)`, lalu `item.parenttype if item_parent else link_dt`.
    let parent = item_parent.filter(|p| pyval::truthy(p));
    let linked_parent_doctype = match parent {
        Some(_) => item_parenttype.map(pyval::cstr).unwrap_or_default(),
        None => link_dt.to_owned(),
    };
    if ignored.contains(&linked_parent_doctype) {
        return None;
    }
    if method != LinkMethod::Delete && (method != LinkMethod::Cancel || docstatus != 1) {
        return None;
    }
    let reference = parent.unwrap_or(item_name);
    if link_dt == doc_doctype && pyval::py_eq(reference, doc_name) {
        return None;
    }
    Some((linked_parent_doctype, pyval::cstr(reference)))
}

/// Kunci atribut dokumen yang dibaca `get_linked_docs`/`get_dynamic_linked_docs` (`doc.get("ignore_linked_doctypes")`).
pub const IGNORE_LINKED_DOCTYPES: &str = "ignore_linked_doctypes";

/// `ignored_doctypes.update(v)` di `get_linked_docs` (delete_doc.py 339–340, temuan review L2-01): hanya bila `v`
/// truthy. `set.update` mengiterasi `v`: list/tuple -> elemennya (elemen bukan `str` tidak pernah sama dengan nama
/// DocType; list/dict -> `TypeError` unhashable), `str` -> karakternya, dict -> key-nya; nilai lain -> `TypeError`
/// `'<tipe>' object is not iterable` (pesan Python 3.14 di oracle).
pub fn ignored_for_cancel(v: Option<&Value>) -> FrappeResult<Vec<String>> {
    let Some(v) = v.filter(|v| pyval::truthy(v)) else {
        return Ok(Vec::new());
    };
    let type_error = |m: String| FrappeError::new(ExcType::TypeError, m);
    Ok(match v {
        Value::Str(s) | Value::Json(Json::String(s)) => s.chars().map(String::from).collect(),
        Value::Json(Json::Array(items)) => {
            let mut out = Vec::new();
            for item in items {
                match item {
                    Json::String(s) => out.push(s.clone()),
                    Json::Array(_) | Json::Object(_) => {
                        let t = pyval::py_type_name(&Value::Json(item.clone()));
                        return Err(type_error(format!(
                            "cannot use '{t}' as a set element (unhashable type: '{t}')"
                        )));
                    }
                    _ => {}
                }
            }
            out
        }
        Value::Json(Json::Object(map)) => map.keys().cloned().collect(),
        other => {
            return Err(type_error(format!(
                "'{}' object is not iterable",
                pyval::py_type_name(other)
            )));
        }
    })
}

/// `doctype in (doc.get("ignore_linked_doctypes") or [])` di `get_dynamic_linked_docs` (delete_doc.py 432–436, 490):
/// `str` -> substring, list -> keanggotaan elemen, dict -> key; nilai lain -> `TypeError` `argument of type '<tipe>'
/// is not a container or iterable` (Python 3.14).
pub fn ignore_contains(v: Option<&Value>, doctype: &str) -> FrappeResult<bool> {
    let Some(v) = v.filter(|v| pyval::truthy(v)) else {
        return Ok(false);
    };
    Ok(match v {
        Value::Str(s) | Value::Json(Json::String(s)) => s.contains(doctype),
        Value::Json(Json::Array(items)) => items.iter().any(|i| i.as_str() == Some(doctype)),
        Value::Json(Json::Object(map)) => map.contains_key(doctype),
        other => {
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!(
                    "argument of type '{}' is not a container or iterable",
                    pyval::py_type_name(other)
                ),
            ));
        }
    })
}

/// `get_linked_docs(doc, method, limit)` (delete_doc.py 330–411).
pub async fn get_linked_docs(
    ctx: &mut Ctx,
    st: &DocState,
    method: LinkMethod,
    limit: Option<usize>,
) -> FrappeResult<Result<Vec<LinkedDoc>, LinkedDocumentsOverflow>> {
    let doctype = st.doc.doctype.clone();
    let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    let link_fields = get_link_fields(ctx, &doctype).await?;
    let mut ignored: Vec<String> = Vec::new();
    if method == LinkMethod::Cancel {
        ignored.extend(ignored_for_cancel(st.doc.get(IGNORE_LINKED_DOCTYPES))?);
    }
    if method == LinkMethod::Delete {
        ignored.extend(ignore_links_on_delete(ctx).await?);
    }
    let limit = limit.filter(|l| *l > 0);
    let mut linked = Vec::new();
    for lf in link_fields.iter() {
        if ignored.contains(&lf.parent)
            || (lf.fieldname == "amended_from" && method == LinkMethod::Cancel)
        {
            continue;
        }
        let meta = match karat_meta::get_meta(ctx, &lf.parent).await {
            Ok(m) => m,
            // `except frappe.DoesNotExistError: frappe.clear_last_message(); continue`: pesan error meta Karat
            // masih tertunda di error (belum masuk `message_log`), jadi tidak ada yang perlu dibuang.
            Err(MetaError::NotFound { .. }) => continue,
            Err(e) => return Err(e.into()),
        };
        if lf.issingle {
            let rows = karat_db::sql(
                &mut ctx.db,
                "SELECT `value` FROM `tabSingles` WHERE `doctype`=? AND `field`=?",
                &[
                    Value::from(lf.parent.as_str()),
                    Value::from(lf.fieldname.as_str()),
                ],
            )
            .await?;
            let value = rows
                .first()
                .and_then(|r| r.get("value").cloned())
                .unwrap_or(Value::Null);
            if pyval::py_eq(&value, &name) {
                linked.push(LinkedDoc {
                    doc: pyval::cstr(&name),
                    reference_doctype: lf.parent.clone(),
                    reference_docname: lf.parent.clone(),
                    at_position: String::new(),
                });
            }
            continue;
        }
        let mut cols = vec!["`name`", "`docstatus`"];
        if meta.istable() {
            cols.extend(["`parent`", "`parenttype`"]);
        }
        if limit.is_some_and(|l| linked.len() >= l) {
            return Ok(Err(LinkedDocumentsOverflow));
        }
        let sql = format!(
            "SELECT {} FROM {} WHERE {}=?{}",
            cols.join(","),
            karat_db::quote_ident(&karat_db::table_name(&lf.parent)),
            karat_db::quote_ident(&lf.fieldname),
            limit.map(|l| format!(" LIMIT {l}")).unwrap_or_default()
        );
        let rows = karat_db::sql(&mut ctx.db, &sql, std::slice::from_ref(&name)).await?;
        if limit.is_some_and(|l| rows.len() >= l) {
            return Ok(Err(LinkedDocumentsOverflow));
        }
        for item in &rows {
            let docstatus = item
                .get("docstatus")
                .map(crate::docstatus::docstatus_from_value)
                .transpose()?
                .unwrap_or(0);
            let item_name = item.get("name").cloned().unwrap_or(Value::Null);
            if let Some((ref_dt, ref_name)) = keep_linked_row(
                method,
                &lf.parent,
                &doctype,
                &name,
                &item_name,
                item.get("parent"),
                item.get("parenttype"),
                docstatus,
                &ignored,
            ) {
                linked.push(LinkedDoc {
                    doc: pyval::cstr(&name),
                    reference_doctype: ref_dt,
                    reference_docname: ref_name,
                    at_position: String::new(),
                });
            }
        }
    }
    Ok(Ok(linked))
}

/// `DocStatus(x)` untuk nilai mentah `tabSingles` (teks): `int(x)`, `None` -> `TypeError`.
fn singles_docstatus(v: Option<&Value>) -> FrappeResult<i64> {
    match v {
        None | Some(Value::Null) => Err(FrappeError::new(
            ExcType::TypeError,
            "int() argument must be a string, a bytes-like object or a real number, not 'NoneType'",
        )),
        Some(v) => crate::docstatus::docstatus_from_value(v),
    }
}

/// Filter `docstatus` query dinamis (delete_doc.py 469–478): `(klausa, status Queued)`.
pub fn dynamic_filter(method: LinkMethod, parent: &str) -> (&'static str, bool) {
    let queued = parent == "Submission Queue" && method == LinkMethod::Delete;
    let clause = match method {
        LinkMethod::Delete => " AND `docstatus`<>2",
        LinkMethod::Cancel => " AND `docstatus`=1",
    };
    (clause, queued)
}

/// `get_dynamic_linked_docs(doc, method, limit)` (delete_doc.py 424–509).
pub async fn get_dynamic_linked_docs(
    ctx: &mut Ctx,
    st: &DocState,
    method: LinkMethod,
    limit: Option<usize>,
) -> FrappeResult<Result<Vec<LinkedDoc>, LinkedDocumentsOverflow>> {
    let doctype = st.doc.doctype.clone();
    let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    let map = get_dynamic_link_map(ctx).await?;
    let Some(fields) = map.0.get(&doctype) else {
        return Ok(Ok(Vec::new()));
    };
    let on_delete = ignore_links_on_delete(ctx).await?;
    let ignore_linked = st.doc.get(IGNORE_LINKED_DOCTYPES);
    // `dt in get_hooks(...) or (dt in ignore_linked_doctypes and method == "Cancel")`: keanggotaan dievaluasi
    // lebih dulu (juga untuk Delete), jadi nilai yang tidak bisa diiterasi gagal di sini.
    let skip = |dt: &str| -> FrappeResult<bool> {
        Ok(on_delete.iter().any(|d| d == dt)
            || (ignore_contains(ignore_linked, dt)? && method == LinkMethod::Cancel))
    };
    let limit = limit.filter(|l| *l > 0);
    let mut linked = Vec::new();
    for df in fields {
        if limit.is_some_and(|l| linked.len() >= l) {
            return Ok(Err(LinkedDocumentsOverflow));
        }
        if skip(&df.parent)? {
            continue;
        }
        let meta = karat_meta::get_meta(ctx, &df.parent).await?;
        if meta.issingle() {
            let refdoc = crate::load::singles_dict(ctx, &df.parent, false).await?;
            let same = |key: &str, want: &Value| {
                pyval::py_eq(refdoc.get(key).unwrap_or(&Value::Null), want)
            };
            if same(&df.options, &Value::from(doctype.as_str())) && same(&df.fieldname, &name) {
                let docstatus = singles_docstatus(refdoc.get("docstatus"))?;
                let hit = (method == LinkMethod::Delete && docstatus != 2)
                    || (method == LinkMethod::Cancel && docstatus == 1);
                if hit {
                    linked.push(LinkedDoc {
                        doc: pyval::cstr(&name),
                        reference_doctype: df.parent.clone(),
                        reference_docname: df.parent.clone(),
                        at_position: String::new(),
                    });
                }
            }
            continue;
        }
        let mut cols = vec!["`name`", "`docstatus`"];
        if meta.istable() {
            cols.extend(["`parent`", "`parenttype`", "`idx`"]);
        }
        let (docstatus_clause, queued) = dynamic_filter(method, &df.parent);
        let sql = format!(
            "SELECT {} FROM {} WHERE {}=? AND {}=?{}{}{}",
            cols.join(","),
            karat_db::quote_ident(&karat_db::table_name(&df.parent)),
            karat_db::quote_ident(&df.options),
            karat_db::quote_ident(&df.fieldname),
            if queued { " AND `status`='Queued'" } else { "" },
            docstatus_clause,
            limit.map(|l| format!(" LIMIT {l}")).unwrap_or_default()
        );
        let rows = karat_db::sql(
            &mut ctx.db,
            &sql,
            &[Value::from(doctype.as_str()), name.clone()],
        )
        .await?;
        if limit.is_some_and(|l| rows.len() >= l) {
            return Ok(Err(LinkedDocumentsOverflow));
        }
        for refdoc in &rows {
            let docstatus = refdoc
                .get("docstatus")
                .map(crate::docstatus::docstatus_from_value)
                .transpose()?
                .unwrap_or(0);
            let hit = (method == LinkMethod::Delete && docstatus != 2)
                || (method == LinkMethod::Cancel && docstatus == 1);
            if !hit {
                continue;
            }
            let get = |k: &str| refdoc.get(k).map(pyval::cstr).unwrap_or_default();
            let (reference_doctype, reference_docname) = if meta.istable() {
                (get("parenttype"), get("parent"))
            } else {
                (df.parent.clone(), get("name"))
            };
            if skip(&reference_doctype)? {
                continue;
            }
            let at_position = if meta.istable() {
                format!("at Row: {}", get("idx"))
            } else {
                String::new()
            };
            linked.push(LinkedDoc {
                doc: pyval::cstr(&name),
                reference_doctype,
                reference_docname,
                at_position,
            });
        }
    }
    Ok(Ok(linked))
}

/// Teks `raise_link_exists_exception` dari dua tautan yang sudah dibentuk: `{0} {1} is linked with {2} {3} {4}`,
/// dengan `{2}` kosong bila `reference_doctype == reference_docname` (hack Single).
pub fn link_exists_message(
    doctype: &str,
    doc_link: &str,
    reference_doctype: &str,
    reference_docname: &str,
    reference_link: &str,
    row: &str,
) -> String {
    let ref_dt = if reference_doctype == reference_docname {
        ""
    } else {
        reference_doctype
    };
    format!(
        "Cannot delete or cancel because {doctype} {doc_link} is linked with {ref_dt} {reference_link} {row}"
    )
}

/// `raise_link_exists_exception(doc, reference_doctype, reference_docname, row)`: `frappe.throw(...,
/// LinkExistsError)`.
pub fn raise_link_exists_exception(
    ctx: &mut Ctx,
    st: &DocState,
    reference_doctype: &str,
    reference_docname: &str,
    row: &str,
) -> FrappeError {
    let name = st.doc.get("name").map(pyval::cstr).unwrap_or_default();
    let doctype = st.doc.doctype.clone();
    let doc_link = get_link_to_form(ctx, &doctype, Some(&name), Some(&name));
    let reference_link = get_link_to_form(
        ctx,
        reference_doctype,
        Some(reference_docname),
        Some(reference_docname),
    );
    let msg = link_exists_message(
        &doctype,
        &doc_link,
        reference_doctype,
        reference_docname,
        &reference_link,
        row,
    );
    ctx.throw(ExcType::LinkExistsError, msg)
}

/// Hasil tanpa `limit` tidak pernah overflow.
fn unbounded(r: Result<Vec<LinkedDoc>, LinkedDocumentsOverflow>) -> FrappeResult<Vec<LinkedDoc>> {
    r.map_err(|_| FrappeError::internal("LinkedDocumentsOverflow tanpa limit"))
}

/// `check_if_doc_is_linked(doc, method)`: hanya `links[0]` yang dilaporkan.
pub async fn check_if_doc_is_linked(
    ctx: &mut Ctx,
    st: &DocState,
    method: LinkMethod,
) -> FrappeResult<()> {
    let links = unbounded(get_linked_docs(ctx, st, method, None).await?)?;
    match links.first() {
        Some(link) => Err(raise_link_exists_exception(
            ctx,
            st,
            &link.reference_doctype,
            &link.reference_docname,
            "",
        )),
        None => Ok(()),
    }
}

/// `check_if_doc_is_dynamically_linked(doc, method)`.
pub async fn check_if_doc_is_dynamically_linked(
    ctx: &mut Ctx,
    st: &DocState,
    method: LinkMethod,
) -> FrappeResult<()> {
    let links = unbounded(get_dynamic_linked_docs(ctx, st, method, None).await?)?;
    match links.first() {
        Some(link) => Err(raise_link_exists_exception(
            ctx,
            st,
            &link.reference_doctype,
            &link.reference_docname,
            &link.at_position,
        )),
        None => Ok(()),
    }
}

/// `Document.check_no_back_links_exist()` (document.py 1903–1909): setelah `on_cancel`, dilewati bila
/// `flags.ignore_links`.
pub async fn check_no_back_links_exist(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if st.flags.ignore_links {
        return Ok(());
    }
    check_if_doc_is_linked(ctx, st, LinkMethod::Cancel).await?;
    check_if_doc_is_dynamically_linked(ctx, st, LinkMethod::Cancel).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &str) -> Value {
        Value::from(v)
    }

    fn keep(
        method: LinkMethod,
        link_dt: &str,
        item: (&str, Option<&str>, Option<&str>),
        docstatus: i64,
        ignored: &[&str],
    ) -> Option<(String, String)> {
        let ignored: Vec<String> = ignored.iter().map(|x| (*x).to_owned()).collect();
        let parent = item.1.map(Value::from);
        let parenttype = item.2.map(Value::from);
        keep_linked_row(
            method,
            link_dt,
            "KT Simple",
            &s("s1"),
            &s(item.0),
            parent.as_ref(),
            parenttype.as_ref(),
            docstatus,
            &ignored,
        )
    }

    #[test]
    fn delete_tanpa_filter_docstatus_cancel_hanya_submitted() {
        for ds in [0, 1, 2] {
            assert_eq!(
                keep(LinkMethod::Delete, "KT Parent", ("p1", None, None), ds, &[]),
                Some(("KT Parent".into(), "p1".into())),
                "delete docstatus {ds}"
            );
        }
        assert_eq!(
            keep(LinkMethod::Cancel, "KT Parent", ("p1", None, None), 0, &[]),
            None
        );
        assert_eq!(
            keep(LinkMethod::Cancel, "KT Parent", ("p1", None, None), 2, &[]),
            None
        );
        assert_eq!(
            keep(LinkMethod::Cancel, "KT Parent", ("p1", None, None), 1, &[]),
            Some(("KT Parent".into(), "p1".into()))
        );
    }

    #[test]
    fn child_melaporkan_induk_dan_rujukan_diri_dilewati() {
        assert_eq!(
            keep(
                LinkMethod::Delete,
                "KT Types Tag",
                ("row1", Some("t1"), Some("KT Types")),
                0,
                &[]
            ),
            Some(("KT Types".into(), "t1".into()))
        );
        // `parenttype` diabaikan (cek kedua terhadap induk).
        assert_eq!(
            keep(
                LinkMethod::Delete,
                "KT Types Tag",
                ("row1", Some("t1"), Some("KT Types")),
                0,
                &["KT Types"]
            ),
            None
        );
        // Rujukan ke diri sendiri (DocType sama, nama sama).
        assert_eq!(
            keep(LinkMethod::Delete, "KT Simple", ("s1", None, None), 0, &[]),
            None
        );
        assert_eq!(
            keep(LinkMethod::Delete, "KT Simple", ("s2", None, None), 0, &[]),
            Some(("KT Simple".into(), "s2".into()))
        );
        // parent kosong: dianggap bukan child.
        assert_eq!(
            keep(
                LinkMethod::Delete,
                "KT Parent",
                ("p1", Some(""), Some("X")),
                0,
                &[]
            ),
            Some(("KT Parent".into(), "p1".into()))
        );
    }

    #[test]
    fn filter_dinamis() {
        assert_eq!(
            dynamic_filter(LinkMethod::Delete, "KT Types"),
            (" AND `docstatus`<>2", false)
        );
        assert_eq!(
            dynamic_filter(LinkMethod::Cancel, "KT Types"),
            (" AND `docstatus`=1", false)
        );
        assert_eq!(
            dynamic_filter(LinkMethod::Delete, "Submission Queue"),
            (" AND `docstatus`<>2", true)
        );
        assert_eq!(
            dynamic_filter(LinkMethod::Cancel, "Submission Queue"),
            (" AND `docstatus`=1", false)
        );
    }

    #[test]
    fn pesan_link_exists() {
        let a = "<a href=\"u1\">s1</a>";
        let b = "<a href=\"u2\">p1</a>";
        assert_eq!(
            link_exists_message("KT Simple", a, "KT Parent", "p1", b, ""),
            format!("Cannot delete or cancel because KT Simple {a} is linked with KT Parent {b} ")
        );
        // Single: `{2}` kosong, dua spasi.
        assert_eq!(
            link_exists_message("KT Simple", a, "KT Single", "KT Single", b, ""),
            format!("Cannot delete or cancel because KT Simple {a} is linked with  {b} ")
        );
        assert_eq!(
            link_exists_message("KT Simple", a, "KT Types", "t1", b, "at Row: 3"),
            format!(
                "Cannot delete or cancel because KT Simple {a} is linked with KT Types {b} at Row: 3"
            )
        );
    }

    #[test]
    fn sql_custom_field_dengan_dan_tanpa_virtual() {
        let (cf, ps) = custom_link_fields_sql(0);
        assert!(cf.ends_with("`is_virtual`=0"));
        assert!(ps.ends_with("NOT `field_name` IS NULL"));
        let (cf, ps) = custom_link_fields_sql(2);
        assert!(cf.ends_with(" AND `dt` NOT IN (?,?)"));
        assert!(ps.ends_with(" AND `doc_type` NOT IN (?,?)"));
    }

    #[test]
    fn docstatus_single_mentah() {
        assert_eq!(singles_docstatus(Some(&s("1"))).ok(), Some(1));
        assert_eq!(singles_docstatus(Some(&s("0"))).ok(), Some(0));
        assert_eq!(
            singles_docstatus(None).map_err(|e| e.exc).err(),
            Some(ExcType::TypeError)
        );
    }

    /// L2-01: `ignored_doctypes.update(doc.get("ignore_linked_doctypes"))` (oracle Python 3.14).
    #[test]
    fn ignore_linked_doctypes_cancel_statis() {
        use serde_json::json;
        let j = |v: serde_json::Value| Value::Json(v);
        let ok = |v: Option<&Value>| ignored_for_cancel(v).unwrap();
        assert!(ok(None).is_empty());
        for falsy in [
            Value::Null,
            s(""),
            Value::Int(0),
            j(json!([])),
            j(json!({})),
            j(json!(false)),
        ] {
            assert!(ok(Some(&falsy)).is_empty());
        }
        assert_eq!(ok(Some(&j(json!(["KT Ref Doc", 1, null])))), ["KT Ref Doc"]);
        assert_eq!(ok(Some(&s("KT"))), ["K", "T"]);
        assert_eq!(ok(Some(&j(json!({"KT Ref Doc": 1})))), ["KT Ref Doc"]);
        let err = |v: Value| {
            let e = ignored_for_cancel(Some(&v)).unwrap_err();
            assert_eq!(e.exc, ExcType::TypeError);
            e.message
        };
        assert_eq!(err(Value::Int(5)), "'int' object is not iterable");
        assert_eq!(err(Value::Float(1.5)), "'float' object is not iterable");
        assert_eq!(err(j(json!(true))), "'bool' object is not iterable");
        assert_eq!(
            err(j(json!(["a", ["b"]]))),
            "cannot use 'list' as a set element (unhashable type: 'list')"
        );
        assert_eq!(
            err(j(json!([{"b": 1}]))),
            "cannot use 'dict' as a set element (unhashable type: 'dict')"
        );
    }

    /// L2-01: `df.parent in (doc.get("ignore_linked_doctypes") or [])` (oracle Python 3.14).
    #[test]
    fn ignore_linked_doctypes_cancel_dinamis() {
        use serde_json::json;
        let j = |v: serde_json::Value| Value::Json(v);
        let has = |v: &Value, dt: &str| ignore_contains(Some(v), dt).unwrap();
        assert!(!ignore_contains(None, "KT Types").unwrap());
        assert!(!has(&Value::Int(0), "KT Types"));
        assert!(has(&s("xKT Typesx"), "KT Types"));
        assert!(!has(&s("KT"), "KT Types"));
        assert!(has(&j(json!(["KT Types"])), "KT Types"));
        assert!(!has(&j(json!(["KT"])), "KT Types"));
        assert!(has(&j(json!({"KT Types": 0})), "KT Types"));
        let e = ignore_contains(Some(&Value::Int(5)), "KT Types").unwrap_err();
        assert_eq!(
            (e.exc, e.message.as_str()),
            (
                ExcType::TypeError,
                "argument of type 'int' is not a container or iterable"
            )
        );
    }
}
