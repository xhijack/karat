use app_min::{AppMin, NextVersion};

/// An ordinary app only needs `karat::run(&[&AppMin])`. For the tests: `APP_MIN_NEXT=1` the same app with a bumped
/// version (V9, M6-D9), `APP_MIN_WITHOUT=1` a binary that no longer contains the app (DEV-72).
fn main() -> std::process::ExitCode {
    if std::env::var_os("APP_MIN_NEXT").is_some() {
        karat::run(&[&NextVersion])
    } else if std::env::var_os("APP_MIN_WITHOUT").is_some() {
        karat::run(&[])
    } else {
        karat::run(&[&AppMin])
    }
}
