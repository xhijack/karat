//! Port of a subset of sqlparse 0.6.0 (BSD-3-Clause, see `THIRD_PARTY_NOTICES.md`):
//! `sqlparse.format(sql, strip_comments=True, keyword_case="lower")` together with
//! `frappe/utils/data.py:_sanitize_column` (db_type `mariadb`), which uses it for the field names of Document Naming
//! Rule conditions (`utils/data.py:get_filter`; M5 S23, U3; replaces the `sqlparse.format` part of D-4 from stub row
//! S-META-09, which has been removed).
//!
//! The flow is the same as `engine/filter_stack.py:FilterStack.run`: `lexer.tokenize` (table `keywords.SQL_REGEX`,
//! keyword dictionaries `Lexer.default_initialization`, `$tag$`/`/* */` spans `keywords.find_delimited_spans`) ->
//! `filters/tokens.py:KeywordCaseFilter("lower")` -> `engine/statement_splitter.py:StatementSplitter` -> per statement
//! `engine/grouping.py:group` (all steps, including the limits `MAX_GROUPING_DEPTH`/`MAX_GROUPING_TOKENS`) ->
//! `filters/others.py:StripCommentsFilter` -> `SerializerUnicode` (`utils.split_unquoted_newlines`, `rstrip` per line).
//! Grouping only affects the output through the removal of comments, but it is ported in full so that the position of
//! comments in the tree (and the replacement spaces that are inserted) is the same as upstream.
//!
//! Python regexes (`re.IGNORECASE | re.UNICODE`) are written by hand per pattern, with `sre` semantics: `\w` =
//! `str.isalnum()` or `_` ([`py_word_char`]), `\s` = `str.isspace()`, `\d` = `str.isdecimal()`, case-insensitive ASCII
//! letters including `İ`/`ı` (i), `ſ` (s), and the Kelvin sign (k), class `[A-ZÀ-Ü]` with 114 characters (checked in
//! the oracle image). Python token objects are modelled with an arena ([`Tree`]) so that token identity (the snapshot
//! of the token list in `_group`, group values cached at creation) is the same as upstream. Golden corpus:
//! `tests/data/sqlparse_corpus.jsonl` (`oracle/scripts/gen_sqlparse_corpus.py`).

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::error::{ExcType, FrappeError};
use crate::pystr::{is_py_space, py_isdecimal, py_word_char};

/// `sqlparse.exceptions.SQLParseError` (grouping limit). Not reachable for condition fields (`Select` <= 140
/// characters): the group depth is at most half the text length.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqlParseError(pub String);

impl std::fmt::Display for SqlParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// `MAX_GROUPING_DEPTH` (`engine/grouping.py`).
const MAX_GROUPING_DEPTH: usize = 100;
/// `MAX_GROUPING_TOKENS` (`engine/grouping.py`).
const MAX_GROUPING_TOKENS: usize = 10_000;

/// `sqlparse.format(sql, strip_comments=True, keyword_case="lower")`.
pub fn format(sql: &str) -> Result<String, SqlParseError> {
    let mut out = String::new();
    for stmt in split_statements(lower_keywords(tokenize(sql))) {
        let mut tree = Tree::statement(stmt);
        tree.group()?;
        tree.strip_comments(ROOT);
        out.push_str(&serialize(&tree.text(ROOT)));
    }
    Ok(out)
}

/// `frappe/utils/data.py:_sanitize_column(column_name, "mariadb")`: `sqlparse.format`, drop MariaDB comments
/// `#...` (`MARIADB_SPECIFIC_COMMENT`), then `frappe.throw("Invalid field name {0}", DataError)` for a name that
/// matches `^.*[,'();\n`].*`, except a name that contains `ifnull` without a forbidden word. `SQLParseError` (not
/// reachable for condition fields) becomes an internal error.
pub fn sanitize_column(column_name: &str) -> Result<String, FrappeError> {
    let formatted =
        format(column_name).map_err(|e| FrappeError::internal(format!("SQLParseError: {e}")))?;
    let column = strip_mariadb_comment(&formatted);
    let invalid = || FrappeError::throw(ExcType::DataError, format!("Invalid field name {column}"));
    let matches = column
        .split('\n')
        .next()
        .is_some_and(|first| first.contains([',', '\'', '(', ')', ';', '`']))
        || column.contains('\n');
    const BLACKLISTED: [&str; 9] = [
        "select", "create", "insert", "delete", "drop", "update", "case", "and", "or",
    ];
    if column.contains("ifnull") {
        if matches {
            // `f" {keyword} " in column_name.split()` is never true (words from split have no spaces).
            let words: Vec<&str> = column
                .split(is_py_space)
                .filter(|w| !w.is_empty())
                .collect();
            if BLACKLISTED.iter().any(|k| words.contains(k))
                || BLACKLISTED.iter().any(|k| search_word_ci(&column, k))
            {
                return Err(invalid());
            }
        }
    } else if matches {
        return Err(invalid());
    }
    Ok(column)
}

/// `MARIADB_SPECIFIC_COMMENT.sub("", s)` with `re.compile(r"#.*")`: from `#` to just before the next `\n`.
fn strip_mariadb_comment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut skipping = false;
    for c in s.chars() {
        if c == '\n' {
            skipping = false;
        } else if c == '#' {
            skipping = true;
        }
        if !skipping {
            out.push(c);
        }
    }
    out
}

/// `re.search(rf"\b{keyword}\b", s, re.IGNORECASE)` for a lower-case ASCII word.
fn search_word_ci(s: &str, keyword: &str) -> bool {
    let cs: Vec<char> = s.chars().collect();
    (0..cs.len())
        .any(|p| boundary(&cs, p) && lit_ci(&cs, p, keyword).is_some_and(|e| boundary(&cs, e)))
}

/// The `sqlparse.tokens` token types that can occur (name `Token.<path>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tt {
    Whitespace,
    Newline,
    Error,
    Keyword,
    Dml,
    Ddl,
    Dcl,
    Cte,
    Order,
    TzCast,
    Name,
    Builtin,
    Placeholder,
    Literal,
    StrSingle,
    StrSymbol,
    Hex,
    Float,
    Integer,
    Punct,
    Operator,
    Comparison,
    Wildcard,
    CommentSingle,
    CommentSingleHint,
    CommentMulti,
    CommentMultiHint,
    Assignment,
    Command,
}

impl Tt {
    /// `str(ttype)` without the prefix `Token.`.
    #[cfg(test)]
    fn path(self) -> &'static str {
        match self {
            Tt::Whitespace => "Text.Whitespace",
            Tt::Newline => "Text.Whitespace.Newline",
            Tt::Error => "Error",
            Tt::Keyword => "Keyword",
            Tt::Dml => "Keyword.DML",
            Tt::Ddl => "Keyword.DDL",
            Tt::Dcl => "Keyword.DCL",
            Tt::Cte => "Keyword.CTE",
            Tt::Order => "Keyword.Order",
            Tt::TzCast => "Keyword.TZCast",
            Tt::Name => "Name",
            Tt::Builtin => "Name.Builtin",
            Tt::Placeholder => "Name.Placeholder",
            Tt::Literal => "Literal",
            Tt::StrSingle => "Literal.String.Single",
            Tt::StrSymbol => "Literal.String.Symbol",
            Tt::Hex => "Literal.Number.Hexadecimal",
            Tt::Float => "Literal.Number.Float",
            Tt::Integer => "Literal.Number.Integer",
            Tt::Punct => "Punctuation",
            Tt::Operator => "Operator",
            Tt::Comparison => "Operator.Comparison",
            Tt::Wildcard => "Wildcard",
            Tt::CommentSingle => "Comment.Single",
            Tt::CommentSingleHint => "Comment.Single.Hint",
            Tt::CommentMulti => "Comment.Multiline",
            Tt::CommentMultiHint => "Comment.Multiline.Hint",
            Tt::Assignment => "Assignment",
            Tt::Command => "Generic.Command",
        }
    }

    /// `ttype in T.Keyword`.
    fn is_keyword(self) -> bool {
        matches!(
            self,
            Tt::Keyword | Tt::Dml | Tt::Ddl | Tt::Dcl | Tt::Cte | Tt::Order | Tt::TzCast
        )
    }

    /// `ttype in T.Whitespace` (including `Newline`).
    fn is_whitespace(self) -> bool {
        matches!(self, Tt::Whitespace | Tt::Newline)
    }

    /// `ttype in T.Comment`.
    fn is_comment(self) -> bool {
        matches!(
            self,
            Tt::CommentSingle | Tt::CommentSingleHint | Tt::CommentMulti | Tt::CommentMultiHint
        )
    }

    /// `ttype in T.Name`.
    fn is_name(self) -> bool {
        matches!(self, Tt::Name | Tt::Builtin | Tt::Placeholder)
    }

    /// `ttype in T.Number`.
    fn is_number(self) -> bool {
        matches!(self, Tt::Hex | Tt::Float | Tt::Integer)
    }

    /// `ttype in T_NUMERICAL + T_STRING + T_NAME` (tuple: exact equality, `Number.Hexadecimal` is not included).
    fn is_num_str_name(self) -> bool {
        matches!(
            self,
            Tt::Float | Tt::Integer | Tt::StrSingle | Tt::StrSymbol | Tt::Name | Tt::Placeholder
        )
    }
}

/// ASCII letter `want` (lower case), case-insensitive like `sre` (`re.IGNORECASE | re.UNICODE`): the same simple
/// lower case, plus the `_ignorecase_fixes` pairs (`i`/`ı`, `s`/`ſ`) and `İ` -> `i`, Kelvin -> `k`.
fn ci_eq(c: char, want: char) -> bool {
    if c.to_ascii_lowercase() == want {
        return true;
    }
    match want {
        'i' => matches!(c, '\u{130}' | '\u{131}'),
        's' => c == '\u{17f}',
        'k' => c == '\u{212a}',
        _ => false,
    }
}

/// Class `[A-ZÀ-Ü]` with `re.IGNORECASE` (114 characters, checked in the oracle image).
fn class_az(c: char) -> bool {
    c.is_ascii_alphabetic()
        || ('\u{c0}'..='\u{dc}').contains(&c)
        || ('\u{e0}'..='\u{fc}').contains(&c) && c != '\u{f7}'
        || matches!(
            c,
            '\u{130}' | '\u{131}' | '\u{17f}' | '\u{212a}' | '\u{212b}'
        )
}

fn word(cs: &[char], p: usize) -> bool {
    cs.get(p).copied().is_some_and(py_word_char)
}

fn space(cs: &[char], p: usize) -> bool {
    cs.get(p).copied().is_some_and(is_py_space)
}

fn digit(cs: &[char], p: usize) -> bool {
    cs.get(p).copied().is_some_and(py_isdecimal)
}

fn is(cs: &[char], p: usize, c: char) -> bool {
    cs.get(p) == Some(&c)
}

/// `\b` at position `p`.
fn boundary(cs: &[char], p: usize) -> bool {
    (p > 0 && word(cs, p - 1)) != word(cs, p)
}

/// Pattern literal (ASCII letters case-insensitive, other characters exact) at `p`; its end.
fn lit_ci(cs: &[char], p: usize, pat: &str) -> Option<usize> {
    let mut q = p;
    for w in pat.chars() {
        let c = *cs.get(q)?;
        let ok = if w.is_ascii_alphabetic() {
            ci_eq(c, w.to_ascii_lowercase())
        } else {
            c == w
        };
        if !ok {
            return None;
        }
        q += 1;
    }
    Some(q)
}

/// End of the run of `pred` from `p` (can be empty).
fn run(cs: &[char], mut p: usize, pred: impl Fn(char) -> bool) -> usize {
    while cs.get(p).copied().is_some_and(&pred) {
        p += 1;
    }
    p
}

/// `\s+`.
fn ws1(cs: &[char], p: usize) -> Option<usize> {
    let e = run(cs, p, is_py_space);
    (e > p).then_some(e)
}

/// A sequence of words separated by `\s+` (e.g. `GROUP\s+BY`), without `\b`.
fn words_ci(cs: &[char], p: usize, parts: &[&str]) -> Option<usize> {
    let mut q = p;
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            q = ws1(cs, q)?;
        }
        q = lit_ci(cs, q, part)?;
    }
    Some(q)
}

/// The first alternative that matches at `p` (regex order).
fn alt_ci(cs: &[char], p: usize, alts: &[&str]) -> Option<usize> {
    alts.iter().find_map(|a| lit_ci(cs, p, a))
}

/// The first alternative that matches at `p` and is followed by `\b`.
fn alt_ci_b(cs: &[char], p: usize, alts: &[&str]) -> Option<usize> {
    alts.iter()
        .filter_map(|a| lit_ci(cs, p, a))
        .find(|&e| boundary(cs, e))
}

/// `(--|# )(\+)?.*?(\r\n|\r|\n|$)`: single-line comment (with `+` = hint).
fn comment_single(cs: &[char], p: usize, hint: bool) -> Option<usize> {
    let mut q = lit_ci(cs, p, "--").or_else(|| lit_ci(cs, p, "# "))?;
    if hint {
        q = lit_ci(cs, q, "+")?;
    }
    let e = run(cs, q, |c| c != '\r' && c != '\n');
    Some(match cs.get(e) {
        None => e,
        Some('\r') if is(cs, e + 1, '\n') => e + 2,
        Some(_) => e + 1,
    })
}

/// `<q>(<q><q>|\\<q>|[^<q>])*<q>` with `sre` backtracking (order of alternatives; `\\<q>` only for strings, not for
/// backticks): the greedy star tries the next iteration first, and only then stops and looks for the closing `<q>`. The
/// result from one boundary does not depend on the path (a star without a counter), so the iterative DFS is memoised.
fn quoted(cs: &[char], p: usize, q: char, escape: bool) -> Option<usize> {
    if !is(cs, p, q) {
        return None;
    }
    let options = |b: usize| {
        let mut out: Vec<usize> = Vec::with_capacity(3);
        if is(cs, b, q) && is(cs, b + 1, q) {
            out.push(b + 2);
        }
        if escape && is(cs, b, '\\') && is(cs, b + 1, q) {
            out.push(b + 2);
        }
        if cs.get(b).is_some_and(|&c| c != q) {
            out.push(b + 1);
        }
        out
    };
    let mut dead = vec![false; cs.len() + 2];
    let mut stack: Vec<(usize, Vec<usize>, usize)> = vec![(p + 1, options(p + 1), 0)];
    while let Some((b, opts, k)) = stack.last_mut() {
        let b = *b;
        if *k < opts.len() {
            let next = opts[*k];
            *k += 1;
            if !dead[next] {
                stack.push((next, options(next), 0));
            }
            continue;
        }
        if is(cs, b, q) {
            return Some(b + 1);
        }
        dead[b] = true;
        stack.pop();
    }
    None
}

/// `(?![_A-ZÀ-Ü])` at `p`.
fn not_letter(cs: &[char], p: usize) -> bool {
    !cs.get(p).is_some_and(|&c| c == '_' || class_az(c))
}

/// `(?![_A-ZÀ-Ü])-?(\d+(\.\d*)|\.\d+)(?![_A-ZÀ-Ü])` (Float) or `(?![_A-ZÀ-Ü])-?\d+(?![_A-ZÀ-Ü])` (Integer):
/// the last digit quantifier backtracks until the negative lookahead passes.
fn number(cs: &[char], p: usize, float: bool) -> Option<usize> {
    if !not_letter(cs, p) {
        return None;
    }
    let s = if is(cs, p, '-') { p + 1 } else { p };
    let d1 = run(cs, s, py_isdecimal);
    let back = |lo: usize, hi: usize| (lo..=hi).rev().find(|&e| not_letter(cs, e));
    if !float {
        return if d1 > s { back(s + 1, d1) } else { None };
    }
    if d1 > s {
        if !is(cs, d1, '.') {
            return None;
        }
        let d2 = run(cs, d1 + 1, py_isdecimal);
        return back(d1 + 1, d2);
    }
    if is(cs, s, '.') {
        let d2 = run(cs, s + 1, py_isdecimal);
        if d2 > s + 1 {
            return back(s + 2, d2);
        }
    }
    None
}

/// One step of `Lexer.get_tokens` through `SQL_REGEX` at `p` (the caller has already checked `$tag$`/`/* */` spans).
fn lex_rule(cs: &[char], p: usize) -> Option<(usize, Tt)> {
    let c = cs[p];
    if let Some(e) = comment_single(cs, p, true) {
        return Some((e, Tt::CommentSingleHint));
    }
    if let Some(e) = comment_single(cs, p, false) {
        return Some((e, Tt::CommentSingle));
    }
    if c == '\r' {
        return Some((if is(cs, p + 1, '\n') { p + 2 } else { p + 1 }, Tt::Newline));
    }
    if c == '\n' {
        return Some((p + 1, Tt::Newline));
    }
    if is_py_space(c) {
        return Some((p + 1, Tt::Whitespace));
    }
    if c == ':' && is(cs, p + 1, '=') {
        return Some((p + 2, Tt::Assignment));
    }
    if c == ':' && is(cs, p + 1, ':') {
        return Some((p + 2, Tt::Punct));
    }
    if c == '*' {
        return Some((p + 1, Tt::Wildcard));
    }
    if let Some(e) = quoted(cs, p, '`', false).or_else(|| quoted(cs, p, '\u{b4}', false)) {
        return Some((e, Tt::Name));
    }
    if c == '?' {
        return Some((p + 1, Tt::Placeholder));
    }
    if c == '%' {
        // `%(\(\w+\))?s`
        if is(cs, p + 1, '(') {
            let w = run(cs, p + 2, py_word_char);
            if w > p + 2 && is(cs, w, ')') && cs.get(w + 1).is_some_and(|&c| ci_eq(c, 's')) {
                return Some((w + 2, Tt::Placeholder));
            }
        }
        if cs.get(p + 1).is_some_and(|&c| ci_eq(c, 's')) {
            return Some((p + 2, Tt::Placeholder));
        }
    }
    if matches!(c, '$' | ':' | '?') && !(p > 0 && word(cs, p - 1)) {
        let e = run(cs, p + 1, py_word_char);
        if e > p + 1 {
            return Some((e, Tt::Placeholder));
        }
    }
    if c == '\\' {
        let e = run(cs, p + 1, py_word_char);
        if e > p + 1 {
            return Some((e, Tt::Command));
        }
    }
    if let Some(e) = alt_ci_b(cs, p, &["CASE", "IN", "VALUES", "USING", "FROM", "AS"]) {
        return Some((e, Tt::Keyword));
    }
    for prefix in ["@", "##", "#"] {
        if let Some(q) = lit_ci(cs, p, prefix)
            && cs.get(q).copied().is_some_and(class_az)
        {
            let e = run(cs, q + 1, py_word_char);
            if e > q + 1 {
                return Some((e, Tt::Name));
            }
        }
    }
    if class_az(c) {
        let e = run(cs, p + 1, py_word_char);
        let dot = run(cs, e, is_py_space);
        if is(cs, dot, '.') && !digit(cs, dot + 1) {
            return Some((e, Tt::Name));
        }
        if p > 0 && is(cs, p - 1, '.') {
            return Some((e, Tt::Name));
        }
        if is(cs, e, '(') {
            return Some((e, Tt::Name));
        }
    }
    {
        // `-?0x[\dA-F]+`
        let s = if c == '-' { p + 1 } else { p };
        if is(cs, s, '0') && cs.get(s + 1).is_some_and(|&c| ci_eq(c, 'x')) {
            let e = run(cs, s + 2, |c| {
                py_isdecimal(c) || ('a'..='f').contains(&c.to_ascii_lowercase())
            });
            if e > s + 2 {
                return Some((e, Tt::Hex));
            }
        }
        // `-?\d+(\.\d+)?E-?\d+`
        let d = run(cs, s, py_isdecimal);
        if d > s {
            let mut q = d;
            if is(cs, q, '.') {
                let f = run(cs, q + 1, py_isdecimal);
                if f > q + 1 {
                    q = f;
                }
            }
            if cs.get(q).is_some_and(|&c| ci_eq(c, 'e')) {
                let x = if is(cs, q + 1, '-') { q + 2 } else { q + 1 };
                let e = run(cs, x, py_isdecimal);
                if e > x {
                    return Some((e, Tt::Float));
                }
            }
        }
    }
    if let Some(e) = number(cs, p, true) {
        return Some((e, Tt::Float));
    }
    if let Some(e) = number(cs, p, false) {
        return Some((e, Tt::Integer));
    }
    if let Some(e) = quoted(cs, p, '\'', true) {
        return Some((e, Tt::StrSingle));
    }
    // `"(""|\\"|[^"])*"`; the next alternative `(""|".*?[^\\]")` is never reached (both need a closing `"`,
    // which the first pattern always finds).
    if let Some(e) = quoted(cs, p, '"', true) {
        return Some((e, Tt::StrSymbol));
    }
    if c == '[' && !(p > 0 && (word(cs, p - 1) || matches!(cs[p - 1], ']' | ')'))) {
        let e = run(cs, p + 1, |c| c != ']' && c != '[');
        if e > p + 1 && is(cs, e, ']') {
            return Some((e + 1, Tt::Name));
        }
    }
    if let Some(e) = join(cs, p) {
        return Some((e, Tt::Keyword));
    }
    if let Some(q) = lit_ci(cs, p, "END") {
        let alt = ["IF", "LOOP", "WHILE", "FOR", "CASE"]
            .iter()
            .filter_map(|a| ws1(cs, q).and_then(|w| lit_ci(cs, w, a)))
            .find(|&e| boundary(cs, e));
        if let Some(e) = alt.or_else(|| boundary(cs, q).then_some(q)) {
            return Some((e, Tt::Keyword));
        }
    }
    if let Some(q) = words_ci(cs, p, &["IF"]).and_then(|q| ws1(cs, q)) {
        let e = words_ci(cs, q, &["NOT", "EXISTS"])
            .filter(|&e| boundary(cs, e))
            .or_else(|| lit_ci(cs, q, "EXISTS").filter(|&e| boundary(cs, e)));
        if let Some(e) = e {
            return Some((e, Tt::Keyword));
        }
    }
    if let Some(e) = words_ci(cs, p, &["NOT", "NULL"]).filter(|&e| boundary(cs, e)) {
        return Some((e, Tt::Keyword));
    }
    if let Some(q) = alt_ci(cs, p, &["ASC", "DESC"]) {
        let nulls = ws1(cs, q)
            .and_then(|w| words_ci(cs, w, &["NULLS"]))
            .and_then(|w| ws1(cs, w))
            .and_then(|w| alt_ci(cs, w, &["FIRST", "LAST"]))
            .filter(|&e| boundary(cs, e));
        if let Some(e) = nulls.or_else(|| boundary(cs, q).then_some(q)) {
            return Some((e, Tt::Order));
        }
    }
    if let Some(e) = lit_ci(cs, p, "NULLS")
        .and_then(|q| ws1(cs, q))
        .and_then(|q| alt_ci_b(cs, q, &["FIRST", "LAST"]))
    {
        return Some((e, Tt::Order));
    }
    for (parts, tt) in [
        (&["UNION", "ALL"][..], Tt::Keyword),
        (&["CREATE", "OR", "REPLACE"][..], Tt::Ddl),
        (&["CREATE"][..], Tt::Ddl),
        (&["DOUBLE", "PRECISION"][..], Tt::Builtin),
        (&["GROUP", "BY"][..], Tt::Keyword),
        (&["ORDER", "BY"][..], Tt::Keyword),
        (&["PRIMARY", "KEY"][..], Tt::Keyword),
        (&["HANDLER", "FOR"][..], Tt::Keyword),
    ] {
        if let Some(e) = words_ci(cs, p, parts).filter(|&e| boundary(cs, e)) {
            return Some((e, tt));
        }
    }
    if let Some(q) = lit_ci(cs, p, "GO")
        && space(cs, q)
    {
        let e = run(cs, q + 1, py_isdecimal);
        if e > q + 1 && boundary(cs, e) {
            return Some((e, Tt::Keyword));
        }
    }
    if let Some(e) = words_ci(cs, p, &["LATERAL", "VIEW"])
        .and_then(|q| ws1(cs, q))
        .and_then(|q| {
            alt_ci_b(
                cs,
                q,
                &[
                    "EXPLODE",
                    "INLINE",
                    "PARSE_URL_TUPLE",
                    "POSEXPLODE",
                    "STACK",
                ],
            )
        })
    {
        return Some((e, Tt::Keyword));
    }
    if let Some(q) = alt_ci(cs, p, &["AT", "WITH'"])
        .and_then(|q| ws1(cs, q))
        .and_then(|q| words_ci(cs, q, &["TIME", "ZONE"]))
        .and_then(|q| ws1(cs, q))
        .filter(|&q| is(cs, q, '\''))
    {
        let e = run(cs, q + 1, |c| c != '\'');
        if e > q + 1 && is(cs, e, '\'') {
            return Some((e + 1, Tt::TzCast));
        }
    }
    let with_not = lit_ci(cs, p, "NOT").and_then(|q| ws1(cs, q));
    let like = |s: usize| alt_ci_b(cs, s, &["LIKE", "ILIKE", "RLIKE"]);
    if let Some(e) = with_not.and_then(like).or_else(|| like(p)) {
        return Some((e, Tt::Comparison));
    }
    let regexp = |s: usize| {
        let q = lit_ci(cs, s, "REGEXP")?;
        ws1(cs, q)
            .and_then(|w| lit_ci(cs, w, "BINARY"))
            .filter(|&e| boundary(cs, e))
            .or_else(|| boundary(cs, q).then_some(q))
    };
    if let Some(e) = with_not.and_then(regexp).or_else(|| regexp(p)) {
        return Some((e, Tt::Comparison));
    }
    if py_word_char(c) {
        let e = run(cs, p + 1, |c| py_word_char(c) || c == '$' || c == '#');
        let text: String = cs[p..e].iter().collect();
        return Some((e, keyword_type(&text)));
    }
    if matches!(c, ';' | ':' | '(' | ')' | '[' | ']' | ',' | '.') {
        return Some((p + 1, Tt::Punct));
    }
    // `(\->>?|#>>?|@>|<@|\?\|?|\?&|\-|#\-)`; the `?` branch is already caught by `\?` above.
    let json_op = if matches!(c, '-' | '#') && is(cs, p + 1, '>') {
        Some(if is(cs, p + 2, '>') { p + 3 } else { p + 2 })
    } else if (c == '@' && is(cs, p + 1, '>')) || (c == '<' && is(cs, p + 1, '@')) {
        Some(p + 2)
    } else if c == '-' {
        Some(p + 1)
    } else if c == '#' && is(cs, p + 1, '-') {
        Some(p + 2)
    } else {
        None
    };
    if let Some(e) = json_op {
        return Some((e, Tt::Operator));
    }
    let cmp = run(cs, p, |c| matches!(c, '<' | '>' | '=' | '~' | '!'));
    if cmp > p {
        return Some((cmp, Tt::Comparison));
    }
    let op = run(cs, p, |c| {
        matches!(c, '+' | '/' | '@' | '#' | '%' | '^' | '&' | '|' | '-')
    });
    if op > p {
        return Some((op, Tt::Operator));
    }
    None
}

/// `((LEFT\s+|RIGHT\s+|FULL\s+)?(INNER\s+|OUTER\s+|STRAIGHT\s+)?|(CROSS\s+|NATURAL\s+)?)?JOIN\b` (every word
/// starts differently, so at most one path matches).
fn join(cs: &[char], p: usize) -> Option<usize> {
    let word_ws = |q: usize, alts: &[&str]| alt_ci(cs, q, alts).and_then(|e| ws1(cs, e));
    let fin = |q: usize| lit_ci(cs, q, "JOIN").filter(|&e| boundary(cs, e));
    let a = word_ws(p, &["LEFT", "RIGHT", "FULL"]);
    let after_a = a.unwrap_or(p);
    let b = word_ws(after_a, &["INNER", "OUTER", "STRAIGHT"]);
    if let Some(e) = b.and_then(fin) {
        return Some(e);
    }
    if let Some(e) = a.and_then(fin) {
        return Some(e);
    }
    if let Some(e) = word_ws(p, &["INNER", "OUTER", "STRAIGHT"]).and_then(fin) {
        return Some(e);
    }
    if let Some(e) = word_ws(p, &["CROSS", "NATURAL"]).and_then(fin) {
        return Some(e);
    }
    fin(p)
}

/// `keywords.find_delimited_spans`: opener `$tag$`, `/*`, `/*+` -> (end of the opener, tag, type); closers per tag.
struct Spans {
    openers: HashMap<usize, (usize, String, Tt)>,
    closers: HashMap<String, Vec<(usize, usize)>>,
}

impl Spans {
    fn find(cs: &[char]) -> Spans {
        let mut openers = HashMap::new();
        let mut closers: HashMap<String, Vec<(usize, usize)>> = HashMap::new();
        let has_comment_open = cs.windows(2).any(|w| w == ['/', '*']);
        if cs.contains(&'$') {
            for p in 0..cs.len() {
                if cs[p] != '$' {
                    continue;
                }
                let end = if is(cs, p + 1, '$') {
                    p + 2
                } else if cs.get(p + 1).is_some_and(|&c| c == '_' || class_az(c)) {
                    let e = run(cs, p + 2, py_word_char);
                    if !is(cs, e, '$') {
                        continue;
                    }
                    e + 1
                } else {
                    continue;
                };
                let tag: String = cs[p..end].iter().collect();
                closers.entry(tag.clone()).or_default().push((p, end));
                let ok = p == 0 || !(py_word_char(cs[p - 1]) || matches!(cs[p - 1], '"' | '$'));
                if ok {
                    openers.insert(p, (end, tag, Tt::Literal));
                }
            }
        }
        if has_comment_open {
            let tag = "/*".to_owned();
            let mut p = 0;
            while p < cs.len() {
                if cs[p..].starts_with(&['/', '*', '+']) {
                    openers.insert(p, (p + 3, tag.clone(), Tt::CommentMultiHint));
                    p += 3;
                } else {
                    p += 1;
                }
            }
            let mut p = 0;
            while p + 1 < cs.len() {
                if cs[p] == '/' && cs[p + 1] == '*' && !is(cs, p + 2, '+') {
                    openers.insert(p, (p + 2, tag.clone(), Tt::CommentMulti));
                    p += 2;
                } else {
                    p += 1;
                }
            }
            let list = closers.entry(tag).or_default();
            let mut p = 0;
            while p + 1 < cs.len() {
                if cs[p] == '*' && cs[p + 1] == '/' {
                    list.push((p, p + 2));
                    p += 2;
                } else {
                    p += 1;
                }
            }
        }
        Spans { openers, closers }
    }

    /// `DelimitedSpans.resolve(pos)`: the first closer that starts at or after the end of the opener.
    fn resolve(&self, pos: usize) -> Option<(usize, Tt)> {
        let (opener_end, tag, tt) = self.openers.get(&pos)?;
        let list = self.closers.get(tag)?;
        let idx = list.partition_point(|(s, _)| s < opener_end);
        list.get(idx).map(|(_, e)| (*e, *tt))
    }
}

/// `lexer.tokenize(sql)`.
fn tokenize(sql: &str) -> Vec<(Tt, String)> {
    let cs: Vec<char> = sql.chars().collect();
    let spans = Spans::find(&cs);
    let mut out = Vec::new();
    let mut p = 0;
    while p < cs.len() {
        let (end, tt) = spans
            .resolve(p)
            .or_else(|| lex_rule(&cs, p))
            .unwrap_or((p + 1, Tt::Error));
        out.push((tt, cs[p..end].iter().collect()));
        p = end;
    }
    out
}

/// `Lexer.is_keyword(value)`: `value.upper()` in the keyword dictionaries, otherwise `Name`.
fn keyword_type(value: &str) -> Tt {
    static TABLE: OnceLock<HashMap<&'static str, Tt>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let mut m = HashMap::new();
        for (words, tt) in [
            (KW_KEYWORD, Tt::Keyword),
            (KW_BUILTIN, Tt::Builtin),
            (KW_DML, Tt::Dml),
            (KW_DDL, Tt::Ddl),
            (KW_DCL, Tt::Dcl),
            (KW_CTE, Tt::Cte),
            (KW_OPERATOR, Tt::Operator),
            (KW_NAME, Tt::Name),
        ] {
            for w in words.split(' ') {
                m.insert(w, tt);
            }
        }
        m
    });
    table
        .get(value.to_uppercase().as_str())
        .copied()
        .unwrap_or(Tt::Name)
}

/// `KeywordCaseFilter("lower")`: the value of a `T.Keyword` token (and its descendants) goes through `str.lower()`.
fn lower_keywords(tokens: Vec<(Tt, String)>) -> Vec<(Tt, String)> {
    tokens
        .into_iter()
        .map(|(tt, v)| {
            if tt.is_keyword() {
                (tt, v.to_lowercase())
            } else {
                (tt, v)
            }
        })
        .collect()
}

/// Keyword dictionaries of `Lexer.default_initialization` (KEYWORDS_COMMON, _ORACLE, _MYSQL, _PLPGSQL, _HQL, _MSACCESS,
/// _SNOWFLAKE, _BIGQUERY, KEYWORDS; the first dictionary wins), generated by `gen_sqlparse_corpus.py keywords`. Words
/// with a space/hyphen (`BIT VARYING`, `END-EXEC`, ...) are not included: the word regex never produces them.
const KW_KEYWORD: &str = "ABORT ABS ABSOLUTE ACCESS ACCOUNT ADA ADD ADMIN AFTER AGGREGATE ALIAS \
    ALL ALLOCATE ANALYSE ANALYZE AND ANY ARCHIVE ARCHIVELOG ARE ARRAYLEN \
    ARRAY_CONTAINS AS ASENSITIVE ASSERTION ASSERT_ROWS_MODIFIED ASSIGNMENT \
    ASYMMETRIC AT ATOMIC ATTACH AUDIT AUTHORIZATION AUTO_INCREMENT AVG \
    BACKUP BACKWARD BECOME BEFORE BEGIN BETWEEN BIGSERIAL BITVAR BIT_LENGTH \
    BLOCK BODY BOTH BOX BREADTH BREAK BY BYTEA CACHE CALL CALLED CANCEL \
    CARDINALITY CASCADE CASCADED CASE CAST CATALOG CATALOG_NAME CHAIN \
    CHANGE CHARACTER CHARACTERISTICS CHARACTER_LENGTH CHARACTER_SET_CATALOG \
    CHARACTER_SET_NAME CHARACTER_SET_SCHEMA CHARSET CHAR_LENGTH CHECK \
    CHECKED CHECKPOINT CIDR CIRCLE CLASS CLASS_ORIGIN CLOB CLOSE CLUSTER \
    CMP COALESCE COBOL COLLATE COLLATION COLLATION_CATALOG COLLATION_NAME \
    COLLATION_SCHEMA COLLECT COLLECT_LIST COLUMN COLUMN_NAME \
    COMMAND_FUNCTION COMMAND_FUNCTION_CODE COMMENT COMMITTED COMPILE \
    COMPLETION COMPRESS CONCAT CONCURRENTLY CONDITION CONDITION_NUMBER \
    CONFLICT CONNECT CONNECTION CONNECTION_NAME CONSTRAINT CONSTRAINTS \
    CONSTRAINT_CATALOG CONSTRAINT_NAME CONSTRAINT_SCHEMA CONSTRUCTOR \
    CONTAINS CONTENTS CONTINUE CONTROLFILE CONVERSION CONVERT COPY \
    CORRESPONDING COUNT CREATEDB CREATEUSER CROSS CUBE CURRENT CURRENT_DATE \
    CURRENT_PATH CURRENT_ROLE CURRENT_TIME CURRENT_TIMESTAMP CURRENT_USER \
    CURSOR CURSOR_NAME CYCLE DATA DATABASE DATAFILE DATETIME_INTERVAL_CODE \
    DATETIME_INTERVAL_PRECISION DATE_ADD DATE_SUB DAY DBA DBMS_OUTPUT \
    DEALLOCATE DECLARE DECODE DEFAULT DEFAULTS DEFERRABLE DEFERRED DEFINE \
    DEFINED DEFINER DELIMITER DELIMITERS DEREF DESCRIBE DESCRIPTOR DESTROY \
    DESTRUCTOR DETACH DETERMINISTIC DIAGNOSTICS DICTIONARY DIRECTORY \
    DISABLE DISCONNECT DISMOUNT DISPATCH DISTINCT DISTINCTROW DISTRIBUTE DO \
    DOMAIN DOUBLE DUMP DYNAMIC DYNAMIC_FUNCTION DYNAMIC_FUNCTION_CODE EACH \
    ELEMENTS ELSE ELSIF ENABLE ENCODING ENCRYPTED END ENGINE ENUM EQUALS \
    ESCAPE EVENTS EVERY EXCEPT EXCEPTION EXCEPTIONS EXCHANGE EXCLUDING \
    EXCLUSIVE EXEC EXECUTE EXISTING EXISTS EXIT EXPLAIN EXPLODE EXTENDED \
    EXTENSION EXTENT EXTERNAL EXTERNALLY EXTRACT FALSE FETCH FILE FINAL \
    FIRST FLOOR FLUSH FOLLOWING FOR FORCE FOREACH FOREIGN FORTRAN FORWARD \
    FOUND FREE FREELIST FREELISTS FREEZE FROM FROM_UNIXTIME FTP FULL \
    FUNCTION GENERAL GENERATED GET GLOBAL GO GOTO GRANTED GROUP GROUPING \
    GSCLUSTER HASH HAVING HIERARCHY HOLD HOST HOUR IDENTIFIED IDENTITY IF \
    IGNORE ILIKE IMMEDIATE IMMUTABLE IMPLEMENTATION IMPLICIT IN INCLUDE \
    INCLUDING INCREMENT INDEX INDEXES INDICATOR INET INFIX INHERIT INHERITS \
    INITIAL INITIALIZE INITIALLY INITRANS INLINE INNER INOUT INPUT \
    INSENSITIVE INSTANCE INSTANTIABLE INSTEAD INSTR INTERSECT INTO INVOKER \
    IS ISNULL ISOLATION ISSUE ITERATE JOIN JSON JSONB KEY KEY_MEMBER \
    KEY_TYPE LANCOMPILER LANGUAGE LARGE LAST LATERAL LAYER LEADING LEAVE \
    LEFT LEN LENGTH LESS LEVEL LIKE LIMIT LINE LINK LISTEN LISTS LOAD LOCAL \
    LOCALTIME LOCALTIMESTAMP LOCATE LOCATION LOCATOR LOCK LOGFILE LOOKUP \
    LOOP LOWER LSEG MACADDR MANAGE MANUAL MATCH MATERIALIZED MAX \
    MAXDATAFILES MAXELEMENT MAXEXTENTS MAXINDEX MAXINSTANCES MAXLOGFILES \
    MAXLOGHISTORY MAXLOGMEMBERS MAXTRANS MAXVALUE MAX_PART_DATE \
    MAX_PART_INT MAX_PART_STRING MESSAGE_LENGTH MESSAGE_OCTET_LENGTH \
    MESSAGE_TEXT METHOD MIN MINELEMENT MINEXTENTS MININDEX MINUS MINUTE \
    MINVALUE MIN_PART_DATE MIN_PART_INT MIN_PART_STRING MOD MODE MODIFIES \
    MODIFY MODULE MONEY MONTH MORE MOUNT MOVE MUMPS NAMES NATIONAL NATURAL \
    NCHAR NCLOB NEW NEXT NO NOARCHIVELOG NOAUDIT NOCACHE NOCOMPRESS \
    NOCREATEDB NOCREATEUSER NOCYCLE NOMAXVALUE NOMINVALUE NONE NOORDER \
    NORESETLOGS NORMAL NOSORT NOT NOTFOUND NOTHING NOTICE NOTIFY NOTNULL \
    NOW NOWAIT NULL NULLABLE NULLIF NVL NVL2 OBJECT OCTET_LENGTH OF OFF \
    OFFLINE OFFSET OIDS OLD ON ONLINE ONLY ON_ERROR_STOP OPEN OPERATION \
    OPERATOR OPTIMAL OPTION OPTIONS OR ORDER ORDINALITY ORGANIZATION OUT \
    OUTER OUTPUT OVER OVERLAPS OVERLAY OVERRIDING OVERWRITE OWN OWNER \
    PACKAGE PAD PARALLEL PARAMETER PARAMETERS PARAMETER_MODE PARAMETER_NAME \
    PARAMETER_ORDINAL_POSITION PARAMETER_SPECIFIC_CATALOG \
    PARAMETER_SPECIFIC_NAME PARAMETER_SPECIFIC_SCHEMA PARSE_URL_TUPLE \
    PARTIAL PARTITION PART_COUNT PART_COUNT_BY PART_LOC PASCAL PATH PCTFREE \
    PCTINCREASE PCTUSED PENDANT PERFORM PG_LSN PIVOT PLACING PLAN PLI \
    PLPGSQL POINT POLYGON POSEXPLODE POSITION POSTFIX PRECEDING PRECISION \
    PREFIX PREORDER PREPARE PRESERVE PRIMARY PRINT PRIOR PRIVATE PRIVILEGES \
    PROCEDURAL PROCEDURE PROFILE PROTO PUBLIC PUT_LINE QUALIFY QUARTER \
    QUOTA RAISE RANGE RAW READ READS RECHECK RECOVER RECURSIVE REDUCE REF \
    REFERENCES REFERENCING REGEXP REGEXP_REPLACE REINDEX RELATIVE RENAME \
    REPEATABLE RESET RESETLOGS RESIGNAL RESOURCE RESPECT RESTART RESTRICT \
    RESTRICTED RESULT RETURN RETURNED_LENGTH RETURNED_OCTET_LENGTH \
    RETURNED_SQLSTATE RETURNING RETURNS REUSE RIGHT RLIKE ROLE ROLES ROLLUP \
    ROUTINE ROUTINE_CATALOG ROUTINE_NAME ROUTINE_SCHEMA ROW ROWS ROW_COUNT \
    ROW_FORMAT RTRIM RULE SAMPLE SAVEPOINT SAVE_POINT SCALE SCHEMA \
    SCHEMA_NAME SCN SCOPE SCROLL SEARCH SECOND SECTION SECURITY SEGMENT \
    SELF SENSITIVE SEQUENCE SERIALIZABLE SERVER_NAME SESSION SESSION_USER \
    SET SETOF SETS SHARE SHARED SHOW SIGN SIGNAL SIMILAR SIMPLE SIN SIZE \
    SMALLSERIAL SNAPSHOT SOME SORT SOURCE SPACE SPECIFIC SPECIFICTYPE \
    SPECIFIC_NAME SPLIT SQL SQLBUF SQLCODE SQLERROR SQLEXCEPTION SQLSTATE \
    SQLWARNING SQRT STABLE STACK STATEMENT STATEMENT_ID STATIC STATISTICS \
    STDIN STDOUT STOP STORAGE STR STRAIGHT_JOIN STRICT STRUCTURE STYPE \
    SUBCLASS_ORIGIN SUBLIST SUBSTR SUBSTRING SUCCESSFUL SUM SUMMARY SWITCH \
    SYMMETRIC SYNONYM SYSID SYSTEM SYSTEM_USER TABLE TABLES TABLESAMPLE \
    TABLESPACE TABLE_NAME TBLPROPERTIES TEMP TEMPLATE TEMPORARY TERMINATE \
    THAN THEN THREAD TIME TIMESTAMP_ISO TIMEZONE_HOUR TIMEZONE_MINUTE TO \
    TOAST TO_CHAR TO_DATE TO_TIMESTAMP TRACING TRAILING TRANSACTION \
    TRANSACTIONS_COMMITTED TRANSACTIONS_ROLLED_BACK TRANSATION \
    TRANSATION_ACTIVE TRANSFORM TRANSFORMS TRANSLATE TRANSLATION TREAT \
    TRIGGER TRIGGERS TRIGGER_CATALOG TRIGGER_NAME TRIGGER_SCHEMA TRIM TRUE \
    TRUNC TRUSTED TRY_CAST TSQUERY TSVECTOR TXID_SNAPSHOT TYPE UID \
    UNBOUNDED UNCOMMITTED UNDER UNENCRYPTED UNION UNIQUE UNIQUEJOIN \
    UNIX_TIMESTAMP UNKNOWN UNLIMITED UNLISTEN UNLOCK UNNAMED UNNEST UNPIVOT \
    UNTIL UPPER USAGE USE USER USER_DEFINED_TYPE_CATALOG \
    USER_DEFINED_TYPE_NAME USER_DEFINED_TYPE_SCHEMA USING UTC_TIMESTAMP \
    UUID VACUUM VALID VALIDATE VALIDATOR VALUES VARIABLE VERBOSE VERSION \
    VIEW VIEWS VOLATILE WEEK WHEN WHENEVER WHERE WHILE WINDOW WITHOUT WORK \
    WRITE XML YEAR ZONE";
const KW_BUILTIN: &str = "ARRAY BIGINT BIGNUMERIC BINARY BIT BLOB BOOLEAN CHAR DATE DEC DECIMAL \
    FILE_TYPE FLOAT INT INT8 INTEGER INTERVAL LONG MAP NATURALN NUMBER \
    NUMERIC NVARCHAR PLS_INTEGER POSITIVE POSITIVEN REAL ROWID ROWLABEL \
    ROWNUM SERIAL SERIAL8 SIGNED SIGNTYPE SIMPLE_DOUBLE SIMPLE_FLOAT \
    SIMPLE_INTEGER SMALLINT STRING STRUCT SYS_REFCURSOR TEXT TIMESTAMP \
    TINYINT UNSIGNED UROWID UTL_FILE VARCHAR VARCHAR2 VARIANT VARYING";
const KW_DML: &str = "COMMIT DELETE INSERT MERGE REPLACE ROLLBACK SELECT START UPDATE UPSERT";
const KW_DDL: &str = "ALTER CREATE DROP TRUNCATE";
const KW_DCL: &str = "GRANT REVOKE";
const KW_CTE: &str = "WITH";
const KW_OPERATOR: &str = "DIV";
const KW_NAME: &str = "SYSDATE";

/// `engine/statement_splitter.py:StatementSplitter.process`: token stream -> statements.
fn split_statements(tokens: Vec<(Tt, String)>) -> Vec<Vec<(Tt, String)>> {
    let mut out = Vec::new();
    let mut sp = Splitter::default();
    for (tt, value) in tokens {
        // `ttype not in (T.Whitespace, T.Comment.Single)`: tuple, exact equality (Newline is not EOS).
        if sp.consume_ws && !matches!(tt, Tt::Whitespace | Tt::CommentSingle) {
            out.push(std::mem::take(&mut sp.tokens));
            sp = Splitter::default();
        }
        sp.level += sp.change_splitlevel(tt, &value);
        let upper_begin = tt == Tt::Keyword && value.to_uppercase() == "BEGIN";
        let go =
            tt == Tt::Keyword && value.split(is_py_space).find(|w| !w.is_empty()) == Some("GO");
        let semicolon = tt == Tt::Punct && value == ";";
        sp.tokens.push((tt, value));
        if semicolon {
            sp.seen_begin = false;
            if sp.level <= 0 && !sp.block_stack.contains(&"BEGIN") {
                sp.consume_ws = true;
            }
        } else if go {
            sp.consume_ws = true;
        } else if !matches!(
            tt,
            Tt::Whitespace | Tt::Newline | Tt::CommentSingle | Tt::CommentMulti
        ) && !upper_begin
        {
            sp.seen_begin = false;
        }
    }
    if !sp.tokens.is_empty() && !sp.tokens.iter().all(|(tt, _)| tt.is_whitespace()) {
        out.push(sp.tokens);
    }
    out
}

/// State of `StatementSplitter` (`_reset`).
#[derive(Default)]
struct Splitter {
    block_stack: Vec<&'static str>,
    parenthesis_level: i64,
    unconfirmed_start: Option<&'static str>,
    is_create: bool,
    seen_begin: bool,
    consume_ws: bool,
    tokens: Vec<(Tt, String)>,
    level: i64,
}

impl Splitter {
    /// `_handle_nested_block`.
    fn handle_nested_block(&mut self, unified: &str) -> Option<i64> {
        match unified {
            "FOR" => {
                self.unconfirmed_start = Some("FOR");
                return Some(0);
            }
            "WHILE" => {
                self.unconfirmed_start = Some("WHILE");
                return Some(0);
            }
            _ => {}
        }
        if matches!(unified, "LOOP" | "DO") {
            if let Some(start) = self
                .unconfirmed_start
                .filter(|s| matches!(*s, "FOR" | "WHILE"))
            {
                self.block_stack.push(start);
                self.unconfirmed_start = None;
                return Some(1);
            }
            if unified == "LOOP" {
                self.block_stack.push("LOOP");
                return Some(1);
            }
        }
        match unified {
            "IF" => {
                self.block_stack.push("IF");
                Some(1)
            }
            "CASE" => {
                self.block_stack.push("CASE");
                Some(1)
            }
            _ => None,
        }
    }

    /// `_handle_closing_keyword`.
    fn handle_closing_keyword(&mut self, unified: &str) -> i64 {
        let top = self.block_stack.last().copied();
        let close = |want: &[&str]| top.is_some_and(|t| want.contains(&t));
        let pop = match unified {
            "END IF" => close(&["IF"]),
            "END FOR" => close(&["FOR"]),
            "END WHILE" => close(&["WHILE"]),
            "END LOOP" => close(&["LOOP", "FOR", "WHILE"]),
            "END CASE" => close(&["CASE"]),
            "END" => {
                self.block_stack.pop();
                return -1;
            }
            _ => return 0,
        };
        if pop {
            self.block_stack.pop();
            -1
        } else {
            0
        }
    }

    /// `_change_splitlevel`.
    fn change_splitlevel(&mut self, tt: Tt, value: &str) -> i64 {
        if tt == Tt::Punct && value == ";" {
            self.unconfirmed_start = None;
            if self.seen_begin {
                self.seen_begin = false;
                if self.block_stack.last() == Some(&"BEGIN") {
                    self.block_stack.pop();
                    return -1;
                }
            }
            return 0;
        }
        if tt == Tt::Punct && value == "(" {
            self.parenthesis_level += 1;
            return 1;
        }
        if tt == Tt::Punct && value == ")" {
            self.parenthesis_level = (self.parenthesis_level - 1).max(0);
            return -1;
        }
        if !tt.is_keyword() {
            return 0;
        }
        let unified = value.to_uppercase();
        if tt == Tt::Ddl && unified.starts_with("CREATE") {
            self.is_create = true;
            return 0;
        }
        if unified == "DECLARE" && self.is_create && self.block_stack.is_empty() {
            self.block_stack.push("DECLARE");
            return 1;
        }
        if unified == "BEGIN" {
            self.seen_begin = true;
            if self.block_stack.last() == Some(&"DECLARE") {
                self.block_stack.pop();
                self.block_stack.push("BEGIN");
                return 0;
            }
            self.block_stack.push("BEGIN");
            return 1;
        }
        // `ttype is T.Name` is not reachable here (already left at `not in T.Keyword`).
        if self.seen_begin
            && tt == Tt::Keyword
            && matches!(
                unified.as_str(),
                "TRANSACTION"
                    | "WORK"
                    | "TRAN"
                    | "DISTRIBUTED"
                    | "DEFERRED"
                    | "IMMEDIATE"
                    | "EXCLUSIVE"
            )
        {
            self.seen_begin = false;
            if self.block_stack.last() == Some(&"BEGIN") {
                self.block_stack.pop();
                return -1;
            }
            return 0;
        }
        if self.block_stack.contains(&"BEGIN")
            && let Some(res) = self.handle_nested_block(&unified)
        {
            return res;
        }
        self.handle_closing_keyword(&unified)
    }
}

/// Group classes of `sqlparse.sql`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cls {
    Statement,
    TokenList,
    Identifier,
    IdentifierList,
    TypedLiteral,
    Parenthesis,
    SquareBrackets,
    Assignment,
    If,
    For,
    Comparison,
    Comment,
    Where,
    Over,
    Case,
    Function,
    Begin,
    Operation,
    Values,
}

type Id = usize;

/// Index of the statement in the arena.
const ROOT: Id = 0;

/// One `sql.Token`/`sql.TokenList` object. The `value` of a group is cached at creation (and extended on `extend`),
/// `normalized` is never updated, like its Python attributes.
struct Node {
    tt: Option<Tt>,
    value: String,
    normalized: String,
    cls: Option<Cls>,
    kids: Vec<Id>,
}

/// Arena of the token objects of one statement.
struct Tree {
    n: Vec<Node>,
}

/// `(M_OPEN, M_CLOSE)` of a `_group_matching` class: the (type, value) compared through `Token.match`.
type Marks = (&'static [&'static str], &'static [&'static str], Tt, Tt);

impl Tree {
    fn statement(tokens: Vec<(Tt, String)>) -> Tree {
        let mut tree = Tree {
            n: vec![Node {
                tt: None,
                value: String::new(),
                normalized: String::new(),
                cls: Some(Cls::Statement),
                kids: Vec::new(),
            }],
        };
        let mut value = String::new();
        let mut kids = Vec::with_capacity(tokens.len());
        for (tt, v) in tokens {
            value.push_str(&v);
            kids.push(tree.leaf(tt, v));
        }
        tree.n[ROOT].normalized = value.clone();
        tree.n[ROOT].value = value;
        tree.n[ROOT].kids = kids;
        tree
    }

    fn leaf(&mut self, tt: Tt, value: String) -> Id {
        let normalized = if tt.is_keyword() {
            value.to_uppercase()
        } else {
            value.clone()
        };
        self.n.push(Node {
            tt: Some(tt),
            value,
            normalized,
            cls: None,
            kids: Vec::new(),
        });
        self.n.len() - 1
    }

    fn tt(&self, id: Id) -> Option<Tt> {
        self.n[id].tt
    }

    fn cls(&self, id: Id) -> Option<Cls> {
        self.n[id].cls
    }

    fn is_group(&self, id: Id) -> bool {
        self.n[id].cls.is_some()
    }

    fn is_ws(&self, id: Id) -> bool {
        self.tt(id).is_some_and(Tt::is_whitespace)
    }

    fn is_kw(&self, id: Id) -> bool {
        self.tt(id).is_some_and(Tt::is_keyword)
    }

    /// `isinstance(token, cls)` (`TokenList` = any group).
    fn isa(&self, id: Id, cls: Cls) -> bool {
        match self.cls(id) {
            Some(c) => cls == Cls::TokenList || c == cls,
            None => false,
        }
    }

    fn isa_any(&self, id: Id, classes: &[Cls]) -> bool {
        classes.iter().any(|&c| self.isa(id, c))
    }

    /// `Token.match(ttype, values)`: exact type, keyword values case-insensitive (`normalized`).
    fn matches(&self, id: Id, tt: Tt, values: &[&str]) -> bool {
        if self.tt(id) != Some(tt) {
            return false;
        }
        let node = &self.n[id];
        if values.is_empty() {
            return true;
        }
        if tt.is_keyword() {
            values.iter().any(|v| v.to_uppercase() == node.normalized)
        } else {
            values.contains(&node.normalized.as_str())
        }
    }

    fn kids(&self, tl: Id) -> &Vec<Id> {
        &self.n[tl].kids
    }

    /// `TokenList._token_matching(funcs, start)` forwards.
    fn find_from(
        &self,
        tl: Id,
        start: usize,
        pred: impl Fn(&Tree, Id) -> bool,
    ) -> Option<(usize, Id)> {
        let kids = self.kids(tl);
        (start..kids.len())
            .map(|i| (i, kids[i]))
            .find(|&(_, id)| pred(self, id))
    }

    /// `token_next_by(..., idx)`: search from `idx + 1` (`idx = -1` -> from the start).
    fn next_by(
        &self,
        tl: Id,
        idx: Option<usize>,
        pred: impl Fn(&Tree, Id) -> bool,
    ) -> Option<(usize, Id)> {
        self.find_from(tl, idx.map_or(0, |i| i + 1), pred)
    }

    fn skip(&self, id: Id, skip_ws: bool, skip_cm: bool) -> bool {
        (skip_ws && self.is_ws(id))
            || (skip_cm && (self.tt(id).is_some_and(Tt::is_comment) || self.isa(id, Cls::Comment)))
    }

    /// `token_next(idx, skip_ws, skip_cm)`.
    fn token_next(&self, tl: Id, idx: usize, skip_ws: bool, skip_cm: bool) -> Option<(usize, Id)> {
        self.find_from(tl, idx + 1, |t, id| !t.skip(id, skip_ws, skip_cm))
    }

    /// `token_prev(idx, skip_ws, skip_cm)`.
    fn token_prev(&self, tl: Id, idx: usize, skip_ws: bool, skip_cm: bool) -> Option<(usize, Id)> {
        let kids = self.kids(tl);
        (0..idx)
            .rev()
            .map(|i| (i, kids[i]))
            .find(|&(_, id)| !self.skip(id, skip_ws, skip_cm))
    }

    /// `TokenList.group_tokens(grp_cls, start, end, include_end=True, extend)`.
    fn group_tokens(&mut self, tl: Id, cls: Cls, start: usize, end: usize, extend: bool) -> Id {
        let len = self.kids(tl).len();
        let end_idx = (end + 1).min(len).max(start);
        let first = self.kids(tl)[start];
        if extend && self.isa(first, cls) {
            let sub: Vec<Id> = self.n[tl].kids.drain(start + 1..end_idx).collect();
            let extra: String = sub.iter().map(|&i| self.n[i].value.as_str()).collect();
            self.n[first].kids.extend(sub);
            self.n[first].value.push_str(&extra);
            return first;
        }
        let sub: Vec<Id> = self.n[tl].kids.drain(start..end_idx).collect();
        let value: String = sub.iter().map(|&i| self.n[i].value.as_str()).collect();
        self.n.push(Node {
            tt: None,
            normalized: value.clone(),
            value,
            cls: Some(cls),
            kids: sub,
        });
        let grp = self.n.len() - 1;
        self.n[tl].kids.insert(start, grp);
        grp
    }

    /// `str(token)`: the values of the leaf tokens through `flatten()`.
    fn text(&self, id: Id) -> String {
        let mut out = String::new();
        self.flatten_into(id, &mut out);
        out
    }

    fn flatten_into(&self, id: Id, out: &mut String) {
        if self.is_group(id) {
            for &k in self.kids(id) {
                self.flatten_into(k, out);
            }
        } else {
            out.push_str(&self.n[id].value);
        }
    }

    fn sublists(&self, tl: Id) -> Vec<Id> {
        self.kids(tl)
            .iter()
            .copied()
            .filter(|&k| self.is_group(k))
            .collect()
    }

    /// Decorator `utils.recurse(*skip)`: sublists first (except classes in `skip`), then `tl`.
    fn recurse(&mut self, tl: Id, skip: Option<Cls>, f: fn(&mut Tree, Id)) {
        for s in self.sublists(tl) {
            if !skip.is_some_and(|c| self.isa(s, c)) {
                self.recurse(s, skip, f);
            }
        }
        f(self, tl);
    }

    fn limits(&self, tl: Id, depth: usize) -> Result<(), SqlParseError> {
        if depth > MAX_GROUPING_DEPTH {
            return Err(SqlParseError(format!(
                "Maximum grouping depth exceeded ({MAX_GROUPING_DEPTH})."
            )));
        }
        if self.kids(tl).len() > MAX_GROUPING_TOKENS {
            return Err(SqlParseError(format!(
                "Maximum number of tokens exceeded ({MAX_GROUPING_TOKENS})."
            )));
        }
        Ok(())
    }

    /// `_group_matching(tlist, cls)`: opener/closer pairs.
    fn group_matching(
        &mut self,
        tl: Id,
        cls: Cls,
        marks: Marks,
        depth: usize,
    ) -> Result<(), SqlParseError> {
        self.limits(tl, depth)?;
        let (open, close, open_tt, close_tt) = marks;
        let snapshot = self.kids(tl).clone();
        let mut opens: Vec<usize> = Vec::new();
        let mut offset = 0;
        for (idx, &tok) in snapshot.iter().enumerate() {
            let tidx = idx - offset;
            if self.is_ws(tok) {
                continue;
            }
            if self.is_group(tok) && !self.isa(tok, cls) {
                self.group_matching(tok, cls, marks, depth + 1)?;
                continue;
            }
            if self.matches(tok, open_tt, open) {
                opens.push(tidx);
            } else if self.matches(tok, close_tt, close) {
                let Some(open_idx) = opens.pop() else {
                    continue;
                };
                self.group_tokens(tl, cls, open_idx, tidx, false);
                offset += tidx - open_idx;
            }
        }
        Ok(())
    }

    /// `_group(tlist, cls, match, valid_prev, valid_next, post, extend, recurse)`.
    fn group_by(&mut self, tl: Id, g: &Grouper, depth: usize) -> Result<(), SqlParseError> {
        self.limits(tl, depth)?;
        let snapshot = self.kids(tl).clone();
        let mut offset: isize = 0;
        let mut pidx: Option<usize> = None;
        let mut prev: Option<Id> = None;
        for (idx, &tok) in snapshot.iter().enumerate() {
            let Ok(tidx) = usize::try_from(idx as isize - offset) else {
                continue;
            };
            if self.is_ws(tok) {
                continue;
            }
            if g.recurse && self.is_group(tok) && !self.isa(tok, g.cls) {
                self.group_by(tok, g, depth + 1)?;
            }
            if (g.matcher)(self, tok) {
                let next = self.token_next(tl, tidx, true, false);
                if let Some(p) = prev
                    && (g.valid_prev)(self, p)
                    && (g.valid_next)(self, next.map(|n| n.1))
                {
                    let (from, to) = (g.post)(self, tl, pidx, tidx, next.map(|n| n.0));
                    let (Some(from), Some(to)) = (from, to) else {
                        return Err(SqlParseError("the group index does not exist".into()));
                    };
                    let grp = self.group_tokens(tl, g.cls, from, to, g.extend);
                    offset += to as isize - from as isize;
                    pidx = Some(from);
                    prev = Some(grp);
                    continue;
                }
            }
            pidx = Some(tidx);
            prev = Some(tok);
        }
        Ok(())
    }
}

/// Callback `post` `_group`: `(tlist, pidx, tidx, nidx) -> (from, to)`.
type PostFn =
    fn(&mut Tree, Id, Option<usize>, usize, Option<usize>) -> (Option<usize>, Option<usize>);

/// Arguments of `_group`.
struct Grouper {
    cls: Cls,
    matcher: fn(&Tree, Id) -> bool,
    valid_prev: fn(&Tree, Id) -> bool,
    valid_next: fn(&Tree, Option<Id>) -> bool,
    post: PostFn,
    extend: bool,
    recurse: bool,
}

fn post_prev_next(
    _: &mut Tree,
    _: Id,
    pidx: Option<usize>,
    _: usize,
    nidx: Option<usize>,
) -> (Option<usize>, Option<usize>) {
    (pidx, nidx)
}

fn post_cur_next(
    _: &mut Tree,
    _: Id,
    _: Option<usize>,
    tidx: usize,
    nidx: Option<usize>,
) -> (Option<usize>, Option<usize>) {
    (Some(tidx), nidx)
}

fn some(_: &Tree, _: Id) -> bool {
    true
}

fn some_next(_: &Tree, id: Option<Id>) -> bool {
    id.is_some()
}

fn any_next(_: &Tree, _: Option<Id>) -> bool {
    true
}

impl Tree {
    /// `engine/grouping.py:group(stmt)`.
    fn group(&mut self) -> Result<(), SqlParseError> {
        self.recurse(ROOT, Some(Cls::Comment), Tree::group_comments);
        const NONE: &[&str] = &[];
        for (cls, marks) in [
            (
                Cls::SquareBrackets,
                (&["["][..], &["]"][..], Tt::Punct, Tt::Punct),
            ),
            (
                Cls::Parenthesis,
                (&["("][..], &[")"][..], Tt::Punct, Tt::Punct),
            ),
            (
                Cls::Case,
                (&["CASE"][..], &["END"][..], Tt::Keyword, Tt::Keyword),
            ),
            (
                Cls::If,
                (&["IF"][..], &["END IF"][..], Tt::Keyword, Tt::Keyword),
            ),
            (
                Cls::For,
                (
                    &["FOR", "FOREACH"][..],
                    &["END LOOP"][..],
                    Tt::Keyword,
                    Tt::Keyword,
                ),
            ),
            (
                Cls::Begin,
                (&["BEGIN"][..], &["END"][..], Tt::Keyword, Tt::Keyword),
            ),
        ] {
            self.group_matching(ROOT, cls, marks, 0)?;
        }
        self.recurse(ROOT, Some(Cls::Over), Tree::group_over);
        self.recurse(ROOT, Some(Cls::Function), Tree::group_functions);
        self.recurse(ROOT, Some(Cls::Where), Tree::group_where);
        // group_period
        self.group_by(
            ROOT,
            &Grouper {
                cls: Cls::Identifier,
                matcher: |t, id| {
                    t.matches(id, Tt::Punct, &["."]) || t.matches(id, Tt::Operator, &["->", "->>"])
                },
                valid_prev: |t, id| {
                    t.isa_any(id, &[Cls::SquareBrackets, Cls::Identifier])
                        || matches!(t.tt(id), Some(Tt::Name | Tt::StrSymbol))
                },
                valid_next: any_next,
                post: |t, tl, pidx, tidx, nidx| {
                    let valid = nidx.map(|i| t.kids(tl)[i]).is_some_and(|n| {
                        t.isa_any(n, &[Cls::SquareBrackets, Cls::Function])
                            || matches!(
                                t.tt(n),
                                Some(Tt::Name | Tt::StrSymbol | Tt::Wildcard | Tt::StrSingle)
                            )
                    });
                    (pidx, if valid { nidx } else { Some(tidx) })
                },
                extend: true,
                recurse: true,
            },
            0,
        )?;
        // group_arrays
        self.group_by(
            ROOT,
            &Grouper {
                cls: Cls::Identifier,
                matcher: |t, id| t.isa(id, Cls::SquareBrackets),
                valid_prev: |t, id| {
                    t.isa_any(id, &[Cls::SquareBrackets, Cls::Identifier, Cls::Function])
                        || matches!(t.tt(id), Some(Tt::Name | Tt::StrSymbol))
                },
                valid_next: any_next,
                post: |_, _, pidx, tidx, _| (pidx, Some(tidx)),
                extend: true,
                recurse: false,
            },
            0,
        )?;
        self.recurse(ROOT, Some(Cls::Identifier), Tree::group_identifier);
        self.recurse(ROOT, Some(Cls::Identifier), Tree::group_order);
        // group_typecasts
        self.group_by(
            ROOT,
            &Grouper {
                cls: Cls::Identifier,
                matcher: |t, id| t.matches(id, Tt::Punct, &["::"]),
                valid_prev: some,
                valid_next: some_next,
                post: post_prev_next,
                extend: true,
                recurse: true,
            },
            0,
        )?;
        // group_tzcasts
        self.group_by(
            ROOT,
            &Grouper {
                cls: Cls::Identifier,
                matcher: |t, id| t.tt(id) == Some(Tt::TzCast),
                valid_prev: some,
                valid_next: |t, id| {
                    id.is_some_and(|id| {
                        t.is_ws(id)
                            || t.matches(id, Tt::Keyword, &["AS"])
                            || t.matches(id, Tt::StrSingle, NONE)
                    })
                },
                post: post_prev_next,
                extend: true,
                recurse: true,
            },
            0,
        )?;
        // group_typed_literal
        self.group_by(
            ROOT,
            &Grouper {
                cls: Cls::TypedLiteral,
                matcher: |t, id| {
                    t.matches(id, Tt::Builtin, NONE) || t.matches(id, Tt::Keyword, &["TIMESTAMP"])
                },
                valid_prev: some,
                valid_next: |t, id| id.is_some_and(|id| t.matches(id, Tt::StrSingle, NONE)),
                post: post_cur_next,
                extend: false,
                recurse: true,
            },
            0,
        )?;
        self.group_by(
            ROOT,
            &Grouper {
                cls: Cls::TypedLiteral,
                matcher: |t, id| t.isa(id, Cls::TypedLiteral),
                valid_prev: some,
                valid_next: |t, id| {
                    id.is_some_and(|id| {
                        t.matches(
                            id,
                            Tt::Keyword,
                            &["DAY", "HOUR", "MINUTE", "MONTH", "SECOND", "YEAR"],
                        )
                    })
                },
                post: post_cur_next,
                extend: true,
                recurse: true,
            },
            0,
        )?;
        // group_operator
        fn operand(t: &Tree, id: Id) -> bool {
            t.isa_any(
                id,
                &[
                    Cls::SquareBrackets,
                    Cls::Parenthesis,
                    Cls::Function,
                    Cls::Identifier,
                    Cls::Operation,
                    Cls::TypedLiteral,
                ],
            ) || t.tt(id).is_some_and(Tt::is_num_str_name)
                || t.matches(
                    id,
                    Tt::Keyword,
                    &["CURRENT_DATE", "CURRENT_TIME", "CURRENT_TIMESTAMP"],
                )
        }
        self.group_by(
            ROOT,
            &Grouper {
                cls: Cls::Operation,
                matcher: |t, id| matches!(t.tt(id), Some(Tt::Operator | Tt::Wildcard)),
                valid_prev: operand,
                valid_next: |t, id| id.is_some_and(|id| operand(t, id)),
                post: |t, tl, pidx, tidx, nidx| {
                    let op = t.kids(tl)[tidx];
                    t.n[op].tt = Some(Tt::Operator);
                    (pidx, nidx)
                },
                extend: false,
                recurse: true,
            },
            0,
        )?;
        // group_comparison
        fn compared(t: &Tree, id: Id) -> bool {
            t.isa_any(
                id,
                &[
                    Cls::Parenthesis,
                    Cls::Function,
                    Cls::Identifier,
                    Cls::Operation,
                    Cls::TypedLiteral,
                ],
            ) || t.tt(id).is_some_and(Tt::is_num_str_name)
                || (t.is_kw(id) && t.n[id].normalized == "NULL")
        }
        self.group_by(
            ROOT,
            &Grouper {
                cls: Cls::Comparison,
                matcher: |t, id| t.tt(id) == Some(Tt::Comparison),
                valid_prev: compared,
                valid_next: |t, id| id.is_some_and(|id| compared(t, id)),
                post: post_prev_next,
                extend: false,
                recurse: true,
            },
            0,
        )?;
        // group_as
        self.group_by(
            ROOT,
            &Grouper {
                cls: Cls::Identifier,
                matcher: |t, id| t.is_kw(id) && t.n[id].normalized == "AS",
                valid_prev: |t, id| t.n[id].normalized == "NULL" || !t.is_kw(id),
                valid_next: |t, id| {
                    id.is_some_and(|id| !matches!(t.tt(id), Some(Tt::Dml | Tt::Ddl | Tt::Cte)))
                },
                post: post_prev_next,
                extend: true,
                recurse: true,
            },
            0,
        )?;
        self.recurse(ROOT, None, Tree::group_aliased);
        // group_assignment
        self.group_by(
            ROOT,
            &Grouper {
                cls: Cls::Assignment,
                matcher: |t, id| t.matches(id, Tt::Assignment, &[":="]),
                valid_prev: |t, id| t.tt(id) != Some(Tt::Keyword),
                valid_next: |t, id| id.is_some_and(|id| t.tt(id) != Some(Tt::Keyword)),
                post: |t, tl, pidx, _, nidx| {
                    let semicolon = t.next_by(tl, nidx, |t, id| t.matches(id, Tt::Punct, &[";"]));
                    (pidx, semicolon.map(|s| s.0).or(nidx))
                },
                extend: true,
                recurse: true,
            },
            0,
        )?;
        self.recurse(ROOT, None, Tree::align_comments);
        // group_identifier_list
        fn listed(t: &Tree, id: Id) -> bool {
            t.isa_any(
                id,
                &[
                    Cls::Function,
                    Cls::Case,
                    Cls::Identifier,
                    Cls::Comparison,
                    Cls::IdentifierList,
                    Cls::Operation,
                ],
            ) || t.matches(id, Tt::Keyword, &["null", "role"])
                || t.tt(id).is_some_and(|tt| {
                    tt.is_num_str_name() || matches!(tt, Tt::Keyword | Tt::Wildcard)
                })
        }
        self.group_by(
            ROOT,
            &Grouper {
                cls: Cls::IdentifierList,
                matcher: |t, id| t.matches(id, Tt::Punct, &[","]),
                valid_prev: listed,
                valid_next: |t, id| id.is_some_and(|id| listed(t, id)),
                post: post_prev_next,
                extend: true,
                recurse: true,
            },
            0,
        )?;
        self.group_values(ROOT);
        Ok(())
    }

    /// `group_comments` (`@recurse(sql.Comment)`).
    fn group_comments(&mut self, tl: Id) {
        let is_comment = |t: &Tree, id: Id| t.tt(id).is_some_and(Tt::is_comment);
        let mut cur = self.next_by(tl, None, is_comment);
        while let Some((tidx, _)) = cur {
            let end = self.find_from(tl, tidx, |t, id| {
                !(is_comment(t, id) || t.tt(id) == Some(Tt::Newline))
            });
            let Some((eidx, _)) = end else {
                break;
            };
            // `token_prev(eidx, skip_ws=False)` = `eidx - 1` (at least `tidx`).
            self.group_tokens(tl, Cls::Comment, tidx, eidx - 1, false);
            cur = self.next_by(tl, Some(tidx), is_comment);
        }
    }

    /// `group_over` (`@recurse(sql.Over)`).
    fn group_over(&mut self, tl: Id) {
        let open = |t: &Tree, id: Id| t.matches(id, Tt::Keyword, &["OVER"]);
        let mut cur = self.next_by(tl, None, open);
        while let Some((tidx, _)) = cur {
            if let Some((nidx, next)) = self.token_next(tl, tidx, true, false)
                && (self.isa(next, Cls::Parenthesis) || self.tt(next).is_some_and(Tt::is_name))
            {
                self.group_tokens(tl, Cls::Over, tidx, nidx, false);
            }
            cur = self.next_by(tl, Some(tidx), open);
        }
    }

    /// `group_functions` (`@recurse(sql.Function)`).
    fn group_functions(&mut self, tl: Id) {
        let has = |t: &Tree, w: &str| t.kids(tl).iter().any(|&k| t.n[k].value.to_uppercase() == w);
        if has(self, "CREATE") && has(self, "TABLE") && !has(self, "AS") {
            return;
        }
        let name = |t: &Tree, id: Id| t.tt(id).is_some_and(Tt::is_name);
        let mut cur = self.next_by(tl, None, name);
        while let Some((tidx, _)) = cur {
            if let Some((nidx, next)) = self.token_next(tl, tidx, true, false)
                && self.isa(next, Cls::Parenthesis)
            {
                let eidx = match self.token_next(tl, nidx, true, false) {
                    Some((oidx, over)) if self.isa(over, Cls::Over) => oidx,
                    _ => nidx,
                };
                self.group_tokens(tl, Cls::Function, tidx, eidx, false);
            }
            cur = self.next_by(tl, Some(tidx), name);
        }
    }

    /// `group_where` (`@recurse(sql.Where)`).
    fn group_where(&mut self, tl: Id) {
        let open = |t: &Tree, id: Id| t.matches(id, Tt::Keyword, &["WHERE"]);
        let close = |t: &Tree, id: Id| {
            t.matches(
                id,
                Tt::Keyword,
                &[
                    "ORDER BY",
                    "GROUP BY",
                    "LIMIT",
                    "UNION",
                    "UNION ALL",
                    "EXCEPT",
                    "INTERSECT",
                    "HAVING",
                    "RETURNING",
                    "INTO",
                ],
            )
        };
        let mut cur = self.next_by(tl, None, open);
        while let Some((tidx, _)) = cur {
            let eidx = match self.next_by(tl, Some(tidx), close) {
                Some((e, _)) => e - 1,
                // `tlist._groupable_tokens[-1]`: without the opening/closing bracket for Parenthesis/SquareBrackets.
                None => {
                    let len = self.kids(tl).len();
                    if self.isa_any(tl, &[Cls::Parenthesis, Cls::SquareBrackets]) {
                        len - 2
                    } else {
                        len - 1
                    }
                }
            };
            self.group_tokens(tl, Cls::Where, tidx, eidx, false);
            cur = self.next_by(tl, Some(tidx), open);
        }
    }

    /// `group_identifier` (`@recurse(sql.Identifier)`): exactly `String.Symbol`/`Name`.
    fn group_identifier(&mut self, tl: Id) {
        let ident = |t: &Tree, id: Id| matches!(t.tt(id), Some(Tt::StrSymbol | Tt::Name));
        let mut cur = self.next_by(tl, None, ident);
        while let Some((tidx, _)) = cur {
            self.group_tokens(tl, Cls::Identifier, tidx, tidx, false);
            cur = self.next_by(tl, Some(tidx), ident);
        }
    }

    /// `group_order` (`@recurse(sql.Identifier)`).
    fn group_order(&mut self, tl: Id) {
        let order = |t: &Tree, id: Id| t.tt(id) == Some(Tt::Order);
        let mut cur = self.next_by(tl, None, order);
        while let Some((mut tidx, _)) = cur {
            if let Some((pidx, prev)) = self.token_prev(tl, tidx, true, false)
                && (self.isa(prev, Cls::Identifier) || self.tt(prev).is_some_and(Tt::is_number))
            {
                self.group_tokens(tl, Cls::Identifier, pidx, tidx, false);
                tidx = pidx;
            }
            cur = self.next_by(tl, Some(tidx), order);
        }
    }

    /// `group_aliased` (`@recurse()`).
    fn group_aliased(&mut self, tl: Id) {
        let alias = |t: &Tree, id: Id| {
            t.isa_any(
                id,
                &[
                    Cls::Parenthesis,
                    Cls::Function,
                    Cls::Case,
                    Cls::Identifier,
                    Cls::Operation,
                    Cls::Comparison,
                ],
            ) || t.tt(id).is_some_and(Tt::is_number)
        };
        let mut cur = self.next_by(tl, None, alias);
        while let Some((tidx, _)) = cur {
            if let Some((nidx, next)) = self.token_next(tl, tidx, true, false)
                && self.isa(next, Cls::Identifier)
            {
                self.group_tokens(tl, Cls::Identifier, tidx, nidx, true);
            }
            cur = self.next_by(tl, Some(tidx), alias);
        }
    }

    /// `align_comments` (`@recurse()`): comments are attached to the previous group (`group_tokens(sql.TokenList, ...,
    /// extend=True)` extends any group).
    fn align_comments(&mut self, tl: Id) {
        let comment = |t: &Tree, id: Id| t.isa(id, Cls::Comment);
        let mut cur = self.next_by(tl, None, comment);
        while let Some((mut tidx, _)) = cur {
            if let Some((pidx, prev)) = self.token_prev(tl, tidx, true, false)
                && self.is_group(prev)
            {
                self.group_tokens(tl, Cls::TokenList, pidx, tidx, true);
                tidx = pidx;
            }
            cur = self.next_by(tl, Some(tidx), comment);
        }
    }

    /// `group_values` (statement level only).
    fn group_values(&mut self, tl: Id) {
        let mut cur = self.next_by(tl, None, |t, id| t.matches(id, Tt::Keyword, &["VALUES"]));
        let start = cur.map(|c| c.0);
        let mut end = None;
        while let Some((tidx, tok)) = cur {
            if self.isa(tok, Cls::Parenthesis) {
                end = Some(tidx);
            }
            cur = self.token_next(tl, tidx, true, false);
        }
        if let (Some(start), Some(end)) = (start, end) {
            self.group_tokens(tl, Cls::Values, start, end, true);
        }
    }

    /// `StripCommentsFilter.process(stmt)`: sublists first, then `_process`.
    fn strip_comments(&mut self, tl: Id) {
        for s in self.sublists(tl) {
            self.strip_comments(s);
        }
        let comment =
            |t: &Tree, id: Id| t.isa(id, Cls::Comment) || t.tt(id).is_some_and(Tt::is_comment);
        let hint =
            |tt: Option<Tt>| matches!(tt, Some(Tt::CommentMultiHint | Tt::CommentSingleHint));
        let mut cur = self.next_by(tl, None, comment);
        while let Some((tidx, tok)) = cur {
            let is_hint = hint(self.tt(tok))
                || (self.isa(tok, Cls::Comment)
                    && self.kids(tok).first().is_some_and(|&f| hint(self.tt(f))));
            if is_hint {
                cur = self.next_by(tl, Some(tidx), comment);
                continue;
            }
            let prev = self.token_prev(tl, tidx, false, false).map(|p| p.1);
            let next = self.token_next(tl, tidx, false, false).map(|n| n.1);
            let open = |id: Id| self.matches(id, Tt::Punct, &["("]);
            let close = |id: Id| self.matches(id, Tt::Punct, &[")"]);
            let remove = match (prev, next) {
                (Some(p), Some(n)) => self.is_ws(p) || open(p) || self.is_ws(n) || close(n),
                _ => true,
            };
            let insert = prev.is_some_and(|p| !open(p));
            let (tt, value) = insert_token(&self.n[tok].value);
            let next_idx = if remove {
                let mut at = tidx;
                if insert {
                    let ws = self.leaf(tt, value);
                    self.n[tl].kids.insert(tidx, ws);
                    at += 1;
                }
                self.n[tl].kids.remove(at);
                tidx.checked_sub(1)
            } else {
                let ws = self.leaf(tt, value);
                self.n[tl].kids[tidx] = ws;
                Some(tidx)
            };
            cur = self.next_by(tl, next_idx, comment);
        }
    }
}

/// `StripCommentsFilter._get_insert_token`: `re.search(r'([\r\n]+) *$', value)` -> `Newline` with those newlines,
/// otherwise one space. `$` also matches before the last `\n`.
fn insert_token(value: &str) -> (Tt, String) {
    let cs: Vec<char> = value.chars().collect();
    let n = cs.len();
    for i in 0..n {
        if !matches!(cs[i], '\r' | '\n') {
            continue;
        }
        let r = run(&cs, i, |c| c == '\r' || c == '\n');
        let q = run(&cs, r, |c| c == ' ');
        if q == n || (q + 1 == n && cs[q] == '\n') {
            return (Tt::Newline, cs[i..r].iter().collect());
        }
    }
    (Tt::Whitespace, " ".to_owned())
}

/// `SerializerUnicode.process`: `utils.split_unquoted_newlines` and then `rstrip()` per line, joined with `\n`.
fn serialize(text: &str) -> String {
    let cs: Vec<char> = text.chars().collect();
    let mut lines: Vec<String> = vec![String::new()];
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if c == '\r' || c == '\n' {
            i += if c == '\r' && is(&cs, i + 1, '\n') {
                2
            } else {
                1
            };
            lines.push(String::new());
            continue;
        }
        let end = if c == '\'' || c == '"' {
            // `"(?:[^"\\]|\\.)*"` / `'(?:[^'\\]|\\.)*'`; on failure -> that quote is ordinary text (between matches).
            let mut j = i + 1;
            loop {
                match cs.get(j) {
                    None => break i + 1,
                    Some(&x) if x == c => break j + 1,
                    Some('\\') => {
                        if cs.get(j + 1).is_some_and(|&y| y != '\n') {
                            j += 2;
                        } else {
                            break i + 1;
                        }
                    }
                    Some(_) => j += 1,
                }
            }
        } else {
            run(&cs, i, |x| !matches!(x, '\r' | '\n' | '\'' | '"'))
        };
        if let Some(line) = lines.last_mut() {
            line.extend(&cs[i..end]);
        }
        i = end;
    }
    lines
        .iter()
        .map(|l| l.trim_end_matches(is_py_space))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value as Json, json};

    fn cls_name(c: Cls) -> &'static str {
        match c {
            Cls::Statement => "Statement",
            Cls::TokenList => "TokenList",
            Cls::Identifier => "Identifier",
            Cls::IdentifierList => "IdentifierList",
            Cls::TypedLiteral => "TypedLiteral",
            Cls::Parenthesis => "Parenthesis",
            Cls::SquareBrackets => "SquareBrackets",
            Cls::Assignment => "Assignment",
            Cls::If => "If",
            Cls::For => "For",
            Cls::Comparison => "Comparison",
            Cls::Comment => "Comment",
            Cls::Where => "Where",
            Cls::Over => "Over",
            Cls::Case => "Case",
            Cls::Function => "Function",
            Cls::Begin => "Begin",
            Cls::Operation => "Operation",
            Cls::Values => "Values",
        }
    }

    /// `dump(tok)` of the corpus generator.
    fn dump(t: &Tree, id: Id) -> Json {
        let node = &t.n[id];
        match (node.cls, node.tt) {
            (Some(c), _) => json!([
                cls_name(c),
                node.kids.iter().map(|&k| dump(t, k)).collect::<Vec<_>>()
            ]),
            (None, Some(tt)) => json!([tt.path(), node.value]),
            (None, None) => json!(null),
        }
    }

    /// The tree after grouping, per statement (null on `SQLParseError`).
    fn trees(s: &str) -> Json {
        let mut out = Vec::new();
        for stmt in split_statements(lower_keywords(tokenize(s))) {
            let mut tree = Tree::statement(stmt);
            if tree.group().is_err() {
                return Json::Null;
            }
            out.push(dump(&tree, ROOT));
        }
        Json::Array(out)
    }

    fn format_json(s: &str) -> Json {
        match format(s) {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"exc": "SQLParseError", "str": e.0}),
        }
    }

    fn sanitize_json(s: &str) -> Json {
        match sanitize_column(s) {
            Ok(v) => json!({"ok": v}),
            Err(e) if e.exc == ExcType::DataError && e.pending_message.is_some() => {
                json!({"exc": "Throw", "cls": "DataError", "str": e.message})
            }
            Err(e) => match e.message.strip_prefix("SQLParseError: ") {
                Some(m) if e.exc == ExcType::Exception => json!({"exc": "SQLParseError", "str": m}),
                _ => json!({"exc": e.exc.name(), "str": e.message}),
            },
        }
    }

    /// Golden corpus of `oracle/scripts/gen_sqlparse_corpus.py` (sqlparse 0.6.0, Python 3.14): grouping tree, `format`
    /// output, and `_sanitize_column` result are exactly the same.
    #[test]
    fn sqlparse_corpus_matches_oracle() {
        let corpus = include_str!("../tests/data/sqlparse_corpus.jsonl");
        let mut rows = 0;
        let mut diff = Vec::new();
        for line in corpus.lines() {
            let row: Json = serde_json::from_str(line).expect("JSON corpus line");
            if row["kind"] == "meta" {
                assert_eq!(row["sqlparse"], "0.6.0");
                continue;
            }
            rows += 1;
            let s = row["s"].as_str().expect("s");
            for (what, got, want) in [
                ("tree", trees(s), &row["tree"]),
                ("f", format_json(s), &row["f"]),
                ("san", sanitize_json(s), &row["san"]),
            ] {
                if &got != want {
                    diff.push(format!("{what} {s:?}\n  karat {got}\n  oracle {want}"));
                }
            }
        }
        assert!(rows > 4000, "corpus too small: {rows}");
        assert!(
            diff.is_empty(),
            "{} of {rows} lines differ:\n{}",
            diff.len(),
            diff.iter().take(25).cloned().collect::<Vec<_>>().join("\n")
        );
    }

    #[test]
    fn sanitize_column_dnr_cases() {
        // `Category` is not a sqlparse keyword (Name, not lowered); `User` is a keyword (`USER`).
        assert_eq!(
            sanitize_column("Category").ok().as_deref(),
            Some("Category")
        );
        assert_eq!(sanitize_column("User").ok().as_deref(), Some("user"));
        assert_eq!(
            sanitize_column("category # x").ok().as_deref(),
            Some("category")
        );
        assert_eq!(
            sanitize_column("ifnull(a,b)").ok().as_deref(),
            Some("ifnull(a,b)")
        );
        let e = sanitize_column("a,b").expect_err("DataError");
        assert_eq!(
            (e.exc, e.message.as_str()),
            (ExcType::DataError, "Invalid field name a,b")
        );
        let e = sanitize_column("IFNULL(a)").expect_err("DataError");
        assert_eq!(e.message, "Invalid field name IFNULL(a)");
        let e = sanitize_column("ifnull(a) or b").expect_err("DataError");
        assert_eq!(e.message, "Invalid field name ifnull(a) or b");
    }

    #[test]
    fn grouping_limit() {
        let deep = format!("{}a{}", "(".repeat(102), ")".repeat(102));
        assert_eq!(
            format(&deep),
            Err(SqlParseError(
                "Maximum grouping depth exceeded (100).".into()
            ))
        );
    }
}
