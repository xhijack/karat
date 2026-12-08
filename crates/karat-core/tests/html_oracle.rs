//! Corpus golden `karat_core::html` dan `karat_core::pyrepr` terhadap interpreter oracle (M3-D8, M3-D9).
//!
//! Fixture `tests/data/html.oracle.json` dibangkitkan `tests/gen_html_oracle.py` (mode `corpus`, di container
//! backend oracle, hanya baca). Sumber Rust yang dibangkitkan dari fixture yang sama (`src/html/allowlist.rs`,
//! `src/html/entities.tsv`, tabel `NOT_PRINTABLE` di `src/pyrepr.rs`) dibandingkan di sini, jadi pembangkitan ulang
//! yang lupa dijalankan langsung ketahuan.
//!
//! Oracle memakai nh3 0.3.7 (ammonia 4.1.4); Karat ammonia 4.1.9 (DEV-27, ADR 0005 diterima, opsi B). Kasus yang
//! keluarannya berbeda karena fitur 4.1.5 dan perbaikan advisory 4.1.7-4.1.9 terdaftar di [`DEV27`] beserta keluaran
//! Karat yang diharapkan, dan diuji tetap berbeda dari oracle serta sama dengan nilai itu (supaya daftar itu tidak
//! basi). Versi nh3 fixture dipatok ([`NH3_ORACLE`]): pergantian nh3 oracle memicu syarat keluar ADR 0005.
//! Batas kedalaman `json.loads` (DEV-28) diuji di `src/html/json_py.rs`; corpus hanya memuat kedalaman jauh dari
//! batas, dan pesan `Stack overflow (used N kB)` dibandingkan tanpa angka kB.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::html::{self, DisallowedTags, SanitizeOpts};
use karat_core::pyrepr::{self, PyArg};
use serde_json::Value as Json;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

/// Versi nh3 interpreter oracle yang menjadi dasar corpus dan [`DEV27`] (ADR 0005).
const NH3_ORACLE: &str = "0.3.7";

/// `versions.nh3` fixture harus [`NH3_ORACLE`]. Bila berubah, corpus dan DEV-27 tidak lagi mewakili oracle.
fn check_nh3_version(fx: &Json) -> Result<(), String> {
    let got = &fx["versions"]["nh3"];
    if got == NH3_ORACLE {
        return Ok(());
    }
    Err(format!(
        "nh3 oracle berubah ({got}, sebelumnya {NH3_ORACLE}): ikuti syarat keluar ADR 0005 \
         (docs/adr/0005-ammonia-advisory.md): ammonia =4.2.5 + html5ever 0.40.1 + cssparser 0.38.0, url tetap \
         >= 2.5.9, bangkitkan ulang corpus (tests/gen_html_oracle.py), persempit DEV-27 ke kelas url"
    ))
}

fn fixture() -> Json {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/html.oracle.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Masukan corpus: string, atau `["rep", potongan, n, akhiran]`.
fn build(spec: &Json) -> String {
    match spec {
        Json::String(s) => s.clone(),
        Json::Array(a) => {
            assert_eq!(a[0], "rep");
            let unit = a[1].as_str().unwrap();
            let n = usize::try_from(a[2].as_u64().unwrap()).unwrap();
            format!("{}{}", unit.repeat(n), a[3].as_str().unwrap())
        }
        other => panic!("masukan tidak dikenal: {other}"),
    }
}

fn label(spec: &Json) -> String {
    let s = spec.to_string();
    if s.chars().count() > 120 {
        format!("{}…", s.chars().take(120).collect::<String>())
    } else {
        s
    }
}

/// Bandingkan keluaran Karat dengan nilai corpus (string, `{"sha256", "len"}`, atau `{"error": "RecursionError"}`).
fn same(got: &Result<String, html::JsonRecursionError>, want: &Json) -> bool {
    match (got, want) {
        (Ok(g), Json::String(w)) => g == w,
        (Ok(g), Json::Object(o)) if o.contains_key("sha256") => {
            let hex: String = Sha256::digest(g.as_bytes())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            o["sha256"] == hex.as_str()
                && o["len"].as_u64() == u64::try_from(g.chars().count()).ok()
        }
        (Err(e), Json::Object(o)) if o.get("error") == Some(&Json::from("RecursionError")) => {
            // DEV-28: angka kB bergantung pada stack pemanggil CPython (8152/8156/8160).
            let msg = o["message"].as_str().unwrap();
            let shape = |s: &str| {
                let (head, rest) = s.split_once("(used ").unwrap_or((s, ""));
                let tail = rest.split_once(" kB)").map(|x| x.1).unwrap_or(rest);
                format!("{head}|{tail}")
            };
            shape(&e.to_string()) == shape(msg)
        }
        _ => false,
    }
}

/// DEV-27: (masukan, fungsi, keluaran Karat yang diharapkan) untuk kasus yang keluaran ammonia 4.1.9 sengaja berbeda
/// dari nh3 0.3.7 (ammonia 4.1.4). Nilai ketiga adalah keluaran Karat sekarang (ammonia 4.1.9 + url 2.5.9; identik
/// dengan ammonia 4.2.5 dari nh3 0.3.8 pada corpus, ADR 0005), jadi selisih yang tercatat tidak bisa diam-diam berubah
/// bentuk. Asal selisih:
///
/// - `url()` CSS: ammonia 4.1.4 sama sekali tidak memproses `url()` (`ammonia-4.1.4/src/style.rs` tanpa `url::Url`).
///   Penulisan ulang URL di `url()` (selalu dikutip, skema disaring) adalah fitur 4.1.5, lalu diperbaiki 4.1.7
///   (RUSTSEC-2021-0157, kutip `url()` tidak di-escape) dan 4.1.8 (RUSTSEC-2026-0373, `URL(` dicocokkan tanpa peka
///   huruf).
/// - `animateMotion`/`animateTransform`/`animateColor` diperlakukan seperti `animate`/`set` (4.1.7,
///   RUSTSEC-2021-0158).
const DEV27: &[(&str, &str, &str)] = &[
    (
        r#"<p style="color: red; position: fixed; background-image: url(javascript:1)">x</p>"#,
        "sanitize_html",
        r#"<p style="color:red;position:fixed">x</p>"#,
    ),
    (
        r#"<p style="color: red; position: fixed; background-image: url(javascript:1)">x</p>"#,
        "comment",
        r#"<p style="color:red;position:fixed">x</p>"#,
    ),
    (
        r#"<p style="background-image: url(https://e.com/a.png)">x</p>"#,
        "sanitize_html",
        r#"<p style="background-image:url(&quot;https://e.com/a.png&quot;)">x</p>"#,
    ),
    (
        r#"<p style="background-image: url(https://e.com/a.png)">x</p>"#,
        "comment",
        r#"<p style="background-image:url(&quot;https://e.com/a.png&quot;)">x</p>"#,
    ),
    (
        r#"<p style="background-image: url('javascript:alert(1)')">x</p>"#,
        "sanitize_html",
        r#"<p style="">x</p>"#,
    ),
    (
        r#"<p style="background-image: url('javascript:alert(1)')">x</p>"#,
        "comment",
        r#"<p style="">x</p>"#,
    ),
    (
        r#"<p style="background-image: url(cid:part1)">x</p>"#,
        "sanitize_html",
        r#"<p style="background-image:url(&quot;cid:part1&quot;)">x</p>"#,
    ),
    (
        r#"<p style="background-image: url(cid:part1)">x</p>"#,
        "comment",
        r#"<p style="background-image:url(&quot;cid:part1&quot;)">x</p>"#,
    ),
    (
        r#"<p style="background-image: url(/files/a.png)">x</p>"#,
        "sanitize_html",
        r#"<p style="background-image:url(&quot;/files/a.png&quot;)">x</p>"#,
    ),
    (
        r#"<p style="background-image: url(/files/a.png)">x</p>"#,
        "comment",
        r#"<p style="background-image:url(&quot;/files/a.png&quot;)">x</p>"#,
    ),
    (
        r#"<p style='background:URL("https://evil.com/ping");'>x</p>"#,
        "sanitize_html",
        r#"<p style="background:url(&quot;https://evil.com/ping&quot;)">x</p>"#,
    ),
    (
        r#"<p style='background:URL("https://evil.com/ping");'>x</p>"#,
        "comment",
        r#"<p style="background:url(&quot;https://evil.com/ping&quot;)">x</p>"#,
    ),
    (
        r#"<p style='background:Url("javascript:x");'>x</p>"#,
        "sanitize_html",
        r#"<p style="">x</p>"#,
    ),
    (
        r#"<p style='background:Url("javascript:x");'>x</p>"#,
        "comment",
        r#"<p style="">x</p>"#,
    ),
    (
        r#"<svg xmlns="http://www.w3.org/2000/svg"><a><animateMotion attributeName="href" to="javascript:alert('X')"></animateMotion><text y="30">Click</text></a></svg>"#,
        "sanitize_html",
        r#"<svg xmlns="http://www.w3.org/2000/svg"><a rel="noopener noreferrer"><text>Click</text></a></svg>"#,
    ),
    (
        r#"<svg xmlns="http://www.w3.org/2000/svg"><a><animateMotion attributeName="href" to="javascript:alert('X')"></animateMotion><text y="30">Click</text></a></svg>"#,
        "comment",
        r#"<svg xmlns="http://www.w3.org/2000/svg"><a rel="noopener noreferrer"><text>Click</text></a></svg>"#,
    ),
    (
        r#"<svg xmlns="http://www.w3.org/2000/svg"><a><animateMotion attributeName="href" to="javascript:alert('X')"></animateMotion><text y="30">Click</text></a></svg>"#,
        "sanitize_svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg"><a rel="noopener noreferrer"><text y="30">Click</text></a></svg>"#,
    ),
    (
        r#"<svg><animateTransform attributeName="transform" type="rotate" from="0" to="360" dur="1s"/></svg>"#,
        "sanitize_html",
        r#"<svg></svg>"#,
    ),
    (
        r#"<svg><animateTransform attributeName="transform" type="rotate" from="0" to="360" dur="1s"/></svg>"#,
        "comment",
        r#"<svg></svg>"#,
    ),
    (
        r#"<svg><animateColor attributeName="fill" from="red" to="blue"/></svg>"#,
        "sanitize_svg",
        r#"<svg><animateColor attributeName="fill" from="red" to="blue"></animateColor></svg>"#,
    ),
];

#[test]
fn versi_nh3_oracle_dipatok() {
    let fx = fixture();
    if let Err(msg) = check_nh3_version(&fx) {
        panic!("{msg}");
    }
    // Fixture dengan versi lain (mis. nh3 0.3.8 setelah image oracle dibangun ulang) ditolak dengan pesan ADR 0005.
    let mut moved = fx.clone();
    moved["versions"]["nh3"] = Json::from("0.3.8");
    let err = check_nh3_version(&moved).unwrap_err();
    assert!(
        err.contains("ADR 0005") && err.contains("ammonia =4.2.5"),
        "{err}"
    );
}

#[test]
fn allowlist_sama_dengan_oracle() {
    let fx = fixture();
    let al = &fx["allowlist"];
    let set = |key: &str| -> BTreeSet<String> {
        al[key]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect()
    };
    let own =
        |items: &[&str]| -> BTreeSet<String> { items.iter().map(|s| (*s).to_owned()).collect() };
    use karat_core::html::allowlist as a;
    assert_eq!(own(a::ACCEPTABLE_ELEMENTS), set("acceptable_elements"));
    assert_eq!(own(a::SVG_ELEMENTS), set("svg_elements"));
    assert_eq!(own(a::MATHML_ELEMENTS), set("mathml_elements"));
    assert_eq!(own(a::EXTRA_TAGS), set("extra_tags"));
    assert_eq!(own(a::ACCEPTABLE_ATTRIBUTES), set("acceptable_attributes"));
    assert_eq!(own(a::SVG_ATTRIBUTES), set("svg_attributes"));
    assert_eq!(own(a::STYLES), set("styles"));
    assert_eq!(own(a::URL_SCHEMES), set("url_schemes"));
    // Jumlah dari docs/m3/validation.md 0.2: 168 tag, 161 atribut generik, 142 atribut SVG, 728 properti CSS, 26
    // skema URL (`ALLOWED_URL_SCHEMES` + `cid`).
    let tags: BTreeSet<&str> = a::ACCEPTABLE_ELEMENTS
        .iter()
        .chain(a::SVG_ELEMENTS)
        .chain(a::MATHML_ELEMENTS)
        .chain(a::EXTRA_TAGS)
        .copied()
        .collect();
    assert_eq!(tags.len(), 168);
    assert_eq!(a::ACCEPTABLE_ATTRIBUTES.len(), 161);
    assert_eq!(a::SVG_ATTRIBUTES.len(), 142);
    assert_eq!(a::STYLES.len(), 728);
    assert_eq!(a::URL_SCHEMES.len() + 1, 26);
    // nh3 bawaan = ammonia bawaan (versi pustaka yang dibungkus nh3 tidak bergeser).
    let default = ammonia_default_tags();
    assert_eq!(default, set("nh3_allowed_tags"));
}

/// Tag bawaan `ammonia::Builder::default()` (dibandingkan dengan `nh3.ALLOWED_TAGS`).
fn ammonia_default_tags() -> BTreeSet<String> {
    ammonia::Builder::default()
        .clone_tags()
        .into_iter()
        .map(str::to_owned)
        .collect()
}

#[test]
fn corpus_html_sama_dengan_oracle() {
    let fx = fixture();
    let mut diffs = Vec::new();
    let mut dev27_seen = BTreeSet::new();
    let comment = SanitizeOpts {
        always_sanitize: true,
        disallowed_tags: Some(DisallowedTags::Tags(html::COMMENT_DISALLOWED_TAGS)),
    };
    let user = SanitizeOpts {
        always_sanitize: true,
        disallowed_tags: Some(DisallowedTags::All),
    };
    let cases = fx["html"].as_array().unwrap();
    assert!(cases.len() >= 200, "corpus terlalu kecil: {}", cases.len());
    for case in cases {
        let input = build(&case["in"]);
        let outputs: [(&str, Result<String, html::JsonRecursionError>); 8] = [
            ("sanitize_html", html::sanitize_html(&input)),
            ("comment", html::sanitize_html_with(&input, comment)),
            ("user", html::sanitize_html_with(&input, user)),
            ("clean_html", Ok(html::clean_html(&input))),
            ("clean_email_html", Ok(html::clean_email_html(&input))),
            ("sanitize_svg", Ok(html::sanitize_svg(&input))),
            ("strip_html", Ok(html::strip_html(&input))),
            ("unescape_html", Ok(html::unescape_html(&input))),
        ];
        for (func, got) in &outputs {
            let want = &case[*func];
            let key = (case["in"].as_str().unwrap_or(""), *func);
            let dev = DEV27
                .iter()
                .find(|(input, f, _)| (*input, *f) == key)
                .map(|(_, _, karat)| *karat);
            if dev.is_some() {
                dev27_seen.insert(key);
            }
            match (same(got, want), dev) {
                (true, None) => {}
                (false, None) => diffs.push(format!(
                    "{func} {}\n    oracle: {}\n    karat:  {:?}",
                    label(&case["in"]),
                    want,
                    got
                )),
                (true, Some(_)) => diffs.push(format!(
                    "{func} {}: terdaftar DEV-27 tetapi sekarang sama dengan oracle",
                    label(&case["in"])
                )),
                // Selisih DEV-27 hanya sah bila keluaran Karat sama persis dengan nilai yang tercatat; keluaran lain
                // (regresi ammonia/url, atau perubahan sanitasi Karat) tetap selisih.
                (false, Some(karat)) => {
                    if got.as_deref().ok() != Some(karat) {
                        diffs.push(format!(
                            "{func} {}: keluaran DEV-27 berubah\n    tercatat: {}\n    karat:    {}",
                            label(&case["in"]),
                            Json::from(karat),
                            match got {
                                Ok(g) => Json::from(g.as_str()).to_string(),
                                Err(e) => format!("Err({e})"),
                            }
                        ));
                    }
                }
            }
        }
        assert_eq!(
            html::has_html_tags(&input),
            case["has_html_tags"].as_bool().unwrap(),
            "has_html_tags {}",
            label(&case["in"])
        );
        let want_json = case["is_json"].as_str().unwrap();
        let got_json = match html::check_json_py(&input) {
            html::JsonCheck::Valid => "valid",
            html::JsonCheck::Invalid => "invalid",
            html::JsonCheck::TooDeep(_) => "recursion",
        };
        assert_eq!(got_json, want_json, "is_json {}", label(&case["in"]));
    }
    let missing: Vec<_> = DEV27
        .iter()
        .filter(|(input, func, _)| !dev27_seen.contains(&(*input, *func)))
        .map(|(input, func, _)| (*input, *func))
        .collect();
    assert!(
        missing.is_empty(),
        "baris DEV27 tanpa kasus corpus: {missing:?}"
    );
    assert!(
        diffs.is_empty(),
        "{} selisih:\n{}",
        diffs.len(),
        diffs.join("\n")
    );
}

#[test]
fn corpus_is_json_sama_dengan_oracle() {
    let fx = fixture();
    for c in fx["is_json"].as_array().unwrap() {
        let input = build(&c[0]);
        let got = match html::check_json_py(&input) {
            html::JsonCheck::Valid => "valid",
            html::JsonCheck::Invalid => "invalid",
            html::JsonCheck::TooDeep(_) => "recursion",
        };
        assert_eq!(got, c[1].as_str().unwrap(), "is_json {}", label(&c[0]));
    }
}

#[test]
fn corpus_unescape_sama_dengan_oracle() {
    let fx = fixture();
    for c in fx["unescape"].as_array().unwrap() {
        let input = c[0].as_str().unwrap();
        assert_eq!(
            html::unescape_html(input),
            c[1].as_str().unwrap(),
            "unescape {input:?}"
        );
    }
    // Seluruh tabel `html.entities.html5`: `&nama` (dengan atau tanpa `;`) cocok persis.
    let entities = fx["entities"].as_object().unwrap();
    assert_eq!(html::entity_count(), entities.len());
    assert_eq!(entities.len(), 2231);
    for (name, value) in entities {
        assert_eq!(
            html::unescape_html(&format!("&{name}")),
            value.as_str().unwrap(),
            "entitas {name}"
        );
    }
    let charrefs: Vec<(u32, String)> = fx["invalid_charrefs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                u32::try_from(p[0].as_u64().unwrap()).unwrap(),
                p[1].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    let own: Vec<(u32, String)> = html::invalid_charrefs()
        .into_iter()
        .map(|(n, c)| (n, c.to_string()))
        .collect();
    assert_eq!(own, charrefs);
    let invalid: BTreeSet<u32> = fx["invalid_codepoints"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| u32::try_from(v.as_u64().unwrap()).unwrap())
        .collect();
    let own_invalid: BTreeSet<u32> = (0..=0x10ffff)
        .filter(|&cp| html::is_invalid_codepoint(cp))
        .collect();
    assert_eq!(own_invalid, invalid);
}

#[test]
fn corpus_repr_sama_dengan_oracle() {
    let fx = fixture();
    let ranges: Vec<(u32, u32)> = fx["not_printable"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                u32::try_from(r[0].as_u64().unwrap()).unwrap(),
                u32::try_from(r[1].as_u64().unwrap()).unwrap(),
            )
        })
        .collect();
    assert_eq!(pyrepr::not_printable_ranges(), ranges.as_slice());
    for c in fx["repr_str"].as_array().unwrap() {
        let input = c[0].as_str().unwrap();
        assert_eq!(
            pyrepr::py_repr_str(input),
            c[1].as_str().unwrap(),
            "repr {input:?}"
        );
    }
    let integrity = |msg: &str| PyArg::exc("IntegrityError", [1062i64.into(), msg.into()]);
    let objects: Vec<(&str, PyArg)> = vec![
        (
            "tuple_integrity",
            PyArg::Tuple(vec![
                "KT Parent".into(),
                "KTP-00013".into(),
                integrity("Duplicate entry 'KTP-00013' for key 'PRIMARY'"),
            ]),
        ),
        (
            "tuple_integrity_quote",
            PyArg::Tuple(vec![
                "KT Parent".into(),
                "e2e-x".into(),
                integrity("Duplicate entry 'a\"b' for key 'title'"),
            ]),
        ),
        ("tuple_single", PyArg::Tuple(vec!["a".into()])),
        ("tuple_empty", PyArg::Tuple(vec![])),
        (
            "tuple_mixed",
            PyArg::Tuple(vec!["Invalid docstatus".into(), 3i64.into()]),
        ),
        (
            "tuple_none_bool",
            PyArg::Tuple(vec![
                PyArg::None,
                true.into(),
                false.into(),
                1.5.into(),
                (-0.0).into(),
                1e16.into(),
                1e-05.into(),
                0.1.into(),
            ]),
        ),
        ("exc_one_arg", PyArg::exc("DataError", ["x".into()])),
        ("exc_no_arg", PyArg::exc("OperationalError", [])),
        (
            "exc_two_arg",
            PyArg::exc(
                "DataError",
                [
                    1406i64.into(),
                    "Data too long for column 'title' at row 1".into(),
                ],
            ),
        ),
        (
            "dict",
            PyArg::Dict(vec![
                ("a".into(), 1i64.into()),
                (
                    "b".into(),
                    PyArg::List(vec![1i64.into(), 2.5.into(), PyArg::None, true.into()]),
                ),
                ("c".into(), PyArg::Dict(vec![("d".into(), "é".into())])),
                (1i64.into(), "x".into()),
            ]),
        ),
        ("list_empty", PyArg::List(vec![])),
        ("dict_empty", PyArg::Dict(vec![])),
        (
            "float_inf",
            PyArg::Tuple(vec![
                f64::INFINITY.into(),
                f64::NEG_INFINITY.into(),
                f64::NAN.into(),
            ]),
        ),
        (
            "nested_tuple",
            PyArg::Tuple(vec![PyArg::Tuple(vec!["a".into(), 1i64.into()])]),
        ),
    ];
    let reprs = fx["repr_obj"].as_array().unwrap();
    assert_eq!(reprs.len(), objects.len());
    for (c, (key, obj)) in reprs.iter().zip(&objects) {
        assert_eq!(c[0].as_str().unwrap(), *key);
        assert_eq!(pyrepr::py_repr(obj), c[1].as_str().unwrap(), "repr {key}");
    }
    for c in fx["str_exc"].as_array().unwrap() {
        let key = c[0].as_str().unwrap();
        let (_, obj) = objects.iter().find(|(k, _)| *k == key).unwrap();
        let PyArg::Exc { args, .. } = obj else {
            panic!("{key} bukan exception");
        };
        assert_eq!(
            pyrepr::py_str_exc_args(args),
            c[1].as_str().unwrap(),
            "str {key}"
        );
    }
    // JSON → objek Python (Read Only dict, M3-D9/S10).
    let j: Json =
        serde_json::from_str(r#"{"a": 1, "b": [1, 2.5, null, true], "c": {"d": "é"}}"#).unwrap();
    assert_eq!(
        pyrepr::py_repr(&PyArg::from_json(&j)),
        "{'a': 1, 'b': [1, 2.5, None, True], 'c': {'d': 'é'}}"
    );
}
