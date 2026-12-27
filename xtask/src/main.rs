mod continuity;
mod fixtures;
mod schemas;
mod example;

fn main() -> anyhow::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("check-schemas") => schemas::generate(false),
        Some("write-examples") => example::example(),
        Some("write-schemas") => schemas::generate(true),
        Some("fixtures") => fixtures::fixtures(std::path::Path::new(
            args.get(1)
                .map(String::as_str)
                .unwrap_or("fixtures/generated"),
        )),
        Some("verify-assets") => fixtures::verify(&args[1..]),
        Some("inventory") => {
            println!("{}", serde_json::to_string_pretty(&xtask::inventory()?)?);
            Ok(())
        }
        Some("ronin") => continuity::run(&args[1..]),
        _ => anyhow::bail!("expected cargo xtask ronin --help"),
    }
}
