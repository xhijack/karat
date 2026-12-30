//! The HTML tree of `lxml.etree.HTMLParser` 6.1.3 and `etree.tostring(method="html", pretty_print=True)`, which
//! Premailer uses to rewrite the email HTML.
//!
//! A behaviour port of libxml2 2.14.6 (`HTMLparser.c`, `SAX2.c`, `HTMLtree.c`, `entities.c`; MIT license, see
//! `THIRD_PARTY_NOTICES.md`) for lxml's default options: the old style tree (elements implied and closed
//! automatically), without CDATA nodes, without the `huge_tree` option. The input is always valid UTF-8, so there is no
//! encoding detection.

use karat_core::html::entity_prefix;
use std::collections::HashSet;

/// The greatest tree depth (`nodePush`, `XML_MAX_...` 256 nodes). The next element stops the parser: the rest of
/// the document is lost, same as upstream.
const MAX_DEPTH: usize = 256;
/// `HTML_PARSER_BUFFER_SIZE`: the bytes of a tag or attribute name that are kept.
const NAME_BYTES: usize = 100;

pub(crate) const DOCUMENT: usize = 0;

#[derive(Debug)]
pub(crate) enum Kind {
    Document,
    Element {
        name: String,
        /// The value `None`: an attribute without `=`.
        attrs: Vec<(String, Option<String>)>,
    },
    Text(String),
    Comment(String),
}

#[derive(Debug)]
pub(crate) struct Node {
    pub kind: Kind,
    pub parent: usize,
    pub children: Vec<usize>,
}

#[derive(Debug)]
pub(crate) struct Tree {
    pub nodes: Vec<Node>,
    /// PUBLIC and SYSTEM from the DOCTYPE; `None` if the source has none.
    doctype: Option<(Option<String>, Option<String>)>,
}

impl Tree {
    /// `None` if there is not a single element (`etree.fromstring` gives `None`).
    pub fn parse(html: &str) -> Option<Tree> {
        let mut parser = Parser {
            text: html,
            pos: 0,
            tree: Tree {
                nodes: vec![Node {
                    kind: Kind::Document,
                    parent: DOCUMENT,
                    children: Vec::new(),
                }],
                doctype: None,
            },
            open: Vec::new(),
            mode: Mode::Content,
            seen: Seen::Nothing,
            ignored: 0,
            stopped: false,
        };
        parser.document();
        let tree = parser.tree;
        tree.nodes[DOCUMENT]
            .children
            .iter()
            .any(|&i| tree.name(i).is_some())
            .then_some(tree)
    }

    /// `getroot()`: the first element of the document.
    pub fn root(&self) -> usize {
        let children = &self.nodes[DOCUMENT].children;
        children
            .iter()
            .copied()
            .find(|&i| self.name(i).is_some())
            .unwrap_or(DOCUMENT)
    }

    pub fn name(&self, i: usize) -> Option<&str> {
        match &self.nodes[i].kind {
            Kind::Element { name, .. } => Some(name),
            _ => None,
        }
    }

    pub fn attr(&self, i: usize, name: &str) -> Option<&str> {
        match &self.nodes[i].kind {
            Kind::Element { attrs, .. } => attrs
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.as_deref().unwrap_or_default()),
            _ => None,
        }
    }

    pub fn attr_count(&self, i: usize) -> usize {
        match &self.nodes[i].kind {
            Kind::Element { attrs, .. } => attrs.len(),
            _ => 0,
        }
    }

    /// `element.attrib[name] = value`: an old attribute is replaced in place, a new one goes at the end.
    pub fn set_attr(&mut self, i: usize, name: &str, value: String) {
        if let Kind::Element { attrs, .. } = &mut self.nodes[i].kind {
            match attrs.iter_mut().find(|(k, _)| k == name) {
                Some((_, v)) => *v = Some(value),
                None => attrs.push((name.to_owned(), Some(value))),
            }
        }
    }

    pub fn remove_attr(&mut self, i: usize, name: &str) {
        if let Kind::Element { attrs, .. } = &mut self.nodes[i].kind {
            attrs.retain(|(k, _)| k != name);
        }
    }

    /// The elements below the root (including the root), in document order.
    pub fn elements(&self) -> Vec<usize> {
        let mut out = Vec::new();
        let mut stack = vec![self.root()];
        while let Some(i) = stack.pop() {
            if self.name(i).is_some() {
                out.push(i);
                stack.extend(self.nodes[i].children.iter().rev().copied());
            }
        }
        out
    }

    /// `element.text`: the text before the first child that is not text.
    pub fn text(&self, i: usize) -> &str {
        match self.nodes[i].children.first().map(|&c| &self.nodes[c].kind) {
            Some(Kind::Text(text)) => text,
            _ => "",
        }
    }

    /// `element.text = text`.
    pub fn set_text(&mut self, i: usize, text: String) {
        let nodes = &self.nodes;
        let first = nodes[i].children.first();
        let has_text = first.is_some_and(|&c| matches!(nodes[c].kind, Kind::Text(_)));
        let new = self.push(Kind::Text(text), i);
        self.nodes[i]
            .children
            .splice(..usize::from(has_text), [new]);
    }

    fn push(&mut self, kind: Kind, parent: usize) -> usize {
        self.nodes.push(Node {
            kind,
            parent,
            children: Vec::new(),
        });
        self.nodes.len() - 1
    }

    /// A new element that is not linked yet.
    pub fn new_element(&mut self, name: &str, attrs: Vec<(String, Option<String>)>) -> usize {
        let name = name.to_owned();
        self.push(Kind::Element { name, attrs }, DOCUMENT)
    }

    pub fn append(&mut self, parent: usize, child: usize) {
        self.nodes[child].parent = parent;
        self.nodes[parent].children.push(child);
    }

    /// `parent.insert(0, child)`: in front of the first child that is not text.
    pub fn insert_first(&mut self, parent: usize, child: usize) {
        self.nodes[child].parent = parent;
        let children = &self.nodes[parent].children;
        let at = children
            .iter()
            .position(|&c| !matches!(self.nodes[c].kind, Kind::Text(_)))
            .unwrap_or(children.len());
        self.nodes[parent].children.insert(at, child);
    }

    /// `parent.remove(element)` for every element: the text after it (`tail`) is removed too.
    pub fn remove(&mut self, elements: &HashSet<usize>) {
        let parents: HashSet<usize> = elements.iter().map(|&i| self.nodes[i].parent).collect();
        for parent in parents {
            let mut children = std::mem::take(&mut self.nodes[parent].children);
            let mut is_tail = false;
            children.retain(|c| {
                let is_removed = elements.contains(c);
                let is_text = matches!(self.nodes[*c].kind, Kind::Text(_));
                let is_kept = !is_removed && !(is_tail && is_text);
                is_tail = is_removed;
                is_kept
            });
            self.nodes[parent].children = children;
        }
    }

    /// `docinfo.doctype`. A document without a DOCTYPE gets the libxml2 default.
    pub fn doctype(&self) -> String {
        let (public, system) = match &self.doctype {
            Some((public, system)) => (public.as_deref(), system.as_deref()),
            None => (
                Some("-//W3C//DTD HTML 4.0 Transitional//EN"),
                Some("http://www.w3.org/TR/REC-html40/loose.dtd"),
            ),
        };
        let root = self.name(self.root()).unwrap_or_default();
        let system = system
            .filter(|s| !s.is_empty())
            .map(|s| match s.contains('"') {
                true => format!("'{s}'"),
                false => format!("\"{s}\""),
            });
        match (public.filter(|p| !p.is_empty()), system) {
            (Some(public), Some(system)) => {
                format!("<!DOCTYPE {root} PUBLIC \"{public}\" {system}>")
            }
            (Some(public), None) => format!("<!DOCTYPE {root} PUBLIC \"{public}\">"),
            (None, Some(system)) => format!("<!DOCTYPE {root} SYSTEM {system}>"),
            (None, None) => format!("<!DOCTYPE {root}>"),
        }
    }

    /// `etree.tostring(root, method="html", pretty_print=True)`. `doctype`: write the document (`getroottree()`), not
    /// only its root element.
    pub fn serialize(&self, doctype: bool) -> String {
        let mut out = String::new();
        let root = self.root();
        let siblings = &self.nodes[DOCUMENT].children;
        let at = siblings.iter().position(|&i| i == root).unwrap_or(0);
        let is_comment = |i: &&usize| matches!(self.nodes[**i].kind, Kind::Comment(_));
        if doctype {
            out.push_str(&self.doctype());
            out.push('\n');
            let before = siblings[..at].iter().rev().take_while(is_comment).count();
            for &i in &siblings[at - before..at] {
                self.write(i, None, &mut out);
                out.push('\n');
            }
        }
        self.write(root, None, &mut out);
        if doctype {
            for &i in siblings
                .get(at + 1..)
                .unwrap_or_default()
                .iter()
                .filter(is_comment)
            {
                out.push('\n');
                self.write(i, None, &mut out);
            }
        }
        out.push('\n');
        out
    }

    fn is_text(&self, i: usize) -> bool {
        matches!(self.nodes[i].kind, Kind::Text(_))
    }

    /// `htmlNodeDumpFormatOutput`. The depth is limited by [`MAX_DEPTH`]. `parent`: the name of the parent element.
    fn write(&self, i: usize, parent: Option<&str>, out: &mut String) {
        let children = &self.nodes[i].children;
        match &self.nodes[i].kind {
            Kind::Document => {}
            Kind::Text(text) => match parent {
                Some("script" | "style") => out.push_str(text),
                _ => escape_text(text, out),
            },
            Kind::Comment(text) => {
                out.push_str("<!--");
                out.push_str(text);
                out.push_str("-->");
            }
            Kind::Element { name, attrs } => {
                out.push('<');
                out.push_str(name);
                for (key, value) in attrs {
                    write_attr(name, key, value.as_deref(), out);
                }
                out.push('>');
                if is_empty(name) || (children.is_empty() && name == "li") {
                    return;
                }
                let breaks = is_block(name) && !name.starts_with('p') && children.len() > 1;
                if breaks && !self.is_text(children[0]) {
                    out.push('\n');
                }
                for (n, &child) in children.iter().enumerate() {
                    self.write(child, Some(name), out);
                    let next = children.get(n + 1);
                    if next.is_some_and(|&c| !self.is_text(c))
                        && self.name(child).is_some_and(is_block)
                        && !name.starts_with('p')
                    {
                        out.push('\n');
                    }
                }
                if breaks && children.last().is_some_and(|&c| !self.is_text(c)) {
                    out.push('\n');
                }
                out.push_str("</");
                out.push_str(name);
                out.push('>');
            }
        }
    }
}

/// Elements without an end tag (`html40ElementTable`, column `empty`).
fn is_empty(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "basefont"
            | "br"
            | "col"
            | "frame"
            | "hr"
            | "img"
            | "input"
            | "isindex"
            | "link"
            | "meta"
            | "param"
    )
}

/// Elements that `html40ElementTable` knows and that are not `isinline`: newlines may be added around them.
fn is_block(name: &str) -> bool {
    matches!(
        name,
        "address"
            | "area"
            | "base"
            | "blockquote"
            | "body"
            | "caption"
            | "center"
            | "col"
            | "colgroup"
            | "dd"
            | "dir"
            | "div"
            | "dl"
            | "dt"
            | "fieldset"
            | "form"
            | "frame"
            | "frameset"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "head"
            | "hr"
            | "html"
            | "isindex"
            | "legend"
            | "li"
            | "link"
            | "menu"
            | "meta"
            | "noembed"
            | "noframes"
            | "noscript"
            | "ol"
            | "optgroup"
            | "option"
            | "p"
            | "param"
            | "plaintext"
            | "pre"
            | "style"
            | "table"
            | "tbody"
            | "td"
            | "tfoot"
            | "th"
            | "thead"
            | "title"
            | "tr"
            | "ul"
    )
}

/// `htmlIsBooleanAttr`: written without a value.
fn is_boolean(name: &str) -> bool {
    const NAMES: [&str; 13] = [
        "checked", "compact", "declare", "defer", "disabled", "ismap", "multiple", "nohref",
        "noresize", "noshade", "nowrap", "readonly", "selected",
    ];
    NAMES.contains(&name)
}

/// The new tag `new` closes the open element `old` (`htmlStartClose`).
fn closes(old: &str, new: &str) -> bool {
    let list: &[&str] = match old {
        "a" => &["a", "fieldset", "table", "td", "th"],
        "address" => &["dd", "dl", "dt", "form", "li", "ul"],
        "b" | "i" => &["center", "p", "td", "th"],
        "big" | "s" | "small" | "strike" | "tt" => &["p"],
        "caption" | "col" => &["col", "colgroup", "tbody", "tfoot", "thead", "tr"],
        "colgroup" => &["colgroup", "tbody", "tfoot", "thead", "tr"],
        "dd" => &["dt"],
        "dir" | "menu" => &["dd", "dl", "dt", "form", "ul"],
        "dl" => &["form", "li"],
        "dt" => &["dd", "dl"],
        "font" => &["center", "td", "th"],
        "form" | "hr" | "ol" => &["form"],
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => &["fieldset", "form", "li", "p", "table"],
        "head" => &[
            "a",
            "abbr",
            "acronym",
            "address",
            "b",
            "bdo",
            "big",
            "blockquote",
            "body",
            "br",
            "center",
            "cite",
            "code",
            "dd",
            "dfn",
            "dir",
            "div",
            "dl",
            "dt",
            "em",
            "fieldset",
            "font",
            "form",
            "frameset",
            "h1",
            "h2",
            "h3",
            "h4",
            "h5",
            "h6",
            "hr",
            "i",
            "iframe",
            "img",
            "kbd",
            "li",
            "listing",
            "map",
            "menu",
            "ol",
            "p",
            "pre",
            "q",
            "s",
            "samp",
            "small",
            "span",
            "strike",
            "strong",
            "sub",
            "sup",
            "table",
            "tt",
            "u",
            "ul",
            "var",
            "xmp",
        ],
        "legend" => &["fieldset"],
        "li" => &["li"],
        "link" | "style" | "title" => &["body", "frameset"],
        "listing" | "pre" | "xmp" => &["dd", "dl", "dt", "fieldset", "form", "li", "table", "ul"],
        "option" => &["optgroup", "option"],
        "p" => &[
            "address",
            "blockquote",
            "body",
            "caption",
            "center",
            "col",
            "colgroup",
            "dd",
            "dir",
            "div",
            "dl",
            "dt",
            "fieldset",
            "form",
            "frameset",
            "h1",
            "h2",
            "h3",
            "h4",
            "h5",
            "h6",
            "head",
            "hr",
            "li",
            "listing",
            "menu",
            "ol",
            "p",
            "pre",
            "table",
            "tbody",
            "td",
            "tfoot",
            "th",
            "title",
            "tr",
            "ul",
            "xmp",
        ],
        "script" => &["noscript"],
        "span" => &["td", "th"],
        "tbody" | "thead" => &["tbody", "tfoot"],
        "td" | "th" => &["tbody", "td", "tfoot", "th", "tr"],
        "tfoot" => &["tbody"],
        "tr" => &["tbody", "tfoot", "tr"],
        "u" => &["p", "td", "th"],
        "ul" => &["address", "form", "menu", "pre"],
        _ => &[],
    };
    list.contains(&new)
}

/// `htmlEndPriority`: an end tag only closes elements of the same or lower priority.
fn end_priority(name: &str) -> u8 {
    match name {
        "div" => 150,
        "td" | "th" => 160,
        "tr" => 170,
        "thead" | "tbody" | "tfoot" => 180,
        "table" => 190,
        "head" | "body" => 200,
        "html" => 220,
        _ => 100,
    }
}

fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\x0c' | b'\r')
}

/// How the content of an element is read (`htmlElemDesc.dataMode`, `endCheckState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Content,
    /// Entities are parsed, tags are not: `textarea`, `title`.
    RcData,
    RawText,
    PlainText,
    Script,
    /// Inside `<!--` in a `<script>`, and inside a `<script>` nested there.
    ScriptComment,
    ScriptNested,
}

fn mode_of(name: &str) -> Mode {
    match name {
        "textarea" | "title" => Mode::RcData,
        "iframe" | "noembed" | "noframes" | "style" | "xmp" => Mode::RawText,
        "plaintext" => Mode::PlainText,
        "script" => Mode::Script,
        _ => Mode::Content,
    }
}

/// `htmlInsertMode`: `<head>` or `<body>` has been opened before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Seen {
    Nothing,
    Head,
    Body,
}

struct Parser<'a> {
    text: &'a str,
    pos: usize,
    tree: Tree,
    /// Open elements (`nameTab` and `nodeTab`).
    open: Vec<usize>,
    mode: Mode,
    seen: Seen,
    /// `html`/`head`/`body` tags in the wrong place that are ignored (`ctxt->depth`): their end tags are ignored too.
    ignored: usize,
    stopped: bool,
}

impl<'a> Parser<'a> {
    /// The `n`-th byte after the current position, 0 beyond the end of the text.
    fn peek(&self, n: usize) -> u8 {
        self.text.as_bytes().get(self.pos + n).copied().unwrap_or(0)
    }

    fn at_end(&self) -> bool {
        self.pos >= self.text.len()
    }

    fn starts_with_ignore_case(&self, prefix: &str) -> bool {
        let rest = &self.text.as_bytes()[self.pos.min(self.text.len())..];
        rest.get(..prefix.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(prefix.as_bytes()))
    }

    fn skip_blanks(&mut self) {
        while is_space(self.peek(0)) {
            self.pos += 1;
        }
    }

    fn name(&self) -> Option<&str> {
        self.open.last().and_then(|&i| self.tree.name(i))
    }

    fn is_open(&self, name: &str) -> bool {
        self.open.iter().any(|&i| self.tree.name(i) == Some(name))
    }

    /// `htmlParseDocument`.
    fn document(&mut self) {
        self.skip_blanks();
        self.prolog();
        if self.starts_with_ignore_case("<!doctype") {
            let doctype = self.doctype();
            self.tree.doctype = Some(doctype);
        }
        self.skip_blanks();
        self.prolog();
        while !self.stopped && !self.at_end() {
            self.content();
        }
    }

    fn prolog(&mut self) {
        while self.peek(0) == b'<' {
            if self.text[self.pos..].starts_with("<!--") {
                self.pos += 4;
                self.comment();
            } else if self.peek(1) == b'?' {
                self.pos += 1;
                self.bogus_comment();
            } else {
                break;
            }
            self.skip_blanks();
        }
    }

    /// One step of `htmlParseContent`.
    fn content(&mut self) {
        if self.mode != Mode::Content || self.peek(0) != b'<' {
            self.char_data();
            return;
        }
        match self.peek(1) {
            b'/' => self.end_tag(),
            b'!' if self.starts_with_ignore_case("<!doctype") => {
                self.doctype();
            }
            b'!' if self.peek(2) == b'-' && self.peek(3) == b'-' => {
                self.pos += 4;
                self.comment();
            }
            b'!' => {
                self.pos += 2;
                self.bogus_comment();
            }
            b'?' => {
                self.pos += 1;
                self.bogus_comment();
            }
            c if c.is_ascii_alphabetic() => self.element(),
            _ => {
                self.start_char_data();
                self.append_text("<");
                self.pos += 1;
            }
        }
    }

    // --- Tree (SAX2.c) ---

    /// `xmlSAX2StartElement` and `htmlnamePush`.
    fn push(&mut self, name: &str, attrs: Vec<(String, Option<String>)>) {
        if self.open.len() >= MAX_DEPTH {
            self.stopped = true;
            return;
        }
        self.seen = match name {
            "head" => self.seen.max(Seen::Head),
            "body" => Seen::Body,
            _ => self.seen,
        };
        let i = self.tree.new_element(name, attrs);
        let parent = self.open.last().copied().unwrap_or(DOCUMENT);
        self.tree.append(parent, i);
        self.open.push(i);
    }

    /// `xmlSAX2Characters`: text outside elements is dropped, consecutive text is joined.
    fn append_text(&mut self, text: &str) {
        let Some(&parent) = self.open.last() else {
            return;
        };
        let last = self.tree.nodes[parent].children.last().copied();
        if let Some(Kind::Text(old)) = last.map(|i| &mut self.tree.nodes[i].kind) {
            old.push_str(text);
        } else {
            let i = self.tree.push(Kind::Text(text.to_owned()), parent);
            self.tree.nodes[parent].children.push(i);
        }
    }

    fn append_comment(&mut self, text: String) {
        let parent = self.open.last().copied().unwrap_or(DOCUMENT);
        let i = self.tree.push(Kind::Comment(text), parent);
        self.tree.nodes[parent].children.push(i);
    }

    // --- Implied elements ---

    /// `htmlAutoClose`.
    fn auto_close(&mut self, new: &str) {
        while self.name().is_some_and(|old| closes(old, new)) {
            self.open.pop();
        }
    }

    /// `htmlCheckImplied`: open the `html`, `head`, or `body` that was not written.
    fn imply(&mut self, new: &str) {
        if new == "html" {
            return;
        }
        if self.open.is_empty() {
            self.push("html", Vec::new());
        }
        if matches!(new, "body" | "head") {
            return;
        }
        let in_head = matches!(new, "script" | "style" | "meta" | "link" | "title" | "base");
        if self.open.len() <= 1 && in_head {
            if self.seen < Seen::Head {
                self.push("head", Vec::new());
            }
        } else if !matches!(new, "noframes" | "frame" | "frameset")
            && self.seen < Seen::Body
            && !self.is_open("body")
            && !self.is_open("head")
        {
            self.push("body", Vec::new());
        }
    }

    /// `htmlStartCharData`.
    fn start_char_data(&mut self) {
        if self.name() == Some("head") {
            self.auto_close("p");
        }
        self.imply("p");
    }

    /// `htmlCharDataSAXCallback`: spaces in `html` and `head` stay there, text opens `body`.
    fn chars(&mut self, text: &str) {
        let mut text = text;
        if matches!(self.name(), None | Some("html" | "head")) {
            let rest = text.trim_start_matches([' ', '\t', '\n', '\x0c', '\r']);
            let blanks = &text[..text.len() - rest.len()];
            if !blanks.is_empty() {
                self.append_text(blanks);
            }
            if rest.is_empty() {
                return;
            }
            self.start_char_data();
            text = rest;
        }
        self.append_text(text);
    }

    // --- Tokenizer ---

    /// `htmlParseHTMLName`: lowercase, cut at [`NAME_BYTES`]. The first character may be anything.
    fn html_name(&mut self, is_attr: bool) -> String {
        let mut out = String::new();
        let start = self.pos;
        for c in self.text[start..].chars() {
            let ends =
                matches!(c, ' ' | '\t' | '\n' | '\x0c' | '\r' | '/' | '>') || (is_attr && c == '=');
            if ends && self.pos > start {
                break;
            }
            self.pos += c.len_utf8();
            let c = if c == '\0' {
                '\u{fffd}'
            } else {
                c.to_ascii_lowercase()
            };
            if out.len() + c.len_utf8() <= NAME_BYTES {
                out.push(c);
            }
        }
        out
    }

    /// The character reference at the current position (`&`): its replacement text and its length.
    fn reference(&self, is_attr: bool) -> Option<(String, usize)> {
        let rest = &self.text[self.pos + 1..];
        let Some(number) = rest.strip_prefix('#') else {
            let (len, text) = entity_prefix(rest, is_attr)?;
            return Some((text.to_owned(), len + 1));
        };
        let (digits, radix, prefix) = match number.strip_prefix(['x', 'X']) {
            Some(hex) => (hex, 16, 3),
            None => (number, 10, 2),
        };
        let len = digits
            .bytes()
            .take_while(|c| (*c as char).is_digit(radix))
            .count();
        if len == 0 {
            return None;
        }
        // A number that does not fit in u32 is certainly past U+10FFFF.
        let code = u32::from_str_radix(&digits[..len], radix).unwrap_or(u32::MAX);
        let semicolon = usize::from(digits.as_bytes().get(len) == Some(&b';'));
        Some((code_point(code).to_string(), prefix + len + semicolon))
    }

    /// `htmlParseData`: text up to the ASCII byte that `stop` recognises, which is not consumed.
    fn data(&mut self, stop: impl Fn(u8) -> bool, references: bool) -> String {
        let mut out = String::new();
        let mut from = self.pos;
        while !self.at_end() {
            let c = self.peek(0);
            if stop(c) {
                break;
            }
            let replaced = match c {
                b'&' if references => self.reference(true),
                0 => Some(('\u{fffd}'.to_string(), 1)),
                b'\r' if self.peek(1) == b'\n' => Some((String::new(), 1)),
                b'\r' => Some(("\n".to_owned(), 1)),
                _ => None,
            };
            if let Some((text, len)) = replaced {
                out.push_str(&self.text[from..self.pos]);
                out.push_str(&text);
                self.pos += len;
                from = self.pos;
            } else {
                self.pos += 1;
            }
        }
        out.push_str(&self.text[from..self.pos]);
        out
    }

    /// `htmlParseCharData`: text up to the next tag, or the content of a raw text element up to its end tag.
    fn char_data(&mut self) {
        let mut mode = self.mode;
        let mut from = self.pos;
        let mut complete = false;
        while !self.at_end() {
            let replaced = match self.peek(0) {
                b'<' if mode == Mode::Content => {
                    complete = true;
                    break;
                }
                b'<' => {
                    match self.after_less_than(mode) {
                        Some(next) => mode = next,
                        None => {
                            complete = true;
                            break;
                        }
                    }
                    None
                }
                b'-' if matches!(mode, Mode::ScriptComment | Mode::ScriptNested)
                    && self.peek(1) == b'-'
                    && self.peek(2) == b'>' =>
                {
                    mode = Mode::Script;
                    None
                }
                b'&' if matches!(mode, Mode::Content | Mode::RcData) => self.reference(false),
                0 => Some(('\u{fffd}'.to_string(), 1)),
                b'\r' if self.peek(1) == b'\n' => Some((String::new(), 1)),
                b'\r' => Some(("\n".to_owned(), 1)),
                _ => None,
            };
            match replaced {
                Some((text, len)) => {
                    self.flush(from);
                    if !text.is_empty() {
                        self.chars(&text);
                    }
                    self.pos += len;
                    from = self.pos;
                }
                None => self.pos += 1,
            }
            if self.stopped {
                return;
            }
        }
        self.flush(from);
        self.mode = if complete { Mode::Content } else { mode };
    }

    fn flush(&mut self, from: usize) {
        let text: &'a str = &self.text[from..self.pos];
        if !text.is_empty() {
            self.chars(text);
        }
    }

    /// `<` in a raw text element: the mode after it, or `None` if this is the end tag of the element.
    fn after_less_than(&self, mode: Mode) -> Option<Mode> {
        if mode == Mode::PlainText {
            return Some(mode);
        }
        if mode == Mode::Script && self.peek(1) == b'!' {
            let opens = self.peek(2) == b'-' && self.peek(3) == b'-';
            return Some(if opens { Mode::ScriptComment } else { mode });
        }
        let closing = self.peek(1) == b'/';
        if !closing && mode != Mode::ScriptComment {
            return Some(mode);
        }
        let at = 1 + usize::from(closing);
        let name = self.name().unwrap_or_default();
        let same = name
            .bytes()
            .enumerate()
            .all(|(n, c)| self.peek(at + n) | 0x20 == c);
        let after = self.peek(at + name.len());
        if !same || !(matches!(after, b'>' | b'/') || is_space(after)) {
            return Some(mode);
        }
        match mode {
            Mode::ScriptComment if !closing => Some(Mode::ScriptNested),
            Mode::ScriptNested => Some(Mode::ScriptComment),
            _ => None,
        }
    }

    /// `htmlParseComment` after `<!--`.
    fn comment(&mut self) {
        if self.peek(0) == b'>' {
            self.pos += 1;
            return self.append_comment(String::new());
        }
        if self.peek(0) == b'-' && self.peek(1) == b'>' {
            self.pos += 2;
            return self.append_comment(String::new());
        }
        let rest = &self.text.as_bytes()[self.pos..];
        // It ends with `-->` or `--!>`; at the end of the text a leftover `-`, `--`, or `--!` is dropped.
        let (len, close) = rest
            .windows(3)
            .enumerate()
            .find_map(|(n, w)| match w {
                b"-->" => Some((n, 3)),
                b"--!" if rest.get(n + 3) == Some(&b'>') => Some((n, 4)),
                _ => None,
            })
            .unwrap_or_else(|| {
                let tail = ["--!", "--", "-"]
                    .into_iter()
                    .find(|t| rest.ends_with(t.as_bytes()));
                let tail = tail.map_or(0, str::len);
                (rest.len() - tail, tail)
            });
        let end = self.pos + len;
        let text = self.data_until(end);
        self.pos = end + close;
        self.append_comment(text);
    }

    /// Text up to `end`, without character references.
    fn data_until(&self, end: usize) -> String {
        self.text[self.pos..end]
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\0', "\u{fffd}")
    }

    fn bogus_comment(&mut self) {
        let text = self.data(|c| c == b'>', false);
        self.pos += usize::from(self.peek(0) == b'>');
        self.append_comment(text);
    }

    /// `htmlParseDocTypeDecl`: PUBLIC and SYSTEM.
    fn doctype(&mut self) -> (Option<String>, Option<String>) {
        self.pos += "<!DOCTYPE".len();
        self.skip_blanks();
        if self.peek(0) != b'>' {
            self.data(|c| is_space(c) || c == b'>', false);
            self.skip_blanks();
        }
        let (mut public, mut system) = (None, None);
        if self.starts_with_ignore_case("public") {
            self.pos += 6;
            self.skip_blanks();
            public = self.doctype_literal();
            if public.is_some() {
                self.skip_blanks();
                system = self.doctype_literal();
            }
        } else if self.starts_with_ignore_case("system") {
            self.pos += 6;
            self.skip_blanks();
            system = self.doctype_literal();
        }
        self.pos = match self.text.as_bytes()[self.pos..]
            .iter()
            .position(|&c| c == b'>')
        {
            Some(n) => self.pos + n + 1,
            None => self.text.len(),
        };
        (public, system)
    }

    fn doctype_literal(&mut self) -> Option<String> {
        let quote = Some(self.peek(0)).filter(|c| matches!(c, b'"' | b'\''))?;
        self.pos += 1;
        let text = self.data(|c| c == quote || c == b'>', false);
        self.pos += usize::from(self.peek(0) == quote);
        Some(text)
    }

    /// Attributes up to `>`, `/>`, or the end of the text. Duplicate attributes: the first one wins.
    fn attributes(&mut self) -> Vec<(String, Option<String>)> {
        let mut attrs: Vec<(String, Option<String>)> = Vec::new();
        let mut names: HashSet<String> = HashSet::new();
        self.skip_blanks();
        while !self.at_end()
            && self.peek(0) != b'>'
            && !(self.peek(0) == b'/' && self.peek(1) == b'>')
        {
            if self.peek(0) == b'/' {
                self.pos += 1;
                self.skip_blanks();
                continue;
            }
            let name = self.html_name(true);
            self.skip_blanks();
            let mut value = None;
            if self.peek(0) == b'=' {
                self.pos += 1;
                self.skip_blanks();
                value = Some(self.attr_value());
            } else if is_boolean(&name) {
                value = Some(name.clone());
            }
            if names.insert(name.clone()) {
                attrs.push((name, value));
            }
            self.skip_blanks();
        }
        attrs
    }

    fn attr_value(&mut self) -> String {
        let quote = self.peek(0);
        if !matches!(quote, b'"' | b'\'') {
            return self.data(|c| is_space(c) || c == b'>', true);
        }
        self.pos += 1;
        let value = self.data(|c| c == quote, true);
        self.pos += usize::from(self.peek(0) == quote);
        value
    }

    /// `htmlParseElementInternal` and `htmlParseStartTag`.
    fn element(&mut self) {
        self.pos += 1;
        let name = self.html_name(false);
        self.auto_close(&name);
        self.imply(&name);
        let mut discard =
            (name == "html" && !self.open.is_empty()) || (name == "head" && self.open.len() != 1);
        self.ignored += usize::from(discard);
        if name == "body" && self.is_open("body") {
            discard = true;
            self.ignored += 1;
        }
        let attrs = self.attributes();
        if self.stopped || self.at_end() {
            return;
        }
        if !discard {
            self.push(&name, attrs);
            if self.stopped {
                return;
            }
        }
        // For an ignored tag, the rest applies to the element that is currently open (same as upstream).
        let Some(current) = self.name().map(str::to_owned) else {
            return;
        };
        if self.peek(0) == b'/' {
            self.pos += 2;
            self.open.pop();
            return;
        }
        self.pos += 1;
        if is_empty(&current) {
            self.open.pop();
            return;
        }
        self.mode = mode_of(&current);
    }

    /// `htmlParseEndTag`.
    fn end_tag(&mut self) {
        self.pos += 2;
        if self.at_end() {
            self.start_char_data();
            self.append_text("</");
            return;
        }
        if self.peek(0) == b'>' {
            self.pos += 1;
            return;
        }
        if !self.peek(0).is_ascii_alphabetic() {
            self.bogus_comment();
            return;
        }
        let name = self.html_name(false);
        self.attributes();
        match self.peek(0) {
            b'>' => self.pos += 1,
            b'/' => self.pos += 2,
            _ => return,
        }
        if self.ignored > 0 && matches!(name.as_str(), "html" | "body" | "head") {
            self.ignored -= 1;
            return;
        }
        // `htmlAutoCloseOnClose`: an element of higher priority holds back an end tag in the wrong place.
        let priority = end_priority(&name);
        let names = self
            .open
            .iter()
            .map(|&i| self.tree.name(i).unwrap_or_default());
        let mut keep = None;
        for (depth, open) in names.enumerate().rev() {
            if open == name {
                keep = Some(depth);
                break;
            }
            if end_priority(open) > priority {
                break;
            }
        }
        if let Some(depth) = keep {
            self.open.truncate(depth);
        }
    }
}

/// `htmlCodePointToUtf8`.
fn code_point(code: u32) -> char {
    const C1: [u16; 32] = [
        0x20ac, 0x81, 0x201a, 0x192, 0x201e, 0x2026, 0x2020, 0x2021, 0x2c6, 0x2030, 0x160, 0x2039,
        0x152, 0x8d, 0x17d, 0x8f, 0x90, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2013, 0x2014,
        0x2dc, 0x2122, 0x161, 0x203a, 0x153, 0x9d, 0x17e, 0x178,
    ];
    let code = match code {
        0x80..0xa0 => u32::from(C1[code as usize - 0x80]),
        _ => code,
    };
    char::from_u32(code)
        .filter(|c| *c != '\0')
        .unwrap_or('\u{fffd}')
}

fn escape_text(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
}

/// `htmlAttrDumpOutput`.
fn write_attr(element: &str, name: &str, value: Option<&str>, out: &mut String) {
    out.push(' ');
    out.push_str(name);
    let Some(value) = value.filter(|_| !is_boolean(name)) else {
        return;
    };
    let escaped = escape_attr(value);
    let is_url = matches!(name, "href" | "action" | "src") || (name == "name" && element == "a");
    let value = if is_url {
        escape_url(&escaped)
    } else {
        escaped
    };
    let quote = if value.contains('"') && !value.contains('\'') {
        '\''
    } else {
        '"'
    };
    out.push('=');
    out.push(quote);
    match quote {
        '"' => out.push_str(&value.replace('"', "&quot;")),
        _ => out.push_str(&value),
    }
    out.push(quote);
}

/// `xmlEscapeText` for HTML attributes: `<!-- ... -->` (server side include) and `&{ ... }` are left alone.
fn escape_attr(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    // Not searched again once it was not found, so that the cost stays linear.
    let (mut comments, mut braces) = (true, true);
    let mut rest = value;
    while let Some(c) = rest.chars().next() {
        let verbatim = if comments && rest.starts_with("<!--") {
            let end = rest.find("-->").map(|n| n + 3);
            comments = end.is_some();
            end
        } else if braces && rest.starts_with("&{") {
            let end = rest.find('}').map(|n| n + 1);
            braces = end.is_some();
            end
        } else {
            None
        };
        match (verbatim, c) {
            (Some(end), _) => {
                out.push_str(&rest[..end]);
                rest = &rest[end..];
                continue;
            }
            (None, '&') => out.push_str("&amp;"),
            (None, '<') => out.push_str("&lt;"),
            (None, '>') => out.push_str("&gt;"),
            (None, c) => out.push(c),
        }
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// `xmlURIEscapeStr` for URL attributes: only spaces, control characters, and non-ASCII are escaped.
fn escape_url(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.trim_start_matches([' ', '\t', '\n', '\r']).bytes() {
        if b.is_ascii_graphic() {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(html: &str) -> String {
        Tree::parse(html).map_or_else(String::new, |t| t.serialize(html.starts_with(&t.doctype())))
    }

    /// `etree.tostring(etree.fromstring(html, HTMLParser()), pretty_print=True)` in the oracle.
    #[test]
    fn lxml_golden_oracle() {
        let corpus: serde_json::Value =
            serde_json::from_str(include_str!("../tests/data/email.oracle.json")).unwrap();
        for case in corpus["lxml"].as_array().unwrap() {
            let html = case[0].as_str().unwrap();
            assert_eq!(round(html), case[1].as_str().unwrap_or_default(), "{html}");
        }
    }

    /// The 257th element stops the parser, like libxml2; writing the tree is recursive, so this limit also protects the
    /// stack.
    #[test]
    fn deep_nesting_is_cut_off() {
        let html = format!(
            "{}x{}<i>sesudah</i>",
            "<div>".repeat(100_000),
            "</div>".repeat(100_000)
        );
        let out = round(&html);
        assert_eq!(out.matches("<div>").count(), MAX_DEPTH - 2);
        assert!(!out.contains("sesudah"), "{out}");
    }

    /// Input that could make the parser or its writer quadratic.
    #[test]
    fn linear_cost() {
        let n = 200_000;
        let start = std::time::Instant::now();
        for html in [
            "<!--".repeat(n),
            format!("<p title='{}'>", "<!--".repeat(n)),
            format!("<p title='{}'>", "&{".repeat(n)),
            format!(
                "<p {}>",
                (0..n).map(|i| format!("a{i}=1 ")).collect::<String>()
            ),
            "</p>".repeat(n),
            "<p>x".repeat(n),
            "<b>".repeat(n),
            "&".repeat(n),
            "<script><!--".repeat(n),
            "<a href='".repeat(n),
            "\r".repeat(n),
        ] {
            round(&html);
        }
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }
}
