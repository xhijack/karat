//! Custom Icon (`core/doctype/custom_icon/custom_icon.py`). The symbol itself is built by
//! `crate::boot::custom_icon`.

use karat_core::html::sanitize_svg;
use karat_core::pystr::py_strip;
use karat_core::{BoxFuture, Ctx, FrappeResult, Value};
use karat_doc::controller::{ControllerRegistry, DocController, Event};
use karat_doc::masters::dbapi::{self, field};
use karat_doc::{DocState, cache_keys, custom};
use serde_json::Value as Json;
use std::sync::Arc;

const DOCTYPE: &str = "Custom Icon";
const SYMBOL_CACHE_KEY: &str = "custom_icon_symbols";

struct CustomIcon;

pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(CustomIcon));
}

impl DocController for CustomIcon {
    fn events(&self) -> &'static [Event] {
        &[Event::Validate, Event::OnUpdate, Event::OnTrash]
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::Validate => validate(ctx, st)?,
                Event::OnUpdate | Event::OnTrash => {
                    cache_keys::delete(ctx, &[SYMBOL_CACHE_KEY]).await?;
                    // Boot is stored per user and contains the icon list.
                    custom::clear_cache_for(ctx, None).await?;
                }
                _ => return Err(dbapi::unclaimed(DOCTYPE, ev)),
            }
            Ok(None)
        })
    }
}

/// The name becomes a DOM id and goes into the markup without escaping.
fn validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if !is_icon_name(&field(st, "icon_name")) {
        return Err(dbapi::throw(
            ctx,
            "Icon Name can only contain letters, numbers, hyphens and underscores",
        ));
    }
    let svg = sanitize_svg(&field(st, "svg"))?;
    let svg = py_strip(&svg).to_owned();
    if !is_single_svg(&svg) {
        return Err(dbapi::throw(ctx, "Content must be a single <svg> element"));
    }
    st.doc.set("svg", Value::Str(svg));
    Ok(())
}

/// `^[a-zA-Z0-9_-]+$`; `$` also matches before a final newline.
fn is_icon_name(name: &str) -> bool {
    let name = name.strip_suffix('\n').unwrap_or(name);
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn is_single_svg(svg: &str) -> bool {
    roxmltree::Document::parse(svg).is_ok_and(|d| d.root_element().tag_name().name() == "svg")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_name_and_content() {
        for name in ["a", "A-b_9", "a\n"] {
            assert!(is_icon_name(name), "{name:?}");
        }
        for name in ["", "a b", "a\"", "a\n\n", "\u{e9}"] {
            assert!(!is_icon_name(name), "{name:?}");
        }
        assert!(is_single_svg(
            r#"<svg xmlns="http://www.w3.org/2000/svg"><path d="M0 0"/></svg>"#
        ));
        for svg in ["", "teks", "<svg/><svg/>", "<g><svg/></g>"] {
            assert!(!is_single_svg(svg), "{svg}");
        }
    }
}
