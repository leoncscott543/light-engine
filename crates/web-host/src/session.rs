use std::collections::VecDeque;
use std::time::{Duration, Instant};

use light_bench::BenchRuntime;
use light_contracts::{
    BackendEvent, BackendInfo, BenchClient, BenchEvent, BenchRunConfig, BinValue, DeliveryStats,
    HistogramSpec, LogEntry, ParticleFrame, ParticleRequest, ProcessInfo, SimCommand, SimConfig,
    SimConnection, SimSnapshot, SimUpdate,
};
use light_mock::MockClient;
use light_runtime::SimRuntime;
use serde_json::{Value, json};

const DEFAULT_SEED: u64 = 0x11_6487;
const QUERY_INTERVAL: Duration = Duration::from_millis(350);
const LOG_LIMIT: usize = 24;
const SAMPLES: u32 = 24;

pub struct Session {
    pub last_seen: Instant,
    sim: Box<dyn SimConnection>,
    bench: Box<dyn BenchClient>,
    backend: Option<BackendInfo>,
    snapshot: Option<SimSnapshot>,
    particles: Option<ParticleFrame>,
    last_query: Option<Instant>,
    queried_tick: Option<u64>,
    delivery: DeliveryStats,
    logs: VecDeque<LogEntry>,
    processes: Vec<ProcessInfo>,
    error: Option<String>,
    benchmark_status: &'static str,
    benchmark_timing: Vec<f64>,
    benchmark_summary: Option<Value>,
}

impl Session {
    pub fn new() -> std::io::Result<Self> {
        let sim = SimRuntime::spawn_with_snapshot_rate(10, || {
            Box::new(MockClient::with_session(DEFAULT_SEED, SimConfig::default()))
        })?;
        let bench =
            BenchRuntime::named("light-bench/mock", light_mock::bench_registry(DEFAULT_SEED));
        Ok(Self {
            last_seen: Instant::now(),
            sim: Box::new(sim),
            bench: Box::new(bench),
            backend: None,
            snapshot: None,
            particles: None,
            last_query: None,
            queried_tick: None,
            delivery: DeliveryStats::default(),
            logs: VecDeque::with_capacity(LOG_LIMIT),
            processes: Vec::new(),
            error: None,
            benchmark_status: "ready",
            benchmark_timing: Vec::with_capacity(SAMPLES as usize),
            benchmark_summary: None,
        })
    }

    pub fn command(&mut self, action: &str) -> Result<(), String> {
        let command = match action {
            "start" => SimCommand::Start,
            "pause" => SimCommand::Pause,
            "step" => SimCommand::Step(1),
            "reset" => SimCommand::Reset,
            _ => return Err("Unknown simulation action".into()),
        };
        self.sim.command(command).map_err(|error| error.to_string())
    }

    pub fn benchmark(&mut self, action: &str) -> Result<(), String> {
        if action == "cancel" {
            return self.bench.cancel().map_err(|error| error.to_string());
        }
        let id = action.parse::<usize>().ok().and_then(|index| {
            self.bench
                .benches()
                .get(index)
                .map(|bench| bench.id.clone())
        });
        let Some(id) = id else {
            return Err("Unknown benchmark".into());
        };
        let config = BenchRunConfig {
            warmup_iters: 2,
            samples: SAMPLES,
            iters_per_sample: 1,
        };
        self.bench
            .run(&id, config)
            .map_err(|error| error.to_string())?;
        self.benchmark_status = "running";
        self.benchmark_timing.clear();
        self.benchmark_summary = None;
        Ok(())
    }

    pub fn refresh(&mut self) {
        for update in self.sim.poll() {
            match update {
                SimUpdate::Ready { info, snapshot } => {
                    self.backend = Some(info);
                    self.snapshot = snapshot;
                }
                SimUpdate::Backend(BackendEvent::Stepped(snapshot)) => {
                    self.snapshot = Some(snapshot)
                }
                SimUpdate::Backend(BackendEvent::SessionChanged(snapshot)) => {
                    self.snapshot = snapshot;
                    self.queried_tick = None;
                }
                SimUpdate::Backend(BackendEvent::Log(entry)) => {
                    if self.logs.len() == LOG_LIMIT {
                        self.logs.pop_front();
                    }
                    self.logs.push_back(entry);
                }
                SimUpdate::Processes(processes) => self.processes = processes,
                SimUpdate::Telemetry(delivery) => self.delivery = delivery,
                SimUpdate::Particles {
                    result: Ok(frame), ..
                } => self.particles = Some(frame),
                SimUpdate::Particles {
                    result: Err(error), ..
                } => {
                    self.error = Some(error.to_string());
                    self.queried_tick = None;
                }
                SimUpdate::CommandCompleted(result) => {
                    self.error = result.err().map(|error| error.to_string())
                }
                SimUpdate::Faulted(error) => self.error = Some(error),
            }
        }
        if let Some(snapshot) = &self.snapshot
            && self.queried_tick != Some(snapshot.tick)
            && self
                .last_query
                .is_none_or(|last| last.elapsed() >= QUERY_INTERVAL)
        {
            let mut request = ParticleRequest::default();
            request.query.limit = 12;
            request.histogram = Some(HistogramSpec {
                value: BinValue::Count,
                ..HistogramSpec::default()
            });
            self.last_query = Some(Instant::now());
            if self.sim.query_particles(request).is_ok() {
                self.queried_tick = Some(snapshot.tick);
            }
        }
        for event in self.bench.poll() {
            match event {
                BenchEvent::Started { .. } => self.benchmark_status = "running",
                BenchEvent::Sample { elapsed, .. } => {
                    self.benchmark_timing.push(elapsed.as_secs_f64() * 1e6)
                }
                BenchEvent::Finished { stats, .. } => {
                    self.benchmark_status = "complete";
                    self.benchmark_summary = stats.map(|stats| {
                        json!({
                            "count": stats.count,
                            "mean_us": stats.mean.as_secs_f64() * 1e6,
                            "p95_us": stats.p95.as_secs_f64() * 1e6,
                        })
                    });
                }
                BenchEvent::Cancelled { .. } => self.benchmark_status = "cancelled",
                BenchEvent::Failed { reason, .. } => {
                    self.benchmark_status = "failed";
                    self.error = Some(reason);
                }
            }
        }
    }

    pub fn state(&self) -> Value {
        let simulation = self.snapshot.as_ref().map(|snapshot| {
            json!({
                "origin": snapshot.meta.provenance.origin.to_string(),
                "status": snapshot.status.to_string(),
                "tick": snapshot.tick,
                "sim_time": snapshot.sim_time,
                "particle_count": snapshot.config.particle_count,
                "integrator": snapshot.config.integrator.to_string(),
                "layout": snapshot.config.layout.to_string(),
                "relative_energy_error": snapshot.invariants.relative_energy_error_checked(),
                "particles_per_sec": snapshot.perf.particles_per_sec,
                "step_us": snapshot.perf.step_time.as_secs_f64() * 1e6,
            })
        });
        let particles = self.particles.as_ref().map(|frame| json!({
            "origin": frame.meta.provenance.origin.to_string(),
            "tick": frame.tick,
            "matched": frame.matched,
            "columns": frame.columns.iter().map(|field| field.name()).collect::<Vec<_>>(),
            "rows": frame.rows.iter().map(|row| frame.columns.iter().map(|field| row.get(*field)).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "histogram": frame.histogram.as_ref().map(|histogram| json!({
                "width": histogram.bins_x, "height": histogram.bins_y, "counts": histogram.counts,
            })),
        }));
        let workloads: Vec<_> = self.bench.benches().into_iter().map(|bench| json!({
            "name": bench.id.0, "description": bench.description, "origin": bench.meta.provenance.origin.to_string(),
        })).collect();
        let processes: Vec<_> = self.processes.iter().chain(self.bench.processes().iter()).map(|process| json!({
            "name": process.name, "kind": process.kind.to_string(), "state": process.state.to_string(),
            "origin": process.meta.provenance.origin.to_string(),
        })).collect();
        let logs: Vec<_> = self
            .logs
            .iter()
            .map(|log| {
                json!({
                    "level": log.level.to_string(), "source": log.source, "message": log.message,
                    "origin": log.provenance.origin.to_string(),
                })
            })
            .collect();
        json!({
            "backend": self.backend.as_ref().map(|backend| json!({ "name": backend.name, "version": backend.version })),
            "simulation": simulation,
            "particles": particles,
            "benchmark": {
                "status": self.benchmark_status,
                "workloads": workloads,
                "timings_us": self.benchmark_timing,
                "timing_location": "preview host",
                "summary": self.benchmark_summary,
            },
            "processes": processes,
            "logs": logs,
            "error": self.error,
        })
    }
}
