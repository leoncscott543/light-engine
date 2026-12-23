#![cfg(all(feature = "host", feature = "tls", target_os = "linux"))]

use std::fs::{self, DirBuilder};
use std::net::TcpListener;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use light_zenoh::{TlsCredentials, connect_tls};

struct Fixture(PathBuf);

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Host(Child);

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn openssl(directory: &Path, args: &[&str]) {
    let output = Command::new("openssl")
        .current_dir(directory)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "OpenSSL fixture failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn fixtures(directory: &Path) {
    openssl(
        directory,
        &[
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-days",
            "1",
            "-subj",
            "/CN=Light Test CA",
            "-addext",
            "basicConstraints=critical,CA:TRUE",
            "-addext",
            "keyUsage=critical,keyCertSign,cRLSign",
            "-keyout",
            "ca.key",
            "-out",
            "ca.pem",
        ],
    );
    for (role, extensions) in [
        (
            "server",
            "basicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth\nsubjectAltName=IP:127.0.0.1\n",
        ),
        (
            "client",
            "basicConstraints=CA:FALSE\nextendedKeyUsage=clientAuth\n",
        ),
    ] {
        let key = format!("{role}.key");
        let csr = format!("{role}.csr");
        let cert = format!("{role}.pem");
        let ext = format!("{role}.ext");
        fs::write(directory.join(&ext), extensions).unwrap();
        openssl(
            directory,
            &[
                "req",
                "-new",
                "-newkey",
                "rsa:2048",
                "-nodes",
                "-subj",
                &format!("/CN=Light {role}"),
                "-keyout",
                &key,
                "-out",
                &csr,
            ],
        );
        openssl(
            directory,
            &[
                "x509",
                "-req",
                "-days",
                "1",
                "-in",
                &csr,
                "-CA",
                "ca.pem",
                "-CAkey",
                "ca.key",
                "-CAcreateserial",
                "-out",
                &cert,
                "-extfile",
                &ext,
            ],
        );
    }
}

#[test]
fn mutual_tls_accepts_a_ca_signed_peer_and_rejects_a_client_without_a_certificate() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("light-mtls-{}-{unique}", std::process::id()));
    DirBuilder::new().mode(0o700).create(&directory).unwrap();
    let fixture = Fixture(directory);
    fixtures(&fixture.0);
    let reserved = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = reserved.local_addr().unwrap().to_string();
    drop(reserved);
    let _host = Host(
        Command::new(env!("CARGO_BIN_EXE_light-zenoh-host"))
            .current_dir(&fixture.0)
            .args([
                "--listen",
                &endpoint,
                "--ca",
                "ca.pem",
                "--cert",
                "server.pem",
                "--key",
                "server.key",
            ])
            .spawn()
            .unwrap(),
    );
    let credentials = TlsCredentials {
        ca_certificate: fixture.0.join("ca.pem"),
        certificate: fixture.0.join("client.pem"),
        private_key: fixture.0.join("client.key"),
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    let authorized = loop {
        match connect_tls(&endpoint, &credentials) {
            Ok(peer) => break peer,
            Err(error) => assert!(
                Instant::now() < deadline,
                "authorized TLS peer failed: {error}"
            ),
        }
        thread::sleep(Duration::from_millis(25));
    };
    assert_eq!(authorized.capabilities.wire_version, 1);
    assert!(authorized.current_identity.current().is_some());

    let unauthorized = Command::new("timeout")
        .current_dir(&fixture.0)
        .args([
            "8",
            "openssl",
            "s_client",
            "-connect",
            &endpoint,
            "-CAfile",
            "ca.pem",
            "-verify_return_error",
            "-verify_ip",
            "127.0.0.1",
            "-quiet",
        ])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let response = String::from_utf8_lossy(&unauthorized.stderr);
    assert!(!unauthorized.status.success());
    assert!(
        response
            .to_ascii_lowercase()
            .contains("certificate required"),
        "unexpected TLS result: {response}"
    );
}
