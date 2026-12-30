//! The server binary: Karat plus the apps in `apps/`.

fn main() -> std::process::ExitCode {
    karat::run(&[
        // karat:apps - `karat new-app` adds a line above this one.
    ])
}
