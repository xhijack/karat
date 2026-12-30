//! App patch types and the `patches.txt` parser (`frappe/modules/patch_handler.py`, M6-D13; docs/m6/interfaces.md
//! section 8). The app manifest holds the patch functions (`karat_sdk::app::AppDef::patches`); the runner (`run_all`)
//! is in `karat_cli::migrate::patches`.

use crate::pyrepr::py_repr_str;
use crate::pystr::{is_py_space, py_strip, splitlines};
use crate::{BoxFuture, Ctx, FrappeResult};
use std::collections::HashSet;

/// `patch_handler.py:PatchType`: section of `patches.txt`. A file without sections is entirely `PreModelSync`
/// (`get_patches_from_app`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchPhase {
    PreModelSync,
    PostModelSync,
}

impl PatchPhase {
    /// `PatchType.value`: the section name in `patches.txt`.
    pub fn section(self) -> &'static str {
        match self {
            PatchPhase::PreModelSync => "pre_model_sync",
            PatchPhase::PostModelSync => "post_model_sync",
        }
    }
}

/// `<patch module>.execute()`.
pub type PatchFn = for<'a> fn(&'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>>;

/// One line of `patches.txt` that has a Rust implementation.
#[derive(Clone)]
pub struct PatchDef {
    /// The line of `patches.txt` as is, including arguments after the path (`app.patches.v1.x #2`): the key of
    /// `Patch Log`.
    pub name: &'static str,
    pub phase: PatchPhase,
    /// One-line summary for the output of `karat migrate`.
    pub doc: &'static str,
    pub run: PatchFn,
}

impl std::fmt::Debug for PatchDef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PatchDef")
            .field("name", &self.name)
            .field("phase", &self.phase)
            .finish_non_exhaustive()
    }
}

/// One patch of `patches.txt`: the key of `Patch Log` (`patch`) and its phase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchLine {
    /// The trimmed line, including arguments after the path (`app.patches.v1.x #2`), `execute:`, and `finally:`.
    pub line: String,
    pub phase: PatchPhase,
}

/// A `patches.txt` that upstream rejects. The text equals that of `configparser` (the file name is always
/// `patches.txt`) or of `frappe.throw` in `parse_as_configfile`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PatchError {
    /// `configparser.DuplicateSectionError`.
    #[error("While reading from 'patches.txt' [line {line:>2}]: section {} already exists", py_repr_str(.section))]
    DuplicateSection { section: String, line: usize },
    /// `configparser.DuplicateOptionError`: the same line twice in one section.
    #[error(
        "While reading from 'patches.txt' [line {line:>2}]: option {} in section {} already exists",
        py_repr_str(.option),
        py_repr_str(.section)
    )]
    DuplicateOption {
        section: String,
        option: String,
        line: usize,
    },
    /// `configparser.MultilineContinuationError`: a line that is indented further than the previous patch.
    #[error(
        "Key without value continued with an indented line.\nfile: 'patches.txt', line: {line}\n{}",
        py_repr_str(.text)
    )]
    Continuation { line: usize, text: String },
    /// `frappe.throw(_("Patch type {} not found in patches.txt"))`.
    #[error("Patch type PatchType.{} not found in patches.txt", .phase.section())]
    MissingSection { phase: PatchPhase },
}

/// `get_patches_from_app` for `pre_model_sync` and then `post_model_sync`, the order of
/// `migrate.py:run_schema_updates`.
///
/// Replicates `ConfigParser(allow_no_value=True, delimiters="\n")` with `optionxform = str` (`parse_as_configfile`):
/// lines are split with universal newlines, only `#`/`;` at the start of a line is a comment, `[DEFAULT]` is appended
/// to every section, other sections are ignored. Lines before the first section (`MissingSectionHeaderError`) make the
/// whole file read as the old format (`frappe.get_file_items`), all of it `pre_model_sync`; in that format `[section]`
/// is a patch name.
///
/// Unlike upstream, a missing section is rejected before any patch runs: upstream only raises when that phase
/// starts.
pub fn parse_patches_txt(text: &str) -> Result<Vec<PatchLine>, PatchError> {
    let Some(config) = parse_sections(text)? else {
        return Ok(file_items(text)
            .into_iter()
            .map(|line| PatchLine {
                line,
                phase: PatchPhase::PreModelSync,
            })
            .collect());
    };
    if config.sections.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for phase in [PatchPhase::PreModelSync, PatchPhase::PostModelSync] {
        let Some((_, own)) = config.sections.iter().find(|(n, _)| *n == phase.section()) else {
            return Err(PatchError::MissingSection { phase });
        };
        // `RawConfigParser.options`: the keys of the section, then the `[DEFAULT]` keys that are not there yet.
        let defaults = config.defaults.iter().filter(|d| !own.contains(d));
        out.extend(own.iter().chain(defaults).map(|line| PatchLine {
            line: (*line).to_owned(),
            phase,
        }));
    }
    Ok(out)
}

/// `frappe.get_file_items` over the file content trimmed by `frappe.utils.strip`. The `#` prefix is checked before a
/// line is trimmed, so an indented ` # x` still counts as a patch, like upstream.
fn file_items(text: &str) -> Vec<String> {
    let text = text.replace(['\u{feff}', '\u{200b}'], "");
    splitlines(py_strip(&text))
        .into_iter()
        .filter(|l| !l.starts_with('#'))
        .map(py_strip)
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Content of the `ConfigParser`: sections in file order, and `[DEFAULT]`.
struct Config<'a> {
    sections: Vec<(&'a str, Vec<&'a str>)>,
    defaults: Vec<&'a str>,
}

const DEFAULT_SECTION: &str = "DEFAULT";

/// `RawConfigParser._read` (Python 3.14.8) for values that are always `None`. `Ok(None)` = `MissingSectionHeaderError`.
fn parse_sections(text: &str) -> Result<Option<Config<'_>>, PatchError> {
    let mut config = Config {
        sections: Vec::new(),
        defaults: Vec::new(),
    };
    let mut current: Option<&str> = None;
    let mut has_option = false;
    let mut indent_level = 0;
    let mut seen: HashSet<(&str, &str)> = HashSet::new();
    for (i, (raw, terminated)) in universal_lines(text).into_iter().enumerate() {
        let line = i + 1;
        let clean = py_strip(raw);
        if clean.is_empty() || clean.starts_with(['#', ';']) {
            continue;
        }
        let indent = raw.chars().take_while(|c| is_py_space(*c)).count();
        if current.is_some() && has_option && indent > indent_level {
            let newline = if terminated { "\n" } else { "" };
            return Err(PatchError::Continuation {
                line,
                text: format!("{raw}{newline}"),
            });
        }
        indent_level = indent;
        if let Some(section) = section_header(clean) {
            if section != DEFAULT_SECTION {
                if config.sections.iter().any(|(n, _)| *n == section) {
                    return Err(PatchError::DuplicateSection {
                        section: section.to_owned(),
                        line,
                    });
                }
                config.sections.push((section, Vec::new()));
            }
            current = Some(section);
            has_option = false;
            continue;
        }
        let Some(section) = current else {
            return Ok(None);
        };
        if !seen.insert((section, clean)) {
            return Err(PatchError::DuplicateOption {
                section: section.to_owned(),
                option: clean.to_owned(),
                line,
            });
        }
        has_option = true;
        // The section being filled is always the last one: duplicate sections are already rejected above.
        match config.sections.last_mut() {
            Some((name, lines)) if *name == section => lines.push(clean),
            _ => config.defaults.push(clean),
        }
    }
    Ok(Some(config))
}

/// `RawConfigParser.SECTCRE.match`: `\[(?P<header>.+)\]`, so up to the last `]`, and the text after it is ignored.
fn section_header(clean: &str) -> Option<&str> {
    let rest = clean.strip_prefix('[')?;
    let end = rest.rfind(']').filter(|end| *end > 0)?;
    rest.get(..end)
}

/// Lines of a Python text file (`newline=None`: `\n`, `\r`, `\r\n`), each with a flag that the line has a terminator.
fn universal_lines(text: &str) -> Vec<(&str, bool)> {
    let mut out = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let Some(at) = rest.find(['\n', '\r']) else {
            out.push((rest, false));
            break;
        };
        let (line, tail) = rest.split_at(at);
        out.push((line, true));
        rest = tail
            .strip_prefix("\r\n")
            .or_else(|| tail.get(1..))
            .unwrap_or_default();
    }
    out
}
