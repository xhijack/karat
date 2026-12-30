//! Packs the vendored data `data/frappe/` (or `KARAT_UPSTREAM_DIR/frappe/`) and, with the feature `desk-bundle`, the
//! artifact `KARAT_DESK_BUNDLE`, into `OUT_DIR` (docs/m6/interfaces.md part 1).
//!
//! The file list of the frappe package is always `data/MANIFEST.sha256`; another source only changes where the bytes
//! come from and must have the same sha256, so a build from `reference/frappe` and one from the vendored data are
//! identical.

#[path = "src/build.rs"]
#[allow(dead_code)]
mod pack;

use pack::{Source, write_pack};
use sha2::{Digest, Sha256};
use std::error::Error;
use std::path::{Path, PathBuf};

type Res<T> = Result<T, Box<dyn Error>>;

fn main() -> Res<()> {
    let krate = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?);
    let out = PathBuf::from(std::env::var("OUT_DIR")?);
    let data = krate.join("data");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/build.rs");
    println!("cargo:rerun-if-env-changed=KARAT_UPSTREAM_DIR");

    let upstream = read(&data.join("UPSTREAM"))?;
    let tag = field(&upstream, "tag")?;
    let mtime: i64 = field(&upstream, "commit_time")?.parse()?;
    check_tag(&krate, tag)?;
    println!("cargo:rustc-env=KARAT_UPSTREAM_TAG={tag}");

    let dir = std::env::var_os("KARAT_UPSTREAM_DIR").map_or_else(|| data.clone(), PathBuf::from);
    let root = dir.join("frappe");
    if !root.is_dir() {
        return Err(format!(
            "{}: does not exist (KARAT_UPSTREAM_DIR must be a frappe {tag} checkout; without that variable the vendored data is used)",
            root.display()
        )
        .into());
    }
    println!("cargo:rerun-if-changed={}", root.display());
    let files = manifest(&data.join("MANIFEST.sha256"), &root, |_| Ok(mtime))?;
    // Upstream files that are not vendored because of their license markers (K-M6-11).
    let excluded = read(&data.join("EXCLUDED"))?;
    let excluded: Vec<&str> = excluded.lines().collect();
    write_pack(&out, "frappe_app", files, &excluded, true)?;

    if std::env::var_os("CARGO_FEATURE_DESK_BUNDLE").is_some() {
        desk_bundle(&out)?;
    }
    Ok(())
}

fn read(path: &Path) -> Res<String> {
    println!("cargo:rerun-if-changed={}", path.display());
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()).into())
}

/// Value of a `<key>=<value>` line.
fn field<'a>(text: &'a str, key: &str) -> Res<&'a str> {
    text.lines()
        .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
        .ok_or_else(|| format!("no {key}= line").into())
}

/// The tag of the vendored data must equal the repo's `UPSTREAM.md`. A crate copied on its own (`cargo vendor`) does
/// not carry that file; there only `data/UPSTREAM` applies.
fn check_tag(krate: &Path, tag: &str) -> Res<()> {
    let path = krate.join("../../UPSTREAM.md");
    if !path.is_file() {
        return Ok(());
    }
    let text = read(&path)?;
    let pinned = text
        .lines()
        .find_map(|l| l.strip_prefix("| frappe | `")?.split('`').next())
        .ok_or("UPSTREAM.md without a frappe line")?;
    if pinned != tag {
        return Err(format!(
            "vendored data {tag}, UPSTREAM.md {pinned}: run scripts/vendor-upstream.sh"
        )
        .into());
    }
    Ok(())
}

/// Lines `<sha256>  <path>` (`sha256sum` format); the contents of every file are checked.
fn manifest(path: &Path, root: &Path, mtime: impl Fn(&str) -> Res<i64>) -> Res<Vec<Source>> {
    let mut files = Vec::new();
    for line in read(path)?.lines() {
        let (want, rel) = line
            .split_once("  ")
            .ok_or_else(|| format!("{}: broken line {line:?}", path.display()))?;
        let file = root.join(rel);
        let bytes = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let got: String = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if got != want {
            return Err(format!("{}: sha256 {got}, manifest {want}", file.display()).into());
        }
        files.push(Source {
            path: rel.to_owned(),
            file,
            mtime: mtime(rel)?,
        });
    }
    Ok(files)
}

/// S5 prototype (final contents and provenance in S17): `KARAT_DESK_BUNDLE` = a directory with `assets/` (contents of
/// `sites/assets`), `MANIFEST.sha256`, and `MTIMES` (`<unix seconds>  <path>`; input for the nginx ETag), made by
/// `scripts/vendor-upstream.sh --desk-bundle`. `KARAT_DESK_BUNDLE_RAW=1` stores without gzip (measurement only).
fn desk_bundle(out: &Path) -> Res<()> {
    println!("cargo:rerun-if-env-changed=KARAT_DESK_BUNDLE");
    println!("cargo:rerun-if-env-changed=KARAT_DESK_BUNDLE_RAW");
    let dir = std::env::var_os("KARAT_DESK_BUNDLE")
        .map(PathBuf::from)
        .ok_or("feature desk-bundle needs KARAT_DESK_BUNDLE=<Desk bundle artifact directory>")?;
    let mtimes = read(&dir.join("MTIMES"))?;
    let mtimes: std::collections::HashMap<&str, &str> = mtimes
        .lines()
        .filter_map(|l| l.split_once("  "))
        .map(|(t, p)| (p, t))
        .collect();
    let files = manifest(&dir.join("MANIFEST.sha256"), &dir.join("assets"), |rel| {
        let t = mtimes
            .get(rel)
            .ok_or_else(|| format!("MTIMES without {rel}"))?;
        Ok(t.parse()?)
    })?;
    let gz = std::env::var_os("KARAT_DESK_BUNDLE_RAW").is_none_or(|v| v != "1");
    let stats = write_pack(out, "desk_bundle", files, &[], gz)?;
    println!(
        "cargo:warning=Desk bundle: {} files, {} raw bytes, {} stored bytes",
        stats.files, stats.raw, stats.stored
    );
    Ok(())
}
