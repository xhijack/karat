fn main() -> std::io::Result<()> {
    karat_upstream::build::embed("{{name}}").map(|_| ())
}
