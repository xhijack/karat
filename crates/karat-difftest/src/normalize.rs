//! Normalisasi respons dan dump tabel sebelum dibandingkan.
//!
//! Aturan (SPEC "Normalisasi" + `docs/m1/gaps.md` §6, rinci di `docs/difftest.md`):
//!
//! 1. Body JSON di-parse; `_server_messages`/`_debug_messages` (string JSON berisi string
//!    JSON) di-parse dua lapis. Header `Allow` diurutkan per token (himpunan) dan akar virtual
//!    `error_shape` (ADR 0002) dihitung dari body sebelum masker.
//! 2. Masker: `exc` dan `errors[*].exception` (v2) → `<EXC>`, `__frappe_exc_id` → `<EXC_ID>`,
//!    `Execution time: <angka> ms` di `_debug_messages`/`debug[*].message` → `Execution time: <MS>`,
//!    nilai rahasia sisi (sid, token CSRF) → `<SID>`/`<CSRF>`, `sha256(sid)` → `<SID_HASH>`, origin dan host
//!    sisi → `<ORIGIN>`/`<HOST>`, dan nilai per sisi yang didaftarkan runner (M3 S3): `${uniq}` self-check →
//!    `<UNIQ>`, IP klien → `<CLIENT_IP>`, nama DB di pesan MariaDB → `<DB>`. Lalu `volatile` (hanya self-check):
//!    kecocokan regex skenario → `<Sn>`.
//! 3. Token: timestamp `YYYY-MM-DD HH:MM:SS[.f]` → `<TSn>` (bernomor per nilai, bentuknya
//!    ikut di placeholder), HTTP-date → `<HTTPDATE>`, nama hash Frappe (10 karakter
//!    `[0-9a-v]`, atau hex 56) → `<Hn>`. Nomor dibagikan menurut urutan kemunculan per sisi
//!    (walk dengan key terurut, jadi tidak bergantung urutan emisi) dan bertahan selama
//!    satu skenario. Token yang muncul **di kedua sisi** pada langkah yang sama dibiarkan
//!    literal: nilai dari snapshot (nama DocField, `creation` seed) tetap dibandingkan persis.
//!
//! Nama hash dikenali dari string yang **seluruhnya** berbentuk hash, atau dari token di dalam
//! teks yang memuat angka dan huruf. Kata biasa sepuluh huruf `a-v` di dalam teks
//! (`must-revalidate`, `navigation`) tidak disamarkan. Nama hash tanpa angka (~2,4%) tetap
//! dikenali karena muncul sebagai nilai utuh (`"name"`), lalu dipetakan juga di `raw`. Nama tanpa
//! angka yang hanya muncul di teks dan nama yang seluruhnya angka butuh bukti struktur dari kedua
//! sisi ([`paired_hashes`]): awalan waktu `_get_timestamp_prefix` yang cocok dengan jendela request
//! langkah itu ([`ReqWindow`]), dipasangkan dengan token di posisi yang sama di sisi lain (G5-INT-2, K29).

use indexmap::{IndexMap, IndexSet};
use regex::{Captures, Regex};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::sync::OnceLock;

#[derive(Debug, thiserror::Error)]
pub enum NormalizeError {
    #[error("regex internal tidak valid: {0}")]
    Regex(#[from] regex::Error),
}

struct Patterns {
    token: Regex,
    exc_raw: Regex,
    exc_id_raw: Regex,
    exec_time: Regex,
    nginx_etag: Regex,
    traceback_html: Regex,
}

/// ETag file statis nginx (`ngx_http_set_etag`): `"<mtime hex>-<ukuran hex>"`, `W/` bila dilemahkan (gzip).
const NGINX_ETAG_RE: &str = r#"^(W/)?"([0-9a-f]+)-([0-9a-f]+)"$"#;
/// Placeholder bagian mtime ETag nginx (H7): hanya ukuran yang dibandingkan.
pub const ETAG_MTIME_PH: &str = "<MTIME>";

/// Blok traceback ErrorPage (`frappe/www/error.html`: `<div class="error-content hidden"><pre><code>{{ error }}`),
/// diisi traceback Python bila `allow_error_traceback` (www.md 7.2).
const TRACEBACK_HTML_RE: &str =
    r#"(?s)(<div class="error-content hidden">\s*<pre><code>).*?(</code></pre>)"#;
pub const TRACEBACK_PH: &str = "<TRACEBACK>";

/// Batas kedalaman body JSON (H6, acceptance 5.7): diperiksa iteratif sebelum parse tanpa batas rekursi serde.
pub const MAX_JSON_DEPTH: usize = 2_000;

/// Stack thread parse/normalisasi/diff/drop (H6): `Value` sedalam [`MAX_JSON_DEPTH`] butuh rekursi di serde,
/// `expand_embedded`, normalizer, `diff`, dan `Drop`; thread bawaan hanya 2 MiB.
pub const BIG_STACK: usize = 64 * 1024 * 1024;

/// `database/database.py: Database.sql`: `frappe.log(f"Execution time: {ms:.3f} ms")` (`debug=1`).
/// Hanya format persis upstream (tiga desimal) yang disamarkan; format lain tetap terlihat.
const EXEC_TIME_RE: &str = r"Execution time: \d+\.\d{3} ms";
const EXEC_TIME_PH: &str = "Execution time: <MS>";

const TOKEN_RE: &str = r"(?P<ts>\d{4}-\d{2}-\d{2}[ T]\d{2}:\d{2}:\d{2}(?:\.\d{1,9})?)|(?P<http>(?:Mon|Tue|Wed|Thu|Fri|Sat|Sun), \d{2}[ -](?:Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec)[ -]\d{4} \d{2}:\d{2}:\d{2} GMT)|(?P<word>[0-9A-Za-z_]+)";

fn patterns() -> Result<&'static Patterns, NormalizeError> {
    static P: OnceLock<Patterns> = OnceLock::new();
    if let Some(p) = P.get() {
        return Ok(p);
    }
    let p = Patterns {
        token: Regex::new(TOKEN_RE)?,
        exc_raw: Regex::new(r#""exc"\s*:\s*"(?:[^"\\]|\\.)*""#)?,
        exc_id_raw: Regex::new(r#"(__frappe_exc_id(?:\\)*"\s*:\s*(?:\\)*")[0-9a-f]+"#)?,
        exec_time: Regex::new(EXEC_TIME_RE)?,
        nginx_etag: Regex::new(NGINX_ETAG_RE)?,
        traceback_html: Regex::new(TRACEBACK_HTML_RE)?,
    };
    Ok(P.get_or_init(|| p))
}

/// Request berkas unggahan site (`/files/…`, `/private/files/…`, H7): hanya respons ini yang ETag nginx-nya
/// dibandingkan bagian ukurannya saja ([`mask_file_etag`]). Aset `/assets/…` disalin dengan mtime tetap, jadi ETag
/// utuhnya tetap dibandingkan (`www/assets`).
pub fn is_site_file_path(path: &str) -> bool {
    path.starts_with("/files/") || path.starts_with("/private/files/")
}

/// H7: ETag file statis nginx (`ngx_http_set_etag`) respons berkas unggahan: bagian mtime menjadi [`ETAG_MTIME_PH`],
/// karena berkas ditulis pada waktu berbeda per sisi; ukuran tetap dibandingkan. `Last-Modified` tetap dicek
/// pergeserannya terhadap `ts_tolerance` (token `<HTTPDATE>`). ETag bentuk lain tidak disentuh.
pub fn mask_file_etag(doc: &mut Value) -> Result<(), NormalizeError> {
    let p = patterns()?;
    if let Some(Value::Object(h)) = doc.get_mut("headers")
        && let Some(Value::Array(etags)) = h.get_mut("etag")
    {
        for e in etags.iter_mut() {
            if let Value::String(s) = e
                && let Some(c) = p.nginx_etag.captures(s)
            {
                *s = format!(
                    "{}\"{ETAG_MTIME_PH}-{}\"",
                    c.get(1).map_or("", |m| m.as_str()),
                    &c[3]
                );
            }
        }
    }
    Ok(())
}

/// Kedalaman sarang `[`/`{` maksimum teks JSON, dipindai iteratif (string dan escape dilewati). Teks yang bukan
/// JSON sah tetap menghasilkan angka (parse yang menilai sahnya).
pub fn json_depth(raw: &str) -> usize {
    let (mut depth, mut max, mut in_str, mut esc) = (0usize, 0usize, false, false);
    for b in raw.bytes() {
        if in_str {
            match (esc, b) {
                (true, _) => esc = false,
                (false, b'\\') => esc = true,
                (false, b'"') => in_str = false,
                _ => {}
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'[' | b'{' => {
                depth += 1;
                max = max.max(depth);
            }
            b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    max
}

/// Parse JSON tanpa batas rekursi 128 serde (`Deserializer::disable_recursion_limit`, fitur `unbounded_depth`),
/// dengan batas eksplisit [`MAX_JSON_DEPTH`]. Pemanggil dengan `Value` dalam wajib berada di thread ber-stack
/// [`BIG_STACK`].
pub fn parse_json(raw: &str) -> Result<Value, String> {
    let depth = json_depth(raw);
    if depth > MAX_JSON_DEPTH {
        return Err(format!("kedalaman {depth} melebihi batas {MAX_JSON_DEPTH}"));
    }
    let mut de = serde_json::Deserializer::from_str(raw);
    de.disable_recursion_limit();
    let v =
        serde::Deserialize::deserialize(&mut de).map_err(|e: serde_json::Error| e.to_string())?;
    de.end().map_err(|e| e.to_string())?;
    Ok(v)
}

/// Jalankan `f` di thread ber-stack [`BIG_STACK`] (H6) dan tunggu hasilnya.
pub fn on_big_stack<T: Send + 'static>(
    name: &str,
    f: impl FnOnce() -> T + Send + 'static,
) -> std::io::Result<T> {
    std::thread::Builder::new()
        .name(name.to_owned())
        .stack_size(BIG_STACK)
        .spawn(f)?
        .join()
        .map_err(|_| std::io::Error::other(format!("thread {name} panik")))
}

/// Nama hash Frappe sebagai nilai utuh: `make_autoname("hash")` (10 karakter base32hex,
/// `model/naming.py: make_autoname`) atau `frappe.generate_hash()` (56 hex). Wajib memuat
/// huruf supaya angka 10 digit (epoch, `_version_number`) tidak ikut tersamarkan.
pub fn is_hash_like(w: &str) -> bool {
    let b = w.as_bytes();
    let has_letter = b.iter().any(u8::is_ascii_lowercase);
    match b.len() {
        10 => {
            has_letter
                && b.iter()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'v').contains(c))
        }
        56 => {
            has_letter
                && b.iter()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(c))
        }
        _ => false,
    }
}

/// Token hash di dalam teks: seperti [`is_hash_like`] dan wajib memuat angka.
pub fn is_hash_like_embedded(w: &str) -> bool {
    is_hash_like(w) && w.bytes().any(|c| c.is_ascii_digit())
}

/// Bentuk nama `make_autoname("hash")` tanpa syarat komposisi: 10 karakter `[0-9a-v]` (boleh seluruhnya angka atau
/// seluruhnya huruf). Bentuk saja bukan bukti; lihat [`HashRule`] dan [`paired_hashes`].
fn is_name10_shape(w: &str) -> bool {
    w.len() == 10
        && w.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'v').contains(&c))
}

/// Bentuk hash apa pun ([`is_name10_shape`] atau 56 hex `generate_hash`), untuk token yang sudah punya bukti.
fn is_hash_shape(w: &str) -> bool {
    is_name10_shape(w)
        || (w.len() == 56
            && w.bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)))
}

/// Satu putaran awalan waktu nama hash: tiga karakter base32hex = 15 bit desidetik (`32**3`).
pub(crate) const TS_PREFIX_PERIOD: i64 = 32 * 32 * 32;

/// Awalan waktu nama 10 karakter base32hex ([`is_name10_shape`]): tiga karakter pertama sebagai desidetik modulo
/// [`TS_PREFIX_PERIOD`] (`model/naming.py: _get_timestamp_prefix`). `None` untuk bentuk lain.
pub(crate) fn name_ts_prefix(w: &str) -> Option<i64> {
    if !is_name10_shape(w) {
        return None;
    }
    let digit = |c: u8| -> i64 {
        if c.is_ascii_digit() {
            i64::from(c - b'0')
        } else {
            i64::from(c - b'a') + 10
        }
    };
    let b = w.as_bytes();
    Some(digit(b[0]) * 1024 + digit(b[1]) * 32 + digit(b[2]))
}

/// Kelonggaran (desidetik) di kedua ujung [`ReqWindow`]. Oracle (container) dan Karat memakai jam host yang sama
/// (`CLOCK_REALTIME`), jadi nama yang dibuat selama request selalu di dalam `[mulai, selesai]`; kelonggaran hanya
/// menampung pembulatan dan koreksi jam kecil.
const WINDOW_SLACK_DS: i64 = 2;

/// Jendela waktu satu request di satu sisi, dalam desidetik Unix (`int(time.time() * 10)`), diukur runner tepat
/// sebelum koneksi dibuka dan sesudah body selesai diterima ([`crate::http::send`]).
///
/// Bukti struktur untuk nama hash yang baru dibuat langkah itu: `frappe/model/naming.py: make_autoname("hash")` =
/// `(_get_timestamp_prefix() + _generate_random_string(7))[:10]`. `_get_timestamp_prefix` = `request_part` (karakter
/// terakhir trace id `frappe.monitor`, kosong bila `frappe.conf.monitor` mati: oracle tidak mengirim
/// `X-Frappe-Request-Id`, Karat tidak punya monitor, S-HTTP-13) + tiga karakter terakhir
/// `b32hexencode((int(time.time() * 10) % 32**4).to_bytes(5, "big"))`, yaitu 15 bit terbawah desidetik saat nama
/// dibuat. Jadi tiga karakter pertama nama yang dibuat selama request ini, dibaca sebagai angka base32hex, sama dengan
/// salah satu desidetik di jendela (modulo `32**3`). Kata biasa atau angka lain hanya kebetulan cocok dengan peluang
/// `(lebar jendela) / 32768`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReqWindow {
    pub start_ds: i64,
    pub end_ds: i64,
}

impl ReqWindow {
    /// Jendela dari dua waktu dinding (mulai, selesai). Waktu sebelum epoch Unix tidak terjadi; dibaca 0.
    pub fn from_times(start: std::time::SystemTime, end: std::time::SystemTime) -> Self {
        let ds = |t: std::time::SystemTime| {
            t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| {
                i64::try_from(d.as_millis() / 100).unwrap_or(i64::MAX)
            })
        };
        Self {
            start_ds: ds(start),
            end_ds: ds(end),
        }
    }

    /// Benar bila tiga karakter pertama `w` (nama 10 karakter base32hex) adalah awalan waktu yang mungkin dibuat di
    /// dalam jendela. Jendela terbalik atau selebar satu putaran penuh (54,6 menit) bukan bukti.
    fn admits(&self, w: &str) -> bool {
        let Some(v) = name_ts_prefix(w) else {
            return false;
        };
        let lo = self.start_ds.saturating_sub(WINDOW_SLACK_DS);
        let hi = self.end_ds.saturating_add(WINDOW_SLACK_DS);
        let span = hi.saturating_sub(lo);
        if !(0..TS_PREFIX_PERIOD).contains(&span) {
            return false;
        }
        (v - lo).rem_euclid(TS_PREFIX_PERIOD) <= span
    }
}

/// Aturan pengenalan hash untuk satu sisi pada satu langkah.
struct HashRule<'a> {
    /// String yang seluruhnya berbentuk hash di dokumen ini, ditambah token yang dipasangkan dengan
    /// token di sisi lain ([`paired_hashes`]).
    whole: HashSet<String>,
    /// Hash yang sudah dipetakan di langkah sebelumnya.
    known: &'a IndexMap<String, String>,
    /// Bukti lintas tabel dbdiff penuh ([`SideNorm::add_hash_evidence`], K-G1-4); kosong di tempat lain.
    evidence: &'a HashSet<String>,
    /// Jendela request langkah ini di sisi ini (bukti awalan waktu, hanya dipakai [`paired_hashes`]).
    window: Option<ReqWindow>,
}

impl<'a> HashRule<'a> {
    /// Aturan awal sisi `side` untuk dokumen `v`: nilai utuh, peta langkah sebelumnya, dan jendela request.
    fn of(v: &Value, side: &'a SideNorm) -> Self {
        let mut whole = HashSet::new();
        whole_values(v, &mut whole);
        Self {
            whole,
            known: &side.hashes,
            evidence: &side.evidence,
            window: side.window,
        }
    }

    fn is_hash(&self, w: &str) -> bool {
        is_hash_like_embedded(w)
            || (is_hash_shape(w)
                && (self.whole.contains(w)
                    || self.known.contains_key(w)
                    || self.evidence.contains(w)))
    }

    /// Nama 10 karakter yang awalan waktunya cocok dengan jendela request sisi ini.
    fn timed(&self, w: &str) -> bool {
        self.window.is_some_and(|win| win.admits(w))
    }
}

fn whole_values(v: &Value, out: &mut HashSet<String>) {
    match v {
        Value::String(s) if is_hash_like(s) => {
            out.insert(s.clone());
        }
        Value::String(s) => embedded_child_names(s, out),
        Value::Array(a) => a.iter().for_each(|x| whole_values(x, out)),
        Value::Object(o) => o.values().for_each(|x| whole_values(x, out)),
        _ => {}
    }
}

/// Batas panjang teks JSON tertanam yang diurai [`embedded_child_names`] (`data` Deleted Document dokumen besar tetap
/// di bawahnya; teks lebih panjang dilewati, tanpa bukti).
const EMBEDDED_JSON_MAX: usize = 1 << 20;

/// Nama baris child di JSON tertanam (mis. kolom `data` Deleted Document = `doc.as_json()`,
/// `frappe/model/delete_doc.py:add_to_deleted_document`): objek yang memuat `parent`, `parenttype`, dan
/// `parentfield` adalah baris child, dan namanya selalu `make_autoname("hash", doctype)` (`frappe/model/naming.py:
/// set_new_name`, cabang `istable`/tanpa aturan), jadi nilai `name` 10 karakter base32hex di sana adalah nama hash
/// walau seluruhnya huruf atau seluruhnya angka. Bukti struktur ini setara nilai utuh ([`whole_values`]). Run penutupan
/// S18b `20261213T030527Z` (`write/report/save_report_admin` langkah 6, dbdiff, dan dbdiff penuh): nama baris child
/// Report oracle `jlipdgsejv` vs Karat `jlkutbqsjt` (keduanya tanpa angka, dibuat langkah sebelumnya sehingga tidak
/// lolos bukti jendela request) tetap literal. Objek lain di JSON tertanam tidak memberi bukti.
fn embedded_child_names(s: &str, out: &mut HashSet<String>) {
    let t = s.trim_start();
    if !(t.starts_with('{') || t.starts_with('[')) || s.len() > EMBEDDED_JSON_MAX {
        return;
    }
    fn walk(v: &Value, out: &mut HashSet<String>) {
        match v {
            Value::Object(o) => {
                if ["parent", "parenttype", "parentfield"]
                    .iter()
                    .all(|k| o.contains_key(*k))
                    && let Some(Value::String(n)) = o.get("name")
                    && is_name10_shape(n)
                {
                    out.insert(n.clone());
                }
                o.values().for_each(|x| walk(x, out));
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    if let Ok(v) = serde_json::from_str::<Value>(s) {
        walk(&v, out);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Ts,
    Http,
    Hash,
}

/// Bentuk timestamp yang ikut di placeholder, supaya presisi yang salah tetap terlihat.
fn ts_shape(ts: &str) -> String {
    let sep = ts.as_bytes().get(10).copied().unwrap_or(b' ');
    let frac = ts.find('.').map_or(0, |i| ts.len() - i - 1);
    match (sep, frac) {
        (b' ', 6) => String::new(),
        (b' ', 0) => ":s".to_owned(),
        (b' ', n) => format!(":f{n}"),
        (_, n) => format!(":T{n}"),
    }
}

/// Batas kata untuk masker yang tidak boleh mengenai bagian nilai lain (IP `10.0.2.1` di dalam `10.0.2.15`, nama DB
/// di dalam nama yang lebih panjang).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bound {
    /// Substring biasa (sid, CSRF, host, origin, `${uniq}`).
    None,
    /// Alamat IP: tetangga bukan `[0-9A-Za-z.:]`.
    Ip,
    /// Identifier SQL (nama DB): tetangga bukan `[0-9A-Za-z_$]`.
    Ident,
}

impl Bound {
    fn blocks(self, c: char) -> bool {
        match self {
            Bound::None => false,
            Bound::Ip => c.is_ascii_alphanumeric() || c == '.' || c == ':',
            Bound::Ident => c.is_ascii_alphanumeric() || c == '_' || c == '$',
        }
    }
}

#[derive(Debug, Clone)]
struct Mask {
    value: String,
    placeholder: String,
    bound: Bound,
}

/// State normalisasi satu sisi selama satu skenario.
#[derive(Debug, Clone, Default)]
pub struct SideNorm {
    hashes: IndexMap<String, String>,
    stamps: IndexMap<String, String>,
    /// Diganti sebagai substring (terpanjang dulu), dengan batas kata bila [`Bound`] bukan `None`.
    masks: Vec<Mask>,
    /// Regex `volatile` skenario (gabungan alternasi), aktif hanya bila runner memasangnya (self-check).
    volatile: Option<Regex>,
    /// Nilai volatile → `<Sn>` menurut urutan kemunculan (walk kanonik), bertahan selama skenario.
    vol: IndexMap<String, String>,
    /// Jendela request langkah yang sedang dibandingkan (bukti awalan waktu nama hash, [`ReqWindow`]). Dipasang runner
    /// untuk respons dan `db_check` langkah itu, lalu dilepas; `None` = tanpa bukti waktu.
    window: Option<ReqWindow>,
    /// Nama hash yang dibuktikan dari luar dokumen yang dibandingkan: hanya dbdiff penuh
    /// (`dbdiff::full_hash_evidence`, K-G1-4), yaitu nama 10 karakter berhuruf di kolom nama baris baru sisi ini.
    evidence: HashSet<String>,
}

impl SideNorm {
    pub fn new(host: &str, origin: &str) -> Self {
        let mut s = Self::default();
        s.add_mask(origin, "<ORIGIN>");
        s.add_mask(host, "<HOST>");
        s
    }

    /// Pasang (atau lepas dengan `None`) jendela request langkah yang sedang dibandingkan.
    pub fn set_window(&mut self, window: Option<ReqWindow>) {
        self.window = window;
    }

    /// Tambahkan bukti nama hash lintas tabel (K-G1-4, dbdiff penuh). Token berbentuk nama 10 karakter yang memuat
    /// huruf ([`is_hash_like`]) yang diterima, supaya angka 10 digit (epoch, `_version_number`) tetap literal; angka
    /// berbukti awalan waktu lewat [`SideNorm::add_timed_digit_evidence`].
    pub fn add_hash_evidence<I: IntoIterator<Item = String>>(&mut self, tokens: I) {
        self.evidence.extend(
            tokens
                .into_iter()
                .filter(|t| t.len() == 10 && is_hash_like(t)),
        );
    }

    /// Bukti nama hash seluruhnya angka yang awalan waktunya cocok dengan `creation` barisnya (dbdiff penuh,
    /// `dbdiff::timed_digit_names`, gladi resik G4). Token yang bukan 10 angka diabaikan.
    pub fn add_timed_digit_evidence<I: IntoIterator<Item = String>>(&mut self, tokens: I) {
        self.evidence.extend(
            tokens
                .into_iter()
                .filter(|t| t.len() == 10 && t.bytes().all(|c| c.is_ascii_digit())),
        );
    }

    /// Daftarkan nilai rahasia (sid, CSRF). `Guest` dan string kosong bukan rahasia.
    pub fn add_secret(&mut self, value: &str, placeholder: &str) {
        if value != "Guest" {
            self.add_mask(value, placeholder);
        }
    }

    /// Sid sesi sisi ini: nilainya `<SID>`, dan `sha256(sid)` (`tabSessions.sid`, `sessions.py: sha256_hash`; gaps
    /// suite G4) `<SID_HASH>`.
    pub fn add_sid(&mut self, sid: &str) {
        if sid.is_empty() || sid == "Guest" {
            return;
        }
        self.add_mask(sid, "<SID>");
        self.add_mask(&karat_auth::session::hash_sid(sid), "<SID_HASH>");
    }

    /// Nilai per sisi yang tidak boleh dibandingkan literal (H2): `${uniq}` → `<UNIQ>`, IP klien → `<CLIENT_IP>`
    /// ([`Bound::Ip`]), nama DB di pesan MariaDB → `<DB>` ([`Bound::Ident`], M3-D9).
    pub fn add_value_mask(&mut self, value: &str, placeholder: &str, bound: Bound) {
        self.push_mask(value, placeholder, bound);
    }

    fn add_mask(&mut self, value: &str, placeholder: &str) {
        self.push_mask(value, placeholder, Bound::None);
    }

    fn push_mask(&mut self, value: &str, placeholder: &str, bound: Bound) {
        if value.is_empty() || self.masks.iter().any(|m| m.value == value) {
            return;
        }
        self.masks.push(Mask {
            value: value.to_owned(),
            placeholder: placeholder.to_owned(),
            bound,
        });
        // Nilai terpanjang dulu supaya origin menang atas host.
        self.masks.sort_by_key(|m| std::cmp::Reverse(m.value.len()));
    }

    /// Pasang regex `volatile` skenario (H4). `None` mematikan.
    pub fn set_volatile(&mut self, re: Option<Regex>) {
        self.volatile = re;
    }

    /// Nilai mentah di balik placeholder `<Hn>`/`<TSn…>`/`<Sn>` (untuk legenda laporan).
    pub fn raw_of(&self, placeholder: &str) -> Option<&str> {
        self.hashes
            .iter()
            .chain(&self.stamps)
            .chain(&self.vol)
            .find(|(_, p)| p.as_str() == placeholder)
            .map(|(r, _)| r.as_str())
    }

    fn hash_ph(&mut self, raw: &str) -> String {
        let n = self.hashes.len() + 1;
        self.hashes
            .entry(raw.to_owned())
            .or_insert_with(|| format!("<H{n}>"))
            .clone()
    }

    fn ts_ph(&mut self, raw: &str) -> String {
        let n = self.stamps.len() + 1;
        self.stamps
            .entry(raw.to_owned())
            .or_insert_with(|| format!("<TS{n}{}>", ts_shape(raw)))
            .clone()
    }

    /// `s` dengan semua masker diterapkan, `None` bila tidak ada yang cocok.
    pub fn mask_str(&self, s: &str) -> Option<String> {
        if !self.masks.iter().any(|m| s.contains(m.value.as_str())) {
            return None;
        }
        let mut out = s.to_owned();
        for m in &self.masks {
            if out.contains(m.value.as_str()) {
                out = replace_bounded(&out, &m.value, &m.placeholder, m.bound);
            }
        }
        (out != s).then_some(out)
    }
}

/// Ganti kemunculan `value` yang tetangganya tidak diblok `bound`.
fn replace_bounded(s: &str, value: &str, placeholder: &str, bound: Bound) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    for (i, _) in s.match_indices(value) {
        let end = i + value.len();
        let before = s[..i].chars().next_back();
        let after = s[end..].chars().next();
        if before.is_some_and(|c| bound.blocks(c)) || after.is_some_and(|c| bound.blocks(c)) {
            continue;
        }
        out.push_str(&s[last..i]);
        out.push_str(placeholder);
        last = end;
    }
    out.push_str(&s[last..]);
    out
}

/// Masker tahap 2 untuk nilai selain dokumen respons (dump `db_check`): hanya masker nilai sisi (rahasia, host,
/// origin, `<UNIQ>`, `<CLIENT_IP>`, `<SID_HASH>`, `<DB>`), tanpa aturan khusus body (`exc`, `__frappe_exc_id`).
pub fn mask_plain(v: &mut Value, side: &SideNorm) {
    mask_value(v, side);
}

/// `volatile` (H4): kecocokan regex skenario di string dan key menjadi `<Sn>`. Nomor dibagikan per sisi menurut
/// urutan kemunculan pada walk kanonik (key terurut), jadi tidak bergantung urutan emisi, dan bertahan selama
/// skenario. Tanpa regex terpasang tidak melakukan apa pun.
pub fn apply_volatile(doc: &mut Value, side: &mut SideNorm) {
    let Some(re) = side.volatile.clone() else {
        return;
    };
    let mut found = Vec::new();
    collect_volatile(doc, &re, &mut found);
    for f in found {
        let n = side.vol.len() + 1;
        side.vol.entry(f).or_insert_with(|| format!("<S{n}>"));
    }
    rewrite_volatile(doc, &re, &side.vol);
}

fn collect_volatile(v: &Value, re: &Regex, out: &mut Vec<String>) {
    let scan = |s: &str, out: &mut Vec<String>| {
        out.extend(re.find_iter(s).map(|m| m.as_str().to_owned()));
    };
    match v {
        Value::String(s) => scan(s, out),
        Value::Array(a) => a.iter().for_each(|x| collect_volatile(x, re, out)),
        Value::Object(o) => {
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort();
            for k in keys {
                scan(k, out);
                if let Some(x) = o.get(k) {
                    collect_volatile(x, re, out);
                }
            }
        }
        _ => {}
    }
}

fn rewrite_volatile(v: &mut Value, re: &Regex, map: &IndexMap<String, String>) {
    let sub = |s: &str| -> String {
        re.replace_all(s, |c: &Captures| {
            map.get(&c[0]).cloned().unwrap_or_else(|| c[0].to_owned())
        })
        .into_owned()
    };
    match v {
        Value::String(s) => {
            if re.is_match(s) {
                *s = sub(s);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| rewrite_volatile(x, re, map)),
        Value::Object(o) => {
            let old = std::mem::take(o);
            for (k, mut x) in old {
                rewrite_volatile(&mut x, re, map);
                let k = if re.is_match(&k) { sub(&k) } else { k };
                o.insert(k, x);
            }
        }
        _ => {}
    }
}

/// Teks dengan setiap token berbentuk nama hash ([`is_hash_like`]) diganti `<H>`: kunci urut baris dump yang sama di
/// kedua sisi walau nama hash berbeda (H1, suite.md G1).
pub fn hashless(s: &str) -> String {
    let Ok(p) = patterns() else {
        return s.to_owned();
    };
    p.token
        .replace_all(s, |c: &Captures| match c.name("word") {
            Some(m) if is_hash_like(m.as_str()) => "<H>".to_owned(),
            _ => c[0].to_owned(),
        })
        .into_owned()
}

/// Dokumen respons: `{body, cookies, error_shape, headers, raw, status}` (plus `boot`/`shell`
/// untuk HTML `/desk`).
///
/// `headers` berisi nama huruf kecil → array nilai sesuai urutan; `set-cookie` diurutkan
/// (dibandingkan sebagai multiset: urutan cookie hapus Frappe berasal dari `set()`), dan token
/// tiap nilai `allow` diurutkan (himpunan: werkzeug `MethodNotAllowed.valid_methods` berasal dari
/// `set` Python, DEV-18). `cookies` adalah isi jar setelah respons diterapkan. `error_shape`: lihat
/// [`error_shape`].
pub fn build_doc(
    status: u16,
    headers: &[(String, String)],
    body: &[u8],
    cookies: Value,
) -> Result<Value, NormalizeError> {
    build_doc_checked(status, headers, body, cookies).map(|(doc, _)| doc)
}

/// [`build_doc`] beserta peringatan parse (H6): body ber-`Content-Type` JSON yang gagal di-parse (termasuk lebih
/// dalam dari [`MAX_JSON_DEPTH`]) tetap menjadi string, dengan pesan untuk baris `PERINGATAN` laporan langkah.
pub fn build_doc_checked(
    status: u16,
    headers: &[(String, String)],
    body: &[u8],
    cookies: Value,
) -> Result<(Value, Option<String>), NormalizeError> {
    let mut hmap: Map<String, Value> = Map::new();
    for (name, value) in headers {
        let entry = hmap
            .entry(name.to_ascii_lowercase())
            .or_insert_with(|| Value::Array(Vec::new()));
        if let Value::Array(a) = entry {
            a.push(Value::String(value.clone()));
        }
    }
    if let Some(Value::Array(cookies_set)) = hmap.get_mut("set-cookie") {
        let p = patterns()?;
        cookies_set.sort_by_cached_key(|v| {
            let s = v.as_str().unwrap_or_default();
            let masked = p.token.replace_all(s, |c: &Captures| {
                if c.name("http").is_some() {
                    "<HTTPDATE>".to_owned()
                } else {
                    c[0].to_owned()
                }
            });
            mask_sid_cookie(&masked)
        });
    }
    if let Some(Value::Array(allow)) = hmap.get_mut("allow") {
        for v in allow.iter_mut() {
            if let Value::String(s) = v {
                *s = sorted_tokens(s);
            }
        }
    }
    let raw = String::from_utf8_lossy(body).into_owned();
    let is_json = hmap
        .get("content-type")
        .and_then(|v| v.get(0))
        .and_then(Value::as_str)
        .is_some_and(|ct| ct.to_ascii_lowercase().contains("json"));
    let mut warning = None;
    let mut body_v = if is_json {
        parse_json(&raw).unwrap_or_else(|e| {
            // Body kosong (HEAD, 204) bukan peringatan: tetap string kosong seperti sebelum H6.
            if !raw.trim().is_empty() {
                warning = Some(format!(
                    "body JSON gagal di-parse ({e}), dibandingkan sebagai string"
                ));
            }
            Value::String(raw.clone())
        })
    } else {
        Value::String(raw.clone())
    };
    expand_embedded(&mut body_v);
    let shape = error_shape(status, &body_v);
    let mut doc = Map::new();
    doc.insert("body".into(), body_v);
    if !is_json && let Some((boot, shell)) = desk_boot(&raw) {
        doc.insert("boot".into(), boot);
        doc.insert("shell".into(), Value::String(shell));
    }
    doc.insert("cookies".into(), cookies);
    doc.insert("error_shape".into(), shape);
    doc.insert("headers".into(), Value::Object(hmap));
    doc.insert("raw".into(), Value::String(raw));
    doc.insert("status".into(), Value::from(status));
    Ok((Value::Object(doc), warning))
}

/// Token dipisah `, ` lalu diurutkan (`Allow: GET, POST, HEAD` → `GET, HEAD, POST`). Pemisah lain
/// tidak dipecah, jadi format pemisah yang berbeda tetap terlihat; duplikat tetap ada (multiset).
fn sorted_tokens(s: &str) -> String {
    let mut parts: Vec<&str> = s.split(", ").collect();
    parts.sort_unstable();
    parts.join(", ")
}

/// Key body yang jumlah entrinya masuk `error_shape.count`.
const SHAPE_COUNTS: &[&str] = &[
    "_server_messages",
    "messages",
    "errors",
    "_debug_messages",
    "debug",
];

/// Akar virtual `error_shape` (ADR 0002 keputusan 3): bagian respons error yang wajib sama walau
/// teks pesannya boleh berbeda (Tier B).
///
/// ```text
/// {"status": 417,
///  "exc_type": "ValidationError",              body.exc_type (v1) atau body.errors[0].type (v2)
///  "exception": "frappe.exceptions.ValidationError",  kelas di body.exception (v1, baris terakhir
///                                               traceback) atau body.errors[0].exception (v2)
///  "keys": [...],                               body.$keys (urutan key body)
///  "error_keys": [...],                         body.errors[0].$keys (v2)
///  "count": {"_server_messages": 1, "messages": 0, "errors": 0, "_debug_messages": 0, "debug": 0}}
/// ```
///
/// Nilai yang tidak ada menjadi `null`; jumlah key yang tidak ada adalah 0, dan `null` bila nilainya
/// bukan array (mis. `_server_messages` yang bukan string JSON). Dihitung dari body sebelum masker,
/// karena kelas v2 diambil dari traceback yang lalu disamarkan `<EXC>`.
pub fn error_shape(status: u16, body: &Value) -> Value {
    let obj = body.as_object();
    let first_error = obj.and_then(|o| o.get("errors")).and_then(|e| e.get(0));
    let exc_type = obj
        .and_then(|o| o.get("exc_type"))
        .or_else(|| first_error.and_then(|e| e.get("type")))
        .cloned()
        .unwrap_or(Value::Null);
    let exception = match obj.and_then(|o| o.get("exception")) {
        Some(v) => v.as_str().and_then(class_of),
        None => first_error
            .and_then(|e| e.get("exception"))
            .and_then(Value::as_str)
            .and_then(|t| class_of(exception_line(t))),
    };
    let keys_of = |v: Option<&Value>| {
        v.and_then(Value::as_object).map_or(Value::Null, |o| {
            Value::Array(o.keys().cloned().map(Value::String).collect())
        })
    };
    let mut count = Map::new();
    for k in SHAPE_COUNTS {
        let n = match obj.and_then(|o| o.get(*k)) {
            None => Value::from(0),
            Some(Value::Array(a)) => Value::from(a.len()),
            Some(_) => Value::Null,
        };
        count.insert((*k).to_owned(), n);
    }
    let mut shape = Map::new();
    shape.insert("status".into(), Value::from(status));
    shape.insert("exc_type".into(), exc_type);
    shape.insert(
        "exception".into(),
        exception.map_or(Value::Null, Value::String),
    );
    shape.insert("keys".into(), keys_of(Some(body)));
    shape.insert("error_keys".into(), keys_of(first_error));
    shape.insert("count".into(), Value::Object(count));
    Value::Object(shape)
}

/// Baris exception dari traceback Python (`traceback.format_exception`): baris pertama yang tidak
/// menjorok setelah header `Traceback (most recent call last):` terakhir (exception berantai memakai
/// blok terakhir). Teks tanpa header (Karat, DEV-1: `Kelas: pesan`) memakai baris pertamanya.
fn exception_line(text: &str) -> &str {
    let lines: Vec<&str> = text.lines().collect();
    match lines
        .iter()
        .rposition(|l| l.starts_with("Traceback (most recent call last):"))
    {
        Some(i) => lines[i + 1..]
            .iter()
            .find(|l| !l.is_empty() && !l.starts_with(char::is_whitespace))
            .copied()
            .unwrap_or_default(),
        None => lines.first().copied().unwrap_or_default(),
    }
}

/// Kelas di awal baris exception Python (`traceback.format_exception_only`: `modul.Kelas: pesan`,
/// atau `modul.Kelas` saja bila pesannya kosong). `None` bila awal baris bukan nama bertitik.
fn class_of(line: &str) -> Option<String> {
    let head = line.split_once(": ").map_or(line, |(h, _)| h);
    let head = head.strip_suffix(':').unwrap_or(head);
    let ok = head
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && head
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
    ok.then(|| head.to_owned())
}

/// Awal dan akhir JSON boot di HTML `/desk` (`www/desk.html:66-67`).
const BOOT_START: &str = "frappe.boot = ";
const BOOT_END: &str = ";\n\t\t\tfrappe._messages";

/// Boot Desk dari HTML `/desk` (docs/m1/boot.md §5.4): JSON antara `frappe.boot = ` dan
/// `;\n\t\t\tfrappe._messages`, lalu varian cache dibuang (`from_cache`, `change_log`,
/// `user.recent`: oracle meng-cache boot per user dan agen lain yang login membersihkannya, jadi
/// varian yang diterima tidak deterministik) dan `metadata_version` (hash acak per instans)
/// menjadi `<METADATA_VERSION>` bila berupa string. Tipe nilai lain tidak dinormalisasi.
///
/// Mengembalikan `(boot, shell)`; `shell` adalah HTML dengan JSON boot diganti `<BOOT>`. `None` bila
/// halaman bukan shell Desk atau JSON tidak bisa di-parse (perbedaannya tetap terlihat di `raw`).
pub fn desk_boot(raw: &str) -> Option<(Value, String)> {
    let start = raw.find(BOOT_START)? + BOOT_START.len();
    let len = raw[start..].find(BOOT_END)?;
    let text = &raw[start..start + len];
    let mut boot: Value = serde_json::from_str(text).ok()?;
    if let Value::Object(b) = &mut boot {
        b.shift_remove("from_cache");
        b.shift_remove("change_log");
        if let Some(Value::Object(user)) = b.get_mut("user") {
            user.shift_remove("recent");
        }
        if let Some(v @ Value::String(_)) = b.get_mut("metadata_version") {
            *v = Value::String("<METADATA_VERSION>".into());
        }
    }
    let shell = format!("{}<BOOT>{}", &raw[..start], &raw[start + len..]);
    Some((boot, shell))
}

fn mask_sid_cookie(s: &str) -> String {
    match s.strip_prefix("sid=") {
        Some(rest) => {
            let (val, attrs) = rest.split_once(';').unwrap_or((rest, ""));
            if val.is_empty() || val == "Guest" {
                s.to_owned()
            } else {
                format!("sid=<SID>;{attrs}")
            }
        }
        None => s.to_owned(),
    }
}

/// Parse `_server_messages`/`_debug_messages`: string JSON berisi array string JSON.
/// Bila bentuknya lain, nilainya dibungkus `{"<bukan-string>": …}` supaya tetap berbeda.
pub fn expand_embedded(body: &mut Value) {
    let Value::Object(obj) = body else { return };
    for key in ["_server_messages", "_debug_messages"] {
        let Some(v) = obj.get_mut(key) else { continue };
        let parsed = match &mut *v {
            Value::String(s) => match parse_json(s) {
                Ok(Value::Array(items)) => Value::Array(
                    items
                        .into_iter()
                        .map(|it| match it {
                            Value::String(inner) => {
                                parse_json(&inner).unwrap_or(Value::String(inner))
                            }
                            other => wrap_not_string(other),
                        })
                        .collect(),
                ),
                Ok(other) => wrap_not_string(other),
                Err(_) => continue,
            },
            other => wrap_not_string(other.take()),
        };
        *v = parsed;
    }
}

fn wrap_not_string(v: Value) -> Value {
    let mut m = Map::new();
    m.insert("<bukan-string>".into(), v);
    Value::Object(m)
}

/// Masker tahap 2 (lihat dokumentasi modul).
pub fn mask(doc: &mut Value, side: &SideNorm) -> Result<(), NormalizeError> {
    let p = patterns()?;
    mask_calc_time(doc)?;
    let mut v2_exception = false;
    if let Some(Value::Object(body)) = doc.get_mut("body") {
        if let Some(exc) = body.get_mut("exc") {
            *exc = Value::String("<EXC>".into());
        }
        // v2 (`utils/response.py: report_error`): `errors[0].exception` = traceback penuh (DEV-1).
        if let Some(Value::Array(errors)) = body.get_mut("errors") {
            for e in errors.iter_mut().filter_map(Value::as_object_mut) {
                if let Some(x) = e.get_mut("exception") {
                    *x = Value::String("<EXC>".into());
                    v2_exception = true;
                }
            }
        }
        if let Some(Value::Array(items)) = body.get_mut("_debug_messages") {
            for it in items.iter_mut() {
                mask_exec_time(it, p);
            }
        }
        if let Some(Value::Array(items)) = body.get_mut("debug") {
            for it in items.iter_mut().filter_map(Value::as_object_mut) {
                if let Some(m) = it.get_mut("message") {
                    mask_exec_time(m, p);
                }
            }
        }
    }
    // traceback_html (www.md 7.2): isi traceback ErrorPage, padanan masker `exc`.
    for root in ["raw", "body"] {
        if let Some(Value::String(s)) = doc.get_mut(root)
            && p.traceback_html.is_match(s)
        {
            *s = p
                .traceback_html
                .replace_all(s, format!("${{1}}{TRACEBACK_PH}${{2}}").as_str())
                .into_owned();
        }
    }
    if let Some(Value::String(raw)) = doc.get_mut("raw") {
        let r = p.exc_raw.replace_all(raw, r#""exc":"<EXC>""#);
        let r = p.exc_id_raw.replace_all(&r, "${1}<EXC_ID>");
        let mut r = p.exec_time.replace_all(&r, EXEC_TIME_PH).into_owned();
        if v2_exception {
            r = replace_raw_strings(&r, is_v2_exception, "\"<EXC>\"");
        }
        *raw = r;
    }
    mask_value(doc, side);
    Ok(())
}

/// `calc_time` zxcvbn (M5-D18 h, S6): `frappe/core/doctype/user/user.py:test_password_strength` mengembalikan
/// `result['calc_time'] = datetime.now() - start` (`zxcvbn/__init__.py:zxcvbn`), diserialkan
/// `utils/data.py:format_timedelta` (`H:MM:SS[.ffffff]`, detik `format(x, "02")`, bisa `9e-05`). Nilai waktu hitung itu
/// menjadi [`CALC_TIME_PH`] di `body.message`/`body.data` dan `raw`; key lain hasil zxcvbn tetap dibandingkan persis.
const CALC_TIME_RE: &str = r"^\d+:\d{2}:\d+(?:\.\d+)?(?:e-\d+)?$";
const CALC_TIME_RAW_RE: &str = r#"("calc_time":\s?")\d+:\d{2}:\d+(?:\.\d+)?(?:e-\d+)?(")"#;
pub const CALC_TIME_PH: &str = "<CALC_TIME>";

fn mask_calc_time(doc: &mut Value) -> Result<(), NormalizeError> {
    static RE: OnceLock<(Regex, Regex)> = OnceLock::new();
    let (value_re, raw_re) = match RE.get() {
        Some(r) => r,
        None => {
            let r = (Regex::new(CALC_TIME_RE)?, Regex::new(CALC_TIME_RAW_RE)?);
            RE.get_or_init(|| r)
        }
    };
    if let Some(Value::Object(body)) = doc.get_mut("body") {
        for key in ["message", "data"] {
            if let Some(Value::Object(result)) = body.get_mut(key)
                && let Some(Value::String(s)) = result.get_mut("calc_time")
                && value_re.is_match(s)
            {
                *s = CALC_TIME_PH.into();
            }
        }
    }
    if let Some(Value::String(raw)) = doc.get_mut("raw")
        && raw_re.is_match(raw)
    {
        *raw = raw_re
            .replace_all(raw, format!("${{1}}{CALC_TIME_PH}${{2}}").as_str())
            .into_owned();
    }
    Ok(())
}

fn mask_exec_time(v: &mut Value, p: &Patterns) {
    if let Value::String(s) = v
        && p.exec_time.is_match(s)
    {
        *s = p.exec_time.replace_all(s, EXEC_TIME_PH).into_owned();
    }
}

/// Segmen path saat memindai teks JSON mentah.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RawSeg<'a> {
    Key(&'a str),
    Index,
}

fn is_v2_exception(path: &[RawSeg<'_>]) -> bool {
    matches!(
        path,
        [
            RawSeg::Key("errors"),
            RawSeg::Index,
            RawSeg::Key("exception")
        ]
    )
}

enum Frame<'a> {
    Obj {
        key: Option<&'a str>,
        want_key: bool,
    },
    Arr,
}

/// Ganti setiap nilai string di teks JSON `raw` yang path-nya memenuhi `hit` dengan `with`, tanpa
/// menyentuh byte lain (urutan key, spasi, escape tetap). Pemindai minimal: hanya struktur dan
/// string; key dibandingkan sebagai teks mentah (tanpa membuka escape).
fn replace_raw_strings(raw: &str, hit: impl Fn(&[RawSeg<'_>]) -> bool, with: &str) -> String {
    let b = raw.as_bytes();
    let mut stack: Vec<Frame<'_>> = Vec::new();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'{' => stack.push(Frame::Obj {
                key: None,
                want_key: true,
            }),
            b'[' => stack.push(Frame::Arr),
            b'}' | b']' => {
                stack.pop();
            }
            b',' => {
                if let Some(Frame::Obj { want_key, .. }) = stack.last_mut() {
                    *want_key = true;
                }
            }
            b'"' => {
                let mut j = i + 1;
                while j < b.len() && b[j] != b'"' {
                    j += if b[j] == b'\\' { 2 } else { 1 };
                }
                let end = (j + 1).min(b.len());
                match stack.last_mut() {
                    Some(Frame::Obj { key, want_key }) if *want_key => {
                        *key = raw.get(i + 1..j.min(b.len()));
                        *want_key = false;
                    }
                    _ => {
                        let path: Vec<RawSeg<'_>> = stack
                            .iter()
                            .map(|f| match f {
                                Frame::Obj { key, .. } => RawSeg::Key(key.unwrap_or_default()),
                                Frame::Arr => RawSeg::Index,
                            })
                            .collect();
                        if hit(&path) {
                            spans.push((i, end));
                        }
                    }
                }
                i = end;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    let mut out = String::with_capacity(raw.len());
    let mut last = 0;
    for (s, e) in spans {
        out.push_str(&raw[last..s]);
        out.push_str(with);
        last = e;
    }
    out.push_str(&raw[last..]);
    out
}

fn mask_value(v: &mut Value, side: &SideNorm) {
    match v {
        Value::String(s) => {
            if let Some(m) = side.mask_str(s) {
                *s = m;
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| mask_value(x, side)),
        Value::Object(o) => {
            let old = std::mem::take(o);
            for (k, mut x) in old {
                if k == "__frappe_exc_id" {
                    x = Value::String("<EXC_ID>".into());
                } else {
                    mask_value(&mut x, side);
                }
                let k = side.mask_str(&k).unwrap_or(k);
                o.insert(k, x);
            }
        }
        _ => {}
    }
}

/// Token tahap 3 untuk sepasang nilai (respons atau dump tabel) dari kedua sisi.
pub fn normalize_pair(
    a: &mut Value,
    b: &mut Value,
    sa: &mut SideNorm,
    sb: &mut SideNorm,
) -> Result<(), NormalizeError> {
    let p = patterns()?;
    let (mut ra, mut rb) = (HashRule::of(a, sa), HashRule::of(b, sb));
    let (pa, pb) = paired_hashes(a, b, p, (&ra, &rb));
    ra.whole.extend(pa);
    rb.whole.extend(pb);
    let tokens = |v: &Value, rule: &HashRule<'_>| {
        let mut out = IndexMap::new();
        collect(v, p, rule, &mut out);
        out
    };
    let ta = tokens(a, &ra);
    let tb = tokens(b, &rb);
    let shared: HashSet<String> = ta.keys().filter(|k| tb.contains_key(*k)).cloned().collect();
    assign(&ta, &shared, sa);
    assign(&tb, &shared, sb);
    rewrite(a, p, &shared, sa);
    rewrite(b, p, &shared, sb);
    Ok(())
}

/// Pemasangan antarsisi untuk nama hash yang komposisinya tidak membuktikan apa pun: seluruhnya huruf, atau seluruhnya
/// angka.
///
/// `frappe/model/naming.py: make_autoname("hash")` = `(_get_timestamp_prefix() + _generate_random_string(7))[:10]`:
/// tiga karakter awalan waktu (`_get_timestamp_prefix`, lihat [`ReqWindow`]) lalu tujuh karakter base32hex acak
/// seragam (`_generate_random_string`: `b32hexencode(token_bytes(7))[:7]`). Dengan alfabet 10 angka + 22 huruf,
/// nama tanpa angka muncul `(22/32)^10` ≈ 2,4% (7,3% saat awalan waktu kebetulan huruf semua), dan nama seluruhnya
/// angka `(10/32)^10` ≈ 8,9e-6 (3,0e-4 saat awalan angka semua). Bentuk keduanya sama dengan kata biasa
/// (`navigation`) atau angka 10 digit (epoch detik, `_version_number`), jadi hanya dikenali dengan bukti:
///
/// - nilai utuh (`whole_values`, harus memuat huruf) atau sudah dipetakan di langkah sebelumnya;
/// - pasangan di posisi yang sama: untuk string di path yang sama dengan jumlah token yang sama, token `s` di satu
///   sisi dan `t` di posisi yang sama di sisi lain (keduanya bentuk nama 10 karakter dan berbeda) dikenali bersama
///   bila masing-masing punya bukti di sisinya sendiri (berangka-berhuruf, nilai utuh, sudah dipetakan, atau awalan
///   waktunya cocok dengan jendela request langkah itu di sisinya, [`ReqWindow::admits`]) dan paling sedikit salah
///   satunya memuat huruf. Dua angka 10 digit tidak pernah dipasangkan (epoch dan `_version_number` yang berbeda
///   tetap terlihat), dan angka 10 digit hanya dipasangkan bila sudah dipetakan atau awalannya sendiri cocok dengan
///   jendela. Peluang token yang bukan nama lolos bukti waktu = `(lebar jendela + 5) / 32768` per token (≈ 2e-4
///   untuk request 100 ms);
/// - aturan lama yang dipertahankan: token tanpa angka dipasangkan dengan hash berangka-berhuruf di posisi yang sama
///   (tanpa syarat waktu; self-check `desk/savedocs_strip` 8 Desember).
///
/// Kegagalan CI Gerbang 5 yang ditutup (G5-INT-2): `desk/savedocs_errors` langkah 5 (`c6a2beb`, oracle
/// `4818540434` vs Karat `481gk7vrfm` di teks `CharacterLengthExceededError`) dan `write/validate/mandatory` langkah 8
/// (`8e7d349`, `gkmvcetbic` vs `gkmcksvobd` di teks `MandatoryError`, keduanya tanpa angka).
///
/// Nama File (G2, flake gerbang M4-D3): `core/doctype/file/file.py: File.autoname` = `frappe.generate_hash(length=10)`
/// (`utils/__init__.py: generate_hash` = `secrets.token_hex(5)[:10]`), 10 hex acak tanpa awalan waktu, jadi seluruhnya
/// angka dengan peluang `(10/16)^10` ≈ 0,9% per File dan tidak pernah lolos bukti waktu. Aturan sempit
/// [`file_name_pair`]: nilai utuh di key `name` **objek File** ([`is_file_object`] di kedua sisi: `doctype` = `File`,
/// atau key `file_url`/`file_name` sejajar, termasuk baris dbdiff `tabFile`) yang di satu sisi 10 hex berhuruf dan di
/// sisi lain 10 angka dipasangkan (review G2 E-1: dulu berlaku untuk key `name` objek apa pun dan baris tabel apa pun).
/// Sama untuk key `deleted_name` baris Deleted Document File ([`is_deleted_file_row`], G4). Dua angka 10 digit tetap
/// tidak pernah dipasangkan.
fn paired_hashes(
    a: &Value,
    b: &Value,
    p: &Patterns,
    rules: (&HashRule<'_>, &HashRule<'_>),
) -> (HashSet<String>, HashSet<String>) {
    let mut out = (HashSet::new(), HashSet::new());
    pair_walk(a, b, None, false, p, rules, &mut out);
    out
}

/// Objek respons atau baris dbdiff yang mewakili File: `doctype` = `File` (`as_dict`, `get_doc`), atau memuat key
/// `file_url`/`file_name` (respons `upload_file` versi lain, `attachments` docinfo, baris `tabFile`).
fn is_file_object(o: &serde_json::Map<String, Value>) -> bool {
    o.get("doctype").and_then(Value::as_str) == Some("File")
        || o.contains_key("file_url")
        || o.contains_key("file_name")
}

/// Baris Deleted Document untuk File (`model/delete_doc.py:add_to_deleted_document`: `deleted_doctype` = `File`,
/// `deleted_name` = nama File, `data` = `doc.as_json()`). File yang sudah dihapus hanya tersisa di sini, jadi nama File
/// seluruhnya angka (0,9% per File) tidak bisa dipasangkan lewat baris `tabFile` (gladi resik G4 `20261212T164134Z`:
/// dbdiff penuh segmen sebelum `write/lifecycle/review_shadow_single_submit`, Karat `6084204046`).
fn is_deleted_file_row(o: &serde_json::Map<String, Value>) -> bool {
    o.get("deleted_doctype").and_then(Value::as_str) == Some("File")
}

/// Nama File `generate_hash(length=10)` sebagai nilai utuh key `name` objek File (`file_ctx`, lihat
/// [`paired_hashes`]): `x` dan `y` berbeda, keduanya tepat 10 hex huruf kecil, salah satu berhuruf dan yang lain
/// seluruhnya angka. Pasangan dua angka, dua berhuruf (sudah ditangani aturan lain), key lain, objek bukan File,
/// panjang lain, atau huruf di luar `a-f` bukan bukti.
fn file_name_pair(file_ctx: bool, key: Option<&str>, x: &str, y: &str) -> bool {
    let hex10 = |w: &str| {
        w.len() == 10
            && w.bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    };
    let digits = |w: &str| w.bytes().all(|c| c.is_ascii_digit());
    file_ctx && key == Some("name") && x != y && hex10(x) && hex10(y) && (digits(x) != digits(y))
}

/// Nilai parameter `fid` di URL dalam teks (`?fid=` atau `&fid=`, lalu `[0-9a-z]+`): `core/doctype/file/file.py:
/// File.unique_url` = `quote(file_url) + "?" + urlencode({"fid": self.name})` untuk berkas privat. Nama File
/// `generate_hash(length=10)` seluruhnya angka (±0,9% per File) yang hanya muncul di sini dipasangkan lewat
/// [`file_name_pair`] (gladi resik G4 `20261212T182029Z`: `write/file/text_editor_dataurl` langkah 3, oracle
/// `?fid=3943672559`).
fn fid_values(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(i) = rest.find("fid=") {
        let before = rest[..i].chars().next_back();
        let tail = &rest[i + 4..];
        let end = tail
            .find(|c: char| !(c.is_ascii_digit() || c.is_ascii_lowercase()))
            .unwrap_or(tail.len());
        if matches!(before, Some('?' | '&')) && end > 0 {
            out.push(&tail[..end]);
        }
        rest = &tail[end..];
    }
    out
}

/// Bukti `w` di sisinya sendiri untuk pemasangan: sudah dikenali, atau awalan waktunya cocok dengan jendela.
fn evident(rule: &HashRule<'_>, w: &str) -> bool {
    rule.is_hash(w) || rule.timed(w)
}

/// `file_ctx`: objek induk kedua sisi adalah File ([`is_file_object`]); hanya berlaku untuk key langsung objek itu.
#[allow(clippy::too_many_arguments)]
fn pair_walk(
    a: &Value,
    b: &Value,
    key: Option<&str>,
    file_ctx: bool,
    p: &Patterns,
    rules: (&HashRule<'_>, &HashRule<'_>),
    out: &mut (HashSet<String>, HashSet<String>),
) {
    let (ra, rb) = rules;
    match (a, b) {
        (Value::String(x), Value::String(y)) if file_name_pair(file_ctx, key, x, y) => {
            out.0.insert(x.clone());
            out.1.insert(y.clone());
        }
        (Value::String(x), Value::String(y)) if x != y => {
            // `File.unique_url` (`file_url?fid=<nama File>`) di teks, mis. HTML Text Editor sesudah
            // `extract_images_from_html`: nama File di sana muncul sebelum objek File-nya terlihat.
            let (fx, fy) = (fid_values(x), fid_values(y));
            if fx.len() == fy.len() {
                for (s, t) in fx.into_iter().zip(fy) {
                    if file_name_pair(true, Some("name"), s, t) {
                        out.0.insert(s.to_owned());
                        out.1.insert(t.to_owned());
                    }
                }
            }
            let tx: Vec<&str> = p.token.find_iter(x).map(|m| m.as_str()).collect();
            let ty: Vec<&str> = p.token.find_iter(y).map(|m| m.as_str()).collect();
            if tx.len() != ty.len() {
                return;
            }
            for (s, t) in tx.into_iter().zip(ty) {
                if s == t {
                    continue;
                }
                // Aturan lama: tanpa angka di satu sisi, berangka-berhuruf di sisi lain.
                if is_hash_like(s) && is_hash_like(t) {
                    match (is_hash_like_embedded(s), is_hash_like_embedded(t)) {
                        (true, false) => {
                            out.1.insert(t.to_owned());
                        }
                        (false, true) => {
                            out.0.insert(s.to_owned());
                        }
                        _ => {}
                    }
                }
                // Bukti struktur di kedua sisi (K29).
                let letter = |w: &str| w.bytes().any(|c| c.is_ascii_lowercase());
                if is_name10_shape(s)
                    && is_name10_shape(t)
                    && (letter(s) || letter(t))
                    && evident(ra, s)
                    && evident(rb, t)
                {
                    out.0.insert(s.to_owned());
                    out.1.insert(t.to_owned());
                }
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            for (v, w) in x.iter().zip(y) {
                pair_walk(v, w, None, false, p, rules, out);
            }
        }
        (Value::Object(x), Value::Object(y)) => {
            let file_ctx = is_file_object(x) && is_file_object(y);
            let deleted_file = is_deleted_file_row(x) && is_deleted_file_row(y);
            for (k, v) in x {
                if let Some(w) = y.get(k) {
                    // Baris Deleted Document File: `deleted_name` adalah nama File itu, diperlakukan seperti key
                    // `name` objek File ([`is_deleted_file_row`]).
                    if deleted_file && k == "deleted_name" {
                        pair_walk(v, w, Some("name"), true, p, rules, out);
                    } else {
                        pair_walk(v, w, Some(k), file_ctx, p, rules, out);
                    }
                }
            }
        }
        _ => {}
    }
}

fn scan(s: &str, p: &Patterns, rule: &HashRule<'_>, out: &mut IndexMap<String, Kind>) {
    for c in p.token.captures_iter(s) {
        let (tok, kind) = if let Some(m) = c.name("ts") {
            (m.as_str(), Kind::Ts)
        } else if let Some(m) = c.name("http") {
            (m.as_str(), Kind::Http)
        } else if let Some(m) = c.name("word").filter(|m| rule.is_hash(m.as_str())) {
            (m.as_str(), Kind::Hash)
        } else {
            continue;
        };
        if !out.contains_key(tok) {
            out.insert(tok.to_owned(), kind);
        }
    }
}

/// Walk kanonik: key objek terurut, array berurutan.
fn collect(v: &Value, p: &Patterns, rule: &HashRule<'_>, out: &mut IndexMap<String, Kind>) {
    match v {
        Value::String(s) => scan(s, p, rule, out),
        Value::Array(a) => a.iter().for_each(|x| collect(x, p, rule, out)),
        Value::Object(o) => {
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort();
            for k in keys {
                scan(k, p, rule, out);
                if let Some(x) = o.get(k) {
                    collect(x, p, rule, out);
                }
            }
        }
        _ => {}
    }
}

fn assign(tokens: &IndexMap<String, Kind>, shared: &HashSet<String>, side: &mut SideNorm) {
    for (tok, kind) in tokens {
        if shared.contains(tok) {
            continue;
        }
        match kind {
            Kind::Hash => {
                side.hash_ph(tok);
            }
            Kind::Ts => {
                side.ts_ph(tok);
            }
            Kind::Http => {}
        }
    }
}

fn rewrite_str(s: &str, p: &Patterns, shared: &HashSet<String>, side: &mut SideNorm) -> String {
    p.token
        .replace_all(s, |c: &Captures| {
            let whole = &c[0];
            if shared.contains(whole) {
                return whole.to_owned();
            }
            if c.name("ts").is_some() {
                side.ts_ph(whole)
            } else if c.name("http").is_some() {
                "<HTTPDATE>".to_owned()
            } else {
                // Hanya token yang sudah dikenali `assign` (aturan HashRule) yang diganti.
                side.hashes
                    .get(whole)
                    .cloned()
                    .unwrap_or_else(|| whole.to_owned())
            }
        })
        .into_owned()
}

fn rewrite(v: &mut Value, p: &Patterns, shared: &HashSet<String>, side: &mut SideNorm) {
    match v {
        Value::String(s) => *s = rewrite_str(s, p, shared, side),
        Value::Array(a) => a.iter_mut().for_each(|x| rewrite(x, p, shared, side)),
        Value::Object(o) => {
            let old = std::mem::take(o);
            for (k, mut x) in old {
                rewrite(&mut x, p, shared, side);
                o.insert(rewrite_str(&k, p, shared, side), x);
            }
        }
        _ => {}
    }
}

/// Urutkan array di path `unordered` (dibandingkan sebagai multiset). `[*]` menjangkau semua
/// elemen/nilai di tingkat itu.
pub fn sort_unordered(doc: &mut Value, path: &crate::path::ExpectPath) {
    for v in path.get_all_mut(doc) {
        if let Value::Array(a) = v {
            a.sort_by_cached_key(Value::to_string);
        }
    }
}

/// `unordered_keys`: urutkan key setiap objek di path, sehingga urutan key-nya tidak ikut
/// dibandingkan (key berasal dari `set` Python, M2-D11). Tidak rekursif: objek di bawahnya tetap
/// dibandingkan berurutan kecuali disebut sendiri. Mengembalikan jumlah kecocokan yang berupa array
/// (hampir pasti `[*]` terlupa, mis. `body.data` untuk `body.data[*]`).
pub fn sort_keys_at(doc: &mut Value, path: &crate::path::ExpectPath) -> usize {
    let mut arrays = 0;
    for v in path.get_all_mut(doc) {
        match v {
            Value::Object(o) => o.sort_keys(),
            Value::Array(_) => arrays += 1,
            _ => {}
        }
    }
    arrays
}

/// Semua placeholder `<Hn>`/`<TSn…>`/`<Sn>` di teks (untuk legenda).
pub fn placeholders_in(text: &str) -> IndexSet<String> {
    let mut out = IndexSet::new();
    let mut rest = text;
    while let Some(i) = rest.find('<') {
        let tail = &rest[i..];
        let Some(end) = tail.find('>') else { break };
        let ph = &tail[..=end];
        let inner = &ph[1..ph.len() - 1];
        let is_ph = inner
            .strip_prefix("TS")
            .or_else(|| inner.strip_prefix('H'))
            .or_else(|| inner.strip_prefix('S'))
            .is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit()));
        if is_ph {
            out.insert(ph.to_owned());
        }
        rest = &tail[1..];
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    fn hdrs(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect()
    }

    fn full(a: (u16, &[(&str, &str)], &str), b: (u16, &[(&str, &str)], &str)) -> (Value, Value) {
        let mut sa = SideNorm::new("oracle.localhost", "http://oracle.localhost:8020");
        let mut sb = SideNorm::new("karat.localhost", "http://karat.localhost:8022");
        let mut da = build_doc(a.0, &hdrs(a.1), a.2.as_bytes(), json!({})).unwrap();
        let mut db = build_doc(b.0, &hdrs(b.1), b.2.as_bytes(), json!({})).unwrap();
        mask(&mut da, &sa).unwrap();
        mask(&mut db, &sb).unwrap();
        normalize_pair(&mut da, &mut db, &mut sa, &mut sb).unwrap();
        (da, db)
    }

    const CT: (&str, &str) = ("Content-Type", "application/json");

    /// M5-D18 h (S6): `calc_time` zxcvbn disamarkan di body dan raw (orjson dan fallback `json.dumps`); nilai lain
    /// tetap berbeda, dan key `calc_time` di luar hasil method tidak disentuh.
    #[test]
    fn calc_time_zxcvbn_disamarkan() {
        let a = r#"{"message":{"guesses":716.0,"calc_time":"0:00:0.000202","score":0}}"#;
        let b = r#"{"message": {"guesses": 716.0, "calc_time": "0:00:9e-05", "score": 0}}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], b));
        assert_eq!(da["body"]["message"]["calc_time"], json!(CALC_TIME_PH));
        assert_eq!(da["body"], db["body"]);
        assert!(
            da["raw"]
                .as_str()
                .unwrap()
                .contains(r#""calc_time":"<CALC_TIME>""#)
        );
        assert!(
            db["raw"]
                .as_str()
                .unwrap()
                .contains(r#""calc_time": "<CALC_TIME>""#)
        );
        let c = r#"{"message":{"guesses":717.0,"calc_time":"0:00:0.1","score":0}}"#;
        let (dc, _) = full((200, &[CT], c), (200, &[CT], a));
        assert_ne!(dc["body"], da["body"]);
        let d = r#"{"calc_time":"0:00:01","message":{"calc_time":"bukan waktu"}}"#;
        let (dd, _) = full((200, &[CT], d), (200, &[CT], d));
        assert_eq!(dd["body"]["calc_time"], json!("0:00:01"));
        assert_eq!(dd["body"]["message"]["calc_time"], json!("bukan waktu"));
    }

    #[test]
    fn desk_boot_dinormalisasi() {
        let html = "<script>\n\t\t\tfrappe.boot = {\"user\":{\"name\":\"Administrator\",\"recent\":\"null\"},\"sitename\":\"oracle.localhost\",\"change_log\":[],\"metadata_version\":\"886cdfd5975a32d7b129ecb526db587a5c5cb0fe0f5eeea082124908\",\"from_cache\":1,\"x\":0.0};\n\t\t\tfrappe._messages = frappe.boot[\"__messages\"];</script>";
        let (boot, shell) = desk_boot(html).unwrap();
        assert_eq!(
            boot,
            json!({"user": {"name": "Administrator"}, "sitename": "oracle.localhost",
                   "metadata_version": "<METADATA_VERSION>", "x": 0.0})
        );
        assert_eq!(
            shell,
            "<script>\n\t\t\tfrappe.boot = <BOOT>;\n\t\t\tfrappe._messages = frappe.boot[\"__messages\"];</script>"
        );
        assert!(desk_boot("<html>tanpa boot</html>").is_none());
        // Dokumen HTML /desk punya akar boot dan shell; host sisi tersamarkan di sitename.
        let (da, db) = full(
            (200, &[("Content-Type", "text/html; charset=utf-8")], html),
            (
                200,
                &[("Content-Type", "text/html; charset=utf-8")],
                &html.replace("oracle.localhost", "karat.localhost"),
            ),
        );
        assert_eq!(da["boot"], db["boot"]);
        assert_eq!(da["boot"]["sitename"], json!("<HOST>"));
        assert_eq!(da["shell"], db["shell"]);
    }

    #[test]
    fn hash_like_rules() {
        assert!(is_hash_like("d6135g609s"));
        assert!(is_hash_like("rd288apio2"));
        assert!(!is_hash_like("1796609268")); // epoch 10 digit
        assert!(!is_hash_like("kt-simple-"));
        assert!(!is_hash_like("abcdefghiw")); // w di luar base32hex
        assert!(is_hash_like(&"ab".repeat(28)));
        assert!(!is_hash_like(&"AB".repeat(28)));
    }

    #[test]
    fn insert_response_normalizes_name_and_timestamps() {
        let a = r#"{"docs":[{"name":"d6135g609s","creation":"2026-12-07 11:39:21.778023","modified":"2026-12-07 11:39:21.778023","title":"t","localname":"new-kt-simple-1"}]}"#;
        let b = r#"{"docs":[{"name":"e0snaj39kt","creation":"2026-12-07 11:39:22.000001","modified":"2026-12-07 11:39:22.000001","title":"t","localname":"new-kt-simple-1"}]}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], b));
        assert_eq!(da["body"], db["body"]);
        assert_eq!(da["body"]["docs"][0]["name"], "<H1>");
        assert_eq!(da["body"]["docs"][0]["creation"], "<TS1>");
        assert_eq!(da["body"]["docs"][0]["modified"], "<TS1>");
    }

    #[test]
    fn creation_modified_relation_is_kept() {
        // Karat yang salah membuat creation != modified pada insert harus tertangkap.
        let a = r#"{"c":"2026-12-07 11:39:21.778023","m":"2026-12-07 11:39:21.778023"}"#;
        let b = r#"{"c":"2026-12-07 11:39:22.000001","m":"2026-12-07 11:39:22.000002"}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], b));
        assert_ne!(da["body"], db["body"]);
    }

    #[test]
    fn precision_shape_is_visible() {
        let a = r#"{"m":"2026-12-07 11:39:21.778023"}"#;
        let b = r#"{"m":"2026-12-07 11:39:21"}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], b));
        assert_eq!(da["body"]["m"], "<TS1>");
        assert_eq!(db["body"]["m"], "<TS1:s>");
    }

    #[test]
    fn shared_tokens_stay_literal() {
        let a = r#"{"fields":[{"name":"rd288apio2"}],"seed":"2026-12-07 07:49:49.081963"}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], a));
        assert_eq!(da["body"]["fields"][0]["name"], "rd288apio2");
        assert_eq!(da["body"]["seed"], "2026-12-07 07:49:49.081963");
        assert_eq!(da, db);
    }

    #[test]
    fn different_snapshot_value_is_not_hidden() {
        // Nilai shared tetap literal, jadi DocField yang hilang di satu sisi terlihat.
        let a = r#"{"f":["rd288apio2","rd2qjuijg3"]}"#;
        let b = r#"{"f":["rd288apio2"]}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], b));
        assert_eq!(da["body"]["f"], json!(["rd288apio2", "<H1>"]));
        assert_eq!(db["body"]["f"], json!(["rd288apio2"]));
    }

    #[test]
    fn server_messages_exc_and_exc_id() {
        let msg = r#"{"exception":"frappe.exceptions.MandatoryError: [KT Simple, hq5ojahlv2]: title","exc_type":"MandatoryError","exc":"[\"Traceback...\"]","_server_messages":"[\"{\\\"message\\\":\\\"x\\\",\\\"__frappe_exc_id\\\":\\\"e9845d9a6bcc12d76c376e9533a27ecc9cfaffcc228e11d756e86fc6\\\"}\"]"}"#;
        let msg_b = msg
            .replace("hq5ojahlv2", "aaaaaaaaa1")
            .replace("Traceback...", "lain")
            .replace("e9845d9a6b", "0000000000");
        let (da, db) = full((417, &[CT], msg), (417, &[CT], &msg_b));
        assert_eq!(da["body"], db["body"]);
        assert_eq!(da["raw"], db["raw"]);
        assert_eq!(
            da["body"]["_server_messages"],
            json!([{"message": "x", "__frappe_exc_id": "<EXC_ID>"}])
        );
        assert_eq!(da["body"]["exc"], "<EXC>");
        assert_eq!(
            da["body"]["exception"],
            "frappe.exceptions.MandatoryError: [KT Simple, <H1>]: title"
        );
    }

    #[test]
    fn server_messages_type_change_is_visible() {
        let a = r#"{"_server_messages":"[\"{\\\"m\\\":1}\"]"}"#;
        let b = r#"{"_server_messages":[{"m":1}]}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], b));
        assert_ne!(da["body"], db["body"]);
    }

    #[test]
    fn cookies_sid_expires_host_and_multiset() {
        let a: &[(&str, &str)] = &[
            CT,
            (
                "Set-Cookie",
                "sid=b26bd540eb5dc93077dc1696db5c0495639e3390434e010e5de02eee; Expires=Mon, 14 Dec 2026 07:02:49 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax",
            ),
            (
                "Set-Cookie",
                "user_lang=; Expires=Sun, 06 Dec 2026 05:02:49 GMT; Path=/",
            ),
            (
                "Set-Cookie",
                "full_name=; Expires=Sun, 06 Dec 2026 05:02:49 GMT; Path=/",
            ),
            (
                "WWW-Authenticate",
                "Bearer resource_metadata=\"http://oracle.localhost/.well-known/x\"",
            ),
        ];
        let b: &[(&str, &str)] = &[
            CT,
            (
                "set-cookie",
                "full_name=; Expires=Sun, 06 Dec 2026 05:02:50 GMT; Path=/",
            ),
            (
                "set-cookie",
                "sid=c0ffee40eb5dc93077dc1696db5c0495639e3390434e010e5de02eee; Expires=Mon, 14 Dec 2026 07:02:50 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax",
            ),
            (
                "set-cookie",
                "user_lang=; Expires=Sun, 06 Dec 2026 05:02:50 GMT; Path=/",
            ),
            (
                "www-authenticate",
                "Bearer resource_metadata=\"http://karat.localhost/.well-known/x\"",
            ),
        ];
        let (da, db) = full((200, a, "{}"), (200, b, "{}"));
        assert_eq!(da["headers"], db["headers"]);
        // Diurutkan: full_name, sid, user_lang. Di runner nilai sid sudah jadi <SID> (secret).
        assert_eq!(
            da["headers"]["set-cookie"][1],
            "sid=<H1>; Expires=<HTTPDATE>; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax"
        );
        assert_eq!(
            da["headers"]["www-authenticate"][0],
            "Bearer resource_metadata=\"http://<HOST>/.well-known/x\""
        );
    }

    #[test]
    fn secrets_are_masked_before_tokens() {
        let mut sa = SideNorm::new("h", "http://h");
        sa.add_secret(
            "b26bd540eb5dc93077dc1696db5c0495639e3390434e010e5de02eee",
            "<SID>",
        );
        sa.add_secret("Guest", "<SID>");
        let mut d = build_doc(
            200,
            &hdrs(&[CT]),
            br#"{"x":"sid b26bd540eb5dc93077dc1696db5c0495639e3390434e010e5de02eee","g":"Guest"}"#,
            json!({"sid": "b26bd540eb5dc93077dc1696db5c0495639e3390434e010e5de02eee"}),
        )
        .unwrap();
        mask(&mut d, &sa).unwrap();
        assert_eq!(d["body"]["x"], "sid <SID>");
        assert_eq!(d["body"]["g"], "Guest");
        assert_eq!(d["cookies"]["sid"], "<SID>");
    }

    #[test]
    fn numbering_ignores_key_emission_order() {
        let a = r#"{"a":"d6135g609s","b":"e0snaj39kt"}"#;
        let b = r#"{"b":"vvvvvvvvv2","a":"uuuuuuuuu1"}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], b));
        assert_eq!(da["body"]["a"], db["body"]["a"]);
        assert_eq!(da["body"]["b"], db["body"]["b"]);
        // Urutan key tetap seperti emisi (dibandingkan terpisah oleh diff).
        let keys: Vec<_> = db["body"].as_object().unwrap().keys().collect();
        assert_eq!(keys, ["b", "a"]);
    }

    #[test]
    fn non_json_body_stays_text() {
        let (da, _) = full(
            (
                200,
                &[("Content-Type", "text/html; charset=utf-8")],
                "<p>2026-12-07 01:02:03</p>",
            ),
            (200, &[("Content-Type", "text/html")], "<p>x</p>"),
        );
        assert_eq!(da["body"], "<p><TS1:s></p>");
    }

    #[test]
    fn words_in_text_are_not_hashes() {
        // "revalidate" dan "navigation" berhuruf a-v, tetapi bukan nama: tidak boleh jadi <Hn>.
        let a: &[(&str, &str)] = &[CT, ("Cache-Control", "no-store,must-revalidate")];
        let b: &[(&str, &str)] = &[CT];
        let (da, _) = full(
            (200, a, r#"{"html":"<nav class=\"navigation\">"}"#),
            (200, b, r#"{"html":"<nav>"}"#),
        );
        assert_eq!(
            da["headers"]["cache-control"][0],
            "no-store,must-revalidate"
        );
        assert_eq!(da["body"]["html"], "<nav class=\"navigation\">");
        assert!(is_hash_like_embedded("d6135g609s"));
        assert!(!is_hash_like_embedded("revalidate"));
    }

    #[test]
    fn digitless_name_is_hash_as_whole_value_and_in_raw() {
        // ~1% nama hash tidak memuat angka; dikenali sebagai nilai utuh, lalu ikut di raw.
        let a = r#"{"name":"abcdefghij","msg":"Saved abcdefghij"}"#;
        let b = r#"{"name":"klmnopqrst","msg":"Saved klmnopqrst"}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], b));
        assert_eq!(da["body"], json!({"name": "<H1>", "msg": "Saved <H1>"}));
        assert_eq!(da["body"], db["body"]);
        assert_eq!(da["raw"], db["raw"]);
    }

    #[test]
    fn allow_header_is_compared_as_set() {
        // werkzeug `MethodNotAllowed`: urutan `Allow` dari `set` Python (DEV-18).
        let a: &[(&str, &str)] = &[
            ("Content-Type", "text/html; charset=utf-8"),
            ("Allow", "GET, POST, HEAD, QUERY"),
        ];
        let b: &[(&str, &str)] = &[
            ("Content-Type", "text/html; charset=utf-8"),
            ("allow", "QUERY, HEAD, GET, POST"),
        ];
        let (da, db) = full((405, a, ""), (405, b, ""));
        assert_eq!(da["headers"]["allow"], json!(["GET, HEAD, POST, QUERY"]));
        assert_eq!(da["headers"], db["headers"]);
        // Isi berbeda dan pemisah berbeda tetap terlihat.
        let c: &[(&str, &str)] = &[("Allow", "GET,HEAD,POST,QUERY")];
        let (_, dc) = full((405, a, ""), (405, c, ""));
        assert_ne!(da["headers"]["allow"], dc["headers"]["allow"]);
        let d: &[(&str, &str)] = &[("Allow", "GET, HEAD, POST")];
        let (_, dd) = full((405, a, ""), (405, d, ""));
        assert_ne!(da["headers"]["allow"], dd["headers"]["allow"]);
    }

    /// Body v2 417 seperti oracle (docs/m2/api.md 5.x, `/api/v2/method/frappe.nope.x`).
    const V2_417: &str = r#"{"errors":[{"type":"ValidationError","exception":"Traceback (most recent call last):\n  File \"apps/frappe/frappe/app.py\", line 120, in application\n    response = frappe.api.handle(request)\n               ^^^^^^^^^^^^^^^^^^^^^^^^^^\nfrappe.exceptions.ValidationError: Failed to get method frappe.nope.x with No module named 'frappe.nope'\n","message":"Failed to get method frappe.nope.x with No module named 'frappe.nope'","as_table":false,"title":"Message","indicator":"red"}],"messages":[{"message":"x","__frappe_exc_id":"e9845d9a6bcc12d76c376e9533a27ecc9cfaffcc228e11d756e86fc6"}]}"#;

    #[test]
    fn v2_errors_exception_is_masked_in_body_and_raw() {
        // Karat (DEV-1) mengirim `Kelas: pesan`, bukan traceback.
        let karat = V2_417.replace(
            r#""exception":"Traceback (most recent call last):\n  File \"apps/frappe/frappe/app.py\", line 120, in application\n    response = frappe.api.handle(request)\n               ^^^^^^^^^^^^^^^^^^^^^^^^^^\nfrappe.exceptions.ValidationError: Failed to get method frappe.nope.x with No module named 'frappe.nope'\n""#,
            r#""exception":"frappe.exceptions.ValidationError: Failed to get method frappe.nope.x with No module named 'frappe.nope'""#,
        );
        assert_ne!(karat, V2_417);
        let (da, db) = full((417, &[CT], V2_417), (417, &[CT], &karat));
        assert_eq!(da["body"]["errors"][0]["exception"], "<EXC>");
        assert_eq!(da["body"], db["body"]);
        assert_eq!(da["raw"], db["raw"]);
        assert!(
            da["raw"].as_str().unwrap().starts_with(
                r#"{"errors":[{"type":"ValidationError","exception":"<EXC>","message":"#
            )
        );
        // Keberadaan tetap dibandingkan: tanpa `exception` (Guest, 404) berbeda.
        let guest = r#"{"errors":[{"type":"ValidationError","message":"m"}]}"#;
        let with =
            r#"{"errors":[{"type":"ValidationError","exception":"Traceback","message":"m"}]}"#;
        let (dg, dw) = full((417, &[CT], guest), (417, &[CT], with));
        assert_ne!(dg["body"], dw["body"]);
        assert_ne!(dg["error_shape"], dw["error_shape"]);
        // v1 `exception` (baris terakhir, Tier A) dan `exception` di luar `errors[*]` tidak disamarkan.
        let v1 = r#"{"exception":"frappe.exceptions.ValidationError: x","exc_type":"ValidationError","data":{"errors":[{"exception":"lain"}]}}"#;
        let (d1, _) = full((417, &[CT], v1), (417, &[CT], v1));
        assert_eq!(
            d1["body"]["exception"],
            "frappe.exceptions.ValidationError: x"
        );
        assert_eq!(d1["raw"], v1);
    }

    #[test]
    fn raw_scanner_tracks_structure_and_escapes() {
        let raw = r#"{"a":"{\"errors\":[","errors" : [ {"exception":"x\"}]","y":"exception"}, 3, {"k":[1],"exception":"z"} ],"exception":"top"}"#;
        let out = replace_raw_strings(raw, is_v2_exception, "\"<EXC>\"");
        assert_eq!(
            out,
            r#"{"a":"{\"errors\":[","errors" : [ {"exception":"<EXC>","y":"exception"}, 3, {"k":[1],"exception":"<EXC>"} ],"exception":"top"}"#
        );
        // Teks bukan JSON / terpotong tidak panik.
        let _ = replace_raw_strings(
            r#"{"errors":[{"exception":"tanpa akhir\"#,
            is_v2_exception,
            "X",
        );
        let _ = replace_raw_strings("\"é\\", is_v2_exception, "X");
    }

    #[test]
    fn execution_time_is_masked_in_debug_logs() {
        // v1 `_debug_messages` (string JSON berisi array string) dan v2 `debug[*].message`.
        let v1a = r#"{"message":[],"_debug_messages":"[\"SELECT `name` FROM `tabKT Simple` LIMIT 20\",\"Execution time: 0.218 ms\"]"}"#;
        let v1b = v1a.replace("0.218", "12.300");
        let (da, db) = full((200, &[CT], v1a), (200, &[CT], &v1b));
        assert_eq!(da["body"], db["body"]);
        assert_eq!(da["raw"], db["raw"]);
        assert_eq!(da["body"]["_debug_messages"][1], "Execution time: <MS>");
        let v2a = r#"{"data":[],"debug":[{"message":"SELECT 1"},{"message":"Execution time: 0.232 ms"}]}"#;
        let v2b = v2a.replace("0.232", "1234.000");
        let (da, db) = full((200, &[CT], v2a), (200, &[CT], &v2b));
        assert_eq!(da["body"], db["body"]);
        assert_eq!(da["body"]["debug"][1]["message"], "Execution time: <MS>");
        assert_eq!(da["error_shape"]["count"]["debug"], 2);
        // Format selain `{:.3f}` upstream tetap terlihat; teks lain di body tidak disentuh.
        let v2c = v2a.replace("0.232", "0.2");
        let (_, dc) = full((200, &[CT], v2a), (200, &[CT], &v2c));
        assert_eq!(dc["body"]["debug"][1]["message"], "Execution time: 0.2 ms");
        let other = r#"{"message":"Execution time: 0.232 ms"}"#;
        let (dm, _) = full((200, &[CT], other), (200, &[CT], other));
        assert_eq!(dm["body"]["message"], "Execution time: 0.232 ms");
    }

    #[test]
    fn error_shape_v1_v2_and_non_json() {
        let v1 = r#"{"exception":"frappe.exceptions.MandatoryError: [KT Simple, hq5ojahlv2]: title","exc_type":"MandatoryError","exc":"[]","_server_messages":"[\"{\\\"message\\\":\\\"x\\\"}\"]"}"#;
        let d = build_doc(417, &hdrs(&[CT]), v1.as_bytes(), json!({})).unwrap();
        assert_eq!(
            d["error_shape"],
            json!({"status": 417, "exc_type": "MandatoryError",
                   "exception": "frappe.exceptions.MandatoryError",
                   "keys": ["exception", "exc_type", "exc", "_server_messages"],
                   "error_keys": null,
                   "count": {"_server_messages": 1, "messages": 0, "errors": 0,
                             "_debug_messages": 0, "debug": 0}})
        );
        let d = build_doc(417, &hdrs(&[CT]), V2_417.as_bytes(), json!({})).unwrap();
        let s = &d["error_shape"];
        assert_eq!(s["exc_type"], "ValidationError");
        assert_eq!(s["exception"], "frappe.exceptions.ValidationError");
        assert_eq!(s["keys"], json!(["errors", "messages"]));
        assert_eq!(
            s["error_keys"],
            json!([
                "type",
                "exception",
                "message",
                "as_table",
                "title",
                "indicator"
            ])
        );
        assert_eq!(s["count"]["errors"], 1);
        assert_eq!(s["count"]["messages"], 1);
        // HTML 405 werkzeug: hanya status.
        let d = build_doc(
            405,
            &hdrs(&[("Content-Type", "text/html; charset=utf-8")]),
            b"<!doctype html>",
            json!({}),
        )
        .unwrap();
        assert_eq!(d["error_shape"]["status"], 405);
        assert_eq!(d["error_shape"]["keys"], Value::Null);
        assert_eq!(d["error_shape"]["count"]["errors"], 0);
        // `_server_messages` yang bukan string JSON: jumlah null (beda tipe terlihat).
        let d = build_doc(
            200,
            &hdrs(&[CT]),
            br#"{"_server_messages":[{"m":1}]}"#,
            json!({}),
        )
        .unwrap();
        assert_eq!(d["error_shape"]["count"]["_server_messages"], Value::Null);
    }

    #[test]
    fn exception_class_from_line_and_traceback() {
        assert_eq!(
            class_of("json.decoder.JSONDecodeError: Expecting value: line 1 column 1 (char 0)"),
            Some("json.decoder.JSONDecodeError".into())
        );
        assert_eq!(class_of("KeyError: '~'"), Some("KeyError".into()));
        assert_eq!(
            class_of("frappe.exceptions.PermissionError"),
            Some("frappe.exceptions.PermissionError".into())
        );
        assert_eq!(
            class_of(r#"MySQLdb.OperationalError: (1054, "Unknown column 'x' in 'SELECT'")"#),
            Some("MySQLdb.OperationalError".into())
        );
        assert_eq!(class_of("Syntax error in query: x"), None);
        assert_eq!(class_of(""), None);
        // Berantai: blok traceback terakhir; pesan multi-baris tidak mengganggu.
        let tb = "Traceback (most recent call last):\n  File \"a.py\", line 1, in f\n    x()\nKeyError: 'a'\n\nDuring handling of the above exception, another exception occurred:\n\nTraceback (most recent call last):\n  File \"b.py\", line 2, in g\n    raise ImportError(m)\nImportError: Module import failed for Nope Doc\nError: No module named 'x'\n";
        assert_eq!(
            exception_line(tb),
            "ImportError: Module import failed for Nope Doc"
        );
        assert_eq!(
            exception_line("frappe.exceptions.ValidationError: a\nb"),
            "frappe.exceptions.ValidationError: a"
        );
        assert_eq!(exception_line(""), "");
    }

    #[test]
    fn unordered_keys_and_wildcard_unordered() {
        use crate::path::ExpectPath;
        let mut a = json!({"body": {"data": [{"b": 1, "a": {"y": 1, "x": 2}}, {"d": 1, "c": 2}], "z": [3, 1]}});
        let mut b = json!({"body": {"data": [{"a": {"y": 1, "x": 2}, "b": 1}, {"c": 2, "d": 1}], "z": [1, 3]}});
        let p = ExpectPath::parse("body.data[*]").unwrap();
        assert_eq!(sort_keys_at(&mut a, &p), 0);
        assert_eq!(sort_keys_at(&mut b, &p), 0);
        assert_eq!(a["body"]["data"], b["body"]["data"]);
        // Tidak rekursif: objek bersarang tetap urutan asli.
        let keys: Vec<_> = a["body"]["data"][0]["a"]
            .as_object()
            .unwrap()
            .keys()
            .collect();
        assert_eq!(keys, ["y", "x"]);
        // Path ke array tanpa [*] dilaporkan.
        assert_eq!(
            sort_keys_at(&mut a, &ExpectPath::parse("body.data").unwrap()),
            1
        );
        sort_unordered(&mut a, &ExpectPath::parse("body.z").unwrap());
        assert_eq!(a["body"]["z"], json!([1, 3]));
        let mut c = json!({"body": {"rows": [{"t": [2, 1]}, {"t": ["b", "a"]}]}});
        sort_unordered(&mut c, &ExpectPath::parse("body.rows[*].t").unwrap());
        assert_eq!(c["body"]["rows"], json!([{"t": [1, 2]}, {"t": ["a", "b"]}]));
    }

    #[test]
    fn digitless_name_in_text_is_paired_with_other_side() {
        // Self-check desk/savedocs_strip 8 Des 2026: nama insert yang gagal hanya muncul di pesan, dan
        // satu sisi kebetulan tanpa angka (`model/naming.py: make_autoname("hash")`).
        let a = r#"{"exception":"frappe.exceptions.MandatoryError: [KT Simple, kpfkal5f34]: title","exc_type":"MandatoryError","n":"d6135g609s"}"#;
        let b = r#"{"exception":"frappe.exceptions.MandatoryError: [KT Simple, kpgovjliik]: title","exc_type":"MandatoryError","n":"e0snaj39kt"}"#;
        let (da, db) = full((417, &[CT], a), (417, &[CT], b));
        assert_eq!(da["body"], db["body"]);
        assert_eq!(da["raw"], db["raw"]);
        assert_eq!(
            db["body"]["exception"],
            "frappe.exceptions.MandatoryError: [KT Simple, <H1>]: title"
        );
        // Kedua sisi tanpa angka: tetap literal (bisa kata biasa), jadi selisih terlihat.
        let c = a.replace("kpfkal5f34", "navigation");
        let d = b.replace("kpgovjliik", "revalidate");
        let (dc, dd) = full((417, &[CT], &c), (417, &[CT], &d));
        assert_ne!(dc["body"]["exception"], dd["body"]["exception"]);
        // Jumlah token berbeda: tidak dipasangkan.
        let e = b.replace("[KT Simple, kpgovjliik]", "[KT Simple, kpgovjliik, x]");
        let (_, de) = full((417, &[CT], a), (417, &[CT], &e));
        assert!(
            de["body"]["exception"]
                .as_str()
                .unwrap()
                .contains("kpgovjliik")
        );
    }

    #[test]
    fn placeholders_found_in_text() {
        let ph = placeholders_in("a <H1> b <TS2:s> <SID> <HTTPDATE> <H12> <S3> <SID_HASH>");
        assert_eq!(
            ph.into_iter().collect::<Vec<_>>(),
            ["<H1>", "<TS2:s>", "<H12>", "<S3>"]
        );
    }

    #[test]
    fn value_masks_respect_word_bounds() {
        let mut s = SideNorm::new("oracle.localhost", "http://oracle.localhost:8020");
        s.add_value_mask("10.0.2.1", "<CLIENT_IP>", Bound::Ip);
        s.add_value_mask("_3e181f3821d6dfc2", "<DB>", Bound::Ident);
        s.add_value_mask("1765180000123401", "<UNIQ>", Bound::None);
        let mut v = json!({
            "ip": "10.0.2.1",
            "ip2": "10.0.2.15",
            "ip3": "via 110.0.2.1 dan 10.0.2.1, juga 10.0.2.1:8000",
            "sess": "{\"session_ip\":\"10.0.2.1\",\"user\":\"Administrator\"}",
            "err": "Table '_3e181f3821d6dfc2.tabKT X' doesn't exist",
            "err2": "for column `_3e181f3821d6dfc2`.`tabKT X`.`d` at row 1",
            "long": "_3e181f3821d6dfc2_x",
            "title": "e2e-1765180000123401-satu",
            "10.0.2.1": 1
        });
        mask_plain(&mut v, &s);
        assert_eq!(v["ip"], "<CLIENT_IP>");
        assert_eq!(v["ip2"], "10.0.2.15");
        assert_eq!(
            v["ip3"],
            "via 110.0.2.1 dan <CLIENT_IP>, juga 10.0.2.1:8000"
        );
        assert_eq!(
            v["sess"],
            "{\"session_ip\":\"<CLIENT_IP>\",\"user\":\"Administrator\"}"
        );
        assert_eq!(v["err"], "Table '<DB>.tabKT X' doesn't exist");
        assert_eq!(v["err2"], "for column `<DB>`.`tabKT X`.`d` at row 1");
        assert_eq!(v["long"], "_3e181f3821d6dfc2_x");
        assert_eq!(v["title"], "e2e-<UNIQ>-satu");
        assert_eq!(v["<CLIENT_IP>"], 1);
    }

    #[test]
    fn sid_and_its_sha256_are_masked() {
        let sid = "b26bd540eb5dc93077dc1696db5c0495639e3390434e010e5de02eee";
        let mut s = SideNorm::new("h", "http://h");
        s.add_sid(sid);
        s.add_sid("Guest");
        // sessions.py: sha256_hash(sid) = hashlib.sha256(sid.encode()).hexdigest()
        let hashed = karat_auth::session::hash_sid(sid);
        assert_eq!(hashed.len(), 64);
        let mut v = json!({"sid": hashed, "cookie": format!("sid={sid}"), "g": "Guest"});
        mask_plain(&mut v, &s);
        assert_eq!(
            v,
            json!({"sid": "<SID_HASH>", "cookie": "sid=<SID>", "g": "Guest"})
        );
    }

    #[test]
    fn volatile_numbers_per_side_in_canonical_order() {
        let re = Regex::new(r"KTS-\d{5}(?:-\d+)?").unwrap();
        let mut a = SideNorm::new("h", "http://h");
        let mut b = SideNorm::new("h", "http://h");
        a.set_volatile(Some(re.clone()));
        b.set_volatile(Some(re));
        // Urutan emisi key berbeda; nomor tetap mengikuti walk kanonik (key terurut).
        let mut da = json!({"z": "KTS-00011", "a": {"name": "KTS-00010", "amended": "KTS-00010-1"},
                            "raw": "{\"name\":\"KTS-00010\"}"});
        let mut db = json!({"a": {"amended": "KTS-00020-1", "name": "KTS-00020"}, "z": "KTS-00021",
                            "raw": "{\"name\":\"KTS-00020\"}"});
        apply_volatile(&mut da, &mut a);
        apply_volatile(&mut db, &mut b);
        assert_eq!(da["a"]["name"], db["a"]["name"]);
        assert_eq!(da["a"]["amended"], "<S1>");
        assert_eq!(da["a"]["name"], "<S2>");
        assert_eq!(da["z"], db["z"]);
        assert_eq!(da["raw"], "{\"name\":\"<S2>\"}");
        assert_eq!(a.raw_of("<S2>"), Some("KTS-00010"));
        // Bertahan antar langkah: nilai yang sama tetap nomornya.
        let mut later = json!({"n": "KTS-00010"});
        apply_volatile(&mut later, &mut a);
        assert_eq!(later["n"], "<S2>");
        // Tanpa regex terpasang (oracle vs Karat): literal.
        let mut plain = SideNorm::new("h", "http://h");
        let mut dp = json!({"n": "KTS-00010"});
        apply_volatile(&mut dp, &mut plain);
        assert_eq!(dp["n"], "KTS-00010");
    }

    #[test]
    fn hashless_replaces_hash_tokens_only() {
        assert_eq!(
            hashless("KT Simple d6135g609s 2026-12-07 11:39:21.778023 qty"),
            "KT Simple <H> 2026-12-07 11:39:21.778023 qty"
        );
        assert_eq!(hashless("KTP-00001"), "KTP-00001");
    }

    // --- K29 / G5-INT-2: nama hash tanpa huruf atau tanpa angka (bukti struktur) ---

    /// Nilai awalan waktu (`_get_timestamp_prefix`) tiga karakter pertama nama, dibaca sebagai base32hex.
    fn prefix_value(name: &str) -> i64 {
        name.bytes()
            .take(3)
            .map(|c| {
                if c.is_ascii_digit() {
                    i64::from(c - b'0')
                } else {
                    i64::from(c - b'a') + 10
                }
            })
            .fold(0, |acc, d| acc * 32 + d)
    }

    /// Desidetik Unix sekitar 11 Desember 2026 yang awalan waktunya sama dengan tiga karakter pertama `name`.
    fn ds_for(name: &str) -> i64 {
        let base: i64 = 17_969_425_360;
        base - base.rem_euclid(32_768) + prefix_value(name)
    }

    /// Jendela request sempit (beberapa ratus milidetik) yang memuat waktu pembuatan `name`.
    fn win(name: &str) -> ReqWindow {
        let d = ds_for(name);
        ReqWindow {
            start_ds: d - 1,
            end_ds: d + 2,
        }
    }

    /// Dua sisi selama satu skenario, langkah demi langkah seperti runner (build_doc, mask, jendela, token).
    struct Pair {
        sa: SideNorm,
        sb: SideNorm,
    }

    impl Pair {
        fn new() -> Self {
            Self {
                sa: SideNorm::new("oracle.localhost", "http://oracle.localhost:8020"),
                sb: SideNorm::new("karat.localhost", "http://karat.localhost:8022"),
            }
        }

        fn step(
            &mut self,
            a: (u16, &str, Option<ReqWindow>),
            b: (u16, &str, Option<ReqWindow>),
        ) -> (Value, Value) {
            let mut da = build_doc(a.0, &hdrs(&[CT]), a.1.as_bytes(), json!({})).unwrap();
            let mut db = build_doc(b.0, &hdrs(&[CT]), b.1.as_bytes(), json!({})).unwrap();
            mask(&mut da, &self.sa).unwrap();
            mask(&mut db, &self.sb).unwrap();
            self.sa.set_window(a.2);
            self.sb.set_window(b.2);
            normalize_pair(&mut da, &mut db, &mut self.sa, &mut self.sb).unwrap();
            self.sa.set_window(None);
            self.sb.set_window(None);
            (da, db)
        }
    }

    /// Respons `CharacterLengthExceededError` savedocs (`model/document.py: throw_length_exceeded_error`,
    /// `reference = f"{doctype} {name}"`) dengan nama dokumen yang gagal disimpan.
    fn length_error(name: &str, label: &str, value: &str, max: u32) -> String {
        let msg = format!(
            "KT Simple {name}: '<strong>{label}</strong>' ({value}) will get truncated, as max characters allowed is {max}"
        );
        let inner = json!({"message": msg, "title": "Value too big", "indicator": "red", "raise_exception": 1,
                           "__frappe_exc_id": "e9845d9a6bcc12d76c376e9533a27ecc9cfaffcc228e11d756e86fc6"})
        .to_string();
        json!({
            "exception": format!("frappe.exceptions.CharacterLengthExceededError: {msg}"),
            "exc_type": "CharacterLengthExceededError",
            "exc": "[\"Traceback...\"]",
            "_server_messages": json!([inner]).to_string(),
        })
        .to_string()
    }

    /// Respons `MandatoryError` `frappe.client.insert` (`model/document.py: _validate_mandatory`,
    /// `"[{doctype}, {name}]: {fields}"`).
    fn mandatory_error(doctype: &str, name: &str, fields: &str) -> String {
        let inner = json!({"message": "Error: Data missing in table <strong>Items</strong>, Row 1",
                           "title": "Message", "indicator": "red", "raise_exception": 1,
                           "__frappe_exc_id": "0d1c4e1d4b7f2c1a9d7f1b2c3d4e5f60718293a4b5c6d7e8f9a0b1c2"})
        .to_string();
        json!({
            "exception": format!("frappe.exceptions.MandatoryError: [{doctype}, {name}]: {fields}"),
            "exc_type": "MandatoryError",
            "exc": "[\"Traceback...\"]",
            "_server_messages": json!([inner]).to_string(),
        })
        .to_string()
    }

    /// Respons `upload_file` (`handler.py: upload_file` -> `File.as_dict`) dengan nama File `generate_hash(10)`.
    fn file_upload(name: &str) -> String {
        json!({"message": {"name": name, "file_name": "e2e-x.txt", "is_private": 1,
                           "file_url": "/private/files/e2e-x.txt", "attached_to_name": null}})
        .to_string()
    }

    /// Flake gerbang G2 (`write/file/upload_limited_private` langkah 3 dan `write/file/zip_unzip` langkah 4, self-check
    /// `--repeat 3`): nama File seluruhnya angka (`9248432372`, `8624689029`) dibandingkan literal, lalu nomor `<Hn>`
    /// langkah berikutnya bergeser. Nilai utuh key `name` 10 hex berhuruf vs 10 angka kini dipasangkan, dan nama itu
    /// tetap tersamar di teks langkah berikutnya.
    #[test]
    fn regresi_g2_nama_file_generate_hash_seluruhnya_angka() {
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (200, &file_upload("06150af581"), None),
            (200, &file_upload("9248432372"), None),
        );
        assert_eq!(a["body"], b["body"]);
        assert_eq!(a["body"]["message"]["name"], "<H1>");
        assert_eq!(pair.sb.raw_of("<H1>"), Some("9248432372"));
        // Sisi angka di kiri juga dipasangkan.
        let (a, b) = pair.step(
            (200, &file_upload("8624689029"), None),
            (200, &file_upload("ddbbf56e11"), None),
        );
        assert_eq!(a["body"], b["body"]);
        assert_eq!(pair.sa.raw_of("<H2>"), Some("8624689029"));
        // Langkah berikutnya: nama hanya di teks pesan izin (sudah dipetakan).
        let perm = |n: &str| {
            json!({"exc_type": "PermissionError",
                   "_error_message": format!("You need the 'read' permission on <strong>File</strong> {n} to perform this action.")})
            .to_string()
        };
        let (a, b) = pair.step(
            (403, &perm("06150af581"), None),
            (403, &perm("9248432372"), None),
        );
        assert_eq!(a["body"], b["body"]);
        assert!(
            a["body"]["_error_message"]
                .as_str()
                .unwrap()
                .contains("File</strong> <H1> to")
        );
    }

    /// Gladi resik G4 (`20261212T164134Z`): File yang sudah dihapus hanya tersisa di baris Deleted Document
    /// (`deleted_doctype` File, `deleted_name`, `data` = JSON dokumen). Karat `6084204046` vs oracle 10 hex berhuruf kini
    /// dipasangkan, termasuk di dalam teks `data`, sehingga nomor `<Hn>` baris dan tabel berikutnya tidak bergeser.
    /// DocType lain tetap literal.
    #[test]
    fn nama_file_seluruhnya_angka_di_deleted_document() {
        let row = |dt: &str, n: &str| {
            json!({"message": [{
                "deleted_doctype": dt,
                "deleted_name": n,
                "data": format!("{{\n \"doctype\": \"{dt}\",\n \"name\": \"{n}\",\n \"old_parent\": null\n}}"),
            }]})
            .to_string()
        };
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (200, &row("File", "06150af581"), None),
            (200, &row("File", "6084204046"), None),
        );
        assert_eq!(a["body"], b["body"]);
        assert_eq!(a["body"]["message"][0]["deleted_name"], "<H1>");
        assert!(
            a["body"]["message"][0]["data"]
                .as_str()
                .unwrap()
                .contains("\"name\": \"<H1>\"")
        );
        assert_eq!(pair.sb.raw_of("<H1>"), Some("6084204046"));
        // Deleted Document DocType lain: tetap literal dan berbeda.
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (200, &row("Kontak Telepon", "0a1b2c3d4e"), None),
            (200, &row("Kontak Telepon", "0812345678"), None),
        );
        assert_ne!(a["body"], b["body"]);
        assert_eq!(b["body"]["message"][0]["deleted_name"], "0812345678");
        // Dua angka 10 digit di baris File tetap tidak dipasangkan.
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (200, &row("File", "1765180000"), None),
            (200, &row("File", "1765180001"), None),
        );
        assert_ne!(a["body"], b["body"]);
    }

    /// Run penutupan S18b `20261213T030527Z` (`write/report/save_report_admin` langkah 6): nama baris child di JSON
    /// `data` Deleted Document yang seluruhnya huruf di kedua sisi dikenali lewat bukti struktur baris child
    /// (`parent`/`parenttype`/`parentfield`); objek tanpa ketiganya tetap literal.
    #[test]
    fn nama_child_seluruhnya_huruf_di_json_deleted_document() {
        let row = |child: &str, other: &str| {
            let data = serde_json::to_string_pretty(&json!({
                "doctype": "Report",
                "name": "e2e-1-rep",
                "columns": [{"doctype": "Report Column", "name": child, "parent": "e2e-1-rep",
                             "parentfield": "columns", "parenttype": "Report", "fieldname": "title"}],
                "lain": {"name": other, "parent": "e2e-1-rep"},
            }))
            .unwrap();
            json!({"message": [{"deleted_doctype": "Report", "deleted_name": "e2e-1-rep", "data": data}]}).to_string()
        };
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (200, &row("jlipdgsejv", "sama"), None),
            (200, &row("jlkutbqsjt", "sama"), None),
        );
        assert_eq!(a["body"], b["body"]);
        assert!(
            a["body"]["message"][0]["data"]
                .as_str()
                .unwrap()
                .contains("\"name\": \"<H1>\"")
        );
        assert_eq!(pair.sb.raw_of("<H1>"), Some("jlkutbqsjt"));
        // Objek tanpa `parenttype`/`parentfield` bukan baris child: kata 10 huruf yang berbeda tetap literal.
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (200, &row("jlipdgsejv", "navigation"), None),
            (200, &row("jlkutbqsjt", "navigatios"), None),
        );
        assert_ne!(a["body"], b["body"]);
        assert!(
            b["body"]["message"][0]["data"]
                .as_str()
                .unwrap()
                .contains("navigatios")
        );
    }

    /// Gladi resik G4 (`20261212T182029Z`, `write/file/text_editor_dataurl` langkah 3): nama File seluruhnya angka di
    /// `File.unique_url` (`?fid=`) di teks HTML, sebelum objek File-nya terlihat, dipasangkan dengan 10 hex berhuruf
    /// sisi lain dan tetap tersamar di langkah berikutnya. Parameter lain dan dua angka tetap literal.
    #[test]
    fn nama_file_seluruhnya_angka_di_fid_teks() {
        assert_eq!(
            fid_values(
                "<img src=\"/private/files/a.png?fid=3943672559\"><a href=\"/x?a=1&fid=trr65imahm\">"
            ),
            vec!["3943672559", "trr65imahm"]
        );
        assert!(fid_values("nofid=1234567890 pfid=0a1b2c3d4e ?fid=").is_empty());
        let notes = |fid: &str| {
            json!({"data": {"notes": format!("<p>a <img src=\"/private/files/e2e-te2.png?fid={fid}\"> b</p>")}})
                .to_string()
        };
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (200, &notes("3943672559"), None),
            (200, &notes("a733dc4884"), None),
        );
        assert_eq!(a["body"], b["body"]);
        assert_eq!(pair.sa.raw_of("<H1>"), Some("3943672559"));
        let (a, b) = pair.step(
            (200, &file_upload("3943672559"), None),
            (200, &file_upload("a733dc4884"), None),
        );
        assert_eq!(a["body"], b["body"]);
        // Parameter selain fid: literal.
        let other = |v: &str| {
            json!({"data": {"notes": format!("<img src=\"/files/a.png?v={v}\">")}}).to_string()
        };
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (200, &other("3943672559"), None),
            (200, &other("a733dc4884"), None),
        );
        assert_ne!(a["body"], b["body"]);
        // Dua angka: literal.
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (200, &notes("3943672559"), None),
            (200, &notes("3943672558"), None),
        );
        assert_ne!(a["body"], b["body"]);
    }

    /// Review G2 E-1: aturan nama File hanya untuk objek File. Objek ber-key `name` milik DocType lain (repro reviewer:
    /// `Kontak Telepon`, oracle 10 angka vs Karat 10 hex) tetap literal dan berbeda, juga di langkah berikutnya; objek
    /// ber-`doctype` File atau ber-`file_url`/`file_name` sejajar tetap dipasangkan.
    #[test]
    fn nama_file_hanya_untuk_objek_file() {
        assert!(!file_name_pair(
            false,
            Some("name"),
            "0812345678",
            "0a1b2c3d4e"
        ));
        let obj = |name: &str, extra: Value| {
            let mut m = json!({"name": name});
            if let (Value::Object(m), Value::Object(e)) = (&mut m, extra) {
                m.extend(e);
            }
            json!({"message": [m]}).to_string()
        };
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (
                200,
                &obj("0812345678", json!({"doctype": "Kontak Telepon"})),
                None,
            ),
            (
                200,
                &obj("0a1b2c3d4e", json!({"doctype": "Kontak Telepon"})),
                None,
            ),
        );
        assert_ne!(a["body"], b["body"]);
        assert_eq!(a["body"]["message"][0]["name"], "0812345678");
        // Kontrol reviewer: nilai yang sama di key `title` langkah berikutnya tetap berbeda (tidak ada pemetaan).
        let (a, b) = pair.step(
            (
                200,
                &json!({"message": [{"title": "0812345678"}]}).to_string(),
                None,
            ),
            (
                200,
                &json!({"message": [{"title": "0a1b2c3d4e"}]}).to_string(),
                None,
            ),
        );
        assert_ne!(a["body"], b["body"]);
        // Objek tanpa doctype dan tanpa key berkas: literal.
        let (a, b) = pair.step(
            (200, &obj("5550001112", json!({})), None),
            (200, &obj("5a5b001112", json!({})), None),
        );
        assert_ne!(a["body"], b["body"]);
        for extra in [
            json!({"doctype": "File"}),
            json!({"file_url": "/files/e2e-x.txt"}),
            json!({"file_name": "e2e-x.txt"}),
        ] {
            let mut pair = Pair::new();
            let (a, b) = pair.step(
                (200, &obj("9248432372", extra.clone()), None),
                (200, &obj("06150af581", extra.clone()), None),
            );
            assert_eq!(a["body"], b["body"], "{extra}");
        }
    }

    /// Batas aturan nama File: dua angka 10 digit, key selain `name`, huruf di luar hex, panjang lain, dan nilai di
    /// dalam teks tetap literal (beda tetap terlihat).
    #[test]
    fn nama_file_generate_hash_negatif() {
        assert!(file_name_pair(
            true,
            Some("name"),
            "06150af581",
            "9248432372"
        ));
        assert!(file_name_pair(
            true,
            Some("name"),
            "9248432372",
            "06150af581"
        ));
        assert!(
            !file_name_pair(true, Some("name"), "1765180000", "1765180001"),
            "dua angka"
        );
        assert!(
            !file_name_pair(true, Some("modified"), "06150af581", "9248432372"),
            "key lain"
        );
        assert!(
            !file_name_pair(true, None, "06150af581", "9248432372"),
            "elemen array"
        );
        assert!(
            !file_name_pair(true, Some("name"), "06150gv581", "9248432372"),
            "huruf di luar hex"
        );
        assert!(
            !file_name_pair(true, Some("name"), "06150af58", "924843237"),
            "panjang 9"
        );
        assert!(
            !file_name_pair(true, Some("name"), "06150af581", "06150af581"),
            "sama"
        );
        // Epoch 10 digit di key lain vs hash: tetap beda.
        let mut pair = Pair::new();
        let doc = |k: &str, v: &str| json!({"message": {k: v}}).to_string();
        let (a, b) = pair.step(
            (200, &doc("version", "1765180000"), None),
            (200, &doc("version", "06150af581"), None),
        );
        assert_ne!(a["body"], b["body"]);
        // Dua nama seluruhnya angka di key `name`: tidak dipasangkan.
        let (a, b) = pair.step(
            (200, &file_upload("1765180000"), None),
            (200, &file_upload("9248432372"), None),
        );
        assert_ne!(a["body"], b["body"]);
        // Nama angka hanya di teks (belum pernah jadi nilai utuh `name`): tetap literal.
        let text = |n: &str| json!({"message": format!("File {n} dihapus")}).to_string();
        let (a, b) = pair.step(
            (200, &text("06150af581"), None),
            (200, &text("5550001112"), None),
        );
        assert_ne!(a["body"], b["body"]);
    }

    #[test]
    fn regresi_c6a2beb_nama_hash_seluruhnya_angka_di_teks() {
        // CI `20261210T203002Z` (`c6a2beb`), `desk/savedocs_errors` langkah 5 dan 6: nama oracle `4818540434`
        // (awalan waktu `481` + acak `8540434`) dibandingkan literal, lalu nomor `<Hn>` langkah 6 bergeser.
        let mut pair = Pair::new();
        let long = "e2e-difftest-err-panjang-xxxxxxxx";
        let (a5, b5) = pair.step(
            (
                417,
                &length_error("4818540434", "Title", long, 140),
                Some(win("4818540434")),
            ),
            (
                417,
                &length_error("481gk7vrfm", "Title", long, 140),
                Some(win("481gk7vrfm")),
            ),
        );
        assert_eq!(a5["body"], b5["body"]);
        assert_eq!(a5["raw"], b5["raw"]);
        assert!(
            a5["body"]["exception"]
                .as_str()
                .unwrap()
                .contains("KT Simple <H1>: ")
        );
        let (a6, b6) = pair.step(
            (
                417,
                &length_error("481tma4dlo", "Qty", "3000000000", 11),
                Some(win("481tma4dlo")),
            ),
            (
                417,
                &length_error("48159koih9", "Qty", "3000000000", 11),
                Some(win("48159koih9")),
            ),
        );
        assert_eq!(a6["body"], b6["body"]);
        assert_eq!(a6["raw"], b6["raw"]);
        // Nama baru langkah 6 = <H2> di kedua sisi; angka 10 digit yang sama di kedua sisi tetap literal.
        assert_eq!(
            a6["body"]["exception"],
            "frappe.exceptions.CharacterLengthExceededError: KT Simple <H2>: '<strong>Qty</strong>' (3000000000) will get truncated, as max characters allowed is 11"
        );
        assert_eq!(pair.sa.raw_of("<H1>"), Some("4818540434"));
        assert_eq!(pair.sb.raw_of("<H1>"), Some("481gk7vrfm"));
    }

    #[test]
    fn regresi_8e7d349_nama_hash_tanpa_angka_di_teks_kedua_sisi() {
        // CI `20261210T213833Z` (`8e7d349`), `write/validate/mandatory` langkah 8: nama dokumen yang gagal disimpan
        // hanya muncul di teks exception, dan kedua sisi kebetulan tanpa angka (awalan `gkm` + acak huruf semua).
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (
                417,
                &mandatory_error("KT Validate", "gkmvcetbic", "item"),
                Some(win("gkmvcetbic")),
            ),
            (
                417,
                &mandatory_error("KT Validate", "gkmcksvobd", "item"),
                Some(win("gkmcksvobd")),
            ),
        );
        assert_eq!(a["body"], b["body"]);
        assert_eq!(a["raw"], b["raw"]);
        assert_eq!(
            a["body"]["exception"],
            "frappe.exceptions.MandatoryError: [KT Validate, <H1>]: item"
        );
    }

    #[test]
    fn angka_10_digit_berbeda_tetap_terlihat() {
        // Epoch detik, `_version_number`, counter: dua angka 10 digit tidak pernah dipasangkan, walau awalannya
        // (dibaca base32hex) kebetulan cocok dengan jendela request kedua sisi (kasus terburuk).
        for (x, y) in [
            ("1796609268", "1796609269"),
            ("1765180000", "1765180001"),
            ("0000000001", "0000000002"),
        ] {
            let body = |n: &str| {
                json!({"v": n, "msg": format!("version {n} saved"), "e": format!("KT Simple {n}: gagal")})
                    .to_string()
            };
            let mut pair = Pair::new();
            let (a, b) = pair.step((200, &body(x), Some(win(x))), (200, &body(y), Some(win(y))));
            assert_eq!(a["body"]["v"], x);
            assert_eq!(b["body"]["v"], y);
            assert_eq!(a["body"]["msg"], format!("version {x} saved"));
            assert_eq!(b["body"]["e"], format!("KT Simple {y}: gagal"));
            assert_ne!(a["raw"], b["raw"]);
        }
        // Angka vs nama berangka-berhuruf: angka tanpa awalan waktu yang cocok dengan jendelanya tetap literal.
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (
                417,
                &length_error("1796609268", "Title", "x", 140),
                Some(win("481aaaaaa1")),
            ),
            (
                417,
                &length_error("481gk7vrfm", "Title", "x", 140),
                Some(win("481gk7vrfm")),
            ),
        );
        assert_ne!(a["body"]["exception"], b["body"]["exception"]);
        assert!(
            a["body"]["exception"]
                .as_str()
                .unwrap()
                .contains("1796609268")
        );
    }

    #[test]
    fn kata_biasa_tanpa_angka_tetap_terlihat() {
        // `navigation` vs `revalidate` (huruf a-v): awalan waktunya berjauhan (`nav` = 23903, `rev` = 28127 desidetik),
        // jadi tidak mungkin keduanya cocok dengan jendela yang selebar satu request.
        for wa in [None, Some(win("navigation"))] {
            let mut pair = Pair::new();
            let (a, b) = pair.step(
                (
                    417,
                    &mandatory_error("KT Simple", "navigation", "title"),
                    wa,
                ),
                (
                    417,
                    &mandatory_error("KT Simple", "revalidate", "title"),
                    wa,
                ),
            );
            assert_ne!(a["body"]["exception"], b["body"]["exception"]);
        }
        // Kata biasa vs nama baru yang sah: kata tanpa bukti waktu di sisinya tidak dipasangkan.
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (
                417,
                &mandatory_error("KT Validate", "navigation", "item"),
                Some(win("gkmaaaaaaa")),
            ),
            (
                417,
                &mandatory_error("KT Validate", "gkmcksvobd", "item"),
                Some(win("gkmcksvobd")),
            ),
        );
        assert_eq!(
            a["body"]["exception"],
            "frappe.exceptions.MandatoryError: [KT Validate, navigation]: item"
        );
        assert_ne!(a["body"]["exception"], b["body"]["exception"]);
        // Header `must-revalidate` hanya di satu sisi tidak mendapat nomor (tanpa pasangan).
        let mut pair = Pair::new();
        let (a, _) = pair.step(
            (
                200,
                r#"{"html":"<nav class=\"navigation\">"}"#,
                Some(win("navigation")),
            ),
            (200, r#"{"html":"<nav>"}"#, Some(win("navigation"))),
        );
        assert_eq!(a["body"]["html"], "<nav class=\"navigation\">");
    }

    #[test]
    fn pemetaan_tidak_konsisten_antarlangkah_tetap_gagal() {
        // Langkah 1: nama seluruhnya angka (oracle) dan berangka-berhuruf (Karat) → <H1> di kedua sisi.
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (
                200,
                r#"{"docs":[{"name":"4818540434","title":"e2e-x"}]}"#,
                Some(win("4818540434")),
            ),
            (
                200,
                r#"{"docs":[{"name":"481gk7vrfm","title":"e2e-x"}]}"#,
                Some(win("481gk7vrfm")),
            ),
        );
        assert_eq!(a["body"], b["body"]);
        assert_eq!(a["body"]["docs"][0]["name"], "<H1>");
        // Langkah 2: oracle merujuk dokumen langkah 1, Karat merujuk nama lain (baru, tanpa angka, awalan waktu sah).
        let (a, b) = pair.step(
            (
                417,
                &mandatory_error("KT Simple", "4818540434", "title"),
                Some(win("48aaaaaaaa")),
            ),
            (
                417,
                &mandatory_error("KT Simple", "48acksvobd", "title"),
                Some(win("48acksvobd")),
            ),
        );
        assert_eq!(
            a["body"]["exception"],
            "frappe.exceptions.MandatoryError: [KT Simple, <H1>]: title"
        );
        assert_eq!(
            b["body"]["exception"],
            "frappe.exceptions.MandatoryError: [KT Simple, <H2>]: title"
        );
        // Sisi huruf: oracle `gkmvcetbic` (nilai utuh) = <H1>; langkah berikutnya Karat menyebut nama lain.
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (200, r#"{"name":"gkmvcetbic"}"#, Some(win("gkmvcetbic"))),
            (200, r#"{"name":"gkm1ksvobd"}"#, Some(win("gkm1ksvobd"))),
        );
        assert_eq!(a["body"], b["body"]);
        let (a, b) = pair.step(
            (
                417,
                &mandatory_error("KT Validate", "gkmvcetbic", "item"),
                Some(win("gkmaaaaaaa")),
            ),
            (
                417,
                &mandatory_error("KT Validate", "gkmcksvobd", "item"),
                Some(win("gkmcksvobd")),
            ),
        );
        assert_ne!(a["body"]["exception"], b["body"]["exception"]);
    }

    #[test]
    fn beda_urutan_nama_hash_tetap_terlihat() {
        // Dua dokumen per sisi (komposisi angka semua / huruf semua), lalu list dengan urutan berbeda.
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (
                200,
                r#"{"docs":[{"name":"4818540434"},{"name":"gkmvcetbic"}]}"#,
                Some(ReqWindow {
                    start_ds: ds_for("4818540434"),
                    end_ds: ds_for("4818540434") + 1,
                }),
            ),
            (
                200,
                r#"{"docs":[{"name":"481gk7vrfm"},{"name":"gkmcksvobd"}]}"#,
                Some(win("481gk7vrfm")),
            ),
        );
        assert_eq!(a["body"], b["body"]);
        let (a, b) = pair.step(
            (200, r#"{"data":["4818540434","gkmvcetbic"]}"#, None),
            (200, r#"{"data":["gkmcksvobd","481gk7vrfm"]}"#, None),
        );
        assert_eq!(a["body"]["data"], json!(["<H1>", "<H2>"]));
        assert_eq!(b["body"]["data"], json!(["<H2>", "<H1>"]));
        // Nama di teks yang berbeda karena urutan juga terlihat.
        let (a, b) = pair.step(
            (200, r#"{"msg":"4818540434 lalu gkmvcetbic"}"#, None),
            (200, r#"{"msg":"gkmcksvobd lalu 481gk7vrfm"}"#, None),
        );
        assert_ne!(a["body"]["msg"], b["body"]["msg"]);
    }

    #[test]
    fn jendela_request_dan_awalan_waktu() {
        // `_get_timestamp_prefix`: tiga karakter terakhir b32hexencode(5 byte) = 15 bit terbawah desidetik.
        let w = ReqWindow {
            start_ds: 32_768 * 548_383 + 32_766,
            end_ds: 32_768 * 548_383 + 32_769,
        };
        // Melewati batas putaran: 32766, 32767, 0, 1 (ditambah kelonggaran 2).
        assert!(w.admits("vvu0000000")); // 32766
        assert!(w.admits("vvv0000000")); // 32767
        assert!(w.admits("0000000000")); // 0
        assert!(w.admits("0030000000")); // 3 = ujung + kelonggaran
        assert!(!w.admits("0040000000")); // 4
        assert!(!w.admits("vvr0000000")); // 32763
        assert!(!w.admits("abcdefghiw")); // bukan base32hex
        assert!(!w.admits("000000000")); // 9 karakter
        let wide = ReqWindow {
            start_ds: 0,
            end_ds: TS_PREFIX_PERIOD,
        };
        assert!(!wide.admits("4818540434"));
        let reversed = ReqWindow {
            start_ds: 100,
            end_ds: 10,
        };
        assert!(!reversed.admits("0030000000"));
        let t0 = std::time::UNIX_EPOCH + std::time::Duration::from_millis(1_796_942_536_789);
        let t1 = t0 + std::time::Duration::from_millis(250);
        assert_eq!(
            ReqWindow::from_times(t0, t1),
            ReqWindow {
                start_ds: 17_969_425_367,
                end_ds: 17_969_425_370,
            }
        );
    }

    /// SplitMix64: RNG berseed kecil untuk property test (tanpa dependency).
    struct SplitMix(u64);

    impl SplitMix {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }

        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    const B32HEX: &[u8; 32] = b"0123456789abcdefghijklmnopqrstuv";

    /// `frappe/model/naming.py: _get_timestamp_prefix` tanpa `request_part`, ditulis ulang langsung dari upstream:
    /// `b32hexencode((ds % 32**4).to_bytes(5, "big")).decode()[-3:].lower()`.
    fn v16_prefix(ds: i64) -> String {
        let ts = u64::try_from(ds.rem_euclid(32_i64.pow(4))).unwrap();
        // 5 byte = 40 bit = 8 karakter base32hex, dari bit teratas.
        let enc: Vec<u8> = (0..8)
            .map(|i| B32HEX[usize::try_from((ts >> (35 - 5 * i)) & 31).unwrap()])
            .collect();
        String::from_utf8(enc[5..].to_vec()).unwrap()
    }

    /// Kelas komposisi karakter: 0 = acak seragam, 1 = angka saja, 2 = huruf saja.
    fn pick(rng: &mut SplitMix, class: u64) -> u8 {
        match class {
            1 => B32HEX[usize::try_from(rng.below(10)).unwrap()],
            2 => B32HEX[10 + usize::try_from(rng.below(22)).unwrap()],
            _ => B32HEX[usize::try_from(rng.below(32)).unwrap()],
        }
    }

    /// `make_autoname("hash")` v16 = `(_get_timestamp_prefix() + _generate_random_string(7))[:10]`, dengan bagian acak
    /// yang komposisinya dibiaskan supaya nama seluruhnya angka atau seluruhnya huruf sering muncul.
    fn v16_name(rng: &mut SplitMix, ds: i64) -> String {
        let class = rng.below(3);
        let rand7: String = (0..7).map(|_| char::from(pick(rng, class))).collect();
        format!("{}{rand7}", v16_prefix(ds))
            .chars()
            .take(10)
            .collect()
    }

    /// Waktu pembuatan nama (desidetik) yang awalannya dibiaskan: seragam, angka semua, atau huruf semua.
    fn biased_ds(rng: &mut SplitMix) -> i64 {
        let class = rng.below(3);
        let v = (0..3).fold(0_i64, |acc, _| {
            let c = pick(rng, class);
            let d = if c.is_ascii_digit() {
                i64::from(c - b'0')
            } else {
                i64::from(c - b'a') + 10
            };
            acc * 32 + d
        });
        let base: i64 = 17_969_425_360 + i64::try_from(rng.below(1 << 20)).unwrap() * 32_768;
        base - base.rem_euclid(32_768) + v
    }

    #[test]
    fn property_nama_hash_v16_hanya_beda_nama_selalu_sama() {
        let seed = std::env::var("KARAT_NORMALIZE_SEED")
            .ok()
            .and_then(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok())
            .unwrap_or(0x4B29_6735_2023_1211);
        println!("seed property nama hash: {seed:016x} (KARAT_NORMALIZE_SEED)");
        let mut rng = SplitMix(seed);
        let (mut cases, mut both_digit, mut plain_text) = (0, 0, 0);
        for case in 0..4000 {
            // Per langkah: oracle lalu Karat berurutan, nama dibuat di dalam request masing-masing.
            let mut steps = Vec::new();
            for _ in 0..3 {
                let g_o = biased_ds(&mut rng);
                let w_o = ReqWindow {
                    start_ds: g_o - i64::try_from(rng.below(3)).unwrap(),
                    end_ds: g_o + i64::try_from(rng.below(20)).unwrap(),
                };
                let g_k = w_o.end_ds + i64::try_from(rng.below(10)).unwrap();
                let w_k = ReqWindow {
                    start_ds: g_k - i64::try_from(rng.below(3)).unwrap(),
                    end_ds: g_k + i64::try_from(rng.below(10)).unwrap(),
                };
                steps.push((
                    (v16_name(&mut rng, g_o), w_o),
                    (v16_name(&mut rng, g_k), w_k),
                ));
            }
            let digits = |n: &str| n.bytes().all(|c| c.is_ascii_digit());
            let boundary = steps.iter().any(|((o, _), (k, _))| digits(o) && digits(k));
            // Nama yang komposisinya bukan bukti (huruf saja atau angka saja) dan hanya muncul di teks (langkah 1).
            let plain = |n: &str| digits(n) || n.bytes().all(|c| c.is_ascii_lowercase());
            if !boundary && (plain(&steps[0].0.0) || plain(&steps[0].1.0)) {
                plain_text += 1;
            }
            let ctx = format!("seed {seed:016x}, kasus {case}, nama {steps:?}");
            let mut pair = Pair::new();
            let mut all_equal = true;
            let ((n1o, w1o), (n1k, w1k)) = &steps[0];
            let ((n2o, w2o), (n2k, w2k)) = &steps[1];
            let ((n3o, w3o), (n3k, w3k)) = &steps[2];
            // Langkah 1: nama baru hanya di teks (insert gagal).
            let body1 = |n: &str| mandatory_error("KT Validate", n, "item");
            // Langkah 2: insert berhasil, nama sebagai nilai utuh dan di teks.
            let body2 = |n: &str| {
                json!({"docs": [{"name": n, "title": "e2e-x", "doctype": "KT Simple"}],
                       "message": format!("KT Simple {n} tersimpan")})
                .to_string()
            };
            // Langkah 3: nama langkah 2 (sudah dipetakan) dan nama baru langkah 3 di teks.
            let body3 = |known: &str, fresh: &str| {
                json!({"exception": format!("frappe.exceptions.LinkValidationError: KT Simple {known}: {fresh}"),
                       "data": [known]})
                .to_string()
            };
            for (a, b) in [
                pair.step(
                    (417, &body1(n1o), Some(*w1o)),
                    (417, &body1(n1k), Some(*w1k)),
                ),
                pair.step(
                    (200, &body2(n2o), Some(*w2o)),
                    (200, &body2(n2k), Some(*w2k)),
                ),
                pair.step(
                    (417, &body3(n2o, n3o), Some(*w3o)),
                    (417, &body3(n2k, n3k), Some(*w3k)),
                ),
            ] {
                if boundary {
                    all_equal &= a["body"] == b["body"] && a["raw"] == b["raw"];
                } else {
                    assert_eq!(a["body"], b["body"], "{ctx}");
                    assert_eq!(a["raw"], b["raw"], "{ctx}");
                }
            }
            if boundary {
                // Batas yang didokumentasikan: dua nama seluruhnya angka di posisi yang sama tidak dipasangkan.
                both_digit += 1;
                assert!(!all_equal, "{ctx}");
            }
            cases += 1;
        }
        println!(
            "kasus {cases}, nama tanpa bukti komposisi hanya di teks {plain_text}, batas dua-angka {both_digit}"
        );
        assert!(both_digit > 0 && both_digit < cases / 10);
        assert!(plain_text > cases / 4);
    }

    #[test]
    fn property_angka_dan_kata_acak_yang_berbeda_tetap_terlihat() {
        let seed = std::env::var("KARAT_NORMALIZE_SEED")
            .ok()
            .and_then(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok())
            .unwrap_or(0x4B29_6735_2023_1211);
        println!("seed property angka/kata: {seed:016x} (KARAT_NORMALIZE_SEED)");
        let mut rng = SplitMix(seed ^ 0x5555);
        for case in 0..4000 {
            // Dua angka 10 digit berbeda, jendela kedua sisi sengaja memuat awalan masing-masing (kasus terburuk).
            let num = |rng: &mut SplitMix| -> String {
                (0..10).map(|_| char::from(pick(rng, 1))).collect()
            };
            let (x, y) = (num(&mut rng), num(&mut rng));
            if x == y {
                continue;
            }
            let body = |n: &str| json!({"v": n, "t": format!("versi {n} disimpan")}).to_string();
            let mut pair = Pair::new();
            let (a, b) = pair.step(
                (200, &body(&x), Some(win(&x))),
                (200, &body(&y), Some(win(&y))),
            );
            assert_ne!(
                a["body"]["v"], b["body"]["v"],
                "seed {seed:016x}, kasus {case}"
            );
            assert_ne!(
                a["body"]["t"], b["body"]["t"],
                "seed {seed:016x}, kasus {case}"
            );
            // Dua kata huruf a-v berbeda di teks, tanpa bukti waktu di sisinya: tetap literal.
            let word = |rng: &mut SplitMix| -> String {
                (0..10).map(|_| char::from(pick(rng, 2))).collect()
            };
            let (u, v) = (word(&mut rng), word(&mut rng));
            if u == v {
                continue;
            }
            let g = biased_ds(&mut rng);
            let w = Some(ReqWindow {
                start_ds: g,
                end_ds: g + 5,
            });
            let admitted = |s: &str| w.is_some_and(|w| w.admits(s));
            let text = |n: &str| json!({"m": format!("[KT Simple, {n}]: title")}).to_string();
            let mut pair = Pair::new();
            let (a, b) = pair.step((417, &text(&u), w), (417, &text(&v), w));
            if !(admitted(&u) && admitted(&v)) {
                assert_ne!(
                    a["body"]["m"], b["body"]["m"],
                    "seed {seed:016x}, kasus {case}"
                );
            }
        }
    }

    /// H6 (acceptance 5.7): kedalaman dipindai iteratif; string dan escape tidak dihitung.
    #[test]
    fn kedalaman_json_iteratif() {
        assert_eq!(json_depth(r#"{"a":[1,{"b":"[[[{{{"}]}"#), 3);
        assert_eq!(json_depth(r#""\"[[""#), 0);
        assert_eq!(json_depth("[]"), 1);
        assert_eq!(json_depth("12"), 0);
    }

    fn deep_array(n: usize) -> String {
        format!("{}7{}", "[".repeat(n), "]".repeat(n))
    }

    /// H6: body sedalam 300 dan 1.100 tingkat di-parse dan dibandingkan di thread ber-stack besar; lebih dari
    /// [`MAX_JSON_DEPTH`] menjadi string dengan peringatan.
    #[test]
    fn body_dalam_300_dan_1100_tingkat() {
        on_big_stack("uji-h6", || {
            for n in [300, 1_100] {
                let body = deep_array(n);
                // serde bawaan menolak > 128 tingkat; parse_json tidak.
                assert!(serde_json::from_str::<Value>(&body).is_err());
                let v = parse_json(&body).unwrap();
                let mut cur = &v;
                let mut depth = 0;
                while let Value::Array(a) = cur {
                    depth += 1;
                    cur = &a[0];
                }
                assert_eq!((depth, cur), (n, &json!(7)));
                let (doc, warn) =
                    build_doc_checked(200, &hdrs(&[CT]), body.as_bytes(), json!({})).unwrap();
                assert!(warn.is_none(), "{warn:?}");
                assert!(doc["body"].is_array());
                // Kedua sisi melewati normalisasi penuh tanpa luapan stack.
                let (a, b) = full((200, &[CT], &body), (200, &[CT], &body));
                assert_eq!(a["body"], b["body"]);
                let other = deep_array(n).replacen('7', "8", 1);
                let (a, b) = full((200, &[CT], &body), (200, &[CT], &other));
                assert_ne!(a["body"], b["body"]);
            }
            let too_deep = deep_array(MAX_JSON_DEPTH + 1);
            let err = parse_json(&too_deep).unwrap_err();
            assert!(err.contains("melebihi batas 2000"), "{err}");
            let (doc, warn) =
                build_doc_checked(200, &hdrs(&[CT]), too_deep.as_bytes(), json!({})).unwrap();
            assert!(doc["body"].is_string());
            assert!(warn.unwrap().contains("dibandingkan sebagai string"));
            // JSON rusak juga diberi peringatan; Content-Type bukan JSON tidak.
            let (_, warn) = build_doc_checked(200, &hdrs(&[CT]), b"{\"a\":", json!({})).unwrap();
            assert!(warn.is_some());
            let (doc, warn) = build_doc_checked(200, &hdrs(&[CT]), b"", json!({})).unwrap();
            assert!(warn.is_none());
            assert_eq!(doc["body"], json!(""));
            let (_, warn) = build_doc_checked(
                200,
                &hdrs(&[("Content-Type", "text/html")]),
                b"{\"a\":",
                json!({}),
            )
            .unwrap();
            assert!(warn.is_none());
        })
        .unwrap();
    }

    /// H7: ETag nginx file statis (`"<mtime>-<ukuran>"`) dibandingkan bagian ukurannya saja; HTTP-date header
    /// (`Last-Modified`) menjadi `<HTTPDATE>` (pergeserannya dicek runner dengan `ts_tolerance`).
    #[test]
    fn etag_nginx_dan_httpdate_header() {
        let file = |etag: &'static str, lm: &'static str| -> [(&'static str, &'static str); 3] {
            [
                ("Content-Type", "text/plain"),
                ("ETag", etag),
                ("Last-Modified", lm),
            ]
        };
        let a = file("\"6b1b6187-13\"", "Fri, 11 Dec 2026 02:36:15 GMT");
        let b = file("\"6b1b619f-13\"", "Fri, 11 Dec 2026 02:36:39 GMT");
        // Tanpa mask_file_etag (bukan request berkas unggahan, mis. /assets): ETag utuh dibandingkan.
        let (da, db) = full((200, &a, "x"), (200, &b, "x"));
        assert_ne!(da["headers"]["etag"], db["headers"]["etag"]);
        assert!(is_site_file_path("/private/files/a.txt") && is_site_file_path("/files/a b.txt"));
        assert!(!is_site_file_path("/assets/frappe/x.js") && !is_site_file_path("/api/method/x"));
        let full = |a: (u16, &[(&str, &str)], &str), b: (u16, &[(&str, &str)], &str)| {
            let mut sa = SideNorm::new("oracle.localhost", "http://oracle.localhost:8020");
            let mut sb = SideNorm::new("karat.localhost", "http://karat.localhost:8022");
            let mut da = build_doc(a.0, &hdrs(a.1), a.2.as_bytes(), json!({})).unwrap();
            let mut db = build_doc(b.0, &hdrs(b.1), b.2.as_bytes(), json!({})).unwrap();
            for (d, s) in [(&mut da, &sa), (&mut db, &sb)] {
                mask_file_etag(d).unwrap();
                mask(d, s).unwrap();
            }
            normalize_pair(&mut da, &mut db, &mut sa, &mut sb).unwrap();
            (da, db)
        };
        let (da, db) = full((200, &a, "x"), (200, &b, "x"));
        assert_eq!(da["headers"]["etag"], json!(["\"<MTIME>-13\""]));
        assert_eq!(da["headers"]["etag"], db["headers"]["etag"]);
        assert_eq!(da["headers"]["last-modified"], json!(["<HTTPDATE>"]));
        assert_eq!(
            da["headers"]["last-modified"],
            db["headers"]["last-modified"]
        );
        // Ukuran berbeda tetap terlihat; ETag lemah (gzip) mempertahankan `W/`.
        let c = file("W/\"6b1b619f-14\"", "Fri, 11 Dec 2026 02:36:39 GMT");
        let (da, dc) = full((200, &a, "x"), (200, &c, "x"));
        assert_eq!(dc["headers"]["etag"], json!(["W/\"<MTIME>-14\""]));
        assert_ne!(da["headers"]["etag"], dc["headers"]["etag"]);
        // ETag bukan gaya nginx (hash konten Frappe/Werkzeug) tidak disentuh.
        let d = [
            ("Content-Type", "text/plain"),
            ("ETag", "\"5d41402abc4b2a76\""),
        ];
        let (dd, _) = full((200, &d, "x"), (200, &d, "x"));
        assert_eq!(dd["headers"]["etag"], json!(["\"5d41402abc4b2a76\""]));
    }

    /// Normalizer `traceback_html` (www.md 7.2): isi blok traceback ErrorPage disamarkan di `raw` dan `body`,
    /// bagian lain halaman tetap dibandingkan.
    #[test]
    fn traceback_html_disamarkan() {
        let page = |tb: &str, title: &str| {
            format!(
                "<html><h1>{title}</h1><div class=\"error-content hidden\">\n<pre><code>{tb}</code></pre></div></html>"
            )
        };
        let html = [("Content-Type", "text/html; charset=utf-8")];
        let a = page(
            "Traceback (most recent call last):\n  File \"apps/frappe/frappe/app.py\", line 1\nValueError: x",
            "Server Error",
        );
        let b = page("ValueError: x", "Server Error");
        let (da, db) = full((500, &html, &a), (500, &html, &b));
        assert_eq!(da["raw"], db["raw"]);
        assert_eq!(da["body"], db["body"]);
        assert!(
            da["raw"]
                .as_str()
                .unwrap()
                .contains("<pre><code><TRACEBACK></code></pre>")
        );
        let c = page("ValueError: x", "Lain");
        let (da, dc) = full((500, &html, &a), (500, &html, &c));
        assert_ne!(da["raw"], dc["raw"]);
    }
}
