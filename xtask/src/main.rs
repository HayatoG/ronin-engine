mod continuity;

fn main() -> anyhow::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("inventory") => {
            println!("{}", serde_json::to_string_pretty(&xtask::inventory()?)?);
            Ok(())
        }
        Some("ronin") => continuity::run(&args[1..]),
        _ => anyhow::bail!("expected cargo xtask ronin --help"),
    }
}
