//! Langganan pola pub/sub Redis generik (M4-D10, FR-RT-1): koneksi `PubSub` sendiri dengan `PSUBSCRIBE <pola>`,
//! sambung ulang dengan backoff, dan keepalive `PING`, sama dengan bus invalidasi ([`super::bus`]). Pemakai pertama:
//! bridge event realtime `karat-realtime` (`PSUBSCRIBE *|events`, padanan `subscriber.subscribe("events", ...)`
//! `realtime/index.js`), supaya crate `redis` tetap hanya di karat-db (realtime.md 7.1).
//!
//! Pesan diteruskan berurutan lewat kanal tokio berbatas; pesan selama koneksi putus hilang, sama dengan klien
//! `redis` Node (pub/sub tanpa antrean). Task berhenti saat [`PatternSubscriber`] di-drop.

use futures_util::StreamExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::sync::mpsc;

use super::backend::{CONNECT_TIMEOUT, RESPONSE_TIMEOUT, redact_url};

/// Jeda sambung ulang awal dan maksimum.
const BACKOFF_MIN: Duration = Duration::from_millis(200);
const BACKOFF_MAX: Duration = Duration::from_secs(5);
/// Interval `PING` di koneksi langganan.
const KEEPALIVE: Duration = Duration::from_secs(30);
/// Kapasitas kanal pesan: penerima yang lambat menahan pembacaan (Redis menampung di buffer klien).
const CHANNEL_CAPACITY: usize = 4096;

/// Satu pesan `pmessage`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PubMessage {
    pub channel: String,
    pub payload: Vec<u8>,
}

/// Pegangan task langganan; task di-abort saat di-drop.
#[derive(Debug)]
pub struct PatternSubscriber {
    task: tokio::task::JoinHandle<()>,
    connects: Arc<AtomicU64>,
}

impl PatternSubscriber {
    /// Berapa kali `PSUBSCRIBE` berhasil (uji menunggu langganan aktif sebelum menerbitkan).
    pub fn connects(&self) -> u64 {
        self.connects.load(Ordering::Acquire)
    }
}

impl Drop for PatternSubscriber {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Mulai `PSUBSCRIBE pattern` di `url` (task latar; wajib di dalam runtime tokio). `tag` = `lib-ver` koneksi
/// (`CLIENT LIST`, `lib-name` [`super::BUS_LIB_NAME`]). URL tidak sah dicatat dan menghasilkan langganan kosong.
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
            tracing::error!(url = %redact_url(url), error = %e, "URL Redis pub/sub tidak sah; langganan dilewati");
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
        .map_err(|_| "batas waktu sambung habis".to_owned())?
        .map_err(|e| e.to_string())?;
    tokio::time::timeout(RESPONSE_TIMEOUT, pubsub.psubscribe(pattern))
        .await
        .map_err(|_| "batas waktu PSUBSCRIBE habis".to_owned())?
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
                    tracing::info!(%url, %pattern, "langganan pub/sub tersambung lagi");
                }
                if !listen(pubsub, &tx).await {
                    return;
                }
                tracing::warn!(%url, %pattern, "langganan pub/sub putus; sambung ulang");
                warned = true;
            }
            Err(e) => {
                if !warned {
                    tracing::warn!(%url, %pattern, error = %e, "langganan pub/sub tidak tersambung; dicoba lagi");
                    warned = true;
                }
            }
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(BACKOFF_MAX);
    }
}

/// Teruskan pesan sampai koneksi putus (`true`, sambung ulang) atau penerima ditutup (`false`, berhenti).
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

    /// URL tidak sah: langganan kosong, kanal tertutup tanpa pesan, tanpa panik.
    #[tokio::test]
    async fn url_tidak_sah_kanal_tertutup() {
        let (sub, mut rx) = psubscribe("bukan-url", "*|events", "uji");
        assert_eq!(rx.recv().await, None);
        assert_eq!(sub.connects(), 0);
    }
}
