//! Meta loader errors and their mapping to Frappe exceptions.

use karat_core::{ExcType, FrappeError};

#[derive(Debug, thiserror::Error)]
pub enum MetaError {
    /// `Document.load_from_db`: `frappe.throw(_("{0} {1} not found"), DoesNotExistError)`.
    #[error("{doctype} {name} not found")]
    NotFound { doctype: String, name: String },
    /// `modules/utils.py:get_module_app`: `Module {} not found` (DoesNotExistError).
    #[error("Module {0} not found")]
    ModuleNotFound(String),
    /// `load_doctype_module` failed to import the DocType's Python module (ImportError, 500).
    #[error(
        "Module import failed for {doctype}, the DocType you're trying to open might be deleted.\nError: No module named '{module}'"
    )]
    ModuleImport { doctype: String, module: String },
    /// `json.loads` on a meta attribute (`field_order`, `links_order`, ...) or on user settings data.
    #[error("{0}")]
    Json(String),
    /// `model/utils/__init__.py:render_include`: the include path leaves the app.
    #[error("Security Error: The Path provided is not safe.")]
    UnsafeInclude,
    /// `render_include`: `{% include` without a path that matches the pattern (InvalidIncludePath).
    #[error("{0}")]
    InvalidIncludePath(String),
    /// D-4: a branch that Karat M1 has not ported yet (`Karat M1: <feature>`).
    #[error("Karat M1: {0}")]
    Unsupported(String),
    /// Other Python exceptions visible from outside (TypeError, AttributeError, ValueError).
    #[error("{message}")]
    Py { exc: ExcType, message: String },
    #[error(transparent)]
    Db(#[from] karat_db::DbError),
    #[error(transparent)]
    Apps(#[from] karat_core::apps::AppFilesError),
    #[error(transparent)]
    Hooks(#[from] karat_sdk::hooks::SiteHooksError),
    #[error(transparent)]
    Frappe(#[from] FrappeError),
}

impl From<crate::sort::BadFieldOrder> for MetaError {
    fn from(e: crate::sort::BadFieldOrder) -> Self {
        MetaError::Json(e.0.to_string())
    }
}

impl From<MetaError> for FrappeError {
    fn from(e: MetaError) -> Self {
        match e {
            // `Document.load_from_db`: `DoesNotExistError(doctype=self.doctype)`; for meta: `"DocType"`
            // (used by `handle_does_not_exist_error`).
            MetaError::NotFound { ref doctype, .. } => {
                let doctype = doctype.clone();
                FrappeError::throw(ExcType::DoesNotExistError, e.to_string()).with_doctype(doctype)
            }
            MetaError::ModuleNotFound(_) => {
                FrappeError::throw(ExcType::DoesNotExistError, e.to_string())
            }
            MetaError::ModuleImport { .. } => FrappeError::internal(e),
            MetaError::Json(msg) => FrappeError::new(ExcType::JSONDecodeError, msg),
            MetaError::UnsafeInclude => FrappeError::throw(ExcType::ValidationError, e.to_string()),
            MetaError::InvalidIncludePath(msg) => FrappeError::new(ExcType::ValidationError, msg),
            MetaError::Unsupported(feature) => FrappeError::not_implemented(feature),
            MetaError::Py { exc, message } => FrappeError::new(exc, message),
            MetaError::Db(db) => db.into(),
            MetaError::Apps(err) => FrappeError::internal(err),
            MetaError::Hooks(h) => h.into(),
            MetaError::Frappe(f) => f,
        }
    }
}
