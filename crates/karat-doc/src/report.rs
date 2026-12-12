//! Controller Report sempit `Ported` (K-1, M4-D8, M4-D18; ADR 0004 varian D+), hanya untuk Report Builder
//! non-standar: `frappe/core/doctype/report/report.py:Report` (`validate`, `before_insert`, `on_update`, `on_trash`,
//! `clear_cache`) dan Permission Log report (`core/doctype/permission_log/permission_log.py:make_perm_log`,
//! `insert_perm_log`, `get_changes`, `get_changes_diff`, `get_filtered_changes`).
//!
//! Di luar cakupan sempit (STUB S-DESK-04, controller Report penuh M6 `SPEC.md:412`): report bertipe selain
//! `Report Builder` (Query/Script/Custom Report: skrip, query, `execute_*`), report standar yang lolos
//! `validate_standard_report` (developer_mode: ekspor berkas modul, `delete_report_folder`), dan `ref_doctype` yang
//! bukan nama DocType. Method whitelisted controller
//! (`set_doctype_roles`, `set_print_defaults`, `toggle_disable`) tetap D-4 S-HTTP-21 lewat `run_method_on`.
//!
//! `clear_cache` (`run_post_save_methods` dan `delete_doc`) dijalankan dari `on_update` dan `on_trash`:
//! `update_report_cache` menghapus hash `bootinfo` Redis Karat seketika (seperti `frappe.cache.delete_key`, tidak
//! menunggu commit), `sidebar.py:clear_computed_base_for` tidak berefek karena Karat tidak meng-cache
//! `sidebar_computed_base` (M4-D6), dan `Document.clear_cache` tidak berefek karena Karat tidak meng-cache dokumen.
//! Upstream memanggilnya sesudah handler `doc_events` (save) dan sesudah dokumen terhapus (delete); bila langkah
//! sesudahnya gagal, Karat sudah menghapus `bootinfo` (cache yang dihitung ulang sama), upstream belum.
//!
//! Permission Log: [`make_perm_log`] adalah titik panggil untuk handler `doc_events["*"]`
//! `crates/karat-doc/src/doc_events.rs:make_perm_log` (milik G2-fix/G3; permintaan di docs/m4/handoff-s09.md).

use crate::DocState;
use crate::controller::{ControllerRegistry, DocController, Event};
use crate::serialize::{AsDict, as_dict};
use crate::{Metas, child, db, dispatch, pyval};
use indexmap::IndexMap;
use karat_core::model::{CHILD_TABLE_FIELDS, DEFAULT_FIELDS};
use karat_core::{BoxFuture, Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};
use std::sync::Arc;

pub const DOCTYPE: &str = "Report";

/// Event yang diklaim (manifest Report: `before_insert`, `on_trash`, `on_update`, `validate`).
pub const EVENTS: &[Event] = &[
    Event::BeforeInsert,
    Event::Validate,
    Event::OnUpdate,
    Event::OnTrash,
];

/// `Report.get_permission_log_options`: `{"fields": ["roles"]}`.
pub const PERMISSION_LOG_FIELDS: &[&str] = &["roles"];

/// Cakupan K-1.
const REPORT_BUILDER: &str = "Report Builder";

/// Controller Report sempit.
pub struct ReportController;

/// Daftarkan Report `Ported` di registri bawaan (M4-D18, S9).
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(ReportController));
}

impl DocController for ReportController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::BeforeInsert => set_doctype_roles(ctx, st).await?,
                Event::Validate => validate(ctx, st).await?,
                Event::OnUpdate => on_update(ctx, st).await?,
                Event::OnTrash => on_trash(ctx, st).await?,
                other => {
                    return Err(FrappeError::internal(format!(
                        "ReportController tidak mengklaim {}",
                        other.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

/// `self.<field> == "<teks>"`.
fn field_is(st: &DocState, field: &str, text: &str) -> bool {
    matches!(st.doc.get(field), Some(Value::Str(s)) if s == text)
}

/// `getattr(frappe.local.conf, "developer_mode", 0) == 1` (`True == 1` dan `1.0 == 1` juga benar di Python).
fn developer_mode_is_one(ctx: &Ctx) -> bool {
    match ctx.site.config.get("developer_mode") {
        Some(Json::Bool(b)) => *b,
        Some(Json::Number(n)) => n.as_f64() == Some(1.0),
        _ => false,
    }
}

/// `ref_doctype` sebagai nama DocType (string tidak kosong); selain itu D-4.
fn ref_doctype(st: &DocState, step: &str) -> FrappeResult<String> {
    match st.doc.get("ref_doctype") {
        Some(Value::Str(s)) if !s.is_empty() => Ok(s.clone()),
        other => {
            // STUB S-DESK-04: Report dengan `ref_doctype` kosong atau bukan str (`frappe.get_meta`/`get_value`
            // dengan nilai itu) di luar controller Report sempit (K-1).
            Err(FrappeError::not_implemented(format!(
                "Report.{step} dengan ref_doctype {}",
                other.map_or("None", pyval::py_type_name)
            )))
        }
    }
}

/// `@frappe.whitelist() Report.set_doctype_roles` (dipanggil `before_insert`): tanpa `roles` dan `is_standard ==
/// "No"`, roles = role DocPerm permlevel 0 DocType rujukan (`meta.permissions`: Custom DocPerm bila ada, urut meta),
/// kecuali DocType tabel.
async fn set_doctype_roles(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let has_roles = st.doc.children.get("roles").is_some_and(|r| !r.is_empty());
    if has_roles || !field_is(st, "is_standard", "No") {
        return Ok(());
    }
    let ref_dt = ref_doctype(st, "set_doctype_roles")?;
    let meta = karat_meta::get_meta(ctx, &ref_dt).await?;
    if meta.istable() {
        return Ok(());
    }
    let roles: Vec<Json> = meta
        .permissions
        .iter()
        .filter(|p| {
            p.get("permlevel")
                .is_some_and(|l| pyval::py_eq(l, &Value::Int(0)))
        })
        .map(|p| {
            let role = p.get("role").map_or(Json::Null, Value::to_json);
            let mut row = Map::new();
            row.insert("role".to_owned(), role);
            Json::Object(row)
        })
        .collect();
    child::set_table(
        &mut st.doc,
        &st.metas,
        "roles",
        Value::Json(Json::Array(roles)),
    )
}

/// `Report.validate` (`report.py` 59-90) dalam cakupan K-1.
async fn validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    // `if not self.module: self.module = frappe.db.get_value("DocType", self.ref_doctype, "module")`.
    if !st.doc.get("module").is_some_and(pyval::truthy) {
        let ref_dt = ref_doctype(st, "validate")?;
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `module` FROM `tabDocType` WHERE `name` = ? LIMIT 1",
            &[Value::from(ref_dt.as_str())],
        )
        .await?;
        let module = rows
            .first()
            .and_then(|r| r.get("module"))
            .cloned()
            .unwrap_or(Value::Null);
        st.doc.set("module", module);
    }
    if !st.doc.get("is_standard").is_some_and(pyval::truthy) {
        let standard = ctx.user == "Administrator" && developer_mode_is_one(ctx);
        st.doc.set(
            "is_standard",
            Value::from(if standard { "Yes" } else { "No" }),
        );
    }
    if field_is(st, "is_standard", "No") {
        // `allow only script manager to edit scripts`.
        let builder_like = field_is(st, "report_type", REPORT_BUILDER)
            || field_is(st, "report_type", "Custom Report");
        if !builder_like {
            karat_perm::roles::only_for(ctx, &["Script Manager"], true).await?;
        }
        let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `is_standard` FROM `tabReport` WHERE `name` = ? ORDER BY `creation` DESC LIMIT 1",
            std::slice::from_ref(&name),
        )
        .await?;
        let stored_standard = rows
            .first()
            .and_then(|r| r.get("is_standard"))
            .is_some_and(|v| matches!(v, Value::Str(s) if s == "Yes"));
        if stored_standard {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "Cannot edit a standard report. Please duplicate and create a new report",
            ));
        }
    }
    if field_is(st, "is_standard", "Yes") {
        validate_standard_report(ctx)?;
        // STUB S-DESK-04: report standar di developer_mode (`letter_head = None`, `export_doc` ke berkas modul,
        // `create_report_py`) di luar controller Report sempit (K-1).
        return Err(FrappeError::not_implemented(
            "simpan Report standar (developer_mode)",
        ));
    }
    if !field_is(st, "report_type", REPORT_BUILDER) {
        // STUB S-DESK-04: Report selain Report Builder (Query/Script/Custom Report) di luar controller Report sempit
        // (K-1; controller Report penuh M6).
        let ty = st
            .doc
            .get("report_type")
            .map(pyval::cstr)
            .unwrap_or_default();
        return Err(FrappeError::not_implemented(format!(
            "simpan Report bertipe {ty:?}"
        )));
    }
    // `update_report_json`.
    if !st.doc.get("json").is_some_and(pyval::truthy) {
        st.doc.set("json", Value::from("{}"));
    }
    if st.has_value_changed("default_print_format") {
        validate_default_print_format(ctx, st).await?;
    }
    Ok(())
}

/// `Report.validate_standard_report`: hanya Administrator, dan hanya di developer_mode (di luar migrate, patch,
/// install, import; request selalu di luar itu).
fn validate_standard_report(ctx: &mut Ctx) -> FrappeResult<()> {
    if ctx.user != "Administrator" {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "Only Administrator can save a standard report. Please rename and save.",
        ));
    }
    if !developer_mode_nonzero(ctx) {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "Standard reports can only be created in developer mode.",
        ));
    }
    Ok(())
}

/// `cint(frappe.conf.developer_mode)` bukan 0.
fn developer_mode_nonzero(ctx: &Ctx) -> bool {
    let v = ctx
        .site
        .config
        .get("developer_mode")
        .map_or(Value::Null, pyval::from_json);
    karat_core::meta::value_cint(Some(&v)) != 0
}

/// `Report.validate_default_print_format`: Print Format harus untuk report ini, `print_format_for = Report`, aktif.
async fn validate_default_print_format(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let Some(pf) = st
        .doc
        .get("default_print_format")
        .filter(|v| pyval::truthy(v))
        .cloned()
    else {
        return Ok(());
    };
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `report`, `print_format_for`, `disabled` FROM `tabPrint Format` WHERE `name` = ? \
         ORDER BY `creation` DESC LIMIT 1",
        std::slice::from_ref(&pf),
    )
    .await?;
    let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    let valid = rows.first().is_some_and(|r| {
        r.get("report").is_some_and(|v| pyval::py_eq(v, &name))
            && matches!(r.get("print_format_for"), Some(Value::Str(s)) if s == "Report")
            && !r.get("disabled").is_some_and(pyval::truthy)
    });
    if !valid {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "Selected Print Format is invalid for this Report.",
        ));
    }
    Ok(())
}

/// `Report.on_update` (`export_doc`: hanya report standar di developer_mode) lalu efek `clear_cache`.
async fn on_update(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if field_is(st, "is_standard", "Yes") && ctx.site.config.truthy("developer_mode") {
        // STUB S-DESK-04: `export_to_files`/`create_report_py` report standar (developer_mode) di luar K-1.
        return Err(FrappeError::not_implemented("ekspor Report standar"));
    }
    clear_cache(ctx).await
}

/// `Report.on_trash`: report standar ditolak di luar developer_mode, lalu `page.py:delete_custom_role("report",
/// name)`, lalu efek `clear_cache` (lihat dokumentasi modul).
async fn on_trash(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if field_is(st, "is_standard", "Yes") {
        if !developer_mode_nonzero(ctx) {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "You are not allowed to delete Standard Report",
            ));
        }
        // STUB S-DESK-04: hapus report standar di developer_mode (`delete_report_folder` setelah commit).
        return Err(FrappeError::not_implemented(
            "hapus Report standar (developer_mode)",
        ));
    }
    let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabCustom Role` WHERE `report` = ? ORDER BY `creation` DESC LIMIT 1",
        std::slice::from_ref(&name),
    )
    .await?;
    if let Some(role) = rows
        .first()
        .and_then(|r| r.get("name"))
        .filter(|v| pyval::truthy(v))
        .cloned()
    {
        // `frappe.delete_doc("Custom Role", name)`: controller Custom Role belum di-port (D-4 S-DOC-12 lewat
        // `guard::check_status`).
        crate::delete::delete_doc(
            ctx,
            "Custom Role",
            &role,
            &crate::delete::DeleteOpts::default(),
        )
        .await?;
    }
    clear_cache(ctx).await
}

/// `Report.clear_cache`: `update_report_cache` (`frappe.cache.delete_key("bootinfo")`).
async fn clear_cache(ctx: &mut Ctx) -> FrappeResult<()> {
    ctx.site.cache.delete(&["bootinfo"]).await?;
    Ok(())
}

/// Titik panggil `doc_events.rs:make_perm_log` untuk Report (`permission_log.py:make_perm_log`):
/// `get_permission_log_options` -> [`PERMISSION_LOG_FIELDS`]; `_no_perm_log` (atribut dokumen, juga key klien)
/// melewati log.
pub async fn make_perm_log(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if dispatch::doc_flag(st, "_no_perm_log") {
        return Ok(());
    }
    insert_perm_log(ctx, st, PERMISSION_LOG_FIELDS).await
}

/// `permission_log.py:insert_perm_log(doc, doc.get_doc_before_save(), fields=fields)` (tanpa `for_doctype`/
/// `for_document`): status `Updated` bila ada dokumen lama, `Added` saat insert, selain itu `Removed`; Permission Log
/// disisipkan `db_insert` (tanpa lifecycle) dengan `changes = frappe.as_json({"from": .., "to": ..}, indent=0)`.
pub async fn insert_perm_log(ctx: &mut Ctx, st: &DocState, fields: &[&str]) -> FrappeResult<()> {
    let (current, previous) = get_changes(st, fields)?;
    if previous.is_empty() && current.is_empty() {
        return Ok(());
    }
    let status = if st.doc_before_save.is_some() {
        "Updated"
    } else if st.flags.in_insert {
        "Added"
    } else {
        "Removed"
    };
    let mut payload = Map::new();
    payload.insert("from".to_owned(), Json::Object(previous));
    payload.insert("to".to_owned(), Json::Object(current));
    let changes = as_json_indent0(&Json::Object(payload));
    let user = Value::from(ctx.user.as_str());
    let mut values = IndexMap::new();
    values.insert("owner".to_owned(), user.clone());
    values.insert("changed_by".to_owned(), user);
    values.insert("reference_type".to_owned(), Value::Null);
    values.insert("reference".to_owned(), Value::Null);
    values.insert(
        "for_doctype".to_owned(),
        Value::from(st.doc.doctype.as_str()),
    );
    values.insert(
        "for_document".to_owned(),
        st.doc.get("name").cloned().unwrap_or(Value::Null),
    );
    values.insert("status".to_owned(), Value::from(status));
    values.insert("changes".to_owned(), Value::Str(changes));
    let mut log = DocState::from_values(ctx, "Permission Log", values).await?;
    let meta = log.metas.parent.clone();
    // `db_insert` -> `naming.set_new_name(doc)`: `before_naming`, `autoname`, lalu hash.
    dispatch::run_method(ctx, &mut log, Event::BeforeNaming).await?;
    dispatch::run_method(ctx, &mut log, Event::Autoname).await?;
    db::db_insert(ctx, &mut log.doc, &meta).await
}

/// `frappe.as_json(obj, indent=0)`: keluaran `indent=1` tanpa spasi indentasi. Aman karena `ensure_ascii` menulis
/// baris baru di dalam string sebagai `\n`, jadi setiap awal baris adalah indentasi encoder.
pub fn as_json_indent0(v: &Json) -> String {
    karat_core::json::as_json(v)
        .split('\n')
        .map(|line| line.trim_start_matches(' '))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `permission_log.py:get_changes(doc, doc_before_save, fields)`: `(current, previous)`.
fn get_changes(
    st: &DocState,
    fields: &[&str],
) -> FrappeResult<(Map<String, Json>, Map<String, Json>)> {
    let current = filtered_changes(&st.doc, &st.metas, fields)?;
    let Some(before) = st.doc_before_save.as_ref() else {
        let empty: Map<String, Json> = current
            .keys()
            .map(|k| (k.clone(), Json::String(String::new())))
            .collect();
        return Ok(if st.flags.in_insert {
            (current, empty)
        } else {
            (empty, current)
        });
    };
    let previous = filtered_changes(before, &st.metas, fields)?;
    get_changes_diff(current, &previous)
}

/// `doc.as_dict(no_default_fields=True, no_child_table_fields=True, no_private_properties=True)` lalu
/// `get_filtered_changes(changes, fields)` untuk `fields` berupa nama field (bukan dict child).
fn filtered_changes(
    doc: &Document,
    metas: &Metas,
    fields: &[&str],
) -> FrappeResult<Map<String, Json>> {
    let meta = metas.meta_of(&doc.doctype)?;
    let mut out = Map::new();
    for &f in fields {
        let is_table = meta
            .get_field(f)
            .is_some_and(|df| karat_core::model::TABLE_FIELDS.contains(&df.fieldtype()));
        let value = if is_table {
            let mut rows = Vec::new();
            for row in doc.children.get(f).map_or(&[][..], Vec::as_slice) {
                rows.push(Json::Object(child_row_dict(row, metas)?));
            }
            Json::Array(rows)
        } else if DEFAULT_FIELDS.contains(&f) || CHILD_TABLE_FIELDS.contains(&f) {
            Json::Null
        } else {
            doc.get(f).map_or(Json::Null, Value::to_json)
        };
        out.insert(f.to_owned(), value);
    }
    Ok(out)
}

/// `child.as_dict(no_default_fields=True, no_child_table_fields=True)` (properti privat child tetap ikut bila
/// truthy: `no_private_properties` tidak diteruskan ke child).
fn child_row_dict(row: &Document, metas: &Metas) -> FrappeResult<Map<String, Json>> {
    let mut d = as_dict(row, metas, AsDict::default())?;
    for k in DEFAULT_FIELDS.iter().chain(CHILD_TABLE_FIELDS.iter()) {
        d.shift_remove(*k);
    }
    Ok(d)
}

/// Kunci pembanding `frozenset(row.items())` (urutan key tidak berpengaruh).
fn row_key(row: &Json) -> FrappeResult<Vec<(String, String)>> {
    let Json::Object(m) = row else {
        return Ok(vec![(String::new(), row.to_string())]);
    };
    let mut key = Vec::with_capacity(m.len());
    for (k, v) in m {
        if let Json::Array(_) | Json::Object(_) = v {
            let t = if v.is_array() { "list" } else { "dict" };
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!("unhashable type: '{t}'"),
            ));
        }
        key.push((k.clone(), v.to_string()));
    }
    key.sort();
    Ok(key)
}

/// Baris `rows` yang kuncinya tidak ada di `other` (selisih himpunan; baris ganda satu kali, urutan kemunculan.
/// Upstream mengiterasi `set` sehingga urutan beberapa baris bergantung hash seed proses).
fn rows_minus(rows: &[Json], other: &[Json]) -> FrappeResult<Vec<Json>> {
    let other_keys = other
        .iter()
        .map(row_key)
        .collect::<FrappeResult<Vec<_>>>()?;
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for row in rows {
        let key = row_key(row)?;
        if other_keys.contains(&key) || seen.contains(&key) {
            continue;
        }
        seen.push(key);
        out.push(row.clone());
    }
    Ok(out)
}

/// `permission_log.py:get_changes_diff(current_changes, previous_changes)`.
fn get_changes_diff(
    current: Map<String, Json>,
    previous: &Map<String, Json>,
) -> FrappeResult<(Map<String, Json>, Map<String, Json>)> {
    let mut current_values = Map::new();
    let mut previous_values = Map::new();
    for (k, mut current_val) in current {
        if let Json::Array(cur_rows) = &current_val {
            let prev_rows = match previous.get(&k) {
                Some(Json::Array(p)) => p.clone(),
                other => {
                    return Err(FrappeError::new(
                        ExcType::TypeError,
                        format!(
                            "'{}' object is not iterable",
                            other.map_or("NoneType", json_type_name)
                        ),
                    ));
                }
            };
            let added = rows_minus(cur_rows, &prev_rows)?;
            let removed = rows_minus(&prev_rows, cur_rows)?;
            if added.is_empty() && removed.is_empty() {
                continue;
            }
            previous_values.insert(k.clone(), Json::Array(removed));
            current_val = Json::Array(added);
        } else if previous.get(&k) == Some(&current_val) {
            continue;
        }
        if !previous_values.contains_key(&k) {
            let prev = previous
                .get(&k)
                .cloned()
                .ok_or_else(|| FrappeError::new(ExcType::KeyError, format!("'{k}'")))?;
            previous_values.insert(k.clone(), prev);
        }
        current_values.insert(k, current_val);
    }
    Ok((current_values, previous_values))
}

/// Nama tipe Python nilai JSON.
fn json_type_name(v: &Json) -> &'static str {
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn obj(v: Json) -> Map<String, Json> {
        match v {
            Json::Object(m) => m,
            _ => Map::new(),
        }
    }

    /// Bentuk `changes` oracle (`frappe.as_json(..., indent=0)`, bench console 12 Des 2026).
    #[test]
    fn as_json_indent0_seperti_oracle() {
        let v = json!({"to": {"roles": [{"role": "System Manager"}, {"role": "KT User"}]}, "from": {"roles": ""}});
        assert_eq!(
            as_json_indent0(&v),
            "{\n\"from\": {\n\"roles\": \"\"\n},\n\"to\": {\n\"roles\": [\n{\n\"role\": \"System Manager\"\n},\n{\n\"role\": \"KT User\"\n}\n]\n}\n}"
        );
        assert_eq!(
            as_json_indent0(&json!({"from": {"roles": ""}, "to": {"roles": []}})),
            "{\n\"from\": {\n\"roles\": \"\"\n},\n\"to\": {\n\"roles\": []\n}\n}"
        );
        // Spasi di dalam string dan karakter non-ASCII tidak tersentuh.
        assert_eq!(
            as_json_indent0(&json!({"a": "  x\ny é"})),
            "{\n\"a\": \"  x\\ny \\u00e9\"\n}"
        );
    }

    #[test]
    fn selisih_roles_seperti_get_changes_diff() {
        let cur = obj(json!({"roles": [{"role": "A"}, {"role": "B"}]}));
        let prev = obj(json!({"roles": [{"role": "B"}, {"role": "A"}]}));
        let (c, p) = get_changes_diff(cur, &prev).unwrap_or_default();
        assert!(c.is_empty() && p.is_empty());
        let cur = obj(json!({"roles": [{"role": "A"}, {"role": "C"}]}));
        let prev = obj(json!({"roles": [{"role": "A"}, {"role": "B"}]}));
        let (c, p) = get_changes_diff(cur, &prev).unwrap_or_default();
        assert_eq!(Json::Object(c), json!({"roles": [{"role": "C"}]}));
        assert_eq!(Json::Object(p), json!({"roles": [{"role": "B"}]}));
        // Field bukan tabel: sama -> dilewati; beda -> nilai lama apa adanya.
        let (c, p) =
            get_changes_diff(obj(json!({"x": 1})), &obj(json!({"x": 2}))).unwrap_or_default();
        assert_eq!(
            (Json::Object(c), Json::Object(p)),
            (json!({"x": 1}), json!({"x": 2}))
        );
        let (c, p) =
            get_changes_diff(obj(json!({"x": 1})), &obj(json!({"x": 1}))).unwrap_or_default();
        assert!(c.is_empty() && p.is_empty());
        // Nilai list di dalam baris: TypeError unhashable seperti frozenset.
        let err = get_changes_diff(obj(json!({"r": [{"a": [1]}]})), &obj(json!({"r": []})))
            .err()
            .map(|e| e.message);
        assert_eq!(err.as_deref(), Some("unhashable type: 'list'"));
    }

    #[test]
    fn baris_ganda_satu_kali() {
        let rows = vec![
            json!({"role": "A"}),
            json!({"role": "A"}),
            json!({"role": "B"}),
        ];
        let out = rows_minus(&rows, &[json!({"role": "B"})]).unwrap_or_default();
        assert_eq!(out, vec![json!({"role": "A"})]);
    }

    /// Ctx Administrator atas DB pribadi (`KARAT_TEST_SITES`, snapshot v4); None = dilewati.
    async fn db_ctx() -> Option<Ctx> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.ok()?;
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .ok()?;
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::for_test(
                "POST",
                "/api/method/frappe.desk.reportview.save_report",
                &[],
            ),
            Arc::new(karat_core::SystemClock),
            ss,
        );
        ctx.set_user("Administrator", Some("System User".into()));
        Some(ctx)
    }

    async fn perm_logs(ctx: &mut Ctx, name: &str) -> Vec<(String, String)> {
        karat_db::sql(
            &mut ctx.db,
            "SELECT `status`, `changes` FROM `tabPermission Log` WHERE `for_document` = ? ORDER BY `creation`",
            &[Value::from(name)],
        )
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|r| {
            let s = |k: &str| r.get(k).map(pyval::cstr).unwrap_or_default();
            (s("status"), s("changes"))
        })
        .collect()
    }

    /// `set_doctype_roles` (DocPerm permlevel 0 KT Simple: System Manager, KT User) dan Permission Log Report:
    /// `Added` saat insert, tanpa log bila roles sama, `Updated` untuk roles berubah, `Removed` saat hapus, dilewati
    /// `_no_perm_log`. `changes` sama dengan oracle (bench console ber-rollback, 12 Des 2026). Transaksi di-rollback.
    #[tokio::test]
    async fn perm_log_report_db() {
        let Some(mut ctx) = db_ctx().await else {
            eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
            return;
        };
        let name = "e2e-s09-perm-log";
        let mut st = DocState::new_doc(&mut ctx, DOCTYPE).await.unwrap();
        st.doc.set("name", Value::from(name));
        st.doc.set("report_name", Value::from(name));
        st.doc.set("ref_doctype", Value::from("KT Simple"));
        set_doctype_roles(&mut ctx, &mut st).await.unwrap();
        // Baris child sudah di-`db_insert` saat `on_update` (`__islocal` False).
        for row in st.doc.children.get_mut("roles").into_iter().flatten() {
            row.set("__islocal", Value::Int(0));
        }
        st.flags.in_insert = true;
        make_perm_log(&mut ctx, &st).await.unwrap();
        let added = "{\n\"from\": {\n\"roles\": \"\"\n},\n\"to\": {\n\"roles\": [\n{\n\"role\": \"System Manager\"\n},\n{\n\"role\": \"KT User\"\n}\n]\n}\n}";
        assert_eq!(
            perm_logs(&mut ctx, name).await,
            vec![("Added".into(), added.into())]
        );
        st.flags.in_insert = false;
        st.doc_before_save = Some(st.doc.clone());
        make_perm_log(&mut ctx, &st).await.unwrap();
        assert_eq!(perm_logs(&mut ctx, name).await.len(), 1);
        if let Some(rows) = st.doc.children.get_mut("roles") {
            rows.truncate(1);
        }
        make_perm_log(&mut ctx, &st).await.unwrap();
        let updated = "{\n\"from\": {\n\"roles\": [\n{\n\"role\": \"KT User\"\n}\n]\n},\n\"to\": {\n\"roles\": []\n}\n}";
        assert_eq!(
            perm_logs(&mut ctx, name).await[1],
            ("Updated".into(), updated.into())
        );
        st.doc_before_save = None;
        make_perm_log(&mut ctx, &st).await.unwrap();
        let removed = "{\n\"from\": {\n\"roles\": [\n{\n\"role\": \"System Manager\"\n}\n]\n},\n\"to\": {\n\"roles\": \"\"\n}\n}";
        assert_eq!(
            perm_logs(&mut ctx, name).await[2],
            ("Removed".into(), removed.into())
        );
        st.doc.set("_no_perm_log", Value::Int(1));
        make_perm_log(&mut ctx, &st).await.unwrap();
        assert_eq!(perm_logs(&mut ctx, name).await.len(), 3);
        // DocType tabel: tanpa roles.
        let mut child_report = DocState::new_doc(&mut ctx, DOCTYPE).await.unwrap();
        child_report.doc.set("ref_doctype", Value::from("KT Child"));
        set_doctype_roles(&mut ctx, &mut child_report)
            .await
            .unwrap();
        assert!(
            child_report
                .doc
                .children
                .get("roles")
                .is_none_or(Vec::is_empty)
        );
        ctx.db.rollback_and_chain().await.unwrap();
    }
}
