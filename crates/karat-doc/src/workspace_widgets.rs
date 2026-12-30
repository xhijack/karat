//! Child table rows of a Workspace page from the editor's widgets (`frappe/desk/desktop.py` `save_new_widget`,
//! `clean_up`, and `new_widget`; `workspace.py:build_links_table_from_card`; `custom_workspace.py:_append_widgets`;
//! v16.63.1, M6 s35).

use crate::Metas;
use crate::custom_workspace::block_labels;
use crate::{DocState, child, lifecycle, pyval};
use indexmap::IndexSet;
use karat_core::busy::{MANY_ROWS, in_place};
use karat_core::{Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json, json};
use std::collections::HashSet;

const LINKS: &str = "links";

/// Keys in `new_widgets`, the child table of the page, and the DocType of its rows, in the order of `save_new_widget`.
const TABLES: [(&str, &str, &str); 5] = [
    ("chart", "charts", "Workspace Chart"),
    ("shortcut", "shortcuts", "Workspace Shortcut"),
    ("quick_list", "quick_lists", "Workspace Quick List"),
    ("custom_block", "custom_blocks", "Workspace Custom Block"),
    ("number_card", "number_cards", "Workspace Number Card"),
];

fn type_error(message: &str) -> FrappeError {
    FrappeError::new(ExcType::TypeError, message)
}

fn list<'j>(widgets: &'j Map<String, Json>, kind: &str) -> FrappeResult<&'j [Json]> {
    match widgets.get(kind).filter(|v| karat_core::pystr::truthy(v)) {
        None => Ok(&[]),
        Some(Json::Array(items)) => Ok(items),
        Some(_) => Err(type_error("widgets must be a list")),
    }
}

fn dict(item: &Json) -> FrappeResult<&Map<String, Json>> {
    item.as_object().ok_or_else(|| {
        FrappeError::new(
            ExcType::AttributeError,
            "widget object has no attribute 'get'",
        )
    })
}

/// `_append_widgets(doc, widgets)`, also the first part of `save_new_widget`: new rows after the rows of the page.
pub async fn append_widgets(
    ctx: &mut Ctx,
    doc: &mut Document,
    metas: &Metas,
    widgets: &Map<String, Json>,
) -> FrappeResult<()> {
    for (kind, field, doctype) in TABLES {
        let items = list(widgets, kind)?;
        if items.is_empty() {
            continue;
        }
        // `new_widget(config, doctype, parentfield)`; `frappe.new_doc` is the same for every row.
        let blank = DocState::new_doc(ctx, doctype).await?;
        let rows = in_place(items.len() > MANY_ROWS, || {
            let rows = (1_i64..).zip(items).map(|(idx, widget)| {
                let values = dict(widget)?
                    .iter()
                    .filter(|(k, _)| *k != "name")
                    .map(|(k, v)| (k.clone(), pyval::from_json(v)))
                    .collect();
                let mut row = blank.doc.clone();
                child::update_values(&mut row, &blank.metas, values)?;
                row.set("idx", Value::Int(idx));
                row.set("parentfield", Value::from(field));
                Ok(row)
            });
            rows.collect::<FrappeResult<Vec<_>>>()
        })?;
        doc.children
            .entry(field.to_owned())
            .or_default()
            .extend(rows);
    }
    let cards = list(widgets, "card")?;
    let links = doc.children.get(LINKS).map_or(0, Vec::len);
    in_place(cards.len().saturating_mul(links) > MANY_ROWS, || {
        build_links_table_from_card(doc, metas, cards)
    })
}

fn is_card(row: &Document) -> bool {
    row.get("type").and_then(pyval::as_str) == Some("Card Break")
}

/// `del links[i : i + link_count + 1]` for every matching card, with Python iteration over the list while rows are
/// being deleted from it: the row right after the slice is not checked. `count_missing`: a `link_count` of 0 is counted
/// again up to the next card.
fn drop_cards(
    links: Vec<Document>,
    count_missing: bool,
    doomed: impl Fn(&Document) -> bool,
) -> FrappeResult<Vec<Document>> {
    let mut left = links.into_iter();
    let mut out: Vec<Document> = Vec::with_capacity(left.len());
    while let Some(row) = left.next() {
        if !is_card(&row) || !doomed(&row) {
            out.push(row);
            continue;
        }
        let count = match row.get("link_count") {
            Some(Value::Int(n)) => *n,
            Some(v) if pyval::as_bool(v) == Some(false) => 0,
            _ => {
                return Err(type_error(
                    "unsupported operand type(s) for +: 'int' and 'NoneType'",
                ));
            }
        };
        let after = left.len();
        let take = if count == 0 && count_missing {
            left.as_slice().iter().take_while(|r| !is_card(r)).count()
        } else if let Ok(n) = usize::try_from(count) {
            n.min(after)
        } else {
            // Negative `link_count`: an empty slice (the card itself stays), or counted from the end of the list.
            let start = i64::try_from(out.len()).unwrap_or(i64::MAX);
            let len = start.saturating_add(i64::try_from(after).unwrap_or(i64::MAX)) + 1;
            let end = start.saturating_add(count).saturating_add(1);
            let end = if end < 0 { end + len } else { end };
            match usize::try_from(end - start) {
                Ok(n) if n > 0 => n - 1,
                _ => {
                    out.push(row);
                    continue;
                }
            }
        };
        left.by_ref().take(take).for_each(drop);
        // The row that now takes the index of that card is missed.
        out.extend(left.next());
    }
    Ok(out)
}

/// `self.links[-1].idx + 1`, or 1 for an empty table.
fn next_idx(doc: &Document) -> FrappeResult<Json> {
    match doc.children.get(LINKS).and_then(|l| l.last()) {
        None => Ok(json!(1)),
        Some(last) => match last.get("idx") {
            Some(Value::Int(n)) => Ok(json!(n.saturating_add(1))),
            _ => Err(type_error(
                "unsupported operand type(s) for +: 'NoneType' and 'int'",
            )),
        },
    }
}

/// `build_links_table_from_card(config)`: a card with the same label is replaced.
fn build_links_table_from_card(
    doc: &mut Document,
    metas: &Metas,
    cards: &[Json],
) -> FrappeResult<()> {
    for card in cards {
        let card = dict(card)?;
        let get = |k: &str| card.get(k).cloned().unwrap_or(Json::Null);
        let links = get("links");
        let links = links.as_str().ok_or_else(|| {
            type_error("the JSON object must be str, bytes or bytearray, not list")
        })?;
        let links = karat_meta::user_settings::json_loads_stdlib(links)?;
        let label = pyval::from_json(&get("label"));
        let table = doc.children.entry(LINKS.to_owned()).or_default();
        *table = drop_cards(std::mem::take(table), true, |row| {
            pyval::py_eq(row.get("label").unwrap_or(&Value::Null), &label)
        })?;
        let hidden = get("hidden");
        let hidden = if karat_core::pystr::truthy(&hidden) {
            hidden
        } else {
            Json::Bool(false)
        };
        let row = json!({
            "label": get("label"),
            "type": "Card Break",
            "icon": get("icon"),
            "description": get("description"),
            "hidden": hidden,
            "link_count": get("link_count"),
            "idx": next_idx(doc)?,
        });
        child::append(doc, metas, LINKS, Value::Json(row))?;
        for link in links
            .as_array()
            .ok_or_else(|| type_error("links must be a list"))?
        {
            let link = dict(link)?;
            let get = |k: &str| link.get(k).cloned().unwrap_or(Json::Null);
            let row = json!({
                "label": get("label"),
                "type": "Link",
                "link_type": get("link_type"),
                "link_to": get("link_to"),
                "onboard": get("onboard"),
                "only_for": get("only_for"),
                "dependencies": get("dependencies"),
                "is_query_report": get("is_query_report"),
                "idx": next_idx(doc)?,
            });
            child::append(doc, metas, LINKS, Value::Json(row))?;
        }
    }
    Ok(())
}

/// `clean_up(original_page, blocks)`: rows that blocks still refer to, one per label (the last one), in reverse order.
fn clean_up(doc: &mut Document, blocks: &Json) -> FrappeResult<()> {
    let mut labels = block_labels(blocks)?;
    let name = Value::from(doc.get("name").map(pyval::cstr).unwrap_or_default());
    for (kind, field, _) in TABLES {
        let named: IndexSet<Json> = labels.remove(kind).unwrap_or_default();
        let mut seen: HashSet<Json> = HashSet::new();
        let table = doc.children.entry(field.to_owned()).or_default();
        for mut row in std::mem::take(table).into_iter().rev() {
            let label = row.get("label").map_or(Json::Null, Value::to_json);
            if named.contains(&label) && seen.insert(label) {
                child::adopt(&mut row, name.clone(), &doc.doctype, field)?;
                child::push_row(table, row);
            }
        }
    }
    let cards = labels.remove("card").unwrap_or_default();
    let table = doc.children.entry(LINKS.to_owned()).or_default();
    *table = drop_cards(std::mem::take(table), false, |row| {
        !cards.contains(&row.get("label").map_or(Json::Null, Value::to_json))
    })?;
    Ok(())
}

/// `save_new_widget(doc, page, blocks, new_widgets)`. The Error Log "Could not save customization" when the save fails
/// is not written: upstream that row is rolled back with the same error.
pub async fn save_new_widget(
    ctx: &mut Ctx,
    st: &mut DocState,
    blocks: &str,
    new_widgets: &Json,
) -> FrappeResult<()> {
    if karat_core::pystr::truthy(new_widgets) {
        // `_dict(parse_json(new_widgets))`: a list and empty text become an empty dict.
        let widgets = match karat_core::json::parse_json(new_widgets)? {
            Json::Object(widgets) => widgets,
            Json::Array(a) if a.is_empty() => Map::new(),
            Json::String(s) if s.is_empty() => Map::new(),
            _ => {
                return Err(FrappeError::new(
                    ExcType::ValueError,
                    "new_widgets must be a dict",
                ));
            }
        };
        append_widgets(ctx, &mut st.doc, &st.metas, &widgets).await?;
    }
    let blocks = karat_meta::user_settings::json_loads_stdlib(blocks)?;
    let rows: usize = st.doc.children.values().map(Vec::len).sum();
    in_place(rows > MANY_ROWS, || clean_up(&mut st.doc, &blocks))?;
    st.flags.ignore_permissions = true;
    Box::pin(lifecycle::save(ctx, st)).await
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn link(kind: &str, label: &str, count: i64) -> Document {
        let mut row = Document::new("Workspace Link");
        row.set("type", Value::from(kind));
        row.set("label", Value::from(label));
        row.set("link_count", Value::Int(count));
        row
    }

    fn labels(rows: &[Document]) -> Vec<String> {
        rows.iter()
            .map(|r| r.get("label").map(pyval::cstr).unwrap_or_default())
            .collect()
    }

    fn page() -> Vec<Document> {
        vec![
            link("Card Break", "A", 2),
            link("Link", "a1", 0),
            link("Link", "a2", 0),
            link("Card Break", "B", 0),
            link("Link", "b1", 0),
            link("Card Break", "C", 1),
            link("Link", "c1", 0),
        ]
    }

    /// Deleting while iterating: after card A is dropped, card B takes its index and is not checked.
    #[test]
    fn card_after_dropped_one_is_skipped() {
        let all = drop_cards(page(), false, |_| true).unwrap();
        assert_eq!(labels(&all), ["B", "b1"]);
        let one = drop_cards(page(), false, |r| {
            r.get("label").map(pyval::cstr).as_deref() == Some("B")
        });
        // `link_count` 0 without counting again: its links stay behind in the previous card.
        assert_eq!(labels(&one.unwrap()), ["A", "a1", "a2", "b1", "C", "c1"]);
        let counted = drop_cards(page(), true, |r| {
            r.get("label").map(pyval::cstr).as_deref() == Some("B")
        });
        assert_eq!(labels(&counted.unwrap()), ["A", "a1", "a2", "C", "c1"]);
    }

    /// Python slice with a negative `link_count`.
    #[test]
    fn negative_link_count() {
        let rows = |n| {
            vec![
                link("Card Break", "A", n),
                link("Link", "a1", 0),
                link("Link", "a2", 0),
            ]
        };
        let remaining = |n| labels(&drop_cards(rows(n), false, |_| true).unwrap());
        assert_eq!(remaining(-1), ["A", "a1", "a2"]);
        // `links[0:-1]`.
        assert_eq!(remaining(-2), ["a2"]);
    }
}
