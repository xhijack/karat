//! `core/utils.py:html2text(html, strip_links=True, wrap=False)`: markdownify 1.2.3 with ATX headings and links
//! stripped, used by `xlsxutils.handle_html` for export cells. Golden: `tests/markdown_oracle.rs`.

use super::soup::{Kind, Node, Soup, parse_within};
use super::{SanitizeError, within_limits};
use crate::limits::HTML_NODES;
use crate::pystr::py_strip;
use std::collections::HashMap;

/// Tags nested this deep exceed Python's recursion limit (1,000 frames, two per tag, minus the frames of the request).
const PY_DEPTH: usize = 470;
/// Bytes of quote marks, indentation, and table columns added to one text: they can be hundreds of times the length of
/// the HTML. markdownify does not limit them.
const ADDED_BYTES: usize = 16 * 1024 * 1024;

/// Markdown text of `html`. `None` if markdownify fails, or if `html` exceeds [`HTML_NODES`] or [`ADDED_BYTES`];
/// `handle_html` then uses the original text.
pub fn html_to_markdown(html: &str) -> Result<Option<String>, SanitizeError> {
    let text = within_limits(html, || {
        let soup = parse_within(html, HTML_NODES)?;
        let mut converter = Converter {
            soup: &soup,
            added: 0,
            counts: HashMap::new(),
        };
        Ok(converter.tag(0, Around::default(), Place::default()))
    });
    match text.flatten() {
        Err(SanitizeError::TooComplex) => Ok(None),
        text => text,
    }
}

/// `parent_tags`, as far as markdownify reads it.
#[derive(Debug, Clone, Copy, Default)]
struct Around {
    depth: usize,
    pre: bool,
    li: bool,
    /// `_inline`: inside a heading or table cell.
    inline: bool,
    /// `_noformat`: inside `pre`, `code`, `kbd`, or `samp`.
    noformat: bool,
    /// Number of `ul` ancestors.
    uls: usize,
    /// [`Place::after_tag`] of its parent.
    after_tag: bool,
}

/// Place of one tag among its siblings.
#[derive(Debug, Clone, Copy, Default)]
struct Place<'s> {
    siblings: &'s [usize],
    index: usize,
    /// Number of `li` before it.
    items: usize,
    /// There is a tag before it (`find_previous_sibling()`); text and comments do not count.
    after_tag: bool,
}

impl Place<'_> {
    fn previous(&self) -> Option<usize> {
        let index = self.index.checked_sub(1)?;
        self.siblings.get(index).copied()
    }

    fn next(&self) -> Option<usize> {
        self.siblings.get(self.index + 1).copied()
    }
}

/// `should_remove_whitespace_inside`.
fn is_block(name: &str) -> bool {
    heading(name).is_some()
        || matches!(
            name,
            "p" | "blockquote"
                | "article"
                | "div"
                | "section"
                | "ol"
                | "ul"
                | "li"
                | "dl"
                | "dt"
                | "dd"
                | "table"
                | "thead"
                | "tbody"
                | "tfoot"
                | "tr"
                | "td"
                | "th"
        )
}

/// Level of `h(\d+)`, clamped to 1 to 6.
fn heading(name: &str) -> Option<usize> {
    let rest = name.strip_prefix('h')?;
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    (digits > 0).then(|| rest[..digits].parse().unwrap_or(6).clamp(1, 6))
}

fn is_space(c: char) -> bool {
    matches!(c, '\t' | ' ' | '\r' | '\n')
}

struct Converter<'s> {
    soup: &'s Soup,
    added: usize,
    /// Number of tags with a given name under one node, counted up to two at most.
    counts: HashMap<(usize, &'static str), usize>,
}

impl<'s> Converter<'s> {
    /// Record `bytes` extra; `None` if this exceeds [`ADDED_BYTES`].
    fn add(&mut self, bytes: usize) -> Option<()> {
        self.added = self.added.saturating_add(bytes);
        (self.added <= ADDED_BYTES).then_some(())
    }

    fn name(&self, i: usize) -> &'s str {
        match &self.soup.nodes[i] {
            Node::Tag { name, .. } => name,
            Node::Str { .. } => "",
        }
    }

    fn attr(&self, i: usize, key: &str) -> Option<&'s str> {
        let Node::Tag { attrs, .. } = &self.soup.nodes[i] else {
            return None;
        };
        attrs.iter().find(|(k, _)| k == key).map(|(_, v)| &**v)
    }

    fn parent(&self, i: usize) -> usize {
        match &self.soup.nodes[i] {
            Node::Tag { parent, .. } => parent.unwrap_or_default(),
            Node::Str { parent, .. } => *parent,
        }
    }

    fn children(&self, i: usize) -> &'s [usize] {
        match &self.soup.nodes[i] {
            Node::Tag { children, .. } => children,
            Node::Str { .. } => &[],
        }
    }

    /// `should_remove_whitespace_outside`.
    fn trims_outside(&self, sibling: Option<usize>) -> bool {
        sibling.is_some_and(|i| is_block(self.name(i)) || self.name(i) == "pre")
    }

    /// `not el.previous_sibling`: also true for an empty comment.
    fn is_missing(&self, sibling: Option<usize>) -> bool {
        sibling.is_none_or(
            |i| matches!(&self.soup.nodes[i], Node::Str { text, .. } if text.is_empty()),
        )
    }

    /// `process_tag`. `None` if the conversion fails.
    fn tag(&mut self, i: usize, around: Around, place: Place<'s>) -> Option<String> {
        if around.depth > PY_DEPTH {
            return None;
        }
        let name = self.name(i);
        let within = Around {
            depth: around.depth + 1,
            pre: around.pre || name == "pre",
            li: around.li || name == "li",
            inline: around.inline || heading(name).is_some() || matches!(name, "td" | "th"),
            noformat: around.noformat || matches!(name, "pre" | "code" | "kbd" | "samp"),
            uls: around.uls + usize::from(name == "ul"),
            after_tag: place.after_tag,
        };
        let siblings = self.children(i);
        let mut out = String::new();
        // Newlines at the end of the last part, to be merged with those at the start of the next part.
        let mut trailing = 0;
        let mut items = 0;
        let mut after_tag = false;
        for (index, &child) in siblings.iter().enumerate() {
            let place = Place {
                siblings,
                index,
                items,
                after_tag,
            };
            let part = match &self.soup.nodes[child] {
                Node::Tag { name, .. } => {
                    items += usize::from(name == "li");
                    after_tag = true;
                    self.tag(child, within, place)?
                }
                Node::Str {
                    kind: Kind::Comment | Kind::Doctype,
                    ..
                } => continue,
                Node::Str { text, .. } => self.text(text, is_block(name), within, place),
            };
            if part.is_empty() {
                continue;
            }
            if within.pre {
                out.push_str(&part);
                continue;
            }
            let content = part.trim_start_matches('\n');
            let mut leading = part.len() - content.len();
            if trailing > 0 && leading > 0 {
                out.truncate(out.len() - trailing);
                leading = trailing.max(leading).min(2);
            }
            out.extend(std::iter::repeat_n('\n', leading));
            out.push_str(content);
            trailing = content.len() - content.trim_end_matches('\n').len();
        }
        self.convert(i, out, around, place)
    }

    /// `process_text`; whitespace next to a block element becomes empty.
    fn text(&self, text: &str, in_block: bool, within: Around, place: Place<'_>) -> String {
        let (previous, next) = (place.previous(), place.next());
        let at_start = in_block && self.is_missing(previous);
        let at_end = in_block && self.is_missing(next);
        let after_block = self.trims_outside(previous);
        let before_block = self.trims_outside(next);
        if py_strip(text).is_empty() && (at_start || at_end || after_block || before_block) {
            return String::new();
        }
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(c) = rest.chars().next() {
            if !within.pre && is_space(c) {
                let end = rest.find(|c| !is_space(c)).unwrap_or(rest.len());
                let has_newline = rest[..end].contains(['\r', '\n']);
                out.push(if has_newline { '\n' } else { ' ' });
                rest = &rest[end..];
                continue;
            }
            if !within.noformat && matches!(c, '*' | '_') {
                out.push('\\');
            }
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
        let mut out = out.as_str();
        if after_block || at_start {
            out = out.trim_start_matches(is_space);
        }
        if before_block || at_end {
            out = out.trim_end_matches(crate::pystr::is_py_space);
        }
        out.to_owned()
    }

    /// `convert_<tag>`; a tag without that function, including the stripped `a`, passes on its content.
    fn convert(
        &mut self,
        i: usize,
        text: String,
        around: Around,
        place: Place<'_>,
    ) -> Option<String> {
        let name = self.name(i);
        let stripped = py_strip(&text);
        if let Some(level) = heading(name) {
            return Some(if around.inline {
                text
            } else {
                let hashes = "#".repeat(level);
                format!("\n\n{hashes} {}\n\n", one_line(stripped))
            });
        }
        Some(match name {
            "[document]" => text.trim_matches('\n').to_owned(),
            "b" | "strong" => wrap(text, "**", around),
            "em" | "i" => wrap(text, "*", around),
            "del" | "s" => wrap(text, "~~", around),
            "sub" | "sup" => wrap(text, "", around),
            "code" | "kbd" | "samp" => code(text, around),
            "blockquote" => {
                let text = text.trim_matches(is_space);
                if around.inline {
                    format!(" {text} ")
                } else if text.is_empty() {
                    "\n".to_owned()
                } else {
                    format!("\n{}\n\n", self.indent(text, "> ", ">")?)
                }
            }
            // The parser does not close a `<br/>` after a `<br>`, so it contains everything that follows it.
            "br" if around.inline => format!("{text} "),
            "br" => format!("  \n{text}"),
            "div" | "article" | "section" | "dl" if around.inline => format!(" {stripped} "),
            "p" if around.inline => format!(" {} ", text.trim_matches(is_space)),
            "div" | "article" | "section" | "dl" => paragraph(stripped),
            "p" => paragraph(text.trim_matches(is_space)),
            "dt" if around.inline => format!(" {} ", one_line(stripped)),
            "dd" if around.inline => format!(" {stripped} "),
            "dd" | "dt" | "li" if stripped.is_empty() => "\n".to_owned(),
            "dt" => format!("\n\n{}\n", one_line(stripped)),
            "dd" => {
                let text = self.indent(stripped, "    ", "")?;
                format!(":{}\n", &text[1..])
            }
            "li" => {
                let bullet = self.bullet(i, around, place);
                let text = self.indent(stripped, &" ".repeat(bullet.len()), "")?;
                format!("{bullet}{}\n", &text[bullet.len()..])
            }
            "hr" => "\n\n---\n\n".to_owned(),
            "img" => {
                let get = |key| self.attr(i, key).unwrap_or_default();
                if around.inline {
                    get("alt").to_owned()
                } else {
                    let title = match get("title") {
                        "" => String::new(),
                        title => format!(" \"{}\"", title.replace('"', "\\\"")),
                    };
                    format!("![{}]({}{title})", get("alt"), get("src"))
                }
            }
            "video" if !around.inline => self.video(i, &text),
            "ul" | "ol" | "list" if around.li => {
                format!("\n{}", text.trim_end_matches(crate::pystr::is_py_space))
            }
            "ul" | "ol" | "list" => {
                let end = if self.ends_before_paragraph(place) {
                    "\n"
                } else {
                    ""
                };
                format!("\n\n{text}{end}")
            }
            "pre" if text.is_empty() => text,
            "pre" => format!("\n\n```\n{}\n```\n\n", strip_pre(&text)),
            "q" => format!("\"{text}\""),
            "script" | "style" => String::new(),
            "table" | "figcaption" => format!("\n\n{stripped}\n\n"),
            "caption" => format!("{stripped}\n\n"),
            "td" | "th" => {
                let columns = self.colspan(i);
                self.add(columns * 2)?;
                format!(" {}{}", stripped.replace('\n', " "), " |".repeat(columns))
            }
            "tr" => self.table_row(i, &text, around, place)?,
            _ => text,
        })
    }

    /// Every line starts with `prefix`, and an empty line becomes `empty`.
    fn indent(&mut self, text: &str, prefix: &str, empty: &str) -> Option<String> {
        let lines = 1 + text.matches('\n').count();
        self.add(lines * prefix.len())?;
        let mut out = String::with_capacity(text.len() + lines * prefix.len());
        for (n, line) in text.split('\n').enumerate() {
            if n > 0 {
                out.push('\n');
            }
            if line.is_empty() {
                out.push_str(empty);
            } else {
                out.push_str(prefix);
                out.push_str(line);
            }
        }
        Some(out)
    }

    fn bullet(&self, i: usize, around: Around, place: Place<'_>) -> String {
        let parent = self.parent(i);
        if self.name(parent) == "ol" {
            let start = self
                .attr(parent, "start")
                .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
                .map_or(1, |s| s.parse().unwrap_or(u64::MAX));
            return format!("{}. ", start.saturating_add(place.items as u64));
        }
        // `bullets[depth % 3]`, with `depth` -1 outside a `ul`.
        ["- ", "* ", "+ "][around.uls % 3].to_owned()
    }

    /// The next content after the list is not another list (`_next_block_content_sibling`).
    fn ends_before_paragraph(&self, place: Place<'_>) -> bool {
        let next =
            place
                .siblings
                .iter()
                .skip(place.index + 1)
                .find(|i| match &self.soup.nodes[**i] {
                    Node::Tag { .. } => true,
                    Node::Str { kind, text, .. } => {
                        !matches!(kind, Kind::Comment | Kind::Doctype) && !py_strip(text).is_empty()
                    }
                });
        next.is_some_and(|i| !matches!(self.name(*i), "ul" | "ol"))
    }

    fn video(&self, i: usize, text: &str) -> String {
        let mut src = self.attr(i, "src").unwrap_or_default();
        if src.is_empty() {
            let mut below = Below::new(self.soup, i);
            src = below
                .find_map(|j| self.attr(j, "src").filter(|_| self.name(j) == "source"))
                .unwrap_or_default();
        }
        let poster = self.attr(i, "poster").unwrap_or_default();
        match (src, poster) {
            ("", "") => text.to_owned(),
            ("", poster) => format!("![{text}]({poster})"),
            (src, "") => format!("[{text}]({src})"),
            (src, poster) => format!("[![{text}]({poster})]({src})"),
        }
    }

    fn colspan(&self, i: usize) -> usize {
        match self.attr(i, "colspan") {
            Some(n) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => {
                n.parse().unwrap_or(1000).clamp(1, 1000)
            }
            _ => 1,
        }
    }

    /// Number of `name` tags under `i`, counted up to two.
    fn count(&mut self, i: usize, name: &'static str) -> usize {
        let soup = self.soup;
        *self.counts.entry((i, name)).or_insert_with(|| {
            Below::new(soup, i)
                .filter(|j| matches!(&soup.nodes[*j], Node::Tag { name: n, .. } if n == name))
                .take(2)
                .count()
        })
    }

    fn table_row(
        &mut self,
        i: usize,
        text: &str,
        around: Around,
        place: Place<'_>,
    ) -> Option<String> {
        if place.after_tag {
            return Some(format!("|{text}\n"));
        }
        let (mut columns, mut all_heads) = (0, true);
        for j in Below::new(self.soup, i) {
            let name = self.name(j);
            if matches!(name, "td" | "th") {
                all_heads &= name == "th";
                columns += self.colspan(j);
            }
        }
        let parent = self.parent(i);
        let within = self.name(parent);
        let is_head = all_heads || (within == "thead" && self.count(parent, "tr") == 1);
        let lacks_head =
            within != "tbody" || !around.after_tag || self.count(self.parent(parent), "thead") == 0;
        self.add(columns * 9)?;
        let rule = || format!("| {} |\n", vec!["---"; columns].join(" | "));
        Some(if is_head {
            format!("|{text}\n{}", rule())
        } else if lacks_head {
            let empty = vec![""; columns].join(" | ");
            format!("| {empty} |\n{}|{text}\n", rule())
        } else {
            format!("|{text}\n")
        })
    }
}

/// Nodes under one tag, in document order.
struct Below<'s> {
    soup: &'s Soup,
    stack: Vec<usize>,
}

impl<'s> Below<'s> {
    fn new(soup: &'s Soup, i: usize) -> Self {
        let mut below = Self {
            soup,
            stack: Vec::new(),
        };
        below.enter(i);
        below
    }

    fn enter(&mut self, i: usize) {
        if let Node::Tag { children, .. } = &self.soup.nodes[i] {
            self.stack.extend(children.iter().rev());
        }
    }
}

impl Iterator for Below<'_> {
    type Item = usize;

    fn next(&mut self) -> Option<usize> {
        let i = self.stack.pop()?;
        self.enter(i);
        Some(i)
    }
}

/// `re_all_whitespace.sub(" ", text)`.
fn one_line(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_space = false;
    for c in text.chars() {
        if !is_space(c) {
            out.push(c);
        } else if !in_space {
            out.push(' ');
        }
        in_space = is_space(c);
    }
    out
}

fn paragraph(text: &str) -> String {
    if text.is_empty() {
        String::new()
    } else {
        format!("\n\n{text}\n\n")
    }
}

/// `chomp`: one space at each end is kept outside the markers.
fn chomp(text: &str) -> (&str, &str, &str) {
    let prefix = if text.starts_with(' ') { " " } else { "" };
    let suffix = if text.ends_with(' ') { " " } else { "" };
    (prefix, suffix, py_strip(text))
}

/// `abstract_inline_conversion`.
fn wrap(text: String, mark: &str, around: Around) -> String {
    if around.noformat {
        return text;
    }
    match chomp(&text) {
        (_, _, "") => String::new(),
        (prefix, suffix, text) => format!("{prefix}{mark}{text}{mark}{suffix}"),
    }
}

fn code(text: String, around: Around) -> String {
    if around.noformat {
        return text;
    }
    let (prefix, suffix, text) = chomp(&text);
    if text.is_empty() {
        return String::new();
    }
    let longest = text
        .split(|c| c != '`')
        .map(str::len)
        .max()
        .unwrap_or_default();
    let mark = "`".repeat(longest + 1);
    let pad = if longest > 0 { " " } else { "" };
    format!("{prefix}{mark}{pad}{text}{pad}{mark}{suffix}")
}

/// `strip_pre`: remove empty lines at the start, and spaces and newlines at the end.
fn strip_pre(text: &str) -> &str {
    let blank = text.len() - text.trim_start_matches([' ', '\n']).len();
    let start = text[..blank].rfind('\n').map_or(0, |n| n + 1);
    text[start..].trim_end_matches([' ', '\n'])
}
