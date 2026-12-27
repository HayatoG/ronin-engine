use super::*;
use std::{
    fs,
    io::Write,
    os::unix::{
        fs::{MetadataExt, symlink},
        net::UnixListener,
    },
    sync::{atomic::AtomicUsize, mpsc},
};
use tempfile::tempdir;

const WAIT: Duration = Duration::from_secs(2);

fn stop(ep: &Endpoint) -> Result<()> {
    let (status, body) = client(&ep.root, false, "shutdown", json!({}))?;
    assert_eq!(status, 0);
    assert_eq!(body["result"]["stopped"], true);
    assert!(!ep.path.exists());
    Ok(())
}

fn cleanup(ep: &Endpoint) {
    // The temporary project is unique to a finished test.
    for name in ["launch", "owner"] {
        let _ = fs::remove_file(ep.path.with_extension(name));
    }
}

#[test]
fn permissions_short_paths_ownership_and_dead_socket_recovery() -> Result<()> {
    let root = tempdir()?;
    let project = root
        .path()
        .join("a very long folder with spaces ".repeat(5));
    fs::create_dir(&project)?;
    let ep = Endpoint::new(&project, false)?;
    assert_eq!(ep.path, Endpoint::new(&project.join("."), false)?.path);
    assert_ne!(ep.path, Endpoint::new(&project, true)?.path);
    assert_ne!(ep.path, Endpoint::new(root.path(), false)?.path);
    assert!(ep.path.as_os_str().len() < 104);
    assert_eq!(
        fs::metadata(ep.path.parent().unwrap())?.mode() & 0o777,
        0o700
    );
    let victim = root.path().join("keep");
    fs::write(&victim, b"intact")?;
    symlink(&victim, &ep.path)?;
    assert!(ep.bind().is_err());
    assert!(ep.connect().is_err());
    fs::remove_file(&ep.path)?;
    assert_eq!(fs::read(victim)?, b"intact");
    drop(UnixListener::bind(&ep.path)?);
    assert!(ep.connect()?.is_none());
    {
        let _server = ep.bind()?;
        assert!(ep.bind().is_err());
        assert!(ep.occupied()?);
        assert_eq!(fs::metadata(&ep.path)?.mode() & 0o777, 0o600);
    }
    assert!(!ep.occupied()?);
    assert!(!ep.path.exists());
    cleanup(&ep);
    Ok(())
}

#[test]
fn clients_share_one_hub_and_close_the_listener_before_shutdown_reply() -> Result<()> {
    let root = tempdir()?;
    let ep = Endpoint::new(root.path(), false)?;
    let count = AtomicUsize::new(0);
    let handler: Arc<Handler> = Arc::new(move |_, args, _| {
        reply(Ok(json!({
            "seq":count.fetch_add(1,Ordering::SeqCst),"args":args
        })))
    });
    let server = ep.bind()?;
    thread::scope(|scope| -> Result<()> {
        let task = scope.spawn(move || listen(server, WAIT, handler));
        let (_, ping) = client(&ep.root, false, "ping", json!({}))?;
        assert_eq!(ping["result"]["pid"], std::process::id());
        let jobs = (0..8)
            .map(|i| {
                let dir = &ep.root;
                scope.spawn(move || client(dir, false, "query", json!({"n":i})))
            })
            .collect::<Vec<_>>();
        let mut seq = vec![];
        for (i, job) in jobs.into_iter().enumerate() {
            let (status, body) = job.join().unwrap()?;
            assert_eq!(status, 0);
            assert_eq!(body["result"]["args"]["n"], i);
            seq.push(body["result"]["seq"].as_u64().unwrap());
        }
        seq.sort();
        assert_eq!(seq, (0..8).collect::<Vec<_>>());
        stop(&ep)?;
        task.join().unwrap()
    })?;
    let (_, body) = client(&ep.root, false, "shutdown", json!({}))?;
    assert_eq!(body["result"]["stopped"], false);
    cleanup(&ep);
    Ok(())
}

#[test]
fn malformed_and_oversize_frames_do_not_kill_the_daemon() -> Result<()> {
    let root = tempdir()?;
    let ep = Endpoint::new(root.path(), false)?;
    let handler: Arc<Handler> = Arc::new(|_, _, _| reply(Ok(json!("X".repeat(frame::MAX)))));
    let server = ep.bind()?;
    thread::scope(|scope| -> Result<()> {
        let task = scope.spawn(move || listen(server, WAIT, handler));
        for (request, code) in [
            (((frame::MAX + 1) as u32).to_be_bytes().to_vec(), "E_LIMIT"),
            (
                frame::encode(&json!({"tool":"bad","args":{},"unknown":true}))?,
                "E_INPUT",
            ),
            (vec![0, 0, 0, 1, b'{'], "E_INPUT"),
        ] {
            let mut socket = ep.connect()?.unwrap();
            socket.write_all(&request)?;
            let (status, body): Reply = frame::receive(&socket, WAIT)?;
            assert_ne!(status, 0);
            assert_eq!(body["code"], code);
        }
        assert!(client(&ep.root, false, "big", json!("X".repeat(frame::MAX))).is_err());
        let (_, body) = client(&ep.root, false, "query", json!({}))?;
        assert_eq!(body["code"], "E_LIMIT");
        stop(&ep)?;
        task.join().unwrap()
    })?;
    cleanup(&ep);
    Ok(())
}

#[test]
fn client_disconnect_cancels_the_current_call() -> Result<()> {
    let root = tempdir()?;
    let ep = Endpoint::new(root.path(), false)?;
    let (tx, rx) = mpsc::channel();
    let handler: Arc<Handler> = Arc::new(move |_, _, cancel| {
        tx.send(false).unwrap();
        let end = Instant::now() + WAIT;
        while Instant::now() < end && !cancel.load(Ordering::Acquire) {
            thread::sleep(POLL);
        }
        tx.send(cancel.load(Ordering::Acquire)).unwrap();
        reply(Ok(Value::Null))
    });
    let server = ep.bind()?;
    thread::scope(|scope| -> Result<()> {
        let task = scope.spawn(move || listen(server, WAIT, handler));
        let mut stream = ep.connect()?.unwrap();
        stream.write_all(&frame::encode(&json!({"tool":"step","args":{}}))?)?;
        assert!(!rx.recv_timeout(WAIT)?);
        drop(stream);
        assert!(rx.recv_timeout(WAIT)?);
        stop(&ep)?;
        task.join().unwrap()
    })?;
    cleanup(&ep);
    Ok(())
}

#[test]
fn a_lost_response_never_reissues_a_write() -> Result<()> {
    let root = tempdir()?;
    let ep = Endpoint::new(root.path(), false)?;
    let server = ep.bind()?;
    thread::scope(|scope| -> Result<()> {
        let job = scope.spawn(|| client(&ep.root, false, "apply", json!({"request_id":"one"})));
        server.listener.set_nonblocking(false)?;
        let (stream, _) = server.listener.accept()?;
        let req: Request = frame::receive(&stream, WAIT)?;
        assert_eq!(req.tool, "apply");
        drop(stream);
        assert!(job.join().unwrap().is_err());
        server.listener.set_nonblocking(true)?;
        assert_eq!(
            server.listener.accept().unwrap_err().kind(),
            ErrorKind::WouldBlock
        );
        Ok(())
    })?;
    drop(server);
    cleanup(&ep);
    Ok(())
}

#[test]
fn inactive_server_releases_its_socket_and_owner_lock() -> Result<()> {
    let root = tempdir()?;
    let ep = Endpoint::new(root.path(), false)?;
    listen(ep.bind()?, POLL, Arc::new(|_, _, _| unreachable!()))?;
    assert!(!ep.path.exists());
    assert!(!ep.occupied()?);
    cleanup(&ep);
    Ok(())
}
