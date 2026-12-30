//! Report files of an app during migrate (FR-DESK-12): `sync_for` imports the new and changed ones, skips the unchanged
//! ones, and keeps `ignore_values` (`frappe/modules/import_file.py` 28-37, `import_file_by_path`, `delete_old_doc`).
//! App installation is checked by `m6s07_install_app_db`. Needs `KARAT_TEST_SITES`; skipped without that env.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_cli::install::{SyncOpts, SyncReport, sync_for};
use karat_cli::migrate::preflight;
use karat_cli::{GlobalOpts, SiteRunner};
use karat_http::ServerPaths;
use serde_json::{Value as Json, json};
use std::path::{Path, PathBuf};

const SITE: &str = "karat.localhost";
const APP: &str = "karat_fixtures";
const REPORT: &str = "Uji M6S13 Impor";

/// A temporary `--apps` root; `frappe` is embedded.
struct Apps(PathBuf);

impl Apps {
    fn new(tag: &str) -> Apps {
        let dir = format!("s13-apps-{tag}-{}", std::process::id());
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(dir);
        std::fs::create_dir_all(root.join(APP).join(APP)).unwrap();
        Apps(root)
    }

    /// A file relative to the app package.
    fn write(&self, rel: &str, text: &str) {
        let path = self.0.join(APP).join(APP).join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn report(&self, doc: &Json) {
        let rel = "karat_fixtures/report/uji_m6s13_impor/uji_m6s13_impor.json";
        self.write(rel, &doc.to_string());
    }

    async fn runner(&self, sites: &Path) -> SiteRunner {
        let opts = GlobalOpts {
            site: Some(SITE.to_owned()),
            sites: sites.to_owned(),
            apps: self.0.clone(),
            assets: PathBuf::from("/tidak/ada"),
            verbose: false,
            force: false,
        };
        SiteRunner::new(&opts).await.unwrap()
    }
}

impl Drop for Apps {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let to = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &to);
        } else {
            std::fs::copy(entry.path(), to).unwrap();
        }
    }
}

/// The first cell of every row as text (`concat_ws`).
async fn rows(runner: &SiteRunner, sql: &'static str) -> Vec<String> {
    runner
        .run(SITE, move |ctx| {
            Box::pin(async move {
                let rows = karat_db::sql(&mut ctx.db, sql, &[]).await?;
                let cell = |r: &karat_db::Row| r["x"].as_str().unwrap().to_owned();
                Ok(rows.iter().map(cell).collect())
            })
        })
        .await
        .unwrap()
}

async fn execute(runner: &SiteRunner, statements: &'static [&'static str]) {
    runner
        .run(SITE, move |ctx| {
            Box::pin(async move {
                for sql in statements {
                    karat_db::execute(&mut ctx.db, sql, &[]).await?;
                }
                Ok(())
            })
        })
        .await
        .unwrap();
}

const CLEAN: &[&str] = &[
    "delete from `tabReport` where `name` = 'Uji M6S13 Impor'",
    "delete from `tabReport Column` where `parent` = 'Uji M6S13 Impor'",
    "delete from `tabHas Role` where `parent` = 'Uji M6S13 Impor'",
    "delete from `tabCustom Role` where `report` = 'Uji M6S13 Impor'",
];

const STORED: &str = "select concat_ws('|', `ref_doctype`, `report_type`, `is_standard`, `module`, `query`, `disabled`, \
     `add_total_row`, date(`modified`)) as `x` from `tabReport` where `name` = 'Uji M6S13 Impor'";
const CHILDREN: &str = "select concat_ws('|', 'kolom', `fieldname`) as `x` from `tabReport Column` \
     where `parent` = 'Uji M6S13 Impor' union all select concat_ws('|', 'role', `role`) from `tabHas Role` \
     where `parent` = 'Uji M6S13 Impor' and `parenttype` = 'Report' order by `x`";

async fn migrate(runner: &SiteRunner) -> SyncReport {
    runner
        .run(SITE, |ctx| {
            Box::pin(async move {
                ctx.flags.in_migrate = true;
                sync_for(ctx, APP, &SyncOpts::default()).await
            })
        })
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn app_report_files_on_migrate() {
    let Some(sites) = std::env::var_os("KARAT_TEST_SITES").map(PathBuf::from) else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let doc = |modified: &str, query: &str, column: &str, role: &str| {
        json!({
            "doctype": "Report", "name": REPORT, "report_name": REPORT, "ref_doctype": "KT Simple",
            "report_type": "Query Report", "is_standard": "Yes", "module": "Karat Fixtures", "query": query,
            "disabled": 0, "add_total_row": 1, "modified": modified,
            "columns": [{ "fieldname": column, "fieldtype": "Data", "label": column }],
            "roles": [{ "role": role }],
        })
    };
    let first = doc(
        "2026-01-02 10:00:00.000000",
        "select 1 as a",
        "a",
        "KT User",
    );

    // The check before migrate accepts the files; the app root is complete so that there are no orphaned documents.
    let full = Apps::new("lengkap");
    let source = std::env::var_os("KARAT_APPS").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../var/apps"),
        PathBuf::from,
    );
    copy(&source.join(APP), &full.0.join(APP));
    full.report(&first);
    let refused = full
        .runner(&sites)
        .await
        .run(SITE, |ctx| {
            Box::pin(async move {
                let paths = ServerPaths::of(ctx).unwrap();
                let checked = preflight::check(ctx, &paths.apps, false).await;
                Ok(checked.err().map(|e| e.to_string()))
            })
        })
        .await
        .unwrap();
    assert_eq!(refused, None);

    // Only its Report files, so the fixture DocTypes on the test site are not imported along with them.
    let apps = Apps::new("report");
    apps.write("modules.txt", "Karat Fixtures\n");
    apps.report(&first);
    let runner = apps.runner(&sites).await;
    execute(&runner, CLEAN).await;
    let imported = SyncReport {
        imported: vec![("Report".to_owned(), REPORT.to_owned())],
        ..SyncReport::default()
    };
    let skipped = SyncReport {
        skipped: 1,
        ..SyncReport::default()
    };

    // New.
    assert_eq!(migrate(&runner).await, imported);
    let new = "KT Simple|Query Report|Yes|Karat Fixtures|select 1 as a|0|1|2026-01-02";
    assert_eq!(rows(&runner, STORED).await, [new]);
    assert_eq!(rows(&runner, CHILDREN).await, ["kolom|a", "role|KT User"]);

    // Unchanged: changes made on the site stay.
    execute(
        &runner,
        &[
            "update `tabReport` set `disabled` = 1, `add_total_row` = 0, `query` = 'select 9 as site' \
             where `name` = 'Uji M6S13 Impor'",
            "insert into `tabCustom Role` (`name`, `creation`, `modified`, `report`) \
             values ('uji-m6s13-impor', now(), now(), 'Uji M6S13 Impor')",
        ],
    )
    .await;
    assert_eq!(migrate(&runner).await, skipped);
    let edited = "KT Simple|Query Report|Yes|Karat Fixtures|select 9 as site|1|0|2026-01-02";
    assert_eq!(rows(&runner, STORED).await, [edited]);

    // Changed: the file content wins, except for `ignore_values`; a Custom Role does not belong to the file and is not
    // deleted with it.
    apps.report(&doc(
        "2026-01-03 10:00:00.000000",
        "select 2 as b",
        "b",
        "System Manager",
    ));
    assert_eq!(migrate(&runner).await, imported);
    let updated = "KT Simple|Query Report|Yes|Karat Fixtures|select 2 as b|1|0|2026-01-03";
    assert_eq!(rows(&runner, STORED).await, [updated]);
    let children = rows(&runner, CHILDREN).await;
    assert_eq!(children, ["kolom|b", "role|System Manager"]);
    let custom = "select `name` as `x` from `tabCustom Role` where `report` = 'Uji M6S13 Impor'";
    assert_eq!(rows(&runner, custom).await, ["uji-m6s13-impor"]);
    assert_eq!(migrate(&runner).await, skipped);
    execute(&runner, CLEAN).await;
}
