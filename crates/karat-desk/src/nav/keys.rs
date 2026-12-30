//! Sidebar item identity and the merger of navigation layers (FR-DESK-6; docs/m4/boot.md 2.5 item 5, section 6 item
//! 4, 7.7; plan M4 S6a).
//!
//! - Item payload columns (`desk/doctype/sidebar_item/sidebar_item.py`: `payload_columns`, `as_item_type_columns`,
//!   `item_type_columns`, `as_payload_row`): the old form `type`/`link_type` and the item type form
//!   `item_type`/`link_doctype`.
//! - Identity (`desk/doctype/sidebar/sidebar.py`: `is_linked`, `item_key`, `unlinked_key`, `is_computed_key`,
//!   `shell_slug`). An unlinked item uses `sha1("<type>|<label>")[:10]`. Both are in [`karat_doc::sidebar_keys`].
//! - The layer merger (`desk/layers.py`: `resolve_layers`, `apply_layer`, `stated_hidden`), shared by the sidebar
//!   (`custom_sidebar.py`) and the dock (`dock.py:resolve_app_dock`). Anchor mode (`apply_layer(anchored=True)`,
//!   `anchor_layer`, `anchor_attempts`, `place_by_anchors`, `first_resolving`, `resolve_attempt`, `leads_back`,
//!   `place`, `subtree`, `end_of`, `beneath`, `index_of`) is in [`apply_layer_anchored`]; the Custom Sidebar read
//!   path that uses it is in `nav/layers.rs` (S6b N4).
//!
//! Rows and entries are both dicts (`Map<String, Json>`), like upstream's `Row = Any`, which only needs `.get`.

use indexmap::IndexMap;
use serde_json::{Map, Value as Json};

use super::workspaces::json_truthy;

pub use karat_doc::sidebar_keys::{
    DESK_LINK_TYPES, Item, LINKED_IDENTITY_FIELDS, as_item_type_columns, as_payload_row,
    is_computed_key, is_linked, item_key, item_type_columns, payload_columns, unlinked_key,
};

/// `sidebar.py:shell_slug(name)` (mirror of `frappe.router.shell_slug`):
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

/// The hidden map across layers (`dict[str, bool]`, insertion order).
pub type HiddenMap = IndexMap<String, bool>;

/// `layers.py:resolve_layers(base, layers, key=, apply_row=, keep_unnamed=)`: folds each layer onto the layer
/// below it; a later layer wins for order and hidden.
///
/// `apply_row(row, entry_so_far)` returns the replacement entry, or `None` (the row is skipped). The hidden map is
/// filled from `base` (`bool(item.get("hidden"))`), then from each layer, and is not applied here.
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

/// `layers.py:apply_layer(items, rows, hidden, key=, apply_row=, keep_unnamed=)` without anchors and with
/// `hidden_of = stated_hidden`. Changes `hidden`.
///
/// - A row that names an entry this layer has already named is skipped (the first position wins).
/// - A layer that names nothing changes nothing.
/// - `keep_unnamed = false` (dock): entries that are not named are dropped.
/// - A layer whose rows are all additions (their key is not in the list below) goes at the end; otherwise the named
///   entries come first, then the rest in their old order.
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
    // `by_key = {key(item): item for item in items}`: duplicate keys, the later one wins.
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

/// One anchor attempt (`layers.py:Attempt`): `after`, `before`, and `parent_key` as stored (any JSON value; falsy =
/// not there).
#[derive(Debug, Clone, PartialEq)]
pub struct Attempt {
    pub after: Json,
    pub before: Json,
    pub parent_key: Json,
}

impl Attempt {
    /// The values per column in the order `("after", "before", "parent_key")`.
    pub fn fields(&self) -> [(&'static str, &Json); 3] {
        [
            ("after", &self.after),
            ("before", &self.before),
            ("parent_key", &self.parent_key),
        ]
    }

    /// The dict form (`{"after": .., "before": .., "parent_key": ..}`), for writing it again with `json.dumps`.
    pub fn to_json(&self) -> Json {
        let mut m = Map::new();
        for (k, v) in self.fields() {
            m.insert(k.into(), v.clone());
        }
        Json::Object(m)
    }
}

/// `layers.py:anchor_attempts(raw)`: stored anchors as the list of well-formed attempts; broken = no anchors.
/// An attempt that names both `after` and `before` names two positions, so it names nothing.
pub fn anchor_attempts(raw: Option<&Json>) -> Vec<Attempt> {
    // `json.loads(raw or "[]") if isinstance(raw, str) else (raw or [])`
    let parsed: Json = match raw {
        // `json.loads` fails (ValueError) = no anchors.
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

/// Anchor already read against the final list (`resolve_attempt`): the key per column and `target`.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedAnchor {
    pub after: Option<String>,
    pub before: Option<String>,
    pub parent_key: Option<String>,
    pub target: Option<String>,
}

/// `TargetKey` already bound to the list: `(item, written name, column, current list) -> the key it names`.
/// The current list plays the role of upstream's `present` (entry per key; it follows `parent_key` changes during
/// placement because the objects are the same).
pub type TargetKey<'a> = dyn Fn(&Item, &str, &str, &[Item]) -> Option<String> + 'a;

/// The text of an entry's `parent_key` (None if missing or not text).
fn parent_of(item: &Item) -> Option<String> {
    item.get("parent_key")
        .and_then(Json::as_str)
        .map(str::to_owned)
}

/// `layers.py:apply_layer(items, rows, hidden, key=, apply_row=, anchored=True, hidden_of=, target_key=)`: one
/// layer applied through anchors. The list below is updated in place, added rows go at the end, then only the rows
/// with anchors are moved. Changes `hidden` according to `hidden_of` (None = no opinion).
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

/// `layers.py:anchor_layer(...)`: the list below is updated in place, added rows go at the end, then the moves.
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

/// `layers.py:place_by_anchors(items, placed, key=, target_key=)`: moves each row to the first position it
/// asks for that can be read. `anchored` guards against cycles.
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
        // The object of the moved row: the list entry with that key (upstream's by_key).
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

/// `layers.py:first_resolving`: the first attempt whose keys all exist and that does not form a cycle.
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

/// `layers.py:resolve_attempt`: one attempt against the final list, or None if a key does not exist.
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
        // A name that is not text is never a key of `present` (keys are always text).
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

/// `layers.py:leads_back`: whether following the anchor of each row leads back to `item_key`.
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

/// `layers.py:beneath`: `root` and all keys below it (fixed point).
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

/// `layers.py:end_of`: the index of the last row in the subtree of `root` (or `root` itself).
fn end_of<K: Fn(&Item) -> String>(items: &[Item], root: &str, key: &K) -> Option<usize> {
    let inside = beneath(items, root, key);
    items
        .iter()
        .enumerate()
        .filter(|(_, e)| inside.contains(&key(e)))
        .map(|(i, _)| i)
        .max()
}

/// `layers.py:place(items, item, anchor, key=)`: moves `item` with its contents to the place the anchor asks for.
/// `after`/`before` take the target's parent; an explicit `parent_key` wins.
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
    // `subtree(items, item)`: the item and everything below it, in current order.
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
            // Does not happen: the target is not part of the block, so it is still there.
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
            _ => panic!("not an object"),
        }
    }

    #[test]
    fn unlinked_key_sha1_matches_oracle() {
        // Oracle v3 recording (Administrator boot, Build Sidebar): Section Break "Customization" -> 7857d3fe30.
        let section =
            item(json!({"type": "Section Break", "label": "Customization", "link_to": null}));
        assert_eq!(unlinked_key(&section), "7857d3fe30");
        assert_eq!(item_key(&section), "7857d3fe30");
        // A stored row in item type form: Section -> Section Break payload, same key.
        let stored = item(json!({"item_type": "Section", "label": "Customization"}));
        assert_eq!(item_key(&stored), "7857d3fe30");
        // The stored key wins for an unlinked row, also one that contains `|`.
        let keyed = item(json!({"type": "Section Break", "label": "X", "key": "a|b"}));
        assert_eq!(item_key(&keyed), "a|b");
        // An empty key is falsy -> computed.
        let blank = item(json!({"type": "Spacer", "label": null, "key": ""}));
        assert_eq!(item_key(&blank), unlinked_key(&blank));
        assert!(is_computed_key(&item_key(&blank)));
        assert!(!is_computed_key("Link|DocType|X||"));
        assert!(!is_computed_key("7857D3FE30"));
    }

    #[test]
    fn oracle_boot_corpus_keys() {
        // All `module_sidebars` items of the oracle v3 Administrator boot (165 `Sidebar Item` rows + computed bases):
        // the key computed again from the payload entry's columns without `key` equals the key that the oracle sent.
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
        assert!(n > 150 && unlinked > 10, "{n} items, {unlinked} not linked");
    }

    #[test]
    fn linked_keys() {
        // `Link|DocType|KT Parent||`: two `|` at the end for the empty url and filters (boot.md section 6 item 4).
        let doc = item(json!({"type": "Link", "link_type": "DocType", "link_to": "KT Parent"}));
        assert_eq!(item_key(&doc), "Link|DocType|KT Parent||");
        // Item type form: DocType -> Link/DocType.
        let typed = item(
            json!({"item_type": "DocType", "link_doctype": "DocType", "link_to": "KT Parent"}),
        );
        assert_eq!(item_key(&typed), "Link|DocType|KT Parent||");
        // filters are part of the identity as they are; route is added only if there is one.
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
        // URL: link_to is empty but url is set -> linked.
        let url = item(json!({"item_type": "URL", "url": "https://x"}));
        assert_eq!(item_key(&url), "Link|URL||https://x|");
        // A fixed key without `|` wins; a key with `|` (left over from old code) is ignored.
        let fixed =
            item(json!({"type": "Link", "link_type": "DocType", "link_to": "X", "key": "fixed"}));
        assert_eq!(item_key(&fixed), "fixed");
        let old = item(
            json!({"type": "Link", "link_type": "DocType", "link_to": "X", "key": "Link|Old"}),
        );
        assert_eq!(item_key(&old), "Link|DocType|X||");
        // A type from another app (View) uses link_doctype as link_type.
        let view = item(json!({"item_type": "View", "link_doctype": "ToDo", "link_to": "Kanban"}));
        assert_eq!(item_key(&view), "View|ToDo|Kanban||");
    }

    #[test]
    fn payload_columns_and_item_type() {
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
        // as_item_type_columns: upper/lower case of old values, spaces at the edges, URL, empty Link.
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
        // item_type_columns: a stored item_type wins, otherwise from the payload columns.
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
    fn payload_rows() {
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

    /// Sidebar-style `apply_row`: an `added` row carries its own entry; a reference overrides the existing entry, or
    /// is skipped if the list does not contain it (`dock.py:apply_dock_row`, `arrangement.apply_sidebar_layer`).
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
    fn empty_layer_and_no_layers() {
        let (out, hidden) = resolve_layers(&base(), &[], k, apply, true);
        assert_eq!(keys(&out), ["a", "b", "c", "d"]);
        assert!(hidden.values().all(|h| !h));
        // A layer without rows (or whose rows are all skipped) has no opinion, also for the dock.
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
    fn later_layer_order_wins() {
        // The site puts c first; the user puts d, then b. Entries that are not named follow in their old order.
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
    fn duplicate_row_first_position_wins() {
        // test_duplicate_items.py test_one_item_sent_twice: an entry named twice is rendered once.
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
    fn only_pure_additions_go_last_mixed_do_not() {
        // `add_site_sidebar_item` names one added row: it goes at the end, not at the front.
        let add = vec![item(json!({"k": "x", "added": 1}))];
        let (out, _) = resolve_layers(&base(), std::slice::from_ref(&add), k, apply, true);
        assert_eq!(keys(&out), ["a", "b", "c", "d", "x"]);
        // A layer that also names base rows is an arrangement: its row order comes first.
        let mixed = vec![item(json!({"k": "c"})), item(json!({"k": "x", "added": 1}))];
        let (out, _) = resolve_layers(&base(), &[mixed], k, apply, true);
        assert_eq!(keys(&out), ["c", "x", "a", "b", "d"]);
        // An addition in the second layer against a list that already has x from the first layer: no longer an
        // addition.
        let again = vec![item(json!({"k": "x", "added": 1}))];
        let (out, _) = resolve_layers(&base(), &[add, again], k, apply, true);
        assert_eq!(keys(&out), ["x", "a", "b", "c", "d"]);
    }

    #[test]
    fn reference_to_missing_entry_is_skipped() {
        // A row that names an entry that does not exist (removed by the app, or not visible to the user) is skipped.
        let layer = vec![
            item(json!({"k": "hilang", "label": "x"})),
            item(json!({"k": "d"})),
        ];
        let (out, hidden) = resolve_layers(&base(), &[layer], k, apply, true);
        assert_eq!(keys(&out), ["d", "a", "b", "c"]);
        assert!(!hidden.contains_key("hilang"));
    }

    #[test]
    fn dock_drops_what_is_not_named() {
        // `resolve_app_dock`: keep_unnamed=False, the stored layer is the rail.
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
    fn hidden_filled_from_base_and_can_be_shown_again() {
        // The base hides b (the app ships it off); the site hides c; the user shows b and c again.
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
        // Order of the hidden map: base first.
        assert_eq!(hidden.keys().collect::<Vec<_>>(), ["a", "b", "c", "d"]);
    }

    #[test]
    fn duplicate_keys_in_base() {
        // Two base entries with the same key: both stay in the unnamed list; the later hidden seed wins.
        let b = vec![
            item(json!({"k": "a", "label": "1", "hidden": 1})),
            item(json!({"k": "a", "label": "2"})),
            item(json!({"k": "b"})),
        ];
        let (out, hidden) = resolve_layers(&b, &[], k, apply, true);
        assert_eq!(out.len(), 3);
        assert!(!hidden["a"]);
        // The layer names b: both a entries follow; a reference to a uses the later entry.
        let layer = vec![
            item(json!({"k": "b"})),
            item(json!({"k": "a", "label": "x"})),
        ];
        let (out, _) = resolve_layers(&b, &[layer], k, apply, true);
        assert_eq!(keys(&out), ["b", "a"]);
    }

    // `test_anchored_layers.py:TestPlacement`.

    #[test]
    fn broken_anchor_means_no_anchor() {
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
        // A list that is already parsed (not text) is read as it is.
        assert_eq!(
            anchor_attempts(Some(&json!([{"parent_key": "s"}])))[0].parent_key,
            json!("s")
        );
    }

    #[test]
    fn circular_anchor_is_rejected() {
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
    fn anchor_before_and_to_parent() {
        let items = vec![
            item(json!({"k": "s"})),
            item(json!({"k": "m", "parent_key": "s"})),
            item(json!({"k": "x"})),
            item(json!({"k": "y"})),
        ];
        let present = |_: &Item, name: &str, _: &str, list: &[Item]| {
            list.iter().any(|e| k(e) == name).then(|| name.to_owned())
        };
        // `before` takes the target's parent; `parent_key` puts it at the end of the parent's contents.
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
        // An anchor to a key that does not exist: not moved.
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
