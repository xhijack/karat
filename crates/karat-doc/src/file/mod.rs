//! File controller `Ported` (`frappe/core/doctype/file/file.py`, M4-D9, M4-D18, S10) and the helpers of
//! `frappe/core/doctype/file/utils.py`.
//!
//! - [`FileController`] claims all events except `before_rename`/`after_rename` (folder rename, D-4 M7): the
//!   manifest records `__init__` (`self.content = self.get("content") or b""`,
//!   `self.decode = self.get("decode", False)`), so every event counts as having a hook (ADR 0004 variant D+);
//!   `__init__` is ported by [`ops::init_state`].
//! - Python state in instance attributes (`content`, `_content`, `decode`, `flags.new_file`,
//!   `flags.original_content`, `flags.original_path`, ...) is carried by [`FileFlags`] in `DocState.flags.file`,
//!   because `content` can be `bytes`, which cannot be stored in a `Document`.
//! - `on_rollback` (328-360) is registered as `AfterRollback::Fs` at the point where its flag is formed: a new file
//!   (`FsUndo::Remove`), a rewrite in place (`FsUndo::Restore`), a public/private move (`FsUndo::Move`).

pub mod attach;
pub mod content;
pub mod image;
pub mod mime;
pub mod ops;
pub mod pdf;
pub mod perm;
pub mod private;
pub mod store;
pub mod zip;

use crate::DocState;
use crate::controller::{DocController, Event};
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult};
use serde_json::Value as Json;
use std::path::PathBuf;
use std::sync::Arc;

pub use content::FileContent;
pub use store::SiteFiles;

/// Instance attributes of `File` that are not fields (see the module documentation).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileFlags {
    /// `__init__` has already run for this document.
    pub init: bool,
    /// `self.content` (None = `b""`), until the first `get_content` reads it and it moves to `source`.
    pub content: Option<FileContent>,
    /// `self.content` that has already been read, shared with `loaded` without a copy.
    pub source: Option<Arc<FileContent>>,
    /// `self.decode`.
    pub decode: bool,
    /// `self._content`.
    pub loaded: Option<Arc<FileContent>>,
    /// `flags.new_file`.
    pub new_file: bool,
    /// `flags.original_content`.
    pub original_content: Option<Arc<FileContent>>,
    /// `flags.original_path` (`old`, `new`).
    pub original_path: Option<(PathBuf, PathBuf)>,
    /// `flags.copy_from_existing_file` (`create_attachment_copy`).
    pub copy_from_existing_file: bool,
    /// `flags.ignore_duplicate_entry_error`.
    pub ignore_duplicate_entry_error: bool,
    /// `flags.skip_file_size_check`.
    pub skip_file_size_check: bool,
}

/// `File` controller (see the module documentation).
#[derive(Debug, Default, Clone, Copy)]
pub struct FileController;

/// All events except rename.
pub const EVENTS: &[Event] = &[
    Event::BeforeInsert,
    Event::BeforeNaming,
    Event::Autoname,
    Event::BeforeValidate,
    Event::Validate,
    Event::BeforeSave,
    Event::BeforeSubmit,
    Event::BeforeCancel,
    Event::BeforeUpdateAfterSubmit,
    Event::AfterInsert,
    Event::OnUpdate,
    Event::OnSubmit,
    Event::OnCancel,
    Event::OnUpdateAfterSubmit,
    Event::OnChange,
    Event::OnTrash,
    Event::AfterDelete,
    Event::BeforeDiscard,
    Event::OnDiscard,
    Event::BeforeChange,
    Event::Onload,
];

/// Methods of the class `File` decorated with `@frappe.whitelist()` (`whitelisted` in the manifest) that are
/// ported: run by `run_doc_method` (`karat_doc::ops::run_method_on`).
pub const METHODS: &[(&str, crate::controller::DocMethod)] =
    &[("optimize_file", ops::optimize_file)];

impl DocController for FileController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    fn methods(&self) -> &'static [(&'static str, crate::controller::DocMethod)] {
        METHODS
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            ops::init_state(st);
            match ev {
                Event::BeforeInsert => ops::before_insert(ctx, st).await?,
                Event::Autoname => ops::autoname(st)?,
                Event::BeforeValidate => ops::validate_attachment_change(ctx, st).await?,
                Event::Validate => ops::validate(ctx, st).await?,
                Event::AfterInsert => ops::after_insert(ctx, st).await?,
                Event::OnTrash => ops::on_trash(ctx, st).await?,
                Event::BeforeRename | Event::AfterRename => {
                    return Err(FrappeError::internal(format!(
                        "FileController does not claim {}",
                        ev.as_str()
                    )));
                }
                // No body in `File` (only `__init__`).
                _ => {}
            }
            Ok(None)
        })
    }
}
