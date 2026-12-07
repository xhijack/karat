//! Resolusi path method yang tidak terdaftar di registry, untuk meniru jawaban oracle (FR-API-4).
//!
//! Upstream `handler.py:execute_cmd` memanggil `frappe.get_attr(cmd)` (import modul Python) dan membungkus
//! exception apa pun menjadi `Failed to get method for command {cmd} with {str(e)}` (417). Karat tidak punya
//! modul Python, jadi struktur modul dibaca dari source app di `KARAT_APPS` (D-3) dengan pemindaian teks
//! tingkat atas: `def`, dekorator `whitelist(`, `class`, assignment, dan import.
//!
//! STUB S-HTTP-02: pemindaian ini heuristik. Nama hasil import, kelas, variabel, submodul, dan modul dengan
//! `import *` dijawab D-4 (501), bukan meniru Python.

use crate::registry::MethodSet;
use karat_core::AppFiles;

/// Argumen `@frappe.whitelist(...)` yang dibaca dari teks dekorator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Whitelist {
    pub allow_guest: bool,
    pub xss_safe: bool,
    pub methods: MethodSet,
}

impl Whitelist {
    /// Parse teks dekorator: `allow_guest=True`, `xss_safe=True`, `methods=["POST"]` atau `methods="POST"`.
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

/// Hasil `importlib.import_module(module)` lalu `getattr(module, attr)`.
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
    /// `def attr(...)` tingkat atas di modul itu sendiri; `Some` bila didekorasi `whitelist(...)`.
    Function { whitelist: Option<Whitelist> },
    /// Ada, tetapi bukan fungsi yang didefinisikan di modul itu (import, kelas, variabel, submodul), atau
    /// tidak bisa dipastikan (`import *`).
    Other,
}

impl Lookup {
    /// `str(e)` untuk pesan `Failed to get method for command ... with {str(e)}`.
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
    /// Paket (direktori). `source` = `__init__.py` bila ada.
    Package { rel: String, source: Option<String> },
    /// Modul file `.py`.
    Module { source: String },
}

/// `getattr(importlib.import_module(module), attr)` di atas source app.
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
            found = Found::Module { source: src };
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
            if apps.is_dir(top, &sub) || apps.exists(top, &format!("{sub}.py")) {
                return Lookup::Other;
            }
            source.as_deref().unwrap_or("")
        }
        Found::Module { source } => source.as_str(),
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

/// `line` dimulai dengan identifier `name` (utuh).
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

/// Definisi terakhir `attr` di tingkat atas modul (Python: definisi belakangan menimpa).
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

/// Gabungkan statement import yang berlanjut lewat `(`...`)` atau `\`.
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

/// Statement import mengikat nama `attr` di modul.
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
            // `import a.b` mengikat `a`.
            None => item.split('.').next().unwrap_or(item),
        };
        bound == attr
    })
}

/// Teks dekorator `whitelist(...)` di blok dekorator tepat di atas `def` (baris diawali `@`, lanjutan
/// berindentasi, atau penutup `)`).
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
        // `@frappe.whitelist` tanpa kurung tidak dipakai upstream; anggap default.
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

    #[test]
    fn modul_dan_atribut() {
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
