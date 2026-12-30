//! The eight composition conditions of a Rust app (sdk.md 7.2) and `required_apps` (J12), called by [`super::compose`].

use super::HttpParts;
use karat_core::patch::{PatchDef, PatchPhase};
use karat_doc::controller::{ControllerRegistry, Event, core_manifest};
use karat_sdk::app::{AppDef, AppError, AppSet, Callable};
use karat_sdk::hooks::KNOWN_APPS;
use karat_sdk::hooks::keys::{FREQUENCIES, HookKind, hook_kind, required_app_name};
use karat_sdk::report::{report_path, scrub};
use karat_upstream::Pack;
use serde_json::Value as Json;
use std::collections::{BTreeMap, BTreeSet};

/// Condition 1: a Rust crate name that is also a valid Python package name, and not an app whose manifest Karat ports.
/// Uniqueness is checked by `AppSet::insert`.
pub(super) fn name(name: &str) -> Result<(), AppError> {
    let mut chars = name.chars();
    let ok = chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if !ok {
        return Err(AppError::InvalidName(name.to_owned()));
    }
    if KNOWN_APPS.contains(&name) {
        return Err(AppError::DuplicateApp(name.to_owned()));
    }
    Ok(())
}

/// Meaningful lines (`frappe/__init__.py:get_file_items`): trimmed, without empty lines and comments.
fn items(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
}

fn read_text(files: &Pack, path: &str) -> Option<String> {
    files
        .read(path)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// `patches.txt` (`modules/patch_handler.py:get_patches_from_app`, `parse_as_configfile`): two sections, or an old file
/// without sections that is entirely `pre_model_sync`. The result is pre and then post, as upstream.
fn patch_lines(text: &str) -> Result<Vec<(PatchPhase, &str)>, String> {
    let mut phase = None;
    let (mut pre, mut post) = (Vec::new(), Vec::new());
    let mut sections = BTreeSet::new();
    for line in items(text).filter(|l| !l.starts_with(';')) {
        if let Some(section) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            // Upstream: `MissingSectionHeaderError`, after which the whole file is read in the old format, so
            // `[section]` becomes a patch name.
            if phase.is_none() && !pre.is_empty() {
                return Err("there is a line before the first section".to_owned());
            }
            phase = Some(match section {
                "pre_model_sync" => PatchPhase::PreModelSync,
                "post_model_sync" => PatchPhase::PostModelSync,
                other => return Err(format!("unknown section [{other}]")),
            });
            if !sections.insert(section) {
                return Err(format!("duplicate section [{section}]"));
            }
            continue;
        }
        match phase {
            Some(PatchPhase::PostModelSync) => post.push((PatchPhase::PostModelSync, line)),
            _ => pre.push((PatchPhase::PreModelSync, line)),
        }
    }
    if sections.len() == 1 {
        return Err("must contain [pre_model_sync] and [post_model_sync]".to_owned());
    }
    pre.extend(post);
    Ok(pre)
}

/// Condition 6: every `patches.txt` line has a [`PatchDef`] of the same name and phase, and vice versa. Returns the
/// patches in `patches.txt` order.
pub(super) fn patches(
    app: &str,
    files: &Pack,
    mut defs: Vec<PatchDef>,
    errors: &mut Vec<AppError>,
) -> Vec<PatchDef> {
    let mut fail = |reason: String| {
        errors.push(AppError::Patches {
            app: app.to_owned(),
            reason,
        });
    };
    let text = read_text(files, "patches.txt").unwrap_or_default();
    let lines = match patch_lines(&text) {
        Ok(lines) => lines,
        Err(reason) => {
            fail(reason);
            return defs;
        }
    };
    let mut out = Vec::with_capacity(lines.len());
    let mut seen = BTreeSet::new();
    for (phase, line) in lines {
        if !seen.insert(line) {
            fail(format!("{line:?} is written twice"));
            continue;
        }
        if line.starts_with("execute:") || line.starts_with("finally:") {
            fail(format!(
                "{line:?}: a Rust app cannot run a Python line, write a patch function"
            ));
            continue;
        }
        match defs.iter().position(|d| d.name == line) {
            Some(i) => {
                let def = defs.remove(i);
                if def.phase != phase {
                    fail(format!(
                        "{line:?} is in a different section than its PatchDef"
                    ));
                }
                out.push(def);
            }
            None => fail(format!("{line:?} has no patch function")),
        }
    }
    for def in &defs {
        fail(format!("patch {:?} is not in patches.txt", def.name));
    }
    out
}

/// The file `<module>/<type>/<name>/<name>.json` in the app tree.
struct Record {
    /// Module directory.
    dir: String,
    file: String,
    json: Json,
}

impl Record {
    fn text(&self, key: &str) -> &str {
        self.json
            .get(key)
            .and_then(Json::as_str)
            .unwrap_or_default()
    }
}

fn invalid_file(def: &AppDef, file: &str, reason: String) -> AppError {
    AppError::InvalidFile {
        app: def.name.to_owned(),
        file: file.to_owned(),
        reason,
    }
}

fn records(def: &AppDef, kind: &str, errors: &mut Vec<AppError>) -> Vec<Record> {
    let mut out = Vec::new();
    for entry in def.files.entries() {
        let parts: Vec<&str> = entry.path.split('/').collect();
        let [module, k, dir, file] = parts.as_slice() else {
            continue;
        };
        if *k != kind || file.strip_suffix(".json") != Some(*dir) {
            continue;
        }
        let parsed = def
            .files
            .read(entry.path)
            .ok_or_else(|| "unreadable".to_owned())
            .and_then(|b| serde_json::from_slice::<Json>(&b).map_err(|e| e.to_string()));
        match parsed {
            Ok(json) => out.push(Record {
                dir: (*module).to_owned(),
                file: entry.path.to_owned(),
                json,
            }),
            Err(reason) => errors.push(invalid_file(def, entry.path, reason)),
        }
    }
    out
}

/// The module of a DocType or Report must be in `modules.txt` and its file in that module's directory:
/// `frappe.local.module_app` is built from `modules.txt`, without which the app that owns the module is not found.
fn check_module(def: &AppDef, modules: &[&str], r: &Record) -> Option<AppError> {
    let module = r.text("module");
    let reason = if !modules.contains(&module) {
        format!("module {module:?} is not in modules.txt")
    } else if scrub(module) != r.dir {
        format!("module {module:?} must be in directory {}", scrub(module))
    } else {
        return None;
    };
    Some(invalid_file(def, &r.file, reason))
}

/// Conditions 2 and 8: every DocType in the tree is registered and vice versa, DocType names are unique across apps
/// (including the frappe core DocTypes). Condition 7: every Script Report has an `execute`.
pub(super) fn files(
    set: &AppSet,
    registered: &[(&'static str, BTreeSet<String>)],
    errors: &mut Vec<AppError>,
) {
    let mut owners: BTreeMap<String, &str> = BTreeMap::new();
    if let Ok(core) = core_manifest() {
        owners.extend(core.doctypes.keys().map(|dt| (dt.clone(), "frappe")));
    }
    for (name, doctypes) in registered {
        let Some(def) = set.get(name) else { continue };
        let modules_txt = read_text(def.files, "modules.txt").unwrap_or_default();
        let modules: Vec<&str> = items(&modules_txt).collect();
        let unknown = |doctype: &str| AppError::UnknownDocType {
            app: def.name.to_owned(),
            doctype: doctype.to_owned(),
        };

        let mut found = BTreeSet::new();
        for r in records(def, "doctype", errors) {
            let doctype = r.text("name");
            if r.text("doctype") != "DocType" || doctype.is_empty() {
                errors.push(invalid_file(
                    def,
                    &r.file,
                    "not a DocType document".to_owned(),
                ));
                continue;
            }
            errors.extend(check_module(def, &modules, &r));
            found.insert(doctype.to_owned());
            if !doctypes.contains(doctype) {
                errors.push(AppError::UnregisteredDocType {
                    app: def.name.to_owned(),
                    doctype: doctype.to_owned(),
                    file: r.file.clone(),
                });
            }
            if let Some(owner) = owners.insert(doctype.to_owned(), def.name) {
                errors.push(AppError::DuplicateDocType {
                    app: def.name.to_owned(),
                    doctype: doctype.to_owned(),
                    owner: owner.to_owned(),
                });
            }
        }
        errors.extend(doctypes.difference(&found).map(|dt| unknown(dt)));
        let dashboards = def.dashboards.iter().map(|(dt, _)| *dt);
        let templates = def.form_grid_templates.iter().map(|(dt, _)| *dt);
        errors.extend(
            dashboards
                .chain(templates)
                .filter(|dt| !found.contains(*dt))
                .map(unknown),
        );

        let mut reports = BTreeSet::new();
        for r in records(def, "report", errors) {
            if r.text("report_type") != "Script Report" {
                continue;
            }
            errors.extend(check_module(def, &modules, &r));
            let path = report_path(def.name, r.text("module"), r.text("name"));
            if def.reports.get(&path).is_none() {
                errors.push(AppError::MissingReport {
                    app: def.name.to_owned(),
                    report: r.text("name").to_owned(),
                    path: path.clone(),
                });
            }
            reports.insert(path);
        }
        for path in def.reports.paths() {
            if !reports.contains(path) {
                let reason =
                    "report function without a Script Report file in the app tree".to_owned();
                errors.push(invalid_file(def, path, reason));
            }
        }
    }
}

/// Paths in a hook value: a string or a list of strings (`frappe/__init__.py:append_hook` accepts both).
fn paths(value: &Json) -> Result<Vec<&str>, String> {
    match value {
        Json::String(s) => Ok(vec![s]),
        Json::Array(list) => list
            .iter()
            .map(|v| v.as_str().ok_or_else(|| format!("{v} is not a path")))
            .collect(),
        other => Err(format!("{other} is not a path or a list of paths")),
    }
}

/// Checks the value of one hook key of one app.
struct HookCheck<'a> {
    set: &'a AppSet,
    controllers: &'a ControllerRegistry,
    http: &'a HttpParts,
    app: &'a str,
    key: &'a str,
    errors: &'a mut Vec<AppError>,
}

impl HookCheck<'_> {
    fn invalid(&mut self, reason: String) {
        self.errors.push(AppError::InvalidHook {
            app: self.app.to_owned(),
            key: self.key.to_owned(),
            reason,
        });
    }

    /// Every path in `value` must pass `known`.
    fn each(&mut self, value: &Json, expected: &'static str, known: impl Fn(&Self, &str) -> bool) {
        let list = match paths(value) {
            Ok(list) => list,
            Err(reason) => return self.invalid(reason),
        };
        for path in list {
            if !known(self, path) {
                self.errors.push(AppError::MissingCallable {
                    app: self.app.to_owned(),
                    key: self.key.to_owned(),
                    path: path.to_owned(),
                    expected,
                });
            }
        }
    }

    fn callable(&mut self, value: &Json, expected: &'static str) {
        self.each(value, expected, |c, path| {
            c.set.callable(path).map(Callable::kind) == Some(expected)
        });
    }

    fn job(&mut self, value: &Json) {
        self.each(value, "job", |c, path| {
            c.http.jobs.iter().any(|j| j.method == path)
        });
    }

    fn entries<'v>(&mut self, value: &'v Json) -> Vec<(&'v str, &'v Json)> {
        match value.as_object() {
            Some(map) => map.iter().map(|(k, v)| (k.as_str(), v)).collect(),
            None => {
                self.invalid("must be an object".to_owned());
                Vec::new()
            }
        }
    }

    fn run(&mut self, kind: HookKind, value: &Json) {
        match kind {
            HookKind::Data => {}
            HookKind::Install => self.callable(value, "Install"),
            HookKind::Boot => self.callable(value, "Boot"),
            HookKind::Login => self.callable(value, "Login"),
            HookKind::HasPermission => {
                for (_, v) in self.entries(value) {
                    self.callable(v, "HasPermission");
                }
            }
            HookKind::QueryCondition => {
                for (_, v) in self.entries(value) {
                    self.callable(v, "QueryCondition");
                }
            }
            HookKind::DocEvents => {
                for (doctype, events) in self.entries(value) {
                    for (event, v) in self.entries(events) {
                        if Event::from_name(event).is_none() {
                            self.invalid(format!("{doctype}: event {event:?} is not supported"));
                        }
                        self.each(v, "doc_event", |c, path| {
                            c.controllers.doc_event_handler(path).is_some()
                        });
                    }
                }
            }
            HookKind::SchedulerEvents => {
                for (frequency, v) in self.entries(value) {
                    if frequency == "cron" {
                        for (_, jobs) in self.entries(v) {
                            self.job(jobs);
                        }
                    } else if FREQUENCIES.contains(&frequency) {
                        self.job(v);
                    } else {
                        self.invalid(format!("unknown frequency {frequency:?}"));
                    }
                }
            }
            HookKind::OverrideMethods => {
                for (_, v) in self.entries(value) {
                    self.each(v, "method", |c, path| {
                        c.http.methods.iter().any(|m| m.path == path)
                    });
                }
            }
            HookKind::AppsScreen => {
                let Some(list) = value.as_array() else {
                    return self.invalid("must be a list of objects".to_owned());
                };
                for entry in list {
                    match entry.get("has_permission") {
                        None | Some(Json::Null) => {}
                        Some(Json::String(p))
                            if p.is_empty() || p == "frappe.permissions.check_app_permission" => {}
                        Some(v) => self.callable(v, "AppPermission"),
                    }
                }
            }
            // `installer.py:install_app` installs prerequisites first; an app outside the binary cannot be installed.
            HookKind::RequiredApps => {
                let list = match paths(value) {
                    Ok(list) => list,
                    Err(reason) => return self.invalid(reason),
                };
                for requirement in list {
                    let name = required_app_name(requirement);
                    if name != "frappe" && self.set.get(name).is_none() {
                        self.errors.push(AppError::MissingApp {
                            app: self.app.to_owned(),
                            requirement: requirement.to_owned(),
                            name: name.to_owned(),
                        });
                    }
                }
            }
            HookKind::Unsupported(reason) => self.errors.push(AppError::UnsupportedHook {
                app: self.app.to_owned(),
                key: self.key.to_owned(),
                reason,
            }),
        }
    }
}

/// Conditions 3, 4, and 5: hook keys are known and supported, every path in them has an implementation of the right
/// kind; J12: the apps in `required_apps` are in the binary.
pub(super) fn hooks(
    set: &AppSet,
    controllers: &ControllerRegistry,
    http: &HttpParts,
    errors: &mut Vec<AppError>,
) {
    for def in set.iter() {
        let Json::Object(map) = &def.hooks else {
            errors.push(AppError::InvalidHook {
                app: def.name.to_owned(),
                key: "hooks()".to_owned(),
                reason: "must be an object".to_owned(),
            });
            continue;
        };
        for (key, value) in map {
            let Some(kind) = hook_kind(key) else {
                errors.push(AppError::UnknownHook {
                    app: def.name.to_owned(),
                    key: key.clone(),
                });
                continue;
            };
            let mut check = HookCheck {
                set,
                controllers,
                http,
                app: def.name,
                key,
                errors,
            };
            if key == "app_name" && value.as_str() != Some(def.name) {
                check.invalid(format!("must be {:?}", def.name));
            }
            check.run(kind, value);
        }
    }
}
