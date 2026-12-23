//! Run a persistent mock provider for explicitly connected Light peers.

use std::{env, io, net::SocketAddr, path::PathBuf};

const USAGE: &str = "light-zenoh-host [--listen 127.0.0.1:7447] [--seed 0x116487] [--ca CA.pem --cert CERT.pem --key KEY.pem (tls feature)]";

#[tokio::main(flavor = "multi_thread", worker_threads = 1)]
async fn main() -> io::Result<()> {
    let mut endpoint: SocketAddr = ([127, 0, 0, 1], 7447).into();
    let mut seed = 0x11_6487;
    let (mut ca, mut cert, mut key) = (None, None, None);
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            "--listen" => {
                endpoint = args
                    .next()
                    .and_then(|value| value.parse().ok())
                    .ok_or_else(|| invalid("--listen needs a numeric socket address"))?;
            }
            "--seed" => {
                seed = args
                    .next()
                    .and_then(|value| match value.strip_prefix("0x") {
                        Some(hex) => u64::from_str_radix(hex, 16).ok(),
                        None => value.parse().ok(),
                    })
                    .ok_or_else(|| invalid("--seed needs a decimal or 0x-prefixed integer"))?;
            }
            "--ca" => ca = Some(pem_path(&arg, args.next())?),
            "--cert" => cert = Some(pem_path(&arg, args.next())?),
            "--key" => key = Some(pem_path(&arg, args.next())?),
            _ => return Err(invalid(&format!("unknown argument {arg}"))),
        }
    }
    match (ca, cert, key) {
        (None, None, None) => light_zenoh::serve(endpoint, seed).await,
        (Some(ca), Some(cert), Some(key)) => serve_with_pem(endpoint, ca, cert, key, seed).await,
        _ => Err(invalid(
            "mutual TLS requires --ca, --cert, and --key together",
        )),
    }
}

fn pem_path(option: &str, value: Option<String>) -> io::Result<PathBuf> {
    value
        .map(PathBuf::from)
        .ok_or_else(|| invalid(&format!("{option} needs a PEM file path")))
}

async fn serve_with_pem(
    endpoint: SocketAddr,
    ca: PathBuf,
    cert: PathBuf,
    key: PathBuf,
    seed: u64,
) -> io::Result<()> {
    #[cfg(feature = "tls")]
    {
        let credentials = light_zenoh::TlsCredentials {
            ca_certificate: ca,
            certificate: cert,
            private_key: key,
        };
        light_zenoh::serve_tls(endpoint, &credentials, seed).await
    }
    #[cfg(not(feature = "tls"))]
    {
        let _ = (endpoint, ca, cert, key, seed);
        Err(invalid(
            "mutual TLS requires building with --features host,tls",
        ))
    }
}

fn invalid(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, format!("{reason}\n{USAGE}"))
}
