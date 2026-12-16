//! Controller Customize Form `Ported` (M5 S16, FR-DESK-8, M5-D10 e, M5-D11 d, DEV-48; ADR 0004 varian D+):
//! `frappe/custom/doctype/customize_form/customize_form.py`.
//!
//! Single tanpa data tersimpan: Desk mengirim dokumen lewat `run_doc_method` (`docs`), method mengisi ulang dokumen
//! itu, lalu `handler.py:run_doc_method` mengembalikannya di `docs` (`as_dict(no_nulls=True)`).
//!
//! | Method | Upstream |
//! | --- | --- |
//! | `on_update` | 101-103: hapus `tabSingles` Customize Form dan semua `tabCustomize Form Field` |
//! | [`fetch_to_customize`] | 105-124, `validate_doctype` 126-137, `load_properties` 139-160, `create_auto_repeat_custom_field_if_required` 162-185, `get_name_translation` 187-194, `clear_existing_doc` 220-230 |
//! | `save_customization` | 232-276, `set_property_setters*` 278-460, `update_custom_fields` 485-560, `make_property_setter` 562-599, `validate_fieldtype_change` 601-623, `validate_fieldtype_length` 625-651 |
//! | `reset_to_defaults` | 653-659, `reset_customization` 710-732 |
//! | `reset_layout` | 661-676 |
//! | `trim_table` | 678-689 (`model/meta.py:trim_table`) |
//!
//! DEV-48 (U5 K3): method yang menulis (`save_customization`, `reset_to_defaults`, `reset_layout`, `trim_table`)
//! menuntut `frappe.has_permission("Customize Form", "write", throw=True)` sebelum langkah pertama; upstream cukup
//! `read` dari `run_doc_method`. `label`/Translation (label tidak kosong atau Translation `doc_type` ada untuk
//! bahasa sesi) dijawab D-4 (STUB S-DESK-08) sebelum tulisan pertama.
//!
//! `self.check_length_for_fieldtypes` tidak pernah dipasang upstream: memperpendek `length` field standar atau
//! mengganti fieldtype ke tipe yang panjang `type_map`-nya lebih kecil melempar `AttributeError` (ditiru).

use super::custom_field::{
    allow_fieldtype_change, create_custom_field, keep_alnum_underscore, supports_translation,
};
use super::property_setter::{
    MakePs, PsFilters, delete_property_setter, make_property_setter as frappe_make_ps,
};
use super::{clear_cache_for, docfield_value, py_str, text};
use crate::DocState;
use crate::controller::{ControllerRegistry, DocController, DocMethod, Event};
use crate::delete::{DeleteOpts, delete_doc};
use crate::doctype_validate::{
    Row, check_email_append_to, get_fields_not_allowed_in_list_view,
    validate_autoincrement_autoname, validate_decimal_length, validate_fields_for_doctype,
    validate_series,
};
use crate::pyval::{cstr, py_eq, truthy};
use indexmap::IndexMap;
use karat_core::jobs::EnqueueRequest;
use karat_core::{
    BoxFuture, Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, MsgPrint, Value,
};
use karat_perm::HasPerm;
use serde_json::{Map, Value as Json};
use std::sync::Arc;

pub const DOCTYPE: &str = "Customize Form";

/// Child `fields`.
pub const FIELD_DOCTYPE: &str = "Customize Form Field";

/// Event yang diklaim (manifest Customize Form: `on_update`).
pub const EVENTS: &[Event] = &[Event::OnUpdate];

/// Job `frappe.utils.global_search.rebuild_for_doctype` (handler S9 di `karat-desk`).
pub const REBUILD_FOR_DOCTYPE: &str = "frappe.utils.global_search.rebuild_for_doctype";

/// `doctype_properties` (urutan dict upstream).
pub const DOCTYPE_PROPERTIES: &[(&str, &str)] = &[
    ("search_fields", "Data"),
    ("title_field", "Data"),
    ("image_field", "Data"),
    ("sort_field", "Data"),
    ("sort_order", "Data"),
    ("default_print_format", "Data"),
    ("hide_toolbar", "Check"),
    ("allow_copy", "Check"),
    ("istable", "Check"),
    ("quick_entry", "Check"),
    ("queue_in_background", "Check"),
    ("editable_grid", "Check"),
    ("max_attachments", "Int"),
    ("make_attachments_public", "Check"),
    ("protect_attached_files", "Check"),
    ("enable_upload_first_workflow", "Check"),
    ("track_changes", "Check"),
    ("track_views", "Check"),
    ("allow_auto_repeat", "Check"),
    ("allow_import", "Check"),
    ("allow_bulk_edit", "Check"),
    ("show_name_in_global_search", "Check"),
    ("show_preview_popup", "Check"),
    ("default_email_template", "Data"),
    ("email_append_to", "Check"),
    ("subject_field", "Data"),
    ("sender_field", "Data"),
    ("naming_rule", "Data"),
    ("autoname", "Data"),
    ("show_title_field_in_link", "Check"),
    ("is_calendar_and_gantt", "Check"),
    ("default_view", "Select"),
    ("force_re_route_to_default_view", "Check"),
    ("translated_doctype", "Check"),
    ("link_display_mode", "Select"),
    ("show_image_in_link", "Check"),
    ("grid_page_length", "Int"),
    ("rows_threshold_for_grid_search", "Int"),
];

/// `docfield_properties` (urutan dict upstream).
pub const DOCFIELD_PROPERTIES: &[(&str, &str)] = &[
    ("idx", "Int"),
    ("label", "Data"),
    ("fieldtype", "Select"),
    ("options", "Text"),
    ("sort_options", "Check"),
    ("fetch_from", "Small Text"),
    ("fetch_if_empty", "Check"),
    ("show_dashboard", "Check"),
    ("permlevel", "Int"),
    ("width", "Data"),
    ("print_width", "Data"),
    ("alignment", "Select"),
    ("non_negative", "Check"),
    ("reqd", "Check"),
    ("unique", "Check"),
    ("ignore_user_permissions", "Check"),
    ("in_list_view", "Check"),
    ("in_standard_filter", "Check"),
    ("in_global_search", "Check"),
    ("in_preview", "Check"),
    ("bold", "Check"),
    ("no_copy", "Check"),
    ("ignore_xss_filter", "Check"),
    ("hidden", "Check"),
    ("collapsible", "Check"),
    ("collapsible_depends_on", "Data"),
    ("print_hide", "Check"),
    ("print_hide_if_no_value", "Check"),
    ("report_hide", "Check"),
    ("in_import_template", "Check"),
    ("allow_on_submit", "Check"),
    ("translatable", "Check"),
    ("mandatory_depends_on", "Data"),
    ("read_only_depends_on", "Data"),
    ("depends_on", "Data"),
    ("description", "Text"),
    ("default", "Text"),
    ("precision", "Select"),
    ("read_only", "Check"),
    ("length", "Int"),
    ("columns", "Int"),
    ("remember_last_selected_value", "Check"),
    ("allow_bulk_edit", "Check"),
    ("auto_repeat", "Link"),
    ("allow_in_quick_entry", "Check"),
    ("hide_border", "Check"),
    ("hide_days", "Check"),
    ("hide_seconds", "Check"),
    ("is_virtual", "Check"),
    ("link_filters", "JSON"),
    ("placeholder", "Data"),
    ("button_color", "Select"),
    ("mask", "Check"),
    ("set_only_once", "Check"),
];

/// `doctype_link_properties`.
pub const DOCTYPE_LINK_PROPERTIES: &[(&str, &str)] = &[
    ("link_doctype", "Link"),
    ("link_fieldname", "Data"),
    ("group", "Data"),
    ("hidden", "Check"),
];

/// `doctype_action_properties`.
pub const DOCTYPE_ACTION_PROPERTIES: &[(&str, &str)] = &[
    ("label", "Link"),
    ("action_type", "Select"),
    ("action", "Small Text"),
    ("group", "Data"),
    ("hidden", "Check"),
];

/// `doctype_state_properties`.
pub const DOCTYPE_STATE_PROPERTIES: &[(&str, &str)] = &[("title", "Data"), ("color", "Select")];

/// `ALLOWED_FIELDTYPE_CHANGE`.
pub const ALLOWED_FIELDTYPE_CHANGE: &[&[&str]] = &[
    &["Currency", "Float", "Percent"],
    &["Small Text", "Data"],
    &["Text", "Data"],
    &["Text", "Text Editor", "Code", "Signature", "HTML Editor"],
    &["Data", "Select"],
    &["Text", "Small Text", "Long Text"],
    &["Text", "Data", "Barcode"],
    &["Code", "Geolocation"],
    &["Table", "Table MultiSelect"],
];

/// `ALLOWED_OPTIONS_CHANGE`.
pub const ALLOWED_OPTIONS_CHANGE: &[&str] = &["Read Only", "HTML", "Data"];

/// Method whitelisted kelas `CustomizeForm`.
const METHODS: &[(&str, DocMethod)] = &[
    ("fetch_to_customize", m_fetch_to_customize),
    ("save_customization", m_save_customization),
    ("reset_to_defaults", m_reset_to_defaults),
    ("reset_layout", m_reset_layout),
    ("trim_table", m_trim_table),
];

/// Controller Customize Form.
pub struct CustomizeFormController;

/// Daftarkan Customize Form `Ported` serta child DocType Link/Action/State `Plain` (kelas tanpa hook di manifest;
/// baris custom disimpan langsung oleh `set_property_setters_for_actions_and_links`).
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(CustomizeFormController));
    reg.plain("DocType Link")
        .plain("DocType Action")
        .plain("DocType State");
}

impl DocController for CustomizeFormController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    fn methods(&self) -> &'static [(&'static str, DocMethod)] {
        METHODS
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::OnUpdate => {
                    // `frappe.db.delete("Singles", {"doctype": "Customize Form"})`, `frappe.db.delete("Customize
                    // Form Field")`.
                    karat_db::sql(
                        &mut ctx.db,
                        "DELETE FROM `tabSingles` WHERE `doctype` = ?",
                        &[Value::from(DOCTYPE)],
                    )
                    .await?;
                    karat_db::sql(&mut ctx.db, "DELETE FROM `tabCustomize Form Field`", &[])
                        .await?;
                    let _ = st;
                }
                other => {
                    return Err(FrappeError::internal(format!(
                        "CustomizeFormController tidak mengklaim {}",
                        other.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

fn m_fetch_to_customize<'a>(
    ctx: &'a mut Ctx,
    st: &'a mut DocState,
    _args: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        fetch_to_customize(ctx, st).await?;
        Ok(None)
    })
}

fn m_save_customization<'a>(
    ctx: &'a mut Ctx,
    st: &'a mut DocState,
    _args: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        require_write(ctx).await?;
        save_customization(ctx, st).await?;
        Ok(None)
    })
}

fn m_reset_to_defaults<'a>(
    ctx: &'a mut Ctx,
    st: &'a mut DocState,
    _args: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        require_write(ctx).await?;
        let Some(dt) = doc_type(st) else {
            return Ok(None);
        };
        reset_customization(ctx, &dt).await?;
        fetch_to_customize(ctx, st).await?;
        Ok(None)
    })
}

fn m_reset_layout<'a>(
    ctx: &'a mut Ctx,
    st: &'a mut DocState,
    _args: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        require_write(ctx).await?;
        let Some(dt) = doc_type(st) else {
            return Ok(None);
        };
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `name` FROM `tabProperty Setter` WHERE `doc_type` = ? \
             AND `property` IN ('field_order', 'insert_after') ORDER BY `creation` DESC",
            &[Value::from(dt.as_str())],
        )
        .await?;
        let names: Vec<Value> = rows.iter().filter_map(|r| r.get("name").cloned()).collect();
        if names.is_empty() {
            return Ok(None);
        }
        let marks = vec!["?"; names.len()].join(", ");
        karat_db::sql(
            &mut ctx.db,
            &format!("DELETE FROM `tabProperty Setter` WHERE `name` IN ({marks})"),
            &names,
        )
        .await?;
        clear_cache_for(ctx, Some(&dt)).await?;
        fetch_to_customize(ctx, st).await?;
        Ok(None)
    })
}

fn m_trim_table<'a>(
    ctx: &'a mut Ctx,
    st: &'a mut DocState,
    _args: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        require_write(ctx).await?;
        let Some(dt) = doc_type(st) else {
            return Ok(None);
        };
        karat_meta::schema::trim_table(ctx, &dt, false).await?;
        fetch_to_customize(ctx, st).await?;
        Ok(None)
    })
}

/// DEV-48 (U5 K3): `frappe.has_permission("Customize Form", "write", throw=True)`.
async fn require_write(ctx: &mut Ctx) -> FrappeResult<()> {
    karat_perm::has_permission_or_throw(ctx, HasPerm::new(DOCTYPE, "write")).await?;
    Ok(())
}

/// `self.doc_type` bila truthy (`str()` untuk nilai bukan teks).
fn doc_type(st: &DocState) -> Option<String> {
    st.doc.get("doc_type").filter(|v| truthy(v)).map(cstr)
}

/// `is_standard_or_system_generated_field(df)`: `not df.get("is_custom_field") or df.get("is_system_generated")`.
fn standard_or_system(get: impl Fn(&str) -> Option<Value>) -> bool {
    !get("is_custom_field").is_some_and(|v| truthy(&v))
        || get("is_system_generated").is_some_and(|v| truthy(&v))
}

fn row_get(d: &Document) -> impl Fn(&str) -> Option<Value> + '_ {
    move |k| d.get(k).cloned()
}

fn meta_row_get(d: &karat_core::MetaRow) -> impl Fn(&str) -> Option<Value> + '_ {
    move |k| d.get(k).cloned()
}

/// Nilai `d.get(k)` (None -> `Value::Null`).
fn val(d: Option<&Value>) -> Value {
    d.cloned().unwrap_or(Value::Null)
}

/// `(x or "")` Python.
fn or_empty(v: &Value) -> Value {
    if truthy(v) {
        v.clone()
    } else {
        Value::Str(String::new())
    }
}

// --- fetch_to_customize ---

/// `get_name_translation()`: Translation `{source_text: doc_type, language: frappe.local.lang or "en"}`.
async fn name_translation(ctx: &mut Ctx, dt: &str) -> FrappeResult<Option<String>> {
    let lang = if ctx.lang.is_empty() {
        "en".to_owned()
    } else {
        ctx.lang.clone()
    };
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabTranslation` WHERE `source_text` = ? AND `language` = ? \
         ORDER BY `creation` DESC LIMIT 1",
        &[Value::from(dt), Value::Str(lang)],
    )
    .await?;
    Ok(rows.first().and_then(|r| r.get("name")).map(cstr))
}

/// `clear_existing_doc()`: semua kolom valid -> None, tabel -> `[]`, `doc_type` dipulihkan, `name = "Customize
/// Form"`.
fn clear_existing_doc(st: &mut DocState) {
    let doc_type = st.doc.get("doc_type").cloned();
    let meta = st.metas.parent.clone();
    for col in meta.valid_columns() {
        st.doc.set(&col, Value::Null);
    }
    for df in meta.table_fields(false) {
        if let Some(f) = df.fieldname() {
            st.doc.children.insert(f.to_owned(), Vec::new());
        }
    }
    st.doc.set("doc_type", doc_type.unwrap_or(Value::Null));
    st.doc.set("name", Value::from(DOCTYPE));
}

/// `BaseDocument._init_child(value, key)` untuk baris yang ditambahkan `self.append(key, value)`.
fn append_child(st: &mut DocState, key: &str, mut d: Document) {
    let parent = st.doc.get("name").cloned().unwrap_or(Value::Null);
    d.set("parent", parent);
    d.set("parenttype", Value::from(st.doc.doctype.as_str()));
    d.set("parentfield", Value::from(key));
    if matches!(d.get("docstatus"), None | Some(Value::Null)) {
        d.set("docstatus", Value::Int(0));
    }
    let rows = st.doc.children.entry(key.to_owned()).or_default();
    if !d.get("idx").is_some_and(truthy) {
        d.set("idx", Value::Int(rows.len() as i64 + 1));
    }
    if !d.get("name").is_some_and(truthy) {
        d.set("__islocal", Value::Int(1));
    }
    rows.push(d);
}

/// `fetch_to_customize()`: lihat dok modul.
pub async fn fetch_to_customize(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    clear_existing_doc(st);
    let Some(dt) = doc_type(st) else {
        return Ok(());
    };
    let meta = karat_meta::get_meta_uncached(ctx, &dt).await?;
    // validate_doctype(meta)
    if karat_core::model::CORE_DOCTYPES.contains(&dt.as_str()) {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "Core DocTypes cannot be customized.",
        ));
    }
    if meta.issingle() {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "Single DocTypes cannot be customized.",
        ));
    }
    if meta.custom() {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "Only standard DocTypes are allowed to be customized from Customize Form.",
        ));
    }
    // load_properties(meta)
    for (prop, _) in DOCTYPE_PROPERTIES {
        st.doc.set(*prop, val(meta.get(prop)));
    }
    for d in &meta.fields {
        let mut row = Document::new(FIELD_DOCTYPE);
        row.set("fieldname", val(d.get("fieldname")));
        row.set("is_custom_field", val(d.get("is_custom_field")));
        row.set("is_system_generated", val(d.get("is_system_generated")));
        row.set("name", val(d.get("name")));
        for (prop, _) in DOCFIELD_PROPERTIES {
            row.set(*prop, val(d.get(prop)));
        }
        append_child(st, "fields", row);
    }
    for (key, rows) in [
        ("links", &meta.links),
        ("actions", &meta.actions),
        ("states", &meta.states),
    ] {
        for r in rows.iter() {
            let mut d = Document::new(r.doctype.clone());
            d.fields = r.values.clone();
            append_child(st, key, d);
        }
    }
    // Label dari Translation (S-DESK-08).
    if name_translation(ctx, &dt).await?.is_some() {
        // STUB S-DESK-08: Translation nama DocType (label Customize Form) belum di-port.
        return Err(FrappeError::not_implemented(format!(
            "Customize Form label/Translation {dt}"
        )));
    }
    st.doc.set("label", Value::Str(String::new()));
    // create_auto_repeat_custom_field_if_required(meta)
    if st.doc.get("allow_auto_repeat").is_some_and(truthy)
        && !meta
            .fields
            .iter()
            .any(|f| f.fieldname() == Some("auto_repeat"))
    {
        let insert_after = st
            .doc
            .children
            .get("fields")
            .and_then(|r| r.last())
            .map(|r| val(r.get("fieldname")))
            .unwrap_or(Value::Null);
        let mut df: IndexMap<String, Value> = IndexMap::new();
        df.insert("fieldname".into(), Value::from("auto_repeat"));
        df.insert("label".into(), Value::from("Auto Repeat"));
        df.insert("fieldtype".into(), Value::from("Link"));
        df.insert("options".into(), Value::from("Auto Repeat"));
        df.insert("insert_after".into(), insert_after);
        df.insert("read_only".into(), Value::Int(1));
        df.insert("no_copy".into(), Value::Int(1));
        df.insert("print_hide".into(), Value::Int(1));
        create_custom_field(ctx, &dt, df, false, true).await?;
    }
    Ok(())
}

// --- save_customization ---

/// Status `self.flags` selama `save_customization`.
#[derive(Debug, Default)]
struct SaveFlags {
    update_db: bool,
    rebuild_doctype_for_global_search: bool,
    field_order_unchanged: bool,
}

/// Fieldname baris `fields` (None bila bukan teks).
fn row_fieldnames(st: &DocState) -> Vec<Option<String>> {
    st.doc
        .children
        .get("fields")
        .map(|rows| {
            rows.iter()
                .map(|r| text(r.get("fieldname")).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// `save_customization()`.
pub async fn save_customization(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let Some(dt) = doc_type(st) else {
        return Ok(());
    };
    let autoname = text(st.doc.get("autoname")).map(str::to_owned);
    validate_series(ctx, &mut st.doc, autoname.as_deref(), Some(&dt)).await?;
    // Nilai balik diabaikan seperti upstream (`save_customization` 238): untuk Customize Form
    // `doctype.py:validate_autoincrement_autoname` melempar "Cannot change to/from autoincrement autoname in Customize
    // Form" atau mengembalikan False, jadi `change_column_type` tidak pernah tercapai dari sini.
    validate_autoincrement_autoname(ctx, &st.doc, None).await?;
    // `set_name_translation()` (S-DESK-08) diperiksa sebelum tulisan pertama.
    let label_set = st.doc.get("label").is_some_and(truthy);
    if label_set || name_translation(ctx, &dt).await?.is_some() {
        // STUB S-DESK-08: label Customize Form menulis/menghapus Translation nama DocType.
        return Err(FrappeError::not_implemented(format!(
            "Customize Form label/Translation {dt}"
        )));
    }
    let fieldnames = row_fieldnames(st);
    let meta = karat_meta::get_meta(ctx, &dt).await?;
    let meta_fieldnames: Vec<Option<String>> = meta
        .fields
        .iter()
        .map(|f| f.fieldname().map(str::to_owned))
        .collect();
    let mut flags = SaveFlags {
        field_order_unchanged: fieldnames
            .iter()
            .filter(|f| meta_fieldnames.contains(f))
            .eq(meta_fieldnames.iter().filter(|f| fieldnames.contains(f))),
        ..SaveFlags::default()
    };
    update_custom_fields(ctx, st, &dt, &mut flags).await?;
    set_property_setters(ctx, st, &dt, &mut flags).await?;
    validate_fields_for_doctype(ctx, &dt).await?;
    check_email_append_to(&mut st.doc).map_err(|f| f.into_error(ctx))?;
    if flags.update_db
        && let Err(e) = karat_meta::schema::updatedb(ctx, &dt).await
    {
        // `frappe.db.is_db_table_size_limit(e)`: `ER.TOO_BIG_ROWSIZE` (1118).
        if e.message.starts_with("(1118,") {
            return Err(ctx.throw_with(
                MsgPrint::new(
                    "You have hit the row size limit on database table: <a href='https://docs.erpnext.com/docs/v14/\
                     user/manual/en/customize-erpnext/articles/maximum-number-of-fields-in-a-form'>Maximum Number \
                     of Fields in a Form</a>",
                )
                .raise(ExcType::ValidationError)
                .indicator("red")
                .title("Database Table Row Size Limit"),
            ));
        }
        return Err(e);
    }
    if !st.doc.get("hide_success").is_some_and(truthy) {
        ctx.msgprint(MsgPrint::new(format!("{dt} updated")).alert())?;
    }
    clear_cache_for(ctx, Some(&dt)).await?;
    fetch_to_customize(ctx, st).await?;
    if flags.rebuild_doctype_for_global_search {
        let mut job = EnqueueRequest::new(REBUILD_FOR_DOCTYPE);
        job.enqueue_after_commit = true;
        job.kwargs
            .insert("doctype".into(), Json::String(dt.clone()));
        ctx.enqueue(job).await?;
    }
    Ok(())
}

/// `update_custom_fields()`.
async fn update_custom_fields(
    ctx: &mut Ctx,
    st: &mut DocState,
    dt: &str,
    flags: &mut SaveFlags,
) -> FrappeResult<()> {
    let n = st.doc.children.get("fields").map_or(0, Vec::len);
    for i in 0..n {
        let Some(df) = st
            .doc
            .children
            .get("fields")
            .and_then(|r| r.get(i))
            .cloned()
        else {
            continue;
        };
        if standard_or_system(row_get(&df)) {
            continue;
        }
        let fieldname = val(df.get("fieldname"));
        let exists = custom_field_exists(ctx, dt, &fieldname).await?;
        if !exists {
            add_custom_field(ctx, st, dt, i, flags).await?;
            flags.update_db = true;
        } else {
            update_in_custom_field(ctx, st, dt, i, flags).await?;
        }
    }
    delete_custom_fields(ctx, st, dt).await
}

/// `frappe.db.exists("Custom Field", {"dt": dt, "fieldname": fieldname})` (None -> `IS NULL`).
async fn custom_field_exists(ctx: &mut Ctx, dt: &str, fieldname: &Value) -> FrappeResult<bool> {
    let rows = if matches!(fieldname, Value::Null) {
        karat_db::sql(
            &mut ctx.db,
            "SELECT `name` FROM `tabCustom Field` WHERE `dt` = ? AND `fieldname` IS NULL LIMIT 1",
            &[Value::from(dt)],
        )
        .await?
    } else {
        karat_db::sql(
            &mut ctx.db,
            "SELECT `name` FROM `tabCustom Field` WHERE `dt` = ? AND `fieldname` = ? LIMIT 1",
            &[Value::from(dt), fieldname.clone()],
        )
        .await?
    };
    Ok(!rows.is_empty())
}

/// Fieldname baris `fields[i]`.
fn fieldname_at(st: &DocState, i: usize) -> Value {
    st.doc
        .children
        .get("fields")
        .and_then(|r| r.get(i))
        .map_or(Value::Null, |r| val(r.get("fieldname")))
}

/// `add_custom_field(df, i)`.
async fn add_custom_field(
    ctx: &mut Ctx,
    st: &mut DocState,
    dt: &str,
    i: usize,
    flags: &mut SaveFlags,
) -> FrappeResult<()> {
    let Some(df) = st
        .doc
        .children
        .get("fields")
        .and_then(|r| r.get(i))
        .cloned()
    else {
        return Ok(());
    };
    let mut d = DocState::new_doc(ctx, super::custom_field::DOCTYPE).await?;
    d.doc.set("dt", Value::from(dt));
    for (prop, _) in DOCFIELD_PROPERTIES {
        d.doc.set(*prop, val(df.get(prop)));
    }
    if let Some(f) = text(df.get("fieldname")).filter(|f| f.starts_with("custom_")) {
        d.doc.set("fieldname", Value::Str(keep_alnum_underscore(f)));
    }
    if i != 0 {
        d.doc.set("insert_after", fieldname_at(st, i - 1));
    }
    d.doc.set("idx", Value::Int(i as i64));
    crate::lifecycle::insert(ctx, &mut d).await?;
    let new_fieldname = val(d.doc.get("fieldname"));
    if let Some(row) = st.doc.children.get_mut("fields").and_then(|r| r.get_mut(i)) {
        row.set("fieldname", new_fieldname);
    }
    if df.get("in_global_search").is_some_and(truthy) {
        flags.rebuild_doctype_for_global_search = true;
    }
    Ok(())
}

/// `update_in_custom_field(df, i)`.
async fn update_in_custom_field(
    ctx: &mut Ctx,
    st: &mut DocState,
    dt: &str,
    i: usize,
    flags: &mut SaveFlags,
) -> FrappeResult<()> {
    let Some(df) = st
        .doc
        .children
        .get("fields")
        .and_then(|r| r.get(i))
        .cloned()
    else {
        return Ok(());
    };
    let meta = karat_meta::get_meta(ctx, dt).await?;
    let fieldname = text(df.get("fieldname")).map(str::to_owned);
    let Some(meta_df) = meta
        .fields
        .iter()
        .find(|f| f.fieldname().map(str::to_owned) == fieldname)
        .cloned()
    else {
        return Ok(());
    };
    if standard_or_system(meta_row_get(&meta_df)) {
        return Ok(());
    }
    let cf_name = meta_df.name().unwrap_or_default().to_owned();
    let Some(loaded) =
        crate::load::get_doc(ctx, super::custom_field::DOCTYPE, &cf_name, false).await?
    else {
        return Err(crate::load::not_found(
            ctx,
            super::custom_field::DOCTYPE,
            &cf_name,
        ));
    };
    let mut cf = loaded.doc;
    let cf_meta = loaded.metas.parent.clone();
    validate_decimal_length(&df.fields, Some(&cf.fields)).map_err(|f| f.into_error(ctx))?;
    let mut changed = false;
    for (prop, _) in DOCFIELD_PROPERTIES {
        let new = val(df.get(prop));
        if !py_eq(&new, &val(cf.get(prop))) {
            if *prop == "fieldtype" {
                validate_fieldtype_change(ctx, &df, &val(meta_df.get(prop)), &new, flags)?;
            }
            if *prop == "in_global_search" {
                flags.rebuild_doctype_for_global_search = true;
            }
            cf.set(*prop, new);
            changed = true;
        }
    }
    if i != 0 {
        let insert_after = fieldname_at(st, i - 1);
        if !py_eq(&val(cf.get("insert_after")), &insert_after) {
            cf.set("insert_after", insert_after);
            cf.set("idx", Value::Int(i as i64));
            changed = true;
        }
    }
    if changed {
        crate::db::db_update(ctx, &cf, &cf_meta).await?;
        flags.update_db = true;
    }
    Ok(())
}

/// `delete_custom_fields()`: field meta yang tidak ada lagi di `self.fields` dan bukan field standar/sistem dihapus
/// lewat `frappe.delete_doc("Custom Field", df.name)` (izin `delete` user). Upstream mengiterasi `set` (urutan hash);
/// Karat memakai urutan meta.
async fn delete_custom_fields(ctx: &mut Ctx, st: &DocState, dt: &str) -> FrappeResult<()> {
    let meta = karat_meta::get_meta(ctx, dt).await?;
    let keep = row_fieldnames(st);
    let mut seen: Vec<Option<String>> = Vec::new();
    let mut to_delete: Vec<String> = Vec::new();
    for df in &meta.fields {
        let f = df.fieldname().map(str::to_owned);
        if keep.contains(&f) || seen.contains(&f) {
            continue;
        }
        seen.push(f.clone());
        // `meta.get("fields", {"fieldname": fieldname})[0]`.
        let Some(first) = meta
            .fields
            .iter()
            .find(|x| x.fieldname().map(str::to_owned) == f)
        else {
            continue;
        };
        if !standard_or_system(meta_row_get(first)) {
            to_delete.push(first.name().unwrap_or_default().to_owned());
        }
    }
    for name in to_delete {
        delete_doc(
            ctx,
            super::custom_field::DOCTYPE,
            &Value::Str(name),
            &DeleteOpts::default(),
        )
        .await?;
    }
    Ok(())
}

/// `validate_fieldtype_change(df, old_value, new_value)`.
fn validate_fieldtype_change(
    ctx: &mut Ctx,
    df: &Document,
    old: &Value,
    new: &Value,
    flags: &mut SaveFlags,
) -> FrappeResult<()> {
    if df.get("is_virtual").is_some_and(truthy) {
        return Ok(());
    }
    let old_s = cstr(old);
    let new_s = cstr(new);
    if allow_fieldtype_change(&old_s, &new_s) {
        let old_len = type_map_length(&old_s)?;
        let new_len = type_map_length(&new_s)?;
        if new_len != 0 && old_len > new_len {
            return Err(check_length_attr_error());
        }
        flags.update_db = true;
        return Ok(());
    }
    Err(ctx.throw(
        ExcType::ValidationError,
        format!(
            "Fieldtype cannot be changed from {} to {} in row {}",
            py_str(Some(old)),
            py_str(Some(new)),
            py_str(df.get("idx"))
        ),
    ))
}

/// `cint(frappe.db.type_map.get(fieldtype)[1])` (tipe tanpa entri -> `TypeError` subscript None).
fn type_map_length(fieldtype: &str) -> FrappeResult<i64> {
    match karat_db::schema::type_map::type_of(fieldtype) {
        Some((_, len)) => Ok(karat_core::pystr::cint_str(len)),
        None => Err(FrappeError::new(
            ExcType::TypeError,
            "'NoneType' object is not subscriptable",
        )),
    }
}

/// `self.check_length_for_fieldtypes.append(...)`: atribut tidak pernah dipasang upstream.
fn check_length_attr_error() -> FrappeError {
    FrappeError::new(
        ExcType::AttributeError,
        "'CustomizeForm' object has no attribute 'check_length_for_fieldtypes'",
    )
}

/// `set_property_setters()`.
async fn set_property_setters(
    ctx: &mut Ctx,
    st: &mut DocState,
    dt: &str,
    flags: &mut SaveFlags,
) -> FrappeResult<()> {
    let meta = karat_meta::get_meta(ctx, dt).await?;
    // set_property_setters_for_doctype(meta)
    if !py_eq(
        &val(st.doc.get("show_name_in_global_search")),
        &val(meta.get("show_name_in_global_search")),
    ) {
        flags.rebuild_doctype_for_global_search = true;
    }
    for (prop, prop_type) in DOCTYPE_PROPERTIES {
        let v = val(st.doc.get(prop));
        if !py_eq(&v, &val(meta.get(prop))) {
            cf_make_property_setter(ctx, dt, prop, v, prop_type, None, None, None).await?;
        }
    }
    // docfield
    let rows: Vec<Document> = st.doc.children.get("fields").cloned().unwrap_or_default();
    for df in &rows {
        let fieldname = text(df.get("fieldname")).map(str::to_owned);
        let Some(meta_df) = meta
            .fields
            .iter()
            .find(|f| f.fieldname().map(str::to_owned) == fieldname)
        else {
            continue;
        };
        if !standard_or_system(meta_row_get(meta_df)) {
            continue;
        }
        set_property_setters_for_docfield(ctx, dt, &meta, df, meta_df, flags).await?;
    }
    set_property_setters_for_actions_and_links(ctx, st, dt).await?;
    let fresh = karat_meta::get_meta_uncached(ctx, dt).await?;
    set_property_setter_for_field_order(ctx, st, dt, &fresh, flags).await
}

/// `set_property_setters_for_docfield(meta, df, meta_df)`.
async fn set_property_setters_for_docfield(
    ctx: &mut Ctx,
    dt: &str,
    meta: &DocMeta,
    df: &Document,
    meta_df: &karat_core::MetaRow,
    flags: &mut SaveFlags,
) -> FrappeResult<()> {
    let old_row: Row = meta_df.values.clone();
    validate_decimal_length(&df.fields, Some(&old_row)).map_err(|f| f.into_error(ctx))?;
    let fieldname = val(df.get("fieldname"));
    for (prop, prop_type) in DOCFIELD_PROPERTIES {
        if *prop == "idx" {
            continue;
        }
        let new = val(df.get(prop));
        if py_eq(&or_empty(&new), &or_empty(&val(meta_df.get(prop)))) {
            continue;
        }
        if !allow_property_change(ctx, dt, meta, prop, meta_df, df, flags).await? {
            continue;
        }
        cf_make_property_setter(ctx, dt, prop, new, prop_type, Some(&fieldname), None, None)
            .await?;
    }
    Ok(())
}

/// `allow_property_change(prop, meta_df, df, meta)`.
async fn allow_property_change(
    ctx: &mut Ctx,
    dt: &str,
    meta: &DocMeta,
    prop: &str,
    meta_df: &karat_core::MetaRow,
    df: &Document,
    flags: &mut SaveFlags,
) -> FrappeResult<bool> {
    let cint = |v: Option<&Value>| karat_core::meta::value_cint(v);
    let fieldname = cstr(&val(df.get("fieldname")));
    let idx = py_str(df.get("idx"));
    let label = py_str(df.get("label"));
    match prop {
        "fieldtype" => {
            validate_fieldtype_change(ctx, df, &val(meta_df.get(prop)), &val(df.get(prop)), flags)?;
        }
        "length" => {
            let old_len = cint(meta_df.get(prop));
            let new_len = cint(df.get(prop));
            if new_len != 0 && old_len > new_len {
                return Err(check_length_attr_error());
            }
            flags.update_db = true;
        }
        "allow_on_submit" if df.get(prop).is_some_and(truthy) => {
            let v = docfield_value(ctx, dt, &fieldname, "allow_on_submit").await?;
            if !v.as_ref().is_some_and(truthy) {
                ctx.msgprint(MsgPrint::new(format!(
                    "Row {idx}: Not allowed to enable Allow on Submit for standard fields"
                )))?;
                return Ok(false);
            }
        }
        "reqd" => {
            let v = docfield_value(ctx, dt, &fieldname, "reqd").await?;
            let std_reqd = v.as_ref().is_some_and(|v| py_eq(v, &Value::Int(1)));
            if std_reqd && py_eq(&val(df.get(prop)), &Value::Int(0)) {
                ctx.msgprint(MsgPrint::new(format!(
                    "Row {idx}: Not allowed to disable Mandatory for standard fields"
                )))?;
                return Ok(false);
            }
        }
        "in_list_view"
            if df.get(prop).is_some_and(truthy)
                && get_fields_not_allowed_in_list_view(meta)
                    .contains(&text(df.get("fieldtype")).unwrap_or_default()) =>
        {
            ctx.msgprint(MsgPrint::new(format!(
                "'In List View' not allowed for type {} in row {idx}",
                py_str(df.get("fieldtype"))
            )))?;
            return Ok(false);
        }
        "precision"
            if cint(df.get("precision")) > 6
                && cint(df.get("precision")) > cint(meta_df.get("precision")) =>
        {
            flags.update_db = true;
        }
        "unique" => flags.update_db = true,
        "read_only" if cint(df.get("read_only")) == 0 => {
            let v = docfield_value(ctx, dt, &fieldname, "read_only").await?;
            if v.as_ref().is_some_and(|v| py_eq(v, &Value::Int(1))) {
                ctx.msgprint(MsgPrint::new(format!(
                    "You cannot unset 'Read Only' for field {label}"
                )))?;
                return Ok(false);
            }
        }
        "options"
            if !ALLOWED_OPTIONS_CHANGE.contains(&text(df.get("fieldtype")).unwrap_or_default()) =>
        {
            ctx.msgprint(MsgPrint::new(format!(
                "You can't set 'Options' for field {label}"
            )))?;
            return Ok(false);
        }
        "translatable" if !supports_translation(text(df.get("fieldtype")).unwrap_or_default()) => {
            ctx.msgprint(MsgPrint::new(format!(
                "You can't set 'Translatable' for field {label}"
            )))?;
            return Ok(false);
        }
        "in_global_search"
            if !py_eq(
                &val(df.get("in_global_search")),
                &val(meta_df.get("in_global_search")),
            ) =>
        {
            flags.rebuild_doctype_for_global_search = true;
        }
        "is_virtual"
            if py_eq(&val(meta_df.get("is_virtual")), &Value::Int(0))
                && py_eq(&val(df.get("is_virtual")), &Value::Int(1)) =>
        {
            ctx.msgprint(MsgPrint::new(format!(
                "You can't set standard field {} as virtual",
                super::bold(df.get("label"))
            )))?;
            return Ok(false);
        }
        _ => {}
    }
    Ok(true)
}

/// `CustomizeForm.make_property_setter(prop, value, property_type, fieldname=None, apply_on=None, row_name=None)`.
#[allow(clippy::too_many_arguments)]
async fn cf_make_property_setter(
    ctx: &mut Ctx,
    dt: &str,
    prop: &str,
    value: Value,
    property_type: &str,
    fieldname: Option<&Value>,
    apply_on: Option<&str>,
    row_name: Option<&Value>,
) -> FrappeResult<()> {
    let fieldname_s = fieldname.filter(|f| truthy(f)).map(cstr);
    let row_name_s = row_name.filter(|f| truthy(f)).map(cstr);
    let apply_on = apply_on.map(str::to_owned).unwrap_or_else(|| {
        if fieldname_s.is_some() {
            "DocField"
        } else {
            "DocType"
        }
        .to_owned()
    });
    let filters = PsFilters {
        doc_type: dt.to_owned(),
        property: Some(prop.to_owned()),
        field_name: fieldname_s.clone(),
        row_name: row_name_s.clone(),
        doctype_or_field: Some(apply_on.clone()),
    };
    delete_property_setter(ctx, &filters).await?;
    let existing = existing_property_value(ctx, dt, prop, fieldname_s.as_deref()).await?;
    if py_eq(&existing, &value) {
        return Ok(());
    }
    let mut args = MakePs::new(dt, prop, value);
    args.doctype_or_field = Some(apply_on);
    args.fieldname = fieldname_s;
    args.row_name = row_name_s;
    args.property_type = Some(property_type.to_owned());
    args.is_system_generated = false;
    frappe_make_ps(ctx, args).await
}

/// `get_existing_property_value(property_name, fieldname=None)`.
async fn existing_property_value(
    ctx: &mut Ctx,
    dt: &str,
    prop: &str,
    fieldname: Option<&str>,
) -> FrappeResult<Value> {
    if let Some(f) = fieldname {
        return Ok(docfield_value(ctx, dt, f, prop)
            .await?
            .unwrap_or(Value::Null));
    }
    let cols = karat_meta::schema::table_columns(ctx, "DocType").await?;
    if !cols.iter().any(|c| c == prop) {
        return Ok(Value::Null);
    }
    let col = karat_db::schema::validate_column_name(prop)?;
    let rows = karat_db::sql(
        &mut ctx.db,
        &format!("SELECT `{col}` AS v FROM `tabDocType` WHERE `name` = ? LIMIT 1"),
        &[Value::from(dt)],
    )
    .await?;
    Ok(rows
        .first()
        .and_then(|r| r.get("v").cloned())
        .unwrap_or(Value::Null))
}

/// `set_property_setters_for_actions_and_links(meta)`.
async fn set_property_setters_for_actions_and_links(
    ctx: &mut Ctx,
    st: &mut DocState,
    dt: &str,
) -> FrappeResult<()> {
    for (doctype, key, field_map) in [
        ("DocType Link", "links", DOCTYPE_LINK_PROPERTIES),
        ("DocType Action", "actions", DOCTYPE_ACTION_PROPERTIES),
        ("DocType State", "states", DOCTYPE_STATE_PROPERTIES),
    ] {
        let mut has_custom = false;
        let mut items: Vec<String> = Vec::new();
        let n = st.doc.children.get(key).map_or(0, Vec::len);
        for i in 0..n {
            let Some(row) = st.doc.children.get_mut(key).and_then(|r| r.get_mut(i)) else {
                continue;
            };
            row.set("idx", Value::Int(i as i64));
            let d = row.clone();
            let name = d.get("name").filter(|v| truthy(v)).map(cstr);
            let stored = match &name {
                Some(n) => crate::load::get_doc(ctx, doctype, n, false).await?,
                None => None,
            };
            match stored {
                Some(original) if !d.get("custom").is_some_and(truthy) => {
                    let row_name = val(d.get("name"));
                    for (prop, prop_type) in field_map {
                        let new = val(d.get(prop));
                        if !py_eq(&new, &val(original.doc.get(prop))) {
                            cf_make_property_setter(
                                ctx,
                                dt,
                                prop,
                                new,
                                prop_type,
                                None,
                                Some(doctype),
                                Some(&row_name),
                            )
                            .await?;
                        }
                    }
                    items.push(name.unwrap_or_default());
                }
                _ => {
                    // d.parent = doc_type; d.custom = 1; d.save(ignore_permissions=True)
                    let mut values: IndexMap<String, Value> = d.fields.clone();
                    values.insert("parent".into(), Value::from(dt));
                    values.insert("custom".into(), Value::Int(1));
                    let mut cst = DocState::from_values(ctx, doctype, values).await?;
                    cst.flags.ignore_permissions = true;
                    crate::lifecycle::save(ctx, &mut cst).await?;
                    has_custom = true;
                    let saved_name = val(cst.doc.get("name"));
                    if let Some(row) = st.doc.children.get_mut(key).and_then(|r| r.get_mut(i)) {
                        *row = cst.doc.clone();
                    }
                    items.push(cstr(&saved_name));
                }
            }
        }
        // update_order_property_setter(has_custom, fieldname)
        let property = format!("{key}_order");
        if has_custom {
            let names: Vec<Json> = st
                .doc
                .children
                .get(key)
                .map(|r| r.iter().map(|d| val(d.get("name")).to_json()).collect())
                .unwrap_or_default();
            let dumped = py_json_dumps(&Json::Array(names));
            cf_make_property_setter(
                ctx,
                dt,
                &property,
                Value::Str(dumped),
                "Small Text",
                None,
                None,
                None,
            )
            .await?;
        } else {
            let mut f = PsFilters::doctype(dt);
            f.property = Some(property);
            delete_property_setter(ctx, &f).await?;
        }
        // clear_removed_items(doctype, items)
        let table = karat_db::table_name(doctype);
        if items.is_empty() {
            karat_db::sql(
                &mut ctx.db,
                &format!("DELETE FROM `{table}` WHERE `parent` = ? AND `custom` = 1"),
                &[Value::from(dt)],
            )
            .await?;
        } else {
            let marks = vec!["?"; items.len()].join(", ");
            let mut params = vec![Value::from(dt)];
            params.extend(items.iter().map(|s| Value::from(s.as_str())));
            karat_db::sql(
                &mut ctx.db,
                &format!("DELETE FROM `{table}` WHERE `parent` = ? AND `custom` = 1 AND `name` NOT IN ({marks})"),
                &params,
            )
            .await?;
        }
    }
    Ok(())
}

/// `json.dumps(x)` Python bawaan (pemisah `", "` dan `": "`, `ensure_ascii=True`).
pub fn py_json_dumps(v: &Json) -> String {
    match v {
        Json::Array(a) => format!(
            "[{}]",
            a.iter().map(py_json_dumps).collect::<Vec<_>>().join(", ")
        ),
        Json::Object(o) => format!(
            "{{{}}}",
            o.iter()
                .map(|(k, v)| format!(
                    "{}: {}",
                    py_json_dumps(&Json::String(k.clone())),
                    py_json_dumps(v)
                ))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Json::String(s) => {
            let mut out = String::from("\"");
            for c in s.chars() {
                match c {
                    '"' => out.push_str("\\\""),
                    '\\' => out.push_str("\\\\"),
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\t' => out.push_str("\\t"),
                    '\u{8}' => out.push_str("\\b"),
                    '\u{c}' => out.push_str("\\f"),
                    c if (c as u32) < 0x20 || (c as u32) > 0x7e => {
                        let mut buf = [0u16; 2];
                        for u in c.encode_utf16(&mut buf) {
                            out.push_str(&format!("\\u{u:04x}"));
                        }
                    }
                    c => out.push(c),
                }
            }
            out.push('"');
            out
        }
        other => other.to_string(),
    }
}

/// `set_property_setter_for_field_order(meta)` dengan meta segar. `default_order` = fieldname `meta._fields` yang
/// bukan Custom Field: cached property itu terisi sebelum `sort_fields`, jadi urutannya urutan `idx` baris
/// `tabDocField`.
async fn set_property_setter_for_field_order(
    ctx: &mut Ctx,
    st: &DocState,
    dt: &str,
    meta: &DocMeta,
    flags: &SaveFlags,
) -> FrappeResult<()> {
    let new_order: Vec<Json> = row_fieldnames(st)
        .into_iter()
        .map(|f| f.map_or(Json::Null, Json::String))
        .collect();
    let existing = meta
        .get_str("field_order")
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `fieldname` FROM `tabDocField` WHERE `parent` = ? AND `parenttype` = 'DocType' \
         AND `parentfield` = 'fields' ORDER BY `idx` ASC",
        &[Value::from(meta.name.as_str())],
    )
    .await?;
    let mut default_order: Vec<Json> = Vec::new();
    for r in &rows {
        let f = r.get("fieldname").map_or(Json::Null, Value::to_json);
        // `dict` per fieldname: kunci ganda mempertahankan posisi pertama.
        if !default_order.contains(&f) {
            default_order.push(f);
        }
    }
    if new_order == default_order {
        if existing.is_some() {
            let mut f = PsFilters::doctype(dt);
            f.property = Some("field_order".to_owned());
            delete_property_setter(ctx, &f).await?;
        }
        return Ok(());
    }
    if let Some(e) = &existing {
        let parsed: Json = serde_json::from_str(e)
            .map_err(|err| FrappeError::new(ExcType::JSONDecodeError, err.to_string()))?;
        if Json::Array(new_order.clone()) == parsed {
            return Ok(());
        }
    }
    let meta_order: Vec<Json> = meta
        .fields
        .iter()
        .map(|f| {
            f.fieldname()
                .map_or(Json::Null, |s| Json::String(s.to_owned()))
        })
        .collect();
    if existing.is_none() && flags.field_order_unchanged && new_order == meta_order {
        return Ok(());
    }
    let mut args = MakePs::new(
        dt,
        "field_order",
        Value::Str(py_json_dumps(&Json::Array(new_order))),
    );
    args.doctype_or_field = Some("DocType".to_owned());
    args.is_system_generated = false;
    frappe_make_ps(ctx, args).await
}

/// `reset_customization(doctype)`: Property Setter non-sistem (selain `naming_series` dan `options`) dan Custom Field
/// non-sistem dihapus dengan `frappe.delete_doc` (izin `delete` user), lalu `frappe.clear_cache(doctype)`.
async fn reset_customization(ctx: &mut Ctx, dt: &str) -> FrappeResult<()> {
    let setters = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabProperty Setter` WHERE `doc_type` = ? \
         AND IFNULL(`field_name`, '') != 'naming_series' AND IFNULL(`property`, '') != 'options' \
         AND IFNULL(`is_system_generated`, 0) = 0 ORDER BY `creation` DESC",
        &[Value::from(dt)],
    )
    .await?;
    for name in setters.iter().filter_map(|r| r.get("name").cloned()) {
        delete_doc(
            ctx,
            super::property_setter::DOCTYPE,
            &name,
            &DeleteOpts::default(),
        )
        .await?;
    }
    let fields = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabCustom Field` WHERE `dt` = ? AND IFNULL(`is_system_generated`, 0) = 0 \
         ORDER BY `creation` DESC",
        &[Value::from(dt)],
    )
    .await?;
    for name in fields.iter().filter_map(|r| r.get("name").cloned()) {
        delete_doc(
            ctx,
            super::custom_field::DOCTYPE,
            &name,
            &DeleteOpts::default(),
        )
        .await?;
    }
    clear_cache_for(ctx, Some(dt)).await
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn json_dumps_seperti_python() {
        let v = serde_json::json!(["title", "custom_x", null, "é"]);
        assert_eq!(
            py_json_dumps(&v),
            "[\"title\", \"custom_x\", null, \"\\u00e9\"]"
        );
        assert_eq!(py_json_dumps(&serde_json::json!([])), "[]");
    }

    #[test]
    fn standar_atau_sistem() {
        let mut d = Document::new(FIELD_DOCTYPE);
        assert!(standard_or_system(row_get(&d)));
        d.set("is_custom_field", Value::Int(1));
        assert!(!standard_or_system(row_get(&d)));
        d.set("is_system_generated", Value::Int(1));
        assert!(standard_or_system(row_get(&d)));
    }

    #[test]
    fn panjang_type_map() {
        assert_eq!(type_map_length("Data").unwrap(), 140);
        assert_eq!(type_map_length("Text").unwrap(), 0);
        assert!(type_map_length("Section Break").is_err());
    }

    #[test]
    fn tabel_properti_sesuai_upstream() {
        assert_eq!(DOCTYPE_PROPERTIES.len(), 38);
        // `customize_form.py` 791-846: 54 kunci.
        assert_eq!(DOCFIELD_PROPERTIES.len(), 54);
        assert_eq!(DOCFIELD_PROPERTIES[0].0, "idx");
    }

    #[test]
    fn sidik_jari_upstream_dipin() {
        let m = crate::controller::core_manifest().expect("manifest");
        let e = m.get(DOCTYPE).expect("Customize Form di manifest");
        for (k, v) in [
            ("whitelisted:fetch_to_customize", "fc56c78e84ffc6e0"),
            ("whitelisted:reset_layout", "df248ad4605ea670"),
            ("whitelisted:reset_to_defaults", "4c715f7786571cbe"),
            ("whitelisted:save_customization", "e21641bed0a1665c"),
            ("whitelisted:trim_table", "49e27241145d11c2"),
            ("hook:on_update", "039b8fe2d9fff0b8"),
            ("module:get_orphaned_columns", "a3690195731957c2"),
            (
                "module:get_link_filters_from_doc_without_customisations",
                "60720ad563ec79c6",
            ),
            ("module:reset_customization", "d449ebb78020061b"),
            (
                "module:is_standard_or_system_generated_field",
                "124252a38108dd74",
            ),
        ] {
            assert_eq!(e.fingerprints.get(k).map(String::as_str), Some(v), "{k}");
        }
        let mut w = e.whitelisted.clone();
        w.sort();
        let mut ours: Vec<&str> = METHODS.iter().map(|(n, _)| *n).collect();
        ours.sort_unstable();
        assert_eq!(w, ours);
    }
}
