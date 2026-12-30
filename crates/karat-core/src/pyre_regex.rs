//! Python's `re.match`/`re.sub` through `fancy-regex` for patterns that pass [`super::compile`] and
//! [`super::Pattern::translate`] (M5 S23; moved from `karat-desk` `www/redirect.rs` in G4-fix-j, K-M5-68 (1)): one
//! build function ([`PyRegex::new`]) with the same limits is used when Website Settings is saved
//! (`website/doctype/website_settings/website_settings.py:validate_redirects`, through [`super::check_redirect`]) and
//! at request time (`website/path_resolver.py:resolve_redirect`), so a pattern that passes the save can always be
//! evaluated.
//!
//! Build limits: `delegate_size_limit` and `delegate_dfa_size_limit`, [`DELEGATE_SIZE_LIMIT`] and
//! [`DELEGATE_DFA_SIZE_LIMIT`] (the defaults of the `regex` crate, written out). A counted repeat whose NFA exceeds
//! that limit (e.g. `[\w.-]{1,255}` and `slug/[\w-]{1,500}`: the Unicode class `\w` with ±700 ranges is copied per
//! iteration, needing 16-32 MiB of NFA and ±45 MB of RSS per regex) is rebuilt with the counted repeats in the
//! backtracking engine of `fancy-regex` (its class is delegated once; < 1 MB, < 1 ms to build), with the same semantics
//! (backtracking priority = `sre`). The result of compiling, failures included, is cached per pattern text
//! ([`compiled`], G4D-2).

use super::{PyReError, TItem, Translate};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// `delegate_size_limit` (size of the `regex-automata` NFA per delegate): default of the `regex` crate 10 MiB, explicit
/// so that save and request use the same number.
pub const DELEGATE_SIZE_LIMIT: usize = 10 << 20;
/// `delegate_dfa_size_limit` (lazy DFA cache per delegate): default of the `regex` crate 2 MiB.
pub const DELEGATE_DFA_SIZE_LIMIT: usize = 2 << 20;
/// `_MAXCACHE` of `re` (`re/__init__.py`): the cache is emptied when it is full.
const MAX_CACHE: usize = 512;

/// A Python `re` pattern compiled to `fancy-regex`.
#[derive(Debug)]
pub struct PyRegex {
    re: fancy_regex::Regex,
    /// `(?:pattern)(?!\G)` (searched anchored; `\G...(?!\G)` wrongly fails in `fancy-regex` 0.21 through the `at_start`
    /// shortcut): the non-empty match with the highest priority that starts exactly at the search position
    /// (`must_advance` in `sre` after an empty match).
    nonempty: fancy_regex::Regex,
    pattern: super::Pattern,
}

fn runtime(e: fancy_regex::Error) -> PyReError {
    PyReError::Limit(format!("fancy-regex execution limit: {e}"))
}

fn build(src: &str) -> Result<fancy_regex::Regex, PyReError> {
    fancy_regex::RegexBuilder::new(src)
        .delegate_size_limit(DELEGATE_SIZE_LIMIT)
        .delegate_dfa_size_limit(DELEGATE_DFA_SIZE_LIMIT)
        .optimize(false)
        .build()
        .map_err(|e| {
            PyReError::Unsupported(format!("fancy-regex rejected the translated regex: {e}"))
        })
}

fn build_pair(translated: &str) -> Result<(fancy_regex::Regex, fancy_regex::Regex), PyReError> {
    Ok((
        build(translated)?,
        build(&format!("(?:{translated})(?!\\G)"))?,
    ))
}

impl PyRegex {
    /// `re.compile(pattern)`, then the translation and the `fancy-regex` build; a translation that `fancy-regex` still
    /// rejects after the counted repeats have moved to its backtracking engine is outside the subset (D-4 S-WWW-13).
    pub fn new(pattern: &str) -> Result<Self, PyReError> {
        let pattern = super::compile(pattern)?;
        let translated = pattern.translate_with(Translate::default())?;
        let (re, nonempty) = match build_pair(&translated) {
            Ok(pair) => pair,
            Err(first) => {
                let vm = pattern.translate_with(Translate { counted_vm: true })?;
                if vm == translated {
                    return Err(first);
                }
                build_pair(&vm)?
            }
        };
        Ok(Self {
            re,
            nonempty,
            pattern,
        })
    }

    /// `re.match(pattern, text) is not None`: only tried at position 0, like `sre` (`pattern_match`); an unanchored
    /// search would try other positions and could use up the backtracking limit at positions that Python never
    /// tries (`(a*)*foo$` on `s/aaaa...`). `find_input`, not `is_match_input`: the latter
    /// ignores `anchored` for a pattern that is delegated entirely (`RegexImpl::Wrap`, `fancy-regex` 0.21).
    pub fn is_match(&self, text: &str) -> Result<bool, PyReError> {
        let input = fancy_regex::RegexInput::new(text).anchored(true);
        Ok(self.re.find_input(input).map_err(runtime)?.is_some())
    }

    /// `re.match(pattern, text)`: `Match.span(g)` of every group (UTF-8 byte offsets; `None` for a group that does not
    /// take part), or `None` if it does not match.
    pub fn match_spans(&self, text: &str) -> Result<Option<Spans>, PyReError> {
        let input = fancy_regex::RegexInput::new(text).anchored(true);
        let Some(caps) = self.re.captures_input(input).map_err(runtime)? else {
            return Ok(None);
        };
        Ok(Some(
            (0..=self.pattern.groups)
                .map(|g| caps.get(g).map(|m| (m.start(), m.end())))
                .collect(),
        ))
    }

    /// `re.sub(pattern, repl, text)` (`_sre` `pattern_subx`).
    pub fn sub(&self, repl: &str, text: &str) -> Result<String, PyReError> {
        let template = if repl.contains('\\') {
            self.pattern.parse_template(repl)?
        } else {
            vec![TItem::Lit(repl.to_owned())]
        };
        let (mut out, mut last, mut pos, mut must_advance) = (String::new(), 0, 0, false);
        while pos <= text.len() {
            let Some(mut caps) = self.re.captures_from_pos(text, pos).map_err(runtime)? else {
                break;
            };
            if must_advance
                && caps
                    .get(0)
                    .is_some_and(|m| m.start() == pos && m.end() == pos)
            {
                // `sre` first looks for a non-empty match at `pos`, and only then moves one character forward.
                let input = fancy_regex::RegexInput::new(text)
                    .from_pos(pos)
                    .anchored(true);
                match self.nonempty.captures_input(input).map_err(runtime)? {
                    Some(c) => caps = c,
                    None => {
                        let Some(c) = text[pos..].chars().next() else {
                            break;
                        };
                        (pos, must_advance) = (pos + c.len_utf8(), false);
                        continue;
                    }
                }
            }
            let Some(m) = caps.get(0) else { break };
            out.push_str(&text[last..m.start()]);
            for item in &template {
                match item {
                    TItem::Lit(s) => out.push_str(s),
                    TItem::Group(g) => out.push_str(caps.get(*g).map_or("", |g| g.as_str())),
                }
            }
            (last, pos, must_advance) = (m.end(), m.end(), m.start() == m.end());
        }
        out.push_str(&text[last..]);
        Ok(out)
    }
}

type Compiled = Result<Arc<PyRegex>, PyReError>;

/// `Match.span(g)` per group, index 0 = the whole match; `None` for a group that does not take part.
pub type Spans = Vec<Option<(usize, usize)>>;

/// `re._compile` uses a cache; here a process cache per pattern text, failures included (G4D-2: a Guest request
/// does not repeat the parse, translation, and build for the same rule), emptied at 512 entries like
/// `_MAXCACHE`. The pattern text fully determines the result, so a version of Website Settings with the same pattern
/// uses the same entry and a new pattern gets a new entry (no invalidation).
pub fn compiled(pattern: &str) -> Compiled {
    static CACHE: OnceLock<Mutex<HashMap<String, Compiled>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Mutex::default);
    if let Some(hit) = cache.lock().ok().and_then(|c| c.get(pattern).cloned()) {
        return hit;
    }
    let result = PyRegex::new(pattern).map(Arc::new);
    if let Ok(mut c) = cache.lock() {
        if c.len() >= MAX_CACHE {
            c.clear();
        }
        c.insert(pattern.to_owned(), result.clone());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Python's `$` = end of text or before the last `\n`; `re.sub` replaces the empty match at the end too.
    #[test]
    fn sre_semantics() {
        let re = PyRegex::new("(.*)$").unwrap();
        assert_eq!(re.sub(r"/x/\1", "abc").unwrap(), "/x/abc/x/");
        assert_eq!(
            PyRegex::new("x*").unwrap().sub("-", "abxd").unwrap(),
            "-a-b--d-"
        );
        assert!(PyRegex::new("app$").unwrap().is_match("app\n").unwrap());
        assert!(!PyRegex::new("app$").unwrap().is_match("app\n\n").unwrap());
        assert!(!PyRegex::new("b").unwrap().is_match("ab").unwrap());
        // `re.match` only tries position 0: no exponential backtracking at other positions.
        let long = format!("s/{}", "a".repeat(255));
        assert!(!PyRegex::new("(a*)*foo$").unwrap().is_match(&long).unwrap());
    }

    /// `optimize` of `fancy-regex` 0.21 rewrites nested repeats without regard for lazy quantifiers and `sre` priority
    /// (`(x+?)*` becomes `(x+?)?`; `(?:x+(?:,x+)?)*` becomes `x+(?:,x+)*`; `x+(a?)??x*` loses the laziness in the
    /// middle), so the build switches it off. Expected values from Python 3.14.8 (`re.match(...).span(g)`).
    #[test]
    fn without_fancy_regex_optimization() {
        let spans = |p: &str, x: &str| PyRegex::new(p).unwrap().match_spans(x).unwrap();
        assert_eq!(
            spans("(x+?)*", "xx"),
            Some(vec![Some((0, 2)), Some((1, 2))])
        );
        assert_eq!(spans("(?:x+(?:,x+)?)*", "x,x,x"), Some(vec![Some((0, 3))]));
        assert_eq!(spans("x+(a?)??x*", "xbx"), Some(vec![Some((0, 1)), None]));
        assert!(
            !PyRegex::new("(?:x+(?:,x+)?)*$")
                .unwrap()
                .is_match("x,x,x")
                .unwrap()
        );
    }

    /// Failures are cached too: the second call returns the same error without another build.
    #[test]
    fn cache_stores_failures() {
        let a = compiled("(?i)(a)\\1$");
        let b = compiled("(?i)(a)\\1$");
        assert!(matches!(a, Err(PyReError::Unsupported(_))), "{a:?}");
        assert_eq!(a.err(), b.err());
        let ok1 = compiled("app/(.*)$").unwrap();
        let ok2 = compiled("app/(.*)$").unwrap();
        assert!(Arc::ptr_eq(&ok1, &ok2));
    }
}
