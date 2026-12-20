//! G4C-2 (K-M5-76 a, lajur G4-fix-j): `karat set-config -p` fail-closed lewat biner `karat`, tanpa DB.
//!
//! Upstream `frappe/commands/utils.py:set_config` -> `ast.literal_eval(value)` -> `frappe/installer.py:
//! _update_config_file` (`json.dumps(indent=1, sort_keys=True)`) menulis int Python utuh (berapa pun digitnya sampai
//! batas 4.300) dan `Infinity` untuk `1e999`. Nilai `serde_json` Karat tidak bisa membawa int di luar i64/u64 atau
//! float tak hingga, jadi literal itu ditolak: exit 1, `NotImplementedError` dengan pesan DEV-57, berkas config site
//! dan `common_site_config.json` tidak berubah. Sebelum G4-fix-j `18446744073709551616` ditulis diam-diam sebagai
//! `1.8446744073709552e+19`, 400 digit gagal dengan pesan parser JSON (exit 2), heksadesimal 2^128 memberi
//! `ValueError: malformed node or string`, dan `1e999` `ValueError` (bukti review G4 butir C3). VW-5 (K-M5-87): dict
//! berkunci non-str di kedalaman mana pun, surrogate tunggal, dan escape `\N{..}` juga ditolak (sebelumnya kunci non-str
//! ditulis berurut sisip sebagai teks, campuran yang di upstream TypeError ikut ditulis exit 0, dan surrogate ValueError).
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

/// Direktori kerja sementara di bawah `target/` (bukan disk root), dihapus saat drop.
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
        ("18446744073709551616", "int di luar rentang i64/u64"),
        ("-9223372036854775809", "int di luar rentang i64/u64"),
        ("-18446744073709551615", "int di luar rentang i64/u64"),
        ("0x10000000000000000", "int di luar rentang i64/u64"),
        (&big_hex, "int di luar rentang i64/u64"),
        (&ones400, "int di luar rentang i64/u64"),
        (
            "{'a': [1, 123456789012345678901234567890]}",
            "int di luar rentang i64/u64",
        ),
        ("1e999", "float tak hingga"),
        ("[-1e999]", "float tak hingga"),
        // VW-5 (K-M5-87): upstream mengurutkan kunci menurut nilai Python asli (`{"9": "b", "10": "a"}`) atau
        // TypeError dari `sort_keys` (exit 1) untuk campuran; Karat fail-closed di kedalaman mana pun.
        ("{10: 'a', 9: 'b'}", "dict berkunci non-str"),
        ("{1: 2, 'a': 3}", "dict berkunci non-str"),
        ("{True: 1, None: 2}", "dict berkunci non-str"),
        ("{'a': {'b': [{2.5: 1}]}}", "dict berkunci non-str"),
        // Upstream menulis `"\ud800"`.
        (r"'\ud800'", "surrogate tunggal"),
        (r"'\N{EM DASH}'", "escape \\N{nama}"),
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

    // Batas yang masih bisa ditulis tanpa berubah: int utuh, bukan float.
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
