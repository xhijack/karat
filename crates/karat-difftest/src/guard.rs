//! Penjaga oracle hidup (M4-D21, docs/m4/plan.md tahap S3).
//!
//! - (a) **Kunci bersama**: `karat-difftest` yang memanggil oracle memegang kunci bersama `flock` atas
//!   `/tmp/karat-oracle.lock` (`KARAT_ORACLE_LOCK`), file yang sama dengan `scripts/harness.sh: oracle_lock_shared`.
//!   Jendela gerbang (`oracle_window_begin`, kunci eksklusif) menunggu semua kunci bersama lepas, dan sebaliknya.
//!   Di dalam jendela aktif (token `KARAT_ORACLE_WINDOW`, [`crate::fsrestore::inside_oracle_window`]) kunci tidak
//!   diambil. `ORACLE_LOCK_WAIT` (detik, bawaan 600; `0` = gagal cepat) membatasi tunggu.
//! - (c) **Penjaga counter**: snapshot `tabSeries.current`, `tabDocument Naming Rule.counter`, dan nilai sequence
//!   DocType autoincrement (`frappe/database/sequence.py: create_sequence`, nama `scrub(doctype + "_id_seq")`, tanpa
//!   cache sehingga `next_not_cached_value` naik di setiap `nextval`; membacanya tidak menaikkan). Dipakai
//!   `scripts/difftest.sh` saat oracle tidak dipulihkan: berbeda = "counter oracle bergeser".
//! - (c') **Penjaga seed** (review G3 A-5, insiden S9 `kt4-report-limited`): dokumen seed snapshot (daftar
//!   `crates/karat-difftest/data/seed-docs.txt`, dibangkitkan `karat-difftest seed-docs`) per tabel diringkas
//!   `jumlah/terdaftar crc` atas `name|modified`, ikut snapshot counter (jenis [`KIND_SEED`]). Skenario shared yang
//!   menyimpan atau menghapus seed lewat method apa pun (`save_report`, `delete_items`, `frappe.client.save`, PUT
//!   resource) membuat ringkasan berbeda, walau kedua sisi menulis hal yang sama: "seed oracle bergeser".
//! - (d) **Daftar tolak**: DocType yang penamaannya menaikkan counter (`frappe/model/naming.py: set_new_name`,
//!   `set_name_from_naming_options`, `set_naming_from_document_naming_rule`; `address.py: Address.autoname`). Skenario
//!   `isolation: shared` tidak boleh menyisipkan langsung ke DocType itu. Daftar dibangkitkan dari DB hasil snapshot
//!   ke `crates/karat-difftest/data/counter-doctypes.txt` (`karat-difftest counter-doctypes`).

use crate::db::DbError;
use crate::scenario::{Isolation, Loaded, Step, milestone_rank};
use regex::Regex;
use serde_json::Value;
use sqlx::mysql::MySqlConnection;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

/// Tunggu kunci bersama bawaan (detik), sama dengan `oracle_lock_shared`.
pub const DEFAULT_LOCK_WAIT: u64 = 600;

/// Selang percobaan ulang kunci bersama (std tidak punya `flock -w`).
const LOCK_POLL: Duration = Duration::from_millis(200);

/// Milestone pertama yang tunduk ke daftar tolak (M4-D21 d). Skenario sebelumnya ditulis sebelum aturan ini dan
/// hanya dijalankan ke oracle hidup dalam pemulihan (CI atau jendela); `--check` mencetaknya sebagai catatan.
pub const DENY_FROM_MILESTONE: u32 = 4;

/// Daftar tolak ter-commit (dibangkitkan, M4-D21 d).
pub const COUNTER_DOCTYPES: &str = include_str!("../data/counter-doctypes.txt");

/// Path daftar tolak relatif terhadap root repo (tujuan tulis `counter-doctypes`).
pub const COUNTER_DOCTYPES_PATH: &str = "crates/karat-difftest/data/counter-doctypes.txt";

/// Daftar dokumen seed snapshot ter-commit (dibangkitkan, review G3 A-5).
pub const SEED_DOCS: &str = include_str!("../data/seed-docs.txt");

/// Path daftar seed relatif terhadap root repo (tujuan tulis `seed-docs`).
pub const SEED_DOCS_PATH: &str = "crates/karat-difftest/data/seed-docs.txt";

/// Tabel seed selain semua `tabKT %` (fixture `karat_fixtures`): Report `kt4-report-*` (insiden S9), User Permission
/// dan DocShare fixture (M4-D4 b: tidak ditulis di oracle hidup), Number Card dan Custom Icon v4. Sejak K-M5-28 (review
/// G1 G1E-3) juga seed v5 di luar `tabKT*`: Comment `kt5-cmt-*` (v16 `comment.py:update_comment_in_doc` hanya menaruh
/// `{"name"}` di `_comments` induk, jadi isi Comment yang berubah tidak terlihat di ringkasan induk), Communication
/// `kt5-comm-*`, Document Follow `kt5-follow-1`, ToDo, Version, User Group `kt5-group` beserta User Group Member, dan
/// Session Default `kt5-session-default-1`; semua baris snapshot tabel itu ikut daftar (baris baru buatan agen tidak).
/// Tabel yang ditulis pemakaian biasa (`tabUser` saat login, `tabDashboard Chart.last_synced_on`, Workspace,
/// DefaultValue, File folder) tidak dimasukkan.
pub const SEED_EXTRA_TABLES: [&str; 13] = [
    "tabComment",
    "tabCommunication",
    "tabCustom Icon",
    "tabDocShare",
    "tabDocument Follow",
    "tabNumber Card",
    "tabReport",
    "tabSession Default",
    "tabToDo",
    "tabUser Group",
    "tabUser Group Member",
    "tabUser Permission",
    "tabVersion",
];

/// DocType yang controller-nya menaikkan counter tanpa autoname ber-counter di meta.
pub const CONTROLLER_COUNTERS: [(&str, &str); 1] = [(
    "Address",
    "controller address.py:Address.autoname, make_autoname `<judul>-<tipe>-.#` bila nama sudah ada",
)];

#[derive(Debug, thiserror::Error)]
pub enum GuardError {
    #[error("ORACLE_LOCK_WAIT bukan angka: `{0}`")]
    BadWait(String),
    #[error("jendela oracle aktif ({0}); gagal cepat (ORACLE_LOCK_WAIT=0)")]
    WindowActive(String),
    #[error("jendela oracle aktif: kunci bersama {path} tidak didapat dalam {secs} detik ({desc})")]
    LockTimeout {
        path: String,
        secs: u64,
        desc: String,
    },
    #[error("kunci oracle {path}: {err}")]
    LockIo { path: String, err: std::io::Error },
    /// Penanda kotor `<kunci>.dirty` ada (M5-D5 k): jendela terakhir tidak menyelesaikan langkah akhirnya.
    #[error(
        "oracle kotor: {0}; kunci bersama ditolak sampai langkah pemulihan jendela selesai (M5-D5 k; ORCH/agen \
         gerbang: oracle_window_begin, pemulihan, oracle_dirty_clear)"
    )]
    Dirty(String),
    #[error(transparent)]
    Db(#[from] DbError),
    #[error("{0}")]
    Format(String),
}

// ---------------------------------------------------------------------------------------------------------------
// (a) Kunci bersama

/// Kunci bersama oracle yang dipegang sampai di-drop (fd ditutup = `flock` lepas).
#[derive(Debug)]
pub struct OracleLock {
    file: Option<File>,
    /// Keterangan untuk log run.
    pub note: String,
}

impl OracleLock {
    /// Benar bila kunci bersama benar-benar dipegang (bukan di dalam jendela).
    pub fn held(&self) -> bool {
        self.file.is_some()
    }
}

/// `ORACLE_LOCK_WAIT` (detik). Kosong = bawaan.
pub fn lock_wait_secs(raw: Option<&str>) -> Result<u64, GuardError> {
    match raw.map(str::trim).filter(|v| !v.is_empty()) {
        None => Ok(DEFAULT_LOCK_WAIT),
        Some(v) if v.bytes().all(|b| b.is_ascii_digit()) => {
            v.parse().map_err(|_| GuardError::BadWait(v.to_owned()))
        }
        Some(v) => Err(GuardError::BadWait(v.to_owned())),
    }
}

/// Ambil kunci bersama dengan aturan `oracle_lock_shared`: di dalam jendela tidak diambil; bila jendela aktif,
/// `wait` nol gagal cepat, selain itu tunggu paling lama `wait` (pesan tunggu dikirim ke `notice` sekali). Sesudah
/// kunci didapat, penanda kotor `<kunci>.dirty` (M5-D5 k) membuat panggilan gagal [`GuardError::Dirty`] walau
/// penahan jendela sudah mati (penanda ditulis dan dihapus pemegang kunci eksklusif, jadi keadaannya tetap selama
/// kunci bersama dipegang).
pub fn acquire_shared(
    path: &Path,
    wait: Duration,
    inside_window: bool,
    notice: &mut dyn FnMut(String),
) -> Result<OracleLock, GuardError> {
    if inside_window {
        return Ok(OracleLock {
            file: None,
            note: format!(
                "di dalam {}: kunci bersama oracle tidak diambil",
                window_desc(path)
            ),
        });
    }
    let io = |err| GuardError::LockIo {
        path: path.display().to_string(),
        err,
    };
    let file = OpenOptions::new()
        .append(true)
        .create(true)
        .open(path)
        .map_err(io)?;
    let start = Instant::now();
    let mut told = false;
    loop {
        match file.try_lock_shared() {
            Ok(()) => {
                let dirty = crate::fsrestore::dirty_path_of(path);
                if dirty.exists() {
                    // `file` di-drop: kunci bersama lepas.
                    return Err(GuardError::Dirty(dirty_desc(&dirty)));
                }
                return Ok(OracleLock {
                    file: Some(file),
                    note: format!("kunci bersama oracle {}", path.display()),
                });
            }
            Err(TryLockError::Error(e)) => return Err(io(e)),
            Err(TryLockError::WouldBlock) => {}
        }
        if wait.is_zero() {
            return Err(GuardError::WindowActive(window_desc(path)));
        }
        if start.elapsed() >= wait {
            return Err(GuardError::LockTimeout {
                path: path.display().to_string(),
                secs: wait.as_secs(),
                desc: window_desc(path),
            });
        }
        if !told {
            notice(format!(
                "jendela oracle aktif ({}); menunggu kunci bersama paling lama {} detik",
                window_desc(path),
                wait.as_secs()
            ));
            told = true;
        }
        std::thread::sleep(LOCK_POLL.min(wait.saturating_sub(start.elapsed())));
    }
}

/// [`acquire_shared`] dengan path dan jendela dari env (`KARAT_ORACLE_LOCK`, `KARAT_ORACLE_WINDOW`,
/// `ORACLE_LOCK_WAIT`), sama dengan `scripts/harness.sh`.
pub fn acquire_from_env(notice: &mut dyn FnMut(String)) -> Result<OracleLock, GuardError> {
    let wait = lock_wait_secs(std::env::var("ORACLE_LOCK_WAIT").ok().as_deref())?;
    acquire_shared(
        &crate::fsrestore::oracle_lock_path(),
        Duration::from_secs(wait),
        crate::fsrestore::inside_oracle_window(),
        notice,
    )
}

/// Ringkasan penanda kotor seperti `scripts/harness.sh: oracle_dirty_desc`.
fn dirty_desc(dirty: &Path) -> String {
    let text = std::fs::read_to_string(dirty).unwrap_or_default();
    let get = |k: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(k).and_then(|r| r.strip_prefix('=')))
            .filter(|v| !v.is_empty())
            .unwrap_or("?")
            .to_owned()
    };
    format!(
        "penanda kotor {} dari jendela '{}' sejak {}",
        dirty.display(),
        get("label"),
        get("since")
    )
}

/// Ringkasan jendela dari `<kunci>.window` seperti `_oracle_window_desc`.
fn window_desc(lock: &Path) -> String {
    let mut state = lock.as_os_str().to_owned();
    state.push(".window");
    let text = std::fs::read_to_string(PathBuf::from(state)).unwrap_or_default();
    let get = |k: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(k).and_then(|r| r.strip_prefix('=')))
            .unwrap_or("")
            .to_owned()
    };
    let pid = get("pid");
    if !pid.is_empty()
        && pid.bytes().all(|b| b.is_ascii_digit())
        && Path::new(&format!("/proc/{pid}")).exists()
    {
        format!(
            "jendela '{}' pid {pid} sejak {}",
            get("label"),
            get("since")
        )
    } else {
        format!("kunci {} dipegang proses lain", lock.display())
    }
}

// ---------------------------------------------------------------------------------------------------------------
// (c) Penjaga counter

/// Jenis counter.
pub const KIND_SERIES: &str = "tabSeries";
pub const KIND_DNR: &str = "Document Naming Rule";
pub const KIND_SEQUENCE: &str = "sequence";
/// Baris jejak tulis oracle hidup yang dilarang M4-D4 (b, g), bukan counter penamaan (review G1 B-4).
pub const KIND_ROWS: &str = "rows";
/// Ringkasan dokumen seed per tabel (review G3 A-5): `<jumlah ada>/<jumlah terdaftar> <crc>`.
pub const KIND_SEED: &str = "seed";
/// Nilai informatif (M5-D21): dicetak bila berubah ([`info_drift`]) tetapi tidak menggagalkan ([`counter_drift`]
/// melewatinya). Lonceng, Notification Log, tema, dan sesi user seed berubah oleh pemakaian baca biasa.
pub const KIND_INFO: &str = "info";

/// Kolom meta standar yang ditulis tanpa mengubah `modified` (`like.py: _toggle_like`, `comment.py:
/// update_comments_in_parent`, `tag.py: DocTags.update`, `assign_to.py: add` lewat `frappe.db.set_value(...,
/// update_modified=False)`), sehingga ikut ringkasan seed (review G4 C-3, M5-D21). Hanya kolom yang ada di tabel
/// (tabel anak tidak punya).
pub const SEED_META_COLUMNS: [&str; 4] = ["_liked_by", "_comments", "_user_tags", "_assign"];

/// User seed fixture (v1-v5) untuk nilai informatif per user.
const SEED_USER_FILTER: &str = "(`name` = 'Administrator' OR `name` LIKE 'user\\_%@example.com')";

/// Kueri baris jejak [`KIND_ROWS`]: `(nama kunci, SQL satu nilai)`. Semua hanya `SELECT`.
/// - `Dashboard Settings`: jumlah baris (dasar 0). `desk/desktop.py: get_desktop_page` ->
///   `dashboard_settings.py: create_dashboard_settings` menyisipkan baris saat workspace ber-chart dibuka.
/// - `Notification Settings user_nosettings`: ada/tidaknya baris user tanpa Notification Settings (dasar 0;
///   `GET /desk` pertamanya menulis dan meng-commit baris itu, M4-D4 g).
/// - `Dashboard Chart last_synced_on`: nilai terbesar; `dashboard_chart.py: get` (lewat `dashboard_chart.get`)
///   menulis `last_synced_on` saat chart dihitung ulang.
const ROW_PROBES: &[(&str, &str)] = &[
    (
        "Dashboard Settings (jumlah baris)",
        "SELECT CAST(COUNT(*) AS CHAR) FROM `tabDashboard Settings`",
    ),
    (
        "Notification Settings user_nosettings@example.com (jumlah baris)",
        "SELECT CAST(COUNT(*) AS CHAR) FROM `tabNotification Settings` \
         WHERE `name` = 'user_nosettings@example.com'",
    ),
    (
        "Dashboard Chart last_synced_on (maks)",
        "SELECT CAST(MAX(`last_synced_on`) AS CHAR) FROM `tabDashboard Chart`",
    ),
    // Review G3 A-5: User Permission tidak boleh ditulis di oracle hidup sama sekali (M4-D4 b); ringkasan seed hanya
    // melihat baris snapshot, jadi sisipan baru dihitung di sini.
    (
        "User Permission (jumlah baris)",
        "SELECT CAST(COUNT(*) AS CHAR) FROM `tabUser Permission`",
    ),
    // M5-D21 (H-C8, M5-D5 b): DocType kustomisasi dan user/role tidak ditulis di oracle hidup.
    (
        "Custom Field (jumlah baris)",
        "SELECT CAST(COUNT(*) AS CHAR) FROM `tabCustom Field`",
    ),
    (
        "Property Setter (jumlah baris)",
        "SELECT CAST(COUNT(*) AS CHAR) FROM `tabProperty Setter`",
    ),
    (
        "User (jumlah baris)",
        "SELECT CAST(COUNT(*) AS CHAR) FROM `tabUser`",
    ),
    (
        "Role (jumlah baris)",
        "SELECT CAST(COUNT(*) AS CHAR) FROM `tabRole`",
    ),
    (
        "Has Role (jumlah baris)",
        "SELECT CAST(COUNT(*) AS CHAR) FROM `tabHas Role`",
    ),
    (
        "Custom DocPerm (jumlah baris)",
        "SELECT CAST(COUNT(*) AS CHAR) FROM `tabCustom DocPerm`",
    ),
];

/// Kunci [`KIND_ROWS`] sidik skema tabel `tabKT*` (H-C8): DDL tak sengaja di oracle hidup (Custom Field, Property
/// Setter kolom, Customize Form) mengubah kolom atau index tabel fixture tanpa mengubah counter mana pun.
pub const SCHEMA_KT_KEY: &str = "skema tabKT* (sidik)";

/// Kueri nilai informatif [`KIND_INFO`]: `(awalan kunci, SQL dua kolom kunci-nilai)`. Semua hanya `SELECT`.
const INFO_PROBES: &[(&str, &str)] = &[
    (
        "Notification Settings seen",
        "SELECT `name`, CAST(`seen` AS CHAR) FROM `tabNotification Settings` WHERE `name` = 'Administrator' \
         OR `name` LIKE 'user\\_%@example.com'",
    ),
    (
        "Notification Log for_user (jumlah)",
        "SELECT IFNULL(`for_user`, ''), CAST(COUNT(*) AS CHAR) FROM `tabNotification Log` GROUP BY `for_user`",
    ),
];

/// Snapshot counter oracle: `(jenis, nama) -> nilai`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Counters {
    pub entries: BTreeMap<(String, String), String>,
}

impl Counters {
    /// TSV `jenis<TAB>nama<TAB>nilai` per baris, terurut; `\`, TAB, dan baris baru di-escape.
    pub fn render(&self) -> String {
        let mut out = String::from("# karat-difftest counters (M4-D21 c)\n");
        for ((kind, name), value) in &self.entries {
            out.push_str(&format!(
                "{}\t{}\t{}\n",
                escape(kind),
                escape(name),
                escape(value)
            ));
        }
        out
    }

    pub fn parse(text: &str) -> Result<Self, GuardError> {
        let mut entries = BTreeMap::new();
        for (i, line) in text.lines().enumerate() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let cols: Vec<&str> = line.split('\t').collect();
            let [kind, name, value] = cols.as_slice() else {
                return Err(GuardError::Format(format!(
                    "baris {} snapshot counter bukan 3 kolom: {line:?}",
                    i + 1
                )));
            };
            entries.insert((unescape(kind), unescape(name)), unescape(value));
        }
        Ok(Counters { entries })
    }
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\n', "\\n")
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some(o) => out.push(o),
            None => out.push('\\'),
        }
    }
    out
}

/// Baca counter dari DB site (koneksi ke DB oracle; hanya `SELECT`).
pub async fn read_counters(conn: &mut MySqlConnection) -> Result<Counters, GuardError> {
    let mut entries = BTreeMap::new();
    let series: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT `name`, CAST(`current` AS CHAR) FROM `tabSeries`")
            .fetch_all(&mut *conn)
            .await
            .map_err(DbError::from)?;
    for (name, current) in series {
        entries.insert(
            (KIND_SERIES.to_owned(), name),
            current.unwrap_or_else(|| "NULL".into()),
        );
    }
    let rules: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT `name`, CAST(`counter` AS CHAR) FROM `tabDocument Naming Rule`")
            .fetch_all(&mut *conn)
            .await
            .map_err(DbError::from)?;
    for (name, counter) in rules {
        entries.insert(
            (KIND_DNR.to_owned(), name),
            counter.unwrap_or_else(|| "NULL".into()),
        );
    }
    let seqs: Vec<String> = sqlx::query_scalar(
        "SELECT TABLE_NAME FROM information_schema.TABLES \
         WHERE TABLE_SCHEMA = DATABASE() AND TABLE_TYPE = 'SEQUENCE' ORDER BY TABLE_NAME",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(DbError::from)?;
    for seq in seqs {
        let q = crate::dbdiff::quote(&seq)?;
        // `SELECT` dari tabel sequence tidak memanggil `nextval` (MariaDB: baris tunggal keadaan sequence).
        let v: Option<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT CAST(`next_not_cached_value` AS CHAR) FROM {q}"
        )))
        .fetch_one(&mut *conn)
        .await
        .map_err(DbError::from)?;
        entries.insert(
            (KIND_SEQUENCE.to_owned(), seq),
            v.unwrap_or_else(|| "NULL".into()),
        );
    }
    for (name, sql) in ROW_PROBES {
        let v: Option<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(*sql))
            .fetch_one(&mut *conn)
            .await
            .map_err(DbError::from)?;
        entries.insert(
            (KIND_ROWS.to_owned(), (*name).to_owned()),
            v.unwrap_or_else(|| "NULL".into()),
        );
    }
    let seeds = SeedList::embedded().map_err(GuardError::Format)?;
    for (table, value) in read_seed_digests(conn, &seeds).await? {
        entries.insert((KIND_SEED.to_owned(), table), value);
    }
    let db: Option<String> = sqlx::query_scalar("SELECT DATABASE()")
        .fetch_one(&mut *conn)
        .await
        .map_err(DbError::from)?;
    let db = db.ok_or_else(|| GuardError::Format("koneksi counter tanpa database".into()))?;
    let schema = crate::schema::SchemaDump::load(conn, &db).await?;
    entries.insert(
        (KIND_ROWS.to_owned(), SCHEMA_KT_KEY.to_owned()),
        schema
            .combined_fingerprint("tabKT")
            .unwrap_or_else(|| "tanpa tabel".into()),
    );
    for (prefix, sql) in INFO_PROBES {
        let rows: Vec<(Option<String>, Option<String>)> = sqlx::query_as(sqlx::AssertSqlSafe(*sql))
            .fetch_all(&mut *conn)
            .await
            .map_err(DbError::from)?;
        for (k, v) in rows {
            entries.insert(
                (
                    KIND_INFO.to_owned(),
                    format!("{prefix} {}", k.unwrap_or_default()),
                ),
                v.unwrap_or_else(|| "NULL".into()),
            );
        }
    }
    let users: Vec<(String, Option<String>)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT `name`, `desk_theme` FROM `tabUser` WHERE {SEED_USER_FILTER}"
    )))
    .fetch_all(&mut *conn)
    .await
    .map_err(DbError::from)?;
    for (u, theme) in users {
        entries.insert(
            (KIND_INFO.to_owned(), format!("User desk_theme {u}")),
            theme.unwrap_or_else(|| "NULL".into()),
        );
    }
    let sessions: Vec<(String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT `user`, CAST(COUNT(*) AS CHAR) FROM `tabSessions` WHERE {} GROUP BY `user`",
        SEED_USER_FILTER.replace("`name`", "`user`")
    )))
    .fetch_all(&mut *conn)
    .await
    .map_err(DbError::from)?;
    for (u, n) in sessions {
        entries.insert((KIND_INFO.to_owned(), format!("Sessions (jumlah) {u}")), n);
    }
    Ok(Counters { entries })
}

// ---------------------------------------------------------------------------------------------------------------
// (c') Penjaga seed (review G3 A-5)

/// Daftar dokumen seed snapshot: tabel -> nama (terurut).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SeedList {
    pub tables: BTreeMap<String, Vec<String>>,
}

impl SeedList {
    /// `tabel<TAB>nama` per baris; komentar `#`. Tabel harus `tabKT %` atau [`SEED_EXTRA_TABLES`], nama tidak kosong
    /// dan tidak ganda per tabel.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut tables: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (i, line) in text.lines().enumerate() {
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((table, name)) = line.split_once('\t') else {
                return Err(format!(
                    "{SEED_DOCS_PATH}:{}: bukan `tabel<TAB>nama`",
                    i + 1
                ));
            };
            if !is_seed_table(table) {
                return Err(format!(
                    "{SEED_DOCS_PATH}:{}: tabel `{table}` bukan tabel seed (tabKT % atau SEED_EXTRA_TABLES)",
                    i + 1
                ));
            }
            let names = tables.entry(table.to_owned()).or_default();
            if name.is_empty() || names.iter().any(|n| n == name) {
                return Err(format!(
                    "{SEED_DOCS_PATH}:{}: nama kosong atau ganda `{table}` `{name}`",
                    i + 1
                ));
            }
            names.push(name.to_owned());
        }
        for names in tables.values_mut() {
            names.sort();
        }
        Ok(SeedList { tables })
    }

    /// Daftar ter-commit ([`SEED_DOCS`]).
    pub fn embedded() -> Result<Self, String> {
        Self::parse(SEED_DOCS)
    }

    pub fn len(&self) -> usize {
        self.tables.values().map(Vec::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn render(&self) -> String {
        let mut out = String::from(
            "# Dokumen seed snapshot (review G3 A-5): ringkasan `name|modified` per tabel ikut penjaga counter\n\
             # (`karat-difftest counters`, scripts/difftest.sh tanpa pemulihan oracle, karat-difftest dengan --oracle-db,\n\
             # globalSetup Playwright TARGET=oracle). Dibangkitkan `karat-difftest seed-docs` dari DB hasil pemulihan\n\
             # fixtures/snapshot.sql.gz; jangan diedit manual (bangkitkan ulang setelah fixture berubah).\n\
             # tabel<TAB>nama\n",
        );
        for (table, names) in &self.tables {
            for n in names {
                out.push_str(&format!("{table}\t{n}\n"));
            }
        }
        out
    }
}

/// Tabel seed: semua tabel fixture `tabKT %` dan [`SEED_EXTRA_TABLES`].
pub fn is_seed_table(table: &str) -> bool {
    table.starts_with("tabKT ") || SEED_EXTRA_TABLES.contains(&table)
}

/// Ringkasan seed per tabel: `<jumlah ada>/<jumlah terdaftar> <BIT_XOR(CRC32(name|modified[|kolom meta]))>`. Seed yang
/// dihapus menurunkan jumlah; seed yang disimpan mengubah `modified` dan crc; like, komentar, tag, dan assign yang
/// menulis kolom [`SEED_META_COLUMNS`] tanpa `modified` (M5-D21) juga mengubah crc. Tabel yang hilang: `tabel tidak
/// ada`.
pub async fn read_seed_digests(
    conn: &mut MySqlConnection,
    seeds: &SeedList,
) -> Result<Vec<(String, String)>, GuardError> {
    let mut out = Vec::with_capacity(seeds.tables.len());
    for (table, names) in &seeds.tables {
        let exists: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = ?",
        )
        .bind(table)
        .fetch_one(&mut *conn)
        .await
        .map_err(DbError::from)?;
        if exists == 0 {
            out.push((table.clone(), "tabel tidak ada".to_owned()));
            continue;
        }
        let q = crate::dbdiff::quote(table)?;
        let meta: Vec<String> = sqlx::query_scalar(
            "SELECT COLUMN_NAME FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = ? \
             AND COLUMN_NAME IN ('_liked_by', '_comments', '_user_tags', '_assign') ORDER BY COLUMN_NAME",
        )
        .bind(table)
        .fetch_all(&mut *conn)
        .await
        .map_err(DbError::from)?;
        let cols = seed_crc_columns(&meta);
        let marks = vec!["?"; names.len()].join(", ");
        let sql = format!(
            "SELECT CAST(COUNT(*) AS CHAR), CAST(COALESCE(BIT_XOR(CRC32(CONCAT_WS('|', {cols}))), 0) AS CHAR) \
             FROM {q} WHERE `name` IN ({marks})"
        );
        let mut query = sqlx::query_as::<_, (String, String)>(sqlx::AssertSqlSafe(sql));
        for n in names {
            query = query.bind(n);
        }
        let (count, crc) = query.fetch_one(&mut *conn).await.map_err(DbError::from)?;
        out.push((table.clone(), format!("{count}/{} {crc}", names.len())));
    }
    Ok(out)
}

/// Kolom crc ringkasan seed: `name`, `modified`, lalu kolom meta yang ada (urut [`SEED_META_COLUMNS`] yang diketahui,
/// `IFNULL` supaya posisi tetap; nama lain diabaikan).
fn seed_crc_columns(present: &[String]) -> String {
    let mut cols = vec!["`name`".to_owned(), "`modified`".to_owned()];
    for c in SEED_META_COLUMNS {
        if present.iter().any(|p| p == c) {
            cols.push(format!("IFNULL(`{c}`, '')"));
        }
    }
    cols.join(", ")
}

/// Bangun daftar seed dari DB hasil pemulihan snapshot (hanya `SELECT`): semua baris tabel seed ([`is_seed_table`])
/// yang ada; tabel kosong dilewati.
pub async fn read_seed_list(conn: &mut MySqlConnection) -> Result<SeedList, GuardError> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT TABLE_NAME FROM information_schema.TABLES \
         WHERE TABLE_SCHEMA = DATABASE() AND TABLE_TYPE = 'BASE TABLE' ORDER BY TABLE_NAME",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(DbError::from)?;
    let mut list = SeedList::default();
    for table in tables.into_iter().filter(|t| is_seed_table(t)) {
        let q = crate::dbdiff::quote(&table)?;
        // `CAST`: `name` DocType autoincrement (KT AutoInc) bertipe BIGINT. Urut teks seperti [`SeedList::parse`].
        let mut names: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT CAST(`name` AS CHAR) FROM {q}"
        )))
        .fetch_all(&mut *conn)
        .await
        .map_err(DbError::from)?;
        names.sort();
        if !names.is_empty() {
            list.tables.insert(table, names);
        }
    }
    Ok(list)
}

/// Selisih dua snapshot: nilai berubah, kunci hilang, dan kunci baru (M4-D4 b: oracle hidup tidak boleh
/// menyisipkan ke DocType ber-seri sama sekali, jadi kunci seri baru juga pergeseran).
pub fn counter_drift(before: &Counters, after: &Counters) -> Vec<String> {
    drift_of(before, after, |k| k != KIND_INFO)
}

/// Perubahan nilai informatif [`KIND_INFO`] (M5-D21): dicetak, tidak menggagalkan.
pub fn info_drift(before: &Counters, after: &Counters) -> Vec<String> {
    drift_of(before, after, |k| k == KIND_INFO)
}

fn drift_of(before: &Counters, after: &Counters, keep: impl Fn(&str) -> bool) -> Vec<String> {
    let mut out = Vec::new();
    for ((kind, name), v) in before.entries.iter().filter(|((k, _), _)| keep(k)) {
        match after.entries.get(&(kind.clone(), name.clone())) {
            Some(w) if w == v => {}
            Some(w) => out.push(format!("{kind} `{name}`: {v} -> {w}")),
            None => out.push(format!("{kind} `{name}`: {v} -> (hilang)")),
        }
    }
    for ((kind, name), w) in after.entries.iter().filter(|((k, _), _)| keep(k)) {
        if !before.entries.contains_key(&(kind.clone(), name.clone())) {
            out.push(format!("{kind} `{name}`: (baru) -> {w}"));
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------
// (d) Daftar tolak

/// Baris `tabDocType` yang relevan untuk penamaan.
#[derive(Debug, Clone, Default)]
pub struct RegistryDoctype {
    pub name: String,
    pub autoname: String,
    pub issingle: bool,
    pub istable: bool,
}

/// Registri penamaan satu DB site (sumber [`build_deny`]).
#[derive(Debug, Clone, Default)]
pub struct Registry {
    pub doctypes: Vec<RegistryDoctype>,
    /// `autoname` dari Property Setter (`property = 'autoname'`, `doctype_or_field = 'DocType'`): `(DocType, nilai)`.
    pub autoname_setters: Vec<(String, String)>,
    /// Document Naming Rule: `(nama rule, document_type, disabled)`.
    pub naming_rules: Vec<(String, String, bool)>,
    /// Field Table/Table MultiSelect (DocField dan Custom Field): `(induk, DocType anak)`.
    pub tables: Vec<(String, String)>,
}

/// Alasan `autoname` menaikkan counter (`naming.py: set_new_name` dan `set_name_from_naming_options`), atau `None`
/// untuk `hash`, `field:`, `prompt`, `UUID`, `format:` tanpa `#`, dan kosong.
pub fn autoname_reason(autoname: &str) -> Option<String> {
    let a = autoname.trim();
    let lower = a.to_lowercase();
    if lower == "autoincrement" {
        return Some("autoincrement (sequence `<doctype>_id_seq`)".into());
    }
    if lower.starts_with("naming_series:") {
        return Some("naming_series: (tabSeries)".into());
    }
    if ["field:", "prompt", "hash", "uuid"]
        .iter()
        .any(|p| lower.starts_with(p))
    {
        return None;
    }
    if lower.starts_with("format:") {
        return a
            .contains('#')
            .then(|| format!("format ber-# `{a}` (tabSeries)"));
    }
    a.contains('#')
        .then(|| format!("autoname ber-# `{a}` (make_autoname, tabSeries)"))
}

/// Daftar tolak: `DocType -> alasan`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DenyList {
    pub entries: BTreeMap<String, String>,
}

impl DenyList {
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut entries = BTreeMap::new();
        for (i, line) in text.lines().enumerate() {
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((dt, why)) = line.split_once('\t') else {
                return Err(format!(
                    "{COUNTER_DOCTYPES_PATH}:{}: bukan `DocType<TAB>alasan`",
                    i + 1
                ));
            };
            if dt.is_empty() || entries.insert(dt.to_owned(), why.to_owned()).is_some() {
                return Err(format!(
                    "{COUNTER_DOCTYPES_PATH}:{}: DocType kosong atau ganda `{dt}`",
                    i + 1
                ));
            }
        }
        Ok(DenyList { entries })
    }

    /// Daftar ter-commit ([`COUNTER_DOCTYPES`]).
    pub fn embedded() -> Result<Self, String> {
        Self::parse(COUNTER_DOCTYPES)
    }

    pub fn render(&self) -> String {
        let mut out = String::from(
            "# Daftar tolak counter (M4-D21 d): DocType yang penamaannya menaikkan tabSeries, counter Document Naming\n\
             # Rule, atau sequence autoincrement. Skenario `isolation: shared` M4+ tidak boleh menyisipkan langsung ke\n\
             # DocType ini (`karat-difftest --check`). Dibangkitkan `karat-difftest counter-doctypes` dari DB hasil\n\
             # pemulihan fixtures/snapshot.sql.gz; jangan diedit manual (bangkitkan ulang setelah fixture berubah, G1).\n\
             # DocType<TAB>alasan\n",
        );
        for (dt, why) in &self.entries {
            out.push_str(&format!("{dt}\t{why}\n"));
        }
        out
    }
}

/// Bangun daftar tolak dari registri (fungsi murni, diuji dengan registri palsu).
pub fn build_deny(reg: &Registry) -> DenyList {
    let mut why: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let singles: BTreeSet<&str> = reg
        .doctypes
        .iter()
        .filter(|d| d.issingle)
        .map(|d| d.name.as_str())
        .collect();
    let mut autoname: BTreeMap<&str, &str> = reg
        .doctypes
        .iter()
        .map(|d| (d.name.as_str(), d.autoname.as_str()))
        .collect();
    // Property Setter `autoname` menimpa meta (`frappe/model/meta.py: Meta.apply_property_setters`).
    for (dt, v) in &reg.autoname_setters {
        autoname.insert(dt.as_str(), v.as_str());
    }
    for (dt, a) in &autoname {
        if singles.contains(dt) {
            continue; // Single dinamai DocType-nya sendiri (`set_new_name`).
        }
        if let Some(r) = autoname_reason(a) {
            why.entry((*dt).to_owned()).or_default().push(r);
        }
    }
    for (rule, dt, disabled) in &reg.naming_rules {
        why.entry(dt.clone()).or_default().push(format!(
            "Document Naming Rule `{rule}`{}",
            if *disabled { " (nonaktif)" } else { "" }
        ));
    }
    for (dt, r) in CONTROLLER_COUNTERS {
        why.entry(dt.to_owned()).or_default().push(r.to_owned());
    }
    // Induk dari tabel anak ber-counter: baris anak dinamai saat induknya disisipkan (`Document._set_name` per anak).
    let istable: BTreeSet<&str> = reg
        .doctypes
        .iter()
        .filter(|d| d.istable)
        .map(|d| d.name.as_str())
        .collect();
    let counted_children: BTreeSet<String> = why
        .keys()
        .filter(|k| istable.contains(k.as_str()))
        .cloned()
        .collect();
    let mut parents: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (parent, child) in &reg.tables {
        if counted_children.contains(child) && !singles.contains(parent.as_str()) {
            parents
                .entry(parent.clone())
                .or_default()
                .push(format!("tabel anak `{child}` ber-counter"));
        }
    }
    for (p, r) in parents {
        why.entry(p).or_default().extend(r);
    }
    DenyList {
        entries: why
            .into_iter()
            .map(|(dt, mut r)| {
                r.dedup();
                (dt, r.join("; "))
            })
            .collect(),
    }
}

/// Baca registri penamaan dari DB site (hanya `SELECT`).
pub async fn read_registry(conn: &mut MySqlConnection) -> Result<Registry, GuardError> {
    let rows: Vec<(String, Option<String>, i64, i64)> = sqlx::query_as(
        "SELECT `name`, `autoname`, CAST(`issingle` AS SIGNED), CAST(`istable` AS SIGNED) FROM `tabDocType`",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(DbError::from)?;
    let doctypes = rows
        .into_iter()
        .map(|(name, autoname, issingle, istable)| RegistryDoctype {
            name,
            autoname: autoname.unwrap_or_default(),
            issingle: issingle != 0,
            istable: istable != 0,
        })
        .collect();
    let autoname_setters: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT `doc_type`, `value` FROM `tabProperty Setter` \
         WHERE `property` = 'autoname' AND `doctype_or_field` = 'DocType'",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(DbError::from)?;
    let naming_rules: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT `name`, `document_type`, CAST(`disabled` AS SIGNED) FROM `tabDocument Naming Rule`",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(DbError::from)?;
    let tables: Vec<(String, String)> = sqlx::query_as(
        "SELECT `parent`, `options` FROM `tabDocField` \
         WHERE `fieldtype` IN ('Table', 'Table MultiSelect') AND `options` IS NOT NULL \
         UNION SELECT `dt`, `options` FROM `tabCustom Field` \
         WHERE `fieldtype` IN ('Table', 'Table MultiSelect') AND `options` IS NOT NULL",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(DbError::from)?;
    Ok(Registry {
        doctypes,
        autoname_setters: autoname_setters
            .into_iter()
            .map(|(d, v)| (d, v.unwrap_or_default()))
            .collect(),
        naming_rules: naming_rules
            .into_iter()
            .map(|(n, d, x)| (n, d, x != 0))
            .collect(),
        tables,
    })
}

/// Bentuk sisip langsung yang dikenali (M4-D21 d).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Insert {
    pub doctype: String,
    pub form: &'static str,
}

static DOCTYPE_KEY: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r#""doctype"\s*:\s*"([^"\\]+)""#).ok());

/// Sisip langsung oleh satu langkah: `POST /api/resource/<DT>`, `POST /api/v2/document/<DT>`,
/// `frappe.client.insert`/`insert_many` (POST/PUT, `frappe/client.py`), dan `savedocs` dokumen baru (`__islocal` atau
/// tanpa `name`, `frappe/desk/form/save.py: savedocs`). `${var}` di path diisi dari `vars` skenario yang statis;
/// yang tidak bisa diisi dilewati (penjaga counter runtime menangkapnya).
pub fn direct_inserts(step: &Step, vars: &BTreeMap<String, String>) -> Vec<Insert> {
    let req = &step.request;
    let method = req.method.to_ascii_uppercase();
    let path = fill(req.path.split('?').next().unwrap_or(""), vars);
    let path = percent_decode(&path);
    let mut out = Vec::new();
    let mut push = |dt: &str, form: &'static str| {
        let dt = fill(dt, vars);
        if !dt.is_empty() && !dt.contains("${") {
            out.push(Insert { doctype: dt, form });
        }
    };
    for (prefix, form) in [
        ("/api/resource/", "POST /api/resource"),
        ("/api/v2/document/", "POST /api/v2/document"),
    ] {
        if method == "POST"
            && let Some(dt) = path.strip_prefix(prefix)
            && !dt.is_empty()
            && !dt.contains('/')
        {
            push(dt, form);
        }
    }
    let called = ["/api/method/", "/api/v2/method/"]
        .iter()
        .find_map(|p| path.strip_prefix(p));
    let Some(called) = called else {
        return out;
    };
    let arg = |key: &str| -> Option<Value> {
        for src in [&req.json, &req.form, &req.query] {
            if let Some(Value::Object(m)) = src
                && let Some(v) = m.get(key)
            {
                return Some(v.clone());
            }
        }
        match req.body.as_deref().map(serde_json::from_str::<Value>) {
            Some(Ok(Value::Object(m))) => m.get(key).cloned(),
            _ => None,
        }
    };
    match called {
        "frappe.client.insert" if matches!(method.as_str(), "POST" | "PUT") => {
            for dt in doc_doctypes(arg("doc"), false) {
                push(&dt, "frappe.client.insert");
            }
        }
        "frappe.client.insert_many" if matches!(method.as_str(), "POST" | "PUT") => {
            for dt in doc_doctypes(arg("docs"), false) {
                push(&dt, "frappe.client.insert_many");
            }
        }
        "frappe.desk.form.save.savedocs" if method == "POST" => {
            for dt in doc_doctypes(arg("doc"), true) {
                push(&dt, "savedocs dokumen baru");
            }
        }
        _ => {}
    }
    out
}

/// DocType dokumen di argumen `doc`/`docs` (objek, larik, atau string JSON). `only_new`: hanya dokumen baru
/// (`__islocal` benar atau tanpa `name`). String yang bukan JSON utuh (templat di posisi angka) dibaca dengan regex.
fn doc_doctypes(v: Option<Value>, only_new: bool) -> Vec<String> {
    let v = match v {
        Some(Value::String(s)) => match serde_json::from_str::<Value>(&s) {
            Ok(parsed) => parsed,
            Err(_) => {
                return DOCTYPE_KEY
                    .as_ref()
                    .map(|re| {
                        re.captures_iter(&s)
                            .filter_map(|c| c.get(1).map(|m| m.as_str().to_owned()))
                            .collect()
                    })
                    .unwrap_or_default();
            }
        },
        Some(v) => v,
        None => return Vec::new(),
    };
    let docs = match v {
        Value::Array(a) => a,
        o => vec![o],
    };
    docs.iter()
        .filter_map(|d| {
            let m = d.as_object()?;
            let dt = m.get("doctype")?.as_str()?;
            let is_new = m.get("__islocal").is_some_and(truthy)
                || m.get("name").is_none_or(|n| n.is_null() || n == "");
            (!only_new || is_new).then(|| dt.to_owned())
        })
        .collect()
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty() && s != "0",
        _ => false,
    }
}

fn fill(s: &str, vars: &BTreeMap<String, String>) -> String {
    let mut out = s.to_owned();
    for (k, v) in vars {
        out = out.replace(&format!("${{{k}}}"), v);
    }
    out
}

/// Dekode `%XX` (UTF-8); urutan yang tidak sah dibiarkan.
pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2]))
        {
            out.push(h * 16 + l);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// Hasil cek daftar tolak.
#[derive(Debug, Default)]
pub struct DenyReport {
    /// Pelanggaran skenario M4+ (menggagalkan `--check`).
    pub problems: Vec<String>,
    /// Skenario sebelum M4 yang menyisip ke DocType ber-counter (catatan; hanya ke oracle dalam pemulihan).
    pub legacy: Vec<String>,
    /// `Loaded::rel` skenario `legacy`: runner menolaknya (`TIDAK-DIJALANKAN`) bila sisi oracle hidup tidak dipulihkan
    /// run itu (review G1 B-5, `Options::counter_refuse`).
    pub legacy_rels: Vec<String>,
}

/// Cek daftar tolak untuk skenario `isolation: shared` (bawaan). Skenario di bawah [`DENY_FROM_MILESTONE`] dicatat
/// di `legacy`, bukan ditolak.
pub fn deny_check(loaded: &[Loaded], deny: &DenyList) -> DenyReport {
    let mut rep = DenyReport::default();
    for l in loaded {
        let sc = &l.scenario;
        if sc.isolation == Some(Isolation::Reset) {
            continue;
        }
        let vars: BTreeMap<String, String> = sc
            .vars
            .iter()
            .filter_map(|(k, v)| {
                v.as_str()
                    .filter(|s| !s.contains("${"))
                    .map(|s| (k.clone(), s.to_owned()))
            })
            .collect();
        let rank = sc
            .milestone
            .as_deref()
            .and_then(milestone_rank)
            .unwrap_or(1);
        let mut hits = Vec::new();
        for step in &sc.steps {
            for ins in direct_inserts(step, &vars) {
                if let Some(why) = deny.entries.get(&ins.doctype) {
                    hits.push(format!(
                        "langkah `{}` menyisipkan {} ({}): {why}",
                        step.name, ins.doctype, ins.form
                    ));
                }
            }
        }
        if hits.is_empty() {
            continue;
        }
        if rank >= DENY_FROM_MILESTONE {
            for h in hits {
                rep.problems.push(format!(
                    "{}: {h}; DocType ber-counter hanya boleh di `isolation: reset` (M4-D21 d, M4-D4 b)",
                    l.path.display()
                ));
            }
        } else {
            rep.legacy
                .push(format!("{} ({} langkah)", l.rel, hits.len()));
            rep.legacy_rels.push(l.rel.clone());
        }
    }
    rep
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use crate::scenario::Scenario;

    fn dt(name: &str, autoname: &str) -> RegistryDoctype {
        RegistryDoctype {
            name: name.into(),
            autoname: autoname.into(),
            ..Default::default()
        }
    }

    /// Review G3 A-5: daftar seed ter-commit sah (tabel seed saja, nama unik), memuat seed insiden S9
    /// (`kt4-report-limited`) dan seed yang dipakai review (`kt4-simple-tag-1`), dan bolak-balik render/parse.
    #[test]
    fn daftar_seed_ter_commit_sah() {
        let list = SeedList::embedded().unwrap();
        assert!(list.len() > 300, "{}", list.len());
        assert!(
            list.tables["tabReport"]
                .iter()
                .any(|n| n == "kt4-report-limited")
        );
        assert!(
            list.tables["tabKT Simple"]
                .iter()
                .any(|n| n == "kt4-simple-tag-1")
        );
        assert!(list.tables.contains_key("tabUser Permission"));
        // K-M5-28 (review G1 G1E-3): seed v5 di luar `tabKT*` ikut dijaga.
        for (table, name) in [
            ("tabComment", "kt5-cmt-markdown"),
            ("tabCommunication", "kt5-comm-1"),
            ("tabDocument Follow", "kt5-follow-1"),
            ("tabToDo", "kt5-todo-1"),
            ("tabVersion", "kt5-version-2"),
            ("tabUser Group", "kt5-group"),
            ("tabSession Default", "kt5-session-default-1"),
        ] {
            assert!(
                list.tables
                    .get(table)
                    .is_some_and(|ns| ns.iter().any(|n| n == name)),
                "{table} {name}"
            );
        }
        assert!(list.tables.contains_key("tabUser Group Member"));
        assert!(list.tables.keys().all(|t| is_seed_table(t)));
        assert_eq!(SeedList::parse(&list.render()).unwrap(), list);
        assert_eq!(
            list.render(),
            SEED_DOCS,
            "berkas tidak kanonis: bangkitkan ulang `seed-docs`"
        );
    }

    #[test]
    fn daftar_seed_menolak_baris_salah() {
        for (text, needle) in [
            ("tabKT Simple kt-1\n", "bukan `tabel<TAB>nama`"),
            ("tabUser\tAdministrator\n", "bukan tabel seed"),
            ("tabKT Simple\t\n", "nama kosong atau ganda"),
            (
                "tabKT Simple\ta\ntabKT Simple\ta\n",
                "nama kosong atau ganda",
            ),
        ] {
            let e = SeedList::parse(text).unwrap_err();
            assert!(e.contains(needle), "{text:?}: {e}");
        }
        let l = SeedList::parse("# k\n\ntabReport\tb\ntabReport\ta\ntabKT X\tz\n").unwrap();
        assert_eq!(l.tables["tabReport"], ["a", "b"]);
        assert_eq!(l.len(), 3);
        assert!(is_seed_table("tabKT Simple") && is_seed_table("tabDocShare"));
        assert!(is_seed_table("tabComment") && is_seed_table("tabUser Group Member"));
        assert!(!is_seed_table("tabUser") && !is_seed_table("tabKTX"));
        assert!(!is_seed_table("tabFile") && !is_seed_table("tabDefaultValue"));
    }

    /// Ringkasan seed yang berubah (jumlah atau crc) adalah pergeseran, seperti counter.
    #[test]
    fn pergeseran_seed_terlihat_di_counter_drift() {
        let mk = |v: &str| Counters {
            entries: [((KIND_SEED.to_owned(), "tabReport".to_owned()), v.to_owned())]
                .into_iter()
                .collect(),
        };
        assert!(counter_drift(&mk("12/12 1"), &mk("12/12 1")).is_empty());
        assert_eq!(
            counter_drift(&mk("12/12 1"), &mk("12/12 2")),
            ["seed `tabReport`: 12/12 1 -> 12/12 2"]
        );
        assert_eq!(
            counter_drift(&mk("12/12 1"), &mk("11/12 1")),
            ["seed `tabReport`: 12/12 1 -> 11/12 1"]
        );
    }

    #[test]
    fn alasan_autoname_seperti_naming_py() {
        for (a, counted) in [
            ("naming_series:", true),
            ("Naming_Series:", true),
            ("format:KTP-{#####}", true),
            ("format:KTF-{YYYY}-{category}-{code}", false),
            ("KTS-.#####", true),
            ("autoincrement", true),
            ("hash", false),
            ("field:title", false),
            ("Prompt", false),
            ("UUID", false),
            ("", false),
            ("field:code_#", false),
        ] {
            assert_eq!(autoname_reason(a).is_some(), counted, "{a}");
        }
    }

    #[test]
    fn registri_palsu_menjadi_daftar_tolak() {
        let mut child = dt("KT Row Seq", "autoincrement");
        child.istable = true;
        let mut single = dt("KT Single Ser", "SNG-.###");
        single.issingle = true;
        let reg = Registry {
            doctypes: vec![
                dt("KT Series", "naming_series:"),
                dt("KT Hash", "hash"),
                dt("KT Rule", "hash"),
                dt("KT Fmt", "format:F-{#}"),
                dt("KT Over", "hash"),
                dt("KT Host", "hash"),
                child,
                single,
            ],
            autoname_setters: vec![("KT Over".into(), "OVR-.####".into())],
            naming_rules: vec![("rule-1".into(), "KT Rule".into(), false)],
            tables: vec![
                ("KT Host".into(), "KT Row Seq".into()),
                ("KT Hash".into(), "KT Other Row".into()),
            ],
        };
        let deny = build_deny(&reg);
        let names: Vec<&str> = deny.entries.keys().map(String::as_str).collect();
        assert_eq!(
            names,
            [
                "Address",
                "KT Fmt",
                "KT Host",
                "KT Over",
                "KT Row Seq",
                "KT Rule",
                "KT Series"
            ]
        );
        assert!(deny.entries["KT Rule"].contains("rule-1"));
        assert!(deny.entries["KT Host"].contains("KT Row Seq"));
        assert!(deny.entries["Address"].contains("address.py"));
        // Render lalu parse kembali sama.
        assert_eq!(DenyList::parse(&deny.render()).unwrap(), deny);
    }

    #[test]
    fn daftar_tercommit_terbaca() {
        let deny = DenyList::embedded().unwrap();
        for dt in [
            "Address",
            "KT Series",
            "KT Submittable",
            "KT AutoInc",
            "KT Rule",
        ] {
            assert!(deny.entries.contains_key(dt), "{dt}");
        }
        for dt in ["KT Simple", "File", "KT UUID", "KT Format"] {
            assert!(!deny.entries.contains_key(dt), "{dt}");
        }
    }

    fn loaded(yaml: &str) -> Loaded {
        // Setiap langkah butuh `expect_same`; tidak relevan untuk daftar tolak.
        let yaml = yaml.replace("\n  - name: ", "\n  - expect_same: [status]\n    name: ");
        let scenario: Scenario = serde_yaml_ng::from_str(&yaml).unwrap();
        Loaded {
            path: PathBuf::from(format!("scenarios/{}.yaml", scenario.name)),
            rel: scenario.name.clone(),
            scenario,
            generated: false,
        }
    }

    fn fake_deny() -> DenyList {
        DenyList::parse("# x\nKT Series\tnaming_series:\nKT Sub\tKTS-.#####\nAddress\tcontroller\n")
            .unwrap()
    }

    #[test]
    fn skenario_palsu_ditolak_atau_lulus() {
        let bad = loaded(
            r#"
name: write/x/bad
milestone: M4
vars: { dt: KT Sub }
steps:
  - name: rest
    request: { method: POST, path: /api/resource/KT%20Series, json: { title: a } }
  - name: v2
    request: { method: POST, path: "/api/v2/document/${dt}", json: { title: a } }
  - name: insert
    request:
      method: POST
      path: /api/method/frappe.client.insert
      form: { doc: '{"doctype": "Address", "address_title": "x", "idx": ${n}}' }
  - name: many
    request:
      method: POST
      path: /api/method/frappe.client.insert_many
      json: { docs: [ { doctype: KT Simple }, { doctype: KT Sub } ] }
  - name: savedocs baru
    request:
      method: POST
      path: /api/method/frappe.desk.form.save.savedocs
      form: { doc: { doctype: KT Series, __islocal: 1, name: new-kt-series-1 }, action: Save }
"#,
        );
        let ok = loaded(
            r#"
name: write/x/ok
milestone: M4
steps:
  - name: savedocs lama
    request:
      method: POST
      path: /api/method/frappe.desk.form.save.savedocs
      form: { doc: { doctype: KT Series, name: KT-SER-2026-00001 }, action: Save }
  - name: update
    request: { method: PUT, path: /api/resource/KT Series/KT-1, json: { title: a } }
  - name: get insert ditolak upstream
    request: { method: GET, path: /api/method/frappe.client.insert, query: { doc: '{"doctype":"KT Series"}' } }
  - name: hash
    request: { method: POST, path: /api/resource/KT Simple, json: { title: a } }
"#,
        );
        let reset = loaded(
            r#"
name: write/x/reset
milestone: M4
isolation: reset
steps:
  - name: rest
    request: { method: POST, path: /api/resource/KT Series, json: { title: a } }
"#,
        );
        let legacy = loaded(
            r#"
name: write/x/legacy
milestone: M3
steps:
  - name: rest
    request: { method: POST, path: /api/resource/KT Series, json: { title: a } }
"#,
        );
        let rep = deny_check(&[bad, ok, reset, legacy], &fake_deny());
        assert_eq!(rep.problems.len(), 5, "{:#?}", rep.problems);
        for (p, want) in rep.problems.iter().zip([
            "`rest` menyisipkan KT Series (POST /api/resource)",
            "`v2` menyisipkan KT Sub (POST /api/v2/document)",
            "`insert` menyisipkan Address (frappe.client.insert)",
            "`many` menyisipkan KT Sub (frappe.client.insert_many)",
            "`savedocs baru` menyisipkan KT Series (savedocs dokumen baru)",
        ]) {
            assert!(p.contains(want), "{p}");
            assert!(p.starts_with("scenarios/write/x/bad.yaml: "), "{p}");
        }
        assert_eq!(rep.legacy, ["write/x/legacy (1 langkah)"]);
    }

    #[test]
    fn snapshot_counter_dan_pergeseran() {
        let mut a = Counters::default();
        a.entries
            .insert((KIND_SERIES.into(), "KT-".into()), "2".into());
        a.entries
            .insert((KIND_SERIES.into(), "".into()), "12".into());
        a.entries
            .insert((KIND_DNR.into(), "kt-rule-naming".into()), "0".into());
        a.entries.insert(
            (KIND_SEQUENCE.into(), "kt_autoinc_id_seq".into()),
            "4".into(),
        );
        a.entries
            .insert((KIND_SERIES.into(), "x\ty\\z".into()), "1".into());
        let text = a.render();
        assert_eq!(Counters::parse(&text).unwrap(), a);
        assert!(counter_drift(&a, &a).is_empty());
        let mut b = a.clone();
        b.entries.insert(
            (KIND_SEQUENCE.into(), "kt_autoinc_id_seq".into()),
            "5".into(),
        );
        b.entries
            .insert((KIND_SERIES.into(), "E2E-1-".into()), "1".into());
        b.entries
            .remove(&(KIND_DNR.into(), "kt-rule-naming".into()));
        assert_eq!(
            counter_drift(&a, &b),
            [
                "Document Naming Rule `kt-rule-naming`: 0 -> (hilang)",
                "sequence `kt_autoinc_id_seq`: 4 -> 5",
                "tabSeries `E2E-1-`: (baru) -> 1",
            ]
        );
        assert!(Counters::parse("a\tb\n").is_err());
    }

    /// Review G1 B-4: jejak tulis yang dilarang M4-D4 (Dashboard Settings, Notification Settings `user_nosettings`,
    /// `last_synced_on` Dashboard Chart; review G3 A-5: jumlah User Permission; M5-D21: jumlah Custom Field, Property
    /// Setter, User, Role, Has Role, Custom DocPerm) ikut snapshot dan terdeteksi sebagai pergeseran.
    #[test]
    fn jejak_baris_terlarang_ikut_pergeseran() {
        let names: Vec<&str> = ROW_PROBES.iter().map(|(n, _)| *n).collect();
        assert_eq!(
            names,
            [
                "Dashboard Settings (jumlah baris)",
                "Notification Settings user_nosettings@example.com (jumlah baris)",
                "Dashboard Chart last_synced_on (maks)",
                "User Permission (jumlah baris)",
                "Custom Field (jumlah baris)",
                "Property Setter (jumlah baris)",
                "User (jumlah baris)",
                "Role (jumlah baris)",
                "Has Role (jumlah baris)",
                "Custom DocPerm (jumlah baris)",
            ]
        );
        assert!(
            INFO_PROBES
                .iter()
                .all(|(_, sql)| sql.starts_with("SELECT ") && !sql.contains(';'))
        );
        assert!(
            ROW_PROBES
                .iter()
                .all(|(_, sql)| sql.starts_with("SELECT ") && !sql.contains(';'))
        );
        let mut a = Counters::default();
        for (n, v) in [
            (names[0], "0"),
            (names[1], "0"),
            (names[2], "2026-12-11 07:00:00.000000"),
        ] {
            a.entries.insert((KIND_ROWS.into(), n.into()), v.into());
        }
        assert_eq!(Counters::parse(&a.render()).unwrap(), a);
        let mut b = a.clone();
        b.entries
            .insert((KIND_ROWS.into(), names[0].into()), "1".into());
        b.entries
            .insert((KIND_ROWS.into(), names[1].into()), "1".into());
        b.entries.insert(
            (KIND_ROWS.into(), names[2].into()),
            "2026-12-12 09:00:00.000000".into(),
        );
        assert_eq!(
            counter_drift(&a, &b),
            [
                "rows `Dashboard Chart last_synced_on (maks)`: 2026-12-11 07:00:00.000000 -> 2026-12-12 09:00:00.000000",
                "rows `Dashboard Settings (jumlah baris)`: 0 -> 1",
                "rows `Notification Settings user_nosettings@example.com (jumlah baris)`: 0 -> 1",
            ]
        );
    }

    #[test]
    fn info_tidak_menggagalkan_dan_kolom_meta_seed() {
        let mut a = Counters::default();
        a.entries
            .insert((KIND_SERIES.into(), "KT-".into()), "2".into());
        a.entries.insert(
            (
                KIND_INFO.into(),
                "Sessions (jumlah) user_limited@example.com".into(),
            ),
            "3".into(),
        );
        a.entries
            .insert((KIND_ROWS.into(), SCHEMA_KT_KEY.into()), "aa".into());
        let mut b = a.clone();
        b.entries.insert(
            (
                KIND_INFO.into(),
                "Sessions (jumlah) user_limited@example.com".into(),
            ),
            "4".into(),
        );
        b.entries.insert(
            (
                KIND_INFO.into(),
                "Notification Settings seen user_perm@example.com".into(),
            ),
            "1".into(),
        );
        assert!(counter_drift(&a, &b).is_empty());
        assert_eq!(
            info_drift(&a, &b),
            [
                "info `Sessions (jumlah) user_limited@example.com`: 3 -> 4",
                "info `Notification Settings seen user_perm@example.com`: (baru) -> 1",
            ]
        );
        b.entries
            .insert((KIND_ROWS.into(), SCHEMA_KT_KEY.into()), "bb".into());
        assert_eq!(
            counter_drift(&a, &b),
            ["rows `skema tabKT* (sidik)`: aa -> bb"]
        );
        assert_eq!(seed_crc_columns(&[]), "`name`, `modified`");
        assert_eq!(
            seed_crc_columns(&[
                "_user_tags".into(),
                "_assign".into(),
                "_liked_by".into(),
                "x".into()
            ]),
            "`name`, `modified`, IFNULL(`_liked_by`, ''), IFNULL(`_user_tags`, ''), IFNULL(`_assign`, '')"
        );
    }

    #[test]
    fn tunggu_kunci_dari_env() {
        assert_eq!(lock_wait_secs(None).unwrap(), DEFAULT_LOCK_WAIT);
        assert_eq!(lock_wait_secs(Some("")).unwrap(), DEFAULT_LOCK_WAIT);
        assert_eq!(lock_wait_secs(Some("0")).unwrap(), 0);
        assert!(lock_wait_secs(Some("-1")).is_err());
        assert!(lock_wait_secs(Some("1s")).is_err());
    }

    #[test]
    fn kunci_bersama_dan_jendela() {
        let dir = std::env::temp_dir().join(format!(
            "karat-guard-lock-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("oracle.lock");
        let mut notes = Vec::new();
        // Dua kunci bersama serentak.
        let a = acquire_shared(&path, Duration::ZERO, false, &mut |m| notes.push(m)).unwrap();
        let b = acquire_shared(&path, Duration::ZERO, false, &mut |m| notes.push(m)).unwrap();
        assert!(a.held() && b.held());
        drop((a, b));
        // Jendela (kunci eksklusif lewat open file description lain) aktif: gagal cepat, lalu tunggu habis.
        let window = OpenOptions::new()
            .append(true)
            .create(true)
            .open(&path)
            .unwrap();
        window.lock().unwrap();
        let e = acquire_shared(&path, Duration::ZERO, false, &mut |m| notes.push(m)).unwrap_err();
        assert!(e.to_string().contains("jendela oracle aktif"), "{e}");
        assert!(e.to_string().contains("ORACLE_LOCK_WAIT=0"), "{e}");
        let e = acquire_shared(&path, Duration::from_millis(300), false, &mut |m| {
            notes.push(m)
        })
        .unwrap_err();
        assert!(matches!(e, GuardError::LockTimeout { .. }), "{e}");
        assert_eq!(notes.len(), 1, "{notes:?}");
        // Di dalam jendela sendiri: tidak mengambil kunci.
        let inside = acquire_shared(&path, Duration::ZERO, true, &mut |m| notes.push(m)).unwrap();
        assert!(!inside.held());
        // Jendela lepas di tengah tunggu: kunci bersama didapat.
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(window);
        });
        let got = acquire_shared(&path, Duration::from_secs(10), false, &mut |m| {
            notes.push(m)
        })
        .unwrap();
        assert!(got.held());
        t.join().unwrap();
        drop(got);
        // M5-D5 k: penanda kotor menolak kunci bersama walau tidak ada penahan; di dalam jendela tetap boleh.
        let dirty = crate::fsrestore::dirty_path_of(&path);
        std::fs::write(
            &dirty,
            "label=G1-uji\ntoken=w1\nsince=2026-12-14T00:00:00Z\n",
        )
        .unwrap();
        let e = acquire_shared(&path, Duration::from_secs(5), false, &mut |m| notes.push(m))
            .unwrap_err();
        assert!(matches!(e, GuardError::Dirty(_)), "{e}");
        assert!(e.to_string().contains("'G1-uji'"), "{e}");
        assert!(e.to_string().contains("oracle_dirty_clear"), "{e}");
        let inside = acquire_shared(&path, Duration::ZERO, true, &mut |m| notes.push(m)).unwrap();
        assert!(!inside.held());
        // Kunci bersama yang ditolak sudah lepas: kunci eksklusif langsung didapat.
        let excl = OpenOptions::new().append(true).open(&path).unwrap();
        assert!(
            excl.try_lock().is_ok(),
            "kunci bersama tertinggal sesudah Dirty"
        );
        drop(excl);
        std::fs::remove_file(&dirty).unwrap();
        assert!(acquire_shared(&path, Duration::ZERO, false, &mut |m| notes.push(m)).is_ok());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn dekode_persen() {
        assert_eq!(
            percent_decode("/api/resource/KT%20Series"),
            "/api/resource/KT Series"
        );
        assert_eq!(percent_decode("a%2"), "a%2");
        assert_eq!(percent_decode("%C3%BC"), "ü");
    }
}
