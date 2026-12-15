//! Controller Website Settings `Ported` (M5 S9, bagian M5 S-DOC-12, gaps G4, U4a):
//! `frappe/website/doctype/website_settings/website_settings.py:WebsiteSettings`.
//!
//! - `validate`: `validate_top_bar_items` dan `validate_footer_items` (`parent_label` harus ada dan tanpa URL),
//!   `validate_home_page` (`PathResolver(home_page).is_valid_path()` milik renderer website `karat-desk`: D-4 STUB
//!   S-HTTP-24 bila `home_page` terisi), `validate_google_settings` (`enable_google_indexing` butuh Google Settings
//!   `enable`), `validate_redirects` (`re.compile(source.strip("/ ") + "$")` dan `re.sub(source, target, "")`: pola tanpa
//!   metakarakter berisiko dan target tanpa backslash diterima; selain itu D-4 STUB S-HTTP-24, regex Python U3 S23).
//! - `on_update` -> `clear_cache()`: `frappe.clear_cache(user="Guest")`, `website.utils.clear_cache()`, lalu
//!   `frappe.clear_cache()` penuh; yang terakhir mencakup keduanya ([`karat_meta::cache::clear_site_cache`]: semua kunci
//!   non-persisten dan L1 semua jenis, termasuk cache halaman dan rute website).

use crate::DocState;
use crate::controller::{ControllerRegistry, DocController, Event};
use crate::pyval;
use karat_core::{BoxFuture, Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;
use std::sync::Arc;

pub const DOCTYPE: &str = "Website Settings";

/// Event controller (manifest `WebsiteSettings`: `validate`, `on_update`).
pub const EVENTS: &[Event] = &[Event::Validate, Event::OnUpdate];

/// Controller Website Settings.
pub struct WebsiteSettingsController;

/// Daftarkan Website Settings `Ported`.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(WebsiteSettingsController));
}

fn field_str(d: &Document, f: &str) -> Option<String> {
    d.get(f).filter(|v| pyval::truthy(v)).map(pyval::cstr)
}

/// Satu filter `{"label": parent_label}` di `Document.get(table, filters)` -> `model/document.py:_filter`: nilai str
/// berawalan `^` menjadi `("^", v[1:])`, yaitu `(label or "").startswith(v[1:])` (`utils/data.py:compare`,
/// `operator_map["^"]`); nilai lain `("=", v)`, yaitu `label == v` (G2E-2, K-M5-32).
fn label_matches(label: Option<&Value>, parent_label: &Value) -> bool {
    match parent_label {
        Value::Str(s) if s.starts_with('^') => {
            let prefix = &s['^'.len_utf8()..];
            // `(a or "")`: label kosong atau tidak ada menjadi "" (label adalah field Data, selalu str).
            label
                .filter(|l| pyval::truthy(l))
                .map(pyval::cstr)
                .unwrap_or_default()
                .starts_with(prefix)
        }
        _ => label.is_some_and(|l| pyval::py_eq(l, parent_label)),
    }
}

/// `validate_top_bar_items`/`validate_footer_items` untuk tabel `table`.
fn validate_items(ctx: &mut Ctx, st: &DocState, table: &str) -> FrappeResult<()> {
    let rows = st.doc.children.get(table).cloned().unwrap_or_default();
    for item in &rows {
        let Some(parent_label) = item.get("parent_label").filter(|v| pyval::truthy(v)) else {
            continue;
        };
        let idx = item.get("idx").map(pyval::cstr).unwrap_or_default();
        // `self.get(table, {"label": parent_label})`: baris pertama yang cocok menurut `_filter`.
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

/// Pola redirect yang pasti sama hasil kompilasinya di `re` Python dan crate `regex`: hanya huruf/angka ASCII,
/// tanda baca literal, `.`, `^`, `$`, `|`, grup `(...)` tidak kosong, dan kuantor `*`/`+`/`?` tunggal sesudah
/// atom (bukan sesudah kuantor lain, `(`, `|`, `^`, atau `$`; `re` menolak "nothing to repeat"/"multiple repeat",
/// sedangkan kuantor ganda Python 3.11+ bisa possessive). Selain itu D-4 (S-HTTP-24 d).
fn simple_pattern(source: &str) -> bool {
    let mut prev: Option<char> = None;
    for c in source.chars() {
        let ok = match c {
            '*' | '+' | '?' => prev.is_some_and(|p| {
                p.is_ascii_alphanumeric() || matches!(p, '.' | ')' | '/' | '-' | '_')
            }),
            '(' | ')' | '|' | '^' | '$' | '.' => true,
            '/' | '-' | '_' | '~' | '%' | ':' | '=' | '&' | ',' | ';' | '@' | '!' | '\'' | '#'
            | ' ' => true,
            c => c.is_ascii_alphanumeric(),
        };
        if !ok {
            return false;
        }
        prev = Some(c);
    }
    !source.contains("()") && regex::Regex::new(source).is_ok()
}

/// `validate_redirects`.
fn validate_redirects(st: &DocState) -> FrappeResult<()> {
    let rows = st
        .doc
        .children
        .get("route_redirects")
        .cloned()
        .unwrap_or_default();
    for row in &rows {
        let source = row.get("source").map(pyval::cstr).unwrap_or_default();
        let source = format!("{}$", source.trim_matches(|c| c == '/' || c == ' '));
        let target = row.get("target").map(pyval::cstr).unwrap_or_default();
        if !simple_pattern(&source) || target.contains('\\') {
            // STUB S-HTTP-24: `validate_redirects` untuk regex Python di luar subset aman (`re.compile`/`re.sub`
            // template), port regex Python U3 S23.
            return Err(FrappeError::not_implemented(format!(
                "simpan Website Settings dengan route_redirects regex {source:?}"
            )));
        }
    }
    Ok(())
}

/// Nilai Check Single seperti `frappe.get_cached_value("Google Settings", None, "enable")`: dokumen Single lewat
/// `Document._fix_numeric_types` (Check = `cint`), jadi teks `'0'` dari `tabSingles` bernilai 0 (G2E-1, K-M5-32).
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
            "simpan Website Settings dengan home_page (PathResolver.is_valid_path)",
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
    validate_redirects(st)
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
                    karat_meta::cache::clear_site_cache(ctx)
                        .await
                        .map_err(FrappeError::from)?;
                }
                other => {
                    return Err(FrappeError::internal(format!(
                        "WebsiteSettingsController tidak mengklaim {}",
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

    /// G2E-1: `Google Settings.enable` mentah `'0'` (fixture oracle) tidak menyalakan Google API.
    #[test]
    fn check_single_di_cast() {
        assert!(!check_value(None));
        assert!(!check_value(Some(&Value::from("0"))));
        assert!(!check_value(Some(&Value::from(""))));
        assert!(!check_value(Some(&Value::Null)));
        assert!(check_value(Some(&Value::from("1"))));
        assert!(check_value(Some(&Value::Int(1))));
    }

    /// G2E-2: `parent_label` berawalan `^` = startswith (review G2: `^Men` cocok dengan `Menu`, `^Menu` tidak cocok
    /// dengan label persis `^Menu`), selain itu kesetaraan.
    #[test]
    fn parent_label_seperti_filter_document_get() {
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

    #[test]
    fn pola_redirect_aman() {
        for ok in [
            "old-page$",
            "blog/(.*)$",
            "a|b$",
            "x.y+$",
            "^p/(a|b)?$",
            "q=1&r$",
        ] {
            assert!(simple_pattern(ok), "{ok}");
        }
        for bad in [
            r"a\d$",
            "(?P<x>a)$",
            "a{2}$",
            "[[:alpha:]]$",
            "a(b$",
            "^p[0-9]$",
            "a**$",
            "a*+$",
            "*a$",
            "a|*$",
            "^*$",
            "()$",
            ".*?$",
            "é$",
        ] {
            assert!(!simple_pattern(bad), "{bad}");
        }
    }
}
