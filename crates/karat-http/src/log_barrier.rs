//! Penghalang log H5 untuk harness difftest (O5, K-M5-58; ADR 0009 "Usulan O5"; docs/difftest.md bagian "Penghalang
//! log H5 (O5)").
//!
//! Atribusi D-4 H5 (`karat-difftest --karat-log`) membaca log JSON `karat serve` (NFR-4, `SPEC.md:463`) per langkah.
//! Baris `Karat M1:` bisa ditulis sesudah respons terakhir skenario: callback sesudah respons
//! ([`crate::spawn_after_response`]), siklus request yang tetap berjalan sesudah 504 `proxy_read_timeout`
//! ([`crate::pipeline::handle`]), atau job worker. Dulu harness hanya menunggu jeda tetap 200 ms (`END_PAUSE`). Kini harness
//! mengirim request penanda (`GET /api/method/ping` ber-header [`HEADER`]) di akhir skenario: sebelum siklus request
//! penanda dimulai, proses ini menunggu semua task terdaftar ([`crate::tasks`]: siklus request lain dan after-response)
//! selesai, lalu menulis satu baris log [`MESSAGE`] berisi id penanda. Log satu proses ditulis sinkron dan berurutan
//! (`tracing_subscriber` ke stdout), jadi begitu harness melihat baris itu, semua baris task sebelumnya sudah ada di
//! berkas. Job worker tidak lewat penanda ini: harness membaca antrean job Karat sesudahnya (worker menulis baris
//! galatnya sebelum ack, `karat_jobs::worker`).
//!
//! Bukan perilaku Frappe dan tidak terlihat dari API: hanya aktif bila `karat serve` dinyalakan dengan env [`ENV`]`=1`
//! (`scripts/difftest.sh`). Tanpa env itu header diabaikan seluruhnya (tidak menunggu, tidak menulis log), jadi klien
//! lain tidak bisa memakai header ini untuk menahan request atau mengisi log.

use axum::http::HeaderMap;
use std::sync::OnceLock;
use std::time::Duration;

/// Header request penanda (nilai = id penanda).
pub const HEADER: &str = "x-karat-log-barrier";
/// Env proses yang mengaktifkan penanda (`1`).
pub const ENV: &str = "KARAT_LOG_BARRIER";
/// Pesan baris log penanda (field `message`; dicocokkan `karat-difftest` `logattr::BARRIER_MESSAGE`).
pub const MESSAGE: &str = "penghalang log";
/// Batas tunggu task lain: `graceful_timeout` gunicorn, sama dengan [`crate::tasks::DRAIN_TIMEOUT`]. Bila lewat,
/// baris penanda tetap ditulis dengan `idle=false` dan harness menggagalkan skenario.
pub const WAIT: Duration = crate::tasks::DRAIN_TIMEOUT;
/// Panjang maksimum id penanda.
const MAX_ID: usize = 128;

static ENABLED: OnceLock<bool> = OnceLock::new();

/// Penanda aktif di proses ini ([`ENV`]`=1` saat pertama dibaca).
pub fn enabled() -> bool {
    *ENABLED.get_or_init(|| std::env::var(ENV).is_ok_and(|v| v.trim() == "1"))
}

/// Id penanda dari `headers` bila penanda aktif dan nilainya sah (1..=128 karakter `[A-Za-z0-9._:-]`).
pub fn requested(headers: &HeaderMap) -> Option<String> {
    requested_if(enabled(), headers)
}

fn requested_if(enabled: bool, headers: &HeaderMap) -> Option<String> {
    if !enabled {
        return None;
    }
    let id = headers.get(HEADER)?.to_str().ok()?.trim();
    let valid = !id.is_empty()
        && id.len() <= MAX_ID
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'));
    valid.then(|| id.to_owned())
}

/// Tunggu semua task terdaftar selesai (paling lama [`WAIT`]), lalu tulis baris penanda `id`. Dipanggil sebelum
/// siklus request penanda didaftarkan, jadi task request ini sendiri tidak ikut ditunggu.
pub async fn mark(id: &str) {
    mark_within(id, WAIT).await;
}

async fn mark_within(id: &str, wait: Duration) {
    let idle = crate::tasks::drain(wait).await;
    tracing::info!(
        log_barrier = %id,
        idle,
        pending = crate::tasks::pending(),
        "{MESSAGE}"
    );
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use std::io::Write;
    use std::sync::{Arc, Mutex};

    /// Penampung keluaran `tracing` JSON (satu baris per event).
    #[derive(Clone, Default)]
    struct Buf(Arc<Mutex<Vec<u8>>>);

    impl Write for Buf {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Buf {
        type Writer = Buf;
        fn make_writer(&'a self) -> Buf {
            self.clone()
        }
    }

    fn headers(v: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(HEADER, v.parse().unwrap());
        h
    }

    #[test]
    fn id_hanya_bila_aktif_dan_sah() {
        assert_eq!(
            requested_if(true, &headers("1765180000-17")).as_deref(),
            Some("1765180000-17")
        );
        assert_eq!(
            requested_if(true, &headers(" r1:a_b.c-2 ")).as_deref(),
            Some("r1:a_b.c-2")
        );
        // Tanpa env: header diabaikan seluruhnya.
        assert_eq!(requested_if(false, &headers("1765180000-17")), None);
        assert_eq!(requested_if(true, &HeaderMap::new()), None);
        for bad in ["", "a b", "a\"b", "Karat M1:x", &"x".repeat(MAX_ID + 1)] {
            assert_eq!(requested_if(true, &headers(bad)), None, "{bad:?}");
        }
        assert!(requested_if(true, &headers(&"x".repeat(MAX_ID))).is_some());
    }

    /// Baris D-4 yang ditulis task sesudah respons (pola [`crate::spawn_after_response`], 300 ms) selalu mendahului
    /// baris penanda, karena penanda menunggu task terdaftar selesai. Runtime `current_thread`: semua task di thread
    /// uji, sehingga subscriber lokal menangkap baris keduanya. Penanda yang batas tunggunya lewat ditulis `idle=false`.
    #[tokio::test]
    async fn penanda_sesudah_baris_task_terlambat() {
        let buf = Buf::default();
        let sub = tracing_subscriber::fmt()
            .json()
            .with_writer(buf.clone())
            .finish();
        let _guard = tracing::subscriber::set_default(sub);
        crate::tasks::spawn(async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            tracing::error!(
                error = "NotImplementedError: Karat M1: terlambat",
                "exception"
            );
        });
        mark("b1").await;
        crate::tasks::spawn(async {
            tokio::time::sleep(Duration::from_millis(400)).await;
        });
        mark_within("b2", Duration::from_millis(50)).await;
        let out = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
        let lines: Vec<&str> = out.lines().collect();
        let late = lines
            .iter()
            .position(|l| l.contains("Karat M1: terlambat"))
            .expect("baris D-4 terlambat");
        let b1 = lines
            .iter()
            .position(|l| l.contains(r#""log_barrier":"b1""#))
            .expect("baris penanda b1");
        assert!(late < b1, "{lines:#?}");
        let v: serde_json::Value = serde_json::from_str(lines[b1]).unwrap();
        assert_eq!(v["fields"]["message"], MESSAGE);
        assert_eq!(v["fields"]["idle"], true);
        let b2 = lines
            .iter()
            .find(|l| l.contains(r#""log_barrier":"b2""#))
            .expect("baris penanda b2");
        let v: serde_json::Value = serde_json::from_str(b2).unwrap();
        assert_eq!(v["fields"]["idle"], false);
    }
}
