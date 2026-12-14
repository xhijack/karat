//! Binary `karat`: tracing, parse argumen, lalu [`karat_cli::run`] (logika CLI di library `karat_cli`, M5 S5).

use clap::Parser;

#[tokio::main]
async fn main() -> std::process::ExitCode {
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    match karat_cli::run(karat_cli::Cli::parse()).await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            // Galat bertipe CLI memberi kode keluar sendiri (galat pemakaian = 2, `click.UsageError`).
            let code = e
                .downcast_ref::<karat_cli::CliError>()
                .map_or(1, karat_cli::CliError::exit_code);
            eprintln!("Error: {e:#}");
            std::process::ExitCode::from(code)
        }
    }
}
