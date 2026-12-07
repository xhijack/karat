//! Generator skenario matriks operator × fieldtype (docs/m2/plan.md S10, docs/m2/infra.md 7.4):
//! `karat-difftest gen` dan `gen --check`.
//!
//! Spesifikasi `crates/karat-difftest/matrix/read-filter.yaml` memetakan setiap entri `files` (operator, target
//! fieldtype, user opsional, daftar nilai) ke satu file `scenarios/<out>/<op>_<target>[_<user>].yaml` berkepala
//! [`GENERATED_MARK`]. Setiap nilai menjadi tiga langkah, satu per jalur mesin query upstream:
//! `frappe.desk.reportview.get` (`database/query.py` mode `db_query_compat`, filter 4 elemen gaya Desk),
//! `frappe.client.get_list` (`model/qb_query.py:DatabaseQuery.execute`), dan `GET /api/resource/<dt>`
//! (`api/v1.py:document_list` → `frappe.client.get_list`). Semua langkah dibatasi `restrict` target supaya stabil
//! di oracle hidup (data riset/e2e).
//!
//! Teks YAML dibangun [`scenario_yaml`]: key tingkat atas dan langkah gaya blok, nilai gaya flow JSON (JSON adalah
//! YAML yang sah), lalu di-parse ulang dan dibandingkan ketat dengan nilai asalnya sehingga keluarannya pasti
//! sama dengan yang dimaksud. `gen --check` (tahap CI `rust`) membandingkan hasil dengan file yang ter-commit.

use crate::diff::strict_eq;
use crate::scenario::{
    GENERATED_MARK, Loaded, Scenario, ValidateCtx, default_password, milestone_rank, validate,
};
use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

/// Batas jumlah file matriks (docs/m2/plan.md bagian 5: `read/filter/` ≤ 40).
pub const MAX_FILES: usize = 40;

/// Path spesifikasi bawaan, relatif terhadap root repo.
pub const DEFAULT_MATRIX: &str = "crates/karat-difftest/matrix/read-filter.yaml";

#[derive(Debug, thiserror::Error)]
pub enum GenError {
    #[error("gagal membaca {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("matriks tidak valid {path}: {source}")]
    Yaml {
        path: PathBuf,
        source: serde_yaml_ng::Error,
    },
    #[error("matriks: {0}")]
    Spec(String),
    #[error("YAML `{name}` tidak bolak-balik: {detail}")]
    Roundtrip { name: String, detail: String },
}

/// Spesifikasi matriks (`matrix/read-filter.yaml`).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Matrix {
    /// Subdirektori keluaran relatif terhadap root skenario, mis. `read/filter`.
    pub out: String,
    pub milestone: String,
    /// `page_length`/`limit_page_length` setiap langkah (lebih besar dari jumlah baris target).
    pub limit: u32,
    #[serde(default)]
    pub headers: IndexMap<String, String>,
    pub targets: IndexMap<String, MatrixTarget>,
    pub files: Vec<MatrixFile>,
}

/// Satu keluarga fieldtype: field yang difilter dan kolom yang dikembalikan.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MatrixTarget {
    pub doctype: String,
    pub field: String,
    /// Fieldtype untuk deskripsi (mis. `Data`, `Link User`).
    pub fieldtype: String,
    /// Pembatas `[field, operator, nilai]` yang selalu di-AND (filter pertama).
    pub restrict: (String, String, String),
    pub fields: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MatrixFile {
    pub op: String,
    pub target: String,
    /// User login harness; kosong = Administrator.
    #[serde(default)]
    pub user: Option<String>,
    pub values: Vec<Value>,
    /// Catatan tambahan untuk deskripsi.
    #[serde(default)]
    pub note: Option<String>,
}

/// Hasil generator: path relatif root skenario → isi file.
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

    /// Bangkitkan semua file. `source` adalah path spesifikasi yang disebut di kepala file.
    pub fn generate(&self, source: &str) -> Result<Generated, GenError> {
        if milestone_rank(&self.milestone).is_none() {
            return Err(GenError::Spec(format!(
                "milestone `{}` tidak valid",
                self.milestone
            )));
        }
        if self.files.len() > MAX_FILES {
            return Err(GenError::Spec(format!(
                "{} file melebihi batas {MAX_FILES} (docs/m2/plan.md bagian 5)",
                self.files.len()
            )));
        }
        let out = self.out.trim_matches('/');
        if out.is_empty() || out.split('/').any(|s| s.is_empty() || s == "..") {
            return Err(GenError::Spec(format!("out `{}` tidak valid", self.out)));
        }
        let mut generated = Generated::default();
        for f in &self.files {
            let (rel, sc) = self.scenario(out, f)?;
            if generated.files.contains_key(&rel) {
                return Err(GenError::Spec(format!("file `{rel}` ganda")));
            }
            let header =
                format!("{GENERATED_MARK}: karat-difftest gen; jangan diedit (sumber: {source})");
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
            .ok_or_else(|| GenError::Spec(format!("target `{}` tidak ada", f.target)))?;
        if f.values.is_empty() {
            return Err(GenError::Spec(format!(
                "`{} {}` tanpa nilai",
                f.op, f.target
            )));
        }
        let user = f.user.as_deref().unwrap_or("Administrator");
        if default_password(user).is_none() {
            return Err(GenError::Spec(format!("user `{user}` tidak dikenal")));
        }
        let mut stem = format!("{}_{}", op_slug(&f.op), f.target);
        if user != "Administrator" {
            stem.push('_');
            stem.push_str(&user_slug(user));
        }
        let rel = format!("{out}/{stem}");
        let (rf, rop, rv) = &t.restrict;
        let mut desc = format!(
            "Matriks filter `{}` × {} ({}.{}) lewat reportview.get (db_query_compat, filter 4 elemen), \
             frappe.client.get_list, dan /api/resource (qb); dibatasi `{rf} {rop} {rv}`.",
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
                return Err(GenError::Spec(format!("{rel}: nilai {shown} ganda")));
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

/// Nama file untuk operator (`=` → `eq`, `not in` → `not_in`, `=<` → `lte2`).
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

/// Akhiran nama file untuk user uji (`user_limited@example.com` → `limited`).
pub fn user_slug(user: &str) -> String {
    let local = user.split('@').next().unwrap_or(user);
    local.strip_prefix("user_").unwrap_or(local).to_owned()
}

/// `${` di nilai data ditulis `$${` (template harness, `template.rs`), supaya terkirim apa adanya.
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

/// String yang aman ditulis tanpa kutip, juga di dalam konteks flow.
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
        // Kutip JSON adalah kutip ganda YAML yang sah (escape JSON ⊂ escape YAML).
        other => other.to_string(),
    }
}

/// Nilai gaya flow: array `[a, b]`, objek `{k: v}`, skalar plain atau JSON.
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

/// Teks YAML skenario: baris komentar, key tingkat atas, langkah (`request` dengan satu key per baris), lalu
/// diperiksa bolak-balik (parse ulang harus sama persis, termasuk urutan key dan int vs float).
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
                            detail: "langkah bukan objek".into(),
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
            detail: format!("hasil parse berbeda: {back}"),
        });
    }
    Ok(out)
}

/// Selisih antara hasil generator dan isi direktori keluaran.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GenDiff {
    /// File yang belum ada.
    pub missing: Vec<String>,
    /// File yang isinya berbeda.
    pub changed: Vec<String>,
    /// File berkepala [`GENERATED_MARK`] di direktori keluaran yang tidak lagi dibangkitkan.
    pub stale: Vec<String>,
}

impl GenDiff {
    pub fn is_empty(&self) -> bool {
        self.missing.is_empty() && self.changed.is_empty() && self.stale.is_empty()
    }
}

/// File berkepala [`GENERATED_MARK`] di `<root>/<out>` (path relatif root, berurutan).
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

/// Bandingkan hasil generator dengan isi `root`.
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

/// Tulis hasil generator ke `root` dan hapus file hasil generator yang tidak lagi dibangkitkan. File tulisan
/// tangan (tanpa [`GENERATED_MARK`]) tidak pernah disentuh.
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

/// Validasi hasil generator seperti `--check` (skema, nama = path, user, path `expect_same`).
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
        // 7 nilai × 3 jalur.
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
        // `${` di-escape untuk template harness; angka tetap angka (int vs float).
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

    #[test]
    fn check_and_write_tree() {
        let root = std::env::temp_dir().join(format!("karat-gen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("read/filter")).unwrap();
        // File tulisan tangan dan file hasil generator lama.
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
