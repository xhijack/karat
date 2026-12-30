//! Print Format and Print Style from app files (FR-DESK-13): `install-app`, migrate, and `uninstall-app`.
//! `modules/import_file.py:import_doc` sets `ignore_validate`, so `validate` and `before_save` of the controller do not
//! run: a template with wrong syntax is saved, and `pdf_generator` is not filled. Fixtures do run `validate`, and Jinja
//! syntax that is not supported yet does not stop the install (K-M6-96, ADR 0003).
//!
//! Needs `KARAT_TEST_SITES` and `KARAT_TEST_DB_ROOT_PASSWORD`; skipped without both. The DB `karat_m6s14_impor` is
//! created from `fixtures/snapshot.sql.gz` and dropped by this test.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_cli::apps::install_apps as run_install;
use karat_cli::apps::uninstall::{RemoveOpts, Removed, remove_app};
use karat_cli::install::{SyncOpts, sync_for};
use karat_cli::mariadb::{DbParams, run_sql};
use karat_cli::migrate::output::Output;
use karat_cli::{GlobalOpts, SiteRunner};
use karat_jobs::queue::{RedisClients, SiteQueue, redis_queue_url};
use karat_sdk::app::{AppCallables, AppDef, AppSet};
use karat_sdk::report::ReportRegistry;
use serde_json::{Value as Json, json};
use std::io::Read as _;
use std::path::{Path, PathBuf};

const SITE: &str = "karat.localhost";
const APP: &str = "s14cetak";
const DB: &str = "karat_m6s14_impor";
const BROKEN: &str = "{% if doc.title %}\n{{ doc.title }";

struct TestDb {
    root: DbParams,
    dir: PathBuf,
}

impl TestDb {
    fn sql(&self, db: Option<&str>, sql: &str) -> String {
        run_sql(&self.root, db, sql).unwrap()
    }

    fn rows(&self, sql: &str) -> Vec<String> {
        let out = self.sql(Some(DB), &format!("{sql};\n"));
        out.lines().map(str::to_owned).collect()
    }

    fn drop_db(&self) {
        self.sql(
            None,
            &format!("DROP DATABASE IF EXISTS `{DB}`;\nDROP USER IF EXISTS '{DB}'@'%';\n"),
        );
    }

    /// Writes a document file of the app.
    fn write(&self, folder: &str, doc: &Json) {
        let name = doc["name"].as_str().unwrap();
        let file = name.to_lowercase().replace(' ', "_");
        let rel = format!("apps/{APP}/{APP}/uji_cetak/{folder}/{file}/{file}.json");
        self.text(&rel, &doc.to_string());
    }

    fn text(&self, rel: &str, text: &str) {
        let path = self.dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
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
    let password = std::env::var("KARAT_TEST_DB_ROOT_PASSWORD").ok()?;
    let conf = karat_core::config::site_config(&src, Some(SITE)).unwrap();
    let dir = format!("s14-impor-{}", std::process::id());
    let t = TestDb {
        root: DbParams {
            user: "root".into(),
            password: Some(password),
            ..DbParams::server(&conf)
        },
        dir: Path::new(env!("CARGO_TARGET_TMPDIR")).join(dir),
    };
    let common = std::fs::read_to_string(src.join("common_site_config.json")).unwrap();
    t.text("sites/common_site_config.json", &common);
    let secret = karat_core::random::generate_hash(16).unwrap();
    let config = json!({ "db_name": DB, "db_user": DB, "db_password": secret });
    t.text(
        &format!("sites/{SITE}/site_config.json"),
        &config.to_string(),
    );
    t.drop_db();
    t.sql(
        None,
        &format!(
            "CREATE DATABASE `{DB}` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;\n\
             CREATE USER '{DB}'@'%' IDENTIFIED BY '{secret}';\nGRANT ALL ON `{DB}`.* TO '{DB}'@'%';\n"
        ),
    );
    let snapshot = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/snapshot.sql.gz");
    let mut sql = String::new();
    flate2::read::MultiGzDecoder::new(std::fs::File::open(snapshot).unwrap())
        .read_to_string(&mut sql)
        .unwrap();
    t.sql(Some(DB), &sql);
    t.text(&format!("apps/{APP}/{APP}/__init__.py"), "");
    t.text(&format!("apps/{APP}/{APP}/modules.txt"), "Uji Cetak\n");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../oracle/apps/karat_fixtures/karat_fixtures");
    for file in ["__init__.py", "modules.txt", "patches.txt"] {
        let text = std::fs::read_to_string(fixtures.join(file)).unwrap();
        t.text(&format!("apps/karat_fixtures/karat_fixtures/{file}"), &text);
    }
    Some(t)
}

fn format_doc(name: &str, day: &str, extra: Json) -> Json {
    let mut doc = json!({
        "doctype": "Print Format", "name": name, "doc_type": "KT Simple", "module": "Uji Cetak", "standard": "Yes",
        "print_format_type": "Jinja", "disabled": 0,
        "creation": "2026-12-01 10:00:00.000000", "modified": format!("2026-12-{day} 10:00:00.000000"),
        "roles": [{ "doctype": "Has Role", "role": "KT User" }],
    });
    doc.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    doc
}

fn style_doc(day: &str, css: &str) -> Json {
    json!({
        "doctype": "Print Style", "name": "S14 Gaya", "print_style_name": "S14 Gaya", "standard": 1, "disabled": 0,
        "css": css, "creation": "2026-12-01 10:00:00.000000", "modified": format!("2026-12-{day} 10:00:00.000000"),
    })
}

async fn migrate(runner: &SiteRunner) -> Vec<String> {
    let report = runner.run(SITE, |ctx| {
        Box::pin(async move {
            ctx.flags.in_migrate = true;
            sync_for(ctx, APP, &SyncOpts::default()).await
        })
    });
    let imported = report.await.unwrap().imported;
    imported.into_iter().map(|(_, name)| name).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn app_print_files() {
    let Some(t) = setup() else {
        eprintln!("KARAT_TEST_SITES/KARAT_TEST_DB_ROOT_PASSWORD is not set, skipped");
        return;
    };
    let mut set = AppSet::default();
    set.insert(AppDef {
        name: APP,
        title: "Uji",
        version: "0.1.0",
        files: karat_upstream::frappe_app(),
        hooks: json!({}),
        patches: Vec::new(),
        dashboards: Vec::new(),
        form_grid_templates: Vec::new(),
        callables: AppCallables::default(),
        reports: ReportRegistry::default(),
    })
    .unwrap();
    assert!(karat_sdk::app::install_apps(set).is_ok());
    let mut controllers = karat_doc::controller::ControllerRegistry::builtin();
    karat_desk::register_controllers(&mut controllers);
    karat_email::register_controllers(&mut controllers);
    assert!(karat_doc::controller::install(controllers).is_ok());

    let builder = r#"{"sections": []}"#;
    let custom = |day: &str, html: &str| {
        format_doc(
            "S14 Rusak",
            day,
            json!({ "custom_format": 1, "html": html }),
        )
    };
    t.write("print_format", &custom("01", BROKEN));
    let fixture = json!([{
        "doctype": "Print Format", "name": "S14 Titipan", "doc_type": "KT Simple", "module": "Uji Cetak", "standard": "No",
        "custom_format": 1, "print_format_type": "Jinja", "html": "{{ doc.title[1, 2] }}",
    }]);
    t.text(
        &format!("apps/{APP}/{APP}/fixtures/print_format.json"),
        &fixture.to_string(),
    );
    // `{% print %}` is valid in Jinja2 and unknown to minijinja.
    let email = json!([{
        "doctype": "Email Template", "name": "S14 Surat", "subject": "Halo", "response": "{% print doc.name %}",
    }]);
    t.text(
        &format!("apps/{APP}/{APP}/fixtures/email_template.json"),
        &email.to_string(),
    );
    let beta = json!({ "print_format_builder_beta": 1, "format_data": builder });
    t.write("print_format", &format_doc("S14 Susun", "01", beta));
    t.write("print_style", &style_doc("01", "p { color: red }"));

    let opts = GlobalOpts {
        site: Some(SITE.to_owned()),
        sites: t.dir.join("sites"),
        apps: t.dir.join("apps"),
        assets: PathBuf::from("/tidak/ada"),
        verbose: false,
        force: false,
    };
    let runner = SiteRunner::new(&opts).await.unwrap();
    let site = runner.state().sites.get(SITE).await.unwrap();
    site.cache.delete_pattern("*").await.unwrap();
    let queue = SiteQueue::new(RedisClients::default().get(redis_queue_url(&site)), DB);
    let waiting = queue.pending().await.unwrap();

    let failed = run_install(&opts, &[APP.to_owned()]).await.unwrap();
    assert!(failed.is_empty(), "{failed:?}");
    let formats = "SELECT CONCAT_WS('|', p.`name`, IFNULL(p.`html`, p.`format_data`), IFNULL(p.`pdf_generator`, 'NULL'), \
                   p.`disabled`, DATE(p.`modified`), r.`role`) FROM `tabPrint Format` p \
                   JOIN `tabHas Role` r ON r.`parent` = p.`name` AND r.`parenttype` = 'Print Format' ORDER BY p.`name`";
    let broken = BROKEN.replace('\n', "\\n");
    let installed = [
        format!("S14 Rusak|{broken}|NULL|0|2026-12-01|KT User"),
        format!("S14 Susun|{builder}|NULL|0|2026-12-01|KT User"),
    ];
    assert_eq!(t.rows(formats), installed);
    assert_eq!(
        t.rows("SELECT `html` FROM `tabPrint Format` WHERE `name` = 'S14 Titipan'"),
        ["{{ doc.title[1, 2] }}"]
    );
    assert_eq!(
        t.rows("SELECT `response` FROM `tabEmail Template` WHERE `name` = 'S14 Surat'"),
        ["{% print doc.name %}"]
    );
    let style = "SELECT CONCAT_WS('|', `css`, `disabled`, DATE(`modified`)) FROM `tabPrint Style` WHERE `name` = 'S14 Gaya'";
    assert_eq!(t.rows(style), ["p { color: red }|0|2026-12-01"]);

    // An unchanged file is skipped; a changed one wins, except for `disabled`, which the site chooses.
    assert_eq!(migrate(&runner).await, Vec::<String>::new());
    for table in ["Print Format", "Print Style"] {
        t.rows(&format!(
            "UPDATE `tab{table}` SET `disabled` = 1 WHERE `name` LIKE 'S14 %'"
        ));
    }
    t.write("print_format", &custom("02", "{{ doc.name }}"));
    t.write("print_style", &style_doc("02", "p { color: blue }"));
    assert_eq!(migrate(&runner).await, ["S14 Rusak", "S14 Gaya"]);
    assert_eq!(
        t.rows(formats),
        [
            "S14 Rusak|{{ doc.name }}|NULL|1|2026-12-02|KT User".to_owned(),
            installed[1].replace("|0|", "|1|"),
        ]
    );
    assert_eq!(t.rows(style), ["p { color: blue }|1|2026-12-02"]);
    // `enqueue_preview_generation` is silent during an import.
    assert_eq!(queue.pending().await.unwrap(), waiting);

    // A Print Format links to the app's module, a Print Style does not.
    let remove = RemoveOpts {
        dry_run: false,
        yes: true,
        no_backup: true,
        force: false,
    };
    let out = Output::capture();
    let removed = remove_app(&opts, &runner, SITE, APP, remove, &out).await;
    assert_eq!(removed.unwrap(), Removed::Done, "{}", out.text());
    let left = "SELECT `name` FROM `tabPrint Format` WHERE `name` LIKE 'S14 %' \
                UNION ALL SELECT `name` FROM `tabHas Role` WHERE `parent` LIKE 'S14 %' \
                UNION ALL SELECT `name` FROM `tabPrint Style` WHERE `name` LIKE 'S14 %'";
    assert_eq!(t.rows(left), ["S14 Gaya"]);
    site.cache.delete_pattern("*").await.unwrap();
}
