//! Generator of a [`crate::Pack`] for `build.rs`: the file tree of an app ([`embed`]); this crate's own `build.rs` also
//! uses it (through `#[path]`) for the `frappe/` package and the Desk bundle.
//!
//! Output `<OUT_DIR>/<name>.rs` (an expression, read by `include_pack!`) and `<OUT_DIR>/<name>.bin` (file contents
//! in order). A file is stored as one gzip member when that saves at least 10 %, otherwise as it is.

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use md5::{Digest, Md5};
use std::fmt::Write as _;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// File that goes into the package.
#[derive(Debug, Clone)]
pub struct Source {
    /// Path inside the package, relative to the root, separator `/`.
    pub path: String,
    /// Location on disk.
    pub file: PathBuf,
    /// Recorded modification time (Unix seconds).
    pub mtime: i64,
}

/// Size of the written package.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    pub files: usize,
    /// Number of bytes of the original contents.
    pub raw: u64,
    /// Number of stored bytes.
    pub stored: u64,
}

fn at(path: &Path, e: &io::Error) -> io::Error {
    io::Error::new(e.kind(), format!("{}: {e}", path.display()))
}

/// Embed the tree `dir` (relative to `CARGO_MANIFEST_DIR`, layout of an app's Python package: root =
/// `frappe.get_app_path(<app>)`) as `<OUT_DIR>/app_files.rs`. Called from the app's `build.rs`; in the app code:
/// `include_pack!(pub static FILES = "app_files.rs");`.
///
/// All files are included except names that start with a dot, `__pycache__`, `node_modules`, `*.pyc`, and `*.map`.
/// Symlinks are rejected so that contents outside the tree are not embedded.
pub fn embed(dir: &str) -> io::Result<Stats> {
    let var = |k: &str| {
        std::env::var_os(k)
            .map(PathBuf::from)
            .ok_or_else(|| io::Error::other(format!("{k} is not set (called outside build.rs?)")))
    };
    let root = var("CARGO_MANIFEST_DIR")?.join(dir);
    println!("cargo:rerun-if-changed={}", root.display());
    let mut files = Vec::new();
    walk(&root, "", &mut files)?;
    if files.is_empty() {
        return Err(io::Error::other(format!(
            "{}: no files to embed",
            root.display()
        )));
    }
    write_pack(&var("OUT_DIR")?, "app_files", files, &[], true)
}

/// Entry names that [`embed`] never embeds.
fn skipped(name: &str) -> bool {
    name.starts_with('.')
        || matches!(name, "__pycache__" | "node_modules")
        || name.ends_with(".pyc")
        || name.ends_with(".map")
}

fn walk(dir: &Path, prefix: &str, out: &mut Vec<Source>) -> io::Result<()> {
    for entry in std::fs::read_dir(dir).map_err(|e| at(dir, &e))? {
        let entry = entry.map_err(|e| at(dir, &e))?;
        let file = entry.path();
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| io::Error::other(format!("{}: file name is not UTF-8", file.display())))?;
        if skipped(&name) {
            continue;
        }
        let meta = std::fs::symlink_metadata(&file).map_err(|e| at(&file, &e))?;
        let path = format!("{prefix}{name}");
        if meta.is_symlink() {
            return Err(io::Error::other(format!(
                "{}: symlinks must not be embedded",
                file.display()
            )));
        }
        if meta.is_dir() {
            walk(&file, &format!("{path}/"), out)?;
        } else {
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .and_then(|d| i64::try_from(d.as_secs()).ok())
                .unwrap_or_default();
            out.push(Source { path, file, mtime });
        }
    }
    Ok(())
}

/// Write `<out_dir>/<name>.rs` and `<out_dir>/<name>.bin`. `excluded`: paths that exist in the source tree but are not
/// carried ([`crate::Pack::excluded`]). `gz = false` stores all files as they are.
pub fn write_pack(
    out_dir: &Path,
    name: &str,
    mut files: Vec<Source>,
    excluded: &[&str],
    gz: bool,
) -> io::Result<Stats> {
    files.sort_by(|a, b| a.path.cmp(&b.path));
    if let Some(w) = files.windows(2).find(|w| w[0].path == w[1].path) {
        return Err(io::Error::other(format!("duplicate path: {}", w[0].path)));
    }
    if let Some(f) = files.iter().find(|f| excluded.contains(&f.path.as_str())) {
        return Err(io::Error::other(format!(
            "{} is excluded but is in the file list",
            f.path
        )));
    }
    let bin_path = out_dir.join(format!("{name}.bin"));
    let mut bin =
        io::BufWriter::new(std::fs::File::create(&bin_path).map_err(|e| at(&bin_path, &e))?);
    let mut stats = Stats::default();
    let (mut entries, mut spans) = (String::new(), String::new());
    for f in &files {
        let raw = std::fs::read(&f.file).map_err(|e| at(&f.file, &e))?;
        let packed = if gz { compress(&raw)? } else { None };
        let stored = packed.as_deref().unwrap_or(&raw);
        let _ = writeln!(
            entries,
            "E {{ path: {:?}, size: {}, mtime: {}, md5: {:?}, gz: {} }},",
            f.path,
            raw.len(),
            f.mtime,
            <[u8; 16]>::from(Md5::digest(&raw)),
            packed.is_some(),
        );
        let _ = write!(spans, "({}, {}),", stats.stored, stored.len());
        bin.write_all(stored).map_err(|e| at(&bin_path, &e))?;
        stats.files += 1;
        stats.raw += raw.len() as u64;
        stats.stored += stored.len() as u64;
    }
    bin.flush().map_err(|e| at(&bin_path, &e))?;
    let n = files.len();
    let text = format!(
        "{{\nstatic ENTRIES: [E; {n}] = [\n{entries}];\nstatic SPANS: [(usize, usize); {n}] = [{spans}];\n\
         static DATA: &[u8] = include_bytes!({bin_path:?});\nP::from_parts(&ENTRIES, &SPANS, DATA, &{excluded:?})\n}}\n"
    );
    let rs_path = out_dir.join(format!("{name}.rs"));
    std::fs::write(&rs_path, text).map_err(|e| at(&rs_path, &e))?;
    Ok(stats)
}

/// One gzip member (header mtime 0, so the output only depends on the contents), or `None` when it saves < 10 %.
/// The result is decompressed again and compared so that `Pack::read` never meets a broken member.
pub fn compress(raw: &[u8]) -> io::Result<Option<Vec<u8>>> {
    let mut enc = GzEncoder::new(Vec::new(), Compression::best());
    enc.write_all(raw)?;
    let packed = enc.finish()?;
    if packed.len().saturating_mul(10) > raw.len().saturating_mul(9) {
        return Ok(None);
    }
    let mut back = Vec::with_capacity(raw.len());
    GzDecoder::new(packed.as_slice()).read_to_end(&mut back)?;
    if back != raw {
        return Err(io::Error::other("the gzip output does not round-trip"));
    }
    Ok(Some(packed))
}
