//! `Ported` Website Settings controller (M5 S9, the M5 part of S-DOC-12, gaps G4, U4a):
//! `frappe/website/doctype/website_settings/website_settings.py:WebsiteSettings`.
//!
//! - `validate`: `validate_top_bar_items` and `validate_footer_items` (`parent_label` must exist and have no URL),
//!   `validate_home_page` (`PathResolver(home_page).is_valid_path()` belongs to the website renderer `karat-desk`: D-4
//!   STUB S-HTTP-24 when `home_page` is set), `validate_google_settings` (`enable_google_indexing` needs Google
//!   Settings `enable`), `validate_redirects` (`re.compile(source.strip("/ ") + "$")` and `re.sub(source, target, "")`
//!   through the Python `re` parser [`karat_core::pyre`], M5 S23, then the same `fancy-regex` build as at request time,
//!   G4-fix-j K-M5-68; a pattern that cannot be evaluated is D-4 STUB S-WWW-13 before the write).
//! - `on_update` -> `clear_cache()`: `frappe.clear_cache(user="Guest")`, `website.utils.clear_cache()`, then a
//!   full `frappe.clear_cache()`; the last one covers both ([`crate::custom::clear_cache_for`]: all
//!   non-persistent keys and the L1 of all kinds, including the website page and route caches).

use crate::DocState;
use crate::controller::{ControllerRegistry, DocController, Event};
use crate::pyval;
use karat_core::pyre::PyReError;
use karat_core::{BoxFuture, Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;
use std::sync::Arc;

pub const DOCTYPE: &str = "Website Settings";

/// Event controller (manifest `WebsiteSettings`: `validate`, `on_update`).
pub const EVENTS: &[Event] = &[Event::Validate, Event::OnUpdate];

/// Controller Website Settings.
pub struct WebsiteSettingsController;

/// Register Website Settings as `Ported`.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(WebsiteSettingsController));
}

fn field_str(d: &Document, f: &str) -> Option<String> {
    d.get(f).filter(|v| pyval::truthy(v)).map(pyval::cstr)
}

/// One filter `{"label": parent_label}` in `Document.get(table, filters)` -> `model/document.py:_filter`: a str value
/// starting with `^` becomes `("^", v[1:])`, i.e. `(label or "").startswith(v[1:])` (`utils/data.py:compare`,
/// `operator_map["^"]`); any other value `("=", v)`, i.e. `label == v` (G2E-2, K-M5-32).
fn label_matches(label: Option<&Value>, parent_label: &Value) -> bool {
    match parent_label {
        Value::Str(s) if s.starts_with('^') => {
            let prefix = &s['^'.len_utf8()..];
            // `(a or "")`: an empty or missing label becomes "" (label is a Data field, always str).
            label
                .filter(|l| pyval::truthy(l))
                .map(pyval::cstr)
                .unwrap_or_default()
                .starts_with(prefix)
        }
        _ => label.is_some_and(|l| pyval::py_eq(l, parent_label)),
    }
}

/// `validate_top_bar_items`/`validate_footer_items` for the table `table`.
fn validate_items(ctx: &mut Ctx, st: &DocState, table: &str) -> FrappeResult<()> {
    let rows = st.doc.children.get(table).cloned().unwrap_or_default();
    for item in &rows {
        let Some(parent_label) = item.get("parent_label").filter(|v| pyval::truthy(v)) else {
            continue;
        };
        let idx = item.get("idx").map(pyval::cstr).unwrap_or_default();
        // `self.get(table, {"label": parent_label})`: the first row that matches according to `_filter`.
        let parent = rows
            .iter()
            .find(|r| label_matches(r.get("label"), parent_label));
        let parent_label = pyval::cstr(parent_label);
        match parent {
            None => {
                return Err(ctx.throw(
                    ExcType::ValidationError,
                    format!("{parent_label} does not exist in row {idx}"),
                ));
            }
            Some(p) if field_str(p, "url").is_some() => {
                return Err(ctx.throw(
                    ExcType::ValidationError,
                    format!("{parent_label} in row {idx} cannot have both URL and child items"),
                ));
            }
            Some(_) => {}
        }
    }
    Ok(())
}

/// `validate_redirects`: per row `re.compile(source.strip("/ ") + "$")` and `re.sub(source, target, "")`
/// ([`karat_core::pyre::check_redirect`], the Python 3.14 `re` parser, then the same `fancy-regex` translation and
/// build as at request time); a Python error becomes `frappe.throw("Invalid redirect regex in row #{idx}: {str(e)}")`
/// with `idx` from `enumerate` (starting at 0), except during `frappe.flags.in_migrate`.
fn validate_redirects(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let rows = st
        .doc
        .children
        .get("route_redirects")
        .cloned()
        .unwrap_or_default();
    for (idx, row) in rows.iter().enumerate() {
        let field = |f: &str| row.get(f).cloned().unwrap_or(Value::Null);
        match karat_core::pyre::check_redirect(&field("source"), &field("target")) {
            Ok(()) => {}
            Err(PyReError::Pattern(_) | PyReError::Raise(_)) if ctx.flags.in_migrate => {}
            Err(PyReError::Pattern(e) | PyReError::Raise(e)) => {
                return Err(ctx.throw(
                    ExcType::ValidationError,
                    format!("Invalid redirect regex in row #{idx}: {e}"),
                ));
            }
            Err(PyReError::Unsupported(e) | PyReError::Limit(e)) => {
                // STUB S-WWW-13: patterns that Karat cannot evaluate (`\N{...}`, non-ASCII group names, nesting > 100,
                // group references with IGNORECASE, a group in a bounded repeat that can be empty, mandatory empty
                // iterations and the charset prefix of local `sre` flags (VW-1, VW-2, K-M5-85), translations that
                // `fancy-regex` rejects), answered before anything is written (K-M5-68 (1)): `check_redirect` uses the
                // same build function and limits as `resolve_redirect` at request time. `Limit` does not occur on save
                // (only the build, no matching).
                return Err(FrappeError::not_implemented(format!(
                    "saving Website Settings with route_redirects: {e}"
                )));
            }
        }
    }
    Ok(())
}

/// Check value of a Single like `frappe.get_cached_value("Google Settings", None, "enable")`: the Single document goes
/// through `Document._fix_numeric_types` (Check = `cint`), so the text `'0'` from `tabSingles` is 0 (G2E-1, K-M5-32).
fn check_value(raw: Option<&Value>) -> bool {
    raw.is_some_and(|v| karat_core::pystr::cint(&v.to_json()) != 0)
}

/// `WebsiteSettings.validate`.
async fn validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    validate_items(ctx, st, "top_bar_items")?;
    validate_items(ctx, st, "footer_items")?;
    if field_str(&st.doc, "home_page").is_some() {
        // STUB S-HTTP-24: `validate_home_page` (`PathResolver(home_page).is_valid_path()`, renderer website).
        return Err(FrappeError::not_implemented(
            "saving Website Settings with home_page (PathResolver.is_valid_path)",
        ));
    }
    if st
        .doc
        .get("enable_google_indexing")
        .is_some_and(pyval::truthy)
    {
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `value` FROM `tabSingles` WHERE `doctype` = 'Google Settings' AND `field` = 'enable'",
            &[],
        )
        .await?;
        let enabled = check_value(rows.first().and_then(|r| r.get("value")));
        if !enabled {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "Enable Google API in Google Settings.",
            ));
        }
    }
    validate_redirects(ctx, st)
}

impl DocController for WebsiteSettingsController {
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
                Event::Validate => validate(ctx, st).await?,
                Event::OnUpdate => {
                    crate::custom::clear_cache_for(ctx, None).await?;
                }
                other => {
                    return Err(FrappeError::internal(format!(
                        "WebsiteSettingsController does not claim {}",
                        other.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// G2E-1: a raw `Google Settings.enable` of `'0'` (oracle fixture) does not turn the Google API on.
    #[test]
    fn single_check_is_cast() {
        assert!(!check_value(None));
        assert!(!check_value(Some(&Value::from("0"))));
        assert!(!check_value(Some(&Value::from(""))));
        assert!(!check_value(Some(&Value::Null)));
        assert!(check_value(Some(&Value::from("1"))));
        assert!(check_value(Some(&Value::Int(1))));
    }

    /// G2E-2: a `parent_label` starting with `^` = startswith (review G2: `^Men` matches `Menu`, `^Menu` does not match
    /// a label that is exactly `^Menu`), otherwise equality.
    #[test]
    fn parent_label_like_filter_document_get() {
        let s = |v: &str| Value::from(v);
        assert!(label_matches(Some(&s("Menu")), &s("Menu")));
        assert!(!label_matches(Some(&s("Menu ")), &s("Menu")));
        assert!(label_matches(Some(&s("Menu")), &s("^Men")));
        assert!(label_matches(Some(&s("Menu")), &s("^")));
        assert!(!label_matches(Some(&s("^Menu")), &s("^Menu")));
        assert!(label_matches(Some(&s("^Menu")), &s("^^Men")));
        assert!(!label_matches(Some(&s("Lain")), &s("^Men")));
        assert!(!label_matches(None, &s("^Men")));
        assert!(label_matches(None, &s("^")), "(None or '').startswith('')");
        assert!(label_matches(Some(&Value::Null), &s("^")));
        assert!(!label_matches(None, &s("Menu")));
    }
}
