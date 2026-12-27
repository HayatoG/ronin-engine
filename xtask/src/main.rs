fn main() -> anyhow::Result<()> {
    anyhow::bail!("No task registered for {:?}", std::env::args().nth(1))
}
