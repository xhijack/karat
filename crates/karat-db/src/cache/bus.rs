//! Bus invalidasi lintas proses (M2-D4, FR-META-3): satu koneksi pub/sub per URL Redis per registri `Sites`,
//! `PSUBSCRIBE *|karat:invalidate`. Pesan `<db_name>|karat:invalidate` menaikkan epoch jenisnya untuk DB itu;
//! setiap kali langganan tersambung (pertama kali dan setelah putus) semua epoch `All` dinaikkan, karena pesan
//! selama putus tidak diketahui (setara `ClientCache._exception_handler` upstream yang mengosongkan cache lokal).
//!
//! Upstream memakai `CLIENT TRACKING` (`utils/redis_wrapper.py:ClientCache`) dan kanal global
//! `clear_persistent_cache`; Karat hanya meniru efeknya: perubahan meta/Single/`installed_apps`/www di satu proses
//! terlihat di proses lain tanpa restart. Kanal memakai `db_name`, bukan nama site, karena semua instans Karat di
//! server ini menamai site-nya `karat.localhost` (docs/m2/infra.md jebakan 5).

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

/// Jeda sambung ulang awal dan maksimum.
const BACKOFF_MIN: Duration = Duration::from_millis(200);
const BACKOFF_MAX: Duration = Duration::from_secs(5);
/// Interval `PING` di koneksi langganan: koneksi yang mati diam-diam terdeteksi dan disambung ulang.
const KEEPALIVE: Duration = Duration::from_secs(30);
/// `lib-name` koneksi bus (`CLIENT SETINFO`), terlihat di `CLIENT LIST`.
pub const BUS_LIB_NAME: &str = "karat-bus";

/// Epoch per DB untuk satu registri `Sites` (satu "proses"). Semua `Site` ber-DB sama berbagi satu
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

    /// Epoch DB `db_name`, dibuat bila belum ada.
    pub fn epochs(&self, db_name: &str) -> Arc<CacheEpochs> {
        self.lock().entry(db_name.to_owned()).or_default().clone()
    }

    /// Naikkan `kind` untuk DB `db_name` bila DB itu dipakai registri ini.
    pub fn bump(&self, db_name: &str, kind: CacheKind) -> bool {
        let epochs = self.lock().get(db_name).cloned();
        epochs.map(|e| e.bump(kind)).is_some()
    }

    /// Naikkan `kind` untuk semua DB.
    pub fn bump_all(&self, kind: CacheKind) {
        let all: Vec<Arc<CacheEpochs>> = self.lock().values().cloned().collect();
        for e in all {
            e.bump(kind);
        }
    }
}

/// Angka keadaan bus (diagnosis dan uji).
#[derive(Debug, Default)]
pub struct BusStats {
    /// Berapa kali langganan berhasil dibuat.
    pub connects: AtomicU64,
    /// Pesan invalidasi untuk DB yang dipakai registri ini.
    pub messages: AtomicU64,
}

/// Pesan pada kanal `channel`: DB-nya dan isi invalidasi. Isi yang tidak dikenali dibaca sebagai `All` (aman:
/// L1 dimuat ulang).
pub(crate) fn parse_message(channel: &str, payload: &[u8]) -> Option<(String, Invalidation)> {
    let db = channel
        .strip_suffix(INVALIDATE_CHANNEL)?
        .strip_suffix('|')?;
    let msg = serde_json::from_slice::<Invalidation>(payload).unwrap_or_else(|e| {
        tracing::debug!(%channel, error = %e, "pesan invalidasi tidak dikenal; L1 dikosongkan semua");
        Invalidation::new(CacheKind::All)
    });
    Some((db.to_owned(), msg))
}

pub(crate) fn dispatch(registry: &EpochRegistry, stats: &BusStats, channel: &str, payload: &[u8]) {
    if let Some((db, msg)) = parse_message(channel, payload)
        && registry.bump(&db, msg.kind)
    {
        stats.messages.fetch_add(1, Ordering::Relaxed);
        tracing::debug!(db = %db, kind = ?msg.kind, doctype = ?msg.doctype, "invalidasi cache L1");
    }
}

/// Klien pub/sub untuk `url` dengan `lib-name`/`lib-ver` sendiri (`lib-ver` = `tag`, unik per bus) supaya
/// koneksinya bisa dikenali di `CLIENT LIST`.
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
        .map_err(|_| "batas waktu sambung habis".to_owned())?
        .map_err(|e| e.to_string())?;
    tokio::time::timeout(RESPONSE_TIMEOUT, pubsub.psubscribe(INVALIDATE_PATTERN))
        .await
        .map_err(|_| "batas waktu PSUBSCRIBE habis".to_owned())?
        .map_err(|e| e.to_string())?;
    Ok(pubsub)
}

/// Loop bus (task latar, berhenti saat di-abort pemiliknya).
pub(crate) async fn run(
    client: Option<redis::Client>,
    url: String,
    registry: Arc<EpochRegistry>,
    stats: Arc<BusStats>,
) {
    let Some(client) = client else {
        // URL tidak sah: sudah dicatat backend; tanpa bus, L1 hanya diinvalidasi lokal.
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
                    tracing::info!(%url, "bus invalidasi Karat tersambung lagi; cache L1 dikosongkan");
                }
                listen(pubsub, &registry, &stats).await;
                // Pesan selama putus hilang: kosongkan L1 sekarang juga, dan lagi saat tersambung.
                registry.bump_all(CacheKind::All);
                tracing::warn!(%url, "bus invalidasi Karat putus; cache L1 dikosongkan, sambung ulang");
                warned = true;
            }
            Err(e) => {
                if !warned {
                    tracing::warn!(%url, error = %e, "bus invalidasi Karat tidak tersambung; dicoba lagi");
                    warned = true;
                }
            }
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(BACKOFF_MAX);
    }
}

/// Baca pesan sampai koneksi putus (aliran berakhir atau `PING` keepalive gagal).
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
    fn pesan_ke_db_dan_jenis() {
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

    #[test]
    fn dispatch_hanya_db_terdaftar() {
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
