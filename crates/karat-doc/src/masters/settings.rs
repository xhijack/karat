//! Settings and masters with little behaviour: Client Script, Translation, Currency, Domain Settings, Activity Log, and
//! UTM.

use super::dbapi::{self, field};
use crate::controller::{ControllerRegistry, DocController, Event};
use crate::{DocState, cache_keys, custom, defaults, guard};
use karat_core::{BoxFuture, Ctx, FrappeResult, Value, html, urls};
use serde_json::Value as Json;
use std::sync::Arc;

const CLIENT_SCRIPT: &str = "Client Script";
const TRANSLATION: &str = "Translation";
const CURRENCY: &str = "Currency";
const DOMAIN_SETTINGS: &str = "Domain Settings";
const ACTIVITY_LOG: &str = "Activity Log";
/// The `before_save` of all three is the same.
const UTM: [&str; 3] = ["UTM Campaign", "UTM Medium", "UTM Source"];

/// `translate.py:USER_TRANSLATION_KEY` and `MERGED_TRANSLATION_KEY`: a hash per language.
const TRANSLATION_KEYS: [&str; 2] = ["lang_user_translations", "merged_translations"];

struct ClientScript;
struct Translation;
struct Currency;
struct DomainSettings;
struct ActivityLog;
struct Utm;

pub fn register(reg: &mut ControllerRegistry) {
    reg.port(CLIENT_SCRIPT, Arc::new(ClientScript));
    reg.port(TRANSLATION, Arc::new(Translation));
    reg.port(CURRENCY, Arc::new(Currency));
    reg.port(DOMAIN_SETTINGS, Arc::new(DomainSettings));
    reg.port(ACTIVITY_LOG, Arc::new(ActivityLog));
    for doctype in UTM {
        reg.port(doctype, Arc::new(Utm));
    }
}

/// `custom/doctype/client_script/client_script.py`: the script is part of the form meta, so the meta of its DocType is
/// dropped.
impl DocController for ClientScript {
    fn events(&self) -> &'static [Event] {
        &[Event::OnUpdate, Event::OnTrash]
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            if !self.events().contains(&ev) {
                return Err(dbapi::unclaimed(CLIENT_SCRIPT, ev));
            }
            custom::clear_cache_for(ctx, Some(&field(st, "dt"))).await?;
            Ok(None)
        })
    }
}

/// `core/doctype/translation/translation.py`.
impl DocController for Translation {
    fn events(&self) -> &'static [Event] {
        &[Event::Validate, Event::OnUpdate, Event::OnTrash]
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::Validate => {
                    if let Some(Value::Str(text)) = st.doc.get("translated_text") {
                        let clean = html::sanitize_html(text)?;
                        st.doc.set("translated_text", Value::Str(clean));
                    }
                }
                Event::OnUpdate => {
                    clear_translations(ctx, &field(st, "language")).await?;
                    if st.has_value_changed("language") {
                        let old = st.get_value_before_save("language").map(crate::pyval::cstr);
                        if let Some(old) = old {
                            clear_translations(ctx, &old).await?;
                        }
                    }
                }
                Event::OnTrash => clear_translations(ctx, &field(st, "language")).await?,
                _ => return Err(dbapi::unclaimed(TRANSLATION, ev)),
            }
            Ok(None)
        })
    }
}

async fn clear_translations(ctx: &mut Ctx, language: &str) -> FrappeResult<()> {
    for key in TRANSLATION_KEYS {
        cache_keys::hdel(ctx, key, language).await?;
    }
    Ok(())
}

/// `geo/doctype/currency/currency.py`: the number formats in boot come from here, so the whole site cache is dropped.
impl DocController for Currency {
    fn events(&self) -> &'static [Event] {
        &[Event::Validate]
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        _st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            if ev != Event::Validate {
                return Err(dbapi::unclaimed(CURRENCY, ev));
            }
            custom::clear_cache_for(ctx, None).await?;
            Ok(None)
        })
    }
}

/// `core/doctype/domain_settings/domain_settings.py`. Without a `domains` hook, `Domain.setup_domain` changes nothing,
/// so all that is left is the check that the Domain exists and dropping the cache.
impl DocController for DomainSettings {
    fn events(&self) -> &'static [Event] {
        &[Event::OnUpdate]
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            if ev != Event::OnUpdate {
                return Err(dbapi::unclaimed(DOMAIN_SETTINGS, ev));
            }
            let hooks = guard::hooks(ctx).await?;
            if hooks.dict("domains").is_some_and(|d| !d.is_empty()) {
                // STUB S-DOC-12: domain data from an app (`setup_domain`, `restrict_roles_and_modules`).
                return Err(ctx.not_implemented("Domain Settings with a domains hook"));
            }
            let domains: Vec<String> =
                st.doc
                    .children
                    .get("active_domains")
                    .map_or_else(Vec::new, |rows| {
                        rows.iter()
                            .map(|r| r.get("domain").map(crate::pyval::cstr).unwrap_or_default())
                            .collect()
                    });
            for domain in domains {
                dbapi::get_doc(ctx, "Domain", &domain).await?;
            }
            custom::clear_cache_for(ctx, None).await?;
            Ok(None)
        })
    }
}

/// `core/doctype/activity_log/activity_log.py`. Login and logout logs still go through [`crate::activity_log`].
impl DocController for ActivityLog {
    fn events(&self) -> &'static [Event] {
        &[Event::BeforeInsert, Event::Validate]
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::BeforeInsert => {
                    // `get_fullname(None)` uses the session user.
                    let user = Some(field(st, "user")).filter(|u| !u.is_empty());
                    let user = user.unwrap_or_else(|| ctx.user.clone());
                    let name = karat_auth::feed::get_fullname(ctx, &user).await?;
                    st.doc.set("full_name", Value::Str(html::strip_html(&name)));
                    st.doc.set("date", Value::Str(defaults::now_str(ctx)?));
                }
                Event::Validate => validate_activity(ctx, st).await?,
                _ => return Err(dbapi::unclaimed(ACTIVITY_LOG, ev)),
            }
            Ok(None)
        })
    }
}

async fn validate_activity(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let reference = (field(st, "reference_doctype"), field(st, "reference_name"));
    if !reference.0.is_empty() && !reference.1.is_empty() {
        if st.is_new() {
            st.doc.set("status", "Linked");
        }
        set_timeline_doc(ctx, st, &reference.0, &reference.1).await?;
    }
    if matches!(field(st, "operation").as_str(), "Login" | "Logout") {
        let ip = ctx.request_ip.clone().map_or(Value::Null, Value::Str);
        st.doc.set("ip_address", ip);
    }
    Ok(())
}

/// `core/utils.py:set_timeline_doc`: the document that the `timeline_field` of its reference document points to.
async fn set_timeline_doc(
    ctx: &mut Ctx,
    st: &mut DocState,
    doctype: &str,
    name: &str,
) -> FrappeResult<()> {
    let parent = dbapi::get_doc(ctx, doctype, name).await?;
    if !field(st, "timeline_doctype").is_empty() && !field(st, "timeline_name").is_empty() {
        return Ok(());
    }
    let meta = parent.meta();
    let Some(timeline_field) = meta.get_str("timeline_field").filter(|f| !f.is_empty()) else {
        return Ok(());
    };
    let target = meta
        .get_field(timeline_field)
        .and_then(|df| match df.fieldtype() {
            "Link" => df.options(),
            // `Meta.get_link_doctype` returns the `options` of the field it points to ("DocType"), not its value.
            "Dynamic Link" => meta.get_field(df.options()?)?.options(),
            _ => None,
        })
        .map(str::to_owned);
    let value = field(&parent, timeline_field);
    if let Some(target) = target.filter(|t| !t.is_empty() && !value.is_empty()) {
        st.doc.set("timeline_doctype", Value::Str(target));
        st.doc.set("timeline_name", Value::Str(value));
    }
    Ok(())
}

/// `website/doctype/utm_{source,medium,campaign}`: `slug` is tidied up before saving.
impl DocController for Utm {
    fn events(&self) -> &'static [Event] {
        &[Event::BeforeSave]
    }

    fn run<'a>(
        &'a self,
        _ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            if ev != Event::BeforeSave {
                return Err(dbapi::unclaimed("UTM", ev));
            }
            let slug = field(st, "slug");
            if !slug.is_empty() {
                st.doc.set("slug", Value::Str(urls::slug(&slug)));
            }
            Ok(None)
        })
    }
}
