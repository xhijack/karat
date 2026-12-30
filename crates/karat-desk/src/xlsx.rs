//! `frappe/utils/xlsxutils.py`: the default styles of `XLSXStyleBuilder` and `make_xlsx`, used by the export of
//! Report view and Query Report. Cells are written row by row; the file writer is [`karat_doc::xlsx`].

use crate::export::{Cell, handle_html};
use indexmap::IndexSet;
use karat_core::{Ctx, FrappeResult, Value, model};
use karat_doc::format::{FormatSettings, NumberFormat};
use karat_doc::xlsx::{Align, CellValue, Format, FormatId, Sheet};
use karat_doc::{defaults, num, pyval};
use std::collections::HashMap;
use time::OffsetDateTime;

/// Number format for Time (`timedelta`).
const ELAPSED: &str = "[h]:mm:ss";

/// One column of `XLSXMetadata.column_map`.
#[derive(Debug, Clone, Default)]
pub(crate) struct Column {
    pub fieldname: String,
    pub fieldtype: String,
    pub options: String,
    /// Excel units; 0 = default width.
    pub width: f64,
}

/// Row positions in the sheet (`XLSXMetadata`).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Rows {
    /// Filter rows, without the empty row after them.
    pub filters: usize,
    /// First row after the column headings.
    pub first: usize,
    pub count: usize,
    pub has_total: bool,
}

impl Rows {
    /// `get_header_index`: 0 when there are no filter rows.
    fn header(&self) -> usize {
        if self.filters == 0 {
            0
        } else {
            self.filters + 1
        }
    }

    /// `get_last_row_index`: 0 when there is no data.
    fn total(&self) -> Option<usize> {
        let last = match self.count {
            0 => 0,
            n => self.first + n - 1,
        };
        self.has_total.then_some(last)
    }
}

/// Currency of one cell according to its column's `options`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Currency {
    Default,
    Code(String),
    /// `Doctype:link field:currency field`: the index of its column and the document name.
    Linked(usize, String),
}

/// The currency of every Currency cell. The row values are read here, so that the database lookups finish before
/// the file is written on another thread.
#[derive(Debug, Default)]
pub(crate) struct Currencies {
    /// Index of the Currency column.
    columns: Vec<usize>,
    distinct: IndexSet<Currency>,
    /// Per row, per Currency column: index into `distinct`.
    cells: Vec<usize>,
}

impl Currencies {
    /// `apply_currency_fieldtype_formats` for rows other than the total row. `value` is the truthy value of one field.
    pub fn find<'r, R: 'r>(
        columns: &[Column],
        rows: impl Iterator<Item = &'r R>,
        value: impl Fn(&R, &str) -> Option<String>,
    ) -> Self {
        let mut out = Self {
            columns: (0..columns.len())
                .filter(|i| columns[*i].fieldtype == "Currency")
                .collect(),
            ..Self::default()
        };
        if out.columns.is_empty() {
            return out;
        }
        for row in rows {
            for i in &out.columns {
                let options = &columns[*i].options;
                let currency = match options.split(':').collect::<Vec<_>>()[..] {
                    [""] => None,
                    [field] => value(row, field).map(Currency::Code),
                    [_, link, _] => value(row, link).map(|name| Currency::Linked(*i, name)),
                    _ => None,
                };
                let (id, _) = out
                    .distinct
                    .insert_full(currency.unwrap_or(Currency::Default));
                out.cells.push(id);
            }
        }
        out
    }

    fn of(&self, row: usize, column: usize) -> Option<usize> {
        let nth = self.columns.iter().position(|c| *c == column)?;
        self.cells.get(row * self.columns.len() + nth).copied()
    }
}

/// `num_format` per fieldtype and per currency.
#[derive(Debug, Default)]
struct NumberFormats {
    float: String,
    percent: String,
    date: String,
    time: String,
    /// In the order of [`Currencies::distinct`].
    currencies: Vec<String>,
}

/// `_build_number_format`.
fn number_format(format: &NumberFormat, precision: i64) -> String {
    let whole = if format.thousands_separator.is_empty() {
        "#0"
    } else {
        "#,##0"
    };
    match usize::try_from(precision) {
        Ok(n) if n > 0 => format!("{whole}.{}", "0".repeat(n)),
        _ => whole.to_owned(),
    }
}

/// `_build_currency_format`.
fn currency_format(number: &str, symbol: &str, on_right: bool) -> String {
    match (symbol, on_right) {
        ("", _) => number.to_owned(),
        (symbol, true) => format!("{number}\" {symbol}\";-{number}\" {symbol}\""),
        (symbol, false) => format!("\"{symbol} \"{number};\"{symbol} \"-{number}"),
    }
}

impl NumberFormats {
    async fn load(
        ctx: &mut Ctx,
        columns: &[Column],
        currencies: &Currencies,
    ) -> FrappeResult<Self> {
        let settings = FormatSettings::load(ctx).await?;
        let format = settings.number_format()?;
        let precision = match defaults::get_default(ctx, "float_precision").await? {
            Some(v) => num::cint(&pyval::from_json(&v)),
            None => 0,
        };
        let float = number_format(
            &format,
            if precision == 0 {
                format.precision
            } else {
                precision
            },
        );
        let amount = number_format(
            &format,
            settings.currency_precision.unwrap_or(format.precision),
        );
        // Global defaults only, unlike `fmt_money`, which also reads user defaults.
        let hide = defaults::get_default(ctx, "hide_currency_symbol").await?;
        let hides_symbol = matches!(
            defaults::as_text(hide.as_ref()).as_deref(),
            Some("1" | "Yes")
        );
        let mut out = Self {
            percent: format!("{float}\"%\" "),
            float,
            date: setting(ctx, "date_format"),
            time: setting(ctx, "time_format"),
            currencies: Vec::with_capacity(currencies.distinct.len()),
        };
        for currency in &currencies.distinct {
            let code = match currency {
                Currency::Default => None,
                Currency::Code(code) => Some(code.clone()),
                Currency::Linked(column, name) => {
                    linked_currency(ctx, &columns[*column].options, name).await?
                }
            };
            let code = code.or_else(|| settings.default_currency.clone());
            let (symbol, on_right) = match code {
                Some(code) if !hides_symbol => symbol(ctx, code).await?,
                _ => (String::new(), false),
            };
            out.currencies
                .push(currency_format(&amount, &symbol, on_right));
        }
        Ok(out)
    }

    /// `apply_default_fieldtype_formats`: the style of a whole column.
    fn of_column(&self, column: &Column) -> Option<Format> {
        let (num_format, align) = match column.fieldtype.as_str() {
            "Float" => (self.float.clone(), None),
            "Percent" => (self.percent.clone(), None),
            "Date" => (self.date.clone(), Some(Align::Right)),
            "Time" => (self.time.clone(), Some(Align::Right)),
            "Datetime" => (format!("{} {}", self.date, self.time), Some(Align::Right)),
            _ => return None,
        };
        Some(Format {
            num_format: Some(num_format),
            align,
            ..Format::default()
        })
    }
}

/// `frappe.get_system_settings(key)`.
fn setting(ctx: &Ctx, key: &str) -> String {
    ctx.system_settings
        .get_str(key)
        .unwrap_or_default()
        .to_owned()
}

/// `options` of the form `doctype:link:field`: the currency in a Link field to Currency; otherwise the default
/// currency is used.
async fn linked_currency(ctx: &mut Ctx, options: &str, name: &str) -> FrappeResult<Option<String>> {
    let mut parts = options.split(':');
    let (doctype, field) = (parts.next(), parts.nth(1));
    let (Some(doctype), Some(field)) = (doctype, field) else {
        return Ok(None);
    };
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    let is_currency = meta
        .get_field(field)
        .is_some_and(|df| df.fieldtype() == "Link" && df.options() == Some("Currency"));
    if !is_currency {
        return Ok(None);
    }
    let sql = format!(
        "SELECT {} FROM {} WHERE `name` = ?",
        karat_db::quote_ident(field),
        karat_db::quote_ident(&format!("tab{doctype}")),
    );
    let rows = karat_db::sql(&mut ctx.db, &sql, &[Value::from(name)]).await?;
    let code = rows.first().and_then(|r| r.get(field)).map(pyval::cstr);
    Ok(code.filter(|c| !c.is_empty()))
}

/// `_get_currency_symbol_info(currency)`; a currency without a symbol is written with its code.
async fn symbol(ctx: &mut Ctx, code: String) -> FrappeResult<(String, bool)> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `symbol`, `symbol_on_right` FROM `tabCurrency` WHERE `name` = ?",
        &[Value::from(code.as_str())],
    )
    .await?;
    let row = rows.first();
    let symbol = row
        .and_then(|r| r.get("symbol"))
        .map(pyval::cstr)
        .filter(|s| !s.is_empty());
    let on_right = row
        .and_then(|r| r.get("symbol_on_right"))
        .is_some_and(pyval::truthy);
    Ok((symbol.unwrap_or(code), on_right))
}

/// Special style of one cell (`cell_styles`), on top of the styles of its column and row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Extra {
    None,
    Header(Align),
    /// Filter name.
    Label,
    Body {
        indent: Option<i64>,
        currency: Option<usize>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct StyleKey {
    column: usize,
    is_bold: bool,
    is_time: bool,
    extra: Extra,
}

/// A sheet that is ready to be written on another thread.
pub(crate) struct Book {
    name: String,
    columns: Vec<Column>,
    rows: Rows,
    currencies: Currencies,
    formats: NumberFormats,
    created: OffsetDateTime,
}

impl Book {
    pub async fn load(
        ctx: &mut Ctx,
        name: String,
        columns: Vec<Column>,
        rows: Rows,
        currencies: Currencies,
    ) -> FrappeResult<Self> {
        Ok(Self {
            formats: NumberFormats::load(ctx, &columns, &currencies).await?,
            created: ctx.clock.now_utc(),
            name,
            columns,
            rows,
            currencies,
        })
    }

    /// `make_xlsx`: `head` is the filter rows and the column headings, `body` is the data rows with their truthy
    /// `indent`.
    pub fn write(
        &self,
        head: Vec<Vec<Cell>>,
        body: impl Iterator<Item = FrappeResult<(Option<i64>, Vec<Cell>)>>,
    ) -> FrappeResult<Vec<u8>> {
        let mut writer = Writer::new(self)?;
        for (row, cells) in head.into_iter().enumerate() {
            writer.row(row, None, cells)?;
        }
        for (n, item) in body.enumerate() {
            let (indent, cells) = item?;
            writer.row(self.rows.first + n, indent, cells)?;
        }
        writer.sheet.finish(self.created)
    }
}

struct Writer<'b> {
    book: &'b Book,
    sheet: Sheet,
    /// Column style, if any.
    columns: Vec<Option<Format>>,
    known: HashMap<StyleKey, FormatId>,
    keeps_html: bool,
}

fn index(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

impl<'b> Writer<'b> {
    fn new(book: &'b Book) -> FrappeResult<Self> {
        let mut sheet = Sheet::new(&sheet_name(&book.name))?;
        for (i, column) in book.columns.iter().enumerate() {
            if column.width != 0.0 {
                sheet.set_column(index(i), Some(column.width), None);
            }
        }
        let columns: Vec<_> = book
            .columns
            .iter()
            .map(|c| book.formats.of_column(c))
            .collect();
        for (i, format) in columns.iter().enumerate() {
            if let Some(format) = format {
                let id = sheet.format(format.clone());
                sheet.set_column(index(i), None, Some(id));
            }
        }
        let bold = sheet.format(Format {
            bold: true,
            ..Format::default()
        });
        let mut bold_rows = vec![book.rows.header()];
        bold_rows.extend(book.rows.total());
        bold_rows.sort_unstable();
        for row in bold_rows {
            sheet.set_row(index(row), bold);
        }
        Ok(Self {
            keeps_html: matches!(book.name.as_str(), "Data Import Template" | "Data Export"),
            book,
            sheet,
            columns,
            known: HashMap::new(),
        })
    }

    fn row(&mut self, row: usize, indent: Option<i64>, cells: Vec<Cell>) -> FrappeResult<()> {
        for (column, cell) in cells.into_iter().enumerate() {
            let cell = match cell {
                Cell::Str(s) if !self.keeps_html => Cell::Str(handle_html(s)?),
                other => other,
            };
            let value = match &cell {
                Cell::None => CellValue::Blank,
                Cell::Int(i) => CellValue::Int(*i),
                Cell::Float(f) => CellValue::Float(*f),
                Cell::Date(d) => CellValue::Date(*d),
                Cell::Datetime(dt) => CellValue::Datetime(*dt),
                Cell::Time(t) => CellValue::Duration(*t),
                Cell::Str(s) => CellValue::Text(s),
            };
            let is_time = matches!(cell, Cell::Time(_));
            let format = self.format(row, column, indent, is_time);
            self.sheet.write(index(row), index(column), value, format)?;
        }
        Ok(())
    }

    /// Format of one cell, or `None` when the row or column style is enough. The order is column, row, then cell; the
    /// last one wins.
    fn format(
        &mut self,
        row: usize,
        column: usize,
        indent: Option<i64>,
        is_time: bool,
    ) -> Option<FormatId> {
        let base = self.columns.get(column).and_then(Option::as_ref);
        let is_bold = row == self.book.rows.header() || Some(row) == self.book.rows.total();
        let extra = self.extra(row, column, indent);
        if !is_time && extra == Extra::None && !(is_bold && base.is_some()) {
            return None;
        }
        let key = StyleKey {
            column,
            is_bold,
            is_time,
            extra,
        };
        if let Some(id) = self.known.get(&key) {
            return Some(*id);
        }
        let mut format = base.cloned().unwrap_or_default();
        format.bold = is_bold;
        match extra {
            Extra::None => {}
            Extra::Header(align) => format.align = Some(align),
            Extra::Label => format.bold = true,
            Extra::Body { indent, currency } => {
                if let Some(indent) = indent {
                    format.align = Some(Align::Left);
                    format.indent = indent.saturating_mul(2);
                }
                if let Some(code) = currency.and_then(|c| self.book.formats.currencies.get(c)) {
                    format.num_format = Some(code.clone());
                }
            }
        }
        if is_time && format.num_format.is_none() {
            format.num_format = Some(ELAPSED.to_owned());
        }
        let id = self.sheet.format(format);
        self.known.insert(key, id);
        Some(id)
    }

    fn extra(&self, row: usize, column: usize, indent: Option<i64>) -> Extra {
        let rows = &self.book.rows;
        if row == rows.header() {
            return match self.book.columns.get(column) {
                Some(c) if is_right_aligned(&c.fieldtype) => Extra::Header(Align::Right),
                Some(_) => Extra::Header(Align::Left),
                None => Extra::None,
            };
        }
        if row < rows.filters && column == 0 {
            return Extra::Label;
        }
        if row < rows.first || Some(row) == rows.total() {
            return Extra::None;
        }
        let indent = indent.filter(|_| column == 0);
        let currency = self.book.currencies.of(row - rows.first, column);
        if indent.is_none() && currency.is_none() {
            Extra::None
        } else {
            Extra::Body { indent, currency }
        }
    }
}

/// `XLSXStyleBuilder.RIGHT_ALIGN_FIELDTYPES`.
fn is_right_aligned(fieldtype: &str) -> bool {
    model::NUMERIC_FIELDTYPES.contains(&fieldtype)
        || model::DATETIME_FIELDS.contains(&fieldtype)
        || fieldtype == "Rating"
}

/// `get_sanitized_sheet_name`.
fn sheet_name(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '[' | ']' | ':' | '*' | '?' | '/' | '\\' => ' ',
            c => c,
        })
        .take(31)
        .collect()
}
