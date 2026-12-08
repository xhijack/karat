//! Akses hanya-baca ke antrean job RQ oracle dan pengosongan `redis-cache` oracle (tahap S4, docs/m3/suite.md H5/H8).
//!
//! Oracle menjalankan job setelah commit (`frappe.enqueue(..., enqueue_after_commit=True)`, mis.
//! `model/delete_doc.py: delete_dynamic_links`) di worker RQ, jadi tulisan job itu baru terlihat ±0,1-3 detik setelah
//! respons (gaps V12). Runner menunggu antrean idle sebelum `settle`, sebelum checksum akhir dbdiff, dan sebelum reset
//! `isolation: reset`.
//!
//! Semua perintah lewat `docker compose -p <proyek> exec -T <service> sh -c …` dengan batas waktu
//! [`DOCKER_TIMEOUT`]. Pembaca antrean hanya memakai perintah baca (`SCAN`, `TYPE`, `LLEN`, `ZCARD`).
//! [`flush_oracle_cache`] (`FLUSHALL` `redis-cache`, sama dengan `scripts/harness.sh: restore_oracle`) hanya dipanggil
//! runner bila pemulihan oracle diizinkan (`DIFFTEST_RESET=all`, diset `scripts/difftest.sh` saat
//! `DIFFTEST_RESTORE=all`).

use std::time::{Duration, Instant};

/// Batas waktu satu perintah `docker compose exec`.
pub const DOCKER_TIMEOUT: Duration = Duration::from_secs(15);

/// Jeda antar dua pembacaan antrean; idle berarti dua pembacaan berturut-turut nol (RQ 2.6 `BLPOP` multi-antrean
/// memindah job sebelum mencatatnya di `rq:wip:*`).
pub const JOBS_IDLE_GAP: Duration = Duration::from_millis(200);

/// Proyek compose oracle bawaan (`oracle/compose.yaml`, `make oracle-up`).
pub const DEFAULT_ORACLE_COMPOSE: &str = "karat-oracle";

/// Jumlah job RQ oracle yang belum selesai: panjang list `rq:queue:*` (termasuk `…:intermediate` RQ 2.x) dan
/// anggota `rq:wip:*` (StartedJobRegistry). Hanya perintah baca.
pub const JOBS_SCRIPT: &str = r#"n=0
for k in $(redis-cli --scan --pattern 'rq:queue:*'); do
  [ "$(redis-cli type "$k")" = list ] && n=$((n + $(redis-cli llen "$k")))
done
for k in $(redis-cli --scan --pattern 'rq:wip:*'); do
  [ "$(redis-cli type "$k")" = zset ] && n=$((n + $(redis-cli zcard "$k")))
done
echo "$n""#;

/// Jumlah job tertunda di `redis-queue` oracle (satu pembacaan).
pub async fn pending_jobs(project: &str) -> Result<u64, String> {
    let out = docker_exec(project, "redis-queue", JOBS_SCRIPT).await?;
    out.trim()
        .parse::<u64>()
        .map_err(|_| format!("keluaran pembaca antrean tidak berupa angka: {out:?}"))
}

/// Tunggu sampai `probe` membaca nol dua kali berturut-turut (jeda [`JOBS_IDLE_GAP`]) atau `deadline` lewat.
/// `probe` mengembalikan jumlah job tertunda.
pub async fn wait_idle<F, Fut>(mut probe: F, deadline: Instant) -> Result<(), String>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<u64, String>>,
{
    let mut streak = 0;
    let mut last = 0;
    loop {
        match probe().await {
            Ok(0) => {
                streak += 1;
                if streak >= 2 {
                    return Ok(());
                }
            }
            Ok(n) => {
                streak = 0;
                last = n;
            }
            Err(e) => return Err(format!("oracle_jobs_idle: {e}")),
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "oracle_jobs_idle: antrean job oracle belum idle saat batas waktu habis ({last} job)"
            ));
        }
        tokio::time::sleep(JOBS_IDLE_GAP).await;
    }
}

/// `FLUSHALL` di `redis-cache` oracle: sesi, `user_settings`, cache dokumen/meta, dan `ClientCache` worker (lewat
/// `CLIENT TRACKING`) ikut kosong (suite.md 2.3 opsi C). **Memutus semua sesi oracle**: hanya di jendela pemulihan.
pub async fn flush_oracle_cache(project: &str) -> Result<(), String> {
    let out = docker_exec(project, "redis-cache", "redis-cli FLUSHALL").await?;
    if out.trim() == "OK" {
        Ok(())
    } else {
        Err(format!("FLUSHALL redis-cache oracle: {:?}", out.trim()))
    }
}

/// Isi file di container `backend` oracle (hanya baca), mis. `site_config.json` untuk `encryption_key`.
pub async fn read_backend_file(project: &str, path: &str) -> Result<String, String> {
    if path.contains('\'') {
        return Err(format!("path tidak valid: {path}"));
    }
    docker_exec(project, "backend", &format!("cat '{path}'")).await
}

/// `docker compose -p <project> exec -T <service> sh -c <script>`, berbatas [`DOCKER_TIMEOUT`].
pub async fn docker_exec(project: &str, service: &str, script: &str) -> Result<String, String> {
    let args: Vec<String> = [
        "compose", "-p", project, "exec", "-T", service, "sh", "-c", script,
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    let task = tokio::task::spawn_blocking(move || -> Result<String, String> {
        use std::process::{Command, Stdio};
        let mut child = Command::new("docker")
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("docker: {e}"))?;
        let start = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if start.elapsed() >= DOCKER_TIMEOUT => {
                    // Proses klien `docker` lokal (bukan container): dihentikan supaya runner tidak menggantung.
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "docker: batas waktu {} dtk",
                        DOCKER_TIMEOUT.as_secs()
                    ));
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(e) => return Err(format!("docker: {e}")),
            }
        }
        let out = child
            .wait_with_output()
            .map_err(|e| format!("docker: {e}"))?;
        if !out.status.success() {
            let err: String = String::from_utf8_lossy(&out.stderr)
                .chars()
                .take(300)
                .collect();
            return Err(format!("docker: status {}: {}", out.status, err.trim()));
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    });
    task.await.map_err(|e| format!("docker: {e}"))?
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

    #[tokio::test]
    async fn idle_needs_two_zero_reads_in_a_row() {
        // 1, 0, 2, 0, 0: idle baru setelah dua nol berturut-turut (pembacaan ke-5).
        let seq = [1u64, 0, 2, 0, 0, 9];
        let n = Arc::new(AtomicU64::new(0));
        let c = n.clone();
        let r = wait_idle(
            || {
                let i = c.fetch_add(1, SeqCst) as usize;
                let v = seq[i.min(seq.len() - 1)];
                async move { Ok(v) }
            },
            Instant::now() + Duration::from_secs(10),
        )
        .await;
        assert!(r.is_ok());
        assert_eq!(n.load(SeqCst), 5);
    }

    #[tokio::test]
    async fn busy_until_deadline_and_errors_are_reported() {
        let r = wait_idle(|| async { Ok(3) }, Instant::now()).await;
        assert!(
            r.unwrap_err()
                .contains("belum idle saat batas waktu habis (3 job)")
        );
        let r = wait_idle(
            || async { Err("docker: tidak ada".to_owned()) },
            Instant::now() + Duration::from_secs(5),
        )
        .await;
        assert_eq!(r.unwrap_err(), "oracle_jobs_idle: docker: tidak ada");
    }

    #[tokio::test]
    async fn backend_path_with_quote_is_rejected() {
        let r = read_backend_file("x", "/a'b").await;
        assert!(r.unwrap_err().contains("tidak valid"));
    }
}
