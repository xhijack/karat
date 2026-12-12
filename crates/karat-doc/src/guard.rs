//! Pagar fail-closed lifecycle (ADR 0004, M3-D3, M3-D5).
//!
//! - Status controller ([`crate::controller::Status`]): jalur simpan, submit, cancel, dan hapus DocType yang tidak
//!   boleh dipakai untuk pemakaian itu dijawab D-4 (STUB S-DOC-12).
//! - Konfigurasi otomasi (STUB S-DOC-08): upstream menjalankannya dari `Document.run_method`
//!   (`run_notifications`, `run_webhooks`, `run_server_script_for_doc_event`, `run_automations`) dan dari handler
//!   `doc_events["*"]` frappe ([`crate::doc_events`]), plus `update_global_search`. Semuanya no-op bila tidak ada
//!   baris konfigurasi untuk DocType itu; Karat menolak (D-4) bila ada, sebelum menulis apa pun.
//!
//! Bacaan konfigurasi tidak boleh menjadi consistent read pertama transaksi request sebelum `getseries` (M3-D5):
//! hasil [`GUARD_SQL`] per DocType disimpan di cache L1 ber-epoch ([`EpochMap`], jenis `CacheKind::Meta`: ikut
//! dibuang bersama meta, `PUBLISH All` harness, dan restore; M3-D14), miss-nya dibaca lewat koneksi lepas
//! ([`karat_db::detached`]). `installed_apps` untuk manifest hooks diisi dengan cara yang sama ([`hooks`]).

use crate::Metas;
use crate::controller::{self, Use};
use karat_core::cache::{CacheKind, EpochMap};
use karat_core::{Ctx, DocMeta, FrappeError, FrappeResult, Value};
use karat_sdk::hooks::Hooks;
use std::sync::Arc;

/// Konfigurasi aktif yang membuat upstream melakukan sesuatu saat DocType ini disimpan, satu baris per sumber
/// (parameter: nama DocType 8 kali). Kolom `src` = nama sumber ([`Source`]).
pub const GUARD_SQL: &str = "\
(SELECT 'Notification' AS `src` FROM `tabNotification` WHERE `enabled` = 1 AND `document_type` = ? LIMIT 1) \
UNION ALL (SELECT 'Webhook' FROM `tabWebhook` WHERE `enabled` = 1 AND `webhook_doctype` = ? LIMIT 1) \
UNION ALL (SELECT 'Server Script' FROM `tabServer Script` WHERE `disabled` = 0 AND `script_type` = 'DocType Event' AND `reference_doctype` = ? LIMIT 1) \
UNION ALL (SELECT 'Automation Flow' FROM `tabAutomation Flow` WHERE `enabled` = 1 AND `document_type` = ? LIMIT 1) \
UNION ALL (SELECT 'Assignment Rule' FROM `tabAssignment Rule` WHERE `disabled` = 0 AND `document_type` = ? LIMIT 1) \
UNION ALL (SELECT 'Milestone Tracker' FROM `tabMilestone Tracker` WHERE `disabled` = 0 AND `document_type` = ? LIMIT 1) \
UNION ALL (SELECT 'Workflow' FROM `tabWorkflow` WHERE `is_active` = 1 AND `document_type` = ? LIMIT 1) \
UNION ALL (SELECT 'Flow Trigger' FROM `tabFlow Trigger` WHERE `enabled` = 1 AND `event` = 'DocType Event' AND `target_doctype` = ? LIMIT 1) \
UNION ALL (SELECT 'User Type' FROM `tabUser Type` WHERE `is_standard` = 0 LIMIT 1)";

/// Sumber konfigurasi di [`GUARD_SQL`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// `run_notifications` (`document.py:1589`).
    Notification,
    /// `run_webhooks` (`integrations/doctype/webhook/__init__.py`).
    Webhook,
    /// `run_server_script_for_doc_event` (`core/doctype/server_script/server_script_utils.py`).
    ServerScript,
    /// `run_automations` (`automation/doctype/automation_flow`).
    AutomationFlow,
    /// `assignment_rule.apply`/`update_due_date`.
    AssignmentRule,
    /// `milestone_tracker.evaluate_milestone`.
    MilestoneTracker,
    /// `workflow_action.process_workflow_actions`.
    Workflow,
    /// `flow.triggers.dispatch`.
    FlowTrigger,
    /// `user_type.apply_permissions_for_non_standard_user_type`.
    UserType,
}

impl Source {
    pub const ALL: [Source; 9] = [
        Source::Notification,
        Source::Webhook,
        Source::ServerScript,
        Source::AutomationFlow,
        Source::AssignmentRule,
        Source::MilestoneTracker,
        Source::Workflow,
        Source::FlowTrigger,
        Source::UserType,
    ];

    /// Nilai kolom `src`.
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Notification => "Notification",
            Source::Webhook => "Webhook",
            Source::ServerScript => "Server Script",
            Source::AutomationFlow => "Automation Flow",
            Source::AssignmentRule => "Assignment Rule",
            Source::MilestoneTracker => "Milestone Tracker",
            Source::Workflow => "Workflow",
            Source::FlowTrigger => "Flow Trigger",
            Source::UserType => "User Type",
        }
    }

    pub fn from_name(s: &str) -> Option<Source> {
        Source::ALL.into_iter().find(|x| x.as_str() == s)
    }
}

/// Sumber konfigurasi aktif untuk satu DocType (urutan [`GUARD_SQL`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActiveConfig(pub Vec<Source>);

impl ActiveConfig {
    pub fn has(&self, src: Source) -> bool {
        self.0.contains(&src)
    }

    pub fn first(&self) -> Option<Source> {
        self.0.first().copied()
    }
}

struct GuardCache(EpochMap<Arc<ActiveConfig>>);

impl Default for GuardCache {
    fn default() -> Self {
        Self(EpochMap::new(CacheKind::Meta))
    }
}

/// Konfigurasi aktif untuk `doctype` (cache L1, miss lewat koneksi lepas).
pub async fn active_config(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Arc<ActiveConfig>> {
    let cache = ctx.site.ext.get_or_default::<GuardCache>();
    if let Some(found) = cache.0.get(&ctx.site.epochs, doctype) {
        return Ok(found);
    }
    let stamp = ctx.site.epochs.stamp(CacheKind::Meta);
    let dt = Value::from(doctype);
    let params: Vec<Value> = std::iter::repeat_n(dt, 8).collect();
    let site = ctx.site.clone();
    let rows = karat_db::detached::sql(&site, &mut ctx.db, GUARD_SQL, &params).await?;
    let mut found = Vec::new();
    for row in &rows {
        let src = row.get("src").map(crate::pyval::cstr).unwrap_or_default();
        let Some(s) = Source::from_name(&src) else {
            return Err(FrappeError::internal(format!("GUARD_SQL: sumber {src:?}")));
        };
        found.push(s);
    }
    let config = Arc::new(ActiveConfig(found));
    cache
        .0
        .insert(&ctx.site.epochs, stamp, doctype.to_owned(), config.clone());
    Ok(config)
}

struct AppsCache(EpochMap<Arc<Vec<String>>>);

impl Default for AppsCache {
    fn default() -> Self {
        Self(EpochMap::new(CacheKind::InstalledApps))
    }
}

/// `frappe.get_hooks()` untuk site ini. `installed_apps` di-cache sendiri (jenis `InstalledApps`, ikut dibuang
/// `clear_installed_apps`); miss dibaca lewat koneksi lepas (M3-D5), bukan lewat transaksi request seperti
/// [`karat_sdk::hooks::site_hooks`].
pub async fn hooks(ctx: &mut Ctx) -> FrappeResult<Arc<Hooks>> {
    const KEY: &str = "installed_apps";
    let cache = ctx.site.ext.get_or_default::<AppsCache>();
    let apps = match cache.0.get(&ctx.site.epochs, KEY) {
        Some(apps) => apps,
        None => {
            let stamp = ctx.site.epochs.stamp(CacheKind::InstalledApps);
            let site = ctx.site.clone();
            let rows = karat_db::detached::sql(
                &site,
                &mut ctx.db,
                "select `defvalue` from `tabDefaultValue` where `parent` = '__global' and `defkey` = ? limit 1",
                &[Value::from(KEY)],
            )
            .await?;
            let raw = rows.first().and_then(|r| match r.get("defvalue") {
                Some(Value::Str(s)) => Some(s.clone()),
                _ => None,
            });
            let apps: Arc<Vec<String>> = Arc::new(
                raw.as_deref()
                    .and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())
                    .unwrap_or_default(),
            );
            cache
                .0
                .insert(&ctx.site.epochs, stamp, KEY.to_owned(), apps.clone());
            apps
        }
    };
    karat_sdk::hooks::get_hooks(apps.as_slice()).map_err(FrappeError::internal)
}

/// D-4 untuk konfigurasi otomasi aktif (STUB S-DOC-08).
pub fn config_not_implemented(meta_name: &str, src: Source) -> FrappeError {
    // STUB S-DOC-08: Notification, Webhook, Server Script, otomasi, Workflow, User Type non-standar.
    FrappeError::not_implemented(format!("simpan {meta_name} dengan {} aktif", src.as_str()))
}

/// Status controller membolehkan pemakaian `use_` (D-4 S-DOC-12 bila tidak).
pub fn check_status(meta: &DocMeta, use_: Use) -> FrappeResult<()> {
    if controller::is_plain(meta, use_) {
        return Ok(());
    }
    let what = match use_ {
        Use::Load => "muat",
        Use::Save | Use::InternalInsert => "simpan",
        Use::Submit => "submit",
        Use::Cancel => "cancel",
        Use::Delete => "hapus",
    };
    // STUB S-DOC-12: controller Python DocType ini belum di-port (ADR 0004).
    Err(FrappeError::not_implemented(format!(
        "{what} {} (controller Python)",
        meta.name
    )))
}

/// Meta punya field global search (`in_global_search`, atau `show_name_in_global_search`).
fn has_global_search(meta: &DocMeta) -> bool {
    meta.truthy("show_name_in_global_search")
        || meta.fields.iter().any(|f| f.truthy("in_global_search"))
}

/// Periksa sebelum insert/update/submit/cancel/discard: status controller, global search, dan konfigurasi
/// otomasi di DB. `doc_events` khusus DocType dan handler `*` diperiksa per event oleh [`crate::dispatch`];
/// lampiran Attach oleh handler `attach_files_to_document` ([`crate::doc_events`], S-DOC-17).
///
/// Global search: `utils/global_search.py:update_global_search` (dari `run_post_save_methods`) mengumpulkan field
/// global search induk DAN setiap baris child (`for child in doc.meta.get_table_fields(): ...
/// d.meta.get_global_search_fields()`), jadi meta child (non-computed, dari `metas`) ikut diperiksa (temuan review
/// L1a-21).
pub async fn check_save(ctx: &mut Ctx, metas: &Metas, use_: Use) -> FrappeResult<()> {
    check_status(&metas.parent, use_)?;
    check_global_search(metas)?;
    check_config(ctx, &metas.parent).await
}

/// Bagian global search [`check_save`]: induk, lalu meta child setiap field tabel non-computed.
fn check_global_search(metas: &Metas) -> FrappeResult<()> {
    let meta = metas.parent.as_ref();
    if meta.name == "File" || meta.name == crate::report::DOCTYPE {
        // STUB S-DOC-08: File (controller `Ported`, M4-D18, S10) dan Report (`show_name_in_global_search`, controller
        // sempit K-1, S9 W8; permintaan 4 S9, dipasang G3) disimpan tanpa `update_global_search`; antrean Redis
        // `global_search_queue` tidak diisi (diam; pengindeks `sync_global_search` belum di-port).
        return Ok(());
    }
    let mut searchable = has_global_search(meta);
    for (_, child) in meta.table_doctypes(false) {
        if searchable {
            break;
        }
        if !child.is_empty() {
            searchable = has_global_search(metas.meta_of(&child)?);
        }
    }
    if searchable {
        // STUB S-DOC-08: update_global_search (`run_post_save_methods`).
        return Err(FrappeError::not_implemented(format!(
            "simpan {} (global search)",
            meta.name
        )));
    }
    Ok(())
}

/// Periksa sebelum `delete_doc` (dipakai S12): status controller untuk `Use::Delete` dan konfigurasi otomasi.
pub async fn check_delete(ctx: &mut Ctx, meta: &DocMeta) -> FrappeResult<()> {
    check_status(meta, Use::Delete)?;
    check_config(ctx, meta).await
}

async fn check_config(ctx: &mut Ctx, meta: &DocMeta) -> FrappeResult<()> {
    let config = active_config(ctx, &meta.name).await?;
    match config.first() {
        Some(src) => Err(config_not_implemented(&meta.name, src)),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// L1a-21: field `in_global_search`/`show_name_in_global_search` di DocType child juga D-4 (oracle:
    /// `update_global_search(ktv-seed-1)` dengan `KT Validate Row.item` ber-`in_global_search` mengantrekan
    /// `'Item : row-1 ||| Item : row-2'`).
    #[test]
    fn global_search_child_dipagari() {
        let field = |name: &str, extra: Option<(&str, Value)>| {
            let mut v = indexmap::IndexMap::new();
            v.insert("fieldname".to_owned(), Value::from(name));
            v.insert(
                "fieldtype".to_owned(),
                Value::from(if name == "items" { "Table" } else { "Data" }),
            );
            if name == "items" {
                v.insert("options".to_owned(), Value::from("KT Uji Row"));
            }
            if let Some((k, val)) = extra {
                v.insert(k.to_owned(), val);
            }
            karat_core::MetaRow::new("DocField", v)
        };
        let mut parent = DocMeta::new("KT Uji");
        parent.fields = vec![field("title", None), field("items", None)];
        let child = |extra: Option<(&str, Value)>, show_name: bool| {
            let mut c = DocMeta::new("KT Uji Row");
            c.fields = vec![field("item", extra)];
            if show_name {
                c.attrs
                    .insert("show_name_in_global_search".into(), Value::Int(1));
            }
            Arc::new(c)
        };
        let metas_with = |c: Arc<DocMeta>| {
            let mut m = Metas::single(parent.clone());
            m.set_meta(c);
            m
        };
        assert!(check_global_search(&metas_with(child(None, false))).is_ok());
        for c in [
            child(Some(("in_global_search", Value::Int(1))), false),
            child(None, true),
        ] {
            let e = check_global_search(&metas_with(c)).unwrap_err();
            assert_eq!(e.exc, karat_core::ExcType::NotImplementedError);
            assert!(e.message.contains("(global search)"), "{}", e.message);
        }
    }

    #[test]
    fn sumber_bolak_balik_dan_sql() {
        for s in Source::ALL {
            assert_eq!(Source::from_name(s.as_str()), Some(s));
            assert!(GUARD_SQL.contains(&format!("'{}'", s.as_str())), "{s:?}");
        }
        assert_eq!(GUARD_SQL.matches('?').count(), 8);
        let c = ActiveConfig(vec![Source::Workflow, Source::UserType]);
        assert!(c.has(Source::UserType) && !c.has(Source::Notification));
        assert_eq!(c.first(), Some(Source::Workflow));
    }
}
