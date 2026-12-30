//! `frappe/desk/reportview.py`: `get`, `get_list`, `get_count` (the list part of FR-DESK-4, docs/m1/reportview.md).
//!
//! The ported upstream flow: `get_form_params` (`clean_params`, `parse_json`, `setup_group_by`,
//! `validate_fields`, `validate_filters`), `execute` (`frappe.model.qb_query.DatabaseQuery.execute`, the engine
//! [`karat_db::query`] in compat mode), `compress` + `add_user_info`, and `_save_user_settings`.
//!
//! Read path permissions (FR-PERM-1..7, M2 S9): the query engine runs through [`karat_perm::PermEnv`] (session
//! user), `fields *` = `get_permitted_fields`, `validate_fields` drops higher permlevel fields that the session
//! user cannot read. `permission_query_conditions` hooks are run by `karat-perm` (a frappe port or D-4 S-PERM-01).
//!
//! `with_link_titles`: `send_compressed_link_titles` + `desk/link_title.py` ([`crate::search::link_title`], S8 W4).
//!
//! Non-string values from a JSON body (W14, S9): the parameter `doctype`, field/DocType names in filters,
//! `_assign`, a float `pluck`, `parenttype`, and non-str `update` keys (S-QUERY-09) follow the upstream Python flow
//! (`frappe.get_meta(x)` = `frappe.db.get_value("DocType", x)`); fields with SQL keywords use the ported
//! `sql_metadata` table ([`keyword_table`], `crates/karat-desk/data/sql_metadata_keywords.tsv`).
//!
//! STUB S-QUERY-03: reportview branches that are not ported yet (virtual DocTypes, SQL expression fields outside
//! the keyword table that need the sqlglot parser of `sql_metadata`, matching four-element filters with a list/dict
//! DocType).

use axum::http::{HeaderValue, header};
use karat_core::{BoxFuture, Ctx, DocMeta, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::py;
use karat_db::query::{DatabaseQuery, ExecuteArgs, QueryError, QueryOutput};
use karat_doc::virtuals::VirtualList;
use karat_http::{Args, MethodResult, MethodSpec, Registry};
use karat_meta::query_env::CtxEnv;
use karat_meta::user_settings::json_loads;
use karat_perm::PermEnv;
use serde_json::{Map, Value as Json};
use std::collections::HashSet;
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

/// `Cache-Control` of `get_count` if the count is cut at `limit` or times out.
const COUNT_CACHE_CONTROL: &str = "private,max-age=600,stale-while-revalidate=10800";

/// `frappe._dict(form_dict)` after `get_form_params`.
pub(crate) type Data = Map<String, Json>;

/// reportview's `data.doctype`: a name (`None` -> `"None"`, like `frappe.get_meta(None)` in the 404 message), or
/// another JSON value from the JSON body (int/float/bool/list/dict; review finding RULE2-8, W14).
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

/// `data.doctype` as text; the caller has already filtered out values that are not text ([`non_str_doctype`]).
fn doctype_of(data: &Data) -> FrappeResult<String> {
    match doctype_arg(data) {
        DtArg::Name(s) => Ok(s),
        DtArg::Other(v) => Err(str_concat_error(&v)),
    }
}

/// `frappe.get_meta(x)` for an `x` that is not text (`model/meta.py:Meta.__init__` -> `Document.load_from_db` ->
/// `frappe.db.get_value("DocType", x, "*")`): float `ValueError`, int/bool `name = <number>` (MariaDB compares
/// numerically), list `name IN (...)`, dict as column filters (unknown column 1054). Row found: the meta of that
/// DocType (its text name); not found: `DoesNotExistError` "DocType <str(x)> not found" (pipeline: 403 for anyone
/// but Administrator).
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
        // The `name` column of tabDocType is always varchar; no other form occurs.
        Some(other) => py::str_of(&match other {
            karat_db::query::dbutil::OneValue::Scalar(v) => v.to_json(),
            _ => Json::Null,
        }),
        None if matches!(v, Json::Array(_) | Json::Object(_)) => {
            // `frappe.throw("DocType <x> not found", DoesNotExistError)` in `Document.load_from_db`, then
            // `Meta.load_from_db` checks `self.name in self.special_doctypes` (a set): unhashable.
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

/// `is_virtual_doctype(args.doctype)` (`model/utils/__init__.py`, `@site_cache`: list/dict arguments are
/// unhashable), then `frappe.get_meta(doctype).is_virtual` for reportview's `doctype`, text or not.
/// The controller of a ported virtual DocType, `None` for a DocType with a table.
async fn virtual_arg(ctx: &mut Ctx, dt: &DtArg) -> FrappeResult<Option<VirtualList>> {
    let v = match dt {
        DtArg::Name(n) => return virtual_list(ctx, n).await,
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
            "reportview virtual DocType {} (doctype {})",
            meta.name,
            py::repr(v)
        )));
    }
    Ok(None)
}

/// `DatabaseQuery(doctype).execute(**kwargs)` for a `doctype` that is not text: an unknown keyword argument fails
/// first, then `get_table_columns(self.doctype)` (`model/qb_query.py:execute`, `"tab" + doctype`).
fn non_str_execute(v: &Json, data: &Data) -> FrappeError {
    let mut kwargs = data.clone();
    kwargs.shift_remove("doctype");
    match ExecuteArgs::from_kwargs(kwargs) {
        Err(e) => e.into(),
        Ok(_) => str_concat_error(v),
    }
}

/// The Python 3.14 `TypeError` for a list/dict as a dict key (`dict key`) or set member (`set element`).
fn unhashable(v: &Json, as_what: &str) -> FrappeError {
    let t = py::type_name(v);
    FrappeError::new(
        ExcType::TypeError,
        format!("cannot use '{t}' as a {as_what} (unhashable type: '{t}')"),
    )
}

/// `"tab" + doctype` with a doctype that is not text.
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

/// `json.loads(s)` with a Python-style `JSONDecodeError`.
fn loads(s: &str) -> FrappeResult<Json> {
    Ok(json_loads(s)?)
}

/// `parse_json(data)`.
pub(crate) fn parse_json(data: &mut Data) -> FrappeResult<()> {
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
            // Unbounded Python `cint(...)`: a value outside i64 is carried as decimal text to
            // `DatabaseQuery.execute` so that it is not saturated (QRY-3).
            let v = match karat_core::pystr::cint_str_big(s) {
                karat_core::pystr::PyInt::Small(i) => Json::from(i),
                karat_core::pystr::PyInt::Big(t) => Json::String(t),
            };
            data.insert(key.into(), v);
        }
    }
    Ok(())
}

/// `is_standard(fieldname)`: the second part of `a.b` (without backticks) or the name itself is in
/// `default_fields`, `optional_fields`, or `child_table_fields`.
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

/// One `sql_metadata` identifier: `` `content` `` or a word `\w+`. Returns (content, rest).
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

/// An alias after a column (`as x`, `` as `x y` ``, `as "x"`, `as 'x'`, or ` x`): `true` if `sql_metadata` reads
/// the rest of the text as an alias. A token after a space that starts with a letter/digit/`_`/backtick/quote
/// counts as an alias and the rest is ignored (oracle 8 Dec 2026: `tabKT Parent.name` -> `tabKT`, `title x.y` ->
/// `title`, `a b c` -> `a`); operator (`title + 1`) is not an alias.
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

/// One column `ident`, `ident.ident`, or `ident.*` (backticks removed), with the rest of the text.
fn take_column(s: &str) -> Option<(String, &str)> {
    let (first, rest) = take_ident(s)?;
    if let Some(after_dot) = rest.strip_prefix('.') {
        if let Some(rest) = after_dot.strip_prefix('*') {
            // `sql_metadata`: `` `tabX`.* `` -> `tabX.*` (oracle 8 Dec 2026).
            return Some((format!("{first}.*"), rest));
        }
        let (second, rest) = take_ident(after_dot)?;
        Some((format!("{first}.{second}"), rest))
    } else {
        Some((first.to_owned(), rest))
    }
}

/// A simple function call `f(<column>[, ...])`/`f(*)`/`f(distinct column)` with an optional alias:
/// the first column according to `sql_metadata`, `*` for `count/sum/avg(*)`. `None` for any other form.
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

/// Splits a SELECT list at top-level commas (outside brackets, backticks, and quotes). `None` if there is no comma.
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

/// The first column of one SELECT item without a leading keyword (a column with an alias or a simple function).
fn extract_plain(field: &str) -> Option<String> {
    take_column(field)
        .and_then(|(col, rest)| is_alias_tail(rest).then_some(col))
        .or_else(|| function_column(field))
}

/// Leading keywords of an item that `sql_metadata` skips (it returns the column after them).
const KW_SKIP: &[&str] = &[
    "all", "and", "any", "as", "between", "case", "distinct", "having", "in", "like", "not", "or",
    "regexp", "rlike", "where",
];
/// Keywords before a column that make `Parser(...).columns` empty (`extract_fieldnames(field)[0]` IndexError).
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
/// Keywords that are no longer read as a column when they stand before a column in backticks (without backticks: a
/// column).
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
/// Keywords whose result is not uniform across forms (AttributeError, alias, backticks).
const KW_IRREGULAR: &[&str] = &["fetch", "straight_join", "xor"];

/// The `sql_metadata` result for an item that starts with an SQL keyword.
#[derive(Debug, PartialEq, Eq)]
enum Keyworded {
    /// Not a keyword with special handling: the word itself is read as a column.
    No,
    /// The column after the keyword.
    Column(String),
    /// `[]`: `extract_fieldnames(field)[0]` IndexError.
    Empty,
    /// A form that has not been verified: D-4.
    Unknown,
}

/// An item that starts with an SQL keyword followed by whitespace, according to the oracle's
/// `sql_metadata.Parser(f"select {field} from _dummy").columns` (review finding M2 QRY2-3; 700 words of
/// `information_schema.KEYWORDS` in the forms `K status`, `` K `status` ``, `K status as s`, `K nope`,
/// `K sum(qty)`, `K tabX.status`, 8 Dec 2026). Only behaviour that is uniform across all those forms is replicated;
/// the rest is [`Keyworded::Unknown`] (D-4 S-QUERY-03). Consecutive keywords (`distinct distinct status` -> `[]`)
/// are also D-4.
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
        // A keyword on its own (edge whitespace removed, or an item in a comma list): `sql_metadata`
        // gives `[]` for this keyword without whitespace; with whitespace it has not been verified.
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

/// Keywords that have their own sign in [`signature`] (all `KW_*` lists plus `unique`).
fn is_table_keyword(w: &str) -> bool {
    [KW_SKIP, KW_EMPTY, KW_COL_UNLESS_BACKTICK, KW_IRREGULAR]
        .iter()
        .any(|l| l.contains(&w))
        || w == "unique"
}

/// A shape signature token: the kind (`c` identifier, `b` backtick, `n` number, lower-case keyword, `.`, `,`, `(`,
/// `f(` a bracket attached to the token before it, `)`, `*`) and its original text.
struct SigTok<'a> {
    kind: String,
    text: &'a str,
}

/// The ASCII whitespace that `sql_metadata` removes (plus `\x0b`).
fn is_sig_ws(c: char) -> bool {
    c.is_ascii_whitespace() || c == '\x0b'
}

/// The shape signature of a SELECT item for [`KW_TABLE`]: identifiers are replaced by their kind, table keywords
/// stay. `None` for other characters (quotes, operators, non-ASCII) or an unclosed backtick. Same as the corpus
/// generator (`crates/karat-desk/data/sql_metadata_keywords.tsv`).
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

/// The column that starts at token `i` (`a.b` is joined), like a `sql_metadata` column.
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

/// The table `crates/karat-desk/data/sql_metadata_keywords.tsv`: shape signature -> `sql_metadata` result (K-4).
static KW_TABLE: std::sync::LazyLock<std::collections::HashMap<&'static str, &'static str>> =
    std::sync::LazyLock::new(|| {
        include_str!("../data/sql_metadata_keywords.tsv")
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .filter_map(|l| l.split_once('\t'))
            .collect()
    });

/// `extract_fieldnames(field)` when `Parser(...).columns` is empty: check for a star, then `[0]` IndexError.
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

/// `extract_fieldnames(field)[0]` for an item that contains table keywords, from [`KW_TABLE`] (the ported
/// `sql_metadata` keyword table, W14/K-4). `None`: the shape is not in the table (the old path [`keyword_lead`]).
/// Identifiers other than table keywords are assumed to behave the same (the corpus uses `status` and `nope`).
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
        // `sql_metadata` fails inside sqlglot (`'NoneType' object has no attribute 'find'`).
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

/// The first column of one SELECT item. `Err` only for the IndexError of `extract_fieldnames(field)[0]`, and only
/// if `allow_empty` (a single item; in a comma list that form has not been verified, D-4).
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

/// `extract_fieldnames(field)[0]` for the column forms that Desk uses: without special characters as it is,
/// `` `tabX`.`f` ``/`tabX.f`/`` `f` `` with an optional alias becomes `tabX.f`/`f`, a simple function `f(column)`
/// becomes the column (so that the query engine rejects it as upstream), and a comma list (`name, title as t`)
/// becomes the column of the first item that is not a number literal. Verified against the oracle's `sql_metadata`.
/// Other expressions are answered with D-4.
fn extract_fieldname(field: &str) -> FrappeResult<String> {
    if !has_special_char(field) || field == "*" {
        return Ok(field.to_owned());
    }
    // `sql_metadata` (sqlparse) removes whitespace at the edges of an item (review finding M2 QRY2-5, oracle 8 Dec
    // 2026: " title" -> title, "name\t" -> name, "sum(qty) " -> qty). Only ASCII whitespace; other Unicode whitespace
    // still goes through the path for other forms (D-4).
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
    // STUB S-QUERY-03: `sql_metadata.Parser(...).columns` for other SQL expressions.
    parsed.ok_or_else(|| {
        FrappeError::not_implemented(format!(
            "reportview field in the form of an SQL expression ({field})"
        ))
    })
}

/// `get_parenttype_and_fieldname(field, data)`, then `get_meta_and_docfield`: the meta of the field's DocType and
/// whether the field exists.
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

/// `get_permitted_fields(doctype)` (`model/__init__.py`) for a `doctype` that is not text: `frappe.get_meta`,
/// `doctype in CORE_DOCTYPES` (frozenset: list/dict unhashable), columns that are all `DEFAULT_FIELDS` are returned
/// as they are, otherwise `only_has_select_perm(doctype)` -> `get_role_permissions` reads `doctype_meta.name`
/// (AttributeError).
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
        // `get_permitted_fields(doctype, parenttype=data.parenttype or data.parent_doctype)`: the parent's DocPerms
        // (`Meta.get_permissions(parenttype)` -> `frappe.get_meta(parenttype)`) only for a child table that does not
        // stop earlier (core DocTypes other than User, DocTypes whose columns are all `default_fields`).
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
        // `get_permitted_fields(doctype, parenttype=..., ignore_virtual=True)` for the session user
        // (`model/__init__.py`; `only_has_select_perm` and `get_permlevel_access` use `frappe.session.user`).
        let user = ctx.user.clone();
        let parenttype = match parenttype {
            Some(p) => Some(p),
            None => match parent {
                // `frappe.get_meta(parenttype).permissions`: the permissions of the DocType from
                // `frappe.get_meta(<value>)`.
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

    // `for field in list(data.fields or [])`: str -> characters, dict -> keys, number -> TypeError.
    let raw = match data.get("fields") {
        Some(v) if py::truthy(v) => v,
        _ => return Ok(()),
    };
    let snapshot;
    let items: &[Json] = match raw {
        Json::Array(a) => a,
        other => {
            snapshot = py::iterate(other).map_err(|e| FrappeError::from(QueryError::from(e)))?;
            &snapshot
        }
    };
    // Only a list has `data.fields.remove(field)`. The decision per name is always the same, so each name is checked
    // once, and upstream's removal one by one equals dropping all its occurrences at the end.
    let mut removed: HashSet<String> = HashSet::new();
    let mut remove = |name: &str| -> FrappeResult<()> {
        if !raw.is_array() {
            return Err(FrappeError::new(
                ExcType::AttributeError,
                format!("'{}' object has no attribute 'remove'", py::type_name(raw)),
            ));
        }
        removed.insert(name.to_owned());
        Ok(())
    };
    let mut seen: HashSet<&str> = HashSet::new();
    for field in items {
        let f = match field {
            Json::Object(_) => continue,
            Json::String(s) => s.as_str(),
            // `extract_fieldnames` has an `lru_cache`: a list argument is hashed first.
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
        if !seen.insert(f) {
            continue;
        }
        let fieldname = extract_fieldname(f)?;
        if fieldname.is_empty() {
            return Err(invalid_field(&fieldname));
        }
        let last = fieldname.rsplit('.').next().unwrap_or("").trim_matches('`');
        if last == "_comments" {
            remove(f)?;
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
        // `df.fieldname in meta.get_high_permlevel_fields()`, then `df.get("permlevel") not in
        // meta.get_permlevel_access(parenttype=data.doctype)` (session user; a child table uses the DocPerms of
        // `data.doctype`, perm.md pitfall 21).
        if df.get_int("permlevel") > 0 {
            let user = ctx.user.clone();
            // `parenttype=data.doctype` is not text: the permissions of the DocType from `frappe.get_meta(<value>)`,
            // falsy = without.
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
                remove(f)?;
            }
        }
    }
    if !removed.is_empty()
        && let Some(Json::Array(fields)) = data.get_mut("fields")
    {
        fields.retain(|v| !v.as_str().is_some_and(|f| removed.contains(f)));
    }
    Ok(())
}

/// A filter field name: text, or another value that passes `is_standard` without an error (list/dict without an
/// element/key `"."`).
enum FilterField<'a> {
    Str(&'a str),
    Other(&'a Json),
}

/// `is_standard(fieldname)` for a value that is not text (`reportview.py:is_standard`): `"." in fieldname` fails
/// for number/bool/None; a list/dict that contains `"."` fails in `fieldname.split`; otherwise it is not a standard
/// field.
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

/// `get_parenttype_and_fieldname(field, data)` for list/dict: `field.strip("`")`.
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
                    // STUB S-QUERY-03: a four-element filter with a list/dict DocType that matches the DocType:
                    // upstream goes on to the query engine (`check_filter_field_permission` -> `get_role_permissions`
                    // reads `doctype_meta.name`, AttributeError), the Karat engine models it differently (S-QUERY-08).
                    return Err(FrappeError::not_implemented(format!(
                        "reportview filter with a matching DocType {}",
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

/// `clean_params(data)`: drops `DISALLOWED_PARAMS`.
pub fn clean_params(data: &mut Map<String, Json>) {
    for p in DISALLOWED_PARAMS {
        data.shift_remove(p);
    }
}

/// Python `str(x)` for a form value (the message `Field not permitted in query: None`).
fn py_str(v: Option<&Json>) -> String {
    match v {
        None | Some(Json::Null) => "None".into(),
        Some(v) => py::str_of(v),
    }
}

/// `setup_group_by(data)`: the aggregate column `{FUNC: "`tabX`.`f`", "as": "_aggregate_column"}` for the Desk
/// group-by sidebar (`count`/`sum`/`avg` on `aggregate_on_doctype.aggregate_on_field`).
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
    // `frappe.db.has_column(doctype, column)`: `get_table_columns("tab" + doctype)`, then `column in columns`.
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
/// None`. Also used by `frappe.client.get_list` (stage S11).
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

/// `get_form_params()`: `frappe._dict(form_dict)` -> `clean_params` -> `validate_args`. Also used by
/// [`crate::export`] (`export_query`).
pub(crate) async fn get_form_params(ctx: &mut Ctx) -> FrappeResult<Data> {
    let mut data = ctx.form_dict.clone();
    clean_params(&mut data);
    validate_args(ctx, &mut data).await?;
    Ok(data)
}

/// `is_virtual_doctype(doctype)` (`frappe.get_meta(doctype).is_virtual`), then `get_controller(doctype)`; `None` for a
/// DocType with a table. Also used by [`crate::listview`] for `get_sidebar_stats`.
pub(crate) async fn virtual_list(
    ctx: &mut Ctx,
    doctype: &str,
) -> FrappeResult<Option<VirtualList>> {
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    if !meta.is_virtual() {
        return Ok(None);
    }
    let Some(list) = karat_doc::virtuals::registry().get_list(&meta.name) else {
        // STUB S-QUERY-03: `controller.get_list`/`get_count`/`get_stats` of the other virtual DocTypes.
        return Err(FrappeError::not_implemented(format!(
            "reportview virtual DocType {doctype}"
        )));
    };
    Ok(Some(list))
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

/// `DatabaseQuery.execute`, then `_save_user_settings`. `None`: `run` is falsy (JSON `false`/`0`), execute
/// returns the pypika `QueryBuilder` object before `_save_user_settings` ([`QueryError::NotRun`]).
pub(crate) async fn execute(ctx: &mut Ctx, data: &Data) -> FrappeResult<Option<QueryOutput>> {
    let ex = prepare_execute(data)?;
    // `DatabaseQuery(doctype).execute(**kwargs)`: `clean_params` drops `user`, so the session user.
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

/// `DatabaseQuery._save_user_settings` from `execute`: a text `user_settings` goes through `json.loads` outside the
/// `try`; the rest always fails silently upstream (`str.update`/`dict.update("{}")` raises and is swallowed), so
/// the only real effect is that `get_user_settings(doctype)` fills the `_user_settings` cache when it is empty.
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
        tracing::debug!(error = %e, "_save_user_settings error swallowed as upstream does");
    }
    Ok(())
}

/// `add_user_info(user, user_info)` for one user: `frappe.get_all("User", {"name": ("in", missing)},
/// ["full_name", "user_image", "name", "email", "time_zone"])`. `pub(crate)` since S8 W4 (M4-D11): reused by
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

/// `utils/__init__.py:add_user_info(user, user_info)` for any `_assign` value (W14): falsy is skipped, text is one
/// user, an iterable (list, dict = keys) per element (list/dict elements: unhashable `TypeError`), other values a
/// "not iterable" `TypeError`.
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

/// `frappe.get_all("User", {"name": ("in", missing_users)}, [...])`, then fills `user_info` per row.
pub async fn add_user_info_missing(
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

/// `compress(data)`: `[]` for an empty result, otherwise `{keys, values, user_info}`. Rows that are not dicts
/// (`pluck`, `as_list`) fail as in Python: `list(data[0])`, then `row.get(key)`.
pub(crate) async fn compress(ctx: &mut Ctx, out: QueryOutput) -> FrappeResult<Json> {
    let rows = match out {
        QueryOutput::Dicts(rows) => rows,
        other if other.is_empty() => return Ok(Json::Array(Vec::new())),
        QueryOutput::Lists(_) => {
            return Err(FrappeError::new(
                ExcType::AttributeError,
                // `Database.sql(as_dict=False)` without `as_list`: a MySQLdb tuple.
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
                // frappe's connection converters turn DECIMAL into `float` (`database/mariadb/database.py`):
                // `list(float)` (W14, oracle 12 Dec 2026).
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
    // `keys = list(data[0])`: non-str keys from `update` (S-QUERY-09, ported) are sent with their original value.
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

/// `parse_field(field)`: `(doctype, fieldname)`; `None` = `ValueError` (a qb aggregate dict, or
/// `count(`/`sum(`/`avg(`). `"`tabX`.`f`"` -> `("X", "f")` (`table[4:-1]`, `column.strip("`")`).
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

/// `str.capitalize()` (first letter upper case, the rest lower case).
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

/// `get_field_info(fields, parent_doctype)` without `label` (only `export_query` uses the label): `fieldname`,
/// `fieldtype`, `options`, `ignore_user_permissions` per field, including the default df (`owner`/`modified_by`
/// Link User) and `frappe.get_meta(options)` for a Link (checks `translated_doctype`; an unknown DocType error is
/// passed on).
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
            // `frappe.get_meta(options).translated_doctype` (decides `translatable`).
            karat_meta::get_meta(ctx, options).await?;
        }
        out.push(info);
    }
    Ok(out)
}

/// `get_result_key(field, info)`: alias `x as y` (`strip(" '`\"")`), otherwise `info["fieldname"]`.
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

/// `send_compressed_link_titles(args, data)` (FR-DESK-4, S8 W4): a `compress` result with rows (dict) gets
/// `_link_titles` (titles of Link columns to DocTypes with `show_title_field_in_link`); an empty result (`[]`) does
/// not.
pub(crate) async fn send_compressed_link_titles(
    ctx: &mut Ctx,
    data: &Data,
    out: &Json,
) -> FrappeResult<()> {
    let Json::Object(compressed) = out else {
        return Ok(());
    };
    let doctype = doctype_of(data)?;
    // `zip(args.fields, get_field_info(args.fields, ...))`: `args.fields` is iterated as in Python.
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

/// `compress(query)` on a query that was not run (`run` falsy): the QueryBuilder object is truthy, `list(data[0])`
/// -> `pypika/terms.py:Term.__getitem__` (the pypika text as it is, without the opening quote).
pub(crate) fn compress_not_run() -> FrappeError {
    FrappeError::new(ExcType::TypeError, "Field' object is not subscriptable")
}

/// `@frappe.whitelist() @frappe.read_only() def get()`.
fn get<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let mut data = get_form_params(ctx).await?;
        let with_link_titles = data
            .shift_remove("with_link_titles")
            .is_some_and(|v| py::sbool(&v));
        let dt = doctype_arg(&data);
        let controller = virtual_arg(ctx, &dt).await?;
        if let DtArg::Other(v) = &dt {
            return Err(non_str_execute(v, &data));
        }
        let rows = match controller {
            Some(c) => QueryOutput::Dicts((c.get_list)(ctx, &data).await?),
            None => execute(ctx, &data).await?.ok_or_else(compress_not_run)?,
        };
        let out = compress(ctx, rows).await?;
        if with_link_titles {
            send_compressed_link_titles(ctx, &data, &out).await?;
        }
        Ok(Some(out))
    })
}

/// `@frappe.whitelist() @frappe.read_only() def get_list()`: the result without `compress`.
fn get_list<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let data = get_form_params(ctx).await?;
        let dt = doctype_arg(&data);
        let controller = virtual_arg(ctx, &dt).await?;
        if let DtArg::Other(v) = &dt {
            return Err(non_str_execute(v, &data));
        }
        if let Some(c) = controller {
            let rows = (c.get_list)(ctx, &data).await?;
            return Ok(Some(QueryOutput::Dicts(rows).to_json()));
        }
        match execute(ctx, &data).await? {
            Some(out) => Ok(Some(get_list_json(out)?)),
            // A query object is returned to the response: `json_handler` fails in `build_response` and once more in
            // `report_error`, the exception escapes to gunicorn (plain HTML 500).
            None => Err(QueryError::NotRun.into()),
        }
    })
}

/// The `get_list` result as response JSON: non-str row keys from `update` (S-QUERY-09, ported) are written like
/// orjson with `OPT_NON_STR_KEYS` (`1`, `1.0`, `1e+20`, `true`, `null`).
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
                // STUB S-QUERY-09: a str key and a non-str key that are written the same (`{"1": a, 1: b}`): orjson
                // writes duplicate keys, a Karat JSON object cannot hold them.
                return Err(FrappeError::not_implemented(format!(
                    "get_list with an update that produces duplicate key {text}"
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

/// The body of `reportview.get_count()`, which reads the whole `frappe.form_dict` (also used by
/// `frappe.client.get_count` and `/api/v2/doctype/<dt>/count`, stage S11, after `form_dict` has been filled).
pub async fn get_count_from_form(ctx: &mut Ctx) -> MethodResult {
    {
        let mut data = get_form_params(ctx).await?;
        let dt = doctype_arg(&data);
        if let Some(c) = virtual_arg(ctx, &dt).await? {
            return Ok(Some(Json::from((c.get_count)(ctx, &data).await?)));
        }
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
            // `execute(**args, run=0)` with a `run` key in args.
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
            // `ignore_ddl` without a table: `execute` gives `[]`, then `frappe.qb.from_([])` fails when it is rendered.
            return Err(FrappeError::new(
                ExcType::AttributeError,
                "'list' object has no attribute 'get_sql'",
            ));
        };
        // MariaDB runs the subquery: an unknown column is rejected first (FR-DB-4, M2-D8).
        partial.check_columns()?;
        let (count_sql, params) = karat_db::qb::build(&partial.count_statement())?;
        // `count_query.run()`/`frappe.db.sql(...)`: a syntax error is recorded as `Syntax error in query`
        // (`_debug_messages`).
        let mut log = Vec::new();
        let count = if limit == 0 {
            let res =
                karat_db::query::dbutil::sql(&mut ctx.db, &count_sql, &params, &mut log).await;
            ctx.debug_log.extend(log);
            first_int(&res?)
        } else {
            // A 1 second time limit: an accurate count can be requested without `limit` (D-6: static dialect prefix).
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

/// `_FIELDNAME_RE = re.compile(r"^[a-zA-Z0-9_]+$")` with `re.match` (`$` also matches before a final `\n`).
fn fieldname_re_match(s: &str) -> bool {
    let body = s.strip_suffix('\n').unwrap_or(s);
    !body.is_empty() && body.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// `_validate_group_by_field(raw, doctype)` (`reportview.py` 239-254): a non-empty str, `parse_field` (aggregate ->
/// ValueError), `_FIELDNAME_RE`, then `frappe.db.has_column(field_doctype or doctype, fieldname)`
/// (`TableMissingError` is caught); every failure is `raise_invalid_field(raw)`.
async fn validate_group_by_field(
    ctx: &mut Ctx,
    raw: Option<&Json>,
    doctype: &str,
) -> FrappeResult<()> {
    let raw_text = match raw {
        Some(Json::String(s)) if !s.is_empty() => s.as_str(),
        // `group_by.get("group_by", "")`: missing key -> "".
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

/// `frappe.db.exists("Report", name)` (`database.py:exists`: `"Report" == name` always exists; MariaDB compares an
/// int numerically).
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

/// `report.<field> == "<text>"`.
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

/// `frappe.msgprint(_("Report {0} <action>").format(frappe.bold(report.name)), indicator="green", alert=True)`.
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

/// `@frappe.whitelist(methods=["POST", "PUT"]) def save_report(name: str | int, doctype: str, report_settings:
/// str)` (`reportview.py` 395-433, W8, K-1): an existing report must be non-standard, Report Builder, and owned by
/// the session user or covered by write permission; a new report needs create permission on Report and read on
/// `doctype`. `json.loads(report_settings)`, `_validate_group_by_args` for a dict `group_by`, then
/// `report.save(ignore_permissions=True)` through the narrow Report controller ([`karat_doc::report`]).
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
/// the report must be non-standard, Report Builder, and owned by the session user or covered by delete permission;
/// then `report.delete(ignore_permissions=True)` (`frappe.delete_doc`).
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

    /// All occurrences of a dropped field are gone, the other fields keep their order, and a long list with the same
    /// name finishes in one pass (each removal used to scan the list again).
    #[tokio::test]
    async fn validate_fields_drops_all_occurrences() {
        let dir = std::env::temp_dir().join(format!("karat-reportview-{}", std::process::id()));
        let site = dir.join("test.localhost");
        std::fs::create_dir_all(&site).unwrap();
        let conf = r#"{"db_host":"127.0.0.1","db_port":1,"db_name":"nodb","db_password":"x"}"#;
        std::fs::write(site.join("site_config.json"), conf).unwrap();
        // A lazy pool that never connects in this test.
        let site = karat_db::Sites::new(dir.clone())
            .get("test.localhost")
            .await;
        std::fs::remove_dir_all(&dir).unwrap();
        let mut ctx = Ctx::new(
            site.unwrap(),
            karat_core::RequestHead::none(),
            std::sync::Arc::new(karat_core::SystemClock),
            std::sync::Arc::new(karat_core::SingleDoc::new("System Settings")),
        );
        let mut check = async |fields: Json| {
            let mut data = Data::new();
            data.insert("doctype".into(), json!("KT Simple"));
            data.insert("fields".into(), fields);
            validate_fields(&mut ctx, &mut data)
                .await
                .map(|()| data["fields"].clone())
        };
        let mixed =
            json!(["name", "_comments", {"a": 1}, "name", "`_comments`", "_comments", "owner"]);
        assert_eq!(
            check(mixed).await.unwrap(),
            json!(["name", {"a": 1}, "name", "owner"])
        );
        let e = check(json!({"_comments": 1})).await.unwrap_err();
        assert_eq!(e.message, "'dict' object has no attribute 'remove'");
        let long = |n: usize| Json::Array(vec![json!("_comments"); n]);
        let started = std::time::Instant::now();
        assert_eq!(check(long(200_000)).await.unwrap(), json!([]));
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    #[test]
    fn extract_fieldname_like_sql_metadata() {
        // Oracle results of `extract_fieldnames` (bench console, 7 Dec 2026).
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
        // `sql_metadata` gives `[]` (IndexError upstream) or another expression: D-4.
        // Comma list: the column of the first item that is not a number literal (oracle sql_metadata 8 Dec 2026).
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
        // A token after a space is read as an alias, the rest is ignored (oracle sql_metadata 8 Dec 2026).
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
        // ASCII whitespace at the edges is removed (QRY2-5, oracle sql_metadata 8 Dec 2026).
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
        // Leading SQL keywords (QRY2-3, oracle sql_metadata 8 Dec 2026).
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
        // Irregular forms from the keyword table (W14, K-4; scenario read/fields/edge_keywords_irregular).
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
        // Forms outside the table are still D-4 S-QUERY-03.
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

    /// Oracle `sql_metadata` corpus (`crates/karat-desk/data/sql_metadata_sample.json`, 12 Dec 2026): every item
    /// that is not D-4 must equal the oracle's `extract_fieldnames(field)[0]`, and items with a table signature are not
    /// D-4.
    #[test]
    fn extract_fieldname_matches_oracle_corpus() {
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
                    "{field:?} is in the table but D-4"
                );
                continue;
            }
            assert_eq!(got, want, "{field:?}");
            checked += 1;
        }
        assert!(checked > 3000, "{checked}");
    }

    #[test]
    fn standard_and_parse_json() {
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
        // The position comes from serde_json (DEV-12); Python: `line 1 column 1 (char 0)`.
        assert!(err.message.starts_with("Expecting value: line 1 column "));
    }

    /// `_FIELDNAME_RE.match` (`re`: `$` also matches before one final `\n`; explicit ASCII character class).
    #[test]
    fn fieldname_re_like_python() {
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
    fn parse_field_and_result_key() {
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
