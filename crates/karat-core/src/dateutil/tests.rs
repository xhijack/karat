//! Golden corpus `tests/data/dateutil_corpus.jsonl` (`oracle/scripts/gen_dateutil_corpus.py`, oracle image
//! `karat-oracle:v16.63.1`, python-dateutil 2.9.0.post0, Python 3.14.8): every `parse` and `frappe` line must be
//! exactly equal (value, zone, exception class, module, and `str(e)`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::iso::{self, PyTime};
use super::{DateutilError, ParseEnv, Parsed, TzInfo, data, parse};
use crate::FrappeError;
use serde_json::{Value as Json, json};
use time::{Date, Duration, PrimitiveDateTime};

const CORPUS: &str = include_str!("../../tests/data/dateutil_corpus.jsonl");

/// `repr(datetime.timezone(timedelta(microseconds=us)))`.
fn fixed_repr(us: i64) -> String {
    if us == 0 {
        return "datetime.timezone.utc".to_owned();
    }
    let days = us.div_euclid(86_400_000_000);
    let secs = us.rem_euclid(86_400_000_000) / 1_000_000;
    let micros = us.rem_euclid(1_000_000);
    let mut parts = Vec::new();
    if days != 0 {
        parts.push(format!("days={days}"));
    }
    if secs != 0 {
        parts.push(format!("seconds={secs}"));
    }
    if micros != 0 {
        parts.push(format!("microseconds={micros}"));
    }
    format!(
        "datetime.timezone(datetime.timedelta({}))",
        parts.join(", ")
    )
}

fn tzenc(tz: &TzInfo) -> Json {
    match tz {
        TzInfo::Naive => Json::Null,
        TzInfo::Local => json!(["local"]),
        TzInfo::Utc => json!(["utc"]),
        TzInfo::Offset { seconds, name } => json!(["offset", seconds, name]),
        TzInfo::Fixed(us) => json!(["other", fixed_repr(*us)]),
    }
}

fn fmt_dt(dt: PrimitiveDateTime) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:06}",
        dt.year(),
        u8::from(dt.month()),
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second(),
        dt.microsecond()
    )
}

fn enc_parsed(p: &Parsed) -> Json {
    json!({"dt": fmt_dt(p.naive), "tz": tzenc(&p.tz)})
}

fn enc_date(d: Date) -> Json {
    json!({"date": format!("{:04}-{:02}-{:02}", d.year(), u8::from(d.month()), d.day())})
}

fn enc_time(t: &PyTime) -> Json {
    json!({
        "time": format!("{:02}:{:02}:{:02}.{:06}", t.hour, t.minute, t.second, t.micro),
        "tz": t.offset.map(|o| json!(["other", fixed_repr(o)])),
    })
}

/// `td` as text: a large timedelta (999999999 days) exceeds `i64`/`u64` microseconds.
fn enc_td(td: Duration) -> Json {
    json!({"td": td.whole_microseconds().to_string()})
}

/// Turn `"td": <number>` in a corpus line into text before it is parsed (see [`enc_td`]).
fn quote_td(line: &str) -> String {
    const KEY: &str = "{\"td\": ";
    let Some(i) = line.find(KEY) else {
        return line.to_owned();
    };
    let start = i + KEY.len();
    let rest = &line[start..];
    let end = rest
        .find(|c: char| c != '-' && !c.is_ascii_digit())
        .unwrap_or(rest.len());
    format!("{}\"{}\"{}", &line[..start], &rest[..end], &rest[end..])
}

fn none() -> Json {
    json!({"none": true})
}

/// Karat's result in the `r` form of the corpus.
fn enc_err(e: &FrappeError) -> Json {
    let title = e.pending_message.as_ref().map(|m| m.title.clone());
    if title.as_deref() == Some("Invalid Date") {
        return json!({"exc": "Throw", "str": e.message});
    }
    json!({"exc": e.exc.name(), "mod": e.exc.module(), "str": e.message})
}

fn enc_dateutil_err(e: &DateutilError) -> Json {
    enc_err(&e.to_frappe())
}

/// Condense the oracle's `r`: exception -> class, module, `str(e)`.
fn expected(r: &Json) -> Json {
    if let Some(ok) = r.get("ok") {
        return ok.clone();
    }
    let exc = r["exc"].as_str().unwrap();
    let s = r
        .get("str")
        .and_then(Json::as_str)
        .or_else(|| r["args"][0].as_str())
        .unwrap_or_default();
    if exc == "Throw" {
        return json!({"exc": "Throw", "str": s});
    }
    json!({"exc": exc, "mod": r["mod"], "str": s})
}

fn env_of(default: &str, year: i32) -> ParseEnv {
    let (dt, off) = iso::datetime_fromisoformat(default).unwrap();
    assert!(off.is_none());
    ParseEnv {
        default: dt,
        current_year: year,
    }
}

fn run_frappe(fname: &str, s: &str, env: &ParseEnv) -> Option<Json> {
    let enc = |r: Result<Json, FrappeError>| r.unwrap_or_else(|e| enc_err(&e));
    Some(match fname {
        "getdate" | "getdate_dayfirst" => {
            if s.is_empty() {
                return None;
            }
            enc(data::getdate(s, env, fname == "getdate_dayfirst")
                .map(|d| d.map_or_else(none, enc_date)))
        }
        "get_datetime" => {
            enc(data::get_datetime(s, env).map(|d| d.as_ref().map_or_else(none, enc_parsed)))
        }
        "get_timedelta" => data::get_timedelta(s, env).map_or_else(none, enc_td),
        "to_timedelta" => enc(data::to_timedelta(s, env).map(enc_td)),
        "get_time" => enc(data::get_time(s, env).map(|t| enc_time(&t))),
        "between" => {
            if s.is_empty() {
                return None;
            }
            enc(data::convert_type_for_between_filters(
                s,
                time::Time::MIDNIGHT,
                env.default.date(),
                env,
            )
            .map(|d| d.as_ref().map_or_else(none, enc_parsed)))
        }
        other => panic!("unknown corpus function {other}"),
    })
}

#[test]
fn dateutil_corpus_matches_oracle() {
    let mut lines = CORPUS.lines();
    let meta: Json = serde_json::from_str(lines.next().unwrap()).unwrap();
    assert_eq!(meta["kind"], "meta");
    assert_eq!(meta["dateutil"], "2.9.0.post0");
    let frappe_env = env_of(
        meta["frappe_default"].as_str().unwrap(),
        i32::try_from(meta["year"].as_i64().unwrap()).unwrap(),
    );
    let mut total = 0;
    let mut skipped = 0;
    let mut bad = Vec::new();
    for line in lines {
        let row: Json = serde_json::from_str(&quote_td(line)).unwrap();
        let s = row["s"].as_str().unwrap();
        let want = expected(&row["r"]);
        let (label, got) = match row["kind"].as_str().unwrap() {
            "parse" => {
                let env = env_of(
                    row["default"].as_str().unwrap(),
                    i32::try_from(row["year"].as_i64().unwrap()).unwrap(),
                );
                let dayfirst = row["dayfirst"].as_bool().unwrap();
                let got = match parse(s, &env, dayfirst) {
                    Ok(p) => enc_parsed(&p),
                    Err(e) => enc_dateutil_err(&e),
                };
                (
                    format!("parse(dayfirst={dayfirst}, default={})", row["default"]),
                    got,
                )
            }
            "frappe" => {
                let fname = row["fn"].as_str().unwrap();
                match run_frappe(fname, s, &frappe_env) {
                    Some(got) => (fname.to_owned(), got),
                    None => {
                        skipped += 1;
                        continue;
                    }
                }
            }
            other => panic!("unknown corpus line {other}"),
        };
        total += 1;
        if got != want {
            bad.push(format!("{label} {s:?}\n  oracle {want}\n  karat  {got}"));
        }
    }
    eprintln!("dateutil corpus: {total} lines compared, {skipped} skipped");
    for b in bad.iter().take(60) {
        eprintln!("{b}");
    }
    assert!(total > 11_000, "corpus too small: {total}");
    assert!(skipped <= 3, "lines skipped {skipped}");
    assert!(
        bad.is_empty(),
        "{} of {total} corpus lines differ",
        bad.len()
    );
}

#[test]
fn utcoffset_and_str_like_cpython() {
    let env = ParseEnv {
        default: iso::datetime_fromisoformat("2026-12-19T00:00:00")
            .unwrap()
            .0,
        current_year: 2026,
    };
    // Observed in the oracle image (Python 3.14.8, dateutil 2.9.0.post0).
    let e = parse("10:00 +9999999:00", &env, false)
        .unwrap()
        .py_str()
        .unwrap_err();
    assert_eq!(
        e.message,
        "offset must be a timedelta strictly between -timedelta(hours=24) and timedelta(hours=24), not \
         datetime.timedelta(days=416666, seconds=54000)"
    );
    let e = parse("10:00 -2400000000:00", &env, false)
        .unwrap()
        .utcoffset()
        .unwrap_err();
    assert!(
        e.message
            .ends_with("not datetime.timedelta(days=-100000000)"),
        "{}",
        e.message
    );
    assert_eq!(
        parse("2026-12-07 10:00 +0530", &env, false)
            .unwrap()
            .py_str()
            .unwrap(),
        "2026-12-07 10:00:00+05:30"
    );
    let p = data::get_datetime("2026-12-07T10:00:00.5+05:30:15.5", &env)
        .unwrap()
        .unwrap();
    assert_eq!(
        p.py_str().unwrap(),
        "2026-12-07 10:00:00.500000+05:30:15.500000"
    );
}

#[test]
fn parse_timedelta_float_like_cpython() {
    let us = |s: &str| data::parse_timedelta(s).map(|d| d.whole_microseconds());
    assert_eq!(
        us("1 day, 2:03:04.5").unwrap(),
        ((86_400 + 7384) * 1_000_000 + 500_000)
    );
    assert_eq!(us("-1 days, 23:59:59").unwrap(), -1_000_000);
    assert_eq!(us("25:00:00").unwrap(), 90_000_000_000);
    // Fractional seconds beyond microsecond precision are rounded half-even.
    assert_eq!(us("0:0:0.0000005").unwrap(), 0);
    assert_eq!(us("0:0:0.0000015").unwrap(), 2);
    let e = data::parse_timedelta("x").unwrap_err();
    assert_eq!(e.message, "'NoneType' object has no attribute 'groupdict'");
    let e = data::parse_timedelta("- days, 1:2:3").unwrap_err();
    assert_eq!(e.message, "could not convert string to float: '-'");
    let e = data::parse_timedelta("1000000000 days, 0:0:0").unwrap_err();
    assert_eq!(
        e.message,
        "days=1000000000; must have magnitude <= 999999999"
    );
}
