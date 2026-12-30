use karat::{Ctx, FrappeResult, Json, json};

/// `/api/v2/method/Min Note/tally`.
#[karat::whitelist]
pub async fn tally(_ctx: &mut Ctx, title: String) -> FrappeResult<Json> {
    Ok(json!(title.chars().count()))
}
