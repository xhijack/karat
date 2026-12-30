fn main() -> std::io::Result<()> {
    let v2 = std::env::var_os("CARGO_FEATURE_RELEASE_V2").is_some();
    karat_upstream::build::embed(if v2 { "v2" } else { "v1" }).map(|_| ())
}
