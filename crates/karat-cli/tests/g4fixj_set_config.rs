//! G4C-2 (K-M5-76 a, lane G4-fix-j): `karat set-config -p` is fail-closed, through the `karat` binary, without a DB.
//!
//! Upstream `frappe/commands/utils.py:set_config` -> `ast.literal_eval(value)` ->
//! `frappe/installer.py: _update_config_file` (`json.dumps(indent=1, sort_keys=True)`) writes a Python int in full (any
//! number of digits up to the limit of 4,300) and `Infinity` for `1e999`. Karat's `serde_json` values cannot carry an
//! int outside i64/u64 or an infinite float, so such a literal is rejected: exit 1, `NotImplementedError` with the
//! message of DEV-57, the site config file and `common_site_config.json` are unchanged. Before G4-fix-j
//! `18446744073709551616` was silently written as `1.8446744073709552e+19`, 400 digits failed with a JSON parser
//! message (exit 2), hexadecimal 2^128 gave `ValueError: malformed node or string`, and `1e999` a `ValueError`
//! (evidence of review G4 item C3). VW-5 (K-M5-87): a dict with non-str keys at any depth, a lone surrogate, and the
//! escape `\N{..}` are rejected too (before, non-str keys were written in insertion order as text, a mixture that is a
//! TypeError upstream was written too with exit 0, and a surrogate gave a ValueError).
//!
//! ```sh
//! cargo test -p karat-cli --test g4fixj_set_config
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A temporary working directory below `target/` (not the root disk), deleted on drop.
struct Work(PathBuf);

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Out {
    code: i32,
    stderr: String,
}

fn karat(sites: &Path, site: Option<&str>, args: &[&str]) -> Out {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_karat"));
    cmd.arg("--sites").arg(sites);
    if let Some(s) = site {
        cmd.arg("--site").arg(s);
    }
    let out = cmd
        .args(args)
        .env("RUST_LOG", "warn")
        .env_remove("FRAPPE_SITE")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    Out {
        code: out.status.code().unwrap_or(-1),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

#[test]
fn set_config_parse_fail_closed() {
    let w = Work(
        workspace()
            .join("target")
            .join(format!("g4fixj-set-config-{}", std::process::id())),
    );
    let _ = std::fs::remove_dir_all(&w.0);
    let sites = w.0.join("sites");
    let site = "g4fixj.localhost";
    std::fs::create_dir_all(sites.join(site)).unwrap();
    let conf = sites.join(site).join("site_config.json");
    let common = sites.join("common_site_config.json");
    let conf_text = "{\n \"db_name\": \"_x\",\n \"db_password\": \"p\"\n}";
    std::fs::write(&conf, conf_text).unwrap();
    std::fs::write(&common, "{}").unwrap();

    let big_hex = format!("0x1{}", "0".repeat(32));
    let ones400 = "1".repeat(400);
    let rejected: Vec<(&str, &str)> = vec![
        ("18446744073709551616", "int out of range for i64/u64"),
        ("-9223372036854775809", "int out of range for i64/u64"),
        ("-18446744073709551615", "int out of range for i64/u64"),
        ("0x10000000000000000", "int out of range for i64/u64"),
        (&big_hex, "int out of range for i64/u64"),
        (&ones400, "int out of range for i64/u64"),
        (
            "{'a': [1, 123456789012345678901234567890]}",
            "int out of range for i64/u64",
        ),
        ("1e999", "infinite float"),
        ("[-1e999]", "infinite float"),
        // VW-5 (K-M5-87): upstream sorts keys by their original Python values (`{"9": "b", "10": "a"}`) or gives a
        // TypeError from `sort_keys` (exit 1) for a mixture; Karat is fail-closed at any depth.
        ("{10: 'a', 9: 'b'}", "dict with non-str keys"),
        ("{1: 2, 'a': 3}", "dict with non-str keys"),
        ("{True: 1, None: 2}", "dict with non-str keys"),
        ("{'a': {'b': [{2.5: 1}]}}", "dict with non-str keys"),
        // Upstream writes `"\ud800"`.
        (r"'\ud800'", "lone surrogate"),
        (r"'\N{EM DASH}'", "escape \\N{name}"),
    ];
    for (value, msg) in &rejected {
        for global in [false, true] {
            let mut args = vec!["set-config", "-p"];
            if global {
                args.push("-g");
            }
            args.extend(["--", "g4fixj_k", value]);
            let o = karat(&sites, (!global).then_some(site), &args);
            let short: String = value.chars().take(40).collect();
            assert_eq!(o.code, 1, "{short} global={global}: {}", o.stderr);
            assert!(
                o.stderr.contains("NotImplementedError: set-config -p: ")
                    && o.stderr.contains(msg)
                    && o.stderr.contains("DEV-57"),
                "{short} global={global}: {}",
                o.stderr
            );
        }
    }
    assert_eq!(std::fs::read_to_string(&conf).unwrap(), conf_text);
    assert_eq!(std::fs::read_to_string(&common).unwrap(), "{}");

    // The limits that can still be written unchanged: a full int, not a float.
    for (key, value) in [
        ("g4fixj_u64", "18446744073709551615"),
        ("g4fixj_i64", "-9223372036854775808"),
        ("g4fixj_neg", "--9223372036854775809"),
        ("g4fixj_hex", "0xffffffffffffffff"),
    ] {
        let o = karat(&sites, Some(site), &["set-config", "-p", "--", key, value]);
        assert_eq!(o.code, 0, "{key}: {}", o.stderr);
    }
    assert_eq!(
        std::fs::read_to_string(&conf).unwrap(),
        "{\n \"db_name\": \"_x\",\n \"db_password\": \"p\",\n \"g4fixj_hex\": 18446744073709551615,\n \
         \"g4fixj_i64\": -9223372036854775808,\n \"g4fixj_neg\": 9223372036854775809,\n \
         \"g4fixj_u64\": 18446744073709551615\n}"
    );
}
