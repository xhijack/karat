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

/// Masa depan ber-`Box` (tanpa dependency `futures`).
type BoxFuture<'a, T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

/// Pembacaan jumlah job tertunda yang menyimpan keadaan (probe persisten O3).
pub trait Pending: Send {
    fn pending(&mut self) -> BoxFuture<'_, Result<u64, String>>;
}

/// [`wait_idle`] untuk probe berkeadaan: dua pembacaan nol berturut-turut berjarak [`JOBS_IDLE_GAP`].
pub async fn wait_idle_on(probe: &mut dyn Pending, deadline: Instant) -> Result<(), String> {
    let mut streak = 0;
    let mut last = 0;
    loop {
        match probe.pending().await {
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

/// Proses `redis-cli` persisten (O3, docs/m5/ci.md 7.4): satu `docker compose -p <proyek> exec -T redis-queue
/// redis-cli` dengan stdin/stdout pipa. Per probe satu baris `EVAL_RO "<JOBS_LUA>" 0` dikirim dan satu baris angka
/// dibaca (mode non-tty `redis-cli` membaca perintah per baris dan mencetak balasan mentah). `EVAL_RO` menjamin skrip
/// tidak bisa menulis (Redis 7.2 menolak perintah tulis di skrip baca saja).
pub struct PersistentProbe {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    lines: std::sync::mpsc::Receiver<String>,
    timeout: Duration,
}

impl PersistentProbe {
    /// Proses `program args…` dengan pipa; pembaca stdout di thread sendiri (baris dikirim lewat kanal).
    pub fn spawn(program: &str, args: &[&str], timeout: Duration) -> Result<Self, String> {
        use std::io::BufRead;
        use std::process::{Command, Stdio};
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("{program}: {e}"))?;
        let stdin = child.stdin.take().ok_or("stdin probe tidak ada")?;
        let stdout = child.stdout.take().ok_or("stdout probe tidak ada")?;
        let (tx, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            stdin,
            lines,
            timeout,
        })
    }

    /// `docker compose -p <project> exec -T redis-queue redis-cli`.
    pub fn docker(project: &str) -> Result<Self, String> {
        Self::spawn(
            "docker",
            &[
                "compose",
                "-p",
                project,
                "exec",
                "-T",
                "redis-queue",
                "redis-cli",
            ],
            DOCKER_TIMEOUT,
        )
    }

    /// Satu pembacaan (blocking; dipanggil lewat `spawn_blocking`).
    pub fn probe(&mut self) -> Result<u64, String> {
        use std::io::Write;
        let cmd = format!("EVAL_RO \"{JOBS_LUA}\" 0\n");
        self.stdin
            .write_all(cmd.as_bytes())
            .and_then(|()| self.stdin.flush())
            .map_err(|e| format!("probe persisten: tulis: {e}"))?;
        let line = match self.lines.recv_timeout(self.timeout) {
            Ok(l) => l,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                return Err(format!(
                    "probe persisten: tanpa balasan {} dtk",
                    self.timeout.as_secs_f64()
                ));
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                return Err("probe persisten: proses berhenti".to_owned());
            }
        };
        line.trim()
            .parse::<u64>()
            .map_err(|_| format!("probe persisten: balasan `{}`", line.trim()))
    }
}

impl Drop for PersistentProbe {
    fn drop(&mut self) {
        // Klien `docker`/`redis-cli` lokal milik proses ini (bukan container): dihentikan saat probe dibuang.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Pembuat proses probe persisten.
pub type SpawnProbe = Box<dyn Fn() -> Result<PersistentProbe, String> + Send>;
/// Probe cadangan satu kali baca (probe lama `docker compose exec … sh -c JOBS_SCRIPT`).
pub type FallbackProbe = Box<dyn Fn() -> BoxFuture<'static, Result<u64, String>> + Send>;

/// Probe antrean oracle O3: proses persisten (dibuat saat pertama dipakai), lalu probe lama bila proses gagal dibuat,
/// mati, atau macet melewati batas waktu. Sesudah gagal, probe lama dipakai sampai akhir run (dicatat di `notes`).
pub struct QueueProbe {
    spawn: SpawnProbe,
    fallback: FallbackProbe,
    child: Option<PersistentProbe>,
    failed: bool,
    /// Catatan jatuh ke probe lama (dicetak `main.rs` di akhir run).
    pub notes: Vec<String>,
    /// Jumlah pembacaan lewat proses persisten dan lewat probe lama.
    pub persistent_reads: u64,
    pub fallback_reads: u64,
}

impl QueueProbe {
    pub fn new(spawn: SpawnProbe, fallback: FallbackProbe) -> Self {
        Self {
            spawn,
            fallback,
            child: None,
            failed: false,
            notes: Vec::new(),
            persistent_reads: 0,
            fallback_reads: 0,
        }
    }

    /// Probe persisten `redis-queue` proyek compose oracle dengan cadangan [`pending_jobs`].
    pub fn docker(project: &str) -> Self {
        let p1 = project.to_owned();
        let p2 = project.to_owned();
        Self::new(
            Box::new(move || PersistentProbe::docker(&p1)),
            Box::new(move || {
                let p = p2.clone();
                Box::pin(async move { pending_jobs(&p).await })
            }),
        )
    }

    fn fail(&mut self, why: String) {
        let note = format!(
            "probe antrean persisten gagal ({why}); kembali ke probe docker exec lama (O3)"
        );
        eprintln!("karat-difftest: {note}");
        self.notes.push(note);
        self.failed = true;
        self.child = None;
    }
}

impl Pending for QueueProbe {
    fn pending(&mut self) -> BoxFuture<'_, Result<u64, String>> {
        Box::pin(async move {
            if !self.failed {
                if self.child.is_none() {
                    match (self.spawn)() {
                        Ok(c) => self.child = Some(c),
                        Err(e) => self.fail(e),
                    }
                }
                if let Some(mut child) = self.child.take() {
                    let res = tokio::task::spawn_blocking(move || {
                        let r = child.probe();
                        (child, r)
                    })
                    .await;
                    match res {
                        Ok((child, Ok(n))) => {
                            self.child = Some(child);
                            self.persistent_reads += 1;
                            return Ok(n);
                        }
                        Ok((_child, Err(e))) => self.fail(e),
                        Err(e) => self.fail(format!("thread probe: {e}")),
                    }
                }
            }
            self.fallback_reads += 1;
            (self.fallback)().await
        })
    }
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

/// Satu perintah baca berbalasan integer (`LLEN`, `ZCARD`) ke Redis `addr` lewat TCP (`redis_check` G2-fix-c). `addr`
/// sudah divalidasi pemanggil (`oe_redis_addr` untuk OE, `dbdiff::karat_redis_addr` untuk Karat).
pub async fn redis_int_tcp(addr: &str, args: &[&str]) -> Result<i64, String> {
    let mut c = resp::Conn::connect(addr).await?;
    c.int(args).await
}

/// Perintah baca yang diizinkan [`redis_int_compose`].
const READ_INT_COMMANDS: &[&str] = &["LLEN", "ZCARD"];

/// Satu perintah baca berbalasan integer ke `redis-cache` oracle hidup (`docker compose exec ... redis-cli`). Hanya
/// [`READ_INT_COMMANDS`]; argumen berisi kutip tunggal ditolak (argumen dikutip tunggal di `sh -c`). Pemanggil wajib
/// memastikan berada di dalam jendela oracle (M5-D18 h).
pub async fn redis_int_compose(project: &str, args: &[&str]) -> Result<i64, String> {
    match args.first() {
        Some(c) if READ_INT_COMMANDS.contains(c) => {}
        other => {
            return Err(format!(
                "redis-cache oracle: perintah {other:?} bukan perintah baca yang diizinkan"
            ));
        }
    }
    if let Some(a) = args.iter().find(|a| a.contains('\'')) {
        return Err(format!(
            "redis-cache oracle: argumen berisi kutip tunggal: {a}"
        ));
    }
    let quoted: Vec<String> = args.iter().map(|a| format!("'{a}'")).collect();
    let out = docker_exec(
        project,
        "redis-cache",
        &format!("redis-cli {}", quoted.join(" ")),
    )
    .await?;
    let t = out.trim();
    t.strip_prefix("(integer) ")
        .unwrap_or(t)
        .parse()
        .map_err(|_| format!("redis-cache oracle: balasan `{t}`"))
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

    fn sh_probe(script: &'static str, timeout_ms: u64) -> SpawnProbe {
        Box::new(move || {
            PersistentProbe::spawn("sh", &["-c", script], Duration::from_millis(timeout_ms))
        })
    }

    fn counting_fallback(n: Arc<AtomicU64>, value: u64) -> FallbackProbe {
        Box::new(move || {
            n.fetch_add(1, SeqCst);
            Box::pin(async move { Ok(value) })
        })
    }

    /// O3: proses persisten melayani banyak pembacaan tanpa probe lama; balasan dibaca per baris.
    #[tokio::test]
    async fn probe_persisten_membaca_per_baris() {
        let fb = Arc::new(AtomicU64::new(0));
        // Tiruan redis-cli: satu balasan per baris perintah (1, lalu 0 seterusnya).
        let mut p = QueueProbe::new(
            sh_probe(
                "i=0; while read l; do if [ $i -eq 0 ]; then echo 1; else echo 0; fi; i=1; done",
                5000,
            ),
            counting_fallback(fb.clone(), 9),
        );
        assert_eq!(p.pending().await.unwrap(), 1);
        assert_eq!(p.pending().await.unwrap(), 0);
        wait_idle_on(&mut p, Instant::now() + Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(p.persistent_reads, 4);
        assert_eq!(fb.load(SeqCst), 0);
        assert!(p.notes.is_empty());
    }

    /// O3: proses macet (tanpa balasan sampai batas waktu), mati, atau gagal dibuat jatuh ke probe lama, sekali catat,
    /// lalu probe lama dipakai sampai akhir run.
    #[tokio::test]
    async fn probe_persisten_macet_atau_mati_jatuh_ke_probe_lama() {
        for (script, why) in [("sleep 30", "tanpa balasan"), ("exit 0", "proses berhenti")] {
            let fb = Arc::new(AtomicU64::new(0));
            let mut p = QueueProbe::new(sh_probe(script, 300), counting_fallback(fb.clone(), 0));
            let t = Instant::now();
            assert_eq!(p.pending().await.unwrap(), 0);
            assert!(t.elapsed() < Duration::from_secs(5));
            assert_eq!(p.pending().await.unwrap(), 0);
            assert_eq!(fb.load(SeqCst), 2, "{why}");
            assert_eq!(p.notes.len(), 1);
            assert!(
                p.notes[0].contains(why) || why == "proses berhenti",
                "{:?}",
                p.notes
            );
        }
        let fb = Arc::new(AtomicU64::new(0));
        let mut p = QueueProbe::new(
            Box::new(|| {
                PersistentProbe::spawn("/tidak/ada/redis-cli", &[], Duration::from_secs(1))
            }),
            counting_fallback(fb.clone(), 3),
        );
        assert_eq!(p.pending().await.unwrap(), 3);
        assert_eq!(p.persistent_reads, 0);
        assert_eq!(p.notes.len(), 1);
        // Balasan galat Redis (bukan angka) juga jatuh ke probe lama.
        let fb = Arc::new(AtomicU64::new(0));
        let mut p = QueueProbe::new(
            sh_probe("while read l; do echo 'ERR unknown command'; done", 5000),
            counting_fallback(fb.clone(), 0),
        );
        assert_eq!(p.pending().await.unwrap(), 0);
        assert!(p.notes[0].contains("ERR unknown command"), "{:?}", p.notes);
    }

    /// Uji integrasi Redis OE (M5-D18 h butir 2): `KARAT_TEST_OE_REDIS=127.0.0.1:198NN` menunjuk Redis sementara KOSONG
    /// milik tahap (mis. `docker run --rm -p 127.0.0.1:19803:6379 redis:7.2 timeout 300 redis-server`). Probe `EVAL_RO`
    /// menghitung list `rq:queue:*` dan zset `rq:wip:*` saja; flush OE menghapus semua kunci selain `rq:*`. Tanpa env
    /// dilewati. Menolak Redis yang tidak kosong supaya tidak pernah menghapus data lain.
    #[tokio::test]
    async fn redis_oe_tcp_probe_dan_flush() {
        let Ok(raw) = std::env::var("KARAT_TEST_OE_REDIS") else {
            eprintln!("dilewati: KARAT_TEST_OE_REDIS tidak diset");
            return;
        };
        let addr = oe_redis_addr(&raw).unwrap();
        let mut c = resp::Conn::connect(&addr).await.unwrap();
        assert_eq!(
            c.int(&["DBSIZE"]).await.unwrap(),
            0,
            "Redis uji harus kosong"
        );
        assert_eq!(pending_jobs_tcp(&addr).await.unwrap(), 0);
        assert_eq!(
            c.int(&["RPUSH", "rq:queue:default", "j1", "j2"])
                .await
                .unwrap(),
            2
        );
        assert_eq!(
            c.int(&["ZADD", "rq:wip:default", "1", "j3"]).await.unwrap(),
            1
        );
        // Bukan antrean: string rq:job:* (TYPE hash/string) dan kunci cache site tidak dihitung.
        assert_eq!(
            c.int(&["HSET", "rq:job:j1", "status", "queued"])
                .await
                .unwrap(),
            1
        );
        assert_eq!(c.int(&["RPUSH", "oe_db|cache_list", "x"]).await.unwrap(), 1);
        assert_eq!(
            c.int(&["HSET", "oe_db|user_settings", "a", "b"])
                .await
                .unwrap(),
            1
        );
        assert_eq!(pending_jobs_tcp(&addr).await.unwrap(), 3);
        assert_eq!(flush_oe_cache(&addr).await.unwrap(), 2);
        assert_eq!(c.int(&["DBSIZE"]).await.unwrap(), 3);
        assert_eq!(pending_jobs_tcp(&addr).await.unwrap(), 3);
        assert_eq!(
            c.int(&["DEL", "rq:queue:default", "rq:wip:default", "rq:job:j1"])
                .await
                .unwrap(),
            3
        );
        assert_eq!(pending_jobs_tcp(&addr).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn backend_path_with_quote_is_rejected() {
        let r = read_backend_file("x", "/a'b").await;
        assert!(r.unwrap_err().contains("tidak valid"));
    }
}
