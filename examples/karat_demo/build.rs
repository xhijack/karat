fn main() -> std::io::Result<()> {
    karat_upstream::build::embed("karat_demo").map(|_| ())
}
