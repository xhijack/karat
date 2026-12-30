//! Document Naming Rule (FR-DOC-7): port of `model/naming.py:set_naming_from_document_naming_rule` (236–257) and
//! `core/doctype/document_naming_rule/document_naming_rule.py:DocumentNamingRule.apply` (90–104), with
//! `utils/data.py:evaluate_filters`/`compare` for the conditions (`=`, `!=`, `>`, `<`, `>=`, `<=`).
//!
//! Upstream reads the list of rules from the `client_cache` key `document_naming_rule_map::<doctype>`
//! (`cache_manager.get_doctype_map`) and their content from `document_cache` (`frappe.get_cached_doc`), so the request
//! transaction has not read the DB before `getseries` (M3-D5). Karat keeps them in a per-process L1 ([`EpochMap`] of
//! kind [`CacheKind::Meta`], M3-D14): a miss is read through a detached connection ([`karat_db::detached`]), and it is
//! emptied by a meta/`All` invalidation message (harness `PUBLISH All`, restore) and by a bus reconnect. `counter` is
//! not cached: `apply` reads it `FOR UPDATE` in the request transaction as upstream.
//!
//! [`DocumentNamingRuleController`] (`Ported` since M6 S9; ADR 0004 variant D+): `validate` (condition fields and
//! duplicate rules) and `on_update`/`on_trash` (`clear_doctype_map`). Karat drops the L1 rules of all DocTypes, now and
//! again after commit and after rollback through the bus (M5-D11 a). The rest of the transaction that changes a rule
//! reads the list of rules from its own transaction without filling L1 ([`RulesTouched`]), like upstream's
//! `frappe.get_all`. Intended difference (DEV-79): a changed `document_type` also drops the rules of the old DocType,
//! which upstream only loses when the cache is dropped for another reason (`clear_doctype_map` uses only the new
//! `document_type`).

use super::series;
use crate::controller::{ControllerRegistry, DocController, Event};
use crate::custom::{bold, py_str};
use crate::{DocState, num, pyval};
use karat_core::after_commit::{AfterCommit, AfterRollback, Invalidate};
use karat_core::cache::{CacheKind, EpochMap, Invalidation};
use karat_core::dateutil::{ParseEnv, Parsed, TzInfo, data};
use karat_core::{
    BoxFuture, Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, MsgPrint, Value,
};
use serde_json::Value as Json;
use std::cmp::Ordering;
use std::sync::Arc;

/// DocType name.
pub const DOCTYPE: &str = "Document Naming Rule";

/// Events claimed (Document Naming Rule manifest: `on_trash`, `on_update`, `validate`).
pub const EVENTS: &[Event] = &[Event::Validate, Event::OnUpdate, Event::OnTrash];

/// One `Document Naming Rule Condition` (`field`, `condition`, `value`).
#[derive(Debug, Clone, PartialEq)]
pub struct Condition {
    pub field: String,
    pub condition: String,
    pub value: Value,
}

/// The content of `frappe.get_cached_doc("Document Naming Rule", name)` that `apply` uses.
#[derive(Debug, Clone, PartialEq)]
pub struct NamingRule {
    pub name: String,
    pub prefix: Option<String>,
    pub prefix_digits: i64,
    pub conditions: Vec<Condition>,
}

/// Per-site L1 cache (`site.ext`): DocType -> active rules ordered by `priority desc`.
struct RuleCache(EpochMap<Arc<Vec<NamingRule>>>);

impl Default for RuleCache {
    fn default() -> Self {
        Self(EpochMap::new(CacheKind::Meta))
    }
}

/// Set in `ctx.ext` as soon as this request saves or deletes a Document Naming Rule: a rule that is not committed yet
/// is only visible from the request transaction.
#[derive(Debug, Clone, Copy)]
struct RulesTouched;

/// The `DocumentNamingRule` class.
#[derive(Debug, Default)]
pub struct DocumentNamingRuleController;

/// Register Document Naming Rule as `Ported` in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(DocumentNamingRuleController));
}

impl DocController for DocumentNamingRuleController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::Validate => {
                    validate_fields_in_conditions(ctx, st).await?;
                    validate_duplicate(ctx, st).await?;
                }
                Event::OnUpdate | Event::OnTrash => clear_rules(ctx).await,
                other => {
                    return Err(FrappeError::internal(format!(
                        "DocumentNamingRuleController does not claim {}",
                        other.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

/// `conditions` child rows.
fn condition_rows(doc: &Document) -> &[Document] {
    doc.children.get("conditions").map_or(&[], Vec::as_slice)
}

/// `validate_fields_in_conditions`: only when `document_type` changes (a new document always changes it); standard
/// fields (`owner`, `docstatus`, ...) are not in `meta.fields`, so they are rejected as upstream.
async fn validate_fields_in_conditions(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if !st.has_value_changed("document_type") {
        return Ok(());
    }
    let document_type = st.doc.get("document_type");
    let meta = karat_meta::get_meta(ctx, &py_str(document_type)).await?;
    let unknown = condition_rows(&st.doc).iter().find(|c| {
        !crate::custom::text(c.get("field"))
            .is_some_and(|f| meta.fields.iter().any(|df| df.fieldname() == Some(f)))
    });
    match unknown {
        None => Ok(()),
        Some(c) => {
            let msg = format!(
                "{} is not a field of doctype {}",
                bold(c.get("field")),
                bold(document_type)
            );
            Err(ctx.throw(ExcType::ValidationError, msg))
        }
    }
}

/// One element of the set `{(d.field, d.condition, d.value) for d in rows}`.
type ConditionKey = [Value; 3];

fn condition_key<'a>(get: impl Fn(&'a str) -> Option<&'a Value>) -> ConditionKey {
    ["field", "condition", "value"].map(|k| get(k).cloned().unwrap_or(Value::Null))
}

fn same_key(a: &ConditionKey, b: &ConditionKey) -> bool {
    a.iter().zip(b).all(|(x, y)| pyval::py_eq(x, y))
}

/// `a == b` on Python `set`s: order and duplicate rows have no effect.
fn same_conditions(a: &[ConditionKey], b: &[ConditionKey]) -> bool {
    let subset =
        |x: &[ConditionKey], y: &[ConditionKey]| x.iter().all(|k| y.iter().any(|l| same_key(k, l)));
    subset(a, b) && subset(b, a)
}

/// `validate_duplicate`: another active rule for the same DocType and priority with the same set of conditions is
/// rejected. Skipped for an inactive rule and during `frappe.flags.in_fixtures`.
async fn validate_duplicate(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if st.doc.get("disabled").is_some_and(pyval::truthy) || ctx.flags.in_fixtures {
        return Ok(());
    }
    let priority = num::cint(st.doc.get("priority").unwrap_or(&Value::Null));
    let candidates = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabDocument Naming Rule` WHERE `document_type` = ? AND `priority` = ? AND `disabled` = 0 AND `name` != ? ORDER BY `creation` DESC",
        &[
            st.doc.get("document_type").cloned().unwrap_or(Value::Null),
            Value::Int(priority),
            st.doc.get("name").cloned().unwrap_or(Value::Null),
        ],
    )
    .await?;
    let conditions: Vec<ConditionKey> = condition_rows(&st.doc)
        .iter()
        .map(|c| condition_key(|k| c.get(k)))
        .collect();
    for name in candidates.iter().filter_map(|r| r.get("name")) {
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `field`, `condition`, `value` FROM `tabDocument Naming Rule Condition` WHERE `parent` = ? AND `parenttype` = ?",
            &[name.clone(), Value::from(DOCTYPE)],
        )
        .await?;
        let other: Vec<ConditionKey> = rows.iter().map(|r| condition_key(|k| r.get(k))).collect();
        if same_conditions(&other, &conditions) {
            let link =
                karat_core::urls::get_link_to_form(ctx, DOCTYPE, Some(&pyval::cstr(name)), None);
            return Err(ctx.throw_with(
                MsgPrint::new(format!(
                    "Document Naming Rule {link} already has the same priority and conditions"
                ))
                .title("Duplicate Naming Rule")
                .raise(ExcType::ValidationError)
                .indicator("red"),
            ));
        }
    }
    Ok(())
}

/// `clear_doctype_map`: drop the L1 rules (kind `Meta`) in this process now, then in all processes after commit and
/// after rollback.
async fn clear_rules(ctx: &mut Ctx) {
    ctx.site.ext.get_or_default::<RuleCache>().0.clear();
    ctx.ext.insert(RulesTouched);
    let inv = Invalidate::Bus(Invalidation::doctype(CacheKind::Meta, DOCTYPE));
    ctx.db.after_commit(AfterCommit::Invalidate(inv.clone()));
    ctx.db.after_rollback(AfterRollback::Invalidate(inv));
}

/// `log_types` + `DOCTYPES_FOR_DOCTYPE` + `DefaultValue` + `Patch Log` (`IGNORED_DOCTYPES`).
pub fn is_ignored(doctype: &str) -> bool {
    super::LOG_TYPES.contains(&doctype)
        || karat_core::meta::DOCTYPES_FOR_DOCTYPE.contains(&doctype)
        || matches!(doctype, "DefaultValue" | "Patch Log")
}

/// SELECT of the rules: through a detached connection, or through the request transaction when this request has changed
/// a rule.
async fn rule_rows(
    ctx: &mut Ctx,
    own: bool,
    query: &str,
    param: &str,
) -> FrappeResult<Vec<karat_db::Row>> {
    let params = [Value::from(param)];
    if own {
        return Ok(karat_db::sql(&mut ctx.db, query, &params).await?);
    }
    let site = ctx.site.clone();
    Ok(karat_db::detached::sql(&site, &mut ctx.db, query, &params).await?)
}

/// `get_doctype_map("Document Naming Rule", doctype, filters={"document_type": dt, "disabled": 0},
/// order_by="priority desc")` + `get_cached_doc` per rule, through the L1 cache (miss: detached connection).
pub async fn rules_for(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Arc<Vec<NamingRule>>> {
    let holder = ctx.site.ext.get_or_default::<RuleCache>();
    let cache = &holder.0;
    let own = ctx.ext.get::<RulesTouched>().is_some();
    if !own && let Some(rules) = cache.get(&ctx.site.epochs, doctype) {
        return Ok(rules);
    }
    let stamp = ctx.site.epochs.stamp(CacheKind::Meta);
    let rows = rule_rows(
        ctx,
        own,
        "SELECT `name`, `prefix`, `prefix_digits` FROM `tabDocument Naming Rule` WHERE `document_type` = ? AND `disabled` = 0 ORDER BY `priority` DESC",
        doctype,
    )
    .await?;
    let mut rules = Vec::with_capacity(rows.len());
    for r in &rows {
        let name = r.get("name").map(pyval::cstr).unwrap_or_default();
        let conds = rule_rows(
            ctx,
            own,
            "SELECT `field`, `condition`, `value` FROM `tabDocument Naming Rule Condition` WHERE `parent` = ? AND `parenttype` = 'Document Naming Rule' AND `parentfield` = 'conditions' ORDER BY `idx` ASC",
            &name,
        )
        .await?;
        rules.push(NamingRule {
            prefix: match r.get("prefix") {
                None | Some(Value::Null) => None,
                Some(v) => Some(pyval::cstr(v)),
            },
            prefix_digits: num::cint(r.get("prefix_digits").unwrap_or(&Value::Null)),
            conditions: conds
                .iter()
                .map(|c| Condition {
                    field: c.get("field").map(pyval::cstr).unwrap_or_default(),
                    condition: c.get("condition").map(pyval::cstr).unwrap_or_default(),
                    value: c.get("value").cloned().unwrap_or(Value::Null),
                })
                .collect(),
            name,
        });
    }
    let rules = Arc::new(rules);
    if !own {
        cache.insert(&ctx.site.epochs, stamp, doctype.to_owned(), rules.clone());
    }
    Ok(rules)
}

/// `set_naming_from_document_naming_rule(doc)`: the first rule that gives a name wins.
pub async fn set_naming_from_document_naming_rule(
    ctx: &mut Ctx,
    doc: &mut Document,
    meta: &DocMeta,
) -> FrappeResult<()> {
    if is_ignored(&doc.doctype) {
        return Ok(());
    }
    let doctype = doc.doctype.clone();
    let rules = rules_for(ctx, &doctype).await?;
    for rule in rules.iter() {
        apply(ctx, rule, doc, meta).await?;
        if doc.get("name").is_some_and(pyval::truthy) {
            break;
        }
    }
    Ok(())
}

/// `DocumentNamingRule.apply(doc)`.
pub async fn apply(
    ctx: &mut Ctx,
    rule: &NamingRule,
    doc: &mut Document,
    meta: &DocMeta,
) -> FrappeResult<()> {
    if !rule.conditions.is_empty() && !evaluate_conditions(ctx, doc, meta, &rule.conditions).await?
    {
        return Ok(());
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `counter` FROM `tabDocument Naming Rule` WHERE `name` = ? FOR UPDATE",
        &[Value::from(rule.name.as_str())],
    )
    .await?;
    // `... or 0`
    let counter = rows
        .first()
        .and_then(|r| r.get("counter"))
        .map_or(0, num::cint);
    let Some(prefix) = rule.prefix.as_deref() else {
        // `parse_naming_series(None)`: `for e in None`.
        return Err(FrappeError::new(
            ExcType::TypeError,
            "'NoneType' object is not iterable",
        ));
    };
    let parts: Vec<&str> = prefix.split('.').collect();
    let naming_series = series::parse_naming_series(ctx, &parts, Some(doc)).await?;
    let digits = usize::try_from(rule.prefix_digits).unwrap_or(0);
    doc.set(
        "name",
        Value::Str(format!(
            "{naming_series}{}",
            series::format_counter(counter + 1, digits)
        )),
    );
    // `frappe.db.set_value(self.doctype, self.name, "counter", counter + 1)` (update_modified=True).
    let now = crate::defaults::now_str(ctx)?;
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabDocument Naming Rule` SET `counter`=?, `modified`=?, `modified_by`=? WHERE `name`=?",
        &[
            Value::Int(counter + 1),
            Value::Str(now),
            Value::from(ctx.user.as_str()),
            Value::from(rule.name.as_str()),
        ],
    )
    .await?;
    Ok(())
}

/// `default_fields + optional_fields + child_table_fields`.
fn is_standard_field(field: &str) -> bool {
    matches!(
        field,
        "doctype"
            | "name"
            | "owner"
            | "creation"
            | "modified"
            | "modified_by"
            | "docstatus"
            | "idx"
            | "_user_tags"
            | "_assign"
            | "_liked_by"
            | "_seen"
            | "parent"
            | "parentfield"
            | "parenttype"
    )
}

/// `evaluate_filters(doc, [(document_type, field, condition, value), ...])`: `get_filter` looks up the `fieldtype` in
/// the DocType meta (or in a child table that has the field), then `compare(doc.get(field), op, value, fieldtype)`.
async fn evaluate_conditions(
    ctx: &mut Ctx,
    doc: &Document,
    meta: &DocMeta,
    conditions: &[Condition],
) -> FrappeResult<bool> {
    for c in conditions {
        let field = sanitize_column(&c.field)?;
        let field = field.as_str();
        let mut fieldtype = meta.get_field(field).map(|df| df.fieldtype().to_owned());
        if fieldtype.is_none() && !is_standard_field(field) {
            for df in meta.table_fields(true) {
                let Some(child) = df.options().filter(|o| !o.is_empty()) else {
                    continue;
                };
                let child_meta = karat_meta::get_meta(ctx, child).await?;
                if let Some(cdf) = child_meta.get_field(field) {
                    fieldtype = Some(cdf.fieldtype().to_owned());
                    break;
                }
            }
        }
        let left = left_value(doc, meta, field, fieldtype.as_deref())?;
        if !compare_py(left, &c.condition, &c.value, fieldtype.as_deref())? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `cast(fieldtype, doc.get(fieldname))`, the left side of `compare`, with `doc.get` = the parent's `__dict__.get`
/// during naming.
fn left_value(
    doc: &Document,
    meta: &DocMeta,
    field: &str,
    fieldtype: Option<&str>,
) -> FrappeResult<Py> {
    if field == "doctype" {
        return Ok(Py::Str(doc.doctype.clone()));
    }
    if let Some((_, ty)) = INSTANCE_ATTR_TYPES.iter().find(|(k, _)| *k == field) {
        return Ok(Py::Other(ty));
    }
    if let Some(df) = meta
        .get_field(field)
        .filter(|df| karat_core::meta::TABLE_FIELDS.contains(&df.fieldtype()))
    {
        // `doc.get(table)` is always a list (`init_child_tables`), `cast("Table", list)` returns it as is (review
        // finding L1c-31); Karat's child rows are in `Document.children`, not in `fields`.
        return cast(df.fieldtype(), &Value::Json(Json::Array(Vec::new())));
    }
    let v = doc.get(field).cloned().unwrap_or(Value::Null);
    Ok(match fieldtype {
        Some(ft) => cast(ft, &v)?,
        // `__dict__["docstatus"]` has type `DocStatus` (a subclass of `int`, review finding L1c-43).
        None if field == "docstatus" => match raw(&v) {
            Py::Num(x, "int") => Py::Num(x, "DocStatus"),
            other => other,
        },
        None => raw(&v),
    })
}

/// `utils/data.py:get_filter` -> `sanitize_column(fieldname)` (`_sanitize_column`, review finding L1c-41):
/// `sqlparse.format(strip_comments=True, keyword_case="lower")`, drop `#...` (MariaDB), then a name that matches
/// `^.*[,'();\n`].*` (the branch without `ifnull`) is rejected with `frappe.throw("Invalid field name {0}",
/// DataError)`. The full port of sqlparse 0.6.0 is in `karat_core::sqlparse` (golden corpus
/// `karat-core/tests/data/sqlparse_corpus.jsonl`), so upper case names that are keywords (`User` -> `user`), comments,
/// spaces, and non-ASCII follow the oracle.
fn sanitize_column(field: &str) -> FrappeResult<String> {
    karat_core::sqlparse::sanitize_column(field)
}

/// Instance attributes of the parent's `Document.__dict__` during `set_naming_from_document_naming_rule` that are not
/// fields and not text, with their Python type names (checked on 11 Dec 2026 in the oracle console:
/// `frappe.get_doc({...}).insert()` stopped during naming). `doc.get(field)` of a DNR condition on such a key gives
/// that object, so an ordering operator raises a `TypeError` with its type name (review finding L1c-43). `_action`,
/// `_doc_before_save`, and `_original_modified` are already set in `doc.fields` during naming
/// (`lifecycle::name_with_instance_attrs`).
const INSTANCE_ATTR_TYPES: [(&str, &str); 5] = [
    ("flags", "_dict"),
    ("meta", "Meta"),
    ("_table_fieldnames", "dict"),
    ("dont_update_if_missing", "list"),
    ("_non_computed_table_fieldnames", "dict"),
];

/// Python value returned by `cast`, for the comparison.
#[derive(Debug, Clone, PartialEq)]
enum Py {
    None,
    /// A number with its Python type name (`int`, `float`, `bool`) for the `TypeError` message.
    Num(f64, &'static str),
    Str(String),
    Date(time::Date),
    Datetime(time::PrimitiveDateTime),
    /// `datetime.timedelta` (`get_timedelta`, field Time).
    Timedelta(time::Duration),
    /// `datetime.datetime` with a time zone (`get_datetime` of text with an offset).
    Aware(Parsed),
    Other(&'static str),
}

impl Py {
    fn type_name(&self) -> &'static str {
        match self {
            Py::None => "NoneType",
            Py::Num(_, t) => t,
            Py::Str(_) => "str",
            Py::Date(_) => "datetime.date",
            Py::Datetime(_) => "datetime.datetime",
            Py::Timedelta(_) => "datetime.timedelta",
            Py::Aware(_) => "datetime.datetime",
            Py::Other(t) => t,
        }
    }
}

/// Raw value without `cast` (unknown fieldtype).
fn raw(v: &Value) -> Py {
    match v {
        Value::Null | Value::Json(Json::Null) => Py::None,
        Value::Int(i) => Py::Num(*i as f64, "int"),
        Value::Float(f) => Py::Num(*f, "float"),
        Value::Json(Json::Bool(b)) => Py::Num(f64::from(u8::from(*b)), "bool"),
        Value::Json(Json::Number(n)) => Py::Num(
            n.as_f64().unwrap_or(0.0),
            if n.is_f64() { "float" } else { "int" },
        ),
        Value::Str(s) | Value::Json(Json::String(s)) => Py::Str(s.clone()),
        Value::Date(d) => Py::Date(*d),
        Value::Datetime(dt) => Py::Datetime(*dt),
        Value::Time(td) => Py::Timedelta(*td),
        other => Py::Other(pyval::py_type_name(other)),
    }
}

/// `utils/data.py:get_timedelta(time)` (188–218) for `cast("Time", value)` (review finding L6-04): a timedelta is
/// returned as is; a falsy value becomes `"0:0:0"` (`timedelta(0)`); text is parsed by `dateutil.parser.parse` and
/// gives its hours/minutes/ seconds/microseconds, a `ParserError` with hours >= 24 or with `day` goes through
/// `parse_timedelta`, any other error gives None ([`data::get_timedelta`]); a truthy value that is not text makes
/// `parser.parse` raise a `TypeError` that is swallowed by `except Exception` -> `None`.
fn get_timedelta(v: &Value) -> Py {
    match v {
        Value::Time(td) => Py::Timedelta(*td),
        _ if !pyval::truthy(v) => Py::Timedelta(time::Duration::ZERO),
        Value::Str(s) | Value::Json(Json::String(s)) => {
            data::get_timedelta(s, &ParseEnv::process()).map_or(Py::None, Py::Timedelta)
        }
        _ => Py::None,
    }
}

/// `sbool(x)`: string `true`/`1` -> True, `false`/`0` -> False, otherwise unchanged.
fn sbool(v: &Value) -> Value {
    match v {
        Value::Str(s) | Value::Json(Json::String(s)) => match s.to_lowercase().as_str() {
            "true" | "1" => Value::Json(Json::Bool(true)),
            "false" | "0" => Value::Json(Json::Bool(false)),
            _ => v.clone(),
        },
        _ => v.clone(),
    }
}

/// `utils/data.py:cast(fieldtype, value)`.
fn cast(fieldtype: &str, v: &Value) -> FrappeResult<Py> {
    Ok(match fieldtype {
        "Currency" | "Float" | "Percent" => Py::Num(num::flt(v), "float"),
        "Int" | "Check" => Py::Num(num::cint(&sbool(v)) as f64, "int"),
        // `cstr(v)` = `str(v)`: list/dict are rendered with Python `repr`, not JSON (review finding L1c-44).
        "Data" | "Text" | "Small Text" | "Long Text" | "Text Editor" | "Select" | "Link"
        | "Dynamic Link" => match v {
            Value::Json(j @ (Json::Array(_) | Json::Object(_))) => Py::Str(
                karat_core::pyrepr::py_repr(&karat_core::pyrepr::PyArg::from_json(j)),
            ),
            _ => Py::Str(pyval::cstr(v)),
        },
        // `getdate(value)` when truthy (None for `is_invalid_date_string`, malformed text `ValidationError`), otherwise
        // `date(1, 1, 1)`. The `dateutil` environment = the process clock (D-2, [`ParseEnv::process`]).
        "Date" => {
            if pyval::truthy(v) {
                crate::format::getdate(v, &ParseEnv::process())?.map_or(Py::None, Py::Date)
            } else {
                Py::Date(year_one()?.date())
            }
        }
        // `get_datetime(value)` when truthy (malformed text `ParserError`), otherwise `datetime(1, 1, 1)`.
        "Datetime" => {
            if !pyval::truthy(v) {
                Py::Datetime(year_one()?)
            } else if let Value::Time(td) = v {
                Py::Timedelta(*td)
            } else {
                match v {
                    Value::Datetime(dt) => Py::Datetime(*dt),
                    Value::Date(d) => Py::Datetime(d.midnight()),
                    other => match pyval::as_str(other) {
                        None if matches!(other, Value::Json(Json::Array(_))) => {
                            return Err(FrappeError::new(
                                ExcType::TypeError,
                                "'list' object cannot be interpreted as an integer",
                            ));
                        }
                        None => Py::None,
                        Some(s) => match data::get_datetime(s, &ParseEnv::process())? {
                            None => Py::None,
                            Some(p) if !p.tz.is_aware() => Py::Datetime(p.naive),
                            Some(p) => Py::Aware(p),
                        },
                    },
                }
            }
        }
        "Time" => get_timedelta(v),
        // Other fieldtypes: the value as is.
        _ => raw(v),
    })
}

/// `compare(val1, condition, val2, fieldtype)` for the Document Naming Rule condition operators.
#[cfg(test)]
fn compare(
    val1: &Value,
    condition: &str,
    val2: &Value,
    fieldtype: Option<&str>,
) -> FrappeResult<bool> {
    let a = match fieldtype {
        Some(ft) => cast(ft, val1)?,
        None => raw(val1),
    };
    compare_py(a, condition, val2, fieldtype)
}

/// `datetime(1, 1, 1)`.
fn year_one() -> FrappeResult<time::PrimitiveDateTime> {
    time::Date::from_calendar_date(1, time::Month::January, 1)
        .map(|d| d.midnight())
        .map_err(FrappeError::internal)
}

/// Result of CPython's `datetime_richcompare` for two datetimes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DtCmp {
    Ord(Ordering),
    /// Naive vs zoned: `==` False, `!=` True, ordering `TypeError`.
    NaiveAware,
}

/// `datetime_richcompare` (CPython 3.14): the same `tzinfo` object (`tz.UTC`, dateutil's `tzoffset` cached per name and
/// offset) is compared naively without `utcoffset`; otherwise the `utcoffset()` of both sides (an offset beyond 24
/// hours is `ValueError`), equal offsets -> naive comparison, both present -> comparison of UTC instants, one of them
/// None -> naive vs zoned. None when either side is not a datetime.
fn datetime_cmp(a: &Py, b: &Py) -> FrappeResult<Option<DtCmp>> {
    let parts = |p: &Py| match p {
        Py::Datetime(dt) => Some(Parsed {
            naive: *dt,
            tz: TzInfo::Naive,
        }),
        Py::Aware(p) => Some(p.clone()),
        _ => None,
    };
    let (Some(x), Some(y)) = (parts(a), parts(b)) else {
        return Ok(None);
    };
    let same_object = match (&x.tz, &y.tz) {
        (TzInfo::Naive, TzInfo::Naive) | (TzInfo::Utc, TzInfo::Utc) => true,
        (TzInfo::Offset { .. }, TzInfo::Offset { .. }) => x.tz == y.tz,
        _ => false,
    };
    if same_object {
        return Ok(Some(DtCmp::Ord(x.naive.cmp(&y.naive))));
    }
    let (ox, oy) = (x.utcoffset()?, y.utcoffset()?);
    Ok(Some(match (ox, oy) {
        (Some(a), Some(b)) => {
            let instant = |p: &Parsed, off: i64| {
                (p.naive - time::PrimitiveDateTime::MIN).whole_microseconds() - i128::from(off)
            };
            DtCmp::Ord(instant(&x, a).cmp(&instant(&y, b)))
        }
        (None, None) => DtCmp::Ord(x.naive.cmp(&y.naive)),
        _ => DtCmp::NaiveAware,
    }))
}

/// [`compare`] with a left value that is already `cast` (or a non-field `__dict__` object).
fn compare_py(a: Py, condition: &str, val2: &Value, fieldtype: Option<&str>) -> FrappeResult<bool> {
    let b = match fieldtype {
        Some(ft) => cast(ft, val2)?,
        None => raw(val2),
    };
    let dt = datetime_cmp(&a, &b)?;
    let eq = |a: &Py, b: &Py| match (a, b) {
        _ if dt.is_some() => dt == Some(DtCmp::Ord(Ordering::Equal)),
        (Py::Num(x, _), Py::Num(y, _)) => x == y,
        (Py::Date(x), Py::Date(y)) => x == y,
        (Py::Timedelta(x), Py::Timedelta(y)) => x == y,
        (Py::Str(x), Py::Str(y)) => x == y,
        (Py::None, Py::None) => true,
        _ => false,
    };
    let order = |a: &Py, b: &Py, op: &str| -> FrappeResult<Ordering> {
        let o = match (a, b) {
            _ if dt == Some(DtCmp::NaiveAware) => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    "can't compare offset-naive and offset-aware datetimes",
                ));
            }
            _ if dt.is_some() => match dt {
                Some(DtCmp::Ord(o)) => Some(o),
                _ => None,
            },
            (Py::Num(x, _), Py::Num(y, _)) => x.partial_cmp(y),
            (Py::Str(x), Py::Str(y)) => Some(x.cmp(y)),
            (Py::Date(x), Py::Date(y)) => Some(x.cmp(y)),
            (Py::Timedelta(x), Py::Timedelta(y)) => Some(x.cmp(y)),
            _ => None,
        };
        o.ok_or_else(|| {
            FrappeError::new(
                ExcType::TypeError,
                format!(
                    "'{op}' not supported between instances of '{}' and '{}'",
                    a.type_name(),
                    b.type_name()
                ),
            )
        })
    };
    Ok(match condition {
        "=" => eq(&a, &b),
        "!=" => !eq(&a, &b),
        ">" => order(&a, &b, ">")? == Ordering::Greater,
        "<" => order(&a, &b, "<")? == Ordering::Less,
        ">=" => order(&a, &b, ">=")? != Ordering::Less,
        "<=" => order(&a, &b, "<=")? != Ordering::Greater,
        // `condition in operator_map` fails: False.
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]
    use super::*;

    #[test]
    fn select_and_number_conditions() {
        let s = |x: &str| Value::from(x);
        assert!(compare(&s("Rule"), "=", &s("Rule"), Some("Select")).unwrap());
        assert!(!compare(&Value::Null, "=", &s("Rule"), Some("Select")).unwrap());
        assert!(compare(&Value::Null, "!=", &s("Rule"), Some("Select")).unwrap());
        assert!(compare(&Value::Int(5), ">", &s("3"), Some("Int")).unwrap());
        assert!(compare(&s("true"), "=", &s("1"), Some("Check")).unwrap());
        assert!(compare(&s("2.5"), "<=", &s("2.5"), Some("Float")).unwrap());
        assert!(compare(&s("b"), ">", &s("a"), Some("Data")).unwrap());
        assert!(compare(&s("2026-12-08"), ">", &s("2026-01-01"), Some("Date")).unwrap());
        // Without a fieldtype: str vs int is not equal, ordering -> TypeError.
        assert!(!compare(&Value::Int(1), "=", &s("1"), None).unwrap());
        let e = compare(&Value::Int(1), ">", &s("1"), None).unwrap_err();
        assert_eq!(e.exc, ExcType::TypeError);
        assert_eq!(
            e.message,
            "'>' not supported between instances of 'int' and 'str'"
        );
    }

    /// L6-04: `cast("Time", v)` = `get_timedelta(v)` (oracle Python 3.14: `compare("10:00:00", ">", "9:00:00",
    /// "Time")` True, `compare("09:00", "=", "9:00:00", "Time")` True, `compare(None, ">", ...)` False, `compare(5,
    /// "=", ...)` False).
    #[test]
    fn time_timedelta_conditions() {
        let s = |x: &str| Value::from(x);
        assert!(compare(&s("10:00:00"), ">", &s("9:00:00"), Some("Time")).unwrap());
        assert!(compare(&s("09:00"), "=", &s("9:00:00"), Some("Time")).unwrap());
        assert!(!compare(&s("09:00"), "!=", &s("9:00:00"), Some("Time")).unwrap());
        assert!(!compare(&Value::Null, ">", &s("9:00:00"), Some("Time")).unwrap());
        assert!(compare(&s(""), "<", &s("0:00:01"), Some("Time")).unwrap());
        assert!(!compare(&Value::Int(5), "=", &s("9:00:00"), Some("Time")).unwrap());
        assert!(
            compare(
                &Value::Time(time::Duration::hours(10)),
                ">=",
                &s("2026-12-07 10:00"),
                Some("Time")
            )
            .unwrap()
        );
        // `get_timedelta(5)` -> None: ordering None vs timedelta -> TypeError.
        let e = compare(&Value::Int(5), ">", &s("9:00:00"), Some("Time")).unwrap_err();
        assert_eq!(
            (e.exc, e.message.as_str()),
            (
                ExcType::TypeError,
                "'>' not supported between instances of 'NoneType' and 'datetime.timedelta'"
            )
        );
        // Malformed text: `get_timedelta` swallows the `ParserError` -> None, ordering None vs timedelta -> TypeError.
        let e = compare(&s("abc"), ">", &s("9:00:00"), Some("Time")).unwrap_err();
        assert_eq!(
            e.message,
            "'>' not supported between instances of 'NoneType' and 'datetime.timedelta'"
        );
        // Hours >= 24 through `parse_timedelta`.
        assert!(compare(&s("25:00:00"), ">", &s("24:00:00"), Some("Time")).unwrap());
    }

    fn cmp_err(left: Py, op: &str) -> Option<String> {
        compare_py(left, op, &Value::from("a"), None)
            .err()
            .map(|e| e.exception_line())
    }

    /// Review findings L1c-31/L1c-43: `doc.get(table)` = list, `docstatus` = `DocStatus`, `flags`/`meta`/... are
    /// `__dict__` objects (oracle console: `'>' not supported between instances of 'list' and 'str'`, etc.).
    #[test]
    fn conditions_on_table_and_instance_attributes() {
        let metas = crate::child::tests::ref_doc_metas();
        let mut doc = Document::new("KT Ref Doc");
        doc.set("docstatus", Value::Int(0));
        let left = |f: &str, ft: Option<&str>| left_value(&doc, &metas.parent, f, ft).unwrap();
        let items = left("items", Some("Table"));
        for op in [">", "<", ">=", "<="] {
            assert_eq!(
                cmp_err(items.clone(), op),
                Some(format!(
                    "TypeError: '{op}' not supported between instances of 'list' and 'str'"
                ))
            );
        }
        assert!(!compare_py(items.clone(), "=", &Value::from("a"), Some("Table")).unwrap());
        assert!(compare_py(items, "!=", &Value::from("a"), Some("Table")).unwrap());
        for (f, ty) in [
            ("docstatus", "DocStatus"),
            ("flags", "_dict"),
            ("meta", "Meta"),
            ("dont_update_if_missing", "list"),
            ("_table_fieldnames", "dict"),
            ("_non_computed_table_fieldnames", "dict"),
        ] {
            assert_eq!(
                cmp_err(left(f, None), ">"),
                Some(format!(
                    "TypeError: '>' not supported between instances of '{ty}' and 'str'"
                )),
                "{f}"
            );
            assert!(!compare_py(left(f, None), "=", &Value::from("0"), None).unwrap());
        }
        // DocStatus is still an int for numeric comparison.
        assert!(compare_py(left("docstatus", None), "<", &Value::Int(1), None).unwrap());
    }

    /// Review finding L1c-44: `cast("Data", list|dict)` = Python `str()` (repr), not JSON.
    #[test]
    fn cast_text_list_dict_repr() {
        use serde_json::json;
        let list = Value::Json(json!(["a"]));
        assert!(compare(&list, "=", &Value::from("['a']"), Some("Data")).unwrap());
        assert!(!compare(&list, "=", &Value::from("[\"a\"]"), Some("Data")).unwrap());
        let dict = Value::Json(json!({"k": 1}));
        assert!(compare(&dict, "=", &Value::from("{'k': 1}"), Some("Data")).unwrap());
        let mixed = Value::Json(json!([true, null, 1.5]));
        assert!(compare(&mixed, "=", &Value::from("[True, None, 1.5]"), Some("Link")).unwrap());
    }

    /// Review finding L1c-41: `sanitize_column` on condition fields (values from the oracle: the S23 sqlparse corpus
    /// and a probe of `frappe.utils.data._sanitize_column` in the image `karat-oracle:v16.63.1`, 19 Dec 2026).
    #[test]
    fn sanitize_column_condition_field() {
        for (f, want) in [
            ("category", "category"),
            ("Category", "Category"),
            ("Title", "Title"),
            ("User", "user"),
            ("a#b", "a"),
            ("a b", "a b"),
            ("x -- c", "x"),
            ("ifnull(a,b)", "ifnull(a,b)"),
            ("é", "é"),
        ] {
            assert_eq!(sanitize_column(f).ok().as_deref(), Some(want), "{f}");
        }
        for (f, want) in [
            ("a,b", "Invalid field name a,b"),
            ("x(y)", "Invalid field name x(y)"),
            ("a;b", "Invalid field name a;b"),
            ("a'b", "Invalid field name a'b"),
            ("a`b", "Invalid field name a`b"),
            ("a b,c", "Invalid field name a b,c"),
            ("x,y--z", "Invalid field name x,y"),
            ("User ;", "Invalid field name user ;"),
        ] {
            let e = sanitize_column(f).unwrap_err();
            assert_eq!(
                (e.exc, e.message.as_str()),
                (ExcType::DataError, want),
                "{f}"
            );
        }
    }

    #[test]
    fn ignored_doctypes() {
        assert!(is_ignored("Version"));
        assert!(is_ignored("DocField"));
        assert!(is_ignored("Patch Log"));
        assert!(!is_ignored("KT Rule"));
    }

    #[test]
    fn ported_is_registered() {
        let mut reg = ControllerRegistry::default();
        register(&mut reg);
        assert_eq!(reg.ported_events(), vec![(DOCTYPE, EVENTS)]);
        assert!(
            ControllerRegistry::builtin()
                .ported_events()
                .iter()
                .any(|(dt, _)| *dt == DOCTYPE)
        );
    }

    /// Pins the fingerprint of the ported logic (ADR 0004 variant D+ item 2).
    #[test]
    fn upstream_fingerprint_is_pinned() {
        let m = crate::controller::core_manifest().expect("manifest");
        let c = m
            .get(DOCTYPE)
            .expect("Document Naming Rule in the manifest");
        assert_eq!(c.hooks, ["on_trash", "on_update", "validate"]);
        for (key, want) in [
            ("hook:on_trash", "f2df6d73c9b3f81c"),
            ("hook:on_update", "c6e68b4715d57ff6"),
            ("hook:validate", "fac6a6264200188d"),
            ("method:apply", "f84103df592fc729"),
            ("method:clear_doctype_map", "74adecded3e42ab9"),
            ("method:validate_duplicate", "0025b4fec8fcd146"),
            ("method:validate_fields_in_conditions", "80286e97762e4024"),
        ] {
            assert_eq!(
                c.fingerprints.get(key).map(String::as_str),
                Some(want),
                "{key}"
            );
        }
    }

    /// Python `set` equality: order and duplicate rows have no effect, the value type does (`5 != "5"`), and
    /// `None` is not `""`.
    #[test]
    fn condition_set_like_python_set() {
        let k = |f: &str, c: &str, v: Value| [Value::from(f), Value::from(c), v];
        let a = k("status", "=", Value::from("Open"));
        let b = k("qty", ">", Value::from("5"));
        assert!(same_conditions(
            &[a.clone(), b.clone()],
            &[b.clone(), a.clone(), b.clone()]
        ));
        assert!(same_conditions(&[], &[]));
        let one = std::slice::from_ref(&a);
        assert!(!same_conditions(one, &[]));
        assert!(!same_conditions(&[], one));
        assert!(!same_conditions(one, &[a.clone(), b]));
        assert!(!same_conditions(
            &[k("qty", ">", Value::Int(5))],
            &[k("qty", ">", Value::from("5"))]
        ));
        assert!(!same_conditions(
            &[k("status", "=", Value::Null)],
            &[k("status", "=", Value::from(""))]
        ));
        assert!(!same_conditions(
            &[a],
            &[k("status", "!=", Value::from("Open"))]
        ));
    }
}
