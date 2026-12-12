//! Controller File `Ported` (`frappe/core/doctype/file/file.py`, M4-D9, M4-D18, S10) dan helper
//! `frappe/core/doctype/file/utils.py`.
//!
//! - [`FileController`] mengklaim semua event kecuali `before_rename`/`after_rename` (rename folder, D-4 M7): manifest
//!   mencatat `__init__` (`self.content = self.get("content") or b""`, `self.decode = self.get("decode", False)`),
//!   sehingga setiap event dianggap ber-hook (ADR 0004 varian D+); `__init__` di-port oleh [`ops::init_state`].
//! - State Python di atribut instance (`content`, `_content`, `decode`, `flags.new_file`, `flags.original_content`,
//!   `flags.original_path`, ...) dibawa [`FileFlags`] di `DocState.flags.file`, karena `content` bisa berupa
//!   `bytes` yang tidak bisa disimpan di `Document`.
//! - `on_rollback` (328-360) didaftarkan sebagai `AfterRollback::Fs` pada titik flag-nya terbentuk: berkas baru
//!   (`FsUndo::Remove`), tulis ulang di tempat (`FsUndo::Restore`), pindah publik/privat (`FsUndo::Move`).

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

pub use content::FileContent;
pub use store::SiteFiles;

/// Atribut instance `File` yang bukan field (lihat dokumentasi modul).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileFlags {
    /// `__init__` sudah dijalankan untuk dokumen ini.
    pub init: bool,
    /// `self.content` (None = `b""`).
    pub content: Option<FileContent>,
    /// `self.decode`.
    pub decode: bool,
    /// `self._content`.
    pub loaded: Option<FileContent>,
    /// `flags.new_file`.
    pub new_file: bool,
    /// `flags.original_content`.
    pub original_content: Option<FileContent>,
    /// `flags.original_path` (`old`, `new`).
    pub original_path: Option<(PathBuf, PathBuf)>,
    /// `flags.copy_from_existing_file` (`create_attachment_copy`).
    pub copy_from_existing_file: bool,
    /// `flags.ignore_duplicate_entry_error`.
    pub ignore_duplicate_entry_error: bool,
    /// `flags.skip_file_size_check`.
    pub skip_file_size_check: bool,
}

/// Controller `File` (lihat dokumentasi modul).
#[derive(Debug, Default, Clone, Copy)]
pub struct FileController;

/// Semua event kecuali rename.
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

/// Method kelas `File` berdekorator `@frappe.whitelist()` (manifest `whitelisted`) yang di-port: dijalankan
/// `run_doc_method` (`karat_doc::ops::run_method_on`).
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
                Event::Autoname => ops::autoname(ctx, st).await?,
                Event::BeforeValidate => ops::validate_attachment_change(ctx, st).await?,
                Event::Validate => ops::validate(ctx, st).await?,
                Event::AfterInsert => ops::after_insert(ctx, st).await?,
                Event::OnTrash => ops::on_trash(ctx, st).await?,
                Event::BeforeRename | Event::AfterRename => {
                    return Err(FrappeError::internal(format!(
                        "FileController tidak mengklaim {}",
                        ev.as_str()
                    )));
                }
                // Tanpa badan di `File` (hanya `__init__`).
                _ => {}
            }
            Ok(None)
        })
    }
}
