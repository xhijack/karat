use karat::{Ctx, FrappeResult, Json, json};

/// `/api/method/{{name}}.api.hello?name=World`, for logged-in users.
#[karat::whitelist]
pub async fn hello(_ctx: &mut Ctx, name: String) -> FrappeResult<Json> {
    Ok(json!(format!("Hello, {name}")))
}
