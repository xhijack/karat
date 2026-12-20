//! Skema skenario YAML: format SPEC.md lampiran C, diperluas (lihat `docs/difftest.md`).

use crate::path::{ExpectPath, Root};
use crate::template;
use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Milestone bila skenario tidak menyebutnya.
pub const DEFAULT_MILESTONE: &str = "M1";

/// Variabel bawaan yang selalu tersedia di template `${...}` (nilainya per sisi). `uniq` (M3-D12, H3): unik per
/// eksekusi skenario; oracle vs Karat sama di kedua sisi (literal), self-check berbeda per sisi dan disamarkan
/// `<UNIQ>`.
pub const BUILTIN_VARS: &[&str] = &["host", "origin", "user", "run_id", "uniq"];

/// Batas atas `settle` per `db_check` (M3-D12: ≤ 5.000 ms setelah hapus).
pub const MAX_SETTLE_MS: u64 = 5_000;

/// Batas atas toleransi angka [`Step::tolerance`] (M5-D18 h): cukup untuk jeda antar-request satu langkah (TTL
/// `Retry-After` turun sedetik per detik), cukup kecil supaya tidak menyamarkan nilai yang benar-benar berbeda
/// (`Retry-After` 3600 vs 60).
pub const MAX_NUM_TOLERANCE: u64 = 60;

/// Method HTTP yang boleh dipakai langkah. `QUERY` dipakai Desk (lifecycle §2.6).
pub const METHODS: &[&str] = &[
    "GET", "POST", "PUT", "PATCH", "DELETE", "QUERY", "OPTIONS", "HEAD",
];

/// Satu file skenario.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    /// Sama dengan path relatif terhadap direktori skenario, tanpa ekstensi.
    pub name: String,
    /// User yang login di kedua sisi sebelum langkah pertama. Kosong berarti Guest.
    #[serde(rename = "as", default)]
    pub as_user: Option<String>,
    /// Milestone yang mewajibkan skenario ini lulus terhadap Karat (default M1).
    #[serde(default)]
    pub milestone: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    /// Header untuk semua langkah; header langkah menimpa.
    #[serde(default)]
    pub headers: IndexMap<String, String>,
    /// Variabel awal. String di dalamnya di-render per sisi dengan variabel bawaan dan variabel sebelumnya
    /// (`t: "e2e-${uniq}-x"`), jadi nilainya bisa berbeda antar sisi pada self-check.
    #[serde(default)]
    pub vars: IndexMap<String, Value>,
    /// Selisih maksimum (detik) antar timestamp yang dinormalisasi (default 300).
    #[serde(default)]
    pub ts_tolerance: Option<u64>,
    /// Isolasi antar skenario (M3-D12, suite.md 2.3): `shared` (default, opsi D: skenario mengisolasi diri lewat
    /// `${uniq}`) atau `reset` (opsi C: tabel yang berubah dipulihkan dari DB pristine sebelum skenario; dibuat tahap
    /// S4). Skema divalidasi di sini; runner belum menjalankan skenario `reset` (dilaporkan, bukan lulus).
    #[serde(default)]
    pub isolation: Option<Isolation>,
    /// Skenario DDL (M5-D5 c, customize.md H-C1/H-C3, docs/m5/plan.md tahap S3): langkahnya mengubah skema tabel
    /// (Custom Field, Property Setter properti kolom, `save_customization`, `reset_to_defaults`, `trim_table`,
    /// `rename_fieldname`). Wajib `isolation: reset`; `--check` menolak langkah DDL di skenario tanpa `ddl: true`
    /// ([`step_risks`]). Runner menambah langkah `dbdiff (skema)` ([`crate::runner::SchemaDiffer`]).
    #[serde(default)]
    pub ddl: bool,
    /// Regex nilai yang wajar berbeda antar sisi **hanya pada self-check** karena kedua sisi memakai counter yang
    /// sama (nomor seri `KTS-\d{5}`). Kecocokan dipetakan ke `<Sn>` per sisi menurut urutan kemunculan; oracle vs Karat
    /// membandingkannya literal (H4, M3-D12).
    #[serde(default)]
    pub volatile: Vec<String>,
    /// dbdiff skenario (M3-D13 butir 1, H6): `auto` atau `{ mode: off, reason|deviation }`. Perilakunya dibuat tahap
    /// S4; tanpa nilai, S4 memakai bawaan per direktori (`write/**`: `auto`).
    #[serde(default)]
    pub db_diff: Option<DbDiff>,
    /// Isolasi dari dbdiff penuh segmen (K-M5-73 b, review G4 G4E-1/G4E-2), OPT-IN eksplisit:
    /// `{ isolate: DEV-n, reason: "…" }`. Di run oracle vs Karat ber-`--full-dbdiff`, untuk skenario bergerbang
    /// [`crate::suite::drive`] mengambil titik dbdiff penuh tepat sebelumnya (residu skenario lain tetap dibandingkan),
    /// lalu sesudahnya membandingkan skema kedua DB dan memulihkan kedua DB ke pristine, sehingga residu isi DB
    /// skenario ini (selisih yang dijelaskan DEV-n) tidak mencapai titik dbdiff penuh berikutnya. Divalidasi
    /// [`validate`]: DEV-n ada dan tidak dicabut di docs/deviations.md, skenario `isolation: reset`, punya langkah
    /// ber-`deviation: DEV-n` atau `db_diff` ber-`deviation: DEV-n`, dan `reason` tidak kosong. Asersi dan dbdiff
    /// skenario itu sendiri tidak berubah.
    #[serde(default)]
    pub full_dbdiff: Option<FullDbdiffSpec>,
    pub steps: Vec<Step>,
}

/// Nilai `full_dbdiff` skenario (lihat [`Scenario::full_dbdiff`]).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FullDbdiffSpec {
    /// Deviasi (`DEV-n`) yang menjelaskan residu isi DB skenario ini.
    pub isolate: String,
    /// Alasan tertulis: selisih apa yang tertinggal dan mengapa tidak bisa dibandingkan sempit.
    pub reason: String,
}

/// Nilai `isolation`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Isolation {
    Shared,
    Reset,
}

/// Nilai `db_diff`: `auto`, atau bentuk panjang `{ mode, reason, deviation }`.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum DbDiff {
    Mode(DbDiffMode),
    Spec(DbDiffSpec),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DbDiffMode {
    Auto,
    Off,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DbDiffSpec {
    pub mode: DbDiffMode,
    /// Alasan mematikan dbdiff (wajib bila `off` tanpa `deviation`).
    #[serde(default)]
    pub reason: Option<String>,
    /// Deviasi yang menjelaskan selisih isi DB (`DEV-n`).
    #[serde(default)]
    pub deviation: Option<String>,
}

impl DbDiff {
    pub fn mode(&self) -> DbDiffMode {
        match self {
            DbDiff::Mode(m) => *m,
            DbDiff::Spec(s) => s.mode,
        }
    }
}

impl Scenario {
    pub fn milestone(&self) -> &str {
        self.milestone.as_deref().unwrap_or(DEFAULT_MILESTONE)
    }

    /// DEV opt-in isolasi dbdiff penuh (`full_dbdiff.isolate`, K-M5-73 b), bila ada.
    pub fn full_dbdiff_isolate(&self) -> Option<&str> {
        self.full_dbdiff.as_ref().map(|f| f.isolate.as_str())
    }

    /// `isolation` efektif (bawaan `shared`).
    pub fn isolation(&self) -> Isolation {
        self.isolation.unwrap_or(Isolation::Shared)
    }

    /// User efektif: `as` atau `Guest`.
    pub fn user(&self) -> &str {
        self.as_user
            .as_deref()
            .filter(|u| !u.is_empty())
            .unwrap_or("Guest")
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub name: String,
    pub request: Request,
    /// Path yang dibandingkan setelah normalisasi, mis. `status`, `headers.set-cookie`,
    /// `body.docs[0].name`, `raw`, `cookies`.
    pub expect_same: Vec<String>,
    /// Path array yang dibandingkan sebagai multiset (urutan upstream tidak deterministik).
    /// Boleh memakai `[*]`.
    #[serde(default)]
    pub unordered: Vec<String>,
    /// Path objek yang urutan key-nya tidak dibandingkan (key dari `set` Python: v2
    /// `fields=["*"]`, `expand`; M2-D11). Boleh memakai `[*]`, mis. `body.data[*]`. Tidak rekursif.
    #[serde(default)]
    pub unordered_keys: Vec<String>,
    /// Toleransi angka per path (M5-D18 h, normalisasi `Retry-After` bertoleransi): `{ headers.retry-after: 5 }`.
    /// Daun angka di path itu (string berisi angka desimal biasa, atau angka JSON; array dibandingkan per elemen)
    /// dianggap sama bila jenisnya sama dan selisihnya `<=` toleransi, mis. TTL kunci `rl:*` 3600 vs 3599
    /// (`frappe/rate_limiter.py: rate_limit` menulis `Retry-After` = `max(ttl, 1)` saat request ke-n+1); 3600 vs 60 tetap
    /// berbeda. Path wajib berada di bawah salah satu `expect_same`; toleransi 1..=[`MAX_NUM_TOLERANCE`]; `raw` tidak
    /// ikut (bandingkan header, bukan teks body). Self-check juga memakainya.
    #[serde(default)]
    pub tolerance: IndexMap<String, u64>,
    /// Nilai yang disimpan per sisi untuk langkah berikutnya (`${nama}`).
    #[serde(default)]
    pub capture: IndexMap<String, Capture>,
    /// Tabel yang di-dump dari kedua database lalu dibandingkan.
    #[serde(default)]
    pub db_check: Vec<DbCheck>,
    /// Rujukan ke docs/deviations.md bila perbedaan disengaja. Memaafkan seluruh selisih langkah (kecuali
    /// `error_shape`), jadi untuk ketidakdeterministikan oracle di satu key pakai `ignore`.
    #[serde(default)]
    pub deviation: Option<String>,
    /// Key body yang dibuang dari kedua sisi (juga `raw`, juga pada self-check) sebelum perbandingan; sisa
    /// langkah tetap ketat. Setiap entri merujuk deviasi yang barisnya menyebut path itu (`crate::ignore`).
    #[serde(default)]
    pub ignore: Vec<Ignore>,
    /// Nilai yang urutannya berasal dari `os.listdir` (urutan direktori filesystem, bukan perilaku Frappe; K12):
    /// urutannya dikanonikkan di kedua sisi (juga `raw`, juga self-check), isi dan himpunannya tetap dibandingkan
    /// (`crate::listdir`).
    #[serde(default)]
    pub listdir_order: Vec<ListdirOrder>,
    /// Langkah realtime (H4, M4-D1): socket.io polling sisi itu dibuka sebagai `realtime.as`, event `subscribe`
    /// di-emit, lalu `request` langkah ini dikirim sebagai pemicu; event yang diterima dalam `within_ms` menjadi akar
    /// path `realtime`. Klien socket milik S4 (`sio::run_step`); titik panggilnya `runner.rs:run_realtime`.
    #[serde(default)]
    pub realtime: Option<RealtimeStep>,
    /// Pemeriksaan berkas di direktori site kedua sisi setelah langkah (H2, `crate::fsdiff`).
    #[serde(default)]
    pub fs_check: Vec<FsCheck>,
    /// Selisih jumlah elemen kunci Redis cache per sisi sebelum dan sesudah langkah ([`RedisCheck`], G2-fix-c).
    #[serde(default)]
    pub redis_check: Vec<RedisCheck>,
}

/// Satu entri `redis_check` langkah (K-M5-30 G2-fix-c, permintaan handoff-s09 bagian 3): jumlah elemen kunci Redis
/// cache `<db_name>|<key>` sisi itu (awalan `frappe/utils/redis_wrapper.py:RedisWrapper.make_key`, mis. antrean
/// `insert_queue_for_Error Log` dari `frappe/deferred_insert.py:deferred_insert`) dibaca sebelum dan sesudah langkah
/// dengan perintah baca saja (`LLEN` untuk list, `ZCARD` untuk zset), lalu SELISIHNYA dibandingkan (isi absolut tidak,
/// karena antrean bisa sudah berisi dari skenario lain). `${var}` boleh di `key` (tanpa tangkapan langkah ini).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RedisCheck {
    /// Kunci tanpa awalan DB, mis. `insert_queue_for_Error Log`.
    pub key: String,
    /// Jenis kunci (bawaan `list`).
    #[serde(default)]
    pub kind: RedisKind,
    /// `same` (bawaan): selisih kedua sisi sama; bilangan bulat: selisih kedua sisi tepat sebesar itu.
    #[serde(default)]
    pub delta: RedisDelta,
}

/// Jenis kunci `redis_check` dan perintah bacanya.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RedisKind {
    #[default]
    List,
    Zset,
}

impl RedisKind {
    /// Perintah Redis baca saja untuk jumlah elemen.
    pub fn command(self) -> &'static str {
        match self {
            RedisKind::List => "LLEN",
            RedisKind::Zset => "ZCARD",
        }
    }
}

/// Batas mutlak `delta` angka `redis_check`.
pub const MAX_REDIS_DELTA: i64 = 10_000;

/// Harapan selisih `redis_check`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(try_from = "RawRedisDelta")]
pub enum RedisDelta {
    /// Selisih sisi A = selisih sisi B.
    #[default]
    Same,
    /// Selisih kedua sisi tepat `n`.
    Exact(i64),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawRedisDelta {
    Num(i64),
    Text(String),
}

impl TryFrom<RawRedisDelta> for RedisDelta {
    type Error = String;
    fn try_from(v: RawRedisDelta) -> Result<Self, String> {
        match v {
            RawRedisDelta::Num(n) => Ok(RedisDelta::Exact(n)),
            RawRedisDelta::Text(t) if t == "same" => Ok(RedisDelta::Same),
            RawRedisDelta::Text(t) => Err(format!("delta `{t}`: `same` atau bilangan bulat")),
        }
    }
}

/// Langkah `realtime: { as, subscribe, expect_events, within_ms }` (H4, M4-D1, docs/m4/acceptance.md 7.1). Semua
/// string di-render per sisi dengan variabel skenario sebelum diteruskan ke `sio::run_step`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RealtimeStep {
    /// User socket (login runner dengan jar terpisah dari user skenario, logout sesudah langkah). Kosong: user
    /// skenario; `Guest`: tanpa sesi.
    #[serde(rename = "as", default)]
    pub as_user: Option<String>,
    /// Event yang di-emit berurutan setelah CONNECT: nama event lalu argumennya, mis.
    /// `[["doctype_subscribe", "KT Simple"]]`.
    #[serde(default)]
    pub subscribe: Vec<Vec<Value>>,
    /// Nama event yang dikumpulkan setelah pemicu (event lain diabaikan), mis. `[list_update]`.
    #[serde(default)]
    pub expect_events: Vec<String>,
    /// Hanya event yang teks JSON argumennya memuat semua string ini (nama tangkapan `${docname}`, M4-D14).
    #[serde(rename = "match", default)]
    pub matches: Vec<String>,
    /// Lama mengumpulkan event setelah respons pemicu (ms, 1..=[`MAX_REALTIME_MS`]; bawaan
    /// [`DEFAULT_REALTIME_MS`]).
    #[serde(default)]
    pub within_ms: Option<u64>,
    /// Nama event yang wajib tiba (lolos saringan `expect_events`/`match`) di **setiap** sisi dalam `within_ms`;
    /// bila tidak, langkah FAIL di sisi itu, apa pun hasil perbandingan antarsisi (review G1 B-1: `[]` vs `[]`
    /// karena subscribe gagal atau `match` salah tidak boleh lulus). Harus himpunan bagian `expect_events` bila
    /// daftar itu diisi.
    #[serde(default)]
    pub require: Vec<String>,
    /// Langkah negatif: tidak boleh ada event yang lolos saringan di sisi mana pun selama `within_ms` penuh (review G1
    /// B-1). Tidak boleh digabung dengan `require`.
    #[serde(default)]
    pub expect_none: bool,
    /// Bagian negatif langkah positif (K-G3-7, permintaan R2 handoff-s15.md): nama event yang **tidak boleh** tiba
    /// (lolos saringan `expect_events`/`match`) di sisi mana pun selama `within_ms` penuh. Wajib bersama `require`
    /// (bagian positif), himpunan bagian `expect_events` bila daftar itu diisi, tidak beririsan dengan `require`, dan
    /// `within_ms` ≥ [`crate::sio::DEFAULT_QUIET_MS`] seperti `expect_none`. Langkah ber-`forbid` tidak berhenti dini
    /// (`sio::observe`), jadi event terlarang yang datang terlambat di dalam jendela tetap terdeteksi. Larangan diperiksa
    /// sejak ack CONNECT (sebelum emit subscribe pertama), bukan hanya sesudah pemicu (review G4 C-1): event seperti
    /// `doc_viewers` lahir dari `doc_open`/`doc_close` di fase subscribe (`realtime/handlers.js:
    /// notify_subscribed_doc_users`). `require` dan perbandingan antarsisi tetap atas event sesudah pemicu.
    #[serde(default)]
    pub forbid: Vec<String>,
}

/// Bawaan `realtime.within_ms`.
pub const DEFAULT_REALTIME_MS: u64 = 2_000;
/// Batas atas `realtime.within_ms`.
pub const MAX_REALTIME_MS: u64 = 15_000;

impl RealtimeStep {
    /// `within_ms` efektif.
    pub fn within(&self) -> std::time::Duration {
        std::time::Duration::from_millis(self.within_ms.unwrap_or(DEFAULT_REALTIME_MS))
    }
}

/// Satu entri `fs_check: [{ path, sha256?, absent? }]` (H2): berkas relatif terhadap direktori site
/// (`private/files/${f}`). Kedua sisi harus sama (ada/tidak ada, sha256); `sha256` juga mewajibkan isi tertentu,
/// `absent: true` mewajibkan berkas tidak ada di kedua sisi.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FsCheck {
    pub path: String,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub absent: bool,
}

/// Body `multipart/form-data` (H1): bagian `files` lalu `fields` seperti Desk (`FileUploader.vue:upload_file`;
/// `fields_first: true` membalik), nilai field string apa adanya dan lainnya JSON, boundary deterministik
/// (`crate::multipart`).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Multipart {
    #[serde(default)]
    pub fields: IndexMap<String, Value>,
    #[serde(default)]
    pub files: Vec<MultipartFile>,
    #[serde(default)]
    pub fields_first: bool,
}

/// Satu bagian berkas multipart. `content` di-render template (`${uniq}`); `content_hex` untuk isi biner (PNG).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MultipartFile {
    pub field: String,
    pub filename: String,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub content_hex: Option<String>,
    #[serde(default)]
    pub content_type: Option<String>,
}

/// Satu entri `listdir_order`: `{ path: "body.docs[0].__templates", form: keys, source: "desk/form/meta.py:…" }`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListdirOrder {
    /// Path berakar `body` (`[*]` boleh).
    pub path: String,
    /// `keys` (objek) atau `js_templates` (string `script` page).
    pub form: crate::listdir::Form,
    /// Fungsi upstream yang memakai `os.listdir` untuk nilai ini (`path:fungsi`).
    pub source: String,
}

/// Satu entri `ignore`: `{ path: body.data.links[*].added, deviation: DEV-22 }`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ignore {
    /// Path berakar `body` yang berakhir di key objek; `[*]` boleh.
    pub path: String,
    /// Baris docs/deviations.md yang menjelaskan ketidakdeterministikan oracle dan menyebut `` `path` ``.
    pub deviation: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub method: String,
    pub path: String,
    #[serde(default)]
    pub headers: IndexMap<String, String>,
    /// Query string, di-encode seperti `encodeURIComponent` (spasi `%20`).
    #[serde(default)]
    pub query: Option<Value>,
    /// Body JSON (`Content-Type: application/json`).
    #[serde(default)]
    pub json: Option<Value>,
    /// Body form seperti `URLSearchParams` (spasi `+`). Nilai objek/array di-`JSON.stringify`.
    #[serde(default)]
    pub form: Option<Value>,
    /// Body mentah; `Content-Type` diberikan lewat `headers`.
    #[serde(default)]
    pub body: Option<String>,
    /// Body `multipart/form-data` (H1).
    #[serde(default)]
    pub multipart: Option<Multipart>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Capture {
    Path(String),
    Spec(CaptureSpec),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaptureSpec {
    pub path: String,
    /// Regex atas nilai (string). Grup 1 bila ada, selain itu seluruh kecocokan.
    #[serde(default)]
    pub regex: Option<String>,
    /// Nilai rahasia: setiap kemunculannya di respons diganti `<NAMA>`.
    #[serde(default)]
    pub secret: Option<String>,
}

impl Capture {
    pub fn path(&self) -> &str {
        match self {
            Capture::Path(p) => p,
            Capture::Spec(s) => &s.path,
        }
    }
    pub fn regex(&self) -> Option<&str> {
        match self {
            Capture::Path(_) => None,
            Capture::Spec(s) => s.regex.as_deref(),
        }
    }
    pub fn secret(&self) -> Option<&str> {
        match self {
            Capture::Path(_) => None,
            Capture::Spec(s) => s.secret.as_deref(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum DbCheck {
    Table(String),
    Spec(DbCheckSpec),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DbCheckSpec {
    pub table: String,
    /// Klausa `WHERE` (SQL apa adanya, boleh memakai `${var}` per sisi).
    #[serde(default, rename = "where")]
    pub where_clause: Option<String>,
    /// Hanya kolom ini (mis. kolom yang memang ditulis langkah ini, tanpa `last_ip`/`last_active` yang
    /// berbeda antar deployment). Kosong = semua kolom.
    #[serde(default)]
    pub columns: Option<Vec<String>>,
    /// Batas waktu (ms, 1..=[`MAX_SETTLE_MS`]) untuk tulisan asinkron oracle (job `delete_dynamic_links` di worker RQ
    /// setelah commit, gaps V12): runner menunggu antrean job oracle idle, lalu mengulang dump sampai kedua sisi sama
    /// atau waktu habis (H5).
    #[serde(default)]
    pub settle: Option<u64>,
    /// Kolom berisi token Fernet (`__Auth.password`) yang didekripsi dengan `encryption_key` site sebelum dibandingkan
    /// (H7, M3-D17): token acak per sisi, plaintext-nya yang dibandingkan.
    #[serde(default)]
    pub decrypt: Vec<String>,
}

impl DbCheck {
    pub fn table(&self) -> &str {
        match self {
            DbCheck::Table(t) => t,
            DbCheck::Spec(s) => &s.table,
        }
    }
    pub fn settle(&self) -> Option<u64> {
        match self {
            DbCheck::Table(_) => None,
            DbCheck::Spec(s) => s.settle,
        }
    }
    pub fn decrypt(&self) -> &[String] {
        match self {
            DbCheck::Table(_) => &[],
            DbCheck::Spec(s) => &s.decrypt,
        }
    }
    pub fn where_clause(&self) -> Option<&str> {
        match self {
            DbCheck::Table(_) => None,
            DbCheck::Spec(s) => s.where_clause.as_deref(),
        }
    }
    pub fn columns(&self) -> Option<&[String]> {
        match self {
            DbCheck::Table(_) => None,
            DbCheck::Spec(s) => s.columns.as_deref(),
        }
    }
}

/// Awal file skenario hasil generator (`karat-difftest gen`, docs/m2/infra.md 7.4).
pub const GENERATED_MARK: &str = "# DIHASILKAN";

/// Skenario beserta lokasinya.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub path: PathBuf,
    /// Path relatif terhadap root tanpa ekstensi, pemisah `/`.
    pub rel: String,
    pub scenario: Scenario,
    /// File diawali [`GENERATED_MARK`] (dibangkitkan, bukan tulisan tangan; plan M2 U5).
    pub generated: bool,
}

/// Kegagalan memuat skenario.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("gagal menelusuri direktori skenario: {0}")]
    Walk(#[from] walkdir::Error),
    #[error("gagal membaca {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("skenario tidak valid {path}: {source}")]
    Yaml {
        path: PathBuf,
        source: serde_yaml_ng::Error,
    },
}

/// Subdirektori `root` berisi spesifikasi property test (`property/filters.yaml`, M2-D15), bukan skenario.
pub const PROPERTY_DIR: &str = "property";

/// Muat semua `*.yaml`/`*.yml` di bawah `root` (kecuali [`PROPERTY_DIR`]), terurut menurut path.
pub fn load_all(root: &Path) -> Result<Vec<Loaded>, LoadError> {
    let mut files: Vec<PathBuf> = walkdir::WalkDir::new(root)
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(|e| e.into_path())
        .filter(|p| matches!(p.extension().and_then(|e| e.to_str()), Some("yaml" | "yml")))
        .filter(|p| {
            !p.strip_prefix(root)
                .is_ok_and(|r| r.starts_with(PROPERTY_DIR))
        })
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let text = std::fs::read_to_string(&path).map_err(|source| LoadError::Io {
                path: path.clone(),
                source,
            })?;
            let scenario: Scenario =
                serde_yaml_ng::from_str(&text).map_err(|source| LoadError::Yaml {
                    path: path.clone(),
                    source,
                })?;
            let rel = rel_name(root, &path);
            Ok(Loaded {
                path,
                rel,
                scenario,
                generated: text.starts_with(GENERATED_MARK),
            })
        })
        .collect()
}

fn rel_name(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path).with_extension("");
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// Password bawaan user uji (CLAUDE.md). `ADMIN_PASSWORD` dan `DIFFTEST_USER_PASSWORD`
/// menimpa.
pub fn default_password(user: &str) -> Option<String> {
    match user {
        "Administrator" => {
            Some(std::env::var("ADMIN_PASSWORD").unwrap_or_else(|_| "admin".to_owned()))
        }
        "user_limited@example.com" | "user_perm@example.com" | "user_website@example.com" => Some(
            std::env::var("DIFFTEST_USER_PASSWORD").unwrap_or_else(|_| "Karat#Test1".to_owned()),
        ),
        _ => None,
    }
}

/// Konteks validasi `--check`.
#[derive(Debug, Default)]
pub struct ValidateCtx {
    /// Isi `docs/deviations.md`; `None` berarti rujukan `deviation` tidak bisa dicek.
    pub deviations_doc: Option<String>,
}

/// Periksa semua skenario; kembalikan daftar masalah (kosong berarti valid).
pub fn validate(all: &[Loaded], ctx: &ValidateCtx) -> Vec<String> {
    let mut errors = Vec::new();
    for l in all {
        for e in validate_one(l, ctx) {
            errors.push(format!("{}: {e}", l.path.display()));
        }
    }
    errors
}

fn validate_one(l: &Loaded, ctx: &ValidateCtx) -> Vec<String> {
    let sc = &l.scenario;
    let mut errs = Vec::new();
    if sc.name != l.rel {
        errs.push(format!(
            "name `{}` harus sama dengan path relatif `{}`",
            sc.name, l.rel
        ));
    }
    if !is_milestone(sc.milestone()) {
        errs.push(format!(
            "milestone `{}` tidak valid (format M<n>)",
            sc.milestone()
        ));
    }
    if sc.user() != "Guest" && default_password(sc.user()).is_none() {
        errs.push(format!(
            "user `{}` tidak dikenal (password tidak diketahui)",
            sc.user()
        ));
    }
    if sc.ts_tolerance == Some(0) {
        errs.push("ts_tolerance harus > 0".to_owned());
    }
    if sc.steps.is_empty() {
        errs.push("skenario tanpa langkah".to_owned());
    }
    let mut defined: HashSet<String> = BUILTIN_VARS.iter().map(|s| (*s).to_owned()).collect();
    // `vars` di-render berurutan per sisi: boleh merujuk variabel bawaan dan variabel sebelumnya.
    for (name, value) in &sc.vars {
        if BUILTIN_VARS.contains(&name.as_str()) {
            errs.push(format!(
                "vars.{name}: nama variabel bawaan ({})",
                BUILTIN_VARS.join(", ")
            ));
        }
        let mut names = Vec::new();
        template::vars_in_value(value, &mut names);
        for n in names {
            if !defined.contains(&n) {
                errs.push(format!(
                    "vars.{name}: variabel `${{{n}}}` belum didefinisikan"
                ));
            }
        }
        defined.insert(name.clone());
    }
    validate_m3_schema(l, ctx, &mut errs);
    validate_full_dbdiff(l, ctx, &mut errs);
    validate_risks(l, &mut errs);
    for (name, value) in &sc.headers {
        check_vars(&format!("headers.{name}"), value, &defined, &mut errs);
    }
    let mut step_names = HashSet::new();
    for (i, st) in sc.steps.iter().enumerate() {
        let at = format!("langkah {} `{}`", i + 1, st.name);
        if !step_names.insert(st.name.as_str()) {
            errs.push(format!("{at}: nama langkah ganda"));
        }
        validate_request(&at, &st.request, &defined, &mut errs);
        if st.expect_same.is_empty() {
            errs.push(format!("{at}: expect_same kosong"));
        }
        validate_paths(&at, st, &mut errs);
        for (name, cap) in &st.capture {
            match ExpectPath::parse(cap.path()) {
                Err(e) => errs.push(format!("{at}: capture `{name}`: {e}")),
                Ok(p) if p.has_wildcard() => errs.push(format!(
                    "{at}: capture `{name}`: `[*]` hanya untuk unordered/unordered_keys"
                )),
                Ok(p) if is_head(st) && p.root.is_body() => errs.push(format!(
                    "{at}: capture `{name}`: langkah HEAD tidak punya body"
                )),
                Ok(_) => {}
            }
            if let Some(re) = cap.regex()
                && let Err(e) = regex::Regex::new(re)
            {
                errs.push(format!("{at}: capture `{name}`: regex: {e}"));
            }
            if let Some(s) = cap.secret()
                && (s.is_empty() || !s.bytes().all(|b| b.is_ascii_uppercase() || b == b'_'))
            {
                errs.push(format!(
                    "{at}: capture `{name}`: secret harus huruf besar, mis. CSRF"
                ));
            }
        }
        validate_realtime(&at, st, &defined, &mut errs);
        // `redis_check` dibaca sebelum request, jadi tidak boleh memakai tangkapan langkah ini.
        validate_redis_check(&at, st, &defined, &mut errs);
        // `capture` diambil sebelum `db_check` dan `fs_check` (runner), jadi keduanya boleh memakai tangkapannya.
        defined.extend(st.capture.keys().cloned());
        validate_fs_check(&at, st, &defined, &mut errs);
        for db in &st.db_check {
            if !is_table_name(db.table()) {
                errs.push(format!(
                    "{at}: db_check: nama tabel `{}` tidak valid",
                    db.table()
                ));
            }
            if let Some(w) = db.where_clause() {
                check_vars(&format!("{at}: db_check where"), w, &defined, &mut errs);
            }
            validate_db_check_m3(&at, db, &mut errs);
        }
        validate_deviation(&at, st, ctx, &mut errs);
        validate_ignore(&at, st, ctx, &mut errs);
        validate_listdir(&at, st, &mut errs);
    }
    errs
}

/// Awalan direktori skenario tulis M3 (M3-D12).
const WRITE_DIR: &str = "write/";
/// Skenario hapus: setiap `db_check` wajib `settle` (job `delete_dynamic_links` oracle asinkron, gaps V12).
const DELETE_DIR: &str = "write/delete/";

/// Skema skenario M3 (S3): `volatile`, `db_diff`, aturan data tulis `write/**` (M3-D12, H14), dan `settle` wajib di
/// `write/delete/**`.
fn validate_m3_schema(l: &Loaded, ctx: &ValidateCtx, errs: &mut Vec<String>) {
    let sc = &l.scenario;
    let mut seen = HashSet::new();
    for re in &sc.volatile {
        if !seen.insert(re.as_str()) {
            errs.push(format!("volatile `{re}` ganda"));
        }
        match regex::Regex::new(re) {
            Err(e) => errs.push(format!("volatile `{re}`: regex: {e}")),
            Ok(r) if r.is_match("") => {
                errs.push(format!("volatile `{re}`: regex cocok dengan string kosong"))
            }
            Ok(_) => {}
        }
    }
    match &sc.db_diff {
        None | Some(DbDiff::Mode(DbDiffMode::Auto)) => {}
        Some(DbDiff::Mode(DbDiffMode::Off)) => errs.push(
            "db_diff `off` wajib bentuk { mode: off, reason: \"…\" } atau { mode: off, deviation: DEV-n }"
                .to_owned(),
        ),
        Some(DbDiff::Spec(s)) => {
            let reason = s.reason.as_deref().map(str::trim).filter(|r| !r.is_empty());
            match s.mode {
                DbDiffMode::Auto if s.reason.is_some() || s.deviation.is_some() => errs.push(
                    "db_diff: reason/deviation hanya untuk mode off".to_owned(),
                ),
                DbDiffMode::Off if reason.is_none() && s.deviation.is_none() => errs.push(
                    "db_diff off wajib reason (tidak kosong) atau deviation".to_owned(),
                ),
                _ => {}
            }
            if let Some(dev) = &s.deviation {
                check_dev_ref("db_diff", dev, ctx, errs);
            }
        }
    }
    if l.rel.starts_with(WRITE_DIR) {
        let mut bad = Vec::new();
        for (name, v) in &sc.vars {
            e2e_without_uniq(&format!("vars.{name}"), v, &mut bad);
        }
        for (i, st) in sc.steps.iter().enumerate() {
            let at = format!("langkah {} `{}`", i + 1, st.name);
            let r = &st.request;
            e2e_without_uniq(
                &format!("{at}: path"),
                &Value::String(r.path.clone()),
                &mut bad,
            );
            for (label, v) in [("query", &r.query), ("json", &r.json), ("form", &r.form)] {
                if let Some(v) = v {
                    e2e_without_uniq(&format!("{at}: {label}"), v, &mut bad);
                }
            }
            if let Some(b) = &r.body {
                e2e_without_uniq(&format!("{at}: body"), &Value::String(b.clone()), &mut bad);
            }
            if let Some(m) = &r.multipart {
                for (name, v) in &m.fields {
                    e2e_without_uniq(&format!("{at}: multipart.fields.{name}"), v, &mut bad);
                }
                for (fi, f) in m.files.iter().enumerate() {
                    let texts = [Some(&f.filename), f.content.as_ref()];
                    for t in texts.into_iter().flatten() {
                        e2e_without_uniq(
                            &format!("{at}: multipart.files[{fi}]"),
                            &Value::String(t.clone()),
                            &mut bad,
                        );
                    }
                }
            }
        }
        for (at, s) in bad {
            errs.push(format!(
                "{at}: `{s}`: data e2e di write/** wajib memuat `${{uniq}}` (M3-D12, docs/difftest.md \"Data tulis\")"
            ));
        }
    }
    if l.rel.starts_with(DELETE_DIR) {
        for (i, st) in sc.steps.iter().enumerate() {
            for db in st.db_check.iter().filter(|d| d.settle().is_none()) {
                errs.push(format!(
                    "langkah {} `{}`: db_check {}: write/delete/** wajib `settle` (job oracle asinkron)",
                    i + 1,
                    st.name,
                    db.table()
                ));
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Langkah berisiko (M5-D5 c, customize.md H-C3, docs/m5/plan.md tahap S3)
// ---------------------------------------------------------------------------------------------------------------

/// Milestone pertama yang tunduk ke aturan langkah berisiko di skenario `shared` (M5-D5 c). Skenario sebelumnya
/// dicatat sebagai warisan oleh [`risk_legacy`] (pola `guard::DENY_FROM_MILESTONE`), bukan ditolak.
pub const RISK_FROM_MILESTONE: u32 = 5;

/// Satu langkah berisiko: `ddl` = mengubah skema tabel (wajib `ddl: true`), selain itu hanya boleh di
/// `isolation: reset` atau jendela gerbang (M5-D5 c).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Risk {
    pub ddl: bool,
    pub what: String,
}

/// DocType yang tulisannya hanya boleh di skenario `reset` (M5-D5 b/c): user dan izin, kustomisasi, scheduler,
/// Settings, dan Tag (`autoname` Prompt; Tag seed `kt*` boleh dipakai lewat `add_tag`).
const RESET_ONLY_DOCTYPES: &[&str] = &[
    "User",
    "Role",
    "Has Role",
    "User Permission",
    "Custom DocPerm",
    "DocPerm",
    "Scheduled Job Type",
    "System Settings",
    "Website Settings",
    "Tag",
    "Customize Form",
    "Session Default Settings",
];

/// DocType yang tulisannya selalu DDL: `custom_field.py: CustomField.on_update` (`frappe.db.updatedb`),
/// `doctype.py: DocType.on_update` (`sync_doctype`/`updatedb`).
const DDL_DOCTYPES: &[&str] = &["Custom Field", "DocType"];

/// Properti Property Setter yang mengubah kolom (`database/schema.py: DbColumn.build_for_alter_table`:
/// tipe, panjang, presisi, default, unique, index, `not_nullable`). Property Setter tanpa properti yang terbaca
/// (hapus, `set_value` kolom lain) dianggap DDL.
const DDL_PROPERTIES: &[&str] = &[
    "fieldtype",
    "length",
    "precision",
    "default",
    "unique",
    "search_index",
    "not_nullable",
];

/// Method dokumen Customize Form yang menjalankan DDL (`customize_form.py: CustomizeForm.save_customization`,
/// `reset_to_defaults`, `trim_table`).
const DDL_DOC_METHODS: &[&str] = &["save_customization", "reset_to_defaults", "trim_table"];

/// Method whitelist (path `/api/method/<dotted>`) DDL: `custom_field.py: rename_fieldname`.
const DDL_METHODS: &[&str] = &["frappe.custom.doctype.custom_field.custom_field.rename_fieldname"];

/// Method whitelist yang hanya boleh di `reset` (M5-D5 c), dengan path upstream-nya.
const RESET_ONLY_METHODS: &[&str] = &[
    // `core/page/permission_manager/permission_manager.py: add/update/remove/reset` (baca tetap boleh).
    "frappe.core.page.permission_manager.permission_manager.add",
    "frappe.core.page.permission_manager.permission_manager.update",
    "frappe.core.page.permission_manager.permission_manager.remove",
    "frappe.core.page.permission_manager.permission_manager.reset",
    // `utils/scheduler.py: activate_scheduler`; `scheduled_job_type.py: execute_event/skip_next_execution`.
    "frappe.utils.scheduler.activate_scheduler",
    "frappe.core.doctype.scheduled_job_type.scheduled_job_type.execute_event",
    "frappe.core.doctype.scheduled_job_type.scheduled_job_type.skip_next_execution",
    // `error_log.py: clear_error_logs` (TRUNCATE).
    "frappe.core.doctype.error_log.error_log.clear_error_logs",
    // `notification_log.py: mark_all_as_read/mark_as_read`; `notification_settings.py: set_seen_value`.
    "frappe.desk.doctype.notification_log.notification_log.mark_all_as_read",
    "frappe.desk.doctype.notification_log.notification_log.mark_as_read",
    "frappe.desk.doctype.notification_settings.notification_settings.set_seen_value",
    // `user.py: clear_session/switch_theme/update_password/change_password/reset_password/bulk_*_roles`.
    "frappe.core.doctype.user.user.clear_session",
    "frappe.core.doctype.user.user.switch_theme",
    "frappe.core.doctype.user.user.update_password",
    "frappe.core.doctype.user.user.change_password",
    "frappe.core.doctype.user.user.reset_password",
    "frappe.core.doctype.user.user.bulk_add_roles",
    "frappe.core.doctype.user.user.bulk_remove_roles",
    // `session_default_settings.py: set_session_default_values/clear_session_defaults`.
    "frappe.core.doctype.session_default_settings.session_default_settings.set_session_default_values",
];

/// Method ber-`@frappe.whitelist(methods=["POST"])`: request selain POST ditolak 403 sebelum method berjalan
/// (`frappe/handler.py: is_valid_http_method`), jadi hanya POST yang berisiko.
const POST_ONLY_METHODS: &[&str] = &[
    "frappe.core.doctype.user.user.update_password",
    "frappe.core.doctype.user.user.change_password",
    "frappe.core.doctype.user.user.reset_password",
    "frappe.core.doctype.user.user.bulk_add_roles",
    "frappe.core.doctype.user.user.bulk_remove_roles",
    "frappe.custom.doctype.custom_field.custom_field.rename_fieldname",
];

/// Method `tag.py: add_tag/add_tags`: membuat Tag baru bila belum ada (`DocTags.add`, `frappe.get_doc("Tag")`).
const TAG_METHODS: &[&str] = &[
    "frappe.desk.doctype.tag.tag.add_tag",
    "frappe.desk.doctype.tag.tag.add_tags",
];

/// User fixture yang login pertamanya menulis seed (M4-D4 g `user_nosettings`; v5 `user_lockout`, M5-D5 c).
const RESET_ONLY_USERS: &[&str] = &["user_nosettings@example.com", "user_lockout@example.com"];

/// Argumen request bernama `key` dari `json`, `form`, `query`, atau body JSON mentah.
fn request_arg(req: &Request, key: &str) -> Option<Value> {
    for src in [&req.json, &req.form, &req.query] {
        if let Some(Value::Object(m)) = src
            && let Some(v) = m.get(key)
        {
            return Some(v.clone());
        }
    }
    if let Some(m) = &req.multipart
        && let Some(v) = m.fields.get(key)
    {
        return Some(v.clone());
    }
    match req.body.as_deref().map(serde_json::from_str::<Value>) {
        Some(Ok(Value::Object(m))) => m.get(key).cloned(),
        _ => None,
    }
}

/// Dokumen di argumen `doc`/`docs` (objek, larik, atau string JSON). String yang bukan JSON utuh (templat di posisi
/// angka) dibaca dengan regex `"doctype": "…"` dan `"property": "…"`.
fn arg_docs(v: Option<Value>) -> Vec<serde_json::Map<String, Value>> {
    let v = match v {
        Some(Value::String(s)) => match serde_json::from_str::<Value>(&s) {
            Ok(parsed) => parsed,
            Err(_) => {
                let grab = |key: &str| {
                    regex::Regex::new(&format!(r#""{key}"\s*:\s*"([^"\\]+)""#))
                        .ok()
                        .and_then(|re| re.captures(&s))
                        .and_then(|c| c.get(1).map(|m| m.as_str().to_owned()))
                };
                let mut m = serde_json::Map::new();
                for key in ["doctype", "property"] {
                    if let Some(val) = grab(key) {
                        m.insert(key.to_owned(), Value::String(val));
                    }
                }
                return if m.is_empty() { Vec::new() } else { vec![m] };
            }
        },
        Some(v) => v,
        None => return Vec::new(),
    };
    let docs = match v {
        Value::Array(a) => a,
        o => vec![o],
    };
    docs.into_iter()
        .filter_map(|d| match d {
            Value::Object(m) => Some(m),
            _ => None,
        })
        .collect()
}

fn str_of(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) => Some(s.clone()),
        _ => None,
    }
}

/// Tulisan dokumen oleh satu request: `(DocType, properti Property Setter bila terbaca, bentuk)`. Bentuk yang
/// dikenali: `/api/resource/<DT>[/<name>]` dan `/api/v2/document/<DT>[/<name>[/method/<m>]]` selain GET/HEAD,
/// `frappe.client.{insert,insert_many,save,set_value,delete,rename_doc,submit,cancel,bulk_update}`
/// (`frappe/client.py`), `frappe.desk.form.save.{savedocs,cancel}`, `frappe.desk.reportview.delete_items`, dan
/// `run_doc_method` (`frappe/handler.py: run_doc_method`, `dt` atau `docs`).
fn doc_writes(req: &Request) -> Vec<(String, Option<String>, String)> {
    let method = req.method.to_ascii_uppercase();
    let raw = req.path.split('?').next().unwrap_or("");
    let path = crate::guard::percent_decode(raw);
    let mut out = Vec::new();
    if !matches!(method.as_str(), "GET" | "HEAD" | "OPTIONS") {
        for prefix in ["/api/resource/", "/api/v2/document/"] {
            if let Some(rest) = path.strip_prefix(prefix) {
                let dt = rest.split('/').next().unwrap_or("");
                if !dt.is_empty() {
                    let prop = str_of(request_arg(req, "property").as_ref());
                    out.push((dt.to_owned(), prop, format!("{method} {prefix}{dt}")));
                }
            }
        }
    }
    let Some(called) = ["/api/method/", "/api/v2/method/"]
        .iter()
        .find_map(|p| path.strip_prefix(p))
    else {
        return out;
    };
    let from_docs = |v: Option<Value>, form: &str, out: &mut Vec<_>| {
        for d in arg_docs(v) {
            if let Some(dt) = str_of(d.get("doctype")) {
                out.push((dt, str_of(d.get("property")), form.to_owned()));
            }
        }
    };
    match called {
        "frappe.client.insert" | "frappe.client.save" | "frappe.desk.form.save.savedocs" => {
            from_docs(request_arg(req, "doc"), called, &mut out);
        }
        "frappe.client.insert_many" | "frappe.client.bulk_update" => {
            from_docs(request_arg(req, "docs"), called, &mut out);
        }
        "frappe.client.set_value"
        | "frappe.client.delete"
        | "frappe.client.rename_doc"
        | "frappe.client.submit"
        | "frappe.client.cancel"
        | "frappe.desk.form.save.cancel"
        | "frappe.desk.reportview.delete_items" => {
            if let Some(dt) = str_of(request_arg(req, "doctype").as_ref()) {
                let prop = (dt == "Property Setter" && called == "frappe.client.set_value")
                    .then(|| str_of(request_arg(req, "fieldname").as_ref()))
                    .flatten()
                    .filter(|f| f == "property")
                    .and_then(|_| str_of(request_arg(req, "value").as_ref()));
                out.push((dt, prop, called.to_owned()));
            }
            if called == "frappe.client.submit" || called == "frappe.client.cancel" {
                from_docs(request_arg(req, "doc"), called, &mut out);
            }
        }
        "run_doc_method" => {
            if let Some(dt) = str_of(request_arg(req, "dt").as_ref()) {
                out.push((dt, None, called.to_owned()));
            }
            from_docs(request_arg(req, "docs"), called, &mut out);
        }
        _ => {}
    }
    out
}

/// Method dokumen yang dipanggil request: `run_doc_method` (`method`), `/api/v2/document/<DT>/<n>/method/<m>`, dan
/// v1 `POST /api/resource/<DT>/<n>?run_method=<m>`.
fn doc_method(req: &Request) -> Option<String> {
    let path = crate::guard::percent_decode(req.path.split('?').next().unwrap_or(""));
    if let Some(rest) = path.strip_prefix("/api/v2/document/") {
        let parts: Vec<&str> = rest.split('/').collect();
        if parts.len() == 4 && parts[2] == "method" {
            return Some(parts[3].to_owned());
        }
    }
    let called = ["/api/method/", "/api/v2/method/"]
        .iter()
        .find_map(|p| path.strip_prefix(p));
    match called {
        Some("run_doc_method") => str_of(request_arg(req, "method").as_ref()),
        Some(_) => None,
        None if path.starts_with("/api/resource/") => {
            str_of(request_arg(req, "run_method").as_ref()).or_else(|| {
                req.path.split_once('?').and_then(|(_, q)| {
                    q.split('&')
                        .find_map(|kv| kv.strip_prefix("run_method="))
                        .map(crate::guard::percent_decode)
                })
            })
        }
        None => None,
    }
}

/// Langkah berisiko (M5-D5 c, H-C3): DDL dan tulisan yang hanya boleh di `isolation: reset` atau jendela gerbang.
/// Pemeriksaan statis atas request (path dan argumen); `${var}` tidak diisi, jadi bentuk yang tidak terbaca tidak
/// dilaporkan (penjaga counter dan seed runtime M5-D21 tetap berlaku).
pub fn step_risks(step: &Step) -> Vec<Risk> {
    let req = &step.request;
    let mut out = Vec::new();
    let mut push = |ddl: bool, what: String| {
        let r = Risk { ddl, what };
        if !out.contains(&r) {
            out.push(r);
        }
    };
    for (dt, prop, form) in doc_writes(req) {
        if DDL_DOCTYPES.contains(&dt.as_str()) {
            push(true, format!("{form}: tulis {dt}"));
        } else if dt == "Property Setter" {
            match prop.as_deref() {
                Some(p) if !DDL_PROPERTIES.contains(&p) => {
                    push(false, format!("{form}: Property Setter `{p}`"));
                }
                Some(p) => push(true, format!("{form}: Property Setter `{p}` (kolom)")),
                None => push(
                    true,
                    format!("{form}: Property Setter (properti tidak terbaca)"),
                ),
            }
        } else if RESET_ONLY_DOCTYPES.contains(&dt.as_str()) {
            push(false, format!("{form}: tulis {dt}"));
        }
    }
    if let Some(m) = doc_method(req)
        && DDL_DOC_METHODS.contains(&m.as_str())
    {
        push(true, format!("method dokumen `{m}`"));
    }
    let path = crate::guard::percent_decode(req.path.split('?').next().unwrap_or(""));
    if let Some(called) = ["/api/method/", "/api/v2/method/"]
        .iter()
        .find_map(|p| path.strip_prefix(p))
        && (req.method.eq_ignore_ascii_case("POST") || !POST_ONLY_METHODS.contains(&called))
    {
        if DDL_METHODS.contains(&called) {
            push(true, format!("`{called}`"));
        } else if RESET_ONLY_METHODS.contains(&called) {
            push(false, format!("`{called}`"));
        } else if TAG_METHODS.contains(&called) {
            let tags = match request_arg(req, "tag").or_else(|| request_arg(req, "tags")) {
                Some(Value::Array(a)) => a.iter().filter_map(|v| str_of(Some(v))).collect(),
                Some(Value::String(s)) => match serde_json::from_str::<Vec<String>>(&s) {
                    Ok(list) => list,
                    Err(_) => vec![s],
                },
                _ => vec![String::new()],
            };
            // Tag seed (`kt4-tag-*`, `kt5-*`) boleh di oracle hidup (M5-D2 butir 4); selain itu Tag baru.
            if tags
                .iter()
                .any(|t| !t.starts_with("kt") || t.contains("${"))
            {
                push(false, format!("`{called}`: Tag baru"));
            }
        } else if called == "login" {
            let usr = str_of(request_arg(req, "usr").as_ref()).unwrap_or_default();
            if RESET_ONLY_USERS.contains(&usr.as_str()) {
                push(false, format!("login `{usr}` (login pertama menulis seed)"));
            }
        }
    }
    out
}

/// Method yang menyalakan scheduler oracle: `frappe/utils/scheduler.py: activate_scheduler` -> `enable_scheduler`
/// (`System Settings.enable_scheduler` 1, ter-commit sampai reset skenario berikutnya).
pub const SCHEDULER_ACTIVATE_METHOD: &str = "frappe.utils.scheduler.activate_scheduler";

/// Skenario yang memanggil [`SCHEDULER_ACTIVATE_METHOD`] (runner menunda skenario itu menjauhi tick scheduler oracle,
/// `crate::runner::scheduler_tick_wait`).
pub fn activates_scheduler(sc: &Scenario) -> bool {
    sc.steps.iter().any(|st| {
        let path = crate::guard::percent_decode(st.request.path.split('?').next().unwrap_or(""));
        ["/api/method/", "/api/v2/method/"]
            .iter()
            .any(|p| path.strip_prefix(p) == Some(SCHEDULER_ACTIVATE_METHOD))
    })
}

/// Pelanggaran langkah berisiko satu skenario: `(ddl wajib, pesan)`. `ddl: true` tanpa `reset`, langkah DDL tanpa
/// `ddl: true`, dan langkah berisiko di skenario `shared` (M5-D5 c), termasuk `as` user fixture penulis seed.
fn risk_problems(sc: &Scenario) -> Vec<String> {
    let mut errs = Vec::new();
    let shared = sc.isolation() == Isolation::Shared;
    if sc.ddl && shared {
        errs.push(
            "ddl: true wajib `isolation: reset` (M5-D5 c, H-C3: DDL hanya di skenario reset atau jendela gerbang)"
                .to_owned(),
        );
    }
    if shared && RESET_ONLY_USERS.contains(&sc.user()) {
        errs.push(format!(
            "as `{}` hanya di `isolation: reset` (M4-D4 g, M5-D5 c: login pertama menulis seed)",
            sc.user()
        ));
    }
    for (i, st) in sc.steps.iter().enumerate() {
        let at = format!("langkah {} `{}`", i + 1, st.name);
        for r in step_risks(st) {
            if r.ddl && !sc.ddl {
                errs.push(format!(
                    "{at}: langkah DDL ({}) butuh `ddl: true` dan `isolation: reset` (H-C3)",
                    r.what
                ));
            } else if shared {
                errs.push(format!(
                    "{at}: {} hanya di `isolation: reset` atau jendela gerbang (M5-D5 c)",
                    r.what
                ));
            }
        }
    }
    errs
}

/// Aturan langkah berisiko untuk `--check`. Skenario sebelum [`RISK_FROM_MILESTONE`] tidak ditolak (lihat
/// [`risk_legacy`]); `ddl: true` tetap divalidasi di semua milestone.
fn validate_risks(l: &Loaded, errs: &mut Vec<String>) {
    let sc = &l.scenario;
    let modern = milestone_rank(sc.milestone()).is_some_and(|r| r >= RISK_FROM_MILESTONE);
    if modern || sc.ddl {
        errs.extend(risk_problems(sc));
    }
}

/// Skenario sebelum [`RISK_FROM_MILESTONE`] yang memuat langkah berisiko M5-D5 c (dicetak `--check`, pola
/// `guard::DenyReport::legacy`): `skenario: pesan`.
pub fn risk_legacy(all: &[Loaded]) -> Vec<String> {
    let mut out = Vec::new();
    for l in all {
        let sc = &l.scenario;
        let modern = milestone_rank(sc.milestone()).is_some_and(|r| r >= RISK_FROM_MILESTONE);
        if modern || sc.ddl {
            continue;
        }
        for p in risk_problems(sc) {
            out.push(format!("{}: {p}", sc.name));
        }
    }
    out
}

/// String berisi `e2e-` (tanpa peduli huruf) yang tidak memuat `${uniq}`: nama/judul tetap bertabrakan antar sisi
/// self-check dan antar run di oracle hidup.
fn e2e_without_uniq(at: &str, v: &Value, out: &mut Vec<(String, String)>) {
    match v {
        Value::String(s) if s.to_ascii_lowercase().contains("e2e-") && !s.contains("${uniq}") => {
            out.push((at.to_owned(), s.clone()));
        }
        Value::Array(a) => a.iter().for_each(|x| e2e_without_uniq(at, x, out)),
        Value::Object(o) => o.values().for_each(|x| e2e_without_uniq(at, x, out)),
        _ => {}
    }
}

/// `settle` dan `decrypt` satu `db_check`.
fn validate_db_check_m3(at: &str, db: &DbCheck, errs: &mut Vec<String>) {
    let table = db.table();
    if let Some(ms) = db.settle()
        && !(1..=MAX_SETTLE_MS).contains(&ms)
    {
        errs.push(format!(
            "{at}: db_check {table}: settle {ms} di luar 1..={MAX_SETTLE_MS} ms"
        ));
    }
    let mut seen = HashSet::new();
    for col in db.decrypt() {
        if !seen.insert(col.as_str()) {
            errs.push(format!("{at}: db_check {table}: decrypt `{col}` ganda"));
        }
        if col.is_empty() || !col.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            errs.push(format!(
                "{at}: db_check {table}: decrypt `{col}`: nama kolom tidak valid"
            ));
        }
        if let Some(cols) = db.columns()
            && !cols.iter().any(|c| c == col)
        {
            errs.push(format!(
                "{at}: db_check {table}: decrypt `{col}` tidak ada di columns"
            ));
        }
    }
}

/// `full_dbdiff` (K-M5-73 b, review G4 G4E-2): opt-in isolasi dari dbdiff penuh hanya bila DEV-nya ada di
/// docs/deviations.md (wajib terbaca: isolasi melonggarkan dbdiff penuh, jadi tidak boleh lolos tanpa bukti), skenario
/// `isolation: reset` (residu yang diisolasi hanya milik skenario ini), skenario sendiri menyatakan DEV yang sama di
/// langkah atau `db_diff`, dan alasan tertulis.
fn validate_full_dbdiff(l: &Loaded, ctx: &ValidateCtx, errs: &mut Vec<String>) {
    let sc = &l.scenario;
    let Some(spec) = &sc.full_dbdiff else {
        return;
    };
    let dev = spec.isolate.as_str();
    let at = "full_dbdiff.isolate";
    if ctx.deviations_doc.is_none() && is_dev_id(dev) {
        errs.push(format!(
            "{at}: `{dev}` tidak bisa dicek karena docs/deviations.md tidak terbaca (isolasi dari dbdiff penuh \
             wajib berbukti, K-M5-73 b)"
        ));
    }
    check_dev_ref(at, dev, ctx, errs);
    if spec.reason.trim().is_empty() {
        errs.push("full_dbdiff.reason wajib (tidak kosong)".to_owned());
    }
    if sc.isolation() != Isolation::Reset {
        errs.push(format!(
            "{at}: `{dev}` hanya untuk skenario isolation: reset (residu yang diisolasi harus milik skenario ini)"
        ));
    }
    let in_db_diff =
        matches!(&sc.db_diff, Some(DbDiff::Spec(s)) if s.deviation.as_deref() == Some(dev));
    let in_step = sc
        .steps
        .iter()
        .any(|st| st.deviation.as_deref() == Some(dev));
    if !in_db_diff && !in_step {
        errs.push(format!(
            "{at}: `{dev}` tidak dinyatakan skenario ini (wajib langkah ber-`deviation: {dev}` atau \
             `db_diff: {{ mode: off, deviation: {dev} }}`)"
        ));
    }
}

/// Rujukan `DEV-n` di luar langkah (`db_diff`): format, ada di tabel, tidak dicabut.
fn check_dev_ref(at: &str, dev: &str, ctx: &ValidateCtx, errs: &mut Vec<String>) {
    if !is_dev_id(dev) {
        errs.push(format!(
            "{at}: deviation `{dev}` tidak valid (format DEV-<n>)"
        ));
        return;
    }
    let Some(doc) = &ctx.deviations_doc else {
        return;
    };
    match dev_row(doc, dev) {
        None => errs.push(format!(
            "{at}: deviation `{dev}` tidak ada di docs/deviations.md"
        )),
        Some(row) if is_revoked(row) => errs.push(format!(
            "{at}: deviation `{dev}` sudah dicabut di docs/deviations.md"
        )),
        Some(_) => {}
    }
}

/// Langkah `HEAD`: tanpa body request, dan respons tanpa body (hanya status dan header yang
/// bermakna; runner juga memeriksa body kosong di kedua sisi).
fn is_head(st: &Step) -> bool {
    st.request.method == "HEAD"
}

/// Path `expect_same`, `unordered`, dan `unordered_keys` (lihat docs/difftest.md "Path").
fn validate_paths(at: &str, st: &Step, errs: &mut Vec<String>) {
    let head = is_head(st);
    let lists = [
        ("expect_same", &st.expect_same),
        ("unordered", &st.unordered),
        ("unordered_keys", &st.unordered_keys),
    ];
    for (list, paths) in lists {
        for p in paths {
            let path = match ExpectPath::parse(p) {
                Ok(path) => path,
                Err(e) => {
                    errs.push(format!("{at}: path `{p}`: {e}"));
                    continue;
                }
            };
            if head && path.root.is_body() {
                errs.push(format!(
                    "{at}: {list} `{p}`: langkah HEAD tidak punya body (bandingkan status dan headers)"
                ));
            }
            match list {
                "expect_same" if path.has_wildcard() => errs.push(format!(
                    "{at}: expect_same `{p}`: `[*]` hanya untuk unordered/unordered_keys"
                )),
                "unordered" | "unordered_keys" if path.is_derived() => {
                    errs.push(format!("{at}: {list} `{p}`: `$keys`/`$len` tidak berlaku"))
                }
                "unordered_keys"
                    if !matches!(path.root, Root::Body | Root::Boot | Root::Cookies) =>
                {
                    errs.push(format!(
                        "{at}: unordered_keys `{p}`: hanya untuk objek di body, boot, atau cookies"
                    ));
                }
                _ => {}
            }
        }
    }
    if st.realtime.is_none() {
        let all = st
            .expect_same
            .iter()
            .chain(&st.unordered)
            .chain(&st.unordered_keys);
        for p in all {
            if ExpectPath::parse(p).is_ok_and(|path| path.root == Root::Realtime) {
                errs.push(format!(
                    "{at}: `{p}`: akar `realtime` hanya untuk langkah ber-`realtime`"
                ));
            }
        }
    }
    if !st.unordered_keys.is_empty() && st.expect_same.iter().any(|p| p == "raw") {
        errs.push(format!(
            "{at}: `raw` membandingkan urutan key byte demi byte; tidak bisa digabung dengan unordered_keys"
        ));
    }
    validate_tolerance(at, st, errs);
}

/// `tolerance` (M5-D18 h): path sah tanpa `[*]`/`$keys`/`$len`, bukan `raw`/`shell`/`status`, berada di bawah salah satu
/// `expect_same`, dan toleransi 1..=[`MAX_NUM_TOLERANCE`].
fn validate_tolerance(at: &str, st: &Step, errs: &mut Vec<String>) {
    let expect: Vec<ExpectPath> = st
        .expect_same
        .iter()
        .filter_map(|p| ExpectPath::parse(p).ok())
        .collect();
    for (p, tol) in &st.tolerance {
        let path = match ExpectPath::parse(p) {
            Ok(path) => path,
            Err(e) => {
                errs.push(format!("{at}: tolerance `{p}`: {e}"));
                continue;
            }
        };
        if path.has_wildcard() || path.is_derived() {
            errs.push(format!(
                "{at}: tolerance `{p}`: `[*]`/`$keys`/`$len` tidak berlaku (array di path dibandingkan per elemen)"
            ));
        }
        if matches!(path.root, Root::Raw | Root::Shell | Root::Status) {
            errs.push(format!(
                "{at}: tolerance `{p}`: hanya untuk daun angka di headers, body, cookies, boot, error_shape, atau realtime"
            ));
        }
        if !(1..=MAX_NUM_TOLERANCE).contains(tol) {
            errs.push(format!(
                "{at}: tolerance `{p}`: {tol} di luar 1..={MAX_NUM_TOLERANCE} (toleransi besar menyamarkan nilai berbeda)"
            ));
        }
        if !expect.iter().any(|e| e.covers(&path)) {
            errs.push(format!(
                "{at}: tolerance `{p}`: tidak berada di bawah expect_same mana pun (tambahkan `{p}` ke expect_same)"
            ));
        }
    }
}

/// Rujukan `deviation` (D-5, ADR 0002): baris tabel `| DEV-n |` harus ada dan tidak dicabut.
/// Baris yang menyebut `` `error_shape` `` (deviasi teks error, mis. Tier B ADR 0002) mewajibkan
/// path `error_shape` di `expect_same`; sebaliknya `error_shape` pada langkah ber-`deviation`
/// hanya boleh dengan deviasi seperti itu, karena selisih `error_shape` tidak pernah dimaafkan
/// deviasi (runner).
fn validate_deviation(at: &str, st: &Step, ctx: &ValidateCtx, errs: &mut Vec<String>) {
    let Some(dev) = &st.deviation else { return };
    if !is_dev_id(dev) {
        errs.push(format!(
            "{at}: deviation `{dev}` tidak valid (format DEV-<n>)"
        ));
        return;
    }
    let Some(doc) = &ctx.deviations_doc else {
        return;
    };
    let Some(row) = dev_row(doc, dev) else {
        errs.push(format!(
            "{at}: deviation `{dev}` tidak ada di docs/deviations.md"
        ));
        return;
    };
    if is_revoked(row) {
        errs.push(format!(
            "{at}: deviation `{dev}` sudah dicabut di docs/deviations.md"
        ));
    }
    let needs_shape = row.contains(SHAPE_MARK);
    let has_full_shape = st.expect_same.iter().any(|p| p == "error_shape");
    let has_shape = st
        .expect_same
        .iter()
        .any(|p| ExpectPath::parse(p).is_ok_and(|path| path.root == Root::ErrorShape));
    if needs_shape && !has_full_shape {
        errs.push(format!(
            "{at}: deviation `{dev}` mewajibkan `error_shape` di expect_same (ADR 0002)"
        ));
    }
    if has_shape && !needs_shape {
        let shape_devs = dev_rows(doc)
            .filter(|(_, r)| r.contains(SHAPE_MARK))
            .map(|(id, _)| id)
            .collect::<Vec<_>>()
            .join(", ");
        errs.push(format!(
            "{at}: `error_shape` dengan deviation `{dev}`: baris {dev} tidak menyebut `error_shape` \
             (deviasi teks error ADR 0002: {})",
            if shape_devs.is_empty() {
                "belum ada"
            } else {
                shape_devs.as_str()
            }
        ));
    }
}

/// `listdir_order` (K12): path sah (akar `body`, tanpa `$keys`/`$len`), tidak ganda atau bersarang, `source` berbentuk
/// `path:fungsi` upstream, bukan langkah HEAD.
fn validate_listdir(at: &str, st: &Step, errs: &mut Vec<String>) {
    let mut ok: Vec<ExpectPath> = Vec::new();
    for e in &st.listdir_order {
        let p = &e.path;
        let src = e.source.trim();
        if src.is_empty() || !src.contains(':') || src.contains(char::is_whitespace) {
            errs.push(format!(
                "{at}: listdir_order `{p}`: source wajib `path:fungsi` upstream (mis. desk/form/meta.py:FormMeta.add_html_templates)"
            ));
        }
        match ExpectPath::parse(p) {
            Err(e) => errs.push(format!("{at}: listdir_order `{p}`: {e}")),
            Ok(path) if !crate::listdir::valid_path(&path) => errs.push(format!(
                "{at}: listdir_order `{p}`: harus berakar body (tanpa $keys/$len)"
            )),
            Ok(_) if is_head(st) => errs.push(format!(
                "{at}: listdir_order `{p}`: langkah HEAD tidak punya body"
            )),
            Ok(path) => {
                if let Some(q) = ok.iter().find(|q| {
                    crate::listdir::nested(&q.segs, &path.segs)
                        || crate::listdir::nested(&path.segs, &q.segs)
                }) {
                    errs.push(format!(
                        "{at}: listdir_order `{p}`: ganda atau bersarang dengan `{}`",
                        q.text
                    ));
                } else {
                    ok.push(path);
                }
            }
        }
    }
}

/// `ignore` (temuan review M2 RULE2-0): path sah (akar `body`, berakhir di key, bukan langkah HEAD), dan
/// rujukan deviasi yang ada, tidak dicabut, dan barisnya menyebut path itu persis dalam backtick, sehingga setiap
/// key yang dibuang dari perbandingan punya penjelasan ketidakdeterministikan oracle di docs/deviations.md.
fn validate_ignore(at: &str, st: &Step, ctx: &ValidateCtx, errs: &mut Vec<String>) {
    let mut seen = HashSet::new();
    for ig in &st.ignore {
        let p = &ig.path;
        if !seen.insert(p.as_str()) {
            errs.push(format!("{at}: ignore `{p}` ganda"));
        }
        match ExpectPath::parse(p) {
            Err(e) => errs.push(format!("{at}: ignore `{p}`: {e}")),
            Ok(path) if !crate::ignore::valid_path(&path) => errs.push(format!(
                "{at}: ignore `{p}`: harus berakar body dan berakhir di key objek (tanpa $keys/$len)"
            )),
            Ok(_) if is_head(st) => errs.push(format!(
                "{at}: ignore `{p}`: langkah HEAD tidak punya body"
            )),
            Ok(_) => {}
        }
        let dev = &ig.deviation;
        if !is_dev_id(dev) {
            errs.push(format!(
                "{at}: ignore `{p}`: deviation `{dev}` tidak valid (format DEV-<n>)"
            ));
            continue;
        }
        let Some(doc) = &ctx.deviations_doc else {
            continue;
        };
        match dev_row(doc, dev) {
            None => errs.push(format!(
                "{at}: ignore `{p}`: deviation `{dev}` tidak ada di docs/deviations.md"
            )),
            Some(row) if is_revoked(row) => errs.push(format!(
                "{at}: ignore `{p}`: deviation `{dev}` sudah dicabut di docs/deviations.md"
            )),
            Some(row) if !row.contains(&format!("`{p}`")) => errs.push(format!(
                "{at}: ignore `{p}`: baris {dev} di docs/deviations.md tidak menyebut `{p}`"
            )),
            Some(_) => {}
        }
    }
}

fn validate_request(at: &str, r: &Request, defined: &HashSet<String>, errs: &mut Vec<String>) {
    if !METHODS.contains(&r.method.as_str()) {
        errs.push(format!("{at}: method `{}` tidak dikenal", r.method));
    }
    if !r.path.starts_with('/') {
        errs.push(format!("{at}: path harus diawali `/`"));
    }
    let bodies = [
        r.json.is_some(),
        r.form.is_some(),
        r.body.is_some(),
        r.multipart.is_some(),
    ]
    .iter()
    .filter(|b| **b)
    .count();
    if bodies > 1 {
        errs.push(format!("{at}: pilih satu dari json, form, body, multipart"));
    }
    if let Some(m) = &r.multipart {
        validate_multipart(at, m, defined, errs);
    }
    if r.method == "HEAD" && bodies > 0 {
        errs.push(format!("{at}: langkah HEAD tanpa body request"));
    }
    if let Some(q) = &r.query
        && !q.is_object()
    {
        errs.push(format!("{at}: query harus mapping"));
    }
    if let Some(f) = &r.form
        && !f.is_object()
    {
        errs.push(format!("{at}: form harus mapping"));
    }
    check_vars(&format!("{at}: path"), &r.path, defined, errs);
    for (name, value) in &r.headers {
        check_vars(&format!("{at}: headers.{name}"), value, defined, errs);
    }
    for (label, v) in [("query", &r.query), ("json", &r.json), ("form", &r.form)] {
        if let Some(v) = v {
            let mut names = Vec::new();
            template::vars_in_value(v, &mut names);
            for n in names {
                if !defined.contains(&n) {
                    errs.push(format!(
                        "{at}: {label}: variabel `${{{n}}}` belum didefinisikan"
                    ));
                }
            }
        }
    }
    if let Some(b) = &r.body {
        check_vars(&format!("{at}: body"), b, defined, errs);
    }
}

/// `Request.multipart` (H1): minimal satu bagian, nama field tidak kosong, tepat satu sumber isi per berkas, hex sah,
/// dan variabel terdefinisi.
fn validate_multipart(at: &str, m: &Multipart, defined: &HashSet<String>, errs: &mut Vec<String>) {
    if m.fields.is_empty() && m.files.is_empty() {
        errs.push(format!("{at}: multipart tanpa fields dan files"));
    }
    for (name, v) in &m.fields {
        if name.is_empty() {
            errs.push(format!("{at}: multipart.fields: nama field kosong"));
        }
        let mut names = Vec::new();
        template::vars_in_value(v, &mut names);
        for n in names {
            if !defined.contains(&n) {
                errs.push(format!(
                    "{at}: multipart.fields.{name}: variabel `${{{n}}}` belum didefinisikan"
                ));
            }
        }
    }
    for (i, f) in m.files.iter().enumerate() {
        let fat = format!("{at}: multipart.files[{i}]");
        if f.field.is_empty() {
            errs.push(format!("{fat}: field kosong"));
        }
        if f.filename.is_empty() {
            errs.push(format!("{fat}: filename kosong"));
        }
        check_vars(&format!("{fat}.filename"), &f.filename, defined, errs);
        match (&f.content, &f.content_hex) {
            (Some(c), None) => check_vars(&format!("{fat}.content"), c, defined, errs),
            (None, Some(h)) => {
                if let Err(e) = crate::multipart::decode_hex(h) {
                    errs.push(format!("{fat}.content_hex: {e}"));
                }
            }
            _ => errs.push(format!("{fat}: pilih tepat satu dari content, content_hex")),
        }
        if let Some(ct) = &f.content_type
            && (ct.trim().is_empty() || ct.contains(['\r', '\n']))
        {
            errs.push(format!("{fat}: content_type tidak valid"));
        }
    }
}

/// Langkah `realtime` (H4): bukan HEAD, `subscribe` berbentuk `[nama event, argumen…]`, `within_ms` dalam batas,
/// dan variabel terdefinisi.
fn validate_realtime(at: &str, st: &Step, defined: &HashSet<String>, errs: &mut Vec<String>) {
    let Some(rt) = &st.realtime else { return };
    if is_head(st) {
        errs.push(format!("{at}: realtime: pemicu HEAD tidak didukung"));
    }
    if let Some(u) = &rt.as_user {
        check_vars(&format!("{at}: realtime.as"), u, defined, errs);
        if !u.contains("${") && u != "Guest" && default_password(u).is_none() {
            errs.push(format!(
                "{at}: realtime.as `{u}` tidak dikenal (password tidak diketahui)"
            ));
        }
    }
    for (i, emit) in rt.subscribe.iter().enumerate() {
        if !emit
            .first()
            .is_some_and(|e| e.as_str().is_some_and(|s| !s.is_empty()))
        {
            errs.push(format!(
                "{at}: realtime.subscribe[{i}]: elemen pertama wajib nama event (string)"
            ));
        }
        let mut names = Vec::new();
        for a in emit {
            template::vars_in_value(a, &mut names);
        }
        for n in names {
            if !defined.contains(&n) {
                errs.push(format!(
                    "{at}: realtime.subscribe[{i}]: variabel `${{{n}}}` belum didefinisikan"
                ));
            }
        }
    }
    let mut seen = HashSet::new();
    for e in &rt.expect_events {
        if e.is_empty() || !seen.insert(e.as_str()) {
            errs.push(format!(
                "{at}: realtime.expect_events: `{e}` kosong atau ganda"
            ));
        }
    }
    let mut seen_req = HashSet::new();
    for r in &rt.require {
        if r.is_empty() || !seen_req.insert(r.as_str()) {
            errs.push(format!("{at}: realtime.require: `{r}` kosong atau ganda"));
        } else if !rt.expect_events.is_empty() && !rt.expect_events.contains(r) {
            errs.push(format!(
                "{at}: realtime.require: `{r}` tidak ada di expect_events (event itu tidak akan pernah dikumpulkan)"
            ));
        }
    }
    if rt.expect_none && !rt.require.is_empty() {
        errs.push(format!(
            "{at}: realtime: expect_none tidak boleh digabung dengan require"
        ));
    }
    validate_realtime_forbid(at, rt, errs);
    // K-G2-12 (G3): setiap langkah realtime wajib punya asersi per sisi. Tanpa `require`/`expect_none` perbandingan
    // antarsisi saja meloloskan `[]` vs `[]` (subscribe gagal atau `match` salah di kedua sisi; review G1 B-1).
    if rt.require.is_empty() && !rt.expect_none {
        errs.push(format!(
            "{at}: realtime tanpa asersi per sisi: tambahkan `require` (positif) atau `expect_none` (negatif) \
             (K-G2-12)"
        ));
    }
    // Review G2 lensa D: langkah negatif menunggu `within_ms` penuh; di bawah jendela tenang bawaan klien
    // (`sio::DEFAULT_QUIET_MS`) event terlarang yang datang sedikit terlambat bisa lolos tanpa terdeteksi.
    if rt.expect_none
        && rt.within() < std::time::Duration::from_millis(crate::sio::DEFAULT_QUIET_MS)
    {
        errs.push(format!(
            "{at}: realtime: expect_none dengan within_ms < {} (jendela tenang bawaan sio)",
            crate::sio::DEFAULT_QUIET_MS
        ));
    }
    for m in &rt.matches {
        if m.is_empty() {
            errs.push(format!("{at}: realtime.match: string kosong"));
        }
        check_vars(&format!("{at}: realtime.match"), m, defined, errs);
    }
    if let Some(ms) = rt.within_ms
        && !(1..=MAX_REALTIME_MS).contains(&ms)
    {
        errs.push(format!(
            "{at}: realtime.within_ms {ms} di luar 1..={MAX_REALTIME_MS}"
        ));
    }
}

/// `realtime.forbid` (K-G3-7): nama tidak kosong/ganda, himpunan bagian `expect_events` (bila diisi; nama di luarnya
/// dibuang saringan sehingga larangannya kosong), tidak beririsan dengan `require`, wajib bersama `require` (larangan
/// saja meloloskan `[]` vs `[]` saat subscribe gagal, K-G2-12) dan tidak bersama `expect_none` (sudah melarang semua),
/// dan `within_ms` ≥ jendela tenang bawaan seperti `expect_none` (review G2 lensa D).
fn validate_realtime_forbid(at: &str, rt: &RealtimeStep, errs: &mut Vec<String>) {
    if rt.forbid.is_empty() {
        return;
    }
    let mut seen = HashSet::new();
    for f in &rt.forbid {
        if f.is_empty() || !seen.insert(f.as_str()) {
            errs.push(format!("{at}: realtime.forbid: `{f}` kosong atau ganda"));
        } else if !rt.expect_events.is_empty() && !rt.expect_events.contains(f) {
            errs.push(format!(
                "{at}: realtime.forbid: `{f}` tidak ada di expect_events (event itu tidak akan pernah dikumpulkan, \
                 larangannya kosong)"
            ));
        } else if rt.require.contains(f) {
            errs.push(format!(
                "{at}: realtime.forbid: `{f}` juga ada di require (wajib dan terlarang sekaligus)"
            ));
        }
    }
    if rt.expect_none {
        errs.push(format!(
            "{at}: realtime: expect_none tidak boleh digabung dengan forbid (expect_none sudah melarang semua event)"
        ));
    } else if rt.require.is_empty() {
        errs.push(format!(
            "{at}: realtime.forbid wajib bersama require (larangan saja lulus palsu bila subscribe gagal, K-G2-12)"
        ));
    }
    if rt.within() < std::time::Duration::from_millis(crate::sio::DEFAULT_QUIET_MS) {
        errs.push(format!(
            "{at}: realtime: forbid dengan within_ms < {} (jendela tenang bawaan sio)",
            crate::sio::DEFAULT_QUIET_MS
        ));
    }
}

/// `fs_check` (H2): path relatif di bawah `public/files` atau `private/files` tanpa `..`, `sha256` heksadesimal 64
/// digit, dan `absent` tidak digabung dengan `sha256`.
fn validate_fs_check(at: &str, st: &Step, defined: &HashSet<String>, errs: &mut Vec<String>) {
    let mut seen = HashSet::new();
    for c in &st.fs_check {
        let fat = format!("{at}: fs_check `{}`", c.path);
        if !seen.insert(c.path.as_str()) {
            errs.push(format!("{fat}: ganda"));
        }
        check_vars(&fat, &c.path, defined, errs);
        if let Err(e) = crate::fsdiff::check_rel_path(&c.path) {
            errs.push(format!("{fat}: {e}"));
        }
        if let Some(h) = &c.sha256
            && (h.len() != 64 || !h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
        {
            errs.push(format!(
                "{fat}: sha256 wajib 64 digit heksadesimal huruf kecil"
            ));
        }
        if c.absent && c.sha256.is_some() {
            errs.push(format!("{fat}: absent tidak bisa digabung dengan sha256"));
        }
    }
}

/// `redis_check` (G2-fix-c): kunci tidak kosong, paling panjang 200 byte, tanpa karakter kontrol, kutip tunggal, atau
/// glob (`*?[]`, hanya satu kunci persis yang dibaca); kunci RQ `rq:*` ditolak karena tanpa awalan DB (antrean job
/// dibandingkan lewat penunggu job, bukan langkah ini); pasangan `key`/`kind` unik; `delta` angka |n| <=
/// [`MAX_REDIS_DELTA`].
fn validate_redis_check(at: &str, st: &Step, defined: &HashSet<String>, errs: &mut Vec<String>) {
    let mut seen = HashSet::new();
    for rc in &st.redis_check {
        let k = rc.key.as_str();
        if k.trim().is_empty() || k.len() > 200 {
            errs.push(format!(
                "{at}: redis_check: key kosong atau lebih dari 200 byte"
            ));
            continue;
        }
        if k.chars()
            .any(|c| c.is_control() || matches!(c, '\'' | '*' | '?' | '[' | ']'))
        {
            errs.push(format!(
                "{at}: redis_check `{k}`: tanpa karakter kontrol, kutip tunggal, atau glob (*?[])"
            ));
        }
        if k.starts_with("rq:") {
            errs.push(format!(
                "{at}: redis_check `{k}`: kunci RQ tanpa awalan DB tidak didukung (pakai penunggu job/settle)"
            ));
        }
        check_vars(&format!("{at}: redis_check key"), k, defined, errs);
        if !seen.insert((k.to_owned(), rc.kind)) {
            errs.push(format!("{at}: redis_check `{k}` ({:?}) ganda", rc.kind));
        }
        if let RedisDelta::Exact(n) = rc.delta
            && n.abs() > MAX_REDIS_DELTA
        {
            errs.push(format!(
                "{at}: redis_check `{k}`: delta {n} di luar -{MAX_REDIS_DELTA}..={MAX_REDIS_DELTA}"
            ));
        }
    }
}

fn check_vars(at: &str, s: &str, defined: &HashSet<String>, errs: &mut Vec<String>) {
    for n in template::vars_in(s) {
        if !defined.contains(&n) {
            errs.push(format!("{at}: variabel `${{{n}}}` belum didefinisikan"));
        }
    }
}

fn is_milestone(m: &str) -> bool {
    m.strip_prefix('M')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Urutan milestone untuk perbandingan (`M10` > `M9`).
pub fn milestone_rank(m: &str) -> Option<u32> {
    m.strip_prefix('M')?.parse().ok()
}

fn is_table_name(t: &str) -> bool {
    !t.is_empty()
        && t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b' ' || b == b'_')
}

fn is_dev_id(d: &str) -> bool {
    d.strip_prefix("DEV-")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Penanda di baris deviasi yang mewajibkan path `error_shape` (lihat [`validate_deviation`]).
pub const SHAPE_MARK: &str = "`error_shape`";

/// Baris tabel `| DEV-n | ... |` di docs/deviations.md: `(id, baris)`.
fn dev_rows(doc: &str) -> impl Iterator<Item = (&str, &str)> {
    doc.lines().filter_map(|line| {
        let rest = line.trim_start().strip_prefix('|')?;
        let id = rest.split('|').next()?.trim();
        is_dev_id(id).then_some((id, line))
    })
}

fn dev_row<'a>(doc: &'a str, dev: &str) -> Option<&'a str> {
    dev_rows(doc).find(|(id, _)| *id == dev).map(|(_, l)| l)
}

/// Kolom deviasi diawali `**Dicabut` (mis. DEV-3).
fn is_revoked(row: &str) -> bool {
    row.split('|')
        .nth(2)
        .is_some_and(|c| c.trim_start().starts_with("**Dicabut"))
}

/// Rujukan `deviation` per DEV (urut nomor): `skenario#langkah`, atau `skenario#langkah ignore <path>` untuk
/// rujukan lewat `ignore`.
pub fn deviation_refs(all: &[Loaded]) -> Vec<(String, Vec<String>)> {
    let mut map: std::collections::BTreeMap<u32, (String, Vec<String>)> = Default::default();
    let mut add = |dev: &str, at: String| {
        let n = dev
            .strip_prefix("DEV-")
            .and_then(|n| n.parse().ok())
            .unwrap_or(u32::MAX);
        map.entry(n)
            .or_insert_with(|| (dev.to_owned(), Vec::new()))
            .1
            .push(at);
    };
    for l in all {
        for (i, st) in l.scenario.steps.iter().enumerate() {
            if let Some(dev) = &st.deviation {
                add(dev, format!("{}#{}", l.rel, i + 1));
            }
            for ig in &st.ignore {
                add(
                    &ig.deviation,
                    format!("{}#{} ignore {}", l.rel, i + 1, ig.path),
                );
            }
        }
    }
    map.into_values().collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn loaded(rel: &str, yaml: &str) -> Loaded {
        Loaded {
            path: PathBuf::from(format!("scenarios/{rel}.yaml")),
            rel: rel.to_owned(),
            scenario: serde_yaml_ng::from_str(yaml).unwrap(),
            generated: yaml.starts_with(GENERATED_MARK),
        }
    }

    fn errors_of(rel: &str, yaml: &str, devs: &str) -> String {
        let ctx = ValidateCtx {
            deviations_doc: Some(devs.to_owned()),
        };
        validate_one(&loaded(rel, yaml), &ctx).join("\n")
    }

    const DEVS: &str = "| ID | Deviasi | Alasan | Sejak |\n| --- | --- | --- | --- |\n\
| DEV-3 | **Dicabut di M1.** Semula: x | y | M0 |\n\
| DEV-9 | Flow launcher | D-9 | M1 |\n\
| DEV-23 | Teks Tier B ADR 0002; langkah wajib memuat `error_shape` | biaya | M2 |\n";

    /// K-M5-73 (b), review G4 G4E-2: isolasi dbdiff penuh hanya opt-in eksplisit yang divalidasi loader. DEV tidak
    /// dikenal, dicabut, tidak dinyatakan skenario, skenario `shared`, alasan kosong, atau docs/deviations.md tidak
    /// terbaca = galat harness (`--check` dan setiap run).
    #[test]
    fn full_dbdiff_isolate_divalidasi_loader() {
        let sc = |iso: &str, full: &str, step_dev: &str, db_diff: &str| {
            format!(
                "name: write/x\nmilestone: M5\nisolation: {iso}\nas: Administrator\n{db_diff}full_dbdiff: {full}\n\
                 steps:\n  - name: a\n    request: {{ method: GET, path: /x }}\n    expect_same: [status]\n{step_dev}"
            )
        };
        let dev_step = "    deviation: DEV-9\n";
        let ok = sc(
            "reset",
            "{ isolate: DEV-9, reason: residu DEV-9 }",
            dev_step,
            "",
        );
        assert_eq!(errors_of("write/x", &ok, DEVS), "");
        let l = loaded("write/x", &ok);
        assert_eq!(l.scenario.full_dbdiff_isolate(), Some("DEV-9"));
        // Lewat db_diff ber-deviation yang sama (pola login_fail_cold_cache, remove_attach_non_str).
        let via_db_diff = sc(
            "reset",
            "{ isolate: DEV-9, reason: residu }",
            "",
            "db_diff: { mode: off, deviation: DEV-9 }\n",
        );
        assert_eq!(errors_of("write/x", &via_db_diff, DEVS), "");
        // DEV tidak ada di tabel.
        let e = errors_of(
            "write/x",
            &sc(
                "reset",
                "{ isolate: DEV-99, reason: r }",
                "    deviation: DEV-99\n",
                "",
            ),
            DEVS,
        );
        assert!(
            e.contains("full_dbdiff.isolate: deviation `DEV-99` tidak ada di docs/deviations.md"),
            "{e}"
        );
        // Format salah.
        let e = errors_of(
            "write/x",
            &sc("reset", "{ isolate: DEV-x, reason: r }", dev_step, ""),
            DEVS,
        );
        assert!(e.contains("tidak valid (format DEV-<n>)"), "{e}");
        // Dicabut.
        let e = errors_of(
            "write/x",
            &sc(
                "reset",
                "{ isolate: DEV-3, reason: r }",
                "    deviation: DEV-3\n",
                "",
            ),
            DEVS,
        );
        assert!(e.contains("`DEV-3` sudah dicabut"), "{e}");
        // Skenario punya langkah DEV lain, bukan DEV yang diisolasi.
        let e = errors_of(
            "write/x",
            &sc("reset", "{ isolate: DEV-23, reason: r }", dev_step, ""),
            DEVS,
        );
        assert!(e.contains("`DEV-23` tidak dinyatakan skenario ini"), "{e}");
        // Tanpa langkah/db_diff DEV sama sekali.
        let e = errors_of(
            "write/x",
            &sc("reset", "{ isolate: DEV-9, reason: r }", "", ""),
            DEVS,
        );
        assert!(e.contains("`DEV-9` tidak dinyatakan skenario ini"), "{e}");
        // Skenario shared.
        let e = errors_of(
            "write/x",
            &sc("shared", "{ isolate: DEV-9, reason: r }", dev_step, ""),
            DEVS,
        );
        assert!(e.contains("hanya untuk skenario isolation: reset"), "{e}");
        // Alasan kosong.
        let e = errors_of(
            "write/x",
            &sc("reset", "{ isolate: DEV-9, reason: \"  \" }", dev_step, ""),
            DEVS,
        );
        assert!(e.contains("full_dbdiff.reason wajib"), "{e}");
        // docs/deviations.md tidak terbaca: ditolak (isolasi wajib berbukti).
        let ctx = ValidateCtx {
            deviations_doc: None,
        };
        let e = validate_one(&loaded("write/x", &ok), &ctx).join("\n");
        assert!(e.contains("docs/deviations.md tidak terbaca"), "{e}");
        // Field tak dikenal dan bentuk pendek ditolak serde (deny_unknown_fields).
        let bad = sc(
            "reset",
            "{ isolate: DEV-9, reason: r, mode: all }",
            dev_step,
            "",
        );
        assert!(serde_yaml_ng::from_str::<Scenario>(&bad).is_err());
        let short = sc("reset", "DEV-9", dev_step, "");
        assert!(serde_yaml_ng::from_str::<Scenario>(&short).is_err());
    }

    /// `--check` dengan registri skenario palsu (docs/m5/plan.md S3, M5-D5 c, H-C3): `ddl` wajib `reset`, langkah DDL
    /// wajib `ddl: true`, langkah berisiko ditolak di `shared` M5+, warisan sebelum M5 hanya dicatat.
    #[test]
    fn langkah_berisiko_dan_ddl_di_check() {
        let sc = |iso: &str, ddl: bool, ms: &str, step: &str| {
            format!(
                "name: write/x\nmilestone: {ms}\nisolation: {iso}\nddl: {ddl}\nas: Administrator\nsteps:\n  - name: a\n    request: {step}\n    expect_same: [status]\n"
            )
        };
        let cf = r#"{ method: POST, path: /api/resource/Custom%20Field, json: { dt: KT Customize, fieldname: x } }"#;
        let save = r#"{ method: POST, path: /api/method/run_doc_method, form: { method: save_customization, docs: "{\"doctype\": \"Customize Form\"}" } }"#;
        let ps_label = r#"{ method: POST, path: /api/method/frappe.client.insert, json: { doc: { doctype: Property Setter, property: label } } }"#;
        let ps_len = r#"{ method: POST, path: /api/method/frappe.client.insert, json: { doc: { doctype: Property Setter, property: length } } }"#;
        let perm = r#"{ method: POST, path: /api/method/frappe.core.page.permission_manager.permission_manager.add, form: { parent: KT Simple, role: KT User, permlevel: 1 } }"#;
        let perm_read = r#"{ method: GET, path: /api/method/frappe.core.page.permission_manager.permission_manager.get_permissions }"#;
        let tag_seed = r#"{ method: POST, path: /api/method/frappe.desk.doctype.tag.tag.add_tag, form: { tag: kt4-tag-a, dt: KT Simple, dn: x } }"#;
        let tag_new = r#"{ method: POST, path: /api/method/frappe.desk.doctype.tag.tag.add_tag, form: { tag: "e2e-${uniq}", dt: KT Simple, dn: x } }"#;
        let upd_get =
            r#"{ method: GET, path: /api/method/frappe.core.doctype.user.user.update_password }"#;
        let user_put = r#"{ method: PUT, path: /api/resource/User/user_limited@example.com, json: { enabled: 0 } }"#;
        let rename = r#"{ method: POST, path: /api/method/frappe.custom.doctype.custom_field.custom_field.rename_fieldname, form: { custom_field: x, fieldname: y } }"#;
        let ok = |y: String| assert_eq!(errors_of("write/x", &y, DEVS), "", "{y}");
        let bad = |y: String, want: &str| {
            let e = errors_of("write/x", &y, DEVS);
            assert!(e.contains(want), "{want} tidak ada di: {e}\n{y}");
        };
        // DDL: wajib ddl + reset.
        ok(sc("reset", true, "M5", cf));
        ok(sc("reset", true, "M5", save));
        ok(sc("reset", true, "M5", rename));
        bad(sc("reset", false, "M5", cf), "butuh `ddl: true`");
        bad(sc("reset", false, "M5", save), "save_customization");
        bad(
            sc("shared", true, "M5", cf),
            "ddl: true wajib `isolation: reset`",
        );
        // `ddl: true` tanpa reset ditolak di semua milestone.
        bad(sc("shared", true, "M3", perm_read), "ddl: true wajib");
        // Property Setter: properti kolom = DDL; properti lain = hanya reset.
        ok(sc("reset", false, "M5", ps_label));
        bad(sc("shared", false, "M5", ps_label), "M5-D5 c");
        bad(sc("reset", false, "M5", ps_len), "butuh `ddl: true`");
        // Langkah M5-D5 c di shared ditolak; baca permission_manager dan Tag seed boleh.
        bad(sc("shared", false, "M5", perm), "permission_manager.add");
        ok(sc("reset", false, "M5", perm));
        ok(sc("shared", false, "M5", perm_read));
        ok(sc("shared", false, "M5", tag_seed));
        bad(sc("shared", false, "M5", tag_new), "Tag baru");
        bad(sc("shared", false, "M5", user_put), "tulis User");
        // Method POST saja: GET ditolak 403 upstream sebelum berjalan.
        ok(sc("shared", false, "M5", upd_get));
        // Warisan sebelum M5: tidak ditolak, dicatat `risk_legacy`.
        let legacy = sc("shared", false, "M4", perm);
        ok(legacy.clone());
        let notes = risk_legacy(&[loaded("write/x", &legacy)]);
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].starts_with("write/x: langkah 1"), "{notes:?}");
        // User fixture penulis seed hanya di reset (as dan login).
        let lockout = "name: write/x\nmilestone: M5\nsteps:\n  - name: a\n    request: { method: POST, path: /api/method/login, form: { usr: user_lockout@example.com, pwd: x } }\n    expect_same: [status]\n";
        bad(lockout.to_owned(), "login `user_lockout@example.com`");
    }

    #[test]
    fn deviation_rows_revoked_and_error_shape_rule() {
        let step = |dev: &str, expect: &str| {
            format!(
                "name: read/x\nsteps:\n  - name: a\n    request: {{ method: GET, path: /x }}\n    expect_same: {expect}\n    deviation: {dev}\n"
            )
        };
        // Ada dan tidak dicabut.
        assert_eq!(errors_of("read/x", &step("DEV-9", "[status]"), DEVS), "");
        // Hanya disebut di teks, bukan baris tabel.
        let e = errors_of("read/x", &step("DEV-4", "[status]"), "lihat DEV-4 nanti");
        assert!(e.contains("`DEV-4` tidak ada"), "{e}");
        let e = errors_of("read/x", &step("DEV-3", "[status]"), DEVS);
        assert!(e.contains("sudah dicabut"), "{e}");
        // Deviasi teks error wajib membawa error_shape, utuh.
        let e = errors_of("read/x", &step("DEV-23", "[status, body]"), DEVS);
        assert!(e.contains("mewajibkan `error_shape`"), "{e}");
        let e = errors_of(
            "read/x",
            &step("DEV-23", "[error_shape.status, body]"),
            DEVS,
        );
        assert!(e.contains("mewajibkan `error_shape`"), "{e}");
        assert_eq!(
            errors_of("read/x", &step("DEV-23", "[error_shape, body]"), DEVS),
            ""
        );
        // error_shape dengan deviasi lain: tunjuk deviasi yang benar.
        let e = errors_of("read/x", &step("DEV-9", "[error_shape, body]"), DEVS);
        assert!(e.contains("deviasi teks error ADR 0002: DEV-23"), "{e}");
        // Tanpa deviation, error_shape bebas dipakai.
        let plain = "name: read/x\nsteps:\n  - name: a\n    request: { method: GET, path: /x }\n    expect_same: [error_shape, error_shape.count]\n";
        assert_eq!(errors_of("read/x", plain, DEVS), "");
    }

    #[test]
    fn ignore_paths_and_deviation_rows() {
        let devs = format!(
            "{DEVS}| DEV-22 | Meta L1; oracle mengirim `body.data.links[*].added` dari satu worker | x | M2 |\n"
        );
        let step = |path: &str, dev: &str, method: &str| {
            format!(
                "name: read/x\nsteps:\n  - name: a\n    request: {{ method: {method}, path: /x }}\n    expect_same: [status]\n    ignore: [{{ path: \"{path}\", deviation: {dev} }}]\n"
            )
        };
        let ok = "body.data.links[*].added";
        assert_eq!(errors_of("read/x", &step(ok, "DEV-22", "GET"), &devs), "");
        // Baris deviasi wajib menyebut path persis.
        let e = errors_of("read/x", &step("body.data.added", "DEV-22", "GET"), &devs);
        assert!(e.contains("tidak menyebut `body.data.added`"), "{e}");
        let e = errors_of("read/x", &step(ok, "DEV-9", "GET"), &devs);
        assert!(e.contains("tidak menyebut"), "{e}");
        let e = errors_of("read/x", &step(ok, "DEV-3", "GET"), &devs);
        assert!(e.contains("sudah dicabut"), "{e}");
        let e = errors_of("read/x", &step(ok, "DEV-77", "GET"), &devs);
        assert!(e.contains("tidak ada"), "{e}");
        let e = errors_of("read/x", &step(ok, "x", "GET"), &devs);
        assert!(e.contains("tidak valid"), "{e}");
        // Akar selain body, segmen akhir bukan key, nilai turunan, HEAD.
        for bad in [
            "raw",
            "status",
            "body.data[0]",
            "body.data[*]",
            "body.data.$keys",
            "body",
        ] {
            let e = errors_of("read/x", &step(bad, "DEV-22", "GET"), &devs);
            assert!(
                e.contains("harus berakar body") || e.contains("tidak punya sub-path"),
                "{bad}: {e}"
            );
        }
        let e = errors_of("read/x", &step(ok, "DEV-22", "HEAD"), &devs);
        assert!(e.contains("HEAD tidak punya body"), "{e}");
        // Rujukan ignore ikut dihitung per DEV.
        let l = loaded("read/x", &step(ok, "DEV-22", "GET"));
        assert_eq!(
            deviation_refs(&[l]),
            [("DEV-22".to_owned(), vec![format!("read/x#1 ignore {ok}")])]
        );
    }

    #[test]
    fn listdir_order_paths_and_source() {
        let step = |entries: &str, method: &str| {
            format!(
                "name: read/x\nsteps:\n  - name: a\n    request: {{ method: {method}, path: /x }}\n    expect_same: [status]\n    listdir_order: [{entries}]\n"
            )
        };
        let src = "source: desk/form/meta.py:FormMeta.add_html_templates";
        let ok = format!("{{ path: \"body.docs[0].__templates\", form: keys, {src} }}");
        let js = format!("{{ path: \"body.docs[*].script\", form: js_templates, {src} }}");
        assert_eq!(errors_of("read/x", &step(&ok, "GET"), DEVS), "");
        assert_eq!(
            errors_of("read/x", &step(&format!("{ok}, {js}"), "GET"), DEVS),
            ""
        );
        // Bentuk tidak dikenal dan source yang tidak ada ditolak parser.
        for bad in [
            format!("{{ path: body.x, form: sorted, {src} }}"),
            "{ path: body.x, form: keys }".to_owned(),
        ] {
            assert!(serde_yaml_ng::from_str::<Scenario>(&step(&bad, "GET")).is_err());
        }
        // source wajib path:fungsi.
        for s in ["source: \"\"", "source: x", "source: \"a b:c\""] {
            let e = errors_of(
                "read/x",
                &step(&format!("{{ path: body.x, form: keys, {s} }}"), "GET"),
                DEVS,
            );
            assert!(!e.is_empty(), "{s}: {e}");
        }
        // Akar selain body, nilai turunan.
        for bad in ["raw", "status", "body.x.$keys", "body"] {
            let e = errors_of(
                "read/x",
                &step(&format!("{{ path: \"{bad}\", form: keys, {src} }}"), "GET"),
                DEVS,
            );
            assert!(
                e.contains("harus berakar body") || e.contains("tidak punya sub-path"),
                "{bad}: {e}"
            );
        }
        // Ganda atau bersarang.
        let nested = format!("{ok}, {{ path: \"body.docs[0]\", form: keys, {src} }}");
        let e = errors_of("read/x", &step(&nested, "GET"), DEVS);
        assert!(e.contains("bersarang"), "{e}");
        let e = errors_of("read/x", &step(&format!("{ok}, {ok}"), "GET"), DEVS);
        assert!(e.contains("ganda"), "{e}");
        let e = errors_of("read/x", &step(&ok, "HEAD"), DEVS);
        assert!(e.contains("HEAD tidak punya body"), "{e}");
    }

    #[test]
    fn head_steps_and_path_lists() {
        let yaml = r#"
name: read/h
steps:
  - name: head
    request: { method: HEAD, path: /x, json: {a: 1} }
    expect_same: [status, headers.content-length, body, raw, error_shape]
    capture: { n: body.name }
  - name: wildcard
    request: { method: GET, path: /x }
    expect_same: ["body.data[*].name", raw]
    unordered: ["body.data[*].tags", "body.data.$len"]
    unordered_keys: ["body.data[*]", status, "headers.allow", "body.data[0].$keys"]
    capture: { m: "body.data[*]" }
"#;
        let e = errors_of("read/h", yaml, DEVS);
        for needle in [
            "langkah HEAD tanpa body request",
            "expect_same `body`: langkah HEAD tidak punya body",
            "expect_same `raw`: langkah HEAD tidak punya body",
            "capture `n`: langkah HEAD tidak punya body",
            "expect_same `body.data[*].name`: `[*]` hanya",
            "unordered `body.data.$len`: `$keys`/`$len` tidak berlaku",
            "unordered_keys `status`: hanya untuk objek",
            "unordered_keys `headers.allow`: hanya untuk objek",
            "unordered_keys `body.data[0].$keys`: `$keys`/`$len`",
            "`raw` membandingkan urutan key",
            "capture `m`: `[*]` hanya",
        ] {
            assert!(e.contains(needle), "tidak ada `{needle}` di:\n{e}");
        }
        assert!(!e.contains("`headers.content-length`"), "{e}");
        assert!(!e.contains("`error_shape`: langkah HEAD"), "{e}");
        assert!(!e.contains("unordered `body.data[*].tags`"), "{e}");
        let ok = r#"
name: read/h
steps:
  - name: head
    request: { method: HEAD, path: /x }
    expect_same: [status, headers.content-length]
  - name: v2 bintang
    request: { method: GET, path: /api/v2/document/KT Simple }
    expect_same: [status, body]
    unordered_keys: ["body.data[*]"]
"#;
        assert_eq!(errors_of("read/h", ok, DEVS), "");
    }

    /// M5-D18 h: `tolerance` hanya untuk path di bawah `expect_same`, tanpa `[*]`/`$len`, bukan raw/status, 1..=60.
    /// G2-fix-c: `redis_check` di `--check` (kunci, glob, RQ, ganda, delta, variabel tangkapan langkah yang sama).
    #[test]
    fn redis_check_divalidasi() {
        let yaml = |rc: &str| {
            format!(
                "name: write/jobs/x\nmilestone: M5\nvars: {{ q: k }}\nsteps:\n  - name: a\n    request: {{ method: GET, path: /x }}\n    expect_same: [status]\n    capture: {{ c: body.x }}\n    redis_check: {rc}\n"
            )
        };
        let ok = "[{ key: \"insert_queue_for_Error Log\" }, { key: \"${q}\", kind: zset, delta: 2 }, { key: \"${q}\" }]";
        assert_eq!(errors_of("write/jobs/x", &yaml(ok), DEVS), "");
        let l = loaded("write/jobs/x", &yaml(ok));
        let rc = &l.scenario.steps[0].redis_check;
        assert_eq!(rc[0].kind, RedisKind::List);
        assert_eq!(rc[0].delta, RedisDelta::Same);
        assert_eq!(rc[1].kind.command(), "ZCARD");
        assert_eq!(rc[1].delta, RedisDelta::Exact(2));
        for (bad, want) in [
            ("[{ key: \"\" }]", "key kosong"),
            ("[{ key: \"a*\" }]", "glob"),
            ("[{ key: \"a'b\" }]", "kutip tunggal"),
            ("[{ key: \"rq:queue:default\" }]", "kunci RQ"),
            ("[{ key: k }, { key: k, kind: list }]", "ganda"),
            ("[{ key: k, delta: 20000 }]", "di luar"),
            ("[{ key: \"${c}\" }]", "belum didefinisikan"),
        ] {
            let e = errors_of("write/jobs/x", &yaml(bad), DEVS);
            assert!(e.contains(want), "{bad}: {e}");
        }
        for bad in [
            "[{ key: k, delta: banyak }]",
            "[{ key: k, kind: hash }]",
            "[{ key: k, x: 1 }]",
        ] {
            assert!(
                serde_yaml_ng::from_str::<Scenario>(&yaml(bad)).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn tolerance_angka_divalidasi() {
        let bad = r#"
name: write/auth/r
steps:
  - name: a
    request: { method: POST, path: /x }
    expect_same: [status, body]
    tolerance:
      headers.retry-after: 5
      raw: 1
      status: 1
      "body.data[*].n": 2
      body.n: 0
      body.m: 61
      "bogus.x": 1
"#;
        let e = errors_of("write/auth/r", bad, DEVS);
        for needle in [
            "tolerance `headers.retry-after`: tidak berada di bawah expect_same",
            "tolerance `raw`: hanya untuk daun angka",
            "tolerance `status`: hanya untuk daun angka",
            "tolerance `body.data[*].n`: `[*]`",
            "tolerance `body.n`: 0 di luar 1..=60",
            "tolerance `body.m`: 61 di luar 1..=60",
            "tolerance `bogus.x`: akar tidak dikenal",
        ] {
            assert!(e.contains(needle), "tidak ada `{needle}` di:\n{e}");
        }
        assert!(!e.contains("tolerance `body.n`: tidak berada"), "{e}");
        let ok = r#"
name: write/auth/r
steps:
  - name: a
    request: { method: POST, path: /x }
    expect_same: [status, body, headers.retry-after]
    tolerance: { headers.retry-after: 5, body.exc_ttl: 60 }
  - name: nama header tidak peka huruf
    request: { method: POST, path: /x }
    expect_same: [status, headers.retry-after]
    tolerance: { headers.Retry-After: 1 }
"#;
        assert_eq!(errors_of("write/auth/r", ok, DEVS), "");
    }

    #[test]
    fn deviation_refs_and_generated_mark() {
        let a = loaded(
            "read/a",
            "# DIHASILKAN: karat-difftest gen; jangan diedit\nname: read/a\nsteps:\n  - name: a\n    request: { method: GET, path: /x }\n    expect_same: [status]\n    deviation: DEV-10\n  - name: b\n    request: { method: GET, path: /x }\n    expect_same: [status]\n    deviation: DEV-9\n",
        );
        assert!(a.generated);
        let b = loaded(
            "www/b",
            "name: www/b\nsteps:\n  - name: a\n    request: { method: GET, path: /x }\n    expect_same: [status]\n    deviation: DEV-9\n",
        );
        assert!(!b.generated);
        let refs = deviation_refs(&[a, b]);
        assert_eq!(
            refs,
            [
                (
                    "DEV-9".to_owned(),
                    vec!["read/a#2".to_owned(), "www/b#1".to_owned()]
                ),
                ("DEV-10".to_owned(), vec!["read/a#1".to_owned()]),
            ]
        );
    }

    #[test]
    fn parses_spec_appendix_c() {
        let sc: Scenario = serde_yaml_ng::from_str(
            r#"
name: write/insert_simple_mandatory
as: user_limited@example.com
steps:
  - name: insert tanpa field wajib
    request:
      method: POST
      path: /api/resource/KT Simple
      json: { title: null, qty: 3 }
    expect_same: [status, body.exc_type, body._server_messages]
  - name: insert valid
    request:
      method: POST
      path: /api/resource/KT Simple
      json: { title: "Satu", qty: 3, rate: 1250.5 }
    expect_same: [status, body.data]
    db_check: [tabKT Simple, tabVersion]
"#,
        )
        .unwrap();
        assert_eq!(sc.as_user.as_deref(), Some("user_limited@example.com"));
        assert_eq!(sc.steps.len(), 2);
        let tables: Vec<_> = sc.steps[1].db_check.iter().map(DbCheck::table).collect();
        assert_eq!(tables, ["tabKT Simple", "tabVersion"]);
        assert_eq!(sc.milestone(), "M1");
    }

    #[test]
    fn extended_schema_parses() {
        let sc: Scenario = serde_yaml_ng::from_str(
            r#"
name: desk/x
as: Administrator
milestone: M3
headers: { Accept: application/json }
vars: { title: e2e-x }
steps:
  - name: a
    request:
      method: POST
      path: /api/method/x
      form: { doc: { title: "${title}" }, action: Save }
    expect_same: [status]
    capture:
      docname: body.docs[0].name
      csrf: { path: raw, regex: 'csrf_token = "([^"]+)"', secret: CSRF }
    db_check:
      - tabKT Simple
      - { table: tabVersion, where: "docname = '${docname}'" }
"#,
        )
        .unwrap();
        let st = &sc.steps[0];
        assert_eq!(st.capture["docname"].path(), "body.docs[0].name");
        assert_eq!(st.capture["csrf"].secret(), Some("CSRF"));
        assert_eq!(
            st.db_check[1].where_clause(),
            Some("docname = '${docname}'")
        );
    }

    #[test]
    fn unknown_field_rejected() {
        let r: Result<Scenario, _> = serde_yaml_ng::from_str("name: x\nskip: true\nsteps: []\n");
        assert!(r.is_err());
    }

    #[test]
    fn validate_reports_problems() {
        let l = loaded(
            "desk/salah",
            r#"
name: desk/lain
as: someone@example.com
milestone: X1
steps:
  - name: a
    request: { method: FETCH, path: api, json: {}, form: {} }
    expect_same: [bodyx]
    db_check: ["tab`x"]
    deviation: DEV-99
  - name: a
    request: { method: GET, path: "/x?n=${belum}" }
    expect_same: [status]
"#,
        );
        let ctx = ValidateCtx {
            deviations_doc: Some("| DEV-1 | x |".to_owned()),
        };
        let errs = validate_one(&l, &ctx);
        let all = errs.join("\n");
        for needle in [
            "harus sama dengan path relatif",
            "milestone `X1`",
            "user `someone@example.com`",
            "method `FETCH`",
            "path harus diawali",
            "pilih satu dari json, form, body",
            "path `bodyx`",
            "nama tabel",
            "DEV-99",
            "nama langkah ganda",
            "`${belum}`",
        ] {
            assert!(all.contains(needle), "tidak ada `{needle}` di:\n{all}");
        }
    }

    /// Review G1 B-1: `require` himpunan bagian `expect_events`, tidak kosong/ganda, dan tidak digabung `expect_none`.
    #[test]
    fn realtime_require_and_expect_none_rules() {
        let yaml = |rt: &str| {
            format!(
                "name: desk/rt\nmilestone: M4\nsteps:\n  - name: a\n    request: {{ method: POST, path: /x }}\n    \
                 realtime: {rt}\n    expect_same: [status, realtime]\n"
            )
        };
        let ok = errors_of(
            "desk/rt",
            &yaml("{ expect_events: [doc_update, list_update], require: [list_update] }"),
            DEVS,
        );
        assert_eq!(ok, "");
        assert_eq!(
            errors_of("desk/rt", &yaml("{ expect_none: true }"), DEVS),
            ""
        );
        // Tanpa expect_events: require boleh nama apa pun.
        assert_eq!(
            errors_of("desk/rt", &yaml("{ require: [progress] }"), DEVS),
            ""
        );
        let e = errors_of(
            "desk/rt",
            &yaml("{ expect_events: [doc_update], require: [list_update] }"),
            DEVS,
        );
        assert!(
            e.contains("`list_update` tidak ada di expect_events"),
            "{e}"
        );
        let e = errors_of("desk/rt", &yaml("{ require: [a, a] }"), DEVS);
        assert!(e.contains("realtime.require: `a` kosong atau ganda"), "{e}");
        let e = errors_of(
            "desk/rt",
            &yaml("{ require: [a], expect_none: true }"),
            DEVS,
        );
        assert!(
            e.contains("expect_none tidak boleh digabung dengan require"),
            "{e}"
        );
        // K-G2-12 (G3): langkah tanpa `require` maupun `expect_none` ditolak (dulu hanya dicetak `--check`).
        for rt in [
            "{ expect_events: [doc_update] }",
            "{}",
            "{ expect_none: false }",
        ] {
            let e = errors_of("desk/rt", &yaml(rt), DEVS);
            assert!(e.contains("realtime tanpa asersi per sisi"), "{rt}: {e}");
        }
        // Review G2 lensa D: `expect_none` dengan jendela di bawah jendela tenang bawaan ditolak; tepat di batas boleh.
        let e = errors_of(
            "desk/rt",
            &yaml("{ expect_none: true, within_ms: 1 }"),
            DEVS,
        );
        assert!(e.contains("expect_none dengan within_ms < 500"), "{e}");
        assert_eq!(
            errors_of(
                "desk/rt",
                &yaml("{ expect_none: true, within_ms: 500 }"),
                DEVS
            ),
            ""
        );
    }

    /// K-G3-7: `forbid` boleh bersama `require` (dan hanya bersamanya), himpunan bagian `expect_events`, tidak
    /// beririsan dengan `require`, bukan bersama `expect_none`, dan `within_ms` ≥ 500.
    #[test]
    fn realtime_forbid_rules() {
        let yaml = |rt: &str| {
            format!(
                "name: desk/rt\nmilestone: M4\nsteps:\n  - name: a\n    request: {{ method: POST, path: /x }}\n    \
                 realtime: {rt}\n    expect_same: [status, realtime]\n"
            )
        };
        let ok = |rt: &str| assert_eq!(errors_of("desk/rt", &yaml(rt), DEVS), "", "{rt}");
        ok(
            "{ expect_events: [doc_update, list_update], require: [list_update], forbid: [doc_update] }",
        );
        // Tanpa expect_events semua event dikumpulkan, jadi nama apa pun bisa dilarang.
        ok("{ require: [doc_update], forbid: [list_update] }");
        ok("{ require: [doc_update], forbid: [list_update], within_ms: 500 }");
        let bad = |rt: &str, needle: &str| {
            let e = errors_of("desk/rt", &yaml(rt), DEVS);
            assert!(e.contains(needle), "{rt}: `{needle}` tidak ada di: {e}");
        };
        bad(
            "{ expect_events: [list_update], require: [list_update], forbid: [doc_update] }",
            "realtime.forbid: `doc_update` tidak ada di expect_events",
        );
        bad(
            "{ require: [list_update], forbid: [list_update] }",
            "`list_update` juga ada di require",
        );
        bad(
            "{ require: [list_update], forbid: [doc_update, doc_update] }",
            "realtime.forbid: `doc_update` kosong atau ganda",
        );
        bad(
            "{ require: [list_update], forbid: [\"\"] }",
            "realtime.forbid: `` kosong atau ganda",
        );
        bad(
            "{ expect_none: true, forbid: [doc_update] }",
            "expect_none tidak boleh digabung dengan forbid",
        );
        // Larangan saja bukan asersi per sisi (K-G2-12): tetap ditolak, dengan pesan forbid dan pesan lama.
        bad(
            "{ forbid: [doc_update] }",
            "realtime.forbid wajib bersama require",
        );
        bad("{ forbid: [doc_update] }", "realtime tanpa asersi per sisi");
        bad(
            "{ require: [list_update], forbid: [doc_update], within_ms: 499 }",
            "forbid dengan within_ms < 500",
        );
        // Kunci tak dikenal tetap ditolak saat dimuat (salah eja `forbidden` tidak diam-diam diabaikan).
        let e = serde_yaml_ng::from_str::<Scenario>(&yaml(
            "{ require: [list_update], forbidden: [doc_update] }",
        ))
        .unwrap_err()
        .to_string();
        assert!(e.contains("forbidden"), "{e}");
    }

    #[test]
    fn captures_define_vars_for_later_steps() {
        let l = loaded(
            "desk/ok",
            r#"
name: desk/ok
as: Administrator
steps:
  - name: a
    request: { method: GET, path: /a }
    expect_same: [status]
    capture: { docname: body.name }
  - name: b
    request: { method: GET, path: "/b/${docname}", headers: { Origin: "${origin}" } }
    expect_same: [status]
"#,
        );
        assert!(validate_one(&l, &ValidateCtx::default()).is_empty());
        // `db_check.where` boleh memakai capture langkah yang sama (diambil sebelum dump); request tidak.
        let l = loaded(
            "desk/ok",
            r#"
name: desk/ok
steps:
  - name: a
    request: { method: GET, path: "/a/${n}" }
    expect_same: [status]
    capture: { n: body.name }
    db_check: [{ table: tabX, where: "name = '${n}'" }]
"#,
        );
        let e = validate_one(&l, &ValidateCtx::default()).join("\n");
        assert!(e.contains("path: variabel `${n}`"), "{e}");
        assert!(!e.contains("db_check where"), "{e}");
    }

    #[test]
    fn m3_schema_parses_and_validates() {
        let yaml = r#"
name: write/naming/x
as: Administrator
milestone: M3
isolation: reset
volatile: ['KTS-\d{5}(-\d+)?']
db_diff: { mode: off, deviation: DEV-9 }
vars: { t: "e2e-${uniq}-ser", u: "${t}-2" }
steps:
  - name: a
    request: { method: POST, path: /api/resource/KT Simple, json: { title: "${u}" } }
    expect_same: [status]
    db_check:
      - { table: tabVersion, where: "docname = '${t}'", settle: 5000 }
      - { table: __Auth, where: "name = '${t}'", decrypt: [password] }
"#;
        let l = loaded("write/naming/x", yaml);
        assert_eq!(l.scenario.isolation(), Isolation::Reset);
        assert_eq!(
            l.scenario.db_diff.as_ref().map(DbDiff::mode),
            Some(DbDiffMode::Off)
        );
        let st = &l.scenario.steps[0];
        assert_eq!(st.db_check[0].settle(), Some(5000));
        assert_eq!(st.db_check[1].decrypt(), ["password"]);
        assert_eq!(errors_of("write/naming/x", yaml, DEVS), "");
        // Bawaan: shared, tanpa db_diff.
        let plain = loaded(
            "read/x",
            "name: read/x\nsteps:\n  - name: a\n    request: { method: GET, path: /x }\n    expect_same: [status]\n",
        );
        assert_eq!(plain.scenario.isolation(), Isolation::Shared);
        assert!(plain.scenario.db_diff.is_none());
        // Nilai tak dikenal ditolak serde.
        for bad in [
            "name: x\nisolation: fresh\nsteps: []\n",
            "name: x\ndb_diff: maybe\nsteps: []\n",
            "name: x\ndb_diff: { mode: off, why: x }\nsteps: []\n",
            "name: x\nsteps:\n  - name: a\n    request: { method: GET, path: /x }\n    expect_same: [status]\n    db_check: [{ table: t, settl: 1 }]\n",
        ] {
            assert!(serde_yaml_ng::from_str::<Scenario>(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn m3_schema_errors() {
        let yaml = r#"
name: write/delete/x
volatile: ['KTS-(', '\d*', 'ok-\d+', 'ok-\d+']
db_diff: off
vars: { uniq: x, a: "${b}", b: "e2e-tetap" }
steps:
  - name: a
    request:
      method: POST
      path: /api/resource/KT Simple/e2e-nama
      json: { title: "E2E-judul", items: [{ note: "e2e-${uniq}-ok" }] }
    expect_same: [status]
    db_check:
      - tabVersion
      - { table: tabVersion, settle: 0 }
      - { table: tabVersion, settle: 5001 }
      - { table: __Auth, settle: 10, columns: [name], decrypt: [password, password, "pass word"] }
"#;
        let e = errors_of("write/delete/x", yaml, DEVS);
        for needle in [
            "volatile `KTS-(`: regex",
            "volatile `\\d*`: regex cocok dengan string kosong",
            "volatile `ok-\\d+` ganda",
            "db_diff `off` wajib bentuk",
            "vars.uniq: nama variabel bawaan",
            "vars.a: variabel `${b}` belum didefinisikan",
            "vars.b: `e2e-tetap`: data e2e di write/** wajib memuat `${uniq}`",
            "path: `/api/resource/KT Simple/e2e-nama`",
            "json: `E2E-judul`",
            "db_check tabVersion: write/delete/** wajib `settle`",
            "settle 0 di luar 1..=5000",
            "settle 5001 di luar 1..=5000",
            "decrypt `password` ganda",
            "decrypt `pass word`: nama kolom tidak valid",
            "decrypt `password` tidak ada di columns",
        ] {
            assert!(e.contains(needle), "tidak ada `{needle}` di:\n{e}");
        }
        assert!(!e.contains("e2e-${uniq}-ok"), "{e}");
        // Di luar write/** aturan data e2e dan settle hapus tidak berlaku.
        let desk = yaml.replace("write/delete/x", "desk/x");
        let e = errors_of("desk/x", &desk, DEVS);
        assert!(!e.contains("wajib memuat `${uniq}`"), "{e}");
        assert!(!e.contains("wajib `settle`"), "{e}");
        // db_diff bentuk panjang.
        let dd = |v: &str| {
            format!(
                "name: read/x\ndb_diff: {v}\nsteps:\n  - name: a\n    request: {{ method: GET, path: /x }}\n    expect_same: [status]\n"
            )
        };
        assert_eq!(errors_of("read/x", &dd("auto"), DEVS), "");
        assert_eq!(
            errors_of("read/x", &dd("{ mode: off, reason: job oracle }"), DEVS),
            ""
        );
        for (v, needle) in [
            (
                "{ mode: off, reason: \"  \" }",
                "wajib reason (tidak kosong) atau deviation",
            ),
            ("{ mode: auto, reason: x }", "hanya untuk mode off"),
            ("{ mode: off, deviation: DEV-3 }", "sudah dicabut"),
            (
                "{ mode: off, deviation: DEV-77 }",
                "tidak ada di docs/deviations.md",
            ),
            ("{ mode: off, deviation: dev }", "tidak valid"),
        ] {
            let e = errors_of("read/x", &dd(v), DEVS);
            assert!(e.contains(needle), "{v}: {e}");
        }
    }

    #[test]
    fn dev_row_needs_exact_number() {
        assert!(dev_row("| DEV-6 | a |", "DEV-6").is_some());
        assert!(dev_row("| DEV-61 | a |", "DEV-6").is_none());
        assert!(dev_row("teks DEV-6 saja", "DEV-6").is_none());
        assert!(is_revoked("| DEV-3 | **Dicabut di M1.** x | y |"));
        assert!(!is_revoked("| DEV-9 | Flow, **Dicabut** di tengah | y |"));
        assert_eq!(milestone_rank("M10"), Some(10));
        assert!(is_milestone("M1") && !is_milestone("M") && !is_milestone("1"));
    }

    #[test]
    fn rel_name_uses_forward_slashes() {
        assert_eq!(
            rel_name(
                Path::new("scenarios"),
                Path::new("scenarios/desk/login.yaml")
            ),
            "desk/login"
        );
    }

    /// Gladi ulang G4: hanya langkah yang memanggil `activate_scheduler` (method v1/v2, query diabaikan) yang membuat
    /// runner menjaga tick scheduler oracle.
    #[test]
    fn activates_scheduler_hanya_method_aktivasi() {
        let sc = |path: &str| {
            loaded(
                "write/x",
                &format!(
                    "name: write/x\nmilestone: M5\nisolation: reset\nas: Administrator\nsteps:\n  - name: a\n    \
                     request: {{ method: GET, path: /api/method/frappe.utils.scheduler.get_scheduler_status }}\n    \
                     expect_same: [status]\n  - name: b\n    request: {{ method: POST, path: {path} }}\n    \
                     expect_same: [status]\n"
                ),
            )
            .scenario
        };
        assert!(activates_scheduler(&sc(
            "/api/method/frappe.utils.scheduler.activate_scheduler"
        )));
        assert!(activates_scheduler(&sc(
            "/api/v2/method/frappe.utils.scheduler.activate_scheduler?x=1"
        )));
        assert!(!activates_scheduler(&sc(
            "/api/method/frappe.utils.scheduler.get_scheduler_status"
        )));
        assert!(!activates_scheduler(&sc(
            "/api/resource/System%20Settings/System%20Settings"
        )));
    }
}
