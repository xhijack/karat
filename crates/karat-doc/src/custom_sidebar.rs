//! System writes to the Custom Sidebar layers (`frappe/desk/doctype/custom_sidebar/{custom_sidebar,address}.py`,
//! v16.63.1): rows that Workspace adds, drops, and relabels (M6 s35, FR-DESK-10). The sidebar editor (`save_layer`,
//! `reset_layer`, `reduced_layer`) is M7; the read path is `karat-desk` `nav/layers.rs`.
//!
//! Registered as `Internal(InternalInsert, Delete)`: saves and `getdoc` of a layer by the client stay D-4
//! (S-DOC-12). This module writes only one added row of a fixed shape (a Workspace page), so the `validate` that
//! checks an arrangement from the editor does not exist yet. The guarantees come from the write path:
//!
//! - `validate_unique`: the layer is looked up through [`Address`] under `lock_layer_writes`.
//! - `validate_item_routes`, `anchor_the_items`: a new row has no `route` and `key`; old rows are not edited.
//! - `validate_one_row_per_item`, `validate_added_item_types`: checked by [`append_once`] before the row is added.

use crate::controller::{ControllerRegistry, DocController, Event, Use};
use crate::delete::{DeleteOpts, delete_doc};
use crate::sidebar_keys::{Item, item_key, item_type_columns, payload_columns};
use crate::{DocState, cache_keys, child, lifecycle, load, module_def, pyval};
use indexmap::IndexMap;
use karat_core::{BoxFuture, Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use karat_db::Row;
use serde_json::{Value as Json, json};
use std::collections::HashSet;
use std::sync::Arc;

pub const DOCTYPE: &str = "Custom Sidebar";
const ITEMS: &str = "sidebar_items";

const EVENTS: &[Event] = &[
    Event::BeforeValidate,
    Event::Validate,
    Event::OnUpdate,
    Event::OnTrash,
];

/// Controller Custom Sidebar.
pub struct CustomSidebarController;

/// Register Custom Sidebar as `Internal(InternalInsert, Delete)`. Sidebar Item is `Plain`: its only logic,
/// `__setup__` ([`set_item_type`]), is run by the parent controller above.
pub fn register(reg: &mut ControllerRegistry) {
    reg.internal_with(
        DOCTYPE,
        &[Use::InternalInsert, Use::Delete],
        Arc::new(CustomSidebarController),
    )
    .plain("Sidebar Item");
}

impl DocController for CustomSidebarController {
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
                Event::BeforeValidate => set_item_columns(ctx, st).await?,
                Event::Validate => validate(ctx, st).await?,
                Event::OnUpdate | Event::OnTrash => {
                    let user = text(&st.doc, "user");
                    forget_boot(ctx, user.as_deref()).await?;
                }
                _ => {
                    return Err(FrappeError::internal(format!(
                        "CustomSidebarController does not claim {}",
                        ev.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

fn text(doc: &Document, field: &str) -> Option<String> {
    doc.get(field).filter(|v| pyval::truthy(v)).map(pyval::cstr)
}

fn cell(row: &Row, field: &str) -> Option<String> {
    row.get(field).filter(|v| pyval::truthy(v)).map(pyval::cstr)
}

fn rows(doc: &Document) -> &[Document] {
    doc.children.get(ITEMS).map_or(&[], Vec::as_slice)
}

fn item_of(row: &Document) -> Item {
    row.fields
        .iter()
        .map(|(k, v)| (k.clone(), v.to_json()))
        .collect()
}

async fn names(ctx: &mut Ctx, sql: &str, params: &[Value]) -> FrappeResult<Vec<String>> {
    Ok(karat_db::sql(&mut ctx.db, sql, params)
        .await?
        .iter()
        .filter_map(|r| cell(r, "name"))
        .collect())
}

/// `bootinfo` of the layer's owner, or of all users for the site layer.
pub async fn forget_boot(ctx: &mut Ctx, user: Option<&str>) -> FrappeResult<()> {
    match user {
        Some(user) => cache_keys::hdel(ctx, "bootinfo", user).await,
        None => cache_keys::delete(ctx, &["bootinfo"]).await,
    }
}

// Item type (`sidebar_item_type.py`, `sidebar_item.py`).

struct ItemType {
    module: Option<String>,
    target_doctype: Option<String>,
    addable: bool,
}

/// `load_item_types()`, without the `sidebar_item_types` cache (M4-D6).
async fn load_item_types(ctx: &mut Ctx) -> FrappeResult<IndexMap<String, ItemType>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name`, `module`, `target_doctype`, `addable` FROM `tabSidebar Item Type` ORDER BY `name` ASC",
        &[],
    )
    .await?;
    Ok(rows
        .iter()
        .map(|r| {
            (
                cell(r, "name").unwrap_or_default(),
                ItemType {
                    module: cell(r, "module"),
                    target_doctype: cell(r, "target_doctype"),
                    addable: r.get("addable").is_some_and(pyval::truthy),
                },
            )
        })
        .collect())
}

/// `offered_item_types(sidebar, module)` with `sidebar_scope`.
async fn offered_item_types(
    ctx: &mut Ctx,
    sidebar: Option<&str>,
    module: Option<&str>,
) -> FrappeResult<Vec<String>> {
    let mut module = module.map(str::to_owned);
    let mut app = None;
    let mut allowed = Vec::new();
    if let Some(sidebar) = sidebar
        && let Some(shipped) = karat_db::sql(
            &mut ctx.db,
            "SELECT `app`, `module` FROM `tabSidebar` WHERE `name` = ? LIMIT 1",
            &[Value::from(sidebar)],
        )
        .await?
        .first()
    {
        app = cell(shipped, "app");
        module = cell(shipped, "module");
        allowed = karat_db::sql(
            &mut ctx.db,
            "SELECT `item_type` FROM `tabSidebar Allowed Item Type` WHERE `parenttype` = 'Sidebar' \
             AND `parent` = ? AND `parentfield` = 'allowed_item_types'",
            &[Value::from(sidebar)],
        )
        .await?
        .iter()
        .filter_map(|r| cell(r, "item_type"))
        .collect();
    }
    if app.is_none()
        && let Some(module) = &module
    {
        app = module_def::module_placement(ctx, module).await?;
    }
    let mut offered = Vec::new();
    for (name, item_type) in load_item_types(ctx).await? {
        if !item_type.addable || !(allowed.is_empty() || allowed.contains(&name)) {
            continue;
        }
        let owner = match &item_type.module {
            Some(module) => module_def::module_placement(ctx, module).await?,
            None => None,
        };
        if owner.as_deref() == Some("frappe") || owner == app {
            offered.push(name);
        }
    }
    Ok(offered)
}

/// `SidebarItem.__setup__` (`set_item_type`).
fn set_item_type(row: &mut Document) {
    if text(row, "item_type").is_some() {
        return;
    }
    let mut old = item_of(row);
    if text(row, "type").is_none() && text(row, "link_type").is_none() {
        if text(row, "link_to").is_none() {
            return;
        }
        old.insert("type".into(), json!("Link"));
        old.insert("link_type".into(), json!("DocType"));
    }
    let (item_type, link_doctype) = item_type_columns(&old);
    row.set("item_type", pyval::from_json(&item_type));
    if text(row, "link_doctype").is_none() {
        row.set("link_doctype", pyval::from_json(&link_doctype));
    }
}

/// `before_validate`: `set_item_columns(rows)`.
async fn set_item_columns(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let types = load_item_types(ctx).await?;
    for doc in [Some(&mut st.doc), st.doc_before_save.as_mut()]
        .into_iter()
        .flatten()
    {
        for row in doc.children.get_mut(ITEMS).into_iter().flatten() {
            set_item_type(row);
        }
    }
    for row in st.doc.children.get_mut(ITEMS).into_iter().flatten() {
        let target = text(row, "item_type")
            .and_then(|t| types.get(&t))
            .and_then(|t| t.target_doctype.clone());
        if let Some(target) = target
            && text(row, "link_doctype").is_none()
        {
            row.set("link_doctype", Value::Str(target));
        }
        // `set_legacy_columns`: a type without an old counterpart becomes Link without a `link_type`.
        let (kind, link_type) = payload_columns(&item_of(row));
        let known = matches!(kind.as_str(), Some("Link" | "Section Break" | "Spacer"));
        row.set(
            "type",
            if known {
                pyval::from_json(&kind)
            } else {
                Value::from("Link")
            },
        );
        row.set(
            "link_type",
            if known {
                pyval::from_json(&link_type)
            } else {
                Value::Null
            },
        );
    }
    Ok(())
}

/// `validate` for the writes of this module: `validate_target` and `drop_private_workspaces`.
async fn validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let owner = text(&st.doc, "user");
    let moved = st
        .doc_before_save
        .as_ref()
        .is_some_and(|b| text(b, "user") != owner);
    if moved || (owner.is_none() && !st.flags.ignore_permissions) {
        // STUB S-DOC-12: `check_layer_keeps_its_owner` and `check_site_layer_stays` (sidebar editor, M7).
        return Err(FrappeError::not_implemented(
            "saving a Custom Sidebar layer from the form",
        ));
    }
    validate_target(ctx, st).await?;
    drop_private_workspaces(ctx, st).await
}

/// `validate_target`: the layer's module follows the module of the Sidebar it arranges, so that deleting the module
/// finds it.
async fn validate_target(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    // The site layer is empty text, not NULL (`SITE_LAYER`).
    if text(&st.doc, "user").is_none() {
        st.doc.set("user", Value::from(""));
    }
    if let Some(sidebar) = text(&st.doc, "sidebar") {
        let shell = karat_db::sql(
            &mut ctx.db,
            "SELECT `module` FROM `tabSidebar` WHERE `name` = ? LIMIT 1",
            &[Value::from(sidebar.as_str())],
        )
        .await?;
        let Some(shell) = shell.first() else {
            return Err(ctx.throw(
                ExcType::ValidationError,
                format!("{} is not a sidebar.", crate::validate::bold(&sidebar)),
            ));
        };
        let module = shell.get("module").cloned().unwrap_or(Value::Null);
        st.doc.set("module", module);
    } else if text(&st.doc, "module").is_none() {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "A customization needs the sidebar or the module it changes.",
        ));
    }
    match text(&st.doc, "module") {
        Some(module) => check_module(ctx, &module).await,
        None => Ok(()),
    }
}

/// `check_module(module)`.
async fn check_module(ctx: &mut Ctx, module: &str) -> FrappeResult<()> {
    let found = names(
        ctx,
        "SELECT `name` FROM `tabModule Def` WHERE `name` = ? LIMIT 1",
        &[Value::from(module)],
    )
    .await?;
    if found.is_empty() {
        return Err(ctx.throw(
            ExcType::ValidationError,
            format!("{module} is not a module."),
        ));
    }
    Ok(())
}

fn names_workspace(row: &Document) -> Option<String> {
    (text(row, "item_type").as_deref() == Some("Workspace"))
        .then(|| text(row, "link_to"))
        .flatten()
}

/// `drop_private_workspaces`: private pages are allowed only in their owner's layer.
async fn drop_private_workspaces(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let named: Vec<String> = rows(&st.doc).iter().filter_map(names_workspace).collect();
    if named.is_empty() {
        return Ok(());
    }
    let mut params: Vec<Value> = named.iter().map(|n| Value::from(n.as_str())).collect();
    params.push(Value::Str(text(&st.doc, "user").unwrap_or_default()));
    let private: HashSet<String> = names(
        ctx,
        &format!(
            "SELECT `name` FROM `tabWorkspace` WHERE `name` IN ({}) AND `public` = 0 AND IFNULL(`for_user`, '') != '' \
             AND `for_user` != ?",
            vec!["?"; named.len()].join(", ")
        ),
        &params,
    )
    .await?
    .into_iter()
    .collect();
    if let Some(rows) = st.doc.children.get_mut(ITEMS) {
        rows.retain(|r| names_workspace(r).is_none_or(|n| !private.contains(&n)));
    }
    Ok(())
}

// Layer address (`address.py`).

/// `SidebarAddress.of(module=...)`: the module's Sidebar document (`get_module_shell`), or `None` for the computed
/// base.
struct Address {
    module: String,
    sidebar: Option<String>,
    /// `shares_module_layer`: the module has more than one Desk sidebar.
    shared: bool,
}

/// The module's `Sidebar` that Desk uses, the sidebar with the module's own name first.
async fn desk_shells(ctx: &mut Ctx, module: &str) -> FrappeResult<Vec<String>> {
    names(
        ctx,
        "SELECT `name` FROM `tabSidebar` WHERE `module` = ? AND `not_a_desk_shell` = 0 \
         ORDER BY `name` = `module` DESC, `name` ASC",
        &[Value::from(module)],
    )
    .await
}

impl Address {
    async fn of(ctx: &mut Ctx, module: &str) -> FrappeResult<Self> {
        check_module(ctx, module).await?;
        let shells = desk_shells(ctx, module).await?;
        Ok(Self {
            module: module.to_owned(),
            shared: shells.len() > 1,
            sidebar: shells.into_iter().next(),
        })
    }

    /// `layers_for_an_addition(user)`.
    async fn layers_for_an_addition(
        &self,
        ctx: &mut Ctx,
        user: &str,
    ) -> FrappeResult<Vec<DocState>> {
        lock_layer_writes(ctx).await?;
        let module_layer = module_layer_name(ctx, &self.module, user).await?;
        if !self.shared {
            // `writable_layer(user)`.
            if let Some(sidebar) = &self.sidebar
                && let Some(name) = own_layer_name(ctx, sidebar, user).await?
            {
                return Ok(vec![locked_layer(ctx, &name).await?]);
            }
            let Some(name) = module_layer else {
                return Ok(vec![new_layer(ctx, self, user).await?]);
            };
            let mut layer = locked_layer(ctx, &name).await?;
            let sidebar = self.sidebar.as_deref();
            layer
                .doc
                .set("sidebar", sidebar.map_or(Value::Null, Value::from));
            return Ok(vec![layer]);
        }
        let mut layers = Vec::new();
        if let Some(name) = &module_layer {
            layers.push(locked_layer(ctx, name).await?);
        }
        let shells = desk_shells(ctx, &self.module).await?.len();
        let own = names(
            ctx,
            "SELECT layer.`name` FROM `tabCustom Sidebar` layer JOIN `tabSidebar` shell ON layer.`sidebar` = shell.`name` \
             WHERE shell.`module` = ? AND shell.`not_a_desk_shell` = 0 AND IFNULL(layer.`user`, '') = ? \
             ORDER BY layer.`name` ASC FOR UPDATE",
            &[Value::from(self.module.as_str()), Value::from(user)],
        )
        .await?;
        for name in &own {
            layers.push(locked_layer(ctx, name).await?);
        }
        if module_layer.is_none() && own.len() != shells {
            let module_only = Self {
                module: self.module.clone(),
                sidebar: None,
                shared: false,
            };
            layers.push(new_layer(ctx, &module_only, user).await?);
        }
        Ok(layers)
    }
}

async fn own_layer_name(ctx: &mut Ctx, sidebar: &str, user: &str) -> FrappeResult<Option<String>> {
    Ok(names(
        ctx,
        "SELECT `name` FROM `tabCustom Sidebar` WHERE `sidebar` = ? AND IFNULL(`user`, '') = ? \
         ORDER BY `creation` DESC LIMIT 1",
        &[Value::from(sidebar), Value::from(user)],
    )
    .await?
    .pop())
}

async fn module_layer_name(
    ctx: &mut Ctx,
    module: &str,
    user: &str,
) -> FrappeResult<Option<String>> {
    Ok(names(
        ctx,
        "SELECT `name` FROM `tabCustom Sidebar` WHERE `module` = ? AND IFNULL(`sidebar`, '') = '' \
         AND IFNULL(`user`, '') = ? ORDER BY `creation` DESC LIMIT 1",
        &[Value::from(module), Value::from(user)],
    )
    .await?
    .pop())
}

/// `lock_layer_writes()`: one lock for all layer writes.
async fn lock_layer_writes(ctx: &mut Ctx) -> FrappeResult<()> {
    karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabDocType` WHERE `name` = 'Custom Sidebar' FOR UPDATE",
        &[],
    )
    .await?;
    Ok(())
}

/// `locked_layer(name)`: only its parent row is locked. A snapshot older than the lock is read again.
async fn locked_layer(ctx: &mut Ctx, name: &str) -> FrappeResult<DocState> {
    let modified = karat_db::sql(
        &mut ctx.db,
        "SELECT `modified` FROM `tabCustom Sidebar` WHERE `name` = ? FOR UPDATE",
        &[Value::from(name)],
    )
    .await?;
    let modified = modified.first().and_then(|r| r.get("modified")).cloned();
    let mut loaded = load::get_doc(ctx, DOCTYPE, name, false).await?;
    if loaded.as_ref().and_then(|l| l.doc.get("modified")) != modified.as_ref() {
        loaded = load::get_doc(ctx, DOCTYPE, name, true).await?;
    }
    match loaded {
        Some(l) => Ok(DocState::from_loaded(l.doc, l.metas)),
        None => Err(load::not_found(ctx, DOCTYPE, name)),
    }
}

async fn new_layer(ctx: &mut Ctx, at: &Address, user: &str) -> FrappeResult<DocState> {
    let mut layer = DocState::new_doc(ctx, DOCTYPE).await?;
    let sidebar = at.sidebar.as_deref();
    layer
        .doc
        .set("sidebar", sidebar.map_or(Value::Null, Value::from));
    layer.doc.set("module", Value::from(at.module.as_str()));
    layer.doc.set("user", Value::from(user));
    Ok(layer)
}

// What Workspace calls.

/// `add_user_sidebar_item(module, user, item)`: one row in the layer of `user`, with the session user's
/// permissions.
pub async fn add_user_sidebar_item(
    ctx: &mut Ctx,
    module: &str,
    user: &str,
    item: &Item,
) -> FrappeResult<()> {
    add_item(ctx, module, user, item, false).await
}

/// `add_site_sidebar_item(module, item)`: one row in the site layer, without a permission check.
pub async fn add_site_sidebar_item(ctx: &mut Ctx, module: &str, item: &Item) -> FrappeResult<()> {
    add_item(ctx, module, "", item, true).await
}

async fn add_item(
    ctx: &mut Ctx,
    module: &str,
    user: &str,
    item: &Item,
    ignore_permissions: bool,
) -> FrappeResult<()> {
    let address = Address::of(ctx, module).await?;
    for mut layer in address.layers_for_an_addition(ctx, user).await? {
        append_once(ctx, &mut layer, item, ignore_permissions).await?;
    }
    Ok(())
}

/// `append_once(doc, item, ignore_permissions)`.
async fn append_once(
    ctx: &mut Ctx,
    layer: &mut DocState,
    item: &Item,
    ignore_permissions: bool,
) -> FrappeResult<()> {
    let (sidebar, module) = (text(&layer.doc, "sidebar"), text(&layer.doc, "module"));
    let offered = offered_item_types(ctx, sidebar.as_deref(), module.as_deref()).await?;
    let kind = item_type_columns(item).0;
    if !offered.iter().any(|t| kind == t.as_str()) {
        return Ok(());
    }
    let key = item_key(item);
    if rows(&layer.doc)
        .iter()
        .any(|r| item_key(&item_of(r)) == key)
    {
        return Ok(());
    }
    let mut row = item.clone();
    row.insert("added".into(), json!(1));
    let at = child::append(
        &mut layer.doc,
        &layer.metas,
        ITEMS,
        Value::Json(Json::Object(row)),
    )?;
    if let Some(row) = layer
        .doc
        .children
        .get_mut(ITEMS)
        .and_then(|r| r.get_mut(at))
    {
        set_item_type(row);
    }
    layer.flags.ignore_permissions = ignore_permissions;
    layer.flags.internal_use = Some(Use::InternalInsert);
    // `CustomSidebar._validate_links` is empty: rows only name documents.
    layer.flags.ignore_links = true;
    Box::pin(lifecycle::save(ctx, layer)).await
}

/// Owners of every layer whose rows match `filter` (`layers_holding`).
async fn layers_holding(ctx: &mut Ctx, filter: &str, params: &[Value]) -> FrappeResult<Vec<Row>> {
    Ok(karat_db::sql(
        &mut ctx.db,
        &format!(
            "SELECT DISTINCT layer.`name`, layer.`user` FROM `tabSidebar Item` item \
             JOIN `tabCustom Sidebar` layer ON item.`parent` = layer.`name` WHERE {filter}"
        ),
        params,
    )
    .await?)
}

const NAMES_PAGE: &str = "item.`parenttype` = 'Custom Sidebar' AND item.`item_type` = 'Workspace' AND item.`link_to` = ?";

/// `forget_layers(layers)`.
async fn forget_layers(ctx: &mut Ctx, layers: &[Row]) -> FrappeResult<()> {
    let users: HashSet<Option<String>> = layers.iter().map(|l| cell(l, "user")).collect();
    if users.contains(&None) {
        return forget_boot(ctx, None).await;
    }
    for user in &users {
        forget_boot(ctx, user.as_deref()).await?;
    }
    Ok(())
}

/// `remove_workspace_rows(link_to, owner)`: drop this page's rows from all layers. A layer of `owner` that becomes
/// empty is deleted too.
pub async fn remove_workspace_rows(
    ctx: &mut Ctx,
    link_to: &str,
    owner: Option<&str>,
) -> FrappeResult<()> {
    let page = [Value::from(link_to)];
    let layers = layers_holding(ctx, NAMES_PAGE, &page).await?;
    if layers.is_empty() {
        return Ok(());
    }
    lock_layer_writes(ctx).await?;
    karat_db::execute(
        &mut ctx.db,
        &format!(
            "DELETE item FROM `tabSidebar Item` item JOIN `tabCustom Sidebar` layer ON item.`parent` = layer.`name` \
             WHERE {NAMES_PAGE}"
        ),
        &page,
    )
    .await?;
    if let Some(owner) = owner {
        let owned: Vec<Value> = layers
            .iter()
            .filter(|l| cell(l, "user").as_deref() == Some(owner))
            .filter_map(|l| cell(l, "name").map(Value::Str))
            .collect();
        drop_layers_saying_nothing(ctx, &owned).await?;
    }
    forget_layers(ctx, &layers).await
}

/// `drop_layers_saying_nothing(names)`: delete layers without rows, label, and icon that do not hide a module layer
/// (`hides_a_module_layer`). All are judged before the first one is deleted, in `get_all` order (`creation`
/// descending).
async fn drop_layers_saying_nothing(ctx: &mut Ctx, layers: &[Value]) -> FrappeResult<()> {
    if layers.is_empty() {
        return Ok(());
    }
    let marks = vec!["?"; layers.len()].join(", ");
    let empty = names(
        ctx,
        &format!(
            "SELECT layer.`name` FROM `tabCustom Sidebar` layer WHERE layer.`name` IN ({marks}) \
             AND IFNULL(layer.`label`, '') = '' AND IFNULL(layer.`header_icon`, '') = '' \
             AND NOT EXISTS (SELECT 1 FROM `tabSidebar Item` item WHERE item.`parenttype` = 'Custom Sidebar' \
             AND item.`parent` = layer.`name`) \
             AND NOT EXISTS (SELECT 1 FROM `tabCustom Sidebar` older JOIN `tabSidebar` shell ON shell.`name` = layer.`sidebar` \
             WHERE shell.`not_a_desk_shell` = 0 AND IFNULL(layer.`module`, '') != '' AND older.`module` = layer.`module` \
             AND IFNULL(older.`sidebar`, '') = '' AND IFNULL(older.`user`, '') = IFNULL(layer.`user`, '')) \
             ORDER BY layer.`creation` DESC"
        ),
        layers,
    )
    .await?;
    let opts = DeleteOpts {
        force: true,
        ignore_permissions: true,
        ..DeleteOpts::default()
    };
    for name in empty {
        Box::pin(delete_doc(ctx, DOCTYPE, &Value::Str(name), &opts)).await?;
    }
    Ok(())
}

/// `relabel_workspace_rows(link_to, label)`: the new title in the added rows. A label the user chose in a reference
/// row stays.
pub async fn relabel_workspace_rows(ctx: &mut Ctx, link_to: &str, label: &str) -> FrappeResult<()> {
    let stale = format!(
        "{NAMES_PAGE} AND item.`added` = 1 AND (item.`label` != ? OR item.`label` IS NULL)"
    );
    let layers = layers_holding(ctx, &stale, &[Value::from(link_to), Value::from(label)]).await?;
    if layers.is_empty() {
        return Ok(());
    }
    lock_layer_writes(ctx).await?;
    karat_db::execute(
        &mut ctx.db,
        &format!(
            "UPDATE `tabSidebar Item` item JOIN `tabCustom Sidebar` layer ON item.`parent` = layer.`name` \
             SET item.`label` = ? WHERE {NAMES_PAGE} AND item.`added` = 1"
        ),
        &[Value::from(label), Value::from(link_to)],
    )
    .await?;
    forget_layers(ctx, &layers).await
}
