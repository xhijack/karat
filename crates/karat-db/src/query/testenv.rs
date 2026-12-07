//! [`QueryEnv`] palsu untuk uji unit mesin query: meta dan kolom tabel dari memori, permission dari
//! [`FixedPermission`] atau jawaban Administrator, transaksi pada pool lazy yang tidak pernah tersambung.

use super::env::{FixedPermission, QueryEnv, QueryPermission};
use super::perm::administrator_doc_plan_for;
use super::plan::{
    CondPlan, CondRequest, DocPlan, DocPlanRequest, PermPlan, PermTable, PlanRequest, PlanType,
};
use super::{QueryError, QueryResult};
use karat_core::{BoxFuture, DocMeta, Tx};
use std::collections::HashMap;
use std::sync::Arc;
use time::{Date, Month, PrimitiveDateTime, Time, Weekday};

/// Penyedia permission uji.
pub(crate) enum TestPerm {
    /// Jawaban Administrator dari meta (seperti `karat_meta::query_env::AdminQueryEnv`).
    Admin,
    Fixed(Box<FixedPermission>),
}

pub(crate) struct TestEnv {
    pub metas: HashMap<String, Arc<DocMeta>>,
    pub columns: HashMap<String, Arc<Vec<String>>>,
    pub perm: Option<TestPerm>,
    /// Pesan [`QueryEnv::log_message`] (padanan `message_log`).
    pub messages: Vec<karat_core::Message>,
    /// "Hari ini" (`getdate()`), default 7 Des 2026.
    pub today: Date,
    tx: Tx,
}

impl TestEnv {
    pub fn new(metas: Vec<DocMeta>) -> Self {
        let mut columns = HashMap::new();
        let mut map = HashMap::new();
        for m in metas {
            let mut cols: Vec<String> = karat_core::model::DEFAULT_FIELDS
                .iter()
                .filter(|f| **f != "doctype")
                .map(|f| (*f).to_owned())
                .collect();
            if m.istable() {
                cols.extend(["parent", "parentfield", "parenttype"].map(str::to_owned));
            }
            cols.extend(m.fields.iter().filter_map(|df| {
                (!karat_core::meta::is_no_value_fieldtype(df.fieldtype()))
                    .then(|| df.fieldname().map(str::to_owned))
                    .flatten()
            }));
            cols.extend(["_user_tags", "_comments", "_assign", "_liked_by"].map(str::to_owned));
            columns.insert(m.name.clone(), Arc::new(cols));
            map.insert(m.name.clone(), Arc::new(m));
        }
        let pool = sqlx::mysql::MySqlPoolOptions::new()
            .connect_lazy_with(sqlx::mysql::MySqlConnectOptions::new().host("127.0.0.1"));
        Self {
            metas: map,
            columns,
            perm: Some(TestPerm::Admin),
            messages: Vec::new(),
            today: Date::from_calendar_date(2026, Month::December, 7).unwrap_or(Date::MIN),
            tx: Tx::new(pool),
        }
    }

    pub fn ignore(mut self) -> Self {
        self.perm = None;
        self
    }

    pub fn fixed(mut self, f: FixedPermission) -> Self {
        self.perm = Some(TestPerm::Fixed(Box::new(f)));
        self
    }
}

impl QueryEnv for TestEnv {
    fn meta<'a>(
        &'a mut self,
        doctype: &'a str,
    ) -> BoxFuture<'a, QueryResult<Option<Arc<DocMeta>>>> {
        Box::pin(async move { Ok(self.metas.get(doctype).cloned()) })
    }

    fn table_columns<'a>(
        &'a mut self,
        doctype: &'a str,
    ) -> BoxFuture<'a, QueryResult<Option<Arc<Vec<String>>>>> {
        Box::pin(async move { Ok(self.columns.get(doctype).filter(|c| !c.is_empty()).cloned()) })
    }

    fn tx(&mut self) -> &mut Tx {
        &mut self.tx
    }

    fn session_user(&self) -> &str {
        "Administrator"
    }

    fn now(&self) -> QueryResult<PrimitiveDateTime> {
        Ok(PrimitiveDateTime::new(self.today, Time::MIDNIGHT))
    }

    fn log_message(&mut self, msg: karat_core::Message) {
        self.messages.push(msg);
    }

    fn first_day_of_week(&self) -> Weekday {
        Weekday::Sunday
    }

    fn perm(&mut self) -> Option<&mut dyn QueryPermission> {
        if matches!(self.perm, Some(TestPerm::Admin)) {
            return Some(self);
        }
        match &mut self.perm {
            Some(TestPerm::Fixed(f)) => Some(f.as_mut()),
            _ => None,
        }
    }
}

impl QueryPermission for TestEnv {
    fn user(&self) -> &str {
        "Administrator"
    }

    fn plan<'a>(&'a mut self, req: PlanRequest<'a>) -> BoxFuture<'a, QueryResult<PermPlan>> {
        Box::pin(async move {
            let istable = self.metas.get(req.doctype).is_some_and(|m| m.istable());
            let parent = req.parent_doctype.filter(|_| istable).map(str::to_owned);
            Ok(PermPlan {
                user: "Administrator".into(),
                doctype: req.doctype.to_owned(),
                permission_doctype: parent.clone().unwrap_or_else(|| req.doctype.to_owned()),
                permission_table: if parent.is_some() {
                    PermTable::JoinParent
                } else {
                    PermTable::Own
                },
                parent_doctype: parent,
                has_select: true,
                ptype: PlanType::Read,
                ignore_user_permissions: req.ignore_user_permissions,
                reference_doctype: req.reference_doctype.map(str::to_owned),
            })
        })
    }

    fn doc_plan<'a>(
        &'a mut self,
        req: DocPlanRequest<'a>,
    ) -> BoxFuture<'a, QueryResult<Arc<DocPlan>>> {
        Box::pin(async move {
            let meta = self
                .metas
                .get(req.doctype)
                .cloned()
                .ok_or_else(|| QueryError::unsupported(format!("meta uji {}", req.doctype)))?;
            let parent = req.parenttype.and_then(|p| self.metas.get(p).cloned());
            let mut plan = administrator_doc_plan_for(&meta, req.doctype, parent.as_deref());
            plan.parenttype = req.parenttype.map(str::to_owned);
            Ok(Arc::new(plan))
        })
    }

    fn conditions<'a>(&'a mut self, _req: CondRequest<'a>) -> BoxFuture<'a, QueryResult<CondPlan>> {
        Box::pin(async move { Ok(CondPlan::Unrestricted) })
    }
}
