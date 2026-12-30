//! Differential test harness of Karat against the Frappe oracle (SPEC "Strategi testing").
//!
//! Every YAML scenario (`scenarios/`) runs on two sides: the oracle and Karat (or the
//! oracle twice in self-check mode). Responses and table contents are compared after
//! normalization. Scenario format, normalization, and how to run it: `docs/difftest.md`.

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
pub mod mime_norm;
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
pub mod smtp_sink;
pub mod suite;
pub mod template;
pub mod timeutil;

pub use scenario::{LoadError, Loaded, Scenario, Step, load_all};
