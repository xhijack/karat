//! Tests of `karat execute` (FR-CLI-13, DEV-63) through the binary. The `bench execute` output on OE to compare with:
//! docs/m6/ops.md 2.5.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s08 cargo test -p karat-cli --test execute
//! ```

#![allow(clippy::unwrap_used)]

mod m6s08_common;

use karat_cli::mariadb::{DbParams, run_sql};
use m6s08_common::{Out, SITE, Work, test_site};

fn setup(tag: &str) -> Option<Work> {
    let (common, conf) = test_site()?;
    let work = Work::new(tag);
    work.write_common(&common);
    work.write_site(SITE, &conf);
    Some(work)
}

fn execute(w: &Work, args: &[&str]) -> Out {
    w.karat(&[&["--site", SITE, "execute"], args].concat())
}

/// Stdout is exactly `expected` while the process log is written to stderr, so a script can capture it (K-M6-21).
#[track_caller]
fn prints(w: &Work, args: &[&str], expected: &str) {
    let o = execute(w, args);
    assert_eq!(
        (o.code, o.stdout.as_str()),
        (0, expected),
        "{args:?}: {}",
        o.stderr
    );
    assert!(o.logged(), "{args:?}: no log on stderr");
}

#[test]
fn registered_function() {
    let Some(w) = setup("exec-baca") else { return };
    let sql = |q: &str| {
        let conf = karat_core::config::site_config(&w.sites(), Some(SITE)).unwrap();
        let db = conf.db_name().unwrap().to_owned();
        run_sql(&DbParams::for_site(&conf), Some(&db), q)
            .unwrap()
            .trim()
            .to_owned()
    };
    let n = sql("select count(*) from `tabKT Simple`;\n") + "\n";
    let count = "frappe.client.get_count";
    prints(&w, &[count, "--args", "['KT Simple']"], &n);
    prints(&w, &[count, "--kwargs", "{'doctype': 'KT Simple'}"], &n);
    prints(
        &w,
        &[
            "frappe.client.get_value",
            "--kwargs",
            "{'doctype': 'User', 'fieldname': 'email', 'filters': {'name': 'Administrator'}}",
        ],
        "{\"email\": \"admin@example.com\"}\n",
    );
    prints(&w, &["frappe.ping"], "pong\n");
    // A bare name in --args becomes one string.
    let todo = sql("select count(*) from tabToDo;\n") + "\n";
    prints(&w, &[count, "--args", "ToDo"], &todo);
    // A falsy result is not printed.
    let none = "{'doctype': 'KT Simple', 'filters': {'title': 'tidak ada'}}";
    prints(&w, &[count, "--kwargs", none], "");
}

#[test]
fn rejected() {
    let Some(w) = setup("exec-tolak") else { return };
    for (args, code, message) in [
        (
            &["frappe.db.get_value('User', 'Administrator')"][..],
            1,
            "Karat does not run Python expressions",
        ),
        (&["__import__('os').system('id')"], 1, "DEV-63"),
        // A Python function that exists in Frappe but is not registered in this binary.
        (
            &["frappe.utils.now"],
            1,
            "frappe.utils.now is not registered in this binary (DEV-63)",
        ),
        (&["frappe.tidak.ada"], 1, "is not registered"),
        (
            &["erpnext.setup.utils.get_exchange_rate"],
            1,
            "is not installed",
        ),
        (
            &["frappe.ping", "--args", "[__import__('os')]"],
            1,
            "--args: only Python literals are accepted",
        ),
        (
            &["frappe.client.get_count", "--args", "42"],
            1,
            "TypeError: --args must be an iterable, not int",
        ),
        (
            &["frappe.client.get_count", "--kwargs", "{'salah': 1}"],
            1,
            "got an unexpected keyword argument 'salah'",
        ),
    ] {
        let o = execute(&w, args);
        assert_eq!(
            (o.code, o.stdout.as_str()),
            (code, ""),
            "{args:?}: {}",
            o.stderr
        );
        assert!(o.stderr.contains(message), "{args:?}: {}", o.stderr);
    }
    let o = w.karat(&["--site", "tidak.ada", "execute", "frappe.ping"]);
    assert_eq!(o.code, 2, "{}", o.stderr);
}

/// The transaction is committed if the function succeeds and rolled back completely if it fails.
#[test]
fn commit_and_rollback() {
    let Some(w) = setup("exec-tulis") else { return };
    let conf = karat_core::config::site_config(&w.sites(), Some(SITE)).unwrap();
    let db = conf.db_name().unwrap().to_owned();
    let sql = |q: &str| {
        run_sql(&DbParams::for_site(&conf), Some(&db), q)
            .unwrap()
            .trim()
            .to_owned()
    };
    let title = format!("m6s08-execute-{}", std::process::id());
    let rows = || {
        sql(&format!(
            "select count(*) from `tabKT Simple` where title like '{title}%';\n"
        ))
    };
    let insert = |docs: &str| execute(&w, &["frappe.client.insert_many", "--args", docs]);

    // The second document fails validation after the first one is written.
    let o = insert(&format!(
        "[[{{'doctype': 'KT Simple', 'title': '{title}-a'}}, {{'doctype': 'KT Simple'}}]]"
    ));
    let failed = (o.code, rows());
    let o2 = insert(&format!(
        "[[{{'doctype': 'KT Simple', 'title': '{title}-b'}}]]"
    ));
    let succeeded = (o2.code, rows());
    sql(&format!(
        "delete from `tabKT Simple` where title like '{title}%';\n"
    ));
    assert_eq!(failed, (1, "0".to_owned()), "{}", o.stderr);
    assert!(o.stderr.contains("MandatoryError"), "{}", o.stderr);
    assert_eq!(succeeded, (0, "1".to_owned()), "{}", o2.stderr);
}
