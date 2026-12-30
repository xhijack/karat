//! Role Permission Manager: `frappe/core/page/permission_manager/permission_manager.py` (M5 S15, FR-DESK-9,
//! docs/m5/users.md 2.1 C and 2.5). All methods are `only_for("System Manager")` (403 `PermissionError` without
//! `_server_messages`).
//!
//! | Method | Upstream |
//! | --- | --- |
//! | `get_roles_and_doctypes` | `permission_manager.py:get_roles_and_doctypes` 29-77 |
//! | `get_permissions` | `get_permissions` 80-111 |
//! | `get_users_with_role` | `get_users_with_role` 186-189 (`utils/user.py:get_users_with_role`) |
//! | `get_standard_permissions` | `get_standard_permissions` 192-201 (`modules/import_file.py:get_file_path`, `read_doc_from_file`) |
//! | `add` | `add` 115-118 (`permissions.add_permission`, [`karat_doc::perm_admin::add_permission`]) |
//! | `update` | `update` 121-159 (`permissions.update_permission_property`) |
//! | `remove` | `remove` 162-176 ([`karat_doc::perm_admin::remove_permission`]) |
//! | `reset` | `reset` 179-183 (`permissions.reset_perms`, `doctype.clear_permissions_cache`) |

use crate::boot::query::row_json;
use crate::rest::{self, DocTarget};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::Row;
use karat_db::query::{ExecuteArgs, run_list};
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_meta::query_env::CtxEnv;
use karat_perm::perm_list;
use karat_perm::roles::{AUTOMATIC_ROLES, only_for};
use serde_json::{Map, Value as Json, json};

/// The path prefix of the `permission_manager` page's methods.
pub const PM: &str = "frappe.core.page.permission_manager.permission_manager";

/// `not_allowed_in_permission_manager`.
pub const NOT_ALLOWED_IN_PERMISSION_MANAGER: [&str; 3] = ["DocType", "Patch Log", "Module Def"];

/// `frappe.only_for("System Manager")` without a message.
pub async fn only_system_manager(ctx: &mut Ctx) -> FrappeResult<()> {
    only_for(ctx, &["System Manager"], false).await
}

/// Code points whose Python `str.casefold()` differs from `str.lower()` (ascending, binary searched), generated
/// with CPython of the oracle image `karat-oracle:v16.63.1`:
///
/// ```text
/// docker run --rm --network none -i --entrypoint /home/frappe/frappe-bench/env/bin/python karat-oracle:v16.63.1 -I - \
///   <<< 'for cp in range(0x110000): c = chr(cp); ... c.casefold() != c.lower() ...'
/// ```
///
/// (full script in docs/m5/handoff-s15.md, section "Upstream map"). Other code points: `char::to_lowercase` per
/// character (without the final sigma context, the same as `casefold`).
// python 3.14.8, unicodedata 16.0.0: 297 code points
const CASEFOLD_SPECIAL: &[(char, &str)] = &[
    ('\u{b5}', "\u{3bc}"),
    ('\u{df}', "\u{73}\u{73}"),
    ('\u{149}', "\u{2bc}\u{6e}"),
    ('\u{17f}', "\u{73}"),
    ('\u{1f0}', "\u{6a}\u{30c}"),
    ('\u{345}', "\u{3b9}"),
    ('\u{390}', "\u{3b9}\u{308}\u{301}"),
    ('\u{3b0}', "\u{3c5}\u{308}\u{301}"),
    ('\u{3c2}', "\u{3c3}"),
    ('\u{3d0}', "\u{3b2}"),
    ('\u{3d1}', "\u{3b8}"),
    ('\u{3d5}', "\u{3c6}"),
    ('\u{3d6}', "\u{3c0}"),
    ('\u{3f0}', "\u{3ba}"),
    ('\u{3f1}', "\u{3c1}"),
    ('\u{3f5}', "\u{3b5}"),
    ('\u{587}', "\u{565}\u{582}"),
    ('\u{13a0}', "\u{13a0}"),
    ('\u{13a1}', "\u{13a1}"),
    ('\u{13a2}', "\u{13a2}"),
    ('\u{13a3}', "\u{13a3}"),
    ('\u{13a4}', "\u{13a4}"),
    ('\u{13a5}', "\u{13a5}"),
    ('\u{13a6}', "\u{13a6}"),
    ('\u{13a7}', "\u{13a7}"),
    ('\u{13a8}', "\u{13a8}"),
    ('\u{13a9}', "\u{13a9}"),
    ('\u{13aa}', "\u{13aa}"),
    ('\u{13ab}', "\u{13ab}"),
    ('\u{13ac}', "\u{13ac}"),
    ('\u{13ad}', "\u{13ad}"),
    ('\u{13ae}', "\u{13ae}"),
    ('\u{13af}', "\u{13af}"),
    ('\u{13b0}', "\u{13b0}"),
    ('\u{13b1}', "\u{13b1}"),
    ('\u{13b2}', "\u{13b2}"),
    ('\u{13b3}', "\u{13b3}"),
    ('\u{13b4}', "\u{13b4}"),
    ('\u{13b5}', "\u{13b5}"),
    ('\u{13b6}', "\u{13b6}"),
    ('\u{13b7}', "\u{13b7}"),
    ('\u{13b8}', "\u{13b8}"),
    ('\u{13b9}', "\u{13b9}"),
    ('\u{13ba}', "\u{13ba}"),
    ('\u{13bb}', "\u{13bb}"),
    ('\u{13bc}', "\u{13bc}"),
    ('\u{13bd}', "\u{13bd}"),
    ('\u{13be}', "\u{13be}"),
    ('\u{13bf}', "\u{13bf}"),
    ('\u{13c0}', "\u{13c0}"),
    ('\u{13c1}', "\u{13c1}"),
    ('\u{13c2}', "\u{13c2}"),
    ('\u{13c3}', "\u{13c3}"),
    ('\u{13c4}', "\u{13c4}"),
    ('\u{13c5}', "\u{13c5}"),
    ('\u{13c6}', "\u{13c6}"),
    ('\u{13c7}', "\u{13c7}"),
    ('\u{13c8}', "\u{13c8}"),
    ('\u{13c9}', "\u{13c9}"),
    ('\u{13ca}', "\u{13ca}"),
    ('\u{13cb}', "\u{13cb}"),
    ('\u{13cc}', "\u{13cc}"),
    ('\u{13cd}', "\u{13cd}"),
    ('\u{13ce}', "\u{13ce}"),
    ('\u{13cf}', "\u{13cf}"),
    ('\u{13d0}', "\u{13d0}"),
    ('\u{13d1}', "\u{13d1}"),
    ('\u{13d2}', "\u{13d2}"),
    ('\u{13d3}', "\u{13d3}"),
    ('\u{13d4}', "\u{13d4}"),
    ('\u{13d5}', "\u{13d5}"),
    ('\u{13d6}', "\u{13d6}"),
    ('\u{13d7}', "\u{13d7}"),
    ('\u{13d8}', "\u{13d8}"),
    ('\u{13d9}', "\u{13d9}"),
    ('\u{13da}', "\u{13da}"),
    ('\u{13db}', "\u{13db}"),
    ('\u{13dc}', "\u{13dc}"),
    ('\u{13dd}', "\u{13dd}"),
    ('\u{13de}', "\u{13de}"),
    ('\u{13df}', "\u{13df}"),
    ('\u{13e0}', "\u{13e0}"),
    ('\u{13e1}', "\u{13e1}"),
    ('\u{13e2}', "\u{13e2}"),
    ('\u{13e3}', "\u{13e3}"),
    ('\u{13e4}', "\u{13e4}"),
    ('\u{13e5}', "\u{13e5}"),
    ('\u{13e6}', "\u{13e6}"),
    ('\u{13e7}', "\u{13e7}"),
    ('\u{13e8}', "\u{13e8}"),
    ('\u{13e9}', "\u{13e9}"),
    ('\u{13ea}', "\u{13ea}"),
    ('\u{13eb}', "\u{13eb}"),
    ('\u{13ec}', "\u{13ec}"),
    ('\u{13ed}', "\u{13ed}"),
    ('\u{13ee}', "\u{13ee}"),
    ('\u{13ef}', "\u{13ef}"),
    ('\u{13f0}', "\u{13f0}"),
    ('\u{13f1}', "\u{13f1}"),
    ('\u{13f2}', "\u{13f2}"),
    ('\u{13f3}', "\u{13f3}"),
    ('\u{13f4}', "\u{13f4}"),
    ('\u{13f5}', "\u{13f5}"),
    ('\u{13f8}', "\u{13f0}"),
    ('\u{13f9}', "\u{13f1}"),
    ('\u{13fa}', "\u{13f2}"),
    ('\u{13fb}', "\u{13f3}"),
    ('\u{13fc}', "\u{13f4}"),
    ('\u{13fd}', "\u{13f5}"),
    ('\u{1c80}', "\u{432}"),
    ('\u{1c81}', "\u{434}"),
    ('\u{1c82}', "\u{43e}"),
    ('\u{1c83}', "\u{441}"),
    ('\u{1c84}', "\u{442}"),
    ('\u{1c85}', "\u{442}"),
    ('\u{1c86}', "\u{44a}"),
    ('\u{1c87}', "\u{463}"),
    ('\u{1c88}', "\u{a64b}"),
    ('\u{1e96}', "\u{68}\u{331}"),
    ('\u{1e97}', "\u{74}\u{308}"),
    ('\u{1e98}', "\u{77}\u{30a}"),
    ('\u{1e99}', "\u{79}\u{30a}"),
    ('\u{1e9a}', "\u{61}\u{2be}"),
    ('\u{1e9b}', "\u{1e61}"),
    ('\u{1e9e}', "\u{73}\u{73}"),
    ('\u{1f50}', "\u{3c5}\u{313}"),
    ('\u{1f52}', "\u{3c5}\u{313}\u{300}"),
    ('\u{1f54}', "\u{3c5}\u{313}\u{301}"),
    ('\u{1f56}', "\u{3c5}\u{313}\u{342}"),
    ('\u{1f80}', "\u{1f00}\u{3b9}"),
    ('\u{1f81}', "\u{1f01}\u{3b9}"),
    ('\u{1f82}', "\u{1f02}\u{3b9}"),
    ('\u{1f83}', "\u{1f03}\u{3b9}"),
    ('\u{1f84}', "\u{1f04}\u{3b9}"),
    ('\u{1f85}', "\u{1f05}\u{3b9}"),
    ('\u{1f86}', "\u{1f06}\u{3b9}"),
    ('\u{1f87}', "\u{1f07}\u{3b9}"),
    ('\u{1f88}', "\u{1f00}\u{3b9}"),
    ('\u{1f89}', "\u{1f01}\u{3b9}"),
    ('\u{1f8a}', "\u{1f02}\u{3b9}"),
    ('\u{1f8b}', "\u{1f03}\u{3b9}"),
    ('\u{1f8c}', "\u{1f04}\u{3b9}"),
    ('\u{1f8d}', "\u{1f05}\u{3b9}"),
    ('\u{1f8e}', "\u{1f06}\u{3b9}"),
    ('\u{1f8f}', "\u{1f07}\u{3b9}"),
    ('\u{1f90}', "\u{1f20}\u{3b9}"),
    ('\u{1f91}', "\u{1f21}\u{3b9}"),
    ('\u{1f92}', "\u{1f22}\u{3b9}"),
    ('\u{1f93}', "\u{1f23}\u{3b9}"),
    ('\u{1f94}', "\u{1f24}\u{3b9}"),
    ('\u{1f95}', "\u{1f25}\u{3b9}"),
    ('\u{1f96}', "\u{1f26}\u{3b9}"),
    ('\u{1f97}', "\u{1f27}\u{3b9}"),
    ('\u{1f98}', "\u{1f20}\u{3b9}"),
    ('\u{1f99}', "\u{1f21}\u{3b9}"),
    ('\u{1f9a}', "\u{1f22}\u{3b9}"),
    ('\u{1f9b}', "\u{1f23}\u{3b9}"),
    ('\u{1f9c}', "\u{1f24}\u{3b9}"),
    ('\u{1f9d}', "\u{1f25}\u{3b9}"),
    ('\u{1f9e}', "\u{1f26}\u{3b9}"),
    ('\u{1f9f}', "\u{1f27}\u{3b9}"),
    ('\u{1fa0}', "\u{1f60}\u{3b9}"),
    ('\u{1fa1}', "\u{1f61}\u{3b9}"),
    ('\u{1fa2}', "\u{1f62}\u{3b9}"),
    ('\u{1fa3}', "\u{1f63}\u{3b9}"),
    ('\u{1fa4}', "\u{1f64}\u{3b9}"),
    ('\u{1fa5}', "\u{1f65}\u{3b9}"),
    ('\u{1fa6}', "\u{1f66}\u{3b9}"),
    ('\u{1fa7}', "\u{1f67}\u{3b9}"),
    ('\u{1fa8}', "\u{1f60}\u{3b9}"),
    ('\u{1fa9}', "\u{1f61}\u{3b9}"),
    ('\u{1faa}', "\u{1f62}\u{3b9}"),
    ('\u{1fab}', "\u{1f63}\u{3b9}"),
    ('\u{1fac}', "\u{1f64}\u{3b9}"),
    ('\u{1fad}', "\u{1f65}\u{3b9}"),
    ('\u{1fae}', "\u{1f66}\u{3b9}"),
    ('\u{1faf}', "\u{1f67}\u{3b9}"),
    ('\u{1fb2}', "\u{1f70}\u{3b9}"),
    ('\u{1fb3}', "\u{3b1}\u{3b9}"),
    ('\u{1fb4}', "\u{3ac}\u{3b9}"),
    ('\u{1fb6}', "\u{3b1}\u{342}"),
    ('\u{1fb7}', "\u{3b1}\u{342}\u{3b9}"),
    ('\u{1fbc}', "\u{3b1}\u{3b9}"),
    ('\u{1fbe}', "\u{3b9}"),
    ('\u{1fc2}', "\u{1f74}\u{3b9}"),
    ('\u{1fc3}', "\u{3b7}\u{3b9}"),
    ('\u{1fc4}', "\u{3ae}\u{3b9}"),
    ('\u{1fc6}', "\u{3b7}\u{342}"),
    ('\u{1fc7}', "\u{3b7}\u{342}\u{3b9}"),
    ('\u{1fcc}', "\u{3b7}\u{3b9}"),
    ('\u{1fd2}', "\u{3b9}\u{308}\u{300}"),
    ('\u{1fd3}', "\u{3b9}\u{308}\u{301}"),
    ('\u{1fd6}', "\u{3b9}\u{342}"),
    ('\u{1fd7}', "\u{3b9}\u{308}\u{342}"),
    ('\u{1fe2}', "\u{3c5}\u{308}\u{300}"),
    ('\u{1fe3}', "\u{3c5}\u{308}\u{301}"),
    ('\u{1fe4}', "\u{3c1}\u{313}"),
    ('\u{1fe6}', "\u{3c5}\u{342}"),
    ('\u{1fe7}', "\u{3c5}\u{308}\u{342}"),
    ('\u{1ff2}', "\u{1f7c}\u{3b9}"),
    ('\u{1ff3}', "\u{3c9}\u{3b9}"),
    ('\u{1ff4}', "\u{3ce}\u{3b9}"),
    ('\u{1ff6}', "\u{3c9}\u{342}"),
    ('\u{1ff7}', "\u{3c9}\u{342}\u{3b9}"),
    ('\u{1ffc}', "\u{3c9}\u{3b9}"),
    ('\u{ab70}', "\u{13a0}"),
    ('\u{ab71}', "\u{13a1}"),
    ('\u{ab72}', "\u{13a2}"),
    ('\u{ab73}', "\u{13a3}"),
    ('\u{ab74}', "\u{13a4}"),
    ('\u{ab75}', "\u{13a5}"),
    ('\u{ab76}', "\u{13a6}"),
    ('\u{ab77}', "\u{13a7}"),
    ('\u{ab78}', "\u{13a8}"),
    ('\u{ab79}', "\u{13a9}"),
    ('\u{ab7a}', "\u{13aa}"),
    ('\u{ab7b}', "\u{13ab}"),
    ('\u{ab7c}', "\u{13ac}"),
    ('\u{ab7d}', "\u{13ad}"),
    ('\u{ab7e}', "\u{13ae}"),
    ('\u{ab7f}', "\u{13af}"),
    ('\u{ab80}', "\u{13b0}"),
    ('\u{ab81}', "\u{13b1}"),
    ('\u{ab82}', "\u{13b2}"),
    ('\u{ab83}', "\u{13b3}"),
    ('\u{ab84}', "\u{13b4}"),
    ('\u{ab85}', "\u{13b5}"),
    ('\u{ab86}', "\u{13b6}"),
    ('\u{ab87}', "\u{13b7}"),
    ('\u{ab88}', "\u{13b8}"),
    ('\u{ab89}', "\u{13b9}"),
    ('\u{ab8a}', "\u{13ba}"),
    ('\u{ab8b}', "\u{13bb}"),
    ('\u{ab8c}', "\u{13bc}"),
    ('\u{ab8d}', "\u{13bd}"),
    ('\u{ab8e}', "\u{13be}"),
    ('\u{ab8f}', "\u{13bf}"),
    ('\u{ab90}', "\u{13c0}"),
    ('\u{ab91}', "\u{13c1}"),
    ('\u{ab92}', "\u{13c2}"),
    ('\u{ab93}', "\u{13c3}"),
    ('\u{ab94}', "\u{13c4}"),
    ('\u{ab95}', "\u{13c5}"),
    ('\u{ab96}', "\u{13c6}"),
    ('\u{ab97}', "\u{13c7}"),
    ('\u{ab98}', "\u{13c8}"),
    ('\u{ab99}', "\u{13c9}"),
    ('\u{ab9a}', "\u{13ca}"),
    ('\u{ab9b}', "\u{13cb}"),
    ('\u{ab9c}', "\u{13cc}"),
    ('\u{ab9d}', "\u{13cd}"),
    ('\u{ab9e}', "\u{13ce}"),
    ('\u{ab9f}', "\u{13cf}"),
    ('\u{aba0}', "\u{13d0}"),
    ('\u{aba1}', "\u{13d1}"),
    ('\u{aba2}', "\u{13d2}"),
    ('\u{aba3}', "\u{13d3}"),
    ('\u{aba4}', "\u{13d4}"),
    ('\u{aba5}', "\u{13d5}"),
    ('\u{aba6}', "\u{13d6}"),
    ('\u{aba7}', "\u{13d7}"),
    ('\u{aba8}', "\u{13d8}"),
    ('\u{aba9}', "\u{13d9}"),
    ('\u{abaa}', "\u{13da}"),
    ('\u{abab}', "\u{13db}"),
    ('\u{abac}', "\u{13dc}"),
    ('\u{abad}', "\u{13dd}"),
    ('\u{abae}', "\u{13de}"),
    ('\u{abaf}', "\u{13df}"),
    ('\u{abb0}', "\u{13e0}"),
    ('\u{abb1}', "\u{13e1}"),
    ('\u{abb2}', "\u{13e2}"),
    ('\u{abb3}', "\u{13e3}"),
    ('\u{abb4}', "\u{13e4}"),
    ('\u{abb5}', "\u{13e5}"),
    ('\u{abb6}', "\u{13e6}"),
    ('\u{abb7}', "\u{13e7}"),
    ('\u{abb8}', "\u{13e8}"),
    ('\u{abb9}', "\u{13e9}"),
    ('\u{abba}', "\u{13ea}"),
    ('\u{abbb}', "\u{13eb}"),
    ('\u{abbc}', "\u{13ec}"),
    ('\u{abbd}', "\u{13ed}"),
    ('\u{abbe}', "\u{13ee}"),
    ('\u{abbf}', "\u{13ef}"),
    ('\u{fb00}', "\u{66}\u{66}"),
    ('\u{fb01}', "\u{66}\u{69}"),
    ('\u{fb02}', "\u{66}\u{6c}"),
    ('\u{fb03}', "\u{66}\u{66}\u{69}"),
    ('\u{fb04}', "\u{66}\u{66}\u{6c}"),
    ('\u{fb05}', "\u{73}\u{74}"),
    ('\u{fb06}', "\u{73}\u{74}"),
    ('\u{fb13}', "\u{574}\u{576}"),
    ('\u{fb14}', "\u{574}\u{565}"),
    ('\u{fb15}', "\u{574}\u{56b}"),
    ('\u{fb16}', "\u{57e}\u{576}"),
    ('\u{fb17}', "\u{574}\u{56d}"),
];

/// Python `str.casefold()` (the sort key `label.casefold()`).
pub fn casefold_key(s: &str) -> String {
    if s.is_ascii() {
        return s.to_ascii_lowercase();
    }
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match CASEFOLD_SPECIAL.binary_search_by_key(&c, |(k, _)| *k) {
            Ok(i) => out.push_str(CASEFOLD_SPECIAL[i].1),
            Err(_) => out.extend(c.to_lowercase()),
        }
    }
    out
}

/// The domain clause `restrict_to_domain IS NULL OR = '' OR IN (active_domains)` (`frappe.get_active_domains()`
/// always contains `""`).
fn domain_condition(domains: &[String], params: &mut Vec<Value>) -> String {
    let mut s = String::from("(`restrict_to_domain` IS NULL OR `restrict_to_domain` = ''");
    if !domains.is_empty() {
        s.push_str(" OR `restrict_to_domain` IN (");
        s.push_str(&vec!["?"; domains.len()].join(", "));
        s.push(')');
        params.extend(domains.iter().map(|d| Value::from(d.as_str())));
    }
    s.push(')');
    s
}

/// The `name` column of the query result as strings.
fn names(rows: Vec<Row>) -> Vec<String> {
    rows.into_iter()
        .filter_map(|r| match r.get("name") {
            Some(Value::Str(s)) => Some(s.clone()),
            _ => None,
        })
        .collect()
}

/// `[{"label": _(name), "value": name}]` sorted by `label.casefold()` (Python stable sort; `_()` of language `en`
/// is the identity, S-MISC-05).
fn label_values(mut names: Vec<String>) -> Json {
    names.sort_by_cached_key(|n| casefold_key(n));
    Json::Array(
        names
            .into_iter()
            .map(|n| json!({ "label": n, "value": n }))
            .collect(),
    )
}

/// `get_roles_and_doctypes()`.
fn get_roles_and_doctypes<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        only_system_manager(ctx).await?;
        let domains = karat_perm::boot::active_domains(ctx).await?;

        // DocType: `istable = 0`, not in `not_allowed_in_permission_manager`, active domains; without ORDER BY.
        let mut params: Vec<Value> = NOT_ALLOWED_IN_PERMISSION_MANAGER
            .iter()
            .map(|d| Value::from(*d))
            .collect();
        let cond = domain_condition(&domains, &mut params);
        let sql = format!(
            "SELECT `name` FROM `tabDocType` WHERE `istable` = 0 AND `name` NOT IN (?, ?, ?) AND {cond}"
        );
        let doctypes = names(karat_db::sql(&mut ctx.db, &sql, &params).await?);

        // Role: without `Administrator`; for a non-Administrator also without custom User Type roles and
        // `AUTOMATIC_ROLES`.
        let mut restricted: Vec<Value> = vec![Value::from("Administrator")];
        if ctx.user != "Administrator" {
            let a = ExecuteArgs::new()
                .set("filters", json!({ "is_standard": 0 }))
                .set("fields", json!(["role"]));
            for row in run_list(&mut CtxEnv::new(ctx), "User Type", a).await? {
                // `row.role` can be None: pypika `notin([..., None])` writes `NULL` in the list, so `NOT IN`
                // is never true (empty role list), the same as upstream.
                restricted.push(row.get("role").cloned().unwrap_or(Value::Null));
            }
            restricted.extend(AUTOMATIC_ROLES.iter().map(|r| Value::from(*r)));
        }
        let mut params = restricted.clone();
        let placeholders = vec!["?"; restricted.len()].join(", ");
        let cond = domain_condition(&domains, &mut params);
        let sql = format!(
            "SELECT `name` FROM `tabRole` WHERE `name` NOT IN ({placeholders}) AND `disabled` = 0 AND {cond}"
        );
        let roles = names(karat_db::sql(&mut ctx.db, &sql, &params).await?);

        let ptype_map = crate::boot::user::doctype_ptype_map(ctx).await?;
        let ptype_map: Map<String, Json> = ptype_map
            .into_iter()
            .map(|(dt, list)| {
                (
                    dt,
                    Json::Array(list.into_iter().map(Json::String).collect()),
                )
            })
            .collect();
        Ok(Some(json!({
            "doctypes": label_values(doctypes),
            "roles": label_values(roles),
            "doctype_ptype_map": ptype_map,
        })))
    })
}

/// The string value of a row column.
fn row_str<'r>(row: &'r Row, key: &str) -> Option<&'r str> {
    match row.get(key) {
        Some(Value::Str(s)) => Some(s.as_str()),
        _ => None,
    }
}

/// `frappe.get_all(perm_doctype, fields="*", filters=filters, order_by="permlevel")`.
async fn perms_by_level(
    ctx: &mut Ctx,
    perm_doctype: &str,
    filters: Json,
) -> FrappeResult<Vec<Row>> {
    let a = ExecuteArgs::new()
        .set("fields", json!("*"))
        .set("filters", filters)
        .set("order_by", json!("permlevel"));
    Ok(run_list(&mut CtxEnv::new(ctx), perm_doctype, a).await?)
}

/// `get_permissions(doctype=None, role=None)`: the rule rows plus `linked_doctypes` (`permissions.
/// get_linked_doctypes`, cached per `parent` within one call; `DoesNotExistError` -> `clear_last_message`, then
/// that row is skipped without the extra keys), `is_submittable`, and `in_create` from the meta.
pub async fn permissions_for(
    ctx: &mut Ctx,
    doctype: Option<&str>,
    role: Option<&str>,
) -> FrappeResult<Vec<Map<String, Json>>> {
    let rows: Vec<Row> = if let Some(role) = role.filter(|r| !r.is_empty()) {
        let all = perm_list::get_all_perms(ctx, role).await?;
        match doctype.filter(|d| !d.is_empty()) {
            Some(dt) => all
                .into_iter()
                .filter(|p| row_str(p, "parent") == Some(dt))
                .collect(),
            None => all,
        }
    } else {
        let mut filters = Map::new();
        filters.insert(
            "parent".into(),
            doctype.map_or(Json::Null, |d| Json::String(d.to_owned())),
        );
        if ctx.user != "Administrator" {
            let a = ExecuteArgs::new()
                .set("filters", json!({ "is_custom": 1 }))
                .set("fields", json!(["name"]));
            let custom: Vec<Json> = run_list(&mut CtxEnv::new(ctx), "Role", a)
                .await?
                .into_iter()
                .map(|r| r.get("name").map_or(Json::Null, Value::to_json))
                .collect();
            filters.insert("role".into(), json!(["not in", custom]));
        }
        let filters = Json::Object(filters);
        let custom = perms_by_level(ctx, "Custom DocPerm", filters.clone()).await?;
        if custom.is_empty() {
            perms_by_level(ctx, "DocPerm", filters).await?
        } else {
            custom
        }
    };

    let mut linked: Map<String, Json> = Map::new();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let mut d = row_json(&row);
        let parent = row_str(&row, "parent").map(str::to_owned);
        if let Some(parent) = parent {
            if !linked.contains_key(&parent) {
                let before = ctx.message_log.len();
                match perm_list::get_linked_doctypes(ctx, &parent).await {
                    Ok(l) => {
                        linked.insert(parent.clone(), perm_list::linked_doctypes_json(&l));
                    }
                    Err(e) if e.exc.is_a(ExcType::DoesNotExistError) => {
                        // `frappe.clear_last_message()` (the message of that `throw`), then `continue`.
                        ctx.message_log.truncate(before);
                        out.push(d);
                        continue;
                    }
                    Err(e) => return Err(e),
                }
            }
            d.insert(
                "linked_doctypes".into(),
                linked.get(&parent).cloned().unwrap_or(Json::Null),
            );
            let meta = karat_meta::get_meta(ctx, &parent).await?;
            d.insert(
                "is_submittable".into(),
                meta.get("is_submittable")
                    .map_or(Json::Null, Value::to_json),
            );
            d.insert(
                "in_create".into(),
                meta.get("in_create").map_or(Json::Null, Value::to_json),
            );
        } else {
            // `d.parent` is None (a Custom DocPerm without `parent`, selected through `get_permissions(role=...)` ->
            // `get_all_perms`): `get_linked_doctypes(None)` -> `frappe.get_meta(None)` -> `Meta.load_from_db`
            // (`frappe.db.get_value("DocType", None, "*")` = None) -> `DoesNotExistError` "DocType None not found",
            // then `clear_last_message()` and `continue`: a row without the extra keys, without a message (OE 15 Dec
            // 2026).
            out.push(d);
            continue;
        }
        out.push(d);
    }
    Ok(out)
}

fn get_permissions<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        only_system_manager(ctx).await?;
        let doctype = args.str("doctype").map(str::to_owned);
        let role = args.str("role").map(str::to_owned);
        let out = permissions_for(ctx, doctype.as_deref(), role.as_deref()).await?;
        Ok(Some(Json::Array(
            out.into_iter().map(Json::Object).collect(),
        )))
    })
}

/// `get_users_with_role(role: str)`.
fn get_users_with_role<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        only_system_manager(ctx).await?;
        let role = args.str("role").unwrap_or_default().to_owned();
        let users = perm_list::get_users_with_role(ctx, &role).await?;
        Ok(Some(Json::Array(
            users.into_iter().map(Json::String).collect(),
        )))
    })
}

/// `get_standard_permissions(doctype: str)`: custom DocType -> `[p.as_dict() for p in frappe.get_doc("DocType",
/// doctype).permissions]` (loads the DocType document: the existing D-4 path, S-DOC-12); otherwise
/// `read_doc_from_file(get_file_path(meta.module, "DocType", doctype)).get("permissions")` from the app source
/// (`KARAT_APPS`, D-3), keys as they are in the JSON.
fn get_standard_permissions<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        only_system_manager(ctx).await?;
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let meta = karat_meta::get_meta(ctx, &doctype).await?;
        if meta.custom() {
            let loaded = rest::get_doc(ctx, "DocType", DocTarget::Name(json!(doctype))).await?;
            let mut out = Vec::new();
            for p in loaded
                .doc
                .children
                .get("permissions")
                .map(Vec::as_slice)
                .unwrap_or_default()
            {
                out.push(Json::Object(karat_doc::as_dict(
                    p,
                    &loaded.metas,
                    karat_doc::AsDict { no_nulls: false },
                )?));
            }
            return Ok(Some(Json::Array(out)));
        }
        let module = meta.module().unwrap_or_default().to_owned();
        let Some(paths) = karat_http::ServerPaths::of(ctx) else {
            return Err(FrappeError::internal(
                "get_standard_permissions outside the pipeline (ServerPaths)",
            ));
        };
        let apps = paths.apps.clone();
        let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
        let dir = karat_meta::modules::DoctypeDir::resolve(&apps, &installed, &module, &doctype)?;
        let rel = format!("{}/{}.json", dir.dir, karat_meta::modules::scrub(&doctype));
        let text = match apps.read_to_string(&dir.app, &rel) {
            Ok(Some(t)) => t,
            // `raise OSError("{} missing".format(path))`.
            Ok(None) => {
                return Err(FrappeError::new(
                    ExcType::OSError,
                    format!(
                        "{} missing",
                        karat_meta::modules::DoctypeDir::bench_path(&dir.app, &rel)
                    ),
                ));
            }
            Err(e) => return Err(FrappeError::internal(format!("read {rel}: {e}"))),
        };
        let doc: Json = karat_core::json::orjson_loads(&text).map_err(|e| {
            // `orjson.loads` fails: `print(f"bad json: {path}")`, then `raise` (`JSONDecodeError`, a subclass of
            // ValueError).
            FrappeError::new(ExcType::ValueError, e)
        })?;
        Ok(Some(doc.get("permissions").cloned().unwrap_or(Json::Null)))
    })
}

/// `add(parent: str, role: str, permlevel: int)`: `add_permission(parent, role, permlevel)`; the result is None.
fn add<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        only_system_manager(ctx).await?;
        let parent = args.str("parent").unwrap_or_default().to_owned();
        let role = args.get("role").cloned().unwrap_or(Json::Null);
        let permlevel = args.get("permlevel").cloned().unwrap_or(Json::Null);
        karat_doc::perm_admin::add_permission(ctx, &parent, &role, &permlevel, None).await?;
        Ok(None)
    })
}

/// `update(doctype, role, permlevel, ptype, value=None, if_owner=0)`: the ban on Report + If Owner is compared as
/// strings (`value == "1" and if_owner == "1"`; numeric JSON arguments pass, docs/m5/users.md J10, replicated),
/// then `update_permission_property`; `ptype == "if_owner" and value == "1"` -> repeated with `report = "0"`. The
/// result is `"refresh"` if `setup_custom_perms` has just copied the standard rules.
///
/// `frappe.db.after_commit.add(clear_cache)` (`frappe.clear_cache(doctype=doctype)` after commit) is not queued
/// separately: `Custom DocPerm.on_update` and `clear_permissions_cache` on the same path have already called
/// [`karat_meta::cache::clear_doctype_cache`], which repeats the drop after commit and rollback by itself
/// (interfaces.md section 2, M5-D11 a); `reset_metadata_version` after commit only changes a random hash.
fn update<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        only_system_manager(ctx).await?;
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let role = args.get("role").cloned().unwrap_or(Json::Null);
        let permlevel = args.get("permlevel").cloned().unwrap_or(Json::Null);
        let ptype = args.str("ptype").unwrap_or_default().to_owned();
        let value = args.get("value").cloned().unwrap_or(Json::Null);
        let if_owner = args.get("if_owner").cloned().unwrap_or(json!(0));
        let one = json!("1");
        if ptype == "report" && value == one && if_owner == one {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "Cannot set 'Report' permission if 'Only If Creator' permission is set",
            ));
        }
        let out = karat_doc::perm_admin::update_permission_property(
            ctx, &doctype, &role, &permlevel, &ptype, &value, true,
        )
        .await?;
        if ptype == "if_owner" && value == one {
            karat_doc::perm_admin::update_permission_property(
                ctx,
                &doctype,
                &role,
                &permlevel,
                "report",
                &json!("0"),
                true,
            )
            .await?;
        }
        Ok(out.then(|| json!("refresh")))
    })
}

/// `remove(doctype, role, permlevel, if_owner=0)`.
fn remove<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        only_system_manager(ctx).await?;
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let role = args.get("role").cloned().unwrap_or(Json::Null);
        let permlevel = args.get("permlevel").cloned().unwrap_or(Json::Null);
        let if_owner = args.get("if_owner").cloned().unwrap_or(json!(0));
        karat_doc::perm_admin::remove_permission(ctx, &doctype, &role, &permlevel, &if_owner)
            .await?;
        Ok(None)
    })
}

/// `reset(doctype)`: `reset_perms(doctype)`, then `clear_permissions_cache(doctype)`.
fn reset<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        only_system_manager(ctx).await?;
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        karat_doc::perm_admin::reset_perms(ctx, &doctype).await?;
        karat_doc::perm_admin::clear_permissions_cache(ctx, &doctype).await?;
        Ok(None)
    })
}

/// `str | int` (`if_owner`).
const STR_INT: ParamType = ParamType::StrOrInt;
/// `str | int | None` (`value`).
const STR_INT_NONE: ParamType = ParamType::Union(&[Atom::Str, Atom::Int, Atom::None]);

pub fn register(reg: &mut Registry) {
    let p = |name: &str| format!("{PM}.{name}");
    reg.method(MethodSpec::new(&p("add"), add).params(&[
        Param::required("parent", ParamType::Str),
        Param::required("role", ParamType::Str),
        Param::required("permlevel", ParamType::Int),
    ]));
    reg.method(MethodSpec::new(&p("update"), update).params(&[
        Param::required("doctype", ParamType::Str),
        Param::required("role", ParamType::Str),
        Param::required("permlevel", ParamType::Int),
        Param::required("ptype", ParamType::Str),
        Param::with_default("value", STR_INT_NONE),
        Param::with_default("if_owner", STR_INT),
    ]));
    reg.method(MethodSpec::new(&p("remove"), remove).params(&[
        Param::required("doctype", ParamType::Str),
        Param::required("role", ParamType::Str),
        Param::required("permlevel", ParamType::Int),
        Param::with_default("if_owner", STR_INT),
    ]));
    reg.method(
        MethodSpec::new(&p("reset"), reset).params(&[Param::required("doctype", ParamType::Str)]),
    );
    reg.method(MethodSpec::new(
        &p("get_roles_and_doctypes"),
        get_roles_and_doctypes,
    ));
    reg.method(
        MethodSpec::new(&p("get_permissions"), get_permissions).params(&[
            Param::optional("doctype", ParamType::Str),
            Param::optional("role", ParamType::Str),
        ]),
    );
    reg.method(
        MethodSpec::new(&p("get_users_with_role"), get_users_with_role)
            .params(&[Param::required("role", ParamType::Str)]),
    );
    reg.method(
        MethodSpec::new(&p("get_standard_permissions"), get_standard_permissions)
            .params(&[Param::required("doctype", ParamType::Str)]),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn casefold_key_ascii_and_stable_sort() {
        assert_eq!(casefold_key("KT Simple"), "kt simple");
        // `"Straße".casefold() == "strasse"`, `"ΑΣ".casefold() == "ασ"` (without the final sigma), Cherokee to upper
        // case.
        assert_eq!(casefold_key("Straße"), "strasse");
        assert_eq!(casefold_key("ΑΣ"), "ασ");
        assert_eq!(casefold_key("\u{ab70}"), "\u{13a0}");
        assert!(CASEFOLD_SPECIAL.windows(2).all(|w| w[0].0 < w[1].0));
        assert_eq!(CASEFOLD_SPECIAL.len(), 297);
        let v = label_values(vec!["b".into(), "A".into(), "a".into(), "C".into()]);
        let order: Vec<&str> = v
            .as_array()
            .map(|a| a.iter().filter_map(|x| x["value"].as_str()).collect())
            .unwrap_or_default();
        // Stable sort: `A` and `a` have the same key, the input order is kept.
        assert_eq!(order, ["A", "a", "b", "C"]);
    }

    #[test]
    fn domain_clause() {
        let mut p = Vec::new();
        let s = domain_condition(&["".to_owned()], &mut p);
        assert_eq!(
            s,
            "(`restrict_to_domain` IS NULL OR `restrict_to_domain` = '' OR `restrict_to_domain` IN (?))"
        );
        assert_eq!(p.len(), 1);
    }
}
