//! Cross-process invalidation bus (M2-D4, FR-META-3): one pub/sub connection per Redis URL per `Sites` registry,
//! `PSUBSCRIBE *|karat:invalidate`. The message `<db_name>|karat:invalidate` raises the epoch of its kind for that DB;
//! every time the subscription connects (the first time and after a drop) all `All` epochs are raised, because messages
//! sent during the drop are unknown (equivalent to upstream's `ClientCache._exception_handler`, which clears the local
//! cache). During a drop, every failed connection attempt raises them too, so the age of L1 is bounded by the reconnect
//! delay.
//!
//! Upstream uses `CLIENT TRACKING` (`utils/redis_wrapper.py:ClientCache`) and the global channel
//! `clear_persistent_cache`; Karat only replicates the effect: a change to meta/Single/`installed_apps`/www in one
//! process is visible in other processes without a restart. The channel uses `db_name`, not the site name, because
//! every Karat instance on this server names its site `karat.localhost` (docs/m2/infra.md pitfall 5).

use futures_util::StreamExt;
use karat_core::cache::{
    CacheEpochs, CacheKind, INVALIDATE_CHANNEL, INVALIDATE_PATTERN, Invalidation,
};
use redis::IntoConnectionInfo;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::backend::{CONNECT_TIMEOUT, RESPONSE_TIMEOUT, redact_url};

/// Initial and maximum reconnect delay.
const BACKOFF_MIN: Duration = Duration::from_millis(200);
const BACKOFF_MAX: Duration = Duration::from_secs(5);
/// `PING` interval on the subscription connection: a connection that dies silently is detected and reconnected.
const KEEPALIVE: Duration = Duration::from_secs(30);
/// `lib-name` of the bus connection (`CLIENT SETINFO`), visible in `CLIENT LIST`.
pub const BUS_LIB_NAME: &str = "karat-bus";

/// Epochs per DB for one `Sites` registry (one "process"). All `Site`s with the same DB share one
/// [`CacheEpochs`].
#[derive(Debug, Default)]
pub struct EpochRegistry {
    map: Mutex<HashMap<String, Arc<CacheEpochs>>>,
}

impl EpochRegistry {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<CacheEpochs>>> {
        match self.map.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        }
    }

    /// Epochs of DB `db_name`, created if they do not exist yet.
    pub fn epochs(&self, db_name: &str) -> Arc<CacheEpochs> {
        self.lock().entry(db_name.to_owned()).or_default().clone()
    }

    /// Forget DB `db_name` (the temporary channel of [`super::CacheHub::sync`]).
    pub(crate) fn forget(&self, db_name: &str) {
        self.lock().remove(db_name);
    }

    /// Raise `kind` for DB `db_name` if this registry uses that DB.
    pub fn bump(&self, db_name: &str, kind: CacheKind) -> bool {
        let epochs = self.lock().get(db_name).cloned();
        epochs.map(|e| e.bump(kind)).is_some()
    }

    /// Raise `kind` for all DBs. Inside the registry lock: a [`super::CacheHub::sync`] that sees its temporary channel
    /// rise in the middle of this loop only finishes ([`EpochRegistry::forget`]) after all other DBs have risen too.
    pub fn bump_all(&self, kind: CacheKind) {
        for e in self.lock().values() {
            e.bump(kind);
        }
    }
}

/// Bus state numbers (diagnosis and tests).
#[derive(Debug, Default)]
pub struct BusStats {
    /// How many times the subscription was established.
    pub connects: AtomicU64,
    /// Invalidation messages for DBs that this registry uses.
    pub messages: AtomicU64,
}

/// Message on channel `channel`: its DB and the invalidation content. Unknown content is read as `All` (safe:
/// L1 is reloaded).
pub(crate) fn parse_message(channel: &str, payload: &[u8]) -> Option<(String, Invalidation)> {
    let db = channel
        .strip_suffix(INVALIDATE_CHANNEL)?
        .strip_suffix('|')?;
    let msg = serde_json::from_slice::<Invalidation>(payload).unwrap_or_else(|e| {
        tracing::debug!(%channel, error = %e, "unknown invalidation message; all of L1 is cleared");
        Invalidation::new(CacheKind::All)
    });
    Some((db.to_owned(), msg))
}

pub(crate) fn dispatch(registry: &EpochRegistry, stats: &BusStats, channel: &str, payload: &[u8]) {
    if let Some((db, msg)) = parse_message(channel, payload)
        && registry.bump(&db, msg.kind)
    {
        stats.messages.fetch_add(1, Ordering::Relaxed);
        tracing::debug!(db = %db, kind = ?msg.kind, doctype = ?msg.doctype, "L1 cache invalidation");
    }
}

/// Pub/sub client for `url` with its own `lib-name`/`lib-ver` (`lib-ver` = `tag`, unique per bus) so that its
/// connection can be recognised in `CLIENT LIST`.
pub(crate) fn client(url: &str, tag: &str) -> redis::RedisResult<redis::Client> {
    let info = url.into_connection_info()?;
    let redis_settings = info
        .redis_settings()
        .clone()
        .set_lib_name(BUS_LIB_NAME, tag);
    redis::Client::open(info.set_redis_settings(redis_settings))
}

async fn subscribe(client: &redis::Client) -> Result<redis::aio::PubSub, String> {
    let mut pubsub = tokio::time::timeout(CONNECT_TIMEOUT, client.get_async_pubsub())
        .await
        .map_err(|_| "connect timed out".to_owned())?
        .map_err(|e| e.to_string())?;
    tokio::time::timeout(RESPONSE_TIMEOUT, pubsub.psubscribe(INVALIDATE_PATTERN))
        .await
        .map_err(|_| "PSUBSCRIBE timed out".to_owned())?
        .map_err(|e| e.to_string())?;
    Ok(pubsub)
}

/// Bus loop (background task, stops when its owner aborts it).
pub(crate) async fn run(
    client: Option<redis::Client>,
    url: String,
    registry: Arc<EpochRegistry>,
    stats: Arc<BusStats>,
) {
    let Some(client) = client else {
        // Invalid URL: the backend already logged it; without a bus, L1 is only invalidated locally.
        return;
    };
    let url = redact_url(&url);
    let mut backoff = BACKOFF_MIN;
    let mut warned = false;
    loop {
        match subscribe(&client).await {
            Ok(pubsub) => {
                backoff = BACKOFF_MIN;
                registry.bump_all(CacheKind::All);
                stats.connects.fetch_add(1, Ordering::Relaxed);
                if warned {
                    tracing::info!(%url, "the Karat invalidation bus is connected again; the L1 cache is cleared");
                }
                listen(pubsub, &registry, &stats).await;
                // Messages during the drop are lost: clear L1 right now, and again when connected.
                registry.bump_all(CacheKind::All);
                tracing::warn!(%url, "the Karat invalidation bus was disconnected; the L1 cache is cleared, reconnecting");
                warned = true;
            }
            Err(e) => {
                // Another process can change meta, a Single, or the installed apps without being heard here.
                registry.bump_all(CacheKind::All);
                if !warned {
                    tracing::warn!(%url, error = %e, "the Karat invalidation bus is not connected; retrying");
                    warned = true;
                }
            }
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(BACKOFF_MAX);
    }
}

/// Read messages until the connection drops (the stream ends or the keepalive `PING` fails).
async fn listen(pubsub: redis::aio::PubSub, registry: &EpochRegistry, stats: &BusStats) {
    let (mut sink, mut stream) = pubsub.split();
    let mut keepalive = tokio::time::interval(KEEPALIVE);
    keepalive.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    keepalive.tick().await;
    loop {
        tokio::select! {
            msg = stream.next() => match msg {
                Some(msg) => {
                    let payload: Vec<u8> = msg.get_payload().unwrap_or_default();
                    dispatch(registry, stats, msg.get_channel_name(), &payload);
                }
                None => return,
            },
            _ = keepalive.tick() => {
                let pong = tokio::time::timeout(RESPONSE_TIMEOUT, sink.ping::<redis::Value>()).await;
                if !matches!(pong, Ok(Ok(_))) {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_to_db_and_kind() {
        assert_eq!(
            parse_message(
                "karat_dev|karat:invalidate",
                br#"{"kind":"meta","doctype":"KT Simple"}"#
            ),
            Some((
                "karat_dev".to_owned(),
                Invalidation::doctype(CacheKind::Meta, "KT Simple")
            ))
        );
        assert_eq!(
            parse_message("_3e1|karat:invalidate", b"bukan json"),
            Some(("_3e1".to_owned(), Invalidation::new(CacheKind::All)))
        );
        assert_eq!(parse_message("karat_dev|lain", b"{}"), None);
        assert_eq!(parse_message("karat:invalidate", b"{}"), None);
    }

    /// Unreachable Redis: L1 is dropped on every connection attempt.
    #[tokio::test]
    async fn l1_dropped_while_bus_is_down() {
        let registry = Arc::new(EpochRegistry::default());
        let epochs = registry.epochs("karat_a");
        // Nothing listens on port 1, so the connection is refused immediately.
        let url = "redis://127.0.0.1:1".to_owned();
        let stats = Arc::new(BusStats::default());
        let bus = tokio::spawn(run(
            client(&url, "uji").ok(),
            url,
            registry.clone(),
            stats.clone(),
        ));
        let bumped = tokio::time::timeout(Duration::from_secs(20), async {
            while epochs.current(CacheKind::All) < 2 {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        });
        assert!(bumped.await.is_ok());
        assert_eq!(stats.connects.load(Ordering::Relaxed), 0);
        bus.abort();
    }

    #[test]
    fn dispatch_only_to_registered_db() {
        let reg = EpochRegistry::default();
        let stats = BusStats::default();
        let a = reg.epochs("karat_a");
        let b = reg.epochs("karat_b");
        assert!(Arc::ptr_eq(&a, &reg.epochs("karat_a")));
        dispatch(
            &reg,
            &stats,
            "karat_a|karat:invalidate",
            br#"{"kind":"singles"}"#,
        );
        dispatch(
            &reg,
            &stats,
            "karat_lain|karat:invalidate",
            br#"{"kind":"all"}"#,
        );
        assert_eq!(a.current(CacheKind::Singles), 1);
        assert_eq!(b.current(CacheKind::Singles), 0);
        assert_eq!(stats.messages.load(Ordering::Relaxed), 1);
        reg.bump_all(CacheKind::All);
        assert_eq!(a.current(CacheKind::All), 1);
        assert_eq!(b.current(CacheKind::All), 1);
    }
}
