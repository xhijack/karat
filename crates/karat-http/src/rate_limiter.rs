//! `conf.rate_limit` (FR-AUTH-7, M5-D14; splits S-HTTP-13): `frappe/rate_limiter.py:apply`, `update`, `respond`, and
//! `RateLimiter` (15-101).
//!
//! If the site config `rate_limit` is truthy (`{"limit": L, "window": W}`), the `before_request` hook creates a
//! `RateLimiter`: the key `<db>|rate-limit-counter-<floor(now / W)>` adds up the **microseconds of request duration**
//! in that window (`update` after the response, `DEFAULT_AFTER_RESPONSE_CALLBACKS`), and a request is rejected with
//! `TooManyRequestsError` 429 if the total at the start of the request is > `L * 1e6`. `process_response` writes
//! `X-RateLimit-Reset`, `X-RateLimit-Limit`, `X-RateLimit-Remaining` (rounded to the nearest million), and
//! `Retry-After` if rejected. A rejected non-JSON request is answered with `Response("Too Many Requests", status=429)`
//! (`respond`). The oracle has no `conf.rate_limit` and the oracle config must not be changed, so this behaviour is
//! unit tested from the source.
//!
//! Redis errors are not swallowed (raw redis-py commands, `karat_core::cache::SiteCache::raw_*`). The time comes from
//! the request clock (D-2), not `time.time()`.

use axum::http::{HeaderName, HeaderValue};
use axum::response::Response;
use karat_core::cache::SiteCache;
use karat_core::{ExcType, FrappeError, FrappeResult};
use serde_json::Value as Json;
use std::sync::OnceLock;
use time::OffsetDateTime;

/// The window (`window`) and the window number: `int` if `window` is an int, `float` if `window` is a float (Python
/// `divmod`).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Num {
    Int(i64),
    Float(f64),
}

impl Num {
    /// `str(x)` Python.
    fn py_str(self) -> String {
        match self {
            Num::Int(i) => i.to_string(),
            // The shortest `repr(float)`, half-even, one implementation (G1D-3, request from handoff-g1fix).
            Num::Float(f) => karat_core::json::py_float_repr(f),
        }
    }
}

/// `frappe.local.rate_limiter` (`RateLimiter`, `__slots__` 33-46). Stored in `ctx.ext` by
/// `pipeline::before_request`.
#[derive(Debug)]
pub struct RateLimiter {
    /// `int(limit * 1000000)`.
    limit: i64,
    window: Num,
    /// `time.time()` at creation, epoch microseconds.
    start_us: i64,
    /// Without `<db>|`: `rate-limit-counter-<window_number>` (the prefix is added by [`SiteCache`]).
    key: String,
    counter: i64,
    remaining: i64,
    /// `window - spent`.
    reset: Num,
    rejected: bool,
    /// `self.end` (`record_request_end` once; `headers()` in `process_response`, then `update()` after the response).
    end_us: OnceLock<i64>,
}

fn micros(t: OffsetDateTime) -> i64 {
    i64::try_from(t.unix_timestamp_nanos().div_euclid(1000)).unwrap_or(i64::MAX)
}

impl RateLimiter {
    /// `apply()` up to `RateLimiter.__init__` before it reads Redis: `rate_limit["limit"]`, `rate_limit["window"]`,
    /// `int(limit * 1000000)`, `divmod(int(start), window)`. `None` if `conf.rate_limit` is falsy (`if rate_limit:`).
    pub fn from_conf(conf: &Json, now: OffsetDateTime) -> FrappeResult<Option<RateLimiter>> {
        if !karat_core::pystr::truthy(conf) {
            return Ok(None);
        }
        let map = match conf {
            Json::Object(m) => m,
            Json::String(_) => {
                return Err(type_error("string indices must be integers, not 'str'"));
            }
            Json::Array(_) => {
                return Err(type_error(
                    "list indices must be integers or slices, not str",
                ));
            }
            other => {
                return Err(type_error(&format!(
                    "'{}' object is not subscriptable",
                    py_type(other)
                )));
            }
        };
        let limit = map.get("limit").ok_or_else(|| key_error("limit"))?;
        let limit = match limit {
            Json::Bool(b) => i64::from(*b) * 1_000_000,
            Json::Number(n) => match (n.as_i64(), n.as_f64()) {
                (Some(i), _) => i.saturating_mul(1_000_000),
                // `int(float)`: truncated towards zero.
                (None, Some(f)) => (f * 1_000_000.0).trunc() as i64,
                _ => return Err(value_error("limit out of range")),
            },
            other => {
                return Err(type_error(&format!(
                    "unsupported operand type(s) for *: '{}' and 'int'",
                    py_type(other)
                )));
            }
        };
        let window_json = map.get("window").ok_or_else(|| key_error("window"))?;
        let start_us = micros(now);
        // `int(self.start)`: whole seconds.
        let start_s = start_us.div_euclid(1_000_000);
        let (window, window_number, spent) = match window_json {
            Json::Bool(b) => window_int(start_s, i64::from(*b))?,
            Json::Number(n) => match (n.as_i64(), n.as_f64()) {
                (Some(w), _) => window_int(start_s, w)?,
                (None, Some(w)) => {
                    if w == 0.0 {
                        // `ZeroDivisionError` (derived from `ArithmeticError`; that class is not in `ExcType`).
                        return Err(FrappeError::new(ExcType::ArithmeticError, "float divmod()"));
                    }
                    let s = start_s as f64;
                    let q = (s / w).floor();
                    (Num::Float(w), Num::Float(q), Num::Float(s - q * w))
                }
                _ => return Err(value_error("window out of range")),
            },
            other => {
                return Err(type_error(&format!(
                    "unsupported operand type(s) for divmod(): 'int' and '{}'",
                    py_type(other)
                )));
            }
        };
        let reset = match (window, spent) {
            (Num::Int(w), Num::Int(s)) => Num::Int(w - s),
            (Num::Float(w), Num::Float(s)) => Num::Float(w - s),
            (Num::Int(w), Num::Float(s)) => Num::Float(w as f64 - s),
            (Num::Float(w), Num::Int(s)) => Num::Float(w - s as f64),
        };
        Ok(Some(RateLimiter {
            limit,
            window,
            start_us,
            key: format!("rate-limit-counter-{}", window_number.py_str()),
            counter: 0,
            remaining: limit.max(0),
            reset,
            rejected: false,
            end_us: OnceLock::new(),
        }))
    }

    /// The rest of `RateLimiter.__init__`: `counter = cint(frappe.cache.get(key))`; a new window -> `incrby(key, 0)`,
    /// then `expire(key, window)`; `remaining = max(limit - counter, 0)`.
    pub async fn load(&mut self, cache: &SiteCache) -> FrappeResult<()> {
        let raw = cache.raw_get(&self.key).await?;
        self.counter = raw.as_deref().map_or(0, karat_core::pystr::cint_str);
        if self.counter == 0 {
            cache.raw_incrby(&self.key, 0).await?;
            let secs = match self.window {
                Num::Int(w) => u64::try_from(w).unwrap_or(0),
                // redis-py `expire(name, time)` with a float: Redis rejects non-integers.
                Num::Float(w) if w.fract() == 0.0 && w >= 0.0 => w as u64,
                Num::Float(_) => {
                    // `redis.exceptions.ResponseError` (Redis rejects a non-integer `EXPIRE`).
                    return Err(FrappeError::new(
                        ExcType::Exception,
                        "value is not an integer or out of range",
                    ));
                }
            };
            cache.raw_expire(&self.key, secs).await?;
        }
        self.remaining = (self.limit - self.counter).max(0);
        Ok(())
    }

    /// `RateLimiter.apply()`: `counter > limit` -> `rejected = True` and `raise frappe.TooManyRequestsError` (429,
    /// without a message).
    pub fn apply(&mut self) -> FrappeResult<()> {
        if self.counter > self.limit {
            self.rejected = true;
            return Err(FrappeError::new(ExcType::TooManyRequestsError, ""));
        }
        Ok(())
    }

    pub fn rejected(&self) -> bool {
        self.rejected
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    /// `record_request_end()`: the duration `int((end - start) * 1000000)` from the first end that was recorded.
    fn duration_us(&self, now: OffsetDateTime) -> i64 {
        let end = *self.end_us.get_or_init(|| micros(now));
        end.saturating_sub(self.start_us).max(0)
    }

    /// `RateLimiter.headers()` for `process_response` (`response.headers.update(...)`, overwrites).
    pub fn headers(&self, now: OffsetDateTime) -> Vec<(HeaderName, HeaderValue)> {
        let _ = self.duration_us(now);
        let mut out = Vec::with_capacity(4);
        let mut push = |name: &'static str, value: String| {
            if let Ok(v) = HeaderValue::from_str(&value) {
                out.push((HeaderName::from_static(name), v));
            }
        };
        push("x-ratelimit-reset", self.reset.py_str());
        push("x-ratelimit-limit", self.limit.to_string());
        push(
            "x-ratelimit-remaining",
            round_half_even_millions(self.remaining).to_string(),
        );
        if self.rejected {
            push("retry-after", self.reset.py_str());
        }
        out
    }

    /// `RateLimiter.update()` (callback after the response): `incrby(key, duration)`.
    pub async fn update(&self, cache: &SiteCache, now: OffsetDateTime) -> FrappeResult<()> {
        let duration = self.duration_us(now);
        cache.raw_incrby(&self.key, duration).await?;
        Ok(())
    }

    /// `RateLimiter.respond()` (the non-JSON branch of `handle_exception` for 429):
    /// `Response("Too Many Requests", status=429)` if rejected, otherwise `None`.
    pub fn respond(&self) -> Option<Response> {
        if !self.rejected {
            return None;
        }
        let mut res = Response::new(axum::body::Body::from("Too Many Requests"));
        *res.status_mut() = axum::http::StatusCode::TOO_MANY_REQUESTS;
        res.headers_mut().insert(
            axum::http::header::CONTENT_TYPE,
            HeaderValue::from_static("text/plain; charset=utf-8"),
        );
        Some(res)
    }
}

/// `divmod(start, window)` for integers (floor division, the remainder has the sign of the divisor, as in Python).
fn window_int(start_s: i64, w: i64) -> FrappeResult<(Num, Num, Num)> {
    if w == 0 {
        // `ZeroDivisionError` (derived from `ArithmeticError`; that class is not in `ExcType`).
        return Err(FrappeError::new(
            ExcType::ArithmeticError,
            "integer division or modulo by zero",
        ));
    }
    let mut q = start_s / w;
    if start_s % w != 0 && ((start_s < 0) != (w < 0)) {
        q -= 1;
    }
    Ok((Num::Int(w), Num::Int(q), Num::Int(start_s - q * w)))
}

/// Python `round(x, -6)` for an int: to the nearest multiple of 1,000,000, half to even.
fn round_half_even_millions(x: i64) -> i64 {
    let q = x.div_euclid(1_000_000);
    let r = x.rem_euclid(1_000_000);
    let q = match r.cmp(&500_000) {
        std::cmp::Ordering::Less => q,
        std::cmp::Ordering::Greater => q + 1,
        std::cmp::Ordering::Equal => {
            if q % 2 == 0 {
                q
            } else {
                q + 1
            }
        }
    };
    q.saturating_mul(1_000_000)
}

fn py_type(v: &Json) -> &'static str {
    match v {
        Json::Null => "NoneType",
        Json::Bool(_) => "bool",
        Json::Number(n) if n.is_f64() => "float",
        Json::Number(_) => "int",
        Json::String(_) => "str",
        Json::Array(_) => "list",
        Json::Object(_) => "dict",
    }
}

fn type_error(msg: &str) -> FrappeError {
    FrappeError::new(ExcType::TypeError, msg)
}

fn key_error(key: &str) -> FrappeError {
    FrappeError::new(ExcType::KeyError, format!("'{key}'"))
}

fn value_error(msg: &str) -> FrappeError {
    FrappeError::new(ExcType::ValueError, msg)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use serde_json::json;
    use time::macros::datetime;

    const T0: OffsetDateTime = datetime!(2026-12-14 00:00:10.25 UTC);

    #[test]
    fn falsy_and_wrong_shape() {
        for v in [json!(null), json!({}), json!(0), json!(""), json!([])] {
            assert!(RateLimiter::from_conf(&v, T0).unwrap().is_none(), "{v}");
        }
        let exc = |v: Json| {
            RateLimiter::from_conf(&v, T0)
                .err()
                .map(|e| (e.exc, e.message))
        };
        assert_eq!(
            exc(json!({"window": 60})),
            Some((ExcType::KeyError, "'limit'".into()))
        );
        assert_eq!(
            exc(json!({"limit": 1})),
            Some((ExcType::KeyError, "'window'".into()))
        );
        assert_eq!(exc(json!(1)).map(|e| e.0), Some(ExcType::TypeError));
        assert_eq!(exc(json!("x")).map(|e| e.0), Some(ExcType::TypeError));
        assert_eq!(
            exc(json!({"limit": null, "window": 60})).map(|e| e.0),
            Some(ExcType::TypeError)
        );
        assert_eq!(
            exc(json!({"limit": 1, "window": 0})).map(|e| e.0),
            Some(ExcType::ArithmeticError)
        );
        assert_eq!(
            exc(json!({"limit": 1, "window": "60"})).map(|e| e.0),
            Some(ExcType::TypeError)
        );
    }

    /// `int(limit * 1e6)`, `divmod(int(start), window)`, a key per window number, `reset = window - spent`.
    #[test]
    fn window_and_key() {
        let rl = RateLimiter::from_conf(&json!({"limit": 2.5, "window": 60}), T0)
            .unwrap()
            .unwrap();
        let start = T0.unix_timestamp();
        assert_eq!(rl.limit, 2_500_000);
        assert_eq!(rl.key, format!("rate-limit-counter-{}", start / 60));
        assert_eq!(rl.reset, Num::Int(60 - start % 60));
        let rl = RateLimiter::from_conf(&json!({"limit": 1, "window": 60.0}), T0)
            .unwrap()
            .unwrap();
        assert_eq!(rl.key, format!("rate-limit-counter-{}.0", start / 60));
        assert!(matches!(rl.reset, Num::Float(_)));
    }

    #[test]
    fn remaining_rounding_matches_python_round() {
        assert_eq!(round_half_even_millions(0), 0);
        assert_eq!(round_half_even_millions(1_499_999), 1_000_000);
        assert_eq!(round_half_even_millions(1_500_000), 2_000_000);
        assert_eq!(round_half_even_millions(2_500_000), 2_000_000);
        assert_eq!(round_half_even_millions(2_500_001), 3_000_000);
        assert_eq!(round_half_even_millions(499_999), 0);
    }

    /// The full flow with a memory cache: a new window gets an expiry, request durations are added up, a request after
    /// the total is > limit is rejected with 429 and `Retry-After`, the remaining header is rounded, `respond` only if
    /// rejected.
    #[tokio::test]
    async fn time_quota_flow() {
        let cache = SiteCache::memory("_rl");
        let conf = json!({"limit": 1, "window": 60});
        let mut a = RateLimiter::from_conf(&conf, T0).unwrap().unwrap();
        a.load(&cache).await.unwrap();
        assert!(a.apply().is_ok());
        assert_eq!(cache.raw_ttl(a.key()).await.unwrap(), 60);
        let hdr = a.headers(T0 + time::Duration::milliseconds(700));
        let get = |h: &[(HeaderName, HeaderValue)], n: &str| {
            h.iter()
                .find(|(k, _)| k.as_str() == n)
                .map(|(_, v)| v.to_str().unwrap().to_owned())
        };
        assert_eq!(get(&hdr, "x-ratelimit-limit").as_deref(), Some("1000000"));
        assert_eq!(
            get(&hdr, "x-ratelimit-remaining").as_deref(),
            Some("1000000")
        );
        assert_eq!(get(&hdr, "retry-after"), None);
        assert!(a.respond().is_none());
        // update uses the same end as headers() (700 ms), not the time of the update.
        a.update(&cache, T0 + time::Duration::seconds(5))
            .await
            .unwrap();
        assert_eq!(
            cache.raw_get(a.key()).await.unwrap().as_deref(),
            Some("700000")
        );
        // A second request of 600 ms: total 1.3 seconds > 1 second.
        let mut b = RateLimiter::from_conf(&conf, T0 + time::Duration::seconds(1))
            .unwrap()
            .unwrap();
        b.load(&cache).await.unwrap();
        assert!(b.apply().is_ok(), "700000 <= 1000000");
        let hb = b.headers(T0 + time::Duration::milliseconds(1600));
        assert_eq!(
            get(&hb, "x-ratelimit-remaining").as_deref(),
            Some("0"),
            "300000 -> 0"
        );
        b.update(&cache, T0).await.unwrap();
        let mut c = RateLimiter::from_conf(&conf, T0 + time::Duration::seconds(2))
            .unwrap()
            .unwrap();
        c.load(&cache).await.unwrap();
        let e = c.apply().err().unwrap();
        assert_eq!(e.exc, ExcType::TooManyRequestsError);
        assert_eq!(e.http_status_code(), 429);
        assert!(c.rejected());
        let hc = c.headers(T0 + time::Duration::seconds(2));
        assert_eq!(get(&hc, "retry-after"), get(&hc, "x-ratelimit-reset"));
        let res = c.respond().unwrap();
        assert_eq!(res.status(), 429);
        // The next window: a new key, the full quota again.
        let mut d = RateLimiter::from_conf(&conf, T0 + time::Duration::seconds(60))
            .unwrap()
            .unwrap();
        d.load(&cache).await.unwrap();
        assert!(d.apply().is_ok());
        assert_ne!(d.key(), c.key());
    }

    /// Redis unreachable: the error is passed on (not fail-open).
    #[tokio::test]
    async fn redis_down_is_propagated() {
        let backend = std::sync::Arc::new(karat_core::cache::MemoryBackend::default());
        let cache = SiteCache::new(backend.clone(), "_rl");
        backend.set_unreachable(true);
        let mut rl = RateLimiter::from_conf(&json!({"limit": 1, "window": 60}), T0)
            .unwrap()
            .unwrap();
        assert!(rl.load(&cache).await.is_err());
    }
}
