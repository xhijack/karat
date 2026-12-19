//! Audit G12 (docs/m4/plan.md bagian 3.2 S16 "Audit G12" dan bagian 4.3 syarat 4b; gaps G12; ADR 0003 baris
//! S-HTTP-02): setiap method `/api/method/<m>` yang dipanggil Desk di oracle selama spec Playwright `@M4`
//! (`e2e/tests/data/oracle-methods.json`, rekaman `e2e/tests/helpers.ts:recordMethods` yang diringkas
//! `e2e/scripts/aggregate-methods.mjs`) wajib terdaftar di registri method Karat yang dibangun seperti `karat serve`
//! (`crates/karat-cli/src/lib.rs:registry`). Method yang tidak terdaftar jatuh ke jalur D-4 S-HTTP-02
//! (`karat_http::pipeline::get_attr` -> `unported`), sehingga Desk user biasa mendapat 501.
//!
//! Resolusi meniru `frappe/handler.py:handle` dan `execute_cmd`: `login` dikerjakan lapisan sesi (`LoginManager` di
//! `frappe/auth.py:HTTPRequest`, Karat `karat-auth`), method lain lewat `frappe.override_whitelisted_method` (hook
//! `override_whitelisted_methods`, `Registry::resolve_override`) lalu registri (`Registry::get`, termasuk alias
//! `globals()` `frappe/handler.py` seperti `upload_file`, `logout`).
//!
//! Pengecualian hanya lewat `e2e/tests/data/oracle-methods-anchored.tsv` (kolom: method, jenis, jangkar, FR,
//! catatan), tiga jenis:
//! - `spec`: method milik FR di atas M4. Jangkar `SPEC.md:<n>`; baris SPEC itu wajib memuat teks kolom FR dan penanda
//!   milestone M5/M6/M7 (`(M5)` atau sel tabel `| M5 |`). Diteruskan ke kolom "Dihapus di" S-HTTP-02 lewat handoff.
//! - `u4b`: usulan pengecualian biaya bernama. Jangkar = ID stub yang wajib ada di tabel "Pengecualian biaya bernama"
//!   `docs/adr/0003-stub-m1-melewati-m4.md`.
//! - `g12-port`: method FR-DESK-1..6 yang masih jatuh ke S-HTTP-02 dan menunggu agen G12-port (sesudah gelombang 4).
//!   Bukan pengecualian: dengan `KARAT_STUB_GATE` >= M4 (gladi G4, bawaan S18) uji gagal selama masih ada method
//!   `g12-port` yang belum terdaftar; di bawah M4 daftarnya hanya dicetak "menunggu G12-port". Baris `g12-port` yang
//!   method-nya sudah terdaftar tidak menggagalkan uji (dicetak sebagai sisa yang boleh dihapus G4), sehingga agen
//!   G12-port bisa menghijaukan uji tanpa menyunting berkas S16.
//!
//! Method yang tidak terdaftar dan tidak ada di TSV selalu gagal, apa pun gerbangnya. Baris TSV untuk method yang
//! tidak ada di rekaman juga gagal (TSV basi).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_http::Registry;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Crate fitur yang `register`-nya dipanggil `crates/karat-cli/src/lib.rs:registry`, urut. Disinkronkan dengan
/// source oleh [`registri_sama_dengan_karat_serve`].
const REGISTER: [&str; 7] = [
    "karat_sdk",
    "karat_auth",
    "karat_meta",
    "karat_desk",
    "karat_realtime",
    "admin",
    "karat_jobs::manifest",
];

/// Registri method seperti `karat serve` (`crates/karat-cli/src/lib.rs:registry`, sebelum M5 S5 privat di biner).
fn registry() -> Registry {
    let mut reg = Registry::new();
    let _ = karat_doc::controller::install(karat_doc::controller::ControllerRegistry::builtin());
    karat_sdk::register(&mut reg);
    karat_auth::register(&mut reg);
    karat_meta::register(&mut reg);
    // M5 S10/S20: job `delete_dynamic_links` dan method Submission Queue didaftarkan karat-doc di luar `register`.
    karat_doc::delete::register_jobs(&mut reg);
    karat_doc::submission_queue::register_http(&mut reg);
    karat_desk::register(&mut reg);
    karat_realtime::register(&mut reg);
    // M5 S22: method page backups dan job `backup_files_and_notify_user` (sebelum `register_unported`, seperti lib.rs).
    karat_cli::admin::register(&mut reg);
    // M5 S20: job NoOp terjaga `scheduler_events` (S-JOB-02) lalu handler D-4 Unported (S-JOB-01), seperti lib.rs.
    karat_jobs::manifest::register(&mut reg);
    karat_jobs::manifest::register_unported(&mut reg);
    reg
}

/// Nomor milestone dari `KARAT_STUB_GATE` (`M4` -> 4); kosong = tanpa gerbang (0).
fn gate() -> u32 {
    let v = std::env::var("KARAT_STUB_GATE").unwrap_or_default();
    if v.is_empty() {
        return 0;
    }
    v.strip_prefix('M')
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("KARAT_STUB_GATE harus berbentuk M<n>, bukan `{v}`"))
}

/// Satu method rekaman oracle.
#[derive(Debug)]
struct Recorded {
    method: String,
    users: Vec<String>,
    specs: Vec<String>,
}

/// `e2e/tests/data/oracle-methods.json`.
fn recorded() -> Vec<Recorded> {
    let path = root().join("e2e/tests/data/oracle-methods.json");
    let text = std::fs::read_to_string(&path).unwrap();
    let doc = karat_core::json::orjson_loads(&text).unwrap();
    let methods = doc
        .get("methods")
        .and_then(|m| m.as_array())
        .expect("kunci methods");
    let count = doc
        .get("count")
        .and_then(|c| c.as_u64())
        .expect("kunci count");
    assert_eq!(
        count as usize,
        methods.len(),
        "count {} tidak sama dengan isi methods",
        path.display()
    );
    methods
        .iter()
        .map(|m| {
            // Tipe nilai JSON tidak dinamai: karat-cli tidak bergantung langsung pada serde_json.
            let strings = |key: &str| -> Vec<String> {
                m.get(key)
                    .and_then(|a| a.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|s| s.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default()
            };
            Recorded {
                method: m
                    .get("method")
                    .and_then(|s| s.as_str())
                    .expect("method")
                    .to_owned(),
                users: strings("users"),
                specs: strings("specs"),
            }
        })
        .collect()
}

/// Jenis baris `oracle-methods-anchored.tsv`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Jenis {
    Spec,
    U4b,
    G12Port,
}

#[derive(Debug)]
struct Anchored {
    method: String,
    jenis: Jenis,
    jangkar: String,
    fr: String,
}

/// Urai TSV pengecualian: baris kosong dan berawalan `#` diabaikan; baris kepala `method\tjenis\t...` dilewati.
fn parse_anchored(text: &str) -> Result<Vec<Anchored>, String> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let cells: Vec<&str> = line.split('\t').collect();
        if cells.first() == Some(&"method") {
            continue;
        }
        if cells.len() != 5 || cells.iter().take(4).any(|c| c.trim().is_empty()) {
            return Err(format!(
                "baris {}: harus 5 kolom TAB (method, jenis, jangkar, FR, catatan): {line:?}",
                i + 1
            ));
        }
        let jenis = match cells[1] {
            "spec" => Jenis::Spec,
            "u4b" => Jenis::U4b,
            "g12-port" => Jenis::G12Port,
            other => {
                return Err(format!(
                    "baris {}: jenis {other:?} bukan spec|u4b|g12-port",
                    i + 1
                ));
            }
        };
        if !seen.insert(cells[0].to_owned()) {
            return Err(format!("baris {}: method {} ganda", i + 1, cells[0]));
        }
        out.push(Anchored {
            method: cells[0].to_owned(),
            jenis,
            jangkar: cells[2].to_owned(),
            fr: cells[3].to_owned(),
        });
    }
    Ok(out)
}

/// Jangkar `spec`: `SPEC.md:<n>` yang barisnya memuat teks FR dan penanda milestone M5-M7.
fn check_spec_anchor(a: &Anchored, spec_lines: &[&str]) -> Result<(), String> {
    let n: usize = a
        .jangkar
        .strip_prefix("SPEC.md:")
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| format!("{}: jangkar {:?} bukan SPEC.md:<n>", a.method, a.jangkar))?;
    let line = spec_lines
        .get(n.wrapping_sub(1))
        .ok_or_else(|| format!("{}: SPEC.md:{n} tidak ada", a.method))?;
    if !line.contains(&a.fr) {
        return Err(format!(
            "{}: SPEC.md:{n} tidak memuat {:?}: {line:?}",
            a.method, a.fr
        ));
    }
    let above_m4 = ["M5", "M6", "M7"]
        .iter()
        .any(|m| line.contains(&format!("({m}")) || line.contains(&format!("| {m} |")));
    if !above_m4 {
        return Err(format!(
            "{}: SPEC.md:{n} bukan FR M5-M7: {line:?}",
            a.method
        ));
    }
    Ok(())
}

/// Jangkar `u4b`: ID stub di tabel "Pengecualian biaya bernama" ADR 0003.
fn check_u4b_anchor(a: &Anchored, adr: &str) -> Result<(), String> {
    let section = adr
        .split("## Pengecualian biaya bernama")
        .nth(1)
        .and_then(|s| s.split("\n## ").next())
        .ok_or("ADR 0003 tanpa bagian \"Pengecualian biaya bernama\"")?;
    let row = format!("| {} |", a.jangkar);
    if section.lines().any(|l| l.starts_with(&row)) {
        Ok(())
    } else {
        Err(format!(
            "{}: {} tidak ada di tabel pengecualian biaya bernama ADR 0003",
            a.method, a.jangkar
        ))
    }
}

/// Method terdaftar menurut jalur `frappe/handler.py:handle` -> `execute_cmd` (lihat dokumentasi modul).
fn registered(reg: &Registry, method: &str) -> bool {
    if method == "login" {
        // `handler.py:handle`: `if cmd == "login": return` (login dikerjakan LoginManager lapisan sesi).
        return reg.session().is_some();
    }
    reg.get(reg.resolve_override(method)).is_some()
}

/// Hasil audit: pelanggaran (selalu gagal), daftar tunggu G12-port yang belum terdaftar, dan catatan.
#[derive(Debug, Default)]
struct Audit {
    violations: Vec<String>,
    waiting: Vec<String>,
    notes: Vec<String>,
}

fn audit(reg: &Registry, rec: &[Recorded], anchored: &[Anchored], spec: &str, adr: &str) -> Audit {
    let spec_lines: Vec<&str> = spec.lines().collect();
    let by_method: BTreeMap<&str, &Anchored> =
        anchored.iter().map(|a| (a.method.as_str(), a)).collect();
    let recorded: BTreeSet<&str> = rec.iter().map(|r| r.method.as_str()).collect();
    let mut out = Audit::default();
    for a in anchored {
        if !recorded.contains(a.method.as_str()) {
            out.violations.push(format!(
                "{}: baris TSV tanpa rekaman di oracle-methods.json (basi)",
                a.method
            ));
        }
        let checked = match a.jenis {
            Jenis::Spec => check_spec_anchor(a, &spec_lines),
            Jenis::U4b => check_u4b_anchor(a, adr),
            Jenis::G12Port => {
                // Hanya FR acceptance M4 (FR-DESK-1..6, `SPEC.md:349-354`); FR-DESK-7..13 milik M5/M6.
                let n =
                    a.fr.strip_prefix("FR-DESK-")
                        .and_then(|n| n.parse::<u32>().ok());
                if n.is_some_and(|n| (1..=6).contains(&n)) {
                    Ok(())
                } else {
                    Err(format!(
                        "{}: g12-port hanya untuk FR-DESK-1..6, bukan {:?}",
                        a.method, a.fr
                    ))
                }
            }
        };
        if let Err(e) = checked {
            out.violations.push(e);
        }
    }
    for r in rec {
        let ok = registered(reg, &r.method);
        let who = format!("users {:?}, spec {:?}", r.users, r.specs);
        match (ok, by_method.get(r.method.as_str())) {
            (true, None) => {}
            (true, Some(a)) if a.jenis == Jenis::G12Port => out.notes.push(format!(
                "{}: sudah terdaftar; baris g12-port boleh dihapus G4",
                r.method
            )),
            (true, Some(a)) => out.violations.push(format!(
                "{}: terdaftar di registri Karat tetapi masih dikecualikan ({:?} {}); hapus barisnya",
                r.method, a.jenis, a.jangkar
            )),
            (false, None) => out.violations.push(format!(
                "{}: tidak terdaftar di registri Karat (jatuh ke S-HTTP-02) dan tidak dikecualikan; {who}",
                r.method
            )),
            (false, Some(a)) if a.jenis == Jenis::G12Port => {
                out.waiting.push(format!("{} ({}; {who})", r.method, a.fr))
            }
            (false, Some(a)) => out.notes.push(format!("{}: dikecualikan {:?} {}", r.method, a.jenis, a.jangkar)),
        }
    }
    out
}

/// Kenyataan: method rekaman oracle terdaftar atau dikecualikan sah; daftar tunggu G12-port tegas sejak gerbang M4.
#[test]
fn method_oracle_terdaftar_di_registri_karat() {
    let reg = registry();
    let rec = recorded();
    assert!(!rec.is_empty(), "oracle-methods.json kosong");
    let tsv =
        std::fs::read_to_string(root().join("e2e/tests/data/oracle-methods-anchored.tsv")).unwrap();
    let anchored = parse_anchored(&tsv).unwrap();
    let spec = std::fs::read_to_string(root().join("SPEC.md")).unwrap();
    let adr = std::fs::read_to_string(root().join("docs/adr/0003-stub-m1-melewati-m4.md")).unwrap();
    let a = audit(&reg, &rec, &anchored, &spec, &adr);
    for n in &a.notes {
        eprintln!("oracle_methods: {n}");
    }
    if !a.waiting.is_empty() {
        eprintln!(
            "oracle_methods: menunggu G12-port ({} method): {}",
            a.waiting.len(),
            a.waiting.join("; ")
        );
    }
    assert!(
        a.violations.is_empty(),
        "audit G12 gagal:\n{}",
        a.violations.join("\n")
    );
    let g = gate();
    assert!(
        g < 4 || a.waiting.is_empty(),
        "KARAT_STUB_GATE=M{g}: {} method FR-DESK-1..6 masih jatuh ke S-HTTP-02 (menunggu G12-port): {}",
        a.waiting.len(),
        a.waiting.join("; ")
    );
}

/// Daftar `register` di `crates/karat-cli/src/lib.rs:registry` sama dengan [`REGISTER`] dan fungsi itu tidak
/// mendaftarkan method langsung, supaya [`registry`] uji ini tetap setara dengan `karat serve`.
#[test]
fn registri_sama_dengan_karat_serve() {
    let main = std::fs::read_to_string(root().join("crates/karat-cli/src/lib.rs")).unwrap();
    let start = main
        .find("fn registry() -> Registry {")
        .expect("fn registry di lib.rs");
    let body = &main[start..];
    let body = &body[..body.find("\n}\n").expect("akhir fn registry")];
    let calls: Vec<&str> = body
        .lines()
        .filter_map(|l| l.trim().strip_suffix("::register(&mut reg);"))
        .collect();
    assert_eq!(
        calls, REGISTER,
        "urutan register di lib.rs:registry berubah; perbarui uji ini"
    );
    for bad in [".method(", ".alias(", "override_whitelisted_method("] {
        assert!(
            !body.contains(bad),
            "lib.rs:registry memanggil {bad} langsung; tiru di registry() uji ini"
        );
    }
}

fn reg_with(methods: &[&str]) -> Registry {
    let reg = registry();
    for m in methods {
        assert!(reg.get(m).is_none(), "{m} sudah ada");
    }
    reg
}

fn rec(methods: &[&str]) -> Vec<Recorded> {
    methods
        .iter()
        .map(|m| Recorded {
            method: (*m).to_owned(),
            users: vec!["user_limited@example.com".into()],
            specs: vec![],
        })
        .collect()
}

const SPEC_UJI: &str =
    "a\n- **FR-X-1** sesuatu (M6)\n- **FR-DESK-4** list (M4)\n| M5 | User | **FR-Y-2** |\n";
const ADR_UJI: &str = "# x\n## Pengecualian biaya bernama\n\n| ID | Isi |\n| --- | --- |\n| S-DESK-03 | Excel |\n\n## Akibat\n| S-ZZZ-01 | bukan tabel ini |\n";

/// Registri dan pengecualian palsu: setiap jalur audit lulus/gagal sesuai aturan modul.
#[test]
fn audit_registri_palsu() {
    let reg = reg_with(&[
        "karat.uji.tidak_ada",
        "karat.uji.spec",
        "karat.uji.u4b",
        "karat.uji.tunggu",
    ]);
    // Method terdaftar (frappe.ping bawaan karat-http, alias `upload_file`, login lewat lapisan sesi) lolos tanpa TSV.
    let a = audit(
        &reg,
        &rec(&["frappe.ping", "upload_file", "login"]),
        &[],
        SPEC_UJI,
        ADR_UJI,
    );
    assert!(a.violations.is_empty() && a.waiting.is_empty(), "{a:?}");

    // Tidak terdaftar tanpa TSV: gagal.
    let a = audit(&reg, &rec(&["karat.uji.tidak_ada"]), &[], SPEC_UJI, ADR_UJI);
    assert_eq!(a.violations.len(), 1, "{a:?}");
    assert!(a.violations[0].contains("S-HTTP-02"));

    let tsv = "method\tjenis\tjangkar\tFR\tcatatan\n\
        karat.uji.spec\tspec\tSPEC.md:2\t**FR-X-1**\tc\n\
        karat.uji.u4b\tu4b\tS-DESK-03\t-\tc\n\
        karat.uji.tunggu\tg12-port\tFR-DESK-4\tFR-DESK-4\tc\n";
    let anchored = parse_anchored(tsv).unwrap();
    let r = rec(&["karat.uji.spec", "karat.uji.u4b", "karat.uji.tunggu"]);
    let a = audit(&reg, &r, &anchored, SPEC_UJI, ADR_UJI);
    assert!(a.violations.is_empty(), "{a:?}");
    assert_eq!(a.waiting.len(), 1, "{a:?}");
    assert!(a.waiting[0].starts_with("karat.uji.tunggu"));

    // Jangkar SPEC baris M4, FR yang tidak ada di baris, ID U4b di luar tabel, g12-port bukan FR-DESK: gagal.
    for (bad, frag) in [
        (
            "karat.uji.spec\tspec\tSPEC.md:3\t**FR-DESK-4**\tc\n",
            "bukan FR M5-M7",
        ),
        (
            "karat.uji.spec\tspec\tSPEC.md:2\t**FR-Z-9**\tc\n",
            "tidak memuat",
        ),
        (
            "karat.uji.spec\tspec\tSPEC.md:99\t**FR-X-1**\tc\n",
            "tidak ada",
        ),
        (
            "karat.uji.spec\tu4b\tS-ZZZ-01\t-\tc\n",
            "tidak ada di tabel",
        ),
        (
            "karat.uji.spec\tg12-port\tx\tFR-API-6\tc\n",
            "hanya untuk FR-DESK",
        ),
        (
            "karat.uji.spec\tg12-port\tx\tFR-DESK-7\tc\n",
            "hanya untuk FR-DESK",
        ),
    ] {
        let anchored = parse_anchored(bad).unwrap();
        let a = audit(
            &reg,
            &rec(&["karat.uji.spec"]),
            &anchored,
            SPEC_UJI,
            ADR_UJI,
        );
        assert!(
            a.violations.iter().any(|v| v.contains(frag)),
            "{bad:?} -> {a:?}"
        );
    }
    // Sel tabel controller (`| M5 |`) sah sebagai penanda milestone.
    let anchored = parse_anchored("karat.uji.spec\tspec\tSPEC.md:4\t**FR-Y-2**\tc\n").unwrap();
    assert!(
        audit(
            &reg,
            &rec(&["karat.uji.spec"]),
            &anchored,
            SPEC_UJI,
            ADR_UJI
        )
        .violations
        .is_empty()
    );

    // Baris TSV basi (tanpa rekaman) dan method terdaftar yang masih dikecualikan: gagal. g12-port yang sudah
    // terdaftar hanya catatan (agen G12-port tidak perlu menyunting TSV).
    let a = audit(
        &reg,
        &rec(&["frappe.ping"]),
        &parse_anchored("frappe.ping\tu4b\tS-DESK-03\t-\tc\n").unwrap(),
        SPEC_UJI,
        ADR_UJI,
    );
    assert!(
        a.violations
            .iter()
            .any(|v| v.contains("masih dikecualikan")),
        "{a:?}"
    );
    let a = audit(
        &reg,
        &rec(&["frappe.ping"]),
        &parse_anchored("frappe.ping\tg12-port\tx\tFR-DESK-1\tc\n").unwrap(),
        SPEC_UJI,
        ADR_UJI,
    );
    assert!(
        a.violations.is_empty() && a.waiting.is_empty() && a.notes.len() == 1,
        "{a:?}"
    );
    let a = audit(
        &reg,
        &[],
        &parse_anchored("karat.uji.spec\tspec\tSPEC.md:2\t**FR-X-1**\tc\n").unwrap(),
        SPEC_UJI,
        ADR_UJI,
    );
    assert!(a.violations.iter().any(|v| v.contains("basi")), "{a:?}");

    // Format TSV: kolom kurang, jenis tak dikenal, method ganda.
    assert!(parse_anchored("a\tspec\tx\n").is_err());
    assert!(parse_anchored("a\tlain\tx\ty\tz\n").is_err());
    assert!(parse_anchored("a\tu4b\tx\ty\tz\na\tu4b\tx\ty\tz\n").is_err());
}

/// Override `override_whitelisted_methods` ikut diselesaikan sebelum registri (`handler.py:execute_cmd`).
#[test]
fn override_diselesaikan_sebelum_registri() {
    let mut reg = registry();
    reg.override_whitelisted_method("karat.uji.lama", "frappe.ping");
    assert!(registered(&reg, "karat.uji.lama"));
    assert!(!registered(&reg, "karat.uji.lain"));
}
