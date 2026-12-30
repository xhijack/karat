//! Third-party Rust apps (FR-SDK-1, FR-SDK-3, M6-D16; docs/m6/interfaces.md section 4): the trait [`App`],
//! [`AppRegistrar`], composition validation ([`compose`]), and [`run_apps`], the entry point of every Karat binary.
//!
//! The official binary `karat` calls `run_apps(&[])`; a project binary created by `karat new` calls
//! `karat::run(&[&KaratDemo, ...])`. Apps are compiled together with Karat, so the replacement of
//! `frappe.get_attr(<path>)` is explicit registration that is checked once at start: a hook that points to a missing
//! function, a DocType without a controller, or a `patches.txt` line without a function keeps the process from starting
//! (sdk.md 7.2) instead of failing in a request.

mod validate;

use crate::CliError;
use clap::{CommandFactory, FromArgMatches};
use karat_core::ctx::THREAD_STACK;
use karat_core::patch::PatchDef;
use karat_doc::controller::{ControllerRegistry, DocController, DocEventHandler};
use karat_http::registry::JobSpec;
use karat_http::{MethodHandler, MethodSpec, Registry};
use karat_sdk::app::{AppCallables, AppDef, AppError, AppSet, Callable, DashboardFn};
use karat_sdk::report::{ReportFn, ReportRegistry};
use karat_upstream::Pack;
use serde_json::Value as Json;
use std::collections::BTreeSet;
use std::process::ExitCode;
use std::sync::{Arc, OnceLock};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::writer::BoxMakeWriter;

/// One Rust app. Usually written by the `karat::app!` macro.
pub trait App: Send + Sync + 'static {
    /// App name = crate name (`installed_apps`, the first segment of every dotted path).
    fn name(&self) -> &'static str;
    fn title(&self) -> &'static str;
    /// `<app>.__version__`.
    fn version(&self) -> &'static str;
    /// The app's package tree (`karat::build::embed` in `build.rs`), root = `frappe.get_app_path(app)`.
    fn files(&self) -> &'static Pack;
    /// The content of `hooks.py` as a JSON object (`karat_sdk::hooks`).
    fn hooks(&self) -> Json;
    /// A function for every `patches.txt` line.
    fn patches(&self) -> Vec<PatchDef> {
        Vec::new()
    }
    /// `(DocType, get_data)` for `<doctype>_dashboard.py`.
    fn dashboards(&self) -> Vec<(&'static str, DashboardFn)> {
        Vec::new()
    }
    /// `(DocType, [(fieldname, path template)])` for `form_grid_templates`.
    fn form_grid_templates(&self) -> Vec<(&'static str, &'static [(&'static str, &'static str)])> {
        Vec::new()
    }
    /// Registers methods, controllers, hook callables, jobs, and reports.
    fn register(&self, r: &mut AppRegistrar<'_>);
}

/// Registration of one app. Errors (a path outside `<app>.`, a duplicate path) are collected and reported together by
/// [`compose`].
pub struct AppRegistrar<'a> {
    app: &'static str,
    http: &'a mut HttpParts,
    controllers: &'a mut ControllerRegistry,
    errors: &'a mut Vec<AppError>,
    callables: AppCallables,
    reports: ReportRegistry,
    /// The DocTypes this app registers.
    doctypes: BTreeSet<String>,
}

impl AppRegistrar<'_> {
    /// A path must start with `<app>.`: `installed_apps` and [`AppSet::callable`] find the app from the first segment.
    fn own(&mut self, path: &str) -> bool {
        let ok = path
            .strip_prefix(self.app)
            .and_then(|rest| rest.strip_prefix('.'))
            .is_some_and(|rest| !rest.is_empty());
        if !ok {
            self.errors.push(AppError::ForeignPath {
                app: self.app.to_owned(),
                path: path.to_owned(),
            });
        }
        ok
    }

    fn keep(&mut self, result: Result<(), AppError>) {
        if let Err(e) = result {
            self.errors.push(e);
        }
    }

    /// A `@frappe.whitelist()` method; `#[karat::whitelist]` creates its `MethodSpec` (`<fn>__karat_spec()`).
    pub fn method(&mut self, spec: MethodSpec) -> &mut Self {
        if self.own(&spec.path) {
            if self.http.methods.iter().any(|m| m.path == spec.path) {
                self.errors.push(AppError::DuplicatePath(spec.path));
            } else {
                self.http.methods.push(spec);
            }
        }
        self
    }

    fn doctype(&mut self, doctype: &str) -> bool {
        let new = self.doctypes.insert(doctype.to_owned());
        if !new {
            self.errors.push(AppError::DuplicatePath(format!(
                "{}: DocType {doctype}",
                self.app
            )));
        }
        new
    }

    /// The Rust controller for a DocType of this app.
    pub fn controller(&mut self, doctype: &str, c: Arc<dyn DocController>) -> &mut Self {
        for (method, _) in c.methods() {
            if c.method_params(method).is_none() {
                self.errors.push(AppError::MethodParams {
                    app: self.app.to_owned(),
                    doctype: doctype.to_owned(),
                    method: (*method).to_owned(),
                });
            }
        }
        if self.doctype(doctype) {
            self.controllers.port(doctype, c);
        }
        self
    }

    /// A DocType without controller logic (`class X(Document): pass`), including child row DocTypes.
    pub fn plain(&mut self, doctype: &str) -> &mut Self {
        if self.doctype(doctype) {
            self.controllers.plain(doctype);
        }
        self
    }

    /// A `doc_events` handler (`f(doc, method)`) at `path`.
    pub fn doc_event(&mut self, path: &str, h: DocEventHandler) -> &mut Self {
        if self.own(path) {
            if self.controllers.doc_event_handler(path).is_some() {
                self.errors.push(AppError::DuplicatePath(path.to_owned()));
            } else {
                self.controllers.doc_event(path, h);
            }
        }
        self
    }

    /// A queue job, also for `scheduler_events`.
    pub fn job(&mut self, spec: JobSpec) -> &mut Self {
        if self.own(&spec.method) {
            if self.http.jobs.iter().any(|j| j.method == spec.method) {
                self.errors.push(AppError::DuplicatePath(spec.method));
            } else {
                self.http.jobs.push(spec);
            }
        }
        self
    }

    /// The function behind a `hooks()` path (install, boot, login, permission).
    pub fn callable(&mut self, path: &str, c: Callable) -> &mut Self {
        if self.own(path) {
            let result = self.callables.insert(path, c);
            self.keep(result);
        }
        self
    }

    /// `execute(filters)` of a standard Script Report; `path` comes from [`karat_sdk::report::report_path`].
    pub fn report(&mut self, path: &str, f: ReportFn) -> &mut Self {
        if self.own(path) {
            let result = self.reports.insert(path, f);
            self.keep(result);
        }
        self
    }

    /// A function that only `karat execute` can call.
    pub fn cli_function(&mut self, path: &str, h: MethodHandler) -> &mut Self {
        if self.own(path) {
            if self.http.cli_functions.iter().any(|(p, _)| p == path) {
                self.errors.push(AppError::DuplicatePath(path.to_owned()));
            } else {
                self.http.cli_functions.push((path.to_owned(), h));
            }
        }
        self
    }
}

/// The part of the app registration that goes into [`Registry`] every time [`crate::registry`] is built.
#[derive(Default)]
struct HttpParts {
    methods: Vec<MethodSpec>,
    jobs: Vec<JobSpec>,
    cli_functions: Vec<(String, MethodHandler)>,
}

/// The result of app validation, not installed into the process yet.
pub struct Composed {
    pub apps: AppSet,
    pub controllers: ControllerRegistry,
    http: HttpParts,
}

impl std::fmt::Debug for Composed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Composed")
            .field("apps", &self.apps)
            .field("methods", &self.http.methods)
            .field("jobs", &self.http.jobs)
            .finish_non_exhaustive()
    }
}

/// Collects the registrations of `apps` on top of `controllers` (the built-in registry) and checks the eight
/// composition conditions of sdk.md 7.2 and `required_apps` (J12). Does not change process state; all errors are
/// reported at once.
pub fn compose(
    apps: &[&'static dyn App],
    mut controllers: ControllerRegistry,
) -> Result<Composed, Vec<AppError>> {
    let mut errors = Vec::new();
    let mut http = HttpParts::default();
    let mut set = AppSet::default();
    let mut registered = Vec::new();
    for app in apps {
        let name = app.name();
        if let Err(e) = validate::name(name) {
            // All later checks use the name.
            errors.push(e);
            continue;
        }
        let mut r = AppRegistrar {
            app: name,
            http: &mut http,
            controllers: &mut controllers,
            errors: &mut errors,
            callables: AppCallables::default(),
            reports: ReportRegistry::default(),
            doctypes: BTreeSet::new(),
        };
        app.register(&mut r);
        let AppRegistrar {
            callables,
            reports,
            doctypes,
            ..
        } = r;
        let inserted = set.insert(AppDef {
            name,
            title: app.title(),
            version: app.version(),
            files: app.files(),
            hooks: app.hooks(),
            patches: validate::patches(name, app.files(), app.patches(), &mut errors),
            dashboards: app.dashboards(),
            form_grid_templates: app.form_grid_templates(),
            callables,
            reports,
        });
        match inserted {
            Ok(()) => registered.push((name, doctypes)),
            Err(e) => errors.push(e),
        }
    }
    validate::files(&set, &registered, &mut errors);
    // A hook may point to a path of another app in the same binary, so it is checked after all apps are registered.
    validate::hooks(&set, &controllers, &http, &mut errors);
    if errors.is_empty() {
        Ok(Composed {
            apps: set,
            controllers,
            http,
        })
    } else {
        Err(errors)
    }
}

static HTTP: OnceLock<HttpParts> = OnceLock::new();

/// Installs `apps` into this process: the controller registry, `karat_sdk::app::apps()`, and the methods/jobs that
/// [`crate::registry`] reads. Once per process, before any registry is read. Called by [`run_apps`]; public so that
/// integration tests of apps can build a server inside the process.
pub fn install(apps: &[&'static dyn App]) -> Result<(), CliError> {
    if apps.is_empty() {
        return Ok(());
    }
    let composed = compose(apps, crate::controllers()).map_err(|errors| {
        CliError::Registry(
            errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; "),
        )
    })?;
    let twice =
        |what: &str| CliError::Registry(format!("{what} already installed in this process"));
    karat_doc::controller::install(composed.controllers)
        .map_err(|_| twice("controller registry"))?;
    karat_sdk::app::install_apps(composed.apps).map_err(|_| twice("Rust app"))?;
    HTTP.set(composed.http).map_err(|_| twice("app registry"))
}

/// Methods, jobs, and CLI functions of the installed apps ([`install`]); does nothing without apps.
pub(crate) fn register(reg: &mut Registry) {
    let Some(parts) = HTTP.get() else {
        return;
    };
    for spec in &parts.methods {
        reg.method(spec.clone());
    }
    for spec in &parts.jobs {
        reg.job(spec.clone());
    }
    for (path, handler) in &parts.cli_functions {
        reg.cli_function(path, *handler);
    }
}

/// The process log filter: `RUST_LOG` if valid, otherwise `info`. The html5ever warnings about malformed HTML, one
/// line per token, are of no use to operators and are off unless `RUST_LOG` names html5ever.
fn log_filter(rust_log: Option<&str>) -> EnvFilter {
    let given = rust_log.and_then(|spec| EnvFilter::try_new(spec).ok());
    let filter = given.unwrap_or_else(|| "info".into());
    match "html5ever=error".parse() {
        Ok(quiet) if !rust_log.is_some_and(|spec| spec.contains("html5ever")) => {
            filter.add_directive(quiet)
        }
        _ => filter,
    }
}

/// Entry point of a Karat binary: CLI arguments, JSON logs, app composition, then [`crate::run`]. An invalid app makes
/// the process exit with code 1 before any site, DB, or Redis is opened.
///
/// Synchronous, and it creates its own tokio runtime (multi-thread, all drivers, like `#[tokio::main]`), so it must not
/// be called from inside another tokio runtime. clap handles `--help`, `--version`, and wrong arguments before
/// composition.
pub fn run_apps(apps: &[&'static dyn App]) -> ExitCode {
    run_command(apps, crate::Cli::command())
}

/// [`run_apps`] for project binaries (`karat::run`): the default sites directory is `sites`, as `karat new` creates it.
pub fn run_project(apps: &[&'static dyn App]) -> ExitCode {
    run_command(apps, project_command())
}

fn project_command() -> clap::Command {
    crate::Cli::command().mut_arg("sites", |sites| sites.default_value("sites"))
}

fn run_command(apps: &[&'static dyn App], command: clap::Command) -> ExitCode {
    if let Some(code) = crate::render_child::run(apps) {
        return code;
    }
    karat_core::render::use_child();
    let cli = crate::Cli::from_arg_matches(&command.get_matches()).unwrap_or_else(|e| e.exit());
    let writer = if logs_to_stdout(&cli.command) {
        BoxMakeWriter::new(std::io::stdout)
    } else {
        BoxMakeWriter::new(std::io::stderr)
    };
    // `try_init`: a second call in the same process (tests) uses the subscriber that is already installed.
    let _ = tracing_subscriber::fmt()
        .json()
        .with_env_filter(log_filter(std::env::var("RUST_LOG").ok().as_deref()))
        .with_writer(writer)
        .try_init();
    match start(apps, cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            // A CLI-typed error gives its own exit code (usage error = 2, `click.UsageError`).
            let code = e.downcast_ref::<CliError>().map_or(1, CliError::exit_code);
            eprintln!("Error: {e:#}");
            ExitCode::from(code)
        }
    }
}

/// K-M6-21: long-lived commands log to stdout. The stdout of a one-shot command holds only its result
/// (`N=$(karat execute ...)`, `karat doctor --json`), so its log goes to stderr. No `_` branch: a new command must
/// choose.
fn logs_to_stdout(command: &crate::Command) -> bool {
    use crate::Command as C;
    match command {
        C::Serve(_) | C::Worker(_) | C::Schedule(_) | C::Dev(_) => true,
        C::Scheduler(_)
        | C::EnableScheduler
        | C::DisableScheduler
        | C::Backup(_)
        | C::Restore(_)
        | C::PartialRestore(_)
        | C::SetAdminPassword(_)
        | C::AddSystemManager(_)
        | C::SetConfig(_)
        | C::ClearCache
        | C::SetMaintenanceMode(_)
        | C::DropSite(_)
        | C::InstallApp(_)
        | C::UninstallApp(_)
        | C::ListApps(_)
        | C::RemoveFromInstalledApps(_)
        | C::Version(_)
        | C::Doctor(_)
        | C::Execute(_)
        | C::DbConsole(_)
        | C::NewSite(_)
        | C::Migrate(_)
        | C::BypassPatch(_)
        | C::New(_)
        | C::NewApp(_) => false,
    }
}

fn start(apps: &[&'static dyn App], cli: crate::Cli) -> anyhow::Result<()> {
    install(apps)?;
    with_stack(move || runtime()?.block_on(crate::run(cli)))?
}

/// `f` on a thread with [`THREAD_STACK`]: the main thread only has the `ulimit -s` limit (usually 8 MiB), while
/// one-shot commands (`karat execute`, `karat migrate`) save and delete documents in `block_on`, not on a runtime
/// thread.
fn with_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> std::io::Result<T> {
    let thread = std::thread::Builder::new()
        .name("karat".to_owned())
        .stack_size(THREAD_STACK)
        .spawn(f)?;
    match thread.join() {
        Ok(out) => Ok(out),
        // The hook has already printed the panic; the exit code stays 101.
        Err(panic) => std::panic::resume_unwind(panic),
    }
}

/// The runtime of all commands. tokio's default of 2 MiB is nearly used up by one save chain in a debug build, and an
/// exhausted stack kills the process (K-M6-31, K-M6-32).
fn runtime() -> std::io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .thread_stack_size(THREAD_STACK)
        .enable_all()
        .build()
}

#[cfg(test)]
mod tests;
