//! `core/doctype/access_log/access_log.py:make_access_log`: the record that the report client sends after an export
//! or print.

use karat_core::{BoxFuture, Ctx, Value};
use karat_db::query::py;
use karat_doc::DocState;
use karat_doc::pyval::from_json;
use karat_doc::serialize::{ValidDict, get_valid_dict};
use karat_http::registry::Atom;
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::{Map, Value as Json};

pub(crate) fn make_access_log(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let get = |k: &str| args.get(k).map_or(Value::Null, from_json);
        // `cstr(filters) or None`: dicts and lists become their Python repr.
        let filters = match args.get("filters") {
            None | Some(Json::Null) => Value::Null,
            Some(f) => match py::str_of(f) {
                s if s.is_empty() => Value::Null,
                s => Value::Str(s),
            },
        };
        let user = Value::from(ctx.user.as_str());
        let values = indexmap::IndexMap::from([
            ("doctype".into(), Value::from("Access Log")),
            ("user".into(), user.clone()),
            ("export_from".into(), get("doctype")),
            ("reference_document".into(), get("document")),
            ("file_type".into(), get("file_type")),
            ("report_name".into(), get("report_name")),
            ("page".into(), get("page")),
            ("method".into(), get("method")),
            ("filters".into(), filters),
            ("columns".into(), get("columns")),
        ]);
        let mut st = DocState::from_values(ctx, "Access Log", values).await?;
        let now = Value::Str(karat_doc::defaults::now_str(ctx)?);
        st.doc.set("modified", now.clone());
        st.doc.set("modified_by", user.clone());
        st.doc.set("creation", now);
        st.doc.set("owner", user);
        let opts = ValidDict {
            convert_dates_to_str: true,
            ignore_virtual: true,
            ..ValidDict::default()
        };
        let record: Map<String, Json> = get_valid_dict(&st.doc, st.meta(), opts)?
            .into_iter()
            .map(|(k, v)| (k, v.to_json()))
            .collect();
        crate::deferred_insert::deferred_insert(ctx, "Access Log", &Json::Object(record)).await?;
        Ok(None)
    })
}

pub fn register(reg: &mut Registry) {
    let text = |name: &'static str| Param::optional(name, ParamType::Str);
    reg.method(
        MethodSpec::new(
            "frappe.core.doctype.access_log.access_log.make_access_log",
            make_access_log,
        )
        .params(&[
            text("doctype"),
            Param::optional("document", ParamType::StrOrInt),
            text("method"),
            text("file_type"),
            text("report_name"),
            Param::optional(
                "filters",
                ParamType::Union(&[Atom::Str, Atom::List, Atom::DictStrAny]),
            ),
            text("page"),
            text("columns"),
        ]),
    );
}
