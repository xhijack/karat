//! Email Group (`email/doctype/email_group/email_group.py`) and Email Group Member. Importing subscribers from another
//! DocType and the welcome email are not ported yet.

use super::dbapi::{self, field, pluck};
use crate::controller::{ControllerRegistry, DocController, DocMethod, Event};
use crate::delete::{DeleteOpts, delete_doc};
use crate::{DocState, db, lifecycle, pyval, user, validators};
use indexmap::IndexMap;
use karat_core::pystr::py_strip;
use karat_core::{BoxFuture, Ctx, FrappeResult, MsgPrint, Value, urls};
use karat_db::query::ExecuteArgs;
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_perm::HasPerm;
use serde_json::{Map, Value as Json, json};
use std::collections::BTreeSet;
use std::sync::Arc;

pub const DOCTYPE: &str = "Email Group";
const MEMBER: &str = "Email Group Member";
const NAME: ParamType = ParamType::Union(&[Atom::Str, Atom::Int]);

struct EmailGroup;
struct Member;

pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(EmailGroup));
    reg.port(MEMBER, Arc::new(Member));
}

pub fn register_http(reg: &mut Registry) {
    const EMAILS: ParamType = ParamType::Union(&[Atom::Str, Atom::ListOf(&[Atom::Str])]);
    reg.method(
        MethodSpec::new(
            "frappe.email.doctype.email_group.email_group.add_subscribers",
            add_subscribers,
        )
        .params(&[
            Param::required("name", NAME),
            Param::required("email_list", EMAILS),
        ]),
    );
}

impl DocController for EmailGroup {
    fn events(&self) -> &'static [Event] {
        &[Event::Onload, Event::OnTrash]
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::Onload => {
                    let types = import_types(ctx).await?;
                    user::set_onload(st, "import_types", Json::Array(types));
                }
                Event::OnTrash => {
                    let filters = json!({ "email_group": field(st, "name") });
                    let opts = DeleteOpts {
                        force: true,
                        ..DeleteOpts::default()
                    };
                    for name in pluck(ctx, MEMBER, filters, "name").await? {
                        delete_doc(ctx, MEMBER, &Value::Str(name), &opts).await?;
                    }
                }
                _ => return Err(dbapi::unclaimed(DOCTYPE, ev)),
            }
            Ok(None)
        })
    }

    fn methods(&self) -> &'static [(&'static str, DocMethod)] {
        &[("preview_welcome_url", preview_welcome_url)]
    }

    fn method_params(&self, _method: &str) -> Option<&'static [&'static str]> {
        Some(&["email"])
    }
}

impl DocController for Member {
    fn events(&self) -> &'static [Event] {
        &[Event::AfterInsert, Event::AfterDelete]
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            if !self.events().contains(&ev) {
                return Err(dbapi::unclaimed(MEMBER, ev));
            }
            update_total_subscribers(ctx, &field(st, "email_group")).await?;
            Ok(None)
        })
    }
}

/// Options of the "Import Subscribers" dialog: DocTypes that are not Single and have an Email field.
async fn import_types(ctx: &mut Ctx) -> FrappeResult<Vec<Json>> {
    let singles = pluck(ctx, "DocType", json!({ "issingle": 1 }), "name").await?;
    let singles: BTreeSet<String> = singles.into_iter().collect();
    let args = ExecuteArgs::new()
        .set("fields", json!(["parent", "label"]))
        .set("filters", json!({ "options": "Email" }));
    let rows = dbapi::get_all(ctx, "DocField", args).await?;
    Ok(rows
        .iter()
        .filter_map(|r| {
            let parent = dbapi::text(r, "parent")?;
            let label = r.get("label").filter(|v| !v.is_null());
            let label = label.map_or_else(|| "None".to_owned(), pyval::cstr);
            (!singles.contains(&parent)).then(|| {
                let label = format!("{parent} ({label})");
                json!({ "value": parent, "label": label })
            })
        })
        .collect())
}

/// `update_total_subscribers`: recount the members without changing `modified`.
async fn update_total_subscribers(ctx: &mut Ctx, group: &str) -> FrappeResult<i64> {
    let mut st = dbapi::get_doc(ctx, DOCTYPE, group).await?;
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT COUNT(*) AS `n` FROM `tabEmail Group Member` WHERE `email_group` = ?",
        &[Value::from(group)],
    )
    .await?;
    let total = rows
        .first()
        .and_then(|r| r.get("n"))
        .map_or(0, crate::num::cint);
    st.doc.set("total_subscribers", Value::Int(total));
    let meta = st.metas.parent.clone();
    db::db_update(ctx, &st.doc, &meta).await?;
    Ok(total)
}

fn preview_welcome_url<'a>(
    _ctx: &'a mut Ctx,
    st: &'a mut DocState,
    args: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        let url = field(st, "welcome_url");
        if url.is_empty() {
            return Ok(None);
        }
        let add = st.doc.get("add_query_parameters");
        if !add.is_some_and(pyval::truthy) {
            return Ok(Some(json!(url)));
        }
        let email = match args.get("email") {
            None | Some(Json::Null) => "None".to_owned(),
            Some(v) => pyval::cstr(&pyval::from_json(v)),
        };
        let params = [("email", email), ("email_group", field(st, "name"))];
        Ok(Some(json!(add_query_params(&url, &params))))
    })
}

fn add_query_params(url: &str, params: &[(&str, String)]) -> String {
    let encoded: Vec<String> = params
        .iter()
        .map(|(k, v)| format!("{k}={}", urls::quote(v, " ").replace(' ', "+")))
        .collect();
    let encoded = encoded.join("&");
    let (rest, fragment) = url.split_once('#').unwrap_or((url, ""));
    let (base, query) = rest.split_once('?').unwrap_or((rest, ""));
    let query = if query.is_empty() {
        encoded
    } else {
        format!("{query}&{encoded}")
    };
    if fragment.is_empty() {
        format!("{base}?{query}")
    } else {
        format!("{base}?{query}#{fragment}")
    }
}

fn add_subscribers<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        // Uses the same permission as creating an Email Group Member through the form.
        karat_perm::has_permission_or_throw(ctx, HasPerm::new(MEMBER, "create")).await?;
        let name = args.get("name").map(pyval::from_json);
        let name = name.as_ref().map(pyval::cstr).unwrap_or_default();
        let emails: Vec<String> = match args.get("email_list") {
            Some(Json::Array(items)) => items
                .iter()
                .map(|e| pyval::cstr(&pyval::from_json(e)))
                .collect(),
            Some(Json::String(s)) => s.split([',', '\n']).map(str::to_owned).collect(),
            _ => Vec::new(),
        };
        let key = json!(name);
        if dbapi::get_text(ctx, DOCTYPE, &key, "welcome_email_template")
            .await?
            .is_some()
        {
            // STUB S-DOC-12: `send_welcome_email`.
            return Err(ctx.not_implemented("Email Group welcome email"));
        }

        let mut count = 0;
        for email in emails {
            let email = py_strip(&email).to_owned();
            let parsed = validators::valid_email_addresses(&email)?;
            if parsed.is_empty() {
                let message = format!("{email} is not a valid Email Address");
                ctx.msgprint(MsgPrint::new(message))?;
                continue;
            }
            let filters = json!({ "email_group": name, "email": parsed });
            if dbapi::exists(ctx, MEMBER, &filters).await? {
                continue;
            }
            let values: IndexMap<String, Value> = [("email_group", &name), ("email", &parsed)]
                .into_iter()
                .map(|(k, v)| (k.to_owned(), Value::Str(v.clone())))
                .collect();
            let mut member = DocState::from_values(ctx, MEMBER, values).await?;
            lifecycle::insert(ctx, &mut member).await?;
            count += 1;
        }
        ctx.msgprint(MsgPrint::new(format!("{count} subscribers added")))?;
        let total = update_total_subscribers(ctx, &name).await?;
        Ok(Some(json!(total)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn welcome_url_parameters() {
        let params = [
            ("email", "a+b@x.id".to_owned()),
            ("email_group", "G 1".to_owned()),
        ];
        let added = "email=a%2Bb%40x.id&email_group=G+1";
        for (url, want) in [
            ("https://x.id/a", format!("https://x.id/a?{added}")),
            (
                "https://x.id/a?b=1#c",
                format!("https://x.id/a?b=1&{added}#c"),
            ),
        ] {
            assert_eq!(add_query_params(url, &params), want);
        }
    }
}
