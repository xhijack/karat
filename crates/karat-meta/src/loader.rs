//! Pemuatan meta dari DB: `Meta.__init__` -> `Document.load_from_db` -> `Meta.process`
//! (`frappe/model/meta.py`, `frappe/model/document.py`). Urutan query sama dengan trace oracle
//! (docs/m1/meta.md §4, query 1–13).

use crate::cast::cast;
use crate::error::MetaError;
use crate::schema;
use crate::sort::sort_fields;
use indexmap::IndexMap;
use karat_core::dateutil::ParseEnv;
use karat_core::meta::value_truthy;
use karat_core::model::{DOCTYPE_TABLE_FIELDS, is_reserved_keyword};
use karat_core::{Ctx, DocMeta, ExcType, MetaRow, Value};
use karat_db::Row;
use sea_query::{Alias, Asterisk, Expr, ExprTrait, Order, Query};

/// `LARGE_TABLE_SIZE_THRESHOLD`.
const LARGE_TABLE_SIZE_THRESHOLD: i64 = 100_000;
/// `LARGE_TABLE_RECENCY_THRESHOLD` (hari).
const LARGE_TABLE_RECENCY_DAYS: i64 = 30;

/// `Meta(doctype)`: muat meta dari DB tanpa cache (`frappe.get_meta(doctype, cached=False)`).
pub async fn load_meta(ctx: &mut Ctx, doctype: &str) -> Result<DocMeta, MetaError> {
    // 1. `frappe.db.get_value("DocType", name, "*", as_dict=True)`.
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT * FROM `tabDocType` WHERE `name` = ? ORDER BY `creation` DESC LIMIT 1",
        &[Value::from(doctype)],
    )
    .await?;
    let Some(row) = rows.into_iter().next() else {
        // STUB S-META-08: special doctypes yang belum ada di DB (hanya saat install) tidak dimuat dari JSON.
        return Err(MetaError::NotFound {
            doctype: "DocType".into(),
            name: doctype.to_owned(),
        });
    };
    // `init_from_dict(d)`: `name` dari DB menimpa nama yang diminta (kolasi DB tidak peka huruf).
    let name = match row.get("name") {
        Some(Value::Str(s)) => s.clone(),
        _ => doctype.to_owned(),
    };
    let mut meta = DocMeta::new(&name);
    meta.attrs = without_doctype(row);

    // 2. `load_children_from_db`: lima child table DocType, `order_by="idx asc"`.
    for (fieldname, child_doctype) in DOCTYPE_TABLE_FIELDS {
        let stmt = Query::select()
            .column(Asterisk)
            .from(Alias::new(karat_db::table_name(child_doctype)))
            .and_where(Expr::col("parent").eq(name.as_str()))
            .and_where(Expr::col("parenttype").eq("DocType"))
            .and_where(Expr::col("parentfield").eq(fieldname))
            .order_by("idx", Order::Asc)
            .to_owned();
        let rows = karat_db::qb::select(&mut ctx.db, &stmt).await?;
        if let Some(list) = meta.child_list_mut(fieldname) {
            for r in rows {
                append_child(
                    list,
                    child_doctype,
                    without_doctype(r),
                    &name,
                    fieldname,
                    None,
                );
            }
        }
    }

    process(ctx, &mut meta).await?;
    if meta.is_special() {
        // `Meta._valid_columns`: special doctype yang tabelnya ada memakai `get_table_columns(self.name)` (QRY-1).
        // Tabel tidak ada (hanya saat install) memberi daftar kosong: rumus field tetap dipakai.
        let cols = schema::table_columns(ctx, &meta.name).await?;
        if !cols.is_empty() {
            meta.table_columns = Some(cols);
        }
    }
    Ok(meta)
}

/// `Meta.process()`.
async fn process(ctx: &mut Ctx, meta: &mut DocMeta) -> Result<(), MetaError> {
    if meta.is_special() {
        // "don't process for special doctypes, prevents circular dependency"
        if meta.name == "DocPerm" {
            add_custom_fields(ctx, meta).await?;
        }
        return Ok(());
    }
    add_custom_fields(ctx, meta).await?;
    apply_property_setters(ctx, meta).await?;
    let fields = std::mem::take(&mut meta.fields);
    meta.fields = sort_fields(fields, meta.get("field_order"))?;
    set_custom_permissions(ctx, meta).await?;
    add_custom_links_and_actions(ctx, meta).await?;
    check_if_large_table(ctx, meta).await?;
    Ok(())
}

/// Baris DB tanpa key `doctype` (`RESERVED_KEYWORDS`: `update(d)` tidak menimpa `doctype`).
fn without_doctype(mut row: Row) -> IndexMap<String, Value> {
    row.shift_remove("doctype");
    row
}

/// `Document.append(key, d)` untuk child DocType: `child.__init__(d)` (`init_valid_columns`) lalu `_init_child`
/// lalu `idx` posisi bila kosong. `valid_columns`: kolom tabel child yang diisi `None` bila tidak ada di `d`
/// (Custom Field yang masuk ke `fields`).
fn append_child(
    list: &mut Vec<MetaRow>,
    child_doctype: &str,
    mut values: IndexMap<String, Value>,
    parent: &str,
    parentfield: &str,
    valid_columns: Option<&[String]>,
) {
    // init_valid_columns
    if values.get("docstatus").is_none_or(Value::is_null) {
        values.insert("docstatus".into(), Value::Int(0));
    }
    if values.get("idx").is_none_or(Value::is_null) {
        values.insert("idx".into(), Value::Int(0));
    }
    if let Some(cols) = valid_columns {
        for c in cols {
            if !values.contains_key(c) {
                values.insert(c.clone(), Value::Null);
            }
        }
    }
    // _init_child
    values.insert("parent".into(), Value::from(parent));
    values.insert("parenttype".into(), Value::from("DocType"));
    values.insert("parentfield".into(), Value::from(parentfield));
    // append: `if not getattr(d, "idx", False): d.idx = len(table)`
    if !value_truthy(values.get("idx")) {
        values.insert("idx".into(), Value::Int(list.len() as i64 + 1));
    }
    list.push(MetaRow::new(child_doctype, values));
}

/// `Meta.add_custom_fields`.
async fn add_custom_fields(ctx: &mut Ctx, meta: &mut DocMeta) -> Result<(), MetaError> {
    if !schema::table_exists(ctx, "Custom Field").await? {
        return Ok(());
    }
    // `order_by="idx"` tanpa arah: query builder v16 memberi DESC (`database/query.py`, [oracle]).
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT * FROM `tabCustom Field` WHERE `dt` = ? ORDER BY `idx` DESC",
        &[Value::from(meta.name.as_str())],
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    // `get_valid_columns()` DocField = kolom tabel (`DOCTYPES_FOR_DOCTYPE`).
    let docfield_columns = schema::table_columns(ctx, "DocField").await?;
    let name = meta.name.clone();
    for r in rows {
        let mut values = without_doctype(r);
        values.insert("is_custom_field".into(), Value::Int(1));
        append_child(
            &mut meta.fields,
            "DocField",
            values,
            &name,
            "fields",
            Some(docfield_columns.as_slice()),
        );
    }
    Ok(())
}

/// `Meta.apply_property_setters`. Urutan `creation DESC`: setter lama diterapkan terakhir.
async fn apply_property_setters(ctx: &mut Ctx, meta: &mut DocMeta) -> Result<(), MetaError> {
    if !schema::table_exists(ctx, "Property Setter").await? {
        return Ok(());
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT * FROM `tabProperty Setter` WHERE `doc_type` = ? ORDER BY `creation` DESC",
        &[Value::from(meta.name.as_str())],
    )
    .await?;
    for ps in rows {
        let text = |k: &str| match ps.get(k) {
            Some(Value::Str(s)) => Some(s.as_str()),
            _ => None,
        };
        let Some(property) = text("property") else {
            continue;
        };
        if is_reserved(property) {
            continue;
        }
        // `cast(property_type, value)`: Date/Datetime/Time lewat `dateutil` dengan jam proses `Ctx`.
        let value = cast(
            text("property_type").unwrap_or(""),
            ps.get("value").unwrap_or(&Value::Null),
            &ParseEnv::from_clock(ctx.clock.as_ref()),
        )?;
        match text("doctype_or_field") {
            Some("DocType") => {
                if DOCTYPE_TABLE_FIELDS.iter().any(|(f, _)| *f == property) {
                    set_table_property(meta, property, &value)?;
                    continue;
                }
                meta.set_attr(property, value);
            }
            Some("DocField") => {
                let target = text("field_name");
                if let Some(d) = meta.fields.iter_mut().find(|d| d.fieldname() == target) {
                    d.set(property, value);
                }
            }
            Some(kind @ ("DocType Link" | "DocType Action" | "DocType State")) => {
                let list = match kind {
                    "DocType Link" => &mut meta.links,
                    "DocType Action" => &mut meta.actions,
                    _ => &mut meta.states,
                };
                let target = text("row_name");
                if let Some(d) = list.iter_mut().find(|d| d.name() == target) {
                    d.set(property, value);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// `key in RESERVED_KEYWORDS` (`model/document.py`: enam nama tetap + `CACHED_PROPERTIES` kelas `Document`):
/// `Document.set` mengabaikannya.
fn is_reserved(key: &str) -> bool {
    is_reserved_keyword(key)
}

/// `Document.set(key, value)` untuk key tabel Meta (`fields`, `permissions`, `actions`, `links`, `states`) dari
/// Property Setter level DocType: list dikosongkan, lalu nilai truthy di-`extend` (`model/document.py:set`,
/// `extend`, `append`, `_init_child`). Nilai Property Setter selalu hasil `cast`: teks non-kosong gagal di
/// `value["doctype"] = doctype` (`TypeError`), nilai lain yang truthy (int, float, tanggal) gagal di
/// `iter(value)` (`raise ValueError` tanpa pesan). Keduanya membuat meta gagal dimuat (500), seperti upstream.
fn set_table_property(meta: &mut DocMeta, property: &str, value: &Value) -> Result<(), MetaError> {
    if let Some(list) = meta.child_list_mut(property) {
        list.clear();
    }
    if !value_truthy(Some(value)) {
        return Ok(());
    }
    Err(match value {
        Value::Str(_) | Value::Json(serde_json::Value::String(_)) => MetaError::Py {
            exc: ExcType::TypeError,
            message: "'str' object does not support item assignment".into(),
        },
        _ => MetaError::Py {
            exc: ExcType::ValueError,
            message: String::new(),
        },
    })
}

/// `Meta.set_custom_permissions`: `permissions` diganti seluruhnya oleh `Custom DocPerm` bila ada.
async fn set_custom_permissions(ctx: &mut Ctx, meta: &mut DocMeta) -> Result<(), MetaError> {
    if meta.istable()
        || matches!(
            meta.name.as_str(),
            "DocType" | "DocField" | "DocPerm" | "Custom DocPerm"
        )
    {
        return Ok(());
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT * FROM `tabCustom DocPerm` WHERE `parent` = ? ORDER BY `creation` ASC",
        &[Value::from(meta.name.as_str())],
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    // `Document(d)` dengan `doctype = "Custom DocPerm"`: bukan child (tanpa `_init_child`). Kolom valid
    // `Custom DocPerm` yang tidak ada di baris diisi `None` oleh upstream; nilai itu hanya terlihat dengan
    // `as_dict(no_nulls=False)`, yang tidak dipakai endpoint M1, jadi tidak ditiru.
    meta.permissions = rows
        .into_iter()
        .map(|r| {
            let mut values = without_doctype(r);
            if values.get("docstatus").is_none_or(Value::is_null) {
                values.insert("docstatus".into(), Value::Int(0));
            }
            if values.get("idx").is_none_or(Value::is_null) {
                values.insert("idx".into(), Value::Int(0));
            }
            MetaRow::new("Custom DocPerm", values)
        })
        .collect();
    Ok(())
}

/// `Meta.add_custom_links_and_actions`.
async fn add_custom_links_and_actions(ctx: &mut Ctx, meta: &mut DocMeta) -> Result<(), MetaError> {
    const SOURCES: [(&str, &str, &str); 3] = [
        (
            "DocType Link",
            "links",
            "SELECT * FROM `tabDocType Link` WHERE `parent` = ? AND `custom` = 1 ORDER BY `creation` DESC",
        ),
        (
            "DocType Action",
            "actions",
            "SELECT * FROM `tabDocType Action` WHERE `parent` = ? AND `custom` = 1 ORDER BY `creation` DESC",
        ),
        (
            "DocType State",
            "states",
            "SELECT * FROM `tabDocType State` WHERE `parent` = ? AND `custom` = 1 ORDER BY `creation` DESC",
        ),
    ];
    let name = meta.name.clone();
    for (child_doctype, fieldname, sql) in SOURCES {
        // `ignore_ddl=True`: kolom `custom` ditambahkan belakangan lewat patch.
        let rows = match karat_db::sql(&mut ctx.db, sql, &[Value::from(name.as_str())]).await {
            Ok(rows) => rows,
            Err(e) if e.is_missing_table_or_column() => Vec::new(),
            Err(e) => return Err(e.into()),
        };
        let order_raw = match meta.get(&format!("{fieldname}_order")) {
            Some(Value::Str(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };
        let Some(list) = meta.child_list_mut(fieldname) else {
            continue;
        };
        for r in rows {
            append_child(
                list,
                child_doctype,
                without_doctype(r),
                &name,
                fieldname,
                None,
            );
        }
        // `order = json.loads(self.get(f"{fieldname}_order") or "[]")`
        let order: Vec<serde_json::Value> = match order_raw {
            Some(raw) => match serde_json::from_str::<serde_json::Value>(&raw)
                .map_err(|e| MetaError::Json(e.to_string()))?
            {
                serde_json::Value::Array(a) => a,
                _ => Vec::new(),
            },
            None => Vec::new(),
        };
        if !order.is_empty() {
            *list = reorder(std::mem::take(list), &order);
        }
    }
    Ok(())
}

/// Urutkan list menurut nama di `order`, sisanya (yang tidak disebut) di belakang dalam urutan semula.
fn reorder(list: Vec<MetaRow>, order: &[serde_json::Value]) -> Vec<MetaRow> {
    // `name_map = {d.name: d for d in ...}`: nama terakhir menang.
    let mut name_map: IndexMap<String, usize> = IndexMap::new();
    for (i, d) in list.iter().enumerate() {
        name_map.insert(d.name().unwrap_or_default().to_owned(), i);
    }
    let mut picked: Vec<usize> = order
        .iter()
        .filter_map(|n| n.as_str())
        .filter_map(|n| name_map.get(n).copied())
        .collect();
    for i in 0..list.len() {
        if !picked.contains(&i) {
            picked.push(i);
        }
    }
    picked
        .into_iter()
        .filter_map(|i| list.get(i).cloned())
        .collect()
}

/// `Meta.check_if_large_table`.
async fn check_if_large_table(ctx: &mut Ctx, meta: &mut DocMeta) -> Result<(), MetaError> {
    meta.is_large_table = Some(false);
    if meta.istable() || !schema::table_exists(ctx, &meta.name).await? {
        return Ok(());
    }
    if schema::estimate_count(ctx, &meta.name).await? <= LARGE_TABLE_SIZE_THRESHOLD {
        return Ok(());
    }
    let stmt = Query::select()
        .column("creation")
        .from(Alias::new(karat_db::table_name(&meta.name)))
        .order_by("creation", Order::Desc)
        .limit(1)
        .to_owned();
    let rows = karat_db::qb::select(&mut ctx.db, &stmt).await?;
    // `datetime.now()` proses Python: waktu lokal kontainer oracle (UTC), bukan zona System Settings.
    let now = ctx.clock.now_utc();
    let threshold = time::PrimitiveDateTime::new(now.date(), now.time())
        - time::Duration::days(LARGE_TABLE_RECENCY_DAYS);
    if let Some(Value::Datetime(recent)) = rows.first().and_then(|r| r.get("creation"))
        && *recent > threshold
    {
        meta.is_large_table = Some(true);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn row(name: &str, idx: i64) -> MetaRow {
        let mut v = IndexMap::new();
        v.insert("name".into(), Value::from(name));
        v.insert("idx".into(), Value::Int(idx));
        MetaRow::new("DocType Link", v)
    }

    #[test]
    fn append_child_mengisi_parent_dan_idx() {
        let mut list = Vec::new();
        let mut v = IndexMap::new();
        v.insert("name".into(), Value::from("cf"));
        v.insert("docstatus".into(), Value::Int(0));
        v.insert("idx".into(), Value::Int(0));
        v.insert("fieldname".into(), Value::from("x"));
        v.insert("is_custom_field".into(), Value::Int(1));
        let cols: Vec<String> = [
            "name",
            "docstatus",
            "parent",
            "parentfield",
            "parenttype",
            "idx",
            "in_filter",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        append_child(&mut list, "DocField", v, "KT", "fields", Some(&cols));
        let keys: Vec<&str> = list[0].values.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "name",
                "docstatus",
                "idx",
                "fieldname",
                "is_custom_field",
                "parent",
                "parentfield",
                "parenttype",
                "in_filter"
            ]
        );
        // idx 0 -> posisi di list.
        assert_eq!(list[0].get_int("idx"), 1);
        assert_eq!(list[0].get_str("parenttype"), Some("DocType"));
        let json = list[0].to_json(true);
        assert!(!json.contains_key("in_filter"));
    }

    #[test]
    fn property_setter_tabel_doctype() {
        let mut meta = DocMeta::new("X");
        meta.links.push(row("l1", 1));
        // Nilai falsy: tabel dikosongkan.
        set_table_property(&mut meta, "links", &Value::from("")).unwrap();
        assert!(meta.links.is_empty());
        meta.links.push(row("l1", 1));
        set_table_property(&mut meta, "links", &Value::Int(0)).unwrap();
        assert!(meta.links.is_empty());
        set_table_property(&mut meta, "links", &Value::Time(time::Duration::ZERO)).unwrap();
        // Teks: TypeError di `value["doctype"] = doctype`.
        let err = set_table_property(&mut meta, "fields", &Value::from("[]")).unwrap_err();
        let MetaError::Py { exc, message } = err else {
            panic!("bukan MetaError::Py");
        };
        assert_eq!(exc, ExcType::TypeError);
        assert_eq!(message, "'str' object does not support item assignment");
        // Bukan iterable: `raise ValueError` tanpa pesan.
        for v in [Value::Int(1), Value::Float(2.5)] {
            let MetaError::Py { exc, message } =
                set_table_property(&mut meta, "permissions", &v).unwrap_err()
            else {
                panic!("bukan MetaError::Py");
            };
            assert_eq!((exc, message.as_str()), (ExcType::ValueError, ""));
        }
        let fe: karat_core::FrappeError = set_table_property(&mut meta, "states", &Value::Int(1))
            .unwrap_err()
            .into();
        assert_eq!(fe.exception_line(), "ValueError");
        assert_eq!(fe.http_status_code(), 500);
    }

    #[test]
    fn reserved_lengkap() {
        for k in [
            "meta",
            "permitted_fieldnames",
            "_weakref",
            "doctype",
            "flags",
        ] {
            assert!(is_reserved(k), "{k}");
        }
        assert!(!is_reserved("label"));
    }

    #[test]
    fn reorder_menurut_links_order() {
        let list = vec![row("a", 1), row("b", 2), row("c", 3)];
        let order = vec![
            serde_json::json!("c"),
            serde_json::json!("x"),
            serde_json::json!("a"),
        ];
        let out = reorder(list, &order);
        let names: Vec<&str> = out.iter().filter_map(MetaRow::name).collect();
        assert_eq!(names, ["c", "a", "b"]);
        // idx tidak ditulis ulang.
        assert_eq!(out[0].get_int("idx"), 3);
    }
}
