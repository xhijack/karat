//! Key boot yang masih memakai rekaman oracle (`data/boot-administrator.json`, dibuat `scripts/record-boot.sh`),
//! masing-masing dengan guard sendiri yang tidak bergantung user (M4-D6, docs/m4/boot.md 7.4):
//!
//! - `__messages` (STUB S-BOOT-14, `translate.py:get_messages_for_boot`): `lang` dan `versions` sama dengan rekaman,
//!   serta sha256 bagian `__messages` `data/boot-guard.sql` (jumlah baris Translation bahasa `en`);
//! - `print_css` (STUB S-BOOT-16, `boot.py:load_print_css` -> `printview.py:get_print_style`): `versions` sama,
//!   sha256 bagian `print_css` (singles Print Settings, baris Print Style beserta MD5 `css`), dan sha256 source
//!   template `frappe/templates/styles/standard.css` app yang dilayani Karat;
//! - `custom_icons` (STUB S-BOOT-22, `custom_icon.py:get_symbols`; fixture v4 G1): `versions` sama dan sha256 bagian
//!   `custom_icons` (baris Custom Icon, MD5 `svg`); dipakai `boot::get_bootinfo` hanya bila tabel Custom Icon berisi.
//!
//! Guard dihitung ulang setiap boot segar (tanpa cache per proses), jadi keadaan yang berbeda dari rekaman langsung
//! D-4 dan keadaan yang kembali sama langsung lolos (temuan review DOC-2, BOOT-1). Boot dari cache `bootinfo` tidak
//! diperiksa ulang: nilainya sudah lolos guard saat boot segar yang mengisinya (seperti upstream yang melayani cache
//! sampai `clear_cache`). Rekaman juga memuat `timezone_info` (S-BOOT-15 dihapus di M2), hanya sebagai pembanding uji
//! `boot::momentjs`.

use karat_core::{Ctx, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};
use sha2::{Digest, Sha256};
use std::sync::OnceLock;

const SNAPSHOT_JSON: &str = include_str!("../../data/boot-administrator.json");
const GUARD_SQL: &str = include_str!("../../data/boot-guard.sql");

/// Penanda awal bagian `boot-guard.sql`: `-- key: <nama key boot>`.
const SECTION_MARKER: &str = "-- key: ";

/// Guard satu key rekaman.
#[derive(Debug)]
pub struct KeyGuard {
    /// Key boot.
    pub key: &'static str,
    /// ID stub di `docs/stubs.md`.
    pub stub: &'static str,
    /// Nilai bergantung pada `lang` boot.
    pub lang: bool,
    /// Source app (`app`, path relatif modul app) yang dibaca upstream untuk nilai ini.
    pub sources: &'static [(&'static str, &'static str)],
}

/// Key rekaman ber-guard, dalam urutan rekam.
pub const GUARDS: [KeyGuard; 3] = [
    // STUB S-BOOT-14
    KeyGuard {
        key: "__messages",
        stub: "S-BOOT-14",
        lang: true,
        sources: &[],
    },
    // STUB S-BOOT-16
    KeyGuard {
        key: "print_css",
        stub: "S-BOOT-16",
        lang: false,
        sources: &[("frappe", "templates/styles/standard.css")],
    },
    // STUB S-BOOT-22
    KeyGuard {
        key: "custom_icons",
        stub: "S-BOOT-22",
        lang: false,
        sources: &[],
    },
];

/// Key rekaman tanpa guard: pembanding uji `boot::momentjs`.
pub const COMPARATOR_KEYS: [&str; 1] = ["timezone_info"];

/// Isi `boot-administrator.json`.
#[derive(Debug)]
pub struct Snapshot {
    pub user: String,
    pub versions: Json,
    pub lang: String,
    pub time_zone: Json,
    /// key -> sha256 bagian `boot-guard.sql`.
    pub guards: Map<String, Json>,
    /// `<app>/<path>` -> sha256 source.
    pub sources: Map<String, Json>,
    pub keys: Map<String, Json>,
}

fn object(v: &Json, k: &str) -> Result<Map<String, Json>, String> {
    match v.get(k) {
        Some(Json::Object(m)) => Ok(m.clone()),
        _ => Err(format!("key {k} tidak ada")),
    }
}

fn parse(text: &str) -> Result<Snapshot, String> {
    let v: Json = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let s = |k: &str| -> Result<String, String> {
        v.get(k)
            .and_then(Json::as_str)
            .map(str::to_owned)
            .ok_or_else(|| format!("key {k} tidak ada"))
    };
    let keys = object(&v, "keys")?;
    let guards = object(&v, "guards")?;
    let sources = object(&v, "sources")?;
    for g in &GUARDS {
        if !keys.contains_key(g.key) {
            return Err(format!("rekaman tidak memuat {}", g.key));
        }
        if !guards.contains_key(g.key) {
            return Err(format!("rekaman tanpa guard {}", g.key));
        }
        for (app, rel) in g.sources {
            if !sources.contains_key(&source_name(app, rel)) {
                return Err(format!("rekaman tanpa sha256 source {app}/{rel}"));
            }
        }
    }
    Ok(Snapshot {
        user: s("user")?,
        versions: v.get("versions").cloned().unwrap_or(Json::Null),
        lang: s("lang")?,
        time_zone: v.get("time_zone").cloned().unwrap_or(Json::Null),
        guards,
        sources,
        keys,
    })
}

fn source_name(app: &str, rel: &str) -> String {
    format!("{app}/{rel}")
}

/// Rekaman yang di-parse sekali per proses.
pub fn snapshot() -> Result<&'static Snapshot, FrappeError> {
    static PARSED: OnceLock<Result<Snapshot, String>> = OnceLock::new();
    PARSED
        .get_or_init(|| parse(SNAPSHOT_JSON))
        .as_ref()
        .map_err(|e| FrappeError::internal(format!("boot-administrator.json rusak: {e}")))
}

/// Bagian `boot-guard.sql`: nama key -> statement (satu per baris yang diakhiri `;`), urutan file.
pub fn guard_sections() -> Vec<(&'static str, Vec<&'static str>)> {
    let mut out: Vec<(&'static str, Vec<&'static str>)> = Vec::new();
    for line in GUARD_SQL.lines() {
        let line = line.trim();
        if let Some(key) = line.strip_prefix(SECTION_MARKER) {
            out.push((key.trim(), Vec::new()));
        } else if !line.is_empty()
            && !line.starts_with("--")
            && let Some((_, stmts)) = out.last_mut()
        {
            stmts.push(line.trim_end_matches(';'));
        }
    }
    out
}

/// Statement bagian `key` (kosong bila bagian tidak ada).
pub fn guard_statements(key: &str) -> Vec<&'static str> {
    guard_sections()
        .into_iter()
        .find(|(k, _)| *k == key)
        .map(|(_, s)| s)
        .unwrap_or_default()
}

/// Teks satu nilai seperti `mariadb -N -B -r` (guard SQL meng-`CAST` dan `COALESCE` semua kolom ke teks).
fn cell_text(v: &Value) -> String {
    match v {
        Value::Null => "NULL".into(),
        Value::Str(s) => s.clone(),
        other => super::query::json_text(&other.to_json()),
    }
}

/// sha256 hex keluaran bagian `key` guard SQL (baris = kolom dipisah tab, diakhiri newline), sama dengan
/// `mariadb -N -B -r < <bagian> | sha256sum` di `scripts/record-boot.sh`.
pub async fn guard_fingerprint(ctx: &mut Ctx, key: &str) -> FrappeResult<String> {
    let mut hasher = Sha256::new();
    for stmt in guard_statements(key) {
        for row in karat_db::sql(&mut ctx.db, stmt, &[]).await? {
            let line: Vec<String> = row.values().map(cell_text).collect();
            hasher.update(line.join("\t").as_bytes());
            hasher.update(b"\n");
        }
    }
    Ok(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// sha256 hex source app yang dilayani Karat; None bila tidak terbaca (di luar pipeline request tanpa
/// `ServerPaths`, atau file tidak ada).
fn source_sha256(ctx: &Ctx, app: &str, rel: &str) -> Option<String> {
    let paths = karat_http::ServerPaths::of(ctx)?;
    let bytes = paths.apps.read(app, rel).ok()??;
    Some(hex(&Sha256::digest(&bytes)))
}

/// Alasan guard `g` gagal untuk keadaan sekarang (kosong = lolos).
async fn guard_failures(
    ctx: &mut Ctx,
    snap: &Snapshot,
    g: &KeyGuard,
    versions: &Json,
    lang: &str,
) -> FrappeResult<Vec<String>> {
    let mut reasons: Vec<String> = Vec::new();
    if *versions != snap.versions {
        reasons.push(format!("versions {versions} (rekaman {})", snap.versions));
    }
    if g.lang && lang != snap.lang {
        reasons.push(format!("lang {lang} (rekaman {})", snap.lang));
    }
    for (app, rel) in g.sources {
        let name = source_name(app, rel);
        let got = source_sha256(ctx, app, rel);
        let recorded = snap.sources.get(&name).and_then(Json::as_str);
        if got.as_deref() != recorded {
            reasons.push(format!(
                "source {name} {} (rekaman {})",
                got.as_deref().unwrap_or("tidak terbaca"),
                recorded.unwrap_or("-")
            ));
        }
    }
    if reasons.is_empty() {
        let fingerprint = guard_fingerprint(ctx, g.key).await?;
        let recorded = snap.guards.get(g.key).and_then(Json::as_str);
        if Some(fingerprint.as_str()) != recorded {
            reasons.push(format!(
                "guard DB {fingerprint} (rekaman {})",
                recorded.unwrap_or("-")
            ));
        }
    }
    Ok(reasons)
}

/// Nilai rekaman key `key` bila guard-nya lolos untuk keadaan sekarang; D-4 (501) bila tidak, atau bila `key` bukan
/// key rekaman ber-guard.
pub async fn recorded(ctx: &mut Ctx, key: &str, versions: &Json, lang: &str) -> FrappeResult<Json> {
    let snap = snapshot()?;
    let Some(g) = GUARDS.iter().find(|g| g.key == key) else {
        return Err(FrappeError::internal(format!(
            "key boot {key} tidak direkam"
        )));
    };
    let reasons = guard_failures(ctx, snap, g, versions, lang).await?;
    if !reasons.is_empty() {
        let reasons = reasons.join("; ");
        tracing::warn!(key, stub = g.stub, reasons = %reasons, "guard rekaman boot gagal");
        return Err(ctx.not_implemented(format!(
            "boot {key} untuk keadaan di luar rekaman stub {} ({reasons})",
            g.stub
        )));
    }
    Ok(snap.keys.get(key).cloned().unwrap_or(Json::Null))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rekaman_lengkap() {
        let snap = snapshot().unwrap();
        assert_eq!(snap.user, "Administrator");
        assert_eq!(snap.lang, "en");
        // Urutan key rekaman = urutan rekam `scripts/record-boot.sh`; hanya key ber-guard dan pembanding.
        let order: Vec<&str> = snap.keys.keys().map(String::as_str).collect();
        assert_eq!(
            order,
            ["__messages", "timezone_info", "print_css", "custom_icons"]
        );
        for g in &GUARDS {
            let sha = snap.guards[g.key].as_str().unwrap();
            assert_eq!(sha.len(), 64, "{}", g.key);
        }
        for k in COMPARATOR_KEYS {
            assert!(snap.keys.contains_key(k), "{k}");
        }
    }

    #[test]
    fn guard_sql_terpecah_per_key() {
        let sections = guard_sections();
        let keys: Vec<&str> = sections.iter().map(|(k, _)| *k).collect();
        let expected: Vec<&str> = GUARDS.iter().map(|g| g.key).collect();
        assert_eq!(keys, expected);
        for (key, stmts) in &sections {
            assert!(!stmts.is_empty(), "{key}");
            assert!(stmts.iter().all(|s| s.starts_with("SELECT")), "{key}");
            assert!(stmts.iter().all(|s| !s.ends_with(';')), "{key}");
        }
        assert!(guard_statements("page_info").is_empty());
    }

    #[test]
    fn rekaman_rusak_ditolak() {
        let base = serde_json::json!({
            "user": "Administrator", "versions": {}, "lang": "en", "time_zone": null,
            "guards": {"__messages": "a", "print_css": "b", "custom_icons": "c"},
            "sources": {"frappe/templates/styles/standard.css": "d"},
            "keys": {"__messages": {}, "print_css": "", "custom_icons": []},
        });
        assert!(parse(&base.to_string()).is_ok());
        for (path, field) in [
            ("guards", "print_css"),
            ("keys", "__messages"),
            ("sources", "frappe/templates/styles/standard.css"),
        ] {
            let mut v = base.clone();
            v[path].as_object_mut().unwrap().remove(field);
            assert!(parse(&v.to_string()).is_err(), "{path}.{field}");
        }
    }

    #[test]
    fn teks_sel_seperti_mariadb_batch() {
        assert_eq!(cell_text(&Value::Null), "NULL");
        assert_eq!(cell_text(&Value::Int(0)), "0");
        assert_eq!(cell_text(&Value::from("x y")), "x y");
    }
}
