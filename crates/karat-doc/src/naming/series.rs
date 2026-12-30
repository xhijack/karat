//! Naming series (FR-DOC-7, FR-DOC-8): port of `model/naming.py` `NamingSeries` (47–138: `__init__`, `validate`,
//! `generate_next_name`), `parse_naming_series` (326–387), `determine_consecutive_week_number` (395–405),
//! `getseries` (408–432), and `_format_autoname` (600–618).
//!
//! `parse_naming_series` is split in two: a pure [`plan`] (date parts, document fields, literals, and the position of
//! the first `#` counter) and an async evaluation that calls [`getseries`] for the counter. The counter key is the name
//! built so far before the first `#` part, exactly upstream's `number_generator(name, digits)`.

use crate::pyval;
use crate::validators::is_py_word;
use karat_core::pystr::py_strip;
use karat_core::{Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;
use time::PrimitiveDateTime;

/// `NAMING_SERIES_PATTERN = re.compile(r"^[\w\- \/.#{}]+$", re.UNICODE)` with `re.match`: one or more characters of the
/// class, then Python's `$`, which also matches just before a final `\n`. Python `\w` (`str` pattern) = `str.isalnum()`
/// or `_` ([`crate::validators::is_py_word`], a table from the oracle), not the `\w` of the `regex` crate (Alphabetic +
/// Mark + Pc + Join_Control): Mark (virama, combining accents) and Pc other than `_` are rejected, category No (`²`) is
/// accepted (review finding L1c-01).
fn naming_series_pattern_match(series: &str) -> bool {
    let body = series.strip_suffix('\n').unwrap_or(series);
    !body.is_empty()
        && body
            .chars()
            .all(|c| is_py_word(c) || matches!(c, '-' | ' ' | '/' | '.' | '#' | '{' | '}'))
}

/// The class `[\w | #]` of `BRACED_PARAMS_PATTERN` (Python `\w`, space, `|`, `#`).
fn braced_param_char(c: char) -> bool {
    is_py_word(c) || matches!(c, ' ' | '|' | '#')
}

/// The exception class `model/naming.py:InvalidNamingSeriesError(frappe.ValidationError)`.
pub const INVALID_NAMING_SERIES: ExcType = ExcType::InvalidNamingSeriesError;

/// Attributes of `Document.__dict__` that are not fields and not a series part type (`flags`, `meta`, internal
/// lists/sets): present (not a literal) but their value is dropped. Checked in the oracle console:
/// `frappe.get_doc({...}).__dict__.keys()`.
const DROPPED_ATTRS: [&str; 7] = [
    "flags",
    "meta",
    "dont_update_if_missing",
    "_table_fieldnames",
    "_non_computed_table_fieldnames",
    "_weakref",
    "_parent_doc",
];

/// `NamingSeries(series)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamingSeries {
    pub series: String,
}

impl NamingSeries {
    /// `__init__`: without `#`, add `.#####`.
    pub fn new(series: &str) -> Self {
        let mut series = series.to_owned();
        if !series.contains('#') {
            series.push_str(".#####");
        }
        Self { series }
    }

    /// `NamingSeries.validate()`.
    pub fn validate(&self) -> FrappeResult<()> {
        let bold = crate::validate::bold(&self.series);
        if !self.series.contains('.') {
            return Err(FrappeError::throw(
                INVALID_NAMING_SERIES,
                format!("Invalid naming series {bold}: dot (.) missing"),
            ));
        }
        if !naming_series_pattern_match(&self.series) {
            return Err(FrappeError::throw(
                INVALID_NAMING_SERIES,
                format!(
                    "Special Characters except '-', '#', '.', '/', '{{' and '}}' not allowed in naming series {bold}"
                ),
            ));
        }
        if self.series.contains('#') && !self.series.contains(".#") {
            return Err(FrappeError::throw(
                INVALID_NAMING_SERIES,
                format!(
                    "Invalid naming series {bold}: dot (.) missing before the numeric placeholders. Kindly use a format like <b>ABCD.#####</b>."
                ),
            ));
        }
        Ok(())
    }

    /// `generate_next_name(doc, ignore_validate=...)`: validation, then `parse_naming_series(series.split("."))`.
    pub async fn generate_next_name(
        &self,
        ctx: &mut Ctx,
        doc: Option<&Document>,
        ignore_validate: bool,
    ) -> FrappeResult<String> {
        if !ignore_validate {
            self.validate()?;
        }
        let parts: Vec<&str> = self.series.split('.').collect();
        parse_naming_series(ctx, &parts, doc).await
    }

    /// Series parts without using the counter in the DB.
    async fn pieces(&self, ctx: &mut Ctx, doc: Option<&Document>) -> FrappeResult<Vec<Piece>> {
        let parsers = custom_parsers(ctx).await?;
        let env = SeriesEnv {
            doc,
            now: ctx.now()?,
            custom_parsers: &parsers,
        };
        plan(&self.series.split('.').collect::<Vec<_>>(), &env)
    }

    /// `get_prefix(doc=None)`: the `tabSeries` key, i.e. the name built so far before its number.
    pub async fn get_prefix(&self, ctx: &mut Ctx) -> FrappeResult<String> {
        let pieces = self.pieces(ctx, None).await?;
        let mut prefix = None;
        resolve_with(&pieces, |name, digits| {
            prefix = Some(name.to_owned());
            "#".repeat(digits)
        });
        prefix.ok_or_else(|| {
            let message = format!("Invalid Naming Series: {}", self.series);
            FrappeError::throw(ExcType::ValidationError, message)
        })
    }

    /// `get_preview(doc)`: the first three names.
    pub async fn get_preview(
        &self,
        ctx: &mut Ctx,
        doc: Option<&Document>,
    ) -> FrappeResult<Vec<String>> {
        let pieces = self.pieces(ctx, doc).await?;
        Ok((1..4)
            .map(|count| resolve_with(&pieces, |_, digits| format_counter(count, digits)))
            .collect())
    }

    /// `get_current_value()`: its row is locked until commit.
    pub async fn get_current_value(&self, ctx: &mut Ctx) -> FrappeResult<i64> {
        let prefix = self.get_prefix(ctx).await?;
        let sql = "SELECT `current` FROM `tabSeries` WHERE `name` = ? FOR UPDATE";
        let rows = karat_db::sql(&mut ctx.db, sql, &[Value::Str(prefix)]).await?;
        let current = rows.first().and_then(|r| r.get("current"));
        Ok(current.map_or(0, crate::num::cint))
    }

    /// `update_counter(new_count)`.
    pub async fn update_counter(&self, ctx: &mut Ctx, new_count: i64) -> FrappeResult<()> {
        let key = Value::Str(self.get_prefix(ctx).await?);
        let sql = "SELECT `name` FROM `tabSeries` WHERE `name` = ?";
        let found = karat_db::sql(&mut ctx.db, sql, std::slice::from_ref(&key)).await?;
        if found.is_empty() {
            let sql = "INSERT INTO `tabSeries` (`name`, `current`) VALUES (?, 0)";
            karat_db::execute(&mut ctx.db, sql, std::slice::from_ref(&key)).await?;
        }
        let sql = "UPDATE `tabSeries` SET `current` = ? WHERE `name` = ?";
        karat_db::execute(&mut ctx.db, sql, &[Value::Int(new_count), key]).await?;
        Ok(())
    }
}

/// One part of the result of [`plan`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    /// Text that is joined directly.
    Text(String),
    /// `number_generator(name_so_far, digits)` for the first `#` part.
    Counter(usize),
}

/// Environment of [`plan`]: the document (optional), the site's `now_datetime()`, and the keys of the
/// `naming_series_variables` hook of the installed apps.
#[derive(Debug, Clone, Copy)]
pub struct SeriesEnv<'a> {
    pub doc: Option<&'a Document>,
    pub now: PrimitiveDateTime,
    pub custom_parsers: &'a [String],
}

/// `parse_naming_series` without the counter: the branch order is exactly upstream's (first `#`, hook,
/// `YY`/`MM`/`DD`/`YYYY`/ `JJJ`/`WW`/`timestamp`, document field, literal), then the type rules of
/// `NAMING_SERIES_PART_TYPES`.
pub fn plan(parts: &[&str], env: &SeriesEnv<'_>) -> FrappeResult<Vec<Piece>> {
    let mut pieces = Vec::new();
    let mut series_set = false;
    let today = env.now;
    for &e in parts {
        if e.is_empty() {
            continue;
        }
        if e.starts_with('#') {
            if !series_set {
                // Python `len(e)`: the number of code points.
                pieces.push(Piece::Counter(e.chars().count()));
                series_set = true;
            }
            continue;
        }
        if env.custom_parsers.iter().any(|k| k == e) {
            // STUB S-DOC-12: the `naming_series_variables` hook (Python code of an app,
            // `frappe.get_attr(method[0])(doc, e)`).
            return Err(FrappeError::not_implemented(format!(
                "naming_series_variables {e}"
            )));
        }
        let part = match e {
            "YY" => Some(format!("{:02}", today.year().rem_euclid(100))),
            "MM" => Some(format!("{:02}", u8::from(today.month()))),
            "DD" => Some(format!("{:02}", today.day())),
            "YYYY" => Some(format!("{:04}", today.year())),
            "JJJ" => Some(format!("{:03}", today.ordinal())),
            "WW" => Some(determine_consecutive_week_number(today)),
            "timestamp" => Some(karat_core::value::py_str_datetime(&today)),
            _ => match env.doc {
                Some(doc) if e.starts_with('{') || has_attr(doc, e) => {
                    let key = e.replace(['{', '}'], "");
                    part_value(doc, &key)
                }
                _ => Some(e.to_owned()),
            },
        };
        if let Some(text) = part {
            pieces.push(Piece::Text(text));
        }
    }
    Ok(pieces)
}

/// Joins the [`Piece`]s with the counter generator (`number_generator`).
pub fn resolve_with(pieces: &[Piece], mut generator: impl FnMut(&str, usize) -> String) -> String {
    let mut name = String::new();
    for p in pieces {
        match p {
            Piece::Text(t) => name.push_str(t),
            Piece::Counter(digits) => {
                let part = generator(&name, *digits);
                name.push_str(&part);
            }
        }
    }
    name
}

/// `doc.get(e, _sentinel) is not _sentinel`: the key is in `Document.__dict__` (field, client key, private key,
/// `doctype`, internal attribute, or child table list).
fn has_attr(doc: &Document, key: &str) -> bool {
    key == "doctype"
        || doc.fields.contains_key(key)
        || doc.children.contains_key(key)
        || DROPPED_ATTRS.contains(&key)
}

/// `part = doc.get(e)`, then the type rules: `str` as is (no strip); `int` (including `bool`), `datetime`, `date`,
/// `time`, `timedelta` -> `cstr(part).strip()`; other types (`float`, `Decimal`, `None`, list, dict) are dropped.
fn part_value(doc: &Document, key: &str) -> Option<String> {
    if key == "doctype" {
        return Some(doc.doctype.clone());
    }
    let v = doc.fields.get(key)?;
    match v {
        Value::Str(s) | Value::Json(Json::String(s)) => Some(s.clone()),
        Value::Int(_) | Value::Date(_) | Value::Datetime(_) | Value::Time(_) => {
            Some(py_strip(&pyval::cstr(v)).to_owned())
        }
        Value::Json(Json::Bool(_)) => Some(pyval::cstr(v)),
        Value::Json(Json::Number(n)) if n.is_i64() || n.is_u64() => Some(n.to_string()),
        _ => None,
    }
}

/// `determine_consecutive_week_number(datetime)`: the ISO week (`%V`), `00` for January with week ≥ 52 and
/// `53` for December with week ≤ 1.
pub fn determine_consecutive_week_number(dt: PrimitiveDateTime) -> String {
    let w = dt.iso_week();
    let m = u8::from(dt.month());
    if m == 1 && w >= 52 {
        "00".to_owned()
    } else if m == 12 && w <= 1 {
        "53".to_owned()
    } else {
        format!("{w:02}")
    }
}

/// Keys of the `naming_series_variables` hook of the installed apps
/// (`frappe.get_hooks("naming_series_variables", {})`). `installed_apps` goes through [`crate::guard::hooks`]: L1
/// cache, a miss is read with a detached connection, not the request transaction (M3-D5: a consistent read before
/// `getseries` causes 1020 under `innodb_snapshot_isolation`).
async fn custom_parsers(ctx: &mut Ctx) -> FrappeResult<Vec<String>> {
    let hooks = crate::guard::hooks(ctx).await?;
    Ok(hooks
        .dict("naming_series_variables")
        .map(|d| d.keys().cloned().collect())
        .unwrap_or_default())
}

/// `parse_naming_series(parts, doc=doc)` with the `getseries` counter (`tabSeries`).
pub async fn parse_naming_series(
    ctx: &mut Ctx,
    parts: &[&str],
    doc: Option<&Document>,
) -> FrappeResult<String> {
    let parsers = custom_parsers(ctx).await?;
    let now = ctx.now()?;
    let pieces = plan(
        parts,
        &SeriesEnv {
            doc,
            now,
            custom_parsers: &parsers,
        },
    )?;
    let mut name = String::new();
    for p in pieces {
        match p {
            Piece::Text(t) => name.push_str(&t),
            Piece::Counter(digits) => {
                let part = getseries(ctx, &name, digits).await?;
                name.push_str(&part);
            }
        }
    }
    Ok(name)
}

/// The largest width of [`format_counter`]. `prefix_digits` of Document Naming Rule is a free Int; upstream builds a
/// name that wide, and the INSERT is then rejected by the `name` varchar(140) column. A name as wide as this limit is
/// rejected in the same way.
const MAX_COUNTER_WIDTH: usize = 65_536;

/// `"%0<digits>d" % current`: minimum width `digits`, leading zeros, a minus sign before the zeros. Does not use the
/// width of `format!`, which panics above `u16::MAX`.
pub fn format_counter(current: i64, digits: usize) -> String {
    let sign = if current < 0 { "-" } else { "" };
    let number = current.unsigned_abs().to_string();
    let zeros = digits
        .min(MAX_COUNTER_WIDTH)
        .saturating_sub(sign.len() + number.len());
    format!("{sign}{}{number}", "0".repeat(zeros))
}

/// `getseries(key, digits)`, MariaDB branch, in the request transaction without its own commit/savepoint. The
/// `tabSeries` row is locked `FOR UPDATE` until the request commits, so inserts on the same key run serially
/// (FR-DOC-8).
pub async fn getseries(ctx: &mut Ctx, key: &str, digits: usize) -> FrappeResult<String> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `current` FROM `tabSeries` WHERE `name`=? FOR UPDATE",
        &[Value::from(key)],
    )
    .await?;
    let current = rows
        .first()
        .and_then(|r| r.get("current"))
        .filter(|v| !v.is_null())
        .cloned();
    let current = match current {
        Some(v) => {
            karat_db::execute(
                &mut ctx.db,
                "UPDATE `tabSeries` SET `current` = `current` + 1 WHERE `name`=?",
                &[Value::from(key)],
            )
            .await?;
            crate::num::cint(&v) + 1
        }
        None => {
            karat_db::execute(
                &mut ctx.db,
                "INSERT INTO `tabSeries` (`name`, `current`) VALUES (?, 1)",
                &[Value::from(key)],
            )
            .await?;
            1
        }
    };
    Ok(format_counter(current, digits))
}

/// Splits `autoname_value` into text and braced parameters (`BRACED_PARAMS_PATTERN.sub`, pattern `(\{[\w | #]+\})` with
/// Python `\w`, review finding L1c-01), left to right. `{` and `}` are not in the class, so greedy matching at a `{`
/// position only has to check the longest non-empty run of the class followed by `}`; when that fails, the search
/// continues from the next character (`re.sub` semantics).
pub fn split_braced(value: &str) -> Vec<(bool, &str)> {
    let mut out = Vec::new();
    let mut last = 0;
    let mut i = 0;
    while let Some(off) = value[i..].find('{') {
        let start = i + off;
        let after = start + 1;
        let run = value[after..]
            .char_indices()
            .find(|(_, c)| !braced_param_char(*c))
            .map_or(value.len(), |(k, _)| after + k);
        if run > after && value[run..].starts_with('}') {
            if start > last {
                out.push((false, &value[last..start]));
            }
            out.push((true, &value[start..=run]));
            last = run + 1;
            i = last;
        } else {
            i = after;
        }
    }
    if last < value.len() {
        out.push((false, &value[last..]));
    }
    out
}

/// `_format_autoname(autoname, doc)`: every `{param}` is parsed on its own with `parse_naming_series([param], doc)`,
/// so `{#…}` always uses the `tabSeries` key `''` (an upstream bug visible from outside, naming.md 2.6).
pub async fn format_autoname(
    ctx: &mut Ctx,
    autoname: &str,
    doc: &Document,
) -> FrappeResult<String> {
    // `autoname[autoname.find(":") + 1:]`; `find` -1 -> from the start.
    let value = autoname.find(':').map_or(autoname, |i| &autoname[i + 1..]);
    let mut name = String::new();
    for (braced, text) in split_braced(value) {
        if braced {
            let param = &text[1..text.len() - 1];
            let part = parse_naming_series(ctx, &[param], Some(doc)).await?;
            name.push_str(&part);
        } else {
            name.push_str(text);
        }
    }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    fn env<'a>(doc: Option<&'a Document>, now: PrimitiveDateTime) -> SeriesEnv<'a> {
        SeriesEnv {
            doc,
            now,
            custom_parsers: &[],
        }
    }

    fn run(series: &str, doc: Option<&Document>, now: PrimitiveDateTime) -> (String, Vec<String>) {
        let parts: Vec<&str> = series.split('.').collect();
        let pieces = plan(&parts, &env(doc, now)).unwrap();
        let mut keys = Vec::new();
        let name = resolve_with(&pieces, |key, digits| {
            keys.push(key.to_owned());
            format_counter(1, digits)
        });
        (name, keys)
    }

    fn kt_series_doc() -> Document {
        let mut d = Document::new("KT Series");
        d.set("name", Value::Null);
        d.set("title", Value::from("research-T"));
        d.set("naming_series", Value::from("KT-.####"));
        d.set("idx", Value::Int(0));
        d.set("docstatus", Value::Int(0));
        d.set("posting", Value::Date(time::macros::date!(2025 - 03 - 04)));
        d.set("price", Value::Float(1.5));
        d.set("flag", Value::Json(Json::Bool(true)));
        d
    }

    /// naming.md 2.5, example [K] in the oracle console, 8 Dec 2026.
    #[test]
    fn series_parts_like_oracle_console() {
        let now = datetime!(2026-12-08 09:05:49.520371);
        let doc = kt_series_doc();
        let d = Some(&doc);
        assert_eq!(
            run("RES-.YY.-.MM.-.DD.-.####", d, now),
            ("RES-26-12-08-0001".into(), vec!["RES-26-12-08-".into()])
        );
        assert_eq!(
            run("RES-.YYYY.-.JJJ.-.WW.-.##", d, now).0,
            "RES-2026-342-50-01"
        );
        assert_eq!(run("RES-.title.-.###", d, now).0, "RES-research-T-001");
        assert_eq!(run("RES-.{title}.-.###", d, now).0, "RES-research-T-001");
        assert_eq!(
            run("RES-.{naming_series}.-.##", d, now),
            ("RES-KT-.####-01".into(), vec!["RES-KT-.####-".into()])
        );
        assert_eq!(
            run("RES-.unknownfield.-.##", d, now).0,
            "RES-unknownfield-01"
        );
        assert_eq!(run("RES-.{unknownbrace}.-.##", d, now).0, "RES--01");
        assert_eq!(run("RES-.posting.-.##", d, now).0, "RES-2025-03-04-01");
        assert_eq!(run("RES-.idx.-.##", d, now).0, "RES-0-01");
        assert_eq!(run("RES-.docstatus.-.##", d, now).0, "RES-0-01");
        assert_eq!(run("RES.#.#", d, now), ("RES1".into(), vec!["RES".into()]));
        assert_eq!(run(".####", d, now), ("0001".into(), vec![String::new()]));
        // The second and later `#` become "".
        assert_eq!(run("RES-.##.-.FOO.-.####", d, now).0, "RES-01-FOO-");
        // float is dropped, bool -> "True", internal attributes are dropped, doctype is replaced by its value.
        assert_eq!(run("R-.price.-.flag.-.##", d, now).0, "R--True-01");
        assert_eq!(
            run("R-.doctype.-.flags.-.meta.-.##", d, now).0,
            "R-KT Series---01"
        );
        // Without a document: a field becomes a literal.
        assert_eq!(run("RES-.title.-.##", None, now).0, "RES-title-01");
        // `#A` counts as 2 digits.
        assert_eq!(run("X.#A", d, now).0, "X01");
    }

    #[test]
    fn timestamp_and_week() {
        let doc = kt_series_doc();
        assert_eq!(
            run(
                "T-.timestamp.-.#",
                Some(&doc),
                datetime!(2026-12-08 09:05:49.520371)
            )
            .0,
            "T-2026-12-08 09:05:49.520371-1"
        );
        assert_eq!(
            run(
                "T-.timestamp.-.#",
                Some(&doc),
                datetime!(2026-12-08 09:05:49)
            )
            .0,
            "T-2026-12-08 09:05:49-1"
        );
        // 1 Jan 2027 is ISO week 53 of 2026 -> "00"; 31 Dec 2024 is week 1 of 2025 -> "53".
        assert_eq!(
            determine_consecutive_week_number(datetime!(2027-01-01 00:00)),
            "00"
        );
        assert_eq!(
            determine_consecutive_week_number(datetime!(2024-12-31 00:00)),
            "53"
        );
        assert_eq!(
            determine_consecutive_week_number(datetime!(2026-03-02 00:00)),
            "10"
        );
    }

    #[test]
    fn hook_naming_series_variables_d4() {
        let parsers = vec!["FY".to_owned()];
        let e = plan(
            &["X-", "FY", "##"],
            &SeriesEnv {
                doc: None,
                now: datetime!(2026-12-08 00:00),
                custom_parsers: &parsers,
            },
        )
        .unwrap_err();
        assert_eq!(e.exc, ExcType::NotImplementedError);
    }

    #[test]
    fn naming_series_validation() {
        let ok = |s: &str| NamingSeries::new(s).validate().is_ok();
        assert!(ok("KT-.####"));
        assert!(ok("RES")); // `.#####` is added
        assert!(ok("A/B .{x}.####"));
        assert!(ok("ÄÖ-.###"));
        assert!(ok("RES-.###\n"));
        let msg = |s: &str| NamingSeries::new(s).validate().unwrap_err().message;
        let err = NamingSeries::new("RES$").validate().unwrap_err();
        assert_eq!(err.exc, ExcType::InvalidNamingSeriesError);
        assert_eq!(err.http_status_code(), 417);
        assert_eq!(
            msg("ABC#"),
            "Invalid naming series <strong>ABC#</strong>: dot (.) missing"
        );
        assert_eq!(
            msg("RES$"),
            "Special Characters except '-', '#', '.', '/', '{' and '}' not allowed in naming series <strong>RES$.#####</strong>"
        );
        assert_eq!(
            msg("A.B#"),
            "Invalid naming series <strong>A.B#</strong>: dot (.) missing before the numeric placeholders. Kindly use a format like <b>ABCD.#####</b>."
        );
        assert!(!ok("RES-.###\n\n"));
        assert_eq!(
            NamingSeries::new("KT-SER-.YYYY.-").series,
            "KT-SER-.YYYY.-.#####"
        );
    }

    /// L1c-01: Python `\w` (oracle: `NAMING_SERIES_PATTERN.match`), not the `\w` of the regex crate. The Devanagari
    /// virama (U+094D, Mn), a combining accent (U+0301, Mn), and `‿` (U+203F, Pc) are rejected; the superscript `²`
    /// (No) is accepted.
    #[test]
    fn series_pattern_uses_python_w() {
        let ok = |s: &str| NamingSeries::new(s).validate().is_ok();
        assert!(!ok("पत्र-"));
        assert!(!ok("e\u{301}-"));
        assert!(!ok("A\u{203f}B-"));
        assert!(ok("KT\u{b2}-"));
        assert!(ok("KT_x-"));
        assert!(!ok("\n"));
        assert_eq!(
            split_braced("X-{a\u{b2}}-{e\u{301}}"),
            vec![(false, "X-"), (true, "{a\u{b2}}"), (false, "-{e\u{301}}")]
        );
        assert_eq!(
            split_braced("{{x}}{}{ |#}"),
            vec![(false, "{"), (true, "{x}"), (false, "}{}"), (true, "{ |#}")]
        );
    }

    #[test]
    fn counter_format_python() {
        assert_eq!(format_counter(3, 5), "00003");
        assert_eq!(format_counter(123_456, 3), "123456");
        assert_eq!(format_counter(-1, 4), "-001");
        assert_eq!(format_counter(7, 0), "7");
        assert_eq!(format_counter(i64::MIN, 3), i64::MIN.to_string());
        // A width above `u16::MAX` does not panic; the limit is still far above the `name` column.
        for (digits, full_length) in [
            (65_535, 65_535),
            (65_536, 65_536),
            (70_000, 65_536),
            (usize::MAX, 65_536),
        ] {
            let name = format_counter(-7, digits);
            assert_eq!(name.len(), full_length, "{digits}");
            assert!(
                name.starts_with("-000") && name.ends_with("007"),
                "{digits}"
            );
        }
    }

    #[test]
    fn format_braces() {
        assert_eq!(
            split_braced("KTF-{YYYY}-{category}-{code}"),
            vec![
                (false, "KTF-"),
                (true, "{YYYY}"),
                (false, "-"),
                (true, "{category}"),
                (false, "-"),
                (true, "{code}")
            ]
        );
        assert_eq!(
            split_braced("RES-{#}-{##}{ti tle}{a-b}"),
            vec![
                (false, "RES-"),
                (true, "{#}"),
                (false, "-"),
                (true, "{##}"),
                (true, "{ti tle}"),
                (false, "{a-b}")
            ]
        );
    }
}
