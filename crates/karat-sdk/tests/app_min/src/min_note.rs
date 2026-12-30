use karat::{BoxFuture, Ctx, DocController, DocMethod, DocState, Event, ExcType, FrappeResult};
use karat::{Json, JsonMap, Value, json};

/// Controller DocType Min Note.
pub struct MinNote;

impl DocController for MinNote {
    fn events(&self) -> &'static [Event] {
        &[Event::Validate]
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        _ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            let title = title(st);
            if title == "reject" {
                return Err(ctx.throw(ExcType::ValidationError, "Title rejected"));
            }
            st.doc
                .set("title_length", Value::Int(title.chars().count() as i64));
            Ok(None)
        })
    }

    fn methods(&self) -> &'static [(&'static str, DocMethod)] {
        &[("greet", |_ctx, st, args| Box::pin(greet(st, args)))]
    }

    fn method_params(&self, method: &str) -> Option<&'static [&'static str]> {
        (method == "greet").then_some(&["person"])
    }
}

fn title(st: &DocState) -> String {
    match st.doc.get("title") {
        Some(Value::Str(s)) => s.clone(),
        _ => String::new(),
    }
}

/// `doc.greet(person)`, called by Desk through `run_doc_method`.
async fn greet(st: &mut DocState, args: JsonMap) -> FrappeResult<Option<Json>> {
    let item_name = args.get("person").and_then(Json::as_str).unwrap_or("?");
    Ok(Some(json!(format!("{item_name}: {}", title(st)))))
}

/// `min_note_dashboard.py:get_data`.
pub fn dashboard() -> Json {
    json!({ "fieldname": "min_note", "transactions": [{ "label": "Related", "items": ["ToDo"] }] })
}
