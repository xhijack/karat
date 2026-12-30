//! Generator of the operator × fieldtype matrix scenarios (docs/m2/plan.md S10, docs/m2/infra.md 7.4):
//! `karat-difftest gen` and `gen --check`.
//!
//! The specification `crates/karat-difftest/matrix/read-filter.yaml` maps every `files` entry (operator, target
//! fieldtype, optional user, list of values) to one file `scenarios/<out>/<op>_<target>[_<user>].yaml` headed by
//! [`GENERATED_MARK`]. Every value becomes three steps, one per upstream query engine path:
//! `frappe.desk.reportview.get` (`database/query.py` in `db_query_compat` mode, 4-element filters as in Desk),
//! `frappe.client.get_list` (`model/qb_query.py:DatabaseQuery.execute`), and `GET /api/resource/<dt>`
//! (`api/v1.py:document_list` → `frappe.client.get_list`). All steps are limited by the target's `restrict` so that
//! they are stable on a live oracle (research/e2e data).
//!
//! The second specification (`kind: meta`, `crates/karat-difftest/matrix/read-meta.yaml`, docs/m2/plan.md S14) maps
//! the DocType list of the snapshot to files `scenarios/<out>/<stem>[_<n>].yaml` with one step per DocType:
//! `frappe.desk.form.load.getdoctype` (`desk/form/load.py:getdoctype` → `get_meta_bundle`, `FormMeta.as_dict`) or
//! `GET /api/v2/doctype/<dt>/meta` (`api/v2.py:get_meta` → `Meta.as_dict(no_nulls=True)`). [`Spec`] picks the kind
//! from the key `kind` (default `filter`).
//!
//! The YAML text is built by [`scenario_yaml`]: top-level keys and steps in block style, values in JSON flow style
//! (JSON is valid YAML), then parsed again and compared strictly with the original value, so that the output is
//! certain to be what was meant. `gen --check` (CI stage `rust`) compares the result with the committed files.

use crate::diff::strict_eq;
use crate::encode::uri_component;
use crate::scenario::{
    GENERATED_MARK, Loaded, Scenario, ValidateCtx, default_password, milestone_rank, validate,
};
use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

/// Limit on the number of matrix files (docs/m2/plan.md section 5: `read/filter/` ≤ 40).
pub const MAX_FILES: usize = 40;

/// Path of the default specification, relative to the repo root.
pub const DEFAULT_MATRIX: &str = "crates/karat-difftest/matrix/read-filter.yaml";

/// Default meta specification (docs/m2/plan.md S14: `read/meta/getdoctype_all_{1..4}`, `meta_v2_all`).
pub const DEFAULT_META_MATRIX: &str = "crates/karat-difftest/matrix/read-meta.yaml";

/// All specifications that `karat-difftest gen` generates without `--matrix`.
pub const DEFAULT_SPECS: &[&str] = &[DEFAULT_MATRIX, DEFAULT_META_MATRIX];

/// Generator specification, chosen by the key `kind` (`filter` when absent, `meta`).
#[derive(Debug, Clone)]
pub enum Spec {
    Filter(Matrix),
    Meta(MetaMatrix),
}

impl Spec {
    pub fn load(path: &Path) -> Result<Self, GenError> {
        let text = std::fs::read_to_string(path).map_err(|source| GenError::Io {
            path: path.to_owned(),
            source,
        })?;
        Self::parse(&text).map_err(|source| GenError::Yaml {
            path: path.to_owned(),
            source,
        })
    }

    /// Parse the specification text; `kind` is removed before the structs with `deny_unknown_fields` are read.
    pub fn parse(text: &str) -> Result<Self, serde_yaml_ng::Error> {
        let mut v: serde_yaml_ng::Value = serde_yaml_ng::from_str(text)?;
        let kind = v
            .as_mapping_mut()
            .and_then(|m| m.remove("kind"))
            .and_then(|k| k.as_str().map(str::to_owned));
        match kind.as_deref() {
            None | Some("filter") => serde_yaml_ng::from_value(v).map(Spec::Filter),
            Some("meta") => serde_yaml_ng::from_value(v).map(Spec::Meta),
            Some(other) => Err(serde::de::Error::custom(format!(
                "unknown kind `{other}` (filter, meta)"
            ))),
        }
    }

    /// Output subdirectory relative to the scenario root.
    pub fn out(&self) -> &str {
        match self {
            Spec::Filter(m) => &m.out,
            Spec::Meta(m) => &m.out,
        }
    }

    pub fn generate(&self, source: &str) -> Result<Generated, GenError> {
        match self {
            Spec::Filter(m) => m.generate(source),
            Spec::Meta(m) => m.generate(source),
        }
    }
}

/// Meta specification (`kind: meta`): one step per DocType per file.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetaMatrix {
    /// Output subdirectory relative to the scenario root, e.g. `read/meta`.
    pub out: String,
    pub milestone: String,
    #[serde(default)]
    pub headers: IndexMap<String, String>,
    /// DocType names (unique, in step order).
    pub doctypes: Vec<String>,
    /// Named groups (subsets of `doctypes`) for `only`/`exclude` of a file.
    #[serde(default)]
    pub groups: IndexMap<String, Vec<String>>,
    pub files: Vec<MetaFile>,
}

/// The meta endpoint that every step requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MetaEndpoint {
    /// `GET /api/method/frappe.desk.form.load.getdoctype?doctype=<dt>`.
    Getdoctype,
    /// `GET /api/v2/doctype/<dt>/meta`.
    V2Meta,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetaFile {
    /// File name without `.yaml`; with `parts` > 1 it gets the suffix `_1`..`_<parts>`.
    pub stem: String,
    pub endpoint: MetaEndpoint,
    /// Number of files: the DocType list is split evenly, in order.
    #[serde(default = "one")]
    pub parts: usize,
    /// Harness login user; empty = Administrator.
    #[serde(default)]
    pub user: Option<String>,
    /// Only the DocTypes in this group (in `doctypes` order).
    #[serde(default)]
    pub only: Option<String>,
    /// The DocTypes in this group are skipped.
    #[serde(default)]
    pub exclude: Option<String>,
    /// `deviation` of every step (docs/deviations.md): forgives all differences of the step.
    #[serde(default)]
    pub deviation: Option<String>,
    /// `ignore` of every step: body keys that are not deterministic on the oracle and are dropped from both sides, e.g.
    /// `body.data.links[*].added` (DEV-22) for the v2 meta; the rest of the step stays strict.
    #[serde(default)]
    pub ignore: Vec<crate::scenario::Ignore>,
    /// Extra note for the description.
    #[serde(default)]
    pub note: Option<String>,
    /// `listdir_order` per DocType (K12): values whose order comes from `os.listdir`, e.g. `__templates` of a
    /// DocType whose directory has two or more HTML templates (`desk/form/meta.py:FormMeta.add_html_templates`).
    /// The DocType must be part of this file's selection.
    #[serde(default)]
    pub listdir_order: IndexMap<String, Vec<crate::scenario::ListdirOrder>>,
}

fn one() -> usize {
    1
}

/// Split `items` into exactly `parts` consecutive pieces whose sizes differ by at most one (the first pieces are
/// longer). `parts` must be 1..=`items.len()`.
fn split_even<T>(items: &[T], parts: usize) -> Vec<&[T]> {
    let (base, extra) = (items.len() / parts, items.len() % parts);
    let mut out = Vec::with_capacity(parts);
    let mut start = 0;
    for i in 0..parts {
        let len = base + usize::from(i < extra);
        out.push(&items[start..start + len]);
        start += len;
    }
    out
}

impl MetaMatrix {
    /// Generate all files. `source` is the specification path that the file header names.
    pub fn generate(&self, source: &str) -> Result<Generated, GenError> {
        if milestone_rank(&self.milestone).is_none() {
            return Err(GenError::Spec(format!(
                "invalid milestone `{}`",
                self.milestone
            )));
        }
        let out = self.out.trim_matches('/');
        if out.is_empty() || out.split('/').any(|s| s.is_empty() || s == "..") {
            return Err(GenError::Spec(format!("invalid out `{}`", self.out)));
        }
        if self.doctypes.is_empty() {
            return Err(GenError::Spec("doctypes list is empty".into()));
        }
        let mut seen = HashSet::new();
        for dt in &self.doctypes {
            if dt.trim().is_empty() || dt.contains("${") {
                return Err(GenError::Spec(format!("invalid DocType `{dt}`")));
            }
            if !seen.insert(dt.as_str()) {
                return Err(GenError::Spec(format!("duplicate DocType `{dt}`")));
            }
        }
        for (g, members) in &self.groups {
            let mut in_group = HashSet::new();
            for dt in members {
                if !seen.contains(dt.as_str()) {
                    return Err(GenError::Spec(format!(
                        "group `{g}`: DocType `{dt}` is not in doctypes"
                    )));
                }
                if !in_group.insert(dt.as_str()) {
                    return Err(GenError::Spec(format!("group `{g}`: duplicate `{dt}`")));
                }
            }
        }
        let mut generated = Generated::default();
        let header =
            format!("{GENERATED_MARK}: karat-difftest gen; do not edit (source: {source})");
        for f in &self.files {
            let selected = self.select(f)?;
            if let Some(dt) = f
                .listdir_order
                .keys()
                .find(|dt| !selected.iter().any(|s| s == *dt))
            {
                return Err(GenError::Spec(format!(
                    "{}: listdir_order DocType `{dt}` is not in the file's selection",
                    f.stem
                )));
            }
            if f.parts == 0 || f.parts > selected.len() {
                return Err(GenError::Spec(format!(
                    "{}: parts {} is invalid for {} DocTypes",
                    f.stem,
                    f.parts,
                    selected.len()
                )));
            }
            if f.stem.is_empty()
                || !f
                    .stem
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                return Err(GenError::Spec(format!("invalid stem `{}`", f.stem)));
            }
            let user = f.user.as_deref().unwrap_or("Administrator");
            if default_password(user).is_none() {
                return Err(GenError::Spec(format!("unknown user `{user}`")));
            }
            for (i, chunk) in split_even(&selected, f.parts).into_iter().enumerate() {
                let stem = if f.parts == 1 {
                    f.stem.clone()
                } else {
                    format!("{}_{}", f.stem, i + 1)
                };
                let rel = format!("{out}/{stem}");
                if generated.files.contains_key(&format!("{rel}.yaml")) {
                    return Err(GenError::Spec(format!("duplicate file `{rel}`")));
                }
                let sc = self.scenario(&rel, f, user, chunk, i + 1);
                let text = scenario_yaml(&[header.as_str()], &sc)?;
                generated.files.insert(format!("{rel}.yaml"), text);
            }
        }
        Ok(generated)
    }

    /// The DocTypes of one file: `doctypes` filtered by `only`/`exclude`, order kept.
    fn select(&self, f: &MetaFile) -> Result<Vec<String>, GenError> {
        let group = |name: &str| -> Result<HashSet<&str>, GenError> {
            self.groups
                .get(name)
                .map(|g| g.iter().map(String::as_str).collect())
                .ok_or_else(|| GenError::Spec(format!("{}: group `{name}` does not exist", f.stem)))
        };
        let only = f.only.as_deref().map(group).transpose()?;
        let exclude = f.exclude.as_deref().map(group).transpose()?;
        Ok(self
            .doctypes
            .iter()
            .filter(|dt| only.as_ref().is_none_or(|g| g.contains(dt.as_str())))
            .filter(|dt| !exclude.as_ref().is_some_and(|g| g.contains(dt.as_str())))
            .cloned()
            .collect())
    }

    fn scenario(
        &self,
        rel: &str,
        f: &MetaFile,
        user: &str,
        chunk: &[String],
        part: usize,
    ) -> Map<String, Value> {
        let (first, last) = (
            chunk.first().map(String::as_str).unwrap_or_default(),
            chunk.last().map(String::as_str).unwrap_or_default(),
        );
        let what = match f.endpoint {
            MetaEndpoint::Getdoctype => {
                "frappe.desk.form.load.getdoctype (desk/form/load.py:getdoctype → get_meta_bundle, \
                 FormMeta.as_dict)"
            }
            MetaEndpoint::V2Meta => {
                "GET /api/v2/doctype/<dt>/meta (api/v2.py:get_meta → Meta.as_dict(no_nulls=True))"
            }
        };
        let mut scope = format!(
            "All DocTypes of the snapshot ({} DocTypes)",
            self.doctypes.len()
        );
        if let Some(g) = &f.only {
            scope.push_str(&format!(", only group `{g}`"));
        }
        if let Some(g) = &f.exclude {
            scope.push_str(&format!(", without group `{g}`"));
        }
        let mut desc = format!(
            "{scope}, part {part}/{} ({} DocTypes, `{first}`..`{last}`): {what}.",
            f.parts,
            chunk.len()
        );
        if let Some(n) = &f.note {
            desc.push(' ');
            desc.push_str(n);
        }
        let mut sc = Map::new();
        sc.insert("name".into(), json!(rel));
        sc.insert("as".into(), json!(user));
        sc.insert("milestone".into(), json!(self.milestone));
        sc.insert("description".into(), json!(desc));
        if !self.headers.is_empty() {
            sc.insert("headers".into(), json!(self.headers));
        }
        let steps = chunk
            .iter()
            .map(|dt| {
                let mut step = match f.endpoint {
                    MetaEndpoint::Getdoctype => json!({
                        "name": dt,
                        "request": {
                            "method": "GET",
                            "path": "/api/method/frappe.desk.form.load.getdoctype",
                            "query": { "doctype": dt },
                        },
                        "expect_same": ["status", "body", "raw"],
                    }),
                    MetaEndpoint::V2Meta => json!({
                        "name": dt,
                        "request": {
                            "method": "GET",
                            "path": format!("/api/v2/doctype/{}/meta", uri_component(dt)),
                        },
                        "expect_same": ["status", "body", "raw"],
                    }),
                };
                if let (Some(d), Value::Object(o)) = (&f.deviation, &mut step) {
                    o.insert("deviation".into(), json!(d));
                }
                if let (false, Value::Object(o)) = (f.ignore.is_empty(), &mut step) {
                    let list: Vec<Value> = f
                        .ignore
                        .iter()
                        .map(|i| json!({ "path": i.path, "deviation": i.deviation }))
                        .collect();
                    o.insert("ignore".into(), Value::Array(list));
                }
                if let (Some(entries), Value::Object(o)) = (f.listdir_order.get(dt), &mut step) {
                    let list: Vec<Value> = entries
                        .iter()
                        .map(|e| json!({ "path": e.path, "form": e.form.name(), "source": e.source }))
                        .collect();
                    o.insert("listdir_order".into(), Value::Array(list));
                }
                step
            })
            .collect();
        sc.insert("steps".into(), Value::Array(steps));
        sc
    }
}

#[derive(Debug, thiserror::Error)]
pub enum GenError {
    #[error("failed to read {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("invalid matrix {path}: {source}")]
    Yaml {
        path: PathBuf,
        source: serde_yaml_ng::Error,
    },
    #[error("matrix: {0}")]
    Spec(String),
    #[error("YAML `{name}` does not round-trip: {detail}")]
    Roundtrip { name: String, detail: String },
}

/// Matrix specification (`matrix/read-filter.yaml`).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Matrix {
    /// Output subdirectory relative to the scenario root, e.g. `read/filter`.
    pub out: String,
    pub milestone: String,
    /// `page_length`/`limit_page_length` of every step (larger than the number of target rows).
    pub limit: u32,
    #[serde(default)]
    pub headers: IndexMap<String, String>,
    pub targets: IndexMap<String, MatrixTarget>,
    pub files: Vec<MatrixFile>,
}

/// One fieldtype family: the field that is filtered and the columns that are returned.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MatrixTarget {
    pub doctype: String,
    pub field: String,
    /// Fieldtype for the description (e.g. `Data`, `Link User`).
    pub fieldtype: String,
    /// The limit `[field, operator, value]` that is always ANDed (the first filter).
    pub restrict: (String, String, String),
    pub fields: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MatrixFile {
    pub op: String,
    pub target: String,
    /// Harness login user; empty = Administrator.
    #[serde(default)]
    pub user: Option<String>,
    pub values: Vec<Value>,
    /// Extra note for the description.
    #[serde(default)]
    pub note: Option<String>,
}

/// Generator result: path relative to the scenario root → file content.
#[derive(Debug, Clone, Default)]
pub struct Generated {
    pub files: IndexMap<String, String>,
}

impl Matrix {
    pub fn load(path: &Path) -> Result<Self, GenError> {
        let text = std::fs::read_to_string(path).map_err(|source| GenError::Io {
            path: path.to_owned(),
            source,
        })?;
        serde_yaml_ng::from_str(&text).map_err(|source| GenError::Yaml {
            path: path.to_owned(),
            source,
        })
    }

    /// Generate all files. `source` is the specification path that the file header names.
    pub fn generate(&self, source: &str) -> Result<Generated, GenError> {
        if milestone_rank(&self.milestone).is_none() {
            return Err(GenError::Spec(format!(
                "invalid milestone `{}`",
                self.milestone
            )));
        }
        if self.files.len() > MAX_FILES {
            return Err(GenError::Spec(format!(
                "{} files exceed the limit {MAX_FILES} (docs/m2/plan.md section 5)",
                self.files.len()
            )));
        }
        let out = self.out.trim_matches('/');
        if out.is_empty() || out.split('/').any(|s| s.is_empty() || s == "..") {
            return Err(GenError::Spec(format!("invalid out `{}`", self.out)));
        }
        let mut generated = Generated::default();
        for f in &self.files {
            let (rel, sc) = self.scenario(out, f)?;
            if generated.files.contains_key(&rel) {
                return Err(GenError::Spec(format!("duplicate file `{rel}`")));
            }
            let header =
                format!("{GENERATED_MARK}: karat-difftest gen; do not edit (source: {source})");
            let text = scenario_yaml(&[header.as_str()], &sc)?;
            generated.files.insert(format!("{rel}.yaml"), text);
        }
        Ok(generated)
    }

    fn scenario(
        &self,
        out: &str,
        f: &MatrixFile,
    ) -> Result<(String, Map<String, Value>), GenError> {
        let t = self
            .targets
            .get(&f.target)
            .ok_or_else(|| GenError::Spec(format!("target `{}` does not exist", f.target)))?;
        if f.values.is_empty() {
            return Err(GenError::Spec(format!(
                "`{} {}` has no values",
                f.op, f.target
            )));
        }
        let user = f.user.as_deref().unwrap_or("Administrator");
        if default_password(user).is_none() {
            return Err(GenError::Spec(format!("unknown user `{user}`")));
        }
        let mut stem = format!("{}_{}", op_slug(&f.op), f.target);
        if user != "Administrator" {
            stem.push('_');
            stem.push_str(&user_slug(user));
        }
        let rel = format!("{out}/{stem}");
        let (rf, rop, rv) = &t.restrict;
        let mut desc = format!(
            "Filter matrix `{}` × {} ({}.{}) through reportview.get (db_query_compat, 4-element filter), \
             frappe.client.get_list, and /api/resource (qb); restricted to `{rf} {rop} {rv}`.",
            f.op, t.fieldtype, t.doctype, t.field
        );
        if let Some(n) = &f.note {
            desc.push(' ');
            desc.push_str(n);
        }
        let mut sc = Map::new();
        sc.insert("name".into(), json!(rel));
        sc.insert("as".into(), json!(user));
        sc.insert("milestone".into(), json!(self.milestone));
        sc.insert("description".into(), json!(desc));
        if !self.headers.is_empty() {
            sc.insert("headers".into(), json!(self.headers));
        }
        let mut steps = Vec::new();
        let mut seen = HashSet::new();
        for v in &f.values {
            let shown = v.to_string();
            if !seen.insert(shown.clone()) {
                return Err(GenError::Spec(format!("{rel}: duplicate value {shown}")));
            }
            steps.extend(self.steps_for(t, &f.op, v, &shown));
        }
        sc.insert("steps".into(), Value::Array(steps));
        Ok((rel, sc))
    }

    fn steps_for(&self, t: &MatrixTarget, op: &str, v: &Value, shown: &str) -> Vec<Value> {
        let dt = t.doctype.as_str();
        let (rf, rop, rv) = &t.restrict;
        let expect = json!(["status", "body", "raw"]);
        let fields = json!(t.fields);
        let rv = escape_template(&json!(rv));
        let v = escape_template(v);
        let filters3 = json!([[rf, rop, rv], [t.field, op, v]]);
        let filters4 = json!([[dt, rf, rop, rv], [dt, t.field, op, v]]);
        vec![
            json!({
                "name": format!("reportview.get {shown}"),
                "request": {
                    "method": "QUERY",
                    "path": "/api/method/frappe.desk.reportview.get",
                    "form": {
                        "doctype": dt,
                        "fields": fields,
                        "filters": filters4,
                        "order_by": format!("`tab{dt}`.`name` asc"),
                        "start": 0,
                        "page_length": self.limit,
                    },
                },
                "expect_same": expect,
            }),
            json!({
                "name": format!("frappe.client.get_list {shown}"),
                "request": {
                    "method": "GET",
                    "path": "/api/method/frappe.client.get_list",
                    "query": {
                        "doctype": dt,
                        "fields": fields,
                        "filters": filters3,
                        "order_by": "name asc",
                        "limit_page_length": self.limit,
                    },
                },
                "expect_same": expect,
            }),
            json!({
                "name": format!("/api/resource {shown}"),
                "request": {
                    "method": "GET",
                    "path": format!("/api/resource/{dt}"),
                    "query": {
                        "fields": fields,
                        "filters": filters3,
                        "order_by": "name asc",
                        "limit_page_length": self.limit,
                    },
                },
                "expect_same": expect,
            }),
        ]
    }
}

/// File name for an operator (`=` → `eq`, `not in` → `not_in`, `=<` → `lte2`).
pub fn op_slug(op: &str) -> String {
    match op {
        "=" => "eq".into(),
        "!=" => "neq".into(),
        "<" => "lt".into(),
        ">" => "gt".into(),
        "<=" => "lte".into(),
        ">=" => "gte".into(),
        "=<" => "lte2".into(),
        "=>" => "gte2".into(),
        "+" => "add".into(),
        "-" => "sub".into(),
        "*" => "mul".into(),
        "/" => "div".into(),
        other => {
            let s: String = other
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect();
            s.split('_')
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
                .join("_")
        }
    }
}

/// File name suffix for a test user (`user_limited@example.com` → `limited`).
pub fn user_slug(user: &str) -> String {
    let local = user.split('@').next().unwrap_or(user);
    local.strip_prefix("user_").unwrap_or(local).to_owned()
}

/// `${` in a data value is written as `$${` (harness template, `template.rs`), so that it is sent as is.
pub fn escape_template(v: &Value) -> Value {
    match v {
        Value::String(s) if s.contains("${") => Value::String(s.replace("${", "$${")),
        Value::Array(a) => Value::Array(a.iter().map(escape_template).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, x)| (k.clone(), escape_template(x)))
                .collect(),
        ),
        other => other.clone(),
    }
}

const RESERVED: &[&str] = &[
    "null", "true", "false", "yes", "no", "on", "off", "y", "n", "inf", "nan", "infinity",
];

/// Strings that are safe to write without quotes, also inside a flow context.
fn is_plain(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '/' || first == '_')
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || " _./@-".contains(c))
        && !s.ends_with(' ')
        && !s.contains("  ")
        && !RESERVED.iter().any(|r| s.eq_ignore_ascii_case(r))
}

fn scalar_text(v: &Value) -> String {
    match v {
        Value::String(s) if is_plain(s) => s.clone(),
        // JSON quotes are valid YAML double quotes (JSON escapes ⊂ YAML escapes).
        other => other.to_string(),
    }
}

/// Value in flow style: array `[a, b]`, object `{k: v}`, plain or JSON scalar.
pub fn flow(v: &Value) -> String {
    match v {
        Value::Array(a) => format!("[{}]", a.iter().map(flow).collect::<Vec<_>>().join(", ")),
        Value::Object(o) => format!(
            "{{{}}}",
            o.iter()
                .map(|(k, x)| format!("{}: {}", scalar_text(&Value::String(k.clone())), flow(x)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        other => scalar_text(other),
    }
}

/// YAML text of a scenario: comment lines, top-level keys, steps (`request` with one key per line), then
/// checked with a round trip (parsing again must give exactly the same, including key order and int vs float).
pub fn scenario_yaml(comments: &[&str], sc: &Map<String, Value>) -> Result<String, GenError> {
    let name = sc
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("?")
        .to_owned();
    let mut out = String::new();
    for c in comments {
        for line in c.lines() {
            out.push_str(if line.starts_with('#') { "" } else { "# " });
            out.push_str(line);
            out.push('\n');
        }
    }
    for (k, v) in sc {
        match (k.as_str(), v) {
            ("steps", Value::Array(steps)) => {
                out.push_str("steps:\n");
                for step in steps {
                    let Value::Object(step) = step else {
                        return Err(GenError::Roundtrip {
                            name,
                            detail: "step is not an object".into(),
                        });
                    };
                    for (i, (sk, sv)) in step.iter().enumerate() {
                        out.push_str(if i == 0 { "  - " } else { "    " });
                        out.push_str(&scalar_text(&Value::String(sk.clone())));
                        match (sk.as_str(), sv) {
                            ("request", Value::Object(req)) => {
                                out.push_str(":\n");
                                for (rk, rv) in req {
                                    out.push_str("      ");
                                    out.push_str(&scalar_text(&Value::String(rk.clone())));
                                    out.push_str(": ");
                                    out.push_str(&flow(rv));
                                    out.push('\n');
                                }
                            }
                            _ => {
                                out.push_str(": ");
                                out.push_str(&flow(sv));
                                out.push('\n');
                            }
                        }
                    }
                }
            }
            _ => {
                out.push_str(&scalar_text(&Value::String(k.clone())));
                out.push_str(": ");
                out.push_str(&flow(v));
                out.push('\n');
            }
        }
    }
    let back: Value = serde_yaml_ng::from_str(&out).map_err(|e| GenError::Roundtrip {
        name: name.clone(),
        detail: e.to_string(),
    })?;
    if !strict_eq(&back, &Value::Object(sc.clone())) {
        return Err(GenError::Roundtrip {
            name,
            detail: format!("parse result differs: {back}"),
        });
    }
    Ok(out)
}

/// Differences between the generator result and the content of the output directory.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GenDiff {
    /// Files that do not exist yet.
    pub missing: Vec<String>,
    /// Files whose content differs.
    pub changed: Vec<String>,
    /// Files headed by [`GENERATED_MARK`] in the output directory that are no longer generated.
    pub stale: Vec<String>,
}

impl GenDiff {
    pub fn is_empty(&self) -> bool {
        self.missing.is_empty() && self.changed.is_empty() && self.stale.is_empty()
    }
}

/// Files headed by [`GENERATED_MARK`] in `<root>/<out>` (paths relative to the root, sorted).
fn existing_generated(root: &Path, out: &str) -> Result<BTreeSet<String>, GenError> {
    let dir = root.join(out);
    let mut found = BTreeSet::new();
    let entries = match std::fs::read_dir(&dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(found),
        Err(source) => return Err(GenError::Io { path: dir, source }),
    };
    for entry in entries {
        let entry = entry.map_err(|source| GenError::Io {
            path: dir.clone(),
            source,
        })?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("yaml") {
            continue;
        }
        let text = std::fs::read_to_string(&path).map_err(|source| GenError::Io {
            path: path.clone(),
            source,
        })?;
        if text.starts_with(GENERATED_MARK)
            && let Some(file) = path.file_name().and_then(|f| f.to_str())
        {
            found.insert(format!("{out}/{file}"));
        }
    }
    Ok(found)
}

/// Compare the generator result with the content of `root`.
pub fn diff_tree(root: &Path, out: &str, generated: &Generated) -> Result<GenDiff, GenError> {
    let mut d = GenDiff::default();
    for (rel, text) in &generated.files {
        let path = root.join(rel);
        match std::fs::read_to_string(&path) {
            Ok(cur) if cur == *text => {}
            Ok(_) => d.changed.push(rel.clone()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => d.missing.push(rel.clone()),
            Err(source) => return Err(GenError::Io { path, source }),
        }
    }
    for rel in existing_generated(root, out.trim_matches('/'))? {
        if !generated.files.contains_key(&rel) {
            d.stale.push(rel);
        }
    }
    Ok(d)
}

/// Write the generator result to `root` and delete generated files that are no longer generated. Hand-written
/// files (without [`GENERATED_MARK`]) are never touched.
pub fn write_tree(root: &Path, out: &str, generated: &Generated) -> Result<GenDiff, GenError> {
    let d = diff_tree(root, out, generated)?;
    for rel in d.missing.iter().chain(&d.changed) {
        let path = root.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| GenError::Io {
                path: parent.to_owned(),
                source,
            })?;
        }
        let text = generated
            .files
            .get(rel)
            .map(String::as_str)
            .unwrap_or_default();
        std::fs::write(&path, text).map_err(|source| GenError::Io { path, source })?;
    }
    for rel in &d.stale {
        let path = root.join(rel);
        std::fs::remove_file(&path).map_err(|source| GenError::Io { path, source })?;
    }
    Ok(d)
}

/// Validate the generator result as `--check` does (schema, name = path, user, `expect_same` paths).
pub fn validate_generated(generated: &Generated, ctx: &ValidateCtx) -> Result<(), GenError> {
    let mut loaded = Vec::new();
    for (rel, text) in &generated.files {
        let scenario: Scenario =
            serde_yaml_ng::from_str(text).map_err(|source| GenError::Yaml {
                path: PathBuf::from(rel),
                source,
            })?;
        loaded.push(Loaded {
            path: PathBuf::from(rel),
            rel: rel.trim_end_matches(".yaml").to_owned(),
            scenario,
            generated: text.starts_with(GENERATED_MARK),
        });
    }
    let problems = validate(&loaded, ctx);
    if problems.is_empty() {
        Ok(())
    } else {
        Err(GenError::Spec(problems.join("\n")))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn matrix() -> Matrix {
        serde_yaml_ng::from_str(
            r#"
out: read/filter
milestone: M2
limit: 100
headers: { Accept: application/json }
targets:
  data: { doctype: KT Simple, field: title, fieldtype: Data, restrict: [name, like, "kt-m2-%"], fields: [name, title] }
files:
  - { op: "=", target: data, values: ["Alpha", "", null, "O'Brien", "x${y}", 1e-9, 2147483647] }
  - { op: "not in", target: data, user: user_perm@example.com, values: [["Alpha", "Beta"], []] }
"#,
        )
        .unwrap()
    }

    #[test]
    fn slugs() {
        assert_eq!(op_slug("="), "eq");
        assert_eq!(op_slug("not in"), "not_in");
        assert_eq!(op_slug("=<"), "lte2");
        assert_eq!(
            op_slug("descendants of (inclusive)"),
            "descendants_of_inclusive"
        );
        assert_eq!(user_slug("user_limited@example.com"), "limited");
        assert_eq!(user_slug("Administrator"), "Administrator");
    }

    #[test]
    fn plain_scalars_are_conservative() {
        assert!(is_plain("KT Simple"));
        assert!(is_plain("/api/resource/KT Simple"));
        assert!(is_plain("user_perm@example.com"));
        for s in [
            "", "null", "Yes", "1", "a: b", "a,b", "x ", "kt-m2-%", "#x", "a  b",
        ] {
            assert!(!is_plain(s), "{s:?}");
        }
    }

    #[test]
    fn generated_files_roundtrip_and_validate() {
        let generated = matrix().generate("matrix.yaml").unwrap();
        let names: Vec<_> = generated.files.keys().cloned().collect();
        assert_eq!(
            names,
            [
                "read/filter/eq_data.yaml",
                "read/filter/not_in_data_perm.yaml"
            ]
        );
        let text = &generated.files["read/filter/eq_data.yaml"];
        assert!(text.starts_with(GENERATED_MARK), "{text}");
        let sc: Scenario = serde_yaml_ng::from_str(text).unwrap();
        assert_eq!(sc.name, "read/filter/eq_data");
        assert_eq!(sc.user(), "Administrator");
        // 7 values × 3 paths.
        assert_eq!(sc.steps.len(), 21);
        let form = sc.steps[0].request.form.as_ref().unwrap();
        assert_eq!(
            form["filters"],
            json!([
                ["KT Simple", "name", "like", "kt-m2-%"],
                ["KT Simple", "title", "=", "Alpha"]
            ])
        );
        assert_eq!(form["order_by"], json!("`tabKT Simple`.`name` asc"));
        // `${` is escaped for the harness template; numbers stay numbers (int vs float).
        let q = sc.steps[13].request.query.as_ref().unwrap();
        assert_eq!(q["filters"][1][2], json!("x$${y}"));
        let q = sc.steps[16].request.query.as_ref().unwrap();
        assert_eq!(q["filters"][1][2], json!(1e-9));
        let q = sc.steps[19].request.query.as_ref().unwrap();
        assert_eq!(q["filters"][1][2], json!(2147483647));
        assert_eq!(sc.steps[2].request.path, "/api/resource/KT Simple");
        validate_generated(&generated, &ValidateCtx::default()).unwrap();
        let perm: Scenario =
            serde_yaml_ng::from_str(&generated.files["read/filter/not_in_data_perm.yaml"]).unwrap();
        assert_eq!(perm.user(), "user_perm@example.com");
    }

    #[test]
    fn generation_is_deterministic() {
        let a = matrix().generate("m").unwrap();
        let b = matrix().generate("m").unwrap();
        assert_eq!(a.files, b.files);
    }

    #[test]
    fn invalid_matrix_is_rejected() {
        let mut m = matrix();
        m.files[0].target = "nope".into();
        assert!(m.generate("m").is_err());
        let mut m = matrix();
        m.files[1].user = Some("x@example.com".into());
        assert!(m.generate("m").is_err());
        let mut m = matrix();
        m.files[0].values.push(json!("Alpha"));
        assert!(m.generate("m").is_err());
        let mut m = matrix();
        m.out = "../x".into();
        assert!(m.generate("m").is_err());
    }

    fn meta_spec() -> Spec {
        Spec::parse(
            r#"
kind: meta
out: read/meta
milestone: M2
headers: { Accept: application/json }
doctypes: [Activity Log, DocType, KT Simple, Note, User, Web Page, ToDo]
groups:
  links: [User, DocType]
files:
  - stem: getdoctype_all
    endpoint: getdoctype
    parts: 3
    listdir_order:
      Note:
        - { path: "body.docs[0].__templates", form: keys, source: "desk/form/meta.py:FormMeta.add_html_templates" }
  - { stem: meta_v2_all, endpoint: v2_meta, user: user_limited@example.com, exclude: links }
  - { stem: meta_v2_links, endpoint: v2_meta, only: links, ignore: [{ path: "body.data.links[*].added", deviation: DEV-22 }] }
"#,
        )
        .unwrap()
    }

    #[test]
    fn spec_kind_selects_generator() {
        let Spec::Filter(m) =
            Spec::parse("out: read/filter\nmilestone: M2\nlimit: 1\ntargets: {}\nfiles: []\n")
                .unwrap()
        else {
            panic!("not a filter");
        };
        assert_eq!(m.out, "read/filter");
        assert!(matches!(meta_spec(), Spec::Meta(_)));
        assert!(Spec::parse("kind: lain\nout: x\n").is_err());
        // deny_unknown_fields still applies after `kind` is removed.
        assert!(
            Spec::parse("kind: meta\nout: x\nmilestone: M2\ndoctypes: [A]\nfiles: []\nx: 1\n")
                .is_err()
        );
    }

    #[test]
    fn meta_files_split_and_validate() {
        let spec = meta_spec();
        assert_eq!(spec.out(), "read/meta");
        let generated = spec.generate("meta.yaml").unwrap();
        let names: Vec<_> = generated.files.keys().cloned().collect();
        assert_eq!(
            names,
            [
                "read/meta/getdoctype_all_1.yaml",
                "read/meta/getdoctype_all_2.yaml",
                "read/meta/getdoctype_all_3.yaml",
                "read/meta/meta_v2_all.yaml",
                "read/meta/meta_v2_links.yaml",
            ]
        );
        validate_generated(&generated, &ValidateCtx::default()).unwrap();
        // 7 DocTypes split by 3: 3, 2, 2; v2 without the links group 5, links only 2.
        let lens: Vec<_> = names
            .iter()
            .map(|n| {
                serde_yaml_ng::from_str::<Scenario>(&generated.files[n])
                    .unwrap()
                    .steps
                    .len()
            })
            .collect();
        assert_eq!(lens, [3, 2, 2, 5, 2]);
        assert_eq!(
            split_even(&[1, 2, 3, 4, 5, 6, 7, 8], 4),
            [&[1, 2][..], &[3, 4], &[5, 6], &[7, 8]]
        );
        assert_eq!(split_even(&[1, 2], 2), [&[1][..], &[2]]);
        let sc: Scenario =
            serde_yaml_ng::from_str(&generated.files["read/meta/getdoctype_all_1.yaml"]).unwrap();
        assert_eq!(sc.name, "read/meta/getdoctype_all_1");
        assert_eq!(sc.user(), "Administrator");
        assert_eq!(sc.steps[2].name, "KT Simple");
        assert_eq!(
            sc.steps[2].request.path,
            "/api/method/frappe.desk.form.load.getdoctype"
        );
        assert_eq!(
            sc.steps[2].request.query.as_ref().unwrap()["doctype"],
            json!("KT Simple")
        );
        let v2: Scenario =
            serde_yaml_ng::from_str(&generated.files["read/meta/meta_v2_all.yaml"]).unwrap();
        assert_eq!(v2.user(), "user_limited@example.com");
        assert_eq!(v2.steps[3].request.path, "/api/v2/doctype/Web%20Page/meta");
        assert!(v2.steps[3].request.query.is_none());
        assert!(v2.steps.iter().all(|s| s.deviation.is_none()));
        let links: Scenario =
            serde_yaml_ng::from_str(&generated.files["read/meta/meta_v2_links.yaml"]).unwrap();
        // The order of `doctypes`, not the order of the group.
        let names: Vec<_> = links.steps.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["DocType", "User"]);
        // RULE2-2: without `deviation` (other differences are still a FAIL), only `added` is dropped.
        assert!(links.steps.iter().all(|s| s.deviation.is_none()
            && s.ignore.len() == 1
            && s.ignore[0].path == "body.data.links[*].added"
            && s.ignore[0].deviation == "DEV-22"));
        // K12: `listdir_order` only in the step of the DocType that is named.
        let all: Vec<Scenario> = (1..=3)
            .map(|i| {
                serde_yaml_ng::from_str(
                    &generated.files[&format!("read/meta/getdoctype_all_{i}.yaml")],
                )
                .unwrap()
            })
            .collect();
        let with: Vec<_> = all
            .iter()
            .flat_map(|sc| &sc.steps)
            .filter(|s| !s.listdir_order.is_empty())
            .collect();
        assert_eq!(with.len(), 1);
        assert_eq!(with[0].name, "Note");
        assert_eq!(with[0].listdir_order[0].path, "body.docs[0].__templates");
        assert_eq!(with[0].listdir_order[0].form, crate::listdir::Form::Keys);
        assert!(v2.steps.iter().all(|s| s.listdir_order.is_empty()));
    }

    #[test]
    fn invalid_meta_spec_is_rejected() {
        let Spec::Meta(base) = meta_spec() else {
            panic!("not a meta");
        };
        let mut m = base.clone();
        m.doctypes.push("Note".into());
        assert!(m.generate("m").is_err());
        let mut m = base.clone();
        m.files[0].parts = 0;
        assert!(m.generate("m").is_err());
        let mut m = base.clone();
        m.files[0].parts = 8;
        assert!(m.generate("m").is_err());
        let mut m = base.clone();
        m.files[1].stem = "../x".into();
        assert!(m.generate("m").is_err());
        let mut m = base.clone();
        m.files[1].stem = "getdoctype_all_1".into();
        assert!(m.generate("m").is_err());
        let mut m = base.clone();
        m.files[2].only = Some("nope".into());
        assert!(m.generate("m").is_err());
        let mut m = base.clone();
        m.groups.insert("x".into(), vec!["Nope".into()]);
        assert!(m.generate("m").is_err());
        let mut m = base.clone();
        // A group of 2 DocTypes cannot be split by 3.
        m.files[2].parts = 3;
        assert!(m.generate("m").is_err());
        // listdir_order for a DocType outside the file's selection.
        let mut m = base.clone();
        let e = m.files[0].listdir_order.shift_remove("Note").unwrap();
        m.files[2].listdir_order.insert("Note".into(), e);
        assert!(m.generate("m").is_err());
        let mut m = base;
        m.doctypes = vec![];
        assert!(m.generate("m").is_err());
    }

    #[test]
    fn check_and_write_tree() {
        let root = std::env::temp_dir().join(format!("karat-gen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("read/filter")).unwrap();
        // A hand-written file and an old generated file.
        std::fs::write(root.join("read/filter/manual.yaml"), "name: x\n").unwrap();
        std::fs::write(
            root.join("read/filter/old.yaml"),
            format!("{GENERATED_MARK}: lama\n"),
        )
        .unwrap();
        let generated = matrix().generate("m").unwrap();
        let d = diff_tree(&root, "read/filter", &generated).unwrap();
        assert_eq!(d.missing.len(), 2);
        assert_eq!(d.stale, ["read/filter/old.yaml"]);
        write_tree(&root, "read/filter", &generated).unwrap();
        assert!(
            diff_tree(&root, "read/filter", &generated)
                .unwrap()
                .is_empty()
        );
        assert!(root.join("read/filter/manual.yaml").exists());
        assert!(!root.join("read/filter/old.yaml").exists());
        std::fs::write(root.join("read/filter/eq_data.yaml"), "x").unwrap();
        let d = diff_tree(&root, "read/filter", &generated).unwrap();
        assert_eq!(d.changed, ["read/filter/eq_data.yaml"]);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
