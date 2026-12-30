//! Print Settings for one print (`www/printview.py:get_allowed_print_settings_override`,
//! `validate_print_for_docstatus`).
//!
//! The draft/cancelled guard reads [`Settings::saved`]. Of the `settings` sent by the client, the template
//! only sees the keys allowed by
//! `get_allowed_print_settings_override` (DEV-66).

use karat_core::{Ctx, Document, ExcType, FrappeError, FrappeResult, wire_struct};
use karat_doc::{num, pyval};
use serde_json::{Map, Value as Json, json};

pub(super) const DOCTYPE: &str = "Print Settings";

pub(super) struct Settings {
    /// Print Settings in the DB.
    pub saved: Document,
    /// The keys of the client's `settings` that may override.
    pub overrides: Map<String, Json>,
}

wire_struct!(Settings { saved, overrides });

impl Settings {
    /// `client`: the `settings` argument, whether or not it is already a JSON object.
    pub(super) async fn load(ctx: &mut Ctx, client: Option<&Json>) -> FrappeResult<Self> {
        let Some(loaded) = karat_doc::load::get_doc(ctx, DOCTYPE, DOCTYPE, false).await? else {
            return Err(FrappeError::internal("Print Settings does not exist"));
        };
        let client = match client {
            Some(v) => karat_core::json::parse_json(v)?,
            None => Json::Null,
        };
        let sizes = loaded
            .meta()
            .get_field("pdf_page_size")
            .and_then(|df| df.options())
            .unwrap_or_default();
        let overrides = match &client {
            Json::Object(client) => allowed_overrides(client, sizes),
            v if !karat_core::pystr::truthy(v) => Map::new(),
            // STUB S-DESK-10: `print_settings.update(settings)` with a value that is not a dict.
            _ => return Err(ctx.not_implemented("print settings that are not a JSON object")),
        };
        Ok(Self {
            saved: loaded.doc,
            overrides,
        })
    }

    pub(super) fn on(&self, key: &str) -> bool {
        self.saved.get(key).is_some_and(|v| num::cint(v) != 0)
    }

    /// `print_settings` in the template.
    pub(super) fn for_template(&self) -> Map<String, Json> {
        let mut all: Map<String, Json> = self
            .saved
            .fields
            .iter()
            .map(|(k, v)| (k.clone(), v.to_json()))
            .collect();
        all.extend(self.overrides.clone());
        all
    }

    /// The guard for draft and cancelled.
    pub(super) fn check_docstatus(
        &self,
        ctx: &mut Ctx,
        doc: &Document,
        submittable: bool,
    ) -> FrappeResult<()> {
        let message = match doc.get("docstatus").map_or(0, num::cint) {
            0 if submittable && !self.on("allow_print_for_draft") => {
                "Not allowed to print draft documents"
            }
            2 if submittable && !self.on("allow_print_for_cancelled") => {
                "Not allowed to print cancelled documents"
            }
            _ => return Ok(()),
        };
        Err(ctx.throw(ExcType::PermissionError, message))
    }
}

/// `get_allowed_print_settings_override(doc, settings)`. No core DocType has `doc.get_print_settings`.
fn allowed_overrides(client: &Map<String, Json>, page_sizes: &str) -> Map<String, Json> {
    let font = |f: &str| f.bytes().all(|b| b.is_ascii_alphanumeric() || b == b' ');
    client
        .iter()
        .filter_map(|(key, value)| {
            let text = value.as_str();
            let value = match key.as_str() {
                "pdf_page_height" | "pdf_page_width" => json!(num::flt(&pyval::from_json(value))),
                "pdf_page_size" if text.is_some_and(|t| page_sizes.split('\n').any(|s| s == t)) => {
                    value.clone()
                }
                "page_orientation" if matches!(text, Some("" | "Portrait" | "Landscape")) => {
                    value.clone()
                }
                "print_font" if text.is_some_and(font) => value.clone(),
                _ => return None,
            };
            Some((key.clone(), value))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn only_allowed_keys() {
        let client = json!({
            "allow_print_for_draft": 1, "allow_print_for_cancelled": 1, "with_letterhead": 0, "font": "x",
            "pdf_page_size": "A5", "page_orientation": "Landscape", "print_font": "Open Sans",
            "pdf_page_width": "80.5", "pdf_page_height": null,
        });
        assert_eq!(
            Json::Object(allowed_overrides(
                client.as_object().unwrap(),
                "A4\nA5\nCustom"
            )),
            json!({
                "pdf_page_size": "A5", "page_orientation": "Landscape", "print_font": "Open Sans",
                "pdf_page_width": 80.5, "pdf_page_height": 0.0,
            })
        );
        let bad =
            json!({"pdf_page_size": "A5000", "page_orientation": "Miring", "print_font": "x;}"});
        assert!(allowed_overrides(bad.as_object().unwrap(), "A4\nA5").is_empty());
        let types = json!({"pdf_page_size": 4, "page_orientation": null, "print_font": ["x"]});
        assert!(allowed_overrides(types.as_object().unwrap(), "A4\nA5").is_empty());
    }
}
