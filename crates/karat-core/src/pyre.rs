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
//! Python. Pencocokan `re.match`/`re.sub` ada di `karat-desk` (`www/redirect.rs`, dependency `fancy-regex`).
//! Di luar subset ([`PyReError::Unsupported`], D-4 baris S-WWW-13 di pemanggil): flag IGNORECASE (lipat huruf
//! `sre`), escape `\N{...}` (basis data nama Unicode), nama grup non-ASCII (`str.isidentifier`), dan sarang grup
//! lebih dari [`MAX_DEPTH`] (Python sendiri `RecursionError` di sekitar 450).

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::OnceLock;

use serde_json::Value as Json;

use crate::Value;
use crate::pystr::{is_py_space, py_isalpha, py_isdecimal, py_word_char, repr_str};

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
#[derive(Debug, Clone)]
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
        let mut out = String::new();
        emit(&self.nodes, self.flags, &self.groupwidths, &mut out)?;
        Ok(out)
    }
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

/// Isi kelas (tanpa kurung) untuk karakter yang memenuhi `pred`.
fn ranges_of(pred: fn(char) -> bool) -> String {
    fn flush(out: &mut String, r: Option<(u32, u32)>) {
        if let Some((lo, hi)) = r {
            push_hex(out, lo);
            if hi > lo {
                out.push('-');
                push_hex(out, hi);
            }
        }
    }
    let mut out = String::new();
    let mut run: Option<(u32, u32)> = None;
    for cp in 0..=0x10FFFFu32 {
        if char::from_u32(cp).is_some_and(pred) {
            run = match run {
                Some((lo, hi)) if hi + 1 == cp => Some((lo, cp)),
                other => {
                    flush(&mut out, other);
                    Some((cp, cp))
                }
            };
        }
    }
    flush(&mut out, run);
    out
}

/// Kelas berkurung untuk kategori `sre` (`CATEGORY_UNI_*` atau ASCII dengan flag `a`).
fn cat_class(cat: Cat, flags: u32) -> String {
    static WORD: OnceLock<String> = OnceLock::new();
    static DIGIT: OnceLock<String> = OnceLock::new();
    static SPACE: OnceLock<String> = OnceLock::new();
    let ascii = flags & F_A != 0;
    let body = match cat {
        Cat::Digit | Cat::NotDigit if ascii => "0-9".to_owned(),
        Cat::Digit | Cat::NotDigit => DIGIT.get_or_init(|| ranges_of(py_isdecimal)).clone(),
        Cat::Space | Cat::NotSpace if ascii => "\\x{9}-\\x{D}\\x{20}".to_owned(),
        Cat::Space | Cat::NotSpace => SPACE.get_or_init(|| ranges_of(is_py_space)).clone(),
        Cat::Word | Cat::NotWord if ascii => "0-9A-Za-z_".to_owned(),
        Cat::Word | Cat::NotWord => WORD.get_or_init(|| ranges_of(py_word_char)).clone(),
    };
    let neg = matches!(cat, Cat::NotDigit | Cat::NotSpace | Cat::NotWord);
    format!("[{}{body}]", if neg { "^" } else { "" })
}

fn emit_set(out: &mut String, neg: bool, items: &[SetItem], flags: u32) {
    let mut body = String::new();
    for item in items {
        let (lo, hi) = match *item {
            SetItem::Cat(cat) => {
                body.push_str(&cat_class(cat, flags));
                continue;
            }
            SetItem::Lit(c) => (c, c),
            SetItem::Range(lo, hi) => (lo, hi),
        };
        // Potong rentang surrogat (tidak ada di teks UTF-8).
        for (a, b) in [(lo, hi.min(0xD7FF)), (lo.max(0xE000), hi)] {
            if a <= b && !is_surrogate(a) {
                push_hex(&mut body, a);
                if b > a {
                    body.push('-');
                    push_hex(&mut body, b);
                }
            }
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

fn emit(
    nodes: &[Node],
    flags: u32,
    gw: &[Option<Width>],
    out: &mut String,
) -> Result<(), PyReError> {
    if flags & F_I != 0 && !nodes.is_empty() {
        return Err(PyReError::Unsupported(
            "regex dengan flag IGNORECASE".into(),
        ));
    }
    for n in nodes {
        match n {
            Node::Lit(c) => push_lit(out, *c),
            Node::NotLit(c) if is_surrogate(*c) => out.push_str("(?s:.)"),
            Node::NotLit(c) => {
                out.push_str("[^");
                push_hex(out, *c);
                out.push(']');
            }
            Node::Any if flags & F_S != 0 => out.push_str("(?s:.)"),
            Node::Any => out.push_str("[^\\n]"),
            Node::In(neg, items) => emit_set(out, *neg, items, flags),
            Node::At(at) => emit_at(out, *at, flags),
            Node::Sub(group, add, del, body) => {
                out.push_str(if group.is_some() { "(" } else { "(?:" });
                emit(body, combine(flags, *add, *del), gw, out)?;
                out.push(')');
            }
            Node::Atomic(body) => {
                out.push_str("(?>");
                emit(body, flags, gw, out)?;
                out.push(')');
            }
            Node::Assert { behind, neg, body } => {
                out.push_str(match (behind, neg) {
                    (false, false) => "(?=",
                    (false, true) => "(?!",
                    (true, false) => "(?<=",
                    (true, true) => "(?<!",
                });
                emit(body, flags, gw, out)?;
                out.push(')');
            }
            Node::Failure => out.push_str("(?!)"),
            Node::GroupRef(g) => {
                let _ = write!(out, "(?:\\{g})");
            }
            Node::Cond(g, yes, no) => {
                let _ = write!(out, "(?({g})");
                emit(yes, flags, gw, out)?;
                out.push('|');
                emit(no.as_deref().unwrap_or_default(), flags, gw, out)?;
                out.push(')');
            }
            Node::Repeat(min, max, kind, body) if width(body, gw).1 == 0 => {
                // Isi berlebar nol (asersi, jangkar, grup kosong): `sre` menjalankannya paling banyak sekali per
                // posisi (`last_ptr` di `MAX_UNTIL`), `fancy-regex` menolak kuantor atas isi seperti itu.
                if *max == 0 {
                    continue;
                }
                let mut inner = String::new();
                emit(body, flags, gw, &mut inner)?;
                let _ = match (*min, kind) {
                    (0, Rep::Greedy) => write!(out, "(?:{inner}|)"),
                    (0, Rep::Lazy) => write!(out, "(?:|{inner})"),
                    (0, Rep::Possessive) => write!(out, "(?>{inner}|)"),
                    _ => write!(out, "(?:{inner})"),
                };
            }
            Node::Repeat(min, max, kind, body) => {
                // `sre` menyimpan tangkapan iterasi kosong terakhir (`(a|)+` pada "a": grup 1 = ""), mesin
                // `regex`/`fancy-regex` tidak menjalankan iterasi kosong itu.
                if *max > 1 && width(body, gw).0 == 0 && has_group(body) {
                    return Err(PyReError::Unsupported(
                        "regex dengan grup di dalam pengulangan yang bisa kosong".into(),
                    ));
                }
                out.push_str("(?:");
                emit(body, flags, gw, out)?;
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
                    emit(a, flags, gw, out)?;
                }
                out.push(')');
            }
        }
    }
    Ok(())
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
/// `Err(Pattern(..) | Raise(..))` = `str(e)` yang dibungkus `frappe.throw` (`except Exception`).
pub fn check_redirect(source: &Value, target: &Value) -> Result<(), PyReError> {
    let Some(source) = as_str(source) else {
        return Err(raise(format!(
            "'{}' object has no attribute 'strip'",
            py_type_name(source)
        )));
    };
    let pattern = compile(&redirect_pattern(source))?;
    match target {
        _ if as_str(target).is_some_and(|t| !t.contains('\\')) => Ok(()),
        Value::Json(Json::Array(_)) => Err(raise("unhashable type: 'list'")),
        Value::Json(Json::Object(_)) => Err(raise("unhashable type: 'dict'")),
        _ => match as_str(target) {
            Some(t) => pattern.parse_template(t).map(drop),
            None => Err(raise(format!(
                "decoding to str: need a bytes-like object, {} found",
                py_type_name(target)
            ))),
        },
    }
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
}
