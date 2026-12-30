//! Rust app data per process (M6-D16, FR-SDK-1; docs/m6/interfaces.md part 4): manifest, hook callables, patches,
//! reports, and the app file tree compiled into the binary. Filled once at start (`karat_cli::app::run_apps`) and read
//! by the crates that call hooks (`karat-auth`, `karat-meta`, `karat-desk`, ...); it replaces `frappe.get_attr(<path>)`
//! of Python apps. The official `karat` binary carries no apps, so [`apps`] is empty.

use crate::perm_hooks::{HasPermissionHook, QueryConditionHook};
use crate::report::{ReportRegistry, scrub};
use indexmap::IndexMap;
use karat_core::patch::{PatchDef, PatchFn};
use karat_core::{AppFiles, BoxFuture, Ctx, FrappeResult};
use karat_http::pipeline::check_hook_app_installed;
use serde_json::{Map, Value as Json};
use std::collections::HashMap;
use std::sync::{LazyLock, OnceLock};

/// What follows an install hook: a `before_install` that returns `False` cancels the installation
/// (`installer.py:install_app`: `if out is False: return`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookFlow {
    Continue,
    Abort,
}

/// `before_install`, `after_install`, `before_uninstall`, `after_uninstall`, `after_sync`, `before_migrate`,
/// `after_migrate`.
pub type InstallHook = for<'a> fn(&'a mut Ctx) -> BoxFuture<'a, FrappeResult<HookFlow>>;
/// `extend_bootinfo`, `boot_session`: `f(bootinfo)`, changes the boot dict in place.
pub type BootHook =
    for<'a> fn(&'a mut Ctx, &'a mut Map<String, Json>) -> BoxFuture<'a, FrappeResult<()>>;
/// `before_login`, `on_login`, `on_session_creation`, `on_logout`: `f(login_manager)`; its argument is
/// `login_manager.user` (empty in `before_login`, before the user is known).
pub type LoginHook = for<'a> fn(&'a mut Ctx, &'a str) -> BoxFuture<'a, FrappeResult<()>>;
/// `add_to_apps_screen[].has_permission`: `f()` (`frappe/apps.py:get_apps`).
pub type AppPermissionHook = for<'a> fn(&'a mut Ctx) -> BoxFuture<'a, FrappeResult<bool>>;

/// Rust function behind one dotted path of `hooks.py` or `patches.txt`. Reports do not go through here
/// ([`crate::report::ReportRegistry`]), nor do methods, jobs, and `doc_events` (each has its own registry).
#[derive(Clone, Copy)]
pub enum Callable {
    Install(InstallHook),
    Patch(PatchFn),
    Boot(BootHook),
    Login(LoginHook),
    HasPermission(HasPermissionHook),
    QueryCondition(QueryConditionHook),
    AppPermission(AppPermissionHook),
}

impl Callable {
    /// Kind name for composition error messages.
    pub fn kind(self) -> &'static str {
        match self {
            Callable::Install(_) => "Install",
            Callable::Patch(_) => "Patch",
            Callable::Boot(_) => "Boot",
            Callable::Login(_) => "Login",
            Callable::HasPermission(_) => "HasPermission",
            Callable::QueryCondition(_) => "QueryCondition",
            Callable::AppPermission(_) => "AppPermission",
        }
    }
}

impl std::fmt::Debug for Callable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.kind())
    }
}

/// App composition error (fail-closed: the process does not start; `sdk.md` 7.2).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AppError {
    #[error(
        "invalid app name {0:?}: must equal the crate name (lowercase letters, digits, `_`, starting with a letter)"
    )]
    InvalidName(String),
    #[error("app {0} registered twice, or its name belongs to Karat")]
    DuplicateApp(String),
    #[error("{0} registered twice")]
    DuplicatePath(String),
    #[error("{app}: path {path:?} must start with \"{app}.\"")]
    ForeignPath { app: String, path: String },
    #[error("{app}: DocType {doctype} ({file}) is not registered through controller() or plain()")]
    UnregisteredDocType {
        app: String,
        doctype: String,
        file: String,
    },
    #[error("{app}: DocType {doctype} is registered but is not in the app file tree")]
    UnknownDocType { app: String, doctype: String },
    #[error("{app}: DocType {doctype} already belongs to app {owner}")]
    DuplicateDocType {
        app: String,
        doctype: String,
        owner: String,
    },
    #[error("{app}: method {doctype}.{method} has no parameters in DocController::method_params")]
    MethodParams {
        app: String,
        doctype: String,
        method: String,
    },
    #[error("{app}: unknown hook key {key:?}")]
    UnknownHook { app: String, key: String },
    #[error("{app}: hook {key} is not supported for Rust apps ({reason})")]
    UnsupportedHook {
        app: String,
        key: String,
        reason: &'static str,
    },
    #[error("{app}: hook {key}: {reason}")]
    InvalidHook {
        app: String,
        key: String,
        reason: String,
    },
    #[error("{app}: hook {key} points to {path:?}, which has no Rust implementation {expected}")]
    MissingCallable {
        app: String,
        key: String,
        path: String,
        expected: &'static str,
    },
    #[error("{app}: required_apps {requirement:?}: app {name} is not in this binary")]
    MissingApp {
        app: String,
        requirement: String,
        name: String,
    },
    #[error("{app}: patches.txt: {reason}")]
    Patches { app: String, reason: String },
    #[error("{app}: Script Report {report} has no function `{path}`")]
    MissingReport {
        app: String,
        report: String,
        path: String,
    },
    #[error("{app}: {file}: {reason}")]
    InvalidFile {
        app: String,
        file: String,
        reason: String,
    },
}

/// Dotted path -> [`Callable`].
#[derive(Debug, Clone, Default)]
pub struct AppCallables {
    map: HashMap<String, Callable>,
}

impl AppCallables {
    /// Register `c` under `path`; a duplicate path is rejected.
    pub fn insert(&mut self, path: &str, c: Callable) -> Result<(), AppError> {
        if self.map.contains_key(path) {
            return Err(AppError::DuplicatePath(path.to_owned()));
        }
        self.map.insert(path.to_owned(), c);
        Ok(())
    }

    pub fn get(&self, path: &str) -> Option<Callable> {
        self.map.get(path).copied()
    }
}

/// `get_data()` of a `<doctype>_dashboard.py` module (`model/meta.py:get_dashboard_data`).
pub type DashboardFn = fn() -> Json;

/// One Rust app.
#[derive(Debug)]
pub struct AppDef {
    pub name: &'static str,
    pub title: &'static str,
    /// `<app>.__version__`: the constant `app!(version = ...)`.
    pub version: &'static str,
    /// Tree of the app's Python package: root = `frappe.get_app_path(app)`.
    pub files: &'static karat_upstream::Pack,
    /// Contents of `hooks.py` (D-12 format, see [`crate::hooks`]).
    pub hooks: Json,
    /// Order of `patches.txt`.
    pub patches: Vec<PatchDef>,
    /// `(DocType, get_data)`.
    pub dashboards: Vec<(&'static str, DashboardFn)>,
    /// `(DocType, [(fieldname, path template)])` (`form_grid_templates` of the controller module).
    pub form_grid_templates: Vec<(&'static str, &'static [(&'static str, &'static str)])>,
    pub callables: AppCallables,
    pub reports: ReportRegistry,
}

/// Apps compiled into this binary, in registration order.
#[derive(Debug, Default)]
pub struct AppSet {
    apps: IndexMap<&'static str, AppDef>,
}

impl AppSet {
    /// Add an app; a duplicate name is rejected.
    pub fn insert(&mut self, def: AppDef) -> Result<(), AppError> {
        if self.apps.contains_key(def.name) {
            return Err(AppError::DuplicateApp(def.name.to_owned()));
        }
        self.apps.insert(def.name, def);
        Ok(())
    }

    pub fn get(&self, app: &str) -> Option<&AppDef> {
        self.apps.get(app)
    }

    pub fn iter(&self) -> impl Iterator<Item = &AppDef> {
        self.apps.values()
    }

    pub fn is_empty(&self) -> bool {
        self.apps.is_empty()
    }

    /// The app that owns the file `<scrub(module)>/doctype/<dt>/<dt>.json` with the path of its controller module
    /// (`<app>.<module>.doctype.<dt>.<dt>`), None when the DocType does not belong to a Rust app.
    pub fn doctype(&self, module: &str, doctype: &str) -> Option<(&AppDef, String)> {
        let (module, dt) = (scrub(module), scrub(doctype));
        let file = format!("{module}/doctype/{dt}/{dt}.json");
        let def = self.iter().find(|d| d.files.stat(&file).is_some())?;
        Some((def, format!("{}.{module}.doctype.{dt}.{dt}", def.name)))
    }

    /// Callable at `path`; the owning app = first segment of the path.
    pub fn callable(&self, path: &str) -> Option<Callable> {
        self.get(path.split('.').next()?)?.callables.get(path)
    }
}

static APPS: OnceLock<AppSet> = OnceLock::new();
static EMPTY: LazyLock<AppSet> = LazyLock::new(AppSet::default);

/// Install the apps of this process, once at start (`karat_cli::app::install`). `Err` returns the set when already
/// installed.
pub fn install_apps(set: AppSet) -> Result<(), Box<AppSet>> {
    APPS.set(set).map_err(Box::new)
}

/// Apps compiled into this binary; empty when nothing was installed (official binary, crate tests).
pub fn apps() -> &'static AppSet {
    APPS.get().unwrap_or(&EMPTY)
}

/// `frappe.get_attr(path)` for hooks: the Rust app callable at `path`. A hook may point to a function of another app,
/// so the app that owns the function must be installed ([`check_hook_app_installed`]). `None` when this binary has no
/// such Rust function; the caller answers D-4.
pub async fn site_callable(ctx: &mut Ctx, path: &str) -> FrappeResult<Option<Callable>> {
    check_hook_app_installed(ctx, path).await?;
    Ok(apps().callable(path))
}

/// `frappe.get_attr(app + ".__version__")`: the version of a Rust app ([`AppDef::version`]), otherwise the
/// `__version__` line in `<app>/__init__.py`. `None` when there is none; the default `"0.0.1"` is up to the caller
/// (`utils/change_log.py:get_versions`).
pub fn app_version(files: &AppFiles, app: &str) -> Option<String> {
    if let Some(def) = apps().get(app) {
        return Some(def.version.to_owned());
    }
    let text = files.read_to_string(app, "__init__.py").ok().flatten()?;
    parse_version(&text)
}

/// Line `__version__ = "x"` (single or double quotes) in a Python module.
pub fn parse_version(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let rest = line.trim().strip_prefix("__version__")?.trim_start();
        let rest = rest.strip_prefix('=')?.trim();
        let quote = rest.chars().next().filter(|c| *c == '"' || *c == '\'')?;
        let inner = rest.get(1..)?;
        let end = inner.find(quote)?;
        inner.get(..end).map(str::to_owned)
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    fn hook<'a>(_ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<HookFlow>> {
        Box::pin(async { Ok(HookFlow::Continue) })
    }

    pub(crate) fn def(name: &'static str) -> AppDef {
        AppDef {
            name,
            title: "Uji",
            version: "1.2.3",
            files: karat_upstream::frappe_app(),
            hooks: json!({}),
            patches: Vec::new(),
            dashboards: Vec::new(),
            form_grid_templates: Vec::new(),
            callables: AppCallables::default(),
            reports: ReportRegistry::default(),
        }
    }

    #[test]
    fn callable_looked_up_in_app_of_first_segment() {
        let mut a = def("app_a");
        a.callables
            .insert("app_a.install.after_install", Callable::Install(hook))
            .unwrap();
        assert_eq!(
            a.callables
                .insert("app_a.install.after_install", Callable::Install(hook))
                .unwrap_err(),
            AppError::DuplicatePath("app_a.install.after_install".into())
        );
        let mut set = AppSet::default();
        set.insert(a).unwrap();
        set.insert(def("app_b")).unwrap();
        assert_eq!(
            set.insert(def("app_a")).unwrap_err(),
            AppError::DuplicateApp("app_a".into())
        );
        assert_eq!(
            set.iter().map(|d| d.name).collect::<Vec<_>>(),
            ["app_a", "app_b"]
        );
        assert_eq!(
            set.callable("app_a.install.after_install")
                .map(Callable::kind),
            Some("Install")
        );
        assert!(set.callable("app_b.install.after_install").is_none());
        assert!(set.callable("app_c.x").is_none());
    }

    #[test]
    fn doctype_owner() {
        let mut set = AppSet::default();
        // The test `files` = the frappe package, so frappe DocTypes read as owned by `app_a`.
        set.insert(def("app_a")).unwrap();
        let (owner, module) = set.doctype("Custom", "Custom Field").unwrap();
        assert_eq!(owner.name, "app_a");
        assert_eq!(module, "app_a.custom.doctype.custom_field.custom_field");
        assert!(set.doctype("Core", "Custom Field").is_none());
        assert!(AppSet::default().doctype("Core", "User").is_none());
    }

    #[test]
    fn version_from_python_file() {
        let files = AppFiles::layered(
            "/tidak/ada",
            vec![("frappe".to_owned(), karat_upstream::frappe_app())],
        );
        assert_eq!(app_version(&files, "frappe").as_deref(), Some("16.63.1"));
        assert_eq!(app_version(&files, "tidak_ada"), None);
        assert_eq!(
            parse_version("x = 1\n__version__ = '2.0'\n").as_deref(),
            Some("2.0")
        );
        assert_eq!(parse_version("__version__ = VERSION"), None);
    }
}
