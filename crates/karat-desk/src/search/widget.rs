//! `frappe/desk/search.py:search_widget` (FR-DESK-5, S8 W1/W2): the custom query path, the SQL path (duplicate
//! `or_filters`, `enabled`/`disabled`, `show_title_field_in_link`, `LOCATE` relevance with an escaped needle), and
//! the `translated_doctype` path (`page_translated`).

use super::pyfn::{self, Cell};
use super::queries::{self, QueryCall, Resolved};
use super::translate::Translator;
use karat_core::{Ctx, DocMeta, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::{QueryOutput, py};
use serde_json::{Map, Value as Json};
use std::collections::HashSet;

/// The `search_widget` result: a list of rows (`as_list`) or a list of dicts (`as_dict`).
#[derive(Debug, Clone, PartialEq)]
pub enum Rows {
    Lists(Vec<Vec<Cell>>),
    Dicts(Vec<Vec<(String, Cell)>>),
}

impl Rows {
    pub fn len(&self) -> usize {
        match self {
            Rows::Lists(r) => r.len(),
            Rows::Dicts(r) => r.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The JSON value for the response.
    pub fn to_json(&self) -> Json {
        match self {
            Rows::Lists(rows) => Json::Array(
                rows.iter()
                    .map(|r| Json::Array(r.iter().map(|c| c.value.to_json()).collect()))
                    .collect(),
            ),
            Rows::Dicts(rows) => Json::Array(
                rows.iter()
                    .map(|r| {
                        Json::Object(
                            r.iter()
                                .map(|(k, c)| (k.clone(), c.value.to_json()))
                                .collect(),
                        )
                    })
                    .collect(),
            ),
        }
    }

    /// `x[0]` (list row) or `x.name` (dict row) as `cstr` text.
    fn names(&self) -> Vec<String> {
        match self {
            Rows::Lists(rows) => rows
                .iter()
                .map(|r| r.first().map(Cell::cstr).unwrap_or_default())
                .collect(),
            Rows::Dicts(rows) => rows
                .iter()
                .map(|r| {
                    r.iter()
                        .find(|(k, _)| k == "name")
                        .map(|(_, c)| c.cstr())
                        .unwrap_or_default()
                })
                .collect(),
        }
    }
}

/// The `search_widget` arguments after type validation.
#[derive(Debug, Clone, Default)]
pub struct SearchArgs {
    pub doctype: String,
    pub txt: String,
    pub query: Option<String>,
    pub searchfield: Option<String>,
    pub start: Json,
    pub page_length: Json,
    pub filters: Json,
    pub filter_fields: Option<String>,
    pub as_dict: bool,
    pub reference_doctype: Option<String>,
    pub ignore_user_permissions: bool,
    pub link_fieldname: Option<String>,
    pub for_link_validation: bool,
    pub query_filters_as_dict: bool,
    pub keep_order: bool,
}

/// The `search_widget` result: rows, or the HTML 404 page has already been set (`respond_as_web_page`,
/// `return []`).
pub enum Outcome {
    Rows(Rows),
    NotFoundPage,
}

/// Errors of `query` that are answered with the 404 page (`search_widget` 219).
const NOT_FOUND: [ExcType; 3] = [
    ExcType::PermissionError,
    ExcType::AppNotInstalledError,
    ExcType::ImportError,
];

/// Desk fields that are searched with `like` (`search.py` 266-276).
const SEARCHABLE_FIELDTYPES: [&str; 9] = [
    "Autocomplete",
    "Data",
    "Text",
    "Small Text",
    "Long Text",
    "Link",
    "Select",
    "Read Only",
    "Text Editor",
];

/// Fieldtypes whose column is `decimal(21,9)` (mysqlclient: `Decimal`).
const DECIMAL_FIELDTYPES: [&str; 3] = ["Float", "Currency", "Percent"];

/// `SPECIAL_CHAR_PATTERN = re.compile(r"[\W]", flags=re.UNICODE)` (`frappe/database/schema.py`): characters that
/// are not `str.isalnum()` and not `_`.
fn has_special_char(s: &str) -> bool {
    s.chars().any(|c| !(c == '_' || c.is_alphanumeric()))
}

/// `sanitize_searchfield(searchfield)`.
pub fn sanitize_searchfield(ctx: &mut Ctx, searchfield: &str) -> FrappeResult<()> {
    if searchfield.is_empty() {
        return Ok(());
    }
    if has_special_char(searchfield) {
        return Err(ctx.throw(
            ExcType::DataError,
            format!("Invalid Search Field {searchfield}"),
        ));
    }
    Ok(())
}

/// `page_translated(values, txt, as_dict, start, page_length)`: `filter_translated` (the texts `cstr(value)` and
/// `_(cstr(value))`), sort with `relevance_sorter`, slice.
fn page_translated(rows: Rows, txt: &str, start: i64, page_length: i64, tr: &Translator) -> Rows {
    let re = pyfn::TranslatedMatcher::new(txt);
    let matches = |cells: &mut dyn Iterator<Item = &Cell>| {
        for c in cells {
            let text = c.cstr();
            if re.is_match(&text) || re.is_match(&tr.tr(&text)) {
                return true;
            }
        }
        false
    };
    match rows {
        Rows::Lists(rows) => {
            let mut kept: Vec<Vec<Cell>> = rows
                .into_iter()
                .filter(|r| matches(&mut r.iter()))
                .collect();
            pyfn::sort_by_relevance(&mut kept, txt, tr, |r| {
                r.first().map(Cell::cstr).unwrap_or_default()
            });
            Rows::Lists(pyfn::py_slice(kept, start, page_length))
        }
        Rows::Dicts(rows) => {
            let mut kept: Vec<Vec<(String, Cell)>> = rows
                .into_iter()
                .filter(|r| matches(&mut r.iter().map(|(_, c)| c)))
                .collect();
            pyfn::sort_by_relevance(&mut kept, txt, tr, |r| {
                r.iter()
                    .find(|(k, _)| k == "name")
                    .map(|(_, c)| c.cstr())
                    .unwrap_or_default()
            });
            Rows::Dicts(pyfn::py_slice(kept, start, page_length))
        }
    }
}

/// The `_()` dictionary is loaded only if its result can be visible (at least `min_rows` rows): `filter_translated`
/// on an empty list does not call `_()`, and `sorted` on fewer than two rows does not change the order (CPython
/// still computes the key, but without effect).
async fn translator_for(ctx: &mut Ctx, rows: &Rows, min_rows: usize) -> FrappeResult<Translator> {
    if rows.len() < min_rows {
        return Ok(Translator::identity());
    }
    Translator::load(ctx, "search_widget").await
}

/// `page_translated` with the `_()` dictionary loaded if there are rows.
async fn page_translated_ctx(
    ctx: &mut Ctx,
    rows: Rows,
    txt: &str,
    start: i64,
    page_length: i64,
) -> FrappeResult<Rows> {
    let tr = translator_for(ctx, &rows, 1).await?;
    Ok(page_translated(rows, txt, start, page_length, &tr))
}

/// `sorted(values, key=lambda x: relevance_sorter(x, txt, as_dict))`.
fn sort_rows(rows: &mut Rows, txt: &str, tr: &Translator) {
    let names = rows.names();
    let mut order: Vec<usize> = (0..names.len()).collect();
    pyfn::sort_by_relevance(&mut order, txt, tr, |i| {
        names.get(*i).cloned().unwrap_or_default()
    });
    match rows {
        Rows::Lists(r) => reorder(r, &order),
        Rows::Dicts(r) => reorder(r, &order),
    }
}

fn reorder<T>(rows: &mut Vec<T>, order: &[usize]) {
    let mut slots: Vec<Option<T>> = std::mem::take(rows).into_iter().map(Some).collect();
    for &i in order {
        if let Some(v) = slots.get_mut(i).and_then(Option::take) {
            rows.push(v);
        }
    }
}

/// The source column name of one `fields` item (`"title as label"`, `` `tabX`.`f` ``).
fn source_fieldname(field: &str) -> String {
    let lower = field.to_ascii_lowercase();
    let base = match lower.find(" as ") {
        Some(i) => &field[..i],
        None => field,
    };
    let base = base.trim().rsplit('.').next().unwrap_or("");
    base.trim_matches('`').to_owned()
}

/// Decimal column flags per `fields` position.
fn decimal_columns(meta: &DocMeta, fields: &[Json]) -> Vec<bool> {
    fields
        .iter()
        .map(|f| match f {
            Json::String(s) => meta
                .get_field(&source_fieldname(s))
                .is_some_and(|df| DECIMAL_FIELDTYPES.contains(&df.fieldtype())),
            _ => false,
        })
        .collect()
}

/// The `QueryOutput` of `frappe.get_list` becomes [`Rows`] with decimal flags.
fn to_rows(out: QueryOutput, meta: &DocMeta, fields: &[Json]) -> Rows {
    let flags = decimal_columns(meta, fields);
    let cell = |i: usize, v: Value| Cell {
        decimal: matches!(v, Value::Float(_)) && flags.get(i).copied().unwrap_or(false),
        value: v,
    };
    match out {
        QueryOutput::Lists(rows) => Rows::Lists(
            rows.into_iter()
                .map(|r| r.into_iter().enumerate().map(|(i, v)| cell(i, v)).collect())
                .collect(),
        ),
        QueryOutput::Dicts(rows) => Rows::Dicts(
            rows.into_iter()
                .map(|r| {
                    r.into_iter()
                        .enumerate()
                        .map(|(i, (k, v))| (k, cell(i, v)))
                        .collect()
                })
                .collect(),
        ),
        QueryOutput::Pluck(vals) => {
            Rows::Lists(vals.into_iter().map(|v| vec![cell(0, v)]).collect())
        }
    }
}

/// `json.loads(filter_fields)`, then `list(set(fields + ...))` and `f.strip()` per item. Python `set` order
/// depends on `PYTHONHASHSEED` per process; Karat uses insertion order without duplicates.
fn merge_filter_fields(fields: Vec<String>, filter_fields: &str) -> FrappeResult<Vec<String>> {
    let loaded = karat_meta::user_settings::json_loads_stdlib(filter_fields)?;
    let Json::Array(extra) = loaded else {
        return Err(FrappeError::new(
            ExcType::TypeError,
            format!(
                "can only concatenate list (not \"{}\") to list",
                py::type_name(&loaded)
            ),
        ));
    };
    let mut seen: HashSet<String> = fields.iter().cloned().collect();
    let mut out = fields;
    for v in &extra {
        if let Json::Array(_) | Json::Object(_) = v {
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!("unhashable type: '{}'", py::type_name(v)),
            ));
        }
    }
    for v in extra {
        let Json::String(s) = v else {
            return Err(FrappeError::new(
                ExcType::AttributeError,
                format!("'{}' object has no attribute 'strip'", py::type_name(&v)),
            ));
        };
        if seen.insert(s.clone()) {
            out.push(s);
        }
    }
    Ok(out)
}

/// `search_widget(...)` (`search.py` 125-348).
pub async fn search_widget(ctx: &mut Ctx, args: SearchArgs) -> FrappeResult<Outcome> {
    let SearchArgs {
        doctype,
        txt,
        query,
        mut searchfield,
        start,
        page_length,
        filters,
        mut filter_fields,
        as_dict,
        reference_doctype,
        mut ignore_user_permissions,
        link_fieldname,
        for_link_validation,
        query_filters_as_dict,
        keep_order,
    } = args;

    if ignore_user_permissions {
        match (
            reference_doctype.as_deref().filter(|s| !s.is_empty()),
            link_fieldname.as_deref().filter(|s| !s.is_empty()),
        ) {
            (Some(rd), Some(lf)) => {
                ignore_user_permissions =
                    super::ignore_perm::validate_ignore_user_permissions(ctx, rd, lf, &doctype)
                        .await?;
            }
            // `frappe.logger().error(...)`: the flag is dropped silently.
            _ => {
                tracing::error!(
                    "setting ignore_user_permissions=True requires reference_doctype and link_fieldname to be \
                     set. Ignoring flag."
                );
                ignore_user_permissions = false;
            }
        }
    }
    if ignore_user_permissions {
        searchfield = None;
        filter_fields = None;
    }

    let start = karat_core::pystr::cint(&start);
    let mut page_length = karat_core::pystr::cint(&page_length);
    if page_length <= 0 {
        page_length = pyfn::PAGE_LENGTH_FOR_LINK_VALIDATION;
    }

    let mut filters = match filters {
        Json::String(s) => karat_meta::user_settings::json_loads_stdlib(&s)?,
        other => other,
    };

    if let Some(sf) = searchfield.as_deref().filter(|s| !s.is_empty()) {
        sanitize_searchfield(ctx, sf)?;
    }
    let searchfield = searchfield
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "name".to_owned());

    let mut query = query.filter(|q| !q.is_empty());
    if query.is_none() {
        let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
        if let Some(q) = hooks
            .dict("standard_queries")
            .and_then(|m| m.get(&doctype))
            .and_then(Json::as_array)
            .and_then(|a| a.last())
            .and_then(Json::as_str)
        {
            query = Some(q.to_owned());
        }
    }

    if filters.is_null() {
        filters = Json::Object(Map::new());
    }

    if let Some(query) = query {
        let query = queries::override_whitelisted_method(ctx, &query).await?;
        let meta = karat_meta::get_meta(ctx, &doctype).await?;
        let translated = meta.truthy("translated_doctype");
        if query_filters_as_dict && let Json::Array(list) = &filters {
            filters = queries::make_dict_from_filter_list(list)?;
        }
        let call = QueryCall {
            doctype: doctype.clone(),
            txt: if translated {
                String::new()
            } else {
                txt.clone()
            },
            searchfield,
            start: if translated { 0 } else { start },
            page_length: if translated {
                pyfn::PAGE_LENGTH_FOR_LINK_VALIDATION
            } else {
                page_length
            },
            filters,
            as_dict,
            reference_doctype,
            ignore_user_permissions,
            link_fieldname,
            ignore_user_permissions_for_doctype: ignore_user_permissions.then(|| doctype.clone()),
        };
        let result = match queries::resolve(ctx, &query).await? {
            Resolved::Port(f) => f(ctx, call).await,
            Resolved::Call(path) => queries::call_registered(ctx, &path, call).await,
            Resolved::NotFound(err) => Err(err),
        };
        // The `except` at 219-229 wraps `get_attr`, `is_whitelisted`, and the call of the query.
        let values = match result {
            Ok(values) => values,
            Err(err)
                if err.uncaught
                    || !NOT_FOUND.iter().any(|exc| err.exc.is_a(*exc))
                    || ctx.site.config.truthy("developer_mode") =>
            {
                return Err(err);
            }
            Err(_) => {
                karat_http::response::respond_as_web_page(
                    ctx,
                    "Invalid Method",
                    "Method not found",
                    karat_http::response::WebPageOpts {
                        indicator_color: Some("red".into()),
                        http_status_code: Some(404),
                        ..Default::default()
                    },
                );
                return Ok(Outcome::NotFoundPage);
            }
        };
        if !for_link_validation && translated {
            return Ok(Outcome::Rows(
                page_translated_ctx(ctx, values, &txt, start, page_length).await?,
            ));
        }
        return Ok(Outcome::Rows(values));
    }

    let meta = karat_meta::get_meta(ctx, &doctype).await?;
    let translated = meta.truthy("translated_doctype");

    let mut include_disabled = false;
    // A filter that is not a dict/list (e.g. `json.loads("5")`) is passed on as it is to `frappe.get_list`
    // (`name = <value>`, float `ValueError`); `filters.append` (`for_link_validation`, `enabled`/`disabled`) fails as
    // in Python.
    let mut scalar_filters: Option<Json> = None;
    let mut filter_list: Vec<Json> = match filters {
        Json::Object(mut m) => {
            if let Some(v) = m.shift_remove("include_disabled") {
                // `filters["include_disabled"] == 1` (True is also == 1).
                include_disabled = match &v {
                    Json::Bool(b) => *b,
                    Json::Number(n) => n.as_f64() == Some(1.0),
                    _ => false,
                };
            }
            let mut out = Vec::with_capacity(m.len());
            for (k, v) in &m {
                out.push(pyfn::make_filter_tuple(&doctype, k, v)?);
            }
            out
        }
        Json::Array(list) => list,
        other => {
            let appends = for_link_validation
                || has_check_field(&meta, "enabled")
                || has_check_field(&meta, "disabled");
            if appends {
                return Err(FrappeError::new(
                    ExcType::AttributeError,
                    format!(
                        "'{}' object has no attribute 'append'",
                        py::type_name(&other)
                    ),
                ));
            }
            scalar_filters = Some(other);
            Vec::new()
        }
    };

    if for_link_validation {
        filter_list.push(serde_json::json!([doctype, "name", "=", txt]));
    }

    let mut or_filters: Vec<Json> = Vec::new();
    if !txt.is_empty() {
        let mut search_fields = vec!["name".to_owned()];
        if let Some(t) = meta.get_str("title_field").filter(|t| !t.is_empty()) {
            search_fields.push(t.to_owned());
        }
        if meta.get_str("search_fields").is_some_and(|s| !s.is_empty()) {
            search_fields.extend(meta.search_fields());
        }
        for f in &search_fields {
            let stripped = karat_core::pystr::py_strip(f);
            let fmeta = meta.get_field(stripped);
            if !translated
                && (f == "name"
                    || fmeta.is_some_and(|df| SEARCHABLE_FIELDTYPES.contains(&df.fieldtype())))
            {
                or_filters.push(serde_json::json!([
                    doctype,
                    stripped,
                    "like",
                    format!("%{txt}%")
                ]));
            }
        }
    }

    if !include_disabled {
        if has_check_field(&meta, "enabled") {
            filter_list.push(serde_json::json!([doctype, "enabled", "=", 1]));
        }
        if has_check_field(&meta, "disabled") {
            filter_list.push(serde_json::json!([doctype, "disabled", "!=", 1]));
        }
    }

    let mut fields = pyfn::get_std_fields_list(&meta, &searchfield);
    if let Some(ff) = filter_fields.as_deref().filter(|s| !s.is_empty()) {
        fields = merge_filter_fields(fields, ff)?;
    }
    let mut formatted: Vec<Json> = fields
        .iter()
        .map(|f| Json::String(karat_core::pystr::py_strip(f).to_owned()))
        .collect();
    if meta.truthy("show_title_field_in_link")
        && let Some(t) = meta.get_str("title_field").filter(|t| !t.is_empty())
    {
        let at = formatted.len().min(1);
        formatted.insert(at, Json::String(format!("{t} as label")));
    }

    let order_by_meta = pyfn::get_order_by(&meta)?;
    let mut order_by = format!("idx desc, {order_by_meta}, `tab{doctype}`.`name` asc");

    let add_relevance = !txt.is_empty() && !for_link_validation && !translated;
    if add_relevance {
        let needle = pyfn::relevance_needle(&txt);
        formatted.push(serde_json::json!({
            "IFNULL": [{"DIV": [1, {"NULLIF": [{"LOCATE": [needle, "name"]}, 0]}]}, -9999],
            "as": "_relevance",
        }));
        order_by = format!("_relevance desc, {order_by}");
    }

    let mut kwargs = Map::new();
    kwargs.insert(
        "filters".into(),
        scalar_filters.unwrap_or(Json::Array(filter_list)),
    );
    kwargs.insert("fields".into(), Json::Array(formatted.clone()));
    kwargs.insert("or_filters".into(), Json::Array(or_filters));
    kwargs.insert(
        "limit_start".into(),
        Json::from(if translated { 0 } else { start }),
    );
    kwargs.insert(
        "limit_page_length".into(),
        if translated {
            Json::Null
        } else {
            Json::from(page_length)
        },
    );
    kwargs.insert("order_by".into(), Json::String(order_by));
    kwargs.insert(
        "ignore_permissions".into(),
        Json::Bool(doctype == "DocType"),
    );
    kwargs.insert(
        "ignore_user_permissions".into(),
        Json::Bool(ignore_user_permissions),
    );
    kwargs.insert(
        "reference_doctype".into(),
        reference_doctype.map_or(Json::Null, Json::String),
    );
    kwargs.insert("as_list".into(), Json::Bool(!as_dict));
    kwargs.insert("strict".into(), Json::Bool(false));
    let out = crate::client::frappe_get_list(ctx, &doctype, kwargs).await?;
    let mut values = to_rows(out, &meta, &formatted);

    if !for_link_validation {
        if translated {
            values = page_translated_ctx(ctx, values, &txt, start, page_length).await?;
        } else if !keep_order {
            let tr = translator_for(ctx, &values, 2).await?;
            sort_rows(&mut values, &txt, &tr);
        }
        if add_relevance {
            match &mut values {
                Rows::Dicts(rows) => {
                    for r in rows {
                        r.retain(|(k, _)| k != "_relevance");
                    }
                }
                Rows::Lists(rows) => {
                    for r in rows {
                        r.pop();
                    }
                }
            }
        }
    }
    Ok(Outcome::Rows(values))
}

/// `meta.get("fields", {"fieldname": f, "fieldtype": "Check"})`.
fn has_check_field(meta: &DocMeta, fieldname: &str) -> bool {
    meta.fields
        .iter()
        .any(|df| df.fieldname() == Some(fieldname) && df.fieldtype() == "Check")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searchfield_special_characters() {
        assert!(!has_special_char("title"));
        assert!(!has_special_char("judul_1"));
        assert!(!has_special_char("ñame"));
        assert!(has_special_char("ti tle"));
        assert!(has_special_char("name`"));
        assert!(has_special_char("a.b"));
        assert!(has_special_char("a-b"));
    }

    #[test]
    fn source_columns() {
        assert_eq!(source_fieldname("title as label"), "title");
        assert_eq!(source_fieldname("`tabKT Simple`.`qty`"), "qty");
        assert_eq!(source_fieldname("qty AS q"), "qty");
        assert_eq!(source_fieldname("name"), "name");
    }

    #[test]
    fn merging_filter_fields() {
        let base = vec!["name".to_owned(), "title".to_owned()];
        assert_eq!(
            merge_filter_fields(base.clone(), r#"["status", "name"]"#).unwrap(),
            vec!["name", "title", "status"]
        );
        let e = merge_filter_fields(base.clone(), r#"{"a": 1}"#).unwrap_err();
        assert_eq!(e.exc, ExcType::TypeError);
        assert_eq!(
            e.message,
            "can only concatenate list (not \"dict\") to list"
        );
        let e = merge_filter_fields(base.clone(), "[1]").unwrap_err();
        assert_eq!(e.message, "'int' object has no attribute 'strip'");
        let e = merge_filter_fields(base, "[[1]]").unwrap_err();
        assert_eq!(e.message, "unhashable type: 'list'");
    }

    #[test]
    fn row_relevance_order() {
        let mk = |n: &str| vec![Cell::plain(Value::Str(n.into()))];
        let mut rows = Rows::Lists(vec![mk("b-alpha"), mk("alpha-2"), mk("Alpha-1"), mk("c")]);
        sort_rows(&mut rows, "alpha", &Translator::identity());
        assert_eq!(rows.names(), vec!["Alpha-1", "alpha-2", "b-alpha", "c"]);
    }

    #[test]
    fn translated_pages() {
        let mk = |n: &str| vec![Cell::plain(Value::Str(n.into()))];
        let rows = Rows::Lists(vec![
            mk("System Manager"),
            mk("KT User"),
            mk("Desk User"),
            mk("Accounts User"),
            mk("Guest"),
        ]);
        let out = page_translated(rows, "user", 1, 2, &Translator::identity());
        assert_eq!(out.names(), vec!["Desk User", "KT User"]);
        // The `_(value)` text is matched too and becomes the sort key (`İ` equals `i` in Python `re`).
        let tr = Translator::from_pairs(&[("Virgin Islands, British", "British Virgin Islands")]);
        let rows = Rows::Lists(vec![
            mk("Cayman Islands"),
            mk("Virgin Islands, British"),
            mk("Bouvet Island"),
        ]);
        let out = page_translated(rows, "İsl", 0, 10, &tr);
        assert_eq!(
            out.names(),
            vec!["Bouvet Island", "Virgin Islands, British", "Cayman Islands"]
        );
        let rows = Rows::Lists(vec![mk("Cayman Islands"), mk("Virgin Islands, British")]);
        let out = page_translated(rows, "british", 0, 10, &tr);
        assert_eq!(out.names(), vec!["Virgin Islands, British"]);
    }

    /// Linear merge: insertion order, no duplicates, for long lists.
    #[test]
    fn long_filter_fields() {
        let extra: Vec<String> = (0..100_000)
            .chain(0..100_000)
            .map(|i| format!("f{i}"))
            .collect();
        let text = serde_json::to_string(&extra).unwrap();
        let start = std::time::Instant::now();
        let got = merge_filter_fields(vec!["name".into(), "f7".into()], &text).unwrap();
        assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
        assert_eq!(got.len(), 100_001);
        assert_eq!(got[..4], ["name", "f7", "f0", "f1"]);
    }
}
