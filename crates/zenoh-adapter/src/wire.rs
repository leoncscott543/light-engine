//! The versioned binary peer protocol. No transport types reach Light views.

use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use light_contracts::{
    BackendEvent, BackendInfo, BenchDescriptor, BenchError, BenchEvent, BenchId, BenchRunConfig,
    ClientError, LogEntry, ParticleFrame, ParticleRequest, ProcessInfo, SimCommand, SimSnapshot,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use zenoh::bytes::ZBytes;

pub(crate) const RPC: &str = "light/v1/rpc";
pub(crate) const EVENTS: &str = "light/v1/events";
pub(crate) const TIMEOUT: Duration = Duration::from_secs(2);
pub(crate) const HISTORY: usize = 128;
const MAX_PACKET: usize = 24 * 1024 * 1024;

/// Identifies the live provider epoch to which commands will apply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackendIdentity {
    /// Stable while the backend process is alive, including across UI reloads.
    pub instance_id: String,
    /// Provider generation within the process. The mock host has one generation.
    pub generation: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    pub wire_version: u16,
    pub particle_queries: bool,
    pub benchmarks: bool,
    pub streams_observations: bool,
    pub retained_bench_events: u16,
}

impl Default for Capabilities {
    fn default() -> Self {
        Self {
            wire_version: 1,
            particle_queries: true,
            benchmarks: true,
            streams_observations: true,
            retained_bench_events: HISTORY as u16,
        }
    }
}

#[derive(Serialize, Deserialize)]
pub(crate) enum Request {
    Attach,
    Call {
        identity: BackendIdentity,
        operation: Operation,
    },
}

#[derive(Serialize, Deserialize)]
pub(crate) enum Operation {
    Command(SimCommand),
    Particles(ParticleRequest),
    Run(BenchId, BenchRunConfig),
    Cancel(BenchId),
}

#[derive(Serialize, Deserialize)]
pub(crate) enum Reply {
    Welcome(Box<Welcome>),
    Command(Result<(), ClientError>),
    Particles(Box<Result<ParticleFrame, ClientError>>),
    Bench(Result<(), BenchError>),
    Unavailable(String),
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Welcome {
    pub identity: BackendIdentity,
    pub capabilities: Capabilities,
    pub sequence: u64,
    pub simulation: BackendInfo,
    pub snapshot: Option<SimSnapshot>,
    pub processes: Vec<ProcessInfo>,
    pub logs: Vec<LogEntry>,
    pub benchmark: BackendInfo,
    pub catalog: Vec<BenchDescriptor>,
    pub bench_processes: Vec<ProcessInfo>,
    pub bench_active: Option<BenchId>,
    pub bench_history: Vec<BenchEvent>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Updates {
    pub identity: BackendIdentity,
    pub sequence: u64,
    pub events: Vec<Event>,
}

#[derive(Serialize, Deserialize)]
pub(crate) enum StreamPacket {
    Update(Updates),
    Watermark {
        identity: BackendIdentity,
        sequence: u64,
    },
}

impl StreamPacket {
    pub fn position(&self) -> (&BackendIdentity, u64) {
        match self {
            Self::Update(update) => (&update.identity, update.sequence),
            Self::Watermark { identity, sequence } => (identity, *sequence),
        }
    }
}

#[derive(Serialize, Deserialize)]
pub(crate) enum Event {
    Simulation(BackendEvent),
    Processes(Vec<ProcessInfo>),
    Bench(BenchEvent),
    Fault(String),
}

pub(crate) fn error(reason: impl std::fmt::Display) -> io::Error {
    io::Error::other(reason.to_string())
}

pub(crate) fn encode(value: &impl Serialize) -> io::Result<Vec<u8>> {
    let bytes = bincode::serde::encode_to_vec(value, bincode::config::standard()).map_err(error)?;
    if bytes.len() > MAX_PACKET {
        return Err(error("Light peer packet exceeds the wire size limit"));
    }
    Ok(bytes)
}

pub(crate) fn decode<T: DeserializeOwned>(payload: &ZBytes) -> io::Result<T> {
    if payload.len() > MAX_PACKET {
        return Err(error("Light peer packet exceeds the wire size limit"));
    }
    let bytes = payload.to_bytes();
    let (value, consumed) = bincode::serde::decode_from_slice(
        &bytes,
        bincode::config::standard().with_limit::<MAX_PACKET>(),
    )
    .map_err(error)?;
    if consumed != bytes.len() {
        return Err(error("unexpected trailing data in Light peer packet"));
    }
    Ok(value)
}

pub(crate) fn config(endpoint: SocketAddr, host: bool) -> io::Result<zenoh::Config> {
    if !endpoint.ip().is_loopback() || endpoint.port() == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Light peers require an explicit loopback address and nonzero port; use an SSH tunnel for remote access",
        ));
    }
    endpoint_config("tcp", &endpoint.to_string(), host)
}

pub(crate) fn endpoint_config(
    protocol: &str,
    endpoint: &str,
    host: bool,
) -> io::Result<zenoh::Config> {
    let mut config = zenoh::Config::default();
    let endpoints = format!(r#"["{protocol}/{endpoint}"]"#);
    let protocols = format!(r#"["{protocol}"]"#);
    let message_limit = (MAX_PACKET + 65536).to_string();
    let (listen, connect) = if host {
        (endpoints.as_str(), "[]")
    } else {
        ("[]", endpoints.as_str())
    };
    for (key, value) in [
        ("mode", r#""peer""#),
        ("scouting/multicast/enabled", "false"),
        ("scouting/gossip/enabled", "false"),
        ("listen/endpoints", listen),
        ("connect/endpoints", connect),
        ("connect/timeout_ms", "1500"),
        ("connect/exit_on_failure", "true"),
        ("transport/unicast/max_sessions", "8"),
        ("transport/unicast/accept_pending", "8"),
        ("transport/link/protocols", protocols.as_str()),
        ("transport/link/rx/max_message_size", message_limit.as_str()),
    ] {
        config.insert_json5(key, value).map_err(error)?;
    }
    Ok(config)
}
