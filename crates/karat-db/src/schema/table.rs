//! Tabel DocType (FR-DB-8): port `frappe/database/schema.py:DBTable` (24-178) dan
//! `frappe/database/mariadb/schema.py:MariaDBTable` (`alter` 78-203, `run_alter` 205-238, `alter_primary_key`
//! 281-294). `MariaDBTable.create` (tabel baru) D-4 (S-META-10, FR-DESK-10 M6) di `karat_meta::schema::updatedb`.

use super::column::ColumnSpec;
use super::type_map::OPTIONAL_COLUMNS;
use indexmap::IndexMap;

/// Bahan [`DbTable`] dari meta efektif (`DBTable.__init__`: `self.meta`), disusun pemanggil yang punya meta
/// (`karat_meta::schema::table_spec`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TableSpec {
    pub doctype: String,
    /// `meta.get("istable")`.
    pub istable: bool,
    /// `meta.get("track_seen")`.
    pub track_seen: bool,
    /// `meta.get("is_virtual")`: tanpa skema.
    pub is_virtual: bool,
    /// `meta.sort_field`.
    pub sort_field: Option<String>,
    /// `meta.autoname`.
    pub autoname: Option<String>,
    /// `meta.get_fieldnames_with_value(with_field_meta=True)` dalam urutan field meta, termasuk field virtual
    /// (ditandai `is_virtual`, dilewati seperti `get_columns_from_docfields`).
    pub fields: Vec<(ColumnSpec, bool)>,
}

/// `DBTable`: kolom yang diinginkan meta (`self.columns`), kolom DB terbaca (`self.current_columns`), dan daftar
/// perubahan.
#[derive(Debug, Clone, Default)]
pub struct DbTable {
    pub doctype: String,
    /// `tab<doctype>`.
    pub table_name: String,
    pub spec: TableSpec,
    /// `self.columns` (fieldname -> kolom; fieldname ganda menimpa nilai di posisi pertama seperti `dict`).
    pub columns: IndexMap<String, ColumnSpec>,
}

impl DbTable {
    /// `DBTable.__init__` + `get_columns_from_docfields` (`schema.py:24-44, 83-117`): field ber-nilai, lalu untuk
    /// DocType bukan child `OPTIONAL_COLUMNS` (Text) dan `_seen` bila `track_seen`; field virtual dilewati.
    pub fn new(spec: TableSpec) -> Self {
        let mut fields: Vec<(ColumnSpec, bool)> = spec.fields.clone();
        if !spec.istable {
            for f in OPTIONAL_COLUMNS {
                fields.push((text_column(f), false));
            }
            if spec.track_seen {
                fields.push((text_column("_seen"), false));
            }
        }
        let mut columns = IndexMap::new();
        for (col, is_virtual) in fields {
            if is_virtual {
                continue;
            }
            columns.insert(col.fieldname.clone(), col);
        }
        Self {
            doctype: spec.doctype.clone(),
            table_name: crate::table_name(&spec.doctype),
            spec,
            columns,
        }
    }
}

/// `{"fieldname": f, "fieldtype": "Text"}` (kolom opsional dan `_seen`).
fn text_column(fieldname: &str) -> ColumnSpec {
    ColumnSpec {
        fieldname: fieldname.to_owned(),
        fieldtype: "Text".to_owned(),
        ..ColumnSpec::default()
    }
}
