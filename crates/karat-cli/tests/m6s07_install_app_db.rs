//! `install_app` for Rust apps on a site that is already in use (M6 S7a; used by S16): Module Def, DocType, Single,
//! role, fixture, customization, scheduled job, `Installed Applications`, hook, rollback when `after_install` fails,
//! apps that are rejected before anything is written, and apps that `restore` installs on top of a backup (M6 S7b).
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s07 KARAT_TEST_DB_ROOT_PASSWORD=... \
//!   cargo test -p karat-cli --test m6s07_install_app_db
//! ```
//!
//! Skipped without both env variables. The DBs and users `karat_m6s07_app_*` (content of `fixtures/snapshot.sql.gz`)
//! are created and dropped by this test.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_cli::GlobalOpts;
use karat_cli::install::{InstallError, InstallOpts, install_app};
use karat_cli::mariadb::{DbParams, run_sql};
use karat_cli::restore::{RestoreArgs, restore};
use karat_cli::sites::SiteRunner;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult};
use karat_doc::controller::{self, ControllerRegistry};
use karat_sdk::app::{AppCallables, AppDef, AppSet, Callable, HookFlow, install_apps};
use karat_sdk::report::ReportRegistry;
use serde_json::{Value as Json, json};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const SITE: &str = "karat.localhost";
/// A DocType of the snapshot whose permissions are replaced by Custom DocPerm.
const CUSTOM_PERM: &str = "KT Series";
static CALLS: AtomicUsize = AtomicUsize::new(0);
/// Calls to `before_install` of an app that is checked first ([`CHECKED`]).
static BEFORE: AtomicUsize = AtomicUsize::new(0);
/// An app with one DocType `S07 <title>` that can be installed and, except for the first one, one item that cannot.
const CHECKED: [(&str, &str); 10] = [
    ("s07siap", "Siap"),
    ("s07json", "Json"),
    ("s07tipe", "Tipe"),
    ("s07tunggal", "Tunggal"),
    ("s07fixture", "Fixture"),
    ("s07dasbor", "Dasbor"),
    ("s07folder", "Folder"),
    ("s07butuh", "Butuh"),
    ("s07putar", "Putar"),
    ("s07balik", "Balik"),
];

fn proceed(ctx: &mut Ctx) -> BoxFuture<'_, FrappeResult<HookFlow>> {
    Box::pin(async move {
        assert_eq!(ctx.flags.in_install.as_deref(), Some("s07app"));
        CALLS.fetch_add(1, Ordering::SeqCst);
        Ok(HookFlow::Continue)
    })
}

fn before(_ctx: &mut Ctx) -> BoxFuture<'_, FrappeResult<HookFlow>> {
    BEFORE.fetch_add(1, Ordering::SeqCst);
    Box::pin(async { Ok(HookFlow::Continue) })
}

/// Where the permissions of the meta [`CUSTOM_PERM`] come from (`DocPerm` or `Custom DocPerm`), through the process's
/// meta cache.
async fn perm_source(ctx: &mut Ctx) -> String {
    let meta = karat_meta::get_meta(ctx, CUSTOM_PERM).await.unwrap();
    meta.permissions.first().unwrap().doctype.clone()
}

/// During `in_install` the meta uses the standard permissions of the DocType (`model/meta.py` 640) and is cached.
fn abort(ctx: &mut Ctx) -> BoxFuture<'_, FrappeResult<HookFlow>> {
    Box::pin(async move {
        assert_eq!(perm_source(ctx).await, "DocPerm");
        Ok(HookFlow::Abort)
    })
}

fn reject(ctx: &mut Ctx) -> BoxFuture<'_, FrappeResult<HookFlow>> {
    Box::pin(async move {
        assert_eq!(perm_source(ctx).await, "DocPerm");
        Err(FrappeError::new(
            ExcType::ValidationError,
            "before_install failed",
        ))
    })
}

fn failed(ctx: &mut Ctx) -> BoxFuture<'_, FrappeResult<HookFlow>> {
    Box::pin(async move {
        assert_eq!(perm_source(ctx).await, "DocPerm");
        Err(FrappeError::new(
            ExcType::ValidationError,
            "after_install failed",
        ))
    })
}

/// `after_sync` runs at the very end of a successful install.
fn ending(ctx: &mut Ctx) -> BoxFuture<'_, FrappeResult<HookFlow>> {
    Box::pin(async move {
        assert_eq!(perm_source(ctx).await, "DocPerm");
        Ok(HookFlow::Continue)
    })
}

fn doctype(name: &str, module: &str, extra: Json) -> Json {
    let mut doc = json!({
        "doctype": "DocType", "name": name, "module": module, "engine": "InnoDB", "custom": 0,
        "creation": "2026-01-01 10:00:00.000000", "modified": "2026-01-02 10:00:00.000000",
        "modified_by": "Administrator", "owner": "Administrator", "sort_field": "creation", "sort_order": "DESC",
        "field_order": ["judul"],
        "fields": [{"fieldname": "judul", "fieldtype": "Data", "label": "Judul", "search_index": 1, "default": "awal"}],
        "permissions": [{"role": "S07 Gudang", "read": 1, "write": 1}],
    });
    let extra = extra.as_object().unwrap().clone();
    doc.as_object_mut().unwrap().extend(extra);
    doc
}

/// The file tree of every app in `<root>/<app>/<app>/`.
fn write_apps(root: &Path) {
    let write = |rel: &str, text: &str| {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    for (app, module) in [
        ("s07app", "Uji Tujuh"),
        ("s07batal", "Uji Batal"),
        ("s07rusak", "Uji Rusak"),
        ("s07tolak", "Uji Tolak"),
    ] {
        write(&format!("{app}/{app}/__init__.py"), "");
        write(&format!("{app}/{app}/modules.txt"), &format!("{module}\n"));
    }
    let app = "s07app/s07app";
    write(
        &format!("{app}/uji_tujuh/doctype/s07_barang/s07_barang.json"),
        &doctype("S07 Barang", "Uji Tujuh", json!({})).to_string(),
    );
    write(
        &format!("{app}/uji_tujuh/doctype/s07_setelan/s07_setelan.json"),
        &doctype("S07 Setelan", "Uji Tujuh", json!({"issingle": 1})).to_string(),
    );
    write(
        &format!("{app}/uji_tujuh/report/s07_laporan/s07_laporan.json"),
        &json!({
            "doctype": "Report", "name": "S07 Laporan", "report_name": "S07 Laporan", "ref_doctype": "S07 Barang",
            "report_type": "Query Report", "is_standard": "Yes", "module": "Uji Tujuh", "add_total_row": 1,
            "query": "select judul from `tabS07 Barang`", "modified": "2026-01-02 10:00:00.000000",
            "columns": [{"fieldname": "judul", "fieldtype": "Data", "label": "Judul"}],
            "roles": [{"role": "S07 Gudang"}],
        })
        .to_string(),
    );
    write(
        &format!("{app}/fixtures/role.json"),
        &json!([{
            "doctype": "Role", "name": "S07 Fixture", "role_name": "S07 Fixture", "desk_access": 1,
            "modified": "2026-01-02 10:00:00.000000",
        }])
        .to_string(),
    );
    // Int names: an `autoincrement` DocType, its rows are numbered from the sequence.
    write(
        &format!("{app}/fixtures/kt_autoinc.json"),
        &json!([{"doctype": "KT AutoInc", "name": 900_001, "title": "S07 otomatis"}]).to_string(),
    );
    write(
        &format!("{app}/uji_tujuh/custom/todo.json"),
        &json!({
            "doctype": "ToDo", "sync_on_migrate": 0, "custom_perms": [], "links": [],
            "custom_fields": [{
                "name": "ToDo-custom_s07", "dt": "ToDo", "fieldname": "custom_s07", "fieldtype": "Data",
                "label": "S07", "insert_after": "description",
            }],
            "property_setters": [{
                "name": "ToDo-color-hidden", "doc_type": "ToDo", "doctype_or_field": "DocField", "field_name": "color",
                "property": "hidden", "property_type": "Check", "value": "1",
            }],
        })
        .to_string(),
    );
    write(
        "s07rusak/s07rusak/uji_rusak/doctype/s07_rusak/s07_rusak.json",
        &doctype("S07 Rusak", "Uji Rusak", json!({})).to_string(),
    );
    for (app, title) in CHECKED {
        let (module, name) = (format!("Uji {title}"), format!("S07 {title}"));
        let dir = format!("{app}/{app}/uji_{}", title.to_lowercase());
        let file = name.to_lowercase().replace(' ', "_");
        write(&format!("{app}/{app}/modules.txt"), &format!("{module}\n"));
        write(
            &format!("{dir}/doctype/{file}/{file}.json"),
            &doctype(&name, &module, json!({})).to_string(),
        );
        // After the DocType above in import order.
        let (rel, text) = match app {
            "s07json" => (format!("{dir}/doctype/s07_z/s07_z.json"), "{".to_owned()),
            // A type that an app may ship (`IMPORTABLE_DOCTYPES`, `frappe/model/sync.py:31`) but that has no importer
            // yet.
            "s07tipe" => (
                format!("{dir}/web_template/s07_templat/s07_templat.json"),
                json!({"doctype": "Web Template", "name": "S07 Templat"}).to_string(),
            ),
            "s07tunggal" => (
                format!("{dir}/doctype/s07_z/s07_z.json"),
                doctype("S07 Z", &module, json!({"issingle": 1})).to_string(),
            ),
            "s07fixture" => (
                format!("{app}/{app}/fixtures/auto_repeat.json"),
                json!([{"doctype": "Auto Repeat", "name": "S07 Ulang"}]).to_string(),
            ),
            // The folder `<module>_dashboard` may contain any DocType (`utils/dashboard.py:make_records_in_module`).
            "s07dasbor" => (
                format!("{dir}/uji_dasbor_dashboard/s07_ulang/s07_ulang.json"),
                json!({"doctype": "Auto Repeat", "name": "S07 Ulang"}).to_string(),
            ),
            "s07folder" => (
                format!("{app}/{app}/uji_foldre/doctype/s07_z/s07_z.json"),
                doctype("S07 Z", &module, json!({})).to_string(),
            ),
            _ => continue,
        };
        write(&rel, &text);
    }
    // An app in the snapshot: without its source `restore` installs no other app (DEV-72, DEV-88 c).
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../oracle/apps/karat_fixtures/karat_fixtures");
    for file in ["__init__.py", "modules.txt", "patches.txt"] {
        let text = std::fs::read_to_string(fixtures.join(file)).unwrap();
        write(&format!("karat_fixtures/karat_fixtures/{file}"), &text);
    }
}

fn app_def(name: &'static str, hooks: Json, callables: AppCallables) -> AppDef {
    AppDef {
        name,
        title: "Uji",
        version: "1.2.3",
        files: karat_upstream::frappe_app(),
        hooks,
        patches: Vec::new(),
        dashboards: Vec::new(),
        form_grid_templates: Vec::new(),
        callables,
        reports: ReportRegistry::default(),
    }
}

fn register_apps() {
    let mut set = AppSet::default();
    for (name, hooks, callables) in [
        (
            "s07app",
            json!({
                "before_install": ["s07app.install.proceed"], "after_install": ["s07app.install.proceed"],
                "after_sync": ["s07app.install.ending"],
                "scheduler_events": {"daily": ["s07app.tugas.daily"], "cron": {"5 4 * * *": ["s07app.tugas.pagi"]}},
            }),
            vec![
                ("s07app.install.proceed", Callable::Install(proceed)),
                ("s07app.install.ending", Callable::Install(ending)),
            ],
        ),
        (
            "s07batal",
            json!({"before_install": ["s07batal.install.abort"]}),
            vec![("s07batal.install.abort", Callable::Install(abort))],
        ),
        (
            "s07rusak",
            json!({"after_install": ["s07rusak.install.failed"]}),
            vec![("s07rusak.install.failed", Callable::Install(failed))],
        ),
        (
            "s07tolak",
            json!({"before_install": ["s07tolak.install.reject"]}),
            vec![("s07tolak.install.reject", Callable::Install(reject))],
        ),
    ] {
        let mut own = AppCallables::default();
        for (path, callable) in callables {
            own.insert(path, callable).unwrap();
        }
        set.insert(app_def(name, hooks, own)).unwrap();
    }
    for (name, _) in CHECKED {
        let path = format!("{name}.install.sebelum");
        let mut own = AppCallables::default();
        own.insert(&path, Callable::Install(before)).unwrap();
        let mut hooks = json!({"before_install": [path]});
        hooks["required_apps"] = match name {
            "s07butuh" => json!(["s07siap", "s07tipe"]),
            "s07putar" => json!(["s07siap", "s07balik"]),
            "s07balik" => json!(["s07putar"]),
            _ => json!([]),
        };
        set.insert(app_def(name, hooks, own)).unwrap();
    }
    assert!(install_apps(set).is_ok());
    let mut controllers = ControllerRegistry::builtin();
    controllers.plain("S07 Barang");
    controllers.plain("S07 Setelan");
    controllers.plain("S07 Rusak");
    for (_, title) in CHECKED {
        controllers.plain(&format!("S07 {title}"));
    }
    assert!(controller::install(controllers).is_ok());
}

struct TestDb {
    root: DbParams,
    db: String,
    dir: PathBuf,
}

impl TestDb {
    fn sql(&self, db: Option<&str>, sql: &str) -> String {
        run_sql(&self.root, db, sql).unwrap()
    }

    fn drop_db(&self) {
        let db = &self.db;
        let mut sql = format!("DROP DATABASE IF EXISTS `{db}`;\n");
        // `restore` creates the user for its connection host (`select user()`), next to '%' from `setup`.
        let hosts = format!("SELECT `host` FROM `mysql`.`user` WHERE `user` = '{db}';\n");
        for host in self.sql(None, &hosts).lines() {
            sql.push_str(&format!("DROP USER '{db}'@'{host}';\n"));
        }
        self.sql(None, &sql);
    }

    /// Result rows as tab-separated text.
    fn rows(&self, sql: &str) -> Vec<String> {
        self.sql(Some(&self.db), &format!("{sql};\n"))
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

impl Drop for TestDb {
    fn drop(&mut self) {
        self.drop_db();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn setup() -> Option<TestDb> {
    let src = PathBuf::from(std::env::var_os("KARAT_TEST_SITES")?);
    let password = std::env::var("KARAT_TEST_DB_ROOT_PASSWORD")
        .or_else(|_| std::env::var("ORACLE_DB_ROOT_PASSWORD"))
        .ok()?;
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let conf = karat_core::config::site_config(&src, Some(SITE)).unwrap();
    let t = TestDb {
        root: DbParams {
            user: "root".into(),
            password: Some(password),
            ..DbParams::server(&conf)
        },
        db: format!(
            "karat_m6s07_app_{}",
            conf.db_name().unwrap().trim_start_matches("karat_")
        ),
        dir: Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("s07-app-{}", std::process::id())),
    };
    let site_dir = t.dir.join("sites").join(SITE);
    std::fs::create_dir_all(&site_dir).unwrap();
    let common = "common_site_config.json";
    std::fs::copy(src.join(common), t.dir.join("sites").join(common)).unwrap();
    let secret = karat_core::random::generate_hash(16).unwrap();
    let config = json!({"db_name": t.db, "db_user": t.db, "db_password": secret});
    std::fs::write(site_dir.join("site_config.json"), config.to_string()).unwrap();
    t.drop_db();
    t.sql(
        None,
        &format!(
            "CREATE DATABASE `{0}` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;\n\
             CREATE USER '{0}'@'%' IDENTIFIED BY '{secret}';\nGRANT ALL ON `{0}`.* TO '{0}'@'%';\n",
            t.db
        ),
    );
    let gz = std::fs::File::open(workspace.join("fixtures/snapshot.sql.gz")).unwrap();
    let mut sql = String::new();
    flate2::read::MultiGzDecoder::new(gz)
        .read_to_string(&mut sql)
        .unwrap();
    t.sql(Some(&t.db), &sql);
    write_apps(&t.dir.join("apps"));
    Some(t)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn second_app() {
    let Some(t) = setup() else {
        eprintln!("KARAT_TEST_SITES/KARAT_TEST_DB_ROOT_PASSWORD is not set, skipped");
        return;
    };
    register_apps();
    let opts = GlobalOpts {
        site: Some(SITE.to_owned()),
        sites: t.dir.join("sites"),
        apps: t.dir.join("apps"),
        assets: PathBuf::from("/tidak/ada"),
        verbose: false,
        force: false,
    };
    let runner = SiteRunner::new(&opts).await.unwrap();
    // Redis cache with the test DB prefix from a run that was aborted.
    let site = runner.state().sites.get(SITE).await.unwrap();
    site.cache.delete_pattern("*").await.unwrap();
    let install = |app: &'static str| {
        runner.run(SITE, move |ctx| {
            Box::pin(async move {
                assert_eq!(perm_source(ctx).await, "Custom DocPerm");
                let result = install_app(ctx, app, &InstallOpts::default()).await;
                assert_eq!(ctx.flags.in_install, None);
                // Finished, stopped at `before_install`, or an error: Custom DocPerm applies again in this process.
                assert_eq!(perm_source(ctx).await, "Custom DocPerm", "{app}");
                Ok(result)
            })
        })
    };
    let jobs = t.rows("SELECT `name` FROM `tabScheduled Job Type`").len();
    install("s07app").await.unwrap().unwrap();
    assert_eq!(CALLS.load(Ordering::SeqCst), 2);
    let one = |sql: &str, want: &[&str]| assert_eq!(t.rows(sql), want, "{sql}");
    one(
        "SELECT `name`, `app_name`, `custom` FROM `tabModule Def` WHERE `name` LIKE 'Uji %'",
        &["Uji Tujuh\ts07app\t0"],
    );
    one(
        "SELECT `name`, `issingle`, `modified`, LENGTH(`migration_hash`) FROM `tabDocType` WHERE `name` LIKE 'S07 %' \
         ORDER BY `name`",
        &[
            "S07 Barang\t0\t2026-01-02 10:00:00.000000\t32",
            "S07 Setelan\t1\t2026-01-02 10:00:00.000000\t32",
        ],
    );
    // A `Report` of the app's files, with its children.
    one(
        "SELECT `report_name`, `ref_doctype`, `report_type`, `is_standard`, `module`, `add_total_row`, `query`, `modified` \
         FROM `tabReport` WHERE `name` = 'S07 Laporan'",
        &[
            "S07 Laporan\tS07 Barang\tQuery Report\tYes\tUji Tujuh\t1\tselect judul from `tabS07 Barang`\t\
           2026-01-02 10:00:00.000000",
        ],
    );
    one(
        "SELECT `fieldname`, `label` FROM `tabReport Column` WHERE `parent` = 'S07 Laporan'",
        &["judul\tJudul"],
    );
    one(
        "SELECT `role` FROM `tabHas Role` WHERE `parent` = 'S07 Laporan' AND `parenttype` = 'Report'",
        &["S07 Gudang"],
    );
    one(
        "SELECT `column_name` FROM `information_schema`.`statistics` WHERE `table_schema` = DATABASE() AND `table_name` = \
         'tabS07 Barang' AND `index_name` = 'judul'",
        &["judul"],
    );
    one(
        "SELECT `value` FROM `tabSingles` WHERE `doctype` = 'S07 Setelan' AND `field` = 'judul'",
        &["awal"],
    );
    one(
        "SELECT `name` FROM `tabRole` WHERE `name` LIKE 'S07 %' ORDER BY `name`",
        &["S07 Fixture", "S07 Gudang"],
    );
    one(
        "SELECT `method`, `frequency`, `cron_format` FROM `tabScheduled Job Type` WHERE `method` LIKE 's07app.%' ORDER BY \
         `method`",
        &[
            "s07app.tugas.daily\tDaily\t",
            "s07app.tugas.pagi\tCron\t5 4 * * *",
        ],
    );
    one(
        "SELECT `name` < 900001, `title` FROM `tabKT AutoInc` WHERE `title` = 'S07 otomatis'",
        &["1\tS07 otomatis"],
    );
    let now = t.rows("SELECT `name` FROM `tabScheduled Job Type`").len();
    assert_eq!(now, jobs + 2);
    one(
        "SELECT `fieldname`, `owner` FROM `tabCustom Field` WHERE `dt` = 'ToDo' AND `fieldname` = 'custom_s07'",
        &["custom_s07\tAdministrator"],
    );
    one(
        "SELECT `value` FROM `tabProperty Setter` WHERE `doc_type` = 'ToDo' AND `field_name` = 'color' AND `property` = \
         'hidden'",
        &["1"],
    );
    one(
        "SELECT `column_name` FROM `information_schema`.`columns` WHERE `table_schema` = DATABASE() AND `table_name` = \
         'tabToDo' AND `column_name` = 'custom_s07'",
        &["custom_s07"],
    );
    let apps = "[\"frappe\", \"karat_fixtures\", \"s07app\"]";
    let installed = "SELECT `defvalue` FROM `tabDefaultValue` WHERE `defkey` = 'installed_apps'";
    one(installed, &[apps]);
    one(
        "SELECT `app_name`, `app_version`, `has_setup_wizard` FROM `tabInstalled Application` WHERE `app_name` = 's07app'",
        &["s07app\t1.2.3\t0"],
    );
    let config = std::fs::read(opts.sites.join(SITE).join("site_config.json")).unwrap();
    let config: Json = serde_json::from_slice(&config).unwrap();
    assert_eq!(config["installed_apps"].to_string(), apps.replace(' ', ""));

    // Already installed: the hook is not called again. A `before_install` that answers False: nothing is written.
    install("s07app").await.unwrap().unwrap();
    assert_eq!(CALLS.load(Ordering::SeqCst), 2);
    install("s07batal").await.unwrap().unwrap();
    one(installed, &[apps]);
    one(
        "SELECT COUNT(*) FROM `tabModule Def` WHERE `name` = 'Uji Batal'",
        &["0"],
    );

    let Err(InstallError::Frappe(e)) = install("s07tolak").await.unwrap() else {
        panic!("a failing before_install must abort the install");
    };
    assert_eq!(e.message, "before_install failed");
    one(installed, &[apps]);

    // `after_install` fails: its error is passed on and the app leaves the list again.
    let Err(InstallError::Frappe(e)) = install("s07rusak").await.unwrap() else {
        panic!("a failing after_install must abort the install");
    };
    assert_eq!(e.message, "after_install failed");
    one(installed, &[apps]);
    one(
        "SELECT COUNT(*) FROM `tabInstalled Application` WHERE `app_name` = 's07rusak'",
        &["0"],
    );

    // What cannot be installed is rejected before the prerequisites, `before_install`, and the first write.
    let state = || {
        [
            "SELECT `name` FROM `tabModule Def` ORDER BY `name`",
            "SELECT `name` FROM `tabDocType` ORDER BY `name`",
            "SELECT `table_name` FROM `information_schema`.`tables` WHERE `table_schema` = DATABASE() ORDER BY 1",
            "SELECT DISTINCT `doctype` FROM `tabSingles` ORDER BY 1",
            installed,
        ]
        .map(|sql| t.rows(sql))
    };
    macro_rules! refused {
        ($app:expr, $exc:pat, $want:expr) => {{
            let before = state();
            let Err(InstallError::Frappe(e)) = install($app).await.unwrap() else {
                panic!("{} must be rejected", $app);
            };
            assert!(matches!(e.exc, $exc), "{}: {:?}", $app, e.exc);
            assert!(e.message.contains($want), "{}: {}", $app, e.message);
            assert_eq!(state(), before, "{}", $app);
            assert_eq!(BEFORE.load(Ordering::SeqCst), 0, "{}", $app);
        }};
    }
    refused!("s07json", ExcType::ValueError, "s07_z.json");
    refused!(
        "s07tipe",
        ExcType::NotImplementedError,
        "importing Web Template"
    );
    refused!("s07tunggal", ExcType::NotImplementedError, "S07 Z");
    refused!("s07fixture", ExcType::NotImplementedError, "Auto Repeat");
    refused!("s07dasbor", ExcType::NotImplementedError, "Auto Repeat");
    refused!("s07folder", ExcType::ModuleNotFoundError, "uji_foldre");
    // An item of the second prerequisite is rejected before the first prerequisite is installed.
    refused!(
        "s07butuh",
        ExcType::NotImplementedError,
        "importing Web Template"
    );
    refused!(
        "s07putar",
        ExcType::RecursionError,
        "s07putar -> s07balik -> s07putar"
    );
    // A standard Single that has no rows yet and whose controller is not ported yet.
    let run = |sql: &str| t.sql(Some(&t.db), sql);
    run("DELETE FROM `tabSingles` WHERE `doctype` = 'About Us Settings';");
    refused!("s07siap", ExcType::NotImplementedError, "About Us Settings");
    run("INSERT INTO `tabSingles` VALUES ('About Us Settings', 'name', 'About Us Settings');");
    // Desktop Icons, also for an app without a `desktop_icon/` folder.
    let page = "DELETE FROM `tabSingles` WHERE `doctype` = 'Desktop Settings' AND `field` = 'desktop_page';";
    run(&format!(
        "{page} INSERT INTO `tabSingles` VALUES ('Desktop Settings', 'desktop_page', 'Desktop Icons');"
    ));
    refused!("s07siap", ExcType::NotImplementedError, "Desktop Icons");
    run(page);
    install("s07siap").await.unwrap().unwrap();
    assert_eq!(BEFORE.load(Ordering::SeqCst), 1);
    drop(runner);
    restore_installs_apps(&t, &opts).await;
    site.cache.delete_pattern("*").await.unwrap();
}

/// `karat restore <file> <args>` as its own process, with the app directory `apps`: exit code and output.
fn restore_process(
    t: &TestDb,
    opts: &GlobalOpts,
    apps: &Path,
    file: &Path,
    args: &[&str],
) -> (Option<i32>, String) {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_karat"))
        .arg("--sites")
        .arg(&opts.sites)
        .arg("--apps")
        .arg(apps)
        .args(["--site", SITE, "restore"])
        .arg(file)
        .args(["--db-root-username", "root", "--db-root-password"])
        .arg(t.root.password.as_deref().unwrap())
        .args(args)
        .output()
        .unwrap();
    let text = String::from_utf8([out.stdout, out.stderr].concat()).unwrap();
    (out.status.code(), text)
}

/// `installer.py:_new_site` 112-115: `frappe` (already in the backup), `install_apps` in the config, then
/// `--install-app`.
async fn restore_installs_apps(t: &TestDb, opts: &GlobalOpts) {
    let config = opts.sites.join(SITE).join("site_config.json");
    let mut conf: Json = serde_json::from_slice(&std::fs::read(&config).unwrap()).unwrap();
    conf["install_apps"] = json!(["s07siap"]);
    std::fs::write(&config, conf.to_string()).unwrap();
    let snapshot = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/snapshot.sql.gz");
    let snapshot = std::fs::canonicalize(snapshot).unwrap();
    let installed = "SELECT `defvalue` FROM `tabDefaultValue` WHERE `defkey` = 'installed_apps'";
    let doctypes = "SELECT `name` FROM `tabDocType` WHERE `name` LIKE 'S07 %' ORDER BY `name`";

    // An app in the backup is not in the binary: its DB is restored, the requested app is skipped, exit 1 (DEV-88 c).
    let none = t.dir.join("tanpa-app");
    let (code, text) = restore_process(t, opts, &none, &snapshot, &["--install-app", "s07app"]);
    assert_eq!(code, Some(1), "{text}");
    for want in [
        "App karat_fixtures from the backup is not in this binary",
        "remove-from-installed-apps karat_fixtures",
        "Requested apps not installed yet: s07siap s07app.",
        "install-app s07siap s07app",
    ] {
        assert!(text.contains(want), "{want}\n{text}");
    }
    assert_eq!(t.rows(installed), ["[\"frappe\", \"karat_fixtures\"]"]);
    assert_eq!(t.rows(doctypes), Vec::<String>::new());

    let args = RestoreArgs {
        sql_file_path: snapshot,
        db_root_username: Some("root".to_owned()),
        db_root_password: t.root.password.clone(),
        install_app: vec!["s07app".to_owned()],
        ..RestoreArgs::default()
    };
    restore(opts, args).await.unwrap();
    assert_eq!(CALLS.load(Ordering::SeqCst), 4);
    assert_eq!(BEFORE.load(Ordering::SeqCst), 2);
    assert_eq!(
        t.rows(installed),
        ["[\"frappe\", \"karat_fixtures\", \"s07siap\", \"s07app\"]"]
    );
    assert_eq!(t.rows(doctypes), ["S07 Barang", "S07 Setelan", "S07 Siap"]);

    // A backup without `frappe` in `installed_apps`: D-4 S-CLI-07, exit 1, the app list is unchanged.
    let file = t.dir.join("tanpa-frappe.sql");
    let apps = "[\"karat_fixtures\"]";
    let sql = format!(
        "-- __Auth\nCREATE TABLE `tabDefaultValue` (`name` varchar(140) PRIMARY KEY, `creation` datetime(6), `parent` \
         varchar(140), `parenttype` varchar(140), `defkey` varchar(140), `defvalue` text);\nCREATE TABLE \
         `tabSingles` (`doctype` varchar(255), `field` varchar(255), `value` longtext);\nINSERT INTO \
         `tabDefaultValue` VALUES ('a', NOW(6), '__global', '__global', 'installed_apps', '{apps}');\n"
    );
    std::fs::write(&file, sql).unwrap();
    let (code, text) = restore_process(t, opts, &opts.apps, &file, &[]);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("install_app frappe during restore"), "{text}");
    assert_eq!(t.rows("SELECT `defvalue` FROM `tabDefaultValue`"), [apps]);
}
