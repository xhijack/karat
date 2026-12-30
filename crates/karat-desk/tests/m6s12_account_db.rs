//! Account emails made by the `user_admin` endpoints: sign-up, reset, and login link (FR-JOB-4, DEV-71,
//! DEV-96). The emails are only recorded by [`Recorder`]; there is no SMTP.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_x cargo test -p karat-desk --test m6s12_account_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::cache::CacheKind;
use karat_core::email::{EmailSender, SendMail};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeResult, RequestHead, SystemClock, Value};
use karat_doc::{DocState, lifecycle};
use karat_http::Registry;
use karat_http::response::{ResponseType, take_response_type};
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const OTHER_SITE: &str = "bukan-site-ini.example";
const NEW_USER: &str = "m6s12-akun@example.com";
const LIMITED: &str = "user_limited@example.com";
const SIGN_UP: &str = "frappe.core.doctype.user.user.sign_up";
const LIMIT: &str = "max_signups_allowed_per_hour";
const RESET_PASSWORD: &str = "frappe.core.doctype.user.user.reset_password";
/// Argument added by [`Recorder`]: the language of `Ctx` when the email was made.
const LANG: &str = "ctx.lang";
const LOGIN_LINK: &str = "frappe.www.login.send_login_link";

/// One email recorder and one throwaway User for the whole file.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static MAILS: Mutex<Vec<SendMail>> = Mutex::new(Vec::new());

struct Recorder;

impl EmailSender for Recorder {
    fn sendmail<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        mut mail: SendMail,
    ) -> BoxFuture<'a, FrappeResult<Option<String>>> {
        mail.args.insert(LANG.into(), ctx.lang.clone().into());
        MAILS.lock().unwrap().push(mail);
        Box::pin(async { Ok(Some("m6s12".into())) })
    }

    fn has_outgoing<'a>(&'a self, _: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<bool>> {
        Box::pin(async { Ok(true) })
    }
}

fn mails() -> Vec<SendMail> {
    std::mem::take(&mut *MAILS.lock().unwrap())
}

fn registry() -> Registry {
    let mut reg = Registry::new();
    karat_desk::register(&mut reg);
    reg
}

async fn new_ctx(user: &str, user_type: &str) -> Option<Ctx> {
    let Ok(dir) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return None;
    };
    let _ = karat_core::email::install(Arc::new(Recorder));
    let sites = karat_db::Sites::new(PathBuf::from(dir));
    let site = sites.get("karat.localhost").await.unwrap();
    let settings = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let head = RequestHead::for_test("POST", "/api/method/x", &[("host", "karat.localhost")]);
    let mut ctx = Ctx::new(site, head, Arc::new(SystemClock), settings);
    ctx.set_user(user, Some(user_type.into()));
    karat_jobs::testing::install(&mut ctx, &registry());
    Some(ctx)
}

async fn call(ctx: &mut Ctx, method: &str, form: Json) -> FrappeResult<Option<Json>> {
    let spec = registry().get(method).unwrap().clone();
    let args = spec.bind(form.as_object().unwrap()).unwrap();
    (spec.handler)(ctx, args).await
}

async fn exec(ctx: &mut Ctx, sql: &str, params: &[Value]) {
    karat_db::execute(&mut ctx.db, sql, params).await.unwrap();
}

async fn text(ctx: &mut Ctx, sql: &str, params: &[Value]) -> String {
    let rows = karat_db::sql(&mut ctx.db, sql, params).await.unwrap();
    let value = rows.first().and_then(|r| r.values().next());
    value.map(karat_doc::pyval::cstr).unwrap_or_default()
}

/// Commit, then run the jobs that this request queued.
async fn run_jobs(ctx: &mut Ctx) -> usize {
    ctx.db.commit_and_chain().await.unwrap();
    let ran = karat_jobs::testing::drain(ctx).await.unwrap();
    ctx.db.commit_and_chain().await.unwrap();
    ran
}

async fn set_single(ctx: &mut Ctx, doctype: &str, field: &str, value: &str) {
    let sql = "DELETE FROM `tabSingles` WHERE `doctype` = ? AND `field` = ?";
    exec(ctx, sql, &[doctype.into(), field.into()]).await;
    let sql = "INSERT INTO `tabSingles` (`doctype`, `field`, `value`) VALUES (?, ?, ?)";
    exec(ctx, sql, &[doctype.into(), field.into(), value.into()]).await;
}

fn system_setting(ctx: &mut Ctx, field: &str, value: &str) {
    let mut settings = (*ctx.system_settings).clone();
    settings.values.insert(field.into(), Some(value.into()));
    ctx.system_settings = Arc::new(settings);
}

async fn purge(ctx: &mut Ctx) {
    for sql in [
        "DELETE FROM `tabUser` WHERE `name` = ?",
        "DELETE FROM `tabHas Role` WHERE `parent` = ?",
        "DELETE FROM `tabNotification Settings` WHERE `name` = ?",
        "DELETE FROM `tabDocShare` WHERE `share_doctype` = 'User' AND `share_name` = ?",
        "DELETE FROM `__Auth` WHERE `doctype` = 'User' AND `name` = ?",
    ] {
        exec(ctx, sql, &[NEW_USER.into()]).await;
    }
    ctx.db.commit_and_chain().await.unwrap();
}

fn arg(mail: &SendMail, key: &str) -> String {
    mail.args[key].as_str().unwrap_or_default().to_owned()
}

/// The links in the reset, login, and welcome emails.
#[tokio::test]
async fn reset_login_and_welcome_links() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx("Guest", "Website User").await else {
        return;
    };
    purge(&mut ctx).await;
    mails();
    let site = karat_core::urls::get_site_url(&ctx, None);

    call(&mut ctx, RESET_PASSWORD, json!({"user": LIMITED}))
        .await
        .unwrap();
    assert_eq!(run_jobs(&mut ctx).await, 1);
    system_setting(&mut ctx, "login_with_email_link", "1");
    call(&mut ctx, LOGIN_LINK, json!({"email": LIMITED}))
        .await
        .unwrap();
    assert_eq!(run_jobs(&mut ctx).await, 1);

    let mut ctx = new_ctx("Administrator", "System User").await.unwrap();
    let doc = json!({"doctype": "User", "email": NEW_USER, "first_name": "M6S12", "send_welcome_email": 1});
    let mut st = DocState::from_dict(&mut ctx, doc.as_object().unwrap().clone())
        .await
        .unwrap();
    lifecycle::insert(&mut ctx, &mut st).await.unwrap();
    let url = karat_core::urls::get_url(&ctx, None);
    ctx.db.rollback_and_chain().await.unwrap();

    let sent = mails();
    let links: Vec<String> = sent.iter().map(|m| arg(m, "link")).collect();
    assert_eq!(links.len(), 3, "{links:?}");
    for (link, path) in links.iter().zip([
        "/update-password?key=",
        "/api/method/frappe.www.login.login_via_key?key=",
        "/update-password?key=",
    ]) {
        assert!(link.starts_with(&format!("{site}{path}")), "{link}");
    }
    assert_eq!(arg(&sent[2], "site_url"), url);
    assert_eq!(sent[0].recipients, [LIMITED]);
    // The key in the link is the key whose hash is stored.
    let key = links[0].rsplit('=').next().unwrap();
    let sql = "SELECT `reset_password_key` FROM `tabUser` WHERE `name` = ?";
    assert_eq!(
        text(&mut ctx, sql, &[LIMITED.into()]).await,
        karat_auth::session::hash_sid(key)
    );
    clear_reset_key(&mut ctx).await;
}

async fn clear_reset_key(ctx: &mut Ctx) {
    let sql = "UPDATE `tabUser` SET `reset_password_key` = NULL, `last_reset_password_key_generated_on` = NULL \
               WHERE `name` = ?";
    exec(ctx, sql, &[LIMITED.into()]).await;
    ctx.db.commit_and_chain().await.unwrap();
}

/// Emails made by a job use the language of the request. Password expired uses the default language: upstream sends
/// it before `set_lang`.
#[tokio::test]
async fn email_language_from_job() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx("Guest", "Website User").await else {
        return;
    };
    mails();
    system_setting(&mut ctx, "login_with_email_link", "1");
    ctx.lang = "id".into();
    call(&mut ctx, RESET_PASSWORD, json!({"user": LIMITED}))
        .await
        .unwrap();
    call(&mut ctx, LOGIN_LINK, json!({"email": LIMITED}))
        .await
        .unwrap();
    karat_auth::login::enqueue_password_reset(&mut ctx, LIMITED, true)
        .await
        .unwrap();
    assert_eq!(run_jobs(&mut ctx).await, 3);
    let mut langs: Vec<_> = mails()
        .iter()
        .map(|m| (m.subject.contains("Login To"), arg(m, LANG)))
        .collect();
    clear_reset_key(&mut ctx).await;
    langs.sort();
    let langs: Vec<_> = langs
        .iter()
        .map(|(login, lang)| (*login, lang.as_str()))
        .collect();
    assert_eq!(langs, [(false, "en"), (false, "id"), (true, "id")]);
}

/// The redirect target after login is stored as an address on this site.
#[tokio::test]
async fn target_after_login_on_site_address() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx("Guest", "Website User").await else {
        return;
    };
    purge(&mut ctx).await;
    mails();
    let site = karat_core::urls::get_site_url(&ctx, None);
    let on_site = |url: &str| url == site || url.starts_with(&format!("{site}/"));
    let cache = ctx.site.cache.clone();
    system_setting(&mut ctx, LIMIT, "1000000");
    system_setting(&mut ctx, "login_with_email_link", "1");
    for target in ["/app/todo".to_owned(), format!("https://{OTHER_SITE}/x")] {
        let form = json!({"email": LIMITED, "redirect_to": target});
        call(&mut ctx, LOGIN_LINK, form).await.unwrap();
        assert_eq!(run_jobs(&mut ctx).await, 1);
        let link = arg(&mails()[0], "link");
        let key = link.rsplit('=').next().unwrap();
        let key = format!("one_time_login_redirect:{key}");
        let saved = cache.get::<String>(&key).await.unwrap().unwrap();
        assert!(on_site(&saved), "{target}: {saved}");

        set_single(&mut ctx, "Website Settings", "disable_signup", "0").await;
        let form = json!({"email": NEW_USER, "full_name": "M6S12", "redirect_to": target});
        let res = call(&mut ctx, SIGN_UP, form).await.unwrap();
        assert_eq!(res.unwrap()[0], 1);
        ctx.db.rollback_and_chain().await.unwrap();
        mails();
        let hash = "redirect_after_login";
        let saved = cache.hget::<String>(hash, NEW_USER).await.unwrap().unwrap();
        cache.hdel(hash, &[NEW_USER]).await.unwrap();
        assert!(on_site(&saved), "{target}: {saved}");
    }
    ctx.site.epochs.bump(CacheKind::Singles);
}

/// Automation on Email Queue that Karat does not run yet (S-DOC-08) is rejected before the job.
#[tokio::test]
async fn email_queue_guard_before_job() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx("Guest", "Website User").await else {
        return;
    };
    mails();
    for sql in [
        "INSERT INTO `tabEmail Account` (`name`, `default_outgoing`, `awaiting_password`) VALUES ('m6s12-pagar', 1, 0)",
        "INSERT INTO `tabNotification` (`name`, `document_type`, `event`, `enabled`) \
         VALUES ('m6s12-pagar', 'Email Queue', 'New', 1)",
    ] {
        exec(&mut ctx, sql, &[]).await;
    }
    ctx.db.commit_and_chain().await.unwrap();
    ctx.site.epochs.bump(CacheKind::Meta);
    system_setting(&mut ctx, "login_with_email_link", "1");
    let mut results = Vec::new();
    for (method, param) in [(RESET_PASSWORD, "user"), (LOGIN_LINK, "email")] {
        for user in [LIMITED, "m6s12-tidak-ada@example.com"] {
            let mut err = call(&mut ctx, method, json!({param: user}))
                .await
                .unwrap_err();
            // Random in every error (`msgprint`: `__frappe_exc_id`).
            assert!(err.exc_id.take().is_some());
            err.pending_message.as_mut().unwrap().exc_id = None;
            results.push(err);
        }
    }
    let ran = run_jobs(&mut ctx).await;
    for table in ["Email Account", "Notification"] {
        let sql = format!("DELETE FROM `tab{table}` WHERE `name` = 'm6s12-pagar'");
        exec(&mut ctx, &sql, &[]).await;
    }
    ctx.db.commit_and_chain().await.unwrap();
    ctx.site.epochs.bump(CacheKind::Meta);
    assert_eq!(ran, 0);
    assert_eq!(results[0].exc, ExcType::NotImplementedError);
    for result in &results {
        assert_eq!(result, &results[0]);
    }
}

/// `sign_up`: the limit on sign-ups per hour (DEV-96), its email, and the target after login.
#[tokio::test]
async fn sign_up_limit_and_email() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx("Guest", "Website User").await else {
        return;
    };
    purge(&mut ctx).await;
    mails();
    set_single(&mut ctx, "Website Settings", "disable_signup", "0").await;
    let form = json!({"email": NEW_USER, "full_name": "A <b>B</b>", "redirect_to": "/tujuan"});
    let exists = "SELECT COUNT(*) FROM `tabUser` WHERE `name` = ?";

    // Exactly at the limit.
    let sql = "UPDATE `tabUser` SET `creation` = ? WHERE `name` = ?";
    let now = Value::Datetime(ctx.now().unwrap());
    exec(&mut ctx, sql, &[now, LIMITED.into()]).await;
    let created = karat_doc::user::validate::created_past_hour(&mut ctx)
        .await
        .unwrap();
    system_setting(&mut ctx, LIMIT, &created.to_string());
    let res = call(&mut ctx, SIGN_UP, form.clone()).await.unwrap();
    assert_eq!(res, None);
    let Some(ResponseType::Page(page)) = take_response_type(&mut ctx) else {
        panic!("not a page")
    };
    assert_eq!(page.http_status_code, Some(429));
    assert_eq!(text(&mut ctx, exists, &[NEW_USER.into()]).await, "0");
    assert!(mails().is_empty());

    // One below the limit.
    system_setting(&mut ctx, LIMIT, &(created + 1).to_string());
    let res = call(&mut ctx, SIGN_UP, form.clone()).await.unwrap();
    assert_eq!(
        res,
        Some(json!([1, "Please check your email for verification"]))
    );
    let sent = mails();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].recipients, [NEW_USER]);
    let args = Json::Object(sent[0].args.clone()).to_string();
    let site = karat_core::urls::get_site_url(&ctx, None);
    for key in ["link", "site_url", "login_url"] {
        assert!(arg(&sent[0], key).starts_with(&site), "{key}: {args}");
    }
    let cache = ctx.site.cache.clone();
    let target = cache
        .hget::<String>("redirect_after_login", NEW_USER)
        .await
        .unwrap();
    cache
        .hdel("redirect_after_login", &[NEW_USER])
        .await
        .unwrap();
    assert_eq!(target, Some(format!("{site}/tujuan")));
    let sql = "SELECT `first_name` FROM `tabUser` WHERE `name` = ?";
    let first_name = text(&mut ctx, sql, &[NEW_USER.into()]).await;
    assert_eq!(first_name, "A &lt;b&gt;B&lt;/b&gt;");

    // An address that is already registered.
    let res = call(&mut ctx, SIGN_UP, form.clone()).await.unwrap();
    assert_eq!(res, Some(json!([0, "Already Registered"])));
    let sql = "UPDATE `tabUser` SET `enabled` = 0 WHERE `name` = ?";
    exec(&mut ctx, sql, &[NEW_USER.into()]).await;
    let res = call(&mut ctx, SIGN_UP, form).await.unwrap();
    assert_eq!(res, Some(json!([0, "Registered but disabled"])));
    assert!(mails().is_empty());
    ctx.db.rollback_and_chain().await.unwrap();
    ctx.site.epochs.bump(CacheKind::Singles);
}

/// `send_login_link` queues one job per request (DEV-71); the email only goes to an enabled User.
/// `login_via_key` rejects an unknown key.
#[tokio::test]
async fn login_link_single_job() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx("Guest", "Website User").await else {
        return;
    };
    mails();
    let form = |email: &str| json!({"email": email, "redirect_to": "/tujuan"});
    // Feature off: no job.
    system_setting(&mut ctx, "login_with_email_link", "0");
    let res = call(&mut ctx, LOGIN_LINK, form(LIMITED)).await;
    assert_eq!(res, Ok(None));
    assert_eq!(run_jobs(&mut ctx).await, 0);

    system_setting(&mut ctx, "login_with_email_link", "1");
    let upper = LIMITED.to_uppercase();
    let padded = format!("{LIMITED} ");
    for (email, sent) in [
        ("m6s12-tidak-ada@example.com", 0),
        ("user_disabled@example.com", 0),
        (LIMITED, 1),
        (upper.as_str(), 1),
        (padded.as_str(), 1),
    ] {
        let res = call(&mut ctx, LOGIN_LINK, form(email)).await;
        assert_eq!(res, Ok(None), "{email}");
        assert!(ctx.message_log.is_empty(), "{email}");
        assert_eq!(run_jobs(&mut ctx).await, 1, "{email}");
        let mails = mails();
        assert_eq!(mails.len(), sent, "{email}");
        for mail in &mails {
            assert_eq!(mail.recipients, [LIMITED]);
        }
    }

    let method = "frappe.www.login.login_via_key";
    let res = call(&mut ctx, method, json!({"key": "tidak-dikenal"})).await;
    assert_eq!(res, Ok(None));
    let Some(ResponseType::Page(page)) = take_response_type(&mut ctx) else {
        panic!("not a page")
    };
    assert_eq!(page.http_status_code, Some(403));
}
