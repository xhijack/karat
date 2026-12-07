//! Lingkungan mesin query async (FR-DB-1, M2-D6, docs/m2/query.md 7.1).
//!
//! Upstream `database/query.py:Engine` membaca global di tengah pembangunan query: `frappe.get_meta`,
//! `frappe.db.get_table_columns`, `frappe.db.sql` (nested set, child query), `frappe.session.user`, tanggal hari
//! ini zona System Settings, dan fungsi permission. Karat menyalurkan semuanya lewat [`QueryEnv`] supaya
//! `karat-db` tetap tidak bergantung pada `karat-meta`/`karat-perm` (graf crate M2-D7):
//!
//! - `karat-meta` (tahap S5, `src/query_env.rs`) mengimplementasikan [`QueryEnv`] untuk `Ctx` tanpa permission
//!   ([`QueryEnv::perm`] = `None`, padanan `ignore_permissions=True`).
//! - `karat-perm` (tahap S8) mengimplementasikan [`QueryEnv`] **dan** [`QueryPermission`] pada satu struct yang
//!   memegang `&mut Ctx`, lalu `perm()` mengembalikan `Some(self)`. Jawaban permission berupa data murni
//!   ([`crate::query::plan`]); tidak ada pola "bangun ulang bila butuh data".
//!
//! `get_query` (S5) menjadi `async fn get_query(q: &GetQuery<'_>, env: &mut dyn QueryEnv)`. `Access::User`
//! (S-QUERY-01) diganti `Access::{Ignore, Perm}`: `Perm` mewajibkan `env.perm()` berisi; Administrator juga lewat
//! plan.

use super::QueryResult;
use super::plan::{CondPlan, CondRequest, DocPlan, DocPlanRequest, PermPlan, PlanRequest};
use karat_core::{BoxFuture, DocMeta, Message, Tx};
use std::collections::HashMap;
use std::sync::Arc;
use time::{Date, PrimitiveDateTime, Weekday};

/// Lingkungan satu pemanggilan mesin query (objek trait: `&mut dyn QueryEnv`).
pub trait QueryEnv: Send {
    /// `frappe.get_meta(doctype)` (cache meta). `Ok(None)`: DocType tidak ada; mesin memilih error upstream yang
    /// sesuai titiknya.
    fn meta<'a>(&'a mut self, doctype: &'a str)
    -> BoxFuture<'a, QueryResult<Option<Arc<DocMeta>>>>;

    /// `frappe.db.get_table_columns(doctype)` dalam urutan ordinal (cache `table_columns::`). `Ok(None)`: tabel
    /// tidak ada (`TableMissingError` = `MySQLdb.ProgrammingError: ('DocType', '<dt>')`). Dipakai sebagai
    /// allowlist kolom FR-DB-4 (M2-D8).
    fn table_columns<'a>(
        &'a mut self,
        doctype: &'a str,
    ) -> BoxFuture<'a, QueryResult<Option<Arc<Vec<String>>>>>;

    /// Transaksi request (`frappe.db`): query `lft/rgt` nested set, `ChildQuery`, eksekusi.
    fn tx(&mut self) -> &mut Tx;

    /// `frappe.session.user`.
    fn session_user(&self) -> &str;

    /// `frappe.utils.now_datetime()`: naive, zona System Settings (D-2).
    fn now(&self) -> QueryResult<PrimitiveDateTime>;

    /// `frappe.utils.getdate()` hari ini.
    fn today(&self) -> QueryResult<Date> {
        Ok(self.now()?.date())
    }

    /// `utils/data.py:get_first_day_of_the_week()` (System Settings `first_day_of_the_week`, default Minggu).
    fn first_day_of_week(&self) -> Weekday;

    /// Penyedia permission. `None` = `ignore_permissions=True` (`frappe.get_all`, pemanggil internal).
    fn perm(&mut self) -> Option<&mut dyn QueryPermission>;

    /// `frappe.msgprint` yang terjadi di tengah pembangunan query lalu errornya dibungkus (tahap S7): pesan
    /// `frappe.throw` di dalam filter bersarang masuk `message_log` request sebelum pesan pembungkus `Error
    /// parsing nested filters` (`database/query.py:Engine.apply_filters`). Lingkungan request memasukkannya ke
    /// `ctx.message_log` (kecuali `flags.mute_messages`); default membuang (uji tanpa `Ctx`).
    fn log_message(&mut self, _msg: Message) {}
}

/// Pertanyaan permission mesin query (`karat-perm`). Semua jawaban data ([`crate::query::plan`]); `Err` hanya untuk
/// kegagalan nyata (DB, D-4 hook yang belum di-port).
pub trait QueryPermission: Send {
    /// `Engine.user`.
    fn user(&self) -> &str;

    /// Awal `Engine.get_query`: `parent_doctype` efektif, `check_select_permission`, `permission_doctype`.
    fn plan<'a>(&'a mut self, req: PlanRequest<'a>) -> BoxFuture<'a, QueryResult<PermPlan>>;

    /// Field yang diizinkan, bisa difilter, permlevel, keterbacaan target link, dan mask untuk satu tabel. Boleh
    /// di-cache per pemanggilan (padanan `Engine.permitted_fields_cache`).
    fn doc_plan<'a>(
        &'a mut self,
        req: DocPlanRequest<'a>,
    ) -> BoxFuture<'a, QueryResult<Arc<DocPlan>>>;

    /// `Engine.get_permission_conditions(doctype, table)`: dipanggil di akhir `get_query` untuk tabel izin dan saat
    /// join link (`LinkTableField.apply_join`).
    fn conditions<'a>(&'a mut self, req: CondRequest<'a>) -> BoxFuture<'a, QueryResult<CondPlan>>;
}

/// Penyedia permission dengan jawaban tetap, untuk uji mesin query dengan rencana buatan tangan (tahap S5) dan
/// uji pembanding `karat-perm` (tahap S8). Kunci yang tidak terdaftar memberi `QueryError::Unsupported`.
#[derive(Debug, Clone)]
pub struct FixedPermission {
    pub user: String,
    pub plan: PermPlan,
    /// Kunci `(doctype, parenttype, ptype)`; `ptype` None = permintaan tanpa tipe eksplisit.
    pub docs: HashMap<(String, Option<String>, Option<super::plan::PlanType>), Arc<DocPlan>>,
    /// Kunci `(doctype, table)`.
    pub conds: HashMap<(String, String), CondPlan>,
}

impl QueryPermission for FixedPermission {
    fn user(&self) -> &str {
        &self.user
    }

    fn plan<'a>(&'a mut self, _req: PlanRequest<'a>) -> BoxFuture<'a, QueryResult<PermPlan>> {
        Box::pin(async move { Ok(self.plan.clone()) })
    }

    fn doc_plan<'a>(
        &'a mut self,
        req: DocPlanRequest<'a>,
    ) -> BoxFuture<'a, QueryResult<Arc<DocPlan>>> {
        Box::pin(async move {
            let key = (
                req.doctype.to_owned(),
                req.parenttype.map(str::to_owned),
                req.ptype,
            );
            self.docs.get(&key).cloned().ok_or_else(|| {
                super::QueryError::unsupported(format!("FixedPermission tanpa DocPlan {key:?}"))
            })
        })
    }

    fn conditions<'a>(&'a mut self, req: CondRequest<'a>) -> BoxFuture<'a, QueryResult<CondPlan>> {
        Box::pin(async move {
            let key = (req.doctype.to_owned(), req.table.to_owned());
            self.conds.get(&key).cloned().ok_or_else(|| {
                super::QueryError::unsupported(format!("FixedPermission tanpa kondisi {key:?}"))
            })
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::super::plan::{PermCond, PermTable, PlanType};
    use super::*;

    fn fixed() -> FixedPermission {
        let mut docs = HashMap::new();
        docs.insert(
            ("KT Simple".to_owned(), None, None),
            Arc::new(DocPlan {
                doctype: "KT Simple".into(),
                parenttype: None,
                ptype: PlanType::Read,
                has_permissions: true,
                permitted: vec!["name".into()],
                filterable: vec!["name".into()],
                permlevel_access: vec![Some(0)],
                readable: true,
                masked: Vec::new(),
            }),
        );
        let mut conds = HashMap::new();
        conds.insert(
            ("KT Simple".to_owned(), "tabKT Simple".to_owned()),
            CondPlan::Restricted(PermCond::UserPerm {
                table: "tabKT Simple".into(),
                column: "name".into(),
                docs: vec!["kt-simple-seed-1".into()],
                strict: false,
            }),
        );
        FixedPermission {
            user: "user_perm@example.com".into(),
            plan: PermPlan {
                user: "user_perm@example.com".into(),
                doctype: "KT Simple".into(),
                parent_doctype: None,
                has_select: true,
                permission_doctype: "KT Simple".into(),
                permission_table: PermTable::Own,
                ptype: PlanType::Read,
                ignore_user_permissions: false,
                reference_doctype: None,
            },
            docs,
            conds,
        }
    }

    #[tokio::test]
    async fn fixed_permission_sebagai_objek_trait() {
        let mut f = fixed();
        let p: &mut dyn QueryPermission = &mut f;
        assert_eq!(p.user(), "user_perm@example.com");
        let plan = p
            .plan(PlanRequest {
                doctype: "KT Simple",
                parent_doctype: None,
                reference_doctype: None,
                ignore_user_permissions: false,
            })
            .await
            .unwrap();
        assert!(plan.has_select);
        let doc = p
            .doc_plan(DocPlanRequest {
                doctype: "KT Simple",
                parenttype: None,
                ptype: None,
            })
            .await
            .unwrap();
        assert!(doc.is_permitted("name"));
        let missing = p
            .doc_plan(DocPlanRequest {
                doctype: "KT Child",
                parenttype: Some("KT Parent"),
                ptype: None,
            })
            .await;
        assert!(missing.is_err());
        let cond = p
            .conditions(CondRequest {
                doctype: "KT Simple",
                table: "tabKT Simple",
                aliased: false,
                reference_doctype: None,
                ignore_user_permissions: false,
                other_tables: &[],
            })
            .await
            .unwrap();
        assert!(matches!(
            cond,
            CondPlan::Restricted(PermCond::UserPerm { .. })
        ));
    }
}
