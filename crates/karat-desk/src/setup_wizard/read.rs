//! The read methods of the first wizard slide, and `load_messages`.

use super::{only_system_manager, stages};
use crate::search::translate::dictionary;
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult, Value};
use karat_http::{Args, MethodResult};
use serde_json::{Map, Value as Json, json};

/// `load_languages()`: active languages in code order.
pub fn load_languages<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `language_code`, `language_name` FROM `tabLanguage` WHERE `enabled` = 1 ORDER BY `language_code`",
            &[],
        )
        .await?;
        let mut languages = Vec::with_capacity(rows.len());
        let mut codes_to_names = Map::new();
        for r in &rows {
            let cell = |k: &str| r.get(k).map_or(Json::Null, Value::to_json);
            let (code, name) = (cell("language_code"), cell("language_name"));
            languages.push(json!({ "value": name, "label": name, "description": code }));
            if let Json::String(code) = code {
                codes_to_names.insert(code, name);
            }
        }
        let current = language_name(ctx).await?;
        Ok(Some(json!({
            "default_language": current,
            "languages": languages,
            "codes_to_names": codes_to_names,
        })))
    })
}

/// `frappe.db.get_value("Language", frappe.local.lang, "language_name") or frappe.local.lang`.
async fn language_name(ctx: &mut Ctx) -> FrappeResult<String> {
    let lang = ctx.lang.clone();
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `language_name` FROM `tabLanguage` WHERE `name` = ?",
        &[Value::from(lang.as_str())],
    )
    .await?;
    let name = rows
        .first()
        .and_then(|r| r.get("language_name"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    Ok(name.map_or(lang, str::to_owned))
}

/// `load_user_details()`: the name and email of the person who signed up, from the cache; `None` if there are none.
pub fn load_user_details<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let mut out = Map::new();
        for key in ["full_name", "email"] {
            let value: Option<Json> = ctx
                .site
                .cache
                .hget(key, "signup")
                .await
                .map_err(FrappeError::from)?;
            out.insert(key.to_owned(), value.unwrap_or(Json::Null));
        }
        Ok(Some(Json::Object(out)))
    })
}

/// `load_messages(language)`: the site's default language is changed and committed, its translations go into
/// `__messages`.
pub fn load_messages<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        only_system_manager(ctx).await?;
        let language = Json::from(args.str("language").unwrap_or_default());
        let code = stages::language_code(ctx, &language).await?;
        let messages = match &code {
            Some(code) => dictionary(ctx, code).await?,
            None => Map::new(),
        };
        karat_doc::custom::clear_cache_for(ctx, None).await?;
        stages::set_default_language(ctx, code.as_deref()).await?;
        ctx.db.commit_and_chain().await?;
        ctx.set_response("__messages", Json::Object(messages));
        Ok(code.map(Json::String))
    })
}
