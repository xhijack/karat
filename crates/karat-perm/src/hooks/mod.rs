//! Permission hooks (FR-PERM-6, M2-D16, docs/m2/perm.md 2.8): callers of `has_permission` and
//! `permission_query_conditions` from the hook manifest, the registry of Rust ports of frappe hooks per submodule, and
//! the fail-closed D-4.
//!
//! Manifest paths are looked up in order: the frappe ports in the submodules of this module ([`SUBMODULES`]), then the
//! registry of Rust apps (`karat_sdk::perm_hooks`). A path without an implementation answers D-4 (STUB S-PERM-01), so
//! that it never silently permits. An enabled Server Script of type Permission Query for the queried DocType answers
//! 403 `ServerScriptNotEnabled` ([`permission_query_gate`]; Karat does not run Server Scripts, DEV-4 and DEV-62). The
//! map of enabled scripts ([`server_script_map`]) is shared by the API gate and document events (interfaces.md M6 part
//! 6).
//!
//! One submodule per DocType group (M4 S1 plan, M4-D1:
//! `karat_perm::hooks::{core, desk, file, comment, contact, misc}`), one owner per submodule. Every submodule exports
//! `has_permission_hook(path)` and `query_conditions_hook(path)` (None = the path is not owned by that submodule) and
//! the lists `PORTED_HAS_PERMISSION` and `PORTED_QUERY`, and is registered with one `pub mod` line and one
//! [`SUBMODULES`] entry (registration line, M4 plan part 9). The tests of this module make sure that every registered
//! path is in the manifest and is owned by only one submodule.
//!
//! | Submodule | DocType | Stage |
//! | --- | --- | --- |
//! | [`core`] | User, Notification Log, Kanban Board, ToDo, Note | M2/M3 |
//! | [`desk`] | Workspace, Dock, Custom Sidebar, Dashboard, Dashboard Chart, Number Card, Dashboard Settings | M4 S5a |
//! | [`comment`] | Comment | M4 S13 |
//! | [`misc`] | Notification Settings, Event | M4 S14 |
//! | [`file`] | File (`permission_query_conditions`; `has_permission` through `karat_sdk::perm_hooks`) | M4 S11 |
//! | [`collab`] | Tag Link (`permission_query_conditions`), Document Follow | M5 S14 |
//! | [`users`] | User Invitation | M5 S17 |
//! | [`queues`] | Attachment Queue, Prepared Report | M6 S36 |
//! | [`flow`] | Flow Session, Flow Run, Flow Agent, Flow Model, Flow Skill, Flow Agent Memory | M6 (K-M6-124) |
//!
//! The frappe ports write the upstream SQL strings as `sea_query::Condition` with bind values (D-6); columns are always
//! qualified with the table, as in the upstream strings ([`col`]).

pub mod collab;
pub mod comment;
pub mod contact;
pub mod core;
pub mod desk;
pub mod file;
pub mod flow;
pub mod misc;
pub mod queues;
pub mod users;

use crate::{cache, sql};
use karat_core::{Ctx, Document, FrappeResult, Value};
use karat_db::query::plan::PermCond;
use karat_sdk::app::{Callable, site_callable};
use karat_sdk::perm_hooks::{HasPermissionHook, QueryConditionHook};
use sea_query::{Alias, Expr, ExprTrait, Query};
use std::collections::HashMap;
use std::sync::Arc;

/// One submodule of frappe hook ports.
#[derive(Debug, Clone, Copy)]
pub struct Submodule {
    /// Submodule name (for test messages).
    pub name: &'static str,
    /// The submodule's `has_permission` implementation for a manifest path (None = not its own).
    pub has_permission: fn(&str) -> Option<HasPermissionHook>,
    /// The submodule's `permission_query_conditions` implementation for a manifest path (None = not its own).
    pub query_conditions: fn(&str) -> Option<QueryConditionHook>,
    /// Manifest paths of `has_permission` ported by the submodule.
    pub ported_has_permission: &'static [&'static str],
    /// Manifest paths of `permission_query_conditions` ported by the submodule.
    pub ported_query: &'static [&'static str],
}

/// Registry of the frappe hook port submodules: one entry per submodule (the registration line belongs to the stage
/// that owns the submodule).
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
    Submodule {
        name: "queues",
        has_permission: self::queues::has_permission_hook,
        query_conditions: self::queues::query_conditions_hook,
        ported_has_permission: &self::queues::PORTED_HAS_PERMISSION,
        ported_query: &self::queues::PORTED_QUERY,
    },
    Submodule {
        name: "flow",
        has_permission: self::flow::has_permission_hook,
        query_conditions: self::flow::query_conditions_hook,
        ported_has_permission: &self::flow::PORTED_HAS_PERMISSION,
        ported_query: &self::flow::PORTED_QUERY,
    },
];

/// Frappe port for a `has_permission` manifest path (paths are unique per submodule).
fn ported_has_permission(path: &str) -> Option<HasPermissionHook> {
    SUBMODULES.iter().find_map(|m| (m.has_permission)(path))
}

/// Frappe port for a `permission_query_conditions` manifest path (paths are unique per submodule).
fn ported_query_conditions(path: &str) -> Option<QueryConditionHook> {
    SUBMODULES.iter().find_map(|m| (m.query_conditions)(path))
}

/// `hooks.get(doctype, []) + hooks.get("*", [])` for the dict hook `name` (`has_permission`,
/// `permission_query_conditions`) from the site's installed apps.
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

/// `frappe.call(method, doc=doc, ptype=ptype, user=user)` for `has_permission` hooks.
pub async fn call_has_permission(
    ctx: &mut Ctx,
    path: &str,
    doc: &Document,
    ptype: &str,
    user: &str,
) -> FrappeResult<bool> {
    let ported =
        ported_has_permission(path).or_else(|| karat_sdk::perm_hooks::has_permission_hook(path));
    let hook = match ported {
        Some(f) => Some(f),
        None => match site_callable(ctx, path).await? {
            Some(Callable::HasPermission(f)) => Some(f),
            _ => None,
        },
    };
    match hook {
        Some(f) => f(ctx, doc, ptype, user).await,
        // STUB S-PERM-01: a frappe `has_permission` hook that is not ported yet.
        None => Err(ctx.not_implemented(format!("hook has_permission {path}"))),
    }
}

/// `frappe.call(frappe.get_attr(method), user, doctype=doctype)` for `permission_query_conditions` hooks.
pub async fn call_query_conditions(
    ctx: &mut Ctx,
    path: &str,
    user: &str,
    doctype: &str,
) -> FrappeResult<Option<PermCond>> {
    let ported = ported_query_conditions(path)
        .or_else(|| karat_sdk::perm_hooks::query_conditions_hook(path));
    let hook = match ported {
        Some(f) => Some(f),
        None => match site_callable(ctx, path).await? {
            Some(Callable::QueryCondition(f)) => Some(f),
            _ => None,
        },
    };
    match hook {
        Some(f) => f(ctx, user, doctype).await,
        // STUB S-PERM-01: a frappe `permission_query_conditions` hook that is not ported yet.
        None => Err(ctx.not_implemented(format!("hook permission_query_conditions {path}"))),
    }
}

/// `get_server_script_map()` (`core/doctype/server_script/server_script_utils.py` 51-88): names of enabled Server
/// Scripts (`disabled = 0`), the three parts of the upstream dict. Keys are compared exactly like a Python dict
/// (case-sensitive).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerScriptMap {
    /// `_api`: `api_method` -> script. Upstream adds **every** script other than DocType Event and Permission Query
    /// (the `else` branch), so a Scheduler Event or Workflow Task whose `api_method` is filled is included here; its
    /// type is checked by `execute_api_server_script` when it is called.
    api: HashMap<String, String>,
    /// `<reference_doctype>` -> `<doctype_event>` -> list of scripts in order.
    events: HashMap<String, HashMap<String, Vec<String>>>,
    /// `permission_query`: `reference_doctype` -> script.
    permission_query: HashMap<String, String>,
}

impl ServerScriptMap {
    /// `get_server_script_map().get("_api", {}).get(path)`.
    pub fn api(&self, path: &str) -> Option<&str> {
        self.api.get(path).map(String::as_str)
    }

    /// `get_server_script_map().get(doctype, {}).get(event)`; `event` = a value of `EVENT_MAP` ("Before Save", ...).
    pub fn doc_event(&self, doctype: &str, event: &str) -> &[String] {
        self.events
            .get(doctype)
            .and_then(|e| e.get(event))
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// `get_server_script_map().get("permission_query", {}).get(doctype)`.
    pub fn permission_query(&self, doctype: &str) -> Option<&str> {
        self.permission_query.get(doctype).map(String::as_str)
    }

    /// One iteration of `for script in enabled_server_scripts`: events are appended to the list, `_api` and
    /// `permission_query` are overwritten (the last script wins). No caller can look up a NULL key.
    fn push(&mut self, name: String, script_type: &str, row: ScriptKeys) {
        match script_type {
            "DocType Event" => {
                if let (Some(dt), Some(ev)) = (row.reference_doctype, row.doctype_event) {
                    let events = self.events.entry(dt).or_default();
                    events.entry(ev).or_default().push(name);
                }
            }
            "Permission Query" => {
                if let Some(dt) = row.reference_doctype {
                    self.permission_query.insert(dt, name);
                }
            }
            _ => {
                if let Some(path) = row.api_method {
                    self.api.insert(path, name);
                }
            }
        }
    }
}

/// Key columns of one `tabServer Script` row.
#[derive(Debug, Default)]
struct ScriptKeys {
    reference_doctype: Option<String>,
    doctype_event: Option<String>,
    api_method: Option<String>,
}

/// L1 per process per site (`site.ext`), equivalent to the `frappe.client_cache` key `server_script_map` (B9, M4-D15;
/// three parts since M6 S2). Counts as empty as soon as the `CacheKind::Meta` or `All` epoch goes up (`clear_cache` of
/// a DocType, `frappe.clear_cache()`, the invalidation bus across processes). Upstream drops it in
/// `ServerScript.clear_cache`/`on_trash` (`frappe.client_cache.delete_value("server_script_map")`); in Karat the Server
/// Script controller is not ported yet (save/delete is answered with D-4, S-DOC-12; DEV-4), so the table contents only
/// change through migration, a DB restore (process restarted), or a direct DB edit by the operator, which must be
/// followed by `karat clear-cache` (K-M6-14). The local 10 minute TTL of `ClientCache` is not replicated: without other
/// writers, the contents cannot go stale between invalidations.
#[derive(Debug)]
struct ServerScriptCache(karat_core::cache::EpochMap<Arc<ServerScriptMap>>);

impl Default for ServerScriptCache {
    fn default() -> Self {
        Self(karat_core::cache::EpochMap::new(
            karat_core::cache::CacheKind::Meta,
        ))
    }
}

/// The single key of [`ServerScriptCache`] (the upstream `client_cache` key).
const SERVER_SCRIPT_MAP_KEY: &str = "server_script_map";

/// `get_server_script_map()`: one map for the three Server Script gates (API, document events, Permission Query), so
/// that there is no extra query per RPC or per event. Goes through the L1 per process ([`ServerScriptCache`], B9) and
/// then the request cache; a miss is read through a detached connection (`sql::config_select`, M3-D5), or in the
/// request transaction when the request has already called `cache::bypass` (without reading or filling the L1).
/// `flags.in_patch` without the Server Script table: an empty map that is not stored.
pub async fn server_script_map(ctx: &mut Ctx) -> FrappeResult<Arc<ServerScriptMap>> {
    if ctx.flags.in_patch && !karat_meta::schema::table_exists(ctx, "Server Script").await? {
        return Ok(Arc::default());
    }
    if let Some(m) = cache::read(ctx, |c| c.server_scripts.clone()) {
        return Ok(m);
    }
    let shared = !cache::bypassed(ctx);
    let l1 = ctx.site.ext.get_or_default::<ServerScriptCache>();
    if shared && let Some(m) = l1.0.get(&ctx.site.epochs, SERVER_SCRIPT_MAP_KEY) {
        cache::write(ctx, |c| c.server_scripts = Some(m.clone()));
        return Ok(m);
    }
    // The marker is taken before loading (including the ordering meta): an invalidation while loading keeps the value
    // from being stored.
    let stamp = ctx.site.epochs.stamp(karat_core::cache::CacheKind::Meta);
    let order = sql::default_order(ctx, "Server Script").await?;
    let mut stmt = Query::select()
        .columns([
            "name",
            "reference_doctype",
            "doctype_event",
            "api_method",
            "script_type",
        ])
        .from(Alias::new("tabServer Script"))
        .and_where(Expr::col("disabled").eq(0))
        .to_owned();
    sql::order_by(&mut stmt, order);
    let rows = sql::config_select(ctx, &stmt).await?;
    let mut map = ServerScriptMap::default();
    for r in rows {
        let text = |field: &str| r.get(field).and_then(Value::as_str).map(str::to_owned);
        let Some(name) = text("name") else {
            continue;
        };
        let keys = ScriptKeys {
            reference_doctype: text("reference_doctype"),
            doctype_event: text("doctype_event"),
            api_method: text("api_method"),
        };
        map.push(name, &text("script_type").unwrap_or_default(), keys);
    }
    let map = Arc::new(map);
    if shared {
        l1.0.insert(
            &ctx.site.epochs,
            stamp,
            SERVER_SCRIPT_MAP_KEY.to_owned(),
            map.clone(),
        );
    }
    let value = map.clone();
    cache::write(ctx, |c| c.server_scripts = Some(value));
    Ok(map)
}

/// Gate for Server Scripts of type Permission Query (`db_query.py:DatabaseQuery.get_permission_query_conditions` 1201,
/// `database/query.py:Engine.get_permission_query_conditions` 1790): 403 `ServerScriptNotEnabled` when there is an
/// enabled script for `doctype`, like `ServerScript.get_permission_query_conditions` -> `safe_exec` with Server Scripts
/// turned off.
pub async fn permission_query_gate(ctx: &mut Ctx, doctype: &str) -> FrappeResult<()> {
    if server_script_map(ctx)
        .await?
        .permission_query(doctype)
        .is_none()
    {
        return Ok(());
    }
    Err(karat_core::server_script::not_enabled(ctx))
}

/// `Engine.get_permission_query_conditions(doctype, table)`: the hook conditions (in order) and then the Server Script.
/// A `table` with an alias (link join): `table.name IN (SELECT name FROM tab<doctype> WHERE <all conditions>)`.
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
    permission_query_gate(ctx, doctype).await?;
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

/// Column `` `tab<doctype>`.`<field>` `` (upstream hook strings always write the table name).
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

    /// All string paths in the manifest's dict hook `name` (frappe + karat_fixtures).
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

    fn keys(dt: Option<&str>, ev: Option<&str>, api: Option<&str>) -> ScriptKeys {
        ScriptKeys {
            reference_doctype: dt.map(str::to_owned),
            doctype_event: ev.map(str::to_owned),
            api_method: api.map(str::to_owned),
        }
    }

    /// `get_server_script_map`: events are appended in order, Permission Query and `_api` are overwritten by the last
    /// script, every other type with an `api_method` goes into `_api`, there are no NULL keys.
    #[test]
    fn server_script_map_three_parts() {
        let mut m = ServerScriptMap::default();
        let dt = Some("KT Simple");
        m.push(
            "a".into(),
            "DocType Event",
            keys(dt, Some("Before Save"), None),
        );
        m.push(
            "b".into(),
            "DocType Event",
            keys(dt, Some("Before Save"), Some("x.y")),
        );
        m.push(
            "c".into(),
            "DocType Event",
            keys(None, Some("Before Save"), None),
        );
        m.push("p1".into(), "Permission Query", keys(dt, None, None));
        m.push(
            "p2".into(),
            "Permission Query",
            keys(dt, Some("Before Save"), None),
        );
        m.push("api1".into(), "API", keys(None, None, Some("kt_api")));
        m.push("api2".into(), "API", keys(None, None, Some("kt_api")));
        m.push(
            "sch".into(),
            "Scheduler Event",
            keys(None, None, Some("kt_sched")),
        );
        m.push("wf".into(), "Workflow Task", keys(None, None, None));
        assert_eq!(m.doc_event("KT Simple", "Before Save"), ["a", "b"]);
        assert!(m.doc_event("KT Simple", "After Save").is_empty());
        assert!(m.doc_event("kt simple", "Before Save").is_empty());
        assert_eq!(m.permission_query("KT Simple"), Some("p2"));
        assert_eq!(m.permission_query("KT Parent"), None);
        assert_eq!(m.api("kt_api"), Some("api2"));
        assert_eq!(m.api("kt_sched"), Some("sch"));
        assert_eq!(m.api("x.y"), None);
        assert_eq!(m.api(""), None);
    }

    /// Every path that a submodule ports is in the manifest, is answered by that submodule, and is not claimed by
    /// another submodule (the [`SUBMODULES`] order does not affect the result).
    #[test]
    fn submodule_registry_unique_and_in_manifest() {
        let hp_manifest = manifest_paths("has_permission");
        let q_manifest = manifest_paths("permission_query_conditions");
        let mut owner: BTreeMap<(&str, &str), &str> = BTreeMap::new();
        for m in SUBMODULES {
            for p in m.ported_has_permission {
                assert!(
                    hp_manifest.iter().any(|x| x == p),
                    "{}: {p} is not in the manifest",
                    m.name
                );
                assert!(
                    (m.has_permission)(p).is_some(),
                    "{}: {p} has no implementation",
                    m.name
                );
                assert!(ported_has_permission(p).is_some());
                if let Some(prev) = owner.insert(("has_permission", p), m.name) {
                    panic!("{p} claimed by {prev} and {}", m.name);
                }
            }
            for p in m.ported_query {
                assert!(
                    q_manifest.iter().any(|x| x == p),
                    "{}: {p} is not in the manifest",
                    m.name
                );
                assert!(
                    (m.query_conditions)(p).is_some(),
                    "{}: {p} has no implementation",
                    m.name
                );
                assert!(ported_query_conditions(p).is_some());
                if let Some(prev) = owner.insert(("query", p), m.name) {
                    panic!("{p} claimed by {prev} and {}", m.name);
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
