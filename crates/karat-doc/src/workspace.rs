//! `Ported` Workspace controller (`frappe/desk/doctype/workspace/workspace.py`, v16.63.1; M6 S9 and S10 for module
//! pages, import, and migrate, M6 s35 for saving, renaming, and deleting by users; FR-DESK-10). Its endpoints are in
//! `karat-desk` `nav/workspace_editor.rs`.
//!
//! - `before_validate` (70-74): [`sanitize_content`].
//! - `validate` (76-131) and what it calls (133-260).
//! - `before_rename` (262-269): run by [`crate::rename`].
//! - `clear_cache` (271-282): `bootinfo`; `clear_computed_base_for` has no effect (Karat does not cache
//!   `sidebar_computed_base`, M4-D6).
//! - `after_insert`, `on_update`, `on_trash`: the sidebar rows of the page through [`crate::custom_sidebar`].
//! - `after_delete` (416-428): `keep_copy_for_restore` when an import replaces a page that was changed on the site.
//!
//! D-4: the `developer_mode` export (S-DOC-23), and deleting a page that still has a Desktop Icon on a site with
//! `desktop_page = "Desktop Icons"` (S-DOC-12, Desktop Icon controller).

use crate::controller::{ControllerRegistry, DocController, Event};
use crate::sidebar_keys::Item;
use crate::validate::bold;
use crate::{DocState, custom_sidebar, lifecycle, module_def, pyval};
use indexmap::IndexMap;
use karat_core::messages::MsgPrint;
use karat_core::pystr::py_strip;
use karat_core::{BoxFuture, Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Value as Json, json};
use std::sync::Arc;

pub const DOCTYPE: &str = "Workspace";

/// `PRIVATE_MODULE`: the module of every user's private pages.
pub const PRIVATE_MODULE: &str = "Private";

/// The class has a base other than `Document` (`DeskViews`, without events), so the manifest treats every event as
/// hooked: all events that can arrive are claimed, including those that `workspace.py` does not define.
pub const EVENTS: &[Event] = &[
    Event::BeforeInsert,
    Event::BeforeNaming,
    Event::Autoname,
    Event::BeforeValidate,
    Event::Validate,
    Event::BeforeSave,
    Event::AfterInsert,
    Event::OnUpdate,
    Event::OnChange,
    Event::OnTrash,
    Event::AfterDelete,
    Event::BeforeChange,
    Event::BeforeRename,
    Event::AfterRename,
    Event::Onload,
];

/// Child tables whose rows `content` refers to by label, and their names in messages.
const WIDGETS: [(&str, &str); 6] = [
    ("shortcuts", "Shortcut"),
    ("charts", "Chart"),
    ("quick_lists", "Quick List"),
    ("number_cards", "Number Card"),
    ("custom_blocks", "Custom Block"),
    ("links", "Card"),
];

/// `page.flags.with_module`: the name of the page being created together with its module.
struct WithModule(String);

/// Controller Workspace.
pub struct WorkspaceController;

/// Register Workspace as `Ported` in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(WorkspaceController));
}

impl DocController for WorkspaceController {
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
                Event::BeforeValidate => before_validate(ctx, st)?,
                Event::Validate => validate(ctx, st).await?,
                Event::AfterInsert if !truthy(&st.doc, "public") => {
                    add_to_sidebar(ctx, &st.doc).await?;
                }
                Event::OnUpdate => on_update(ctx, st).await?,
                Event::OnTrash => on_trash(ctx, st).await?,
                Event::AfterDelete => after_delete(ctx, st).await?,
                Event::BeforeRename => before_rename(ctx, st).await?,
                _ => {}
            }
            Ok(None)
        })
    }
}

fn truthy(doc: &Document, field: &str) -> bool {
    doc.get(field).is_some_and(pyval::truthy)
}

/// `doc.get(field) or None` as text.
fn text(doc: &Document, field: &str) -> Option<String> {
    doc.get(field).filter(|v| pyval::truthy(v)).map(pyval::cstr)
}

/// `is_workspace_manager()` for the session user.
pub async fn is_workspace_manager(ctx: &mut Ctx) -> FrappeResult<bool> {
    let user = ctx.user.clone();
    let roles = karat_perm::get_roles(ctx, &user).await?;
    Ok(roles
        .iter()
        .any(|r| r == karat_perm::hooks::desk::WORKSPACE_MANAGER))
}

/// `can_edit_workspace(doc)`.
pub async fn can_edit_workspace(ctx: &mut Ctx, doc: &Document) -> FrappeResult<bool> {
    let mine = !truthy(doc, "public") && text(doc, "for_user").as_ref() == Some(&ctx.user);
    Ok(mine || is_workspace_manager(ctx).await?)
}

/// `disable_saving_as_public()`.
fn disable_saving_as_public(ctx: &Ctx) -> bool {
    let f = &ctx.flags;
    f.in_install.is_some() || f.in_uninstall || f.in_patch || f.in_fixtures || f.in_migrate
}

/// `can_export()` for a request that really exports: a standard page with a module in `developer_mode`.
fn exports(ctx: &Ctx, doc: &Document) -> bool {
    !disable_saving_as_public(ctx)
        && ctx.site.config.truthy("developer_mode")
        && truthy(doc, "standard")
        && truthy(doc, "module")
}

fn export_not_implemented() -> FrappeError {
    // STUB S-DOC-23: `export_to_files` and `delete_folder` (write the app source).
    FrappeError::not_implemented("exporting a standard Workspace (developer_mode)")
}

fn before_validate(ctx: &Ctx, st: &mut DocState) -> FrappeResult<()> {
    if exports(ctx, &st.doc) {
        return Err(export_not_implemented());
    }
    if let Some(content) = st.doc.get("content").and_then(pyval::as_str) {
        let content = sanitize_content(content)?;
        st.doc.set("content", Value::Str(content));
    }
    Ok(())
}

async fn validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let title = st.doc.get("title").map(pyval::cstr).unwrap_or_default();
    let title = karat_core::html::strip_html(&title);
    st.doc.set("title", Value::from(title.as_str()));

    let name = st.doc.get("name").map(pyval::cstr).unwrap_or_default();
    let shared = truthy(&st.doc, "public")
        || st
            .doc_before_save
            .as_ref()
            .is_some_and(|b| truthy(b, "public"));
    let with_module = ctx.ext.get::<WithModule>().is_some_and(|p| p.0 == name);
    if shared
        && !with_module
        && !disable_saving_as_public(ctx)
        && !is_workspace_manager(ctx).await?
    {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "You need to be Workspace Manager to edit this document",
        ));
    }
    let route = if st.has_value_changed("title") {
        &title
    } else {
        &name
    };
    crate::doctype_validate::validate_route_conflict(ctx, DOCTYPE, route).await?;
    let content = st.doc.get("content").map(pyval::cstr).unwrap_or_default();
    if !matches!(
        karat_meta::user_settings::json_loads_if_json(&content)?,
        Some(Json::Array(_))
    ) {
        return Err(ctx.throw(ExcType::ValidationError, "Content data shoud be a list"));
    }
    // The content of a standard page only changes through an import, or by the app author in `developer_mode`
    // ([`exports`]).
    if truthy(&st.doc, "standard")
        && !st.is_new()
        && st.has_value_changed("content")
        && !ctx.site.config.truthy("developer_mode")
        && !disable_saving_as_public(ctx)
    {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "Standard workspaces can't be edited directly. Your changes are saved as a customization.",
        ));
    }
    set_report_ref_doctypes(ctx, st).await?;
    validate_duplicate_widget_labels(ctx, st)?;
    if truthy(&st.doc, "public") && text(&st.doc, "module").as_deref() == Some(PRIVATE_MODULE) {
        return Err(ctx.throw_with(
            MsgPrint::new(format!(
                "A shared workspace needs a module other than {PRIVATE_MODULE}."
            ))
            .title("Pick a module")
            .indicator("red"),
        ));
    }
    validate_private_page_is_yours(ctx, st).await
}

/// `report_ref_doctype` of Report links and shortcuts.
async fn set_report_ref_doctypes(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    for (field, kind) in [("links", "link_type"), ("shortcuts", "type")] {
        for row in st.doc.children.get_mut(field).into_iter().flatten() {
            let query_report = field == "links"
                && row
                    .get("is_query_report")
                    .is_some_and(|v| pyval::py_eq(v, &Value::Int(1)));
            if query_report || text(row, kind).as_deref() != Some("Report") {
                continue;
            }
            let report = row.get("link_to").cloned().unwrap_or(Value::Null);
            let found = karat_db::sql(
                &mut ctx.db,
                "SELECT `ref_doctype` FROM `tabReport` WHERE `name` = ? LIMIT 1",
                &[report],
            )
            .await?;
            let ref_doctype = found.first().and_then(|r| r.get("ref_doctype")).cloned();
            row.set("report_ref_doctype", ref_doctype.unwrap_or(Value::Null));
        }
    }
    Ok(())
}

/// `get_widget_label_counts(doc, parentfield)`, in order of appearance.
fn widget_label_counts(doc: Option<&Document>, field: &str) -> IndexMap<String, usize> {
    let mut counts = IndexMap::new();
    for row in doc
        .and_then(|d| d.children.get(field))
        .into_iter()
        .flatten()
    {
        // Only Card Break rows name a card.
        if field == "links" && text(row, "type").as_deref() != Some("Card Break") {
            continue;
        }
        let label = text(row, "label").unwrap_or_default();
        let label = py_strip(&label);
        if !label.is_empty() {
            *counts.entry(label.to_owned()).or_insert(0) += 1;
        }
    }
    counts
}

/// `validate_duplicate_widget_labels`: only duplicate labels that this save adds.
fn validate_duplicate_widget_labels(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let flags = &ctx.flags;
    if flags.in_install.is_some() || flags.in_migrate || flags.in_import || flags.in_patch {
        return Ok(());
    }
    for (field, widget) in WIDGETS {
        let stored = widget_label_counts(st.doc_before_save.as_ref(), field);
        let mut duplicates: Vec<String> = widget_label_counts(Some(&st.doc), field)
            .into_iter()
            .filter(|(label, n)| *n > 1 && *n > stored.get(label).copied().unwrap_or(0))
            .map(|(label, _)| label)
            .collect();
        if !duplicates.is_empty() {
            duplicates.sort_unstable();
            return Err(ctx.throw_with(
                MsgPrint::new(format!(
                    "Duplicate {widget} labels: {}. Labels are used to tell widgets apart when a workspace is saved, so each {widget} needs a unique label.",
                    bold(&duplicates.join(", "))
                ))
                .title("Duplicate Label")
                .indicator("red"),
            ));
        }
    }
    Ok(())
}

/// `validate_private_page_is_yours`: the owner of the page before and after the save must be the session user.
async fn validate_private_page_is_yours(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let of_others = [Some(&st.doc), st.doc_before_save.as_ref()]
        .into_iter()
        .flatten()
        .filter(|page| !truthy(page, "public"))
        .filter_map(|page| text(page, "for_user"))
        .any(|owner| owner != ctx.user);
    let flags = &ctx.flags;
    if !of_others
        || flags.in_install.is_some()
        || flags.in_migrate
        || flags.in_patch
        || flags.in_import
        || flags.in_fixtures
        || is_workspace_manager(ctx).await?
    {
        return Ok(());
    }
    Err(ctx.throw_with(
        MsgPrint::new("You can only create a private workspace for yourself.")
            .title("Not your workspace")
            .indicator("red")
            .raise(ExcType::PermissionError),
    ))
}

async fn before_rename(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if !truthy(&st.doc, "public")
        || disable_saving_as_public(ctx)
        || is_workspace_manager(ctx).await?
    {
        return Ok(());
    }
    Err(ctx.throw_with(
        MsgPrint::new(format!(
            "You need to be {} to rename this document",
            bold(karat_perm::hooks::desk::WORKSPACE_MANAGER)
        ))
        .title("Permission Error")
        .indicator("red")
        .raise(ExcType::PermissionError),
    ))
}

/// `on_update`: the sidebar rows of this page follow its module, owner, and title.
async fn on_update(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let name = st.doc.get("name").map(pyval::cstr).unwrap_or_default();
    if let Some(before) = &st.doc_before_save {
        // `resettle_sidebar_rows`.
        if ["module", "public", "for_user"]
            .into_iter()
            .any(|f| st.has_value_changed(f))
        {
            let owner = text(before, "for_user").or_else(|| text(&st.doc, "for_user"));
            custom_sidebar::remove_workspace_rows(ctx, &name, owner.as_deref()).await?;
            add_to_sidebar(ctx, &st.doc).await?;
        }
        // `relabel_sidebar_rows`.
        if st.has_value_changed("title") {
            let title = st.doc.get("title").map(pyval::cstr).unwrap_or_default();
            custom_sidebar::relabel_workspace_rows(ctx, &name, &title).await?;
        }
    }
    clear_cache(ctx, &st.doc).await
}

/// `Workspace.clear_cache`.
async fn clear_cache(ctx: &mut Ctx, doc: &Document) -> FrappeResult<()> {
    custom_sidebar::forget_boot(ctx, text(doc, "for_user").as_deref()).await
}

/// `ensure_module(module)`.
async fn ensure_module(ctx: &mut Ctx, module: &str) -> FrappeResult<()> {
    let found = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabModule Def` WHERE `name` = ? LIMIT 1",
        &[Value::from(module)],
    )
    .await?;
    if !found.is_empty() {
        return Ok(());
    }
    let values = [
        ("module_name", Value::from(module)),
        ("custom", Value::Int(1)),
    ];
    let values = values.map(|(k, v)| (k.to_owned(), v)).into_iter().collect();
    let mut st = DocState::from_values(ctx, module_def::DOCTYPE, values).await?;
    st.flags.ignore_permissions = true;
    Box::pin(lifecycle::insert(ctx, &mut st)).await
}

/// `add_to_sidebar(workspace)`: a link to the page in the sidebar of its module, for pages of type Workspace. A public
/// page goes into the site layer (`add_site_sidebar_item`), only when its module has a Sidebar document that does not
/// contain it yet: a computed sidebar reads public pages by itself. A private page goes into the layer of its owner
/// (`add_private_to_sidebar`), in the Private module and in the module of the page.
pub async fn add_to_sidebar(ctx: &mut Ctx, page: &Document) -> FrappeResult<()> {
    let Some(module) = text(page, "module") else {
        return Ok(());
    };
    if text(page, "type").is_some_and(|t| t != DOCTYPE) {
        return Ok(());
    }
    let name = page.get("name").map(pyval::cstr).unwrap_or_default();
    let get = |f: &str| page.get(f).map_or(Json::Null, Value::to_json);
    let row: Item = [
        ("type", json!("Link")),
        ("label", get("title")),
        ("link_type", json!(DOCTYPE)),
        ("link_to", json!(name)),
        ("icon", get("icon")),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect();
    if truthy(page, "public") {
        let shells = karat_db::sql(
            &mut ctx.db,
            "SELECT shell.`name`, EXISTS (SELECT 1 FROM `tabSidebar Item` item WHERE item.`parenttype` = 'Sidebar' \
             AND item.`parent` = shell.`name` AND item.`link_to` = ? AND (item.`item_type` = 'Workspace' \
             OR (IFNULL(item.`item_type`, '') = '' AND item.`link_type` = 'Workspace'))) `listed` \
             FROM `tabSidebar` shell WHERE shell.`module` = ? AND shell.`not_a_desk_shell` = 0",
            &[Value::from(name.as_str()), Value::from(module.as_str())],
        )
        .await?;
        let listed = shells
            .iter()
            .any(|s| s.get("listed").is_some_and(pyval::truthy));
        if shells.is_empty() || listed {
            return Ok(());
        }
        return custom_sidebar::add_site_sidebar_item(ctx, &module, &row).await;
    }
    let Some(owner) = text(page, "for_user") else {
        return Ok(());
    };
    ensure_module(ctx, PRIVATE_MODULE).await?;
    custom_sidebar::add_user_sidebar_item(ctx, PRIVATE_MODULE, &owner, &row).await?;
    if module != PRIVATE_MODULE {
        custom_sidebar::add_user_sidebar_item(ctx, &module, &owner, &row).await?;
    }
    Ok(())
}

/// `sanitize_content(content)`: every string in the block document is sanitised on its own, then `<` and `>` are
/// written as JSON escapes so that the Long Text sanitizer does not break the JSON. Content that is not JSON is
/// returned unchanged (`except ValueError`); `RecursionError` and content above the limit (DEV-82) are errors.
pub fn sanitize_content(content: &str) -> FrappeResult<String> {
    if content.is_empty() {
        return Ok(String::new());
    }
    let Some(document) = karat_meta::user_settings::json_loads_if_json(content)? else {
        return Ok(content.to_owned());
    };
    let clean = karat_core::json::py_json_dumps(&sanitize_strings(document)?);
    Ok(clean.replace('<', "\\u003c").replace('>', "\\u003e"))
}

/// `sanitize_strings(value)`: only values, not object keys.
fn sanitize_strings(value: Json) -> FrappeResult<Json> {
    Ok(match value {
        Json::String(s) => Json::String(karat_core::html::sanitize_html(&s)?),
        Json::Array(items) => Json::Array(
            items
                .into_iter()
                .map(sanitize_strings)
                .collect::<FrappeResult<_>>()?,
        ),
        Json::Object(map) => Json::Object(
            map.into_iter()
                .map(|(k, v)| Ok((k, sanitize_strings(v)?)))
                .collect::<FrappeResult<_>>()?,
        ),
        other => other,
    })
}

/// `on_trash`: the Desktop icon, then the sidebar rows of this page.
async fn on_trash(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if truthy(&st.doc, "public") && !is_workspace_manager(ctx).await? {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "You need to be Workspace Manager to delete a public workspace.",
        ));
    }
    if exports(ctx, &st.doc) {
        return Err(export_not_implemented());
    }
    let name = st.doc.get("name").map(pyval::cstr).unwrap_or_default();
    precheck_trash(ctx, &name).await?;
    let owner = text(&st.doc, "for_user");
    custom_sidebar::remove_workspace_rows(ctx, &name, owner.as_deref()).await
}

/// The D-4 that [`on_trash`] will answer for the page `name`, without deleting anything (`karat migrate` before its
/// first write): `delete_desktop_icon`, only when `desktop_settings.py:is_desktop_icons_page`.
pub async fn precheck_trash(ctx: &mut Ctx, name: &str) -> FrappeResult<()> {
    let icons = karat_db::sql(
        &mut ctx.db,
        "SELECT icon.`name` FROM `tabDesktop Icon` icon JOIN `tabSingles` page \
         ON page.`doctype` = 'Desktop Settings' AND page.`field` = 'desktop_page' \
         AND page.`value` = 'Desktop Icons' WHERE icon.`name` = ?",
        &[Value::from(name)],
    )
    .await;
    match icons {
        // Before the schema sync the table may not exist yet.
        Err(e) if e.is_missing_table_or_column() => Ok(()),
        Err(e) => Err(e.into()),
        Ok(rows) if rows.is_empty() => Ok(()),
        // STUB S-DOC-12: deleting a Desktop Icon.
        Ok(_) => Err(FrappeError::not_implemented(format!(
            "still referenced by Desktop Icon {name}"
        ))),
    }
}

/// `after_delete`: an import replaces the document (`for_reload`), or the page is deleted. Its export was already
/// answered by [`on_trash`], except during an import (`for_reload` skips `on_trash`).
async fn after_delete(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    clear_cache(ctx, &st.doc).await?;
    if ctx.flags.in_import {
        keep_copy_for_restore(ctx, st).await?;
    }
    if exports(ctx, &st.doc) {
        return Err(export_not_implemented());
    }
    Ok(())
}

/// `keep_copy_for_restore`: one Deleted Document for a page that was changed on the site since the last copy.
async fn keep_copy_for_restore(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    let edits = karat_db::sql(
        &mut ctx.db,
        "SELECT `creation` FROM `tabVersion` WHERE `ref_doctype` = 'Workspace' AND `docname` = ? \
         ORDER BY `creation` DESC LIMIT 1",
        std::slice::from_ref(&name),
    )
    .await?;
    let Some(last_edit) = edits
        .first()
        .and_then(|r| r.get("creation"))
        .filter(|c| pyval::truthy(c))
        .cloned()
    else {
        return Ok(());
    };
    let copies = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabDeleted Document` WHERE `deleted_doctype` = 'Workspace' \
         AND `deleted_name` = ? AND `creation` > ? LIMIT 1",
        &[name, last_edit],
    )
    .await?;
    if copies.is_empty() {
        crate::delete::add_to_deleted_document(ctx, st).await?;
    }
    Ok(())
}

/// `welcome_blocks(title)`: the two blocks of a page that has not been written yet.
fn welcome_blocks(title: &str) -> Json {
    json!([
        {"type": "header", "data": {"text": format!("Welcome to the {title} workspace")}},
        {"type": "paragraph", "data": {"text": "Click on the \u{22ef} menu to edit"}},
    ])
}

/// `make_module_workspace(module)`: a public page named after the module. An existing page that really belongs to that
/// module is used again; a page of another module is left alone (`None`). The argument `icon` (`flags.page_icon`) is
/// only filled by the new module endpoint of Desk, which is not ported yet.
pub async fn make_module_workspace(ctx: &mut Ctx, module: &str) -> FrappeResult<Option<String>> {
    // `module_page(module)`.
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name`, `module` FROM `tabWorkspace` WHERE `name` = ? LIMIT 1",
        &[Value::from(module)],
    )
    .await?;
    if let Some(page) = rows.first() {
        let owned = page.get("module").and_then(pyval::as_str) == Some(module);
        return Ok(page.get("name").filter(|_| owned).map(pyval::cstr));
    }
    let content = karat_core::json::py_json_dumps(&welcome_blocks(module));
    let values: IndexMap<String, Value> = [
        ("label", Value::from(module)),
        ("title", Value::from(module)),
        ("module", Value::from(module)),
        ("public", Value::Int(1)),
        ("icon", Value::Null),
        ("content", Value::Str(content)),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect();
    let mut page = DocState::from_values(ctx, DOCTYPE, values).await?;
    page.flags.ignore_permissions = true;
    ctx.ext.insert(WithModule(module.to_owned()));
    let inserted = Box::pin(lifecycle::insert(ctx, &mut page)).await;
    ctx.ext.remove::<WithModule>();
    inserted?;
    Ok(page.doc.get("name").map(pyval::cstr))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `frappe.desk.doctype.workspace.workspace.sanitize_content`, values from reading the source (not measured in OE
    /// yet).
    #[test]
    fn content_sanitized_per_string() {
        assert_eq!(sanitize_content("").unwrap(), "");
        // Not JSON: unchanged, including its markup.
        assert_eq!(sanitize_content("<b>x").unwrap(), "<b>x");
        assert_eq!(sanitize_content("[1").unwrap(), "[1");
        // JSON above the limit (DEV-82): an error, not returned unsanitised.
        let over = format!("[0{}]", ",0".repeat(karat_core::limits::JSON_VALUES));
        assert_eq!(
            sanitize_content(&over).unwrap_err().exc,
            karat_core::ExcType::JSONDecodeError
        );
        let content_block =
            json!([{"type": "header", "data": {"text": "<b>Halo</b><script>x()</script>"}}]);
        let outcome = sanitize_content(&content_block.to_string()).unwrap();
        assert!(!outcome.contains(['<', '>']), "{outcome}");
        let content: Json = serde_json::from_str(&outcome).unwrap();
        let text = content[0]["data"]["text"].as_str().unwrap();
        assert!(text.starts_with("<b>Halo</b>"), "{text}");
        assert!(!text.contains("<script"), "{text}");
        // The stored form does not change when it is sanitised again.
        assert_eq!(sanitize_content(&outcome).unwrap(), outcome);
    }

    #[test]
    fn welcome_blocks_ascii() {
        let text = karat_core::json::py_json_dumps(&welcome_blocks("KT"));
        assert_eq!(
            text,
            r#"[{"type": "header", "data": {"text": "Welcome to the KT workspace"}}, {"type": "paragraph", "data": {"text": "Click on the \u22ef menu to edit"}}]"#
        );
        // Without HTML tags the sanitizer returns the same text.
        assert_eq!(sanitize_content(&text).unwrap(), text);
    }
}
