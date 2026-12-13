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
//! `DIFFTEST_RESTORE=all`) dan, sejak M5 (M5-D18 h butir 1), hanya di dalam jendela oracle.
//!
//! Oracle efemeral (OE, `scripts/oracle-sandbox.sh`, M5-D18 h butir 2): satu Redis sementara milik tahap di
//! `127.0.0.1:198NN` untuk cache dan antrean, diakses lewat TCP ([`pending_jobs_tcp`] `EVAL_RO`, [`flush_oe_cache`]
//! semua kunci selain `rq:*`), tanpa `docker compose`.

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
/// `CLIENT TRACKING`) ikut kosong (suite.md 2.3 opsi C). **Memutus semua sesi oracle**: hanya di jendela pemulihan;
/// di luar jendela ditolak tanpa menjalankan apa pun (M5-D18 h butir 1).
pub async fn flush_oracle_cache(project: &str) -> Result<(), String> {
    if !crate::fsrestore::inside_oracle_window() {
        return Err(format!(
            "TIDAK-DIJALANKAN: FLUSHALL redis-cache proyek `{project}` di luar jendela oracle (M5-D18 h)"
        ));
    }
    let out = docker_exec(project, "redis-cache", "redis-cli FLUSHALL").await?;
    if out.trim() == "OK" {
        Ok(())
    } else {
        Err(format!("FLUSHALL redis-cache oracle: {:?}", out.trim()))
    }
}

/// Rentang port Redis OE (M5-D6: tahap `198NN`, gerbang `1989N`, reviewer `1987L`).
pub const OE_REDIS_PORTS: std::ops::RangeInclusive<u16> = 19800..=19899;

/// Alamat Redis OE dari `DIFFTEST_ORACLE_REDIS` (`127.0.0.1:198NN` atau `localhost:198NN`, opsional berawalan
/// `redis://`): host lokal dan port di [`OE_REDIS_PORTS`], supaya Redis oracle hidup, Redis Karat 6320, dan Redis
/// layanan lain (6379, 6380, 11000, 13000) tidak pernah menjadi sasaran flush.
pub fn oe_redis_addr(value: &str) -> Result<String, String> {
    let v = value.trim();
    let v = v
        .strip_prefix("redis://")
        .unwrap_or(v)
        .trim_end_matches('/');
    let (host, port) = v
        .rsplit_once(':')
        .ok_or_else(|| format!("DIFFTEST_ORACLE_REDIS `{value}`: format host:port"))?;
    let port: u16 = port
        .parse()
        .map_err(|_| format!("DIFFTEST_ORACLE_REDIS `{value}`: port bukan angka"))?;
    if !matches!(host, "127.0.0.1" | "localhost") {
        return Err(format!(
            "DIFFTEST_ORACLE_REDIS `{value}`: hanya 127.0.0.1 (Redis OE milik tahap, M5-D18)"
        ));
    }
    if !OE_REDIS_PORTS.contains(&port) {
        return Err(format!(
            "DIFFTEST_ORACLE_REDIS `{value}`: port di luar {}-{} (Redis OE M5-D6; Redis oracle hidup dan Karat ditolak)",
            OE_REDIS_PORTS.start(),
            OE_REDIS_PORTS.end()
        ));
    }
    Ok(format!("127.0.0.1:{port}"))
}

/// Lua baca saja: jumlah `LLEN` list `rq:queue:*` dan `ZCARD` zset `rq:wip:*` (isi [`JOBS_SCRIPT`] dalam satu
/// `EVAL_RO`; Redis 7 menolak perintah tulis di skrip `EVAL_RO`).
pub const JOBS_LUA: &str = "local n=0 for _,p in ipairs({{'rq:queue:*','list','LLEN'},{'rq:wip:*','zset','ZCARD'}}) do local c='0' repeat local r=redis.call('SCAN',c,'MATCH',p[1],'COUNT',1000) c=r[1] for _,k in ipairs(r[2]) do if redis.call('TYPE',k)['ok']==p[2] then n=n+redis.call(p[3],k) end end until c=='0' end return n";

/// Jumlah job tertunda di Redis OE lewat TCP (`EVAL_RO` [`JOBS_LUA`]); `addr` dari [`oe_redis_addr`].
pub async fn pending_jobs_tcp(addr: &str) -> Result<u64, String> {
    let mut c = resp::Conn::connect(addr).await?;
    let n = c.int(&["EVAL_RO", JOBS_LUA, "0"]).await?;
    u64::try_from(n).map_err(|_| format!("redis {addr}: jumlah job negatif {n}"))
}

/// Lua: hapus semua kunci selain antrean RQ (`rq:*`), setara `FLUSHALL` `redis-cache` oracle hidup ketika cache dan
/// antrean OE berbagi satu Redis. Mengembalikan jumlah kunci dihapus.
const OE_FLUSH_LUA: &str = "local n=0 local c='0' repeat local r=redis.call('SCAN',c,'COUNT',1000) c=r[1] for _,k in ipairs(r[2]) do if string.sub(k,1,3)~='rq:' then redis.call('UNLINK',k) n=n+1 end end until c=='0' return n";

/// Kosongkan cache OE ([`OE_FLUSH_LUA`]) lewat TCP; `addr` divalidasi ulang dengan [`oe_redis_addr`].
pub async fn flush_oe_cache(addr: &str) -> Result<i64, String> {
    let addr = oe_redis_addr(addr)?;
    let mut c = resp::Conn::connect(&addr).await?;
    c.int(&["EVAL", OE_FLUSH_LUA, "0"]).await
}

/// Klien RESP2 minimal (pola `dbdiff.rs` modul `resp`, tanpa dependency Redis baru; hanya fitur tokio `net`).
mod resp {
    use std::io::ErrorKind::WouldBlock;
    use std::time::Duration;
    use tokio::net::TcpStream;

    const TIMEOUT: Duration = Duration::from_secs(10);

    pub struct Conn {
        s: TcpStream,
        buf: Vec<u8>,
    }

    impl Conn {
        pub async fn connect(addr: &str) -> Result<Self, String> {
            let s = tokio::time::timeout(TIMEOUT, TcpStream::connect(addr))
                .await
                .map_err(|_| format!("redis {addr}: batas waktu koneksi"))?
                .map_err(|e| format!("redis {addr}: {e}"))?;
            Ok(Self { s, buf: Vec::new() })
        }

        /// Kirim perintah, harapkan balasan integer.
        pub async fn int(&mut self, args: &[&str]) -> Result<i64, String> {
            let mut out = format!("*{}\r\n", args.len()).into_bytes();
            for a in args {
                out.extend_from_slice(format!("${}\r\n", a.len()).as_bytes());
                out.extend_from_slice(a.as_bytes());
                out.extend_from_slice(b"\r\n");
            }
            tokio::time::timeout(TIMEOUT, self.write_all(&out))
                .await
                .map_err(|_| "redis: batas waktu kirim".to_owned())??;
            let line = tokio::time::timeout(TIMEOUT, self.line())
                .await
                .map_err(|_| "redis: batas waktu balasan".to_owned())??;
            super::parse_int_reply(&line)
        }

        async fn write_all(&mut self, mut data: &[u8]) -> Result<(), String> {
            while !data.is_empty() {
                self.s.writable().await.map_err(|e| format!("redis: {e}"))?;
                match self.s.try_write(data) {
                    Ok(n) => data = &data[n..],
                    Err(e) if e.kind() == WouldBlock => {}
                    Err(e) => return Err(format!("redis: {e}")),
                }
            }
            Ok(())
        }

        async fn line(&mut self) -> Result<String, String> {
            loop {
                if let Some(i) = self.buf.windows(2).position(|w| w == b"\r\n") {
                    let l = String::from_utf8_lossy(&self.buf[..i]).into_owned();
                    self.buf.drain(..i + 2);
                    return Ok(l);
                }
                self.s.readable().await.map_err(|e| format!("redis: {e}"))?;
                let mut tmp = [0u8; 512];
                match self.s.try_read(&mut tmp) {
                    Ok(0) => return Err("redis: koneksi ditutup".to_owned()),
                    Ok(n) => self.buf.extend_from_slice(&tmp[..n]),
                    Err(e) if e.kind() == WouldBlock => {}
                    Err(e) => return Err(format!("redis: {e}")),
                }
            }
        }
    }
}

/// Balasan integer RESP2 (`:n`) atau galat (`-ERR …`).
fn parse_int_reply(line: &str) -> Result<i64, String> {
    match line.split_at_checked(1) {
        Some((":", n)) => n
            .trim()
            .parse()
            .map_err(|_| format!("redis: balasan `{line}`")),
        Some(("-", e)) => Err(format!("redis: {e}")),
        _ => Err(format!("redis: balasan tak terduga `{line}`")),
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

    /// M5-D18 h butir 2: hanya Redis OE lokal di 198NN; Redis Karat, oracle, dan layanan lain ditolak.
    #[test]
    fn alamat_redis_oe() {
        assert_eq!(oe_redis_addr("127.0.0.1:19803").unwrap(), "127.0.0.1:19803");
        assert_eq!(
            oe_redis_addr("redis://localhost:19899/").unwrap(),
            "127.0.0.1:19899"
        );
        for bad in [
            "127.0.0.1:6320",
            "127.0.0.1:6379",
            "127.0.0.1:13000",
            "0.0.0.0:19803",
            "x",
            "1.2.3.4:19803",
        ] {
            assert!(oe_redis_addr(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn balasan_integer_resp() {
        assert_eq!(parse_int_reply(":12").unwrap(), 12);
        assert!(parse_int_reply("-ERR x").unwrap_err().contains("ERR x"));
        assert!(parse_int_reply("+OK").is_err());
    }

    #[tokio::test]
    async fn flush_oracle_hidup_di_luar_jendela_ditolak() {
        // Tanpa KARAT_ORACLE_WINDOW (uji tidak pernah membawa token): ditolak sebelum `docker compose` dijalankan.
        if std::env::var_os("KARAT_ORACLE_WINDOW").is_none() {
            let e = flush_oracle_cache("karat-oracle").await.unwrap_err();
            assert!(e.starts_with("TIDAK-DIJALANKAN"), "{e}");
        }
        // Flush OE menolak alamat di luar 198NN sebelum koneksi.
        assert!(flush_oe_cache("127.0.0.1:6320").await.is_err());
    }

    #[tokio::test]
    async fn backend_path_with_quote_is_rejected() {
        let r = read_backend_file("x", "/a'b").await;
        assert!(r.unwrap_err().contains("tidak valid"));
    }
}
