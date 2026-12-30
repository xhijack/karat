//! The eight composition conditions of sdk.md 7.2: one app that passes, `&[]`, then a failing case per condition.
#![allow(clippy::unwrap_used)]

use super::*;
use clap::Parser;
use karat_core::patch::PatchPhase;
use karat_core::{BoxFuture, Ctx, FrappeResult};
use karat_doc::DocState;
use karat_doc::controller::Event;
use karat_http::{Args, MethodResult};
use karat_sdk::app::HookFlow;
use karat_sdk::report::ReportOutput;
use karat_upstream::Entry;
use serde_json::{Map, json};

fn pack(files: &[(&'static str, String)]) -> &'static Pack {
    let mut files = files.to_vec();
    files.sort_by_key(|(p, _)| *p);
    let (mut data, mut spans, mut entries) = (Vec::new(), Vec::new(), Vec::new());
    for (path, text) in &files {
        spans.push((data.len(), text.len()));
        data.extend_from_slice(text.as_bytes());
        entries.push(Entry {
            path,
            size: text.len() as u64,
            mtime: 0,
            md5: [0; 16],
            gz: false,
        });
    }
    Box::leak(Box::new(Pack::from_parts(
        entries.leak(),
        spans.leak(),
        data.leak(),
        &[],
    )))
}

fn doctype(name: &str) -> String {
    json!({"doctype": "DocType", "name": name, "module": "Uji Modul"}).to_string()
}

/// Test app tree; `extra` replaces the file of the same name, empty content deletes it.
fn tree(extra: &[(&'static str, String)]) -> &'static Pack {
    let mut files = vec![
        ("modules.txt", "Uji Modul\n".to_owned()),
        (
            "patches.txt",
            "[pre_model_sync]\n# komentar\n\n[post_model_sync]\nuji_app.patches.v1.isi #2\n"
                .to_owned(),
        ),
        (
            "uji_modul/doctype/uji_satu/uji_satu.json",
            doctype("Uji Satu"),
        ),
        (
            "uji_modul/report/uji_laporan/uji_laporan.json",
            json!({"doctype": "Report", "name": "Uji Laporan", "module": "Uji Modul",
                   "report_type": "Script Report"})
            .to_string(),
        ),
    ];
    files.retain(|(p, _)| !extra.iter().any(|(q, _)| p == q));
    files.extend_from_slice(extra);
    files.retain(|(_, text)| !text.is_empty());
    pack(&files)
}

fn hook<'a>(_: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<HookFlow>> {
    Box::pin(async { Ok(HookFlow::Continue) })
}
fn patch<'a>(_: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> {
    Box::pin(async { Ok(()) })
}
fn login<'a>(_: &'a mut Ctx, _: &'a str) -> BoxFuture<'a, FrappeResult<()>> {
    Box::pin(async { Ok(()) })
}
fn method<'a>(_: &'a mut Ctx, _: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async { Ok(None) })
}
fn job<'a>(_: &'a mut Ctx, _: Map<String, Json>) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async { Ok(None) })
}
fn event<'a>(
    _: &'a mut Ctx,
    _: &'a mut DocState,
    _: Event,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async { Ok(None) })
}

fn content(phase: PatchPhase) -> PatchDef {
    PatchDef {
        name: "uji_app.patches.v1.isi #2",
        phase,
        doc: "",
        run: patch,
    }
}

struct Fixture {
    name: &'static str,
    files: &'static Pack,
    hooks: Json,
    patches: Vec<PatchDef>,
    register: fn(&mut AppRegistrar<'_>),
}

impl App for Fixture {
    fn name(&self) -> &'static str {
        self.name
    }
    fn title(&self) -> &'static str {
        "Uji"
    }
    fn version(&self) -> &'static str {
        "0.1.0"
    }
    fn files(&self) -> &'static Pack {
        self.files
    }
    fn hooks(&self) -> Json {
        self.hooks.clone()
    }
    fn patches(&self) -> Vec<PatchDef> {
        self.patches.clone()
    }
    fn register(&self, r: &mut AppRegistrar<'_>) {
        (self.register)(r);
    }
}

fn complete(r: &mut AppRegistrar<'_>) {
    r.plain("Uji Satu")
        .method(MethodSpec::new("uji_app.api.hello", method))
        .doc_event("uji_app.events.record", event)
        .job(JobSpec::new("uji_app.tasks.daily", job))
        .callable("uji_app.install.after_install", Callable::Install(hook))
        .callable("uji_app.sesi.on_login", Callable::Login(login))
        .report(
            "uji_app.uji_modul.report.uji_laporan.uji_laporan.execute",
            |_, _| Box::pin(async { Ok(ReportOutput::default()) }),
        )
        .cli_function("uji_app.alat.rapikan", method);
}

fn app() -> Fixture {
    Fixture {
        name: "uji_app",
        files: tree(&[]),
        hooks: json!({
            "after_install": "uji_app.install.after_install",
            "on_login": ["uji_app.sesi.on_login"],
            "doc_events": {"Uji Satu": {"on_update": "uji_app.events.record"}},
            "scheduler_events": {
                "daily": ["uji_app.tasks.daily"],
                "cron": {"0 * * * *": ["uji_app.tasks.daily"]},
            },
            "override_whitelisted_methods": {"frappe.ping": "uji_app.api.hello"},
            "add_to_apps_screen": [{"name": "uji_app",
                "has_permission": "frappe.permissions.check_app_permission"}],
        }),
        patches: vec![content(PatchPhase::PostModelSync)],
        register: complete,
    }
}

fn run(apps: Vec<Fixture>) -> Result<Composed, Vec<String>> {
    let apps: Vec<&'static dyn App> = apps
        .into_iter()
        .map(|a| Box::leak(Box::new(a)) as &'static dyn App)
        .collect();
    compose(&apps, ControllerRegistry::builtin())
        .map_err(|e| e.iter().map(ToString::to_string).collect())
}

fn errors(app: Fixture) -> Vec<String> {
    run(vec![app]).unwrap_err()
}

fn errors_or_ok(apps: Vec<Fixture>) -> Vec<String> {
    run(apps).err().unwrap_or_default()
}

#[test]
fn complete_app_passes() {
    let c = run(vec![app()]).unwrap();
    let def = c.apps.get("uji_app").unwrap();
    assert_eq!((def.title, def.version), ("Uji", "0.1.0"));
    assert_eq!(def.patches.len(), 1);
    assert!(c.apps.callable("uji_app.install.after_install").is_some());
    assert!(
        c.controllers
            .doc_event_handler("uji_app.events.record")
            .is_some()
    );
    assert_eq!(c.http.methods.len(), 1);
    assert_eq!(c.http.jobs.len(), 1);
    assert_eq!(c.http.cli_functions.len(), 1);
}

/// The official binary: without apps, the controller registry equals the built-in one and nothing is installed into the
/// process.
#[test]
fn no_app_passes() {
    let c = run(Vec::new()).unwrap();
    assert!(c.apps.is_empty());
    assert!(c.http.methods.is_empty() && c.http.jobs.is_empty());
    assert_eq!(
        format!("{:?}", c.controllers.ported_events()),
        format!("{:?}", ControllerRegistry::builtin().ported_events())
    );
    install(&[]).unwrap();
    assert!(HTTP.get().is_none());
    assert!(karat_sdk::app::apps().is_empty());
}

#[test]
fn requirement_1_name() {
    for name in ["Uji", "uji-app", "1uji", ""] {
        let e = errors(Fixture { name, ..app() });
        assert_eq!(e.len(), 1);
        assert!(e[0].contains("invalid"), "{e:?}");
    }
    let e = errors(Fixture {
        name: "frappe",
        ..app()
    });
    assert_eq!(
        e,
        ["app frappe registered twice, or its name belongs to Karat"]
    );
    let e = run(vec![app(), app()]).unwrap_err();
    assert!(
        e.contains(&"app uji_app registered twice, or its name belongs to Karat".to_owned()),
        "{e:?}"
    );
}

#[test]
fn requirement_2_doctype_registered() {
    let e = errors(Fixture {
        files: tree(&[("uji_modul/doctype/uji_dua/uji_dua.json", doctype("Uji Dua"))]),
        ..app()
    });
    assert_eq!(
        e,
        [
            "uji_app: DocType Uji Dua (uji_modul/doctype/uji_dua/uji_dua.json) is not registered through \
          controller() or plain()"
        ]
    );
    let e = errors(Fixture {
        register: |r| {
            complete(r);
            r.plain("Uji Hantu").plain("Uji Satu");
        },
        ..app()
    });
    assert_eq!(
        e,
        [
            "uji_app: DocType Uji Satu registered twice",
            "uji_app: DocType Uji Hantu is registered but is not in the app file tree"
        ]
    );
    let e = errors(Fixture {
        files: tree(&[("modules.txt", "Lain\n".into())]),
        ..app()
    });
    assert_eq!(e.len(), 2, "{e:?}");
    assert!(e[0].contains("module \"Uji Modul\" is not in modules.txt"));
}

#[test]
fn requirement_3_hook_has_function_of_right_kind() {
    let e = errors(Fixture {
        hooks: json!({
            "after_install": "uji_app.install.tidak_ada",
            "extend_bootinfo": ["uji_app.sesi.on_login"],
            "doc_events": {"*": {"on_update": "uji_app.events.lain"}},
            "scheduler_events": {"hourly": ["uji_app.events.record"]},
            "has_permission": {"Uji Satu": "uji_app.permission"},
            "override_whitelisted_methods": {"frappe.ping": "uji_app.api.lain"},
        }),
        ..app()
    });
    let expected = [
        ("after_install", "uji_app.install.tidak_ada", "Install"),
        ("extend_bootinfo", "uji_app.sesi.on_login", "Boot"),
        ("doc_events", "uji_app.events.lain", "doc_event"),
        ("scheduler_events", "uji_app.events.record", "job"),
        ("has_permission", "uji_app.permission", "HasPermission"),
        ("override_whitelisted_methods", "uji_app.api.lain", "method"),
    ]
    .map(|(key, path, kind)| {
        format!("uji_app: hook {key} points to {path:?}, which has no Rust implementation {kind}")
    });
    assert_eq!(e, expected);
}

#[test]
fn requirement_4_hook_key_known() {
    let e = errors(Fixture {
        hooks: json!({
            "doc_event": {},
            "doc_events": {"Uji Satu": {"on_updated": []}},
            "scheduler_events": {"harian": []},
            "app_name": "lain",
        }),
        ..app()
    });
    assert_eq!(
        e,
        [
            "uji_app: unknown hook key \"doc_event\"",
            "uji_app: hook doc_events: Uji Satu: event \"on_updated\" is not supported",
            "uji_app: hook scheduler_events: unknown frequency \"harian\"",
            "uji_app: hook app_name: must be \"uji_app\"",
        ]
    );
    let e = errors(Fixture {
        hooks: json!([]),
        ..app()
    });
    assert_eq!(e, ["uji_app: hook hooks(): must be an object"]);
}

#[test]
fn requirement_5_doctype_class_not_replaced() {
    let e = errors(Fixture {
        hooks: json!({
            "override_doctype_class": {"User": "uji_app.x.User"},
            "extend_doctype_class": {"User": ["uji_app.x.User"]},
        }),
        ..app()
    });
    assert_eq!(
        e,
        ["override_doctype_class", "extend_doctype_class"].map(|key| format!(
            "uji_app: hook {key} is not supported for Rust apps (the controller of a Rust app is registered through \
             controller(), ADR 0004)"
        ))
    );
}

#[test]
fn requirement_6_patches_txt() {
    let case = |text: &str, patches: Vec<PatchDef>| {
        errors(Fixture {
            files: tree(&[("patches.txt", text.to_owned())]),
            patches,
            ..app()
        })
    };
    assert_eq!(
        case(
            "[pre_model_sync]\nexecute:frappe.db.commit()\n[post_model_sync]\nuji_app.patches.v1.lain\n",
            Vec::new()
        ),
        [
            "uji_app: patches.txt: \"execute:frappe.db.commit()\": a Rust app cannot run a Python line, \
             write a patch function",
            "uji_app: patches.txt: \"uji_app.patches.v1.lain\" has no patch function",
        ]
    );
    assert_eq!(
        case(
            "uji_app.patches.v1.isi #2\n",
            vec![content(PatchPhase::PostModelSync)]
        ),
        [
            "uji_app: patches.txt: \"uji_app.patches.v1.isi #2\" is in a different section than its PatchDef"
        ]
    );
    assert_eq!(
        case("[pre_model_sync]\n", Vec::new()),
        ["uji_app: patches.txt: must contain [pre_model_sync] and [post_model_sync]"]
    );
    assert_eq!(
        case("a.b\n[pre_model_sync]\n[post_model_sync]\n", Vec::new()),
        ["uji_app: patches.txt: there is a line before the first section"]
    );
    assert_eq!(
        case("# kosong\n", vec![content(PatchPhase::PostModelSync)]),
        ["uji_app: patches.txt: patch \"uji_app.patches.v1.isi #2\" is not in patches.txt"]
    );
}

#[test]
fn requirement_7_script_report() {
    let e = errors(Fixture {
        register: |r| {
            r.plain("Uji Satu")
                .report("uji_app.uji_modul.report.lain.lain.execute", |_, _| {
                    Box::pin(async { Ok(ReportOutput::default()) })
                });
        },
        hooks: json!({}),
        ..app()
    });
    assert_eq!(
        e,
        [
            "uji_app: Script Report Uji Laporan has no function \
             `uji_app.uji_modul.report.uji_laporan.uji_laporan.execute`",
            "uji_app: uji_app.uji_modul.report.lain.lain.execute: report function without a Script Report file in the \
             app tree",
        ]
    );
}

#[test]
fn requirement_8_doctype_unique() {
    let mut another = app();
    another.name = "app_lain";
    another.hooks = json!({});
    another.patches = Vec::new();
    another.files = tree(&[
        ("patches.txt", String::new()),
        (
            "uji_modul/report/uji_laporan/uji_laporan.json",
            String::new(),
        ),
        ("uji_modul/doctype/user/user.json", doctype("User")),
    ]);
    another.register = |r| {
        r.plain("Uji Satu").plain("User");
    };
    let e = run(vec![app(), another]).unwrap_err();
    assert_eq!(
        e,
        [
            "app_lain: DocType Uji Satu already belongs to app uji_app",
            "app_lain: DocType User already belongs to app frappe"
        ]
    );
}

/// A second app without DocTypes, reports, patches, and registrations.
fn empty_app(name: &'static str) -> Fixture {
    Fixture {
        name,
        files: pack(&[("modules.txt", String::new())]),
        hooks: json!({}),
        patches: Vec::new(),
        register: |_| {},
    }
}

/// J12: `required_apps` is compared after the app name is parsed; the order of apps in `run_apps` has no effect, and
/// `AppDef.hooks` keeps its original value (read by `install_app`).
#[test]
fn required_apps_are_in_binary() {
    let hooks = json!({"required_apps": ["frappe", "frappe/app_lain@version-16",
        "https://github.com/tim/app_lain.git"]});
    let fixture = |hooks: Json| Fixture { hooks, ..app() };
    let c = run(vec![fixture(hooks.clone()), empty_app("app_lain")]).unwrap();
    assert_eq!(c.apps.get("uji_app").unwrap().hooks, hooks);
    assert!(
        errors_or_ok(vec![
            fixture(json!({"required_apps": "app_lain"})),
            empty_app("app_lain")
        ])
        .is_empty()
    );

    assert_eq!(
        errors(fixture(hooks)),
        [
            "uji_app: required_apps \"frappe/app_lain@version-16\": app app_lain is not in this binary",
            "uji_app: required_apps \"https://github.com/tim/app_lain.git\": app app_lain is not in this binary",
        ]
    );
    assert_eq!(
        errors(fixture(json!({"required_apps": [1]}))),
        ["uji_app: hook required_apps: 1 is not a path"]
    );
}

/// A controller method without a `method_params` row cannot take `run_doc_method` arguments, so it is rejected at
/// start.
#[test]
fn controller_method_without_parameter_rejected() {
    struct One;
    impl DocController for One {
        fn events(&self) -> &'static [Event] {
            &[]
        }
        fn methods(&self) -> &'static [(&'static str, karat_doc::controller::DocMethod)] {
            &[("sapa", |_, _, _| Box::pin(async { Ok(None) }))]
        }
        fn run<'a>(
            &'a self,
            _: &'a mut Ctx,
            _: &'a mut DocState,
            _: Event,
        ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
            Box::pin(async { Ok(None) })
        }
    }
    let mut fixture = app();
    fixture.files = tree(&[
        ("patches.txt", String::new()),
        (
            "uji_modul/report/uji_laporan/uji_laporan.json",
            String::new(),
        ),
    ]);
    fixture.hooks = json!({});
    fixture.patches = Vec::new();
    fixture.register = |r| {
        r.controller("Uji Satu", Arc::new(One));
    };
    assert_eq!(
        errors(fixture),
        ["uji_app: method Uji Satu.sapa has no parameters in DocController::method_params"]
    );
}

#[test]
fn path_outside_app_and_duplicate_rejected() {
    let e = errors(Fixture {
        register: |r| {
            complete(r);
            r.method(MethodSpec::new("frappe.ping", method))
                .job(JobSpec::new("uji_apps.x", job))
                .callable("uji_app.", Callable::Install(hook))
                .method(MethodSpec::new("uji_app.api.hello", method))
                .doc_event("uji_app.events.record", event);
        },
        ..app()
    });
    assert_eq!(
        e,
        [
            "uji_app: path \"frappe.ping\" must start with \"uji_app.\"",
            "uji_app: path \"uji_apps.x\" must start with \"uji_app.\"",
            "uji_app: path \"uji_app.\" must start with \"uji_app.\"",
            "uji_app.api.hello registered twice",
            "uji_app.events.record registered twice",
        ]
    );
}

/// K-M6-21: long-lived commands log to stdout, one-shot commands log to stderr.
#[test]
fn log_destination() {
    let stdout = |args: &[&str]| {
        let cli = crate::Cli::try_parse_from([&["karat"], args].concat()).unwrap();
        logs_to_stdout(&cli.command)
    };
    for name in ["serve", "worker", "schedule", "dev"] {
        assert!(stdout(&[name]), "{name}");
    }
    for args in [
        &["execute", "frappe.ping"][..],
        &["doctor", "--json"],
        &["db-console"],
        &["backup"],
        &["version"],
        &["scheduler", "status"],
        &["migrate"],
        &["bypass-patch", "app.patches.x"],
        &["install-app", "x"],
        &["uninstall-app", "x"],
        &["list-apps"],
        &["remove-from-installed-apps", "x"],
        &["new", "x"],
        &["new-app", "x"],
    ] {
        assert!(!stdout(args), "{args:?}");
    }
}

/// clap spreads global options to every subcommand by id. A subcommand argument with the same id makes one of them
/// disappear, and panics when read if the types differ.
#[test]
fn subcommand_argument_id_is_not_global_option_id() {
    fn same(command: &clap::Command, global: &[&str], found: &mut Vec<String>) {
        for sub in command.get_subcommands() {
            for arg in sub.get_arguments() {
                let id = arg.get_id().as_str();
                if global.contains(&id) {
                    found.push(format!("{} {id}", sub.get_name()));
                }
            }
            same(sub, global, found);
        }
    }
    let command = <crate::Cli as clap::CommandFactory>::command();
    let global: Vec<&str> = command
        .get_arguments()
        .filter(|arg| arg.is_global_set())
        .map(|arg| arg.get_id().as_str())
        .collect();
    assert!(global.contains(&"apps") && global.contains(&"site"));
    let mut found = Vec::new();
    same(&command, &global, &mut found);
    // `drop-site <site>` is meant to replace `--site`; both are text.
    assert_eq!(found, ["drop-site site"]);
}

/// Project binary: the default of `--sites` = `sites`; `--sites` and `KARAT_SITES` still win (clap: option, env, then
/// default).
#[test]
fn project_sites_directory() {
    let sites = |args: &[&str]| {
        let matches = project_command().try_get_matches_from([&["karat"], args].concat());
        crate::Cli::from_arg_matches(&matches.unwrap())
            .unwrap()
            .global
            .sites
    };
    let command = project_command();
    let arg = command.get_arguments().find(|a| a.get_id() == "sites");
    let env = arg.unwrap().get_env();
    assert_eq!(env, Some(std::ffi::OsStr::new("KARAT_SITES")));
    for args in [&["--sites", "x", "version"], &["version", "--sites", "x"]] {
        assert_eq!(sites(args), std::path::Path::new("x"));
    }
    if std::env::var_os("KARAT_SITES").is_none() {
        assert_eq!(sites(&["version"]), std::path::Path::new("sites"));
    }
}

/// K-M6-31, K-M6-32: requests and jobs (runtime threads) and one-shot commands (`block_on`) may use 75 % of
/// `THREAD_STACK`, the room for `MAX_NESTED` levels of the deepest kind. If the stack is not large enough, this test
/// process aborts, just like the server.
#[test]
fn worker_stack_is_sufficient() {
    fn descend(initial: usize, target: usize) -> usize {
        let frame = [0u8; 4096];
        let used = initial.abs_diff(std::hint::black_box(&frame).as_ptr() as usize);
        if used >= target {
            return used;
        }
        std::hint::black_box(descend(initial, target))
    }
    fn from_here(target: usize) -> usize {
        let initial = 0u8;
        descend(std::ptr::from_ref(&initial) as usize, target)
    }
    let target = THREAD_STACK / 4 * 3;
    let (command, request) = with_stack(move || {
        runtime().unwrap().block_on(async move {
            let request = tokio::spawn(async move { from_here(target) });
            (from_here(target), request.await.unwrap())
        })
    })
    .unwrap();
    assert!(command >= target && request >= target);
}

/// The html5ever warnings are not written unless `RUST_LOG` names html5ever; the rest follows `RUST_LOG`.
#[test]
fn html5ever_warnings_are_disabled() {
    let logged = |rust_log: Option<&str>| {
        let subscriber = tracing_subscriber::fmt()
            .with_env_filter(log_filter(rust_log))
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            (
                tracing::enabled!(target: "html5ever::tree_builder", tracing::Level::WARN),
                tracing::enabled!(target: "karat_http", tracing::Level::WARN),
                tracing::enabled!(target: "karat_http", tracing::Level::INFO),
            )
        })
    };
    assert_eq!(logged(None), (false, true, true));
    assert_eq!(logged(Some("info")), (false, true, true));
    assert_eq!(logged(Some("warn,karat_http=info")), (false, true, true));
    assert_eq!(logged(Some("warn")), (false, true, false));
    assert_eq!(logged(Some("tidak=sah=")), (false, true, true));
    assert_eq!(logged(Some("info,html5ever=warn")), (true, true, true));
}
