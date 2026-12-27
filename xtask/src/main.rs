mod bench;
mod chest;
mod consumer;
mod continuity;
mod example;
mod fixtures;
mod game;
mod helmet;
mod package;
mod schemas;
mod unity;

fn main() -> anyhow::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("bake-examples") => game::create(std::path::Path::new(
            args.get(1).map_or("target/game", String::as_str),
        )),
        Some("bench-assets") => bench::run(&args[1..]),
        Some("verify-consumer") => consumer::run(std::path::Path::new(
            args.get(1).map_or("target/consumer", String::as_str),
        )),
        Some("test-unity") => unity::run(&args[1..]),
        Some("check-schemas") => schemas::generate(false),
        Some("demo") if args.get(1).is_some_and(|n| n == "chest") => {
            chest::demo(std::path::Path::new(
                args.windows(2)
                    .find(|w| w[0] == "--out")
                    .map_or("target/demo/chest", |w| w[1].as_str()),
            ))
        }
        Some("demo") if args.get(1).is_some_and(|n| n == "helmet") => {
            helmet::demo(std::path::Path::new(
                args.windows(2)
                    .find(|w| w[0] == "--out")
                    .map_or("target/demo/helmet", |w| w[1].as_str()),
            ))
        }
        Some("write-examples") => example::example(),
        Some("write-schemas") => schemas::generate(true),
        Some("fixtures") => fixtures::fixtures(std::path::Path::new(
            args.get(1)
                .map(String::as_str)
                .unwrap_or("fixtures/generated"),
        )),
        Some("verify-assets") => fixtures::verify(&args[1..]),
        Some("package") => package::run(false, &args[1..]),
        Some("package-smoke") => package::run(true, &args[1..]),
        Some("inventory") => {
            println!("{}", serde_json::to_string_pretty(&xtask::inventory()?)?);
            Ok(())
        }
        Some("ronin") => continuity::run(&args[1..]),
        _ => anyhow::bail!("expected cargo xtask ronin --help"),
    }
}
