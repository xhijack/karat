//! Random templates from `tests/gen_print_jinja.py` (K-M6-101): the output equals Jinja2, or is D-4; it never
//! differs silently. Another corpus is read from `KARAT_JINJA_CORPUS`, and the result per template is written to
//! `KARAT_JINJA_OUT`.

use super::*;
use crate::print::format_env::Snapshot;
use karat_core::MetaRow;
use karat_doc::Metas;
use minijinja::value::Tuple;
use serde_json::json;
use std::panic::{AssertUnwindSafe, catch_unwind};
use time::macros::format_description;

const CORPUS: &str = include_str!("../../../tests/data/print_jinja_random.json");
const PARENT: &str = "Test Invoice";
const CHILD: &str = "Test Row";

/// A value `{"$": kind, "v": content}`; `None` for plain JSON.
fn tagged(v: &Json) -> Option<(&str, &Json)> {
    Some((v.get("$")?.as_str()?, v.get("v")?))
}

/// The value of a document field.
fn field(v: &Json) -> Kv {
    let Some((kind, inner)) = tagged(v) else {
        return pyval::from_json(v);
    };
    let text = inner.as_str().unwrap_or_default();
    let date = format_description!("[year]-[month]-[day]");
    let datetime = format_description!(
        "[year]-[month]-[day] [hour]:[minute]:[second][optional [.[subsecond digits:6]]]"
    );
    match kind {
        "date" => Kv::Date(time::Date::parse(text, date).unwrap()),
        "datetime" => Kv::Datetime(time::PrimitiveDateTime::parse(text, datetime).unwrap()),
        "timedelta" => Kv::Time(time::Duration::seconds(inner.as_i64().unwrap())),
        _ => panic!("{kind}"),
    }
}

fn value(v: &Json) -> Value {
    let items = |v: &Json| v.as_array().unwrap().iter().map(value).collect::<Vec<_>>();
    match tagged(v) {
        Some(("tuple", inner)) => Value::from_object(Tuple::new(items(inner))),
        Some(("_dict", inner)) => dict_value(inner.as_object().unwrap(), &Document::new(PARENT)),
        _ => to_value(&field(v)),
    }
}

fn document(doctype: &str, v: &Json) -> Document {
    let mut doc = Document::new(doctype);
    for (name, v) in v.as_object().unwrap() {
        match v.as_array() {
            Some(rows) => {
                let rows = rows.iter().map(|r| document(CHILD, r)).collect();
                doc.children.insert(name.clone(), rows);
            }
            None if name != "doctype" => {
                doc.fields.insert(name.clone(), field(v));
            }
            None => {}
        }
    }
    doc
}

/// A meta whose fields are the contents of `v`.
fn meta(doctype: &str, v: &Json) -> DocMeta {
    let mut meta = DocMeta::new(doctype);
    let is_submittable = (doctype == PARENT).into();
    // A custom DocType: its class is `Document`, so an attribute that it does not have does not exist.
    meta.attrs.insert("custom".into(), Kv::Int(1));
    meta.attrs
        .insert("is_submittable".into(), Kv::Int(is_submittable));
    for (name, v) in v.as_object().unwrap() {
        let row = [
            ("fieldname", name.as_str()),
            ("fieldtype", if v.is_array() { "Table" } else { "Data" }),
            ("options", if v.is_array() { CHILD } else { "" }),
        ];
        let row = row.map(|(k, v)| (k.to_owned(), Kv::Str(v.to_owned())));
        if !["doctype", "name", "idx"].contains(&name.as_str()) {
            meta.fields.push(MetaRow::new("DocField", row.into()));
        }
    }
    meta
}

#[test]
fn random_templates_match_jinja2() {
    let path = std::env::var("KARAT_JINJA_CORPUS").ok();
    let text = path.map_or(CORPUS.to_owned(), |p| std::fs::read_to_string(p).unwrap());
    let corpus: Json = serde_json::from_str(&text).unwrap();
    let root = std::env::temp_dir().join(format!("karat-m6s14-random-{}", std::process::id()));
    for (name, source) in corpus["files"].as_object().unwrap() {
        let path = AppFiles::new(&root).app_path("frappe", name).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, source.as_str().unwrap()).unwrap();
    }
    let doc = document(PARENT, &corpus["doc"]);
    let mut metas = Metas::single(meta(PARENT, &corpus["doc"]));
    metas.set_meta(Arc::new(meta(CHILD, &corpus["doc"]["items"][0])));
    let context = corpus["context"].as_object().unwrap();
    let context: Vec<_> = context
        .iter()
        .map(|(k, v)| (k.as_str(), value(v)))
        .collect();

    let (mut lines, mut wrong, mut same, mut outside) = (String::new(), Vec::new(), 0, 0);
    for case in corpus["templates"].as_array().unwrap() {
        let (source, expected) = (case[0].as_str().unwrap(), case[1].as_str());
        let site = SiteData {
            apps: vec!["frappe".into()],
            user: "Administrator".into(),
            tr: Translator::identity(),
            metas: metas.clone(),
            snapshot: Snapshot::for_test(),
        };
        let files = AppFiles::new(&root);
        let p = Print::new(files, site, doc.clone(), MaskedNames::default(), vec![]);
        let root = [("doc", p.doc_value())];
        let vars = Value::from_pairs(context.iter().cloned().chain(root));
        let done = catch_unwind(AssertUnwindSafe(|| p.render_format(source, vars)));
        let (kind, got) = match done {
            Err(_) => ("panic", String::new()),
            Ok(Ok(got)) if Some(got.as_str()) == expected => ("same", got),
            Ok(Ok(got)) => ("diff", got),
            Ok(Err(e)) => {
                let error = p.frappe_error(&e);
                let kind = match (expected, error.exc) {
                    (None, _) => "same",
                    (_, ExcType::NotImplementedError) => "D-4",
                    _ => "error",
                };
                (kind, error.message)
            }
        };
        match kind {
            "same" => same += 1,
            "D-4" => outside += 1,
            _ => wrong.push(format!("{source}: {got:?}, Jinja2 {expected:?}")),
        }
        lines += &json!([kind, source, expected, got]).to_string();
        lines.push('\n');
    }
    std::fs::remove_dir_all(&root).unwrap();
    println!("same {same}, D-4 {outside}, different {}", wrong.len());
    if let Ok(path) = std::env::var("KARAT_JINJA_OUT") {
        std::fs::write(path, lines).unwrap();
    }
    assert!(wrong.is_empty(), "{:#?}", &wrong[..wrong.len().min(20)]);
}
