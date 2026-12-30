//! Resolution of method paths that are not in the registry, to match the oracle's answers (FR-API-4).
//!
//! Upstream `handler.py:execute_cmd` calls `frappe.get_attr(cmd)` (imports a Python module) and wraps
//! any exception as `Failed to get method for command {cmd} with {str(e)}` (417). Karat has no
//! Python modules, so the module structure is read from the app source in `KARAT_APPS` (D-3) by scanning the top level
//! text: `def`, `whitelist(` decorators, `class`, assignments, and imports.
//!
//! STUB S-HTTP-02: this scan is a heuristic. Imported names, classes, variables, submodules, and modules with
//! `import *` are answered with D-4 (501), they do not mimic Python.

use crate::registry::MethodSet;
use karat_core::AppFiles;

/// The `@frappe.whitelist(...)` arguments read from the decorator text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Whitelist {
    pub allow_guest: bool,
    pub xss_safe: bool,
    pub methods: MethodSet,
}

impl Whitelist {
    /// Parse decorator text: `allow_guest=True`, `xss_safe=True`, `methods=["POST"]` or `methods="POST"`.
    fn parse(decorator: &str) -> Whitelist {
        let compact: String = decorator.chars().filter(|c| !c.is_whitespace()).collect();
        let methods = compact
            .split_once("methods=")
            .map(|(_, rest)| {
                let end = if rest.starts_with(['[', '(']) {
                    rest.find([']', ')']).map_or(rest.len(), |i| i + 1)
                } else {
                    rest.find([',', ')']).unwrap_or(rest.len())
                };
                let names: Vec<&str> = rest[..end]
                    .split(['"', '\''])
                    .enumerate()
                    .filter(|(i, _)| i % 2 == 1)
                    .map(|(_, s)| s)
                    .collect();
                MethodSet::from_names(&names)
            })
            .unwrap_or(MethodSet::DEFAULT);
        Whitelist {
            allow_guest: compact.contains("allow_guest=True"),
            xss_safe: compact.contains("xss_safe=True"),
            methods,
        }
    }
}

/// The result of `importlib.import_module(module)`, then `getattr(module, attr)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    /// `ModuleNotFoundError`: `No module named 'x'` (+ `; 'p' is not a package`).
    NoModule {
        name: String,
        not_package: Option<String>,
    },
    /// `ValueError: Empty module name`.
    EmptyModuleName,
    /// `AttributeError: module 'm' has no attribute 'a'`.
    NoAttribute { module: String, attr: String },
    /// A top level `def attr(...)` in the module itself; `Some` if it is decorated with `whitelist(...)`.
    Function { whitelist: Option<Whitelist> },
    /// Exists, but is not a function defined in that module (import, class, variable, submodule), or
    /// cannot be determined (`import *`).
    Other,
}

impl Lookup {
    /// The `str(e)` for the message `Failed to get method for command ... with {str(e)}`.
    pub fn error_text(&self) -> Option<String> {
        match self {
            Lookup::NoModule {
                name,
                not_package: None,
            } => Some(format!("No module named '{name}'")),
            Lookup::NoModule {
                name,
                not_package: Some(parent),
            } => Some(format!(
                "No module named '{name}'; '{parent}' is not a package"
            )),
            Lookup::EmptyModuleName => Some("Empty module name".to_owned()),
            Lookup::NoAttribute { module, attr } => {
                Some(format!("module '{module}' has no attribute '{attr}'"))
            }
            Lookup::Function { .. } | Lookup::Other => None,
        }
    }
}

enum Found {
    /// A package (directory). `source` = `__init__.py` if it exists.
    Package { rel: String, source: Option<String> },
    /// A `.py` file module. `None` = exists upstream, its content is not in the embedded package (K-M6-11).
    Module { source: Option<String> },
}

/// `getattr(importlib.import_module(module), attr)` on the app source.
pub fn lookup(apps: &AppFiles, module: &str, attr: &str) -> Lookup {
    if module.is_empty() {
        return Lookup::EmptyModuleName;
    }
    let parts: Vec<&str> = module.split('.').collect();
    let top = parts[0];
    if top.is_empty() || !apps.is_dir(top, "") {
        return Lookup::NoModule {
            name: top.to_owned(),
            not_package: None,
        };
    }
    let mut found = Found::Package {
        rel: String::new(),
        source: apps.read_to_string(top, "__init__.py").ok().flatten(),
    };
    for (i, part) in parts.iter().enumerate().skip(1) {
        let prefix = parts[..i].join(".");
        let name = parts[..=i].join(".");
        let Found::Package { rel, .. } = &found else {
            return Lookup::NoModule {
                name,
                not_package: Some(prefix),
            };
        };
        let dir_rel = join_rel(rel, part);
        if part.is_empty() {
            return Lookup::NoModule {
                name,
                not_package: None,
            };
        }
        if apps.is_dir(top, &dir_rel) {
            let init = join_rel(&dir_rel, "__init__.py");
            found = Found::Package {
                source: apps.read_to_string(top, &init).ok().flatten(),
                rel: dir_rel,
            };
        } else if let Ok(Some(src)) = apps.read_to_string(top, &format!("{dir_rel}.py")) {
            found = Found::Module { source: Some(src) };
        } else if apps.excluded(top, &format!("{dir_rel}.py")) {
            found = Found::Module { source: None };
        } else if is_rust_app(apps, top) && apps.exists(top, &format!("{dir_rel}.json")) {
            // A DocType module of a Rust app: `bench new-doctype` always writes `<name>.py` next to `<name>.json`. Its
            // functions are in the registry, so here the module is empty.
            found = Found::Module {
                source: Some(String::new()),
            };
        } else {
            return Lookup::NoModule {
                name,
                not_package: None,
            };
        }
    }
    let source = match &found {
        Found::Package { rel, source } => {
            let sub = join_rel(rel, attr);
            let file = format!("{sub}.py");
            if apps.is_dir(top, &sub) || apps.exists(top, &file) || apps.excluded(top, &file) {
                return Lookup::Other;
            }
            source.as_deref().unwrap_or("")
        }
        // STUB S-HTTP-02: an attribute of a module whose content is unknown cannot be determined.
        Found::Module { source: None } => return Lookup::Other,
        Found::Module { source: Some(src) } => src.as_str(),
    };
    match scan_attr(source, attr) {
        Some(found) => found,
        None if has_star_import(source) => Lookup::Other,
        None => Lookup::NoAttribute {
            module: module.to_owned(),
            attr: attr.to_owned(),
        },
    }
}

/// A Python app always has `<app>/__init__.py`; the tree of a Rust app only contains data files.
fn is_rust_app(apps: &AppFiles, app: &str) -> bool {
    !apps.exists(app, "__init__.py") && !apps.excluded(app, "__init__.py")
}

fn join_rel(base: &str, part: &str) -> String {
    if base.is_empty() {
        part.to_owned()
    } else {
        format!("{base}/{part}")
    }
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// `line` starts with the (whole) identifier `name`.
fn starts_with_ident<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(name)?;
    if rest.starts_with(is_ident_char) {
        None
    } else {
        Some(rest)
    }
}

fn has_star_import(source: &str) -> bool {
    source
        .lines()
        .any(|l| l.starts_with("from ") && l.trim_end().ends_with("import *"))
}

/// The last definition of `attr` at the top level of the module (Python: later definitions override).
fn scan_attr(source: &str, attr: &str) -> Option<Lookup> {
    let lines: Vec<&str> = source.lines().collect();
    let mut result = None;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if line.starts_with(char::is_whitespace) || line.is_empty() || line.starts_with('#') {
            i += 1;
            continue;
        }
        let def_rest = line
            .strip_prefix("async def ")
            .or_else(|| line.strip_prefix("def "));
        if let Some(rest) = def_rest {
            if starts_with_ident(rest, attr).is_some_and(|r| r.trim_start().starts_with('(')) {
                result = Some(Lookup::Function {
                    whitelist: decorated_whitelist(&lines, i).map(|d| Whitelist::parse(&d)),
                });
            }
        } else if let Some(rest) = line.strip_prefix("class ") {
            if starts_with_ident(rest, attr).is_some() {
                result = Some(Lookup::Other);
            }
        } else if line.starts_with("import ") || line.starts_with("from ") {
            let (stmt, consumed) = collect_statement(&lines, i);
            if import_binds(&stmt, attr) {
                result = Some(Lookup::Other);
            }
            i += consumed;
            continue;
        } else if let Some(rest) = starts_with_ident(line, attr) {
            let rest = rest.trim_start();
            if (rest.starts_with('=') && !rest.starts_with("=="))
                || rest.starts_with(':')
                || rest.starts_with(',')
            {
                result = Some(Lookup::Other);
            }
        }
        i += 1;
    }
    result
}

/// Join import statements that continue through `(`...`)` or `\`.
fn collect_statement(lines: &[&str], start: usize) -> (String, usize) {
    let mut stmt = String::new();
    let mut depth: i32 = 0;
    let mut i = start;
    while i < lines.len() {
        let line = lines[i].split('#').next().unwrap_or("");
        depth += line.matches('(').count() as i32 - line.matches(')').count() as i32;
        let continued = line.trim_end().ends_with('\\');
        stmt.push(' ');
        stmt.push_str(line.trim_end().trim_end_matches('\\'));
        i += 1;
        if depth <= 0 && !continued {
            break;
        }
    }
    (stmt, i - start)
}

/// An import statement binds the name `attr` in the module.
fn import_binds(stmt: &str, attr: &str) -> bool {
    let stmt = stmt.replace(['(', ')'], " ");
    let stmt = stmt.trim();
    let names = if let Some(rest) = stmt.strip_prefix("from ") {
        match rest.split_once(" import ") {
            Some((_, names)) => names,
            None => return false,
        }
    } else if let Some(rest) = stmt.strip_prefix("import ") {
        rest
    } else {
        return false;
    };
    names.split(',').any(|item| {
        let item = item.trim();
        let bound = match item.split_once(" as ") {
            Some((_, alias)) => alias.trim(),
            // `import a.b` binds `a`.
            None => item.split('.').next().unwrap_or(item),
        };
        bound == attr
    })
}

/// The text of the `whitelist(...)` decorator in the decorator block right above the `def` (lines that start with `@`,
/// indented continuation lines, or a closing `)`).
fn decorated_whitelist(lines: &[&str], def_line: usize) -> Option<String> {
    let mut start = def_line;
    while start > 0 {
        let l = lines[start - 1];
        if l.trim().is_empty()
            || !(l.starts_with('@') || l.starts_with(char::is_whitespace) || l.starts_with(')'))
        {
            break;
        }
        start -= 1;
    }
    let block = lines[start..def_line].join("\n");
    let pos = block.find("whitelist")?;
    let rest = &block[pos..];
    let Some(open) = rest
        .strip_prefix("whitelist")
        .filter(|r| r.starts_with('('))
    else {
        // `@frappe.whitelist` without brackets is not used upstream; assume the defaults.
        return Some(String::new());
    };
    let mut depth = 0;
    for (i, c) in open.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open[..=i].to_owned());
                }
            }
            _ => {}
        }
    }
    Some(open.to_owned())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::path::PathBuf;

    fn fixture() -> (PathBuf, AppFiles) {
        let root = std::env::temp_dir().join(format!("karat-pymod-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let pkg = root.join("frappe/frappe");
        std::fs::create_dir_all(pkg.join("desk/form")).unwrap();
        std::fs::write(
            pkg.join("__init__.py"),
            "import os\nfrom .utils.jinja import (\n    get_jenv,\n    render_template as rt,\n)\n\n@whitelist(allow_guest=True)\ndef ping():\n\treturn 'pong'\n",
        )
        .unwrap();
        std::fs::write(
            pkg.join("client.py"),
            "import frappe\nfrom frappe import _\n\n\n@frappe.whitelist(\n\tmethods=['GET'],\n)\ndef get_count(doctype):\n\tpass\n\n\ndef helper():\n\tpass\n\n\nclass Thing:\n\tpass\n\nCONST = 1\n",
        )
        .unwrap();
        std::fs::write(
            pkg.join("desk/form/save.py"),
            "@frappe.whitelist()\ndef savedocs(doc, action):\n\tpass\n",
        )
        .unwrap();
        std::fs::write(pkg.join("star.py"), "from frappe.utils.data import *\n").unwrap();
        (root.clone(), AppFiles::new(root))
    }

    /// A Rust app has no `__init__.py`; its DocType modules are known from `<name>.json` (G1A-2).
    #[test]
    fn rust_app_doctype_modules() {
        let root = std::env::temp_dir().join(format!("karat-pymod-rust-{}", std::process::id()));
        for (app, init) in [("app_rust", false), ("app_python", true)] {
            let doctype = root.join(app).join(app).join("inti/doctype/tiket");
            std::fs::create_dir_all(&doctype).unwrap();
            std::fs::write(doctype.join("tiket.json"), "{}").unwrap();
            if init {
                std::fs::write(root.join(app).join(app).join("__init__.py"), "").unwrap();
            }
        }
        let apps = AppFiles::new(root);
        let text = |module: &str| lookup(&apps, module, "hitung").error_text().unwrap();
        assert_eq!(
            text("app_rust.inti.doctype.tiket.tiket"),
            "module 'app_rust.inti.doctype.tiket.tiket' has no attribute 'hitung'"
        );
        assert_eq!(
            text("app_rust.inti.doctype.tiket.lain"),
            "No module named 'app_rust.inti.doctype.tiket.lain'"
        );
        assert_eq!(
            text("app_python.inti.doctype.tiket.tiket"),
            "No module named 'app_python.inti.doctype.tiket.tiket'"
        );
    }

    #[test]
    fn module_and_attribute() {
        let (_root, apps) = fixture();
        assert_eq!(
            lookup(&apps, "frappe.nope", "x").error_text().unwrap(),
            "No module named 'frappe.nope'"
        );
        assert_eq!(
            lookup(&apps, "frappe.nope.deep", "x").error_text().unwrap(),
            "No module named 'frappe.nope'"
        );
        assert_eq!(
            lookup(&apps, "frappe.client.sub", "x")
                .error_text()
                .unwrap(),
            "No module named 'frappe.client.sub'; 'frappe.client' is not a package"
        );
        assert_eq!(
            lookup(&apps, "frappe.client", "nope").error_text().unwrap(),
            "module 'frappe.client' has no attribute 'nope'"
        );
        let Lookup::Function { whitelist: Some(w) } = lookup(&apps, "frappe.client", "get_count")
        else {
            panic!("get_count")
        };
        assert!(w.methods.allows("GET") && w.methods.allows("QUERY") && !w.methods.allows("POST"));
        assert!(!w.allow_guest);
        assert_eq!(
            lookup(&apps, "frappe.client", "helper"),
            Lookup::Function { whitelist: None }
        );
        assert_eq!(lookup(&apps, "frappe.client", "Thing"), Lookup::Other);
        assert_eq!(lookup(&apps, "frappe.client", "CONST"), Lookup::Other);
        assert_eq!(lookup(&apps, "frappe.client", "_"), Lookup::Other);
        assert_eq!(
            lookup(&apps, "frappe.desk.form.save", "savedocs"),
            Lookup::Function {
                whitelist: Some(Whitelist {
                    allow_guest: false,
                    xss_safe: false,
                    methods: MethodSet::DEFAULT
                })
            }
        );
        let Lookup::Function { whitelist: Some(w) } = lookup(&apps, "frappe", "ping") else {
            panic!("ping")
        };
        assert!(w.allow_guest);
        assert_eq!(lookup(&apps, "frappe", "rt"), Lookup::Other);
        assert_eq!(lookup(&apps, "frappe", "os"), Lookup::Other);
        assert_eq!(lookup(&apps, "frappe", "client"), Lookup::Other);
        assert_eq!(lookup(&apps, "frappe.star", "now"), Lookup::Other);
        assert_eq!(
            lookup(&apps, "", "x").error_text().unwrap(),
            "Empty module name"
        );
        assert_eq!(
            lookup(&apps, "nothere.x", "y").error_text().unwrap(),
            "No module named 'nothere'"
        );
    }
}
