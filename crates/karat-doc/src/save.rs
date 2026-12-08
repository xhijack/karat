//! Nama lama untuk `Document.insert`/`Document.save` (M1/M2). Sejak tahap S1 M3 orkestrasinya ada di
//! [`crate::lifecycle`]; modul ini hanya mengekspor ulang supaya pemanggil lama (`karat-desk` `savedocs`, Version,
//! uji) tidak berubah. Pemanggil baru memakai `karat_doc::lifecycle`.

pub use crate::lifecycle::{insert, save};
