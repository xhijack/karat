//! Old name for `Document.insert`/`Document.save` (M1/M2). Since stage S1 of M3 the orchestration is in
//! [`crate::lifecycle`]; this module only re-exports it so that old callers (`karat-desk` `savedocs`, Version,
//! tests) do not change. New callers use `karat_doc::lifecycle`.

pub use crate::lifecycle::{insert, save};
