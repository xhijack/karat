//! `Document.get_formatted` (`model/document.py`) inside a Jinja render. Minijinja runs synchronously, so all the
//! data that `format_value` reads (currency, meta, `<DocType>:<link>:<field>` values) is loaded into
//! [`SnapshotEnv`] first.

use crate::search::translate::Translator;
use karat_core::busy::Pace;
use karat_core::pystr::py_strip;
use karat_core::{
    BoxFuture, Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, MetaRow, Value,
    wire_struct,
};
use karat_doc::format::{self, CtxEnv, CurrencyRow, FieldCurrency, FormatEnv, FormatSettings};
use karat_doc::{Metas, num, pyval};
use std::collections::HashMap;
use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};
use time::PrimitiveDateTime;

/// `(DocType, name, field)` for `get_cached_value`.
type LinkedKey = (String, String, String);

/// DB data for [`SnapshotEnv`].
pub(super) struct Snapshot {
    settings: FormatSettings,
    /// A key that ignores letter case, like the MariaDB collation of `name`.
    currencies: HashMap<String, CurrencyRow>,
    linked: HashMap<LinkedKey, Value>,
    /// `now_datetime()` when this data was loaded.
    now: PrimitiveDateTime,
}

wire_struct!(Snapshot {
    settings,
    currencies,
    linked,
    now,
});

pub(super) struct SnapshotEnv {
    data: Snapshot,
    metas: Metas,
    field_currency: FieldCurrency,
}

fn currency_key(name: &str) -> String {
    name.trim_end().to_lowercase()
}

/// `(link DocType, Link field, value field)` from the currency `options` `<DocType>:<link>:<field>`.
fn linked_currency(df: &MetaRow) -> Option<(&str, &str, &str)> {
    if !matches!(df.fieldtype(), "Currency" | "Float") {
        return None;
    }
    let mut parts = df.options()?.split(':');
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(d), Some(l), Some(f), None) => Some((d, l, f)),
        _ => None,
    }
}

impl Snapshot {
    /// `docs`: the document, then all of its child rows.
    pub(super) async fn load(
        ctx: &mut Ctx,
        metas: &Metas,
        docs: &[&Document],
    ) -> FrappeResult<Self> {
        let mut wanted: Vec<LinkedKey> = Vec::new();
        for doc in docs {
            let fields = metas.meta_of(&doc.doctype).map(|m| m.fields.as_slice());
            for (doctype, link, field) in fields
                .unwrap_or_default()
                .iter()
                .filter_map(linked_currency)
            {
                // A child row is formatted with its parent document (`get_formatted(fieldname, parent)`).
                let owners = [Some(doc), docs.first()];
                let names = owners.into_iter().flatten().filter_map(|d| d.get(link));
                for name in names.filter(|v| pyval::truthy(v)) {
                    wanted.push((doctype.to_owned(), pyval::cstr(name), field.to_owned()));
                }
            }
        }
        wanted.sort_unstable();
        wanted.dedup();
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `name`, `symbol`, `symbol_on_right`, `fraction_units`, `number_format` FROM `tabCurrency`",
            &[],
        )
        .await?;
        let text = |r: &karat_db::Row, k: &str| {
            r.get(k)
                .and_then(pyval::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        let int = |r: &karat_db::Row, k: &str| r.get(k).map_or(0, num::cint);
        let currencies = rows
            .iter()
            .filter_map(|r| {
                let name = text(r, "name")?;
                let row = CurrencyRow {
                    symbol: text(r, "symbol"),
                    symbol_on_right: int(r, "symbol_on_right") != 0,
                    fraction_units: Some(int(r, "fraction_units")).filter(|n| *n != 0),
                    number_format: text(r, "number_format"),
                    name,
                };
                Some((currency_key(&row.name), row))
            })
            .collect();
        let settings = FormatSettings::load(ctx).await?;
        let mut linked = HashMap::with_capacity(wanted.len());
        let mut env = CtxEnv::new(ctx).await?;
        let mut pace = Pace::default();
        for key in wanted {
            let name = Value::from(key.1.as_str());
            let value = env.cached_value(&key.0, &name, &key.2).await?;
            linked.insert(key, value);
            pace.step().await;
        }
        drop(env);
        Ok(Self {
            settings,
            currencies,
            linked,
            now: ctx.now()?,
        })
    }

    #[cfg(test)]
    pub(super) fn for_test() -> Self {
        let settings = FormatSettings {
            lang: "en".into(),
            number_format: "#,###.##".into(),
            date_format: "yyyy-mm-dd".into(),
            time_format: "HH:mm:ss".into(),
            currency_precision: None,
            float_precision: 3,
            use_number_format_from_currency: false,
            hide_currency_symbol: false,
            default_currency: None,
            rounding_method: None,
            now_utc: PrimitiveDateTime::MIN,
        };
        Self {
            settings,
            currencies: HashMap::new(),
            linked: HashMap::new(),
            now: time::macros::datetime!(2026-02-03 04:05:06),
        }
    }
}

impl SnapshotEnv {
    pub(super) fn new(data: Snapshot, metas: Metas) -> Self {
        Self {
            data,
            metas,
            field_currency: FieldCurrency::default(),
        }
    }

    pub(super) fn now(&self) -> PrimitiveDateTime {
        self.data.now
    }

    pub(super) fn doc_meta(&self, doctype: &str) -> Option<&Arc<DocMeta>> {
        self.metas.meta_of(doctype).ok()
    }
}

fn ready<'a, T: Send + 'a>(v: FrappeResult<T>) -> BoxFuture<'a, FrappeResult<T>> {
    Box::pin(std::future::ready(v))
}

fn not_loaded<T>(what: &str) -> FrappeResult<T> {
    Err(FrappeError::internal(format!(
        "print: {what} is not loaded yet"
    )))
}

impl FormatEnv for SnapshotEnv {
    fn settings(&self) -> &FormatSettings {
        &self.data.settings
    }

    fn field_currency(&mut self) -> &mut FieldCurrency {
        &mut self.field_currency
    }

    fn currency<'a>(
        &'a mut self,
        name: &'a str,
    ) -> BoxFuture<'a, FrappeResult<Option<CurrencyRow>>> {
        ready(Ok(self.data.currencies.get(&currency_key(name)).cloned()))
    }

    fn meta<'a>(&'a mut self, doctype: &'a str) -> BoxFuture<'a, FrappeResult<Arc<DocMeta>>> {
        ready(self.metas.meta_of(doctype).cloned())
    }

    fn cached_value<'a>(
        &'a mut self,
        doctype: &'a str,
        name: &'a Value,
        fieldname: &'a str,
    ) -> BoxFuture<'a, FrappeResult<Value>> {
        let key = (doctype.to_owned(), pyval::cstr(name), fieldname.to_owned());
        ready(match self.data.linked.get(&key) {
            Some(v) => Ok(v.clone()),
            None => not_loaded(&format!("{} {}", key.0, key.1)),
        })
    }

    fn name_and_field<'a>(
        &'a mut self,
        doctype: &'a str,
        _field: &'a str,
        _names: &'a [Value],
    ) -> BoxFuture<'a, FrappeResult<Vec<(Value, Value)>>> {
        ready(not_loaded(doctype))
    }
}

/// The result of a future that never waits ([`SnapshotEnv`] answers everything from memory).
fn now<T>(fut: impl Future<Output = FrappeResult<T>>) -> FrappeResult<T> {
    match pin!(fut).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(v) => v,
        Poll::Pending => Err(FrappeError::internal("print: format_value waits for I/O")),
    }
}

/// `model/meta.py:get_default_df`, then the type guess of `format_value` for an unknown field.
fn default_df(fieldname: &str, value: &Value) -> MetaRow {
    let (fieldtype, options) = match fieldname {
        "creation" | "modified" => ("Datetime", None),
        "idx" | "docstatus" => ("Int", None),
        "owner" | "modified_by" => ("Link", Some("User")),
        "doctype" | "name" | "parent" | "parentfield" | "parenttype" => ("Data", None),
        _ => match value {
            Value::Datetime(_) => ("Datetime", None),
            Value::Date(_) => ("Date", None),
            Value::Time(_) => ("Time", None),
            Value::Int(_) => ("Int", None),
            Value::Float(_) => ("Float", None),
            _ => ("Data", None),
        },
    };
    let mut df = MetaRow::new("DocField", Default::default());
    df.set("fieldname", Value::from(fieldname));
    df.set("fieldtype", Value::from(fieldtype));
    if let Some(o) = options {
        df.set("options", Value::from(o));
    }
    df
}

/// `doc.get_formatted(fieldname, parent, translated=..., absolute_value=...)`.
pub(super) fn get_formatted(
    env: &mut SnapshotEnv,
    tr: &Translator,
    doc: &Document,
    parent: &Document,
    fieldname: &str,
    translated: bool,
    absolute: bool,
) -> FrappeResult<Value> {
    let raw = doc.get(fieldname).cloned().unwrap_or(Value::Null);
    let meta = env.doc_meta(&doc.doctype).cloned();
    let guessed;
    let df = match meta.as_ref().and_then(|m| m.get_field(fieldname)) {
        Some(df) => df,
        None => {
            guessed = default_df(fieldname, &raw);
            &guessed
        }
    };
    let currency = match df.options().and_then(|o| doc.get(o)) {
        Some(c) if df.fieldtype() == "Currency" && pyval::truthy(c) => {
            now(env.currency(&pyval::cstr(c)))?.map(|r| r.name)
        }
        _ => None,
    };
    let value = match raw {
        Value::Str(s) if translated => Value::Str(tr.tr(&s)),
        Value::Int(i) if absolute => Value::Int(i.saturating_abs()),
        Value::Float(f) if absolute => Value::Float(f.abs()),
        other => other,
    };
    match df.fieldtype() {
        "Markdown Editor" => {
            let text = pyval::cstr(&value);
            Ok(Value::Str(karat_core::markdown::markdown(Some(&text))?))
        }
        "Table MultiSelect" => multiselect(env, doc, parent, df).map(Value::Str),
        // `_(value, context=df.parent)`.
        "Select" => Ok(match value {
            Value::Str(s) => {
                Value::Str(translate(tr, &s, df.get_str("parent").unwrap_or_default()))
            }
            Value::Null => Value::from(""),
            other => other,
        }),
        _ => now(format::format_value(
            env,
            &value,
            df,
            Some(parent),
            currency.as_deref(),
        )),
    }
}

/// The Table MultiSelect branch of `format_value`: the first Link field of each row, with the Link titles of
/// `parent`.
fn multiselect(
    env: &mut SnapshotEnv,
    doc: &Document,
    parent: &Document,
    df: &MetaRow,
) -> FrappeResult<String> {
    let meta = now(env.meta(df.options().unwrap_or_default()))?;
    let Some(link) = meta.fields.iter().find(|f| f.fieldtype() == "Link") else {
        // `next()` Python: `StopIteration`.
        return Err(FrappeError::new(ExcType::Exception, ""));
    };
    let fieldname = link.fieldname().unwrap_or_default();
    let titles = parent.get("__link_titles").cloned().unwrap_or(Value::Null);
    let rows = doc.children.get(df.fieldname().unwrap_or_default());
    let mut out = Vec::new();
    for (i, row) in rows.into_iter().flatten().enumerate() {
        let mut titled = Document::new(row.doctype.as_str());
        titled.set("__link_titles", titles.clone());
        let value = row.get(fieldname).cloned().unwrap_or(Value::Null);
        match now(format::format_value(env, &value, link, Some(&titled), None))? {
            Value::Null => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    format!("sequence item {i}: expected str instance, NoneType found"),
                ));
            }
            v => out.push(pyval::cstr(&v)),
        }
    }
    Ok(out.join(", "))
}

/// `_(msg, context=context)`.
pub(super) fn translate(tr: &Translator, msg: &str, context: &str) -> String {
    if !context.is_empty() {
        let key = format!("{}:{context}", py_strip(msg));
        let text = tr.tr(&key);
        if text != key {
            return text;
        }
    }
    tr.tr(msg)
}
