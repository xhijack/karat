//! Document tags (M5 S19, FR-DESK-7, `docs/m5/timeline.md` 2.7; `frappe/desk/doctype/tag/tag.py`): `DocTags` (`add`,
//! `remove`, `update`) and `update_tags` (Tag Link), used by the whitelisted methods of
//! `karat-desk/src/timeline/tag.rs`.
//!
//! Controller status: Tag and Tag Link are `Plain` (class `Tag(Document): pass`; `TagLink` only overrides
//! `clear_cache` to drop the `client_cache` `doctype_has_tags::<dt>`, which Karat does not cache because docinfo
//! computes `has_tags` with a query every time). `delete_tags_for_document` is in [`crate::delete`].
//!
//! The order of effects of `DocTags.update` is replicated exactly: `set_value(_user_tags, update_modified=False)`
//! **before** `doc.check_permission("write")` (failure = 403 and the request transaction is rolled back [O B16]), new
//! Tag Links are inserted (Link validation corrects the letter case of `tag` to the stored Tag name [O C1T]), then Tag
//! Links that are gone are deleted (`frappe.db.delete` with a case-insensitive collation). A missing `_user_tags`
//! column (child DocType) triggers `DocTags.setup()` = the DDL `add_column`: D-4 (STUB S-DOC-12).

use crate::controller::ControllerRegistry;
use crate::{DocState, pyval};
use indexmap::IndexMap;
use karat_core::{Ctx, FrappeError, FrappeResult, Value};
use karat_db::query::{DatabaseQuery, ExecuteArgs};
use karat_perm::PermEnv;
use serde_json::{Map, Value as Json, json};

/// Registration with status `Plain` (one line in [`ControllerRegistry::builtin`]).
pub fn register(reg: &mut ControllerRegistry) {
    reg.plain("Tag");
    reg.plain("Tag Link");
}

/// Python `str.split(",")` (always at least one element).
fn py_split_comma(s: &str) -> Vec<String> {
    s.split(',').map(str::to_owned).collect()
}

/// `frappe.utils.unique(filter(lambda x: x, tl))`: order of first appearance, without empty elements.
pub fn unique_nonempty(tl: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in tl {
        if !t.is_empty() && !out.contains(t) {
            out.push(t.clone());
        }
    }
    out
}

/// `{tag.strip() for tag in tags.split(",") if tag}` (insertion order; a Python set has no order).
pub fn new_tag_set(tags: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in tags.split(',').filter(|t| !t.is_empty()) {
        let t = t.trim_matches(|c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c));
        if !out.iter().any(|o| o == t) {
            out.push(t.to_owned());
        }
    }
    out
}

/// `DocTags(dt)`.
#[derive(Debug, Clone)]
pub struct DocTags {
    pub dt: String,
}

impl DocTags {
    pub fn new(dt: &str) -> Self {
        Self { dt: dt.to_owned() }
    }

    fn table(&self) -> String {
        karat_db::quote_ident(&karat_db::table_name(&self.dt))
    }

    /// `get_tags(dn)`: `(frappe.db.get_value(dt, dn, "_user_tags", ignore=1) or "").strip()` (`ignore=1` swallows a
    /// missing table or column).
    pub async fn get_tags(&self, ctx: &mut Ctx, dn: &Value) -> FrappeResult<String> {
        let sql = format!(
            "SELECT `_user_tags` AS v FROM {} WHERE `name` = ?",
            self.table()
        );
        let raw = match karat_db::sql(&mut ctx.db, &sql, std::slice::from_ref(dn)).await {
            Ok(rows) => rows
                .first()
                .and_then(|r| r.get("v"))
                .filter(|v| pyval::truthy(v))
                .map(pyval::cstr)
                .unwrap_or_default(),
            Err(e) if e.is_missing_table_or_column() => String::new(),
            Err(e) => return Err(e.into()),
        };
        Ok(karat_core::pystr::py_strip(&raw).to_owned())
    }

    /// `add(dn, tag)`: a tag that is not there yet (case-sensitive) is added; the master Tag is created when
    /// `frappe.db.exists("Tag", tag)` is false (case-insensitive collation), then `update`.
    pub async fn add(&self, ctx: &mut Ctx, dn: &Value, tag: &str) -> FrappeResult<()> {
        let mut tl = py_split_comma(&self.get_tags(ctx, dn).await?);
        if tl.iter().any(|t| t == tag) {
            return Ok(());
        }
        tl.push(tag.to_owned());
        if !tag_exists(ctx, tag).await? {
            let mut values = IndexMap::new();
            values.insert("name".to_owned(), Value::from(tag));
            let mut st = DocState::from_values(ctx, "Tag", values).await?;
            st.flags.ignore_permissions = true;
            Box::pin(crate::lifecycle::insert(ctx, &mut st)).await?;
        }
        self.update(ctx, dn, &tl).await
    }

    /// `remove(dn, tag)`: drop the equal tag regardless of letter case (`x.lower() != tag.lower()`).
    pub async fn remove(&self, ctx: &mut Ctx, dn: &Value, tag: &str) -> FrappeResult<()> {
        let lower = tag.to_lowercase();
        let tl: Vec<String> = py_split_comma(&self.get_tags(ctx, dn).await?)
            .into_iter()
            .filter(|x| x.to_lowercase() != lower)
            .collect();
        self.update(ctx, dn, &tl).await
    }

    /// `update(dn, tl)`: `_user_tags = ",".join(unique(filter(None, tl)))`, `set_value(update_modified=False)`, then
    /// `update_tags(get_lazy_doc(dt, dn), tags)`.
    pub async fn update(&self, ctx: &mut Ctx, dn: &Value, tl: &[String]) -> FrappeResult<()> {
        let tags = unique_nonempty(tl).join(",");
        let sql = format!(
            "UPDATE {} SET `_user_tags` = ? WHERE `name` = ?",
            self.table()
        );
        match karat_db::execute(&mut ctx.db, &sql, &[Value::from(tags.as_str()), dn.clone()]).await
        {
            Ok(_) => {}
            Err(e) if is_missing_column(&e) => {
                if tags.is_empty() {
                    return Ok(());
                }
                // STUB S-DOC-12: `DocTags.setup()` = the DDL `add_column(dt, "_user_tags", "Data")` for a DocType
                // without a `_user_tags` column (child DocType).
                return Err(FrappeError::not_implemented(format!(
                    "DocTags.setup {} (DDL add_column _user_tags)",
                    self.dt
                )));
            }
            Err(e) => return Err(e.into()),
        }
        update_tags(ctx, &self.dt, dn, &tags).await
    }
}

/// MariaDB 1054 (`frappe.db.is_missing_column`).
fn is_missing_column(e: &karat_db::DbError) -> bool {
    match e {
        karat_db::DbError::Sqlx(sqlx::Error::Database(d)) => d
            .try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>()
            .is_some_and(|m| m.number() == 1054),
        _ => false,
    }
}

/// `frappe.db.exists("Tag", tag)`.
async fn tag_exists(ctx: &mut Ctx, tag: &str) -> FrappeResult<bool> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabTag` WHERE `name` = ? LIMIT 1",
        &[Value::from(tag)],
    )
    .await?;
    Ok(!rows.is_empty())
}

/// `update_tags(doc, tags)` for `frappe.get_lazy_doc(dt, dn)`.
pub async fn update_tags(ctx: &mut Ctx, dt: &str, dn: &Value, tags: &str) -> FrappeResult<()> {
    let dn_s = pyval::cstr(dn);
    let Some(loaded) = crate::load::get_doc(ctx, dt, &dn_s, false).await? else {
        return Err(crate::load::not_found(ctx, dt, &dn_s));
    };
    karat_perm::check_permission(ctx, &loaded.doc, "write").await?;
    let doc_name = loaded.doc.get("name").cloned().unwrap_or(Value::Null);
    let new_tags = new_tag_set(tags);
    let existing = existing_tag_links(ctx, dt, &doc_name).await?;
    let title = doc_title(&loaded.doc, &loaded.metas)?;
    for tag in new_tags.iter().filter(|t| !existing.contains(t)) {
        let mut values = IndexMap::new();
        values.insert("document_type".to_owned(), Value::from(dt));
        values.insert("document_name".to_owned(), doc_name.clone());
        values.insert("title".to_owned(), Value::from(title.as_str()));
        values.insert("tag".to_owned(), Value::from(tag.as_str()));
        let mut st = DocState::from_values(ctx, "Tag Link", values).await?;
        st.flags.ignore_permissions = true;
        Box::pin(crate::lifecycle::insert(ctx, &mut st)).await?;
    }
    let mut deleted: Vec<&String> = Vec::new();
    for t in existing.iter().filter(|t| !new_tags.contains(t)) {
        if !deleted.contains(&t) {
            deleted.push(t);
        }
    }
    for tag in deleted {
        karat_db::execute(
            &mut ctx.db,
            "DELETE FROM `tabTag Link` WHERE `document_type` = ? AND `document_name` = ? AND `tag` = ?",
            &[Value::from(dt), doc_name.clone(), Value::from(tag.as_str())],
        )
        .await?;
    }
    Ok(())
}

/// `[tag.tag for tag in frappe.get_list("Tag Link", filters={"document_type": dt, "document_name": name},
/// fields=["tag"])]` (the session user's permissions and the PQC of Tag Link apply).
async fn existing_tag_links(ctx: &mut Ctx, dt: &str, name: &Value) -> FrappeResult<Vec<String>> {
    let mut kwargs = Map::new();
    kwargs.insert("fields".to_owned(), json!(["tag"]));
    kwargs.insert(
        "filters".to_owned(),
        json!({"document_type": dt, "document_name": name.to_json()}),
    );
    let args = ExecuteArgs::from_kwargs(kwargs)?;
    let mut log = Vec::new();
    let res = {
        let mut env = PermEnv::new(ctx, None);
        DatabaseQuery {
            doctype: "Tag Link",
        }
        .execute(&mut env, &args, &mut log)
        .await
    };
    ctx.debug_log.extend(log);
    let out = res?.into_json();
    Ok(out
        .as_array()
        .map(|rows| {
            rows.iter()
                .map(|r| match r.get("tag") {
                    Some(Json::String(s)) => s.clone(),
                    Some(Json::Null) | None => "None".to_owned(),
                    Some(other) => other.to_string(),
                })
                .collect()
        })
        .unwrap_or_default())
}

/// `doc.get_title() or ""`: the value of `meta.get_title_field()` (`title_field`, then the field `title`, then `name`).
fn doc_title(doc: &karat_core::Document, metas: &crate::Metas) -> FrappeResult<String> {
    let meta = metas.meta_of(&doc.doctype)?;
    let mut field = meta
        .attrs
        .get("title_field")
        .filter(|v| pyval::truthy(v))
        .map(pyval::cstr);
    if field.is_none() && meta.has_field("title") {
        field = Some("title".to_owned());
    }
    let field = field.unwrap_or_else(|| "name".to_owned());
    Ok(match doc.get(&field) {
        Some(v) if pyval::truthy(v) => pyval::cstr(v),
        _ => String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_and_split_like_python() {
        assert_eq!(py_split_comma(""), vec![String::new()]);
        assert_eq!(py_split_comma("a,,b"), vec!["a", "", "b"]);
        let tl: Vec<String> = ["", "a", "b", "a", " "]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(unique_nonempty(&tl), vec!["a", "b", " "]);
        // `if tag` comes before `strip`: " " becomes "" too.
        assert_eq!(new_tag_set("a, b,,a, "), vec!["a", "b", ""]);
        assert!(new_tag_set("").is_empty());
    }
}
