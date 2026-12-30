//! Edits the source of a print template before it is compiled (K-M6-99, K-M6-101).
//!
//! The minijinja engine runs comparisons, `in`, `~`, `%`, `.name`, `[...]`, slices, `for`, and `include` without
//! asking the value, so a result that differs from Jinja2 cannot be recognized while rendering. Here all of them
//! become filters of `super::ops` and `super::jinja` with the Python meaning: `a == b` becomes `((a)|karat_eq(b))`.
//! Blocks that have their own namespace in Jinja2 are wrapped in `{% with %}`. The number of lines does not change.
//!
//! Every syntax form is named: one that has not been compared with Jinja2 yet is rejected with D-4 and its name
//! (STUB S-DESK-10). What does not survive in the minijinja syntax tree, such as `with context` and the spelling of
//! numbers, is read from the text.

use super::jinja::{self, GLOBALS};
use super::ops::{ATTRIBUTE, ITEM, LOOPED, SLICE};
use crate::www::env::unsupported;
use minijinja::Error;
use minijinja::machinery::ast::{
    BinOp, BinOpKind, CallArg, Compare, Expr, ForLoop, FromImport, Macro, Slice, Spanned, Stmt,
    Test,
};
use minijinja::machinery::{Span, parse};
use std::collections::BTreeSet;
use std::ops::Range;

/// The template name in `include`. Its argument: this template has already set variables there.
pub(super) const NAME: &str = "karat_name";
/// The same, inside a macro of a template that is `include`d or `import`ed: minijinja does not give it the
/// variables of that template's caller.
pub(super) const NAME_MACRO: &str = "karat_name_macro";
/// The same, in a template that is `import`ed without context.
pub(super) const NAME_ALONE: &str = "karat_name_alone";
/// The same, in `import` without and with `with context`.
pub(super) const IMPORT: &str = "karat_import";
pub(super) const IMPORT_CONTEXT: &str = "karat_import_context";
/// One name from `from ... import`.
pub(super) const EXPORT: &str = "karat_export";
/// A macro argument.
pub(super) const ARGUMENT: &str = "karat_arg";
/// The result of `a if b` when the condition is not met.
pub(super) const NOTHING: &str = "karat_nothing";
/// Makes sure that a name is not in the context.
pub(super) const ABSENT: &str = "karat_absent";
/// Makes sure that the result of `{% filter %}` is text.
pub(super) const TEXT: &str = "karat_text";
pub(super) const CONCAT: &str = "karat_concat";
pub(super) const CHAIN: &str = "karat_chain";
/// A `{...}` key that is not a constant.
pub(super) const KEY: &str = "karat_key";

/// The temporary variable of `from ... import`.
const MODULE: &str = "karat_module";

/// How a template is used.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(super) enum Role {
    /// Rendered directly.
    #[default]
    Page,
    /// `include`d, or rendered through its path.
    Included,
    /// Used by `import ... with context`.
    Module,
    /// `import`ed without context: in Jinja2 it does not see its caller's variables, in minijinja it does.
    AloneModule,
}

pub(super) fn rewrite(source: &str, role: Role) -> Result<String, Error> {
    if let Some(feature) = lexed(source) {
        return refuse(feature);
    }
    let done = pass(source, role, true)?;
    // minijinja makes no promise about positions in its syntax tree: the result must contain nothing that still needs
    // editing.
    match pass(&done, role, false)? == done {
        true => Ok(done),
        false => refuse("expression form"),
    }
}

fn refuse<T>(feature: &str) -> Result<T, Error> {
    Err(unsupported(format!("Jinja Print Format: {feature}")))
}

/// What the minijinja lexer reads differently without an error: the `raw` tag produces no token at all.
fn lexed(source: &str) -> Option<&'static str> {
    if source.contains(|c| ('\u{1c}'..='\u{1f}').contains(&c)) {
        return Some("control character");
    }
    let mut tags = source.split("{%").skip(1);
    let is_other_raw = tags.any(|tag| {
        let tag = tag.split("%}").next().unwrap_or_default();
        let word = tag.trim_start_matches(['-', '+']).trim();
        let is_raw = word.starts_with("raw") || word.starts_with("endraw");
        let is_other_space = |c: char| c.is_whitespace() && !c.is_ascii_whitespace();
        is_raw && (tag.contains(is_other_space) || (word.starts_with("raw") && word.ends_with('+')))
    });
    is_other_raw.then_some("tag raw")
}

fn pass(source: &str, role: Role, is_first: bool) -> Result<String, Error> {
    // Syntax errors are reported when the result is compiled.
    let Ok(Stmt::Template(template)) = parse(source, "<template>", Default::default()) else {
        return Ok(source.to_owned());
    };
    let mut pass = Pass {
        source,
        is_first,
        role,
        ..Pass::default()
    };
    let top = pass.frame(|pass| pass.body(&template.children));
    if top.free.iter().any(|(name, _)| *name == "loop") {
        pass.refuse("loop outside for");
    }
    pass.objects.insert("loop");
    let is_object = |name: &&&str| pass.objects.contains(**name);
    if let Some(name) = pass.filtered.iter().find(is_object) {
        pass.refuse(format!("for filter that reads {name}"));
    } else if let Some(name) = pass.bare.iter().find(is_object) {
        pass.refuse(format!("{name} as a value"));
    }
    // In Jinja2 an `import` without context does not see the variables of its importer, in minijinja it does.
    let is_alone = role == Role::AloneModule && is_first;
    let is_outside = |name: &&str| {
        let is_early = || {
            let mut free = top.free.iter();
            free.any(|(n, places)| n == name && places.is_empty())
        };
        is_alone && !GLOBALS.contains(name) && (!top.seen.contains(name) || is_early())
    };
    let outside = top.free.iter().map(|(name, _)| name);
    let outside = outside.filter(|name| pass.direct.contains(*name) && is_outside(name));
    let outside: Vec<String> = outside.map(|name| absent(name)).collect();
    for name in outside {
        pass.edits.insert(0, (0..0, format!("{{% {name} %}}")));
    }
    for (at, mut names, has_include) in std::mem::take(&mut pass.carried) {
        let checks = names.iter().copied().filter(is_outside).map(absent);
        let checks: String = checks.map(|check| format!(" %}}{{% {check}")).collect();
        if has_include {
            // A template that is `include`d reads anything.
            names.extend(&top.seen);
        }
        let names: String = names.iter().map(|n| format!("{{{{ {n} }}}}")).collect();
        if !names.is_empty() {
            pass.insert(at, format!(" %}}{{% if false %}}{names}{{% endif "));
        }
        pass.insert(at, checks);
    }
    if let Some(feature) = pass.refused {
        return Err(unsupported(format!("Jinja Print Format: {feature}")));
    }
    // The order at the same position is fixed: inner closers are recorded first.
    pass.edits.sort_by_key(|(range, _)| range.start);
    let (mut out, mut copied) = (String::with_capacity(source.len()), 0);
    for (range, text) in &pass.edits {
        out.push_str(source.get(copied..range.start).unwrap_or_default());
        out.push_str(text);
        copied = range.end;
    }
    out.push_str(source.get(copied..).unwrap_or_default());
    Ok(out)
}

/// One Jinja2 namespace (`idtracking.py:Symbols`).
#[derive(Default)]
struct Names<'s> {
    /// What has already been read or set directly here.
    seen: BTreeSet<&'s str>,
    /// Something has already been set here.
    is_filled: bool,
    /// What is read before it is set here; with the position of each inner namespace if it was only read there.
    free: Vec<(&'s str, Vec<usize>)>,
    /// The number of enclosing `if`s, inside this namespace.
    branches: usize,
}

#[derive(Default)]
struct Pass<'s> {
    source: &'s str,
    /// Does not contain `karat_*` filters yet.
    is_first: bool,
    role: Role,
    /// The byte positions to replace and their replacements.
    edits: Vec<(Range<usize>, String)>,
    /// The number of enclosing `for`, `with`, and `block`.
    scopes: usize,
    /// The number of macros and `call` blocks so far.
    macros: usize,
    /// Every name that is read, in order.
    reads: Vec<&'s str>,
    frames: Vec<Names<'s>>,
    /// Names of `namespace` and `import` results: they have the form of a dict in minijinja, so only their attributes
    /// may be read.
    objects: BTreeSet<&'s str>,
    /// Names whose value is used as a whole, and those read by a `for` filter.
    bare: Vec<&'s str>,
    filtered: Vec<&'s str>,
    /// Inside a `for` filter.
    in_filter: bool,
    /// Directly inside a `call` block.
    in_call: bool,
    /// Inside a macro: whether it is inside another namespace.
    in_macro: Option<bool>,
    /// What is read outside macros.
    direct: BTreeSet<&'s str>,
    /// The current macro contains an `include`.
    has_include: bool,
    /// The outer names that each macro must carry: the start position of its body, the names, and whether it contains
    /// an `include`.
    carried: Vec<(usize, BTreeSet<&'s str>, bool)>,
    refused: Option<String>,
}

impl<'s> Pass<'s> {
    fn refuse(&mut self, feature: impl Into<String>) {
        self.refused.get_or_insert_with(|| feature.into());
    }

    /// Runs `inside` in a new namespace.
    fn frame(&mut self, inside: impl FnOnce(&mut Self)) -> Names<'s> {
        self.frames.push(Names::default());
        inside(self);
        self.frames.pop().unwrap_or_default()
    }

    /// The same, for a namespace inside the current one. `at` is the position of the statement.
    fn nested(&mut self, at: usize, inside: impl FnOnce(&mut Self)) -> Names<'s> {
        let names = self.frame(inside);
        if let Some(outer) = self.frames.last_mut() {
            for (name, _) in &names.free {
                if outer.seen.contains(name) {
                    continue;
                }
                match outer.free.iter_mut().find(|(n, _)| n == name) {
                    Some((_, places)) => match places.last() {
                        Some(last) if *last != at => places.push(at),
                        _ => {}
                    },
                    None => outer.free.push((name, vec![at])),
                }
            }
        }
        names
    }

    fn read(&mut self, name: &'s str) {
        self.reads.push(name);
        if self.in_macro.is_none() {
            self.direct.insert(name);
        }
        if name == "self" {
            self.refuse("self");
        }
        if self.is_first && name.starts_with("karat_") {
            // The `MODULE` of the template that contains this template.
            self.refuse(format!("name {name}"));
        }
        if name == "caller" && self.in_call {
            // In Jinja2 it is not the `caller` of the macro outside it.
            self.refuse("caller inside call");
        }
        if let Some(names) = self.frames.last_mut()
            && name != "caller"
            && names.seen.insert(name)
            && !names.free.iter().any(|(n, _)| *n == name)
        {
            names.free.push((name, Vec::new()));
        }
    }

    /// Sets `name`. Jinja2 treats a name that is first set here as missing until then, also for inner namespaces that
    /// have already read it; minijinja takes it from the context.
    fn store(&mut self, name: &'s str) {
        let Some((names, outer)) = self.frames.split_last_mut() else {
            return;
        };
        names.is_filled = true;
        if !names.seen.insert(name) {
            return;
        }
        let found = names.free.iter_mut().find(|(n, _)| *n == name);
        if names.branches > 0 {
            // Set in one `if` branch: it is still taken from outside first.
            match found {
                Some((_, places)) => places.clear(),
                None => names.free.push((name, Vec::new())),
            }
            return;
        }
        let is_outer = outer.iter().any(|names| names.seen.contains(name));
        let Some((_, places)) = found.filter(|_| self.is_first && !is_outer) else {
            return;
        };
        // The first one alone is not enough: it can be in an `if` branch that does not run.
        for at in places.clone() {
            self.insert(at, format!("{} %}}{{% ", absent(name)));
        }
    }

    /// Parameters, and what `for` sets.
    fn declare(&mut self, e: &Expr<'s>) {
        for name in targets(e) {
            if let Some(names) = self.frames.last_mut() {
                names.seen.insert(name);
                names.is_filled = true;
            }
        }
    }

    /// The template name, with a note on whether it can also see variables of this template.
    fn named(&mut self, e: &Expr<'s>, filter: &str) {
        self.expr(e);
        if !matches!(e, Expr::Filter(f) if f.name == filter) {
            let has_names = self.in_macro.is_some() || self.frames.iter().any(|f| f.is_filled);
            self.enclose(e, &format!("{filter}({has_names})"));
        }
    }

    fn insert(&mut self, at: usize, text: impl Into<String>) {
        self.edits.push((at..at, text.into()));
    }

    fn replace(&mut self, range: Range<usize>, text: impl Into<String>) {
        self.edits.push((range, text.into()));
    }

    fn text(&self, range: Range<usize>) -> &'s str {
        self.source.get(range).unwrap_or_default()
    }

    fn wrap(&mut self, e: &Expr<'s>, filter: &str) {
        self.expr(e);
        if !matches!(e, Expr::Filter(f) if f.name == filter) {
            self.enclose(e, filter);
        }
    }

    /// Two brackets: `a + (b)` ends at `)`, and a filter binds tighter than `+`.
    fn enclose(&mut self, e: &Expr<'s>, filter: &str) {
        self.insert(self.start(e), "((");
        self.insert(end(e), format!(")|{filter})"));
    }

    /// The start of the first token. The `span()` of a chained expression starts at its operator or at the token before
    /// it, so the leftmost node is used. Brackets to its left are not included; what is inserted still pairs up because
    /// brackets have no names.
    fn start(&self, e: &Expr<'s>) -> usize {
        let own = e.span().start_offset as usize;
        match e {
            Expr::Var(_) | Expr::Const(_) | Expr::List(_) | Expr::Tuple(_) | Expr::Map(_) => own,
            Expr::UnaryOp(s) => {
                let text = self.source.get(own..).unwrap_or_default();
                // `a not in b` is also a `UnaryOp`, and starts at `a`.
                match text.starts_with("not") || text.starts_with('-') {
                    true => own,
                    false => self.start(&s.expr),
                }
            }
            Expr::BinOp(s) => self.start(&s.left),
            Expr::Compare(s) => self.start(&s.expr),
            Expr::IfExpr(s) => self.start(&s.true_expr),
            Expr::Slice(s) => self.start(&s.expr),
            Expr::GetAttr(s) => self.start(&s.expr),
            Expr::GetItem(s) => self.start(&s.expr),
            Expr::Call(s) => self.start(&s.expr),
            Expr::Test(s) => self.start(&s.expr),
            Expr::Filter(s) => s.expr.as_ref().map_or(own, |e| self.start(e)),
        }
    }

    /// The operator between two parts: its content apart from spaces and brackets, and its position.
    fn operator(&self, from: usize, to: usize) -> (&'s str, Range<usize>) {
        let gap = self.text(from..to);
        let at = from + gap.len() - gap.trim_start_matches(is_around).len();
        let found = gap.trim_matches(is_around);
        (found, at..at + found.len())
    }

    /// `a <symbol> b` becomes `((a)|<filter>(b))`.
    fn binary(&mut self, s: &BinOp<'s>) {
        if matches!(s.op, BinOpKind::Concat) {
            return self.concat(s);
        }
        self.expr(&s.left);
        self.expr(&s.right);
        if matches!(s.op, BinOpKind::ScAnd | BinOpKind::ScOr) {
            return;
        }
        let (found, at) = self.operator(end(&s.left), self.start(&s.right));
        let arithmetic = ARITHMETIC.iter().find(|(symbol, _)| *symbol == found);
        let filter = comparison(found).or(arithmetic.map(|(_, filter)| *filter));
        let Some(filter) = filter else {
            return self.refuse("expression form");
        };
        self.insert(self.start(&s.left), "((");
        self.replace(at, format!(")|{filter}("));
        self.insert(end(&s.right), "))");
    }

    /// `a ~ b ~ c` becomes `((a)|karat_concat(b, c))`, without nested brackets for each part.
    fn concat(&mut self, s: &BinOp<'s>) {
        let (mut rights, mut left) = (vec![&s.right], &s.left);
        while let (Expr::BinOp(inner), Some(right)) = (left, rights.last()) {
            let is_open = self
                .text(end(left)..self.start(right))
                .trim_start()
                .starts_with('~');
            if !matches!(inner.op, BinOpKind::Concat) || !is_open {
                break;
            }
            rights.push(&inner.right);
            left = &inner.left;
        }
        self.expr(left);
        self.insert(self.start(left), "((");
        let mut from = end(left);
        for (i, right) in rights.into_iter().rev().enumerate() {
            self.expr(right);
            let (found, at) = self.operator(from, self.start(right));
            if found != "~" {
                return self.refuse("expression form");
            }
            let by = if i == 0 { ")|karat_concat(" } else { "," };
            self.replace(at, by);
            from = end(right);
        }
        self.insert(from, "))");
    }

    /// `a < b < c` becomes `((a)|karat_chain('karat_lt', b, 'karat_lt', c))`.
    fn chain(&mut self, s: &Compare<'s>) {
        self.expr(&s.expr);
        self.insert(self.start(&s.expr), "((");
        let mut from = end(&s.expr);
        for (i, op) in s.ops.iter().enumerate() {
            self.expr(&op.expr);
            let (found, at) = self.operator(from, self.start(&op.expr));
            let Some(filter) = comparison(found) else {
                return self.refuse("expression form");
            };
            let before = if i == 0 { ")|karat_chain(" } else { "," };
            self.replace(at, format!("{before}'{filter}',"));
            from = end(&op.expr);
        }
        self.insert(from, "))");
    }

    /// `a[b:c:d]` becomes `((a)|karat_slice(b,c,d))`; a bound that is not written becomes `none`.
    fn slice(&mut self, s: &Slice<'s>, close: usize) {
        self.expr(&s.expr);
        self.insert(self.start(&s.expr), "((");
        let (mut from, mut is_filled) = (end(&s.expr), true);
        let bounds = [&s.start, &s.stop, &s.step].map(Option::as_ref);
        for bound in bounds.into_iter().flatten().map(Some).chain([None]) {
            let to = bound.map_or(close, |b| self.start(b));
            for (i, c) in self.text(from..to).char_indices() {
                let by = match c {
                    '[' => format!(")|{SLICE}("),
                    ':' if is_filled => ",".to_owned(),
                    ':' => "none,".to_owned(),
                    c if c.is_whitespace() || c == '(' || c == ')' => continue,
                    _ => return self.refuse("expression form"),
                };
                self.replace(from + i..from + i + 1, by);
                is_filled = false;
            }
            if let Some(bound) = bound {
                self.expr(bound);
                (from, is_filled) = (end(bound), true);
            }
        }
        self.replace(close..close + 1, if is_filled { "))" } else { "none))" });
    }

    /// The end of the tag content that contains `from`, before `-%}`.
    fn close(&self, from: usize) -> usize {
        let rest = self.source.get(from..).unwrap_or_default();
        let rest = rest.split("%}").next().unwrap_or_default();
        from + rest.trim_end_matches(['-', '+']).len()
    }

    /// Wraps the content of a block in `{% with %}`. `header` is inside its opening tag, and `end` is at the end of
    /// `endfor` and similar.
    fn scope(&mut self, body: &[Stmt<'s>], header: usize, end: usize, tag: &str) {
        if matches!(body, [Stmt::WithBlock(w)] if w.assignments.is_empty()) {
            return;
        }
        self.insert(self.close(header), " %}{% with ");
        self.insert(end - tag.len(), "endwith %}{% ");
    }

    fn body(&mut self, body: &[Stmt<'s>]) {
        for stmt in body {
            self.stmt(stmt);
        }
    }

    /// What `set` and similar set.
    fn target(&mut self, e: &Expr<'s>) {
        match e {
            Expr::Var(v) => self.store(v.id),
            Expr::List(l) if !l.items.is_empty() => l.items.iter().for_each(|e| self.target(e)),
            Expr::Tuple(l) if !l.items.is_empty() => l.items.iter().for_each(|e| self.target(e)),
            // `set ns.total = ...`.
            Expr::GetAttr(a) => match &a.expr {
                Expr::Var(v) => {
                    self.read(v.id);
                    self.objects.insert(v.id);
                }
                _ => self.refuse("set target"),
            },
            _ => self.refuse("set target"),
        }
    }

    /// The value for `target`: only here may `namespace(...)` be written.
    fn assigned(&mut self, target: &Expr<'s>, value: &Expr<'s>) {
        match (target, value) {
            (Expr::Var(name), Expr::Call(call)) if is_var(&call.expr, "namespace") => {
                self.objects.insert(name.id);
                self.args(&call.args);
            }
            _ => self.expr(value),
        }
    }

    /// The names from `import`.
    fn imported(&mut self, name: &Expr<'s>) {
        match name {
            Expr::Var(v) => self.store(v.id),
            _ => self.refuse("import name"),
        }
    }

    fn stmt(&mut self, stmt: &Stmt<'s>) {
        match stmt {
            Stmt::Template(t) => self.body(&t.children),
            Stmt::EmitExpr(s) => {
                self.expr(&s.expr);
                let rest = self.source.get(end(&s.expr)..).unwrap_or_default();
                if rest.trim_start_matches(is_around).starts_with('+') {
                    self.refuse("closing +}}");
                }
            }
            Stmt::EmitRaw(_) => {}
            Stmt::ForLoop(s) => self.for_loop(s),
            Stmt::IfCond(s) => {
                if !self.is_first && matches!(&s.expr, Expr::Filter(f) if f.name == ABSENT) {
                    return;
                }
                self.expr(&s.expr);
                self.branch(1);
                self.body(&s.true_body);
                self.body(&s.false_body);
                self.branch(-1);
            }
            Stmt::WithBlock(s) => {
                let mut own = Vec::new();
                for (target, value) in &s.assignments {
                    let reads = self.reads.len();
                    self.assigned(target, value);
                    // In Jinja2 all of its values are read outside the `with`.
                    if self.reads.iter().skip(reads).any(|name| own.contains(name)) {
                        self.refuse("with that reads an earlier name");
                    }
                    own.extend(targets(target));
                }
                if let ([], [Stmt::Include(include)]) = (&s.assignments[..], &s.body[..]) {
                    return self.include(&include.name, self.text(range(include.span())));
                }
                self.scopes += 1;
                self.nested(s.span().start_offset as usize, |pass| {
                    for (target, _) in &s.assignments {
                        pass.target(target);
                    }
                    pass.body(&s.body);
                });
                self.scopes -= 1;
            }
            Stmt::Set(s) => {
                self.assigned(&s.target, &s.expr);
                self.target(&s.target);
            }
            Stmt::SetBlock(s) => {
                let reads = self.reads.len();
                self.optional(s.filter.as_ref());
                if self.reads.len() > reads {
                    // Jinja2 fails if the name is not also read somewhere else.
                    self.refuse("set with a filter that reads a variable");
                }
                let header = end(s.filter.as_ref().unwrap_or(&s.target));
                self.inner(&s.body, header, s.span(), "endset");
                self.target(&s.target);
            }
            Stmt::FilterBlock(s) => {
                let reads = self.reads.len();
                self.expr(&s.filter);
                if self.reads.len() > reads && declares(&s.body) {
                    // Jinja2 computes the arguments of the filter after its content, with the variables of the content.
                    self.refuse("filter block that reads a variable and sets it");
                }
                if !matches!(&s.filter, Expr::Filter(f) if f.name == TEXT) {
                    self.insert(end(&s.filter), format!("|{TEXT}"));
                }
                self.inner(&s.body, end(&s.filter), s.span(), "endfilter");
            }
            Stmt::AutoEscape(s) => match is_false(&s.enabled) {
                true => self.inner(&s.body, end(&s.enabled), s.span(), "endautoescape"),
                false => self.refuse("autoescape"),
            },
            Stmt::Block(s) => {
                // Its content only sees the outermost variables, and `extends` can replace its name.
                if self.scopes > 0 || self.in_macro.is_some() {
                    self.refuse("block inside another block");
                }
                self.scopes += 1;
                let outer = std::mem::take(&mut self.frames);
                self.frame(|pass| pass.body(&s.body));
                self.frames = outer;
                self.scopes -= 1;
            }
            Stmt::Import(s) => {
                self.import(&s.expr, self.text(range(s.span())));
                self.imported(&s.name);
                if let Expr::Var(name) = &s.name {
                    self.objects.insert(name.id);
                }
            }
            Stmt::FromImport(s) => {
                let tag = self.text(range(s.span()));
                self.import(&s.expr, tag);
                self.import_names(s, tag);
            }
            Stmt::Extends(_) => self.refuse("extends"),
            Stmt::Include(s) => {
                self.include(&s.name, self.text(range(s.span())));
                self.insert(s.span().start_offset as usize, "with %}{% ");
                self.insert(s.span().end_offset as usize, " %}{% endwith");
            }
            Stmt::Macro(s) => {
                self.store(s.name);
                let header = s.args.iter().chain(&s.defaults).map(end).max();
                let start = s.span().start_offset as usize;
                self.definition(s, start, header.unwrap_or(start));
            }
            Stmt::CallBlock(s) => {
                self.call(&s.call.expr, &s.call.args);
                let start = s.span().start_offset as usize;
                self.definition(&s.macro_decl, start, s.call_expr_span.end_offset as usize);
            }
            // An extension that Frappe does not install.
            Stmt::Do(_) => self.refuse("do"),
        }
    }

    fn branch(&mut self, by: isize) {
        if let Some(names) = self.frames.last_mut() {
            names.branches = names.branches.saturating_add_signed(by);
        }
    }

    fn for_loop(&mut self, s: &Spanned<ForLoop<'s>>) {
        if s.recursive {
            self.refuse("for recursive");
        }
        self.wrap(&s.iter, LOOPED);
        let names = targets(&s.target);
        let is_list = !matches!(s.target, Expr::Var(_));
        // Jinja2 rejects `for a, in b`.
        if names.is_empty() || names.contains(&"") || (is_list && names.len() == 1) {
            self.refuse("for target");
        }
        let at = s.span().start_offset as usize;
        if let Some(filter) = &s.filter_expr {
            // Jinja2 filters in between the loop bodies, minijinja filters everything first.
            let reads = self.reads.len();
            self.in_filter = true;
            self.nested(at, |pass| {
                pass.declare(&s.target);
                pass.expr(filter);
            });
            self.in_filter = false;
            self.filtered.extend(self.reads.iter().skip(reads));
        }
        let macros = self.macros;
        self.scopes += 1;
        self.nested(at, |pass| {
            pass.declare(&s.target);
            if let Some(names) = pass.frames.last_mut() {
                names.seen.insert("loop");
            }
            pass.body(&s.body);
        });
        let has_macros = self.macros > macros;
        self.nested(at, |pass| pass.body(&s.else_body));
        self.scopes -= 1;
        // In Jinja2 the `else` content has its own namespace.
        if declares(&s.else_body) {
            self.refuse("set inside the else of a for");
        }
        // The variables that a minijinja macro sees are not cleared on each iteration.
        if has_macros && !s.else_body.is_empty() {
            self.refuse("macro inside a for that has an else");
        }
        if has_macros {
            let header = end(s.filter_expr.as_ref().unwrap_or(&s.iter));
            self.scope(&s.body, header, s.span().end_offset as usize, "endfor");
        }
    }

    /// `from X import a as b` becomes `import X as karat_module` and `set b = karat_module|karat_export('a')`:
    /// minijinja takes a name that does not exist in `X` from the variables outside it.
    fn import_names(&mut self, s: &Spanned<FromImport<'s>>, tag: &'s str) {
        let start = s.span().start_offset as usize;
        let to = s.span().end_offset as usize;
        let from = end(&s.expr);
        let rest = self.text(from..to);
        let last = s
            .names
            .last()
            .map(|(name, alias)| end(alias.as_ref().unwrap_or(name)));
        let (Some(at), Some(last)) = (rest.find("import"), last) else {
            return self.refuse("from import without a name");
        };
        if self.text(last..to).contains(',') {
            return self.refuse("from import that ends with a comma");
        }
        let mut sets = "\n".repeat(tag.matches('\n').count());
        for (name, alias) in &s.names {
            let target = alias.as_ref().unwrap_or(name);
            self.imported(target);
            if let (Expr::Var(name), Expr::Var(target)) = (name, target) {
                let (name, target) = (name.id, target.id);
                sets += &format!(" %}}{{% set {target} = {MODULE}|{EXPORT}('{name}')");
            }
        }
        self.replace(start..start + "from".len(), "import");
        self.replace(from + at..to, format!("as {MODULE}{sets}"));
    }

    /// The content of `set ... endset` and `filter`: a `set` inside it is not visible afterwards.
    fn inner(&mut self, body: &[Stmt<'s>], header: usize, span: Span, tag: &str) {
        self.scopes += 1;
        self.nested(span.start_offset as usize, |pass| pass.body(body));
        self.scopes -= 1;
        if declares(body) {
            self.scope(body, header, span.end_offset as usize, tag);
        }
    }

    fn include(&mut self, name: &Expr<'s>, tag: &str) {
        // minijinja reads `without context` and then ignores it.
        if tag.split_whitespace().any(|word| word == "without") {
            self.refuse("include without context");
        }
        let filter = match (self.role, self.in_macro) {
            (Role::AloneModule, _) => NAME_ALONE,
            (Role::Included | Role::Module, Some(_)) => NAME_MACRO,
            _ => NAME,
        };
        self.named(name, filter);
        match self.in_macro {
            None => {}
            Some(false) => self.has_include = true,
            Some(true) => self.refuse("include inside a macro"),
        }
    }

    fn import(&mut self, name: &Expr<'s>, tag: &str) {
        if matches!(self.role, Role::Module | Role::AloneModule) {
            // The names that it takes also become visible to its caller; in Jinja2 they do not.
            self.refuse("import inside an imported template");
        }
        if matches!(name, Expr::Filter(f) if [IMPORT, IMPORT_CONTEXT].contains(&f.name)) {
            return self.expr(name);
        }
        let mut words = tag.split_whitespace().rev();
        let has_context = (words.next(), words.next()) == (Some("context"), Some("with"));
        if has_context && self.in_macro.is_some() {
            self.refuse("import with context inside a macro");
        }
        match has_context {
            true => self.named(name, IMPORT_CONTEXT),
            false => self.wrap(name, IMPORT),
        }
    }

    fn definition(&mut self, s: &Macro<'s>, start: usize, header: usize) {
        self.macros += 1;
        let params: Vec<&str> = s.args.iter().flat_map(targets).collect();
        let unique: BTreeSet<&str> = params.iter().copied().collect();
        if unique.len() != s.args.len() || ["", "caller"].iter().any(|n| unique.contains(n)) {
            self.refuse("parameter macro");
        }
        if ["none", "true", "false", "None", "True", "False"].contains(&s.name) {
            self.refuse("macro name");
        }
        let outer = self.in_macro;
        self.in_macro = Some(self.scopes > 0 || outer.is_some());
        let in_call = std::mem::replace(&mut self.in_call, s.name == "caller");
        let has_include = std::mem::take(&mut self.has_include);
        let mut is_marked = false;
        let names = self.nested(start, |pass| {
            let reads = pass.reads.len();
            s.defaults.iter().for_each(|value| pass.expr(value));
            // In Jinja2 a parameter that has not been set yet is an error or empty, in minijinja it is the value
            // outside the macro.
            if pass
                .reads
                .iter()
                .skip(reads)
                .any(|name| params.contains(name))
            {
                pass.refuse("default value that reads another parameter");
            }
            s.args.iter().for_each(|e| pass.declare(e));
            let mut body = &s.body[..];
            if let [Stmt::IfCond(marker), rest @ ..] = body
                && is_false(&marker.expr)
                && marker.false_body.is_empty()
                && !pass.is_first
            {
                is_marked = true;
                body = rest;
            }
            pass.body(body);
        });
        (self.in_macro, self.in_call) = (outer, in_call);
        let has_include = std::mem::replace(&mut self.has_include, has_include);
        // minijinja only carries the outer variables that it recognizes as read by the macro, and `set x = x` is not
        // included.
        let names: BTreeSet<&str> = names.free.iter().map(|(name, _)| *name).collect();
        if !is_marked && (!names.is_empty() || (has_include && self.is_first)) {
            self.carried.push((self.close(header), names, has_include));
        }
    }

    fn optional(&mut self, e: Option<&Expr<'s>>) {
        if let Some(e) = e {
            self.expr(e);
        }
    }

    fn call(&mut self, callee: &Expr<'s>, args: &[CallArg<'s>]) {
        let is_macro = match callee {
            Expr::Var(v) => {
                // `namespace` outside `set` and `with`, and what only has a meaning together with `extends`.
                if ["namespace", "super"].contains(&v.id) {
                    self.refuse(format!("{}(...) here", v.id));
                }
                self.read(v.id);
                !GLOBALS.contains(&v.id)
            }
            // A method: looked up in the value, not as an attribute.
            Expr::GetAttr(s) => {
                if s.name.starts_with('_') || (is_var(&s.expr, "loop") && s.name == "changed") {
                    self.refuse(format!("method {}", s.name));
                }
                self.owner(&s.expr);
                matches!(&s.expr, Expr::Var(v) if self.objects.contains(v.id) && v.id != "loop")
            }
            _ => {
                self.refuse("calling the result of an expression");
                false
            }
        };
        if is_macro && self.in_filter {
            self.refuse("macro inside a for filter");
        }
        if !is_macro {
            return self.args(args);
        }
        // A missing argument still replaces the default value of the macro.
        for e in self.arguments(args) {
            match e {
                Expr::Const(_) => self.expr(e),
                Expr::Var(v) => {
                    self.read(v.id);
                    self.enclose(e, ARGUMENT);
                }
                _ => self.wrap(e, ARGUMENT),
            }
        }
    }

    fn args(&mut self, args: &[CallArg<'s>]) {
        for e in self.arguments(args) {
            self.expr(e);
        }
    }

    fn arguments<'e>(&mut self, args: &'e [CallArg<'s>]) -> Vec<&'e Expr<'s>> {
        let (mut names, mut found) = (BTreeSet::new(), Vec::new());
        for arg in args {
            match arg {
                CallArg::Pos(e) => found.push(e),
                CallArg::Kwarg(name, e) => {
                    if !names.insert(name) {
                        self.refuse("argument written twice");
                    }
                    found.push(e);
                }
                CallArg::PosSplat(_) | CallArg::KwargSplat(_) => self.refuse("argument *"),
            }
        }
        found
    }

    /// A value of which only an attribute is read.
    fn owner(&mut self, e: &Expr<'s>) {
        match e {
            Expr::Var(v) => self.read(v.id),
            _ => self.expr(e),
        }
    }

    fn expr(&mut self, e: &Expr<'s>) {
        match e {
            Expr::Var(s) => {
                self.read(s.id);
                self.bare.push(s.id);
            }
            Expr::Const(_) => {
                let text = self.text(range(e.span()));
                if text.starts_with(|c: char| c.is_ascii_digit()) && !is_number(text) {
                    self.refuse("number spelling");
                } else if has_other_escape(text) {
                    self.refuse("\\ sequence inside text");
                }
            }
            Expr::Slice(s) => self.slice(s, end(e).saturating_sub(1)),
            Expr::UnaryOp(s) => self.expr(&s.expr),
            Expr::BinOp(s) => self.binary(s),
            Expr::Compare(s) => self.chain(s),
            Expr::IfExpr(s) => {
                self.expr(&s.test_expr);
                self.expr(&s.true_expr);
                match &s.false_expr {
                    Some(e) => self.expr(e),
                    None => {
                        self.insert(self.start(e), "(");
                        self.insert(end(e), format!(" else none|{NOTHING})"));
                    }
                }
            }
            Expr::Filter(s) => {
                if self.is_first && !jinja::is_filter(s.name) {
                    self.refuse(format!("filter {}", s.name));
                }
                match &s.expr {
                    Some(e) if [ARGUMENT, ATTRIBUTE, EXPORT].contains(&s.name) => self.owner(e),
                    e => self.optional(e.as_ref()),
                }
                self.args(&s.args);
            }
            Expr::Test(s) => self.test(s, end(e)),
            Expr::GetAttr(s) => {
                self.owner(&s.expr);
                let (found, at) = self.operator(end(&s.expr), end(e) - s.name.len());
                if found != "." || !self.text(0..end(e)).ends_with(s.name) {
                    return self.refuse("expression form");
                }
                self.insert(self.start(&s.expr), "((");
                self.replace(at.start..end(e), format!(")|{ATTRIBUTE}('{}'))", s.name));
            }
            Expr::GetItem(s) => {
                self.expr(&s.expr);
                self.expr(&s.subscript_expr);
                let (found, at) = self.operator(end(&s.expr), self.start(&s.subscript_expr));
                let close = end(e).saturating_sub(1)..end(e);
                if found != "[" || self.text(close.clone()) != "]" {
                    return self.refuse("expression form");
                }
                self.insert(self.start(&s.expr), "((");
                self.replace(at, format!(")|{ITEM}("));
                self.replace(close, "))");
            }
            Expr::Call(s) => self.call(&s.expr, &s.args),
            Expr::List(s) => s.items.iter().for_each(|e| self.expr(e)),
            Expr::Tuple(s) => s.items.iter().for_each(|e| self.expr(e)),
            Expr::Map(s) => {
                for key in &s.keys {
                    match key {
                        Expr::Const(_) => self.expr(key),
                        _ => self.wrap(key, KEY),
                    }
                }
                s.values.iter().for_each(|e| self.expr(e));
            }
        }
    }

    fn test(&mut self, s: &Test<'s>, to: usize) {
        self.expr(&s.expr);
        if !jinja::is_test(s.name) {
            self.refuse(format!("test {}", s.name));
        }
        let rest = self.text(end(&s.expr)..to).trim_start();
        let inner = match &s.expr {
            Expr::UnaryOp(not) => &not.expr,
            e => e,
        };
        if matches!(inner, Expr::Test(inner) if inner.args.is_empty()) && !rest.starts_with(')') {
            self.refuse("chained is");
        }
        let [CallArg::Pos(arg)] = &s.args[..] else {
            return self.args(&s.args);
        };
        self.expr(arg);
        let at = self.start(arg);
        if self.text(0..at).trim_end().ends_with('(') {
            return;
        }
        // In Jinja2 `x is number - 1` is a subtraction.
        if self.text(at..to).starts_with('-') {
            self.refuse("test followed by a minus");
        }
        // `x is in [1][0:]`: a bracket inserted before the argument would be read as a call bracket.
        self.insert(at, "(");
        self.insert(end(arg), ")");
    }
}

/// The names in the targets of `set`, `for`, and parameters; anything but names is written empty.
fn targets<'s>(e: &Expr<'s>) -> Vec<&'s str> {
    match e {
        Expr::Var(v) => vec![v.id],
        Expr::List(l) => l.items.iter().flat_map(targets).collect(),
        Expr::Tuple(l) => l.items.iter().flat_map(targets).collect(),
        _ => vec![""],
    }
}

fn is_var(e: &Expr<'_>, name: &str) -> bool {
    matches!(e, Expr::Var(v) if v.id == name)
}

/// The content of the tag that rejects the template if its context contains `name`.
fn absent(name: &str) -> String {
    format!("if ''|{ABSENT}('{name}') %}}{{% endif")
}

fn is_around(c: char) -> bool {
    c.is_whitespace() || c == '(' || c == ')'
}

/// Some name is set directly in `body`, not inside a block that has its own namespace.
fn declares(body: &[Stmt<'_>]) -> bool {
    body.iter().any(|stmt| match stmt {
        Stmt::Set(s) => !matches!(s.target, Expr::GetAttr(_)),
        Stmt::SetBlock(_) | Stmt::Macro(_) | Stmt::Import(_) | Stmt::FromImport(_) => true,
        Stmt::IfCond(s) => declares(&s.true_body) || declares(&s.false_body),
        _ => false,
    })
}

fn range(span: Span) -> Range<usize> {
    span.start_offset as usize..span.end_offset as usize
}

fn end(e: &Expr<'_>) -> usize {
    e.span().end_offset as usize
}

fn is_false(e: &Expr<'_>) -> bool {
    matches!(e, Expr::Const(c) if c.value.kind() == minijinja::value::ValueKind::Bool && !c.value.is_true())
}

/// The filter for one comparison operator.
fn comparison(symbol: &str) -> Option<&'static str> {
    Some(match symbol {
        "==" => "karat_eq",
        "!=" => "karat_ne",
        "<" => "karat_lt",
        "<=" => "karat_le",
        ">" => "karat_gt",
        ">=" => "karat_ge",
        "in" => "karat_in",
        // `a not in b` is `not` on `a in b`, but it is written between the two.
        _ if symbol.strip_prefix("not").map(str::trim_start) == Some("in") => "karat_not_in",
        _ => return None,
    })
}

/// The arithmetic operators and their filters.
const ARITHMETIC: [(&str, &str); 7] = [
    ("+", "karat_add"),
    ("-", "karat_sub"),
    ("*", "karat_mul"),
    ("/", "karat_div"),
    ("//", "karat_floordiv"),
    ("%", "karat_rem"),
    ("**", "karat_pow"),
];

/// The Jinja2 spelling of numbers (`lexer.py:integer_re` and `float_re`); minijinja also accepts `0123`, `1.`, and
/// `1__0`.
fn is_number(text: &str) -> bool {
    let group = |s: &str, radix| {
        s.split('_')
            .all(|s| !s.is_empty() && s.chars().all(|c| c.is_digit(radix)))
    };
    let text = text.to_ascii_lowercase();
    for (prefix, radix) in [("0b", 2), ("0o", 8), ("0x", 16)] {
        if let Some(rest) = text.strip_prefix(prefix) {
            return group(rest.strip_prefix('_').unwrap_or(rest), radix);
        }
    }
    let (number, exponent) = match text.split_once('e') {
        Some((number, exponent)) => (number, Some(exponent)),
        None => (text.as_str(), None),
    };
    let is_exponent = exponent.is_none_or(|e| group(e.strip_prefix(['+', '-']).unwrap_or(e), 10));
    is_exponent
        && match number.split_once('.') {
            Some((whole, part)) => group(whole, 10) && group(part, 10),
            None => {
                let is_zero = number.chars().all(|c| c == '0' || c == '_');
                group(number, 10) && (exponent.is_some() || is_zero || !number.starts_with('0'))
            }
        }
}

/// Text with a `\` that minijinja reads differently: `\/`, `\a`, `\N{...}`, `\x+5`, newlines, and surrogate pairs
/// `\ud83d`.
fn has_other_escape(text: &str) -> bool {
    let is_hex = |rest: &str, len| {
        rest.chars()
            .take(len)
            .filter(char::is_ascii_hexdigit)
            .count()
            == len
    };
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            continue;
        }
        let is_known = match chars.next() {
            Some('\\' | '\'' | '"' | 'b' | 'f' | 'n' | 'r' | 't' | '0'..='7') => true,
            Some('x') => is_hex(chars.as_str(), 2),
            Some('u') => is_hex(chars.as_str(), 4) && !chars.as_str().starts_with(['d', 'D']),
            _ => false,
        };
        if !is_known {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(source: &str) -> Result<String, Error> {
        rewrite(source, Role::Page)
    }

    #[test]
    fn outcome() {
        for (source, expected) in [
            ("{{ a == b }}", "{{ ((a )|karat_eq( b)) }}"),
            (
                "{{ (a + (b)) ~ c }}",
                "{{ (((((a )|karat_add( (b)))) )|karat_concat( c)) }}",
            ),
            (
                "{{ (a ~ b) ~ (c) ~ d }}",
                "{{ (((((a )|karat_concat( b))) )|karat_concat( (c) , d)) }}",
            ),
            ("{{ a not in b }}", "{{ ((a )|karat_not_in( b)) }}"),
            ("{{ not a in b }}", "{{ not ((a )|karat_in( b)) }}"),
            (
                "{{ a < (b) not  in c }}",
                "{{ ((a )|karat_chain('karat_lt', (b) ,'karat_not_in', c)) }}",
            ),
            (
                "{{ -a ** 2 - -b // 3 }}",
                "{{ ((((-a )|karat_pow( 2)) )|karat_sub( ((-b )|karat_floordiv( 3)))) }}",
            ),
            ("{{ a[1:] }}", "{{ ((a)|karat_slice(1,none)) }}"),
            ("{{ a[:(b)] }}", "{{ ((a)|karat_slice(none,(b))) }}"),
            ("{{ a[::-1] }}", "{{ ((a)|karat_slice(none,none,-1)) }}"),
            ("{{ a.b }}", "{{ ((a)|karat_attr('b')) }}"),
            ("{{ a.b.c('x') }}", "{{ ((a)|karat_attr('b')).c('x') }}"),
            (
                "{{ (a)[b[0]] }}",
                "{{ (((a))|karat_item(((b)|karat_item(0)))) }}",
            ),
            (
                "{{ a is in [1][:1] }}",
                "{{ a is in ((([1])|karat_slice(none,1))) }}",
            ),
            (
                "{{ 'a' if b if (c) }}",
                "{{ (('a' if b else none|karat_nothing) if (c) else none|karat_nothing) }}",
            ),
            (
                "{{ m(a, 'x', c=b.d) }}",
                "{{ m(((a)|karat_arg), 'x', c=((((b)|karat_attr('d')))|karat_arg)) }}",
            ),
            (
                "{%- include 'a' -%}",
                "{%- with %}{% include (('a')|karat_name(false)) %}{% endwith -%}",
            ),
            (
                "{% import 'a' as b %}{%- from 'a' import c as d,\ne with  context -%}",
                "{% import (('a')|karat_import) as b %}{%- import (('a')|karat_import_context(true)) as karat_module\n %}\
                 {% set d = karat_module|karat_export('c') %}{% set e = karat_module|karat_export('e') -%}",
            ),
            (
                "{% for r in a -%}{% macro m() %}{% endmacro %}{%- endfor %}",
                "{% for r in ((a)|karat_looped)  %}{% with -%}{% macro m() %}{% endmacro %}{%- endwith %}{% endfor %}",
            ),
            (
                "{% filter upper %}{% endfilter %}",
                "{% filter upper|karat_text %}{% endfilter %}",
            ),
            (
                "{% set b = 1 %}{% macro m() %}{% include 'a' %}{% endmacro %}",
                "{% set b = 1 %}{% macro m()  %}{% if false %}{{ b }}{{ m }}{% endif %}{% with %}\
                 {% include (('a')|karat_name(true)) %}{% endwith %}{% endmacro %}",
            ),
            (
                "{% macro m(a='%}') -%}{% set b = b %}{{ a }}{% endmacro %}",
                "{% macro m(a='%}')  %}{% if false %}{{ b }}{% endif -%}{% set b = b %}{{ a }}{% endmacro %}",
            ),
            (
                "{% set a %}{% set b = 1 %}{%- endset %}",
                "{% set a  %}{% with %}{% set b = 1 %}{%- endwith %}{% endset %}",
            ),
            (
                "{% autoescape false %}{% set b = 1 %}{% endautoescape %}",
                "{% autoescape false  %}{% with %}{% set b = 1 %}{% endwith %}{% endautoescape %}",
            ),
            (
                "{{ 'a == b' }} a == b {# a == b #}",
                "{{ 'a == b' }} a == b {# a == b #}",
            ),
            // minijinja reports the syntax error.
            ("{{ a == }}", "{{ a == }}"),
        ] {
            assert_eq!(page(source).unwrap(), expected);
        }
    }

    /// A name that is read inside before it is set outside is checked for being absent from the context, right before
    /// the block that reads it.
    #[test]
    fn names_assigned_after_being_read() {
        let check = "if ''|karat_absent('x') %}{% endif %}{% ";
        for (at, source) in [
            (
                Some(3),
                "{% for r in a %}{{ x }}{% endfor %}{% set x = 1 %}",
            ),
            (
                Some(3),
                "{% macro m() %}{{ x() }}{% endmacro %}{% macro x() %}{% endmacro %}",
            ),
            (
                Some(3),
                "{% with %}{% if a %}{{ x }}{% endif %}{% endwith %}{% set x = 1 %}",
            ),
            (Some(3), "{% set x %}{{ x }}{% endset %}"),
            (
                Some(20),
                "{% if a %}{{ b }}{% for r in a %}{{ x }}{% endfor %}{% endif %}{% set x = 1 %}",
            ),
            (
                None,
                "{{ x }}{% for r in a %}{{ x }}{% endfor %}{% set x = 1 %}",
            ),
            (
                None,
                "{% set x = 1 %}{% for r in a %}{{ x }}{% endfor %}{% set x = 2 %}",
            ),
            (
                None,
                "{% for r in a %}{{ x }}{% endfor %}{% if a %}{% set x = 1 %}{% endif %}",
            ),
            (
                None,
                "{% for r in a %}{% set x = 1 %}{{ x }}{% endfor %}{% set x = 2 %}",
            ),
            (
                None,
                "{% for x in a %}{{ x }}{% endfor %}{% for x in a %}{{ x }}{% endfor %}",
            ),
            (None, "{{ x }}{% set x = 1 %}"),
        ] {
            let done = page(source).unwrap();
            assert_eq!(
                done.matches(check).count(),
                usize::from(at.is_some()),
                "{done}"
            );
            if let Some(at) = at {
                let inner = done.replace(check, "");
                assert_eq!(done.get(..at), inner.get(..at), "{done}");
                assert!(done.get(at..).unwrap().starts_with(check), "{done}");
            }
        }
    }

    /// Forms whose meaning differs in minijinja.
    #[test]
    fn rejected() {
        for (source, feature) in [
            ("{% for x in a recursive %}{% endfor %}", "for recursive"),
            (
                "{% with a = 1, b = a %}{% endwith %}",
                "with that reads an earlier name",
            ),
            (
                "{% macro m(a, b=a) %}{% endmacro %}",
                "default value that reads another parameter",
            ),
            (
                "{% for x in a %}{% block b %}{% endblock %}{% endfor %}",
                "block inside another block",
            ),
            (
                "{% set a %}{% block b %}{% endblock %}{% endset %}",
                "block inside another block",
            ),
            (
                "{% for x in a %}{% else %}{% set b = 1 %}{% endfor %}",
                "set inside the else of a for",
            ),
            (
                "{% set n = namespace(a=1) %}{% for x in b if x != n.a %}{% set n.a = x %}{% endfor %}",
                "for filter that reads n",
            ),
            (
                "{% macro m(n) %}{% for x in b if x != n.a %}{% set n.a = x %}{% endfor %}{% endmacro %}",
                "for filter that reads n",
            ),
            (
                "{% for x in a if m(x) %}{% endfor %}",
                "macro inside a for filter",
            ),
            (
                "{% set n = namespace() %}{% if n %}{% endif %}",
                "n as a value",
            ),
            ("{% import 'a' as b %}{{ b }}", "b as a value"),
            (
                "{% for x in a %}{% set b = loop %}{% endfor %}",
                "loop as a value",
            ),
            ("{% if loop.first %}{% endif %}", "loop outside for"),
            (
                "{% for x in a %}{% endfor %}{{ loop.index }}",
                "loop outside for",
            ),
            (
                "{% for x in a %}{{ loop.changed(x) }}{% endfor %}",
                "method changed",
            ),
            ("{{ namespace() }}", "namespace(...) here"),
            (
                "{% call m() %}{{ caller() }}{% endcall %}",
                "caller inside call",
            ),
            ("{% macro m(a, a) %}{% endmacro %}", "parameter macro"),
            ("{{ m(a=1, a=2) }}", "argument written twice"),
            ("{% autoescape true %}{% endautoescape %}", "autoescape"),
            ("{% autoescape a %}{% endautoescape %}", "autoescape"),
            (
                "{% include 'a' without context %}",
                "include without context",
            ),
            ("{% import 'a' as 'b' %}", "import name"),
            (
                "{% from 'a' import b, %}",
                "from import that ends with a comma",
            ),
            (
                "{% macro m() %}{% import 'a' as b with context %}{% endmacro %}",
                "import with context inside a macro",
            ),
            (
                "{% set a | replace('b', c) %}{% endset %}",
                "set with a filter that reads a variable",
            ),
            ("{% for a, in b %}{% endfor %}", "for target"),
            ("{% block a %}{% endblock %}{{ self.a() }}", "self"),
            ("{% extends 'a' %}", "extends"),
            ("{{ m(*a) }}", "argument *"),
            ("{{ a['b'](1) }}", "calling the result of an expression"),
            ("{{ a is number - 1 }}", "test followed by a minus"),
            ("{{ a is defined is true }}", "chained is"),
            ("{{ a is not defined is true }}", "chained is"),
            ("{{ a +}}", "closing +}}"),
            ("{% raw +%}{% endraw %}", "tag raw"),
            ("{% raw %}a{%\u{a0}endraw %}b{% endraw %}", "tag raw"),
            ("{{ a -}}\u{1f}", "control character"),
            ("{% if a %}{{ b|tidak_ada }}{% endif %}", "filter tidak_ada"),
            ("{{ a|karat_eq(1) }}", "filter karat_eq"),
            (
                "{% if ''|karat_absent('a') %}{% else %}{{ a % b }}{% endif %}",
                "filter karat_absent",
            ),
            (
                "{% macro m() %}{% if false|karat_absent('a') %}{% endif %}{% endmacro %}",
                "filter karat_absent",
            ),
            ("{% include 'a'|karat_name(false) %}", "filter karat_name"),
            ("{% import 'a'|karat_import as b %}", "filter karat_import"),
            (
                "{% filter upper|karat_text %}{% endfilter %}",
                "filter karat_text",
            ),
            ("{{ karat_module.a }}", "name karat_module"),
            ("{{ a is tidak_ada }}", "test tidak_ada"),
            (r"{{ '\/' }}", "\\ sequence inside text"),
            (r"{{ 'a\\\a' }}", "\\ sequence inside text"),
            (r"{{ '\x+5' }}", "\\ sequence inside text"),
        ] {
            let error = page(source).unwrap_err().to_string();
            assert!(
                error.ends_with(&format!("Jinja Print Format: {feature}")),
                "{source}: {error}"
            );
        }
        let known = r"{{ '\\ \n \' \x41 \101 \u00e4' }}{{ (a is defined) is true }}{{ a is divisibleby 5 is true }}";
        assert!(page(known).is_ok());
    }

    #[test]
    fn number_spelling() {
        for text in [
            "0",
            "00",
            "0_0",
            "10",
            "1_000",
            "0x_fF",
            "0b1",
            "1.5",
            "0.50",
            "01.5",
            "1e5",
            "1E-2",
            "1_0.5e+1_0",
        ] {
            assert!(is_number(text), "{text}");
        }
        for text in [
            "0123", "1.", "1__0", "1_", "1_.5", "1.e5", "0x", "1e", "1e+",
        ] {
            assert!(!is_number(text), "{text}");
        }
    }

    /// `import` without context: the names that are read must be set by the template itself.
    #[test]
    fn import_without_context() {
        let check = "{% if ''|karat_absent('x') %}";
        // The position of the check: at the start of the macro that reads the outer name, or at the start of the
        // template.
        for (before, source) in [
            (
                None,
                "{% set y = 1 %}{% macro m(x) %}{% for r in x %}{{ loop.index }}{{ y }}{{ _(r) }}{{ n() }}\
                 {% endfor %}{% endmacro %}{% macro n() %}{% endmacro %}",
            ),
            (
                Some("{% macro m()  %}{% if false %}{{ x }}{% endif  %}"),
                "{% macro n(x) %}{{ x }}{% endmacro %}{% macro m() %}{{ x }}{% endmacro %}",
            ),
            (
                Some("{% macro m()  %}{% if false %}{{ x }}{% endif  %}"),
                "{% if true %}{% set x = 1 %}{% endif %}{% macro m() %}{{ x }}{% endmacro %}",
            ),
            (
                Some(""),
                "{% if x is defined %}{% endif %}{% macro m(x) %}{% endmacro %}",
            ),
        ] {
            let done = rewrite(source, Role::AloneModule).unwrap();
            let other = rewrite(source, Role::Module).unwrap();
            assert!(!other.contains(check), "{other}");
            let found = done.split_once(check).map(|(start, _)| start);
            match before {
                None => assert_eq!(found, None, "{done}"),
                Some("") => assert_eq!(found, Some(""), "{done}"),
                Some(before) => {
                    assert!(found.is_some_and(|start| start.ends_with(before)), "{done}");
                }
            }
        }
        let nested = "{% from 'a' import b %}";
        assert!(page(nested).is_ok());
        assert!(rewrite(nested, Role::Module).is_err());
    }
}
