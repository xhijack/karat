//! Urutan run skenario dan titik dbdiff penuh (M3-D13, K17 docs/m3/handoff-keputusan.md "Adendum orchestrator 3").
//!
//! Dengan milestone gerbang (`--milestone`), skenario bergerbang dijalankan lebih dulu ([`gating_first`]) dan dbdiff
//! penuh (H6) diambil tepat setelah kelompok itu selesai, sebelum skenario di atas gerbang. Skenario di atas gerbang
//! tidak menentukan exit code, jadi tulisannya juga tidak boleh menentukan dbdiff penuh (Gerbang 3: `GET /desk`
//! user_limited di `write/api/csrf_user_desk` M4 hanya menulis di oracle). Langkah `dbdiff (isi DB)` milik skenario di
//! atas gerbang tetap dijalankan dan dilaporkan sebagai di luar gerbang. Tanpa gerbang (semua skenario bergerbang)
//! dbdiff penuh tetap diambil setelah semua skenario. Dengan `--repeat`, titiknya di putaran terakhir.
//!
//! Segmen sebelum reset (temuan review L7-04): skenario `isolation: reset` memulihkan **kedua** DB ke pristine
//! (`runner.rs:reset_side`, `dbdiff::reset_db`), sehingga efek semua skenario sebelumnya hilang sebelum titik dbdiff
//! penuh. Karena itu, di putaran terakhir, dbdiff penuh juga diambil tepat sebelum setiap skenario `isolation: reset`
//! di kelompok bergerbang bila ada skenario yang berjalan sejak titik sebelumnya. Setiap segmen dibandingkan dengan
//! aturan yang sama dan segmen yang berbeda menggagalkan run, jadi tulisan `auth/`, `desk/`, `read/` (tanpa dbdiff
//! skenario) dan tulisan tertunda skenario `write/**` sebelum reset ikut dibandingkan.

use crate::dbdiff::FullReport;
use crate::report::{Summary, is_gating, render_timed};
use crate::runner::ScenarioReport;
use crate::scenario::{Isolation, Loaded, milestone_rank};
use std::future::Future;

/// Pelaksana suite: satu skenario, dan dbdiff penuh kedua DB pada keadaan saat itu.
pub trait Exec {
    fn scenario(&mut self, l: &Loaded) -> impl Future<Output = ScenarioReport>;
    /// dbdiff penuh (H6); `Err` = dbdiff tidak bisa dijalankan (dihitung gagal).
    fn full_dbdiff(&mut self) -> impl Future<Output = Result<FullDbdiff, String>>;
}

/// Hasil dbdiff penuh: label kedua DB (`<db A> vs <db B>`) dan laporannya.
#[derive(Debug, Default)]
pub struct FullDbdiff {
    pub label: String,
    pub report: FullReport,
}

/// Titik pengambilan dbdiff penuh dalam run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FullPoint {
    /// Ada milestone gerbang (titik = akhir kelompok bergerbang putaran terakhir).
    pub gated: bool,
    /// Eksekusi skenario sebelum titik (semua putaran).
    pub before: usize,
    /// Skenario terakhir sebelum titik.
    pub last: Option<String>,
    /// Eksekusi skenario sesudah titik (di atas gerbang, putaran terakhir); tidak ikut dbdiff penuh.
    pub after: usize,
    /// Segmen L7-04: skenario `isolation: reset` yang berjalan tepat sesudah titik ini (`None` = titik utama K17).
    pub reset_next: Option<String>,
    /// Eksekusi sejak reset atau segmen sebelumnya: isi DB yang dibandingkan titik ini.
    pub since: usize,
}

impl FullPoint {
    pub fn describe(&self) -> String {
        let last = self
            .last
            .as_deref()
            .map(|n| format!(", terakhir {n}"))
            .unwrap_or_default();
        if let Some(reset) = &self.reset_next {
            return format!(
                "segmen sebelum reset {reset}: {} skenario sejak titik sebelumnya{last}; reset memulihkan kedua DB \
                 ke pristine sesudahnya (L7-04)",
                self.since
            );
        }
        let since = if self.since < self.before {
            format!(
                "; isi DB = {} skenario sejak reset terakhir (sebelumnya: segmen sebelum reset)",
                self.since
            )
        } else {
            String::new()
        };
        if self.gated {
            format!(
                "diambil setelah {} skenario bergerbang{last}; {} skenario di atas gerbang berjalan sesudahnya dan \
                 tidak ikut dbdiff penuh{since}",
                self.before, self.after
            )
        } else {
            format!(
                "diambil setelah semua {} skenario{last} (tanpa milestone gerbang){since}",
                self.before
            )
        }
    }
}

/// dbdiff penuh yang sudah diambil: titik dan hasilnya.
#[derive(Debug)]
pub struct FullOutcome {
    pub point: FullPoint,
    pub result: Result<FullDbdiff, String>,
}

impl FullOutcome {
    pub fn ok(&self) -> bool {
        self.result.as_ref().is_ok_and(|r| r.report.ok())
    }

    /// Laporan lengkap (dicetak di titiknya).
    pub fn render(&self) -> String {
        let kind = if self.point.reset_next.is_some() {
            "H6, L7-04"
        } else {
            "H6, K17"
        };
        let mut s = format!("--- dbdiff penuh ({kind}): {}\n", self.point.describe());
        match &self.result {
            Ok(r) => {
                s.push_str(&render_full(&r.label, &r.report));
            }
            Err(e) => {
                s.push_str(&format!(
                    "  dbdiff penuh tidak bisa dijalankan: {e}\n  => dbdiff GAGAL\n"
                ));
            }
        }
        s
    }

    /// Satu baris untuk ringkasan akhir run.
    pub fn summary_line(&self) -> String {
        format!(
            "dbdiff penuh: {} ({})",
            if self.ok() { "LULUS" } else { "GAGAL" },
            self.point.describe()
        )
    }
}

/// Baris ringkasan segmen L7-04 (kosong bila tidak ada segmen): jumlah, yang gagal disebut satu per satu.
pub fn segments_summary(segments: &[FullOutcome]) -> Vec<String> {
    if segments.is_empty() {
        return Vec::new();
    }
    let failed: Vec<&FullOutcome> = segments.iter().filter(|f| !f.ok()).collect();
    let mut out = vec![format!(
        "dbdiff penuh segmen sebelum reset (L7-04): {} diambil, {} LULUS, {} GAGAL",
        segments.len(),
        segments.len() - failed.len(),
        failed.len()
    )];
    out.extend(failed.iter().map(|f| format!("  {}", f.summary_line())));
    out
}

/// Teks laporan dbdiff penuh (juga dipakai subperintah `karat-difftest dbdiff`).
pub fn render_full(label: &str, rep: &FullReport) -> String {
    let mut s = format!(
        "dbdiff penuh {label}: {} tabel, berbeda {}, dikecualikan aturan {}\n",
        rep.tables,
        rep.differing.len(),
        rep.excluded.len()
    );
    if !rep.excluded.is_empty() {
        s.push_str(&format!("  dikecualikan: {}\n", rep.excluded.join(", ")));
    }
    for l in &rep.lines {
        s.push_str(&format!("  {l}\n"));
    }
    s.push_str(&format!(
        "  => dbdiff {}\n",
        if rep.ok() { "LULUS" } else { "GAGAL" }
    ));
    s
}

/// Hasil run suite.
#[derive(Debug, Default)]
pub struct Outcome {
    pub summary: Summary,
    /// `None` bila dbdiff penuh tidak diminta.
    pub full: Option<FullOutcome>,
    /// dbdiff penuh tepat sebelum setiap skenario `isolation: reset` bergerbang putaran terakhir (L7-04).
    pub segments: Vec<FullOutcome>,
}

impl Outcome {
    pub fn ok(&self) -> bool {
        self.summary.ok()
            && self.full.as_ref().is_none_or(FullOutcome::ok)
            && self.segments.iter().all(FullOutcome::ok)
    }
}

/// Dengan milestone gerbang (oracle vs Karat `--milestone`): skenario bergerbang dijalankan lebih dulu, skenario di
/// atas gerbang sesudahnya; urutan path di dalam tiap kelompok tetap. Skenario di atas gerbang yang gagal terhadap
/// Karat bisa meninggalkan tulisan yang hanya ada di oracle (mis. `write/api/csrf_user_desk` M4: `GET /desk`
/// user_limited mengisi `tabUser.last_known_versions` dan dokumen hanya di oracle), sehingga dbdiff skenario
/// bergerbang sesudahnya ikut gagal. Semua skenario tetap dijalankan dan dilaporkan (Gerbang 3).
///
/// Kelompok di atas gerbang diurutkan stabil menurut milestone (M3 sebelum M4), dengan alasan yang sama: pada gerbang
/// M2 (bawaan CI sebelum penutupan M3) skenario M3 `write/**` tidak lagi berjalan sesudah `csrf_user_desk` (M4).
pub fn gating_first(selected: Vec<&Loaded>, gate: Option<u32>) -> Vec<&Loaded> {
    if gate.is_none() {
        return selected;
    }
    let (mut first, mut rest): (Vec<_>, Vec<_>) = selected
        .into_iter()
        .partition(|l| is_gating(l.scenario.milestone(), gate));
    rest.sort_by_key(|l| milestone_rank(l.scenario.milestone()).unwrap_or(u32::MAX));
    first.extend(rest);
    first
}

/// Jalankan `selected` (`repeat` putaran, urutan [`gating_first`]) dan, bila `full`, dbdiff penuh tepat setelah
/// kelompok bergerbang putaran terakhir (tanpa gerbang: setelah semua skenario), ditambah segmen tepat sebelum setiap
/// skenario `isolation: reset` bergerbang putaran terakhir (L7-04). Laporan per skenario dan laporan dbdiff penuh
/// dikirim ke `out` saat terjadi.
pub async fn drive<E: Exec>(
    exec: &mut E,
    selected: Vec<&Loaded>,
    gate: Option<u32>,
    repeat: u32,
    full: bool,
    out: &mut dyn FnMut(&str),
) -> Outcome {
    let order = gating_first(selected, gate);
    // Kelompok bergerbang = awalan `order` (gating_first).
    let boundary = order
        .iter()
        .position(|l| !is_gating(l.scenario.milestone(), gate))
        .unwrap_or(order.len());
    let rounds = repeat.max(1);
    let mut outcome = Outcome::default();
    let mut executed = 0usize;
    // `executed` saat reset atau segmen terakhir: isi DB pada titik berikutnya = eksekusi sesudahnya.
    let mut since_from = 0usize;
    let mut last: Option<String> = None;
    for round in 0..rounds {
        if rounds > 1 {
            out(&format!("\n### putaran {}/{rounds}\n", round + 1));
        }
        let final_round = round + 1 == rounds;
        for (i, l) in order.iter().enumerate() {
            if full && final_round && i == boundary && outcome.full.is_none() {
                let point = FullPoint {
                    gated: gate.is_some(),
                    before: executed,
                    last: last.clone(),
                    after: order.len() - i,
                    reset_next: None,
                    since: executed - since_from,
                };
                outcome.full = Some(take_full(exec, point, out).await);
            }
            if l.scenario.isolation() == Isolation::Reset {
                if full && final_round && i < boundary && executed > since_from {
                    let point = FullPoint {
                        gated: gate.is_some(),
                        before: executed,
                        last: last.clone(),
                        after: 0,
                        reset_next: Some(l.rel.clone()),
                        since: executed - since_from,
                    };
                    outcome.segments.push(take_full(exec, point, out).await);
                }
                since_from = executed;
            }
            let started = std::time::Instant::now();
            let report = exec.scenario(l).await;
            let gating = is_gating(&report.milestone, gate);
            out(&render_timed(&report, gating, started.elapsed()));
            outcome.summary.add(&report, gating);
            executed += 1;
            last = Some(report.name);
        }
    }
    if full && outcome.full.is_none() {
        let point = FullPoint {
            gated: gate.is_some(),
            before: executed,
            last: last.clone(),
            after: 0,
            reset_next: None,
            since: executed - since_from,
        };
        outcome.full = Some(take_full(exec, point, out).await);
    }
    outcome
}

async fn take_full<E: Exec>(
    exec: &mut E,
    point: FullPoint,
    out: &mut dyn FnMut(&str),
) -> FullOutcome {
    let full = FullOutcome {
        point,
        result: exec.full_dbdiff().await,
    };
    out(&full.render());
    full
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::runner::{StepReport, StepStatus};
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    fn loaded(rel: &str, milestone: &str) -> Loaded {
        loaded_iso(rel, milestone, "shared")
    }

    fn loaded_reset(rel: &str, milestone: &str) -> Loaded {
        loaded_iso(rel, milestone, "reset")
    }

    fn loaded_iso(rel: &str, milestone: &str, isolation: &str) -> Loaded {
        let yaml = format!(
            "name: {rel}\nmilestone: {milestone}\nisolation: {isolation}\nsteps:\n  - name: x\n    request: {{ method: GET, path: /x }}\n    expect_same: [status]\n"
        );
        Loaded {
            path: PathBuf::from(format!("scenarios/{rel}.yaml")),
            rel: rel.to_owned(),
            scenario: serde_yaml_ng::from_str(&yaml).unwrap(),
            generated: false,
        }
    }

    #[test]
    fn gating_scenarios_run_first_without_dropping_any() {
        let all = [
            loaded("read/a", "M2"),
            loaded("write/api/csrf_user_desk", "M4"),
            loaded("write/api/doc_method", "M3"),
            loaded("write/b", "M3"),
            loaded("www/c", "M1"),
        ];
        let refs: Vec<&Loaded> = all.iter().collect();
        let names = |v: Vec<&Loaded>| v.iter().map(|l| l.rel.clone()).collect::<Vec<_>>();
        assert_eq!(
            names(gating_first(refs.clone(), Some(3))),
            [
                "read/a",
                "write/api/doc_method",
                "write/b",
                "www/c",
                "write/api/csrf_user_desk"
            ]
        );
        assert_eq!(
            names(gating_first(refs.clone(), Some(2))),
            [
                "read/a",
                "www/c",
                "write/api/doc_method",
                "write/b",
                "write/api/csrf_user_desk"
            ]
        );
        // Di atas gerbang: urut milestone, stabil (urutan path di dalam satu milestone tetap).
        assert_eq!(
            names(gating_first(refs.clone(), Some(1))),
            [
                "www/c",
                "read/a",
                "write/api/doc_method",
                "write/b",
                "write/api/csrf_user_desk"
            ]
        );
        // Tanpa gerbang (self-check, tanpa --milestone) urutan path apa adanya.
        assert_eq!(
            names(gating_first(refs, None)),
            [
                "read/a",
                "write/api/csrf_user_desk",
                "write/api/doc_method",
                "write/b",
                "www/c"
            ]
        );
    }

    /// Tiruan dua DB: setiap skenario menambah baris ke sisi oracle dan/atau Karat menurut namanya
    /// (`…oracle_only` hanya oracle, `…karat_only` hanya Karat, lainnya keduanya); skenario `isolation: reset`
    /// mengosongkan kedua DB lebih dulu (pristine, `runner.rs:reset_side`). dbdiff penuh membandingkan isi.
    #[derive(Default)]
    struct Fake {
        dbs: [BTreeSet<String>; 2],
        ran: Vec<String>,
        /// `ran.len()` saat dbdiff penuh diambil.
        full_at: Vec<usize>,
    }

    impl Exec for Fake {
        async fn scenario(&mut self, l: &Loaded) -> ScenarioReport {
            let name = l.scenario.name.clone();
            if l.scenario.isolation() == Isolation::Reset {
                self.dbs = Default::default();
            }
            let row = format!("row-{name}-{}", self.ran.len());
            if !name.ends_with("karat_only") {
                self.dbs[0].insert(row.clone());
            }
            if !name.ends_with("oracle_only") {
                self.dbs[1].insert(row);
            }
            self.ran.push(name.clone());
            ScenarioReport {
                name,
                path: l.path.clone(),
                user: "Administrator".into(),
                milestone: l.scenario.milestone().to_owned(),
                generated: false,
                setup_error: None,
                steps: vec![StepReport {
                    name: "x".into(),
                    status: StepStatus::Pass,
                    http: Some((200, 200)),
                    deviation: None,
                    lines: Vec::new(),
                }],
            }
        }

        async fn full_dbdiff(&mut self) -> Result<FullDbdiff, String> {
            self.full_at.push(self.ran.len());
            let [a, b] = &self.dbs;
            let mut report = FullReport {
                tables: 1,
                ..FullReport::default()
            };
            if a != b {
                report.differing.push("tabFake".into());
                for r in a.symmetric_difference(b) {
                    report.lines.push(format!("dbdiff[tabFake]: {r}"));
                }
            }
            Ok(FullDbdiff {
                label: "oracle_db vs karat_db".into(),
                report,
            })
        }
    }

    fn run(fake: &mut Fake, all: &[Loaded], gate: Option<u32>, repeat: u32) -> (Outcome, String) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let mut text = String::new();
        let refs: Vec<&Loaded> = all.iter().collect();
        let outcome = rt.block_on(drive(fake, refs, gate, repeat, true, &mut |s| {
            text.push_str(s)
        }));
        (outcome, text)
    }

    /// K17: tulisan skenario di atas gerbang (hanya di satu sisi) tidak memengaruhi dbdiff penuh; skenario itu tetap
    /// dijalankan dan dilaporkan sesudah titik dbdiff.
    #[test]
    fn above_gate_writes_do_not_affect_full_dbdiff() {
        let all = [
            loaded("write/api/csrf_user_desk_oracle_only", "M4"),
            loaded("write/a", "M3"),
            loaded("read/b", "M2"),
        ];
        let mut fake = Fake::default();
        let (outcome, text) = run(&mut fake, &all, Some(3), 1);
        assert_eq!(
            fake.ran,
            ["write/a", "read/b", "write/api/csrf_user_desk_oracle_only"]
        );
        assert_eq!(fake.full_at, [2]);
        let full = outcome.full.as_ref().unwrap();
        assert!(full.ok(), "{text}");
        assert_eq!(
            full.point,
            FullPoint {
                gated: true,
                before: 2,
                last: Some("read/b".into()),
                after: 1,
                reset_next: None,
                since: 2,
            }
        );
        assert!(outcome.ok());
        // Laporan menyebut titik dan jumlah skenario sesudahnya, sebelum laporan skenario di atas gerbang.
        let at = text.find("--- dbdiff penuh (H6, K17): diambil setelah 2 skenario bergerbang, terakhir read/b; \
                            1 skenario di atas gerbang").unwrap();
        assert!(
            at < text
                .find("== write/api/csrf_user_desk_oracle_only")
                .unwrap(),
            "{text}"
        );
        assert!(
            full.summary_line()
                .starts_with("dbdiff penuh: LULUS (diambil setelah 2")
        );
        // Selisih skenario di atas gerbang tetap ada di DB (bukan disembunyikan, hanya di luar titik).
        assert_ne!(fake.dbs[0], fake.dbs[1]);
    }

    /// K17: selisih yang ditinggalkan skenario bergerbang tetap terdeteksi dbdiff penuh.
    #[test]
    fn gating_scenario_difference_still_detected() {
        let all = [
            loaded("write/a", "M3"),
            loaded("write/b_karat_only", "M3"),
            loaded("write/api/csrf_user_desk", "M4"),
        ];
        let mut fake = Fake::default();
        let (outcome, text) = run(&mut fake, &all, Some(3), 1);
        assert_eq!(fake.full_at, [2]);
        let full = outcome.full.as_ref().unwrap();
        assert!(!full.ok());
        assert!(!outcome.ok(), "dbdiff penuh gagal menggagalkan run");
        assert!(outcome.summary.ok(), "semua skenario lulus");
        assert!(
            text.contains("dbdiff[tabFake]: row-write/b_karat_only-1"),
            "{text}"
        );
        assert!(text.contains("=> dbdiff GAGAL"), "{text}");
        assert!(full.summary_line().starts_with("dbdiff penuh: GAGAL"));
    }

    /// Tanpa milestone gerbang (semua skenario bergerbang): dbdiff penuh setelah semua skenario, termasuk tulisan
    /// skenario terakhir.
    #[test]
    fn without_gate_full_dbdiff_after_all() {
        let all = [
            loaded("write/a", "M3"),
            loaded("write/api/csrf_user_desk_oracle_only", "M4"),
        ];
        let mut fake = Fake::default();
        let (outcome, text) = run(&mut fake, &all, None, 1);
        assert_eq!(fake.full_at, [2]);
        let full = outcome.full.as_ref().unwrap();
        assert!(!full.ok());
        assert_eq!(
            full.point,
            FullPoint {
                gated: false,
                before: 2,
                last: Some("write/api/csrf_user_desk_oracle_only".into()),
                after: 0,
                reset_next: None,
                since: 2,
            }
        );
        assert!(text.contains("diambil setelah semua 2 skenario"), "{text}");
    }

    /// `--repeat`: satu dbdiff penuh, di akhir kelompok bergerbang putaran terakhir; tanpa skenario di atas gerbang
    /// titiknya di akhir run. Tanpa `full`, dbdiff penuh tidak diambil.
    #[test]
    fn repeat_and_no_above_gate() {
        let all = [
            loaded("write/a", "M3"),
            loaded("write/api/csrf_user_desk_oracle_only", "M4"),
        ];
        let mut fake = Fake::default();
        let (outcome, _) = run(&mut fake, &all, Some(3), 2);
        assert_eq!(fake.ran.len(), 4);
        assert_eq!(fake.full_at, [3]);
        assert_eq!(outcome.full.as_ref().unwrap().point.after, 1);
        // Run pertama meninggalkan selisih di atas gerbang sebelum putaran 2: dbdiff penuh melihatnya (titik hanya
        // memisahkan putaran terakhir), seperti sebelum K17 untuk --repeat.
        assert!(!outcome.full.as_ref().unwrap().ok());

        let only_gating = [loaded("write/a", "M3")];
        let mut fake = Fake::default();
        let (outcome, _) = run(&mut fake, &only_gating, Some(3), 1);
        assert_eq!(fake.full_at, [1]);
        assert!(outcome.full.as_ref().unwrap().ok());

        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let mut fake = Fake::default();
        let refs: Vec<&Loaded> = only_gating.iter().collect();
        let outcome = rt.block_on(drive(&mut fake, refs, Some(3), 1, false, &mut |_| {}));
        assert!(outcome.full.is_none());
        assert!(fake.full_at.is_empty());
    }

    /// dbdiff penuh yang tidak bisa dijalankan dihitung gagal.
    #[test]
    fn full_dbdiff_error_fails_run() {
        let out = FullOutcome {
            point: FullPoint {
                gated: true,
                before: 1,
                last: None,
                after: 0,
                reset_next: None,
                since: 1,
            },
            result: Err("database Karat tidak dikonfigurasi".into()),
        };
        assert!(!out.ok());
        assert!(
            out.render()
                .contains("tidak bisa dijalankan: database Karat")
        );
        let outcome = Outcome {
            summary: Summary::default(),
            full: Some(out),
            segments: Vec::new(),
        };
        assert!(!outcome.ok());
    }

    /// L7-04: reset memulihkan kedua DB ke pristine, jadi selisih yang ditinggalkan skenario sebelum reset (di sini
    /// `desk/…` tanpa dbdiff skenario) hanya terlihat oleh segmen dbdiff penuh tepat sebelum reset; titik utama K17 di
    /// akhir kelompok bergerbang tetap lulus.
    #[test]
    fn reset_segments_catch_differences_erased_by_reset() {
        let all = [
            loaded("desk/a_karat_only", "M1"),
            loaded_reset("write/harness/reset_x", "M3"),
            loaded("write/b", "M3"),
            loaded_reset("write/naming/reset_y", "M3"),
            loaded_reset("write/naming/reset_z", "M3"),
            loaded("write/c", "M3"),
            loaded("write/api/csrf_user_desk_oracle_only", "M4"),
        ];
        let mut fake = Fake::default();
        let (outcome, text) = run(&mut fake, &all, Some(3), 1);
        // Sebelum reset_x (1 eksekusi), reset_y (3), reset_z (4: reset_y sendiri), lalu titik utama (6).
        assert_eq!(fake.full_at, [1, 3, 4, 6]);
        assert_eq!(outcome.segments.len(), 3);
        assert!(!outcome.segments[0].ok());
        assert!(outcome.segments[1].ok() && outcome.segments[2].ok());
        let full = outcome.full.as_ref().unwrap();
        assert!(full.ok(), "{text}");
        assert_eq!(full.point.since, 2);
        assert!(outcome.summary.ok());
        assert!(!outcome.ok(), "segmen yang gagal menggagalkan run");
        assert!(
            text.contains(
                "--- dbdiff penuh (H6, L7-04): segmen sebelum reset write/harness/reset_x: 1 skenario sejak \
                 titik sebelumnya, terakhir desk/a_karat_only"
            ),
            "{text}"
        );
        assert!(
            text.contains("dbdiff[tabFake]: row-desk/a_karat_only-0"),
            "{text}"
        );
        assert!(
            text.contains("isi DB = 2 skenario sejak reset terakhir"),
            "{text}"
        );
        let summary = segments_summary(&outcome.segments);
        assert_eq!(
            summary[0],
            "dbdiff penuh segmen sebelum reset (L7-04): 3 diambil, 2 LULUS, 1 GAGAL"
        );
        assert_eq!(summary.len(), 2);
        assert!(summary[1].contains("reset_x"), "{summary:?}");
        // Tanpa segmen (sebelum L7-04) run ini hijau palsu: titik utama tidak melihat selisih `desk/…`.
        assert!(outcome.summary.ok() && full.ok());
    }

    /// L7-04: segmen hanya di putaran terakhir dan hanya bila ada skenario sejak reset sebelumnya; skenario reset di
    /// atas gerbang dan run tanpa `full` tidak mengambil segmen.
    #[test]
    fn reset_segments_only_final_round_and_gating() {
        let all = [loaded("write/a", "M3"), loaded_reset("write/r", "M3")];
        let mut fake = Fake::default();
        let (outcome, _) = run(&mut fake, &all, Some(3), 2);
        // Putaran 1: a, r. Putaran 2: a, [segmen: 2 eksekusi sejak reset putaran 1, yaitu r sendiri dan a], r, lalu
        // titik utama.
        assert_eq!(fake.full_at, [3, 4]);
        assert_eq!(outcome.segments.len(), 1);
        assert_eq!(outcome.segments[0].point.since, 2);
        assert!(outcome.ok());

        // Reset pertama tanpa skenario sebelumnya: tidak ada segmen.
        let first = [loaded_reset("write/r", "M3"), loaded("write/a", "M3")];
        let mut fake = Fake::default();
        let (outcome, _) = run(&mut fake, &first, Some(3), 1);
        assert_eq!(fake.full_at, [2]);
        assert!(outcome.segments.is_empty());
        assert!(segments_summary(&outcome.segments).is_empty());

        // Skenario reset di atas gerbang: tidak ada segmen.
        let above = [loaded("write/a", "M3"), loaded_reset("write/m4", "M4")];
        let mut fake = Fake::default();
        let (outcome, _) = run(&mut fake, &above, Some(3), 1);
        assert_eq!(fake.full_at, [1]);
        assert!(outcome.segments.is_empty());

        // Tanpa `full`.
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let mut fake = Fake::default();
        let refs: Vec<&Loaded> = all.iter().collect();
        let outcome = rt.block_on(drive(&mut fake, refs, Some(3), 1, false, &mut |_| {}));
        assert!(outcome.segments.is_empty() && fake.full_at.is_empty());
    }
}
