//! Address, Contact, and small settings (K-M6-115): User invitations, primary links that are removed, and the Role
//! Profile job. Everything is rolled back, except the Custom Field DDL and the automation configuration, which the
//! test cleans up itself.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_x cargo test -p karat-desk --test m6s36_masters_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::email::{EmailSender, SendMail};
use karat_core::{
    AppFiles, BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, RequestHead, SystemClock, Value,
};
use karat_doc::masters::{dbapi, profiles};
use karat_doc::{DocState, controller, lifecycle, pyval};
use karat_http::{Registry, ServerPaths};
use serde_json::{Map, Value as Json, json};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

const ADMIN: &str = "Administrator";
/// A System User with the role KT User.
const LIMITED: &str = "user_limited@example.com";
const WEBSITE: &str = "user_website@example.com";
const MARK: &str = "S36 Uji";

/// The email recorder and the automation configuration are used in turns.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static MAILS: Mutex<Vec<SendMail>> = Mutex::new(Vec::new());

struct Recorder;

impl EmailSender for Recorder {
    fn sendmail<'a>(
        &'a self,
        _: &'a mut Ctx,
        mail: SendMail,
    ) -> BoxFuture<'a, FrappeResult<Option<String>>> {
        MAILS.lock().unwrap().push(mail);
        Box::pin(async { Ok(Some("m6s36".into())) })
    }

    fn has_outgoing<'a>(&'a self, _: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<bool>> {
        Box::pin(async { Ok(true) })
    }
}

/// Methods and controllers of both crates, the same as `karat serve`.
fn registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut controllers = controller::ControllerRegistry::builtin();
        karat_desk::register_controllers(&mut controllers);
        let _ = controller::install(controllers);
        let mut reg = Registry::new();
        karat_doc::masters::register_http(&mut reg);
        karat_desk::register(&mut reg);
        reg
    })
}

async fn request(user: &str, method: &str, path: &str) -> Option<Ctx> {
    let Ok(dir) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return None;
    };
    let dir = PathBuf::from(dir);
    let registry = registry();
    let _ = karat_core::email::install(Arc::new(Recorder));
    let sites = karat_db::Sites::new(dir.clone());
    let site = sites.get("karat.localhost").await.unwrap();
    let settings = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let head = RequestHead::for_test(method, path, &[]);
    let mut ctx = Ctx::new(site, head, Arc::new(SystemClock), settings);
    login(&mut ctx, user);
    let var = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../var");
    ctx.ext.insert(Arc::new(ServerPaths {
        apps: AppFiles::new(var.join("apps")),
        assets: var.join("assets").into(),
        sites: dir,
    }));
    karat_jobs::testing::install(&mut ctx, registry);
    Some(ctx)
}

async fn new_ctx(user: &str) -> Option<Ctx> {
    request(user, "POST", "/api/method/x").await
}

fn login(ctx: &mut Ctx, user: &str) {
    let user_type = if user == WEBSITE {
        "Website User"
    } else {
        "System User"
    };
    ctx.set_user(user, Some(user_type.into()));
}

async fn call(ctx: &mut Ctx, method: &str, form: Json) -> FrappeResult<Option<Json>> {
    let spec = registry().get(method).unwrap().clone();
    let args = spec.bind(form.as_object().unwrap()).unwrap();
    (spec.handler)(ctx, args).await
}

async fn exec(ctx: &mut Ctx, sql: &str, params: &[Value]) {
    karat_db::execute(&mut ctx.db, sql, params).await.unwrap();
}

async fn insert_as(ctx: &mut Ctx, user: &str, doc: Json) -> DocState {
    login(ctx, user);
    let mut st = DocState::from_dict(ctx, doc.as_object().unwrap().clone())
        .await
        .unwrap();
    lifecycle::insert(ctx, &mut st).await.unwrap();
    st
}

fn name_of(st: &DocState) -> String {
    pyval::cstr(st.doc.get("name").unwrap())
}

async fn insert_name(ctx: &mut Ctx, user: &str, doc: Json) -> String {
    name_of(&insert_as(ctx, user, doc).await)
}

fn address(title: &str, links: Json) -> Json {
    json!({
        "doctype": "Address", "address_title": title, "address_type": "Office", "address_line1": "Jalan 1",
        "city": "Bandung", "country": "Indonesia", "links": links,
    })
}

fn contact(first_name: &str, links: Json) -> Json {
    json!({ "doctype": "Contact", "first_name": first_name, "links": links })
}

/// Error of a Document Naming Settings method with the input `values`.
async fn naming_error(ctx: &mut Ctx, method: &str, values: &[(&str, &str)]) -> FrappeError {
    let mut st = DocState::new_doc(ctx, "Document Naming Settings")
        .await
        .unwrap();
    for (field, value) in values {
        st.doc.set(*field, Value::from(*value));
    }
    let naming = controller::controller_of(&st.metas.parent).unwrap();
    let (_, run) = naming.methods().iter().find(|(m, _)| *m == method).unwrap();
    run(ctx, &mut st, Map::new()).await.unwrap_err()
}

/// DEV-112: a series that belongs to another DocType is rejected with the same message, with or without a trailing
/// `#`.
#[tokio::test]
async fn series_of_other_doctype_is_rejected() {
    let Some(mut ctx) = new_ctx(ADMIN).await else {
        return;
    };
    let sql = "INSERT INTO `tabCustom Field` (`name`, `dt`, `fieldname`, `fieldtype`) \
               VALUES ('s36-seri', ?, 'naming_series', 'Select')";
    exec(&mut ctx, sql, &[HOLDER.into()]).await;
    for series in ["KT-SER-.YYYY.-", "KT-.####"] {
        let values = [
            ("transaction_type", HOLDER),
            ("naming_series_options", series),
        ];
        let err = naming_error(&mut ctx, "update_series", &values).await;
        assert_eq!(err.exc, ExcType::ValidationError);
        assert_eq!(
            err.message,
            format!("Series {series} already used in KT Series")
        );
    }
    ctx.db.rollback_and_chain().await.unwrap();
}

/// The Address name and its display label use the site's Translation; the series on a collision uses the original
/// type.
#[tokio::test]
async fn address_uses_site_translation() {
    let Some(mut ctx) = new_ctx(ADMIN).await else {
        return;
    };
    for (source_text, translated_text) in [("Office", "Kantor"), ("Phone", "Telepon")] {
        let doc = json!({
            "doctype": "Translation", "language": "id", "source_text": source_text,
            "translated_text": translated_text,
        });
        insert_as(&mut ctx, ADMIN, doc).await;
    }
    let template =
        json!({ "doctype": "Address Template", "country": "Indonesia", "is_default": 1 });
    let sql = "DELETE FROM `tabAddress Template`";
    exec(&mut ctx, sql, &[]).await;
    insert_as(&mut ctx, ADMIN, template).await;

    const DISPLAY: &str = "frappe.contacts.doctype.address.address.get_address_display";
    for (lang, names, label) in [
        (
            "id",
            [format!("{MARK}-Kantor"), format!("{MARK}-Office-1")],
            "Telepon: 022",
        ),
        (
            "de",
            [format!("{MARK} de-Office"), format!("{MARK} de-Office-1")],
            "Phone: 022",
        ),
    ] {
        ctx.lang = lang.into();
        let title = names[1].strip_suffix("-Office-1").unwrap().to_owned();
        for name in names {
            let mut doc = address(&title, json!([]));
            doc["phone"] = json!("022");
            assert_eq!(insert_name(&mut ctx, ADMIN, doc).await, name, "{lang}");
            let form = json!({ "address_dict": name });
            let html = call(&mut ctx, DISPLAY, form).await.unwrap().unwrap();
            let html = html.as_str().unwrap();
            assert!(html.contains(label), "{lang}: {html}");
        }
    }
    ctx.db.rollback_and_chain().await.unwrap();
}

/// `invite_user`: a new Website User with a welcome email, and a message when the contact has no email.
#[tokio::test]
async fn invited_contact_becomes_user() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(ADMIN).await else {
        return;
    };
    const INVITE: &str = "frappe.contacts.doctype.contact.contact.invite_user";
    const EMAIL: &str = "s36-undangan@example.com";
    let empty = insert_name(&mut ctx, ADMIN, contact("S36 Kosong", json!([]))).await;
    let err = call(&mut ctx, INVITE, json!({ "contact": empty })).await;
    let err = err.unwrap_err();
    assert_eq!(err.exc, ExcType::ValidationError);
    assert_eq!(err.message, "Please set Email Address");

    let mut doc = contact("S36 Tamu", json!([]));
    doc["last_name"] = json!("Baru");
    doc["email_ids"] = json!([{ "email_id": EMAIL, "is_primary": 1 }]);
    let invited = insert_name(&mut ctx, ADMIN, doc).await;
    MAILS.lock().unwrap().clear();
    let user = call(&mut ctx, INVITE, json!({ "contact": invited })).await;
    assert_eq!(user.unwrap(), Some(json!(EMAIL)));
    let columns = ["first_name", "last_name", "user_type"];
    let row = dbapi::get_tuple(&mut ctx, "User", &json!(EMAIL), &columns).await;
    let row: Vec<String> = row.unwrap().unwrap().iter().map(pyval::cstr).collect();
    assert_eq!(row, ["S36 Tamu", "Baru", "Website User"]);
    let mails = std::mem::take(&mut *MAILS.lock().unwrap());
    let recipients: Vec<&String> = mails.iter().flat_map(|m| &m.recipients).collect();
    assert_eq!(recipients, [EMAIL]);
    ctx.db.rollback_and_chain().await.unwrap();
}

/// The cache header of `get_notification_types` is only in an answer that succeeds.
#[tokio::test]
async fn cache_header_only_for_successful_replies() {
    const TYPES: &str =
        "frappe.desk.doctype.notification_type.notification_type.get_notification_types";
    let path = format!("/api/method/{TYPES}");
    for (user, allowed) in [(LIMITED, true), (WEBSITE, false)] {
        let Some(mut ctx) = request(user, "GET", &path).await else {
            return;
        };
        let reply = call(&mut ctx, TYPES, json!({})).await;
        assert_eq!(reply.is_ok(), allowed, "{user}");
        let cached = ctx.response_headers.contains_key("cache-control");
        assert_eq!(cached, allowed, "{user}");
    }
}

/// A boot that another user stores before the transaction ends is dropped again afterwards.
#[tokio::test]
async fn boot_dropped_again_after_transaction() {
    let Some(mut ctx) = new_ctx(ADMIN).await else {
        return;
    };
    let perm = json!({ "doctype": "Custom DocPerm", "role": "KT User", "read": 1 });
    let mut website = dbapi::get_doc(&mut ctx, "Website Settings", "Website Settings")
        .await
        .unwrap();
    for case in ["Website Settings", "Custom DocPerm"] {
        if case == "Website Settings" {
            lifecycle::save(&mut ctx, &mut website).await.unwrap();
        } else {
            insert_as(&mut ctx, ADMIN, perm.clone()).await;
        }
        let cache = ctx.site.cache.clone();
        cache.hset("bootinfo", MARK, "lama").await.unwrap();
        ctx.db.rollback_and_chain().await.unwrap();
        karat_jobs::testing::drain(&mut ctx).await.unwrap();
        let left: Option<String> = cache.hget("bootinfo", MARK).await.unwrap();
        assert_eq!(left, None, "{case}");
    }
}

const HOLDER: &str = "KT V4 Misc";

async fn drop_fields() {
    let mut ctx = new_ctx(ADMIN).await.unwrap();
    let sql = "DELETE FROM `tabCustom Field` WHERE `dt` = ? AND `fieldname` LIKE 's36_%'";
    exec(&mut ctx, sql, &[HOLDER.into()]).await;
    let sql = "ALTER TABLE `tabKT V4 Misc` DROP COLUMN IF EXISTS `s36_primary_address`, \
               DROP COLUMN IF EXISTS `s36_city`, DROP COLUMN IF EXISTS `s36_other`";
    exec(&mut ctx, sql, &[]).await;
    karat_doc::custom::clear_cache_for(&mut ctx, Some(HOLDER))
        .await
        .unwrap();
    ctx.db.commit_and_chain().await.unwrap();
    karat_jobs::testing::drain(&mut ctx).await.unwrap();
}

/// `clear_stale_primary_link`: removing a link also empties the primary field of the linked document and its copies
/// (`fetch_from`), only when that field points to the removed address and the user may write the document.
#[tokio::test]
async fn removed_link_clears_primary_field() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(ADMIN).await else {
        return;
    };
    drop_fields().await;
    for (fieldname, fieldtype, options, fetch_from) in [
        ("s36_primary_address", "Link", "Address", ""),
        ("s36_other", "Link", "Address", ""),
        ("s36_city", "Data", "", "s36_primary_address.city"),
    ] {
        let doc = json!({
            "doctype": "Custom Field", "dt": HOLDER, "fieldname": fieldname, "label": fieldname,
            "fieldtype": fieldtype, "options": options, "fetch_from": fetch_from,
        });
        insert_as(&mut ctx, ADMIN, doc).await;
    }
    ctx.db.commit_and_chain().await.unwrap();

    const REMOVE: &str = "frappe.contacts.address_and_contact.remove_link";
    const FIELDS: [&str; 3] = ["s36_primary_address", "s36_other", "s36_city"];
    let mut ctx = new_ctx(ADMIN).await.unwrap();
    let mut seen = Vec::new();
    for points_here in [true, false] {
        let doc = json!({ "doctype": HOLDER, "title": MARK });
        let holder = insert_name(&mut ctx, ADMIN, doc).await;
        let links = json!([{ "link_doctype": HOLDER, "link_name": holder }]);
        let released = insert_name(&mut ctx, ADMIN, address("S36 Lepas", links)).await;
        let other = insert_name(&mut ctx, ADMIN, address("S36 Lain", json!([]))).await;
        let primary = if points_here { &released } else { &other };
        let sql = "UPDATE `tabKT V4 Misc` SET `s36_primary_address` = ?, `s36_other` = ?, `s36_city` = 'Bandung' \
                   WHERE `name` = ?";
        let params = [primary, &released, &holder].map(|v| Value::from(v.as_str()));
        exec(&mut ctx, sql, &params).await;
        let form = json!({
            "doctype": "Address", "name": released, "link_doctype": HOLDER, "link_name": holder,
        });
        call(&mut ctx, REMOVE, form).await.unwrap();
        let row = dbapi::get_tuple(&mut ctx, HOLDER, &json!(holder), &FIELDS).await;
        let row: Vec<String> = row.unwrap().unwrap().iter().map(pyval::cstr).collect();
        let want = if points_here {
            [String::new(), released, String::new()]
        } else {
            [other, released, "Bandung".to_owned()]
        };
        seen.push((row, want));
    }
    ctx.db.rollback_and_chain().await.unwrap();
    drop(ctx);
    drop_fields().await;
    for (row, want) in seen {
        assert_eq!(row, want);
    }
}

const PROFILE: &str = "S36 Uji Profil";
const HOOK: &str = "s36-uji-profil";

/// An enabled Webhook on User, so that saving a User is answered with D-4. Committed, and the next request uses a
/// new `Ctx`.
async fn user_webhook(on: bool) {
    let mut ctx = new_ctx(ADMIN).await.unwrap();
    let sql = "DELETE FROM `tabWebhook` WHERE `name` = ?";
    exec(&mut ctx, sql, &[HOOK.into()]).await;
    if on {
        let sql = "INSERT INTO `tabWebhook` (`name`, `enabled`, `webhook_doctype`, `webhook_docevent`, `request_url`) \
                   VALUES (?, 1, 'User', 'on_update', 'http://127.0.0.1:9/s36')";
        exec(&mut ctx, sql, &[HOOK.into()]).await;
    }
    ctx.db.commit_and_chain().await.unwrap();
}

async fn purge_profile() {
    let mut ctx = new_ctx(ADMIN).await.unwrap();
    for sql in [
        "DELETE FROM `tabUser Role Profile` WHERE `role_profile` = ?",
        "DELETE FROM `tabHas Role` WHERE `parent` = ? AND `parenttype` = 'Role Profile'",
        "DELETE FROM `tabRole Profile` WHERE `name` = ?",
        "DELETE FROM `tabComment` WHERE `reference_name` = ? AND `reference_doctype` = 'Role Profile'",
    ] {
        exec(&mut ctx, sql, &[PROFILE.into()]).await;
    }
    ctx.db.commit_and_chain().await.unwrap();
}

async fn save_profile(ctx: &mut Ctx) -> FrappeResult<()> {
    let mut st = dbapi::get_doc(ctx, profiles::ROLE_PROFILE, PROFILE).await?;
    lifecycle::save(ctx, &mut st).await
}

/// A User branch that is not ported yet is rejected when the Role Profile is saved; one that only appears
/// afterwards is recorded by the job as a Comment and still makes the job fail.
#[tokio::test]
async fn role_profile_rejects_unported_user_branches() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(ADMIN).await else {
        return;
    };
    user_webhook(false).await;
    purge_profile().await;
    let doc = json!({ "doctype": "Role Profile", "role_profile": PROFILE, "roles": [{ "role": "KT User" }] });
    insert_as(&mut ctx, ADMIN, doc).await;
    ctx.db.commit_and_chain().await.unwrap();
    karat_jobs::testing::drain(&mut ctx).await.unwrap();
    // The job of a new profile releases its lock.
    let name = Value::from(PROFILE);
    let mut ctx = new_ctx(ADMIN).await.unwrap();
    let job = profiles::execute_update(&mut ctx, profiles::ROLE_PROFILE, &name).await;
    job.unwrap();

    user_webhook(true).await;
    // Without users of the profile, no User is saved again.
    let mut ctx = new_ctx(ADMIN).await.unwrap();
    let unused = save_profile(&mut ctx).await.map_err(|e| e.exc);
    ctx.db.rollback_and_chain().await.unwrap();
    karat_jobs::testing::drain(&mut ctx).await.unwrap();

    let sql = "INSERT INTO `tabUser Role Profile` (`name`, `parent`, `parenttype`, `parentfield`, `role_profile`) \
               VALUES ('s36-uji-profil', ?, 'User', 'role_profiles', ?)";
    exec(&mut ctx, sql, &[LIMITED.into(), PROFILE.into()]).await;
    ctx.db.commit_and_chain().await.unwrap();
    let mut ctx = new_ctx(ADMIN).await.unwrap();
    let used = save_profile(&mut ctx).await.map_err(|e| e.exc);
    ctx.db.rollback_and_chain().await.unwrap();

    let mut ctx = new_ctx(ADMIN).await.unwrap();
    let job = profiles::execute_update(&mut ctx, profiles::ROLE_PROFILE, &name).await;
    let job = job.map_err(|e| e.exc);
    ctx.db.rollback_and_chain().await.unwrap();
    let filters = json!({ "reference_doctype": "Role Profile", "reference_name": PROFILE });
    let comments = dbapi::pluck(&mut ctx, "Comment", filters, "content").await;

    user_webhook(false).await;
    purge_profile().await;
    assert_eq!(unused, Ok(()));
    assert_eq!(used, Err(ExcType::NotImplementedError));
    assert_eq!(job, Err(ExcType::NotImplementedError));
    let comments = comments.unwrap();
    assert!(
        comments.iter().any(|c| c.contains("Action Failed")),
        "{comments:?}"
    );
}
