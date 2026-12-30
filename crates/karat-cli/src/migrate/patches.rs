//! Patch runner (`frappe/modules/patch_handler.py`, FR-SDK-5, FR-CLI-3).
//!
//! Only patches of Rust apps can run ([`PatchFn`]). Of the patches of Python apps (`frappe`, `karat_fixtures`) only the
//! names are read: one that is not in Patch Log yet stops the migrate before any change
//! ([`super::preflight`], S-CLI-02).
//!
//! Not replicated: `execute:` and `finally:`, Python lines that `karat_cli::app` rejects at start in the `patches.txt`
//! of a Rust app. Upstream itself fails on every `finally:` line (`execute_patch` looks for the module
//! `finally:<path>`).

use super::MigrateError;
use super::finally::{CatchUnwind, close_nested};
use super::output::Output;
use karat_core::cache::CacheKind;
use karat_core::json::py_float_repr;
use karat_core::patch::{PatchFn, PatchPhase, parse_patches_txt};
use karat_core::{AppFiles, Ctx, FrappeError, FrappeResult, Value};
use karat_doc::DocState;
use karat_sdk::app::AppSet;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

/// One `patches.txt` line of an installed app.
#[derive(Clone)]
pub struct Patch {
    pub line: String,
    pub phase: PatchPhase,
    /// Docstring of the patch function.
    pub doc: &'static str,
    /// `None`: patch Python.
    pub run: Option<PatchFn>,
}

impl std::fmt::Debug for Patch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Patch")
            .field("line", &self.line)
            .field("phase", &self.phase)
            .field("rust", &self.run.is_some())
            .finish()
    }
}

/// `get_patches_from_app(app)`.
#[derive(Debug, Clone)]
pub struct AppPatches {
    pub app: String,
    pub patches: Vec<Patch>,
}

/// `get_all_patches()`: the patches of every app in `installed_apps` order. Rust apps use `AppDef::patches`, which was
/// matched with their `patches.txt` at start; Python apps read `patches.txt` in their source, and a missing file
/// means no patches.
pub fn collect(
    files: &AppFiles,
    rust: &AppSet,
    installed: &[String],
) -> Result<Vec<AppPatches>, MigrateError> {
    installed
        .iter()
        .map(|app| {
            let patches = match rust.get(app) {
                Some(def) => def
                    .patches
                    .iter()
                    .map(|p| Patch {
                        line: p.name.to_owned(),
                        phase: p.phase,
                        doc: p.doc,
                        run: Some(p.run),
                    })
                    .collect(),
                None => {
                    let text = files.read_to_string(app, "patches.txt")?;
                    parse_patches_txt(text.as_deref().unwrap_or_default())
                        .map_err(|source| MigrateError::PatchesTxt {
                            app: app.clone(),
                            source,
                        })?
                        .into_iter()
                        .map(|p| Patch {
                            line: p.line,
                            phase: p.phase,
                            doc: "",
                            run: None,
                        })
                        .collect()
                }
            };
            Ok(AppPatches {
                app: app.clone(),
                patches,
            })
        })
        .collect()
}

/// `set(frappe.get_all("Patch Log", filters={"skipped": 0}, pluck="patch"))`.
pub async fn recorded(ctx: &mut Ctx) -> FrappeResult<HashSet<String>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `patch` from `tabPatch Log` where `skipped` = 0",
        &[],
    )
    .await?;
    Ok(recorded_names(&rows))
}

pub(super) fn recorded_names(rows: &[karat_db::Row]) -> HashSet<String> {
    rows.iter()
        .filter_map(|r| r.get("patch").and_then(Value::as_str))
        .map(str::to_owned)
        .collect()
}

/// `patchmodule.replace("finally:", "")`: Patch Log stores the name without the marker.
pub(super) fn log_name(line: &str) -> String {
    line.replace("finally:", "")
}

/// `executed(patchmodule)`: a lookup in the DB, so it follows the column collation, unlike [`recorded`].
pub(super) async fn is_executed(ctx: &mut Ctx, line: &str) -> FrappeResult<bool> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `name` from `tabPatch Log` where `patch` = ? and `skipped` = 0 limit 1",
        &[Value::Str(log_name(line))],
    )
    .await?;
    Ok(!rows.is_empty())
}

/// Options of [`run_all`].
#[derive(Debug, Clone, Copy)]
pub struct RunAll<'a> {
    pub phase: PatchPhase,
    pub skip_failing: bool,
    /// The `never_skip_patches` hooks of all installed apps.
    pub never_skip: &'a HashSet<String>,
    pub out: &'a Output,
}

/// `run_all(skip_failing, patch_type)`: runs the patches of this phase that are not recorded yet, in app order.
pub async fn run_all(ctx: &mut Ctx, apps: &[AppPatches], opts: RunAll<'_>) -> FrappeResult<()> {
    let executed = recorded(ctx).await?;
    let pending = apps
        .iter()
        .flat_map(|a| &a.patches)
        .filter(|p| p.phase == opts.phase && !executed.contains(&p.line));
    for patch in pending {
        run_patch(ctx, patch, opts).await?;
    }
    Ok(())
}

/// `run_all.run_patch`: an error stops the migrate, except with `--skip-failing` for patches that may be skipped.
async fn run_patch(ctx: &mut Ctx, patch: &Patch, opts: RunAll<'_>) -> FrappeResult<()> {
    let Err(err) = run_single(ctx, patch, opts.out).await else {
        return Ok(());
    };
    if !opts.skip_failing {
        return Err(err);
    }
    if should_never_skip(&patch.line, opts.never_skip) {
        opts.out.line(format!(
            "{}: failed: patch cannot be skipped: STOPPED",
            patch.line
        ));
        return Err(err);
    }
    opts.out.line("Failed to execute patch");
    log_skipped(ctx, &patch.line, &err, opts.out).await
}

/// `run_single(patchmodule)`: skips a patch that is already recorded (the same patch can be listed in two phases or two
/// apps).
async fn run_single(ctx: &mut Ctx, patch: &Patch, out: &Output) -> FrappeResult<()> {
    disable_developer_mode(ctx);
    if is_executed(ctx, &patch.line).await? {
        return Ok(());
    }
    execute_patch(ctx, patch, out).await
}

/// `conf.developer_mode = 0` (`run_single` 163-166), from the first patch until the migrate is done: controllers do not
/// write app files, which Karat answers with D-4. The `Site` of this process is shared, so only the one of `ctx` is
/// replaced ([`karat_db::with_config`]).
pub(super) fn disable_developer_mode(ctx: &mut Ctx) {
    const KEY: &str = "developer_mode";
    let site = &ctx.site;
    if !site.config.truthy(KEY) {
        return;
    }
    let mut config = site.config.clone();
    config.0.insert(KEY.to_owned(), 0.into());
    ctx.site = Arc::new(karat_db::with_config(site, config));
}

/// `execute_patch(patchmodule)`. After an error `in_patch` stays on until the next patch is done, as
/// upstream.
async fn execute_patch(ctx: &mut Ctx, patch: &Patch, out: &Output) -> FrappeResult<()> {
    patch_mode(ctx, true).await?;
    let Some(run) = patch.run else {
        return Err(super::preflight::python_patch(ctx, &patch.line));
    };
    let doc = match patch.doc {
        "" => String::new(),
        doc => format!("\n{}", indent(doc)),
    };
    out.line(format!(
        "Executing {} in {} ({}){doc}",
        patch.line,
        ctx.site.name,
        ctx.site.config.db_name().unwrap_or_default()
    ));
    let started = Instant::now();
    commit(ctx).await?;
    // `run` itself is also called inside the panic catcher.
    let depth = ctx.nested_depth();
    let ran = CatchUnwind(Box::pin(async { run(ctx).await })).await;
    close_nested(ctx, depth);
    let done = match ran {
        Ok(()) => log_executed(ctx, &patch.line).await,
        Err(e) => Err(e),
    };
    if let Err(err) = done {
        ctx.db.rollback_and_chain().await?;
        return Err(err);
    }
    commit(ctx).await?;
    let seconds = (started.elapsed().as_secs_f64() * 1000.0).round() / 1000.0;
    patch_mode(ctx, false).await?;
    out.line(format!("Success: Done in {}s", py_float_repr(seconds)));
    Ok(())
}

/// `_patch_mode(enable)`.
pub(super) async fn patch_mode(ctx: &mut Ctx, enable: bool) -> FrappeResult<()> {
    if enable {
        ctx.flags.in_patch = true;
    } else {
        leave_patch_mode(ctx);
    }
    commit(ctx).await
}

/// Turns off `in_patch` and drops this process's cache: meta loaded while that flag is on does not contain Custom
/// DocPerm (`model/meta.py:set_custom_permissions`), so the next steps must not use it.
pub(super) fn leave_patch_mode(ctx: &mut Ctx) {
    ctx.flags.in_patch = false;
    ctx.site.epochs.bump(CacheKind::All);
}

/// `frappe.db.commit()`: the after-commit queue runs at that moment.
pub(super) async fn commit(ctx: &mut Ctx) -> FrappeResult<()> {
    ctx.db.commit_and_chain().await?;
    ctx.flush_after_commit().await;
    Ok(())
}

/// `should_never_skip(patchmodule, never_skip)`: the whole name, or the path before the arguments
/// (`app.module.patch #2`). `execute:` lines only match as a whole.
pub fn should_never_skip(line: &str, never_skip: &HashSet<String>) -> bool {
    let line = log_name(line);
    if never_skip.contains(&line) {
        return true;
    }
    if line.starts_with("execute:") {
        return false;
    }
    line.split(karat_core::pystr::is_py_space)
        .find(|word| !word.is_empty())
        .is_some_and(|path| never_skip.contains(path))
}

/// `update_patch_log(patchmodule)`.
pub async fn log_executed(ctx: &mut Ctx, line: &str) -> FrappeResult<()> {
    insert_log(ctx, vec![("patch", Value::from(line))]).await
}

/// `update_patch_log(patchmodule, skipped=True)`: `skipped` = 1 with its error, which is also printed. The error text
/// is in Karat style instead of a Python traceback (DEV-37).
async fn log_skipped(
    ctx: &mut Ctx,
    line: &str,
    err: &FrappeError,
    out: &Output,
) -> FrappeResult<()> {
    let traceback = err.to_string();
    out.line(format!("{traceback}\n"));
    insert_log(
        ctx,
        vec![
            ("patch", Value::from(line)),
            ("skipped", Value::Int(1)),
            ("traceback", Value::Str(traceback)),
        ],
    )
    .await
}

async fn insert_log(ctx: &mut Ctx, values: Vec<(&str, Value)>) -> FrappeResult<()> {
    let values = values.into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
    let mut log = DocState::from_values(ctx, "Patch Log", values).await?;
    log.flags.ignore_permissions = true;
    karat_doc::lifecycle::insert(ctx, &mut log).await
}

/// `textwrap.indent(doc, "\t")`: lines with only spaces get no prefix.
fn indent(doc: &str) -> String {
    let line = |l: &str| {
        if l.trim().is_empty() {
            l.to_owned()
        } else {
            format!("\t{l}")
        }
    };
    doc.split('\n').map(line).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn set(names: &[&str]) -> HashSet<String> {
        names.iter().map(|n| (*n).to_owned()).collect()
    }

    /// The four branches of `patch_handler.py:should_never_skip`.
    #[test]
    fn never_skip_matches_whole_or_by_path() {
        let hook = set(&["app.patches.a", "app.patches.b #2", "execute:x = 1"]);
        for line in [
            "app.patches.a",
            "app.patches.a #2",
            "app.patches.a\t2026-01-01",
            "finally:app.patches.a",
            "finally:app.patches.a #3",
            "app.patches.b #2",
            "execute:x = 1",
            "finally:execute:x = 1",
        ] {
            assert!(should_never_skip(line, &hook), "{line}");
        }
        for line in [
            "app.patches.b",
            "app.patches.b #3",
            "app.patches.aa",
            "app.patches",
        ] {
            assert!(!should_never_skip(line, &hook), "{line}");
        }
        // `execute:` never matches through its first word.
        assert!(!should_never_skip("execute:x = 2", &set(&["execute:x"])));
        assert!(!should_never_skip(
            "finally:execute:x = 2",
            &set(&["execute:x"])
        ));
    }

    #[test]
    fn docstring_indented_by_one_tab() {
        assert_eq!(indent("Fill the new column."), "\tFill the new column.");
        assert_eq!(indent("a\n\n  b\n"), "\ta\n\n\t  b\n");
    }
}
