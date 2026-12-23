//! Local MCP process that reads an existing Light session through its public client contract.

use std::error::Error;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use light_contracts::{
    BackendEvent, BackendInfo, OBSERVATION_SCHEMA_VERSION, SimConnection, SimSnapshot, SimUpdate,
};
use light_zenoh::{BackendIdentity, Connections, PeerIdentity};
use rmcp::handler::server::tool::ToolRouter;
use rmcp::model::{CallToolResult, Implementation, ServerCapabilities, ServerConfig};
use rmcp::{ServerHandler, ServiceExt, tool, tool_handler, tool_router, transport::stdio};
use serde_json::json;
use tokio::sync::Mutex;
use tokio::time::{Instant, sleep};

const DEFAULT_PORT: u16 = 7447;
const OBSERVATION_TIMEOUT: Duration = Duration::from_secs(2);
const POLL_INTERVAL: Duration = Duration::from_millis(10);

#[derive(Clone)]
enum Observed {
    Waiting,
    Ready {
        identity: BackendIdentity,
        backend: BackendInfo,
        snapshot: Option<Box<SimSnapshot>>,
    },
    Faulted(String),
}

struct Reader {
    identity: PeerIdentity,
    simulation: Box<dyn SimConnection>,
    observed: Observed,
}

impl Reader {
    fn refresh(&mut self) -> Observed {
        let updates = self.simulation.poll();
        let current = self.identity.current();
        for update in updates {
            match update {
                SimUpdate::Ready { info, snapshot } => {
                    if let Some(identity) = &current {
                        self.observed = Observed::Ready {
                            identity: identity.clone(),
                            backend: info,
                            snapshot: snapshot.map(Box::new),
                        };
                    }
                }
                SimUpdate::Backend(event) => {
                    if let Observed::Ready {
                        identity, snapshot, ..
                    } = &mut self.observed
                        && Some(&*identity) == current.as_ref()
                    {
                        match event {
                            BackendEvent::Stepped(next) => *snapshot = Some(Box::new(next)),
                            BackendEvent::SessionChanged(next) => *snapshot = next.map(Box::new),
                            BackendEvent::Log(_) => {}
                        }
                    }
                }
                SimUpdate::Faulted(reason) => self.observed = Observed::Faulted(reason),
                _ => {}
            }
        }
        if let Observed::Ready { identity, .. } = &self.observed
            && Some(identity) != current.as_ref()
        {
            return Observed::Faulted("Light backend is reconnecting".into());
        }
        self.observed.clone()
    }
}

struct LightTools {
    reader: Mutex<Reader>,
    tool_router: ToolRouter<Self>,
}

#[tool_router]
impl LightTools {
    fn new(connections: Connections) -> Self {
        Self {
            reader: Mutex::new(Reader {
                identity: connections.current_identity,
                simulation: connections.sim,
                observed: Observed::Waiting,
            }),
            tool_router: Self::tool_router(),
        }
    }

    async fn observe(&self) -> Observed {
        let deadline = Instant::now() + OBSERVATION_TIMEOUT;
        loop {
            let observed = self.reader.lock().await.refresh();
            if !matches!(observed, Observed::Waiting) || Instant::now() >= deadline {
                return observed;
            }
            sleep(POLL_INTERVAL).await;
        }
    }

    #[tool(
        description = "Read the shared Light backend's availability, capabilities, and current session identity.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn light_status(&self) -> CallToolResult {
        let observed = self.observe().await;
        let (availability, detail, identity, backend, session) = match &observed {
            Observed::Ready {
                identity,
                backend,
                snapshot,
            } => (
                "ready",
                None,
                Some(identity),
                Some(backend),
                snapshot.as_ref().map(|snapshot| {
                    json!({
                        "status": snapshot.status.to_string(),
                        "tick": snapshot.tick,
                        "run_id": snapshot.meta.provenance.run_id,
                        "origin": snapshot.meta.provenance.origin.to_string(),
                    })
                }),
            ),
            Observed::Waiting => (
                "waiting",
                Some("No initial observation yet"),
                None,
                None,
                None,
            ),
            Observed::Faulted(reason) => ("unavailable", Some(reason.as_str()), None, None, None),
        };
        CallToolResult::structured(json!({
            "availability": availability,
            "detail": detail,
            "backend": backend,
            "instance_id": identity.map(|identity| &identity.instance_id),
            "generation": identity.map(|identity| identity.generation),
            "session": session,
            "capabilities": {
                "snapshot": true,
                "mutations": false,
                "observation_schema_version": OBSERVATION_SCHEMA_VERSION,
            },
        }))
    }

    #[tool(
        description = "Read the latest completed simulation snapshot and its field-level provenance from the shared Light session.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn light_snapshot(&self) -> CallToolResult {
        match self.observe().await {
            Observed::Ready {
                identity,
                snapshot: Some(snapshot),
                ..
            } => CallToolResult::structured(json!({
                "instance_id": identity.instance_id,
                "generation": identity.generation,
                "snapshot": snapshot,
            })),
            Observed::Ready { snapshot: None, .. } => {
                tool_error("no_active_session", "Light has no active session")
            }
            Observed::Waiting => tool_error("backend_waiting", "No initial observation yet"),
            Observed::Faulted(reason) => tool_error("backend_unavailable", &reason),
        }
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for LightTools {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(
                Implementation::new("light-mcp", env!("CARGO_PKG_VERSION"))
                    .with_title("Light Engine"),
            )
            .with_instructions("Read the current Light session. Check provenance before interpreting observations.")
    }
}

fn tool_error(code: &str, message: &str) -> CallToolResult {
    CallToolResult::structured_error(json!({ "code": code, "message": message }))
}

fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let endpoint: SocketAddr = match args.as_slice() {
        [] => (Ipv4Addr::LOCALHOST, DEFAULT_PORT).into(),
        [flag, address] if flag == "--connect" => address.parse()?,
        [flag] if flag == "--help" || flag == "-h" => {
            println!("Usage: light-mcp [--connect 127.0.0.1:7447]");
            return Ok(());
        }
        _ => return Err("Usage: light-mcp [--connect 127.0.0.1:7447]".into()),
    };
    if !endpoint.ip().is_loopback() {
        return Err("Light MCP requires a loopback Zenoh address".into());
    }

    let tools = LightTools::new(light_zenoh::connect(endpoint)?);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async move {
        tools.serve(stdio()).await?.waiting().await?;
        Ok(())
    })
}
