fn main() -> anyhow::Result<()> {
    println!("{}", ronin_consumer::report()?);
    Ok(())
}
