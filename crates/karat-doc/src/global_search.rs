//! Global search (M5 S9, M5-D16 b, FR-JOB-1, gaps G1): `frappe/utils/global_search.py`.
//!
//! - [`update_global_search`] (`update_global_search`, called by `model/document.py:run_post_save_methods`): the
//!   document values (`in_global_search` fields of the parent and of every child row, `show_name_in_global_search`)
//!   are `LPUSH`ed to `global_search_queue` in Redis **immediately**, before the commit (`sync_value_in_queue`):
//!   values from a transaction that is rolled back stay queued, replicated. Redis not reachable: [`sync_value`]
//!   directly to `__global_search` (MyISAM in frappe's schema, so its rows also stay although the transaction is
//!   rolled back).
//! - [`sync_global_search`] (handler of the scheduled job `frappe.utils.global_search.sync_global_search`, cron 15
//!   minutes, scheduled by S20): `RPOP` per 1,000 items, dedup per (doctype, name) with the position of the first
//!   occurrence and the last value (`OrderedDict`), then one `INSERT ... ON DUPLICATE KEY UPDATE` per batch
//!   (`sync_values`).
//! - [`rebuild_for_doctype`] (called by Customize Form S16 through the queue): delete the rows of that DocType,
//!   then build them again from `frappe.get_all` of the parent and its children.
//! - `delete_for_document` already exists on the delete path (`crate::delete`, DELETE `__global_search` per
//!   doctype + name).
//!
//! `published`, `title`, and `route` for website DocTypes
//! (`hasattr(doc, "is_website_published") and meta.allow_guest_to_view`) apply only to `WebsiteGenerator`
//! controllers (Web Page, Blog Post, Help Article, etc.) that are not ported yet: those controllers are themselves
//! D-4 before they get here (S-DOC-12), so `published` is always 0.

use crate::pyval;
use crate::{DocState, Metas};
use indexmap::IndexMap;
use karat_core::cache::CacheError;
use karat_core::limits::QUERY_PARTS;
use karat_core::model::NO_VALUE_FIELDS;
use karat_core::{Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};
use std::collections::HashSet;

/// Key of the Redis queue list (without DB prefix).
pub const QUEUE: &str = "global_search_queue";

/// `frappe.db.VARCHAR_LEN`: limit of `title`/`route`.
pub const VARCHAR_LEN: usize = 140;

/// `RPOP` batch size of [`sync_global_search`] (`islice(item_generator, 1000)`).
const SYNC_BATCH: usize = 1000;

/// One global search field (`Meta.get_global_search_fields`): a DocField with `in_global_search` = 1 that is not in
/// `no_value_fields`, plus `frappe._dict(fieldtype="Data", fieldname="name", label="Name")` when
/// `show_name_in_global_search`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchField {
    pub fieldname: String,
    /// `None` when the DocField has no label (`field.label + " : "` then gives `TypeError`, see
    /// [`get_formatted_value`]).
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

/// Python's `str(td)` for `datetime.timedelta` (`H:MM:SS[.ffffff]`, preceded by `N day[s], ` when days are not
/// zero).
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

/// Python's `str(value)` for a document value.
fn py_str(v: &Value) -> FrappeResult<String> {
    Ok(match v {
        Value::Time(td) => py_str_timedelta(*td),
        Value::Json(j @ (Json::Array(_) | Json::Object(_))) => {
            pyval::py_repr_json(j).ok_or_else(|| {
                // `repr` of a non-ASCII str inside a list/dict is not ported yet (a JSON field with `in_global_search`,
                // which does not exist in DocTypes that Karat can save); not a hardcoded response, but a visible
                // internal error (500).
                FrappeError::internal("str(list/dict) with non-ASCII text for global search")
            })?
        }
        other => pyval::cstr(other),
    })
}

/// `(?s)<[\s]*(script|style).*?</\1>` is dropped (`HTML_TAGS_PATTERN` of global_search, case-sensitive).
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

/// `get_formatted_value(value, field)` (`global_search.py:362-374`): Text/Text Editor is HTML-unescaped,
/// script/style blocks are dropped, whitespace is collapsed (`" ".join(value.split())`); then
/// `field.label + " : " + strip_html_tags(str(value))`.
pub fn get_formatted_value(value: &Value, field: &SearchField) -> FrappeResult<String> {
    let mut text = py_str(value)?;
    if matches!(field.fieldtype.as_str(), "Text" | "Text Editor") {
        let Value::Str(s) = value else {
            // `html.unescape(value)` for a non-str: `'&' not in s` fails.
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

fn truthy_field(doc: &Document, fieldname: &str) -> bool {
    doc.get(fieldname).is_some_and(pyval::truthy)
}

/// `content` of one document: the parent's fields, then every child row, separated by ` ||| `.
pub fn content_of(doc: &Document, metas: &Metas) -> FrappeResult<String> {
    let meta = &metas.parent;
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
        let child_meta = metas.meta_of(table.options().unwrap_or_default())?;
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
    Ok(content.join(" ||| "))
}

/// The queue value for this document (`dict(doctype, name, content, published, title, route)`), or `None` when it
/// is skipped (`docstatus > 1`, `enabled` 0, `disabled`) or has no content.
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
    let content = content_of(doc, &st.metas)?;
    if content.is_empty() {
        return Ok(None);
    }
    let name = doc.get("name").cloned().unwrap_or(Value::Null);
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
    value.insert("content".into(), Json::String(content));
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
/// json.dumps(value))`; `redis.exceptions.ConnectionError` -> [`sync_value`]. Other Redis errors are passed on.
pub async fn sync_value_in_queue(ctx: &mut Ctx, value: &Json) -> FrappeResult<()> {
    let text = karat_core::json::py_json_dumps(value);
    match ctx.site.cache.lpush_raw(QUEUE, &text).await {
        Ok(_) => Ok(()),
        Err(CacheError::Connection(e)) => {
            tracing::warn!(error = %e, "Karat Redis is not reachable: global search is synced directly");
            sync_value(ctx, value).await
        }
        Err(e) => Err(FrappeError::from(e)),
    }
}

/// Column value from the queue dict (`value["doctype"]`, etc.; missing key -> `KeyError`).
fn column(value: &Json, key: &str) -> FrappeResult<Value> {
    value
        .get(key)
        .map(pyval::from_json)
        .ok_or_else(|| FrappeError::new(ExcType::KeyError, format!("'{key}'")))
}

/// `sync_value(value)` (`global_search.py:454-496`, mariadb branch): one `INSERT ... ON DUPLICATE KEY
/// UPDATE` row in the caller's transaction.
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

/// `_get_deduped_search_item_values(items)`: order of first occurrence per (doctype, name), last value
/// (`tuple(item_dict.values())`, JSON key order of the item).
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

/// Columns of one [`sync_values`] row.
const SYNC_COLUMNS: usize = 6;

/// `sync_values(values)`, mariadb branch: `INSERT INTO __global_search (doctype, name, content, published, title,
/// route) VALUES ... ON DUPLICATE KEY UPDATE content=VALUES(content), ...` (pypika, one query per batch).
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

/// `sync_global_search()` (`global_search.py:377-395`): `RPOP global_search_queue` until it is empty, deduplicated
/// per 1,000 items, then [`sync_values`]. The number of items taken from the queue.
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

/// Default `ORDER BY` of `frappe.get_all` (`DatabaseQuery`: `sort_field`/`sort_order` of the meta, default
/// `creation desc`).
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

/// `rebuild_for_doctype(doctype)` (`global_search.py:67-153`). A child table is passed on to the DocTypes that use
/// it, and that child can itself be used by another child, also by itself (Table MultiSelect). Every DocType is
/// processed once; upstream repeats it per path and stops with `RecursionError` when there is a cycle (DEV-83).
pub async fn rebuild_for_doctype(ctx: &mut Ctx, doctype: &str) -> FrappeResult<()> {
    if disabled(ctx) {
        return Ok(());
    }
    let mut seen = HashSet::from([doctype.to_owned()]);
    let mut open = vec![doctype.to_owned()];
    while let Some(doctype) = open.pop() {
        let meta = karat_meta::get_meta(ctx, &doctype).await?;
        if meta.issingle() {
            continue;
        }
        if !meta.istable() {
            rebuild_records(ctx, &doctype, &meta).await?;
            continue;
        }
        let parents = karat_db::sql(
            &mut ctx.db,
            "SELECT `parent` FROM `tabDocField` WHERE `fieldtype` IN ('Table', 'Table MultiSelect') \
             AND `options` = ? ORDER BY `creation` DESC",
            &[Value::from(doctype)],
        )
        .await?;
        let parents = parents
            .iter()
            .map(|p| p.get("parent").map(pyval::cstr).unwrap_or_default());
        let mut new: Vec<String> = parents.filter(|p| seen.insert(p.clone())).collect();
        // `open` is a stack: the first one in order is processed first.
        new.reverse();
        open.extend(new);
    }
    Ok(())
}

/// Body of [`rebuild_for_doctype`] for one DocType that is neither a Single nor a child table.
async fn rebuild_records(ctx: &mut Ctx, doctype: &str, meta: &DocMeta) -> FrappeResult<()> {
    karat_db::sql(
        &mut ctx.db,
        "DELETE FROM `__global_search` WHERE `doctype` = ?",
        &[Value::from(doctype)],
    )
    .await?;
    let parent_fields = get_global_search_fields(meta);
    let fieldnames = get_selected_fields(meta, &parent_fields);
    let records = karat_db::sql(&mut ctx.db, &select_sql(meta, &fieldnames, ""), &[]).await?;
    // get_children_data: parent -> (child doctype -> rows), in order of occurrence.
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
    // insert_values_for_multiple_docs: `ON DUPLICATE KEY UPDATE ... VALUE(...)` per batch. Upstream 50,000 rows
    // (values are interpolated by the client); here as many as fit in the parameters of one statement.
    for batch in rows_out.chunks(QUERY_PARTS / SYNC_COLUMNS) {
        sync_values(ctx, batch).await?;
    }
    Ok(())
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
    fn formatted_value_like_get_formatted_value() {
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
        // Unclosed tag: `strip_html_tags` drops nothing after the last `<`.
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
    fn dedupe_first_position_last_value() {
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

    /// Administrator Ctx on the test site with a random cache prefix (rule A9, K-M5-9: the queue `global_search_queue`
    /// is not shared with other tests or Karat processes on the same DB). `None` when the DB/Redis is not available.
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
        // A9 on the failure path (G3-fix-b): the prefix keys are dropped when the `Ctx` is dropped, also when the test
        // panics.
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

    /// K32 L1a-21 reversed (M5 S9, M5-D16 b): saving KT Search Parent (`title` and the child `KT Search Row.note` with
    /// `in_global_search`, fixture v4) now succeeds and queues `json.dumps(value)` to `global_search_queue` before the
    /// commit; the value stays queued after a rollback (replicated), then `sync_global_search` moves it to
    /// `__global_search` (MyISAM, stays although there is a rollback). The test rows and keys are cleaned up.
    #[tokio::test]
    async fn update_global_search_queued_before_commit_db() {
        let Some(mut ctx) = db_ctx().await else {
            eprintln!("KARAT_TEST_SITES or Karat Redis is not available, skipped");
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
            "the queue survives a rollback"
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
        assert_eq!(rows.len(), 1, "MyISAM: the synced row survives a rollback");
        assert_eq!(
            rows[0].get("content"),
            Some(&Value::from(
                "Title : e2e-s09-gs ||| Note : e2e-s09-n1 ||| Note : é"
            ))
        );
        assert_eq!(rows[0].get("route"), Some(&Value::Null));
        assert_eq!(rows[0].get("published"), Some(&Value::Int(0)));
        // The document is not written (rollback): InnoDB table.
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

    /// `disable_global_search` in the site config skips the queue (`update_global_search` and `rebuild_for_doctype`).
    #[tokio::test]
    async fn disable_global_search_does_not_queue_db() {
        let Some(mut ctx) = db_ctx_with(&[("disable_global_search", Json::from(1))]).await else {
            eprintln!("KARAT_TEST_SITES or Karat Redis is not available, skipped");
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
        // The random prefix keys (`defaults::*` from the insert) are dropped before the assert so that they do not stay
        // behind in the shared Karat Redis even when the assert fails (rule A9, K-M5-9).
        cache.delete_pattern("*").await.unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn global_search_fields_from_meta() {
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
