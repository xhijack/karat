//! Lapisan Custom Sidebar, jalur baca (FR-DESK-6; docs/m4/boot.md 2.5 butir 7, rencana M4 S6b N4).
//!
//! Upstream:
//!
//! - `desk/doctype/custom_sidebar/address.py:get_layers_for`: dokumen lapisan per shell, situs lalu user (alamatnya
//!   [`super::sidebar::layer_names_for`]; isi dokumen dibaca di sini tanpa `get_cached_doc`).
//! - `desk/doctype/custom_sidebar/custom_sidebar.py`: `merged_for_viewer`, `merged_arrangement`,
//!   `resolve_arrangement`, `without_hidden`.
//! - `desk/doctype/custom_sidebar/arrangement.py`: `resolve_rows`, `resolve_for_viewer`, `is_seen`, `key_aliases`,
//!   `by_fixed_key`, `apply_sidebar_layer`, `is_anchored`, `apply_sidebar_row`, `apply_anchored_row`,
//!   `hidden_opinion`, `overrides`, `overridden`, `shape_added_item`, `is_section`, `nest`, `flatten`,
//!   `section_target`.
//! - `desk/doctype/sidebar/sidebar.py:allowed_added_item`.
//!
//! Penggabungnya `desk/layers.py` ([`super::keys::apply_layer`] dan [`super::keys::apply_layer_anchored`]). Dua
//! bentuk lapisan: lapisan lama (tanpa `anchors` di semua baris) menyimpan seluruh susunan, lapisan simpanan editor
//! hanya menyimpan perubahan (`overrides`, `anchors`) dan diterapkan sebagai pohon section (`nest` lalu `flatten`).
//!
//! `attach_report` untuk baris tambahan (`shape_added_item`) butuh DB, sedangkan penggabung sinkron. Karat
//! menjalankannya sesudah penggabungan untuk setiap entri `added` yang belum ber-`report` ([`attach_added_reports`]):
//! hasilnya sama, karena `report` adalah key terakhir `shape_added_item` dan key yang ditambahkan sesudahnya selama
//! penggabungan (`parent_key`, `above_sections`) dibuang `flatten`.
//!
//! Jalur tulis (editor, `reduce_arrangement`, `delta_row`, `save_*`) tidak di-port (K-b, S-HTTP-02).

use indexmap::IndexMap;
use karat_core::{Ctx, FrappeResult, Value};
use serde_json::{Value as Json, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::NavCtx;
use super::keys::{
    Attempt, HiddenMap, Item, anchor_attempts, apply_layer, apply_layer_anchored, is_computed_key,
    is_linked, item_key, payload_columns, stated_hidden,
};
use super::sidebar::{ItemType, attach_report, filter_sidebar_items, layer_names_for, visible};
use super::workspaces::json_truthy;

/// `arrangement.py:SECTION`.
pub const SECTION: &str = "Section Break";

/// `arrangement.py:ADDED_ITEM_FIELDS`: kolom baris yang berupa item (bukan rujukan), urutan upstream.
const ADDED_ITEM_FIELDS: [&str; 15] = [
    "type",
    "label",
    "link_type",
    "link_to",
    "icon",
    "child",
    "indent",
    "collapsible",
    "keep_closed",
    "url",
    "show_arrow",
    "filters",
    "route",
    "route_options",
    "open_in_new_tab",
];

/// `arrangement.py:REFERENCE_FIELDS`: yang ditimpa baris rujukan lapisan lama (label atau ikon tidak kosong).
const REFERENCE_FIELDS: [&str; 2] = ["label", "icon"];

/// `arrangement.py:OVERRIDE_FIELDS`: kolom yang boleh diubah baris ber-anchor.
const OVERRIDE_FIELDS: [&str; 9] = [
    "label",
    "icon",
    "indent",
    "collapsible",
    "keep_closed",
    "show_arrow",
    "route_options",
    "navigate_to_tab",
    "open_in_new_tab",
];

/// Kolom `Sidebar Item` yang dibaca dari baris lapisan (`CustomSidebar.sidebar_items`).
const LAYER_ROW_FIELDS: [&str; 25] = [
    "name",
    "idx",
    "key",
    "item_type",
    "label",
    "link_doctype",
    "type",
    "link_type",
    "link_to",
    "icon",
    "child",
    "indent",
    "collapsible",
    "keep_closed",
    "url",
    "show_arrow",
    "filters",
    "route",
    "route_options",
    "navigate_to_tab",
    "open_in_new_tab",
    "is_default_module",
    "hidden",
    "added",
    "overrides",
];

/// Satu dokumen `Custom Sidebar` (`frappe.get_cached_doc("Custom Sidebar", name)`): kolom kepala dan baris
/// `sidebar_items` urut `idx`.
#[derive(Debug, Clone, PartialEq)]
pub struct SidebarLayer {
    pub name: String,
    pub module: Option<String>,
    pub sidebar: Option<String>,
    /// `user` apa adanya (`""` untuk lapisan situs).
    pub user: String,
    pub label: Json,
    pub header_icon: Json,
    pub rows: Vec<Item>,
}

fn text(v: Option<&Value>) -> Option<String> {
    match v {
        None | Some(Value::Null) => None,
        Some(Value::Str(s)) => Some(s.clone()),
        Some(other) => match other.to_json() {
            Json::String(s) => Some(s),
            j => Some(j.to_string()),
        },
    }
}

/// Baca satu dokumen lapisan beserta barisnya. None bila dokumennya sudah tidak ada.
pub async fn load_layer(ctx: &mut Ctx, name: &str) -> FrappeResult<Option<SidebarLayer>> {
    let head = karat_db::sql(
        &mut ctx.db,
        "SELECT `name`, `module`, `sidebar`, `user`, `label`, `header_icon` FROM `tabCustom Sidebar` \
         WHERE `name` = ?",
        &[Value::from(name)],
    )
    .await?;
    let Some(h) = head.first() else {
        return Ok(None);
    };
    let mut columns: Vec<String> = LAYER_ROW_FIELDS.iter().map(|f| format!("`{f}`")).collect();
    columns.push("`anchors`".into());
    let rows = karat_db::sql(
        &mut ctx.db,
        &format!(
            "SELECT {} FROM `tabSidebar Item` WHERE `parent` = ? AND `parenttype` = 'Custom Sidebar' \
             AND `parentfield` = 'sidebar_items' ORDER BY `idx` ASC",
            columns.join(", ")
        ),
        &[Value::from(name)],
    )
    .await?;
    let rows: Vec<Item> = rows
        .iter()
        .map(|r| r.iter().map(|(k, v)| (k.clone(), v.to_json())).collect())
        .collect();
    Ok(Some(SidebarLayer {
        name: text(h.get("name")).unwrap_or_default(),
        module: text(h.get("module")),
        sidebar: text(h.get("sidebar")),
        user: text(h.get("user")).unwrap_or_default(),
        label: h.get("label").map_or(Json::Null, Value::to_json),
        header_icon: h.get("header_icon").map_or(Json::Null, Value::to_json),
        rows,
    }))
}

/// Lapisan per shell: `address.py:get_layers_for(user, modules, shells)`. Dokumen yang sama (lapisan modul lama
/// untuk beberapa shell) dibaca sekali.
pub async fn get_layers_for(
    ctx: &mut Ctx,
    user: &str,
    modules: &[String],
    shells: &IndexMap<String, String>,
) -> FrappeResult<IndexMap<String, Vec<Arc<SidebarLayer>>>> {
    let names = layer_names_for(ctx, user, modules, shells).await?;
    let mut docs: HashMap<String, Option<Arc<SidebarLayer>>> = HashMap::new();
    let mut out: IndexMap<String, Vec<Arc<SidebarLayer>>> = IndexMap::new();
    for (shell, layer_names) in names {
        for name in layer_names {
            if !docs.contains_key(&name) {
                let doc = load_layer(ctx, &name).await?.map(Arc::new);
                docs.insert(name.clone(), doc);
            }
            // `get_cached_doc` untuk dokumen yang hilang di antara dua query: DoesNotExistError upstream; di sini
            // tidak terjadi dalam satu transaksi baca.
            if let Some(Some(doc)) = docs.get(&name) {
                out.entry(shell.clone()).or_default().push(Arc::clone(doc));
            }
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------------------------
// Section sebagai pohon
// ---------------------------------------------------------------------------------------------------------------

/// `arrangement.py:is_section(item)`.
pub fn is_section(item: &Item) -> bool {
    item.get("type").and_then(Json::as_str) == Some(SECTION)
}

/// `arrangement.py:nest(items)`: setiap item diberi section tempatnya digambar sebagai `parent_key`. Baris `child`
/// tanpa section di atasnya ditandai `above_sections`.
pub fn nest(items: &mut [Item]) {
    let mut section: Option<String> = None;
    for item in items.iter_mut() {
        if is_section(item) {
            section = Some(item_key(item));
            item.insert("parent_key".into(), Json::Null);
        } else {
            let child = json_truthy(item.get("child"));
            let parent = if child {
                section.clone().map_or(Json::Null, Json::String)
            } else {
                Json::Null
            };
            item.insert("parent_key".into(), parent);
            if child && section.is_none() {
                item.insert("above_sections".into(), json!(1));
            }
        }
    }
}

/// `arrangement.py:flatten(items)`: pohon yang sudah ditempatkan ditulis kembali sebagai daftar datar (section lalu
/// anggotanya). `child` diisi dari tempat akhir, `parent_key` dibuang.
pub fn flatten(items: Vec<Item>) -> Vec<Item> {
    let sections: HashSet<String> = items
        .iter()
        .filter(|i| is_section(i))
        .map(item_key)
        .collect();
    let mut members: HashMap<String, Vec<Item>> = HashMap::new();
    let mut top: Vec<Item> = Vec::new();
    for mut item in items {
        let parent = item.shift_remove("parent_key");
        match parent {
            Some(Json::String(p)) if sections.contains(&p) && !is_section(&item) => {
                members.entry(p).or_default().push(item);
            }
            _ => top.push(item),
        }
    }
    let mut flat = Vec::new();
    let mut above_sections = true;
    for mut item in top {
        above_sections = above_sections && !is_section(&item);
        let above = item
            .shift_remove("above_sections")
            .is_some_and(|v| json_truthy(Some(&v)));
        item.insert("child".into(), json!(i32::from(above && above_sections)));
        let key = item_key(&item);
        flat.push(item);
        if let Some(list) = members.remove(&key) {
            for mut member in list {
                member.shift_remove("above_sections");
                member.insert("child".into(), json!(1));
                flat.push(member);
            }
        }
    }
    flat
}

/// `arrangement.py:section_target(item, name, field, present)`: hanya section yang menampung anggota, dan section
/// tidak pernah di dalam section lain.
pub fn section_target(item: &Item, name: &str, field: &str, present: &[Item]) -> Option<String> {
    // `present = {key(item): item for item in merged}`: entri terakhir per kunci.
    let target = present.iter().rev().find(|i| item_key(i) == name)?;
    if field == "parent_key" {
        return (is_section(target) && !is_section(item)).then(|| name.to_owned());
    }
    if is_section(item)
        && let Some(p) = target.get("parent_key").filter(|p| json_truthy(Some(p)))
    {
        return match p {
            Json::String(s) => Some(s.clone()),
            other => Some(other.to_string()),
        };
    }
    Some(name.to_owned())
}

// ---------------------------------------------------------------------------------------------------------------
// Apa yang dilakukan satu baris terhadap item yang dinamainya
// ---------------------------------------------------------------------------------------------------------------

/// `arrangement.py:is_anchored(rows)`: lapisan yang hanya menyimpan perubahannya (ada baris dengan `anchors` bukan
/// None).
pub fn is_anchored(rows: &[Item]) -> bool {
    rows.iter()
        .any(|r| r.get("anchors").is_some_and(|a| !a.is_null()))
}

/// `arrangement.py:overrides(row)`: label/ikon tidak kosong yang ditimpa baris rujukan lapisan lama.
pub fn overrides(row: &Item) -> Vec<(String, Json)> {
    REFERENCE_FIELDS
        .iter()
        .filter_map(|f| {
            row.get(*f)
                .filter(|v| json_truthy(Some(v)))
                .map(|v| ((*f).to_owned(), v.clone()))
        })
        .collect()
}

/// `arrangement.py:overridden(row)`: kolom yang diubah baris ber-anchor, None bila tanpa daftar; rusak = kosong.
pub fn overridden(row: &Item) -> Option<Vec<String>> {
    let raw = row.get("overrides")?;
    let fields = match raw {
        Json::Null => return None,
        // `json.loads` gagal (ValueError, termasuk teks kosong) = [].
        Json::String(s) => match serde_json::from_str::<Json>(s) {
            Ok(v) => v,
            Err(_) => return Some(Vec::new()),
        },
        other => other.clone(),
    };
    Some(match fields {
        Json::Array(a) => a
            .iter()
            .filter_map(|f| f.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    })
}

/// `arrangement.py:hidden_opinion(row)`: pendapat baris ber-anchor tentang hidden, None bila diserahkan ke lapisan di
/// bawahnya.
pub fn hidden_opinion(row: &Item) -> Option<bool> {
    let fields = overridden(row);
    if json_truthy(row.get("added"))
        || fields
            .as_ref()
            .is_none_or(|f| f.iter().any(|x| x == "hidden"))
    {
        return Some(stated_hidden(row));
    }
    None
}

/// `arrangement.py:shape_added_item(row)` tanpa `attach_report` (dijalankan [`attach_added_reports`] sesudah
/// penggabungan): baris tambahan dalam bentuk payload item basis.
pub fn shape_added_item(row: &Item) -> Item {
    let mut item = Item::new();
    for f in ADDED_ITEM_FIELDS {
        item.insert(f.into(), row.get(f).cloned().unwrap_or(Json::Null));
    }
    let (t, lt) = payload_columns(row);
    item.insert("type".into(), t);
    item.insert("link_type".into(), lt);
    item.insert("key".into(), Json::String(item_key(row)));
    // `_(row.get("label"))`: identitas untuk `en` (boot bahasa lain ditahan guard S-BOOT-14).
    item.insert(
        "label".into(),
        row.get("label").cloned().unwrap_or(Json::Null),
    );
    item.insert(
        "tab".into(),
        row.get("navigate_to_tab").cloned().unwrap_or(Json::Null),
    );
    item.insert("added".into(), json!(1));
    item
}

/// `arrangement.py:apply_sidebar_row(row, item)`: satu baris lapisan lama.
pub fn apply_sidebar_row(row: &Item, item: Option<&Item>) -> Option<Item> {
    if json_truthy(row.get("added")) {
        return Some(shape_added_item(row));
    }
    let mut out = item?.clone();
    for (k, v) in overrides(row) {
        out.insert(k, v);
    }
    let child = row
        .get("child")
        .map_or(0, |c| i64::from(json_truthy(Some(c))) * int_of(c));
    out.insert("child".into(), json!(child));
    Some(out)
}

/// `int(row.child or 0)` untuk nilai sel Check.
fn int_of(v: &Json) -> i64 {
    match v {
        Json::Number(n) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f.trunc() as i64))
            .unwrap_or(0),
        Json::Bool(b) => i64::from(*b),
        Json::String(s) => s.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

/// `arrangement.py:apply_anchored_row(row, item)`: satu baris lapisan ber-anchor, hanya kolom di `overrides`.
pub fn apply_anchored_row(row: &Item, item: Option<&Item>) -> Option<Item> {
    if json_truthy(row.get("added")) {
        let mut shaped = shape_added_item(row);
        shaped.insert(
            "parent_key".into(),
            item.and_then(|i| i.get("parent_key").cloned())
                .unwrap_or(Json::Null),
        );
        return Some(shaped);
    }
    let mut out = item?.clone();
    match overridden(row) {
        None => {
            for (k, v) in overrides(row) {
                out.insert(k, v);
            }
        }
        Some(fields) => {
            for f in fields
                .iter()
                .filter(|f| OVERRIDE_FIELDS.contains(&f.as_str()))
            {
                let name = if f == "navigate_to_tab" { "tab" } else { f };
                out.insert(
                    name.to_owned(),
                    row.get(f.as_str()).cloned().unwrap_or(Json::Null),
                );
            }
        }
    }
    Some(out)
}

/// `arrangement.py:apply_sidebar_layer(items, rows, hidden)`: lewat anchor bila lapisan menyimpan perubahan saja,
/// selain itu sebagai susunan utuh.
pub fn apply_sidebar_layer(
    mut items: Vec<Item>,
    rows: &[Item],
    hidden: &mut HiddenMap,
) -> Vec<Item> {
    if !is_anchored(rows) {
        return apply_layer(items, rows, hidden, &item_key, &mut apply_sidebar_row, true);
    }
    nest(&mut items);
    let placed = apply_layer_anchored(
        items,
        rows,
        hidden,
        &item_key,
        &mut apply_anchored_row,
        &hidden_opinion,
        &section_target,
    );
    flatten(placed)
}

/// `arrangement.py:key_aliases(items)`: identitas lama item berkunci tetap -> kunci tetapnya.
pub fn key_aliases(items: &[Item]) -> HashMap<String, String> {
    let mut aliases = HashMap::new();
    for item in items {
        let Some(key) = item.get("key").and_then(Json::as_str) else {
            continue;
        };
        if key.is_empty() || key.contains('|') || is_computed_key(key) {
            continue;
        }
        let mut unkeyed = item.clone();
        unkeyed.insert("key".into(), Json::Null);
        let computed = item_key(&unkeyed);
        if computed != key {
            aliases.insert(computed, key.to_owned());
        }
    }
    aliases
}

/// `arrangement.py:by_fixed_key(row, aliases)`: baris yang menamai (dan meng-anchor ke) item berkunci tetap lewat
/// identitas lamanya dibaca dengan kunci tetap itu.
pub fn by_fixed_key(row: &Item, aliases: &HashMap<String, String>) -> Item {
    let named = item_key(row);
    let attempts = anchor_attempts(row.get("anchors"));
    let rename = |v: &Json| -> Json {
        match v.as_str().and_then(|s| aliases.get(s)) {
            Some(k) => Json::String(k.clone()),
            None => v.clone(),
        }
    };
    let renamed: Vec<Attempt> = attempts
        .iter()
        .map(|a| Attempt {
            after: rename(&a.after),
            before: rename(&a.before),
            parent_key: rename(&a.parent_key),
        })
        .collect();
    let alias = aliases.get(&named);
    if alias.is_none() && renamed == attempts {
        return row.clone();
    }
    let mut copy = row.clone();
    if let Some(k) = alias
        && !json_truthy(copy.get("added"))
    {
        copy.insert("key".into(), Json::String(k.clone()));
    }
    if renamed != attempts {
        // `json.dumps(renamed)`; `anchor_attempts` membacanya kembali apa adanya.
        let list = Json::Array(renamed.iter().map(Attempt::to_json).collect());
        copy.insert(
            "anchors".into(),
            Json::String(karat_core::json::py_json_dumps(&list)),
        );
    }
    copy
}

/// `arrangement.py:resolve_rows(items, layers, visible)`: lipat setiap lapisan ke `items`, masing-masing dengan
/// aturannya sendiri. `visible` hanya untuk penggabungan atas nama user yang tidak melihat semuanya.
pub fn resolve_rows(
    items: &[Item],
    layers: &[&[Item]],
    visible: Option<&dyn Fn(&Item) -> bool>,
) -> (Vec<Item>, HiddenMap) {
    let mut resolved: Vec<Item> = items.to_vec();
    let mut hidden: HiddenMap = IndexMap::new();
    for item in &resolved {
        hidden.insert(item_key(item), json_truthy(item.get("hidden")));
    }
    let aliases = key_aliases(&resolved);
    for rows in layers {
        let owned: Vec<Item>;
        let rows: &[Item] = if aliases.is_empty() {
            rows
        } else {
            owned = rows.iter().map(|r| by_fixed_key(r, &aliases)).collect();
            &owned
        };
        match visible {
            Some(seen) if !is_anchored(rows) => {
                let (shown, unseen): (Vec<Item>, Vec<Item>) =
                    resolved.into_iter().partition(|i| seen(i));
                resolved = apply_sidebar_layer(shown, rows, &mut hidden);
                resolved.extend(unseen);
            }
            _ => resolved = apply_sidebar_layer(resolved, rows, &mut hidden),
        }
    }
    (resolved, hidden)
}

/// `arrangement.py:is_seen(item)`: baris yang lolos filter izin, atau tambahan lapisan (dicek pemanggil).
pub fn is_seen(item: &Item) -> bool {
    json_truthy(item.get("added")) || !json_truthy(item.get("unseen"))
}

/// `custom_sidebar.py:without_hidden(resolved, hidden)`: item yang dirender dan kunci yang disembunyikan lapisan.
pub fn without_hidden(resolved: Vec<Item>, hidden: &HiddenMap) -> (Vec<Item>, HashSet<String>) {
    let mut kept = Vec::with_capacity(resolved.len());
    for mut item in resolved {
        if hidden.get(&item_key(&item)).copied().unwrap_or(false) {
            continue;
        }
        item.shift_remove("hidden");
        kept.push(item);
    }
    let keys = hidden
        .iter()
        .filter(|(_, h)| **h)
        .map(|(k, _)| k.clone())
        .collect();
    (kept, keys)
}

/// `attach_report` untuk entri tambahan lapisan (`shape_added_item`), sesudah penggabungan (lihat dokumen modul).
pub async fn attach_added_reports(ctx: &mut Ctx, items: &mut [Item]) -> FrappeResult<()> {
    for item in items.iter_mut() {
        if !json_truthy(item.get("added")) || item.contains_key("report") {
            continue;
        }
        let link_type = item.get("link_type").cloned().unwrap_or(Json::Null);
        let link_to = item.get("link_to").cloned().unwrap_or(Json::Null);
        attach_report(ctx, item, &link_type, &link_to).await?;
    }
    Ok(())
}

fn layer_rows(layers: &[Arc<SidebarLayer>]) -> Vec<&[Item]> {
    layers.iter().map(|l| l.rows.as_slice()).collect()
}

/// `arrangement.py:resolve_for_viewer(rows, layers, perm_ctx, check_permission)`: baris basis sidebar dengan
/// lapisan, seperti yang boleh dilihat user. Lapisan ber-anchor diterapkan sebelum filter izin.
pub async fn resolve_for_viewer(
    ctx: &mut Ctx,
    nav: &mut NavCtx,
    types: &IndexMap<String, ItemType>,
    rows: &[Item],
    layers: &[Arc<SidebarLayer>],
    check_permission: bool,
) -> FrappeResult<(Vec<Item>, HiddenMap)> {
    let layer_rows = layer_rows(layers);
    if !check_permission || !layer_rows.iter().any(|r| is_anchored(r)) {
        let base = filter_sidebar_items(ctx, nav, types, rows, check_permission, false).await?;
        return Ok(resolve_rows(&base, &layer_rows, None));
    }
    let everything = filter_sidebar_items(ctx, nav, types, rows, true, true).await?;
    let (resolved, hidden) = resolve_rows(&everything, &layer_rows, Some(&is_seen));
    Ok((resolved.into_iter().filter(is_seen).collect(), hidden))
}

/// `custom_sidebar.py:merged_for_viewer(rows, layers, perm_ctx)`: susunan yang dirender untuk satu user dan kunci
/// yang disembunyikan lapisan.
pub async fn merged_for_viewer(
    ctx: &mut Ctx,
    nav: &mut NavCtx,
    types: &IndexMap<String, ItemType>,
    rows: &[Item],
    layers: &[Arc<SidebarLayer>],
) -> FrappeResult<(Vec<Item>, HashSet<String>)> {
    let (resolved, hidden) = resolve_for_viewer(ctx, nav, types, rows, layers, true).await?;
    let (mut kept, hidden) = without_hidden(resolved, &hidden);
    attach_added_reports(ctx, &mut kept).await?;
    Ok((kept, hidden))
}

/// `custom_sidebar.py:merged_arrangement(items, layers)`: susunan yang dirender dari `items` dan kunci yang
/// disembunyikan.
pub async fn merged_arrangement(
    ctx: &mut Ctx,
    items: &[Item],
    layers: &[Arc<SidebarLayer>],
) -> FrappeResult<(Vec<Item>, HashSet<String>)> {
    let (resolved, hidden) = resolve_rows(items, &layer_rows(layers), None);
    let (mut kept, hidden) = without_hidden(resolved, &hidden);
    attach_added_reports(ctx, &mut kept).await?;
    Ok((kept, hidden))
}

/// `sidebar.py:allowed_added_item(item, perm_ctx)`: item tambahan lapisan hanya bila user boleh melihatnya. Baris
/// yang tidak menaut (Section Break, spacer) tidak pernah diblok.
pub async fn allowed_added_item(
    ctx: &mut Ctx,
    nav: &mut NavCtx,
    types: &IndexMap<String, ItemType>,
    item: &Item,
) -> FrappeResult<bool> {
    if !json_truthy(item.get("added")) || !is_linked(item) {
        return Ok(true);
    }
    Ok(visible(ctx, nav, types, std::slice::from_ref(item))
        .await?
        .first()
        .copied()
        .unwrap_or(false))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn item(v: Json) -> Item {
        match v {
            Json::Object(m) => m,
            _ => panic!("bukan objek"),
        }
    }

    fn link(dt: &str) -> Item {
        item(
            json!({"key": format!("Link|DocType|{dt}||"), "type": "Link", "link_type": "DocType",
                    "link_to": dt, "label": dt, "child": 0}),
        )
    }

    fn section(label: &str) -> Item {
        let mut s =
            item(json!({"type": "Section Break", "label": label, "link_to": null, "child": 0}));
        let k = item_key(&s);
        s.insert("key".into(), json!(k));
        s
    }

    fn labels(items: &[Item]) -> Vec<String> {
        items
            .iter()
            .map(|i| {
                let c = if json_truthy(i.get("child")) {
                    "  "
                } else {
                    ""
                };
                format!("{c}{}", i["label"].as_str().unwrap_or("-"))
            })
            .collect()
    }

    fn row(v: Json) -> Item {
        item(v)
    }

    #[test]
    fn nest_dan_flatten_bolak_balik() {
        let mut a = link("A");
        a.insert("child".into(), json!(1));
        let s = section("S");
        let mut b = link("B");
        b.insert("child".into(), json!(1));
        let c = link("C");
        let mut items = vec![a, s, b, c];
        nest(&mut items);
        assert_eq!(items[0]["parent_key"], Json::Null);
        assert_eq!(items[0]["above_sections"], json!(1));
        assert_eq!(items[2]["parent_key"], items[1]["key"]);
        assert_eq!(items[3]["parent_key"], Json::Null);
        let flat = flatten(items);
        assert_eq!(labels(&flat), vec!["  A", "S", "  B", "C"]);
        assert!(flat.iter().all(|i| !i.contains_key("parent_key")));
        assert!(flat.iter().all(|i| !i.contains_key("above_sections")));
    }

    #[test]
    fn lapisan_anchor_hanya_memindah_yang_ber_anchor() {
        // Rekaman fixture v4 kt4-layer-4: relabel, sembunyikan, pindah Workspace sesudah URL, tambah sesudahnya.
        let base = vec![
            link("KT Simple"),
            link("KT Submittable"),
            link("KT Validate"),
            item(
                json!({"key": "Link|URL||https://example.com/kt4|", "type": "Link", "link_type": "URL",
                        "link_to": null, "url": "https://example.com/kt4", "label": "U", "child": 0}),
            ),
            link("Last"),
            item(
                json!({"key": "Link|Workspace|KT Workspace||", "type": "Link", "link_type": "Workspace",
                        "link_to": "KT Workspace", "label": "W", "child": 0}),
            ),
        ];
        let rows = vec![
            row(
                json!({"item_type": "DocType", "link_doctype": "DocType", "link_to": "KT Submittable",
                       "label": "Submittable Saya", "hidden": 0, "added": 0, "child": 0,
                       "anchors": "[]", "overrides": "[\"label\"]"}),
            ),
            row(
                json!({"item_type": "DocType", "link_doctype": "DocType", "link_to": "KT Validate",
                       "label": null, "hidden": 1, "added": 0, "child": 0,
                       "anchors": "[]", "overrides": "[\"hidden\"]"}),
            ),
            row(
                json!({"item_type": "Workspace", "link_doctype": "Workspace", "link_to": "KT Workspace",
                       "label": null, "hidden": 0, "added": 0, "child": 0,
                       "anchors": "[{\"after\": \"Link|URL||https://example.com/kt4|\"}]", "overrides": "[]"}),
            ),
            row(
                json!({"item_type": "DocType", "link_doctype": "DocType", "link_to": "KT Owned Export",
                       "label": "KT Owned Export", "hidden": 0, "added": 1, "child": 0,
                       "anchors": "[{\"after\": \"Link|Workspace|KT Workspace||\"}]", "overrides": null}),
            ),
        ];
        let (resolved, hidden) = resolve_rows(&base, &[&rows], None);
        let (kept, hidden) = without_hidden(resolved, &hidden);
        assert_eq!(
            labels(&kept),
            vec![
                "KT Simple",
                "Submittable Saya",
                "U",
                "W",
                "KT Owned Export",
                "Last"
            ]
        );
        assert!(hidden.contains("Link|DocType|KT Validate||"));
        let added = &kept[4];
        assert_eq!(added["added"], json!(1));
        assert_eq!(added["key"], json!("Link|DocType|KT Owned Export||"));
        let order: Vec<&str> = added.keys().map(String::as_str).collect();
        assert_eq!(
            order,
            vec![
                "type",
                "label",
                "link_type",
                "link_to",
                "icon",
                "child",
                "indent",
                "collapsible",
                "keep_closed",
                "url",
                "show_arrow",
                "filters",
                "route",
                "route_options",
                "open_in_new_tab",
                "key",
                "tab",
                "added"
            ]
        );
    }

    #[test]
    fn hidden_opinion_dan_overridden() {
        let r = row(json!({"overrides": "[\"label\"]", "hidden": 1}));
        assert_eq!(hidden_opinion(&r), None);
        let r = row(json!({"overrides": "[\"hidden\"]", "hidden": 1}));
        assert_eq!(hidden_opinion(&r), Some(true));
        let r = row(json!({"overrides": null, "hidden": 0}));
        assert_eq!(hidden_opinion(&r), Some(false));
        let r = row(json!({"overrides": "rusak", "hidden": 1}));
        assert_eq!(overridden(&r), Some(vec![]));
        assert_eq!(hidden_opinion(&r), None);
        let r = row(json!({"overrides": "[1, \"icon\"]"}));
        assert_eq!(overridden(&r), Some(vec!["icon".to_owned()]));
    }

    #[test]
    fn lapisan_lama_tambahan_saja_ke_akhir() {
        let base = vec![link("A"), link("B")];
        let rows = vec![row(
            json!({"item_type": "Workspace", "link_doctype": "Workspace",
                                    "link_to": "P", "label": "P", "added": 1, "hidden": 0, "child": 0,
                                    "anchors": null}),
        )];
        let (resolved, _) = resolve_rows(&base, &[&rows], None);
        assert_eq!(labels(&resolved), vec!["A", "B", "P"]);
        // Rujukan: label tidak kosong menimpa; child dinyatakan baris.
        let rows = vec![row(
            json!({"type": "Link", "link_type": "DocType", "link_to": "B",
                                    "label": "Bee", "icon": "", "child": 1, "added": 0}),
        )];
        let (resolved, _) = resolve_rows(&base, &[&rows], None);
        assert_eq!(labels(&resolved), vec!["  Bee", "A"]);
    }

    #[test]
    fn section_target_aturan_desk() {
        let s = section("S");
        let mut m = link("M");
        m.insert("parent_key".into(), s["key"].clone());
        let present = vec![s.clone(), m.clone()];
        let sk = s["key"].as_str().unwrap();
        // parent_key hanya ke section, dan bukan untuk section.
        assert_eq!(
            section_target(&link("X"), sk, "parent_key", &present),
            Some(sk.to_owned())
        );
        assert_eq!(
            section_target(&section("T"), sk, "parent_key", &present),
            None
        );
        assert_eq!(
            section_target(&link("X"), "Link|DocType|M||", "parent_key", &present),
            None
        );
        // Section di samping anggota pindah ke samping section anggota itu.
        assert_eq!(
            section_target(&section("T"), "Link|DocType|M||", "after", &present),
            Some(sk.to_owned())
        );
        assert_eq!(
            section_target(&link("X"), "tidak-ada", "after", &present),
            None
        );
    }

    // Kasus `desk/doctype/custom_sidebar/test_anchored_layers.py` (TestSectionMembershipTravelsWithMoves,
    // TestPlacement), diterjemahkan ke baris lapisan tersimpan: `#Nama` section, `  Nama` anggota section di atasnya.

    fn spec_item(spec: &str) -> Item {
        let name = spec.trim();
        if let Some(label) = name.strip_prefix('#') {
            return section(label);
        }
        let mut i = link(name);
        i.insert("child".into(), json!(i32::from(spec.starts_with(' '))));
        i
    }

    fn sidebar(specs: &[&str]) -> Vec<Item> {
        specs.iter().map(|s| spec_item(s)).collect()
    }

    fn key_of(spec: &str) -> String {
        item_key(&spec_item(spec))
    }

    fn drawn(items: &[Item]) -> Vec<String> {
        items
            .iter()
            .map(|e| {
                if is_section(e) {
                    format!("#{}", e["label"].as_str().unwrap())
                } else {
                    let c = if json_truthy(e.get("child")) {
                        "  "
                    } else {
                        ""
                    };
                    format!("{c}{}", e["link_to"].as_str().unwrap())
                }
            })
            .collect()
    }

    fn shown(base: &[Item], layers: &[&[Item]]) -> Vec<String> {
        let (resolved, hidden) = resolve_rows(base, layers, None);
        let (kept, _) = without_hidden(resolved, &hidden);
        drawn(&kept)
    }

    /// Baris ber-anchor yang hanya memindah `spec` (tanpa override).
    fn moved(spec: &str, anchors: Json) -> Item {
        let mut r = spec_item(spec);
        r.insert("overrides".into(), json!("[]"));
        r.insert(
            "anchors".into(),
            json!(karat_core::json::py_json_dumps(&anchors)),
        );
        r
    }

    #[test]
    fn section_yang_dipindah_membawa_anggotanya() {
        let base = sidebar(&["A", "#S", "  B", "  C", "#T", "  D"]);
        let rows = vec![moved("#T", json!([{"before": key_of("A")}]))];
        assert_eq!(
            shown(&base, &[&rows]),
            ["#T", "  D", "A", "#S", "  B", "  C"]
        );
    }

    #[test]
    fn item_masuk_dan_keluar_section() {
        let base = sidebar(&["A", "B", "#S", "  C"]);
        let into = vec![moved("B", json!([{"after": key_of("  C")}]))];
        assert_eq!(shown(&base, &[&into]), ["A", "#S", "  C", "  B"]);
        // Keluar dari section tanpa pindah tempat: anchor `after` ke section, bukan ke anggota.
        let base = sidebar(&["A", "#S", "  B", "  C"]);
        let out = vec![moved("  C", json!([{"after": key_of("#S")}]))];
        assert_eq!(shown(&base, &[&out]), ["A", "#S", "  B", "C"]);
    }

    #[test]
    fn anchor_cadangan_menjaga_keanggotaan() {
        // A pernah dipindah ke S di antara B dan C; B lalu C dibuang app.
        let rows = vec![moved(
            "A",
            json!([{"after": key_of("  B")}, {"before": key_of("  C")}, {"parent_key": key_of("#S")}]),
        )];
        let later = sidebar(&["A", "#S", "  C"]);
        assert_eq!(shown(&later, &[&rows]), ["#S", "  A", "  C"]);
        let later = sidebar(&["A", "#S", "  D"]);
        assert_eq!(shown(&later, &[&rows]), ["#S", "  D", "  A"]);
    }

    #[test]
    fn section_tidak_pernah_di_dalam_section_lain() {
        let base = sidebar(&["#S", "  A", "#T", "  B", "  C"]);
        let beside = vec![moved("#S", json!([{"after": key_of("  B")}]))];
        assert_eq!(shown(&base, &[&beside]), ["#T", "  B", "  C", "#S", "  A"]);
        let into = vec![moved("#S", json!([{"parent_key": key_of("#T")}]))];
        assert_eq!(shown(&base, &[&into]), drawn(&base));
    }

    #[test]
    fn dua_lapisan_anchor_tersusun() {
        // Situs memindah S ke atas, user menukar B dan C di dalamnya.
        let base = sidebar(&["A", "#S", "  B", "  C", "D"]);
        let site = vec![moved("#S", json!([{"before": key_of("A")}]))];
        let user = vec![moved("  B", json!([{"after": key_of("  C")}]))];
        assert_eq!(
            shown(&base, &[&site, &user]),
            ["#S", "  C", "  B", "A", "D"]
        );
    }

    #[test]
    fn menyembunyikan_section_dan_relabel_tanpa_pendapat_hidden() {
        let base = sidebar(&["A", "#S", "  B"]);
        let mut hide = moved("#S", json!([]));
        hide.insert("overrides".into(), json!("[\"hidden\"]"));
        hide.insert("hidden".into(), json!(1));
        let (resolved, hidden) = resolve_rows(&base, &[std::slice::from_ref(&hide)], None);
        assert_eq!(hidden.get(&key_of("#S")), Some(&true));
        assert_eq!(drawn(&resolved), ["A", "#S", "  B"]);
        // Lapisan situs menyembunyikan A; relabel user tanpa `hidden` di overrides tidak membukanya.
        let mut site_hide = moved("A", json!([]));
        site_hide.insert("overrides".into(), json!("[\"hidden\"]"));
        site_hide.insert("hidden".into(), json!(1));
        let mut relabel = moved("A", json!([]));
        relabel.insert("overrides".into(), json!("[\"label\"]"));
        relabel.insert("label".into(), json!("Aa"));
        assert_eq!(
            shown(&base, &[&[site_hide.clone()], &[relabel]]),
            ["#S", "  B"]
        );
        // Baris user yang menyatakan hidden 0 membukanya kembali.
        let mut unhide = moved("A", json!([]));
        unhide.insert("overrides".into(), json!("[\"hidden\"]"));
        unhide.insert("hidden".into(), json!(0));
        assert_eq!(shown(&base, &[&[site_hide], &[unhide]]), ["A", "#S", "  B"]);
    }

    #[test]
    fn nest_flatten_mengikuti_gambar_desk() {
        let mut items = sidebar(&["#S", "  A", "B", "  C"]);
        nest(&mut items);
        assert_eq!(drawn(&flatten(items)), ["#S", "  A", "  C", "B"]);
    }

    #[test]
    fn kunci_tetap_alias() {
        let mut fixed = link("A");
        fixed.insert("key".into(), json!("kunci-a"));
        let aliases = key_aliases(&[fixed]);
        assert_eq!(
            aliases.get("Link|DocType|A||").map(String::as_str),
            Some("kunci-a")
        );
        let r = row(
            json!({"type": "Link", "link_type": "DocType", "link_to": "A", "label": "x",
                           "anchors": "[{\"after\": \"Link|DocType|A||\"}]"}),
        );
        let c = by_fixed_key(&r, &aliases);
        assert_eq!(c["key"], json!("kunci-a"));
        assert_eq!(anchor_attempts(c.get("anchors"))[0].after, json!("kunci-a"));
    }
}
