//! Menjalankan satu skenario di kedua sisi dan membandingkan hasilnya per langkah.
//!
//! Urutan per langkah: render request per sisi (variabel sisi itu), kirim ke sisi A lalu
//! sisi B (serial, tidak paralel: login paralel Administrator bisa 500 di oracle), terapkan
//! `Set-Cookie` ke jar, ambil `capture`, masker, normalisasi token bersama, urutkan path
//! `unordered`/`unordered_keys`, bandingkan setiap path `expect_same`, lalu `db_check`.
//!
//! `deviation` memaafkan selisih langkah (status `DEV`), kecuali: selisih `error_shape` (ADR 0002),
//! body pada `HEAD`, kesalahan penulisan langkah, dan semua selisih pada self-check. `ignore` (setelah
//! `capture`) membuang key body yang disebut dari kedua sisi di semua mode; sisa langkah tetap ketat.
//!
//! Tambahan M3 (tahap S3, docs/m3/plan.md M3-D12, docs/m3/suite.md H1-H5/H7):
//!
//! - `${uniq}` per eksekusi skenario: sama di kedua sisi oracle vs Karat, `<uniq>a`/`<uniq>b` pada self-check dan
//!   keduanya disamarkan `<UNIQ>` di kedua sisi.
//! - Masker nilai per sisi: `sha256(sid)` `<SID_HASH>`, IP klien `<CLIENT_IP>` (dipelajari dari `tabUser.last_ip`
//!   setelah login setup bila skenario punya `db_check`), nama DB `<DB>`. Dump `db_check` ikut dimasker.
//! - `volatile` (hanya self-check, atau `DIFFTEST_VOLATILE=always`): kecocokan regex skenario → `<Sn>`.
//! - `db_check.settle`: tunggu antrean job RQ oracle idle (hanya baca, `docker compose exec redis-queue`), lalu
//!   ulang dump sampai kedua sisi sama atau batas waktu habis.
//! - `db_check.decrypt`: token Fernet didekripsi dengan `encryption_key` site sebelum diurutkan dan dibandingkan.
//! - `isolation: reset` belum dijalankan (tahap S4): dilaporkan sebagai kegagalan setup, tidak pernah lulus.

use crate::db::{self, DbError, DumpRow};
use crate::diff::{Labels, diff_opt, drift};
use crate::encode::{form_body, query_string, request_target};
use crate::http::{CookieJar, HttpRequest, HttpResponse, Target, send};
use crate::normalize::{
    Bound, SideNorm, apply_volatile, build_doc, mask, mask_plain, normalize_pair, placeholders_in,
    sort_keys_at, sort_unordered,
};
use crate::path::{ExpectPath, Root};
use crate::scenario::{Capture, DbCheck, Isolation, Loaded, Scenario, Step, default_password};
use crate::template::{Vars, render_str, render_value, value_text};
use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Value, json};
use sqlx::mysql::{MySqlConnectOptions, MySqlConnection};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Toleransi pergeseran timestamp bawaan (detik).
pub const DEFAULT_TS_TOLERANCE: u64 = 300;

/// Jeda antar dump saat `settle` mengulang.
pub const DEFAULT_SETTLE_POLL: Duration = Duration::from_millis(250);

/// Jeda antar dua pembacaan antrean job oracle; idle berarti dua pembacaan berturut-turut nol (RQ 2.6 `BLPOP`
/// multi-antrean memindah job sebelum mencatatnya di `rq:wip:*`).
const JOBS_IDLE_GAP: Duration = Duration::from_millis(200);

/// Batas waktu satu perintah `docker compose exec`.
const DOCKER_TIMEOUT: Duration = Duration::from_secs(15);

/// Proyek compose oracle bawaan (`oracle/compose.yaml`, `make oracle-up`).
pub const DEFAULT_ORACLE_COMPOSE: &str = "karat-oracle";

/// Jumlah job RQ oracle yang belum selesai: panjang list `rq:queue:*` (termasuk `…:intermediate` RQ 2.x) dan
/// anggota `rq:wip:*` (StartedJobRegistry). Hanya perintah baca (`SCAN`, `TYPE`, `LLEN`, `ZCARD`).
const JOBS_SCRIPT: &str = r#"n=0
for k in $(redis-cli --scan --pattern 'rq:queue:*'); do
  [ "$(redis-cli type "$k")" = list ] && n=$((n + $(redis-cli llen "$k")))
done
for k in $(redis-cli --scan --pattern 'rq:wip:*'); do
  [ "$(redis-cli type "$k")" = zset ] && n=$((n + $(redis-cli zcard "$k")))
done
echo "$n""#;

/// Dump palsu untuk uji runner: `(sisi, tabel, where) -> baris` (belum diurutkan ulang).
pub type FakeDb =
    Arc<dyn Fn(usize, &str, Option<&str>) -> Result<Vec<DumpRow>, DbError> + Send + Sync>;

/// Pembaca antrean job palsu untuk uji runner: jumlah job tertunda.
pub type FakeJobs = Arc<dyn Fn() -> Result<u64, String> + Send + Sync>;

/// Sumber dump `db_check`.
#[derive(Clone)]
pub enum DbSource {
    /// Koneksi MariaDB dari [`Config::a_db`]/[`Config::b_db`].
    Mysql,
    Fake(FakeDb),
}

/// Cara menunggu job asinkron oracle sebelum `settle`.
#[derive(Clone)]
pub enum JobsProbe {
    /// Tidak menunggu (`DIFFTEST_ORACLE_JOBS=off`): `settle` hanya mengulang dump sampai sama.
    Off,
    /// `docker compose -p <Options::oracle_compose> exec -T redis-queue sh -c …` (hanya baca).
    Docker,
    Fake(FakeJobs),
}

/// Opsi runner di luar [`Config`] (dibaca dari env oleh [`Options::from_env`]; uji memasang tiruan).
#[derive(Clone)]
pub struct Options {
    /// Awalan `${uniq}`; runner menambah nomor eksekusi skenario.
    pub uniq_base: String,
    pub db: DbSource,
    pub jobs: JobsProbe,
    /// Proyek compose oracle untuk pembaca antrean job dan cadangan `encryption_key` (`None`: tanpa docker).
    pub oracle_compose: Option<String>,
    /// `encryption_key` untuk `decrypt`; `None` = cari otomatis (lihat [`Runner::encryption_key`]).
    pub encryption_key: Option<String>,
    /// `volatile` juga di oracle vs Karat (`DIFFTEST_VOLATILE=always`, untuk run tanpa pemulihan oracle; CI tidak
    /// memakainya).
    pub volatile_always: bool,
    pub settle_poll: Duration,
}

impl Options {
    /// Dari env: `DIFFTEST_ORACLE_JOBS` (`off`), `DIFFTEST_ORACLE_COMPOSE` (bawaan `karat-oracle`),
    /// `DIFFTEST_ENCRYPTION_KEY`, `DIFFTEST_VOLATILE` (`always`).
    pub fn from_env(run_id: &str) -> Self {
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        Self {
            uniq_base: uniq_base(run_id, std::process::id()),
            db: DbSource::Mysql,
            jobs: if env("DIFFTEST_ORACLE_JOBS").as_deref() == Some("off") {
                JobsProbe::Off
            } else {
                JobsProbe::Docker
            },
            oracle_compose: Some(
                env("DIFFTEST_ORACLE_COMPOSE").unwrap_or_else(|| DEFAULT_ORACLE_COMPOSE.to_owned()),
            ),
            encryption_key: env("DIFFTEST_ENCRYPTION_KEY"),
            volatile_always: env("DIFFTEST_VOLATILE").as_deref() == Some("always"),
            settle_poll: DEFAULT_SETTLE_POLL,
        }
    }
}

/// Awalan `${uniq}`: `run_id` (detik Unix) lalu pid 5 digit, supaya dua proses yang mulai di detik yang sama
/// (agen paralel terhadap oracle hidup) tidak bertabrakan. Hanya digit: aman untuk nama, kunci seri, dan URL.
pub fn uniq_base(run_id: &str, pid: u32) -> String {
    format!("{run_id}{:05}", pid % 100_000)
}

#[derive(Debug, Clone)]
pub struct Config {
    pub a: Target,
    pub b: Target,
    pub a_db: Option<MySqlConnectOptions>,
    pub b_db: Option<MySqlConnectOptions>,
    pub dump_dir: Option<PathBuf>,
    pub run_id: String,
    pub timeout: Duration,
    /// Kedua sisi oracle: `deviation` tidak memaafkan selisih (langkah wajib identik).
    pub self_check: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepStatus {
    Pass,
    Fail,
    /// Berbeda, tetapi langkah merujuk deviasi terdaftar.
    Deviation,
}

#[derive(Debug, Clone)]
pub struct StepReport {
    pub name: String,
    pub status: StepStatus,
    /// Status HTTP sisi A dan B bila keduanya menjawab.
    pub http: Option<(u16, u16)>,
    pub deviation: Option<String>,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ScenarioReport {
    pub name: String,
    pub path: PathBuf,
    pub user: String,
    pub milestone: String,
    /// File hasil generator (`Loaded::generated`).
    pub generated: bool,
    pub setup_error: Option<String>,
    pub steps: Vec<StepReport>,
}

impl ScenarioReport {
    pub fn failed(&self) -> bool {
        self.setup_error.is_some() || self.steps.iter().any(|s| s.status == StepStatus::Fail)
    }
}

struct Side {
    target: Target,
    jar: CookieJar,
    vars: Vars,
    norm: SideNorm,
    /// Masker nilai sisi (`<UNIQ>`, `<DB>`, `<CLIENT_IP>`) yang dipasang ulang oleh [`Side::reset_norm`].
    value_masks: Vec<(String, &'static str, Bound)>,
    volatile: Option<Regex>,
}

/// Bahan [`Side::new`] yang ditentukan runner per eksekusi skenario.
struct SideSetup<'a> {
    run_id: &'a str,
    /// `${uniq}` sisi ini.
    uniq: &'a str,
    /// Nilai `${uniq}` yang disamarkan `<UNIQ>` di sisi ini (self-check: kedua sisi; oracle vs Karat: tidak ada).
    uniq_masks: &'a [String],
    db_name: Option<String>,
    volatile: Option<Regex>,
}

impl Side {
    fn new(target: &Target, sc: &Scenario, setup: &SideSetup<'_>) -> Result<Self, String> {
        let mut vars = Vars::new();
        vars.insert("host".into(), json!(target.host));
        vars.insert("origin".into(), json!(target.origin));
        vars.insert("user".into(), json!(sc.user()));
        vars.insert("run_id".into(), json!(setup.run_id));
        vars.insert("uniq".into(), json!(setup.uniq));
        // `vars` skenario di-render berurutan: boleh memakai variabel bawaan (`e2e-${uniq}-x`) dan sebelumnya.
        for (name, value) in &sc.vars {
            if crate::scenario::BUILTIN_VARS.contains(&name.as_str()) {
                continue; // ditolak `--check`; variabel bawaan menang seperti sebelum M3
            }
            let v = render_value(value, &vars).map_err(|e| format!("vars.{name}: {e}"))?;
            vars.insert(name.clone(), v);
        }
        let mut value_masks: Vec<(String, &'static str, Bound)> = setup
            .uniq_masks
            .iter()
            .map(|u| (u.clone(), "<UNIQ>", Bound::None))
            .collect();
        if let Some(db) = &setup.db_name {
            value_masks.push((db.clone(), "<DB>", Bound::Ident));
        }
        let mut side = Self {
            target: target.clone(),
            jar: CookieJar::default(),
            vars,
            norm: SideNorm::default(),
            value_masks,
            volatile: setup.volatile.clone(),
        };
        side.reset_norm();
        Ok(side)
    }

    /// Normalisasi baru (placeholder mulai dari 1 lagi) dengan cookie jar yang sama; `sid` dan masker nilai sisi tetap.
    fn reset_norm(&mut self) {
        self.norm = SideNorm::new(&self.target.host, &self.target.origin);
        if let Some(sid) = self.jar.get("sid") {
            self.norm.add_sid(sid);
        }
        for (v, ph, bound) in &self.value_masks {
            self.norm.add_value_mask(v, ph, *bound);
        }
        self.norm.set_volatile(self.volatile.clone());
    }

    /// Masker nilai baru yang bertahan selama skenario (mis. IP klien setelah login).
    fn add_value_mask(&mut self, value: &str, placeholder: &'static str, bound: Bound) {
        self.norm.add_value_mask(value, placeholder, bound);
        self.value_masks
            .push((value.to_owned(), placeholder, bound));
    }

    /// Terapkan `Set-Cookie` respons ke jar; nilai `sid` menjadi rahasia `<SID>` (dan `sha256`-nya `<SID_HASH>`).
    fn absorb_cookies(&mut self, resp: &HttpResponse) {
        for (k, v) in &resp.headers {
            if k.eq_ignore_ascii_case("set-cookie") {
                self.jar.apply(v);
                if let Some(sid) = v
                    .strip_prefix("sid=")
                    .and_then(|r| r.split(';').next())
                    .filter(|s| !s.is_empty())
                {
                    self.norm.add_sid(sid);
                }
            }
        }
    }
}

/// Sesi tetap untuk mode `--property` (M2-D15, tahap S10): login sekali per user di kedua sisi, lalu
/// langkah demi langkah dengan cookie yang sama. Normalisasi direset per langkah, jadi setiap langkah
/// setara skenario satu langkah (kasus gagal dicetak sebagai skenario siap tempel).
pub struct Session {
    loaded: Loaded,
    sides: [Side; 2],
}

impl Session {
    pub fn scenario(&self) -> &Scenario {
        &self.loaded.scenario
    }
}

/// Pelaksana skenario; menyimpan koneksi DB untuk `db_check` selama satu run.
pub struct Runner {
    cfg: Config,
    opts: Options,
    conns: [Option<MySqlConnection>; 2],
    /// Nomor eksekusi skenario berikutnya (bagian `${uniq}`).
    seq: u64,
    /// `encryption_key` hasil pencarian pertama (`decrypt`).
    key: Option<Result<String, String>>,
}

impl Runner {
    pub fn new(cfg: Config) -> Self {
        let opts = Options::from_env(&cfg.run_id);
        Self::with_options(cfg, opts)
    }

    pub fn with_options(cfg: Config, opts: Options) -> Self {
        Self {
            cfg,
            opts,
            conns: [None, None],
            seq: 0,
            key: None,
        }
    }

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    /// Kedua sisi untuk satu eksekusi skenario: `${uniq}` baru, masker `<UNIQ>`/`<DB>`, dan `volatile`.
    fn new_sides(&mut self, sc: &Scenario) -> Result<[Side; 2], String> {
        self.seq += 1;
        let uniq = format!("{}{}", self.opts.uniq_base, self.seq);
        let (ua, ub, masks) = if self.cfg.self_check {
            let (a, b) = (format!("{uniq}a"), format!("{uniq}b"));
            let m = vec![a.clone(), b.clone()];
            (a, b, m)
        } else {
            (uniq.clone(), uniq, Vec::new())
        };
        let volatile =
            if (self.cfg.self_check || self.opts.volatile_always) && !sc.volatile.is_empty() {
                let joined = sc
                    .volatile
                    .iter()
                    .map(|r| format!("(?:{r})"))
                    .collect::<Vec<_>>()
                    .join("|");
                Some(Regex::new(&joined).map_err(|e| format!("volatile: {e}"))?)
            } else {
                None
            };
        let db_a = self.cfg.a_db.as_ref().and_then(db::database_name);
        let db_b = self.cfg.b_db.as_ref().and_then(db::database_name);
        let a = Side::new(
            &self.cfg.a,
            sc,
            &SideSetup {
                run_id: &self.cfg.run_id,
                uniq: &ua,
                uniq_masks: &masks,
                db_name: db_a,
                volatile: volatile.clone(),
            },
        )?;
        let b = Side::new(
            &self.cfg.b,
            sc,
            &SideSetup {
                run_id: &self.cfg.run_id,
                uniq: &ub,
                uniq_masks: &masks,
                db_name: db_b,
                volatile,
            },
        )?;
        Ok([a, b])
    }

    pub async fn run(&mut self, l: &Loaded) -> ScenarioReport {
        let sc = &l.scenario;
        let mut report = ScenarioReport {
            name: sc.name.clone(),
            path: l.path.clone(),
            user: sc.user().to_owned(),
            milestone: sc.milestone().to_owned(),
            generated: l.generated,
            setup_error: None,
            steps: Vec::new(),
        };
        if sc.isolation() == Isolation::Reset {
            // H8 (tahap S4): butuh DB pristine dan pemulihan; tanpa itu skenario tidak boleh menyentuh counter
            // bersama oracle hidup. Dilaporkan sebagai kegagalan supaya exit tidak hijau palsu.
            report.setup_error = Some(
                "TIDAK-DIJALANKAN: isolation: reset belum didukung runner (tahap S4)".to_owned(),
            );
            return report;
        }
        let mut sides = match self.new_sides(sc) {
            Ok(s) => s,
            Err(e) => {
                report.setup_error = Some(e);
                return report;
            }
        };
        if sc.user() != "Guest" {
            let mut errs = Vec::new();
            for side in &mut sides {
                if let Err(e) = login(side, sc.user(), self.cfg.timeout).await {
                    errs.push(format!("login {} di {}: {e}", sc.user(), side.target.label));
                }
            }
            if !errs.is_empty() {
                report.setup_error = Some(errs.join("; "));
                return report;
            }
            if sc.steps.iter().any(|s| !s.db_check.is_empty()) {
                self.learn_client_ip(&mut sides, sc.user()).await;
            }
        }
        for (i, step) in sc.steps.iter().enumerate() {
            let r = self.run_step(l, i, step, &mut sides).await;
            report.steps.push(r);
        }
        if sc.user() != "Guest" {
            for side in &mut sides {
                teardown_logout(side, self.cfg.timeout).await;
            }
        }
        report
    }

    /// Buka [`Session`] untuk user skenario `loaded` (langkahnya diabaikan): login di kedua sisi.
    pub async fn open_session(&mut self, loaded: Loaded) -> Result<Session, String> {
        let sc = &loaded.scenario;
        let mut sides = self.new_sides(sc)?;
        if sc.user() != "Guest" {
            for side in &mut sides {
                login(side, sc.user(), self.cfg.timeout)
                    .await
                    .map_err(|e| format!("login {} di {}: {e}", sc.user(), side.target.label))?;
            }
        }
        Ok(Session { loaded, sides })
    }

    /// Jalankan satu langkah di sesi (`index` hanya untuk nama file `--dump`).
    pub async fn run_session_step(
        &mut self,
        session: &mut Session,
        index: usize,
        step: &Step,
    ) -> StepReport {
        for side in &mut session.sides {
            side.reset_norm();
        }
        self.run_step(&session.loaded, index, step, &mut session.sides)
            .await
    }

    /// Logout kedua sisi (hasilnya diabaikan).
    pub async fn close_session(&mut self, mut session: Session) {
        if session.loaded.scenario.user() != "Guest" {
            for side in &mut session.sides {
                teardown_logout(side, self.cfg.timeout).await;
            }
        }
    }

    async fn run_step(
        &mut self,
        l: &Loaded,
        index: usize,
        step: &Step,
        sides: &mut [Side; 2],
    ) -> StepReport {
        let sc = &l.scenario;
        let labels_owned = [self.cfg.a.label.clone(), self.cfg.b.label.clone()];
        let labels = Labels {
            a: &labels_owned[0],
            b: &labels_owned[1],
        };
        let mut rep = StepReport {
            name: step.name.clone(),
            status: StepStatus::Fail,
            http: None,
            deviation: step.deviation.clone(),
            lines: Vec::new(),
        };

        let mut resps = Vec::with_capacity(2);
        for side in sides.iter() {
            let req = match build_request(sc, step, side) {
                Ok(r) => r,
                Err(e) => {
                    rep.lines.push(format!(
                        "{}: request tidak bisa dibuat: {e}",
                        side.target.label
                    ));
                    return rep;
                }
            };
            match send(&side.target, &req, self.cfg.timeout).await {
                Ok(r) => resps.push(r),
                Err(e) => {
                    rep.lines.push(format!("{}: {e}", side.target.label));
                    return rep;
                }
            }
        }
        let [ra, rb] = [&resps[0], &resps[1]];
        rep.http = Some((ra.status, rb.status));
        // Selisih yang tidak pernah dimaafkan `deviation` (lihat dokumentasi modul).
        let mut hard_fail = false;
        if step.request.method == "HEAD" {
            for (side, resp) in sides.iter().zip([ra, rb]) {
                if !resp.body.is_empty() {
                    hard_fail = true;
                    rep.lines.push(format!(
                        "HEAD: body tidak kosong di {} ({} byte)",
                        side.target.label,
                        resp.body.len()
                    ));
                }
            }
        }

        // Tahap 1: dokumen mentah + capture.
        let mut parsed = Vec::with_capacity(2);
        for (side, resp) in sides.iter_mut().zip([ra, rb]) {
            side.absorb_cookies(resp);
            match build_doc(resp.status, &resp.headers, &resp.body, side.jar.snapshot()) {
                Ok(d) => parsed.push(d),
                Err(e) => {
                    rep.lines.push(e.to_string());
                    return rep;
                }
            }
        }
        for (name, cap) in &step.capture {
            for (side, doc) in sides.iter_mut().zip(&parsed) {
                match capture(doc, cap) {
                    Ok(v) => {
                        if let Some(ph) = cap.secret() {
                            side.norm.add_secret(&value_text(&v), &format!("<{ph}>"));
                        }
                        side.vars.insert(name.clone(), v);
                    }
                    Err(e) => rep
                        .lines
                        .push(format!("capture `{name}` di {}: {e}", side.target.label)),
                }
            }
        }

        // `ignore`: key body tak deterministik di oracle dibuang dari kedua sisi (juga `raw`, juga self-check).
        let mut ignored = Vec::with_capacity(step.ignore.len());
        for ig in &step.ignore {
            match ExpectPath::parse(&ig.path) {
                Ok(p) if crate::ignore::valid_path(&p) => ignored.push(p),
                Ok(_) => {
                    hard_fail = true;
                    rep.lines.push(format!(
                        "ignore `{}`: harus berakar body dan berakhir di key",
                        ig.path
                    ));
                }
                Err(e) => {
                    hard_fail = true;
                    rep.lines.push(format!("ignore `{}`: {e}", ig.path));
                }
            }
        }
        for doc in &mut parsed {
            crate::ignore::apply(doc, &ignored);
        }

        // Tahap 2 dan 3: masker lalu token.
        let mut prepared = parsed;
        for (side, doc) in sides.iter_mut().zip(prepared.iter_mut()) {
            if let Err(e) = mask(doc, &side.norm) {
                rep.lines.push(e.to_string());
                return rep;
            }
            apply_volatile(doc, &mut side.norm);
        }
        let mut na = prepared[0].clone();
        let mut nb = prepared[1].clone();
        {
            let [sa, sb] = sides_mut(sides);
            if let Err(e) = normalize_pair(&mut na, &mut nb, &mut sa.norm, &mut sb.norm) {
                rep.lines.push(e.to_string());
                return rep;
            }
        }
        let mut unordered = Vec::new();
        for p in &step.unordered {
            match ExpectPath::parse(p) {
                Ok(path) => {
                    sort_unordered(&mut na, &path);
                    sort_unordered(&mut nb, &path);
                    unordered.push(path);
                }
                Err(e) => {
                    hard_fail = true;
                    rep.lines.push(format!("unordered `{p}`: {e}"));
                }
            }
        }
        for p in &step.unordered_keys {
            match ExpectPath::parse(p) {
                Ok(path) => {
                    for (label, doc) in [(labels.a, &mut na), (labels.b, &mut nb)] {
                        if sort_keys_at(doc, &path) > 0 {
                            hard_fail = true;
                            rep.lines.push(format!(
                                "unordered_keys `{p}`: array di {label}; maksudnya `{p}[*]`?"
                            ));
                        }
                    }
                }
                Err(e) => {
                    hard_fail = true;
                    rep.lines.push(format!("unordered_keys `{p}`: {e}"));
                }
            }
        }
        let tol = sc.ts_tolerance.unwrap_or(DEFAULT_TS_TOLERANCE) as f64;

        let mut body_failed = false;
        let mut raw_lines = Vec::new();
        for p in &step.expect_same {
            let path = match ExpectPath::parse(p) {
                Ok(path) => path,
                Err(e) => {
                    hard_fail = true;
                    rep.lines.push(format!("path `{p}`: {e}"));
                    continue;
                }
            };
            let (va, vb) = (path.extract(&na), path.extract(&nb));
            let d = diff_opt(p, va.as_ref(), vb.as_ref(), labels);
            if d.is_empty() {
                let in_unordered = unordered.iter().any(|u| u.covers(&path));
                if !in_unordered
                    && let (Some(x), Some(y)) =
                        (path.extract(&prepared[0]), path.extract(&prepared[1]))
                {
                    drift(p, &x, &y, tol, labels, &mut rep.lines);
                }
            } else if path.root == Root::Raw {
                raw_lines = d;
            } else {
                body_failed |= path.root == Root::Body;
                // ADR 0002: bentuk error wajib sama walau teksnya dimaafkan deviasi (Tier B).
                hard_fail |= path.root == Root::ErrorShape;
                rep.lines.extend(d);
            }
        }
        if !raw_lines.is_empty() {
            if body_failed {
                // Selisih raw hampir selalu akibat selisih body yang sudah dilaporkan; ringkas.
                rep.lines
                    .push("raw: berbeda (lihat selisih body di atas)".to_owned());
            } else {
                rep.lines.extend(raw_lines);
            }
        }

        for check in &step.db_check {
            self.db_check(check, sides, tol, labels, &mut rep.lines)
                .await;
        }

        if let Some(dir) = &self.cfg.dump_dir {
            dump_step(dir, l, index, &labels_owned, &na, &nb);
        }

        if !rep.lines.is_empty() {
            let mut legend = Vec::new();
            for ph in placeholders_in(&rep.lines.join("\n")) {
                let ra = sides[0].norm.raw_of(&ph).unwrap_or("-");
                let rb = sides[1].norm.raw_of(&ph).unwrap_or("-");
                legend.push(format!(
                    "legenda {ph}: {}={ra:?} {}={rb:?}",
                    labels.a, labels.b
                ));
            }
            rep.lines.extend(legend);
        }
        let excused = step.deviation.is_some() && !self.cfg.self_check && !hard_fail;
        rep.status = match (rep.lines.is_empty(), excused) {
            (true, _) => StepStatus::Pass,
            (false, true) => StepStatus::Deviation,
            (false, false) => StepStatus::Fail,
        };
        rep
    }

    async fn db_check(
        &mut self,
        check: &DbCheck,
        sides: &mut [Side; 2],
        tol: f64,
        labels: Labels<'_>,
        lines: &mut Vec<String>,
    ) {
        let table = check.table();
        let mut wheres: [Option<String>; 2] = [None, None];
        for (i, side) in sides.iter().enumerate() {
            match check.where_clause().map(|w| render_str(w, &side.vars)) {
                Some(Err(e)) => {
                    lines.push(format!("db_check {table} di {}: {e}", side.target.label));
                    return;
                }
                Some(Ok(w)) => wheres[i] = Some(w),
                None => {}
            }
        }
        // H5: tulisan asinkron oracle (job RQ setelah commit) harus selesai dulu; tanpa ini keadaan antara yang
        // kebetulan sama di kedua sisi (mis. Version belum terhapus di keduanya) lolos sebagai "sama".
        let deadline = check
            .settle()
            .map(|ms| Instant::now() + Duration::from_millis(ms));
        if let Some(dl) = deadline
            && let Err(e) = self.wait_oracle_jobs(dl).await
        {
            lines.push(format!("db_check {table}: {e}"));
        }
        loop {
            let attempt = match self.db_attempt(check, &wheres, sides, labels).await {
                Ok(a) => a,
                Err(errs) => {
                    lines.extend(errs);
                    return;
                }
            };
            let path = format!("db[{table}]");
            let d = diff_opt(
                &path,
                Some(&attempt.norm[0]),
                Some(&attempt.norm[1]),
                labels,
            );
            let expired = deadline.is_none_or(|dl| Instant::now() >= dl);
            if d.is_empty() || expired || !attempt.notes.is_empty() {
                let [sa, sb] = attempt.side_norm;
                sides[0].norm = sa;
                sides[1].norm = sb;
                lines.extend(attempt.notes);
                if d.is_empty() {
                    drift(&path, &attempt.raw[0], &attempt.raw[1], tol, labels, lines);
                } else {
                    if let Some(ms) = check.settle() {
                        lines.push(format!("db[{table}]: masih berbeda setelah settle {ms} ms"));
                    }
                    lines.extend(d);
                }
                return;
            }
            tokio::time::sleep(self.opts.settle_poll).await;
        }
    }

    /// Satu dump kedua sisi: baris → `decrypt` → urut H1 (kunci dimasker sisi) → masker → `volatile` →
    /// normalisasi berpasangan. Normalisasi memakai salinan state sisi; pemanggil memasangnya hanya untuk percobaan
    /// terakhir (`settle` tidak menggeser nomor placeholder).
    async fn db_attempt(
        &mut self,
        check: &DbCheck,
        wheres: &[Option<String>; 2],
        sides: &[Side; 2],
        labels: Labels<'_>,
    ) -> Result<DbAttempt, Vec<String>> {
        let table = check.table();
        let mut notes = Vec::new();
        let mut raw = Vec::with_capacity(2);
        let mut norms = Vec::with_capacity(2);
        for (i, side) in sides.iter().enumerate() {
            let label = if i == 0 { labels.a } else { labels.b };
            let mut rows = self
                .dump(i, table, wheres[i].as_deref(), check.columns())
                .await
                .map_err(|e| vec![format!("db_check {table} di {label}: {e}")])?;
            if !check.decrypt().is_empty() {
                match self.encryption_key().await {
                    Ok(key) => decrypt_rows(&mut rows, check.decrypt(), &key, |msg| {
                        notes.push(format!("db_check {table} di {label}: {msg}"));
                    }),
                    Err(e) => notes.push(format!("db_check {table}: decrypt: {e}")),
                }
            }
            let norm = side.norm.clone();
            let mut dump = db::finish(&mut rows, &|s: &str| {
                norm.mask_str(s).unwrap_or_else(|| s.to_owned())
            });
            let mut norm = norm;
            mask_plain(&mut dump, &norm);
            apply_volatile(&mut dump, &mut norm);
            raw.push(dump);
            norms.push(norm);
        }
        let (mut da, mut db) = (raw[0].clone(), raw[1].clone());
        let mut nb = norms.pop().unwrap_or_default();
        let mut na = norms.pop().unwrap_or_default();
        normalize_pair(&mut da, &mut db, &mut na, &mut nb).map_err(|e| vec![e.to_string()])?;
        let rb = raw.pop().unwrap_or_default();
        let ra = raw.pop().unwrap_or_default();
        Ok(DbAttempt {
            raw: [ra, rb],
            norm: [da, db],
            side_norm: [na, nb],
            notes,
        })
    }

    async fn dump(
        &mut self,
        side: usize,
        table: &str,
        where_clause: Option<&str>,
        columns: Option<&[String]>,
    ) -> Result<Vec<DumpRow>, DbError> {
        if let DbSource::Fake(f) = &self.opts.db {
            let mut rows = f(side, table, where_clause)?;
            if let Some(cols) = columns {
                for r in &mut rows {
                    r.values.retain(|k, _| cols.contains(k));
                }
            }
            return Ok(rows);
        }
        let opts = if side == 0 {
            &self.cfg.a_db
        } else {
            &self.cfg.b_db
        };
        let Some(opts) = opts.clone() else {
            return Err(DbError::SiteConfig {
                path: "-".into(),
                msg: "database sisi ini tidak dikonfigurasi (--oracle-db / --karat-db / --karat-sites)"
                    .into(),
            });
        };
        let slot = &mut self.conns[side];
        if slot.is_none() {
            *slot = Some(db::connect(&opts).await?);
        }
        let Some(conn) = slot.as_mut() else {
            return Err(DbError::NoTable(table.to_owned()));
        };
        let r = db::fetch_rows(conn, table, where_clause, columns).await;
        if r.is_err() {
            // Koneksi mungkin rusak; buka ulang di pemakaian berikutnya.
            *slot = None;
        }
        r
    }

    /// H2: IP klien tiap sisi dari `tabUser.last_ip` user skenario (ditulis login setup:
    /// `sessions.py: update_user_metadata`) menjadi masker `<CLIENT_IP>`. Oracle melihat gateway docker, Karat
    /// `127.0.0.1` (M2-D17). Gagal membaca DB diabaikan: `db_check` berikutnya melaporkannya sendiri.
    async fn learn_client_ip(&mut self, sides: &mut [Side; 2], user: &str) {
        let where_clause = format!("`name` = '{}'", user.replace('\'', "''"));
        for (i, side) in sides.iter_mut().enumerate() {
            let cols = ["last_ip".to_owned()];
            let Ok(rows) = self
                .dump(i, "tabUser", Some(&where_clause), Some(&cols))
                .await
            else {
                continue;
            };
            if let Some(Value::String(ip)) = rows.first().and_then(|r| r.values.get("last_ip"))
                && !ip.trim().is_empty()
            {
                side.add_value_mask(ip.trim(), "<CLIENT_IP>", Bound::Ip);
            }
        }
    }

    /// Tunggu antrean job RQ oracle idle (dua pembacaan nol berturut-turut) sampai `deadline`.
    async fn wait_oracle_jobs(&mut self, deadline: Instant) -> Result<(), String> {
        let mut streak = 0;
        let mut last = 0;
        loop {
            let pending = match &self.opts.jobs {
                JobsProbe::Off => return Ok(()),
                JobsProbe::Fake(f) => f(),
                JobsProbe::Docker => {
                    let Some(project) = self.opts.oracle_compose.clone() else {
                        return Ok(());
                    };
                    docker_exec(&project, "redis-queue", JOBS_SCRIPT)
                        .await
                        .and_then(|out| {
                            out.trim().parse::<u64>().map_err(|_| {
                                format!("keluaran pembaca antrean tidak berupa angka: {out:?}")
                            })
                        })
                }
            };
            match pending {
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
                    "oracle_jobs_idle: antrean job oracle belum idle saat settle habis ({last} job)"
                ));
            }
            tokio::time::sleep(JOBS_IDLE_GAP).await;
        }
    }

    /// `encryption_key` untuk `decrypt` (dicari sekali per run): opsi/`DIFFTEST_ENCRYPTION_KEY`, lalu config site
    /// Karat (`DIFFTEST_KARAT_SITES`, bawaan `var/sites-difftest`; host `DIFFTEST_KARAT_HOST`, bawaan
    /// `karat.localhost`), lalu `site_config.json` oracle lewat `docker compose exec backend cat` (hanya baca). Kedua
    /// sisi memakai kunci yang sama (`scripts/karat-env.sh` menyalin kunci oracle, M2-D19).
    async fn encryption_key(&mut self) -> Result<String, String> {
        if let Some(k) = &self.key {
            return k.clone();
        }
        let found = self.find_encryption_key().await;
        self.key = Some(found.clone());
        found
    }

    async fn find_encryption_key(&self) -> Result<String, String> {
        if let Some(k) = &self.opts.encryption_key {
            return Ok(k.clone());
        }
        let env = |k: &str, d: &str| {
            std::env::var(k)
                .ok()
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| d.to_owned())
        };
        let sites = PathBuf::from(env("DIFFTEST_KARAT_SITES", "var/sites-difftest"));
        let host = env("DIFFTEST_KARAT_HOST", "karat.localhost");
        if let Ok(Some(k)) = db::encryption_key_from_site(&sites, &host) {
            return Ok(k);
        }
        let Some(project) = &self.opts.oracle_compose else {
            return Err(format!(
                "encryption_key tidak ada (DIFFTEST_ENCRYPTION_KEY, {}/{host}/site_config.json)",
                sites.display()
            ));
        };
        let path = format!(
            "/home/frappe/frappe-bench/sites/{}/site_config.json",
            self.cfg.a.host
        );
        let out = docker_exec(project, "backend", &format!("cat '{path}'")).await?;
        serde_json::from_str::<Value>(&out)
            .ok()
            .and_then(|v| {
                v.get("encryption_key")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .filter(|k| !k.is_empty())
            .ok_or_else(|| format!("encryption_key tidak ada di {path} oracle"))
    }
}

/// Hasil satu percobaan dump `db_check`.
struct DbAttempt {
    /// Dump termasker per sisi sebelum token (untuk cek pergeseran timestamp).
    raw: [Value; 2],
    /// Dump ternormalisasi.
    norm: [Value; 2],
    /// State normalisasi sisi setelah percobaan ini.
    side_norm: [SideNorm; 2],
    /// Masalah yang membuat langkah gagal walau isi sama (dekripsi gagal).
    notes: Vec<String>,
}

/// H7: ganti token Fernet di kolom `cols` dengan plaintext (`utils/password.py: decrypt`). Token yang gagal
/// didekripsi dibiarkan dan dilaporkan lewat `note` (langkah gagal, bukan panik); `NULL` dilewati.
fn decrypt_rows(rows: &mut [DumpRow], cols: &[String], key: &str, mut note: impl FnMut(String)) {
    for (i, r) in rows.iter_mut().enumerate() {
        for col in cols {
            match r.values.get_mut(col) {
                None => note(format!("decrypt `{col}`: kolom tidak ada di dump")),
                Some(Value::String(s)) => match karat_auth::crypto::fernet_decrypt(s, key) {
                    Ok(plain) => *s = plain,
                    Err(e) => note(format!("decrypt `{col}` baris {i}: {e}")),
                },
                Some(_) => {}
            }
        }
    }
}

/// `docker compose -p <project> exec -T <service> sh -c <script>` (hanya baca), berbatas [`DOCKER_TIMEOUT`].
async fn docker_exec(project: &str, service: &str, script: &str) -> Result<String, String> {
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

fn sides_mut(sides: &mut [Side; 2]) -> [&mut Side; 2] {
    let [a, b] = sides;
    [a, b]
}

/// Header langkah (skenario lalu langkah; nama tidak peka huruf).
fn merged_headers(
    sc: &Scenario,
    step: &Step,
    vars: &Vars,
) -> Result<IndexMap<String, (String, String)>, String> {
    let mut out: IndexMap<String, (String, String)> = IndexMap::new();
    for (k, v) in sc.headers.iter().chain(&step.request.headers) {
        let v = render_str(v, vars).map_err(|e| e.to_string())?;
        out.insert(k.to_ascii_lowercase(), (k.clone(), v));
    }
    Ok(out)
}

fn build_request(sc: &Scenario, step: &Step, side: &Side) -> Result<HttpRequest, String> {
    let r = &step.request;
    let vars = &side.vars;
    let mut target = render_str(&r.path, vars).map_err(|e| e.to_string())?;
    if let Some(q) = &r.query {
        let q = render_value(q, vars).map_err(|e| e.to_string())?;
        if let Value::Object(m) = q {
            let qs = query_string(&m);
            if !qs.is_empty() {
                target.push(if target.contains('?') { '&' } else { '?' });
                target.push_str(&qs);
            }
        }
    }
    let mut headers = merged_headers(sc, step, vars)?;
    let (body, default_ct) = if let Some(j) = &r.json {
        let v = render_value(j, vars).map_err(|e| e.to_string())?;
        (v.to_string().into_bytes(), Some("application/json"))
    } else if let Some(f) = &r.form {
        let v = render_value(f, vars).map_err(|e| e.to_string())?;
        let body = v.as_object().map(form_body).unwrap_or_default();
        (
            body.into_bytes(),
            Some("application/x-www-form-urlencoded; charset=UTF-8"),
        )
    } else if let Some(b) = &r.body {
        (
            render_str(b, vars).map_err(|e| e.to_string())?.into_bytes(),
            None,
        )
    } else {
        (Vec::new(), None)
    };
    if let Some(ct) = default_ct
        && !headers.contains_key("content-type")
    {
        headers.insert(
            "content-type".into(),
            ("Content-Type".into(), ct.to_owned()),
        );
    }
    if !headers.contains_key("cookie")
        && let Some(c) = side.jar.header()
    {
        headers.insert("cookie".into(), ("Cookie".into(), c));
    }
    Ok(HttpRequest {
        method: r.method.clone(),
        target: request_target(&target),
        headers: headers.into_values().collect(),
        body,
    })
}

#[derive(Debug, thiserror::Error)]
enum CaptureError {
    #[error("{0}")]
    Path(#[from] crate::path::PathError),
    #[error("path `{0}` tidak ada")]
    Missing(String),
    #[error("regex: {0}")]
    Regex(#[from] regex::Error),
    #[error("regex `{0}` tidak cocok")]
    NoMatch(String),
}

fn capture(doc: &Value, cap: &Capture) -> Result<Value, CaptureError> {
    let path = ExpectPath::parse(cap.path())?;
    let v = path
        .extract(doc)
        .ok_or_else(|| CaptureError::Missing(cap.path().to_owned()))?;
    let Some(re) = cap.regex() else {
        return Ok(v);
    };
    let text = match &v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let re = regex::Regex::new(re)?;
    let c = re
        .captures(&text)
        .ok_or_else(|| CaptureError::NoMatch(re.as_str().to_owned()))?;
    let m = c.get(1).or_else(|| c.get(0));
    Ok(Value::String(
        m.map(|m| m.as_str().to_owned()).unwrap_or_default(),
    ))
}

/// Login setup (tidak dibandingkan). Dicoba ulang bila 5xx atau gagal koneksi (gaps J1).
async fn login(side: &mut Side, user: &str, timeout: Duration) -> Result<(), String> {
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
    let mut last = String::new();
    for attempt in 0..3 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        match send(&side.target, &req, timeout).await {
            Ok(resp) if resp.status == 200 => {
                side.absorb_cookies(&resp);
                return Ok(());
            }
            // 501 (D-4, belum didukung) tidak akan berubah bila diulang.
            Ok(resp) if matches!(resp.status, 500 | 502..=504) => {
                last = format!("status {}", resp.status);
            }
            Ok(resp) => {
                let body: String = String::from_utf8_lossy(&resp.body)
                    .chars()
                    .take(200)
                    .collect();
                return Err(format!("status {}: {body}", resp.status));
            }
            Err(e) => last = e.to_string(),
        }
    }
    Err(last)
}

/// Logout di akhir skenario supaya sesi tidak menumpuk. Hasilnya diabaikan.
async fn teardown_logout(side: &mut Side, timeout: Duration) {
    let Some(cookie) = side.jar.header() else {
        return;
    };
    if side.jar.get("sid").is_none_or(|s| s == "Guest") {
        return;
    }
    let req = HttpRequest {
        method: "POST".into(),
        target: "/api/method/logout".into(),
        headers: vec![
            ("Accept".into(), "application/json".into()),
            ("Cookie".into(), cookie),
        ],
        body: Vec::new(),
    };
    let _ = send(&side.target, &req, timeout).await;
}

fn dump_step(
    dir: &std::path::Path,
    l: &Loaded,
    index: usize,
    labels: &[String; 2],
    a: &Value,
    b: &Value,
) {
    let sdir = dir.join(l.scenario.name.replace('/', "__"));
    if let Err(e) = std::fs::create_dir_all(&sdir) {
        eprintln!("peringatan: tidak bisa membuat {}: {e}", sdir.display());
        return;
    }
    for (label, v) in labels.iter().zip([a, b]) {
        let label = label.replace(['/', '#'], "_");
        let file = sdir.join(format!("{:02}-{label}.json", index + 1));
        let text = serde_json::to_string_pretty(v).unwrap_or_default();
        if let Err(e) = std::fs::write(&file, text) {
            eprintln!("peringatan: tidak bisa menulis {}: {e}", file.display());
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn scenario(yaml: &str) -> Scenario {
        serde_yaml_ng::from_str(yaml).unwrap()
    }

    #[test]
    fn request_is_built_like_desk() {
        let sc = scenario(
            r#"
name: desk/x
as: Administrator
headers: { Accept: application/json, X-Requested-With: XMLHttpRequest }
steps:
  - name: a
    request:
      method: QUERY
      path: /api/method/frappe.desk.reportview.get
      headers: { Origin: "${origin}", accept: "application/json, text/javascript" }
      form: { doctype: KT Simple, fields: ["`tabKT Simple`.`name`"], start: 0 }
    expect_same: [status]
  - name: b
    request:
      method: GET
      path: /api/method/frappe.desk.form.load.getdoc
      query: { doctype: KT Simple, name: "${docname}", _: "1" }
    expect_same: [status]
"#,
        );
        let t = Target::new("oracle", "http://127.0.0.1:8020", "oracle.localhost").unwrap();
        let setup = SideSetup {
            run_id: "r1",
            uniq: "r1001",
            uniq_masks: &[],
            db_name: None,
            volatile: None,
        };
        let mut side = Side::new(&t, &sc, &setup).unwrap();
        side.jar.apply("sid=abc; Path=/");
        let req = build_request(&sc, &sc.steps[0], &side).unwrap();
        assert_eq!(req.method, "QUERY");
        assert_eq!(
            String::from_utf8(req.body).unwrap(),
            "doctype=KT+Simple&fields=%5B%22%60tabKT+Simple%60.%60name%60%22%5D&start=0"
        );
        let h: Vec<(String, String)> = req.headers;
        assert_eq!(
            h[0],
            ("accept".into(), "application/json, text/javascript".into())
        );
        assert!(h.contains(&("Origin".into(), "http://oracle.localhost:8020".into())));
        assert!(h.contains(&(
            "Content-Type".into(),
            "application/x-www-form-urlencoded; charset=UTF-8".into()
        )));
        assert!(h.contains(&("Cookie".into(), "sid=abc".into())));

        assert!(build_request(&sc, &sc.steps[1], &side).is_err());
        side.vars.insert("docname".into(), json!("d6135g609s"));
        let req = build_request(&sc, &sc.steps[1], &side).unwrap();
        assert_eq!(
            req.target,
            "/api/method/frappe.desk.form.load.getdoc?doctype=KT%20Simple&name=d6135g609s&_=1"
        );
    }

    #[test]
    fn capture_with_regex_and_missing_path() {
        let doc = json!({"raw": "<script>frappe.csrf_token = \"abc123\";</script>", "body": {"docs": [{"name": "x"}]}});
        let cap: Capture = serde_yaml_ng::from_str(
            r#"{ path: raw, regex: 'csrf_token = "([^"]+)"', secret: CSRF }"#,
        )
        .unwrap();
        assert_eq!(capture(&doc, &cap).unwrap(), json!("abc123"));
        let cap = Capture::Path("body.docs[0].name".into());
        assert_eq!(capture(&doc, &cap).unwrap(), json!("x"));
        let cap = Capture::Path("body.docs[1].name".into());
        assert!(matches!(capture(&doc, &cap), Err(CaptureError::Missing(_))));
    }

    /// Respons tiruan: `(status, header, body)` per `(method, target)`.
    type Respond =
        std::sync::Arc<dyn Fn(&str, &str) -> (u16, Vec<(String, String)>, String) + Send + Sync>;

    fn request_complete(buf: &[u8]) -> bool {
        let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
            return false;
        };
        let head = String::from_utf8_lossy(&buf[..end]).to_ascii_lowercase();
        let len = head
            .lines()
            .find_map(|l| l.strip_prefix("content-length:"))
            .and_then(|v| v.trim().parse::<usize>().ok())
            .unwrap_or(0);
        buf.len() >= end + 4 + len
    }

    /// Server HTTP/1.1 tiruan di port acak (hanya fitur tokio `net`). Mengembalikan URL-nya.
    async fn fake_server(respond: Respond) -> String {
        use std::io::ErrorKind::WouldBlock;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((sock, _)) = listener.accept().await {
                let respond = respond.clone();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut tmp = [0u8; 4096];
                    while !request_complete(&buf) && sock.readable().await.is_ok() {
                        match sock.try_read(&mut tmp) {
                            Ok(0) => break,
                            Ok(n) => buf.extend_from_slice(&tmp[..n]),
                            Err(e) if e.kind() == WouldBlock => {}
                            Err(_) => break,
                        }
                    }
                    let head = String::from_utf8_lossy(&buf).into_owned();
                    let mut parts = head.split(' ');
                    let method = parts.next().unwrap_or_default().to_owned();
                    let target = parts.next().unwrap_or_default().to_owned();
                    let (status, headers, body) = respond(&method, &target);
                    let mut out = format!("HTTP/1.1 {status} X\r\n");
                    for (k, v) in headers {
                        out.push_str(&format!("{k}: {v}\r\n"));
                    }
                    out.push_str(&format!(
                        "Content-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    ));
                    if method != "HEAD" {
                        out.push_str(&body);
                    }
                    let mut data = out.as_bytes();
                    while !data.is_empty() && sock.writable().await.is_ok() {
                        match sock.try_write(data) {
                            Ok(n) => data = &data[n..],
                            Err(e) if e.kind() == WouldBlock => {}
                            Err(_) => break,
                        }
                    }
                });
            }
        });
        format!("http://{addr}")
    }

    fn json_resp(
        status: u16,
        body: &str,
        extra: &[(&str, &str)],
    ) -> (u16, Vec<(String, String)>, String) {
        let mut h = vec![("Content-Type".to_owned(), "application/json".to_owned())];
        h.extend(
            extra
                .iter()
                .map(|(a, b)| ((*a).to_owned(), (*b).to_owned())),
        );
        (status, h, body.to_owned())
    }

    async fn run_pair(a: Respond, b: Respond, yaml: &str, self_check: bool) -> ScenarioReport {
        let (ua, ub) = (fake_server(a).await, fake_server(b).await);
        let cfg = Config {
            a: Target::new("oracle", &ua, "oracle.localhost").unwrap(),
            b: Target::new("karat", &ub, "karat.localhost").unwrap(),
            a_db: None,
            b_db: None,
            dump_dir: None,
            run_id: "1".into(),
            timeout: Duration::from_secs(10),
            self_check,
        };
        let l = Loaded {
            path: PathBuf::from("scenarios/read/x.yaml"),
            rel: "read/x".into(),
            scenario: serde_yaml_ng::from_str(yaml).unwrap(),
            generated: false,
        };
        Runner::new(cfg).run(&l).await
    }

    /// Kunci Fernet uji `karat-auth` (`crypto.rs`) dan dua token berbeda untuk plaintext yang sama
    /// (`cryptography` 50.0.2 container oracle: `Fernet._encrypt_from_parts(b"research-secret", t, iv)`).
    const FKEY: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";
    const TOKEN_A: &str = "gAAAAABlU_EAAAAAAAAAAAAAAAAAAAAAAE-VLv1LmmtoHIRfNyl-r0pd4BTUDge3N2cswX8ewqgIY9b0Ah0KnXkZwNY3R7WskQ==";
    const TOKEN_B: &str = "gAAAAABpNoJgEBESExQVFhcYGRobHB0eHyQ28qAnDAXixikeBKfuHuR3YgjUFN_NL5rnzO7caG2k9gLsRrlpquSJvm_8LEJhRA==";

    fn test_opts(db: Option<FakeDb>, jobs: Option<FakeJobs>) -> Options {
        Options {
            uniq_base: uniq_base("1765180000", 42),
            db: db.map_or(DbSource::Mysql, DbSource::Fake),
            jobs: jobs.map_or(JobsProbe::Off, JobsProbe::Fake),
            oracle_compose: None,
            encryption_key: Some(FKEY.into()),
            volatile_always: false,
            settle_poll: Duration::from_millis(20),
        }
    }

    /// Satu baris dump palsu (kunci H1 dari `creation`/`idx` bila ada).
    fn drow(pairs: &[(&str, Option<&str>)]) -> DumpRow {
        let mut values = serde_json::Map::new();
        let mut key = db::OrderKey::default();
        for (k, v) in pairs {
            values.insert((*k).to_owned(), v.map_or(Value::Null, |s| json!(s)));
            match *k {
                "creation" => key.creation = v.map(str::to_owned),
                "idx" => key.idx = v.and_then(|s| s.parse().ok()),
                _ => {}
            }
        }
        DumpRow { key, values }
    }

    /// Seperti [`run_pair`], dengan opsi runner, DB bernama (masker `<DB>`), dan path skenario `rel`.
    async fn run_with(
        a: Respond,
        b: Respond,
        rel: &str,
        yaml: &str,
        self_check: bool,
        opts: Options,
    ) -> (Runner, ScenarioReport) {
        let (ua, ub) = (fake_server(a).await, fake_server(b).await);
        let cfg = Config {
            a: Target::new("oracle", &ua, "oracle.localhost").unwrap(),
            b: Target::new("karat", &ub, "karat.localhost").unwrap(),
            a_db: Some(MySqlConnectOptions::new().database("_3e181f3821d6dfc2")),
            b_db: Some(MySqlConnectOptions::new().database(if self_check {
                "_3e181f3821d6dfc2"
            } else {
                "karat_m3s03"
            })),
            dump_dir: None,
            run_id: "1765180000".into(),
            timeout: Duration::from_secs(10),
            self_check,
        };
        let l = Loaded {
            path: PathBuf::from(format!("scenarios/{rel}.yaml")),
            rel: rel.into(),
            scenario: serde_yaml_ng::from_str(yaml).unwrap(),
            generated: false,
        };
        let mut r = Runner::with_options(cfg, opts);
        let rep = r.run(&l).await;
        (r, rep)
    }

    fn statuses(r: &ScenarioReport) -> Vec<StepStatus> {
        r.steps.iter().map(|s| s.status).collect()
    }

    const ONE_CHECK: &str = r#"
name: write/harness/x
milestone: M3
steps:
  - name: hapus
    request: { method: DELETE, path: /api/resource/KT Simple/x }
    expect_same: [status]
    db_check:
      - { table: tabVersion, where: "docname = 'x'", settle: 2000 }
"#;

    #[tokio::test]
    async fn settle_waits_for_oracle_jobs_then_redumps_until_equal() {
        use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
        // Job oracle: 2 pembacaan sibuk lalu idle. Dump oracle: Version masih ada di 2 dump pertama
        // (job baru jalan setelah idle terbaca), Karat (sinkron, DEV-29) sudah kosong.
        let probes = Arc::new(AtomicU64::new(0));
        let dumps = Arc::new(AtomicU64::new(0));
        let (p, d) = (probes.clone(), dumps.clone());
        let jobs: FakeJobs = Arc::new(move || Ok(if p.fetch_add(1, SeqCst) < 2 { 1 } else { 0 }));
        let db: FakeDb = Arc::new(move |side, _, _| {
            if side == 0 && d.fetch_add(1, SeqCst) < 2 {
                Ok(vec![drow(&[
                    ("name", Some("umv75k0a0b")),
                    ("docname", Some("x")),
                ])])
            } else {
                Ok(Vec::new())
            }
        });
        let (_, r) = run_with(
            fixed(202, r#"{"message":"ok"}"#, &[]),
            fixed(202, r#"{"message":"ok"}"#, &[]),
            "write/harness/x",
            ONE_CHECK,
            false,
            test_opts(Some(db), Some(jobs)),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Pass], "{:?}", r.steps[0].lines);
        assert!(probes.load(SeqCst) >= 4, "dua sibuk + dua idle");
        assert_eq!(dumps.load(SeqCst), 3, "dump diulang sampai sama");

        // Tanpa settle: dump pertama dibandingkan apa adanya (keadaan antara), gagal.
        let d2 = Arc::new(AtomicU64::new(0));
        let dd = d2.clone();
        let db: FakeDb = Arc::new(move |side, _, _| {
            if side == 0 && dd.fetch_add(1, SeqCst) < 2 {
                Ok(vec![drow(&[
                    ("name", Some("umv75k0a0b")),
                    ("docname", Some("x")),
                ])])
            } else {
                Ok(Vec::new())
            }
        });
        let (_, r) = run_with(
            fixed(202, "{}", &[]),
            fixed(202, "{}", &[]),
            "write/harness/x",
            &ONE_CHECK.replace(", settle: 2000", ""),
            false,
            test_opts(Some(db), None),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Fail]);
    }

    #[tokio::test]
    async fn settle_reports_timeout_and_busy_jobs() {
        // Oracle tidak pernah menghapus: selisih dilaporkan setelah batas waktu.
        let db: FakeDb = Arc::new(|side, _, _| {
            Ok(if side == 0 {
                vec![drow(&[
                    ("name", Some("umv75k0a0b")),
                    ("docname", Some("x")),
                ])]
            } else {
                Vec::new()
            })
        });
        let yaml = ONE_CHECK.replace("settle: 2000", "settle: 150");
        let started = Instant::now();
        let (_, r) = run_with(
            fixed(202, "{}", &[]),
            fixed(202, "{}", &[]),
            "write/harness/x",
            &yaml,
            false,
            test_opts(Some(db), None),
        )
        .await;
        assert!(started.elapsed() >= Duration::from_millis(150));
        assert_eq!(statuses(&r), [StepStatus::Fail]);
        let lines = r.steps[0].lines.join("\n");
        assert!(
            lines.contains("masih berbeda setelah settle 150 ms"),
            "{lines}"
        );
        assert!(lines.contains("db[tabVersion]"), "{lines}");
        // Antrean job oracle tidak pernah idle: gagal walau dump sama (keadaan antara tidak bisa dipercaya).
        let jobs: FakeJobs = Arc::new(|| Ok(3));
        let empty: FakeDb = Arc::new(|_, _, _| Ok(Vec::new()));
        let (_, r) = run_with(
            fixed(202, "{}", &[]),
            fixed(202, "{}", &[]),
            "write/harness/x",
            &yaml,
            false,
            test_opts(Some(empty.clone()), Some(jobs)),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Fail]);
        assert!(
            r.steps[0].lines[0].contains("belum idle saat settle habis (3 job)"),
            "{:?}",
            r.steps[0].lines
        );
        // Pembaca antrean gagal (docker tidak tersedia): gagal dengan alasannya.
        let jobs: FakeJobs = Arc::new(|| Err("docker: izin ditolak".into()));
        let (_, r) = run_with(
            fixed(202, "{}", &[]),
            fixed(202, "{}", &[]),
            "write/harness/x",
            &yaml,
            false,
            test_opts(Some(empty), Some(jobs)),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Fail]);
        assert!(r.steps[0].lines[0].contains("oracle_jobs_idle: docker: izin ditolak"));
    }

    const VOLATILE: &str = r#"
name: write/naming/x
milestone: M3
volatile: ['KTS-\d{5}']
steps:
  - name: insert
    request: { method: POST, path: /api/resource/KT Submittable }
    expect_same: [status, body, raw]
"#;

    #[tokio::test]
    async fn volatile_only_in_self_check() {
        let a = || fixed(200, r#"{"data":{"name":"KTS-00010","title":"x"}}"#, &[]);
        let b = || fixed(200, r#"{"data":{"name":"KTS-00011","title":"x"}}"#, &[]);
        let run = |self_check: bool, always: bool| async move {
            let mut o = test_opts(None, None);
            o.volatile_always = always;
            run_with(a(), b(), "write/naming/x", VOLATILE, self_check, o)
                .await
                .1
        };
        let r = run(true, false).await;
        assert_eq!(statuses(&r), [StepStatus::Pass], "{:?}", r.steps[0].lines);
        // Oracle vs Karat: literal (counter sama setelah pemulihan).
        let r = run(false, false).await;
        assert_eq!(statuses(&r), [StepStatus::Fail]);
        assert!(
            r.steps[0].lines[0].contains("KTS-00010"),
            "{:?}",
            r.steps[0].lines
        );
        // DIFFTEST_VOLATILE=always (run tanpa pemulihan oracle).
        let r = run(false, true).await;
        assert_eq!(statuses(&r), [StepStatus::Pass]);
        // Tanpa volatile di skenario, self-check pun gagal.
        let mut o = test_opts(None, None);
        o.volatile_always = true;
        let (_, r) = run_with(
            a(),
            b(),
            "write/naming/x",
            &VOLATILE.replace("volatile: ['KTS-\\d{5}']\n", ""),
            true,
            o,
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Fail]);
    }

    /// Server yang memantulkan target request di body (untuk melihat `${uniq}` yang dikirim).
    fn echo() -> Respond {
        Arc::new(|_: &str, target: &str| {
            json_resp(200, &json!({"target": target}).to_string(), &[])
        })
    }

    #[tokio::test]
    async fn uniq_is_per_execution_literal_or_masked() {
        let yaml = r#"
name: write/harness/x
milestone: M3
vars: { t: "e2e-${uniq}-nama" }
steps:
  - name: a
    request: { method: GET, path: "/x/${t}" }
    expect_same: [status, body, raw]
"#;
        // Self-check: nilai berbeda per sisi, keduanya <UNIQ>.
        let (mut runner, r) = run_with(
            echo(),
            echo(),
            "write/harness/x",
            yaml,
            true,
            test_opts(None, None),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Pass], "{:?}", r.steps[0].lines);
        // Oracle vs Karat: sama di kedua sisi, unik per eksekusi skenario.
        let (_, r) = run_with(
            echo(),
            echo(),
            "write/harness/x",
            yaml,
            false,
            test_opts(None, None),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Pass]);
        let l = Loaded {
            path: PathBuf::from("scenarios/write/harness/x.yaml"),
            rel: "write/harness/x".into(),
            scenario: serde_yaml_ng::from_str(yaml).unwrap(),
            generated: false,
        };
        let s1 = runner.new_sides(&l.scenario).unwrap();
        let s2 = runner.new_sides(&l.scenario).unwrap();
        let t = |s: &Side| s.vars["t"].as_str().unwrap().to_owned();
        // uniq_base("1765180000", 42) = "176518000000042", lalu nomor eksekusi (1 dipakai run di atas).
        assert_eq!(t(&s1[0]), "e2e-1765180000000422a-nama");
        assert_eq!(t(&s1[1]), "e2e-1765180000000422b-nama");
        assert_eq!(t(&s2[0]), "e2e-1765180000000423a-nama");
        // Self-check: kedua nilai disamarkan di kedua sisi (list yang memuat dokumen sisi lain tetap simetris).
        let mut v = json!({"a": t(&s1[0]), "b": t(&s1[1])});
        mask_plain(&mut v, &s1[1].norm);
        assert_eq!(v, json!({"a": "e2e-<UNIQ>-nama", "b": "e2e-<UNIQ>-nama"}));
    }

    #[tokio::test]
    async fn decrypt_compares_plaintext() {
        let yaml = r#"
name: write/validate/x
milestone: M3
steps:
  - name: simpan
    request: { method: GET, path: /x }
    expect_same: [status]
    db_check:
      - { table: __Auth, where: "doctype = 'KT Types'", decrypt: [password] }
"#;
        let fake = |ta: &'static str, tb: &'static str| -> FakeDb {
            Arc::new(move |side, _, _| {
                let tok = if side == 0 { ta } else { tb };
                Ok(vec![drow(&[
                    ("doctype", Some("KT Types")),
                    ("name", Some("e2e-1-p")),
                    ("fieldname", Some("password")),
                    ("password", Some(tok)),
                    ("encrypted", Some("1")),
                ])])
            })
        };
        let run = |db: FakeDb, yaml: String| async move {
            run_with(
                fixed(200, "{}", &[]),
                fixed(200, "{}", &[]),
                "write/validate/x",
                &yaml,
                false,
                test_opts(Some(db), None),
            )
            .await
            .1
        };
        // Token beda (IV dan waktu acak per sisi), plaintext sama.
        let r = run(fake(TOKEN_A, TOKEN_B), yaml.to_owned()).await;
        assert_eq!(statuses(&r), [StepStatus::Pass], "{:?}", r.steps[0].lines);
        // Tanpa decrypt: token dibandingkan apa adanya.
        let r = run(
            fake(TOKEN_A, TOKEN_B),
            yaml.replace(", decrypt: [password]", ""),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Fail]);
        // Token rusak: selisih eksplisit, bukan panik, walau kedua sisi sama-sama rusak.
        let r = run(fake("bukan-token", "bukan-token"), yaml.to_owned()).await;
        assert_eq!(statuses(&r), [StepStatus::Fail]);
        assert!(
            r.steps[0]
                .lines
                .iter()
                .any(|l| l.contains("decrypt `password` baris 0: InvalidToken")),
            "{:?}",
            r.steps[0].lines
        );
    }

    /// Server dengan login/logout (cookie `sid`) dan respons tetap untuk path lain.
    fn with_login(sid: &'static str, body: &'static str) -> Respond {
        Arc::new(move |_: &str, target: &str| {
            if target == "/api/method/login" {
                let cookie = format!("sid={sid}; Expires=Mon, 14 Dec 2026 07:02:49 GMT; Path=/");
                json_resp(
                    200,
                    r#"{"message":"Logged In"}"#,
                    &[("Set-Cookie", cookie.as_str())],
                )
            } else {
                json_resp(200, body, &[])
            }
        })
    }

    #[tokio::test]
    async fn client_ip_sid_hash_and_db_name_are_masked_per_side() {
        const SID_A: &str = "aaaaaaaaaa1111111111aaaaaaaaaa1111111111aaaaaaaaaa111111";
        const SID_B: &str = "bbbbbbbbbb2222222222bbbbbbbbbb2222222222bbbbbbbbbb222222";
        let yaml = r#"
name: write/harness/x
as: Administrator
milestone: M3
steps:
  - name: a
    request: { method: GET, path: /x }
    expect_same: [status, body]
    db_check:
      - { table: tabSessions, where: "user = 'Administrator'" }
"#;
        let db: FakeDb = Arc::new(|side, table, where_clause| {
            let (ip, sid) = if side == 0 {
                ("10.0.2.1", SID_A)
            } else {
                ("127.0.0.1", SID_B)
            };
            Ok(match table {
                "tabUser" => {
                    assert_eq!(where_clause, Some("`name` = 'Administrator'"));
                    vec![drow(&[
                        ("last_ip", Some(ip)),
                        ("name", Some("Administrator")),
                    ])]
                }
                _ => vec![drow(&[
                    ("user", Some("Administrator")),
                    ("sid", Some(karat_auth::session::hash_sid(sid).as_str())),
                    (
                        "sessiondata",
                        Some(format!("{{\"session_ip\":\"{ip}\"}}").as_str()),
                    ),
                ])],
            })
        });
        let a = with_login(
            SID_A,
            r#"{"exception":"(1146, \"Table '_3e181f3821d6dfc2.tabNope' doesn't exist\")"}"#,
        );
        let b = with_login(
            SID_B,
            r#"{"exception":"(1146, \"Table 'karat_m3s03.tabNope' doesn't exist\")"}"#,
        );
        let (_, r) = run_with(
            a,
            b,
            "write/harness/x",
            yaml,
            false,
            test_opts(Some(db), None),
        )
        .await;
        // IP klien (`tabUser.last_ip` setelah login), sha256(sid), dan nama DB di pesan 1146 tersamar per sisi.
        assert_eq!(statuses(&r), [StepStatus::Pass], "{:?}", r.steps[0].lines);
    }

    #[tokio::test]
    async fn isolation_reset_is_not_run_yet() {
        let yaml = r#"
name: write/naming/x
milestone: M3
isolation: reset
steps:
  - name: a
    request: { method: GET, path: /x }
    expect_same: [status]
"#;
        let (_, r) = run_with(
            echo(),
            echo(),
            "write/naming/x",
            yaml,
            true,
            test_opts(None, None),
        )
        .await;
        assert!(r.failed());
        assert!(r.steps.is_empty());
        assert!(r.setup_error.unwrap().starts_with("TIDAK-DIJALANKAN"));
    }

    #[tokio::test]
    async fn child_rows_order_does_not_depend_on_hash_names() {
        let yaml = r#"
name: write/child/x
milestone: M3
steps:
  - name: a
    request: { method: GET, path: /x }
    expect_same: [status]
    db_check: [{ table: tabKT Child, where: "parent = 'KTP-1'" }]
"#;
        let c = "2026-12-08 10:00:00.000001";
        let db: FakeDb = Arc::new(move |side, _, _| {
            let names = if side == 0 {
                ["a0000aaaa1", "b0000bbbb2"]
            } else {
                ["d0000dddd4", "c0000cccc3"]
            };
            // Urutan SQL `name` berbeda per sisi; idx ganda.
            Ok(vec![
                drow(&[
                    ("name", Some(names[0])),
                    ("creation", Some(c)),
                    ("idx", Some("1")),
                    ("qty", Some("2")),
                ]),
                drow(&[
                    ("name", Some(names[1])),
                    ("creation", Some(c)),
                    ("idx", Some("1")),
                    ("qty", Some("1")),
                ]),
            ])
        });
        let (_, r) = run_with(
            echo(),
            echo(),
            "write/child/x",
            yaml,
            false,
            test_opts(Some(db), None),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Pass], "{:?}", r.steps[0].lines);
    }

    /// v1 Tier B (K6b ADR 0002): pesan MariaDB 1064 memuat teks SQL klien.
    const ORACLE_1064: &str = r#"{"exception":"MySQLdb.ProgrammingError: (1064, \"You have an error in your SQL syntax; near 'REGEX x' at line 1\")","exc_type":"ProgrammingError","exc":"[\"Traceback\"]"}"#;
    const KARAT_1064: &str = r#"{"exception":"MySQLdb.ProgrammingError: (1064, \"You have an error in your SQL syntax; near 'REGEXP ?' at line 1\")","exc_type":"ProgrammingError","exc":"[\"x\"]"}"#;
    const KARAT_1054: &str = r#"{"exception":"MySQLdb.OperationalError: (1054, \"Unknown column 'x' in 'WHERE'\")","exc_type":"ProgrammingError","exc":"[\"x\"]"}"#;

    const TIER_B: &str = r#"
name: read/x
steps:
  - name: regex
    request: { method: GET, path: /api/method/frappe.client.get_list }
    expect_same: [error_shape, body, raw]
    deviation: DEV-23
"#;

    fn fixed(
        status: u16,
        body: &'static str,
        extra: &'static [(&'static str, &'static str)],
    ) -> Respond {
        std::sync::Arc::new(move |_: &str, _: &str| json_resp(status, body, extra))
    }

    #[tokio::test]
    async fn deviation_excuses_text_but_not_error_shape() {
        // Teks Tier B berbeda, bentuk sama: DEV.
        let r = run_pair(
            fixed(500, ORACLE_1064, &[]),
            fixed(500, KARAT_1064, &[]),
            TIER_B,
            false,
        )
        .await;
        let st = &r.steps[0];
        assert_eq!(st.status, StepStatus::Deviation, "{:?}", st.lines);
        assert!(st.lines.iter().any(|l| l.starts_with("body.exception")));
        assert!(!r.failed());
        // Kelas di exception berbeda: error_shape berbeda, deviasi tidak memaafkan.
        let r = run_pair(
            fixed(500, ORACLE_1064, &[]),
            fixed(500, KARAT_1054, &[]),
            TIER_B,
            false,
        )
        .await;
        let st = &r.steps[0];
        assert_eq!(st.status, StepStatus::Fail, "{:?}", st.lines);
        assert!(
            st.lines
                .iter()
                .any(|l| l.contains("error_shape.exception: oracle=\"MySQLdb.ProgrammingError\"")),
            "{:?}",
            st.lines
        );
        // Status berbeda juga terlihat di error_shape.
        let r = run_pair(
            fixed(500, ORACLE_1064, &[]),
            fixed(417, ORACLE_1064, &[]),
            TIER_B,
            false,
        )
        .await;
        assert_eq!(r.steps[0].status, StepStatus::Fail);
    }

    #[tokio::test]
    async fn self_check_does_not_excuse_deviation() {
        let r = run_pair(
            fixed(500, ORACLE_1064, &[]),
            fixed(500, KARAT_1064, &[]),
            TIER_B,
            true,
        )
        .await;
        assert_eq!(r.steps[0].status, StepStatus::Fail);
        assert!(r.failed());
        let same = run_pair(
            fixed(500, ORACLE_1064, &[]),
            fixed(500, ORACLE_1064, &[]),
            TIER_B,
            true,
        )
        .await;
        assert_eq!(
            same.steps[0].status,
            StepStatus::Pass,
            "{:?}",
            same.steps[0].lines
        );
    }

    /// RULE2-0/RULE2-2 (review M2): `added` v2 meta hanya dari worker oracle yang baru membangun FormMeta. Dengan
    /// `deviation` self-check gagal dan selisih lain ikut dimaafkan; `ignore` membuang key itu saja di semua mode.
    #[tokio::test]
    async fn ignore_strips_key_in_all_modes_and_keeps_rest_strict() {
        const WITH_ADDED: &str = r#"{"data":{"name":"User","links":[{"link_doctype":"Contact","added":false,"group":"P"}]}}"#;
        const WITHOUT: &str =
            r#"{"data":{"name":"User","links":[{"link_doctype":"Contact","group":"P"}]}}"#;
        const OTHER: &str =
            r#"{"data":{"name":"User","links":[{"link_doctype":"Kontak","group":"P"}]}}"#;
        const SPACED: &str =
            r#"{"data": {"name":"User","links":[{"link_doctype":"Contact","group":"P"}]}}"#;
        let ignore = r#"
name: read/x
steps:
  - name: v2 meta
    request: { method: GET, path: /api/v2/doctype/User/meta }
    expect_same: [status, body, raw]
    ignore: [{ path: "body.data.links[*].added", deviation: DEV-22 }]
"#;
        let deviation = r#"
name: read/x
steps:
  - name: v2 meta
    request: { method: GET, path: /api/v2/doctype/User/meta }
    expect_same: [status, body, raw]
    deviation: DEV-22
"#;
        // Self-check (oracle#1 dengan `added`, oracle#2 tanpa): deviation gagal, ignore lulus.
        let r = run_pair(
            fixed(200, WITH_ADDED, &[]),
            fixed(200, WITHOUT, &[]),
            deviation,
            true,
        )
        .await;
        assert_eq!(r.steps[0].status, StepStatus::Fail);
        for self_check in [true, false] {
            let r = run_pair(
                fixed(200, WITH_ADDED, &[]),
                fixed(200, WITHOUT, &[]),
                ignore,
                self_check,
            )
            .await;
            assert_eq!(
                r.steps[0].status,
                StepStatus::Pass,
                "{:?}",
                r.steps[0].lines
            );
        }
        // Selisih lain: deviation memaafkannya (DEV), ignore tidak (FAIL), di body maupun hanya di raw.
        let r = run_pair(
            fixed(200, WITH_ADDED, &[]),
            fixed(200, OTHER, &[]),
            deviation,
            false,
        )
        .await;
        assert_eq!(r.steps[0].status, StepStatus::Deviation);
        for other in [OTHER, SPACED] {
            let r = run_pair(
                fixed(200, WITH_ADDED, &[]),
                fixed(200, other, &[]),
                ignore,
                false,
            )
            .await;
            assert_eq!(r.steps[0].status, StepStatus::Fail, "{other}");
            assert!(r.failed());
        }
    }

    #[tokio::test]
    async fn unordered_keys_allow_and_head_end_to_end() {
        let yaml = r#"
name: read/x
steps:
  - name: v2 bintang
    request: { method: GET, path: /api/v2/document/KT Simple }
    expect_same: [status, body, "body.data[0].$keys"]
    unordered_keys: ["body.data[*]"]
  - name: tanpa unordered_keys
    request: { method: GET, path: /api/v2/document/KT Simple }
    expect_same: [body]
  - name: lupa [*]
    request: { method: GET, path: /api/v2/document/KT Simple }
    expect_same: [status]
    unordered_keys: [body.data]
    deviation: DEV-14
  - name: 405
    request: { method: POST, path: /api/v2/doctype/KT Simple/meta }
    expect_same: [status, headers.allow]
  - name: head
    request: { method: HEAD, path: /api/v2/document/KT Simple }
    expect_same: [status, headers.content-length, headers.content-type]
"#;
        let a: Respond = std::sync::Arc::new(|m: &str, _: &str| match m {
            "POST" => json_resp(405, "", &[("Allow", "GET, HEAD")]),
            _ => json_resp(
                200,
                r#"{"data":[{"name":"kt-simple-seed-1","title":"Alpha","qty":1}]}"#,
                &[],
            ),
        });
        let b: Respond = std::sync::Arc::new(|m: &str, _: &str| match m {
            "POST" => json_resp(405, "", &[("Allow", "HEAD, GET")]),
            _ => json_resp(
                200,
                r#"{"data":[{"qty":1,"name":"kt-simple-seed-1","title":"Alpha"}]}"#,
                &[],
            ),
        });
        let r = run_pair(a, b, yaml, false).await;
        let st: Vec<_> = r.steps.iter().map(|s| s.status).collect();
        assert_eq!(
            st,
            [
                StepStatus::Pass,
                StepStatus::Fail,
                StepStatus::Fail,
                StepStatus::Pass,
                StepStatus::Pass
            ],
            "{:#?}",
            r.steps
        );
        assert!(r.steps[1].lines[0].contains("urutan key berbeda"));
        // Salah tulis path tidak dimaafkan deviasi.
        assert!(
            r.steps[2].lines[0].contains("maksudnya `body.data[*]`"),
            "{:?}",
            r.steps[2].lines
        );
    }

    #[test]
    fn failed_report_flags() {
        let mut r = ScenarioReport {
            name: "x".into(),
            path: PathBuf::new(),
            user: "Guest".into(),
            milestone: "M1".into(),
            generated: false,
            setup_error: None,
            steps: vec![StepReport {
                name: "a".into(),
                status: StepStatus::Deviation,
                http: None,
                deviation: Some("DEV-1".into()),
                lines: vec!["x".into()],
            }],
        };
        assert!(!r.failed());
        r.steps[0].status = StepStatus::Fail;
        assert!(r.failed());
    }
}
