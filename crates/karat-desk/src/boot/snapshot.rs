//! STUB S-BOOT-01..14, S-BOOT-16: key boot yang belum di-port, diisi nilai rekaman oracle (`data/boot-administrator.json`,
//! dibuat `scripts/record-boot.sh`) dengan guard (boot.md §5.2).
//!
//! Guard: user `Administrator`, `versions`, `lang`, `sysdefaults.time_zone` sama dengan saat rekam, dan sha256
//! keluaran `data/boot-guard.sql` (DocType, Page, Report, Workspace, Sidebar, Dock, Dashboard, Module Def, Role,
//! Has Role Page/Report, tabel kustomisasi, Translation, Custom Icon, Print Style, Print Settings) sama dengan DB
//! oracle saat rekam, dihitung ulang setiap boot. Bila berbeda, `/desk` dijawab D-4 (501): nilai rekaman tidak boleh
//! dikirim untuk keadaan DB yang berbeda. Rekaman juga memuat `custom_icons` (S-BOOT-22, fixture v4, G1), dipakai
//! hanya bila tabel Custom Icon berisi.

use karat_core::{Ctx, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};
use sha2::{Digest, Sha256};
use std::sync::OnceLock;

const SNAPSHOT_JSON: &str = include_str!("../../data/boot-administrator.json");
const GUARD_SQL: &str = include_str!("../../data/boot-guard.sql");

/// Key stub dalam urutan rekam, dengan ID stub masing-masing (docs/stubs.md). Rekaman juga memuat
/// `timezone_info` (S-BOOT-15 dihapus di M2): nilainya kini dihitung `boot::momentjs` dan rekamannya hanya dipakai
/// uji pembanding.
pub const STUB_KEYS: [(&str, &str); 15] = [
    // STUB S-BOOT-01
    ("page_info", "S-BOOT-01"),
    // STUB S-BOOT-02
    ("allowed_reports", "S-BOOT-02"),
    // STUB S-BOOT-03
    ("workspaces", "S-BOOT-03"),
    // STUB S-BOOT-04
    ("dashboards", "S-BOOT-04"),
    // STUB S-BOOT-05
    ("app_rail_host", "S-BOOT-05"),
    // STUB S-BOOT-06
    ("dock", "S-BOOT-06"),
    // STUB S-BOOT-07
    ("module_sidebars", "S-BOOT-07"),
    // STUB S-BOOT-08
    ("entity_module", "S-BOOT-08"),
    // STUB S-BOOT-09
    ("canonical_shell", "S-BOOT-09"),
    // STUB S-BOOT-10
    ("home_shell", "S-BOOT-10"),
    // STUB S-BOOT-11
    ("app_data", "S-BOOT-11"),
    // STUB S-BOOT-12
    ("studio_apps", "S-BOOT-12"),
    // STUB S-BOOT-13
    ("code_only_module_heirs", "S-BOOT-13"),
    // STUB S-BOOT-14
    ("__messages", "S-BOOT-14"),
    // STUB S-BOOT-16
    ("print_css", "S-BOOT-16"),
];

/// Isi `boot-administrator.json`.
#[derive(Debug)]
pub struct Snapshot {
    pub guard_sha256: String,
    pub user: String,
    pub versions: Json,
    pub lang: String,
    pub time_zone: Json,
    pub keys: Map<String, Json>,
}

fn parse(text: &str) -> Result<Snapshot, String> {
    let v: Json = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let s = |k: &str| -> Result<String, String> {
        v.get(k)
            .and_then(Json::as_str)
            .map(str::to_owned)
            .ok_or_else(|| format!("key {k} tidak ada"))
    };
    let keys = match v.get("keys") {
        Some(Json::Object(m)) => m.clone(),
        _ => return Err("key keys tidak ada".into()),
    };
    for (k, _) in STUB_KEYS {
        if !keys.contains_key(k) {
            return Err(format!("rekaman tidak memuat {k}"));
        }
    }
    Ok(Snapshot {
        guard_sha256: s("guard_sha256")?,
        user: s("user")?,
        versions: v.get("versions").cloned().unwrap_or(Json::Null),
        lang: s("lang")?,
        time_zone: v.get("time_zone").cloned().unwrap_or(Json::Null),
        keys,
    })
}

/// Rekaman yang di-parse sekali per proses.
pub fn snapshot() -> Result<&'static Snapshot, FrappeError> {
    static PARSED: OnceLock<Result<Snapshot, String>> = OnceLock::new();
    PARSED
        .get_or_init(|| parse(SNAPSHOT_JSON))
        .as_ref()
        .map_err(|e| FrappeError::internal(format!("boot-administrator.json rusak: {e}")))
}

/// Statement `boot-guard.sql` (satu per baris yang diakhiri `;`).
pub fn guard_statements() -> Vec<&'static str> {
    GUARD_SQL
        .split(";\n")
        .map(str::trim)
        .map(|s| s.trim_end_matches(';'))
        .filter(|s| !s.is_empty())
        .collect()
}

/// Teks satu nilai seperti `mariadb -N -B -r` (guard SQL meng-`CAST` dan `COALESCE` semua kolom ke teks).
fn cell_text(v: &Value) -> String {
    match v {
        Value::Null => "NULL".into(),
        Value::Str(s) => s.clone(),
        other => super::query::json_text(&other.to_json()),
    }
}

/// sha256 hex keluaran guard SQL (baris = kolom dipisah tab, diakhiri newline), sama dengan
/// `mariadb -N -B -r < boot-guard.sql | sha256sum` di `scripts/record-boot.sh`.
pub async fn guard_fingerprint(ctx: &mut Ctx) -> FrappeResult<String> {
    let mut hasher = Sha256::new();
    for stmt in guard_statements() {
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

/// Periksa guard; `Ok(())` bila stub boleh dipakai, D-4 bila tidak.
///
/// Fingerprint DB dihitung ulang setiap pemanggilan (setiap boot `/desk`, 23 query kecil di transaksi request),
/// tanpa cache per proses: tabel yang dijaga bisa berubah selama Karat berjalan (mis. baris `tabTranslation`
/// ditambah dari luar), dan nilai rekaman tidak boleh dikirim untuk keadaan itu; sebaliknya keadaan yang kembali
/// sama dengan rekaman langsung lolos lagi (temuan review DOC-2, BOOT-1).
pub async fn check_guard(
    ctx: &mut Ctx,
    user: &str,
    versions: &Json,
    lang: &str,
    time_zone: Option<&Json>,
) -> FrappeResult<&'static Snapshot> {
    let snap = snapshot()?;
    let mut reasons: Vec<String> = Vec::new();
    if user != snap.user {
        reasons.push(format!("user {user} (rekaman {})", snap.user));
    }
    if *versions != snap.versions {
        reasons.push(format!("versions {versions} (rekaman {})", snap.versions));
    }
    if lang != snap.lang {
        reasons.push(format!("lang {lang} (rekaman {})", snap.lang));
    }
    let tz = time_zone.cloned().unwrap_or(Json::Null);
    if tz != snap.time_zone {
        reasons.push(format!("time_zone {tz} (rekaman {})", snap.time_zone));
    }
    if reasons.is_empty() {
        let fingerprint = guard_fingerprint(ctx).await?;
        if fingerprint != snap.guard_sha256 {
            reasons.push(format!(
                "guard DB {fingerprint} (rekaman {})",
                snap.guard_sha256
            ));
        }
    }
    if !reasons.is_empty() {
        tracing::warn!(reasons = %reasons.join("; "), "guard stub boot S-BOOT-01..16 gagal");
        return Err(ctx.not_implemented(format!(
            "boot Desk untuk keadaan di luar rekaman stub S-BOOT ({})",
            reasons.join("; ")
        )));
    }
    Ok(snap)
}

/// Nilai rekaman satu key stub.
pub fn value(snap: &Snapshot, key: &str) -> Json {
    snap.keys.get(key).cloned().unwrap_or(Json::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rekaman_lengkap() {
        let snap = snapshot().unwrap();
        assert_eq!(snap.user, "Administrator");
        assert_eq!(snap.lang, "en");
        assert_eq!(snap.guard_sha256.len(), 64);
        for (k, _) in STUB_KEYS {
            assert!(snap.keys.contains_key(k), "{k}");
        }
        // Urutan key rekaman = urutan STUB_KEYS (ditambah `timezone_info` pembanding momentjs dan `custom_icons`
        // S-BOOT-22 yang dipakai `boot::get_bootinfo` hanya bila tabel Custom Icon berisi).
        let order: Vec<&str> = snap
            .keys
            .keys()
            .map(String::as_str)
            .filter(|k| !matches!(*k, "timezone_info" | "custom_icons"))
            .collect();
        let expected: Vec<&str> = STUB_KEYS.iter().map(|(k, _)| *k).collect();
        assert_eq!(order, expected);
    }

    #[test]
    fn guard_sql_terpecah() {
        let stmts = guard_statements();
        assert!(stmts.len() > 10);
        assert!(stmts.iter().all(|s| s.starts_with("SELECT")));
        assert!(stmts.iter().all(|s| !s.ends_with(';')));
    }

    #[test]
    fn teks_sel_seperti_mariadb_batch() {
        assert_eq!(cell_text(&Value::Null), "NULL");
        assert_eq!(cell_text(&Value::Int(0)), "0");
        assert_eq!(cell_text(&Value::from("x y")), "x y");
    }
}
