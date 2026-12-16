//! Hook permission (FR-PERM-6, M2-D16, docs/m2/perm.md 2.8): pemanggil `has_permission` dan
//! `permission_query_conditions` dari manifest hook, registri port Rust hook frappe per submodul, dan fail-closed D-4.
//!
//! Path manifest dicari berurutan: port frappe di submodul modul ini ([`SUBMODULES`]), lalu registri app Rust
//! (`karat_sdk::perm_hooks`). Path tanpa implementasi menjawab D-4 (STUB S-PERM-01) supaya tidak pernah
//! diam-diam mengizinkan. Server Script tipe Permission Query yang aktif untuk DocType yang di-query juga D-4
//! (STUB S-PERM-02; Karat tidak menjalankan Server Script, DEV-4).
//!
//! Submodul per kelompok DocType (rencana M4 S1, M4-D1: `karat_perm::hooks::{core, desk, file, comment, contact,
//! misc}`), satu pemilik per submodul. Setiap submodul mengekspor `has_permission_hook(path)` dan
//! `query_conditions_hook(path)` (None = path bukan milik submodul itu) serta daftar `PORTED_HAS_PERMISSION` dan
//! `PORTED_QUERY`, lalu didaftarkan dengan satu baris `pub mod` dan satu entri [`SUBMODULES`] (baris registrasi,
//! rencana M4 bagian 9). Uji modul ini memastikan setiap path terdaftar ada di manifest dan hanya dimiliki satu
//! submodul.
//!
//! | Submodul | DocType | Tahap |
//! | --- | --- | --- |
//! | [`core`] | User, Notification Log, Kanban Board, ToDo, Note | M2/M3 |
//! | [`desk`] | Workspace, Dock, Custom Sidebar, Dashboard, Dashboard Chart, Number Card, Dashboard Settings | M4 S5a |
//! | [`comment`] | Comment | M4 S13 |
//! | [`misc`] | Notification Settings, Event | M4 S14 |
//! | [`file`] | File (`permission_query_conditions`; `has_permission` lewat `karat_sdk::perm_hooks`) | M4 S11 |
//! | [`collab`] | Tag Link (`permission_query_conditions`), Document Follow | M5 S14 |
//! | [`users`] | User Invitation | M5 S17 |
//!
//! Port frappe menulis string SQL upstream sebagai `sea_query::Condition` dengan nilai bind (D-6); kolom selalu
//! berkualifikasi tabel seperti string upstream ([`col`]).

pub mod collab;
pub mod comment;
pub mod contact;
pub mod core;
pub mod desk;
pub mod file;
pub mod misc;
pub mod users;

use crate::{cache, sql};
use karat_core::{Ctx, Document, FrappeResult, Value};
use karat_db::query::plan::PermCond;
use karat_sdk::perm_hooks::{HasPermissionHook, QueryConditionHook};
use sea_query::{Alias, Expr, ExprTrait, Query};
use std::collections::HashMap;
use std::sync::Arc;

/// Satu submodul port hook frappe.
#[derive(Debug, Clone, Copy)]
pub struct Submodule {
    /// Nama submodul (untuk pesan uji).
    pub name: &'static str,
    /// Implementasi `has_permission` submodul untuk path manifest (None = bukan miliknya).
    pub has_permission: fn(&str) -> Option<HasPermissionHook>,
    /// Implementasi `permission_query_conditions` submodul untuk path manifest (None = bukan miliknya).
    pub query_conditions: fn(&str) -> Option<QueryConditionHook>,
    /// Path manifest `has_permission` yang di-port submodul.
    pub ported_has_permission: &'static [&'static str],
    /// Path manifest `permission_query_conditions` yang di-port submodul.
    pub ported_query: &'static [&'static str],
}

/// Registri submodul port hook frappe: satu entri per submodul (baris registrasi milik tahap pemilik submodul).
pub const SUBMODULES: &[Submodule] = &[
    Submodule {
        name: "core",
        has_permission: self::core::has_permission_hook,
        query_conditions: self::core::query_conditions_hook,
        ported_has_permission: &self::core::PORTED_HAS_PERMISSION,
        ported_query: &self::core::PORTED_QUERY,
    },
    Submodule {
        name: "desk",
        has_permission: self::desk::has_permission_hook,
        query_conditions: self::desk::query_conditions_hook,
        ported_has_permission: &self::desk::PORTED_HAS_PERMISSION,
        ported_query: &self::desk::PORTED_QUERY,
    },
    Submodule {
        name: "comment",
        has_permission: self::comment::has_permission_hook,
        query_conditions: self::comment::query_conditions_hook,
        ported_has_permission: &self::comment::PORTED_HAS_PERMISSION,
        ported_query: &self::comment::PORTED_QUERY,
    },
    Submodule {
        name: "misc",
        has_permission: self::misc::has_permission_hook,
        query_conditions: self::misc::query_conditions_hook,
        ported_has_permission: &self::misc::PORTED_HAS_PERMISSION,
        ported_query: &self::misc::PORTED_QUERY,
    },
    Submodule {
        name: "contact",
        has_permission: self::contact::has_permission_hook,
        query_conditions: self::contact::query_conditions_hook,
        ported_has_permission: &self::contact::PORTED_HAS_PERMISSION,
        ported_query: &self::contact::PORTED_QUERY,
    },
    Submodule {
        name: "file",
        has_permission: self::file::has_permission_hook,
        query_conditions: self::file::query_conditions_hook,
        ported_has_permission: &self::file::PORTED_HAS_PERMISSION,
        ported_query: &self::file::PORTED_QUERY,
    },
    Submodule {
        name: "collab",
        has_permission: self::collab::has_permission_hook,
        query_conditions: self::collab::query_conditions_hook,
        ported_has_permission: &self::collab::PORTED_HAS_PERMISSION,
        ported_query: &self::collab::PORTED_QUERY,
    },
    Submodule {
        name: "users",
        has_permission: self::users::has_permission_hook,
        query_conditions: self::users::query_conditions_hook,
        ported_has_permission: &self::users::PORTED_HAS_PERMISSION,
        ported_query: &self::users::PORTED_QUERY,
    },
];

/// Port frappe untuk path manifest `has_permission` (path unik per submodul).
fn ported_has_permission(path: &str) -> Option<HasPermissionHook> {
    SUBMODULES.iter().find_map(|m| (m.has_permission)(path))
}

/// Port frappe untuk path manifest `permission_query_conditions` (path unik per submodul).
fn ported_query_conditions(path: &str) -> Option<QueryConditionHook> {
    SUBMODULES.iter().find_map(|m| (m.query_conditions)(path))
}

/// `hooks.get(doctype, []) + hooks.get("*", [])` untuk hook dict `name` (`has_permission`,
/// `permission_query_conditions`) dari app terpasang site.
pub async fn hook_paths(ctx: &mut Ctx, name: &str, doctype: &str) -> FrappeResult<Vec<String>> {
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    let Some(dict) = hooks.dict(name) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for key in [doctype, "*"] {
        match dict.get(key) {
            Some(serde_json::Value::Array(items)) => {
                out.extend(items.iter().filter_map(|i| i.as_str().map(str::to_owned)));
            }
            Some(serde_json::Value::String(s)) => out.push(s.clone()),
            _ => {}
        }
    }
    Ok(out)
}

/// `frappe.call(method, doc=doc, ptype=ptype, user=user)` untuk hook `has_permission`.
pub async fn call_has_permission(
    ctx: &mut Ctx,
    path: &str,
    doc: &Document,
    ptype: &str,
    user: &str,
) -> FrappeResult<bool> {
    let hook =
        ported_has_permission(path).or_else(|| karat_sdk::perm_hooks::has_permission_hook(path));
    match hook {
        Some(f) => f(ctx, doc, ptype, user).await,
        // STUB S-PERM-01: hook `has_permission` frappe yang belum di-port.
        None => Err(ctx.not_implemented(format!("hook has_permission {path}"))),
    }
}

/// `frappe.call(frappe.get_attr(method), user, doctype=doctype)` untuk hook `permission_query_conditions`.
pub async fn call_query_conditions(
    ctx: &mut Ctx,
    path: &str,
    user: &str,
    doctype: &str,
) -> FrappeResult<Option<PermCond>> {
    let hook = ported_query_conditions(path)
        .or_else(|| karat_sdk::perm_hooks::query_conditions_hook(path));
    match hook {
        Some(f) => f(ctx, user, doctype).await,
        // STUB S-PERM-01: hook `permission_query_conditions` frappe yang belum di-port.
        None => Err(ctx.not_implemented(format!("hook permission_query_conditions {path}"))),
    }
}

/// L1 per proses per site (`site.ext`) setara `frappe.client_cache` kunci `server_script_map` (B9, M4-D15), hanya
/// bagian `permission_query`. Dianggap kosong begitu epoch `CacheKind::Meta` atau `All` naik (`clear_cache`
/// DocType, `frappe.clear_cache()`, bus invalidasi lintas proses). Upstream membuangnya di `ServerScript.on_update`/
/// `clear_cache`/`on_trash` (`frappe.client_cache.delete_value("server_script_map")`); di Karat controller Server
/// Script belum di-port (simpan/hapus dijawab D-4, S-DOC-12; DEV-4), jadi isi tabel hanya berubah lewat migrasi atau
/// pemulihan DB (proses dinyalakan ulang). TTL lokal 10 menit `ClientCache` tidak ditiru: tanpa penulis, isi tidak
/// bisa basi di antara invalidasi.
#[derive(Debug)]
struct PqScriptCache(karat_core::cache::EpochMap<Arc<HashMap<String, String>>>);

impl Default for PqScriptCache {
    fn default() -> Self {
        Self(karat_core::cache::EpochMap::new(
            karat_core::cache::CacheKind::Meta,
        ))
    }
}

/// Kunci tunggal [`PqScriptCache`] (kunci `client_cache` upstream).
const PQ_SCRIPTS_KEY: &str = "server_script_map";

/// `get_server_script_map().get("permission_query", {})`: `reference_doctype -> Server Script` aktif (terakhir
/// menang, seperti assignment dict upstream). Lewat L1 per proses ([`PqScriptCache`], B9) lalu cache request; miss
/// dibaca lewat koneksi lepas (`sql::config_select`, M3-D5), atau di transaksi request bila request sudah
/// `cache::bypass` (tanpa membaca atau mengisi L1).
async fn permission_query_scripts(ctx: &mut Ctx) -> FrappeResult<Arc<HashMap<String, String>>> {
    if let Some(m) = cache::read(ctx, |c| c.pq_scripts.clone()) {
        return Ok(m);
    }
    let shared = !cache::bypassed(ctx);
    let l1 = ctx.site.ext.get_or_default::<PqScriptCache>();
    if shared && let Some(m) = l1.0.get(&ctx.site.epochs, PQ_SCRIPTS_KEY) {
        cache::write(ctx, |c| c.pq_scripts = Some(m.clone()));
        return Ok(m);
    }
    // Penanda diambil sebelum memuat (termasuk meta urutan): invalidasi selama memuat membuat nilai tidak disimpan.
    let stamp = ctx.site.epochs.stamp(karat_core::cache::CacheKind::Meta);
    let order = sql::default_order(ctx, "Server Script").await?;
    let mut stmt = Query::select()
        .columns(["name", "reference_doctype"])
        .from(Alias::new("tabServer Script"))
        .and_where(Expr::col("disabled").eq(0))
        .and_where(Expr::col("script_type").eq("Permission Query"))
        .to_owned();
    sql::order_by(&mut stmt, order);
    let rows = sql::config_select(ctx, &stmt).await?;
    let mut map = HashMap::new();
    for r in rows {
        let (Some(name), Some(dt)) = (
            r.get("name").and_then(Value::as_str),
            r.get("reference_doctype").and_then(Value::as_str),
        ) else {
            continue;
        };
        map.insert(dt.to_owned(), name.to_owned());
    }
    let map = Arc::new(map);
    if shared {
        l1.0.insert(
            &ctx.site.epochs,
            stamp,
            PQ_SCRIPTS_KEY.to_owned(),
            map.clone(),
        );
    }
    let value = map.clone();
    cache::write(ctx, |c| c.pq_scripts = Some(value));
    Ok(map)
}

/// `Engine.get_permission_query_conditions(doctype, table)`: kondisi hook (berurutan) lalu Server Script. `table`
/// ber-alias (join link): `table.name IN (SELECT name FROM tab<doctype> WHERE <semua kondisi>)`.
pub async fn permission_query_conditions(
    ctx: &mut Ctx,
    doctype: &str,
    table: &str,
    aliased: bool,
    user: &str,
) -> FrappeResult<Vec<PermCond>> {
    let mut conds = Vec::new();
    for path in hook_paths(ctx, "permission_query_conditions", doctype).await? {
        if let Some(c) = call_query_conditions(ctx, &path, user, doctype).await? {
            conds.push(c);
        }
    }
    if let Some(script) = permission_query_scripts(ctx).await?.get(doctype).cloned() {
        // STUB S-PERM-02: Server Script tipe Permission Query aktif (Karat tidak menjalankan Server Script, DEV-4).
        return Err(ctx.not_implemented(format!(
            "Server Script Permission Query {script} untuk {doctype}"
        )));
    }
    if !conds.is_empty() && aliased {
        let cond = if conds.len() == 1 {
            conds.remove(0)
        } else {
            PermCond::All(conds)
        };
        return Ok(vec![PermCond::NameInSelect {
            table: table.to_owned(),
            doctype: doctype.to_owned(),
            cond: Box::new(cond),
        }]);
    }
    Ok(conds)
}

/// Kolom `` `tab<doctype>`.`<field>` `` (string hook upstream selalu menulis nama tabel).
pub(crate) fn col(doctype: &str, field: &str) -> Expr {
    Expr::col((Alias::new(karat_db::table_name(doctype)), Alias::new(field)))
}

pub(crate) fn text(doc: &Document, field: &str) -> Option<String> {
    match doc.get(field) {
        None | Some(Value::Null) => None,
        Some(v) => Some(sql::py_str(v)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// Semua path string di hook dict `name` manifest (frappe + karat_fixtures).
    fn manifest_paths(name: &str) -> Vec<String> {
        let hooks = karat_sdk::hooks::get_hooks(&karat_sdk::hooks::KNOWN_APPS)
            .unwrap_or_else(|e| panic!("{e}"));
        let Some(dict) = hooks.dict(name) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for v in dict.values() {
            match v {
                serde_json::Value::Array(items) => {
                    out.extend(items.iter().filter_map(|i| i.as_str().map(str::to_owned)));
                }
                serde_json::Value::String(s) => out.push(s.clone()),
                _ => {}
            }
        }
        out
    }

    /// Setiap path yang di-port submodul ada di manifest, dijawab submodul itu, dan tidak diklaim submodul lain
    /// (urutan [`SUBMODULES`] tidak memengaruhi hasil).
    #[test]
    fn registri_submodul_unik_dan_ada_di_manifest() {
        let hp_manifest = manifest_paths("has_permission");
        let q_manifest = manifest_paths("permission_query_conditions");
        let mut owner: BTreeMap<(&str, &str), &str> = BTreeMap::new();
        for m in SUBMODULES {
            for p in m.ported_has_permission {
                assert!(
                    hp_manifest.iter().any(|x| x == p),
                    "{}: {p} tidak di manifest",
                    m.name
                );
                assert!(
                    (m.has_permission)(p).is_some(),
                    "{}: {p} tanpa implementasi",
                    m.name
                );
                assert!(ported_has_permission(p).is_some());
                if let Some(prev) = owner.insert(("has_permission", p), m.name) {
                    panic!("{p} diklaim {prev} dan {}", m.name);
                }
            }
            for p in m.ported_query {
                assert!(
                    q_manifest.iter().any(|x| x == p),
                    "{}: {p} tidak di manifest",
                    m.name
                );
                assert!(
                    (m.query_conditions)(p).is_some(),
                    "{}: {p} tanpa implementasi",
                    m.name
                );
                assert!(ported_query_conditions(p).is_some());
                if let Some(prev) = owner.insert(("query", p), m.name) {
                    panic!("{p} diklaim {prev} dan {}", m.name);
                }
            }
        }
        for m in SUBMODULES {
            for p in &hp_manifest {
                if (m.has_permission)(p).is_some() {
                    assert_eq!(
                        owner.get(&("has_permission", p.as_str())),
                        Some(&m.name),
                        "{p}"
                    );
                }
            }
            for p in &q_manifest {
                if (m.query_conditions)(p).is_some() {
                    assert_eq!(owner.get(&("query", p.as_str())), Some(&m.name), "{p}");
                }
            }
        }
        assert!(ported_has_permission("frappe.x.tidak_ada").is_none());
        assert!(ported_query_conditions("frappe.x.tidak_ada").is_none());
    }
}
