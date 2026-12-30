//! `core/utils.py:html_to_plain_text` (BeautifulSoup `html.parser`), the text body of emails. Also two things that
//! other HTML parsers outside this crate (`karat-email`) need: the DEV-82 limits ([`within_limits`]) and the entity
//! table ([`entity_prefix`]).

use super::soup::{HTML5, Kind, Node, Soup, list_values, parse_within};
use super::{SanitizeError, guard};
use crate::limits::HTML_NODES;
use crate::pystr::{is_py_space, py_strip, splitlines};

/// Run `f`, which builds the tree of `html` at linear cost, if the tree does not exceed [`HTML_NODES`]. Large texts
/// take turns outside the tokio workers (DEV-82). `f` must not ask for another turn.
pub fn within_limits<T: Send>(
    html: &str,
    f: impl FnOnce() -> T + Send,
) -> Result<T, SanitizeError> {
    let nodes = guard::count_nodes(html);
    if nodes >= HTML_NODES {
        return Err(SanitizeError::TooComplex);
    }
    // The BeautifulSoup parser copies its text into a `Vec<char>`.
    let weight = nodes + html.len() * size_of::<char>() / guard::NODE_BYTES;
    guard::in_turn(weight, f)
}

/// Named entity at the start of `text` (the text after `&`): its length, including `;`, and its content. Without `;`
/// the longest one wins; in an attribute (`is_attr`) an entity without `;` that is followed by a letter, digit, or `=`
/// is not an entity.
pub fn entity_prefix(text: &str, is_attr: bool) -> Option<(usize, &'static str)> {
    // The longest name has 31 letters.
    let run = text
        .bytes()
        .take(32)
        .take_while(u8::is_ascii_alphanumeric)
        .count();
    let next = text.as_bytes().get(run);
    if next == Some(&b';')
        && let Some(value) = HTML5.get(&text[..=run])
    {
        return Some((run + 1, value));
    }
    let shortest = if is_attr { run.max(1) } else { 1 };
    if is_attr && next.is_some_and(|c| *c == b'=' || c.is_ascii_alphanumeric()) {
        return None;
    }
    (shortest..=run)
        .rev()
        .find_map(|n| HTML5.get(&text[..n]).map(|value| (n, value.as_str())))
}

/// `html_to_plain_text(html, exclude=".<exclude>")`: text with the URLs of its links and images. `is_web_url` is
/// `_is_web_url`; a `None` from it (`ValueError` in `urlparse`) makes the whole result `None`.
pub fn html_to_plain_text(
    html: &str,
    exclude: &str,
    is_web_url: impl Fn(&str) -> Option<bool> + Send,
) -> Result<Option<String>, SanitizeError> {
    within_limits(html, || {
        let mut soup = parse_within(html, HTML_NODES)?;
        Ok(replace_urls(&mut soup, exclude, is_web_url).map(|()| lines(&text(&soup, 0, exclude))))
    })?
}

/// Elements removed before the text is taken: `head`, `script`, `style`, and those with class `exclude`.
fn is_removed(node: &Node, exclude: &str) -> bool {
    let Node::Tag { name, attrs, .. } = node else {
        return false;
    };
    matches!(name.as_str(), "head" | "script" | "style")
        || attrs
            .iter()
            .any(|(k, v)| k == "class" && list_values(v).contains(&exclude))
}

/// Elements whose text `get_text` skips (`HTMLTreeBuilder.DEFAULT_STRING_CONTAINERS`).
fn is_skipped(name: &str) -> bool {
    matches!(name, "template" | "rt" | "rp")
}

/// Replace `<img src>` and then `<a href>` with `label (url)`.
fn replace_urls(
    soup: &mut Soup,
    exclude: &str,
    is_web_url: impl Fn(&str) -> Option<bool>,
) -> Option<()> {
    for (tag, url) in [("img", "src"), ("a", "href")] {
        let mut stack = vec![0];
        while let Some(i) = stack.pop() {
            if is_removed(&soup.nodes[i], exclude) {
                continue;
            }
            let Node::Tag {
                name,
                attrs,
                children,
                parent,
            } = &soup.nodes[i]
            else {
                continue;
            };
            let attr = |key: &str| {
                attrs
                    .iter()
                    .find(|(k, _)| k == key)
                    .map(|(_, v)| v.as_str())
            };
            let found = attr(url).filter(|_| name == tag);
            let Some(url) = found.filter(|u| !u.is_empty() && !u.starts_with('#')) else {
                stack.extend(children.iter().rev());
                continue;
            };
            if !is_web_url(url)? {
                stack.extend(children.iter().rev());
                continue;
            }
            let label = match tag {
                "img" => attr("alt").unwrap_or_default().to_owned(),
                _ => label(soup, i, exclude),
            };
            let text = if label.is_empty() || label == url {
                url.to_owned()
            } else {
                format!("{label} ({url})")
            };
            soup.nodes[i] = Node::Str {
                kind: Kind::Text,
                text,
                parent: parent.unwrap_or_default(),
            };
        }
    }
    Some(())
}

/// `link.get_text(" ", strip=True)`.
fn label(soup: &Soup, link: usize, exclude: &str) -> String {
    let mut out = String::new();
    let mut stack = vec![link];
    while let Some(i) = stack.pop() {
        match &soup.nodes[i] {
            Node::Str {
                kind: Kind::Text | Kind::CData,
                text,
                ..
            } => {
                let text = py_strip(text);
                if !text.is_empty() {
                    if !out.is_empty() {
                        out.push(' ');
                    }
                    out.push_str(text);
                }
            }
            Node::Str { .. } => {}
            Node::Tag { name, children, .. } => {
                if !is_skipped(name) && !is_removed(&soup.nodes[i], exclude) {
                    stack.extend(children.iter().rev());
                }
            }
        }
    }
    out
}

fn is_block(name: &str) -> bool {
    matches!(
        name,
        "p" | "div" | "tr" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
    )
}

/// `soup.smooth()`, `<br>` becomes a newline, a newline at the end of every block, then `get_text(separator=" ")`:
/// adjacent texts without an element or comment between them are one text.
fn text(soup: &Soup, root: usize, exclude: &str) -> String {
    enum Step {
        /// A node, and whether it continues the text right before it.
        Node(usize, bool),
        NewLine,
    }
    fn piece(out: &mut String, started: &mut bool, text: &str) {
        if *started {
            out.push(' ');
        }
        *started = true;
        out.push_str(text);
    }
    let is_text =
        |i: usize| matches!(&soup.nodes[i], Node::Str { kind, .. } if *kind == Kind::Text);
    let mut out = String::new();
    let mut started = false;
    let mut stack = vec![Step::Node(root, false)];
    while let Some(step) = stack.pop() {
        let Step::Node(i, joined) = step else {
            piece(&mut out, &mut started, "\n");
            continue;
        };
        match &soup.nodes[i] {
            Node::Str { text, .. } if joined => out.push_str(text),
            Node::Str {
                kind: Kind::Text | Kind::CData,
                text,
                ..
            } => piece(&mut out, &mut started, text),
            Node::Str { .. } => {}
            Node::Tag { name, .. } if is_skipped(name) => {}
            Node::Tag { name, .. } if name == "br" => stack.push(Step::NewLine),
            Node::Tag { name, children, .. } => {
                if is_block(name) {
                    stack.push(Step::NewLine);
                }
                let mut steps = Vec::with_capacity(children.len());
                let mut after_text = false;
                for &child in children {
                    if !is_removed(&soup.nodes[child], exclude) {
                        let joined = after_text && is_text(child);
                        steps.push(Step::Node(child, joined));
                        after_text = is_text(child);
                    }
                }
                stack.extend(steps.into_iter().rev());
            }
        }
    }
    out
}

/// Tidied lines; several empty lines in a row become one.
fn lines(text: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for line in splitlines(text) {
        let line = py_strip(line);
        if !line.is_empty() || out.last().is_none_or(|last| !last.is_empty()) {
            out.push(line);
        }
    }
    out.join("\n").trim_matches(is_py_space).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Output of `html_to_plain_text` in the oracle container; the other goldens are in `crates/karat-email/tests`.
    #[test]
    fn cdata_content_is_text() {
        for (html, want) in [
            (
                "a <![CDATA[ b>c ]]> d<br><![CDATA[e]]><![CDATA[f]]>g",
                "a   b>c   d\ne f g",
            ),
            (
                "<a href='http://x.y'>z<![CDATA[ > q ]]></a>",
                "z > q (http://x.y)",
            ),
        ] {
            let got = html_to_plain_text(html, "x", |_| Some(true));
            assert_eq!(got, Ok(Some(want.to_owned())));
        }
    }
}
