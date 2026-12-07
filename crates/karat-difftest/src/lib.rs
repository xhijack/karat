//! Harness pembanding Karat dengan oracle.
//!
//! M0: memuat skenario YAML (format SPEC.md lampiran C) dan melaporkan
//! semuanya sebagai `pending`. Eksekusi, normalisasi, dan `db_check`
//! dikerjakan di M1/M2.

use serde::Deserialize;
use std::path::{Path, PathBuf};

/// Satu file skenario.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub name: String,
    /// User yang dipakai untuk semua langkah. Kosong berarti Guest.
    #[serde(rename = "as", default)]
    pub as_user: Option<String>,
    pub steps: Vec<Step>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub name: String,
    pub request: Request,
    /// Path yang dibandingkan setelah normalisasi, mis. `status`, `body.data`.
    pub expect_same: Vec<String>,
    /// Tabel yang di-dump dari kedua database lalu dibandingkan.
    #[serde(default)]
    pub db_check: Vec<String>,
    /// Rujukan ke docs/deviations.md bila perbedaan disengaja.
    #[serde(default)]
    pub deviation: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub method: String,
    pub path: String,
    #[serde(default)]
    pub query: Option<serde_json::Value>,
    #[serde(default)]
    pub json: Option<serde_json::Value>,
    #[serde(default)]
    pub form: Option<serde_json::Value>,
}

/// Status hasil satu skenario.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Pending,
    Pass,
    Fail,
}

/// Kegagalan memuat skenario.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("gagal menelusuri direktori skenario: {0}")]
    Walk(#[from] walkdir::Error),
    #[error("gagal membaca {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("skenario tidak valid {path}: {source}")]
    Yaml {
        path: PathBuf,
        source: serde_yaml_ng::Error,
    },
}

/// Muat semua `*.yaml`/`*.yml` di bawah `root`, terurut menurut path.
pub fn load_all(root: &Path) -> Result<Vec<(PathBuf, Scenario)>, LoadError> {
    let mut files: Vec<PathBuf> = walkdir::WalkDir::new(root)
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(|e| e.into_path())
        .filter(|p| matches!(p.extension().and_then(|e| e.to_str()), Some("yaml" | "yml")))
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let text = std::fs::read_to_string(&path).map_err(|source| LoadError::Io {
                path: path.clone(),
                source,
            })?;
            let sc: Scenario =
                serde_yaml_ng::from_str(&text).map_err(|source| LoadError::Yaml {
                    path: path.clone(),
                    source,
                })?;
            Ok((path, sc))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn parses_spec_appendix_c() {
        let sc: Scenario = serde_yaml_ng::from_str(
            r#"
name: write/insert_simple_mandatory
as: user_limited@example.com
steps:
  - name: insert tanpa field wajib
    request:
      method: POST
      path: /api/resource/KT Simple
      json: { title: null, qty: 3 }
    expect_same: [status, body.exc_type, body._server_messages]
  - name: insert valid
    request:
      method: POST
      path: /api/resource/KT Simple
      json: { title: "Satu", qty: 3, rate: 1250.5 }
    expect_same: [status, body.data]
    db_check: [tabKT Simple, tabVersion]
"#,
        )
        .unwrap();
        assert_eq!(sc.as_user.as_deref(), Some("user_limited@example.com"));
        assert_eq!(sc.steps.len(), 2);
        assert_eq!(sc.steps[1].db_check, ["tabKT Simple", "tabVersion"]);
    }
}
