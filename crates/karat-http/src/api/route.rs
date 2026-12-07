//! Peta URL `/api` (`frappe/api/__init__.py:API_URL_MAP`) dan port pencocok werkzeug 3.1.9 (versi di container
//! oracle): `werkzeug/routing/rules.py:Rule._parse_rule` dan `werkzeug/routing/matcher.py:StateMachineMatcher`.
//!
//! `Map([Submount("/api", v1), Submount("/api/v1", v1), Submount("/api/v2", v2)], strict_slashes=False,
//! merge_slashes=False)`. Semantik yang terlihat dari luar (docs/m2/api.md 2.2):
//!
//! - Path dipecah per `/`; transisi statis dicoba dulu, lalu dinamis menurut bobot (`Weighting`). `<path:x>`
//!   (`PathConverter`, `[^/].*?`) menelan sisa path.
//! - Rule berakhiran `/` dicocokkan lewat bagian statis `""` sesudah bagian `suffixed`; cabang itu **tidak**
//!   mencatat `have_match_for`, jadi metode yang salah menjadi `NotFound` (404), bukan 405.
//! - Rule tanpa slash akhir yang path-nya cocok tetapi metodenya tidak mengisi `have_match_for` -> 405 dengan
//!   `Allow`. Urutan `Allow` upstream berasal dari `set` Python (`PYTHONHASHSEED` acak); Karat memakai urutan
//!   rule (DEV-18).
//! - Rule yang `methods`-nya memuat `GET` otomatis mendapat `HEAD` (`Rule.__init__`).
//!
//! Pencocok regex converter diganti pencocok berpotongan tanpa regex (`[^/]+` rakus, `[^/].*?` malas tanpa `\n`,
//! literal, `(?<!/)(/?)\Z` untuk bagian `suffixed`), dengan backtracking yang sama dengan mesin `re`.

use crate::bridge::Endpoint;
use std::sync::LazyLock;

/// Satu rule `url_rules` (tanpa prefix submount).
struct RuleDef {
    rule: &'static str,
    /// `None` = semua metode.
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

/// Hasil pencocokan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Matched {
    /// Rule cocok: endpoint dan argumen path (`to_python` converter default/path = teks apa adanya).
    Hit {
        endpoint: Endpoint,
        args: Vec<(&'static str, String)>,
    },
    /// `MethodNotAllowed(valid_methods=list(have_match_for))`. Urutan = urutan rule yang dicoba (DEV-18).
    MethodNotAllowed(Vec<&'static str>),
    /// `NotFound` (`api.handle` mengubahnya menjadi `DoesNotExistError` tanpa pesan).
    NotFound,
}

/// Converter werkzeug yang dipakai rule Frappe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Conv {
    /// `UnicodeConverter`: `[^/]+`, bobot 100, `part_isolating`.
    Default,
    /// `PathConverter`: `[^/].*?`, bobot 200, tidak `part_isolating` (bagian final).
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

/// Potongan isi satu bagian dinamis.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Piece {
    Lit(String),
    Var(&'static str, Conv),
}

/// `Weighting(number_static_weights, static_weights, number_argument_weights, argument_weights)`, dibandingkan
/// leksikografis seperti tuple Python.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Weighting(i64, Vec<(i64, i64)>, i64, Vec<i64>);

/// `RulePart`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Part {
    /// Bagian statis: teks persis.
    static_text: Option<String>,
    /// Bagian dinamis: potongan.
    pieces: Vec<Piece>,
    final_: bool,
    suffixed: bool,
    weight: Weighting,
}

/// Keadaan pengurai satu bagian (`Rule._parse_rule`: `content`, `static`, bobot, `final`).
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

    /// `yield RulePart(...)` lalu reset.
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
                // Isi statis sejauh ini menjadi bagian pola.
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
    // Bagian terakhir: converter non-isolating yang diakhiri `/` -> `(?<!/)(/?)` plus bagian statis `""`.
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

/// Rule terikat ke map.
struct BoundRule {
    endpoint: Endpoint,
    /// Metode (huruf besar) dengan `HEAD` otomatis; `None` = semua.
    methods: Option<Vec<&'static str>>,
}

impl BoundRule {
    fn allows(&self, method: &str) -> bool {
        self.methods
            .as_ref()
            .is_none_or(|m| m.contains(&method))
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

    /// `Submount(prefix, rules)`: rule `prefix + def.rule`. Prefix dan rule diurai terpisah (prefix seluruhnya
    /// statis tanpa slash akhir, rule selalu diawali `/`, jadi bagian kosong pertama rule dibuang); bobot dihitung
    /// per bagian, sehingga hasilnya sama dengan mengurai teks gabungannya.
    fn add(&mut self, prefix: &'static str, def: &RuleDef) {
        // Bagian domain (subdomain kosong) lalu bagian path.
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

    /// `update()`: transisi dinamis diurutkan menurut bobot (sort stabil).
    fn update(&mut self) {
        for s in &mut self.states {
            s.dynamic.sort_by(|a, b| a.0.weight.cmp(&b.0.weight));
        }
    }
}

static MATCHER: LazyLock<Matcher> = LazyLock::new(Matcher::new);

/// Satu percobaan pencocokan bagian dinamis: nilai variabel (urut) dan apakah sufiks `/` tertangkap.
struct PartMatch {
    values: Vec<String>,
    slash_suffix: bool,
}

/// `re.compile(test_part.content).match(target)` untuk potongan bagian dinamis.
fn match_part(part: &Part, target: &str) -> Option<PartMatch> {
    let mut values = Vec::new();
    let suffix = match_pieces(&part.pieces, target, 0, part.suffixed, &mut values)?;
    Some(PartMatch {
        values,
        slash_suffix: suffix,
    })
}

/// Backtracking seperti mesin `re`: `[^/]+` rakus, `[^/].*?` malas (`.` tanpa `\n`), lalu (bila `suffixed`)
/// `(?<!/)(/?)`, lalu `\Z`. Mengembalikan apakah grup sufiks berisi `/`.
fn match_pieces(
    pieces: &[Piece],
    s: &str,
    pos: usize,
    suffixed: bool,
    values: &mut Vec<String>,
) -> Option<bool> {
    let Some((first, rest)) = pieces.split_first() else {
        if suffixed {
            // `(?<!/)`: karakter sebelum posisi ini bukan `/`.
            if s[..pos].ends_with('/') {
                return None;
            }
            // `(/?)` rakus lalu `\Z`.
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
            // Rakus: terpanjang dulu, berhenti di batas karakter UTF-8.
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
            // `.*?` malas: terpendek dulu, tidak melewati `\n`.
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

/// Nama variabel bagian dinamis, urut.
fn var_names(part: &Part) -> impl Iterator<Item = &'static str> + '_ {
    part.pieces.iter().filter_map(|p| match p {
        Piece::Var(n, _) => Some(*n),
        Piece::Lit(_) => None,
    })
}

/// Keadaan satu pencocokan (`have_match_for`).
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
            // Rule dengan slash akhir (strict_slashes False): cocok tanpa mencatat `have_match_for`.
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
            // Slash akhir: rule tanpa strict_slashes di state ini.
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

/// `API_URL_MAP.bind_to_environ(environ).match()` untuk `path` (sudah ter-percent-decode) dan `method`.
pub fn match_api(path: &str, method: &str) -> Matched {
    let m = &*MATCHER;
    // `MapAdapter.match`: `path_part = "/" + path_info.lstrip("/")`, lalu `[domain, *path.split("/")]`.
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
    fn bobot_bagian() {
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
    fn rute_v1() {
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
    fn metode_salah() {
        // Rule tanpa slash akhir: 405 dengan Allow.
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
        // Rule ber-slash akhir: NotFound.
        assert_eq!(match_api("/api/resource/X/n", "PATCH"), Matched::NotFound);
        assert_eq!(match_api("/api/v2/document/X/n", "POST"), Matched::NotFound);
        assert_eq!(
            match_api("/api/v2/document/X/n", "QUERY"),
            Matched::NotFound
        );
    }

    #[test]
    fn rute_v2_statis_dulu() {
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
    fn path_final_dan_copy() {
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
        // `.` tanpa `\n` di `[^/].*?`.
        assert_eq!(match_api("/api/resource/X/a\nb", "GET"), Matched::NotFound);
        let (_, a) = hit("/api/resource/X/\nab", "GET");
        assert_eq!(arg(&a, "name"), Some("\nab"));
    }

    #[test]
    fn tidak_dikenal() {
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
        // `lstrip("/")` di MapAdapter.
        assert_eq!(hit("//api/resource/X", "GET").0, Endpoint::V1List);
    }
}
