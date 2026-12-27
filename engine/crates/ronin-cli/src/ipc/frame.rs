//! Each connection transmits one request and one reply. Length includes
//! just the JSON body and is a big-endian u32. Deadlines apply to the whole
//! frame, including the header, so a trickle of bytes cannot hold a worker.
use anyhow::{Context, Result, ensure};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    io::{ErrorKind, Read, Write},
    os::unix::net::UnixStream,
    thread,
    time::{Duration, Instant},
};

pub(super) const MAX: usize = 4 << 20;
const TRANSFER: Duration = Duration::from_secs(10);

pub(super) fn encode(value: &impl Serialize) -> Result<Vec<u8>> {
    let mut buffer = Vec::from([0; 4]);
    serde_json::to_writer(&mut buffer, value)?;
    let size = buffer.len() - 4;
    ensure!(size <= MAX, "E_LIMIT: IPC frame exceeds 4 MiB");
    buffer[..4].copy_from_slice(&(size as u32).to_be_bytes());
    Ok(buffer)
}

fn transfer(end: Instant, mut action: impl FnMut() -> std::io::Result<usize>) -> Result<usize> {
    // A completed sender may already have closed its descriptor. On Darwin,
    // updating SO_RCVTIMEO then fails even though queued data is still readable.
    loop {
        ensure!(Instant::now() < end, "E_IO: IPC deadline");
        match action() {
            Ok(0) => anyhow::bail!("E_IO: truncated IPC frame"),
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(2)),
            result => return result.context("E_IO: IPC transfer"),
        }
    }
}

pub(super) fn send(mut stream: &UnixStream, mut bytes: &[u8]) -> Result<()> {
    stream.set_nonblocking(true)?;
    let end = Instant::now() + TRANSFER;
    while !bytes.is_empty() {
        let n = transfer(end, || stream.write(bytes))?;
        bytes = &bytes[n..];
    }
    Ok(())
}

fn fill(mut stream: &UnixStream, mut bytes: &mut [u8], end: Instant) -> Result<()> {
    while !bytes.is_empty() {
        let n = transfer(end, || stream.read(bytes))?;
        bytes = &mut bytes[n..];
    }
    Ok(())
}

pub(super) fn receive<T: DeserializeOwned>(stream: &UnixStream, wait: Duration) -> Result<T> {
    stream.set_nonblocking(true)?;
    let mut header = [0; 4];
    fill(stream, &mut header, Instant::now() + wait)?;
    let size = u32::from_be_bytes(header) as usize;
    ensure!(size <= MAX, "E_LIMIT: IPC frame exceeds 4 MiB");
    let mut buf = vec![0; size];
    fill(stream, &mut buf, Instant::now() + TRANSFER)?;
    serde_json::from_slice(&buf).context("E_INPUT: malformed IPC frame")
}
