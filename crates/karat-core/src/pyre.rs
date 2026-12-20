//! Port subset modul `re` CPython 3.14 (PSF-2.0, lihat `THIRD_PARTY_NOTICES.md` bagian CPython) untuk regex redirect
//! website (`website/path_resolver.py:resolve_redirect`, `website/doctype/website_settings/website_settings.py:
//! validate_redirects`; M5 S23, U3, menggantikan D-4 S-WWW-09 dan S-HTTP-24 (d)): parser pola `re/_parser.py:parse`
//! dan template pengganti `parse_template` beserta teks galatnya (`re/_constants.py:PatternError`, posisi dan
//! baris/kolom), lebar pola `SubPattern.getwidth` dengan cek look-behind `re/_compiler.py:_compile`, dan flag inline.
//!
//! [`Pattern::translate`] menerjemahkan pohon pola ke sintaks `fancy-regex` dengan semantik `sre`: `$` tanpa
//! MULTILINE = akhir teks atau sebelum `\n` terakhir, `\Z`/`\z` = akhir teks, `.` tanpa `\n`, `\d`/`\w`/`\s`/`\b`
//! memakai predikat `str` Python ([`py_isdecimal`], [`py_word_char`], [`is_py_space`]; ASCII dengan flag `a`),
//! literal dan kelas ditulis `\x{..}` (tanpa operasi himpunan kelas crate `regex`), dan nomor grup sama dengan
//! Python. Sejak G4-fix-j (K-M5-68 (2)): flag IGNORECASE ditulis sebagai kelas eksplisit menurut lipat huruf `sre`
//! (`_compiler.py:_compile`/`_optimize_charset`: `_sre.unicode_tolower`, `_PyUnicode_ToUppercase` untuk
//! `RANGE_UNI_IGNORE`, `_casefix._EXTRA_CASES`; tabel `pyre_case.rs` dari Python image oracle, Unicode 16.0, bukan
//! `char` Rust), dan pengulangan yang isinya bisa kosong dijalankan mesin backtracking `fancy-regex`
//! (`RepeatEpsilonGr`/`RepeatEpsilonNg`: iterasi opsional yang kosong menghentikan pengulangan beserta tangkapannya,
//! seperti `MAX_UNTIL`/`MIN_UNTIL` `sre`). Pencocokan `re.match`/`re.sub` ada di [`PyRegex`] (`pyre_regex.rs`).
//! Di luar subset ([`PyReError::Unsupported`], D-4 baris S-WWW-13 di pemanggil): escape `\N{...}` (basis data nama
//! Unicode), nama grup non-ASCII (`str.isidentifier`), sarang grup lebih dari [`MAX_DEPTH`] (Python sendiri
//! `RecursionError` di sekitar 450), referensi grup dengan IGNORECASE (`GROUPREF_UNI_IGNORE`), dan terjemahan yang
//! ditolak `fancy-regex`.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::OnceLock;

use serde_json::Value as Json;

use crate::Value;
use crate::pystr::{is_py_space, py_isalpha, py_isdecimal, py_word_char, repr_str};

#[path = "pyre_regex.rs"]
mod regex_impl;
pub use regex_impl::{DELEGATE_DFA_SIZE_LIMIT, DELEGATE_SIZE_LIMIT, PyRegex, Spans, compiled};

/// Tabel lipat huruf `sre` yang dibangkitkan (`oracle/scripts/gen_redirect_regex_corpus.py case-table`).
mod case {
    include!("pyre_case.rs");
}

/// `_sre.MAXREPEAT` dan `_sre.MAXGROUPS` (diperiksa di image oracle), `_compiler.MAXCODE`, `_parser.MAXWIDTH`.
const MAXREPEAT: u64 = 4_294_967_295;
const MAXGROUPS: u64 = 1_073_741_823;
const MAXCODE: u128 = (1 << 32) - 1;
const MAXWIDTH: u128 = 1 << 64;
/// Sarang grup terdalam yang di-port.
pub const MAX_DEPTH: usize = 100;

const F_I: u32 = 2;
const F_L: u32 = 4;
const F_M: u32 = 8;
const F_S: u32 = 16;
const F_U: u32 = 32;
const F_X: u32 = 64;
const F_A: u32 = 256;
const TYPE_FLAGS: u32 = F_A | F_L | F_U;
const DIGITS: &str = "0123456789";
const OCT: &str = "01234567";
const HEX: &str = "0123456789abcdefABCDEF";

/// Galat `re` Python atau di luar subset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PyReError {
    /// Python melempar `re.PatternError` (`re.error`, satu-satunya yang ditangkap `except re.error` di
    /// `resolve_redirect`); isinya `str(e)`.
    Pattern(String),
    /// Python melempar pengecualian lain; isinya `str(e)` (`OverflowError`, `ValueError`, `IndexError`,
    /// `AttributeError`, `TypeError`).
    Raise(String),
    /// Di luar subset yang di-port (D-4); isinya uraian untuk pesan `Karat M1:`.
    Unsupported(String),
    /// Batas eksekusi `fancy-regex` (`backtrack_limit` 1.000.000) terlampaui saat mencocokkan satu masukan: D-4 hanya
    /// untuk masukan itu, pola tetap sah (VW-3, K-M5-85). Python 3.14 eksponensial pada masukan seperti ini.
    Limit(String),
}

type R<T> = Result<T, PyReError>;

fn raise(msg: impl Into<String>) -> PyReError {
    PyReError::Raise(msg.into())
}

/// `str(re.PatternError(msg, pattern, pos))`.
fn pattern_error(pattern: &[char], msg: &str, pos: usize) -> PyReError {
    let mut s = format!("{msg} at position {pos}");
    if pattern.contains(&'\n') {
        let before = &pattern[..pos.min(pattern.len())];
        let line = before.iter().filter(|c| **c == '\n').count() + 1;
        let col = before
            .iter()
            .rposition(|c| *c == '\n')
            .map_or(pos + 1, |i| pos - i);
        let _ = write!(s, " (line {line}, column {col})");
    }
    PyReError::Pattern(s)
}

fn flag(c: char) -> Option<u32> {
    Some(match c {
        'i' => F_I,
        'L' => F_L,
        'm' => F_M,
        's' => F_S,
        'x' => F_X,
        'a' => F_A,
        'u' => F_U,
        _ => return None,
    })
}

/// `_parser.ESCAPES`.
fn simple_escape(c: char) -> Option<u32> {
    Some(match c {
        'a' => 7,
        'b' => 8,
        'f' => 12,
        'n' => 10,
        'r' => 13,
        't' => 9,
        'v' => 11,
        '\\' => 92,
        _ => return None,
    })
}

/// `int(digits)` Python untuk teks angka ASCII (jenuh di `u64::MAX`).
fn big(digits: &str) -> u64 {
    digits.parse().unwrap_or(u64::MAX)
}

/// `"%d" % int(digits)` (angka sebesar apa pun).
fn py_int(digits: &str) -> &str {
    let t = digits.trim_start_matches('0');
    if t.is_empty() { "0" } else { t }
}

fn octal(digits: &str) -> u32 {
    u32::from_str_radix(digits, 8).unwrap_or(u32::MAX)
}

/// Satu token `Tokenizer`: karakter atau backslash beserta karakter sesudahnya.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tok {
    C(char),
    E(char),
}

impl Tok {
    fn len(self) -> usize {
        match self {
            Tok::C(_) => 1,
            Tok::E(_) => 2,
        }
    }

    fn text(self) -> String {
        match self {
            Tok::C(c) => c.to_string(),
            Tok::E(c) => format!("\\{c}"),
        }
    }

    /// `str.isalpha()` token.
    fn is_alpha(self) -> bool {
        matches!(self, Tok::C(c) if py_isalpha(c))
    }
}

/// `_parser.Tokenizer` untuk teks `str`.
struct Src {
    s: Vec<char>,
    index: usize,
    next: Option<Tok>,
}

impl Src {
    fn new(text: &str) -> R<Self> {
        let mut src = Src {
            s: text.chars().collect(),
            index: 0,
            next: None,
        };
        src.advance()?;
        Ok(src)
    }

    /// `__next`.
    fn advance(&mut self) -> R<()> {
        let i = self.index;
        self.next = match self.s.get(i) {
            None => None,
            Some('\\') => {
                let Some(&c) = self.s.get(i + 1) else {
                    return Err(pattern_error(
                        &self.s,
                        "bad escape (end of pattern)",
                        self.s.len() - 1,
                    ));
                };
                self.index = i + 2;
                Some(Tok::E(c))
            }
            Some(&c) => {
                self.index = i + 1;
                Some(Tok::C(c))
            }
        };
        Ok(())
    }

    fn get(&mut self) -> R<Option<Tok>> {
        let t = self.next;
        self.advance()?;
        Ok(t)
    }

    /// `match(c)`.
    fn eat(&mut self, c: char) -> R<bool> {
        if self.next == Some(Tok::C(c)) {
            self.advance()?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Karakter berikutnya bila ada di `set` (`source.next in set`).
    fn next_in(&self, set: &str) -> Option<char> {
        match self.next {
            Some(Tok::C(c)) if set.contains(c) => Some(c),
            _ => None,
        }
    }

    fn tell(&self) -> usize {
        self.index - self.next.map_or(0, Tok::len)
    }

    fn error(&self, msg: &str, offset: usize) -> PyReError {
        pattern_error(&self.s, msg, self.tell().saturating_sub(offset))
    }

    fn getwhile(&mut self, n: usize, set: &str) -> R<String> {
        let mut r = String::new();
        while r.len() < n {
            let Some(c) = self.next_in(set) else { break };
            r.push(c);
            self.advance()?;
        }
        Ok(r)
    }

    fn getuntil(&mut self, term: char, name: &str) -> R<String> {
        let (mut r, mut n) = (String::new(), 0);
        loop {
            let c = self.next;
            self.advance()?;
            match c {
                None if n == 0 => return Err(self.error(&format!("missing {name}"), 0)),
                None => return Err(self.error(&format!("missing {term}, unterminated name"), n)),
                Some(Tok::C(t)) if t == term => {
                    if n == 0 {
                        return Err(self.error(&format!("missing {name}"), 1));
                    }
                    return Ok(r);
                }
                Some(t) => {
                    r.push_str(&t.text());
                    n += t.len();
                }
            }
        }
    }

    /// `checkgroupname`: `str.isidentifier()` untuk nama ASCII; nama non-ASCII di luar subset.
    fn check_name(&self, name: &str, offset: usize) -> R<()> {
        if !name.is_ascii() {
            return Err(PyReError::Unsupported(format!(
                "nama grup regex non-ASCII {name:?}"
            )));
        }
        let ident = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if ident {
            return Ok(());
        }
        let msg = format!("bad character in group name {}", repr_str(name));
        Err(self.error(&msg, name.len() + offset))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Cat {
    Digit,
    NotDigit,
    Space,
    NotSpace,
    Word,
    NotWord,
}

fn category(c: char) -> Option<Cat> {
    Some(match c {
        'd' => Cat::Digit,
        'D' => Cat::NotDigit,
        's' => Cat::Space,
        'S' => Cat::NotSpace,
        'w' => Cat::Word,
        'W' => Cat::NotWord,
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum SetItem {
    Lit(u32),
    Range(u32, u32),
    Cat(Cat),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum At {
    Beginning,
    End,
    BeginString,
    EndString,
    Boundary,
    NonBoundary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rep {
    Greedy,
    Lazy,
    Possessive,
}

/// Opcode `_parser` yang dipertahankan (tanpa optimasi cabang yang tidak mengubah perilaku).
#[derive(Debug, Clone, PartialEq)]
enum Node {
    Lit(u32),
    NotLit(u32),
    Any,
    In(bool, Vec<SetItem>),
    At(At),
    /// `SUBPATTERN (group, add_flags, del_flags, p)`.
    Sub(Option<usize>, u32, u32, Vec<Node>),
    Atomic(Vec<Node>),
    Assert {
        behind: bool,
        neg: bool,
        body: Vec<Node>,
    },
    Failure,
    GroupRef(usize),
    /// `GROUPREF_EXISTS`.
    Cond(usize, Vec<Node>, Option<Vec<Node>>),
    Repeat(u64, u64, Rep, Vec<Node>),
    Branch(Vec<Vec<Node>>),
}

type Width = (u128, u128);

/// `SubPattern.getwidth`.
fn width(nodes: &[Node], gw: &[Option<Width>]) -> Width {
    let (mut lo, mut hi) = (0u128, 0u128);
    for n in nodes {
        let (i, j) = match n {
            Node::Branch(alts) => alts.iter().fold((MAXWIDTH, 0), |(i, j), a| {
                let (l, h) = width(a, gw);
                (i.min(l), j.max(h))
            }),
            Node::Atomic(b) | Node::Sub(_, _, _, b) => width(b, gw),
            Node::Repeat(min, max, _, b) => {
                let (i, j) = width(b, gw);
                lo = lo.saturating_add(i.saturating_mul(u128::from(*min)));
                hi = if *max == MAXREPEAT && j != 0 {
                    MAXWIDTH
                } else {
                    hi.saturating_add(j.saturating_mul(u128::from(*max)))
                };
                continue;
            }
            Node::Lit(_) | Node::NotLit(_) | Node::Any | Node::In(..) => (1, 1),
            Node::GroupRef(g) => gw.get(*g).copied().flatten().unwrap_or((0, 0)),
            Node::Cond(_, yes, no) => {
                let (i, j) = width(yes, gw);
                match no {
                    Some(no) => {
                        let (l, h) = width(no, gw);
                        (i.min(l), j.max(h))
                    }
                    None => (0, j),
                }
            }
            Node::At(_) | Node::Assert { .. } | Node::Failure => (0, 0),
        };
        lo = lo.saturating_add(i);
        hi = hi.saturating_add(j);
    }
    (lo.min(MAXWIDTH), hi.min(MAXWIDTH))
}

struct Parser {
    src: Src,
    flags: u32,
    groupdict: HashMap<String, usize>,
    groupwidths: Vec<Option<Width>>,
    lookbehind: Option<usize>,
    grouprefpos: Vec<(usize, usize)>,
    depth: usize,
}

impl Parser {
    fn groups(&self) -> usize {
        self.groupwidths.len()
    }

    fn checkgroup(&self, gid: usize) -> bool {
        self.groupwidths.get(gid).is_some_and(Option::is_some)
    }

    fn check_lookbehind_group(&self, gid: usize) -> R<()> {
        if let Some(lb) = self.lookbehind {
            if !self.checkgroup(gid) {
                return Err(self.src.error("cannot refer to an open group", 0));
            }
            if gid >= lb {
                let msg = "cannot refer to group defined in the same lookbehind subpattern";
                return Err(self.src.error(msg, 0));
            }
        }
        Ok(())
    }

    fn nest<T>(&mut self, f: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        if self.depth >= MAX_DEPTH {
            return Err(PyReError::Unsupported(format!(
                "regex bersarang lebih dari {MAX_DEPTH} grup"
            )));
        }
        self.depth += 1;
        let r = f(self);
        self.depth -= 1;
        r
    }

    /// `\x`, `\u`, `\U`, `\N`; `None` bila `c` escape lain.
    fn hex_escape(&mut self, c: char) -> R<Option<u32>> {
        let n = match c {
            'x' => 2,
            'u' => 4,
            'U' => 8,
            'N' => {
                if !self.src.eat('{')? {
                    return Err(self.src.error("missing {", 0));
                }
                let name = self.src.getuntil('}', "character name")?;
                return Err(PyReError::Unsupported(format!(
                    "escape regex \\N{{{name}}}"
                )));
            }
            _ => return Ok(None),
        };
        let digits = self.src.getwhile(n, HEX)?;
        let esc = format!("\\{c}{digits}");
        let bad = |src: &Src, what: &str| src.error(&format!("{what} {esc}"), esc.len());
        if digits.len() != n {
            return Err(bad(&self.src, "incomplete escape"));
        }
        match u32::from_str_radix(&digits, 16) {
            Ok(v) if v <= 0x10FFFF => Ok(Some(v)),
            _ => Err(bad(&self.src, "bad escape")),
        }
    }

    /// `_class_escape`.
    fn class_escape(&mut self, c: char) -> R<SetItem> {
        if let Some(v) = simple_escape(c) {
            return Ok(SetItem::Lit(v));
        }
        if let Some(cat) = category(c) {
            return Ok(SetItem::Cat(cat));
        }
        if let Some(v) = self.hex_escape(c)? {
            return Ok(SetItem::Lit(v));
        }
        if OCT.contains(c) {
            let esc = format!("\\{c}{}", self.src.getwhile(2, OCT)?);
            let v = octal(&esc[1..]);
            if v > 0o377 {
                let msg = format!("octal escape value {esc} outside of range 0-0o377");
                return Err(self.src.error(&msg, esc.len()));
            }
            return Ok(SetItem::Lit(v));
        }
        if c.is_ascii_alphanumeric() {
            return Err(self.src.error(&format!("bad escape \\{c}"), 2));
        }
        Ok(SetItem::Lit(u32::from(c)))
    }

    /// `_escape`.
    fn escape(&mut self, c: char) -> R<Node> {
        let at = match c {
            'A' => Some(At::BeginString),
            'b' => Some(At::Boundary),
            'B' => Some(At::NonBoundary),
            'z' | 'Z' => Some(At::EndString),
            _ => None,
        };
        if let Some(at) = at {
            return Ok(Node::At(at));
        }
        if let Some(cat) = category(c) {
            return Ok(Node::In(false, vec![SetItem::Cat(cat)]));
        }
        if let Some(v) = simple_escape(c) {
            return Ok(Node::Lit(v));
        }
        if let Some(v) = self.hex_escape(c)? {
            return Ok(Node::Lit(v));
        }
        if c == '0' {
            let esc = format!("0{}", self.src.getwhile(2, OCT)?);
            return Ok(Node::Lit(octal(&esc)));
        }
        if c.is_ascii_digit() {
            let mut esc = format!("\\{c}");
            if let Some(d) = self.src.next_in(DIGITS) {
                self.src.advance()?;
                esc.push(d);
                if OCT.contains(c)
                    && OCT.contains(d)
                    && let Some(e) = self.src.next_in(OCT)
                {
                    self.src.advance()?;
                    esc.push(e);
                    let v = octal(&esc[1..]);
                    if v > 0o377 {
                        let msg = format!("octal escape value {esc} outside of range 0-0o377");
                        return Err(self.src.error(&msg, esc.len()));
                    }
                    return Ok(Node::Lit(v));
                }
            }
            let group = usize::try_from(big(&esc[1..])).unwrap_or(usize::MAX);
            if group < self.groups() {
                if !self.checkgroup(group) {
                    return Err(self.src.error("cannot refer to an open group", esc.len()));
                }
                self.check_lookbehind_group(group)?;
                return Ok(Node::GroupRef(group));
            }
            let msg = format!("invalid group reference {group}");
            return Err(self.src.error(&msg, esc.len() - 1));
        }
        if c.is_ascii_alphabetic() {
            return Err(self.src.error(&format!("bad escape \\{c}"), 2));
        }
        Ok(Node::Lit(u32::from(c)))
    }

    /// `_parse_sub`.
    fn parse_sub(&mut self, mut verbose: bool, nested: usize) -> R<Vec<Node>> {
        let mut items: Vec<Vec<Node>> = Vec::new();
        loop {
            let first = nested == 0 && items.is_empty();
            items.push(self.parse_seq(verbose, nested + 1, first)?);
            if !self.src.eat('|')? {
                break;
            }
            if nested == 0 {
                verbose = self.flags & F_X != 0;
            }
        }
        if items.len() == 1 {
            return Ok(items.pop().unwrap_or_default());
        }
        Ok(vec![Node::Branch(items)])
    }

    /// `_parse`.
    fn parse_seq(&mut self, mut verbose: bool, nested: usize, first: bool) -> R<Vec<Node>> {
        let mut sub: Vec<Node> = Vec::new();
        while let Some(this) = self.src.next {
            if matches!(this, Tok::C('|' | ')')) {
                break;
            }
            self.src.advance()?;
            if verbose && let Tok::C(c) = this {
                if " \t\n\r\x0b\x0c".contains(c) {
                    continue;
                }
                if c == '#' {
                    while !matches!(self.src.get()?, None | Some(Tok::C('\n'))) {}
                    continue;
                }
            }
            match this {
                Tok::E(c) => {
                    let n = self.escape(c)?;
                    sub.push(n);
                }
                Tok::C('[') => {
                    let n = self.parse_set()?;
                    sub.push(n);
                }
                Tok::C(c @ ('*' | '+' | '?' | '{')) => self.parse_repeat(c, &mut sub)?,
                Tok::C('.') => sub.push(Node::Any),
                Tok::C('(') => {
                    let at_start = first && sub.is_empty();
                    if let Some(n) = self.parse_group(&mut verbose, nested, at_start)? {
                        sub.push(n);
                    }
                }
                Tok::C('^') => sub.push(Node::At(At::Beginning)),
                Tok::C('$') => sub.push(Node::At(At::End)),
                Tok::C(c) => sub.push(Node::Lit(u32::from(c))),
            }
        }
        Ok(sub)
    }

    /// Kelas karakter sesudah `[`.
    fn parse_set(&mut self) -> R<Node> {
        let here = self.src.tell() - 1;
        let negate = self.src.eat('^')?;
        let mut set: Vec<SetItem> = Vec::new();
        loop {
            let unterminated =
                |src: &Src| src.error("unterminated character set", src.tell() - here);
            let Some(this) = self.src.get()? else {
                return Err(unterminated(&self.src));
            };
            if this == Tok::C(']') && !set.is_empty() {
                break;
            }
            let code1 = match this {
                Tok::E(c) => self.class_escape(c)?,
                Tok::C(c) => SetItem::Lit(u32::from(c)),
            };
            if !self.src.eat('-')? {
                set.push(code1);
                continue;
            }
            let Some(that) = self.src.get()? else {
                return Err(unterminated(&self.src));
            };
            if that == Tok::C(']') {
                set.extend([code1, SetItem::Lit(u32::from('-'))]);
                break;
            }
            let code2 = match that {
                Tok::E(c) => self.class_escape(c)?,
                Tok::C(c) => SetItem::Lit(u32::from(c)),
            };
            match (code1, code2) {
                (SetItem::Lit(lo), SetItem::Lit(hi)) if lo <= hi => {
                    set.push(SetItem::Range(lo, hi))
                }
                _ => {
                    let msg = format!("bad character range {}-{}", this.text(), that.text());
                    return Err(self.src.error(&msg, this.len() + 1 + that.len()));
                }
            }
        }
        let mut seen = HashSet::new();
        set.retain(|i| seen.insert(*i));
        Ok(match (negate, set.as_slice()) {
            (false, [SetItem::Lit(c)]) => Node::Lit(*c),
            (true, [SetItem::Lit(c)]) => Node::NotLit(*c),
            _ => Node::In(negate, set),
        })
    }

    /// Kuantor `*`, `+`, `?`, `{m,n}` (literal `{` bila bukan kuantor).
    fn parse_repeat(&mut self, this: char, sub: &mut Vec<Node>) -> R<()> {
        let here = self.src.tell();
        let (min, max) = match this {
            '?' => (0, 1),
            '*' => (0, MAXREPEAT),
            '+' => (1, MAXREPEAT),
            _ => {
                if self.src.next == Some(Tok::C('}')) {
                    sub.push(Node::Lit(u32::from('{')));
                    return Ok(());
                }
                let lo = self.src.getwhile(usize::MAX, DIGITS)?;
                let hi = if self.src.eat(',')? {
                    self.src.getwhile(usize::MAX, DIGITS)?
                } else {
                    lo.clone()
                };
                if !self.src.eat('}')? {
                    sub.push(Node::Lit(u32::from('{')));
                    self.src.index = here;
                    return self.src.advance();
                }
                let too_large = || raise("the repetition number is too large");
                let (mut min, mut max) = (0, MAXREPEAT);
                if !lo.is_empty() {
                    min = big(&lo);
                    if min >= MAXREPEAT {
                        return Err(too_large());
                    }
                }
                if !hi.is_empty() {
                    max = big(&hi);
                    if max >= MAXREPEAT {
                        return Err(too_large());
                    }
                    if max < min {
                        let msg = "min repeat greater than max repeat";
                        return Err(self.src.error(msg, self.src.tell() - here));
                    }
                }
                (min, max)
            }
        };
        let off = self.src.tell() - here + 1;
        let item = match sub.pop() {
            None | Some(Node::At(_)) => return Err(self.src.error("nothing to repeat", off)),
            Some(Node::Repeat(..)) => return Err(self.src.error("multiple repeat", off)),
            Some(item) => item,
        };
        let body = match item {
            Node::Sub(None, 0, 0, p) => p,
            other => vec![other],
        };
        let kind = if self.src.eat('?')? {
            Rep::Lazy
        } else if self.src.eat('+')? {
            Rep::Possessive
        } else {
            Rep::Greedy
        };
        sub.push(Node::Repeat(min, max, kind, body));
        Ok(())
    }

    /// Grup sesudah `(`; `None` untuk komentar dan flag global.
    fn parse_group(
        &mut self,
        verbose: &mut bool,
        nested: usize,
        at_start: bool,
    ) -> R<Option<Node>> {
        let start = self.src.tell() - 1;
        let unterminated =
            |src: &Src| src.error("missing ), unterminated subpattern", src.tell() - start);
        let (mut capture, mut atomic, mut name, mut add, mut del) = (true, false, None, 0, 0);
        if self.src.eat('?')? {
            let Some(ch) = self.src.get()? else {
                return Err(self.src.error("unexpected end of pattern", 0));
            };
            match ch {
                Tok::C('P') if self.src.eat('<')? => {
                    let n = self.src.getuntil('>', "group name")?;
                    self.src.check_name(&n, 1)?;
                    name = Some(n);
                }
                Tok::C('P') if self.src.eat('=')? => {
                    let n = self.src.getuntil(')', "group name")?;
                    self.src.check_name(&n, 1)?;
                    let Some(&gid) = self.groupdict.get(&n) else {
                        let msg = format!("unknown group name {}", repr_str(&n));
                        return Err(self.src.error(&msg, n.len() + 1));
                    };
                    if !self.checkgroup(gid) {
                        return Err(self.src.error("cannot refer to an open group", n.len() + 1));
                    }
                    self.check_lookbehind_group(gid)?;
                    return Ok(Some(Node::GroupRef(gid)));
                }
                Tok::C('P') => {
                    let Some(c) = self.src.get()? else {
                        return Err(self.src.error("unexpected end of pattern", 0));
                    };
                    return Err(self
                        .src
                        .error(&format!("unknown extension ?P{}", c.text()), c.len() + 2));
                }
                Tok::C(':') => capture = false,
                Tok::C('#') => loop {
                    if self.src.next.is_none() {
                        let msg = "missing ), unterminated comment";
                        return Err(self.src.error(msg, self.src.tell() - start));
                    }
                    if self.src.get()? == Some(Tok::C(')')) {
                        return Ok(None);
                    }
                },
                Tok::C(c @ ('=' | '!' | '<')) => {
                    let (mut kind, mut saved) = (c, None);
                    if c == '<' {
                        kind = match self.src.get()? {
                            None => return Err(self.src.error("unexpected end of pattern", 0)),
                            Some(Tok::C(k @ ('=' | '!'))) => k,
                            Some(t) => {
                                let msg = format!("unknown extension ?<{}", t.text());
                                return Err(self.src.error(&msg, t.len() + 2));
                            }
                        };
                        saved = Some(self.lookbehind);
                        if self.lookbehind.is_none() {
                            self.lookbehind = Some(self.groups());
                        }
                    }
                    let v = *verbose;
                    let body = self.nest(|p| p.parse_sub(v, nested + 1))?;
                    if saved == Some(None) {
                        self.lookbehind = None;
                    }
                    if !self.src.eat(')')? {
                        return Err(unterminated(&self.src));
                    }
                    let behind = saved.is_some();
                    return Ok(Some(match kind {
                        '=' => Node::Assert {
                            behind,
                            neg: false,
                            body,
                        },
                        _ if body.is_empty() => Node::Failure,
                        _ => Node::Assert {
                            behind,
                            neg: true,
                            body,
                        },
                    }));
                }
                Tok::C('(') => return self.parse_cond(*verbose, nested, start).map(Some),
                Tok::C('>') => (capture, atomic) = (false, true),
                Tok::C(c) if flag(c).is_some() || c == '-' => match self.parse_flags(c)? {
                    None => {
                        if !at_start {
                            let msg = "global flags not at the start of the expression";
                            return Err(self.src.error(msg, self.src.tell() - start));
                        }
                        *verbose = self.flags & F_X != 0;
                        return Ok(None);
                    }
                    Some((a, d)) => (add, del, capture) = (a, d, false),
                },
                t => {
                    return Err(self
                        .src
                        .error(&format!("unknown extension ?{}", t.text()), t.len() + 1));
                }
            }
        }
        let group = if capture {
            let gid = self.groups();
            self.groupwidths.push(None);
            if let Some(n) = &name {
                if let Some(&og) = self.groupdict.get(n) {
                    let msg = format!(
                        "redefinition of group name {} as group {gid}; was group {og}",
                        repr_str(n)
                    );
                    return Err(self.src.error(&msg, n.len() + 1));
                }
                self.groupdict.insert(n.clone(), gid);
            }
            Some(gid)
        } else {
            None
        };
        let sub_verbose = (*verbose || add & F_X != 0) && del & F_X == 0;
        let body = self.nest(|p| p.parse_sub(sub_verbose, nested + 1))?;
        if !self.src.eat(')')? {
            return Err(unterminated(&self.src));
        }
        if let Some(g) = group {
            let w = width(&body, &self.groupwidths);
            self.groupwidths[g] = Some(w);
        }
        Ok(Some(if atomic {
            Node::Atomic(body)
        } else {
            Node::Sub(group, add, del, body)
        }))
    }

    /// `(?(id/name)yes|no)`.
    fn parse_cond(&mut self, verbose: bool, nested: usize, start: usize) -> R<Node> {
        let cond = self.src.getuntil(')', "group name")?;
        let gid = if cond.bytes().all(|b| b.is_ascii_digit()) {
            let v = big(&cond);
            if v == 0 {
                return Err(self.src.error("bad group number", cond.len() + 1));
            }
            if v >= MAXGROUPS {
                let msg = format!("invalid group reference {}", py_int(&cond));
                return Err(self.src.error(&msg, cond.len() + 1));
            }
            let g = usize::try_from(v).unwrap_or(usize::MAX);
            if !self.grouprefpos.iter().any(|(x, _)| *x == g) {
                self.grouprefpos.push((g, self.src.tell() - cond.len() - 1));
            }
            g
        } else {
            self.src.check_name(&cond, 1)?;
            let Some(&g) = self.groupdict.get(&cond) else {
                let msg = format!("unknown group name {}", repr_str(&cond));
                return Err(self.src.error(&msg, cond.len() + 1));
            };
            g
        };
        self.check_lookbehind_group(gid)?;
        let yes = self.nest(|p| p.parse_seq(verbose, nested + 1, false))?;
        let no = if self.src.eat('|')? {
            let no = self.nest(|p| p.parse_seq(verbose, nested + 1, false))?;
            if self.src.next == Some(Tok::C('|')) {
                return Err(self
                    .src
                    .error("conditional backref with more than two branches", 0));
            }
            Some(no)
        } else {
            None
        };
        if !self.src.eat(')')? {
            return Err(self.src.error(
                "missing ), unterminated subpattern",
                self.src.tell() - start,
            ));
        }
        Ok(Node::Cond(gid, yes, no))
    }

    /// `_parse_flags`; `None` untuk flag global `(?aiLmsux)`.
    fn parse_flags(&mut self, first: char) -> R<Option<(u32, u32)>> {
        let (mut add, mut del, mut ch) = (0, 0, Tok::C(first));
        if first != '-' {
            while let Tok::C(c) = ch {
                let Some(f) = flag(c) else { break };
                if c == 'L' {
                    return Err(self.src.error(
                        "bad inline flags: cannot use 'L' flag with a str pattern",
                        0,
                    ));
                }
                add |= f;
                if f & TYPE_FLAGS != 0 && add & TYPE_FLAGS != f {
                    return Err(self.src.error(
                        "bad inline flags: flags 'a', 'u' and 'L' are incompatible",
                        0,
                    ));
                }
                ch = self
                    .src
                    .get()?
                    .ok_or_else(|| self.src.error("missing -, : or )", 0))?;
                if matches!(ch, Tok::C(')' | '-' | ':')) {
                    break;
                }
                if !matches!(ch, Tok::C(c) if flag(c).is_some()) {
                    let msg = if ch.is_alpha() {
                        "unknown flag"
                    } else {
                        "missing -, : or )"
                    };
                    return Err(self.src.error(msg, ch.len()));
                }
            }
        }
        if ch == Tok::C(')') {
            self.flags |= add;
            return Ok(None);
        }
        if ch == Tok::C('-') {
            ch = self
                .src
                .get()?
                .ok_or_else(|| self.src.error("missing flag", 0))?;
            if !matches!(ch, Tok::C(c) if flag(c).is_some()) {
                let msg = if ch.is_alpha() {
                    "unknown flag"
                } else {
                    "missing flag"
                };
                return Err(self.src.error(msg, ch.len()));
            }
            while let Tok::C(c) = ch {
                let f = flag(c).unwrap_or(0);
                if f & TYPE_FLAGS != 0 {
                    return Err(self.src.error(
                        "bad inline flags: cannot turn off flags 'a', 'u' and 'L'",
                        0,
                    ));
                }
                del |= f;
                ch = self
                    .src
                    .get()?
                    .ok_or_else(|| self.src.error("missing :", 0))?;
                if ch == Tok::C(':') {
                    break;
                }
                if !matches!(ch, Tok::C(c) if flag(c).is_some()) {
                    let msg = if ch.is_alpha() {
                        "unknown flag"
                    } else {
                        "missing :"
                    };
                    return Err(self.src.error(msg, ch.len()));
                }
            }
        }
        if add & del != 0 {
            return Err(self
                .src
                .error("bad inline flags: flag turned on and off", 1));
        }
        Ok(Some((add, del)))
    }
}

/// Cek look-behind `_compiler._compile` (urutan praurut).
fn check_lookbehind(nodes: &[Node], gw: &[Option<Width>]) -> R<()> {
    for n in nodes {
        match n {
            Node::Assert { behind, body, .. } => {
                if *behind {
                    let (lo, hi) = width(body, gw);
                    if lo > MAXCODE {
                        return Err(PyReError::Pattern("looks too much behind".into()));
                    }
                    if lo != hi {
                        return Err(PyReError::Pattern(
                            "look-behind requires fixed-width pattern".into(),
                        ));
                    }
                }
                check_lookbehind(body, gw)?;
            }
            Node::Sub(_, _, _, b) | Node::Atomic(b) | Node::Repeat(_, _, _, b) => {
                check_lookbehind(b, gw)?
            }
            Node::Branch(alts) => alts.iter().try_for_each(|a| check_lookbehind(a, gw))?,
            Node::Cond(_, yes, no) => {
                check_lookbehind(yes, gw)?;
                if let Some(no) = no {
                    check_lookbehind(no, gw)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Satu unsur template `re.sub` (`parse_template`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TItem {
    Lit(String),
    Group(usize),
}

/// Pola `re` Python yang lolos `re.compile`.
#[derive(Debug, Clone)]
pub struct Pattern {
    nodes: Vec<Node>,
    flags: u32,
    groupwidths: Vec<Option<Width>>,
    /// `Pattern.groups`.
    pub groups: usize,
    /// `Pattern.groupindex`.
    pub groupindex: HashMap<String, usize>,
}

/// `re.compile(pattern)` (`_parser.parse` lalu cek look-behind `_compiler`).
pub fn compile(pattern: &str) -> Result<Pattern, PyReError> {
    let mut p = Parser {
        src: Src::new(pattern)?,
        flags: 0,
        groupdict: HashMap::new(),
        groupwidths: vec![None],
        lookbehind: None,
        grouprefpos: Vec::new(),
        depth: 0,
    };
    let nodes = p.parse_sub(false, 0)?;
    if p.flags & F_A == 0 {
        p.flags |= F_U;
    } else if p.flags & F_U != 0 {
        return Err(raise("ASCII and UNICODE flags are incompatible"));
    }
    if p.src.next.is_some() {
        return Err(p.src.error("unbalanced parenthesis", 0));
    }
    if let Some(&(g, pos)) = p.grouprefpos.iter().find(|(g, _)| *g >= p.groups()) {
        return Err(pattern_error(
            &p.src.s,
            &format!("invalid group reference {g}"),
            pos,
        ));
    }
    check_lookbehind(&nodes, &p.groupwidths)?;
    Ok(Pattern {
        nodes,
        flags: p.flags,
        groups: p.groups() - 1,
        groupindex: p.groupdict,
        groupwidths: p.groupwidths,
    })
}

impl Pattern {
    /// `_parser.parse_template(repl, pattern)`.
    pub fn parse_template(&self, repl: &str) -> Result<Vec<TItem>, PyReError> {
        let mut s = Src::new(repl)?;
        let (mut out, mut lit) = (Vec::new(), String::new());
        let group = |s: &Src, out: &mut Vec<TItem>, lit: &mut String, index: usize, pos: usize| {
            if index > self.groups {
                return Err(s.error(&format!("invalid group reference {index}"), pos));
            }
            out.push(TItem::Lit(std::mem::take(lit)));
            out.push(TItem::Group(index));
            Ok(())
        };
        let push = |lit: &mut String, v: u32| {
            lit.push(char::from_u32(v).unwrap_or(char::REPLACEMENT_CHARACTER))
        };
        while let Some(this) = s.get()? {
            match this {
                Tok::C(c) => lit.push(c),
                Tok::E('g') => {
                    if !s.eat('<')? {
                        return Err(s.error("missing <", 0));
                    }
                    let name = s.getuntil('>', "group name")?;
                    let index = if name.bytes().all(|b| b.is_ascii_digit()) {
                        let v = big(&name);
                        if v >= MAXGROUPS {
                            let msg = format!("invalid group reference {}", py_int(&name));
                            return Err(s.error(&msg, name.len() + 1));
                        }
                        usize::try_from(v).unwrap_or(usize::MAX)
                    } else {
                        s.check_name(&name, 1)?;
                        match self.groupindex.get(&name) {
                            Some(&i) => i,
                            None => {
                                return Err(raise(format!(
                                    "unknown group name {}",
                                    repr_str(&name)
                                )));
                            }
                        }
                    };
                    group(&s, &mut out, &mut lit, index, name.len() + 1)?;
                }
                Tok::E('0') => {
                    let mut digits = String::from("0");
                    for _ in 0..2 {
                        let Some(d) = s.next_in(OCT) else { break };
                        s.advance()?;
                        digits.push(d);
                    }
                    push(&mut lit, octal(&digits) & 0xff);
                }
                Tok::E(c) if c.is_ascii_digit() => {
                    let mut esc = format!("\\{c}");
                    if let Some(d) = s.next_in(DIGITS) {
                        s.advance()?;
                        esc.push(d);
                        if OCT.contains(c)
                            && OCT.contains(d)
                            && let Some(e) = s.next_in(OCT)
                        {
                            s.advance()?;
                            esc.push(e);
                            let v = octal(&esc[1..]);
                            if v > 0o377 {
                                let msg =
                                    format!("octal escape value {esc} outside of range 0-0o377");
                                return Err(s.error(&msg, esc.len()));
                            }
                            push(&mut lit, v);
                            continue;
                        }
                    }
                    let index = usize::try_from(big(&esc[1..])).unwrap_or(usize::MAX);
                    group(&s, &mut out, &mut lit, index, esc.len() - 1)?;
                }
                Tok::E(c) => match simple_escape(c) {
                    Some(v) => push(&mut lit, v),
                    None if c.is_ascii_alphabetic() => {
                        return Err(s.error(&format!("bad escape \\{c}"), 2));
                    }
                    None => {
                        lit.push('\\');
                        lit.push(c);
                    }
                },
            }
        }
        out.push(TItem::Lit(lit));
        out.retain(|i| !matches!(i, TItem::Lit(l) if l.is_empty()));
        Ok(out)
    }

    /// Sintaks `fancy-regex` yang setara.
    pub fn translate(&self) -> Result<String, PyReError> {
        self.translate_with(Translate::default())
    }

    fn translate_with(&self, opts: Translate) -> Result<String, PyReError> {
        if width(&self.nodes, &self.groupwidths).0 > 0
            && leading_charset_quirk(&self.nodes, self.flags, self.flags)
        {
            // STUB S-WWW-13 (VW-2, K-M5-85): prasaring prefix charset `sre` search tidak ditiru.
            return Err(PyReError::Unsupported(LOCAL_TYPE_CHARSET.into()));
        }
        let mut out = String::new();
        let em = Emit {
            gw: &self.groupwidths,
            opts,
        };
        em.emit(&self.nodes, self.flags, &mut out)?;
        Ok(out)
    }
}

/// Uraian D-4 VW-2 (K-M5-85): kelas berkategori di awal pola, di dalam flag lokal ASCII/UNICODE yang berbeda dari flag
/// global.
const LOCAL_TYPE_CHARSET: &str = "regex yang diawali kelas berkategori (\\w, \\s, \\d) di bawah flag lokal \
     ASCII/UNICODE yang berbeda dari flag global (prefix charset _compile_info CPython)";

/// Uraian D-4 VW-1 (K-M5-85): pengulangan tak terbatas yang isinya bisa kosong dengan min >= 2, atau min 1 dengan grup
/// tangkap dan syarat lebar nol di dalamnya.
const EMPTY_MANDATORY: &str = "regex dengan pengulangan tak terbatas yang isinya bisa kosong dan minimum >= 2, atau \
     minimum 1 dengan grup tangkap dan syarat lebar nol (^, $, \\b, lookaround, \\N) atau kuantor malas (iterasi wajib \
     kosong sre)";

/// `_compiler.py:_compile_info`/`_get_charset_prefix` (CPython 3.14, dibaca di image oracle; VW-2, K-M5-85): bila pola
/// berlebar minimum > 0 tidak diawali literal, `sre` search (`re.sub`, `re.search`) hanya mencoba posisi awal yang
/// karakternya ada di "prefix charset", yaitu kelas `IN` pertama sesudah rantai `SUBPATTERN` di awal pola. Kelas itu
/// diturunkan dengan flag gabungan (`_get_charset_prefix`) tetapi dikompilasi dengan flag GLOBAL (`_compile_charset(
/// charset, flags, code)` di `_compile_info`), sehingga kategori (`\w`, `\s`, `\d` dan negasinya) di dalam flag lokal
/// `(?a:`/`(?u:` yang tipenya berbeda dari flag global memakai arti tipe global. Bila himpunan yang dipakai `re.match`
/// (tipe lokal) tidak termuat di prefix charset (tipe global), `re.match` lolos tetapi `re.sub` melewatkan posisi itu
/// (contoh Python 3.14.8: `re.match(r'(?a:\W)x$', 'éx')` cocok, `re.sub(..., '/new', 'éx')` = `'éx'`). Pohon `_parser`
/// ditiru untuk posisi awal: cabang yang semua alternatifnya berawalan unsur yang sama (prefix dikeluarkan
/// `_parse_sub`), atau semua alternatifnya satu literal/kelas tanpa negasi (digabung menjadi `IN`). Bernilai benar =
/// D-4 S-WWW-13 (fail-closed, tidak ditiru sebagai prasaring search).
fn leading_charset_quirk(mut nodes: &[Node], mut flags: u32, global: u32) -> bool {
    loop {
        let Some(first) = nodes.first() else {
            return false;
        };
        match first {
            Node::Sub(_, add, del, body) => {
                flags = combine(flags, *add, *del);
                nodes = body;
            }
            Node::In(neg, items) => return charset_type_mismatch(*neg, items, flags, global),
            Node::Branch(alts) => {
                if alts.iter().all(|a| !a.is_empty()) && alts.windows(2).all(|w| w[0][0] == w[1][0])
                {
                    nodes = alts.first().map_or(&[], |a| &a[..1]);
                    continue;
                }
                let mut items = Vec::new();
                for a in alts {
                    match a.as_slice() {
                        [Node::Lit(c)] => items.push(SetItem::Lit(*c)),
                        [Node::In(false, it)] => items.extend_from_slice(it),
                        _ => return false,
                    }
                }
                return charset_type_mismatch(false, &items, flags, global);
            }
            _ => return false,
        }
    }
}

/// Himpunan kelas `IN` dengan kategori menurut tipe ASCII (`ascii`) atau Unicode.
fn set_ranges(neg: bool, items: &[SetItem], ascii: bool) -> Ranges {
    let mut r: Ranges = Vec::new();
    for item in items {
        match *item {
            SetItem::Lit(c) => r.push((c, c)),
            SetItem::Range(lo, hi) => r.push((lo, hi)),
            SetItem::Cat(cat) if cat_neg(cat) => r.extend(complement(cat_base(cat, ascii))),
            SetItem::Cat(cat) => r.extend_from_slice(cat_base(cat, ascii)),
        }
    }
    let r = normalize(r);
    if neg { complement(&r) } else { r }
}

/// Kelas berkategori yang dicocokkan dengan tipe `local` tetapi menjadi prefix charset dengan tipe `global`: benar bila
/// ada karakter yang lolos kelas lokal tetapi tidak lolos prefix charset (posisi yang dilewati search).
fn charset_type_mismatch(neg: bool, items: &[SetItem], local: u32, global: u32) -> bool {
    let (la, ga) = (local & F_A != 0, global & F_A != 0);
    if la == ga || !items.iter().any(|i| matches!(i, SetItem::Cat(_))) {
        return false;
    }
    let info = set_ranges(neg, items, ga);
    set_ranges(neg, items, la)
        .iter()
        .any(|&(lo, hi)| !info.iter().any(|&(a, b)| a <= lo && hi <= b))
}

/// Opsi terjemahan ([`PyRegex::new`]).
#[derive(Debug, Clone, Copy, Default)]
struct Translate {
    /// Pengulangan berhitung (`{m,n}`, `n` terbatas > 1) dijalankan mesin backtracking `fancy-regex` (penanda
    /// `(?=)` membuat isinya "hard"), bukan disalin `n` kali ke NFA delegasi `regex`: dipakai bila terjemahan
    /// biasa melewati [`DELEGATE_SIZE_LIMIT`].
    counted_vm: bool,
}

struct Emit<'a> {
    gw: &'a [Option<Width>],
    opts: Translate,
}

/// `_compiler._combine_flags`.
fn combine(flags: u32, add: u32, del: u32) -> u32 {
    let base = if add & TYPE_FLAGS != 0 {
        flags & !TYPE_FLAGS
    } else {
        flags
    };
    (base | add) & !del
}

fn push_hex(out: &mut String, c: u32) {
    let _ = write!(out, "\\x{{{c:X}}}");
}

fn is_surrogate(c: u32) -> bool {
    (0xD800..=0xDFFF).contains(&c)
}

fn push_lit(out: &mut String, c: u32) {
    match char::from_u32(c) {
        Some(ch) if ch.is_ascii_alphabetic() => out.push(ch),
        // Surrogat tidak pernah ada di teks UTF-8: literal itu tidak cocok dengan apa pun.
        _ if is_surrogate(c) => out.push_str("(?!)"),
        _ => push_hex(out, c),
    }
}

/// Rentang code point inklusif, terurut dan tidak bertumpuk sesudah [`normalize`].
type Ranges = Vec<(u32, u32)>;

const MAX_CP: u32 = 0x10_FFFF;

fn normalize(mut r: Ranges) -> Ranges {
    r.sort_unstable();
    let mut out: Ranges = Vec::with_capacity(r.len());
    for (lo, hi) in r {
        match out.last_mut() {
            Some(last) if lo <= last.1.saturating_add(1) => last.1 = last.1.max(hi),
            _ => out.push((lo, hi)),
        }
    }
    out
}

fn in_ranges(r: &[(u32, u32)], c: u32) -> bool {
    let i = r.partition_point(|&(lo, _)| lo <= c);
    i > 0 && r[i - 1].1 >= c
}

fn complement(r: &[(u32, u32)]) -> Ranges {
    let mut out = Vec::with_capacity(r.len() + 1);
    let mut next = 0u32;
    for &(lo, hi) in r {
        if lo > next {
            out.push((next, lo - 1));
        }
        next = hi.saturating_add(1);
    }
    if next <= MAX_CP {
        out.push((next, MAX_CP));
    }
    out
}

/// Code point yang memenuhi `pred`.
fn pred_ranges(pred: fn(char) -> bool) -> Ranges {
    let mut out: Ranges = Vec::new();
    for cp in 0..=MAX_CP {
        if char::from_u32(cp).is_some_and(pred) {
            match out.last_mut() {
                Some(last) if last.1 + 1 == cp => last.1 = cp,
                _ => out.push((cp, cp)),
            }
        }
    }
    out
}

/// Isi kelas (tanpa kurung); rentang surrogat dipotong (tidak ada di teks UTF-8).
fn push_ranges(out: &mut String, r: &[(u32, u32)]) {
    for &(lo, hi) in r {
        for (a, b) in [(lo, hi.min(0xD7FF)), (lo.max(0xE000), hi)] {
            if a <= b && !is_surrogate(a) {
                push_hex(out, a);
                if b > a {
                    out.push('-');
                    push_hex(out, b);
                }
            }
        }
    }
}

/// Kelas berkurung dari rentang (`(?!)` bila kosong, `(?s:.)` bila komplemen kosong).
fn emit_ranges(out: &mut String, neg: bool, r: &[(u32, u32)]) {
    let mut body = String::new();
    push_ranges(&mut body, r);
    match (body.is_empty(), neg) {
        (true, false) => out.push_str("(?!)"),
        (true, true) => out.push_str("(?s:.)"),
        (false, _) => {
            let _ = write!(out, "[{}{body}]", if neg { "^" } else { "" });
        }
    }
}

/// Rentang kategori `sre` positif (`CATEGORY_UNI_*`, atau ASCII dengan flag `a`), di-cache per proses.
fn cat_base(cat: Cat, ascii: bool) -> &'static [(u32, u32)] {
    static WORD: OnceLock<Ranges> = OnceLock::new();
    static DIGIT: OnceLock<Ranges> = OnceLock::new();
    static SPACE: OnceLock<Ranges> = OnceLock::new();
    match (cat, ascii) {
        (Cat::Digit | Cat::NotDigit, true) => &[(0x30, 0x39)],
        (Cat::Digit | Cat::NotDigit, false) => DIGIT.get_or_init(|| pred_ranges(py_isdecimal)),
        (Cat::Space | Cat::NotSpace, true) => &[(0x9, 0xD), (0x20, 0x20)],
        (Cat::Space | Cat::NotSpace, false) => SPACE.get_or_init(|| pred_ranges(is_py_space)),
        (Cat::Word | Cat::NotWord, true) => {
            &[(0x30, 0x39), (0x41, 0x5A), (0x5F, 0x5F), (0x61, 0x7A)]
        }
        (Cat::Word | Cat::NotWord, false) => WORD.get_or_init(|| pred_ranges(py_word_char)),
    }
}

fn cat_neg(cat: Cat) -> bool {
    matches!(cat, Cat::NotDigit | Cat::NotSpace | Cat::NotWord)
}

/// Kelas berkurung untuk kategori `sre`.
fn cat_class(cat: Cat, flags: u32) -> String {
    let mut body = String::new();
    push_ranges(&mut body, cat_base(cat, flags & F_A != 0));
    format!("[{}{body}]", if cat_neg(cat) { "^" } else { "" })
}

fn emit_set(out: &mut String, neg: bool, items: &[SetItem], flags: u32) {
    let mut body = String::new();
    for item in items {
        match *item {
            SetItem::Cat(cat) => body.push_str(&cat_class(cat, flags)),
            SetItem::Lit(c) => push_ranges(&mut body, &[(c, c)]),
            SetItem::Range(lo, hi) => push_ranges(&mut body, &[(lo, hi)]),
        }
    }
    match (body.is_empty(), neg) {
        (true, false) => out.push_str("(?!)"),
        (true, true) => out.push_str("(?s:.)"),
        (false, _) => {
            let _ = write!(out, "[{}{body}]", if neg { "^" } else { "" });
        }
    }
}

/// Nilai tabel run (awal, akhir, langkah, delta) untuk `c`.
fn case_get(table: &[(u32, u32, u32, i32)], c: u32) -> Option<u32> {
    let i = table.partition_point(|r| r.0 <= c);
    let (start, end, step, delta) = *table.get(i.checked_sub(1)?)?;
    let on_run = match step {
        0 => c == start,
        step => c <= end && (c - start).is_multiple_of(step),
    };
    if !on_run {
        return None;
    }
    u32::try_from(i64::from(c) + i64::from(delta)).ok()
}

/// Semua code point kunci tabel run, terurut.
fn case_keys(table: &[(u32, u32, u32, i32)]) -> Vec<u32> {
    let mut out = Vec::new();
    for &(start, end, step, _) in table {
        let mut c = start;
        loop {
            out.push(c);
            if step == 0 || c + step > end {
                break;
            }
            c += step;
        }
    }
    out
}

/// Lipat huruf `sre` untuk IGNORECASE (`_compiler.py:_compile`): Unicode (`_sre.unicode_tolower`,
/// `_sre.unicode_iscased`, `_EXTRA_CASES`) atau ASCII dengan flag `a` (`_sre.ascii_tolower`, tanpa `fixes`).
#[derive(Clone, Copy)]
struct Fold {
    ascii: bool,
}

const ASCII_UPPER: [u32; 26] = {
    let mut out = [0; 26];
    let mut i = 0;
    while i < 26 {
        out[i] = 0x41 + i as u32;
        i += 1;
    }
    out
};

impl Fold {
    fn of(flags: u32) -> Self {
        Self {
            ascii: flags & F_A != 0,
        }
    }

    /// `sre_lower_unicode`/`sre_lower_ascii`.
    fn lower(self, c: u32) -> u32 {
        if self.ascii {
            if (0x41..=0x5A).contains(&c) {
                c + 0x20
            } else {
                c
            }
        } else {
            case_get(case::LOWER, c).unwrap_or(c)
        }
    }

    /// `sre_upper_unicode` (hanya `RANGE_UNI_IGNORE`).
    fn upper(c: u32) -> u32 {
        case_get(case::UPPER, c).unwrap_or(c)
    }

    /// `_sre.unicode_iscased`/`_sre.ascii_iscased`.
    fn iscased(self, c: u32) -> bool {
        if self.ascii {
            c < 0x80 && u8::try_from(c).is_ok_and(|b| b.is_ascii_alphabetic())
        } else {
            self.lower(c) != c || Self::upper(c) != c
        }
    }

    /// `_EXTRA_CASES.get(c, ())` (kosong untuk ASCII).
    fn fixes(self, c: u32) -> &'static [u32] {
        if self.ascii {
            return &[];
        }
        case::EXTRA_CASES
            .binary_search_by_key(&c, |&(k, _)| k)
            .map_or(&[], |i| case::EXTRA_CASES[i].1)
    }

    /// Code point yang huruf kecilnya berbeda dari dirinya.
    fn keys(self) -> &'static [u32] {
        static KEYS: OnceLock<Vec<u32>> = OnceLock::new();
        if self.ascii {
            &ASCII_UPPER
        } else {
            KEYS.get_or_init(|| case_keys(case::LOWER))
        }
    }

    /// `any(map(iscased, range(lo, hi + 1)))`.
    fn any_cased(self, lo: u32, hi: u32) -> bool {
        static CASED: OnceLock<Vec<u32>> = OnceLock::new();
        if self.ascii {
            return [(0x41, 0x5A), (0x61, 0x7A)]
                .iter()
                .any(|&(a, b)| lo <= b && a <= hi);
        }
        let cased = CASED.get_or_init(|| {
            let mut v = case_keys(case::LOWER);
            v.extend(case_keys(case::UPPER));
            v.sort_unstable();
            v.dedup();
            v
        });
        let i = cased.partition_point(|&c| c < lo);
        cased.get(i).is_some_and(|&c| c <= hi)
    }

    /// Karakter teks yang huruf kecilnya ada di `q` (operand `*_UNI_IGNORE`/`*_IGNORE` diuji atas
    /// `sre_lower(ch)`): `(q - keys) ∪ {k ∈ keys : lower(k) ∈ q}`.
    fn preimage(self, q: &[(u32, u32)]) -> Ranges {
        let keys = self.keys();
        let mut out: Ranges = Vec::with_capacity(q.len() + 16);
        for &(lo, hi) in q {
            let mut next = lo;
            let first = keys.partition_point(|&k| k < lo);
            for &k in keys[first..].iter().take_while(|&&k| k <= hi) {
                if k > next {
                    out.push((next, k - 1));
                }
                next = k + 1;
            }
            if next <= hi {
                out.push((next, hi));
            }
        }
        out.extend(
            keys.iter()
                .filter(|&&k| in_ranges(q, self.lower(k)))
                .map(|&k| (k, k)),
        );
        normalize(out)
    }

    /// Literal IGNORECASE `(N)OT_LITERAL_(UNI_)IGNORE` atau `IN_UNI_IGNORE` dengan `fixes`: karakter yang
    /// huruf kecilnya `lower(c)` atau salah satu `fixes`-nya.
    fn literal(self, c: u32) -> Ranges {
        let lo = self.lower(c);
        let q = normalize(
            std::iter::once(lo)
                .chain(self.fixes(lo).iter().copied())
                .map(|k| (k, k))
                .collect(),
        );
        self.preimage(&q)
    }

    /// `_optimize_charset(charset, iscased, tolower, fixes)` lalu `IN_UNI_IGNORE`/`IN_IGNORE`: `None` bila
    /// `hascased` salah (`IN` biasa atas teks apa adanya), selain itu karakter teks yang huruf kecilnya memenuhi set
    /// (tanpa negasi).
    fn set(self, items: &[SetItem], flags: u32) -> Option<Ranges> {
        let mut charmap = vec![0u64; 0x10000 / 64];
        let mut mark = |c: u32| {
            if let Some(w) = charmap.get_mut((c / 64) as usize) {
                *w |= 1 << (c % 64);
            }
        };
        let (mut tail, mut hascased): (Ranges, bool) = (Vec::new(), false);
        for item in items {
            match *item {
                SetItem::Lit(v) => {
                    // `av = fixup(av)`; BMP > 0xFF dan non-BMP melewati ulang `fixup` (idempoten, diperiksa
                    // pembangkit tabel).
                    let av = self.lower(v);
                    if av <= 0xFFFF {
                        mark(av);
                        self.fixes(av).iter().for_each(|&k| mark(k));
                    } else {
                        tail.push((av, av));
                    }
                    hascased |= self.iscased(av);
                }
                SetItem::Range(lo, hi) => {
                    for i in lo..=hi.min(0xFFFF) {
                        let j = self.lower(i);
                        mark(j);
                        self.fixes(j).iter().for_each(|&k| mark(k));
                    }
                    if hi > 0xFFFF {
                        // Non-BMP: `RANGE_UNI_IGNORE` (Unicode) atau `RANGE` (ASCII), `hascased = True`.
                        tail.push((lo, hi));
                        if !self.ascii {
                            tail.extend(
                                case_keys(case::UPPER)
                                    .into_iter()
                                    .filter(|&x| (lo..=hi).contains(&Self::upper(x)))
                                    .map(|x| (x, x)),
                            );
                        }
                        hascased = true;
                    } else {
                        hascased |= self.any_cased(lo, hi);
                    }
                }
                SetItem::Cat(cat) => {
                    let base = cat_base(cat, flags & F_A != 0);
                    if cat_neg(cat) {
                        tail.extend(complement(base));
                    } else {
                        tail.extend_from_slice(base);
                    }
                }
            }
        }
        if !hascased {
            return None;
        }
        for (w, &bits) in charmap.iter().enumerate() {
            for b in 0..64u32 {
                if bits & (1 << b) != 0 {
                    let c = u32::try_from(w).unwrap_or(0) * 64 + b;
                    tail.push((c, c));
                }
            }
        }
        Some(self.preimage(&normalize(tail)))
    }
}

fn emit_at(out: &mut String, at: At, flags: u32) {
    let multiline = flags & F_M != 0;
    match at {
        At::Beginning if multiline => out.push_str("(?m:^)"),
        At::Beginning | At::BeginString => out.push_str("\\A"),
        At::End if multiline => out.push_str("(?m:$)"),
        // `AT_END`: akhir teks, atau sebelum `\n` yang menjadi karakter terakhir.
        At::End => out.push_str("(?=\\n?\\z)"),
        At::EndString => out.push_str("\\z"),
        At::Boundary | At::NonBoundary => {
            let w = cat_class(Cat::Word, flags);
            // `\b` gagal untuk teks kosong; sejak Python 3.14 `\B` cocok dengan teks kosong.
            if at == At::Boundary {
                let _ = write!(out, "(?:(?<={w})(?!{w})|(?<!{w})(?={w}))");
            } else {
                let _ = write!(out, "(?:(?<={w})(?={w})|(?<!{w})(?!{w}))");
            }
        }
    }
}

/// Ada grup penangkap di `nodes`.
fn has_group(nodes: &[Node]) -> bool {
    nodes.iter().any(|n| match n {
        Node::Sub(Some(_), ..) => true,
        Node::Sub(_, _, _, b) | Node::Atomic(b) | Node::Repeat(_, _, _, b) => has_group(b),
        Node::Assert { body, .. } => has_group(body),
        Node::Branch(alts) => alts.iter().any(|a| has_group(a)),
        Node::Cond(_, yes, no) => has_group(yes) || no.as_deref().is_some_and(has_group),
        _ => false,
    })
}

/// Ada syarat lebar nol di `nodes` (`At`, lookaround, `\\N`, `(?(N)..)`, `(?!)`): iterasi kosong yang melewatinya
/// hanya berhasil di posisi tertentu, jadi tangkapannya tidak selalu ditulis ulang oleh iterasi terakhir (VW-1).
fn has_zero_width_cond(nodes: &[Node]) -> bool {
    nodes.iter().any(|n| match n {
        Node::At(_) | Node::Assert { .. } | Node::GroupRef(_) | Node::Cond(..) | Node::Failure => {
            true
        }
        Node::Sub(_, _, _, b) | Node::Atomic(b) | Node::Repeat(_, _, _, b) => {
            has_zero_width_cond(b)
        }
        Node::Branch(alts) => alts.iter().any(|a| has_zero_width_cond(a)),
        _ => false,
    })
}

impl Emit<'_> {
    /// VW-1 (K-M5-85): `MAX_UNTIL`/`MIN_UNTIL` `_sre.c` menjalankan setiap iterasi wajib (count < min) tanpa memeriksa
    /// `last_ptr`, dan iterasi opsional pertama selalu dicoba (`last_ptr` masih NULL), jadi iterasi wajib yang kosong
    /// diikuti iterasi berikutnya dari posisi yang sama dan tangkapannya tetap. `RepeatEpsilonGr/Ng` `fancy-regex`
    /// (`count_after_empty_iteration`) menghitung iterasi kosong sebagai pemenuh semua iterasi wajib lalu keluar dari
    /// pengulangan, dan bila ekornya gagal mundur ke dalam iterasi itu. Akibat yang terlihat (Python 3.14.8, image
    /// oracle): tangkapan iterasi kosong hilang (`re.sub(r'(?:(?=(.))|.)+$', r'/x/\1', 'xa')` = `/x/x`, `fancy-regex`
    /// `/x/`; `(?:(^)|.)+\1$` pada `xa` cocok di Python saja; `(?:(x|)|a|z){2,}?b` pada `xab` memberi `<>` untuk
    /// `<\1>`, `fancy-regex` `<x>`), dan untuk min >= 2 juga hasil cocoknya (`(?:.|\B){3,}` pada `xa`: Python satu
    /// cocokan `xa`, `fancy-regex` dua cocokan `x`, `a`). Pengulangan tak terbatas yang isinya bisa kosong dengan
    /// min >= 2 (termasuk posesif), atau min 1 yang isinya memuat grup tangkap (posesif dikecualikan: setiap iterasinya
    /// atomik dan iterasi tambahan di posisi yang sama memberi tangkapan yang sama), di luar subset (D-4 S-WWW-13 saat
    /// simpan dan saat permintaan) bila isinya juga memuat syarat lebar nol ([`has_zero_width_cond`]) atau kuantornya
    /// malas (`MIN_UNTIL` mencoba ekor dulu, jadi tidak ada iterasi opsional terakhir yang menulis ulang grup:
    /// `(?:(y?)|\w)+?a$` pada `xa` memberi grup 1 `(0, 0)` di Python, tidak ikut di `fancy-regex`). Min 1 tanpa
    /// grup tangkap tetap di subset: iterasi kosong tidak meninggalkan jejak dan kedua mesin mundur ke alternatif yang
    /// sama. Min 1 dengan grup tetapi tanpa syarat lebar nol (`blog/(x|)+`, `(?:(x?)|.)+$`) juga tetap: jalur kosong
    /// berhasil di setiap posisi, jadi iterasi opsional terakhir menulis ulang grupnya di kedua mesin (famili korpus
    /// `g5b`, K-M5-85).
    fn check_empty_mandatory(
        &self,
        min: u64,
        max: u64,
        kind: Rep,
        body: &[Node],
    ) -> Result<(), PyReError> {
        if min == 0 || max != MAXREPEAT || width(body, self.gw).0 != 0 {
            return Ok(());
        }
        let group = match kind {
            Rep::Possessive => false,
            Rep::Lazy => has_group(body),
            Rep::Greedy => has_group(body) && has_zero_width_cond(body),
        };
        if min >= 2 || group {
            // STUB S-WWW-13 (VW-1, K-M5-85): iterasi wajib yang kosong `MAX_UNTIL`/`MIN_UNTIL` tidak ditiru.
            return Err(PyReError::Unsupported(EMPTY_MANDATORY.into()));
        }
        Ok(())
    }

    fn emit(&self, nodes: &[Node], flags: u32, out: &mut String) -> Result<(), PyReError> {
        let ignore = flags & F_I != 0;
        let fold = Fold::of(flags);
        for n in nodes {
            match n {
                Node::Lit(c) if ignore && fold.iscased(*c) => {
                    emit_ranges(out, false, &fold.literal(*c));
                }
                Node::NotLit(c) if ignore && fold.iscased(*c) => {
                    emit_ranges(out, true, &fold.literal(*c));
                }
                Node::Lit(c) => push_lit(out, *c),
                Node::NotLit(c) if is_surrogate(*c) => out.push_str("(?s:.)"),
                Node::NotLit(c) => {
                    out.push_str("[^");
                    push_hex(out, *c);
                    out.push(']');
                }
                Node::Any if flags & F_S != 0 => out.push_str("(?s:.)"),
                Node::Any => out.push_str("[^\\n]"),
                Node::In(neg, items) => match ignore.then(|| fold.set(items, flags)).flatten() {
                    Some(r) => emit_ranges(out, *neg, &r),
                    None => emit_set(out, *neg, items, flags),
                },
                Node::At(at) => emit_at(out, *at, flags),
                Node::Sub(group, add, del, body) => {
                    out.push_str(if group.is_some() { "(" } else { "(?:" });
                    self.emit(body, combine(flags, *add, *del), out)?;
                    out.push(')');
                }
                Node::Atomic(body) => {
                    out.push_str("(?>");
                    self.emit(body, flags, out)?;
                    out.push(')');
                }
                Node::Assert { behind, neg, body } => {
                    out.push_str(match (behind, neg) {
                        (false, false) => "(?=",
                        (false, true) => "(?!",
                        (true, false) => "(?<=",
                        (true, true) => "(?<!",
                    });
                    self.emit(body, flags, out)?;
                    out.push(')');
                }
                Node::Failure => out.push_str("(?!)"),
                Node::GroupRef(_) if ignore => {
                    // `GROUPREF_UNI_IGNORE` membandingkan `sre_lower` per karakter; `fancy-regex` memakai lipat
                    // huruf sederhana Unicode.
                    return Err(PyReError::Unsupported(
                        "regex dengan referensi grup dan flag IGNORECASE".into(),
                    ));
                }
                Node::GroupRef(g) => {
                    let _ = write!(out, "(?:\\{g})");
                }
                Node::Cond(g, yes, no) => {
                    let _ = write!(out, "(?({g})");
                    self.emit(yes, flags, out)?;
                    out.push('|');
                    self.emit(no.as_deref().unwrap_or_default(), flags, out)?;
                    out.push(')');
                }
                Node::Repeat(min, max, kind, body) if width(body, self.gw).1 == 0 => {
                    // Isi berlebar nol (asersi, jangkar, grup kosong): `sre` menjalankannya paling banyak sekali per
                    // posisi (`last_ptr` di `MAX_UNTIL`), `fancy-regex` menolak kuantor atas isi seperti itu.
                    if *max == 0 {
                        continue;
                    }
                    self.check_empty_mandatory(*min, *max, *kind, body)?;
                    let mut inner = String::new();
                    self.emit(body, flags, &mut inner)?;
                    let _ = match (*min, kind) {
                        (0, Rep::Greedy) => write!(out, "(?:{inner}|)"),
                        (0, Rep::Lazy) => write!(out, "(?:|{inner})"),
                        (0, Rep::Possessive) => write!(out, "(?>{inner}|)"),
                        // Iterasi wajib `POSSESSIVE_REPEAT` atomik (`_sre.c`: `DO_JUMP0` sampai `SUCCESS`).
                        (_, Rep::Possessive) => write!(out, "(?>{inner})"),
                        _ => write!(out, "(?:{inner})"),
                    };
                }
                Node::Repeat(min, max, kind, body) => {
                    self.check_empty_mandatory(*min, *max, *kind, body)?;
                    let nullable = width(body, self.gw).0 == 0;
                    let counted = *max != MAXREPEAT && *max > 1;
                    // Isi yang bisa kosong: `sre` menghentikan pengulangan sesudah iterasi opsional yang kosong
                    // (`last_ptr` `MAX_UNTIL`/`MIN_UNTIL`) dan menyimpan tangkapannya; mesin `regex` tidak menjalankan
                    // iterasi kosong itu. Penanda `(?=)` membuat pengulangan dijalankan mesin backtracking
                    // `fancy-regex` (`RepeatEpsilonGr`/`RepeatEpsilonNg` untuk batas atas tak hingga, sama dengan
                    // `sre`). Batas atas terhingga memakai `RepeatGr` tanpa cek iterasi kosong: tangkapan bisa
                    // berbeda, jadi isi bergrup di luar subset.
                    if nullable && counted && has_group(body) {
                        return Err(PyReError::Unsupported(
                            "regex dengan grup di dalam pengulangan terbatas yang bisa kosong"
                                .into(),
                        ));
                    }
                    let vm = (nullable && *max > 1) || (self.opts.counted_vm && counted);
                    // `POSSESSIVE_REPEAT` `_sre.c` menjalankan SETIAP iterasi secara atomik (`DO_JUMP0` sampai
                    // `SUCCESS`): iterasi wajib yang gagal tidak mundur ke iterasi sebelumnya. Kuantor posesif
                    // `fancy-regex` = grup atomik di sekeliling seluruh pengulangan, yang masih mundur antariterasi
                    // wajib (`(?:a|ab){2}+c$` pada `abac`: Python None, tanpa ini cocok). Untuk min <= 1 iterasi wajib
                    // paling banyak satu, jadi hasilnya sama tanpa pembungkus.
                    let atomic = *kind == Rep::Possessive && *min >= 2;
                    out.push_str(if vm { "(?:(?=)" } else { "(?:" });
                    if atomic {
                        out.push_str("(?>");
                    }
                    self.emit(body, flags, out)?;
                    if atomic {
                        out.push(')');
                    }
                    out.push(')');
                    let _ = match *max {
                        MAXREPEAT => write!(out, "{{{min},}}"),
                        max => write!(out, "{{{min},{max}}}"),
                    };
                    match kind {
                        Rep::Greedy => {}
                        Rep::Lazy => out.push('?'),
                        Rep::Possessive => out.push('+'),
                    }
                }
                Node::Branch(alts) => {
                    out.push_str("(?:");
                    for (i, a) in alts.iter().enumerate() {
                        if i > 0 {
                            out.push('|');
                        }
                        self.emit(a, flags, out)?;
                    }
                    out.push(')');
                }
            }
        }
        Ok(())
    }
}

/// Nama tipe Python nilai dokumen (`type(v).__name__`, modul untuk `datetime`).
fn py_type_name(v: &Value) -> &'static str {
    match v {
        Value::Null | Value::Json(Json::Null) => "NoneType",
        Value::Int(_) => "int",
        Value::Float(_) => "float",
        Value::Str(_) | Value::Json(Json::String(_)) => "str",
        Value::Date(_) => "datetime.date",
        Value::Datetime(_) => "datetime.datetime",
        Value::Time(_) => "datetime.timedelta",
        Value::Json(Json::Bool(_)) => "bool",
        Value::Json(Json::Number(n)) if n.is_f64() => "float",
        Value::Json(Json::Number(_)) => "int",
        Value::Json(Json::Array(_)) => "list",
        Value::Json(Json::Object(_)) => "dict",
    }
}

fn as_str(v: &Value) -> Option<&str> {
    match v {
        Value::Str(s) | Value::Json(Json::String(s)) => Some(s),
        _ => None,
    }
}

/// Pola aturan redirect: `source.strip("/ ") + "$"` (`resolve_redirect`, `validate_redirects`).
pub fn redirect_pattern(source: &str) -> String {
    format!("{}$", source.trim_matches(|c| c == '/' || c == ' '))
}

/// `validate_redirects` untuk satu baris: `source.strip("/ ")`, `re.compile(pattern)`, lalu `re.sub(pattern, target,
/// "")` (template di-parse hanya bila `target` str yang memuat backslash; selain str gagal di `_compile_template`).
/// `Err(Pattern(..) | Raise(..))` = `str(e)` yang dibungkus `frappe.throw` (`except Exception`). Sesudah galat
/// Python, pola juga diterjemahkan dan dibangun lewat [`compiled`] (fungsi dan batas yang sama dengan saat request,
/// K-M5-68 (1)): `Err(Unsupported(..))` = pola yang tidak bisa dievaluasi Karat (D-4 S-WWW-13 sebelum tulisan).
pub fn check_redirect(source: &Value, target: &Value) -> Result<(), PyReError> {
    let Some(source) = as_str(source) else {
        return Err(raise(format!(
            "'{}' object has no attribute 'strip'",
            py_type_name(source)
        )));
    };
    let text = redirect_pattern(source);
    let pattern = compile(&text)?;
    match target {
        _ if as_str(target).is_some_and(|t| !t.contains('\\')) => {}
        Value::Json(Json::Array(_)) => return Err(raise("unhashable type: 'list'")),
        Value::Json(Json::Object(_)) => return Err(raise("unhashable type: 'dict'")),
        _ => match as_str(target) {
            Some(t) => drop(pattern.parse_template(t)?),
            None => {
                return Err(raise(format!(
                    "decoding to str: need a bytes-like object, {} found",
                    py_type_name(target)
                )));
            }
        },
    }
    compiled(&text).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn err(p: &str) -> String {
        match compile(p) {
            Err(PyReError::Pattern(s)) => format!("PatternError: {s}"),
            Err(PyReError::Raise(s)) => s,
            other => format!("{other:?}"),
        }
    }

    fn pat(s: &str) -> PyReError {
        PyReError::Pattern(s.into())
    }

    /// IGNORECASE per titik kode sama dengan `re.fullmatch(f + re.escape(chr(c)), chr(d))` Python 3.14.8 (baris
    /// `ci` korpus `oracle/scripts/gen_redirect_regex_corpus.py`, K-M5-68 (2)): himpunan yang diterjemahkan untuk
    /// setiap anggota domain, dan regex utuh (terjemahan lalu `fancy-regex`) untuk satu dari tujuh baris.
    #[test]
    fn lipat_huruf_sama_dengan_python() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../karat-desk/tests/data/redirect_regex_corpus.jsonl"
        );
        let text = std::fs::read_to_string(path).unwrap();
        let cps = |v: &Json| -> Vec<u32> {
            v.as_array()
                .unwrap()
                .iter()
                .map(|x| u32::try_from(x.as_u64().unwrap()).unwrap())
                .collect()
        };
        let (mut domain, mut rows, mut beda) = (Vec::new(), 0, Vec::new());
        for line in text.lines() {
            let row: Json = serde_json::from_str(line).unwrap();
            match row["k"].as_str() {
                Some("ci-domain") => domain = cps(&row["d"]),
                Some("ci") => {
                    let flags = row["f"].as_str().unwrap();
                    let c = u32::try_from(row["c"].as_u64().unwrap()).unwrap();
                    let want: HashSet<u32> = cps(&row["m"]).into_iter().collect();
                    let fold = Fold {
                        ascii: flags == "(?ai)",
                    };
                    let got = if fold.iscased(c) {
                        fold.literal(c)
                    } else {
                        vec![(c, c)]
                    };
                    for &d in &domain {
                        if in_ranges(&got, d) != want.contains(&d) {
                            beda.push(format!("{flags} U+{c:04X} vs U+{d:04X}"));
                        }
                    }
                    if rows % 7 == 0 {
                        let ch = char::from_u32(c).unwrap();
                        let re = compiled(&format!("{flags}{ch}\\Z")).unwrap();
                        for &d in &domain {
                            let text = char::from_u32(d).unwrap().to_string();
                            if re.match_spans(&text).unwrap().is_some() != want.contains(&d) {
                                beda.push(format!("regex {flags} U+{c:04X} vs U+{d:04X}"));
                            }
                        }
                    }
                    rows += 1;
                }
                _ => {}
            }
        }
        assert!(
            rows > 3000 && domain.len() > 2000,
            "{rows} {}",
            domain.len()
        );
        assert!(
            beda.is_empty(),
            "{} beda: {:?}",
            beda.len(),
            &beda[..beda.len().min(20)]
        );
    }

    /// K-M5-68 (1): `check_redirect` (simpan, `validate_redirects`) membangun pola lewat [`compiled`] yang sama dengan
    /// request (`resolve_redirect`), jadi pola yang lolos simpan selalu bisa dievaluasi dan pola yang tidak bisa
    /// dievaluasi ditolak (D-4 S-WWW-13) sebelum tulisan. Sebelum G4-fix-j `(?i)` ditolak saat simpan, dan
    /// `[\w.-]{1,255}` lolos simpan tetapi gagal build saat request.
    #[test]
    fn simpan_dan_request_memakai_build_yang_sama() {
        let s = |v: &str| Value::from(v);
        for src in [
            "(?i)kt-old-page",
            "blog/(x|)+",
            "(a*)*foo",
            "s/[\\w.-]{1,255}",
            "slug/[\\w-]{1,500}",
            "(?i)k\u{212a}\u{17f}",
        ] {
            assert_eq!(check_redirect(&s(src), &s("/login")), Ok(()), "{src}");
            assert!(compiled(&redirect_pattern(src)).is_ok(), "{src}");
        }
        for src in ["(?i)(a)\\1", "(x|){0,3}", "\\N{LATIN SMALL LETTER A}"] {
            let save = check_redirect(&s(src), &s("/login"));
            assert!(
                matches!(save, Err(PyReError::Unsupported(_))),
                "{src}: {save:?}"
            );
            assert_eq!(compiled(&redirect_pattern(src)).err(), save.err(), "{src}");
        }
    }

    /// Teks galat dari image oracle (`re.compile`, Python 3.14.8).
    #[test]
    fn galat_seperti_python() {
        assert_eq!(
            err("("),
            "PatternError: missing ), unterminated subpattern at position 0"
        );
        assert_eq!(
            err("a\nb("),
            "PatternError: missing ), unterminated subpattern at position 3 (line 2, column 2)"
        );
        // OverflowError dan ValueError, bukan re.error.
        assert_eq!(err("a{99999999999}"), "the repetition number is too large");
        assert_eq!(err("(?a)(?u)"), "ASCII and UNICODE flags are incompatible");
        assert_eq!(
            err("(?<=a|bc)"),
            "PatternError: look-behind requires fixed-width pattern"
        );
        assert_eq!(
            err("\\"),
            "PatternError: bad escape (end of pattern) at position 0"
        );
        assert_eq!(err("a**"), "PatternError: multiple repeat at position 2");
        assert_eq!(err("^*"), "PatternError: nothing to repeat at position 1");
        // Sisa sanitize_html atas `(?P<nama>...)` (tag `<nama>` dibuang sebelum disimpan).
        assert_eq!(
            err("kt-named/(?P\\w+)$"),
            "PatternError: unknown extension ?P\\w at position 10"
        );
    }

    #[test]
    fn template_dan_baris_redirect() {
        let p = compile("(?P<x>a)(b)$").unwrap();
        assert_eq!(
            p.parse_template(r"/\g<x>/\2\n").unwrap(),
            [
                TItem::Lit("/".into()),
                TItem::Group(1),
                TItem::Lit("/".into()),
                TItem::Group(2),
                TItem::Lit("\n".into())
            ]
        );
        assert_eq!(
            p.parse_template(r"\g<y>"),
            Err(raise("unknown group name 'y'"))
        );
        assert_eq!(
            p.parse_template(r"\3"),
            Err(pat("invalid group reference 3 at position 1"))
        );
        let s = |v: &str| Value::from(v);
        assert_eq!(
            check_redirect(&Value::Null, &s("x")),
            Err(raise("'NoneType' object has no attribute 'strip'"))
        );
        assert_eq!(
            check_redirect(&s("a"), &Value::Int(5)),
            Err(raise(
                "decoding to str: need a bytes-like object, int found"
            ))
        );
        assert_eq!(
            check_redirect(&s("/"), &s(r"\1")),
            Err(pat("invalid group reference 1 at position 1"))
        );
        assert!(check_redirect(&s("/blog/(.*)"), &s(r"/news/\1")).is_ok());
    }

    /// VW-1, VW-2 (K-M5-85, G4-fix-j gelombang 5b) dan pengulangan posesif berhitung: hasil Python 3.14.8 (image
    /// oracle, famili korpus `g5b` `oracle/scripts/gen_redirect_regex_corpus.py`) ditiru, atau pola di luar subset
    /// (D-4 S-WWW-13) bila `fancy-regex` memberi hasil lain.
    #[test]
    fn g5b_iterasi_wajib_kosong_flag_lokal_posesif() {
        let unsup = |p: &str| match PyRegex::new(p) {
            Err(PyReError::Unsupported(m)) => m,
            other => format!("{:?}", other.map(|_| "ok")),
        };
        // VW-1: tangkapan iterasi wajib yang kosong (Python `/x/x`, `fancy-regex` `/x/`) dan min >= 2 tanpa grup
        // (`(?:.|\B){3,}` pada `xa`: Python satu cocokan `xa`).
        for p in [
            r"(?:(?=(.))|.)+$",
            r"(?:(?<=(x))|.)+$",
            r"(?:(?=(.))|.)+?",
            r"(?:(?=(.))|.){1,}",
            r"(?:(?=(.))|.){2,}",
            r"(?:(^)|.)+\1$",
            r"(?:(^)|.)+(?(1)|z)$",
            r"(?:(^)|.)+$",
            r"(?:(x|)|a|z){2,}?b",
            r"(?:.|\B){3,}",
            r"(?:.|\B){2,}+",
            r"(?:(y?)|\w)+?a$",
        ] {
            assert_eq!(unsup(p), EMPTY_MANDATORY, "{p}");
        }
        // Tetap di subset: min 0, isi tak bisa kosong, min 1 tanpa grup, posesif min 1, batas atas terhingga tanpa
        // grup.
        for (p, x, want) in [
            (r"(?:(?=(.))|.)*$", "xa", true),
            (r"(?:(?=(.))|.)++", "xa", true),
            (r"(?:(a)|b)+$", "ab", true),
            (r"(?:\B|.)+$", "xa", true),
            (r"(?:\B|.){1,3}$", "xa", true),
            (r"(?:(x?)|.)+$", "ab", true),
            (r"blog/(x|)+$", "blog/xx", true),
        ] {
            let re = PyRegex::new(p).unwrap_or_else(|e| panic!("{p}: {e:?}"));
            assert_eq!(re.is_match(x), Ok(want), "{p}");
        }
        assert_eq!(
            PyRegex::new(r"(?:(?=(.))|.)*$")
                .and_then(|re| re.sub(r"/x/\1", "xa"))
                .as_deref(),
            Ok("/x//x/")
        );
        // VW-2: prefix charset `_compile_info` dengan flag global.
        for p in [
            r"(?a:\W)x",
            r"(?a)(?u:\w)x",
            r"(?a)(?u:\d)x",
            r"(?a)(?u:\s)x",
            r"(?a:[^\w])x",
            r"(?a:\W|y)x",
            r"(?a:\Wx|\Wy)",
            r"((?a:\W))x",
            r"(?:(?a:\W))x",
            r"(?i)(?a:\W)x",
            r"(?a:\S)x",
            r"(?a:\D)x",
        ] {
            assert_eq!(unsup(p), LOCAL_TYPE_CHARSET, "{p}");
        }
        for p in [
            r"(?a:\w)x",
            r"(?a:[^\W])x",
            r"(?a:\W)*x",
            r"(?a)(?u:\W)x",
            r"x(?a:\W)",
        ] {
            assert!(PyRegex::new(p).is_ok(), "{p}");
        }
        // `POSSESSIVE_REPEAT`: setiap iterasi atomik (Python `re.match(r'(?:a|ab){2}+c$', 'abac')` = None).
        for (p, x, want) in [
            (r"(?:a|ab){2}+c$", "abac", false),
            (r"(?:a|ab){2,}+c$", "abac", false),
            (r"(?:x|xy){2,}+$", "xyx", false),
            (r"(?:ab|a){2}+c$", "abac", true),
            (r"(?:a|ab)++c$", "abc", false),
        ] {
            let re = PyRegex::new(p).unwrap_or_else(|e| panic!("{p}: {e:?}"));
            assert_eq!(re.is_match(x), Ok(want), "{p} {x}");
        }
    }
}
