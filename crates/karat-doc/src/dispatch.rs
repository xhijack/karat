//! Dispatcher hook (FR-DOC-2, M3-D3): padanan `Document.run_method` (`model/document.py` 1562–1583) dan
//! `Document.hook` (1937–1985).
//!
//! Urutan per event:
//!
//! 1. [`shadow::reach`]: key klien bernama sama dengan method (`getattr(self, method)` lalu dipanggil).
//! 2. Status registri ([`controller::Status`]): `Ported` menjalankan controller Rust; `Plain` no-op; `Internal`
//!    dengan controller sempit ([`ControllerRegistry::internal_with`], ADR 0004 varian D+) menjalankan controller itu
//!    untuk event yang diklaimnya; selebihnya `Internal` dan `Unported` no-op hanya bila manifest controller inti
//!    mencatat hook event itu kosong, selain itu D-4 (STUB S-DOC-12).
//! 3. `doc_events[doctype][event]`, lalu `doc_events["*"][event]` dari manifest hooks site: path yang terdaftar
//!    ([`ControllerRegistry::doc_event`], tabel [`crate::doc_events`]) dijalankan, path lain D-4 (S-DOC-12).
//! 4. `run_notifications`, `run_webhooks`, `run_server_script_for_doc_event`, `run_automations`: no-op selama
//!    konfigurasinya tidak aktif ([`guard`], S-DOC-08).
//!
//! Nilai kembali dikomposisi seperti `add_to_return_value`: `None` tidak mengubah apa pun, dict di-`update` ke
//! hasil sebelumnya (hasil falsy diganti `{}` dulu), nilai lain menimpa.

use crate::controller::{self, ControllerRegistry, Event, Status};
use crate::guard::{self, Source};
use crate::{DocState, pyval, shadow};
use karat_core::{Ctx, DocMeta, ExcType, FrappeError, FrappeResult};
use serde_json::{Map, Value as Json};

/// Pencatat event untuk uji urutan hook (`tests/hook_order.rs`): dipanggil setiap [`run_method`] sebelum controller.
pub type Tracer = fn(doctype: &str, ev: Event);

static TRACER: std::sync::OnceLock<Tracer> = std::sync::OnceLock::new();

/// Pasang pencatat (sekali per proses, hanya uji).
pub fn set_tracer(t: Tracer) -> bool {
    TRACER.set(t).is_ok()
}

/// `truthy` untuk nilai JSON (`bool(x)` Python).
fn json_truthy(v: &Json) -> bool {
    match v {
        Json::Null => false,
        Json::Bool(b) => *b,
        Json::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Json::String(s) => !s.is_empty(),
        Json::Array(a) => !a.is_empty(),
        Json::Object(o) => !o.is_empty(),
    }
}

/// Nama tipe Python nilai JSON (untuk `AttributeError`).
fn json_py_type(v: &Json) -> &'static str {
    match v {
        Json::Null => "NoneType",
        Json::Bool(_) => "bool",
        Json::Number(n) if n.is_f64() => "float",
        Json::Number(_) => "int",
        Json::String(_) => "str",
        Json::Array(_) => "list",
        Json::Object(_) => "dict",
    }
}

/// `add_to_return_value(self, new_return_value)`.
pub fn add_to_return_value(acc: &mut Option<Json>, new: Option<Json>) -> FrappeResult<()> {
    let new = match new {
        None | Some(Json::Null) => return Ok(()),
        Some(v) => v,
    };
    match new {
        Json::Object(map) => {
            if !acc.as_ref().is_some_and(json_truthy) {
                *acc = Some(Json::Object(Map::new()));
            }
            match acc {
                Some(Json::Object(target)) => {
                    target.extend(map);
                    Ok(())
                }
                Some(other) => Err(FrappeError::new(
                    ExcType::AttributeError,
                    format!("'{}' object has no attribute 'update'", json_py_type(other)),
                )),
                None => Err(FrappeError::internal("add_to_return_value")),
            }
        }
        other => {
            *acc = Some(other);
            Ok(())
        }
    }
}

/// Path handler `doc_events[key][ev]` dari manifest hooks (string atau list).
fn hook_paths(doc_events: Option<&Map<String, Json>>, key: &str, ev: Event) -> Vec<String> {
    match doc_events
        .and_then(|d| d.get(key))
        .and_then(|m| m.get(ev.as_str()))
    {
        Some(Json::String(s)) => vec![s.clone()],
        Some(Json::Array(items)) => items
            .iter()
            .filter_map(Json::as_str)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

/// Controller DocType ini menjalankan logika untuk `ev`: D-4 bila tidak di-port (ADR 0004 butir 5).
fn controller_unported(meta: &DocMeta, ev: Event) -> FrappeError {
    // STUB S-DOC-12: hook controller Python DocType inti yang belum di-port.
    FrappeError::not_implemented(format!("controller {}.{}", meta.name, ev.as_str()))
}

/// Langkah 2 tanpa menjalankan controller: `Some(controller)` untuk `Ported` yang mengklaim `ev`, atau controller
/// sempit `Internal` (K6) yang mengklaim `ev`.
fn controller_for(
    reg: &ControllerRegistry,
    meta: &DocMeta,
    ev: Event,
) -> FrappeResult<Option<std::sync::Arc<dyn controller::DocController>>> {
    match reg.status(meta) {
        Status::Plain => Ok(None),
        Status::Ported(c) => {
            if c.events().contains(&ev) {
                return Ok(Some(c));
            }
            let manifest = controller::core_manifest()?;
            if manifest.get(&meta.name).is_some_and(|c| c.has_hook(ev)) {
                return Err(controller_unported(meta, ev));
            }
            Ok(None)
        }
        Status::Internal(_) => {
            if let Some(c) = reg.internal_controller(&meta.name)
                && c.events().contains(&ev)
            {
                return Ok(Some(c));
            }
            if controller::core_hook(&meta.name, ev)? {
                return Err(controller_unported(meta, ev));
            }
            Ok(None)
        }
        Status::Unported => {
            if controller::core_hook(&meta.name, ev)? {
                return Err(controller_unported(meta, ev));
            }
            Ok(None)
        }
    }
}

/// `run_notifications`, `run_webhooks`, `run_server_script_for_doc_event`, `run_automations` (document.py
/// 1579–1582): no-op tanpa konfigurasi aktif. Untuk `onload` (dispatch `getdoc` sejak M5 S7) keempatnya no-op apa pun
/// konfigurasinya: `run_notifications` keluar untuk `method == "onload"`, `onload` tidak ada di
/// `webhook/__init__.py:supported_events`, `server_script_utils.py:EVENT_MAP`, maupun
/// `automation_engine/dispatch.py:METHOD_TRIGGER`.
async fn after_hooks(ctx: &mut Ctx, doctype: &str, ev: Event) -> FrappeResult<()> {
    if ev == Event::Onload {
        return Ok(());
    }
    let config = guard::active_config(ctx, doctype).await?;
    let sources = [
        Source::Notification,
        Source::Webhook,
        Source::ServerScript,
        Source::AutomationFlow,
    ];
    for src in sources {
        if config.has(src) {
            return Err(guard::config_not_implemented(doctype, src));
        }
    }
    Ok(())
}

/// Prapemeriksaan `Document.db_set` tanpa dokumen (K-M5-69, K-M5-70; review G4 G4B-1): D-4 yang dijawab
/// [`run_method`] untuk `before_change` dan `on_change` atas DocType `meta` (`model/document.py:db_set` 1838-1897)
/// tanpa bergantung pada dokumennya: hook controller yang belum di-port (S-DOC-12), path `doc_events` khusus DocType
/// atau `*` tanpa handler Rust (S-DOC-12), konfigurasi [`after_hooks`] (Notification, Webhook, Server Script,
/// Automation Flow; S-DOC-08), dan Milestone Tracker aktif untuk handler `*` `on_change`
/// `frappe.automation.doctype.milestone_tracker.milestone_tracker.evaluate_milestone` (`log_types` dikecualikan di
/// handler-nya; prapemeriksaan ini lebih ketat untuk DocType log, jadi tetap fail-closed). Dipakai `reset_password`
/// sebelum `get_user_doc` supaya respons tidak bergantung pada keberadaan dan status user (CWE-204).
pub async fn precheck_db_set(ctx: &mut Ctx, meta: &DocMeta) -> FrappeResult<()> {
    const EVALUATE_MILESTONE: &str =
        "frappe.automation.doctype.milestone_tracker.milestone_tracker.evaluate_milestone";
    let reg = controller::registry();
    // Urutan sama dengan `run_method`: per event controller, handler `doc_events`, lalu `after_hooks`.
    for ev in [Event::BeforeChange, Event::OnChange] {
        controller_for(reg, meta, ev)?;
        let hooks = guard::hooks(ctx).await?;
        let doc_events = hooks.dict("doc_events");
        let mut paths = hook_paths(doc_events, &meta.name, ev);
        paths.extend(hook_paths(doc_events, "*", ev));
        for path in paths {
            if reg.doc_event_handler(&path).is_none() {
                // STUB S-DOC-12: handler `doc_events` tanpa implementasi Rust.
                return Err(FrappeError::not_implemented(format!(
                    "doc_events {}.{}: {path}",
                    meta.name,
                    ev.as_str()
                )));
            }
            if path == EVALUATE_MILESTONE
                && guard::active_config(ctx, &meta.name)
                    .await?
                    .has(Source::MilestoneTracker)
            {
                return Err(guard::config_not_implemented(
                    &meta.name,
                    Source::MilestoneTracker,
                ));
            }
        }
        after_hooks(ctx, &meta.name, ev).await?;
    }
    Ok(())
}

/// `Document.run_method(ev)`.
pub async fn run_method(ctx: &mut Ctx, st: &mut DocState, ev: Event) -> FrappeResult<Option<Json>> {
    shadow::reach(st, ev.as_str())?;
    let meta = st.metas.parent.clone();
    if let Some(trace) = TRACER.get() {
        trace(&meta.name, ev);
    }
    let reg = controller::registry();
    // `self.get("_return_value")`: key klien bernama sama ikut menjadi nilai awal, lalu di-`pop` di akhir.
    let mut acc: Option<Json> = st
        .doc
        .get("_return_value")
        .map(|v| v.to_json())
        .filter(|v| !v.is_null());
    if let Some(c) = controller_for(reg, &meta, ev)? {
        let out = c.run(ctx, st, ev).await?;
        add_to_return_value(&mut acc, out)?;
    }
    let hooks = guard::hooks(ctx).await?;
    let doc_events = hooks.dict("doc_events");
    let mut paths = hook_paths(doc_events, &meta.name, ev);
    paths.extend(hook_paths(doc_events, "*", ev));
    for path in paths {
        let Some(handler) = reg.doc_event_handler(&path) else {
            // STUB S-DOC-12: handler `doc_events` tanpa implementasi Rust.
            return Err(FrappeError::not_implemented(format!(
                "doc_events {}.{}: {path}",
                meta.name,
                ev.as_str()
            )));
        };
        let out = handler(ctx, st, ev).await?;
        add_to_return_value(&mut acc, out)?;
    }
    st.doc.fields.shift_remove("_return_value");
    after_hooks(ctx, &meta.name, ev).await?;
    Ok(acc)
}

/// `run_method(ev)` untuk baris child (`set_new_name(d)`: `before_naming`, `autoname`): child dibangun dari dict
/// tanpa controller Rust, jadi hanya pagar: D-4 bila controller, `doc_events`, atau konfigurasi aktif untuk child
/// DocType itu akan melakukan sesuatu.
pub async fn check_child_method(ctx: &mut Ctx, child: &DocMeta, ev: Event) -> FrappeResult<()> {
    if let Some(trace) = TRACER.get() {
        trace(&child.name, ev);
    }
    let reg = controller::registry();
    if controller_for(reg, child, ev)?.is_some() {
        return Err(controller_unported(child, ev));
    }
    let hooks = guard::hooks(ctx).await?;
    let doc_events = hooks.dict("doc_events");
    let mut paths = hook_paths(doc_events, &child.name, ev);
    paths.extend(hook_paths(doc_events, "*", ev));
    if let Some(path) = paths.first() {
        // STUB S-DOC-12: handler `doc_events` untuk baris child.
        return Err(FrappeError::not_implemented(format!(
            "doc_events {}.{}: {path}",
            child.name,
            ev.as_str()
        )));
    }
    after_hooks(ctx, &child.name, ev).await
}

/// `bool(doc.get(key))` untuk key privat dokumen (dipakai controller Rust).
pub fn doc_flag(st: &DocState, key: &str) -> bool {
    st.doc.get(key).is_some_and(pyval::truthy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn add(acc: &mut Option<Json>, v: Option<Json>) -> Result<(), String> {
        add_to_return_value(acc, v).map_err(|e| e.message.clone())
    }

    #[test]
    fn komposisi_nilai_kembali() {
        let mut acc = None;
        add(&mut acc, None).ok();
        assert_eq!(acc, None);
        add(&mut acc, Some(json!({"a": 1}))).ok();
        add(&mut acc, Some(json!({"b": 2, "a": 3}))).ok();
        assert_eq!(acc, Some(json!({"a": 3, "b": 2})));
        add(&mut acc, None).ok();
        assert_eq!(acc, Some(json!({"a": 3, "b": 2})));
        // Non-dict menimpa.
        add(&mut acc, Some(json!(5))).ok();
        assert_eq!(acc, Some(json!(5)));
        // Dict setelah nilai truthy non-dict: AttributeError.
        assert_eq!(
            add(&mut acc, Some(json!({"x": 1}))),
            Err("'int' object has no attribute 'update'".into())
        );
        // Dict setelah nilai falsy: diganti {} dulu.
        let mut acc = Some(json!(0));
        add(&mut acc, Some(json!({"x": 1}))).ok();
        assert_eq!(acc, Some(json!({"x": 1})));
        let mut acc = Some(json!([]));
        add(&mut acc, Some(json!({"y": 1}))).ok();
        assert_eq!(acc, Some(json!({"y": 1})));
    }

    #[test]
    fn path_hook_string_dan_list() {
        let d = json!({
            "*": {"on_update": ["a.b", "c.d"], "after_insert": "e.f"},
            "KT Simple": {"on_update": "g.h"}
        });
        let m = d.as_object();
        assert_eq!(hook_paths(m, "*", Event::OnUpdate), vec!["a.b", "c.d"]);
        assert_eq!(hook_paths(m, "*", Event::AfterInsert), vec!["e.f"]);
        assert_eq!(hook_paths(m, "KT Simple", Event::OnUpdate), vec!["g.h"]);
        assert!(hook_paths(m, "KT Simple", Event::Validate).is_empty());
        assert!(hook_paths(None, "*", Event::OnUpdate).is_empty());
    }

    fn meta(name: &str, module: &str) -> DocMeta {
        let mut m = DocMeta::new(name);
        m.attrs
            .insert("module".into(), karat_core::Value::from(module));
        m
    }

    /// Status menentukan D-4 per event dari manifest (Comment: `on_trash` tidak kosong, `before_save` kosong;
    /// `validate`/`after_insert`/`on_update` dijalankan controller sempit K6).
    #[test]
    fn status_per_event_dari_manifest() {
        let reg = ControllerRegistry::builtin();
        let fixture = meta("KT Simple", "Karat Fixtures");
        assert!(matches!(
            controller_for(&reg, &fixture, Event::Validate),
            Ok(None)
        ));
        let comment = meta("Comment", "Core");
        for ev in [Event::Validate, Event::AfterInsert, Event::OnUpdate] {
            let c = controller_for(&reg, &comment, ev)
                .ok()
                .flatten()
                .unwrap_or_else(|| panic!("Comment.{} tanpa controller sempit", ev.as_str()));
            assert!(c.events().contains(&ev));
        }
        // M5 S19: Comment `Ported` penuh, `on_trash` ikut diklaim.
        assert!(matches!(
            controller_for(&reg, &comment, Event::OnTrash),
            Ok(Some(_))
        ));
        assert!(matches!(
            controller_for(&reg, &comment, Event::BeforeSave),
            Ok(None)
        ));
        // Tanpa controller sempit (registri tanpa `internal_with`), event Comment yang tidak kosong tetap D-4.
        let mut bare = ControllerRegistry::default();
        bare.internal("Comment", &[controller::Use::InternalInsert]);
        assert!(controller_for(&bare, &comment, Event::Validate).is_err());
        // `internal` setelah `internal_with` mempertahankan controller.
        let mut re = ControllerRegistry::builtin();
        re.internal(
            "Comment",
            &[controller::Use::InternalInsert, controller::Use::Delete],
        );
        assert!(matches!(
            controller_for(&re, &comment, Event::Validate),
            Ok(Some(_))
        ));
        // Deleted Document: Internal tanpa controller, semua hook kosong.
        let deleted = meta("Deleted Document", "Core");
        for ev in Event::ALL {
            assert!(
                matches!(controller_for(&reg, &deleted, ev), Ok(None)),
                "{ev:?}"
            );
        }
        let version = meta("Version", "Core");
        assert!(matches!(
            controller_for(&reg, &version, Event::OnUpdate),
            Ok(None)
        ));
        // M5 S19: `Version.onload` controller sempit `Internal(Load)`.
        assert!(matches!(
            controller_for(&reg, &version, Event::Onload),
            Ok(Some(_))
        ));
        // DocType di luar manifest (app lain) yang tidak di-port: fail-closed.
        let other = meta("Sales Invoice", "Accounts");
        assert!(controller_for(&reg, &other, Event::BeforeSave).is_err());
    }
}
