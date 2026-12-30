//! The URL map of `/api` (`frappe/api/__init__.py:API_URL_MAP`) and a port of the werkzeug 3.1.9 matcher (the version
//! in the oracle container): `werkzeug/routing/rules.py:Rule._parse_rule` and
//! `werkzeug/routing/matcher.py:StateMachineMatcher`.
//!
//! `Map([Submount("/api", v1), Submount("/api/v1", v1), Submount("/api/v2", v2)], strict_slashes=False,
//! merge_slashes=False)`. The semantics visible from outside (docs/m2/api.md 2.2):
//!
//! - The path is split at `/`; static transitions are tried first, then dynamic ones by weight (`Weighting`).
//!   `<path:x>` (`PathConverter`, `[^/].*?`) swallows the rest of the path.
//! - A rule ending in `/` is matched through the static part `""` after the `suffixed` part; that branch does **not**
//!   record `have_match_for`, so a wrong method becomes `NotFound` (404), not 405.
//! - A rule without a trailing slash whose path matches but whose method does not fills `have_match_for` -> 405 with
//!   `Allow`. The upstream order of `Allow` comes from a Python `set` (random `PYTHONHASHSEED`); Karat uses the order
//!   of the rules (DEV-18).
//! - A rule whose `methods` contains `GET` automatically gets `HEAD` (`Rule.__init__`).
//!
//! The regex matcher of the converters is replaced with a piecewise matcher without regex (`[^/]+` greedy, `[^/].*?`
//! lazy without `\n`, literals, `(?<!/)(/?)\Z` for the `suffixed` part), with the same backtracking as the `re` engine.

use crate::bridge::Endpoint;
use std::sync::LazyLock;

/// One rule of `url_rules` (without the submount prefix).
struct RuleDef {
    rule: &'static str,
    /// `None` = all methods.
    methods: Option<&'static [&'static str]>,
    endpoint: Endpoint,
}

const fn rule(
    rule: &'static str,
    methods: Option<&'static [&'static str]>,
    endpoint: Endpoint,
) -> RuleDef {
    RuleDef {
        rule,
        methods,
        endpoint,
    }
}

/// `frappe/api/v1.py:url_rules`.
const V1_RULES: [RuleDef; 7] = [
    rule("/method/<path:method>", None, Endpoint::V1Rpc),
    rule(
        "/resource/<doctype>",
        Some(&["GET", "QUERY"]),
        Endpoint::V1List,
    ),
    rule("/resource/<doctype>", Some(&["POST"]), Endpoint::V1Create),
    rule(
        "/resource/<doctype>/<path:name>/",
        Some(&["GET"]),
        Endpoint::V1Read,
    ),
    rule(
        "/resource/<doctype>/<path:name>/",
        Some(&["PUT"]),
        Endpoint::V1Update,
    ),
    rule(
        "/resource/<doctype>/<path:name>/",
        Some(&["DELETE"]),
        Endpoint::V1Delete,
    ),
    rule(
        "/resource/<doctype>/<path:name>/",
        Some(&["POST", "QUERY"]),
        Endpoint::V1DocMethod,
    ),
];

/// `frappe/api/v2.py:url_rules`.
const V2_RULES: [RuleDef; 23] = [
    rule("/mcp", Some(&["POST", "GET", "DELETE"]), Endpoint::V2Mcp),
    rule("/discovery", Some(&["GET"]), Endpoint::V2DiscoveryRoot),
    rule(
        "/discovery/search",
        Some(&["GET"]),
        Endpoint::V2DiscoverySearch,
    ),
    rule(
        "/discovery/method",
        Some(&["GET"]),
        Endpoint::V2DiscoveryMethods,
    ),
    rule(
        "/discovery/method/<method>",
        Some(&["GET"]),
        Endpoint::V2DiscoveryMethod,
    ),
    rule(
        "/discovery/doctype/<doctype>",
        Some(&["GET"]),
        Endpoint::V2DiscoveryDoctypeMethods,
    ),
    rule(
        "/discovery/doctype/<doctype>/method/<method>",
        Some(&["GET"]),
        Endpoint::V2DiscoveryDoctypeMethod,
    ),
    rule("/method/login", None, Endpoint::V2Login),
    rule("/method/logout", Some(&["POST"]), Endpoint::V2Logout),
    rule("/method/ping", None, Endpoint::V2Ping),
    rule(
        "/method/upload_file",
        Some(&["POST"]),
        Endpoint::V2UploadFile,
    ),
    rule("/method/<method>", None, Endpoint::V2Rpc),
    rule(
        "/method/run_doc_method",
        Some(&["GET", "POST", "QUERY"]),
        Endpoint::V2RunDocMethod,
    ),
    rule("/method/<doctype>/<method>", None, Endpoint::V2DoctypeRpc),
    rule(
        "/document/<doctype>",
        Some(&["GET", "QUERY"]),
        Endpoint::V2List,
    ),
    rule("/document/<doctype>", Some(&["POST"]), Endpoint::V2Create),
    rule(
        "/document/<doctype>/<path:name>/",
        Some(&["GET"]),
        Endpoint::V2Read,
    ),
    rule(
        "/document/<doctype>/<path:name>/copy",
        Some(&["GET"]),
        Endpoint::V2Copy,
    ),
    rule(
        "/document/<doctype>/<path:name>/",
        Some(&["PATCH", "PUT"]),
        Endpoint::V2Update,
    ),
    rule(
        "/document/<doctype>/<path:name>/",
        Some(&["DELETE"]),
        Endpoint::V2Delete,
    ),
    rule(
        "/document/<doctype>/<path:name>/method/<method>/",
        Some(&["GET", "POST", "QUERY"]),
        Endpoint::V2DocMethod,
    ),
    rule("/doctype/<doctype>/meta", Some(&["GET"]), Endpoint::V2Meta),
    rule(
        "/doctype/<doctype>/count",
        Some(&["GET", "QUERY"]),
        Endpoint::V2Count,
    ),
];

/// The match result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Matched {
    /// A rule matches: the endpoint and the path arguments (`to_python` of the default/path converter = the text as
    /// is).
    Hit {
        endpoint: Endpoint,
        args: Vec<(&'static str, String)>,
    },
    /// `MethodNotAllowed(valid_methods=list(have_match_for))`. The order = the order in which rules are tried (DEV-18).
    MethodNotAllowed(Vec<&'static str>),
    /// `NotFound` (`api.handle` turns it into a `DoesNotExistError` without a message).
    NotFound,
}

/// The werkzeug converters that Frappe's rules use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Conv {
    /// `UnicodeConverter`: `[^/]+`, weight 100, `part_isolating`.
    Default,
    /// `PathConverter`: `[^/].*?`, weight 200, not `part_isolating` (final part).
    Path,
}

impl Conv {
    fn weight(self) -> i64 {
        match self {
            Conv::Default => 100,
            Conv::Path => 200,
        }
    }
}

/// A content piece of one dynamic part.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Piece {
    Lit(String),
    Var(&'static str, Conv),
}

/// `Weighting(number_static_weights, static_weights, number_argument_weights, argument_weights)`, compared
/// lexicographically like a Python tuple.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Weighting(i64, Vec<(i64, i64)>, i64, Vec<i64>);

/// `RulePart`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Part {
    /// Static part: exact text.
    static_text: Option<String>,
    /// Dynamic part: pieces.
    pieces: Vec<Piece>,
    final_: bool,
    suffixed: bool,
    weight: Weighting,
}

/// The parser state of one part (`Rule._parse_rule`: `content`, `static`, weights, `final`).
#[derive(Default)]
struct PartBuilder {
    pieces: Vec<Piece>,
    static_text: String,
    dynamic: bool,
    argument_weights: Vec<i64>,
    static_weights: Vec<(i64, i64)>,
    final_: bool,
}

impl PartBuilder {
    fn weight(&mut self) -> Weighting {
        Weighting(
            -(self.static_weights.len() as i64),
            std::mem::take(&mut self.static_weights),
            -(self.argument_weights.len() as i64),
            std::mem::take(&mut self.argument_weights),
        )
    }

    /// `yield RulePart(...)`, then reset.
    fn finish(&mut self, suffixed: bool) -> Part {
        let weight = self.weight();
        let part = Part {
            static_text: (!self.dynamic).then(|| std::mem::take(&mut self.static_text)),
            pieces: std::mem::take(&mut self.pieces),
            final_: self.final_,
            suffixed,
            weight,
        };
        *self = PartBuilder::default();
        part
    }
}

/// `Rule._parse_rule(rule)`.
fn parse_rule(rule: &'static str) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut b = PartBuilder::default();
    let bytes = rule.as_bytes();
    let mut pos = 0;
    while pos < rule.len() {
        if bytes[pos] == b'/' {
            if b.final_ {
                b.pieces.push(Piece::Lit("/".into()));
            } else {
                parts.push(b.finish(false));
            }
            pos += 1;
        } else if bytes[pos] == b'<' {
            let end = rule[pos..].find('>').map_or(rule.len(), |i| pos + i);
            let inner = &rule[pos + 1..end];
            let (conv, name) = match inner.split_once(':') {
                Some(("path", n)) => (Conv::Path, n),
                Some((_, n)) => (Conv::Default, n),
                None => (Conv::Default, inner),
            };
            if !b.dynamic {
                // The static content so far becomes part of the pattern.
                if !b.static_text.is_empty() {
                    let text = std::mem::take(&mut b.static_text);
                    b.pieces.push(Piece::Lit(text));
                }
                b.dynamic = true;
            }
            if conv == Conv::Path {
                b.final_ = true;
            }
            b.pieces.push(Piece::Var(name, conv));
            b.argument_weights.push(conv.weight());
            pos = end + 1;
        } else {
            let end = rule[pos..].find(['/', '<']).map_or(rule.len(), |i| pos + i);
            let text = &rule[pos..end];
            let n = b.static_weights.len() as i64;
            b.static_weights.push((n, -(text.len() as i64)));
            if b.dynamic {
                b.pieces.push(Piece::Lit(text.to_owned()));
            } else {
                b.static_text.push_str(text);
            }
            pos = end;
        }
    }
    // The last part: a non-isolating converter followed by `/` -> `(?<!/)(/?)` plus the static part `""`.
    let suffixed = b.final_ && matches!(b.pieces.last(), Some(Piece::Lit(l)) if l == "/");
    if suffixed {
        b.pieces.pop();
    }
    let last = b.finish(suffixed);
    let weight = last.weight.clone();
    parts.push(last);
    if suffixed {
        parts.push(Part {
            static_text: Some(String::new()),
            pieces: Vec::new(),
            final_: false,
            suffixed: false,
            weight,
        });
    }
    parts
}

/// A rule bound to the map.
struct BoundRule {
    endpoint: Endpoint,
    /// Methods (uppercase) with the automatic `HEAD`; `None` = all.
    methods: Option<Vec<&'static str>>,
}

impl BoundRule {
    fn allows(&self, method: &str) -> bool {
        self.methods.as_ref().is_none_or(|m| m.contains(&method))
    }
}

/// `State` matcher.
#[derive(Default)]
struct State {
    dynamic: Vec<(Part, usize)>,
    rules: Vec<usize>,
    static_: Vec<(String, usize)>,
}

/// `StateMachineMatcher`.
struct Matcher {
    states: Vec<State>,
    rules: Vec<BoundRule>,
}

impl Matcher {
    fn new() -> Self {
        let mut m = Matcher {
            states: vec![State::default()],
            rules: Vec::new(),
        };
        let groups: [(&'static str, &[RuleDef]); 3] = [
            ("/api", &V1_RULES),
            ("/api/v1", &V1_RULES),
            ("/api/v2", &V2_RULES),
        ];
        for (prefix, defs) in groups {
            for def in defs {
                m.add(prefix, def);
            }
        }
        m.update();
        m
    }

    /// `Submount(prefix, rules)`: the rule `prefix + def.rule`. The prefix and the rule are parsed separately (the
    /// prefix is entirely static without a trailing slash, a rule always starts with `/`, so its empty first part is
    /// dropped); weights are computed per part, so the result equals parsing the joined text.
    fn add(&mut self, prefix: &'static str, def: &RuleDef) {
        // The domain part (empty subdomain), then the path parts.
        let mut parts = vec![Part {
            static_text: Some(String::new()),
            pieces: Vec::new(),
            final_: false,
            suffixed: false,
            weight: Weighting(0, Vec::new(), 0, Vec::new()),
        }];
        parts.extend(parse_rule(prefix));
        parts.extend(parse_rule(def.rule).into_iter().skip(1));
        let mut state = 0;
        for part in parts {
            if let Some(text) = &part.static_text {
                let next = match self.states[state].static_.iter().find(|(t, _)| t == text) {
                    Some((_, s)) => *s,
                    None => {
                        self.states.push(State::default());
                        let s = self.states.len() - 1;
                        self.states[state].static_.push((text.clone(), s));
                        s
                    }
                };
                state = next;
            } else {
                let next = match self.states[state].dynamic.iter().find(|(p, _)| *p == part) {
                    Some((_, s)) => *s,
                    None => {
                        self.states.push(State::default());
                        let s = self.states.len() - 1;
                        self.states[state].dynamic.push((part, s));
                        s
                    }
                };
                state = next;
            }
        }
        let methods = def.methods.map(|ms| {
            let mut v: Vec<&'static str> = ms.to_vec();
            if v.contains(&"GET") && !v.contains(&"HEAD") {
                v.push("HEAD");
            }
            v
        });
        self.rules.push(BoundRule {
            endpoint: def.endpoint,
            methods,
        });
        let idx = self.rules.len() - 1;
        self.states[state].rules.push(idx);
    }

    /// `update()`: dynamic transitions are sorted by weight (stable sort).
    fn update(&mut self) {
        for s in &mut self.states {
            s.dynamic.sort_by(|a, b| a.0.weight.cmp(&b.0.weight));
        }
    }
}

static MATCHER: LazyLock<Matcher> = LazyLock::new(Matcher::new);

/// One attempt to match a dynamic part: the variable values (in order) and whether the suffix `/` was captured.
struct PartMatch {
    values: Vec<String>,
    slash_suffix: bool,
}

/// `re.compile(test_part.content).match(target)` for the pieces of a dynamic part.
fn match_part(part: &Part, target: &str) -> Option<PartMatch> {
    let mut values = Vec::new();
    let suffix = match_pieces(&part.pieces, target, 0, part.suffixed, &mut values)?;
    Some(PartMatch {
        values,
        slash_suffix: suffix,
    })
}

/// Backtracking like the `re` engine: `[^/]+` greedy, `[^/].*?` lazy (`.` without `\n`), then (if `suffixed`)
/// `(?<!/)(/?)`, then `\Z`. Returns whether the suffix group contains `/`.
fn match_pieces(
    pieces: &[Piece],
    s: &str,
    pos: usize,
    suffixed: bool,
    values: &mut Vec<String>,
) -> Option<bool> {
    let Some((first, rest)) = pieces.split_first() else {
        if suffixed {
            // `(?<!/)`: the character before this position is not `/`.
            if s[..pos].ends_with('/') {
                return None;
            }
            // Greedy `(/?)`, then `\Z`.
            if &s[pos..] == "/" {
                return Some(true);
            }
        }
        return (pos == s.len()).then_some(false);
    };
    match first {
        Piece::Lit(l) => {
            if s[pos..].starts_with(l.as_str()) {
                match_pieces(rest, s, pos + l.len(), suffixed, values)
            } else {
                None
            }
        }
        Piece::Var(_, Conv::Default) => {
            let run = s[pos..].find('/').unwrap_or(s.len() - pos);
            // Greedy: longest first, stopping at UTF-8 character boundaries.
            let mut ends: Vec<usize> = s[pos..pos + run]
                .char_indices()
                .map(|(i, c)| pos + i + c.len_utf8())
                .collect();
            ends.reverse();
            for end in ends {
                values.push(s[pos..end].to_owned());
                if let Some(r) = match_pieces(rest, s, end, suffixed, values) {
                    return Some(r);
                }
                values.pop();
            }
            None
        }
        Piece::Var(_, Conv::Path) => {
            let mut chars = s[pos..].char_indices();
            let (_, c0) = chars.next()?;
            if c0 == '/' {
                return None;
            }
            // Lazy `.*?`: shortest first, does not pass `\n`.
            let mut end = pos + c0.len_utf8();
            loop {
                values.push(s[pos..end].to_owned());
                if let Some(r) = match_pieces(rest, s, end, suffixed, values) {
                    return Some(r);
                }
                values.pop();
                let c = s[end..].chars().next()?;
                if c == '\n' {
                    return None;
                }
                end += c.len_utf8();
            }
        }
    }
}

/// The variable names of a dynamic part, in order.
fn var_names(part: &Part) -> impl Iterator<Item = &'static str> + '_ {
    part.pieces.iter().filter_map(|p| match p {
        Piece::Var(n, _) => Some(*n),
        Piece::Lit(_) => None,
    })
}

/// The state of one match (`have_match_for`).
struct Run<'m> {
    m: &'m Matcher,
    method: &'m str,
    have_match_for: Vec<&'static str>,
}

type Found = (usize, Vec<(&'static str, String)>);

impl Run<'_> {
    fn record(&mut self, rule: &BoundRule) {
        if let Some(ms) = &rule.methods {
            for x in ms {
                if !self.have_match_for.contains(x) {
                    self.have_match_for.push(x);
                }
            }
        }
    }

    /// `_match(state, parts, values)`.
    fn go(
        &mut self,
        state: usize,
        parts: &[&str],
        values: Vec<(&'static str, String)>,
    ) -> Option<Found> {
        let st = &self.m.states[state];
        if parts.is_empty() {
            for &r in &st.rules {
                let rule = &self.m.rules[r];
                if !rule.allows(self.method) {
                    self.record(rule);
                } else {
                    return Some((r, values));
                }
            }
            // A rule with a trailing slash (strict_slashes False): matches without recording `have_match_for`.
            if let Some((_, s)) = st.static_.iter().find(|(t, _)| t.is_empty()) {
                for &r in &self.m.states[*s].rules {
                    if self.m.rules[r].allows(self.method) {
                        return Some((r, values));
                    }
                }
            }
            return None;
        }
        let part = parts[0];
        if let Some((_, s)) = st.static_.iter().find(|(t, _)| t == part)
            && let Some(rv) = self.go(*s, &parts[1..], values.clone())
        {
            return Some(rv);
        }
        for (test_part, new_state) in &st.dynamic {
            let (target, mut remaining): (String, &[&str]) = if test_part.final_ {
                (parts.join("/"), &[])
            } else {
                (part.to_owned(), &parts[1..])
            };
            let Some(pm) = match_part(test_part, &target) else {
                continue;
            };
            const SLASH: [&str; 1] = [""];
            if test_part.suffixed && pm.slash_suffix {
                remaining = &SLASH;
            }
            let mut next = values.clone();
            next.extend(var_names(test_part).zip(pm.values));
            if let Some(rv) = self.go(*new_state, remaining, next) {
                return Some(rv);
            }
        }
        if parts == [""] {
            // Trailing slash: a rule without strict_slashes in this state.
            for &r in &st.rules {
                let rule = &self.m.rules[r];
                if !rule.allows(self.method) {
                    self.record(rule);
                } else {
                    return Some((r, values));
                }
            }
        }
        None
    }
}

/// `API_URL_MAP.bind_to_environ(environ).match()` for `path` (already percent-decoded) and `method`.
pub fn match_api(path: &str, method: &str) -> Matched {
    let m = &*MATCHER;
    // `MapAdapter.match`: `path_part = "/" + path_info.lstrip("/")`, then `[domain, *path.split("/")]`.
    let path_part = format!("/{}", path.trim_start_matches('/'));
    let mut parts: Vec<&str> = vec![""];
    parts.extend(path_part.split('/'));
    let mut run = Run {
        m,
        method,
        have_match_for: Vec::new(),
    };
    match run.go(0, &parts, Vec::new()) {
        Some((r, args)) => Matched::Hit {
            endpoint: m.rules[r].endpoint,
            args,
        },
        None if !run.have_match_for.is_empty() => Matched::MethodNotAllowed(run.have_match_for),
        None => Matched::NotFound,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(path: &str, method: &str) -> (Endpoint, Vec<(&'static str, String)>) {
        match match_api(path, method) {
            Matched::Hit { endpoint, args } => (endpoint, args),
            other => panic!("{path} {method}: {other:?}"),
        }
    }

    fn arg<'a>(args: &'a [(&'static str, String)], k: &str) -> Option<&'a str> {
        args.iter().find(|(n, _)| *n == k).map(|(_, v)| v.as_str())
    }

    fn allow(path: &str, method: &str) -> Vec<&'static str> {
        match match_api(path, method) {
            Matched::MethodNotAllowed(mut a) => {
                a.sort_unstable();
                a
            }
            other => panic!("{path} {method}: {other:?}"),
        }
    }

    #[test]
    fn part_weights() {
        let parts = parse_rule("/document/<doctype>/<path:name>/method/<method>/");
        let fin = &parts[3];
        assert!(fin.final_ && fin.suffixed);
        assert_eq!(fin.weight, Weighting(-1, vec![(0, -6)], -2, vec![200, 100]));
        assert_eq!(parts[4].static_text.as_deref(), Some(""));
        let copy = parse_rule("/document/<doctype>/<path:name>/copy");
        assert_eq!(copy[3].weight, Weighting(-1, vec![(0, -4)], -1, vec![200]));
        assert!(!copy[3].suffixed);
    }

    #[test]
    fn routes_v1() {
        let (e, a) = hit("/api/resource/KT Simple", "GET");
        assert_eq!(e, Endpoint::V1List);
        assert_eq!(arg(&a, "doctype"), Some("KT Simple"));
        assert_eq!(hit("/api/resource/KT Simple", "QUERY").0, Endpoint::V1List);
        assert_eq!(hit("/api/resource/KT Simple", "HEAD").0, Endpoint::V1List);
        assert_eq!(hit("/api/resource/KT Simple", "POST").0, Endpoint::V1Create);
        assert_eq!(hit("/api/v1/resource/X", "GET").0, Endpoint::V1List);
        let (e, a) = hit("/api/resource/KT Simple/a/b", "GET");
        assert_eq!(e, Endpoint::V1Read);
        assert_eq!(arg(&a, "name"), Some("a/b"));
        assert_eq!(hit("/api/resource/X/n", "PUT").0, Endpoint::V1Update);
        assert_eq!(hit("/api/resource/X/n", "DELETE").0, Endpoint::V1Delete);
        assert_eq!(hit("/api/resource/X/n", "POST").0, Endpoint::V1DocMethod);
        assert_eq!(hit("/api/resource/X/n", "QUERY").0, Endpoint::V1DocMethod);
        let (e, a) = hit("/api/method/frappe.client.get_list/x", "PATCH");
        assert_eq!(e, Endpoint::V1Rpc);
        assert_eq!(arg(&a, "method"), Some("frappe.client.get_list/x"));
    }

    #[test]
    fn wrong_method() {
        // A rule without a trailing slash: 405 with Allow.
        assert_eq!(
            allow("/api/resource/Nope Doc", "PUT"),
            ["GET", "HEAD", "POST", "QUERY"]
        );
        assert_eq!(
            allow("/api/v2/document/X", "DELETE"),
            ["GET", "HEAD", "POST", "QUERY"]
        );
        assert_eq!(allow("/api/v2/doctype/X/meta", "POST"), ["GET", "HEAD"]);
        assert_eq!(
            allow("/api/v2/doctype/X/count", "PATCH"),
            ["GET", "HEAD", "QUERY"]
        );
        assert_eq!(allow("/api/v2/document/X/n/copy", "QUERY"), ["GET", "HEAD"]);
        assert_eq!(
            allow("/api/v2/mcp", "PUT"),
            ["DELETE", "GET", "HEAD", "POST"]
        );
        // A rule with a trailing slash: NotFound.
        assert_eq!(match_api("/api/resource/X/n", "PATCH"), Matched::NotFound);
        assert_eq!(match_api("/api/v2/document/X/n", "POST"), Matched::NotFound);
        assert_eq!(
            match_api("/api/v2/document/X/n", "QUERY"),
            Matched::NotFound
        );
    }

    #[test]
    fn routes_v2_static_first() {
        assert_eq!(
            hit("/api/v2/method/run_doc_method", "GET").0,
            Endpoint::V2RunDocMethod
        );
        let (e, a) = hit("/api/v2/method/run_doc_method", "PUT");
        assert_eq!(e, Endpoint::V2Rpc);
        assert_eq!(arg(&a, "method"), Some("run_doc_method"));
        assert_eq!(hit("/api/v2/method/ping", "PATCH").0, Endpoint::V2Ping);
        assert_eq!(hit("/api/v2/method/login", "DELETE").0, Endpoint::V2Login);
        assert_eq!(hit("/api/v2/method/logout", "POST").0, Endpoint::V2Logout);
        let (e, a) = hit("/api/v2/method/logout", "GET");
        assert_eq!(e, Endpoint::V2Rpc);
        assert_eq!(arg(&a, "method"), Some("logout"));
        assert_eq!(hit("/api/v2/method/upload_file", "GET").0, Endpoint::V2Rpc);
        let (e, a) = hit("/api/v2/method/KT Simple/get_title", "GET");
        assert_eq!(e, Endpoint::V2DoctypeRpc);
        assert_eq!(arg(&a, "doctype"), Some("KT Simple"));
        assert_eq!(arg(&a, "method"), Some("get_title"));
        assert_eq!(match_api("/api/v2/method/a/b/c", "GET"), Matched::NotFound);
    }

    #[test]
    fn final_path_and_copy() {
        let (e, a) = hit("/api/v2/document/KT Simple/a/copy/copy", "GET");
        assert_eq!(e, Endpoint::V2Copy);
        assert_eq!(arg(&a, "name"), Some("a/copy"));
        let (e, a) = hit("/api/v2/document/KT Simple/copy/x", "GET");
        assert_eq!(e, Endpoint::V2Read);
        assert_eq!(arg(&a, "name"), Some("copy/x"));
        let (e, a) = hit("/api/v2/document/KT Simple/seed/method/get_title", "GET");
        assert_eq!(e, Endpoint::V2DocMethod);
        assert_eq!(arg(&a, "name"), Some("seed"));
        assert_eq!(arg(&a, "method"), Some("get_title"));
        let (e, a) = hit("/api/v2/document/X/n/copy", "PUT");
        assert_eq!(e, Endpoint::V2Update);
        assert_eq!(arg(&a, "name"), Some("n/copy"));
        let (e, a) = hit("/api/v2/document/X/n/copy", "DELETE");
        assert_eq!(e, Endpoint::V2Delete);
        assert_eq!(arg(&a, "name"), Some("n/copy"));
        // `.` without `\n` in `[^/].*?`.
        assert_eq!(match_api("/api/resource/X/a\nb", "GET"), Matched::NotFound);
        let (_, a) = hit("/api/resource/X/\nab", "GET");
        assert_eq!(arg(&a, "name"), Some("\nab"));
    }

    #[test]
    fn unknown_route() {
        for p in [
            "/api/resource",
            "/api/v2",
            "/api/v2/nope",
            "/api/v2/document",
            "/api/nope",
            "/api/resource//x",
            "/api/method/",
            "/api/v1",
        ] {
            assert_eq!(match_api(p, "GET"), Matched::NotFound, "{p}");
        }
        // `lstrip("/")` in MapAdapter.
        assert_eq!(hit("//api/resource/X", "GET").0, Endpoint::V1List);
    }
}
