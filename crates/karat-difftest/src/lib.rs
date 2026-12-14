//! Harness differential test Karat terhadap oracle Frappe (SPEC "Strategi testing").
//!
//! Setiap skenario YAML (`scenarios/`) dijalankan di dua sisi: oracle dan Karat (atau
//! oracle dua kali pada mode self-check). Respons dan isi tabel dibandingkan setelah
//! normalisasi. Format skenario, normalisasi, dan cara menjalankan: `docs/difftest.md`.

pub mod cmd_db;
pub mod db;
pub mod dbdiff;
pub mod diff;
pub mod encode;
pub mod fsdiff;
pub mod fsrestore;
#[path = "gen.rs"]
pub mod generator;
pub mod guard;
pub mod http;
pub mod ignore;
pub mod jobs_karat;
pub mod listdir;
pub mod logattr;
pub mod multipart;
pub mod normalize;
pub mod oracle_jobs;
pub mod parallel;
pub mod path;
pub mod property;
pub mod property_password;
pub mod report;
pub mod runner;
pub mod scenario;
pub mod schema;
pub mod sio;
pub mod suite;
pub mod template;
pub mod timeutil;

pub use scenario::{LoadError, Loaded, Scenario, Step, load_all};
