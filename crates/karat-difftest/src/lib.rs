//! Harness differential test Karat terhadap oracle Frappe (SPEC "Strategi testing").
//!
//! Setiap skenario YAML (`scenarios/`) dijalankan di dua sisi: oracle dan Karat (atau
//! oracle dua kali pada mode self-check). Respons dan isi tabel dibandingkan setelah
//! normalisasi. Format skenario, normalisasi, dan cara menjalankan: `docs/difftest.md`.

pub mod db;
pub mod diff;
pub mod encode;
pub mod http;
pub mod normalize;
pub mod path;
pub mod report;
pub mod runner;
pub mod scenario;
pub mod template;
pub mod timeutil;

// M2-D15: dependency diresolusi sekali di tahap S3 (Cargo.lock bersama); dipakai `property.rs` tahap S10, yang
// menghapus baris ini.
use proptest as _;

pub use scenario::{LoadError, Loaded, Scenario, Step, load_all};
