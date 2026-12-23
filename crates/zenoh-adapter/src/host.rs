//! The long-lived mock backend. Client sessions can come and go independently.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use light_bench::BenchRuntime;
use light_contracts::{
    BackendEvent, BackendInfo, BenchClient, BenchError, BenchEvent, ClientError, LogEntry,
    ParticleQuery, ProcessInfo, SimConfig, SimConnection, SimSnapshot, SimUpdate,
};
use light_mock::MockClient;
use light_runtime::SimRuntime;
use zenoh::query::Query;

use crate::wire::{
    BackendIdentity, Capabilities, EVENTS, Event, HISTORY, Operation, RPC, Reply, Request,
    StreamPacket, Updates, Welcome, config, decode, encode, error,
};

/// Listen on a loopback endpoint until the host receives Ctrl-C.
pub async fn serve(endpoint: SocketAddr, seed: u64) -> io::Result<()> {
    serve_with(config(endpoint, true)?, endpoint, seed).await
}

/// Listen on an explicit address with mutual TLS; only CA-signed peers connect.
#[cfg(feature = "tls")]
pub async fn serve_tls(
    endpoint: SocketAddr,
    credentials: &crate::TlsCredentials,
    seed: u64,
) -> io::Result<()> {
    if endpoint.ip().is_unspecified() || endpoint.ip().is_multicast() || endpoint.port() == 0 {
        return Err(crate::tls::invalid(
            "TLS listening requires a concrete unicast address and nonzero port",
        ));
    }
    let config = crate::tls::tls_config(&endpoint.to_string(), true, credentials)?;
    serve_with(config, endpoint, seed).await
}

async fn serve_with(config: zenoh::Config, endpoint: SocketAddr, seed: u64) -> io::Result<()> {
    let session = zenoh::open(config).await.map_err(error)?;
    let queryable = session.declare_queryable(RPC).await.map_err(error)?;
    let mut host = Host::new(session.zid().to_string(), seed)?;
    println!("Light Zenoh host listening on {endpoint}");
    let mut tick = tokio::time::interval(Duration::from_millis(10));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut watermark = tokio::time::interval(Duration::from_secs(1));
    watermark.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let stop = tokio::signal::ctrl_c();
    tokio::pin!(stop);
    loop {
        tokio::select! {
            _ = tick.tick() => {
                if let Some(update) = host.poll().await {
                    publish(&session, StreamPacket::Update(update)).await;
                }
            }
            _ = watermark.tick() => publish(&session, StreamPacket::Watermark {
                identity: host.identity.clone(), sequence: host.sequence,
            }).await,
            query = queryable.recv_async() => host.request(query.map_err(error)?).await,
            stopped = &mut stop => return stopped,
        }
    }
}

async fn publish(session: &zenoh::Session, packet: StreamPacket) {
    let result = match encode(&packet) {
        Ok(payload) => session.put(EVENTS, payload).await.map_err(error),
        Err(error) => Err(error),
    };
    if let Err(error) = result {
        eprintln!("Light peer update was dropped: {error}");
    }
}

struct Host {
    identity: BackendIdentity,
    sim: SimRuntime,
    bench: BenchRuntime,
    sim_info: Option<BackendInfo>,
    snapshot: Option<SimSnapshot>,
    processes: Vec<ProcessInfo>,
    logs: VecDeque<LogEntry>,
    bench_history: VecDeque<BenchEvent>,
    pending_commands: VecDeque<Query>,
    pending_particles: HashMap<u64, Query>,
    fault: Option<String>,
    sequence: u64,
}

impl Host {
    fn new(instance_id: String, seed: u64) -> io::Result<Self> {
        let sim = SimRuntime::spawn(move || {
            Box::new(MockClient::with_session(seed, SimConfig::default()))
        })?;
        Ok(Self {
            identity: BackendIdentity {
                instance_id,
                generation: 1,
            },
            sim,
            bench: BenchRuntime::named("light-bench/mock", light_mock::bench_registry(seed)),
            sim_info: None,
            snapshot: None,
            processes: Vec::new(),
            logs: VecDeque::new(),
            bench_history: VecDeque::new(),
            pending_commands: VecDeque::new(),
            pending_particles: HashMap::new(),
            fault: None,
            sequence: 0,
        })
    }

    fn welcome(&self) -> Reply {
        let Some(simulation) = self.sim_info.clone() else {
            return Reply::Unavailable("Light mock provider is initializing".into());
        };
        if let Some(fault) = &self.fault {
            return Reply::Unavailable(fault.clone());
        }
        Reply::Welcome(Box::new(Welcome {
            identity: self.identity.clone(),
            capabilities: Capabilities::default(),
            sequence: self.sequence,
            simulation,
            snapshot: self.snapshot.clone(),
            processes: self.processes.clone(),
            logs: self.logs.iter().cloned().collect(),
            benchmark: self.bench.info(),
            catalog: self.bench.benches(),
            bench_processes: self.bench.processes(),
            bench_active: self.bench.active(),
            bench_history: self.bench_history.iter().cloned().collect(),
        }))
    }

    async fn request(&mut self, query: Query) {
        let request = query
            .payload()
            .ok_or_else(|| error("missing Light peer request"))
            .and_then(decode::<Request>);
        let reply = match request {
            Ok(Request::Attach) => self.welcome(),
            Ok(Request::Call { identity, .. }) if identity != self.identity => {
                Reply::Unavailable("Light backend identity changed; reattach to continue".into())
            }
            Ok(Request::Call { operation, .. }) => match operation {
                Operation::Command(command) => match self.sim.command(command) {
                    Ok(()) => return self.pending_commands.push_back(query),
                    Err(error) => Reply::Command(Err(error)),
                },
                Operation::Particles(request) if request.query.limit > ParticleQuery::MAX_LIMIT => {
                    Reply::Particles(Box::new(Err(ClientError::InvalidCommand(format!(
                        "particle rows are limited to {} per query",
                        ParticleQuery::MAX_LIMIT,
                    )))))
                }
                Operation::Particles(request) => match self.sim.query_particles(request) {
                    Ok(id) => {
                        self.pending_particles.insert(id, query);
                        return;
                    }
                    Err(error) => Reply::Particles(Box::new(Err(error))),
                },
                Operation::Run(id, config) => {
                    let outcome = if config.samples > 10_000
                        || config.warmup_iters > 10_000
                        || config.iters_per_sample > 1_000
                    {
                        Err(BenchError::InvalidConfig("peer supports up to 10000 samples, 10000 warmup iterations, and 1000 iterations per sample".into()))
                    } else {
                        self.bench.run(&id, config)
                    };
                    Reply::Bench(outcome)
                }
                Operation::Cancel(id) => {
                    Reply::Bench(if self.bench.active().as_ref() == Some(&id) {
                        self.bench.cancel()
                    } else {
                        Err(BenchError::NotRunning)
                    })
                }
            },
            Err(error) => Reply::Unavailable(error.to_string()),
        };
        respond(query, reply).await;
    }

    async fn poll(&mut self) -> Option<Updates> {
        let mut events = Vec::new();
        for update in self.sim.poll() {
            match update {
                SimUpdate::Ready { info, snapshot } => {
                    self.sim_info = Some(info);
                    self.snapshot = snapshot;
                }
                SimUpdate::Backend(event) => {
                    match &event {
                        BackendEvent::Stepped(snapshot) => self.snapshot = Some(snapshot.clone()),
                        BackendEvent::SessionChanged(snapshot) => self.snapshot = snapshot.clone(),
                        BackendEvent::Log(log) => {
                            if self.logs.len() == 32 {
                                self.logs.pop_front();
                            }
                            self.logs.push_back(log.clone());
                        }
                    }
                    events.push(Event::Simulation(event));
                }
                SimUpdate::Processes(processes) if processes != self.processes => {
                    self.processes = processes.clone();
                    events.push(Event::Processes(processes));
                }
                SimUpdate::CommandCompleted(outcome) => {
                    if let Some(query) = self.pending_commands.pop_front() {
                        respond(query, Reply::Command(outcome)).await;
                    }
                }
                SimUpdate::Particles { id, result } => {
                    if let Some(query) = self.pending_particles.remove(&id) {
                        respond(query, Reply::Particles(Box::new(result))).await;
                    }
                }
                SimUpdate::Faulted(reason) => {
                    self.fault = Some(reason.clone());
                    for query in self.pending_commands.drain(..) {
                        respond(
                            query,
                            Reply::Command(Err(ClientError::Backend(reason.clone()))),
                        )
                        .await;
                    }
                    for (_, query) in self.pending_particles.drain() {
                        respond(
                            query,
                            Reply::Particles(Box::new(Err(ClientError::Backend(reason.clone())))),
                        )
                        .await;
                    }
                    events.push(Event::Fault(reason));
                }
                SimUpdate::Processes(_) | SimUpdate::Telemetry(_) => {}
            }
        }
        for event in self.bench.poll() {
            if matches!(event, BenchEvent::Started { .. }) {
                self.bench_history.clear();
            }
            if self.bench_history.len() == HISTORY {
                // Keep Started plus the most recent samples and terminal state.
                self.bench_history.remove(1);
            }
            self.bench_history.push_back(event.clone());
            events.push(Event::Bench(event));
        }
        if events.is_empty() {
            return None;
        }
        self.sequence += 1;
        Some(Updates {
            identity: self.identity.clone(),
            sequence: self.sequence,
            events,
        })
    }
}

async fn respond(query: Query, reply: Reply) {
    // A disconnected client must never terminate the shared backend.
    match encode(&reply) {
        Ok(payload) => {
            let _ = query.reply(RPC, payload).await;
        }
        Err(error) => {
            let _ = query.reply_err(error.to_string()).await;
        }
    }
}
