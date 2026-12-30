//! Language controller (M6 S10 and S36, FR-CLI-3): `frappe/core/doctype/language/language.py`. `before_rename` is
//! not claimed: rename does not exist yet.

use crate::controller::{ControllerRegistry, DocController, Event};
use crate::defaults::{ClearDefault, clear_default, set_default};
use crate::user_group::delete_cache_key;
use crate::{DocState, pyval};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeResult, Value};
use serde_json::Value as Json;
use std::sync::Arc;

const EVENTS: &[Event] = &[Event::Validate, Event::OnUpdate];
/// User defaults that follow the user's language (`update_user_defaults`).
const USER_DEFAULTS: [&str; 4] = [
    "date_format",
    "time_format",
    "number_format",
    "first_day_of_the_week",
];

struct LanguageController;

pub fn register(reg: &mut ControllerRegistry) {
    reg.port("Language", Arc::new(LanguageController));
}

impl DocController for LanguageController {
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
            if ev == Event::Validate {
                let code = st.doc.get("language_code").map(pyval::cstr);
                if !valid_code(&code.unwrap_or_default()) {
                    return Err(ctx.throw(
                        ExcType::ValidationError,
                        "Language Code must begin and end with a letter and can only contain letters, hyphen or \
                         underscore.",
                    ));
                }
            } else {
                delete_cache_key(ctx, "languages_with_name").await?;
                delete_cache_key(ctx, "languages").await?;
                update_user_defaults(ctx, st).await?;
            }
            Ok(None)
        })
    }
}

/// `^[a-zA-Z]+[-_]*[a-zA-Z]+$`; `$` also matches before the last newline.
fn valid_code(code: &str) -> bool {
    let code = code.strip_suffix('\n').unwrap_or(code);
    let head = code.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let letters = head.trim_end_matches(['-', '_']);
    code.len() >= 2
        && head.len() < code.len()
        && letters.bytes().all(|b| b.is_ascii_alphabetic())
        && (head.is_empty() || !letters.is_empty())
}

/// `update_user_defaults`: changed fields are copied to the defaults of every user with this language.
async fn update_user_defaults(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    let users = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabUser` WHERE `language` = ? ORDER BY `creation` DESC",
        &[name],
    )
    .await?;
    for key in USER_DEFAULTS {
        if !st.has_value_changed(key) {
            continue;
        }
        let value = st.doc.get(key).filter(|v| pyval::truthy(v));
        for user in users.iter().filter_map(|u| u.get("name")?.as_str()) {
            match value {
                Some(value) => set_default(ctx, key, value, user, None).await?,
                None => {
                    let args = ClearDefault {
                        key: Some(key),
                        parent: Some(user),
                        ..ClearDefault::default()
                    };
                    clear_default(ctx, args).await?;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_codes() {
        for ok in ["en", "id", "zh-TW", "pt_BR", "sr--ba", "a-b", "en\n"] {
            assert!(valid_code(ok), "{ok:?}");
        }
        for bad in ["", "e", "-en", "en-", "e1n", "zh-T-W", "en US", "\u{e9}n"] {
            assert!(!valid_code(bad), "{bad:?}");
        }
    }
}
