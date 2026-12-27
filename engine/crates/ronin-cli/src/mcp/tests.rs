use super::*;
use serde_json::json;
use std::time::{Duration, Instant};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream},
    sync::Notify,
    task::JoinHandle,
    time::timeout,
};

const DEADLINE: Duration = Duration::from_secs(10);

fn tools() -> Vec<Value> {
    vec![json!({"name":"ronin_probe", "description":"Prova local",
        "inputSchema":{"type":"object","properties":{"n":{"type":"integer"}}}})]
}

struct Client {
    stream: BufReader<DuplexStream>,
    task: JoinHandle<Result<()>>,
}

impl Client {
    async fn open(invoke: Arc<Invoke>) -> Result<Self> {
        let (stream, service) = tokio::io::duplex(8192);
        let (read, write) = tokio::io::split(service);
        let mut client = Self {
            stream: BufReader::new(stream),
            task: tokio::spawn(run(Server::new(tools(), invoke)?, read, write)),
        };
        client.send(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "protocolVersion":"2025-11-25","clientInfo":{"name":"probe","version":"1.0"},"capabilities":{}
        }})).await?;
        let hello = client.receive().await?;
        assert_eq!(hello["result"]["protocolVersion"], "2025-11-25");
        assert_eq!(hello["result"]["serverInfo"]["name"], "ronin");
        assert!(hello["result"]["capabilities"]["tools"].is_object());
        client
            .send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
            .await?;
        Ok(client)
    }

    async fn send(&mut self, message: Value) -> Result<()> {
        let mut wire = serde_json::to_vec(&message)?;
        wire.push(b'\n');
        timeout(DEADLINE, self.stream.get_mut().write_all(&wire)).await??;
        Ok(())
    }

    async fn receive(&mut self) -> Result<Value> {
        let mut line = String::new();
        timeout(DEADLINE, self.stream.read_line(&mut line)).await??;
        let response: Value = serde_json::from_str(&line)?;
        assert_eq!(response["jsonrpc"], "2.0");
        Ok(response)
    }

    async fn ping(&mut self, id: u32) -> Result<()> {
        self.send(json!({"jsonrpc":"2.0","method":"ping","id":id}))
            .await?;
        let reply = self.receive().await?;
        assert_eq!(reply["id"], id);
        assert_eq!(reply["result"], json!({}));
        Ok(())
    }

    async fn close(mut self) -> Result<()> {
        self.stream.get_mut().shutdown().await?;
        timeout(DEADLINE, self.task).await??
    }
}

#[tokio::test]
async fn wire_preserves_catalog_and_success_and_error_envelopes() -> Result<()> {
    let mut client = Client::open(Arc::new(|tool, args, _| {
        let ok = args["n"] == 3;
        (
            if ok { 0 } else { 2 },
            json!({"ok":ok,"tool":tool,"arguments":args}),
        )
    }))
    .await?;
    client
        .send(json!({"jsonrpc":"2.0","id":"list","method":"tools/list"}))
        .await?;
    let catalog = client.receive().await?;
    assert_eq!(catalog["id"], "list");
    assert_eq!(catalog["result"]["tools"], json!(tools()));
    for (n, ok) in [(1, false), (3, true)] {
        let args = json!({"n":n});
        client
            .send(json!({"jsonrpc":"2.0","id":n,"method":"tools/call",
            "params":{"name":"ronin_probe","arguments":args}}))
            .await?;
        let response = client.receive().await?;
        assert_eq!(response["id"], n);
        let result = &response["result"];
        assert_eq!(result["isError"], !ok);
        let expected = json!({"ok":ok,"arguments":args,"tool":"ronin_probe"});
        assert_eq!(result["structuredContent"], expected);
        let text: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap())?;
        assert_eq!(text, expected);
    }
    client.close().await
}

#[tokio::test]
async fn cancelling_a_blocking_call_does_not_block_json_rpc() -> Result<()> {
    let start = Arc::new(Notify::new());
    let stop = Arc::new(Notify::new());
    let (started, stopped) = (start.clone(), stop.clone());
    let mut client = Client::open(Arc::new(move |_, args, cancel| {
        assert_eq!(args, json!({}));
        started.notify_one();
        let began = Instant::now();
        while !cancel.load(Ordering::Acquire) {
            assert!(began.elapsed() < DEADLINE);
            std::thread::sleep(Duration::from_millis(1));
        }
        stopped.notify_one();
        (1, json!({"ok":false,"code":"E_CANCELLED"}))
    }))
    .await?;
    client
        .send(json!({"jsonrpc":"2.0","id":"slow","method":"tools/call",
        "params":{"name":"ronin_probe"}}))
        .await?;
    timeout(DEADLINE, start.notified()).await?;
    client.ping(3).await?;
    client
        .send(json!({"jsonrpc":"2.0","method":"notifications/cancelled",
        "params":{"requestId":"slow","reason":"stop"}}))
        .await?;
    timeout(DEADLINE, stop.notified()).await?;
    // RMCP intentionally discards a reply once its ID was cancelled.
    client.ping(4).await?;
    client.close().await
}

#[tokio::test]
async fn line_limit_rejects_before_dispatch_and_transport_resynchronizes() -> Result<()> {
    let mut client =
        Client::open(Arc::new(|_, _, _| panic!("oversized request reached hub"))).await?;
    let mut line = br#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"ronin_probe","arguments":{"blob":""#.to_vec();
    line.resize(MAX_LINE, b'x');
    line.extend_from_slice(b"\"}}}\n");
    timeout(DEADLINE, client.stream.get_mut().write_all(&line)).await??;
    let reply = client.receive().await?;
    assert_eq!(reply["id"], 2);
    assert_eq!(reply["error"]["code"], -32600);
    client.ping(3).await?;
    client.close().await
}
