//! `karat-difftest parallel` (H9, docs/m3/plan.md M3-D13 butir 3, docs/m3/suite.md 2.5, docs/m3/naming.md 2.7).
//!
//! N insert serentak (`POST /api/resource/<DocType>`, satu koneksi TCP per request, semua task dilepas bersamaan)
//! ke satu kunci seri, lalu periksa hasilnya terhadap DB target. Upstream mengunci baris `tabSeries` dengan
//! `SELECT … FOR UPDATE` di transaksi request (`model/naming.py: getseries`), tanpa retry; 1020/1213 dijawab 500
//! `QueryDeadlockError` (`database/mariadb/database.py: is_deadlocked`) dan increment ikut di-rollback.
//!
//! | Varian | Auth | DocType, kunci | Gerbang |
//! | --- | --- | --- | --- |
//! | P1 | sesi Administrator | KT Series `KT-.####` (kunci ada) | N/N 2xx |
//! | P2 | sesi Administrator | KT Series `E2E-PAR-<uniq>-.####` (kunci baru) | dicatat |
//! | P3 | token `user_limited` | KT Submittable `KTS-.#####` | dicatat (oracle: sebagian 500 1020) |
//! | P4 | sesi `user_limited` | KT Submittable `KTS-.#####` | dicatat |
//!
//! Invarian yang selalu diperiksa (pelanggaran = exit 1 di semua varian): tidak ada nama ganda; nama sukses =
//! `{awal+1 … awal+sukses}` tanpa celah; `tabSeries.current` = awal + sukses; baris baru di DB = nama sukses.
//! Varian ini menulis counter seri bawaan (`KT-`, `KTS-`): terhadap oracle hanya di jendela CI berpemulihan.

use crate::http::{CookieJar, HttpRequest, Target, send};
use crate::scenario::default_password;
use serde_json::{Value, json};
use sqlx::mysql::MySqlConnection;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Varian uji paralel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Variant {
    P1,
    P2,
    P3,
    P4,
}

/// Cara autentikasi request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Auth {
    /// Login sekali (`/api/method/login`), semua request memakai cookie sesi yang sama.
    Session { user: String },
    /// `Authorization: token <key>:<secret>` (`auth.py: validate_auth_via_api_keys`).
    Token {
        user: String,
        key: String,
        secret: String,
    },
}

impl Auth {
    fn describe(&self) -> String {
        match self {
            Auth::Session { user } => format!("sesi {user}"),
            Auth::Token { user, .. } => format!("token {user}"),
        }
    }
}

/// Rencana satu varian.
#[derive(Debug, Clone)]
pub struct Plan {
    pub variant: Variant,
    pub doctype: String,
    pub auth: Auth,
    /// `naming_series` yang dikirim (`None`: bawaan DocType).
    pub naming_series: Option<String>,
    /// Kunci baris `tabSeries` (prefix sebelum `.###`).
    pub key: String,
    pub digits: usize,
    /// Judul dokumen ke-i: `<title_prefix><i>` (`e2e-par-<uniq>-`).
    pub title_prefix: String,
    /// Semua request wajib 2xx (gerbang P1).
    pub all_success: bool,
    /// Body satu insert pemanasan (tidak dihitung) sebelum `tabSeries` awal dibaca; `None` mematikannya
    /// (`DIFFTEST_PARALLEL_WARMUP=0`). Judulnya `e2e-parwarm-<uniq>` (di luar `title_prefix`); P2 memakai
    /// kunci lain `E2E-PARW-<uniq>-` supaya kunci P2 tetap baru. Alasannya: setelah skenario `isolation: reset`
    /// (FLUSHALL cache oracle, `PUBLISH all` Karat) request pertama memuat meta di dalam transaksi sebelum
    /// `getseries … FOR UPDATE`, sehingga oracle sendiri menjawab sebagian 500 `QueryDeadlockError` (1020,
    /// `innodb_snapshot_isolation`). Gerbang P1 mengukur keadaan tunak, sama dengan oracle bercache hangat.
    pub warmup: Option<Value>,
}

impl Variant {
    pub fn label(self) -> &'static str {
        match self {
            Variant::P1 => "P1",
            Variant::P2 => "P2",
            Variant::P3 => "P3",
            Variant::P4 => "P4",
        }
    }

    /// Rencana varian; `uniq` = penanda run (hanya digit), dipakai di judul dan kunci baru P2.
    pub fn plan(self, uniq: &str) -> Plan {
        let title_prefix = format!("e2e-par-{uniq}-");
        let admin = Auth::Session {
            user: "Administrator".into(),
        };
        match self {
            Variant::P1 => Plan {
                variant: self,
                doctype: "KT Series".into(),
                auth: admin,
                naming_series: Some("KT-.####".into()),
                key: "KT-".into(),
                digits: 4,
                title_prefix,
                all_success: true,
                warmup: Some(warmup_body(uniq, Some("KT-.####"))),
            },
            Variant::P2 => Plan {
                variant: self,
                doctype: "KT Series".into(),
                auth: admin,
                naming_series: Some(format!("E2E-PAR-{uniq}-.####")),
                key: format!("E2E-PAR-{uniq}-"),
                digits: 4,
                title_prefix,
                all_success: false,
                warmup: Some(warmup_body(uniq, Some(&format!("E2E-PARW-{uniq}-.####")))),
            },
            Variant::P3 => Plan {
                variant: self,
                doctype: "KT Submittable".into(),
                auth: Auth::Token {
                    user: "user_limited@example.com".into(),
                    key: std::env::var("DIFFTEST_LIMITED_API_KEY")
                        .unwrap_or_else(|_| "ktlimitedkey001".into()),
                    secret: std::env::var("DIFFTEST_LIMITED_API_SECRET")
                        .unwrap_or_else(|_| "ktlimitedsec001".into()),
                },
                naming_series: None,
                key: "KTS-".into(),
                digits: 5,
                title_prefix,
                all_success: false,
                warmup: Some(warmup_body(uniq, None)),
            },
            Variant::P4 => Plan {
                variant: self,
                doctype: "KT Submittable".into(),
                auth: Auth::Session {
                    user: "user_limited@example.com".into(),
                },
                naming_series: None,
                key: "KTS-".into(),
                digits: 5,
                title_prefix,
                all_success: false,
                warmup: Some(warmup_body(uniq, None)),
            },
        }
    }
}

/// Body insert pemanasan: judul di luar `title_prefix` varian mana pun.
fn warmup_body(uniq: &str, naming_series: Option<&str>) -> Value {
    let mut b = json!({ "title": format!("e2e-parwarm-{uniq}") });
    if let (Some(ns), Some(o)) = (naming_series, b.as_object_mut()) {
        o.insert("naming_series".into(), json!(ns));
    }
    b
}

impl Plan {
    fn body(&self, i: usize) -> Value {
        let mut b = json!({ "title": format!("{}{i}", self.title_prefix) });
        if let (Some(ns), Some(o)) = (&self.naming_series, b.as_object_mut()) {
            o.insert("naming_series".into(), json!(ns));
        }
        b
    }

    fn table(&self) -> String {
        format!("tab{}", self.doctype)
    }
}

/// Hasil satu request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// Status HTTP, atau `None` bila gagal sebelum respons (koneksi, batas waktu).
    pub status: Option<u16>,
    /// `data.name` respons 2xx.
    pub name: Option<String>,
    /// `exc_type` respons gagal, atau pesan kegagalan koneksi.
    pub error: Option<String>,
}

impl Outcome {
    fn ok(&self) -> bool {
        self.status.is_some_and(|s| (200..300).contains(&s))
    }
}

/// Bahan penilaian: keadaan DB sebelum/sesudah dan hasil request.
#[derive(Debug, Clone, Default)]
pub struct Observed {
    /// Hasil insert pemanasan (`None`: tidak dijalankan). Tidak ikut dinilai.
    pub warmup: Option<Outcome>,
    /// `tabSeries.current` sebelum (`None`: kunci belum ada = 0), dibaca sesudah pemanasan.
    pub start: Option<i64>,
    pub end: Option<i64>,
    /// Nama dokumen berjudul `title_prefix*` di DB setelah uji.
    pub db_names: Vec<String>,
    pub outcomes: Vec<Outcome>,
    pub elapsed: Duration,
}

/// Penilaian satu varian.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Verdict {
    /// Pelanggaran invarian (nama ganda, celah, counter, baris DB).
    pub violations: Vec<String>,
    /// Kegagalan gerbang varian (P1: tidak semua 2xx).
    pub gate: Vec<String>,
    pub success: usize,
    /// Kegagalan per kelas: `"<status> <exc_type>"` → jumlah.
    pub failures: BTreeMap<String, usize>,
}

impl Verdict {
    pub fn ok(&self) -> bool {
        self.violations.is_empty() && self.gate.is_empty()
    }
}

/// Nilai hasil terhadap invarian dan gerbang varian.
pub fn judge(plan: &Plan, n: usize, o: &Observed) -> Verdict {
    let mut v = Verdict::default();
    let mut names: Vec<&str> = Vec::new();
    for out in &o.outcomes {
        if out.ok() {
            v.success += 1;
            match &out.name {
                Some(name) => names.push(name),
                None => v.violations.push("respons 2xx tanpa data.name".to_owned()),
            }
        } else {
            let class = format!(
                "{} {}",
                out.status.map_or_else(|| "-".to_owned(), |s| s.to_string()),
                out.error.as_deref().unwrap_or("?")
            );
            *v.failures.entry(class).or_default() += 1;
        }
    }
    let unique: BTreeSet<&str> = names.iter().copied().collect();
    if unique.len() != names.len() {
        let mut seen = BTreeSet::new();
        let dups: BTreeSet<&str> = names.iter().copied().filter(|n| !seen.insert(*n)).collect();
        v.violations.push(format!(
            "nama ganda: {}",
            dups.into_iter().collect::<Vec<_>>().join(", ")
        ));
    }
    let start = o.start.unwrap_or(0);
    let expected: BTreeSet<String> = (1..=v.success as i64)
        .map(|k| format!("{}{:0w$}", plan.key, start + k, w = plan.digits))
        .collect();
    let got: BTreeSet<String> = unique.iter().map(|s| (*s).to_owned()).collect();
    if got != expected {
        let missing: Vec<&String> = expected.difference(&got).collect();
        let extra: Vec<&String> = got.difference(&expected).collect();
        v.violations.push(format!(
            "nama sukses bukan {}{:0w$}..+{} tanpa celah: tidak ada {missing:?}, di luar urutan {extra:?}",
            plan.key,
            start + 1,
            v.success,
            w = plan.digits
        ));
    }
    let end = o.end.unwrap_or(0);
    if end != start + v.success as i64 {
        v.violations.push(format!(
            "tabSeries.current `{}` {} -> {} (harus {})",
            plan.key,
            start,
            end,
            start + v.success as i64
        ));
    }
    let db: BTreeSet<String> = o.db_names.iter().cloned().collect();
    // Satu baris DB per respons sukses: nama ganda di respons tidak boleh tertutup oleh satu baris.
    if db.len() != o.db_names.len() || o.db_names.len() != names.len() || db != got {
        v.violations.push(format!(
            "baris DB ({}) tidak sama dengan nama sukses ({})",
            o.db_names.len(),
            names.len()
        ));
    }
    if plan.all_success && v.success != n {
        v.gate.push(format!(
            "hanya {}/{n} request 2xx (gerbang: semua)",
            v.success
        ));
    }
    v
}

/// Laporan satu varian (dicetak `render`).
#[derive(Debug, Clone)]
pub struct Report {
    pub plan: Plan,
    pub target: String,
    pub n: usize,
    /// Batas request terbuka sekaligus (`--in-flight`), `None` = semua n serentak.
    pub in_flight: Option<usize>,
    pub observed: Observed,
    pub verdict: Verdict,
}

impl Report {
    pub fn render(&self) -> String {
        let p = &self.plan;
        let v = &self.verdict;
        let o = &self.observed;
        let mut s = String::new();
        let _ = writeln!(
            s,
            "parallel {} {}: {} `{}` (kunci `{}`), {}, n={}{}",
            p.variant.label(),
            self.target,
            p.doctype,
            p.naming_series.as_deref().unwrap_or("bawaan"),
            p.key,
            p.auth.describe(),
            self.n,
            self.in_flight.map_or_else(String::new, |k| format!(
                ", in-flight {}",
                workers(self.n, Some(k))
            ))
        );
        let fails = if v.failures.is_empty() {
            "-".to_owned()
        } else {
            v.failures
                .iter()
                .map(|(k, c)| format!("{c}x {k}"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let _ = writeln!(
            s,
            "  2xx {}/{}; gagal: {fails}; tabSeries.current {} -> {}; baris DB {}; {:.2} s",
            v.success,
            self.n,
            o.start.map_or_else(|| "-".to_owned(), |x| x.to_string()),
            o.end.map_or_else(|| "-".to_owned(), |x| x.to_string()),
            o.db_names.len(),
            o.elapsed.as_secs_f64()
        );
        if let Some(w) = &o.warmup {
            let _ = writeln!(
                s,
                "  pemanasan (tidak dihitung): {} {}",
                w.status.map_or_else(|| "-".to_owned(), |x| x.to_string()),
                w.name.as_deref().or(w.error.as_deref()).unwrap_or("?")
            );
        }
        for l in v.violations.iter().chain(&v.gate) {
            let _ = writeln!(s, "  PELANGGARAN: {l}");
        }
        let _ = writeln!(
            s,
            "  => {}",
            if v.ok() {
                "LULUS"
            } else if v.violations.is_empty() {
                "GAGAL (gerbang varian)"
            } else {
                "GAGAL (invarian)"
            }
        );
        s
    }
}

/// Jumlah task pengirim: `in_flight` (dibatasi 1..=n) atau n bila tidak dibatasi.
fn workers(n: usize, in_flight: Option<usize>) -> usize {
    in_flight.map_or(n, |k| k.clamp(1, n.max(1)))
}

/// Jalankan satu varian terhadap `target` (HTTP) dan `conn` (DB site target yang sama).
///
/// `in_flight` (K19): paling banyak sekian request terbuka sekaligus; request berikutnya dikirim begitu satu respons
/// diterima. Meniru antrean gunicorn oracle (`workers × threads` request diproses serentak, sisanya menunggu)
/// untuk target yang tidak membatasi request serentak (Karat: hanya pool DB yang dibatasi, K18). `None` = semua n
/// request dilepas bersamaan.
pub async fn run(
    plan: &Plan,
    target: &Target,
    conn: &mut MySqlConnection,
    n: usize,
    in_flight: Option<usize>,
    timeout: Duration,
) -> Result<Report, String> {
    let mut headers = vec![
        ("Accept".to_owned(), "application/json".to_owned()),
        ("Content-Type".to_owned(), "application/json".to_owned()),
    ];
    let mut jar = CookieJar::default();
    match &plan.auth {
        Auth::Session { user } => {
            login(target, &mut jar, user, timeout).await?;
            if let Some(c) = jar.header() {
                headers.push(("Cookie".into(), c));
            }
        }
        Auth::Token { key, secret, .. } => {
            headers.push(("Authorization".into(), format!("token {key}:{secret}")));
        }
    }
    let path = format!(
        "/api/resource/{}",
        crate::encode::request_target(&plan.doctype).trim_start_matches('/')
    );
    let warmup = match &plan.warmup {
        None => None,
        Some(body) => {
            let req = HttpRequest {
                method: "POST".into(),
                target: path.clone(),
                headers: headers.clone(),
                body: body.to_string().into_bytes(),
            };
            Some(outcome(send(target, &req, timeout).await))
        }
    };
    let start = series_current(conn, &plan.key).await?;
    let reqs: Arc<Vec<HttpRequest>> = Arc::new(
        (0..n)
            .map(|i| HttpRequest {
                method: "POST".into(),
                target: path.clone(),
                headers: headers.clone(),
                body: plan.body(i + 1).to_string().into_bytes(),
            })
            .collect(),
    );
    // Satu task per slot; tiap task mengambil request berikutnya sampai habis. Tanpa `in_flight` ada n task dengan
    // satu request masing-masing (semua dilepas bersamaan).
    let go = Arc::new(AtomicBool::new(false));
    let next = Arc::new(AtomicUsize::new(0));
    let mut tasks = Vec::new();
    for _ in 0..workers(n, in_flight) {
        let (target, go, next, reqs) = (target.clone(), go.clone(), next.clone(), reqs.clone());
        tasks.push(tokio::spawn(async move {
            while !go.load(Ordering::Acquire) {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            let mut done = Vec::new();
            loop {
                let i = next.fetch_add(1, Ordering::AcqRel);
                let Some(req) = reqs.get(i) else { break };
                done.push((i, outcome(send(&target, req, timeout).await)));
            }
            done
        }));
    }
    // Beri semua task kesempatan menunggu di gerbang, lalu lepas bersamaan.
    tokio::time::sleep(Duration::from_millis(50)).await;
    let t0 = Instant::now();
    go.store(true, Ordering::Release);
    let mut slots: Vec<Option<Outcome>> = vec![None; n];
    let mut task_err = None;
    for t in tasks {
        match t.await {
            Ok(done) => {
                for (i, o) in done {
                    if let Some(s) = slots.get_mut(i) {
                        *s = Some(o);
                    }
                }
            }
            Err(e) => task_err = Some(format!("task: {e}")),
        }
    }
    let outcomes: Vec<Outcome> = slots
        .into_iter()
        .map(|o| {
            o.unwrap_or_else(|| Outcome {
                status: None,
                name: None,
                error: Some(
                    task_err
                        .clone()
                        .unwrap_or_else(|| "task: tidak berjalan".into()),
                ),
            })
        })
        .collect();
    let elapsed = t0.elapsed();
    if matches!(plan.auth, Auth::Session { .. }) {
        logout(target, &jar, timeout).await;
    }
    let end = series_current(conn, &plan.key).await?;
    let db_names = names_like(conn, &plan.table(), &plan.title_prefix).await?;
    let observed = Observed {
        warmup,
        start,
        end,
        db_names,
        outcomes,
        elapsed,
    };
    let verdict = judge(plan, n, &observed);
    Ok(Report {
        plan: plan.clone(),
        target: format!("{} ({})", target.label, target.addr),
        n,
        in_flight,
        observed,
        verdict,
    })
}

fn outcome(r: Result<crate::http::HttpResponse, crate::http::HttpError>) -> Outcome {
    match r {
        Err(e) => Outcome {
            status: None,
            name: None,
            error: Some(e.to_string()),
        },
        Ok(resp) => {
            let body: Value = serde_json::from_slice(&resp.body).unwrap_or(Value::Null);
            let ok = (200..300).contains(&resp.status);
            Outcome {
                status: Some(resp.status),
                name: ok
                    .then(|| body.pointer("/data/name").and_then(Value::as_str))
                    .flatten()
                    .map(str::to_owned),
                error: (!ok).then(|| {
                    body.get("exc_type")
                        .and_then(Value::as_str)
                        .map_or_else(|| "?".to_owned(), str::to_owned)
                }),
            }
        }
    }
}

async fn series_current(conn: &mut MySqlConnection, key: &str) -> Result<Option<i64>, String> {
    let v: Option<Option<i64>> =
        sqlx::query_scalar("SELECT CAST(`current` AS SIGNED) FROM `tabSeries` WHERE `name` = ?")
            .bind(key)
            .fetch_optional(&mut *conn)
            .await
            .map_err(|e| format!("tabSeries: {e}"))?;
    Ok(v.flatten())
}

async fn names_like(
    conn: &mut MySqlConnection,
    table: &str,
    prefix: &str,
) -> Result<Vec<String>, String> {
    let q = crate::dbdiff::quote(table).map_err(|e| e.to_string())?;
    let like = format!(
        "{}%",
        prefix
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    );
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT `name` FROM {q} WHERE `title` LIKE ? ORDER BY `name`"
    )))
    .bind(like)
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| format!("{table}: {e}"))
}

async fn login(
    target: &Target,
    jar: &mut CookieJar,
    user: &str,
    timeout: Duration,
) -> Result<(), String> {
    let pwd = default_password(user).ok_or_else(|| format!("password `{user}` tidak diketahui"))?;
    let req = HttpRequest {
        method: "POST".into(),
        target: "/api/method/login".into(),
        headers: vec![
            ("Accept".into(), "application/json".into()),
            ("Content-Type".into(), "application/json".into()),
        ],
        body: json!({"usr": user, "pwd": pwd}).to_string().into_bytes(),
    };
    let resp = send(target, &req, timeout)
        .await
        .map_err(|e| format!("login {user}: {e}"))?;
    if resp.status != 200 {
        return Err(format!("login {user}: status {}", resp.status));
    }
    for (k, v) in &resp.headers {
        if k.eq_ignore_ascii_case("set-cookie") {
            jar.apply(v);
        }
    }
    Ok(())
}

async fn logout(target: &Target, jar: &CookieJar, timeout: Duration) {
    let Some(cookie) = jar.header() else {
        return;
    };
    let req = HttpRequest {
        method: "POST".into(),
        target: "/api/method/logout".into(),
        headers: vec![
            ("Accept".into(), "application/json".into()),
            ("Cookie".into(), cookie),
        ],
        body: Vec::new(),
    };
    let _ = send(target, &req, timeout).await;
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn ok(name: &str) -> Outcome {
        Outcome {
            status: Some(200),
            name: Some(name.into()),
            error: None,
        }
    }

    fn err(status: u16, exc: &str) -> Outcome {
        Outcome {
            status: Some(status),
            name: None,
            error: Some(exc.into()),
        }
    }

    fn observed(
        start: Option<i64>,
        end: Option<i64>,
        names: &[&str],
        outs: Vec<Outcome>,
    ) -> Observed {
        Observed {
            warmup: None,
            start,
            end,
            db_names: names.iter().map(|s| (*s).to_owned()).collect(),
            outcomes: outs,
            elapsed: Duration::from_millis(300),
        }
    }

    #[test]
    fn plans_match_m3_d13() {
        let p1 = Variant::P1.plan("17651800004201");
        assert_eq!(
            (p1.doctype.as_str(), p1.key.as_str(), p1.digits),
            ("KT Series", "KT-", 4)
        );
        assert!(p1.all_success);
        assert_eq!(
            p1.body(7),
            json!({"title": "e2e-par-17651800004201-7", "naming_series": "KT-.####"})
        );
        let p2 = Variant::P2.plan("9");
        assert_eq!(p2.key, "E2E-PAR-9-");
        assert_eq!(p2.naming_series.as_deref(), Some("E2E-PAR-9-.####"));
        let p3 = Variant::P3.plan("9");
        assert!(matches!(p3.auth, Auth::Token { .. }));
        assert_eq!(
            (p3.key.as_str(), p3.digits, p3.table().as_str()),
            ("KTS-", 5, "tabKT Submittable")
        );
        assert_eq!(p3.body(1), json!({"title": "e2e-par-9-1"}));
        assert!(
            matches!(Variant::P4.plan("9").auth, Auth::Session { ref user } if user == "user_limited@example.com")
        );
    }

    /// K19: tanpa `--in-flight` semua n dilepas bersamaan; dengan batas, jumlah task = batas (1..=n).
    #[test]
    fn in_flight_bounds_sender_tasks() {
        assert_eq!(workers(50, None), 50);
        assert_eq!(workers(50, Some(8)), 8);
        assert_eq!(workers(50, Some(80)), 50);
        assert_eq!(workers(50, Some(0)), 1);
        assert_eq!(workers(1, Some(8)), 1);
    }

    #[test]
    fn warmup_stays_outside_measured_titles_and_new_key() {
        let p1 = Variant::P1.plan("9");
        assert_eq!(
            p1.warmup,
            Some(json!({"title": "e2e-parwarm-9", "naming_series": "KT-.####"}))
        );
        // P2 menguji kunci baru: pemanasan tidak boleh membuat kunci `E2E-PAR-9-`.
        let p2 = Variant::P2.plan("9");
        assert_eq!(
            p2.warmup,
            Some(json!({"title": "e2e-parwarm-9", "naming_series": "E2E-PARW-9-.####"}))
        );
        for v in [Variant::P1, Variant::P2, Variant::P3, Variant::P4] {
            let p = v.plan("9");
            let w = p.warmup.as_ref().unwrap();
            let title = w["title"].as_str().unwrap();
            assert!(!title.starts_with(&p.title_prefix), "{title}");
        }
        let p2_series = p2.warmup.as_ref().unwrap()["naming_series"]
            .as_str()
            .unwrap();
        assert!(!p2_series.starts_with(&p2.key), "{p2_series}");
        assert_eq!(
            Variant::P3.plan("9").warmup,
            Some(json!({"title": "e2e-parwarm-9"}))
        );
    }

    #[test]
    fn p1_all_success_contiguous_passes() {
        let p = Variant::P1.plan("1");
        let o = observed(
            Some(2),
            Some(5),
            &["KT-0004", "KT-0003", "KT-0005"],
            vec![ok("KT-0005"), ok("KT-0003"), ok("KT-0004")],
        );
        let v = judge(&p, 3, &o);
        assert!(v.ok(), "{v:?}");
        assert_eq!(v.success, 3);
    }

    #[test]
    fn p1_gate_requires_all_2xx_but_invariants_hold() {
        let p = Variant::P1.plan("1");
        let o = observed(
            Some(2),
            Some(4),
            &["KT-0003", "KT-0004"],
            vec![ok("KT-0003"), err(500, "QueryDeadlockError"), ok("KT-0004")],
        );
        let v = judge(&p, 3, &o);
        assert!(v.violations.is_empty(), "{v:?}");
        assert_eq!(
            v.gate,
            vec!["hanya 2/3 request 2xx (gerbang: semua)".to_owned()]
        );
        assert_eq!(v.failures.get("500 QueryDeadlockError"), Some(&1));
        // P3 tidak bergerbang: kegagalan 1020 hanya dicatat.
        let p3 = Variant::P3.plan("1");
        let o = observed(
            Some(7),
            Some(8),
            &["KTS-00008"],
            vec![ok("KTS-00008"), err(500, "QueryDeadlockError")],
        );
        assert!(judge(&p3, 2, &o).ok());
    }

    #[test]
    fn duplicates_gaps_counter_and_rows_are_violations() {
        let p = Variant::P1.plan("1");
        let o = observed(
            Some(2),
            Some(4),
            &["KT-0003"],
            vec![ok("KT-0003"), ok("KT-0003")],
        );
        let v = judge(&p, 2, &o);
        let joined = v.violations.join("\n");
        assert!(joined.contains("nama ganda: KT-0003"), "{joined}");
        assert!(joined.contains("tanpa celah"), "{joined}");
        assert!(joined.contains("baris DB (1)"), "{joined}");
        // Celah: KT-0003, KT-0005; counter melompat.
        let o = observed(
            Some(2),
            Some(5),
            &["KT-0003", "KT-0005"],
            vec![ok("KT-0003"), ok("KT-0005")],
        );
        let v = judge(&p, 2, &o);
        assert!(
            v.violations
                .iter()
                .any(|l| l.contains("tidak ada [\"KT-0004\"]")),
            "{v:?}"
        );
        assert!(
            v.violations.iter().any(|l| l.contains("2 -> 5 (harus 4)")),
            "{v:?}"
        );
        // Kunci baru (P2): awal None = 0.
        let p2 = Variant::P2.plan("9");
        let o = observed(
            None,
            Some(2),
            &["E2E-PAR-9-0001", "E2E-PAR-9-0002"],
            vec![ok("E2E-PAR-9-0002"), ok("E2E-PAR-9-0001")],
        );
        assert!(judge(&p2, 2, &o).ok());
        // 2xx tanpa nama.
        let o = observed(
            None,
            Some(1),
            &[],
            vec![Outcome {
                status: Some(200),
                name: None,
                error: None,
            }],
        );
        assert!(
            judge(&p2, 1, &o)
                .violations
                .iter()
                .any(|l| l.contains("tanpa data.name"))
        );
    }

    #[test]
    fn outcome_reads_name_and_exc_type() {
        let r = crate::http::HttpResponse {
            status: 200,
            headers: vec![],
            body: br#"{"data":{"name":"KT-0003"}}"#.to_vec(),
            window: None,
        };
        assert_eq!(outcome(Ok(r)), ok("KT-0003"));
        let r = crate::http::HttpResponse {
            status: 500,
            headers: vec![],
            body: br#"{"exc_type":"QueryDeadlockError"}"#.to_vec(),
            window: None,
        };
        assert_eq!(outcome(Ok(r)), err(500, "QueryDeadlockError"));
        let r = crate::http::HttpResponse {
            status: 501,
            headers: vec![],
            body: b"x".to_vec(),
            window: None,
        };
        assert_eq!(outcome(Ok(r)), err(501, "?"));
    }
}
