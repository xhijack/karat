//! `frappe/desk/reportview.py`: `get`, `get_list`, `get_count` (FR-DESK-4 bagian list, docs/m1/reportview.md).
//!
//! Alur upstream yang di-port: `get_form_params` (`clean_params`, `parse_json`, `setup_group_by`,
//! `validate_fields`, `validate_filters`), `execute` (`frappe.model.qb_query.DatabaseQuery.execute`, mesin
//! [`karat_db::query`] mode compat), `compress` + `add_user_info`, dan `_save_user_settings`.
//!
//! Permission jalur baca (FR-PERM-1..7, M2 S9): mesin query dijalankan lewat [`karat_perm::PermEnv`] (session user),
//! `fields *` = `get_permitted_fields`, `validate_fields` membuang field permlevel tinggi yang tidak terbaca session
//! user. Hook `permission_query_conditions` dijalankan `karat-perm` (port frappe atau D-4 S-PERM-01).
//!
//! `with_link_titles`: `send_compressed_link_titles` + `desk/link_title.py` ([`crate::search::link_title`], S8 W4).
//!
//! STUB S-QUERY-03: cabang reportview yang belum di-port (DocType virtual, field ekspresi SQL yang butuh
//! `sql_metadata`, nama field filter bukan string, parameter `doctype` bukan string).

use axum::http::{HeaderValue, header};
use karat_core::{BoxFuture, Ctx, DocMeta, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::py;
use karat_db::query::{DatabaseQuery, ExecuteArgs, QueryError, QueryOutput};
use karat_http::{Args, MethodResult, MethodSpec, Registry};
use karat_meta::query_env::CtxEnv;
use karat_meta::user_settings::json_loads;
use karat_perm::PermEnv;
use serde_json::{Map, Value as Json};
use std::sync::Arc;

/// `DISALLOWED_PARAMS`.
const DISALLOWED_PARAMS: [&str; 7] = [
    "cmd",
    "data",
    "ignore_permissions",
    "view",
    "user",
    "csrf_token",
    "join",
];

/// `Cache-Control` `get_count` bila hitungan terpotong di `limit` atau timeout.
const COUNT_CACHE_CONTROL: &str = "private,max-age=600,stale-while-revalidate=10800";

/// `frappe._dict(form_dict)` setelah `get_form_params`.
type Data = Map<String, Json>;

/// `data.doctype` sebagai teks (`None` -> `"None"`, seperti `frappe.get_meta(None)` di pesan 404).
fn doctype_of(data: &Data) -> FrappeResult<String> {
    match data.get("doctype") {
        None | Some(Json::Null) => Ok("None".into()),
        Some(Json::String(s)) => Ok(s.clone()),
        // STUB S-QUERY-03: `doctype` bukan str (body JSON). Upstream bercabang per tipe dan nilai: `is_virtual_doctype`
        // (list/dict unhashable, TypeError 500), cek permission `DatabaseQuery.execute` (5/true: 403 "... for document
        // DocType"; Administrator 404 "DocType 5 not found"), `get_table_columns("tab" + doctype)` (0/false:
        // TypeError 500), `apply_filters` (float: ValueError 500). Temuan review RULE2-8.
        Some(other) => Err(FrappeError::not_implemented(format!(
            "reportview dengan doctype bertipe {}",
            py::type_name(other)
        ))),
    }
}

/// `raise_invalid_field(fieldname)`.
fn invalid_field(fieldname: &str) -> FrappeError {
    FrappeError::throw(
        ExcType::DataError,
        format!("Field not permitted in query: {fieldname}"),
    )
}

/// `json.loads(s)` dengan `JSONDecodeError` gaya Python.
fn loads(s: &str) -> FrappeResult<Json> {
    Ok(json_loads(s)?)
}

/// `parse_json(data)`.
fn parse_json(data: &mut Data) -> FrappeResult<()> {
    for key in ["filters", "applied_filters", "or_filters"] {
        if let Some(Json::String(s)) = data.get(key)
            && !s.is_empty()
        {
            let v = loads(s)?;
            data.insert(key.into(), v);
        }
    }
    if let Some(Json::String(s)) = data.get("fields")
        && !s.is_empty()
    {
        let v = if s == "*" {
            Json::Array(vec![Json::String("*".into())])
        } else {
            loads(s)?
        };
        data.insert("fields".into(), v);
    }
    if let Some(Json::String(s)) = data.get("docstatus") {
        let v = loads(s)?;
        data.insert("docstatus".into(), v);
    }
    let save = match data.get("save_user_settings") {
        Some(Json::String(s)) => loads(s)?,
        _ => Json::Bool(true),
    };
    data.insert("save_user_settings".into(), save);
    for key in ["start", "page_length"] {
        if let Some(Json::String(s)) = data.get(key) {
            // `cint(...)` Python tanpa batas: nilai di luar i64 dibawa sebagai teks desimal ke
            // `DatabaseQuery.execute` supaya tidak disaturasi (QRY-3).
            let v = match karat_core::pystr::cint_str_big(s) {
                karat_core::pystr::PyInt::Small(i) => Json::from(i),
                karat_core::pystr::PyInt::Big(t) => Json::String(t),
            };
            data.insert(key.into(), v);
        }
    }
    Ok(())
}

/// `is_standard(fieldname)`: bagian kedua `a.b` (tanpa backtick) atau nama itu sendiri ada di
/// `default_fields`, `optional_fields`, atau `child_table_fields`.
fn is_standard(fieldname: &str) -> bool {
    let f = if fieldname.contains('.') {
        fieldname.split('.').nth(1).unwrap_or("").trim_matches('`')
    } else {
        fieldname
    };
    karat_db::query::DEFAULT_FIELDS.contains(&f)
        || karat_db::query::OPTIONAL_FIELDS.contains(&f)
        || karat_core::meta::CHILD_TABLE_FIELDS.contains(&f)
}

/// `[\W]` Unicode (`database/schema.py:SPECIAL_CHAR_PATTERN`).
fn has_special_char(s: &str) -> bool {
    s.chars().any(|c| !(c.is_alphanumeric() || c == '_'))
}

/// Satu identifier `sql_metadata`: `` `isi` `` atau kata `\w+`. Mengembalikan (isi, sisa).
fn take_ident(s: &str) -> Option<(&str, &str)> {
    if let Some(rest) = s.strip_prefix('`') {
        let end = rest.find('`')?;
        return Some((&rest[..end], &rest[end + 1..]));
    }
    let end = s
        .char_indices()
        .find(|(_, c)| !(c.is_alphanumeric() || *c == '_'))
        .map_or(s.len(), |(i, _)| i);
    (end > 0).then(|| (&s[..end], &s[end..]))
}

/// Alias setelah kolom (`as x`, `` as `x y` ``, `as "x"`, `as 'x'`, atau ` x`): `true` bila sisa teks dibaca
/// `sql_metadata` sebagai alias. Token setelah spasi yang diawali huruf/angka/`_`/backtick/kutip dianggap alias dan
/// sisanya diabaikan (oracle 8 Des 2026: `tabKT Parent.name` -> `tabKT`, `title x.y` -> `title`, `a b c` -> `a`);
/// operator (`title + 1`) bukan alias.
fn is_alias_tail(rest: &str) -> bool {
    let t = rest.trim_start();
    if t.is_empty() {
        return rest.is_empty();
    }
    if !rest.starts_with(char::is_whitespace) {
        return false;
    }
    let t = match t.get(..2) {
        Some(p) if p.eq_ignore_ascii_case("as") && t[2..].starts_with(char::is_whitespace) => {
            t[2..].trim_start()
        }
        _ => t,
    };
    t.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '`' | '"' | '\''))
}

/// Satu kolom `ident`, `ident.ident`, atau `ident.*` (backtick dibuang), beserta sisa teks.
fn take_column(s: &str) -> Option<(String, &str)> {
    let (first, rest) = take_ident(s)?;
    if let Some(after_dot) = rest.strip_prefix('.') {
        if let Some(rest) = after_dot.strip_prefix('*') {
            // `sql_metadata`: `` `tabX`.* `` -> `tabX.*` (oracle 8 Des 2026).
            return Some((format!("{first}.*"), rest));
        }
        let (second, rest) = take_ident(after_dot)?;
        Some((format!("{first}.{second}"), rest))
    } else {
        Some((first.to_owned(), rest))
    }
}

/// Panggilan fungsi sederhana `f(<kolom>[, ...])`/`f(*)`/`f(distinct kolom)` dengan alias opsional:
/// kolom pertama menurut `sql_metadata`, `*` untuk `count/sum/avg(*)`. `None` bila bentuknya lain.
fn function_column(field: &str) -> Option<String> {
    let t = field.trim_start();
    let (name, rest) = take_ident(t)?;
    if name.starts_with('`') || !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
        return None;
    }
    let inner_start = rest.trim_start().strip_prefix('(')?;
    let close = inner_start.find(')')?;
    let (inner, tail) = (&inner_start[..close], &inner_start[close + 1..]);
    if inner.contains('(') {
        return None;
    }
    let tail_ok = tail.is_empty() || is_alias_tail(tail) || is_alias_tail(&format!(" {tail}"));
    if !tail_ok {
        return None;
    }
    let first = inner.split(',').next()?.trim();
    if first == "*" {
        let f = field.to_lowercase();
        let star = ["count(", "sum(", "avg("].iter().any(|p| f.contains(p));
        return star.then(|| "*".to_owned());
    }
    let first = match first.get(..9) {
        Some(p) if p.eq_ignore_ascii_case("distinct ") => first[9..].trim_start(),
        _ => first,
    };
    let (col, rest) = take_column(first)?;
    rest.trim().is_empty().then_some(col)
}

/// Pisah daftar SELECT di koma tingkat atas (di luar kurung, backtick, dan kutip). `None` bila tanpa koma.
fn split_select_list(field: &str) -> Option<Vec<&str>> {
    let mut parts = Vec::new();
    let (mut depth, mut quote, mut start) = (0i32, None::<char>, 0usize);
    for (i, c) in field.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '`' | '\'' | '"') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') => depth -= 1,
            (None, ',') if depth == 0 => {
                parts.push(&field[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    if parts.is_empty() {
        return None;
    }
    parts.push(&field[start..]);
    Some(parts)
}

/// Kolom pertama satu item SELECT tanpa kata kunci di depan (kolom beralias atau fungsi sederhana).
fn extract_plain(field: &str) -> Option<String> {
    take_column(field)
        .and_then(|(col, rest)| is_alias_tail(rest).then_some(col))
        .or_else(|| function_column(field))
}

/// Kata kunci di depan item yang dilewati `sql_metadata` (kolom sesudahnya yang dikembalikan).
const KW_SKIP: &[&str] = &[
    "all", "and", "any", "as", "between", "case", "distinct", "having", "in", "like", "not", "or",
    "regexp", "rlike", "where",
];
/// Kata kunci di depan kolom yang membuat `Parser(...).columns` kosong (`extract_fieldnames(field)[0]` IndexError).
const KW_EMPTY: &[&str] = &[
    "alter",
    "create",
    "cross",
    "current_date",
    "current_time",
    "current_timestamp",
    "current_user",
    "drop",
    "else",
    "except",
    "false",
    "for",
    "from",
    "grant",
    "inner",
    "insert",
    "intersect",
    "into",
    "join",
    "localtime",
    "localtimestamp",
    "null",
    "on",
    "outer",
    "returning",
    "revoke",
    "rollback",
    "select",
    "then",
    "true",
    "union",
    "using",
    "when",
    "with",
];
/// Kata kunci yang di depan kolom ber-backtick tidak lagi dibaca sebagai kolom (tanpa backtick: kolom).
const KW_COL_UNLESS_BACKTICK: &[&str] = &[
    "binary",
    "charset",
    "distinctrow",
    "force",
    "high_priority",
    "ignore",
    "interval",
    "key",
    "mod",
    "separator",
    "sql_big_result",
    "sql_buffer_result",
    "sql_calc_found_rows",
    "sql_no_cache",
    "sql_small_result",
    "values",
];
/// Kata kunci yang hasilnya tidak seragam antar bentuk (AttributeError, alias, backtick).
const KW_IRREGULAR: &[&str] = &["fetch", "straight_join", "xor"];

/// Hasil `sql_metadata` untuk item yang diawali kata kunci SQL.
#[derive(Debug, PartialEq, Eq)]
enum Keyworded {
    /// Bukan kata kunci yang ditangani khusus: kata itu sendiri dibaca sebagai kolom.
    No,
    /// Kolom sesudah kata kunci.
    Column(String),
    /// `[]`: `extract_fieldnames(field)[0]` IndexError.
    Empty,
    /// Bentuk yang belum diverifikasi: D-4.
    Unknown,
}

/// Item yang diawali kata kunci SQL diikuti whitespace, menurut `sql_metadata.Parser(f"select {field} from
/// _dummy").columns` oracle (temuan review M2 QRY2-3; 700 kata `information_schema.KEYWORDS` dengan bentuk
/// `K status`, `` K `status` ``, `K status as s`, `K nope`, `K sum(qty)`, `K tabX.status`, 8 Des 2026). Hanya bentuk
/// yang seragam di semua bentuk itu yang ditiru; sisanya [`Keyworded::Unknown`] (D-4 S-QUERY-03). Kata kunci
/// beruntun (`distinct distinct status` -> `[]`) juga D-4.
fn keyword_lead(field: &str) -> Keyworded {
    let Some((word, rest)) = take_ident(field) else {
        return Keyworded::No;
    };
    if field.starts_with('`') {
        return Keyworded::No;
    }
    let word = word.to_ascii_lowercase();
    let is = |list: &[&str]| list.contains(&word.as_str());
    if rest.is_empty() {
        // Kata kunci sendirian (sisa whitespace tepi yang dibuang, atau item daftar berkoma): `sql_metadata`
        // memberi `[]` untuk kata kunci ini tanpa whitespace; dengan whitespace belum diverifikasi.
        let special = is(KW_SKIP) || is(KW_EMPTY) || is(KW_IRREGULAR) || word == "unique";
        return if special {
            Keyworded::Unknown
        } else {
            Keyworded::No
        };
    }
    if !rest.starts_with(|c: char| c.is_ascii_whitespace()) {
        return Keyworded::No;
    }
    let rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace());
    let backtick = rest.starts_with('`');
    let next_is_keyword = take_ident(rest).is_some_and(|(w, _)| {
        !rest.starts_with('`') && {
            let w = w.to_ascii_lowercase();
            [KW_SKIP, KW_EMPTY, KW_COL_UNLESS_BACKTICK, KW_IRREGULAR]
                .iter()
                .any(|l| l.contains(&w.as_str()))
                || w == "unique"
        }
    });
    let skip = if is(KW_SKIP) || (word == "unique" && !backtick) {
        true
    } else if is(KW_EMPTY) {
        false
    } else if is(KW_IRREGULAR)
        || (is(KW_COL_UNLESS_BACKTICK) && (backtick || (word == "interval" && rest.contains('.'))))
    {
        return Keyworded::Unknown;
    } else {
        return Keyworded::No;
    };
    if next_is_keyword {
        return Keyworded::Unknown;
    }
    if skip {
        return extract_plain(rest).map_or(Keyworded::Unknown, Keyworded::Column);
    }
    match take_column(rest) {
        Some((_, tail)) if is_alias_tail(tail) => Keyworded::Empty,
        _ => Keyworded::Unknown,
    }
}

/// Kolom pertama satu item SELECT. `Err` hanya untuk IndexError `extract_fieldnames(field)[0]`, dan hanya bila
/// `allow_empty` (item tunggal; di daftar berkoma bentuk itu belum diverifikasi, D-4).
fn extract_single(field: &str, allow_empty: bool) -> FrappeResult<Option<String>> {
    Ok(match keyword_lead(field) {
        Keyworded::No => extract_plain(field),
        Keyworded::Column(c) => Some(c),
        Keyworded::Empty if allow_empty => {
            return Err(FrappeError::new(
                ExcType::IndexError,
                "list index out of range",
            ));
        }
        Keyworded::Empty | Keyworded::Unknown => None,
    })
}

/// `extract_fieldnames(field)[0]` untuk bentuk kolom yang dipakai Desk: tanpa karakter khusus apa adanya,
/// `` `tabX`.`f` ``/`tabX.f`/`` `f` `` dengan alias opsional menjadi `tabX.f`/`f`, fungsi sederhana `f(kolom)`
/// menjadi kolom (supaya mesin query menolaknya seperti upstream), dan daftar berkoma (`name, title as t`)
/// menjadi kolom item pertama yang bukan literal angka. Diverifikasi terhadap `sql_metadata` oracle. Ekspresi
/// lain dijawab D-4.
fn extract_fieldname(field: &str) -> FrappeResult<String> {
    if !has_special_char(field) || field == "*" {
        return Ok(field.to_owned());
    }
    // `sql_metadata` (sqlparse) membuang whitespace di tepi item (temuan review M2 QRY2-5, oracle 8 Des 2026:
    // " title" -> title, "name\t" -> name, "sum(qty) " -> qty). Hanya whitespace ASCII; whitespace Unicode lain
    // tetap lewat jalur bentuk lain (D-4).
    let field = field.trim_matches(|c: char| c.is_ascii_whitespace() || c == '\x0b');
    let parsed = match split_select_list(field) {
        Some(items) => match items.iter().map(|i| i.trim()).find(|i| !py::is_digit(i)) {
            Some(item) => extract_single(item, false)?,
            None => None,
        },
        None => extract_single(field, true)?,
    };
    // STUB S-QUERY-03: `sql_metadata.Parser(...).columns` untuk ekspresi SQL lain.
    parsed.ok_or_else(|| {
        FrappeError::not_implemented(format!("field reportview berbentuk ekspresi SQL ({field})"))
    })
}

/// `get_parenttype_and_fieldname(field, data)` lalu `get_meta_and_docfield`: meta DocType field dan apakah
/// field ada.
async fn meta_and_docfield(
    ctx: &mut Ctx,
    field: &str,
    data_doctype: &str,
) -> FrappeResult<(Arc<DocMeta>, Option<String>)> {
    let (parenttype, fieldname) = if field.contains('.') {
        let parts: Vec<&str> = field.split('.').collect();
        let (first, second) = (parts[0], parts.get(1).copied().unwrap_or(""));
        let main = karat_meta::get_meta(ctx, data_doctype).await?;
        match main.get_field(first) {
            None if first.starts_with("tab") => (first[3..].to_owned(), second.to_owned()),
            None => {
                return Err(FrappeError::new(
                    ExcType::AttributeError,
                    "'NoneType' object has no attribute 'options'",
                ));
            }
            Some(df) => (df.options().unwrap_or("None").to_owned(), second.to_owned()),
        }
    } else {
        (data_doctype.to_owned(), field.trim_matches('`').to_owned())
    };
    let meta = karat_meta::get_meta(ctx, &parenttype).await?;
    let has = meta
        .get_field(&fieldname)
        .map(|df| df.fieldname().unwrap_or_default().to_owned());
    Ok((meta, has))
}

/// `list.remove(x)`: buang elemen pertama yang sama.
fn remove_first(list: &mut Vec<Json>, item: &Json) {
    if let Some(i) = list.iter().position(|x| x == item) {
        list.remove(i);
    }
}

/// `validate_fields(data)`.
async fn validate_fields(ctx: &mut Ctx, data: &mut Data) -> FrappeResult<()> {
    let doctype = doctype_of(data)?;
    // `update_wildcard_field_param`.
    let wildcard = match data.get("fields") {
        Some(Json::String(s)) => s == "*",
        Some(Json::Array(a)) => a.len() == 1 && a[0].as_str() == Some("*"),
        _ => false,
    };
    if wildcard {
        let meta = karat_meta::get_meta(ctx, &doctype).await?;
        // `get_permitted_fields(doctype, parenttype=data.parenttype or data.parent_doctype)`: DocPerm parent
        // (`Meta.get_permissions(parenttype)` -> `frappe.get_meta(parenttype)`) hanya untuk child table yang tidak
        // berhenti lebih dulu (DocType inti selain User, DocType yang kolomnya semua `default_fields`).
        let parent = ["parenttype", "parent_doctype"]
            .iter()
            .find_map(|k| data.get(*k).filter(|v| py::truthy(v)).cloned());
        let early = {
            let core = karat_db::query::MODEL_CORE_DOCTYPES.contains(&doctype.as_str())
                && doctype != "User";
            let only_default = meta
                .valid_columns()
                .iter()
                .all(|c| karat_db::query::DEFAULT_FIELDS.contains(&c.as_str()));
            core || only_default
        };
        let parenttype = match parent {
            Some(Json::String(p)) => Some(p),
            Some(other) if meta.istable() && !early => {
                // STUB S-QUERY-03: `parenttype` bukan str (`frappe.get_meta(<nilai>)`).
                return Err(FrappeError::not_implemented(format!(
                    "reportview fields * dengan parenttype bertipe {}",
                    py::type_name(&other)
                )));
            }
            _ => None,
        };
        // `get_permitted_fields(doctype, parenttype=..., ignore_virtual=True)` untuk session user
        // (`model/__init__.py`; `only_has_select_perm` dan `get_permlevel_access` memakai `frappe.session.user`).
        let user = ctx.user.clone();
        let fields = karat_perm::fields::permitted_fields(
            ctx,
            &doctype,
            parenttype.as_deref(),
            &user,
            None,
            true,
        )
        .await?;
        data.insert(
            "fields".into(),
            Json::Array(fields.into_iter().map(Json::String).collect()),
        );
    }

    // `for field in list(data.fields or [])`: str -> karakter, dict -> key, angka -> TypeError.
    let raw = match data.get("fields") {
        Some(v) if py::truthy(v) => v.clone(),
        _ => return Ok(()),
    };
    let snapshot = py::iterate(&raw).map_err(|e| FrappeError::from(QueryError::from(e)))?;
    let mut fields = match &raw {
        Json::Array(a) => a.clone(),
        _ => Vec::new(),
    };
    // `data.fields.remove(field)` hanya ada untuk list.
    let remove = |fields: &mut Vec<Json>, field: &Json| -> FrappeResult<()> {
        if !raw.is_array() {
            return Err(FrappeError::new(
                ExcType::AttributeError,
                format!("'{}' object has no attribute 'remove'", py::type_name(&raw)),
            ));
        }
        remove_first(fields, field);
        Ok(())
    };
    for field in &snapshot {
        let f = match field {
            Json::Object(_) => continue,
            Json::String(s) => s.as_str(),
            // `extract_fieldnames` ber-`lru_cache`: argumen list di-hash lebih dulu.
            Json::Array(_) => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    "unhashable type: 'list'",
                ));
            }
            other => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    format!(
                        "expected string or bytes-like object, got '{}'",
                        py::type_name(other)
                    ),
                ));
            }
        };
        let fieldname = extract_fieldname(f)?;
        if fieldname.is_empty() {
            return Err(invalid_field(&fieldname));
        }
        let last = fieldname.rsplit('.').next().unwrap_or("").trim_matches('`');
        if last == "_comments" {
            remove(&mut fields, field)?;
            continue;
        }
        if is_standard(&fieldname) {
            continue;
        }
        let (meta, df) = meta_and_docfield(ctx, &fieldname, &doctype).await?;
        let Some(df_name) = df else {
            if wildcard {
                continue;
            }
            return Err(invalid_field(&fieldname));
        };
        let Some(df) = meta.get_field(&df_name) else {
            continue;
        };
        // `df.fieldname in meta.get_high_permlevel_fields()` lalu `df.get("permlevel") not in
        // meta.get_permlevel_access(parenttype=data.doctype)` (session user; child table memakai DocPerm
        // `data.doctype`, perm.md jebakan 21).
        if df.get_int("permlevel") > 0 {
            let user = ctx.user.clone();
            let access =
                karat_perm::fields::permlevel_access(ctx, &meta, "read", Some(&doctype), &user)
                    .await?;
            if !access.contains(&karat_core::meta::permlevel_of(df)) {
                remove(&mut fields, field)?;
            }
        }
    }
    if raw.is_array() {
        data.insert("fields".into(), Json::Array(fields));
    }
    Ok(())
}

/// Nama field filter sebagai teks.
fn filter_fieldname(v: &Json) -> FrappeResult<&str> {
    v.as_str().ok_or_else(|| {
        // STUB S-QUERY-03: `is_standard`/`get_meta_and_docfield` pada nilai bukan str.
        FrappeError::not_implemented(format!(
            "nama field filter reportview bertipe {}",
            py::type_name(v)
        ))
    })
}

/// `validate_filters(data, filters)`.
async fn validate_filters(ctx: &mut Ctx, doctype: &str, filters: &Json) -> FrappeResult<()> {
    let py_err = |e: py::PyErr| FrappeError::from(QueryError::from(e));
    if let Json::Array(conditions) = filters {
        for condition in conditions {
            if py::len(condition).map_err(py_err)? == 3 {
                let first = py::index(condition, 0).map_err(py_err)?;
                let fieldname = filter_fieldname(&first)?;
                if is_standard(fieldname) {
                    continue;
                }
                let (_, df) = meta_and_docfield(ctx, fieldname, doctype).await?;
                if df.is_none() {
                    return Err(invalid_field(fieldname));
                }
            } else {
                let second = py::index(condition, 1).map_err(py_err)?;
                let fieldname = filter_fieldname(&second)?;
                if is_standard(fieldname) {
                    continue;
                }
                let first = py::index(condition, 0).map_err(py_err)?;
                let dt = match &first {
                    Json::String(s) => s.clone(),
                    Json::Null => "None".into(),
                    other => {
                        return Err(FrappeError::not_implemented(format!(
                            "DocType filter reportview bertipe {}",
                            py::type_name(other)
                        )));
                    }
                };
                let meta = karat_meta::get_meta(ctx, &dt).await?;
                if meta.get_field(fieldname).is_none() {
                    return Err(invalid_field(fieldname));
                }
            }
        }
    } else {
        for key in py::iterate(filters).map_err(py_err)? {
            let fieldname = filter_fieldname(&key)?;
            if is_standard(fieldname) {
                continue;
            }
            let (_, df) = meta_and_docfield(ctx, fieldname, doctype).await?;
            if df.is_none() {
                return Err(invalid_field(fieldname));
            }
        }
    }
    Ok(())
}

/// `clean_params(data)`: buang `DISALLOWED_PARAMS`.
pub fn clean_params(data: &mut Map<String, Json>) {
    for p in DISALLOWED_PARAMS {
        data.shift_remove(p);
    }
}

/// `str(x)` Python untuk nilai form (pesan `Field not permitted in query: None`).
fn py_str(v: Option<&Json>) -> String {
    match v {
        None | Some(Json::Null) => "None".into(),
        Some(v) => py::str_of(v),
    }
}

/// `setup_group_by(data)`: kolom agregat `{FUNC: "`tabX`.`f`", "as": "_aggregate_column"}` untuk sidebar
/// group-by Desk (`count`/`sum`/`avg` atas `aggregate_on_doctype.aggregate_on_field`).
async fn setup_group_by(ctx: &mut Ctx, data: &mut Data) -> FrappeResult<()> {
    if !(data.get("group_by").is_some_and(py::truthy)
        && data.get("aggregate_function").is_some_and(py::truthy))
    {
        return Ok(());
    }
    let func = match data.get("aggregate_function") {
        Some(Json::String(s)) => s.to_lowercase(),
        Some(other) => {
            return Err(FrappeError::new(
                ExcType::AttributeError,
                format!("'{}' object has no attribute 'lower'", py::type_name(other)),
            ));
        }
        None => return Ok(()),
    };
    if !["count", "sum", "avg"].contains(&func.as_str()) {
        return Err(FrappeError::throw(
            ExcType::ValidationError,
            "Invalid aggregate function",
        ));
    }
    // `frappe.db.has_column(doctype, column)`: `get_table_columns("tab" + doctype)` lalu `column in columns`.
    let on_doctype = match data.get("aggregate_on_doctype") {
        Some(Json::String(s)) => s.clone(),
        other => {
            let ty = other.map_or("NoneType", py::type_name);
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!("can only concatenate str (not \"{ty}\") to str"),
            ));
        }
    };
    let columns = karat_meta::schema::table_columns(ctx, &on_doctype).await?;
    if columns.is_empty() {
        return Err(karat_db::query::mysqldb::table_missing(&on_doctype).into());
    }
    let on_field = data.get("aggregate_on_field");
    let has = matches!(on_field, Some(Json::String(f)) if columns.iter().any(|c| c == f));
    if !has {
        return Err(invalid_field(&py_str(on_field)));
    }
    let field = format!("`tab{on_doctype}`.`{}`", py_str(on_field));
    let mut agg = Map::new();
    agg.insert(func.to_uppercase(), Json::String(field));
    agg.insert("as".into(), Json::String("_aggregate_column".into()));
    match data.get_mut("fields") {
        Some(Json::Array(a)) => a.push(Json::Object(agg)),
        other => {
            let ty = other.map_or("NoneType", |v| py::type_name(v));
            return Err(FrappeError::new(
                ExcType::AttributeError,
                format!("'{ty}' object has no attribute 'append'"),
            ));
        }
    }
    for key in [
        "aggregate_on_doctype",
        "aggregate_on_field",
        "aggregate_function",
    ] {
        data.shift_remove(key);
    }
    Ok(())
}

/// `validate_args(data)`: `parse_json`, `setup_group_by`, `validate_fields`, `validate_filters`, `strict =
/// None`. Dipakai juga `frappe.client.get_list` (tahap S11).
pub async fn validate_args(ctx: &mut Ctx, data: &mut Map<String, Json>) -> FrappeResult<()> {
    parse_json(data)?;
    setup_group_by(ctx, data).await?;
    validate_fields(ctx, data).await?;
    let doctype = doctype_of(data)?;
    for key in ["filters", "or_filters"] {
        if let Some(f) = data.get(key).filter(|f| py::truthy(f)).cloned() {
            validate_filters(ctx, &doctype, &f).await?;
        }
    }
    data.insert("strict".into(), Json::Null);
    Ok(())
}

/// `get_form_params()`: `frappe._dict(form_dict)` -> `clean_params` -> `validate_args`.
async fn get_form_params(ctx: &mut Ctx) -> FrappeResult<Data> {
    let mut data = ctx.form_dict.clone();
    clean_params(&mut data);
    validate_args(ctx, &mut data).await?;
    Ok(data)
}

/// `is_virtual_doctype(doctype)` (`frappe.get_meta(doctype).is_virtual`).
async fn guard_virtual(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Arc<DocMeta>> {
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    if meta.is_virtual() {
        // STUB S-QUERY-03: `controller.get_list`/`get_count` DocType virtual.
        return Err(FrappeError::not_implemented(format!(
            "reportview DocType virtual {doctype}"
        )));
    }
    Ok(meta)
}

/// `reportview.execute(doctype, **args)`: `DatabaseQuery(doctype).execute(**kwargs)`.
struct Execute {
    doctype: String,
    args: ExecuteArgs,
}

fn prepare_execute(data: &Data) -> FrappeResult<Execute> {
    let doctype = doctype_of(data)?;
    let mut kwargs = data.clone();
    kwargs.shift_remove("doctype");
    let args = ExecuteArgs::from_kwargs(kwargs)?;
    Ok(Execute { doctype, args })
}

/// `DatabaseQuery.execute` lalu `_save_user_settings`. `None`: `run` falsy (JSON `false`/`0`), execute
/// mengembalikan objek `QueryBuilder` pypika sebelum `_save_user_settings` ([`QueryError::NotRun`]).
async fn execute(ctx: &mut Ctx, data: &Data) -> FrappeResult<Option<QueryOutput>> {
    let ex = prepare_execute(data)?;
    // `DatabaseQuery(doctype).execute(**kwargs)`: `user` dibuang `clean_params`, jadi session user.
    let mut log = Vec::new();
    let res = DatabaseQuery {
        doctype: &ex.doctype,
    }
    .execute(&mut PermEnv::new(ctx, None), &ex.args, &mut log)
    .await;
    ctx.debug_log.extend(log);
    let rows = match res {
        Err(QueryError::NotRun) => return Ok(None),
        other => other?,
    };
    if ex.args.get("save_user_settings").is_some_and(py::truthy) {
        save_user_settings(ctx, &ex.doctype, &ex.args).await?;
    }
    Ok(Some(rows))
}

/// `DatabaseQuery._save_user_settings` dari `execute`: `user_settings` teks di-`json.loads` di luar `try`;
/// sisanya selalu gagal diam-diam di upstream (`str.update`/`dict.update("{}")` melempar dan ditelan), jadi
/// efek nyatanya hanya `get_user_settings(doctype)` yang mengisi cache `_user_settings` saat kosong.
async fn save_user_settings(ctx: &mut Ctx, doctype: &str, args: &ExecuteArgs) -> FrappeResult<()> {
    if let Some(Json::String(s)) = args.get("user_settings")
        && !s.is_empty()
    {
        loads(s)?;
    }
    if doctype.is_empty() {
        return Ok(());
    }
    if let Err(e) = karat_meta::user_settings::get_user_settings(ctx, doctype, false).await {
        tracing::debug!(error = %e, "_save_user_settings ditelan seperti upstream");
    }
    Ok(())
}

/// `add_user_info(user, user_info)` untuk satu user: `frappe.get_all("User", {"name": ("in", missing)},
/// ["full_name", "user_image", "name", "email", "time_zone"])`. `pub(crate)` sejak S8 W4 (M4-D11): dipakai ulang
/// S13 `get_user_info_for_viewers` (`frappe/desk/form/load.py:get_user_info_for_viewers`, `form/viewers.rs`).
pub(crate) async fn add_user_info(
    ctx: &mut Ctx,
    user: &str,
    user_info: &mut Map<String, Json>,
) -> FrappeResult<()> {
    if user.is_empty() || user_info.contains_key(user) {
        return Ok(());
    }
    let args = ExecuteArgs::new()
        .set("filters", serde_json::json!({"name": ["in", [user]]}))
        .set(
            "fields",
            serde_json::json!(["full_name", "user_image", "name", "email", "time_zone"]),
        );
    let rows = karat_db::query::run_list(&mut CtxEnv::new(ctx), "User", args).await?;
    for info in rows {
        let name = info.get("name").cloned().unwrap_or(Value::Null);
        let key = match &name {
            Value::Str(s) => s.clone(),
            other => match other.to_json() {
                Json::String(s) => s,
                j => j.to_string(),
            },
        };
        let full_name = match info.get("full_name") {
            Some(v) if karat_core::meta::value_truthy(Some(v)) => v.to_json(),
            _ => name.to_json(),
        };
        let entry = user_info
            .entry(key)
            .or_insert_with(|| Json::Object(Map::new()));
        if let Json::Object(m) = entry {
            m.insert("fullname".into(), full_name);
            m.insert(
                "image".into(),
                info.get("user_image").map_or(Json::Null, Value::to_json),
            );
            m.insert("name".into(), name.to_json());
            m.insert(
                "email".into(),
                info.get("email").map_or(Json::Null, Value::to_json),
            );
            m.insert(
                "time_zone".into(),
                info.get("time_zone").map_or(Json::Null, Value::to_json),
            );
        }
    }
    Ok(())
}

/// `compress(data)`: `[]` untuk hasil kosong, selain itu `{keys, values, user_info}`. Baris bukan dict (`pluck`,
/// `as_list`) gagal seperti Python: `list(data[0])` lalu `row.get(key)`.
async fn compress(ctx: &mut Ctx, out: QueryOutput) -> FrappeResult<Json> {
    let rows = match out {
        QueryOutput::Dicts(rows) => rows,
        other if other.is_empty() => return Ok(Json::Array(Vec::new())),
        QueryOutput::Lists(_) => {
            return Err(FrappeError::new(
                ExcType::AttributeError,
                // `Database.sql(as_dict=False)` tanpa `as_list`: tuple MySQLdb.
                "'tuple' object has no attribute 'get'",
            ));
        }
        QueryOutput::Pluck(vals) => {
            return Err(match vals.first() {
                Some(Value::Str(_)) => FrappeError::new(
                    ExcType::AttributeError,
                    "'str' object has no attribute 'get'",
                ),
                Some(
                    v @ (Value::Null
                    | Value::Int(_)
                    | Value::Date(_)
                    | Value::Datetime(_)
                    | Value::Time(_)),
                ) => {
                    let ty = match v {
                        Value::Null => "NoneType",
                        Value::Int(_) => "int",
                        Value::Date(_) => "datetime.date",
                        Value::Datetime(_) => "datetime.datetime",
                        _ => "datetime.timedelta",
                    };
                    FrappeError::new(ExcType::TypeError, format!("'{ty}' object is not iterable"))
                }
                // STUB S-QUERY-03: `list(Decimal|float)` (tipe mysqlclient tidak dibedakan Karat).
                _ => FrappeError::not_implemented(
                    "reportview.get pluck dengan nilai pertama bukan teks",
                ),
            });
        }
    };
    let Some(first) = rows.first() else {
        return Ok(Json::Array(Vec::new()));
    };
    let keys: Vec<String> = first.keys().cloned().collect();
    let mut values = Vec::with_capacity(rows.len());
    let mut user_info = Map::new();
    for row in &rows {
        values.push(Json::Array(
            keys.iter()
                .map(|k| row.get(k).map_or(Json::Null, Value::to_json))
                .collect(),
        ));
        // Avatar assignment.
        if let Some(Value::Str(assign)) = row.get("_assign")
            && !assign.is_empty()
        {
            let users = loads(assign)?;
            let users = match users {
                Json::Array(items) => items,
                Json::String(s) => s.chars().map(|c| Json::String(c.to_string())).collect(),
                other => {
                    // STUB S-QUERY-03: `_assign` berisi JSON selain list/str.
                    return Err(FrappeError::not_implemented(format!(
                        "_assign bertipe {}",
                        py::type_name(&other)
                    )));
                }
            };
            for u in users {
                match u {
                    Json::String(s) => add_user_info(ctx, &s, &mut user_info).await?,
                    v if !py::truthy(&v) => {}
                    other => {
                        return Err(FrappeError::not_implemented(format!(
                            "user _assign bertipe {}",
                            py::type_name(&other)
                        )));
                    }
                }
            }
        }
    }
    let mut out = Map::new();
    out.insert(
        "keys".into(),
        Json::Array(keys.into_iter().map(Json::String).collect()),
    );
    out.insert("values".into(), Json::Array(values));
    out.insert("user_info".into(), Json::Object(user_info));
    Ok(Json::Object(out))
}

/// `parse_field(field)`: `(doctype, fieldname)`; `None` = `ValueError` (dict agregat qb, atau `count(`/`sum(`/`avg(`).
/// `"`tabX`.`f`"` -> `("X", "f")` (`table[4:-1]`, `column.strip("`")`).
fn parse_field(field: &str) -> Option<(Option<String>, String)> {
    let key = field.split(" as ").next().unwrap_or_default();
    if ["count(", "sum(", "avg("]
        .iter()
        .any(|p| key.starts_with(p))
    {
        return None;
    }
    if key.contains('.') {
        let mut parts = key.splitn(3, '.');
        let table = parts.next().unwrap_or_default();
        let column = parts.next().unwrap_or_default();
        let chars: Vec<char> = table.chars().collect();
        let doctype: String = if chars.len() > 5 {
            chars[4..chars.len() - 1].iter().collect()
        } else {
            String::new()
        };
        return Some((Some(doctype), column.trim_matches('`').to_owned()));
    }
    Some((None, key.trim_matches('`').to_owned()))
}

/// `str.capitalize()` (huruf pertama besar, sisanya kecil).
fn py_capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first
            .to_uppercase()
            .chain(chars.as_str().to_lowercase().chars())
            .collect(),
        None => String::new(),
    }
}

/// `get_field_info(fields, parent_doctype)` tanpa `label` (label hanya dipakai `export_query`): `fieldname`,
/// `fieldtype`, `options`, `ignore_user_permissions` per field, termasuk default df (`owner`/`modified_by` Link User)
/// dan `frappe.get_meta(options)` untuk Link (cek `translated_doctype`, error DocType tak dikenal diteruskan).
pub(crate) async fn get_field_info(
    ctx: &mut Ctx,
    fields: &[Json],
    parent_doctype: &str,
) -> FrappeResult<Vec<crate::search::link_title::LinkColumn>> {
    use crate::search::link_title::LinkColumn;
    let mut out = Vec::with_capacity(fields.len());
    for field in fields {
        let parsed = match field {
            Json::String(f) => parse_field(f),
            Json::Object(_) => None,
            other => {
                return Err(FrappeError::new(
                    ExcType::AttributeError,
                    format!("'{}' object has no attribute 'split'", py::type_name(other)),
                ));
            }
        };
        let (doctype, fieldname) = match parsed {
            Some((doctype, fieldname)) => (doctype.filter(|d| !d.is_empty()), fieldname),
            None => {
                let fieldname = match field {
                    // `next(f for f in field if f != "as")`.
                    Json::Object(m) => m
                        .keys()
                        .find(|k| *k != "as")
                        .cloned()
                        .ok_or_else(|| FrappeError::new(ExcType::Exception, "StopIteration"))?,
                    Json::String(f) => f.split('(').next().unwrap_or_default().to_owned(),
                    _ => String::new(),
                };
                (None, py_capitalize(&fieldname))
            }
        };
        let doctype = doctype.unwrap_or_else(|| parent_doctype.to_owned());
        if doctype == parent_doctype && fieldname == "name" {
            out.push(LinkColumn {
                fieldname,
                fieldtype: "Data".into(),
                options: None,
                ignore_user_permissions: false,
            });
            continue;
        }
        let meta = karat_meta::get_meta(ctx, &doctype).await?;
        let info = if let Some(df) = meta.get_field(&fieldname) {
            LinkColumn {
                fieldname: df.fieldname().unwrap_or_default().to_owned(),
                fieldtype: df.fieldtype().to_owned(),
                options: df.options().map(str::to_owned),
                ignore_user_permissions: df.truthy("ignore_user_permissions"),
            }
        } else if let Some(df) = karat_core::model::get_default_df(&fieldname) {
            LinkColumn {
                fieldname: df.fieldname,
                fieldtype: df.fieldtype.to_owned(),
                options: df.options.map(str::to_owned),
                ignore_user_permissions: false,
            }
        } else {
            LinkColumn {
                fieldname,
                fieldtype: "Data".into(),
                options: None,
                ignore_user_permissions: false,
            }
        };
        if info.fieldtype == "Link"
            && let Some(options) = info.options.as_deref().filter(|o| !o.is_empty())
        {
            // `frappe.get_meta(options).translated_doctype` (menentukan `translatable`).
            karat_meta::get_meta(ctx, options).await?;
        }
        out.push(info);
    }
    Ok(out)
}

/// `get_result_key(field, info)`: alias `x as y` (`strip(" '`\"")`), selain itu `info["fieldname"]`.
fn get_result_key(field: &Json, fieldname: &str) -> String {
    if let Json::String(f) = field
        && let Some((_, alias)) = f.split_once(" as ")
    {
        return alias
            .trim_matches(|c| matches!(c, ' ' | '\'' | '`' | '"'))
            .to_owned();
    }
    fieldname.to_owned()
}

/// `send_compressed_link_titles(args, data)` (FR-DESK-4, S8 W4): hasil `compress` berbaris (dict) mendapat
/// `_link_titles` (judul kolom Link ke DocType `show_title_field_in_link`); hasil kosong (`[]`) tidak.
async fn send_compressed_link_titles(ctx: &mut Ctx, data: &Data, out: &Json) -> FrappeResult<()> {
    let Json::Object(compressed) = out else {
        return Ok(());
    };
    let doctype = doctype_of(data)?;
    // `zip(args.fields, get_field_info(args.fields, ...))`: `args.fields` diiterasi seperti Python.
    let fields: Vec<Json> = match data.get("fields") {
        Some(Json::Array(items)) => items.clone(),
        Some(Json::String(s)) => s.chars().map(|c| Json::String(c.to_string())).collect(),
        Some(Json::Object(m)) => m.keys().map(|k| Json::String(k.clone())).collect(),
        other => {
            let ty = other.map_or("NoneType", py::type_name);
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!("'{ty}' object is not iterable"),
            ));
        }
    };
    let infos = get_field_info(ctx, &fields, &doctype).await?;
    let mut by_key: Vec<(String, crate::search::link_title::LinkColumn)> = Vec::new();
    for (field, info) in fields.iter().zip(infos) {
        let key = get_result_key(field, &info.fieldname);
        match by_key.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = info,
            None => by_key.push((key, info)),
        }
    }
    let columns: Vec<Option<crate::search::link_title::LinkColumn>> = compressed
        .get("keys")
        .and_then(Json::as_array)
        .map(|keys| {
            keys.iter()
                .map(|k| {
                    let k = k.as_str()?;
                    by_key
                        .iter()
                        .find(|(key, _)| key == k)
                        .map(|(_, i)| i.clone())
                })
                .collect()
        })
        .unwrap_or_default();
    let rows = compressed
        .get("values")
        .and_then(Json::as_array)
        .cloned()
        .unwrap_or_default();
    let titles = crate::search::link_title::get_report_link_titles(ctx, &columns, &rows).await?;
    crate::search::link_title::send_link_titles(ctx, titles);
    Ok(())
}

/// `@frappe.whitelist() @frappe.read_only() def get()`.
fn get<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let mut data = get_form_params(ctx).await?;
        let with_link_titles = data
            .shift_remove("with_link_titles")
            .is_some_and(|v| py::sbool(&v));
        let doctype = doctype_of(&data)?;
        guard_virtual(ctx, &doctype).await?;
        let Some(rows) = execute(ctx, &data).await? else {
            // `compress(query)`: objek QueryBuilder truthy, `list(data[0])` ->
            // `pypika/terms.py:Term.__getitem__` (teks pypika apa adanya, tanpa kutip pembuka).
            return Err(FrappeError::new(
                ExcType::TypeError,
                "Field' object is not subscriptable",
            ));
        };
        let out = compress(ctx, rows).await?;
        if with_link_titles {
            send_compressed_link_titles(ctx, &data, &out).await?;
        }
        Ok(Some(out))
    })
}

/// `@frappe.whitelist() @frappe.read_only() def get_list()`: hasil tanpa `compress`.
fn get_list<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let data = get_form_params(ctx).await?;
        let doctype = doctype_of(&data)?;
        guard_virtual(ctx, &doctype).await?;
        match execute(ctx, &data).await? {
            Some(out) => Ok(Some(out.to_json())),
            // Objek query dikembalikan ke respons: `json_handler` gagal di `build_response` dan sekali lagi di
            // `report_error`, exception lolos ke gunicorn (500 HTML polos).
            None => Err(QueryError::NotRun.into()),
        }
    })
}

/// `@frappe.whitelist() @frappe.read_only() def get_count() -> int | None`.
fn get_count<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(get_count_from_form(ctx))
}

/// Isi `reportview.get_count()` yang membaca seluruh `frappe.form_dict` (dipakai juga `frappe.client.get_count`
/// dan `/api/v2/doctype/<dt>/count`, tahap S11, setelah `form_dict` diisi).
pub async fn get_count_from_form(ctx: &mut Ctx) -> MethodResult {
    {
        let mut data = get_form_params(ctx).await?;
        let doctype = doctype_of(&data)?;
        guard_virtual(ctx, &doctype).await?;
        let distinct = data.get("distinct").is_some_and(py::sbool);
        data.insert("distinct".into(), Json::Bool(distinct));
        let limit = data.get("limit").map_or(0, karat_core::pystr::cint);
        data.insert("limit".into(), Json::from(limit));
        data.insert("order_by".into(), Json::Null);
        data.insert(
            "fields".into(),
            Json::Array(vec![Json::String(format!("`tab{doctype}`.name"))]),
        );
        if data.contains_key("run") {
            // `execute(**args, run=0)` dengan key `run` di args.
            return Err(FrappeError::new(
                ExcType::TypeError,
                "frappe.desk.reportview.execute() got multiple values for keyword argument 'run'",
            ));
        }
        let ex = prepare_execute(&data)?;
        let partial = DatabaseQuery {
            doctype: &ex.doctype,
        }
        .get_query(&mut PermEnv::new(ctx, None), &ex.args)
        .await?;
        let Some(partial) = partial else {
            // `ignore_ddl` tanpa tabel: `execute` memberi `[]`, lalu `frappe.qb.from_([])` gagal saat dirender.
            return Err(FrappeError::new(
                ExcType::AttributeError,
                "'list' object has no attribute 'get_sql'",
            ));
        };
        // Subquery dijalankan MariaDB: kolom tak dikenal ditolak lebih dulu (FR-DB-4, M2-D8).
        partial.check_columns()?;
        let (count_sql, params) = karat_db::qb::build(&partial.count_statement())?;
        // `count_query.run()`/`frappe.db.sql(...)`: error sintaks dicatat `Syntax error in query` (`_debug_messages`).
        let mut log = Vec::new();
        let count = if limit == 0 {
            let res =
                karat_db::query::dbutil::sql(&mut ctx.db, &count_sql, &params, &mut log).await;
            ctx.debug_log.extend(log);
            first_int(&res?)
        } else {
            // Batas waktu 1 detik: hitungan akurat bisa diminta tanpa `limit` (D-6: prefiks dialek statis).
            let timed = format!("SET STATEMENT max_statement_time=1 FOR {count_sql}");
            let res = karat_db::query::dbutil::sql(&mut ctx.db, &timed, &params, &mut log).await;
            ctx.debug_log.extend(log);
            match res {
                Ok(rows) => first_int(&rows),
                Err(e) if e.is_statement_timeout() => None,
                Err(e) => return Err(e.into()),
            }
        };
        if count.is_none() || count == Some(limit) {
            ctx.response_headers.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static(COUNT_CACHE_CONTROL),
            );
        }
        Ok(count.map(Json::from))
    }
}

/// `query.run()[0][0]`.
fn first_int(rows: &[karat_db::Row]) -> Option<i64> {
    rows.first()
        .and_then(|r| r.values().next())
        .map(|v| karat_core::meta::value_cint(Some(v)))
}

pub fn register(reg: &mut Registry) {
    reg.method(MethodSpec::new("frappe.desk.reportview.get", get));
    reg.method(MethodSpec::new("frappe.desk.reportview.get_list", get_list));
    reg.method(MethodSpec::new(
        "frappe.desk.reportview.get_count",
        get_count,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn extract_fieldname_seperti_sql_metadata() {
        // Hasil `extract_fieldnames` oracle (bench console, 7 Des 2026).
        for (input, want) in [
            ("`tabKT Simple`.`name`", "tabKT Simple.name"),
            ("`title`", "title"),
            ("title as t", "title"),
            ("`tabKT Simple`.`title` as t", "tabKT Simple.title"),
            ("`tabKT Simple`.title", "tabKT Simple.title"),
            ("tabKT_Simple.title", "tabKT_Simple.title"),
            ("title as `t x`", "title"),
            ("`tabKT Simple`.`title` AS \"t\"", "tabKT Simple.title"),
            ("*", "*"),
            ("`ti-tle`", "ti-tle"),
            ("1", "1"),
            ("title t", "title"),
            ("title.x", "title.x"),
            ("`tabUser`.`name`", "tabUser.name"),
            ("name", "name"),
            ("count(name)", "name"),
            ("sum(qty) as s", "qty"),
            ("count(*)", "*"),
            ("count(name) as c", "name"),
            ("max(title)", "title"),
            ("count(`tabKT Simple`.`name`)", "tabKT Simple.name"),
            ("concat(title, name)", "title"),
            ("COUNT( qty )", "qty"),
            ("sum(qty)as s", "qty"),
            ("count(distinct name)", "name"),
        ] {
            assert_eq!(extract_fieldname(input).unwrap(), want, "{input}");
        }
        // `sql_metadata` memberi `[]` (IndexError upstream) atau ekspresi lain: D-4.
        // Daftar berkoma: kolom item pertama yang bukan literal angka (sql_metadata oracle 8 Des 2026).
        for (input, want) in [
            ("name, title as t", "name"),
            ("title,name", "title"),
            ("1, title", "title"),
            ("`tabKT Simple`.`title`, qty", "tabKT Simple.title"),
            ("count(name), title", "name"),
            ("title , qty", "title"),
        ] {
            assert_eq!(extract_fieldname(input).unwrap(), want, "{input}");
        }
        // Token setelah spasi dibaca sebagai alias, sisanya diabaikan (sql_metadata oracle 8 Des 2026).
        for (input, want) in [
            ("tabKT Parent.name", "tabKT"),
            ("title x.y", "title"),
            ("a b c", "a"),
            ("title as x.y", "title"),
            ("user.full_name fn", "user.full_name"),
            ("`tabKT Child`.qty x", "tabKT Child.qty"),
            ("tabKT Child . qty", "tabKT"),
        ] {
            assert_eq!(extract_fieldname(input).unwrap(), want, "{input}");
        }
        // Whitespace ASCII di tepi dibuang (QRY2-5, sql_metadata oracle 8 Des 2026).
        for (input, want) in [
            (" title", "title"),
            ("name ", "name"),
            ("name\t", "name"),
            ("\r\nname", "name"),
            (" `title` ", "title"),
            (" title as t", "title"),
            ("`tabKT Simple`.title ", "tabKT Simple.title"),
            (" tabKT Simple.title", "tabKT"),
            ("sum(qty) ", "qty"),
            (" count(*) ", "*"),
            ("name , title", "name"),
        ] {
            assert_eq!(extract_fieldname(input).unwrap(), want, "{input:?}");
        }
        assert!(extract_fieldname("\u{a0}title").is_err());
        // Kata kunci SQL di depan (QRY2-3, sql_metadata oracle 8 Des 2026).
        for (input, want) in [
            ("distinct status", "status"),
            ("DISTINCT status", "status"),
            ("distinct `status`", "status"),
            ("distinct status as s", "status"),
            ("Distinct  title as t", "title"),
            ("distinct name, status", "name"),
            ("distinct `tabKT Simple`.title", "tabKT Simple.title"),
            ("distinct nope", "nope"),
            ("distinct sum(qty)", "qty"),
            ("distinct(status)", "status"),
            ("all status", "status"),
            ("case status", "status"),
            ("not status", "status"),
            ("where status", "status"),
            ("unique status", "status"),
            ("unique `status`", "unique"),
            ("interval status", "interval"),
            ("limit status", "limit"),
            ("binary status", "binary"),
            ("distinctrow status", "distinctrow"),
            ("high_priority status", "high_priority"),
        ] {
            assert_eq!(extract_fieldname(input).unwrap(), want, "{input:?}");
        }
        // `[]` -> IndexError `extract_fieldnames(field)[0]`.
        for input in [
            "select status",
            "from status",
            "null status as s",
            "SELECT `status`",
        ] {
            let e = extract_fieldname(input).unwrap_err();
            assert_eq!(e.exc, ExcType::IndexError, "{input:?}");
        }
        // Hasil sql_metadata tidak seragam: D-4 S-QUERY-03.
        for input in [
            "distinct distinct status",
            "distinct select status",
            "binary `status`",
            "interval tabX.status",
            "xor status",
            "fetch status",
            "straight_join status",
            "select sum(qty)",
            "select status, name",
            "distinct ",
        ] {
            let e = extract_fieldname(input).unwrap_err();
            assert_eq!(e.exc, ExcType::NotImplementedError, "{input:?}");
        }
        assert!(extract_fieldname("title + 1").is_err());
        assert_eq!(
            extract_fieldname("`tabKT Simple`.*").unwrap(),
            "tabKT Simple.*"
        );
        assert!(extract_fieldname("max(*)").is_err());
        assert!(extract_fieldname("ifnull(sum(qty), 0)").is_err());
    }

    #[test]
    fn standar_dan_parse_json() {
        assert!(is_standard("tabKT Simple.name"));
        assert!(is_standard("`tabKT Simple`.`_assign`"));
        assert!(is_standard("parenttype"));
        assert!(!is_standard("title"));

        let mut d: Data = serde_json::from_value(json!({
            "fields": "*",
            "filters": "[]",
            "start": "abc",
            "page_length": "20",
            "or_filters": ""
        }))
        .unwrap();
        parse_json(&mut d).unwrap();
        assert_eq!(
            Json::Object(d),
            json!({
                "fields": ["*"],
                "filters": [],
                "start": 0,
                "page_length": 20,
                "or_filters": "",
                "save_user_settings": true
            })
        );
        let mut bad: Data = serde_json::from_value(json!({"fields": "name"})).unwrap();
        let err = parse_json(&mut bad).unwrap_err();
        assert_eq!(err.exc, ExcType::JSONDecodeError);
        // Posisi dari serde_json (DEV-12); Python: `line 1 column 1 (char 0)`.
        assert!(err.message.starts_with("Expecting value: line 1 column "));
    }

    #[test]
    fn parse_field_dan_result_key() {
        assert_eq!(
            parse_field("`tabKT Child`.`item`"),
            Some((Some("KT Child".into()), "item".into()))
        );
        assert_eq!(parse_field("`titled` as t"), Some((None, "titled".into())));
        assert_eq!(parse_field("count(name) as c"), None);
        assert_eq!(
            parse_field("tab.x"),
            Some((Some(String::new()), "x".into()))
        );
        assert_eq!(get_result_key(&json!("titled as `t`"), "titled"), "t");
        assert_eq!(
            get_result_key(&json!("`tabKT Validate`.`titled`"), "titled"),
            "titled"
        );
        assert_eq!(
            get_result_key(&json!({"COUNT": "name", "as": "c"}), "Count"),
            "Count"
        );
        assert_eq!(py_capitalize("COUNT"), "Count");
        assert_eq!(py_capitalize(""), "");
    }
}
