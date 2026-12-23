//! Peer-backed implementations of Light's nonblocking front-end contracts.

use std::collections::VecDeque;
use std::io;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use light_contracts::{
    BackendEvent, BackendInfo, BenchClient, BenchDescriptor, BenchError, BenchEvent, BenchId,
    BenchRunConfig, ClientError, LogEntry, ParticleFrame, ParticleRequest, ProcessInfo, SimClient,
    SimCommand, SimConnection, SimSnapshot, SimUpdate,
};
use light_runtime::SimRuntime;
use zenoh::handlers::{RingChannel, RingChannelHandler};
use zenoh::pubsub::Subscriber;
use zenoh::sample::Sample;
use zenoh::{Session, Wait};

use crate::wire::{
    BackendIdentity, Capabilities, EVENTS, Event, HISTORY, Operation, RPC, Reply, Request,
    StreamPacket, TIMEOUT, Updates, Welcome, config, decode, encode, error,
};

/// Handles obtained from one explicit attach to a running Light host.
pub struct Connections {
    /// Identity observed when the connection was first established.
    pub identity: BackendIdentity,
    pub current_identity: PeerIdentity,
    pub capabilities: Capabilities,
    pub sim: Box<dyn SimConnection>,
    pub bench: Box<dyn BenchClient>,
}

/// The identity of the latest Ready state delivered to the simulation consumer.
#[derive(Clone)]
pub struct PeerIdentity(Arc<Mutex<Option<BackendIdentity>>>);

impl PeerIdentity {
    /// Returns `None` during a disconnect or concurrent identity update.
    pub fn current(&self) -> Option<BackendIdentity> {
        self.0.try_lock().ok()?.clone()
    }
}

/// Attach during host composition. The returned handles submit and poll without I/O.
pub fn connect(endpoint: SocketAddr) -> io::Result<Connections> {
    Peer::open(endpoint)?.attach()
}

/// Authenticate to a named host with a CA and both peers' TLS certificates.
#[cfg(feature = "tls")]
pub fn connect_tls(endpoint: &str, credentials: &crate::TlsCredentials) -> io::Result<Connections> {
    Peer::open_tls(endpoint, credentials)?.attach()
}

/// One Zenoh session, shared by separately attached view workers.
#[derive(Clone)]
pub struct Peer(Session);

impl Peer {
    pub fn open(endpoint: SocketAddr) -> io::Result<Self> {
        Self::open_with(config(endpoint, false)?)
    }

    #[cfg(feature = "tls")]
    pub fn open_tls(endpoint: &str, credentials: &crate::TlsCredentials) -> io::Result<Self> {
        crate::tls::verify_authority(endpoint)?;
        Self::open_with(crate::tls::tls_config(endpoint, false, credentials)?)
    }

    fn open_with(config: zenoh::Config) -> io::Result<Self> {
        zenoh::open(config).wait().map(Self).map_err(error)
    }

    /// Create independent view handles over this peer's existing transport.
    pub fn attach(&self) -> io::Result<Connections> {
        attach_views(self.0.clone())
    }
}

fn attach_views(session: Session) -> io::Result<Connections> {
    let sim_stream = subscribe(&session)?;
    let bench_stream = subscribe(&session)?;
    // Allow the host declaration to propagate over a newly established peer link.
    let mut welcome = attach(&session);
    for _ in 0..4 {
        if welcome.is_ok() {
            break;
        }
        thread::sleep(Duration::from_millis(50));
        welcome = attach(&session);
    }
    let welcome = welcome?;
    let identity = welcome.identity.clone();
    let capabilities = welcome.capabilities.clone();
    let bench = RemoteBench::spawn(session.clone(), bench_stream, &welcome)?;
    let current_identity = PeerIdentity(Arc::new(Mutex::new(Some(identity.clone()))));
    let shared = Arc::new(PeerState {
        identity: current_identity.clone(),
        available: AtomicBool::new(true),
        pending: AtomicUsize::new(0),
        transition: Mutex::new(None),
    });
    let worker = Arc::clone(&shared);
    let runtime =
        SimRuntime::spawn(move || Box::new(RemoteSim::new(session, sim_stream, welcome, worker)))?;
    Ok(Connections {
        identity,
        current_identity,
        capabilities,
        sim: Box::new(PeerSim { runtime, shared }),
        bench: Box::new(bench),
    })
}

struct PeerState {
    identity: PeerIdentity,
    available: AtomicBool,
    pending: AtomicUsize,
    transition: Mutex<Option<(SimUpdate, Option<BackendIdentity>)>>,
}

impl PeerState {
    fn reserve(&self) -> Result<(), ClientError> {
        self.pending.fetch_add(1, Ordering::AcqRel);
        if self.available.load(Ordering::Acquire) {
            return Ok(());
        }
        self.pending.fetch_sub(1, Ordering::AcqRel);
        Err(ClientError::Backend("Light peer is reconnecting".into()))
    }
}

struct PeerSim {
    runtime: SimRuntime,
    shared: Arc<PeerState>,
}

impl SimConnection for PeerSim {
    fn command(&mut self, command: SimCommand) -> Result<(), ClientError> {
        self.shared.reserve()?;
        let result = self.runtime.command(command);
        if result.is_err() {
            self.shared.pending.fetch_sub(1, Ordering::AcqRel);
        }
        result
    }

    fn query_particles(&mut self, request: ParticleRequest) -> Result<u64, ClientError> {
        self.shared.reserve()?;
        let result = self.runtime.query_particles(request);
        if result.is_err() {
            self.shared.pending.fetch_sub(1, Ordering::AcqRel);
        }
        result
    }

    fn poll(&mut self) -> Vec<SimUpdate> {
        let mut updates = self.runtime.poll();
        let completed = updates
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    SimUpdate::CommandCompleted(_) | SimUpdate::Particles { .. }
                )
            })
            .count();
        self.shared.pending.fetch_sub(completed, Ordering::AcqRel);
        let transition = if let Ok(mut transition) = self.shared.transition.try_lock()
            && transition.is_some()
            && let Ok(mut identity) = self.shared.identity.0.try_lock()
            && self.runtime.try_discard_observations()
            && let Some((update, next_identity)) = transition.take()
        {
            self.shared
                .available
                .store(next_identity.is_some(), Ordering::Release);
            *identity = next_identity;
            Some(update)
        } else {
            None
        };
        if transition.is_some() || !self.shared.available.load(Ordering::Acquire) {
            updates.retain(|update| {
                matches!(
                    update,
                    SimUpdate::CommandCompleted(_)
                        | SimUpdate::Particles { .. }
                        | SimUpdate::Faulted(_)
                )
            });
        }
        updates.extend(transition);
        updates
    }
}

type Subscription = Subscriber<RingChannelHandler<Sample>>;

fn subscribe(session: &Session) -> io::Result<Subscription> {
    session
        .declare_subscriber(EVENTS)
        .with(RingChannel::new(HISTORY))
        .wait()
        .map_err(error)
}

fn request(session: &Session, request: &Request) -> io::Result<Reply> {
    let replies = session
        .get(RPC)
        .payload(encode(request)?)
        .timeout(TIMEOUT)
        .wait()
        .map_err(error)?;
    let reply = replies
        .recv_timeout(TIMEOUT)
        .map_err(error)?
        .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "Light host did not reply"))?;
    let sample = reply.result().map_err(error)?;
    let reply = decode(sample.payload())?;
    match reply {
        Reply::Unavailable(reason) => Err(error(reason)),
        reply => Ok(reply),
    }
}

fn attach(session: &Session) -> io::Result<Welcome> {
    match request(session, &Request::Attach)? {
        Reply::Welcome(welcome) if welcome.capabilities.wire_version == 1 => Ok(*welcome),
        _ => Err(error("unsupported Light peer capability version")),
    }
}

struct Stream {
    subscription: Subscription,
    session: Session,
    identity: BackendIdentity,
    sequence: u64,
}

enum Delivery {
    Idle,
    Update(Updates),
    Resync(Box<Welcome>),
    HostChanged,
}

impl Stream {
    fn new(session: Session, subscription: Subscription, welcome: &Welcome) -> Self {
        Self {
            subscription,
            session,
            identity: welcome.identity.clone(),
            sequence: welcome.sequence,
        }
    }

    fn call(&self, operation: Operation) -> io::Result<Reply> {
        request(
            &self.session,
            &Request::Call {
                identity: self.identity.clone(),
                operation,
            },
        )
    }

    fn connected(&self) -> bool {
        self.session
            .info()
            .peers_zid()
            .wait()
            .any(|id| id.to_string() == self.identity.instance_id)
    }

    fn reconnect(&mut self) -> io::Result<Option<Welcome>> {
        if self.session.info().peers_zid().wait().next().is_none() {
            return Ok(None);
        }
        let welcome = attach(&self.session)?;
        self.identity = welcome.identity.clone();
        self.sequence = welcome.sequence;
        Ok(Some(welcome))
    }

    fn next(&mut self) -> io::Result<Delivery> {
        for _ in 0..HISTORY {
            let Some(sample) = self.subscription.try_recv().map_err(error)? else {
                return Ok(Delivery::Idle);
            };
            let packet: StreamPacket = decode(sample.payload())?;
            let (identity, sequence) = packet.position();
            if identity != &self.identity {
                return Ok(Delivery::HostChanged);
            }
            if sequence <= self.sequence {
                continue;
            }
            if let StreamPacket::Update(update) = packet
                && sequence == self.sequence + 1
            {
                self.sequence = sequence;
                return Ok(Delivery::Update(update));
            }
            let welcome = attach(&self.session)?;
            if welcome.identity != self.identity {
                return Ok(Delivery::HostChanged);
            }
            self.sequence = welcome.sequence;
            return Ok(Delivery::Resync(Box::new(welcome)));
        }
        Ok(Delivery::Idle)
    }
}

struct RemoteSim {
    stream: Stream,
    info: BackendInfo,
    snapshot: Option<SimSnapshot>,
    processes: Vec<ProcessInfo>,
    logs: Vec<LogEntry>,
    next_health_check: Instant,
    shared: Arc<PeerState>,
    link_ready: bool,
}

impl RemoteSim {
    fn new(
        session: Session,
        subscription: Subscription,
        welcome: Welcome,
        shared: Arc<PeerState>,
    ) -> Self {
        Self {
            stream: Stream::new(session, subscription, &welcome),
            info: welcome.simulation,
            snapshot: welcome.snapshot,
            processes: welcome.processes,
            logs: welcome.logs,
            next_health_check: Instant::now() + Duration::from_millis(250),
            shared,
            link_ready: true,
        }
    }

    fn mark_fault(&mut self, reason: String) {
        if self.link_ready {
            self.link_ready = false;
            if let Ok(mut transition) = self.shared.transition.lock() {
                self.shared.available.store(false, Ordering::Release);
                *transition = Some((SimUpdate::Faulted(reason), None));
            }
        }
    }

    fn reconnect(&mut self) {
        // An operation accepted under the old identity must receive its result
        // or failure before this worker switches its request destination.
        if self.shared.pending.load(Ordering::Acquire) != 0 {
            return;
        }
        if let Ok(Some(welcome)) = self.stream.reconnect() {
            self.info = welcome.simulation;
            self.snapshot = welcome.snapshot;
            self.processes = welcome.processes;
            self.logs = welcome.logs;
            if let Ok(mut transition) = self.shared.transition.lock() {
                *transition = Some((
                    SimUpdate::Ready {
                        info: self.info.clone(),
                        snapshot: self.snapshot.clone(),
                    },
                    Some(welcome.identity),
                ));
            }
            self.link_ready = true;
        }
    }
}

impl SimClient for RemoteSim {
    fn info(&self) -> BackendInfo {
        self.info.clone()
    }

    fn snapshot(&self) -> Option<SimSnapshot> {
        self.snapshot.clone()
    }

    fn command(&mut self, command: SimCommand) -> Result<(), ClientError> {
        if !self.shared.available.load(Ordering::Acquire) {
            return Err(ClientError::Backend(
                "Light peer is unavailable; reattach to continue".into(),
            ));
        }
        match self.stream.call(Operation::Command(command)) {
            Ok(Reply::Command(result)) => result,
            Ok(_) => Err(ClientError::Backend("invalid Light command reply".into())),
            Err(error) => Err(ClientError::Backend(format!(
                "Light command outcome unconfirmed: {error}"
            ))),
        }
    }

    fn particles(&self, request: &ParticleRequest) -> Result<ParticleFrame, ClientError> {
        if !self.shared.available.load(Ordering::Acquire) {
            return Err(ClientError::Backend(
                "Light peer is unavailable; reattach to continue".into(),
            ));
        }
        match self.stream.call(Operation::Particles(request.clone())) {
            Ok(Reply::Particles(result)) => *result,
            Ok(_) => Err(ClientError::Backend("invalid Light particle reply".into())),
            Err(error) => Err(ClientError::Backend(error.to_string())),
        }
    }

    fn processes(&self) -> Vec<ProcessInfo> {
        self.processes.clone()
    }

    fn poll(&mut self) -> Vec<BackendEvent> {
        if Instant::now() >= self.next_health_check {
            self.next_health_check = Instant::now() + Duration::from_millis(250);
            if !self.link_ready {
                self.reconnect();
            } else if !self.stream.connected() {
                self.mark_fault("Light peer disconnected; reconnecting".into());
            }
        }
        if !self.link_ready || !self.shared.available.load(Ordering::Acquire) {
            return Vec::new();
        }
        let mut events: Vec<_> = self.logs.drain(..).map(BackendEvent::Log).collect();
        for _ in 0..16 {
            match self.stream.next() {
                Ok(Delivery::Idle) => break,
                Ok(Delivery::HostChanged) => {
                    self.mark_fault("Light backend changed; reconnecting".into());
                    break;
                }
                Ok(Delivery::Resync(welcome)) => {
                    self.snapshot = welcome.snapshot;
                    self.processes = welcome.processes;
                    events.push(BackendEvent::SessionChanged(self.snapshot.clone()));
                }
                Ok(Delivery::Update(update)) => {
                    for item in update.events {
                        match item {
                            Event::Simulation(event) => {
                                match &event {
                                    BackendEvent::Stepped(snapshot) => {
                                        self.snapshot = Some(snapshot.clone())
                                    }
                                    BackendEvent::SessionChanged(snapshot) => {
                                        self.snapshot = snapshot.clone()
                                    }
                                    BackendEvent::Log(_) => {}
                                }
                                events.push(event);
                            }
                            Event::Processes(processes) => self.processes = processes,
                            Event::Fault(reason) => self.mark_fault(reason),
                            Event::Bench(_) => {}
                        }
                    }
                }
                Err(error) => {
                    self.mark_fault(error.to_string());
                    break;
                }
            }
        }
        if self.link_ready { events } else { Vec::new() }
    }
}

enum BenchRequest {
    Run(BackendIdentity, BenchId, BenchRunConfig),
    Cancel(BackendIdentity, BenchId),
}

struct RemoteBench {
    request: SyncSender<BenchRequest>,
    events: Arc<Mutex<VecDeque<BenchEvent>>>,
    identity: PeerIdentity,
    info: BackendInfo,
    catalog: Vec<BenchDescriptor>,
    processes: Vec<ProcessInfo>,
    active: Option<BenchId>,
}

impl RemoteBench {
    fn spawn(session: Session, subscription: Subscription, welcome: &Welcome) -> io::Result<Self> {
        let (request, requests) = mpsc::sync_channel(4);
        let events = Arc::new(Mutex::new(welcome.bench_history.iter().cloned().collect()));
        let worker_events = Arc::clone(&events);
        let stream = Stream::new(session, subscription, welcome);
        let identity = PeerIdentity(Arc::new(Mutex::new(Some(welcome.identity.clone()))));
        let worker_identity = identity.clone();
        let initial_active = welcome.bench_active.clone();
        thread::Builder::new()
            .name("light-zenoh-bench".into())
            .spawn(move || {
                drive_bench(
                    stream,
                    requests,
                    worker_events,
                    worker_identity,
                    initial_active,
                )
            })?;
        Ok(Self {
            request,
            events,
            identity,
            info: welcome.benchmark.clone(),
            catalog: welcome.catalog.clone(),
            processes: welcome.bench_processes.clone(),
            active: welcome.bench_active.clone(),
        })
    }
}

impl BenchClient for RemoteBench {
    fn info(&self) -> BackendInfo {
        self.info.clone()
    }

    fn benches(&self) -> Vec<BenchDescriptor> {
        self.catalog.clone()
    }

    fn run(&mut self, id: &BenchId, config: BenchRunConfig) -> Result<(), BenchError> {
        if let Some(active) = &self.active {
            return Err(BenchError::Busy(active.clone()));
        }
        if self.catalog.iter().all(|entry| &entry.id != id) {
            return Err(BenchError::Unknown(id.clone()));
        }
        config.validate()?;
        let identity = self
            .identity
            .current()
            .ok_or_else(|| BenchError::Runtime("Light peer is reconnecting".into()))?;
        self.request
            .try_send(BenchRequest::Run(identity, id.clone(), config))
            .map_err(|error| BenchError::Runtime(error.to_string()))?;
        self.active = Some(id.clone());
        Ok(())
    }

    fn cancel(&mut self) -> Result<(), BenchError> {
        let id = self.active.clone().ok_or(BenchError::NotRunning)?;
        let identity = self
            .identity
            .current()
            .ok_or_else(|| BenchError::Runtime("Light peer is reconnecting".into()))?;
        self.request
            .try_send(BenchRequest::Cancel(identity, id))
            .map_err(|error| BenchError::Runtime(error.to_string()))
    }

    fn active(&self) -> Option<BenchId> {
        self.active.clone()
    }

    fn processes(&self) -> Vec<ProcessInfo> {
        self.processes.clone()
    }

    fn poll(&mut self) -> Vec<BenchEvent> {
        let Ok(mut events) = self.events.try_lock() else {
            return Vec::new();
        };
        let events: Vec<_> = events.drain(..).collect();
        for event in &events {
            if matches!(event, BenchEvent::Started { .. }) {
                self.active = Some(event.id().clone());
            } else if event.is_terminal() && self.active.as_ref() == Some(event.id()) {
                self.active = None;
            }
        }
        events
    }
}

fn drive_bench(
    mut stream: Stream,
    requests: Receiver<BenchRequest>,
    events: Arc<Mutex<VecDeque<BenchEvent>>>,
    identity: PeerIdentity,
    mut active: Option<BenchId>,
) {
    let mut next_health_check = Instant::now() + Duration::from_millis(250);
    loop {
        if Instant::now() >= next_health_check {
            next_health_check = Instant::now() + Duration::from_millis(250);
            if !stream.connected() {
                if let Ok(mut state) = identity.0.lock() {
                    *state = None;
                }
                if let Some(id) = active.take() {
                    push_bench(
                        &events,
                        BenchEvent::Failed {
                            id,
                            reason: "Light peer disconnected".into(),
                        },
                    );
                }
                if let Ok(Some(welcome)) = stream.reconnect() {
                    if let Ok(mut state) = identity.0.lock() {
                        *state = Some(welcome.identity.clone());
                    }
                    active = welcome.bench_active;
                    replay_bench_history(&events, welcome.bench_history);
                }
            }
        }
        match requests.recv_timeout(Duration::from_millis(10)) {
            Ok(command) => {
                let (expected, id, operation) = match command {
                    BenchRequest::Run(expected, id, config) => {
                        (expected, id.clone(), Operation::Run(id, config))
                    }
                    BenchRequest::Cancel(expected, id) => {
                        (expected, id.clone(), Operation::Cancel(id))
                    }
                };
                if expected != stream.identity {
                    push_bench(
                        &events,
                        BenchEvent::Failed {
                            id,
                            reason: "Light backend changed before benchmark request was sent"
                                .into(),
                        },
                    );
                    continue;
                }
                let starting = matches!(operation, Operation::Run(..));
                let reason = match stream.call(operation) {
                    Ok(Reply::Bench(Ok(()))) => {
                        if starting {
                            active = Some(id.clone());
                        }
                        None
                    }
                    Ok(Reply::Bench(Err(BenchError::NotRunning))) => None,
                    Ok(Reply::Bench(Err(error))) => Some(error.to_string()),
                    Ok(_) => Some("invalid Light benchmark reply".into()),
                    Err(error) => Some(format!("Light benchmark outcome unconfirmed: {error}")),
                };
                if let Some(reason) = reason {
                    push_bench(&events, BenchEvent::Failed { id, reason });
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        for _ in 0..16 {
            match stream.next() {
                Ok(Delivery::Update(update)) => {
                    for event in update.events {
                        if let Event::Bench(event) = event {
                            if matches!(event, BenchEvent::Started { .. }) {
                                active = Some(event.id().clone());
                            } else if event.is_terminal() && active.as_ref() == Some(event.id()) {
                                active = None;
                            }
                            push_bench(&events, event);
                        }
                    }
                }
                Ok(Delivery::Resync(welcome)) => {
                    active = welcome.bench_active;
                    replay_bench_history(&events, welcome.bench_history);
                }
                Ok(Delivery::HostChanged) => {
                    next_health_check = Instant::now();
                    break;
                }
                Ok(Delivery::Idle) | Err(_) => break,
            }
        }
    }
}

fn replay_bench_history(events: &Mutex<VecDeque<BenchEvent>>, history: Vec<BenchEvent>) {
    if let Ok(mut events) = events.lock() {
        events.clear();
        events.extend(history);
    }
}

fn push_bench(events: &Mutex<VecDeque<BenchEvent>>, event: BenchEvent) {
    if let Ok(mut events) = events.lock() {
        if events.len() == HISTORY {
            if let Some(index) = events
                .iter()
                .position(|item| matches!(item, BenchEvent::Sample { .. }))
            {
                events.remove(index);
            } else {
                events.pop_front();
            }
        }
        events.push_back(event);
    }
}
