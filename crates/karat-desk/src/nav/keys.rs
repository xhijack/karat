//! Identitas item sidebar dan penggabung lapisan navigasi (FR-DESK-6; docs/m4/boot.md 2.5 butir 5, bagian 6 butir 4,
//! 7.7; rencana M4 S6a).
//!
//! - Kolom payload item (`desk/doctype/sidebar_item/sidebar_item.py`: `payload_columns`, `as_item_type_columns`,
//!   `item_type_columns`, `as_payload_row`): bentuk lama `type`/`link_type` dan bentuk item type
//!   `item_type`/`link_doctype`.
//! - Identitas (`desk/doctype/sidebar/sidebar.py`: `is_linked`, `item_key`, `unlinked_key`, `is_computed_key`,
//!   `shell_slug`). Item tak bertaut memakai `sha1("<type>|<label>")[:10]` (crate `sha1`, M4-D6).
//! - Penggabung lapisan (`desk/layers.py`: `resolve_layers`, `apply_layer`, `stated_hidden`), dipakai bersama sidebar
//!   (`custom_sidebar.py`) dan dock (`dock.py:resolve_app_dock`). Mode anchor (`apply_layer(anchored=True)`,
//!   `anchor_layer`, `anchor_attempts`, `place_by_anchors`, `first_resolving`, `resolve_attempt`, `leads_back`,
//!   `place`, `subtree`, `end_of`, `beneath`, `index_of`) ada di [`apply_layer_anchored`]; jalur baca Custom Sidebar
//!   yang memakainya ada di `nav/layers.rs` (S6b N4).
//!
//! Baris dan entri sama-sama dict (`Map<String, Json>`), seperti `Row = Any` upstream yang hanya butuh `.get`.

use indexmap::IndexMap;
use serde_json::{Map, Value as Json};
use sha1::{Digest, Sha1};

use super::workspaces::json_truthy;

/// Satu baris atau entri navigasi (dict Python).
pub type Item = Map<String, Json>;

/// `sidebar_item.py:UNLINKED_PAYLOAD_TYPES`: item type yang `type` payload-nya bukan namanya sendiri.
const UNLINKED_PAYLOAD_TYPES: [(&str, &str); 2] =
    [("Section", "Section Break"), ("Spacer", "Spacer")];

/// `sidebar_item.py:DESK_LINK_TYPES`: jenis yang bisa dinamai `link_type`; masing-masing `type: Link` di payload.
pub const DESK_LINK_TYPES: [&str; 6] =
    ["DocType", "Page", "Report", "Workspace", "Dashboard", "URL"];

/// `sidebar_item.py:OLD_VALUES`: nilai lama menurut huruf kecilnya.
const OLD_VALUES: [&str; 9] = [
    "Link",
    "Section Break",
    "Spacer",
    "DocType",
    "Page",
    "Report",
    "Workspace",
    "Dashboard",
    "URL",
];

/// `sidebar.py:LINKED_IDENTITY_FIELDS`.
pub const LINKED_IDENTITY_FIELDS: [&str; 6] =
    ["type", "link_type", "link_to", "url", "filters", "route"];

/// `row.get(field)` dengan `None` untuk key yang tidak ada.
fn get(row: &Item, field: &str) -> Json {
    row.get(field).cloned().unwrap_or(Json::Null)
}

/// `str(v)` Python untuk nilai sel (teks apa adanya; angka dan nilai lain sebagai teks JSON).
fn py_text(v: &Json) -> String {
    match v {
        Json::String(s) => s.clone(),
        Json::Null => "None".into(),
        Json::Bool(true) => "True".into(),
        Json::Bool(false) => "False".into(),
        other => other.to_string(),
    }
}

/// `value or ""` lalu `str`: nilai falsy menjadi teks kosong.
fn or_empty(v: &Json) -> String {
    if json_truthy(Some(v)) {
        py_text(v)
    } else {
        String::new()
    }
}

/// `sidebar_item.py:as_item_type_columns(type, link_type)`: `item_type` dan `link_doctype` untuk baris berbentuk
/// lama, apa pun huruf besar/kecilnya.
pub fn as_item_type_columns(type_: &Json, link_type: &Json) -> (Json, Json) {
    // `OLD_VALUES.get(value.strip().lower(), value) if value else value`
    let fold = |v: &Json| -> Json {
        if !json_truthy(Some(v)) {
            return v.clone();
        }
        let Json::String(s) = v else {
            return v.clone();
        };
        let lowered = s.trim().to_lowercase();
        OLD_VALUES
            .iter()
            .find(|o| o.to_lowercase() == lowered)
            .map_or_else(|| v.clone(), |o| Json::String((*o).to_owned()))
    };
    let (t, lt) = (fold(type_), fold(link_type));
    match t.as_str() {
        Some("Section Break") => return (Json::String("Section".into()), lt),
        Some("Spacer") => return (t, lt),
        _ => {}
    }
    if json_truthy(Some(&t)) && t.as_str() != Some("Link") {
        return (t, lt);
    }
    if lt.as_str() == Some("URL") {
        return (Json::String("URL".into()), Json::Null);
    }
    // `return link_type or None, link_type or None`
    if json_truthy(Some(&lt)) {
        (lt.clone(), lt)
    } else {
        (Json::Null, Json::Null)
    }
}

/// `sidebar_item.py:item_type_columns(row)`: `item_type` dan `link_doctype` baris tersimpan atau entri payload.
pub fn item_type_columns(row: &Item) -> (Json, Json) {
    let item_type = get(row, "item_type");
    if json_truthy(Some(&item_type)) {
        return (item_type, get(row, "link_doctype"));
    }
    as_item_type_columns(&get(row, "type"), &get(row, "link_type"))
}

/// `sidebar_item.py:payload_columns(row)`: `type` dan `link_type` yang dibaca Desk untuk baris tersimpan atau entri
/// payload.
pub fn payload_columns(row: &Item) -> (Json, Json) {
    let item_type = get(row, "item_type");
    if !json_truthy(Some(&item_type)) {
        return (get(row, "type"), get(row, "link_type"));
    }
    let link_doctype = get(row, "link_doctype");
    let it = item_type.as_str().unwrap_or_default();
    if let Some((_, payload)) = UNLINKED_PAYLOAD_TYPES.iter().find(|(t, _)| *t == it) {
        return (Json::String((*payload).to_owned()), link_doctype);
    }
    if it == "URL" {
        return (Json::String("Link".into()), Json::String("URL".into()));
    }
    if DESK_LINK_TYPES.contains(&it) {
        let lt = if json_truthy(Some(&link_doctype)) {
            link_doctype
        } else {
            item_type.clone()
        };
        return (Json::String("Link".into()), lt);
    }
    (item_type, link_doctype)
}

/// `sidebar_item.py:as_payload_row(row)`: `type`/`link_type` menggantikan `item_type`/`link_doctype` (di tempat;
/// key `type`/`link_type` yang sudah ada mempertahankan posisinya).
pub fn as_payload_row(mut row: Item) -> Item {
    let (t, lt) = payload_columns(&row);
    row.insert("type".into(), t);
    row.insert("link_type".into(), lt);
    row.shift_remove("item_type");
    row.shift_remove("link_doctype");
    row
}

/// `sidebar.py:is_linked(item)`: baris yang menaut ke suatu tempat (bukan Section Break atau spacer).
pub fn is_linked(item: &Item) -> bool {
    json_truthy(item.get("link_to")) || json_truthy(item.get("url"))
}

/// `sidebar.py:item_key(item)`: identitas satu item sidebar.
///
/// Kunci tetap (tanpa `|`) menang; item bertaut memakai kolom `LINKED_IDENTITY_FIELDS` (`type`/`link_type` versi
/// payload, `|route` hanya bila ada); item tak bertaut memakai `key` tersimpan atau [`unlinked_key`].
pub fn item_key(item: &Item) -> String {
    let key = get(item, "key");
    let stored = json_truthy(Some(&key)).then(|| py_text(&key));
    if !is_linked(item) {
        return stored.unwrap_or_else(|| unlinked_key(item));
    }
    if let Some(k) = &stored
        && !k.contains('|')
    {
        return k.clone();
    }
    let (t, lt) = payload_columns(item);
    let columns = [
        or_empty(&t),
        or_empty(&lt),
        or_empty(&get(item, "link_to")),
        or_empty(&get(item, "url")),
        or_empty(&get(item, "filters")),
    ];
    let joined = columns.join("|");
    let route = get(item, "route");
    if json_truthy(Some(&route)) {
        format!("{joined}|{}", py_text(&route))
    } else {
        joined
    }
}

/// `sidebar.py:is_computed_key(key)`: bentuk kunci [`unlinked_key`] (10 heksadesimal kecil).
pub fn is_computed_key(key: &str) -> bool {
    key.len() == 10
        && key
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// `sidebar.py:unlinked_key(item)`: `sha1("<type payload>|<label>").hexdigest()[:10]`.
pub fn unlinked_key(item: &Item) -> String {
    let (t, _) = payload_columns(item);
    let identity = format!("{}|{}", or_empty(&t), or_empty(&get(item, "label")));
    let digest = Sha1::digest(identity.as_bytes());
    let mut hex = String::with_capacity(40);
    for b in digest.iter() {
        hex.push_str(&format!("{b:02x}"));
    }
    hex.truncate(10);
    hex
}

/// `sidebar.py:shell_slug(name)` (cermin `frappe.router.shell_slug`):
/// `re.sub(r"\s+", "-", name.lower().replace("&", " and ").strip())`.
pub fn shell_slug(name: &str) -> String {
    let lowered = name.to_lowercase().replace('&', " and ");
    let stripped = karat_core::pystr::py_strip(&lowered);
    let mut out = String::with_capacity(stripped.len());
    let mut in_space = false;
    for c in stripped.chars() {
        if karat_core::pystr::is_py_space(c) {
            if !in_space {
                out.push('-');
            }
            in_space = true;
        } else {
            out.push(c);
            in_space = false;
        }
    }
    out
}

/// `layers.py:stated_hidden(row)`: `bool(row.get("hidden"))`.
pub fn stated_hidden(row: &Item) -> bool {
    json_truthy(row.get("hidden"))
}

/// Peta hidden lintas lapisan (`dict[str, bool]`, urutan sisip).
pub type HiddenMap = IndexMap<String, bool>;

/// `layers.py:resolve_layers(base, layers, key=, apply_row=, keep_unnamed=)`: lipat setiap lapisan ke lapisan di
/// bawahnya; lapisan belakangan menang untuk urutan dan hidden.
///
/// `apply_row(row, entry_so_far)` mengembalikan entri pengganti, atau `None` (baris dilewati). Peta hidden diisi dari
/// `base` (`bool(item.get("hidden"))`) lalu tiap lapisan, dan tidak diterapkan di sini.
pub fn resolve_layers<K, A>(
    base: &[Item],
    layers: &[Vec<Item>],
    key: K,
    mut apply_row: A,
    keep_unnamed: bool,
) -> (Vec<Item>, HiddenMap)
where
    K: Fn(&Item) -> String,
    A: FnMut(&Item, Option<&Item>) -> Option<Item>,
{
    let mut resolved: Vec<Item> = base.to_vec();
    let mut hidden: HiddenMap = IndexMap::new();
    for item in base {
        hidden.insert(key(item), json_truthy(item.get("hidden")));
    }
    for rows in layers {
        resolved = apply_layer(
            resolved,
            rows,
            &mut hidden,
            &key,
            &mut apply_row,
            keep_unnamed,
        );
    }
    (resolved, hidden)
}

/// `layers.py:apply_layer(items, rows, hidden, key=, apply_row=, keep_unnamed=)` tanpa anchor dan dengan
/// `hidden_of = stated_hidden`. Mengubah `hidden`.
///
/// - Baris yang menamai entri yang sudah dinamai lapisan ini dilewati (posisi pertama menang).
/// - Lapisan yang tidak menamai apa pun tidak mengubah apa pun.
/// - `keep_unnamed = false` (dock): entri yang tidak dinamai dibuang.
/// - Lapisan yang semua barisnya tambahan (kunci tidak ada di daftar di bawahnya) ditaruh di akhir; selain itu entri
///   yang dinamai lebih dulu, lalu sisanya dalam urutan lama.
pub fn apply_layer<K, A>(
    items: Vec<Item>,
    rows: &[Item],
    hidden: &mut HiddenMap,
    key: &K,
    apply_row: &mut A,
    keep_unnamed: bool,
) -> Vec<Item>
where
    K: Fn(&Item) -> String,
    A: FnMut(&Item, Option<&Item>) -> Option<Item>,
{
    // `by_key = {key(item): item for item in items}`: kunci kembar, yang belakangan menang.
    let mut by_key: IndexMap<String, Item> = IndexMap::new();
    for item in &items {
        by_key.insert(key(item), item.clone());
    }
    let base_keys: std::collections::HashSet<String> = by_key.keys().cloned().collect();
    let mut arranged: Vec<String> = Vec::new();
    let mut named: std::collections::HashSet<String> = std::collections::HashSet::new();

    for row in rows {
        let row_key = key(row);
        if named.contains(&row_key) {
            continue;
        }
        let Some(entry) = apply_row(row, by_key.get(&row_key)) else {
            continue;
        };
        by_key.insert(row_key.clone(), entry);
        hidden.insert(row_key.clone(), stated_hidden(row));
        arranged.push(row_key.clone());
        named.insert(row_key);
    }

    if named.is_empty() {
        return items;
    }

    let arranged_items: Vec<Item> = arranged
        .iter()
        .filter_map(|k| by_key.get(k).cloned())
        .collect();
    if !keep_unnamed {
        return arranged_items;
    }
    let unnamed: Vec<Item> = items
        .into_iter()
        .filter(|item| !named.contains(&key(item)))
        .collect();
    if !arranged.is_empty() && arranged.iter().all(|k| !base_keys.contains(k)) {
        let mut out = unnamed;
        out.extend(arranged_items);
        return out;
    }
    let mut out = arranged_items;
    out.extend(unnamed);
    out
}

// ---------------------------------------------------------------------------------------------------------------
// Mode anchor (`layers.py`, `anchored=True`)
// ---------------------------------------------------------------------------------------------------------------

/// Satu percobaan anchor (`layers.py:Attempt`): `after`, `before`, dan `parent_key` seperti tersimpan (nilai JSON apa
/// pun; falsy = tidak ada).
#[derive(Debug, Clone, PartialEq)]
pub struct Attempt {
    pub after: Json,
    pub before: Json,
    pub parent_key: Json,
}

impl Attempt {
    /// Nilai per kolom dalam urutan `("after", "before", "parent_key")`.
    pub fn fields(&self) -> [(&'static str, &Json); 3] {
        [
            ("after", &self.after),
            ("before", &self.before),
            ("parent_key", &self.parent_key),
        ]
    }

    /// Bentuk dict (`{"after": .., "before": .., "parent_key": ..}`), untuk `json.dumps` ulang.
    pub fn to_json(&self) -> Json {
        let mut m = Map::new();
        for (k, v) in self.fields() {
            m.insert(k.into(), v.clone());
        }
        Json::Object(m)
    }
}

/// `layers.py:anchor_attempts(raw)`: anchor tersimpan sebagai daftar percobaan yang berbentuk benar; rusak = tanpa
/// anchor. Percobaan yang menamai `after` dan `before` sekaligus menamai dua posisi, jadi tidak menamai apa pun.
pub fn anchor_attempts(raw: Option<&Json>) -> Vec<Attempt> {
    // `json.loads(raw or "[]") if isinstance(raw, str) else (raw or [])`
    let parsed: Json = match raw {
        // `json.loads` gagal (ValueError) = tanpa anchor.
        Some(Json::String(s)) if !s.is_empty() => match serde_json::from_str(s) {
            Ok(v) => v,
            Err(_) => return Vec::new(),
        },
        Some(Json::String(_)) | None | Some(Json::Null) => return Vec::new(),
        Some(other) if !json_truthy(Some(other)) => return Vec::new(),
        Some(other) => other.clone(),
    };
    let Json::Array(anchors) = parsed else {
        return Vec::new();
    };
    let mut attempts = Vec::new();
    for anchor in &anchors {
        let Json::Object(a) = anchor else {
            continue;
        };
        let after = a.get("after").cloned().unwrap_or(Json::Null);
        let before = a.get("before").cloned().unwrap_or(Json::Null);
        let parent = a.get("parent_key").cloned().unwrap_or(Json::Null);
        let (ta, tb, tp) = (
            json_truthy(Some(&after)),
            json_truthy(Some(&before)),
            json_truthy(Some(&parent)),
        );
        if (ta && tb) || !(ta || tb || tp) {
            continue;
        }
        attempts.push(Attempt {
            after,
            before,
            parent_key: parent,
        });
    }
    attempts
}

/// Anchor yang sudah dibaca terhadap daftar akhir (`resolve_attempt`): kunci per kolom dan `target`.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedAnchor {
    pub after: Option<String>,
    pub before: Option<String>,
    pub parent_key: Option<String>,
    pub target: Option<String>,
}

/// `TargetKey` yang sudah terikat ke daftar: `(item, nama tertulis, kolom, daftar sekarang) -> kunci yang dinamai`.
/// Daftar sekarang berperan sebagai `present` upstream (entri per kunci, ikut perubahan `parent_key` sepanjang
/// penempatan karena objeknya sama).
pub type TargetKey<'a> = dyn Fn(&Item, &str, &str, &[Item]) -> Option<String> + 'a;

/// Teks `parent_key` entri (None bila tidak ada atau bukan teks).
fn parent_of(item: &Item) -> Option<String> {
    item.get("parent_key")
        .and_then(Json::as_str)
        .map(str::to_owned)
}

/// `layers.py:apply_layer(items, rows, hidden, key=, apply_row=, anchored=True, hidden_of=, target_key=)`: satu
/// lapisan yang diterapkan lewat anchor. Daftar di bawahnya diperbarui di tempat, baris tambahan ditaruh di akhir,
/// lalu hanya baris ber-anchor yang dipindah. Mengubah `hidden` menurut `hidden_of` (None = tanpa pendapat).
pub fn apply_layer_anchored<K, A, H>(
    items: Vec<Item>,
    rows: &[Item],
    hidden: &mut HiddenMap,
    key: &K,
    apply_row: &mut A,
    hidden_of: &H,
    target_key: &TargetKey<'_>,
) -> Vec<Item>
where
    K: Fn(&Item) -> String,
    A: FnMut(&Item, Option<&Item>) -> Option<Item>,
    H: Fn(&Item) -> Option<bool>,
{
    let mut by_key: IndexMap<String, Item> = IndexMap::new();
    for item in &items {
        by_key.insert(key(item), item.clone());
    }
    let base_keys: std::collections::HashSet<String> = by_key.keys().cloned().collect();
    let mut arranged: Vec<String> = Vec::new();
    let mut named: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut attempts: std::collections::HashMap<String, Vec<Attempt>> =
        std::collections::HashMap::new();

    for row in rows {
        let row_key = key(row);
        if named.contains(&row_key) {
            continue;
        }
        let Some(entry) = apply_row(row, by_key.get(&row_key)) else {
            continue;
        };
        by_key.insert(row_key.clone(), entry);
        if let Some(says) = hidden_of(row) {
            hidden.insert(row_key.clone(), says);
        }
        arranged.push(row_key.clone());
        named.insert(row_key.clone());
        attempts.insert(row_key, anchor_attempts(row.get("anchors")));
    }

    if named.is_empty() {
        return items;
    }
    anchor_layer(
        &items, &by_key, &base_keys, &arranged, &attempts, key, target_key,
    )
}

/// `layers.py:anchor_layer(...)`: daftar di bawahnya diperbarui di tempat, baris tambahan di akhir, lalu pemindahan.
fn anchor_layer<K>(
    items: &[Item],
    by_key: &IndexMap<String, Item>,
    base_keys: &std::collections::HashSet<String>,
    arranged: &[String],
    attempts: &std::collections::HashMap<String, Vec<Attempt>>,
    key: &K,
    target_key: &TargetKey<'_>,
) -> Vec<Item>
where
    K: Fn(&Item) -> String,
{
    let mut merged: Vec<Item> = items
        .iter()
        .filter_map(|item| by_key.get(&key(item)).cloned())
        .collect();
    merged.extend(
        arranged
            .iter()
            .filter(|k| !base_keys.contains(*k))
            .filter_map(|k| by_key.get(k).cloned()),
    );
    let placed: Vec<(String, Vec<Attempt>)> = arranged
        .iter()
        .filter_map(|k| {
            attempts
                .get(k)
                .filter(|a| !a.is_empty())
                .map(|a| (k.clone(), a.clone()))
        })
        .collect();
    if placed.is_empty() {
        return merged;
    }
    place_by_anchors(merged, &placed, key, target_key)
}

/// `layers.py:place_by_anchors(items, placed, key=, target_key=)`: pindahkan setiap baris ke posisi pertama yang
/// dimintanya dan yang bisa dibaca. `anchored` penjaga siklus.
pub fn place_by_anchors<K>(
    mut items: Vec<Item>,
    placed: &[(String, Vec<Attempt>)],
    key: &K,
    target_key: &TargetKey<'_>,
) -> Vec<Item>
where
    K: Fn(&Item) -> String,
{
    let mut anchored: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    for (item_key_, item_attempts) in placed {
        // Objek baris yang dipindah: entri daftar dengan kunci itu (by_key upstream).
        let Some(item) = items.iter().find(|i| key(i) == *item_key_).cloned() else {
            continue;
        };
        let Some(attempt) =
            first_resolving(&item, item_attempts, key, target_key, &anchored, &items)
        else {
            continue;
        };
        place(&mut items, item_key_, &attempt, key);
        if let Some(t) = attempt.target {
            anchored.insert(item_key_.clone(), t);
        }
    }
    items
}

/// `layers.py:first_resolving`: percobaan pertama yang semua kuncinya ada dan tidak melingkar.
fn first_resolving<K>(
    item: &Item,
    attempts: &[Attempt],
    key: &K,
    target_key: &TargetKey<'_>,
    anchored: &std::collections::HashMap<String, String>,
    present: &[Item],
) -> Option<ResolvedAnchor>
where
    K: Fn(&Item) -> String,
{
    attempts
        .iter()
        .find_map(|a| resolve_attempt(item, a, key, target_key, anchored, present))
}

/// `layers.py:resolve_attempt`: satu percobaan terhadap daftar akhir, atau None bila ada kunci yang tidak ada.
fn resolve_attempt<K>(
    item: &Item,
    attempt: &Attempt,
    key: &K,
    target_key: &TargetKey<'_>,
    anchored: &std::collections::HashMap<String, String>,
    present: &[Item],
) -> Option<ResolvedAnchor>
where
    K: Fn(&Item) -> String,
{
    let mut resolved = ResolvedAnchor {
        after: None,
        before: None,
        parent_key: None,
        target: None,
    };
    let own = key(item);
    for (field, name) in attempt.fields() {
        if !json_truthy(Some(name)) {
            continue;
        }
        // Nama selain teks tidak pernah menjadi kunci `present` (kunci selalu teks).
        let target = name
            .as_str()
            .and_then(|n| target_key(item, n, field, present))?;
        if target.is_empty() || leads_back(&target, &own, anchored) {
            return None;
        }
        match field {
            "after" => resolved.after = Some(target),
            "before" => resolved.before = Some(target),
            _ => resolved.parent_key = Some(target),
        }
    }
    resolved.target = resolved
        .after
        .clone()
        .or_else(|| resolved.before.clone())
        .or_else(|| resolved.parent_key.clone());
    Some(resolved)
}

/// `layers.py:leads_back`: apakah mengikuti anchor setiap baris kembali ke `item_key`.
pub fn leads_back(
    target: &str,
    item_key: &str,
    anchored: &std::collections::HashMap<String, String>,
) -> bool {
    let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let mut target = Some(target);
    while let Some(t) = target {
        if t.is_empty() || seen.contains(t) {
            break;
        }
        if t == item_key {
            return true;
        }
        seen.insert(t);
        target = anchored.get(t).map(String::as_str);
    }
    false
}

/// `layers.py:index_of`.
fn index_of<K: Fn(&Item) -> String>(items: &[Item], name: &str, key: &K) -> Option<usize> {
    items.iter().position(|e| key(e) == name)
}

/// `layers.py:beneath`: `root` dan semua kunci di bawahnya (titik tetap).
fn beneath<K: Fn(&Item) -> String>(
    items: &[Item],
    root: &str,
    key: &K,
) -> std::collections::HashSet<String> {
    let mut inside: std::collections::HashSet<String> = std::collections::HashSet::new();
    inside.insert(root.to_owned());
    loop {
        let found: Vec<String> = items
            .iter()
            .filter(|e| parent_of(e).is_some_and(|p| inside.contains(&p)))
            .map(key)
            .filter(|k| !inside.contains(k))
            .collect();
        if found.is_empty() {
            return inside;
        }
        inside.extend(found);
    }
}

/// `layers.py:end_of`: indeks baris terakhir subtree `root` (atau `root` sendiri).
fn end_of<K: Fn(&Item) -> String>(items: &[Item], root: &str, key: &K) -> Option<usize> {
    let inside = beneath(items, root, key);
    items
        .iter()
        .enumerate()
        .filter(|(_, e)| inside.contains(&key(e)))
        .map(|(i, _)| i)
        .max()
}

/// `layers.py:place(items, item, anchor, key=)`: pindahkan `item` beserta isinya ke tempat yang diminta anchor.
/// `after`/`before` mengambil induk target; `parent_key` eksplisit menang.
fn place<K: Fn(&Item) -> String>(
    items: &mut Vec<Item>,
    item_key_: &str,
    anchor: &ResolvedAnchor,
    key: &K,
) {
    let beside = anchor.after.as_deref().or(anchor.before.as_deref());
    let Some(target) = beside.or(anchor.parent_key.as_deref()) else {
        return;
    };
    if index_of(items, target, key).is_none() {
        return;
    }
    // `subtree(items, item)`: item dan semua yang di bawahnya, dalam urutan sekarang.
    let inside = beneath(items, item_key_, key);
    if target != item_key_ && inside.contains(target) {
        return;
    }
    let mut block: Vec<Item> = Vec::new();
    let mut rest: Vec<Item> = Vec::with_capacity(items.len());
    for entry in items.drain(..) {
        if inside.contains(&key(&entry)) {
            block.push(entry);
        } else {
            rest.push(entry);
        }
    }
    *items = rest;
    let (parent, at) = if let Some(beside) = beside {
        let Some(bi) = index_of(items, beside, key) else {
            // Tidak terjadi: target bukan bagian blok, jadi tetap ada.
            items.extend(block);
            return;
        };
        let parent = match &anchor.parent_key {
            Some(p) => Json::String(p.clone()),
            None => items[bi].get("parent_key").cloned().unwrap_or(Json::Null),
        };
        let at = if anchor.after.is_some() {
            end_of(items, beside, key).map_or(bi + 1, |e| e + 1)
        } else {
            bi
        };
        (parent, at)
    } else {
        let parent = anchor.parent_key.clone().unwrap_or_default();
        let at = end_of(items, &parent, key).map_or(items.len(), |e| e + 1);
        (Json::String(parent), at)
    };
    for entry in &mut block {
        if key(entry) == item_key_ {
            entry.insert("parent_key".into(), parent.clone());
        }
    }
    let tail = items.split_off(at.min(items.len()));
    items.extend(block);
    items.extend(tail);
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use serde_json::json;

    fn item(v: Json) -> Item {
        match v {
            Json::Object(m) => m,
            _ => panic!("bukan objek"),
        }
    }

    #[test]
    fn kunci_tak_bertaut_sha1_cocok_oracle() {
        // Rekaman oracle v3 (boot Administrator, Sidebar Build): Section Break "Customization" -> 7857d3fe30.
        let section =
            item(json!({"type": "Section Break", "label": "Customization", "link_to": null}));
        assert_eq!(unlinked_key(&section), "7857d3fe30");
        assert_eq!(item_key(&section), "7857d3fe30");
        // Baris tersimpan berbentuk item type: Section -> payload Section Break, kunci sama.
        let stored = item(json!({"item_type": "Section", "label": "Customization"}));
        assert_eq!(item_key(&stored), "7857d3fe30");
        // Kunci tersimpan menang untuk baris tak bertaut, juga yang memuat `|`.
        let keyed = item(json!({"type": "Section Break", "label": "X", "key": "a|b"}));
        assert_eq!(item_key(&keyed), "a|b");
        // Kunci kosong falsy -> dihitung.
        let blank = item(json!({"type": "Spacer", "label": null, "key": ""}));
        assert_eq!(item_key(&blank), unlinked_key(&blank));
        assert!(is_computed_key(&item_key(&blank)));
        assert!(!is_computed_key("Link|DocType|X||"));
        assert!(!is_computed_key("7857D3FE30"));
    }

    #[test]
    fn kunci_korpus_boot_oracle() {
        // Semua item `module_sidebars` boot Administrator oracle v3 (165 baris `Sidebar Item` + basis terhitung):
        // kunci dihitung ulang dari kolom entri payload tanpa `key` sama dengan kunci yang dikirim oracle.
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/boot-nav_administrator.json");
        let corpus: Json = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let mut n = 0;
        let mut unlinked = 0;
        for (shell, entry) in corpus["keys"]["module_sidebars"].as_object().unwrap() {
            for it in entry["items"].as_array().unwrap() {
                let mut it = it.as_object().unwrap().clone();
                let want = it.shift_remove("key").unwrap();
                unlinked += usize::from(!is_linked(&it));
                assert_eq!(json!(item_key(&it)), want, "{shell}: {it:?}");
                n += 1;
            }
        }
        assert!(n > 150 && unlinked > 10, "{n} item, {unlinked} tak bertaut");
    }

    #[test]
    fn kunci_bertaut() {
        // `Link|DocType|KT Parent||`: dua `|` di akhir untuk url dan filters kosong (boot.md bagian 6 butir 4).
        let doc = item(json!({"type": "Link", "link_type": "DocType", "link_to": "KT Parent"}));
        assert_eq!(item_key(&doc), "Link|DocType|KT Parent||");
        // Bentuk item type: DocType -> Link/DocType.
        let typed = item(
            json!({"item_type": "DocType", "link_doctype": "DocType", "link_to": "KT Parent"}),
        );
        assert_eq!(item_key(&typed), "Link|DocType|KT Parent||");
        // filters bagian identitas apa adanya; route ditambahkan hanya bila ada.
        let filtered = item(json!({
            "type": "Link", "link_type": "DocType", "link_to": "DocType",
            "filters": "[[\"DocType\", \"module\", \"=\", \"Karat Fixtures\"]]", "route": ""
        }));
        assert_eq!(
            item_key(&filtered),
            "Link|DocType|DocType||[[\"DocType\", \"module\", \"=\", \"Karat Fixtures\"]]"
        );
        let routed = item(json!({"item_type": "Page", "link_to": "p", "route": "a/b"}));
        assert_eq!(item_key(&routed), "Link|Page|p|||a/b");
        // URL: link_to kosong tapi url ada -> bertaut.
        let url = item(json!({"item_type": "URL", "url": "https://x"}));
        assert_eq!(item_key(&url), "Link|URL||https://x|");
        // Kunci tetap tanpa `|` menang; kunci ber-`|` (sisa kode lama) diabaikan.
        let fixed =
            item(json!({"type": "Link", "link_type": "DocType", "link_to": "X", "key": "fixed"}));
        assert_eq!(item_key(&fixed), "fixed");
        let old = item(
            json!({"type": "Link", "link_type": "DocType", "link_to": "X", "key": "Link|Old"}),
        );
        assert_eq!(item_key(&old), "Link|DocType|X||");
        // Jenis app lain (View) memakai link_doctype sebagai link_type.
        let view = item(json!({"item_type": "View", "link_doctype": "ToDo", "link_to": "Kanban"}));
        assert_eq!(item_key(&view), "View|ToDo|Kanban||");
    }

    #[test]
    fn kolom_payload_dan_item_type() {
        let cases: [(Json, (Json, Json)); 9] = [
            (
                json!({"item_type": "Section"}),
                (json!("Section Break"), json!(null)),
            ),
            (
                json!({"item_type": "Spacer", "link_doctype": "X"}),
                (json!("Spacer"), json!("X")),
            ),
            (
                json!({"item_type": "URL", "link_doctype": "X"}),
                (json!("Link"), json!("URL")),
            ),
            (
                json!({"item_type": "Report", "link_doctype": null}),
                (json!("Link"), json!("Report")),
            ),
            (
                json!({"item_type": "DocType", "link_doctype": "DocType"}),
                (json!("Link"), json!("DocType")),
            ),
            (
                json!({"item_type": "View", "link_doctype": "ToDo"}),
                (json!("View"), json!("ToDo")),
            ),
            (
                json!({"item_type": "", "type": "Link", "link_type": "Page"}),
                (json!("Link"), json!("Page")),
            ),
            (
                json!({"type": "Section Break"}),
                (json!("Section Break"), json!(null)),
            ),
            (json!({}), (json!(null), json!(null))),
        ];
        for (row, want) in cases {
            assert_eq!(payload_columns(&item(row.clone())), want, "{row}");
        }
        // as_item_type_columns: huruf besar/kecil nilai lama, spasi tepi, URL, Link kosong.
        let cases: [((Json, Json), (Json, Json)); 8] = [
            (
                (json!("section break"), json!(null)),
                (json!("Section"), json!(null)),
            ),
            (
                (json!(" SPACER "), json!(null)),
                (json!("Spacer"), json!(null)),
            ),
            (
                (json!("link"), json!("doctype")),
                (json!("DocType"), json!("DocType")),
            ),
            ((json!("Link"), json!("url")), (json!("URL"), json!(null))),
            ((json!("Link"), json!(null)), (json!(null), json!(null))),
            (
                (json!(null), json!("Report")),
                (json!("Report"), json!("Report")),
            ),
            (
                (json!("View"), json!("ToDo")),
                (json!("View"), json!("ToDo")),
            ),
            ((json!(""), json!("")), (json!(null), json!(null))),
        ];
        for ((t, lt), want) in cases {
            assert_eq!(as_item_type_columns(&t, &lt), want, "{t} {lt}");
        }
        // item_type_columns: item_type tersimpan menang, selain itu dari kolom payload.
        let stored = item(
            json!({"item_type": "DocType", "link_doctype": "DocType", "type": "Section Break"}),
        );
        assert_eq!(
            item_type_columns(&stored),
            (json!("DocType"), json!("DocType"))
        );
        let payload = item(json!({"type": "Section Break", "link_type": null}));
        assert_eq!(item_type_columns(&payload), (json!("Section"), json!(null)));
    }

    #[test]
    fn baris_payload() {
        let row = item(json!({
            "parent": "Build", "item_type": "Section", "link_doctype": null, "type": "Section Break",
            "link_type": "DocType", "label": "L"
        }));
        let out = as_payload_row(row);
        let keys: Vec<&str> = out.keys().map(String::as_str).collect();
        assert_eq!(keys, ["parent", "type", "link_type", "label"]);
        assert_eq!(out["type"], json!("Section Break"));
        assert_eq!(out["link_type"], json!(null));
    }

    #[test]
    fn slug_shell() {
        assert_eq!(shell_slug("Karat Fixtures"), "karat-fixtures");
        assert_eq!(shell_slug("Shift & Attendance"), "shift-and-attendance");
        assert_eq!(shell_slug("  A \t\n B  "), "a-b");
        assert_eq!(shell_slug("Build"), "build");
    }

    fn k(i: &Item) -> String {
        i["k"].as_str().unwrap().to_owned()
    }

    fn keys(v: &[Item]) -> Vec<String> {
        v.iter().map(k).collect()
    }

    /// `apply_row` gaya sidebar: baris `added` membawa entrinya sendiri; referensi menimpa entri yang ada, atau
    /// dilewati bila daftar tidak memuatnya (`dock.py:apply_dock_row`, `arrangement.apply_sidebar_layer`).
    fn apply(row: &Item, entry: Option<&Item>) -> Option<Item> {
        if json_truthy(row.get("added")) {
            return Some(row.clone());
        }
        let mut e = entry?.clone();
        if let Some(l) = row.get("label") {
            e.insert("label".into(), l.clone());
        }
        Some(e)
    }

    fn base() -> Vec<Item> {
        ["a", "b", "c", "d"]
            .iter()
            .map(|x| item(json!({"k": x, "label": x})))
            .collect()
    }

    #[test]
    fn lapisan_kosong_dan_tanpa_lapisan() {
        let (out, hidden) = resolve_layers(&base(), &[], k, apply, true);
        assert_eq!(keys(&out), ["a", "b", "c", "d"]);
        assert!(hidden.values().all(|h| !h));
        // Lapisan tanpa baris (atau yang semua barisnya dilewati) tidak berpendapat, juga untuk dock.
        let (out, _) = resolve_layers(
            &base(),
            &[vec![], vec![item(json!({"k": "x"}))]],
            k,
            apply,
            false,
        );
        assert_eq!(keys(&out), ["a", "b", "c", "d"]);
    }

    #[test]
    fn urutan_lapisan_belakangan_menang() {
        // Situs menaruh c di depan; user menaruh d lalu b. Entri yang tidak dinamai menyusul dalam urutan lama.
        let site = vec![item(json!({"k": "c"}))];
        let user = vec![
            item(json!({"k": "d"})),
            item(json!({"k": "b", "label": "B!"})),
        ];
        let (out, _) = resolve_layers(&base(), &[site, user], k, apply, true);
        assert_eq!(keys(&out), ["d", "b", "c", "a"]);
        assert_eq!(out[1]["label"], json!("B!"));
    }

    #[test]
    fn baris_kembar_posisi_pertama_menang() {
        // test_duplicate_items.py test_one_item_sent_twice: entri yang dinamai dua kali dirender sekali.
        let layer = vec![
            item(json!({"k": "b", "label": "pertama"})),
            item(json!({"k": "a"})),
            item(json!({"k": "b", "label": "kedua", "hidden": 1})),
        ];
        let (out, hidden) = resolve_layers(&base(), &[layer], k, apply, true);
        assert_eq!(keys(&out), ["b", "a", "c", "d"]);
        assert_eq!(out[0]["label"], json!("pertama"));
        assert!(!hidden["b"]);
    }

    #[test]
    fn tambahan_saja_ke_akhir_campuran_tidak() {
        // `add_site_sidebar_item` menamai satu baris tambahan: ditaruh di akhir, bukan di depan.
        let add = vec![item(json!({"k": "x", "added": 1}))];
        let (out, _) = resolve_layers(&base(), std::slice::from_ref(&add), k, apply, true);
        assert_eq!(keys(&out), ["a", "b", "c", "d", "x"]);
        // Lapisan yang juga menamai baris dasar adalah pengaturan: urutan barisnya dulu.
        let mixed = vec![item(json!({"k": "c"})), item(json!({"k": "x", "added": 1}))];
        let (out, _) = resolve_layers(&base(), &[mixed], k, apply, true);
        assert_eq!(keys(&out), ["c", "x", "a", "b", "d"]);
        // Tambahan di lapisan kedua terhadap daftar yang sudah memuat x dari lapisan pertama: bukan tambahan lagi.
        let again = vec![item(json!({"k": "x", "added": 1}))];
        let (out, _) = resolve_layers(&base(), &[add, again], k, apply, true);
        assert_eq!(keys(&out), ["x", "a", "b", "c", "d"]);
    }

    #[test]
    fn referensi_ke_entri_yang_hilang_dilewati() {
        // Baris yang menamai entri yang tidak ada (dihapus app, atau tak terlihat user) dilewati.
        let layer = vec![
            item(json!({"k": "hilang", "label": "x"})),
            item(json!({"k": "d"})),
        ];
        let (out, hidden) = resolve_layers(&base(), &[layer], k, apply, true);
        assert_eq!(keys(&out), ["d", "a", "b", "c"]);
        assert!(!hidden.contains_key("hilang"));
    }

    #[test]
    fn dock_membuang_yang_tidak_dinamai() {
        // `resolve_app_dock`: keep_unnamed=False, lapisan tersimpan adalah rail.
        let layer = vec![
            item(json!({"k": "c"})),
            item(json!({"k": "a", "hidden": 1})),
        ];
        let (out, hidden) = resolve_layers(&base(), &[layer], k, apply, false);
        assert_eq!(keys(&out), ["c", "a"]);
        assert!(hidden["a"]);
        assert!(!hidden["b"]);
    }

    #[test]
    fn hidden_diisi_dari_dasar_dan_bisa_dibuka() {
        // Dasar menyembunyikan b (app mengirimnya mati); situs menyembunyikan c; user membuka b dan c lagi.
        let mut b = base();
        b[1].insert("hidden".into(), json!(1));
        let site = vec![item(json!({"k": "c", "hidden": 1}))];
        let (_, hidden) = resolve_layers(&b, std::slice::from_ref(&site), k, apply, true);
        assert_eq!((hidden["b"], hidden["c"]), (true, true));
        let user = vec![
            item(json!({"k": "b", "hidden": 0})),
            item(json!({"k": "c"})),
        ];
        let (out, hidden) = resolve_layers(&b, &[site, user], k, apply, true);
        assert_eq!((hidden["b"], hidden["c"]), (false, false));
        assert_eq!(keys(&out), ["b", "c", "a", "d"]);
        // Urutan peta hidden: dasar lebih dulu.
        assert_eq!(hidden.keys().collect::<Vec<_>>(), ["a", "b", "c", "d"]);
    }

    #[test]
    fn kunci_kembar_di_dasar() {
        // Dua entri dasar berkunci sama: keduanya tetap di daftar yang tidak dinamai; seed hidden yang belakangan menang.
        let b = vec![
            item(json!({"k": "a", "label": "1", "hidden": 1})),
            item(json!({"k": "a", "label": "2"})),
            item(json!({"k": "b"})),
        ];
        let (out, hidden) = resolve_layers(&b, &[], k, apply, true);
        assert_eq!(out.len(), 3);
        assert!(!hidden["a"]);
        // Lapisan menamai b: kedua a menyusul; referensi ke a memakai entri yang belakangan.
        let layer = vec![
            item(json!({"k": "b"})),
            item(json!({"k": "a", "label": "x"})),
        ];
        let (out, _) = resolve_layers(&b, &[layer], k, apply, true);
        assert_eq!(keys(&out), ["b", "a"]);
    }

    // `test_anchored_layers.py:TestPlacement`.

    #[test]
    fn anchor_rusak_berarti_tanpa_anchor() {
        assert!(anchor_attempts(Some(&json!("not json"))).is_empty());
        assert!(anchor_attempts(Some(&json!("{\"after\": \"a\"}"))).is_empty());
        assert!(
            anchor_attempts(Some(&json!(
                "[{\"after\": \"a\", \"before\": \"b\"}, 3, {}]"
            )))
            .is_empty()
        );
        assert!(anchor_attempts(None).is_empty());
        assert!(anchor_attempts(Some(&json!(""))).is_empty());
        assert_eq!(
            anchor_attempts(Some(&json!("[{\"after\": \"a\"}]"))),
            vec![Attempt {
                after: json!("a"),
                before: Json::Null,
                parent_key: Json::Null
            }]
        );
        // Daftar yang sudah ter-parse (bukan teks) dibaca apa adanya.
        assert_eq!(
            anchor_attempts(Some(&json!([{"parent_key": "s"}])))[0].parent_key,
            json!("s")
        );
    }

    #[test]
    fn anchor_yang_melingkar_ditolak() {
        let items = vec![item(json!({"k": "a"})), item(json!({"k": "b"}))];
        let after = |t: &str| Attempt {
            after: json!(t),
            before: Json::Null,
            parent_key: Json::Null,
        };
        let placed = vec![
            ("a".to_owned(), vec![after("b")]),
            ("b".to_owned(), vec![after("a")]),
        ];
        let present = |_: &Item, name: &str, _: &str, list: &[Item]| {
            list.iter().any(|e| k(e) == name).then(|| name.to_owned())
        };
        let out = place_by_anchors(items, &placed, &k, &present);
        assert_eq!(keys(&out), ["b", "a"]);
        assert!(leads_back(
            "a",
            "b",
            &[("a".to_owned(), "b".to_owned())].into_iter().collect()
        ));
        assert!(!leads_back("x", "b", &std::collections::HashMap::new()));
    }

    #[test]
    fn anchor_sebelum_dan_ke_induk() {
        let items = vec![
            item(json!({"k": "s"})),
            item(json!({"k": "m", "parent_key": "s"})),
            item(json!({"k": "x"})),
            item(json!({"k": "y"})),
        ];
        let present = |_: &Item, name: &str, _: &str, list: &[Item]| {
            list.iter().any(|e| k(e) == name).then(|| name.to_owned())
        };
        // `before` mengambil induk target; `parent_key` menaruh di akhir isi induk.
        let before = Attempt {
            after: Json::Null,
            before: json!("m"),
            parent_key: Json::Null,
        };
        let into = Attempt {
            after: Json::Null,
            before: Json::Null,
            parent_key: json!("s"),
        };
        let placed = vec![("y".to_owned(), vec![before]), ("x".to_owned(), vec![into])];
        let out = place_by_anchors(items, &placed, &k, &present);
        assert_eq!(keys(&out), ["s", "y", "m", "x"]);
        assert_eq!(out[1]["parent_key"], json!("s"));
        assert_eq!(out[3]["parent_key"], json!("s"));
        // Anchor ke kunci yang tidak ada: tidak dipindah.
        let gone = Attempt {
            after: json!("hilang"),
            before: Json::Null,
            parent_key: Json::Null,
        };
        let items = vec![item(json!({"k": "a"})), item(json!({"k": "b"}))];
        let out = place_by_anchors(items, &[("a".to_owned(), vec![gone])], &k, &present);
        assert_eq!(keys(&out), ["a", "b"]);
    }
}
