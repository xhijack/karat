use karat::{Ctx, FrappeResult, Json, json};

/// `/api/method/karat_demo.api.hello`.
#[karat::whitelist]
pub async fn hello(_ctx: &mut Ctx, name: String) -> FrappeResult<Json> {
    Ok(json!(format!("hello {name}")))
}
