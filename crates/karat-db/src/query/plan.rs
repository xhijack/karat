//! Jawaban permission untuk mesin query sebagai data murni (FR-PERM-5, M2-D6, docs/m2/perm.md 7.3).
//!
//! `karat-db` tidak boleh bergantung pada `karat-perm` (siklus crate), jadi mesin query tidak menghitung
//! permission sendiri. Ia bertanya lewat [`crate::query::QueryPermission`] (diimplementasikan `karat-perm`) dan
//! menerima tipe di modul ini. Pembagian tugas mengikuti `database/query.py:Engine`:
//!
//! | Pertanyaan mesin | Upstream | Jawaban |
//! | --- | --- | --- |
//! | awal `get_query` | `parent_doctype` (hanya bila `frappe.is_table`), `check_select_permission`, `permission_doctype` | [`PermPlan`] |
//! | field/filter per tabel | `get_permission_type`, `_get_cached_permitted_fields`, `_get_filterable_fields`, `get_permlevel_access`, `has_permission` target link, `get_masked_fields` | [`DocPlan`] |
//! | akhir `get_query` dan `ON` join link | `get_permission_conditions(doctype, table)` | [`CondPlan`] |
//!
//! Teks error tetap milik mesin query (`_raise_permission_error`: `Insufficient Permission for <strong>X</strong>`,
//! judul `Permission Error`; `You do not have permission to access field: ...`), supaya urutan error sama dengan
//! upstream: pemeriksaan select dulu, lalu field, filter, ORDER BY/GROUP BY, lalu kondisi. Error yang bukan
//! jawaban permission (DB, D-4 hook yang belum di-port S-PERM-01/02) datang sebagai `Err`.
//!
//! Tipe ini dikunci di tahap M2 S1 supaya S5 (konsumen, `engine.rs`) dan S8 (pembuat, `karat-perm`) bisa bekerja
//! paralel; perubahan lewat orchestrator (docs/m2/interfaces.md).

use sea_query::Condition;

/// `Engine.get_permission_type`: `"select"` bila user hanya punya select (`frappe.only_has_select_perm`),
/// selain itu `"read"`. Untuk child dengan parent: tipe milik parent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlanType {
    Select,
    Read,
}

impl PlanType {
    /// Nama `permission_type` upstream.
    pub fn as_str(self) -> &'static str {
        match self {
            PlanType::Select => "select",
            PlanType::Read => "read",
        }
    }
}

/// Field yang nilainya di-mask di hasil query (`Meta.get_masked_fields`, `model/utils/mask.py:mask_field_value`
/// butuh `fieldtype` dan `options`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaskedField {
    pub fieldname: String,
    pub fieldtype: String,
    pub options: Option<String>,
}

/// Masukan [`crate::query::QueryPermission::plan`]: argumen `Engine.get_query` yang menyangkut permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlanRequest<'a> {
    pub doctype: &'a str,
    /// Argumen `parent_doctype` mentah; pembuat plan menerapkan `frappe.is_table(doctype)`.
    pub parent_doctype: Option<&'a str>,
    /// `reference_doctype` (User Permission `applicable_for` untuk field `name`, pencarian link).
    pub reference_doctype: Option<&'a str>,
    /// Argumen `ignore_user_permissions` (sebelum `flags.ignore_user_permissions_for_doctype`).
    pub ignore_user_permissions: bool,
}

/// Tabel tempat kondisi permission diterapkan (`Engine.add_permission_conditions`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermTable {
    /// `permission_doctype == doctype`: kondisi atas tabel utama.
    Own,
    /// Child dengan parent bukan Single: `INNER JOIN tab<parent> ON tab<child>.parent = tab<parent>.name`, kondisi
    /// atas tabel parent.
    JoinParent,
    /// Child dengan parent Single: tanpa join dan tanpa kondisi (`has_permission` sudah memeriksa).
    SingleParent,
}

/// Rencana untuk tabel utama, dihitung sekali di awal `Engine.get_query` saat permission diterapkan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermPlan {
    /// `Engine.user` (`user or frappe.session.user`).
    pub user: String,
    pub doctype: String,
    /// `parent_doctype if parent_doctype and frappe.is_table(doctype) else None`.
    pub parent_doctype: Option<String>,
    /// `frappe.has_permission(doctype, "select", user, parent_doctype)`. False: mesin melempar `Insufficient
    /// Permission for <strong>doctype</strong>` (403, judul `Permission Error`) sebelum field diproses.
    pub has_select: bool,
    /// `parent_doctype or doctype`.
    pub permission_doctype: String,
    pub permission_table: PermTable,
    /// `get_permission_type(doctype)` tanpa parent (dipakai `apply_field_permissions` untuk tabel utama).
    pub ptype: PlanType,
    /// Efektif: argumen atau `frappe.flags.ignore_user_permissions_for_doctype == doctype`.
    pub ignore_user_permissions: bool,
    pub reference_doctype: Option<String>,
}

/// Masukan [`crate::query::QueryPermission::doc_plan`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocPlanRequest<'a> {
    pub doctype: &'a str,
    /// Parent untuk child table (permission parent dipakai); None untuk tabel utama non-child dan target link.
    pub parenttype: Option<&'a str>,
    /// Tipe permission yang dipakai menghitung field. None = `get_permission_type(doctype, parenttype)`. Diisi
    /// eksplisit untuk kasus upstream yang memakai tipe lain (mis. `apply_field_permissions` tabel utama memakai
    /// [`PermPlan::ptype`] dengan `parenttype = parent_doctype`).
    pub ptype: Option<PlanType>,
}

/// Jawaban permission per `(doctype, parenttype, ptype)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocPlan {
    pub doctype: String,
    pub parenttype: Option<String>,
    /// Tipe yang dipakai menghitung isi plan ini.
    pub ptype: PlanType,
    /// `meta.get_permissions(parenttype)` tidak kosong. False: pemeriksaan field dilewati
    /// (`_check_field_permission`), semua field lolos.
    pub has_permissions: bool,
    /// `get_permitted_fields(doctype, parenttype, ptype, ignore_virtual=True, user)` dalam urutan upstream (list,
    /// bisa memuat `name` dua kali untuk select). Ekspansi `*` memakai urutan ini (DEV-14, M2-D11).
    pub permitted: Vec<String>,
    /// `Engine._get_filterable_fields(doctype, parenttype, ptype)`: field yang boleh di filter, ORDER BY, GROUP BY
    /// (select: semua field permlevel 0 + default + optional, kosong untuk child; read: `permitted`; User +
    /// `user_type`).
    pub filterable: Vec<String>,
    /// `meta.get_permlevel_access(ptype, parenttype, user)` (NULL dipertahankan sebagai `None`).
    pub permlevel_access: Vec<Option<i64>>,
    /// `has_permission(doctype, "select") or has_permission(doctype, "read")` tanpa parent (target join link).
    pub readable: bool,
    /// `meta.get_masked_fields(parenttype)` untuk **session user** (Administrator: kosong).
    pub masked: Vec<MaskedField>,
}

impl DocPlan {
    /// `fieldname in permitted_fields`.
    pub fn is_permitted(&self, fieldname: &str) -> bool {
        self.permitted.iter().any(|f| f == fieldname)
    }

    /// `fieldname in filterable_fields`.
    pub fn is_filterable(&self, fieldname: &str) -> bool {
        self.filterable.iter().any(|f| f == fieldname)
    }

    /// `permlevel in permlevel_access`.
    pub fn has_permlevel(&self, permlevel: Option<i64>) -> bool {
        self.permlevel_access.contains(&permlevel)
    }

    /// `fieldname` ada di `meta.get_masked_fields(parenttype)` session user (K-M5-6, DEV-45).
    pub fn is_masked(&self, fieldname: &str) -> bool {
        self.masked.iter().any(|m| m.fieldname == fieldname)
    }
}

/// Masukan [`crate::query::QueryPermission::conditions`] (`Engine.get_permission_conditions(doctype, table)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CondRequest<'a> {
    /// DocType yang izinnya diterapkan (`permission_doctype`, atau target link).
    pub doctype: &'a str,
    /// Nama tabel atau alias di SQL tempat kolom kondisi berada (`tabKT Simple`, `tab_User_1`).
    pub table: &'a str,
    /// Tabel ber-alias (join link): kondisi hook dibungkus `table.name IN (SELECT name FROM tab<doctype> WHERE
    /// ...)` (`get_permission_query_conditions`).
    pub aliased: bool,
    pub reference_doctype: Option<&'a str>,
    pub ignore_user_permissions: bool,
    /// Tabel lain di query (`get_queried_tables` tanpa tabel utama), argumen Server Script Permission Query
    /// (S-PERM-02).
    pub other_tables: &'a [String],
}

/// Hasil `get_permission_conditions`.
#[derive(Debug, Clone, PartialEq)]
pub enum CondPlan {
    /// Tanpa kondisi tambahan: semua dokumen terlihat menurut role.
    Unrestricted,
    /// Ditambahkan sebagai satu kondisi berkurung, `AND` terhadap WHERE yang ada (tabel utama) atau ke `ON` join
    /// link.
    Restricted(PermCond),
    /// Tanpa role read/select dan tanpa dokumen di-share: mesin melempar `Insufficient Permission for
    /// <strong>doctype</strong>` (`_raise_permission_error(doctype)`).
    Denied,
}

/// Kondisi permission. Kolom ditulis relatif ke `table` (nama tabel atau alias); mesin query yang memutuskan
/// namespace kolom (hanya bila query punya join, aturan pypika).
#[derive(Debug, Clone, PartialEq)]
pub enum PermCond {
    /// `Criterion.all(...)`.
    All(Vec<PermCond>),
    /// `a | b`.
    Any(Vec<PermCond>),
    /// `table.owner == user` (`requires_owner_constraint`).
    OwnerEq { table: String, user: String },
    /// User Permission satu field: strict `table.column IN (docs)`; non-strict `IFNULL(table.column, '') = '' OR
    /// table.column IN (docs)`.
    UserPerm {
        table: String,
        column: String,
        docs: Vec<String>,
        strict: bool,
    },
    /// `table.name IN (names)` (dokumen di-share).
    NameIn { table: String, names: Vec<String> },
    /// `table.name IN (SELECT name FROM tab<doctype> WHERE <cond>)` (kondisi hook untuk tabel ber-alias).
    NameInSelect {
        table: String,
        doctype: String,
        cond: Box<PermCond>,
    },
    /// Kondisi hook `permission_query_conditions` yang di-port ke Rust (D-6: sea-query, nilai bind).
    Expr(Condition),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_type_nama_upstream() {
        assert_eq!(PlanType::Select.as_str(), "select");
        assert_eq!(PlanType::Read.as_str(), "read");
    }

    #[test]
    fn doc_plan_keanggotaan() {
        let p = DocPlan {
            doctype: "KT Simple".into(),
            parenttype: None,
            ptype: PlanType::Read,
            has_permissions: true,
            permitted: vec!["name".into(), "title".into()],
            filterable: vec!["name".into()],
            permlevel_access: vec![Some(0), None],
            readable: true,
            masked: Vec::new(),
        };
        assert!(p.is_permitted("title"));
        assert!(!p.is_filterable("title"));
        assert!(p.has_permlevel(None));
        assert!(!p.has_permlevel(Some(1)));
    }
}
