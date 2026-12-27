//! Invoke the current toolchain. Child output stays outside the JSON stream.
use anyhow::{Context, Result, ensure};
use std::process::Command;

pub fn run(args: &[&str]) -> Result<String> {
    let out = Command::new(env!("CARGO"))
        .args(args)
        .env("CARGO_TERM_COLOR", "never")
        .output()
        .with_context(|| format!("cargo {}", args.join(" ")))?;
    ensure!(
        out.status.success(),
        "cargo {} failed\n{}\n{}",
        args.join(" "),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(String::from_utf8(out.stdout)?)
}
pub fn integration(package: &str, test: &str) -> Result<()> {
    let result = run(&[
        "test",
        "--locked",
        "--offline",
        "-p",
        package,
        "--test",
        test,
    ])?;
    ensure!(
        result
            .lines()
            .any(|s| s.starts_with("test result: ok.")
                && !s.starts_with("test result: ok. 0 passed")),
        "no tests executed in {package}/{test}"
    );
    Ok(())
}
