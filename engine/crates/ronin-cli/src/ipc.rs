//! Local CLI transport. One daemon (and Hub) per user, canonical root and
//! access mode. Never retry a request once a connected stream has been used.
#[cfg(unix)]
mod frame;
#[cfg(unix)]
mod socket;
#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use unix::{client, serve};

#[cfg(not(unix))]
pub fn client(
    _: &std::path::Path,
    _: bool,
    _: &str,
    _: serde_json::Value,
) -> anyhow::Result<(u8, serde_json::Value)> {
    anyhow::bail!("E_IPC_UNSUPPORTED: local sessions require Unix domain sockets")
}

#[cfg(not(unix))]
pub fn serve(_: &std::path::Path, _: bool) -> anyhow::Result<()> {
    anyhow::bail!("E_IPC_UNSUPPORTED: local sessions require Unix domain sockets")
}
