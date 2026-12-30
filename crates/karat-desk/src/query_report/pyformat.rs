//! MySQLdb's `query % args` (`cursors.py:_mogrify`) for Query Report SQL, with bound values (NFR-1, DEV-81).
//!
//! The format rules follow Python's bytes `%` operator. Each `%(name)s` becomes `?` and
//! its value a parameter, so places that do not accept a parameter must be recognized first:
//! 1. [`format`] runs the Python formatting: `%%`, keys, flags, and the same errors, in order;
//! 2. [`Scan`] reads the result like the MariaDB lexer (quotes, backticks, comments) and writes SQL with `?`.
//!    Placeholders in comments are dropped; one that does not stand alone as a value is rejected;
//! 3. [`Clauses`] follows the clauses per bracket depth: an integer that stands alone in `ORDER BY`/`GROUP BY`
//!    is rejected, and `LIMIT` only accepts integers.

use karat_core::limits::QUERY_PARTS;
use karat_core::{ExcType, Value};
use karat_db::query::py;
use karat_doc::pyval;
use serde_json::Value as Json;

/// SQL ready to run with its `?` values.
#[derive(Debug, Clone, PartialEq)]
pub struct Bound {
    pub sql: String,
    pub params: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FormatError {
    /// A Python error from `query % args`.
    Python(ExcType, String),
    /// A MariaDB syntax error (1064) that a parameterized statement would not raise: the message part
    /// `near '..' at line n`.
    Syntax { near: String, line: usize },
    /// DEV-81: a placeholder that cannot become a parameter; a message for the report author.
    Rejected(String),
}

type Result<T> = std::result::Result<T, FormatError>;

/// `ER_PARSE_ERROR`: `near '%-.80s' at line %d`.
const NEAR_CHARS: usize = 80;

/// One `%(name)s` (or `%s`) and its value. A dict value only comes from `%r` or `%a` without a key, with all the
/// filters as the argument ([`check_literal`] rejects a dict inside the filters).
#[derive(Debug, Clone, Copy)]
struct Arg<'a> {
    /// The placeholder text in the query.
    text: &'a str,
    value: &'a Json,
    /// Precision, `%r`, `%a`: the result is not a whole literal.
    partial: bool,
}

impl Arg<'_> {
    /// `%r` or `%a` without a key: a `%` that someone forgot to double (`10% regular`).
    fn unescaped(&self) -> Option<FormatError> {
        matches!(self.value, Json::Object(_)).then(|| {
            FormatError::Rejected(format!(
                "\"{}\" in the report query is read as a placeholder: write %% for a literal percent sign.",
                self.text
            ))
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Piece {
    Char(char),
    Arg(usize),
}

/// `cursor.execute(query, filters)`: `query` after `strip` and the replacement of `ifnull`; `filters` is a dict or
/// positional arguments.
pub fn bind(query: &str, filters: &Json) -> Result<Bound> {
    let single;
    let args = match filters {
        Json::Object(m) => {
            m.values().try_for_each(check_literal)?;
            Args::Named(filters, m)
        }
        Json::Array(a) => {
            a.iter().try_for_each(check_literal)?;
            Args::Positional(a)
        }
        // `Database.sql`: `values = (values,)`.
        other => {
            single = [other.clone()];
            Args::Positional(&single)
        }
    };
    let (pieces, found) = format(query, &args)?;
    Scan::new(&pieces, &found).run()
}

/// `Connection.literal`: a dict has no literal, also inside a list.
fn check_literal(v: &Json) -> Result<()> {
    match v {
        Json::Object(_) => Err(FormatError::Python(
            ExcType::TypeError,
            "dict can not be used as parameter".into(),
        )),
        Json::Array(a) => a.iter().try_for_each(check_literal),
        _ => Ok(()),
    }
}

enum Args<'a> {
    /// Filters as a dict, whole and its contents.
    Named(&'a Json, &'a serde_json::Map<String, Json>),
    Positional(&'a [Json]),
}

/// `_mogrify` wraps a `TypeError` from `%` in `ProgrammingError`, but not `KeyError` and `ValueError`.
fn type_error<T>(message: impl Into<String>) -> Result<T> {
    Err(FormatError::Python(
        ExcType::ProgrammingError,
        message.into(),
    ))
}

const NOT_ENOUGH: &str = "not enough arguments for format string";

fn value_error<T>(message: impl Into<String>) -> Result<T> {
    Err(FormatError::Python(ExcType::ValueError, message.into()))
}

/// `Objects/bytesobject.c:_PyBytes_FormatEx` for arguments that are all `bytes`.
fn format<'a>(query: &'a str, args: &Args<'a>) -> Result<(Vec<Piece>, Vec<Arg<'a>>)> {
    let bytes = query.as_bytes();
    let at = |i: usize| bytes.get(i).copied();
    let mut pieces = Vec::with_capacity(query.len());
    let mut found: Vec<Arg<'a>> = Vec::new();
    let mut next = 0;
    let mut i = 0;
    while let Some(c) = query.get(i..).and_then(|rest| rest.chars().next()) {
        if c != '%' {
            pieces.push(Piece::Char(c));
            i += c.len_utf8();
            continue;
        }
        let start = i;
        i += 1;
        if at(i) == Some(b'%') {
            pieces.push(Piece::Char('%'));
            i += 1;
            continue;
        }
        let mut keyed = None;
        if at(i) == Some(b'(') {
            let Args::Named(_, map) = args else {
                return type_error("format requires a mapping");
            };
            i += 1;
            let key = i;
            let mut depth = 1;
            while depth > 0 {
                match at(i) {
                    Some(b')') => depth -= 1,
                    Some(b'(') => depth += 1,
                    Some(_) => {}
                    None => return value_error("incomplete format key"),
                }
                i += 1;
            }
            let key = query.get(key..i - 1).unwrap_or_default();
            let Some(v) = map.get(key) else {
                return Err(FormatError::Python(ExcType::KeyError, bytes_repr(key)));
            };
            keyed = Some(v);
        }
        // `getnextarg`: without a key on a dict, the argument is the dict itself. Any placeholder, also one with a key,
        // uses it up.
        let arg = match (keyed, args) {
            (Some(v), _) => Some(v),
            (None, Args::Named(filters, _)) => (next == 0).then_some(*filters),
            (None, Args::Positional(list)) => list.get(next),
        };
        next += 1;
        let no_int = if arg.is_some() {
            "* wants int"
        } else {
            NOT_ENOUGH
        };
        while matches!(at(i), Some(b'-' | b'+' | b' ' | b'#' | b'0')) {
            i += 1;
        }
        let mut partial = false;
        let digits = |i: &mut usize| {
            while at(*i).is_some_and(|c| c.is_ascii_digit()) {
                *i += 1;
            }
        };
        if at(i) == Some(b'*') {
            return type_error(no_int);
        }
        digits(&mut i);
        if at(i) == Some(b'.') {
            partial = true;
            i += 1;
            if at(i) == Some(b'*') {
                return type_error(no_int);
            }
            digits(&mut i);
        }
        if matches!(at(i), Some(b'h' | b'l' | b'L')) {
            i += 1;
        }
        let Some(kind) = query.get(i..).and_then(|rest| rest.chars().next()) else {
            return value_error("incomplete format");
        };
        let Some(value) = arg else {
            return type_error(NOT_ENOUGH);
        };
        let dict = matches!(value, Json::Object(_));
        let kind_of = if dict { "dict" } else { "bytes" };
        match kind {
            's' | 'b' if dict => {
                return type_error(
                    "%b requires a bytes-like object, or an object that implements __bytes__, not 'dict'",
                );
            }
            's' | 'b' | 'r' | 'a' => {}
            'd' | 'i' | 'u' => {
                return type_error(format!(
                    "%{kind} format: a real number is required, not {kind_of}"
                ));
            }
            'o' | 'x' | 'X' => {
                return type_error(format!(
                    "%{kind} format: an integer is required, not {kind_of}"
                ));
            }
            'e' | 'E' | 'f' | 'F' | 'g' | 'G' => {
                return type_error(format!("float argument required, not {kind_of}"));
            }
            'c' => {
                return type_error(format!(
                    "%c requires an integer in range(256) or a single byte, not {kind_of}"
                ));
            }
            other => {
                return value_error(format!(
                    "unsupported format character '{other}' (0x{:x}) at index {i}",
                    other as u32
                ));
            }
        }
        i += 1;
        pieces.push(Piece::Arg(found.len()));
        found.push(Arg {
            text: query.get(start..i).unwrap_or_default(),
            value,
            partial: partial || matches!(kind, 'r' | 'a'),
        });
    }
    if let Args::Positional(list) = args
        && next < list.len()
    {
        return type_error("not all arguments converted during bytes formatting");
    }
    Ok((pieces, found))
}

/// `repr(key.encode())`.
fn bytes_repr(key: &str) -> String {
    let quote = if key.contains('\'') && !key.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = format!("b{quote}");
    for b in key.bytes() {
        match b {
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            b'\\' => out.push_str("\\\\"),
            _ if char::from(b) == quote => {
                out.push('\\');
                out.push(quote);
            }
            0x20..=0x7e => out.push(char::from(b)),
            _ => out.push_str(&format!("\\x{b:02x}")),
        }
    }
    out.push(quote);
    out
}

/// `if values or ''` in `Syntax error in query:\n{query} {values}` (`Database.sql`).
pub fn values_text(filters: &Json) -> String {
    match filters {
        Json::Object(_) | Json::Array(_) if !py::truthy(filters) => String::new(),
        Json::Object(_) | Json::Array(_) => py::repr(filters),
        other => format!("({},)", py::repr(other)),
    }
}

/// An SQL reader that follows the MariaDB lexer rules (default `sql_mode`: `"` quotes text, `\` escapes).
struct Scan<'a> {
    pieces: &'a [Piece],
    args: &'a [Arg<'a>],
    i: usize,
    out: String,
    params: Vec<Value>,
    clauses: Clauses,
    /// Inside `/*! ... */`, which is executed as code.
    executable: bool,
}

impl<'a> Scan<'a> {
    fn new(pieces: &'a [Piece], args: &'a [Arg<'a>]) -> Self {
        Self {
            pieces,
            args,
            i: 0,
            out: String::with_capacity(pieces.len()),
            params: Vec::new(),
            clauses: Clauses::default(),
            executable: false,
        }
    }

    fn char_at(&self, i: usize) -> Option<char> {
        match self.pieces.get(i) {
            Some(Piece::Char(c)) => Some(*c),
            _ => None,
        }
    }

    fn starts(&self, text: &str) -> bool {
        text.chars()
            .enumerate()
            .all(|(k, c)| self.char_at(self.i + k) == Some(c))
    }

    /// Copies `n` characters as they are.
    fn copy(&mut self, n: usize) {
        for _ in 0..n {
            if let Some(c) = self.char_at(self.i) {
                self.out.push(c);
            }
            self.i += 1;
        }
    }

    fn run(mut self) -> Result<Bound> {
        while let Some(piece) = self.pieces.get(self.i).copied() {
            let c = match piece {
                Piece::Arg(n) => {
                    self.placeholder(n)?;
                    continue;
                }
                Piece::Char(c) => c,
            };
            match c {
                '\'' | '"' | '`' => {
                    self.quoted(c)?;
                    self.clauses.other();
                }
                '#' => self.comment("\n"),
                // `--` is a comment only if a space, a control character, or the end of the text follows.
                '-' if self.starts("--")
                    && (self.i + 2 >= self.pieces.len()
                        || self
                            .char_at(self.i + 2)
                            .is_some_and(|c| c.is_whitespace() || c.is_control())) =>
                {
                    self.comment("\n");
                }
                '/' if self.starts("/*!") => self.open_executable(3),
                '/' if self.starts("/*M!") => self.open_executable(4),
                '/' if self.starts("/*") => {
                    self.copy(2);
                    self.comment("*/");
                }
                '*' if self.executable && self.starts("*/") => {
                    self.copy(2);
                    self.executable = false;
                }
                '?' => return Err(self.syntax_error()),
                c if c.is_whitespace() => self.copy(1),
                c if is_word(c) => {
                    let qualified = self.i > 0
                        && self
                            .char_at(self.i - 1)
                            .is_some_and(|p| p == '.' || p == '@');
                    let from = self.out.len();
                    while self.char_at(self.i).is_some_and(is_word) {
                        self.copy(1);
                    }
                    let word = self.out.get(from..).unwrap_or_default().to_uppercase();
                    let step = if qualified {
                        self.clauses.other();
                        None
                    } else {
                        self.clauses.word(&word)
                    };
                    self.reject_position(step)?;
                }
                c => {
                    self.copy(1);
                    let step = self.clauses.punct(c);
                    self.reject_position(step)?;
                }
            }
        }
        let step = self.clauses.end();
        self.reject_position(step)?;
        Ok(Bound {
            sql: self.out,
            params: self.params,
        })
    }

    fn open_executable(&mut self, n: usize) {
        self.copy(n);
        // Version number (`/*!50000`).
        while self.char_at(self.i).is_some_and(|c| c.is_ascii_digit()) {
            self.copy(1);
        }
        self.executable = true;
    }

    /// A comment up to `end`. Placeholders inside it are dropped: the server does not read their values.
    fn comment(&mut self, end: &str) {
        while self.i < self.pieces.len() {
            if self.starts(end) {
                self.copy(end.chars().count());
                return;
            }
            if self.char_at(self.i).is_none() {
                // A space, so that the characters on both sides do not join into `*/`.
                self.out.push(' ');
                self.i += 1;
            } else {
                self.copy(1);
            }
        }
    }

    fn quoted(&mut self, quote: char) -> Result<()> {
        self.copy(1);
        while let Some(piece) = self.pieces.get(self.i).copied() {
            match piece {
                Piece::Arg(n) => return Err(self.reject_quoted(n)),
                Piece::Char('\\') if quote != '`' => {
                    self.copy(1);
                    if self.char_at(self.i).is_some() {
                        self.copy(1);
                    }
                }
                Piece::Char(c) if c == quote => {
                    self.copy(1);
                    if self.char_at(self.i) != Some(quote) {
                        return Ok(());
                    }
                    self.copy(1);
                }
                Piece::Char(_) => self.copy(1),
            }
        }
        Ok(())
    }

    fn placeholder(&mut self, n: usize) -> Result<()> {
        let Some(arg) = self.args.get(n).copied() else {
            return Ok(());
        };
        if let Some(e) = arg.unescaped() {
            return Err(e);
        }
        if self.executable {
            return Err(self.reject_quoted(n));
        }
        if arg.partial {
            return Err(FormatError::Rejected(format!(
                "Placeholder {} in the report query cannot be bound as a parameter: use a plain %(name)s placeholder.",
                arg.text
            )));
        }
        if !self.clauses.value(n, arg.value) {
            return Err(self.syntax_error());
        }
        // Checked before the SQL text is built (K-M6-36, DEV-83): the client decides the length of the list.
        if !fits(arg.value, &mut (QUERY_PARTS - self.params.len())) {
            return Err(FormatError::Rejected(format!(
                "Placeholder {} makes the report query exceed {QUERY_PARTS} values: use a shorter list in the filter.",
                arg.text
            )));
        }
        self.i += 1;
        push_value(arg.value, &mut self.out, &mut self.params);
        if self.pieces.get(self.i).is_some_and(|p| {
            matches!(p, Piece::Arg(_)) || matches!(p, Piece::Char(c) if is_word(*c))
        }) {
            self.out.push(' ');
        }
        Ok(())
    }

    fn reject_quoted(&self, n: usize) -> FormatError {
        let arg = self.args.get(n);
        if let Some(e) = arg.and_then(Arg::unescaped) {
            return e;
        }
        let text = arg.map_or("", |a| a.text);
        FormatError::Rejected(format!(
            "Placeholder {text} in the report query does not stand alone as a value. Values are bound as parameters: \
             write it without quotes, and for LIKE write concat('%%', {text}, '%%')."
        ))
    }

    fn reject_position(&self, step: Option<usize>) -> Result<()> {
        let Some(arg) = step.and_then(|n| self.args.get(n)) else {
            return Ok(());
        };
        Err(FormatError::Rejected(format!(
            "Placeholder {} in the report query is a column number in ORDER BY or GROUP BY. Values are bound as \
             parameters and cannot select a column: write the column name in the query.",
            arg.text
        )))
    }

    /// 1064 at the current piece, with the rest of the query as MySQLdb sends it.
    fn syntax_error(&self) -> FormatError {
        let done = self.pieces.get(..self.i).unwrap_or_default();
        let line = 1 + done.iter().filter(|p| **p == Piece::Char('\n')).count();
        let mut near = String::new();
        for p in self
            .pieces
            .get(self.i..)
            .unwrap_or_default()
            .iter()
            .take(NEAR_CHARS)
        {
            if near.len() >= NEAR_CHARS * 4 {
                break;
            }
            match p {
                Piece::Char(c) => near.push(*c),
                Piece::Arg(n) => {
                    if let Some(arg) = self.args.get(*n) {
                        push_literal(arg.value, &mut near);
                    }
                }
            }
        }
        FormatError::Syntax {
            near: near.chars().take(NEAR_CHARS).collect(),
            line,
        }
    }
}

/// `v` still fits in `left` parameters; stops as soon as it does not.
fn fits(v: &Json, left: &mut usize) -> bool {
    match v {
        Json::Array(items) => items.iter().all(|v| fits(v, left)),
        _ => {
            let ok = *left > 0;
            *left = left.saturating_sub(1);
            ok
        }
    }
}

/// The start of the MySQLdb literal for the 1064 message: each item gives at least one character, so the
/// first [`NEAR_CHARS`] items are enough.
fn push_literal(v: &Json, out: &mut String) {
    match v {
        Json::Array(items) => {
            out.push('(');
            for (k, item) in items.iter().take(NEAR_CHARS).enumerate() {
                if k > 0 {
                    out.push(',');
                }
                if out.len() >= NEAR_CHARS * 4 {
                    return;
                }
                push_literal(item, out);
            }
            out.push(')');
        }
        // MySQLdb's `repr` of a dict: keys and literals are `bytes`.
        Json::Object(m) => {
            out.push('{');
            for (k, (key, item)) in m.iter().take(NEAR_CHARS).enumerate() {
                if k > 0 {
                    out.push_str(", ");
                }
                if out.len() >= NEAR_CHARS * 4 {
                    return;
                }
                let mut literal = String::new();
                push_literal(item, &mut literal);
                out.push_str(&bytes_repr(key));
                out.push_str(": ");
                out.push_str(&bytes_repr(&literal));
            }
            out.push('}');
        }
        v => {
            let (mut sql, mut params) = (String::new(), Vec::new());
            push_value(v, &mut sql, &mut params);
            out.push_str(&karat_db::query::exec::mogrify(&sql, &params));
        }
    }
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '$' || !c.is_ascii()
}

/// `Connection.literal` as parameters: a list becomes `(?, ?)`.
fn push_value(v: &Json, sql: &mut String, params: &mut Vec<Value>) {
    match v {
        Json::Array(items) => {
            sql.push('(');
            for (k, item) in items.iter().enumerate() {
                if k > 0 {
                    sql.push_str(", ");
                }
                push_value(item, sql, params);
            }
            sql.push(')');
        }
        Json::Bool(b) => {
            sql.push('?');
            params.push(Value::Int(i64::from(*b)));
        }
        other => {
            sql.push('?');
            params.push(pyval::from_json(other));
        }
    }
}

/// The words that end an `ORDER BY`/`GROUP BY` item (all are MariaDB reserved words, except `OFFSET`).
const CLAUSE_WORDS: &[&str] = &[
    "ORDER",
    "HAVING",
    "LIMIT",
    "OFFSET",
    "FETCH",
    "WITH",
    "WINDOW",
    "UNION",
    "EXCEPT",
    "INTERSECT",
    "INTO",
    "FOR",
    "LOCK",
    "PROCEDURE",
    "ROWS",
    "RANGE",
    "SEPARATOR",
];

/// The clause at one bracket depth.
#[derive(Debug, Default, Clone)]
struct Frame {
    /// In `ORDER BY`/`GROUP BY`.
    by: bool,
    /// The start of an item.
    start: bool,
    /// An integer placeholder that is the only content of the item so far.
    alone: Option<usize>,
    limit: bool,
    /// This bracket wraps one item (`ORDER BY (1)`).
    item: bool,
    /// A window specification: an integer really is a constant there.
    window: bool,
    window_list: bool,
    previous: String,
}

#[derive(Debug, Default)]
struct Clauses {
    stack: Vec<Frame>,
    top: Frame,
}

impl Clauses {
    /// An SQL word. Returns the placeholder that turned out to stand alone.
    fn word(&mut self, word: &str) -> Option<usize> {
        let f = &mut self.top;
        let ends = matches!(word, "ASC" | "DESC") || CLAUSE_WORDS.contains(&word);
        let alone = f.alone.take().filter(|_| ends);
        f.start = false;
        match word {
            "BY" if matches!(f.previous.as_str(), "ORDER" | "GROUP") && !f.window => {
                f.by = true;
                f.start = true;
                f.limit = false;
            }
            "LIMIT" => {
                f.by = false;
                f.limit = true;
            }
            // Not a reserved word: a clause only when it follows `ORDER BY` or `LIMIT`.
            "OFFSET" => {
                f.limit |= f.by;
                f.by = false;
            }
            "WINDOW" => {
                f.by = false;
                f.window_list = true;
            }
            "SELECT" => {
                f.by = false;
                f.limit = false;
            }
            w if CLAUSE_WORDS.contains(&w) => {
                f.by = false;
                f.limit = false;
            }
            _ => {}
        }
        word.clone_into(&mut f.previous);
        alone
    }

    fn punct(&mut self, c: char) -> Option<usize> {
        let f = &mut self.top;
        let previous = std::mem::take(&mut f.previous);
        match c {
            '(' => {
                let item = f.by && f.start;
                let window = previous == "OVER" || f.window_list;
                f.alone = None;
                f.start = false;
                let inner = Frame {
                    by: item,
                    start: item,
                    item,
                    window,
                    ..Frame::default()
                };
                self.stack.push(std::mem::replace(&mut self.top, inner));
                None
            }
            ')' => {
                let closed = std::mem::replace(&mut self.top, self.stack.pop().unwrap_or_default());
                if closed.item {
                    self.top.alone = closed.alone;
                    return None;
                }
                closed.alone
            }
            ',' => {
                let alone = f.alone.take();
                if f.item {
                    // `ORDER BY (a, b)`: a row value, not a column number.
                    f.by = false;
                    return None;
                }
                f.start = f.by;
                alone
            }
            ';' => f.alone.take(),
            '+' | '-' if f.start => None,
            _ => {
                self.other();
                None
            }
        }
    }

    /// A token that turns the current item into an expression.
    fn other(&mut self) {
        self.top.alone = None;
        self.top.start = false;
        self.top.previous.clear();
    }

    /// Placeholder `n`. False: its value is not valid in `LIMIT`.
    fn value(&mut self, n: usize, value: &Json) -> bool {
        let f = &mut self.top;
        let integer = matches!(value, Json::Bool(_))
            || matches!(value, Json::Number(x) if x.is_i64() || x.is_u64());
        let position = f.by && f.start && integer;
        self.other();
        if position {
            self.top.alone = Some(n);
        }
        !self.top.limit
            || matches!(value, Json::Bool(_))
            || matches!(value, Json::Number(x) if x.is_u64())
    }

    fn end(&mut self) -> Option<usize> {
        self.top
            .alone
            .take()
            .or_else(|| self.stack.iter_mut().rev().find_map(|f| f.alone.take()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sql(query: &str, filters: Json) -> (String, Vec<Json>) {
        let b = bind(query, &filters).unwrap_or_else(|e| panic!("{query}: {e:?}"));
        (b.sql, b.params.iter().map(Value::to_json).collect())
    }

    fn python(query: &str, filters: Json) -> String {
        match bind(query, &filters) {
            Err(FormatError::Python(exc, m)) => format!("{}: {m}", exc.name()),
            other => panic!("{query}: {other:?}"),
        }
    }

    fn rejected(query: &str, filters: Json) -> bool {
        match bind(query, &filters) {
            Ok(_) => false,
            Err(FormatError::Rejected(_)) => true,
            other => panic!("{query}: {other:?}"),
        }
    }

    #[test]
    fn values_become_parameters() {
        assert_eq!(
            sql(
                "select 50 %% 7, %(a)s from t where b=%(b)s and c in %(c)s",
                json!({"a": "it's", "b": true, "c": [1, "2", [null]], "lebih": 1.5})
            ),
            (
                "select 50 % 7, ? from t where b=? and c in (?, ?, (?))".to_owned(),
                vec![json!("it's"), json!(1), json!(1), json!("2"), json!(null)]
            )
        );
        assert_eq!(sql("select %s, %-5s", json!([1, "a"])).0, "select ?, ?");
        assert_eq!(
            sql("select %s", json!(5)),
            ("select ?".into(), vec![json!(5)])
        );
        assert_eq!(
            sql("select %(a)sfrom t", json!({"a": 1})).0,
            "select ? from t"
        );
        assert_eq!(sql("select %(a(b))s", json!({"a(b)": 1})).0, "select ?");
    }

    #[test]
    fn python_errors_in_order() {
        let q = "select * from t where name like 'x%' and a = %(a)s";
        assert_eq!(
            python(q, json!({"a": 1})),
            "ValueError: unsupported format character ''' (0x27) at index 35"
        );
        assert_eq!(
            python(q, json!({"a": {}})),
            "TypeError: dict can not be used as parameter"
        );
        // Without filters the argument is `[]`: the arguments run out before a wrong format character is reached.
        assert_eq!(
            python(q, json!([])),
            "ProgrammingError: not enough arguments for format string"
        );
        assert_eq!(
            python("%(x)s", json!([])),
            "ProgrammingError: format requires a mapping"
        );
        assert_eq!(python("%(x)s", json!({})), "KeyError: b'x'");
        assert_eq!(python("%(é')s", json!({})), "KeyError: b\"\\xc3\\xa9'\"");
        assert_eq!(
            python("%(x", json!({})),
            "ValueError: incomplete format key"
        );
        assert_eq!(python("a %", json!([])), "ValueError: incomplete format");
        assert_eq!(
            python("%s", json!([])),
            "ProgrammingError: not enough arguments for format string"
        );
        assert_eq!(
            python("select 1", json!(null)),
            "ProgrammingError: not all arguments converted during bytes formatting"
        );
        assert_eq!(
            python("%(x)d", json!({"x": 1})),
            "ProgrammingError: %d format: a real number is required, not bytes"
        );
        assert_eq!(
            python("%s", json!({"x": 1})),
            "ProgrammingError: %b requires a bytes-like object, or an object that implements __bytes__, not 'dict'"
        );
        // A format error wins over the DEV-81 rejection.
        assert_eq!(python("'%(x)s' %(y)s", json!({"x": 1})), "KeyError: b'y'");
    }

    /// A `%` that someone forgot to double: `% r` and `%a` without a key use all the filters; in a comment they are
    /// dropped; after another placeholder the arguments have run out. The expected values were checked with CPython
    /// `bytes % dict`.
    #[test]
    fn single_percent_over_dict() {
        let f = || json!({"x": 1});
        for (q, want) in [
            (
                "select 1 -- 10% regular\n, %(x)s",
                "select 1 -- 10 egular\n, ?",
            ),
            ("select 1 # 10% regular", "select 1 # 10 egular"),
            ("select 1 /* 5%abc */", "select 1 /* 5 bc */"),
        ] {
            assert_eq!(sql(q, f()).0, want);
        }
        assert_eq!(
            sql("select 1 -- 10% regular", json!({})),
            ("select 1 -- 10 egular".into(), vec![])
        );
        for q in [
            "select 10% rate",
            "select 'a' like '%rahasia'",
            "select \"5%.3a\"",
            "select 1 as `5%r`",
            "select 1 /*! + 5% r */",
        ] {
            match bind(q, &f()) {
                Err(FormatError::Rejected(m)) => assert!(m.contains("write %% for"), "{q}: {m}"),
                other => panic!("{q}: {other:?}"),
            }
        }
        for q in [
            "%(x)s -- 10% regular",
            "%(x)s like 'x%'",
            "%(x)s %d",
            "%(x)s %*r",
            "% r % r",
            "%r %s",
            "%a %(x)s %r",
        ] {
            assert_eq!(
                python(q, f()),
                "ProgrammingError: not enough arguments for format string",
                "{q}"
            );
        }
        assert_eq!(
            python("%*s", json!([])),
            "ProgrammingError: not enough arguments for format string"
        );
        assert_eq!(python("%*s", f()), "ProgrammingError: * wants int");
        assert_eq!(python("%(x)s 10%", f()), "ValueError: incomplete format");
    }

    /// DEV-81: the bounds of literals and comments follow the MariaDB lexer.
    #[test]
    fn quotes_and_comments() {
        let f = || json!({"x": 1});
        for q in ["select '%(x)s'", "select %(x).3s", "select %(x)r"] {
            assert!(rejected(q, f()), "{q}");
        }
        for (q, want) in [
            ("select 'it''s', %(x)s", "select 'it''s', ?"),
            ("select 'a\\'b', %(x)s", "select 'a\\'b', ?"),
            ("select 'a\\\\', %(x)s", "select 'a\\\\', ?"),
            ("select \"a'b\"\"c\", %(x)s", "select \"a'b\"\"c\", ?"),
            ("select 1 as `a'b``\\`, %(x)s", "select 1 as `a'b``\\`, ?"),
            ("select 1 -- it's\n, %(x)s", "select 1 -- it's\n, ?"),
            ("select 1 # it's\n, %(x)s", "select 1 # it's\n, ?"),
            ("select 1 /* it's */, %(x)s", "select 1 /* it's */, ?"),
            ("select 1 /*! + 1 */ + %(x)s", "select 1 /*! + 1 */ + ?"),
            ("select 1 /*! '*/' */, %(x)s", "select 1 /*! '*/' */, ?"),
            ("select 5 --%(x)s", "select 5 --?"),
            (
                "select 1 /* %(x)s *%(x)s/ */, %(x)s",
                "select 1 /*   * / */, ?",
            ),
            ("select 1 -- %(x)s", "select 1 --  "),
        ] {
            assert_eq!(sql(q, f()).0, want);
        }
    }

    /// A value in a comment is dropped together with its placeholder, so the number of `?` always equals the number of
    /// parameters, also if a comment contains a quote or a text contains a comment sign.
    #[test]
    fn placeholder_in_comment_is_dropped() {
        for (q, want, params) in [
            (
                "select %(a)s -- lama %(b)s\n, %(c)s",
                "select ? -- lama  \n, ?",
                &[1, 3][..],
            ),
            (
                "select %(a)s # lama %(b)s\n, %(c)s",
                "select ? # lama  \n, ?",
                &[1, 3],
            ),
            (
                "select %(a)s /* lama %(b)s */, %(c)s",
                "select ? /* lama   */, ?",
                &[1, 3],
            ),
            (
                "select %(a)s -- it's %(b)s\n, 'x' /* \"%(b)s */, %(c)s # `%(b)s",
                "select ? -- it's  \n, 'x' /* \"  */, ? # ` ",
                &[1, 3],
            ),
            (
                "select %(a)s /* baris 1 %(b)s\n -- %(b)s */, %(c)s",
                "select ? /* baris 1  \n --   */, ?",
                &[1, 3],
            ),
            (
                "select '-- a', %(a)s, '# b', %(b)s, '/* c', %(c)s, '*/'",
                "select '-- a', ?, '# b', ?, '/* c', ?, '*/'",
                &[1, 2, 3],
            ),
            (
                "select \"/* a\", %(a)s, `-- b`, %(b)s, 'it''s # c', %(c)s",
                "select \"/* a\", ?, `-- b`, ?, 'it''s # c', ?",
                &[1, 2, 3],
            ),
            // `--` without a space is not a comment.
            ("select 5--%(a)s, %(b)s", "select 5--?, ?", &[1, 2]),
        ] {
            let (got, bound) = sql(q, json!({"a": 1, "b": 2, "c": 3}));
            assert_eq!(got, want);
            assert_eq!(
                bound,
                params.iter().map(|n| json!(n)).collect::<Vec<_>>(),
                "{q}"
            );
        }
    }

    /// DEV-81: an integer that stands alone in `ORDER BY`/`GROUP BY` is rejected.
    #[test]
    fn column_numbers() {
        let f = |v: Json| json!({"x": v});
        for q in [
            "select a from t order by %(x)s",
            "select a from t order by %(x)s desc limit 5",
            "select a from t order by b, %(x)s ASC, c",
            "select a from t order by (%(x)s)",
            "select a from t order by ((%(x)s)) desc",
            "select a from t order by +%(x)s",
            "select a, count(*) from t group by %(x)s having count(*) > 1",
            "select a, count(*) from t group by a, %(x)s with rollup",
            "select group_concat(a order by %(x)s separator ',') from t",
            "select * from (select a from t order by %(x)s) as z",
            "select a from t group by lower(b), %(x)s order by a",
            "select a from t order by %(x)s;",
        ] {
            assert!(rejected(q, f(json!(1))), "{q}");
            assert!(rejected(q, f(json!(true))), "{q}");
            for v in [json!("1"), json!(1.5), json!(null)] {
                assert!(!rejected(q, f(v)), "{q}");
            }
        }
        for q in [
            "select a from t order by %(x)s + 1",
            "select a from t order by a = %(x)s desc",
            "select a from t order by field(a, %(x)s, 3)",
            "select a from t order by %(x)s is null",
            "select a from t order by (%(x)s, a)",
            "select a from t order by (select %(x)s)",
            "select a from t order by case when b = %(x)s then 1 else 2 end",
            "select sum(a) over (order by %(x)s) from t",
            "select sum(a) over w from t window w as (order by %(x)s)",
            "select a from t order by b limit %(x)s",
            "select a from t order by b limit 1, %(x)s",
            "select a from t group by b having c > %(x)s",
            "select a, %(x)s from t",
            "select `order`, t.group from t where a in (%(x)s)",
        ] {
            assert!(!rejected(q, f(json!(1))), "{q}");
        }
    }

    /// MariaDB's `LIMIT ?` accepts text; upstream's quoted literal gives 1064.
    #[test]
    fn limit_only_whole_numbers() {
        let near = |q: &str, v: Json| match bind(q, &json!({"x": v})) {
            Err(FormatError::Syntax { near, line }) => (near, line),
            other => panic!("{q}: {other:?}"),
        };
        assert_eq!(
            near("select a\nfrom t limit %(x)s", json!("10")),
            ("'10'".to_owned(), 2)
        );
        assert_eq!(
            near("select a limit 1 offset %(x)s -- z", json!(-1)).0,
            "-1 -- z"
        );
        assert_eq!(near("select a limit %(x)s, 5", json!(null)).0, "NULL, 5");
        assert_eq!(near("select a limit %(x)s", json!(1.5)).0, "1.5e0");
        assert_eq!(near("select a limit %(x)s", json!([1, "a"])).0, "(1,'a')");
        assert_eq!(
            sql("select a limit %(x)s", json!({"x": 10})).0,
            "select a limit ?"
        );
        assert_eq!(
            sql("select a from t where offset = %(x)s", json!({"x": "a"})).0,
            "select a from t where offset = ?"
        );
        assert_eq!(
            sql(
                "(select a limit %(x)s) union select %(y)s",
                json!({"x": 1, "y": "a"})
            )
            .0,
            "(select a limit ?) union select ?"
        );
    }

    /// K-M6-36: the number of parameters is checked before the SQL text is built, including lists that are used
    /// repeatedly.
    #[test]
    fn parameter_count_is_limited() {
        let list = |n: usize| json!({"x": vec![1; n], "y": [[1, 2], []]});
        let q = "select a from t where b in %(x)s";
        assert_eq!(
            bind(q, &list(QUERY_PARTS)).unwrap().params.len(),
            QUERY_PARTS
        );
        assert!(rejected(q, list(QUERY_PARTS + 1)));
        let twice = "select a from t where b in %(x)s or c in %(x)s";
        assert!(rejected(twice, list(40_000)));
        assert!(!rejected(twice, list(30_000)));
        let nested = "select a from t where b in %(x)s and c in %(y)s";
        assert!(!rejected(nested, list(QUERY_PARTS - 2)));
        assert!(rejected(nested, list(QUERY_PARTS - 1)));
        // The `near` text also stops at 80 characters.
        match bind("select a limit %(x)s", &list(200_000)) {
            Err(FormatError::Syntax { near, line: 1 }) => {
                assert_eq!(near, format!("({}1", "1,".repeat(39)));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn raw_question_mark() {
        let e = bind("select a\n from t where b = ? and c", &json!({}));
        assert_eq!(
            e,
            Err(FormatError::Syntax {
                near: "? and c".into(),
                line: 2
            })
        );
        let e = bind(
            "select ? like '% rahasia'",
            &json!({"a": "it's", "é": [1, null]}),
        );
        assert_eq!(
            e,
            Err(FormatError::Syntax {
                near: r#"? like '{b'a': b"'it\\'s'", b'\xc3\xa9': b'(1,NULL)'}ahasia'"#.into(),
                line: 1
            })
        );
        assert_eq!(sql("select '?' /* ? */", json!({})).0, "select '?' /* ? */");
        assert_eq!(values_text(&json!({})), "");
        assert_eq!(values_text(&json!({"a": 1})), "{'a': 1}");
        assert_eq!(values_text(&json!(null)), "(None,)");
    }
}
