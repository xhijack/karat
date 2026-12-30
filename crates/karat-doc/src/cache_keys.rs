//! Deletion of site Redis cache keys by controllers, repeated after the transaction (M5-D11 a, K-M6-112 d).
//!
//! Upstream calls `frappe.cache.delete_key`/`delete_value`/`hdel` in the middle of the transaction. Another reader
//! that fills the cache between that deletion and the commit stores the old state, and the keys here have no short
//! TTL that would remove it. Therefore every deletion is repeated after the commit and after a rollback.

use karat_core::after_commit::{AfterCommit, AfterRollback, Invalidate};
use karat_core::{Ctx, FrappeError, FrappeResult};

/// `frappe.cache.delete_key(k)`/`delete_value(keys)`: now, after the commit, and after a rollback. If Redis is not
/// reachable, the error is passed on.
pub async fn delete(ctx: &mut Ctx, keys: &[&str]) -> FrappeResult<()> {
    ctx.site
        .cache
        .delete(keys)
        .await
        .map_err(FrappeError::from)?;
    repeat(ctx, keys);
    Ok(())
}

/// `frappe.cache.hdel(hash, field)`. The repeat drops the whole hash: it holds only cache, and its readers fill it
/// again.
pub async fn hdel(ctx: &mut Ctx, hash: &str, field: &str) -> FrappeResult<()> {
    ctx.site
        .cache
        .hdel(hash, &[field])
        .await
        .map_err(FrappeError::from)?;
    repeat(ctx, &[hash]);
    Ok(())
}

/// Only the repeat, for callers that have already dropped the key themselves.
pub fn repeat(ctx: &mut Ctx, keys: &[&str]) {
    let inv = Invalidate::Keys(keys.iter().map(|k| (*k).to_owned()).collect());
    ctx.db.after_commit(AfterCommit::Invalidate(inv.clone()));
    ctx.db.after_rollback(AfterRollback::Invalidate(inv));
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use karat_core::{RequestHead, SingleDoc, Site, SiteConfig, SystemClock};
    use serde_json::{Value as Json, json};
    use std::path::Path;
    use std::sync::Arc;

    fn ctx() -> Ctx {
        // The lazy pool never connects: commit and rollback without an open transaction do not touch the DB.
        let opts = sqlx::mysql::MySqlConnectOptions::new()
            .host("127.0.0.1")
            .port(1);
        let pool = sqlx::mysql::MySqlPoolOptions::new().connect_lazy_with(opts);
        let site = Arc::new(Site::with_memory_cache(
            "test.localhost",
            SiteConfig::default(),
            pool,
        ));
        Ctx::new(
            site,
            RequestHead::none(),
            Arc::new(SystemClock),
            Arc::new(SingleDoc::default()),
        )
    }

    fn keys(ctx: &mut Ctx) -> Vec<Vec<String>> {
        ctx.db
            .take_ready()
            .into_iter()
            .map(|item| match item {
                AfterCommit::Invalidate(Invalidate::Keys(keys)) => keys,
                other => panic!("not a key drop: {other:?}"),
            })
            .collect()
    }

    #[tokio::test]
    async fn dropped_now_and_repeated_after_commit_and_rollback() {
        for commit in [true, false] {
            let mut ctx = ctx();
            let cache = ctx.site.cache.clone();
            cache.set("bootinfo", &json!(1), None).await.unwrap();
            for user in ["a", "b"] {
                cache.hset("config", user, &json!(1)).await.unwrap();
            }
            delete(&mut ctx, &["bootinfo"]).await.unwrap();
            hdel(&mut ctx, "config", "a").await.unwrap();
            assert_eq!(cache.get::<Json>("bootinfo").await.unwrap(), None);
            assert_eq!(cache.hget::<Json>("config", "a").await.unwrap(), None);
            // The other user's field is dropped only by the repeat.
            assert_eq!(
                cache.hget::<Json>("config", "b").await.unwrap(),
                Some(json!(1))
            );
            if commit {
                ctx.db.commit_and_chain().await.unwrap();
            } else {
                ctx.db.rollback_and_chain().await.unwrap();
            }
            assert_eq!(
                keys(&mut ctx),
                [["bootinfo"], ["config"]],
                "commit {commit}"
            );
        }
    }

    /// Controllers do not drop Redis keys directly, because the repeat is easily forgotten. The exceptions already
    /// repeat it through `defaults::repeat_clear` or `clear_user_cache` in the same function.
    #[test]
    fn no_direct_drops() {
        const REPEATED: [(&str, usize); 6] = [
            ("cache_keys.rs", 2),
            ("comment.rs", 2),
            ("defaults.rs", 3),
            ("role.rs", 1),
            ("system_settings.rs", 1),
            ("user_permission.rs", 1),
        ];
        let mut found = Vec::new();
        let mut dirs = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    dirs.push(path);
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                let code: String = text
                    .split("#[cfg(test)]")
                    .next()
                    .unwrap_or_default()
                    .lines()
                    .filter(|l| !l.trim_start().starts_with("//"))
                    .flat_map(str::chars)
                    .filter(|c| !c.is_whitespace())
                    .collect();
                let count = [
                    ".delete(&",
                    ".delete(keys)",
                    ".delete_keys(",
                    ".hdel(",
                    ".hdel_names(",
                ]
                .iter()
                .map(|call| code.matches(&format!("cache{call}")).count())
                .sum::<usize>();
                if count > 0 {
                    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
                    let name = path.strip_prefix(src).unwrap().display().to_string();
                    found.push((name, count));
                }
            }
        }
        found.sort();
        let expected = REPEATED.map(|(name, count)| (name.to_owned(), count));
        assert_eq!(found, expected);
    }
}
