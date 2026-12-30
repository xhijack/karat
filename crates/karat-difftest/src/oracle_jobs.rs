//! Read-only access to the oracle's RQ job queue and flushing the oracle's `redis-cache` (stage S4,
//! docs/m3/suite.md H5/H8).
//!
//! The oracle runs jobs after the commit (`frappe.enqueue(..., enqueue_after_commit=True)`, e.g.
//! `model/delete_doc.py: delete_dynamic_links`) in an RQ worker, so the writes of such a job only become visible
//! ±0.1-3 seconds after the response (gaps V12). The runner waits for an idle queue before `settle`, before the
//! final dbdiff checksum, and before the `isolation: reset` reset.
//!
//! All commands go through `docker compose -p <project> exec -T <service> sh -c …` with the timeout
//! [`DOCKER_TIMEOUT`]. The queue reader only uses read commands (`SCAN`, `TYPE`, `LLEN`, `ZCARD`).
//! [`flush_oracle_cache`] (`FLUSHALL` on `redis-cache`, the same as `scripts/harness.sh: restore_oracle`) is only
//! called by the runner when restoring the oracle is allowed (`DIFFTEST_RESET=all`, set by `scripts/difftest.sh`
//! when `DIFFTEST_RESTORE=all`) and, since M5 (M5-D18 h item 1), only inside an oracle window.
//!
//! Ephemeral oracle (OE, `scripts/oracle-sandbox.sh`, M5-D18 h item 2): one temporary Redis owned by the stage at
//! `127.0.0.1:208NN` for both cache and queue, accessed over TCP ([`pending_jobs_tcp`] `EVAL_RO`,
//! [`flush_oe_cache`] all keys except `rq:*`), without `docker compose`.

use std::sync::LazyLock;
use std::time::{Duration, Instant};

/// Timeout of one `docker compose exec` command.
pub const DOCKER_TIMEOUT: Duration = Duration::from_secs(15);

/// Pause between two readings of the queue; idle means two zero readings in a row.
pub const JOBS_IDLE_GAP: Duration = Duration::from_millis(200);

/// Pause between readings of the oracle's web connections ([`web_idle`]).
pub const WEB_IDLE_GAP: Duration = Duration::from_millis(20);

/// Gap between two readings of the oracle's web connections before a step that can write (K-M6-139). Short, because it
/// applies to thousands of steps and the work after a normal response takes a few milliseconds.
pub const STEP_WEB_GAP: Duration = Duration::from_millis(2);

/// How long a step that can write waits for connections that may belong to a job when the job queue is not empty
/// (K-M6-139).
pub const STEP_JOB_CAP: Duration = Duration::from_secs(2);

/// Gap between two readings of the job queue before a step of a `ddl: true` scenario that can write (K-M6-146).
pub const STEP_JOB_GAP: Duration = Duration::from_millis(50);

/// An oracle web connection asleep for this long was abandoned by its request, not still working
/// ([`crate::db::busy_connections`]). A running request pauses only a few milliseconds between queries.
pub const WEB_ABANDONED: Duration = Duration::from_secs(2);

/// Default oracle compose project (`oracle/compose.yaml`, `make oracle-up`).
pub const DEFAULT_ORACLE_COMPOSE: &str = "karat-oracle";

/// Number of oracle RQ jobs that are not finished: the length of the lists `rq:queue:*` (including `…:intermediate`
/// of RQ 2.x) and the members of `rq:wip:*` (StartedJobRegistry). When both are empty, the `rq:job:*` that are
/// still `queued`: the multi-queue `BLPOP` of RQ 2.6 takes a job out before `prepare_job_execution` records it, and
/// on a busy host that gap is longer than [`JOBS_IDLE_GAP`] (K-M6-122). Read commands only.
pub const JOBS_SCRIPT: &str = r#"n=0
for k in $(redis-cli --scan --pattern 'rq:queue:*'); do
  [ "$(redis-cli type "$k")" = list ] && n=$((n + $(redis-cli llen "$k")))
done
for k in $(redis-cli --scan --pattern 'rq:wip:*'); do
  [ "$(redis-cli type "$k")" = zset ] && n=$((n + $(redis-cli zcard "$k")))
done
if [ "$n" = 0 ]; then
  for k in $(redis-cli --scan --pattern 'rq:job:*'); do
    [ "$(redis-cli type "$k")" = hash ] && [ "$(redis-cli hget "$k" status)" = queued ] && n=$((n + 1))
  done
fi
echo "$n""#;

/// Number of pending jobs in the oracle's `redis-queue` (one reading).
pub async fn pending_jobs(project: &str) -> Result<u64, String> {
    let out = docker_exec(project, "redis-queue", JOBS_SCRIPT).await?;
    out.trim()
        .parse::<u64>()
        .map_err(|_| format!("queue reader output is not a number: {out:?}"))
}

/// A boxed future (`Box`, without the `futures` dependency).
type BoxFuture<'a, T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

/// A reading of the number of pending jobs that keeps state (persistent probe O3).
pub trait Pending: Send {
    fn pending(&mut self) -> BoxFuture<'_, Result<u64, String>>;
}

/// [`wait_idle`] for a stateful probe: two zero readings in a row, [`JOBS_IDLE_GAP`] apart.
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
                "oracle_jobs_idle: oracle job queue not idle when the timeout expired ({last} jobs)"
            ));
        }
        tokio::time::sleep(JOBS_IDLE_GAP).await;
    }
}

/// Persistent `redis-cli` process (O3, docs/m5/ci.md 7.4): one
/// `docker compose -p <project> exec -T redis-queue redis-cli` with piped stdin/stdout. Each probe sends one line
/// `EVAL_RO "<JOBS_LUA>" 0` and reads one line with a number (in non-tty mode `redis-cli` reads one command per
/// line and prints the raw reply). `EVAL_RO` guarantees that the script cannot write (Redis 7.2 rejects write
/// commands in a read-only script).
pub struct PersistentProbe {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    lines: std::sync::mpsc::Receiver<String>,
    timeout: Duration,
}

impl PersistentProbe {
    /// The process `program args…` with pipes; stdout is read in its own thread (lines are sent over a channel).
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
        let stdin = child.stdin.take().ok_or("probe stdin is missing")?;
        let stdout = child.stdout.take().ok_or("probe stdout is missing")?;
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

    /// One reading (blocking; called through `spawn_blocking`).
    pub fn probe(&mut self) -> Result<u64, String> {
        use std::io::Write;
        let cmd = format!("EVAL_RO \"{JOBS_LUA}\" 0\n");
        self.stdin
            .write_all(cmd.as_bytes())
            .and_then(|()| self.stdin.flush())
            .map_err(|e| format!("persistent probe: write: {e}"))?;
        let line = match self.lines.recv_timeout(self.timeout) {
            Ok(l) => l,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                return Err(format!(
                    "persistent probe: no reply for {} s",
                    self.timeout.as_secs_f64()
                ));
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                return Err("persistent probe: process stopped".to_owned());
            }
        };
        line.trim()
            .parse::<u64>()
            .map_err(|_| format!("persistent probe: reply `{}`", line.trim()))
    }
}

impl Drop for PersistentProbe {
    fn drop(&mut self) {
        // The local `docker`/`redis-cli` client that belongs to this process (not a container): stopped when the probe
        // is dropped.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Creates the persistent probe process.
pub type SpawnProbe = Box<dyn Fn() -> Result<PersistentProbe, String> + Send>;
/// Fallback probe with a single reading (the old probe `docker compose exec … sh -c JOBS_SCRIPT`).
pub type FallbackProbe = Box<dyn Fn() -> BoxFuture<'static, Result<u64, String>> + Send>;

/// Oracle queue probe O3: the persistent process (created on first use), then the old probe when the process cannot
/// be created, dies, or hangs past the timeout. After a failure the old probe is used until the end of the run
/// (recorded in `notes`).
pub struct QueueProbe {
    spawn: SpawnProbe,
    fallback: FallbackProbe,
    child: Option<PersistentProbe>,
    failed: bool,
    /// Notes about falling back to the old probe (printed by `main.rs` at the end of the run).
    pub notes: Vec<String>,
    /// Number of readings through the persistent process and through the old probe.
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

    /// Persistent probe of `redis-queue` in the oracle compose project, with the fallback [`pending_jobs`].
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
            "persistent queue probe failed ({why}); falling back to the old docker exec probe (O3)"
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

/// Waits until `probe` reads zero twice in a row ([`JOBS_IDLE_GAP`] apart) or `deadline` passes.
/// `probe` returns the number of pending jobs.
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
                "oracle_jobs_idle: oracle job queue not idle when the timeout expired ({last} jobs)"
            ));
        }
        tokio::time::sleep(JOBS_IDLE_GAP).await;
    }
}

/// Judges one reading of `n` oracle web connections (K-M6-134): `true` = all requests, including the work after
/// their response, are finished. One zero reading is enough: a request's connection is open from before its
/// response is sent until after `after_response` ([`crate::db::busy_connections`]). When `deadline` passes with
/// connections left = error.
pub fn web_idle(n: usize, deadline: Instant) -> Result<bool, String> {
    if n == 0 {
        return Ok(true);
    }
    if Instant::now() >= deadline {
        return Err(format!(
            "oracle_web_idle: {n} oracle DB connections still open when the timeout expired (work after the response)"
        ));
    }
    Ok(false)
}

/// `FLUSHALL` on the oracle's `redis-cache`: sessions, `user_settings`, the document/meta cache, and the workers'
/// `ClientCache` (through `CLIENT TRACKING`) are emptied too (suite.md 2.3 option C). **Ends all oracle sessions**:
/// only inside a restore window; outside a window it is rejected without running anything (M5-D18 h item 1).
pub async fn flush_oracle_cache(project: &str) -> Result<(), String> {
    if !crate::fsrestore::inside_oracle_window() {
        return Err(format!(
            "NOT-RUN: FLUSHALL on redis-cache of project `{project}` outside the oracle window (M5-D18 h)"
        ));
    }
    let out = docker_exec(project, "redis-cache", "redis-cli FLUSHALL").await?;
    if out.trim() == "OK" {
        Ok(())
    } else {
        Err(format!("FLUSHALL on oracle redis-cache: {:?}", out.trim()))
    }
}

/// Ports of one OE service according to M6-D6: the range for stages, gates, reviewers, and verifiers plus the two
/// exact CI ports (OE-1 lane O9, OE-2 `backup-rt`). Other ports are rejected so that the live oracle (8020, 16398),
/// other services on the host (6320, 6379, 6380, 11000, 13000), and the Karat processes (`203NN`/`204NN`,
/// 20090-20094) are never the target of an OE run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OePorts {
    /// Lower bound of the range (inclusive).
    pub min: u16,
    /// Upper bound of the range (inclusive).
    pub max: u16,
    /// CI ports outside the range.
    pub ci: [u16; 2],
}

impl OePorts {
    /// `port` belongs to an OE for this service.
    pub fn contains(&self, port: u16) -> bool {
        (self.min..=self.max).contains(&port) || self.ci.contains(&port)
    }
}

impl std::fmt::Display for OePorts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}-{}, {}, {}",
            self.min, self.max, self.ci[0], self.ci[1]
        )
    }
}

/// OE HTTP (M6-D6: stage `207NN`, gate `2075N`, reviewer/verifier `2076L`); the same as the TS guard
/// `e2e/tests/target-kind.ts` (`OE_HTTP_PORTS`).
pub const OE_HTTP_PORTS: OePorts = OePorts {
    min: 20700,
    max: 20799,
    ci: [20080, 20095],
};

/// OE Redis (M6-D6: stage `208NN`, gate `2085N`, reviewer/verifier `2086L`).
pub const OE_REDIS_PORTS: OePorts = OePorts {
    min: 20800,
    max: 20899,
    ci: [20081, 20096],
};

/// OE socket.io (M6-D6: stage `209NN`, gate `2095N`, reviewer/verifier `2096L`).
pub const OE_SOCKETIO_PORTS: OePorts = OePorts {
    min: 20900,
    max: 20999,
    ci: [20082, 20097],
};

/// Name patterns of the oracle-side DBs that `scripts/oracle-sandbox.sh` creates (`sandbox_check_db`, M6-D7): the
/// OE DBs of stages, gates, reviewers, and verifiers, then the DBs of the CI lanes.
const OE_DB_PATTERNS: [&str; 2] = [
    "^karat_m6(s|g|r|v)[0-9]{2}_(oe|fx|nsref|a[0-9][a-z]*)$",
    "^karat_citest_(a5[a-z]+|m6[a-z0-9]+)$",
];

/// OE DB names that the runner accepts ([`OE_DB_PATTERNS`]). The live oracle DB (`_<hex>` made by
/// `bench new-site`), the main CI DB `karat_citest`, the Karat DBs (`karat_m6sNN`, `karat_dev`, `karat_difftest`,
/// `karat_uji`), and the pristine DBs never match.
pub fn is_oe_db_name(db: &str) -> bool {
    static RE: LazyLock<Option<regex::RegexSet>> =
        LazyLock::new(|| regex::RegexSet::new(OE_DB_PATTERNS).ok());
    RE.as_ref().is_some_and(|re| re.is_match(db))
}

/// OE Redis address from `DIFFTEST_ORACLE_REDIS` (`127.0.0.1:208NN` or `localhost:208NN`, with an optional
/// `redis://` prefix): a local host and a port in [`OE_REDIS_PORTS`], so that the Redis of the live oracle, Karat's
/// Redis 6320, and the Redis of other services (6379, 6380, 11000, 13000) are never the target of a flush.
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
        .map_err(|_| format!("DIFFTEST_ORACLE_REDIS `{value}`: port is not a number"))?;
    if !matches!(host, "127.0.0.1" | "localhost") {
        return Err(format!(
            "DIFFTEST_ORACLE_REDIS `{value}`: only 127.0.0.1 (the stage's own OE Redis, M5-D18)"
        ));
    }
    if !OE_REDIS_PORTS.contains(port) {
        return Err(format!(
            "DIFFTEST_ORACLE_REDIS `{value}`: port outside {OE_REDIS_PORTS} (OE Redis M6-D6; the live oracle and Karat Redis are refused)"
        ));
    }
    Ok(format!("127.0.0.1:{port}"))
}

/// Read-only Lua: the content of [`JOBS_SCRIPT`] in one `EVAL_RO` (Redis 7 rejects write commands in an `EVAL_RO`
/// script).
pub const JOBS_LUA: &str = "local n=0 for _,p in ipairs({{'rq:queue:*','list','LLEN'},{'rq:wip:*','zset','ZCARD'}}) do local c='0' repeat local r=redis.call('SCAN',c,'MATCH',p[1],'COUNT',1000) c=r[1] for _,k in ipairs(r[2]) do if redis.call('TYPE',k)['ok']==p[2] then n=n+redis.call(p[3],k) end end until c=='0' end if n==0 then local c='0' repeat local r=redis.call('SCAN',c,'MATCH','rq:job:*','COUNT',1000) c=r[1] for _,k in ipairs(r[2]) do if redis.call('TYPE',k)['ok']=='hash' and redis.call('HGET',k,'status')=='queued' then n=n+1 end end until c=='0' end return n";

/// Number of pending jobs in the OE Redis over TCP (`EVAL_RO` [`JOBS_LUA`]); `addr` comes from [`oe_redis_addr`].
pub async fn pending_jobs_tcp(addr: &str) -> Result<u64, String> {
    let mut c = resp::Conn::connect(addr).await?;
    let n = c.int(&["EVAL_RO", JOBS_LUA, "0"]).await?;
    u64::try_from(n).map_err(|_| format!("redis {addr}: negative job count {n}"))
}

/// Lua: deletes all keys except the RQ queue (`rq:*`), the equivalent of `FLUSHALL` on the live oracle's
/// `redis-cache` when the OE's cache and queue share one Redis. Returns the number of deleted keys.
const OE_FLUSH_LUA: &str = "local n=0 local c='0' repeat local r=redis.call('SCAN',c,'COUNT',1000) c=r[1] for _,k in ipairs(r[2]) do if string.sub(k,1,3)~='rq:' then redis.call('UNLINK',k) n=n+1 end end until c=='0' return n";

/// Flushes the OE cache ([`OE_FLUSH_LUA`]) over TCP; `addr` is validated again with [`oe_redis_addr`].
pub async fn flush_oe_cache(addr: &str) -> Result<i64, String> {
    let addr = oe_redis_addr(addr)?;
    let mut c = resp::Conn::connect(&addr).await?;
    c.int(&["EVAL", OE_FLUSH_LUA, "0"]).await
}

/// One read command with an integer reply (`LLEN`, `ZCARD`) to the Redis `addr` over TCP (`redis_check` G2-fix-c).
/// `addr` is already validated by the caller (`oe_redis_addr` for an OE, `dbdiff::karat_redis_addr` for Karat).
pub async fn redis_int_tcp(addr: &str, args: &[&str]) -> Result<i64, String> {
    let mut c = resp::Conn::connect(addr).await?;
    c.int(args).await
}

/// Read commands that [`redis_int_compose`] allows.
const READ_INT_COMMANDS: &[&str] = &["LLEN", "ZCARD"];

/// One read command with an integer reply to the live oracle's `redis-cache` (`docker compose exec ... redis-cli`).
/// Only [`READ_INT_COMMANDS`]; an argument with a single quote is rejected (arguments are single-quoted in
/// `sh -c`). The caller must make sure that it runs inside an oracle window (M5-D18 h).
pub async fn redis_int_compose(project: &str, args: &[&str]) -> Result<i64, String> {
    match args.first() {
        Some(c) if READ_INT_COMMANDS.contains(c) => {}
        other => {
            return Err(format!(
                "oracle redis-cache: command {other:?} is not an allowed read command"
            ));
        }
    }
    if let Some(a) = args.iter().find(|a| a.contains('\'')) {
        return Err(format!(
            "oracle redis-cache: argument contains a single quote: {a}"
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
        .map_err(|_| format!("oracle redis-cache: reply `{t}`"))
}

/// Minimal RESP2 client (the pattern of the `resp` module in `dbdiff.rs`, no new Redis dependency; only the tokio
/// feature `net`).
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
                .map_err(|_| format!("redis {addr}: connection timed out"))?
                .map_err(|e| format!("redis {addr}: {e}"))?;
            Ok(Self { s, buf: Vec::new() })
        }

        /// Sends a command and expects an integer reply.
        pub async fn int(&mut self, args: &[&str]) -> Result<i64, String> {
            let mut out = format!("*{}\r\n", args.len()).into_bytes();
            for a in args {
                out.extend_from_slice(format!("${}\r\n", a.len()).as_bytes());
                out.extend_from_slice(a.as_bytes());
                out.extend_from_slice(b"\r\n");
            }
            tokio::time::timeout(TIMEOUT, self.write_all(&out))
                .await
                .map_err(|_| "redis: send timed out".to_owned())??;
            let line = tokio::time::timeout(TIMEOUT, self.line())
                .await
                .map_err(|_| "redis: reply timed out".to_owned())??;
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
                    Ok(0) => return Err("redis: connection closed".to_owned()),
                    Ok(n) => self.buf.extend_from_slice(&tmp[..n]),
                    Err(e) if e.kind() == WouldBlock => {}
                    Err(e) => return Err(format!("redis: {e}")),
                }
            }
        }
    }
}

/// RESP2 integer reply (`:n`) or an error (`-ERR …`).
fn parse_int_reply(line: &str) -> Result<i64, String> {
    match line.split_at_checked(1) {
        Some((":", n)) => n
            .trim()
            .parse()
            .map_err(|_| format!("redis: reply `{line}`")),
        Some(("-", e)) => Err(format!("redis: {e}")),
        _ => Err(format!("redis: unexpected reply `{line}`")),
    }
}

/// Content of a file in the oracle's `backend` container (read-only), e.g. `site_config.json` for `encryption_key`.
pub async fn read_backend_file(project: &str, path: &str) -> Result<String, String> {
    if path.contains('\'') {
        return Err(format!("invalid path: {path}"));
    }
    docker_exec(project, "backend", &format!("cat '{path}'")).await
}

/// `docker compose -p <project> exec -T <service> sh -c <script>`, limited by [`DOCKER_TIMEOUT`].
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
                    // The local `docker` client process (not a container): stopped so that the runner does not hang.
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "docker: timed out after {} s",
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
        // 1, 0, 2, 0, 0: idle only after two zeros in a row (the 5th reading).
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
                .contains("not idle when the timeout expired (3 jobs)")
        );
        let r = wait_idle(
            || async { Err("docker: not found".to_owned()) },
            Instant::now() + Duration::from_secs(5),
        )
        .await;
        assert_eq!(r.unwrap_err(), "oracle_jobs_idle: docker: not found");
    }

    /// Ports that are forbidden for any OE service: the host's Redis (Karat 6320, other services), the live oracle and
    /// the old Karat 8020-8025, 16398, the Karat M6 processes `203NN`/`204NN`, the CI ports of Karat and the sink, and
    /// the M5 OE range.
    const FORBIDDEN_OE_PORTS: [u16; 27] = [
        80, 6320, 6379, 6380, 8020, 8021, 8022, 8023, 8024, 8025, 11000, 13000, 16398, 19703,
        19803, 19903, 20083, 20084, 20090, 20094, 20241, 20303, 20399, 20403, 20499, 20699, 21000,
    ];

    /// M6-D6: the service ranges do not overlap, the CI ports are exact, and all forbidden ports are rejected.
    #[test]
    fn oe_ports_per_service() {
        for (ports, ok, bad) in [
            (
                OE_HTTP_PORTS,
                [20700, 20703, 20751, 20761, 20799, 20080, 20095],
                [20800, 20081, 20082, 20096],
            ),
            (
                OE_REDIS_PORTS,
                [20800, 20803, 20851, 20861, 20899, 20081, 20096],
                [20799, 20900, 20080, 20097],
            ),
            (
                OE_SOCKETIO_PORTS,
                [20900, 20903, 20951, 20961, 20999, 20082, 20097],
                [20899, 20081, 20095, 20098],
            ),
        ] {
            for p in ok {
                assert!(ports.contains(p), "{ports}: {p}");
            }
            for p in bad.iter().chain(&FORBIDDEN_OE_PORTS) {
                assert!(!ports.contains(*p), "{ports}: {p}");
            }
        }
    }

    /// M6-D7: the OE DB names equal the ones that `oracle-sandbox.sh` creates; the live oracle DB, the Karat DBs, and
    /// the main CI DB are rejected.
    #[test]
    fn oe_db_names() {
        for ok in [
            "karat_m6s03_oe",
            "karat_m6g01_oe",
            "karat_m6r12_oe",
            "karat_m6v31_oe",
            "karat_m6s07_nsref",
            "karat_m6s16_a6a",
            "karat_citest_m6oe",
            "karat_citest_m6ns",
            "karat_citest_a5rt",
        ] {
            assert!(is_oe_db_name(ok), "{ok}");
        }
        for bad in [
            "",
            "_3e181f3821d6dfc2",
            "karat_citest",
            "karat_citest_",
            "karat_citest_x",
            "karat_dev",
            "karat_difftest",
            "karat_pristine",
            "karat_uji",
            "karat_m5s03_oe",
            "karat_m6s03",
            "karat_m6s3_oe",
            "karat_m6x03_oe",
            "karat_m6s123_oe",
            "karat_m6s03_oe2",
            "karat_m6s03_oe\n",
            "xkarat_m6s03_oe",
        ] {
            assert!(!is_oe_db_name(bad), "{bad:?}");
        }
        // The same patterns as the script that creates those DBs.
        let sh = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../scripts/oracle-sandbox.sh"
        );
        let sh = std::fs::read_to_string(sh).unwrap();
        for p in OE_DB_PATTERNS {
            assert!(
                sh.contains(p),
                "pattern {p} is not in scripts/oracle-sandbox.sh"
            );
        }
    }

    /// M5-D18 h item 2, M6-D6: only a local OE Redis in 208NN or a CI OE port; the Redis of Karat, the oracle, and
    /// other services is rejected.
    #[test]
    fn oe_redis_address() {
        for (val, want) in [
            ("127.0.0.1:20803", "127.0.0.1:20803"),
            ("redis://localhost:20899/", "127.0.0.1:20899"),
            ("127.0.0.1:20081", "127.0.0.1:20081"),
            ("localhost:20096", "127.0.0.1:20096"),
        ] {
            assert_eq!(oe_redis_addr(val).unwrap(), want, "{val}");
        }
        for port in FORBIDDEN_OE_PORTS {
            let e = oe_redis_addr(&format!("127.0.0.1:{port}")).unwrap_err();
            assert!(
                e.contains("outside 20800-20899, 20081, 20096"),
                "{port}: {e}"
            );
        }
        for bad in [
            "0.0.0.0:20803",
            "x",
            "1.2.3.4:20803",
            "oracle.localhost:20803",
            "[::1]:20803",
            "127.0.0.1:",
        ] {
            assert!(oe_redis_addr(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn resp_integer_reply() {
        assert_eq!(parse_int_reply(":12").unwrap(), 12);
        assert!(parse_int_reply("-ERR x").unwrap_err().contains("ERR x"));
        assert!(parse_int_reply("+OK").is_err());
    }

    #[tokio::test]
    async fn live_oracle_flush_outside_window_rejected() {
        // Without KARAT_ORACLE_WINDOW (a test never carries the token): rejected before `docker compose` runs.
        if std::env::var_os("KARAT_ORACLE_WINDOW").is_none() {
            let e = flush_oracle_cache("karat-oracle").await.unwrap_err();
            assert!(e.starts_with("NOT-RUN"), "{e}");
        }
        // The OE flush rejects an address outside the M6-D6 port table before connecting. The test uses an ephemeral
        // port that was just released (nobody listens on it), never a real Redis: if the port check got lost, this test
        // would empty it. The rejection of 6320, 6379, 6380, 11000, and 13000 is tested through the pure function in
        // `oe_redis_address`.
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|l| l.local_addr())
            .unwrap()
            .port();
        assert!(!OE_REDIS_PORTS.contains(port), "{port}");
        let e = flush_oe_cache(&format!("127.0.0.1:{port}"))
            .await
            .unwrap_err();
        assert!(e.contains("outside 20800-20899"), "{e}");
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

    /// O3: the persistent process serves many readings without the old probe; replies are read line by line.
    #[tokio::test]
    async fn persistent_probe_reads_line_by_line() {
        let fb = Arc::new(AtomicU64::new(0));
        // Fake redis-cli: one reply per command line (1, then 0 from there on).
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

    /// O3: a process that hangs (no reply until the timeout), dies, or cannot be created falls back to the old probe,
    /// with one note, and the old probe is then used until the end of the run.
    #[tokio::test]
    async fn stuck_or_dead_persistent_probe_falls_back_to_old_probe() {
        for (script, why) in [("sleep 30", "no reply"), ("exit 0", "process stopped")] {
            let fb = Arc::new(AtomicU64::new(0));
            let mut p = QueueProbe::new(sh_probe(script, 300), counting_fallback(fb.clone(), 0));
            let t = Instant::now();
            assert_eq!(p.pending().await.unwrap(), 0);
            assert!(t.elapsed() < Duration::from_secs(5));
            assert_eq!(p.pending().await.unwrap(), 0);
            assert_eq!(fb.load(SeqCst), 2, "{why}");
            assert_eq!(p.notes.len(), 1);
            assert!(
                p.notes[0].contains(why) || why == "process stopped",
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
        // A Redis error reply (not a number) also falls back to the old probe.
        let fb = Arc::new(AtomicU64::new(0));
        let mut p = QueueProbe::new(
            sh_probe("while read l; do echo 'ERR unknown command'; done", 5000),
            counting_fallback(fb.clone(), 0),
        );
        assert_eq!(p.pending().await.unwrap(), 0);
        assert!(p.notes[0].contains("ERR unknown command"), "{:?}", p.notes);
    }

    /// Integration test of the OE Redis (M5-D18 h item 2): `KARAT_TEST_OE_REDIS=127.0.0.1:208NN` points to an EMPTY
    /// temporary Redis owned by the stage (e.g. `docker run --rm -p 127.0.0.1:20803:6379 redis:7.2 timeout 300
    /// redis-server`). The `EVAL_RO` probe counts the lists `rq:queue:*`, the zsets `rq:wip:*`, and `queued` jobs that
    /// are in neither; the OE flush deletes all keys except `rq:*`. Skipped without the env variable. Rejects a Redis
    /// that is not empty so that it never deletes other data.
    #[tokio::test]
    async fn oe_redis_tcp_probe_and_flush() {
        let Ok(raw) = std::env::var("KARAT_TEST_OE_REDIS") else {
            eprintln!("skipped: KARAT_TEST_OE_REDIS is not set");
            return;
        };
        let addr = oe_redis_addr(&raw).unwrap();
        let mut c = resp::Conn::connect(&addr).await.unwrap();
        assert_eq!(
            c.int(&["DBSIZE"]).await.unwrap(),
            0,
            "the test Redis must be empty"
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
        // A job that is still in the queue is not counted twice; the site's cache keys are not a queue.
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
        // Taken out of the queue but not yet recorded as running, then finished.
        assert_eq!(
            c.int(&["DEL", "rq:queue:default", "rq:wip:default"])
                .await
                .unwrap(),
            2
        );
        assert_eq!(pending_jobs_tcp(&addr).await.unwrap(), 1);
        assert_eq!(
            c.int(&["HSET", "rq:job:j1", "status", "finished"])
                .await
                .unwrap(),
            0
        );
        assert_eq!(pending_jobs_tcp(&addr).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn backend_path_with_quote_is_rejected() {
        let r = read_backend_file("x", "/a'b").await;
        assert!(r.unwrap_err().contains("invalid"));
    }
}
