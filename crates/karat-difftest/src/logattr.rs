//! Atribusi log D-4 Karat (H5, docs/m4/plan.md tahap S3; M4-D3).
//!
//! Stub D-4 Karat menulis `NotImplementedError: Karat M1: …` ke log server (tracing JSON, `karat_http::pipeline`).
//! Respons stub bisa kebetulan sama dengan oracle setelah normalisasi, atau error-nya terjadi di luar respons (job
//! after-commit), jadi log dibaca per langkah: offset log dicatat sebelum dan sesudah tiap langkah, lalu sekali lagi di
//! akhir skenario. Baris yang muncul sebelum langkah pertama (login persiapan) diatribusikan ke langkah pertama, baris
//! yang muncul sebelum langkah berikutnya (efek asinkron) ke langkah sebelumnya, dan sisa akhir skenario ke langkah
//! terakhir.
//!
//! Akhir skenario (O5, K-M5-58; ADR 0009 "Usulan O5"): dengan [`KaratLog::barrier`] harness mengirim request penanda
//! ([`BARRIER_PATH`] ber-header [`BARRIER_HEADER`]) ke Karat. `karat serve` (env `KARAT_LOG_BARRIER=1`,
//! `karat_http::log_barrier`) menunggu semua task terdaftarnya (siklus request lain, after-response) selesai lalu
//! menulis baris [`BARRIER_MESSAGE`] sebelum menjawab, jadi begitu respons penanda tiba semua baris task skenario ini
//! sudah ada di log; job worker dibuktikan selesai dengan satu pembacaan antrean Karat nol (worker menulis baris
//! galatnya sebelum ack). Baris penanda yang tidak ada (server tanpa penanda) atau `idle=false` (task masih berjalan
//! sesudah batas tunggu Karat) menggagalkan langkah terakhir di mode tegas ([`barrier_failure`]), lalu harness jatuh ke
//! jeda [`END_PAUSE`]. Tanpa [`KaratLog::barrier`] (jalan kembali `DIFFTEST_LOG_BARRIER=0`) dan untuk skenario
//! ber-langkah realtime (handler socket.io tidak terdaftar di task Karat) jeda tetap [`END_PAUSE`] dipakai.
//!
//! Ketegasan (M4-D3): `--milestone` ≥ M4 dan skenario bergerbang = langkah `GAGAL D4-LOG` (langkah DEV tetap DEV,
//! barisnya dicatat sebagai dimaafkan); selain itu baris `D4-LOG (laporan)` tanpa mengubah status. Uji paralel
//! (`karat-difftest parallel`) dan property test tidak diatribusikan.

use crate::report::is_gating;
use crate::runner::{StepReport, StepStatus};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Penanda pesan stub D-4 (`karat_core` `NotImplementedError` "Karat M1: …").
pub const D4_MARK: &str = "Karat M1:";

/// Jeda di akhir skenario sebelum sisa log dibaca (tanpa penanda, skenario realtime, atau penanda gagal).
pub const END_PAUSE: Duration = Duration::from_millis(200);

/// Request penanda O5: `GET /api/method/ping` (Guest, tanpa efek samping) ber-header [`BARRIER_HEADER`].
pub const BARRIER_PATH: &str = "/api/method/ping";
/// Header id penanda (`karat_http::log_barrier::HEADER`).
pub const BARRIER_HEADER: &str = "X-Karat-Log-Barrier";
/// Pesan baris penanda (`karat_http::log_barrier::MESSAGE`).
pub const BARRIER_MESSAGE: &str = "penghalang log";
/// Batas tunggu respons penanda: batas tunggu task di Karat (`karat_http::tasks::DRAIN_TIMEOUT`, 30 dtk) + 10 dtk.
pub const BARRIER_TIMEOUT: Duration = Duration::from_secs(40);

/// Milestone gerbang pertama yang tegas (M4-D3).
pub const STRICT_FROM: u32 = 4;

/// Awalan baris laporan langkah.
pub const PREFIX_FAIL: &str = "GAGAL D4-LOG";
pub const PREFIX_REPORT: &str = "D4-LOG (laporan)";
pub const PREFIX_EXCUSED: &str = "D4-LOG (dimaafkan";

/// Panjang maksimum ringkasan satu baris log.
const MAX_SUMMARY: usize = 400;

/// Batas baca per panggilan (log yang tumbuh luar biasa cepat dibaca bertahap).
const MAX_READ: u64 = 16 * 1024 * 1024;

/// Konfigurasi `--karat-log` (env `DIFFTEST_KARAT_LOG`).
#[derive(Debug, Clone)]
pub struct KaratLog {
    pub path: PathBuf,
    /// Milestone gerbang run (`--milestone`); `None` = mode laporan.
    pub gate: Option<u32>,
    /// O5 (K-M5-58): akhir skenario lewat request penanda, bukan jeda [`END_PAUSE`] (`--log-barrier`, env
    /// `DIFFTEST_LOG_BARRIER`; `scripts/difftest.sh` menyalakannya bersama `KARAT_LOG_BARRIER=1` untuk `karat serve`).
    pub barrier: bool,
}

impl KaratLog {
    /// Skenario ber-milestone `milestone` dinilai tegas?
    pub fn strict_for(&self, milestone: &str) -> bool {
        self.gate.is_some_and(|g| g >= STRICT_FROM) && is_gating(milestone, self.gate)
    }

    pub fn mode(&self) -> &'static str {
        if self.gate.is_some_and(|g| g >= STRICT_FROM) {
            "tegas untuk skenario bergerbang"
        } else {
            "laporan"
        }
    }

    /// Cara akhir skenario menunggu sisa log (dicetak `main.rs`).
    pub fn end_mode(&self) -> &'static str {
        if self.barrier {
            "penghalang log O5 (request penanda + antrean job Karat; realtime tetap END_PAUSE)"
        } else {
            "jeda END_PAUSE 200 ms (tanpa penghalang log O5)"
        }
    }
}

/// Baris penanda O5 yang ditemukan di log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarrierMark {
    /// Semua task terdaftar Karat selesai sebelum baris ditulis.
    pub idle: bool,
    /// Task terdaftar yang masih berjalan saat baris ditulis.
    pub pending: u64,
}

/// Baris log JSON penanda `id` (`fields.message` = [`BARRIER_MESSAGE`], `fields.log_barrier` = `id`), `None` bila
/// `line` bukan penanda itu. `idle` yang tidak terbaca dianggap salah (gagal tertutup).
pub fn barrier_mark(line: &str, id: &str) -> Option<BarrierMark> {
    if !line.contains(BARRIER_MESSAGE) || !line.contains(id) {
        return None;
    }
    let v: Value = serde_json::from_str(line).ok()?;
    let f = v.get("fields")?;
    if f.get("message").and_then(Value::as_str) != Some(BARRIER_MESSAGE)
        || f.get("log_barrier").and_then(Value::as_str) != Some(id)
    {
        return None;
    }
    Some(BarrierMark {
        idle: f.get("idle").and_then(Value::as_bool).unwrap_or(false),
        pending: f.get("pending").and_then(Value::as_u64).unwrap_or(0),
    })
}

/// Baris laporan penanda O5 yang gagal (`why`) untuk langkah terakhir: `GAGAL D4-LOG` di mode tegas, selain itu
/// laporan. Penanda yang gagal berarti baris D-4 terlambat skenario ini mungkin belum terbaca, jadi mode tegas tidak
/// boleh hijau.
pub fn barrier_failure(strict: bool, why: &str) -> String {
    let prefix = if strict { PREFIX_FAIL } else { PREFIX_REPORT };
    format!("{prefix}{}: {why} (O5, K-M5-58)", Phase::After.note())
}

/// Pembaca ekor log: baris lengkap sejak offset terakhir.
#[derive(Debug)]
pub struct LogTail {
    path: PathBuf,
    offset: u64,
    partial: Vec<u8>,
    /// Kegagalan baca pertama (dilaporkan sekali).
    pub error: Option<String>,
}

impl LogTail {
    /// Mulai di akhir file sekarang (file belum ada = offset 0).
    pub fn at_end(path: &Path) -> Self {
        let offset = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        LogTail {
            path: path.to_path_buf(),
            offset,
            partial: Vec::new(),
            error: None,
        }
    }

    /// Baris lengkap baru sejak panggilan sebelumnya. File yang menyusut (dipotong/diganti) dibaca dari awal.
    pub fn read_new(&mut self) -> Vec<String> {
        match self.try_read() {
            Ok(lines) => lines,
            Err(e) => {
                self.error.get_or_insert(e);
                Vec::new()
            }
        }
    }

    fn try_read(&mut self) -> Result<Vec<String>, String> {
        let mut f = match std::fs::File::open(&self.path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(format!("{}: {e}", self.path.display())),
        };
        let len = f
            .metadata()
            .map_err(|e| format!("{}: {e}", self.path.display()))?
            .len();
        if len < self.offset {
            self.offset = 0;
            self.partial.clear();
        }
        let mut lines = Vec::new();
        while self.offset < len {
            f.seek(SeekFrom::Start(self.offset))
                .map_err(|e| format!("{}: {e}", self.path.display()))?;
            let want = (len - self.offset).min(MAX_READ);
            let mut buf = Vec::new();
            let got = (&mut f)
                .take(want)
                .read_to_end(&mut buf)
                .map_err(|e| format!("{}: {e}", self.path.display()))?;
            if got == 0 {
                break;
            }
            self.offset += got as u64;
            self.partial.extend_from_slice(&buf);
            while let Some(pos) = self.partial.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = self.partial.drain(..=pos).collect();
                lines.push(String::from_utf8_lossy(&line[..pos]).into_owned());
            }
        }
        Ok(lines)
    }
}

/// Ringkasan baris log D-4 (`None` bila bukan D-4). Tracing JSON: `<METHOD> <path>: <error>`; selain itu baris mentah.
pub fn d4_summary(line: &str) -> Option<String> {
    if !line.contains(D4_MARK) {
        return None;
    }
    let text = match serde_json::from_str::<Value>(line) {
        Ok(v) => {
            let s = |p: &str| v.pointer(p).and_then(Value::as_str);
            let msg = s("/fields/error")
                .or_else(|| s("/fields/message"))
                .unwrap_or(line);
            let path = s("/fields/path").or_else(|| s("/span/path"));
            match (s("/span/method"), path) {
                (Some(m), Some(p)) => format!("{m} {p}: {msg}"),
                (None, Some(p)) => format!("{p}: {msg}"),
                _ => msg.to_owned(),
            }
        }
        Err(_) => line.trim().to_owned(),
    };
    Some(truncate(&text, MAX_SUMMARY))
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_owned();
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &s[..end])
}

/// Asal baris terhadap langkah tujuan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Sebelum langkah pertama (persiapan skenario: login, reset).
    Setup,
    /// Selama langkah.
    Step,
    /// Sesudah langkah (sebelum langkah berikutnya, atau jeda akhir skenario).
    After,
}

impl Phase {
    fn note(self) -> &'static str {
        match self {
            Phase::Setup => " [persiapan skenario]",
            Phase::Step => "",
            Phase::After => " [sesudah langkah]",
        }
    }
}

/// Baris D-4 per indeks langkah skenario.
#[derive(Debug, Default)]
pub struct Attribution {
    pub by_step: BTreeMap<usize, Vec<(Phase, String)>>,
}

impl Attribution {
    /// Catat baris log `lines` (hanya yang D-4) untuk langkah `step`.
    pub fn add(&mut self, step: usize, phase: Phase, lines: &[String]) {
        for s in lines.iter().filter_map(|l| d4_summary(l)) {
            self.by_step.entry(step).or_default().push((phase, s));
        }
    }

    pub fn is_empty(&self) -> bool {
        self.by_step.is_empty()
    }
}

/// Terapkan atribusi ke laporan langkah (`steps` = langkah skenario, tanpa langkah dbdiff). `strict`: langkah
/// tidak-DEV menjadi FAIL. Atribusi untuk indeks di luar `steps` dikembalikan sebagai baris (untuk `setup_error`).
pub fn apply(steps: &mut [StepReport], attr: Attribution, strict: bool) -> Vec<String> {
    let mut orphan = Vec::new();
    for (i, found) in attr.by_step {
        let Some(st) = steps.get_mut(i) else {
            orphan.extend(
                found
                    .into_iter()
                    .map(|(p, s)| format!("{PREFIX_REPORT}{}: {s}", p.note())),
            );
            continue;
        };
        let prefix = match (strict, st.status) {
            (false, _) => PREFIX_REPORT.to_owned(),
            (true, StepStatus::Deviation) => format!(
                "{PREFIX_EXCUSED} {})",
                st.deviation.as_deref().unwrap_or("deviasi")
            ),
            (true, _) => {
                st.status = StepStatus::Fail;
                PREFIX_FAIL.to_owned()
            }
        };
        for (p, s) in found {
            st.lines.push(format!("{prefix}{}: {s}", p.note()));
        }
    }
    orphan
}

/// Jumlah baris D-4 di laporan langkah (dipakai ringkasan run).
pub fn count_lines(steps: &[StepReport]) -> usize {
    steps
        .iter()
        .flat_map(|s| &s.lines)
        .filter(|l| is_d4_line(l))
        .count()
}

/// Baris laporan hasil [`apply`].
pub fn is_d4_line(l: &str) -> bool {
    l.starts_with(PREFIX_FAIL) || l.starts_with(PREFIX_REPORT) || l.starts_with(PREFIX_EXCUSED)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::io::Write;

    const JSON_D4: &str = r#"{"timestamp":"2026-12-11T02:19:04.988329Z","level":"ERROR","fields":{"message":"exception","exc_type":"NotImplementedError","error":"NotImplementedError: Karat M1: field reportview berbentuk ekspresi SQL","path":"/api/resource/KT Simple"},"target":"karat_http::pipeline","span":{"method":"GET","path":"/api/resource/KT%20Simple","queries":0,"site":"karat.localhost","user":"user_limited@example.com","name":"request"}}"#;
    const JSON_OK: &str = r#"{"timestamp":"2026-12-11T02:19:05Z","level":"INFO","fields":{"message":"request selesai"},"target":"karat_http::pipeline"}"#;

    fn step(status: StepStatus, dev: Option<&str>) -> StepReport {
        StepReport {
            name: "x".into(),
            status,
            http: Some((200, 200)),
            deviation: dev.map(str::to_owned),
            lines: Vec::new(),
        }
    }

    #[test]
    fn ringkasan_baris_json_dan_mentah() {
        assert_eq!(
            d4_summary(JSON_D4).unwrap(),
            "GET /api/resource/KT Simple: NotImplementedError: Karat M1: field reportview berbentuk ekspresi SQL"
        );
        assert!(d4_summary(JSON_OK).is_none());
        assert_eq!(
            d4_summary("  ERROR Karat M1: mentah  ").unwrap(),
            "ERROR Karat M1: mentah"
        );
        let long = format!("Karat M1: {}", "é".repeat(400));
        let s = d4_summary(&long).unwrap();
        assert!(s.ends_with('…') && s.len() <= MAX_SUMMARY + '…'.len_utf8());
    }

    #[test]
    fn gerbang_tegas_hanya_m4_ke_atas_dan_bergerbang() {
        let log = |gate| KaratLog {
            path: PathBuf::from("x"),
            gate,
            barrier: false,
        };
        assert!(!log(None).strict_for("M1"));
        assert!(!log(Some(3)).strict_for("M1"));
        assert!(log(Some(4)).strict_for("M3"));
        assert!(log(Some(4)).strict_for("M4"));
        // Skenario di atas gerbang tidak bergerbang: hanya laporan.
        assert!(!log(Some(4)).strict_for("M5"));
        assert_eq!(log(Some(3)).mode(), "laporan");
    }

    /// Log palsu: baris ditulis bertahap seperti server, termasuk baris setengah jadi dan pemotongan file.
    #[test]
    fn ekor_log_per_langkah() {
        let dir = std::env::temp_dir().join(format!("karat-logattr-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("karat-serve.log");
        std::fs::write(&path, format!("{JSON_D4}\n")).unwrap();
        // Baris sebelum skenario tidak ikut.
        let mut tail = LogTail::at_end(&path);
        assert!(tail.read_new().is_empty());
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        write!(f, "{JSON_OK}\n{}", &JSON_D4[..20]).unwrap();
        assert_eq!(tail.read_new(), [JSON_OK]);
        writeln!(f, "{}", &JSON_D4[20..]).unwrap();
        assert_eq!(tail.read_new(), [JSON_D4]);
        drop(f);
        std::fs::write(&path, "Karat M1: baru\n").unwrap();
        assert_eq!(tail.read_new(), ["Karat M1: baru"]);
        assert!(tail.error.is_none());
        std::fs::remove_dir_all(&dir).unwrap();
        // File tidak ada: kosong tanpa error.
        let mut gone = LogTail::at_end(&dir.join("tidak-ada.log"));
        assert!(gone.read_new().is_empty() && gone.error.is_none());
    }

    #[test]
    fn atribusi_tegas_laporan_dan_dev() {
        let mut attr = Attribution::default();
        attr.add(0, Phase::Setup, &[JSON_D4.to_owned(), JSON_OK.to_owned()]);
        attr.add(1, Phase::Step, &[JSON_D4.to_owned()]);
        attr.add(2, Phase::After, &[JSON_D4.to_owned()]);
        attr.add(9, Phase::After, &[JSON_D4.to_owned()]);
        assert!(!attr.is_empty());
        let mut steps = vec![
            step(StepStatus::Pass, None),
            step(StepStatus::Deviation, Some("DEV-31")),
            step(StepStatus::Pass, None),
            step(StepStatus::Pass, None),
        ];
        let orphan = apply(&mut steps, attr, true);
        assert_eq!(steps[0].status, StepStatus::Fail);
        assert!(steps[0].lines[0].starts_with("GAGAL D4-LOG [persiapan skenario]: GET "));
        assert_eq!(steps[1].status, StepStatus::Deviation);
        assert!(steps[1].lines[0].starts_with("D4-LOG (dimaafkan DEV-31): "));
        assert_eq!(steps[2].status, StepStatus::Fail);
        assert!(steps[2].lines[0].starts_with("GAGAL D4-LOG [sesudah langkah]: "));
        assert_eq!(steps[3].status, StepStatus::Pass);
        assert_eq!(orphan.len(), 1);
        assert_eq!(count_lines(&steps), 3);

        // Mode laporan: status tidak berubah.
        let mut attr = Attribution::default();
        attr.add(0, Phase::Step, &[JSON_D4.to_owned()]);
        let mut steps = vec![step(StepStatus::Pass, None)];
        assert!(apply(&mut steps, attr, false).is_empty());
        assert_eq!(steps[0].status, StepStatus::Pass);
        assert!(steps[0].lines[0].starts_with("D4-LOG (laporan): GET "));
        assert!(is_d4_line(&steps[0].lines[0]));
    }

    /// O5: baris penanda Karat (bentuk `tracing_subscriber` JSON `karat_http::log_barrier::mark`) dikenali hanya untuk
    /// id dan pesan yang tepat; `idle` hilang atau bukan bool = tidak idle (gagal tertutup).
    #[test]
    fn baris_penanda_o5() {
        let line = |id: &str, idle: &str| {
            format!(
                r#"{{"timestamp":"2026-12-19T08:00:00.000000Z","level":"INFO","fields":{{"message":"penghalang log","log_barrier":"{id}","idle":{idle},"pending":2}},"target":"karat_http::log_barrier","span":{{"method":"GET","path":"/api/method/ping","name":"request"}},"spans":[]}}"#
            )
        };
        assert_eq!(
            barrier_mark(&line("o5-1-7", "true"), "o5-1-7"),
            Some(BarrierMark {
                idle: true,
                pending: 2
            })
        );
        assert_eq!(
            barrier_mark(&line("o5-1-7", "false"), "o5-1-7").map(|m| m.idle),
            Some(false)
        );
        assert_eq!(
            barrier_mark(&line("o5-1-7", "\"ya\""), "o5-1-7").map(|m| m.idle),
            Some(false)
        );
        // Id lain (skenario sebelumnya) atau id yang hanya awalan: bukan penanda ini.
        assert_eq!(barrier_mark(&line("o5-1-7", "true"), "o5-1-8"), None);
        assert_eq!(barrier_mark(&line("o5-1-71", "true"), "o5-1-7"), None);
        assert_eq!(barrier_mark(JSON_OK, "o5-1-7"), None);
        assert_eq!(barrier_mark("penghalang log o5-1-7", "o5-1-7"), None);
        assert_eq!(
            barrier_failure(true, "x"),
            "GAGAL D4-LOG [sesudah langkah]: x (O5, K-M5-58)"
        );
        assert!(barrier_failure(false, "x").starts_with(PREFIX_REPORT));
        assert!(is_d4_line(&barrier_failure(true, "x")));
    }

    /// Kontrak O5 dengan `karat-http` (tanpa dependency antar crate): pesan, header, dan path penanda sama dengan
    /// `crates/karat-http/src/log_barrier.rs`.
    #[test]
    fn kontrak_penanda_dengan_karat_http() {
        let src = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../karat-http/src/log_barrier.rs"
        ));
        assert!(src.contains(&format!("pub const MESSAGE: &str = \"{BARRIER_MESSAGE}\";")));
        assert!(src.contains(&format!(
            "pub const HEADER: &str = \"{}\";",
            BARRIER_HEADER.to_ascii_lowercase()
        )));
        assert!(src.contains("pub const ENV: &str = \"KARAT_LOG_BARRIER\";"));
        assert!(src.contains(&format!("`{} {BARRIER_PATH}`", "GET")));
    }
}
