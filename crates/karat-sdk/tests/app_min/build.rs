fn main() -> std::io::Result<()> {
    karat_upstream::build::embed("app_min").map(|_| ())
}
