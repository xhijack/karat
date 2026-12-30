//! Upstream data embedded in the binary (FR-CLI-15, M6-D8), a leaf crate without dependencies on Karat crates.
//!
//! - [`frappe_app`]: the Python package `frappe/` at the pinned tag (`UPSTREAM.md`), verbatim bytes from `data/`
//!   (vendored by `scripts/vendor-upstream.sh`, checked against `data/MANIFEST.sha256` at build time). `.py` files are
//!   only read (`karat_http::pymodule`, `__version__`), never run.
//! - `desk_bundle` (feature `desk-bundle`, not a default): the contents of `sites/assets` from the artifact
//!   `KARAT_DESK_BUNDLE`.
//! - [`build`]: generator of the embedded tree for the `build.rs` of Rust apps, with the same [`Pack`] type.
//!
//! License of the vendored data: `data/LICENSE` (Frappe, MIT) and `THIRD_PARTY_NOTICES.md`.

pub mod build;
mod pack;

pub use pack::{Entry, Pack, gunzip};

/// Declares a `static` [`Pack`] from the output of [`build`] in the `OUT_DIR` of the calling crate:
/// `include_pack!(pub static FILES = "app_files.rs");`.
#[macro_export]
macro_rules! include_pack {
    ($(#[$meta:meta])* $vis:vis static $name:ident = $file:literal) => {
        $(#[$meta])*
        $vis static $name: $crate::Pack = {
            #[allow(unused_imports)]
            use $crate::{Entry as E, Pack as P};
            include!(concat!(env!("OUT_DIR"), "/", $file))
        };
    };
}

include_pack!(static FRAPPE_APP = "frappe_app.rs");

#[cfg(feature = "desk-bundle")]
include_pack!(static DESK_BUNDLE = "desk_bundle.rs");

/// Python package `frappe/` (root = `frappe.get_app_path("frappe")`).
pub fn frappe_app() -> &'static Pack {
    &FRAPPE_APP
}

/// MD5 of `bytes`, lower-case hex: `frappe/modules/import_file.py:calculate_hash` (`migration_hash`).
pub fn md5_hex(bytes: &[u8]) -> String {
    use md5::Digest;
    pack::hex(&md5::Md5::digest(bytes))
}

/// Upstream tag of the vendored data (`data/UPSTREAM`), equal to this repo's `UPSTREAM.md` (checked at build time).
pub fn upstream_tag() -> &'static str {
    env!("KARAT_UPSTREAM_TAG")
}

/// Desk bundle (root = `sites/assets`).
#[cfg(feature = "desk-bundle")]
pub fn desk_bundle() -> &'static Pack {
    &DESK_BUNDLE
}

/// This binary carries the Desk bundle.
pub fn has_desk_bundle() -> bool {
    cfg!(feature = "desk-bundle")
}
