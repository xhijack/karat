//! Estimator of the cost of HTML before sanitising (K-M6-37, DEV-82).
//!
//! ammonia builds a tree through html5ever, and some of its steps are not linear in the length of the text. [`run`]
//! estimates that cost without building the tree:
//!
//! 1. [`Scan`], one linear pass, counts tags, comments, and attributes: anything over [`HTML_NODES`] is rejected
//!    because its tree is tens of times larger than its text. Text with few tags is done here.
//! 2. The rest is parsed by html5ever with [`Probe`], a [`TreeSink`] that only counts calls, piece by
//!    piece, and stops as soon as [`HTML_WORK`] or [`HTML_ERROR_BYTES`] is exceeded.
//!
//! Unit of cost: one visit to an element on the parser's stack. Text with many nodes that passes takes turns
//! ([`TURN`]).

use super::SanitizeError;
use super::turn::TURN;
use crate::limits::{HTML_ERROR_BYTES, HTML_NODES, HTML_WORK, PLAIN_HTML_NODES};
use html5ever::interface::{ElementFlags, NodeOrText, QuirksMode, Tracer, TreeSink};
use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::{
    Attribute, ExpandedName, ParseOpts, QualName, local_name, ns, parse_fragment as fragment,
};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::future::Future;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

/// Extra cost allowance per tag in the source: an ordinary HTML parse takes about this much, whatever its length.
const WORK_PER_TAG: usize = 200;
/// Cost of one new node and one attribute copied with it.
const WORK_PER_NODE: usize = 100;
const WORK_PER_ATTR: usize = 8;
/// Up to this many attributes per tag the cost is considered linear.
const PLAIN_ATTRS: usize = 64;
/// Below both thresholds [`Probe`] is not run: element visits (tags times tokens) and reopened elements
/// cannot exceed [`HTML_WORK`], however they are arranged. Ordinary `msgprint` messages are far below them.
const PLAIN_VISITS: usize = 2_000_000;
const PLAIN_REOPENED: usize = 20_000;
/// Length of the pieces for [`Probe`] (bytes).
const CHUNK: usize = 128;
/// Bytes of an attribute name or value that the parser compares, and elements that `trace_handles` walks, per unit of
/// cost.
const COMPARED_PER_WORK: usize = 64;
const TRACED_PER_WORK: usize = 8;
/// Memory of one parse error that ammonia keeps until its tree is dropped, apart from the message text.
const ERROR_BYTES: usize = 64;
/// The most parse error memory that one [`is_suspect`] causes: one or two tokenizer messages, or up to
/// ten fixed tree builder messages.
const SUSPECT_BYTES: usize = 256;
/// Parse error memory per byte of text that contains `<template>`: there, even text without punctuation can be an
/// error.
const TEMPLATE_BYTES: usize = 48;
/// Memory per character that splits tokens ([`Scan::breaks`]) in text that contains a table: html5ever holds table
/// content outside a cell as a list of tokens until the next tag.
const PENDING_BYTES: usize = 48;
/// Memory of one tree node ([`HTML_NODES`]), to weigh parse errors in the same allowance.
pub(super) const NODE_BYTES: usize = 370;

/// Sanitising cost that one request has already used.
#[derive(Default)]
struct Spent {
    /// Estimated visits of text that passes without [`Probe`], at most [`PLAIN_VISITS`].
    visits: AtomicUsize,
    /// Cost above the allowance that grows with the length of the text, at most [`HTML_WORK`].
    work: AtomicUsize,
    /// Microseconds spent waiting for a turn ([`TURN`]).
    waited: AtomicU64,
}

tokio::task_local! {
    static SPENT: Arc<Spent>;
}

/// Run `request` with one allowance of sanitising cost and waiting time for all its texts. Outside of it (jobs, CLI)
/// the allowance is per text. Work moved to another thread or task must take its allowance along ([`same_request`]).
pub async fn per_request<F: Future>(request: F) -> F::Output {
    SPENT.scope(Arc::default(), request).await
}

/// `f` to be run on another thread (`spawn_blocking`) with the allowance of the request that calls this function: a
/// task-local does not go along. Called in the request task, before moving to the other thread.
pub fn same_request<T>(f: impl FnOnce() -> T) -> impl FnOnce() -> T {
    let spent = SPENT.try_with(Arc::clone);
    move || match spent {
        Ok(spent) => SPENT.sync_scope(spent, f),
        Err(_) => f(),
    }
}

/// Run `f`, which is as heavy as sanitising `weight` nodes. Above [`PLAIN_HTML_NODES`] it takes turns outside the tokio
/// workers ([`TURN`]). The caller has already limited its cost, and `f` must not ask for another turn.
pub(crate) fn in_turn<T: Send>(
    weight: usize,
    f: impl FnOnce() -> T + Send,
) -> Result<T, SanitizeError> {
    if weight <= PLAIN_HTML_NODES {
        return Ok(f());
    }
    let spent = SPENT.try_with(Arc::clone).unwrap_or_default();
    TURN.run(weight, &spent.waited, f)
}

/// Run `parse`, which builds the tree of `html`, if the tree does not exceed [`HTML_NODES`] and its cost does not
/// exceed [`HTML_WORK`], with a turn from [`in_turn`].
pub(super) fn run<T: Send>(
    html: &str,
    parse: impl FnOnce() -> T + Send,
) -> Result<T, SanitizeError> {
    let scan = Scan::run(html.as_bytes()).ok_or(SanitizeError::TooComplex)?;
    let spent = SPENT.try_with(Arc::clone).unwrap_or_default();
    in_turn(scan.weight(), || {
        if scan.is_slow(html, &spent) {
            Err(SanitizeError::TooComplex)
        } else {
            Ok(parse())
        }
    })?
}

/// Tags, comments, and attributes in `html`, at most [`HTML_NODES`]. Text rejected by [`run`] counts as that many.
pub(super) fn count_nodes(html: &str) -> usize {
    Scan::run(html.as_bytes()).map_or(HTML_NODES, |scan| scan.nodes())
}

/// Whether [`run`] rejects the text.
#[cfg(test)]
pub(super) fn too_complex(html: &str) -> bool {
    run(html, || ()).is_err()
}

/// Elements that the parser copies again: formatting elements (the list of active formatting elements), and
/// `html`/`body`, whose attributes are merged every time their tag appears again.
fn is_reopened(name: &[u8]) -> bool {
    const NAMES: [&[u8]; 16] = [
        b"a", b"b", b"big", b"code", b"em", b"font", b"i", b"nobr", b"s", b"small", b"strike",
        b"strong", b"tt", b"u", b"html", b"body",
    ];
    NAMES.iter().any(|n| n.eq_ignore_ascii_case(name))
}

/// State of the HTML tokenizer inside one tag (WHATWG specification 13.2.5, merged where the effect is the same).
#[derive(Clone, Copy)]
enum State {
    TagName,
    BeforeAttr,
    AttrName,
    AfterAttrName,
    BeforeValue,
    DoubleQuoted,
    SingleQuoted,
    Unquoted,
    AfterQuoted,
}

/// One possible reading of a tag.
#[derive(Clone, Copy, Default)]
struct Tag {
    attrs: usize,
    /// Length of all its attribute names.
    names: usize,
    /// Cost of the earlier tags in this reading.
    cost: usize,
    reopened: bool,
}

/// Count of tags and attributes, always at least as many as the tokenizer sees. Whether `<x` really opens a tag
/// depends on context that only the parser knows (comments, `<script>`, attribute content), so both possibilities are
/// followed: "outside a tag" is always alive, and each [`State`] keeps the worst reading that reaches it.
#[derive(Default)]
struct Scan {
    tags: usize,
    /// Comments, declarations, and malformed tags that become comments.
    comments: usize,
    attrs: usize,
    reopened_tags: usize,
    reopened_attrs: usize,
    /// Characters that split text into separate tokens; each token looks up the last formatting element on the stack.
    /// Line endings do not always split it, but are always counted.
    breaks: usize,
    /// There is a `table` or `template` tag, and there is a `template` tag.
    table: bool,
    template: bool,
    /// Cost of the check for duplicate attributes ([`Tag::total`]).
    cost: usize,
    /// Upper bound of the parse error memory: ammonia keeps the message of every error, also for text with almost no
    /// tags.
    error_bytes: usize,
}

impl Scan {
    fn nodes(&self) -> usize {
        self.tags + self.comments + self.attrs
    }

    /// Parse memory in units of nodes, errors included.
    fn weight(&self) -> usize {
        self.nodes() + self.error_bytes.min(HTML_ERROR_BYTES) / NODE_BYTES
    }

    /// Whether the parse cost of `html` exceeds what is left of [`HTML_WORK`], or its parse errors exceed
    /// [`HTML_ERROR_BYTES`]. The cost is recorded in `spent`; rejected text uses up what is left.
    fn is_slow(&self, html: &str, spent: &Spent) -> bool {
        let reopened = (self.reopened_tags + self.reopened_attrs / WORK_PER_ATTR) * self.tags;
        let visits = spent.visits.load(Relaxed)
            + self.tags * (self.tags + self.breaks)
            + reopened * (PLAIN_VISITS / PLAIN_REOPENED);
        let work = spent.work.load(Relaxed) + self.cost;
        let used = if work > HTML_WORK {
            None
        } else if visits <= PLAIN_VISITS && self.error_bytes <= HTML_ERROR_BYTES {
            spent.visits.store(visits, Relaxed);
            Some(work)
        } else {
            let linear = self.tags * WORK_PER_TAG + html.len();
            probe(html, HTML_WORK - work + linear).map(|(n, _)| work + n.saturating_sub(linear))
        };
        spent.work.store(used.unwrap_or(HTML_WORK), Relaxed);
        used.is_none()
    }

    /// None if the count exceeds [`HTML_NODES`], the attribute cost alone already exceeds [`HTML_WORK`], or the token
    /// list in a table could exceed [`HTML_ERROR_BYTES`].
    fn run(b: &[u8]) -> Option<Scan> {
        let count = |of: fn(u8) -> bool| b.iter().filter(|&&c| of(c)).count();
        let suspects = count(is_suspect);
        let lines = count(|c| matches!(c, b'\n' | b'\r'));
        let mut scan = Scan {
            breaks: lines + count(|c| matches!(c, b'&' | 0)),
            ..Scan::default()
        };
        let mut live: Vec<(State, Tag)> = Vec::new();
        let mut next: Vec<(State, Tag)> = Vec::new();
        // Worst cost outside a tag.
        let mut outside = 0;
        // Position of the first letter of the next tag name, and whether that tag [`is_reopened`].
        let mut start: Option<(usize, bool)> = None;
        let mut i = 0;
        while i < b.len() {
            if live.is_empty() && start.is_none() {
                match b[i..].iter().position(|&c| c == b'<') {
                    Some(p) => i += p,
                    None => break,
                }
            }
            // Shortcut for the usual state: one reading, and no new tag or attribute at this position.
            if let [(state, tag)] = &mut live[..]
                && start.is_none()
                && b[i] != b'<'
                && let Step::To(to) = step(*state, b[i])
            {
                *state = to;
                tag.names += usize::from(matches!(to, State::AttrName));
                i += 1;
                continue;
            }
            if scan.nodes() > HTML_NODES {
                return None;
            }
            let mut new_attr = false;
            for &(state, mut tag) in &live {
                match step(state, b[i]) {
                    Step::To(state) => {
                        tag.names += usize::from(matches!(state, State::AttrName));
                        merge(&mut next, state, tag);
                    }
                    Step::NewAttr => {
                        // The previous name is complete and is compared with all names before it.
                        if tag.total() > HTML_WORK {
                            return None;
                        }
                        tag.attrs += 1;
                        tag.names += 1;
                        new_attr = true;
                        scan.reopened_attrs += usize::from(tag.reopened);
                        merge(&mut next, State::AttrName, tag);
                    }
                    Step::Close => {
                        outside = outside.max(tag.total());
                        if outside > HTML_WORK {
                            return None;
                        }
                    }
                }
            }
            scan.attrs += usize::from(new_attr);
            if let Some((_, reopened)) = start.take_if(|(at, _)| *at == i) {
                scan.tags += 1;
                scan.reopened_tags += usize::from(reopened);
                let tag = Tag {
                    cost: outside,
                    reopened,
                    ..Tag::default()
                };
                merge(&mut next, State::TagName, tag);
            } else if b[i] == b'<' {
                let name = i + 1 + usize::from(b.get(i + 1) == Some(&b'/'));
                if b.get(name).is_some_and(u8::is_ascii_alphabetic) {
                    let end = b[name..]
                        .iter()
                        .take(9)
                        .position(|&c| is_space(c) || matches!(c, b'/' | b'>'));
                    let tag = end.map_or(&b[..0], |n| &b[name..name + n]);
                    scan.template |= tag.eq_ignore_ascii_case(b"template");
                    scan.table |= scan.template || tag.eq_ignore_ascii_case(b"table");
                    start = Some((name, is_reopened(tag)));
                } else if matches!(b.get(i + 1), Some(b'!' | b'?' | b'/')) {
                    scan.comments += 1;
                }
            }
            live.clear();
            std::mem::swap(&mut live, &mut next);
            i += 1;
        }
        scan.cost = outside;
        // Inside a table a line ending can cause errors too, one per token on both sides of it.
        let in_table = if scan.table { lines } else { 0 };
        let per_byte = if scan.template { TEMPLATE_BYTES } else { 1 };
        scan.error_bytes = (suspects + in_table) * SUSPECT_BYTES + b.len() * per_byte;
        let pending = scan.table && scan.breaks * PENDING_BYTES > HTML_ERROR_BYTES;
        (scan.nodes() <= HTML_NODES && !pending).then_some(scan)
    }
}

fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0c)
}

/// Bytes that can cause a parse error, or open a tag, comment, or character reference that causes one.
fn is_suspect(c: u8) -> bool {
    matches!(c, b'<' | b'"' | b'\'' | b'=' | b'`' | b'&' | b'/' | 0)
}

impl Tag {
    /// [`Tag::cost`] including the duplicate attribute check of this tag: each name is compared with all earlier names,
    /// and names of the same length are read up to the first byte that differs.
    fn total(&self) -> usize {
        if self.attrs <= PLAIN_ATTRS {
            return self.cost;
        }
        self.cost + self.attrs * (self.attrs + self.names / COMPARED_PER_WORK) / 2
    }
}

fn merge(paths: &mut Vec<(State, Tag)>, state: State, tag: Tag) {
    let same = |s: State| std::mem::discriminant(&s) == std::mem::discriminant(&state);
    match paths.iter_mut().find(|(s, _)| same(*s)) {
        Some((_, old)) => {
            old.attrs = old.attrs.max(tag.attrs);
            old.names = old.names.max(tag.names);
            old.cost = old.cost.max(tag.cost);
            old.reopened |= tag.reopened;
        }
        None => paths.push((state, tag)),
    }
}

enum Step {
    To(State),
    /// First character of a new attribute name.
    NewAttr,
    /// The `>` that closes the tag.
    Close,
}

fn step(state: State, c: u8) -> Step {
    use State::*;
    let space = is_space(c);
    Step::To(match (state, c) {
        (DoubleQuoted, b'"') | (SingleQuoted, b'\'') => AfterQuoted,
        (DoubleQuoted | SingleQuoted, _) => state,
        (_, b'>') => return Step::Close,
        (Unquoted, _) if !space => Unquoted,
        (BeforeValue, b'"') => DoubleQuoted,
        (BeforeValue, b'\'') => SingleQuoted,
        (BeforeValue, _) if space => BeforeValue,
        (BeforeValue, _) => Unquoted,
        (AttrName | AfterAttrName, b'=') => BeforeValue,
        (AttrName | AfterAttrName, _) if space => AfterAttrName,
        (_, b'/') => BeforeAttr,
        (_, _) if space => BeforeAttr,
        (TagName | AttrName, _) => state,
        (BeforeAttr | AfterAttrName | AfterQuoted | Unquoted, _) => return Step::NewAttr,
    })
}

/// Parse `html` with [`Probe`]: its cost and error memory, or None as soon as the cost exceeds `max` or the errors
/// exceed [`HTML_ERROR_BYTES`].
fn probe(html: &str, max: usize) -> Option<(usize, usize)> {
    // Same as `ammonia::Builder::make_parser`.
    let mut parser = fragment(
        Probe::default(),
        ParseOpts::default(),
        QualName::new(None, ns!(html), local_name!("div")),
        vec![],
        false,
    );
    let mut rest = html;
    while !rest.is_empty() {
        let (chunk, tail) = rest.split_at(rest.floor_char_boundary(CHUNK));
        rest = tail;
        parser.process(StrTendril::from_slice(chunk));
        // An end tag looks for its match in the list of formatting elements, and a start tag compares itself with that
        // list, without calling `TreeSink`; the length of the list is read through `trace_handles`.
        let builder = &parser.tokenizer.sink;
        let open = Open::default();
        builder.trace_handles(&open);
        let sink = &builder.sink;
        sink.add(open.search() * chunk.bytes().filter(|&c| c == b'<').count());
        sink.add(open.elements.get() / TRACED_PER_WORK);
        sink.open.replace(open);
        if sink.is_over(max) {
            return None;
        }
    }
    // Table content outside a cell that is still held is only moved at the end of the text.
    parser.tokenizer.end();
    let sink = &parser.tokenizer.sink.sink;
    (!sink.is_over(max)).then(|| (sink.work.get(), sink.errors.get()))
}

/// Open elements and active formatting elements.
#[derive(Default)]
struct Open {
    elements: Cell<usize>,
    /// How many of them are formatting elements, and the number of their attributes.
    formats: Cell<usize>,
    format_attrs: Cell<usize>,
}

impl Open {
    /// Cost of looking for one element among them.
    fn search(&self) -> usize {
        self.elements.get() + self.format_attrs.get()
    }
}

impl Tracer for Open {
    type Handle = Handle;
    fn trace_handle(&self, node: &Handle) {
        self.elements.set(self.elements.get() + 1);
        if node.reopened {
            self.formats.set(self.formats.get() + 1);
            self.format_attrs
                .set(self.format_attrs.get() + node.attrs.get());
        }
    }
}

/// Number of children of one node, shared with its children so that it stays readable after their parent is replaced.
type Children = Rc<Cell<usize>>;

struct Node {
    name: QualName,
    reopened: bool,
    attrs: Cell<usize>,
    mathml_integration_point: bool,
    template: Option<Handle>,
    parent: RefCell<Option<Children>>,
    children: RefCell<Children>,
}

type Handle = Rc<Node>;

/// [`TreeSink`] without a tree: only element names, child counts, and cost.
struct Probe {
    document: Handle,
    work: Cell<usize>,
    /// Memory of the parse error messages.
    errors: Cell<usize>,
    /// Parser state after the previous piece.
    open: RefCell<Open>,
}

impl Default for Probe {
    fn default() -> Self {
        Self {
            document: node(QualName::new(None, ns!(), local_name!("")), 0),
            work: Cell::default(),
            errors: Cell::default(),
            open: RefCell::default(),
        }
    }
}

fn node(name: QualName, attrs: usize) -> Handle {
    Rc::new(Node {
        reopened: is_reopened(name.local.as_bytes()),
        name,
        attrs: Cell::new(attrs),
        mathml_integration_point: false,
        template: None,
        parent: RefCell::default(),
        children: RefCell::default(),
    })
}

impl Probe {
    fn add(&self, n: usize) {
        self.work.set(self.work.get().saturating_add(n));
    }

    fn is_over(&self, max: usize) -> bool {
        self.work.get() > max || self.errors.get() > HTML_ERROR_BYTES
    }

    fn attach(&self, children: &Children, child: NodeOrText<Handle>) {
        children.set(children.get() + 1);
        if let NodeOrText::AppendNode(child) = child {
            child.parent.replace(Some(children.clone()));
        }
    }
}

impl TreeSink for Probe {
    type Handle = Handle;
    type Output = ();
    type ElemName<'a> = ExpandedName<'a>;

    fn finish(self) {}
    fn parse_error(&self, message: Cow<'static, str>) {
        self.errors
            .set(self.errors.get() + ERROR_BYTES + message.len());
    }
    fn set_quirks_mode(&self, _: QuirksMode) {}
    fn append_doctype_to_document(&self, _: StrTendril, _: StrTendril, _: StrTendril) {}

    fn get_document(&self) -> Handle {
        self.document.clone()
    }

    fn get_template_contents(&self, target: &Handle) -> Handle {
        target.template.as_ref().unwrap_or(target).clone()
    }

    fn elem_name<'a>(&'a self, target: &'a Handle) -> ExpandedName<'a> {
        self.add(1);
        target.name.expanded()
    }

    fn same_node(&self, x: &Handle, y: &Handle) -> bool {
        self.add(1);
        Rc::ptr_eq(x, y)
    }

    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, flags: ElementFlags) -> Handle {
        let mut node = node(name, attrs.len());
        self.add(WORK_PER_NODE + WORK_PER_ATTR * attrs.len());
        if node.reopened {
            // This tag is compared with every active formatting element: name and value of all its attributes.
            let bytes: usize = attrs
                .iter()
                .map(|a| a.name.local.len() + a.value.len())
                .sum();
            let open = self.open.borrow();
            self.add(attrs.len() * open.search() + bytes / COMPARED_PER_WORK * open.formats.get());
        }
        if let Some(n) = Rc::get_mut(&mut node) {
            n.mathml_integration_point = flags.mathml_annotation_xml_integration_point;
            n.template = flags
                .template
                .then(|| self::node(self.document.name.clone(), 0));
        }
        node
    }

    fn create_comment(&self, _: StrTendril) -> Handle {
        node(self.document.name.clone(), 0)
    }

    fn create_pi(&self, _: StrTendril, _: StrTendril) -> Handle {
        node(self.document.name.clone(), 0)
    }

    fn append(&self, parent: &Handle, child: NodeOrText<Handle>) {
        self.attach(&parent.children.borrow(), child);
    }

    fn append_before_sibling(&self, sibling: &Handle, child: NodeOrText<Handle>) {
        // The position of `sibling` is looked up among all children of its parent.
        let parent = sibling.parent.borrow().clone().unwrap_or_default();
        self.add(parent.get());
        if let NodeOrText::AppendNode(child) = &child {
            self.remove_from_parent(child);
        }
        self.attach(&parent, child);
    }

    fn append_based_on_parent_node(
        &self,
        element: &Handle,
        prev_element: &Handle,
        child: NodeOrText<Handle>,
    ) {
        if element.parent.borrow().is_some() {
            self.append_before_sibling(element, child);
        } else {
            self.append(prev_element, child);
        }
    }

    fn add_attrs_if_missing(&self, target: &Handle, attrs: Vec<Attribute>) {
        // The old attributes are collected into a hash table again on every call.
        target.attrs.set(target.attrs.get() + attrs.len());
        self.add(WORK_PER_ATTR * target.attrs.get());
    }

    fn remove_from_parent(&self, target: &Handle) {
        if let Some(parent) = target.parent.take() {
            self.add(parent.get());
            parent.set(parent.get().saturating_sub(1));
        }
    }

    fn reparent_children(&self, node: &Handle, new_parent: &Handle) {
        // Only called by the adoption agency, with a `new_parent` that was just created (no children).
        self.add(node.children.borrow().get());
        new_parent.children.swap(&node.children);
    }

    fn is_mathml_annotation_xml_integration_point(&self, target: &Handle) -> bool {
        target.mathml_integration_point
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::html::soup::find_all_class;
    use crate::html::within;
    use crate::limits::{HTML_NODES_IN_FLIGHT, HTML_WAIT};
    use crate::markdown::{MarkdownError, md_to_html};

    /// Time limit for tests that could hang if the cost is no longer bounded.
    const LIMIT: std::time::Duration = std::time::Duration::from_secs(20);

    /// Tags, tags that the parser reopens, and their attributes.
    fn scan(html: &str) -> (usize, usize, usize) {
        let s = Scan::run(html.as_bytes()).unwrap();
        (s.tags, s.reopened_tags, s.reopened_attrs)
    }

    /// Result of [`too_complex`] for `n` identical texts in one request, then for one other text.
    fn in_one_request(text: &str, n: usize, last: &str) -> (Vec<bool>, bool) {
        let request = per_request(async {
            (
                (0..n).map(|_| too_complex(text)).collect(),
                too_complex(last),
            )
        });
        let runtime = tokio::runtime::Builder::new_current_thread().build();
        runtime.unwrap().block_on(request)
    }

    /// All texts of one request share the cost allowance, also those that each pass without [`Probe`]; outside a
    /// request the allowance is per text. Ordinary HTML does not use any of it.
    #[test]
    fn cost_summed_per_request() {
        within(LIMIT, || {
            let attrs = |n: usize| (0..n).map(|i| format!(" a{i}")).collect::<String>();
            let many_attrs = format!("<div{}>", attrs((4 * HTML_WORK / 5).isqrt()));
            let plain = "<p>satu <b>dua</b></p>\n".repeat(300);
            for text in [many_attrs, "<div>".repeat(1000), "<span>".repeat(1600)] {
                assert!((0..40).all(|_| !too_complex(&text)));
                let (refused, plain_refused) = in_one_request(&text, 40, &plain);
                assert!(!refused[1] && refused.is_sorted() && refused[39]);
                assert!(!plain_refused);
            }
            let (refused, _) = in_one_request(&plain, 200, "");
            assert!(!refused.contains(&true));
        });
    }

    /// The request's allowance goes along to another thread through [`same_request`], both ways; without a request the
    /// allowance is per text.
    #[test]
    fn budget_follows_to_other_thread() {
        within(LIMIT, || {
            // About three quarters of the allowance.
            let attrs = (0..(7 * HTML_WORK / 5).isqrt()).map(|i| format!(" a{i}"));
            let text = Arc::new(format!("<div{}>", attrs.collect::<String>()));
            let elsewhere = |n: usize| {
                let text = text.clone();
                tokio::task::spawn_blocking(same_request(move || {
                    (0..n).map(|_| too_complex(&text)).collect::<Vec<_>>()
                }))
            };
            let runtime = tokio::runtime::Builder::new_current_thread().build();
            runtime.unwrap().block_on(async {
                per_request(async {
                    assert_eq!(elsewhere(1).await.unwrap(), [false]);
                    assert_eq!(elsewhere(2).await.unwrap(), [true, true]);
                    assert!(too_complex(&text));
                })
                .await;
                per_request(async {
                    assert!(!too_complex(&text));
                    assert_eq!(elsewhere(1).await.unwrap(), [true]);
                })
                .await;
                assert_eq!(elsewhere(3).await.unwrap(), [false; 3]);
            });
        });
    }

    /// The mention search and the markdown conversion take turns together with sanitising when they are heavy (many
    /// tags, long text, or text that is read again): while there are no turns left and the request's waiting time is
    /// used up, all of them answer [`SanitizeError::Busy`]. Small ones are still served.
    #[test]
    fn large_work_takes_turns() {
        within(4 * LIMIT, || {
            let mention = "<p class=mention>";
            let tags = mention.repeat(PLAIN_HTML_NODES);
            let text = format!("{mention}{}", "x".repeat(NODE_BYTES * PLAIN_HTML_NODES / 2));
            let reread = "[".repeat(3_000);
            let find = |html: &str| find_all_class(html, "mention").map(|found| found.len());
            let convert = |text: &str| match md_to_html(text) {
                Ok(_) => Ok(()),
                Err(MarkdownError::Sanitize(e)) => Err(e),
                Err(e) => panic!("{e}"),
            };
            let check = || {
                let waited = AtomicU64::new(HTML_WAIT.as_micros().try_into().unwrap());
                let spent = Spent {
                    waited,
                    ..Spent::default()
                };
                SPENT.sync_scope(Arc::new(spent), || {
                    let heavy = [
                        run(&tags, || ()),
                        find(&tags).map(drop),
                        find(&text).map(drop),
                        convert(&reread),
                        convert(&text[mention.len()..]),
                    ];
                    (heavy, find(mention), convert("*a*"))
                })
            };
            // Another test may be using the same turns.
            let full = std::iter::repeat_with(|| {
                TURN.run(HTML_NODES_IN_FLIGHT, &AtomicU64::new(0), check)
            });
            let got = full.flatten().next().unwrap();
            assert_eq!(got, ([Err(SanitizeError::Busy); 5], Ok(1), Ok(())));
            assert_eq!(find(&tags), Ok(PLAIN_HTML_NODES));
            assert_eq!(find(&text), Ok(1));
            assert_eq!(convert(&reread), Ok(()));
            assert_eq!(count_nodes(&"<p>".repeat(HTML_NODES + 1)), HTML_NODES);
        });
    }

    /// Limit on the number of nodes: elements, end tags, comments, and attributes are counted together.
    #[test]
    fn node_count_limit() {
        within(LIMIT, || {
            let fit = HTML_NODES - 2;
            for part in ["<p>x", "<br>", "<!---->", "<?>", "</>", "<!x>"] {
                assert!(!too_complex(&format!("<br>{}", part.repeat(fit))), "{part}");
                assert!(
                    too_complex(&format!("<br>{}", part.repeat(fit + 2))),
                    "{part}"
                );
            }
            let tag = format!("<br{}>", " a='b' c".repeat(20));
            assert!(!too_complex(&tag.repeat(HTML_NODES / 41)));
            assert!(too_complex(&tag.repeat(HTML_NODES / 41 + 1)));
            // Text without markup is not counted.
            assert!(!too_complex(&"a < b, ".repeat(HTML_NODES + 1)));
        });
    }

    #[test]
    fn tag_and_attribute_counts() {
        assert_eq!(scan("a < b & c </ x> <3 <!-- x -->"), (0, 0, 0));
        assert_eq!(scan("<div a b='c d' e=f/g h></div x>"), (2, 0, 0));
        assert_eq!(scan("<A HREF=\"x y\" b/c = d e></a\n>"), (2, 2, 4));
        assert_eq!(scan("<b a='x'b=\"y\"c><strongs x><strong x>"), (3, 2, 4));
        // The tag name contains `=` and `\"`; the attributes after it are still counted.
        assert_eq!(scan("</b=\" x y z>"), (1, 0, 0));
        assert_eq!(scan("</b x=\"y z\" t>"), (1, 1, 2));
    }

    /// A tag in a comment with an unclosed quote does not hide the attributes of the tag after it.
    #[test]
    fn other_possibilities_still_followed() {
        let attrs = |n: usize| (0..n).map(|i| format!(" a{i}")).collect::<String>();
        // Minus the cost of comparing the names.
        let fit = (2 * HTML_WORK).isqrt() - 100;
        for prefix in [
            "",
            "<!-- <a x=\" -->",
            "<script>if (a <b && c=='x) </script>",
        ] {
            assert!(!too_complex(&format!("{prefix}<div{}>", attrs(fit))));
            assert!(too_complex(&format!("{prefix}<div{}>", attrs(fit + 101))));
        }
        // The length of the names is counted too.
        let named = |len: usize| {
            let names = (0..1000).map(|i| format!(" {i:x>len$}"));
            format!("<div{}>", names.collect::<String>())
        };
        assert!(!too_complex(&named(20)));
        assert!(too_complex(&named(1000)));
    }

    /// Parse errors use memory even if they do not become nodes: their number is limited, and [`Scan`] never estimates
    /// it too low.
    #[test]
    fn parse_errors_are_limited() {
        within(LIMIT, || {
            let fit = HTML_ERROR_BYTES / 200;
            for part in ["a < b, ", "<br/a>", "\"&x;'"] {
                assert!(
                    !too_complex(&part.repeat(fit.min(HTML_NODES / 2))),
                    "{part}"
                );
            }
            assert!(!too_complex(&"< ".repeat(fit)));
            assert!(too_complex(&"< ".repeat(3 * fit)));
            assert!(too_complex(&"< satu dua tiga".repeat(3 * fit)));
            // Inside a template even text without punctuation is counted.
            let words = |n: usize| format!("<template><col>{}", "a ".repeat(n));
            assert!(!too_complex(&words(1_000_000)));
            assert!(too_complex(&words(1_400_000)));
            // Text with many errors takes turns too, even without nodes.
            let queued =
                |html: String| Scan::run(html.as_bytes()).unwrap().weight() > PLAIN_HTML_NODES;
            assert!(!queued("< ".repeat(1_000)) && queued("< ".repeat(100_000)));
            assert!(!queued(words(1_000)) && queued(words(100_000)));
            let parts = [
                "<",
                ">",
                "/",
                "=",
                "\"",
                "'",
                "`",
                "&",
                "\0",
                "!",
                "--",
                "?",
                " ",
                "x",
                "b",
                "&#0;",
                "&#x110000;",
                "&amp",
                "<p>",
                "</b>",
                "<b a=1 a>",
                "<table>",
                "<!doctype",
                "<![CDATA[",
                "<svg>",
                "<select>",
                "<br/>",
                "<template>",
                "</template>",
                "<colgroup>",
                "<col>",
                "<tr>",
                "<td>",
                "</table>",
                "\n",
                "\r",
                "a ",
            ];
            let mut seed = 1u64;
            for round in 0..10_000 {
                let mut text = String::new();
                for _ in 0..1 + round % 40 {
                    seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                    text.push_str(parts[(seed >> 33) as usize % parts.len()]);
                }
                let Some(scan) = Scan::run(text.as_bytes()) else {
                    panic!("{text:?}");
                };
                let (_, errors) = probe(&text, HTML_WORK).unwrap();
                assert!(
                    errors <= scan.error_bytes,
                    "{errors} > {}: {text:?}",
                    scan.error_bytes
                );
            }
        });
    }

    /// An error memory estimate over the limit only makes [`Probe`] run; the actual errors decide.
    #[test]
    fn error_estimate_settled_by_probe() {
        within(LIMIT, || {
            for text in [
                "a/b ".repeat(500_000),
                "\"kata\" ".repeat(300_000),
                format!("<template></template>{}", "kata ".repeat(500_000)),
            ] {
                let scan = Scan::run(text.as_bytes()).unwrap();
                assert!(scan.error_bytes > HTML_ERROR_BYTES, "{text:.30}");
                assert!(!too_complex(&text), "{text:.30}");
            }
        });
    }

    /// Table content outside a cell is held as a list of tokens: its size is limited and helps decide whether to take a
    /// turn.
    #[test]
    fn tokens_inside_table_are_limited() {
        within(LIMIT, || {
            let lines = |tag: &str, n: usize| format!("{tag}{}", "\n".repeat(n));
            let fit = HTML_ERROR_BYTES / PENDING_BYTES;
            for tag in [
                "<table>",
                "<TABLE class=x>",
                "<template>",
                "x</table><table/>",
            ] {
                assert!(!too_complex(&lines(tag, fit)), "{tag}");
                assert!(too_complex(&lines(tag, fit + 1)), "{tag}");
            }
            for tag in ["", "<p>", "<tables>", "</div>"] {
                assert!(!too_complex(&lines(tag, fit + 1)), "{tag}");
            }
            let weight = |tag: &str| {
                let scan = Scan::run(lines(tag, 100_000).as_bytes());
                scan.unwrap().weight()
            };
            assert!(weight("<p>") < PLAIN_HTML_NODES && weight("<table>") > PLAIN_HTML_NODES);
        });
    }

    /// Deep nesting is accepted at a reasonable size and rejected above [`HTML_WORK`].
    #[test]
    fn expensive_html_is_rejected() {
        within(LIMIT, || {
            assert!(!too_complex(&"<div>".repeat(40)));
            assert!(too_complex(&"<div>".repeat(10_000)));
        });
    }

    /// A reasonable long document is never rejected, however long it is.
    #[test]
    fn long_document_accepted() {
        within(LIMIT, || {
            let row = "<tr class=\"r\"><td style=\"width: 10%\"><b>1</b></td><td><a href=\"/app/x\" \
                   class='y'>x &amp; y</a><br>\n<font color=red>z</font></td></tr>\n";
            for (head, tail) in [
                ("<div><div><div><table>", "</table>"),
                ("<p><b><i>", ""),
                ("<div class=\"ql-editor read-mode\"><ul><li><p>", ""),
            ] {
                assert!(!too_complex(&format!("{head}{}{tail}", row.repeat(20_000))));
            }
            let text = "<p>satu <i>dua</i> &lt; tiga</p>\n".repeat(50_000);
            assert!(!too_complex(&format!("<div>{text}</div>")));
            // A tidy table up to the node limit, as large as the body limit, with line endings between all its tags.
            let cell = format!("<tr>\n<td>{}&nbsp;</td>\n</tr>\n", "isi sel ".repeat(23));
            let table = format!("<table>\n{}</table>", cell.repeat(HTML_NODES / 4 - 1));
            assert!(table.len() > 25 << 20 && !too_complex(&table));
            // One long attribute and one long comment are not many attributes.
            let words = "M 10 10 ".repeat(20_000);
            assert!(!too_complex(&format!("<svg><path d=\"{words}\"/></svg>")));
            assert!(!too_complex(&format!("<!-- {words} --><b>x</b>")));
        });
    }
}
