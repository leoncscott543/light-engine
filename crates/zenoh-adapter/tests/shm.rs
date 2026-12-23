#![cfg(all(feature = "shm", target_os = "linux"))]

use std::net::{SocketAddr, TcpListener};
use std::process::{Child, Command};
use std::thread;
use std::time::{Duration, Instant};

use zenoh::{Config, Session, Wait, bytes::ZBytes, shm::ShmProviderBuilder};

const PROBE_KEY: &str = "light/v1/shm-probe";
const CHILD_ENDPOINT: &str = "LIGHT_TEST_SHM_RECEIVER";
const PAYLOAD_SIZE: usize = 64 * 1024;
const TIMEOUT: Duration = Duration::from_secs(8);

struct ReceiverProcess(Child);

impl Drop for ReceiverProcess {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn open(endpoint: SocketAddr, producer: bool) -> Session {
    let mut config = Config::default();
    let explicit = format!(r#"["tcp/{endpoint}"]"#);
    let (listen, connect) = if producer {
        (explicit.as_str(), "[]")
    } else {
        ("[]", explicit.as_str())
    };
    for (key, value) in [
        ("mode", r#""peer""#),
        ("listen/endpoints", listen),
        ("connect/endpoints", connect),
        ("scouting/multicast/enabled", "false"),
        ("scouting/gossip/enabled", "false"),
        ("transport/shared_memory/enabled", "true"),
        (
            "transport/shared_memory/transport_optimization/enabled",
            "false",
        ),
    ] {
        config.insert_json5(key, value).unwrap();
    }
    zenoh::open(config).wait().unwrap()
}

fn pattern(index: usize) -> u8 {
    (index % 251) as u8
}

fn receive(endpoint: SocketAddr) {
    let session = open(endpoint, false);
    let subscriber = session.declare_subscriber(PROBE_KEY).wait().unwrap();
    let sample = subscriber
        .recv_timeout(TIMEOUT)
        .unwrap()
        .expect("no shared-memory payload received");
    let shared = sample
        .payload()
        .as_shm()
        .expect("received payload is not shared-memory-backed");
    assert_eq!(shared.len(), PAYLOAD_SIZE);
    assert!(
        shared
            .iter()
            .copied()
            .enumerate()
            .all(|(index, value)| value == pattern(index))
    );
    println!(
        "received {PAYLOAD_SIZE} bytes from Zenoh SHM in process {}",
        std::process::id()
    );
}

#[test]
fn shared_payload_is_mapped_by_another_process() {
    if let Ok(endpoint) = std::env::var(CHILD_ENDPOINT) {
        receive(endpoint.parse().unwrap());
        return;
    }

    let reserved = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = reserved.local_addr().unwrap();
    drop(reserved);
    let session = open(endpoint, true);
    let publisher = session.declare_publisher(PROBE_KEY).wait().unwrap();
    let mut receiver = ReceiverProcess(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "shared_payload_is_mapped_by_another_process",
                "--nocapture",
            ])
            .env(CHILD_ENDPOINT, endpoint.to_string())
            .spawn()
            .unwrap(),
    );

    let deadline = Instant::now() + TIMEOUT;
    while !publisher.matching_status().wait().unwrap().matching() {
        assert!(Instant::now() < deadline, "receiver did not subscribe");
        thread::sleep(Duration::from_millis(10));
    }

    let provider = ShmProviderBuilder::default_backend(1024 * 1024)
        .wait()
        .unwrap();
    let mut allocation = provider.alloc(PAYLOAD_SIZE).wait().unwrap();
    for (index, value) in allocation.iter_mut().enumerate() {
        *value = pattern(index);
    }
    let payload: ZBytes = allocation.into();
    assert!(payload.as_shm().is_some());
    publisher.put(payload).wait().unwrap();

    let deadline = Instant::now() + TIMEOUT;
    loop {
        if let Some(status) = receiver.0.try_wait().unwrap() {
            assert!(
                status.success(),
                "receiver failed to validate its shared payload"
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "receiver did not validate its shared payload"
        );
        thread::sleep(Duration::from_millis(10));
    }
}
