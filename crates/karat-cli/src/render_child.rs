//! Entry point of the template child process (K-M6-94, [`karat_core::render`]) in every Karat binary, including project
//! binaries.

use crate::app::App;
use karat_core::render::syntax::SyntaxJob;
use karat_core::render::{CHILD_ARG, JobEntry, child_main};
use std::process::ExitCode;

/// Handles one template if [`karat_core::render::run`] started this process. Called before arguments, logs, and
/// the registry are set up, so that the child opens nothing but app files.
pub(crate) fn run(apps: &[&'static dyn App]) -> Option<ExitCode> {
    let mut args = std::env::args_os().skip(1);
    if args.next()? != CHILD_ARG {
        return None;
    }
    // Through stderr to the server log (K-M6-96); template text only gets into the log if the message itself quotes it.
    let log = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_max_level(tracing::Level::ERROR)
        .with_ansi(false)
        .without_time();
    let _ = log.try_init();
    let embedded = apps.iter().map(|a| (a.name().to_owned(), a.files()));
    let files = |root| karat_http::layered_apps(root, embedded.collect());
    let jobs: [&[JobEntry]; 2] = [
        &[JobEntry::of::<SyntaxJob>()],
        karat_desk::print::RENDER_JOBS,
    ];
    Some(child_main(args, files, &jobs.concat()))
}
