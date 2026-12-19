//! Global search (M5 S9, M5-D16 b, FR-JOB-1, gaps G1): `frappe/utils/global_search.py`.
//!
//! - [`update_global_search`] (`update_global_search`, dipanggil `model/document.py:run_post_save_methods`): nilai
//!   dokumen (field `in_global_search` induk dan setiap baris child, `show_name_in_global_search`) di-`LPUSH` ke
//!   `global_search_queue` di Redis **segera**, sebelum commit (`sync_value_in_queue`): nilai dari transaksi yang
//!   di-rollback tetap antre, ditiru. Redis tidak terjangkau: [`sync_value`] langsung ke `__global_search` (MyISAM di
//!   skema frappe, jadi barisnya juga bertahan walau transaksi di-rollback).
//! - [`sync_global_search`] (handler job terjadwal `frappe.utils.global_search.sync_global_search`, cron 15 menit,
//!   dijadwalkan S20): `RPOP` per 1.000 item, dedup per (doctype, name) dengan posisi kemunculan pertama dan nilai
//!   terakhir (`OrderedDict`), lalu satu `INSERT ... ON DUPLICATE KEY UPDATE` per batch (`sync_values`).
//! - [`rebuild_for_doctype`] (dipanggil Customize Form S16 lewat antrean): hapus baris DocType itu lalu bangun ulang
//!   dari `frappe.get_all` induk dan child.
//! - `delete_for_document` sudah ada di jalur hapus (`crate::delete`, DELETE `__global_search` per doctype + name).
//!
//! `published`, `title`, dan `route` untuk DocType website (`hasattr(doc, "is_website_published") and
//! meta.allow_guest_to_view`) hanya berlaku untuk controller `WebsiteGenerator` (Web Page, Blog Post, Help Article,
//! dst.) yang belum di-port: controller itu sendiri D-4 sebelum sampai ke sini (S-DOC-12), jadi `published` selalu 0.

use crate::DocState;
use crate::pyval;
use indexmap::IndexMap;
use karat_core::cache::CacheError;
use karat_core::model::NO_VALUE_FIELDS;
use karat_core::{Ctx, DocMeta, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};

/// Kunci list Redis antrean (tanpa prefix DB).
pub const QUEUE: &str = "global_search_queue";

/// `frappe.db.VARCHAR_LEN`: batas `title`/`route`.
pub const VARCHAR_LEN: usize = 140;

/// Ukuran batch `RPOP` [`sync_global_search`] (`islice(item_generator, 1000)`).
const SYNC_BATCH: usize = 1000;

/// Satu field global search (`Meta.get_global_search_fields`): DocField `in_global_search` = 1 bukan
/// `no_value_fields`, ditambah `frappe._dict(fieldtype="Data", fieldname="name", label="Name")` bila
/// `show_name_in_global_search`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchField {
    pub fieldname: String,
    /// `None` bila DocField tanpa label (`field.label + " : "` lalu `TypeError`, lihat [`get_formatted_value`]).
    pub label: Option<String>,
    pub fieldtype: String,
}

/// `Meta.get_global_search_fields()` (`model/meta.py:247-253`).
pub fn get_global_search_fields(meta: &DocMeta) -> Vec<SearchField> {
    let mut out: Vec<SearchField> = meta
        .fields
        .iter()
        .filter(|f| f.get_int("in_global_search") == 1)
        .filter(|f| !NO_VALUE_FIELDS.contains(&f.fieldtype()))
        .map(|f| SearchField {
            fieldname: f.fieldname().unwrap_or_default().to_owned(),
            label: f.get_str("label").map(str::to_owned),
            fieldtype: f.fieldtype().to_owned(),
        })
        .collect();
    if meta.truthy("show_name_in_global_search") {
        out.push(SearchField {
            fieldname: "name".to_owned(),
            label: Some("Name".to_owned()),
            fieldtype: "Data".to_owned(),
        });
    }
    out
}

/// `frappe.local.conf.get("disable_global_search")` truthy.
pub fn disabled(ctx: &Ctx) -> bool {
    ctx.site
        .config
        .get("disable_global_search")
        .is_some_and(karat_core::pystr::truthy)
}

/// `str(td)` Python untuk `datetime.timedelta` (`H:MM:SS[.ffffff]`, diawali `N day[s], ` bila hari bukan nol).
fn py_str_timedelta(td: time::Duration) -> String {
    const DAY_US: i128 = 86_400_000_000;
    let total = td.whole_microseconds();
    let days = total.div_euclid(DAY_US);
    let rest = total.rem_euclid(DAY_US);
    let (secs, us) = (rest / 1_000_000, rest % 1_000_000);
    let mut s = format!("{}:{:02}:{:02}", secs / 3600, secs % 3600 / 60, secs % 60);
    if us != 0 {
        s.push_str(&format!(".{us:06}"));
    }
    if days != 0 {
        let plural = if days.abs() != 1 { "s" } else { "" };
        s = format!("{days} day{plural}, {s}");
    }
    s
}

/// `str(value)` Python untuk nilai dokumen.
fn py_str(v: &Value) -> FrappeResult<String> {
    Ok(match v {
        Value::Time(td) => py_str_timedelta(*td),
        Value::Json(j @ (Json::Array(_) | Json::Object(_))) => {
            pyval::py_repr_json(j).ok_or_else(|| {
                // `repr` str non-ASCII di dalam list/dict belum di-port (field JSON ber-`in_global_search`, tidak ada di
                // DocType yang bisa disimpan Karat); bukan respons hardcode, galat internal yang terlihat (500).
                FrappeError::internal("str(list/dict) berisi teks non-ASCII untuk global search")
            })?
        }
        other => pyval::cstr(other),
    })
}

/// `(?s)<[\s]*(script|style).*?</\1>` dibuang (`HTML_TAGS_PATTERN` global_search, peka huruf).
fn strip_script_style(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let bytes = s.as_bytes();
    while i < s.len() {
        if bytes[i] == b'<' {
            let after_ws = s[i + 1..].trim_start_matches(karat_core::pystr::is_py_space);
            let ws_len = s.len() - (i + 1) - after_ws.len();
            let tag = ["script", "style"]
                .into_iter()
                .find(|t| after_ws.starts_with(t));
            if let Some(tag) = tag {
                let body_start = i + 1 + ws_len + tag.len();
                let close = format!("</{tag}>");
                if let Some(off) = s[body_start..].find(&close) {
                    i = body_start + off + close.len();
                    continue;
                }
            }
        }
        let ch_len = s[i..].chars().next().map_or(1, char::len_utf8);
        out.push_str(&s[i..i + ch_len]);
        i += ch_len;
    }
    out
}

/// `utils/__init__.py:strip_html_tags` (`re.compile(r"\<[^>]*\>").sub("", text)`).
fn strip_html_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        match rest[start..].find('>') {
            Some(end) => {
                out.push_str(&rest[..start]);
                rest = &rest[start + end + 1..];
            }
            None => break,
        }
    }
    out.push_str(rest);
    out
}

/// `get_formatted_value(value, field)` (`global_search.py:362-374`): Text/Text Editor di-unescape HTML, blok
/// script/style dibuang, spasi diringkas (`" ".join(value.split())`); lalu `field.label + " : " +
/// strip_html_tags(str(value))`.
pub fn get_formatted_value(value: &Value, field: &SearchField) -> FrappeResult<String> {
    let mut text = py_str(value)?;
    if matches!(field.fieldtype.as_str(), "Text" | "Text Editor") {
        let Value::Str(s) = value else {
            // `html.unescape(value)` untuk bukan-str: `'&' not in s` gagal.
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!(
                    "argument of type '{}' is not iterable",
                    pyval::py_type_name(value)
                ),
            ));
        };
        let unescaped = karat_core::html::unescape_html(s);
        let stripped = strip_script_style(&unescaped);
        text = stripped
            .split(karat_core::pystr::is_py_space)
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
    }
    let Some(label) = &field.label else {
        return Err(FrappeError::new(
            ExcType::TypeError,
            "unsupported operand type(s) for +: 'NoneType' and 'str'",
        ));
    };
    Ok(format!("{label} : {}", strip_html_tags(&text)))
}

fn truthy_field(doc: &karat_core::Document, fieldname: &str) -> bool {
    doc.get(fieldname).is_some_and(pyval::truthy)
}

/// Nilai antrean untuk dokumen ini (`dict(doctype, name, content, published, title, route)`), atau `None` bila
/// dilewati (`docstatus > 1`, `enabled` 0, `disabled`) atau tanpa isi.
pub fn global_search_value(st: &DocState) -> FrappeResult<Option<Json>> {
    let doc = &st.doc;
    let meta = st.meta();
    let docstatus = match doc.get("docstatus") {
        Some(Value::Int(n)) => *n,
        Some(Value::Float(f)) => *f as i64,
        _ => 0,
    };
    if docstatus > 1
        || (meta.has_field("enabled") && !truthy_field(doc, "enabled"))
        || truthy_field(doc, "disabled")
    {
        return Ok(None);
    }
    let mut content = Vec::new();
    for field in get_global_search_fields(meta) {
        if let Some(v) = doc.get(&field.fieldname).filter(|v| pyval::truthy(v)) {
            content.push(get_formatted_value(v, &field)?);
        }
    }
    let name = doc.get("name").cloned().unwrap_or(Value::Null);
    for table in meta.table_fields(false) {
        let fieldname = table.fieldname().unwrap_or_default();
        let Some(rows) = doc.children.get(fieldname) else {
            continue;
        };
        if rows.is_empty() {
            continue;
        }
        let child_meta = st.metas.meta_of(table.options().unwrap_or_default())?;
        let child_fields = get_global_search_fields(child_meta);
        for d in rows {
            let parent = d.get("parent").cloned().unwrap_or(Value::Null);
            if !pyval::py_eq(&parent, &name) {
                continue;
            }
            for field in &child_fields {
                if let Some(v) = d.get(&field.fieldname).filter(|v| pyval::truthy(v)) {
                    content.push(get_formatted_value(v, field)?);
                }
            }
        }
    }
    if content.is_empty() {
        return Ok(None);
    }
    // `cstr(doc.get_title())`: `self.get(self.meta.get_title_field()) or ""`.
    let title = doc
        .get(&meta.title_field())
        .filter(|v| pyval::truthy(v))
        .map(pyval::cstr)
        .unwrap_or_default();
    let title: String = title.chars().take(VARCHAR_LEN).collect();
    let route = doc.get("route").map_or(Json::Null, Value::to_json);
    let mut value = Map::new();
    value.insert("doctype".into(), Json::String(doc.doctype.clone()));
    value.insert("name".into(), name.to_json());
    value.insert("content".into(), Json::String(content.join(" ||| ")));
    value.insert("published".into(), Json::from(0));
    value.insert("title".into(), Json::String(title));
    value.insert("route".into(), route);
    Ok(Some(Json::Object(value)))
}

/// `update_global_search(doc)` (`global_search.py:244-288`).
pub async fn update_global_search(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if disabled(ctx) {
        return Ok(());
    }
    match global_search_value(st)? {
        Some(value) => sync_value_in_queue(ctx, &value).await,
        None => Ok(()),
    }
}

/// `sync_value_in_queue(value)` (`global_search.py:444-451`): `frappe.cache.lpush("global_search_queue",
/// json.dumps(value))`; `redis.exceptions.ConnectionError` -> [`sync_value`]. Galat Redis lain diteruskan.
pub async fn sync_value_in_queue(ctx: &mut Ctx, value: &Json) -> FrappeResult<()> {
    let text = karat_core::json::py_json_dumps(value);
    match ctx.site.cache.lpush_raw(QUEUE, &text).await {
        Ok(_) => Ok(()),
        Err(CacheError::Connection(e)) => {
            tracing::warn!(error = %e, "Redis Karat tidak terjangkau: global search disinkronkan langsung");
            sync_value(ctx, value).await
        }
        Err(e) => Err(FrappeError::from(e)),
    }
}

/// Nilai kolom dari dict antrean (`value["doctype"]`, dst.; key hilang -> `KeyError`).
fn column(value: &Json, key: &str) -> FrappeResult<Value> {
    value
        .get(key)
        .map(pyval::from_json)
        .ok_or_else(|| FrappeError::new(ExcType::KeyError, format!("'{key}'")))
}

/// `sync_value(value)` (`global_search.py:454-496`, cabang mariadb): satu baris `INSERT ... ON DUPLICATE KEY
/// UPDATE` di transaksi pemanggil.
pub async fn sync_value(ctx: &mut Ctx, value: &Json) -> FrappeResult<()> {
    let cols: Vec<Value> = ["doctype", "name", "content", "published", "title", "route"]
        .iter()
        .map(|k| column(value, k))
        .collect::<FrappeResult<_>>()?;
    let mut params = cols.clone();
    params.extend_from_slice(&cols[2..]);
    karat_db::sql(
        &mut ctx.db,
        "INSERT INTO `__global_search` (`doctype`, `name`, `content`, `published`, `title`, `route`) \
         VALUES (?, ?, ?, ?, ?, ?) ON DUPLICATE key UPDATE `content`=?, `published`=?, `title`=?, `route`=?",
        &params,
    )
    .await?;
    Ok(())
}

/// `_get_deduped_search_item_values(items)`: urutan kemunculan pertama per (doctype, name), nilai terakhir
/// (`tuple(item_dict.values())`, urutan key JSON item).
fn dedupe(items: &[String]) -> FrappeResult<Vec<Vec<Value>>> {
    let mut out: IndexMap<(String, String), Vec<Value>> = IndexMap::new();
    for item in items {
        let parsed: Json = serde_json::from_str(item)
            .map_err(|e| FrappeError::new(ExcType::JSONDecodeError, e.to_string()))?;
        let Json::Object(map) = &parsed else {
            return Err(FrappeError::new(
                ExcType::TypeError,
                "list indices must be integers or slices, not str",
            ));
        };
        let key_part = |k: &str| -> FrappeResult<String> {
            map.get(k)
                .map(karat_core::json::py_json_dumps)
                .ok_or_else(|| FrappeError::new(ExcType::KeyError, format!("'{k}'")))
        };
        let key = (key_part("doctype")?, key_part("name")?);
        let values: Vec<Value> = map.values().map(pyval::from_json).collect();
        out.insert(key, values);
    }
    Ok(out.into_values().collect())
}

/// `sync_values(values)` cabang mariadb: `INSERT INTO __global_search (doctype, name, content, published, title,
/// route) VALUES ... ON DUPLICATE KEY UPDATE content=VALUES(content), ...` (pypika, satu query per batch).
async fn sync_values(ctx: &mut Ctx, values: &[Vec<Value>]) -> FrappeResult<()> {
    if values.is_empty() {
        return Ok(());
    }
    let mut sql = String::from(
        "INSERT INTO `__global_search`(`doctype`,`name`,`content`,`published`,`title`,`route`) VALUES ",
    );
    let mut params = Vec::new();
    for (i, row) in values.iter().enumerate() {
        if i > 0 {
            sql.push(',');
        }
        sql.push('(');
        sql.push_str(&vec!["?"; row.len()].join(","));
        sql.push(')');
        params.extend(row.iter().cloned());
    }
    sql.push_str(
        " ON DUPLICATE KEY UPDATE `content`=VALUES(`content`),`published`=VALUES(`published`),\
         `title`=VALUES(`title`),`route`=VALUES(`route`)",
    );
    karat_db::sql(&mut ctx.db, &sql, &params).await?;
    Ok(())
}

/// `sync_global_search()` (`global_search.py:377-395`): `RPOP global_search_queue` sampai kosong, per 1.000 item
/// didedup lalu [`sync_values`]. Jumlah item yang diambil dari antrean.
pub async fn sync_global_search(ctx: &mut Ctx) -> FrappeResult<usize> {
    let mut total = 0;
    loop {
        let mut batch = Vec::new();
        while batch.len() < SYNC_BATCH {
            match ctx
                .site
                .cache
                .rpop_raw(QUEUE)
                .await
                .map_err(FrappeError::from)?
            {
                Some(item) => batch.push(item),
                None => break,
            }
        }
        if batch.is_empty() {
            return Ok(total);
        }
        total += batch.len();
        let values = dedupe(&batch)?;
        sync_values(ctx, &values).await?;
    }
}

/// Filter `_get_filters()` [`rebuild_for_doctype`]: `docstatus != 2`, `enabled = 1`, `disabled = 0`.
fn rebuild_where(meta: &DocMeta) -> String {
    let mut w = String::from("`docstatus` != 2");
    if meta.has_field("enabled") {
        w.push_str(" AND `enabled` = 1");
    }
    if meta.has_field("disabled") {
        w.push_str(" AND `disabled` = 0");
    }
    w
}

/// `get_selected_fields(meta, global_search_fields)`.
fn get_selected_fields(meta: &DocMeta, fields: &[SearchField]) -> Vec<String> {
    let mut out: Vec<String> = fields.iter().map(|f| f.fieldname.clone()).collect();
    if meta.istable() {
        out.push("parent".to_owned());
    } else if !out.iter().any(|f| f == "name") {
        out.push("name".to_owned());
    }
    if meta.has_field("is_website_published") {
        out.push("is_website_published".to_owned());
    }
    out
}

/// `ORDER BY` bawaan `frappe.get_all` (`DatabaseQuery`: `sort_field`/`sort_order` meta, bawaan `creation desc`).
fn default_order(meta: &DocMeta) -> String {
    let field = meta
        .get_str("sort_field")
        .filter(|s| !s.is_empty())
        .unwrap_or("creation");
    let order = meta
        .get_str("sort_order")
        .filter(|s| !s.is_empty())
        .unwrap_or("DESC");
    format!("{} {order}", karat_db::quote_ident(field))
}

fn select_sql(meta: &DocMeta, fields: &[String], extra_where: &str) -> String {
    let cols: Vec<String> = fields.iter().map(|f| karat_db::quote_ident(f)).collect();
    format!(
        "SELECT {} FROM {} WHERE {}{} ORDER BY {}",
        cols.join(", "),
        karat_db::quote_ident(&karat_db::table_name(&meta.name)),
        rebuild_where_or_child(meta),
        extra_where,
        default_order(meta)
    )
}

fn rebuild_where_or_child(meta: &DocMeta) -> String {
    if meta.istable() {
        "`docstatus` != 2".to_owned()
    } else {
        rebuild_where(meta)
    }
}

/// `rebuild_for_doctype(doctype)` (`global_search.py:67-153`).
pub fn rebuild_for_doctype<'a>(
    ctx: &'a mut Ctx,
    doctype: &'a str,
) -> karat_core::BoxFuture<'a, FrappeResult<()>> {
    Box::pin(async move {
        if disabled(ctx) {
            return Ok(());
        }
        let meta = karat_meta::get_meta(ctx, doctype).await?;
        if meta.issingle() {
            return Ok(());
        }
        if meta.istable() {
            let parents = karat_db::sql(
                &mut ctx.db,
                "SELECT `parent` FROM `tabDocField` WHERE `fieldtype` IN ('Table', 'Table MultiSelect') \
                 AND `options` = ? ORDER BY `creation` DESC",
                &[Value::from(doctype)],
            )
            .await?;
            for p in parents {
                let parent = p.get("parent").map(pyval::cstr).unwrap_or_default();
                rebuild_for_doctype(ctx, &parent).await?;
            }
            return Ok(());
        }
        karat_db::sql(
            &mut ctx.db,
            "DELETE FROM `__global_search` WHERE `doctype` = ?",
            &[Value::from(doctype)],
        )
        .await?;
        let parent_fields = get_global_search_fields(&meta);
        let fieldnames = get_selected_fields(&meta, &parent_fields);
        let records = karat_db::sql(&mut ctx.db, &select_sql(&meta, &fieldnames, ""), &[]).await?;
        // get_children_data: parent -> (child doctype -> baris), urutan kemunculan.
        let mut children: IndexMap<String, IndexMap<String, Vec<karat_db::Row>>> = IndexMap::new();
        let mut child_fields: IndexMap<String, Vec<SearchField>> = IndexMap::new();
        for table in meta.table_fields(false) {
            let child = table.options().unwrap_or_default().to_owned();
            let child_meta = karat_meta::get_meta(ctx, &child).await?;
            let fields = get_global_search_fields(&child_meta);
            if fields.is_empty() {
                continue;
            }
            child_fields.entry(child.clone()).or_insert(fields.clone());
            let names = get_selected_fields(&child_meta, &fields);
            let rows = karat_db::sql(
                &mut ctx.db,
                &select_sql(&child_meta, &names, " AND `parenttype` = ?"),
                &[Value::from(doctype)],
            )
            .await?;
            for r in rows {
                let parent = r.get("parent").map(pyval::cstr).unwrap_or_default();
                children
                    .entry(parent)
                    .or_default()
                    .entry(child.clone())
                    .or_default()
                    .push(r);
            }
        }
        let mut rows_out: Vec<Vec<Value>> = Vec::new();
        for doc in &records {
            let mut content = Vec::new();
            for field in &parent_fields {
                if let Some(v) = doc.get(&field.fieldname).filter(|v| pyval::truthy(v)) {
                    content.push(get_formatted_value(v, field)?);
                }
            }
            let name = doc.get("name").cloned().unwrap_or(Value::Null);
            if let Some(per_child) = children.get(&pyval::cstr(&name)) {
                for (child_doctype, recs) in per_child {
                    for field in child_fields.get(child_doctype).into_iter().flatten() {
                        for r in recs {
                            if let Some(v) = r.get(&field.fieldname).filter(|v| pyval::truthy(v)) {
                                content.push(get_formatted_value(v, field)?);
                            }
                        }
                    }
                }
            }
            if content.is_empty() {
                continue;
            }
            rows_out.push(vec![
                Value::from(doctype),
                Value::Str(pyval::cstr(&name)),
                Value::Str(content.join(" ||| ")),
                Value::Int(0),
                Value::Str(String::new()),
                Value::Str(String::new()),
            ]);
        }
        // insert_values_for_multiple_docs: batch 50.000 baris, `ON DUPLICATE KEY UPDATE ... VALUE(...)`.
        for batch in rows_out.chunks(50_000) {
            sync_values(ctx, batch).await?;
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(label: Option<&str>, fieldtype: &str) -> SearchField {
        SearchField {
            fieldname: "f".into(),
            label: label.map(str::to_owned),
            fieldtype: fieldtype.into(),
        }
    }

    #[test]
    fn formatted_value_seperti_get_formatted_value() {
        let f = field(Some("Title"), "Data");
        assert_eq!(
            get_formatted_value(&Value::from("a <b>x</b>"), &f).unwrap(),
            "Title : a x"
        );
        assert_eq!(
            get_formatted_value(&Value::Int(5), &f).unwrap(),
            "Title : 5"
        );
        assert_eq!(
            get_formatted_value(&Value::Float(2.0), &f).unwrap(),
            "Title : 2.0"
        );
        let t = field(Some("Description"), "Text Editor");
        let html = "<div>Halo&nbsp;&amp;\n  dunia</div><script type=\"x\">alert(1)</script>< style>p{}</style>!";
        assert_eq!(
            get_formatted_value(&Value::from(html), &t).unwrap(),
            "Description : Halo & dunia!"
        );
        // Tag tidak tertutup: `strip_html_tags` tidak membuang apa-apa sesudah `<` terakhir.
        assert_eq!(
            get_formatted_value(&Value::from("a < b"), &f).unwrap(),
            "Title : a < b"
        );
        let e = get_formatted_value(&Value::from("x"), &field(None, "Data")).unwrap_err();
        assert_eq!(e.exc, ExcType::TypeError);
        let e = get_formatted_value(&Value::Int(1), &t).unwrap_err();
        assert_eq!(e.exc, ExcType::TypeError);
        assert!(e.message.contains("'int'"), "{}", e.message);
    }

    #[test]
    fn timedelta_str_python() {
        let d = |s: i64, us: i64| time::Duration::seconds(s) + time::Duration::microseconds(us);
        assert_eq!(py_str_timedelta(d(3661, 0)), "1:01:01");
        assert_eq!(py_str_timedelta(d(90_000, 5)), "1 day, 1:00:00.000005");
        assert_eq!(py_str_timedelta(d(-1, 0)), "-1 day, 23:59:59");
        assert_eq!(py_str_timedelta(d(2 * 86_400, 0)), "2 days, 0:00:00");
    }

    #[test]
    fn dedupe_posisi_pertama_nilai_terakhir() {
        let items = vec![
            r#"{"doctype": "ToDo", "name": "a", "content": "1", "published": 0, "title": "", "route": null}"#
                .to_owned(),
            r#"{"doctype": "ToDo", "name": "b", "content": "2", "published": 0, "title": "", "route": null}"#
                .to_owned(),
            r#"{"doctype": "ToDo", "name": "a", "content": "3", "published": 0, "title": "", "route": null}"#
                .to_owned(),
        ];
        let out = dedupe(&items).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[0][1], Value::from("a"));
        assert_eq!(out[0][2], Value::from("3"));
        assert_eq!(out[1][2], Value::from("2"));
        assert_eq!(out[0][5], Value::Null);
        assert!(dedupe(&["[1]".to_owned()]).is_err());
        assert!(dedupe(&["{\"doctype\": \"x\"}".to_owned()]).is_err());
    }

    /// Ctx Administrator atas site uji dengan prefix cache acak (aturan A9, K-M5-9: antrean `global_search_queue`
    /// tidak dibagi dengan uji lain atau proses Karat di DB yang sama). `None` bila DB/Redis tidak tersedia.
    async fn db_ctx() -> Option<Ctx> {
        db_ctx_with(&[]).await
    }

    async fn db_ctx_with(conf: &[(&str, Json)]) -> Option<Ctx> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.ok()?;
        let prefix = format!(
            "karat_test_s09_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_nanos()
        );
        let cache = karat_core::cache::SiteCache::new(site.cache.backend().clone(), &prefix);
        if !cache.ping().await {
            return None;
        }
        // A9 di jalur gagal (G3-fix-b): kunci prefix dibuang saat `Ctx` di-drop, juga bila uji panik.
        let a9 = crate::error_log::tests::A9Keys::for_site(&site.config, &prefix);
        let mut config = site.config.clone();
        for (k, v) in conf {
            config.0.insert((*k).to_owned(), v.clone());
        }
        let site = std::sync::Arc::new(karat_core::Site::new(
            site.name.clone(),
            config,
            site.pool.clone(),
            cache,
            site.epochs.clone(),
        ));
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .ok()?;
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::for_test("POST", "/api/method/frappe.client.insert", &[]),
            std::sync::Arc::new(karat_core::SystemClock),
            ss,
        );
        ctx.set_user("Administrator", Some("System User".into()));
        ctx.ext.insert(a9);
        Some(ctx)
    }

    /// K32 L1a-21 dibalik (M5 S9, M5-D16 b): simpan KT Search Parent (`title` dan child `KT Search Row.note`
    /// ber-`in_global_search`, fixture v4) kini berhasil dan mengantrekan `json.dumps(value)` ke
    /// `global_search_queue` sebelum commit; nilai tetap antre sesudah rollback (ditiru), lalu `sync_global_search`
    /// memindahkannya ke `__global_search` (MyISAM, bertahan walau rollback). Baris dan kunci uji dibersihkan.
    #[tokio::test]
    async fn update_global_search_antre_sebelum_commit_db() {
        let Some(mut ctx) = db_ctx().await else {
            eprintln!("KARAT_TEST_SITES atau Redis Karat tidak tersedia, dilewati");
            return;
        };
        let cache = ctx.site.cache.clone();
        let Json::Object(doc) = serde_json::json!({"doctype": "KT Search Parent", "title": "e2e-s09-gs",
            "rows": [{"note": "e2e-s09-n1"}, {"note": ""}, {"note": "é"}]})
        else {
            unreachable!()
        };
        let mut st = DocState::from_dict(&mut ctx, doc).await.unwrap();
        crate::lifecycle::insert(&mut ctx, &mut st).await.unwrap();
        let name = pyval::cstr(st.doc.get("name").unwrap());
        let want = format!(
            "{{\"doctype\": \"KT Search Parent\", \"name\": \"{name}\", \"content\": \"Title : e2e-s09-gs ||| \
             Note : e2e-s09-n1 ||| Note : \\u00e9\", \"published\": 0, \"title\": \"e2e-s09-gs\", \"route\": null}}"
        );
        assert_eq!(cache.lrange_raw(QUEUE, 0, -1).await.unwrap(), [want]);
        ctx.db.rollback_and_chain().await.unwrap();
        assert_eq!(
            cache.llen(QUEUE).await.unwrap(),
            1,
            "antrean bertahan sesudah rollback"
        );

        assert_eq!(sync_global_search(&mut ctx).await.unwrap(), 1);
        assert_eq!(cache.llen(QUEUE).await.unwrap(), 0);
        let sel = "SELECT `content`, `title`, `route`, `published` FROM `__global_search` \
                   WHERE `doctype` = 'KT Search Parent' AND `name` = ?";
        let rows = karat_db::sql(&mut ctx.db, sel, &[Value::from(name.as_str())])
            .await
            .unwrap();
        ctx.db.rollback_and_chain().await.unwrap();
        let del = karat_db::sql(
            &mut ctx.db,
            "DELETE FROM `__global_search` WHERE `doctype` = 'KT Search Parent' AND `name` = ?",
            &[Value::from(name.as_str())],
        )
        .await;
        ctx.db.commit_and_chain().await.unwrap();
        del.unwrap();
        assert_eq!(
            rows.len(),
            1,
            "MyISAM: baris sync bertahan sesudah rollback"
        );
        assert_eq!(
            rows[0].get("content"),
            Some(&Value::from(
                "Title : e2e-s09-gs ||| Note : e2e-s09-n1 ||| Note : é"
            ))
        );
        assert_eq!(rows[0].get("route"), Some(&Value::Null));
        assert_eq!(rows[0].get("published"), Some(&Value::Int(0)));
        // Dokumen tidak tertulis (rollback): tabel InnoDB.
        let n = karat_db::sql(
            &mut ctx.db,
            "SELECT COUNT(*) AS `n` FROM `tabKT Search Parent` WHERE `title` = 'e2e-s09-gs'",
            &[],
        )
        .await
        .unwrap();
        assert_eq!(n[0].get("n"), Some(&Value::Int(0)));
        cache.delete_pattern("*").await.unwrap();
    }

    /// `disable_global_search` di config site melewati antrean (`update_global_search` dan `rebuild_for_doctype`).
    #[tokio::test]
    async fn disable_global_search_tidak_mengantre_db() {
        let Some(mut ctx) = db_ctx_with(&[("disable_global_search", Json::from(1))]).await else {
            eprintln!("KARAT_TEST_SITES atau Redis Karat tidak tersedia, dilewati");
            return;
        };
        let cache = ctx.site.cache.clone();
        let Json::Object(doc) =
            serde_json::json!({"doctype": "KT Search Parent", "title": "e2e-s09-gs-off"})
        else {
            unreachable!()
        };
        let mut st = DocState::from_dict(&mut ctx, doc).await.unwrap();
        crate::lifecycle::insert(&mut ctx, &mut st).await.unwrap();
        rebuild_for_doctype(&mut ctx, "KT Search Parent")
            .await
            .unwrap();
        ctx.db.rollback_and_chain().await.unwrap();
        let n = cache.llen(QUEUE).await.unwrap();
        // Kunci prefix acak (`defaults::*` dari insert) dibuang sebelum assert supaya tidak tertinggal di Redis Karat
        // bersama walau assert gagal (aturan A9, K-M5-9).
        cache.delete_pattern("*").await.unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn field_global_search_dari_meta() {
        let row = |name: &str, ft: &str, gs: i64, label: Option<&str>| {
            let mut v = IndexMap::new();
            v.insert("fieldname".to_owned(), Value::from(name));
            v.insert("fieldtype".to_owned(), Value::from(ft));
            v.insert("in_global_search".to_owned(), Value::Int(gs));
            if let Some(l) = label {
                v.insert("label".to_owned(), Value::from(l));
            }
            karat_core::MetaRow::new("DocField", v)
        };
        let mut meta = DocMeta::new("KT Uji");
        meta.fields = vec![
            row("title", "Data", 1, Some("Title")),
            row("sec", "Section Break", 1, Some("Sec")),
            row("rows", "Table", 1, Some("Rows")),
            row("note", "Small Text", 0, Some("Note")),
            row("desc", "Text Editor", 1, None),
        ];
        let f = get_global_search_fields(&meta);
        assert_eq!(
            f.iter().map(|x| x.fieldname.as_str()).collect::<Vec<_>>(),
            ["title", "desc"]
        );
        assert_eq!(f[1].label, None);
        meta.attrs
            .insert("show_name_in_global_search".into(), Value::Int(1));
        let f = get_global_search_fields(&meta);
        assert_eq!(f.last().map(|x| x.fieldname.as_str()), Some("name"));
        assert_eq!(f.last().and_then(|x| x.label.as_deref()), Some("Name"));
    }
}
