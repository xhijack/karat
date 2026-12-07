//! Encoder JSON dan `format_timedelta` dibandingkan dengan keluaran Python oracle (D-11, gaps C13).
//! Fixture dibangkitkan `tests/data/gen_json_fixtures.py` di container backend oracle.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::json::{
    as_json, as_json_compact, orjson_dumps, orjson_float, py_float_repr, py_json_dumps,
};
use karat_core::messages::{Message, clean_html, server_messages};
use karat_core::value::format_timedelta;
use serde_json::Value as Json;

fn fixtures() -> Json {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/json_fixtures.json"
    ))
    .unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn float_sama_dengan_orjson_dan_repr() {
    let fx = fixtures();
    let cases = fx["floats"].as_array().unwrap();
    assert!(cases.len() > 900);
    for c in cases {
        let bits: u64 = c["bits"].as_str().unwrap().parse().unwrap();
        let f = f64::from_bits(bits);
        assert_eq!(
            orjson_float(f),
            c["orjson"].as_str().unwrap(),
            "orjson {f:e}"
        );
        assert_eq!(py_float_repr(f), c["repr"].as_str().unwrap(), "repr {f:e}");
        if f.is_finite() {
            let v = serde_json::Number::from_f64(f).map(Json::Number).unwrap();
            assert_eq!(
                py_json_dumps(&v),
                c["json_dumps"].as_str().unwrap(),
                "json.dumps {f:e}"
            );
            assert_eq!(orjson_dumps(&v), c["orjson"].as_str().unwrap());
        }
    }
}

#[test]
fn format_timedelta_sama_dengan_python() {
    let fx = fixtures();
    let cases = fx["timedelta"].as_array().unwrap();
    assert!(cases.len() > 700);
    for c in cases {
        let micros = c[0].as_i64().unwrap();
        let expected = c[1].as_str().unwrap();
        assert_eq!(
            format_timedelta(time::Duration::microseconds(micros)),
            expected,
            "micros {micros}"
        );
    }
}

#[test]
fn encoder_nilai_terstruktur() {
    let fx = fixtures();
    for c in fx["values"].as_array().unwrap() {
        let input: Json = serde_json::from_str(c["input"].as_str().unwrap()).unwrap();
        assert_eq!(
            orjson_dumps(&input),
            c["orjson_dumps"].as_str().unwrap(),
            "orjson {input}"
        );
        assert_eq!(
            as_json_compact(&input),
            c["as_json_compact"].as_str().unwrap(),
            "as_json compact {input}"
        );
        assert_eq!(
            as_json(&input),
            c["as_json"].as_str().unwrap(),
            "as_json {input}"
        );
        assert_eq!(
            py_json_dumps(&input),
            c["py_json_dumps"].as_str().unwrap(),
            "json.dumps {input}"
        );
    }
}

fn message_from_json(v: &Json) -> Message {
    Message {
        message: v["message"].clone(),
        as_list: v.get("as_list").and_then(Json::as_bool),
        as_table: v.get("as_table").and_then(Json::as_bool),
        title: v["title"].as_str().unwrap().to_owned(),
        indicator: v.get("indicator").and_then(Json::as_str).map(str::to_owned),
        is_minimizable: v.get("is_minimizable").is_some(),
        alert: v.get("alert").is_some(),
        raise_exception: v.get("raise_exception").is_some(),
        exc_id: v
            .get("__frappe_exc_id")
            .and_then(Json::as_str)
            .map(str::to_owned),
        primary_action: v.get("primary_action").cloned(),
        wide: v.get("wide").is_some(),
    }
}

#[test]
fn server_messages_berlapis_dua() {
    let fx = fixtures();
    for c in fx["server_messages"].as_array().unwrap() {
        let input: Json = serde_json::from_str(c["input"].as_str().unwrap()).unwrap();
        let log: Vec<Message> = input
            .as_array()
            .unwrap()
            .iter()
            .map(message_from_json)
            .collect();
        assert_eq!(
            server_messages(&log),
            c["server_messages"].as_str().unwrap()
        );
    }
}

/// `clean_html` M1 sama dengan nh3 untuk teks dan tag yang diizinkan. `<script>` berbeda (DEV di
/// docs/deviations.md): nh3 membuangnya, Karat M1 meng-escape.
#[test]
fn clean_html_untuk_teks_dan_tag_izin() {
    let fx = fixtures();
    for c in fx["clean_html"].as_array().unwrap() {
        let input = c[0].as_str().unwrap();
        let expected = c[1].as_str().unwrap();
        if input.contains("<script>") {
            assert_eq!(
                clean_html(input),
                "&lt;script&gt;alert(1)&lt;/script&gt;tail"
            );
            continue;
        }
        assert_eq!(clean_html(input), expected, "input {input:?}");
    }
}
