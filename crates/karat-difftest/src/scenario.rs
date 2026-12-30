//! Schema of the YAML scenarios: the format of SPEC.md appendix C, extended (see `docs/difftest.md`).

use crate::guard::{ApiRoute, api_route};
use crate::mime_norm;
use crate::path::{ExpectPath, Root, Seg};
use crate::template;
use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Milestone when the scenario does not name one.
pub const DEFAULT_MILESTONE: &str = "M1";

/// Built-in variables that are always available in `${...}` templates (with a value per side). `uniq` (M3-D12, H3):
/// unique per scenario execution; in oracle vs Karat the same on both sides (literal), in a self-check different
/// per side and masked as `<UNIQ>`.
pub const BUILTIN_VARS: &[&str] = &[
    "host",
    "origin",
    "user",
    "run_id",
    "uniq",
    template::SMTP_HOST_VAR,
    template::SMTP_PORT_VAR,
];

/// Upper limit of `settle` per `db_check` (M3-D12: ≤ 5,000 ms after a delete).
pub const MAX_SETTLE_MS: u64 = 5_000;

/// Upper limit of the number tolerance [`Step::tolerance`] (M5-D18 h): enough for the pause between the requests of
/// one step (the `Retry-After` TTL goes down by one second every second), small enough not to hide values that are
/// really different (`Retry-After` 3600 vs 60).
pub const MAX_NUM_TOLERANCE: u64 = 60;

/// HTTP methods that a step may use. Desk uses `QUERY` (lifecycle §2.6).
pub const METHODS: &[&str] = &[
    "GET", "POST", "PUT", "PATCH", "DELETE", "QUERY", "OPTIONS", "HEAD",
];

/// One scenario file.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    /// Equals the path relative to the scenario directory, without the extension.
    pub name: String,
    /// User that logs in on both sides before the first step. Empty means Guest.
    #[serde(rename = "as", default)]
    pub as_user: Option<String>,
    /// Milestone that requires this scenario to pass against Karat (default M1).
    #[serde(default)]
    pub milestone: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    /// Headers for all steps; the headers of a step override them.
    #[serde(default)]
    pub headers: IndexMap<String, String>,
    /// Initial variables. Strings in them are rendered per side with the built-in variables and the earlier variables
    /// (`t: "e2e-${uniq}-x"`), so their values can differ between the sides in a self-check.
    #[serde(default)]
    pub vars: IndexMap<String, Value>,
    /// Maximum difference (seconds) between normalized timestamps (default 300).
    #[serde(default)]
    pub ts_tolerance: Option<u64>,
    /// Isolation between scenarios (M3-D12, suite.md 2.3): `shared` (default, option D: a scenario isolates itself
    /// through `${uniq}`) or `reset` (option C: changed tables are restored from the pristine DB before the scenario).
    #[serde(default)]
    pub isolation: Option<Isolation>,
    /// DDL scenario (M5-D5 c, customize.md H-C1/H-C3, docs/m5/plan.md stage S3): its steps change the schema of tables
    /// (Custom Field, Property Setter for column properties, `save_customization`, `reset_to_defaults`, `trim_table`,
    /// `rename_fieldname`). Requires `isolation: reset`; `--check` rejects a DDL step in a scenario without `ddl: true`
    /// ([`step_risks`]). The runner adds the step `dbdiff (schema)` ([`crate::runner::SchemaDiffer`]).
    #[serde(default)]
    pub ddl: bool,
    /// The oracle side that is needed (R0B-3, K-M6-9): `oe` = only an ephemeral oracle (`DIFFTEST_ORACLE_KIND=oe`),
    /// e.g. to create a Server Script (M6-D5). Against the live oracle this scenario is rejected; a run there leaves it
    /// out only with `--without-oe`, and `--list-oe` lists it for the OE lane of CI. Implied by `site: fresh`.
    #[serde(default)]
    pub oracle: Option<OracleNeed>,
    /// Site of the scenario: no value = the site with the KT fixtures (snapshot); `fresh` = a site made by `new-site`
    /// (newsite snapshot, M6-D11). `fresh` always needs an OE and is always `isolation: reset`.
    #[serde(default)]
    pub site: Option<SiteKind>,
    /// Rows planted directly in the DB of **both sides** before the scenario (K-M6-13): data that exists on real sites
    /// but cannot be created through Karat's HTTP (Server Script, S-DOC-12/S-DOC-14). Not a way to replace a feature
    /// that is not ported yet. Only valid with `oracle: oe`/`site: fresh` and `isolation: reset`, and for
    /// [`SEED_TABLES`] ([`seed_problems`]). Planted after the DB reset and before the cache is flushed
    /// ([`crate::dbdiff::insert_seed`]), and restored after the scenario ([`crate::suite::drive`]).
    #[serde(default)]
    pub seed: Vec<SeedRow>,
    /// Regexes of values that may differ between the sides **only in a self-check**, because both sides use the same
    /// counter (series number `KTS-\d{5}`). Matches are mapped to `<Sn>` per side in order of appearance; oracle vs
    /// Karat compares them literally (H4, M3-D12).
    #[serde(default)]
    pub volatile: Vec<String>,
    /// Scenario dbdiff (M3-D13 item 1, H6): `auto` or `{ mode: off, reason|deviation }`. Its behaviour is built in
    /// stage S4; without a value, S4 uses the default per directory (`write/**`: `auto`).
    #[serde(default)]
    pub db_diff: Option<DbDiff>,
    /// Isolation from the full dbdiff of a segment (K-M5-73 b, review G4 G4E-1/G4E-2), an explicit OPT-IN:
    /// `{ isolate: DEV-n, reason: "…" }`. In an oracle vs Karat run with `--full-dbdiff`, for a gated scenario
    /// [`crate::suite::drive`] takes a full dbdiff point right before it (the residue of other scenarios is still
    /// compared), and after it compares the schemas of both DBs and restores both DBs to pristine, so the DB content
    /// residue of this scenario (the difference explained by DEV-n) does not reach the next full dbdiff point.
    /// Validated by [`validate`]: DEV-n exists and is not revoked in docs/deviations.md, the scenario is
    /// `isolation: reset`, it has a step with `deviation: DEV-n` or a `db_diff` with `deviation: DEV-n`, and `reason`
    /// is not empty. The assertions and the dbdiff of the scenario itself do not change.
    #[serde(default)]
    pub full_dbdiff: Option<FullDbdiffSpec>,
    pub steps: Vec<Step>,
}

/// One `seed:` row (see [`Scenario::seed`]).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeedRow {
    /// Full table name (`tabServer Script`), a member of [`SEED_TABLES`].
    pub table: String,
    /// Column → literal value (string, number, or null), exactly the same on both sides.
    pub values: IndexMap<String, Value>,
}

/// Tables in which `seed:` may plant rows (K-M6-13). Adding a table needs an ORCH decision.
pub const SEED_TABLES: &[&str] = &["tabServer Script"];

/// Violations of the `seed:` contract by one scenario (K-M6-13 items 1 and 2; empty = valid or without `seed`).
/// Used by `--check` and repeated by the runner before it writes anything ([`crate::runner::Runner::run`]).
pub fn seed_problems(sc: &Scenario) -> Vec<String> {
    let mut out = Vec::new();
    if sc.seed.is_empty() {
        return out;
    }
    if !sc.needs_oe() {
        out.push(
            "requires `oracle: oe` or `site: fresh` (not allowed on the live oracle)".to_owned(),
        );
    }
    if sc.isolation() != Isolation::Reset {
        out.push("requires `isolation: reset`".to_owned());
    }
    for (i, row) in sc.seed.iter().enumerate() {
        let at = format!("row {} `{}`", i + 1, row.table);
        if !SEED_TABLES.contains(&row.table.as_str()) {
            out.push(format!(
                "{at}: table outside SEED_TABLES ({}); adding a table needs an ORCH decision",
                SEED_TABLES.join(", ")
            ));
        }
        if row.values.is_empty() {
            out.push(format!("{at}: `values` is empty"));
        }
        for (col, v) in &row.values {
            match v {
                Value::Null | Value::Number(_) => {}
                Value::String(s) if !s.contains("${") => {}
                Value::String(_) => out.push(format!(
                    "{at}: `{col}`: the value must be a literal, without `${{…}}` (the same on both sides)"
                )),
                _ => out.push(format!(
                    "{at}: `{col}`: the value must be a string, a number, or null"
                )),
            }
        }
    }
    out
}

/// Value of the scenario's `full_dbdiff` (see [`Scenario::full_dbdiff`]).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FullDbdiffSpec {
    /// Deviation (`DEV-n`) that explains the DB content residue of this scenario.
    pub isolate: String,
    /// Written reason: which difference is left behind and why it cannot be compared narrowly.
    pub reason: String,
}

/// Value of `isolation`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Isolation {
    Shared,
    Reset,
}

/// Value of the scenario's `oracle` (see [`Scenario::oracle`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OracleNeed {
    /// Ephemeral oracle only.
    Oe,
}

/// Value of the scenario's `site` (see [`Scenario::site`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SiteKind {
    /// Fresh site made by `new-site`, without the KT fixtures.
    Fresh,
}

/// Value of `db_diff`: `auto`, or the long form `{ mode, reason, deviation }`.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum DbDiff {
    Mode(DbDiffMode),
    Spec(DbDiffSpec),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DbDiffMode {
    Auto,
    Off,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DbDiffSpec {
    pub mode: DbDiffMode,
    /// Reason for turning dbdiff off (required with `off` without `deviation`).
    #[serde(default)]
    pub reason: Option<String>,
    /// Deviation that explains the difference in DB content (`DEV-n`).
    #[serde(default)]
    pub deviation: Option<String>,
}

impl DbDiff {
    pub fn mode(&self) -> DbDiffMode {
        match self {
            DbDiff::Mode(m) => *m,
            DbDiff::Spec(s) => s.mode,
        }
    }
}

impl Scenario {
    pub fn milestone(&self) -> &str {
        self.milestone.as_deref().unwrap_or(DEFAULT_MILESTONE)
    }

    /// DEV of the opt-in isolation from the full dbdiff (`full_dbdiff.isolate`, K-M5-73 b), when present.
    pub fn full_dbdiff_isolate(&self) -> Option<&str> {
        self.full_dbdiff.as_ref().map(|f| f.isolate.as_str())
    }

    /// Effective `isolation` (default `shared`; `site: fresh` is always `reset`).
    pub fn isolation(&self) -> Isolation {
        if self.is_fresh() {
            return Isolation::Reset;
        }
        self.isolation.unwrap_or(Isolation::Shared)
    }

    /// `site: fresh`.
    pub fn is_fresh(&self) -> bool {
        self.site == Some(SiteKind::Fresh)
    }

    /// This scenario may only be sent to an OE (`oracle: oe`, or implied by `site: fresh`).
    pub fn needs_oe(&self) -> bool {
        self.oracle == Some(OracleNeed::Oe) || self.is_fresh()
    }

    /// Effective user: `as` or `Guest`.
    pub fn user(&self) -> &str {
        self.as_user
            .as_deref()
            .filter(|u| !u.is_empty())
            .unwrap_or("Guest")
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub name: String,
    pub request: Request,
    /// Paths compared after normalization, e.g. `status`, `headers.set-cookie`,
    /// `body.docs[0].name`, `raw`, `cookies`.
    pub expect_same: Vec<String>,
    /// Array paths compared as a multiset (the upstream order is not deterministic).
    /// May use `[*]`.
    #[serde(default)]
    pub unordered: Vec<String>,
    /// Object paths whose key order is not compared (keys from a Python `set`: v2
    /// `fields=["*"]`, `expand`; M2-D11). May use `[*]`, e.g. `body.data[*]`. Not recursive.
    #[serde(default)]
    pub unordered_keys: Vec<String>,
    /// Number tolerance per path (M5-D18 h, `Retry-After` normalization with a tolerance):
    /// `{ headers.retry-after: 5 }`. Number leaves at that path (a string with an ordinary decimal number, or a JSON
    /// number; arrays are compared per element) count as equal when their kind is the same and the difference is `<=`
    /// the tolerance, e.g. the TTL of the key `rl:*` 3600 vs 3599 (`frappe/rate_limiter.py: rate_limit` writes
    /// `Retry-After` = `max(ttl, 1)` at request n+1); 3600 vs 60 is still different. The path must be under one of the
    /// `expect_same` paths; tolerance 1..=[`MAX_NUM_TOLERANCE`]; `raw` does not take part (compare the header, not the
    /// body text). A self-check uses it too.
    #[serde(default)]
    pub tolerance: IndexMap<String, u64>,
    /// Values stored per side for the next steps (`${name}`).
    #[serde(default)]
    pub capture: IndexMap<String, Capture>,
    /// Tables that are dumped from both databases and then compared.
    #[serde(default)]
    pub db_check: Vec<DbCheck>,
    /// Reference to docs/deviations.md when a difference is intended. Forgives all differences of the step (except
    /// `error_shape`), so for an oracle that is not deterministic in one key use `ignore`.
    #[serde(default)]
    pub deviation: Option<String>,
    /// Body keys dropped from both sides (also `raw`, also in a self-check) before the comparison; the rest
    /// of the step stays strict. Every entry refers to a deviation whose row mentions that path (`crate::ignore`).
    #[serde(default)]
    pub ignore: Vec<Ignore>,
    /// Values whose order comes from `os.listdir` (order of the filesystem directory, not Frappe behaviour; K12): the
    /// order is made canonical on both sides (also `raw`, also self-check), the content and the set are still compared
    /// (`crate::listdir`).
    #[serde(default)]
    pub listdir_order: Vec<ListdirOrder>,
    /// Realtime step (H4, M4-D1): the socket.io polling connection of that side is opened as `realtime.as`, the
    /// `subscribe` events are emitted, then the `request` of this step is sent as the trigger; events received within
    /// `within_ms` become the path root `realtime`. The socket client belongs to S4 (`sio::run_step`); its call site is
    /// `runner.rs:run_realtime`.
    #[serde(default)]
    pub realtime: Option<RealtimeStep>,
    /// Emails that this step sends to the SMTP sink of the run; they become the path root `mail` ([`ExpectMail`]).
    #[serde(default)]
    pub expect_mail: Option<ExpectMail>,
    /// Checks of files in the site directory of both sides after the step (H2, `crate::fsdiff`).
    #[serde(default)]
    pub fs_check: Vec<FsCheck>,
    /// Difference in the number of elements of Redis cache keys per side before and after the step ([`RedisCheck`],
    /// G2-fix-c).
    #[serde(default)]
    pub redis_check: Vec<RedisCheck>,
}

/// One `redis_check` entry of a step (K-M5-30 G2-fix-c, request from handoff-s09 section 3): the number of elements
/// of the Redis cache key `<db_name>|<key>` of that side (prefix of
/// `frappe/utils/redis_wrapper.py:RedisWrapper.make_key`, e.g. the queue `insert_queue_for_Error Log` from
/// `frappe/deferred_insert.py:deferred_insert`) is read before and after the step with read-only commands (`LLEN`
/// for a list, `ZCARD` for a zset), and the DIFFERENCES are compared (not the absolute content, because the queue
/// may already hold entries from other scenarios). `${var}` is allowed in `key` (without the captures of this
/// step).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RedisCheck {
    /// Key without the DB prefix, e.g. `insert_queue_for_Error Log`.
    pub key: String,
    /// Kind of the key (default `list`).
    #[serde(default)]
    pub kind: RedisKind,
    /// `same` (default): the differences of both sides are equal; an integer: the difference on both sides is exactly
    /// that number.
    #[serde(default)]
    pub delta: RedisDelta,
}

/// Kinds of `redis_check` keys and their read commands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RedisKind {
    #[default]
    List,
    Zset,
}

impl RedisKind {
    /// Read-only Redis command for the number of elements.
    pub fn command(self) -> &'static str {
        match self {
            RedisKind::List => "LLEN",
            RedisKind::Zset => "ZCARD",
        }
    }
}

/// Absolute limit of a numeric `redis_check` `delta`.
pub const MAX_REDIS_DELTA: i64 = 10_000;

/// Expectation for a `redis_check` difference.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(try_from = "RawRedisDelta")]
pub enum RedisDelta {
    /// Difference on side A = difference on side B.
    #[default]
    Same,
    /// The difference on both sides is exactly `n`.
    Exact(i64),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawRedisDelta {
    Num(i64),
    Text(String),
}

impl TryFrom<RawRedisDelta> for RedisDelta {
    type Error = String;
    fn try_from(v: RawRedisDelta) -> Result<Self, String> {
        match v {
            RawRedisDelta::Num(n) => Ok(RedisDelta::Exact(n)),
            RawRedisDelta::Text(t) if t == "same" => Ok(RedisDelta::Same),
            RawRedisDelta::Text(t) => Err(format!("delta `{t}`: `same` or an integer")),
        }
    }
}

/// Step `realtime: { as, subscribe, expect_events, within_ms }` (H4, M4-D1, docs/m4/acceptance.md 7.1). All
/// strings are rendered per side with the scenario's variables before they are passed to `sio::run_step`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RealtimeStep {
    /// Socket user (a runner login with a jar separate from the scenario user, logged out after the step). Empty: the
    /// scenario user; `Guest`: without a session.
    #[serde(rename = "as", default)]
    pub as_user: Option<String>,
    /// Events emitted in order after CONNECT: the event name and then its arguments, e.g.
    /// `[["doctype_subscribe", "KT Simple"]]`.
    #[serde(default)]
    pub subscribe: Vec<Vec<Value>>,
    /// Names of the events collected after the trigger (other events are ignored), e.g. `[list_update]`.
    #[serde(default)]
    pub expect_events: Vec<String>,
    /// Only events whose arguments, as JSON text, contain all of these strings (captured name `${docname}`, M4-D14).
    #[serde(rename = "match", default)]
    pub matches: Vec<String>,
    /// How long events are collected after the response of the trigger (ms, 1..=[`MAX_REALTIME_MS`]; default
    /// [`DEFAULT_REALTIME_MS`]).
    #[serde(default)]
    pub within_ms: Option<u64>,
    /// Names of events that must arrive (and pass the `expect_events`/`match` filter) on **every** side within
    /// `within_ms`; otherwise the step is FAIL on that side, whatever the comparison between the sides gives (review G1
    /// B-1: `[]` vs `[]` because the subscribe failed or `match` is wrong must not pass). Must be a subset of
    /// `expect_events` when that list is given.
    #[serde(default)]
    pub require: Vec<String>,
    /// Negative step: no event may pass the filter on any side during the whole of `within_ms` (review G1
    /// B-1). Cannot be combined with `require`.
    #[serde(default)]
    pub expect_none: bool,
    /// Negative part of a positive step (K-G3-7, request R2 of handoff-s15.md): names of events that **must not**
    /// arrive (pass the `expect_events`/`match` filter) on any side during the whole of `within_ms`. Must come with
    /// `require` (the positive part), is a subset of `expect_events` when that list is given, does not overlap
    /// `require`, and `within_ms` ≥ [`crate::sio::DEFAULT_QUIET_MS`] as with `expect_none`. A step with `forbid` does
    /// not stop early (`sio::observe`), so a forbidden event that arrives late inside the window is still detected. The
    /// ban is checked from the CONNECT ack on (before the first subscribe emit), not only after the trigger (review G4
    /// C-1): events such as `doc_viewers` arise from `doc_open`/`doc_close` in the subscribe phase
    /// (`realtime/handlers.js: notify_subscribed_doc_users`). `require` and the comparison between the sides still
    /// cover the events after the trigger.
    #[serde(default)]
    pub forbid: Vec<String>,
    /// Minimum number of events per name (≥ 2; a name in `require`) that must arrive on **every** side within
    /// `within_ms`. Collecting does not stop early before all of them have arrived (`sio::observe`): a job that
    /// publishes several events can pause longer than [`crate::sio::DEFAULT_QUIET_MS`] between them.
    #[serde(default)]
    pub count: IndexMap<String, usize>,
}

/// Step `expect_mail: { count, settle_ms? }` (docs/difftest.md): after the response, the runner waits until the job
/// queues of both sides are empty, and every side must send exactly `count` emails. An email that arrives after the
/// step and that no other step expects fails the scenario. Only with `isolation: reset`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpectMail {
    pub count: usize,
    /// Limit on waiting for the job queue and the emails (default [`DEFAULT_MAIL_MS`]).
    #[serde(default = "default_mail_ms")]
    pub settle_ms: u64,
}

/// Default of `expect_mail.settle_ms`.
pub const DEFAULT_MAIL_MS: u64 = 5_000;
/// Upper limit of `expect_mail.settle_ms`.
pub const MAX_MAIL_MS: u64 = 15_000;

fn default_mail_ms() -> u64 {
    DEFAULT_MAIL_MS
}

/// Default of `realtime.within_ms`.
pub const DEFAULT_REALTIME_MS: u64 = 2_000;
/// Upper limit of `realtime.within_ms`.
pub const MAX_REALTIME_MS: u64 = 15_000;

impl RealtimeStep {
    /// Effective `within_ms`.
    pub fn within(&self) -> std::time::Duration {
        std::time::Duration::from_millis(self.within_ms.unwrap_or(DEFAULT_REALTIME_MS))
    }
}

/// One entry of `fs_check: [{ path, sha256?, absent? }]` (H2): a file relative to the site directory
/// (`private/files/${f}`). Both sides must be equal (exists/does not exist, sha256); `sha256` also requires a
/// specific content, `absent: true` requires that the file does not exist on either side.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FsCheck {
    pub path: String,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub absent: bool,
}

/// `multipart/form-data` body (H1): the `files` parts and then `fields`, like Desk (`FileUploader.vue:upload_file`;
/// `fields_first: true` reverses this), string field values as they are and others as JSON, with a deterministic
/// boundary (`crate::multipart`).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Multipart {
    #[serde(default)]
    pub fields: IndexMap<String, Value>,
    #[serde(default)]
    pub files: Vec<MultipartFile>,
    #[serde(default)]
    pub fields_first: bool,
}

/// One multipart file part. `content` is rendered as a template (`${uniq}`); `content_hex` is for binary content
/// (PNG).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MultipartFile {
    pub field: String,
    pub filename: String,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub content_hex: Option<String>,
    #[serde(default)]
    pub content_type: Option<String>,
}

/// One `listdir_order` entry: `{ path: "body.docs[0].__templates", form: keys, source: "desk/form/meta.py:…" }`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListdirOrder {
    /// Path rooted at `body` (`[*]` is allowed).
    pub path: String,
    /// `keys` (object) or `js_templates` (the `script` string of a page).
    pub form: crate::listdir::Form,
    /// Upstream function that uses `os.listdir` for this value (`path:function`).
    pub source: String,
}

/// One `ignore` entry: `{ path: body.data.links[*].added, deviation: DEV-22 }`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ignore {
    /// Path rooted at `body` that ends in an object key; `[*]` is allowed.
    pub path: String,
    /// The docs/deviations.md row that explains why the oracle is not deterministic and mentions `` `path` ``.
    pub deviation: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub method: String,
    pub path: String,
    #[serde(default)]
    pub headers: IndexMap<String, String>,
    /// Query string, encoded like `encodeURIComponent` (space `%20`).
    #[serde(default)]
    pub query: Option<Value>,
    /// Body JSON (`Content-Type: application/json`).
    #[serde(default)]
    pub json: Option<Value>,
    /// Form body like `URLSearchParams` (space `+`). Object/array values go through `JSON.stringify`.
    #[serde(default)]
    pub form: Option<Value>,
    /// Raw body; `Content-Type` is given through `headers`.
    #[serde(default)]
    pub body: Option<String>,
    /// Body `multipart/form-data` (H1).
    #[serde(default)]
    pub multipart: Option<Multipart>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Capture {
    Path(String),
    Spec(CaptureSpec),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaptureSpec {
    pub path: String,
    /// Regex over the value (string). Group 1 when it exists, otherwise the whole match.
    #[serde(default)]
    pub regex: Option<String>,
    /// Secret value: every occurrence in the responses is replaced with `<NAME>`.
    #[serde(default)]
    pub secret: Option<String>,
}

impl Capture {
    pub fn path(&self) -> &str {
        match self {
            Capture::Path(p) => p,
            Capture::Spec(s) => &s.path,
        }
    }
    pub fn regex(&self) -> Option<&str> {
        match self {
            Capture::Path(_) => None,
            Capture::Spec(s) => s.regex.as_deref(),
        }
    }
    pub fn secret(&self) -> Option<&str> {
        match self {
            Capture::Path(_) => None,
            Capture::Spec(s) => s.secret.as_deref(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum DbCheck {
    Table(String),
    Spec(DbCheckSpec),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DbCheckSpec {
    pub table: String,
    /// `WHERE` clause (SQL as is, may use `${var}` per side).
    #[serde(default, rename = "where")]
    pub where_clause: Option<String>,
    /// Only these columns (e.g. columns that this step really writes, without `last_ip`/`last_active`, which
    /// differ between deployments). Empty = all columns.
    #[serde(default)]
    pub columns: Option<Vec<String>>,
    /// Time limit (ms, 1..=[`MAX_SETTLE_MS`]) for the oracle's asynchronous writes (the `delete_dynamic_links` job in
    /// an RQ worker after the commit, gaps V12): the runner waits until the oracle job queue is idle, then repeats the
    /// dump until both sides are equal or the time is used up (H5).
    #[serde(default)]
    pub settle: Option<u64>,
    /// Columns with Fernet tokens (`__Auth.password`) that are decrypted with the site's `encryption_key` before the
    /// comparison (H7, M3-D17): the tokens are random per side, the plaintexts are compared.
    #[serde(default)]
    pub decrypt: Vec<String>,
}

impl DbCheck {
    pub fn table(&self) -> &str {
        match self {
            DbCheck::Table(t) => t,
            DbCheck::Spec(s) => &s.table,
        }
    }
    pub fn settle(&self) -> Option<u64> {
        match self {
            DbCheck::Table(_) => None,
            DbCheck::Spec(s) => s.settle,
        }
    }
    pub fn decrypt(&self) -> &[String] {
        match self {
            DbCheck::Table(_) => &[],
            DbCheck::Spec(s) => &s.decrypt,
        }
    }
    pub fn where_clause(&self) -> Option<&str> {
        match self {
            DbCheck::Table(_) => None,
            DbCheck::Spec(s) => s.where_clause.as_deref(),
        }
    }
    pub fn columns(&self) -> Option<&[String]> {
        match self {
            DbCheck::Table(_) => None,
            DbCheck::Spec(s) => s.columns.as_deref(),
        }
    }
}

/// Start of a scenario file made by the generator (`karat-difftest gen`, docs/m2/infra.md 7.4).
pub const GENERATED_MARK: &str = "# GENERATED";

/// A scenario with its location.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub path: PathBuf,
    /// Path relative to the root without the extension, separator `/`.
    pub rel: String,
    pub scenario: Scenario,
    /// The file starts with [`GENERATED_MARK`] (generated, not handwritten; plan M2 U5).
    pub generated: bool,
}

/// Failure to load a scenario.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("failed to walk the scenario directory: {0}")]
    Walk(#[from] walkdir::Error),
    #[error("failed to read {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("invalid scenario {path}: {source}")]
    Yaml {
        path: PathBuf,
        source: serde_yaml_ng::Error,
    },
}

/// Subdirectory of `root` with property test specifications (`property/filters.yaml`, M2-D15), not scenarios.
pub const PROPERTY_DIR: &str = "property";

/// Loads all `*.yaml`/`*.yml` under `root` (except [`PROPERTY_DIR`]), sorted by path.
pub fn load_all(root: &Path) -> Result<Vec<Loaded>, LoadError> {
    let mut files: Vec<PathBuf> = walkdir::WalkDir::new(root)
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(|e| e.into_path())
        .filter(|p| matches!(p.extension().and_then(|e| e.to_str()), Some("yaml" | "yml")))
        .filter(|p| {
            !p.strip_prefix(root)
                .is_ok_and(|r| r.starts_with(PROPERTY_DIR))
        })
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let text = std::fs::read_to_string(&path).map_err(|source| LoadError::Io {
                path: path.clone(),
                source,
            })?;
            let scenario: Scenario =
                serde_yaml_ng::from_str(&text).map_err(|source| LoadError::Yaml {
                    path: path.clone(),
                    source,
                })?;
            let rel = rel_name(root, &path);
            Ok(Loaded {
                path,
                rel,
                scenario,
                generated: text.starts_with(GENERATED_MARK),
            })
        })
        .collect()
}

fn rel_name(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path).with_extension("");
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// Default passwords of the test users (CLAUDE.md). `ADMIN_PASSWORD` and `DIFFTEST_USER_PASSWORD`
/// override them.
pub fn default_password(user: &str) -> Option<String> {
    match user {
        "Administrator" => {
            Some(std::env::var("ADMIN_PASSWORD").unwrap_or_else(|_| "admin".to_owned()))
        }
        "user_limited@example.com" | "user_perm@example.com" | "user_website@example.com" => Some(
            std::env::var("DIFFTEST_USER_PASSWORD").unwrap_or_else(|_| "Karat#Test1".to_owned()),
        ),
        _ => None,
    }
}

/// Validation context of `--check`.
#[derive(Debug, Default)]
pub struct ValidateCtx {
    /// Content of `docs/deviations.md`; `None` means that `deviation` references cannot be checked.
    pub deviations_doc: Option<String>,
}

/// Checks all scenarios; returns the list of problems (empty means valid).
pub fn validate(all: &[Loaded], ctx: &ValidateCtx) -> Vec<String> {
    let mut errors: Vec<String> = RISK_DOCTYPES.as_ref().err().cloned().into_iter().collect();
    for l in all {
        for e in validate_one(l, ctx) {
            errors.push(format!("{}: {e}", l.path.display()));
        }
    }
    errors
}

fn validate_one(l: &Loaded, ctx: &ValidateCtx) -> Vec<String> {
    let sc = &l.scenario;
    let mut errs = Vec::new();
    if sc.name != l.rel {
        errs.push(format!(
            "name `{}` must equal the relative path `{}`",
            sc.name, l.rel
        ));
    }
    if !is_milestone(sc.milestone()) {
        errs.push(format!(
            "invalid milestone `{}` (format M<n>)",
            sc.milestone()
        ));
    }
    if sc.user() != "Guest" && default_password(sc.user()).is_none() {
        errs.push(format!("unknown user `{}` (password not known)", sc.user()));
    }
    if sc.ts_tolerance == Some(0) {
        errs.push("ts_tolerance must be > 0".to_owned());
    }
    if sc.steps.is_empty() {
        errs.push("scenario without steps".to_owned());
    }
    let mut defined: HashSet<String> = BUILTIN_VARS.iter().map(|s| (*s).to_owned()).collect();
    // `vars` are rendered in order per side: they may refer to built-in variables and earlier variables.
    for (name, value) in &sc.vars {
        if BUILTIN_VARS.contains(&name.as_str()) {
            errs.push(format!(
                "vars.{name}: built-in variable name ({})",
                BUILTIN_VARS.join(", ")
            ));
        }
        let mut names = Vec::new();
        template::vars_in_value(value, &mut names);
        for n in names {
            if !defined.contains(&n) {
                errs.push(format!("vars.{name}: variable `${{{n}}}` is not defined"));
            }
        }
        defined.insert(name.clone());
    }
    validate_m3_schema(l, ctx, &mut errs);
    validate_full_dbdiff(l, ctx, &mut errs);
    validate_risks(l, &mut errs);
    validate_oracle_need(l, &mut errs);
    errs.extend(sink_literals(sc));
    errs.extend(seed_problems(sc).into_iter().map(|p| format!("seed: {p}")));
    for (name, value) in &sc.headers {
        check_vars(&format!("headers.{name}"), value, &defined, &mut errs);
    }
    let mut step_names = HashSet::new();
    for (i, st) in sc.steps.iter().enumerate() {
        let at = format!("step {} `{}`", i + 1, st.name);
        if !step_names.insert(st.name.as_str()) {
            errs.push(format!("{at}: duplicate step name"));
        }
        validate_request(&at, &st.request, &defined, &mut errs);
        if st.expect_same.is_empty() {
            errs.push(format!("{at}: expect_same is empty"));
        }
        validate_paths(&at, st, &mut errs);
        for (name, cap) in &st.capture {
            match ExpectPath::parse(cap.path()) {
                Err(e) => errs.push(format!("{at}: capture `{name}`: {e}")),
                Ok(p) if p.has_wildcard() => errs.push(format!(
                    "{at}: capture `{name}`: `[*]` is only for unordered/unordered_keys"
                )),
                Ok(p) if is_head(st) && p.root.is_body() => {
                    errs.push(format!("{at}: capture `{name}`: a HEAD step has no body"))
                }
                Ok(_) => {}
            }
            if let Some(re) = cap.regex()
                && let Err(e) = regex::Regex::new(re)
            {
                errs.push(format!("{at}: capture `{name}`: regex: {e}"));
            }
            if let Some(s) = cap.secret()
                && (s.is_empty() || !s.bytes().all(|b| b.is_ascii_uppercase() || b == b'_'))
            {
                errs.push(format!(
                    "{at}: capture `{name}`: secret must be uppercase, e.g. CSRF"
                ));
            }
        }
        validate_realtime(&at, st, &defined, &mut errs);
        validate_expect_mail(&at, sc, st, &mut errs);
        // `redis_check` is read before the request, so it must not use captures of this step.
        validate_redis_check(&at, st, &defined, &mut errs);
        // `capture` is taken before `db_check` and `fs_check` (runner), so both may use its captures.
        defined.extend(st.capture.keys().cloned());
        validate_fs_check(&at, st, &defined, &mut errs);
        for db in &st.db_check {
            if !is_table_name(db.table()) {
                errs.push(format!(
                    "{at}: db_check: table name `{}` is invalid",
                    db.table()
                ));
            }
            if let Some(w) = db.where_clause() {
                check_vars(&format!("{at}: db_check where"), w, &defined, &mut errs);
            }
            validate_db_check_m3(&at, db, &mut errs);
        }
        validate_deviation(&at, st, ctx, &mut errs);
        validate_ignore(&at, st, ctx, &mut errs);
        validate_listdir(&at, st, &mut errs);
    }
    errs
}

/// Directory prefix of the M3 write scenarios (M3-D12).
const WRITE_DIR: &str = "write/";
/// Delete scenarios: every `db_check` requires `settle` (the oracle's `delete_dynamic_links` job is asynchronous,
/// gaps V12).
const DELETE_DIR: &str = "write/delete/";

/// M3 scenario schema (S3): `volatile`, `db_diff`, the write data rules of `write/**` (M3-D12, H14), and the
/// mandatory `settle` in `write/delete/**`.
fn validate_m3_schema(l: &Loaded, ctx: &ValidateCtx, errs: &mut Vec<String>) {
    let sc = &l.scenario;
    let mut seen = HashSet::new();
    for re in &sc.volatile {
        if !seen.insert(re.as_str()) {
            errs.push(format!("duplicate volatile `{re}`"));
        }
        match regex::Regex::new(re) {
            Err(e) => errs.push(format!("volatile `{re}`: regex: {e}")),
            Ok(r) if r.is_match("") => {
                errs.push(format!("volatile `{re}`: regex matches the empty string"))
            }
            Ok(_) => {}
        }
    }
    match &sc.db_diff {
        None | Some(DbDiff::Mode(DbDiffMode::Auto)) => {}
        Some(DbDiff::Mode(DbDiffMode::Off)) => errs.push(
            "db_diff `off` must have the form { mode: off, reason: \"…\" } or { mode: off, deviation: DEV-n }"
                .to_owned(),
        ),
        Some(DbDiff::Spec(s)) => {
            let reason = s.reason.as_deref().map(str::trim).filter(|r| !r.is_empty());
            match s.mode {
                DbDiffMode::Auto if s.reason.is_some() || s.deviation.is_some() => errs.push(
                    "db_diff: reason/deviation are only for mode off".to_owned(),
                ),
                DbDiffMode::Off if reason.is_none() && s.deviation.is_none() => errs.push(
                    "db_diff off requires reason (not empty) or deviation".to_owned(),
                ),
                _ => {}
            }
            if let Some(dev) = &s.deviation {
                check_dev_ref("db_diff", dev, ctx, errs);
            }
        }
    }
    if l.rel.starts_with(WRITE_DIR) {
        let mut bad = Vec::new();
        for (name, v) in &sc.vars {
            e2e_without_uniq(&format!("vars.{name}"), v, &mut bad);
        }
        for (i, st) in sc.steps.iter().enumerate() {
            let at = format!("step {} `{}`", i + 1, st.name);
            let r = &st.request;
            e2e_without_uniq(
                &format!("{at}: path"),
                &Value::String(r.path.clone()),
                &mut bad,
            );
            for (label, v) in [("query", &r.query), ("json", &r.json), ("form", &r.form)] {
                if let Some(v) = v {
                    e2e_without_uniq(&format!("{at}: {label}"), v, &mut bad);
                }
            }
            if let Some(b) = &r.body {
                e2e_without_uniq(&format!("{at}: body"), &Value::String(b.clone()), &mut bad);
            }
            if let Some(m) = &r.multipart {
                for (name, v) in &m.fields {
                    e2e_without_uniq(&format!("{at}: multipart.fields.{name}"), v, &mut bad);
                }
                for (fi, f) in m.files.iter().enumerate() {
                    let texts = [Some(&f.filename), f.content.as_ref()];
                    for t in texts.into_iter().flatten() {
                        e2e_without_uniq(
                            &format!("{at}: multipart.files[{fi}]"),
                            &Value::String(t.clone()),
                            &mut bad,
                        );
                    }
                }
            }
        }
        for (at, s) in bad {
            errs.push(format!(
                "{at}: `{s}`: e2e data in write/** must contain `${{uniq}}` (M3-D12, docs/difftest.md \"Data tulis\")"
            ));
        }
    }
    if l.rel.starts_with(DELETE_DIR) {
        for (i, st) in sc.steps.iter().enumerate() {
            for db in st.db_check.iter().filter(|d| d.settle().is_none()) {
                errs.push(format!(
                    "step {} `{}`: db_check {}: write/delete/** requires `settle` (asynchronous oracle jobs)",
                    i + 1,
                    st.name,
                    db.table()
                ));
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Risky steps (M5-D5 c, customize.md H-C3, docs/m5/plan.md stage S3)
// ---------------------------------------------------------------------------------------------------------------

/// First milestone that is subject to the rule on risky steps in `shared` scenarios (M5-D5 c). Earlier scenarios
/// are recorded as legacy by [`risk_legacy`] (the pattern of `guard::DENY_FROM_MILESTONE`), not rejected.
pub const RISK_FROM_MILESTONE: u32 = 5;

/// One risky step: `ddl` = changes the schema of a table (requires `ddl: true`), otherwise only allowed in
/// `isolation: reset` or a gate window (M5-D5 c).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Risk {
    pub ddl: bool,
    /// Allowed in `isolation: shared` of the `app` lane ([`app_ddl`]): DDL and Customize Form writes, whose only
    /// results are Custom Field and Property Setter.
    app: bool,
    pub what: String,
}

/// Committed DocType lists, one per line (docs/m6/interfaces.md section 14): writes that are only allowed in
/// `reset` scenarios (M5-D5 b/c) and writes that are always DDL (H-C3).
const RESET_ONLY_DOCTYPES: &str = include_str!("../data/reset-only-doctypes.txt");
const DDL_DOCTYPES: &str = include_str!("../data/ddl-doctypes.txt");

type DoctypeSet = std::collections::BTreeSet<&'static str>;

/// DocType lists of the risky steps, already checked.
#[derive(Debug, Default, PartialEq, Eq)]
struct RiskDoctypes {
    reset_only: DoctypeSet,
    ddl: DoctypeSet,
}

/// Parses one DocType list. Duplicates, wrong order, spaces at the edges, and an empty list are rejected: a
/// misspelled line turns off the guard [`step_risks`] without any other symptom.
fn parse_doctype_list(file: &str, text: &'static str) -> Result<DoctypeSet, String> {
    let mut out = DoctypeSet::new();
    for (i, line) in text.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let at = format!("data/{file}:{}: `{line}`", i + 1);
        if line.trim() != line || line.contains(['#', '\t']) {
            return Err(format!(
                "{at}: one DocType per line without spaces at the edges; comments are only lines that start with `#`"
            ));
        }
        if out.contains(line) {
            return Err(format!("{at}: duplicate"));
        }
        if out.last().is_some_and(|prev| *prev > line) {
            return Err(format!("{at}: not sorted"));
        }
        out.insert(line);
    }
    if out.is_empty() {
        return Err(format!("data/{file}: DocType list is empty"));
    }
    Ok(out)
}

fn parse_risk_doctypes(
    reset_only: &'static str,
    ddl: &'static str,
) -> Result<RiskDoctypes, String> {
    let sets = RiskDoctypes {
        reset_only: parse_doctype_list("reset-only-doctypes.txt", reset_only)?,
        ddl: parse_doctype_list("ddl-doctypes.txt", ddl)?,
    };
    if let Some(dt) = sets.reset_only.intersection(&sets.ddl).next() {
        return Err(format!(
            "data/reset-only-doctypes.txt: `{dt}` is also in ddl-doctypes.txt (DDL already requires a reset)"
        ));
    }
    Ok(sets)
}

/// The committed lists. A broken list fails [`validate`] (and therefore `--check` and every run).
static RISK_DOCTYPES: std::sync::LazyLock<Result<RiskDoctypes, String>> =
    std::sync::LazyLock::new(|| parse_risk_doctypes(RESET_ONLY_DOCTYPES, DDL_DOCTYPES));

/// Counter stores that are written directly (not through naming, which `guard::deny_check` guards):
/// `tabDocument Naming Rule.counter`, and `document_naming_settings.py: DocumentNamingSettings.update_series_start`
/// (`tabSeries.current`). Only allowed in `reset`: the runtime counter guard (M4-D21 c) only sees it after it has
/// happened.
const COUNTER_DOCTYPES: &[&str] = &["Document Naming Rule"];
const COUNTER_DOC_METHODS: &[&str] = &["update_series_start"];

/// Property Setter properties that change a column (`database/schema.py: DbColumn.build_for_alter_table`:
/// type, length, precision, default, unique, index, `not_nullable`). A Property Setter without a readable property
/// (delete, `set_value` of another column) counts as DDL.
const DDL_PROPERTIES: &[&str] = &[
    "fieldtype",
    "length",
    "precision",
    "default",
    "unique",
    "search_index",
    "not_nullable",
];

/// Customize Form document methods that run DDL (`customize_form.py: CustomizeForm.save_customization`,
/// `reset_to_defaults`, `trim_table`).
const DDL_DOC_METHODS: &[&str] = &["save_customization", "reset_to_defaults", "trim_table"];

/// Method whitelist (path `/api/method/<dotted>`) DDL: `custom_field.py: rename_fieldname`.
const DDL_METHODS: &[&str] = &["frappe.custom.doctype.custom_field.custom_field.rename_fieldname"];

/// Whitelisted methods that are only allowed in `reset` (M5-D5 c), with their upstream paths.
const RESET_ONLY_METHODS: &[&str] = &[
    // `core/page/permission_manager/permission_manager.py: add/update/remove/reset` (reading is still allowed).
    "frappe.core.page.permission_manager.permission_manager.add",
    "frappe.core.page.permission_manager.permission_manager.update",
    "frappe.core.page.permission_manager.permission_manager.remove",
    "frappe.core.page.permission_manager.permission_manager.reset",
    // `utils/scheduler.py: activate_scheduler`; `scheduled_job_type.py: execute_event/skip_next_execution`.
    "frappe.utils.scheduler.activate_scheduler",
    "frappe.core.doctype.scheduled_job_type.scheduled_job_type.execute_event",
    "frappe.core.doctype.scheduled_job_type.scheduled_job_type.skip_next_execution",
    // `error_log.py: clear_error_logs` (TRUNCATE).
    "frappe.core.doctype.error_log.error_log.clear_error_logs",
    // `notification_log.py: mark_all_as_read/mark_as_read`; `notification_settings.py: set_seen_value`.
    "frappe.desk.doctype.notification_log.notification_log.mark_all_as_read",
    "frappe.desk.doctype.notification_log.notification_log.mark_as_read",
    "frappe.desk.doctype.notification_settings.notification_settings.set_seen_value",
    // `user.py: clear_session/switch_theme/update_password/change_password/reset_password/bulk_*_roles`.
    "frappe.core.doctype.user.user.clear_session",
    "frappe.core.doctype.user.user.switch_theme",
    "frappe.core.doctype.user.user.update_password",
    "frappe.core.doctype.user.user.change_password",
    "frappe.core.doctype.user.user.reset_password",
    "frappe.core.doctype.user.user.bulk_add_roles",
    "frappe.core.doctype.user.user.bulk_remove_roles",
    // `session_default_settings.py: set_session_default_values/clear_session_defaults`.
    "frappe.core.doctype.session_default_settings.session_default_settings.set_session_default_values",
];

/// Methods with `@frappe.whitelist(methods=["POST"])`: a request other than POST is rejected with 403 before the
/// method runs (`frappe/handler.py: is_valid_http_method`), so only POST is risky.
const POST_ONLY_METHODS: &[&str] = &[
    "frappe.core.doctype.user.user.update_password",
    "frappe.core.doctype.user.user.change_password",
    "frappe.core.doctype.user.user.reset_password",
    "frappe.core.doctype.user.user.bulk_add_roles",
    "frappe.core.doctype.user.user.bulk_remove_roles",
    "frappe.custom.doctype.custom_field.custom_field.rename_fieldname",
];

/// Methods `tag.py: add_tag/add_tags`: create a new Tag when it does not exist yet (`DocTags.add`,
/// `frappe.get_doc("Tag")`).
const TAG_METHODS: &[&str] = &[
    "frappe.desk.doctype.tag.tag.add_tag",
    "frappe.desk.doctype.tag.tag.add_tags",
];

/// Fixture users whose first login writes a seed (M4-D4 g `user_nosettings`; v5 `user_lockout`, M5-D5 c).
const RESET_ONLY_USERS: &[&str] = &["user_nosettings@example.com", "user_lockout@example.com"];

/// Request argument named `key` from `json`, `form`, `query`, `multipart`, or a raw JSON body.
pub(crate) fn request_arg(req: &Request, key: &str) -> Option<Value> {
    for src in [&req.json, &req.form, &req.query] {
        if let Some(Value::Object(m)) = src
            && let Some(v) = m.get(key)
        {
            return Some(v.clone());
        }
    }
    if let Some(m) = &req.multipart
        && let Some(v) = m.fields.get(key)
    {
        return Some(v.clone());
    }
    match req.body.as_deref().map(serde_json::from_str::<Value>) {
        Some(Ok(Value::Object(m))) => m.get(key).cloned(),
        _ => None,
    }
}

/// Documents in the argument `doc`/`docs` (object, array, or JSON string). A string that is not complete JSON (a
/// template in the position of a number) is read with the regexes `"doctype": "…"` and `"property": "…"`.
fn arg_docs(v: Option<Value>) -> Vec<serde_json::Map<String, Value>> {
    let v = match v {
        Some(Value::String(s)) => match serde_json::from_str::<Value>(&s) {
            Ok(parsed) => parsed,
            Err(_) => {
                let grab = |key: &str| {
                    regex::Regex::new(&format!(r#""{key}"\s*:\s*"([^"\\]+)""#))
                        .ok()
                        .and_then(|re| re.captures(&s))
                        .and_then(|c| c.get(1).map(|m| m.as_str().to_owned()))
                };
                let mut m = serde_json::Map::new();
                for key in ["doctype", "property"] {
                    if let Some(val) = grab(key) {
                        m.insert(key.to_owned(), Value::String(val));
                    }
                }
                return if m.is_empty() { Vec::new() } else { vec![m] };
            }
        },
        Some(v) => v,
        None => return Vec::new(),
    };
    let docs = match v {
        Value::Array(a) => a,
        o => vec![o],
    };
    docs.into_iter()
        .filter_map(|d| match d {
            Value::Object(m) => Some(m),
            _ => None,
        })
        .collect()
}

fn str_of(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) => Some(s.clone()),
        _ => None,
    }
}

/// Document writes of one request: `(DocType, Property Setter property when readable, form)`. Recognized forms
/// ([`api_route`]: `/api`, `/api/v1`, `/api/v2`, and `cmd`): `resource/<DT>[/<name>]` and
/// `document/<DT>[/<name>[/method/<m>]]` other than GET/HEAD,
/// `frappe.client.{insert,insert_many,save,set_value,delete,rename_doc,submit,cancel,bulk_update}`
/// (`frappe/client.py`), `frappe.desk.form.save.{savedocs,cancel}`, `frappe.desk.reportview.delete_items`, and
/// `run_doc_method` (`frappe/handler.py: run_doc_method`, `dt` or `docs`; `frappe/api/v2.py: run_doc_method`,
/// `document`).
fn doc_writes(req: &Request) -> Vec<(String, Option<String>, String)> {
    let method = req.method.to_ascii_uppercase();
    let mut out = Vec::new();
    let called = match api_route(req, &req.path) {
        Some(ApiRoute::Method(m)) => m,
        Some(ApiRoute::Doc { base, doctype, .. }) => {
            if !matches!(method.as_str(), "GET" | "HEAD" | "OPTIONS") {
                let prop = str_of(request_arg(req, "property").as_ref());
                let form = format!("{method} {base}/{doctype}");
                out.push((doctype, prop, form));
            }
            return out;
        }
        None => return out,
    };
    let called = called.as_str();
    let from_docs = |v: Option<Value>, form: &str, out: &mut Vec<_>| {
        for d in arg_docs(v) {
            if let Some(dt) = str_of(d.get("doctype")) {
                out.push((dt, str_of(d.get("property")), form.to_owned()));
            }
        }
    };
    match called {
        "frappe.client.insert" | "frappe.client.save" | "frappe.desk.form.save.savedocs" => {
            from_docs(request_arg(req, "doc"), called, &mut out);
        }
        "frappe.client.insert_many" | "frappe.client.bulk_update" => {
            from_docs(request_arg(req, "docs"), called, &mut out);
        }
        "frappe.client.set_value"
        | "frappe.client.delete"
        | "frappe.client.rename_doc"
        | "frappe.client.submit"
        | "frappe.client.cancel"
        | "frappe.desk.form.save.cancel"
        | "frappe.desk.reportview.delete_items" => {
            if let Some(dt) = str_of(request_arg(req, "doctype").as_ref()) {
                let prop = (dt == "Property Setter" && called == "frappe.client.set_value")
                    .then(|| str_of(request_arg(req, "fieldname").as_ref()))
                    .flatten()
                    .filter(|f| f == "property")
                    .and_then(|_| str_of(request_arg(req, "value").as_ref()));
                out.push((dt, prop, called.to_owned()));
            }
            if called == "frappe.client.submit" || called == "frappe.client.cancel" {
                from_docs(request_arg(req, "doc"), called, &mut out);
            }
        }
        "run_doc_method" => {
            if let Some(dt) = str_of(request_arg(req, "dt").as_ref()) {
                out.push((dt, None, called.to_owned()));
            }
            from_docs(request_arg(req, "docs"), called, &mut out);
            from_docs(request_arg(req, "document"), called, &mut out);
        }
        _ => {}
    }
    out
}

/// Document methods that the request calls: `run_doc_method` (`method`), `/api/v2/document/<DT>/<n>/method/<m>`,
/// and v1 `/api[/v1]/resource/<DT>/<n>?run_method=<m>`.
fn doc_method(req: &Request) -> Option<String> {
    match api_route(req, &req.path)? {
        ApiRoute::Doc {
            method: Some(m), ..
        } => Some(m),
        ApiRoute::Method(called) if called == "run_doc_method" => {
            str_of(request_arg(req, "method").as_ref())
        }
        ApiRoute::Doc {
            base: "/api/resource",
            ..
        } => str_of(request_arg(req, "run_method").as_ref()).or_else(|| {
            req.path.split_once('?').and_then(|(_, q)| {
                q.split('&')
                    .find_map(|kv| kv.strip_prefix("run_method="))
                    .map(crate::guard::percent_decode)
            })
        }),
        _ => None,
    }
}

/// Whitelisted methods that the request calls. `/api/v2/method/<DocType>/<m>` is expanded to the path of its
/// controller module (`frappe/api/v2.py: handle_rpc_call`, `load_doctype_module`) when the method is in the list of
/// risky ones.
fn called_method(req: &Request) -> Option<String> {
    let ApiRoute::Method(called) = api_route(req, &req.path)? else {
        return None;
    };
    let Some((doctype, m)) = called.split_once('/') else {
        return Some(called);
    };
    let dt = doctype.replace([' ', '-'], "_").to_lowercase();
    let tail = format!(".doctype.{dt}.{dt}.{m}");
    [
        DDL_METHODS,
        RESET_ONLY_METHODS,
        TAG_METHODS,
        &[PREPARED_REPORT_METHOD],
    ]
    .concat()
    .into_iter()
    .find(|known| known.ends_with(&tail))
    .map(str::to_owned)
    .or(Some(called))
}

/// Risky steps (M5-D5 c, H-C3): DDL and writes that are only allowed in `isolation: reset` or a gate window. A
/// static check of the request (path and arguments); `${var}` is not filled in, so a form that cannot be read is
/// not reported (the runtime counter and seed guards M5-D21 still apply).
pub fn step_risks(step: &Step) -> Vec<Risk> {
    let req = &step.request;
    let in_list = |list: fn(&RiskDoctypes) -> &DoctypeSet, dt: &str| {
        RISK_DOCTYPES.as_ref().is_ok_and(|r| list(r).contains(dt))
    };
    let mut out = Vec::new();
    let mut push = |ddl: bool, app: bool, what: String| {
        let r = Risk { ddl, app, what };
        if !out.contains(&r) {
            out.push(r);
        }
    };
    for (dt, prop, form) in doc_writes(req) {
        if in_list(|r| &r.ddl, &dt) {
            push(true, true, format!("{form}: write {dt}"));
        } else if dt == "Property Setter" {
            match prop.as_deref() {
                Some(p) if !DDL_PROPERTIES.contains(&p) => {
                    push(false, false, format!("{form}: Property Setter `{p}`"));
                }
                Some(p) => push(
                    true,
                    true,
                    format!("{form}: Property Setter `{p}` (column)"),
                ),
                None => push(
                    true,
                    true,
                    format!("{form}: Property Setter (property is not readable)"),
                ),
            }
        } else if in_list(|r| &r.reset_only, &dt) {
            push(false, dt == "Customize Form", format!("{form}: write {dt}"));
        } else if COUNTER_DOCTYPES.contains(&dt.as_str()) {
            push(false, false, format!("{form}: write {dt} (counter)"));
        }
    }
    if let Some(m) = doc_method(req) {
        if DDL_DOC_METHODS.contains(&m.as_str()) {
            push(true, true, format!("document method `{m}`"));
        } else if COUNTER_DOC_METHODS.contains(&m.as_str()) {
            push(false, false, format!("document method `{m}` (counter)"));
        }
    }
    if let Some(called) = called_method(req).as_deref()
        && (req.method.eq_ignore_ascii_case("POST") || !POST_ONLY_METHODS.contains(&called))
    {
        if DDL_METHODS.contains(&called) {
            push(true, true, format!("`{called}`"));
        } else if RESET_ONLY_METHODS.contains(&called) {
            push(false, false, format!("`{called}`"));
        } else if TAG_METHODS.contains(&called) {
            let tags = match request_arg(req, "tag").or_else(|| request_arg(req, "tags")) {
                Some(Value::Array(a)) => a.iter().filter_map(|v| str_of(Some(v))).collect(),
                Some(Value::String(s)) => match serde_json::from_str::<Vec<String>>(&s) {
                    Ok(list) => list,
                    Err(_) => vec![s],
                },
                _ => vec![String::new()],
            };
            // Seed Tags (`kt4-tag-*`, `kt5-*`) are allowed on the live oracle (M5-D2 item 4); anything else is a new
            // Tag.
            if tags
                .iter()
                .any(|t| !t.starts_with("kt") || t.contains("${"))
            {
                push(false, false, format!("`{called}`: new Tag"));
            }
        } else if called == "login" {
            let usr = str_of(request_arg(req, "usr").as_ref()).unwrap_or_default();
            if RESET_ONLY_USERS.contains(&usr.as_str()) {
                push(
                    false,
                    false,
                    format!("login `{usr}` (the first login writes a seed)"),
                );
            }
        }
    }
    out
}

/// Method that turns on the oracle's scheduler: `frappe/utils/scheduler.py: activate_scheduler` ->
/// `enable_scheduler` (`System Settings.enable_scheduler` 1, committed until the reset of the next scenario).
pub const SCHEDULER_ACTIVATE_METHOD: &str = "frappe.utils.scheduler.activate_scheduler";

/// DocTypes whose rows are processed by scheduler jobs of the oracle (`frappe/hooks.py: scheduler_events`): `all`
/// (every tick) runs `frappe.email.queue.flush` and `retry_sending_emails` over Email Queue `Not Sent`,
/// `hourly_maintenance` runs `prepared_report.py: expire_stalled_report`. The fixtures have no Email Account, and
/// without an outgoing account `frappe.sendmail` fails before it writes the queue, so an email can only be queued
/// in a scenario that writes one of the first two DocTypes.
const SCHEDULER_QUEUE_DOCTYPES: &[&str] = &["Email Account", "Email Queue", "Prepared Report"];

/// `prepared_report.py: make_prepared_report` inserts a Prepared Report `Queued`.
const PREPARED_REPORT_METHOD: &str =
    "frappe.core.doctype.prepared_report.prepared_report.make_prepared_report";

/// Reason why the result of a scenario depends on the tick of the oracle's scheduler (`None` = it does not): its
/// steps turn on the scheduler ([`SCHEDULER_ACTIVATE_METHOD`]), or create rows that scheduled jobs process
/// ([`SCHEDULER_QUEUE_DOCTYPES`]).
pub fn scheduler_reason(sc: &Scenario) -> Option<String> {
    sc.steps.iter().find_map(|st| {
        match called_method(&st.request).as_deref() {
            Some(SCHEDULER_ACTIVATE_METHOD) => return Some("activate_scheduler".to_owned()),
            Some(PREPARED_REPORT_METHOD) => return Some("make_prepared_report".to_owned()),
            _ => {}
        }
        doc_writes(&st.request)
            .into_iter()
            .find(|(dt, ..)| SCHEDULER_QUEUE_DOCTYPES.contains(&dt.as_str()))
            .map(|(dt, ..)| format!("write {dt}"))
    })
}

/// Scenarios with a [`scheduler_reason`] (the runner delays them away from the tick of the oracle's scheduler,
/// `crate::runner::scheduler_tick_wait`).
pub fn activates_scheduler(sc: &Scenario) -> bool {
    scheduler_reason(sc).is_some()
}

/// All request values that are templated or sent, with their labels.
fn request_values(req: &Request) -> Vec<(String, Value)> {
    let mut out = vec![("path".to_owned(), Value::String(req.path.clone()))];
    for (k, v) in &req.headers {
        out.push((format!("headers.{k}"), Value::String(v.clone())));
    }
    for (label, v) in [
        ("query", &req.query),
        ("json", &req.json),
        ("form", &req.form),
    ] {
        if let Some(v) = v {
            out.push((label.to_owned(), v.clone()));
        }
    }
    if let Some(b) = &req.body {
        out.push(("body".to_owned(), Value::String(b.clone())));
    }
    if let Some(m) = &req.multipart {
        let fields = m
            .fields
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        out.push(("multipart.fields".to_owned(), Value::Object(fields)));
    }
    out
}

/// The scenario uses `${smtp_host}` or `${smtp_port}` (needs the SMTP sink of the run, [`template::SmtpSink`]).
pub fn uses_smtp_sink(sc: &Scenario) -> bool {
    let mut names = Vec::new();
    for v in sc.vars.values() {
        template::vars_in_value(v, &mut names);
    }
    for st in &sc.steps {
        for (_, v) in request_values(&st.request) {
            template::vars_in_value(&v, &mut names);
        }
    }
    names
        .iter()
        .any(|n| n == template::SMTP_HOST_VAR || n == template::SMTP_PORT_VAR)
}

/// Columns with the address of the outgoing SMTP server in Email Account and Email Domain, with the variable that
/// must be used.
const SMTP_FIELDS: &[(&str, &str)] = &[
    ("smtp_server", template::SMTP_HOST_VAR),
    ("smtp_port", template::SMTP_PORT_VAR),
];

/// The `discard` port (RFC 863): an intentionally dead address in SMTP failure scenarios; not a sink.
const DEAD_SMTP_PORT: &str = "9";

/// SMTP server addresses written literally in a scenario. The host and port of the sink differ per lane (M6-D6), so
/// a literal value only fits one lane or sends to another server. Allowed: `${smtp_host}`/`${smtp_port}`, empty,
/// and dead addresses with the port [`DEAD_SMTP_PORT`] or a host `*.invalid` (RFC 2606).
pub fn sink_literals(sc: &Scenario) -> Vec<String> {
    let mut out = Vec::new();
    for (name, v) in &sc.vars {
        smtp_literals(&format!("vars.{name}"), v, &mut out);
    }
    for (i, st) in sc.steps.iter().enumerate() {
        for (label, v) in request_values(&st.request) {
            let at = format!("step {} `{}`: {label}", i + 1, st.name);
            smtp_literals(&at, &v, &mut out);
        }
    }
    out
}

/// SMTP pairs `(column, value)` in one object, including the form of `frappe.client.set_value` (`fieldname` +
/// `value`).
fn smtp_values(m: &serde_json::Map<String, Value>) -> Vec<(&'static str, &'static str, String)> {
    let named = m.get("fieldname").and_then(Value::as_str);
    SMTP_FIELDS
        .iter()
        .filter_map(|(field, var)| {
            let v = m
                .get(*field)
                .or_else(|| m.get("value").filter(|_| named == Some(*field)))?;
            Some((*field, *var, template::value_text(v)))
        })
        .collect()
}

fn smtp_literals(at: &str, v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Array(a) => a.iter().for_each(|x| smtp_literals(at, x, out)),
        Value::Object(m) => {
            let found = smtp_values(m);
            let dead = found.iter().any(|(field, _, text)| match *field {
                "smtp_port" => text == DEAD_SMTP_PORT,
                _ => text.ends_with(".invalid"),
            });
            for (field, var, text) in found {
                if !text.is_empty() && !dead && text != format!("${{{var}}}") {
                    out.push(format!(
                        "{at}: {field} `{text}` is a literal; use `${{{var}}}` (per-run sink), or port \
                         {DEAD_SMTP_PORT}/host `.invalid` for a dead address"
                    ));
                }
            }
            m.values().for_each(|x| smtp_literals(at, x, out));
        }
        // Documents in a form or body are sent as JSON text. Text with `${var}` in the position of a number is not
        // valid JSON: its key/value pairs are read with a regex.
        Value::String(s) if SMTP_FIELDS.iter().any(|(f, _)| s.contains(f)) => {
            match serde_json::from_str::<Value>(s) {
                Ok(parsed @ (Value::Object(_) | Value::Array(_))) => {
                    smtp_literals(at, &parsed, out)
                }
                _ => {
                    let mut m = serde_json::Map::new();
                    for (field, _) in SMTP_FIELDS {
                        let re = regex::Regex::new(&format!(
                            r#"{field}"?\s*[:=]\s*"?(\$\{{[^}}]*\}}|[^",&}}\s]*)"#
                        ));
                        if let Some(c) = re.ok().and_then(|re| re.captures(s)) {
                            m.insert((*field).to_owned(), Value::String(c[1].to_owned()));
                        }
                    }
                    if !m.is_empty() {
                        smtp_literals(at, &Value::Object(m), out);
                    }
                }
            }
        }
        _ => {}
    }
}

/// Directory of the example app scenarios (`scenarios/app/`): each of them requires `oracle: oe` and
/// `isolation: shared`.
const APP_DIR: &str = "app/";

/// DDL and Customize Form in `isolation: shared` are only allowed in the `app` lane (K-M6-82): its DB is restored
/// at the start of every run, a `reset` would remove the app, and the schema and content are compared in full after
/// all scenarios (`scripts/demo-parity.sh`).
fn app_ddl(sc: &Scenario) -> bool {
    sc.ddl && sc.needs_oe() && sc.name.starts_with(APP_DIR)
}

/// Risky step violations of one scenario: `(ddl required, message)`. `ddl: true` without `reset`, a DDL step
/// without `ddl: true`, and a risky step in a `shared` scenario (M5-D5 c), including `as` with a fixture user that
/// writes a seed. DDL in [`APP_DIR`] is excepted ([`app_ddl`]).
fn risk_problems(sc: &Scenario) -> Vec<String> {
    let mut errs = Vec::new();
    let shared = sc.isolation() == Isolation::Shared;
    let app = sc.name.starts_with(APP_DIR);
    if sc.ddl && shared && !app_ddl(sc) {
        errs.push(
            "ddl: true requires `isolation: reset` (M5-D5 c, H-C3: DDL only in a reset scenario or a gate window)"
                .to_owned(),
        );
    }
    if shared && RESET_ONLY_USERS.contains(&sc.user()) {
        errs.push(format!(
            "as `{}` only in `isolation: reset` (M4-D4 g, M5-D5 c: the first login writes a seed)",
            sc.user()
        ));
    }
    for (i, st) in sc.steps.iter().enumerate() {
        let at = format!("step {} `{}`", i + 1, st.name);
        for r in step_risks(st) {
            if app && r.app && !sc.ddl {
                errs.push(format!("{at}: {} requires `ddl: true` (K-M6-82)", r.what));
            } else if r.ddl && !sc.ddl {
                errs.push(format!(
                    "{at}: DDL step ({}) requires `ddl: true` and `isolation: reset` (H-C3)",
                    r.what
                ));
            } else if shared && !(r.app && app_ddl(sc)) {
                errs.push(format!(
                    "{at}: {} only in `isolation: reset` or a gate window (M5-D5 c)",
                    r.what
                ));
            }
        }
    }
    errs
}

/// Rule on risky steps for `--check`. Scenarios before [`RISK_FROM_MILESTONE`] are not rejected (see
/// [`risk_legacy`]); `ddl: true` is still validated in all milestones.
fn validate_risks(l: &Loaded, errs: &mut Vec<String>) {
    let sc = &l.scenario;
    let modern = milestone_rank(sc.milestone()).is_some_and(|r| r >= RISK_FROM_MILESTONE);
    if modern || sc.ddl {
        errs.extend(risk_problems(sc));
    }
}

/// Directory of the fresh-site scenarios (`scenarios/newsite/`): each of them requires `site: fresh`.
const NEWSITE_DIR: &str = "newsite/";

/// DocTypes whose writes must never reach the live oracle (M6-D5): a Server Script runs Python code in the
/// oracle's process. Writing them requires `oracle: oe`, also in `isolation: reset`.
const OE_ONLY_DOCTYPES: &[&str] = &["Server Script"];

/// The markers `oracle: oe` and `site: fresh` (R0B-3): `site: fresh` must not be `isolation: shared`, `newsite/`
/// requires `site: fresh`, `app/` requires `oracle: oe` and `isolation: shared`, and writes to [`OE_ONLY_DOCTYPES`]
/// must be marked, so that a forgotten marker is rejected by `--check` instead of reaching the live oracle.
fn validate_oracle_need(l: &Loaded, errs: &mut Vec<String>) {
    let sc = &l.scenario;
    if sc.is_fresh() && sc.isolation == Some(Isolation::Shared) {
        errs.push(
            "site: fresh is always `isolation: reset` (the newsite snapshot is restored before the scenario)"
                .to_owned(),
        );
    }
    if l.rel.starts_with(NEWSITE_DIR) && !sc.is_fresh() {
        errs.push(format!("{NEWSITE_DIR}** requires `site: fresh` (M6-D11)"));
    }
    if l.rel.starts_with(APP_DIR) && (!sc.needs_oe() || sc.isolation() != Isolation::Shared) {
        errs.push(format!(
            "{APP_DIR}** requires `oracle: oe` and `isolation: shared` (K-M6-70, K-M6-82)"
        ));
    }
    if sc.needs_oe() {
        return;
    }
    for (i, st) in sc.steps.iter().enumerate() {
        for (dt, _, form) in doc_writes(&st.request) {
            if OE_ONLY_DOCTYPES.contains(&dt.as_str()) {
                errs.push(format!(
                    "step {} `{}`: {form}: write {dt} requires `oracle: oe` (M6-D5, R0B-3: not allowed on the live oracle)",
                    i + 1,
                    st.name
                ));
            }
        }
    }
}

/// Scenarios before [`RISK_FROM_MILESTONE`] that contain risky steps of M5-D5 c (printed by `--check`, the pattern
/// of `guard::DenyReport::legacy`): `scenario: message`.
pub fn risk_legacy(all: &[Loaded]) -> Vec<String> {
    let mut out = Vec::new();
    for l in all {
        let sc = &l.scenario;
        let modern = milestone_rank(sc.milestone()).is_some_and(|r| r >= RISK_FROM_MILESTONE);
        if modern || sc.ddl {
            continue;
        }
        for p in risk_problems(sc) {
            out.push(format!("{}: {p}", sc.name));
        }
    }
    out
}

/// A string that contains `e2e-` (case-insensitive) but not `${uniq}`: a fixed name/title collides between the
/// sides of a self-check and between runs on the live oracle.
fn e2e_without_uniq(at: &str, v: &Value, out: &mut Vec<(String, String)>) {
    match v {
        Value::String(s) if s.to_ascii_lowercase().contains("e2e-") && !s.contains("${uniq}") => {
            out.push((at.to_owned(), s.clone()));
        }
        Value::Array(a) => a.iter().for_each(|x| e2e_without_uniq(at, x, out)),
        Value::Object(o) => o.values().for_each(|x| e2e_without_uniq(at, x, out)),
        _ => {}
    }
}

/// `settle` and `decrypt` of one `db_check`.
fn validate_db_check_m3(at: &str, db: &DbCheck, errs: &mut Vec<String>) {
    let table = db.table();
    if let Some(ms) = db.settle()
        && !(1..=MAX_SETTLE_MS).contains(&ms)
    {
        errs.push(format!(
            "{at}: db_check {table}: settle {ms} outside 1..={MAX_SETTLE_MS} ms"
        ));
    }
    let mut seen = HashSet::new();
    for col in db.decrypt() {
        if !seen.insert(col.as_str()) {
            errs.push(format!("{at}: db_check {table}: duplicate decrypt `{col}`"));
        }
        if col.is_empty() || !col.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            errs.push(format!(
                "{at}: db_check {table}: decrypt `{col}`: invalid column name"
            ));
        }
        if let Some(cols) = db.columns()
            && !cols.iter().any(|c| c == col)
        {
            errs.push(format!(
                "{at}: db_check {table}: decrypt `{col}` is not in columns"
            ));
        }
    }
}

/// `full_dbdiff` (K-M5-73 b, review G4 G4E-2): opt-in isolation from the full dbdiff is only allowed when its DEV
/// exists in docs/deviations.md (which must be readable: isolation loosens the full dbdiff, so it must not pass
/// without evidence), the scenario is `isolation: reset` (the isolated residue belongs to this scenario only), the
/// scenario itself declares the same DEV in a step or in `db_diff`, and there is a written reason.
fn validate_full_dbdiff(l: &Loaded, ctx: &ValidateCtx, errs: &mut Vec<String>) {
    let sc = &l.scenario;
    let Some(spec) = &sc.full_dbdiff else {
        return;
    };
    let dev = spec.isolate.as_str();
    let at = "full_dbdiff.isolate";
    if ctx.deviations_doc.is_none() && is_dev_id(dev) {
        errs.push(format!(
            "{at}: `{dev}` cannot be checked because docs/deviations.md is not readable (isolation from the full dbdiff \
             requires evidence, K-M5-73 b)"
        ));
    }
    check_dev_ref(at, dev, ctx, errs);
    if spec.reason.trim().is_empty() {
        errs.push("full_dbdiff.reason is required (not empty)".to_owned());
    }
    if sc.isolation() != Isolation::Reset {
        errs.push(format!(
            "{at}: `{dev}` is only for isolation: reset scenarios (the isolated residue must belong to this scenario)"
        ));
    }
    let in_db_diff =
        matches!(&sc.db_diff, Some(DbDiff::Spec(s)) if s.deviation.as_deref() == Some(dev));
    let in_step = sc
        .steps
        .iter()
        .any(|st| st.deviation.as_deref() == Some(dev));
    if !in_db_diff && !in_step {
        errs.push(format!(
            "{at}: `{dev}` is not declared by this scenario (requires a step with `deviation: {dev}` or \
             `db_diff: {{ mode: off, deviation: {dev} }}`)"
        ));
    }
}

/// `DEV-n` reference outside a step (`db_diff`): format, present in the table, not revoked.
fn check_dev_ref(at: &str, dev: &str, ctx: &ValidateCtx, errs: &mut Vec<String>) {
    if !is_dev_id(dev) {
        errs.push(format!(
            "{at}: deviation `{dev}` is invalid (format DEV-<n>)"
        ));
        return;
    }
    let Some(doc) = &ctx.deviations_doc else {
        return;
    };
    match dev_row(doc, dev) {
        None => errs.push(format!(
            "{at}: deviation `{dev}` not found in docs/deviations.md"
        )),
        Some(row) if is_revoked(row) => errs.push(format!(
            "{at}: deviation `{dev}` is already revoked in docs/deviations.md"
        )),
        Some(_) => {}
    }
}

/// `HEAD` step: no request body, and a response without a body (only the status and headers
/// mean something; the runner also checks that the body is empty on both sides).
fn is_head(st: &Step) -> bool {
    st.request.method == "HEAD"
}

/// Paths of `expect_same`, `unordered`, and `unordered_keys` (see docs/difftest.md "Path").
fn validate_paths(at: &str, st: &Step, errs: &mut Vec<String>) {
    let head = is_head(st);
    let lists = [
        ("expect_same", &st.expect_same),
        ("unordered", &st.unordered),
        ("unordered_keys", &st.unordered_keys),
    ];
    for (list, paths) in lists {
        for p in paths {
            let path = match ExpectPath::parse(p) {
                Ok(path) => path,
                Err(e) => {
                    errs.push(format!("{at}: path `{p}`: {e}"));
                    continue;
                }
            };
            if head && path.root.is_body() {
                errs.push(format!(
                    "{at}: {list} `{p}`: a HEAD step has no body (compare status and headers)"
                ));
            }
            match list {
                "expect_same" if path.has_wildcard() => errs.push(format!(
                    "{at}: expect_same `{p}`: `[*]` is only for unordered/unordered_keys"
                )),
                "unordered" | "unordered_keys" if path.is_derived() => {
                    errs.push(format!("{at}: {list} `{p}`: `$keys`/`$len` do not apply"))
                }
                "unordered_keys"
                    if !matches!(path.root, Root::Body | Root::Boot | Root::Cookies) =>
                {
                    errs.push(format!(
                        "{at}: unordered_keys `{p}`: only for objects in body, boot, or cookies"
                    ));
                }
                _ => {}
            }
        }
    }
    if st.realtime.is_none() {
        let all = st
            .expect_same
            .iter()
            .chain(&st.unordered)
            .chain(&st.unordered_keys);
        for p in all {
            if ExpectPath::parse(p).is_ok_and(|path| path.root == Root::Realtime) {
                errs.push(format!(
                    "{at}: `{p}`: root `realtime` is only for steps with `realtime`"
                ));
            }
        }
    }
    if !st.unordered_keys.is_empty() && st.expect_same.iter().any(|p| p == "raw") {
        errs.push(format!(
            "{at}: `raw` compares key order byte by byte; it cannot be combined with unordered_keys"
        ));
    }
    validate_tolerance(at, st, errs);
}

/// `tolerance` (M5-D18 h): a valid path without `[*]`/`$keys`/`$len`, not `raw`/`shell`/`status`, under one of the
/// `expect_same` paths, and a tolerance of 1..=[`MAX_NUM_TOLERANCE`].
fn validate_tolerance(at: &str, st: &Step, errs: &mut Vec<String>) {
    let expect: Vec<ExpectPath> = st
        .expect_same
        .iter()
        .filter_map(|p| ExpectPath::parse(p).ok())
        .collect();
    for (p, tol) in &st.tolerance {
        let path = match ExpectPath::parse(p) {
            Ok(path) => path,
            Err(e) => {
                errs.push(format!("{at}: tolerance `{p}`: {e}"));
                continue;
            }
        };
        if path.has_wildcard() || path.is_derived() {
            errs.push(format!(
                "{at}: tolerance `{p}`: `[*]`/`$keys`/`$len` do not apply (an array in the path is compared per element)"
            ));
        }
        if matches!(path.root, Root::Raw | Root::Shell | Root::Status) {
            errs.push(format!(
                "{at}: tolerance `{p}`: only for number leaves in headers, body, cookies, boot, error_shape, or realtime"
            ));
        }
        if !(1..=MAX_NUM_TOLERANCE).contains(tol) {
            errs.push(format!(
                "{at}: tolerance `{p}`: {tol} outside 1..={MAX_NUM_TOLERANCE} (a large tolerance hides different values)"
            ));
        }
        if !expect.iter().any(|e| e.covers(&path)) {
            errs.push(format!(
                "{at}: tolerance `{p}`: not under any expect_same (add `{p}` to expect_same)"
            ));
        }
    }
}

/// `deviation` reference (D-5, ADR 0002): the table row `| DEV-n |` must exist and not be revoked.
/// A row that mentions `` `error_shape` `` (error text deviation, e.g. Tier B of ADR 0002) requires
/// the path `error_shape` in `expect_same`; conversely, `error_shape` in a step with `deviation`
/// is only allowed with such a deviation, because a deviation never forgives an `error_shape`
/// difference (runner).
fn validate_deviation(at: &str, st: &Step, ctx: &ValidateCtx, errs: &mut Vec<String>) {
    let Some(dev) = &st.deviation else { return };
    if !is_dev_id(dev) {
        errs.push(format!(
            "{at}: deviation `{dev}` is invalid (format DEV-<n>)"
        ));
        return;
    }
    let Some(doc) = &ctx.deviations_doc else {
        return;
    };
    let Some(row) = dev_row(doc, dev) else {
        errs.push(format!(
            "{at}: deviation `{dev}` not found in docs/deviations.md"
        ));
        return;
    };
    if is_revoked(row) {
        errs.push(format!(
            "{at}: deviation `{dev}` is already revoked in docs/deviations.md"
        ));
    }
    let needs_shape = row.contains(SHAPE_MARK);
    let has_full_shape = st.expect_same.iter().any(|p| p == "error_shape");
    let has_shape = st
        .expect_same
        .iter()
        .any(|p| ExpectPath::parse(p).is_ok_and(|path| path.root == Root::ErrorShape));
    if needs_shape && !has_full_shape {
        errs.push(format!(
            "{at}: deviation `{dev}` requires `error_shape` in expect_same (ADR 0002)"
        ));
    }
    if has_shape && !needs_shape {
        let shape_devs = dev_rows(doc)
            .filter(|(_, r)| r.contains(SHAPE_MARK))
            .map(|(id, _)| id)
            .collect::<Vec<_>>()
            .join(", ");
        errs.push(format!(
            "{at}: `error_shape` with deviation `{dev}`: the {dev} row does not mention `error_shape` \
             (error text deviations ADR 0002: {})",
            if shape_devs.is_empty() {
                "missing"
            } else {
                shape_devs.as_str()
            }
        ));
    }
}

/// `listdir_order` (K12): valid path (root `body`, without `$keys`/`$len`), not duplicate or nested, `source` has
/// the form of an upstream `path:function`, not a HEAD step.
fn validate_listdir(at: &str, st: &Step, errs: &mut Vec<String>) {
    let mut ok: Vec<ExpectPath> = Vec::new();
    for e in &st.listdir_order {
        let p = &e.path;
        let src = e.source.trim();
        if src.is_empty() || !src.contains(':') || src.contains(char::is_whitespace) {
            errs.push(format!(
                "{at}: listdir_order `{p}`: source must be an upstream `path:function` (e.g. desk/form/meta.py:FormMeta.add_html_templates)"
            ));
        }
        match ExpectPath::parse(p) {
            Err(e) => errs.push(format!("{at}: listdir_order `{p}`: {e}")),
            Ok(path) if !crate::listdir::valid_path(&path) => errs.push(format!(
                "{at}: listdir_order `{p}`: must be rooted at body (no $keys/$len)"
            )),
            Ok(_) if is_head(st) => errs.push(format!(
                "{at}: listdir_order `{p}`: a HEAD step has no body"
            )),
            Ok(path) => {
                if let Some(q) = ok.iter().find(|q| {
                    crate::listdir::nested(&q.segs, &path.segs)
                        || crate::listdir::nested(&path.segs, &q.segs)
                }) {
                    errs.push(format!(
                        "{at}: listdir_order `{p}`: duplicate or nested with `{}`",
                        q.text
                    ));
                } else {
                    ok.push(path);
                }
            }
        }
    }
}

/// `ignore` (finding RULE2-0 of review M2): a valid path (root `body`, ends in a key, not a HEAD step), and a
/// reference to a deviation that exists, is not revoked, and whose row mentions exactly that path in backticks, so
/// that every key dropped from the comparison has an explanation in docs/deviations.md of why the oracle is not
/// deterministic.
fn validate_ignore(at: &str, st: &Step, ctx: &ValidateCtx, errs: &mut Vec<String>) {
    let mut seen = HashSet::new();
    for ig in &st.ignore {
        let p = &ig.path;
        if !seen.insert(p.as_str()) {
            errs.push(format!("{at}: duplicate ignore `{p}`"));
        }
        match ExpectPath::parse(p) {
            Err(e) => errs.push(format!("{at}: ignore `{p}`: {e}")),
            Ok(path) if !crate::ignore::valid_path(&path) => errs.push(format!(
                "{at}: ignore `{p}`: must be rooted at body and end in an object key (no $keys/$len)"
            )),
            Ok(_) if is_head(st) => errs.push(format!(
                "{at}: ignore `{p}`: a HEAD step has no body"
            )),
            Ok(_) => {}
        }
        let dev = &ig.deviation;
        if !is_dev_id(dev) {
            errs.push(format!(
                "{at}: ignore `{p}`: deviation `{dev}` is invalid (format DEV-<n>)"
            ));
            continue;
        }
        let Some(doc) = &ctx.deviations_doc else {
            continue;
        };
        match dev_row(doc, dev) {
            None => errs.push(format!(
                "{at}: ignore `{p}`: deviation `{dev}` not found in docs/deviations.md"
            )),
            Some(row) if is_revoked(row) => errs.push(format!(
                "{at}: ignore `{p}`: deviation `{dev}` is already revoked in docs/deviations.md"
            )),
            Some(row) if !row.contains(&format!("`{p}`")) => errs.push(format!(
                "{at}: ignore `{p}`: the {dev} row in docs/deviations.md does not mention `{p}`"
            )),
            Some(_) => {}
        }
    }
}

fn validate_request(at: &str, r: &Request, defined: &HashSet<String>, errs: &mut Vec<String>) {
    if !METHODS.contains(&r.method.as_str()) {
        errs.push(format!("{at}: unknown method `{}`", r.method));
    }
    if !r.path.starts_with('/') {
        errs.push(format!("{at}: path must start with `/`"));
    }
    let bodies = [
        r.json.is_some(),
        r.form.is_some(),
        r.body.is_some(),
        r.multipart.is_some(),
    ]
    .iter()
    .filter(|b| **b)
    .count();
    if bodies > 1 {
        errs.push(format!("{at}: choose one of json, form, body, multipart"));
    }
    if let Some(m) = &r.multipart {
        validate_multipart(at, m, defined, errs);
    }
    if r.method == "HEAD" && bodies > 0 {
        errs.push(format!("{at}: a HEAD step must not have a request body"));
    }
    if let Some(q) = &r.query
        && !q.is_object()
    {
        errs.push(format!("{at}: query must be a mapping"));
    }
    if let Some(f) = &r.form
        && !f.is_object()
    {
        errs.push(format!("{at}: form must be a mapping"));
    }
    check_vars(&format!("{at}: path"), &r.path, defined, errs);
    for (name, value) in &r.headers {
        check_vars(&format!("{at}: headers.{name}"), value, defined, errs);
    }
    for (label, v) in [("query", &r.query), ("json", &r.json), ("form", &r.form)] {
        if let Some(v) = v {
            let mut names = Vec::new();
            template::vars_in_value(v, &mut names);
            for n in names {
                if !defined.contains(&n) {
                    errs.push(format!("{at}: {label}: variable `${{{n}}}` is not defined"));
                }
            }
        }
    }
    if let Some(b) = &r.body {
        check_vars(&format!("{at}: body"), b, defined, errs);
    }
}

/// `Request.multipart` (H1): at least one part, field names not empty, exactly one content source per file, valid
/// hex, and defined variables.
fn validate_multipart(at: &str, m: &Multipart, defined: &HashSet<String>, errs: &mut Vec<String>) {
    if m.fields.is_empty() && m.files.is_empty() {
        errs.push(format!("{at}: multipart without fields and files"));
    }
    for (name, v) in &m.fields {
        if name.is_empty() {
            errs.push(format!("{at}: multipart.fields: field name is empty"));
        }
        let mut names = Vec::new();
        template::vars_in_value(v, &mut names);
        for n in names {
            if !defined.contains(&n) {
                errs.push(format!(
                    "{at}: multipart.fields.{name}: variable `${{{n}}}` is not defined"
                ));
            }
        }
    }
    for (i, f) in m.files.iter().enumerate() {
        let fat = format!("{at}: multipart.files[{i}]");
        if f.field.is_empty() {
            errs.push(format!("{fat}: field is empty"));
        }
        if f.filename.is_empty() {
            errs.push(format!("{fat}: filename is empty"));
        }
        check_vars(&format!("{fat}.filename"), &f.filename, defined, errs);
        match (&f.content, &f.content_hex) {
            (Some(c), None) => check_vars(&format!("{fat}.content"), c, defined, errs),
            (None, Some(h)) => {
                if let Err(e) = crate::multipart::decode_hex(h) {
                    errs.push(format!("{fat}.content_hex: {e}"));
                }
            }
            _ => errs.push(format!("{fat}: choose exactly one of content, content_hex")),
        }
        if let Some(ct) = &f.content_type
            && (ct.trim().is_empty() || ct.contains(['\r', '\n']))
        {
            errs.push(format!("{fat}: content_type is invalid"));
        }
    }
}

/// `expect_mail`: only `isolation: reset`, and the root `mail` only in a step with `expect_mail`. Expected emails
/// must be compared, not just counted. A path that never exists is rejected: empty on both sides looks equal.
fn validate_expect_mail(at: &str, sc: &Scenario, st: &Step, errs: &mut Vec<String>) {
    let of_mail = |p: &str| ExpectPath::parse(p).ok().filter(|p| p.root == Root::Mail);
    let captured = st.capture.values().map(Capture::path);
    let paths = st.expect_same.iter().map(String::as_str).chain(captured);
    let mut paths = paths.filter_map(of_mail);
    let Some(mail) = &st.expect_mail else {
        if let Some(p) = paths.next() {
            errs.push(format!(
                "{at}: `{}`: root `mail` is only for steps with `expect_mail`",
                p.text
            ));
        }
        return;
    };
    for path in paths {
        let mut segs = path.segs.iter();
        let known = match segs.next() {
            None | Some(Seg::Len) => true,
            Some(Seg::Index(i)) if *i >= mail.count => {
                errs.push(format!(
                    "{at}: `{}`: index outside expect_mail.count {}",
                    path.text, mail.count
                ));
                continue;
            }
            Some(Seg::Index(_) | Seg::All) => match segs.next() {
                Some(Seg::Key(field)) => mime_norm::FIELDS.contains(&field.as_str()),
                rest => rest.is_none(),
            },
            Some(Seg::Key(_) | Seg::Keys) => false,
        };
        if !known {
            errs.push(format!(
                "{at}: `{}`: not of the form `mail[i]` with field {}",
                path.text,
                mime_norm::FIELDS.join(", ")
            ));
        }
    }
    if sc.isolation() != Isolation::Reset {
        errs.push(format!("{at}: expect_mail requires `isolation: reset`"));
    }
    let mut compared = st.expect_same.iter().filter_map(|p| of_mail(p));
    // Length, list of names, and `bare_newlines` (usually empty) are not content.
    if mail.count > 0
        && compared.all(|p| {
            matches!(p.segs.last(), Some(Seg::Len | Seg::Keys)) || mime_norm::is_bare_newlines(&p)
        })
    {
        errs.push(format!(
            "{at}: expect_mail without a `mail` path in expect_same: the email contents are not compared"
        ));
    }
    if !(1..=MAX_MAIL_MS).contains(&mail.settle_ms) {
        errs.push(format!(
            "{at}: expect_mail.settle_ms {} outside 1..={MAX_MAIL_MS}",
            mail.settle_ms
        ));
    }
}

/// `realtime` step (H4): not HEAD, `subscribe` has the form `[event name, argument…]`, `within_ms` within its
/// limits, and defined variables.
fn validate_realtime(at: &str, st: &Step, defined: &HashSet<String>, errs: &mut Vec<String>) {
    let Some(rt) = &st.realtime else { return };
    if is_head(st) {
        errs.push(format!("{at}: realtime: a HEAD trigger is not supported"));
    }
    if let Some(u) = &rt.as_user {
        check_vars(&format!("{at}: realtime.as"), u, defined, errs);
        if !u.contains("${") && u != "Guest" && default_password(u).is_none() {
            errs.push(format!(
                "{at}: realtime.as: unknown user `{u}` (password not known)"
            ));
        }
    }
    for (i, emit) in rt.subscribe.iter().enumerate() {
        if !emit
            .first()
            .is_some_and(|e| e.as_str().is_some_and(|s| !s.is_empty()))
        {
            errs.push(format!(
                "{at}: realtime.subscribe[{i}]: the first element must be the event name (string)"
            ));
        }
        let mut names = Vec::new();
        for a in emit {
            template::vars_in_value(a, &mut names);
        }
        for n in names {
            if !defined.contains(&n) {
                errs.push(format!(
                    "{at}: realtime.subscribe[{i}]: variable `${{{n}}}` is not defined"
                ));
            }
        }
    }
    let mut seen = HashSet::new();
    for e in &rt.expect_events {
        if e.is_empty() || !seen.insert(e.as_str()) {
            errs.push(format!(
                "{at}: realtime.expect_events: `{e}` is empty or duplicate"
            ));
        }
    }
    let mut seen_req = HashSet::new();
    for r in &rt.require {
        if r.is_empty() || !seen_req.insert(r.as_str()) {
            errs.push(format!(
                "{at}: realtime.require: `{r}` is empty or duplicate"
            ));
        } else if !rt.expect_events.is_empty() && !rt.expect_events.contains(r) {
            errs.push(format!(
                "{at}: realtime.require: `{r}` is not in expect_events (that event would never be collected)"
            ));
        }
    }
    if rt.expect_none && !rt.require.is_empty() {
        errs.push(format!(
            "{at}: realtime: expect_none cannot be combined with require"
        ));
    }
    validate_realtime_forbid(at, rt, errs);
    for (name, n) in &rt.count {
        if !rt.require.contains(name) || *n < 2 {
            errs.push(format!(
                "{at}: realtime.count: `{name}: {n}` must be a name in require with a count of at least 2"
            ));
        }
    }
    // K-G2-12 (G3): every realtime step must have a per-side assertion. Without `require`/`expect_none`, the
    // comparison between the sides alone lets `[]` vs `[]` pass (the subscribe failed or `match` is wrong on both
    // sides; review G1 B-1).
    if rt.require.is_empty() && !rt.expect_none {
        errs.push(format!(
            "{at}: realtime without a per-side assertion: add `require` (positive) or `expect_none` (negative) \
             (K-G2-12)"
        ));
    }
    // Review G2 lens D: a negative step waits for the whole of `within_ms`; below the client's default quiet window
    // (`sio::DEFAULT_QUIET_MS`) a forbidden event that arrives slightly late could go undetected.
    if rt.expect_none
        && rt.within() < std::time::Duration::from_millis(crate::sio::DEFAULT_QUIET_MS)
    {
        errs.push(format!(
            "{at}: realtime: expect_none with within_ms < {} (the default quiet window of sio)",
            crate::sio::DEFAULT_QUIET_MS
        ));
    }
    for m in &rt.matches {
        if m.is_empty() {
            errs.push(format!("{at}: realtime.match: empty string"));
        }
        check_vars(&format!("{at}: realtime.match"), m, defined, errs);
    }
    if let Some(ms) = rt.within_ms
        && !(1..=MAX_REALTIME_MS).contains(&ms)
    {
        errs.push(format!(
            "{at}: realtime.within_ms {ms} outside 1..={MAX_REALTIME_MS}"
        ));
    }
}

/// `realtime.forbid` (K-G3-7): names are not empty/duplicate, a subset of `expect_events` (when given; names
/// outside it are dropped by the filter, so forbidding them has no effect), no overlap with `require`, must come
/// with `require` (a ban alone lets `[]` vs `[]` pass when the subscribe fails, K-G2-12) and not with `expect_none`
/// (which already forbids everything), and `within_ms` ≥ the default quiet window as with `expect_none` (review G2
/// lens D).
fn validate_realtime_forbid(at: &str, rt: &RealtimeStep, errs: &mut Vec<String>) {
    if rt.forbid.is_empty() {
        return;
    }
    let mut seen = HashSet::new();
    for f in &rt.forbid {
        if f.is_empty() || !seen.insert(f.as_str()) {
            errs.push(format!(
                "{at}: realtime.forbid: `{f}` is empty or duplicate"
            ));
        } else if !rt.expect_events.is_empty() && !rt.expect_events.contains(f) {
            errs.push(format!(
                "{at}: realtime.forbid: `{f}` is not in expect_events (that event would never be collected, \
                 so forbidding it has no effect)"
            ));
        } else if rt.require.contains(f) {
            errs.push(format!(
                "{at}: realtime.forbid: `{f}` is also in require (required and forbidden at the same time)"
            ));
        }
    }
    if rt.expect_none {
        errs.push(format!(
            "{at}: realtime: expect_none cannot be combined with forbid (expect_none already forbids all events)"
        ));
    } else if rt.require.is_empty() {
        errs.push(format!(
            "{at}: realtime.forbid must come with require (forbid alone passes falsely if the subscribe fails, K-G2-12)"
        ));
    }
    if rt.within() < std::time::Duration::from_millis(crate::sio::DEFAULT_QUIET_MS) {
        errs.push(format!(
            "{at}: realtime: forbid with within_ms < {} (the default quiet window of sio)",
            crate::sio::DEFAULT_QUIET_MS
        ));
    }
}

/// `fs_check` (H2): a relative path under `public/files` or `private/files` without `..`, `sha256` with 64
/// hexadecimal digits, and `absent` not combined with `sha256`.
fn validate_fs_check(at: &str, st: &Step, defined: &HashSet<String>, errs: &mut Vec<String>) {
    let mut seen = HashSet::new();
    for c in &st.fs_check {
        let fat = format!("{at}: fs_check `{}`", c.path);
        if !seen.insert(c.path.as_str()) {
            errs.push(format!("{fat}: duplicate"));
        }
        check_vars(&fat, &c.path, defined, errs);
        if let Err(e) = crate::fsdiff::check_rel_path(&c.path) {
            errs.push(format!("{fat}: {e}"));
        }
        if let Some(h) = &c.sha256
            && (h.len() != 64 || !h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
        {
            errs.push(format!(
                "{fat}: sha256 must be 64 lowercase hexadecimal digits"
            ));
        }
        if c.absent && c.sha256.is_some() {
            errs.push(format!("{fat}: absent cannot be combined with sha256"));
        }
    }
}

/// `redis_check` (G2-fix-c): the key is not empty, at most 200 bytes long, without control characters, single
/// quotes, or globs (`*?[]`, only one exact key is read); RQ keys `rq:*` are rejected because they have no DB
/// prefix (the job queue is compared through the job wait, not in this step); the pair `key`/`kind` is unique; a
/// numeric `delta` |n| <= [`MAX_REDIS_DELTA`].
fn validate_redis_check(at: &str, st: &Step, defined: &HashSet<String>, errs: &mut Vec<String>) {
    let mut seen = HashSet::new();
    for rc in &st.redis_check {
        let k = rc.key.as_str();
        if k.trim().is_empty() || k.len() > 200 {
            errs.push(format!(
                "{at}: redis_check: key is empty or longer than 200 bytes"
            ));
            continue;
        }
        if k.chars()
            .any(|c| c.is_control() || matches!(c, '\'' | '*' | '?' | '[' | ']'))
        {
            errs.push(format!(
                "{at}: redis_check `{k}`: no control characters, single quotes, or globs (*?[])"
            ));
        }
        if k.starts_with("rq:") {
            errs.push(format!(
                "{at}: redis_check `{k}`: RQ keys without a DB prefix are not supported (use the job wait/settle)"
            ));
        }
        check_vars(&format!("{at}: redis_check key"), k, defined, errs);
        if !seen.insert((k.to_owned(), rc.kind)) {
            errs.push(format!(
                "{at}: redis_check `{k}` ({:?}) is a duplicate",
                rc.kind
            ));
        }
        if let RedisDelta::Exact(n) = rc.delta
            && n.abs() > MAX_REDIS_DELTA
        {
            errs.push(format!(
                "{at}: redis_check `{k}`: delta {n} outside -{MAX_REDIS_DELTA}..={MAX_REDIS_DELTA}"
            ));
        }
    }
}

fn check_vars(at: &str, s: &str, defined: &HashSet<String>, errs: &mut Vec<String>) {
    for n in template::vars_in(s) {
        if !defined.contains(&n) {
            errs.push(format!("{at}: variable `${{{n}}}` is not defined"));
        }
    }
}

fn is_milestone(m: &str) -> bool {
    m.strip_prefix('M')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Milestone order for comparisons (`M10` > `M9`).
pub fn milestone_rank(m: &str) -> Option<u32> {
    m.strip_prefix('M')?.parse().ok()
}

fn is_table_name(t: &str) -> bool {
    !t.is_empty()
        && t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b' ' || b == b'_')
}

fn is_dev_id(d: &str) -> bool {
    d.strip_prefix("DEV-")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Marker in a deviation row that makes the path `error_shape` mandatory (see [`validate_deviation`]).
pub const SHAPE_MARK: &str = "`error_shape`";

/// Table rows `| DEV-n | ... |` in docs/deviations.md: `(id, row)`.
fn dev_rows(doc: &str) -> impl Iterator<Item = (&str, &str)> {
    doc.lines().filter_map(|line| {
        let rest = line.trim_start().strip_prefix('|')?;
        let id = rest.split('|').next()?.trim();
        is_dev_id(id).then_some((id, line))
    })
}

fn dev_row<'a>(doc: &'a str, dev: &str) -> Option<&'a str> {
    dev_rows(doc).find(|(id, _)| *id == dev).map(|(_, l)| l)
}

/// The deviation column starts with `**Dicabut` (e.g. DEV-3).
fn is_revoked(row: &str) -> bool {
    row.split('|')
        .nth(2)
        .is_some_and(|c| c.trim_start().starts_with("**Dicabut"))
}

/// `deviation` references per DEV (in order of number): `scenario#step`, or `scenario#step ignore <path>` for a
/// reference through `ignore`.
pub fn deviation_refs(all: &[Loaded]) -> Vec<(String, Vec<String>)> {
    let mut map: std::collections::BTreeMap<u32, (String, Vec<String>)> = Default::default();
    let mut add = |dev: &str, at: String| {
        let n = dev
            .strip_prefix("DEV-")
            .and_then(|n| n.parse().ok())
            .unwrap_or(u32::MAX);
        map.entry(n)
            .or_insert_with(|| (dev.to_owned(), Vec::new()))
            .1
            .push(at);
    };
    for l in all {
        for (i, st) in l.scenario.steps.iter().enumerate() {
            if let Some(dev) = &st.deviation {
                add(dev, format!("{}#{}", l.rel, i + 1));
            }
            for ig in &st.ignore {
                add(
                    &ig.deviation,
                    format!("{}#{} ignore {}", l.rel, i + 1, ig.path),
                );
            }
        }
    }
    map.into_values().collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn loaded(rel: &str, yaml: &str) -> Loaded {
        Loaded {
            path: PathBuf::from(format!("scenarios/{rel}.yaml")),
            rel: rel.to_owned(),
            scenario: serde_yaml_ng::from_str(yaml).unwrap(),
            generated: yaml.starts_with(GENERATED_MARK),
        }
    }

    fn errors_of(rel: &str, yaml: &str, devs: &str) -> String {
        let ctx = ValidateCtx {
            deviations_doc: Some(devs.to_owned()),
        };
        validate_one(&loaded(rel, yaml), &ctx).join("\n")
    }

    const DEVS: &str = "| ID | Deviasi | Alasan | Sejak |\n| --- | --- | --- | --- |\n\
| DEV-3 | **Dicabut di M1.** Semula: x | y | M0 |\n\
| DEV-9 | Flow launcher | D-9 | M1 |\n\
| DEV-23 | Teks Tier B ADR 0002; langkah wajib memuat `error_shape` | biaya | M2 |\n";

    /// K-M5-73 (b), review G4 G4E-2: isolation from the full dbdiff is only an explicit opt-in that the loader
    /// validates. A DEV that is unknown, revoked, or not declared by the scenario, a `shared` scenario, an empty
    /// reason, or an unreadable docs/deviations.md = harness error (`--check` and every run).
    #[test]
    fn full_dbdiff_isolate_validated_by_loader() {
        let sc = |iso: &str, full: &str, step_dev: &str, db_diff: &str| {
            format!(
                "name: write/x\nmilestone: M5\nisolation: {iso}\nas: Administrator\n{db_diff}full_dbdiff: {full}\n\
                 steps:\n  - name: a\n    request: {{ method: GET, path: /x }}\n    expect_same: [status]\n{step_dev}"
            )
        };
        let dev_step = "    deviation: DEV-9\n";
        let ok = sc(
            "reset",
            "{ isolate: DEV-9, reason: residue DEV-9 }",
            dev_step,
            "",
        );
        assert_eq!(errors_of("write/x", &ok, DEVS), "");
        let l = loaded("write/x", &ok);
        assert_eq!(l.scenario.full_dbdiff_isolate(), Some("DEV-9"));
        // Through a db_diff with the same deviation (the pattern of login_fail_cold_cache, remove_attach_non_str).
        let via_db_diff = sc(
            "reset",
            "{ isolate: DEV-9, reason: residue }",
            "",
            "db_diff: { mode: off, deviation: DEV-9 }\n",
        );
        assert_eq!(errors_of("write/x", &via_db_diff, DEVS), "");
        // The DEV is not in the table.
        let e = errors_of(
            "write/x",
            &sc(
                "reset",
                "{ isolate: DEV-99, reason: r }",
                "    deviation: DEV-99\n",
                "",
            ),
            DEVS,
        );
        assert!(
            e.contains("full_dbdiff.isolate: deviation `DEV-99` not found in docs/deviations.md"),
            "{e}"
        );
        // Wrong format.
        let e = errors_of(
            "write/x",
            &sc("reset", "{ isolate: DEV-x, reason: r }", dev_step, ""),
            DEVS,
        );
        assert!(e.contains("is invalid (format DEV-<n>)"), "{e}");
        // Revoked.
        let e = errors_of(
            "write/x",
            &sc(
                "reset",
                "{ isolate: DEV-3, reason: r }",
                "    deviation: DEV-3\n",
                "",
            ),
            DEVS,
        );
        assert!(e.contains("`DEV-3` is already revoked"), "{e}");
        // The scenario has a step with another DEV, not the isolated DEV.
        let e = errors_of(
            "write/x",
            &sc("reset", "{ isolate: DEV-23, reason: r }", dev_step, ""),
            DEVS,
        );
        assert!(
            e.contains("`DEV-23` is not declared by this scenario"),
            "{e}"
        );
        // No step/db_diff with a DEV at all.
        let e = errors_of(
            "write/x",
            &sc("reset", "{ isolate: DEV-9, reason: r }", "", ""),
            DEVS,
        );
        assert!(
            e.contains("`DEV-9` is not declared by this scenario"),
            "{e}"
        );
        // Shared scenario.
        let e = errors_of(
            "write/x",
            &sc("shared", "{ isolate: DEV-9, reason: r }", dev_step, ""),
            DEVS,
        );
        assert!(e.contains("only for isolation: reset scenarios"), "{e}");
        // Empty reason.
        let e = errors_of(
            "write/x",
            &sc("reset", "{ isolate: DEV-9, reason: \"  \" }", dev_step, ""),
            DEVS,
        );
        assert!(e.contains("full_dbdiff.reason is required"), "{e}");
        // docs/deviations.md is not readable: rejected (isolation requires evidence).
        let ctx = ValidateCtx {
            deviations_doc: None,
        };
        let e = validate_one(&loaded("write/x", &ok), &ctx).join("\n");
        assert!(e.contains("docs/deviations.md is not readable"), "{e}");
        // serde rejects unknown fields and the short form (deny_unknown_fields).
        let bad = sc(
            "reset",
            "{ isolate: DEV-9, reason: r, mode: all }",
            dev_step,
            "",
        );
        assert!(serde_yaml_ng::from_str::<Scenario>(&bad).is_err());
        let short = sc("reset", "DEV-9", dev_step, "");
        assert!(serde_yaml_ng::from_str::<Scenario>(&short).is_err());
    }

    /// Every form of a risky step that is recognized in `/api` gives the same result in `/api/v1` (v1_rules is
    /// installed on both, `frappe/api/__init__.py`), and its method also through `cmd` (`frappe/app.py: application`).
    #[test]
    fn risky_steps_same_in_api_v1_and_cmd() {
        let step = |req: &str| -> Step {
            serde_yaml_ng::from_str(&format!("name: a\nrequest: {req}\nexpect_same: [status]\n"))
                .unwrap()
        };
        let seen = |st: &Step| {
            (
                step_risks(st),
                doc_writes(&st.request),
                doc_method(&st.request),
            )
        };
        let forms = [
            "{ method: POST, path: \"/api/resource/Server%20Script\" }",
            "{ method: PUT, path: \"/api/resource/Custom Field/x\" }",
            "{ method: DELETE, path: \"/api/resource/User/x\" }",
            "{ method: POST, path: \"/api/resource/Property Setter\", json: { property: length } }",
            "{ method: POST, path: \"/api/resource/Customize Form/x?run_method=trim_table\" }",
            "{ method: POST, path: \"/api/resource/KT X/x\", form: { run_method: reset_to_defaults } }",
            "{ method: POST, path: /api/method/frappe.client.insert, json: { doc: { doctype: Server Script } } }",
            "{ method: POST, path: /api/method/frappe.client.insert_many, json: { docs: [{ doctype: DocType }] } }",
            "{ method: POST, path: /api/method/frappe.client.delete, form: { doctype: User, name: x } }",
            "{ method: POST, path: /api/method/frappe.desk.form.save.savedocs, form: { doc: \"{\\\"doctype\\\": \\\"DocType\\\"}\" } }",
            "{ method: POST, path: /api/method/run_doc_method, form: { method: save_customization, dt: Customize Form } }",
            "{ method: POST, path: /api/method/frappe.core.doctype.user.user.update_password }",
            "{ method: POST, path: /api/method/frappe.desk.doctype.tag.tag.add_tag, form: { tag: baru } }",
            "{ method: POST, path: /api/method/login, form: { usr: user_lockout@example.com } }",
        ];
        for f in forms {
            let base = seen(&step(f));
            assert!(!base.0.is_empty() || !base.1.is_empty(), "{f}: {base:?}");
            let v1 = f.replace("/api/", "/api/v1/");
            assert_eq!(seen(&step(&v1)), base, "{v1}");
            if let Some((_, tail)) = f.split_once("/api/method/") {
                let m = tail.split([',', ' ']).next().unwrap();
                let v2 = f.replace("/api/", "/api/v2/");
                assert_eq!(seen(&step(&v2)), base, "{v2}");
                let cmd = f.replace(&format!("/api/method/{m}"), "\"/\"");
                let mut st = step(&cmd);
                st.request.query = Some(serde_json::json!({ "cmd": m }));
                assert_eq!(seen(&st), base, "cmd {cmd}");
            }
        }
        // Forms that only v2 has: a controller method through the DocType, `document`, and names with `/`.
        let short = step("{ method: POST, path: /api/v2/method/User/update_password }");
        assert_eq!(
            step_risks(&short)[0].what,
            "`frappe.core.doctype.user.user.update_password`"
        );
        let rdm = step(
            "{ method: POST, path: /api/v2/method/run_doc_method, json: { method: x, document: { doctype: DocType } } }",
        );
        assert!(step_risks(&rdm)[0].ddl);
        let deep =
            step("{ method: POST, path: /api/v2/document/Customize Form/a/b/method/trim_table }");
        assert!(step_risks(&deep).iter().any(|r| r.ddl));
        // The live oracle guard and the tick delay use the same routes.
        for path in [
            "/api/v1/resource/Server Script",
            "/api/v1/resource/Server Script/x",
        ] {
            let e = oe_problems("write/x", "", path);
            assert!(
                e.len() == 1 && e[0].contains("requires `oracle: oe`"),
                "{path}: {e:?}"
            );
        }
    }

    /// `--check` with a fake scenario registry (docs/m5/plan.md S3, M5-D5 c, H-C3): `ddl` requires `reset`, a DDL step
    /// requires `ddl: true`, a risky step is rejected in `shared` from M5 on, legacy from before M5 is only recorded.
    #[test]
    fn risky_steps_and_ddl_in_check() {
        let sc = |iso: &str, ddl: bool, ms: &str, step: &str| {
            format!(
                "name: write/x\nmilestone: {ms}\nisolation: {iso}\nddl: {ddl}\nas: Administrator\nsteps:\n  - name: a\n    request: {step}\n    expect_same: [status]\n"
            )
        };
        let cf = r#"{ method: POST, path: /api/resource/Custom%20Field, json: { dt: KT Customize, fieldname: x } }"#;
        let save = r#"{ method: POST, path: /api/method/run_doc_method, form: { method: save_customization, docs: "{\"doctype\": \"Customize Form\"}" } }"#;
        let ps_label = r#"{ method: POST, path: /api/method/frappe.client.insert, json: { doc: { doctype: Property Setter, property: label } } }"#;
        let ps_len = r#"{ method: POST, path: /api/method/frappe.client.insert, json: { doc: { doctype: Property Setter, property: length } } }"#;
        let perm = r#"{ method: POST, path: /api/method/frappe.core.page.permission_manager.permission_manager.add, form: { parent: KT Simple, role: KT User, permlevel: 1 } }"#;
        let perm_read = r#"{ method: GET, path: /api/method/frappe.core.page.permission_manager.permission_manager.get_permissions }"#;
        let tag_seed = r#"{ method: POST, path: /api/method/frappe.desk.doctype.tag.tag.add_tag, form: { tag: kt4-tag-a, dt: KT Simple, dn: x } }"#;
        let tag_new = r#"{ method: POST, path: /api/method/frappe.desk.doctype.tag.tag.add_tag, form: { tag: "e2e-${uniq}", dt: KT Simple, dn: x } }"#;
        let upd_get =
            r#"{ method: GET, path: /api/method/frappe.core.doctype.user.user.update_password }"#;
        let user_put = r#"{ method: PUT, path: /api/resource/User/user_limited@example.com, json: { enabled: 0 } }"#;
        let rename = r#"{ method: POST, path: /api/method/frappe.custom.doctype.custom_field.custom_field.rename_fieldname, form: { custom_field: x, fieldname: y } }"#;
        let ok = |y: String| assert_eq!(errors_of("write/x", &y, DEVS), "", "{y}");
        let bad = |y: String, want: &str| {
            let e = errors_of("write/x", &y, DEVS);
            assert!(e.contains(want), "{want} is not in: {e}\n{y}");
        };
        // DDL: requires ddl + reset.
        ok(sc("reset", true, "M5", cf));
        ok(sc("reset", true, "M5", save));
        ok(sc("reset", true, "M5", rename));
        bad(sc("reset", false, "M5", cf), "requires `ddl: true`");
        bad(sc("reset", false, "M5", save), "save_customization");
        bad(
            sc("shared", true, "M5", cf),
            "ddl: true requires `isolation: reset`",
        );
        // `ddl: true` without reset is rejected in all milestones.
        bad(sc("shared", true, "M3", perm_read), "ddl: true requires");
        // Property Setter: column property = DDL; other property = reset only.
        ok(sc("reset", false, "M5", ps_label));
        bad(sc("shared", false, "M5", ps_label), "M5-D5 c");
        bad(sc("reset", false, "M5", ps_len), "requires `ddl: true`");
        // M5-D5 c steps in shared are rejected; reading permission_manager and seed Tags are allowed.
        bad(sc("shared", false, "M5", perm), "permission_manager.add");
        ok(sc("reset", false, "M5", perm));
        ok(sc("shared", false, "M5", perm_read));
        ok(sc("shared", false, "M5", tag_seed));
        bad(sc("shared", false, "M5", tag_new), "new Tag");
        bad(sc("shared", false, "M5", user_put), "write User");
        // POST-only method: upstream rejects GET with 403 before it runs.
        ok(sc("shared", false, "M5", upd_get));
        // Legacy from before M5: not rejected, recorded by `risk_legacy`.
        let legacy = sc("shared", false, "M4", perm);
        ok(legacy.clone());
        let notes = risk_legacy(&[loaded("write/x", &legacy)]);
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].starts_with("write/x: step 1"), "{notes:?}");
        // A fixture user that writes a seed only in reset (as and login).
        let lockout = "name: write/x\nmilestone: M5\nsteps:\n  - name: a\n    request: { method: POST, path: /api/method/login, form: { usr: user_lockout@example.com, pwd: x } }\n    expect_same: [status]\n";
        bad(lockout.to_owned(), "login `user_lockout@example.com`");
    }

    /// DDL in `isolation: shared` only for `app/` with `oracle: oe` and `ddl: true` (K-M6-82); other risks still
    /// require `reset`, and `app/` must not be `reset` or without `oracle: oe`.
    #[test]
    fn shared_ddl_only_in_app() {
        let cf = r#"{ method: POST, path: /api/resource/Custom%20Field, json: { dt: Demo Task, fieldname: x } }"#;
        let user = r#"{ method: PUT, path: /api/resource/User/user_limited@example.com, json: { enabled: 0 } }"#;
        let errs = |name: &str, head: &str, step: &str| {
            errors_of(
                name,
                &format!(
                    "name: {name}\nmilestone: M6\nas: Administrator\n{head}steps:\n  - name: a\n    request: {step}\n    expect_same: [status]\n"
                ),
                DEVS,
            )
        };
        let app = "isolation: shared\noracle: oe\nddl: true\n";
        assert_eq!(errs("app/x", app, cf), "");
        assert!(errs("write/x", app, cf).contains("ddl: true requires `isolation: reset`"));
        let e = errs("app/x", "isolation: shared\nddl: true\n", cf);
        assert!(
            e.contains("ddl: true requires") && e.contains("requires `oracle: oe`"),
            "{e}"
        );
        let put = |dt: &str| {
            format!("{{ method: PUT, path: \"/api/resource/{dt}/x\", json: {{ a: 1 }} }}")
        };
        assert!(errs("app/x", app, user).contains("write User"));
        for dt in ["System Settings", "Role"] {
            let e = errs("app/x", app, &put(dt));
            assert!(e.contains(&format!("write {dt}")), "{e}");
        }
        let form = r#"{ method: POST, path: /api/method/run_doc_method, form: { method: save_customization, docs: "{\"doctype\": \"Customize Form\"}" } }"#;
        assert_eq!(errs("app/x", app, form), "");
        for step in [cf, form] {
            let e = errs("app/x", "isolation: shared\noracle: oe\n", step);
            assert!(
                e.contains("requires `ddl: true` (K-M6-82)") && !e.contains("isolation: reset"),
                "{e}"
            );
        }
        let e = errs("write/x", "isolation: shared\n", form);
        assert!(e.contains("write Customize Form only in"), "{e}");
        let e = errs("app/x", "isolation: reset\noracle: oe\nddl: true\n", cf);
        assert!(e.contains("`isolation: shared` (K-M6-70"), "{e}");
    }

    #[test]
    fn deviation_rows_revoked_and_error_shape_rule() {
        let step = |dev: &str, expect: &str| {
            format!(
                "name: read/x\nsteps:\n  - name: a\n    request: {{ method: GET, path: /x }}\n    expect_same: {expect}\n    deviation: {dev}\n"
            )
        };
        // Exists and is not revoked.
        assert_eq!(errors_of("read/x", &step("DEV-9", "[status]"), DEVS), "");
        // Only mentioned in the text, not a table row.
        let e = errors_of("read/x", &step("DEV-4", "[status]"), "see DEV-4 later");
        assert!(e.contains("`DEV-4` not found"), "{e}");
        let e = errors_of("read/x", &step("DEV-3", "[status]"), DEVS);
        assert!(e.contains("already revoked"), "{e}");
        // An error text deviation must come with error_shape, whole.
        let e = errors_of("read/x", &step("DEV-23", "[status, body]"), DEVS);
        assert!(e.contains("requires `error_shape`"), "{e}");
        let e = errors_of(
            "read/x",
            &step("DEV-23", "[error_shape.status, body]"),
            DEVS,
        );
        assert!(e.contains("requires `error_shape`"), "{e}");
        assert_eq!(
            errors_of("read/x", &step("DEV-23", "[error_shape, body]"), DEVS),
            ""
        );
        // error_shape with another deviation: point to the correct deviation.
        let e = errors_of("read/x", &step("DEV-9", "[error_shape, body]"), DEVS);
        assert!(e.contains("error text deviations ADR 0002: DEV-23"), "{e}");
        // Without deviation, error_shape may be used freely.
        let plain = "name: read/x\nsteps:\n  - name: a\n    request: { method: GET, path: /x }\n    expect_same: [error_shape, error_shape.count]\n";
        assert_eq!(errors_of("read/x", plain, DEVS), "");
    }

    #[test]
    fn ignore_paths_and_deviation_rows() {
        let devs = format!(
            "{DEVS}| DEV-22 | Meta L1; oracle sends `body.data.links[*].added` from one worker | x | M2 |\n"
        );
        let step = |path: &str, dev: &str, method: &str| {
            format!(
                "name: read/x\nsteps:\n  - name: a\n    request: {{ method: {method}, path: /x }}\n    expect_same: [status]\n    ignore: [{{ path: \"{path}\", deviation: {dev} }}]\n"
            )
        };
        let ok = "body.data.links[*].added";
        assert_eq!(errors_of("read/x", &step(ok, "DEV-22", "GET"), &devs), "");
        // The deviation row must mention the exact path.
        let e = errors_of("read/x", &step("body.data.added", "DEV-22", "GET"), &devs);
        assert!(e.contains("does not mention `body.data.added`"), "{e}");
        let e = errors_of("read/x", &step(ok, "DEV-9", "GET"), &devs);
        assert!(e.contains("does not mention"), "{e}");
        let e = errors_of("read/x", &step(ok, "DEV-3", "GET"), &devs);
        assert!(e.contains("already revoked"), "{e}");
        let e = errors_of("read/x", &step(ok, "DEV-77", "GET"), &devs);
        assert!(e.contains("not found"), "{e}");
        let e = errors_of("read/x", &step(ok, "x", "GET"), &devs);
        assert!(e.contains("invalid"), "{e}");
        // Root other than body, last segment not a key, derived value, HEAD.
        for bad in [
            "raw",
            "status",
            "body.data[0]",
            "body.data[*]",
            "body.data.$keys",
            "body",
        ] {
            let e = errors_of("read/x", &step(bad, "DEV-22", "GET"), &devs);
            assert!(
                e.contains("must be rooted at body") || e.contains("has no sub-path"),
                "{bad}: {e}"
            );
        }
        let e = errors_of("read/x", &step(ok, "DEV-22", "HEAD"), &devs);
        assert!(e.contains("HEAD step has no body"), "{e}");
        // ignore references are also counted per DEV.
        let l = loaded("read/x", &step(ok, "DEV-22", "GET"));
        assert_eq!(
            deviation_refs(&[l]),
            [("DEV-22".to_owned(), vec![format!("read/x#1 ignore {ok}")])]
        );
    }

    #[test]
    fn listdir_order_paths_and_source() {
        let step = |entries: &str, method: &str| {
            format!(
                "name: read/x\nsteps:\n  - name: a\n    request: {{ method: {method}, path: /x }}\n    expect_same: [status]\n    listdir_order: [{entries}]\n"
            )
        };
        let src = "source: desk/form/meta.py:FormMeta.add_html_templates";
        let ok = format!("{{ path: \"body.docs[0].__templates\", form: keys, {src} }}");
        let js = format!("{{ path: \"body.docs[*].script\", form: js_templates, {src} }}");
        assert_eq!(errors_of("read/x", &step(&ok, "GET"), DEVS), "");
        assert_eq!(
            errors_of("read/x", &step(&format!("{ok}, {js}"), "GET"), DEVS),
            ""
        );
        // The parser rejects an unknown form and a missing source.
        for bad in [
            format!("{{ path: body.x, form: sorted, {src} }}"),
            "{ path: body.x, form: keys }".to_owned(),
        ] {
            assert!(serde_yaml_ng::from_str::<Scenario>(&step(&bad, "GET")).is_err());
        }
        // source must be path:function.
        for s in ["source: \"\"", "source: x", "source: \"a b:c\""] {
            let e = errors_of(
                "read/x",
                &step(&format!("{{ path: body.x, form: keys, {s} }}"), "GET"),
                DEVS,
            );
            assert!(!e.is_empty(), "{s}: {e}");
        }
        // Root other than body, derived value.
        for bad in ["raw", "status", "body.x.$keys", "body"] {
            let e = errors_of(
                "read/x",
                &step(&format!("{{ path: \"{bad}\", form: keys, {src} }}"), "GET"),
                DEVS,
            );
            assert!(
                e.contains("must be rooted at body") || e.contains("has no sub-path"),
                "{bad}: {e}"
            );
        }
        // Duplicate or nested.
        let nested = format!("{ok}, {{ path: \"body.docs[0]\", form: keys, {src} }}");
        let e = errors_of("read/x", &step(&nested, "GET"), DEVS);
        assert!(e.contains("nested"), "{e}");
        let e = errors_of("read/x", &step(&format!("{ok}, {ok}"), "GET"), DEVS);
        assert!(e.contains("duplicate"), "{e}");
        let e = errors_of("read/x", &step(&ok, "HEAD"), DEVS);
        assert!(e.contains("HEAD step has no body"), "{e}");
    }

    #[test]
    fn head_steps_and_path_lists() {
        let yaml = r#"
name: read/h
steps:
  - name: head
    request: { method: HEAD, path: /x, json: {a: 1} }
    expect_same: [status, headers.content-length, body, raw, error_shape]
    capture: { n: body.name }
  - name: wildcard
    request: { method: GET, path: /x }
    expect_same: ["body.data[*].name", raw]
    unordered: ["body.data[*].tags", "body.data.$len"]
    unordered_keys: ["body.data[*]", status, "headers.allow", "body.data[0].$keys"]
    capture: { m: "body.data[*]" }
"#;
        let e = errors_of("read/h", yaml, DEVS);
        for needle in [
            "a HEAD step must not have a request body",
            "expect_same `body`: a HEAD step has no body",
            "expect_same `raw`: a HEAD step has no body",
            "capture `n`: a HEAD step has no body",
            "expect_same `body.data[*].name`: `[*]` is only",
            "unordered `body.data.$len`: `$keys`/`$len` do not apply",
            "unordered_keys `status`: only for objects",
            "unordered_keys `headers.allow`: only for objects",
            "unordered_keys `body.data[0].$keys`: `$keys`/`$len`",
            "`raw` compares key order",
            "capture `m`: `[*]` is only",
        ] {
            assert!(e.contains(needle), "`{needle}` is not in:\n{e}");
        }
        assert!(!e.contains("`headers.content-length`"), "{e}");
        assert!(!e.contains("`error_shape`: a HEAD step"), "{e}");
        assert!(!e.contains("unordered `body.data[*].tags`"), "{e}");
        let ok = r#"
name: read/h
steps:
  - name: head
    request: { method: HEAD, path: /x }
    expect_same: [status, headers.content-length]
  - name: v2 star
    request: { method: GET, path: /api/v2/document/KT Simple }
    expect_same: [status, body]
    unordered_keys: ["body.data[*]"]
"#;
        assert_eq!(errors_of("read/h", ok, DEVS), "");
    }

    /// M5-D18 h: `tolerance` only for paths under `expect_same`, without `[*]`/`$len`, not raw/status, 1..=60.
    /// G2-fix-c: `redis_check` in `--check` (key, glob, RQ, duplicate, delta, capture variable of the same step).
    #[test]
    fn redis_check_is_validated() {
        let yaml = |rc: &str| {
            format!(
                "name: write/jobs/x\nmilestone: M5\nvars: {{ q: k }}\nsteps:\n  - name: a\n    request: {{ method: GET, path: /x }}\n    expect_same: [status]\n    capture: {{ c: body.x }}\n    redis_check: {rc}\n"
            )
        };
        let ok = "[{ key: \"insert_queue_for_Error Log\" }, { key: \"${q}\", kind: zset, delta: 2 }, { key: \"${q}\" }]";
        assert_eq!(errors_of("write/jobs/x", &yaml(ok), DEVS), "");
        let l = loaded("write/jobs/x", &yaml(ok));
        let rc = &l.scenario.steps[0].redis_check;
        assert_eq!(rc[0].kind, RedisKind::List);
        assert_eq!(rc[0].delta, RedisDelta::Same);
        assert_eq!(rc[1].kind.command(), "ZCARD");
        assert_eq!(rc[1].delta, RedisDelta::Exact(2));
        for (bad, want) in [
            ("[{ key: \"\" }]", "key is empty"),
            ("[{ key: \"a*\" }]", "glob"),
            ("[{ key: \"a'b\" }]", "single quote"),
            ("[{ key: \"rq:queue:default\" }]", "RQ keys"),
            ("[{ key: k }, { key: k, kind: list }]", "duplicate"),
            ("[{ key: k, delta: 20000 }]", "outside"),
            ("[{ key: \"${c}\" }]", "is not defined"),
        ] {
            let e = errors_of("write/jobs/x", &yaml(bad), DEVS);
            assert!(e.contains(want), "{bad}: {e}");
        }
        for bad in [
            "[{ key: k, delta: banyak }]",
            "[{ key: k, kind: hash }]",
            "[{ key: k, x: 1 }]",
        ] {
            assert!(
                serde_yaml_ng::from_str::<Scenario>(&yaml(bad)).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn number_tolerance_is_validated() {
        let bad = r#"
name: write/auth/r
steps:
  - name: a
    request: { method: POST, path: /x }
    expect_same: [status, body]
    tolerance:
      headers.retry-after: 5
      raw: 1
      status: 1
      "body.data[*].n": 2
      body.n: 0
      body.m: 61
      "bogus.x": 1
"#;
        let e = errors_of("write/auth/r", bad, DEVS);
        for needle in [
            "tolerance `headers.retry-after`: not under any expect_same",
            "tolerance `raw`: only for number leaves",
            "tolerance `status`: only for number leaves",
            "tolerance `body.data[*].n`: `[*]`",
            "tolerance `body.n`: 0 outside 1..=60",
            "tolerance `body.m`: 61 outside 1..=60",
            "tolerance `bogus.x`: unknown root",
        ] {
            assert!(e.contains(needle), "`{needle}` is not in:\n{e}");
        }
        assert!(!e.contains("tolerance `body.n`: not under"), "{e}");
        let ok = r#"
name: write/auth/r
steps:
  - name: a
    request: { method: POST, path: /x }
    expect_same: [status, body, headers.retry-after]
    tolerance: { headers.retry-after: 5, body.exc_ttl: 60 }
  - name: header name is case-insensitive
    request: { method: POST, path: /x }
    expect_same: [status, headers.retry-after]
    tolerance: { headers.Retry-After: 1 }
"#;
        assert_eq!(errors_of("write/auth/r", ok, DEVS), "");
    }

    #[test]
    fn deviation_refs_and_generated_mark() {
        let a = loaded(
            "read/a",
            "# GENERATED: karat-difftest gen; do not edit\nname: read/a\nsteps:\n  - name: a\n    request: { method: GET, path: /x }\n    expect_same: [status]\n    deviation: DEV-10\n  - name: b\n    request: { method: GET, path: /x }\n    expect_same: [status]\n    deviation: DEV-9\n",
        );
        assert!(a.generated);
        let b = loaded(
            "www/b",
            "name: www/b\nsteps:\n  - name: a\n    request: { method: GET, path: /x }\n    expect_same: [status]\n    deviation: DEV-9\n",
        );
        assert!(!b.generated);
        let refs = deviation_refs(&[a, b]);
        assert_eq!(
            refs,
            [
                (
                    "DEV-9".to_owned(),
                    vec!["read/a#2".to_owned(), "www/b#1".to_owned()]
                ),
                ("DEV-10".to_owned(), vec!["read/a#1".to_owned()]),
            ]
        );
    }

    #[test]
    fn parses_spec_appendix_c() {
        let sc: Scenario = serde_yaml_ng::from_str(
            r#"
name: write/insert_simple_mandatory
as: user_limited@example.com
steps:
  - name: insert without a mandatory field
    request:
      method: POST
      path: /api/resource/KT Simple
      json: { title: null, qty: 3 }
    expect_same: [status, body.exc_type, body._server_messages]
  - name: valid insert
    request:
      method: POST
      path: /api/resource/KT Simple
      json: { title: "Satu", qty: 3, rate: 1250.5 }
    expect_same: [status, body.data]
    db_check: [tabKT Simple, tabVersion]
"#,
        )
        .unwrap();
        assert_eq!(sc.as_user.as_deref(), Some("user_limited@example.com"));
        assert_eq!(sc.steps.len(), 2);
        let tables: Vec<_> = sc.steps[1].db_check.iter().map(DbCheck::table).collect();
        assert_eq!(tables, ["tabKT Simple", "tabVersion"]);
        assert_eq!(sc.milestone(), "M1");
    }

    #[test]
    fn extended_schema_parses() {
        let sc: Scenario = serde_yaml_ng::from_str(
            r#"
name: desk/x
as: Administrator
milestone: M3
headers: { Accept: application/json }
vars: { title: e2e-x }
steps:
  - name: a
    request:
      method: POST
      path: /api/method/x
      form: { doc: { title: "${title}" }, action: Save }
    expect_same: [status]
    capture:
      docname: body.docs[0].name
      csrf: { path: raw, regex: 'csrf_token = "([^"]+)"', secret: CSRF }
    db_check:
      - tabKT Simple
      - { table: tabVersion, where: "docname = '${docname}'" }
"#,
        )
        .unwrap();
        let st = &sc.steps[0];
        assert_eq!(st.capture["docname"].path(), "body.docs[0].name");
        assert_eq!(st.capture["csrf"].secret(), Some("CSRF"));
        assert_eq!(
            st.db_check[1].where_clause(),
            Some("docname = '${docname}'")
        );
    }

    #[test]
    fn unknown_field_rejected() {
        let r: Result<Scenario, _> = serde_yaml_ng::from_str("name: x\nskip: true\nsteps: []\n");
        assert!(r.is_err());
    }

    #[test]
    fn validate_reports_problems() {
        let l = loaded(
            "desk/salah",
            r#"
name: desk/lain
as: someone@example.com
milestone: X1
steps:
  - name: a
    request: { method: FETCH, path: api, json: {}, form: {} }
    expect_same: [bodyx]
    db_check: ["tab`x"]
    deviation: DEV-99
  - name: a
    request: { method: GET, path: "/x?n=${belum}" }
    expect_same: [status]
"#,
        );
        let ctx = ValidateCtx {
            deviations_doc: Some("| DEV-1 | x |".to_owned()),
        };
        let errs = validate_one(&l, &ctx);
        let all = errs.join("\n");
        for needle in [
            "must equal the relative path",
            "milestone `X1`",
            "user `someone@example.com`",
            "method `FETCH`",
            "path must start with",
            "choose one of json, form, body",
            "path `bodyx`",
            "table name",
            "DEV-99",
            "duplicate step name",
            "`${belum}`",
        ] {
            assert!(all.contains(needle), "`{needle}` is not in:\n{all}");
        }
    }

    /// Review G1 B-1: `require` is a subset of `expect_events`, not empty/duplicate, and not combined with
    /// `expect_none`.
    #[test]
    fn realtime_require_and_expect_none_rules() {
        let yaml = |rt: &str| {
            format!(
                "name: desk/rt\nmilestone: M4\nsteps:\n  - name: a\n    request: {{ method: POST, path: /x }}\n    \
                 realtime: {rt}\n    expect_same: [status, realtime]\n"
            )
        };
        let ok = errors_of(
            "desk/rt",
            &yaml("{ expect_events: [doc_update, list_update], require: [list_update] }"),
            DEVS,
        );
        assert_eq!(ok, "");
        assert_eq!(
            errors_of("desk/rt", &yaml("{ expect_none: true }"), DEVS),
            ""
        );
        // Without expect_events: require may contain any name.
        assert_eq!(
            errors_of("desk/rt", &yaml("{ require: [progress] }"), DEVS),
            ""
        );
        let e = errors_of(
            "desk/rt",
            &yaml("{ expect_events: [doc_update], require: [list_update] }"),
            DEVS,
        );
        assert!(e.contains("`list_update` is not in expect_events"), "{e}");
        let e = errors_of("desk/rt", &yaml("{ require: [a, a] }"), DEVS);
        assert!(
            e.contains("realtime.require: `a` is empty or duplicate"),
            "{e}"
        );
        let e = errors_of(
            "desk/rt",
            &yaml("{ require: [a], expect_none: true }"),
            DEVS,
        );
        assert!(
            e.contains("expect_none cannot be combined with require"),
            "{e}"
        );
        // K-G2-12 (G3): a step without `require` and without `expect_none` is rejected (it used to be only printed by
        // `--check`).
        for rt in [
            "{ expect_events: [doc_update] }",
            "{}",
            "{ expect_none: false }",
        ] {
            let e = errors_of("desk/rt", &yaml(rt), DEVS);
            assert!(
                e.contains("realtime without a per-side assertion"),
                "{rt}: {e}"
            );
        }
        // Review G2 lens D: `expect_none` with a window below the default quiet window is rejected; exactly at the
        // limit is allowed.
        let e = errors_of(
            "desk/rt",
            &yaml("{ expect_none: true, within_ms: 1 }"),
            DEVS,
        );
        assert!(e.contains("expect_none with within_ms < 500"), "{e}");
        assert_eq!(
            errors_of(
                "desk/rt",
                &yaml("{ expect_none: true, within_ms: 500 }"),
                DEVS
            ),
            ""
        );
    }

    #[test]
    fn expect_mail_rules() {
        let errors = |isolation: &str, step: &str| {
            let yaml = format!(
                "name: write/email/x\nmilestone: M6\nisolation: {isolation}\nsteps:\n  - name: a\n    \
                 request: {{ method: GET, path: /x }}\n{step}"
            );
            errors_of("write/email/x", &yaml, DEVS)
        };
        let ok = "    expect_mail: { count: 1 }\n    expect_same: [status, \"mail[0].text\"]\n    \
                  capture: { u: \"mail[0].text\" }\n";
        assert_eq!(errors("reset", ok), "");
        assert!(errors("shared", ok).contains("requires `isolation: reset`"));
        for (step, expected) in [
            ("    expect_same: [status, mail]\n", "root `mail` is only"),
            (
                "    expect_same: [status]\n    capture: { u: \"mail[0].text\" }\n",
                "root `mail` is only",
            ),
            (
                "    expect_mail: { count: 1 }\n    expect_same: [status]\n",
                "the email contents are not compared",
            ),
            (
                "    expect_mail: { count: 1 }\n    expect_same: [status, mail.$len, \"mail[0].text.$len\"]\n",
                "the email contents are not compared",
            ),
            (
                "    expect_mail: { count: 1 }\n    expect_same: [status, \"mail[0].bare_newlines\"]\n",
                "the email contents are not compared",
            ),
            (
                "    expect_mail: { count: 1 }\n    expect_same: [mail, \"mail[1].text\"]\n",
                "`mail[1].text`: index outside expect_mail.count 1",
            ),
            (
                "    expect_mail: { count: 1 }\n    expect_same: [mail]\n    capture: { u: \"mail[1].text\" }\n",
                "`mail[1].text`: index",
            ),
            (
                "    expect_mail: { count: 1 }\n    expect_same: [mail, \"mail[0].body\"]\n",
                "`mail[0].body`: not of the form",
            ),
            (
                "    expect_mail: { count: 1 }\n    expect_same: [mail.headers]\n",
                "`mail.headers`: not of the form",
            ),
            (
                "    expect_mail: { count: 0, settle_ms: 15001 }\n    expect_same: [status]\n",
                "outside 1..=15000",
            ),
        ] {
            let e = errors("reset", step);
            assert!(e.contains(expected), "{step}: {e}");
        }
        for ok in [
            "    expect_mail: { count: 0 }\n    expect_same: [status]\n",
            "    expect_mail: { count: 2 }\n    expect_same: [mail.$len, \"mail[0].headers\", \"mail[1].envelope.user\"]\n",
        ] {
            assert_eq!(errors("reset", ok), "", "{ok}");
        }
    }

    #[test]
    fn realtime_count_rules() {
        let errors = |rt: &str| {
            let yaml = format!(
                "name: desk/rt\nmilestone: M4\nsteps:\n  - name: a\n    request: {{ method: POST, path: /x }}\n    \
                 realtime: {rt}\n    expect_same: [status, realtime]\n"
            );
            errors_of("desk/rt", &yaml, DEVS)
        };
        assert_eq!(errors("{ require: [a], count: { a: 2 } }"), "");
        for rt in [
            "{ require: [a], count: { a: 1 } }",
            "{ require: [a], count: { b: 2 } }",
            "{ expect_none: true, count: { a: 2 } }",
        ] {
            assert!(errors(rt).contains("realtime.count"), "{rt}");
        }
    }

    /// K-G3-7: `forbid` is allowed with `require` (and only with it), is a subset of `expect_events`, does not
    /// overlap `require`, is not combined with `expect_none`, and `within_ms` ≥ 500.
    #[test]
    fn realtime_forbid_rules() {
        let yaml = |rt: &str| {
            format!(
                "name: desk/rt\nmilestone: M4\nsteps:\n  - name: a\n    request: {{ method: POST, path: /x }}\n    \
                 realtime: {rt}\n    expect_same: [status, realtime]\n"
            )
        };
        let ok = |rt: &str| assert_eq!(errors_of("desk/rt", &yaml(rt), DEVS), "", "{rt}");
        ok(
            "{ expect_events: [doc_update, list_update], require: [list_update], forbid: [doc_update] }",
        );
        // Without expect_events all events are collected, so any name can be forbidden.
        ok("{ require: [doc_update], forbid: [list_update] }");
        ok("{ require: [doc_update], forbid: [list_update], within_ms: 500 }");
        let bad = |rt: &str, needle: &str| {
            let e = errors_of("desk/rt", &yaml(rt), DEVS);
            assert!(e.contains(needle), "{rt}: `{needle}` is not in: {e}");
        };
        bad(
            "{ expect_events: [list_update], require: [list_update], forbid: [doc_update] }",
            "realtime.forbid: `doc_update` is not in expect_events",
        );
        bad(
            "{ require: [list_update], forbid: [list_update] }",
            "`list_update` is also in require",
        );
        bad(
            "{ require: [list_update], forbid: [doc_update, doc_update] }",
            "realtime.forbid: `doc_update` is empty or duplicate",
        );
        bad(
            "{ require: [list_update], forbid: [\"\"] }",
            "realtime.forbid: `` is empty or duplicate",
        );
        bad(
            "{ expect_none: true, forbid: [doc_update] }",
            "expect_none cannot be combined with forbid",
        );
        // A ban alone is not a per-side assertion (K-G2-12): still rejected, with the forbid message and the old
        // message.
        bad(
            "{ forbid: [doc_update] }",
            "realtime.forbid must come with require",
        );
        bad(
            "{ forbid: [doc_update] }",
            "realtime without a per-side assertion",
        );
        bad(
            "{ require: [list_update], forbid: [doc_update], within_ms: 499 }",
            "forbid with within_ms < 500",
        );
        // An unknown key is still rejected at load time (the misspelling `forbidden` is not silently ignored).
        let e = serde_yaml_ng::from_str::<Scenario>(&yaml(
            "{ require: [list_update], forbidden: [doc_update] }",
        ))
        .unwrap_err()
        .to_string();
        assert!(e.contains("forbidden"), "{e}");
    }

    #[test]
    fn captures_define_vars_for_later_steps() {
        let l = loaded(
            "desk/ok",
            r#"
name: desk/ok
as: Administrator
steps:
  - name: a
    request: { method: GET, path: /a }
    expect_same: [status]
    capture: { docname: body.name }
  - name: b
    request: { method: GET, path: "/b/${docname}", headers: { Origin: "${origin}" } }
    expect_same: [status]
"#,
        );
        assert!(validate_one(&l, &ValidateCtx::default()).is_empty());
        // `db_check.where` may use a capture of the same step (taken before the dump); the request may not.
        let l = loaded(
            "desk/ok",
            r#"
name: desk/ok
steps:
  - name: a
    request: { method: GET, path: "/a/${n}" }
    expect_same: [status]
    capture: { n: body.name }
    db_check: [{ table: tabX, where: "name = '${n}'" }]
"#,
        );
        let e = validate_one(&l, &ValidateCtx::default()).join("\n");
        assert!(e.contains("path: variable `${n}`"), "{e}");
        assert!(!e.contains("db_check where"), "{e}");
    }

    #[test]
    fn m3_schema_parses_and_validates() {
        let yaml = r#"
name: write/naming/x
as: Administrator
milestone: M3
isolation: reset
volatile: ['KTS-\d{5}(-\d+)?']
db_diff: { mode: off, deviation: DEV-9 }
vars: { t: "e2e-${uniq}-ser", u: "${t}-2" }
steps:
  - name: a
    request: { method: POST, path: /api/resource/KT Simple, json: { title: "${u}" } }
    expect_same: [status]
    db_check:
      - { table: tabVersion, where: "docname = '${t}'", settle: 5000 }
      - { table: __Auth, where: "name = '${t}'", decrypt: [password] }
"#;
        let l = loaded("write/naming/x", yaml);
        assert_eq!(l.scenario.isolation(), Isolation::Reset);
        assert_eq!(
            l.scenario.db_diff.as_ref().map(DbDiff::mode),
            Some(DbDiffMode::Off)
        );
        let st = &l.scenario.steps[0];
        assert_eq!(st.db_check[0].settle(), Some(5000));
        assert_eq!(st.db_check[1].decrypt(), ["password"]);
        assert_eq!(errors_of("write/naming/x", yaml, DEVS), "");
        // Defaults: shared, without db_diff.
        let plain = loaded(
            "read/x",
            "name: read/x\nsteps:\n  - name: a\n    request: { method: GET, path: /x }\n    expect_same: [status]\n",
        );
        assert_eq!(plain.scenario.isolation(), Isolation::Shared);
        assert!(plain.scenario.db_diff.is_none());
        // serde rejects unknown values.
        for bad in [
            "name: x\nisolation: fresh\nsteps: []\n",
            "name: x\ndb_diff: maybe\nsteps: []\n",
            "name: x\ndb_diff: { mode: off, why: x }\nsteps: []\n",
            "name: x\nsteps:\n  - name: a\n    request: { method: GET, path: /x }\n    expect_same: [status]\n    db_check: [{ table: t, settl: 1 }]\n",
        ] {
            assert!(serde_yaml_ng::from_str::<Scenario>(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn m3_schema_errors() {
        let yaml = r#"
name: write/delete/x
volatile: ['KTS-(', '\d*', 'ok-\d+', 'ok-\d+']
db_diff: off
vars: { uniq: x, a: "${b}", b: "e2e-tetap" }
steps:
  - name: a
    request:
      method: POST
      path: /api/resource/KT Simple/e2e-nama
      json: { title: "E2E-judul", items: [{ note: "e2e-${uniq}-ok" }] }
    expect_same: [status]
    db_check:
      - tabVersion
      - { table: tabVersion, settle: 0 }
      - { table: tabVersion, settle: 5001 }
      - { table: __Auth, settle: 10, columns: [name], decrypt: [password, password, "pass word"] }
"#;
        let e = errors_of("write/delete/x", yaml, DEVS);
        for needle in [
            "volatile `KTS-(`: regex",
            "volatile `\\d*`: regex matches the empty string",
            "duplicate volatile `ok-\\d+`",
            "db_diff `off` must have the form",
            "vars.uniq: built-in variable name",
            "vars.a: variable `${b}` is not defined",
            "vars.b: `e2e-tetap`: e2e data in write/** must contain `${uniq}`",
            "path: `/api/resource/KT Simple/e2e-nama`",
            "json: `E2E-judul`",
            "db_check tabVersion: write/delete/** requires `settle`",
            "settle 0 outside 1..=5000",
            "settle 5001 outside 1..=5000",
            "duplicate decrypt `password`",
            "decrypt `pass word`: invalid column name",
            "decrypt `password` is not in columns",
        ] {
            assert!(e.contains(needle), "`{needle}` is not in:\n{e}");
        }
        assert!(!e.contains("e2e-${uniq}-ok"), "{e}");
        // Outside write/** the rules on e2e data and on settle for deletes do not apply.
        let desk = yaml.replace("write/delete/x", "desk/x");
        let e = errors_of("desk/x", &desk, DEVS);
        assert!(!e.contains("must contain `${uniq}`"), "{e}");
        assert!(!e.contains("requires `settle`"), "{e}");
        // Long form of db_diff.
        let dd = |v: &str| {
            format!(
                "name: read/x\ndb_diff: {v}\nsteps:\n  - name: a\n    request: {{ method: GET, path: /x }}\n    expect_same: [status]\n"
            )
        };
        assert_eq!(errors_of("read/x", &dd("auto"), DEVS), "");
        assert_eq!(
            errors_of("read/x", &dd("{ mode: off, reason: job oracle }"), DEVS),
            ""
        );
        for (v, needle) in [
            (
                "{ mode: off, reason: \"  \" }",
                "requires reason (not empty) or deviation",
            ),
            ("{ mode: auto, reason: x }", "only for mode off"),
            ("{ mode: off, deviation: DEV-3 }", "already revoked"),
            (
                "{ mode: off, deviation: DEV-77 }",
                "not found in docs/deviations.md",
            ),
            ("{ mode: off, deviation: dev }", "invalid"),
        ] {
            let e = errors_of("read/x", &dd(v), DEVS);
            assert!(e.contains(needle), "{v}: {e}");
        }
    }

    #[test]
    fn dev_row_needs_exact_number() {
        assert!(dev_row("| DEV-6 | a |", "DEV-6").is_some());
        assert!(dev_row("| DEV-61 | a |", "DEV-6").is_none());
        assert!(dev_row("text DEV-6 only", "DEV-6").is_none());
        assert!(is_revoked("| DEV-3 | **Dicabut di M1.** x | y |"));
        assert!(!is_revoked("| DEV-9 | Flow, **Dicabut** di tengah | y |"));
        assert_eq!(milestone_rank("M10"), Some(10));
        assert!(is_milestone("M1") && !is_milestone("M") && !is_milestone("1"));
    }

    #[test]
    fn rel_name_uses_forward_slashes() {
        assert_eq!(
            rel_name(
                Path::new("scenarios"),
                Path::new("scenarios/desk/login.yaml")
            ),
            "desk/login"
        );
    }

    /// `data/{reset-only,ddl}-doctypes.txt`: the initial content equals the M5 constants, and the loader rejects a
    /// misspelled list (including an empty one) instead of silently turning off the guard.
    #[test]
    fn risky_doctype_list_from_data() {
        let sets = parse_risk_doctypes(RESET_ONLY_DOCTYPES, DDL_DOCTYPES).unwrap();
        for dt in [
            "User",
            "Role",
            "Has Role",
            "User Permission",
            "Custom DocPerm",
            "DocPerm",
            "Scheduled Job Type",
            "System Settings",
            "Website Settings",
            "Tag",
            "Customize Form",
            "Session Default Settings",
        ] {
            assert!(sets.reset_only.contains(dt), "{dt}");
        }
        for dt in ["Custom Field", "DocType"] {
            assert!(sets.ddl.contains(dt), "{dt}");
        }
        let list = |text: &'static str| parse_doctype_list("x.txt", text);
        assert_eq!(
            list("# comment\nA\n\nB C\n").unwrap(),
            DoctypeSet::from(["A", "B C"])
        );
        for (text, want) in [
            ("", "empty"),
            ("# only comments\n", "empty"),
            ("A\nA\n", "duplicate"),
            ("B\nA\n", "not sorted"),
            ("A \n", "spaces at the edges"),
            (" A\n", "spaces at the edges"),
            ("A # note\n", "comments are only lines"),
            ("A\tDDL\n", "one DocType per line"),
        ] {
            let e = list(text).unwrap_err();
            assert!(
                e.starts_with("data/x.txt") && e.contains(want),
                "{text:?}: {e}"
            );
        }
        let e = parse_risk_doctypes("A\nB\n", "B\n").unwrap_err();
        assert!(e.contains("`B` is also in ddl-doctypes.txt"), "{e}");
    }

    /// Counter stores that are written directly are only allowed in `reset`.
    #[test]
    fn counter_steps_only_in_reset() {
        let sc = |iso: &str, req: &str| {
            format!(
                "name: read/x\nmilestone: M6\nisolation: {iso}\nas: Administrator\nsteps:\n  - name: a\n    request: {req}\n    expect_same: [status]\n"
            )
        };
        let dnr = "{ method: PUT, path: /api/resource/Document Naming Rule/kt-rule-naming, json: { counter: 7 } }";
        let start = "{ method: POST, path: /api/method/run_doc_method, form: { method: update_series_start, docs: '{\"doctype\": \"Document Naming Settings\"}' } }";
        let read = "{ method: POST, path: /api/method/run_doc_method, form: { method: get_current, docs: '{\"doctype\": \"Document Naming Settings\"}' } }";
        for req in [dnr, start] {
            let e = errors_of("read/x", &sc("shared", req), DEVS);
            assert!(e.contains("(counter) only in `isolation: reset`"), "{e}");
            assert_eq!(errors_of("read/x", &sc("reset", req), DEVS), "");
        }
        assert_eq!(errors_of("read/x", &sc("shared", read), DEVS), "");
    }

    /// Literal SMTP server addresses are rejected in all request forms; `${smtp_host}`/`${smtp_port}` and dead
    /// addresses are valid.
    #[test]
    fn literal_smtp_address_rejected() {
        let sc = |req: &str| -> Scenario {
            serde_yaml_ng::from_str(&format!(
                "name: read/x\nmilestone: M6\nisolation: reset\nas: Administrator\nsteps:\n  - name: a\n    request: {req}\n    expect_same: [status]\n"
            ))
            .unwrap()
        };
        let json = |host: &str, port: &str| {
            format!(
                "{{ method: POST, path: /api/resource/Email Account, json: {{ smtp_server: \"{host}\", smtp_port: \"{port}\" }} }}"
            )
        };
        let count = |req: &str| sink_literals(&sc(req)).len();
        for (host, port, n) in [
            ("${smtp_host}", "${smtp_port}", 0),
            ("127.0.0.2", "9", 0),
            ("mati.invalid", "587", 0),
            ("", "", 0),
            ("127.0.0.1", "20083", 2),
            ("${smtp_host}", "20083", 1),
            ("172.18.0.1", "${smtp_port}", 1),
            ("smtp.example.com", "", 1),
            ("${host}", "${smtp_port}", 1),
        ] {
            assert_eq!(count(&json(host, port)), n, "{host}:{port}");
        }
        for (req, n) in [
            // Documents as JSON text in a form, also those that are not valid JSON because of `${n}` in the position of
            // a number.
            (
                r#"{ method: POST, path: /api/method/frappe.desk.form.save.savedocs, form: { doc: '{"doctype": "Email Account", "smtp_server": "127.0.0.1", "smtp_port": 20084}' } }"#,
                2,
            ),
            (
                r#"{ method: POST, path: /api/method/frappe.desk.form.save.savedocs, form: { doc: '{"idx": ${n}, "smtp_server": "${smtp_host}", "smtp_port": 20084}' } }"#,
                1,
            ),
            (
                r#"{ method: POST, path: /api/method/frappe.desk.form.save.savedocs, form: { doc: '{"idx": ${n}, "smtp_server": "127.0.0.2", "smtp_port": 9}' } }"#,
                0,
            ),
            (
                r#"{ method: POST, path: /x, body: "smtp_server=10.0.0.1&smtp_port=20083", headers: { Content-Type: application/x-www-form-urlencoded } }"#,
                2,
            ),
            (
                r#"{ method: POST, path: /api/method/frappe.client.set_value, form: { doctype: Email Domain, name: x, fieldname: smtp_port, value: 20083 } }"#,
                1,
            ),
            (
                r#"{ method: POST, path: /api/method/frappe.client.insert_many, json: { docs: [{ doctype: Email Account, smtp_server: 127.0.0.1 }] } }"#,
                1,
            ),
            (
                r#"{ method: GET, path: /api/resource/Email Account, query: { fields: '["smtp_server","smtp_port"]' } }"#,
                0,
            ),
        ] {
            assert_eq!(count(req), n, "{req}: {:?}", sink_literals(&sc(req)));
        }
        // Takes part in `--check`, and `${smtp_*}` are known as built-in variables.
        let yaml = |req: &str| {
            format!(
                "name: read/x\nmilestone: M6\nisolation: reset\nas: Administrator\nsteps:\n  - name: a\n    request: {req}\n    expect_same: [status]\n"
            )
        };
        let e = errors_of("read/x", &yaml(&json("127.0.0.1", "20083")), DEVS);
        assert!(e.contains("smtp_port `20083` is a literal"), "{e}");
        assert_eq!(
            errors_of("read/x", &yaml(&json("${smtp_host}", "${smtp_port}")), DEVS),
            ""
        );
        assert!(uses_smtp_sink(&sc(&json("${smtp_host}", "9"))));
        assert!(!uses_smtp_sink(&sc(&json("127.0.0.2", "9"))));
    }

    /// Repeat of the G4 dress rehearsal: only a step that calls `activate_scheduler` (method v1/v2, query ignored)
    /// makes the runner watch the tick of the oracle's scheduler; since M6 also a step that creates an email queue or a
    /// Prepared Report.
    #[test]
    fn activates_scheduler_only_activation_methods() {
        let sc = |path: &str| {
            loaded(
                "write/x",
                &format!(
                    "name: write/x\nmilestone: M5\nisolation: reset\nas: Administrator\nsteps:\n  - name: a\n    \
                     request: {{ method: GET, path: /api/method/frappe.utils.scheduler.get_scheduler_status }}\n    \
                     expect_same: [status]\n  - name: b\n    request: {{ method: POST, path: {path} }}\n    \
                     expect_same: [status]\n"
                ),
            )
            .scenario
        };
        assert!(activates_scheduler(&sc(
            "/api/method/frappe.utils.scheduler.activate_scheduler"
        )));
        assert!(activates_scheduler(&sc(
            "/api/v2/method/frappe.utils.scheduler.activate_scheduler?x=1"
        )));
        assert!(activates_scheduler(&sc(
            "/api/v1/method/frappe.utils.scheduler.activate_scheduler"
        )));
        assert!(!activates_scheduler(&sc(
            "/api/method/frappe.utils.scheduler.get_scheduler_status"
        )));
        assert!(!activates_scheduler(&sc(
            "/api/resource/System%20Settings/System%20Settings"
        )));
        // Scheduled jobs process the email queue and Prepared Reports; reading them does not count.
        for (path, why) in [
            ("/api/resource/Email%20Account", "write Email Account"),
            ("/api/v2/document/Email%20Queue", "write Email Queue"),
            ("/api/resource/Prepared%20Report", "write Prepared Report"),
            (
                "/api/method/frappe.core.doctype.prepared_report.prepared_report.make_prepared_report",
                "make_prepared_report",
            ),
            (
                "/api/v2/method/Prepared%20Report/make_prepared_report",
                "make_prepared_report",
            ),
        ] {
            assert_eq!(scheduler_reason(&sc(path)).as_deref(), Some(why), "{path}");
        }
        assert!(!activates_scheduler(&sc("/api/resource/Email%20Template")));
        let read = "name: read/x\nsteps:\n  - name: a\n    request: { method: GET, path: /api/resource/Email Queue }\n    expect_same: [status]\n";
        assert!(!activates_scheduler(&loaded("read/x", read).scenario));
    }

    fn oe_problems(rel: &str, head: &str, path: &str) -> Vec<String> {
        let yaml = format!(
            "name: {rel}\nmilestone: M6\n{head}steps:\n  - name: x\n    request: {{ method: POST, path: \"{path}\", json: {{ a: 1 }} }}\n    expect_same: [status]\n"
        );
        let l = Loaded {
            path: PathBuf::from(format!("scenarios/{rel}.yaml")),
            rel: rel.to_owned(),
            scenario: serde_yaml_ng::from_str(&yaml).unwrap(),
            generated: false,
        };
        validate(&[l], &ValidateCtx::default())
    }

    /// R0B-3: the marker `oracle: oe`, `site: fresh`, which implies it, and its `--check` rules.
    #[test]
    fn oracle_oe_and_site_fresh_markers() {
        let parse = |head: &str| {
            serde_yaml_ng::from_str::<Scenario>(&format!("name: a\n{head}steps: []\n"))
        };
        let plain = parse("").unwrap();
        assert!(!plain.needs_oe() && !plain.is_fresh());
        assert_eq!(plain.isolation(), Isolation::Shared);
        let oe = parse("oracle: oe\n").unwrap();
        assert!(oe.needs_oe() && !oe.is_fresh());
        assert_eq!(oe.isolation(), Isolation::Shared);
        let fresh = parse("site: fresh\n").unwrap();
        assert!(fresh.needs_oe() && fresh.is_fresh());
        assert_eq!(fresh.isolation(), Isolation::Reset);
        for bad in [
            "oracle: live\n",
            "oracle: OE\n",
            "site: kt\n",
            "oracle: true\n",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }

        let ping = "/api/method/ping";
        assert_eq!(
            oe_problems("newsite/a", "site: fresh\n", ping),
            Vec::<String>::new()
        );
        let e = oe_problems("newsite/a", "oracle: oe\n", ping);
        assert!(
            e.len() == 1 && e[0].contains("requires `site: fresh`"),
            "{e:?}"
        );
        let e = oe_problems("newsite/a", "site: fresh\nisolation: shared\n", ping);
        assert!(
            e.len() == 1 && e[0].contains("always `isolation: reset`"),
            "{e:?}"
        );
        // A Server Script without the marker is rejected, also in `isolation: reset`; with the marker it is valid.
        let ss = "/api/resource/Server Script";
        for head in ["", "isolation: reset\n"] {
            let e = oe_problems("write/server_script/a", head, ss);
            assert!(
                e.len() == 1 && e[0].contains("requires `oracle: oe`"),
                "{e:?}"
            );
        }
        for head in ["oracle: oe\n", "site: fresh\n"] {
            assert_eq!(
                oe_problems("write/server_script/a", head, ss),
                Vec::<String>::new()
            );
        }
    }

    /// K-M6-13 items 1 and 2: `--check` rejects a `seed:` outside its contract.
    #[test]
    fn seed_outside_contract_rejected() {
        let row = "seed:\n  - { table: tabServer Script, values: { name: s1, disabled: 0, script: \"x = 1\", module: null } }\n";
        let check = |head: &str, seed: &str| {
            oe_problems("write/x/a", &format!("{head}{seed}"), "/api/method/ping")
        };
        let ok = "oracle: oe\nisolation: reset\n";
        assert_eq!(check(ok, row), Vec::<String>::new());
        assert_eq!(check("site: fresh\n", row), Vec::<String>::new());
        assert_eq!(check("", "seed: []\n"), Vec::<String>::new());

        for (head, seed, want) in [
            (
                "isolation: reset\n",
                row,
                "seed: requires `oracle: oe` or `site: fresh`",
            ),
            ("oracle: oe\n", row, "seed: requires `isolation: reset`"),
            (
                "oracle: oe\nisolation: shared\n",
                row,
                "seed: requires `isolation: reset`",
            ),
            (
                ok,
                "seed: [{ table: tabUser, values: { name: a } }]\n",
                "table outside SEED_TABLES",
            ),
            (
                ok,
                "seed: [{ table: Server Script, values: { name: a } }]\n",
                "table outside SEED_TABLES",
            ),
            (
                ok,
                "seed: [{ table: tabServer Script, values: {} }]\n",
                "`values` is empty",
            ),
            (
                ok,
                "seed: [{ table: tabServer Script, values: { name: \"e2e-${uniq}\" } }]\n",
                "`name`: the value must be a literal",
            ),
            (
                ok,
                "seed: [{ table: tabServer Script, values: { name: [a] } }]\n",
                "`name`: the value must be a string, a number, or null",
            ),
            (
                ok,
                "seed: [{ table: tabServer Script, values: { name: a, disabled: true } }]\n",
                "`disabled`: the value must be a string, a number, or null",
            ),
        ] {
            let e = check(head, seed);
            assert!(e.len() == 1 && e[0].contains(want), "{head}{seed}: {e:?}");
        }
        // The schema does not know other keys (e.g. a conditional UPDATE).
        assert!(
            serde_yaml_ng::from_str::<SeedRow>("{ table: t, values: { a: 1 }, where: x }").is_err()
        );
    }
}
