use karat::{Ctx, DocState, Event, FrappeResult, Json, JsonMap, Value, json};

/// Demo Task `doc_events` `on_update`: record the total hours in the document timeline.
pub async fn log_total(ctx: &mut Ctx, st: &mut DocState, _: Event) -> FrappeResult<Option<Json>> {
    let total = match st.doc.get("total_hours") {
        Some(Value::Float(total)) => *total,
        _ => 0.0,
    };
    let mut values = JsonMap::new();
    for (key, value) in [
        ("doctype", json!("Comment")),
        ("comment_type", json!("Info")),
        ("reference_doctype", json!("Demo Task")),
        ("reference_name", json!(st.doc.name())),
        ("content", json!(format!("Total {total:.2} hours"))),
    ] {
        values.insert(key.to_owned(), value);
    }
    karat::insert_doc_ignore_permissions(ctx, values).await?;
    Ok(None)
}
