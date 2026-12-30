//! The email CSS inliner: `email_body.py:inline_style_in_html`, that is Premailer 3.10.0 with the options Frappe uses.
//! A behaviour port of `premailer.py` and `merge_style.py` (BSD-3-Clause, see `THIRD_PARTY_NOTICES.md`).
//!
//! In Karat (DEV-69) selectors that `cssselect` rejects are skipped (upstream: the email cannot be created).

use crate::css::{self, Budget, Declaration};
use crate::lxml::Tree;
use karat_core::html::{SanitizeError, within_limits};
use karat_core::pystr::{py_strip, py_word_char};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock};

/// The rules of `email.bundle.css` v16.63.1 according to Premailer, in order of application, and the rest for `<style>`
/// (`tests/gen_email_oracle.py`). The RTL ones come from `dist/css-rtl/`.
const EMAIL_CSS: &str = include_str!("../data/email_css.v16.63.1.json");
const EMAIL_CSS_RTL: &str = include_str!("../data/email_css_rtl.v16.63.1.json");

/// `jinja_globals.py:is_rtl`.
const RTL_LANGUAGES: [&str; 4] = ["ar", "he", "fa", "ps"];

type Pairs = Arc<Vec<(String, String)>>;

/// Order of application: `!important`, the number of `#`, `.`, and element names, the stylesheet, then the order in
/// that stylesheet.
type Specificity = (bool, usize, usize, usize, usize, usize);

#[derive(Debug, Clone)]
pub(crate) struct Rule {
    specificity: Specificity,
    selector: String,
    pairs: Pairs,
}

impl Rule {
    fn new(selector: &str, pairs: Pairs, is_important: bool, sheet: usize, index: usize) -> Self {
        let count = |c: char| selector.matches(c).count();
        let mut elements = 0;
        let mut starts_word = true;
        for c in selector.chars() {
            elements += usize::from(starts_word && py_word_char(c));
            starts_word = c.is_whitespace();
        }
        Self {
            specificity: (is_important, count('#'), count('.'), elements, sheet, index),
            selector: selector.to_owned(),
            pairs,
        }
    }
}

#[derive(Debug, Default)]
struct EmailCss {
    rules: Vec<Rule>,
    leftover: String,
}

static BUNDLE: LazyLock<EmailCss> = LazyLock::new(|| parse_bundle(EMAIL_CSS));
static BUNDLE_RTL: LazyLock<EmailCss> = LazyLock::new(|| parse_bundle(EMAIL_CSS_RTL));

fn parse_bundle(data: &str) -> EmailCss {
    type Data = (Vec<(String, Vec<(String, String)>)>, String);
    // The test `default_rules` proves that the data can be read.
    let (rules, leftover): Data = serde_json::from_str(data).unwrap_or_default();
    let rules = rules
        .into_iter()
        .enumerate()
        .map(|(index, (selector, pairs))| {
            let is_important = pairs
                .iter()
                .any(|(_, value)| value.ends_with(" !important"));
            Rule::new(&selector, Arc::new(pairs), is_important, usize::MAX, index)
        });
    EmailCss {
        rules: rules.collect(),
        leftover,
    }
}

/// `bundled_asset("email.bundle.css")` for `frappe.local.lang`.
fn bundle(lang: &str) -> &'static EmailCss {
    if RTL_LANGUAGES.contains(&lang) {
        &BUNDLE_RTL
    } else {
        &BUNDLE
    }
}

/// `Premailer(html, external_styles=<email_css>).transform()`. A document without a single element is returned as is
/// (upstream: `AttributeError`).
pub(crate) fn inline(html: &str, add_css: bool, lang: &str) -> Result<String, SanitizeError> {
    let html = py_strip(html);
    within_limits(html, || transform(html, add_css, lang))?
}

fn transform(html: &str, add_css: bool, lang: &str) -> Result<String, SanitizeError> {
    let Some(mut tree) = Tree::parse(html) else {
        return Ok(html.to_owned());
    };
    let has_doctype = html.starts_with(&tree.doctype());
    let mut budget = Budget::new(html.len());
    let head = head(&mut tree);
    let mut rules = document_rules(&mut tree, &mut budget)?;
    if add_css {
        let bundle = bundle(lang);
        rules.extend(bundle.rules.iter().cloned());
        if let Some(head) = head {
            let kind = ("type".to_owned(), Some("text/css".to_owned()));
            let style = tree.new_element("style", vec![kind]);
            tree.set_text(style, bundle.leftover.clone());
            tree.append(head, style);
        }
    }
    rules.sort_by_key(|rule| rule.specificity);

    let mut styles: HashMap<usize, Vec<Pairs>> = HashMap::new();
    let index = Index::new(&tree);
    for rule in &rules {
        for element in index.select(&rule.selector, &mut budget)? {
            budget.spend(rule.pairs.len())?;
            styles.entry(element).or_default().push(rule.pairs.clone());
        }
    }
    for (element, rules) in styles {
        let style = merge(
            tree.attr(element, "style").unwrap_or_default(),
            &rules,
            &mut budget,
        )?;
        let attributes = basic_attributes(&style);
        if !style.is_empty() {
            tree.set_attr(element, "style", style);
        }
        for (name, value) in attributes {
            tree.set_attr(element, name, value);
        }
    }
    for element in tree.elements() {
        let style = tree
            .attr(element, "style")
            .filter(|_| tree.name(element) == Some("img"));
        let float = style.and_then(|style| {
            let style = css::declarations(style);
            style
                .into_iter()
                .find(|d| d.name == "float")
                .map(|d| d.value)
        });
        if let Some(side) = float.filter(|side| side == "left" || side == "right") {
            tree.set_attr(element, "align", side);
        }
    }
    Ok(tree.serialize(has_doctype))
}

/// `get_or_create_head`. Not created without a `<body>` (frameset); upstream fails.
fn head(tree: &mut Tree) -> Option<usize> {
    let elements = tree.elements();
    let find = |name: &str| {
        elements
            .iter()
            .copied()
            .find(|&i| tree.name(i) == Some(name))
    };
    if let Some(head) = find("head") {
        return Some(head);
    }
    let parent = tree.nodes[find("body")?].parent;
    let head = tree.new_element("head", Vec::new());
    tree.insert_first(parent, head);
    Some(head)
}

/// The rules of all `<style>` elements of the document. The element is removed, or keeps only what cannot be inlined.
fn document_rules(tree: &mut Tree, budget: &mut Budget) -> Result<Vec<Rule>, SanitizeError> {
    let mut rules = Vec::new();
    let mut emptied = HashSet::new();
    let elements = tree.elements();
    let sheets = elements
        .into_iter()
        .filter(|&i| tree.name(i) == Some("style"));
    for (sheet, element) in sheets.collect::<Vec<_>>().into_iter().enumerate() {
        let media = tree.attr(element, "media").unwrap_or_default();
        if !matches!(media, "" | "all" | "screen") {
            continue;
        }
        if tree.attr(element, "data-premailer") == Some("ignore") {
            tree.remove_attr(element, "data-premailer");
            continue;
        }
        let (found, leftover) = sheet_rules(tree.text(element), sheet, budget)?;
        rules.extend(found);
        if leftover.is_empty() {
            emptied.insert(element);
        } else {
            tree.set_text(element, leftover.join("\n"));
        }
    }
    tree.remove(&emptied);
    Ok(rules)
}

/// `_parse_style_rules` and `_css_rules_to_string`: the rules that can be inlined, and the text of the remaining rules.
pub(crate) fn sheet_rules(
    css: &str,
    sheet: usize,
    budget: &mut Budget,
) -> Result<(Vec<Rule>, Vec<String>), SanitizeError> {
    let mut rules: Vec<Rule> = Vec::new();
    let mut leftover = Vec::new();
    for rule in css::stylesheet(css, budget)? {
        let (selectors, declarations) = match rule {
            css::Rule::Media(text) => {
                leftover.push(text);
                continue;
            }
            css::Rule::Style {
                selectors,
                declarations,
            } => (selectors, declarations),
        };
        let (important, normal): (Vec<Declaration>, Vec<Declaration>) =
            declarations.into_iter().partition(|d| d.important);
        let bulk = bulk(normal.iter().chain(&important));
        let pairs = [(true, important), (false, normal)].map(|(is_important, declarations)| {
            let pairs = declarations.into_iter().map(|d| (d.name.clone(), d.text()));
            (is_important, Arc::new(pairs.collect::<Vec<_>>()))
        });
        for selector in selectors
            .iter()
            .filter(|s| !s.is_empty() && !s.starts_with('@'))
        {
            budget.read(selector.len())?;
            if let Some((_, pseudo)) = selector.split_once(':')
                && !matches!(pseudo, "first-child" | "last-child")
            {
                budget.copy(selector.len() + bulk.len())?;
                leftover.push(format!("{selector} {{{bulk}}}"));
                continue;
            }
            if selector.contains('*') || selector.starts_with(':') {
                continue;
            }
            for (is_important, pairs) in pairs.iter().filter(|(_, pairs)| !pairs.is_empty()) {
                let index = rules.len();
                rules.push(Rule::new(
                    selector,
                    pairs.clone(),
                    *is_important,
                    sheet,
                    index,
                ));
            }
        }
    }
    Ok((rules, leftover))
}

/// `make_important(join_css_properties(...))`: a semicolon inside a value is taken as a separator too.
fn bulk<'a>(declarations: impl Iterator<Item = &'a Declaration>) -> String {
    let bulk: Vec<String> = declarations
        .map(|d| format!("{}:{}", d.name, d.text()))
        .collect();
    let bulk = bulk.join(";");
    let bulk: Vec<String> = bulk
        .split(';')
        .map(|p| match p.ends_with("!important") {
            true => p.to_owned(),
            false => format!("{p} !important"),
        })
        .collect();
    bulk.join(";")
}

/// `merge_styles`: the last value wins at the place of its first appearance, and the old `style` beats all of them.
fn merge(own: &str, rules: &[Pairs], budget: &mut Budget) -> Result<String, SanitizeError> {
    let own: Vec<(String, String)> = css::declarations(own)
        .into_iter()
        .map(|d| (d.name.clone(), d.text()))
        .collect();
    let mut merged: Vec<(&str, &str)> = Vec::new();
    let mut places: HashMap<&str, usize> = HashMap::new();
    for (name, value) in rules.iter().flat_map(|rule| rule.iter()).chain(&own) {
        let place = *places.entry(name).or_insert(merged.len());
        match merged.get_mut(place) {
            Some(pair) => pair.1 = value,
            None => merged.push((name, value)),
        }
    }
    let mut out = String::new();
    for (name, value) in merged {
        if value.eq_ignore_ascii_case("unset") {
            continue;
        }
        budget.copy(name.len() + value.len())?;
        if !out.is_empty() {
            out.push_str("; ");
        }
        out.push_str(name);
        out.push(':');
        out.push_str(value);
    }
    Ok(out)
}

/// `_style_to_basic_html_attributes`: HTML attributes for email clients that ignore CSS.
fn basic_attributes(style: &str) -> Vec<(&'static str, String)> {
    let mut out: Vec<(&'static str, String)> = Vec::new();
    for part in style.split(';') {
        let Some((key, value)) = part
            .split_once(':')
            .filter(|(_, value)| !value.contains(':'))
        else {
            continue;
        };
        let value = py_strip(value);
        let (name, value) = match py_strip(key) {
            "text-align" => ("align", value.to_owned()),
            "vertical-align" => ("valign", value.to_owned()),
            "background-color" if !value.to_lowercase().contains("transparent") => {
                ("bgcolor", six_digits(value))
            }
            "width" => (
                "width",
                value.strip_suffix("px").unwrap_or(value).to_owned(),
            ),
            "height" => (
                "height",
                value.strip_suffix("px").unwrap_or(value).to_owned(),
            ),
            _ => continue,
        };
        match out.iter_mut().find(|(known, _)| *known == name) {
            Some(found) => found.1 = value,
            None => out.push((name, value)),
        }
    }
    out
}

/// `six_color`: `#abc` becomes `#aabbcc`.
fn six_digits(color: &str) -> String {
    match color.strip_prefix('#') {
        Some(hex) if hex.len() == 3 && hex.bytes().all(|b| b.is_ascii_hexdigit()) => {
            let digits = hex.chars().flat_map(|c| [c, c]);
            ['#'].into_iter().chain(digits).collect()
        }
        _ => color.to_owned(),
    }
}

// --- Selector ---

enum Test<'a> {
    Class(Cow<'a, str>),
    /// The name, the operator (`=` or the character before it, a space if only its presence counts), and the value.
    Attribute(Cow<'a, str>, char, Cow<'a, str>),
    FirstChild,
    LastChild,
}

#[derive(Default)]
struct Compound<'a> {
    tag: Option<Cow<'a, str>>,
    tests: Vec<Test<'a>>,
}

/// The most parts in one selector (`a > b c` has three); [`Index::matches`] recurses this deep.
const MAX_PARTS: usize = 256;

/// Selector parts with the combinator in front of them; `None` for unsupported forms and those with more parts than
/// [`MAX_PARTS`].
fn parse(selector: &str) -> Option<Vec<(char, Compound<'_>)>> {
    let mut parts = Vec::new();
    let mut combinator = ' ';
    let mut rest = selector.trim_start();
    while let Some(first) = rest.chars().next() {
        if matches!(first, '>' | '+' | '~') {
            if parts.is_empty() || combinator != ' ' {
                return None;
            }
            combinator = first;
            rest = rest[1..].trim_start();
            continue;
        }
        let mut compound = Compound::default();
        if let Some((tag, after)) = ident(rest) {
            compound.tag = Some(tag);
            rest = after;
        }
        while let Some(kind @ ('.' | '#' | '[' | ':')) = rest.chars().next() {
            let test;
            if kind == '[' {
                (test, rest) = attribute(&rest[1..])?;
            } else {
                let value;
                (value, rest) = match kind {
                    '#' => name(&rest[1..], css::name_len(&rest[1..]))?,
                    _ => ident(&rest[1..])?,
                };
                test = match (kind, value) {
                    ('.', class) => Test::Class(class),
                    ('#', id) => Test::Attribute("id".into(), '=', id),
                    (_, pseudo) if pseudo == "first-child" => Test::FirstChild,
                    (_, pseudo) if pseudo == "last-child" => Test::LastChild,
                    _ => return None,
                };
            }
            compound.tests.push(test);
        }
        if (compound.tag.is_none() && compound.tests.is_empty()) || parts.len() == MAX_PARTS {
            return None;
        }
        let after = rest.trim_start();
        if after.len() == rest.len() && !after.is_empty() && !after.starts_with(['>', '+', '~']) {
            return None;
        }
        rest = after;
        parts.push((combinator, compound));
        combinator = ' ';
    }
    (combinator == ' ' && !parts.is_empty()).then_some(parts)
}

/// The first `len` bytes of `text`, not empty, after their escapes are decoded, and the rest.
fn name(text: &str, len: usize) -> Option<(Cow<'_, str>, &str)> {
    let (name, rest) = text.split_at_checked(len).filter(|_| len > 0)?;
    let name = match name.contains('\\') {
        true => Cow::Owned(css::unescape(name, true)?),
        false => Cow::Borrowed(name),
    };
    Some((name, rest))
}

fn ident(text: &str) -> Option<(Cow<'_, str>, &str)> {
    name(text, css::ident_len(text, false)?)
}

/// `[name]` or `[name<operator>value]` after `[`.
fn attribute(text: &str) -> Option<(Test<'_>, &str)> {
    let (attr, rest) = ident(text)?;
    if let Some(rest) = rest.strip_prefix(']') {
        return Some((Test::Attribute(attr, ' ', "".into()), rest));
    }
    let (operator, rest) = match rest.strip_prefix('=') {
        Some(rest) => ('=', rest),
        None => {
            let operator = rest
                .chars()
                .next()
                .filter(|c| matches!(c, '~' | '|' | '^' | '$'))?;
            (operator, rest[1..].strip_prefix('=')?)
        }
    };
    let (value, rest) = match rest.strip_prefix('"') {
        Some(quoted) => {
            let (value, rest) = quoted.split_once('"')?;
            (Cow::Borrowed(value), rest)
        }
        None => ident(rest)?,
    };
    let rest = rest.strip_prefix(']').filter(|_| !value.contains('\\'))?;
    Some((Test::Attribute(attr, operator, value), rest))
}

fn is_xml_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

/// The elements of the document by tag, class, and id, so that one selector does not walk all of them.
struct Index<'a> {
    tree: &'a Tree,
    elements: Vec<usize>,
    by_name: HashMap<(char, &'a str), Vec<usize>>,
    /// The previous sibling of the element, and whether it is the last one.
    siblings: HashMap<usize, (Option<usize>, bool)>,
}

impl<'a> Index<'a> {
    fn new(tree: &'a Tree) -> Self {
        let elements = tree.elements();
        let mut by_name: HashMap<(char, &str), Vec<usize>> = HashMap::new();
        let mut siblings = HashMap::new();
        for &i in &elements {
            let classes = tree
                .attr(i, "class")
                .unwrap_or_default()
                .split(is_xml_space);
            let tag = tree.name(i).map(|name| ('<', name));
            let id = tree.attr(i, "id").map(|id| ('#', id));
            for key in classes.map(|class| ('.', class)).chain(tag).chain(id) {
                let found = by_name.entry(key).or_default();
                if found.last() != Some(&i) {
                    found.push(i);
                }
            }
            let mut previous = None;
            for &child in tree.nodes[i]
                .children
                .iter()
                .filter(|&&c| tree.name(c).is_some())
            {
                siblings.insert(child, (previous, false));
                previous = Some(child);
            }
            if let Some(entry) = previous.and_then(|last| siblings.get_mut(&last)) {
                entry.1 = true;
            }
        }
        siblings.insert(tree.root(), (None, true));
        Self {
            tree,
            elements,
            by_name,
            siblings,
        }
    }

    /// `CSSSelector(selector)(page)`.
    fn select(&self, selector: &str, budget: &mut Budget) -> Result<Vec<usize>, SanitizeError> {
        let Some(parts) = parse(selector) else {
            return Ok(Vec::new());
        };
        let Some((_, last)) = parts.last() else {
            return Ok(Vec::new());
        };
        let keys = last.tests.iter().filter_map(|test| match test {
            Test::Class(class) => Some(('.', &**class)),
            Test::Attribute(name, '=', id) if name == "id" => Some(('#', &**id)),
            _ => None,
        });
        let keys = keys.chain(last.tag.as_deref().map(|tag| ('<', tag)));
        let found = keys.map(|key| self.by_name.get(&key).map_or(&[][..], Vec::as_slice));
        let candidates = found
            .min_by_key(|found| found.len())
            .unwrap_or(&self.elements);
        budget.spend(1)?;
        let mut out = Vec::new();
        for &element in candidates {
            if self.matches(element, &parts, budget)? {
                out.push(element);
            }
        }
        Ok(out)
    }

    /// `element` matches the last part of `parts`, and the rest match its ancestors or siblings.
    fn matches(
        &self,
        element: usize,
        parts: &[(char, Compound<'_>)],
        budget: &mut Budget,
    ) -> Result<bool, SanitizeError> {
        let Some(((combinator, compound), before)) = parts.split_last() else {
            return Ok(true);
        };
        budget.spend(1 + compound.tests.len())?;
        if !self.is_match(element, compound, budget)? {
            return Ok(false);
        }
        if before.is_empty() {
            return Ok(true);
        }
        let step = |i: usize| match combinator {
            ' ' | '>' => Some(self.tree.nodes[i].parent).filter(|&p| self.tree.name(p).is_some()),
            _ => self.siblings.get(&i).and_then(|(previous, _)| *previous),
        };
        let mut next = step(element);
        while let Some(i) = next {
            if self.matches(i, before, budget)? {
                return Ok(true);
            }
            next = step(i).filter(|_| matches!(combinator, ' ' | '~'));
        }
        Ok(false)
    }

    fn is_match(
        &self,
        element: usize,
        compound: &Compound<'_>,
        budget: &mut Budget,
    ) -> Result<bool, SanitizeError> {
        if compound.tag.is_some() && self.tree.name(element) != compound.tag.as_deref() {
            return Ok(false);
        }
        let count = self.tree.attr_count(element);
        for test in &compound.tests {
            let has_word = |text: &str, word: &str| text.split(is_xml_space).any(|w| w == word);
            let is_match = match test {
                Test::Class(class) => {
                    budget.spend(count)?;
                    let classes = self.tree.attr(element, "class").unwrap_or_default();
                    budget.read(classes.len())?;
                    has_word(classes, class)
                }
                Test::Attribute(name, operator, value) => {
                    budget.spend(count)?;
                    let found = self.tree.attr(element, name);
                    budget.read(found.map_or(0, str::len))?;
                    found.is_some_and(|found| match operator {
                        ' ' => true,
                        '=' => found == value,
                        '~' => !value.is_empty() && has_word(found, value),
                        '|' => found
                            .strip_prefix(&**value)
                            .is_some_and(|r| r.is_empty() || r.starts_with('-')),
                        '^' => !value.is_empty() && found.starts_with(&**value),
                        _ => !value.is_empty() && found.ends_with(&**value),
                    })
                }
                Test::FirstChild => self.siblings.get(&element).is_some_and(|s| s.0.is_none()),
                Test::LastChild => self.siblings.get(&element).is_some_and(|s| s.1),
            };
            if !is_match {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// The shape of a rule in the golden `sheets`: `[specificity, selector, "name:value;..."]`.
#[cfg(test)]
pub(crate) fn golden(rules: &[Rule]) -> serde_json::Value {
    let rules = rules.iter().map(|rule| {
        let (is_important, ids, classes, elements, sheet, index) = rule.specificity;
        let specificity = [
            usize::from(is_important),
            ids,
            classes,
            elements,
            sheet,
            index,
        ];
        let pairs: Vec<String> = rule.pairs.iter().map(|(k, v)| format!("{k}:{v}")).collect();
        serde_json::json!([specificity, rule.selector, pairs.join(";")])
    });
    rules.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_rules() {
        for bundle in [&*BUNDLE, &*BUNDLE_RTL] {
            assert_eq!(bundle.rules.len(), 167);
            assert!(
                bundle
                    .leftover
                    .contains("@media only screen and (max-width: 700px)")
            );
            for rule in &bundle.rules {
                assert!(parse(&rule.selector).is_some(), "{}", rule.selector);
            }
            assert!(bundle.rules.is_sorted_by_key(|rule| rule.specificity));
        }
        assert_ne!(BUNDLE.leftover, BUNDLE_RTL.leftover);
    }

    /// A stylesheet that copies or matches far more than its size stops at its allowance.
    #[test]
    fn bounded_cost() {
        let start = std::time::Instant::now();
        // `<p>` closes a `<p>` that is still open, so the nested ones here are `<div>`.
        let nested = format!("{}x{}", "<div><b>".repeat(120), "</b></div>".repeat(120));
        let style = |css: String, body: &str| format!("<style>{css}</style>{body}");
        // Rules with a pseudo-class are written to the remaining `<style>`, one full block (±18 KB) per selector.
        let declarations: String = (0..1000).map(|i| format!("a{i}:b;")).collect();
        let pseudo = |selectors: usize| {
            let selectors = "p:hover,".repeat(selectors);
            style(format!("{selectors}p{{{declarations}}}"), "<p>x")
        };
        let cases = [
            ("<style>p{color:red}</style>x".repeat(20_000), true),
            (
                style("p{color:red}".repeat(30_000), &"<p>x</p>".repeat(20_000)),
                false,
            ),
            (
                style(
                    format!("{}p{{{}}}", "p,".repeat(50_000), "color:red;".repeat(1000)),
                    "<p>x",
                ),
                true,
            ),
            (
                style(
                    format!(
                        "{}p{{{}}}",
                        "p:hover,".repeat(50_000),
                        (0..5000).map(|i| format!("a{i}:b;")).collect::<String>()
                    ),
                    "<p>x",
                ),
                false,
            ),
            (
                style(
                    format!("{}{{color:red}}", "div b ".repeat(100)).repeat(600),
                    &nested,
                ),
                false,
            ),
            (
                style(
                    format!("{}{{color:red}}", "b + ".repeat(20) + "b").repeat(40),
                    &"<b>x</b>".repeat(20_000),
                ),
                true,
            ),
            (pseudo(200), true),
            (pseudo(3000), false),
            (style("[a".repeat(100_000), "x"), true),
            (style("p{a:url(".repeat(100_000), "x"), true),
            (style("p{a:\"".repeat(100_000), "x"), true),
            (style("@media x{".repeat(100_000), "x"), true),
        ];
        let mut wrong = Vec::new();
        for (i, (html, is_ok)) in cases.iter().enumerate() {
            let start = std::time::Instant::now();
            let found = inline(html, true, "en");
            if found.is_ok() != *is_ok {
                wrong.push(format!("{i}: {:?} {:?}", found.err(), start.elapsed()));
            }
        }
        assert!(wrong.is_empty(), "{wrong:?} {:?}", start.elapsed());
        assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
    }

    /// Selectors of up to [`MAX_PARTS`] parts are matched, longer ones are skipped (DEV-69).
    #[test]
    fn selector_length() {
        let styled = |parts: usize, siblings: usize| {
            let chain = "b+".repeat(parts - 1);
            let siblings = "<b></b>".repeat(siblings);
            let html = format!("<style>{chain}i{{color:red}}</style>{siblings}<i>x</i>");
            let html = inline(&html, false, "en").unwrap();
            html.contains("<i style=\"color:red\">")
        };
        assert!(styled(256, 300));
        assert!(!styled(257, 300));
        assert!(!styled(200_000, 200_000));
    }
}
