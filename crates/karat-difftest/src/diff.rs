//! Comparison of normalized values: strict equality (object key order is compared too, int and float
//! numbers are told apart) and a readable diff. Also the check of timestamp drift.

use crate::timeutil::{parse_datetime, parse_http_date};
use serde_json::Value;

/// Limit on diff lines per path.
pub const MAX_LINES: usize = 25;

/// Exactly equal: objects must have the same keys in the same order.
pub fn strict_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .zip(y.iter())
                    .all(|((ka, va), (kb, vb))| ka == kb && strict_eq(va, vb))
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| strict_eq(p, q))
        }
        (Value::Number(x), Value::Number(y)) => x == y,
        _ => a == b,
    }
}

/// Labels of the two sides in the report.
#[derive(Debug, Clone, Copy)]
pub struct Labels<'a> {
    pub a: &'a str,
    pub b: &'a str,
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.chars().count() > 160 {
        let head: String = s.chars().take(160).collect();
        format!("{head}… ({} characters)", s.chars().count())
    } else {
        s
    }
}

fn opt_short(v: Option<&Value>) -> String {
    v.map_or_else(|| "<absent>".to_owned(), short)
}

/// Context around the first differing character of two long strings.
fn string_diff(path: &str, a: &str, b: &str, l: Labels<'_>, out: &mut Vec<String>) {
    let ac: Vec<char> = a.chars().collect();
    let bc: Vec<char> = b.chars().collect();
    let i = ac.iter().zip(&bc).take_while(|(x, y)| x == y).count();
    let line = ac[..i].iter().filter(|c| **c == '\n').count() + 1;
    let win = |cs: &[char]| -> String {
        let start = i.saturating_sub(60);
        let end = (i + 60).min(cs.len());
        let s: String = cs[start..end].iter().collect();
        format!(
            "{}{s:?}{}",
            if start > 0 { "…" } else { "" },
            if end < cs.len() { "…" } else { "" }
        )
    };
    out.push(format!(
        "{path}: strings differ from character {i} (line {line}); length {}={} {}={}",
        l.a,
        ac.len(),
        l.b,
        bc.len()
    ));
    out.push(format!("    {}: {}", l.a, win(&ac)));
    out.push(format!("    {}: {}", l.b, win(&bc)));
}

/// Diff of two optional values (`None` = the path does not exist) at `path`.
pub fn diff_opt(path: &str, a: Option<&Value>, b: Option<&Value>, l: Labels<'_>) -> Vec<String> {
    let mut out = Vec::new();
    match (a, b) {
        (Some(x), Some(y)) => diff(path, x, y, l, &mut out),
        (None, None) => {}
        _ => out.push(format!(
            "{path}: {}={} {}={}",
            l.a,
            opt_short(a),
            l.b,
            opt_short(b)
        )),
    }
    if out.len() > MAX_LINES {
        let extra = out.len() - MAX_LINES;
        out.truncate(MAX_LINES);
        out.push(format!("… {extra} more diff lines"));
    }
    out
}

fn diff(path: &str, a: &Value, b: &Value, l: Labels<'_>, out: &mut Vec<String>) {
    if out.len() > MAX_LINES || strict_eq(a, b) {
        return;
    }
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                if !y.contains_key(k) {
                    out.push(format!("{path}.{k}: only in {} = {}", l.a, short(v)));
                }
            }
            for (k, v) in y {
                if !x.contains_key(k) {
                    out.push(format!("{path}.{k}: only in {} = {}", l.b, short(v)));
                }
            }
            for (k, v) in x {
                if let Some(w) = y.get(k) {
                    diff(&format!("{path}.{k}"), v, w, l, out);
                }
            }
            let ka: Vec<&String> = x.keys().filter(|k| y.contains_key(*k)).collect();
            let kb: Vec<&String> = y.keys().filter(|k| x.contains_key(*k)).collect();
            if ka != kb {
                out.push(format!("{path}: key order differs"));
                out.push(format!("    {}: {ka:?}", l.a));
                out.push(format!("    {}: {kb:?}", l.b));
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                out.push(format!(
                    "{path}: array length {}={} {}={}",
                    l.a,
                    x.len(),
                    l.b,
                    y.len()
                ));
            }
            for (i, (v, w)) in x.iter().zip(y).enumerate() {
                diff(&format!("{path}[{i}]"), v, w, l, out);
            }
            for (i, v) in x.iter().enumerate().skip(y.len()) {
                out.push(format!("{path}[{i}]: only in {} = {}", l.a, short(v)));
            }
            for (i, v) in y.iter().enumerate().skip(x.len()) {
                out.push(format!("{path}[{i}]: only in {} = {}", l.b, short(v)));
            }
        }
        (Value::String(x), Value::String(y))
            if x.chars().count() > 80 || y.chars().count() > 80 =>
        {
            string_diff(path, x, y, l, out);
        }
        _ => out.push(format!("{path}: {}={} {}={}", l.a, short(a), l.b, short(b))),
    }
}

/// Drift check: the raw values (before tokens are normalized) of both sides are walked in
/// parallel; every pair of differing timestamps must be at most `tol` seconds apart. Catches a
/// wrong time zone (gaps G2) even though both have already become `<TSn>`.
pub fn drift(path: &str, a: &Value, b: &Value, tol: f64, l: Labels<'_>, out: &mut Vec<String>) {
    match (a, b) {
        (Value::String(x), Value::String(y)) if x != y => {
            let (sx, sy) = (stamps(x), stamps(y));
            if sx.len() != sy.len() {
                return;
            }
            for ((tx, vx), (ty, vy)) in sx.iter().zip(&sy) {
                if (vx - vy).abs() > tol {
                    out.push(format!(
                        "{path}: timestamp shifted by {:.0} seconds (limit {tol:.0}): {}={tx:?} {}={ty:?}",
                        vy - vx,
                        l.a,
                        l.b
                    ));
                }
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (v, w)) in x.iter().zip(y).enumerate() {
                drift(&format!("{path}[{i}]"), v, w, tol, l, out);
            }
        }
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                if let Some(w) = y.get(k) {
                    drift(&format!("{path}.{k}"), v, w, tol, l, out);
                }
            }
        }
        _ => {}
    }
}

fn stamps(s: &str) -> Vec<(String, f64)> {
    let mut out = Vec::new();
    // A simple candidate scan without regex: the positions of "YYYY-MM-DD" and ", DD Mon YYYY".
    let bytes = s.as_bytes();
    let mut i = 0;
    while i + 19 <= bytes.len() {
        let cand = &s[i..];
        if let Some(len) = datetime_len(cand)
            && let Some(v) = parse_datetime(&cand[..len])
        {
            out.push((cand[..len].to_owned(), v));
            i += len;
            continue;
        }
        if cand.len() >= 29
            && cand.is_char_boundary(29)
            && cand[..29].ends_with(" GMT")
            && let Some(v) = parse_http_date(&cand[..29])
        {
            out.push((cand[..29].to_owned(), v));
            i += 29;
            continue;
        }
        i += 1;
        while i < bytes.len() && !s.is_char_boundary(i) {
            i += 1;
        }
    }
    out
}

fn datetime_len(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let digit = |i: usize| b.get(i).is_some_and(u8::is_ascii_digit);
    let at = |i: usize, c: u8| b.get(i) == Some(&c);
    let ok = (0..4).all(digit)
        && at(4, b'-')
        && digit(5)
        && digit(6)
        && at(7, b'-')
        && digit(8)
        && digit(9)
        && (at(10, b' ') || at(10, b'T'))
        && digit(11)
        && digit(12)
        && at(13, b':')
        && digit(14)
        && digit(15)
        && at(16, b':')
        && digit(17)
        && digit(18);
    if !ok {
        return None;
    }
    let mut len = 19;
    if at(19, b'.') {
        let n = b[20..].iter().take_while(|c| c.is_ascii_digit()).count();
        if n > 0 {
            len = 20 + n;
        }
    }
    Some(len)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    const L: Labels<'static> = Labels {
        a: "oracle",
        b: "karat",
    };

    #[test]
    fn strict_eq_checks_key_order_and_number_type() {
        assert!(strict_eq(&json!({"a":1,"b":2}), &json!({"a":1,"b":2})));
        assert!(!strict_eq(&json!({"a":1,"b":2}), &json!({"b":2,"a":1})));
        assert!(!strict_eq(&json!({"rate":0.0}), &json!({"rate":0})));
        assert!(strict_eq(&json!([1.5, "x"]), &json!([1.5, "x"])));
    }

    #[test]
    fn diff_lines_are_readable() {
        let a = json!({"docs":[{"name":"<H1>","qty":3,"rate":0.0}],"x":1});
        let b = json!({"docs":[{"name":"<H1>","qty":"3","rate":0}],"y":2});
        let lines = diff_opt("body", Some(&a), Some(&b), L);
        let all = lines.join("\n");
        assert!(all.contains("body.x: only in oracle = 1"), "{all}");
        assert!(all.contains("body.y: only in karat = 2"), "{all}");
        assert!(
            all.contains("body.docs[0].qty: oracle=3 karat=\"3\""),
            "{all}"
        );
        assert!(
            all.contains("body.docs[0].rate: oracle=0.0 karat=0"),
            "{all}"
        );
    }

    #[test]
    fn diff_reports_key_order_and_missing() {
        let lines = diff_opt(
            "body",
            Some(&json!({"a":1,"b":2})),
            Some(&json!({"b":2,"a":1})),
            L,
        );
        assert_eq!(lines[0], "body: key order differs");
        let lines = diff_opt("body.x", Some(&json!(1)), None, L);
        assert_eq!(lines, ["body.x: oracle=1 karat=<absent>"]);
        assert!(diff_opt("body.x", None, None, L).is_empty());
    }

    #[test]
    fn long_strings_show_context() {
        let a = format!("{}A{}", "x".repeat(100), "y".repeat(100));
        let b = format!("{}B{}", "x".repeat(100), "y".repeat(100));
        let lines = diff_opt("raw", Some(&json!(a)), Some(&json!(b)), L);
        assert!(
            lines[0].starts_with("raw: strings differ from character 100"),
            "{lines:?}"
        );
    }

    #[test]
    fn array_length_and_truncation() {
        let a = json!((0..100).collect::<Vec<_>>());
        let b = json!((1..60).collect::<Vec<_>>());
        let lines = diff_opt("body", Some(&a), Some(&b), L);
        assert!(lines[0].contains("array length oracle=100 karat=59"));
        assert!(lines.last().unwrap().contains("more diff lines"));
    }

    #[test]
    fn drift_catches_timezone_shift() {
        let mut out = Vec::new();
        drift(
            "body",
            &json!({"m":"2026-12-07 11:39:21.778023","c":"Mon, 14 Dec 2026 07:02:49 GMT"}),
            &json!({"m":"2026-12-07 04:39:22.000001","c":"Mon, 14 Dec 2026 07:02:50 GMT"}),
            300.0,
            L,
            &mut out,
        );
        assert_eq!(out.len(), 1, "{out:?}");
        assert!(
            out[0].starts_with("body.m: timestamp shifted by -25200 seconds"),
            "{out:?}"
        );
    }

    #[test]
    fn stamps_inside_text() {
        let s =
            stamps("dibuat 2026-12-07 11:39:21.778023, kedaluwarsa Mon, 14 Dec 2026 07:02:49 GMT.");
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].0, "2026-12-07 11:39:21.778023");
        assert_eq!(s[1].0, "Mon, 14 Dec 2026 07:02:49 GMT");
    }
}
