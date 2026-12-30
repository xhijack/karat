//! Document content search from the Awesome Bar and the Search page (M6 s33, K-M6-115):
//! `frappe/utils/global_search.py:search` on `__global_search` (filled on save by `karat_doc::global_search`) and
//! `frappe/desk/search.py: awesomebar_search`. The results only contain fields that the session user may see
//! ([`hidden_fields`]).

use indexmap::IndexSet;
use karat_core::meta::permlevel_of;
use karat_core::pystr::py_strip;
use karat_core::{
    BoxFuture, Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, MetaRow, Value,
};
use karat_db::Row;
use karat_db::query::{ExecuteArgs, run_list};
use karat_doc::global_search::{content_of, get_global_search_fields};
use karat_doc::{Metas, pyval};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_meta::query_env::CtxEnv;
use karat_perm::{HasPerm, fields};
use serde_json::{Map, Value as Json, json};
use std::collections::HashSet;

/// `get_doctypes_for_global_search()`: the priority order of Global Search Settings, from the cache.
async fn priorities(ctx: &mut Ctx) -> FrappeResult<Vec<String>> {
    const HASH: &str = "global_search";
    const FIELD: &str = "search_priorities";
    let cached = ctx.site.cache.hget::<Vec<String>>(HASH, FIELD).await;
    if let Ok(Some(hit)) = cached {
        return Ok(hit);
    }
    let args = ExecuteArgs::new()
        .set("fields", json!(["document_type"]))
        .set("order_by", json!("idx ASC"));
    let rows = run_list(&mut CtxEnv::new(ctx), "Global Search DocType", args).await?;
    let out: Vec<String> = rows
        .iter()
        .filter_map(|r| r.get("document_type"))
        .filter(|v| !v.is_null())
        .map(pyval::cstr)
        .collect();
    // The cache is only a speed-up: the search still works if Redis does not answer.
    let _ = ctx.site.cache.hset(HASH, FIELD, &out).await;
    Ok(out)
}

/// `set(get_doctypes_for_global_search()) & set(frappe.get_user().get_can_read())`, in priority order. Upstream
/// iterates over the `set`, so there the order between DocTypes changes with every process.
async fn allowed_doctypes(ctx: &mut Ctx) -> FrappeResult<IndexSet<String>> {
    let priorities = priorities(ctx).await?;
    let user = ctx.user.clone();
    let roles = karat_perm::roles::session_roles(ctx).await?;
    let lists = karat_perm::boot::build_permissions(ctx, &user, &roles).await?;
    Ok(priorities
        .into_iter()
        .filter(|dt| lists.can_read.contains(dt))
        .collect())
}

/// The `__global_search` rows that match one word or its prefix, highest relevance first:
/// `query_builder/custom.py:MATCH.Against` = `+<word>*` in boolean mode.
async fn matches(
    ctx: &mut Ctx,
    word: &str,
    doctypes: &[&str],
    start: i64,
    limit: i64,
) -> FrappeResult<Vec<Row>> {
    const MATCH: &str = "MATCH(`content`) AGAINST (? IN BOOLEAN MODE)";
    let marks = vec!["?"; doctypes.len()].join(", ");
    let offset = if start > 0 {
        format!(" OFFSET {start}")
    } else {
        String::new()
    };
    let sql = format!(
        "SELECT `doctype`, `name`, `content`, {MATCH} AS `rank` FROM `__global_search` WHERE {MATCH} \
         AND `doctype` IN ({marks}) ORDER BY `rank` DESC LIMIT {limit}{offset}"
    );
    let term = format!("+{word}*");
    let mut params = vec![Value::from(term.as_str()), Value::from(term.as_str())];
    params.extend(doctypes.iter().map(|d| Value::from(*d)));
    Ok(karat_db::sql(&mut ctx.db, &sql, &params).await?)
}

/// The unique words of `text.split("&")`.
fn words(text: &str) -> IndexSet<&str> {
    text.split('&')
        .map(py_strip)
        .filter(|w| !w.is_empty())
        .collect()
}

/// `@frappe.whitelist() def search(text: str, start: int = 0, limit: int = 20, doctype: str = "")`.
fn search<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let text = args.str("text").unwrap_or_default().to_owned();
        let start = args.int("start").unwrap_or(0);
        let limit = args.int("limit").unwrap_or(20);
        let only = args.str("doctype").unwrap_or_default().to_owned();
        let allowed = allowed_doctypes(ctx).await?;
        if allowed.is_empty() || (!only.is_empty() && !allowed.contains(&only)) {
            return Ok(Some(json!([])));
        }
        let scope: Vec<&str> = if only.is_empty() {
            allowed.iter().map(String::as_str).collect()
        } else {
            vec![only.as_str()]
        };
        let mut found = Vec::new();
        for word in words(&text) {
            let rows = matches(ctx, word, &scope, start, limit).await?;
            found.extend(rows.into_iter().map(|row| (word, row)));
        }
        let mut out = Vec::new();
        for doctype in &scope {
            let mut hits = Vec::new();
            let mut partial = false;
            for (word, row) in &found {
                let ranked = matches!(row.get("rank"), Some(Value::Float(r)) if *r > 0.0);
                if row.get("doctype").and_then(pyval::as_str) != Some(doctype) || !ranked {
                    continue;
                }
                match readable_hit(ctx, doctype, word, row).await {
                    Ok(hit) => {
                        partial |= hit.as_ref().is_some_and(|h| h.partial);
                        hits.extend(hit.map(|h| h.json));
                    }
                    // The server has already closed the transaction (K-M6-64), or a D-4 answer.
                    Err(e)
                        if matches!(
                            e.exc,
                            ExcType::QueryDeadlockError | ExcType::NotImplementedError
                        ) =>
                    {
                        return Err(e);
                    }
                    // `except Exception: frappe.clear_messages()`: e.g. a document that was deleted through SQL.
                    Err(_) => ctx.clear_messages(),
                }
            }
            if partial {
                hits.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
            }
            out.extend(hits);
        }
        Ok(Some(Json::Array(out)))
    })
}

/// One search result. `partial`: the user may only see some of the fields of this DocType, so its `rank` is 1.0 and
/// the results of that DocType are sorted by name.
struct Hit {
    json: Json,
    partial: bool,
}

/// One result with `image` and `title`; `None` if the user cannot read the document, or if `word` is not in the
/// part that the user may see.
async fn readable_hit(
    ctx: &mut Ctx,
    doctype: &str,
    word: &str,
    row: &Row,
) -> FrappeResult<Option<Hit>> {
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    let name = row.get("name").map(pyval::cstr).unwrap_or_default();
    let mut doc = karat_perm::check::load_doc(ctx, doctype, &name).await?;
    let readable = karat_perm::has_permission(ctx, HasPerm::new(doctype, "read").doc(&doc).quiet());
    if !readable.await? {
        return Ok(None);
    }
    let mut hit: Map<String, Json> = row.iter().map(|(k, v)| (k.clone(), v.to_json())).collect();
    let hidden = hidden_fields(ctx, &meta).await?;
    if let Some(hidden) = &hidden {
        hidden.strip(&mut doc);
        let content = content_of(&doc, &Metas::load(ctx, doctype).await?)?;
        if !visible_match(word, &content) {
            return Ok(None);
        }
        hit.insert("content".into(), json!(content));
        hit.insert("rank".into(), json!(1.0));
    }
    for (key, attr) in [("image", "image_field"), ("title", "title_field")] {
        if let Some(field) = meta.get_str(attr).filter(|f| !f.is_empty()) {
            let value = doc.get(field).map_or(Json::Null, Value::to_json);
            hit.insert(key.into(), value);
        }
    }
    Ok(Some(Hit {
        json: Json::Object(hit),
        partial: hidden.is_some(),
    }))
}

/// The index content, title, and image fields whose values the session user may not see.
#[derive(Default)]
struct Hidden {
    parent: HashSet<String>,
    /// `(field Table, field child)`.
    children: Vec<(String, String)>,
}

impl Hidden {
    fn strip(&self, doc: &mut Document) {
        for field in &self.parent {
            doc.fields.shift_remove(field);
            doc.children.shift_remove(field);
        }
        for (table, field) in &self.children {
            for row in doc.children.get_mut(table).into_iter().flatten() {
                row.fields.shift_remove(field);
            }
        }
    }
}

/// The rule of `Document.apply_fieldlevel_read_permissions`: permlevels that the session user cannot read, and
/// masked fields. `None` = everything that the search results of this DocType use may be seen.
async fn hidden_fields(ctx: &mut Ctx, meta: &DocMeta) -> FrappeResult<Option<Hidden>> {
    let user = ctx.user.clone();
    if user == "Administrator" {
        return Ok(None);
    }
    let access = fields::permlevel_access(ctx, meta, "read", None, &user).await?;
    let unreadable =
        |df: &MetaRow| df.get_int("permlevel") != 0 && !access.contains(&permlevel_of(df));
    let names = |rows: &[MetaRow], keep: &dyn Fn(&MetaRow) -> bool| -> Vec<String> {
        rows.iter()
            .filter(|df| keep(df))
            .filter_map(|df| df.fieldname().map(str::to_owned))
            .collect()
    };
    let searched = |meta: &DocMeta| -> HashSet<String> {
        get_global_search_fields(meta)
            .into_iter()
            .map(|f| f.fieldname)
            .collect()
    };
    let mut used = searched(meta);
    used.extend(
        ["image_field", "title_field"]
            .map(|attr| meta.get_str(attr).unwrap_or_default().to_owned()),
    );
    let mut hidden = Hidden::default();
    let masked = fields::masked_fields(ctx, meta, None).await?;
    hidden.parent.extend(names(&meta.fields, &unreadable));
    hidden.parent.extend(names(&masked, &|_| true));
    hidden.parent.retain(|f| used.contains(f));
    for df in meta.table_fields(false) {
        let (Some(table), Some(child)) = (df.fieldname(), df.options()) else {
            continue;
        };
        let child_meta = karat_meta::get_meta(ctx, child).await?;
        let used = searched(&child_meta);
        if used.is_empty() {
            continue;
        }
        if unreadable(df) {
            hidden.parent.insert(table.to_owned());
            continue;
        }
        let masked = fields::masked_fields(ctx, &child_meta, Some(&meta.name)).await?;
        let mut rows = names(&child_meta.fields, &unreadable);
        rows.extend(names(&masked, &|_| true));
        rows.retain(|f| used.contains(f));
        hidden
            .children
            .extend(rows.into_iter().map(|f| (table.to_owned(), f)));
    }
    let none = hidden.parent.is_empty() && hidden.children.is_empty();
    Ok((!none).then_some(hidden))
}

/// Words as in MariaDB's fulltext parser: letters, digits, `_`, and `'` in the middle of a word.
fn tokens(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric() && c != '_' && c != '\'')
        .map(|w| w.trim_matches('\'').to_lowercase())
        .filter(|w| !w.is_empty())
}

/// All words in `word` are in `content`, the last one also as a prefix (`+<word>*` in [`matches`]). Optional words
/// are mandatory too, and quoted phrases or punctuation outside ASCII are not matched.
fn visible_match(word: &str, content: &str) -> bool {
    if word.contains(|c: char| c == '"' || !c.is_ascii() && !c.is_alphanumeric()) {
        return false;
    }
    let mut wanted: Vec<String> = tokens(word).collect();
    let prefix = word.ends_with(|c: char| c.is_alphanumeric() || c == '_');
    let last = if prefix { wanted.pop() } else { None };
    if wanted.is_empty() && last.is_none() {
        return false;
    }
    let seen: HashSet<String> = tokens(content).collect();
    wanted.iter().all(|w| seen.contains(w))
        && last.is_none_or(|p| seen.iter().any(|w| w.starts_with(&p)))
}

/// `@frappe.whitelist() def awesomebar_search(txt: str) -> list[dict]`: extra results from app hooks.
fn awesomebar_search<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        if py_strip(args.str("txt").unwrap_or_default()).is_empty() {
            return Ok(Some(json!([])));
        }
        let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
        if !hooks.list("awesomebar_search").is_empty() {
            // STUB S-BOOT-28: hooks in Python app code; Rust apps have no registration point for this hook yet.
            return Err(FrappeError::not_implemented("hook awesomebar_search"));
        }
        Ok(Some(json!([])))
    })
}

/// Registers the document content search methods.
pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new("frappe.utils.global_search.search", search).params(&[
            Param::required("text", ParamType::Str),
            Param::with_default("start", ParamType::Int),
            Param::with_default("limit", ParamType::Int),
            Param::with_default("doctype", ParamType::Str),
        ]),
    );
    reg.method(
        MethodSpec::new("frappe.desk.search.awesomebar_search", awesomebar_search)
            .params(&[Param::required("txt", ParamType::Str)]),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_in_content() {
        let content = "Judul : Laporan Gudang ||| Kode : AB-12 don't";
        for (word, want) in [
            ("lapor", true),
            ("LAPORAN gud", true),
            ("lapor gudang", false),
            ("laporan bulanan", false),
            ("+laporan -bulanan", false),
            ("gudan.", false),
            ("gudang.", true),
            ("ab-12", true),
            ("don't", true),
            ("don t", false),
            ("\"laporan gudang\"", false),
            ("*", false),
        ] {
            assert_eq!(visible_match(word, content), want, "{word}");
        }
    }

    #[test]
    fn unique_words_without_empty() {
        let got: Vec<&str> = words("rapat & anggaran&&rapat& ").into_iter().collect();
        assert_eq!(got, ["rapat", "anggaran"]);
    }
}
