//! Apps screen (FR-AUTH-1, `home_page` of login and boot): port of `apps.py:get_apps`, `get_route`, `is_desk_apps`,
//! `get_default_path`, `get_default_app`, `get_incomplete_setup_route`, and
//! `installed_applications.py:get_setup_wizard_completed_apps`, `get_setup_wizard_not_required_apps`,
//! `get_setup_wizard_pending_apps`.
//!
//! The `add_to_apps_screen` hook is read from the D-12 manifest of each app; `has_permission` runs through the Rust
//! port (`frappe.permissions.check_app_permission`) or the `Callable::AppPermission` of a Rust app; any other path is
//! answered with D-4 (STUB S-AUTH-14).

use karat_core::pystr::repr_str;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_http::pipeline::Attr;
use karat_http::pymodule::Lookup;
use karat_sdk::app::{Callable, site_callable};
use serde_json::{Map, Value as Json};

/// The only `has_permission` that frappe has.
const CHECK_APP_PERMISSION: &str = "frappe.permissions.check_app_permission";

/// An `Installed Application` row (child of `Installed Applications.installed_applications`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledApp {
    pub app_name: String,
    pub has_setup_wizard: bool,
    pub is_setup_complete: bool,
}

/// `frappe.client_cache.get_doc("Installed Applications").installed_applications` (`idx` order).
pub async fn installed_applications(ctx: &mut Ctx) -> FrappeResult<Vec<InstalledApp>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `app_name`, `has_setup_wizard`, `is_setup_complete` from `tabInstalled Application` \
         where `parent` = 'Installed Applications' and `parenttype` = 'Installed Applications' \
         and `parentfield` = 'installed_applications' order by `idx`",
        &[],
    )
    .await?;
    let flag =
        |r: &karat_db::Row, k: &str| r.get(k).and_then(Value::as_i64).is_some_and(|v| v != 0);
    Ok(rows
        .iter()
        .map(|r| InstalledApp {
            app_name: match r.get("app_name") {
                Some(Value::Str(s)) => s.clone(),
                _ => String::new(),
            },
            has_setup_wizard: flag(r, "has_setup_wizard"),
            is_setup_complete: flag(r, "is_setup_complete"),
        })
        .collect())
}

/// Result of [`get_apps`] in `ctx.ext`.
struct RequestCache(Vec<Json>);

/// `apps.py:get_apps()` with `@request_cache` (`utils/caching.py:54-66`): once per `Ctx`. The key is the function and
/// its arguments, not the user, and errors are not stored. `frappe.local.request_cache` is created by every
/// `frappe.init` (`__init__.py:211`), so jobs and the CLI use it too; one `Ctx` equals one `init`.
/// `frappe.clear_cache()` empties it, but no path calls `get_apps` both before and after that in the same request.
pub async fn get_apps(ctx: &mut Ctx) -> FrappeResult<Vec<Json>> {
    if let Some(cached) = ctx.ext.get::<RequestCache>() {
        return Ok(cached.0.clone());
    }
    let apps = load_apps(ctx).await?;
    ctx.ext.insert(RequestCache(apps.clone()));
    Ok(apps)
}

/// Body of `get_apps`: installed apps (`installed_apps` order) whose setup wizard is complete or not required (or the
/// user is a System Manager), except frappe, with an `add_to_apps_screen` entry that passes `has_permission`.
async fn load_apps(ctx: &mut Ctx) -> FrappeResult<Vec<Json>> {
    let apps = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    let mut setup: Option<Vec<InstalledApp>> = None;
    let mut is_system_manager: Option<bool> = None;
    let mut out = Vec::new();
    for app in apps.iter() {
        // The first and second conditions are checked before the roles (Python's `and` stops early).
        if setup.is_none() {
            setup = Some(installed_applications(ctx).await?);
        }
        let rows = setup.as_deref().unwrap_or_default();
        let completed = rows
            .iter()
            .any(|a| a.app_name == *app && a.has_setup_wizard && a.is_setup_complete);
        let not_required = rows
            .iter()
            .any(|a| a.app_name == *app && !a.has_setup_wizard);
        if !completed && !not_required {
            let sm = match is_system_manager {
                Some(v) => v,
                None => {
                    let roles = karat_perm::roles::session_roles(ctx).await?;
                    let v = roles.iter().any(|r| r == "System Manager");
                    is_system_manager = Some(v);
                    v
                }
            };
            if !sm {
                continue;
            }
        }
        if app == "frappe" {
            continue;
        }
        let hooks = karat_sdk::hooks::app_hooks(app).map_err(FrappeError::internal)?;
        for detail in hooks.list("add_to_apps_screen") {
            let Some(detail) = detail.as_object() else {
                continue;
            };
            if let Some(path) = detail
                .get("has_permission")
                .filter(|v| karat_core::pystr::truthy(v))
                && !entry_allowed(ctx, app, path).await?
            {
                continue;
            }
            out.push(app_entry(app, detail));
        }
    }
    Ok(out)
}

/// One `get_apps` entry (`title` and `setup_wizard_text` through `_()`, the identity for `en`).
fn app_entry(app: &str, detail: &Map<String, Json>) -> Json {
    let get = |k: &str| detail.get(k).cloned().unwrap_or(Json::Null);
    let setup_text = detail
        .get("setup_wizard_text")
        .filter(|v| karat_core::pystr::truthy(v))
        .cloned()
        .unwrap_or(Json::Null);
    let mut m = Map::new();
    m.insert("name".into(), Json::String(app.to_owned()));
    m.insert("logo".into(), get("logo"));
    m.insert("title".into(), get("title"));
    m.insert("route".into(), get("route"));
    m.insert("setup_wizard_text".into(), setup_text);
    Json::Object(m)
}

/// `frappe.get_attr(has_permission_path)()` for an `add_to_apps_screen` entry: the frappe port or the
/// `Callable::AppPermission` of a Rust app. None if the path has no implementation in this binary.
pub async fn call_app_permission(ctx: &mut Ctx, path: &str) -> FrappeResult<Option<bool>> {
    if path == CHECK_APP_PERMISSION {
        return Ok(Some(karat_perm::roles::check_app_permission(ctx).await?));
    }
    match site_callable(ctx, path).await? {
        Some(Callable::AppPermission(hook)) => Ok(Some(hook(ctx).await?)),
        _ => Ok(None),
    }
}

/// `has_permission` of one entry. The `try` in `get_apps` (54-72) wraps `frappe.get_attr` and its call: any error,
/// including `AppNotInstalledError`, becomes an Error Log and the entry is skipped. D-4 is not an upstream error, so it
/// propagates.
async fn entry_allowed(ctx: &mut Ctx, app: &str, path: &Json) -> FrappeResult<bool> {
    match app_permission(ctx, path).await {
        Err(e) if e.uncaught || e.exc == ExcType::NotImplementedError => Err(e),
        Err(mut e) => {
            ctx.absorb_pending_message(&mut e);
            let path = path.as_str().unwrap_or_default();
            let title = format!("Failed to call has_permission hook ({path}) for {app}");
            karat_sdk::error_log::log_error(ctx, &title, &e).await?;
            Ok(false)
        }
        allowed => allowed,
    }
}

async fn app_permission(ctx: &mut Ctx, path: &Json) -> FrappeResult<bool> {
    let path = path.as_str().unwrap_or_default();
    match call_app_permission(ctx, path).await? {
        Some(allowed) => Ok(allowed),
        // STUB S-AUTH-14: has_permission of add_to_apps_screen for an app that is not compiled into this binary.
        None => Err(ctx.not_implemented(format!("has_permission add_to_apps_screen {path}"))),
    }
}

/// D-4 precheck of [`get_apps`] without side effects (K-M5-63 b, K-M5-70): an `add_to_apps_screen` entry of an
/// installed app other than frappe whose `has_permission` is not ported yet (STUB S-AUTH-14), with the same message as
/// [`app_permission`]. Broader than `get_apps` (no setup wizard or System Manager condition), so a D-4 that could fall
/// after a mid-request commit (`get_default_path` in `set_user_info`/`update_password`) falls here first. The path of
/// an app that is not installed is not a D-4: `get_apps` logs its `AppNotInstalledError`.
///
/// The Error Log of a failing hook ([`entry_allowed`]) can also be a D-4 (S-DOC-08). Its guard is checked when there is
/// a hook that can fail and `user` reaches `get_apps`: `always`, or according to [`login_calls_get_apps`]. Without that
/// condition a Notification on Error Log would reject the login of every user.
pub async fn hooks_d4_precheck(ctx: &mut Ctx, user: &str, always: bool) -> FrappeResult<()> {
    let mut can_fail = false;
    let apps = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    for app in apps.iter().filter(|a| a.as_str() != "frappe") {
        let hooks = karat_sdk::hooks::app_hooks(app).map_err(FrappeError::internal)?;
        for detail in hooks.list("add_to_apps_screen") {
            let Some(path) = detail
                .as_object()
                .and_then(|d| d.get("has_permission"))
                .filter(|v| karat_core::pystr::truthy(v))
            else {
                continue;
            };
            if path.as_str() == Some(CHECK_APP_PERMISSION) {
                continue;
            }
            let answered = |p: &str| {
                !apps.iter().any(|a| p.split('.').next() == Some(a.as_str()))
                    || matches!(
                        karat_sdk::app::apps().callable(p),
                        Some(Callable::AppPermission(_))
                    )
            };
            can_fail = true;
            if !path.as_str().is_some_and(answered) {
                // STUB S-AUTH-14: same as [`app_permission`].
                return Err(ctx.not_implemented(format!(
                    "has_permission add_to_apps_screen {}",
                    path.as_str().unwrap_or_default()
                )));
            }
        }
    }
    if can_fail && (always || login_calls_get_apps(ctx, user).await?) {
        karat_sdk::error_log::precheck(ctx).await?;
    }
    Ok(())
}

/// `auth.py:set_user_info` (203-216) calls `get_default_path`: always for a Website User (also Guest), for a System
/// User only with `default_app`. The role home page and the default workspace, which come before it, are not
/// considered.
async fn login_calls_get_apps(ctx: &mut Ctx, user: &str) -> FrappeResult<bool> {
    let info = crate::user::get_user_info(ctx, user).await?;
    let website = info.is_some_and(|i| i.user_type.as_deref() == Some("Website User"));
    Ok(website || default_app_of(ctx, user).await?.is_some())
}

/// `apps.py:get_default_app()`: `User.default_app` of the session user, then `default_app` of System Settings.
pub async fn get_default_app(ctx: &mut Ctx) -> FrappeResult<Option<String>> {
    let user = ctx.user.clone();
    default_app_of(ctx, &user).await
}

async fn default_app_of(ctx: &mut Ctx, user: &str) -> FrappeResult<Option<String>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `default_app` from `tabUser` where `name` = ? limit 1",
        &[Value::from(user)],
    )
    .await?;
    let user_app = rows
        .into_iter()
        .next()
        .and_then(|r| match r.get("default_app") {
            Some(Value::Str(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        });
    Ok(user_app.or_else(|| {
        ctx.system_settings
            .get_str("default_app")
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    }))
}

/// `apps.py:get_route(app_name)`.
pub async fn get_route(ctx: &mut Ctx, app_name: &str) -> FrappeResult<String> {
    let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    if !installed.iter().any(|a| a == app_name) {
        return Ok("/apps".to_owned());
    }
    let hooks = karat_sdk::hooks::app_hooks(app_name).map_err(FrappeError::internal)?;
    let route = hooks
        .list("add_to_apps_screen")
        .iter()
        .filter_map(Json::as_object)
        .find(|a| a.get("name").and_then(Json::as_str) == Some(app_name))
        .and_then(|a| a.get("route"))
        .and_then(Json::as_str)
        .filter(|r| !r.is_empty())
        .map(str::to_owned);
    Ok(route.unwrap_or_else(|| "/apps".to_owned()))
}

/// `apps.py:get_incomplete_setup_route(current_app, app_route)`.
///
/// Upstream means to give the route of a prerequisite app whose setup wizard is not complete. In v16.63.1 that branch
/// is unreachable: `installed_applications.py:get_setup_wizard_pending_apps(apps)` overwrites its `apps` argument with
/// the Installed Applications document, so as soon as one app is not complete, `a in apps` raises `TypeError`. The
/// behaviour is replicated, not the intent: the answer is `app_route`, or a 500.
pub async fn get_incomplete_setup_route(
    ctx: &mut Ctx,
    current_app: &str,
    app_route: &str,
) -> FrappeResult<String> {
    check_app_hooks(ctx, current_app)?;
    let pending = installed_applications(ctx)
        .await?
        .iter()
        .any(|a| a.has_setup_wizard && !a.is_setup_complete);
    if pending {
        return Err(FrappeError::new(
            ExcType::TypeError,
            "argument of type 'InstalledApplications' is not a container or iterable",
        ));
    }
    Ok(app_route.to_owned())
}

/// `frappe.get_hooks("required_apps", app_name=app)`. The result is never used
/// ([`get_incomplete_setup_route`]), so only the import error of `<app>.hooks` matters here. An empty `app` means the
/// merged hooks of the installed apps, which do not fail.
fn check_app_hooks(ctx: &Ctx, app: &str) -> FrappeResult<()> {
    if app.is_empty() {
        return Ok(());
    }
    let Err(no_manifest) = karat_sdk::hooks::app_hooks(app) else {
        return Ok(());
    };
    let module = format!("{app}.hooks");
    // `importlib.import_module` on a relative name fails before it looks for the module.
    let found = if app.starts_with('.') {
        None
    } else {
        match karat_http::api::find_attr(ctx, &module, "required_apps")? {
            Attr::Source(found) => Some(found),
            Attr::Method(_) => return Err(FrappeError::internal(no_manifest)),
        }
    };
    Err(import_error(&module, found.as_ref()).unwrap_or_else(|| FrappeError::internal(no_manifest)))
}

/// The error of `importlib.import_module(module)`: `found` is None for a relative name. None if the module exists.
fn import_error(module: &str, found: Option<&Lookup>) -> Option<FrappeError> {
    let (exc, message) = match found {
        None => (
            ExcType::TypeError,
            format!(
                "the 'package' argument is required to perform a relative import for {}",
                repr_str(module)
            ),
        ),
        Some(Lookup::NoModule { name, not_package }) => (
            ExcType::ModuleNotFoundError,
            match not_package {
                None => format!("No module named {}", repr_str(name)),
                Some(parent) => format!(
                    "No module named {}; {} is not a package",
                    repr_str(name),
                    repr_str(parent)
                ),
            },
        ),
        Some(_) => return None,
    };
    Some(FrappeError::new(exc, message))
}

/// `re.match(DESK_APP_PATTERN, route)` with `DESK_APP_PATTERN = r"^/desk(/.*)?$"`: `.` does not cross a newline,
/// `$` also matches before a single trailing newline.
fn is_desk_route(route: &str) -> bool {
    let r = route.strip_suffix('\n').unwrap_or(route);
    r == "/desk"
        || r.strip_prefix("/desk/")
            .is_some_and(|rest| !rest.contains('\n'))
}

/// `apps.py:is_desk_apps(apps)`: every non-empty `route` has the form `/desk` or `/desk/...`.
pub fn is_desk_apps(apps: &[Json]) -> bool {
    apps.iter().all(
        |a| match a.get("route").filter(|r| karat_core::pystr::truthy(r)) {
            Some(Json::String(r)) => is_desk_route(r),
            Some(_) => false,
            None => true,
        },
    )
}

/// `apps.py:get_default_path()`.
pub async fn get_default_path(ctx: &mut Ctx) -> FrappeResult<Option<String>> {
    let apps: Vec<Json> = get_apps(ctx)
        .await?
        .into_iter()
        .filter(|a| a.get("name").and_then(Json::as_str) != Some("frappe"))
        .collect();
    if apps.is_empty() {
        return Ok(None);
    }
    if let Some(app) = get_default_app(ctx).await? {
        return Ok(Some(get_route(ctx, &app).await?));
    }
    if apps.len() == 1 {
        let route = apps
            .first()
            .and_then(|a| a.get("route"))
            .filter(|r| karat_core::pystr::truthy(r))
            .and_then(Json::as_str)
            .unwrap_or("/desk");
        return Ok(Some(route.to_owned()));
    }
    Ok(Some(
        if is_desk_apps(&apps) {
            "/desk"
        } else {
            "/apps"
        }
        .to_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn desk_routes() {
        assert!(is_desk_route("/desk"));
        assert!(is_desk_route("/desk/build"));
        assert!(is_desk_route("/desk\n"));
        assert!(!is_desk_route("/desk/a\nb"));
        assert!(!is_desk_route("/desktop"));
        assert!(!is_desk_route("/apps"));
        assert!(is_desk_apps(&[
            json!({"route": "/desk/x"}),
            json!({"route": ""})
        ]));
        assert!(!is_desk_apps(&[
            json!({"route": "/desk"}),
            json!({"route": "/helpdesk"})
        ]));
        assert!(is_desk_apps(&[]));
    }

    /// The CPython 3.14 message for `import_module("<app>.hooks")`.
    #[test]
    fn app_hooks_import_error() {
        let message = |module: &str, found: Option<Lookup>| {
            import_error(module, found.as_ref()).map(|e| (e.exc, e.message))
        };
        let missing = |name: &str, not_package: Option<&str>| Lookup::NoModule {
            name: name.to_owned(),
            not_package: not_package.map(str::to_owned),
        };
        assert_eq!(
            message("tidak_ada.hooks", Some(missing("tidak_ada", None))),
            Some((
                ExcType::ModuleNotFoundError,
                "No module named 'tidak_ada'".to_owned()
            ))
        );
        assert_eq!(
            message("a.b.hooks", Some(missing("a.b.hooks", Some("a.b")))),
            Some((
                ExcType::ModuleNotFoundError,
                "No module named 'a.b.hooks'; 'a.b' is not a package".to_owned()
            ))
        );
        // The name is printed with `repr`.
        assert_eq!(
            message("it's\n.hooks", Some(missing("it's\n", None))),
            Some((
                ExcType::ModuleNotFoundError,
                r#"No module named "it's\n""#.to_owned()
            ))
        );
        assert_eq!(
            message(".x.hooks", None),
            Some((
                ExcType::TypeError,
                "the 'package' argument is required to perform a relative import for '.x.hooks'"
                    .to_owned()
            ))
        );
        assert_eq!(message("x.hooks", Some(Lookup::Other)), None);
    }

    #[test]
    fn app_entries() {
        let d = json!({"name": "x", "logo": "/l.svg", "title": "X", "route": "/x", "has_permission": "p"});
        assert_eq!(
            app_entry("x", d.as_object().unwrap_or(&Map::new())),
            json!({"name": "x", "logo": "/l.svg", "title": "X", "route": "/x", "setup_wizard_text": null})
        );
    }
}
