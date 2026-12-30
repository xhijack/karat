//! Generic Redis pub/sub pattern subscription (M4-D10, FR-RT-1): its own `PubSub` connection with
//! `PSUBSCRIBE <pattern>`, reconnect with backoff, and a `PING` keepalive, the same as the invalidation bus
//! ([`super::bus`]). First user: the realtime event bridge of `karat-realtime` (`PSUBSCRIBE *|events`, the counterpart
//! of `subscriber.subscribe("events", ...)` in `realtime/index.js`), so that the `redis` crate stays only in karat-db
//! (realtime.md 7.1).
//!
//! Messages are forwarded in order through a bounded tokio channel; messages sent while the connection is down are
//! lost, the same as Node's `redis` client (pub/sub has no queue). The task stops when [`PatternSubscriber`] is
//! dropped.

use futures_util::StreamExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::sync::mpsc;

use super::backend::{CONNECT_TIMEOUT, RESPONSE_TIMEOUT, redact_url};

/// Initial and maximum reconnect delay.
const BACKOFF_MIN: Duration = Duration::from_millis(200);
const BACKOFF_MAX: Duration = Duration::from_secs(5);
/// `PING` interval on the subscription connection.
const KEEPALIVE: Duration = Duration::from_secs(30);
/// Capacity of the message channel: a slow receiver holds back reading (Redis keeps the rest in the client buffer).
const CHANNEL_CAPACITY: usize = 4096;

/// One `pmessage` message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PubMessage {
    pub channel: String,
    pub payload: Vec<u8>,
}

/// Handle of the subscription task; the task is aborted on drop.
#[derive(Debug)]
pub struct PatternSubscriber {
    task: tokio::task::JoinHandle<()>,
    connects: Arc<AtomicU64>,
}

impl PatternSubscriber {
    /// How many times `PSUBSCRIBE` succeeded (tests wait for an active subscription before they publish).
    pub fn connects(&self) -> u64 {
        self.connects.load(Ordering::Acquire)
    }
}

impl Drop for PatternSubscriber {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Start `PSUBSCRIBE pattern` on `url` (background task; must run inside the tokio runtime). `tag` = the connection's
/// `lib-ver` (`CLIENT LIST`, `lib-name` [`super::BUS_LIB_NAME`]). An invalid URL is logged and gives an empty
/// subscription.
pub fn psubscribe(
    url: &str,
    pattern: &str,
    tag: &str,
) -> (PatternSubscriber, mpsc::Receiver<PubMessage>) {
    let (tx, rx) = mpsc::channel(CHANNEL_CAPACITY);
    let connects = Arc::new(AtomicU64::new(0));
    let client = match super::bus::client(url, tag) {
        Ok(c) => Some(c),
        Err(e) => {
            tracing::error!(url = %redact_url(url), error = %e, "invalid pub/sub Redis URL; the subscription is skipped");
            None
        }
    };
    let task = tokio::spawn(run(
        client,
        redact_url(url),
        pattern.to_owned(),
        tx,
        connects.clone(),
    ));
    (PatternSubscriber { task, connects }, rx)
}

async fn subscribe(client: &redis::Client, pattern: &str) -> Result<redis::aio::PubSub, String> {
    let mut pubsub = tokio::time::timeout(CONNECT_TIMEOUT, client.get_async_pubsub())
        .await
        .map_err(|_| "connect timed out".to_owned())?
        .map_err(|e| e.to_string())?;
    tokio::time::timeout(RESPONSE_TIMEOUT, pubsub.psubscribe(pattern))
        .await
        .map_err(|_| "PSUBSCRIBE timed out".to_owned())?
        .map_err(|e| e.to_string())?;
    Ok(pubsub)
}

async fn run(
    client: Option<redis::Client>,
    url: String,
    pattern: String,
    tx: mpsc::Sender<PubMessage>,
    connects: Arc<AtomicU64>,
) {
    let Some(client) = client else {
        return;
    };
    let mut backoff = BACKOFF_MIN;
    let mut warned = false;
    loop {
        match subscribe(&client, &pattern).await {
            Ok(pubsub) => {
                backoff = BACKOFF_MIN;
                connects.fetch_add(1, Ordering::AcqRel);
                if warned {
                    tracing::info!(%url, %pattern, "the pub/sub subscription is connected again");
                }
                if !listen(pubsub, &tx).await {
                    return;
                }
                tracing::warn!(%url, %pattern, "the pub/sub subscription was disconnected; reconnecting");
                warned = true;
            }
            Err(e) => {
                if !warned {
                    tracing::warn!(%url, %pattern, error = %e, "the pub/sub subscription is not connected; retrying");
                    warned = true;
                }
            }
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(BACKOFF_MAX);
    }
}

/// Forward messages until the connection drops (`true`, reconnect) or the receiver is closed (`false`, stop).
async fn listen(pubsub: redis::aio::PubSub, tx: &mpsc::Sender<PubMessage>) -> bool {
    let (mut sink, mut stream) = pubsub.split();
    let mut keepalive = tokio::time::interval(KEEPALIVE);
    keepalive.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    keepalive.tick().await;
    loop {
        tokio::select! {
            msg = stream.next() => match msg {
                Some(msg) => {
                    let payload: Vec<u8> = msg.get_payload().unwrap_or_default();
                    let out = PubMessage { channel: msg.get_channel_name().to_owned(), payload };
                    if tx.send(out).await.is_err() {
                        return false;
                    }
                }
                None => return true,
            },
            _ = keepalive.tick() => {
                let pong = tokio::time::timeout(RESPONSE_TIMEOUT, sink.ping::<redis::Value>()).await;
                if !matches!(pong, Ok(Ok(_))) {
                    return true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Invalid URL: empty subscription, the channel closes without a message, no panic.
    #[tokio::test]
    async fn invalid_url_closed_channel() {
        let (sub, mut rx) = psubscribe("bukan-url", "*|events", "uji");
        assert_eq!(rx.recv().await, None);
        assert_eq!(sub.connects(), 0);
    }
}
