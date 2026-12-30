//! Pure part of Scheduled Job Type (M5 S11, FR-JOB-3, docs/m5/plan.md S11, jobs.md 2.4 and 6.2 items 1-3):
//! `frappe/core/doctype/scheduled_job_type/scheduled_job_type.py`.
//!
//! - [`CRON_MAP`]/[`cron_map`] and [`all_cron_format`]: the `CRON_MAP` dict in `get_next_execution` (113-127),
//!   including `All` = `*/{(frappe.get_conf().scheduler_interval or 240) // 60} * * * *`, which is evaluated on every
//!   call;
//! - [`maintenance_offset`]: `int(hashlib.sha1(frappe.local.site.encode()).hexdigest(), 16) % 60` (111);
//! - [`get_next_execution`]: `if not self.cron_format: self.cron_format = CRON_MAP.get(self.frequency)`, then
//!   `get_datetime(self.last_execution or self.creation)` (base from the caller), the Hourly Maintenance offset is
//!   subtracted before and added after, Daily Maintenance is only added (the upstream asymmetry is replicated),
//!   `parse_cron(...) .get_next(datetime, start_time=...)` (`parse_cron = lru_cache(croniter)`, [`parse_cron`]);
//! - [`get_queue_name`] (190-191), [`rq_job_id`] (98-101), [`is_event_due`] (90-93), [`RUN_SCHEDULED_JOB`].
//!
//! The `cron_format` value after the mutation is returned to the caller ([`NextExecution::cron_format`]); the
//! controller in `karat_doc::scheduled_job_type` decides when that mutation becomes visible (the `next_execution`
//! property is evaluated after `cron_format` is serialised by `as_dict`, and `skip_next_execution` saves it).

use crate::cron::{Cron, CronError};
use serde_json::Value as Json;
use sha1::{Digest, Sha1};
use std::sync::{Arc, Mutex, OnceLock};
use time::{Duration, PrimitiveDateTime};

/// Dotted path of the `run_scheduled_job` job handler (`scheduled_job_type.py:214`).
pub const RUN_SCHEDULED_JOB: &str =
    "frappe.core.doctype.scheduled_job_type.scheduled_job_type.run_scheduled_job";

/// `CRON_MAP` without `All` (which depends on `scheduler_interval`, [`all_cron_format`]).
pub const CRON_MAP: &[(&str, &str)] = &[
    ("Yearly", "0 0 1 1 *"),
    ("Annual", "0 0 1 1 *"),
    ("Monthly", "0 0 1 * *"),
    ("Monthly Long", "0 0 1 * *"),
    ("Weekly", "0 0 * * 0"),
    ("Weekly Long", "0 0 * * 0"),
    ("Daily", "0 0 * * *"),
    ("Daily Long", "0 0 * * *"),
    ("Daily Maintenance", "0 0 * * *"),
    ("Hourly", "0 * * * *"),
    ("Hourly Long", "0 * * * *"),
    ("Hourly Maintenance", "0 * * * *"),
];

/// Errors of `get_next_execution` (Python exceptions that escape to the caller).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SjtError {
    /// Croniter errors (`CroniterBadCronError` and its descendants, `CroniterBadDateError`).
    #[error(transparent)]
    Cron(#[from] CronError),
    /// `croniter(None)`: `CRON_MAP.get(frequency)` is None (frequency `Cron` without `cron_format`, or an unknown one):
    /// `AttributeError: 'NoneType' object has no attribute 'lower'`.
    #[error("'NoneType' object has no attribute 'lower'")]
    NoneCron,
    /// Python `TypeError` (e.g. a text `scheduler_interval`: `unsupported operand type(s) for //`).
    #[error("{0}")]
    Type(String),
    /// `OverflowError` of `datetime + timedelta` outside the years 1..9999.
    #[error("date value out of range")]
    Overflow,
}

impl SjtError {
    /// Qualified exception name (`response.exception`/`exc_type`).
    pub fn qualified_name(&self) -> String {
        match self {
            SjtError::Cron(e) => e.qualified_name(),
            SjtError::NoneCron => "AttributeError".to_owned(),
            SjtError::Type(_) => "TypeError".to_owned(),
            SjtError::Overflow => "OverflowError".to_owned(),
        }
    }
}

/// `scheduled_job||<name>`: RQ id that deduplicates scheduled jobs (`rq_job_id`).
pub fn rq_job_id(name: &str) -> String {
    format!("scheduled_job||{name}")
}

/// `int(hashlib.sha1(site.encode()).hexdigest(), 16) % 60` (minutes): `oracle.localhost` 38, `karat.localhost` 34.
pub fn maintenance_offset(site: &str) -> i64 {
    let digest = Sha1::digest(site.as_bytes());
    let rem = digest
        .iter()
        .fold(0u32, |acc, b| (acc * 256 + u32::from(*b)) % 60);
    i64::from(rem)
}

/// `f"*/{(frappe.get_conf().scheduler_interval or 240) // 60} * * * *"` (`All`). `interval` = the config value as it
/// is (`None` when absent): falsy -> 240; int/bool -> floor division; float -> `float // 60`
/// (Python float repr); anything else is a `TypeError` as in Python.
pub fn all_cron_format(interval: Option<&Json>) -> Result<String, SjtError> {
    let truthy = interval.is_some_and(karat_core::pystr::truthy);
    let step = match interval {
        _ if !truthy => "4".to_owned(),
        Some(Json::Bool(b)) => (i64::from(*b).div_euclid(60)).to_string(),
        Some(Json::Number(n)) => {
            if let Some(i) = n.as_i64() {
                i.div_euclid(60).to_string()
            } else if let Some(u) = n.as_u64() {
                (u / 60).to_string()
            } else {
                let f = n.as_f64().unwrap_or(0.0);
                let q = (f / 60.0).floor();
                karat_core::pyrepr::py_float_repr(q)
            }
        }
        Some(other) => {
            return Err(SjtError::Type(format!(
                "unsupported operand type(s) for //: '{}' and 'int'",
                py_type_name(other)
            )));
        }
        None => "4".to_owned(),
    };
    Ok(format!("*/{step} * * * *"))
}

fn py_type_name(v: &Json) -> &'static str {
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

/// `CRON_MAP.get(frequency)` (with `All` from [`all_cron_format`]).
pub fn cron_map(
    frequency: Option<&str>,
    interval: Option<&Json>,
) -> Result<Option<String>, SjtError> {
    // The dict is built whole on every call, so a `scheduler_interval` of the wrong type fails for every frequency.
    let all = all_cron_format(interval)?;
    Ok(match frequency {
        Some("All") => Some(all),
        Some(f) => CRON_MAP
            .iter()
            .find(|(k, _)| *k == f)
            .map(|(_, v)| (*v).to_owned()),
        None => None,
    })
}

/// `get_queue_name`: `long` when the frequency contains `Long` or `Maintenance`, otherwise `default`.
pub fn get_queue_name(frequency: &str) -> &'static str {
    if frequency.contains("Long") || frequency.contains("Maintenance") {
        "long"
    } else {
        "default"
    }
}

/// `is_event_due(current_time)`: `get_next_execution() <= current_time`.
pub fn is_event_due(next_execution: PrimitiveDateTime, now: PrimitiveDateTime) -> bool {
    next_execution <= now
}

/// Default size of `functools.lru_cache` (`maxsize=128`).
const PARSE_CACHE_SIZE: usize = 128;

/// Contents of the [`parse_cron`] cache: (text, result) pairs ordered from the least recently used.
type ParseCache = Mutex<Vec<(String, Arc<Cron>)>>;

/// `parse_cron = lru_cache(croniter)`: one croniter object per text per process (an `R` expression is randomised once
/// per process while it stays in the cache). Errors are not cached, like `lru_cache`.
pub fn parse_cron(expr: &str) -> Result<Arc<Cron>, CronError> {
    static CACHE: OnceLock<ParseCache> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut c) = cache.lock()
        && let Some(i) = c.iter().position(|(k, _)| k == expr)
    {
        let hit = c.remove(i);
        let cron = hit.1.clone();
        c.push(hit);
        return Ok(cron);
    }
    let cron = Arc::new(Cron::parse(expr)?);
    if let Ok(mut c) = cache.lock() {
        if c.len() >= PARSE_CACHE_SIZE {
            c.remove(0);
        }
        c.push((expr.to_owned(), cron.clone()));
    }
    Ok(cron)
}

/// Result of [`get_next_execution`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextExecution {
    /// Value of `self.cron_format` after `if not self.cron_format: self.cron_format = CRON_MAP.get(...)`; `None`
    /// when unchanged (the original text is not empty).
    pub mutated_cron_format: Option<String>,
    pub next: PrimitiveDateTime,
}

/// `ScheduledJobType.get_next_execution()`. `base` = `get_datetime(self.last_execution or self.creation)` (already
/// resolved by the caller; `now_datetime()` when both are empty).
pub fn get_next_execution(
    site: &str,
    frequency: Option<&str>,
    cron_format: Option<&str>,
    base: PrimitiveDateTime,
    interval: Option<&Json>,
) -> Result<NextExecution, SjtError> {
    let offset = maintenance_offset(site);
    let mapped = cron_map(frequency, interval)?;
    let (effective, mutated) = match cron_format {
        Some(c) if !c.is_empty() => (Some(c.to_owned()), None),
        _ => (mapped.clone(), Some(mapped)),
    };
    let mut last_execution = base;
    if frequency == Some("Hourly Maintenance") {
        last_execution = last_execution
            .checked_sub(Duration::minutes(offset))
            .ok_or(SjtError::Overflow)?;
    }
    let Some(effective) = effective else {
        return Err(SjtError::NoneCron);
    };
    let mut next = parse_cron(&effective)?.get_next(last_execution)?;
    if matches!(frequency, Some("Hourly Maintenance" | "Daily Maintenance")) {
        next = next
            .checked_add(Duration::minutes(offset))
            .ok_or(SjtError::Overflow)?;
    }
    Ok(NextExecution {
        mutated_cron_format: mutated.map(Option::unwrap_or_default),
        next,
    })
}

#[cfg(test)]
mod tests {
    //! Port of `core/doctype/scheduled_job_type/test_scheduled_job_type.py` (the parts that need no `sync_jobs`/DB:
    //! daily, weekly, monthly, cron, maintenance, per site, cold start) and the offsets of jobs.md 2.4.
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use time::macros::datetime;

    const SITE: &str = "oracle.localhost";

    fn due(freq: &str, cron: &str, last: PrimitiveDateTime, at: PrimitiveDateTime) -> bool {
        let n = get_next_execution(SITE, Some(freq), Some(cron), last, None).unwrap();
        is_event_due(n.next, at)
    }

    #[test]
    fn offset_maintenance_per_site() {
        assert_eq!(maintenance_offset("oracle.localhost"), 38);
        assert_eq!(maintenance_offset("karat.localhost"), 34);
    }

    #[test]
    fn test_daily_job() {
        let last = datetime!(2019-01-01 00:00:00);
        assert!(due("Daily", "", last, datetime!(2019-01-02 00:00:06)));
        assert!(!due("Daily", "", last, datetime!(2019-01-01 00:00:06)));
        assert!(!due("Daily", "", last, datetime!(2019-01-01 23:59:59)));
    }

    #[test]
    fn test_weekly_job() {
        let last = datetime!(2019-01-01 00:00:00);
        assert!(due("Weekly Long", "", last, datetime!(2019-01-06 00:10:01)));
        assert!(!due(
            "Weekly Long",
            "",
            last,
            datetime!(2019-01-02 00:00:06)
        ));
        assert!(!due(
            "Weekly Long",
            "",
            last,
            datetime!(2019-01-05 23:59:59)
        ));
    }

    #[test]
    fn test_monthly_job() {
        let last = datetime!(2019-01-01 00:00:00);
        assert!(due("Monthly", "", last, datetime!(2019-02-01 00:00:01)));
        assert!(!due("Monthly", "", last, datetime!(2019-01-15 00:00:06)));
        assert!(!due("Monthly", "", last, datetime!(2019-01-31 23:59:59)));
    }

    #[test]
    fn test_cron_job() {
        let last = datetime!(2019-01-01 00:00:00);
        let n = get_next_execution(SITE, Some("Cron"), Some("0/10 * * * *"), last, None).unwrap();
        assert_eq!(n.next, datetime!(2019-01-01 00:10:00));
        assert_eq!(n.mutated_cron_format, None);
        assert!(due(
            "Cron",
            "0/10 * * * *",
            last,
            datetime!(2019-01-01 00:10:01)
        ));
        assert!(!due(
            "Cron",
            "0/10 * * * *",
            last,
            datetime!(2019-01-01 00:05:06)
        ));
        assert!(!due(
            "Cron",
            "0/10 * * * *",
            last,
            datetime!(2019-01-01 00:09:59)
        ));
    }

    #[test]
    fn test_maintenance_jobs() {
        let last = datetime!(2019-01-01 23:59:00);
        let n = get_next_execution(SITE, Some("Hourly Maintenance"), None, last, None).unwrap();
        assert!(n.next >= last);
        assert!(last + Duration::hours(1) >= n.next);
        assert_eq!(n.mutated_cron_format.as_deref(), Some("0 * * * *"));
        let again = get_next_execution(
            SITE,
            Some("Hourly Maintenance"),
            Some("0 * * * *"),
            n.next,
            None,
        )
        .unwrap();
        assert_eq!(n.next + Duration::hours(1), again.next);
    }

    #[test]
    fn test_maintenance_jobs_run_at_a_different_time_per_site() {
        let last = datetime!(2019-01-01 00:00:00);
        let erp = get_next_execution(
            "erp.example.com",
            Some("Daily Maintenance"),
            None,
            last,
            None,
        )
        .unwrap();
        let hr = get_next_execution(
            "hr.example.com",
            Some("Daily Maintenance"),
            None,
            last,
            None,
        )
        .unwrap();
        assert_ne!(erp.next, hr.next);
    }

    #[test]
    fn test_cold_start() {
        // `creation` from `set_user_and_timestamp()`; base = creation because `last_execution` is empty.
        let creation = datetime!(2026-12-07 15:00:00);
        let n = get_next_execution(SITE, Some("Daily"), None, creation, None).unwrap();
        assert!(!is_event_due(n.next, datetime!(2026-12-07 11:59:30)));
        assert!(is_event_due(n.next, datetime!(2026-12-08 00:00:30)));
    }

    #[test]
    fn hourly_and_daily_maintenance_asymmetry() {
        // jobs.md 2.5: `oracle.localhost` from creation 2026-12-07 07:49:46.6 -> Hourly Maintenance 08:38,
        // Daily Maintenance 2026-12-08 00:38, Monthly 2027-01-01, Cron 0/5 07:50, All 07:52.
        let c = datetime!(2026-12-07 07:49:46.614779);
        let n = |f: &str, cron: Option<&str>| {
            get_next_execution(SITE, Some(f), cron, c, None)
                .unwrap()
                .next
        };
        assert_eq!(
            n("Hourly Maintenance", Some("")),
            datetime!(2026-12-07 08:38:00)
        );
        assert_eq!(n("Daily Maintenance", None), datetime!(2026-12-08 00:38:00));
        assert_eq!(n("Monthly", None), datetime!(2027-01-01 00:00:00));
        assert_eq!(
            n("Cron", Some("0/5 * * * *")),
            datetime!(2026-12-07 07:50:00)
        );
        assert_eq!(n("All", None), datetime!(2026-12-07 07:52:00));
    }

    #[test]
    fn cron_map_and_scheduler_interval() {
        assert_eq!(all_cron_format(None).unwrap(), "*/4 * * * *");
        assert_eq!(
            all_cron_format(Some(&Json::from(0))).unwrap(),
            "*/4 * * * *"
        );
        assert_eq!(
            all_cron_format(Some(&Json::from(60))).unwrap(),
            "*/1 * * * *"
        );
        assert_eq!(
            all_cron_format(Some(&Json::from(30))).unwrap(),
            "*/0 * * * *"
        );
        assert!(matches!(
            cron_map(Some("Daily"), Some(&Json::from("300"))),
            Err(SjtError::Type(_))
        ));
        assert_eq!(cron_map(Some("Cron"), None).unwrap(), None);
        assert_eq!(
            cron_map(Some("Hourly Long"), None).unwrap().as_deref(),
            Some("0 * * * *")
        );
        // `croniter(None)` and `*/0` (scheduler_interval < 60).
        let base = datetime!(2026-12-07 07:49:46);
        assert_eq!(
            get_next_execution(SITE, Some("Cron"), Some(""), base, None),
            Err(SjtError::NoneCron)
        );
        let e =
            get_next_execution(SITE, Some("All"), None, base, Some(&Json::from(30))).unwrap_err();
        assert!(
            matches!(e, SjtError::Cron(ref c) if c.is_bad_cron()),
            "{e:?}"
        );
    }

    #[test]
    fn queue_and_id() {
        assert_eq!(get_queue_name("Hourly Maintenance"), "long");
        assert_eq!(get_queue_name("Weekly Long"), "long");
        assert_eq!(get_queue_name("Cron"), "default");
        assert_eq!(get_queue_name("All"), "default");
        assert_eq!(rq_job_id("rcqmv46jgm"), "scheduled_job||rcqmv46jgm");
    }

    #[test]
    fn parse_cron_is_cached() {
        let a = parse_cron("R * * * *").unwrap();
        let b = parse_cron("R * * * *").unwrap();
        assert!(Arc::ptr_eq(&a, &b));
        assert!(parse_cron("60 * * * *").is_err());
    }
}
