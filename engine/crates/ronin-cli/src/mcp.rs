//! MCP is a transport over the same bounded hub used by the local CLI.
//! RMCP owns the protocol lifecycle, message IDs and all writes to stdout.
#[cfg(test)]
mod tests;

use anyhow::{Context, Result};
use rmcp::{
    ErrorData, RoleServer, ServerHandler, ServiceExt,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, Implementation, ListToolsResult,
        PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    },
    service::{QuitReason, RequestContext, ServerInitializeError},
    transport::{async_rw::AsyncRwTransport, stdio_pipes},
};
use serde_json::Value;
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::io::{AsyncRead, AsyncWrite};

const MAX_LINE: usize = 4 << 20;

type Invoke = dyn Fn(&str, Value, Arc<AtomicBool>) -> (u8, Value) + Send + Sync;

struct Server {
    tools: Vec<Tool>,
    invoke: Arc<Invoke>,
}

impl Server {
    fn new(tools: Vec<Value>, invoke: Arc<Invoke>) -> Result<Self> {
        let tools = tools
            .into_iter()
            .map(serde_json::from_value)
            .collect::<serde_json::Result<_>>()
            .context("E_MCP: invalid tool description")?;
        Ok(Self { tools, invoke })
    }
}

// Dropping a Tokio JoinHandle alone leaves a blocking job running. Signal
// the hub even if the transport or runtime drops this handler during a call.
struct InFlight(Option<Arc<AtomicBool>>);

impl Drop for InFlight {
    fn drop(&mut self) {
        if let Some(flag) = &self.0 {
            flag.store(true, Ordering::Release);
        }
    }
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("ronin", env!("CARGO_PKG_VERSION")))
    }

    async fn list_tools(
        &self,
        request: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        if request.is_some_and(|page| page.cursor.is_some()) {
            return Err(ErrorData::invalid_params("unknown tools cursor", None));
        }
        Ok(ListToolsResult::with_all_items(self.tools.clone()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let invoke = Arc::clone(&self.invoke);
        let args = Value::Object(request.arguments.unwrap_or_default());
        let flag = Arc::new(AtomicBool::new(false));
        let mut running = InFlight(Some(Arc::clone(&flag)));
        let worker_flag = Arc::clone(&flag);
        let ct = context.ct.clone();
        let mut job = tokio::task::spawn_blocking(move || {
            if ct.is_cancelled() {
                worker_flag.store(true, Ordering::Release);
            }
            invoke(&request.name, args, worker_flag)
        });

        // The RMCP service drops the reply for a cancelled request. Let the
        // hub finish its rollback before releasing this request's resources.
        let (status, report) = tokio::select! {
            biased;
            _ = context.ct.cancelled() => {
                flag.store(true, Ordering::Release);
                job.await
            },
            result = &mut job => result,
        }
        .map_err(|_| ErrorData::internal_error("Ronin worker stopped", None))?;
        running.0 = None;
        let result = if status == 0 {
            CallToolResult::structured(report)
        } else {
            CallToolResult::structured_error(report)
        };
        Ok(result.into())
    }
}

async fn run<R, W>(server: Server, input: R, output: W) -> Result<()>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    // Enforce the cap while accumulating the line. RMCP discards the rest
    // of an oversized message and resumes framing at the next newline.
    let transport =
        AsyncRwTransport::<RoleServer, _, _>::new(input, output).with_max_line_length(MAX_LINE);
    let active = match server.serve(transport).await {
        Err(ServerInitializeError::ConnectionClosed(_)) => return Ok(()),
        other => other.context("E_MCP: initialization")?,
    };
    match active.waiting().await? {
        QuitReason::JoinError(err) => Err(err).context("E_MCP: service stopped"),
        _ => Ok(()),
    }
}

pub fn serve(root: &Path, read_only: bool) -> Result<()> {
    let hub = crate::hub(root, read_only)?;
    let tools = hub.tools();
    let server = Server::new(
        tools,
        Arc::new(move |name, args, cancel| hub.call(name, args, cancel)),
    )?;
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?
        .block_on(async move {
            let (input, output) = stdio_pipes();
            run(server, input, output).await
        })
}
