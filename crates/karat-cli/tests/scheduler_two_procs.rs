//! Acceptance 3 M5 (M5-D2 butir 3, U8 b, FR-JOB-3, DEV-53): dua `karat schedule` dan satu `karat worker` atas DB
//! pribadi dari pristine (`KARAT_TEST_SITES`), SJT Cron `* * * * * */2` `frappe.deferred_insert.save_to_db`
//! `create_log` 1, `scheduler_tick_interval` 1, 40 detik; `SIGSTOP` pemimpin di detik 8 dan `SIGCONT` di detik 22
//! (jeda > L + 2 x tick, L = 10 detik). Pemeriksa [`check`] membuktikan I0-I4 dari log ketiga proses, sampel pemegang
//! lease Redis (`<db>|karat:sched:leader`), dan baris Scheduled Job Log. Pemeriksa diuji dengan data sintetis: log
//! tanpa pengalihan, eksekusi ganda, slot hilang tanpa catatan gabung, dan log baru sesudah disable harus gagal.
//!
//! Log worker tidak membawa slot: eksekusi dipasangkan dengan enqueue lewat `job_id` (`<site>||scheduled_job||<sjt>`)
//! dan urutan waktu. Skrip `enqueue_scheduled` menolak enqueue selama job yang sama masih antre atau berjalan (dedup
//! upstream `scheduled_job_type.py:is_job_in_queue`), jadi setiap eksekusi milik enqueue terakhir sebelum ia mulai.
//!
//! Baris `acceptance:3<TAB><ok|GAGAL><TAB><metrik>` ditulis langsung ke stdout (tidak ditangkap harness uji) dan dibaca
//! `scripts/report/ci-stats.py acceptance` dari log tahap `rust-db` (O8, `scripts/ci-acceptance-map.tsv`).
//!
//! ```text
//! KARAT_DB=karat_m5s20_sched KARAT_SITES_DIR=var/sites-karat_m5s20_sched scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m5s20_sched cargo test -p karat-cli --test scheduler_two_procs
//! ```
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const SAVE_TO_DB: &str = "frappe.deferred_insert.save_to_db";
const CRON: &str = "* * * * * */2";
const TICK: f64 = 1.0;
const PERIOD: f64 = 2.0;
/// `L = max(3 x tick, 10 detik)` (`karat_jobs::scheduler::lease_ms`).
const LEASE: f64 = 10.0;
/// Toleransi penjadwalan proses di host bersama (detik).
const SLACK: f64 = 1.0;

// ---------------------------------------------------------------------------------------------------------------
// Waktu
// ---------------------------------------------------------------------------------------------------------------

/// Hari sejak 1970-01-01 untuk tanggal proleptik Gregorian (algoritme `days_from_civil`).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `YYYY-MM-DD[T ]HH:MM:SS[.ffffff][Z]` sebagai detik epoch (zona diabaikan: pemanggil menambah offset sendiri).
fn parse_ts(s: &str) -> Option<f64> {
    let s = s.trim().trim_end_matches('Z');
    let (date, time) = s.split_once(['T', ' '])?;
    let mut d = date.split('-').map(|p| p.parse::<i64>());
    let (y, mo, da) = (d.next()?.ok()?, d.next()?.ok()?, d.next()?.ok()?);
    let (hms, frac) = time.split_once('.').unwrap_or((time, ""));
    let mut t = hms.split(':').map(|p| p.parse::<i64>());
    let (h, mi, se) = (t.next()?.ok()?, t.next()?.ok()?, t.next()?.ok()?);
    let frac = if frac.is_empty() {
        0.0
    } else {
        format!("0.{frac}").parse::<f64>().ok()?
    };
    let secs = days_from_civil(y, mo, da) * 86_400 + h * 3600 + mi * 60 + se;
    Some(secs as f64 + frac)
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// Angka desimal gaya Indonesia (koma), satu digit.
fn id1(x: f64) -> String {
    format!("{x:.1}").replace('.', ",")
}

// ---------------------------------------------------------------------------------------------------------------
// Kejadian dan pemeriksa invarian
// ---------------------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    /// "slot ditolak lease" (skrip memeriksa ulang token lease).
    Lease,
    /// "Skipped queueing ... because it was found in queue" (dedup upstream).
    Dedup,
    /// "slot sudah di-enqueue" (pagar slot).
    Slot,
}

#[derive(Debug, Clone, PartialEq)]
enum Ev {
    /// "lease pemimpin diambil" (`acquired`) atau "lease pemimpin hilang".
    Lease { proc: usize, t: f64, acquired: bool },
    /// "slot di-enqueue"; `slot` = detik epoch UTC.
    Enq {
        proc: usize,
        t: f64,
        sjt: String,
        slot: f64,
        job_id: String,
    },
    Refused {
        proc: usize,
        t: f64,
        sjt: String,
        slot: f64,
        kind: Refusal,
    },
    /// Akhir satu tick scheduler (debug "tick scheduler"): pemimpin atau bukan, lama tick dalam detik.
    Tick {
        proc: usize,
        t: f64,
        leader: bool,
        dur: f64,
    },
    /// Worker "job mulai".
    Start { t: f64, job_id: String },
    /// Worker "job selesai" (`ok` = status `finished`).
    Finish { t: f64, job_id: String, ok: bool },
}

/// Parameter dan pengamatan satu run.
#[derive(Debug, Clone)]
struct Run {
    sjt: String,
    job_id: String,
    /// Proses yang di-`SIGSTOP` (indeks log scheduler).
    stopped: usize,
    t_stop: f64,
    t_cont: f64,
    /// `karat scheduler disable` selesai.
    t_disable: f64,
    /// Sampel `<db>|karat:sched:leader` (waktu, indeks proses pemegang).
    holders: Vec<(f64, Option<usize>)>,
    /// SJL milik `sjt`: (creation UTC, status), urut creation.
    sjl: Vec<(f64, String)>,
    /// Jumlah SJL saat antrean kosong sesudah disable, lalu 5 detik kemudian (I4).
    sjl_after_drain: usize,
    sjl_after_quiet: usize,
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Metrics {
    takeover_s: f64,
    enq_new_in_pause: usize,
    enq: usize,
    executed: usize,
    merged: usize,
    dedup: usize,
    sjl: usize,
    grid: usize,
}

impl Metrics {
    fn line(&self) -> String {
        format!(
            "I0 pengalihan {} dtk, enqueue pengganti selama jeda {}; I1/I2 {} slot grid: {} dieksekusi, {} digabung \
             (dedup {}); enqueue {}, SJL {}",
            id1(self.takeover_s),
            self.enq_new_in_pause,
            self.grid,
            self.executed,
            self.merged,
            self.dedup,
            self.enq,
            self.sjl
        )
    }
}

/// Hasil pemeriksa. `safety` (I0 split-brain, I1, I3, I4, gabungan pengalihan) selalu menggagalkan. `live`
/// (waktu pengalihan, enqueue pengganti, pelepasan lease, slot I2 di jendela stabil) mengandaikan jendela stabil; bila
/// `disturbed` tidak kosong (tick scheduler macet atau job worker lambat karena host sibuk) run tidak memenuhi
/// prasyarat itu dan diulang, bukan dinilai lulus.
#[derive(Debug, Clone, Default)]
struct Verdict {
    m: Metrics,
    safety: Vec<String>,
    live: Vec<String>,
    disturbed: Vec<String>,
}

impl Verdict {
    /// Semua galat tanpa memandang gangguan (uji sintetis).
    fn all(&self) -> Vec<String> {
        self.safety.iter().chain(&self.live).cloned().collect()
    }

    /// Galat yang menggagalkan run ini.
    fn failures(&self) -> Vec<String> {
        if self.disturbed.is_empty() {
            self.all()
        } else {
            self.safety.clone()
        }
    }

    /// Run terganggu host dan galat liveness-nya tidak bisa dinilai: ulangi.
    fn retry(&self) -> bool {
        self.safety.is_empty() && !self.live.is_empty() && !self.disturbed.is_empty()
    }
}

/// Satu eksekusi: enqueue (slot) beserta mulai/selesai worker yang dipasangkan.
#[derive(Debug, Clone)]
struct Exec {
    t_enq: f64,
    slot: f64,
    start: Option<f64>,
    finish: Option<(f64, bool)>,
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

/// Gangguan host: tick yang lebih lama dari toleransi, jarak antar-tick satu proses di atas tick + toleransi (kecuali
/// proses yang di-`SIGSTOP` selama jeda), dan job worker yang lebih lama dari satu periode grid.
fn disturbances(run: &Run, evs: &[Ev]) -> Vec<String> {
    let mut out = Vec::new();
    for p in 0..2 {
        let ticks: Vec<(f64, f64)> = evs
            .iter()
            .filter_map(|e| match e {
                Ev::Tick { proc, t, dur, .. } if *proc == p && *t <= run.t_disable => {
                    Some((*t, *dur))
                }
                _ => None,
            })
            .collect();
        let paused =
            |a: f64, b: f64| p == run.stopped && a < run.t_cont + SLACK && b > run.t_stop - SLACK;
        for (t, dur) in &ticks {
            if *dur > SLACK && !paused(t - dur, *t) {
                out.push(format!("tick proses {p} berakhir {t:.2} lama {dur:.2} dtk"));
            }
        }
        for w in ticks.windows(2) {
            let (a, b) = (w[0].0, w[1].0);
            if b - a > TICK + SLACK && !paused(a, b) {
                out.push(format!("proses {p} tanpa tick {a:.2}..{b:.2}"));
            }
        }
    }
    let mut start = None;
    for e in evs {
        match e {
            Ev::Start { t, job_id } if *job_id == run.job_id => start = Some(*t),
            Ev::Finish { t, job_id, .. } if *job_id == run.job_id => {
                if let Some(st) = start.take()
                    && t - st > PERIOD
                {
                    out.push(format!("job worker {st:.2}..{t:.2} lama {:.2} dtk", t - st));
                }
            }
            _ => {}
        }
    }
    out
}

/// Pemeriksa I0-I4 (M5-D2 butir 3).
fn check(run: &Run, evs: &[Ev]) -> Verdict {
    let mut v = Verdict {
        disturbed: disturbances(run, evs),
        ..Verdict::default()
    };
    let other = 1 - run.stopped;

    // t0: lease pertama diambil.
    let t0 = evs
        .iter()
        .filter_map(|e| match e {
            Ev::Lease {
                t, acquired: true, ..
            } => Some(*t),
            _ => None,
        })
        .fold(f64::INFINITY, f64::min);
    if !t0.is_finite() {
        v.live
            .push("I0: tidak ada lease pemimpin yang diambil".to_owned());
        return v;
    }

    // ---- I0 pengalihan.
    let takeover = evs
        .iter()
        .filter_map(|e| match e {
            Ev::Lease {
                proc,
                t,
                acquired: true,
            } if *proc == other && *t > run.t_stop => Some(*t),
            _ => None,
        })
        .fold(f64::INFINITY, f64::min);
    let tk = if takeover.is_finite() {
        v.m.takeover_s = takeover - run.t_stop;
        if v.m.takeover_s > LEASE + TICK + SLACK {
            v.live.push(format!(
                "I0: pengalihan {:.2} dtk sesudah SIGSTOP > L + tick ({LEASE} + {TICK}, toleransi {SLACK})",
                v.m.takeover_s
            ));
        }
        if takeover >= run.t_cont {
            v.live
                .push("I0: pengalihan baru terjadi sesudah SIGCONT".to_owned());
        }
        let window: Vec<_> = run
            .holders
            .iter()
            .filter(|(t, _)| *t > takeover + 0.5 && *t < run.t_cont)
            .collect();
        if window.is_empty() {
            v.live.push(
                "I0: tidak ada sampel pemegang lease Redis selama jeda sesudah pengalihan"
                    .to_owned(),
            );
        }
        for (t, h) in window {
            if *h != Some(other) {
                v.live.push(format!(
                    "I0: pemegang lease Redis pada {t:.2} = {h:?}, bukan proses pengganti {other}"
                ));
            }
        }
        takeover
    } else {
        v.live.push(format!(
            "I0: tidak ada pengalihan: proses {other} tidak mengambil lease sesudah SIGSTOP proses {}",
            run.stopped
        ));
        f64::INFINITY
    };
    let mine = |e: &&Ev| match e {
        Ev::Enq { sjt, .. } | Ev::Refused { sjt, .. } => *sjt == run.sjt,
        Ev::Start { job_id, .. } | Ev::Finish { job_id, .. } => *job_id == run.job_id,
        Ev::Lease { .. } | Ev::Tick { .. } => true,
    };
    let evs: Vec<&Ev> = evs.iter().filter(mine).collect();
    v.m.enq_new_in_pause = evs
        .iter()
        .filter(|e| matches!(e, Ev::Enq { proc, t, .. } if *proc == other && *t >= tk && *t < run.t_cont))
        .count();
    if tk.is_finite() && v.m.enq_new_in_pause == 0 {
        v.live
            .push("I0: proses pengganti tidak meng-enqueue slot selama jeda".to_owned());
    }
    let lost_after_cont = evs.iter().any(|e| {
        matches!(e, Ev::Lease { proc, t, acquired: false } if *proc == run.stopped && *t >= run.t_cont - 0.1)
    });
    if !lost_after_cont {
        v.live.push(format!(
            "I0: proses lama {} tidak mencatat kehilangan lease sesudah SIGCONT",
            run.stopped
        ));
    }
    // Proses lama hanya boleh meng-enqueue lagi sesudah mengambil lease kembali secara sah (pengganti berhenti
    // memperpanjang); slot yang sudah di-enqueue pengganti tertangkap I1.
    let reacquired = |at: f64| {
        evs.iter().any(|e| {
            matches!(e, Ev::Lease { proc, t, acquired: true }
                if *proc == run.stopped && *t >= run.t_cont - 0.1 && *t <= at)
        })
    };
    for e in &evs {
        if let Ev::Enq { proc, t, slot, .. } = e
            && *proc == run.stopped
            && *t > run.t_stop + 0.2
            && !reacquired(*t)
        {
            v.safety.push(format!(
                "I0: proses lama {proc} meng-enqueue slot {slot:.0} pada {t:.2} sesudah SIGSTOP tanpa lease"
            ));
        }
    }

    // ---- I1: per slot paling banyak satu enqueue dan satu eksekusi.
    let mut execs: Vec<Exec> = evs
        .iter()
        .filter_map(|e| match e {
            Ev::Enq { t, slot, .. } => Some(Exec {
                t_enq: *t,
                slot: *slot,
                start: None,
                finish: None,
            }),
            _ => None,
        })
        .collect();
    execs.sort_by(|a, b| a.t_enq.total_cmp(&b.t_enq));
    v.m.enq = execs.len();
    let mut per_slot: BTreeMap<i64, usize> = BTreeMap::new();
    for x in &execs {
        *per_slot
            .entry((x.slot * 1000.0).round() as i64)
            .or_default() += 1;
    }
    for (s, n) in &per_slot {
        if *n > 1 {
            v.safety.push(format!(
                "I1: slot {} di-enqueue {n} kali",
                *s as f64 / 1000.0
            ));
        }
    }
    let starts: Vec<f64> = evs
        .iter()
        .filter_map(|e| match e {
            Ev::Start { t, .. } => Some(*t),
            _ => None,
        })
        .collect();
    let finishes: Vec<(f64, bool)> = evs
        .iter()
        .filter_map(|e| match e {
            Ev::Finish { t, ok, .. } => Some((*t, *ok)),
            _ => None,
        })
        .collect();
    if let Some(first) = execs.first()
        && let Some(s) = starts.iter().find(|s| **s < first.t_enq - 0.05)
    {
        v.safety
            .push(format!("I1: eksekusi pada {s:.2} sebelum enqueue pertama"));
    }
    let n = execs.len();
    for k in 0..n {
        let lo = execs[k].t_enq - 0.05;
        let hi = execs.get(k + 1).map_or(f64::INFINITY, |x| x.t_enq - 0.05);
        let s: Vec<f64> = starts
            .iter()
            .copied()
            .filter(|t| *t >= lo && *t < hi)
            .collect();
        if s.len() > 1 {
            let after = if execs[k].t_enq >= run.t_cont {
                " (I3: sesudah SIGCONT)"
            } else {
                ""
            };
            v.safety.push(format!(
                "I1: slot {:.0} dieksekusi {} kali{after}",
                execs[k].slot,
                s.len()
            ));
        }
        if s.is_empty() {
            v.safety.push(format!(
                "I1: slot {:.0} di-enqueue pada {:.2} tanpa eksekusi",
                execs[k].slot, execs[k].t_enq
            ));
        }
        if let Some(st) = s.first().copied() {
            execs[k].start = Some(st);
            execs[k].finish = finishes.iter().copied().find(|(t, _)| *t >= st && *t < hi);
        }
    }
    let executed: Vec<&Exec> = execs.iter().filter(|x| x.start.is_some()).collect();
    for x in &executed {
        match x.finish {
            None => v
                .safety
                .push(format!("I1: eksekusi slot {:.0} tidak selesai", x.slot)),
            Some((_, false)) => v
                .safety
                .push(format!("I1: eksekusi slot {:.0} gagal", x.slot)),
            Some(_) => {}
        }
    }
    // SJL: satu per eksekusi, `Complete`, dibuat di antara mulai dan selesai eksekusinya.
    v.m.sjl = run.sjl.len();
    if run.sjl.len() != executed.len() {
        v.safety.push(format!(
            "I1: jumlah SJL {} != jumlah slot tereksekusi {}",
            run.sjl.len(),
            executed.len()
        ));
    } else {
        for (x, (c, status)) in executed.iter().zip(&run.sjl) {
            let st = x.start.unwrap_or(0.0);
            let fin = x.finish.map_or(f64::INFINITY, |f| f.0);
            if *c < st - SLACK || *c > fin + SLACK {
                v.safety.push(format!(
                    "I1: SJL {c:.2} di luar eksekusi slot {:.0} [{st:.2}, {fin:.2}]",
                    x.slot
                ));
            }
            if status != "Complete" {
                v.safety
                    .push(format!("I1: SJL slot {:.0} berstatus {status}", x.slot));
            }
        }
    }

    // ---- I2: setiap slot grid di jendela stabil dieksekusi tepat sekali atau digabung dengan catatan dedup.
    // Catatan dedup per slot: scheduler mencoba slot itu selama job slot sebelumnya masih antre atau berjalan.
    let dedups: Vec<f64> = evs
        .iter()
        .filter_map(|e| match e {
            Ev::Refused {
                slot,
                kind: Refusal::Dedup,
                ..
            } => Some(*slot),
            _ => None,
        })
        .collect();
    v.m.dedup = dedups.len();
    // Slot g di antara dua slot tereksekusi s_k < g < s_k+1 sah digabung bila eksekusi s_k baru mulai pada/sesudah g
    // (`last_execution` diisi saat Start, jadi slot berikutnya = grid sesudah mulai s_k) dan s_k tertunda karena dedup
    // upstream: ada catatan dedup untuk s_k (job slot sebelumnya masih antre atau berjalan saat s_k jatuh tempo, atau
    // job s_k sendiri masih antre).
    let merged_ok = |g: f64| {
        executed
            .iter()
            .filter(|x| x.slot < g - 1e-3)
            .max_by(|a, b| a.slot.total_cmp(&b.slot))
            .is_some_and(|prev| {
                prev.start.is_some_and(|st| st >= g - 0.05)
                    && dedups.iter().any(|s| same(*s, prev.slot))
            })
    };
    let mut windows = vec![(t0 + PERIOD, run.t_stop)];
    if tk.is_finite() {
        windows.push((tk + TICK, run.t_disable - PERIOD));
    }
    for (lo, hi) in windows {
        let mut g = (lo / PERIOD).ceil() * PERIOD;
        while g < hi {
            v.m.grid += 1;
            let runs = executed.iter().filter(|x| same(x.slot, g)).count();
            if runs == 1 {
                v.m.executed += 1;
            } else if runs == 0 && merged_ok(g) {
                v.m.merged += 1;
            } else if runs == 0 {
                v.live.push(format!(
                    "I2: slot grid {g:.0} (jendela stabil) hilang tanpa catatan gabung dedup"
                ));
            }
            g += PERIOD;
        }
    }
    // Jendela pengalihan: paling banyak satu enqueue gabungan untuk slot yang jatuh tempo selama tanpa pemimpin.
    if tk.is_finite() {
        let merged_enq = execs
            .iter()
            .filter(|x| x.t_enq > run.t_stop + 0.2 && x.slot < tk)
            .count();
        if merged_enq > 1 {
            v.safety.push(format!(
                "I2: {merged_enq} enqueue gabungan di jendela pengalihan [{:.2}, {:.2})",
                run.t_stop,
                tk + TICK
            ));
        }
    }

    // ---- I4: sesudah disable tidak ada enqueue maupun SJL baru.
    for x in &execs {
        if x.t_enq > run.t_disable + TICK + SLACK {
            v.safety.push(format!(
                "I4: slot {:.0} di-enqueue pada {:.2} sesudah scheduler disable ({:.2})",
                x.slot, x.t_enq, run.t_disable
            ));
        }
    }
    if run.sjl_after_quiet != run.sjl_after_drain {
        v.safety.push(format!(
            "I4: SJL bertambah dari {} ke {} dalam 5 detik sesudah scheduler disable",
            run.sjl_after_drain, run.sjl_after_quiet
        ));
    }
    v
}

// ---------------------------------------------------------------------------------------------------------------
// Parse log JSON `tracing-subscriber`
// ---------------------------------------------------------------------------------------------------------------

/// Kejadian scheduler dari satu baris log proses `proc`; `tz` diisi dari `tz_offset_s` baris enqueue.
fn parse_sched_line(proc: usize, line: &str, tz: &mut Option<f64>) -> Option<Ev> {
    let v = karat_core::json::orjson_loads(line).ok()?;
    let t = parse_ts(v.get("timestamp")?.as_str()?)?;
    let f = v.get("fields")?;
    let msg = f.get("message")?.as_str()?;
    let s = |k: &str| f.get(k).and_then(|x| x.as_str()).map(str::to_owned);
    let slot_local = f
        .get("slot_ms")
        .and_then(|x| x.as_i64())
        .map(|ms| ms as f64 / 1000.0);
    if let Some(off) = f.get("tz_offset_s").and_then(|x| x.as_i64()) {
        *tz = Some(off as f64);
    }
    match msg {
        "lease pemimpin diambil" => Some(Ev::Lease {
            proc,
            t,
            acquired: true,
        }),
        "lease pemimpin hilang" => Some(Ev::Lease {
            proc,
            t,
            acquired: false,
        }),
        "tick scheduler" => Some(Ev::Tick {
            proc,
            t,
            leader: f.get("leader").and_then(|x| x.as_bool()).unwrap_or(false),
            dur: f.get("dur_ms").and_then(|x| x.as_f64()).unwrap_or(0.0) / 1000.0,
        }),
        "slot di-enqueue" => Some(Ev::Enq {
            proc,
            t,
            sjt: s("sjt")?,
            slot: slot_local?,
            job_id: s("job_id")?,
        }),
        _ => {
            let kind = match f.get("kind").and_then(|x| x.as_str()) {
                Some("dedup") => Refusal::Dedup,
                Some("slot") => Refusal::Slot,
                _ if msg.starts_with("slot ditolak lease") => Refusal::Lease,
                _ => return None,
            };
            Some(Ev::Refused {
                proc,
                t,
                sjt: s("sjt")?,
                slot: slot_local?,
                kind,
            })
        }
    }
}

fn parse_worker_line(line: &str) -> Option<Ev> {
    let v = karat_core::json::orjson_loads(line).ok()?;
    let t = parse_ts(v.get("timestamp")?.as_str()?)?;
    let f = v.get("fields")?;
    let job_id = f.get("job_id")?.as_str()?.to_owned();
    match f.get("message")?.as_str()? {
        "job mulai" => Some(Ev::Start { t, job_id }),
        "job selesai" => Some(Ev::Finish {
            t,
            job_id,
            ok: f.get("status").and_then(|x| x.as_str()) == Some("finished"),
        }),
        _ => None,
    }
}

/// Kejadian dari log dua scheduler dan worker; slot dan waktu SJL dinormalkan ke UTC lewat `tz_offset_s`.
fn parse_logs(sched: [&str; 2], worker: &str) -> (Vec<Ev>, f64) {
    let mut tz = None;
    let mut evs = Vec::new();
    for (proc, text) in sched.iter().enumerate() {
        evs.extend(
            text.lines()
                .filter_map(|l| parse_sched_line(proc, l, &mut tz)),
        );
    }
    let off = tz.unwrap_or(0.0);
    for e in &mut evs {
        if let Ev::Enq { slot, .. } | Ev::Refused { slot, .. } = e {
            *slot -= off;
        }
    }
    evs.extend(worker.lines().filter_map(parse_worker_line));
    (evs, off)
}

// ---------------------------------------------------------------------------------------------------------------
// Uji pemeriksa dengan data sintetis
// ---------------------------------------------------------------------------------------------------------------

/// [`check`] dengan semua galat (tanpa memandang gangguan host).
fn chk(run: &Run, evs: &[Ev]) -> (Metrics, Vec<String>) {
    let v = check(run, evs);
    (v.m.clone(), v.all())
}

const SJT: &str = "sjt-x";
const JOB: &str = "s.localhost||scheduled_job||sjt-x";

fn enq(proc: usize, t: f64, slot: f64) -> Ev {
    Ev::Enq {
        proc,
        t,
        sjt: SJT.into(),
        slot,
        job_id: JOB.into(),
    }
}

fn exec(evs: &mut Vec<Ev>, sjl: &mut Vec<(f64, String)>, proc: usize, t: f64, slot: f64) {
    evs.push(enq(proc, t, slot));
    evs.push(Ev::Start {
        t: t + 0.05,
        job_id: JOB.into(),
    });
    evs.push(Ev::Finish {
        t: t + 0.3,
        job_id: JOB.into(),
        ok: true,
    });
    sjl.push((t + 0.1, "Complete".into()));
}

/// Run sintetis yang benar: A memimpin dari 100, SIGSTOP 108,5, B mengambil lease 118,2 dan meng-enqueue satu slot
/// gabungan (110), A bangun 122,5 dan mencatat kehilangan lease, disable 140.
fn good() -> (Run, Vec<Ev>) {
    let mut evs = vec![Ev::Lease {
        proc: 0,
        t: 100.0,
        acquired: true,
    }];
    let mut sjl = Vec::new();
    for s in [100.0, 102.0, 104.0, 106.0, 108.0] {
        exec(&mut evs, &mut sjl, 0, s + 0.02, s);
    }
    evs.push(Ev::Lease {
        proc: 1,
        t: 118.2,
        acquired: true,
    });
    // Slot gabungan: next_grid(last_execution 108,07) = 110, di-enqueue saat pengalihan.
    exec(&mut evs, &mut sjl, 1, 118.21, 110.0);
    // next_grid(118,26) = 120.
    let mut s = 120.0;
    while s < 140.0 {
        exec(&mut evs, &mut sjl, 1, s + 0.02, s);
        s += 2.0;
    }
    evs.push(Ev::Lease {
        proc: 0,
        t: 123.0,
        acquired: false,
    });
    evs.push(Ev::Refused {
        proc: 0,
        t: 122.9,
        sjt: SJT.into(),
        slot: 122.0,
        kind: Refusal::Lease,
    });
    let holders = (0..80)
        .map(|i| {
            let t = 100.25 + f64::from(i) * 0.5;
            (t, Some(if t < 118.2 { 0 } else { 1 }))
        })
        .collect();
    let n = sjl.len();
    let run = Run {
        sjt: SJT.into(),
        job_id: JOB.into(),
        stopped: 0,
        t_stop: 108.5,
        t_cont: 122.5,
        t_disable: 140.0,
        holders,
        sjl,
        sjl_after_drain: n,
        sjl_after_quiet: n,
    };
    (run, evs)
}

#[test]
fn pemeriksa_lulus_untuk_run_sintetis_yang_benar() {
    let (run, evs) = good();
    let (m, errs) = chk(&run, &evs);
    assert!(errs.is_empty(), "{errs:#?}");
    assert!((m.takeover_s - 9.7).abs() < 1e-6, "{m:?}");
    // Slot gabungan 110 (118,21), 120, dan 122 sebelum SIGCONT 122,5.
    assert_eq!(m.enq_new_in_pause, 3);
    assert_eq!(m.merged, 0);
    assert_eq!(m.sjl, m.enq);
    assert!(
        m.line().starts_with("I0 pengalihan 9,7 dtk"),
        "{}",
        m.line()
    );
}

#[test]
fn pemeriksa_gagal_tanpa_pengalihan() {
    let (mut run, evs) = good();
    // Log tanpa pengalihan: proses kedua tidak pernah mengambil lease.
    let evs: Vec<Ev> = evs
        .into_iter()
        .filter(|e| !matches!(e, Ev::Lease { proc: 1, .. }))
        .collect();
    run.holders.retain(|(t, _)| *t < 108.5);
    let (_, errs) = chk(&run, &evs);
    assert!(
        errs.iter().any(|e| e.contains("tidak ada pengalihan")),
        "{errs:#?}"
    );
    // Proses lama yang terus meng-enqueue sesudah SIGSTOP (tidak pernah benar-benar berhenti) juga gagal.
    let (run2, mut evs2) = good();
    evs2.push(enq(0, 124.05, 124.0));
    let (_, errs2) = chk(&run2, &evs2);
    assert!(
        errs2
            .iter()
            .any(|e| e.contains("proses lama 0 meng-enqueue")),
        "{errs2:#?}"
    );
    assert!(
        errs2.iter().any(|e| e.contains("I1: slot 124")),
        "{errs2:#?}"
    );
}

#[test]
fn pemeriksa_gagal_eksekusi_ganda_sesudah_sigcont() {
    let (run, mut evs) = good();
    evs.push(Ev::Start {
        t: 126.2,
        job_id: JOB.into(),
    });
    evs.push(Ev::Finish {
        t: 126.4,
        job_id: JOB.into(),
        ok: true,
    });
    let (_, errs) = chk(&run, &evs);
    assert!(
        errs.iter()
            .any(|e| e.contains("slot 126 dieksekusi 2 kali (I3: sesudah SIGCONT)")),
        "{errs:#?}"
    );
}

#[test]
fn pemeriksa_slot_hilang_gagal_kecuali_digabung_dengan_dedup() {
    let (mut run, evs) = good();
    // Job slot 128 berjalan sampai 133,9: scheduler mencatat dedup untuk slot 130 (130,03-133,03), slot 130 baru
    // di-enqueue 134,03 dan mulai 134,08, jadi slot berikutnya 136; 132 dan 134 digabung seperti upstream.
    let mut evs: Vec<Ev> = evs
        .into_iter()
        .filter(|e| match e {
            Ev::Enq { slot, .. } => !(130.0..135.0).contains(slot),
            Ev::Start { t, .. } | Ev::Finish { t, .. } => !(130.0..135.0).contains(t),
            _ => true,
        })
        .collect();
    run.sjl.retain(|(t, _)| !(130.0..135.0).contains(t));
    for e in &mut evs {
        if let Ev::Finish { t, .. } = e
            && same(*t, 128.32)
        {
            *t = 133.9;
        }
    }
    let mut sjl = Vec::new();
    exec(&mut evs, &mut sjl, 1, 134.03, 130.0);
    run.sjl.extend(sjl);
    run.sjl.sort_by(|a, b| a.0.total_cmp(&b.0));
    run.sjl_after_drain = run.sjl.len();
    run.sjl_after_quiet = run.sjl.len();
    // Tanpa catatan dedup: 132 dan 134 hilang tanpa catatan gabung.
    let (_, errs) = chk(&run, &evs);
    assert!(
        errs.iter().any(|e| e.contains("slot grid 132")),
        "{errs:#?}"
    );
    assert!(
        errs.iter().any(|e| e.contains("slot grid 134")),
        "{errs:#?}"
    );
    for t in [130.03, 131.03, 132.03, 133.03] {
        evs.push(Ev::Refused {
            proc: 1,
            t,
            sjt: SJT.into(),
            slot: 130.0,
            kind: Refusal::Dedup,
        });
    }
    let (m, errs) = chk(&run, &evs);
    assert!(errs.is_empty(), "{errs:#?}");
    assert_eq!(m.merged, 2);
    assert_eq!(m.dedup, 4);
    // Dedup untuk slot lain tidak membenarkan penggabungan.
    for e in &mut evs {
        if let Ev::Refused { slot, .. } = e {
            *slot = 128.0;
        }
    }
    let (_, errs) = chk(&run, &evs);
    assert!(
        errs.iter().any(|e| e.contains("slot grid 132")),
        "{errs:#?}"
    );
}

#[test]
fn pemeriksa_gagal_bila_log_baru_sesudah_disable() {
    let (mut run, mut evs) = good();
    run.sjl_after_quiet += 1;
    evs.push(enq(1, 143.0, 142.0));
    let (_, errs) = chk(&run, &evs);
    assert!(
        errs.iter().any(|e| e.contains("I4: SJL bertambah")),
        "{errs:#?}"
    );
    assert!(
        errs.iter().any(|e| e.contains("I4: slot 142 di-enqueue")),
        "{errs:#?}"
    );
}

#[test]
fn proses_lama_boleh_enqueue_sesudah_mengambil_lease_kembali() {
    let (run, mut evs) = good();
    // Pengganti macet sesudah 130 (tidak memperpanjang lease); proses lama mengambil lease kembali 141 secara sah.
    evs.retain(|e| match e {
        Ev::Enq { t, .. } | Ev::Start { t, .. } | Ev::Finish { t, .. } => *t < 140.0,
        _ => true,
    });
    evs.push(Ev::Lease {
        proc: 0,
        t: 141.0,
        acquired: true,
    });
    let mut run = Run {
        t_disable: 150.0,
        ..run
    };
    let mut sjl = Vec::new();
    exec(&mut evs, &mut sjl, 0, 141.02, 140.0);
    run.sjl.retain(|(t, _)| *t < 140.0);
    run.sjl.extend(sjl);
    run.sjl_after_drain = run.sjl.len();
    run.sjl_after_quiet = run.sjl.len();
    let v = check(&run, &evs);
    assert!(v.safety.is_empty(), "{:#?}", v.safety);
    // Tanpa lease yang diambil kembali, enqueue proses lama adalah split-brain.
    evs.retain(|e| !matches!(e, Ev::Lease { proc: 0, t, .. } if same(*t, 141.0)));
    let v = check(&run, &evs);
    assert!(
        v.safety.iter().any(|e| e.contains("tanpa lease")),
        "{:#?}",
        v.safety
    );
}

#[test]
fn run_terganggu_host_diulang_bukan_lulus() {
    let (run, mut evs) = good();
    // Tick proses pengganti macet 7 detik dan slot 130-134 hilang: galat liveness, run terganggu, diulang.
    for t in (101..140).map(f64::from) {
        let p = if t < 118.0 { 0 } else { 1 };
        if !(130.0..137.0).contains(&t) {
            evs.push(Ev::Tick {
                proc: p,
                t: t + 0.01,
                leader: true,
                dur: 0.01,
            });
        }
    }
    evs.retain(|e| match e {
        Ev::Enq { slot, .. } => !(130.0..135.0).contains(slot),
        Ev::Start { t, .. } | Ev::Finish { t, .. } => !(130.0..135.0).contains(t),
        _ => true,
    });
    let mut run = run;
    run.sjl.retain(|(t, _)| !(130.0..135.0).contains(t));
    run.sjl_after_drain = run.sjl.len();
    run.sjl_after_quiet = run.sjl.len();
    let v = check(&run, &evs);
    assert!(v.safety.is_empty(), "{:#?}", v.safety);
    assert!(
        v.live.iter().any(|e| e.contains("slot grid 130")),
        "{:#?}",
        v.live
    );
    assert!(
        v.disturbed
            .iter()
            .any(|e| e.contains("proses 1 tanpa tick 129.01..137.01")),
        "{:#?}",
        v.disturbed
    );
    assert!(v.retry() && v.failures().is_empty());
    // Tanpa gangguan galat liveness menggagalkan.
    evs.retain(|e| !matches!(e, Ev::Tick { .. }));
    let v = check(&run, &evs);
    assert!(!v.retry() && !v.failures().is_empty());
}

#[test]
fn parse_waktu_dan_log() {
    assert_eq!(parse_ts("1970-01-01T00:00:01Z"), Some(1.0));
    assert_eq!(parse_ts("2026-12-15T16:48:00.5Z"), Some(1_797_353_280.5));
    assert_eq!(parse_ts("2026-12-15 23:48:00"), Some(1_797_378_480.0));
    let a = r#"{"timestamp":"2026-12-15T16:48:00.945037Z","level":"INFO","fields":{"message":"slot di-enqueue","site":"s","sjt":"sjt-x","method":"m","slot":"2026-12-15 23:48:00","slot_ms":1797378480000,"tz_offset_s":25200,"job_id":"s||scheduled_job||sjt-x","queue":"default","queue_len":1,"token":"1:a"},"target":"scheduler"}
{"timestamp":"2026-12-15T16:48:03.5Z","level":"ERROR","fields":{"message":"Skipped queueing m because it was found in queue for s","site":"s","sjt":"sjt-x","slot":"2026-12-15 23:48:00","slot_ms":1797378480000,"kind":"dedup","token":"1:a"},"target":"scheduler"}
{"timestamp":"2026-12-15T16:48:04Z","level":"INFO","fields":{"message":"lease pemimpin diambil","site":"s","token":"1:a","previous":"","lease_ms":10000},"target":"scheduler"}"#;
    let w = r#"{"timestamp":"2026-12-15T16:48:01Z","level":"INFO","fields":{"message":"job mulai","site":"s","job_id":"s||scheduled_job||sjt-x","method":"m","queue":"default","attempts":1},"target":"karat_jobs::worker"}
{"timestamp":"2026-12-15T16:48:02Z","level":"INFO","fields":{"message":"job selesai","job_id":"s||scheduled_job||sjt-x","method":"m","queue":"default","status":"finished","attempts":1,"retries":0,"ms":3},"target":"karat_jobs::worker"}"#;
    let (evs, off) = parse_logs([a, ""], w);
    assert_eq!(off, 25200.0);
    assert_eq!(evs.len(), 5);
    let Ev::Enq { slot, .. } = &evs[0] else {
        panic!("{evs:?}");
    };
    assert_eq!(*slot, parse_ts("2026-12-15T16:48:00Z").unwrap());
    assert!(matches!(
        evs[1],
        Ev::Refused {
            kind: Refusal::Dedup,
            ..
        }
    ));
    assert!(matches!(evs[2], Ev::Lease { acquired: true, .. }));
    assert!(matches!(evs[4], Ev::Finish { ok: true, .. }));
}

// ---------------------------------------------------------------------------------------------------------------
// Uji hitam (bergerbang DB)
// ---------------------------------------------------------------------------------------------------------------

/// DB yang tidak boleh diubah uji ini (scheduler di-enable, SJT lain dihentikan sementara).
const REFUSED_DBS: [&str; 3] = ["karat_dev", "karat_difftest", "karat_pristine"];

struct Proc {
    child: Child,
    log: PathBuf,
}

impl Proc {
    fn text(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap_or_default()
    }

    fn signal(&self, sig: &str) {
        let st = Command::new("kill")
            .args([sig, &self.child.id().to_string()])
            .status()
            .expect("kill");
        assert!(st.success(), "kill {sig} gagal");
    }

    fn stop(mut self) {
        let _ = Command::new("kill")
            .args(["-CONT", &self.child.id().to_string()])
            .status();
        let _ = Command::new("kill")
            .args(["-TERM", &self.child.id().to_string()])
            .status();
        let until = now() + 15.0;
        while now() < until {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Env {
    bin: PathBuf,
    sites: PathBuf,
    apps: PathBuf,
    site: String,
    dir: PathBuf,
}

impl Env {
    fn cmd(&self) -> Command {
        let mut c = Command::new(&self.bin);
        c.arg("--sites")
            .arg(&self.sites)
            .arg("--apps")
            .arg(&self.apps)
            .env("RUST_LOG", "info,scheduler=debug")
            .env("KARAT_DB_MAX_CONNECTIONS", "4")
            .env("KARAT_JOBS_BACKEND", "redis")
            // DB CI `karat_citest` (dipulihkan dari snapshot tiap run) termasuk DB yang dijaga worker/schedule.
            .env("ALLOW_KARAT_DEV", "1");
        c
    }

    fn spawn(&self, name: &str, args: &[&str]) -> Proc {
        let log = self.dir.join(format!("{name}.log"));
        let out = std::fs::File::create(&log).expect("log");
        let err = out.try_clone().expect("log");
        let child = self
            .cmd()
            .args(args)
            .stdin(Stdio::null())
            .stdout(out)
            .stderr(err)
            .spawn()
            .expect("spawn karat");
        Proc { child, log }
    }

    fn run(&self, args: &[&str]) -> String {
        let out = self
            .cmd()
            .arg("--site")
            .arg(&self.site)
            .args(args)
            .output()
            .expect("karat");
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(
            out.status.success(),
            "karat {args:?}: {text}{}",
            String::from_utf8_lossy(&out.stderr)
        );
        text
    }
}

/// Token proses dari baris log pertama `karat schedule mulai`.
fn token_of(text: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let v = karat_core::json::orjson_loads(l).ok()?;
        let f = v.get("fields")?;
        (f.get("message")?.as_str()? == "karat schedule mulai")
            .then(|| f.get("token")?.as_str().map(str::to_owned))
            .flatten()
    })
}

async fn rows(
    site: &karat_core::Site,
    sql: &str,
    params: &[karat_core::Value],
) -> Vec<karat_db::Row> {
    let mut c = karat_db::detached::pool(site)
        .acquire()
        .await
        .expect("koneksi DB");
    karat_db::sql_conn(&mut c, sql, params).await.expect(sql)
}

async fn exec_sql(site: &karat_core::Site, sql: &str, params: &[karat_core::Value]) {
    let mut c = karat_db::detached::pool(site)
        .acquire()
        .await
        .expect("koneksi DB");
    karat_db::execute_conn(&mut c, sql, params)
        .await
        .expect(sql);
}

fn text(v: Option<&karat_core::Value>) -> Option<String> {
    use karat_core::Value;
    match v? {
        Value::Null => None,
        Value::Str(s) => Some(s.clone()),
        Value::Int(n) => Some(n.to_string()),
        Value::Float(f) => Some(f.to_string()),
        other => {
            let j = other.to_json();
            Some(j.as_str().map_or_else(|| j.to_string(), str::to_owned))
        }
    }
}

/// `now_datetime()` zona sistem site (System Settings `time_zone`, kosong = Asia/Kolkata) sebagai teks DB.
async fn local_now(site: &karat_core::Site) -> String {
    let tz = rows(
        site,
        "select `value` from `tabSingles` where `doctype` = 'System Settings' and `field` = 'time_zone'",
        &[],
    )
    .await
    .first()
    .and_then(|r| text(r.get("value")))
    .filter(|t| !t.is_empty())
    .unwrap_or_else(|| "Asia/Kolkata".to_owned());
    let utc = karat_core::Clock::now_utc(&karat_core::SystemClock);
    let local = karat_core::clock::utc_to_zone(utc, &tz).expect("zona waktu sistem");
    karat_core::value::py_str_datetime(&local)
}

/// Satu percobaan 40 detik: SJT disiapkan, scheduler di-enable, dua scheduler + worker, SIGSTOP/SIGCONT pemimpin,
/// disable, antrean dikosongkan, lalu log diperiksa.
async fn attempt(env: &Env, site: &karat_core::Site, db: &str, sjt: &str) -> Verdict {
    std::fs::create_dir_all(&env.dir).expect("dir log");
    site.cache
        .delete_pattern("karat:sched:*")
        .await
        .expect("redis");
    site.cache
        .delete_pattern("karat:jobs:*")
        .await
        .expect("redis");
    let now_local = local_now(site).await;
    exec_sql(
        site,
        "update `tabScheduled Job Type` set `stopped` = 0, `frequency` = 'Cron', `cron_format` = ?, \
         `create_log` = 1, `last_execution` = ? where `name` = ?",
        &[CRON.into(), now_local.into(), sjt.into()],
    )
    .await;
    exec_sql(
        site,
        "delete from `tabScheduled Job Log` where `scheduled_job_type` = ?",
        &[sjt.into()],
    )
    .await;
    let enabled = env.run(&["scheduler", "enable"]);
    assert!(
        enabled.contains(&format!("Scheduler is enabled for site {}", env.site)),
        "{enabled}"
    );
    let job_id = format!("{}||scheduled_job||{sjt}", env.site);

    // Proses: worker, scheduler A (pemimpin pertama), lalu scheduler B.
    let worker = env.spawn("worker", &["worker"]);
    let a = env.spawn("schedule-a", &["schedule"]);
    let until = now() + 20.0;
    while !a.text().contains("lease pemimpin diambil") {
        assert!(
            now() < until,
            "scheduler A tidak mengambil lease: {}",
            a.text()
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    let t_start = now();
    let b = env.spawn("schedule-b", &["schedule"]);
    let sr = karat_jobs::scheduler::SchedRedis::new(
        karat_jobs::queue::RedisClients::default().get(karat_jobs::queue::redis_queue_url(site)),
        db.to_owned(),
    );
    let mut holders = Vec::new();
    let mut tokens: [Option<String>; 2] = [None, None];
    let sample = |holders: &mut Vec<(f64, Option<usize>)>,
                  tokens: &mut [Option<String>; 2],
                  h: Option<String>| {
        if tokens[0].is_none() {
            tokens[0] = token_of(&a.text());
        }
        if tokens[1].is_none() {
            tokens[1] = token_of(&b.text());
        }
        let who = h.and_then(|h| tokens.iter().position(|t| t.as_deref() == Some(h.as_str())));
        holders.push((now(), who));
        who
    };
    // Jadwal: SIGSTOP detik 8, SIGCONT detik 22 (di tengah detik, di antara tick), selesai detik 40.
    let base = t_start.floor();
    let (t_stop_at, t_cont_at, t_end_at) = (base + 8.5, base + 22.5, base + 40.0);
    while now() < t_stop_at {
        let h = sr.holder().await.expect("holder");
        sample(&mut holders, &mut tokens, h);
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let h = sr.holder().await.expect("holder");
    let leader = sample(&mut holders, &mut tokens, h).expect("pemimpin sebelum SIGSTOP");
    let procs = [&a, &b];
    let t_stop = now();
    procs[leader].signal("-STOP");
    while now() < t_cont_at {
        let h = sr.holder().await.expect("holder");
        sample(&mut holders, &mut tokens, h);
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let t_cont = now();
    procs[leader].signal("-CONT");
    while now() < t_end_at {
        let h = sr.holder().await.expect("holder");
        sample(&mut holders, &mut tokens, h);
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let disabled = env.run(&["scheduler", "disable"]);
    let t_disable = now();
    assert!(disabled.contains("Scheduler is disabled"), "{disabled}");

    // I4: tunggu antrean kosong dan job terakhir selesai, lalu SJL tidak bertambah selama 5 detik.
    let count_sjl = || async {
        rows(
            site,
            "select count(*) as `n` from `tabScheduled Job Log` where `scheduled_job_type` = ?",
            &[sjt.into()],
        )
        .await
        .first()
        .and_then(|r| text(r.get("n")))
        .unwrap_or_default()
    };
    let until = now() + 60.0;
    loop {
        let w = worker.text();
        let started = w.matches("\"job mulai\"").count();
        let done = w.matches("\"job selesai\"").count();
        let mut queued = 0;
        for q in [
            karat_core::jobs::QueueName::Short,
            karat_core::jobs::QueueName::Default,
            karat_core::jobs::QueueName::Long,
        ] {
            queued += sr.queue_len(q).await.expect("queue_len");
        }
        if started == done && queued == 0 {
            break;
        }
        assert!(
            now() < until,
            "antrean tidak kosong 60 detik sesudah disable"
        );
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let sjl_after_drain = count_sjl().await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    let sjl_after_quiet = count_sjl().await;

    let (ta, tb, tw) = (a.text(), b.text(), worker.text());
    a.stop();
    b.stop();
    worker.stop();

    let (evs, tz) = parse_logs([&ta, &tb], &tw);
    let sjl = rows(
        site,
        "select cast(`creation` as char) as `c`, `status` from `tabScheduled Job Log` \
         where `scheduled_job_type` = ? order by `creation`",
        &[sjt.into()],
    )
    .await
    .iter()
    .filter_map(|r| {
        Some((
            parse_ts(&text(r.get("c"))?)? - tz,
            text(r.get("status")).unwrap_or_default(),
        ))
    })
    .collect();
    let run = Run {
        sjt: sjt.to_owned(),
        job_id,
        stopped: leader,
        t_stop,
        t_cont,
        t_disable,
        holders,
        sjl,
        sjl_after_drain: sjl_after_drain.parse().unwrap_or(0),
        sjl_after_quiet: sjl_after_quiet.parse().unwrap_or(usize::MAX),
    };
    check(&run, &evs)
}

/// Percobaan paling banyak sebelum run yang terus terganggu host dinyatakan gagal.
const ATTEMPTS: usize = 3;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn acceptance3_dua_scheduler_satu_worker() {
    let Ok(src) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let src = PathBuf::from(src);
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let common_text = std::fs::read_to_string(src.join("common_site_config.json")).expect("common");
    let mut common = karat_core::json::orjson_loads(&common_text).expect("common json");
    let site_name = common
        .get("default_site")
        .and_then(|v| v.as_str())
        .unwrap_or("karat.localhost")
        .to_owned();

    // Direktori sites sementara: config site disalin, `scheduler_tick_interval` 1 hanya di salinan.
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("acceptance3-{}", std::process::id()));
    let sites_dir = dir.join("sites");
    std::fs::create_dir_all(sites_dir.join(&site_name)).expect("tmp");
    std::fs::copy(
        src.join(&site_name).join("site_config.json"),
        sites_dir.join(&site_name).join("site_config.json"),
    )
    .expect("site_config");
    common["scheduler_tick_interval"] = 1.into();
    std::fs::write(
        sites_dir.join("common_site_config.json"),
        karat_core::json::as_json(&common),
    )
    .expect("common");

    let sites = karat_db::Sites::new(sites_dir.clone());
    let site = sites.get(&site_name).await.expect("site");
    let db = site.config.str("db_name").unwrap_or_default().to_owned();
    assert!(
        !REFUSED_DBS.contains(&db.as_str()),
        "acceptance 3 mengubah DB {db}; pakai DB pribadi dari pristine (scripts/karat-env.sh)"
    );

    // SJT uji: SJT `save_to_db` bawaan diubah ke Cron 2 detik ber-log; SJT lain dihentikan sementara.
    let sjt_rows = rows(
        &site,
        "select `name`, `method`, `stopped`, `frequency`, `cron_format`, `create_log`, \
         cast(`last_execution` as char) as `last_execution` from `tabScheduled Job Type`",
        &[],
    )
    .await;
    let target = sjt_rows
        .iter()
        .find(|r| text(r.get("method")).as_deref() == Some(SAVE_TO_DB))
        .expect("SJT save_to_db");
    let sjt = text(target.get("name")).expect("nama SJT");
    // Baris `tabSingles` System Settings apa adanya (urutan baca tanpa ORDER BY, `modified`): `karat scheduler
    // enable/disable` menulis ulang `enable_scheduler` dan `modified` (`utils/scheduler.py:toggle_scheduler` ->
    // `frappe.db.set_single_value`), sehingga uji DB lain di DB yang sama (`karat-meta --test dbutil_db`
    // `get_singles_dict`, sesudahnya bila tahap rust-db tidak ikut run `ci.sh`) melihat `modified` berbeda dari oracle
    // bila baris tidak dikembalikan (G3 M5, sama dengan `tests/dev_smoke.rs`).
    let ss_rows = rows(
        &site,
        "select `field`, `value` from `tabSingles` where `doctype` = 'System Settings'",
        &[],
    )
    .await;
    let started_db = local_now(&site).await;
    exec_sql(
        &site,
        "update `tabScheduled Job Type` set `stopped` = 1 where `name` != ?",
        &[sjt.clone().into()],
    )
    .await;

    let mut outcome = None;
    let mut notes = Vec::new();
    for n in 1..=ATTEMPTS {
        let env = Env {
            bin: PathBuf::from(env!("CARGO_BIN_EXE_karat")),
            sites: sites_dir.clone(),
            apps: repo.join("var/apps"),
            site: site_name.clone(),
            dir: dir.join(format!("percobaan-{n}")),
        };
        let v = attempt(&env, &site, &db, &sjt).await;
        if v.retry() && n < ATTEMPTS {
            notes.push(format!(
                "percobaan {n} terganggu host ({}; liveness tidak dinilai: {})",
                v.disturbed.join(", "),
                v.live.join("; ")
            ));
            continue;
        }
        if !v.disturbed.is_empty() {
            notes.push(format!(
                "percobaan {n} terganggu host: {}",
                v.disturbed.join(", ")
            ));
        }
        outcome = Some((n, v));
        break;
    }
    let (n, v) = outcome.expect("percobaan");

    // Pulihkan SJT, hapus SJL uji dan kunci Redis DB ini.
    for r in &sjt_rows {
        let name = text(r.get("name")).unwrap_or_default();
        let col = |k: &str| r.get(k).cloned().unwrap_or(karat_core::Value::Null);
        exec_sql(
            &site,
            "update `tabScheduled Job Type` set `stopped` = ?, `frequency` = ?, `cron_format` = ?, \
             `create_log` = ?, `last_execution` = ? where `name` = ?",
            &[
                col("stopped"),
                col("frequency"),
                col("cron_format"),
                col("create_log"),
                col("last_execution"),
                name.into(),
            ],
        )
        .await;
    }
    exec_sql(
        &site,
        "delete from `tabScheduled Job Log` where `scheduled_job_type` = ? and `creation` >= ?",
        &[sjt.clone().into(), started_db.into()],
    )
    .await;
    // System Settings kembali ke baris semula dalam urutan semula (hapus lalu sisip ulang satu per satu), lalu L1
    // Single proses lain dibuang lewat bus invalidasi.
    exec_sql(
        &site,
        "delete from `tabSingles` where `doctype` = 'System Settings'",
        &[],
    )
    .await;
    for r in &ss_rows {
        exec_sql(
            &site,
            "insert into `tabSingles` (`doctype`, `field`, `value`) values ('System Settings', ?, ?)",
            &[
                r.get("field").cloned().unwrap_or(karat_core::Value::Null),
                r.get("value").cloned().unwrap_or(karat_core::Value::Null),
            ],
        )
        .await;
    }
    let _ = karat_db::singles::clear_cache(&site, "System Settings").await;
    site.cache
        .delete_pattern("karat:sched:*")
        .await
        .expect("redis");
    site.cache
        .delete_pattern("karat:jobs:*")
        .await
        .expect("redis");

    // Run terakhir yang masih terganggu dengan galat liveness tidak lulus.
    let mut errs = v.failures();
    if v.retry() {
        errs.extend(v.live.iter().cloned());
        errs.push(format!("host terganggu di semua {ATTEMPTS} percobaan"));
    }
    let verdict = if errs.is_empty() { "ok" } else { "GAGAL" };
    let line = format!("acceptance:3\t{verdict}\t{}; percobaan {n}\n", v.m.line());
    let mut out = std::io::stdout();
    for note in &notes {
        let _ = writeln!(out, "acceptance 3: {note}");
    }
    let _ = out.write_all(line.as_bytes());
    let _ = out.flush();
    if errs.is_empty() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    assert!(
        errs.is_empty(),
        "acceptance 3 gagal ({}):\n{}\nlog: {}",
        v.m.line(),
        errs.join("\n"),
        dir.display()
    );
}
