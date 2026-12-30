//! The writer of defaults and its cache: a default read in the request that stores it (K-M6-88) or in another request
//! before the commit (M5-D11 a, K-M6-95) leaves no old value in the cache. Needs `KARAT_TEST_SITES`.

#![allow(clippy::unwrap_used)]

use karat_core::{Ctx, RequestHead, SystemClock, Value};
use karat_doc::defaults::{self, ClearDefault, as_text, get_default};
use karat_doc::system_settings::set_default;
use std::path::PathBuf;
use std::sync::Arc;

const KEY: &str = "m6s12_uji_default";
const PARENT: &str = "__default";
const BOOT_USER: &str = "m6s12-uji@example.com";

/// Both tests write the same key.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn ctx() -> Option<Ctx> {
    let sites = karat_db::Sites::new(PathBuf::from(std::env::var("KARAT_TEST_SITES").ok()?));
    let site = sites.get("karat.localhost").await.unwrap();
    let settings = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let head = RequestHead::for_test("POST", "/api/method/x", &[]);
    let mut ctx = Ctx::new(site, head, Arc::new(SystemClock), settings);
    ctx.set_user("Administrator", Some("System User".into()));
    karat_jobs::testing::install(&mut ctx, &karat_http::Registry::new());
    Some(ctx)
}

async fn read(ctx: &mut Ctx) -> Option<String> {
    as_text(get_default(ctx, KEY).await.unwrap().as_ref())
}

/// Store `value`, read it in the same request, commit, then read it in the next request.
async fn saved(value: Value) -> Option<[Option<String>; 2]> {
    let mut writer = ctx().await?;
    set_default(&mut writer, KEY, &value).await.unwrap();
    let same = read(&mut writer).await;
    writer.db.commit_and_chain().await.unwrap();
    let mut reader = ctx().await?;
    Some([same, read(&mut reader).await])
}

#[tokio::test]
async fn new_value_takes_effect_after_commit() {
    let _serial = SERIAL.lock().await;
    for value in ["1", "2"] {
        let Some(seen) = saved(Value::from(value)).await else {
            return;
        };
        let expected = Some(value.to_owned());
        assert_eq!(seen, [expected.clone(), expected], "saved {value}");
    }
    assert_eq!(saved(Value::Null).await, Some([None, None]), "deleted");
}

#[derive(Debug, Clone, Copy)]
enum Writer {
    SystemSettings,
    Set,
    SetNull,
    Add,
    Clear,
}

impl Writer {
    /// The value after the commit; before it "lama".
    async fn write(self, ctx: &mut Ctx) -> Option<&'static str> {
        let new = Value::from("baru");
        match self {
            Self::SystemSettings => set_default(ctx, KEY, &new).await.unwrap(),
            Self::Set => defaults::set_default(ctx, KEY, &new, PARENT, None)
                .await
                .unwrap(),
            Self::SetNull => {
                let null = Value::Null;
                defaults::set_default(ctx, KEY, &null, PARENT, None)
                    .await
                    .unwrap();
                return None;
            }
            Self::Add => defaults::add_default(ctx, KEY, &new, PARENT, None)
                .await
                .unwrap(),
            Self::Clear => {
                let filter = ClearDefault {
                    key: Some(KEY),
                    parent: Some(PARENT),
                    ..ClearDefault::default()
                };
                defaults::clear_default(ctx, filter).await.unwrap();
                return None;
            }
        }
        Some("baru")
    }
}

/// Another request that fills the cache between the write and the end of the writer's transaction.
#[tokio::test]
async fn cache_filled_before_commit_is_dropped() {
    let _serial = SERIAL.lock().await;
    let Some(mut other) = ctx().await else {
        return;
    };
    let cached = |ctx: &Ctx| {
        let cache = ctx.site.cache.clone();
        async move { cache.exists("defaults::__default").await.unwrap() }
    };
    let mut stale = Vec::new();
    for writer in [
        Writer::SystemSettings,
        Writer::Set,
        Writer::SetNull,
        Writer::Add,
        Writer::Clear,
    ] {
        // `add_default` does not delete old rows, so it starts without rows.
        let old = (!matches!(writer, Writer::Add)).then_some("lama");
        for commit in [false, true] {
            // Leftovers of the previous writer are not measured: `set_default` on a row that does not exist does not
            // drop the cache.
            let cache = other.site.cache.clone();
            cache.delete(&["defaults::__default"]).await.unwrap();
            assert_eq!(
                saved(old.map_or(Value::Null, Value::from)).await.unwrap()[1].as_deref(),
                old
            );
            let mut ctx = ctx().await.unwrap();
            let new = writer.write(&mut ctx).await;
            assert_eq!(read(&mut other).await.as_deref(), old, "{writer:?}");
            assert!(cached(&other).await, "{writer:?}: cache not filled");
            // Boot built by another request before this transaction finishes holds the old default.
            cache.hset("bootinfo", BOOT_USER, "lama").await.unwrap();
            if commit {
                ctx.db.commit_and_chain().await.unwrap();
            } else {
                ctx.db.rollback_and_chain().await.unwrap();
            }
            karat_jobs::testing::drain(&mut ctx).await.unwrap();
            let boot: Option<String> = cache.hget("bootinfo", BOOT_USER).await.unwrap();
            let dropped = !cached(&other).await && boot.is_none();
            let expected = if commit { new } else { old };
            if !dropped || read(&mut other).await.as_deref() != expected {
                stale.push((writer, commit));
            }
        }
    }
    saved(Value::Null).await.unwrap();
    assert!(
        stale.is_empty(),
        "old value left behind (writer, commit): {stale:?}"
    );
}
