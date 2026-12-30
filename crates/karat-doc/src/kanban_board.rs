//! Kanban Board controller `Ported` (M6 s33, K-M6-115): `frappe/desk/doctype/kanban_board/kanban_board.py` (class
//! `KanbanBoard` and the functions `default_*`, v16.63.1). The whitelisted methods of that module are in
//! `karat-desk` (`kanban.rs`), the permissions `permission_query_conditions`/`has_permission` in
//! `karat_perm::hooks`. The children `Kanban Board Column`, `Kanban Board Field`, and `Kanban Board Group Field`
//! are `Plain` (classes without hooks).
//!
//! A standard board (`is_standard` Yes) in `developer_mode` writes or deletes files in the source app
//! (`export_board`, `remove_export`). Karat answers D-4 in `validate` and `on_trash`, before the document is
//! written (STUB S-DESK-13). Without `developer_mode` a standard board is rejected like upstream.

use crate::controller::{ControllerRegistry, DocController, Event};
use crate::{DocState, child, pyval};
use karat_core::messages::MsgPrint;
use karat_core::model::{is_no_value_fieldtype, is_table_fieldtype};
use karat_core::{BoxFuture, Ctx, DocMeta, ExcType, FrappeError, FrappeResult, MetaRow, Value};
use serde_json::{Value as Json, json};
use std::sync::Arc;

/// DocType name.
pub const DOCTYPE: &str = "Kanban Board";

/// Child tables of Kanban Board: `Document` classes without hooks.
pub const CHILDREN: [&str; 3] = [
    "Kanban Board Column",
    "Kanban Board Field",
    "Kanban Board Group Field",
];

/// Claimed events (Kanban Board manifest).
pub const EVENTS: &[Event] = &[
    Event::BeforeInsert,
    Event::Validate,
    Event::OnUpdate,
    Event::OnChange,
    Event::OnTrash,
    Event::BeforeRename,
];

/// `TITLE_FIELDTYPES`.
const TITLE_FIELDTYPES: [&str; 4] = ["Data", "Text", "Small Text", "Text Editor"];

/// The limit `fieldnames[:6]` of the default field lists.
const DEFAULT_FIELD_LIMIT: usize = 6;

/// The class `KanbanBoard`.
#[derive(Debug, Default)]
pub struct KanbanBoardController;

/// Register Kanban Board as `Ported` and its children as `Plain`.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(KanbanBoardController));
    for child in CHILDREN {
        reg.plain(child);
    }
}

impl DocController for KanbanBoardController {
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
                Event::BeforeInsert => before_insert(ctx, st).await?,
                Event::Validate => validate(ctx, st)?,
                // `on_update` only exports or removes the file of a standard board; its D-4 is in `validate`.
                Event::OnUpdate => {}
                Event::OnChange => on_change(ctx, st).await?,
                Event::OnTrash => on_trash(ctx, st)?,
                Event::BeforeRename => {
                    if is_standard(st.doc.get("is_standard")) {
                        return Err(ctx.throw(
                            ExcType::ValidationError,
                            "A standard Kanban Board cannot be renamed",
                        ));
                    }
                }
                other => {
                    return Err(FrappeError::internal(format!(
                        "KanbanBoardController does not claim {}",
                        other.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

/// `is_standard == "Yes"`.
fn is_standard(v: Option<&Value>) -> bool {
    v.and_then(pyval::as_str) == Some("Yes")
}

/// `self._was_standard()`.
fn was_standard(st: &DocState) -> bool {
    st.get_doc_before_save()
        .is_some_and(|before| is_standard(before.get("is_standard")))
}

/// Truthy document field (`if self.<field>`).
fn truthy(st: &DocState, field: &str) -> bool {
    st.doc.get(field).is_some_and(pyval::truthy)
}

/// `validate`: `validate_standard`, then `validate_column_name`.
fn validate(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let standard = is_standard(st.doc.get("is_standard"));
    let was = was_standard(st);
    if standard || was {
        validate_standard(ctx, st, standard, was)?;
    }
    let empty = st
        .doc
        .children
        .get("columns")
        .is_some_and(|rows| rows.iter().any(|c| !column_named(c)));
    if empty {
        // `frappe.msgprint(..., raise_exception=True)`: without the red indicator of `frappe.throw`.
        return Err(ctx
            .msgprint(MsgPrint::new("Column Name cannot be empty").raise(ExcType::ValidationError))
            .err()
            .unwrap_or_else(|| {
                FrappeError::new(ExcType::ValidationError, "Column Name cannot be empty")
            }));
    }
    // `on_update` (developer_mode, not an import): `export_board`, or `remove_export` for a board that is no longer
    // standard.
    if (standard || was) && ctx.site.config.truthy("developer_mode") && !ctx.flags.in_import {
        // STUB S-DESK-13: the file `doctype/<doctype>/kanban_board/<name>.json` of a standard board.
        return Err(FrappeError::not_implemented(
            "saving a standard Kanban Board (developer_mode)",
        ));
    }
    Ok(())
}

fn column_named(row: &karat_core::Document) -> bool {
    row.get("column_name").is_some_and(pyval::truthy)
}

/// `validate_standard`.
fn validate_standard(ctx: &mut Ctx, st: &DocState, standard: bool, was: bool) -> FrappeResult<()> {
    if !ctx.site.config.truthy("developer_mode") && !ctx.flags.in_migrate {
        return Err(ctx.throw(
            ExcType::PermissionError,
            "Standard Kanban Boards can only be changed in developer mode",
        ));
    }
    if !standard {
        return Ok(());
    }
    if !st.is_new() && !was {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "Only a new Kanban Board can be made standard",
        ));
    }
    if !truthy(st, "module") {
        return Err(ctx.throw(
            ExcType::MandatoryError,
            "Module is required for a standard Kanban Board",
        ));
    }
    if truthy(st, "private") {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "A standard Kanban Board cannot be private",
        ));
    }
    if !truthy(st, "use_kanban_v2") {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "A standard Kanban Board must use Kanban v2",
        ));
    }
    Ok(())
}

/// `on_change`: `frappe.clear_cache(doctype=reference_doctype)` and `clear_user_settings_cache(reference_doctype)`.
async fn on_change(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let dt = st
        .doc
        .get("reference_doctype")
        .filter(|v| !v.is_null())
        .map(pyval::cstr);
    crate::custom::clear_cache_for(ctx, dt.as_deref()).await?;
    // f-string `f"{doctype}::"`: None becomes `None::`.
    karat_meta::user_settings::clear_user_settings_cache(ctx, dt.as_deref().unwrap_or("None"))
        .await?;
    Ok(())
}

/// `on_trash`: a standard board may only be deleted in `developer_mode`, and its export file is removed too.
fn on_trash(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if ctx.flags.in_migrate || !is_standard(st.doc.get("is_standard")) {
        return Ok(());
    }
    if !ctx.site.config.truthy("developer_mode") {
        return Err(ctx.throw(
            ExcType::PermissionError,
            "Standard Kanban Boards can only be deleted in developer mode",
        ));
    }
    // STUB S-DESK-13: `remove_export` of the standard board file in the source app.
    Err(FrappeError::not_implemented(
        "deleting a standard Kanban Board (developer_mode)",
    ))
}

/// `before_insert`: a new board is always Kanban v2, and its empty fields are filled from the meta of the reference
/// DocType.
async fn before_insert(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if ctx.flags.in_import {
        return Ok(());
    }
    st.doc.set("use_kanban_v2", Value::Int(1));
    // `frappe.get_meta(None)` -> `DocType None not found` (also called without `reference_doctype`).
    let reference = st.doc.get("reference_doctype").cloned();
    let has_reference = reference.as_ref().is_some_and(pyval::truthy);
    let dt = match &reference {
        None | Some(Value::Null) => "None".to_owned(),
        Some(v) => pyval::cstr(v),
    };
    let meta = karat_meta::get_meta(ctx, &dt).await?;
    if has_reference {
        if !truthy(st, "title_field") {
            st.doc
                .set("title_field", Value::Str(default_title_field(&meta)));
        }
        if !truthy(st, "image_field") {
            st.doc.set(
                "image_field",
                default_image_field(&meta).map_or(Value::Null, Value::Str),
            );
        }
    }
    let tables = [
        ("card_fields", default_card_fieldnames(&meta)),
        ("preview_fields", default_preview_fieldnames(&meta)),
        // Without a fallback: an empty table hides the Group button.
        ("group_by_fields", default_group_by_fieldnames(&meta)),
    ];
    for (table, fieldnames) in tables {
        if has_reference {
            seed_field_table(st, &meta, table, &fieldnames)?;
        }
    }
    Ok(())
}

/// `_seed_field_table(tablefield, fieldnames)`: only empty tables; the title, image, and column fields of the board
/// are skipped.
fn seed_field_table(
    st: &mut DocState,
    meta: &DocMeta,
    table: &str,
    fieldnames: &[String],
) -> FrappeResult<()> {
    if st
        .doc
        .children
        .get(table)
        .is_some_and(|rows| !rows.is_empty())
    {
        return Ok(());
    }
    let skip: Vec<String> = ["field_name", "title_field", "image_field"]
        .iter()
        .filter_map(|f| st.doc.get(f).and_then(pyval::as_str).map(ToOwned::to_owned))
        .collect();
    for fieldname in fieldnames {
        if skip.contains(fieldname) {
            continue;
        }
        let label = match meta.get_field(fieldname) {
            Some(df) => df.get("label").map_or(Json::Null, Value::to_json),
            None => Json::String(fieldname.clone()),
        };
        child::append(
            &mut st.doc,
            &st.metas,
            table,
            Value::Json(json!({"fieldname": fieldname, "label": label})),
        )?;
    }
    Ok(())
}

/// `default_title_field(doctype)`: the `title_field` of the DocType when its type is text, the first visible text
/// field, or `name`.
pub fn default_title_field(meta: &DocMeta) -> String {
    let is_title = |df: &MetaRow| TITLE_FIELDTYPES.contains(&df.fieldtype());
    if let Some(title) = meta.get_str("title_field").filter(|t| !t.is_empty())
        && meta.get_field(title).is_some_and(is_title)
    {
        return title.to_owned();
    }
    meta.fields
        .iter()
        .filter(|df| is_title(df) && !df.truthy("hidden"))
        .find_map(|df| df.fieldname().filter(|f| !f.is_empty()))
        .unwrap_or("name")
        .to_owned()
}

/// `default_image_field(doctype)`.
pub fn default_image_field(meta: &DocMeta) -> Option<String> {
    if let Some(image) = meta.get_str("image_field").filter(|f| !f.is_empty()) {
        return Some(image.to_owned());
    }
    meta.image_fields()
        .first()
        .and_then(|df| df.fieldname())
        .map(ToOwned::to_owned)
}

/// `usable(df)`: a visible field that holds a value, not a table and not a Check.
fn usable(df: &MetaRow) -> bool {
    let ft = df.fieldtype();
    !is_no_value_fieldtype(ft) && !is_table_fieldtype(ft) && ft != "Check" && !df.truthy("hidden")
}

/// `usable` fields with `flag`, or the mandatory fields when there are none; at most six.
fn flagged_or_required(
    meta: &DocMeta,
    flag: &str,
    usable: impl Fn(&MetaRow) -> bool,
) -> Vec<String> {
    let pick = |flag: &str| -> Vec<String> {
        meta.fields
            .iter()
            .filter(|df| df.truthy(flag) && usable(df))
            .filter_map(|df| df.fieldname().map(ToOwned::to_owned))
            .take(DEFAULT_FIELD_LIMIT)
            .collect()
    };
    let found = pick(flag);
    if found.is_empty() {
        pick("reqd")
    } else {
        found
    }
}

/// `default_card_fieldnames(doctype)`: the list view fields, or the mandatory fields.
pub fn default_card_fieldnames(meta: &DocMeta) -> Vec<String> {
    flagged_or_required(meta, "in_list_view", usable)
}

/// `default_preview_fieldnames(doctype)`: the preview fields, or the mandatory fields; title, image, and `name` are
/// skipped.
pub fn default_preview_fieldnames(meta: &DocMeta) -> Vec<String> {
    let title = meta.title_field();
    let image = meta.get_str("image_field").unwrap_or_default().to_owned();
    flagged_or_required(meta, "in_preview", |df| {
        let f = df.fieldname().unwrap_or_default();
        usable(df) && f != title && f != "name" && (image.is_empty() || f != image)
    })
}

/// `default_group_by_fieldnames(doctype)`: all visible Select fields.
pub fn default_group_by_fieldnames(meta: &DocMeta) -> Vec<String> {
    meta.fields
        .iter()
        .filter(|df| df.fieldtype() == "Select" && !df.truthy("hidden"))
        .filter_map(|df| df.fieldname().map(ToOwned::to_owned))
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]
    use super::*;
    use indexmap::IndexMap;

    fn field(fieldname: &str, fieldtype: &str, flags: &[&str]) -> MetaRow {
        let mut v: IndexMap<String, Value> = IndexMap::new();
        v.insert("fieldname".into(), Value::from(fieldname));
        v.insert("fieldtype".into(), Value::from(fieldtype));
        v.insert(
            "label".into(),
            Value::from(fieldname.to_uppercase().as_str()),
        );
        for f in flags {
            v.insert((*f).to_owned(), Value::Int(1));
        }
        MetaRow::new("DocField", v)
    }

    fn meta(fields: Vec<MetaRow>) -> DocMeta {
        let mut m = DocMeta::new("KT Papan");
        m.fields = fields;
        m
    }

    #[test]
    fn default_card_and_preview_fields() {
        let m = meta(vec![
            field("sembunyi", "Data", &["hidden", "in_list_view", "reqd"]),
            field("judul", "Data", &["in_list_view", "reqd"]),
            field("selesai", "Check", &["in_list_view", "in_preview"]),
            field("baris", "Table", &["in_list_view", "reqd"]),
            field("bagian", "Section Break", &["in_list_view"]),
            field("status", "Select", &["in_list_view"]),
            field("rahasia", "Select", &["hidden"]),
            field("gambar", "Attach Image", &[]),
        ]);
        assert_eq!(default_title_field(&m), "judul");
        assert_eq!(default_image_field(&m).as_deref(), Some("gambar"));
        assert_eq!(default_card_fieldnames(&m), ["judul", "status"]);
        // Without preview fields: the usable mandatory fields.
        assert_eq!(default_preview_fieldnames(&m), ["judul"]);
        assert_eq!(default_group_by_fieldnames(&m), ["status"]);
    }

    #[test]
    fn title_from_doctype_only_when_text_type() {
        let mut m = meta(vec![
            field("kode", "Link", &[]),
            field("ringkas", "Small Text", &["hidden"]),
            field("nama", "Data", &[]),
        ]);
        m.set_attr("title_field", Value::from("kode"));
        assert_eq!(default_title_field(&m), "nama");
        // The title field of the DocType may be hidden.
        m.set_attr("title_field", Value::from("ringkas"));
        assert_eq!(default_title_field(&m), "ringkas");
        assert_eq!(default_title_field(&meta(vec![])), "name");
    }

    #[test]
    fn at_most_six_card_fields() {
        let names: Vec<String> = (0..9).map(|i| format!("f{i}")).collect();
        let m = meta(
            names
                .iter()
                .map(|n| field(n, "Data", &["in_list_view"]))
                .collect(),
        );
        assert_eq!(default_card_fieldnames(&m), names[..6]);
    }

    /// Fingerprint of the ported body (ADR 0004 variant D+ item 2): changes on a tag upgrade -> check this module
    /// again.
    #[test]
    fn upstream_fingerprint_is_pinned() {
        let m = crate::controller::core_manifest().expect("manifest");
        let c = m.get(DOCTYPE).expect("Kanban Board in the manifest");
        let mut claimed: Vec<&str> = EVENTS.iter().map(|e| e.as_str()).collect();
        claimed.sort_unstable();
        assert_eq!(c.hooks, claimed);
        for (key, want) in [
            ("hook:before_insert", "4c34aeb9425a488f"),
            ("hook:before_rename", "4f14043c06de88f2"),
            ("hook:on_change", "76afb52aac17aac4"),
            ("hook:on_trash", "618f6ceba2b292e3"),
            ("hook:on_update", "8f4baa950e805217"),
            ("hook:validate", "a47221f54a806df7"),
            ("method:_seed_field_table", "86e2cdbde4fb7751"),
            ("method:validate_column_name", "e5bb7a2dffae7206"),
            ("method:validate_standard", "ebd7f550bf9aa2cb"),
            ("module:default_card_fieldnames", "3519a0cc15639203"),
            ("module:default_group_by_fieldnames", "cc244a4cc09b8771"),
            ("module:default_image_field", "5cddb01473baf428"),
            ("module:default_preview_fieldnames", "3fc71d7d3240d1c5"),
            ("module:default_title_field", "b5230ee978eadd5b"),
        ] {
            assert_eq!(
                c.fingerprints.get(key).map(String::as_str),
                Some(want),
                "{key}"
            );
        }
        for child in CHILDREN {
            assert!(m.get(child).expect(child).hooks.is_empty(), "{child}");
        }
    }
}
