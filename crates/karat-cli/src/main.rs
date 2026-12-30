//! The `karat` binary: without extra Rust apps ([`karat_cli::app::run_apps`]; the CLI logic is in the library
//! `karat_cli`, M5 S5).

fn main() -> std::process::ExitCode {
    karat_cli::app::run_apps(&[])
}
