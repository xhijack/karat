//! Controller Letter Head `Ported` (`frappe/printing/doctype/letter_head/letter_head.py`, v16.63.1; M6 S14,
//! FR-DESK-13).

use crate::controller::{ControllerRegistry, DocController, Event};
use crate::defaults::{ClearDefault, clear_default};
use crate::{DocState, num, pyval};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use serde_json::Value as Json;
use std::sync::Arc;

pub const DOCTYPE: &str = "Letter Head";

/// Claimed events (Letter Head manifest).
pub const EVENTS: &[Event] = &[
    Event::BeforeInsert,
    Event::Validate,
    Event::OnUpdate,
    Event::OnTrash,
];

/// Controller Letter Head.
pub struct LetterHeadController;

/// Register Letter Head as `Ported` in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(LetterHeadController));
}

impl DocController for LetterHeadController {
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
                Event::BeforeInsert => {
                    if !installing(ctx) {
                        st.doc.set("source", Value::from("Image"));
                    }
                }
                Event::Validate => {
                    set_image(ctx, st)?;
                    validate_disabled_and_default(ctx, st).await?;
                }
                Event::OnUpdate => {
                    set_as_default(ctx, st).await?;
                    crate::custom::clear_cache_for(ctx, None).await?;
                }
                Event::OnTrash => {
                    clear_defaults(ctx, st).await?;
                    crate::custom::clear_cache_for(ctx, None).await?;
                }
                _ => {
                    return Err(FrappeError::internal(format!(
                        "LetterHeadController does not claim {}",
                        ev.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

fn installing(ctx: &Ctx) -> bool {
    ctx.flags.in_migrate || ctx.flags.in_install.is_some()
}

fn text(st: &DocState, field: &str) -> String {
    st.doc
        .get(field)
        .filter(|v| !v.is_null())
        .map(pyval::cstr)
        .unwrap_or_default()
}

fn on(st: &DocState, field: &str) -> bool {
    st.doc.get(field).is_some_and(pyval::truthy)
}

/// The image field of the letter's header or footer and the HTML field that results from it.
struct Part {
    source: &'static str,
    image: &'static str,
    width: &'static str,
    height: &'static str,
    align: &'static str,
    html: &'static str,
    label: &'static str,
    target: &'static str,
}

const PARTS: [Part; 2] = [
    Part {
        source: "source",
        image: "image",
        width: "image_width",
        height: "image_height",
        align: "align",
        html: "content",
        label: "Header",
        target: "Letter Head",
    },
    Part {
        source: "footer_source",
        image: "footer_image",
        width: "footer_image_width",
        height: "footer_image_height",
        align: "footer_align",
        html: "footer",
        label: "Footer",
        target: "Footer",
    },
];

/// `set_image` and `set_image_as_html`. Values go into the HTML without escaping, like upstream.
fn set_image(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    for part in &PARTS {
        if text(st, part.source) != "Image" {
            continue;
        }
        let image = text(st, part.image);
        let path = image.split('?').next().unwrap_or_default();
        let is_image =
            crate::file::mime::guess_mimetype(path)?.is_some_and(|mime| mime.starts_with("image/"));
        if !is_image {
            let message = format!(
                "Please attach an image file to set HTML for {}.",
                part.target
            );
            ctx.msgprint(MsgPrint::new(message).alert().indicator("orange"))?;
            continue;
        }
        let size = |field: &str| num::flt(st.doc.get(field).unwrap_or(&Value::Null));
        let (width, height) = (size(part.width), size(part.height));
        st.doc.set(part.width, Value::Float(width));
        st.doc.set(part.height, Value::Float(height));
        let (dimension, value) = if width > height {
            ("width", width)
        } else {
            ("height", height)
        };
        let value = match value {
            0.0 => String::new(),
            v => pyval::cstr(&Value::Float(v)),
        };
        let html = format!(
            "<div style=\"text-align: {};\">\n<img src=\"{image}\" alt=\"{}\"\n{dimension}=\"{value}\" style=\"{dimension}: {value}px;\">\n</div>",
            text(st, part.align).to_lowercase(),
            text(st, "name"),
        );
        st.doc.set(part.html, Value::Str(html));
        let message = format!("{} HTML set from attachment {image}", part.label);
        ctx.msgprint(MsgPrint::new(message).alert())?;
    }
    Ok(())
}

async fn validate_disabled_and_default(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let (disabled, default) = (on(st, "disabled"), on(st, "is_default"));
    if disabled && default {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "Letter Head cannot be both disabled and default",
        ));
    }
    if !st.is_new() || default || disabled || installing(ctx) {
        return Ok(());
    }
    let existing = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabLetter Head` WHERE `is_default` = 1 LIMIT 1",
        &[],
    )
    .await?;
    if existing.is_empty() {
        st.doc.set("is_default", Value::Int(1));
    }
    Ok(())
}

async fn set_as_default(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if !on(st, "is_default") {
        return clear_defaults(ctx, st).await;
    }
    let name = Value::Str(text(st, "name"));
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabLetter Head` SET `is_default` = 0 WHERE `name` != ?",
        std::slice::from_ref(&name),
    )
    .await?;
    crate::system_settings::set_default(ctx, "letter_head", &name).await?;
    let content = st.doc.get("content").cloned().unwrap_or(Value::Null);
    crate::system_settings::set_default(ctx, "default_letter_head_content", &content).await
}

/// `clear_default(key, value)` for both keys; an empty content deletes all rows of that key, like upstream.
async fn clear_defaults(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    for (key, field) in [
        ("letter_head", "name"),
        ("default_letter_head_content", "content"),
    ] {
        let value = text(st, field);
        clear_default(
            ctx,
            ClearDefault {
                key: Some(key),
                value: Some(&value),
                ..Default::default()
            },
        )
        .await?;
    }
    Ok(())
}
