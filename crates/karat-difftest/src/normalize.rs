//! Normalization of responses and table dumps before they are compared.
//!
//! Rules (SPEC "Normalisasi" + `docs/m1/gaps.md` §6, details in `docs/difftest.md`):
//!
//! 1. JSON bodies are parsed; `_server_messages`/`_debug_messages` (a JSON string that holds JSON
//!    strings) are parsed at two levels. The `Allow` header is sorted per token (a set) and the virtual root
//!    `error_shape` (ADR 0002) is computed from the body before the masks.
//! 2. Masks: `exc` and `errors[*].exception` (v2) → `<EXC>`, `__frappe_exc_id` → `<EXC_ID>`,
//!    `Execution time: <number> ms` in `_debug_messages`/`debug[*].message` → `Execution time: <MS>`, secret values
//!    of a side (sid, CSRF token) → `<SID>`/`<CSRF>`, `sha256(sid)` → `<SID_HASH>`, the origin and host of a side →
//!    `<ORIGIN>`/`<HOST>`, and per-side values that the runner registers (M3 S3): `${uniq}` in a self-check →
//!    `<UNIQ>`, client IP → `<CLIENT_IP>`, the DB name in MariaDB messages → `<DB>`. Then `volatile` (self-check
//!    only): matches of the scenario's regexes → `<Sn>`.
//! 3. Tokens: timestamp `YYYY-MM-DD HH:MM:SS[.f]` → `<TSn>` (numbered per value, its form
//!    is part of the placeholder), HTTP date → `<HTTPDATE>`, Frappe hash name (10 characters
//!    `[0-9a-v]`, or 56 hex) → `<Hn>`. Numbers are given in order of appearance per side
//!    (a walk with sorted keys, so independent of the emission order) and last for
//!    one scenario. A token that occurs **on both sides** in the same step is left
//!    literal: values from the snapshot (DocField names, `creation` of seeds) are still compared exactly.
//!    The exception is a timestamp with microseconds that was formed during the run ([`SideNorm::is_fresh`]) and is
//!    never equal in aligned positions: both sides run concurrently, so that is a coincidence.
//!
//! A hash name is recognized from a string that has the shape of a hash **as a whole**, or from a token inside
//! a text that contains digits and letters. Ordinary ten-letter words of `a-v` inside a text
//! (`must-revalidate`, `navigation`) are not masked. Hash names without digits (~2.4%) are still
//! recognized because they occur as whole values (`"name"`), and are then mapped in `raw` too. Names without
//! digits that only occur in a text, and names of digits only, need structural evidence from both
//! sides ([`paired_hashes`]): a `_get_timestamp_prefix` time prefix that matches the request window of
//! the step ([`ReqWindow`]), paired with the token in the same position on the other side (G5-INT-2, K29).

use indexmap::{IndexMap, IndexSet};
use regex::{Captures, Regex};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::sync::OnceLock;

#[derive(Debug, thiserror::Error)]
pub enum NormalizeError {
    #[error("invalid internal regex: {0}")]
    Regex(#[from] regex::Error),
}

struct Patterns {
    token: Regex,
    exc_raw: Regex,
    exc_id_raw: Regex,
    exec_time: Regex,
    nginx_etag: Regex,
    traceback_html: Regex,
}

/// ETag of an nginx static file (`ngx_http_set_etag`): `"<mtime hex>-<size hex>"`, `W/` when weakened (gzip).
const NGINX_ETAG_RE: &str = r#"^(W/)?"([0-9a-f]+)-([0-9a-f]+)"$"#;
/// Placeholder for the mtime part of an nginx ETag (H7): only the size is compared.
pub const ETAG_MTIME_PH: &str = "<MTIME>";

/// Traceback block of ErrorPage (`frappe/www/error.html`:
/// `<div class="error-content hidden"><pre><code>{{ error }}`), filled with the Python traceback when
/// `allow_error_traceback` (www.md 7.2).
const TRACEBACK_HTML_RE: &str =
    r#"(?s)(<div class="error-content hidden">\s*<pre><code>).*?(</code></pre>)"#;
pub const TRACEBACK_PH: &str = "<TRACEBACK>";

/// Limit on the depth of a JSON body (H6, acceptance 5.7): checked iteratively before the parse without serde's
/// recursion limit.
pub const MAX_JSON_DEPTH: usize = 2_000;

/// Stack of the parse/normalize/diff/drop thread (H6): a `Value` as deep as [`MAX_JSON_DEPTH`] needs recursion in
/// serde, `expand_embedded`, the normalizer, `diff`, and `Drop`; the default thread has only 2 MiB.
pub const BIG_STACK: usize = 64 * 1024 * 1024;

/// `database/database.py: Database.sql`: `frappe.log(f"Execution time: {ms:.3f} ms")` (`debug=1`).
/// Only the exact upstream format (three decimals) is masked; other formats stay visible.
const EXEC_TIME_RE: &str = r"Execution time: \d+\.\d{3} ms";
const EXEC_TIME_PH: &str = "Execution time: <MS>";

const TOKEN_RE: &str = r"(?P<ts>\d{4}-\d{2}-\d{2}[ T]\d{2}:\d{2}:\d{2}(?:\.\d{1,9})?)|(?P<http>(?:Mon|Tue|Wed|Thu|Fri|Sat|Sun), \d{2}[ -](?:Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec)[ -]\d{4} \d{2}:\d{2}:\d{2} GMT)|(?P<word>[0-9A-Za-z_]+)";

fn patterns() -> Result<&'static Patterns, NormalizeError> {
    static P: OnceLock<Patterns> = OnceLock::new();
    if let Some(p) = P.get() {
        return Ok(p);
    }
    let p = Patterns {
        token: Regex::new(TOKEN_RE)?,
        exc_raw: Regex::new(r#""exc"\s*:\s*"(?:[^"\\]|\\.)*""#)?,
        exc_id_raw: Regex::new(r#"(__frappe_exc_id(?:\\)*"\s*:\s*(?:\\)*")[0-9a-f]+"#)?,
        exec_time: Regex::new(EXEC_TIME_RE)?,
        nginx_etag: Regex::new(NGINX_ETAG_RE)?,
        traceback_html: Regex::new(TRACEBACK_HTML_RE)?,
    };
    Ok(P.get_or_init(|| p))
}

/// Request for an uploaded site file (`/files/…`, `/private/files/…`, H7): only for these responses is the nginx
/// ETag compared by its size part alone ([`mask_file_etag`]). Assets `/assets/…` are copied with their mtime kept,
/// so their whole ETag is still compared (`www/assets`).
pub fn is_site_file_path(path: &str) -> bool {
    path.starts_with("/files/") || path.starts_with("/private/files/")
}

/// H7: the ETag of an nginx static file (`ngx_http_set_etag`) in the response for an uploaded file: the mtime part
/// becomes [`ETAG_MTIME_PH`], because the file is written at a different time per side; the size is still compared.
/// The drift of `Last-Modified` is still checked against `ts_tolerance` (token `<HTTPDATE>`). ETags of another form
/// are not touched.
pub fn mask_file_etag(doc: &mut Value) -> Result<(), NormalizeError> {
    let p = patterns()?;
    if let Some(Value::Object(h)) = doc.get_mut("headers")
        && let Some(Value::Array(etags)) = h.get_mut("etag")
    {
        for e in etags.iter_mut() {
            if let Value::String(s) = e
                && let Some(c) = p.nginx_etag.captures(s)
            {
                *s = format!(
                    "{}\"{ETAG_MTIME_PH}-{}\"",
                    c.get(1).map_or("", |m| m.as_str()),
                    &c[3]
                );
            }
        }
    }
    Ok(())
}

/// Maximum nesting depth of `[`/`{` in a JSON text, scanned iteratively (strings and escapes are skipped). Text
/// that is not valid JSON still gives a number (the parse judges whether it is valid).
pub fn json_depth(raw: &str) -> usize {
    let (mut depth, mut max, mut in_str, mut esc) = (0usize, 0usize, false, false);
    for b in raw.bytes() {
        if in_str {
            match (esc, b) {
                (true, _) => esc = false,
                (false, b'\\') => esc = true,
                (false, b'"') => in_str = false,
                _ => {}
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'[' | b'{' => {
                depth += 1;
                max = max.max(depth);
            }
            b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    max
}

/// Parse JSON without serde's recursion limit of 128 (`Deserializer::disable_recursion_limit`, feature
/// `unbounded_depth`), with the explicit limit [`MAX_JSON_DEPTH`]. A caller with a deep `Value` must be on a thread
/// with the stack [`BIG_STACK`].
pub fn parse_json(raw: &str) -> Result<Value, String> {
    let depth = json_depth(raw);
    if depth > MAX_JSON_DEPTH {
        return Err(format!("depth {depth} exceeds the limit {MAX_JSON_DEPTH}"));
    }
    let mut de = serde_json::Deserializer::from_str(raw);
    de.disable_recursion_limit();
    let v =
        serde::Deserialize::deserialize(&mut de).map_err(|e: serde_json::Error| e.to_string())?;
    de.end().map_err(|e| e.to_string())?;
    Ok(v)
}

/// Run `f` on a thread with the stack [`BIG_STACK`] (H6) and wait for its result.
pub fn on_big_stack<T: Send + 'static>(
    name: &str,
    f: impl FnOnce() -> T + Send + 'static,
) -> std::io::Result<T> {
    std::thread::Builder::new()
        .name(name.to_owned())
        .stack_size(BIG_STACK)
        .spawn(f)?
        .join()
        .map_err(|_| std::io::Error::other(format!("thread {name} panicked")))
}

/// Frappe hash name as a whole value: `make_autoname("hash")` (10 base32hex characters,
/// `model/naming.py: make_autoname`) or `frappe.generate_hash()` (56 hex). It must contain
/// letters, so that 10-digit numbers (epoch, `_version_number`) are not masked too.
pub fn is_hash_like(w: &str) -> bool {
    let b = w.as_bytes();
    let has_letter = b.iter().any(u8::is_ascii_lowercase);
    match b.len() {
        10 => {
            has_letter
                && b.iter()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'v').contains(c))
        }
        56 => {
            has_letter
                && b.iter()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(c))
        }
        _ => false,
    }
}

/// Hash token inside a text: like [`is_hash_like`], and it must contain digits.
pub fn is_hash_like_embedded(w: &str) -> bool {
    is_hash_like(w) && w.bytes().any(|c| c.is_ascii_digit())
}

/// Shape of a `make_autoname("hash")` name without conditions on its composition: 10 characters `[0-9a-v]` (may be
/// all digits or all letters). The shape alone is no evidence; see [`HashRule`] and [`paired_hashes`].
fn is_name10_shape(w: &str) -> bool {
    w.len() == 10
        && w.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'v').contains(&c))
}

/// Any hash shape ([`is_name10_shape`] or the 56 hex of `generate_hash`), for tokens that already have evidence.
fn is_hash_shape(w: &str) -> bool {
    is_name10_shape(w)
        || (w.len() == 56
            && w.bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)))
}

/// One cycle of the time prefix of a hash name: three base32hex characters = 15 bits of deciseconds (`32**3`).
pub(crate) const TS_PREFIX_PERIOD: i64 = 32 * 32 * 32;

/// Time prefix of a name of 10 base32hex characters ([`is_name10_shape`]): the first three characters as
/// deciseconds modulo [`TS_PREFIX_PERIOD`] (`model/naming.py: _get_timestamp_prefix`). `None` for other shapes.
pub(crate) fn name_ts_prefix(w: &str) -> Option<i64> {
    if !is_name10_shape(w) {
        return None;
    }
    let digit = |c: u8| -> i64 {
        if c.is_ascii_digit() {
            i64::from(c - b'0')
        } else {
            i64::from(c - b'a') + 10
        }
    };
    let b = w.as_bytes();
    Some(digit(b[0]) * 1024 + digit(b[1]) * 32 + digit(b[2]))
}

/// Slack (deciseconds) at both ends of [`ReqWindow`]. The oracle (container) and Karat use the same host clock
/// (`CLOCK_REALTIME`), so a name made during the request is always within `[start, end]`; the slack only
/// covers rounding and small clock corrections.
const WINDOW_SLACK_DS: i64 = 2;

/// Time window of one request on one side, in Unix deciseconds (`int(time.time() * 10)`), measured by the runner
/// right before the connection is opened and after the body is fully received ([`crate::http::send`]).
///
/// Structural evidence for hash names that the step has just made: `frappe/model/naming.py: make_autoname("hash")`
/// = `(_get_timestamp_prefix() + _generate_random_string(7))[:10]`. `_get_timestamp_prefix` = `request_part` (the
/// last character of the `frappe.monitor` trace id, empty when `frappe.conf.monitor` is off: the oracle does not
/// send `X-Frappe-Request-Id`, Karat has no monitor, S-HTTP-13) + the last three characters of
/// `b32hexencode((int(time.time() * 10) % 32**4).to_bytes(5, "big"))`, that is the lowest 15 bits of the
/// deciseconds at which the name was made. So the first three characters of a name made during this request, read
/// as a base32hex number, equal one of the deciseconds in the window (modulo `32**3`). An ordinary word or another
/// number only matches by chance, with probability `(window width) / 32768`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReqWindow {
    pub start_ds: i64,
    pub end_ds: i64,
}

impl ReqWindow {
    /// Window from two wall clock times (start, end). A time before the Unix epoch does not happen; it is read as 0.
    pub fn from_times(start: std::time::SystemTime, end: std::time::SystemTime) -> Self {
        let ds = |t: std::time::SystemTime| {
            t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| {
                i64::try_from(d.as_millis() / 100).unwrap_or(i64::MAX)
            })
        };
        Self {
            start_ds: ds(start),
            end_ds: ds(end),
        }
    }

    /// True when the first three characters of `w` (a name of 10 base32hex characters) are a time prefix that can have
    /// been made within the window. A reversed window, or one as wide as a full cycle (54.6 minutes), is no evidence.
    fn admits(&self, w: &str) -> bool {
        let Some(v) = name_ts_prefix(w) else {
            return false;
        };
        let lo = self.start_ds.saturating_sub(WINDOW_SLACK_DS);
        let hi = self.end_ds.saturating_add(WINDOW_SLACK_DS);
        let span = hi.saturating_sub(lo);
        if !(0..TS_PREFIX_PERIOD).contains(&span) {
            return false;
        }
        (v - lo).rem_euclid(TS_PREFIX_PERIOD) <= span
    }
}

/// Hash recognition rules for one side in one step.
struct HashRule<'a> {
    /// Strings that have the shape of a hash as a whole in this document, plus the tokens that are paired with a
    /// token on the other side ([`paired_hashes`]).
    whole: HashSet<String>,
    /// Hashes that were already mapped in an earlier step.
    known: &'a IndexMap<String, String>,
    /// Cross-table evidence of the full dbdiff ([`SideNorm::add_hash_evidence`], K-G1-4); empty elsewhere.
    evidence: &'a HashSet<String>,
    /// Request window of this step on this side (time prefix evidence, only used by [`paired_hashes`]).
    window: Option<ReqWindow>,
}

impl<'a> HashRule<'a> {
    /// Initial rules of side `side` for document `v`: whole values, the map of earlier steps, and the request window.
    fn of(v: &Value, side: &'a SideNorm) -> Self {
        let mut whole = HashSet::new();
        whole_values(v, &mut whole);
        Self {
            whole,
            known: &side.hashes,
            evidence: &side.evidence,
            window: side.window,
        }
    }

    fn is_hash(&self, w: &str) -> bool {
        is_hash_like_embedded(w)
            || (is_hash_shape(w)
                && (self.whole.contains(w)
                    || self.known.contains_key(w)
                    || self.evidence.contains(w)))
    }

    /// A 10-character name whose time prefix matches the request window of this side.
    fn timed(&self, w: &str) -> bool {
        self.window.is_some_and(|win| win.admits(w))
    }
}

fn whole_values(v: &Value, out: &mut HashSet<String>) {
    match v {
        Value::String(s) if is_hash_like(s) => {
            out.insert(s.clone());
        }
        Value::String(s) => embedded_child_names(s, out),
        Value::Array(a) => a.iter().for_each(|x| whole_values(x, out)),
        Value::Object(o) => {
            order_names(o, out);
            o.values().for_each(|x| whole_values(x, out));
        }
        _ => {}
    }
}

/// Property Setters whose value is a list of child row names: `customize_form.py:update_order_property_setter`
/// stores `json.dumps([d.name for d in self.get(fieldname)])` for `links`, `actions`, and `states`. `field_order`
/// holds fieldnames, so it is no evidence.
const ORDER_PROPERTIES: [&str; 3] = ["links_order", "actions_order", "states_order"];

/// Child row names in the `value` of an order Property Setter ([`ORDER_PROPERTIES`]), both in the row itself and in
/// the `data` of its Deleted Document ([`embedded_child_names`]). After the child row and its Property Setter are
/// deleted, the name only remains there. M6 gate run `20261222T114350Z` (full dbdiff after
/// `write/customize/links_actions_states`): `cpbbkemrjk` on the oracle and `cpbfjlmmpv` on Karat, both without
/// digits.
fn order_names(o: &Map<String, Value>, out: &mut HashSet<String>) {
    let text = |k: &str| o.get(k).and_then(Value::as_str);
    if !text("property").is_some_and(|p| ORDER_PROPERTIES.contains(&p)) {
        return;
    }
    let names = text("value").and_then(|v| serde_json::from_str::<Vec<String>>(v).ok());
    out.extend(names.into_iter().flatten().filter(|n| is_name10_shape(n)));
}

/// Length limit of the embedded JSON text that [`embedded_child_names`] parses (the `data` of the Deleted Document
/// of a large document is still below it; longer text is skipped, without evidence).
const EMBEDDED_JSON_MAX: usize = 1 << 20;

/// Child row names in embedded JSON (e.g. the `data` column of Deleted Document = `doc.as_json()`,
/// `frappe/model/delete_doc.py:add_to_deleted_document`): an object with `parent`, `parenttype`, and `parentfield`
/// is a child row, and its name is always `make_autoname("hash", doctype)` (`frappe/model/naming.py: set_new_name`,
/// the branch `istable`/without a rule), so a `name` value of 10 base32hex characters there is a hash name even
/// when it is all letters or all digits. This structural evidence is on a par with a whole value
/// ([`whole_values`]). S18b closing run `20261213T030527Z` (`write/report/save_report_admin` step 6, dbdiff, and
/// full dbdiff): the child row names of Report, oracle `jlipdgsejv` vs Karat `jlkutbqsjt` (both without digits,
/// made in an earlier step, so they do not pass the evidence of the request window), stayed literal. Other objects
/// in embedded JSON give no evidence.
fn embedded_child_names(s: &str, out: &mut HashSet<String>) {
    let t = s.trim_start();
    if !(t.starts_with('{') || t.starts_with('[')) || s.len() > EMBEDDED_JSON_MAX {
        return;
    }
    fn walk(v: &Value, out: &mut HashSet<String>) {
        match v {
            Value::Object(o) => {
                if ["parent", "parenttype", "parentfield"]
                    .iter()
                    .all(|k| o.contains_key(*k))
                    && let Some(Value::String(n)) = o.get("name")
                    && is_name10_shape(n)
                {
                    out.insert(n.clone());
                }
                order_names(o, out);
                o.values().for_each(|x| walk(x, out));
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    if let Ok(v) = serde_json::from_str::<Value>(s) {
        walk(&v, out);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Ts,
    Http,
    Hash,
}

/// The form of a timestamp that goes into the placeholder, so that a wrong precision stays visible.
fn ts_shape(ts: &str) -> String {
    let sep = ts.as_bytes().get(10).copied().unwrap_or(b' ');
    let frac = ts.find('.').map_or(0, |i| ts.len() - i - 1);
    match (sep, frac) {
        (b' ', 6) => String::new(),
        (b' ', 0) => ":s".to_owned(),
        (b' ', n) => format!(":f{n}"),
        (_, n) => format!(":T{n}"),
    }
}

/// Word boundary for masks that must not touch a part of another value (the IP `10.0.2.1` inside `10.0.2.15`, a DB
/// name inside a longer name).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bound {
    /// Plain substring (sid, CSRF, host, origin, `${uniq}`).
    None,
    /// IP address: its neighbours are not `[0-9A-Za-z.:]`.
    Ip,
    /// SQL identifier (DB name): its neighbours are not `[0-9A-Za-z_$]`.
    Ident,
}

impl Bound {
    fn blocks(self, c: char) -> bool {
        match self {
            Bound::None => false,
            Bound::Ip => c.is_ascii_alphanumeric() || c == '.' || c == ':',
            Bound::Ident => c.is_ascii_alphanumeric() || c == '_' || c == '$',
        }
    }
}

#[derive(Debug, Clone)]
struct Mask {
    value: String,
    placeholder: String,
    bound: Bound,
}

/// Normalization state of one side during one scenario.
#[derive(Debug, Clone, Default)]
pub struct SideNorm {
    hashes: IndexMap<String, String>,
    stamps: IndexMap<String, String>,
    /// Replaced as substrings (longest first), with a word boundary when [`Bound`] is not `None`.
    masks: Vec<Mask>,
    /// The scenario's `volatile` regexes (joined as an alternation), active only when the runner sets them
    /// (self-check).
    volatile: Option<Regex>,
    /// Volatile value → `<Sn>` in order of appearance (canonical walk), lasts for the scenario.
    vol: IndexMap<String, String>,
    /// Request window of the step that is being compared (time prefix evidence of hash names, [`ReqWindow`]). The
    /// runner sets it for the response and the `db_check` of that step and then clears it; `None` = no time evidence.
    window: Option<ReqWindow>,
    /// Hash names proven from outside the document that is compared: only in the full dbdiff
    /// (`dbdiff::full_hash_evidence`, K-G1-4), that is 10-character names with letters in a name column of a new row of
    /// this side.
    evidence: HashSet<String>,
    /// Start of the run (Unix seconds) for [`SideNorm::is_fresh`]; `None` = every timestamp may come from the snapshot.
    fresh_since: Option<f64>,
}

/// Start of the run: when the first normalization is made, before the first request of any scenario.
fn run_start() -> f64 {
    static START: OnceLock<f64> = OnceLock::new();
    *START.get_or_init(crate::timeutil::now_unix)
}

impl SideNorm {
    pub fn new(host: &str, origin: &str) -> Self {
        let mut s = Self {
            fresh_since: Some(run_start()),
            ..Self::default()
        };
        s.add_mask(origin, "<ORIGIN>");
        s.add_mask(host, "<HOST>");
        s
    }

    /// Set (or clear with `None`) the request window of the step that is being compared.
    pub fn set_window(&mut self, window: Option<ReqWindow>) {
        self.window = window;
    }

    /// True when `ts` has microseconds and was formed during this run ([`crate::timeutil::is_within_run`]), so it is no
    /// snapshot value. Coarser forms (seconds) are often equal on both sides in aligned positions and are still
    /// compared literally. M6 gate run `20261222T114350Z` (`write/delete/disable_message`): `tabComment.creation` on
    /// the oracle was exactly equal to `tabDeleted Document.creation` on Karat, `2026-12-22 19:23:07.471358`.
    fn is_fresh(&self, ts: &str) -> bool {
        ts.len() == 26
            && self.fresh_since.is_some_and(|start| {
                crate::timeutil::parse_datetime(ts).is_some_and(|x| {
                    crate::timeutil::is_within_run(x, start, crate::timeutil::now_unix())
                })
            })
    }

    /// Add cross-table evidence of hash names (K-G1-4, full dbdiff). Only tokens with the shape of a 10-character name
    /// with letters ([`is_hash_like`]) are accepted, so that 10-digit numbers (epoch, `_version_number`) stay literal;
    /// numbers with evidence of their own go through [`SideNorm::add_digit_evidence`].
    pub fn add_hash_evidence<I: IntoIterator<Item = String>>(&mut self, tokens: I) {
        self.evidence.extend(
            tokens
                .into_iter()
                .filter(|t| t.len() == 10 && is_hash_like(t)),
        );
    }

    /// Evidence for all-digit hash names in a dbdiff: names whose time prefix matches the `creation` of their row
    /// (`dbdiff::timed_digit_names`, G4 dress rehearsal) and names of File rows (`dbdiff::digit_file_names`,
    /// K-M6-147). Tokens that are not 10 digits are ignored.
    pub fn add_digit_evidence<I: IntoIterator<Item = String>>(&mut self, tokens: I) {
        self.evidence.extend(
            tokens
                .into_iter()
                .filter(|t| t.len() == 10 && t.bytes().all(|c| c.is_ascii_digit())),
        );
    }

    /// Register a secret value (sid, CSRF). `Guest` and the empty string are not secrets.
    pub fn add_secret(&mut self, value: &str, placeholder: &str) {
        if value != "Guest" {
            self.add_mask(value, placeholder);
        }
    }

    /// Session sid of this side: its value is `<SID>`, and `sha256(sid)` (`tabSessions.sid`,
    /// `sessions.py: sha256_hash`; suite gaps G4) is `<SID_HASH>`.
    pub fn add_sid(&mut self, sid: &str) {
        if sid.is_empty() || sid == "Guest" {
            return;
        }
        self.add_mask(sid, "<SID>");
        self.add_mask(&karat_auth::session::hash_sid(sid), "<SID_HASH>");
    }

    /// Per-side values that must not be compared literally (H2): `${uniq}` → `<UNIQ>`, client IP → `<CLIENT_IP>`
    /// ([`Bound::Ip`]), the DB name in MariaDB messages → `<DB>` ([`Bound::Ident`], M3-D9).
    pub fn add_value_mask(&mut self, value: &str, placeholder: &str, bound: Bound) {
        self.push_mask(value, placeholder, bound);
    }

    fn add_mask(&mut self, value: &str, placeholder: &str) {
        self.push_mask(value, placeholder, Bound::None);
    }

    fn push_mask(&mut self, value: &str, placeholder: &str, bound: Bound) {
        if value.is_empty() || self.masks.iter().any(|m| m.value == value) {
            return;
        }
        self.masks.push(Mask {
            value: value.to_owned(),
            placeholder: placeholder.to_owned(),
            bound,
        });
        // Longest values first, so that origin wins over host.
        self.masks.sort_by_key(|m| std::cmp::Reverse(m.value.len()));
    }

    /// Set the scenario's `volatile` regexes (H4). `None` turns them off.
    pub fn set_volatile(&mut self, re: Option<Regex>) {
        self.volatile = re;
    }

    /// The raw value behind a placeholder `<Hn>`/`<TSn…>`/`<Sn>` (for the report legend).
    pub fn raw_of(&self, placeholder: &str) -> Option<&str> {
        self.hashes
            .iter()
            .chain(&self.stamps)
            .chain(&self.vol)
            .find(|(_, p)| p.as_str() == placeholder)
            .map(|(r, _)| r.as_str())
    }

    fn hash_ph(&mut self, raw: &str) -> String {
        let n = self.hashes.len() + 1;
        self.hashes
            .entry(raw.to_owned())
            .or_insert_with(|| format!("<H{n}>"))
            .clone()
    }

    fn ts_ph(&mut self, raw: &str) -> String {
        let n = self.stamps.len() + 1;
        self.stamps
            .entry(raw.to_owned())
            .or_insert_with(|| format!("<TS{n}{}>", ts_shape(raw)))
            .clone()
    }

    /// `s` with all masks applied, `None` when nothing matches.
    pub fn mask_str(&self, s: &str) -> Option<String> {
        if !self.masks.iter().any(|m| s.contains(m.value.as_str())) {
            return None;
        }
        let mut out = s.to_owned();
        for m in &self.masks {
            if out.contains(m.value.as_str()) {
                out = replace_bounded(&out, &m.value, &m.placeholder, m.bound);
            }
        }
        (out != s).then_some(out)
    }
}

/// Replace occurrences of `value` whose neighbours are not blocked by `bound`.
fn replace_bounded(s: &str, value: &str, placeholder: &str, bound: Bound) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    for (i, _) in s.match_indices(value) {
        let end = i + value.len();
        let before = s[..i].chars().next_back();
        let after = s[end..].chars().next();
        if before.is_some_and(|c| bound.blocks(c)) || after.is_some_and(|c| bound.blocks(c)) {
            continue;
        }
        out.push_str(&s[last..i]);
        out.push_str(placeholder);
        last = end;
    }
    out.push_str(&s[last..]);
    out
}

/// Stage 2 masks for values other than response documents (`db_check` dumps): only the masks of side values
/// (secrets, host, origin, `<UNIQ>`, `<CLIENT_IP>`, `<SID_HASH>`, `<DB>`), without the rules that are specific to
/// bodies (`exc`, `__frappe_exc_id`).
pub fn mask_plain(v: &mut Value, side: &SideNorm) {
    mask_value(v, side);
}

/// `volatile` (H4): matches of the scenario's regexes in strings and keys become `<Sn>`. Numbers are given per side
/// in order of appearance in a canonical walk (sorted keys), so they do not depend on the emission order, and they
/// last for the scenario. Does nothing when no regex is set.
pub fn apply_volatile(doc: &mut Value, side: &mut SideNorm) {
    let Some(re) = side.volatile.clone() else {
        return;
    };
    let mut found = Vec::new();
    collect_volatile(doc, &re, &mut found);
    for f in found {
        let n = side.vol.len() + 1;
        side.vol.entry(f).or_insert_with(|| format!("<S{n}>"));
    }
    rewrite_volatile(doc, &re, &side.vol);
}

fn collect_volatile(v: &Value, re: &Regex, out: &mut Vec<String>) {
    let scan = |s: &str, out: &mut Vec<String>| {
        out.extend(re.find_iter(s).map(|m| m.as_str().to_owned()));
    };
    match v {
        Value::String(s) => scan(s, out),
        Value::Array(a) => a.iter().for_each(|x| collect_volatile(x, re, out)),
        Value::Object(o) => {
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort();
            for k in keys {
                scan(k, out);
                if let Some(x) = o.get(k) {
                    collect_volatile(x, re, out);
                }
            }
        }
        _ => {}
    }
}

fn rewrite_volatile(v: &mut Value, re: &Regex, map: &IndexMap<String, String>) {
    let sub = |s: &str| -> String {
        re.replace_all(s, |c: &Captures| {
            map.get(&c[0]).cloned().unwrap_or_else(|| c[0].to_owned())
        })
        .into_owned()
    };
    match v {
        Value::String(s) => {
            if re.is_match(s) {
                *s = sub(s);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| rewrite_volatile(x, re, map)),
        Value::Object(o) => {
            let old = std::mem::take(o);
            for (k, mut x) in old {
                rewrite_volatile(&mut x, re, map);
                let k = if re.is_match(&k) { sub(&k) } else { k };
                o.insert(k, x);
            }
        }
        _ => {}
    }
}

/// Text with every token shaped like a hash name ([`is_hash_like`]) replaced by `<H>`: a sort key for dump rows
/// that is equal on both sides even though the hash names differ (H1, suite.md G1).
pub fn hashless(s: &str) -> String {
    let Ok(p) = patterns() else {
        return s.to_owned();
    };
    p.token
        .replace_all(s, |c: &Captures| match c.name("word") {
            Some(m) if is_hash_like(m.as_str()) => "<H>".to_owned(),
            _ => c[0].to_owned(),
        })
        .into_owned()
}

/// Response document: `{body, cookies, error_shape, headers, raw, status}` (plus `boot`/`shell`
/// for the HTML of `/desk`).
///
/// `headers` maps lower-case names → an array of values in order; `set-cookie` is sorted
/// (compared as a multiset: the order of Frappe's deleted cookies comes from a `set()`), and the tokens
/// of every `allow` value are sorted (a set: werkzeug `MethodNotAllowed.valid_methods` comes from a
/// Python `set`, DEV-18). `cookies` is the jar content after the response is applied. `error_shape`: see
/// [`error_shape`].
pub fn build_doc(
    status: u16,
    headers: &[(String, String)],
    body: &[u8],
    cookies: Value,
) -> Result<Value, NormalizeError> {
    build_doc_checked(status, headers, body, cookies).map(|(doc, _)| doc)
}

/// [`build_doc`] with parse warnings (H6): a body with a JSON `Content-Type` that fails to parse (including one
/// deeper than [`MAX_JSON_DEPTH`]) stays a string, with a message for the `WARNING` line of the step report.
pub fn build_doc_checked(
    status: u16,
    headers: &[(String, String)],
    body: &[u8],
    cookies: Value,
) -> Result<(Value, Option<String>), NormalizeError> {
    let mut hmap: Map<String, Value> = Map::new();
    for (name, value) in headers {
        let entry = hmap
            .entry(name.to_ascii_lowercase())
            .or_insert_with(|| Value::Array(Vec::new()));
        if let Value::Array(a) = entry {
            a.push(Value::String(value.clone()));
        }
    }
    if let Some(Value::Array(cookies_set)) = hmap.get_mut("set-cookie") {
        let p = patterns()?;
        cookies_set.sort_by_cached_key(|v| {
            let s = v.as_str().unwrap_or_default();
            let masked = p.token.replace_all(s, |c: &Captures| {
                if c.name("http").is_some() {
                    "<HTTPDATE>".to_owned()
                } else {
                    c[0].to_owned()
                }
            });
            mask_sid_cookie(&masked)
        });
    }
    if let Some(Value::Array(allow)) = hmap.get_mut("allow") {
        for v in allow.iter_mut() {
            if let Value::String(s) = v {
                *s = sorted_tokens(s);
            }
        }
    }
    let raw = String::from_utf8_lossy(body).into_owned();
    let is_json = hmap
        .get("content-type")
        .and_then(|v| v.get(0))
        .and_then(Value::as_str)
        .is_some_and(|ct| ct.to_ascii_lowercase().contains("json"));
    let mut warning = None;
    let mut body_v = if is_json {
        parse_json(&raw).unwrap_or_else(|e| {
            // An empty body (HEAD, 204) is no warning: still an empty string as before H6.
            if !raw.trim().is_empty() {
                warning = Some(format!(
                    "JSON body failed to parse ({e}), compared as a string"
                ));
            }
            Value::String(raw.clone())
        })
    } else {
        Value::String(raw.clone())
    };
    expand_embedded(&mut body_v);
    let shape = error_shape(status, &body_v);
    let mut doc = Map::new();
    doc.insert("body".into(), body_v);
    if !is_json && let Some((boot, shell)) = desk_boot(&raw) {
        doc.insert("boot".into(), boot);
        doc.insert("shell".into(), Value::String(shell));
    }
    doc.insert("cookies".into(), cookies);
    doc.insert("error_shape".into(), shape);
    doc.insert("headers".into(), Value::Object(hmap));
    doc.insert("raw".into(), Value::String(raw));
    doc.insert("status".into(), Value::from(status));
    Ok((Value::Object(doc), warning))
}

/// Tokens are split at `, ` and then sorted (`Allow: GET, POST, HEAD` → `GET, HEAD, POST`). Other separators
/// are not split, so a different separator format stays visible; duplicates are kept (multiset).
fn sorted_tokens(s: &str) -> String {
    let mut parts: Vec<&str> = s.split(", ").collect();
    parts.sort_unstable();
    parts.join(", ")
}

/// Body keys whose number of entries goes into `error_shape.count`.
const SHAPE_COUNTS: &[&str] = &[
    "_server_messages",
    "messages",
    "errors",
    "_debug_messages",
    "debug",
];

/// Virtual root `error_shape` (ADR 0002 decision 3): the part of an error response that must be equal even though
/// the message text may differ (Tier B).
///
/// ```text
/// {"status": 417,
///  "exc_type": "ValidationError",              body.exc_type (v1) or body.errors[0].type (v2)
///  "exception": "frappe.exceptions.ValidationError",  class in body.exception (v1, last line of the
///                                               traceback) or body.errors[0].exception (v2)
///  "keys": [...],                               body.$keys (order of the body keys)
///  "error_keys": [...],                         body.errors[0].$keys (v2)
///  "count": {"_server_messages": 1, "messages": 0, "errors": 0, "_debug_messages": 0, "debug": 0}}
/// ```
///
/// A missing value becomes `null`; the count of a missing key is 0, and `null` when its value is
/// not an array (e.g. a `_server_messages` that is not a JSON string). Computed from the body before the masks,
/// because the v2 class is taken from the traceback, which is then masked as `<EXC>`.
pub fn error_shape(status: u16, body: &Value) -> Value {
    let obj = body.as_object();
    let first_error = obj.and_then(|o| o.get("errors")).and_then(|e| e.get(0));
    let exc_type = obj
        .and_then(|o| o.get("exc_type"))
        .or_else(|| first_error.and_then(|e| e.get("type")))
        .cloned()
        .unwrap_or(Value::Null);
    let exception = match obj.and_then(|o| o.get("exception")) {
        Some(v) => v.as_str().and_then(class_of),
        None => first_error
            .and_then(|e| e.get("exception"))
            .and_then(Value::as_str)
            .and_then(|t| class_of(exception_line(t))),
    };
    let keys_of = |v: Option<&Value>| {
        v.and_then(Value::as_object).map_or(Value::Null, |o| {
            Value::Array(o.keys().cloned().map(Value::String).collect())
        })
    };
    let mut count = Map::new();
    for k in SHAPE_COUNTS {
        let n = match obj.and_then(|o| o.get(*k)) {
            None => Value::from(0),
            Some(Value::Array(a)) => Value::from(a.len()),
            Some(_) => Value::Null,
        };
        count.insert((*k).to_owned(), n);
    }
    let mut shape = Map::new();
    shape.insert("status".into(), Value::from(status));
    shape.insert("exc_type".into(), exc_type);
    shape.insert(
        "exception".into(),
        exception.map_or(Value::Null, Value::String),
    );
    shape.insert("keys".into(), keys_of(Some(body)));
    shape.insert("error_keys".into(), keys_of(first_error));
    shape.insert("count".into(), Value::Object(count));
    Value::Object(shape)
}

/// The exception line of a Python traceback (`traceback.format_exception`): the first line that is not
/// indented after the last header `Traceback (most recent call last):` (chained exceptions use
/// the last block). Text without the header (Karat, DEV-1: `Class: message`) uses its first line.
fn exception_line(text: &str) -> &str {
    let lines: Vec<&str> = text.lines().collect();
    match lines
        .iter()
        .rposition(|l| l.starts_with("Traceback (most recent call last):"))
    {
        Some(i) => lines[i + 1..]
            .iter()
            .find(|l| !l.is_empty() && !l.starts_with(char::is_whitespace))
            .copied()
            .unwrap_or_default(),
        None => lines.first().copied().unwrap_or_default(),
    }
}

/// The class at the start of a Python exception line (`traceback.format_exception_only`: `module.Class: message`,
/// or `module.Class` alone when the message is empty). `None` when the line does not start with a dotted name.
fn class_of(line: &str) -> Option<String> {
    let head = line.split_once(": ").map_or(line, |(h, _)| h);
    let head = head.strip_suffix(':').unwrap_or(head);
    let ok = head
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && head
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
    ok.then(|| head.to_owned())
}

/// Start and end of the boot JSON in the HTML of `/desk` (`www/desk.html:66-67`).
const BOOT_START: &str = "frappe.boot = ";
const BOOT_END: &str = ";\n\t\t\tfrappe._messages";

/// Desk boot from the HTML of `/desk` (docs/m1/boot.md §5.4): the JSON between `frappe.boot = ` and
/// `;\n\t\t\tfrappe._messages`, then the cache variant is removed (`from_cache`, `change_log`,
/// `user.recent`: the oracle caches the boot per user and other agents that log in clear it, so
/// the variant that is received is not deterministic) and `metadata_version` (a random hash per instance)
/// becomes `<METADATA_VERSION>` when it is a string. Other value types are not normalized.
///
/// Returns `(boot, shell)`; `shell` is the HTML with the boot JSON replaced by `<BOOT>`. `None` when
/// the page is not the Desk shell or the JSON cannot be parsed (the difference stays visible in `raw`).
pub fn desk_boot(raw: &str) -> Option<(Value, String)> {
    let start = raw.find(BOOT_START)? + BOOT_START.len();
    let len = raw[start..].find(BOOT_END)?;
    let text = &raw[start..start + len];
    let mut boot: Value = serde_json::from_str(text).ok()?;
    if let Value::Object(b) = &mut boot {
        b.shift_remove("from_cache");
        b.shift_remove("change_log");
        if let Some(Value::Object(user)) = b.get_mut("user") {
            user.shift_remove("recent");
        }
        if let Some(v @ Value::String(_)) = b.get_mut("metadata_version") {
            *v = Value::String("<METADATA_VERSION>".into());
        }
    }
    let shell = format!("{}<BOOT>{}", &raw[..start], &raw[start + len..]);
    Some((boot, shell))
}

fn mask_sid_cookie(s: &str) -> String {
    match s.strip_prefix("sid=") {
        Some(rest) => {
            let (val, attrs) = rest.split_once(';').unwrap_or((rest, ""));
            if val.is_empty() || val == "Guest" {
                s.to_owned()
            } else {
                format!("sid=<SID>;{attrs}")
            }
        }
        None => s.to_owned(),
    }
}

/// Parse `_server_messages`/`_debug_messages`: a JSON string that holds an array of JSON strings.
/// In any other shape the value is wrapped in `{"<not-a-string>": …}` so that it stays different.
pub fn expand_embedded(body: &mut Value) {
    let Value::Object(obj) = body else { return };
    for key in ["_server_messages", "_debug_messages"] {
        let Some(v) = obj.get_mut(key) else { continue };
        let parsed = match &mut *v {
            Value::String(s) => match parse_json(s) {
                Ok(Value::Array(items)) => Value::Array(
                    items
                        .into_iter()
                        .map(|it| match it {
                            Value::String(inner) => {
                                parse_json(&inner).unwrap_or(Value::String(inner))
                            }
                            other => wrap_not_string(other),
                        })
                        .collect(),
                ),
                Ok(other) => wrap_not_string(other),
                Err(_) => continue,
            },
            other => wrap_not_string(other.take()),
        };
        *v = parsed;
    }
}

fn wrap_not_string(v: Value) -> Value {
    let mut m = Map::new();
    m.insert("<not-a-string>".into(), v);
    Value::Object(m)
}

/// Stage 2 masks (see the module documentation).
pub fn mask(doc: &mut Value, side: &SideNorm) -> Result<(), NormalizeError> {
    let p = patterns()?;
    mask_calc_time(doc)?;
    let mut v2_exception = false;
    if let Some(Value::Object(body)) = doc.get_mut("body") {
        if let Some(exc) = body.get_mut("exc") {
            *exc = Value::String("<EXC>".into());
        }
        // v2 (`utils/response.py: report_error`): `errors[0].exception` = the full traceback (DEV-1).
        if let Some(Value::Array(errors)) = body.get_mut("errors") {
            for e in errors.iter_mut().filter_map(Value::as_object_mut) {
                if let Some(x) = e.get_mut("exception") {
                    *x = Value::String("<EXC>".into());
                    v2_exception = true;
                }
            }
        }
        if let Some(Value::Array(items)) = body.get_mut("_debug_messages") {
            for it in items.iter_mut() {
                mask_exec_time(it, p);
            }
        }
        if let Some(Value::Array(items)) = body.get_mut("debug") {
            for it in items.iter_mut().filter_map(Value::as_object_mut) {
                if let Some(m) = it.get_mut("message") {
                    mask_exec_time(m, p);
                }
            }
        }
    }
    // traceback_html (www.md 7.2): the content of the ErrorPage traceback, the counterpart of the `exc` mask.
    for root in ["raw", "body"] {
        if let Some(Value::String(s)) = doc.get_mut(root)
            && p.traceback_html.is_match(s)
        {
            *s = p
                .traceback_html
                .replace_all(s, format!("${{1}}{TRACEBACK_PH}${{2}}").as_str())
                .into_owned();
        }
    }
    if let Some(Value::String(raw)) = doc.get_mut("raw") {
        let r = p.exc_raw.replace_all(raw, r#""exc":"<EXC>""#);
        let r = p.exc_id_raw.replace_all(&r, "${1}<EXC_ID>");
        let mut r = p.exec_time.replace_all(&r, EXEC_TIME_PH).into_owned();
        if v2_exception {
            r = replace_raw_strings(&r, is_v2_exception, "\"<EXC>\"");
        }
        *raw = r;
    }
    mask_value(doc, side);
    Ok(())
}

/// `calc_time` of zxcvbn (M5-D18 h, S6): `frappe/core/doctype/user/user.py:test_password_strength` returns
/// `result['calc_time'] = datetime.now() - start` (`zxcvbn/__init__.py:zxcvbn`), serialized by
/// `utils/data.py:format_timedelta` (`H:MM:SS[.ffffff]`, seconds `format(x, "02")`, can be `9e-05`). The value of
/// that computing time becomes [`CALC_TIME_PH`] in `body.message`/`body.data` and `raw`; the other keys of the
/// zxcvbn result are still compared exactly.
const CALC_TIME_RE: &str = r"^\d+:\d{2}:\d+(?:\.\d+)?(?:e-\d+)?$";
const CALC_TIME_RAW_RE: &str = r#"("calc_time":\s?")\d+:\d{2}:\d+(?:\.\d+)?(?:e-\d+)?(")"#;
pub const CALC_TIME_PH: &str = "<CALC_TIME>";

fn mask_calc_time(doc: &mut Value) -> Result<(), NormalizeError> {
    static RE: OnceLock<(Regex, Regex)> = OnceLock::new();
    let (value_re, raw_re) = match RE.get() {
        Some(r) => r,
        None => {
            let r = (Regex::new(CALC_TIME_RE)?, Regex::new(CALC_TIME_RAW_RE)?);
            RE.get_or_init(|| r)
        }
    };
    if let Some(Value::Object(body)) = doc.get_mut("body") {
        for key in ["message", "data"] {
            if let Some(Value::Object(result)) = body.get_mut(key)
                && let Some(Value::String(s)) = result.get_mut("calc_time")
                && value_re.is_match(s)
            {
                *s = CALC_TIME_PH.into();
            }
        }
    }
    if let Some(Value::String(raw)) = doc.get_mut("raw")
        && raw_re.is_match(raw)
    {
        *raw = raw_re
            .replace_all(raw, format!("${{1}}{CALC_TIME_PH}${{2}}").as_str())
            .into_owned();
    }
    Ok(())
}

fn mask_exec_time(v: &mut Value, p: &Patterns) {
    if let Value::String(s) = v
        && p.exec_time.is_match(s)
    {
        *s = p.exec_time.replace_all(s, EXEC_TIME_PH).into_owned();
    }
}

/// Path segment while scanning raw JSON text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RawSeg<'a> {
    Key(&'a str),
    Index,
}

fn is_v2_exception(path: &[RawSeg<'_>]) -> bool {
    matches!(
        path,
        [
            RawSeg::Key("errors"),
            RawSeg::Index,
            RawSeg::Key("exception")
        ]
    )
}

enum Frame<'a> {
    Obj {
        key: Option<&'a str>,
        want_key: bool,
    },
    Arr,
}

/// Replace every string value in the JSON text `raw` whose path satisfies `hit` with `with`, without
/// touching other bytes (key order, spaces, escapes stay). A minimal scanner: only structure and
/// strings; keys are compared as raw text (escapes are not decoded).
fn replace_raw_strings(raw: &str, hit: impl Fn(&[RawSeg<'_>]) -> bool, with: &str) -> String {
    let b = raw.as_bytes();
    let mut stack: Vec<Frame<'_>> = Vec::new();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'{' => stack.push(Frame::Obj {
                key: None,
                want_key: true,
            }),
            b'[' => stack.push(Frame::Arr),
            b'}' | b']' => {
                stack.pop();
            }
            b',' => {
                if let Some(Frame::Obj { want_key, .. }) = stack.last_mut() {
                    *want_key = true;
                }
            }
            b'"' => {
                let mut j = i + 1;
                while j < b.len() && b[j] != b'"' {
                    j += if b[j] == b'\\' { 2 } else { 1 };
                }
                let end = (j + 1).min(b.len());
                match stack.last_mut() {
                    Some(Frame::Obj { key, want_key }) if *want_key => {
                        *key = raw.get(i + 1..j.min(b.len()));
                        *want_key = false;
                    }
                    _ => {
                        let path: Vec<RawSeg<'_>> = stack
                            .iter()
                            .map(|f| match f {
                                Frame::Obj { key, .. } => RawSeg::Key(key.unwrap_or_default()),
                                Frame::Arr => RawSeg::Index,
                            })
                            .collect();
                        if hit(&path) {
                            spans.push((i, end));
                        }
                    }
                }
                i = end;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    let mut out = String::with_capacity(raw.len());
    let mut last = 0;
    for (s, e) in spans {
        out.push_str(&raw[last..s]);
        out.push_str(with);
        last = e;
    }
    out.push_str(&raw[last..]);
    out
}

fn mask_value(v: &mut Value, side: &SideNorm) {
    match v {
        Value::String(s) => {
            if let Some(m) = side.mask_str(s) {
                *s = m;
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| mask_value(x, side)),
        Value::Object(o) => {
            let old = std::mem::take(o);
            for (k, mut x) in old {
                if k == "__frappe_exc_id" {
                    x = Value::String("<EXC_ID>".into());
                } else {
                    mask_value(&mut x, side);
                }
                let k = side.mask_str(&k).unwrap_or(k);
                o.insert(k, x);
            }
        }
        _ => {}
    }
}

/// Stage 3 tokens for a pair of values (responses or table dumps) from both sides.
pub fn normalize_pair(
    a: &mut Value,
    b: &mut Value,
    sa: &mut SideNorm,
    sb: &mut SideNorm,
) -> Result<(), NormalizeError> {
    let p = patterns()?;
    let (mut ra, mut rb) = (HashRule::of(a, sa), HashRule::of(b, sb));
    let (pa, pb) = paired_hashes(a, b, p, (&ra, &rb));
    ra.whole.extend(pa);
    rb.whole.extend(pb);
    let tokens = |v: &Value, rule: &HashRule<'_>| {
        let mut out = IndexMap::new();
        collect(v, p, rule, &mut out);
        out
    };
    let ta = tokens(a, &ra);
    let tb = tokens(b, &rb);
    let mut shared: HashSet<String> = ta.keys().filter(|k| tb.contains_key(*k)).cloned().collect();
    // A self-check reads the same server from both sides: its new timestamps are equal in aligned positions and stay
    // literal.
    let mut chance: HashSet<String> = shared
        .iter()
        .filter(|k| ta.get(*k) == Some(&Kind::Ts) && sa.is_fresh(k) && sb.is_fresh(k))
        .cloned()
        .collect();
    if !chance.is_empty() {
        drop_parallel(a, b, p, &mut chance);
        shared.retain(|k| !chance.contains(k));
    }
    assign(&ta, &shared, sa);
    assign(&tb, &shared, sb);
    rewrite(a, p, &shared, sa);
    rewrite(b, p, &shared, sb);
    Ok(())
}

/// Remove from `set` every token that occurs in the same position on both sides: the same path, the same token
/// order.
fn drop_parallel(a: &Value, b: &Value, p: &Patterns, set: &mut HashSet<String>) {
    match (a, b) {
        (Value::String(x), Value::String(y)) => {
            for (s, t) in p.token.find_iter(x).zip(p.token.find_iter(y)) {
                if s.as_str() == t.as_str() {
                    set.remove(s.as_str());
                }
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            for (v, w) in x.iter().zip(y) {
                drop_parallel(v, w, p, set);
            }
        }
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                if let Some(w) = y.get(k) {
                    drop_parallel(v, w, p, set);
                }
            }
        }
        _ => {}
    }
}

/// Pairing between the sides for hash names whose composition proves nothing: all letters, or all
/// digits.
///
/// `frappe/model/naming.py: make_autoname("hash")` = `(_get_timestamp_prefix() + _generate_random_string(7))[:10]`:
/// three characters of time prefix (`_get_timestamp_prefix`, see [`ReqWindow`]), then seven uniformly random
/// base32hex characters (`_generate_random_string`: `b32hexencode(token_bytes(7))[:7]`). With an alphabet of 10
/// digits + 22 letters, a name without digits occurs with `(22/32)^10` ≈ 2.4% (7.3% while the time prefix happens
/// to be all letters), and a name of digits only with `(10/32)^10` ≈ 8.9e-6 (3.0e-4 while the prefix is all
/// digits). Both have the same shape as an ordinary word (`navigation`) or a 10-digit number (epoch seconds,
/// `_version_number`), so they are only recognized with evidence:
///
/// - a whole value (`whole_values`, must contain letters), or already mapped in an earlier step;
/// - a pair in the same position: for strings at the same path with the same number of tokens, a token `s` on one
///   side and `t` in the same position on the other side (both shaped like a 10-character name, and different) are
///   recognized together when each has evidence on its own side (digits and letters, a whole value, already mapped,
///   or a time prefix that matches the request window of that step on its side, [`ReqWindow::admits`]) and at least
///   one of them contains letters. Two 10-digit numbers are never paired (a different epoch or `_version_number`
///   stays visible), and a 10-digit number is only paired when it is already mapped or its own prefix matches the
///   window. The chance that a token that is not a name passes the time evidence = `(window width + 5) / 32768` per
///   token (≈ 2e-4 for a request of 100 ms);
/// - an old rule that is kept: a token without digits is paired with a hash of digits and letters in the same
///   position (without a time condition; self-check `desk/savedocs_strip` of 8 December).
///
/// CI failures of Gate 5 that this closes (G5-INT-2): `desk/savedocs_errors` step 5 (`c6a2beb`, oracle `4818540434`
/// vs Karat `481gk7vrfm` in the text of `CharacterLengthExceededError`) and `write/validate/mandatory` step 8
/// (`8e7d349`, `gkmvcetbic` vs `gkmcksvobd` in the text of `MandatoryError`, both without digits).
///
/// File names (G2, gate flake of M4-D3): `core/doctype/file/file.py: File.autoname` =
/// `frappe.generate_hash(length=10)` (`utils/__init__.py: generate_hash` = `secrets.token_hex(5)[:10]`), 10 random
/// hex characters without a time prefix, so all digits with probability `(10/16)^10` ≈ 0.9% per File, and never
/// able to pass the time evidence. The narrow rule [`file_name_pair`]: a whole value at the key `name` of a **File
/// object** ([`is_file_object`] on both sides: `doctype` = `File`, or aligned keys `file_url`/`file_name`,
/// including the dbdiff rows of `tabFile`) that is 10 hex with letters on one side and 10 digits on the other side
/// is paired (review G2 E-1: this used to apply to the key `name` of any object and to rows of any table). The same
/// for the key `deleted_name` of a Deleted Document row of a File ([`is_deleted_file_row`], G4). Two 10-digit
/// numbers are only paired as the `name` of a complete File document ([`digit_file_names`], K-M6-144); in a dbdiff the
/// table is the evidence (`dbdiff::digit_file_names`, K-M6-147). The same rule applies to the other places where upstream stores a File name: the
/// elements of a list at the key `attachments` (`core/doctype/communication/email.py: undo_email_send`, `pluck="name"`)
/// and the key `fid` ([`fid_values`], K-M6-140).
fn paired_hashes(
    a: &Value,
    b: &Value,
    p: &Patterns,
    rules: (&HashRule<'_>, &HashRule<'_>),
) -> (HashSet<String>, HashSet<String>) {
    let mut out = (HashSet::new(), HashSet::new());
    // The `raw` of a JSON response holds the same values as `body`, but its key order can be random on the oracle
    // (iteration of a Python `set`, DEV-14), so the position of a token is no evidence: an ordinary word can line up
    // with a hash name.
    let parsed =
        |v: &Value| v.get("raw").is_some() && v.get("body").is_some_and(|b| !b.is_string());
    if let (Value::Object(x), Value::Object(y)) = (a, b)
        && parsed(a)
        && parsed(b)
    {
        for (k, v) in x.iter().filter(|(k, _)| *k != "raw") {
            if let Some(w) = y.get(k) {
                pair_walk(v, w, Some(k), false, p, rules, &mut out);
            }
        }
    } else {
        pair_walk(a, b, None, false, p, rules, &mut out);
    }
    out
}

/// A response object or dbdiff row that represents a File: `doctype` = `File` (`as_dict`, `get_doc`), or with the
/// key `file_url`/`file_name` (other versions of the `upload_file` response, `attachments` of docinfo, `tabFile`
/// rows).
fn is_file_object(o: &serde_json::Map<String, Value>) -> bool {
    o.get("doctype").and_then(Value::as_str) == Some("File")
        || o.contains_key("file_url")
        || o.contains_key("file_name")
}

/// Deleted Document row of a File (`model/delete_doc.py:add_to_deleted_document`: `deleted_doctype` = `File`,
/// `deleted_name` = the File name, `data` = `doc.as_json()`). A deleted File only remains here, so an all-digit
/// File name (0.9% per File) cannot be paired through the `tabFile` row (G4 dress rehearsal `20261212T164134Z`:
/// full dbdiff of the segment before `write/lifecycle/review_shadow_single_submit`, Karat `6084204046`).
fn is_deleted_file_row(o: &serde_json::Map<String, Value>) -> bool {
    o.get("deleted_doctype").and_then(Value::as_str) == Some("File")
}

/// The names of the same File document on both sides when both are all digits, 1 of about 12,000 pairs (0.9% squared):
/// `doctype` is `File` on both sides, it is not a folder, and both names are exactly 10 digits. `File.autoname` names
/// every such document with `generate_hash(length=10)`, so the two numbers are random names and never counters. An
/// object that only looks like a File (`file_url`, `file_name`), a list `attachments`, and the key `fid` are no
/// evidence for two numbers. Flake gate `20261228T145711Z`: `write/file/nested_chain` step 6, oracle `0458122070` vs
/// Karat `3876300202`.
fn digit_file_names<'a>(
    x: &'a serde_json::Map<String, Value>,
    y: &'a serde_json::Map<String, Value>,
) -> Option<(&'a str, &'a str)> {
    let name = |o: &'a serde_json::Map<String, Value>| {
        let file = o.get("doctype").and_then(Value::as_str) == Some("File");
        let folder = o.get("is_folder").is_some_and(|v| v != 0);
        let name = o.get("name").and_then(Value::as_str)?;
        let digits = name.len() == 10 && name.bytes().all(|c| c.is_ascii_digit());
        (file && !folder && digits).then_some(name)
    };
    let pair = (name(x)?, name(y)?);
    (pair.0 != pair.1).then_some(pair)
}

/// A File name `generate_hash(length=10)` as the whole value of the key `name` of a File object (`file_ctx`, see
/// [`paired_hashes`]): `x` and `y` differ, both are exactly 10 lower-case hex characters, one has letters and the
/// other is all digits. A pair of two numbers, two with letters (already handled by other rules), another key, an
/// object that is not a File, another length, or letters outside `a-f` are no evidence.
fn file_name_pair(file_ctx: bool, key: Option<&str>, x: &str, y: &str) -> bool {
    let hex10 = |w: &str| {
        w.len() == 10
            && w.bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    };
    let digits = |w: &str| w.bytes().all(|c| c.is_ascii_digit());
    file_ctx && key == Some("name") && x != y && hex10(x) && hex10(y) && (digits(x) != digits(y))
}

/// Values of `fid` inside a text (`[0-9a-z]+`): the URL parameter (`?fid=` or `&fid=`), `core/doctype/file/file.py:
/// File.unique_url` = `quote(file_url) + "?" + urlencode({"fid": self.name})` for private files, and the key of
/// embedded JSON ([`json_fid_value`]). All-digit `generate_hash(length=10)` File names (±0.9% per File) that only occur here are paired
/// through [`file_name_pair`] (G4 dress rehearsal `20261212T182029Z`: `write/file/text_editor_dataurl` step 3,
/// oracle `?fid=3943672559`).
fn fid_values(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(i) = rest.find("fid") {
        let before = rest[..i].chars().next_back();
        let tail = &rest[i + 3..];
        let value = match before {
            Some('?' | '&') => tail.strip_prefix('='),
            Some('"') => json_fid_value(tail),
            _ => None,
        };
        let Some(value) = value else {
            rest = tail;
            continue;
        };
        let end = value
            .find(|c: char| !(c.is_ascii_digit() || c.is_ascii_lowercase()))
            .unwrap_or(value.len());
        if end > 0 {
            out.push(&value[..end]);
        }
        rest = &value[end..];
    }
    out
}

/// The text after the opening quote of the string value of a JSON key whose name ends just before `tail`; the quotes may
/// be escaped, also more than once. `core/doctype/communication/mixins.py: mail_attachments` stores
/// `[{"fid": <File name>}]` in `Email Queue.attachments`, and the `data` of the Deleted Document of that queue holds it as
/// JSON inside JSON.
fn json_fid_value(tail: &str) -> Option<&str> {
    let quote = |s: &'_ str| -> Option<usize> {
        let n = s.bytes().take_while(|c| *c == b'\\').count();
        (s.as_bytes().get(n) == Some(&b'"')).then_some(n + 1)
    };
    let rest = tail[quote(tail)?..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    Some(&rest[quote(rest)?..])
}

/// Evidence for `w` on its own side for pairing: already recognized, or its time prefix matches the window.
fn evident(rule: &HashRule<'_>, w: &str) -> bool {
    rule.is_hash(w) || rule.timed(w)
}

/// `file_ctx`: the parent object on both sides is a File ([`is_file_object`]); only applies to direct keys of that
/// object.
#[allow(clippy::too_many_arguments)]
fn pair_walk(
    a: &Value,
    b: &Value,
    key: Option<&str>,
    file_ctx: bool,
    p: &Patterns,
    rules: (&HashRule<'_>, &HashRule<'_>),
    out: &mut (HashSet<String>, HashSet<String>),
) {
    let (ra, rb) = rules;
    match (a, b) {
        (Value::String(x), Value::String(y)) if file_name_pair(file_ctx, key, x, y) => {
            out.0.insert(x.clone());
            out.1.insert(y.clone());
        }
        (Value::String(x), Value::String(y)) if x != y => {
            // `File.unique_url` (`file_url?fid=<File name>`) in a text, e.g. Text Editor HTML after
            // `extract_images_from_html`: the File name occurs there before its File object is seen.
            let (fx, fy) = (fid_values(x), fid_values(y));
            if fx.len() == fy.len() {
                for (s, t) in fx.into_iter().zip(fy) {
                    if file_name_pair(true, Some("name"), s, t) {
                        out.0.insert(s.to_owned());
                        out.1.insert(t.to_owned());
                    }
                }
            }
            let tx: Vec<&str> = p.token.find_iter(x).map(|m| m.as_str()).collect();
            let ty: Vec<&str> = p.token.find_iter(y).map(|m| m.as_str()).collect();
            if tx.len() != ty.len() {
                return;
            }
            for (s, t) in tx.into_iter().zip(ty) {
                if s == t {
                    continue;
                }
                // Old rule: without digits on one side, digits and letters on the other side.
                if is_hash_like(s) && is_hash_like(t) {
                    match (is_hash_like_embedded(s), is_hash_like_embedded(t)) {
                        (true, false) => {
                            out.1.insert(t.to_owned());
                        }
                        (false, true) => {
                            out.0.insert(s.to_owned());
                        }
                        _ => {}
                    }
                }
                // Structural evidence on both sides (K29).
                let letter = |w: &str| w.bytes().any(|c| c.is_ascii_lowercase());
                if is_name10_shape(s)
                    && is_name10_shape(t)
                    && (letter(s) || letter(t))
                    && evident(ra, s)
                    && evident(rb, t)
                {
                    out.0.insert(s.to_owned());
                    out.1.insert(t.to_owned());
                }
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            // A list of File names: its elements are treated like the key `name` of a File object.
            let names = key == Some("attachments");
            let key = names.then_some("name");
            for (v, w) in x.iter().zip(y) {
                pair_walk(v, w, key, names, p, rules, out);
            }
        }
        (Value::Object(x), Value::Object(y)) => {
            let file_ctx = is_file_object(x) && is_file_object(y);
            let deleted_file = is_deleted_file_row(x) && is_deleted_file_row(y);
            if let Some((s, t)) = digit_file_names(x, y) {
                out.0.insert(s.to_owned());
                out.1.insert(t.to_owned());
            }
            for (k, v) in x {
                if let Some(w) = y.get(k) {
                    // Deleted Document row of a File: `deleted_name` is the name of that File and is treated like the
                    // key `name` of a File object ([`is_deleted_file_row`]). The key `fid` always holds a File name.
                    if (deleted_file && k == "deleted_name") || k == "fid" {
                        pair_walk(v, w, Some("name"), true, p, rules, out);
                    } else {
                        pair_walk(v, w, Some(k), file_ctx, p, rules, out);
                    }
                }
            }
        }
        _ => {}
    }
}

fn scan(s: &str, p: &Patterns, rule: &HashRule<'_>, out: &mut IndexMap<String, Kind>) {
    for c in p.token.captures_iter(s) {
        let (tok, kind) = if let Some(m) = c.name("ts") {
            (m.as_str(), Kind::Ts)
        } else if let Some(m) = c.name("http") {
            (m.as_str(), Kind::Http)
        } else if let Some(m) = c.name("word").filter(|m| rule.is_hash(m.as_str())) {
            (m.as_str(), Kind::Hash)
        } else {
            continue;
        };
        if !out.contains_key(tok) {
            out.insert(tok.to_owned(), kind);
        }
    }
}

/// Canonical walk: object keys sorted, arrays in order.
fn collect(v: &Value, p: &Patterns, rule: &HashRule<'_>, out: &mut IndexMap<String, Kind>) {
    match v {
        Value::String(s) => scan(s, p, rule, out),
        Value::Array(a) => a.iter().for_each(|x| collect(x, p, rule, out)),
        Value::Object(o) => {
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort();
            for k in keys {
                scan(k, p, rule, out);
                if let Some(x) = o.get(k) {
                    collect(x, p, rule, out);
                }
            }
        }
        _ => {}
    }
}

fn assign(tokens: &IndexMap<String, Kind>, shared: &HashSet<String>, side: &mut SideNorm) {
    for (tok, kind) in tokens {
        if shared.contains(tok) {
            continue;
        }
        match kind {
            Kind::Hash => {
                side.hash_ph(tok);
            }
            Kind::Ts => {
                side.ts_ph(tok);
            }
            Kind::Http => {}
        }
    }
}

fn rewrite_str(s: &str, p: &Patterns, shared: &HashSet<String>, side: &mut SideNorm) -> String {
    p.token
        .replace_all(s, |c: &Captures| {
            let whole = &c[0];
            if shared.contains(whole) {
                return whole.to_owned();
            }
            if c.name("ts").is_some() {
                side.ts_ph(whole)
            } else if c.name("http").is_some() {
                "<HTTPDATE>".to_owned()
            } else {
                // Only tokens that `assign` has already recognized (HashRule rules) are replaced.
                side.hashes
                    .get(whole)
                    .cloned()
                    .unwrap_or_else(|| whole.to_owned())
            }
        })
        .into_owned()
}

fn rewrite(v: &mut Value, p: &Patterns, shared: &HashSet<String>, side: &mut SideNorm) {
    match v {
        Value::String(s) => *s = rewrite_str(s, p, shared, side),
        Value::Array(a) => a.iter_mut().for_each(|x| rewrite(x, p, shared, side)),
        Value::Object(o) => {
            let old = std::mem::take(o);
            for (k, mut x) in old {
                rewrite(&mut x, p, shared, side);
                o.insert(rewrite_str(&k, p, shared, side), x);
            }
        }
        _ => {}
    }
}

/// Sort the arrays at the `unordered` paths (compared as a multiset). `[*]` reaches all
/// elements/values at that level.
pub fn sort_unordered(doc: &mut Value, path: &crate::path::ExpectPath) {
    for v in path.get_all_mut(doc) {
        if let Value::Array(a) = v {
            a.sort_by_cached_key(Value::to_string);
        }
    }
}

/// `unordered_keys`: sort the keys of every object at the path, so that its key order is not
/// compared (the keys come from a Python `set`, M2-D11). Not recursive: objects below it are still
/// compared in order unless they are named themselves. Returns the number of matches that are arrays
/// (almost certainly a forgotten `[*]`, e.g. `body.data` for `body.data[*]`).
pub fn sort_keys_at(doc: &mut Value, path: &crate::path::ExpectPath) -> usize {
    let mut arrays = 0;
    for v in path.get_all_mut(doc) {
        match v {
            Value::Object(o) => o.sort_keys(),
            Value::Array(_) => arrays += 1,
            _ => {}
        }
    }
    arrays
}

/// All placeholders `<Hn>`/`<TSn…>`/`<Sn>` in a text (for the legend).
pub fn placeholders_in(text: &str) -> IndexSet<String> {
    let mut out = IndexSet::new();
    let mut rest = text;
    while let Some(i) = rest.find('<') {
        let tail = &rest[i..];
        let Some(end) = tail.find('>') else { break };
        let ph = &tail[..=end];
        let inner = &ph[1..ph.len() - 1];
        let is_ph = inner
            .strip_prefix("TS")
            .or_else(|| inner.strip_prefix('H'))
            .or_else(|| inner.strip_prefix('S'))
            .is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit()));
        if is_ph {
            out.insert(ph.to_owned());
        }
        rest = &tail[1..];
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    fn hdrs(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect()
    }

    fn full(a: (u16, &[(&str, &str)], &str), b: (u16, &[(&str, &str)], &str)) -> (Value, Value) {
        let mut sa = SideNorm::new("oracle.localhost", "http://oracle.localhost:8020");
        let mut sb = SideNorm::new("karat.localhost", "http://karat.localhost:8022");
        let mut da = build_doc(a.0, &hdrs(a.1), a.2.as_bytes(), json!({})).unwrap();
        let mut db = build_doc(b.0, &hdrs(b.1), b.2.as_bytes(), json!({})).unwrap();
        mask(&mut da, &sa).unwrap();
        mask(&mut db, &sb).unwrap();
        normalize_pair(&mut da, &mut db, &mut sa, &mut sb).unwrap();
        (da, db)
    }

    const CT: (&str, &str) = ("Content-Type", "application/json");

    /// M5-D18 h (S6): `calc_time` of zxcvbn is masked in body and raw (orjson and the `json.dumps` fallback); other
    /// values stay different, and a key `calc_time` outside the method result is not touched.
    #[test]
    fn zxcvbn_calc_time_is_masked() {
        let a = r#"{"message":{"guesses":716.0,"calc_time":"0:00:0.000202","score":0}}"#;
        let b = r#"{"message": {"guesses": 716.0, "calc_time": "0:00:9e-05", "score": 0}}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], b));
        assert_eq!(da["body"]["message"]["calc_time"], json!(CALC_TIME_PH));
        assert_eq!(da["body"], db["body"]);
        assert!(
            da["raw"]
                .as_str()
                .unwrap()
                .contains(r#""calc_time":"<CALC_TIME>""#)
        );
        assert!(
            db["raw"]
                .as_str()
                .unwrap()
                .contains(r#""calc_time": "<CALC_TIME>""#)
        );
        let c = r#"{"message":{"guesses":717.0,"calc_time":"0:00:0.1","score":0}}"#;
        let (dc, _) = full((200, &[CT], c), (200, &[CT], a));
        assert_ne!(dc["body"], da["body"]);
        let d = r#"{"calc_time":"0:00:01","message":{"calc_time":"bukan waktu"}}"#;
        let (dd, _) = full((200, &[CT], d), (200, &[CT], d));
        assert_eq!(dd["body"]["calc_time"], json!("0:00:01"));
        assert_eq!(dd["body"]["message"]["calc_time"], json!("bukan waktu"));
    }

    #[test]
    fn desk_boot_is_normalized() {
        let html = "<script>\n\t\t\tfrappe.boot = {\"user\":{\"name\":\"Administrator\",\"recent\":\"null\"},\"sitename\":\"oracle.localhost\",\"change_log\":[],\"metadata_version\":\"886cdfd5975a32d7b129ecb526db587a5c5cb0fe0f5eeea082124908\",\"from_cache\":1,\"x\":0.0};\n\t\t\tfrappe._messages = frappe.boot[\"__messages\"];</script>";
        let (boot, shell) = desk_boot(html).unwrap();
        assert_eq!(
            boot,
            json!({"user": {"name": "Administrator"}, "sitename": "oracle.localhost",
                   "metadata_version": "<METADATA_VERSION>", "x": 0.0})
        );
        assert_eq!(
            shell,
            "<script>\n\t\t\tfrappe.boot = <BOOT>;\n\t\t\tfrappe._messages = frappe.boot[\"__messages\"];</script>"
        );
        assert!(desk_boot("<html>tanpa boot</html>").is_none());
        // The HTML document of /desk has the roots boot and shell; the host of the side is masked in sitename.
        let (da, db) = full(
            (200, &[("Content-Type", "text/html; charset=utf-8")], html),
            (
                200,
                &[("Content-Type", "text/html; charset=utf-8")],
                &html.replace("oracle.localhost", "karat.localhost"),
            ),
        );
        assert_eq!(da["boot"], db["boot"]);
        assert_eq!(da["boot"]["sitename"], json!("<HOST>"));
        assert_eq!(da["shell"], db["shell"]);
    }

    #[test]
    fn hash_like_rules() {
        assert!(is_hash_like("d6135g609s"));
        assert!(is_hash_like("rd288apio2"));
        assert!(!is_hash_like("1796609268")); // epoch 10 digit
        assert!(!is_hash_like("kt-simple-"));
        assert!(!is_hash_like("abcdefghiw")); // w outside base32hex
        assert!(is_hash_like(&"ab".repeat(28)));
        assert!(!is_hash_like(&"AB".repeat(28)));
    }

    #[test]
    fn insert_response_normalizes_name_and_timestamps() {
        let a = r#"{"docs":[{"name":"d6135g609s","creation":"2026-12-07 11:39:21.778023","modified":"2026-12-07 11:39:21.778023","title":"t","localname":"new-kt-simple-1"}]}"#;
        let b = r#"{"docs":[{"name":"e0snaj39kt","creation":"2026-12-07 11:39:22.000001","modified":"2026-12-07 11:39:22.000001","title":"t","localname":"new-kt-simple-1"}]}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], b));
        assert_eq!(da["body"], db["body"]);
        assert_eq!(da["body"]["docs"][0]["name"], "<H1>");
        assert_eq!(da["body"]["docs"][0]["creation"], "<TS1>");
        assert_eq!(da["body"]["docs"][0]["modified"], "<TS1>");
    }

    #[test]
    fn creation_modified_relation_is_kept() {
        // A faulty Karat that makes creation != modified on insert must be caught.
        let a = r#"{"c":"2026-12-07 11:39:21.778023","m":"2026-12-07 11:39:21.778023"}"#;
        let b = r#"{"c":"2026-12-07 11:39:22.000001","m":"2026-12-07 11:39:22.000002"}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], b));
        assert_ne!(da["body"], db["body"]);
    }

    #[test]
    fn precision_shape_is_visible() {
        let a = r#"{"m":"2026-12-07 11:39:21.778023"}"#;
        let b = r#"{"m":"2026-12-07 11:39:21"}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], b));
        assert_eq!(da["body"]["m"], "<TS1>");
        assert_eq!(db["body"]["m"], "<TS1:s>");
    }

    /// Two sides with the run start `2026-12-22 11:43:50Z` (18.43.50 WIB), normalized as a pair.
    fn during_run(mut a: Value, mut b: Value) -> (Value, Value) {
        let side = || SideNorm {
            fresh_since: crate::timeutil::parse_datetime("2026-12-22 11:43:50"),
            ..SideNorm::default()
        };
        normalize_pair(&mut a, &mut b, &mut side(), &mut side()).unwrap();
        (a, b)
    }

    /// M6 gate run `20261222T114350Z`, `write/delete/disable_message`: the same microseconds in different tables.
    #[test]
    fn same_microseconds_at_different_positions_are_coincidence() {
        let rows = |deleted: &str, comment: &str| {
            json!([
                {"t": "Deleted Document", "creation": deleted, "modified": deleted},
                {"t": "Comment", "creation": comment, "modified": comment},
            ])
        };
        let x = "2026-12-22 19:23:07.471358";
        let (a, b) = during_run(
            rows("2026-12-22 19:23:07.469766", x),
            rows(x, "2026-12-22 19:23:07.472165"),
        );
        assert_eq!(a, b);
        assert_eq!(a[1]["creation"], "<TS2>");
        // Relations between values are still compared: a `modified` that is not `creation` is visible.
        let mut odd = rows(x, "2026-12-22 19:23:07.472165");
        odd[1]["modified"] = json!("2026-12-22 19:23:07.472166");
        let (a, b) = during_run(rows("2026-12-22 19:23:07.469766", x), odd);
        assert_ne!(a, b);
    }

    /// What stays literal: snapshot values that swapped places, timestamps without microseconds, and new timestamps in
    /// aligned positions (self-check: both sides read the same server).
    #[test]
    fn same_microseconds_stay_literal_when_not_coincidence() {
        let pair = |x: &str, y: &str| json!([{"c": x}, {"c": y}]);
        for (x, y) in [
            ("2026-12-07 07:49:48.841722", "2026-12-07 07:49:48.841799"),
            ("2026-12-22 19:23:07", "2026-12-22 19:23:08"),
        ] {
            let (a, b) = during_run(pair(x, y), pair(y, x));
            assert_eq!(a[0]["c"], x);
            assert_eq!(b[0]["c"], y);
        }
        let (x, y) = ("2026-12-22 19:23:07.471358", "2026-12-22 19:23:07.515594");
        let (a, b) = during_run(pair(x, y), pair(x, y));
        assert_eq!((&a, &a[0]["c"]), (&b, &json!(x)));
    }

    /// Full dbdiff after `write/customize/links_actions_states`, M6 gate run `20261222T114350Z`: the name of a deleted
    /// link row only remains in `links_order` of the Property Setter, which is deleted too.
    #[test]
    fn all_letter_child_name_in_property_setter_order() {
        let deleted = |property: &str, name: &str| {
            let value = json!(["qsfenrnga4", name]).to_string();
            let data = json!({"doctype": "Property Setter", "property": property, "value": value});
            json!([{"deleted_doctype": "Property Setter", "data": data.to_string()}])
        };
        let live = |property: &str, name: &str| json!([{"property": property, "value": json!(["qsfenrnga4", name]).to_string()}]);
        let (x, y) = ("cpbbkemrjk", "cpbfjlmmpv");
        for property in ORDER_PROPERTIES {
            let (a, b) = during_run(deleted(property, x), deleted(property, y));
            assert_eq!(a, b, "{property}");
            assert!(a[0]["data"].as_str().unwrap().contains("qsfenrnga4"));
            let (a, b) = during_run(live(property, x), live(property, y));
            assert_eq!(a, b, "{property}");
        }
        // `field_order` holds fieldnames, and a different number of names stays visible.
        let (a, b) = during_run(deleted("field_order", x), deleted("field_order", y));
        assert_ne!(a, b);
        let (a, _) = during_run(live("links_order", x), live("links_order", y));
        let short = json!([{"property": "links_order", "value": "[\"qsfenrnga4\"]"}]);
        assert_ne!(a, during_run(live("links_order", x), short).1);
    }

    #[test]
    fn shared_tokens_stay_literal() {
        let a = r#"{"fields":[{"name":"rd288apio2"}],"seed":"2026-12-07 07:49:49.081963"}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], a));
        assert_eq!(da["body"]["fields"][0]["name"], "rd288apio2");
        assert_eq!(da["body"]["seed"], "2026-12-07 07:49:49.081963");
        assert_eq!(da, db);
    }

    #[test]
    fn different_snapshot_value_is_not_hidden() {
        // Shared values stay literal, so a DocField that is missing on one side is visible.
        let a = r#"{"f":["rd288apio2","rd2qjuijg3"]}"#;
        let b = r#"{"f":["rd288apio2"]}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], b));
        assert_eq!(da["body"]["f"], json!(["rd288apio2", "<H1>"]));
        assert_eq!(db["body"]["f"], json!(["rd288apio2"]));
    }

    #[test]
    fn server_messages_exc_and_exc_id() {
        let msg = r#"{"exception":"frappe.exceptions.MandatoryError: [KT Simple, hq5ojahlv2]: title","exc_type":"MandatoryError","exc":"[\"Traceback...\"]","_server_messages":"[\"{\\\"message\\\":\\\"x\\\",\\\"__frappe_exc_id\\\":\\\"e9845d9a6bcc12d76c376e9533a27ecc9cfaffcc228e11d756e86fc6\\\"}\"]"}"#;
        let msg_b = msg
            .replace("hq5ojahlv2", "aaaaaaaaa1")
            .replace("Traceback...", "lain")
            .replace("e9845d9a6b", "0000000000");
        let (da, db) = full((417, &[CT], msg), (417, &[CT], &msg_b));
        assert_eq!(da["body"], db["body"]);
        assert_eq!(da["raw"], db["raw"]);
        assert_eq!(
            da["body"]["_server_messages"],
            json!([{"message": "x", "__frappe_exc_id": "<EXC_ID>"}])
        );
        assert_eq!(da["body"]["exc"], "<EXC>");
        assert_eq!(
            da["body"]["exception"],
            "frappe.exceptions.MandatoryError: [KT Simple, <H1>]: title"
        );
    }

    #[test]
    fn server_messages_type_change_is_visible() {
        let a = r#"{"_server_messages":"[\"{\\\"m\\\":1}\"]"}"#;
        let b = r#"{"_server_messages":[{"m":1}]}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], b));
        assert_ne!(da["body"], db["body"]);
    }

    #[test]
    fn cookies_sid_expires_host_and_multiset() {
        let a: &[(&str, &str)] = &[
            CT,
            (
                "Set-Cookie",
                "sid=b26bd540eb5dc93077dc1696db5c0495639e3390434e010e5de02eee; Expires=Mon, 14 Dec 2026 07:02:49 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax",
            ),
            (
                "Set-Cookie",
                "user_lang=; Expires=Sun, 06 Dec 2026 05:02:49 GMT; Path=/",
            ),
            (
                "Set-Cookie",
                "full_name=; Expires=Sun, 06 Dec 2026 05:02:49 GMT; Path=/",
            ),
            (
                "WWW-Authenticate",
                "Bearer resource_metadata=\"http://oracle.localhost/.well-known/x\"",
            ),
        ];
        let b: &[(&str, &str)] = &[
            CT,
            (
                "set-cookie",
                "full_name=; Expires=Sun, 06 Dec 2026 05:02:50 GMT; Path=/",
            ),
            (
                "set-cookie",
                "sid=c0ffee40eb5dc93077dc1696db5c0495639e3390434e010e5de02eee; Expires=Mon, 14 Dec 2026 07:02:50 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax",
            ),
            (
                "set-cookie",
                "user_lang=; Expires=Sun, 06 Dec 2026 05:02:50 GMT; Path=/",
            ),
            (
                "www-authenticate",
                "Bearer resource_metadata=\"http://karat.localhost/.well-known/x\"",
            ),
        ];
        let (da, db) = full((200, a, "{}"), (200, b, "{}"));
        assert_eq!(da["headers"], db["headers"]);
        // Sorted: full_name, sid, user_lang. In the runner the sid value is already <SID> (secret).
        assert_eq!(
            da["headers"]["set-cookie"][1],
            "sid=<H1>; Expires=<HTTPDATE>; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax"
        );
        assert_eq!(
            da["headers"]["www-authenticate"][0],
            "Bearer resource_metadata=\"http://<HOST>/.well-known/x\""
        );
    }

    #[test]
    fn secrets_are_masked_before_tokens() {
        let mut sa = SideNorm::new("h", "http://h");
        sa.add_secret(
            "b26bd540eb5dc93077dc1696db5c0495639e3390434e010e5de02eee",
            "<SID>",
        );
        sa.add_secret("Guest", "<SID>");
        let mut d = build_doc(
            200,
            &hdrs(&[CT]),
            br#"{"x":"sid b26bd540eb5dc93077dc1696db5c0495639e3390434e010e5de02eee","g":"Guest"}"#,
            json!({"sid": "b26bd540eb5dc93077dc1696db5c0495639e3390434e010e5de02eee"}),
        )
        .unwrap();
        mask(&mut d, &sa).unwrap();
        assert_eq!(d["body"]["x"], "sid <SID>");
        assert_eq!(d["body"]["g"], "Guest");
        assert_eq!(d["cookies"]["sid"], "<SID>");
    }

    #[test]
    fn numbering_ignores_key_emission_order() {
        let a = r#"{"a":"d6135g609s","b":"e0snaj39kt"}"#;
        let b = r#"{"b":"vvvvvvvvv2","a":"uuuuuuuuu1"}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], b));
        assert_eq!(da["body"]["a"], db["body"]["a"]);
        assert_eq!(da["body"]["b"], db["body"]["b"]);
        // The key order stays as emitted (diff compares it separately).
        let keys: Vec<_> = db["body"].as_object().unwrap().keys().collect();
        assert_eq!(keys, ["b", "a"]);
    }

    #[test]
    fn non_json_body_stays_text() {
        let (da, _) = full(
            (
                200,
                &[("Content-Type", "text/html; charset=utf-8")],
                "<p>2026-12-07 01:02:03</p>",
            ),
            (200, &[("Content-Type", "text/html")], "<p>x</p>"),
        );
        assert_eq!(da["body"], "<p><TS1:s></p>");
    }

    /// Random key order of the oracle (DEV-14): in the raw text a 10-letter word of `a-v` lines up with a hash name of
    /// the other side, but the values themselves are equal, so the word stays literal.
    #[test]
    fn random_key_order_is_not_a_name_pair() {
        let a = r#"{"name":"8la5nogdqc","text":"notifikasi baru"}"#;
        let b = r#"{"text":"notifikasi baru","name":"8l7t93rc6b"}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], b));
        assert_eq!(da["body"]["text"], json!("notifikasi baru"));
        assert_eq!(da["body"], db["body"]);
    }

    #[test]
    fn words_in_text_are_not_hashes() {
        // "revalidate" and "navigation" consist of letters a-v but are not names: they must not become <Hn>.
        let a: &[(&str, &str)] = &[CT, ("Cache-Control", "no-store,must-revalidate")];
        let b: &[(&str, &str)] = &[CT];
        let (da, _) = full(
            (200, a, r#"{"html":"<nav class=\"navigation\">"}"#),
            (200, b, r#"{"html":"<nav>"}"#),
        );
        assert_eq!(
            da["headers"]["cache-control"][0],
            "no-store,must-revalidate"
        );
        assert_eq!(da["body"]["html"], "<nav class=\"navigation\">");
        assert!(is_hash_like_embedded("d6135g609s"));
        assert!(!is_hash_like_embedded("revalidate"));
    }

    #[test]
    fn digitless_name_is_hash_as_whole_value_and_in_raw() {
        // ~1% of hash names contain no digits; recognized as a whole value, then in raw too.
        let a = r#"{"name":"abcdefghij","msg":"Saved abcdefghij"}"#;
        let b = r#"{"name":"klmnopqrst","msg":"Saved klmnopqrst"}"#;
        let (da, db) = full((200, &[CT], a), (200, &[CT], b));
        assert_eq!(da["body"], json!({"name": "<H1>", "msg": "Saved <H1>"}));
        assert_eq!(da["body"], db["body"]);
        assert_eq!(da["raw"], db["raw"]);
    }

    #[test]
    fn allow_header_is_compared_as_set() {
        // werkzeug `MethodNotAllowed`: the order of `Allow` comes from a Python `set` (DEV-18).
        let a: &[(&str, &str)] = &[
            ("Content-Type", "text/html; charset=utf-8"),
            ("Allow", "GET, POST, HEAD, QUERY"),
        ];
        let b: &[(&str, &str)] = &[
            ("Content-Type", "text/html; charset=utf-8"),
            ("allow", "QUERY, HEAD, GET, POST"),
        ];
        let (da, db) = full((405, a, ""), (405, b, ""));
        assert_eq!(da["headers"]["allow"], json!(["GET, HEAD, POST, QUERY"]));
        assert_eq!(da["headers"], db["headers"]);
        // Different content and different separators stay visible.
        let c: &[(&str, &str)] = &[("Allow", "GET,HEAD,POST,QUERY")];
        let (_, dc) = full((405, a, ""), (405, c, ""));
        assert_ne!(da["headers"]["allow"], dc["headers"]["allow"]);
        let d: &[(&str, &str)] = &[("Allow", "GET, HEAD, POST")];
        let (_, dd) = full((405, a, ""), (405, d, ""));
        assert_ne!(da["headers"]["allow"], dd["headers"]["allow"]);
    }

    /// A v2 417 body like the oracle's (docs/m2/api.md 5.x, `/api/v2/method/frappe.nope.x`).
    const V2_417: &str = r#"{"errors":[{"type":"ValidationError","exception":"Traceback (most recent call last):\n  File \"apps/frappe/frappe/app.py\", line 120, in application\n    response = frappe.api.handle(request)\n               ^^^^^^^^^^^^^^^^^^^^^^^^^^\nfrappe.exceptions.ValidationError: Failed to get method frappe.nope.x with No module named 'frappe.nope'\n","message":"Failed to get method frappe.nope.x with No module named 'frappe.nope'","as_table":false,"title":"Message","indicator":"red"}],"messages":[{"message":"x","__frappe_exc_id":"e9845d9a6bcc12d76c376e9533a27ecc9cfaffcc228e11d756e86fc6"}]}"#;

    #[test]
    fn v2_errors_exception_is_masked_in_body_and_raw() {
        // Karat (DEV-1) sends `Class: message`, not a traceback.
        let karat = V2_417.replace(
            r#""exception":"Traceback (most recent call last):\n  File \"apps/frappe/frappe/app.py\", line 120, in application\n    response = frappe.api.handle(request)\n               ^^^^^^^^^^^^^^^^^^^^^^^^^^\nfrappe.exceptions.ValidationError: Failed to get method frappe.nope.x with No module named 'frappe.nope'\n""#,
            r#""exception":"frappe.exceptions.ValidationError: Failed to get method frappe.nope.x with No module named 'frappe.nope'""#,
        );
        assert_ne!(karat, V2_417);
        let (da, db) = full((417, &[CT], V2_417), (417, &[CT], &karat));
        assert_eq!(da["body"]["errors"][0]["exception"], "<EXC>");
        assert_eq!(da["body"], db["body"]);
        assert_eq!(da["raw"], db["raw"]);
        assert!(
            da["raw"].as_str().unwrap().starts_with(
                r#"{"errors":[{"type":"ValidationError","exception":"<EXC>","message":"#
            )
        );
        // Presence is still compared: without `exception` (Guest, 404) it differs.
        let guest = r#"{"errors":[{"type":"ValidationError","message":"m"}]}"#;
        let with =
            r#"{"errors":[{"type":"ValidationError","exception":"Traceback","message":"m"}]}"#;
        let (dg, dw) = full((417, &[CT], guest), (417, &[CT], with));
        assert_ne!(dg["body"], dw["body"]);
        assert_ne!(dg["error_shape"], dw["error_shape"]);
        // v1 `exception` (last line, Tier A) and an `exception` outside `errors[*]` are not masked.
        let v1 = r#"{"exception":"frappe.exceptions.ValidationError: x","exc_type":"ValidationError","data":{"errors":[{"exception":"lain"}]}}"#;
        let (d1, _) = full((417, &[CT], v1), (417, &[CT], v1));
        assert_eq!(
            d1["body"]["exception"],
            "frappe.exceptions.ValidationError: x"
        );
        assert_eq!(d1["raw"], v1);
    }

    #[test]
    fn raw_scanner_tracks_structure_and_escapes() {
        let raw = r#"{"a":"{\"errors\":[","errors" : [ {"exception":"x\"}]","y":"exception"}, 3, {"k":[1],"exception":"z"} ],"exception":"top"}"#;
        let out = replace_raw_strings(raw, is_v2_exception, "\"<EXC>\"");
        assert_eq!(
            out,
            r#"{"a":"{\"errors\":[","errors" : [ {"exception":"<EXC>","y":"exception"}, 3, {"k":[1],"exception":"<EXC>"} ],"exception":"top"}"#
        );
        // Text that is not JSON / truncated does not panic.
        let _ = replace_raw_strings(
            r#"{"errors":[{"exception":"tanpa akhir\"#,
            is_v2_exception,
            "X",
        );
        let _ = replace_raw_strings("\"é\\", is_v2_exception, "X");
    }

    #[test]
    fn execution_time_is_masked_in_debug_logs() {
        // v1 `_debug_messages` (a JSON string that holds an array of strings) and v2 `debug[*].message`.
        let v1a = r#"{"message":[],"_debug_messages":"[\"SELECT `name` FROM `tabKT Simple` LIMIT 20\",\"Execution time: 0.218 ms\"]"}"#;
        let v1b = v1a.replace("0.218", "12.300");
        let (da, db) = full((200, &[CT], v1a), (200, &[CT], &v1b));
        assert_eq!(da["body"], db["body"]);
        assert_eq!(da["raw"], db["raw"]);
        assert_eq!(da["body"]["_debug_messages"][1], "Execution time: <MS>");
        let v2a = r#"{"data":[],"debug":[{"message":"SELECT 1"},{"message":"Execution time: 0.232 ms"}]}"#;
        let v2b = v2a.replace("0.232", "1234.000");
        let (da, db) = full((200, &[CT], v2a), (200, &[CT], &v2b));
        assert_eq!(da["body"], db["body"]);
        assert_eq!(da["body"]["debug"][1]["message"], "Execution time: <MS>");
        assert_eq!(da["error_shape"]["count"]["debug"], 2);
        // Formats other than upstream's `{:.3f}` stay visible; other text in the body is not touched.
        let v2c = v2a.replace("0.232", "0.2");
        let (_, dc) = full((200, &[CT], v2a), (200, &[CT], &v2c));
        assert_eq!(dc["body"]["debug"][1]["message"], "Execution time: 0.2 ms");
        let other = r#"{"message":"Execution time: 0.232 ms"}"#;
        let (dm, _) = full((200, &[CT], other), (200, &[CT], other));
        assert_eq!(dm["body"]["message"], "Execution time: 0.232 ms");
    }

    #[test]
    fn error_shape_v1_v2_and_non_json() {
        let v1 = r#"{"exception":"frappe.exceptions.MandatoryError: [KT Simple, hq5ojahlv2]: title","exc_type":"MandatoryError","exc":"[]","_server_messages":"[\"{\\\"message\\\":\\\"x\\\"}\"]"}"#;
        let d = build_doc(417, &hdrs(&[CT]), v1.as_bytes(), json!({})).unwrap();
        assert_eq!(
            d["error_shape"],
            json!({"status": 417, "exc_type": "MandatoryError",
                   "exception": "frappe.exceptions.MandatoryError",
                   "keys": ["exception", "exc_type", "exc", "_server_messages"],
                   "error_keys": null,
                   "count": {"_server_messages": 1, "messages": 0, "errors": 0,
                             "_debug_messages": 0, "debug": 0}})
        );
        let d = build_doc(417, &hdrs(&[CT]), V2_417.as_bytes(), json!({})).unwrap();
        let s = &d["error_shape"];
        assert_eq!(s["exc_type"], "ValidationError");
        assert_eq!(s["exception"], "frappe.exceptions.ValidationError");
        assert_eq!(s["keys"], json!(["errors", "messages"]));
        assert_eq!(
            s["error_keys"],
            json!([
                "type",
                "exception",
                "message",
                "as_table",
                "title",
                "indicator"
            ])
        );
        assert_eq!(s["count"]["errors"], 1);
        assert_eq!(s["count"]["messages"], 1);
        // werkzeug 405 HTML: status only.
        let d = build_doc(
            405,
            &hdrs(&[("Content-Type", "text/html; charset=utf-8")]),
            b"<!doctype html>",
            json!({}),
        )
        .unwrap();
        assert_eq!(d["error_shape"]["status"], 405);
        assert_eq!(d["error_shape"]["keys"], Value::Null);
        assert_eq!(d["error_shape"]["count"]["errors"], 0);
        // `_server_messages` that is not a JSON string: count null (the different type is visible).
        let d = build_doc(
            200,
            &hdrs(&[CT]),
            br#"{"_server_messages":[{"m":1}]}"#,
            json!({}),
        )
        .unwrap();
        assert_eq!(d["error_shape"]["count"]["_server_messages"], Value::Null);
    }

    #[test]
    fn exception_class_from_line_and_traceback() {
        assert_eq!(
            class_of("json.decoder.JSONDecodeError: Expecting value: line 1 column 1 (char 0)"),
            Some("json.decoder.JSONDecodeError".into())
        );
        assert_eq!(class_of("KeyError: '~'"), Some("KeyError".into()));
        assert_eq!(
            class_of("frappe.exceptions.PermissionError"),
            Some("frappe.exceptions.PermissionError".into())
        );
        assert_eq!(
            class_of(r#"MySQLdb.OperationalError: (1054, "Unknown column 'x' in 'SELECT'")"#),
            Some("MySQLdb.OperationalError".into())
        );
        assert_eq!(class_of("Syntax error in query: x"), None);
        assert_eq!(class_of(""), None);
        // Chained: the last traceback block; a multi-line message does not get in the way.
        let tb = "Traceback (most recent call last):\n  File \"a.py\", line 1, in f\n    x()\nKeyError: 'a'\n\nDuring handling of the above exception, another exception occurred:\n\nTraceback (most recent call last):\n  File \"b.py\", line 2, in g\n    raise ImportError(m)\nImportError: Module import failed for Nope Doc\nError: No module named 'x'\n";
        assert_eq!(
            exception_line(tb),
            "ImportError: Module import failed for Nope Doc"
        );
        assert_eq!(
            exception_line("frappe.exceptions.ValidationError: a\nb"),
            "frappe.exceptions.ValidationError: a"
        );
        assert_eq!(exception_line(""), "");
    }

    #[test]
    fn unordered_keys_and_wildcard_unordered() {
        use crate::path::ExpectPath;
        let mut a = json!({"body": {"data": [{"b": 1, "a": {"y": 1, "x": 2}}, {"d": 1, "c": 2}], "z": [3, 1]}});
        let mut b = json!({"body": {"data": [{"a": {"y": 1, "x": 2}, "b": 1}, {"c": 2, "d": 1}], "z": [1, 3]}});
        let p = ExpectPath::parse("body.data[*]").unwrap();
        assert_eq!(sort_keys_at(&mut a, &p), 0);
        assert_eq!(sort_keys_at(&mut b, &p), 0);
        assert_eq!(a["body"]["data"], b["body"]["data"]);
        // Not recursive: nested objects keep their original order.
        let keys: Vec<_> = a["body"]["data"][0]["a"]
            .as_object()
            .unwrap()
            .keys()
            .collect();
        assert_eq!(keys, ["y", "x"]);
        // A path to an array without [*] is reported.
        assert_eq!(
            sort_keys_at(&mut a, &ExpectPath::parse("body.data").unwrap()),
            1
        );
        sort_unordered(&mut a, &ExpectPath::parse("body.z").unwrap());
        assert_eq!(a["body"]["z"], json!([1, 3]));
        let mut c = json!({"body": {"rows": [{"t": [2, 1]}, {"t": ["b", "a"]}]}});
        sort_unordered(&mut c, &ExpectPath::parse("body.rows[*].t").unwrap());
        assert_eq!(c["body"]["rows"], json!([{"t": [1, 2]}, {"t": ["a", "b"]}]));
    }

    #[test]
    fn digitless_name_in_text_is_paired_with_other_side() {
        // Self-check desk/savedocs_strip 8 Dec 2026: the name of a failed insert only occurs in the message, and
        // one side happens to have no digits (`model/naming.py: make_autoname("hash")`).
        let a = r#"{"exception":"frappe.exceptions.MandatoryError: [KT Simple, kpfkal5f34]: title","exc_type":"MandatoryError","n":"d6135g609s"}"#;
        let b = r#"{"exception":"frappe.exceptions.MandatoryError: [KT Simple, kpgovjliik]: title","exc_type":"MandatoryError","n":"e0snaj39kt"}"#;
        let (da, db) = full((417, &[CT], a), (417, &[CT], b));
        assert_eq!(da["body"], db["body"]);
        assert_eq!(da["raw"], db["raw"]);
        assert_eq!(
            db["body"]["exception"],
            "frappe.exceptions.MandatoryError: [KT Simple, <H1>]: title"
        );
        // Both sides without digits: stay literal (they may be ordinary words), so the difference is visible.
        let c = a.replace("kpfkal5f34", "navigation");
        let d = b.replace("kpgovjliik", "revalidate");
        let (dc, dd) = full((417, &[CT], &c), (417, &[CT], &d));
        assert_ne!(dc["body"]["exception"], dd["body"]["exception"]);
        // Different number of tokens: not paired.
        let e = b.replace("[KT Simple, kpgovjliik]", "[KT Simple, kpgovjliik, x]");
        let (_, de) = full((417, &[CT], a), (417, &[CT], &e));
        assert!(
            de["body"]["exception"]
                .as_str()
                .unwrap()
                .contains("kpgovjliik")
        );
    }

    #[test]
    fn placeholders_found_in_text() {
        let ph = placeholders_in("a <H1> b <TS2:s> <SID> <HTTPDATE> <H12> <S3> <SID_HASH>");
        assert_eq!(
            ph.into_iter().collect::<Vec<_>>(),
            ["<H1>", "<TS2:s>", "<H12>", "<S3>"]
        );
    }

    #[test]
    fn value_masks_respect_word_bounds() {
        let mut s = SideNorm::new("oracle.localhost", "http://oracle.localhost:8020");
        s.add_value_mask("10.0.2.1", "<CLIENT_IP>", Bound::Ip);
        s.add_value_mask("_3e181f3821d6dfc2", "<DB>", Bound::Ident);
        s.add_value_mask("1765180000123401", "<UNIQ>", Bound::None);
        let mut v = json!({
            "ip": "10.0.2.1",
            "ip2": "10.0.2.15",
            "ip3": "via 110.0.2.1 dan 10.0.2.1, juga 10.0.2.1:8000",
            "sess": "{\"session_ip\":\"10.0.2.1\",\"user\":\"Administrator\"}",
            "err": "Table '_3e181f3821d6dfc2.tabKT X' doesn't exist",
            "err2": "for column `_3e181f3821d6dfc2`.`tabKT X`.`d` at row 1",
            "long": "_3e181f3821d6dfc2_x",
            "title": "e2e-1765180000123401-satu",
            "10.0.2.1": 1
        });
        mask_plain(&mut v, &s);
        assert_eq!(v["ip"], "<CLIENT_IP>");
        assert_eq!(v["ip2"], "10.0.2.15");
        assert_eq!(
            v["ip3"],
            "via 110.0.2.1 dan <CLIENT_IP>, juga 10.0.2.1:8000"
        );
        assert_eq!(
            v["sess"],
            "{\"session_ip\":\"<CLIENT_IP>\",\"user\":\"Administrator\"}"
        );
        assert_eq!(v["err"], "Table '<DB>.tabKT X' doesn't exist");
        assert_eq!(v["err2"], "for column `<DB>`.`tabKT X`.`d` at row 1");
        assert_eq!(v["long"], "_3e181f3821d6dfc2_x");
        assert_eq!(v["title"], "e2e-<UNIQ>-satu");
        assert_eq!(v["<CLIENT_IP>"], 1);
    }

    #[test]
    fn sid_and_its_sha256_are_masked() {
        let sid = "b26bd540eb5dc93077dc1696db5c0495639e3390434e010e5de02eee";
        let mut s = SideNorm::new("h", "http://h");
        s.add_sid(sid);
        s.add_sid("Guest");
        // sessions.py: sha256_hash(sid) = hashlib.sha256(sid.encode()).hexdigest()
        let hashed = karat_auth::session::hash_sid(sid);
        assert_eq!(hashed.len(), 64);
        let mut v = json!({"sid": hashed, "cookie": format!("sid={sid}"), "g": "Guest"});
        mask_plain(&mut v, &s);
        assert_eq!(
            v,
            json!({"sid": "<SID_HASH>", "cookie": "sid=<SID>", "g": "Guest"})
        );
    }

    #[test]
    fn volatile_numbers_per_side_in_canonical_order() {
        let re = Regex::new(r"KTS-\d{5}(?:-\d+)?").unwrap();
        let mut a = SideNorm::new("h", "http://h");
        let mut b = SideNorm::new("h", "http://h");
        a.set_volatile(Some(re.clone()));
        b.set_volatile(Some(re));
        // The emission order of the keys differs; the numbers still follow the canonical walk (sorted keys).
        let mut da = json!({"z": "KTS-00011", "a": {"name": "KTS-00010", "amended": "KTS-00010-1"},
                            "raw": "{\"name\":\"KTS-00010\"}"});
        let mut db = json!({"a": {"amended": "KTS-00020-1", "name": "KTS-00020"}, "z": "KTS-00021",
                            "raw": "{\"name\":\"KTS-00020\"}"});
        apply_volatile(&mut da, &mut a);
        apply_volatile(&mut db, &mut b);
        assert_eq!(da["a"]["name"], db["a"]["name"]);
        assert_eq!(da["a"]["amended"], "<S1>");
        assert_eq!(da["a"]["name"], "<S2>");
        assert_eq!(da["z"], db["z"]);
        assert_eq!(da["raw"], "{\"name\":\"<S2>\"}");
        assert_eq!(a.raw_of("<S2>"), Some("KTS-00010"));
        // Lasts between steps: an equal value keeps its number.
        let mut later = json!({"n": "KTS-00010"});
        apply_volatile(&mut later, &mut a);
        assert_eq!(later["n"], "<S2>");
        // Without a regex set (oracle vs Karat): literal.
        let mut plain = SideNorm::new("h", "http://h");
        let mut dp = json!({"n": "KTS-00010"});
        apply_volatile(&mut dp, &mut plain);
        assert_eq!(dp["n"], "KTS-00010");
    }

    #[test]
    fn hashless_replaces_hash_tokens_only() {
        assert_eq!(
            hashless("KT Simple d6135g609s 2026-12-07 11:39:21.778023 qty"),
            "KT Simple <H> 2026-12-07 11:39:21.778023 qty"
        );
        assert_eq!(hashless("KTP-00001"), "KTP-00001");
    }

    // --- K29 / G5-INT-2: hash names without letters or without digits (structural evidence) ---

    /// Time prefix value (`_get_timestamp_prefix`) of the first three characters of a name, read as base32hex.
    fn prefix_value(name: &str) -> i64 {
        name.bytes()
            .take(3)
            .map(|c| {
                if c.is_ascii_digit() {
                    i64::from(c - b'0')
                } else {
                    i64::from(c - b'a') + 10
                }
            })
            .fold(0, |acc, d| acc * 32 + d)
    }

    /// Unix deciseconds around 11 December 2026 whose time prefix equals the first three characters of `name`.
    fn ds_for(name: &str) -> i64 {
        let base: i64 = 17_969_425_360;
        base - base.rem_euclid(32_768) + prefix_value(name)
    }

    /// A narrow request window (a few hundred milliseconds) that contains the time at which `name` was made.
    fn win(name: &str) -> ReqWindow {
        let d = ds_for(name);
        ReqWindow {
            start_ds: d - 1,
            end_ds: d + 2,
        }
    }

    /// Two sides during one scenario, step by step like the runner (build_doc, mask, window, tokens).
    struct Pair {
        sa: SideNorm,
        sb: SideNorm,
    }

    impl Pair {
        fn new() -> Self {
            Self {
                sa: SideNorm::new("oracle.localhost", "http://oracle.localhost:8020"),
                sb: SideNorm::new("karat.localhost", "http://karat.localhost:8022"),
            }
        }

        fn step(
            &mut self,
            a: (u16, &str, Option<ReqWindow>),
            b: (u16, &str, Option<ReqWindow>),
        ) -> (Value, Value) {
            let mut da = build_doc(a.0, &hdrs(&[CT]), a.1.as_bytes(), json!({})).unwrap();
            let mut db = build_doc(b.0, &hdrs(&[CT]), b.1.as_bytes(), json!({})).unwrap();
            mask(&mut da, &self.sa).unwrap();
            mask(&mut db, &self.sb).unwrap();
            self.sa.set_window(a.2);
            self.sb.set_window(b.2);
            normalize_pair(&mut da, &mut db, &mut self.sa, &mut self.sb).unwrap();
            self.sa.set_window(None);
            self.sb.set_window(None);
            (da, db)
        }
    }

    /// `CharacterLengthExceededError` response of savedocs (`model/document.py: throw_length_exceeded_error`,
    /// `reference = f"{doctype} {name}"`) with the name of the document that failed to save.
    fn length_error(name: &str, label: &str, value: &str, max: u32) -> String {
        let msg = format!(
            "KT Simple {name}: '<strong>{label}</strong>' ({value}) will get truncated, as max characters allowed is {max}"
        );
        let inner = json!({"message": msg, "title": "Value too big", "indicator": "red", "raise_exception": 1,
                           "__frappe_exc_id": "e9845d9a6bcc12d76c376e9533a27ecc9cfaffcc228e11d756e86fc6"})
        .to_string();
        json!({
            "exception": format!("frappe.exceptions.CharacterLengthExceededError: {msg}"),
            "exc_type": "CharacterLengthExceededError",
            "exc": "[\"Traceback...\"]",
            "_server_messages": json!([inner]).to_string(),
        })
        .to_string()
    }

    /// `MandatoryError` response of `frappe.client.insert` (`model/document.py: _validate_mandatory`,
    /// `"[{doctype}, {name}]: {fields}"`).
    fn mandatory_error(doctype: &str, name: &str, fields: &str) -> String {
        let inner = json!({"message": "Error: Data missing in table <strong>Items</strong>, Row 1",
                           "title": "Message", "indicator": "red", "raise_exception": 1,
                           "__frappe_exc_id": "0d1c4e1d4b7f2c1a9d7f1b2c3d4e5f60718293a4b5c6d7e8f9a0b1c2"})
        .to_string();
        json!({
            "exception": format!("frappe.exceptions.MandatoryError: [{doctype}, {name}]: {fields}"),
            "exc_type": "MandatoryError",
            "exc": "[\"Traceback...\"]",
            "_server_messages": json!([inner]).to_string(),
        })
        .to_string()
    }

    /// `upload_file` response (`handler.py: upload_file` -> `File.as_dict`) with a `generate_hash(10)` File name.
    fn file_upload(name: &str) -> String {
        json!({"message": {"name": name, "file_name": "e2e-x.txt", "is_private": 1,
                           "file_url": "/private/files/e2e-x.txt", "attached_to_name": null}})
        .to_string()
    }

    /// G2 gate flake (`write/file/upload_limited_private` step 3 and `write/file/zip_unzip` step 4, self-check
    /// `--repeat 3`): all-digit File names (`9248432372`, `8624689029`) were compared literally, and then the `<Hn>`
    /// numbers of the next step shifted. A whole value of the key `name`, 10 hex with letters vs 10 digits, is now
    /// paired, and that name stays masked in the text of the next step.
    #[test]
    fn regression_g2_all_digit_generate_hash_file_name() {
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (200, &file_upload("06150af581"), None),
            (200, &file_upload("9248432372"), None),
        );
        assert_eq!(a["body"], b["body"]);
        assert_eq!(a["body"]["message"]["name"], "<H1>");
        assert_eq!(pair.sb.raw_of("<H1>"), Some("9248432372"));
        // The side with digits on the left is paired too.
        let (a, b) = pair.step(
            (200, &file_upload("8624689029"), None),
            (200, &file_upload("ddbbf56e11"), None),
        );
        assert_eq!(a["body"], b["body"]);
        assert_eq!(pair.sa.raw_of("<H2>"), Some("8624689029"));
        // Next step: the name only in the text of a permission message (already mapped).
        let perm = |n: &str| {
            json!({"exc_type": "PermissionError",
                   "_error_message": format!("You need the 'read' permission on <strong>File</strong> {n} to perform this action.")})
            .to_string()
        };
        let (a, b) = pair.step(
            (403, &perm("06150af581"), None),
            (403, &perm("9248432372"), None),
        );
        assert_eq!(a["body"], b["body"]);
        assert!(
            a["body"]["_error_message"]
                .as_str()
                .unwrap()
                .contains("File</strong> <H1> to")
        );
    }

    /// G4 dress rehearsal (`20261212T164134Z`): a deleted File only remains in its Deleted Document row
    /// (`deleted_doctype` File, `deleted_name`, `data` = the document's JSON). Karat `6084204046` vs the oracle's 10
    /// hex with letters are now paired, also inside the text of `data`, so the `<Hn>` numbers of the next rows and
    /// tables do not shift. Other DocTypes stay literal.
    #[test]
    fn all_digit_file_name_in_deleted_document() {
        let row = |dt: &str, n: &str| {
            json!({"message": [{
                "deleted_doctype": dt,
                "deleted_name": n,
                "data": format!("{{\n \"doctype\": \"{dt}\",\n \"name\": \"{n}\",\n \"old_parent\": null\n}}"),
            }]})
            .to_string()
        };
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (200, &row("File", "06150af581"), None),
            (200, &row("File", "6084204046"), None),
        );
        assert_eq!(a["body"], b["body"]);
        assert_eq!(a["body"]["message"][0]["deleted_name"], "<H1>");
        assert!(
            a["body"]["message"][0]["data"]
                .as_str()
                .unwrap()
                .contains("\"name\": \"<H1>\"")
        );
        assert_eq!(pair.sb.raw_of("<H1>"), Some("6084204046"));
        // Deleted Document of another DocType: stays literal and different.
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (200, &row("Kontak Telepon", "0a1b2c3d4e"), None),
            (200, &row("Kontak Telepon", "0812345678"), None),
        );
        assert_ne!(a["body"], b["body"]);
        assert_eq!(b["body"]["message"][0]["deleted_name"], "0812345678");
        // Two 10-digit numbers in a File row are still not paired.
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (200, &row("File", "1765180000"), None),
            (200, &row("File", "1765180001"), None),
        );
        assert_ne!(a["body"], b["body"]);
    }

    /// S18b closing run `20261213T030527Z` (`write/report/save_report_admin` step 6): child row names in the JSON
    /// `data` of Deleted Document that are all letters on both sides are recognized through the structural evidence of
    /// a child row (`parent`/`parenttype`/`parentfield`); an object without all three stays literal.
    #[test]
    fn all_letter_child_name_in_deleted_document_json() {
        let row = |child: &str, other: &str| {
            let data = serde_json::to_string_pretty(&json!({
                "doctype": "Report",
                "name": "e2e-1-rep",
                "columns": [{"doctype": "Report Column", "name": child, "parent": "e2e-1-rep",
                             "parentfield": "columns", "parenttype": "Report", "fieldname": "title"}],
                "lain": {"name": other, "parent": "e2e-1-rep"},
            }))
            .unwrap();
            json!({"message": [{"deleted_doctype": "Report", "deleted_name": "e2e-1-rep", "data": data}]}).to_string()
        };
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (200, &row("jlipdgsejv", "sama"), None),
            (200, &row("jlkutbqsjt", "sama"), None),
        );
        assert_eq!(a["body"], b["body"]);
        assert!(
            a["body"]["message"][0]["data"]
                .as_str()
                .unwrap()
                .contains("\"name\": \"<H1>\"")
        );
        assert_eq!(pair.sb.raw_of("<H1>"), Some("jlkutbqsjt"));
        // An object without `parenttype`/`parentfield` is no child row: different 10-letter words stay literal.
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (200, &row("jlipdgsejv", "navigation"), None),
            (200, &row("jlkutbqsjt", "navigatios"), None),
        );
        assert_ne!(a["body"], b["body"]);
        assert!(
            b["body"]["message"][0]["data"]
                .as_str()
                .unwrap()
                .contains("navigatios")
        );
    }

    /// G4 dress rehearsal (`20261212T182029Z`, `write/file/text_editor_dataurl` step 3): an all-digit File name in
    /// `File.unique_url` (`?fid=`) in an HTML text, before its File object is seen, is paired with the 10 hex with
    /// letters of the other side and stays masked in the next step. Other parameters and two numbers stay literal.
    #[test]
    fn all_digit_file_name_in_fid_text() {
        assert_eq!(
            fid_values(
                "<img src=\"/private/files/a.png?fid=3943672559\"><a href=\"/x?a=1&fid=trr65imahm\">"
            ),
            vec!["3943672559", "trr65imahm"]
        );
        assert!(fid_values("nofid=1234567890 pfid=0a1b2c3d4e ?fid=").is_empty());
        let notes = |fid: &str| {
            json!({"data": {"notes": format!("<p>a <img src=\"/private/files/e2e-te2.png?fid={fid}\"> b</p>")}})
                .to_string()
        };
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (200, &notes("3943672559"), None),
            (200, &notes("a733dc4884"), None),
        );
        assert_eq!(a["body"], b["body"]);
        assert_eq!(pair.sa.raw_of("<H1>"), Some("3943672559"));
        let (a, b) = pair.step(
            (200, &file_upload("3943672559"), None),
            (200, &file_upload("a733dc4884"), None),
        );
        assert_eq!(a["body"], b["body"]);
        // A parameter other than fid: literal.
        let other = |v: &str| {
            json!({"data": {"notes": format!("<img src=\"/files/a.png?v={v}\">")}}).to_string()
        };
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (200, &other("3943672559"), None),
            (200, &other("a733dc4884"), None),
        );
        assert_ne!(a["body"], b["body"]);
        // Two numbers: literal.
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (200, &notes("3943672559"), None),
            (200, &notes("3943672558"), None),
        );
        assert_ne!(a["body"], b["body"]);
    }

    /// K-M6-140 (CI run `20261228T082029Z`, self-check of `write/email/composer_undo_relink`): the File that
    /// `undo_email_send` returns is only a string in the list `attachments` (oracle `6602599962` vs `853ca1019a`), and
    /// the deleted Email Queue holds it as `"fid"` in JSON inside JSON.
    #[test]
    fn all_digit_file_name_in_attachments_and_json_fid() {
        let undo =
            |key: &str, n: &str| json!({"message": {"subject": "Batal", key: [n]}}).to_string();
        let (x, y) = ("6602599962", "853ca1019a");
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (200, &undo("attachments", x), None),
            (200, &undo("attachments", y), None),
        );
        assert_eq!(a["body"], b["body"]);
        assert_eq!(pair.sa.raw_of("<H1>"), Some(x));
        // The same list at another key, two numbers, and a number against a name that is not hex stay literal.
        for (key, x, y) in [
            ("recipients", x, y),
            ("attachments", x, "6602599963"),
            ("attachments", x, "ppp008945c"),
        ] {
            let mut pair = Pair::new();
            let (a, b) = pair.step((200, &undo(key, x), None), (200, &undo(key, y), None));
            assert_ne!(a["body"], b["body"], "{key} {y}");
        }

        let queue = |n: &str| json!([{"fid": n}]).to_string();
        let deleted = |n: &str| json!({"attachments": queue(n), "status": "Not Sent"}).to_string();
        let texts: [&dyn Fn(&str) -> String; 2] = [&queue, &deleted];
        for text in texts {
            assert_eq!(fid_values(&text(x)), [x]);
            let row = |n: &str| json!({"message": [{"data": text(n)}]}).to_string();
            let mut pair = Pair::new();
            let (a, b) = pair.step((200, &row(x), None), (200, &row(y), None));
            assert_eq!(a["body"], b["body"]);
        }
        assert!(
            fid_values(r#"{"fid": 6602599962, "xfid": "6602599962", "fid2": "6602599962"}"#)
                .is_empty()
        );
    }

    /// K-M6-144 (flake gate `20261228T145711Z`, `write/file/nested_chain` steps 6 and 7): both File names of a pair are
    /// all digits. They are paired in the complete File document only, and stay masked in the next step.
    #[test]
    fn two_all_digit_names_of_a_file_document() {
        let (x, y) = ("0458122070", "3876300202");
        let doc = |n: &str, doctype: &str, folder: i64| {
            json!({"message": {"doctype": doctype, "name": n, "is_folder": folder, "file_name": "a.txt"}})
                .to_string()
        };
        let next = |n: &str| {
            json!({"message": {"doctype": "File", "name": "853ca1019a", "attached_to_name": n}})
                .to_string()
        };
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (200, &doc(x, "File", 0), None),
            (200, &doc(y, "File", 0), None),
        );
        assert_eq!(a["body"], b["body"]);
        assert_eq!(pair.sa.raw_of("<H1>"), Some(x));
        assert_eq!(pair.sb.raw_of("<H1>"), Some(y));
        let (a, b) = pair.step((200, &next(x), None), (200, &next(y), None));
        assert_eq!(a["body"], b["body"]);

        // Another DocType, a folder, another length, and an object without `doctype` stay literal.
        let loose =
            |n: &str| json!({"message": {"name": n, "file_url": "/files/a.txt"}}).to_string();
        for (a, b) in [
            (doc(x, "KT Series", 0), doc(y, "KT Series", 0)),
            (doc(x, "File", 1), doc(y, "File", 1)),
            (doc("176518000", "File", 0), doc("176518001", "File", 0)),
            (loose(x), loose(y)),
        ] {
            let mut pair = Pair::new();
            let (left, right) = pair.step((200, &a, None), (200, &b, None));
            assert_ne!(left["body"], right["body"], "{a}");
        }
        // A name that was not paired in its own document stays literal elsewhere.
        let mut pair = Pair::new();
        let (a, b) = pair.step((200, &next(x), None), (200, &next(y), None));
        assert_ne!(a["body"], b["body"]);
    }

    /// Review G2 E-1: the File name rule is only for File objects. An object with the key `name` of another DocType
    /// (the reviewer's repro: `Kontak Telepon`, oracle 10 digits vs Karat 10 hex) stays literal and different, also in
    /// the next step; objects with `doctype` File or with aligned `file_url`/`file_name` are still paired.
    #[test]
    fn file_name_only_for_file_objects() {
        assert!(!file_name_pair(
            false,
            Some("name"),
            "0812345678",
            "0a1b2c3d4e"
        ));
        let obj = |name: &str, extra: Value| {
            let mut m = json!({"name": name});
            if let (Value::Object(m), Value::Object(e)) = (&mut m, extra) {
                m.extend(e);
            }
            json!({"message": [m]}).to_string()
        };
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (
                200,
                &obj("0812345678", json!({"doctype": "Kontak Telepon"})),
                None,
            ),
            (
                200,
                &obj("0a1b2c3d4e", json!({"doctype": "Kontak Telepon"})),
                None,
            ),
        );
        assert_ne!(a["body"], b["body"]);
        assert_eq!(a["body"]["message"][0]["name"], "0812345678");
        // The reviewer's control: the same value at the key `title` in the next step stays different (there is no
        // mapping).
        let (a, b) = pair.step(
            (
                200,
                &json!({"message": [{"title": "0812345678"}]}).to_string(),
                None,
            ),
            (
                200,
                &json!({"message": [{"title": "0a1b2c3d4e"}]}).to_string(),
                None,
            ),
        );
        assert_ne!(a["body"], b["body"]);
        // An object without doctype and without file keys: literal.
        let (a, b) = pair.step(
            (200, &obj("5550001112", json!({})), None),
            (200, &obj("5a5b001112", json!({})), None),
        );
        assert_ne!(a["body"], b["body"]);
        for extra in [
            json!({"doctype": "File"}),
            json!({"file_url": "/files/e2e-x.txt"}),
            json!({"file_name": "e2e-x.txt"}),
        ] {
            let mut pair = Pair::new();
            let (a, b) = pair.step(
                (200, &obj("9248432372", extra.clone()), None),
                (200, &obj("06150af581", extra.clone()), None),
            );
            assert_eq!(a["body"], b["body"], "{extra}");
        }
    }

    /// Limits of the File name rule: two 10-digit numbers, a key other than `name`, letters outside hex, another
    /// length, and a value inside a text stay literal (the difference stays visible).
    #[test]
    fn generate_hash_file_name_negative() {
        assert!(file_name_pair(
            true,
            Some("name"),
            "06150af581",
            "9248432372"
        ));
        assert!(file_name_pair(
            true,
            Some("name"),
            "9248432372",
            "06150af581"
        ));
        assert!(
            !file_name_pair(true, Some("name"), "1765180000", "1765180001"),
            "two numbers"
        );
        assert!(
            !file_name_pair(true, Some("modified"), "06150af581", "9248432372"),
            "other key"
        );
        assert!(
            !file_name_pair(true, None, "06150af581", "9248432372"),
            "array element"
        );
        assert!(
            !file_name_pair(true, Some("name"), "06150gv581", "9248432372"),
            "letter outside hex"
        );
        assert!(
            !file_name_pair(true, Some("name"), "06150af58", "924843237"),
            "length 9"
        );
        assert!(
            !file_name_pair(true, Some("name"), "06150af581", "06150af581"),
            "sama"
        );
        // A 10-digit epoch at another key vs a hash: stays different.
        let mut pair = Pair::new();
        let doc = |k: &str, v: &str| json!({"message": {k: v}}).to_string();
        let (a, b) = pair.step(
            (200, &doc("version", "1765180000"), None),
            (200, &doc("version", "06150af581"), None),
        );
        assert_ne!(a["body"], b["body"]);
        // Two all-digit names at the key `name`: not paired.
        let (a, b) = pair.step(
            (200, &file_upload("1765180000"), None),
            (200, &file_upload("9248432372"), None),
        );
        assert_ne!(a["body"], b["body"]);
        // An all-digit name only in a text (never seen as a whole value of `name`): stays literal.
        let text = |n: &str| json!({"message": format!("File {n} dihapus")}).to_string();
        let (a, b) = pair.step(
            (200, &text("06150af581"), None),
            (200, &text("5550001112"), None),
        );
        assert_ne!(a["body"], b["body"]);
    }

    #[test]
    fn regression_c6a2beb_all_digit_hash_name_in_text() {
        // CI `20261210T203002Z` (`c6a2beb`), `desk/savedocs_errors` steps 5 and 6: the oracle name `4818540434`
        // (time prefix `481` + random `8540434`) was compared literally, and then the `<Hn>` numbers of step 6 shifted.
        let mut pair = Pair::new();
        let long = "e2e-difftest-err-panjang-xxxxxxxx";
        let (a5, b5) = pair.step(
            (
                417,
                &length_error("4818540434", "Title", long, 140),
                Some(win("4818540434")),
            ),
            (
                417,
                &length_error("481gk7vrfm", "Title", long, 140),
                Some(win("481gk7vrfm")),
            ),
        );
        assert_eq!(a5["body"], b5["body"]);
        assert_eq!(a5["raw"], b5["raw"]);
        assert!(
            a5["body"]["exception"]
                .as_str()
                .unwrap()
                .contains("KT Simple <H1>: ")
        );
        let (a6, b6) = pair.step(
            (
                417,
                &length_error("481tma4dlo", "Qty", "3000000000", 11),
                Some(win("481tma4dlo")),
            ),
            (
                417,
                &length_error("48159koih9", "Qty", "3000000000", 11),
                Some(win("48159koih9")),
            ),
        );
        assert_eq!(a6["body"], b6["body"]);
        assert_eq!(a6["raw"], b6["raw"]);
        // The new name in step 6 = <H2> on both sides; a 10-digit number that is equal on both sides stays literal.
        assert_eq!(
            a6["body"]["exception"],
            "frappe.exceptions.CharacterLengthExceededError: KT Simple <H2>: '<strong>Qty</strong>' (3000000000) will get truncated, as max characters allowed is 11"
        );
        assert_eq!(pair.sa.raw_of("<H1>"), Some("4818540434"));
        assert_eq!(pair.sb.raw_of("<H1>"), Some("481gk7vrfm"));
    }

    #[test]
    fn regression_8e7d349_digitless_hash_name_in_text_on_both_sides() {
        // CI `20261210T213833Z` (`8e7d349`), `write/validate/mandatory` step 8: the name of the document that failed to
        // save only occurs in the exception text, and both sides happen to have no digits (prefix `gkm` + a random part
        // of letters only).
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (
                417,
                &mandatory_error("KT Validate", "gkmvcetbic", "item"),
                Some(win("gkmvcetbic")),
            ),
            (
                417,
                &mandatory_error("KT Validate", "gkmcksvobd", "item"),
                Some(win("gkmcksvobd")),
            ),
        );
        assert_eq!(a["body"], b["body"]);
        assert_eq!(a["raw"], b["raw"]);
        assert_eq!(
            a["body"]["exception"],
            "frappe.exceptions.MandatoryError: [KT Validate, <H1>]: item"
        );
    }

    #[test]
    fn different_ten_digit_numbers_stay_visible() {
        // Epoch seconds, `_version_number`, counters: two 10-digit numbers are never paired, even when their prefixes
        // (read as base32hex) happen to match the request windows of both sides (worst case).
        for (x, y) in [
            ("1796609268", "1796609269"),
            ("1765180000", "1765180001"),
            ("0000000001", "0000000002"),
        ] {
            let body = |n: &str| {
                json!({"v": n, "msg": format!("version {n} saved"), "e": format!("KT Simple {n}: gagal")})
                    .to_string()
            };
            let mut pair = Pair::new();
            let (a, b) = pair.step((200, &body(x), Some(win(x))), (200, &body(y), Some(win(y))));
            assert_eq!(a["body"]["v"], x);
            assert_eq!(b["body"]["v"], y);
            assert_eq!(a["body"]["msg"], format!("version {x} saved"));
            assert_eq!(b["body"]["e"], format!("KT Simple {y}: gagal"));
            assert_ne!(a["raw"], b["raw"]);
        }
        // A number vs a name of digits and letters: a number without a time prefix that matches its window stays
        // literal.
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (
                417,
                &length_error("1796609268", "Title", "x", 140),
                Some(win("481aaaaaa1")),
            ),
            (
                417,
                &length_error("481gk7vrfm", "Title", "x", 140),
                Some(win("481gk7vrfm")),
            ),
        );
        assert_ne!(a["body"]["exception"], b["body"]["exception"]);
        assert!(
            a["body"]["exception"]
                .as_str()
                .unwrap()
                .contains("1796609268")
        );
    }

    #[test]
    fn plain_word_without_digits_stays_visible() {
        // `navigation` vs `revalidate` (letters a-v): their time prefixes are far apart (`nav` = 23903, `rev` = 28127
        // deciseconds), so they cannot both match a window as wide as one request.
        for wa in [None, Some(win("navigation"))] {
            let mut pair = Pair::new();
            let (a, b) = pair.step(
                (
                    417,
                    &mandatory_error("KT Simple", "navigation", "title"),
                    wa,
                ),
                (
                    417,
                    &mandatory_error("KT Simple", "revalidate", "title"),
                    wa,
                ),
            );
            assert_ne!(a["body"]["exception"], b["body"]["exception"]);
        }
        // An ordinary word vs a valid new name: a word without time evidence on its side is not paired.
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (
                417,
                &mandatory_error("KT Validate", "navigation", "item"),
                Some(win("gkmaaaaaaa")),
            ),
            (
                417,
                &mandatory_error("KT Validate", "gkmcksvobd", "item"),
                Some(win("gkmcksvobd")),
            ),
        );
        assert_eq!(
            a["body"]["exception"],
            "frappe.exceptions.MandatoryError: [KT Validate, navigation]: item"
        );
        assert_ne!(a["body"]["exception"], b["body"]["exception"]);
        // A header `must-revalidate` on only one side gets no number (no pair).
        let mut pair = Pair::new();
        let (a, _) = pair.step(
            (
                200,
                r#"{"html":"<nav class=\"navigation\">"}"#,
                Some(win("navigation")),
            ),
            (200, r#"{"html":"<nav>"}"#, Some(win("navigation"))),
        );
        assert_eq!(a["body"]["html"], "<nav class=\"navigation\">");
    }

    #[test]
    fn inconsistent_mapping_between_steps_still_fails() {
        // Step 1: an all-digit name (oracle) and one of digits and letters (Karat) → <H1> on both sides.
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (
                200,
                r#"{"docs":[{"name":"4818540434","title":"e2e-x"}]}"#,
                Some(win("4818540434")),
            ),
            (
                200,
                r#"{"docs":[{"name":"481gk7vrfm","title":"e2e-x"}]}"#,
                Some(win("481gk7vrfm")),
            ),
        );
        assert_eq!(a["body"], b["body"]);
        assert_eq!(a["body"]["docs"][0]["name"], "<H1>");
        // Step 2: the oracle refers to the document of step 1, Karat to another name (new, no digits, valid time
        // prefix).
        let (a, b) = pair.step(
            (
                417,
                &mandatory_error("KT Simple", "4818540434", "title"),
                Some(win("48aaaaaaaa")),
            ),
            (
                417,
                &mandatory_error("KT Simple", "48acksvobd", "title"),
                Some(win("48acksvobd")),
            ),
        );
        assert_eq!(
            a["body"]["exception"],
            "frappe.exceptions.MandatoryError: [KT Simple, <H1>]: title"
        );
        assert_eq!(
            b["body"]["exception"],
            "frappe.exceptions.MandatoryError: [KT Simple, <H2>]: title"
        );
        // The letter side: oracle `gkmvcetbic` (whole value) = <H1>; in the next step Karat names another one.
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (200, r#"{"name":"gkmvcetbic"}"#, Some(win("gkmvcetbic"))),
            (200, r#"{"name":"gkm1ksvobd"}"#, Some(win("gkm1ksvobd"))),
        );
        assert_eq!(a["body"], b["body"]);
        let (a, b) = pair.step(
            (
                417,
                &mandatory_error("KT Validate", "gkmvcetbic", "item"),
                Some(win("gkmaaaaaaa")),
            ),
            (
                417,
                &mandatory_error("KT Validate", "gkmcksvobd", "item"),
                Some(win("gkmcksvobd")),
            ),
        );
        assert_ne!(a["body"]["exception"], b["body"]["exception"]);
    }

    #[test]
    fn different_hash_name_order_stays_visible() {
        // Two documents per side (composition all digits / all letters), then a list in a different order.
        let mut pair = Pair::new();
        let (a, b) = pair.step(
            (
                200,
                r#"{"docs":[{"name":"4818540434"},{"name":"gkmvcetbic"}]}"#,
                Some(ReqWindow {
                    start_ds: ds_for("4818540434"),
                    end_ds: ds_for("4818540434") + 1,
                }),
            ),
            (
                200,
                r#"{"docs":[{"name":"481gk7vrfm"},{"name":"gkmcksvobd"}]}"#,
                Some(win("481gk7vrfm")),
            ),
        );
        assert_eq!(a["body"], b["body"]);
        let (a, b) = pair.step(
            (200, r#"{"data":["4818540434","gkmvcetbic"]}"#, None),
            (200, r#"{"data":["gkmcksvobd","481gk7vrfm"]}"#, None),
        );
        assert_eq!(a["body"]["data"], json!(["<H1>", "<H2>"]));
        assert_eq!(b["body"]["data"], json!(["<H2>", "<H1>"]));
        // Names in a text that differ because of the order are visible too.
        let (a, b) = pair.step(
            (200, r#"{"msg":"4818540434 lalu gkmvcetbic"}"#, None),
            (200, r#"{"msg":"gkmcksvobd lalu 481gk7vrfm"}"#, None),
        );
        assert_ne!(a["body"]["msg"], b["body"]["msg"]);
    }

    #[test]
    fn request_window_and_time_prefix() {
        // `_get_timestamp_prefix`: the last three characters of b32hexencode(5 bytes) = the lowest 15 bits of the
        // deciseconds.
        let w = ReqWindow {
            start_ds: 32_768 * 548_383 + 32_766,
            end_ds: 32_768 * 548_383 + 32_769,
        };
        // Across the cycle boundary: 32766, 32767, 0, 1 (plus the slack of 2).
        assert!(w.admits("vvu0000000")); // 32766
        assert!(w.admits("vvv0000000")); // 32767
        assert!(w.admits("0000000000")); // 0
        assert!(w.admits("0030000000")); // 3 = end + slack
        assert!(!w.admits("0040000000")); // 4
        assert!(!w.admits("vvr0000000")); // 32763
        assert!(!w.admits("abcdefghiw")); // not base32hex
        assert!(!w.admits("000000000")); // 9 characters
        let wide = ReqWindow {
            start_ds: 0,
            end_ds: TS_PREFIX_PERIOD,
        };
        assert!(!wide.admits("4818540434"));
        let reversed = ReqWindow {
            start_ds: 100,
            end_ds: 10,
        };
        assert!(!reversed.admits("0030000000"));
        let t0 = std::time::UNIX_EPOCH + std::time::Duration::from_millis(1_796_942_536_789);
        let t1 = t0 + std::time::Duration::from_millis(250);
        assert_eq!(
            ReqWindow::from_times(t0, t1),
            ReqWindow {
                start_ds: 17_969_425_367,
                end_ds: 17_969_425_370,
            }
        );
    }

    /// SplitMix64: a small seeded RNG for property tests (without a dependency).
    struct SplitMix(u64);

    impl SplitMix {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }

        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    const B32HEX: &[u8; 32] = b"0123456789abcdefghijklmnopqrstuv";

    /// `frappe/model/naming.py: _get_timestamp_prefix` without `request_part`, rewritten directly from upstream:
    /// `b32hexencode((ds % 32**4).to_bytes(5, "big")).decode()[-3:].lower()`.
    fn v16_prefix(ds: i64) -> String {
        let ts = u64::try_from(ds.rem_euclid(32_i64.pow(4))).unwrap();
        // 5 bytes = 40 bits = 8 base32hex characters, from the highest bit.
        let enc: Vec<u8> = (0..8)
            .map(|i| B32HEX[usize::try_from((ts >> (35 - 5 * i)) & 31).unwrap()])
            .collect();
        String::from_utf8(enc[5..].to_vec()).unwrap()
    }

    /// Composition class of the characters: 0 = uniformly random, 1 = digits only, 2 = letters only.
    fn pick(rng: &mut SplitMix, class: u64) -> u8 {
        match class {
            1 => B32HEX[usize::try_from(rng.below(10)).unwrap()],
            2 => B32HEX[10 + usize::try_from(rng.below(22)).unwrap()],
            _ => B32HEX[usize::try_from(rng.below(32)).unwrap()],
        }
    }

    /// v16 `make_autoname("hash")` = `(_get_timestamp_prefix() + _generate_random_string(7))[:10]`, with a random part
    /// whose composition is biased so that names of digits only or letters only occur often.
    fn v16_name(rng: &mut SplitMix, ds: i64) -> String {
        let class = rng.below(3);
        let rand7: String = (0..7).map(|_| char::from(pick(rng, class))).collect();
        format!("{}{rand7}", v16_prefix(ds))
            .chars()
            .take(10)
            .collect()
    }

    /// Time at which a name is made (deciseconds), with a biased prefix: uniform, all digits, or all letters.
    fn biased_ds(rng: &mut SplitMix) -> i64 {
        let class = rng.below(3);
        let v = (0..3).fold(0_i64, |acc, _| {
            let c = pick(rng, class);
            let d = if c.is_ascii_digit() {
                i64::from(c - b'0')
            } else {
                i64::from(c - b'a') + 10
            };
            acc * 32 + d
        });
        let base: i64 = 17_969_425_360 + i64::try_from(rng.below(1 << 20)).unwrap() * 32_768;
        base - base.rem_euclid(32_768) + v
    }

    #[test]
    fn property_v16_hash_names_differing_only_in_name_always_equal() {
        let seed = std::env::var("KARAT_NORMALIZE_SEED")
            .ok()
            .and_then(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok())
            .unwrap_or(0x4B29_6735_2023_1211);
        println!("property seed for hash names: {seed:016x} (KARAT_NORMALIZE_SEED)");
        let mut rng = SplitMix(seed);
        let (mut cases, mut both_digit, mut plain_text) = (0, 0, 0);
        for case in 0..4000 {
            // Per step: the oracle, then Karat, in order; the names are made within their own requests.
            let mut steps = Vec::new();
            for _ in 0..3 {
                let g_o = biased_ds(&mut rng);
                let w_o = ReqWindow {
                    start_ds: g_o - i64::try_from(rng.below(3)).unwrap(),
                    end_ds: g_o + i64::try_from(rng.below(20)).unwrap(),
                };
                let g_k = w_o.end_ds + i64::try_from(rng.below(10)).unwrap();
                let w_k = ReqWindow {
                    start_ds: g_k - i64::try_from(rng.below(3)).unwrap(),
                    end_ds: g_k + i64::try_from(rng.below(10)).unwrap(),
                };
                steps.push((
                    (v16_name(&mut rng, g_o), w_o),
                    (v16_name(&mut rng, g_k), w_k),
                ));
            }
            let digits = |n: &str| n.bytes().all(|c| c.is_ascii_digit());
            let boundary = steps.iter().any(|((o, _), (k, _))| digits(o) && digits(k));
            // Names whose composition is no evidence (letters only or digits only) and that only occur in a text (step
            // 1).
            let plain = |n: &str| digits(n) || n.bytes().all(|c| c.is_ascii_lowercase());
            if !boundary && (plain(&steps[0].0.0) || plain(&steps[0].1.0)) {
                plain_text += 1;
            }
            let ctx = format!("seed {seed:016x}, case {case}, names {steps:?}");
            let mut pair = Pair::new();
            let mut all_equal = true;
            let ((n1o, w1o), (n1k, w1k)) = &steps[0];
            let ((n2o, w2o), (n2k, w2k)) = &steps[1];
            let ((n3o, w3o), (n3k, w3k)) = &steps[2];
            // Step 1: a new name only in a text (failed insert).
            let body1 = |n: &str| mandatory_error("KT Validate", n, "item");
            // Step 2: the insert succeeds, the name as a whole value and in a text.
            let body2 = |n: &str| {
                json!({"docs": [{"name": n, "title": "e2e-x", "doctype": "KT Simple"}],
                       "message": format!("KT Simple {n} tersimpan")})
                .to_string()
            };
            // Step 3: the name of step 2 (already mapped) and a new name of step 3 in a text.
            let body3 = |known: &str, fresh: &str| {
                json!({"exception": format!("frappe.exceptions.LinkValidationError: KT Simple {known}: {fresh}"),
                       "data": [known]})
                .to_string()
            };
            for (a, b) in [
                pair.step(
                    (417, &body1(n1o), Some(*w1o)),
                    (417, &body1(n1k), Some(*w1k)),
                ),
                pair.step(
                    (200, &body2(n2o), Some(*w2o)),
                    (200, &body2(n2k), Some(*w2k)),
                ),
                pair.step(
                    (417, &body3(n2o, n3o), Some(*w3o)),
                    (417, &body3(n2k, n3k), Some(*w3k)),
                ),
            ] {
                if boundary {
                    all_equal &= a["body"] == b["body"] && a["raw"] == b["raw"];
                } else {
                    assert_eq!(a["body"], b["body"], "{ctx}");
                    assert_eq!(a["raw"], b["raw"], "{ctx}");
                }
            }
            if boundary {
                // Documented limit: two all-digit names in the same position are not paired.
                both_digit += 1;
                assert!(!all_equal, "{ctx}");
            }
            cases += 1;
        }
        println!(
            "cases {cases}, names without composition evidence only in text {plain_text}, two-number limit {both_digit}"
        );
        assert!(both_digit > 0 && both_digit < cases / 10);
        assert!(plain_text > cases / 4);
    }

    #[test]
    fn property_different_random_numbers_and_words_stay_visible() {
        let seed = std::env::var("KARAT_NORMALIZE_SEED")
            .ok()
            .and_then(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok())
            .unwrap_or(0x4B29_6735_2023_1211);
        println!("property seed number/word: {seed:016x} (KARAT_NORMALIZE_SEED)");
        let mut rng = SplitMix(seed ^ 0x5555);
        for case in 0..4000 {
            // Two different 10-digit numbers, with the windows of both sides deliberately containing their prefixes
            // (worst case).
            let num = |rng: &mut SplitMix| -> String {
                (0..10).map(|_| char::from(pick(rng, 1))).collect()
            };
            let (x, y) = (num(&mut rng), num(&mut rng));
            if x == y {
                continue;
            }
            let body = |n: &str| json!({"v": n, "t": format!("versi {n} disimpan")}).to_string();
            let mut pair = Pair::new();
            let (a, b) = pair.step(
                (200, &body(&x), Some(win(&x))),
                (200, &body(&y), Some(win(&y))),
            );
            assert_ne!(
                a["body"]["v"], b["body"]["v"],
                "seed {seed:016x}, case {case}"
            );
            assert_ne!(
                a["body"]["t"], b["body"]["t"],
                "seed {seed:016x}, case {case}"
            );
            // Two different words of letters a-v in a text, without time evidence on their sides: stay literal.
            let word = |rng: &mut SplitMix| -> String {
                (0..10).map(|_| char::from(pick(rng, 2))).collect()
            };
            let (u, v) = (word(&mut rng), word(&mut rng));
            if u == v {
                continue;
            }
            let g = biased_ds(&mut rng);
            let w = Some(ReqWindow {
                start_ds: g,
                end_ds: g + 5,
            });
            let admitted = |s: &str| w.is_some_and(|w| w.admits(s));
            let text = |n: &str| json!({"m": format!("[KT Simple, {n}]: title")}).to_string();
            let mut pair = Pair::new();
            let (a, b) = pair.step((417, &text(&u), w), (417, &text(&v), w));
            if !(admitted(&u) && admitted(&v)) {
                assert_ne!(
                    a["body"]["m"], b["body"]["m"],
                    "seed {seed:016x}, case {case}"
                );
            }
        }
    }

    /// H6 (acceptance 5.7): the depth is scanned iteratively; strings and escapes do not count.
    #[test]
    fn iterative_json_depth() {
        assert_eq!(json_depth(r#"{"a":[1,{"b":"[[[{{{"}]}"#), 3);
        assert_eq!(json_depth(r#""\"[[""#), 0);
        assert_eq!(json_depth("[]"), 1);
        assert_eq!(json_depth("12"), 0);
    }

    fn deep_array(n: usize) -> String {
        format!("{}7{}", "[".repeat(n), "]".repeat(n))
    }

    /// H6: bodies of 300 and 1,100 levels are parsed and compared on a thread with a large stack; deeper than
    /// [`MAX_JSON_DEPTH`] they become a string with a warning.
    #[test]
    fn deep_body_300_and_1100_levels() {
        on_big_stack("test-h6", || {
            for n in [300, 1_100] {
                let body = deep_array(n);
                // Default serde rejects > 128 levels; parse_json does not.
                assert!(serde_json::from_str::<Value>(&body).is_err());
                let v = parse_json(&body).unwrap();
                let mut cur = &v;
                let mut depth = 0;
                while let Value::Array(a) = cur {
                    depth += 1;
                    cur = &a[0];
                }
                assert_eq!((depth, cur), (n, &json!(7)));
                let (doc, warn) =
                    build_doc_checked(200, &hdrs(&[CT]), body.as_bytes(), json!({})).unwrap();
                assert!(warn.is_none(), "{warn:?}");
                assert!(doc["body"].is_array());
                // Both sides go through the full normalization without a stack overflow.
                let (a, b) = full((200, &[CT], &body), (200, &[CT], &body));
                assert_eq!(a["body"], b["body"]);
                let other = deep_array(n).replacen('7', "8", 1);
                let (a, b) = full((200, &[CT], &body), (200, &[CT], &other));
                assert_ne!(a["body"], b["body"]);
            }
            let too_deep = deep_array(MAX_JSON_DEPTH + 1);
            let err = parse_json(&too_deep).unwrap_err();
            assert!(err.contains("exceeds the limit 2000"), "{err}");
            let (doc, warn) =
                build_doc_checked(200, &hdrs(&[CT]), too_deep.as_bytes(), json!({})).unwrap();
            assert!(doc["body"].is_string());
            assert!(warn.unwrap().contains("compared as a string"));
            // Broken JSON gets a warning too; a Content-Type other than JSON does not.
            let (_, warn) = build_doc_checked(200, &hdrs(&[CT]), b"{\"a\":", json!({})).unwrap();
            assert!(warn.is_some());
            let (doc, warn) = build_doc_checked(200, &hdrs(&[CT]), b"", json!({})).unwrap();
            assert!(warn.is_none());
            assert_eq!(doc["body"], json!(""));
            let (_, warn) = build_doc_checked(
                200,
                &hdrs(&[("Content-Type", "text/html")]),
                b"{\"a\":",
                json!({}),
            )
            .unwrap();
            assert!(warn.is_none());
        })
        .unwrap();
    }

    /// H7: the nginx ETag of a static file (`"<mtime>-<size>"`) is compared by its size part only; the HTTP date header
    /// (`Last-Modified`) becomes `<HTTPDATE>` (the runner checks its drift against `ts_tolerance`).
    #[test]
    fn nginx_etag_and_httpdate_header() {
        let file = |etag: &'static str, lm: &'static str| -> [(&'static str, &'static str); 3] {
            [
                ("Content-Type", "text/plain"),
                ("ETag", etag),
                ("Last-Modified", lm),
            ]
        };
        let a = file("\"6b1b6187-13\"", "Fri, 11 Dec 2026 02:36:15 GMT");
        let b = file("\"6b1b619f-13\"", "Fri, 11 Dec 2026 02:36:39 GMT");
        // Without mask_file_etag (not a request for an uploaded file, e.g. /assets): the whole ETag is compared.
        let (da, db) = full((200, &a, "x"), (200, &b, "x"));
        assert_ne!(da["headers"]["etag"], db["headers"]["etag"]);
        assert!(is_site_file_path("/private/files/a.txt") && is_site_file_path("/files/a b.txt"));
        assert!(!is_site_file_path("/assets/frappe/x.js") && !is_site_file_path("/api/method/x"));
        let full = |a: (u16, &[(&str, &str)], &str), b: (u16, &[(&str, &str)], &str)| {
            let mut sa = SideNorm::new("oracle.localhost", "http://oracle.localhost:8020");
            let mut sb = SideNorm::new("karat.localhost", "http://karat.localhost:8022");
            let mut da = build_doc(a.0, &hdrs(a.1), a.2.as_bytes(), json!({})).unwrap();
            let mut db = build_doc(b.0, &hdrs(b.1), b.2.as_bytes(), json!({})).unwrap();
            for (d, s) in [(&mut da, &sa), (&mut db, &sb)] {
                mask_file_etag(d).unwrap();
                mask(d, s).unwrap();
            }
            normalize_pair(&mut da, &mut db, &mut sa, &mut sb).unwrap();
            (da, db)
        };
        let (da, db) = full((200, &a, "x"), (200, &b, "x"));
        assert_eq!(da["headers"]["etag"], json!(["\"<MTIME>-13\""]));
        assert_eq!(da["headers"]["etag"], db["headers"]["etag"]);
        assert_eq!(da["headers"]["last-modified"], json!(["<HTTPDATE>"]));
        assert_eq!(
            da["headers"]["last-modified"],
            db["headers"]["last-modified"]
        );
        // A different size stays visible; a weak ETag (gzip) keeps `W/`.
        let c = file("W/\"6b1b619f-14\"", "Fri, 11 Dec 2026 02:36:39 GMT");
        let (da, dc) = full((200, &a, "x"), (200, &c, "x"));
        assert_eq!(dc["headers"]["etag"], json!(["W/\"<MTIME>-14\""]));
        assert_ne!(da["headers"]["etag"], dc["headers"]["etag"]);
        // An ETag that is not in nginx style (a content hash of Frappe/Werkzeug) is not touched.
        let d = [
            ("Content-Type", "text/plain"),
            ("ETag", "\"5d41402abc4b2a76\""),
        ];
        let (dd, _) = full((200, &d, "x"), (200, &d, "x"));
        assert_eq!(dd["headers"]["etag"], json!(["\"5d41402abc4b2a76\""]));
    }

    /// Normalizer `traceback_html` (www.md 7.2): the content of the ErrorPage traceback block is masked in `raw` and
    /// `body`, the other parts of the page are still compared.
    #[test]
    fn html_traceback_is_masked() {
        let page = |tb: &str, title: &str| {
            format!(
                "<html><h1>{title}</h1><div class=\"error-content hidden\">\n<pre><code>{tb}</code></pre></div></html>"
            )
        };
        let html = [("Content-Type", "text/html; charset=utf-8")];
        let a = page(
            "Traceback (most recent call last):\n  File \"apps/frappe/frappe/app.py\", line 1\nValueError: x",
            "Server Error",
        );
        let b = page("ValueError: x", "Server Error");
        let (da, db) = full((500, &html, &a), (500, &html, &b));
        assert_eq!(da["raw"], db["raw"]);
        assert_eq!(da["body"], db["body"]);
        assert!(
            da["raw"]
                .as_str()
                .unwrap()
                .contains("<pre><code><TRACEBACK></code></pre>")
        );
        let c = page("ValueError: x", "Lain");
        let (da, dc) = full((500, &html, &a), (500, &html, &c));
        assert_ne!(da["raw"], dc["raw"]);
    }
}
