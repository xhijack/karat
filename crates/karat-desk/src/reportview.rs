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
//! Nilai bukan string dari body JSON (W14, S9): parameter `doctype`, nama field/DocType filter, `_assign`, `pluck`
//! float, `parenttype`, dan key `update` bukan str (S-QUERY-09) mengikuti alur Python upstream (`frappe.get_meta(x)`
//! = `frappe.db.get_value("DocType", x)`); field berkata kunci SQL memakai tabel `sql_metadata` yang di-port
//! ([`keyword_table`], `crates/karat-desk/data/sql_metadata_keywords.tsv`).
//!
//! STUB S-QUERY-03: cabang reportview yang belum di-port (DocType virtual, field ekspresi SQL di luar tabel kata kunci
//! yang butuh parser sqlglot `sql_metadata`, filter empat elemen ber-DocType list/dict yang cocok).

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

/// `data.doctype` reportview: nama (`None` -> `"None"`, seperti `frappe.get_meta(None)` di pesan 404), atau nilai
/// JSON lain dari body JSON (int/float/bool/list/dict; temuan review RULE2-8, W14).
#[derive(Debug, Clone)]
enum DtArg {
    Name(String),
    Other(Json),
}

fn doctype_arg(data: &Data) -> DtArg {
    match data.get("doctype") {
        None | Some(Json::Null) => DtArg::Name("None".into()),
        Some(Json::String(s)) => DtArg::Name(s.clone()),
        Some(other) => DtArg::Other(other.clone()),
    }
}

/// `data.doctype` sebagai teks; pemanggil sudah menyaring nilai bukan teks ([`non_str_doctype`]).
fn doctype_of(data: &Data) -> FrappeResult<String> {
    match doctype_arg(data) {
        DtArg::Name(s) => Ok(s),
        DtArg::Other(v) => Err(str_concat_error(&v)),
    }
}

/// `frappe.get_meta(x)` untuk `x` bukan teks (`model/meta.py:Meta.__init__` -> `Document.load_from_db` ->
/// `frappe.db.get_value("DocType", x, "*")`): float `ValueError`, int/bool `name = <angka>` (MariaDB membandingkan
/// numerik), list `name IN (...)`, dict filter kolom (kolom tak dikenal 1054). Baris ketemu: meta DocType itu (nama
/// teksnya); tidak ketemu: `DoesNotExistError` "DocType <str(x)> not found" (pipeline: 403 untuk selain
/// Administrator).
async fn meta_of_non_str(ctx: &mut Ctx, v: &Json) -> FrappeResult<Arc<DocMeta>> {
    let filters = match v {
        Json::Number(n) if n.as_i64().is_none() && n.as_u64().is_none() => {
            return Err(FrappeError::new(
                ExcType::ValueError,
                "Unsupported filters type: float",
            ));
        }
        Json::Bool(b) => Json::from(i64::from(*b)),
        Json::Null => return Ok(karat_meta::get_meta(ctx, "None").await?),
        other => other.clone(),
    };
    let mut log = Vec::new();
    let found = karat_db::query::dbutil::get_value(
        &mut CtxEnv::new(ctx),
        "DocType",
        Some(&filters),
        &Json::String("name".into()),
        &karat_db::query::dbutil::ValuesOpts::default(),
        &mut log,
    )
    .await;
    ctx.debug_log.extend(log);
    let name = match found? {
        Some(karat_db::query::dbutil::OneValue::Scalar(Value::Str(s))) => s,
        // Kolom `name` tabDocType selalu varchar; bentuk lain tidak terjadi.
        Some(other) => py::str_of(&match other {
            karat_db::query::dbutil::OneValue::Scalar(v) => v.to_json(),
            _ => Json::Null,
        }),
        None if matches!(v, Json::Array(_) | Json::Object(_)) => {
            // `frappe.throw("DocType <x> not found", DoesNotExistError)` di `Document.load_from_db`, lalu
            // `Meta.load_from_db` memeriksa `self.name in self.special_doctypes` (set): unhashable.
            let _ = ctx.throw(
                ExcType::DoesNotExistError,
                format!("DocType {} not found", py::str_of(v)),
            );
            return Err(unhashable(v, "set element"));
        }
        None => py::str_of(v),
    };
    Ok(karat_meta::get_meta(ctx, &name).await?)
}

/// `frappe.get_meta(data.doctype)`.
async fn meta_of_arg(ctx: &mut Ctx, dt: &DtArg) -> FrappeResult<Arc<DocMeta>> {
    match dt {
        DtArg::Name(n) => Ok(karat_meta::get_meta(ctx, n).await?),
        DtArg::Other(v) => meta_of_non_str(ctx, v).await,
    }
}

/// `is_virtual_doctype(args.doctype)` (`model/utils/__init__.py`, `@site_cache`: argumen list/dict unhashable) lalu
/// `frappe.get_meta(doctype).is_virtual` untuk `doctype` reportview teks maupun bukan.
async fn guard_virtual_arg(ctx: &mut Ctx, dt: &DtArg) -> FrappeResult<()> {
    let v = match dt {
        DtArg::Name(n) => return guard_virtual(ctx, n).await.map(|_| ()),
        DtArg::Other(v) => v,
    };
    if let Json::Array(_) | Json::Object(_) = v {
        return Err(FrappeError::new(
            ExcType::TypeError,
            format!(
                "cannot use 'tuple' as a dict key (unhashable type: '{}')",
                py::type_name(v)
            ),
        ));
    }
    let meta = meta_of_non_str(ctx, v).await?;
    if meta.is_virtual() {
        // STUB S-QUERY-03: `controller.get_list`/`get_count`/`get_stats` DocType virtual.
        return Err(FrappeError::not_implemented(format!(
            "reportview DocType virtual {} (doctype {})",
            meta.name,
            py::repr(v)
        )));
    }
    Ok(())
}

/// `DatabaseQuery(doctype).execute(**kwargs)` untuk `doctype` bukan teks: argumen kata kunci yang tidak dikenal gagal
/// lebih dulu, lalu `get_table_columns(self.doctype)` (`model/qb_query.py:execute`, `"tab" + doctype`).
fn non_str_execute(v: &Json, data: &Data) -> FrappeError {
    let mut kwargs = data.clone();
    kwargs.shift_remove("doctype");
    match ExecuteArgs::from_kwargs(kwargs) {
        Err(e) => e.into(),
        Ok(_) => str_concat_error(v),
    }
}

/// `TypeError` Python 3.14 untuk list/dict sebagai key dict (`dict key`) atau anggota set (`set element`).
fn unhashable(v: &Json, as_what: &str) -> FrappeError {
    let t = py::type_name(v);
    FrappeError::new(
        ExcType::TypeError,
        format!("cannot use '{t}' as a {as_what} (unhashable type: '{t}')"),
    )
}

/// `"tab" + doctype` dengan doctype bukan teks.
fn str_concat_error(v: &Json) -> FrappeError {
    FrappeError::new(
        ExcType::TypeError,
        format!(
            "can only concatenate str (not \"{}\") to str",
            py::type_name(v)
        ),
    )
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

/// Kata kunci yang punya tanda sendiri di [`signature`] (semua daftar `KW_*` ditambah `unique`).
fn is_table_keyword(w: &str) -> bool {
    [KW_SKIP, KW_EMPTY, KW_COL_UNLESS_BACKTICK, KW_IRREGULAR]
        .iter()
        .any(|l| l.contains(&w))
        || w == "unique"
}

/// Token tanda bentuk: jenis (`c` identifier, `b` backtick, `n` angka, kata kunci huruf kecil, `.`, `,`, `(`,
/// `f(` kurung yang menempel pada token sebelumnya, `)`, `*`) dan teks aslinya.
struct SigTok<'a> {
    kind: String,
    text: &'a str,
}

/// Whitespace ASCII yang dibuang `sql_metadata` (ditambah `\x0b`).
fn is_sig_ws(c: char) -> bool {
    c.is_ascii_whitespace() || c == '\x0b'
}

/// Tanda bentuk item SELECT untuk [`KW_TABLE`]: identifier diganti jenisnya, kata kunci tabel tetap. `None` untuk
/// karakter lain (kutip, operator, non-ASCII) atau backtick tanpa penutup. Sama dengan generator korpus
/// (`crates/karat-desk/data/sql_metadata_keywords.tsv`).
fn signature(field: &str) -> Option<Vec<SigTok<'_>>> {
    let mut out = Vec::new();
    let mut prev: Option<char> = None;
    let mut rest = field;
    while let Some(c) = rest.chars().next() {
        let len = c.len_utf8();
        if is_sig_ws(c) {
            rest = &rest[len..];
        } else if c == '`' {
            let end = rest[1..].find('`')?;
            out.push(SigTok {
                kind: "b".into(),
                text: &rest[1..=end],
            });
            rest = &rest[end + 2..];
        } else if c.is_ascii_alphanumeric() || c == '_' {
            let end = rest
                .find(|x: char| !(x.is_ascii_alphanumeric() || x == '_'))
                .unwrap_or(rest.len());
            let word = &rest[..end];
            let lower = word.to_ascii_lowercase();
            let kind = if word.bytes().all(|b| b.is_ascii_digit()) {
                "n".into()
            } else if is_table_keyword(&lower) {
                lower
            } else {
                "c".into()
            };
            out.push(SigTok { kind, text: word });
            rest = &rest[end..];
        } else if matches!(c, '.' | ',' | '(' | ')' | '*') {
            let attached = c == '('
                && prev.is_some_and(|p| !is_sig_ws(p) && !matches!(p, '.' | ',' | '(' | ')' | '*'));
            let kind = if attached { "f(" } else { &rest[..1] };
            out.push(SigTok {
                kind: kind.into(),
                text: &rest[..1],
            });
            rest = &rest[1..];
        } else {
            return None;
        }
        prev = field[..field.len() - rest.len()].chars().last();
    }
    Some(out)
}

/// Kolom yang dimulai token `i` (`a.b` digabung), seperti kolom `sql_metadata`.
fn sig_column(toks: &[SigTok<'_>], i: usize) -> Option<String> {
    let is_ident =
        |t: &SigTok<'_>| !matches!(t.kind.as_str(), "." | "," | "(" | "f(" | ")" | "*" | "n");
    let tok = toks.get(i).filter(|t| is_ident(t))?;
    match (toks.get(i + 1), toks.get(i + 2)) {
        (Some(dot), Some(next)) if dot.kind == "." && is_ident(next) => {
            Some(format!("{}.{}", tok.text, next.text))
        }
        _ => Some(tok.text.to_owned()),
    }
}

/// Tabel `crates/karat-desk/data/sql_metadata_keywords.tsv`: tanda bentuk -> hasil `sql_metadata` (K-4).
static KW_TABLE: std::sync::LazyLock<std::collections::HashMap<&'static str, &'static str>> =
    std::sync::LazyLock::new(|| {
        include_str!("../data/sql_metadata_keywords.tsv")
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .filter_map(|l| l.split_once('\t'))
            .collect()
    });

/// `extract_fieldnames(field)` saat `Parser(...).columns` kosong: cek bintang, lalu `[0]` IndexError.
fn empty_columns(field: &str) -> FrappeResult<String> {
    let f = field.to_lowercase();
    if ["count(", "sum(", "avg("].iter().any(|p| f.contains(p)) && field.contains('*') {
        return Ok("*".into());
    }
    Err(FrappeError::new(
        ExcType::IndexError,
        "list index out of range",
    ))
}

/// `extract_fieldnames(field)[0]` untuk item yang memuat kata kunci tabel, dari [`KW_TABLE`] (tabel kata kunci
/// `sql_metadata` yang di-port, W14/K-4). `None`: bentuk tidak ada di tabel (jalur lama [`keyword_lead`]).
/// Identifier selain kata kunci tabel dianggap sama perilakunya (korpus memakai `status` dan `nope`).
fn keyword_table(field: &str) -> Option<FrappeResult<String>> {
    let toks = signature(field)?;
    if !toks.iter().any(|t| is_table_keyword(&t.kind)) {
        return None;
    }
    let sig = toks
        .iter()
        .map(|t| t.kind.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let out = *KW_TABLE.get(sig.as_str())?;
    Some(match out {
        "E" => empty_columns(field),
        "*" => Ok("*".into()),
        // `sql_metadata` gagal di dalam sqlglot (`'NoneType' object has no attribute 'find'`).
        "A" => Err(FrappeError::new(
            ExcType::AttributeError,
            "'NoneType' object has no attribute 'find'",
        )),
        lit if lit.starts_with('=') => Ok(lit[1..].to_owned()),
        at => {
            let i = at.strip_prefix('@')?.parse::<usize>().ok()?;
            Ok(sig_column(&toks, i)?)
        }
    })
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
    if let Some(res) = keyword_table(field) {
        return res;
    }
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
    data_doctype: &DtArg,
) -> FrappeResult<(Arc<DocMeta>, Option<String>)> {
    let (meta, fieldname) = if field.contains('.') {
        let parts: Vec<&str> = field.split('.').collect();
        let (first, second) = (parts[0], parts.get(1).copied().unwrap_or(""));
        let main = meta_of_arg(ctx, data_doctype).await?;
        let parenttype = match main.get_field(first) {
            None if first.starts_with("tab") => first[3..].to_owned(),
            None => {
                return Err(FrappeError::new(
                    ExcType::AttributeError,
                    "'NoneType' object has no attribute 'options'",
                ));
            }
            Some(df) => df.options().unwrap_or("None").to_owned(),
        };
        (
            karat_meta::get_meta(ctx, &parenttype).await?,
            second.to_owned(),
        )
    } else {
        (
            meta_of_arg(ctx, data_doctype).await?,
            field.trim_matches('`').to_owned(),
        )
    };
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

/// `get_permitted_fields(doctype)` (`model/__init__.py`) untuk `doctype` bukan teks: `frappe.get_meta`, `doctype in
/// CORE_DOCTYPES` (frozenset: list/dict unhashable), kolom yang semuanya `DEFAULT_FIELDS` dikembalikan apa adanya,
/// selain itu `only_has_select_perm(doctype)` -> `get_role_permissions` membaca `doctype_meta.name` (AttributeError).
async fn permitted_fields_non_str(ctx: &mut Ctx, v: &Json) -> FrappeResult<Vec<Json>> {
    let meta = meta_of_non_str(ctx, v).await?;
    if let Json::Array(_) | Json::Object(_) = v {
        return Err(unhashable(v, "set element"));
    }
    let columns = meta.valid_columns();
    if columns
        .iter()
        .all(|c| karat_db::query::DEFAULT_FIELDS.contains(&c.as_str()))
    {
        return Ok(columns.iter().map(|c| Json::String(c.clone())).collect());
    }
    Err(FrappeError::new(
        ExcType::AttributeError,
        format!("'{}' object has no attribute 'name'", py::type_name(v)),
    ))
}

/// `validate_fields(data)`.
async fn validate_fields(ctx: &mut Ctx, data: &mut Data) -> FrappeResult<()> {
    let dt = doctype_arg(data);
    // `update_wildcard_field_param`.
    let wildcard = match data.get("fields") {
        Some(Json::String(s)) => s == "*",
        Some(Json::Array(a)) => a.len() == 1 && a[0].as_str() == Some("*"),
        _ => false,
    };
    if wildcard && let DtArg::Other(v) = &dt {
        let fields = permitted_fields_non_str(ctx, v).await?;
        data.insert("fields".into(), Json::Array(fields));
    } else if let (true, DtArg::Name(doctype)) = (wildcard, &dt) {
        let meta = karat_meta::get_meta(ctx, doctype).await?;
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
        let (parenttype, parent) = match parent {
            Some(Json::String(p)) => (Some(p), None),
            other => (None, other),
        };
        // `get_permitted_fields(doctype, parenttype=..., ignore_virtual=True)` untuk session user
        // (`model/__init__.py`; `only_has_select_perm` dan `get_permlevel_access` memakai `frappe.session.user`).
        let user = ctx.user.clone();
        let parenttype = match parenttype {
            Some(p) => Some(p),
            None => match parent {
                // `frappe.get_meta(parenttype).permissions`: izin DocType hasil `frappe.get_meta(<nilai>)`.
                Some(other) if meta.istable() && !early => {
                    Some(meta_of_non_str(ctx, &other).await?.name.clone())
                }
                _ => None,
            },
        };
        let fields = karat_perm::fields::permitted_fields(
            ctx,
            doctype,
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
        let (meta, df) = meta_and_docfield(ctx, &fieldname, &dt).await?;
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
            // `parenttype=data.doctype` bukan teks: izin DocType hasil `frappe.get_meta(<nilai>)`, falsy = tanpa.
            let parent = match &dt {
                DtArg::Name(n) => Some(n.clone()),
                DtArg::Other(v) if py::truthy(v) => {
                    Some(meta_of_non_str(ctx, v).await?.name.clone())
                }
                DtArg::Other(_) => None,
            };
            let access =
                karat_perm::fields::permlevel_access(ctx, &meta, "read", parent.as_deref(), &user)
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

/// Nama field filter: teks, atau nilai lain yang lolos `is_standard` tanpa error (list/dict tanpa elemen/key `"."`).
enum FilterField<'a> {
    Str(&'a str),
    Other(&'a Json),
}

/// `is_standard(fieldname)` untuk nilai bukan teks (`reportview.py:is_standard`): `"." in fieldname` gagal untuk
/// angka/bool/None; list/dict yang memuat `"."` gagal di `fieldname.split`; selain itu bukan field standar.
fn filter_field(v: &Json) -> FrappeResult<FilterField<'_>> {
    let split_err = || {
        FrappeError::new(
            ExcType::AttributeError,
            format!("'{}' object has no attribute 'split'", py::type_name(v)),
        )
    };
    match v {
        Json::String(s) => Ok(FilterField::Str(s)),
        Json::Array(items) if items.iter().any(|i| i.as_str() == Some(".")) => Err(split_err()),
        Json::Object(m) if m.contains_key(".") => Err(split_err()),
        Json::Array(_) | Json::Object(_) => Ok(FilterField::Other(v)),
        other => Err(FrappeError::new(
            ExcType::TypeError,
            format!(
                "argument of type '{}' is not a container or iterable",
                py::type_name(other)
            ),
        )),
    }
}

/// `get_parenttype_and_fieldname(field, data)` untuk list/dict: `field.strip("`")`.
fn strip_error(v: &Json) -> FrappeError {
    FrappeError::new(
        ExcType::AttributeError,
        format!("'{}' object has no attribute 'strip'", py::type_name(v)),
    )
}

/// `validate_filters(data, filters)`.
async fn validate_filters(ctx: &mut Ctx, doctype: &DtArg, filters: &Json) -> FrappeResult<()> {
    let py_err = |e: py::PyErr| FrappeError::from(QueryError::from(e));
    if let Json::Array(conditions) = filters {
        for condition in conditions {
            if py::len(condition).map_err(py_err)? == 3 {
                let first = py::index(condition, 0).map_err(py_err)?;
                let fieldname = match filter_field(&first)? {
                    FilterField::Str(f) => f,
                    FilterField::Other(v) => return Err(strip_error(v)),
                };
                if is_standard(fieldname) {
                    continue;
                }
                let (_, df) = meta_and_docfield(ctx, fieldname, doctype).await?;
                if df.is_none() {
                    return Err(invalid_field(fieldname));
                }
            } else {
                let second = py::index(condition, 1).map_err(py_err)?;
                let fieldname = filter_field(&second)?;
                if let FilterField::Str(f) = fieldname
                    && is_standard(f)
                {
                    continue;
                }
                // `frappe.get_meta(condition[0])`.
                let first = py::index(condition, 0).map_err(py_err)?;
                let meta = match &first {
                    Json::String(s) => karat_meta::get_meta(ctx, s).await?,
                    Json::Null => karat_meta::get_meta(ctx, "None").await?,
                    other => meta_of_non_str(ctx, other).await?,
                };
                let f = match fieldname {
                    FilterField::Str(f) => f,
                    // `meta.get_field(fieldname)` = `self._fields.get(<list/dict>)`.
                    FilterField::Other(v) => return Err(unhashable(v, "dict key")),
                };
                if meta.get_field(f).is_none() {
                    return Err(invalid_field(f));
                }
                if let Json::Array(_) | Json::Object(_) = &first {
                    // STUB S-QUERY-03: filter empat elemen ber-DocType list/dict yang cocok dengan DocType: upstream
                    // lanjut ke mesin query (`check_filter_field_permission` -> `get_role_permissions` membaca
                    // `doctype_meta.name`, AttributeError), mesin Karat memodelkannya lain (S-QUERY-08).
                    return Err(FrappeError::not_implemented(format!(
                        "filter reportview dengan DocType {} yang cocok",
                        py::repr(&first)
                    )));
                }
            }
        }
    } else {
        for key in py::iterate(filters).map_err(py_err)? {
            let fieldname = match filter_field(&key)? {
                FilterField::Str(f) => f,
                FilterField::Other(v) => return Err(strip_error(v)),
            };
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
    let doctype = doctype_arg(data);
    for key in ["filters", "or_filters"] {
        if let Some(f) = data.get(key).filter(|f| py::truthy(f)).cloned() {
            validate_filters(ctx, &doctype, &f).await?;
        }
    }
    data.insert("strict".into(), Json::Null);
    Ok(())
}

/// `get_form_params()`: `frappe._dict(form_dict)` -> `clean_params` -> `validate_args`. Juga dipakai
/// [`crate::export`] (`export_query`).
pub(crate) async fn get_form_params(ctx: &mut Ctx) -> FrappeResult<Data> {
    let mut data = ctx.form_dict.clone();
    clean_params(&mut data);
    validate_args(ctx, &mut data).await?;
    Ok(data)
}

/// `is_virtual_doctype(doctype)` (`frappe.get_meta(doctype).is_virtual`). Juga dipakai
/// [`crate::listview`] untuk `get_sidebar_stats` (`controller.get_stats` DocType virtual).
pub(crate) async fn guard_virtual(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Arc<DocMeta>> {
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    if meta.is_virtual() {
        // STUB S-QUERY-03: `controller.get_list`/`get_count`/`get_stats` DocType virtual.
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

/// `add_user_info(user, user_info)` untuk satu user:`frappe.get_all("User", {"name": ("in", missing)},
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
    add_user_info_missing(ctx, vec![Json::String(user.to_owned())], user_info).await
}

/// `utils/__init__.py:add_user_info(user, user_info)` untuk nilai `_assign` apa pun (W14): falsy dilewati, teks satu
/// user, iterable (list, dict = key) per elemen (elemen list/dict: `TypeError` unhashable), nilai lain `TypeError`
/// tidak iterable.
async fn add_user_info_any(
    ctx: &mut Ctx,
    user: &Json,
    user_info: &mut Map<String, Json>,
) -> FrappeResult<()> {
    if !py::truthy(user) {
        return Ok(());
    }
    let items: Vec<Json> = match user {
        Json::String(s) => vec![Json::String(s.clone())],
        Json::Array(items) => items.clone(),
        Json::Object(m) => m.keys().map(|k| Json::String(k.clone())).collect(),
        other => {
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!("'{}' object is not iterable", py::type_name(other)),
            ));
        }
    };
    let mut missing = Vec::new();
    for u in items {
        match &u {
            Json::Array(_) | Json::Object(_) => return Err(unhashable(&u, "dict key")),
            Json::String(s) if user_info.contains_key(s) => {}
            _ => missing.push(u),
        }
    }
    if missing.is_empty() {
        return Ok(());
    }
    add_user_info_missing(ctx, missing, user_info).await
}

/// `frappe.get_all("User", {"name": ("in", missing_users)}, [...])` lalu isi `user_info` per baris.
async fn add_user_info_missing(
    ctx: &mut Ctx,
    missing: Vec<Json>,
    user_info: &mut Map<String, Json>,
) -> FrappeResult<()> {
    let args = ExecuteArgs::new()
        .set("filters", serde_json::json!({"name": ["in", missing]}))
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
                // DECIMAL dikonversi `float` oleh konversi koneksi frappe (`database/mariadb/database.py`): `list(float)`
                // (W14, oracle 12 Des 2026).
                Some(Value::Float(_)) => {
                    FrappeError::new(ExcType::TypeError, "'float' object is not iterable")
                }
                Some(Value::Json(j)) => FrappeError::new(
                    ExcType::TypeError,
                    format!("'{}' object is not iterable", py::type_name(j)),
                ),
                None => FrappeError::new(ExcType::IndexError, "list index out of range"),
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
            // `for user in json.loads(row._assign): add_user_info(user, user_info)` (W14).
            let users = match loads(assign)? {
                Json::Array(items) => items,
                Json::String(s) => s.chars().map(|c| Json::String(c.to_string())).collect(),
                Json::Object(m) => m.keys().map(|k| Json::String(k.clone())).collect(),
                other => {
                    return Err(FrappeError::new(
                        ExcType::TypeError,
                        format!("'{}' object is not iterable", py::type_name(&other)),
                    ));
                }
            };
            for u in &users {
                add_user_info_any(ctx, u, &mut user_info).await?;
            }
        }
    }
    let mut out = Map::new();
    // `keys = list(data[0])`: key bukan str dari `update` (S-QUERY-09 di-port) dikirim sebagai nilai aslinya.
    out.insert(
        "keys".into(),
        Json::Array(
            keys.into_iter()
                .map(|k| karat_db::query::exec::py_key(&k).unwrap_or(Json::String(k)))
                .collect(),
        ),
    );
    out.insert("values".into(), Json::Array(values));
    out.insert("user_info".into(), Json::Object(user_info));
    Ok(Json::Object(out))
}

/// `parse_field(field)`: `(doctype, fieldname)`; `None` = `ValueError` (dict agregat qb, atau `count(`/`sum(`/`avg(`).
/// `"`tabX`.`f`"` -> `("X", "f")` (`table[4:-1]`, `column.strip("`")`).
pub(crate) fn parse_field(field: &str) -> Option<(Option<String>, String)> {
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
        let dt = doctype_arg(&data);
        guard_virtual_arg(ctx, &dt).await?;
        if let DtArg::Other(v) = &dt {
            return Err(non_str_execute(v, &data));
        }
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
        let dt = doctype_arg(&data);
        guard_virtual_arg(ctx, &dt).await?;
        if let DtArg::Other(v) = &dt {
            return Err(non_str_execute(v, &data));
        }
        match execute(ctx, &data).await? {
            Some(out) => Ok(Some(get_list_json(out)?)),
            // Objek query dikembalikan ke respons: `json_handler` gagal di `build_response` dan sekali lagi di
            // `report_error`, exception lolos ke gunicorn (500 HTML polos).
            None => Err(QueryError::NotRun.into()),
        }
    })
}

/// Hasil `get_list` sebagai JSON respons: key baris bukan str dari `update` (S-QUERY-09 di-port) ditulis seperti orjson
/// `OPT_NON_STR_KEYS` (`1`, `1.0`, `1e+20`, `true`, `null`).
fn get_list_json(out: QueryOutput) -> FrappeResult<Json> {
    let QueryOutput::Dicts(rows) = &out else {
        return Ok(out.to_json());
    };
    let encoded = |k: &String| karat_db::query::exec::py_key(k).is_some();
    if !rows.iter().any(|r| r.keys().any(encoded)) {
        return Ok(out.to_json());
    }
    let mut list = Vec::with_capacity(rows.len());
    for row in rows {
        let mut obj = Map::new();
        for (k, v) in row {
            let text = match karat_db::query::exec::py_key(k) {
                None => k.clone(),
                Some(Json::String(s)) => s,
                Some(other) => karat_core::json::orjson_dumps(&other),
            };
            if obj.contains_key(&text) {
                // STUB S-QUERY-09: key str dan key bukan str yang tertulis sama (`{"1": a, 1: b}`): orjson menulis
                // key kembar, objek JSON Karat tidak bisa memuatnya.
                return Err(FrappeError::not_implemented(format!(
                    "get_list dengan update yang menghasilkan key kembar {text}"
                )));
            }
            obj.insert(text, v.to_json());
        }
        list.push(Json::Object(obj));
    }
    Ok(Json::Array(list))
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
        let dt = doctype_arg(&data);
        guard_virtual_arg(ctx, &dt).await?;
        let doctype = match &dt {
            DtArg::Name(n) => n.clone(),
            DtArg::Other(v) => py::str_of(v),
        };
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
        if let DtArg::Other(v) = &dt {
            return Err(non_str_execute(v, &data));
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

/// `SUPPORTED_AGGREGATE_FUNCTIONS`.
const SUPPORTED_AGGREGATE_FUNCTIONS: [&str; 3] = ["count", "sum", "avg"];

/// `_FIELDNAME_RE = re.compile(r"^[a-zA-Z0-9_]+$")` dengan `re.match` (`$` juga cocok sebelum `\n` terakhir).
fn fieldname_re_match(s: &str) -> bool {
    let body = s.strip_suffix('\n').unwrap_or(s);
    !body.is_empty() && body.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// `_validate_group_by_field(raw, doctype)` (`reportview.py` 239-254): str tidak kosong, `parse_field` (agregat ->
/// ValueError), `_FIELDNAME_RE`, lalu `frappe.db.has_column(field_doctype or doctype, fieldname)`
/// (`TableMissingError` ditangkap); semua kegagalan `raise_invalid_field(raw)`.
async fn validate_group_by_field(
    ctx: &mut Ctx,
    raw: Option<&Json>,
    doctype: &str,
) -> FrappeResult<()> {
    let raw_text = match raw {
        Some(Json::String(s)) if !s.is_empty() => s.as_str(),
        // `group_by.get("group_by", "")`: key tidak ada -> "".
        None => return Err(invalid_field("")),
        other => return Err(invalid_field(&py_str(other))),
    };
    let Some((field_doctype, fieldname)) = parse_field(raw_text) else {
        return Err(invalid_field(raw_text));
    };
    let field_doctype = field_doctype
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| doctype.to_owned());
    if !fieldname_re_match(&fieldname) {
        return Err(invalid_field(raw_text));
    }
    let columns = karat_meta::schema::table_columns(ctx, &field_doctype).await?;
    if columns.is_empty() || !columns.contains(&fieldname) {
        return Err(invalid_field(raw_text));
    }
    Ok(())
}

/// `_validate_group_by_args(group_by, doctype)` (`reportview.py` 257-269).
async fn validate_group_by_args(
    ctx: &mut Ctx,
    group_by: &Map<String, Json>,
    doctype: &str,
) -> FrappeResult<()> {
    let raw_func = group_by.get("aggregate_function");
    let Some(Json::String(raw_func)) = raw_func else {
        return Err(ctx.throw(
            ExcType::DataError,
            format!("Invalid aggregate function: {}", py_str(raw_func)),
        ));
    };
    let func = raw_func.to_lowercase();
    if !SUPPORTED_AGGREGATE_FUNCTIONS.contains(&func.as_str()) {
        return Err(ctx.throw(
            ExcType::DataError,
            format!("Invalid aggregate function: {func}"),
        ));
    }
    validate_group_by_field(ctx, group_by.get("group_by"), doctype).await?;
    if func != "count" {
        validate_group_by_field(ctx, group_by.get("aggregate_on"), doctype).await?;
    }
    Ok(())
}

/// `frappe.db.exists("Report", name)` (`database.py:exists`: `"Report" == name` selalu ada; int dibandingkan
/// numerik oleh MariaDB).
async fn report_exists(ctx: &mut Ctx, name: &Json) -> FrappeResult<bool> {
    let mut log = Vec::new();
    let res = {
        let mut env = CtxEnv::new(ctx);
        karat_db::query::dbutil::exists(
            &mut env,
            &Json::String(karat_doc::report::DOCTYPE.into()),
            Some(name),
            false,
            &mut log,
        )
        .await
    };
    ctx.debug_log.extend(log);
    Ok(res
        .map_err(FrappeError::from)?
        .is_some_and(|v| py::truthy(&v.to_json())))
}

/// `frappe.get_doc("Report", name)` (DoesNotExistError `Report <name> not found`).
async fn get_report(ctx: &mut Ctx, name: &Json) -> FrappeResult<karat_doc::DocState> {
    let key = karat_doc::pyval::from_json(name);
    match karat_doc::load::get_doc_by(ctx, karat_doc::report::DOCTYPE, &key, false).await? {
        Some(loaded) => Ok(karat_doc::DocState::from_loaded(loaded.doc, loaded.metas)),
        None => {
            let shown = py_str(Some(name));
            Err(karat_doc::load::not_found(
                ctx,
                karat_doc::report::DOCTYPE,
                &shown,
            ))
        }
    }
}

/// `report.<field> == "<teks>"`.
fn report_field_is(st: &karat_doc::DocState, field: &str, text: &str) -> bool {
    matches!(st.doc.get(field), Some(Value::Str(s)) if s == text)
}

/// `report.owner != frappe.session.user and not frappe.has_permission("Report", ptype, doc=report)`.
async fn report_denied(ctx: &mut Ctx, st: &karat_doc::DocState, ptype: &str) -> FrappeResult<bool> {
    let owner_is_user = matches!(st.doc.get("owner"), Some(Value::Str(o)) if *o == ctx.user);
    if owner_is_user {
        return Ok(false);
    }
    let allowed = karat_perm::has_permission(
        ctx,
        karat_perm::HasPerm::new(karat_doc::report::DOCTYPE, ptype)
            .doc(&st.doc)
            .quiet(),
    )
    .await?;
    Ok(!allowed)
}

/// `frappe.msgprint(_("Report {0} <aksi>").format(frappe.bold(report.name)), indicator="green", alert=True)`.
fn report_alert(ctx: &mut Ctx, name: &Value, action: &str) -> FrappeResult<()> {
    let name = karat_doc::pyval::cstr(name);
    ctx.msgprint(
        karat_core::messages::MsgPrint::new(format!(
            "Report {} {action}",
            karat_doc::validate::bold(&name)
        ))
        .indicator("green")
        .alert(),
    )
}

/// `@frappe.whitelist(methods=["POST", "PUT"]) def save_report(name: str | int, doctype: str, report_settings: str)`
/// (`reportview.py` 395-433, W8, K-1): report yang ada harus non-standar, Report Builder, dan milik session user
/// atau ber-izin write; report baru butuh izin create Report dan read `doctype`. `json.loads(report_settings)`,
/// `_validate_group_by_args` untuk `group_by` dict, lalu `report.save(ignore_permissions=True)` lewat controller
/// Report sempit ([`karat_doc::report`]).
fn save_report<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let name = args.get("name").cloned().unwrap_or(Json::Null);
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let report_settings = args.str("report_settings").unwrap_or_default().to_owned();
        let mut st = if report_exists(ctx, &name).await? {
            let st = get_report(ctx, &name).await?;
            if report_field_is(&st, "is_standard", "Yes") {
                return Err(ctx.throw(
                    ExcType::ValidationError,
                    "Standard Reports cannot be edited",
                ));
            }
            if !report_field_is(&st, "report_type", "Report Builder") {
                return Err(ctx.throw(
                    ExcType::ValidationError,
                    "Only reports of type Report Builder can be edited",
                ));
            }
            if report_denied(ctx, &st, "write").await? {
                return Err(ctx.throw(
                    ExcType::PermissionError,
                    "Insufficient Permissions for editing Report",
                ));
            }
            st
        } else {
            let can_create = karat_perm::has_permission(
                ctx,
                karat_perm::HasPerm::new(karat_doc::report::DOCTYPE, "create").quiet(),
            )
            .await?;
            if !can_create {
                return Err(ctx.throw(
                    ExcType::PermissionError,
                    "You don't have permission to create Report records.",
                ));
            }
            if !karat_perm::has_permission(ctx, karat_perm::HasPerm::new(&doctype, "read").quiet())
                .await?
            {
                let tr = crate::search::translate::Translator::load(ctx, "reportview.save_report")
                    .await?;
                return Err(ctx.throw(
                    ExcType::PermissionError,
                    format!(
                        "You don't have permission to create report for {}",
                        tr.tr(&doctype)
                    ),
                ));
            }
            let mut st = karat_doc::DocState::new_doc(ctx, karat_doc::report::DOCTYPE).await?;
            st.doc
                .set("report_name", karat_doc::pyval::from_json(&name));
            st.doc.set("ref_doctype", Value::from(doctype.as_str()));
            st
        };
        let settings = karat_meta::user_settings::json_loads_stdlib(&report_settings)?;
        if let Json::Object(s) = &settings
            && let Some(Json::Object(group_by)) = s.get("group_by")
        {
            let ref_dt = st.doc.get("ref_doctype").map(karat_doc::pyval::cstr);
            validate_group_by_args(ctx, group_by, &ref_dt.unwrap_or_default()).await?;
        }
        st.doc.set("report_type", Value::from("Report Builder"));
        st.doc.set("json", Value::Str(report_settings));
        st.flags.ignore_permissions = true;
        karat_doc::lifecycle::save(ctx, &mut st).await?;
        let saved = st.doc.get("name").cloned().unwrap_or(Value::Null);
        report_alert(ctx, &saved, "saved")?;
        Ok(Some(saved.to_json()))
    })
}

/// `@frappe.whitelist(methods=["POST", "DELETE"]) def delete_report(name: str | int)` (`reportview.py` 436-455):
/// report harus non-standar, Report Builder, dan milik session user atau ber-izin delete; lalu
/// `report.delete(ignore_permissions=True)` (`frappe.delete_doc`).
fn delete_report<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let name = args.get("name").cloned().unwrap_or(Json::Null);
        let st = get_report(ctx, &name).await?;
        if report_field_is(&st, "is_standard", "Yes") {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "Standard Reports cannot be deleted",
            ));
        }
        if !report_field_is(&st, "report_type", "Report Builder") {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "Only reports of type Report Builder can be deleted",
            ));
        }
        if report_denied(ctx, &st, "delete").await? {
            return Err(ctx.throw(
                ExcType::PermissionError,
                "Insufficient Permissions for deleting Report",
            ));
        }
        let report_name = st.doc.get("name").cloned().unwrap_or(Value::Null);
        let opts = karat_doc::delete::DeleteOpts {
            ignore_permissions: true,
            ..karat_doc::delete::DeleteOpts::default()
        };
        karat_doc::delete::delete_doc(ctx, karat_doc::report::DOCTYPE, &report_name, &opts).await?;
        report_alert(ctx, &report_name, "deleted")?;
        Ok(None)
    })
}

pub fn register(reg: &mut Registry) {
    use karat_http::{Atom, Param, ParamType};
    reg.method(MethodSpec::new("frappe.desk.reportview.get", get));
    reg.method(MethodSpec::new("frappe.desk.reportview.get_list", get_list));
    reg.method(MethodSpec::new(
        "frappe.desk.reportview.get_count",
        get_count,
    ));
    reg.method(
        MethodSpec::new("frappe.desk.reportview.save_report", save_report)
            .methods(&["POST", "PUT"])
            .params(&[
                Param::required("name", ParamType::Union(&[Atom::Str, Atom::Int])),
                Param::required("doctype", ParamType::Str),
                Param::required("report_settings", ParamType::Str),
            ]),
    );
    reg.method(
        MethodSpec::new("frappe.desk.reportview.delete_report", delete_report)
            .methods(&["POST", "DELETE"])
            .params(&[Param::required(
                "name",
                ParamType::Union(&[Atom::Str, Atom::Int]),
            )]),
    );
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
        // Bentuk tidak seragam dari tabel kata kunci (W14, K-4; skenario read/fields/edge_keywords_irregular).
        for (input, want) in [
            ("binary `status`", "status"),
            ("interval tabX.status", "tabX.status"),
            ("xor `status`", "status"),
            ("all distinct status", "status"),
            ("1, all status", "all"),
            ("from ", "*"),
            ("select count(*)", "*"),
        ] {
            assert_eq!(extract_fieldname(input).unwrap(), want, "{input:?}");
        }
        for input in [
            "distinct distinct status",
            "distinct select status",
            "xor status",
            "fetch status",
            "select sum(qty)",
            "select status, name",
            "distinct ",
        ] {
            let e = extract_fieldname(input).unwrap_err();
            assert_eq!(e.exc, ExcType::IndexError, "{input:?}");
        }
        for input in [
            "fetch status as s",
            "straight_join status",
            "name, as status",
        ] {
            let e = extract_fieldname(input).unwrap_err();
            assert_eq!(e.exc, ExcType::AttributeError, "{input:?}");
            assert_eq!(e.message, "'NoneType' object has no attribute 'find'");
        }
        // Bentuk di luar tabel tetap D-4 S-QUERY-03.
        let e = extract_fieldname("distinct status + 1").unwrap_err();
        assert_eq!(e.exc, ExcType::NotImplementedError);
        assert!(extract_fieldname("title + 1").is_err());
        assert_eq!(
            extract_fieldname("`tabKT Simple`.*").unwrap(),
            "tabKT Simple.*"
        );
        assert!(extract_fieldname("max(*)").is_err());
        assert!(extract_fieldname("ifnull(sum(qty), 0)").is_err());
    }

    /// Korpus oracle `sql_metadata` (`crates/karat-desk/data/sql_metadata_sample.json`, 12 Des 2026): setiap item
    /// yang tidak D-4 harus sama dengan `extract_fieldnames(field)[0]` oracle, dan item bertanda tabel tidak D-4.
    #[test]
    fn extract_fieldname_sama_dengan_korpus_oracle() {
        let corpus: Vec<(String, String, Json)> =
            serde_json::from_str(include_str!("../data/sql_metadata_sample.json")).unwrap();
        let mut checked = 0;
        for (field, status, value) in &corpus {
            let want: Result<String, ExcType> = if !has_special_char(field) {
                Ok(field.clone())
            } else if status == "err" {
                assert_eq!(
                    value.as_str(),
                    Some("AttributeError: 'NoneType' object has no attribute 'find'"),
                    "{field:?}"
                );
                Err(ExcType::AttributeError)
            } else {
                match value.as_array().and_then(|a| a.first()) {
                    Some(c) => Ok(c.as_str().unwrap().to_owned()),
                    None => empty_columns(field).map_err(|e| e.exc),
                }
            };
            let got = extract_fieldname(field).map_err(|e| e.exc);
            if got == Err(ExcType::NotImplementedError) {
                let trimmed = field.trim_matches(|c: char| c.is_ascii_whitespace() || c == '\x0b');
                assert!(
                    keyword_table(trimmed).is_none(),
                    "{field:?} ada di tabel tetapi D-4"
                );
                continue;
            }
            assert_eq!(got, want, "{field:?}");
            checked += 1;
        }
        assert!(checked > 3000, "{checked}");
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

    /// `_FIELDNAME_RE.match` (`re`: `$` juga cocok sebelum satu `\n` terakhir; kelas karakter ASCII eksplisit).
    #[test]
    fn fieldname_re_seperti_python() {
        assert!(fieldname_re_match("title"));
        assert!(fieldname_re_match("Ti_tle9"));
        assert!(fieldname_re_match("title\n"));
        for bad in [
            "", "\n", "ti tle", "a\n\n", "é", "`title`", "a.b", "count(*)",
        ] {
            assert!(!fieldname_re_match(bad), "{bad:?}");
        }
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
