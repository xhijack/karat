//! `install_app("frappe")` (M6 S7a, FR-CLI-2; `frappe/installer.py:install_app`) on an empty DB that only contains
//! `framework_mariadb.sql` and the helper tables, compared with the DB made by `bench new-site` v16.63.1
//! (`fixtures/doctor-v1/fresh.sql.gz`, or the file in `KARAT_NEWSITE_REF`) in both directions: all tables, indexes, and
//! sequences, and all rows (importers, hooks, and the seed `install/seed.json`). Install times and hash names are made
//! equal first.
//!
//! ```text
//! KARAT_DB=karat_m6s07 KARAT_SITES_DIR=var/sites-karat_m6s07 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s07 KARAT_TEST_DB_ROOT_PASSWORD=... \
//!   cargo test -p karat-cli --test m6s07_install_db -- --nocapture
//! ```
//!
//! Skipped without both env variables. The DBs and users `karat_m6s07_inst_*` and `karat_m6s07_ref_*` are created and
//! dropped by this test.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_cli::GlobalOpts;
use karat_cli::install::{InstallError, InstallOpts, SyncOpts, install_app, sync_for};
use karat_cli::mariadb::{DbParams, run_sql};
use karat_cli::sites::SiteRunner;
use karat_core::{Ctx, Value};
use karat_http::ServerPaths;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

const SITE: &str = "karat.localhost";

/// A test DB: created empty, dropped on drop together with its user and site directory.
struct TestDb {
    root: DbParams,
    /// The snapshot DB that `KARAT_TEST_SITES` points to; only read.
    snapshot: String,
    db: String,
    dir: PathBuf,
}

impl TestDb {
    /// `None` if the test env is not set.
    fn new(src_sites: &Path, tag: &str) -> Option<TestDb> {
        let password = std::env::var("KARAT_TEST_DB_ROOT_PASSWORD")
            .or_else(|_| std::env::var("ORACLE_DB_ROOT_PASSWORD"))
            .ok()?;
        let conf = karat_core::config::site_config(src_sites, Some(SITE)).unwrap();
        let snapshot = conf.db_name().unwrap().to_owned();
        let db = format!(
            "karat_m6s07_{tag}_{}",
            snapshot.trim_start_matches("karat_")
        );
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("s07-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sites").join(SITE)).unwrap();
        std::fs::copy(
            src_sites.join("common_site_config.json"),
            dir.join("sites/common_site_config.json"),
        )
        .unwrap();
        let secret = karat_core::random::generate_hash(16).unwrap();
        std::fs::write(
            dir.join("sites").join(SITE).join("site_config.json"),
            format!(
                "{{\"db_name\": \"{db}\", \"db_user\": \"{db}\", \"db_password\": \"{secret}\"}}"
            ),
        )
        .unwrap();
        let root = DbParams {
            user: "root".into(),
            password: Some(password),
            ..DbParams::server(&conf)
        };
        let t = TestDb {
            root,
            snapshot,
            db,
            dir,
        };
        t.drop_db();
        t.sql(
            None,
            &format!(
                "CREATE DATABASE `{0}` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;\n\
                 CREATE USER '{0}'@'%' IDENTIFIED BY '{secret}';\nGRANT ALL ON `{0}`.* TO '{0}'@'%';\n",
                t.db
            ),
        );
        Some(t)
    }

    fn sql(&self, db: Option<&str>, sql: &str) -> String {
        run_sql(&self.root, db, sql).unwrap()
    }

    fn drop_db(&self) {
        let sql = format!(
            "DROP DATABASE IF EXISTS `{0}`;\nDROP USER IF EXISTS '{0}'@'%';\n",
            self.db
        );
        self.sql(None, &sql);
    }

    fn opts(&self) -> GlobalOpts {
        opts(&self.dir.join("sites"))
    }
}

impl Drop for TestDb {
    fn drop(&mut self) {
        self.drop_db();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A `bench new-site` v16.63.1 dump that contains only frappe.
fn reference_dump() -> String {
    let path = std::env::var_os("KARAT_NEWSITE_REF").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/doctor-v1/fresh.sql.gz"),
        PathBuf::from,
    );
    let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut sql = String::new();
    flate2::read::MultiGzDecoder::new(file)
        .read_to_string(&mut sql)
        .unwrap();
    sql
}

fn opts(sites: &Path) -> GlobalOpts {
    GlobalOpts {
        site: Some(SITE.to_owned()),
        sites: sites.to_owned(),
        apps: PathBuf::from("/tidak/ada"),
        assets: PathBuf::from("/tidak/ada"),
        verbose: false,
        force: false,
    }
}

type Rows = Vec<BTreeMap<String, Option<String>>>;

async fn rows(ctx: &mut Ctx, sql: &str) -> Rows {
    karat_db::sql(&mut ctx.db, sql, &[])
        .await
        .unwrap()
        .into_iter()
        .map(|r| {
            r.into_iter()
                .map(|(k, v)| {
                    let v = (!matches!(v, Value::Null)).then(|| karat_doc::pyval::cstr(&v));
                    (k, v)
                })
                .collect()
        })
        .collect()
}

/// The content of one DB in a form that can be compared.
#[derive(Default)]
struct Dump {
    /// Table (or sequence) -> lines of `SHOW CREATE TABLE`.
    tables: BTreeMap<String, Vec<String>>,
    /// Table -> its rows, only tables with content.
    data: BTreeMap<String, Rows>,
}

async fn dump(ctx: &mut Ctx) -> Dump {
    let mut out = Dump::default();
    let names = rows(
        ctx,
        "SELECT `table_name` AS `n`, `table_type` AS `t` FROM `information_schema`.`tables` WHERE `table_schema` = \
         DATABASE()",
    )
    .await;
    for row in names {
        let (name, kind) = (row["n"].clone().unwrap(), row["t"].clone().unwrap());
        if kind == "SEQUENCE" {
            out.tables.insert(name, vec![kind]);
            continue;
        }
        let def = rows(ctx, &format!("SHOW CREATE TABLE `{name}`")).await;
        let text = def[0]["Create Table"].clone().unwrap();
        let mut lines: Vec<String> = text
            .lines()
            .skip(1)
            .map(|l| l.trim().trim_end_matches(',').to_owned())
            .collect();
        if let Some(last) = lines.last_mut()
            && let Some(at) = last.find("AUTO_INCREMENT=")
        {
            let end = last[at..].find(' ').map_or(last.len(), |i| at + i + 1);
            last.replace_range(at..end, "");
        }
        let data = rows(ctx, &format!("SELECT * FROM `{name}`")).await;
        // The Administrator password is written by `karat new-site`, not by `install_app`.
        if !data.is_empty() && name != "__Auth" {
            out.data.insert(name.clone(), data);
        }
        out.tables.insert(name, lines);
    }
    out
}

/// The same name in both DBs for one row; a hash name is replaced by its natural key.
fn row_key(table: &str, row: &BTreeMap<String, Option<String>>) -> String {
    let get = |k: &str| row.get(k).cloned().flatten().unwrap_or_default();
    match table {
        "tabSingles" => format!("{}.{}", get("doctype"), get("field")),
        "tabDefaultValue" => format!("{}.{}", get("parent"), get("defkey")),
        "tabPatch Log" => get("patch"),
        "tabScheduled Job Type" => get("method"),
        "tabEmail Unsubscribe" => get("email"),
        // Its `idx` follows the creation order of the Roles, which differs between installs ([`admin_roles`]).
        "tabHas Role" => format!("{}.{}.{}", get("parenttype"), get("parent"), get("role")),
        _ if !get("parent").is_empty() => {
            format!("{}.{}#{}", get("parent"), get("parentfield"), get("idx"))
        }
        _ => get("name"),
    }
}

/// The roles of Administrator by `idx`, and the order that `add_roles(*get_all("Role", pluck="name"))` writes:
/// `Administrator` from `install_basic_docs`, then all other Roles by `creation desc`.
fn admin_roles(dump: &Dump) -> (Vec<String>, Vec<String>) {
    let text = |row: &BTreeMap<String, Option<String>>, k: &str| row[k].clone().unwrap();
    let mut got: Vec<(u32, String)> = dump.data["tabHas Role"]
        .iter()
        .filter(|r| r["parent"].as_deref() == Some("Administrator"))
        .map(|r| (text(r, "idx").parse().unwrap(), text(r, "role")))
        .collect();
    got.sort_unstable();
    assert!(got.iter().map(|(idx, _)| *idx).eq(1..=got.len() as u32));
    let mut roles: Vec<(String, String)> = dump.data["tabRole"]
        .iter()
        .map(|r| (text(r, "creation"), text(r, "name")))
        .filter(|(_, name)| name != "Administrator")
        .collect();
    roles.sort_unstable_by(|a, b| b.cmp(a));
    let mut want = vec!["Administrator".to_owned()];
    want.extend(roles.into_iter().map(|(_, name)| name));
    (got.into_iter().map(|(_, role)| role).collect(), want)
}

/// `security_settings.py:public_expires_section`: `Expires:` in that Single is one year after its `modified`
/// (Asia/Kolkata), in UTC.
async fn expires_one_year_after_modified(ctx: &mut Ctx) {
    let sql = "SELECT ABS(TIMESTAMPDIFF(SECOND, STR_TO_DATE(SUBSTRING_INDEX(t.`value`, 'Expires: ', -1), \
               '%Y-%m-%dT%H:%i:%sZ'), m.`value` + INTERVAL 1 YEAR - INTERVAL 330 MINUTE)) <= 1 AS `ok` FROM `tabSingles` \
               t JOIN `tabSingles` m ON m.`doctype` = t.`doctype` AND m.`field` = 'modified' WHERE t.`field` = \
               'security_txt'";
    assert_eq!(rows(ctx, sql).await[0]["ok"].as_deref(), Some("1"));
}

/// `fixtures/newsite-v16.63.1/manifest.json`: the row count per table and the tables that `install_app` itself writes.
fn manifest() -> serde_json::Value {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/newsite-v16.63.1/manifest.json");
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// Differences of `ours` against `theirs` as text. A time after `tag_time` (commit of the upstream tag) is an install
/// time.
fn compare(ours: &Dump, theirs: &Dump, tag_time: &str) -> Vec<String> {
    let mut out = Vec::new();
    let (a, b): (BTreeSet<_>, BTreeSet<_>) =
        (ours.tables.keys().collect(), theirs.tables.keys().collect());
    for t in a.symmetric_difference(&b) {
        let side = if a.contains(t) { "Karat" } else { "upstream" };
        out.push(format!("table {t}: only {side}"));
    }
    for (name, x) in &ours.tables {
        let Some(y) = theirs.tables.get(name) else {
            continue;
        };
        for l in x.iter().filter(|l| !y.contains(l)) {
            out.push(format!("table {name}: only Karat: {l}"));
        }
        for l in y.iter().filter(|l| !x.contains(l)) {
            out.push(format!("table {name}: only upstream: {l}"));
        }
        if x != y && x.iter().all(|l| y.contains(l)) && x.len() == y.len() {
            out.push(format!("table {name}: order differs"));
        }
    }
    for (side, dump) in [("Karat", ours), ("upstream", theirs)] {
        let (got, want) = admin_roles(dump);
        if got != want {
            out.push(format!("Administrator roles {side}: {got:?}, not {want:?}"));
        }
    }
    let is_time = |v: &str| v.len() >= 19 && v.as_bytes()[4] == b'-' && v.as_bytes()[13] == b':';
    let index = |table: &str, dump: &Dump| {
        let mut out = BTreeMap::new();
        for row in dump.data.get(table).into_iter().flatten() {
            let key = row_key(table, row);
            let named = row.get("name").is_none_or(|n| n.as_deref() == Some(&key));
            let mut row = row.clone();
            if !named {
                row.remove("name");
            }
            if table == "tabHas Role" && key.starts_with("User.Administrator.") {
                row.remove("idx");
            }
            let expires = key == "Security Settings.security_txt";
            for v in row.values_mut().flatten() {
                if is_time(v) && v.as_str() > tag_time {
                    *v = "<installation>".to_owned();
                }
                if expires && let Some(at) = v.find("Expires: ") {
                    // Checked by `expires_one_year_after_modified`.
                    v.truncate(at);
                }
            }
            assert!(
                out.insert(key.clone(), row).is_none(),
                "{table} {key} duplicate"
            );
        }
        out
    };
    // Rows by `creation`, the default order of many Desk lists.
    let by_creation = |table: &str, dump: &Dump| {
        let mut out: Vec<_> = dump.data[table]
            .iter()
            .map(|r| (r.get("creation").cloned().flatten(), row_key(table, r)))
            .collect();
        out.sort_unstable();
        out.into_iter().map(|(_, key)| key).collect::<Vec<_>>()
    };
    let generated = manifest()["generated"].clone();
    let tables: BTreeSet<&String> = ours.data.keys().chain(theirs.data.keys()).collect();
    for table in tables {
        let (x, y) = (index(table, ours), index(table, theirs));
        for k in x.keys().filter(|k| !y.contains_key(*k)) {
            out.push(format!("{table} {k}: only Karat"));
        }
        for (k, theirs) in &y {
            let Some(ours) = x.get(k) else {
                out.push(format!("{table} {k}: only upstream"));
                continue;
            };
            for (col, want) in theirs {
                // A column that is missing on one side already shows up in the table differences.
                if let Some(got) = ours.get(col).filter(|got| *got != want) {
                    out.push(format!(
                        "{table} {k}.{col}: Karat {got:?}, upstream {want:?}"
                    ));
                }
            }
        }
        let own_order = generated
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t == table.as_str());
        let (x_order, y_order) = (by_creation(table, ours), by_creation(table, theirs));
        if !own_order
            && x.len() == y.len()
            && let Some((x, y)) = x_order.iter().zip(&y_order).find(|(x, y)| x != y)
        {
            out.push(format!(
                "{table}: creation order differs starting at {x:?}, not {y:?}"
            ));
        }
    }
    out
}

/// Commit time of the upstream tag (`crates/karat-upstream/data/UPSTREAM`), in the format of a `datetime` column.
async fn tag_time(ctx: &mut Ctx) -> String {
    let seconds = include_str!("../../karat-upstream/data/UPSTREAM")
        .lines()
        .find_map(|l| l.strip_prefix("commit_time="))
        .unwrap();
    let sql = format!("SELECT CAST(FROM_UNIXTIME({seconds}) AS CHAR) AS `t`");
    rows(ctx, &sql).await[0]["t"].clone().unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn frappe_from_scratch_matches_upstream() {
    let Some(src) = std::env::var_os("KARAT_TEST_SITES").map(PathBuf::from) else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let Some(t) = TestDb::new(&src, "inst") else {
        eprintln!("KARAT_TEST_DB_ROOT_PASSWORD is not set, skipped");
        return;
    };
    let apps = karat_http::layered_apps(PathBuf::from("/tidak/ada"), Vec::new());
    let sql = apps
        .read("frappe", "database/mariadb/framework_mariadb.sql")
        .unwrap()
        .unwrap();
    t.sql(Some(&t.db), &String::from_utf8(sql).unwrap());
    // `karat new-site` creates the helper tables before it installs apps (`frappe/installer.py:_new_site`).
    let snapshot = &t.snapshot;
    for aux in ["__global_search", "__UserSettings"] {
        t.sql(
            Some(&t.db),
            &format!("CREATE TABLE `{aux}` LIKE `{snapshot}`.`{aux}`;"),
        );
    }
    let runner = SiteRunner::new(&t.opts()).await.unwrap();
    let started = std::time::Instant::now();
    runner
        .run(SITE, |ctx| {
            Box::pin(async move {
                install_app(ctx, "frappe", &InstallOpts::default()).await?;
                Ok(())
            })
        })
        .await
        .unwrap();
    println!(
        "install_app: {:.1} seconds",
        started.elapsed().as_secs_f64()
    );

    let (ours, again) = runner
        .run(SITE, |ctx| {
            Box::pin(async move {
                assert!(ServerPaths::of(ctx).is_some());
                assert_eq!(ctx.flags.in_install, None);
                let apps = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
                assert_eq!(*apps.as_ref(), ["frappe"]);
                let ours = dump(ctx).await;
                expires_one_year_after_modified(ctx).await;
                // Second install: the app is already there, nothing is imported again.
                install_app(ctx, "frappe", &InstallOpts::default()).await?;
                let again = sync_for(ctx, "frappe", &SyncOpts::default()).await?;
                let Err(InstallError::UnknownApp(app)) =
                    install_app(ctx, "tidak_ada", &InstallOpts::default()).await
                else {
                    panic!("an app that does not exist must be rejected");
                };
                assert_eq!(app, "tidak_ada");
                Ok((ours, again))
            })
        })
        .await
        .unwrap();
    let reference = TestDb::new(&src, "ref").unwrap();
    reference.sql(Some(&reference.db), &reference_dump());
    let (theirs, tag_time) = SiteRunner::new(&reference.opts())
        .await
        .unwrap()
        .run(SITE, |ctx| {
            Box::pin(async move {
                expires_one_year_after_modified(ctx).await;
                Ok((dump(ctx).await, tag_time(ctx).await))
            })
        })
        .await
        .unwrap();
    println!("{} tables", ours.tables.len());
    println!(
        "repeated import: {} imported, {} skipped, {} not supported yet",
        again.imported.len(),
        again.skipped,
        again.unsupported.len()
    );
    let rows = |dump: &Dump| -> BTreeMap<String, usize> {
        dump.data
            .iter()
            .map(|(t, r)| (t.clone(), r.len()))
            .collect()
    };
    let mut want: BTreeMap<String, usize> =
        serde_json::from_value(manifest()["rows"].clone()).unwrap();
    want.remove("__Auth");
    assert_eq!(
        rows(&theirs),
        want,
        "the reference is not the source of the manifest"
    );
    println!(
        "{} rows in {} tables",
        want.values().sum::<usize>(),
        want.len()
    );
    let diff = compare(&ours, &theirs, &tag_time);
    assert!(diff.is_empty(), "differences:\n{}", diff.join("\n"));
    // 333 DocTypes; `docperm` twice in the list.
    assert_eq!(again.imported, Vec::<(String, String)>::new());
    assert_eq!(again.skipped, 334);
}
