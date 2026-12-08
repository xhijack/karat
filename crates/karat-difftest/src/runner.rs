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

use crate::db::{self, DbError};
use crate::diff::{Labels, diff_opt, drift};
use crate::encode::{form_body, query_string, request_target};
use crate::http::{CookieJar, HttpRequest, HttpResponse, Target, send};
use crate::normalize::{
    SideNorm, build_doc, mask, normalize_pair, placeholders_in, sort_keys_at, sort_unordered,
};
use crate::path::{ExpectPath, Root};
use crate::scenario::{Capture, DbCheck, Loaded, Scenario, Step, default_password};
use crate::template::{Vars, render_str, render_value, value_text};
use indexmap::IndexMap;
use serde_json::{Value, json};
use sqlx::mysql::{MySqlConnectOptions, MySqlConnection};
use std::path::PathBuf;
use std::time::Duration;

/// Toleransi pergeseran timestamp bawaan (detik).
pub const DEFAULT_TS_TOLERANCE: u64 = 300;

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
}

impl Side {
    fn new(target: &Target, sc: &Scenario, run_id: &str) -> Self {
        let mut vars: Vars = sc.vars.clone();
        vars.insert("host".into(), json!(target.host));
        vars.insert("origin".into(), json!(target.origin));
        vars.insert("user".into(), json!(sc.user()));
        vars.insert("run_id".into(), json!(run_id));
        Self {
            target: target.clone(),
            jar: CookieJar::default(),
            vars,
            norm: SideNorm::new(&target.host, &target.origin),
        }
    }

    /// Normalisasi baru (placeholder mulai dari 1 lagi) dengan cookie jar yang sama; `sid` tetap rahasia.
    fn reset_norm(&mut self) {
        self.norm = SideNorm::new(&self.target.host, &self.target.origin);
        if let Some(sid) = self.jar.get("sid") {
            self.norm.add_secret(sid, "<SID>");
        }
    }

    /// Terapkan `Set-Cookie` respons ke jar; nilai `sid` menjadi rahasia `<SID>`.
    fn absorb_cookies(&mut self, resp: &HttpResponse) {
        for (k, v) in &resp.headers {
            if k.eq_ignore_ascii_case("set-cookie") {
                self.jar.apply(v);
                if let Some(sid) = v
                    .strip_prefix("sid=")
                    .and_then(|r| r.split(';').next())
                    .filter(|s| !s.is_empty())
                {
                    self.norm.add_secret(sid, "<SID>");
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
    conns: [Option<MySqlConnection>; 2],
}

impl Runner {
    pub fn new(cfg: Config) -> Self {
        Self {
            cfg,
            conns: [None, None],
        }
    }

    pub fn config(&self) -> &Config {
        &self.cfg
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
        let mut sides = [
            Side::new(&self.cfg.a, sc, &self.cfg.run_id),
            Side::new(&self.cfg.b, sc, &self.cfg.run_id),
        ];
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
        let mut sides = [
            Side::new(&self.cfg.a, sc, &self.cfg.run_id),
            Side::new(&self.cfg.b, sc, &self.cfg.run_id),
        ];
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
        for (side, doc) in sides.iter().zip(prepared.iter_mut()) {
            if let Err(e) = mask(doc, &side.norm) {
                rep.lines.push(e.to_string());
                return rep;
            }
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
        let mut dumps = Vec::with_capacity(2);
        for (i, side) in sides.iter().enumerate() {
            let where_clause = match check.where_clause().map(|w| render_str(w, &side.vars)) {
                Some(Err(e)) => {
                    lines.push(format!("db_check {table} di {}: {e}", side.target.label));
                    return;
                }
                Some(Ok(w)) => Some(w),
                None => None,
            };
            match self
                .dump(i, table, where_clause.as_deref(), check.columns())
                .await
            {
                Ok(v) => dumps.push(v),
                Err(e) => {
                    lines.push(format!("db_check {table} di {}: {e}", side.target.label));
                    return;
                }
            }
        }
        let raw_a = dumps[0].clone();
        let raw_b = dumps[1].clone();
        let (mut da, mut db) = (dumps.remove(0), dumps.remove(0));
        let [sa, sb] = sides_mut(sides);
        if let Err(e) = normalize_pair(&mut da, &mut db, &mut sa.norm, &mut sb.norm) {
            lines.push(e.to_string());
            return;
        }
        let path = format!("db[{table}]");
        let d = diff_opt(&path, Some(&da), Some(&db), labels);
        if d.is_empty() {
            drift(&path, &raw_a, &raw_b, tol, labels, lines);
        } else {
            lines.extend(d);
        }
    }

    async fn dump(
        &mut self,
        side: usize,
        table: &str,
        where_clause: Option<&str>,
        columns: Option<&[String]>,
    ) -> Result<Value, DbError> {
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
        let r = db::dump_table(conn, table, where_clause, columns).await;
        if r.is_err() {
            // Koneksi mungkin rusak; buka ulang di pemakaian berikutnya.
            *slot = None;
        }
        r
    }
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
        let mut side = Side::new(&t, &sc, "r1");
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
