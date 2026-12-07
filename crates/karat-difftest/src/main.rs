//! `karat-difftest <dir>`: jalankan skenario. M0: semua dilaporkan pending.

use karat_difftest::{Outcome, load_all};
use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    let root = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("scenarios"));
    let scenarios = load_all(&root)?;
    let (mut pending, mut pass, mut fail) = (0, 0, 0);
    for (path, sc) in &scenarios {
        let outcome = Outcome::Pending;
        match outcome {
            Outcome::Pending => pending += 1,
            Outcome::Pass => pass += 1,
            Outcome::Fail => fail += 1,
        }
        println!(
            "PENDING {} ({}, {} langkah)",
            sc.name,
            path.display(),
            sc.steps.len()
        );
    }
    println!(
        "\n{} skenario: {pass} lulus, {fail} gagal, {pending} pending",
        scenarios.len()
    );
    if fail > 0 {
        std::process::exit(1);
    }
    Ok(())
}
