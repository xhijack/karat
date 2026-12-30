use karat::{BoxFuture, Ctx, DocController, DocState, Event, FrappeResult, Json, Value, flt, sum};

/// Demo Task controller: `total_hours` is always the sum of the hours of its rows, whatever the client sends.
pub struct DemoTask;

impl DocController for DemoTask {
    fn events(&self) -> &'static [Event] {
        &[Event::Validate]
    }

    fn run<'a>(
        &'a self,
        _ctx: &'a mut Ctx,
        st: &'a mut DocState,
        _ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            let items = st.doc.children.get("items").into_iter().flatten();
            let total = sum(items.filter_map(|row| row.get("hours")).map(flt));
            st.doc.set("total_hours", Value::Float(total));
            Ok(None)
        })
    }
}
