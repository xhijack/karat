//! Naming series (FR-DOC-7, FR-DOC-8): port `model/naming.py` `NamingSeries` (47–138: `__init__`, `validate`,
//! `generate_next_name`), `parse_naming_series` (326–387), `determine_consecutive_week_number` (395–405),
//! `getseries` (408–432), dan `_format_autoname` (600–618).
//!
//! `parse_naming_series` dipecah dua: [`plan`] murni (bagian tanggal, field dokumen, literal, dan posisi counter
//! `#` pertama) dan evaluasi async yang memanggil [`getseries`] untuk counter. Kunci counter adalah nama yang sudah
//! terbentuk sebelum bagian `#` pertama, persis `number_generator(name, digits)` upstream.

use crate::pyval;
use crate::validators::is_py_word;
use karat_core::pystr::py_strip;
use karat_core::{Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;
use time::PrimitiveDateTime;

/// `NAMING_SERIES_PATTERN = re.compile(r"^[\w\- \/.#{}]+$", re.UNICODE)` dengan `re.match`: satu atau lebih karakter
/// kelas, lalu `$` Python yang juga cocok tepat sebelum `\n` terakhir. `\w` Python (pola `str`) = `str.isalnum()`
/// atau `_` ([`crate::validators::is_py_word`], tabel dari oracle), bukan `\w` crate `regex` (Alphabetic + Mark +
/// Pc + Join_Control): Mark (virama, aksen kombinasi) dan Pc selain `_` ditolak, kategori No (`²`) diterima (temuan
/// review L1c-01).
fn naming_series_pattern_match(series: &str) -> bool {
    let body = series.strip_suffix('\n').unwrap_or(series);
    !body.is_empty()
        && body
            .chars()
            .all(|c| is_py_word(c) || matches!(c, '-' | ' ' | '/' | '.' | '#' | '{' | '}'))
}

/// Kelas `[\w | #]` `BRACED_PARAMS_PATTERN` (`\w` Python, spasi, `|`, `#`).
fn braced_param_char(c: char) -> bool {
    is_py_word(c) || matches!(c, ' ' | '|' | '#')
}

/// Kelas exception `model/naming.py:InvalidNamingSeriesError(frappe.ValidationError)`.
pub const INVALID_NAMING_SERIES: ExcType = ExcType::InvalidNamingSeriesError;

/// Atribut `Document.__dict__` yang bukan field dan bukan tipe bagian seri (`flags`, `meta`, list/set
/// internal): ada (bukan literal) tetapi nilainya dibuang. Diperiksa di konsol oracle:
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
    /// `__init__`: tanpa `#`, tambahkan `.#####`.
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

    /// `generate_next_name(doc, ignore_validate=...)`: validasi lalu `parse_naming_series(series.split("."))`.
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
}

/// Satu bagian hasil [`plan`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    /// Teks yang langsung digabung.
    Text(String),
    /// `number_generator(name_sejauh_ini, digits)` untuk bagian `#` pertama.
    Counter(usize),
}

/// Lingkungan [`plan`]: dokumen (boleh tidak ada), `now_datetime()` site, dan kunci hook
/// `naming_series_variables` app terpasang.
#[derive(Debug, Clone, Copy)]
pub struct SeriesEnv<'a> {
    pub doc: Option<&'a Document>,
    pub now: PrimitiveDateTime,
    pub custom_parsers: &'a [String],
}

/// `parse_naming_series` tanpa counter: urutan cabang persis upstream (`#` pertama, hook, `YY`/`MM`/`DD`/`YYYY`/
/// `JJJ`/`WW`/`timestamp`, field dokumen, literal), lalu aturan tipe `NAMING_SERIES_PART_TYPES`.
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
                // `len(e)` Python: jumlah code point.
                pieces.push(Piece::Counter(e.chars().count()));
                series_set = true;
            }
            continue;
        }
        if env.custom_parsers.iter().any(|k| k == e) {
            // STUB S-DOC-12: hook `naming_series_variables` (kode Python app, `frappe.get_attr(method[0])(doc, e)`).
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

/// Gabungkan [`Piece`] dengan generator counter (`number_generator`).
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

/// `doc.get(e, _sentinel) is not _sentinel`: key ada di `Document.__dict__` (field, key klien, key privat,
/// `doctype`, atribut internal, atau list child table).
fn has_attr(doc: &Document, key: &str) -> bool {
    key == "doctype"
        || doc.fields.contains_key(key)
        || doc.children.contains_key(key)
        || DROPPED_ATTRS.contains(&key)
}

/// `part = doc.get(e)` lalu aturan tipe: `str` apa adanya (tanpa strip); `int` (termasuk `bool`), `datetime`,
/// `date`, `time`, `timedelta` -> `cstr(part).strip()`; tipe lain (`float`, `Decimal`, `None`, list, dict) dibuang.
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

/// `determine_consecutive_week_number(datetime)`: minggu ISO (`%V`), `00` untuk Januari dengan minggu ≥ 52 dan
/// `53` untuk Desember dengan minggu ≤ 1.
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

/// Kunci hook `naming_series_variables` dari app terpasang (`frappe.get_hooks("naming_series_variables", {})`).
/// `installed_apps` lewat [`crate::guard::hooks`]: cache L1, miss dibaca koneksi lepas, bukan transaksi request
/// (M3-D5: bacaan konsisten sebelum `getseries` memicu 1020 di bawah `innodb_snapshot_isolation`).
async fn custom_parsers(ctx: &mut Ctx) -> FrappeResult<Vec<String>> {
    let hooks = crate::guard::hooks(ctx).await?;
    Ok(hooks
        .dict("naming_series_variables")
        .map(|d| d.keys().cloned().collect())
        .unwrap_or_default())
}

/// `parse_naming_series(parts, doc=doc)` dengan counter `getseries` (`tabSeries`).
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

/// `"%0<digits>d" % current`: lebar minimum `digits`, nol di depan, tanda minus di depan nol.
pub fn format_counter(current: i64, digits: usize) -> String {
    format!("{current:0digits$}")
}

/// `getseries(key, digits)` cabang MariaDB, di transaksi request tanpa commit/savepoint sendiri. Baris `tabSeries`
/// dikunci `FOR UPDATE` sampai commit request, jadi insert ke kunci yang sama berjalan serial (FR-DOC-8).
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

/// Pecah `autoname_value` menjadi teks dan parameter berkurung (`BRACED_PARAMS_PATTERN.sub`, pola
/// `(\{[\w | #]+\})` dengan `\w` Python, temuan review L1c-01), kiri ke kanan. `{` dan `}` tidak termasuk kelas, jadi
/// pencocokan rakus di posisi `{` cukup memeriksa deret kelas terpanjang yang tidak kosong lalu `}`; bila gagal,
/// pencarian lanjut dari karakter berikutnya (semantik `re.sub`).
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

/// `_format_autoname(autoname, doc)`: setiap `{param}` diurai sendiri dengan `parse_naming_series([param], doc)`,
/// sehingga `{#…}` selalu memakai kunci `tabSeries` `''` (bug upstream yang terlihat dari luar, naming.md 2.6).
pub async fn format_autoname(
    ctx: &mut Ctx,
    autoname: &str,
    doc: &Document,
) -> FrappeResult<String> {
    // `autoname[autoname.find(":") + 1:]`; `find` -1 -> dari awal.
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

    /// naming.md 2.5, contoh [K] di konsol oracle 8 Des 2026.
    #[test]
    fn bagian_seri_seperti_konsol_oracle() {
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
        // `#` kedua dan seterusnya menjadi "".
        assert_eq!(run("RES-.##.-.FOO.-.####", d, now).0, "RES-01-FOO-");
        // float dibuang, bool -> "True", atribut internal dibuang, doctype diganti nilainya.
        assert_eq!(run("R-.price.-.flag.-.##", d, now).0, "R--True-01");
        assert_eq!(
            run("R-.doctype.-.flags.-.meta.-.##", d, now).0,
            "R-KT Series---01"
        );
        // Tanpa dokumen: field menjadi literal.
        assert_eq!(run("RES-.title.-.##", None, now).0, "RES-title-01");
        // `#A` dihitung 2 digit.
        assert_eq!(run("X.#A", d, now).0, "X01");
    }

    #[test]
    fn timestamp_dan_minggu() {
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
        // 1 Jan 2027 adalah minggu ISO 53 tahun 2026 -> "00"; 31 Des 2024 minggu 1 tahun 2025 -> "53".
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
    fn validasi_naming_series() {
        let ok = |s: &str| NamingSeries::new(s).validate().is_ok();
        assert!(ok("KT-.####"));
        assert!(ok("RES")); // `.#####` ditambahkan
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

    /// L1c-01: `\w` Python (oracle: `NAMING_SERIES_PATTERN.match`), bukan `\w` crate regex. Virama Devanagari
    /// (U+094D, Mn), aksen kombinasi (U+0301, Mn), dan `‿` (U+203F, Pc) ditolak; superskrip `²` (No) diterima.
    #[test]
    fn pola_seri_memakai_w_python() {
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
    }

    #[test]
    fn kurung_format() {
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
