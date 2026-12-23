#![cfg(feature = "host")]

use std::net::{SocketAddr, TcpListener};
use std::process::{Child, Command};
use std::thread;
use std::time::{Duration, Instant};

use light_contracts::{
    BackendEvent, BenchEvent, BenchRunConfig, HistogramSpec, ParticleRequest, SimCommand,
    SimConnection, SimUpdate,
};
use light_zenoh::{Peer, connect};

struct Host(Child);

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn host(endpoint: SocketAddr) -> Host {
    Host(
        Command::new(env!("CARGO_BIN_EXE_light-zenoh-host"))
            .args(["--listen", &endpoint.to_string()])
            .spawn()
            .unwrap(),
    )
}

fn wait_for<T>(mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(value) = check() {
            return value;
        }
        assert!(Instant::now() < deadline, "peer response timed out");
        thread::sleep(Duration::from_millis(10));
    }
}

fn ready(connection: &mut dyn SimConnection) -> u64 {
    wait_for(|| {
        connection
            .poll()
            .into_iter()
            .find_map(|update| match update {
                SimUpdate::Ready {
                    snapshot: Some(snapshot),
                    ..
                } => Some(snapshot.tick),
                _ => None,
            })
    })
}

#[test]
fn peers_share_live_observations_and_reattach_without_restarting_the_backend() {
    let reserved = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = reserved.local_addr().unwrap();
    drop(reserved);
    let mut original = host(endpoint);
    let peer = wait_for(|| Peer::open(endpoint).ok());
    let mut first = peer.attach().unwrap();
    let mut second = connect(endpoint).unwrap();
    assert_eq!(first.identity, second.identity);
    assert!(first.capabilities.streams_observations);
    assert_eq!(ready(first.sim.as_mut()), 0);
    assert_eq!(ready(second.sim.as_mut()), 0);
    let extra_views: Vec<_> = (0..9).map(|_| peer.attach().unwrap()).collect();
    assert!(
        extra_views
            .iter()
            .all(|view| view.identity == first.identity)
    );
    drop(extra_views);

    first.sim.command(SimCommand::Step(3)).unwrap();
    wait_for(|| {
        first
            .sim
            .poll()
            .into_iter()
            .find_map(|update| match update {
                SimUpdate::CommandCompleted(outcome) => Some(outcome),
                _ => None,
            })
    })
    .unwrap();
    let observed = wait_for(|| {
        second
            .sim
            .poll()
            .into_iter()
            .find_map(|update| match update {
                SimUpdate::Backend(
                    BackendEvent::Stepped(snapshot) | BackendEvent::SessionChanged(Some(snapshot)),
                ) if snapshot.tick == 3 => Some(snapshot),
                _ => None,
            })
    });
    assert_eq!(observed.tick, 3);
    assert!(observed.meta.provenance.is_mock());

    let mut query = ParticleRequest::default();
    query.query.limit = 4;
    query.histogram = Some(HistogramSpec {
        bins_x: 96,
        bins_y: 96,
        ..Default::default()
    });
    let id = first.sim.query_particles(query).unwrap();
    let particles = wait_for(|| {
        first
            .sim
            .poll()
            .into_iter()
            .find_map(|update| match update {
                SimUpdate::Particles { id: reply, result } if reply == id => Some(result.unwrap()),
                _ => None,
            })
    });
    assert_eq!(particles.tick, 3);
    assert!(
        particles
            .histogram
            .unwrap()
            .values
            .iter()
            .any(|value| value.is_nan())
    );

    let bench = first.bench.benches()[0].id.clone();
    first
        .bench
        .run(
            &bench,
            BenchRunConfig {
                warmup_iters: 0,
                samples: 8,
                iters_per_sample: 1,
            },
        )
        .unwrap();
    let stats = wait_for(|| {
        second
            .bench
            .poll()
            .into_iter()
            .find_map(|event| match event {
                BenchEvent::Finished {
                    id,
                    stats: Some(stats),
                } if id == bench => Some(stats),
                _ => None,
            })
    });
    assert_eq!(stats.count, 8);

    let identity = first.identity.clone();
    drop((first, second));
    let mut replacement = connect(endpoint).unwrap();
    assert_eq!(replacement.identity, identity);
    assert_eq!(ready(replacement.sim.as_mut()), 3);
    assert!(replacement.bench.poll().iter().any(|event| matches!(event, BenchEvent::Finished { id, stats: Some(stats) } if id == &bench && stats.count == 8)));
    original.0.kill().unwrap();
    original.0.wait().unwrap();
    let fault = wait_for(|| {
        replacement
            .sim
            .poll()
            .into_iter()
            .find_map(|update| match update {
                SimUpdate::Faulted(reason) => Some(reason),
                _ => None,
            })
    });
    assert!(fault.contains("disconnected"));
    assert!(replacement.current_identity.current().is_none());
    assert!(replacement.sim.command(SimCommand::Step(1)).is_err());

    let _restarted = host(endpoint);
    assert_eq!(ready(replacement.sim.as_mut()), 0);
    let restarted_identity = replacement.current_identity.current().unwrap();
    assert_ne!(restarted_identity, identity);
    replacement.sim.command(SimCommand::Step(2)).unwrap();
    wait_for(|| {
        replacement
            .sim
            .poll()
            .into_iter()
            .find_map(|update| match update {
                SimUpdate::CommandCompleted(outcome) => Some(outcome),
                _ => None,
            })
    })
    .unwrap();
}

#[test]
fn peers_reject_non_loopback_addresses_before_connecting() {
    let endpoint: SocketAddr = "192.0.2.1:7447".parse().unwrap();
    assert_eq!(
        connect(endpoint).err().unwrap().kind(),
        std::io::ErrorKind::InvalidInput
    );
}
