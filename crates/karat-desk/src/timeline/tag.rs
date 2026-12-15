//! `frappe/desk/doctype/tag/tag.py` method whitelisted (M5 S19, FR-DESK-7, `docs/m5/timeline.md` 2.7): `add_tag`,
//! `add_tags`, `remove_tag`, `get_tags`, `get_tagged_docs`, `get_documents_for_tag`, `get_tags_list_for_awesomebar`.
//! Logika `DocTags` di [`karat_doc::tags`].
//!
//! DEV-50 (U5 K2, fail-safe): upstream `get_tagged_docs` hanya memeriksa izin tingkat DocType lalu menjalankan `LIKE`
//! mentah, dan `get_documents_for_tag` hanya memakai PQC Tag Link (tingkat DocType), sehingga nama dan judul dokumen
//! yang ditolak User Permission/`if_owner` bocor. Karat menyaring setiap baris dengan `has_permission(dt, "read",
//! name)` user sesi (tanpa msgprint); bentuk respons dan urutan tetap.

use karat_core::{BoxFuture, Ctx, FrappeResult, Value};
use karat_db::query::{DatabaseQuery, ExecuteArgs};
use karat_doc::tags::DocTags;
use karat_http::registry::Atom;
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_perm::{HasPerm, PermEnv};
use serde_json::{Map, Value as Json, json};

const ADD_TAG: &str = "frappe.desk.doctype.tag.tag.add_tag";
const ADD_TAGS: &str = "frappe.desk.doctype.tag.tag.add_tags";
const REMOVE_TAG: &str = "frappe.desk.doctype.tag.tag.remove_tag";
const GET_TAGGED_DOCS: &str = "frappe.desk.doctype.tag.tag.get_tagged_docs";
const GET_TAGS: &str = "frappe.desk.doctype.tag.tag.get_tags";
const GET_DOCUMENTS_FOR_TAG: &str = "frappe.desk.doctype.tag.tag.get_documents_for_tag";
const GET_TAGS_LIST_FOR_AWESOMEBAR: &str =
    "frappe.desk.doctype.tag.tag.get_tags_list_for_awesomebar";

/// `str | list[str]`.
const STR_OR_LIST: &[Atom] = &[Atom::Str, Atom::ListOf(&[Atom::Str])];

fn arg_str(args: &Args, name: &str) -> String {
    args.str(name).unwrap_or_default().to_owned()
}

/// `frappe.get_list(doctype, **kwargs)` sebagai list JSON (izin user sesi berlaku).
async fn get_list(ctx: &mut Ctx, doctype: &str, kwargs: Map<String, Json>) -> FrappeResult<Json> {
    let args = ExecuteArgs::from_kwargs(kwargs)?;
    let mut log = Vec::new();
    let res = {
        let mut env = PermEnv::new(ctx, None);
        DatabaseQuery { doctype }
            .execute(&mut env, &args, &mut log)
            .await
    };
    ctx.debug_log.extend(log);
    Ok(res?.into_json())
}

/// DEV-50: `frappe.has_permission(doctype, "read", doc=name)` user sesi tanpa msgprint.
async fn can_read(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<bool> {
    let mut req = HasPerm::new(doctype, "read").name(name);
    req.print_logs = false;
    karat_perm::has_permission(ctx, req).await
}

fn name_text(v: &Json) -> String {
    match v {
        Json::String(s) => s.clone(),
        Json::Null => "None".to_owned(),
        other => other.to_string(),
    }
}

/// `frappe.parse_json(x)`: teks di-parse JSON, nilai lain apa adanya.
fn parse_list(v: Option<&Json>) -> FrappeResult<Vec<Json>> {
    let parsed = karat_core::json::parse_json(v.unwrap_or(&Json::Null))?;
    Ok(match parsed {
        Json::Array(a) => a,
        // `for x in <str>` mengiterasi karakter.
        Json::String(s) => s.chars().map(|c| Json::String(c.to_string())).collect(),
        Json::Object(o) => o.keys().map(|k| Json::String(k.clone())).collect(),
        Json::Null => {
            return Err(karat_core::FrappeError::new(
                karat_core::ExcType::TypeError,
                "'NoneType' object is not iterable",
            ));
        }
        other => {
            return Err(karat_core::FrappeError::new(
                karat_core::ExcType::TypeError,
                format!(
                    "'{}' object is not iterable",
                    if other.is_boolean() {
                        "bool"
                    } else if other.as_i64().is_some() {
                        "int"
                    } else {
                        "float"
                    }
                ),
            ));
        }
    })
}

/// `add_tag(tag, dt, dn, color=None)` (35-40): respons argumen `tag` apa adanya (T-8).
fn add_tag<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let tag = arg_str(&args, "tag");
        let dt = arg_str(&args, "dt");
        let dn = Value::from(arg_str(&args, "dn").as_str());
        DocTags::new(&dt).add(ctx, &dn, &tag).await?;
        Ok(Some(Json::String(tag)))
    })
}

/// `add_tags(tags, dt, docs, color=None)` (43-50): `parse_json` keduanya, lalu `DocTags(dt).add(doc, tag)` per
/// pasangan; respons `{}`.
fn add_tags<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let tags = parse_list(args.get("tags"))?;
        let dt = arg_str(&args, "dt");
        let docs = parse_list(args.get("docs"))?;
        let dtags = DocTags::new(&dt);
        for doc in &docs {
            for tag in &tags {
                let dn = karat_doc::pyval::from_json(doc);
                dtags.add(ctx, &dn, &name_text(tag)).await?;
            }
        }
        Ok(None)
    })
}

/// `remove_tag(tag, dt, dn)` (53-56): respons `{}`.
fn remove_tag<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let tag = arg_str(&args, "tag");
        let dt = arg_str(&args, "dt");
        let dn = Value::from(arg_str(&args, "dn").as_str());
        DocTags::new(&dt).remove(ctx, &dn, &tag).await?;
        Ok(None)
    })
}

/// `get_tagged_docs(doctype, tag)` (59-63): `frappe.has_permission(doctype, throw=True)` lalu `SELECT name FROM
/// tab<dt> WHERE _user_tags LIKE <tag>` (list of list). DEV-50: baris yang tidak boleh dibaca user sesi dibuang.
fn get_tagged_docs<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = arg_str(&args, "doctype");
        let tag = arg_str(&args, "tag");
        karat_perm::has_permission_or_throw(ctx, HasPerm::new(&doctype, "read")).await?;
        let table = karat_db::quote_ident(&karat_db::table_name(&doctype));
        let sql = format!("SELECT {table}.`name` FROM {table} WHERE {table}.`_user_tags` LIKE ?");
        let rows = karat_db::sql(&mut ctx.db, &sql, &[Value::from(tag.as_str())]).await?;
        let mut out = Vec::new();
        for row in rows {
            let name = row.get("name").cloned().unwrap_or(Value::Null);
            // DEV-50 (U5 K2): saring per dokumen.
            if can_read(ctx, &doctype, &karat_doc::pyval::cstr(&name)).await? {
                out.push(json!([name.to_json()]));
            }
        }
        Ok(Some(Json::Array(out)))
    })
}

/// `str.casefold()` untuk perbandingan `txt in t` (huruf kecil Unicode, `ß` -> `ss`).
fn casefold(s: &str) -> String {
    s.to_lowercase().replace('ß', "ss")
}

/// `sorted(filter(lambda t: t and txt.casefold() in t.casefold(), list(set(tags))))`.
fn filter_tags(names: Vec<String>, txt: &str) -> Vec<String> {
    let needle = casefold(txt);
    let mut out: Vec<String> = Vec::new();
    for n in names {
        if !n.is_empty() && casefold(&n).contains(&needle) && !out.contains(&n) {
            out.push(n);
        }
    }
    out.sort();
    out
}

/// `get_tags(doctype, txt)` (66-71): `frappe.get_list("Tag", filters=[["name", "like", f"%{txt}%"]])` (`doctype`
/// diabaikan), lalu saring `casefold` dan urutkan.
fn get_tags<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let txt = arg_str(&args, "txt");
        let mut kwargs = Map::new();
        kwargs.insert(
            "filters".to_owned(),
            json!([["name", "like", format!("%{txt}%")]]),
        );
        let rows = get_list(ctx, "Tag", kwargs).await?;
        let names: Vec<String> = rows
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|r| r.get("name").map(name_text))
                    .collect()
            })
            .unwrap_or_default();
        Ok(Some(json!(filter_tags(names, &txt))))
    })
}

/// `get_documents_for_tag(tag)` (178-198): karakter pertama (`#`) dibuang, `frappe.get_list("Tag Link",
/// filters={"tag": tag}, fields=[document_type, document_name, title, tag])` -> `[{doctype, name, content}]`.
/// DEV-50: baris yang dokumennya tidak boleh dibaca user sesi dibuang.
fn get_documents_for_tag<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let tag: String = arg_str(&args, "tag").chars().skip(1).collect();
        let mut kwargs = Map::new();
        kwargs.insert("filters".to_owned(), json!({ "tag": tag }));
        kwargs.insert(
            "fields".to_owned(),
            json!(["document_type", "document_name", "title", "tag"]),
        );
        let rows = get_list(ctx, "Tag Link", kwargs).await?;
        let mut out = Vec::new();
        for r in rows.as_array().cloned().unwrap_or_default() {
            let dt = r.get("document_type").cloned().unwrap_or(Json::Null);
            let dn = r.get("document_name").cloned().unwrap_or(Json::Null);
            // DEV-50 (U5 K2): DocType kosong atau dokumen yang tidak boleh dibaca tidak ditampilkan.
            let allowed = match &dt {
                Json::String(d) if !d.is_empty() => can_read(ctx, d, &name_text(&dn)).await?,
                _ => false,
            };
            if allowed {
                out.push(json!({
                    "doctype": dt,
                    "name": dn,
                    "content": r.get("title").cloned().unwrap_or(Json::Null),
                }));
            }
        }
        Ok(Some(Json::Array(out)))
    })
}

/// `get_tags_list_for_awesomebar()` (201-203): `frappe.get_list("Tag", pluck="name", order_by=None)`.
fn get_tags_list_for_awesomebar<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let mut kwargs = Map::new();
        kwargs.insert("pluck".to_owned(), json!("name"));
        kwargs.insert("order_by".to_owned(), Json::Null);
        Ok(Some(get_list(ctx, "Tag", kwargs).await?))
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(MethodSpec::new(ADD_TAG, add_tag).params(&[
        Param::required("tag", ParamType::Str),
        Param::required("dt", ParamType::Str),
        Param::required("dn", ParamType::Str),
        Param::optional("color", ParamType::Str),
    ]));
    reg.method(MethodSpec::new(ADD_TAGS, add_tags).params(&[
        Param::required("tags", ParamType::Union(STR_OR_LIST)),
        Param::required("dt", ParamType::Str),
        Param::required("docs", ParamType::Union(STR_OR_LIST)),
        Param::optional("color", ParamType::Str),
    ]));
    reg.method(MethodSpec::new(REMOVE_TAG, remove_tag).params(&[
        Param::required("tag", ParamType::Str),
        Param::required("dt", ParamType::Str),
        Param::required("dn", ParamType::Str),
    ]));
    reg.method(MethodSpec::new(GET_TAGGED_DOCS, get_tagged_docs).params(&[
        Param::required("doctype", ParamType::Str),
        Param::required("tag", ParamType::Str),
    ]));
    reg.method(MethodSpec::new(GET_TAGS, get_tags).params(&[
        Param::required("doctype", ParamType::Str),
        Param::required("txt", ParamType::Str),
    ]));
    reg.method(
        MethodSpec::new(GET_DOCUMENTS_FOR_TAG, get_documents_for_tag)
            .params(&[Param::required("tag", ParamType::Str)]),
    );
    reg.method(MethodSpec::new(
        GET_TAGS_LIST_FOR_AWESOMEBAR,
        get_tags_list_for_awesomebar,
    ));
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn saring_tag_casefold_unik_terurut() {
        let names = vec![
            "Beta".to_owned(),
            "alpha".to_owned(),
            String::new(),
            "Alpha".to_owned(),
            "alpha".to_owned(),
            "gamma".to_owned(),
        ];
        assert_eq!(filter_tags(names, "AL"), vec!["Alpha", "alpha"]);
        assert_eq!(
            filter_tags(vec!["Straße".to_owned()], "STRASS"),
            vec!["Straße"]
        );
    }

    #[test]
    fn parse_json_daftar() {
        assert_eq!(
            parse_list(Some(&json!("[\"a\",\"b\"]"))).unwrap(),
            vec![json!("a"), json!("b")]
        );
        assert_eq!(
            parse_list(Some(&json!("\"ab\""))).unwrap(),
            vec![json!("a"), json!("b")]
        );
        assert!(parse_list(Some(&Json::Null)).is_err());
        // Teks bukan JSON: `orjson.JSONDecodeError`.
        assert!(parse_list(Some(&json!("ab"))).is_err());
    }
}
