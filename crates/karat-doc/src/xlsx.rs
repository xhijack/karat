//! Single-sheet XLSX writer: xlsxwriter 3.2.9 in `constant_memory` mode (`worksheet.py`, `styles.py`, `url.py`,
//! `workbook.py`, `theme.py`), limited to what `frappe/utils/xlsxutils.py:make_xlsx` uses.
//!
//! The XML is the same as that of xlsxwriter, including the order of the format indexes. Rows are written in order and
//! compressed at once, because `<dimension>` and `<cols>` in front of them are only known after the last row.

use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use indexmap::IndexSet;
use karat_core::pystr::is_py_space;
use karat_core::{ExcType, FrappeError, FrappeResult};
use regex::Regex;
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::io::{Cursor, Write};
use std::sync::LazyLock;
use time::macros::{date, datetime, format_description};
use time::{Date, Duration, OffsetDateTime, PrimitiveDateTime, UtcOffset};

const MAX_ROWS: u32 = 1_048_576;
const MAX_COLUMNS: u32 = 16_384;
/// Characters in one cell.
const MAX_TEXT: usize = 32_767;
/// Characters in an address, and in the part after `#`.
const MAX_LINK: usize = 2_079;
const MAX_LINKS: usize = 65_530;

const DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const THEME: &str = include_str!("xlsx_theme.xml");
const CONTENT_TYPES: &str = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#;
const ROOT_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties" Target="docProps/app.xml"/></Relationships>"#;
const WORKBOOK_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/theme1.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Align {
    Left,
    Right,
}

/// The `Workbook.add_format` properties that `XLSXStyleBuilder` uses.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Format {
    pub bold: bool,
    pub align: Option<Align>,
    pub indent: i64,
    pub num_format: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Style {
    /// `default_url_format`.
    Link,
    Plain(Format),
}

/// A registered format ([`Sheet::format`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormatId(usize);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CellValue<'a> {
    /// Only written when it has a format.
    Blank,
    Int(i64),
    Float(f64),
    Text(&'a str),
    Date(Date),
    Datetime(PrimitiveDateTime),
    /// `timedelta`.
    Duration(Duration),
}

/// Formats in order of first use, which determines their index in `styles.xml`.
#[derive(Debug, Default)]
struct Styles {
    known: Vec<(Style, Option<usize>)>,
    ids: HashMap<Style, usize>,
    used: Vec<usize>,
}

impl Styles {
    fn add(&mut self, style: Style) -> FormatId {
        if let Some(id) = self.ids.get(&style) {
            return FormatId(*id);
        }
        let id = self.known.len();
        self.ids.insert(style.clone(), id);
        self.known.push((style, None));
        FormatId(id)
    }

    /// `cellXfs` index; 0 is used by the default format.
    fn index(&mut self, FormatId(id): FormatId) -> usize {
        let Some((_, index)) = self.known.get_mut(id) else {
            return 0;
        };
        *index.get_or_insert_with(|| {
            self.used.push(id);
            self.used.len()
        })
    }

    /// `Styles._assemble_xml_file`.
    fn xml(&self) -> String {
        let used: Vec<&Style> = self.used.iter().map(|id| &self.known[*id].0).collect();
        let mut num_formats: IndexSet<&str> = IndexSet::new();
        // Font kinds in order of use; the first is always the default font.
        let mut fonts = IndexSet::from([(false, false)]);
        let mut cells = String::new();
        for style in &used {
            let font = match style {
                Style::Link => (false, true),
                Style::Plain(f) => (f.bold, false),
            };
            let (font_id, _) = fonts.insert_full(font);
            let Style::Plain(format) = style else {
                let _ = write!(
                    cells,
                    r#"<xf numFmtId="0" fontId="{font_id}" fillId="0" borderId="0" xfId="1" applyAlignment="1" applyProtection="1"/>"#
                );
                continue;
            };
            let num_id = match format.num_format.as_deref() {
                None | Some("General") => 0,
                Some("0") => 1,
                Some(code) => 164 + num_formats.insert_full(code).0,
            };
            let _ = write!(
                cells,
                r#"<xf numFmtId="{num_id}" fontId="{font_id}" fillId="0" borderId="0" xfId="0""#
            );
            if num_id > 0 {
                cells.push_str(r#" applyNumberFormat="1""#);
            }
            if font_id > 0 {
                cells.push_str(r#" applyFont="1""#);
            }
            let align = match format.align {
                Some(Align::Left) => Some("left"),
                Some(Align::Right) => Some("right"),
                None if format.indent != 0 => Some("left"),
                None => None,
            };
            match align {
                None => cells.push_str("/>"),
                Some(align) => {
                    let _ = write!(
                        cells,
                        r#" applyAlignment="1"><alignment horizontal="{align}""#
                    );
                    if format.indent != 0 {
                        let _ = write!(cells, r#" indent="{}""#, format.indent);
                    }
                    cells.push_str("/></xf>");
                }
            }
        }

        let mut out = format!(
            r#"{DECLARATION}<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">"#
        );
        if !num_formats.is_empty() {
            let _ = write!(out, r#"<numFmts count="{}">"#, num_formats.len());
            for (i, code) in num_formats.iter().enumerate() {
                let _ = write!(
                    out,
                    r#"<numFmt numFmtId="{}" formatCode="{}"/>"#,
                    164 + i,
                    attribute(code)
                );
            }
            out.push_str("</numFmts>");
        }
        let _ = write!(out, r#"<fonts count="{}">"#, fonts.len());
        for (bold, link) in &fonts {
            out.push_str("<font>");
            if *bold {
                out.push_str("<b/>");
            }
            out.push_str(if *link {
                r#"<u/><sz val="11"/><color theme="10"/><name val="Calibri"/><family val="2"/>"#
            } else {
                r#"<sz val="11"/><color theme="1"/><name val="Calibri"/><family val="2"/><scheme val="minor"/>"#
            });
            out.push_str("</font>");
        }
        out.push_str(r#"</fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>"#);
        let default = r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>"#;
        let link_font = fonts.iter().position(|(_, link)| *link);
        match link_font {
            None => {
                let _ = write!(out, r#"<cellStyleXfs count="1">{default}</cellStyleXfs>"#);
            }
            Some(font) => {
                let _ = write!(
                    out,
                    r#"<cellStyleXfs count="2">{default}<xf numFmtId="0" fontId="{font}" fillId="0" borderId="0" applyNumberFormat="0" applyFill="0" applyBorder="0" applyAlignment="0" applyProtection="0"><alignment vertical="top"/><protection locked="0"/></xf></cellStyleXfs>"#
                );
            }
        }
        let _ = write!(
            out,
            r#"<cellXfs count="{}"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>{cells}</cellXfs>"#,
            used.len() + 1
        );
        out.push_str(match link_font {
            None => r#"<cellStyles count="1">"#,
            Some(_) => {
                r#"<cellStyles count="2"><cellStyle name="Hyperlink" xfId="1" builtinId="8"/>"#
            }
        });
        out.push_str(r#"<cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles><dxfs count="0"/><tableStyles count="0" defaultTableStyle="TableStyleMedium9" defaultPivotStyle="PivotStyleLight16"/></styleSheet>"#);
        out
    }
}

/// The smallest and largest row and column in use.
#[derive(Debug, Default)]
struct Extent {
    rows: Option<(u32, u32)>,
    columns: Option<(u32, u32)>,
}

fn widen(range: &mut Option<(u32, u32)>, at: u32) {
    let (min, max) = range.unwrap_or((at, at));
    *range = Some((min.min(at), max.max(at)));
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct ColumnInfo {
    width: Option<f64>,
    format: Option<FormatId>,
}

/// A sheet written row by row, from top to bottom and left to right.
#[derive(Debug)]
pub struct Sheet {
    name: String,
    styles: Styles,
    columns: BTreeMap<u32, ColumnInfo>,
    row_formats: HashMap<u32, FormatId>,
    extent: Extent,
    /// The row being written.
    row: Option<u32>,
    line: String,
    data: DeflateEncoder<Vec<u8>>,
    links: usize,
    link_xml: String,
    link_rels: String,
}

fn failed(e: impl std::fmt::Display) -> FrappeError {
    FrappeError::new(ExcType::Exception, format!("XLSX: {e}"))
}

impl Sheet {
    /// `Workbook.add_worksheet(name)`, with a name that the caller has already filtered.
    pub fn new(name: &str) -> FrappeResult<Self> {
        let name = clean(name);
        if name.starts_with('\'') || name.ends_with('\'') {
            return Err(FrappeError::new(
                ExcType::InvalidWorksheetName,
                format!("Sheet name cannot start or end with an apostrophe \"{name}\"."),
            ));
        }
        Ok(Self {
            name: if name.is_empty() { "Sheet1" } else { &name }.to_owned(),
            styles: Styles::default(),
            columns: BTreeMap::new(),
            row_formats: HashMap::new(),
            extent: Extent::default(),
            row: None,
            line: String::new(),
            data: DeflateEncoder::new(Vec::new(), Compression::fast()),
            links: 0,
            link_xml: String::new(),
            link_rels: String::new(),
        })
    }

    pub fn format(&mut self, format: Format) -> FormatId {
        self.styles.add(Style::Plain(format))
    }

    /// `set_column(column, column, width, format)`: replaces the previous setting, including its width.
    pub fn set_column(&mut self, column: u32, width: Option<f64>, format: Option<FormatId>) {
        if column >= MAX_COLUMNS {
            return;
        }
        if format.is_some() {
            widen(&mut self.extent.columns, column);
        }
        self.columns.insert(column, ColumnInfo { width, format });
    }

    /// `set_row(row, cell_format=format)`, before the first row is written.
    pub fn set_row(&mut self, row: u32, format: FormatId) {
        if row >= MAX_ROWS {
            return;
        }
        widen(&mut self.extent.rows, row);
        let column = self.extent.columns.map_or(0, |(min, _)| min);
        widen(&mut self.extent.columns, column);
        self.row_formats.insert(row, format);
    }

    /// `write(row, column, value, format)`. Cells outside the Excel limits are skipped, like upstream's return value
    /// -1.
    ///
    /// Text always becomes text; only [`is_link`] also becomes a link (DEV-103).
    pub fn write(
        &mut self,
        row: u32,
        column: u32,
        value: CellValue<'_>,
        format: Option<FormatId>,
    ) -> FrappeResult<()> {
        let number = match value {
            CellValue::Blank => None,
            CellValue::Text(text) => return self.write_text(row, column, text, format),
            CellValue::Int(i) => Some(i as f64),
            CellValue::Float(f) if f.is_finite() => Some(f),
            CellValue::Float(_) => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    "NAN/INF not supported in write_number() without 'nan_inf_to_errors' Workbook() option",
                ));
            }
            CellValue::Date(d) => Some(date_number(d)),
            CellValue::Datetime(dt) => Some(datetime_number(dt)),
            CellValue::Duration(d) => Some(duration_number(d)),
        };
        if (number.is_none() && format.is_none()) || !self.reserve(row, column) {
            return Ok(());
        }
        self.open_row(row)?;
        self.open_cell(row, column, format);
        match number {
            Some(n) => {
                let _ = write!(self.line, "><v>{}</v></c>", general(n));
            }
            None => self.line.push_str("/>"),
        }
        Ok(())
    }

    fn write_text(
        &mut self,
        row: u32,
        column: u32,
        text: &str,
        format: Option<FormatId>,
    ) -> FrappeResult<()> {
        let text = clean(text);
        if text.is_empty() {
            return self.write(row, column, CellValue::Blank, format);
        }
        if !self.reserve(row, column) {
            return Ok(());
        }
        let mut shown: &str = &text;
        let mut format = format;
        if is_link(&text) {
            let (address, anchor) = text.split_once('#').unwrap_or((&text, ""));
            if address.chars().count() > MAX_LINK || anchor.chars().count() > MAX_LINK {
                return Ok(());
            }
            self.links += 1;
            if self.links > MAX_LINKS {
                return Ok(());
            }
            let reference = cell_name(row, column);
            let (target, anchor) = match text.strip_prefix("mailto:") {
                Some(mailbox) => {
                    shown = mailbox;
                    (&*text, "")
                }
                None => (address, anchor),
            };
            let id = self.links;
            let _ = write!(
                self.link_xml,
                r#"<hyperlink ref="{reference}" r:id="rId{id}""#
            );
            if !anchor.is_empty() {
                let _ = write!(self.link_xml, r#" location="{}""#, attribute(anchor));
            }
            self.link_xml.push_str("/>");
            let _ = write!(
                self.link_rels,
                r#"<Relationship Id="rId{id}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="{}" TargetMode="External"/>"#,
                attribute(&escape_address(target))
            );
            format = Some(format.unwrap_or_else(|| self.styles.add(Style::Link)));
        }
        if let Some((end, _)) = shown.char_indices().nth(MAX_TEXT) {
            shown = &shown[..end];
        }
        self.open_row(row)?;
        self.open_cell(row, column, format);
        self.line.push_str(r#" t="inlineStr"><is><t"#);
        let shown = escape_controls(shown);
        if shown.starts_with(is_py_space) || shown.ends_with(is_py_space) {
            self.line.push_str(r#" xml:space="preserve""#);
        }
        self.line.push('>');
        escape_into(&mut self.line, &shown);
        self.line.push_str("</t></is></c>");
        Ok(())
    }

    /// `_check_dimensions`: false when the cell is outside the limits or its row has already passed.
    fn reserve(&mut self, row: u32, column: u32) -> bool {
        if row >= MAX_ROWS || column >= MAX_COLUMNS || self.row.is_some_and(|r| row < r) {
            return false;
        }
        widen(&mut self.extent.rows, row);
        widen(&mut self.extent.columns, column);
        true
    }

    /// `_write_single_row`: close the previous row, then open `row`.
    fn open_row(&mut self, row: u32) -> FrappeResult<()> {
        if self.row == Some(row) {
            return Ok(());
        }
        if self.row.is_none() && row > 0 {
            self.empty_first_row();
        }
        self.flush()?;
        self.row = Some(row);
        self.row_tag(row);
        self.line.push('>');
        Ok(())
    }

    fn row_tag(&mut self, row: u32) {
        let _ = write!(self.line, r#"<row r="{}""#, row + 1);
        if let Some(format) = self.row_formats.get(&row) {
            let index = self.styles.index(*format);
            let _ = write!(self.line, r#" s="{index}" customFormat="1""#);
        }
    }

    /// Row 0 with a format is written even without cells.
    fn empty_first_row(&mut self) {
        if self.row_formats.contains_key(&0) {
            self.row_tag(0);
            self.line.push_str("/>");
        }
    }

    fn flush(&mut self) -> FrappeResult<()> {
        if self.row.is_some() {
            self.line.push_str("</row>");
        }
        self.data.write_all(self.line.as_bytes()).map_err(failed)?;
        self.line.clear();
        Ok(())
    }

    /// `<c r=".." s=".."`: the cell format, then the row format, then the column format.
    fn open_cell(&mut self, row: u32, column: u32, format: Option<FormatId>) {
        let _ = write!(self.line, r#"<c r="{}""#, cell_name(row, column));
        let format = format
            .or_else(|| self.row_formats.get(&row).copied())
            .or_else(|| self.columns.get(&column).and_then(|c| c.format));
        if let Some(format) = format {
            let index = self.styles.index(format);
            let _ = write!(self.line, r#" s="{index}""#);
        }
    }

    /// `Workbook.close()`; `created` becomes the creation and modification time.
    pub fn finish(mut self, created: OffsetDateTime) -> FrappeResult<Vec<u8>> {
        if self.row.is_none() {
            self.empty_first_row();
        }
        self.flush()?;
        let mut head = format!(
            r#"{DECLARATION}<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><dimension ref="{}"/><sheetViews><sheetView tabSelected="1" workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="15"/>"#,
            self.dimension()
        );
        self.write_columns(&mut head);
        let mut tail = String::new();
        if self.extent.rows.is_some() {
            head.push_str("<sheetData>");
            tail.push_str("</sheetData>");
        } else {
            head.push_str("<sheetData/>");
        }
        if !self.link_xml.is_empty() {
            let _ = write!(tail, "<hyperlinks>{}</hyperlinks>", self.link_xml);
        }
        tail.push_str(r#"<pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/></worksheet>"#);
        let data = self.data.finish().map_err(failed)?;

        let mut zip = Package::new()?;
        zip.part("[Content_Types].xml", CONTENT_TYPES)?;
        zip.part("_rels/.rels", ROOT_RELS)?;
        zip.part("xl/_rels/workbook.xml.rels", WORKBOOK_RELS)?;
        zip.start("xl/worksheets/sheet1.xml")?;
        zip.text(&head)?;
        std::io::copy(&mut DeflateDecoder::new(data.as_slice()), &mut zip.out).map_err(failed)?;
        drop(data);
        zip.text(&tail)?;
        let name = attribute(&self.name);
        zip.part(
            "xl/workbook.xml",
            &format!(
                r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><fileVersion appName="xl" lastEdited="4" lowestEdited="4" rupBuild="4505"/><workbookPr defaultThemeVersion="124226"/><bookViews><workbookView xWindow="240" yWindow="15" windowWidth="16095" windowHeight="9660"/></bookViews><sheets><sheet name="{name}" sheetId="1" r:id="rId1"/></sheets><calcPr calcId="124519" fullCalcOnLoad="1"/></workbook>"#
            ),
        )?;
        zip.start("xl/styles.xml")?;
        zip.text(&self.styles.xml())?;
        zip.start("xl/theme/theme1.xml")?;
        zip.text(THEME)?;
        if !self.link_rels.is_empty() {
            zip.part(
                "xl/worksheets/_rels/sheet1.xml.rels",
                &format!(
                    r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{}</Relationships>"#,
                    self.link_rels
                ),
            )?;
        }
        let created = created
            .to_offset(UtcOffset::UTC)
            .format(format_description!(
                "[year]-[month]-[day]T[hour]:[minute]:[second]Z"
            ))
            .map_err(failed)?;
        zip.part(
            "docProps/core.xml",
            &format!(
                r#"<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:dcmitype="http://purl.org/dc/dcmitype/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:creator></dc:creator><cp:lastModifiedBy></cp:lastModifiedBy><dcterms:created xsi:type="dcterms:W3CDTF">{created}</dcterms:created><dcterms:modified xsi:type="dcterms:W3CDTF">{created}</dcterms:modified></cp:coreProperties>"#
            ),
        )?;
        let mut title = String::new();
        escape_into(&mut title, &self.name);
        zip.part(
            "docProps/app.xml",
            &format!(
                r#"<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties" xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes"><Application>Microsoft Excel</Application><DocSecurity>0</DocSecurity><ScaleCrop>false</ScaleCrop><HeadingPairs><vt:vector size="2" baseType="variant"><vt:variant><vt:lpstr>Worksheets</vt:lpstr></vt:variant><vt:variant><vt:i4>1</vt:i4></vt:variant></vt:vector></HeadingPairs><TitlesOfParts><vt:vector size="1" baseType="lpstr"><vt:lpstr>{title}</vt:lpstr></vt:vector></TitlesOfParts><Company></Company><LinksUpToDate>false</LinksUpToDate><SharedDoc>false</SharedDoc><HyperlinksChanged>false</HyperlinksChanged><AppVersion>12.0000</AppVersion></Properties>"#
            ),
        )?;
        zip.finish()
    }

    /// `_write_dimension`.
    fn dimension(&self) -> String {
        let (r0, r1) = self.extent.rows.unwrap_or_default();
        let (c0, c1) = self.extent.columns.unwrap_or_default();
        if (r0, c0) == (r1, c1) {
            cell_name(r0, c0)
        } else {
            format!("{}:{}", cell_name(r0, c0), cell_name(r1, c1))
        }
    }

    /// `_write_cols`: adjacent columns with the same settings are merged.
    fn write_columns(&mut self, out: &mut String) {
        if self.columns.is_empty() {
            return;
        }
        let mut spans: Vec<(u32, u32, ColumnInfo)> = Vec::new();
        for (column, info) in &self.columns {
            match spans.last_mut() {
                Some((_, last, same)) if *last + 1 == *column && same == info => *last = *column,
                _ => spans.push((*column, *column, *info)),
            }
        }
        out.push_str("<cols>");
        for (first, last, info) in spans {
            let _ = write!(
                out,
                r#"<col min="{}" max="{}" width="{}""#,
                first + 1,
                last + 1,
                general(character_width(info.width.unwrap_or(8.43))).replace('E', "e")
            );
            if let Some(format) = info.format {
                let _ = write!(out, r#" style="{}""#, self.styles.index(format));
            }
            if info.width.is_some_and(|w| w != 8.43) {
                out.push_str(r#" customWidth="1""#);
            }
            out.push_str("/>");
        }
        out.push_str("</cols>");
    }
}

/// `Packager` and `Workbook._store_workbook`.
struct Package {
    out: zip::ZipWriter<Cursor<Vec<u8>>>,
    options: zip::write::SimpleFileOptions,
}

impl Package {
    fn new() -> FrappeResult<Self> {
        let stamp = zip::DateTime::from_date_and_time(1980, 1, 31, 0, 0, 0).map_err(failed)?;
        Ok(Self {
            out: zip::ZipWriter::new(Cursor::new(Vec::new())),
            options: zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated)
                .last_modified_time(stamp),
        })
    }

    fn start(&mut self, name: &str) -> FrappeResult<()> {
        self.out.start_file(name, self.options).map_err(failed)
    }

    fn text(&mut self, text: &str) -> FrappeResult<()> {
        self.out.write_all(text.as_bytes()).map_err(failed)
    }

    fn part(&mut self, name: &str, xml: &str) -> FrappeResult<()> {
        self.start(name)?;
        self.text(DECLARATION)?;
        self.text(xml)
    }

    fn finish(self) -> FrappeResult<Vec<u8>> {
        Ok(self.out.finish().map_err(failed)?.into_inner())
    }
}

/// `ILLEGAL_CHARACTERS_RE` (`xlsxutils.py`), dropped from every text.
fn clean(text: &str) -> Cow<'_, str> {
    let illegal = |c: char| matches!(c, '\0'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{feff}' | '\u{fffe}' | '\u{ffff}');
    if text.contains(illegal) {
        Cow::Owned(text.replace(illegal, ""))
    } else {
        Cow::Borrowed(text)
    }
}

/// Addresses that become a link. A `mailto:` longer than the Excel limit stays text (DEV-103).
fn is_link(text: &str) -> bool {
    if text.starts_with("mailto:") {
        return text.chars().count() <= MAX_LINK;
    }
    ["http://", "https://", "ftp://", "ftps://"]
        .iter()
        .any(|scheme| text.starts_with(scheme))
}

static PERCENT_ESCAPE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new("%[0-9a-fA-F]{2}").ok());

/// `Url._escape_url`: an address that looks escaped already is not changed.
fn escape_address(url: &str) -> Cow<'_, str> {
    if PERCENT_ESCAPE.as_ref().is_some_and(|re| re.is_match(url)) {
        return Cow::Borrowed(url);
    }
    let mut out = String::with_capacity(url.len());
    for c in url.chars() {
        match c {
            '%' | '"' | ' ' | '<' | '>' | '[' | ']' | '^' | '`' | '{' | '}' => {
                let _ = write!(out, "%{:02x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    Cow::Owned(out)
}

static ESCAPE_LIKE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new("(_x[0-9a-fA-F]{4}_)").ok());

/// `XMLwriter._escape_control_characters`; after [`clean`] only `\r` is left.
fn escape_controls(text: &str) -> Cow<'_, str> {
    let text = match ESCAPE_LIKE.as_ref() {
        Some(re) if text.contains("_x") => re.replace_all(text, "_x005F$1"),
        _ => Cow::Borrowed(text),
    };
    if text.contains('\r') {
        Cow::Owned(text.replace('\r', "_x000D_"))
    } else {
        text
    }
}

/// `XMLwriter._escape_data`.
fn escape_into(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
}

/// `XMLwriter._escape_attributes`. Characters that are not valid in XML are dropped.
fn attribute(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in clean(text).chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\n' => out.push_str("&#xA;"),
            c => out.push(c),
        }
    }
    out
}

/// `xl_rowcol_to_cell`: `(0, 27)` becomes `AB1`.
fn cell_name(row: u32, column: u32) -> String {
    let mut letters = Vec::new();
    let mut n = column + 1;
    while n > 0 {
        n -= 1;
        letters.push(char::from(b'A' + (n % 26) as u8));
        n /= 26;
    }
    let mut out: String = letters.iter().rev().collect();
    let _ = write!(out, "{}", row + 1);
    out
}

/// `f"{n:.16G}"`.
fn general(n: f64) -> String {
    let text = format!("{n:.15e}");
    let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    let exponent: i32 = exponent.parse().unwrap_or_default();
    let trim = |s: &str| {
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            s.to_owned()
        }
    };
    if (-4..16).contains(&exponent) {
        trim(&format!("{n:.*}", (15 - exponent) as usize))
    } else {
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{}E{sign}{:02}", trim(mantissa), exponent.abs())
    }
}

/// Column width in character units for Calibri 11 (`_write_col_info`).
fn character_width(width: f64) -> f64 {
    if width <= 0.0 {
        return width;
    }
    let pixels = if width < 1.0 {
        (width * 12.0 + 0.5).trunc()
    } else {
        (width * 7.0 + 0.5).trunc() + 5.0
    };
    (pixels / 7.0 * 256.0).trunc() / 256.0
}

/// `_datetime_to_excel_datetime`: Excel treats 1900 as a leap year.
fn date_number(date: Date) -> f64 {
    let days = (date - date!(1899 - 12 - 31)).whole_days() as f64;
    if days > 59.0 { days + 1.0 } else { days }
}

fn datetime_number(dt: PrimitiveDateTime) -> f64 {
    let days = duration_number(dt - datetime!(1899 - 12 - 31 0:00));
    let days = if dt.date() == date!(1900 - 01 - 01) {
        days - 1.0
    } else {
        days
    };
    if days > 59.0 { days + 1.0 } else { days }
}

/// Day fraction of a `timedelta`: `days + (seconds + microseconds / 1e6) / 86400`.
fn duration_number(d: Duration) -> f64 {
    let micros = d.whole_microseconds();
    let day = 86_400_000_000;
    let (days, rest) = (micros.div_euclid(day), micros.rem_euclid(day));
    days as f64 + ((rest / 1_000_000) as f64 + (rest % 1_000_000) as f64 / 1e6) / 86_400.0
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::io::Read;

    fn part(bytes: &[u8], name: &str) -> Option<String> {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut text = String::new();
        zip.by_name(name).ok()?.read_to_string(&mut text).unwrap();
        Some(text)
    }

    const NOW: OffsetDateTime = datetime!(2026-12-26 11:25:16 UTC);

    /// Every part equals the output of xlsxwriter 3.2.9 for the same sequence of calls.
    #[test]
    fn matches_xlsxwriter() {
        let golden: serde_json::Value =
            serde_json::from_str(include_str!("../tests/data/xlsx.oracle.json")).unwrap();
        let mut sheet = Sheet::new("KT & Simple").unwrap();
        let bold = sheet.format(Format {
            bold: true,
            align: Some(Align::Right),
            ..Format::default()
        });
        let day = sheet.format(Format {
            num_format: Some("dd-mm-yyyy".into()),
            align: Some(Align::Right),
            ..Format::default()
        });
        let money = sheet.format(Format {
            num_format: Some("\"€ \"#,##0.00;\"€ \"-#,##0.00".into()),
            align: Some(Align::Left),
            indent: 4,
            ..Format::default()
        });
        sheet.set_column(0, Some(12.0), None);
        sheet.set_column(1, None, Some(day));
        for c in 4..7 {
            sheet.set_column(c, Some(0.5), None);
        }
        sheet.set_column(7, Some(-1.0), None);
        sheet.set_column(8, Some(15.3), None);
        sheet.set_row(0, bold);
        sheet.set_row(3, bold);
        let text = CellValue::Text;
        let long = "é".repeat(MAX_TEXT + 1);
        let far = format!("https://a.b/{}", "x".repeat(MAX_LINK));
        let cells: Vec<(u32, u32, CellValue, Option<FormatId>)> = vec![
            (0, 0, text("Sr"), None),
            (0, 1, text("a"), Some(bold)),
            (0, 2, text(""), None),
            (1, 0, CellValue::Int(1), None),
            (1, 1, CellValue::Date(date!(2026 - 01 - 02)), None),
            (1, 2, text(" x\r_x0041_ <b>"), None),
            (1, 3, text("https://a.b/c d#e f&g"), None),
            (1, 4, text("mailto:a@b"), None),
            (1, 5, text("http://a.b/%20 c"), Some(bold)),
            (1, 6, CellValue::Float(1.5e-7), None),
            (1, 7, CellValue::Int(123_456_789_012_345_678), Some(money)),
            (1, 8, CellValue::Blank, Some(money)),
            (1, 9, CellValue::Blank, None),
            (4, 0, text(&long), None),
            (4, 1, text(&far), None),
            (4, 3, text("ftps://a.b"), None),
            (
                5,
                0,
                CellValue::Datetime(datetime!(1900-01-01 12:00)),
                Some(day),
            ),
            (5, 1, CellValue::Datetime(datetime!(1900-03-01 0:00)), None),
            (5, 2, CellValue::Date(date!(1900 - 01 - 01)), None),
            (5, 3, CellValue::Date(date!(1900 - 02 - 28)), None),
            (
                5,
                4,
                CellValue::Datetime(datetime!(2026-12-26 13:14:15.123456)),
                None,
            ),
            (
                5,
                5,
                CellValue::Duration(Duration::microseconds(-3_600_000_000)),
                None,
            ),
            (
                5,
                6,
                CellValue::Duration(Duration::microseconds(93_784_000_001)),
                None,
            ),
            (5, 26, text("tab\tbaris\n"), None),
            (5, MAX_COLUMNS, CellValue::Int(1), None),
            (MAX_ROWS, 0, CellValue::Int(1), None),
        ];
        for (row, column, value, format) in cells {
            sheet.write(row, column, value, format).unwrap();
        }
        let bytes = sheet.finish(NOW).unwrap();
        let names: Vec<String> = zip::ZipArchive::new(Cursor::new(&bytes))
            .unwrap()
            .file_names()
            .map(|name| name.unwrap().into_owned())
            .collect();
        let want = golden["full"].as_object().unwrap();
        assert_eq!(names, want.keys().cloned().collect::<Vec<_>>());
        for (name, xml) in want {
            let got = part(&bytes, name).unwrap();
            // Long text is shortened in the golden file.
            let got = got.replace(&"é".repeat(MAX_TEXT), "<32767 x é>");
            assert_eq!(got, xml.as_str().unwrap(), "{name}");
        }
    }

    #[test]
    fn empty_sheet_and_empty_first_row() {
        let golden: serde_json::Value =
            serde_json::from_str(include_str!("../tests/data/xlsx.oracle.json")).unwrap();
        let sheet_xml =
            |s: Sheet| part(&s.finish(NOW).unwrap(), "xl/worksheets/sheet1.xml").unwrap();
        assert_eq!(sheet_xml(Sheet::new("").unwrap()), golden["empty"]);
        let mut sheet = Sheet::new("a").unwrap();
        let bold = sheet.format(Format {
            bold: true,
            ..Format::default()
        });
        sheet.set_column(3, None, Some(bold));
        sheet.set_row(0, bold);
        sheet.set_row(2, bold);
        sheet.write(4, 3, CellValue::Int(0), None).unwrap();
        assert_eq!(sheet_xml(sheet), golden["first_row_empty"]);
    }

    /// Only web and email addresses become links, and email addresses only up to the Excel length limit.
    #[test]
    fn text_stays_text() {
        let mail = |n: usize| format!("mailto:a@b?body={}#c", "x".repeat(n));
        let long = mail(MAX_LINK);
        assert!(is_link(&mail(MAX_LINK - 18)) && !is_link(&mail(MAX_LINK - 17)));
        for text in ["=1+1", "tel:1", "1.5", &long] {
            let mut sheet = Sheet::new("a").unwrap();
            sheet.write(0, 0, CellValue::Text(text), None).unwrap();
            let bytes = sheet.finish(NOW).unwrap();
            let xml = part(&bytes, "xl/worksheets/sheet1.xml").unwrap();
            let want = format!(
                r#"<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>{text}</t></is></c></row></sheetData><pageMargins"#
            );
            assert!(xml.contains(&want), "{xml}");
        }
    }

    /// Values of CPython `f"{x:.16G}"`.
    #[test]
    fn general_numbers() {
        for (n, want) in [
            (0.0, "0"),
            (-0.0, "-0"),
            (0.1, "0.1"),
            (1.0 / 3.0, "0.3333333333333333"),
            (0.0001, "0.0001"),
            (0.00001, "1E-05"),
            (1e15, "1000000000000000"),
            (9_999_999_999_999_998.0, "9999999999999998"),
            (1e16, "1E+16"),
            (1.5e300, "1.5E+300"),
            (2_251_799_813_685_249.5, "2251799813685250"),
            (2_251_799_813_685_248.5, "2251799813685248"),
            (-1234.5, "-1234.5"),
        ] {
            assert_eq!(general(n), want);
        }
    }

    #[test]
    fn cell_names_and_errors() {
        for (column, want) in [
            (0, "A1"),
            (25, "Z1"),
            (26, "AA1"),
            (701, "ZZ1"),
            (702, "AAA1"),
        ] {
            assert_eq!(cell_name(0, column), want);
        }
        let e = Sheet::new("a\u{b}'").unwrap_err();
        assert_eq!(e.exc, ExcType::InvalidWorksheetName);
        // The names in all parts of the file are already clean.
        let bytes = Sheet::new("Nama\u{b}Sheet").unwrap().finish(NOW).unwrap();
        for name in ["xl/workbook.xml", "docProps/app.xml"] {
            assert!(part(&bytes, name).unwrap().contains("NamaSheet"), "{name}");
        }
        let mut sheet = Sheet::new("a").unwrap();
        let e = sheet.write(0, 0, CellValue::Float(f64::NAN), None);
        assert_eq!(e.unwrap_err().exc, ExcType::TypeError);
    }
}
